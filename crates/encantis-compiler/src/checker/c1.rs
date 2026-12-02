//! checker.ts lines 1260–3478: `settle_unseen` … `require_mut_literal`. See `checker/mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use crate::hash::HashSet;
use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;

use super::free::*;
use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;
use crate::utils::{byte_offset, utf16_len};

// The keywords a declaration starts with, before its name (firstDeclared, nameAt)
const DECL_KEYWORDS: &[&str] = &["export", "inline", "func", "def", "data", "global", "memory"];

// JavaScript's `\s`
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

// `source.slice(at, at + len)`, offsets in UTF-16 code units
fn source_slice(source: &str, at: Offset, len: Offset) -> &str {
    let start = byte_offset(source, at);
    let end = byte_offset(source, at + len).max(start);
    &source[start..end]
}

// `/^(?:(?:a|b|..)\s+)+/.exec(text)?.[0].length` (`many`), or
// `/^(?:a|b|..)\s+/` (not `many`): the length matched, in UTF-16 code units.
// No keyword begins another, and every `\s` is one code unit.
fn keywords_match(text: &str, keywords: &[&str], many: bool) -> Option<Offset> {
    let mut bytes = 0usize;
    let mut units: Offset = 0;
    loop {
        let rest = &text[bytes..];
        let Some(keyword) = keywords.iter().find(|k| rest.starts_with(**k)) else { break };
        let after = &rest[keyword.len()..];
        let mut spaces = 0usize;
        let mut space_bytes = 0usize;
        for c in after.chars() {
            if !is_js_space(c) {
                break;
            }
            spaces += 1;
            space_bytes += c.len_utf8();
        }
        if spaces == 0 {
            break;
        }
        bytes += keyword.len() + space_bytes;
        units += (keyword.len() + spaces) as Offset;
        if !many {
            break;
        }
    }
    if units == 0 {
        None
    } else {
        Some(units)
    }
}

// `/^[A-Za-z_]/.test(source.slice(at))`
fn name_starts_at(source: &str, at: Offset) -> bool {
    source[byte_offset(source, at)..].chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

// A string that is not empty: what JavaScript takes for true
fn truthy(text: &Option<Str>) -> Option<&Str> {
    text.as_ref().filter(|t| !t.is_empty())
}

// `expr.dataId = id`, for the literals that have one
fn set_data_id(expr: &Expr, id: Offset) {
    match expr {
        Expr::Array(e) => e.data_id.set(Some(id)),
        Expr::Repeat(e) => e.data_id.set(Some(id)),
        Expr::Literal(e) => e.data_id.set(Some(id)),
        _ => {}
    }
}

// `sizes.map(s => s === '_' ? literalSize : s)` where sizes has a '_' and the
// literal's size is a number; the sizes as they are otherwise
fn sizes_with(sizes: &Option<Vec<ArraySize>>, literal_size: impl FnOnce() -> LiteralSize) -> Option<Vec<ArraySize>> {
    let Some(given) = sizes else { return None };
    if !given.contains(&ArraySize::Inferred) {
        return sizes.clone();
    }
    match literal_size() {
        LiteralSize::Fixed(n) => Some(given.iter().map(|s| if *s == ArraySize::Inferred { ArraySize::Fixed(n) } else { *s }).collect()),
        LiteralSize::Inferred => sizes.clone(),
    }
}

impl CheckContext {
    // The module's text, where there is any (`!this.source` is true of '')
    fn source_text(&self) -> Option<Rc<str>> {
        self.source.clone().filter(|s| !s.is_empty())
    }

    // `this.filePath`, where it is one (`!this.filePath` is true of '')
    fn own_path(&self) -> Option<Str> {
        self.file_path.clone().filter(|p| !p.is_empty())
    }

    // Each of those whose name only a test declares, which a lookup by name
    // would find in the end, is no name there (unseen): only the module's own
    // of the name would be one, and the module has none (seenAs)
    // checker.ts:1498
    pub(crate) fn settle_unseen(&mut self) {
        let named = self.named_nothing.clone();
        for NamedNothing { at, name } in named {
            let Some(sym) = self.module_scope.get(&name) else { continue };
            if self.declared_in_test.contains_key(&sym) && self.seen_as(&sym).is_none() {
                self.unseen.insert(at);
            }
        }
    }

    // A host reference has no bytes, so it is never in memory: not behind a
    // pointer or in a slice, not in data or a literal laid out there, and so
    // not in a struct or an array that is. A type written before the types of
    // its module are all declared may name one still to come (*Holder, with
    // Holder below), so it is looked at once they are.
    // checker.ts:1613
    pub(crate) fn never_in_memory(&mut self, ty: &Ty, at: Offset, doing: &str) {
        let applying = self.apply_stack.last().cloned();
        if let Some(checks) = &mut self.host_checks {
            checks.push(HostCheck { ty: ty.clone(), at, doing: Str::from(doing), applying });
            return;
        }
        let Some(host) = host_in(ty) else { return };
        let shown = type_to_string(ty);
        let holds = if shown == type_to_string(&host) { String::new() } else { format!("it holds {}, and ", type_to_string(&host)) };
        self.error(
            at,
            &format!("cannot {doing} {shown}: {holds}a host reference has no bytes, so it is never in memory (hold it in a variable, a parameter or a global)"),
            None,
        );
    }

    // A null-terminated array of what holds an enum by value, at any depth,
    // is refused: the enum, or the element and the enum it holds.
    // checker.ts:1631
    pub(crate) fn no_enum_in(&mut self, element: &Ty, at: Offset) {
        if let Some(checks) = &mut self.framed_checks {
            checks.push(FramedCheck { element: element.clone(), at });
            return;
        }
        let held = held_in(element, &|t: &ResolvedType| match t {
            ResolvedType::Enum(_) => true,
            ResolvedType::Named(n) => matches!(&*unwrap(&n.ty), ResolvedType::Enum(_)),
            _ => false,
        });
        let Some(held) = held else { return };
        let shown = type_to_string(element);
        let holds = if Rc::ptr_eq(&unwrap(element), &unwrap(&held)) { String::new() } else { format!(" holds {}", type_to_string(&held)) };
        self.error(at, &format!("a null-terminated array of an enum is not supported yet: {shown}{holds}"), None);
    }

    // The types of the module are declared: what waited for them is checked.
    // checker.ts:1644
    pub(crate) fn types_declared(&mut self) {
        self.check_payloads();
        let framed = self.framed_checks.take().unwrap_or_default();
        for check in framed {
            self.no_enum_in(&check.element, check.at);
        }
        let waiting = self.host_checks.take().unwrap_or_default();
        for check in waiting {
            let error = self.apply_error.clone();
            let stack = std::mem::replace(&mut self.apply_stack, check.applying.iter().cloned().collect());
            // TypeScript: try/finally; nothing is thrown here
            self.never_in_memory(&check.ty, check.at, &check.doing);
            self.apply_stack = stack;
            self.apply_error = error;
        }
    }

    // checker.ts:1664
    pub(crate) fn add_literal(&mut self, id: Offset, expr: &Expr, serialization_type: &Ty) {
        // An ArrayRT in TypeScript
        let element = serialization_type.as_array().map_or_else(|| serialization_type.clone(), |a| a.element.clone());
        self.never_in_memory(&element, expr.span().start, "lay out");
        self.types.insert(type_key(id, "DataTarget"), serialization_type.clone());
        self.pending_literals.push(PendingLiteral { id, expr: expr.clone() });
    }

    // At the end of a function, a test or the module-level declarations: lays
    // out the strings that met no type, and works out the values of the
    // literals registered since that are known at compile time, for the data
    // packer to lay out (and codegen not to store again when the program runs).
    // checker.ts:1681
    pub(crate) fn settle_literals(&mut self) {
        self.place_inferred_strings();
        let from = self.literals_settled.min(self.pending_literals.len());
        let pending: Vec<Expr> = self.pending_literals[from..].iter().map(|l| l.expr.clone()).collect();
        for expr in pending {
            let mut leaves = Vec::new();
            self.literal_leaves(&expr, &mut leaves);
            for leaf in leaves {
                if self.constants.contains_key(&leaf.id()) {
                    continue;
                }
                let value = self.eval_comptime_expr(&leaf, true);
                // An f32 is rounded to one before an f64 element widens it, as it
                // is in code: (-k) for a `def k: f32 = 0.1` is the f32 nearest -0.1.
                let own = self.expr_types.get(&leaf.id()).cloned();
                if let Some(value) = value {
                    if !matches!(value, ComptimeValue::Type { .. } | ComptimeValue::Func { .. }) {
                        let value = match &own {
                            Some(own) if is_f32(Some(own)) => constant_in(&value, own),
                            _ => value,
                        };
                        self.constants.insert(leaf.id(), value);
                    }
                }
            }
        }
        self.literals_settled = self.pending_literals.len();
    }

    // Strings whose value was inferred with no type to meet: each is laid out
    // as its own bytes at the end of the function or declaration it is in,
    // unless something laid it out in the meantime (see `unplaced`).
    // checker.ts:1700
    pub(crate) fn place_inferred_strings(&mut self) {
        if self.unplaced.is_empty() {
            return;
        }
        let mut parts: IndexSet<NodeId> = IndexSet::default();
        for literal in &self.pending_literals {
            literal_parts(&literal.expr, &mut parts);
        }
        let unplaced = std::mem::take(&mut self.unplaced);
        for lit in unplaced {
            if lit.data_id.get().is_some() || parts.contains(&lit.id) {
                continue;
            }
            let LiteralValue::String { bytes } = &lit.value else { continue };
            lit.data_id.set(Some(lit.span.start));
            let ty = array(primitive(PrimitiveName::U8, None), Some(vec![ArraySize::Fixed(bytes.len() as f64)]));
            self.add_literal(lit.span.start, &Expr::Literal(lit.clone()), &ty);
        }
        self.unplaced = Vec::new();
    }

    // The values a literal laid out in memory is made of, down to those that
    // are not literals themselves: a computed constant (1 + 1, sizeof(u64), a
    // def), the name of other data, or a value only known at run time. The
    // elements of an array, the value a repeat repeats, the fields of a tuple
    // or of a struct written as a constructor, the two parts of a slice pair.
    // checker.ts:1717
    pub(crate) fn literal_leaves(&mut self, expr: &Expr, leaves: &mut Vec<Expr>) {
        let mut e = ungrouped(expr);
        let annotated = e.clone();
        let mut f32 = false;
        loop {
            let next = match &e {
                Expr::Annotation(a) => {
                    f32 = f32 || is_f32(self.expr_types.get(&a.id));
                    ungrouped(&a.expr)
                }
                _ => break,
            };
            e = next;
        }
        // A number written as an f32 (0.1:f32, a typed def's value where its
        // name is written) is that f32, which an f64 element widens: it is worked
        // out as a computed value is, not laid out as the number written. So is
        // one an f32 on the way to it: (0.1:f32):f64, and a `def wide: f64 = k`
        // for a `def k: f32 = 0.1`, whose value is k's in f32, then widened.
        if annotated.id() != e.id() && f32 {
            if let Expr::Literal(l) = &e {
                if matches!(l.value, LiteralValue::Float { .. } | LiteralValue::Int { .. }) {
                    leaves.push(annotated);
                    return;
                }
            }
        }
        match &e {
            Expr::Literal(_) => {}
            Expr::Ident(i) => {
                // A unit variant is its tag
                if !self.variants.contains_key(&i.id) {
                    leaves.push(e.clone());
                }
            }
            Expr::Array(a) => {
                for element in &a.elements {
                    self.literal_leaves(element, leaves);
                }
            }
            Expr::Repeat(r) => self.literal_leaves(&r.value, leaves),
            Expr::Tuple(t) => {
                for element in &t.elements {
                    if let Some(value) = &element.value {
                        self.literal_leaves(value, leaves);
                    }
                }
            }
            Expr::Call(c) => {
                // A variant's constructor is its tag and its payload's values
                if let Some(payload) = self.payloads.get(&c.id).cloned() {
                    return self.literal_leaves(&Expr::Tuple(payload), leaves);
                }
                if let Some(LoweredCall::Tuple(built)) = self.calls.get(&c.id).cloned() {
                    return self.literal_leaves(&Expr::Tuple(built), leaves);
                }
                if let Expr::Ident(callee) = &c.callee {
                    if self.lookup(&callee.name).is_some_and(|sym| matches!(&*sym, Symbol::Type { .. })) {
                        for arg in &c.args {
                            if let Some(value) = &arg.value {
                                self.literal_leaves(value, leaves);
                            }
                        }
                        return;
                    }
                }
                leaves.push(e.clone());
            }
            _ => leaves.push(e.clone()),
        }
    }

    // checker.ts:1769
    pub(crate) fn check_module(&mut self, module: &Module) {
        for DefUse { decl, at } in &module.def_uses {
            self.def_use_at.insert(*at, *decl);
        }
        // Each capitalised name is declared once in its module: said first.
        self.check_capitalised_names(module);
        // Pre-pass: register all type names (to allow forward references)
        for decl in &module.decls {
            self.pre_register_types(decl);
        }
        self.check_type_funcs();

        // First pass: collect all type aliases, function signatures, globals, defs.
        // The types come first: nothing in a type is a value, and any other
        // declaration can name a type declared below it, also in an initializer
        // that is checked where it is collected.
        for decl in &module.decls {
            if matches!(decl, Declaration::Type(_) | Declaration::Enum(_)) {
                self.collect_declaration(decl);
            }
        }
        self.recount_grown_types();
        self.report_too_large_types();
        self.types_declared();
        for decl in &module.decls {
            if !matches!(decl, Declaration::Type(_) | Declaration::Enum(_)) {
                self.collect_declaration(decl);
            }
        }

        self.settle_literals();

        // Resolve any forward references in the type cache
        self.resolve_forward_refs();
        self.check_overloads();
        self.check_export_names(module);
        if self.options.include_tests != Some(false) {
            self.check_test_names(module);
        }
        self.test_id_of = test_ids(&module.decls);

        // Second pass: check function bodies and expressions
        for decl in &module.decls {
            self.check_declaration(decl);
        }

        // The bodies of the instances the module asked for, and of those they ask for
        self.drain_instances();
        self.settle_literals();
        self.place_instance_literals();
        self.settle_guesses();
        self.record_def_uses(module);
    }

    // A def's value is put where its name is written when the module is
    // parsed (Module.defUses), and the checker sees only the value there: each
    // of those places is a use of the def, as a name it checks is. Not in a
    // test that is not checked, where nothing is used.
    // checker.ts:1819
    pub(crate) fn record_def_uses(&mut self, module: &Module) {
        let mut unchecked: Vec<Span> = Vec::new();
        if self.options.include_tests == Some(false) {
            for decl in &module.decls {
                if let Declaration::Test(decl) = decl {
                    unchecked.push(decl.span);
                }
            }
        }
        for DefUse { decl, at } in &module.def_uses {
            let (decl, at) = (*decl, *at);
            if unchecked.iter().any(|span| at >= span.start && at < span.end) {
                continue;
            }
            let Some(refs) = self.references.get_mut(&decl) else { continue };
            if !refs.contains(&at) {
                refs.push(at);
            }
            self.symbol_refs.insert(at, decl);
        }
    }

    // A call in a generic's body was taken, before any instance existed, for a
    // use of every function of its name. Where the generic has instances, each
    // has recorded what it calls: a guess no instance made is taken back, so
    // that the uses of one of several functions that share a name are the calls
    // that call it, and one no call calls is reported as never used. A generic
    // nothing instantiates keeps its guesses: any function of the name could be
    // the one an instance would call. So does one that only other modules
    // instantiate: their instances come after this, and what the module says
    // of itself does not depend on who imports it.
    // checker.ts:1842
    pub(crate) fn settle_guesses(&mut self) {
        let instantiated: HashSet<NodeId> = self.instances.iter().map(|inst| inst.of.id).collect();
        let guessed = std::mem::take(&mut self.guessed_calls);
        for GuessedCall { generic, def, use_ } in guessed {
            if !instantiated.contains(&generic.id) || self.made_in_instances.contains(format!("{def}:{use_}").as_str()) {
                continue;
            }
            if let Some(refs) = self.references.get_mut(&def) {
                if let Some(at) = refs.iter().position(|r| *r == use_) {
                    refs.remove(at);
                }
            }
            if self.symbol_refs.get(&use_) == Some(&def) {
                self.symbol_refs.shift_remove(&use_);
            }
        }
        self.guessed_calls = Vec::new();
    }

    // Pre-register type names so they can be referenced before their full definition
    // checker.ts:1855
    pub(crate) fn pre_register_types(&mut self, decl: &Declaration) {
        if let Declaration::Def(d) = decl {
            self.def_names.insert(d.ident.clone());
            if !self.def_decls.contains_key(&d.ident) {
                self.def_decls.insert(d.ident.clone(), d.clone());
            }
        }
        // const declared = decl.kind === 'ExportDecl' ? decl.item : decl
        let (func, global, type_func) = match decl {
            Declaration::Func(f) => (Some(f), None, None),
            Declaration::Global(g) => (None, Some(g), None),
            Declaration::TypeFunc(t) => (None, None, Some(t)),
            Declaration::Export(e) => match &e.item {
                ExportItem::Func(f) => (Some(f), None, None),
                ExportItem::Global(g) => (None, Some(g), None),
                ExportItem::TypeFunc(t) => (None, None, Some(t)),
                ExportItem::Memory(_) => (None, None, None),
            },
            _ => (None, None, None),
        };
        if let Declaration::Data(d) = decl {
            if !d.ident.is_empty() {
                self.value_names.insert(d.ident.clone());
            }
        }
        if let Some(ident) = func.and_then(|f| truthy(&f.ident)) {
            self.value_names.insert(ident.clone());
        }
        if let Some(Pattern::Ident(p)) = global.map(|g| &g.pattern) {
            self.value_names.insert(p.name.clone());
        }
        if let Declaration::Import(i) = decl {
            for item in &i.items {
                match &item.item {
                    ImportItemKind::TypeFunc(_) => {}
                    ImportItemKind::Func(f) => {
                        self.value_names.insert(f.ident.clone().unwrap_or_else(|| item.name.clone()));
                    }
                    ImportItemKind::Global(g) => {
                        self.value_names.insert(g.ident.clone());
                    }
                }
            }
        }
        if let Declaration::Type(d) = decl {
            if !self.declared_second.contains(&d.id) {
                self.pending_type_names.insert(d.ident.name.clone());
                self.type_bodies.insert(d.ident.name.clone(), d.ty.clone());
            }
        }
        if let Declaration::Enum(d) = decl {
            if !self.declared_second.contains(&d.id) {
                self.pending_type_names.insert(d.ident.clone());
            }
        }
        // A generic type needs nothing resolved to be declared, so every
        // signature of the module can apply it, wherever it stands.
        if let Some(item) = type_func {
            self.collect_type_func(item);
        }
        // An imported one too. A module that is not there is reported where the
        // import is collected.
        if let Declaration::Import(decl) = decl {
            let dep_exports = self.exports_of(decl);
            let missing = is_source_import(&decl.module) && self.own_path().is_some() && self.module_exports.is_some() && dep_exports.is_none();
            for imported in &decl.items {
                let ImportItemKind::TypeFunc(item) = &imported.item else { continue };
                if self.declared_second.contains(&item.id) {
                    continue;
                }
                // Of a module that is not there, the one error is that it is not.
                if missing {
                    self.unknown_type_func(item, imported.span.start);
                } else {
                    self.import_type_func(decl, imported, item, dep_exports.as_ref());
                }
            }
        }
    }

    // === First Pass: Collect Declarations ===

    // checker.ts:1891
    pub(crate) fn collect_declaration(&mut self, decl: &Declaration) {
        match decl {
            Declaration::Import(decl) => self.collect_import(decl, false),
            Declaration::Export(decl) => self.collect_export(decl),
            Declaration::Func(decl) => self.collect_func(decl, false),
            // Registered with the type names, before anything is resolved
            Declaration::TypeFunc(_) => {}
            Declaration::Type(decl) => self.collect_type_decl(decl),
            Declaration::Enum(decl) => self.collect_enum_decl(decl),
            Declaration::Data(decl) => self.collect_data(decl),
            Declaration::Def(decl) => self.collect_def(decl),
            Declaration::Global(decl) => self.collect_global(decl),
            Declaration::Memory(decl) => self.collect_memory(decl.span.start),
            Declaration::Test(_) => {}
        }
    }

    // A second memory declaration of the module: the first is its memory.
    // checker.ts:1929
    pub(crate) fn collect_memory(&mut self, at: Offset) {
        let Some(first) = self.memory_at else {
            self.memory_at = Some(at);
            return;
        };
        let first = self.first_declared(first, None);
        self.error(at, &format!("{MEMORY_TWICE}{first}"), None);
    }

    // Where the declaration a name was found as is, said after a message that
    // refuses another declaration of the name: a variable's where it was bound,
    // a name of the module's where it is declared (an import where it is
    // imported). Nothing where that is not known.
    // checker.ts:1941
    pub(crate) fn declared_first(&mut self, name: &str, found: &Sym) -> String {
        let first = self.first_of(found);
        if let Some(pinned) = self.first_text.get(&first) {
            return pinned.clone();
        }
        // What a test declared is, outside that test, what it replaced there
        // (seenAs): module code below the test is told the module's own
        // declaration of the name, not a place inside the test. What it
        // replaced can be a second declaration of the name, refused in a group
        // the test is in, which is the first of the name in turn (firstOf).
        let seen = self.seen_as(&first);
        let sym = match seen {
            Some(seen) => self.first_of(&seen),
            None => first,
        };
        fn place(ctx: &CheckContext, name: &str, sym: &Sym) -> Option<Offset> {
            ctx.declared_at.get(sym).copied().or_else(|| ctx.local_defs.get(sym).copied()).or_else(|| {
                if ctx.module_scope.get(name).is_some_and(|s| Rc::ptr_eq(&s, sym)) {
                    ctx.symbol_def_offsets.get(name).copied()
                } else {
                    None
                }
            })
        }
        if let Some(at) = place(self, name, &sym) {
            return self.first_declared(at, None);
        }
        // A name another module declares, for an instance it asked this one for
        let program = self.program.as_ref().map(|p| p.path_list()).unwrap_or_default();
        for (path, other) in program {
            if other == self.id {
                continue;
            }
            let there = self.with_ctx(other, |o| place(o, name, &sym));
            if let Some(there) = there {
                let file = self.shown_file(&path);
                return self.with_ctx(other, |o| o.first_declared(there, Some(&file)));
            }
        }
        String::new()
    }

    // How a message names a module of the program: its file's name, or its
    // path where another module has a file of that name.
    // checker.ts:1967
    pub(crate) fn shown_file(&mut self, path: &str) -> String {
        match self.file_names.as_ref().and_then(|names| names.get(path)) {
            Some(name) => name.to_string(),
            None => file_name(path).to_string(),
        }
    }

    // The first declaration of the name a symbol has (see clashedWith)
    // checker.ts:1972
    pub(crate) fn first_of(&mut self, sym: &Sym) -> Sym {
        self.clashed_with.get(sym).cloned().unwrap_or_else(|| sym.clone())
    }

    // A variable a declaration of a name declares, where `existing` is what
    // the name was before it (see clashedWith): where the declaration was
    // refused, the first of the name; checked again, what it was refused for.
    // checker.ts:1979
    pub(crate) fn clashed(&mut self, sym: &Sym, existing: Option<&Sym>, refused: bool) {
        let first = match existing {
            Some(existing) if refused => Some(self.first_of(existing)),
            Some(existing) => self.clashed_with.get(existing).cloned(),
            None => None,
        };
        if let Some(first) = first {
            self.clashed_with.insert(sym, first);
        }
    }

    // Where the first declaration of a name is, said after a message that
    // refuses a second one: ` (first declared at 3:5)`, as line:column of this
    // module, or of `file`, the module that has it, ` (... at lib.ents:3:5)`.
    // An instance's offsets are the generic's own. Without the module's text
    // only the other module's name is said, and nothing for this one.
    // The place is where the name is written: a declaration that starts with
    // its keywords (`def k`, `export func f`) is said at the name after them.
    // checker.ts:1991
    pub(crate) fn first_declared(&mut self, offset: Offset, file: Option<&str>) -> String {
        let mut at = offset % INSTANCE_STRIDE;
        let file = file.filter(|f| !f.is_empty());
        let Some(source) = self.source_text() else {
            return match file {
                Some(file) => format!(" (first declared in {file})"),
                None => String::new(),
            };
        };
        if let Some(keywords) = keywords_match(source_slice(&source, at, 64), DECL_KEYWORDS, true) {
            if name_starts_at(&source, at + keywords) {
                at += keywords;
            }
        }
        let file = match file {
            Some(file) => format!("{file}:"),
            None => String::new(),
        };
        format!(" (first declared at {file}{})", line_and_column(&source, at))
    }

    // checker.ts:1999
    pub(crate) fn collect_import(&mut self, decl: &P<ImportDecl>, in_test: bool) {
        let is_source = is_source_import(&decl.module);
        // The file a source import imports, which one file's two spellings
        // (./lib, ./lib.ents) name alike: importing one function or global of
        // it twice is that one again (3.4). A module checked on its own, as the
        // editor checks one where it cannot load the program, has no path: its
        // imports are told apart by their paths written alike.
        let own_path = self.own_path();
        let from: String = if !is_source {
            decl.module.to_string()
        } else if let Some(path) = &own_path {
            resolve_module_path(&decl.module, path)
        } else {
            spelled_alike(&decl.module)
        };
        let mut dep_exports: Option<Rc<IndexMap<Str, Sym>>> = None;
        if is_source {
            if let (Some(path), Some(module_exports)) = (&own_path, self.module_exports.clone()) {
                let dep_path = resolve_module_path(&decl.module, path);
                dep_exports = module_exports.borrow().get(dep_path.as_str()).cloned();
                if dep_exports.is_none() {
                    self.errors.push(TypeError::new(decl.span.start, format!("Module not found: {}", decl.module), None));
                    return;
                }
            }
        }

        for item in &decl.items {
            match &item.item {
                ImportItemKind::Func(func) => self.collect_import_func(decl, item, func, in_test, is_source, &from, dep_exports.as_ref()),
                ImportItemKind::TypeFunc(type_func) => {
                    // A module's own are registered with its type names (see
                    // preRegisterTypes); one a test imports, where the test is.
                    if in_test {
                        self.import_type_func(decl, item, type_func, dep_exports.as_ref());
                    }
                }
                ImportItemKind::Global(global) => self.collect_import_global(decl, item, global, in_test, is_source, &from, dep_exports.as_ref()),
            }
        }
    }

    // collectImport, case 'ImportFunc'
    fn collect_import_func(
        &mut self,
        decl: &P<ImportDecl>,
        item: &P<ImportItem>,
        func: &P<ImportFunc>,
        in_test: bool,
        is_source: bool,
        from: &str,
        dep_exports: Option<&Rc<IndexMap<Str, Sym>>>,
    ) {
        let like = FuncLike::Import(func.clone());
        let at = item.span.start;
        // One without a local name that is no identifier cannot be called
        // (7.1), and its name can be another's: a nested function's path
        // (console.log), an instance's (apply<inc>), the name a test's
        // function has in the output (__test1). It is known by its name
        // with a % first, which no other name has (see callableName).
        let name = callable_name(item);
        if name != *item.name && truthy(&func.ident).is_none() {
            self.func_names.insert(&like, Str::from(name.as_str()));
        }
        if self.taken_by_generic(&name, at) || self.taken_by_another(&name, at, NameKind::Func, in_test, true) {
            if in_test {
                let exported = dep_exports.and_then(|d| d.get(&item.name)).cloned();
                self.keep_own(&like, exported.as_ref());
            }
            return;
        }
        // A test takes no name of an import of the module (12.4). A
        // function of another source module imported again is that one
        // again (3.4); a host function is not, whatever its parameters
        // (the functions of a test share no name, and the module's own
        // second import of a name with the same parameters is refused
        // too, 7.1). A name several functions of the module share has its
        // own message (sharedByModule).
        let imported = format!("{from}\n{}", item.name);
        let known = if in_test && !self.shared(&name) { self.imported_funcs.get(name.as_str()).cloned() } else { None };
        if let Some(known) = known {
            if !is_source || *known.key != *imported {
                let first = self.first_declared(known.at, None);
                self.error(
                    at,
                    &format!("'{}' is already declared: an import in a test cannot reuse the name of an import of the module{first}", declared_name(&name)),
                    None,
                );
                let exported = dep_exports.and_then(|d| d.get(&item.name)).cloned();
                self.keep_own(&like, exported.as_ref());
                return;
            }
        }
        if !in_test && !self.imported_funcs.contains_key(name.as_str()) {
            self.imported_funcs.insert(Str::from(name.as_str()), ImportedFunc { key: Str::from(imported.as_str()), at: func.span.start });
        }
        if !is_source && is_generic_signature(&func.signature) {
            self.error(at, "a host import cannot have comptime parameters", None);
            return;
        }
        if is_source {
            self.type_names_used_in(&func.signature);
        }
        if dep_exports.is_none() && is_generic_signature(&func.signature) {
            self.import_signature(&name, func);
            return;
        }
        match dep_exports {
            Some(dep_exports) if is_source => {
                let Some(exported) = dep_exports.get(&item.name).cloned() else {
                    self.errors.push(TypeError::new(at, format!("'{}' is not exported from '{}'", item.name, decl.module), None));
                    // A generic is then known by the signature the import writes,
                    // as in a file checked on its own, so that its calls say
                    // nothing more of what is one mistake.
                    if is_generic_signature(&func.signature) {
                        self.import_signature(&name, func);
                    }
                    return;
                };
                // What the other module exports under the name is what is
                // imported, as for any function: the signature written here is
                // not compared with it.
                if matches!(&*exported, Symbol::Generic(_)) {
                    self.import_generic(&name, &exported, at);
                    return;
                }
                let Symbol::Func(exported) = &*exported else {
                    self.errors.push(TypeError::new(at, format!("'{}' in '{}' is not a function", item.name, decl.module), None));
                    return;
                };
                let sym = Symbol::new_func(exported.ty.get(), exported.inline);
                self.declare_func(&like, &name, &sym, in_test, Some(&format!("{from}:{}", item.name)));
            }
            _ => {
                let sig = self.resolve_signature(&func.signature);
                let sym = if is_source { Symbol::new_func(sig, false) } else { Rc::new(Symbol::Func(FuncSym { host: true, ..FuncSym::new(sig, false) })) };
                let origin = if is_source { Some(format!("{from}:{}", item.name)) } else { None };
                self.declare_func(&like, &name, &sym, in_test, origin.as_deref());
            }
        }
    }

    // collectImport, case 'ImportGlobal'
    fn collect_import_global(
        &mut self,
        decl: &P<ImportDecl>,
        item: &P<ImportItem>,
        global: &P<ImportGlobal>,
        in_test: bool,
        is_source: bool,
        from: &str,
        dep_exports: Option<&Rc<IndexMap<Str, Sym>>>,
    ) {
        let at = item.span.start;
        if self.taken_by_generic(&global.ident, at) {
            return;
        }
        // Importing a global of another module twice is the same global
        // again, as it is for a function (declareFunc).
        let origin = if is_source { Some(format!("{from}:{}", item.name)) } else { None };
        if let Some(origin) = &origin {
            if self.global_origins.get(&global.ident).is_some_and(|known| **known == **origin) {
                return;
            }
        }
        if self.taken_by_another(&global.ident, at, NameKind::Value, in_test, true) {
            return;
        }
        if let Some(origin) = &origin {
            if !in_test {
                self.global_origins.insert(global.ident.clone(), Str::from(origin.as_str()));
            }
        }
        if !in_test && !self.imported_globals.contains_key(&global.ident) {
            self.imported_globals.insert(global.ident.clone(), global.span.start);
        }
        let sym = match dep_exports {
            Some(dep_exports) if is_source => {
                let Some(exported) = dep_exports.get(&item.name).cloned() else {
                    self.errors.push(TypeError::new(at, format!("'{}' is not exported from '{}'", item.name, decl.module), None));
                    return;
                };
                let Symbol::Global { ty, .. } = &*exported else {
                    self.errors.push(TypeError::new(at, format!("'{}' in '{}' is not a global", item.name, decl.module), None));
                    return;
                };
                Symbol::new_global(ty.get(), false)
            }
            _ => {
                let ty = self.resolve_held(&global.ty);
                Symbol::new_global(ty, !is_source)
            }
        };
        self.imported_global_syms.insert(&sym);
        self.imported_global_at.insert(global.id, sym.clone());
        self.module_scope.set(&global.ident, sym);
        // Defined at its local name, as an imported function is
        self.record_definition(&global.ident, global.span.start, None);
    }

    // The type names a signature an import of a source file writes uses, each
    // recorded as a use of the type: checked with its program, an import is
    // what the other module exports, and the signature written here is not
    // resolved, nor is a generic's checked on its own (a generic type named
    // there, `-> *mut Vec(T)`, is used there). A generic's own type
    // parameters are its own.
    // checker.ts:2133
    pub(crate) fn type_names_used_in(&mut self, signature: &P<FuncSignature>) {
        let mut own: IndexSet<Str> = IndexSet::default();
        if let Type::Composite(input) = &signature.input {
            for field in &input.fields {
                if field.comptime {
                    if let Some(ident) = truthy(&field.ident) {
                        own.insert(ident.clone());
                    }
                }
            }
        }
        fn visit(ctx: &mut CheckContext, own: &IndexSet<Str>, ty: &Type) {
            match ty {
                Type::Ref(t) => {
                    if !own.contains(&t.name) {
                        ctx.record_reference(&t.name, t.span.start, false, None);
                    }
                }
                Type::Apply(t) => {
                    if !own.contains(&t.name) {
                        ctx.record_reference(&t.name, t.span.start, false, None);
                    }
                    for arg in &t.args {
                        if let TypeArg::Type(arg) = arg {
                            visit(ctx, own, arg);
                        }
                    }
                }
                Type::Pointer(t) => visit(ctx, own, &t.pointee),
                Type::Indexed(t) => visit(ctx, own, &t.element),
                Type::Optional(t) => visit(ctx, own, &t.ty),
                Type::Composite(t) => {
                    for field in &t.fields {
                        visit(ctx, own, &field.ty);
                    }
                }
                Type::Func(t) => {
                    visit(ctx, own, &t.input);
                    visit(ctx, own, &t.output);
                }
                _ => {}
            }
        }
        visit(self, &own, &signature.input);
        visit(self, &own, &signature.output);
    }

    // A generic of another module, under the name it is imported as here. It
    // is the other module's symbol itself: an instance is made in the module
    // that declares the generic, whichever module asks for it.
    // checker.ts:2172
    pub(crate) fn import_generic(&mut self, name: &str, exported: &Sym, offset: Offset) {
        if self.module_scope.has(name) {
            self.error(offset, &format!("'{name}' is already declared: a generic function's name is unique in its module"), None);
            return;
        }
        self.module_scope.set(name, exported.clone());
        self.record_definition(name, offset, None);
        self.replaces_builtin(name, offset);
    }

    // A generic of another module, in a module checked on its own: what the
    // import writes is all there is of it. Calls are checked against the
    // signature with their types filled in, as calls of the generic itself
    // would be; what its body requires of them is found out when the program
    // is checked.
    // checker.ts:2187
    pub(crate) fn import_signature(&mut self, name: &str, imported: &P<ImportFunc>) {
        let end = imported.span.end;
        let decl: P<FuncDecl> = Rc::new(FuncDecl {
            id: fresh_id(),
            span: imported.span,
            inline: false,
            ident: Some(Str::from(name)),
            ident_span: None,
            signature: imported.signature.clone(),
            body: FuncBody::Block(Rc::new(Block { id: fresh_id(), span: Span::new(end, end), stmts: Vec::new() })),
        });
        let valid = self.check_generic_decl(&decl);
        if self.module_scope.has(name) {
            self.error(imported.span.start, &format!("'{name}' is already declared: a generic function's name is unique in its module"), None);
            return;
        }
        let sym = Rc::new(Symbol::Generic(GenericSym { signature_only: true, ..GenericSym::new(decl, self.id, valid) }));
        self.module_scope.set(name, sym);
        self.record_definition(name, imported.span.start, None);
        self.replaces_builtin(name, imported.span.start);
    }

    // A generic type of another module, under its own name: applied here, its
    // body is resolved in the module that declares it, as a generic type of
    // this module's is. A type can be named anywhere in a module, so the
    // generic types it imports are known before any type is resolved.
    // checker.ts:2210
    pub(crate) fn import_type_func(&mut self, decl: &P<ImportDecl>, item: &P<ImportItem>, imported: &P<ImportTypeFunc>, dep_exports: Option<&Rc<IndexMap<Str, Sym>>>) {
        let name = &imported.ident;
        let at = item.span.start;
        if !is_source_import(&decl.module) {
            self.error(at, "a host import cannot have comptime parameters", None);
            return;
        }
        let Some(dep_exports) = dep_exports else {
            // Checked on its own, the module cannot know what the type is: it is
            // known by name, so that its uses say nothing, and the module is
            // checked as part of its program.
            if self.types_from_elsewhere.is_none() {
                self.types_from_elsewhere = Some(at);
            }
            self.unknown_type_func(imported, at);
            return;
        };
        // A failed import is the one error: the name is known, and its uses
        // say nothing more.
        let Some(exported) = dep_exports.get(&item.name).cloned() else {
            self.error(at, &format!("'{}' is not exported from '{}'", item.name, decl.module), None);
            self.unknown_type_func(imported, at);
            return;
        };
        if !matches!(&*exported, Symbol::TypeFunc(_)) {
            self.error(at, &format!("'{}' in '{}' is not a generic type", item.name, decl.module), None);
            self.unknown_type_func(imported, at);
            return;
        }
        if self.declared_second.contains(&imported.id) || self.module_scope.has(name) || self.pending_type_names.contains(name) {
            return;
        }
        self.module_scope.set(name, exported);
        self.record_definition(name, at, None);
    }

    // A generic type of which only the name is known: its uses say nothing.
    // checker.ts:2244
    pub(crate) fn unknown_type_func(&mut self, imported: &P<ImportTypeFunc>, at: Offset) {
        let name = &imported.ident;
        if self.module_scope.has(name) {
            return;
        }
        let decl: P<TypeFuncDecl> = Rc::new(TypeFuncDecl {
            id: fresh_id(),
            span: imported.span,
            ident: name.clone(),
            params: imported.params.clone(),
            body: Type::Ref(Rc::new(TypeRef { id: fresh_id(), span: imported.span, name: name.clone() })),
        });
        self.module_scope.set(name, Rc::new(Symbol::TypeFunc(TypeFuncSym::new(decl, self.id, false))));
        self.record_definition(name, at, None);
    }

    // The source module an import names, and what it exports, where the
    // program is checked; None for a host import and in a file checked
    // on its own.
    // checker.ts:2255
    pub(crate) fn exports_of(&mut self, decl: &P<ImportDecl>) -> Option<Rc<IndexMap<Str, Sym>>> {
        if !is_source_import(&decl.module) {
            return None;
        }
        let path = self.own_path()?;
        let module_exports = self.module_exports.as_ref()?;
        let found = module_exports.borrow().get(resolve_module_path(&decl.module, &path).as_str()).cloned();
        found
    }

    // checker.ts:2260
    pub(crate) fn collect_export(&mut self, decl: &P<ExportDecl>) {
        // The exported item will be collected when we process it
        match &decl.item {
            ExportItem::Func(item) => self.collect_func(item, false),
            ExportItem::Global(item) => self.collect_global(item),
            ExportItem::Memory(_) => self.collect_memory(decl.span.start),
            // Nothing to collect: a generic type is registered with the type names
            ExportItem::TypeFunc(_) => {}
        }
    }

    // A generic function's name is unique in its module: a declaration that
    // would take the name over is an error and is left out. (Functions that are
    // not generic share a name, see declareFunc; any other two declarations of
    // one name are refused by takenByAnother.)
    // checker.ts:2282
    pub(crate) fn taken_by_generic(&mut self, name: &str, offset: Offset) -> bool {
        if !self.module_scope.get(name).is_some_and(|sym| matches!(&*sym, Symbol::Generic(_))) {
            return false;
        }
        self.error(offset, &format!("'{name}' is already declared: a generic function's name is unique in its module"), None);
        self.contested.insert(Str::from(name));
        true
    }

    // Where an import's local name is written: after `func`
    // checker.ts:2322
    pub(crate) fn local_name_at(&mut self, decl: &P<ImportFunc>) -> Option<Offset> {
        let source = self.source_text()?;
        let ident = truthy(&decl.ident)?;
        let keyword = keywords_match(source_slice(&source, decl.span.start, 64), &["func"], false)?;
        let at = decl.span.start + keyword;
        if source[byte_offset(&source, at)..].starts_with(&**ident) {
            Some(at)
        } else {
            None
        }
    }

    // Each name the module declares at its top level is one thing (see
    // `top_level`).
    // `is_import`: the declaration is an import (in a test, its message says so)
    // checker.ts:2328
    pub(crate) fn taken_by_another(&mut self, name: &str, offset: Offset, kind: NameKind, in_test: bool, is_import: bool) -> bool {
        let Some(first) = self.top_level.get(name).copied() else {
            if !in_test {
                self.top_level.insert(Str::from(name), kind);
            }
            return false;
        };
        if first == NameKind::Func && kind == NameKind::Func {
            return false;
        }
        // An import of the module, a global's or, for a test's import of a
        // global, a function's: told with where its local name is
        let imported = if !in_test {
            None
        } else {
            self.imported_globals.get(name).copied().or_else(|| if is_import { self.imported_funcs.get(name).map(|f| f.at) } else { None })
        };
        if let Some(imported) = imported {
            let what = if is_import {
                "an import in a test cannot reuse the name of an import of the module"
            } else {
                "a function declared in a test cannot reuse the name of an import"
            };
            let first = self.first_declared(imported, None);
            self.error(offset, &format!("'{name}' is already declared: {what}{first}"), None);
            return true;
        }
        self.error(offset, &format!("'{name}' is already declared"), None);
        true
    }

    // checker.ts:2347
    pub(crate) fn collect_func(&mut self, decl: &P<FuncDecl>, in_test: bool) {
        if is_generic_decl(decl) {
            self.collect_generic(decl);
            return;
        }
        let Some(ident) = truthy(&decl.ident).cloned() else { return }; // Anonymous function
        let like = FuncLike::Func(decl.clone());
        if self.taken_by_generic(&ident, decl.span.start) || self.taken_by_another(&ident, decl.span.start, NameKind::Func, in_test, false) {
            if in_test {
                self.keep_own(&like, None);
            }
            return;
        }
        // A name several functions of the module share has its own message
        // (sharedByModule)
        let imported = if in_test && !self.shared(&ident) { self.imported_funcs.get(&ident).cloned() } else { None };
        if let Some(imported) = imported {
            let first = self.first_declared(imported.at, None);
            self.error(
                decl.span.start,
                &format!("'{ident}' is already declared: a function declared in a test cannot reuse the name of an import{first}"),
                None,
            );
            self.keep_own(&like, None);
            return;
        }
        for Said { at, message } in self.def_named_fields(decl) {
            self.error(at, &message, None);
        }
        let sig = self.resolve_signature(&decl.signature);
        self.declare_func(&like, &ident, &Symbol::new_func(sig, decl.inline), in_test, None);
    }

    // A test's function or import refused its name has a type of its own all
    // the same, which the editor shows at it (refusedOwn): the one it writes,
    // or the function of another module it imports, resolved without saying
    // again what is wrong with it (its body, checked, says that). It is kept
    // out of funcSyms, which holds what is declared.
    // checker.ts:2375
    pub(crate) fn keep_own(&mut self, decl: &FuncLike, exported: Option<&Sym>) {
        if is_generic_signature(decl.signature()) {
            return;
        }
        if let Some(exported) = exported {
            if let Symbol::Func(f) = &**exported {
                self.refused_own.insert(decl, Symbol::new_func(f.ty.get(), f.inline));
            }
            return;
        }
        let errors = self.errors.len();
        let reported = self.errors_reported;
        // What is said once is marked as said: a generic type's application
        // that fails (cached as nothing), its declaration found wrong (not
        // valid, its names checked), an unknown name in a length. The errors
        // are taken back, and so are the marks, for the next use (the
        // function's body, module code, a later test) to say them.
        struct Marks {
            sym: Sym,
            valid: bool,
            named: bool,
            cached: HashSet<Str>,
        }
        let mut type_funcs: Vec<Marks> = Vec::new();
        for (_, sym) in self.module_scope.entries() {
            if let Symbol::TypeFunc(t) = &*sym {
                type_funcs.push(Marks { sym: sym.clone(), valid: t.valid.get(), named: t.named.get(), cached: t.cache.borrow().keys().cloned().collect() });
            }
        }
        let unknown = self.unknown_in_types.clone();
        let ty = self.resolve_signature(decl.signature());
        let inline = matches!(decl, FuncLike::Func(d) if d.inline);
        self.refused_own.insert(decl, Symbol::new_func(ty, inline));
        if self.errors_reported > reported {
            for Marks { sym, valid, named, cached } in &type_funcs {
                let Symbol::TypeFunc(t) = &**sym else { continue };
                if *valid && !t.valid.get() {
                    t.valid.set(true);
                    t.named.set(*named);
                }
                let failed: Vec<Str> = t.cache.borrow().iter().filter(|(key, ty)| is_recovery(ty) && !cached.contains(*key)).map(|(key, _)| key.clone()).collect();
                for key in failed {
                    t.cache.borrow_mut().shift_remove(&key);
                }
            }
            self.unknown_in_types = unknown;
        }
        self.errors.truncate(errors);
        self.errors_reported = reported;
    }

    // A parameter and a named result are variables of the body, where a def's
    // name is read as the def (3.1): neither may take one, nor may a comptime
    // function parameter, which the body calls by its name. Said at the name,
    // as a let is (a comptime value parameter has its own message, and a type
    // parameter is a type's name).
    // checker.ts:2410
    pub(crate) fn def_named_fields(&mut self, decl: &P<FuncDecl>) -> Vec<Said> {
        let mut found: Vec<Said> = Vec::new();
        let sides: [(&Type, &str); 2] = [(&decl.signature.input, "a parameter"), (&decl.signature.output, "a named result")];
        for (ty, what) in sides {
            let Type::Composite(ty) = ty else { continue };
            for field in &ty.fields {
                if let Some(def) = self.def_named_field(field) {
                    found.push(Said {
                        at: field.ident_span.map_or(field.span.start, |span| span.start),
                        message: format!(
                            "'{}' is already declared: {what} cannot reuse the name of a def{}",
                            field.ident.as_deref().unwrap_or(""),
                            def.where_
                        ),
                    });
                }
            }
        }
        found
    }

    // The def whose name a parameter or a named result has, where it is seen
    // there (`sym`), and where its declaration is (`where`, as a message says it)
    // checker.ts:2425
    pub(crate) fn def_named_field(&mut self, field: &P<Field>) -> Option<DefNamedField> {
        let ident = truthy(&field.ident)?;
        if field.comptime && !self.names_func_type(&field.ty, &mut IndexSet::default()) {
            return None;
        }
        if let Some(sym) = self.lookup(ident) {
            if taken_name(&sym).as_deref() == Some("a def") {
                let where_ = self.declared_first(ident, &sym);
                return Some(DefNamedField { sym: Some(sym), where_ });
            }
        }
        // A def of the module declared after the function is not in scope
        // yet: it is found by its declaration.
        if !self.def_names.contains(ident) {
            return None;
        }
        let at = self.def_decls.get(ident).map_or(0, |d| d.span.start);
        Some(DefNamedField { sym: None, where_: self.first_declared(at, None) })
    }

    // Enters a function of the module, declared or imported, under its name.
    // Where a function of that name is there already and the two differ in
    // their parameter types, they share the name: the new one is known by a
    // name of its own, and a call says which is meant by its arguments. A
    // function a test declares replaces the module's of that name, as any
    // declaration replaces what is not a function.
    // `origin`: for a function imported from another source module, the module
    // and the name it is exported under. Importing one function twice is no
    // second function: the import is the same one again, as it always was.
    // checker.ts:2444
    pub(crate) fn declare_func(&mut self, decl: &FuncLike, name: &str, sym: &Sym, in_test: bool, origin: Option<&str>) {
        self.func_syms.insert(decl, sym.clone());
        if let Some(origin) = origin {
            if in_test {
                self.test_origins.insert(sym, Str::from(origin));
            }
        }
        if in_test && self.shared_by_module(name, decl.span().start) {
            // Its own test goes on calling it by the name, and says nothing more.
            self.current_scope.set(name, sym.clone());
            return;
        }
        let mut known = name.to_string();
        if !in_test && self.module_scope.get(name).is_some_and(|s| matches!(&*s, Symbol::Func(_))) {
            let members: Vec<Str> = self.overloads.get(name).cloned().unwrap_or_else(|| vec![Str::from(name)]);
            let again = origin.and_then(|origin| members.iter().find(|m| self.origins.get(*m).is_some_and(|o| **o == *origin)).cloned());
            if let Some(again) = again {
                // The first import's function is what the name is: the second's local
                // name is one more place of it, which the editor finds with its uses
                if *again != *name {
                    self.func_names.insert(decl, again.clone());
                }
                if let Some(first) = self.module_scope.get(&again) {
                    if matches!(&*first, Symbol::Func(_)) {
                        self.func_syms.insert(decl, first);
                    }
                }
                let at = match decl {
                    FuncLike::Import(decl) => self.local_name_at(decl),
                    FuncLike::Func(_) => None,
                };
                if let Some(at) = at {
                    self.record_reference(&again, at, false, None);
                    self.imported_again.insert(at);
                }
                return;
            }
            // A func symbol has its type
            let key = match sym.ty() {
                Some(ty) => params_key(&ty),
                None => String::new(),
            };
            let mut same: Option<Ty> = None;
            for member in &members {
                if let Some(ty) = self.func_type(member) {
                    if params_key(&ty) == key {
                        same = Some(ty);
                        break;
                    }
                }
            }
            if let Some(same) = same {
                self.error(decl.span().start, &format!("'{}' is already declared with parameters ({})", declared_name(name), params_text(&same)), None);
                self.repeated.insert(decl.id());
                return;
            }
            let scope = self.module_scope.clone();
            known = keyed_name(&format!("{name}:"), &key, "", &mut |taken: &str| scope.has(taken));
            let mut all = members;
            all.push(Str::from(known.as_str()));
            self.overloads.insert(Str::from(name), all);
            self.func_names.insert(decl, Str::from(known.as_str()));
        }
        if let Some(origin) = origin {
            if !in_test {
                self.origins.insert(Str::from(known.as_str()), Str::from(origin));
            }
        }
        self.module_scope.set(&known, sym.clone());
        // Record definition at function name offset (need to find it in span)
        // FuncDecl span starts at 'func' keyword, ident follows
        self.record_definition(&known, decl.span().start, None);
        self.replaces_builtin(name, decl.span().start);
    }

    // A function the module declares or imports with the name of a builtin is
    // what that name calls in the module: said once, where it is declared. A
    // variable of the name is no function, and calls of the name still reach
    // the builtin (reference 10).
    // checker.ts:2492
    pub(crate) fn replaces_builtin(&mut self, name: &str, offset: Offset) {
        if BUILTIN_NAMES.contains(&name) {
            self.warn(offset, &format!("'{name}' replaces the builtin {name} in this module"), None);
        }
    }

    // A test's function takes over the name of the module's function, for the
    // module's code as well. Where several functions share the name there is
    // no one function to stand in for: the module's own calls, and those of
    // its instances, would choose among other functions in a test build than
    // in the build that ships. Reports that, and says whether it did.
    // checker.ts:2501
    pub(crate) fn shared_by_module(&mut self, name: &str, offset: Offset) -> bool {
        if !self.shared(name) {
            return false;
        }
        // The name as written: an import that cannot be called is known with a
        // % first (callableName), and its name can hold a ':' of its own ("a:b")
        let written = name.strip_prefix('%').unwrap_or(name);
        self.error(offset, &format!("'{written}' is the name of several functions of the module: a function declared in a test cannot take it over"), None);
        true
    }

    // The type of the function known by this name. None where a global, a
    // def or a data declaration of the name came after and replaced it.
    // checker.ts:2512
    pub(crate) fn func_type(&mut self, known: &str) -> Option<Ty> {
        let sym = self.module_scope.get(known)?;
        match &*sym {
            Symbol::Func(f) => Some(f.ty.get()),
            _ => None,
        }
    }

    // A parameter type that names a type declared further down is known only
    // now: two functions of one name that were told apart by it may turn out to
    // take the same types.
    // checker.ts:2520
    pub(crate) fn check_overloads(&mut self) {
        let overloads: Vec<(Str, Vec<Str>)> = self.overloads.iter().map(|(name, members)| (name.clone(), members.clone())).collect();
        for (name, members) in overloads {
            let mut seen: IndexMap<String, Ty> = IndexMap::default();
            let mut distinct: Vec<Str> = Vec::new();
            for member in members {
                let Some(ty) = self.func_type(&member) else { continue };
                let key = params_key(&ty);
                let Some(same) = seen.get(&key).cloned() else {
                    seen.insert(key, ty);
                    distinct.push(member);
                    continue;
                };
                let at = self.symbol_def_offsets.get(&member).copied().unwrap_or(0);
                self.error(at, &format!("'{name}' is already declared with parameters ({})", params_text(&same)), None);
                let repeated: Vec<NodeId> = self.func_names.iter().filter(|(_, known)| ***known == *member).map(|(decl, _)| decl.id()).collect();
                self.repeated.extend(repeated);
            }
            self.overloads.insert(name, distinct);
        }
    }

    // Two exports of one name would be one name for two things, in the module
    // the host sees and for a module that imports by it.
    // checker.ts:2542
    pub(crate) fn check_export_names(&mut self, module: &Module) {
        let mut used: IndexSet<Str> = IndexSet::default();
        // Of several memory declarations the first is the module's memory.
        let memory: Option<NodeId> = module.decls.iter().find_map(|d| match d {
            Declaration::Memory(m) => Some(m.id),
            Declaration::Export(e) if matches!(e.item, ExportItem::Memory(_)) => Some(e.id),
            _ => None,
        });
        for decl in &module.decls {
            let Declaration::Export(decl) = decl else { continue };
            // The names the test build exports its tests under are the tests'. Only
            // a name written in quotes can begin so: a name of the module's has no
            // ':', and the parts of a global add to its name.
            if decl.name.starts_with(TEST_EXPORT_PREFIX) {
                self.error(
                    decl.span.start,
                    &format!("export name '{}' begins with '{TEST_EXPORT_PREFIX}', which the test build gives its tests: give it another name", decl.name),
                    None,
                );
            }
            match &decl.item {
                // A generic's export emits nothing, and its name is unique already.
                ExportItem::TypeFunc(_) => continue,
                ExportItem::Func(item) if is_generic_decl(item) => continue,
                ExportItem::Memory(_) if Some(decl.id) != memory => continue,
                // A declaration that repeats another is that error, and no export.
                ExportItem::Func(item) if self.repeated.contains(&item.id) => continue,
                _ => {}
            }
            if !used.contains(&decl.name) {
                used.insert(decl.name.clone());
                continue;
            }
            let mut example = format!("export \"{}_2\" memory", decl.name);
            match &decl.item {
                ExportItem::Func(item) => {
                    let first = match &item.signature.input {
                        Type::Composite(input) => input.fields.first().map(|f| &f.ty),
                        _ => None,
                    };
                    let hint: &str = match first {
                        Some(Type::Primitive(p)) => &p.name,
                        _ => "2",
                    };
                    example = format!("export \"{}_{hint}\" func {}(...)", decl.name, item.ident.as_deref().unwrap_or(""));
                }
                ExportItem::Global(item) => {
                    let name: &str = match &item.pattern {
                        Pattern::Ident(p) => &p.name,
                        _ => "...",
                    };
                    example = format!("export \"{}_2\" global {name}", decl.name);
                }
                _ => {}
            }
            self.error(decl.span.start, &format!("export name '{}' is used twice: give one an explicit name, as in {example}", decl.name), None);
        }
    }

    // Each test the test build runs is a function exported under a name of its
    // own (testsToRun): two of one name would be one export for two functions.
    // A name that is empty is no name a test is reported or exported by, and
    // a test without a name is not run (reference 12.3): such a test would
    // be left out with nothing said.
    // checker.ts:2581
    pub(crate) fn check_test_names(&mut self, module: &Module) {
        let mut found: Vec<(Offset, String)> = Vec::new();
        fn empty(test: &P<TestDecl>, found: &mut Vec<(Offset, String)>) {
            if test.name.as_deref() == Some("") {
                found.push((test.span.start, "a test's name is empty: give it one".to_string()));
            }
            for item in &test.children {
                if let TestItem::Test(test) = item {
                    empty(test, found);
                }
            }
        }
        for decl in &module.decls {
            if let Declaration::Test(test) = decl {
                empty(test, &mut found);
            }
        }
        let mut first: IndexMap<String, String> = IndexMap::default();
        for TestToRun { decl, export_name, title } in tests_to_run(&module.decls) {
            let Some(earlier) = first.get(&export_name) else {
                first.insert(export_name, title);
                continue;
            };
            found.push((
                decl.span.start,
                format!("tests \"{earlier}\" and \"{title}\" are both exported as '{export_name}' in the test build: give each test a name of its own"),
            ));
        }
        // Array.prototype.sort is stable
        found.sort_by(|a, b| a.0.cmp(&b.0));
        for (offset, message) in found {
            self.error(offset, &message, None);
        }
    }

    // checkCapitalisedNames' `declare`
    fn declare_capitalised(&mut self, first: &mut IndexMap<Str, Offset>, name: &Str, at: Offset, node: NodeId) {
        let Some(earlier) = first.get(name).copied() else {
            first.insert(name.clone(), at);
            return;
        };
        self.declared_second.insert(node);
        // Its uses are the first declaration's, and say nothing of the generic
        // type a name may be (contested).
        self.contested.insert(name.clone());
        let first_declared = self.first_declared(earlier, None);
        self.error(at, &format!("'{name}' is already declared{first_declared}"), None);
    }

    // Each name of the namespace of capitalised names (the module's types,
    // host types among them, enums, their variants, and generic types, declared
    // or imported) is declared once in its module. The declarations are taken
    // in source order, an enum's name before its variants, and one whose name
    // an earlier one has is refused where its name is written: the first
    // stands everywhere. A `type`, enum or generic type declared second is left
    // out, its body not checked. An enum one of whose variants is declared
    // second is kept whole, as its type's structure, but that variant's name is
    // the first declaration's.
    // checker.ts:2613
    pub(crate) fn check_capitalised_names(&mut self, module: &Module) {
        let mut first: IndexMap<Str, Offset> = IndexMap::default();
        for decl in &module.decls {
            // const item = decl.kind === 'ExportDecl' ? decl.item : decl
            let type_func = match decl {
                Declaration::TypeFunc(item) => Some(item),
                Declaration::Export(e) => match &e.item {
                    ExportItem::TypeFunc(item) => Some(item),
                    _ => None,
                },
                _ => None,
            };
            if let Declaration::Type(item) = decl {
                self.declare_capitalised(&mut first, &item.ident.name, item.ident.span.start, item.id);
            } else if let Some(item) = type_func {
                let at = self.name_at(item.span.start);
                self.declare_capitalised(&mut first, &item.ident, at, item.id);
            } else if let Declaration::Enum(item) = decl {
                self.declare_capitalised(&mut first, &item.ident, item.ident_span.start, item.id);
                // An enum left out declares nothing, its variants no more than the
                // rest: their names stay free for the module's other declarations.
                if self.declared_second.contains(&item.id) {
                    for v in &item.variants {
                        self.left_out_variants.insert(v.name.clone());
                    }
                    continue;
                }
                for v in &item.variants {
                    self.declare_capitalised(&mut first, &v.name, v.span.start, v.id);
                    if !self.variant_names.contains_key(&v.name) {
                        self.variant_names.insert(v.name.clone(), item.ident.clone());
                    }
                }
            } else if let Declaration::Import(item) = decl {
                for imported in &item.items {
                    if let ImportItemKind::TypeFunc(type_func) = &imported.item {
                        let at = self.name_at(type_func.span.start);
                        self.declare_capitalised(&mut first, &type_func.ident, at, type_func.id);
                    }
                }
            }
        }
    }

    // Where a declaration's name is written, past the keywords it starts with
    // (see firstDeclared)
    // checker.ts:2653
    pub(crate) fn name_at(&mut self, offset: Offset) -> Offset {
        let Some(source) = self.source_text() else { return offset };
        match keywords_match(source_slice(&source, offset, 64), DECL_KEYWORDS, true) {
            Some(keywords) if name_starts_at(&source, offset + keywords) => offset + keywords,
            _ => offset,
        }
    }

    // An enum: a type, under its name, whose values are its variants. Its
    // payloads are resolved as a struct's fields are; each variant's name is a
    // name of the module, for its values and constructors.
    // checker.ts:2662
    pub(crate) fn collect_enum_decl(&mut self, decl: &P<EnumDecl>) {
        let name = decl.ident.clone();
        if self.declared_second.contains(&decl.id) {
            return;
        }
        self.declaring_type = true;
        let mut variants: Vec<EnumVariantRT> = Vec::new();
        // TypeScript: try/finally; nothing is thrown here
        for v in &decl.variants {
            let fields = match &v.fields {
                Some(fields) => {
                    let mut resolved = Vec::with_capacity(fields.len());
                    for f in fields {
                        let ty = self.resolve_type(&f.ty);
                        resolved.push(self.declared_field(f, &ty));
                    }
                    Some(resolved)
                }
                None => None,
            };
            variants.push(EnumVariantRT {
                name: v.name.clone(),
                fields,
                at: Some(FieldPlace { file: self.file_path.clone().unwrap_or_else(|| Str::from("")), offset: v.span.start }),
            });
        }
        self.declaring_type = false;
        let enum_ty = enum_type(variants, Some(&name));
        let mut resolved = enum_ty.clone();
        // A payload's fields are a struct's: each name once.
        for v in &decl.variants {
            let mut seen: IndexSet<Str> = IndexSet::default();
            for f in v.fields.iter().flatten() {
                let Some(ident) = &f.ident else { continue };
                if seen.contains(ident) {
                    self.error(f.ident_span.map_or(f.span.start, |span| span.start), &format!("{}: field '{ident}' is declared twice", v.name), None);
                }
                seen.insert(ident.clone());
            }
        }
        // What a payload cannot hold yet, once every type it names is declared
        self.payload_checks.push(PayloadCheck { decl: decl.clone(), ty: enum_ty });
        if decl.variants.is_empty() {
            // Zero would be no value of it, and a match on it could not cover it.
            self.error(decl.ident_span.start, &format!("enum '{name}' has no variants"), None);
            resolved = recovery();
        }
        let refs: Vec<Ty> = self.forward_refs.get(&name).cloned().unwrap_or_default();
        if !is_recovery(&resolved) && !refs.is_empty() && contains_by_value(&resolved, &refs, &mut TySet::new()) {
            self.error(decl.span.start, &format!("type '{name}' contains itself: a type can only refer to itself through a pointer or a slice"), None);
            resolved = recovery();
        }
        self.module_scope.set(&name, Symbol::new_type(resolved.clone(), false));
        self.type_cache.insert(name.clone(), resolved.clone());
        self.record_definition(&name, decl.ident_span.start, None);
        self.type_declared_at.insert(name.clone(), decl.span.start);
        self.pending_type_names.shift_remove(&name);
        for r in &refs {
            if let ResolvedType::ForwardRef(r) = &**r {
                r.set_target(if is_recovery(&resolved) { recovery() } else { named(&name, resolved.clone()) });
            }
        }
        if !refs.is_empty() {
            self.types_grew = true;
        }
        // Its variants, but one whose name an earlier declaration has
        let value_type = if is_recovery(&resolved) { recovery() } else { named(&name, resolved.clone()) };
        let mut bound: Vec<Str> = Vec::new();
        for (index, v) in decl.variants.iter().enumerate() {
            if self.declared_second.contains(&v.id) {
                continue;
            }
            self.module_scope.set(&v.name, Symbol::new_variant(value_type.clone(), index));
            self.record_definition(&v.name, v.span.start, None);
            bound.push(v.name.clone());
        }
        self.enum_variants.insert(name.clone(), bound);
        self.limit_type_parts(&[name]);
    }

    // A payload holds no host reference (a slot holds numbers, and a plain one
    // has no zero) and no function value (none is compiled yet), by value at
    // any depth. Said at the field.
    // checker.ts:2728
    pub(crate) fn check_payloads(&mut self) {
        let checks = std::mem::take(&mut self.payload_checks);
        for PayloadCheck { decl, ty } in &checks {
            let Some(en) = ty.as_enum() else { continue };
            for (k, v) in decl.variants.iter().enumerate() {
                for (j, f) in v.fields.iter().flatten().enumerate() {
                    let Some(t) = en.variants.get(k).and_then(|variant| variant.fields.as_ref()).and_then(|fields| fields.get(j)).map(|field| field.ty.clone()) else {
                        continue;
                    };
                    let host = match host_in(&t) {
                        Some(host) => Some(host),
                        None => self.host_declared(&f.ty, &mut IndexSet::default()),
                    };
                    let func = held_in(&t, &|x: &ResolvedType| matches!(x, ResolvedType::Func(_)));
                    if let Some(host) = host {
                        self.error(f.span.start, &format!("an enum payload cannot hold a host reference yet: {}, in {}", type_to_string(&host), v.name), None);
                    } else if let Some(func) = func {
                        self.error(f.span.start, &format!("an enum payload cannot hold a function yet: {}, in {}", signature_text(&func), v.name), None);
                    }
                }
            }
        }
        self.payload_checks = Vec::new();
    }

    // checker.ts:2744
    pub(crate) fn collect_type_decl(&mut self, decl: &P<TypeDecl>) {
        let name = decl.ident.name.clone();
        // One declared second is refused (checkCapitalisedNames): the first
        // stands, and nothing of this one is checked.
        if self.declared_second.contains(&decl.id) {
            return;
        }
        // Types with @ prefix are unique/nominal, others are structural aliases
        let unique = name.starts_with('@');
        self.declaring_type = true;
        // `type Canvas = host` is a type of its own, named by its declaration,
        // and so is `type Canvas = (host)`: parentheses around a type only
        // group it (2.7).
        // TypeScript: try/finally; nothing is thrown here
        let mut resolved = if matches!(ungrouped_type(&decl.ty), Type::Host(_)) { host_ref(&name, None) } else { self.resolve_type(&decl.ty) };
        self.declaring_type = false;
        // A type that holds itself, not through a pointer or a slice, has no size.
        let refs: Vec<Ty> = self.forward_refs.get(&name).cloned().unwrap_or_default();
        if !refs.is_empty() && contains_by_value(&resolved, &refs, &mut TySet::new()) {
            self.error(decl.span.start, &format!("type '{name}' contains itself: a type can only refer to itself through a pointer or a slice"), None);
            resolved = recovery();
        }
        self.module_scope.set(&name, Symbol::new_type(resolved.clone(), unique));
        self.type_cache.insert(name.clone(), resolved.clone());
        self.record_definition(&name, decl.ident.span.start, None);
        self.type_declared_at.insert(name.clone(), decl.span.start);
        // Remove from pending since it's now defined
        self.pending_type_names.shift_remove(&name);
        // What named it before is now that type, also inside its own body
        for r in &refs {
            if let ResolvedType::ForwardRef(r) = &**r {
                r.set_target(if is_recovery(&resolved) { recovery() } else { named(&name, resolved.clone()) });
            }
        }
        // Those it completes may have grown with it: they are counted again
        // before a generic type is applied, which writes its arguments out, and
        // once all are declared. Counting them all at every type would take a
        // time that grows with the square of the number of types.
        if !refs.is_empty() {
            self.types_grew = true;
        }
        self.limit_type_parts(&[name]);
    }

    // Count the types of the module again, where some may have grown since
    // checker.ts:2784
    pub(crate) fn recount_grown_types(&mut self) {
        if !self.types_grew {
            return;
        }
        self.types_grew = false;
        let names: Vec<Str> = self.type_declared_at.keys().cloned().collect();
        self.limit_type_parts(&names);
    }

    // A type too large to write out (MAX_TYPE_PARTS) is the recovery type from
    // the moment it is, also where it was named before it was declared, so that
    // nothing writes it out. Some of a type can still be to come: what it is
    // made of so far is counted, and if that is too much the whole is. A type
    // made of one too large is too large.
    // checker.ts:2795
    pub(crate) fn limit_type_parts(&mut self, names: &[Str]) {
        let mut counted: TyMap<f64> = TyMap::new();
        let mut over: Vec<Str> = Vec::new();
        for name in names {
            let Some(sym) = self.module_scope.get(name) else { continue };
            let Symbol::Type { ty, .. } = &*sym else { continue };
            let ty = ty.get();
            if is_recovery(&ty) {
                continue;
            }
            let mut parts: Vec<Str> = Vec::new();
            type_names_in(&ty, &mut parts);
            if parts.iter().any(|part| self.too_large_types.contains_key(part)) || type_parts_known(&ty, Some(&mut counted), false, &mut self.table.parts_known.borrow_mut()) > MAX_TYPE_PARTS {
                over.push(name.clone());
            }
        }
        for name in over {
            let Some(sym) = self.module_scope.get(&name) else { continue };
            let Some(ty) = sym.ty() else { continue };
            self.too_large_types.insert(name.clone(), ty);
            self.module_scope.set(&name, sym.with_ty(recovery()));
            self.type_cache.insert(name.clone(), recovery());
            for r in self.forward_refs.get(&name).into_iter().flatten() {
                if let ResolvedType::ForwardRef(r) = &**r {
                    r.set_target(recovery());
                }
            }
            for variant in self.enum_variants.get(&name).cloned().unwrap_or_default() {
                if let Some(v) = self.module_scope.get(&variant) {
                    if matches!(&*v, Symbol::Variant { .. }) {
                        self.module_scope.set(&variant, v.with_ty(recovery()));
                    }
                }
            }
        }
    }

    // Once every type is declared: a type too large is an error where it is
    // declared. Types that hold such a type are too large as well, and are no
    // part of the mistake: each is said where a too large type is made of types
    // that are not.
    // checker.ts:2819
    pub(crate) fn report_too_large_types(&mut self) {
        let types: Vec<(Str, Ty)> = self.too_large_types.iter().map(|(name, ty)| (name.clone(), ty.clone())).collect();
        for (name, ty) in types {
            let mut parts: Vec<Str> = Vec::new();
            type_names_in(&ty, &mut parts);
            if !parts.iter().any(|part| *part != name && self.too_large_types.contains_key(part)) {
                let at = self.type_declared_at.get(&name).copied().unwrap_or(0);
                self.error(at, &too_large(&name), None);
            }
        }
    }

    // Resolve forward references in all collected types
    // checker.ts:2828
    pub(crate) fn resolve_forward_refs(&mut self) {
        // First pass: resolve type aliases
        for (name, sym) in self.module_scope.entries() {
            if let Symbol::Type { ty, .. } = &*sym {
                let resolved = self.resolve_forward_refs_in_type(&ty.get(), &mut TyMap::new());
                self.module_scope.set(&name, sym.with_ty(resolved.clone()));
                self.type_cache.insert(name, resolved);
            }
        }
        // Second pass: resolve forward refs in all other symbols (funcs, globals, etc.)
        for (_, sym) in self.module_scope.entries() {
            if matches!(&*sym, Symbol::Type { .. } | Symbol::Generic(_) | Symbol::TypeFunc(_)) {
                continue;
            }
            if let Some(ty) = sym.ty() {
                let resolved = self.resolve_forward_refs_in_type(&ty, &mut TyMap::new());
                sym.set_ty(resolved);
            }
        }
    }

    // Recursively replace forward references with actual types
    // Each part once: a part that the type holds in several places is resolved
    // once, so a type that names a type many times is resolved in a time of its
    // own size (see typeParts).
    // checker.ts:2849
    pub(crate) fn resolve_forward_refs_in_type(&mut self, t: &Ty, made: &mut TyMap<Ty>) -> Ty {
        if let Some(known) = made.get(t) {
            return known.clone();
        }
        let result = self.resolve_forward_refs_once(t, made);
        made.insert(t, result.clone());
        result
    }

    // checker.ts:2857
    pub(crate) fn resolve_forward_refs_once(&mut self, t: &Ty, made: &mut TyMap<Ty>) -> Ty {
        match &**t {
            ResolvedType::ForwardRef(r) => {
                // One that has its target is resolved, also where it refers to the
                // type it is in.
                if r.target().is_some() {
                    return t.clone();
                }
                if let Some(sym) = self.module_scope.get(&r.name) {
                    if let Symbol::Type { ty, .. } = &*sym {
                        // Return a named reference to the type (don't inline to avoid infinite recursion)
                        return named(&r.name, ty.get());
                    }
                }
                self.error(0, &format!("unresolved forward reference to type '{}' \u{2014} is it defined in this module?", r.name), None);
                primitive(PrimitiveName::I32, None)
            }

            ResolvedType::Pointer(p) => pointer(self.resolve_forward_refs_in_type(&p.pointee, made), p.boundary, p.mutable, p.optional),

            ResolvedType::Array(a) => array(self.resolve_forward_refs_in_type(&a.element, made), a.sizes.clone()),

            ResolvedType::Slice(s) => slice(self.resolve_forward_refs_in_type(&s.element, made), s.mutable, s.optional),

            ResolvedType::Tuple(tu) => {
                let mut fields = Vec::with_capacity(tu.fields.len());
                for f in &tu.fields {
                    fields.push(f.with_type(self.resolve_forward_refs_in_type(&f.ty, made)));
                }
                tuple(fields)
            }

            ResolvedType::Func(f) => {
                let mut params = Vec::with_capacity(f.params.len());
                for p in &f.params {
                    params.push(p.with_type(self.resolve_forward_refs_in_type(&p.ty, made)));
                }
                let mut returns = Vec::with_capacity(f.returns.len());
                for r in &f.returns {
                    returns.push(r.with_type(self.resolve_forward_refs_in_type(&r.ty, made)));
                }
                func(params, returns)
            }

            ResolvedType::Named(n) => named(&n.name, self.resolve_forward_refs_in_type(&n.ty, made)),

            // Primitives, void, comptime types don't contain nested types
            _ => t.clone(),
        }
    }

    // checker.ts:2899
    pub(crate) fn collect_def(&mut self, decl: &P<DefDecl>) {
        // Collected already, where a type named it before its turn
        if self.collected_defs.contains(&decl.id) {
            return;
        }
        self.collected_defs.insert(decl.id);
        if Rc::ptr_eq(&self.current_scope, &self.module_scope) && self.taken_by_generic(&decl.ident, decl.span.start) {
            return;
        }
        if Rc::ptr_eq(&self.current_scope, &self.module_scope) && self.taken_by_another(&decl.ident, decl.span.start, NameKind::Value, false, false) {
            return;
        }
        // Defs are comptime - infer type from literal value or use LHS type annotation
        let inferred_type = self.infer_expr(&decl.value);

        // If LHS type annotation is provided, use it; otherwise use inferred type
        let declared_type: Option<Ty> = match &decl.ty {
            Some(ty) => Some(self.resolve_type(ty)),
            None => None,
        };

        // Use span-based key for defs inside test blocks to avoid name collisions
        let def_key = if Rc::ptr_eq(&self.current_scope, &self.module_scope) { decl.ident.to_string() } else { format!("{}${}", decl.ident, decl.span.start) };

        // def is pure substitution — reject data literals that need memory
        let unannotated = match &decl.value {
            Expr::Annotation(a) => a.expr.clone(),
            other => other.clone(),
        };
        if self.is_data_literal_expr(&unannotated) {
            self.error(decl.span.start, &format!("def cannot contain array/string literals \u{2014} use 'data {} = ...' instead", decl.ident), None);
        }

        // Regular comptime value (int, float, bool). One of a float type is its
        // value in that type, as each use of it is, which the parser puts in as
        // (value):type: (7 / 2):f64 is 3.5, and (1 / 0):f64 infinity (3.1).
        let mut value = self.eval_comptime_expr(&decl.value, false);
        if let (Some(ty), Some(declared)) = (&decl.ty, &declared_type) {
            if is_float(&unwrap(declared)) && !is_float(&unwrap(&inferred_type)) {
                let annotated = Expr::Annotation(Rc::new(AnnotationExpr { id: fresh_id(), span: decl.value.span(), expr: decl.value.clone(), ty: ty.clone() }));
                self.attempt(None, |c| c.infer_expr(&annotated));
                value = self.eval_comptime_expr(&annotated, false).or(value);
            }
        }
        // A refused value (a type's name, a refused operator) has its error
        // already, and each use of the def is a refused value too.
        let refused = value.is_none() && ((is_recovery(&inferred_type) && !self.reads_run_time(&decl.value)) || self.refused_value(&decl.value));
        // A variant is no scalar: a def is one number or bool (3.1). That is its
        // one error, and each use of it is a refused value as well.
        let variant: Option<String> = if value.is_none() && !refused && matches!(&*unwrap(&inferred_type), ResolvedType::Enum(_)) { expr_text(&unannotated) } else { None };
        if refused || variant.is_some() {
            self.refused_defs.insert(decl.span.start, utf16_len(&decl.ident));
        }
        if value.is_none() && !refused {
            let message = match &variant {
                Some(variant) => {
                    format!("def value must be a number or a bool: {variant} is a value of the enum {}; use a global", type_to_string(&inferred_type))
                }
                None => "def value must be a compile-time constant".to_string(),
            };
            self.error(decl.span.start, &message, None);
        }
        // A refused def has no type of its own to show, whatever is written
        // (`def dv: u32 = Red` hovers as `def dv`), as its uses have none.
        let ty = if refused || variant.is_some() { recovery() } else { declared_type.unwrap_or(inferred_type) };
        let sym = Symbol::new_def(ty.clone(), value.unwrap_or(ComptimeValue::Int { value: BigInt::from(0) }), false);
        self.module_scope.set(&def_key, sym.clone());
        self.current_scope.set(&decl.ident, sym.clone());
        if let Some(def_ident_off) = self.find_ident_offset(decl.span.start, "def") {
            self.types.insert(type_key(def_ident_off, "IdentPattern"), ty);
        }
        self.record_declared(&decl.ident, decl.span.start, &sym);
    }

    // What collectData does for each way it declares the name
    fn declare_data(&mut self, decl: &P<DataDecl>, data_key: &str, ty: &Ty, shown: Ty, id: Offset, ident_off: Option<Offset>) {
        let sym = Symbol::new_def(ty.clone(), ComptimeValue::DataPtr { id }, false);
        self.module_scope.set(data_key, sym.clone());
        self.current_scope.set(&decl.ident, sym.clone());
        if let Some(at) = ident_off {
            self.types.insert(type_key(at, "IdentPattern"), shown);
        }
        self.record_declared(&decl.ident, decl.span.start, &sym);
    }

    // checker.ts:2955
    pub(crate) fn collect_data(&mut self, decl: &P<DataDecl>) {
        if Rc::ptr_eq(&self.current_scope, &self.module_scope) && self.taken_by_generic(&decl.ident, decl.span.start) {
            return;
        }
        if Rc::ptr_eq(&self.current_scope, &self.module_scope) && self.taken_by_another(&decl.ident, decl.span.start, NameKind::Value, false, false) {
            return;
        }
        // With a declared type the value is checked against it below: an array
        // literal's elements are not settled on a type of their own here.
        let inferred_type = if decl.ty.is_some() { self.infer_expr_inner(&decl.value, true) } else { self.infer_expr(&decl.value) };
        if decl.ty.is_some() {
            self.expr_types.insert(decl.value.id(), inferred_type.clone());
        }
        let declared_type: Option<Ty> = match &decl.ty {
            Some(ty) => Some(self.resolve_type(ty)),
            None => None,
        };

        // Use span-based key for data inside test blocks to avoid name collisions
        let data_key = if Rc::ptr_eq(&self.current_scope, &self.module_scope) { decl.ident.to_string() } else { format!("{}${}", decl.ident, decl.span.start) };

        // (x) is x: the literal laid out is the one inside the parentheses.
        let value = ungrouped(&decl.value);

        // A (ptr, len) pair is a slice already: there is no literal to lay out,
        // and so nothing for the name to point at. Single quotes are codepoints,
        // which no slice is, whatever their number.
        let literal = match &value {
            Expr::Annotation(a) => ungrouped(&a.expr),
            other => other.clone(),
        };
        let literal_type: Option<Ty> = match &declared_type {
            Some(declared) => Some(declared.clone()),
            None if matches!(value, Expr::Annotation(_)) => Some(inferred_type.clone()),
            None => None,
        };
        let codepoints = quoted_codepoints(&literal);
        if let (Some(codepoints), Some(literal_type)) = (&codepoints, &literal_type) {
            if wants_address(literal_type) {
                self.error(
                    literal.span().start,
                    &format!("cannot assign {} to {} \u{2014} {}", spell_codepoints(codepoints, '\''), type_to_string(literal_type), not_a_string(codepoints)),
                    None,
                );
                return;
            }
        }
        if let (Expr::Tuple(t), Some(literal_type)) = (&literal, &literal_type) {
            if t.elements.len() == 2 && matches!(&*unwrap(literal_type), ResolvedType::Slice(_)) {
                self.error(decl.span.start, "data value must be a literal to lay out: a (ptr, len) pair is a slice already", None);
                return;
            }
        }

        // A declared type that did not resolve (an unknown type, a length that
        // is a refused value) has its error: the data is declared all the same,
        // of that type, so its uses say nothing more. What is wrong whatever the
        // type is is still said: a (ptr, len) pair for a slice (above), a count
        // of elements that is not the array's, a literal with no `mut` for a
        // *mut or []mut; and its values are constants or not whatever it is.
        if let Some(declared) = &declared_type {
            if unresolved(declared) {
                let reported = self.errors.len();
                self.check_expr(&value, declared, None);
                if self.errors.len() == reported {
                    self.require_constants(&decl.ident, &value);
                }
                let sym = Symbol::new_def(declared.clone(), ComptimeValue::DataPtr { id: value.span().start }, false);
                self.module_scope.set(&data_key, sym.clone());
                self.current_scope.set(&decl.ident, sym.clone());
                if let Some(at) = self.find_ident_offset(decl.span.start, "data") {
                    self.types.insert(type_key(at, "IdentPattern"), declared.clone());
                }
                self.record_declared(&decl.ident, decl.span.start, &sym);
                return;
            }
        }

        // Check if literal has mut flag
        let is_mut = self.expr_has_mut(&value);
        let data_ident_off = self.find_ident_offset(decl.span.start, "data");

        // data ALWAYS produces a pointer. Reuse extractDataLiteral to get the array type.
        let data_literal = self.extract_data_literal(&value, &inferred_type, declared_type.as_ref());
        if let Some(data_literal) = data_literal {
            // Determine the pointer type with mutability
            let mut ptr_type = data_literal.ptr_type.clone();
            let shape = unwrap(&ptr_type);
            match &*shape {
                ResolvedType::Pointer(p) if is_mut => ptr_type = pointer(p.pointee.clone(), p.boundary, true, None),
                ResolvedType::Slice(s) if is_mut => ptr_type = slice(s.element.clone(), true, None),
                _ => {}
            }
            // Use checkExpr to propagate element types and register the data literal
            // checkExpr's data literal path handles pendingLiterals, dataId, and element checking
            let reported = self.errors.len();
            if matches!(&*unwrap(&ptr_type), ResolvedType::Pointer(_) | ResolvedType::Slice(_)) {
                self.check_expr(&data_literal.expr, &ptr_type, None);
            } else {
                // Rare case: bare array type — register manually
                let data_id = data_literal.expr.span().start;
                set_data_id(&data_literal.expr, data_id);
                self.add_literal(data_id, &data_literal.expr, &data_literal.indexed_type);
            }
            // Unless checking it found something wrong already, such as a row of a
            // table that isn't constant.
            if self.errors.len() == reported {
                self.require_constants(&decl.ident, &data_literal.expr);
            }
            let data_id = data_literal.expr.span().start;
            self.declare_data(decl, &data_key, &ptr_type, ptr_type.clone(), data_id, data_ident_off);
            return;
        }

        // For non-array data (scalars, tuples), still serialize to data section
        let ty = match &declared_type {
            Some(declared) => declared.clone(),
            None => self.concretize(&inferred_type),
        };
        let expr = match &value {
            Expr::Annotation(a) => ungrouped(&a.expr),
            other => other.clone(),
        };
        // A number negated is one number too: -z for a `def z: f32 = 0` is -0,
        // which the parser leaves to the checker to work out (3.2).
        let negated = matches!(&expr, Expr::Unary(u) if u.op == UnaryOp::Neg && matches!(u.operand, Expr::Annotation(_)) && is_number_literal(&u.operand));
        if matches!(expr, Expr::Literal(_) | Expr::Tuple(_)) || negated {
            // A number written with its type (0.1:f32, or a def's value put in
            // where its name is written) is laid out as that value: the f32
            // nearest it, widened in an f64. It is the block of this data: one
            // def's value used for two is two blocks, each of its own type.
            let laid_out = if matches!(value, Expr::Annotation(_)) && (matches!(expr, Expr::Literal(_)) || negated) { value.clone() } else { expr.clone() };
            let data_id = laid_out.span().start;
            if let Expr::Literal(l) = &laid_out {
                l.data_id.set(Some(data_id));
            }
            // The value is checked against the type written, as any value is
            // (2.10): a number laid out by itself as one in an array is. (A tuple
            // given for a pointer is not, the known bug 3.2 names: the cell is
            // left 0.)
            let reported = self.errors.len();
            if let Some(declared) = &declared_type {
                if !(matches!(expr, Expr::Tuple(_)) && matches!(&*unwrap(declared), ResolvedType::Pointer(_))) {
                    self.check_expr(&value, declared, None);
                }
            }
            if self.errors.len() == reported {
                let arr_type = array(ty.clone(), Some(vec![ArraySize::Fixed(1.0)]));
                self.add_literal(data_id, &laid_out, &arr_type);
                self.require_constants(&decl.ident, &laid_out);
            }
            let sym_type = pointer(ty.clone(), false, is_mut, None);
            self.declare_data(decl, &data_key, &sym_type, pointer(ty, false, is_mut, None), data_id, data_ident_off);
            return;
        }

        // A literal whose type has the error says nothing more, and a refused
        // value (`data dk = -true`) neither: the data is declared all the same,
        // refused, so its uses say nothing more either. With a type written, it
        // is of the type that says (`data dk: u32 = -true` is a *u32), whatever
        // the value: a pointer or a slice written is the name's own type.
        if !unresolved(&inferred_type) {
            self.error(decl.span.start, "data value must be a literal (array, string, tuple, or scalar)", None);
            return;
        }
        let refused_type = match &declared_type {
            None => recovery(),
            Some(declared) if matches!(&*unwrap(declared), ResolvedType::Pointer(_) | ResolvedType::Slice(_)) => declared.clone(),
            Some(declared) => pointer(declared.clone(), false, is_mut, None),
        };
        self.declare_data(decl, &data_key, &refused_type, refused_type.clone(), value.span().start, data_ident_off);
    }

    // `data` is laid out when the program is compiled, and no code of the
    // program fills it in: each value in it has to be known by then.
    // checker.ts:3110
    pub(crate) fn require_constants(&mut self, name: &str, literal: &Expr) {
        let mut leaves = Vec::new();
        self.literal_leaves(literal, &mut leaves);
        for leaf in leaves {
            // A refused value (a type's name, a refused operator) has its error
            if self.refused_value(&leaf) {
                continue;
            }
            if self.eval_comptime_expr(&leaf, true).is_none() {
                self.error(leaf.span().start, &format!("data '{name}' is laid out at compile time: its values must be constants"), None);
            }
        }
    }

    // Extract a data section literal from an expression if applicable
    // Returns the literal expression, its array type, and the pointer type
    // checker.ts:3122
    pub(crate) fn extract_data_literal(&mut self, expr: &Expr, inferred_type: &Ty, declared_type: Option<&Ty>) -> Option<DataLiteral> {
        // Handle annotation on RHS: [0;12]:*[_]u32 or [1,2,3]:[]u8. A name for
        // a pointer, a slice or an array is the type it names (2.11).
        if let Expr::Annotation(a) = expr {
            let inner_expr = ungrouped(&a.expr);
            let annotated = unwrap(inferred_type);
            if self.is_data_literal_expr(&inner_expr) {
                if let ResolvedType::Pointer(p) = &*annotated {
                    let pointee = unwrap(&p.pointee);
                    if matches!(&*pointee, ResolvedType::Array(_)) {
                        return Some(DataLiteral { expr: inner_expr, indexed_type: pointee, ptr_type: inferred_type.clone() });
                    }
                }
                if let ResolvedType::Slice(s) = &*annotated {
                    if let LiteralSize::Fixed(lit_size) = self.get_literal_size(&inner_expr) {
                        let arr_type = array(s.element.clone(), Some(vec![ArraySize::Fixed(lit_size)]));
                        return Some(DataLiteral { expr: inner_expr, indexed_type: arr_type.clone(), ptr_type: pointer(arr_type, None, None, None) });
                    }
                }
                if matches!(&*annotated, ResolvedType::Array(_)) {
                    return Some(DataLiteral { expr: inner_expr, indexed_type: annotated.clone(), ptr_type: pointer(annotated, None, None, None) });
                }
            }
        }

        // Handle type annotation on LHS: def x:*[_]u32 = [0;12]
        // The expr is a bare literal and declaredType is the pointer type
        if let Some(declared_type) = declared_type {
            if self.is_data_literal_expr(expr) {
                // The type a name stands for (2.11); the data is still of the name.
                let declared = unwrap(declared_type);
                let pointee = match &*declared {
                    ResolvedType::Pointer(p) => Some(unwrap(&p.pointee)),
                    _ => None,
                };
                // Handle explicit pointer type *[_]u32
                if let Some(ResolvedType::Array(pointee)) = pointee.as_deref() {
                    // If sizes includes '_' (inferred), fill it in from literal
                    let sizes = sizes_with(&pointee.sizes, || self.get_literal_size(expr));
                    let array_type = array(pointee.element.clone(), sizes);
                    return Some(DataLiteral { expr: expr.clone(), indexed_type: array_type, ptr_type: declared_type.clone() });
                }
                // Handle array type [N]T - reserves memory, type stays as array
                if let ResolvedType::Array(declared) = &*declared {
                    let sizes = sizes_with(&declared.sizes, || self.get_literal_size(expr));
                    let array_type = array(declared.element.clone(), sizes);
                    return Some(DataLiteral { expr: expr.clone(), indexed_type: array_type.clone(), ptr_type: array_type });
                }
                // Handle slice type []T - array literal coerces to slice
                if let ResolvedType::Slice(declared) = &*declared {
                    let sizes = match self.get_literal_size(expr) {
                        LiteralSize::Fixed(n) => vec![ArraySize::Fixed(n)],
                        LiteralSize::Inferred => vec![ArraySize::Inferred],
                    };
                    let array_type = array(declared.element.clone(), Some(sizes));
                    return Some(DataLiteral {
                        expr: expr.clone(),
                        indexed_type: array_type,
                        ptr_type: declared_type.clone(), // slice type
                    });
                }
            }
        }

        // Handle bare data literals without type annotation: def x = [0;12] or def x = [0:u32;12]
        // These become pointers to array types: *[N]T
        if declared_type.is_none() && self.is_data_literal_expr(expr) {
            // Handle when inferred type is already a pointer (from inferRepeat/array())
            if let ResolvedType::Pointer(p) = &**inferred_type {
                if let ResolvedType::Array(array_type) = &*p.pointee {
                    // Get concrete size from literal if inferred
                    let sizes = sizes_with(&array_type.sizes, || self.get_literal_size(expr));
                    let concrete_array = array(array_type.element.clone(), sizes);
                    return Some(DataLiteral { expr: expr.clone(), indexed_type: concrete_array.clone(), ptr_type: pointer(concrete_array, None, None, None) });
                }
            }

            // Handle when inferred type is comptime_array (from inferRepeat)
            if let ResolvedType::ComptimeArray(inferred) = &**inferred_type {
                let array_type = array(inferred.element.clone(), Some(vec![ArraySize::Fixed(inferred.count)]));
                return Some(DataLiteral { expr: expr.clone(), indexed_type: array_type.clone(), ptr_type: pointer(array_type, None, None, None) });
            }

            // Handle when inferred type is array (from inferArray/comptimeArray)
            if let ResolvedType::Array(inferred) = &**inferred_type {
                // Get concrete size from literal if inferred
                let sizes = sizes_with(&inferred.sizes, || self.get_literal_size(expr));
                let array_type = array(inferred.element.clone(), sizes);
                return Some(DataLiteral { expr: expr.clone(), indexed_type: array_type.clone(), ptr_type: pointer(array_type, None, None, None) });
            }
        }

        None
    }

    // Check that an assignment target is mutable (for pointer writes)
    // Mutability is fine-grained: writing through a const outer pointer is OK
    // if the inner type at the write point is mutable.
    // checker.ts:3280
    pub(crate) fn check_mutability(&mut self, target: &LValue, offset: Offset) {
        // Find the deepest pointer/slice in the lvalue chain and check its mutability
        if let Some(write_type) = self.find_write_pointer_type(target) {
            let u = unwrap(&write_type);
            if matches!(&*u, ResolvedType::Pointer(p) if !p.mutable) {
                self.error(offset, "cannot write through const pointer \u{2014} use *mut for mutable access", None);
            }
            if matches!(&*u, ResolvedType::Slice(s) if !s.mutable) {
                self.error(offset, "cannot write through const slice \u{2014} use []mut for mutable access", None);
            }
        }
    }

    // Walk an lvalue to find the pointer/slice type that gates the write.
    // For `arr[i] = x`, it's arr's type.
    // For `arr[i].field = x`, it's the element type of arr (the inner pointer/slice).
    // For `p.* = x`, it's p's type.
    // checker.ts:3298
    pub(crate) fn find_write_pointer_type(&mut self, target: &LValue) -> Option<Ty> {
        match target {
            LValue::Expr(target) => self.write_pointer_type_of(target),
            // A pattern is none of the kinds below
            LValue::Pattern(_) => None,
        }
    }

    // findWritePointerType, of the expression a target is (`AST.LValue | AST.Expr`)
    fn write_pointer_type_of(&mut self, target: &Expr) -> Option<Ty> {
        match target {
            // Parentheses: (p.*).x = v
            Expr::Group(g) => self.write_pointer_type_of(&g.expr),
            Expr::Tuple(t) if t.elements.len() == 1 && t.elements[0].value.is_some() => {
                let value = t.elements[0].value.clone()?;
                self.write_pointer_type_of(&value)
            }
            // Direct index: arr[i] = x — the write goes through arr's pointer
            Expr::Index(i) => {
                let obj_type = self.infer_expr(&i.object);
                // An element of a fixed array is part of whatever holds the array.
                let u = unwrap(&obj_type);
                if matches!(&*u, ResolvedType::Array(a) if is_value_array(a)) {
                    return self.write_pointer_type_of(&i.object);
                }
                Some(obj_type)
            }
            Expr::Member(m) => match &m.member {
                // Deref: p.* = x — the write goes through p
                // Type pun: p.u32 = x — the write goes through p
                MemberAccess::Deref | MemberAccess::Type { .. } => Some(self.infer_expr(&m.object)),
                // Field access: obj.field = x — modifying a field of the element struct
                // requires the container holding that struct to be mutable.
                // arr[i].field = x → check arr's mutability (we're modifying arr's element)
                // BUT: arr[i].field[j] = x → check field's type mutability (writing through a pointer in the field)
                // p.field = x with p a pointer to a struct writes through p. A field of a
                // struct that is itself a field (arr[i].b.c = x) goes through whatever
                // holds the outermost struct; one in a variable needs no pointer at all.
                MemberAccess::Field { .. } | MemberAccess::Index { .. } => {
                    let obj_type = self.infer_expr(&m.object);
                    if matches!(&*unwrap(&obj_type), ResolvedType::Pointer(_)) {
                        return Some(obj_type);
                    }
                    self.write_pointer_type_of(&m.object)
                }
            },
            _ => None,
        }
    }

    // Check if an expression (or its inner literal) has the mut flag
    // checker.ts:3337
    pub(crate) fn expr_has_mut(&mut self, expr: &Expr) -> bool {
        match expr {
            Expr::Annotation(a) => self.expr_has_mut(&a.expr),
            Expr::Array(e) => e.mutable.get(),
            Expr::Repeat(e) => e.mutable.get(),
            Expr::Literal(e) => e.mutable.get(),
            Expr::Tuple(e) => e.mutable.get(),
            _ => false,
        }
    }

    // What a literal laid out in memory for `expected` holds: its elements,
    // the literals it lays out apart, its count.
    // checker.ts:3348
    pub(crate) fn check_data_literal_parts(&mut self, expr: &Expr, expected: &Ty, arr_type: &Ty, prefix: &str) {
        // A name for a pointer or a slice is the type it names (see checkExpr).
        let shape = unwrap(expected);
        let pointee: Option<Ty> = match &*shape {
            ResolvedType::Pointer(p) => Some(unwrap(&p.pointee)),
            _ => None,
        };
        let pointee_array: Option<Ty> = pointee.filter(|p| matches!(&**p, ResolvedType::Array(_)));
        let is_slice = matches!(&*shape, ResolvedType::Slice(_));
        let is_pointer = matches!(&*shape, ResolvedType::Pointer(_));
        self.add_literal(expr.span().start, expr, arr_type);
        set_data_id(expr, expr.span().start);
        if !matches!(expr, Expr::Array(_)) {
            self.check_string_elements(expr, expected, None, prefix, false);
        }
        // Propagate element type into array elements
        if let Expr::Array(array_expr) = expr {
            let inner_type: Option<Ty> = match (&*shape, &pointee_array) {
                (ResolvedType::Slice(s), _) => Some(s.element.clone()),
                (_, Some(pointee)) => Some(self.peel_array_size(pointee)),
                _ => None,
            };
            if let Some(inner_type) = inner_type {
                // A tuple that is a struct element is checked field by field, like
                // any struct value: its literals take their fields' types. One that
                // is a slice element is its (ptr, len), checked as any slice value.
                let inner = unwrap(&inner_type).kind();
                // A string among the numbers of a *[N]T is its bytes only where a
                // number is one byte, as among a slice's.
                let counted: Option<Ty> = if is_slice {
                    counted_element(&inner_type)
                } else if inner == "primitive" {
                    Some(inner_type.clone())
                } else {
                    None
                };
                for elem in &array_expr.elements {
                    // A tuple is never laid out apart behind a pointer element: as
                    // for a field or a let, (1, 2) is not a *Pt.
                    let as_value = matches!(elem, Expr::Tuple(_)) && (inner == "tuple" || inner == "pointer" || (inner == "slice" && grouped_expr(elem).is_none()));
                    // (x) is x: a value in parentheses is checked as that value, and
                    // only a literal is laid out as one.
                    let literal = ungrouped(elem);
                    // A tuple is not an array, so it is no row of a table and no
                    // element of a slice of arrays: ['abc', 'xyz'] for a *[2][3]u8 is
                    // codepoints, where ["abc", "xyz"] is the bytes.
                    if matches!(literal, Expr::Tuple(_)) && matches!(&*unwrap(&inner_type), ResolvedType::Array(_)) {
                        let codepoints = quoted_codepoints(&literal);
                        if codepoints.is_some() {
                            self.literal_mistakes += 1;
                        }
                        let message = match &codepoints {
                            Some(codepoints) => format!(
                                "{prefix}cannot assign {} to {} \u{2014} {}",
                                spell_codepoints(codepoints, '\''),
                                type_to_string(&inner_type),
                                not_a_string(codepoints)
                            ),
                            None => {
                                let given = self.infer_expr(elem);
                                format!("{prefix}cannot assign {} to {}", type_to_string(&given), type_to_string(&inner_type))
                            }
                        };
                        self.error(elem.span().start, &message, None);
                        self.expr_types.insert(elem.id(), inner_type.clone());
                        continue;
                    }
                    if self.is_data_literal_expr(&literal) && !as_value {
                        let element = unwrap(&inner_type);
                        let mutable = match &*element {
                            ResolvedType::Pointer(p) => p.mutable,
                            ResolvedType::Slice(s) => s.mutable,
                            _ => false,
                        };
                        if mutable {
                            self.require_mut_literal(&literal, &inner_type, prefix);
                        }
                        // An array is no number: [[1, 2, 3], [4, 5, 6]] for a *[3]i32
                        // is arrays, not cells to lay out flat. (A slice's literal is
                        // joined, [[1, 2], [3]] as [1, 2, 3]; a string among bytes is
                        // its bytes, which checkStringElements sees to.)
                        let scalar = is_pointer && matches!(&*unwrap(&inner_type), ResolvedType::Primitive(_));
                        if scalar && matches!(literal, Expr::Array(_) | Expr::Repeat(_)) {
                            let given = self.infer_expr(elem);
                            self.error(elem.span().start, &format!("{prefix}cannot assign {} to {}", type_to_string(&given), type_to_string(&inner_type)), None);
                        }
                        self.validate_data_literal_range(elem, &inner_type);
                        self.check_string_elements(elem, &inner_type, counted.as_ref(), prefix, false);
                        self.expr_types.insert(elem.id(), inner_type.clone());
                    } else {
                        self.check_expr(elem, &inner_type, None);
                    }
                }
            }
        }
        // So is what a repeat repeats, as each of its copies.
        if let Expr::Repeat(repeat) = expr {
            let repeated = ungrouped(&repeat.value);
            if self.is_data_literal_expr(&repeated) {
                let inner_type: Option<Ty> = match (&*shape, &pointee_array) {
                    (ResolvedType::Slice(s), _) => Some(s.element.clone()),
                    (_, Some(pointee)) => Some(self.peel_array_size(pointee)),
                    _ => None,
                };
                if let Some(inner_type) = inner_type {
                    let element = unwrap(&inner_type);
                    let mutable = match &*element {
                        ResolvedType::Pointer(p) => p.mutable,
                        ResolvedType::Slice(s) => s.mutable,
                        _ => false,
                    };
                    if mutable {
                        self.require_mut_literal(&ungrouped(&repeat.value), &inner_type, prefix);
                    }
                }
            }
        }
        // What the literal holds: the elements of an array, or the value a
        // repeat repeats (`expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]`)
        let held: Option<Vec<Expr>> = match expr {
            Expr::Array(a) => Some(a.elements.clone()),
            Expr::Repeat(r) => Some(vec![r.value.clone()]),
            _ => None,
        };
        // The rows of a table are laid out apart from it, at compile time: a
        // row or a cell known only at run time has no place to be stored. A
        // framed or packed row is held as its pointer, which can be.
        let row = table_row(expected);
        let value_rows = row.as_ref().is_some_and(|row| row.as_pointer().and_then(|p| p.pointee.as_array()).is_some_and(is_value_array));
        if value_rows {
            for row in held.iter().flatten() {
                if !self.is_constant_initializer(row) {
                    self.error(row.span().start, &format!("a row of {} is laid out at compile time: its values must be constants", type_to_string(expected)), None);
                }
            }
        }
        if is_pointer || is_slice {
            self.check_literal_count(expr, expected, prefix);
        }
        // So are the literals among the elements of a slice of slices, or of a
        // pointer to framed arrays: codegen fills in an element that is known
        // only at run time, but not what is inside one of them.
        let arr = arr_type.as_array();
        let framings = arr.and_then(|a| a.sizes.as_ref()).map_or(0, |sizes| sizes.iter().filter(|s| matches!(s, ArraySize::Null | ArraySize::Prefix)).count());
        let of = arr.map(|a| unwrap(&a.element));
        let apart = table_row(expected).is_none()
            && framings <= 1
            && of.as_ref().is_some_and(|of| match &**of {
                ResolvedType::Slice(_) | ResolvedType::Array(_) => true,
                ResolvedType::Pointer(p) => matches!(&*unwrap(&p.pointee), ResolvedType::Array(_)),
                _ => false,
            });
        if apart {
            for element in held.iter().flatten() {
                let mut inner = ungrouped(element);
                loop {
                    let next = match &inner {
                        Expr::Annotation(a) => ungrouped(&a.expr),
                        _ => break,
                    };
                    inner = next;
                }
                if !matches!(inner, Expr::Array(_) | Expr::Repeat(_)) {
                    continue;
                }
                let mut leaves = Vec::new();
                self.literal_leaves(&inner, &mut leaves);
                let mut unknown = false;
                for leaf in &leaves {
                    if self.eval_comptime_expr(leaf, true).is_none() {
                        unknown = true;
                        break;
                    }
                }
                if unknown {
                    self.error(
                        element.span().start,
                        &format!("an element of {} is laid out at compile time: its values must be constants", type_to_string(expected)),
                        None,
                    );
                }
            }
        }
    }

    // A literal is constant unless it is written with `mut`: where a mutable
    // pointer or slice is wanted, the error shows it written so. An attempt
    // (which function of a name a call means) takes the literal as it is meant:
    // the check of the call then names the keyword. The receiver of x.f() is
    // shown in parentheses, as `mut "ab".f()` would be mut of the call.
    // checker.ts:3469
    pub(crate) fn require_mut_literal(&mut self, expr: &Expr, expected: &Ty, prefix: &str) {
        if self.mut_literals > 0 || self.attempting > 0 || written_mut(expr) {
            return;
        }
        self.literal_mistakes += 1;
        let expr_types = &self.expr_types;
        let written = format!("mut {}", written_literal(expr, &mut |e: &Expr| expr_types.get(&e.id()).cloned()));
        let fix = if prefix == "receiver: " { format!("({written})") } else { written };
        self.error(expr.span().start, &format!("{prefix}a literal is constant: write `{fix}` for a {}", type_to_string(expected)), None);
    }
}
