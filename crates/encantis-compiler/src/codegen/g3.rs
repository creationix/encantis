//! codegen.ts 3948–5764: functions, host entries, locals, modules, test
//! builds, imports, globals, exports, programs. See `mod.rs` for the rules.
//! Ported in `mod.rs` and not here: `func_to_wat`, `memory_holds`,
//! `MUL_HI_WAT`, `program_to_wat_with_tests`, and the public `module_to_wat`
//! and `program_to_wat`, which run `module_wat` and `program_wat` below.
//!
//! The functions that return a `Result` are the ones a `NestingLimitError`
//! passes through, or that refuse a module as a whole (see `mod.rs`).

#![allow(dead_code, unused_variables, unused_imports)]

use super::*;
use crate::ast::{part_binding, ungrouped_type};
use crate::ast::{ArmBody, Declaration, ExportItem, ImportItemKind, IndexedSize, MatchPattern, MatchPatternKind, MemberAccess, PatternElementKind, Span, TestItem};
use crate::checker::free::{is_callable_name, is_generic_decl, test_ids};
use crate::checker::modules_without_tests;
use crate::data_pack::{build_data_section, build_program_data_section, data_to_wat, DataSectionOptions, DataSectionResult, LiteralSource, ProgramDataSection};
use crate::loader::{basename, is_source_import, resolve_module_path};
use crate::parser::ohm::json_string;
use crate::types::{is_integer, is_signed, primitive, primitive_byte_size, table_row, type_to_string, ArraySize, PrimitiveName};
use crate::utils::{bigint_to_number, f32_of};
use crate::wide_int::wide_helpers_for;

// A name TypeScript tests for truth: there, and not empty
fn truthy(name: &Option<Str>) -> Option<&Str> {
    name.as_ref().filter(|n| !n.is_empty())
}

// === Function Codegen ===

// codegen.ts:3971
/// `name_map`: `None` for a new, empty one. `extra_symbols` may be the
/// module's own table (`Rc::ptr_eq` with `check.symbols`): then there is
/// nothing to copy.
pub(crate) fn func_to_wat_once(
    decl: &P<ast::FuncDecl>,
    check: &ModuleCheck,
    literal_refs: &LiteralRefs,
    name_map: Option<&NameMap>,
    wat_name: Option<&str>,
    extra_symbols: Option<&SymbolTable>,
    data_section_size: Option<u64>,
    exported: bool,
    shallow: bool,
) -> String {
    let mut ctx = create_context(check, literal_refs, name_map, data_section_size);
    ctx.shallow = shallow;
    if let Some(extra) = extra_symbols {
        if !Rc::ptr_eq(extra, &ctx.symbols) {
            let entries: Vec<(Str, Sym)> = extra.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let mut symbols = ctx.symbols.borrow_mut();
            for (k, v) in entries {
                symbols.insert(k, v);
            }
        }
    }
    let name = check.func_name(decl);

    // Get function type from checker. A nested function's is its own, and it
    // and an instance given functions that capture take captured variables
    // after their parameters and give back those they write (N21, N22, N30).
    let nested_info = check.nested.get(&decl.id).cloned();
    // A function is the one it declares, not the last of its name (func_syms)
    let func_sym: Option<Sym> = match &nested_info {
        Some(nested) => Some(nested.sym.clone()),
        None => check.func_syms.get_id(decl.id).cloned().or_else(|| check.symbol(&name)),
    };
    let func_type: Ty = match func_sym.as_deref() {
        Some(Symbol::Func(f)) => f.ty.get(),
        _ => panic!("Function {name} not found in symbols"),
    };
    let Some(func_rt) = func_type.as_func() else { panic!("Function {name} not found in symbols") };
    let captured: Option<Rc<checker::CaptureSets>> = match &nested_info {
        Some(nested) => Some(nested.sets.clone()),
        None => check.instance_hidden.get(&name).cloned(),
    };

    // Flatten parameters
    let mut params: Vec<String> = Vec::new();
    let param_types = &func_rt.params;
    for param in param_types {
        let Some(param_name) = truthy(&param.name) else { continue };
        // A struct or slice param is a wasm param per part, named like a local's.
        let wasm_types = type_to_wasm(&param.ty);
        let names = claim_locals(&mut ctx.claimed, param_name, &param.ty, None, false, "");
        for (i, n) in names.iter().enumerate() {
            params.push(format!("(param ${} {})", n, wasm_types[i]));
        }
        ctx.params.insert(param_name.to_string(), names);
    }
    // A parameter for each register of each captured variable, named as the
    // variable's locals are. The body names it as the variable it is; one that
    // reaches it through an instance's comptime parameter has no name there.
    // Each is its own owner (the variable's identity, N30): a variable of the
    // same name in the body (a generic's parameter, named result, let or loop
    // variable, or another function's capture) never shares its register, and
    // the later claim takes a prefixed name (`$_1_n`).
    ctx.capture_regs = HashMap::default();
    let no_vars: &[Var] = &[];
    for v in captured.as_ref().map_or(no_vars, |c| &c.captures[..]) {
        let v_type = v.ty.get();
        let wasm_types = type_to_wasm(&v_type);
        let names = claim_locals(&mut ctx.claimed, &v.name, &v_type, None, false, &format!("capture{} ", v.id));
        for (i, n) in names.iter().enumerate() {
            params.push(format!("(param ${} {})", n, wasm_types[i]));
        }
        ctx.capture_regs.insert(v.id, names.clone());
        if let Some(nested) = &nested_info {
            if !nested.hidden.contains(&v.id) {
                ctx.params.insert(v.name.to_string(), names);
            }
        }
    }

    // Flatten returns and add named returns as locals. The variables written
    // are results after its own.
    let own_return_types: Vec<&'static str> = func_rt.returns.iter().flat_map(|r| type_to_wasm(&r.ty)).collect();
    let writes: &[Var] = captured.as_ref().map_or(no_vars, |c| &c.writes[..]);
    let mut return_types = own_return_types.clone();
    return_types.extend(writes.iter().flat_map(|v| type_to_wasm(&v.ty.get())));
    let result_str = if !return_types.is_empty() { format!("(result {})", return_types.join(" ")) } else { String::new() };
    ctx.writes_back = writes
        .iter()
        .flat_map(|v| ctx.capture_regs.get(&v.id).cloned().unwrap_or_default())
        .map(|n| format!("(local.get ${n})"))
        .collect::<Vec<_>>()
        .join(" ");

    // Collect locals from body
    let mut locals = collect_locals(&decl.body, &mut ctx, check);

    // Add named returns as locals (they can be assigned in the body)
    let mut named_returns: Vec<String> = Vec::new();
    for ret in &func_rt.returns {
        if let Some(ret_name) = truthy(&ret.name) {
            // Its parts are named the way params and lets are flattened (tuple
            // field names, ptr/len for slices), so member access finds them.
            let names = claim_locals(&mut ctx.claimed, ret_name, &ret.ty, Some(&mut locals), true, "");
            ctx.locals.insert(ret_name.to_string(), names);
            named_returns.push(ret_name.to_string());
        }
    }
    // The locals of the named returns, each read
    let return_gets = |ctx: &CodegenContext| -> Vec<String> {
        named_returns.iter().flat_map(|r| ctx.locals.get(r).cloned().unwrap_or_default()).map(|n| format!("(local.get ${n})")).collect()
    };
    // Make named return locals available for early return statements
    ctx.named_return_locals = return_gets(&ctx);

    // Deduplicate: skip locals that collide with params or earlier locals
    let mut seen: HashSet<String> = HashSet::default();
    for names in ctx.params.values() {
        for n in names {
            seen.insert(n.clone());
        }
    }
    let mut deduped_locals: Vec<LocalDecl> = locals.into_iter().filter(|l| seen.insert(l.name.clone())).collect();
    // Generate body. With named results, a trailing expression with a value
    // supplies them; a trailing if, loop or void call leaves the named locals as
    // set.
    let tail_locals: Vec<String> = named_returns.iter().flat_map(|r| ctx.locals.get(r).cloned().unwrap_or_default()).collect();
    let body = body_to_wat(&decl.body, &mut ctx, false, false, Some(&tail_locals));

    // Generate epilogue: push named returns onto stack. An expression body's
    // value is the result already.
    let mut epilogue = String::new();
    if !named_returns.is_empty() && !matches!(decl.body, FuncBody::Arrow(_)) {
        epilogue = return_gets(&ctx).join("\n  ");
    }

    // A block body with unnamed results returns on every path (the checker
    // ensures it), so its end is unreachable; say so for the wasm validator,
    // which can't tell that a loop with no break never falls through.
    if matches!(decl.body, FuncBody::Block(_)) && named_returns.is_empty() && !own_return_types.is_empty() {
        epilogue = "(unreachable)".to_string();
    } else if !ctx.writes_back.is_empty() {
        // The variables written, after its own results (N25)
        epilogue = if !epilogue.is_empty() { format!("{}\n  {}", epilogue, ctx.writes_back) } else { ctx.writes_back.clone() };
    }

    deduped_locals.extend(ctx.scratch.iter().cloned());
    let local_str = declare_used_locals(&deduped_locals, &format!("{body}\n{epilogue}"), "\n  ");
    let params_str = params.join(" ");
    let emit_name: &str = wat_name.unwrap_or(&name);
    let mut entry: Vec<String> = Vec::new();
    if exported {
        for param in param_types {
            let names: Vec<String> = match truthy(&param.name) {
                Some(param_name) => ctx.params.get(&**param_name).cloned().unwrap_or_default(),
                None => Vec::new(),
            };
            let checked = non_null_slots(&param.ty);
            for (i, n) in names.iter().enumerate() {
                if checked.get(i).copied().unwrap_or(false) {
                    entry.push(null_trap(&format!("(local.get ${n})")));
                }
            }
        }
    }
    format!(
        "(func ${} {} {}\n  {}\n  {}{}\n  {}\n)",
        emit_name,
        params_str,
        result_str,
        local_str,
        entry.iter().map(|check| format!("{check}\n  ")).collect::<String>(),
        body,
        epilogue
    )
}

// codegen.ts:4111
// The nested functions a function or a test declares, in the order they are
// declared, each followed by its own (N20): after the function that
// declares them.
pub(crate) fn nested_to_wat(
    owner: &FrameOwner,
    check: &ModuleCheck,
    literal_refs: &LiteralRefs,
    name_map: Option<&NameMap>,
    data_section_size: Option<u64>,
    extra_symbols: Option<&SymbolTable>,
) -> Result<Vec<String>, CodegenError> {
    let mut out: Vec<String> = Vec::new();
    let Some(decls) = check.nested_of.get(owner) else { return Ok(out) };
    for decl in decls {
        let Some(info) = check.nested.get(&decl.id) else { continue };
        let wat_name: String = name_map.and_then(|m| m.borrow().get(&*info.path).cloned()).unwrap_or_else(|| info.path.to_string());
        out.push(func_to_wat(decl, check, literal_refs, name_map, Some(&wat_name), extra_symbols, data_section_size, false)?);
        out.extend(nested_to_wat(&FrameOwner::Func(decl.clone()), check, literal_refs, name_map, data_section_size, extra_symbols)?);
    }
    Ok(out)
}

// codegen.ts:4139
/// `unchecked` writes the function without its entry checks, when asked.
pub(crate) fn host_entry<'e>(
    decl: &P<ast::FuncDecl>,
    check: &ModuleCheck,
    wat_name: &str,
    at: usize,
    unchecked: Box<dyn FnMut() -> Result<String, CodegenError> + 'e>,
) -> Option<HostEntry<'e>> {
    let name = check.func_name(decl);
    let sym = check.symbol(&name)?;
    let Symbol::Func(f) = &*sym else { return None };
    let sym_type = f.ty.get();
    let func_rt = sym_type.as_func()?;
    // Each wasm value of each named parameter: its type, and whether it is checked
    let mut params: Vec<(&'static str, bool)> = Vec::new();
    for p in func_rt.params.iter().filter(|p| truthy(&p.name).is_some()) {
        let checked = non_null_slots(&p.ty);
        for (i, ty) in type_to_wasm(&p.ty).into_iter().enumerate() {
            params.push((ty, checked.get(i).copied().unwrap_or(false)));
        }
    }
    if !params.iter().any(|p| p.1) {
        return None;
    }
    let results: Vec<&'static str> = func_rt.returns.iter().flat_map(|r| type_to_wasm(&r.ty)).collect();
    let mut signature_parts: Vec<String> = params.iter().map(|p| format!("(param {})", p.0)).collect();
    if !results.is_empty() {
        signature_parts.push(format!("(result {})", results.join(" ")));
    }
    let signature = signature_parts.join(" ");
    let mut lines: Vec<String> = params.iter().enumerate().filter(|(_, p)| p.1).map(|(i, _)| null_trap(&format!("(local.get {i})"))).collect();
    let call = format!("(call ${}{})", wat_name, (0..params.len()).map(|i| format!(" (local.get {i})")).collect::<String>());
    lines.push(call);
    let wrapper = format!("(func $__export_{} {}\n  {}\n)", wat_name, signature, lines.join("\n  "));
    Some(HostEntry { at, wat_name: wat_name.to_string(), unchecked, wrapper })
}

// codegen.ts:4158
// Gives each exported function the module also calls its wrapper (see
// host_entry), once every function that could call it is in `parts`.
pub(crate) fn route_host_entries(parts: &mut Vec<String>, entries: &mut [HostEntry]) -> Result<(), CodegenError> {
    for entry in entries.iter_mut() {
        // /\((?:return_)?call \$name[\s)]/
        let name = format!("${}", entry.wat_name);
        if !parts.iter().any(|part| op_on(part, "call", &name) || op_on(part, "return_call", &name)) {
            continue;
        }
        parts[entry.at] = format!("{}\n{}", (entry.unchecked)()?, entry.wrapper);
        let target = format!("(func ${}))", entry.wat_name);
        for part in parts.iter_mut() {
            if part.starts_with("  (export ") && part.ends_with(&target) {
                *part = format!("{}(func $__export_{}))", &part[..part.len() - target.len()], entry.wat_name);
            }
        }
    }
    Ok(())
}

// codegen.ts:4173
// The functions a module exports to the host, whose parameters come in from
// outside
/// By `FuncDecl`.
pub(crate) fn host_exports(module: &ast::Module) -> HashSet<NodeId> {
    let mut exported: HashSet<NodeId> = HashSet::default();
    for decl in &module.decls {
        if let Declaration::Export(export) = decl {
            if let ExportItem::Func(item) = &export.item {
                if !is_generic_export(export) {
                    exported.insert(item.id);
                }
            }
        }
    }
    exported
}

// The checks of the globals one import declaration imports from the host
// (the body of host_global_checks' loop)
fn import_global_checks(decl: &P<ast::ImportDecl>, ctx: &mut CodegenContext, test_names: Option<&HashMap<NodeId, String>>, checks: &mut Vec<HostGlobalCheck>) {
    if is_source_import(&decl.module) {
        return;
    }
    for item in &decl.items {
        let ImportItemKind::Global(global) = &item.item else { continue };
        let Some(sym) = ctx.symbol(&global.ident) else { continue };
        let Symbol::Global { ty, .. } = &*sym else { continue };
        let ty = ty.get();
        let checked = non_null_slots(&ty);
        let names = global_names(&global.ident, &ty, ctx, test_names.and_then(|names| names.get(&item.id)).map(|n| n.as_str()));
        let suffixes = flat_suffixes(&ty);
        for (i, n) in names.iter().enumerate() {
            if checked.get(i).copied().unwrap_or(false) {
                checks.push(HostGlobalCheck {
                    module: decl.module.to_string(),
                    name: format!("{}{}", item.name, suffixes.get(i).map_or("undefined", |s| s.as_str())),
                    check: null_trap(&format!("(global.get ${n})")),
                });
            }
        }
    }
}

// codegen.ts:4190
// With `test_names`, the WAT names of what the tests import (by
// `ImportItem`), the globals the tests import are checked too.
pub(crate) fn host_global_checks(module: &ast::Module, ctx: &mut CodegenContext, test_names: Option<&HashMap<NodeId, String>>) -> Vec<HostGlobalCheck> {
    fn in_test(items: &[TestItem], ctx: &mut CodegenContext, test_names: Option<&HashMap<NodeId, String>>, checks: &mut Vec<HostGlobalCheck>) {
        for item in items {
            match item {
                TestItem::Test(test) => {
                    if test_names.is_some() {
                        in_test(&test.children, ctx, test_names, checks);
                    }
                }
                TestItem::Import(decl) => import_global_checks(decl, ctx, test_names, checks),
                _ => {}
            }
        }
    }
    let mut checks: Vec<HostGlobalCheck> = Vec::new();
    for decl in &module.decls {
        match decl {
            Declaration::Test(test) => {
                if test_names.is_some() {
                    in_test(&test.children, ctx, test_names, &mut checks);
                }
            }
            Declaration::Import(decl) => import_global_checks(decl, ctx, test_names, &mut checks),
            _ => {}
        }
    }
    checks
}

// codegen.ts:4216
pub(crate) fn host_globals_start(checks: &[HostGlobalCheck]) -> Vec<String> {
    if checks.is_empty() {
        return Vec::new();
    }
    vec![
        format!("  (func $__host_globals\n    {}\n  )", checks.iter().map(|c| c.check.as_str()).collect::<Vec<_>>().join("\n    ")),
        "  (start $__host_globals)".to_string(),
    ]
}

// codegen.ts:4242
// The wasm locals (or params) a variable is held in. A variable of one wasm
// value is its own name; one of several has a local per part, named after
// the variable and the part (`p_x`, `s_ptr`, `t_0`). Two variables can ask
// for one name: a struct `a` with a field `x` and a variable `a_x`, or two
// `if let` bindings of one name and different types. A name goes to the
// first variable that asks for it in the function (params, then the body in
// order, then named results), and is shared only by another variable of the
// same name whose part there has the same wasm type, as the variables of two
// loops of `i` are. Any other variable gets all its names with a prefix,
// `_1_`, `_2_`, ...: no identifier starts with `_`, and the compiler's own
// locals start with `__`. So the names depend on the function alone.
// `locals` gets a declaration for each name that is new. With `plain_if_one`,
// a value of one wasm value is the variable's own name even where it is a
// part (a struct of one field), as a `let`, an `if let` and a named result
// have always named it.
//
// An `if let` binding shares a name only with another `if let` binding
// (`kind`). No two variables of one name are seen in one place (the
// checker refuses a `for`, `if let` or match binding the name of a
// variable its body sees), so variables that share a local are never live
// at once.
/// `claimed`: TypeScript takes `ctx: Pick<CodegenContext, 'claimed'>`, which
/// is `&mut ctx.claimed`, or a map of its own (`importItemToWat`).
/// `locals`: `None` for `null`. TypeScript's defaults: `plain_if_one =
/// false`, `kind = ''`.
pub(crate) fn claim_locals(claimed: &mut HashMap<String, String>, name: &str, ty: &Ty, mut locals: Option<&mut Vec<LocalDecl>>, plain_if_one: bool, kind: &str) -> Vec<String> {
    let flat = flatten_type(ty);
    // Each part's suffix and wasm type
    let parts: Vec<(String, &'static str)> = if flat.len() == 1 && (flat[0].suffix.is_empty() || plain_if_one) {
        vec![(String::new(), flat[0].wasm_type)]
    } else {
        flat.iter().enumerate().map(|(i, f)| (if f.suffix.is_empty() { i.to_string() } else { f.suffix.clone() }, f.wasm_type)).collect()
    };
    let owners: Vec<String> = parts.iter().map(|p| format!("{}{} {} {}", kind, name, p.0, p.1)).collect();
    let mut n: usize = 0;
    loop {
        let prefix = if n == 0 { String::new() } else { format!("_{n}_") };
        let mut names: Vec<String> = parts.iter().map(|p| format!("{}{}{}", prefix, name, if p.0.is_empty() { String::new() } else { format!("_{}", p.0) })).collect();
        // Two parts of one variable can be named alike: a field `x_y`, and the
        // field `y` of a field `x`. The later one takes the next prefix whose
        // name is free, or is the same part's of a variable like this one.
        apart(&mut names, n, &mut |i, k| {
            let w = format!("_{}_{}_{}", k, name, parts[i].0);
            if !claimed.contains_key(&w) || claimed.get(&w) == Some(&owners[i]) {
                Some(w)
            } else {
                None
            }
        });
        if names.iter().enumerate().any(|(i, w)| claimed.get(w).is_some_and(|owner| *owner != owners[i])) {
            n += 1;
            continue;
        }
        for (i, w) in names.iter().enumerate() {
            if claimed.contains_key(w) {
                continue;
            }
            claimed.insert(w.clone(), owners[i].clone());
            if let Some(locals) = locals.as_deref_mut() {
                locals.push(LocalDecl { name: w.clone(), ty: parts[i].1.to_string() });
            }
        }
        return names;
    }
}

// codegen.ts:4276
// Gives each of `names` that an earlier one has already the first name
// `candidate(i, k)` offers, for k from n + 1 on, that is free: that none of
// `names` has, and that the candidate does not refuse (None). In time linear
// in the names, which can be as many as the registers of a large value.
pub(crate) fn apart(names: &mut [String], n: usize, candidate: &mut dyn FnMut(usize, usize) -> Option<String>) {
    let mut count: HashMap<String, usize> = HashMap::default();
    for w in names.iter() {
        *count.entry(w.clone()).or_insert(0) += 1;
    }
    let mut earlier: HashSet<String> = names.iter().take(1).cloned().collect();
    for i in 1..names.len() {
        let mut k = n + 1;
        while earlier.contains(&names[i]) {
            let offered = candidate(i, k);
            k += 1;
            let Some(w) = offered else { continue };
            if count.contains_key(&w) {
                continue;
            }
            let left = count.get(&names[i]).copied().unwrap_or(1).saturating_sub(1);
            if left > 0 {
                count.insert(names[i].clone(), left);
            } else {
                count.remove(&names[i]);
            }
            count.insert(w.clone(), 1);
            names[i] = w;
        }
        earlier.insert(names[i].clone());
    }
}

// codegen.ts:4296
// Compiles `emit` with `name` standing for the locals of a binding that only
// a branch sees, and the name as it was outside.
pub(crate) fn with_binding<'a, T>(ctx: &mut CodegenContext<'a>, name: &str, names: Option<&[String]>, emit: &mut dyn FnMut(&mut CodegenContext<'a>) -> T) -> T {
    let Some(names) = names else { return emit(ctx) };
    let outside = ctx.locals.get(name).cloned();
    ctx.locals.insert(name.to_string(), names.to_vec());
    let emitted = emit(ctx);
    match outside {
        Some(outside) => {
            ctx.locals.insert(name.to_string(), outside);
        }
        None => {
            ctx.locals.shift_remove(name);
        }
    }
    emitted
}

// codegen.ts:4310
// Local declarations, leaving out compiler scratch locals (named __...) that
// the code never uses.
pub(crate) fn declare_used_locals(locals: &[LocalDecl], code: &str, sep: &str) -> String {
    // /\$[\w.+-]+/g
    let mut used: HashSet<&str> = HashSet::default();
    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'$' {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'.' | b'+' | b'-')) {
            end += 1;
        }
        if end > i + 1 {
            // Only a scratch local's name is asked for below
            if bytes[i + 1] == b'_' && bytes.get(i + 2) == Some(&b'_') {
                used.insert(&code[i..end]);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    locals
        .iter()
        .filter(|l| !l.name.starts_with("__") || used.contains(format!("${}", l.name).as_str()))
        .map(|l| format!("(local ${} {})", l.name, l.ty))
        .collect::<Vec<_>>()
        .join(sep)
}

// What collect_locals' nested functions share
struct Collector<'c, 'a> {
    ctx: &'c mut CodegenContext<'a>,
    check: &'c TypeCheckResult,
    locals: Vec<LocalDecl>,
}

impl Collector<'_, '_> {
    fn push(&mut self, name: String, ty: &str) {
        self.locals.push(LocalDecl { name, ty: ty.to_string() });
    }

    fn claim(&mut self, name: &str, ty: &Ty, plain_if_one: bool, kind: &str) -> Vec<String> {
        claim_locals(&mut self.ctx.claimed, name, ty, Some(&mut self.locals), plain_if_one, kind)
    }

    // A variable `stmt` declares: its locals, which its name stands for from
    // `stmt` on when the code is emitted (enterDeclared). A `let`'s name is
    // the one variable of that name in its function (the checker refuses a
    // second), so it stands for it everywhere already. A `for`'s names stand
    // for its variables in its body only (for_to_wat): the checker refuses them
    // the name of anything the body sees, and after the loop the name can be
    // a `let`'s or another loop's.
    fn declare(&mut self, stmt: NodeId, is_let: bool, name: &str, names: Vec<String>) {
        self.ctx.declared.entry(stmt).or_default().push((name.to_string(), names.clone()));
        if is_let {
            self.ctx.locals.insert(name.to_string(), names);
        }
    }

    // Declare locals for each element of a tuple pattern, and for the elements
    // of an element that is a tuple pattern itself.
    fn declare_pattern(&mut self, stmt: &P<ast::LetStmt>, pattern: &P<ast::TuplePattern>, tuple_type: &Ty) {
        let Some(tuple) = tuple_type.as_tuple() else { return };
        for (position, elem) in pattern.elements.iter().enumerate() {
            // Named elements find their field by name, positional ones by position.
            let field = match elem.kind() {
                PatternElementKind::Named { field, .. } => tuple.fields.iter().find(|f| f.name.as_ref() == Some(field)),
                PatternElementKind::Positional { .. } => tuple.fields.get(position),
            };
            let Some(field) = field else { continue };
            let name: Str = match elem.kind() {
                PatternElementKind::Positional { pattern: Pattern::Tuple(inner_pattern) } => {
                    let inner = unwrap(&field.ty);
                    if inner.as_tuple().is_some() {
                        self.declare_pattern(stmt, inner_pattern, &inner);
                    }
                    continue;
                }
                PatternElementKind::Named { field, binding, .. } => binding.clone().unwrap_or_else(|| field.clone()),
                PatternElementKind::Positional { pattern: Pattern::Ident(ident) } => ident.name.clone(),
            };
            // Multi-value fields (slices, tuples) flatten like lets: rest_ptr, rest_len.
            let names = self.claim(&name, &field.ty, false, &unshared(stmt));
            self.declare(stmt.id, true, &name, names);
        }
    }

    fn visit_stmt(&mut self, stmt: &Statement) {
        if let Statement::Let(stmt) = stmt {
            match &stmt.pattern {
                Pattern::Ident(pattern) => {
                    let name = &pattern.name;
                    // Type is stored at pattern offset, not statement offset
                    let Some(ty) = self.check.types.get(&type_key(pattern.span.start, "IdentPattern")).cloned() else {
                        panic!("Missing type for local '{}' at offset {}", name, pattern.span.start)
                    };
                    let names = self.claim(name, &ty, true, &unshared(stmt));
                    self.declare(stmt.id, true, name, names);
                }
                Pattern::Tuple(pattern) => {
                    // Get the overall tuple type from the pattern
                    let tuple_type = self.check.types.get(&type_key(pattern.span.start, "TuplePattern")).cloned();
                    let Some(tuple_type) = tuple_type.filter(|t| t.as_tuple().is_some()) else {
                        panic!("Missing or invalid tuple type for pattern at offset {}", pattern.span.start)
                    };

                    self.declare_pattern(stmt, pattern, &tuple_type);
                }
            }
        }
        // Recurse into nested blocks
        if let Statement::While(stmt) = stmt {
            self.visit_expr(&stmt.condition);
            self.visit_body(&stmt.body);
        }
        if let Statement::Loop(stmt) = stmt {
            self.visit_body(&stmt.body);
        }
        if let Statement::For(stmt) = stmt {
            self.visit_expr(&stmt.iterable);
            // The loop's variables, seen in its body only. Multi-value elements
            // (slices, tuples) flatten like lets.
            let binding_type = self.ctx.types.get(&type_key(stmt.binding.span.start, "ForBinding")).cloned();
            if let Some(binding_type) = binding_type {
                let names = self.claim(&stmt.binding.value, &binding_type, false, "");
                self.declare(stmt.id, false, &stmt.binding.value, names);
            }
            if let Some(index) = truthy(&stmt.binding.index) {
                let names = self.claim(index, &primitive(PrimitiveName::U32, None), false, "");
                self.declare(stmt.id, false, index, names);
            }
            // An element loop's pointer, and the end address of a *[N]T walk or the
            // elements a slice walk has left (a count loop uses neither).
            let (pointer, end) = for_locals(stmt, self.ctx);
            self.push(pointer, "i32");
            self.push(end, "i32");
            self.visit_body(&stmt.body);
        }
        // Handle expression statements that may contain if expressions
        match stmt {
            Statement::Expression(s) => self.visit_expr(&s.expr),
            Statement::Defer(s) => self.visit_expr(&s.expr),
            Statement::Assert(s) => self.visit_expr(&s.expr),
            _ => {}
        }
        // Handle assignment statements that may have if expressions on the right side
        if let Statement::Assignment(stmt) = stmt {
            self.visit_expr(&stmt.value);
            if let LValue::Expr(target) = &stmt.target {
                if let Expr::Slice(slice) = target {
                    // Range assignment: the range's own scratch locals, plus the
                    // destination and (for wide fills) the value.
                    let uid = scratch_id(slice.span.start);
                    let range = self.check.expr_types.get(&slice.id).cloned();
                    // RT.tableRow(range) ?? range.element
                    let elem: Option<Ty> = range.as_ref().and_then(|range| {
                        table_row(range).or_else(|| match &**range {
                            ResolvedType::Slice(s) => Some(s.element.clone()),
                            ResolvedType::Array(a) => Some(a.element.clone()),
                            ResolvedType::ComptimeArray(a) => Some(a.element.clone()),
                            _ => None,
                        })
                    });
                    self.push(format!("__bulk_p_{uid}"), "i32");
                    self.push(format!("__bulk_n_{uid}"), "i32");
                    if let Some(elem) = &elem {
                        let wasm = type_to_wasm(elem);
                        if wasm.len() == 1 {
                            self.push(format!("__bulk_v_{uid}"), wasm[0]);
                        }
                    }
                }
                // An index or a range in the target can need scratch locals of its own.
                if matches!(target, Expr::Member(_) | Expr::Index(_) | Expr::Slice(_)) {
                    self.visit_expr(target);
                }
            }
        }
        // Handle let and set statements that may have coalesce/if expressions in value
        match stmt {
            Statement::Let(s) => {
                if let Some(value) = &s.value {
                    self.visit_expr(value);
                }
            }
            Statement::Set(s) => self.visit_expr(&s.value),
            _ => {}
        }
        if let Statement::Return(s) = stmt {
            if let Some(value) = &s.value {
                self.visit_expr(value);
            }
        }
        let when = match stmt {
            Statement::Return(s) => s.when.as_ref(),
            Statement::Break(s) => s.when.as_ref(),
            Statement::Continue(s) => s.when.as_ref(),
            _ => None,
        };
        if let Some(when) = when {
            self.visit_expr(when);
        }
    }

    // The locals of the names a variant pattern binds, each of its field's
    // type: seen in its arm or branch only.
    fn pattern_locals(&mut self, pattern: &MatchPattern, kind: &str) {
        let MatchPatternKind::Constructor { elements, .. } = pattern.kind() else { return };
        for part in elements {
            let Some((binding_name, binding_at)) = part_binding(part) else { continue };
            let Some(ty) = self.check.types.get(&type_key(binding_at, "Binding")).cloned() else { continue };
            let names = self.claim(&binding_name, &ty, true, kind);
            self.ctx.pattern_locals.insert(binding_at, names);
        }
    }

    // The locals of an `if let` or `elif let` branch: its binding's, and the
    // scratch locals its test uses.
    fn if_let_locals(&mut self, arm: NodeId, span: Span, pattern: Option<&MatchPattern>, condition: &Expr) {
        let Some(pattern) = pattern else { return };
        if matches!(pattern.kind(), MatchPatternKind::Constructor { .. }) {
            self.pattern_locals(pattern, "if let ");
        }
        let MatchPatternKind::Binding { name, .. } = pattern.kind() else { return };
        let Some(elem_type) = self.check.types.get(&type_key(condition.span().start, "IfLetBinding")).cloned() else { return };
        // The binding's locals, seen in the then-branch only (if_let_arm_to_wat):
        // after it, its name can be another variable's.
        let names = self.claim(name, &elem_type, true, "if let ");
        self.ctx.bindings.insert(arm, names);
        let uid = scratch_id(span.start);
        if matches!(condition, Expr::Index(_)) {
            // Temporary locals for bounds checking
            self.push(format!("__iflet_idx_{uid}"), "i32");
            self.ctx.locals.insert(format!("__iflet_idx_{uid}"), vec![format!("__iflet_idx_{uid}")]);
        }
        // An optional host reference is held while it is tested for null.
        if unwrap(&elem_type).as_host().is_some() {
            self.push(format!("__iflet_ref_{uid}"), "externref");
        }
        // Temporary locals for null check
        self.push(format!("__iflet_ptr_{uid}"), "i32");
        self.push(format!("__iflet_len_{uid}"), "i32");
        self.ctx.locals.insert(format!("__iflet_ptr_{uid}"), vec![format!("__iflet_ptr_{uid}")]);
        self.ctx.locals.insert(format!("__iflet_len_{uid}"), vec![format!("__iflet_len_{uid}")]);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::If(e) => {
                self.if_let_locals(e.id, e.span, e.pattern.as_ref(), &e.condition);
                self.visit_expr(&e.condition);
                self.visit_body(&e.then_branch);
                for elif in &e.elifs {
                    self.if_let_locals(elif.id, elif.span, elif.pattern.as_ref(), &elif.condition);
                    self.visit_expr(&elif.condition);
                    self.visit_body(&elif.then_branch);
                }
                if let Some(else_) = &e.else_ {
                    self.visit_body(else_);
                }
            }
            Expr::Cast(e) => self.visit_expr(&e.expr),
            Expr::Annotation(e) => self.visit_expr(&e.expr),
            Expr::Member(e) => {
                if matches!(&e.member, MemberAccess::Field { name } if &**name == "len") {
                    self.push(format!("__len_{}", scratch_id(e.span.start)), "i32");
                }
                self.visit_expr(&e.object);
            }
            Expr::Index(e) => {
                self.visit_expr(&e.object);
                self.visit_expr(&e.index);
            }
            Expr::Slice(e) => {
                for x in ["p", "n", "a", "b"] {
                    self.push(format!("__sl_{}_{}", x, scratch_id(e.span.start)), "i32");
                }
                self.visit_expr(&e.object);
                if let Some(start) = &e.start {
                    self.visit_expr(start);
                }
                if let Some(end) = &e.end {
                    self.visit_expr(end);
                }
            }
            Expr::Coalesce(e) => {
                let uid = scratch_id(e.span.start);
                let indexed = matches!(e.expr, Expr::Index(_));
                if indexed {
                    self.push(format!("__coal_idx_{uid}"), "i32");
                }
                // An optional host reference is held while it is tested for null.
                let held = self.check.types.get(&type_key(e.span.start, "CoalesceBinding")).cloned();
                if held.is_some_and(|held| unwrap(&held).as_host().is_some()) {
                    self.push(format!("__coal_ref_{uid}"), "externref");
                }
                self.push(format!("__coal_ptr_{uid}"), "i32");
                self.push(format!("__coal_len_{uid}"), "i32");
                if indexed {
                    self.ctx.locals.insert(format!("__coal_idx_{uid}"), vec![format!("__coal_idx_{uid}")]);
                }
                self.ctx.locals.insert(format!("__coal_ptr_{uid}"), vec![format!("__coal_ptr_{uid}")]);
                self.ctx.locals.insert(format!("__coal_len_{uid}"), vec![format!("__coal_len_{uid}")]);
                self.visit_expr(&e.expr);
                self.visit_expr(&e.fallback);
            }
            Expr::Array(e) => {
                let mut needs_slot_local = false;
                for elem in &e.elements {
                    // Any runtime slice element that doesn't split into (ptr, len) parts
                    // (a call, a ?? fallback, ...) goes through the scratch local.
                    if is_runtime_expr(elem, self.ctx) {
                        needs_slot_local = true;
                    }
                    self.visit_expr(elem);
                }
                if needs_slot_local {
                    self.push("__slot_len".to_string(), "i32");
                    self.ctx.locals.insert("__slot_len".to_string(), vec!["__slot_len".to_string()]);
                }
            }
            // A repeated value is compiled once per copy, with whatever scratch locals
            // it needs.
            Expr::Repeat(e) => self.visit_expr(&e.value),
            Expr::Match(e) => {
                // Where the subject is kept when it's more than a plain read.
                if let Some(subject_type) = self.check.expr_types.get(&e.subject.id()).cloned() {
                    let wasm = type_to_wasm(&subject_type);
                    if wasm.len() == 1 {
                        self.push(format!("__match_{}", scratch_id(e.span.start)), wasm[0]);
                    }
                }
                self.visit_expr(&e.subject);
                for arm in &e.arms {
                    if arm.patterns.len() == 1 {
                        self.pattern_locals(&arm.patterns[0], "match ");
                    }
                    match &arm.body {
                        ArmBody::Body(body) => self.visit_body(body),
                        ArmBody::Expr(body) => self.visit_expr(body),
                    }
                }
            }
            Expr::Group(e) => self.visit_expr(&e.expr),
            // Parentheses parse as a one-element tuple.
            Expr::Tuple(e) => {
                for el in &e.elements {
                    if let Some(value) = &el.value {
                        self.visit_expr(value);
                    }
                }
            }
            Expr::Call(e) => {
                // x.f(a) is compiled as the call f(x, a) the checker recorded for it:
                // its receiver is an argument of that call, and none of this one.
                let lowered = if matches!(e.callee, Expr::Member(_)) { self.check.calls.get(&e.id) } else { None };
                if let Some(lowered) = lowered {
                    self.visit_expr(&lowered.to_expr());
                    return;
                }
                // Integer min, max and abs use an operand twice: one that isn't a plain
                // read is kept in a scratch local.
                let operand_type = self.check.types.get(&type_key(e.span.start, "BuiltinCall")).cloned();
                if let (Expr::Ident(callee), Some(operand_type)) = (&e.callee, &operand_type) {
                    if ["min", "max", "abs"].contains(&&*callee.name) && is_integer(operand_type) {
                        let wasm_type = type_to_wasm(operand_type)[0];
                        for i in 0..e.args.len() {
                            self.push(builtin_scratch_local(&callee.name, i, e), wasm_type);
                        }
                    }
                }
                for arg in &e.args {
                    if let Some(value) = &arg.value {
                        self.visit_expr(value);
                    }
                }
            }
            Expr::Unary(e) => {
                // &items[i] with a runtime check keeps the index in a scratch local.
                if e.op == ast::UnaryOp::AddrOf && matches!(e.operand, Expr::Index(_)) {
                    let optional = self.check.expr_types.get(&e.id).is_some_and(|t| t.as_pointer().is_some_and(|p| p.optional));
                    if optional {
                        let uid = scratch_id(e.span.start);
                        self.push(format!("__addr_idx_{uid}"), "i32");
                        self.push(format!("__addr_ptr_{uid}"), "i32");
                        self.push(format!("__addr_len_{uid}"), "i32");
                    }
                }
                self.visit_expr(&e.operand);
            }
            Expr::Binary(e) => {
                self.visit_expr(&e.left);
                self.visit_expr(&e.right);
            }
            _ => {}
        }
    }

    fn visit_body(&mut self, b: &FuncBody) {
        match b {
            FuncBody::Block(block) => {
                for s in &block.stmts {
                    self.visit_stmt(s);
                }
            }
            FuncBody::Arrow(arrow) => self.visit_expr(&arrow.expr),
        }
    }
}

// A `let` without a value shares its locals with no other variable: it is
// a variable of its own, and does not start as what a loop or a `let` of
// its name before it left there (`for c in 3 { }` then `let c: u32`).
fn unshared(stmt: &P<ast::LetStmt>) -> String {
    if stmt.value.is_some() {
        String::new()
    } else {
        format!("let {} ", stmt.span.start)
    }
}

// codegen.ts:4323
pub(crate) fn collect_locals(body: &FuncBody, ctx: &mut CodegenContext, check: &ModuleCheck) -> Vec<LocalDecl> {
    let mut collector = Collector { ctx, check: check.result, locals: Vec::new() };
    collector.visit_body(body);
    collector.locals
}

// === Module Codegen ===

// codegen.ts:4625
pub(crate) fn label_data_entries(module: &ast::Module, check: &ModuleCheck, data_builder: &mut DataSectionBuilder, literal_refs: &IndexMap<Offset, DataRef>) {
    for decl in &module.decls {
        if let Declaration::Data(decl) = decl {
            let Some(sym) = check.symbol(&decl.ident) else { continue };
            // A generic and a generic type have no type
            let Some(sym_type) = sym.ty() else { continue };
            // A number written with its type is laid out as itself (0.1:f32,
            // also in parentheses)
            let mut value = decl.value.clone();
            loop {
                let inner = match &value {
                    Expr::Group(group) => Some(group.expr.clone()),
                    Expr::Tuple(tuple) if tuple.elements.len() == 1 && truthy(&tuple.elements[0].name).is_none() => tuple.elements[0].value.clone(),
                    _ => None,
                };
                let Some(inner) = inner else { break };
                value = inner;
            }
            let expr = match &decl.value {
                Expr::Annotation(annotation) => annotation.expr.clone(),
                other => other.clone(),
            };
            let found = literal_refs.get(&value.span().start).or_else(|| literal_refs.get(&expr.span().start));
            if let Some(found) = found {
                data_builder.add_label(found.ptr, &format!("{}: {}", decl.ident, type_to_string(&sym_type)));
            }
        }
        if let Declaration::Def(decl) = decl {
            if let Some(sym) = check.symbol(&decl.ident) {
                if let Symbol::Def { ty, value: ComptimeValue::DataPtr { id }, .. } = &*sym {
                    if let Some(found) = literal_refs.get(id) {
                        data_builder.add_label(found.ptr, &format!("{}: {}", decl.ident, type_to_string(&ty.get())));
                    }
                }
            }
        }
    }
}

// `  (memory ..)`, as moduleToWat and programToWat write it
fn memory_wat(mem_decl: Option<&MemoryDeclInfo>, total_size: u64) -> String {
    let implicit_min = total_size.div_ceil(65536).max(1);
    let min = match mem_decl.and_then(|m| m.min) {
        Some(min) => js_number(min),
        None => implicit_min.to_string(),
    };
    let max_str = match mem_decl.and_then(|m| m.max) {
        Some(max) => format!(" {}", js_number(max)),
        None => String::new(),
    };
    match mem_decl.and_then(|m| truthy(&m.export_name)) {
        Some(export_name) => format!("  (memory (export {}) {}{})", wat_string(export_name), min, max_str),
        None => format!("  (memory {min}{max_str})"),
    }
}

// codegen.ts:4664
/// The body of `moduleToWat`: `mod.rs`'s `module_to_wat` runs it. Makes the
/// module's `ModuleCheck`, once. Its two `throw`s, `memory_holds` and a
/// literal that cannot be laid out are `Err(CodegenError::Other(..))`.
pub(crate) fn module_wat(module: &Rc<ast::Module>, check_result: &TypeCheckResult) -> Result<String, CodegenError> {
    // What such a module's types are is known only in its program.
    if check_result.partial {
        return Err(CodegenError::Other(
            "a module that imports a generic type is compiled as part of its program: compile the program from its entry module".to_string(),
        ));
    }
    // An instance of a generic another module declares is a function of that
    // module, which no module compiled on its own exports.
    if check_result.symbols.values().any(|sym| matches!(&**sym, Symbol::Generic(g) if g.signature_only)) {
        return Err(CodegenError::Other(
            "a module that imports a generic function is compiled as part of its program: compile the program from its entry module".to_string(),
        ));
    }
    let check = ModuleCheck::new(check_result);
    // Build data section from collected literals
    let DataSectionResult { mut data_builder, literal_refs } = build_data_section(
        &check_result.literals,
        &check_result.types,
        DataSectionOptions {
            calls: Some(&check_result.calls),
            constants: Some(&check_result.constants),
            field_order: Some(&check_result.field_order),
            variants: Some(&check_result.variants),
            payloads: Some(&check_result.payloads),
            ..Default::default()
        },
    )
    .map_err(CodegenError::Other)?;
    label_data_entries(module, &check, &mut data_builder, &literal_refs);
    let data_section = data_builder.result();
    memory_holds(data_section.total_size)?;
    let total_size = data_section.total_size;
    let literal_refs: LiteralRefs = Rc::new(literal_refs);

    let mut ctx = create_context(&check, &literal_refs, None, Some(total_size));
    // The module's globals (check.globals is the context's program_globals)
    claim_globals(module, &check.symbols.borrow(), &ctx.name_map.borrow(), &mut check.globals.borrow_mut());
    let mut parts: Vec<String> = vec!["(module".to_string()];
    let has_memory = total_size > 0 || has_memory_decl(module) || uses_memory(&check);

    // Collect imports
    for decl in &module.decls {
        if let Declaration::Import(decl) = decl {
            for item in &decl.items {
                let wat_name = unnamed_import_name(item, Some(&check_result.func_names), "");
                parts.push(import_item_to_wat(&decl.module, item, &mut ctx, wat_name.as_deref()));
            }
        }
    }

    // Add memory if needed
    if has_memory {
        parts.push(memory_wat(get_memory_decl(module).as_ref(), total_size));
    }

    // Collect function declarations
    let exported = host_exports(module);
    let mut host_entries: Vec<HostEntry> = Vec::new();
    let alone = ProgramChecks::single(&check);
    let left = untested_instances(&alone, &IndexSet::default(), false).get("").cloned();
    for func in funcs_in_order(&module.decls, &check, left.as_deref()) {
        if exported.contains(&func.id) {
            let wat_name = check.func_name(&func);
            let unchecked = {
                let (func, check, literal_refs) = (func.clone(), check.clone(), literal_refs.clone());
                Box::new(move || func_to_wat(&func, &check, &literal_refs, None, None, None, Some(total_size), false))
            };
            if let Some(entry) = host_entry(&func, &check, &wat_name, parts.len(), unchecked) {
                host_entries.push(entry);
            }
        }
        parts.push(func_to_wat(&func, &check, &literal_refs, None, None, None, Some(total_size), exported.contains(&func.id))?);
        parts.extend(nested_to_wat(&FrameOwner::Func(func.clone()), &check, &literal_refs, None, Some(total_size), None)?);
    }
    let global_checks = host_global_checks(module, &mut ctx, None);
    parts.extend(host_globals_start(&global_checks));

    // Collect globals
    for decl in &module.decls {
        if let Declaration::Global(decl) = decl {
            parts.push(global_to_wat(decl, &mut ctx));
        }
        if let Declaration::Export(decl) = decl {
            if let ExportItem::Global(item) = &decl.item {
                parts.push(global_to_wat(item, &mut ctx));
            }
        }
    }

    // Collect exports (skip memory exports as they're handled inline above)
    for decl in &module.decls {
        if let Declaration::Export(decl) = decl {
            if !matches!(decl.item, ExportItem::Memory(_)) && !is_generic_export(decl) {
                parts.push(export_to_wat(decl, &mut ctx));
            }
        }
    }
    route_host_entries(&mut parts, &mut host_entries)?;

    // Data section
    if total_size > 0 {
        let data_segments = data_to_wat(&data_section);
        for seg in data_segments {
            parts.push(format!("  {seg}"));
        }
    }

    // Emit helper functions if referenced
    let helpers = wide_helpers_for(&parts.join("\n"));
    parts.extend(helpers);
    if parts.iter().any(|p| p.contains("$__mul_hi")) {
        parts.push(MUL_HI_WAT.to_string());
    }

    parts.push(")".to_string());
    Ok(tidy_raw_wat(&parts.join("\n")))
}

// codegen.ts:4773
// The functions of a module in the order they are emitted. A generic's place
// is taken by its instances, in the order of their names: the order instances
// were asked for depends on how the checker walks the program, and a fixed
// order is what lets a generic program and the same program written out by
// hand be the same file. A generic nobody called has no instances, and
// nothing is emitted for it.
/// `left`: the instances left out of the build (see untested_instances);
/// `None` for TypeScript's default, none.
pub(crate) fn funcs_in_order(decls: &[ast::Declaration], check: &ModuleCheck, left: Option<&IndexSet<Str>>) -> Vec<P<ast::FuncDecl>> {
    let mut instances_of: HashMap<NodeId, Vec<P<ast::FuncDecl>>> = HashMap::default();
    for inst in &check.instances {
        if left.is_some_and(|left| left.contains(inst.name())) {
            continue;
        }
        instances_of.entry(inst.of().id).or_default().push(inst.decl().clone());
    }
    let mut funcs: Vec<P<ast::FuncDecl>> = Vec::new();
    for decl in decls {
        let func = match decl {
            Declaration::Func(func) => func,
            Declaration::Export(export) => match &export.item {
                ExportItem::Func(func) => func,
                _ => continue,
            },
            _ => continue,
        };
        if !is_generic_decl(func) {
            funcs.push(func.clone());
            continue;
        }
        let mut instances = instances_of.get(&func.id).cloned().unwrap_or_default();
        // JavaScript's `<` on strings: by UTF-16 unit. No two instances of a
        // generic have one name.
        instances.sort_by(|a, b| a.ident.as_deref().unwrap_or("").encode_utf16().cmp(b.ident.as_deref().unwrap_or("").encode_utf16()));
        funcs.extend(instances);
    }
    funcs
}

// codegen.ts:4802
// The instances of each module (by path) that are left out of the build:
// those that only tests outside it asked for (`tested`: the modules whose
// tests are in it), and the instances only those ask for, however deep. An
// instance given a function a test declares, or imports, or a nested
// function of one, is asked for by that test alone, and one given a nested
// function of an instance by that instance; an imported module's tests are
// checked with the program's and not built (12.4, 12.5). `without_tests`: the
// build without tests, which has no module only tests import, and so none
// of the instances only those modules' code asks for (askedBy.program).
/// By path, the names of the instances left out. TypeScript's default:
/// `without_tests = false`. A set of instances is by `InstanceInfo::key()`.
pub(crate) fn untested_instances(check_results: &ProgramChecks, tested: &IndexSet<Str>, without_tests: bool) -> IndexMap<Str, Rc<IndexSet<Str>>> {
    let mut kept: HashSet<*const checker::Instance> = HashSet::default();
    let mut queue: Vec<InstanceInfo> = Vec::new();
    let keep = |inst: &InstanceInfo, kept: &mut HashSet<*const checker::Instance>, queue: &mut Vec<InstanceInfo>| {
        if !kept.insert(inst.key()) {
            return;
        }
        queue.push(inst.clone());
    };
    for result in check_results.results.values() {
        for inst in &result.instances {
            let asked_by = inst.asked_by();
            if (if without_tests { asked_by.program.get() } else { asked_by.module.get() }) || asked_by.tests.borrow().iter().any(|path| tested.contains(path)) {
                keep(inst, &mut kept, &mut queue);
            }
        }
    }
    while let Some(inst) = queue.pop() {
        for next in inst.requests() {
            keep(&next, &mut kept, &mut queue);
        }
    }
    check_results
        .results
        .iter()
        .map(|(path, result)| (path.clone(), Rc::new(result.instances.iter().filter(|inst| !kept.contains(&inst.key())).map(|inst| inst.name().clone()).collect::<IndexSet<Str>>())))
        .collect()
}

// codegen.ts:4826
// What becomes of each literal of a module in a build, by its id: laid out
// with the program's data; laid out after all of it, in a test build, for
// what only the tests built use (a test's own, and an instance's that only
// they ask for), so that the program's data keeps the addresses it has in
// the build without tests (9.0); or not laid out at all, for what the build
// leaves out (the tests of a module whose tests are not built, and the
// instances only those ask for, 12.4, 12.5).
pub(crate) fn literal_fates<'a>(
    module: Option<&Rc<ast::Module>>,
    result: &ModuleCheck<'a>,
    left: Option<Rc<IndexSet<Str>>>,
    tested: bool,
    test_build: bool,
    check_results: &ProgramChecks<'a>,
) -> Box<dyn Fn(Offset) -> LiteralFate + 'a> {
    if !test_build {
        return Box::new(|_| LiteralFate::Program);
    }
    // The instances a build without tests has
    let without_tests = untested_instance_set(check_results, result);
    let tests: Vec<Span> = module
        .map(|module| {
            module
                .decls
                .iter()
                .filter_map(|decl| match decl {
                    Declaration::Test(test) => Some(test.span),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let result: &'a TypeCheckResult = result.result;
    Box::new(move |id| {
        if id >= INSTANCE_STRIDE {
            let index = (id / INSTANCE_STRIDE) as usize - 1;
            let Some(inst) = result.instances.get(index) else { return LiteralFate::Program };
            if left.as_ref().is_some_and(|left| left.contains(inst.name())) {
                return LiteralFate::None;
            }
            return if without_tests.contains(inst.name()) { LiteralFate::Late } else { LiteralFate::Program };
        }
        if !tests.iter().any(|span| id >= span.start && id < span.end) {
            return LiteralFate::Program;
        }
        if tested {
            LiteralFate::Late
        } else {
            LiteralFate::None
        }
    })
}

// codegen.ts:4853
// The instances of a module that a build without tests leaves out: those
// only tests, and modules only tests import, ask for
/// Kept in `check_results.without_tests` (TypeScript's `withoutTestsCache`),
/// by `result.result as *const TypeCheckResult`.
pub(crate) fn untested_instance_set(check_results: &ProgramChecks, result: &ModuleCheck) -> Rc<IndexSet<Str>> {
    let cached = check_results.without_tests.borrow().clone();
    let found = match cached {
        Some(found) => found,
        None => {
            let left = untested_instances(check_results, &IndexSet::default(), true);
            let found: HashMap<*const TypeCheckResult, Rc<IndexSet<Str>>> =
                check_results.results.iter().map(|(path, r)| (r.result as *const TypeCheckResult, left.get(path).cloned().unwrap_or_default())).collect();
            let found = Rc::new(found);
            *check_results.without_tests.borrow_mut() = Some(found.clone());
            found
        }
    };
    found.get(&(result.result as *const TypeCheckResult)).cloned().unwrap_or_default()
}

// codegen.ts:4866
// A generic is never exported to the host: there is no one function to
// export, and a generic type is not there at run time at all. Its `export`
// only makes it importable by other source modules.
pub(crate) fn is_generic_export(decl: &P<ast::ExportDecl>) -> bool {
    match &decl.item {
        ExportItem::TypeFunc(_) => true,
        ExportItem::Func(func) => is_generic_decl(func),
        _ => false,
    }
}

// JavaScript's `String.prototype.trim`: white space and line ends
fn js_trim(text: &str) -> &str {
    fn is_space(c: char) -> bool {
        matches!(
            c,
            '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
        )
    }
    text.trim_matches(is_space)
}

// codegen.ts:4870
pub(crate) fn tidy_raw_wat(wat: &str) -> String {
    // The lines, each with its indent, joined by newlines and ended by one
    let mut out = String::with_capacity(wat.len() + wat.len() / 8);
    let mut first = true;
    let mut push = |out: &mut String, indent: &str, line: &str| {
        if !first {
            out.push('\n');
        }
        first = false;
        out.push_str(indent);
        out.push_str(line);
    };
    let mut in_func = false;
    for line in wat.split('\n') {
        let trimmed = js_trim(line);
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("(func ") {
            in_func = true;
            push(&mut out, "  ", trimmed);
            continue;
        }
        if in_func && trimmed == ")" {
            push(&mut out, "  ", ")");
            in_func = false;
            continue;
        }
        if trimmed.starts_with("(module") || trimmed == ")" {
            push(&mut out, "", trimmed);
            continue;
        }
        push(&mut out, if in_func { "    " } else { "  " }, trimmed);
    }
    out.push('\n');
    out
}

// codegen.ts:4885
pub(crate) fn uses_memory(check: &ModuleCheck) -> bool {
    for (key, ty) in &check.result.types {
        // The operand of a sizeof is a type the program names, not a value it has.
        if key.ends_with(":SizeofType") {
            continue;
        }
        // The type of a name where a for, an if let or a pattern's named part
        // binds it is there for the editor: the value it is bound to is
        // recorded where it is.
        if key.ends_with(":Binding") {
            continue;
        }
        let u = unwrap(ty);
        if matches!(&*u, ResolvedType::Pointer(_) | ResolvedType::Slice(_)) {
            return true;
        }
    }
    false
}

// codegen.ts:4924
// The tests of the build, numbered in the order of each file's source, a
// group before the tests it holds, as the checker numbers them (test_ids):
// the function of test n is $__test<n> in the WAT, and in a module other
// than the entry the module's prefix comes first, as on its other names
// (`prefix`). What a test declares is named under it: a function
// $__test<n>.<name>, a nested function of the test $__test<n>.<name> too,
// a function it imports from the host $__test<n>.<name> and a host global's
// wasm globals so too, named apart as a module's are (claim_global_names). So
// no two tests' names meet, whatever the tests are called and whatever they
// declare, and none meets a name of the program's: the entry module's begin
// with a letter, another module's with its tag and $, and the compiler's
// helpers are not __test and a digit. A function or global a test imports
// from another module is that module's, in the WAT once whatever names the
// tests give it.
/// `source_import_names(decl, path)`: what each item of an import from
/// another source module is in the WAT, in the order of the items it found
/// (TypeScript's `Map<AST.ImportItem, string>`, which is only walked).
/// `globals` is the program's (`ProgramChecks::globals`), which it adds to.
pub(crate) fn test_build_names(
    tested: &IndexSet<Str>,
    modules: &indexmap::IndexMap<String, LoadedModule>,
    check_results: &ProgramChecks,
    source_import_names: &mut dyn FnMut(&P<ast::ImportDecl>, &str) -> Vec<(P<ast::ImportItem>, String)>,
    globals: &GlobalNames,
    prefix: &mut dyn FnMut(&str) -> String,
) -> TestBuildNames {
    #[allow(clippy::too_many_arguments)]
    fn visit(
        path: &str,
        test: &P<ast::TestDecl>,
        ids: &NodeMap<P<ast::TestDecl>, Str>,
        names: &mut TestBuildNames,
        check_results: &ProgramChecks,
        source_import_names: &mut dyn FnMut(&P<ast::ImportDecl>, &str) -> Vec<(P<ast::ImportItem>, String)>,
        globals: &GlobalNames,
        prefix: &mut dyn FnMut(&str) -> String,
    ) {
        let own: String = ids.get(test).map(|id| id.to_string()).unwrap_or_default();
        let module_prefix = prefix(path);
        let id = if !module_prefix.is_empty() { format!("{module_prefix}${own}") } else { own };
        names.ids.insert(test.id, id.clone());
        let mut claimed: HashSet<String> = HashSet::default();
        for item in &test.children {
            if let TestItem::Test(child) = item {
                visit(path, child, ids, names, check_results, source_import_names, globals, prefix);
            }
            let TestItem::Import(item) = item else { continue };
            if is_source_import(&item.module) {
                for (imported, wat) in source_import_names(item, path) {
                    names.imports.insert(imported.id, wat);
                }
                continue;
            }
            for imported in &item.items {
                if let ImportItemKind::Func(func) = &imported.item {
                    let known: String = match &func.ident {
                        Some(ident) => ident.to_string(),
                        None => unnamed_import_wat(&imported.name),
                    };
                    names.imports.insert(imported.id, format!("{id}.{known}"));
                }
                if let ImportItemKind::Global(global) = &imported.item {
                    let ident = &global.ident;
                    let sym = check_results.get(path).and_then(|result| result.symbol(ident));
                    let ty: Ty = match sym.as_deref() {
                        Some(Symbol::Global { ty, .. }) => ty.get(),
                        _ => resolve_ast_type(&global.ty),
                    };
                    let wasm_globals: Vec<String> = claim_global_names(ident, &ty, &mut claimed).iter().map(|w| format!("{id}.{w}")).collect();
                    globals.borrow_mut().insert(format!("{id}.{ident}"), wasm_globals);
                    names.imports.insert(imported.id, format!("{id}.{ident}"));
                }
            }
        }
    }
    let mut names = TestBuildNames::default();
    for path in tested {
        let decls: &[Declaration] = modules.get(&**path).map_or(&[][..], |loaded| &loaded.module.decls[..]);
        let ids = test_ids(decls);
        for decl in decls {
            if let Declaration::Test(decl) = decl {
                visit(path, decl, &ids, &mut names, check_results, source_import_names, globals, prefix);
            }
        }
        for test in tests_to_run(decls) {
            names.exports.insert(test.decl.id, test.export_name);
        }
    }
    names
}

// codegen.ts:4967
// The name a test knows what an import imports by
pub(crate) fn imported_as(item: &P<ast::ImportItem>) -> Option<Str> {
    match &item.item {
        ImportItemKind::Func(func) => Some(func.ident.clone().unwrap_or_else(|| item.name.clone())),
        ImportItemKind::Global(global) => Some(global.ident.clone()),
        _ => None,
    }
}

// codegen.ts:4974
// A test's function and what it declares, named as test_build_names says.
pub(crate) fn emit_test_decl(
    decl: &P<ast::TestDecl>,
    ctx: &mut CodegenContext,
    check: &ModuleCheck,
    literal_refs: &LiteralRefs,
    names: &TestBuildNames,
    parts: &mut Vec<String>,
) -> Result<(), CodegenError> {
    let wat_id: String = names.ids.get(&decl.id).cloned().unwrap_or_default();

    // Process defs and data decls first so they're available to functions and
    // statements: in this test and the tests it holds alone, so what the name
    // was is put back after it (another test's function of the name is found
    // by it, func_to_wat)
    let mut shadowed: IndexMap<Str, Option<Sym>> = IndexMap::default();
    for item in &decl.children {
        let (ident, start) = match item {
            TestItem::Def(item) => (&item.ident, item.span.start),
            TestItem::Data(item) => (&item.ident, item.span.start),
            _ => continue,
        };
        let def_key = format!("{ident}${start}");
        let sym = check.symbol(&def_key).or_else(|| check.symbol(ident));
        if !shadowed.contains_key(ident) {
            shadowed.insert(ident.clone(), ctx.symbol(ident));
        }
        if let Some(sym) = sym {
            ctx.symbols.borrow_mut().insert(ident.clone(), sym);
        }
    }

    // Separate children into declarations (shared) and test cases (leaf)
    let mut stmts: Vec<Statement> = Vec::new();
    let mut has_nested_tests = false;
    let name_map = ctx.name_map.clone();
    let symbols = ctx.symbols.clone();

    for item in &decl.children {
        match item {
            TestItem::Test(_) => has_nested_tests = true,
            TestItem::Import(item) => {
                // Emitted with the module's imports; here the test's name for each
                // is its name in the WAT
                for imported in &item.items {
                    let local = imported_as(imported);
                    let wat = names.imports.get(&imported.id);
                    // One that cannot be called is left out: its name can be a key of
                    // another declaration, a nested function's path (unnamed_import_wat).
                    if let ImportItemKind::Func(func) = &imported.item {
                        if truthy(&func.ident).is_none() && unnamed_import_wat(&imported.name) != *imported.name {
                            continue;
                        }
                    }
                    if let (Some(local), Some(wat)) = (local, wat) {
                        name_map.borrow_mut().insert(local.to_string(), wat.clone());
                    }
                }
            }
            TestItem::Stmt(Statement::Func(item)) => {
                // One that uses the test's variables is a nested function of the
                // test's function, emitted after it (N36)
                if check.nested.contains_key(&item.id) {
                    continue;
                }
                // A function without a name is left out, as at module level (Not
                // implemented, reference 3.4): nothing can call it.
                let Some(ident) = truthy(&item.ident) else { continue };
                let wat_name = format!("{wat_id}.{ident}");
                name_map.borrow_mut().insert(ident.to_string(), wat_name.clone());
                parts.push(func_to_wat(item, check, literal_refs, Some(&name_map), Some(&wat_name), Some(&symbols), ctx.data_section_size, false)?);
                parts.extend(nested_to_wat(&FrameOwner::Func(item.clone()), check, literal_refs, Some(&name_map), ctx.data_section_size, Some(&symbols))?);
            }
            TestItem::Def(_) | TestItem::Data(_) => {
                // Already processed above
            }
            TestItem::Stmt(Statement::TypeFunc(_)) => {
                // The checker has refused it: a generic type is declared at module level
            }
            TestItem::Stmt(stmt) => stmts.push(stmt.clone()),
        }
    }

    if has_nested_tests {
        // Group: recurse into nested tests
        for item in &decl.children {
            if let TestItem::Test(item) = item {
                emit_test_decl(item, ctx, check, literal_refs, names, parts)?;
            }
        }
    } else if let Some(test_name) = truthy(&decl.name) {
        // Leaf test: emit as a function, which the test runner calls, also one
        // that holds only declarations (tests_to_run lists every named leaf test)
        ctx.test_mode = true;
        // Its locals are its own, named as a function's are (claim_locals).
        ctx.locals = IndexMap::default();
        ctx.claimed = HashMap::default();
        ctx.bindings = HashMap::default();
        // Collect locals first: codegen looks up how multi-value locals flatten.
        let raw_locals = collect_test_locals(&stmts, ctx, check);
        let test_body = FuncBody::Block(Rc::new(ast::Block { id: ast::fresh_id(), stmts: stmts.clone(), span: decl.span }));
        let write = |ctx: &mut CodegenContext, shallow: bool| {
            ctx.scratch = Vec::new();
            ctx.shallow = shallow;
            body_to_wat(&test_body, ctx, false, false, None)
        };
        // As func_to_wat does: code nested too deep is written again to nest less.
        let mut body = write(ctx, false);
        if control_depth(&body) > MAX_NESTED_DEPTH || nesting_of(&body) > MAX_NESTING {
            body = write(ctx, true);
        }
        ctx.shallow = false;
        check_nesting(&body, &format!("test {}", json_string(test_name)), decl.span.start)?;
        ctx.test_mode = false;
        let mut seen: HashSet<String> = HashSet::default();
        let locals: Vec<LocalDecl> = raw_locals.into_iter().chain(ctx.scratch.iter().cloned()).filter(|l| seen.insert(l.name.clone())).collect();
        let local_str = declare_used_locals(&locals, &body, " ");
        // The name as a string literal would be written: a comment ends at a line end.
        let test_label = format!(" ;; test {}", json_string(test_name));
        parts.push(format!("(func ${wat_id} {local_str}{test_label}\n  {body}\n)"));
        parts.push(format!("  (export \"{}\" (func ${}))", names.exports.get(&decl.id).map_or("undefined", |n| n.as_str()), wat_id));
    }
    // The nested functions of the test's statements, after its function. A
    // group's and an anonymous test's are emitted too, though their statements
    // never run: an instance may have been given one (N36, N37).
    parts.extend(nested_to_wat(&FrameOwner::Test(decl.clone()), check, literal_refs, Some(&name_map), ctx.data_section_size, Some(&symbols))?);
    for (name, sym) in shadowed {
        match sym {
            Some(sym) => {
                ctx.symbols.borrow_mut().insert(name, sym);
            }
            None => {
                ctx.symbols.borrow_mut().shift_remove(&name);
            }
        }
    }
    Ok(())
}

// codegen.ts:5087
pub(crate) fn collect_test_locals(stmts: &[Statement], ctx: &mut CodegenContext, check: &ModuleCheck) -> Vec<LocalDecl> {
    let fake_body = FuncBody::Block(Rc::new(ast::Block { id: ast::fresh_id(), stmts: stmts.to_vec(), span: Span::new(0, 0) }));
    collect_locals(&fake_body, ctx, check)
}

// codegen.ts:5096
pub(crate) fn has_memory_decl(module: &ast::Module) -> bool {
    for decl in &module.decls {
        match decl {
            Declaration::Memory(_) => return true,
            Declaration::Export(export) if matches!(export.item, ExportItem::Memory(_)) => return true,
            _ => {}
        }
    }
    false
}

// codegen.ts:5104
pub(crate) fn get_memory_decl(module: &ast::Module) -> Option<MemoryDeclInfo> {
    for decl in &module.decls {
        if let Declaration::Memory(decl) = decl {
            return Some(MemoryDeclInfo { export_name: None, min: decl.min, max: decl.max });
        }
        if let Declaration::Export(decl) = decl {
            if let ExportItem::Memory(item) = &decl.item {
                return Some(MemoryDeclInfo { export_name: Some(decl.name.clone()), min: item.min, max: item.max });
            }
        }
    }
    None
}

// codegen.ts:5118
// `wat_name`: the name in the WAT, where it is not the name the module knows
// the import by (an import a test declares).
pub(crate) fn import_item_to_wat(module_name: &str, item: &P<ast::ImportItem>, ctx: &mut CodegenContext, wat_name: Option<&str>) -> String {
    match &item.item {
        ImportItemKind::Func(imp) => {
            let name: Str = ctx.func_names.get_id(imp.id).cloned().or_else(|| imp.ident.clone()).unwrap_or_else(|| item.name.clone());
            // Get function type from signature
            let mut params: Vec<String> = Vec::new();
            let mut results: Vec<&'static str> = Vec::new();
            // The types are the checker's, part by part: a type that is a name (a
            // `type`, an applied generic type) is known only there, and read off the
            // syntax it would be no value at all. The import's own: by name, it can
            // be a test's function or import of the name (#74).
            let sym = ctx.func_syms.get_id(imp.id).cloned().or_else(|| ctx.symbol(&name));
            let sym_type: Option<Ty> = match sym.as_deref() {
                Some(Symbol::Func(f)) => Some(f.ty.get()),
                _ => None,
            };
            let checked = |params: bool, index: usize, count: usize, ast: &Type| -> Ty {
                let fields: &[ResolvedField] = match sym_type.as_deref().and_then(|t| t.as_func()) {
                    Some(f) => {
                        if params {
                            &f.params
                        } else {
                            &f.returns
                        }
                    }
                    None => &[],
                };
                if fields.len() == count {
                    fields[index].ty.clone()
                } else {
                    resolve_ast_type(ast)
                }
            };

            // Parse input type for params
            let mut own: HashMap<String, String> = HashMap::default();
            if let Type::Composite(input) = &imp.signature.input {
                let fields = &input.fields;
                for (index, field) in fields.iter().enumerate() {
                    let resolved = checked(true, index, fields.len(), &field.ty);
                    let flattened = flatten_type(&resolved);
                    if let Some(ident) = truthy(&field.ident) {
                        // Named as a function's params are, so that no two are named alike.
                        let names = claim_locals(&mut own, ident, &resolved, None, true, "");
                        for (i, f) in flattened.iter().enumerate() {
                            params.push(format!("(param ${} {})", names.get(i).map_or("undefined", |n| n.as_str()), f.wasm_type));
                        }
                    } else {
                        for f in &flattened {
                            params.push(format!("(param {})", f.wasm_type));
                        }
                    }
                }
            }

            // Parse output type for results
            if let Type::Composite(output) = &imp.signature.output {
                let fields = &output.fields;
                for (index, field) in fields.iter().enumerate() {
                    results.extend(type_to_wasm(&checked(false, index, fields.len(), &field.ty)));
                }
            } else {
                results.extend(type_to_wasm(&checked(false, 0, 1, &imp.signature.output)));
            }

            let params_str = params.join(" ");
            let results_str = if !results.is_empty() { format!("(result {})", results.join(" ")) } else { String::new() };

            let func_name: String = match wat_name {
                Some(wat_name) => wat_name.to_string(),
                None => ctx.wat_name(&name),
            };
            format!("  (import {} {} (func ${} {} {}))", wat_string(module_name), wat_string(&item.name), func_name, params_str, results_str)
        }

        ImportItemKind::Global(imp) => {
            // As exported: one wasm global per value, named with its part's suffix.
            let sym = ctx.symbol(&imp.ident);
            let ty: Ty = match sym.as_deref() {
                Some(Symbol::Global { ty, .. }) => ty.get(),
                _ => resolve_ast_type(&imp.ty),
            };
            let wasm_types = type_to_wasm(&ty);
            let names = global_names(&imp.ident, &ty, ctx, wat_name);
            flat_suffixes(&ty)
                .iter()
                .enumerate()
                .map(|(i, suffix)| {
                    format!(
                        "  (import {} {} (global ${} {}))",
                        wat_string(module_name),
                        wat_string(&format!("{}{}", item.name, suffix)),
                        names.get(i).map_or("undefined", |n| n.as_str()),
                        wasm_types.get(i).copied().unwrap_or("undefined")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }

        _ => String::new(),
    }
}

// codegen.ts:5193
// A global is one wasm global per wasm value of its type: a slice, struct or
// wide integer global is several, each with its part of the initializer.
pub(crate) fn global_to_wat(decl: &P<ast::GlobalDecl>, ctx: &mut CodegenContext) -> String {
    let name = pattern_ident(&decl.pattern);
    // Refused: TypeScript threw there
    if !matches!(decl.pattern, Pattern::Ident(_)) {
        return String::new();
    }
    let Some(ty) = ctx.types.get(&type_key(decl.pattern.span().start, decl.pattern.kind())).cloned() else {
        panic!("Missing type for global '{}' at offset {}", name, decl.span.start)
    };
    let wasm_types = type_to_wasm(&ty);
    // The initializer is one constant instruction for each wasm value: expr_to_wat
    // emits the checker's value for each constant in it.
    let init = match &decl.value {
        Some(value) => expr_to_wat(value, ctx),
        None => wasm_types.iter().map(|wt| zero_of(wt)).collect::<Vec<_>>().join(" "),
    };
    let Some(inits) = try_split_multi_value(&init, wasm_types.len()) else {
        // What the initializer could not be written as was refused already
        if refused() {
            return String::new();
        }
        panic!("global '{}' needs a constant for each of its {} values", name, wasm_types.len())
    };

    global_names(&name, &ty, ctx, None)
        .iter()
        .enumerate()
        .map(|(i, n)| format!("  (global ${} (mut {}) {})", n, wasm_types.get(i).copied().unwrap_or("undefined"), inits.get(i).map_or("undefined", |init| init.as_str())))
        .collect::<Vec<_>>()
        .join("\n")
}

// BigInt.asUintN(bits, value)
fn as_uint_n(bits: u32, value: &BigInt) -> BigInt {
    value & ((BigInt::from(1) << bits) - 1)
}

// BigInt.asIntN(bits, value)
fn as_int_n(bits: u32, value: &BigInt) -> BigInt {
    let low = as_uint_n(bits, value);
    if bits > 0 && low >= (BigInt::from(1) << (bits - 1)) {
        low - (BigInt::from(1) << bits)
    } else {
        low
    }
}

// codegen.ts:5213
// A constant's value as an instruction of a type held in one wasm value, or
// as the i64 parts of a wide integer, least significant first.
pub(crate) fn constant_to_wat(value: &ComptimeValue, ty: &Ty) -> Option<String> {
    let wide = wide_int_parts(ty);
    if wide > 0 {
        if let ComptimeValue::Int { value } = value {
            return Some((0..wide).map(|i| format!("(i64.const {})", as_int_n(64, &(value.clone() >> (i * 64))))).collect::<Vec<_>>().join(" "));
        }
    }
    if type_to_wasm(ty).len() != 1 {
        return None;
    }
    if unwrap(ty).as_host().is_some() {
        return Some("(ref.null extern)".to_string());
    }
    let wt = type_to_wasm_single(ty);
    match value {
        ComptimeValue::Bool { value } => return Some(format!("(i32.const {})", if *value { 1 } else { 0 })),
        ComptimeValue::DataPtr { .. } | ComptimeValue::Type { .. } | ComptimeValue::Func { .. } => return None,
        ComptimeValue::Int { .. } | ComptimeValue::Float { .. } => {}
    }
    if wt == "f32" || wt == "f64" {
        let v: f64 = match value {
            ComptimeValue::Float { value, f32 } => {
                if wt == "f32" {
                    f32_of(*value, *f32)
                } else {
                    *value
                }
            }
            ComptimeValue::Int { value } => {
                let number = bigint_to_number(value);
                if wt == "f32" {
                    number as f32 as f64
                } else {
                    number
                }
            }
            _ => return None,
        };
        return Some(format!("({}.const {})", wt, float_text(v)));
    }
    let ComptimeValue::Int { value } = value else { return None };
    // A complement or a sub-word value: the bits it has in this type.
    let bits = primitive_byte_size(ty).unwrap_or(4) * 8;
    Some(format!("({}.const {})", wt, if is_signed(ty) { as_int_n(bits, value) } else { as_uint_n(bits, value) }))
}

// codegen.ts:5234
pub(crate) fn export_to_wat(decl: &P<ast::ExportDecl>, ctx: &mut CodegenContext) -> String {
    let name = &decl.name;

    match &decl.item {
        ExportItem::Func(item) => {
            let func_name: Str = ctx.func_names.get_id(item.id).cloned().or_else(|| item.ident.clone()).unwrap_or_else(|| Str::from("anonymous"));
            let wat_name = ctx.wat_name(&func_name);
            format!("  (export {} (func ${}))", wat_string(name), wat_name)
        }

        ExportItem::Global(item) => {
            // Each wasm global of a multi-value global is exported under the name
            // with its part's suffix: order_ptr, order_len.
            let global_name = pattern_ident(&item.pattern);
            // Refused: TypeScript threw there
            if !matches!(item.pattern, Pattern::Ident(_)) {
                return String::new();
            }
            let ty = ctx.types.get(&type_key(item.pattern.span().start, item.pattern.kind())).cloned();
            let suffixes = match &ty {
                Some(ty) => flat_suffixes(ty),
                None => vec![String::new()],
            };
            let wat_name = ctx.wat_name(&global_name);
            let names = match &ty {
                Some(ty) => global_names(&global_name, ty, ctx, None),
                None => vec![wat_name],
            };
            suffixes
                .iter()
                .enumerate()
                .map(|(i, suffix)| format!("  (export {} (global ${}))", wat_string(&format!("{name}{suffix}")), names.get(i).map_or("undefined", |n| n.as_str())))
                .collect::<Vec<_>>()
                .join("\n")
        }

        ExportItem::Memory(_) => format!("  (export {} (memory 0))", wat_string(name)),

        _ => String::new(),
    }
}

// codegen.ts:5262
/// `global destructuring is not supported yet` is `refuse`d (see `mod.rs`):
/// give back an empty name.
pub(crate) fn pattern_ident(pattern: &Pattern) -> String {
    if let Pattern::Ident(pattern) = pattern {
        return pattern.name.to_string();
    }
    refuse("global destructuring is not supported yet");
    String::new()
}

// codegen.ts:5268
// Helper to convert AST type to resolved type (simplified)
pub(crate) fn resolve_ast_type(ty: &Type) -> Ty {
    match ty {
        // The parser makes a PrimitiveType of a primitive's name only
        Type::Primitive(t) => match PrimitiveName::from_name(&t.name) {
            Some(name) => primitive(name, None),
            None => types::void(),
        },
        Type::Pointer(t) => types::pointer(resolve_ast_type(&t.pointee), false, false, false),
        Type::Indexed(t) => {
            // Every type codegen needs comes from the checker by now; a length
            // that is an expression is only known there.
            if t.size == IndexedSize::Expr {
                panic!("an array length written as an expression is resolved by the checker");
            }
            let element = resolve_ast_type(&t.element);
            let many_pointer = t.many_pointer.unwrap_or(false);
            // Slice: []T (size is null, not many-pointer)
            if t.size == IndexedSize::None && !many_pointer {
                return types::slice(element, false, false);
            }
            // Array: [N]T, [_]T, [*]T, etc.
            let sizes: Option<Vec<ArraySize>> = match &t.size {
                // Many-pointer [*]T - null sizes
                IndexedSize::None => None,
                IndexedSize::Inferred => Some(vec![ArraySize::Inferred]),
                IndexedSize::Number(n) => Some(vec![ArraySize::Fixed(*n)]),
                IndexedSize::Numbers(sizes) => Some(sizes.iter().map(|n| ArraySize::Fixed(*n)).collect()),
                IndexedSize::Comptime | IndexedSize::Expr => None,
            };
            types::array(element, sizes)
        }
        Type::Composite(t) => {
            // (u32) is u32
            let ungrouped = ungrouped_type(ty);
            if ungrouped.id() != ty.id() {
                return resolve_ast_type(&ungrouped);
            }
            types::tuple(t.fields.iter().map(|f| types::field(f.ident.as_deref(), resolve_ast_type(&f.ty))).collect())
        }
        Type::Func(t) => types::func(type_to_fields(&resolve_ast_type(&t.input)), type_to_fields(&resolve_ast_type(&t.output))),
        _ => types::void(),
    }
}

// codegen.ts:5330
pub(crate) fn type_to_fields(t: &Ty) -> Vec<ResolvedField> {
    match &**t {
        ResolvedType::Void => Vec::new(),
        ResolvedType::Tuple(tuple) => tuple.fields.clone(),
        _ => vec![types::field(None, t.clone())],
    }
}

// === Multi-module Codegen ===

// codegen.ts:5340
/// `basename(filePath, '.ents')`, with what is no letter, digit or `_` as `_`
pub(crate) fn module_prefix(file_path: &str) -> String {
    // Node's basename with an extension: a name that is all extension keeps
    // it, but for a path that is nothing else
    let base = if file_path == ".ents" {
        ""
    } else {
        let base = basename(file_path);
        match base.strip_suffix(".ents") {
            Some(stem) if !stem.is_empty() => stem,
            _ => base,
        }
    };
    // By UTF-16 unit, as the regex is
    let mut out = String::new();
    for c in base.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('_');
            }
        }
    }
    out
}

// codegen.ts:5347
// A name an import or an export gives, as a WAT string: printable ASCII as it
// is, and a quote, a backslash and each byte of anything else as \hh, so
// that any text the source spells is the name in the module (7.1, 7.2)
pub(crate) fn wat_string(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if (0x20..0x7f).contains(&byte) && byte != 0x22 && byte != 0x5c {
            out.push(byte as char);
        } else {
            out.push_str(&format!("\\{byte:02x}"));
        }
    }
    format!("\"{out}\"")
}

// codegen.ts:5362
// The WAT name of a function import without a local name, given the name the
// checker knows it by. Where that is an identifier the import is called by
// it, and it is the import's WAT name too. Any other name cannot be called
// (7.1) and can be any text: a nested function's path (console.log), the
// name of a test's function (__test1), a space (two words). Such an import
// is named with a % first, which no other WAT name has, and with each
// character a WAT name does not hold, and each %, written as %XX.
pub(crate) fn unnamed_import_wat(known: &str) -> String {
    if is_callable_name(known) {
        return known.to_string();
    }
    let mut out = String::from("%");
    let mut utf8 = [0u8; 4];
    for c in known.chars() {
        // [^A-Za-z0-9!#&'*+\-./:<=>?@^_`|~], by code point
        if c.is_ascii_alphanumeric() || "!#&'*+-./:<=>?@^_`|~".contains(c) {
            out.push(c);
        } else {
            for b in c.encode_utf8(&mut utf8).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

// codegen.ts:5373
// The WAT name of a module's host import of a function, where it has no
// local name that is an identifier (see unnamed_import_wat), with the module's
// prefix. It is given to import_item_to_wat as it is: the name the checker knows
// the import by can be another declaration's key in the module's name map (a
// nested function's path, console.log).
pub(crate) fn unnamed_import_name(item: &P<ast::ImportItem>, func_names: Option<&NodeMap<FuncLike, Str>>, prefix: &str) -> Option<String> {
    // One whose name can be called is called by the name the checker knows it
    // by (now, or now:i32 where functions share the name), as its calls are
    let ImportItemKind::Func(func) = &item.item else { return None };
    if truthy(&func.ident).is_some() || is_callable_name(&item.name) {
        return None;
    }
    // The checker knows one that cannot be called with a % first (callableName)
    let name: &str = func_names.and_then(|names| names.get_id(func.id)).unwrap_or(&item.name);
    let known = name.strip_prefix('%').unwrap_or(name);
    let wat = unnamed_import_wat(known);
    if wat == known {
        return None;
    }
    Some(if !prefix.is_empty() { format!("{prefix}${wat}") } else { wat })
}

// What each item of an import from another source module is in the WAT: the
// other module's function or global (programToWat's sourceImportNames).
fn source_import_names(
    per_module_name_map: &IndexMap<String, IndexMap<String, String>>,
    per_module_exports: &IndexMap<String, IndexMap<String, String>>,
    decl: &P<ast::ImportDecl>,
    path: &str,
) -> Vec<(P<ast::ImportItem>, String)> {
    let mut found: Vec<(P<ast::ImportItem>, String)> = Vec::new();
    let dep_path = resolve_module_path(&decl.module, path);
    let Some(dep_names) = per_module_name_map.get(&dep_path) else { return found };
    for item in &decl.items {
        let mangled: Option<&String> = match &item.item {
            ImportItemKind::Func(_) => per_module_exports.get(&dep_path).and_then(|exports| exports.get(&*item.name)).or_else(|| dep_names.get(&*item.name)),
            ImportItemKind::Global(_) => dep_names.get(&*item.name),
            _ => None,
        };
        if let Some(mangled) = mangled.filter(|m| !m.is_empty()) {
            found.push((item.clone(), mangled.clone()));
        }
    }
    found
}

// codegen.ts:5385
/// The body of `programToWat`: `mod.rs`'s `program_to_wat` runs it. Makes
/// the program's `ProgramChecks`, once (`ProgramChecks::new`), and reads
/// every `checkResults.get(path)` from it. "Multiple memory declarations",
/// `memory_holds` and a literal that cannot be laid out are
/// `Err(CodegenError::Other(..))`.
pub(crate) fn program_wat(
    modules: &indexmap::IndexMap<String, LoadedModule>,
    check_results: &IndexMap<Str, TypeCheckResult>,
    entry_path: &str,
    options: &mut ProgramOptions,
) -> Result<String, CodegenError> {
    let checks = ProgramChecks::new(check_results);
    let include_tests = options.include_tests;
    // The modules whose tests are built: only their test blocks' imports are
    // part of the program.
    let tested: IndexSet<Str> = if include_tests {
        match &options.test_files {
            Some(files) => files.iter().map(|file| Str::from(file.as_str())).collect(),
            None => std::iter::once(Str::from(entry_path)).collect(),
        }
    } else {
        IndexSet::default()
    };
    // Build name map: for each module, collect function/global names and mangle them
    let mut all_calls: IndexMap<NodeId, LoweredCall> = IndexMap::default();
    let mut all_constants: IndexMap<NodeId, ComptimeValue> = IndexMap::default();
    let mut all_field_orders: IndexMap<NodeId, Vec<usize>> = IndexMap::default();
    let mut all_variants: IndexMap<NodeId, usize> = IndexMap::default();
    let mut all_payloads: IndexMap<NodeId, P<ast::TupleExpr>> = IndexMap::default();

    // One data section for the literals of all modules. A literal is known by
    // its offset in its own module's source, so each module has its own map
    // into the section: two modules with a literal at the same offset (or two
    // instances at the same private offset) must not read each other's data.
    let mut sources: Vec<(&Str, &ModuleCheck)> = Vec::new();
    for (path, result) in &checks.results {
        sources.push((path, result));
        for (written, compiled) in &result.result.calls {
            all_calls.insert(*written, compiled.clone());
        }
        for (expr, value) in &result.result.constants {
            all_constants.insert(*expr, value.clone());
        }
        for (tuple, order) in &result.result.field_order {
            all_field_orders.insert(*tuple, order.clone());
        }
        for (expr, k) in &result.result.variants {
            all_variants.insert(*expr, *k);
        }
        for (call, payload) in &result.result.payloads {
            all_payloads.insert(*call, payload.clone());
        }
    }
    // The modules are laid out in the order the build without tests checks
    // them, which only the imports outside tests decide: a test's import of a
    // module checks that module earlier, and one that only tests import is not
    // in that build at all, and is laid out after the program's data (9.0).
    let program_order: Option<Vec<Str>> = if include_tests { Some(modules_without_tests(&checker_modules(modules), entry_path)) } else { None };
    let rank_of: HashMap<Str, usize> = program_order.iter().flatten().enumerate().map(|(i, path)| (path.clone(), i)).collect();
    if let Some(program_order) = &program_order {
        sources.sort_by_key(|(path, _)| rank_of.get(*path).copied().unwrap_or(program_order.len()));
    }
    // The instances each module leaves out of the build (see untested_instances)
    let left = untested_instances(&checks, &tested, false);
    let fates: Vec<Box<dyn Fn(Offset) -> LiteralFate + '_>> = sources
        .iter()
        .map(|(path, result)| {
            let fate = literal_fates(modules.get(&***path).map(|loaded| &loaded.module), result, left.get(*path).cloned(), tested.contains(*path), include_tests, &checks);
            if program_order.is_none() || rank_of.contains_key(*path) {
                return fate;
            }
            let late: Box<dyn Fn(Offset) -> LiteralFate + '_> = Box::new(move |id| if fate(id) == LiteralFate::None { LiteralFate::None } else { LiteralFate::Late });
            late
        })
        .collect();
    let late = |source: usize, id: Offset| fates[source](id) == LiteralFate::Late;
    let literal_sources: Vec<LiteralSource> = sources
        .iter()
        .enumerate()
        .map(|(i, (_, result))| LiteralSource {
            literals: result.result.literals.iter().filter(|lit| fates[i](lit.id) != LiteralFate::None).cloned().collect(),
            types: &result.result.types,
        })
        .collect();
    let ProgramDataSection { mut data_builder, literal_refs: refs_of_source } = build_program_data_section(
        &literal_sources,
        DataSectionOptions {
            calls: Some(&all_calls),
            constants: Some(&all_constants),
            field_order: Some(&all_field_orders),
            late: Some(&late),
            variants: Some(&all_variants),
            payloads: Some(&all_payloads),
            ..Default::default()
        },
    )
    .map_err(CodegenError::Other)?;
    let literal_refs_of: IndexMap<Str, LiteralRefs> = sources.iter().zip(refs_of_source).map(|((path, _), refs)| ((*path).clone(), Rc::new(refs))).collect();
    let refs_of = |path: &str| -> LiteralRefs { literal_refs_of.get(path).cloned().unwrap_or_default() };
    for (path, loaded) in modules {
        if let Some(result) = checks.get(path) {
            label_data_entries(&loaded.module, result, &mut data_builder, &refs_of(path));
        }
    }
    let data_section = data_builder.result();
    memory_holds(data_section.total_size)?;
    let total_size = data_section.total_size;

    // Build per-module name mappings
    let mut per_module_name_map: IndexMap<String, IndexMap<String, String>> = IndexMap::default();
    // Each module's exported functions by the name they are exported under,
    // which is what an importer names: not always the name of the function,
    // and for functions that share a name never the same for two of them.
    let mut per_module_exports: IndexMap<String, IndexMap<String, String>> = IndexMap::default();
    // Each module's prefix, empty for the entry's
    let mut prefixes: IndexMap<String, String> = IndexMap::default();
    for (path, loaded) in modules {
        let result = checks.get(path);
        // Two modules with one file name have two prefixes: the checker
        // numbers the second (lib~2), and names it so in its own names.
        let prefix: String = if path == entry_path {
            String::new()
        } else {
            match result.map(|r| r.result.tag.as_str()).filter(|tag| !tag.is_empty()) {
                Some(tag) => tag.to_string(),
                None => module_prefix(path),
            }
        };
        prefixes.insert(path.clone(), prefix.clone());
        let mangle = |known: &str| -> String {
            if !prefix.is_empty() {
                format!("{prefix}${known}")
            } else {
                known.to_string()
            }
        };
        let mut mod_name_map: IndexMap<String, String> = IndexMap::default();
        let mut mod_exports: IndexMap<String, String> = IndexMap::default();
        let func_names = result.map(|r| &r.result.func_names);
        let known_as = |id: NodeId| -> Option<Str> { func_names.and_then(|names| names.get_id(id)).cloned() };
        for decl in &loaded.module.decls {
            match decl {
                Declaration::Func(decl) => {
                    if let Some(ident) = truthy(&decl.ident) {
                        let known = known_as(decl.id).unwrap_or_else(|| ident.clone());
                        mod_name_map.insert(known.to_string(), mangle(&known));
                    }
                }
                Declaration::Export(decl) => match &decl.item {
                    ExportItem::Func(item) => {
                        if let Some(ident) = truthy(&item.ident) {
                            let known = known_as(item.id).unwrap_or_else(|| ident.clone());
                            let mangled = mangle(&known);
                            mod_name_map.insert(known.to_string(), mangled.clone());
                            mod_exports.insert(decl.name.to_string(), mangled);
                        }
                    }
                    ExportItem::Global(item) => {
                        if let Pattern::Ident(pattern) = &item.pattern {
                            mod_name_map.insert(pattern.name.to_string(), mangle(&pattern.name));
                        }
                    }
                    _ => {}
                },
                Declaration::Global(decl) => {
                    if let Pattern::Ident(pattern) = &decl.pattern {
                        mod_name_map.insert(pattern.name.to_string(), mangle(&pattern.name));
                    }
                }
                // A host function or global is imported by each module that imports
                // it, under the module's name for it: another module may import
                // another one, or the same one, under that name (7.1).
                Declaration::Import(decl) => {
                    if !is_source_import(&decl.module) && !prefix.is_empty() {
                        for item in &decl.items {
                            let known: Option<Str> = match &item.item {
                                ImportItemKind::Func(func) => Some(known_as(func.id).or_else(|| func.ident.clone()).unwrap_or_else(|| item.name.clone())),
                                ImportItemKind::Global(global) => Some(global.ident.clone()),
                                _ => None,
                            };
                            if let Some(known) = known {
                                mod_name_map.insert(known.to_string(), format!("{prefix}${known}"));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(result) = result {
            for inst in &result.result.instances {
                let name = inst.decl().ident.as_deref().unwrap_or("undefined");
                mod_name_map.insert(name.to_string(), mangle(name));
            }
            for nested in result.result.nested.values() {
                mod_name_map.insert(nested.path.to_string(), mangle(&nested.path));
            }
        }
        // A function a test declares, by the name the checker gives it, which
        // an instance given it calls (test_ids)
        for (test, id) in test_ids(&loaded.module.decls).iter() {
            for item in &test.children {
                let TestItem::Stmt(Statement::Func(item)) = item else { continue };
                let Some(ident) = truthy(&item.ident) else { continue };
                if result.is_some_and(|r| r.result.nested.contains_key(&item.id)) {
                    continue;
                }
                let known = format!("{id}.{ident}");
                let mangled = mangle(&known);
                mod_name_map.insert(known, mangled);
            }
        }
        per_module_name_map.insert(path.clone(), mod_name_map);
        per_module_exports.insert(path.clone(), mod_exports);
    }
    // Each module names the wasm globals of its own globals; a global imported
    // from another module is known by that module's names.
    {
        let no_names: IndexMap<String, String> = IndexMap::default();
        let mut globals = checks.globals.borrow_mut();
        for (path, loaded) in modules {
            if let Some(result) = checks.get(path) {
                claim_globals(&loaded.module, &result.symbols.borrow(), per_module_name_map.get(path).unwrap_or(&no_names), &mut globals);
            }
        }
    }

    let test_names = test_build_names(
        &tested,
        modules,
        &checks,
        &mut |decl, path| source_import_names(&per_module_name_map, &per_module_exports, decl, path),
        &checks.globals,
        &mut |path| prefixes.get(path).cloned().unwrap_or_default(),
    );
    // A function a test imports from the host, by the name the checker gives
    // it as it does a function the test declares (test_ids), which an instance
    // given it calls: the import's name in the WAT. One from another module is
    // given by that module's name for it (externs).
    for (path, loaded) in modules {
        let Some(own) = per_module_name_map.get_mut(path) else { continue };
        for (test, id) in test_ids(&loaded.module.decls).iter() {
            for item in &test.children {
                let TestItem::Import(item) = item else { continue };
                if is_source_import(&item.module) {
                    continue;
                }
                for imported in &item.items {
                    let wat = test_names.imports.get(&imported.id);
                    // One that cannot be called cannot be given either (unnamed_import_wat)
                    let ImportItemKind::Func(func) = &imported.item else { continue };
                    if truthy(&func.ident).is_none() && unnamed_import_wat(&imported.name) != *imported.name {
                        continue;
                    }
                    if let Some(wat) = wat {
                        let local = imported_as(imported).map(|name| name.to_string()).unwrap_or_default();
                        own.insert(format!("{id}.{local}"), wat.clone());
                    }
                }
            }
        }
    }
    let per_module_name_map = per_module_name_map;

    // Build the full name map for each module: its own mangled names, and the
    // names its imports from other source modules give their mangled names.
    // What a test imports is named in the test only (emit_test_decl).
    let build_full_name_map = |path: &str| -> NameMap {
        let mut full: IndexMap<String, String> = IndexMap::default();
        if let Some(own) = per_module_name_map.get(path) {
            for (k, v) in own {
                full.insert(k.clone(), v.clone());
            }
        }

        let Some(loaded) = modules.get(path) else { return Rc::new(RefCell::new(full)) };
        let func_names = checks.get(path).map(|r| &r.result.func_names);
        for decl in &loaded.module.decls {
            let Declaration::Import(decl) = decl else { continue };
            if !is_source_import(&decl.module) {
                continue;
            }
            for (item, mangled) in source_import_names(&per_module_name_map, &per_module_exports, decl, path) {
                match &item.item {
                    ImportItemKind::Func(func) => {
                        let known: Str = func_names.and_then(|names| names.get_id(func.id)).cloned().or_else(|| func.ident.clone()).unwrap_or_else(|| item.name.clone());
                        full.insert(known.to_string(), mangled);
                    }
                    ImportItemKind::Global(global) => {
                        full.insert(global.ident.to_string(), mangled);
                    }
                    _ => {}
                }
            }
        }
        // The functions of other modules the module calls by names of its own:
        // instances of the generics it imports, and in its instances the
        // functions other modules gave for comptime parameters. A host import
        // has the name it is imported by in every module.
        if let Some(result) = checks.get(path) {
            for (known, external) in &result.result.externs {
                let wat = per_module_name_map.get(&*external.module).and_then(|names| names.get(&*external.name)).cloned().unwrap_or_else(|| external.name.to_string());
                full.insert(known.to_string(), wat);
            }
        }
        Rc::new(RefCell::new(full))
    };

    let mut parts: Vec<String> = vec!["(module".to_string()];

    // Emit host imports — top-level always, test-scoped only for the modules
    // whose tests are built, named as test_build_names says
    fn test_imports(items: &[TestItem], ctx: &mut CodegenContext, test_names: &TestBuildNames, parts: &mut Vec<String>) {
        for item in items {
            if let TestItem::Test(item) = item {
                test_imports(&item.children, ctx, test_names, parts);
            }
            let TestItem::Import(item) = item else { continue };
            if is_source_import(&item.module) {
                continue;
            }
            for imported in &item.items {
                parts.push(import_item_to_wat(&item.module, imported, ctx, test_names.imports.get(&imported.id).map(|n| n.as_str())));
            }
        }
    }
    for (path, loaded) in modules {
        let Some(result) = checks.get(path) else { continue };
        let mod_name_map = build_full_name_map(path);
        let mut ctx = create_context(result, &refs_of(path), Some(&mod_name_map), Some(total_size));
        for decl in &loaded.module.decls {
            if let Declaration::Import(decl) = decl {
                if !is_source_import(&decl.module) {
                    for item in &decl.items {
                        let wat_name = unnamed_import_name(item, Some(&result.result.func_names), prefixes.get(path).map_or("", |p| p.as_str()));
                        parts.push(import_item_to_wat(&decl.module, item, &mut ctx, wat_name.as_deref()));
                    }
                }
            }
        }
        if !tested.contains(path.as_str()) {
            continue;
        }
        for decl in &loaded.module.decls {
            if let Declaration::Test(decl) = decl {
                test_imports(&decl.children, &mut ctx, &test_names, &mut parts);
            }
        }
    }

    if include_tests {
        parts.push("  (import \"test\" \"__assert_fail\" (func $__assert_fail (param i32)))".to_string());
    }

    // Memory — at most one declaration program-wide
    let mut has_memory = total_size > 0 || checks.results.values().any(uses_memory);
    let mut mem_decl: Option<MemoryDeclInfo> = None;
    let mut mem_decl_module: Option<&String> = None;
    for (path, loaded) in modules {
        if has_memory_decl(&loaded.module) {
            if let Some(first) = mem_decl_module {
                return Err(CodegenError::Other(format!(
                    "Multiple memory declarations: '{}' and '{}'. At most one module may declare memory.",
                    basename(first),
                    basename(path)
                )));
            }
            has_memory = true;
            mem_decl = get_memory_decl(&loaded.module);
            mem_decl_module = Some(path);
        }
    }
    if has_memory {
        parts.push(memory_wat(mem_decl.as_ref(), total_size));
    }

    // Emit functions from all modules. The entry module's exports are the
    // host's to call.
    let entry_exports: HashSet<NodeId> = match modules.get(entry_path) {
        Some(entry) => host_exports(&entry.module),
        None => HashSet::default(),
    };
    let mut global_checks: Vec<HostGlobalCheck> = Vec::new();
    let mut host_entries: Vec<HostEntry> = Vec::new();
    for (path, loaded) in modules {
        let Some(result) = checks.get(path) else { continue };
        let mod_name_map = build_full_name_map(path);
        let refs = refs_of(path);
        for func in funcs_in_order(&loaded.module.decls, result, left.get(path.as_str()).map(|left| &**left)) {
            let Some(ident) = truthy(&func.ident) else { continue };
            let known: Str = result.result.func_names.get_id(func.id).cloned().unwrap_or_else(|| ident.clone());
            let wat_name: String = mod_name_map.borrow().get(&*known).cloned().unwrap_or_else(|| known.to_string());
            if entry_exports.contains(&func.id) {
                let unchecked = {
                    let (path, func, result, refs, mod_name_map, wat_name) = (path.clone(), func.clone(), result.clone(), refs.clone(), mod_name_map.clone(), wat_name.clone());
                    Box::new(move || in_module(&path, || func_to_wat(&func, &result, &refs, Some(&mod_name_map), Some(&wat_name), None, Some(total_size), false)))
                };
                if let Some(entry) = host_entry(&func, result, &wat_name, parts.len(), unchecked) {
                    host_entries.push(entry);
                }
            }
            parts.push(in_module(path, || func_to_wat(&func, result, &refs, Some(&mod_name_map), Some(&wat_name), None, Some(total_size), entry_exports.contains(&func.id)))?);
            parts.extend(in_module(path, || nested_to_wat(&FrameOwner::Func(func.clone()), result, &refs, Some(&mod_name_map), Some(total_size), None))?);
        }
        let mut ctx = create_context(result, &refs, Some(&mod_name_map), Some(total_size));
        global_checks.extend(host_global_checks(&loaded.module, &mut ctx, if tested.contains(path.as_str()) { Some(&test_names.imports) } else { None }));
    }
    parts.extend(host_globals_start(&global_checks));
    if let Some(stand_ins) = options.stand_ins.as_mut() {
        stand_ins.extend(global_checks.iter().map(|check| StandIn { module: check.module.clone(), name: check.name.clone() }));
    }

    // Emit globals from all modules
    for (path, loaded) in modules {
        let Some(result) = checks.get(path) else { continue };
        let mod_name_map = build_full_name_map(path);
        let mut ctx = create_context(result, &refs_of(path), Some(&mod_name_map), Some(total_size));
        for decl in &loaded.module.decls {
            if let Declaration::Global(decl) = decl {
                parts.push(global_to_wat(decl, &mut ctx));
            }
            if let Declaration::Export(decl) = decl {
                if let ExportItem::Global(item) = &decl.item {
                    parts.push(global_to_wat(item, &mut ctx));
                }
            }
        }
    }

    // Exports — only from entry module
    if let Some(entry_module) = modules.get(entry_path) {
        let entry_name_map = build_full_name_map(entry_path);
        // TypeScript takes the entry's result for granted (`!`)
        if let Some(entry_result) = checks.get(entry_path) {
            let mut ctx = create_context(entry_result, &refs_of(entry_path), Some(&entry_name_map), Some(total_size));
            for decl in &entry_module.module.decls {
                if let Declaration::Export(decl) = decl {
                    if !matches!(decl.item, ExportItem::Memory(_)) && !is_generic_export(decl) {
                        parts.push(export_to_wat(decl, &mut ctx));
                    }
                }
            }
        }
    }

    // Test functions (only in test mode)
    if include_tests {
        for test_file_path in &tested {
            let (Some(test_module), Some(test_result)) = (modules.get(&**test_file_path), checks.get(test_file_path)) else { continue };
            let refs = refs_of(test_file_path);
            let mut ctx = create_context(test_result, &refs, Some(&build_full_name_map(test_file_path)), Some(total_size));
            for decl in &test_module.module.decls {
                let Declaration::Test(decl) = decl else { continue };
                in_module(test_file_path, || emit_test_decl(decl, &mut ctx, test_result, &refs, &test_names, &mut parts))?;
            }
        }
    }
    route_host_entries(&mut parts, &mut host_entries)?;

    // Data section
    if total_size > 0 {
        for seg in data_to_wat(&data_section) {
            parts.push(format!("  {seg}"));
        }
    }

    let helpers = wide_helpers_for(&parts.join("\n"));
    parts.extend(helpers);
    if parts.iter().any(|p| p.contains("$__mul_hi")) {
        parts.push(MUL_HI_WAT.to_string());
    }

    parts.push(")".to_string());
    Ok(tidy_raw_wat(&parts.join("\n")))
}
