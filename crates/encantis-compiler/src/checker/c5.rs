//! checker.ts lines 10390–12703: `infer_match` … `record_reference`. See `checker/mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use std::cell::{Cell, RefCell};
use crate::hash::HashSet;
use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;
use num_traits::{Signed, Zero};

use super::free::*;
use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;
use crate::utils::{bigint_to_number, byte_offset, utf16_len};

// === Helpers of this file ===

/// A name as a template string writes it: `null` where there is none
fn shown_ident(ident: &Option<Str>) -> &str {
    ident.as_deref().unwrap_or("null")
}

/// TypeScript `p.ident as string`
fn ident_of(ident: &Option<Str>) -> Str {
    ident.clone().unwrap_or_else(|| Str::from(""))
}

/// TypeScript `!!p.ident`: a name that is there and not empty
fn has_ident(ident: &Option<Str>) -> bool {
    ident.as_ref().is_some_and(|i| !i.is_empty())
}

/// TypeScript `/^[A-Z]/.test(name)`
fn starts_upper(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
}

/// TypeScript `/\s/.test(c)`
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// TypeScript `typeUses(node)`
fn uses_in(node: &AnyNode) -> Vec<TypeUse> {
    let mut found = Vec::new();
    type_uses(node, &mut found);
    found
}

/// TypeScript `signatureLengths(node)`
fn lengths_in(node: &AnyNode) -> Vec<Expr> {
    let mut found = Vec::new();
    signature_lengths(node, &mut found);
    found
}

/// TypeScript `unknownNames(expr)`
fn names_unknown(expr: &Expr) -> Vec<P<IdentExpr>> {
    let mut found = Vec::new();
    unknown_names(&AnyNode::from(expr), &mut found, None);
    found
}

/// TypeScript `canonicalKey(type)`: it throws for a type that is not
/// concrete, which nothing here catches
fn key_of(ty: &Ty) -> String {
    match canonical_key(ty) {
        Ok(key) => key,
        Err(message) => panic!("{message}"),
    }
}

/// `types.reduce((a, t) => Math.min(a + (t === RECOVERY ? 0 : typeRegisters(t, memo)), Number.MAX_SAFE_INTEGER), 0)`
fn count_registers(types: &[Ty], memo: &mut TyMap<f64>) -> f64 {
    let mut a = 0.0_f64;
    for t in types {
        a = (a + if is_recovery(t) { 0.0 } else { type_registers(t, Some(memo)) }).min(MAX_SAFE_INTEGER);
    }
    a
}

/// `a < b` on JavaScript strings: by UTF-16 code units
fn js_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The marks a look left on a literal, put back as they were (`untraced`)
fn restore_marks(node: &Expr, marks: &LiteralMarks) {
    match node {
        Expr::Literal(n) => {
            n.mutable.set(marks.mutable);
            n.data_id.set(marks.data_id);
        }
        Expr::Array(n) => {
            n.mutable.set(marks.mutable);
            n.data_id.set(marks.data_id);
        }
        Expr::Repeat(n) => {
            n.mutable.set(marks.mutable);
            n.data_id.set(marks.data_id);
        }
        Expr::Tuple(n) => n.mutable.set(marks.mutable),
        _ => {}
    }
}

impl CheckContext {
    // checker.ts:10390
    pub(crate) fn infer_match(&mut self, expr: &P<MatchExpr>) -> Ty {
        let value_used = !self.statement_exprs.contains(&expr.id);
        let bindings = self.check_match_subject(expr);
        let mut branches: Vec<Branch> = Vec::with_capacity(expr.arms.len());
        for (i, arm) in expr.arms.iter().enumerate() {
            let branch = self.in_arm(arm, &bindings[i], |c| Branch { body: arm.body.clone(), ty: c.infer_body(&arm.body, value_used) });
            branches.push(branch);
        }
        self.unify_branches(&branches, value_used)
    }

    // checker.ts:10397
    pub(crate) fn infer_sizeof(&mut self, expr: &P<SizeofExpr>) -> Ty {
        let resolved_type = self.resolve_type(&expr.ty);
        // Codegen takes the operand from here: resolving the AST again, it would
        // not know what a type parameter was bound to.
        self.types.insert(type_key(expr.span.start, "SizeofType"), resolved_type.clone());
        let size = byte_size(&resolved_type);
        if host_in(&resolved_type).is_some() {
            self.never_in_memory(&resolved_type, expr.span.start, "take the size of");
        } else if size.is_none() {
            self.error(expr.span.start, "sizeof: cannot compute size of dynamically sized type", None);
        }
        // sizeof always returns u32 (natural size type for WebAssembly)
        primitive(PrimitiveName::U32, None)
    }

    // === Generics ===
    //
    // A function with a comptime parameter is a generic. Nothing of it is
    // resolved where it is declared. A call finds its comptime arguments, and
    // each distinct set of them gets an instance: a copy of the declaration with
    // the parameters replaced by their arguments, collected and checked as an
    // ordinary function of the module that declares the generic. The call is
    // recorded as a plain call of that instance.

    // checker.ts:10421
    pub(crate) fn collect_generic(&mut self, decl: &P<FuncDecl>) {
        let valid = self.check_generic_decl(decl);
        let Some(ident) = decl.ident.clone().filter(|i| !i.is_empty()) else { return };
        if self.module_scope.has(&ident) {
            self.error(decl.span.start, &format!("'{ident}' is already declared: a generic function's name is unique in its module"), None);
            return;
        }
        self.module_scope.set(&ident, Rc::new(Symbol::Generic(GenericSym::new(decl.clone(), self.id, valid))));
        self.record_definition(&ident, decl.span.start, None);
        self.replaces_builtin(&ident, decl.span.start);
    }

    // Whether a type as written is a function type: one written out, or a name
    // for one, a `type` or an applied generic type. A name is the type it names
    // here as anywhere, and this is asked while types are still unresolved.
    // checker.ts:10436
    pub(crate) fn names_func_type(&mut self, ty: &Type, seen: &mut IndexSet<Str>) -> bool {
        let name = match ty {
            Type::Func(_) => return true,
            Type::Ref(r) => r.name.clone(),
            Type::Apply(a) => a.name.clone(),
            _ => return false,
        };
        if seen.contains(&name) {
            return false;
        }
        seen.insert(name.clone());
        let sym = self.module_scope.get(&name);
        let body: Option<Type> = match ty {
            Type::Ref(_) => self.type_bodies.get(&name).cloned(),
            _ => match sym.as_deref() {
                Some(Symbol::TypeFunc(tf)) => Some(tf.decl.body.clone()),
                _ => None,
            },
        };
        match body {
            Some(body) => self.names_func_type(&body, seen),
            None => false,
        }
    }

    // Whether a type as written is an integer type, written out or named by a
    // `type`: what a comptime value parameter is declared with. Asked, as
    // namesFuncType is, while types are still unresolved.
    // checker.ts:10449
    pub(crate) fn names_integer_type(&mut self, ty: &Type, seen: &mut IndexSet<Str>) -> bool {
        if let Type::Primitive(p) = ty {
            return INTEGER_NAMES.contains(&&*p.name);
        }
        if let Type::Composite(_) = ty {
            let inner = ungrouped_type(ty);
            if inner.id() != ty.id() {
                return self.names_integer_type(&inner, seen);
            }
        }
        let Type::Ref(r) = ty else { return false };
        if seen.contains(&r.name) {
            return false;
        }
        seen.insert(r.name.clone());
        match self.type_bodies.get(&r.name).cloned() {
            Some(body) => self.names_integer_type(&body, seen),
            None => false,
        }
    }

    // Sorts the comptime parameters that are not types into functions and
    // numbers, and says what is wrong with one that is neither. A value
    // parameter is marked (VALUE_PARAMS) for every rule that counts or infers
    // comptime arguments. None when the parameter is fine.
    // checker.ts:10462
    pub(crate) fn comptime_param_problem(&mut self, p: &P<Field>, others: &[P<Field>]) -> Option<String> {
        let name = ident_of(&p.ident);
        if self.names_func_type(&p.ty, &mut IndexSet::default()) {
            if starts_upper(&name) {
                return Some(format!(
                    "a comptime function parameter's name starts with a lower-case letter: write 'comptime {}: {}'",
                    lower_first(&name),
                    type_text(&p.ty)
                ));
            }
            return None;
        }
        if !self.names_integer_type(&p.ty, &mut IndexSet::default()) {
            return Some(format!(
                "comptime parameter '{name}' is {}: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)",
                type_text(&p.ty)
            ));
        }
        mark_value_param(p);
        if starts_upper(&name) {
            return Some(format!("a value parameter's name starts with a lower-case letter: write 'comptime {}: {}'", lower_first(&name), type_text(&p.ty)));
        }
        if others.iter().any(|other| !Rc::ptr_eq(other, p) && other.ident.as_deref() == Some(&*name)) {
            return Some(format!("parameter '{name}' is declared twice"));
        }
        // The parser puts a def's value in for its name, so the body would never
        // read the parameter.
        if self.def_names.contains(&name) {
            return Some(format!("comptime parameter '{name}' has the name of a def declared in this module"));
        }
        None
    }

    // What a generic is checked for where it is declared. The rest of it waits
    // for an instance, where its types are known.
    // checker.ts:10482
    pub(crate) fn check_generic_decl(&mut self, decl: &P<FuncDecl>) -> bool {
        let mut valid = true;
        macro_rules! reject {
            ($offset:expr, $message:expr) => {{
                valid = false;
                let message: String = $message;
                self.error($offset, &message, None);
            }};
        }
        if !has_ident(&decl.ident) {
            reject!(decl.span.start, "a generic function needs a name".to_string());
        }
        for said in self.def_named_fields(decl) {
            reject!(said.at, said.message);
        }
        let params = generic_params(decl);
        let unnamed = params.iter().find(|p| !has_ident(&p.ident));
        if let Some(unnamed) = unnamed {
            reject!(unnamed.span.start, "a generic function's parameters need names".to_string());
        }
        let mut type_params: IndexSet<Str> = IndexSet::default();
        for p in &params {
            if !has_ident(&p.ident) {
                continue;
            }
            let ident = ident_of(&p.ident);
            let at = p.span.start;
            if !matches!(p.ty, Type::TypeType(_)) {
                // A comptime parameter of a function type is given a function, and
                // one of an integer type a number.
                if !p.comptime {
                    continue;
                }
                let problem = self.comptime_param_problem(p, &params);
                let results: Vec<P<Field>> = match &decl.signature.output {
                    Type::Composite(output) => output.fields.clone(),
                    _ => Vec::new(),
                };
                if let Some(problem) = problem.filter(|p| !p.is_empty()) {
                    reject!(at, problem);
                } else if is_value_param(p) {
                    // In the instance the name is the number, which a result of the
                    // name would have to be too.
                    let result = results.iter().find(|r| r.ident.as_deref() == Some(&*ident));
                    if let Some(result) = result {
                        reject!(result.span.start, format!("result '{ident}' has the name of the comptime value parameter '{ident}'"));
                    }
                } else if params.iter().any(|other| !Rc::ptr_eq(other, p) && other.ident.as_deref() == Some(&*ident)) {
                    // In the instance it is a function of that name, which the other
                    // parameter of the name would hide, or be hidden by.
                    reject!(at, format!("parameter '{ident}' is declared twice"));
                } else if BUILTIN_NAMES.contains(&&*ident) && has_ident(&decl.ident) {
                    // And so it is what a call of the name means in the body, in
                    // place of the builtin: said once, here, as for a declared one.
                    self.warn(at, &format!("'{ident}' replaces the builtin {ident} in the body of '{}'", shown_ident(&decl.ident)), None);
                }
            } else if !p.comptime {
                reject!(at, "a parameter of type 'type' must be comptime: write 'comptime T: type'".to_string());
            } else if !starts_upper(&ident) {
                reject!(at, "a type parameter's name starts with an upper-case letter: write 'comptime T: type'".to_string());
            } else if type_params.contains(&ident) {
                reject!(at, format!("type parameter '{ident}' is declared twice"));
            } else if self.is_type_name(&ident) {
                reject!(at, format!("type parameter '{ident}' has the name of a type declared in this module"));
            } else if self.variant_names.contains_key(&ident) {
                reject!(at, format!("type parameter '{ident}' has the name of a variant declared in this module"));
            } else {
                type_params.insert(ident);
            }
        }
        // A length or a bound in the signature that names nothing at all is the
        // one error: no call could find or give a number for it.
        let prev_names = self.signature_names.take();
        self.signature_names = Some(
            params
                .iter()
                .filter(|p| has_ident(&p.ident))
                .map(|p| (ident_of(&p.ident), if is_value_param(p) { SigName::Value } else { SigName::Param }))
                .collect(),
        );
        for length in lengths_in(&AnyNode::from(&decl.signature)) {
            let unknown = names_unknown(&length).into_iter().find(|n| {
                let known = params.iter().any(|p| p.ident.as_deref() == Some(&*n.name))
                    || self.def_names.contains(&n.name)
                    || self.value_names.contains(&n.name)
                    || self.lookup(&n.name).is_some();
                !known
            });
            if let Some(unknown) = unknown {
                let message = self.unknown_identifier(&unknown.name, true);
                reject!(unknown.span.start, message);
            }
        }
        self.signature_names = prev_names;
        // What the declaration says of generic types is checked here, by name
        // alone. An instance would say it once for each set of arguments, and an
        // inferred call that cannot find T through `v: *Vec(T, T)` would say
        // that it cannot, which is not the mistake.
        // A name a type parameter was refused for is still that parameter's here.
        let own: IndexSet<Str> = params.iter().filter(|p| matches!(p.ty, Type::TypeType(_)) && has_ident(&p.ident)).map(|p| ident_of(&p.ident)).collect();
        let used = uses_in(&AnyNode::List(vec![AnyNode::from(&decl.signature), AnyNode::from(&decl.body)]));
        for used in used {
            if own.contains(used.name()) {
                if matches!(used, TypeUse::Apply(_)) {
                    reject!(used.span().start, "a type parameter cannot be applied".to_string());
                }
                continue;
            }
            let problem = self.type_func_problem(&used);
            if let Some(problem) = problem.filter(|p| !p.is_empty()) {
                reject!(used.span().start, problem);
            }
        }
        valid
    }

    // checker.ts:10560
    pub(crate) fn is_type_name(&mut self, name: &str) -> bool {
        let sym = self.module_scope.get(name);
        matches!(sym.as_deref(), Some(Symbol::Type { .. } | Symbol::TypeFunc(_))) || self.pending_type_names.contains(name)
    }

    // === Generic types ===
    //
    // `func Vec(comptime T: type) -> type => (...)` is a function from types to
    // a type. Applying it, Vec(u32), resolves its body with the parameters
    // replaced by the arguments. Nothing new comes of that: the result is the
    // body's type under the name it was applied by, as a `type` alias is the
    // type it names. That is all "structural" takes.

    // checker.ts:10573
    pub(crate) fn collect_type_func(&mut self, decl: &P<TypeFuncDecl>) {
        // A type parameter is in no applied type: the body is resolved with the
        // argument in the place of every use. Where it is declared and used is
        // read off the declaration, as for a generic function's, for the editor
        // to find.
        let used = uses_in(&AnyNode::from(&decl.body));
        // A value parameter is used by name in the lengths, bounds and value
        // arguments of the body.
        let named: Vec<P<IdentExpr>> = lengths_in(&AnyNode::from(&decl.body)).iter().flat_map(names_unknown).collect();
        for param in &decl.params {
            let Some(ident_span) = param.ident_span else { continue };
            if !param.comptime {
                continue;
            }
            let declared = ident_span.start;
            let uses: Vec<Offset> = if is_type_param(param) {
                used.iter().filter(|t| Some(&**t.name()) == param.ident.as_deref()).map(|t| t.span().start).collect()
            } else {
                named.iter().filter(|n| Some(&*n.name) == param.ident.as_deref()).map(|n| n.span.start).collect()
            };
            for &use_ in &uses {
                self.symbol_refs.insert(use_, declared);
            }
            self.references.insert(declared, uses);
        }
        if self.declared_second.contains(&decl.id) || self.module_scope.has(&decl.ident) {
            return;
        }
        let sym: Sym = Rc::new(Symbol::TypeFunc(TypeFuncSym::new(decl.clone(), self.id, true)));
        self.module_scope.set(&decl.ident, sym.clone());
        self.type_funcs.push(sym);
        self.record_definition(&decl.ident, decl.span.start, None);
    }

    // A parameter of a generic type is a type or a number: comptime T: type,
    // comptime n: u32 (`kindOf` of checkTypeFuncs)
    fn type_func_param_kind(&mut self, p: &P<Field>) -> Option<&'static str> {
        if is_type_param(p) {
            return if starts_upper(p.ident.as_deref().unwrap_or("")) { Some("type") } else { None };
        }
        if p.comptime && has_ident(&p.ident) && self.names_integer_type(&p.ty, &mut IndexSet::default()) {
            Some("value")
        } else {
            None
        }
    }

    // The generic types on a round from `from` back to `sym` (`reaches` of
    // checkTypeFuncs)
    fn type_func_reaches(&mut self, sym: &Sym, from: &Sym, seen: &mut SymSet) -> Option<Vec<Sym>> {
        let Some(from_tf) = from.as_typefunc() else { return None };
        for applied in type_applications(&AnyNode::from(&from_tf.decl.body)) {
            let Some(next) = self.module_scope.get(&applied.name) else { continue };
            if next.as_typefunc().is_none() || seen.contains(&next) {
                continue;
            }
            if Rc::ptr_eq(&next, sym) {
                return Some(vec![from.clone()]);
            }
            seen.insert(&next);
            if let Some(rest) = self.type_func_reaches(sym, &next, seen) {
                let mut round = vec![from.clone()];
                round.extend(rest);
                return Some(round);
            }
        }
        None
    }

    // What a generic type is checked for where it is declared, once every type
    // name of the module is known: its parameters, and that applying it ends.
    // checker.ts:10600
    pub(crate) fn check_type_funcs(&mut self) {
        for sym in self.type_funcs.clone() {
            let Some(tf) = sym.as_typefunc() else { continue };
            let decl = tf.decl.clone();
            macro_rules! reject {
                ($offset:expr, $message:expr) => {{
                    tf.valid.set(false);
                    let message: String = $message;
                    self.error($offset, &message, None);
                }};
            }
            // A parameter is a type or a number: comptime T: type, comptime n: u32.
            let mut some_neither = false;
            if !decl.params.is_empty() {
                for p in &decl.params {
                    if self.type_func_param_kind(p).is_none() {
                        some_neither = true;
                        break;
                    }
                }
            }
            if decl.params.is_empty() || some_neither {
                reject!(
                    decl.span.start,
                    format!("generic type '{}' takes comptime type and integer parameters only, as (comptime n: u32, comptime T: type)", decl.ident)
                );
                continue;
            }
            let mut names: IndexSet<Str> = IndexSet::default();
            for p in &decl.params {
                let name = ident_of(&p.ident);
                if self.type_func_param_kind(p) == Some("value") {
                    let problem = self.comptime_param_problem(p, &decl.params);
                    if let Some(problem) = problem.filter(|p| !p.is_empty()) {
                        reject!(p.span.start, problem);
                    }
                } else if names.contains(&name) {
                    reject!(p.span.start, format!("type parameter '{name}' is declared twice"));
                } else if self.is_type_name(&name) {
                    reject!(p.span.start, format!("type parameter '{name}' has the name of a type declared in this module"));
                } else if self.variant_names.contains_key(&name) {
                    reject!(p.span.start, format!("type parameter '{name}' has the name of a variant declared in this module"));
                }
                names.insert(name);
            }
            let applied = type_applications(&AnyNode::from(&decl.body)).into_iter().find(|t| names.contains(&t.name));
            if let Some(applied) = applied {
                reject!(applied.span.start, "a type parameter cannot be applied".to_string());
            }
        }
        // A generic type may refer to itself, directly or through another, as
        // any type may: List(T) holding a ?*List(T) is List(T) again, which is
        // the type being resolved. A type function has no conditions, though, so
        // one that applies itself to a type its parameters are part of, List(*T),
        // would make a new type at every level and never come to an end.
        for sym in self.type_funcs.clone() {
            let Some(tf) = sym.as_typefunc() else { continue };
            if !tf.valid.get() {
                continue;
            }
            let Some(round) = self.type_func_reaches(&sym, &sym, &mut SymSet::new()) else { continue };
            // An argument that is a parameter, or has none in it, is one of finitely
            // many types: the round comes back to an application already made.
            let mut growing: Option<P<TypeApply>> = None;
            for member in &round {
                let Some(member_tf) = member.as_typefunc() else { continue };
                let params: Vec<Str> = member_tf.decl.params.iter().map(|p| ident_of(&p.ident)).collect();
                let grows = type_applications(&AnyNode::from(&member_tf.decl.body)).into_iter().find(|applied| {
                    let next = self.module_scope.get(&applied.name);
                    let is_sym = next.as_ref().is_some_and(|n| Rc::ptr_eq(n, &sym));
                    let on_round = next.as_ref().is_some_and(|n| n.as_typefunc().is_some() && round.iter().any(|r| Rc::ptr_eq(r, n)));
                    if !is_sym && !on_round {
                        return false;
                    }
                    applied.args.iter().any(|arg| {
                        !matches!(arg, TypeArg::Type(Type::Ref(_)))
                            && uses_in(&AnyNode::from(arg)).iter().any(|t| matches!(t, TypeUse::Ref(_)) && params.contains(t.name()))
                    })
                });
                if grows.is_some() {
                    growing = grows;
                    break;
                }
            }
            let Some(growing) = growing else { continue };
            self.error(
                growing.span.start,
                &format!(
                    "generic type '{}' refers to itself with a type argument that grows, {}: applying it would never end",
                    tf.decl.ident,
                    type_text(&Type::Apply(growing.clone()))
                ),
                None,
            );
            // One error for the whole round: the others on it are part of the same mistake.
            for member in &round {
                if let Some(member_tf) = member.as_typefunc() {
                    member_tf.valid.set(false);
                }
            }
        }
    }

    // What is wrong with the way a type names a generic type, if anything: a
    // generic type without its arguments, or an application of what is no
    // generic type, or with the wrong number of arguments. None also for a
    // generic type whose declaration has the error.
    // checker.ts:10672
    pub(crate) fn type_func_problem(&mut self, used: &TypeUse) -> Option<String> {
        let name = used.name().clone();
        let sym = self.module_scope.get(&name);
        let applied = match used {
            TypeUse::Ref(_) => {
                return match sym.as_deref() {
                    Some(Symbol::TypeFunc(tf)) if tf.valid.get() && !self.contested.contains(&name) => {
                        Some(format!("'{name}' is a generic type: write {}", type_func_form(&tf.decl)))
                    }
                    _ => None,
                };
            }
            TypeUse::Apply(applied) => applied,
        };
        let Some(Symbol::TypeFunc(tf)) = sym.as_deref() else {
            // A name declared twice is the first declaration's, which has the error:
            // whether it was meant as a generic type is not known.
            if self.contested.contains(&name) {
                return None;
            }
            if matches!(sym.as_deref(), Some(Symbol::Type { .. })) || self.pending_type_names.contains(&name) {
                return Some(format!("'{name}' is not a generic type"));
            }
            let similar = self.find_similar(&name, false);
            return Some(match similar.filter(|s| !s.is_empty()) {
                Some(similar) => format!("unknown generic type '{name}' \u{2014} did you mean '{similar}'?"),
                None => format!("unknown generic type '{name}'"),
            });
        };
        let params = tf.decl.params.len();
        if !tf.valid.get() || applied.args.len() == params {
            return None;
        }
        let kind = if tf.decl.params.iter().all(is_type_param) { "type argument" } else { "argument" };
        Some(format!("{name} expects {params} {kind}{}, got {}", if params == 1 { "" } else { "s" }, applied.args.len()))
    }

    // The arguments of a generic type as written, each resolved for its
    // parameter: a type, or for a value parameter its number in the
    // parameter's type. None, with the error reported, where one is neither.
    // checker.ts:10696
    pub(crate) fn type_func_args(&mut self, ty: &P<TypeApply>, params: &[P<Field>], owner: CtxId) -> Option<Vec<TypeFuncArg>> {
        let mut args: Vec<TypeFuncArg> = Vec::new();
        let mut ok = true;
        for (i, arg) in ty.args.iter().enumerate() {
            let param = params.get(i);
            let place = format!("argument {} of '{}'", i + 1, ty.name);
            if let Some(param) = param.filter(|p| !is_type_param(p)) {
                match self.type_func_value(arg, param, owner, &place) {
                    None => ok = false,
                    Some(value) => args.push(TypeFuncArg::Value(value)),
                }
                continue;
            }
            match arg {
                TypeArg::Value(_) => {
                    // A name of a value or a number, where a type is wanted
                    let message = match param {
                        Some(param) => format!("{place} must be a type: {} is a type parameter", shown_ident(&param.ident)),
                        None => format!("{place} must be a type"),
                    };
                    self.error(arg.span().start, &message, None);
                    ok = false;
                }
                TypeArg::Type(t) => args.push(TypeFuncArg::Type(self.resolve_type(t))),
            }
        }
        if ok {
            Some(args)
        } else {
            None
        }
    }

    // The number given to a value parameter of a generic type: a compile-time
    // constant that the parameter's type holds, as it is held there (~0 for a
    // u8 is 255).
    // checker.ts:10722
    pub(crate) fn type_func_value(&mut self, arg: &TypeArg, param: &P<Field>, owner: CtxId, place: &str) -> Option<BigInt> {
        let at = arg.span().start;
        let not_constant = format!("{place} must be a compile-time constant: {} is a comptime value parameter", shown_ident(&param.ident));
        // The value of a refused def has its one error, at the def, and a
        // variant of an enum left out the clash.
        let as_node = match arg {
            TypeArg::Value(v) => ExprOrType::Expr(ungrouped(&v.value)),
            TypeArg::Type(t) => ExprOrType::Type(t.clone()),
        };
        if self.refused_def_use(&as_node) {
            return None;
        }
        let left_out = match arg {
            TypeArg::Value(v) => self.names_left_out(&ExprOrType::Expr(v.value.clone())) && self.constant_besides_left_out(&v.value),
            TypeArg::Type(t) => self.names_left_out(&ExprOrType::Type(t.clone())),
        };
        if left_out {
            return None;
        }
        let TypeArg::Value(value_arg) = arg else {
            self.error(at, &not_constant, None);
            return None;
        };
        let given = value_arg.value.clone();
        // As in a length: a def declared further down is a number here too
        self.collect_defs_in(&given);
        self.infer_float_annotations(&given);
        let value = self.eval_comptime_expr(&given, false);
        let Some(value) = value else {
            let mut unknown: Option<P<IdentExpr>> = None;
            for name in names_unknown(&given) {
                if self.lookup(&name.name).is_none() && !self.is_left_out(&name.name) && !self.signature_names.as_ref().is_some_and(|s| s.contains_key(&name.name)) {
                    unknown = Some(name);
                    break;
                }
            }
            if let Some(unknown) = unknown {
                let message = self.unknown_identifier(&unknown.name, true);
                self.error(at, &message, None);
                return None;
            }
            if self.besides_left_out(&given, |c| c.divides_by_zero(&AnyNode::from(&given))) {
                self.error(at, &format!("{place} divides by zero"), None);
                return None;
            }
            // A refused value (a refused operator) has its one error. (A name of
            // the signature's, a parameter, is no value here.)
            let mut all_known = true;
            for name in names_unknown(&given) {
                if !(self.lookup(&name.name).is_some() || self.is_left_out(&name.name)) {
                    all_known = false;
                    break;
                }
            }
            if all_known {
                self.besides_left_out(&given, |c| c.infer_expr(&given));
                if self.refused_value(&given) {
                    return None;
                }
            }
            self.error(at, &not_constant, None);
            return None;
        };
        let wanted = self.with_ctx(owner, |o| o.resolve_type(&param.ty));
        let ComptimeValue::Int { value: int_value } = &value else {
            let what = match &value {
                ComptimeValue::Float { value, .. } => format!("float({})", js_number(*value)),
                ComptimeValue::Bool { .. } => "bool".to_string(),
                _ => "a value".to_string(),
            };
            self.error(at, &format!("{place}: cannot assign {what} to {}", type_to_string(&wanted)), None);
            return None;
        };
        // Checked as the argument of a generic function's value parameter is: a
        // typed constant by its type (4:u32 and sizeof(u64) are no u8), an
        // untyped one by its value, and given as its type holds it.
        let before = self.errors_reported;
        self.check_expr(&given, &wanted, Some(place));
        if self.errors_reported > before {
            return None;
        }
        let typed = self.eval_comptime_expr(&given, true).unwrap_or_else(|| value.clone());
        let held = constant_in(&typed, &wanted);
        match held {
            ComptimeValue::Int { value } => Some(value),
            _ => Some(int_value.clone()),
        }
    }

    // Vec(u32): the generic type's body with its parameters replaced by these
    // arguments, resolved in the module that declares it.
    // checker.ts:10764
    pub(crate) fn apply_type_func(&mut self, ty: &P<TypeApply>) -> Ty {
        let name = ty.name.clone();
        let at = ty.span.start;
        self.record_reference(&name, at, false, None);
        // Inside the body of an application that is cut short (below)
        if self.apply_depth > 0 && (self.apply_too_deep || self.apply_too_large || self.apply_failed) {
            return recovery();
        }
        let before = self.errors_reported;
        let problem = self.type_func_problem(&TypeUse::Apply(ty.clone())).filter(|p| !p.is_empty());
        let sym = self.module_scope.get(&name);
        if let Some(sym) = &sym {
            if let Symbol::TypeFunc(tf) = &**sym {
                if tf.valid.get() && !tf.named.get() {
                    self.with_ctx(tf.owner, |o| o.check_names_of(sym));
                }
            }
        }
        let typefunc: Option<Sym> = sym.filter(|s| matches!(&**s, Symbol::TypeFunc(tf) if tf.valid.get()));
        let args: Option<Vec<TypeFuncArg>> = match typefunc.as_deref() {
            Some(Symbol::TypeFunc(tf)) => self.type_func_args(ty, &tf.decl.params, tf.owner),
            _ => {
                let mut args = Vec::with_capacity(ty.args.len());
                for a in &ty.args {
                    args.push(match a {
                        TypeArg::Value(_) => TypeFuncArg::Value(BigInt::zero()),
                        TypeArg::Type(t) => TypeFuncArg::Type(self.resolve_type(t)),
                    });
                }
                Some(args)
            }
        };
        if let Some(problem) = &problem {
            self.error(at, problem, None);
        }
        // Where the generic type's declaration has the error, that is all.
        let typefunc_owner = typefunc.as_ref().and_then(|s| s.as_typefunc()).map(|tf| tf.owner);
        let (Some(typefunc), Some(args), None) = (typefunc, args, &problem) else {
            return self.application_failed(typefunc_owner);
        };
        let Symbol::TypeFunc(tf) = &*typefunc else { unreachable!("applyTypeFunc: a typefunc") };
        let params = tf.decl.params.clone();
        if self.errors_reported > before {
            return self.application_failed(Some(tf.owner));
        }
        let vague = args.iter().position(|a| matches!(a, TypeFuncArg::Type(t) if !has_own_type(t)));
        if let Some(vague) = vague {
            self.error(
                ty.args[vague].span().start,
                &format!("type argument {} of '{name}' must be a concrete type", shown_ident(&params[vague].ident)),
                None,
            );
            return recovery();
        }

        let owner = tf.owner;
        let arg_text = |a: &TypeFuncArg| match a {
            TypeFuncArg::Value(n) => n.to_string(),
            TypeFuncArg::Type(t) => type_to_string(t),
        };
        let shown = format!("{name}({})", args.iter().map(arg_text).collect::<Vec<_>>().join(", "));
        // While declarations are still being collected a type can hold a
        // reference to one declared further down. What is resolved then is not
        // kept: the same application resolves to the finished type later.
        let settled = self.with_ctx(owner, |o| o.pending_type_names.is_empty()) && self.pending_type_names.is_empty();
        // By what the arguments are and by how they were written: Vec(Meters) and
        // Vec(u32) are one type, and each reads as it was written.
        let key = format!(
            "{} {shown}",
            args.iter()
                .map(|a| match a {
                    TypeFuncArg::Value(n) => n.to_string(),
                    TypeFuncArg::Type(t) => key_of(t),
                })
                .collect::<Vec<_>>()
                .join("|")
        );
        let key = Str::from(key);
        let cached = if settled { tf.cached(&key) } else { None };
        if let Some(cached) = cached {
            return cached;
        }
        // The same application again, inside its own body: the type it makes,
        // which is what it is once the body is resolved.
        {
            let mut applying = tf.applying.borrow_mut();
            if let Some(applying) = applying.get_mut(&key) {
                let reference = forward_ref(&shown);
                applying.push(reference.clone());
                return reference;
            }
        }
        let own_failed = self.apply_failed;
        let owner_is_self = owner == self.id;
        let made_key = Str::from(format!("{name} {key}"));
        // Once one application has gone too deep, made the type too large or had
        // an error, the whole type is cut short and nothing else of it is
        // applied: a body that applies itself twice, T(n + 1) and T(n + 2), would
        // otherwise go too deep once for every path down the tree it makes, and
        // T(n * 2) and T(n * 2 + 1) would refuse 2^32 arguments.
        let early: Option<Ty> = self.with_ctx(owner, |o| {
            if o.apply_depth == 0 {
                o.apply_too_deep = false;
                o.apply_too_large = false;
                o.apply_failed = false;
                o.apply_made.clear();
            }
            // (`this.applyFailed`, read after the reset above where the owner
            // is this module)
            let this_failed = if owner_is_self { o.apply_failed } else { own_failed };
            if o.apply_too_deep || o.apply_too_large || o.apply_failed || this_failed {
                return Some(recovery());
            }
            if o.apply_depth >= MAX_APPLY_DEPTH {
                o.apply_too_deep = true;
                return Some(recovery());
            }
            if let Some(Some(made)) = o.apply_made.get(&made_key) {
                return Some(made.clone());
            }
            o.apply_made.insert(made_key.clone(), None);
            if o.apply_made.len() as f64 > MAX_TYPE_PARTS {
                o.apply_too_large = true;
                return Some(recovery());
            }
            None
        });
        if let Some(early) = early {
            return early;
        }
        let mut bound: IndexMap<Str, Ty> = IndexMap::default();
        for (i, p) in params.iter().enumerate() {
            let held = match &args[i] {
                TypeFuncArg::Value(n) => comptime_int(n.clone(), false),
                TypeFuncArg::Type(t) => t.clone(),
            };
            bound.insert(ident_of(&p.ident), held);
        }
        let body = clone_type(&tf.decl.body, 0, &mut bound_subst(&bound), None);
        self.with_ctx(owner, |o| o.apply_depth += 1);
        let from = self.uses_of(at);
        let pushed = Rc::new(Applying { shown: Str::from(&*shown), from });
        self.with_ctx(owner, |o| o.apply_stack.push(pushed));
        tf.applying.borrow_mut().insert(key.clone(), Vec::new());
        let (body_type, body_error, failed) = self.with_ctx(owner, |o| {
            let before_body = o.errors_reported;
            let outer_error = o.apply_error.take();
            let body_type = o.resolve_type(&body);
            // (Set by error() while the body was resolved)
            let body_error = o.apply_error.clone();
            o.apply_error = outer_error.or_else(|| body_error.clone());
            let refs = tf.applying.borrow_mut().shift_remove(&key);
            o.apply_stack.pop();
            o.apply_depth -= 1;
            let failed = o.errors_reported > before_body || o.apply_failed;
            if o.apply_depth == 0 {
                o.apply_failed = false;
            }
            ((body_type, refs.unwrap_or_default()), body_error, failed)
        });
        let (body_type, refs) = body_type;
        let resolved = named(&shown, body_type.clone());
        // Holding itself, not through a pointer or a slice, it has no size. That
        // is so whatever its arguments are: one error, where it is declared.
        if !refs.is_empty() && contains_by_value(&body_type, &refs, &mut TySet::new()) {
            for reference in &refs {
                if let Some(r) = reference.as_forward_ref() {
                    r.set_target(recovery());
                }
            }
            if tf.valid.get() {
                let decl_at = tf.decl.span.start;
                let message = format!("generic type '{name}' contains itself: a type can only refer to itself through a pointer or a slice");
                self.with_ctx(owner, |o| o.declaration_error(decl_at, &message));
            }
            tf.valid.set(false);
            return recovery();
        }
        for reference in &refs {
            if let Some(r) = reference.as_forward_ref() {
                r.set_target(resolved.clone());
            }
        }
        // Nothing of a type that was cut short is a type. The error is one, at
        // the application that was written: the declarations it went through are
        // each as they should be.
        if self.with_ctx(owner, |o| o.apply_too_deep) {
            let outermost = self.with_ctx(owner, |o| {
                if o.apply_depth == 0 {
                    o.apply_too_deep = false;
                    true
                } else {
                    false
                }
            });
            if outermost {
                self.error(at, &format!("generic types are nested more than {MAX_APPLY_DEPTH} deep in '{shown}'"), None);
            }
            return recovery();
        }
        // Applied to a type, a generic type can double it (D(T) = (a: T, b: T)),
        // and each application is a key made of its arguments written out.
        if self.with_ctx(owner, |o| o.apply_too_large) || type_parts_known(&resolved, None, false, &mut self.table.parts_known.borrow_mut()) > MAX_TYPE_PARTS {
            let outermost = self.with_ctx(owner, |o| {
                o.apply_too_large = o.apply_depth > 0;
                o.apply_depth == 0
            });
            if outermost {
                self.error(at, &too_large(&shown), None);
            }
            return recovery();
        }
        // A body with an error makes no type: what is made of it says nothing
        // more. The error was reported once, for the first use; another use of
        // the same application gets the same nothing.
        if failed {
            if settled {
                tf.cache.borrow_mut().insert(key.clone(), recovery());
            }
            // Another module that applied it is told too, at its use, as it is
            // of an instance it asked for (reportToRequesters)
            if owner != self.id {
                if let Some(body_error) = &body_error {
                    let (owner_path, owner_source) = self.with_ctx(owner, |o| (o.file_path.clone(), o.source.clone()));
                    let file: Option<String> = match owner_path.filter(|p| !p.is_empty()) {
                        Some(path) => Some(self.shown_file(&path)),
                        None => None,
                    };
                    let file = file.filter(|f| !f.is_empty());
                    let where_ = match (owner_source.filter(|s| !s.is_empty()), &file) {
                        (Some(source), Some(file)) => format!(" ({file}:{})", line_and_column(&source, body_error.offset)),
                        _ => String::new(),
                    };
                    self.error(at, &format!("{shown} cannot be applied: {}{where_}", in_file(&body_error.message, file.as_deref())), None);
                }
            }
            return self.application_failed(Some(owner));
        }
        if settled {
            tf.cache.borrow_mut().insert(key.clone(), resolved.clone());
        }
        // For the editor, each way it was applied, once: also an application
        // only a signature makes while declarations are collected, as it was
        // resolved then, until it is resolved again once they are. A number is
        // held as its int(N) type.
        let held: Vec<Ty> = args
            .iter()
            .map(|a| match a {
                TypeFuncArg::Value(n) => comptime_int(n.clone(), false),
                TypeFuncArg::Type(t) => t.clone(),
            })
            .collect();
        let decl = tf.decl.clone();
        let made = resolved.clone();
        self.with_ctx(owner, |o| {
            o.apply_made.insert(made_key.clone(), Some(made.clone()));
            let mut applied = o.applications.get(&decl).cloned().unwrap_or_default();
            let known = applied.iter().position(|a| *a.shown == *shown);
            let application = Application { shown: Str::from(&*shown), args: held, ty: made };
            match known {
                None => applied.push(application),
                Some(known) if settled => applied[known] = application,
                Some(_) => {}
            }
            o.applications.insert(&decl, applied);
        });
        resolved
    }

    // A name in the body of a generic type that names nothing is a mistake of
    // the declaration, said once, where it is, when the type is first applied:
    // each application would say it for its own arguments, and one nobody
    // applies is only parsed. Every type name a body can use is known by then.
    // checker.ts:10913
    pub(crate) fn check_names_of(&mut self, sym: &Sym) {
        let Some(tf) = sym.as_typefunc() else { return };
        tf.named.set(true);
        let decl = tf.decl.clone();
        let params: IndexMap<Str, SigName> =
            decl.params.iter().map(|p| (ident_of(&p.ident), if is_type_param(p) { SigName::Param } else { SigName::Value })).collect();
        for used in uses_in(&AnyNode::from(&decl.body)) {
            let TypeUse::Ref(used) = used else { continue };
            if params.contains_key(&used.name) || self.pending_type_names.contains(&used.name) {
                continue;
            }
            let known = self.module_scope.get(&used.name);
            if matches!(known.as_deref(), Some(Symbol::Type { .. } | Symbol::TypeFunc(_))) {
                continue;
            }
            let similar = self.find_similar(&used.name, false);
            let message = match similar.filter(|s| !s.is_empty()) {
                Some(similar) => format!("unknown type '{}' \u{2014} did you mean '{similar}'?", used.name),
                None => format!("unknown type '{}'", used.name),
            };
            tf.valid.set(false);
            self.declaration_error(used.span.start, &message);
        }
        let prev_names = self.signature_names.replace(params.clone());
        for length in lengths_in(&AnyNode::from(&decl.body)) {
            let unknown = names_unknown(&length).into_iter().find(|n| {
                !params.contains_key(&n.name) && !self.def_names.contains(&n.name) && !self.value_names.contains(&n.name) && self.lookup(&n.name).is_none()
            });
            if let Some(unknown) = unknown {
                let message = self.unknown_identifier(&unknown.name, true);
                tf.valid.set(false);
                self.declaration_error(unknown.span.start, &message);
            }
        }
        self.signature_names = prev_names;
    }

    // An application that had an error: RECOVERY, and where it is inside the
    // body of another, that one is cut short (see applyFailed).
    // checker.ts:10942
    pub(crate) fn application_failed(&mut self, owner: Option<CtxId>) -> Ty {
        if self.apply_depth > 0 {
            self.apply_failed = true;
        }
        if let Some(owner) = owner {
            self.with_ctx(owner, |o| {
                if o.apply_depth > 0 {
                    o.apply_failed = true;
                }
            });
        }
        recovery()
    }

    // The uses an application at `at` of this module's text is required from:
    // that one, and where it is in the body of another application or in an
    // instance, what that one was required from in turn.
    // checker.ts:10951
    pub(crate) fn uses_of(&mut self, at: Offset) -> Vec<UseIn> {
        let mut uses = vec![UseIn { offset: at % INSTANCE_STRIDE, in_: self.id }];
        if let Some(outer) = self.apply_stack.last() {
            uses.extend(outer.from.iter().copied());
            uses.truncate(MAX_NOTES);
            return uses;
        }
        let mut inst = self.instance_at(at);
        while let Some(i) = inst {
            if uses.len() >= MAX_NOTES {
                break;
            }
            let (requested_at, requested_in) = (i.requested_at, i.requested_in);
            uses.push(UseIn { offset: requested_at % INSTANCE_STRIDE, in_: requested_in });
            inst = self.with_ctx(requested_in, |c| c.instance_at(requested_at));
        }
        uses
    }

    /// `offset >= INSTANCE_STRIDE ? this.instances[Math.floor(offset / INSTANCE_STRIDE) - 1] : undefined`
    fn instance_at(&self, offset: Offset) -> Option<Inst> {
        let index = (offset / INSTANCE_STRIDE).checked_sub(1)?;
        self.instances.get(index as usize).cloned()
    }

    // An error of a declaration, said once whatever application found it
    // checker.ts:10965
    pub(crate) fn declaration_error(&mut self, offset: Offset, message: &str) {
        let stack = std::mem::take(&mut self.apply_stack);
        self.error(offset, message, None);
        self.apply_stack = stack;
    }

    // The body of a generic type as one application of it reads: the parameters
    // replaced by the types written for them, unresolved. This is how a
    // parameter `v: *Vec(T)` is laid over an argument to find T.
    // checker.ts:10978
    pub(crate) fn expand_type_apply(&mut self, applied: &P<TypeApply>) -> Option<Type> {
        let scope = self.table.expanded_in.borrow().get(&applied.id).copied().unwrap_or(self.id);
        let sym = self.with_ctx(scope, |s| s.module_scope.get(&applied.name))?;
        let Symbol::TypeFunc(tf) = &*sym else { return None };
        if !tf.valid.get() || applied.args.len() != tf.decl.params.len() {
            return None;
        }
        let mut args: IndexMap<Str, ExprOrType> = IndexMap::default();
        for (i, p) in tf.decl.params.iter().enumerate() {
            let arg = match &applied.args[i] {
                TypeArg::Value(v) => ExprOrType::Expr(v.value.clone()),
                TypeArg::Type(t) => ExprOrType::Type(t.clone()),
            };
            args.insert(ident_of(&p.ident), arg);
        }
        let mut put: HashSet<NodeId> = HashSet::default();
        let body = clone_type(&tf.decl.body, 0, &mut |param: &str| args.get(param).cloned(), Some(&mut put));
        if tf.owner != self.id {
            let mut inner = Vec::new();
            applications_outside(&AnyNode::from(&body), &put, &mut inner);
            let mut expanded_in = self.table.expanded_in.borrow_mut();
            for inner in inner {
                expanded_in.insert(inner.id, tf.owner);
            }
        }
        Some(body)
    }

    // `fail` of inferGenericCall: the error, if one is given, and the values
    // among the arguments inferred all the same
    fn fail_generic_call(&mut self, values: &[Expr], said: Option<(Offset, String)>) -> Ty {
        if let Some((offset, message)) = said {
            if !message.is_empty() {
                self.error(offset, &message, None);
            }
        }
        for value in values {
            self.infer_expr(value);
        }
        recovery()
    }

    // A call of a generic function: find the comptime arguments, get the
    // instance, check the remaining arguments against its signature and record
    // the plain call it compiles to.
    // checker.ts:10995
    pub(crate) fn infer_generic_call(&mut self, expr: &P<CallExpr>, sym: &Sym, name: &str) -> Ty {
        let Symbol::Generic(generic) = &**sym else { unreachable!("inferGenericCall: a generic") };
        let owner = generic.owner;
        // However the call fails, the values among its arguments are still
        // inferred, so that their own errors appear. Until the form of the call is
        // known, those are the arguments that cannot be read as types.
        let mut values: Vec<Expr> = Vec::new();
        for a in &expr.args {
            if let Some(value) = &a.value {
                if self.type_applied(value).is_none() {
                    values.push(value.clone());
                }
            }
        }
        self.record_reference(name, expr.callee.span().start, true, None);
        if !generic.valid.get() {
            return self.fail_generic_call(&values, None);
        }

        // Which form the call is depends only on how many arguments it has: all
        // the type and value parameters are written, or all are left out.
        let params = generic_params(&generic.decl);
        let type_params: Vec<Str> = params.iter().filter(|p| is_type_param(p)).map(|p| ident_of(&p.ident)).collect();
        let value_params: Vec<Str> = params.iter().filter(|p| is_value_param(p)).map(|p| ident_of(&p.ident)).collect();
        let inferable: Vec<Str> = params.iter().filter(|p| is_inferable(p)).map(|p| ident_of(&p.ident)).collect();
        if expr.args.iter().any(|a| a.name.is_some() || a.value.is_none()) {
            return self.fail_generic_call(&values, Some((expr.span.start, format!("'{name}' takes positional arguments"))));
        }
        let explicit = expr.args.len() == params.len();
        // A comptime function parameter is always written, in either form.
        let runtime_count = params.len() - inferable.len();
        if !explicit && expr.args.len() != runtime_count {
            // A generic with comptime function parameters only has the one form.
            let receiver = if self.receivers.contains_key(&expr.id) && runtime_count > 0 { 1 } else { 0 };
            let between = if inferable.is_empty() {
                ", ".to_string()
            } else {
                format!(", or {} with {} written; ", params.len() - receiver, comptime_args_text(type_params.len(), value_params.len(), "its"))
            };
            let counted = self.counted(expr, runtime_count, expr.args.len(), &between);
            return self.fail_generic_call(&values, Some((expr.span.start, format!("'{name}' expects {counted}"))));
        }
        let mut pairs: Vec<ArgPair> = Vec::new();
        for param in &params {
            if is_inferable(param) && !explicit {
                continue;
            }
            let Some(arg) = expr.args[pairs.len()].value.clone() else { unreachable!("inferGenericCall: a positional argument") };
            pairs.push(ArgPair { param: param.clone(), arg, index: pairs.len() });
        }
        // An argument that stands for a comptime parameter is not a value,
        // whatever was written there: its error says so and nothing more is said
        // of it.
        values = pairs.iter().filter(|p| !p.param.comptime).map(|p| p.arg.clone()).collect();

        let mut funcs: NodeMap<P<Field>, ComptimeValue> = NodeMap::new();
        for pair in &pairs {
            if !pair.param.comptime || is_inferable(&pair.param) {
                continue;
            }
            let place = self.place(expr, pair.index);
            let value = self.eval_comptime_arg(name, &pair.param, &pair.arg, &place, owner);
            match value {
                Some(value @ ComptimeValue::Func { .. }) => {
                    funcs.insert(&pair.param, value);
                }
                _ => return self.fail_generic_call(&values, None),
            }
        }

        // A number is held here as its int(N) type, beside the types.
        let mut bound: IndexMap<Str, Ty> = IndexMap::default();
        if explicit {
            for pair in &pairs {
                if !is_inferable(&pair.param) {
                    continue;
                }
                let place = self.place(expr, pair.index);
                let value = self.eval_comptime_arg(name, &pair.param, &pair.arg, &place, owner);
                match value {
                    Some(ComptimeValue::Type { ty }) => {
                        bound.insert(ident_of(&pair.param.ident), ty);
                    }
                    Some(ComptimeValue::Int { value }) => {
                        bound.insert(ident_of(&pair.param.ident), comptime_int(value, false));
                    }
                    _ => return self.fail_generic_call(&values, None),
                }
            }
        } else {
            // What the call found the first time it was come to is what it finds now.
            let found: Option<Rc<IndexMap<Str, Ty>>> = match self.inferred.get(&expr.id).cloned() {
                Some(found) => found,
                None => {
                    let value_set: IndexSet<Str> = value_params.iter().cloned().collect();
                    let found = self.infer_type_args(expr, name, &pairs, &inferable, &value_set, &funcs, owner).map(Rc::new);
                    if found.is_some() || self.attempting == 0 {
                        self.inferred.insert(expr.id, found.clone());
                    }
                    found
                }
            };
            let Some(found) = found else { return self.fail_generic_call(&values, None) };
            for (param, ty) in found.iter() {
                bound.insert(param.clone(), ty.clone());
            }
        }

        // A type that is not resolved yet would key the instance by its name,
        // not by the type. The types of a module are collected before anything
        // else is, so a call in a global's initializer or a def's value, which is
        // inferred while declarations are collected, finds them all.
        for p in &type_params {
            let Some(held) = bound.get(p) else { unreachable!("inferGenericCall: type argument {p}") };
            if let Some(pending) = unresolved_name(held, &[]).filter(|n| !n.is_empty()) {
                return self.fail_generic_call(
                    &values,
                    Some((expr.span.start, format!("type argument {p} of '{name}' uses type '{pending}' before it is declared"))),
                );
            }
        }

        // A function given for a comptime parameter has to be of the type the
        // parameter declares, now that its type parameters are known.
        for pair in &pairs {
            let Some(ComptimeValue::Func { name: given_name, ty: given_type, .. }) = funcs.get(&pair.param).cloned() else { continue };
            let wanted = self.with_ctx(owner, |o| o.comptime_param_type(&pair.param, &bound));
            let Some(wanted) = wanted else { return self.fail_generic_call(&values, None) };
            if !same_signature(&wanted, &given_type) {
                let written = match &pair.arg {
                    Expr::Ident(arg) => arg.name.clone(),
                    _ => given_name,
                };
                return self.fail_generic_call(
                    &values,
                    Some((
                        pair.arg.span().start,
                        format!(
                            "'{written}' is {}, but '{name}' needs {}: {}",
                            signature_text(&given_type),
                            shown_ident(&pair.param.ident),
                            signature_text(&wanted)
                        ),
                    )),
                );
            }
        }

        let mut args: Vec<ComptimeValue> = Vec::new();
        for p in params.iter().filter(|p| p.comptime) {
            let given = funcs.get(p).cloned();
            let Some(given) = given else {
                let Some(held) = bound.get(&ident_of(&p.ident)) else { unreachable!("inferGenericCall: comptime argument {}", shown_ident(&p.ident)) };
                args.push(match &**held {
                    ResolvedType::ComptimeInt(n) => ComptimeValue::Int { value: n.value.clone() },
                    _ => ComptimeValue::Type { ty: held.clone() },
                });
                continue;
            };
            // The instance calls it from the generic's module, by a name it has
            // there: the name of its own module's function, also where this
            // module imports it under another, so that every name of one
            // function makes one instance.
            let ComptimeValue::Func { name: given_name, ty, inline, sets, shown } = given else { unreachable!("inferGenericCall: a function") };
            let from = self.id;
            let extern_name = self.with_ctx(owner, |o| o.extern_func(from, &given_name));
            args.push(ComptimeValue::Func { name: Str::from(extern_name), ty, inline, sets, shown });
        }
        let Some(inst) = self.instantiate(sym, &args, expr.span.start) else { return self.fail_generic_call(&values, None) };

        // Every other argument is an ordinary argument of the instance.
        let sig = self.with_ctx(owner, |o| o.signature_as(&inst, &args));
        let Some(sig_func) = sig.as_func() else { unreachable!("inferGenericCall: the signature of an instance") };
        let mut runtime_args: Vec<P<Arg>> = Vec::new();
        for pair in &pairs {
            if pair.param.comptime {
                continue;
            }
            let place = self.place(expr, pair.index);
            self.check_expr(&pair.arg, &sig_func.params[runtime_args.len()].ty, Some(&place));
            runtime_args.push(expr.args[pair.index].clone());
        }

        // The arguments are the written call's own nodes, so the types and
        // conversions recorded for them are the ones the plain call is compiled with.
        let callee_name = Str::from(self.callee_of(&inst, sym, name));
        let lowered = Rc::new(CallExpr {
            id: fresh_id(),
            span: expr.span,
            callee: Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), span: expr.callee.span(), name: callee_name.clone() })),
            args: runtime_args,
        });
        self.calls.insert(expr.id, LoweredCall::Call(lowered.clone()));
        // An instance given functions that capture takes their variables, and
        // gives back those they write (N30): the call passes and assigns them.
        if !inst.hidden.captures.is_empty() {
            let returns: Vec<Ty> = sig_func.returns.iter().map(|r| r.ty.clone()).collect();
            self.nested_calls.insert(
                lowered.id,
                NestedCall { callee: callee_name, captures: inst.hidden.captures.clone(), writes: inst.hidden.writes.clone(), returns: returns.clone() },
            );
            let mut memo: TyMap<f64> = TyMap::new();
            let param_types: Vec<Ty> = sig_func.params.iter().map(|p| p.ty.clone()).collect();
            let capture_types: Vec<Ty> = inst.hidden.captures.iter().map(|v| v.ty.get()).collect();
            let write_types: Vec<Ty> = inst.hidden.writes.iter().map(|v| v.ty.get()).collect();
            let params = count_registers(&param_types, &mut memo);
            let results = count_registers(&returns, &mut memo);
            let taken = params + count_registers(&capture_types, &mut memo);
            let given = results + count_registers(&write_types, &mut memo);
            if params <= MAX_PARAM_REGISTERS && taken > MAX_PARAM_REGISTERS {
                self.error(
                    expr.span.start,
                    &format!(
                        "the parameters are {} registers with the variables the functions given capture, more than the {} a wasm function takes \u{2014} pass a large value by pointer, in {}",
                        js_number(taken),
                        js_number(MAX_PARAM_REGISTERS),
                        inst.label
                    ),
                    None,
                );
            }
            if results <= MAX_RESULT_REGISTERS && given > MAX_RESULT_REGISTERS {
                self.error(
                    expr.span.start,
                    &format!(
                        "the results are {} registers with the variables the functions given write, more than the {} a wasm function gives back \u{2014} give a large value back through a pointer, in {}",
                        js_number(given),
                        js_number(MAX_RESULT_REGISTERS),
                        inst.label
                    ),
                    None,
                );
            }
        }
        // What the editor shows at the call: the signature of the instance, as
        // this call wrote its types
        self.expr_types.insert(expr.callee.id(), sig.clone());
        if sig_func.returns.is_empty() {
            return void();
        }
        if sig_func.returns.len() == 1 {
            sig_func.returns[0].ty.clone()
        } else {
            tuple(sig_func.returns.clone())
        }
    }

    // `mentions` of inferTypeArgs: a generic type in a parameter's declared
    // type is seen through, in the module that declares the generic
    fn mentions_in(&mut self, owner: CtxId, ty: &Type, of: &[Str], bound: &IndexMap<Str, Ty>) -> bool {
        let mut expand = |applied: &P<TypeApply>| self.with_ctx(owner, |o| o.expand_type_apply(applied));
        mentions_unbound(ty, of, bound, Some(&mut expand), &[])
    }

    // `match` of inferTypeArgs
    fn match_in(&mut self, owner: CtxId, pattern: &Type, actual: &Ty, type_params: &[Str], into: &mut IndexMap<Str, Ty>, value: bool) {
        let mut expand = |applied: &P<TypeApply>| self.with_ctx(owner, |o| o.expand_type_apply(applied));
        match_type(pattern, actual, type_params, into, value, Some(&mut expand), &[]);
    }

    // The type parameters of an inferred call, found from its arguments; None,
    // with the error reported, when they cannot be. The first argument that can
    // decide a type parameter decides it, by its typed parts where some of it is
    // untyped. An untyped literal never does: it takes the type the parameter
    // turns out to have.
    // checker.ts:11155
    pub(crate) fn infer_type_args(
        &mut self,
        expr: &P<CallExpr>,
        name: &str,
        pairs: &[ArgPair],
        type_params: &[Str],
        values: &IndexSet<Str>,
        funcs: &NodeMap<P<Field>, ComptimeValue>,
        owner: CtxId,
    ) -> Option<IndexMap<Str, Ty>> {
        struct Untyped {
            param: P<Field>,
            arg: Expr,
            ty: Ty,
        }
        let mut bound: IndexMap<Str, Ty> = IndexMap::default();
        let mut untyped: Vec<Untyped> = Vec::new();
        let mut typed: Vec<P<Field>> = Vec::new();
        let mut arg_types: NodeMap<P<Field>, Ty> = NodeMap::new();
        // A generic type in a parameter's declared type is seen through: what
        // counts is what its body does with the type parameter.
        for pair in pairs {
            let (param, arg, index) = (&pair.param, &pair.arg, pair.index);
            if !self.mentions_in(owner, &param.ty, type_params, &bound) {
                continue;
            }
            // The signature of a function given for a comptime parameter decides
            // like any argument's type. Nothing of it is a value the call holds.
            if let Some(ComptimeValue::Func { ty: given_type, .. }) = funcs.get(param) {
                self.match_in(owner, &param.ty, given_type, type_params, &mut bound, false);
                typed.push(param.clone());
                continue;
            }
            // An argument with an error of its own decides nothing: the type it
            // was given is a guess, and the call would add errors about the guess.
            // So does one whose type had the error, also behind a pointer: a
            // *mut Ring(0, u32) whose Ring(0, u32) is no type.
            let reported = self.errors_reported;
            let ty = self.peek(arg);
            if unresolved(&ty) || self.errors_reported > reported {
                return None;
            }
            if is_unit(&ty) {
                let place = self.place(expr, index);
                self.error(arg.span().start, &format!("{place} of '{name}' has no value"), None);
                return None;
            }
            arg_types.insert(param, ty.clone());
            if has_own_type(&ty) {
                self.match_in(owner, &param.ty, &ty, type_params, &mut bound, true);
                typed.push(param.clone());
            } else {
                // The typed parts of an argument decide as a typed argument does:
                // keep((i, 1)) with i a u32 gives T = u32. The literals in it
                // decide nothing (see matchType).
                self.match_in(owner, &param.ty, &ty, type_params, &mut bound, true);
                untyped.push(Untyped { param: param.clone(), arg: arg.clone(), ty });
            }
        }
        let missing = type_params.iter().find(|p| !bound.contains_key(*p)).cloned();
        let Some(missing) = missing.filter(|m| !m.is_empty()) else {
            return if self.values_fit(expr, name, &bound, values, owner) { Some(bound) } else { None };
        };
        if values.contains(&missing) {
            let mut expand = |c: &mut Self, applied: &P<TypeApply>| c.with_ctx(owner, |o| o.expand_type_apply(applied));
            self.cannot_infer_value(expr, name, &missing, pairs, type_params, values, &arg_types, &mut expand);
            return None;
        }
        // The arguments a message shows to write: a type as u32, a number as 8
        let shown_args = |shown: &dyn Fn(&Str) -> Str| -> Vec<Str> {
            type_params.iter().map(|p| if values.contains(p) { Str::from("8") } else { shown(p) }).collect()
        };
        let only_missing = [missing.clone()];

        let mut literals: Vec<&Untyped> = Vec::new();
        for u in &untyped {
            if self.mentions_in(owner, &u.param.ty, &only_missing, &bound) {
                literals.push(u);
            }
        }
        // An argument with a type of its own that mentions the parameter and did
        // not decide it: its shape did not match. What the literals would be on
        // their own is then no hint at what was meant.
        let mut passed_over = false;
        for p in &typed {
            if self.mentions_in(owner, &p.ty, &only_missing, &bound) {
                passed_over = true;
                break;
            }
        }
        // A generic type that is given the parameter and has no field of it:
        // nothing can be found out through that one.
        let applications: Vec<P<TypeApply>> = pairs.iter().flat_map(|pair| type_applications(&AnyNode::from(&pair.param.ty))).collect();
        let mut unused: Option<P<TypeApply>> = None;
        for applied in applications {
            let given = applied.args.iter().any(|a| match a {
                TypeArg::Value(_) => false,
                TypeArg::Type(t) => mentions_unbound(t, &only_missing, &bound, None, &[]),
            });
            if given && !self.mentions_in(owner, &Type::Apply(applied.clone()), &only_missing, &bound) {
                unused = Some(applied);
                break;
            }
        }
        if let Some(unused) = &unused {
            if literals.is_empty() && !passed_over {
                self.error(
                    expr.span.start,
                    &format!(
                        "cannot infer {missing} for '{name}': '{}' does not use {missing} in its fields; write the type argument",
                        type_text(&Type::Apply(unused.clone()))
                    ),
                    None,
                );
                return None;
            }
        }
        if literals.is_empty() || passed_over {
            let kinds = comptime_args_text(type_params.len() - values.len(), values.len(), "the");
            let written = self.written(expr, name, &shown_args(&|_| Str::from("u32")), pairs.len());
            self.error(expr.span.start, &format!("cannot infer {missing} for '{name}': write {kinds}, as in {written}"), None);
            return None;
        }
        // What the literals would be on their own, to show what to write
        let mut guess = bound.clone();
        for u in &untyped {
            let concrete = self.concretize(&u.ty);
            self.match_in(owner, &u.param.ty, &concrete, type_params, &mut guess, true);
        }
        let written = shown_args(&|p| match guess.get(p) {
            Some(ty) => Str::from(type_to_string(ty)),
            None => p.clone(),
        });
        let text = literal_text(&literals[0].arg).filter(|t| !t.is_empty());
        let example = match text {
            Some(text) => {
                let concrete = self.concretize(&literals[0].ty);
                format!(" ({text}:{})", type_to_string(&concrete))
            }
            None => String::new(),
        };
        let written = self.written(expr, name, &written, pairs.len());
        self.error(
            expr.span.start,
            &format!("cannot infer {missing} for '{name}' from untyped literals: write {written} or give a literal its type{example}"),
            None,
        );
        None
    }

    // Whether each number an inferred call found for a value parameter is one
    // the parameter's type holds: an array of 300 for a `comptime n: u8` is not.
    // checker.ts:11259
    pub(crate) fn values_fit(&mut self, expr: &P<CallExpr>, name: &str, bound: &IndexMap<Str, Ty>, values: &IndexSet<Str>, owner: CtxId) -> bool {
        let sym = self.lookup(name);
        let params = match sym.as_deref() {
            Some(Symbol::Generic(g)) => generic_params(&g.decl),
            _ => Vec::new(),
        };
        for p in &params {
            let found = match &p.ident {
                Some(ident) if !ident.is_empty() && values.contains(ident) => bound.get(ident),
                _ => None,
            };
            let Some(found) = found else { continue };
            let ResolvedType::ComptimeInt(n) = &**found else { continue };
            let wanted = self.with_ctx(owner, |o| o.resolve_type(&p.ty));
            if !type_assignable(&wanted, found) {
                self.error(
                    expr.span.start,
                    &format!(
                        "cannot infer {} for '{name}': the argument gives {}, which is not a {}",
                        shown_ident(&p.ident),
                        n.value,
                        type_to_string(&wanted)
                    ),
                    None,
                );
                return false;
            }
        }
        true
    }

    // Why a call cannot find a value parameter, as an error: nothing decides it
    // but a length that is its name alone, of an argument whose type has one
    // there (D5).
    // checker.ts:11277
    pub(crate) fn cannot_infer_value(
        &mut self,
        expr: &P<CallExpr>,
        name: &str,
        missing: &str,
        pairs: &[ArgPair],
        type_params: &[Str],
        values: &IndexSet<Str>,
        arg_types: &NodeMap<P<Field>, Ty>,
        expand: &mut dyn FnMut(&mut Self, &P<TypeApply>) -> Option<Type>,
    ) {
        let why = self.why_not_inferred(expr, name, missing, pairs, type_params, values, arg_types, expand);
        self.error(expr.span.start, &format!("cannot infer {missing} for '{name}'{why}"), None);
    }

    // `lengthUses(type, missing, expand)` of whyNotInferred
    fn length_uses_in(&mut self, ty: &Type, name: &str, expand: &mut dyn FnMut(&mut Self, &P<TypeApply>) -> Option<Type>) -> Vec<LengthUse> {
        let mut expand_here = |applied: &P<TypeApply>| expand(self, applied);
        length_uses(ty, name, Some(&mut expand_here), None, &[])
    }

    // `example` of whyNotInferred
    fn inferred_example(&mut self, expr: &P<CallExpr>, name: &str, missing: &str, n: &str, pairs: &[ArgPair], type_params: &[Str], values: &IndexSet<Str>) -> String {
        let type_args: Vec<Str> = type_params
            .iter()
            .map(|p| {
                if **p == *missing {
                    Str::from(n)
                } else if values.contains(p) {
                    Str::from("8")
                } else {
                    Str::from("u32")
                }
            })
            .collect();
        self.written(expr, name, &type_args, pairs.len())
    }

    // checker.ts:11291
    pub(crate) fn why_not_inferred(
        &mut self,
        expr: &P<CallExpr>,
        name: &str,
        missing: &str,
        pairs: &[ArgPair],
        type_params: &[Str],
        values: &IndexSet<Str>,
        arg_types: &NodeMap<P<Field>, Ty>,
        expand: &mut dyn FnMut(&mut Self, &P<TypeApply>) -> Option<Type>,
    ) -> String {
        let what = comptime_args_text(type_params.len() - values.len(), values.len(), "the");
        let mut mentioning: Vec<&ArgPair> = Vec::new();
        for pair in pairs {
            if !self.length_uses_in(&pair.param.ty, missing, expand).is_empty() {
                mentioning.push(pair);
            }
        }
        // An array literal, whose count would have said it
        let mut literal: Option<&ArgPair> = None;
        for &pair in &mentioning {
            if literal_count(&ungrouped(&pair.arg), &mut |e| self.eval_comptime_expr(e, false)).is_some() {
                literal = Some(pair);
                break;
            }
        }
        if let Some(literal) = literal {
            let count = literal_count(&ungrouped(&literal.arg), &mut |e| self.eval_comptime_expr(e, false)).unwrap_or_else(BigInt::zero);
            let example = self.inferred_example(expr, name, missing, &count.to_string(), pairs, type_params, values);
            return format!(" from an array literal: write {example}");
        }
        // A slice (or another type with no length) where the length decides
        for &pair in &mentioning {
            let ty = arg_types.get(&pair.param).cloned();
            let decides = self.length_uses_in(&pair.param.ty, missing, expand).iter().any(|u| u.alone);
            if let Some(ty) = ty {
                if decides && has_no_length(&ty) {
                    let example = self.inferred_example(expr, name, missing, "8", pairs, type_params, values);
                    return format!(": a {} has no length in its type; write {what}, as in {example}", type_to_string(&ty));
                }
            }
        }
        let mut some_alone = false;
        if !mentioning.is_empty() {
            for &pair in &mentioning {
                if self.length_uses_in(&pair.param.ty, missing, expand).iter().any(|u| u.alone) {
                    some_alone = true;
                    break;
                }
            }
        }
        if !mentioning.is_empty() && !some_alone {
            let mut uses: Vec<LengthUse> = Vec::new();
            for &pair in &mentioning {
                uses.extend(self.length_uses_in(&pair.param.ty, missing, expand));
            }
            // One written in the parameter's type is shown as written there. One
            // in a generic type's body, with the argument put in, is that generic
            // type's: its text is in no source.
            let arithmetic = uses.iter().find(|u| u.length.is_some() && u.applied.is_none());
            if let Some(length) = arithmetic.and_then(|u| u.length.clone()) {
                let owner = self.lookup(name);
                let ctx = match owner.as_deref() {
                    Some(Symbol::Generic(g)) => g.owner,
                    _ => self.id,
                };
                let text = self.with_ctx(ctx, |c| c.text_of(&length)).unwrap_or_else(|| length_text(&length));
                let example = self.inferred_example(expr, name, missing, "8", pairs, type_params, values);
                return format!(": [{text}] does not decide {missing}, only a length that is {missing} alone does; write {what}, as in {example}");
            }
            let applied = uses.iter().find_map(|u| u.applied.clone());
            if let Some(applied) = applied {
                return format!(": '{}' has no length that is {missing} alone; write {what}", type_text(&Type::Apply(applied)));
            }
        }
        let example = self.inferred_example(expr, name, missing, "8", pairs, type_params, values);
        format!(": write {what}, as in {example}")
    }

    // The type an expression has by itself, found without leaving a trace. An
    // argument that may decide a type parameter is looked at before the type it
    // is checked against is known, and then checked as any argument is. What
    // the look declared and registered has to go: a `let` inside the argument
    // would be declared twice, a literal it took the address of would stay
    // marked as its own writable cell, and the call would no longer compile to
    // what the same call of a hand-written function does. Errors stay: the
    // check repeats them.
    // checker.ts:11342
    pub(crate) fn peek(&mut self, expr: &Expr) -> Ty {
        self.untraced(Some(expr), |c| c.infer_expr(expr))
    }

    // Runs a look at `expr` and takes back its scope and what it declared, the
    // literals it registered and the marks it left on literals. Errors stay.
    // What it recorded per node and per offset is not taken back: an
    // expression that was looked at is always checked after the look, which
    // records the same things again, over what the look left.
    // checker.ts:11351
    pub(crate) fn untraced<T>(&mut self, expr: Option<&Expr>, look: impl FnOnce(&mut Self) -> T) -> T {
        // A call the look will not walk (see inferCall) keeps its marks.
        let mut literals: Vec<(Expr, LiteralMarks)> = Vec::new();
        if let Some(expr) = expr {
            literal_marks(&AnyNode::from(expr), &mut |call| self.known(call), &mut literals);
        }
        let declared = self.look_declared.len();
        let unproven = self.look_unproven.len();
        let registered = self.pending_literals.len();
        let unplaced = self.unplaced.len();
        let warned = self.warnings.len();
        let scope = self.current_scope.clone();
        self.current_scope = ScopeData::new(Some(&scope));
        let look_scope = self.current_scope.clone();
        self.look_scopes.insert(&look_scope);
        self.looking += 1;
        let found = look(self);
        self.looking -= 1;
        for node in self.look_declared.split_off(declared.min(self.look_declared.len())) {
            self.declared.shift_remove(&node);
        }
        for index in self.look_unproven.split_off(unproven.min(self.look_unproven.len())) {
            self.unproven.shift_remove(&index);
        }
        self.current_scope = scope;
        self.warnings.truncate(warned);
        self.pending_literals.truncate(registered);
        self.unplaced.truncate(unplaced);
        for (node, marks) in &literals {
            restore_marks(node, marks);
        }
        found
    }

    // A look whose errors go too: it asks whether something would check, where
    // a no is an answer and not yet a mistake. A call that fails in one is not
    // remembered as failed (see `picked`): its error is yet to be reported.
    // checker.ts:11386
    pub(crate) fn attempt<T>(&mut self, expr: Option<&Expr>, look: impl FnOnce(&mut Self) -> T) -> T {
        let errors = self.errors.len();
        let reported = self.errors_reported;
        self.attempting += 1;
        let found = self.untraced(expr, look);
        self.attempting -= 1;
        self.errors.truncate(errors);
        self.errors_reported = reported;
        found
    }

    // A call argument or callee read as a type, by its syntax and by what its
    // names are: Ring(8, u32) is a type where Ring is a generic type in scope,
    // its 8 given to a value parameter. Any other call with value arguments is
    // a value, as Cell(1, 2) is. None where it is no type.
    // checker.ts:11401
    pub(crate) fn type_applied(&mut self, expr: &Expr) -> Option<Type> {
        // The two callbacks are never inside one another
        let this = RefCell::new(self);
        let mut apply = |call: &P<CallExpr>| this.borrow_mut().application_of(call);
        let mut is_variant = |name: &str| matches!(this.borrow().lookup(name).as_deref(), Some(Symbol::Variant { .. }));
        type_of_arg(expr, Some(&mut apply), Some(&mut is_variant))
    }

    // checker.ts:11405
    pub(crate) fn application_of(&mut self, call: &P<CallExpr>) -> Option<Option<Type>> {
        let Expr::Ident(callee) = &call.callee else { return None };
        let sym = self.lookup(&callee.name);
        let Some(Symbol::TypeFunc(tf)) = sym.as_deref() else { return None };
        // One of type parameters only reads as it always has.
        let params = &tf.decl.params;
        if params.iter().all(is_type_param) {
            return None;
        }
        if call.args.is_empty() || call.args.iter().any(|a| a.name.is_some() || a.value.is_none()) {
            return Some(None);
        }
        let mut args: Vec<TypeArg> = Vec::new();
        for (i, arg) in call.args.iter().enumerate() {
            let Some(value) = arg.value.clone() else { return Some(None) };
            let param = params.get(i);
            let ty = match param {
                Some(param) if !is_type_param(param) => None,
                _ => self.type_applied(&value),
            };
            if let Some(ty) = ty {
                args.push(TypeArg::Type(ty));
            } else if param.is_some_and(is_type_param) {
                return Some(None);
            } else {
                args.push(TypeArg::Value(Rc::new(ValueArg { id: fresh_id(), span: value.span(), value })));
            }
        }
        Some(Some(Type::Apply(Rc::new(TypeApply { id: fresh_id(), span: call.span, name: callee.name.clone(), args }))))
    }

    // The one place a comptime argument is evaluated. A type argument is read as
    // a type because of where it stands, as after a colon, and resolved in the
    // calling module.
    // checker.ts:11428
    pub(crate) fn eval_comptime_arg(&mut self, callee: &str, param: &P<Field>, arg: &Expr, place: &str, owner: CtxId) -> Option<ComptimeValue> {
        let param_name = shown_ident(&param.ident);
        if is_value_param(param) {
            // A number known at compile time, evaluated here, in the calling
            // module, and checked against the parameter's type as any argument
            // is. The instance gets the value it has in that type: ~0 for a
            // `comptime m: u8` is 255.
            if self.type_applied(arg).is_none() {
                self.infer_float_annotations(arg);
            }
            let constant = if self.type_applied(arg).is_some() { None } else { self.eval_comptime_expr(arg, false) };
            if matches!(constant, None | Some(ComptimeValue::DataPtr { .. } | ComptimeValue::Type { .. } | ComptimeValue::Func { .. })) {
                // A refused value (a refused operator, a use of a refused def, a
                // variant of an enum left out) has its one error: that it is no
                // constant is not said as well.
                if self.refused_def_use(&ExprOrType::Expr(ungrouped(arg)))
                    || (self.names_left_out(&ExprOrType::Expr(arg.clone())) && self.constant_besides_left_out(arg))
                {
                    return None;
                }
                // Its value is inferred to tell which it is. Its code's own errors
                // are said (a refused operator, `ct(-b)` for b a bool parameter, a
                // field it has not, a call of the wrong arity), and a value read at
                // run time is the one error below as well; an index in it is not
                // told it needs an if let (`d[i]`), as it is no constant either way.
                if constant.is_none() && self.type_applied(arg).is_none() {
                    let mut all_known = true;
                    for n in names_unknown(arg) {
                        if !(self.lookup(&n.name).is_some() || self.is_left_out(&n.name)) {
                            all_known = false;
                            break;
                        }
                    }
                    if all_known {
                        self.run_time_argument += 1;
                        self.besides_left_out(arg, |c| c.infer_expr(arg));
                        self.run_time_argument -= 1;
                        if self.refused_value(arg) {
                            return None;
                        }
                    }
                }
                let mut unknown: Option<P<IdentExpr>> = None;
                if constant.is_none() {
                    for n in names_unknown(arg) {
                        if self.lookup(&n.name).is_none() && !self.is_left_out(&n.name) {
                            unknown = Some(n);
                            break;
                        }
                    }
                }
                if let Some(unknown) = unknown {
                    if self.type_applied(arg).is_none() {
                        let message = self.unknown_identifier(&unknown.name, true);
                        self.error(unknown.span.start, &message, None);
                        return None;
                    }
                }
                if constant.is_none() && self.besides_left_out(arg, |c| c.divides_by_zero(&AnyNode::from(arg))) {
                    self.error(arg.span().start, &format!("{place} of '{callee}' divides by zero"), None);
                    return None;
                }
                self.error(
                    arg.span().start,
                    &format!("{place} of '{callee}' must be a compile-time constant: {param_name} is a comptime value parameter"),
                    None,
                );
                return None;
            }
            let wanted = self.with_ctx(owner, |o| o.resolve_type(&param.ty));
            let before = self.errors_reported;
            self.check_expr(arg, &wanted, Some(place));
            if self.errors_reported > before {
                return None;
            }
            let value = self.eval_comptime_expr(arg, true);
            let Some(value @ ComptimeValue::Int { .. }) = value else { return None };
            let held = constant_in(&value, &wanted);
            return Some(if matches!(held, ComptimeValue::Int { .. }) { held } else { value });
        }
        if !is_type_param(param) {
            // A function parameter is given a function of the module by its name,
            // or, inside an instance, a comptime function parameter passed on.
            let ident = match arg {
                Expr::Ident(ident) => Some(ident.clone()),
                _ => None,
            };
            let found = ident.as_ref().and_then(|ident| self.lookup(&ident.name));
            // A name a test put in module scope (#74) is the test's function in
            // that test and the tests it holds alone: module code, a generic's
            // instances and the other tests give the module's function of the
            // name (12.4), and where the module has none, the name is no function
            // there, as in a build without tests.
            let module_level = match (&found, &ident) {
                (Some(found), Some(ident)) => self.module_scope.get(&ident.name).is_some_and(|m| Rc::ptr_eq(&m, found)),
                _ => false,
            };
            let target = match &found {
                Some(found) if module_level => self.seen_as(found),
                _ => found.clone(),
            };
            if module_level && target.is_none() {
                self.unseen.insert(arg.span().start % INSTANCE_STRIDE);
            }
            // Checked above the test, or in an instance, it names nothing: what it
            // names in the end is settled with the module (settleUnseen)
            if let (None, Some(ident)) = (&found, &ident) {
                self.named_nothing.push(NamedNothing { at: arg.span().start % INSTANCE_STRIDE, name: ident.name.clone() });
            }
            let (ident, target) = match (ident, target) {
                (Some(ident), Some(target)) if matches!(&*target, Symbol::Func(_)) => (ident, target),
                _ => {
                    self.error(
                        arg.span().start,
                        &format!("{place} of '{callee}' must be the name of a function: {param_name} is a comptime function parameter"),
                        None,
                    );
                    return None;
                }
            };
            let Symbol::Func(target_func) = &*target else { unreachable!("evalComptimeArg: a function") };
            let Some(target_type) = target.ty() else { unreachable!("evalComptimeArg: a function's type") };
            // Functions that share the name are told apart by the arguments of a
            // call, and here there are none.
            if self.shared(&ident.name) && self.module_scope.get(&ident.name).is_some_and(|m| Rc::ptr_eq(&m, &target)) {
                for member in self.overloads.get(&ident.name).cloned().unwrap_or_default() {
                    self.record_reference(&member, arg.span().start, true, None);
                }
                self.error(
                    arg.span().start,
                    &format!(
                        "{place} of '{callee}' must be the name of a function: {param_name} is a comptime function parameter ('{}' has several overloads)",
                        ident.name
                    ),
                    None,
                );
                return None;
            }
            let same = found.as_ref().is_some_and(|found| Rc::ptr_eq(found, &target));
            self.record_reference(&ident.name, arg.span().start, true, if same { None } else { Some(&target) });
            // A nested function is given by its path, with what it captures and
            // writes, which the instance takes and gives back (N29, N30); a
            // comptime parameter passed on brings those of the function it was
            // given, and how it is shown. A function a test declares, or imports
            // from the host, is called by the name its test gives it, which is
            // also its name in the instance's key (N37). One a test imports from
            // another module is that module's function, as a module's import is:
            // every name of one function makes one instance (8.4).
            if let Some(nested) = target_func.nested() {
                let sets = if !nested.captures().is_empty() { Some(nested.sets.clone()) } else { None };
                return Some(ComptimeValue::Func {
                    name: nested.path.clone(),
                    ty: target_type,
                    inline: target_func.inline,
                    sets,
                    shown: Some(nested.shown.clone()),
                });
            }
            let imported = self.test_origins.get(&target).cloned();
            let origin = match imported {
                None => None,
                Some(imported) => self.origin_at(&imported),
            };
            if let Some(origin) = origin {
                let name = Str::from(self.extern_name(&origin));
                if origin.ctx != self.id {
                    let module = self.with_ctx(origin.ctx, |c| c.file_path.clone()).unwrap_or_else(|| Str::from(""));
                    self.externs.insert(name.clone(), Extern { module, name: origin.name.clone(), label: None });
                }
                return Some(ComptimeValue::Func { name, ty: target_type, inline: target_func.inline, sets: None, shown: None });
            }
            if let Some(of_test) = self.test_func_names.get(&target).cloned() {
                return Some(ComptimeValue::Func {
                    name: of_test.name,
                    ty: target_type,
                    inline: target_func.inline,
                    sets: None,
                    shown: Some(of_test.shown),
                });
            }
            return Some(ComptimeValue::Func {
                name: target_func.alias.clone().unwrap_or_else(|| ident.name.clone()),
                ty: target_type,
                inline: target_func.inline,
                sets: target_func.sets(),
                shown: target_func.shown.clone(),
            });
        }
        let Some(ast) = self.type_applied(arg) else {
            self.error(arg.span().start, &format!("{place} of '{callee}' must be a type: {param_name} is a type parameter"), None);
            return None;
        };
        let before = self.errors_reported;
        let ty = self.resolve_type(&ast);
        if self.errors_reported > before {
            return None;
        }
        if !has_own_type(&ty) {
            self.error(arg.span().start, &format!("type argument {param_name} of '{callee}' must be a concrete type"), None);
            return None;
        }
        if is_unit(&ty) {
            self.error(arg.span().start, &format!("type argument {param_name} of '{callee}' cannot be (): it has no values"), None);
            return None;
        }
        Some(ComptimeValue::Type { ty })
    }

    // The instance of a generic for these comptime arguments: made once, in the
    // module that declares the generic, whoever asks.
    // checker.ts:11547
    pub(crate) fn instantiate(&mut self, sym: &Sym, args: &[ComptimeValue], at: Offset) -> Option<Inst> {
        let Symbol::Generic(generic) = &**sym else { unreachable!("instantiate: a generic") };
        let of = generic.decl.clone();
        let of_ident = ident_of(&of.ident);
        let comptime_params: Vec<P<Field>> = generic_params(&of).into_iter().filter(|p| p.comptime).collect();
        // The instance holds its type arguments without the aliases that only
        // rename a type: calls that wrote Meters, Feet and u32 share it, and its
        // own messages should not read as if one of them had been singled out.
        let held: Vec<ComptimeValue> = args
            .iter()
            .map(|a| match a {
                ComptimeValue::Type { ty } => ComptimeValue::Type { ty: plain(ty) },
                other => other.clone(),
            })
            .collect();
        // A function is the function of that name: two instances are one when
        // their functions are.
        let key: String = held
            .iter()
            .map(|a| match a {
                ComptimeValue::Type { ty } => wat_safe(&key_of(ty)),
                ComptimeValue::Func { name, .. } => name.to_string(),
                ComptimeValue::Int { value } => value.to_string(),
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join("|");
        // An instance asked for from an instance's body draws on that one's chain.
        let requester = self.current_instance.clone();
        let site = requester.as_ref().map_or(self.id, |r| r.site);
        let owner = generic.owner;
        let mut existing = generic.instance(&key);
        // One that called functions of another module's for want of the
        // generic's own is that module's, unless this site's functions of the
        // names are the same ones: otherwise this site gets a copy of its own,
        // calling its own functions. A module's chains are all checked before
        // the next module is, so what an instance looked up is known by the time
        // another module can ask. A copy is kept under the key and its site's
        // tag, apart by a space, which no key has.
        let mut copy_key: Option<String> = None;
        if let Some(first) = existing.clone().filter(|e| e.used_site.get() && e.site != site) {
            let prefix = format!("{key} @");
            let mut candidates = vec![first];
            candidates.extend(generic.instance_list().into_iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(_, inst)| inst));
            existing = None;
            for inst in candidates {
                if inst.site == site || self.with_ctx(owner, |o| o.shared_with(&inst, site)) {
                    existing = Some(inst);
                    break;
                }
            }
            if existing.is_none() {
                copy_key = Some(format!("{key} @{}", self.with_ctx(site, |s| s.module_tag())));
            }
        }
        if let Some(existing) = existing {
            match &requester {
                Some(requester) => requester.add_request(&existing),
                None => {
                    if !self.asked.contains_key(&existing) {
                        self.asked.insert(&existing, Asked { at, told: false });
                    }
                    self.asked_for(&existing);
                }
            }
            return Some(existing);
        }

        let depth = requester.as_ref().map_or(0, |r| r.depth) + 1;
        let key_len = utf16_len(&key) as usize;
        let chain: Rc<InstanceChain> = match &requester {
            None => Rc::new(InstanceChain { size: Cell::new(1), key_size: key_len, stopped: Cell::new(false) }),
            Some(requester) => {
                let chain = requester.chain.clone();
                if chain.stopped.get() {
                    return None;
                }
                let endless = if depth > MAX_INSTANCE_DEPTH {
                    Some(format!("too many nested instantiations ({MAX_INSTANCE_DEPTH})"))
                } else if chain.size.get() >= MAX_CHAIN_INSTANCES {
                    Some(format!("too many instantiations ({MAX_CHAIN_INSTANCES}) from one call"))
                } else if key_len > MAX_CHAIN_KEY.max(chain.key_size * MAX_CHAIN_KEY_GROWTH) {
                    Some("type arguments grow without end".to_string())
                } else {
                    None
                };
                if let Some(endless) = endless {
                    chain.stopped.set(true);
                    self.error(at, &format!("{endless} while instantiating '{}'", shown_ident(&of.ident)), None);
                    return None;
                }
                chain.size.set(chain.size.get() + 1);
                chain
            }
        };

        let index = self.with_ctx(owner, |o| o.instances.len()) + 1;
        // Offsets have to stay exact integers, and below the next instance's.
        if of.span.end >= INSTANCE_STRIDE || index >= MAX_INSTANCES {
            self.error(at, &format!("cannot instantiate '{}': the source is too large or has too many instances", shown_ident(&of.ident)), None);
            return None;
        }
        let decl = bind_types(&of, &comptime_params, &held, index as Offset * INSTANCE_STRIDE, false);
        let site_tag = match &copy_key {
            None => None,
            Some(_) => Some(self.with_ctx(site, |s| s.module_tag())),
        };
        let owner_scope = self.with_ctx(owner, |o| o.module_scope.clone());
        let inst_name = instance_name(&of_ident, &key, site_tag.as_deref(), &mut |name| owner_scope.has(name));
        let decl = with_ident(&decl, &inst_name);

        // A function of another module is named as it is there, with its file:
        // inc (b.ents), not by the name the generic's module calls it.
        let mut shown: Vec<String> = Vec::new();
        for (i, p) in comptime_params.iter().enumerate() {
            let text = match &held[i] {
                ComptimeValue::Type { ty } => type_to_string(ty),
                ComptimeValue::Func { name, shown, .. } => match shown {
                    Some(shown) => shown.to_string(),
                    None => {
                        let extern_ = self.with_ctx(owner, |o| o.externs.get(name).cloned());
                        match extern_ {
                            Some(extern_) => format!("{} ({})", extern_.name, self.shown_file(&extern_.module)),
                            None => name.to_string(),
                        }
                    }
                },
                ComptimeValue::Int { value } => value.to_string(),
                _ => String::new(),
            };
            shown.push(format!("{} = {}", shown_ident(&p.ident), shortened(&text, 60)));
        }
        let label = format!("{}({})", shown_ident(&of.ident), shown.join(", "));
        let inst: Inst = Rc::new(Instance {
            name: Str::from(inst_name),
            label: Str::from(label),
            of: of.clone(),
            decl: decl.clone(),
            index,
            first: generic.instances.borrow().is_empty(),
            args: held.clone(),
            requested_at: at,
            requested_in: self.id,
            depth,
            chain,
            owner,
            site,
            used_site: Cell::new(false),
            looked_up: RefCell::new(IndexMap::default()),
            requests: RefCell::new(Vec::new()),
            hidden: Rc::new(hidden_captures(&held)),
            asked_by: AskedBy::default(),
            askers: RefCell::new(IndexSet::default()),
            placed_at: Cell::new(None),
        });
        match &requester {
            Some(requester) => requester.add_request(&inst),
            None => {
                self.asked.insert(&inst, Asked { at, told: false });
                self.asked_for(&inst);
            }
        }
        generic.instances.borrow_mut().insert(Str::from(copy_key.unwrap_or(key)), inst.clone());
        let signature_only = generic.signature_only;
        // The signature exists from here on, which is all a call needs. The body
        // waits for drainInstances. Its value parameters are numbers in it now;
        // their names are known, for the message of a length that names one
        // with a hyphen (n-1).
        let value_names: IndexMap<Str, SigName> = comptime_params.iter().filter(|p| is_value_param(p)).map(|p| (ident_of(&p.ident), SigName::Value)).collect();
        self.with_ctx(owner, |o| {
            o.instances.push(inst.clone());
            if !signature_only {
                o.instance_queue.push(inst.clone());
            }
            let before = o.signature_names.replace(value_names);
            o.collect_func(&decl, false);
            o.signature_names = before;
        });
        Some(inst)
    }

    // An instance asked for by this module's code, outside an instance's
    // body: by a test of it, or by the module's own code
    // checker.ts:11666
    pub(crate) fn asked_for(&mut self, inst: &Inst) {
        if !self.open_tests.is_empty() {
            inst.asked_by.tests.borrow_mut().insert(self.file_path.clone().unwrap_or_else(|| Str::from("")));
        } else {
            inst.asked_by.module.set(true);
            if self.in_program {
                inst.asked_by.program.set(true);
                inst.askers.borrow_mut().insert(self.id);
            }
        }
    }

    // The name this module's code calls a function of `from` by, where the
    // function was given for a comptime parameter of one of this module's
    // generics. A function of this module, also one that came back through
    // other modules, is called by its own name; any other by its name and its
    // module's (ascending@main), which is what tells instances for two
    // modules' functions of one name apart.
    // checker.ts:11683
    pub(crate) fn extern_func(&mut self, from: CtxId, known: &str) -> String {
        let origin = self.with_ctx(from, |f| f.origin_of(known));
        let alias = self.extern_name(&origin);
        if origin.ctx != self.id {
            let module = self.with_ctx(origin.ctx, |c| c.file_path.clone()).unwrap_or_else(|| Str::from(""));
            self.externs.insert(Str::from(&*alias), Extern { module, name: origin.name.clone(), label: None });
        }
        alias
    }

    // The name this module calls a function declared in a module by (see
    // externFunc)
    // checker.ts:11692
    pub(crate) fn extern_name(&mut self, origin: &Origin) -> String {
        if origin.ctx == self.id {
            origin.name.to_string()
        } else {
            format!("{}@{}", origin.name, self.with_ctx(origin.ctx, |c| c.module_tag()))
        }
    }

    // The module a function this module calls by this name is declared in, and
    // the name it is known by there: through imports from other source
    // modules, and through the names of functions other modules gave.
    // checker.ts:11699
    pub(crate) fn origin_of(&mut self, known: &str) -> Origin {
        if let Some(extern_) = self.externs.get(known).cloned() {
            if let Some(target) = self.program_ctx(&extern_.module) {
                return self.with_ctx(target, |t| t.origin_of(&extern_.name));
            }
        }
        if let Some(origin) = self.origins.get(known).cloned() {
            if let Some(found) = self.origin_at(&origin) {
                return found;
            }
        }
        Origin { ctx: self.id, name: Str::from(known) }
    }

    // The module a function exported as `origin` (path:name, see origins)
    // is declared in, and the name it is known by there; None where that is
    // not known
    // checker.ts:11710
    pub(crate) fn origin_at(&mut self, origin: &str) -> Option<Origin> {
        let file_path = self.file_path.clone().filter(|p| !p.is_empty())?;
        self.program.as_ref()?;
        // origin.slice(0, cut) and origin.slice(cut + 1), cut = lastIndexOf(':')
        let (path, name) = match origin.rfind(':') {
            Some(cut) => (&origin[..cut], &origin[cut + 1..]),
            None => {
                let last = origin.char_indices().next_back().map_or(0, |(i, _)| i);
                (&origin[..last], origin)
            }
        };
        let dep_path = resolve_module_path(path, &file_path);
        let dep = self.program_ctx(&dep_path);
        let exported = self.module_exports.as_ref().and_then(|exports| exports.borrow().get(&*dep_path).and_then(|of| of.get(name).cloned()));
        let (Some(dep), Some(exported)) = (dep, exported) else { return None };
        self.with_ctx(dep, |d| {
            for (name, sym) in d.module_scope.entries() {
                if Rc::ptr_eq(&sym, &exported) {
                    return Some(d.origin_of(&name));
                }
            }
            None
        })
    }

    // A short name for this module where names of several modules meet: the
    // name of its file, numbered from the second file of the program that has
    // the same name (see typecheckProgram).
    // checker.ts:11728
    pub(crate) fn module_tag(&self) -> String {
        if !self.tag.is_empty() {
            self.tag.clone()
        } else {
            file_tag(self.file_path.as_deref())
        }
    }

    // The name a call here gives an instance. An instance of this module's
    // generic is known by its own name. One of another module's is known by
    // the name the generic is imported as and the rest of the instance's name
    // (push<u32> of ./containers, imported as append, is append<u32> here):
    // no name of this module's has that shape, and two generics imported
    // under two names cannot meet in it.
    // checker.ts:11738
    pub(crate) fn callee_of(&mut self, inst: &Inst, sym: &Sym, name: &str) -> String {
        let Symbol::Generic(generic) = &**sym else { return inst.name.to_string() };
        if generic.owner == self.id {
            return inst.name.to_string();
        }
        let Some(owner_path) = self.with_ctx(generic.owner, |o| o.file_path.clone()).filter(|p| !p.is_empty()) else { return inst.name.to_string() };
        let of_len = inst.of.ident.as_ref().map_or(0, |i| i.len());
        let known = format!("{name}{}", inst.name.get(of_len..).unwrap_or(""));
        self.externs.insert(Str::from(&*known), Extern { module: owner_path, name: inst.name.clone(), label: Some(inst.label.clone()) });
        known
    }

    // The signature of an instance as one call sees it: the generic's, with that
    // call's own type arguments. Calls that write one type in different ways (an
    // alias, the struct it names, a second alias) share the instance, and each
    // is checked, and reads in its messages and in the editor, as it was
    // written. Checking against the first caller's spelling instead would make
    // what a call is told, and for the types the checker cannot see through
    // whether it is accepted at all, depend on which call came first.
    // checker.ts:11752
    pub(crate) fn signature_as(&mut self, inst: &Inst, args: &[ComptimeValue]) -> Ty {
        let same = |held: &ComptimeValue, arg: Option<&ComptimeValue>| match held {
            ComptimeValue::Type { ty: held } => matches!(arg, Some(ComptimeValue::Type { ty }) if Rc::ptr_eq(held, ty)),
            _ => true,
        };
        if inst.args.iter().enumerate().all(|(i, held)| same(held, args.get(i))) {
            let Some(ty) = self.module_scope.get(&inst.name).and_then(|sym| sym.ty()) else {
                unreachable!("signatureAs: the instance {} is a function of its module", inst.name)
            };
            return ty;
        }
        // At the instance's offsets, so that an error in the signature is the one
        // the instance already has.
        let comptime_params: Vec<P<Field>> = generic_params(&inst.of).into_iter().filter(|p| p.comptime).collect();
        let bound = bind_types(&inst.of, &comptime_params, args, inst.index as Offset * INSTANCE_STRIDE, true);
        self.resolve_signature(&bound.signature)
    }

    // The type a comptime function parameter declares, with the call's type
    // arguments: what the function given for it has to be. None when it does
    // not resolve; the declaration then has the error.
    // checker.ts:11766
    pub(crate) fn comptime_param_type(&mut self, param: &P<Field>, bound: &IndexMap<Str, Ty>) -> Option<Ty> {
        let before = self.errors_reported;
        let ty = self.resolve_bound(&param.ty, bound);
        let declared = unwrap(&ty);
        if matches!(&*declared, ResolvedType::Func(_)) && self.errors_reported == before {
            Some(declared)
        } else {
            None
        }
    }

    // A type as a generic's declaration writes it, with these type arguments
    // checker.ts:11774
    pub(crate) fn resolve_bound(&mut self, ty: &Type, bound: &IndexMap<Str, Ty>) -> Ty {
        let written = clone_type(ty, 0, &mut bound_subst(bound), None);
        self.resolve_type(&written)
    }

    // Inside an instance a comptime function parameter is the function it was
    // given, under the parameter's name: the body then needs no rule of its
    // own to call it.
    // checker.ts:11781
    pub(crate) fn bind_comptime_funcs(&mut self, inst: &Inst, scope: &Scope) {
        let comptime_params: Vec<P<Field>> = generic_params(&inst.of).into_iter().filter(|p| p.comptime).collect();
        for (i, param) in comptime_params.iter().enumerate() {
            let Some(ComptimeValue::Func { name: given, ty, inline, sets, shown }) = inst.args.get(i) else { continue };
            let name = ident_of(&param.ident);
            let mut func = FuncSym::new(ty.clone(), *inline);
            func.alias = Some(given.clone());
            func.sets = RefCell::new(sets.clone());
            func.shown = shown.clone();
            let sym: Sym = Rc::new(Symbol::Func(func));
            scope.set(&name, sym.clone());
            // For the editor: the parameter is defined at its name, which stands
            // after the `comptime` its span starts with.
            if let Some(ident_span) = param.ident_span {
                self.record_definition(&name, inst.index as Offset * INSTANCE_STRIDE + ident_span.start, Some(&sym));
            }
        }
    }

    // Inside an instance a value parameter's name, where it is read, is already
    // its number (bindTypes). The name is still declared, as a def of the
    // number beside the parameters, so that the rules about names see it: a
    // `let`, a loop or a match arm cannot bind it again, and it cannot be
    // assigned to (D14).
    // checker.ts:11800
    pub(crate) fn bind_comptime_values(&mut self, inst: &Inst, scope: &Scope) {
        let comptime_params: Vec<P<Field>> = generic_params(&inst.of).into_iter().filter(|p| p.comptime).collect();
        for (i, param) in comptime_params.iter().enumerate() {
            let Some(value @ ComptimeValue::Int { value: number }) = inst.args.get(i) else { continue };
            let name = ident_of(&param.ident);
            // Its uses, numbers in the copy, are the generic's (see skipGenericBody).
            let sym = Symbol::new_def(comptime_int(number.clone(), false), value.clone(), true);
            scope.set(&name, sym.clone());
            if let Some(ident_span) = param.ident_span {
                self.declared_at.insert(&sym, inst.index as Offset * INSTANCE_STRIDE + ident_span.start);
            }
        }
    }

    // Instance bodies are checked when the checker is at rest, each as a function
    // of the module that declares the generic: a generic's body sees its own
    // module, and nothing of a caller's locals, loops or narrowed ranges.
    // Instances a body asks for join the queue. Recursion needs nothing special:
    // an instance is known before its body is checked.
    // checker.ts:11818
    pub(crate) fn drain_instances(&mut self) {
        while !self.instance_queue.is_empty() {
            let inst = self.instance_queue.remove(0);
            // Of a chain that never ends, the one error is all there is to say.
            if inst.chain.stopped.get() {
                continue;
            }
            self.current_instance = Some(inst.clone());
            self.check_func_body(&inst.decl, None, None);
        }
        self.current_instance = None;
    }

    // The instances other modules asked for after this one was checked, and
    // those their bodies ask for here: checked as the module's own were, their
    // literals laid out in their generic's place. Says whether there were any.
    // checker.ts:11831
    pub(crate) fn drain_late(&mut self) -> bool {
        if self.instance_queue.is_empty() {
            return false;
        }
        self.drain_instances();
        self.settle_literals();
        self.place_instance_literals();
        true
    }

    // A generic's body is checked per instance, with its types filled in, and
    // not where it is declared.
    // checker.ts:11841
    pub(crate) fn skip_generic_body(&mut self, decl: &P<FuncDecl>) {
        self.literal_slots.insert(decl, self.pending_literals.len());
        // The parameters and named results of the functions nested in it take
        // no def's name (3.4): said here, as its own are, whether or not
        // anything calls it
        for nested in nested_decls_in(&AnyNode::from(&decl.body)) {
            for said in self.def_named_fields(&nested) {
                self.error(said.at, &said.message, None);
            }
        }
        // What the declaration names in its module is used by it, instantiated
        // or not: a module that only exports its generics has no instance of them,
        // and every helper of theirs would be reported as never used. Without
        // types this is read off the syntax: a name the generic itself declares
        // (a parameter, a let, a loop variable) is taken to be that one.
        let NamesIn { names, locals } = names_in(decl);
        // The body's own nested functions are names of its own too, whatever
        // the module or a test declares of the name, above or below
        let nested_names: IndexSet<Str> = nested_decls_in(&AnyNode::from(&decl.body)).iter().filter_map(|nested| nested.ident.clone().filter(|i| !i.is_empty())).collect();
        for NameUse { name, offset, called } in &names {
            let (offset, called) = (*offset, *called);
            if locals.contains(name) || nested_names.contains(name) {
                continue;
            }
            if !self.module_scope.has(name) {
                self.named_nothing.push(NamedNothing { at: offset, name: name.clone() });
                continue;
            }
            // Which of the functions that share a name a call means is known only
            // in an instance: all of them count as used, until the instances say
            // which they call (see settleGuesses).
            let mut none = true;
            let all = self.overloads.get(name).cloned().unwrap_or_else(|| vec![name.clone()]);
            for known in all {
                // A name a test put in module scope (#74) is, in a generic's body,
                // the module's function of the name, as module code has it (12.4,
                // see seenAs), and no function where only tests declare it
                let Some(sym) = self.module_scope.get(&known) else { continue };
                let Some(seen) = self.seen_as(&sym) else { continue };
                none = false;
                let resolved = if Rc::ptr_eq(&seen, &sym) { None } else { Some(seen) };
                self.record_reference(&known, offset, true, resolved.as_ref());
                let def = match &resolved {
                    Some(resolved) => self.declared_at.get(resolved).copied(),
                    None => self.symbol_def_offsets.get(&known).copied(),
                };
                if let (true, Some(def)) = (called, def) {
                    self.guessed_calls.push(GuessedCall { generic: decl.clone(), def, use_: offset });
                }
            }
            if none {
                self.unseen.insert(offset);
            }
        }
        // A type parameter is in no instance: the copy is made without it, and
        // with the type in the place of every use. Where it is declared and used
        // is read off the declaration too, for the editor to find; so are the
        // uses of a comptime function parameter, which an instance records again
        // (and a generic nothing instantiates has no instance to record them).
        for param in generic_params(decl) {
            let Some(ident_span) = param.ident_span else { continue };
            if !param.comptime {
                continue;
            }
            let declared = ident_span.start;
            let uses: Vec<Offset> = names.iter().filter(|n| Some(&*n.name) == param.ident.as_deref()).map(|n| n.offset).collect();
            for &use_ in &uses {
                self.symbol_refs.insert(use_, declared);
            }
            self.references.insert(declared, uses);
        }
    }

    // The literals of an instance body are registered when the body is checked,
    // after everything else in the module. Data is laid out in the order
    // literals are registered, so they are moved to where the same function
    // written by hand in the generic's place would have registered them: the
    // instances of one generic follow each other in the order of their names,
    // as their code does. Without this a generic with a string in its body and
    // its hand-written twin would differ in every address. An instance that
    // depends on its site is placed by its arguments and the tag of the first
    // module of the program whose code asks for it (placedAt), which is the
    // site that asked first in the build without tests: a test build, whose
    // tests and the modules they import can ask before the program does, then
    // lays out the program's instances as that build does (9.0). Until the
    // program is checked, its site's.
    // checker.ts:11910
    pub(crate) fn place_instance_literals(&mut self) {
        let mut own: Vec<PendingLiteral> = self.pending_literals.iter().filter(|lit| lit.id < INSTANCE_STRIDE).cloned().collect();
        if own.len() == self.pending_literals.len() {
            return;
        }
        let mut placed: Vec<(usize, Vec<PendingLiteral>)> = Vec::new();
        let slots: Vec<(P<FuncDecl>, usize)> = self.literal_slots.iter().map(|(generic, at)| (generic.clone(), *at)).collect();
        for (generic, at) in slots {
            let instances: Vec<Inst> = self.instances.iter().filter(|inst| Rc::ptr_eq(&inst.of, &generic)).cloned().collect();
            let mut keyed: Vec<(String, Inst)> = Vec::with_capacity(instances.len());
            for inst in instances {
                // placedBy
                let by = if !inst.used_site.get() {
                    inst.name.to_string()
                } else {
                    // The name without its site's tag (instanceName), then the module's
                    let tag = format!("@{}", self.with_ctx(inst.site, |s| s.module_tag()));
                    let plain = match inst.name.strip_suffix(&*tag) {
                        Some(cut) if cut.ends_with('>') => cut,
                        _ => &inst.name,
                    };
                    let placed_at = inst.placed_at.get().unwrap_or(inst.site);
                    format!("{plain}@{}", self.with_ctx(placed_at, |s| s.module_tag()))
                };
                keyed.push((by, inst));
            }
            // (a, b) => (placedBy(a) < placedBy(b) ? -1 : 1), stable
            keyed.sort_by(|a, b| js_cmp(&a.0, &b.0));
            let mut literals: Vec<PendingLiteral> = Vec::new();
            for (_, inst) in &keyed {
                // ofInstance
                let base = inst.index as Offset * INSTANCE_STRIDE;
                literals.extend(self.pending_literals.iter().filter(|lit| lit.id >= base && lit.id < base + INSTANCE_STRIDE).cloned());
            }
            placed.push((at, literals));
        }
        // Slots were noted in source order: filling the last one first leaves the
        // positions of the earlier ones as they were noted.
        for (at, literals) in placed.into_iter().rev() {
            let at = at.min(own.len());
            own.splice(at..at, literals);
        }
        self.pending_literals = own;
    }

    // The literals placed again once the program is checked (placeShared)
    // checker.ts:11936
    pub(crate) fn place_again(&mut self) {
        self.place_instance_literals();
    }

    // An offset inside an instance, as the place in the generic's source it was
    // copied from, with the instance named in the message.
    // checker.ts:11942
    pub(crate) fn at_source(&mut self, offset: Offset, message: &str, own: Vec<Note>) -> TypeError {
        let said: Vec<Note> = own.into_iter().map(|note| Note { offset: note.offset % INSTANCE_STRIDE, ..note }).collect();
        let Some(inst) = self.instance_at(offset) else {
            let at = offset % INSTANCE_STRIDE;
            return TypeError::new(at, message, if said.is_empty() { None } else { Some(said) });
        };
        // The calls the instance exists for: the one that first asked for it,
        // and while that call is inside an instance, the one that asked for that.
        // Each is in the module of the code that made it.
        let said_len = said.len();
        let mut notes: Vec<Note> = said;
        // A function the call wants that the site has as a generic: only the
        // site's plain functions are looked up, which the message alone would
        // not say.
        // /^no function '([^']+)' accepts/
        let wanted: Option<&str> = message.strip_prefix("no function '").and_then(|rest| {
            let end = rest.find('\'')?;
            if end > 0 && rest[end..].starts_with("' accepts") {
                Some(&rest[..end])
            } else {
                None
            }
        });
        if let Some(wanted) = wanted {
            let site_generic =
                inst.looked_up.borrow().contains_key(wanted) && self.with_ctx(inst.site, |s| matches!(s.module_scope.get(wanted).as_deref(), Some(Symbol::Generic(_))));
            let generic_at = if site_generic { self.with_ctx(inst.site, |s| s.symbol_def_offsets.get(wanted).copied()) } else { None };
            if let Some(generic_at) = generic_at {
                notes.push(Note {
                    offset: generic_at,
                    message: format!("the site's '{wanted}' is generic, and only plain functions are looked up at the site:"),
                    path: self.with_ctx(inst.site, |s| s.file_path.clone()),
                });
            }
        }
        let mut from = inst.requested_in;
        let mut at = inst.requested_at;
        while notes.len() < said_len + MAX_NOTES {
            let from_path = if from == self.id { None } else { self.with_ctx(from, |f| f.file_path.clone()).filter(|p| !p.is_empty()) };
            notes.push(Note { offset: at % INSTANCE_STRIDE, message: "required from".to_string(), path: from_path });
            let Some(outer) = self.with_ctx(from, |f| f.instance_at(at)) else { break };
            at = outer.requested_at;
            from = outer.requested_in;
        }
        TypeError::new(offset % INSTANCE_STRIDE, format!("{message}, in {}", inst.label), Some(notes))
    }

    // === Scope Lookup ===

    // === Range narrowing ===
    //
    // A comparison with a constant narrows an unsigned variable's range where it
    // is known to hold: `if i < 12 { ... }` makes i a u32#12 inside the branch,
    // and `return when i >= 12` makes it one for the rest of the block. That is
    // what lets `buf[i]` on a *[12]T skip the bounds check. A variable assigned
    // anywhere in the region isn't narrowed.

    // checker.ts:11986
    pub(crate) fn narrowed_type(&mut self, name: &str) -> Option<Ty> {
        for narrowing in self.narrowings.iter().rev() {
            if let Some(t) = narrowing.get(name) {
                return Some(t.clone());
            }
        }
        None
    }

    // Run check with the given bounds in effect, for variables region doesn't
    // assign. The region is the code narrowed and every condition the bounds
    // come from (N18): code later in a condition runs after the comparison.
    // checker.ts:11997
    pub(crate) fn with_narrowing<T>(&mut self, bounds: &IndexMap<Str, BigInt>, region: &AnyNode, check: impl FnOnce(&mut Self) -> T) -> T {
        let mut types: IndexMap<Str, Ty> = IndexMap::default();
        for (name, bound) in bounds {
            let Some(sym) = self.lookup(name) else { continue };
            if !matches!(&*sym, Symbol::Local { .. } | Symbol::Param { .. } | Symbol::Return { .. }) {
                continue;
            }
            let Some(sym_type) = sym.ty() else { continue };
            let base = unwrap(&self.narrowed_type(name).unwrap_or(sym_type));
            let ResolvedType::Primitive(prim) = &*base else { continue };
            if !is_unsigned_name(prim.name.as_str()) {
                continue;
            }
            if self.assigns_in(region, name, &sym) {
                continue;
            }
            let current: Option<BigInt> = match prim.max {
                Some(max) => Some(BigInt::from(max as u64)),
                None => unsigned_limit(&base),
            };
            if current.is_some_and(|current| current <= *bound) {
                continue;
            }
            if *bound > BigInt::from(MAX_SAFE_INTEGER as u64) {
                continue;
            }
            types.insert(name.clone(), primitive(prim.name, Some(bigint_to_number(bound))));
        }
        if types.is_empty() {
            return check(self);
        }
        self.narrowings.push(types);
        let result = check(self);
        self.narrowings.pop();
        result
    }

    // Upper bounds (exclusive) that hold for variables when cond is true (or false).
    // checker.ts:12020
    pub(crate) fn bounds_from(&mut self, cond: &Expr, truth: bool) -> IndexMap<Str, BigInt> {
        let mut out: IndexMap<Str, BigInt> = IndexMap::default();
        fn add(out: &mut IndexMap<Str, BigInt>, name: &Str, bound: BigInt) {
            match out.get(name) {
                Some(prev) if bound >= *prev => {}
                _ => {
                    out.insert(name.clone(), bound);
                }
            }
        }
        let mut e = cond.clone();
        loop {
            let inner = match &e {
                Expr::Tuple(t) if t.elements.len() == 1 && t.elements[0].name.as_ref().is_none_or(|n| n.is_empty()) => match &t.elements[0].value {
                    Some(value) => value.clone(),
                    None => break,
                },
                _ => break,
            };
            e = inner;
        }
        if let Expr::Unary(u) = &e {
            if u.op == UnaryOp::Not {
                return self.bounds_from(&u.operand, !truth);
            }
        }
        let Expr::Binary(b) = &e else { return out };
        if (b.op == BinaryOp::LogAnd && truth) || (b.op == BinaryOp::LogOr && !truth) {
            for (k, v) in self.bounds_from(&b.left, truth) {
                add(&mut out, &k, v);
            }
            for (k, v) in self.bounds_from(&b.right, truth) {
                add(&mut out, &k, v);
            }
            return out;
        }
        // Normalize to `name OP constant`, then to an exclusive bound when it holds.
        let flip = |op: &str| -> Option<&'static str> {
            match op {
                "<" => Some(">"),
                "<=" => Some(">="),
                ">" => Some("<"),
                ">=" => Some("<="),
                _ => None,
            }
        };
        let mut op: &str = b.op.as_str();
        let (name, constant): (Str, Expr) = if let Expr::Ident(left) = &b.left {
            (left.name.clone(), b.right.clone())
        } else if let (Expr::Ident(right), Some(flipped)) = (&b.right, flip(op)) {
            op = flipped;
            (right.name.clone(), b.left.clone())
        } else {
            return out;
        };
        if name.is_empty() {
            return out;
        }
        let Some(ComptimeValue::Int { value: k }) = self.eval_comptime_expr(&constant, false) else { return out };
        if k.is_negative() {
            return out;
        }
        let holds: Option<&str> = if truth {
            Some(op)
        } else {
            match op {
                "<" => Some(">="),
                "<=" => Some(">"),
                ">" => Some("<="),
                ">=" => Some("<"),
                "==" => Some("!="),
                "!=" => Some("=="),
                _ => None,
            }
        };
        if holds == Some("<") && k.is_positive() {
            add(&mut out, &name, k);
        } else if holds == Some("<=") || holds == Some("==") {
            add(&mut out, &name, k + 1);
        }
        out
    }

    // Bounds that hold after each of these conditions was false.
    // checker.ts:12059
    pub(crate) fn bounds_after_all_false(&mut self, conds: &[Expr]) -> IndexMap<Str, BigInt> {
        let mut out: IndexMap<Str, BigInt> = IndexMap::default();
        for c in conds {
            for (k, v) in self.bounds_from(c, false) {
                match out.get(&k) {
                    Some(prev) if v >= *prev => {}
                    _ => {
                        out.insert(k, v);
                    }
                }
            }
        }
        out
    }

    // === Nested functions (reference 3.4) ===

    // Checks `check` as the body of a function (module function, instance,
    // test, function of a test or nested function)
    // checker.ts:12079
    pub(crate) fn in_frame<T>(&mut self, frame: FrameInit, nested_in: bool, check: impl FnOnce(&mut Self) -> T) -> T {
        let parent = if nested_in { self.frame() } else { None };
        let made = Rc::new(FuncFrame {
            kind: frame.kind,
            shown: frame.shown,
            path: frame.path,
            shown_path: frame.shown_path,
            depth: parent.as_ref().map_or(0, |p| p.depth + 1),
            in_test: frame.in_test.unwrap_or_else(|| parent.as_ref().is_some_and(|p| p.in_test)),
            parent,
            owner: frame.owner,
            signature: frame.signature,
            body: frame.body,
            nested: frame.nested,
            instance: frame.instance,
            own_names: RefCell::new(None),
        });
        self.frames.push(made);
        let result = check(self);
        self.frames.pop();
        result
    }

    // A variable of the function being checked: `same` is the variable it is
    // (a result named like a parameter is that parameter)
    // checker.ts:12092
    pub(crate) fn register_var(&mut self, sym: &Sym, name: &str, at: Offset, same: Option<&Sym>) {
        let Some(frame) = self.frame() else { return };
        if !matches!(&**sym, Symbol::Local { .. } | Symbol::Param { .. } | Symbol::Return { .. }) {
            return;
        }
        let shared = same.and_then(|same| self.var_info.get(same).cloned());
        let info = match shared {
            Some(shared) => shared,
            None => {
                let Some(ty) = sym.ty() else { return };
                VarInfo { v: CapturedVar::new(next_var_id(), name, ty), frame, at }
            }
        };
        self.var_info.insert(sym, info.clone());
        self.var_by_id.insert(info.v.id, info.clone());
        self.var_at.insert(at, sym.clone());
        if at < INSTANCE_STRIDE && !self.var_frames.contains_key(&at) {
            self.var_frames.insert(at, info.frame.shown_path.clone());
        }
    }

    // Where a function's name is written: after `func`, or `inline func`
    // checker.ts:12104
    pub(crate) fn func_name_at(&mut self, decl: &P<FuncDecl>) -> Offset {
        let base = decl.span.start % INSTANCE_STRIDE;
        let shift = decl.span.start - base;
        let ident = decl.ident.as_ref().filter(|i| !i.is_empty());
        // Where the parser saw the name, at the instance's offsets in an instance
        if let (Some(_), Some(ident_span)) = (ident, decl.ident_span) {
            return shift + (ident_span.start % INSTANCE_STRIDE);
        }
        if let (Some(source), Some(ident)) = (self.source.as_ref().filter(|s| !s.is_empty()), ident) {
            // /^(?:inline\s+)?func\s+/.exec(source.slice(base, base + 200))
            let from = self.source_byte(source, base);
            let to = self.source_byte(source, base + 200);
            let text = &source[from..to];
            let spaces = |text: &str| -> usize { text.chars().take_while(|c| is_js_space(*c)).map(char::len_utf8).sum() };
            let mut matched: Option<usize> = None;
            let mut rest = text;
            if let Some(after) = rest.strip_prefix("inline") {
                let n = spaces(after);
                if n > 0 {
                    rest = &after[n..];
                }
            }
            if let Some(after) = rest.strip_prefix("func") {
                let n = spaces(after);
                if n > 0 {
                    matched = Some(text.len() - after.len() + n);
                }
            }
            if let Some(matched) = matched {
                if source[from + matched..].starts_with(&**ident) {
                    return shift + base + utf16_len(&text[..matched]);
                }
            }
        }
        match ident {
            Some(ident) => decl.span.start.max(decl.signature.span.start.saturating_sub(utf16_len(ident))),
            None => decl.span.start,
        }
    }

    // checker.ts:12117
    pub(crate) fn own_names(&mut self, frame: &Rc<FuncFrame>) -> Rc<IndexMap<Str, Vec<OwnName>>> {
        if let Some(known) = frame.own_names.borrow().clone() {
            return known;
        }
        let made = Rc::new(own_names_of(frame.signature.as_ref(), &frame.body, frame.owner.span(), &mut |d| self.func_name_at(d)));
        *frame.own_names.borrow_mut() = Some(made.clone());
        made
    }

    // Where a nested function of the function being checked, of this name, is
    // declared before `at`: then a variable declared at `at` cannot have the
    // name (N8). What is given is the name's first declaration in the function.
    // One refused its name leaves the name with what had it, as if it were not
    // there: a later declaration is told what it would be told without it.
    // checker.ts:12127
    pub(crate) fn nested_named_before(&mut self, name: &str, at: Offset) -> Option<OwnName> {
        let frame = self.frame()?;
        let names = self.own_names(&frame);
        let own: &[OwnName] = names.get(name).map_or(&[], |own| own.as_slice());
        if own.iter().any(|e| e.func.as_ref().is_some_and(|func| e.at < at && !self.refused_nested.contains(&func.id))) {
            first_own_before(own, at)
        } else {
            None
        }
    }

    // `first`: the name's first declaration in the function, whose place the
    // message says (see ownFirst)
    // checker.ts:12139
    pub(crate) fn own_name_error(&mut self, name: &str, frame: &Rc<FuncFrame>, first: &OwnName) -> String {
        format!(
            "'{name}' is already declared in {}: a nested function's name is its own in the whole function that declares it{}",
            frame.shown,
            self.own_first(name, first)
        )
    }

    // Where the first declaration of a name is, said after a refusal by the
    // function's own declaration of it (ownNameError): that declaration's
    // place, or, where it was refused in turn, the place its refusal said, so
    // that an import or a function of the module that had the name is told
    // checker.ts:12147
    pub(crate) fn own_first(&mut self, name: &str, first: &OwnName) -> String {
        let sym = match &first.func {
            Some(func) => self.nested_funcs.get(&func.id).map(|nested| nested.sym.clone()),
            None => self.var_at.get(&first.at).cloned(),
        };
        match sym {
            Some(sym) => self.declared_first(name, &sym),
            None => self.first_declared(first.at, None),
        }
    }

    // A declaration refused by the function's own declaration of its name,
    // which is not in scope where it stands: a later clash with the name, with
    // it in scope, is told the place of that first declaration (3.3)
    // checker.ts:12155
    pub(crate) fn pin_first(&mut self, sym: &Sym, name: &str, first: &OwnName) {
        let text = self.own_first(name, first);
        self.first_text.insert(sym, text);
    }

    // What a nested function's name cannot be the name of, as N7's messages
    // say it; None for a name it can take
    // checker.ts:12161
    pub(crate) fn declaration_kind(&mut self, sym: &Sym, name: &str) -> Option<String> {
        if sym.nested().is_some() {
            return Some("a nested function in scope".to_string());
        }
        // A global another source module gives is an import too, as the host's
        // is, and as takenByAnother says
        if let Symbol::Global { from_host, .. } = &**sym {
            if *from_host || self.imported_global_syms.contains(sym) {
                return Some("an import".to_string());
            }
        }
        if let Some(taken) = taken_name(sym).filter(|t| !t.is_empty()) {
            return Some(taken);
        }
        // A test's import from another module is an import too (testOrigins)
        if let Symbol::Func(func) = &**sym {
            return Some(if func.host || self.origins.contains_key(name) || self.test_origins.contains_key(sym) { "an import" } else { "a function of the module" }.to_string());
        }
        if matches!(&**sym, Symbol::Generic(_)) {
            return Some("a generic function".to_string());
        }
        None
    }

    // What a nested function's own variables cannot be named like, where it is
    // declared (N9): a variable of a function around it, a nested function, a
    // comptime parameter of the instance it is in
    // checker.ts:12177
    pub(crate) fn capturable_kind(&mut self, sym: &Sym) -> Option<String> {
        // A nested function refused its name leaves the name with what had it:
        // an import or a function of the module, which a parameter may hide, or
        // the nested function declared first
        let first = self.first_of(sym);
        let nested = sym.nested().is_some();
        if !Rc::ptr_eq(&first, sym) && nested {
            return self.capturable_kind(&first);
        }
        if nested {
            return Some("a nested function in scope".to_string());
        }
        // A variable whose declaration was refused is what the first of its
        // name is (see firstOf)
        let aliased = matches!(&**sym, Symbol::Func(func) if func.alias.as_ref().is_some_and(|a| !a.is_empty()));
        let value_param = matches!(&**sym, Symbol::Def { value_param: true, .. });
        if self.var_info.contains_key(sym) || aliased || value_param {
            let first = self.first_of(sym);
            return taken_name(&first);
        }
        None
    }

    // What a symbol a test put in module scope (#74) is where its name is
    // looked up: itself in that test and the tests it holds, and elsewhere
    // what it replaced there, down to the module's own declaration of the
    // name (12.4); nothing for a name only other tests declare. So a name a
    // group declares is the group's in each of its tests, whichever of them
    // declared it since.
    // checker.ts:12196
    pub(crate) fn seen_as(&mut self, sym: &Sym) -> Option<Sym> {
        let mut seen: Option<Sym> = Some(sym.clone());
        while let Some(current) = seen {
            match self.declared_in_test.get(&current) {
                None => return Some(current),
                Some(by) => {
                    if self.open_tests.iter().any(|open| Rc::ptr_eq(open, by)) {
                        return Some(current);
                    }
                }
            }
            seen = self.replaced_by_test.get(&current).cloned().flatten();
        }
        None
    }

    // The variables a nested function captures and writes, and the uses of
    // each in its body, computed where it is declared (N13): the variables seen
    // there that its body names, and the captures of the nested functions and
    // comptime function parameters seen there that it calls or gives.
    // checker.ts:12210
    pub(crate) fn capture_sets(&mut self, decl: &P<FuncDecl>) -> NamedCaptureSets {
        let names = names_in_body(&decl.body);
        // A name the function declares itself, where that declaration is seen,
        // is not one of the scope around it (a function of a test whose
        // parameter is named like a variable of the test, N36)
        let free = free_names_of(decl);
        let mut used: IndexMap<u32, Var> = IndexMap::default();
        let mut named: IndexMap<u32, Vec<Offset>> = IndexMap::default();
        let mut written: IndexSet<u32> = IndexSet::default();
        let mut called: Vec<Rc<CaptureSets>> = Vec::new();
        for name in names.values.keys() {
            let Some(offsets) = free.get(name) else { continue };
            let Some(sym) = self.lookup(name) else { continue };
            if let Some(info) = self.var_info.get(&sym) {
                used.insert(info.v.id, info.v.clone());
                named.insert(info.v.id, offsets.clone());
            } else if let Some(sets) = sym.as_func().and_then(FuncSym::sets) {
                called.push(sets);
            }
        }
        for name in &names.methods {
            if !free.contains_key(name) {
                continue;
            }
            if let Some(sets) = self.lookup(name).and_then(|sym| sym.as_func().and_then(FuncSym::sets)) {
                called.push(sets);
            }
        }
        for BodyTarget { root, target } in &names.targets {
            if !free.contains_key(root) {
                continue;
            }
            let Some(sym) = self.lookup(root) else { continue };
            let Some(info) = self.var_info.get(&sym) else { continue };
            let assigns = match target {
                None => true,
                Some(target) => assigns_its_root(target, &info.v.ty.get()),
            };
            if assigns {
                written.insert(info.v.id);
            }
        }
        for sets in &called {
            for v in &sets.captures {
                if !used.contains_key(&v.id) {
                    used.insert(v.id, v.clone());
                }
            }
            for v in &sets.writes {
                written.insert(v.id);
            }
        }
        // In order: the variables of its own functions, outer first and each in
        // the order its text declares them, then those an instance's comptime
        // function parameters bring, in the instance's order
        let mut chain: Vec<Rc<FuncFrame>> = Vec::new();
        let mut f = self.frame();
        while let Some(frame) = f {
            f = frame.parent.clone();
            chain.push(frame);
        }
        let hidden_order: Vec<Var> = chain.last().and_then(|outer| outer.instance.as_ref()).map(|inst| inst.hidden.captures.clone()).unwrap_or_default();
        let mut hidden: IndexSet<u32> = IndexSet::default();
        let mut keyed: Vec<(Var, (f64, f64))> = Vec::with_capacity(used.len());
        for v in used.values() {
            let key = match self.var_by_id.get(&v.id) {
                Some(info) if chain.iter().any(|frame| Rc::ptr_eq(frame, &info.frame)) => (info.frame.depth as f64, info.at as f64),
                _ => {
                    hidden.insert(v.id);
                    (MAX_SAFE_INTEGER, hidden_order.iter().position(|h| h.id == v.id).map_or(-1.0, |i| i as f64))
                }
            };
            keyed.push((v.clone(), key));
        }
        // (a, b) => a.k[0] - b.k[0] || a.k[1] - b.k[1], stable
        keyed.sort_by(|a, b| a.1 .0.total_cmp(&b.1 .0).then(a.1 .1.total_cmp(&b.1 .1)));
        let captures: Vec<Var> = keyed.into_iter().map(|(v, _)| v).collect();
        let writes: Vec<Var> = captures.iter().filter(|v| written.contains(&v.id)).cloned().collect();
        NamedCaptureSets { captures, writes, named, hidden }
    }

    // Declares a nested function in the scope being checked (N5 to N10, N13,
    // N40), once: met again (a block checked twice), it is the same function.
    // `test_top`: at the top of a test, where it uses the test's variables (N36)
    // checker.ts:12270
    pub(crate) fn declare_nested(&mut self, decl: &P<FuncDecl>, test_top: bool, sets: Option<NamedCaptureSets>) -> Rc<NestedFunc> {
        // (`sets = this.captureSets(decl)`: a default is worked out on the way in)
        let sets = match sets {
            Some(sets) => sets,
            None => self.capture_sets(decl),
        };
        if let Some(known) = self.nested_funcs.get(&decl.id).cloned() {
            if !known.unbound.get() {
                self.current_scope.set(&known.name, known.sym.clone());
            }
            return known;
        }
        let Some(frame) = self.frame() else { unreachable!("declareNested: a nested function is declared in a function") };
        let name = ident_of(&decl.ident);
        let name_at = self.func_name_at(decl);
        // Its name is new where it is declared (N7), and its own in its function (N8)
        let what = if test_top { "a function that uses its test's variables" } else { "a nested function" };
        // What a test declared is not seen outside it (see seenAs): two tests
        // can each declare a function of a name (12.4)
        let found = self.lookup(&name);
        let existing: Option<Sym> = match &found {
            Some(found) if self.module_scope.get(&name).is_some_and(|m| Rc::ptr_eq(&m, found)) => self.seen_as(found),
            _ => found.clone(),
        };
        // A variable whose declaration was refused is what the first of its
        // name is (see firstOf)
        let kind: Option<String> = match &existing {
            Some(existing) => {
                let first = self.first_of(existing);
                self.declaration_kind(&first, &name).filter(|k| !k.is_empty())
            }
            None => None,
        };
        let own: Vec<OwnName> =
            self.own_names(&frame).get(&name).map(|own| own.iter().filter(|e| !e.func.as_ref().is_some_and(|func| Rc::ptr_eq(func, decl))).cloned().collect()).unwrap_or_default();
        let refused_for: Option<(&String, &Sym)> = match (&kind, &existing) {
            (Some(kind), Some(existing)) => Some((kind, existing)),
            _ => None,
        };
        let own_first: Option<OwnName> = if refused_for.is_some() { None } else { first_own_before(&own, name_at) };
        if refused_for.is_some() || own_first.is_some() {
            self.refused_nested.insert(decl.id);
        }
        if let Some((kind, existing)) = refused_for {
            let first = self.declared_first(&name, existing);
            self.error(name_at, &format!("'{name}' is already declared: {what} cannot reuse the name of {kind}{first}"), None);
        } else if let Some(own_first) = &own_first {
            let message = self.own_name_error(&name, &frame, own_first);
            self.error(name_at, &message, None);
        } else if existing.is_none() && BUILTIN_NAMES.contains(&&*name) {
            self.warn(name_at, &format!("'{name}' replaces the builtin {name} in the body of {}", frame.shown), None);
        }
        // Its parameters and named results take no def's name, as a function
        // of the module's do not (3.4): the defs seen where it is declared, a
        // test's own included. In a generic's body that is said once, where the
        // generic is declared (skipGenericBody), and not in each instance.
        if self.current_instance.is_none() {
            for said in self.def_named_fields(decl) {
                self.error(said.at, &said.message, None);
            }
        }
        let ty = self.resolve_signature(&decl.signature);
        let sym: Sym = Rc::new(Symbol::Func(FuncSym::new(ty.clone(), decl.inline)));
        let nested = Rc::new(NestedFunc {
            sets: Rc::new(CaptureSets { captures: sets.captures.clone(), writes: sets.writes.clone() }),
            decl: decl.clone(),
            name: name.clone(),
            path: Str::from(format!("{}.{name}", frame.path)),
            shown: Str::from(format!("{}.{name}", frame.shown_path)),
            ty: TyCell::new(ty.clone()),
            hidden: sets.hidden.clone(),
            parent: frame.owner.clone(),
            name_at,
            sym: sym.clone(),
            unbound: Cell::new(false),
        });
        if let Symbol::Func(func) = &*sym {
            func.set_nested(&nested);
        }
        self.nested_funcs.insert(decl.id, nested.clone());
        let mut siblings = self.nested_of.get(&frame.owner).cloned().unwrap_or_default();
        siblings.push(decl.clone());
        siblings.sort_by_key(|d| d.span.start);
        self.nested_of.insert(&frame.owner, siblings);
        // Its wasm function takes its parameters and the registers of what it
        // captures, and gives back its results and those of what it writes (N40)
        let mut memo: TyMap<f64> = TyMap::new();
        let (param_types, result_types): (Vec<Ty>, Vec<Ty>) = match ty.as_func() {
            Some(func) => (func.params.iter().map(|p| p.ty.clone()).collect(), func.returns.iter().map(|r| r.ty.clone()).collect()),
            None => (Vec::new(), Vec::new()),
        };
        let capture_types: Vec<Ty> = sets.captures.iter().map(|v| v.ty.get()).collect();
        let write_types: Vec<Ty> = sets.writes.iter().map(|v| v.ty.get()).collect();
        let params = count_registers(&param_types, &mut memo);
        let results = count_registers(&result_types, &mut memo);
        let taken = params + count_registers(&capture_types, &mut memo);
        let given = results + count_registers(&write_types, &mut memo);
        if params <= MAX_PARAM_REGISTERS && taken > MAX_PARAM_REGISTERS {
            self.error(
                name_at,
                &format!(
                    "the parameters are {} registers with the variables '{name}' captures, more than the {} a wasm function takes \u{2014} pass a large value by pointer",
                    js_number(taken),
                    js_number(MAX_PARAM_REGISTERS)
                ),
                None,
            );
        }
        if results <= MAX_RESULT_REGISTERS && given > MAX_RESULT_REGISTERS {
            self.error(
                name_at,
                &format!(
                    "the results are {} registers with the variables '{name}' writes, more than the {} a wasm function gives back \u{2014} give a large value back through a pointer",
                    js_number(given),
                    js_number(MAX_RESULT_REGISTERS)
                ),
                None,
            );
        }
        if kind.is_some() && !matches!(existing.as_deref(), Some(Symbol::Func(_))) {
            // The name stays what had it, which a later clash with the name, in
            // the function's own names, is told the place of (see ownFirst)
            nested.unbound.set(true);
            self.clashed(&sym, existing.as_ref(), true);
        } else {
            // Refused for a function's name, it is the name all the same, so that
            // its calls say nothing more; a later clash with the name is told the
            // place of the first declaration of it (see firstOf)
            if kind.is_some() {
                self.clashed(&sym, existing.as_ref(), true);
            }
            self.current_scope.set(&name, sym.clone());
        }
        if let Some(own_first) = &own_first {
            self.pin_first(&sym, &name, own_first);
        }
        self.record_definition(&name, name_at, Some(&sym));
        nested
    }

    // A `func` statement in a body (N1 to N4)
    // checker.ts:12348
    pub(crate) fn check_nested_decl(&mut self, decl: &GenericDecl) {
        let where_ = if self.frame().is_some_and(|f| f.in_test) { "a test" } else { "a function" };
        let decl = match decl {
            GenericDecl::TypeFunc(decl) => {
                self.error(decl.span.start, &format!("a generic type is declared at module level, not inside {where_}"), None);
                // Known by name all the same, so that its uses say nothing more.
                if self.lookup(&decl.ident).is_none() {
                    self.current_scope.set(&decl.ident, Rc::new(Symbol::TypeFunc(TypeFuncSym::new(decl.clone(), self.id, false))));
                }
                return;
            }
            GenericDecl::Func(decl) => decl,
        };
        if is_generic_decl(decl) {
            self.error(decl.span.start, &format!("a generic function is declared at module level, not inside {where_}"), None);
            if let Some(ident) = decl.ident.as_ref().filter(|i| !i.is_empty()) {
                if self.lookup(ident).is_none() {
                    self.current_scope.set(ident, Rc::new(Symbol::Generic(GenericSym::new(decl.clone(), self.id, false))));
                }
            }
            return;
        }
        if !has_ident(&decl.ident) {
            self.error(decl.span.start, "a function declared in a function body needs a name: func name(x: T) -> R => ...", None);
            return;
        }
        let nested = self.declare_nested(decl, false, None);
        self.check_func_body(decl, Some(&nested), None);
    }

    // Checks the statements of a block in a scope of its own where it
    // declares a nested function, which is seen to the end of the block (N5).
    // A `let` there still goes to the scope of its function (N10).
    // checker.ts:12372
    pub(crate) fn in_block<T>(&mut self, stmts: &[Statement], check: impl FnOnce(&mut Self) -> T) -> T {
        if !stmts.iter().any(|st| matches!(st, Statement::Func(_) | Statement::TypeFunc(_))) {
            return check(self);
        }
        let outer = self.current_scope.clone();
        self.current_scope = ScopeData::new_bindings(Some(&outer));
        let result = check(self);
        self.current_scope = outer;
        result
    }

    // Whether some code assigns the variable `name` (N18): as the root of an
    // assignment target that assigns its root or as a name in a set pattern,
    // anywhere in it, the bodies of the functions declared in it included; or
    // by naming, as a callee, a method or an argument, a nested function or a
    // comptime function parameter seen here that writes the variable.
    // checker.ts:12388
    pub(crate) fn assigns_in(&mut self, region: &AnyNode, name: &str, sym: &Sym) -> bool {
        let id: Option<u32> = self.var_info.get(sym).map(|info| info.v.id);
        let ty: Option<Ty> = if matches!(&**sym, Symbol::Local { .. } | Symbol::Param { .. } | Symbol::Return { .. }) { sym.ty() } else { None };
        self.assigns_in_node(region, name, id, ty.as_ref())
    }

    // `writes` of assignsIn
    fn writes_var(&self, id: Option<u32>, callee: &str) -> bool {
        let Some(id) = id else { return false };
        let Some(g) = self.lookup(callee) else { return false };
        g.as_func().and_then(FuncSym::sets).is_some_and(|sets| sets.writes.iter().any(|w| w.id == id))
    }

    // `walk` of assignsIn
    fn assigns_in_node(&self, node: &AnyNode, name: &str, id: Option<u32>, ty: Option<&Ty>) -> bool {
        match node {
            AnyNode::List(nodes) => return nodes.iter().any(|n| self.assigns_in_node(n, name, id, ty)),
            AnyNode::AssignmentStmt(stmt) => {
                if let (Some(root), Some(ty)) = (target_root(&stmt.target), ty) {
                    if &*root.name == name && assigns_its_root(&stmt.target, ty) {
                        return true;
                    }
                }
            }
            AnyNode::SetStmt(stmt) => {
                let mut found = Vec::new();
                set_pattern_names(&stmt.pattern, &mut found);
                if found.iter().any(|p| &*p.name == name) {
                    return true;
                }
            }
            AnyNode::CallExpr(call) => {
                if let Expr::Ident(callee) = &call.callee {
                    if self.writes_var(id, &callee.name) {
                        return true;
                    }
                }
                if let Expr::Member(callee) = &call.callee {
                    if let MemberAccess::Field { name: member } = &callee.member {
                        if self.writes_var(id, member) {
                            return true;
                        }
                    }
                }
                for arg in &call.args {
                    if let Some(Expr::Ident(value)) = &arg.value {
                        if self.writes_var(id, &value.name) {
                            return true;
                        }
                    }
                }
            }
            _ => {}
        }
        for child in code_entries(node) {
            if self.assigns_in_node(&child, name, id, ty) {
                return true;
            }
        }
        false
    }

    // What a name nothing is known by is, where it is a nested function's or
    // a variable a nested function cannot see (N5, N11), or a group's (N36)
    // checker.ts:12419
    pub(crate) fn unseen_name(&mut self, name: &str, at: Offset) -> Option<String> {
        let mut scope: Option<Scope> = Some(self.current_scope.clone());
        while let Some(s) = scope {
            if let Some(cut) = &s.cut {
                if cut.names.contains(name) {
                    return Some(format!(
                        "'{name}' is a variable of {}, whose statements are never run (12.3): a test nested in it cannot use it",
                        cut.group
                    ));
                }
            }
            scope = s.parent.clone();
        }
        let mut f = self.frame();
        while let Some(frame) = f {
            let names = self.own_names(&frame);
            let funcs: Vec<&OwnName> = names.get(name).map(|own| own.iter().filter(|e| e.func.is_some()).collect()).unwrap_or_default();
            if funcs.is_empty() {
                f = frame.parent.clone();
                continue;
            }
            let before = funcs.iter().any(|e| e.at > at && at >= e.block.start && at < e.block.end);
            return Some(if before {
                format!("'{name}' is used before its declaration: a nested function is seen from its declaration to the end of its block")
            } else {
                format!("'{name}' is seen only in the block it is declared in")
            });
        }
        let mut child = self.frame();
        let mut f = child.as_ref().and_then(|c| c.parent.clone());
        while let (Some(c), Some(parent)) = (child.clone(), f.clone()) {
            if let Some(nested) = &c.nested {
                let declared = nested.decl.span.start;
                let names = self.own_names(&parent);
                if names.get(name).is_some_and(|own| own.iter().any(|e| e.func.is_none() && e.at > declared)) {
                    return Some(format!("'{name}' is declared after '{}': a nested function uses only the variables declared before it", nested.name));
                }
            }
            child = Some(parent.clone());
            f = parent.parent.clone();
        }
        None
    }

    // checker.ts:12443
    pub(crate) fn lookup(&self, name: &str) -> Option<Sym> {
        let mut scope: Option<Scope> = Some(self.current_scope.clone());
        while let Some(s) = scope {
            if let Some(sym) = s.get(name) {
                // An instance is a function of the module, and its body is checked
                // after the tests. What a test declared is not there for it: the
                // function would not exist in a build without tests, and in one with
                // them it is not a name the instance's code can call.
                let hidden = self.current_instance.is_some() && Rc::ptr_eq(&s, &self.module_scope) && self.test_only.contains(name);
                return if hidden { None } else { Some(sym) };
            }
            scope = s.parent.clone();
        }
        None
    }

    // === Error Reporting ===

    // `values`: no type is meant, nor a generic type
    // checker.ts:12463
    pub(crate) fn find_similar(&mut self, name: &str, values: bool) -> Option<String> {
        let mut best: Option<String> = None;
        let mut best_dist: usize = 3;
        let meant = |sym: &Sym| !values || !matches!(&**sym, Symbol::Type { .. } | Symbol::TypeFunc(_));
        // What a look at an expression declares goes into a scope of its own,
        // which is no reason to suggest another name than the check will.
        let mut local = self.current_scope.clone();
        while let Some(parent) = local.parent.clone() {
            if !self.look_scopes.contains(&local) {
                break;
            }
            local = parent;
        }
        for (candidate, sym) in local.entries() {
            if !meant(&sym) {
                continue;
            }
            let dist = edit_distance(name, &candidate);
            if dist < best_dist {
                best_dist = dist;
                best = Some(candidate.to_string());
            }
        }
        for (known, sym) in self.module_scope.entries() {
            // Not a name that could have been meant: an instance's, the one a
            // function that shares its name is known by, another module's function
            // an instance calls, or one the code being checked cannot see. An
            // import that cannot be called is named as the import writes it, not
            // by the % the checker knows it by (callableName).
            if known.contains('<') || known.contains(':') || known.contains('@') || self.lookup(&known).is_none() || !meant(&sym) {
                continue;
            }
            let candidate = known.strip_prefix('%').unwrap_or(&known);
            let dist = edit_distance(name, candidate);
            if dist < best_dist {
                best_dist = dist;
                best = Some(candidate.to_string());
            }
        }
        best
    }

    // checker.ts:12496
    pub(crate) fn error(&mut self, offset: Offset, message: &str, notes: Option<Vec<Note>>) {
        self.errors_reported += 1;
        let mut message = message.to_string();
        let mut notes = notes;
        // In the body of a generic type, an error of the application being made
        let applying = if offset < INSTANCE_STRIDE { self.apply_stack.last().cloned() } else { None };
        if let Some(applying) = applying {
            if self.apply_error.is_none() {
                self.apply_error = Some(ApplyError { offset, message: message.clone() });
            }
            message = format!("{message}, in {}", applying.shown);
            let mut all = notes.take().unwrap_or_default();
            for use_ in &applying.from {
                let path = if use_.in_ == self.id { None } else { self.with_ctx(use_.in_, |c| c.file_path.clone()).filter(|p| !p.is_empty()) };
                all.push(Note { offset: use_.offset, message: "required from".to_string(), path });
            }
            notes = Some(all);
        }
        let error = self.at_source(offset, &message, notes.unwrap_or_default());
        // One error for one mistake, also where a name nothing declares is met
        // again once a name like it is declared, and a hint comes with it.
        let said = without_hint(&error.message);
        let uid = error.uid;
        if !self.errors.iter().any(|e| e.offset == error.offset && without_hint(&e.message) == said) {
            self.errors.push(error);
            // (TypeScript notes every error object; one that is not listed is
            // never looked up)
            if let Some(inst) = self.instance_at(offset) {
                self.errors_in.insert(uid, ErrorIn { inst, message });
            }
        }
    }

    // The first error an instance of this module's has, as it was reported
    // checker.ts:12526
    pub(crate) fn error_of(&mut self, inst: &Inst) -> Option<(TypeError, String)> {
        for error in &self.errors {
            if let Some(found) = self.errors_in.get(&error.uid) {
                if Rc::ptr_eq(&found.inst, inst) {
                    return Some((error.clone(), found.message.clone()));
                }
            }
        }
        None
    }

    // An error in an instance is listed with the module that declares the
    // generic, where it is, with the calls that led there as notes. Where the
    // call of ordinary code that the chain started from is in another module,
    // that module is told too, once, at its call: its own errors are what its
    // author reads first, and the instance is there because of that call. It
    // is told the first error of the instance it asked for or of one that
    // instance's body asks for, however deep, and nothing is said at the calls
    // between. Done once the instances are checked, with what they report then:
    // an error can be taken back for a better one (see notAccepted).
    // checker.ts:12543
    pub(crate) fn report_to_requesters(&mut self) {
        let asked: Vec<(Inst, Asked)> = self.asked.iter().map(|(inst, request)| (inst.clone(), *request)).collect();
        for (asked, request) in asked {
            if request.told {
                continue;
            }
            let mut seen: InstMap<()> = InstMap::new();
            seen.insert(&asked, ());
            let mut queue: std::collections::VecDeque<Inst> = std::collections::VecDeque::new();
            queue.push_back(asked.clone());
            let mut found: Option<(Inst, TypeError, String)> = None;
            while found.is_none() {
                let Some(inst) = queue.pop_front() else { break };
                let error = self.with_ctx(inst.owner, |o| o.error_of(&inst));
                if let Some((error, message)) = error {
                    found = Some((inst.clone(), error, message));
                }
                for next in inst.requests() {
                    if seen.contains_key(&next) {
                        continue;
                    }
                    seen.insert(&next, ());
                    queue.push_back(next);
                }
            }
            // The instances are all checked by now, and what they report is final.
            if let Some(request) = self.asked.get_mut(&asked) {
                request.told = true;
            }
            let Some((found_inst, found_error, found_message)) = found else { continue };
            let owner = found_inst.owner;
            if owner == self.id {
                continue;
            }
            let (owner_path, owner_source) = self.with_ctx(owner, |o| (o.file_path.clone(), o.source.clone()));
            let file: Option<String> = match owner_path.filter(|p| !p.is_empty()) {
                Some(path) => Some(self.shown_file(&path)),
                None => None,
            };
            let file = file.filter(|f| !f.is_empty());
            let where_ = match (owner_source.filter(|s| !s.is_empty()), &file) {
                (Some(source), Some(file)) => format!(" ({file}:{})", line_and_column(&source, found_error.offset)),
                _ => String::new(),
            };
            let inner = if Rc::ptr_eq(&found_inst, &asked) { String::new() } else { format!(", in {}", found_inst.label) };
            self.error(
                request.at,
                &format!("{} cannot be instantiated: {}{inner}{where_}", asked.label, in_file(&found_message, file.as_deref())),
                None,
            );
        }
    }

    // checker.ts:12570
    pub(crate) fn warn(&mut self, offset: Offset, message: &str, notes: Option<Vec<Note>>) {
        let warning = self.at_source(offset, message, notes.unwrap_or_default());
        if !self.warnings.iter().any(|w| w.offset == warning.offset && w.message == warning.message) {
            self.warnings.push(warning);
        }
    }

    // === Reference Tracking ===

    // checker.ts:12579
    /// The byte of the source an offset (in UTF-16 code units) is at
    pub(crate) fn source_byte(&self, source: &str, at: Offset) -> usize {
        if self.source_ascii {
            source.len().min(usize::try_from(at).unwrap_or(usize::MAX))
        } else {
            byte_offset(source, at)
        }
    }

    pub(crate) fn find_ident_offset(&mut self, decl_start: Offset, keyword: &str) -> Option<Offset> {
        let source = self.source.as_ref().filter(|s| !s.is_empty())?;
        let mut i = decl_start + utf16_len(keyword);
        // while (i < source.length && /\s/.test(source[i])) i++
        // (a space is one UTF-16 unit)
        let length = if self.source_ascii { source.len() as Offset } else { utf16_len(source) };
        if i < length {
            i += source[self.source_byte(source, i)..].chars().take_while(|c| is_js_space(*c)).count() as Offset;
        }
        Some(i)
    }

    // A def or data is a name of the module by name, also one a test
    // declares, as it always was. In a test it is the test's, and its uses
    // find it by its symbol (see recordReference).
    // checker.ts:12589
    pub(crate) fn record_declared(&mut self, name: &str, offset: Offset, sym: &Sym) {
        // A test's is its own: by name it would take the module's place of the
        // name, and the uses of the module's by code after the test with it
        if !Rc::ptr_eq(&self.current_scope, &self.module_scope) {
            self.record_definition(name, offset, Some(sym));
        } else {
            self.record_definition(name, offset, None);
        }
    }

    // Where a name is defined. A name of the module has one place, by name
    // (symbolDefOffsets). A name a function or a test declares for itself (a
    // parameter, a local, a loop variable, the binding of an if let) is given
    // with its symbol, and is defined where that symbol was bound: one function
    // can bind a name twice, in blocks side by side, and two functions the same
    // name, and by name each of them would be the last one, and a parameter
    // would take over a global it is spelled like.
    // checker.ts:12603
    pub(crate) fn record_definition(&mut self, name: &str, offset: Offset, local: Option<&Sym>) {
        let mut offset = offset;
        if let Some(local) = local {
            self.declared_at.insert(local, offset);
        }
        if offset >= INSTANCE_STRIDE {
            // An instance's parameters and locals are copies of the generic's. The
            // first instance stands for the generic where the editor asks what a
            // name in its body is: its definitions are recorded at their place in
            // the generic's source. The copies in other instances would only repeat
            // them, and the instance itself is none of the module's names.
            let first_instance = self.current_instance.as_ref().is_some_and(|inst| inst.first && (offset / INSTANCE_STRIDE) as usize == inst.index);
            if local.is_none() || !first_instance {
                return;
            }
            offset %= INSTANCE_STRIDE;
        }
        match local {
            Some(local) => {
                self.local_defs.insert(local, offset);
            }
            None => {
                self.symbol_def_offsets.insert(Str::from(name), offset);
            }
        }
        // The uses of a type met before it was declared
        let before: Option<Vec<Offset>> = if local.is_some() { None } else { self.type_uses_before.get(name).cloned() };
        self.references.insert(offset, before.clone().unwrap_or_default());
        if let Some(before) = before {
            for use_ in before {
                self.symbol_refs.insert(use_, offset);
            }
            self.type_uses_before.shift_remove(name);
        }
    }

    // A field of a struct written in the source (a type's, a function's results,
    // a literal's own): where its name is written goes with it.
    // checker.ts:12628
    pub(crate) fn declared_field(&mut self, f: &P<Field>, ty: &Ty) -> ResolvedField {
        match f.ident.as_ref().filter(|i| !i.is_empty()) {
            Some(ident) => self.declared_field_at(ident, ty, f.ident_span.map_or(f.span.start, |span| span.start)),
            None => field(None, ty.clone()),
        }
    }

    // checker.ts:12632
    pub(crate) fn declared_field_at(&mut self, name: &str, ty: &Ty, offset: Offset) -> ResolvedField {
        let at = FieldPlace { file: self.file_path.clone().unwrap_or_else(|| Str::from("")), offset: offset % INSTANCE_STRIDE };
        self.field_decls.insert(offset, at.clone());
        ResolvedField { name: Some(Str::from(name)), ty: ty.clone(), at: Some(at) }
    }

    // A field named where its name is written at `offset`: a use of it, unless
    // the field is one no source declares
    // checker.ts:12640
    pub(crate) fn used_field(&mut self, f: &ResolvedField, offset: Offset) -> ResolvedField {
        if let Some(at) = &f.at {
            self.field_uses.insert(offset, at.clone());
        }
        f.clone()
    }

    // Where the module names each field, at its places in the module's source:
    // a use where it is one (a literal given for a struct is no declaration of
    // its own), each field an instance's use names once.
    // checker.ts:12648
    pub(crate) fn field_names(&mut self) -> IndexMap<Offset, Vec<FieldName>> {
        let own: Str = self.file_path.clone().unwrap_or_else(|| Str::from(""));
        // TypeScript keys the fields of a place by `${file}\n${offset}`: two are
        // one key exactly when they are one name, as made here.
        let mut named: IndexMap<Offset, Vec<FieldName>> = IndexMap::default();
        let mut add = |offset: Offset, at: &FieldPlace| {
            let place = offset % INSTANCE_STRIDE;
            let fields = named.entry(place).or_default();
            let name = FieldName { file: if at.file == own { None } else { Some(at.file.clone()) }, offset: at.offset };
            if !fields.contains(&name) {
                fields.push(name);
            }
        };
        for (offset, at) in &self.field_uses {
            add(*offset, at);
        }
        let used: HashSet<Offset> = self.field_uses.keys().map(|offset| offset % INSTANCE_STRIDE).collect();
        for (offset, at) in &self.field_decls {
            if !used.contains(&(offset % INSTANCE_STRIDE)) {
                add(*offset, at);
            }
        }
        named
    }

    // Record a use of a name: of what the name means where it is used, a
    // parameter or local in scope or else the module's name. `scoped` is false
    // for a type's name, which is the module's whatever is in scope.
    // `resolved`: what the name was found to mean where the module scope's
    // symbol of it is one a test put there (see seenAs): the module's own
    // function, defined where it was declared before the test took the name.
    // checker.ts:12669
    pub(crate) fn record_reference(&mut self, name: &str, ref_offset: Offset, scoped: bool, resolved: Option<&Sym>) {
        let module = self.module_scope.get(name);
        let sym: Option<Sym> = match resolved {
            Some(resolved) => Some(resolved.clone()),
            None => {
                if scoped {
                    self.lookup(name)
                } else {
                    module.clone()
                }
            }
        };
        // From an instance, a use is recorded at its place in the generic's
        // source: of a module-level name always (a helper that only generic
        // bodies call is used), of the instance's own names for the first
        // instance only, which is the one whose definitions are held. A name
        // that is not the module's and has no place recorded (one a test
        // declares, from an instance) has no uses either.
        let is_module = match (&sym, &module) {
            (Some(sym), Some(module)) => Rc::ptr_eq(sym, module),
            (None, None) => true,
            _ => false,
        };
        let def_offset: Option<Offset> = if is_module {
            self.symbol_def_offsets.get(name).copied()
        } else {
            match &sym {
                None => None,
                Some(sym) => match self.local_defs.get(sym).copied() {
                    Some(def) => Some(def),
                    None => {
                        if resolved.is_some() {
                            self.declared_at.get(sym).copied()
                        } else {
                            None
                        }
                    }
                },
            }
        };
        let instance = self.instance_at(ref_offset);
        let ref_offset = ref_offset % INSTANCE_STRIDE;
        if let Some(def_offset) = def_offset {
            if instance.is_some() && is_module {
                self.made_in_instances.insert(Str::from(format!("{def_offset}:{ref_offset}")));
            }
            if let Some(refs) = self.references.get_mut(&def_offset) {
                if !refs.contains(&ref_offset) {
                    refs.push(ref_offset);
                }
            }
            // A call in a generic's body may mean one function of a name in one
            // instance and another in the next: the use is the one the first
            // instance means, as everything else in the body is shown.
            let first = instance.as_ref().is_some_and(|inst| inst.first);
            if instance.is_none() || first || !self.first_uses.contains(&ref_offset) {
                self.symbol_refs.insert(ref_offset, def_offset);
            }
            if first {
                self.first_uses.insert(ref_offset);
            }
        } else if !scoped && instance.is_none() && self.pending_type_names.contains(name) {
            // A type named before it is declared (in its own body, or in a type
            // declared above it) is used there all the same.
            let uses = self.type_uses_before.entry(Str::from(name)).or_default();
            if !uses.contains(&ref_offset) {
                uses.push(ref_offset);
            }
        }
    }
}
