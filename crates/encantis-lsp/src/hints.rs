// =============================================================================
// Inlay hints: what the compiler inferred, written into the line
//
// - after a name a `let` or a `for` binds with no type written, its type
//   (`let w: i32 = p.x * k`)
// - before an argument that is a literal, the name of its parameter
//   (`shift(origin, by: 3)`), as the checker resolved the call: a generic's
//   to its instance, a method call's to the call it is (x.f(a) is f(x, a))
// =============================================================================

use std::collections::HashSet;
use std::rc::Rc;

use encantis_compiler::ast::{CallExpr, Expr, Pattern, PatternElementKind};
use encantis_compiler::ast_any::AnyNode;
use encantis_compiler::checker::{is_refused_type, LoweredCall, Symbol, TypeCheckResult};
use encantis_compiler::formatter::format_line;
use encantis_compiler::instances::binding_type_at;
use encantis_compiler::types::{type_to_string, unwrap, ArrayRT, FuncRT, PointerRT, ResolvedType, SliceRT, TupleRT, Ty};
use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Value};

use crate::analysis::Analysis;
use crate::scan::name_after;
use crate::text::{is_digit, is_space, is_word, units, Position, Text};

// A type longer than this is cut, as an editor line has little room.
const LONGEST: usize = 48;

struct Hint {
    position: Position,
    value: Value,
}

// The hints for the part of the text from `from` to `to` (offsets), where
// `answers` says the analysis is of the text as it is there.
pub fn inlay_hints(source: &Analysis, from: usize, to: usize, position_at: &dyn Fn(usize) -> Position, answers: &dyn Fn(usize) -> bool) -> Vec<Value> {
    let (text, check, meta) = (&source.text, source.check(), &source.meta);
    let mut hints: Vec<Hint> = Vec::new();
    let written = namer(check);
    let within = |offset: usize| offset >= from && offset <= to && answers(offset);

    // The type of the name bound at an offset: as the checker resolved it,
    // which keeps the names of types (Vec(Cell)), or else as the meta has it
    let type_at = |offset: usize| -> Option<String> {
        let resolved = binding_type_at(&source.module, check, offset as u64);
        // A refused value has no type to show.
        if is_refused_type(resolved.as_ref()) {
            return None;
        }
        let mut shown = resolved.map(|resolved| written.write(&resolved)).filter(|s| !s.is_empty());
        if shown.is_none() {
            let at = position_at(offset);
            let hint = meta.hints.get(&format!("{}:{}", at.line, at.character));
            let ty = hint.and_then(|hint| meta.types.get(hint.ty)).map(|t| t.ty.as_str()).filter(|t| !t.is_empty());
            shown = ty.map(format_line).filter(|s| !s.is_empty());
        }
        let shown = units(&shown?);
        Some(if shown.len() > LONGEST { format!("{}…", String::from_utf16_lossy(&shown[..LONGEST - 1])) } else { String::from_utf16_lossy(&shown) })
    };

    let type_hint = |hints: &mut Vec<Hint>, name: &str, at: Option<usize>| {
        let Some(at) = at.filter(|at| within(*at)) else { return };
        if let Some(ty) = type_at(at) {
            let position = position_at(at + units(name).len());
            hints.push(Hint { position, value: json!({ "position": position.json(), "label": format!(": {ty}"), "kind": 1 }) });
        }
    };

    // The names a pattern binds, as each is written
    fn bound(pattern: &Pattern, each: &mut dyn FnMut(&str, usize)) {
        match pattern {
            Pattern::Ident(p) => each(&p.name, p.span.start as usize),
            Pattern::Tuple(p) => {
                for element in &p.elements {
                    if let PatternElementKind::Positional { pattern } = element.kind() {
                        bound(pattern, each);
                    }
                }
            }
        }
    }

    let parameter_hints = |hints: &mut Vec<Hint>, call: &Rc<CallExpr>| {
        // The call as the checker resolved it, and the function it calls
        let resolved = check.calls.get(&call.id);
        let as_ = match resolved {
            Some(LoweredCall::Call(resolved)) => resolved,
            _ => call,
        };
        let Expr::Ident(callee) = &as_.callee else { return };
        let Some(symbol) = check.symbols.get(&callee.name) else { return };
        let Symbol::Func(func) = &**symbol else { return };
        let ty = func.ty.get();
        let Some(func) = ty.as_func() else { return };
        for (i, arg) in as_.args.iter().enumerate() {
            let Some(param) = func.params.get(i).and_then(|p| p.name.as_ref()).filter(|n| !n.is_empty()) else { continue };
            // Only a written argument of the call, a literal, given by position
            let Some(value) = &arg.value else { continue };
            if arg.name.is_some() || !call.args.iter().any(|a| Rc::ptr_eq(a, arg)) || !literal(text, value) {
                continue;
            }
            if !within(arg.span.start as usize) {
                continue;
            }
            let position = position_at(arg.span.start as usize);
            hints.push(Hint { position, value: json!({ "position": position.json(), "label": format!("{param}:"), "kind": 2, "paddingRight": true }) });
        }
    };

    fn visit(node: &AnyNode, from: usize, to: usize, each: &mut dyn FnMut(&AnyNode)) {
        // Nothing of it is in the part asked for
        if let Some(span) = node.span() {
            if (span.end as usize) < from || span.start as usize > to {
                return;
            }
        }
        each(node);
        for (_, child) in node.entries() {
            visit(&child, from, to, each);
        }
    }
    let decls = AnyNode::list(&source.module.decls);
    visit(&decls, from, to, &mut |node| match node {
        AnyNode::LetStmt(stmt) => {
            if stmt.ty.is_none() {
                bound(&stmt.pattern, &mut |name, at| type_hint(&mut hints, name, Some(at)));
            }
        }
        AnyNode::ForBinding(binding) => {
            for name in [binding.index.as_ref(), Some(&binding.value)].into_iter().flatten() {
                if !name.is_empty() {
                    type_hint(&mut hints, name, name_after(text, name, binding.span.start as usize));
                }
            }
        }
        AnyNode::CallExpr(call) => parameter_hints(&mut hints, call),
        _ => {}
    });
    hints.sort_by(|a, b| a.position.line.cmp(&b.position.line).then(a.position.character.cmp(&b.position.character)));
    hints.into_iter().map(|h| h.value).collect()
}

// How a type is written by the names the module knows for it. A binding's
// type is resolved to its structure; a struct the module names (a type it
// declares, a generic type applied: Vec(Cell)) is written by that name, also
// behind a pointer, where one name of those the module knows fits it. An
// alias of anything else (type Index = u32) is not used for it.
struct Namer<'a> {
    check: &'a TypeCheckResult,
    names: IndexMap<String, IndexSet<String>>,
}

fn namer(check: &TypeCheckResult) -> Namer<'_> {
    let mut names: IndexMap<String, IndexSet<String>> = IndexMap::new();
    let mut add = |name: String, ty: &Ty| {
        let shape = unwrap(ty);
        if shape.kind() != "tuple" {
            return;
        }
        let key = type_to_string(&structure(&shape, &mut HashSet::new()));
        names.entry(key).or_default().insert(name);
    };
    for (name, symbol) in &check.symbols {
        match &**symbol {
            Symbol::Type { ty, .. } => add(name.to_string(), &ty.get()),
            Symbol::TypeFunc(f) => {
                for applied in f.cache.borrow().values() {
                    add(type_to_string(applied), applied);
                }
            }
            _ => {}
        }
    }
    Namer { check, names }
}

impl Namer<'_> {
    // A name whose types are all names of this module (Vec(Cell), not Vec(Pt)
    // of the module that declares Vec)
    fn known(&self, name: &str) -> bool {
        // Every /[A-Z][A-Za-z0-9_-]*/g of it
        let u = units(name);
        let mut i = 0;
        while i < u.len() {
            if u[i] >= b'A' as u16 && u[i] <= b'Z' as u16 {
                let start = i;
                while i < u.len() && is_word(u[i]) {
                    i += 1;
                }
                if !self.check.symbols.contains_key(String::from_utf16_lossy(&u[start..i]).as_str()) {
                    return false;
                }
            } else {
                i += 1;
            }
        }
        true
    }

    fn write(&self, ty: &Ty) -> String {
        let shape = unwrap(ty);
        let key = type_to_string(&structure(&shape, &mut HashSet::new()));
        let candidates: Vec<&String> = self.names.get(&key).map(|names| names.iter().filter(|name| self.known(name)).collect()).unwrap_or_default();
        if candidates.len() == 1 {
            return candidates[0].clone();
        }
        if let ResolvedType::Pointer(pointer) = &*shape {
            if unwrap(&pointer.pointee).kind() != "array" {
                return format!("{}*{}{}", if pointer.optional { "?" } else { "" }, if pointer.mutable { "mut " } else { "" }, self.write(&pointer.pointee));
            }
        }
        type_to_string(ty)
    }
}

// A type with no names left in it, at any depth: what two types that are
// the same are written as alike. A type that refers to itself (type Node =
// (next: ?*Node)) keeps the reference, which is written by its name.
fn structure(ty: &Ty, seen: &mut HashSet<*const ResolvedType>) -> Ty {
    let mut t = ty.clone();
    while let ResolvedType::Named(named) = &*t {
        let inner = named.ty.clone();
        t = inner;
    }
    if !seen.insert(Rc::as_ptr(&t)) {
        return t;
    }
    match &*t {
        ResolvedType::Pointer(p) => Rc::new(ResolvedType::Pointer(PointerRT { pointee: structure(&p.pointee, seen), ..p.clone() })),
        ResolvedType::Slice(s) => Rc::new(ResolvedType::Slice(SliceRT { element: structure(&s.element, seen), ..s.clone() })),
        ResolvedType::Array(a) => Rc::new(ResolvedType::Array(ArrayRT { element: structure(&a.element, seen), ..a.clone() })),
        ResolvedType::Tuple(tuple) => Rc::new(ResolvedType::Tuple(TupleRT { fields: tuple.fields.iter().map(|f| f.with_type(structure(&f.ty, seen))).collect() })),
        ResolvedType::Func(func) => Rc::new(ResolvedType::Func(FuncRT {
            params: func.params.iter().map(|f| f.with_type(structure(&f.ty, seen))).collect(),
            returns: func.returns.iter().map(|f| f.with_type(structure(&f.ty, seen))).collect(),
        })),
        _ => t,
    }
}

// A literal as written, or a negated one: what a parameter's name says the
// meaning of. (A def is a literal to the checker, but its name says enough.)
fn literal(text: &Text, expr: &Expr) -> bool {
    // /^(?:-?\s*[0-9]|["'`]|x"|b"|true$|false$)/
    let span = expr.span();
    let written = text.units(span.start as usize, span.end as usize);
    let at = |i: usize| written.get(i).copied().unwrap_or(0);
    let mut i = if at(0) == b'-' as u16 { 1 } else { 0 };
    while i < written.len() && is_space(written[i]) {
        i += 1;
    }
    if is_digit(at(i)) && i < written.len() {
        return true;
    }
    let first = at(0);
    if first == b'"' as u16 || first == b'\'' as u16 || first == b'`' as u16 {
        return true;
    }
    if (first == b'x' as u16 || first == b'b' as u16) && at(1) == b'"' as u16 {
        return true;
    }
    written == &units("true")[..] || written == &units("false")[..]
}
