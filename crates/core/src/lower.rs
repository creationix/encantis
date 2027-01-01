//! A checked program to a wasm module (reference 9.3 and 11). The types are
//! decided and the conversions written out already (`sema::hir`); what is
//! decided here is only which instructions say it.
//!
//! An integer narrower than 32 bits lives in an `i32`. A variable holds it
//! as the number it is; within an expression a value may have stale high
//! bits, which are normalized only where they are read. So each lowered
//! expression says whether its value is normalized (`clean`).

use num_traits::ToPrimitive;

use crate::diag::Diagnostic;
use crate::sema::consts::{low_bits, Const};
use crate::sema::count::Count;
use std::collections::HashMap;
use std::ops::Range;

use crate::sema::hir::{self, Builtin, Conversion, Expr, ExprKind, Place, Program, Stmt, Target, Ty};
use crate::sema::types::{TyId, TyKind, Types, ValType};
use crate::sema::whole::Whole;
use crate::sema::MAX_REGISTERS;
use crate::span::Span;
use crate::syntax::ast::BinOp;
use crate::wasm::{Export, ExportKind, Fault, Func, Global, Import, Imported, Instr, Mark, Memory, Module, Op, Site};

mod bulk;
mod enums;
mod host;
mod memory;
mod optionals;
mod placed;
mod tested;
mod wide;

/// The function a false `assert` calls in a test build, with the offset of
/// the assert in its source, before it traps.
pub const ASSERT_FAIL: &str = "__assert_fail";

/// The function a build that tests its proofs calls where a claim is false,
/// before it traps: which one (a place of `Report::sites`, as a negative
/// number), the value, and what the value was held to.
pub const CLAIM_FALSE: &str = "__claim_false";

/// A function's `if`s, `block`s and `loop`s are at most this many one
/// inside another (reference 2.12): the one guard on what is written, which
/// no program is near. The tools that read a module after this compiler
/// (wabt's `wasm2c`, C compilers) stop somewhere past it.
pub const MAX_NESTING: u32 = 10000;

/// How many `if`s, `block`s and `loop`s are inside one another, at most.
pub fn nesting(body: &[Instr]) -> u32 {
    body.iter().map(nesting_of).max().unwrap_or(0)
}

fn nesting_of(i: &Instr) -> u32 {
    match i {
        Instr::LocalSet(_, a) | Instr::LocalTee(_, a) | Instr::GlobalSet(_, a) | Instr::BrIf(_, a) | Instr::At(_, a) => nesting_of(a),
        Instr::Op(_, args) | Instr::Call(_, args) | Instr::Mem(_, _, args) | Instr::Bulk(_, args) => nesting(args),
        Instr::Block { body, .. } | Instr::Loop { body, .. } => 1 + nesting(body),
        Instr::Seq(_, body) | Instr::Beside(body) => nesting(body),
        // (a condition is written before its `if`, not in it)
        Instr::If { cond, then, otherwise, .. } => nesting_of(cond).max(1 + nesting(then).max(nesting(otherwise))),
        // The kth test is in the else of the one before: k ifs deep
        Instr::Chain { arms, otherwise, .. } => {
            let inner = arms.iter().enumerate().map(|(k, (cond, then))| k as u32 + nesting_of(cond).max(1 + nesting(then)));
            inner.max().unwrap_or(0).max(arms.len() as u32 + nesting(otherwise))
        }
        // (these hold no instruction)
        Instr::I32Const(_)
        | Instr::I64Const(_)
        | Instr::F32Const(_)
        | Instr::F64Const(_)
        | Instr::LocalGet(_)
        | Instr::LocalTake(_)
        | Instr::GlobalGet(_)
        | Instr::GlobalTake(_)
        | Instr::MemorySize
        | Instr::Drop
        | Instr::Br(_)
        | Instr::Return
        | Instr::Unreachable => 0,
    }
}

/// Which module of a program is written.
#[derive(Default)]
pub struct Build {
    /// One with its tests, which says where they fail
    pub tests: bool,
    /// One whose program has claims in it (`claims`): a test build alone
    pub proofs: bool,
    /// One that checks each number the host gives (`crate::host`)
    pub check_host: bool,
    /// One with more in it than is needed (`Options::as_released`)
    pub as_released: bool,
    /// One that says where its code is from (`Instr::At`), for a source map
    /// of the one that does not, and for nothing else
    pub places: bool,
}

/// The module of a checked program, or why it cannot be written: a function
/// whose code nests deeper than `MAX_NESTING`.
pub fn lower(program: &Program, build: &Build) -> Result<Module, Vec<Diagnostic>> {
    let &Build { tests, proofs, .. } = build;
    let mut errors = Vec::new();
    let mut helpers: Vec<Helper> = Vec::new();
    let mut module = Module::default();
    // Where the data lies, and how much memory it needs
    let layout = crate::data::lay_out(program, tests)?;
    let needed = layout.pages();
    if let Some(memory) = &program.memory {
        let pages = if memory.given { memory.pages as u64 } else { needed };
        if pages < needed && layout.end > 0 {
            return Err(vec![Diagnostic::error(
                crate::span::Span::new(memory.at, memory.at),
                format!("memory minimum {pages} is too small for the data: it ends at {} bytes, which needs {needed} pages", layout.end),
            )]);
        }
        module.memory = Some(Memory { pages: pages as u32, export: memory.export.clone() });
    }
    module.data = layout.segments.iter().map(|s| crate::wasm::Data { offset: s.offset, bytes: s.bytes.clone() }).collect();
    // A test build says where it fails: a false `assert` of a test, and
    // what the program is trusted with elsewhere (reference 12.5). (What it
    // says it with is first, so that its numbers are 0 and 1.)
    let mut imports = 0;
    let mut runner = |name: &str, params: Vec<ValType>| {
        let params = params.into_iter().map(|ty| (String::new(), ty)).collect();
        let what = Imported::Func { name: name.into(), params, results: vec![] };
        module.imports.push(Import { module: "test".into(), name: name.into(), what });
        imports += 1;
    };
    if tests {
        runner(ASSERT_FAIL, vec![ValType::I32]);
    }
    if proofs {
        runner(CLAIM_FALSE, vec![ValType::I32, ValType::I64, ValType::I64]);
    }
    // What the host gives, in the order it is written: first among the
    // functions and the globals of the module
    let mut asked: HashMap<u32, Func> = HashMap::new();
    let mut hosted: HashMap<u32, u32> = HashMap::new();
    let mut global_types: Vec<ValType> = Vec::new();
    let mut global_first = vec![0; program.globals.len()];
    let mut global_names = GlobalNames::default();
    for import in &program.imports {
        let mut push =
            |name: &str, what: Imported| module.imports.push(Import { module: import.module.clone(), name: name.to_string(), what });
        match &import.what {
            hir::Imported::Func(func) => {
                let around = host::imported(&program.types, func, imports, build);
                let name = if around.is_some() { format!("{}%host", func.name) } else { func.name.clone() };
                let params = func.params.iter().flat_map(|(name, ty)| {
                    let names = program.types.global_names(*ty, name);
                    let named = names.into_iter().map(|register| if name.is_empty() { String::new() } else { register });
                    named.zip(program.types.val_types(*ty))
                });
                let params = params.collect();
                push(&import.name, Imported::Func { name, params, results: program.types.val_types(func.result) });
                hosted.insert(func.id.0, imports);
                asked.extend(around.map(|around| (func.id.0, around)));
                imports += 1;
            }
            hir::Imported::Global(id) => {
                let global = &program.globals[id.0 as usize];
                let registers = program.types.val_types(global.ty);
                global_first[id.0 as usize] = global_types.len() as u32;
                let given = program.types.global_names(global.ty, &import.name);
                let names = global_names.of(&program.types, global);
                for ((given, name), &ty) in given.iter().zip(names).zip(&registers) {
                    push(given, Imported::Global { name, ty });
                }
                global_types.extend(registers);
            }
        }
    }
    let imported_globals = global_types.len() as u32;
    // The exports of functions and globals, in the order they are written
    let mut exports: Vec<(u32, Export)> = Vec::new();
    // A global is a wasm global for each of its registers, named and
    // exported with what tells the register apart: `size_w`, `size_h`
    // (and for each wasm global: the name of a plain pointer that has no
    // value until the program sets it)
    let mut unset: Vec<Option<hir::Unset>> = vec![None; imported_globals as usize];
    let mut globals: Vec<(usize, &hir::Global)> = program.globals.iter().enumerate().filter(|(_, global)| !global.from_host).collect();
    globals.sort_by_key(|(_, global)| global.at);
    for (id, global) in globals {
        global_first[id] = global_types.len() as u32;
        let registers = program.types.val_types(global.ty);
        global_types.extend(&registers);
        let start = unset.len() as u32;
        unset.extend((0..registers.len()).map(|i| {
            let mut part = global.unset.get(i).cloned().flatten()?;
            part.tags.iter_mut().for_each(|tag| *tag += start);
            Some(part)
        }));
        let names = global_names.of(&program.types, global);
        let exported = global.export.as_ref().map(|name| program.types.global_names(global.ty, name));
        for (i, (ty, value)) in registers.iter().zip(&global.value).enumerate() {
            if let Some(exported) = &exported {
                exports.push((
                    global.at,
                    Export { name: exported[i].clone(), kind: ExportKind::Global(imported_globals + module.globals.len() as u32) },
                ));
            }
            let init = match value {
                hir::Init::Const(value) => constant_of(value, *ty),
                hir::Init::Address(data, more) => Instr::I32Const(layout.addresses[data.0 as usize].wrapping_add(*more) as i32),
                hir::Init::Worked(worked) => constant_of(&worked.number(&|data| layout.addresses[data.0 as usize]), *ty),
            };
            module.globals.push(Global { name: names[i].clone(), ty: *ty, mutable: true, init });
        }
    }
    // A call names a function by its id. An inline function is one of the
    // module only where it is exported: its calls hold its body. The host
    // enters one whose arguments are checked through a function of its own,
    // which stands after it.
    let mut places = vec![0; program.funcs.iter().map(|f| f.id.0 as usize + 1).max().unwrap_or(0)];
    let mut numbers = vec![u32::MAX; program.funcs.len()];
    let mut entries: Vec<Option<Func>> = Vec::new();
    // (a function that calls an import for the program is what its calls
    // name, and stands before the program's own)
    let mut written = 0;
    for func in program.imports.iter().filter_map(|import| import.func()) {
        if let Some(around) = asked.remove(&func.id.0) {
            module.funcs.push(around);
            module.declared.push(build.places.then_some(func.at));
            hosted.insert(func.id.0, imports + written);
            written += 1;
        }
    }
    for (i, func) in program.funcs.iter().enumerate() {
        places[func.id.0 as usize] = i;
        let mut entry = None;
        if !func.inline || func.export.is_some() {
            numbers[i] = imports + written;
            entry = func.export.as_ref().and_then(|_| host::entry(&program.types, func, numbers[i], build));
            written += 1 + entry.is_some() as u32;
        }
        entries.push(entry);
    }
    // How many values a call of each function of the module leaves
    let mut gives: HashMap<u32, u32> = HashMap::new();
    for func in program.imports.iter().filter_map(|import| import.func()) {
        gives.insert(hosted[&func.id.0], program.types.count(func.result) as u32);
    }
    for (i, func) in program.funcs.iter().enumerate() {
        if numbers[i] != u32::MAX {
            let back: u64 =
                func.captures.iter().filter(|c| c.written).map(|c| program.types.count(func.locals[c.local.0 as usize].ty)).sum();
            gives.insert(numbers[i], (program.types.count(func.result) + back) as u32);
        }
    }
    let known = Known {
        hosted: &hosted,
        places: &places,
        numbers: &numbers,
        written,
        globals: &global_first,
        unset: &unset,
        global_types: &global_types,
        gives: &gives,
        data: &layout.addresses,
    };
    let mut sites: Vec<Site> = Vec::new();
    for (i, func) in program.funcs.iter().enumerate() {
        if numbers[i] == u32::MAX {
            continue;
        }
        let (lowered, wide) = FuncLower::new(program, func, known, imports, build, &mut helpers, &mut sites).lower();
        let what = match &func.test {
            Some(export) => format!("test '{}'", export.trim_start_matches("test:")),
            // (without the name of its file, which is said beside it)
            None => format!("function '{}'", func.name.split_once('$').map_or(func.name.as_str(), |(_, name)| name)),
        };
        if let Some(ty) = wide {
            let (shown, registers) = (program.types.show(ty), program.types.count(ty) - 1);
            errors.push(Diagnostic::error(
                crate::span::Span::new(func.span.start, func.span.start),
                format!(
                    "{what} reads {shown} from memory, whose payload is {registers} registers, more than the {MAX_REGISTERS} a wasm block gives back — keep the payload behind a pointer"
                ),
            ));
        }
        let deep = nesting(&lowered.body);
        if deep > MAX_NESTING {
            errors.push(Diagnostic::error(
                crate::span::Span::new(func.span.start, func.span.start),
                format!(
                    "{what} nests its code {deep} deep in wasm: its ifs, blocks and loops are at most {MAX_NESTING} one inside another"
                ),
            ));
        }
        // (as the function around it, which checks what the host gives)
        module.declared.extend(vec![build.places.then_some(func.span.start); 1 + entries[i].is_some() as usize]);
        module.funcs.push(lowered);
        let entered = numbers[i] + entries[i].is_some() as u32;
        module.funcs.extend(entries[i].take());
        if let (Some(export), Some(title)) = (&func.test, &func.title) {
            module.report.tests.push((export.clone(), title.clone()));
        }
        let export = func.export.as_ref().or(func.test.as_ref());
        if let Some(name) = export {
            exports.push((func.span.start, Export { name: name.clone(), kind: ExportKind::Func(entered) }));
        }
    }
    // A program that declares no memory has one where it has data, where a
    // variable holds an address, or where its code reads or writes memory
    // or asks how much there is
    if module.memory.is_none() {
        let address = |ty: TyId| {
            matches!(
                program.types.held(ty),
                TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } | TyKind::Slice { .. }
            )
        };
        // (one of the host's is an address in a memory of its own)
        let held = program.globals.iter().any(|g| !g.from_host && address(g.ty))
            || program.funcs.iter().any(|f| f.locals.iter().any(|local| !local.name.is_empty() && address(local.ty)));
        let reached = || {
            let mut found = false;
            for func in &module.funcs {
                for instr in &func.body {
                    instr.walk(&mut |i| found |= matches!(i, Instr::Mem(..) | Instr::Bulk(..) | Instr::MemorySize));
                }
            }
            found
        };
        if layout.end > 0 || program.uses_memory || held || reached() {
            module.memory = Some(Memory { pages: needed as u32, export: None });
        }
    }
    exports.sort_by_key(|(at, _)| *at);
    module.exports = exports.into_iter().map(|(_, export)| export).collect();
    wide::add_helpers(&mut module, helpers, imports + written);
    module.report.sites = sites;
    if errors.is_empty() {
        Ok(module)
    } else {
        Err(errors)
    }
}

/// The names that the wasm globals have.
#[derive(Default)]
struct GlobalNames(std::collections::HashSet<String>);

impl GlobalNames {
    /// Those of a global, one for each of its registers.
    fn of(&mut self, types: &Types, global: &hir::Global) -> Vec<String> {
        // (a name another global has already takes a prefix)
        let named = |n: u32| {
            let prefix = if n == 0 { String::new() } else { format!("_{n}_") };
            types.global_names(global.ty, &format!("{prefix}{}", global.name))
        };
        let mut names = (0..).map(named).find(|names| !names.iter().any(|name| self.0.contains(name))).expect("a name no global has");
        // (two parts of one global named alike: the later one is told apart)
        for name in &mut names {
            while !self.0.insert(name.clone()) {
                name.push('_');
            }
        }
        names
    }
}

/// An `if` that is a value, whose first test holds a value before it
/// tests it (`ExprKind::Held`, `ExprKind::Bind`): what holds the value,
/// and beside it the `if` with the test alone.
fn held_first(instr: Instr) -> Instr {
    let apart = |cond: Instr| match cond {
        Instr::Seq(1, mut body) => {
            let test = body.pop().unwrap_or(Instr::Unreachable);
            (body, test)
        }
        cond => (Vec::new(), cond),
    };
    let (marks, instr) = instr.open();
    let (mut before, value) = match instr {
        Instr::If { label, result, cond, then, otherwise } => {
            let (before, test) = apart(*cond);
            (before, Instr::If { label, result, cond: Box::new(test), then, otherwise })
        }
        Instr::Chain { result, mut arms, otherwise } if !arms.is_empty() => {
            let (cond, then) = arms.remove(0);
            let (before, test) = apart(cond);
            arms.insert(0, (test, then));
            (before, Instr::Chain { result, arms, otherwise })
        }
        instr => (Vec::new(), instr),
    };
    let value = value.at(&marks);
    if before.is_empty() {
        return value;
    }
    before.push(value);
    Instr::Beside(before)
}

/// The expression that runs: of a number that is known, the operation as
/// it is written.
fn written(mut e: &Expr) -> &Expr {
    while let ExprKind::Known { of, .. } = &e.kind {
        e = of;
    }
    e
}

/// Whether statements hold a `return`, however deep.
fn has_return(body: &[Stmt]) -> bool {
    // (in an expression: in a block of an `if` that gives a value)
    fn within(e: &Expr) -> bool {
        let mut found = false;
        e.each(&mut |inner| {
            if let ExprKind::If { branches, otherwise, .. } = &inner.kind {
                found |= branches.iter().map(|(_, block)| block).chain(otherwise).any(|block| has_return(&block.stmts));
            }
        });
        found
    }
    body.iter().any(|stmt| match stmt {
        Stmt::Return { .. } => true,
        Stmt::If { branches, otherwise } => branches.iter().any(|(c, b)| within(c) || has_return(b)) || has_return(otherwise),
        Stmt::Loop { body, .. } | Stmt::Do { body, .. } => has_return(body),
        Stmt::While { cond: head, body } | Stmt::For { count: head, body, .. } | Stmt::Each { of: head, body, .. } => {
            within(head) || has_return(body)
        }
        Stmt::Set(_, e) | Stmt::Let(_, e) | Stmt::Unpack(_, e) | Stmt::Expr(e) | Stmt::Defer(e) | Stmt::Assert { cond: e, .. } => within(e),
        Stmt::Store(place, value) => within(place) || within(value),
        Stmt::Bulk(bulk) => within(&bulk.to) || within(&bulk.value),
        Stmt::Break { when, .. } | Stmt::Continue { when, .. } => when.as_ref().is_some_and(within),
        Stmt::Known(_) | Stmt::Unreachable | Stmt::NoVariant | Stmt::At(_) => false,
    })
}

/// The length of an array that an element or a range is of: none where it
/// is of a slice.
fn known_len(len: &Option<Count>) -> Option<u32> {
    len.as_ref().map(|len| len.number() as u32)
}

/// A constant of a type as the instruction that gives it.
fn constant(program: &Program, value: &Const, ty: TyId) -> Instr {
    match program.types.val_type(ty) {
        Some(ty) => constant_of(value, ty),
        None => constant_of(value, ValType::I32),
    }
}

fn constant_of(value: &Const, ty: ValType) -> Instr {
    match (value, Some(ty)) {
        (Const::Int(v), Some(ValType::I64)) => Instr::I64Const(low_bits(v) as i64),
        (Const::Int(v), _) => Instr::I32Const(low_bits(v) as u32 as i32),
        (Const::Bool(b), _) => Instr::I32Const(*b as i32),
        (Const::Float(f), Some(ValType::F32)) => Instr::F32Const(f.to_f32()),
        (Const::Float(f), _) => Instr::F64Const(f.value),
        (Const::Open(_), _) => unreachable!("a number of a function that is compiled is known"),
    }
}

/// A register of a payload as its slot holds it (reference 2.9): an `i32`
/// in an `i64` slot is extended with zeros, and a float in an integer slot
/// is its bits. A constant is written as the constant the slot holds.
fn into_slot(value: Instr, own: ValType, slot: ValType) -> Instr {
    use ValType::*;
    match (own, slot, &value) {
        _ if own == slot => value,
        (I32, I64, Instr::I32Const(n)) => Instr::I64Const(*n as u32 as i64),
        (I32, I64, _) => Instr::op1(Op::I64ExtendI32U, value),
        (F64, I64, Instr::F64Const(x)) => Instr::I64Const(x.to_bits() as i64),
        (F64, I64, _) => Instr::op1(Op::I64ReinterpretF64, value),
        (F32, I32, Instr::F32Const(x)) => Instr::I32Const(x.to_bits() as i32),
        (F32, I32, _) => Instr::op1(Op::I32ReinterpretF32, value),
        (F32, I64, Instr::F32Const(x)) => Instr::I64Const(x.to_bits() as i64),
        (F32, I64, _) => Instr::op1(Op::I64ExtendI32U, Instr::op1(Op::I32ReinterpretF32, value)),
        // (a slot is of its values' one type, or of the integer type that
        // holds each of them)
        _ => value,
    }
}

/// A register of a payload read out of its slot: what `into_slot` did,
/// undone, for a constant too.
fn out_of_slot(value: Instr, own: ValType, slot: ValType) -> Instr {
    use ValType::*;
    match (slot, own, &value) {
        _ if own == slot => value,
        (I64, I32, Instr::I64Const(n)) => Instr::I32Const(*n as i32),
        (I64, I32, _) => Instr::op1(Op::I32WrapI64, value),
        (I64, F64, Instr::I64Const(n)) => Instr::F64Const(f64::from_bits(*n as u64)),
        (I64, F64, _) => Instr::op1(Op::F64ReinterpretI64, value),
        (I32, F32, Instr::I32Const(n)) => Instr::F32Const(f32::from_bits(*n as u32)),
        (I32, F32, _) => Instr::op1(Op::F32ReinterpretI32, value),
        (I64, F32, Instr::I64Const(n)) => Instr::F32Const(f32::from_bits(*n as u32)),
        (I64, F32, _) => Instr::op1(Op::F32ReinterpretI32, Instr::op1(Op::I32WrapI64, value)),
        _ => value,
    }
}

struct Frame {
    break_label: String,
    continue_label: Option<String>,
    /// How many blocks were open where it starts: a `break` or `continue`
    /// runs the deferred calls of the ones opened since
    blocks: usize,
}

/// A wasm local of a function being lowered. Its number is its place in
/// the list while the body is written, and its place by `order` after.
struct Slot {
    name: String,
    ty: ValType,
    /// Parameters (0), then what the source declares and what a builtin
    /// keeps an operand in, in source order (1), then the compiler's own
    /// (2). The locals of a body put in at a call (3, where the call is,
    /// and their order among such) go among the declared ones, where a
    /// `let` written at the call would. The declared ones stand by where
    /// they are in the source (`stands_at`), and of one place in the order
    /// of the last number.
    order: (u8, u32, u32),
    /// A variable the source declares: a local though nothing reads it
    declared: bool,
}

/// The places before the first of the locals that stand at one place in
/// the source: those of a fill or a copy stand before those of the range it
/// writes, which starts where it does, and so does the one of the length
/// that is asked of a value.
const FIRST_PLACES: u32 = LENGTH_PLACE + 1;
const LENGTH_PLACE: u32 = 3;

/// Assignments to memory, each before the ones it is inside of.
fn innermost_first(stored: &[(u32, u32, u32)]) -> Vec<(u32, u32, u32)> {
    let mut stored = stored.to_vec();
    stored.sort_by_key(|&(start, mid, end)| (end - start, start, mid));
    stored.dedup();
    stored
}

/// Where a local made at a place in the source stands among the others: as
/// they are written, but for an assignment to memory, where the locals of
/// the value stand before those of the target.
fn stands_at(stored: &[(u32, u32, u32)], mut at: u32) -> u32 {
    for &(start, mid, end) in stored {
        if start <= at && at < mid {
            at += end - mid;
        } else if mid <= at && at < end {
            at -= mid - start;
        }
    }
    at
}

/// Where the functions of the program are: each one's place among them by
/// its id, its number in the module by its place (none for an inline
/// function that is not exported), and how many the module has.
#[derive(Clone, Copy)]
struct Known<'a> {
    /// What a call of a function of the host calls, by the function's id
    hosted: &'a HashMap<u32, u32>,
    places: &'a [usize],
    numbers: &'a [u32],
    written: u32,
    /// The first wasm global of each global
    globals: &'a [u32],
    /// For each wasm global: how a report names it, where it is a plain
    /// pointer of a global declared with no value
    unset: &'a [Option<hir::Unset>],
    /// The wasm type of each wasm global
    global_types: &'a [ValType],
    /// How many values a call of a function leaves, by its number
    gives: &'a HashMap<u32, u32>,
    /// The address of each literal laid out in memory
    data: &'a [u32],
}

/// The names the wasm locals of a function's variables have, and which
/// variable part has each. Two variables of one name are never seen in one
/// place, so a part of the second that is named and held as a part of the
/// first has the first's local. A name that another part has is not taken:
/// the variable then has all its names with a prefix, `_1_`, `_2_`.
#[derive(Default)]
struct Claims {
    /// For each name: what has it, and its local
    names: HashMap<String, (String, u32)>,
    /// For a variable that shares with no other: the next prefix one of
    /// its name and parts tries
    next: HashMap<String, u32>,
}

/// The registers an assignment sets.
struct Registers {
    global: bool,
    ids: Vec<u32>,
    /// Which of them are set all or not at all, where a part of their value
    /// leaves (a `break` in it): those of each enum, whose slots are of the
    /// variant that its tag says
    at_once: Vec<Range<usize>>,
}

impl Registers {
    /// Locals, each set by itself.
    fn of(ids: Vec<u32>) -> Self {
        Registers { global: false, ids, at_once: Vec::new() }
    }

    fn set(&self, i: usize, value: Instr) -> Instr {
        if self.global {
            Instr::GlobalSet(self.ids[i], Box::new(value))
        } else {
            Instr::LocalSet(self.ids[i], Box::new(value))
        }
    }

    /// Sets some of them once the whole of their value is computed, on the
    /// stack: the last first.
    fn set_at_once(&self, these: Range<usize>, value: impl IntoIterator<Item = Instr>, out: &mut Vec<Instr>) {
        out.extend(value);
        out.extend(self.ids[these].iter().rev().map(|&id| if self.global { Instr::GlobalTake(id) } else { Instr::LocalTake(id) }));
    }
}

/// The block a body put in at a call is where a `return` before its end
/// leaves it.
struct Exit {
    label: String,
    used: bool,
}

/// The functions the compiler adds to a module, each once, after the
/// program's own (`wide::add_helpers`).
#[derive(Clone, Copy, PartialEq)]
enum Helper {
    /// An operation on integers of so many limbs, which are wider than 64
    /// bits
    Wide(u8, wide::Wide),
    MulHi,
    /// Of a test build: gives a number made a plain pointer back, or
    /// fails where it is 0
    CastNot0,
    /// Of a test build: gives a number cast to a ranged type back, or
    /// fails where it is not below the bound
    CastBelow(ValType),
    /// The same of one of so many limbs
    CastBelowWide(u8),
    /// Of a build that tests its proofs: gives a value back, or fails where
    /// it is not one of so many numbers from a least one on
    Fits(ValType),
    /// The same of an integer of so many limbs: from a least one to a most
    FitsWide(u8),
    /// Or where it is not below another
    Below,
    /// Or where it is more than another
    AtMost,
    /// Or where so many elements are not what a view has of so many bytes
    Viewed,
    /// Or where the first zero is not after so many elements: of so many
    /// bytes each
    Ended(u32),
}

struct FuncLower<'a> {
    program: &'a Program,
    func: &'a hir::Func,
    /// The wasm locals of each of the function's locals: one for each
    /// register of its type
    locals: Vec<Vec<u32>>,
    slots: Vec<Slot>,
    /// How many calls of each builtin that keeps operands in locals were
    /// written: their locals are named by it
    kept_calls: Vec<(&'static str, u32)>,
    helpers: &'a mut Vec<Helper>,
    /// Of a test build: the places that fail with a negative number
    sites: &'a mut Vec<Site>,
    known: Known<'a>,
    /// How many counts of loops are kept in locals so far
    counts: u32,
    /// Where the first array literal with an element that is computed ends:
    /// at its last character, which is still in the value it is or is in
    slot_at: Option<u32>,
    /// In a body put in at a call: the block a `return` leaves
    exit: Option<Exit>,
    /// How many bodies put in are being written, one in another
    depth: u32,
    /// There: the body's own variables and kept operands, by where each
    /// is in its source, and after them what the compiler added and the
    /// locals of the calls put in inside it, in the order made
    own: Vec<(u32, u32, u32)>,
    /// The assignments written to memory: where each one's target starts
    /// and ends, and where its value ends
    stored_to: Vec<(u32, u32, u32)>,
    scratch: Vec<u32>,
    /// How many locals of calls put in have their place
    spliced: u32,
    /// How many calls of each inline function were put in: their locals
    /// and blocks are named by it
    inlined: Vec<(hir::FuncId, u32)>,
    frames: Vec<Frame>,
    /// The deferred calls of each open block, in the order written
    deferred: Vec<Vec<Expr>>,
    /// What each expression of the body being written that is written out
    /// more than once kept its operands in, by where it is
    /// (`written_again`)
    kept_again: std::collections::HashMap<(u32, u32), Vec<u32>>,
    /// While one is written out: what it kept the first time, how far
    /// along this time is, and whether this is the first time
    replay: Option<(Vec<u32>, usize, bool)>,
    imports: u32,
    /// A test build: a read of a global that may not be set is checked
    tests: bool,
    /// (`Build::as_released`)
    as_released: bool,
    /// (`Build::places`)
    places: bool,
    /// Then: where the statement that is next starts (`Stmt::At`)
    at: Option<u32>,
    /// And, in a test of it: a false `assert` of the test's own
    /// statements, or of a body put in among them, reports where it is
    asserts: bool,
    /// In the value of a store that reads its place: the address, and the
    /// bytes on from it
    stored: Option<(Instr, u32)>,
    /// Where the length of a slice that comes off the stack is asked,
    /// while its part is taken
    len_at: Option<u32>,
    /// The range that a slice variable holds, by the variable, where only
    /// loops read it (`set_to_range`), and whether a loop tests it
    ranges: std::collections::HashMap<u32, (memory::RangeParts, bool)>,
    /// In a branch of an `if let` whose range's parts are held in locals:
    /// so are those of the ranges in it
    holding: bool,
    /// An enum that is read of memory and holds more registers than a wasm
    /// block gives, of those the function reads: no module has it
    wide: Option<TyId>,
}

/// Bits and signedness of an integer type narrower than its register,
/// whatever range it has: a sum of two values in range is computed in the
/// register, and is cut where its value is used as any other is.
fn narrow(program: &Program, ty: TyId) -> Option<(u16, bool)> {
    match *program.types.kind(ty) {
        TyKind::Int { bits, signed, .. } if bits < 32 => Some((bits, signed)),
        _ => None,
    }
}

/// Whether every value of a ranged type is a value of an integer type of
/// another width or signedness (reference 2.10): a `u32#256` is a `u8`,
/// and a `u32#128` an `i8`. Such a value converted is in range as it is.
fn holds_range(program: &Program, to: TyId, from: TyId) -> bool {
    let types = &program.types;
    let (Some(bound), Some((bits, signed))) = (types.bound(from), types.int(to)) else { return false };
    bound.at_most(types.bound(to).unwrap_or(Whole::power(bits - u16::from(signed)).into())).may()
}

impl<'a> FuncLower<'a> {
    fn new(
        program: &'a Program,
        func: &'a hir::Func,
        known: Known<'a>,
        imports: u32,
        build: &Build,
        helpers: &'a mut Vec<Helper>,
        sites: &'a mut Vec<Site>,
    ) -> FuncLower<'a> {
        let mut locals = vec![Vec::new(); func.locals.len()];
        let mut slots = Vec::new();
        // In the order they are claimed: the parameters, what a nested
        // function captures (after its own parameters, in the order the
        // function around it declares them), then the variables of the body
        // in the order they are declared
        let mut captures: Vec<&hir::Capture> = func.captures.iter().collect();
        captures.sort_by_key(|c| c.outer);
        let captured = |i: usize| func.captures.iter().any(|c| c.local.0 as usize == i);
        let mut rest: Vec<usize> = (func.params..func.locals.len()).filter(|&i| !captured(i)).collect();
        rest.sort_by_key(|&i| (func.locals[i].temp, func.locals[i].at, i));
        let order: Vec<(usize, u8)> = (0..func.params)
            .map(|i| (i, 0))
            .chain(captures.iter().map(|c| (c.local.0 as usize, 1)))
            .chain(rest.into_iter().map(|i| (i, 2)))
            .collect();
        let mut claims = Claims::default();
        for (i, class) in order {
            let local = &func.locals[i];
            // (a local of the compiler's own gets its wasm locals where the
            // value it holds is written: `ExprKind::Held`)
            if local.temp {
                continue;
            }
            let kind = if class == 1 {
                format!("capture{} ", i)
            } else if local.alone {
                format!("for {} ", local.at)
            } else if local.bound {
                "bound ".to_string()
            } else {
                String::new()
            };
            let own = class == 1 || local.alone;
            let declared = !local.result;
            let at = local.at;
            let temp = local.temp;
            locals[i] = claim(&mut claims, program, local, &kind, own, &mut |name, ty| {
                let n = slots.len() as u32;
                let order = match class {
                    0 => (0, 0, n),
                    1 => (0, 1, n),
                    _ if temp => (2, 0, n),
                    _ => (1, at, n + FIRST_PLACES),
                };
                slots.push(Slot { name, ty, order, declared });
                n
            });
        }
        FuncLower {
            program,
            func,
            locals,
            slots,
            kept_calls: Vec::new(),
            helpers,
            sites,
            known,
            counts: 0,
            slot_at: None,
            exit: None,
            depth: 0,
            own: Vec::new(),
            stored_to: Vec::new(),
            scratch: Vec::new(),
            spliced: 0,
            inlined: Vec::new(),
            frames: Vec::new(),
            deferred: Vec::new(),
            kept_again: Default::default(),
            replay: None,
            imports,
            tests: build.tests,
            as_released: build.as_released,
            places: build.places,
            at: None,
            asserts: build.tests && func.test.is_some(),
            stored: None,
            len_at: None,
            ranges: std::collections::HashMap::new(),
            holding: false,
            wide: None,
        }
    }

    /// A local for an operand that a builtin at `at` in the source uses
    /// twice. It stands among the declared locals, where the call is.
    /// A local of the compiler's own, numbered in the order they are made.
    fn scratch_local(&mut self, ty: ValType) -> u32 {
        let n = self.slots.len() as u32;
        if self.depth > 0 {
            self.slots.push(Slot { name: "__tmp".into(), ty, order: (3, 0, 0), declared: false });
            self.scratch.push(n);
        } else {
            self.slots.push(Slot { name: "__tmp".into(), ty, order: (2, 1, self.counts), declared: false });
            self.counts += 1;
        }
        n
    }

    /// Code that is written only where all of it can be used: where it
    /// gives none, the locals it added, and what else it counted, are
    /// taken back.
    fn tried<T>(&mut self, write: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let lengths = (self.slots.len(), self.scratch.len(), self.own.len(), self.sites.len());
        let counted = (self.counts, self.spliced, self.kept_calls.clone(), self.inlined.clone());
        let made = write(self);
        if made.is_none() {
            self.slots.truncate(lengths.0);
            self.scratch.truncate(lengths.1);
            self.own.truncate(lengths.2);
            self.sites.truncate(lengths.3);
            (self.counts, self.spliced, self.kept_calls, self.inlined) = counted;
        }
        made
    }

    fn kept_local(&mut self, name: String, ty: ValType, at: u32) -> u32 {
        let nth = self.slots.len() as u32 + FIRST_PLACES;
        self.kept_local_as(name, ty, at, nth)
    }

    /// The same, as the `nth` of the ones that stand there.
    fn kept_local_as(&mut self, name: String, ty: ValType, at: u32, nth: u32) -> u32 {
        if let Some(before) = self.kept_before() {
            return before;
        }
        let n = self.placed_local(name, ty, at, nth);
        self.keeps(n)
    }

    /// A new local that stands where the source needs it.
    fn placed_local(&mut self, name: String, ty: ValType, at: u32, nth: u32) -> u32 {
        let n = self.slots.len() as u32;
        if self.depth > 0 {
            // (in a body put in: among that body's own)
            self.slots.push(Slot { name, ty, order: (3, 0, 0), declared: false });
            self.own.push((at, nth, n));
        } else {
            self.slots.push(Slot { name, ty, order: (1, at, nth), declared: false });
        }
        n
    }

    /// A local named after the place in the source that needs it: the one
    /// of that name where the place has it already. (So it is found again
    /// by its name, and is not among what is kept, `written_again`.)
    fn named_local(&mut self, name: String, ty: ValType, at: u32) -> u32 {
        match self.slots.iter().position(|slot| !slot.declared && slot.name == name) {
            Some(n) => n as u32,
            None => self.placed_local(name, ty, at, self.slots.len() as u32 + FIRST_PLACES),
        }
    }

    /// A place where a test build fails: the negative number it gives
    /// `__assert_fail` there.
    fn site(&mut self, offset: u32, fault: Fault) -> i32 {
        self.sites.push(Site { offset, fault });
        -(self.sites.len() as i32)
    }

    /// A read of one wasm global, by the expression at `at`. In a test
    /// build a plain pointer of a global declared with no value is tested
    /// first: while it is 0 the read fails, and says which it is.
    fn global_get(&mut self, n: u32, at: u32) -> Instr {
        let part = match self.known.unset.get(n as usize) {
            Some(Some(part)) if self.tests => part.clone(),
            _ => return Instr::GlobalGet(n),
        };
        // (a slot of an enum may be an `i64`, which holds it extended)
        let types = self.known.global_types;
        let zero = |n: u32| Instr::op1(if types[n as usize] == ValType::I64 { Op::I64Eqz } else { Op::I32Eqz }, Instr::GlobalGet(n));
        let test = part.tags.iter().map(|&tag| zero(tag)).chain([zero(n)]).reduce(|a, b| Instr::op2(Op::I32And, a, b));
        let site = self.site(at, Fault::Unset(part.shown));
        let fails = Instr::If {
            label: None,
            result: Vec::new(),
            cond: Box::new(test.expect("a test of the pointer itself")),
            then: vec![Instr::Call(0, vec![Instr::I32Const(site)]), Instr::Unreachable],
            otherwise: Vec::new(),
        };
        Instr::Block { label: String::new(), result: vec![types[n as usize]], body: vec![fails, Instr::GlobalGet(n)] }
    }

    /// The number of a function the compiler adds.
    fn helper(&mut self, helper: Helper) -> u32 {
        let at = match self.helpers.iter().position(|h| *h == helper) {
            Some(at) => at,
            None => {
                self.helpers.push(helper);
                self.helpers.len() - 1
            }
        };
        self.imports + self.known.written + at as u32
    }

    /// The function a call names: its number, and what it is, which is
    /// not known of one of the host.
    fn callee(&self, id: hir::FuncId) -> (u32, Option<&'a hir::Func>) {
        if let Some(&number) = self.known.hosted.get(&id.0) {
            return (number, None);
        }
        let place = self.known.places[id.0 as usize];
        (self.known.numbers[place], Some(&self.program.funcs[place]))
    }

    /// This function's local for a variable that a nested function it calls
    /// captures: its own variable where it declares that function, and its
    /// own capture of the variable where it is another nested function.
    /// A variable with no value (`()`) is in no local: it has none.
    fn captured(&self, callee: &hir::Func, capture: &hir::Capture) -> &[u32] {
        let local = if callee.nested_in == Some(self.func.id) {
            capture.outer
        } else {
            self.func.captures.iter().find(|c| c.outer == capture.outer).expect("what a nested function it calls captures").local
        };
        &self.locals[local.0 as usize]
    }

    /// A call of a function: its number, its arguments and, for a nested
    /// function, the variables it captures; and the locals of the ones it
    /// writes, which its results after its own go back to, the last first.
    #[inline(never)]
    fn call(&mut self, id: hir::FuncId, args: &[Expr], span: Span) -> (Instr, Vec<u32>) {
        let (number, callee) = self.callee(id);
        if let Some(callee) = callee.filter(|callee| callee.inline) {
            // (a method call is where its name is, past the receiver: it
            // is another call than a receiver that starts where it does)
            let at = args.first().map(|receiver| receiver.span).filter(|receiver| receiver.start <= span.start);
            let body = self.put_in(callee, args, at.map_or(span.start, |receiver| receiver.end + 1));
            return (self.of_call(span, body), Vec::new());
        }
        // (a receiver may be a call, as deep as method calls chain: the
        // arguments are asked for in a loop of this function's own)
        let mut passed: Vec<Instr> = Vec::new();
        for arg in args {
            passed.extend(self.values(arg));
        }
        let mut written = Vec::new();
        for (callee, capture) in callee.iter().flat_map(|callee| callee.captures.iter().map(move |capture| (callee, capture))) {
            let locals = self.captured(callee, capture);
            passed.extend(locals.iter().map(|&local| Instr::LocalGet(local)));
            if capture.written {
                written.extend(locals.iter().copied());
            }
        }
        (Instr::Call(number, passed), written)
    }

    /// The captured variables this function writes, read where it returns:
    /// they go back after its own results.
    fn give_back(&self, out: &mut Vec<Instr>) {
        for capture in self.func.captures.iter().filter(|c| c.written) {
            out.extend(self.locals[capture.local.0 as usize].iter().map(|&local| Instr::LocalGet(local)));
        }
    }

    /// The function, and the enum it reads that no wasm block gives.
    fn lower(mut self) -> (Func, Option<TyId>) {
        let mut results: Vec<ValType> = self.types_of(self.func.result);
        for capture in self.func.captures.iter().filter(|c| c.written) {
            results.extend(self.types_of(self.func.locals[capture.local.0 as usize].ty));
        }
        let own = !self.types_of(self.func.result).is_empty();
        let mut body = self.body(own, !own);
        // The locals in their order, and the body with their numbers. A
        // local of the compiler's own that nothing uses is not one: one a
        // builtin set aside and did not need, one of a body put in, or one
        // of a branch that is left out, as it is never come to.
        let mut used = vec![false; self.slots.len()];
        for instr in &body {
            instr.walk(&mut |i| {
                if let Instr::LocalGet(n) | Instr::LocalSet(n, _) | Instr::LocalTee(n, _) | Instr::LocalTake(n) = i {
                    used[*n as usize] = true;
                }
            });
        }
        let kept = |i: &usize| used[*i] || self.slots[*i].declared || self.slots[*i].order.0 == 0;
        let class = |class: u8| (0..self.slots.len()).filter(|&i| self.slots[i].order.0 == class).filter(kept).collect::<Vec<usize>>();
        let mut declared = class(1);
        let stored = innermost_first(&self.stored_to);
        declared.sort_by_key(|&i| (stands_at(&stored, self.slots[i].order.1), self.slots[i].order));
        // A local of a body put in at a call goes before the first declared
        // one that a `let` written at the call would go before
        let put_in = class(3);
        let stamps: Vec<u32> =
            if put_in.is_empty() { Vec::new() } else { declared.iter().map(|&i| self.declared_at(self.slots[i].order.1)).collect() };
        let mut order: Vec<(usize, (u32, u32, u32))> = Vec::new();
        order.extend(class(0).into_iter().map(|i| (i, (0, self.slots[i].order.1, self.slots[i].order.2))));
        order.extend(declared.iter().enumerate().map(|(j, &i)| (i, (1, 2 * j as u32 + 1, 0))));
        // (those of a call put in again, a deferred one where each way out
        // runs it, follow those of the time before)
        let mut first: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        for &i in &put_in {
            let (_, call, nth) = self.slots[i].order;
            let least = first.entry(call).or_insert(nth);
            *least = (*least).min(nth);
        }
        let mut among: Vec<(u32, u32, u32, usize)> = Vec::new();
        for i in put_in {
            let (_, call, nth) = self.slots[i].order;
            let before = stamps.iter().position(|&stamp| stamp > call).unwrap_or(stamps.len());
            among.push((before as u32, first[&call], nth, i));
        }
        among.sort();
        for (nth, (before, _, _, i)) in among.into_iter().enumerate() {
            order.push((i, (1, 2 * before, nth as u32)));
        }
        order.extend(class(2).into_iter().map(|i| (i, (2, self.slots[i].order.1, self.slots[i].order.2))));
        order.sort_by_key(|&(_, key)| key);
        let mut to = vec![0; self.slots.len()];
        let (mut params, mut locals, mut temps) = (Vec::new(), Vec::new(), 0);
        let mut names = std::collections::HashSet::new();
        for (number, &(i, _)) in order.iter().enumerate() {
            to[i] = number as u32;
            let slot = &self.slots[i];
            let mut name = match slot.order.0 {
                2 => {
                    temps += 1;
                    format!("__tmp_{}", temps - 1)
                }
                _ => slot.name.clone(),
            };
            // (a name of a call put in that the source also has)
            while !name.is_empty() && !names.insert(name.clone()) {
                name.push('_');
            }
            match slot.order.0 {
                0 => params.push((name, slot.ty)),
                _ => locals.push((name, slot.ty)),
            }
        }
        for instr in &mut body {
            instr.renumber(&to);
        }
        (Func { name: self.func.name.clone(), params, results, locals, body }, self.wide)
    }

    /// Whether an address is of an element of data that has a name, which
    /// an index picks.
    fn data_element(&self, address: &Expr) -> bool {
        match &address.kind {
            // (a many-pointer has no length an index is proven by)
            ExprKind::Move { base, picked: true, .. } => {
                !matches!(self.program.types.kind(base.ty()), TyKind::Many { .. })
                    && matches!(&base.kind, ExprKind::Data(id) if self.program.data.get(id.0 as usize).is_some_and(|datum| datum.name.is_some()))
            }
            _ => false,
        }
    }

    /// Where a `let` written at `at` in the function would be declared:
    /// what its innermost statement says (`hir::Func::stmts`).
    fn declared_at(&self, at: u32) -> u32 {
        let stmts = &self.func.stmts;
        let after = stmts.partition_point(|&(start, ..)| start <= at);
        stmts[..after].iter().rev().find(|&&(_, end, _)| at < end).map_or(0, |&(.., declares)| declares)
    }

    /// The body of the function being written: its statements, its deferred
    /// calls where it ends, and what it gives back. `gives`: it has results
    /// of its own. `back`: the variables it writes go back where it ends,
    /// though nothing reaches there (what a function with no result ends in).
    fn body(&mut self, gives: bool, back: bool) -> Vec<Instr> {
        let func = self.func;
        let mut body = Vec::new();
        let stmts = &func.body;
        self.deferred.push(Vec::new());
        for (i, stmt) in stmts.iter().enumerate() {
            // A return that ends the body leaves its value where the body ends
            match stmt {
                Stmt::Return { value, when: None } if i + 1 == stmts.len() => {
                    let (at, from) = (self.at.take(), body.len());
                    // (the deferred calls are written first, as for any
                    // way out, and run after the value is computed)
                    let mut ran = Vec::new();
                    self.run_deferred(1, &mut ran);
                    if let Some(value) = value {
                        self.value_or_effect(value, &mut body);
                    }
                    body.extend(ran);
                    self.give_back(&mut body);
                    if let Some(at) = at {
                        self.all_of_statement(at, from, &mut body);
                    }
                }
                _ => self.stmt(stmt, &mut body),
            }
        }
        if !hir::exits(stmts) {
            self.run_deferred(1, &mut body);
            if func.ends || back {
                self.give_back(&mut body);
            }
        }
        self.deferred.pop();
        let returned = matches!(stmts.last(), Some(Stmt::Return { when: None, .. }));
        if gives && !func.ends && !returned {
            body.push(Instr::Unreachable);
        }
        body
    }

    /// A call of an inline function: its body, put in where the call is
    /// (reference 3.5). Each argument goes into the local of its parameter,
    /// in order; the body's variables are locals of this function. A
    /// `return` before the body's end leaves the block the body is then in.
    #[inline(never)]
    fn put_in(&mut self, callee: &'a hir::Func, args: &[Expr], at: u32) -> Instr {
        use std::mem::{replace, take};
        // The arguments, evaluated where the call is
        let values: Vec<Vec<Instr>> = args.iter().map(|a| self.values(a)).collect();
        let call = match self.inlined.iter_mut().find(|(id, _)| *id == callee.id) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                self.inlined.push((callee.id, 1));
                1
            }
        };
        let nth = if call == 1 { String::new() } else { format!("_{call}") };
        // The body's variables share their locals among themselves, as a
        // function's do, and with none of the function the call is in
        let mut locals = vec![Vec::new(); callee.locals.len()];
        let (mut params, mut own) = (Vec::new(), Vec::new());
        let mut rest: Vec<usize> = (callee.params..callee.locals.len()).collect();
        rest.sort_by_key(|&i| (callee.locals[i].at, i));
        let mut claims = Claims::default();
        for i in (0..callee.params).chain(rest) {
            let local = &callee.locals[i];
            if local.temp {
                continue;
            }
            let kind = if local.alone {
                format!("for {} ", local.at)
            } else if local.bound {
                "bound ".to_string()
            } else {
                String::new()
            };
            let slots = &mut self.slots;
            locals[i] = claim(&mut claims, self.program, local, &kind, local.alone, &mut |name, ty| {
                let slot = slots.len() as u32;
                slots.push(Slot { name, ty, order: (3, 0, 0), declared: false });
                if i < callee.params {
                    params.push(slot);
                } else {
                    own.push((local.at, slot + FIRST_PLACES, slot));
                }
                slot
            });
        }
        let exit = Exit { label: format!("__inline_{}{nth}", callee.name), used: false };
        // The function being written is set aside for the body
        let func = replace(&mut self.func, callee);
        let was_locals = replace(&mut self.locals, locals);
        let ranges = take(&mut self.ranges);
        let frames = take(&mut self.frames);
        let deferred = take(&mut self.deferred);
        let was_exit = self.exit.replace(exit);
        let was_own = replace(&mut self.own, own);
        let (kept_again, replay) = (take(&mut self.kept_again), self.replay.take());
        let scratch = take(&mut self.scratch);
        self.depth += 1;
        let mut code = Vec::new();
        let mut values = values.into_iter();
        for i in 0..callee.params {
            let Some(value) = values.next() else { break };
            if callee.locals[i].name.is_empty() {
                // A parameter with no name takes its argument for what it does
                let count = self.program.types.count(callee.locals[i].ty) as usize;
                self.dropped(value, count, &mut code);
            } else {
                let slots = self.locals[i].clone();
                self.set_locals(&slots, value, &mut code);
            }
        }
        let result = self.types_of(callee.result);
        code.extend(self.body(!result.is_empty(), false));
        self.depth -= 1;
        self.func = func;
        self.locals = was_locals;
        self.ranges = ranges;
        self.frames = frames;
        self.deferred = deferred;
        (self.kept_again, self.replay) = (kept_again, replay);
        let exit = replace(&mut self.exit, was_exit).expect("the block of the body put in");
        // Its locals: the parameters, the body's own in the order of its
        // source, then what was added while it was written
        let mut own = replace(&mut self.own, was_own);
        let stored = innermost_first(&self.stored_to);
        own.sort_by_key(|&(at, nth, slot)| (stands_at(&stored, at), nth, slot));
        let added = replace(&mut self.scratch, scratch);
        let group: Vec<u32> = params.into_iter().chain(own.into_iter().map(|(.., slot)| slot)).chain(added).collect();
        for &slot in &group {
            let name = &mut self.slots[slot as usize].name;
            *name = format!("__{}_{name}{nth}", callee.name);
        }
        if self.depth > 0 {
            self.scratch.extend(group);
        } else {
            // (where the call is, in the function itself)
            for slot in group {
                self.slots[slot as usize].order = (3, at, self.spliced);
                self.spliced += 1;
            }
        }
        if exit.used {
            Instr::Block { label: exit.label, result, body: code }
        } else {
            Instr::Seq(result.len() as u32, code)
        }
    }

    fn val_type(&self, ty: TyId) -> Option<ValType> {
        self.program.types.val_type(ty)
    }

    /// The wasm values a value of the type is held in.
    fn types_of(&self, ty: TyId) -> Vec<ValType> {
        self.program.types.val_types(ty)
    }

    /// Whether a value of the type is no one wasm value but its parts: a
    /// struct, a tuple, an array, a slice, an integer wider than 64 bits, or
    /// an enum of more registers than its tag.
    fn compound(&self, ty: TyId) -> bool {
        match self.program.types.held(ty) {
            TyKind::Tuple(_) | TyKind::Array { .. } | TyKind::Slice { .. } => true,
            TyKind::Enum(_) | TyKind::Int { .. } => self.program.types.count(ty) != 1,
            _ => false,
        }
    }

    /// A value of an enum: the tag, each part of the payload put in its
    /// slots, and a zero for each slot the payload does not reach.
    #[inline(never)]
    fn variant(&mut self, ty: TyId, index: u32, parts: &[Expr], order: Option<&[u32]>) -> Vec<Instr> {
        let registers = self.program.types.variant_registers(ty, index as usize);
        let mut out = vec![Instr::I32Const(index as i32)];
        match order {
            // Each part by itself, where they are written in field order
            None => {
                let mut first = 0;
                for part in parts {
                    let count = self.program.types.count(part.ty()) as usize;
                    let slots = &registers[first..first + count];
                    // (what its slot converts is one expression there)
                    let value = match slots.iter().all(|(own, slot)| own == slot) {
                        true => self.among_several(part),
                        false => self.values(part),
                    };
                    self.in_slots(value, slots, &mut out);
                    first += count;
                }
            }
            // Put in field order they are one value, computed whole
            Some(_) => {
                let payload = self.tuple_values(parts, order);
                self.in_slots(payload, &registers, &mut out);
            }
        }
        let slots = self.program.types.slots(ty);
        out.extend(slots[registers.len().min(slots.len())..].iter().map(|&slot| constant_of(&crate::sema::consts::zero_of(slot), slot)));
        out
    }

    /// A value of a payload's registers, each as its slot holds it. Written
    /// as one instruction for each register, each is converted where it
    /// is. Computed whole, it stays as it is where no register is
    /// converted, and else goes through locals of the compiler's own.
    fn in_slots(&mut self, value: Vec<Instr>, registers: &[(ValType, ValType)], out: &mut Vec<Instr>) {
        if registers.iter().all(|(own, slot)| own == slot) {
            out.extend(value);
            return;
        }
        let n = registers.len();
        if (n == 1 && value.len() == 1) || (n != 1 && self.split(&value, n)) {
            out.extend(value.into_iter().zip(registers).map(|(part, &(own, slot))| into_slot(part, own, slot)));
            return;
        }
        let temps: Vec<u32> = registers.iter().map(|&(own, _)| self.scratch_local(own)).collect();
        out.extend(value);
        out.extend(temps.iter().rev().map(|&temp| Instr::LocalTake(temp)));
        out.extend(temps.iter().zip(registers).map(|(&temp, &(own, slot))| into_slot(Instr::LocalGet(temp), own, slot)));
    }

    /// A field of a variant, read out of the slots of an enum that is a
    /// place: one read for each register, converted back.
    #[inline(never)]
    fn payload(&mut self, of: &Expr, variant: u32, field: u32) -> Vec<Instr> {
        let types = &self.program.types;
        let read = self.read_of(of).expect("an enum that is taken apart is a place");
        let registers = types.field_slots(of.ty(), variant as usize, field as usize);
        let first = (read.first + types.payload_field(of.ty(), variant as usize, field as usize).0) as usize;
        let reads: Vec<Instr> = match read.root {
            Place::Local(local) => {
                self.locals[local.0 as usize][first..first + registers.len()].iter().map(|&slot| Instr::LocalGet(slot)).collect()
            }
            Place::Global(global) => {
                let start = self.known.globals[global.0 as usize] + first as u32;
                (start..start + registers.len() as u32).map(|n| self.global_get(n, of.span.start)).collect()
            }
        };
        reads.into_iter().zip(registers).map(|(read, (own, slot))| out_of_slot(read, own, slot)).collect()
    }

    /// The tag of an enum that is a place: its first register.
    fn tag(&mut self, of: &Expr) -> Instr {
        let read = self.read_of(of).expect("an enum that is taken apart is a place");
        match read.root {
            Place::Local(local) => Instr::LocalGet(self.locals[local.0 as usize][read.first as usize]),
            Place::Global(global) => self.global_get(self.known.globals[global.0 as usize] + read.first, of.span.start),
        }
    }

    /// An expression's value where it has one; where it has none, what
    /// evaluating it does.
    fn value_or_effect(&mut self, e: &Expr, out: &mut Vec<Instr>) {
        let values = self.values(e);
        out.extend(values);
    }

    // ------------------------------------------------------------ registers

    /// The registers an assignment sets.
    fn registers(&self, target: &Target) -> Registers {
        let (first, count) = (target.first as usize, target.count as usize);
        match target.root {
            Place::Local(local) => Registers::of(self.locals[local.0 as usize][first..first + count].to_vec()),
            Place::Global(global) => {
                let start = self.known.globals[global.0 as usize] + target.first;
                Registers { global: true, ..Registers::of((start..start + target.count).collect()) }
            }
        }
    }

    /// Whether an instruction leaves exactly one value, taking nothing
    /// from the stack but its operands.
    fn one_value(&self, i: &Instr) -> bool {
        match i {
            Instr::I32Const(_) | Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_) => true,
            Instr::LocalGet(_) | Instr::GlobalGet(_) | Instr::LocalTee(..) | Instr::MemorySize => true,
            Instr::Op(_, operands) => !operands.is_empty(),
            Instr::Mem(op, _, operands) => !op.is_store() && !operands.is_empty(),
            Instr::Block { result, .. } | Instr::Loop { result, .. } | Instr::If { result, .. } | Instr::Chain { result, .. } => {
                result.len() == 1
            }
            // (a body put in at a call is one expression, as the call is,
            // whatever its statements are)
            Instr::Seq(results, _) => *results == 1,
            Instr::At(_, inner) => self.one_value(inner),
            // (several expressions are no one instruction for their value)
            Instr::Beside(_) => false,
            Instr::Call(number, _) => {
                match number.checked_sub(self.imports + self.known.written).map(|at| self.helpers[at as usize]) {
                    Some(Helper::Wide(n, op)) => op.gives(n) == 1,
                    Some(Helper::CastBelowWide(_) | Helper::FitsWide(_)) => false,
                    // (any other function the compiler adds gives one value)
                    Some(_) => true,
                    None => self.known.gives.get(number) == Some(&1),
                }
            }
            // These leave nothing, or take what is on the stack
            Instr::LocalSet(..)
            | Instr::LocalTake(_)
            | Instr::GlobalSet(..)
            | Instr::GlobalTake(_)
            | Instr::Bulk(..)
            | Instr::Drop
            | Instr::Br(_)
            | Instr::BrIf(..)
            | Instr::Return
            | Instr::Unreachable => false,
        }
    }

    /// Whether the instructions are the `n` values of a value, one each:
    /// then each can be taken by itself. Otherwise the values are taken
    /// from the stack, which is right for any code that leaves `n`.
    fn split(&self, value: &[Instr], n: usize) -> bool {
        value.len() == n && value.iter().all(|part| self.one_value(part))
    }

    /// Assigns a value to registers. A value of several parts is set part
    /// by part where it is written out that way. Where a later part reads
    /// a register an earlier part sets (`p = Point(p.y, p.x)`) it would
    /// see the new value, so then, as for a value that arrives in one
    /// piece, the whole value goes on the stack first. An enum in it does
    /// where one of its own parts leaves.
    fn set_registers(&mut self, regs: &Registers, mut value: Vec<Instr>, out: &mut Vec<Instr>) {
        let n = regs.ids.len();
        if n == 1 && value.len() == 1 {
            out.push(regs.set(0, value.pop().unwrap()));
            return;
        }
        if n != 1 && self.split(&value, n) {
            let order: HashMap<u32, usize> = regs.ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
            // A read is a get, a tee or a set of the register. A call may
            // read any global.
            let reads_earlier = |part: &Instr, i: usize| {
                let mut found = false;
                part.walk(&mut |x| {
                    found |= match x {
                        Instr::Call(..) => regs.global && i > 0,
                        Instr::LocalGet(id) | Instr::LocalTee(id, _) | Instr::LocalSet(id, _) | Instr::LocalTake(id) if !regs.global => {
                            order.get(id).is_some_and(|&at| at < i)
                        }
                        Instr::GlobalGet(id) | Instr::GlobalSet(id, _) | Instr::GlobalTake(id) if regs.global => {
                            order.get(id).is_some_and(|&at| at < i)
                        }
                        // (a register of the other kind, and what names none)
                        Instr::LocalGet(_) | Instr::LocalTee(..) | Instr::LocalSet(..) | Instr::LocalTake(_) => false,
                        Instr::GlobalGet(_) | Instr::GlobalSet(..) | Instr::GlobalTake(_) => false,
                        Instr::I32Const(_) | Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_) => false,
                        Instr::Op(..) | Instr::Drop | Instr::Block { .. } | Instr::Seq(..) | Instr::Loop { .. } => false,
                        Instr::Beside(_) | Instr::At(..) => false,
                        Instr::If { .. } | Instr::Chain { .. } | Instr::Br(_) | Instr::BrIf(..) | Instr::Return | Instr::Unreachable => {
                            false
                        }
                        // (memory is no register)
                        Instr::Mem(..) | Instr::Bulk(..) | Instr::MemorySize => false,
                    }
                });
                found
            };
            if !value.iter().enumerate().any(|(i, part)| reads_earlier(part, i)) {
                let leaves = |these: &&Range<usize>| value[these.start + 1..these.end].iter().any(Instr::leaves);
                let at_once: Vec<_> = regs.at_once.iter().filter(leaves).cloned().collect();
                let mut value = value.into_iter();
                let mut at = 0;
                for these in at_once.into_iter().chain(std::iter::once(n..n)) {
                    out.extend((at..these.start).zip(value.by_ref()).map(|(i, part)| regs.set(i, part)));
                    at = these.end;
                    regs.set_at_once(these.clone(), value.by_ref().take(these.len()), out);
                }
                return;
            }
        }
        // An if that gives two sets them in its arms, not over the stack,
        // where an arm computes one
        if n == 2 {
            // (what an `if let` holds first is written before its `if`)
            if let Some(Instr::Beside(_)) = value.last() {
                if let Some(Instr::Beside(body)) = value.pop() {
                    value.extend(body);
                }
            }
            // (an `if` whose arms set what it gives is no expression, and has
            // no place of its own)
            // (a test of several expressions is not told from the arms)
            let several = |cond: &Instr| matches!(cond, Instr::Beside(_));
            let simple =
                |arm: &[Instr]| self.split(arm, 2) && arm.iter().all(|i| matches!(i.bare(), Instr::LocalGet(_) | Instr::I32Const(_)));
            match value.pop().map(Instr::open) {
                Some((_, Instr::If { label, result, cond, then, otherwise }))
                    if result.len() == 2 && !several(&cond) && !(simple(&then) && simple(&otherwise)) =>
                {
                    out.extend(value);
                    let (mut yes, mut no) = (Vec::new(), Vec::new());
                    self.set_registers(regs, then, &mut yes);
                    self.set_registers(regs, otherwise, &mut no);
                    out.push(Instr::If { label, result: Vec::new(), cond, then: yes, otherwise: no });
                    return;
                }
                Some((_, Instr::Chain { result, mut arms, otherwise }))
                    if result.len() == 2 && !arms.first().is_some_and(|(cond, _)| several(cond)) =>
                {
                    out.extend(value);
                    // From a test of several expressions on, the chain is
                    // one value, taken whole
                    let whole = arms.iter().position(|(cond, _)| several(cond)).map(|at| arms.split_off(at));
                    // The last test and what follows it are an if of their
                    // own, in the else of the one before
                    let last = match arms.last() {
                        Some((_, then)) if whole.is_none() && simple(then) && simple(&otherwise) => arms.pop(),
                        _ => None,
                    };
                    let mut tests = Vec::new();
                    for (cond, then) in arms {
                        let mut sets = Vec::new();
                        self.set_registers(regs, then, &mut sets);
                        tests.push((cond, sets));
                    }
                    let mut rest = Vec::new();
                    match (whole, last) {
                        (Some(whole), _) => {
                            let chain = self.test_chain(whole, otherwise, result);
                            self.set_registers(regs, chain, &mut rest)
                        }
                        (None, Some((cond, then))) => self.set_registers(
                            regs,
                            vec![Instr::If { label: None, result, cond: Box::new(cond), then, otherwise }],
                            &mut rest,
                        ),
                        (None, None) => self.set_registers(regs, otherwise, &mut rest),
                    }
                    out.push(Instr::Chain { result: Vec::new(), arms: tests, otherwise: rest });
                    return;
                }
                Some((marks, last)) => value.push(last.at(&marks)),
                None => {}
            }
        }
        regs.set_at_once(0..n, value, out);
    }

    /// Which registers of a value of a type are an enum's.
    fn enums_of(&self, ty: TyId) -> Vec<Range<usize>> {
        let types = &self.program.types;
        if !types.holds_enum(ty) {
            return Vec::new();
        }
        let mut at = 0;
        let registers = types.leaves(ty).into_iter().map(|(_, ty)| {
            let first = at;
            at += types.count(ty) as usize;
            (ty, first..at)
        });
        registers.filter(|(ty, these)| types.variants(*ty).is_some() && these.len() > 1).map(|(_, these)| these).collect()
    }

    /// Sets locals, one for each wasm value of `value`, to its values.
    fn set_locals(&self, slots: &[u32], mut value: Vec<Instr>, out: &mut Vec<Instr>) {
        if slots.len() == 1 && value.len() == 1 {
            out.push(Instr::LocalSet(slots[0], Box::new(value.pop().unwrap())));
        } else if slots.len() != 1 && self.split(&value, slots.len()) {
            out.extend(slots.iter().zip(value).map(|(&slot, part)| Instr::LocalSet(slot, Box::new(part))));
        } else {
            out.extend(value);
            out.extend(slots.iter().rev().map(|&slot| Instr::LocalTake(slot)));
        }
    }

    /// A value computed for `_`, or as a statement, and dropped: each wasm
    /// value it is, where the code says which, for what it does alone.
    fn dropped(&self, value: Vec<Instr>, count: usize, out: &mut Vec<Instr>) {
        if count == 0 {
            out.extend(value);
        } else if value.len() == count && (count == 1 || self.split(&value, count)) {
            for part in value {
                effects_of(part, out);
            }
        } else {
            out.extend(value);
            out.extend((0..count).map(|_| Instr::Drop));
        }
    }

    /// The values `start..start + count` of a value of these types that is
    /// no variable's: the parts themselves where the code says which they
    /// are and the others can be left out, and else taken from the stack,
    /// through locals of the compiler's own where values lie below them.
    fn select_values(&mut self, value: Vec<Instr>, types: &[ValType], start: usize, count: usize) -> Vec<Instr> {
        let kept = |i: usize| i >= start && i < start + count;
        let parts = types.len() == 1 && value.len() == 1 || self.split(&value, types.len());
        if parts && value.iter().enumerate().all(|(i, part)| if kept(i) { is_repeatable(part) } else { is_droppable(part) }) {
            return value.into_iter().skip(start).take(count).collect();
        }
        let results = types[start..start + count].to_vec();
        let mut body = value;
        body.extend((0..types.len() - start - count).map(|_| Instr::Drop));
        if start > 0 {
            let temps: Vec<u32> = match self.len_at.take() {
                Some(at) => {
                    let name = format!("__len_{at}");
                    vec![self.kept_local_as(name, ValType::I32, at, LENGTH_PLACE)]
                }
                None => results.iter().map(|&ty| self.scratch_local(ty)).collect(),
            };
            body.extend(temps.iter().rev().map(|&temp| Instr::LocalTake(temp)));
            body.extend((0..start).map(|_| Instr::Drop));
            body.extend(temps.iter().map(|&temp| Instr::LocalGet(temp)));
        }
        vec![Instr::Block { label: String::new(), result: results, body }]
    }

    /// The values of a tuple's elements, as written, put in the order of
    /// the fields: `order` gives the element of each field. An element
    /// that is free to move is computed at its field's place: nothing that
    /// runs before or after it can tell. The others are computed in the
    /// order written: one that comes after its field's place waits there
    /// in locals of the compiler's own.
    fn in_field_order(&mut self, parts: Vec<Vec<Instr>>, order: &[u32], types: &[Vec<ValType>]) -> Vec<Instr> {
        let mut set = std::collections::HashSet::new();
        for instr in parts.iter().flatten() {
            instr.walk(&mut |i| {
                if let Instr::LocalSet(n, _) | Instr::LocalTee(n, _) | Instr::LocalTake(n) = i {
                    set.insert(*n);
                }
            });
        }
        let free: Vec<bool> = parts
            .iter()
            .map(|part| {
                part.iter().all(|instr| {
                    let mut reads = false;
                    instr.walk(&mut |i| reads |= matches!(i, Instr::GlobalGet(_)) || matches!(i, Instr::LocalGet(n) if set.contains(n)));
                    is_droppable(instr) && !reads
                })
            })
            .collect();
        let mut parts: Vec<Option<Vec<Instr>>> = parts.into_iter().map(Some).collect();
        let mut waiting: Vec<Option<Vec<u32>>> = vec![None; parts.len()];
        let mut out = Vec::new();
        // Every element before this one is free or computed
        let mut reached = 0;
        for &element in order {
            let element = element as usize;
            // The elements written before this one that are not free go
            // first, in the order written, each into locals of its own
            while reached < element && !free[element] {
                let earlier = reached;
                reached += 1;
                if free[earlier] || waiting[earlier].is_some() || parts[earlier].is_none() {
                    continue;
                }
                let locals: Vec<u32> = types[earlier].iter().map(|&ty| self.scratch_local(ty)).collect();
                let value = parts[earlier].take().unwrap_or_default();
                self.set_locals(&locals, value, &mut out);
                waiting[earlier] = Some(locals);
            }
            match &waiting[element] {
                Some(locals) => out.extend(locals.iter().map(|&local| Instr::LocalGet(local))),
                None => out.extend(parts[element].take().unwrap_or_default()),
            }
        }
        out
    }

    /// An array literal has been written out: the first with an element
    /// that is computed says where the local stands that the lengths of
    /// slices are held in (`store_element`).
    fn array_written(&mut self, e: &Expr, elements: &[Expr]) {
        if self.slot_at.is_none() && self.program.types.is_array(e.ty()) && elements.iter().any(|e| self.computed(e)) {
            self.slot_at = Some(e.span.end.saturating_sub(1));
        }
    }

    /// Whether an element of an array is computed where the program runs.
    /// (A row is its elements.)
    fn computed(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Const(_) | ExprKind::Data(_) | ExprKind::Repeat(..) => false,
            ExprKind::Tuple { parts, .. } => !self.program.types.is_array(e.ty()) && parts.iter().any(|e| self.computed(e)),
            ExprKind::Cell { stores, .. } => !stores.is_empty(),
            ExprKind::Convert(_, inner) => self.computed(inner),
            _ => true,
        }
    }

    /// The instructions of an expression's value: where they are as many
    /// as its registers and each leaves one value (`split`), they are its
    /// values, one each.
    fn values(&mut self, e: &Expr) -> Vec<Instr> {
        let e = written(e);
        let ty = e.ty();
        // (as `expr`, this keeps nothing on the stack: an arm with work is
        // a function of its own)
        let values = match &e.kind {
            ExprKind::Tuple { parts, order, .. } => {
                let values = self.tuple_values(parts, order.as_deref());
                self.array_written(e, parts);
                values
            }
            ExprKind::Repeat(element, n, _) => {
                let values = self.repeat_values(element, n.number() as u32);
                self.array_written(e, std::slice::from_ref(element));
                values
            }
            ExprKind::Part { .. } => self.part_values(e),
            // (a range is its address and its count, where nothing is kept for them)
            ExprKind::Range { .. } => self.range_values(e),
            ExprKind::None => self.types_of(ty).iter().map(|_| Instr::I32Const(0)).collect(),
            ExprKind::Variant { index, parts, order } => self.variant(ty, *index, parts, order.as_deref()),
            ExprKind::Payload { of, variant, field } => self.payload(of, *variant, *field),
            ExprKind::View { of, from, to } => self.view_values(of, from.number() as u32, to.number() as u32),
            // (a literal given its type is the literal)
            ExprKind::Convert(_, inner) if self.compound(ty) && self.limbs(ty).is_none() => self.values(inner),
            ExprKind::At { address, offset, .. } if self.compound(ty) => self.loaded(address, *offset, ty),
            ExprKind::After(first, second) => self.after_values(first, second, ty),
            _ if !self.compound(ty) => self.single(e, self.val_type(ty).is_some()),
            ExprKind::Local(local, _) => self.locals[local.0 as usize].iter().map(|&slot| Instr::LocalGet(slot)).collect(),
            ExprKind::Global(global, _) => self.global_values(*global, ty, e.span.start),
            // One instruction leaves all of the value: a call, an `if`
            ExprKind::If { .. } => self.range_values(e),
            ExprKind::Call(..) | ExprKind::Coalesce { .. } | ExprKind::Element { .. } | ExprKind::Error | ExprKind::AtFloat => {
                self.single(e, false)
            }
            ExprKind::Promised { value, claim, at } => self.promised_values(value, claim, *at),
            // (an integer of several registers that is computed here)
            ExprKind::Const(_)
            | ExprKind::Neg(_)
            | ExprKind::Complement(_)
            | ExprKind::Binary(..)
            | ExprKind::ShrExact(..)
            | ExprKind::Convert(..)
            | ExprKind::Builtin(..)
            | ExprKind::Stored
                if self.limbs(ty).is_some() =>
            {
                self.wide_values(e, self.program.types.count(ty) as usize)
            }
            // (an address is one register, and so is any other value that a
            // compound assignment reads of its place)
            ExprKind::At { .. }
            | ExprKind::Move { .. }
            | ExprKind::Offset { .. }
            | ExprKind::Data(_)
            | ExprKind::Cell { .. }
            | ExprKind::Stored => self.single(e, false),
            // (none of these is a struct, a tuple or an array)
            ExprKind::Const(_)
            | ExprKind::Neg(_)
            | ExprKind::Complement(_)
            | ExprKind::Binary(..)
            | ExprKind::ShrExact(..)
            | ExprKind::Convert(..)
            | ExprKind::Builtin(..)
            | ExprKind::Not(_)
            | ExprKind::Compare(..)
            | ExprKind::And(..)
            | ExprKind::Or(..)
            | ExprKind::Tag(_)
            | ExprKind::Held { .. }
            | ExprKind::IsNone { .. }
            | ExprKind::Bind { .. }
            | ExprKind::Size(_)
            | ExprKind::Known { .. } => self.single(e, false),
        };
        self.all_of_expr(e, values)
    }

    /// The one instruction of a value, among the values of several: read
    /// as the number it is where it is `kept`.
    #[inline(never)]
    fn single(&mut self, e: &Expr, kept: bool) -> Vec<Instr> {
        let (one, clean) = self.expr(e);
        // (a read of a variable of type `()` is no instruction)
        if matches!(&one, Instr::Seq(0, body) if body.is_empty()) {
            return Vec::new();
        }
        vec![if kept && !clean { self.normalize(one, e.ty()) } else { one }]
    }

    #[inline(never)]
    fn range_values(&mut self, e: &Expr) -> Vec<Instr> {
        match self.expr(e).0 {
            Instr::Seq(_, parts) => parts,
            whole => vec![whole],
        }
    }

    /// A value put in a local of the compiler's own, which gets its wasm
    /// locals here.
    #[inline(never)]
    fn hold(&mut self, local: hir::LocalId, value: &Expr) -> Vec<Instr> {
        let types = self.types_of(value.ty());
        let mut body = self.values(value);
        let temps: Vec<u32> = types.iter().map(|&ty| self.scratch_local(ty)).collect();
        body.extend(temps.iter().rev().map(|&temp| Instr::LocalTake(temp)));
        self.locals[local.0 as usize] = temps;
        body
    }

    /// A value computed once into a local of the compiler's own, whose
    /// wasm locals are made here, and then what reads it.
    #[inline(never)]
    fn held_in(&mut self, local: hir::LocalId, value: &Expr, then: &Expr) -> Instr {
        let mut body = self.hold(local, value);
        body.push(self.kept(then));
        Instr::Seq(1, body)
    }

    /// The registers of a value read from memory.
    #[inline(never)]
    fn loaded(&mut self, address: &Expr, offset: u32, ty: TyId) -> Vec<Instr> {
        let address = self.address(address);
        self.load(ty, address, offset)
    }

    #[inline(never)]
    fn global_values(&mut self, global: hir::GlobalId, ty: TyId, at: u32) -> Vec<Instr> {
        let start = self.known.globals[global.0 as usize];
        (start..start + self.program.types.count(ty) as u32).map(|n| self.global_get(n, at)).collect()
    }

    /// `let r = xs[a..b]`, `let r = xs[a..b] ?? ys`, where the statements
    /// after it read no more of the slice than its elements.
    #[inline(never)]
    fn let_elements(&mut self, local: hir::LocalId, value: &Expr, reads: hir::Reads, out: &mut Vec<Instr>) {
        let mut elements = self.elements_of(value);
        out.append(&mut elements.setup);
        match elements.range.take() {
            Some(range) => self.set_to_range(local, &range, elements.pair, (reads, true, elements.tested), out),
            None => {
                let regs = Registers::of(self.locals[local.0 as usize].clone());
                self.set_registers(&regs, elements.pair, out);
            }
        }
    }

    /// A block's statements, and its deferred calls where control falls
    /// off its end.
    fn block(&mut self, stmts: &[Stmt]) -> Vec<Instr> {
        let mut out = Vec::new();
        self.deferred.push(Vec::new());
        for stmt in stmts {
            self.stmt(stmt, &mut out);
        }
        // (a block that ends by leaving ran them there)
        if !hir::exits(stmts) {
            self.run_deferred(1, &mut out);
        }
        self.deferred.pop();
        out
    }

    /// The deferred calls of the innermost `blocks` open blocks, the newest
    /// first (reference 5.4): what a way out of them runs.
    fn run_deferred(&mut self, blocks: usize, out: &mut Vec<Instr>) {
        let open = self.deferred.len();
        let calls: Vec<Expr> = self.deferred[open - blocks..].iter().rev().flat_map(|block| block.iter().rev().cloned()).collect();
        for call in calls {
            self.at = self.places.then_some(call.span.start);
            self.written_again(call.span, |lower| lower.stmt(&Stmt::Expr(call), out));
        }
    }

    /// Writes out what stands once in the source and is written out more
    /// than once: a deferred call at each way out, an element at each
    /// place it is repeated to. It is one expression, so each time it
    /// keeps its operands in the same locals.
    fn written_again(&mut self, span: Span, write: impl FnOnce(&mut Self)) {
        let key = (span.start, span.end);
        let around = self.replay.take();
        self.replay = Some(match self.kept_again.get(&key) {
            Some(kept) => (kept.clone(), 0, false),
            None => (Vec::new(), 0, true),
        });
        write(self);
        if let Some((kept, _, true)) = self.replay.take() {
            self.kept_again.insert(key, kept);
        }
        self.replay = around;
    }

    /// What an expression that is written out again kept the time before.
    fn kept_before(&mut self) -> Option<u32> {
        match &mut self.replay {
            Some((kept, at, false)) => {
                let before = kept.get(*at).copied();
                *at += 1;
                before
            }
            _ => None,
        }
    }

    fn keeps(&mut self, n: u32) -> u32 {
        if let Some((kept, _, true)) = &mut self.replay {
            kept.push(n);
        }
        n
    }

    fn stmt(&mut self, stmt: &Stmt, out: &mut Vec<Instr>) {
        if let Stmt::At(at) = stmt {
            self.at = Some(*at);
            return;
        }
        let (at, from) = (self.at.take(), out.len());
        self.stmt_code(stmt, out);
        if let Some(at) = at {
            self.all_of_statement(at, from, out);
        }
    }

    fn stmt_code(&mut self, stmt: &Stmt, out: &mut Vec<Instr>) {
        match stmt {
            Stmt::Set(target, value) | Stmt::Let(target, value) => {
                let declares = matches!(stmt, Stmt::Let(..));
                // (a slice that a `let` gives a range, or a fallback where
                // it does not fit, and that nothing after reads whole)
                if let (true, Place::Local(local)) = (declares, target.root) {
                    let reads = self.func.locals[local.0 as usize].reads;
                    if reads != hir::Reads::All {
                        self.let_elements(local, value, reads, out);
                        return;
                    }
                }
                let mut regs = self.registers(target);
                // (nothing reads a variable whose `let` is left)
                if !declares {
                    regs.at_once = self.enums_of(value.ty());
                }
                // (what a range keeps is kept first, and its two values set
                // apart, where a variable is declared with another value than
                // the range itself)
                let apart = declares && !matches!(value.kind, ExprKind::Range { .. });
                let mut value = self.values(value);
                if let (1, true, Some(Instr::Block { label, result, body })) = (value.len(), apart, value.first_mut().map(Instr::bare_mut))
                {
                    if label.is_empty() && result.len() == 2 && body.len() > 2 && regs.ids.len() == 2 {
                        let parts = body.split_off(body.len() - 2);
                        if self.split(&parts, 2) {
                            out.append(body);
                            value = parts;
                        } else {
                            body.extend(parts);
                        }
                    }
                }
                self.set_registers(&regs, value, out);
            }
            Stmt::Store(place, value) => self.store(place, value, out),
            Stmt::Bulk(bulk) => self.bulk(bulk, out),
            Stmt::Unpack(takers, value) => {
                // The whole value, then its fields off the stack, the last first
                let value = self.values(value);
                out.extend(value);
                for taker in takers.iter().rev() {
                    let Some(target) = &taker.to else {
                        out.extend((0..taker.count).map(|_| Instr::Drop));
                        continue;
                    };
                    // A field of another type than its variable is converted where it lies
                    if let Some((from, to)) = taker.widen {
                        let converted = self.converted_there(from, to);
                        out.extend(converted);
                    }
                    let regs = self.registers(target);
                    out.extend(regs.ids.iter().rev().map(|&id| if regs.global { Instr::GlobalTake(id) } else { Instr::LocalTake(id) }));
                }
            }
            Stmt::Expr(e @ Expr { kind: ExprKind::Call(id, args), ty, span })
                if self.callee(*id).1.is_some_and(|callee| callee.captures.iter().any(|c| c.written)) =>
            {
                // A call that writes captured variables, as a statement: no block
                let (call, written) = self.call(*id, args, *span);
                out.push(self.of_expr(e, call));
                out.extend(written.iter().rev().map(|&local| Instr::LocalTake(local)));
                if let Ty::Is(ty) = ty {
                    out.extend((0..self.program.types.count(*ty)).map(|_| Instr::Drop));
                }
            }
            // An element of data that an index proven in range picks is not
            // loaded where nothing takes it: no load of it can trap. Its
            // address is computed, for what that does.
            Stmt::Expr(e) if self.discarded(e, false, out) => {}
            Stmt::Expr(e) if self.compound(e.ty()) => {
                let value = self.values(e);
                self.dropped(value, self.program.types.count(e.ty()) as usize, out);
            }
            Stmt::Expr(e) => {
                if self.val_type(e.ty()).is_some() {
                    // (as the number it is: what cuts it to its width is
                    // an operator, dropped with it unless it is kept whole)
                    let instr = self.kept(e);
                    effects_of(instr, out);
                } else {
                    self.value_or_effect(e, out);
                }
            }
            Stmt::If { branches, otherwise } => {
                let chain = self.if_chain(branches, otherwise);
                out.extend(chain);
            }
            Stmt::While { cond, body } => {
                self.frames.push(Frame {
                    break_label: "break".into(),
                    continue_label: Some("continue".into()),
                    blocks: self.deferred.len(),
                });
                let test = self.kept(cond);
                let test = self.of_statement(cond.span.start, test);
                let mut inner = vec![Instr::BrIf("break".into(), Box::new(Instr::op1(Op::I32Eqz, test)))];
                inner.extend(self.block(body));
                inner.push(Instr::Br("continue".into()));
                self.frames.pop();
                out.push(Instr::Block {
                    label: "break".into(),
                    result: Vec::new(),
                    body: vec![Instr::Loop { label: "continue".into(), result: Vec::new(), body: inner }],
                });
            }
            Stmt::Loop { label, body } => {
                let (break_label, continue_label) = match label {
                    Some(name) => (format!("{name}.break"), name.clone()),
                    None => ("break".to_string(), "continue".to_string()),
                };
                self.frames.push(Frame {
                    break_label: break_label.clone(),
                    continue_label: Some(continue_label.clone()),
                    blocks: self.deferred.len(),
                });
                let mut inner = self.block(body);
                inner.push(Instr::Br(continue_label.clone()));
                self.frames.pop();
                out.push(Instr::Block {
                    label: break_label,
                    result: Vec::new(),
                    body: vec![Instr::Loop { label: continue_label, result: Vec::new(), body: inner }],
                });
            }
            Stmt::Do { label, body } => {
                let label = label.clone().unwrap_or_else(|| "do".to_string());
                self.frames.push(Frame { break_label: label.clone(), continue_label: None, blocks: self.deferred.len() });
                let body = self.block(body);
                self.frames.pop();
                out.push(Instr::Block { label, result: Vec::new(), body });
            }
            Stmt::For { var, count, body, breaks, count_breaks, count_continues } => {
                // A count that leaves the loop leaves a block around all of it
                if *count_breaks {
                    let mut inner = Vec::new();
                    self.count_loop(*var, count, body, *breaks, *count_continues, &mut inner);
                    out.push(Instr::Block { label: "break".into(), result: Vec::new(), body: inner });
                } else {
                    self.count_loop(*var, count, body, *breaks, *count_continues, out);
                }
            }
            Stmt::Each { of_breaks: true, .. } => {
                let mut inner = Vec::new();
                self.each_loop(stmt, &mut inner);
                out.push(Instr::Block { label: "break".into(), result: Vec::new(), body: inner });
            }
            Stmt::Each { .. } => self.each_loop(stmt, out),
            Stmt::Defer(call) => self.deferred.last_mut().expect("a statement is in a block").push(call.clone()),
            Stmt::Return { value, when } => {
                // The value is computed, then every open block's deferred
                // calls run, which leave it where it is. They are written
                // first, then the condition, then the value: the locals of
                // the bodies put in stand in that order.
                let mut ran = Vec::new();
                self.run_deferred(self.deferred.len(), &mut ran);
                let cond = when.as_ref().map(|cond| self.kept(cond));
                let mut then = Vec::new();
                if let Some(value) = value {
                    self.value_or_effect(value, &mut then);
                }
                then.extend(ran);
                self.give_back(&mut then);
                // (in a body put in at a call, it leaves that body's block)
                then.push(match &mut self.exit {
                    Some(exit) => {
                        exit.used = true;
                        Instr::Br(exit.label.clone())
                    }
                    None => Instr::Return,
                });
                match cond {
                    None => out.extend(then),
                    Some(cond) => {
                        out.push(Instr::If { label: None, result: Vec::new(), cond: Box::new(cond), then, otherwise: Vec::new() })
                    }
                }
            }
            Stmt::Break { frame, when } => {
                let frame = &self.frames[self.frames.len() - 1 - *frame as usize];
                let (label, blocks) = (frame.break_label.clone(), frame.blocks);
                self.branch(label, blocks, when, out);
            }
            Stmt::Continue { frame, when } => {
                let frame = &self.frames[self.frames.len() - 1 - *frame as usize];
                let (label, blocks) = (frame.continue_label.clone().expect("continue names a loop"), frame.blocks);
                self.branch(label, blocks, when, out);
            }
            Stmt::Assert { cond, offset } => {
                let mut then = Vec::new();
                if self.asserts {
                    then.push(Instr::Call(0, vec![Instr::I32Const(*offset as i32)]));
                }
                then.push(Instr::Unreachable);
                let cond = Instr::op1(Op::I32Eqz, self.kept(cond));
                out.push(Instr::If { label: None, result: Vec::new(), cond: Box::new(cond), then, otherwise: Vec::new() });
            }
            Stmt::Unreachable | Stmt::NoVariant => out.push(Instr::Unreachable),
            Stmt::Known(_) | Stmt::At(_) => {}
        }
    }

    /// A `break` or `continue` to `label`, out of the blocks opened since
    /// `blocks` were open: their deferred calls run first.
    fn branch(&mut self, label: String, blocks: usize, when: &Option<Expr>, out: &mut Vec<Instr>) {
        // (the deferred calls are written before the condition)
        let mut then = Vec::new();
        // (two deferred calls that come to nothing are still two)
        let several = self.deferred[blocks..].iter().flatten().count() > 1;
        self.run_deferred(self.deferred.len() - blocks, &mut then);
        let cond = when.as_ref().map(|cond| self.kept(cond));
        match cond {
            Some(cond) if then.is_empty() && !several => out.push(Instr::BrIf(label, Box::new(cond))),
            Some(cond) => {
                then.push(Instr::Br(label));
                out.push(Instr::If { label: None, result: Vec::new(), cond: Box::new(cond), then, otherwise: Vec::new() });
            }
            None => {
                out.extend(then);
                out.push(Instr::Br(label));
            }
        }
    }

    /// `if`/`elif`/`else` as statements: an `elif` is an `if` in the `else`.
    fn if_chain(&mut self, branches: &[(Expr, Vec<Stmt>)], otherwise: &[Stmt]) -> Vec<Instr> {
        let mut arms: Vec<Option<optionals::Arm>> = branches.iter().map(|_| None).collect();
        let mut rest = Vec::new();
        for at in chain_order(branches.len()) {
            match at {
                Some(i) => arms[i] = Some(self.arm(&branches[i].0, &mut |lower| lower.block(&branches[i].1))),
                None => rest = self.block(otherwise),
            }
        }
        self.chain(arms.into_iter().flatten().collect(), rest, Vec::new())
    }

    /// Tests tried in turn, the first that holds giving its `then`, and
    /// `otherwise` where none does (reference 11.3): `if`s each in the
    /// `else` of the one before.
    fn test_chain(&mut self, mut tests: Vec<(Instr, Vec<Instr>)>, otherwise: Vec<Instr>, result: Vec<ValType>) -> Vec<Instr> {
        match tests.len() {
            0 => otherwise,
            1 => {
                let (cond, then) = tests.pop().unwrap();
                vec![Instr::If { label: None, result, cond: Box::new(cond), then, otherwise }]
            }
            _ => vec![Instr::Chain { result, arms: tests, otherwise }],
        }
    }

    fn count_loop(&mut self, var: hir::LocalId, count: &Expr, body: &[Stmt], breaks: bool, again: bool, out: &mut Vec<Instr>) {
        let i = self.locals[var.0 as usize][0];
        let signed = matches!(self.program.types.int(count.ty()), Some((_, true)));
        // A count that is a number of 0 or less is nothing at all
        let nothing = match &written(count).kind {
            ExprKind::Const(Const::Int(n)) => n.to_i64().unwrap_or(0) <= 0,
            ExprKind::Size(n) => n.number() == 0,
            _ => false,
        };
        if nothing {
            // (a body put in that returns from inside it has its block all
            // the same: the return is written, and the loop that holds it
            // is what comes to nothing)
            if let (Some(exit), true) = (&mut self.exit, has_return(body)) {
                exit.used = true;
            }
            return;
        }
        // The body is written before the count, and the count's own local
        // is made after both: what the compiler adds in the body comes
        // first, then what it adds in the count, then that local
        self.frames.push(Frame { break_label: "break".into(), continue_label: Some("continue".into()), blocks: self.deferred.len() });
        let stmts = body;
        let body = self.block(body);
        // (the count's own break and continue are the loop's: a continue
        // there computes the count again)
        let value = self.kept(count);
        self.frames.pop();
        let value = if again { Instr::Loop { label: "continue".into(), result: vec![ValType::I32], body: vec![value] } } else { value };
        // A count whose code is one number is that number where the loop
        // tests it: nothing holds it, and above 0 the loop needs no guard
        let number = match &value {
            Instr::I32Const(n) => Some(if signed { *n as i64 } else { *n as u32 as i64 }),
            _ => None,
        };
        // Any other count is read once, before the loop: into a local of
        // its own, unless it is a variable the body does not change
        let held = (number.is_none() && self.count_is_held(count, stmts)).then(|| {
            self.slots.push(Slot { name: "__tmp".into(), ty: ValType::I32, order: (2, 0, 0), declared: false });
            self.slots.len() as u32 - 1
        });
        if let Some(held) = held {
            if self.depth > 0 {
                self.slots[held as usize].order = (3, 0, 0);
                self.scratch.push(held);
            } else {
                self.slots[held as usize].order = (2, 1, self.counts);
                self.counts += 1;
            }
        }
        let n = match held {
            Some(held) => {
                out.push(Instr::LocalSet(held, Box::new(value)));
                Instr::LocalGet(held)
            }
            None => value,
        };
        out.push(Instr::LocalSet(i, Box::new(Instr::I32Const(0))));
        let step = Instr::LocalTee(i, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(i), Instr::I32Const(1))));
        let again = Instr::BrIf("__next".into(), Box::new(Instr::op2(Op::I32LtU, step, n.clone())));
        let the_loop = Instr::Loop {
            label: "__next".into(),
            result: Vec::new(),
            body: vec![Instr::Block { label: "continue".into(), result: Vec::new(), body }, again],
        };
        if matches!(number, Some(n) if n > 0) {
            // No guard: the loop alone, in a block where the body breaks
            out.push(if breaks { Instr::Block { label: "break".into(), result: Vec::new(), body: vec![the_loop] } } else { the_loop });
            return;
        }
        let guard = if signed { Instr::op2(Op::I32GtS, n, Instr::I32Const(0)) } else { n };
        out.push(Instr::If {
            label: Some("break".into()),
            result: Vec::new(),
            cond: Box::new(guard),
            then: vec![the_loop],
            otherwise: Vec::new(),
        });
    }

    /// Whether a loop's count has to be evaluated once into a local of its
    /// own: anything but a number, or a variable the body does not change.
    fn count_is_held(&self, count: &Expr, body: &[Stmt]) -> bool {
        match &written(count).kind {
            ExprKind::Const(_) | ExprKind::Size(_) | ExprKind::Error | ExprKind::AtFloat => false,
            ExprKind::Convert(Conversion::Widen, inner) if self.read_of(inner).is_some() => self.count_is_held(inner, body),
            // A variable or a part of one, unless the body may change the
            // registers that are read
            ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Part { .. } => match self.read_of(count) {
                Some(read) => self.changes(body, read),
                None => true,
            },
            // What is computed is computed once
            ExprKind::Neg(_)
            | ExprKind::Complement(_)
            | ExprKind::Not(_)
            | ExprKind::Binary(..)
            | ExprKind::ShrExact(..)
            | ExprKind::Compare(..)
            | ExprKind::And(..)
            | ExprKind::Or(..)
            | ExprKind::Convert(..)
            | ExprKind::None
            | ExprKind::IsNone { .. }
            | ExprKind::Coalesce { .. }
            | ExprKind::Element { .. }
            | ExprKind::Bind { .. }
            | ExprKind::Promised { .. }
            | ExprKind::Call(..)
            | ExprKind::Builtin(..)
            | ExprKind::If { .. }
            | ExprKind::Tuple { .. }
            | ExprKind::Repeat(..)
            | ExprKind::After(..)
            | ExprKind::Variant { .. }
            | ExprKind::Tag(_)
            | ExprKind::Payload { .. }
            | ExprKind::Held { .. }
            | ExprKind::Known { .. } => true,
            // (what is read of memory may be written by the body)
            ExprKind::At { .. }
            | ExprKind::Move { .. }
            | ExprKind::Range { .. }
            | ExprKind::View { .. }
            | ExprKind::Offset { .. }
            | ExprKind::Data(_)
            | ExprKind::Cell { .. }
            | ExprKind::Stored => true,
        }
    }

    /// The registers a value is read from, where it is a variable or a
    /// part of one.
    fn read_of(&self, e: &Expr) -> Option<hir::Target> {
        let count = self.program.types.count(e.ty()) as u32;
        let mut first = 0;
        let mut of = written(e);
        let root = loop {
            of = match &of.kind {
                ExprKind::Part { of: inner, index } => {
                    first += self.program.types.field_registers(inner.ty(), *index as usize).0;
                    inner
                }
                // (a view of elements of the same size is the slice)
                ExprKind::View { of: slice, from, to } if from == to => slice,
                ExprKind::Local(local, _) => break Place::Local(*local),
                ExprKind::Global(global, _) => break Place::Global(*global),
                _ => return None,
            };
        };
        Some(hir::Target { root, first, count, picked: false })
    }

    /// Whether statements may change a variable: they assign it, or call a
    /// function that may (any function a global, and a nested function the
    /// variables it writes).
    fn changes(&self, body: &[Stmt], read: hir::Target) -> bool {
        let expr = |e: &Expr| self.expr_changes(e, read);
        // (an assignment to other registers of the variable changes none of these)
        let sets = |to: &hir::Target| to.root == read.root && to.first < read.first + read.count && read.first < to.first + to.count;
        body.iter().any(|stmt| match stmt {
            Stmt::Set(target, value) | Stmt::Let(target, value) => sets(target) || expr(value),
            Stmt::Store(to, value) => expr(to) || expr(value),
            Stmt::Bulk(bulk) => expr(&bulk.to) || expr(&bulk.value),
            Stmt::Unpack(takers, value) => takers.iter().any(|t| t.to.as_ref().is_some_and(sets)) || expr(value),
            Stmt::Expr(e) | Stmt::Defer(e) => expr(e),
            Stmt::If { branches, otherwise } => {
                branches.iter().any(|(c, b)| expr(c) || self.changes(b, read)) || self.changes(otherwise, read)
            }
            Stmt::While { cond, body } => expr(cond) || self.changes(body, read),
            Stmt::Loop { body, .. } | Stmt::Do { body, .. } => self.changes(body, read),
            Stmt::For { var, count, body, .. } => Place::Local(*var) == read.root || expr(count) || self.changes(body, read),
            Stmt::Each { var, index, of, body, .. } => {
                var.is_some_and(|var| Place::Local(var) == read.root)
                    || index.is_some_and(|index| Place::Local(index) == read.root)
                    || expr(of)
                    || self.changes(body, read)
            }
            Stmt::Return { value, when } => value.as_ref().is_some_and(expr) || when.as_ref().is_some_and(expr),
            Stmt::Break { when, .. } | Stmt::Continue { when, .. } => when.as_ref().is_some_and(expr),
            Stmt::Assert { cond, .. } => expr(cond),
            Stmt::Known(_) | Stmt::Unreachable | Stmt::NoVariant | Stmt::At(_) => false,
        })
    }

    fn expr_changes(&self, e: &Expr, read: hir::Target) -> bool {
        use ExprKind::*;
        let place = read.root;
        let expr = |e: &Expr| self.expr_changes(e, read);
        match &e.kind {
            Call(id, args) => {
                let callee = self.callee(*id).1;
                let writes = match place {
                    Place::Global(_) => true,
                    Place::Local(local) => {
                        let slots = &self.locals[local.0 as usize];
                        let given_back =
                            |callee: &hir::Func| callee.captures.iter().any(|c| c.written && self.captured(callee, c) == slots.as_slice());
                        !slots.is_empty() && callee.is_some_and(given_back)
                    }
                };
                writes || args.iter().any(expr)
            }
            Builtin(_, args) => args.iter().any(expr),
            If { branches, otherwise, .. } => {
                let block = |b: &hir::Block| self.changes(&b.stmts, read) || b.value.as_ref().is_some_and(|v| expr(v));
                branches.iter().any(|(c, b)| expr(c) || block(b)) || otherwise.as_ref().is_some_and(block)
            }
            Neg(a) | Complement(a) | Not(a) | Convert(_, a) | Repeat(a, ..) => expr(a),
            Part { of, .. } | Known { of, .. } | View { of, .. } | Promised { value: of, .. } | Tag(of) | Payload { of, .. } => expr(of),
            Tuple { parts, .. } | Variant { parts, .. } => parts.iter().any(expr),
            Held { value: a, then: b, .. } => expr(a) || expr(b),
            Binary(_, a, b) | ShrExact(a, b) | Compare(_, a, b) | And(a, b) | Or(a, b) | After(a, b) => expr(a) || expr(b),
            At { address: a, .. } | Offset { base: a, .. } => expr(a),
            Move { base, index, .. } => expr(base) || expr(index),
            Element { of, index, .. } => expr(of) || expr(index),
            Coalesce { of, fallback, .. } => expr(of) || expr(fallback),
            IsNone { of, .. } => expr(of),
            // (it sets the variable that it binds, too)
            Bind { value, to } => to.is_some_and(|to| Place::Local(to) == place) || expr(value),
            Range { of, start, end, .. } => expr(of) || start.iter().chain(end.iter()).any(|bound| expr(bound)),
            Cell { stores, .. } => stores.iter().any(|(_, value)| expr(value)),
            Error | AtFloat | Const(_) | None | Local(..) | Global(..) | Size(_) | Data(_) | Stored => false,
        }
    }

    /// The registers of a value that is one of several of a literal. A
    /// literal in memory that stores parts of its own is its stores and
    /// then its address: no value by itself among the values of several,
    /// as the TypeScript compiler has it.
    fn among_several(&mut self, part: &Expr) -> Vec<Instr> {
        match (&written(part).kind, self.values(part)) {
            (ExprKind::Cell { .. }, mut value) if value.len() == 1 => match value.pop() {
                Some(Instr::Seq(1, body)) => body,
                other => other.into_iter().collect(),
            },
            (_, value) => value,
        }
    }

    /// The values of a literal's parts, in the order of the fields.
    #[inline(never)]
    fn tuple_values(&mut self, parts: &[Expr], order: Option<&[u32]>) -> Vec<Instr> {
        let values: Vec<Vec<Instr>> = parts.iter().map(|part| self.among_several(part)).collect();
        match order {
            None => values.into_iter().flatten().collect(),
            Some(order) => {
                let types: Vec<Vec<ValType>> = parts.iter().map(|part| self.types_of(part.ty())).collect();
                self.in_field_order(values, order, &types)
            }
        }
    }

    /// The element's code, written out for each.
    #[inline(never)]
    fn repeat_values(&mut self, element: &Expr, n: u32) -> Vec<Instr> {
        let element = self.among_several(element);
        // (a function has passed its limit of registers: what is
        // written out here is no more than that)
        let mut out = Vec::new();
        for _ in 0..n {
            out.extend(element.iter().cloned());
        }
        out
    }

    /// The registers of a part of a value.
    #[inline(never)]
    fn part_values(&mut self, e: &Expr) -> Vec<Instr> {
        let count = self.program.types.count(e.ty()) as usize;
        // (the length of a slice that comes off the stack waits in a local
        // named after where it is asked)
        let len = matches!(&e.kind, ExprKind::Part { of: slice, index: 1 } if self.is_slice(slice.ty()));
        self.registers_from(e, 0, count, e.span.start, len)
    }

    /// `count` registers of a value, from the one numbered `first` on: down
    /// to the value the parts are of, and of a slice down to where it
    /// comes from. What nothing takes is not computed where the code says
    /// which it is, and not loaded. `at`: where they are asked.
    fn registers_from(&mut self, value: &Expr, mut first: usize, count: usize, at: u32, len: bool) -> Vec<Instr> {
        let mut of = value;
        while let ExprKind::Part { of: inner, index } = &of.kind {
            first += self.program.types.field_registers(inner.ty(), *index as usize).0 as usize;
            of = inner;
        }
        match &of.kind {
            ExprKind::Local(local, _) => {
                self.locals[local.0 as usize][first..first + count].iter().map(|&slot| Instr::LocalGet(slot)).collect()
            }
            ExprKind::Global(global, _) => {
                let start = self.known.globals[global.0 as usize] + first as u32;
                (start..start + count as u32).map(|n| self.global_get(n, at)).collect()
            }
            // A view has the address of the slice that it is of, and its
            // length, counted in the elements of the view
            ExprKind::View { of: slice, from, to } if count == 1 && !self.as_released => {
                let part = self.registers_from(slice, first, 1, at, len);
                if first == 0 || from == to {
                    return part;
                }
                part.into_iter().map(|len| Self::viewed(len, from.number() as u32, to.number() as u32)).collect()
            }
            ExprKind::At { address, offset, .. } if self.is_slice(of.ty()) && count == 1 => {
                vec![self.read(address, offset + 4 * first as u32, TyId::U32)]
            }
            _ => {
                let value = if len && self.is_slice(of.ty()) { self.elements_of(of).pair() } else { self.values(of) };
                let types = self.types_of(of.ty());
                self.len_at = len.then_some(at);
                let selected = self.select_values(value, &types, first, count);
                self.len_at = None;
                selected
            }
        }
    }

    /// What the first does, where it does anything, then the second.
    #[inline(never)]
    fn after_values(&mut self, first: &Expr, second: &Expr, ty: TyId) -> Vec<Instr> {
        let mut body = Vec::new();
        let value = self.values(first);
        self.dropped(value, self.program.types.count(first.ty()) as usize, &mut body);
        let second = self.values(second);
        if body.is_empty() {
            return second;
        }
        body.extend(second);
        vec![Instr::Block { label: String::new(), result: self.types_of(ty), body }]
    }

    // ------------------------------------------------------------- expressions

    /// A value that is kept or read as the number it is: normalized.
    fn kept(&mut self, e: &Expr) -> Instr {
        let (instr, clean) = self.expr(e);
        if clean {
            instr
        } else {
            self.normalize(instr, e.ty())
        }
    }

    fn normalize(&self, instr: Instr, ty: TyId) -> Instr {
        match narrow(self.program, ty) {
            Some((8, false)) => Instr::op2(Op::I32And, instr, Instr::I32Const(255)),
            Some((16, false)) => Instr::op2(Op::I32And, instr, Instr::I32Const(65535)),
            Some((8, true)) => Instr::op1(Op::I32Extend8S, instr),
            Some((16, true)) => Instr::op1(Op::I32Extend16S, instr),
            _ => instr,
        }
    }

    /// An expression's instruction, and whether its value is normalized.
    ///
    /// This is on the stack once for each level an expression nests, 2000
    /// deep at most, so it keeps nothing there: what an arm computes is
    /// computed in a function of its own that is not put in here
    /// (`#[inline(never)]`), and each of those holds its operands and
    /// little else while it asks for them (docs/design/rust-compiler.md,
    /// "The stack").
    fn expr(&mut self, e: &Expr) -> (Instr, bool) {
        let e = written(e);
        let ty = e.ty();
        let (code, clean) = match &e.kind {
            ExprKind::Error | ExprKind::AtFloat => unreachable!("a program with errors is not lowered"),
            ExprKind::Known { .. } => unreachable!("what a known number is written as is no known number"),
            ExprKind::Const(_) | ExprKind::Local(..) | ExprKind::Global(..) if self.limbs(ty).is_some() => (self.whole(e), true),
            ExprKind::Const(_) | ExprKind::Size(_) | ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Data(_) => (self.leaf(e), true),
            ExprKind::Promised { value, claim, at } => self.promised(value, claim, *at, ty),
            ExprKind::Tuple { .. }
            | ExprKind::Repeat(..)
            | ExprKind::Part { .. }
            | ExprKind::After(..)
            | ExprKind::Variant { .. }
            | ExprKind::Payload { .. } => (self.whole(e), true),
            // (an integer of several registers)
            ExprKind::Neg(_)
            | ExprKind::Complement(_)
            | ExprKind::Binary(..)
            | ExprKind::ShrExact(..)
            | ExprKind::Convert(..)
            | ExprKind::Builtin(..)
            | ExprKind::Stored
                if self.limbs(ty).is_some() =>
            {
                (self.whole(e), true)
            }
            ExprKind::Tag(of) => (self.tag(of), true),
            ExprKind::None => (self.whole(e), true),
            ExprKind::Coalesce { .. } => (self.coalesce(e), true),
            ExprKind::Element { .. } => (self.element(e), true),
            ExprKind::IsNone { of, there } => (self.is_none(of, *there), true),
            ExprKind::Bind { .. } => unreachable!("an `if let` is a branch of an `if`"),
            ExprKind::Held { local, value, then } => (self.held_in(*local, value, then), true),
            ExprKind::Neg(a) => self.negated(a, ty),
            ExprKind::Complement(a) => self.complement(a, ty),
            ExprKind::Not(a) => (self.not(a), true),
            ExprKind::Binary(op, a, b) => self.binary(*op, a, b, ty),
            ExprKind::ShrExact(a, b) => (self.shr_exact(a, b, ty), true),
            ExprKind::Compare(op, a, b) => (self.compare(*op, a, b), true),
            ExprKind::And(a, b) => (self.both_or_either(a, b, true), true),
            ExprKind::Or(a, b) => (self.both_or_either(a, b, false), true),
            ExprKind::Convert(how, a) => self.convert(*how, a, ty),
            ExprKind::Call(func, args) => (self.call_value(*func, args, ty, e.span), true),
            ExprKind::Builtin(builtin, args) => (self.builtin(*builtin, args, ty, e.span.start), true),
            ExprKind::If { branches, otherwise, .. } => (self.if_value(branches, otherwise.as_ref(), self.types_of(ty)), true),
            ExprKind::At { address, offset, .. } => (self.read(address, *offset, ty), true),
            ExprKind::Stored => (self.read_stored(ty), true),
            ExprKind::Move { base, index, size, back, picked, within } => {
                let base = self.base(base, *within == Some(hir::Within::Slice));
                (self.moved(base, index, *size, *back, *picked), true)
            }
            ExprKind::Range { tested, .. } => (self.range(e, *tested), true),
            ExprKind::View { .. } => (self.whole(e), true),
            ExprKind::Offset { base, offset } => (self.offset(base, *offset), true),
            ExprKind::Cell { data, stores } => (self.cell(*data, stores, e), true),
        };
        (self.of_expr(e, code), clean)
    }

    /// What nothing is computed for: a constant, a variable, an address
    /// that is known.
    #[inline(never)]
    fn leaf(&mut self, e: &Expr) -> Instr {
        match &e.kind {
            ExprKind::Const(c) => constant(self.program, c, e.ty()),
            ExprKind::Size(bytes) => Instr::I32Const(bytes.number() as i32),
            // (a variable of a type with no value, `()`, is in no local: a
            // read of it is nothing)
            ExprKind::Local(local, _) => {
                self.locals[local.0 as usize].first().map_or(Instr::Seq(0, Vec::new()), |&slot| Instr::LocalGet(slot))
            }
            ExprKind::Global(global, _) => self.global_get(self.known.globals[global.0 as usize], e.span.start),
            ExprKind::Data(data) => Instr::I32Const(self.known.data[data.0 as usize] as i32),
            _ => unreachable!("no leaf"),
        }
    }

    #[inline(never)]
    fn not(&mut self, a: &Expr) -> Instr {
        Instr::op1(Op::I32Eqz, self.kept(a))
    }

    /// (Of the typed tree of a test build alone) A value that goes through
    /// a function that fails where the cast is not true, and gives it back.
    #[inline(never)]
    fn cast(&mut self, value: &Expr, below: Option<Whole>, at: u32, ty: TyId) -> (Instr, bool) {
        let vt = self.val_type(ty);
        // (the type the cast is written to: what its value is given to
        // may be a type without the range, as an element of a literal is)
        let written = value.ty();
        if let (Some(n), Some(bound)) = (self.limbs(ty), below) {
            let mut args = self.values(value);
            args.extend(Self::constant_limbs(&bound.into(), n));
            args.push(Instr::I32Const(self.site(at, Fault::Cast { ty: self.program.types.show(written), below })));
            return (Instr::Call(self.helper(Helper::CastBelowWide(n as u8)), args), true);
        }
        let (value, normalized) = self.expr(value);
        // (what is compared with a bound is the value the cast gives)
        let (value, normalized) = match below {
            Some(_) if !normalized => (self.normalize(value, ty), true),
            _ => (value, normalized),
        };
        let site = self.site(at, Fault::Cast { ty: self.program.types.show(written), below });
        let args = match (below, vt) {
            (None, _) => vec![value, Instr::I32Const(site)],
            (Some(bound), Some(ValType::I64)) => vec![value, Instr::I64Const(bound.narrow() as i64), Instr::I32Const(site)],
            (Some(bound), _) => vec![value, Instr::I32Const(bound.narrow() as u32 as i32), Instr::I32Const(site)],
        };
        let helper = match (below, vt) {
            (None, _) => Helper::CastNot0,
            (Some(_), Some(ValType::I64)) => Helper::CastBelow(ValType::I64),
            (Some(_), _) => Helper::CastBelow(ValType::I32),
        };
        (Instr::Call(self.helper(helper), args), normalized)
    }

    /// The values of an expression as one instruction.
    #[inline(never)]
    fn whole(&mut self, e: &Expr) -> Instr {
        let mut values = self.values(e);
        if values.len() == 1 {
            values.pop().unwrap()
        } else {
            Instr::Seq(self.program.types.count(e.ty()) as u32, values)
        }
    }

    #[inline(never)]
    fn negated(&mut self, a: &Expr, ty: TyId) -> (Instr, bool) {
        match self.val_type(ty) {
            Some(ValType::F32) => (Instr::op1(Op::F32Neg, self.kept(a)), true),
            Some(ValType::F64) => (Instr::op1(Op::F64Neg, self.kept(a)), true),
            Some(ValType::I64) => (Instr::op2(Op::I64Sub, Instr::I64Const(0), self.expr(a).0), true),
            _ => (Instr::op2(Op::I32Sub, Instr::I32Const(0), self.expr(a).0), narrow(self.program, ty).is_none()),
        }
    }

    #[inline(never)]
    fn complement(&mut self, a: &Expr, ty: TyId) -> (Instr, bool) {
        let (a, clean) = self.expr(a);
        if self.val_type(ty) == Some(ValType::I64) {
            return (Instr::op2(Op::I64Xor, a, Instr::I64Const(-1)), true);
        }
        // (of a signed value in range it is in range)
        let signed = matches!(self.program.types.int(ty), Some((_, true)));
        (Instr::op2(Op::I32Xor, a, Instr::I32Const(-1)), narrow(self.program, ty).is_none() || (clean && signed))
    }

    /// `a >> b` where the count may be the width or more: the count is cut
    /// to one below the width, and what was cut is one more place, so the
    /// bits past the width are the sign's, or zeros.
    #[inline(never)]
    fn shr_exact(&mut self, a: &Expr, b: &Expr, ty: TyId) -> Instr {
        let wide = self.val_type(ty) == Some(ValType::I64);
        let signed = matches!(self.program.types.int(ty), Some((_, true)));
        let width = if wide { 64 } else { 32 };
        let op = match (signed, wide) {
            (true, false) => Op::I32ShrS,
            (false, false) => Op::I32ShrU,
            (true, true) => Op::I64ShrS,
            (false, true) => Op::I64ShrU,
        };
        let (value, count) = (self.kept(a), self.expr(b).0);
        let held = self.scratch_local(ValType::I32);
        let past = || Instr::op2(Op::I32GeU, Instr::LocalGet(held), Instr::I32Const(width));
        let amount = |n: Instr| if wide { Instr::op1(Op::I64ExtendI32S, n) } else { n };
        let first = Instr::select(Instr::I32Const(width - 1), Instr::LocalTee(held, Box::new(count)), past());
        Instr::op2(op, Instr::op2(op, value, amount(first)), amount(past()))
    }

    #[inline(never)]
    fn compare(&mut self, op: BinOp, a: &Expr, b: &Expr) -> Instr {
        let operand = a.ty();
        if self.is_slice(operand) {
            return self.compare_slices(op, a, b);
        }
        if let Some(n) = self.limbs(operand) {
            return self.wide_compare(op, a, b, n);
        }
        let op = compare_op(op, self.val_type(operand).unwrap_or(ValType::I32), matches!(self.program.types.int(operand), Some((_, true))));
        let a = self.kept(a);
        Instr::op2(op, a, self.kept(b))
    }

    /// `a && b` (`and`) or `a || b`: the second runs only where the first
    /// does not decide.
    #[inline(never)]
    fn both_or_either(&mut self, a: &Expr, b: &Expr, and: bool) -> Instr {
        let cond = Box::new(self.kept(a));
        let b = vec![self.kept(b)];
        let (then, otherwise) = if and { (b, vec![Instr::I32Const(0)]) } else { (vec![Instr::I32Const(1)], b) };
        Instr::If { label: None, result: vec![ValType::I32], cond, then, otherwise }
    }

    /// A call in the middle of an expression. With writes back it is a
    /// block, whose value is the call's own result.
    #[inline(never)]
    fn call_value(&mut self, func: hir::FuncId, args: &[Expr], ty: TyId, span: Span) -> Instr {
        let (call, written) = self.call(func, args, span);
        if written.is_empty() {
            return call;
        }
        let mut body = vec![call];
        body.extend(written.iter().rev().map(|&local| Instr::LocalTake(local)));
        Instr::Block { label: String::new(), result: self.types_of(ty), body }
    }

    #[inline(never)]
    fn builtin(&mut self, builtin: Builtin, args: &[Expr], ty: TyId, at: u32) -> Instr {
        let operand = args[0].ty();
        let wide = self.val_type(operand) == Some(ValType::I64);
        let float32 = self.val_type(operand) == Some(ValType::F32);
        let float = matches!(self.val_type(operand), Some(ValType::F32 | ValType::F64));
        let pick = |f32_op: Op, f64_op: Op| if float32 { f32_op } else { f64_op };
        let op = match builtin {
            Builtin::Sqrt => pick(Op::F32Sqrt, Op::F64Sqrt),
            Builtin::Ceil => pick(Op::F32Ceil, Op::F64Ceil),
            Builtin::Floor => pick(Op::F32Floor, Op::F64Floor),
            Builtin::Trunc => pick(Op::F32Trunc, Op::F64Trunc),
            Builtin::Nearest => pick(Op::F32Nearest, Op::F64Nearest),
            Builtin::Copysign => pick(Op::F32Copysign, Op::F64Copysign),
            Builtin::Clz => {
                if wide {
                    Op::I64Clz
                } else {
                    Op::I32Clz
                }
            }
            Builtin::Ctz => {
                if wide {
                    Op::I64Ctz
                } else {
                    Op::I32Ctz
                }
            }
            Builtin::Popcnt => {
                if wide {
                    Op::I64Popcnt
                } else {
                    Op::I32Popcnt
                }
            }
            Builtin::Min | Builtin::Max if float => pick(
                if builtin == Builtin::Min { Op::F32Min } else { Op::F32Max },
                if builtin == Builtin::Min { Op::F64Min } else { Op::F64Max },
            ),
            Builtin::Abs if float => pick(Op::F32Abs, Op::F64Abs),
            Builtin::Min | Builtin::Max => return self.min_max(builtin == Builtin::Min, &args[0], &args[1], ty, at),
            Builtin::Abs => return self.abs(&args[0], ty, at),
            Builtin::Cstr | Builtin::CstrLen => return self.scan(builtin == Builtin::Cstr, &args[0]),
            Builtin::View => unreachable!("a view is no call in the typed tree"),
            Builtin::MulHi => {
                let args = args.iter().map(|a| self.kept(a)).collect();
                return Instr::Call(self.helper(Helper::MulHi), args);
            }
        };
        let args: Vec<Instr> = args.iter().map(|a| self.kept(a)).collect();
        let counted = Instr::Op(op, args);
        let counts = matches!(builtin, Builtin::Clz | Builtin::Ctz | Builtin::Popcnt);
        if counts && wide {
            Instr::op1(Op::I32WrapI64, counted)
        } else {
            counted
        }
    }

    /// A value read from memory, as one instruction.
    #[inline(never)]
    fn read(&mut self, address: &Expr, offset: u32, ty: TyId) -> Instr {
        let address = self.address(address);
        let mut values = self.load(ty, address, offset);
        if values.len() == 1 {
            values.pop().unwrap()
        } else {
            Instr::Seq(self.program.types.count(ty) as u32, values)
        }
    }

    /// What a compound assignment reads of its place.
    #[inline(never)]
    fn read_stored(&mut self, ty: TyId) -> Instr {
        let Some((address, offset)) = self.stored.clone() else { unreachable!("a place is read where it is stored to") };
        let mut values = self.load(ty, address, offset);
        values.pop().unwrap_or(Instr::Seq(0, Vec::new()))
    }

    /// `&p.x`: the address is added as it is written, and wraps, where a
    /// load takes the offset as its own.
    #[inline(never)]
    fn offset(&mut self, base: &Expr, offset: u32) -> Instr {
        let base = self.address(base);
        if offset == 0 {
            base
        } else {
            Instr::op2(Op::I32Add, base, Instr::I32Const(offset as i32))
        }
    }

    /// An operand of a builtin that computes in `ty`: what it reads, and
    /// its value as the builtin takes it, widened where it is narrower.
    /// It is written once. What it reads is what tells whether it may be
    /// written twice: a plain read is cheaper widened twice than kept, so
    /// of a plain read that is widened it is the read.
    fn operand(&mut self, e: &Expr, ty: TyId) -> (Instr, Instr) {
        let e = written(e);
        let wat = self.kept(e);
        // (a cast that is written is an operation, kept as any is: it is
        // longer than what it converts)
        let widened = matches!(&e.kind, ExprKind::Convert(Conversion::Widen, inner)
            if inner.span == e.span && self.val_type(inner.ty()) != self.val_type(ty));
        let raw = match wat.bare() {
            Instr::Op(Op::I64ExtendI32S | Op::I64ExtendI32U, read) if widened && read[0].is_plain_read() => read[0].clone(),
            _ => wat.clone(),
        };
        (raw, wat)
    }

    /// The name of the local that the `nth` operand of a builtin is kept in.
    /// The first call of a builtin in a function names its locals after the
    /// builtin alone, the second adds `_2` (ts-isms 2: no place in the
    /// source is part of a name).
    fn kept_name(&self, builtin: &'static str, nth: u32, call: u32) -> String {
        if call == 1 {
            format!("__{builtin}_{nth}")
        } else {
            format!("__{builtin}_{nth}_{call}")
        }
    }

    /// Counts a call of a builtin that may keep operands in locals.
    fn kept_call(&mut self, builtin: &'static str) -> u32 {
        if let Some(before) = self.kept_before() {
            return before;
        }
        let call = match self.kept_calls.iter_mut().find(|(name, _)| *name == builtin) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                self.kept_calls.push((builtin, 1));
                1
            }
        };
        self.keeps(call)
    }

    /// An operand's code for its first use and for its second. A plain read
    /// is repeated, unless `between`, which runs between the two uses, can
    /// change what it reads; anything else is computed once, into a local.
    fn use_twice(&mut self, raw: &Instr, wat: Instr, between: Option<&Instr>, local: u32) -> (Instr, Instr) {
        if raw.is_plain_read() && !between.is_some_and(|b| changes(b, raw)) {
            return (wat.clone(), wat);
        }
        (Instr::LocalTee(local, Box::new(wat)), Instr::LocalGet(local))
    }

    /// `min` or `max` of two integers of type `ty` (reference 11.2): a
    /// `select` on their comparison, or less where one is 0 or 1.
    #[inline(never)]
    fn min_max(&mut self, min: bool, a: &Expr, b: &Expr, ty: TyId, at: u32) -> Instr {
        let name = if min { "min" } else { "max" };
        let vt = self.val_type(ty).unwrap_or(ValType::I32);
        let wide = vt == ValType::I64;
        let signed = matches!(self.program.types.int(ty), Some((_, true)));
        let call = self.kept_call(name);
        // The locals its operands may be kept in stand before those of the
        // calls in its operands, as the call does
        let (name0, name1) = (self.kept_name(name, 0, call), self.kept_name(name, 1, call));
        let kept = [self.kept_local(name0, vt, at), self.kept_local(name1, vt, at)];
        let ((a_raw, a_wat), (b_raw, b_wat)) = (self.operand(a, ty), self.operand(b, ty));
        let constant = |n: i64| if wide { Instr::I64Const(n) } else { Instr::I32Const(n as i32) };
        let is_const = |i: &Instr, n: i64| matches!(i, Instr::I64Const(v) if *v == n) || matches!(i, Instr::I32Const(v) if *v as i64 == n);
        // An unsigned x is below 1 only where it is 0, and a signed x below
        // 0 where its sign bit is set: an instruction says it in fewer bytes
        if !(signed && !min) {
            let bound = if signed { 0 } else { 1 };
            let other = if is_const(&b_wat, bound) {
                Some((0, a_raw.clone(), a_wat.clone()))
            } else if is_const(&a_wat, bound) {
                Some((1, b_raw.clone(), b_wat.clone()))
            } else {
                None
            };
            if let Some((nth, raw, wat)) = other {
                if !signed && min {
                    return if wide {
                        Instr::op1(Op::I64ExtendI32U, Instr::op1(Op::I32Eqz, Instr::op1(Op::I64Eqz, wat)))
                    } else {
                        Instr::op1(Op::I32Eqz, Instr::op1(Op::I32Eqz, wat))
                    };
                }
                let (x, again) = self.use_twice(&raw, wat, None, kept[nth]);
                if signed {
                    let (and, shr) = if wide { (Op::I64And, Op::I64ShrS) } else { (Op::I32And, Op::I32ShrS) };
                    return Instr::op2(and, x, Instr::op2(shr, again, constant(if wide { 63 } else { 31 })));
                }
                return if wide {
                    Instr::select(constant(1), x, Instr::op1(Op::I64Eqz, again))
                } else {
                    Instr::select(x, constant(1), again)
                };
            }
        }
        // select takes both values and the comparison takes them again:
        // b runs between the two uses of a, nothing between the two of b
        let (a1, a2) = self.use_twice(&a_raw, a_wat, Some(&b_wat), kept[0]);
        let (b1, b2) = self.use_twice(&b_raw, b_wat, None, kept[1]);
        let op = match (min, signed, wide) {
            (true, true, false) => Op::I32LtS,
            (true, false, false) => Op::I32LtU,
            (false, true, false) => Op::I32GtS,
            (false, false, false) => Op::I32GtU,
            (true, true, true) => Op::I64LtS,
            (true, false, true) => Op::I64LtU,
            (false, true, true) => Op::I64GtS,
            (false, false, true) => Op::I64GtU,
        };
        Instr::select(a1, b1, Instr::op2(op, a2, b2))
    }

    /// `abs` of an integer: itself where it is unsigned, and where it is
    /// signed x or its negation, which wraps for the most negative value as
    /// a negation does.
    #[inline(never)]
    fn abs(&mut self, a: &Expr, ty: TyId, at: u32) -> Instr {
        if !matches!(self.program.types.int(ty), Some((_, true))) {
            return self.kept(a);
        }
        let vt = self.val_type(ty).unwrap_or(ValType::I32);
        let wide = vt == ValType::I64;
        let call = self.kept_call("abs");
        let local_name = self.kept_name("abs", 0, call);
        let kept = self.kept_local(local_name, vt, at);
        let value = self.kept(a);
        let (x, again) = self.use_twice(&value.clone(), value, None, kept);
        let zero = || if wide { Instr::I64Const(0) } else { Instr::I32Const(0) };
        let negated = Instr::op2(if wide { Op::I64Sub } else { Op::I32Sub }, zero(), again.clone());
        let negated = self.normalize(negated, ty);
        Instr::select(x, negated, Instr::op2(if wide { Op::I64GeS } else { Op::I32GeS }, again, zero()))
    }

    #[inline(never)]
    fn if_value(&mut self, branches: &[(Expr, hir::Block)], otherwise: Option<&hir::Block>, result: Vec<ValType>) -> Instr {
        let gives = !result.is_empty();
        let count = result.len();
        let mut arms: Vec<Option<optionals::Arm>> = branches.iter().map(|_| None).collect();
        let mut rest = Vec::new();
        for at in chain_order(branches.len()) {
            match at {
                Some(i) => arms[i] = Some(self.arm(&branches[i].0, &mut |lower| lower.value_block(&branches[i].1, gives))),
                None => rest = otherwise.map_or(Vec::new(), |block| self.value_block(block, gives)),
            }
        }
        let mut chain = self.chain(arms.into_iter().flatten().collect(), rest, result);
        // (a first branch that is always taken is its statements and its
        // value, with no `if`)
        if chain.len() != 1 {
            return if self.split(&chain, count) { Instr::Seq(count as u32, chain) } else { Instr::Beside(chain) };
        }
        let value = chain.pop().unwrap();
        // (what its first test holds is written before it)
        match branches.first() {
            Some((cond, _)) if matches!(written(cond).kind, ExprKind::Held { .. } | ExprKind::Bind { .. }) => held_first(value),
            _ => value,
        }
    }

    fn value_block(&mut self, block: &hir::Block, gives: bool) -> Vec<Instr> {
        let mut out = Vec::new();
        self.deferred.push(Vec::new());
        for stmt in &block.stmts {
            self.stmt(stmt, &mut out);
        }
        // The deferred calls run after the value, which they leave where it is
        match &block.value {
            Some(value) if gives => {
                let (at, from) = (value.span.start, out.len());
                let value = self.values(value);
                out.extend(value);
                self.all_of_statement(at, from, &mut out);
                self.run_deferred(1, &mut out);
            }
            Some(value) => {
                self.at = self.places.then_some(value.span.start);
                self.stmt(&Stmt::Expr((**value).clone()), &mut out);
                self.run_deferred(1, &mut out);
            }
            // Control does not reach the end of a branch that gives no
            // value where one is due: this never runs, and is for the
            // validator (the branch of a chain that no variant takes is
            // its trap alone)
            None if gives => {
                if !matches!(block.stmts.last(), Some(Stmt::NoVariant)) {
                    out.push(Instr::Unreachable);
                }
            }
            None => {
                if !hir::exits(&block.stmts) {
                    self.run_deferred(1, &mut out);
                }
            }
        }
        self.deferred.pop();
        out
    }

    #[inline(never)]
    fn binary(&mut self, op: BinOp, a: &Expr, b: &Expr, ty: TyId) -> (Instr, bool) {
        let vt = self.val_type(ty).unwrap_or(ValType::I32);
        let signed = matches!(self.program.types.int(ty), Some((_, true)));
        let is_narrow = narrow(self.program, ty).is_some();
        let float = matches!(vt, ValType::F32 | ValType::F64);
        let wide = vt == ValType::I64;
        let pick = |i32_op: Op, i64_op: Op| if wide { i64_op } else { i32_op };
        if float {
            let op = match (op, vt) {
                (BinOp::Add, ValType::F32) => Op::F32Add,
                (BinOp::Sub, ValType::F32) => Op::F32Sub,
                (BinOp::Mul, ValType::F32) => Op::F32Mul,
                (BinOp::Div, ValType::F32) => Op::F32Div,
                (BinOp::Add, _) => Op::F64Add,
                (BinOp::Sub, _) => Op::F64Sub,
                (BinOp::Mul, _) => Op::F64Mul,
                (BinOp::Div, _) => Op::F64Div,
                _ => unreachable!("no such operator on floats"),
            };
            return (Instr::op2(op, self.kept(a), self.kept(b)), true);
        }
        match op {
            // The low bits of these depend only on their operands' low bits
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let op = match op {
                    BinOp::Add => pick(Op::I32Add, Op::I64Add),
                    BinOp::Sub => pick(Op::I32Sub, Op::I64Sub),
                    _ => pick(Op::I32Mul, Op::I64Mul),
                };
                (Instr::op2(op, self.expr(a).0, self.expr(b).0), !is_narrow)
            }
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                let op = match op {
                    BinOp::BitAnd => pick(Op::I32And, Op::I64And),
                    BinOp::BitOr => pick(Op::I32Or, Op::I64Or),
                    _ => pick(Op::I32Xor, Op::I64Xor),
                };
                let bits = matches!(op, Op::I32And | Op::I64And);
                let ((a, clean_a), (b, clean_b)) = (self.expr(a), self.expr(b));
                // Of normalized values they are in range already, and so
                // is what one unsigned value in range is cut to
                let clean = if bits && !signed { clean_a || clean_b } else { clean_a && clean_b };
                (Instr::op2(op, a, b), !is_narrow || clean)
            }
            BinOp::Div => {
                let op = if signed { pick(Op::I32DivS, Op::I64DivS) } else { pick(Op::I32DivU, Op::I64DivU) };
                let quotient = Instr::op2(op, self.kept(a), self.kept(b));
                // (the least value of a narrow signed type, divided by -1,
                // is one past its range: it is brought back at once)
                if is_narrow && signed {
                    (self.normalize(quotient, ty), true)
                } else {
                    (quotient, true)
                }
            }
            BinOp::Rem => {
                let op = if signed { pick(Op::I32RemS, Op::I64RemS) } else { pick(Op::I32RemU, Op::I64RemU) };
                (Instr::op2(op, self.kept(a), self.kept(b)), true)
            }
            BinOp::Shl => (Instr::op2(pick(Op::I32Shl, Op::I64Shl), self.expr(a).0, self.count(b, wide)), !is_narrow),
            BinOp::Shr => {
                let op = if signed { pick(Op::I32ShrS, Op::I64ShrS) } else { pick(Op::I32ShrU, Op::I64ShrU) };
                (Instr::op2(op, self.kept(a), self.count(b, wide)), true)
            }
            BinOp::Rotl | BinOp::Rotr => {
                let turn = if op == BinOp::Rotl { pick(Op::I32Rotl, Op::I64Rotl) } else { pick(Op::I32Rotr, Op::I64Rotr) };
                let mut value = self.kept(a);
                if let Some((bits @ (8 | 16), _)) = self.program.types.int(ty) {
                    // The instruction turns the whole register: the value is
                    // repeated all through it, and each copy turns in place
                    let (ones, copies) = if bits == 8 { (0xff, 0x0101_0101) } else { (0xffff, 0x0001_0001) };
                    if signed {
                        value = Instr::op2(Op::I32And, value, Instr::I32Const(ones));
                    }
                    value = Instr::op2(Op::I32Mul, value, Instr::I32Const(copies));
                }
                (Instr::op2(turn, value, self.count(b, wide)), !is_narrow)
            }
            _ => unreachable!("not an arithmetic operator"),
        }
    }

    /// A shift's count, in the register of the value shifted. The
    /// instruction reads only its low 5 or 6 bits, so it is taken as it is.
    fn count(&mut self, count: &Expr, wide: bool) -> Instr {
        let count = written(count);
        if let Some(Const::Int(n)) = count.constant() {
            return if wide { Instr::I64Const(low_bits(n) as i64) } else { Instr::I32Const(low_bits(n) as u32 as i32) };
        }
        if self.limbs(count.ty()).is_some() {
            return self.convert(Conversion::Convert, count, if wide { TyId::U64 } else { TyId::U32 }).0;
        }
        let count_wide = self.val_type(count.ty()) == Some(ValType::I64);
        let signed = matches!(self.program.types.int(count.ty()), Some((_, true)));
        if let (true, Some(counted)) = (wide, self.wide_count(count)) {
            return counted;
        }
        let (instr, _) = self.expr(count);
        match (count_wide, wide) {
            (false, true) => extended(instr, signed),
            // (a count written as its constant is the constant in the
            // register of the value shifted, as a count that is one is)
            (true, false) => match instr {
                Instr::I64Const(n) => Instr::I32Const(n as i32),
                instr => Instr::op1(Op::I32WrapI64, instr),
            },
            _ => instr,
        }
    }

    /// The bit count of a 64-bit value, left in its 64-bit register.
    fn wide_count(&mut self, e: &Expr) -> Option<Instr> {
        let mut e = written(e);
        // (`abs` of an unsigned number is that number)
        while let ExprKind::Builtin(Builtin::Abs, args) = &e.kind {
            if !matches!(self.program.types.int(args[0].ty()), Some((_, false))) {
                return None;
            }
            e = written(&args[0]);
        }
        let ExprKind::Builtin(builtin @ (Builtin::Clz | Builtin::Ctz | Builtin::Popcnt), args) = &e.kind else { return None };
        if self.val_type(args[0].ty()) != Some(ValType::I64) {
            return None;
        }
        let op = match builtin {
            Builtin::Clz => Op::I64Clz,
            Builtin::Ctz => Op::I64Ctz,
            _ => Op::I64Popcnt,
        };
        Some(Instr::op1(op, self.kept(&args[0])))
    }

    /// A value converted to another type.
    ///
    /// (This is on the stack once for each conversion a value nests in: it
    /// holds the value's code, and the choice of the instruction is
    /// `converted`.)
    #[inline(never)]
    fn convert(&mut self, how: Conversion, a: &Expr, to: TyId) -> (Instr, bool) {
        let a = written(a);
        if let Some(wide) = self.convert_to_wide(how, a, to) {
            return wide;
        }
        // (an integer wider than 64 bits)
        if let Some(has) = self.limbs(a.ty()) {
            let low = self.low_limbs(a, has, 1);
            let mut low = self.resized(low, 1, false, to);
            let low = if low.len() == 1 { low.remove(0) } else { Instr::Beside(low) };
            return (low, narrow(self.program, to).is_none() || holds_range(self.program, to, a.ty()));
        }
        let (value, clean) = self.expr(a);
        self.converted(how, (value, clean), a.ty(), to)
    }

    /// What converts a value that lies on the stack to a type it is given
    /// to (`Types::converts`), as `convert` does where it is written.
    #[inline(never)]
    fn converted_there(&mut self, from: TyId, to: TyId) -> Vec<Instr> {
        let types = &self.program.types;
        // (a pointer to an array, for a slice: its length beside it)
        if let (Some(len), TyKind::Slice { .. }) = (types.pointed_len(from), types.held(to)) {
            return vec![Instr::I32Const(len.number() as i32)];
        }
        if let Some(has) = self.limbs(from) {
            return self.resized(Vec::new(), has, false, to);
        }
        // (an operator with no operand takes what lies there)
        let one = |to: TyId| match self.converted(Conversion::Widen, (Instr::Beside(Vec::new()), true), from, to).0 {
            Instr::Op(op, _) => vec![Instr::Op(op, Vec::new())],
            _ => Vec::new(),
        };
        if self.limbs(to).is_none() {
            return one(to);
        }
        let signed = matches!(types.int(from), Some((_, true)));
        let mut out = one(if signed { TyId::I64 } else { TyId::U64 });
        out.extend(self.resized(Vec::new(), 1, signed, to));
        out
    }

    /// A narrow value converted straight from and to a 64-bit register,
    /// where one instruction does both.
    #[inline(never)]
    fn convert_to_wide(&mut self, how: Conversion, a: &Expr, to: TyId) -> Option<(Instr, bool)> {
        let types = &self.program.types;
        let from = a.ty();
        // A narrow value converted straight from and to a 64-bit register
        // uses the 64-bit instruction (reference 11.1, 11.2)
        if self.val_type(to) == Some(ValType::I64) && self.val_type(from) == Some(ValType::I32) {
            if let Some(counted) = self.wide_count(a) {
                return Some((counted, true));
            }
            // A narrow integer in memory is loaded into the 64 bits
            if let (ExprKind::At { address, offset, .. }, Some((bits, signed)), true) =
                (&a.kind, types.int(from), types.int(to).is_some() && matches!(how, Conversion::Widen | Conversion::Convert))
            {
                use crate::wasm::MemOp::*;
                let op = match (bits, signed) {
                    (8, true) => I64Load8S,
                    (8, false) => I64Load8U,
                    (16, true) => I64Load16S,
                    (16, false) => I64Load16U,
                    (_, true) => I64Load32S,
                    (_, false) => I64Load32U,
                };
                let address = self.address(address);
                // (the load is the value's own, and not the cast's)
                return Some((self.of_expr(a, Instr::load(op, *offset, address)), true));
            }
            if let ExprKind::Convert(Conversion::Convert, inner) = &a.kind {
                let inner = written(inner);
                if self.val_type(inner.ty()) == Some(ValType::I64) {
                    let narrowed = match types.int(from) {
                        Some((8, true)) => Some(Instr::op1(Op::I64Extend8S, self.kept(inner))),
                        Some((16, true)) => Some(Instr::op1(Op::I64Extend16S, self.kept(inner))),
                        Some((32, true)) => Some(Instr::op1(Op::I64Extend32S, self.kept(inner))),
                        Some((8, false)) => Some(Instr::op2(Op::I64And, self.kept(inner), Instr::I64Const(255))),
                        Some((16, false)) => Some(Instr::op2(Op::I64And, self.kept(inner), Instr::I64Const(65535))),
                        _ => None,
                    };
                    if let Some(narrowed) = narrowed {
                        return Some((narrowed, true));
                    }
                }
            }
        }
        None
    }

    /// The conversion of a value from its code, and whether that code is
    /// normalized (`convert`).
    #[inline(never)]
    fn converted(&self, how: Conversion, (value, clean): (Instr, bool), from: TyId, to: TyId) -> (Instr, bool) {
        let types = &self.program.types;
        let (from_vt, to_vt) = (self.val_type(from).unwrap_or(ValType::I32), self.val_type(to).unwrap_or(ValType::I32));
        let from_signed = matches!(types.int(from), Some((_, true)));
        let to_signed = matches!(types.int(to), Some((_, true)));
        let to_narrow = narrow(self.program, to);
        let held = holds_range(self.program, to, from);
        // (a bool is 0 or 1: an unsigned integer of one bit)
        let from_bits = types.int(from).map_or(if from == TyId::BOOL { 1 } else { 32 }, |(bits, _)| bits);
        let to_bits = types.int(to).map_or(32, |(bits, _)| bits);
        use ValType::*;
        // The low bits of a value are taken of it as it is; any other
        // conversion reads the number it is
        let low_bits = how == Conversion::Convert
            && (from_vt, to_vt) == (I32, I32)
            && (to_bits < from_bits || (to_bits == from_bits && to_narrow.is_some()));
        let value = if clean || low_bits { value } else { self.normalize(value, from) };
        match how {
            Conversion::Bits => {
                let op = match (from_vt, to_vt) {
                    (F32, _) => Op::I32ReinterpretF32,
                    (F64, _) => Op::I64ReinterpretF64,
                    (I32, _) => Op::F32ReinterpretI32,
                    (I64, _) => Op::F64ReinterpretI64,
                };
                (Instr::op1(op, value), true)
            }
            Conversion::Within => {
                let op = match (from_vt, to_vt, to_signed) {
                    (F32, I32, true) => Op::I32TruncSatF32S,
                    (F32, I32, false) => Op::I32TruncSatF32U,
                    (F64, I32, true) => Op::I32TruncSatF64S,
                    (F64, I32, false) => Op::I32TruncSatF64U,
                    (F32, _, true) => Op::I64TruncSatF32S,
                    (F32, _, false) => Op::I64TruncSatF32U,
                    (_, _, true) => Op::I64TruncSatF64S,
                    (_, _, false) => Op::I64TruncSatF64U,
                };
                (Instr::op1(op, value), true)
            }
            Conversion::Widen | Conversion::Convert => match (from_vt, to_vt) {
                (I32, I32) => {
                    if how == Conversion::Widen {
                        // Every value of the one type is a value of the other
                        (value, true)
                    } else if to_bits < from_bits || (to_bits == from_bits && to_narrow.is_some()) {
                        // The low bits, of a value taken as it is: in
                        // range where it was and the type holds its range
                        (value, to_narrow.is_none() || (clean && held))
                    } else {
                        // A wider type reads the number: it is in range
                        // where every value of the one type is a value of
                        // the other (a bool is one bit, which every
                        // integer type holds)
                        let fits = match (from_signed, to_signed) {
                            (false, true) => to_bits > from_bits,
                            (from_signed, to_signed) => from_signed == to_signed,
                        };
                        let clean = to_narrow.is_none() || how == Conversion::Widen || held || fits;
                        (value, clean)
                    }
                }
                // (an address written as a number is that number, wider)
                (I32, I64) => (extended(value, from_signed), true),
                (I64, I32) => (Instr::op1(Op::I32WrapI64, value), how == Conversion::Widen || to_narrow.is_none() || held),
                (I64, I64) | (F32, F32) | (F64, F64) => (value, true),
                (F32, F64) => (Instr::op1(Op::F64PromoteF32, value), true),
                (F64, F32) => (Instr::op1(Op::F32DemoteF64, value), true),
                // A bool that is written as its constant is the constant
                // of the float, also where the checker has no constant for
                // it: an element picked from an array of them
                (I32, F32 | F64) if from == TyId::BOOL => match (value, to_vt) {
                    (Instr::I32Const(known @ (0 | 1)), F32) => (Instr::F32Const(known as f32), true),
                    (Instr::I32Const(known @ (0 | 1)), _) => (Instr::F64Const(known as f64), true),
                    (value, F32) => (Instr::op1(Op::F32ConvertI32U, value), true),
                    (value, _) => (Instr::op1(Op::F64ConvertI32U, value), true),
                },
                (I32, F32) => (Instr::op1(if from_signed { Op::F32ConvertI32S } else { Op::F32ConvertI32U }, value), true),
                (I32, F64) => (Instr::op1(if from_signed { Op::F64ConvertI32S } else { Op::F64ConvertI32U }, value), true),
                (I64, F32) => (Instr::op1(if from_signed { Op::F32ConvertI64S } else { Op::F32ConvertI64U }, value), true),
                (I64, F64) => (Instr::op1(if from_signed { Op::F64ConvertI64S } else { Op::F64ConvertI64U }, value), true),
                (F32, I32) => (Instr::op1(if to_signed { Op::I32TruncF32S } else { Op::I32TruncF32U }, value), to_narrow.is_none()),
                (F64, I32) => (Instr::op1(if to_signed { Op::I32TruncF64S } else { Op::I32TruncF64U }, value), to_narrow.is_none()),
                (F32, I64) => (Instr::op1(if to_signed { Op::I64TruncF32S } else { Op::I64TruncF32U }, value), true),
                (F64, I64) => (Instr::op1(if to_signed { Op::I64TruncF64S } else { Op::I64TruncF64U }, value), true),
            },
        }
    }
}

/// A 32-bit value in a 64-bit register. Of a constant it is the constant.
fn extended(value: Instr, signed: bool) -> Instr {
    use crate::wasm::MemOp::*;
    let (marks, value) = value.open();
    let load = match value {
        Instr::I32Const(n) => Instr::I64Const(if signed { n as i64 } else { n as u32 as i64 }),
        // A load is widened as it loads: an unsigned narrow one, which is
        // not negative, either way; a signed one where its sign is
        // extended; and a 32-bit one with the sign asked
        Instr::Mem(I32Load8U, offset, address) => Instr::Mem(I64Load8U, offset, address),
        Instr::Mem(I32Load16U, offset, address) => Instr::Mem(I64Load16U, offset, address),
        Instr::Mem(I32Load8S, offset, address) if signed => Instr::Mem(I64Load8S, offset, address),
        Instr::Mem(I32Load16S, offset, address) if signed => Instr::Mem(I64Load16S, offset, address),
        Instr::Mem(I32Load, offset, address) => Instr::Mem(if signed { I64Load32S } else { I64Load32U }, offset, address),
        value => return Instr::op1(if signed { Op::I64ExtendI32S } else { Op::I64ExtendI32U }, value.at(&marks)),
    };
    load.at(&marks)
}

/// The order the parts of an `if` with `elif`s are written in, which the
/// locals made for them stand in: the first test and its branch, the
/// `else` (`None`), then each `elif` from the last to the first, as each
/// is an `if` in the `else` of the one before.
fn chain_order(branches: usize) -> Vec<Option<usize>> {
    let mut order = vec![Some(0), None];
    order.extend((1..branches).rev().map(Some));
    order
}

/// What a value does where nothing takes it. A value that does nothing
/// and cannot trap is left out, and so is an operator that cannot trap, for
/// what its operands do, in their order.
fn effects_of(value: Instr, out: &mut Vec<Instr>) {
    let mut needed = false;
    value.walk(&mut |i| {
        needed |= match i {
            Instr::Op(op, _) => traps(*op),
            Instr::LocalGet(_)
            | Instr::GlobalGet(_)
            | Instr::I32Const(_)
            | Instr::I64Const(_)
            | Instr::F32Const(_)
            | Instr::F64Const(_) => false,
            // What sets a register, calls, drops or leaves is kept as it
            // is; what only holds instructions is as needed as they are
            Instr::LocalSet(..) | Instr::LocalTake(_) | Instr::LocalTee(..) | Instr::GlobalSet(..) | Instr::GlobalTake(_) => true,
            Instr::Call(..) | Instr::Drop | Instr::Br(_) | Instr::BrIf(..) | Instr::Return | Instr::Unreachable => true,
            Instr::Block { .. } | Instr::Seq(..) | Instr::Loop { .. } | Instr::If { .. } | Instr::Chain { .. } => true,
            Instr::Beside(_) => true,
            Instr::MemorySize | Instr::At(..) => false,
            // (a load traps past the end of memory, and the others write)
            Instr::Mem(..) | Instr::Bulk(..) => true,
        }
    });
    if !needed {
        return;
    }
    let (marks, value) = value.open();
    match value {
        // (an operand of several expressions is not told from the others)
        Instr::Op(op, operands) if !traps(op) && !operands.iter().any(|operand| matches!(operand, Instr::Beside(_))) => {
            for operand in operands {
                effects_of(operand, out);
            }
        }
        value => {
            out.push(value.at(&marks));
            out.push(Instr::Drop);
        }
    }
}

/// Whether code can be evaluated again for the same value and nothing
/// else: it makes no calls, sets nothing, and has no control flow.
fn is_repeatable(value: &Instr) -> bool {
    let mut plain = true;
    value.walk(&mut |i| {
        plain &= matches!(
            i,
            Instr::Op(..)
                | Instr::LocalGet(_)
                | Instr::GlobalGet(_)
                | Instr::I32Const(_)
                | Instr::I64Const(_)
                | Instr::F32Const(_)
                | Instr::F64Const(_)
                | Instr::Drop
        ) || matches!(i, Instr::Mem(op, ..) if !op.is_store())
    });
    plain
}

/// Whether code whose value is not needed can be left out: it does
/// nothing else and cannot trap.
fn is_droppable(value: &Instr) -> bool {
    let mut trapping = false;
    value.walk(&mut |i| trapping |= matches!(i, Instr::Op(op, _) if traps(*op)) || matches!(i, Instr::Mem(..)));
    is_repeatable(value) && !trapping
}

/// The wasm locals of a variable, one for each register of its type: new
/// ones, or those of a variable of its name before it whose parts are
/// named and held alike (`Claims`). `own`: it shares with no other.
fn claim(
    claims: &mut Claims,
    program: &Program,
    local: &hir::Local,
    kind: &str,
    own: bool,
    new_slot: &mut dyn FnMut(String, ValType) -> u32,
) -> Vec<u32> {
    let flat = program.types.registers(local.ty);
    let name = &local.name;
    // A parameter with no name is there to match a signature
    if name.is_empty() {
        return flat.into_iter().map(|(_, ty)| new_slot(String::new(), ty)).collect();
    }
    // A variable of one register is named as it is, where it is no part
    let parts: Vec<(String, ValType)> = if flat.len() == 1 && (flat[0].0.is_empty() || local.plain_if_one) {
        vec![(String::new(), flat[0].1)]
    } else {
        flat.into_iter().enumerate().map(|(i, (suffix, ty))| (if suffix.is_empty() { i.to_string() } else { suffix }, ty)).collect()
    };
    let owners: Vec<String> = parts.iter().map(|(suffix, ty)| format!("{kind}{name} {suffix} {}", ty.text())).collect();
    let shape = format!("{name} {}", parts.iter().map(|part| part.0.as_str()).collect::<Vec<_>>().join(" "));
    let own = own && !parts.is_empty();
    let mut n = if own { claims.next.get(&shape).copied().unwrap_or(0) } else { 0 };
    loop {
        let prefix = if n == 0 { String::new() } else { format!("_{n}_") };
        let mut names: Vec<String> = parts
            .iter()
            .map(|(suffix, _)| if suffix.is_empty() { format!("{prefix}{name}") } else { format!("{prefix}{name}_{suffix}") })
            .collect();
        // Two parts of one variable can be named alike: a field `x_y`, and
        // the field `y` of a field `x`. The later one takes the next
        // prefix whose name is free, or is the same part's of a variable
        // like this one.
        apart(&mut names, n, |i, k| {
            let w = format!("_{k}_{name}_{}", parts[i].0);
            match claims.names.get(&w) {
                Some((owner, _)) if *owner != owners[i] => None,
                _ => Some(w),
            }
        });
        if names.iter().enumerate().any(|(i, w)| claims.names.get(w).is_some_and(|(owner, _)| *owner != owners[i])) {
            n += 1;
            continue;
        }
        let mut slots = Vec::with_capacity(names.len());
        for (i, w) in names.into_iter().enumerate() {
            let slot = match claims.names.get(&w) {
                Some((_, slot)) => *slot,
                None => {
                    let slot = new_slot(w.clone(), parts[i].1);
                    claims.names.insert(w, (owners[i].clone(), slot));
                    slot
                }
            };
            slots.push(slot);
        }
        if own {
            claims.next.insert(shape, n + 1);
        }
        return slots;
    }
}

/// Gives each of `names` that an earlier one has already the first name
/// `candidate(i, k)` offers, for k from n + 1 on, that none of them has.
fn apart(names: &mut [String], n: u32, candidate: impl Fn(usize, u32) -> Option<String>) {
    let mut count: HashMap<String, u32> = HashMap::new();
    for w in names.iter() {
        *count.entry(w.clone()).or_insert(0) += 1;
    }
    let mut earlier: std::collections::HashSet<String> = names.first().cloned().into_iter().collect();
    for (i, name) in names.iter_mut().enumerate().skip(1) {
        let mut k = n + 1;
        while earlier.contains(&*name) {
            let w = candidate(i, k);
            k += 1;
            let Some(w) = w else { continue };
            if count.contains_key(&w) {
                continue;
            }
            match count.get(&*name).copied().unwrap_or(1) - 1 {
                0 => {
                    count.remove(&*name);
                }
                left => {
                    count.insert(name.clone(), left);
                }
            }
            count.insert(w.clone(), 1);
            *name = w;
        }
        earlier.insert(name.clone());
    }
}

/// Whether an operator can trap: an integer division or remainder (by
/// zero, and the one quotient that overflows), and a float converted to an
/// integer that cannot hold it.
fn traps(op: Op) -> bool {
    use Op::*;
    matches!(
        op,
        I32DivS
            | I32DivU
            | I32RemS
            | I32RemU
            | I64DivS
            | I64DivU
            | I64RemS
            | I64RemU
            | I32TruncF32S
            | I32TruncF32U
            | I32TruncF64S
            | I32TruncF64U
            | I64TruncF32S
            | I64TruncF32U
            | I64TruncF64S
            | I64TruncF64U
    )
}

/// Whether `code` can change what the plain read `read` gives: it sets the
/// local, or it sets the global or calls a function that may.
fn changes(code: &Instr, read: &Instr) -> bool {
    let (local, register) = match read {
        Instr::LocalGet(n) => (true, *n),
        Instr::GlobalGet(n) => (false, *n),
        // (a constant, which nothing changes)
        _ => return false,
    };
    let mut found = false;
    code.walk(&mut |i| {
        found |= match i {
            Instr::LocalSet(m, _) | Instr::LocalTee(m, _) | Instr::LocalTake(m) => local && *m == register,
            Instr::GlobalSet(m, _) | Instr::GlobalTake(m) => !local && *m == register,
            // A call may set any global. It sets no local of the function:
            // what a nested function writes comes back among its results,
            // which a `LocalTake` takes.
            Instr::Call(..) => !local,
            // Nothing else sets a register
            Instr::I32Const(_) | Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_) => false,
            Instr::LocalGet(_) | Instr::GlobalGet(_) | Instr::Op(..) | Instr::Drop => false,
            Instr::Block { .. } | Instr::Seq(..) | Instr::Loop { .. } | Instr::If { .. } | Instr::Chain { .. } => false,
            Instr::Beside(_) | Instr::At(..) => false,
            Instr::Br(_) | Instr::BrIf(..) | Instr::Return | Instr::Unreachable => false,
            // (memory is no register)
            Instr::Mem(..) | Instr::Bulk(..) | Instr::MemorySize => false,
        }
    });
    found
}

/// The high 64 bits of the product of two `u64`s, from their 32-bit halves.
/// Of a test build: the function a cast's value goes through. It gives
/// the value back, or fails at the site it is given: where the value is 0,
/// or with a bound of the type, where it is not below it.
fn cast_check(bound: Option<ValType>) -> Func {
    use Instr::LocalGet;
    let ty = bound.unwrap_or(ValType::I32);
    let (true_of, site) = match bound {
        None => (LocalGet(0), 1),
        Some(ValType::I64) => (Instr::op2(Op::I64LtU, LocalGet(0), LocalGet(1)), 2),
        Some(_) => (Instr::op2(Op::I32LtU, LocalGet(0), LocalGet(1)), 2),
    };
    let fails = Instr::If {
        label: None,
        result: Vec::new(),
        cond: Box::new(Instr::op1(Op::I32Eqz, true_of)),
        then: vec![Instr::Call(0, vec![LocalGet(site)]), Instr::Unreachable],
        otherwise: Vec::new(),
    };
    let mut params = vec![("value".to_string(), ty)];
    let name = match bound {
        None => "__cast_not_0".to_string(),
        Some(_) => {
            params.push(("bound".to_string(), ty));
            format!("__cast_below_{}", if ty == ValType::I64 { "i64" } else { "i32" })
        }
    };
    params.push(("site".to_string(), ValType::I32));
    Func { name, params, results: vec![ty], locals: Vec::new(), body: vec![fails, LocalGet(0)] }
}

fn mul_hi() -> Func {
    use Instr::{I64Const, LocalGet, LocalSet};
    let (a, b, al, ah, bl, bh, t, u) = (0, 1, 2, 3, 4, 5, 6, 7);
    let low = |x: Instr| Instr::op2(Op::I64And, x, I64Const(4294967295));
    let high = |x: Instr| Instr::op2(Op::I64ShrU, x, I64Const(32));
    let mul = |x: u32, y: u32| Instr::op2(Op::I64Mul, LocalGet(x), LocalGet(y));
    let add = |x: Instr, y: Instr| Instr::op2(Op::I64Add, x, y);
    let set = |n: u32, value: Instr| LocalSet(n, Box::new(value));
    let names = ["a", "b", "al", "ah", "bl", "bh", "t", "u"].map(|n| (n.to_string(), ValType::I64));
    Func {
        name: "__mul_hi".into(),
        params: names[..2].to_vec(),
        results: vec![ValType::I64],
        locals: names[2..].to_vec(),
        body: vec![
            set(al, low(LocalGet(a))),
            set(ah, high(LocalGet(a))),
            set(bl, low(LocalGet(b))),
            set(bh, high(LocalGet(b))),
            set(t, high(mul(al, bl))),
            set(t, add(LocalGet(t), mul(ah, bl))),
            set(u, add(low(LocalGet(t)), mul(al, bh))),
            add(add(high(LocalGet(t)), high(LocalGet(u))), mul(ah, bh)),
        ],
    }
}

fn compare_op(op: BinOp, vt: ValType, signed: bool) -> Op {
    use BinOp::*;
    match (vt, op, signed) {
        (ValType::I32, Eq, _) => Op::I32Eq,
        (ValType::I32, Ne, _) => Op::I32Ne,
        (ValType::I32, Lt, true) => Op::I32LtS,
        (ValType::I32, Lt, false) => Op::I32LtU,
        (ValType::I32, Le, true) => Op::I32LeS,
        (ValType::I32, Le, false) => Op::I32LeU,
        (ValType::I32, Gt, true) => Op::I32GtS,
        (ValType::I32, Gt, false) => Op::I32GtU,
        (ValType::I32, Ge, true) => Op::I32GeS,
        (ValType::I32, Ge, false) => Op::I32GeU,
        (ValType::I64, Eq, _) => Op::I64Eq,
        (ValType::I64, Ne, _) => Op::I64Ne,
        (ValType::I64, Lt, true) => Op::I64LtS,
        (ValType::I64, Lt, false) => Op::I64LtU,
        (ValType::I64, Le, true) => Op::I64LeS,
        (ValType::I64, Le, false) => Op::I64LeU,
        (ValType::I64, Gt, true) => Op::I64GtS,
        (ValType::I64, Gt, false) => Op::I64GtU,
        (ValType::I64, Ge, true) => Op::I64GeS,
        (ValType::I64, Ge, false) => Op::I64GeU,
        (ValType::F32, Eq, _) => Op::F32Eq,
        (ValType::F32, Ne, _) => Op::F32Ne,
        (ValType::F32, Lt, _) => Op::F32Lt,
        (ValType::F32, Le, _) => Op::F32Le,
        (ValType::F32, Gt, _) => Op::F32Gt,
        (ValType::F32, Ge, _) => Op::F32Ge,
        (ValType::F64, Eq, _) => Op::F64Eq,
        (ValType::F64, Ne, _) => Op::F64Ne,
        (ValType::F64, Lt, _) => Op::F64Lt,
        (ValType::F64, Le, _) => Op::F64Le,
        (ValType::F64, Gt, _) => Op::F64Gt,
        (ValType::F64, Ge, _) => Op::F64Ge,
        _ => unreachable!("not a comparison"),
    }
}
