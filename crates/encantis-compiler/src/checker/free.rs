//! checker.ts lines 12704–15510: the free functions and constants after
//! the class, in its order. See `checker/mod.rs` for the rules.
//!
//! What TypeScript throws and catches here (a `TextDecoder` that refuses
//! bytes that are no UTF-8) is an `Option` (`decoded`). `canonicalKey` throws
//! for a type that is no value's: `key_of` panics with its message, and is
//! only asked of types that have one (`has_own_type`).
//!
//! The tests at the end compare these functions with checker.ts's, through
//! `free.oracle.txt` (see `crates/tools/checker-free-oracle.ts`).

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use std::cell::{Cell, RefCell};
use crate::hash::{HashMap, HashSet};
use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;

use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;
use crate::utils::{js_number, utf16_len};
use num_traits::{FromPrimitive, One, Signed, ToPrimitive, Zero};

// checker.ts:12704
/// The names of the builtin functions
pub const BUILTIN_NAMES: &[&str] = &[
    "memzero", "memset", "memcpy",
    "sqrt", "ceil", "floor", "trunc", "nearest", "copysign",
    "min", "max", "abs",
    "clz", "ctz", "popcnt",
    "sizeof", "mul_hi",
];

// checker.ts:12716
pub(crate) fn type_of_symbol(sym: Option<&Sym>) -> Option<Ty> {
    sym.and_then(|sym| sym.ty())
}

// checker.ts:12722
pub(crate) fn is_generic_signature(signature: &P<FuncSignature>) -> bool {
    match &signature.input {
        Type::Composite(input) => input.fields.iter().any(|f| f.comptime || matches!(f.ty, Type::TypeType(_))),
        _ => false,
    }
}

// checker.ts:12727
pub fn is_generic_decl(decl: &P<FuncDecl>) -> bool {
    is_generic_signature(&decl.signature)
}

// checker.ts:12731
pub(crate) fn generic_params(decl: &P<FuncDecl>) -> Vec<P<Field>> {
    match &decl.signature.input {
        Type::Composite(input) => input.fields.clone(),
        _ => Vec::new(),
    }
}

// checker.ts:12735
pub(crate) fn is_type_param(param: &P<Field>) -> bool {
    param.comptime && matches!(param.ty, Type::TypeType(_))
}

// checker.ts:12741
thread_local! {
    // The comptime parameters of an integer type, `comptime n: u32`, as the
    // checker found them where their generic is declared (comptimeParamProblem).
    // TypeScript: a WeakSet<AST.Field>; here the ids of the fields, kept for
    // the life of the thread (an id is never given twice).
    static VALUE_PARAMS: RefCell<HashSet<NodeId>> = RefCell::new(HashSet::default());
}

/// TypeScript `VALUE_PARAMS.add(param)`
pub(crate) fn mark_value_param(param: &P<Field>) {
    VALUE_PARAMS.with(|v| v.borrow_mut().insert(param.id));
}

// checker.ts:12743
pub(crate) fn is_value_param(param: &P<Field>) -> bool {
    param.comptime && VALUE_PARAMS.with(|v| v.borrow().contains(&param.id))
}

// checker.ts:12750
pub(crate) fn is_inferable(param: &P<Field>) -> bool {
    is_type_param(param) || is_value_param(param)
}

// checker.ts:12754
pub(crate) const INTEGER_NAMES: &[&str] = &["i8", "i16", "i32", "i64", "i128", "i256", "i512", "u8", "u16", "u32", "u64", "u128", "u256", "u512"];

// checker.ts:12758
// An optional callback lent on to a call, and kept for the next
macro_rules! rb {
    ($x:expr) => {
        match $x.as_mut() {
            Some(f) => Some(&mut **f),
            None => None,
        }
    };
}

// How a message names the comptime arguments of a call: `the type
// argument`, `its value arguments`, `the comptime arguments` (both kinds).
pub(crate) fn comptime_args_text(types: usize, values: usize, det: &str) -> String {
    if values == 0 {
        return format!("{det} type argument{}", if types == 1 { "" } else { "s" });
    }
    if types == 0 {
        return format!("{det} value argument{}", if values == 1 { "" } else { "s" });
    }
    format!("{det} comptime arguments")
}

// checker.ts:12767
pub(crate) struct LengthUse {
    pub alone: bool,
    pub length: Option<Expr>,
    pub applied: Option<P<TypeApply>>,
}

// checker.ts:12768
pub(crate) fn length_uses(ty: &Type, name: &str, mut expand: Option<&mut ExpandTypeApply<'_>>, applied: Option<&P<TypeApply>>, expanding: &[Str]) -> Vec<LengthUse> {
    fn uses(e: Option<&Expr>, name: &str) -> bool {
        e.is_some_and(|e| names_read(e).iter().any(|n| &*n.name == name))
    }
    match ty {
        Type::Indexed(t) => {
            let mut found = Vec::new();
            if uses(t.length.as_ref(), name) {
                let alone = length_name(t).as_deref() == Some(name);
                found.push(LengthUse { alone, length: if alone { None } else { t.length.clone() }, applied: applied.cloned() });
            }
            found.extend(length_uses(&t.element, name, expand, applied, expanding));
            found
        }
        Type::Primitive(t) => {
            if uses(t.bound.as_ref(), name) {
                vec![LengthUse { alone: false, length: None, applied: applied.cloned() }]
            } else {
                Vec::new()
            }
        }
        Type::Pointer(t) => length_uses(&t.pointee, name, expand, applied, expanding),
        Type::Composite(t) => {
            let mut found = Vec::new();
            for f in &t.fields {
                found.extend(length_uses(&f.ty, name, rb!(expand), applied, expanding));
            }
            found
        }
        Type::Func(t) => {
            let mut found = length_uses(&t.input, name, rb!(expand), applied, expanding);
            found.extend(length_uses(&t.output, name, expand, applied, expanding));
            found
        }
        Type::Apply(t) => {
            let text = type_text(ty);
            let body = if expanding.iter().any(|e| **e == *text) { None } else { expand.as_mut().and_then(|f| f(t)) };
            if let Some(body) = body {
                let mut inside = expanding.to_vec();
                inside.push(Str::from(text));
                return length_uses(&body, name, expand, Some(applied.unwrap_or(t)), &inside);
            }
            let mut used = false;
            for a in &t.args {
                used = match a {
                    TypeArg::Value(v) => uses(Some(&v.value), name),
                    TypeArg::Type(a) => !length_uses(a, name, rb!(expand), applied, expanding).is_empty(),
                };
                if used {
                    break;
                }
            }
            if used {
                vec![LengthUse { alone: false, length: None, applied: Some(applied.unwrap_or(t).clone()) }]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

// checker.ts:12796
// The number of elements an array literal has, or null for anything else
pub(crate) fn literal_count(expr: &Expr, evaluate: &mut dyn FnMut(&Expr) -> Option<ComptimeValue>) -> Option<BigInt> {
    match expr {
        Expr::Array(a) if !a.template => Some(BigInt::from(a.elements.len())),
        Expr::Repeat(r) => match evaluate(&r.count) {
            Some(ComptimeValue::Int { value }) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

// checker.ts:12805
// A type with no length in it where a length decides a value parameter: a
// slice, a many-pointer, a framed array
pub(crate) fn has_no_length(ty: &Ty) -> bool {
    let u = unwrap(ty);
    if matches!(&*u, ResolvedType::Slice(_)) {
        return true;
    }
    let arr = if matches!(&*u, ResolvedType::Array(_)) { Some(u.clone()) } else { pointee_array(&u) };
    match arr.as_deref() {
        Some(ResolvedType::Array(arr)) => match &arr.sizes {
            None => true,
            Some(sizes) => sizes.iter().any(|s| s.fixed().is_none()),
        },
        _ => false,
    }
}

// checker.ts:12812
pub(crate) fn lower_first(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

// checker.ts:12821
pub(crate) fn receiver_slot(decl: &P<FuncDecl>, arg_count: usize) -> usize {
    let params = generic_params(decl);
    let written: Vec<&P<Field>> = if arg_count == params.len() { params.iter().collect() } else { params.iter().filter(|p| !is_inferable(p)).collect() };
    written.iter().position(|p| !p.comptime).unwrap_or(0)
}

// checker.ts:12830
// Whether `x.name` is a member of a value of this type, as inferMember finds
// one: a field of a struct, also through one pointer, or what a slice, an
// array or a pointer to one has built in.
pub(crate) fn has_member(ty: &Ty, name: &str) -> bool {
    let u = unwrap(ty);
    let strukt = match &*u {
        ResolvedType::Pointer(p) => unwrap(&p.pointee),
        _ => u.clone(),
    };
    if let ResolvedType::Tuple(t) = &*strukt {
        if t.fields.iter().any(|f| f.name.as_deref() == Some(name)) {
            return true;
        }
    }
    let held = match &**ty {
        ResolvedType::Pointer(p) => p.pointee.clone(),
        _ => ty.clone(),
    };
    match &*held {
        ResolvedType::Slice(_) => name == "ptr" || name == "len" || name == "wid",
        // A many-pointer has no length: `len` is no member of it.
        ResolvedType::Array(a) => name == "ptr" || name == "wid" || (name == "len" && a.sizes.is_some()),
        _ => false,
    }
}

// checker.ts:12849
// A cast as the syntax tree has it, in the parentheses it is written in:
// what is said of one where the module's text is not known.
pub(crate) fn cast_text(e: &Expr) -> Option<String> {
    if let Some(grouped) = grouped_expr(e) {
        return cast_text(&grouped).map(|inner| format!("({inner})"));
    }
    let Expr::Cast(cast) = e else { return expr_text(e) };
    expr_text(&cast.expr).map(|inner| format!("{inner} as {}", type_text(&cast.ty)))
}

// checker.ts:12860
// An expression written out from the syntax tree, for a message: the usual
// forms only (names, members, indexing, calls, parentheses and decimal
// integers), null for anything else.
pub(crate) fn expr_text(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident(e) => Some(e.name.to_string()),
        Expr::Literal(e) => match &e.value {
            LiteralValue::Int { value, radix: 10 } => Some(value.to_string()),
            _ => None,
        },
        Expr::Group(_) | Expr::Tuple(_) => {
            let inner = grouped_expr(expr)?;
            Some(format!("({})", expr_text(&inner)?))
        }
        Expr::Index(e) => {
            let object = expr_text(&e.object);
            let index = expr_text(&e.index);
            Some(format!("{}[{}]", object?, index?))
        }
        Expr::Member(e) => {
            let member = match &e.member {
                MemberAccess::Field { name } => Some(name.to_string()),
                MemberAccess::Index { value } => Some(js_number(*value)),
                MemberAccess::Deref => Some("*".to_string()),
                MemberAccess::Type { ty: Type::Ref(t) } => Some(t.name.to_string()),
                MemberAccess::Type { .. } => None,
            };
            let object = expr_text(&e.object);
            Some(format!("{}.{}", object?, member?))
        }
        Expr::Call(e) => {
            let mut args: Vec<Option<String>> = Vec::new();
            for a in &e.args {
                args.push(match &a.value {
                    None => Some(format!("{}:", a.name.as_deref().unwrap_or("null"))),
                    Some(value) => {
                        let text = expr_text(value);
                        match &a.name {
                            None => text,
                            Some(name) => text.map(|t| format!("{name}: {t}")),
                        }
                    }
                });
            }
            let callee = expr_text(&e.callee)?;
            let args: Option<Vec<String>> = args.into_iter().collect();
            Some(format!("{callee}({})", args?.join(", ")))
        }
        _ => None,
    }
}

// checker.ts:12892
/// TypeScript `(call: AST.CallExpr) => AST.Type | null | undefined`:
/// `None` for undefined, `Some(None)` for null
pub(crate) type ApplyOf<'a> = dyn FnMut(&P<CallExpr>) -> Option<Option<Type>> + 'a;

// checker.ts:12895
// A length, a bound or a value argument as written, for a message: what
// exprText writes, and arithmetic.
pub(crate) fn length_text(expr: &Expr) -> String {
    let other = |expr: &Expr| expr_text(expr).unwrap_or_else(|| "...".to_string());
    match expr {
        Expr::Literal(e) => match &e.value {
            LiteralValue::Int { value, .. } => value.to_string(),
            _ => other(expr),
        },
        Expr::Binary(e) => format!("{} {} {}", length_text(&e.left), e.op, length_text(&e.right)),
        Expr::Unary(e) => format!("{}{}", e.op, length_text(&e.operand)),
        Expr::Group(_) | Expr::Tuple(_) => match grouped_expr(expr) {
            Some(inner) => format!("({})", length_text(&inner)),
            None => other(expr),
        },
        Expr::Sizeof(e) => format!("sizeof({})", type_text(&e.ty)),
        Expr::Annotation(e) => format!("{}:{}", length_text(&e.expr), type_text(&e.ty)),
        _ => other(expr),
    }
}

// checker.ts:12921
// A call argument read as a type, by its syntax alone: what could be written
// after a colon. Forms that only a type can have are already a TypeExpr; the
// rest are expressions that are also types (u32, (i32, i32)). Null for
// anything else: a variable, a literal, ().
// A capitalised name is read as a type unless it is a variant (`isVariant`,
// looked up where the argument is written): a type's, an enum's, a host
// type's, a type parameter's, or one that names nothing, which is then an
// unknown type where it is resolved.
pub(crate) fn type_of_arg(expr: &Expr, mut apply: Option<&mut ApplyOf<'_>>, mut is_variant: Option<&mut dyn FnMut(&str) -> bool>) -> Option<Type> {
    match expr {
        Expr::Type(e) => Some(e.ty.clone()),
        Expr::Ident(e) => {
            if starts_upper(&e.name) {
                if is_variant.as_mut().is_some_and(|f| f(&e.name)) {
                    return None;
                }
                return Some(Type::Ref(Rc::new(TypeRef { id: fresh_id(), span: e.span, name: e.name.clone() })));
            }
            if is_primitive_name(&e.name) {
                Some(Type::Primitive(Rc::new(PrimitiveType { id: fresh_id(), span: e.span, name: e.name.clone(), max: None, bound: None })))
            } else {
                None
            }
        }
        Expr::Tuple(e) => {
            if e.elements.is_empty() {
                return None;
            }
            // (u32) is u32, as a type in parentheses is anywhere.
            let only = &e.elements[0];
            if e.elements.len() == 1 && only.name.as_ref().is_none_or(|n| n.is_empty()) {
                return match &only.value {
                    Some(value) => type_of_arg(value, apply, is_variant),
                    None => None,
                };
            }
            let mut fields: Vec<P<Field>> = Vec::new();
            for el in &e.elements {
                let ty = match &el.value {
                    Some(value) => type_of_arg(value, rb!(apply), rb!(is_variant)),
                    None => None,
                }?;
                fields.push(Rc::new(Field { id: fresh_id(), span: el.span, ident: el.name.clone(), ty, comptime: false, ident_span: None }));
            }
            Some(Type::Composite(Rc::new(CompositeType { id: fresh_id(), span: e.span, fields })))
        }
        Expr::Call(e) => {
            if let Some(f) = apply.as_mut() {
                if let Some(applied) = f(e) {
                    return applied;
                }
            }
            // Vec(u32): a generic type applied, when every argument is a type.
            // A variant's constructor, Solid(Red), is a value.
            let Expr::Ident(callee) = &e.callee else { return None };
            if !starts_upper(&callee.name) || e.args.is_empty() {
                return None;
            }
            if is_variant.as_mut().is_some_and(|f| f(&callee.name)) {
                return None;
            }
            let mut args: Vec<TypeArg> = Vec::new();
            for arg in &e.args {
                let ty = match &arg.value {
                    Some(value) if arg.name.as_ref().is_none_or(|n| n.is_empty()) => type_of_arg(value, rb!(apply), rb!(is_variant)),
                    _ => None,
                }?;
                args.push(TypeArg::Type(ty));
            }
            Some(Type::Apply(Rc::new(TypeApply { id: fresh_id(), span: e.span, name: callee.name.clone(), args })))
        }
        Expr::Group(e) => {
            // (at: Pt) parses as the name `at` given the type Pt, in parentheses:
            // as a type it is the struct of that one field, as (v: f64) is.
            let Expr::Annotation(inner) = &e.expr else { return None };
            let Expr::Ident(name) = &inner.expr else { return None };
            let field = Rc::new(Field { id: fresh_id(), span: inner.span, ident: Some(name.name.clone()), ty: inner.ty.clone(), comptime: false, ident_span: None });
            Some(Type::Composite(Rc::new(CompositeType { id: fresh_id(), span: e.span, fields: vec![field] })))
        }
        _ => None,
    }
}

// checker.ts:12974
// Every type name written under an AST node, at any depth, applied or not:
// Pt, Vec(T), and the Slot(K) inside Set(Slot(K)).
pub(crate) fn type_uses(node: &AnyNode, found: &mut Vec<TypeUse>) {
    match node {
        AnyNode::TypeRef(t) => found.push(TypeUse::Ref(t.clone())),
        AnyNode::TypeApply(t) => found.push(TypeUse::Apply(t.clone())),
        _ => {}
    }
    for child in node.children() {
        type_uses(&child, found);
    }
}

// checker.ts:12986
// The applications among them: Vec(T), and the Slot(K) inside Set(Slot(K)).
pub(crate) fn type_applications(node: &AnyNode) -> Vec<P<TypeApply>> {
    let mut found = Vec::new();
    type_uses(node, &mut found);
    found
        .into_iter()
        .filter_map(|t| match t {
            TypeUse::Apply(t) => Some(t),
            TypeUse::Ref(_) => None,
        })
        .collect()
}

// checker.ts:12991
// How a generic type is applied, for a message: Vec(T), Pair(A, B)
pub(crate) fn type_func_form(decl: &P<TypeFuncDecl>) -> String {
    let params: Vec<&str> = decl.params.iter().map(|p| p.ident.as_deref().unwrap_or("")).collect();
    format!("{}({})", decl.ident, params.join(", "))
}

// checker.ts:12996
// A type as it was written, for a message
pub fn type_text(ty: &Type) -> String {
    match ty {
        Type::Primitive(t) => {
            if let Some(bound) = &t.bound {
                let text = length_text(bound);
                let bare = match bound {
                    Expr::Ident(_) => true,
                    Expr::Literal(l) => matches!(l.value, LiteralValue::Int { .. }),
                    _ => false,
                };
                return if bare { format!("{}#{text}", t.name) } else { format!("{}#({text})", t.name) };
            }
            match t.max {
                Some(max) => format!("{}#{}", t.name, js_number(max)),
                None => t.name.to_string(),
            }
        }
        Type::Ref(t) => t.name.to_string(),
        Type::Apply(t) => {
            let args: Vec<String> = t
                .args
                .iter()
                .map(|a| match a {
                    TypeArg::Value(v) => length_text(&v.value),
                    TypeArg::Type(a) => type_text(a),
                })
                .collect();
            format!("{}({})", t.name, args.join(", "))
        }
        Type::Bound(t) => type_to_string(&t.ty),
        Type::Pointer(t) => format!("{}*{}{}", flag_text(t.optional, "?"), flag_text(t.mutable, "mut "), type_text(&t.pointee)),
        Type::Indexed(t) => format!("{}[{}]{}{}", flag_text(t.optional, "?"), written_size(t), flag_text(t.mutable, "mut "), type_text(&t.element)),
        Type::Composite(t) => {
            let fields: Vec<String> = t.fields.iter().map(|f| format!("{}{}", field_label(f), type_text(&f.ty))).collect();
            format!("({})", fields.join(", "))
        }
        Type::Func(t) => format!("{} -> {}", type_text(&t.input), type_text(&t.output)),
        Type::ComptimeInt(t) => format!("int({})", t.value),
        Type::ComptimeFloat(t) => format!("float({})", js_number(t.value)),
        Type::TypeType(_) => "type".to_string(),
        Type::Host(_) => "host".to_string(),
        Type::Optional(t) => format!("?{}", type_text(&t.ty)),
    }
}

// `${flag ? text : ''}`
fn flag_text(flag: Option<bool>, text: &'static str) -> &'static str {
    if flag == Some(true) {
        text
    } else {
        ""
    }
}

// `(f.ident ? `${f.ident}: ` : '')`
fn field_label(f: &Field) -> String {
    match &f.ident {
        Some(ident) if !ident.is_empty() => format!("{ident}: "),
        _ => String::new(),
    }
}

// The size of a bracket type as typeText and shownTypeText write it
fn written_size(t: &IndexedType) -> String {
    if t.many_pointer == Some(true) {
        return "*".to_string();
    }
    match &t.size {
        IndexedSize::None => String::new(),
        IndexedSize::Numbers(sizes) => sizes.iter().map(|n| js_number(*n)).collect::<Vec<_>>().join("x"),
        IndexedSize::Inferred => "_".to_string(),
        IndexedSize::Expr => match &t.length {
            Some(length) => length_text(length),
            None => "...".to_string(),
        },
        IndexedSize::Number(n) => js_number(*n),
        IndexedSize::Comptime => "comptime".to_string(),
    }
}

// /^[A-Z]/.test(name)
fn starts_upper(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

// unknownNames(e), with nothing skipped
fn names_read(e: &Expr) -> Vec<P<IdentExpr>> {
    let mut found = Vec::new();
    unknown_names(&AnyNode::from(e), &mut found, None);
    found
}

// checker.ts:13039
// A type as it is shown (typeToString), from how it is written: one type in
// parentheses is that type, a function type is func(...) -> ..., and an
// array's framing is written, [!]T, [5x?]T. Where the instances of a
// generic's nested function differ, the generic's signature is shown so.
pub fn shown_type_text(ty: &Type) -> String {
    fn list(t: &Type) -> String {
        match t {
            Type::Composite(t) => {
                let fields: Vec<String> = t.fields.iter().map(|f| format!("{}{}", field_label(f), shown_type_text(&f.ty))).collect();
                format!("({})", fields.join(", "))
            }
            _ => format!("({})", shown_type_text(t)),
        }
    }
    match ty {
        Type::Composite(_) => {
            let inner = ungrouped_type(ty);
            if inner.id() == ty.id() {
                list(ty)
            } else {
                shown_type_text(&inner)
            }
        }
        Type::Func(t) => {
            let output = ungrouped_type(&t.output);
            let unit = matches!(&output, Type::Composite(c) if c.fields.is_empty());
            format!("func{}{}", list(&t.input), if unit { String::new() } else { format!(" -> {}", shown_type_text(&output)) })
        }
        Type::Apply(t) => {
            let args: Vec<String> = t
                .args
                .iter()
                .map(|a| match a {
                    TypeArg::Value(v) => length_text(&v.value),
                    TypeArg::Type(a) => shown_type_text(a),
                })
                .collect();
            format!("{}({})", t.name, args.join(", "))
        }
        Type::Pointer(t) => format!("{}*{}{}", flag_text(t.optional, "?"), flag_text(t.mutable, "mut "), shown_type_text(&t.pointee)),
        Type::Indexed(t) => {
            let size = written_size(t);
            let mut sizes: Vec<String> = Vec::new();
            if !size.is_empty() {
                sizes.push(size);
            }
            sizes.extend(t.specifiers.iter().map(|s| if *s == IndexSpecifier::Null { "!".to_string() } else { "?".to_string() }));
            format!("{}[{}]{}{}", flag_text(t.optional, "?"), sizes.join("x"), flag_text(t.mutable, "mut "), shown_type_text(&t.element))
        }
        Type::Optional(t) => format!("?{}", shown_type_text(&t.ty)),
        _ => type_text(ty),
    }
}

// checker.ts:13072
// A function's type as a comptime function parameter declares it: the types
// of its parameters and results, without their names. Several results keep
// theirs, which are what makes them the fields of a struct.
pub(crate) fn signature_text(ty: &Ty) -> String {
    let ResolvedType::Func(ty) = &**ty else { unreachable!("signatureText: not a function type") };
    let list = |fields: &[ResolvedField], names: bool| {
        fields
            .iter()
            .map(|f| match &f.name {
                Some(name) if names && !name.is_empty() => format!("{name}: {}", type_to_string(&f.ty)),
                _ => type_to_string(&f.ty),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let results = if ty.returns.len() == 1 { type_to_string(&ty.returns[0].ty) } else { format!("({})", list(&ty.returns, true)) };
    format!("({}) -> {results}", list(&ty.params, false))
}

// canonicalKey of a type that has one: TypeScript throws where it has none
fn key_of(t: &Ty) -> String {
    canonical_key(t).unwrap_or_else(|message| panic!("{message}"))
}

// checker.ts:13085
// Whether a function of the type `given` is what a comptime function
// parameter of the type `wanted` takes: the same type, the names of
// parameters and results aside, or one that differs only in how a struct
// result is written. `-> (sum: f64, n: u32)` lists as results the fields
// that `-> Acc(f64)` returns as one value; a call of either gives the same
// values, and what the first gives can be assigned where the second is expected.
pub(crate) fn same_signature(wanted: &Ty, given: &Ty) -> bool {
    if !has_own_type(wanted) || !has_own_type(given) {
        return false;
    }
    if key_of(wanted) == key_of(given) {
        return true;
    }
    let as_struct = |ty: &Ty| {
        let ResolvedType::Func(f) = &**ty else { unreachable!("sameSignature: not a function type") };
        let only = if f.returns.len() == 1 { Some(unwrap(&f.returns[0].ty)) } else { None };
        let result = match only {
            Some(only) if matches!(&*only, ResolvedType::Tuple(_)) => only,
            _ => tuple(f.returns.clone()),
        };
        key_of(&func(f.params.clone(), vec![field(None, result)]))
    };
    as_struct(wanted) == as_struct(given)
}

// checker.ts:13100
// The type of a tuple literal with names, as the struct `param` it meets
// has its fields: each element with a name is the field of that name, and
// each without one the field at its place (2.8), under the field's name.
// (y: int(2), x: u8) for a (x: u8, y: u8) is (x: u8, y: int(2)). A tuple
// that does not give each field once is given back as it is.
pub(crate) fn by_field_names(param: &Ty, arg: &Ty) -> Ty {
    let p = unwrap(param);
    let a = unwrap(arg);
    let (ResolvedType::Tuple(p), ResolvedType::Tuple(a)) = (&*p, &*a) else { return arg.clone() };
    if p.fields.len() != a.fields.len() {
        return arg.clone();
    }
    let given: Vec<Option<usize>> = p
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| a.fields.iter().position(|g| g.name.is_some() && g.name == f.name).or(if a.fields[i].name.is_none() { Some(i) } else { None }))
        .collect();
    let distinct: HashSet<usize> = given.iter().flatten().copied().collect();
    if given.iter().any(Option::is_none) || distinct.len() != given.len() {
        return arg.clone();
    }
    tuple(p.fields.iter().zip(&given).map(|(f, g)| f.with_type(a.fields[g.unwrap()].ty.clone())).collect())
}

// checker.ts:13115
// The type of an argument as the parameter it meets lays it out: a tuple
// literal gives a struct's fields by name, or by place where an element has
// no name (2.8), at any depth and behind &, so each of its parts is under the
// name of the field it gives. (n: u8, at: (y: int(1), x: int(2))) for a
// (at: Pt, n: u8) is (at: (x: int(2), y: int(1)), n: u8). What is no tuple
// literal, or does not give each field once, stays as it is.
pub(crate) fn laid_literal(expr: &Expr, param: &Ty, ty: &Ty) -> Ty {
    let value = ungrouped(expr);
    let p = unwrap(param);
    let t = unwrap(ty);
    if let (Expr::Unary(value), ResolvedType::Pointer(p), ResolvedType::Pointer(t)) = (&value, &*p, &*t) {
        if value.op == UnaryOp::AddrOf {
            return Rc::new(ResolvedType::Pointer(PointerRT { pointee: laid_literal(&value.operand, &p.pointee, &t.pointee), ..t.clone() }));
        }
    }
    let (Expr::Tuple(value), ResolvedType::Tuple(p), ResolvedType::Tuple(t)) = (&value, &*p, &*t) else { return ty.clone() };
    let n = p.fields.len();
    if t.fields.len() != n || value.elements.len() != n {
        return ty.clone();
    }
    let given: Vec<Option<usize>> = p
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| value.elements.iter().position(|e| e.name.is_some() && e.name == f.name).or(if value.elements[i].name.is_none() { Some(i) } else { None }))
        .collect();
    let distinct: HashSet<usize> = given.iter().flatten().copied().collect();
    if given.iter().any(Option::is_none) || distinct.len() != n {
        return ty.clone();
    }
    tuple(
        p.fields
            .iter()
            .zip(&given)
            .map(|(f, g)| {
                let g = g.unwrap();
                let element = &value.elements[g];
                let part = t.fields[g].ty.clone();
                f.with_type(match &element.value {
                    Some(value) => laid_literal(value, &f.ty, &part),
                    None => part,
                })
            })
            .collect(),
    )
}

// checker.ts:13144
// An argument's type with each untyped literal in it given the type of the
// part of the parameter it would be passed for: (u32, int(1)) for a
// (u64, u64) is (u32, u64), and the typed parts stay what they are. Only
// tuples and pointers are looked into; anything else untyped (an array
// literal) is the parameter's type, as a literal is. A pointer with an
// untyped literal in it is one to a literal (&(x, 1)), whose cell is laid out
// for the parameter: it is the parameter's kind of pointer.
pub(crate) fn literals_as(param: &Ty, arg: &Ty) -> Ty {
    if has_own_type(arg) {
        return arg.clone();
    }
    let a = unwrap(arg);
    let p = unwrap(param);
    match (&*a, &*p) {
        (ResolvedType::Tuple(a), ResolvedType::Tuple(p)) if a.fields.len() == p.fields.len() => {
            Rc::new(ResolvedType::Tuple(TupleRT { fields: a.fields.iter().zip(&p.fields).map(|(f, pf)| f.with_type(literals_as(&pf.ty, &f.ty))).collect() }))
        }
        (ResolvedType::Pointer(a), ResolvedType::Pointer(p)) => Rc::new(ResolvedType::Pointer(PointerRT { pointee: literals_as(&p.pointee, &a.pointee), ..p.clone() })),
        _ => param.clone(),
    }
}

// checker.ts:13159
// Whether a type is the recovery type, or what points to it, holds it or
// names it: a parameter `v: *Vex(u32)` whose type did not resolve, or one
// `v: *V` where `type V = Vex(u32)`. Nothing is said about its fields or
// elements either.
pub(crate) fn unresolved(ty: &Ty) -> bool {
    if is_recovery(ty) {
        return true;
    }
    match &**ty {
        ResolvedType::Named(t) => unresolved(&t.ty),
        ResolvedType::Pointer(t) => unresolved(&t.pointee),
        ResolvedType::Slice(t) => unresolved(&t.element),
        ResolvedType::Array(t) => unresolved(&t.element),
        _ => false,
    }
}

// checker.ts:13170
// Whether a type's own kind did not resolve: the recovery type, a name for
// it, or a pointer straight to one. An array, or a pointer to an array,
// whose element did not resolve is still one: its length and how it is held
// are known.
pub(crate) fn unresolved_kind(ty: &Ty) -> bool {
    if is_recovery(ty) {
        return true;
    }
    match &**ty {
        ResolvedType::Named(t) => unresolved_kind(&t.ty),
        ResolvedType::Pointer(t) => !matches!(&*unwrap(&t.pointee), ResolvedType::Array(_)) && unresolved(&t.pointee),
        // A slice of them says nothing more where it is indexed (its length is a
        // run-time value either way).
        ResolvedType::Slice(_) => unresolved(ty),
        _ => false,
    }
}

// checker.ts:13183
// A type that holds a refused part, with each such part taken to be what
// the type it meets has in that place: a refused value fits wherever it is
// used, and the rest of what holds it still has to fit ((-true, 1) meets
// (u8, bool) as (u8, int(1)), which does not; a []Nope meets a []u8 as one).
pub(crate) fn fill_refused(from: &Ty, to: &Ty) -> Ty {
    if is_recovery(from) {
        return to.clone();
    }
    if !holds_refused(from) {
        return from.clone();
    }
    let f = unwrap(from);
    let t = unwrap(to);
    match &*f {
        ResolvedType::Tuple(ft) => {
            let ResolvedType::Tuple(tt) = &*t else { return from.clone() };
            if tt.fields.len() != ft.fields.len() {
                return from.clone();
            }
            tuple(ft.fields.iter().zip(&tt.fields).map(|(field, to)| field.with_type(fill_refused(&field.ty, &to.ty))).collect())
        }
        ResolvedType::Pointer(fp) => {
            if let ResolvedType::Pointer(tp) = &*t {
                return Rc::new(ResolvedType::Pointer(PointerRT { pointee: fill_refused(&fp.pointee, &tp.pointee), ..fp.clone() }));
            }
            // *[N]T meets a []T as the slice it is
            let array = unwrap(&fp.pointee);
            if let (ResolvedType::Slice(ts), ResolvedType::Array(array)) = (&*t, &*array) {
                let pointee = Rc::new(ResolvedType::Array(ArrayRT { element: fill_refused(&array.element, &ts.element), sizes: array.sizes.clone() }));
                return Rc::new(ResolvedType::Pointer(PointerRT { pointee, ..fp.clone() }));
            }
            from.clone()
        }
        ResolvedType::Slice(fs) => match &*t {
            ResolvedType::Slice(SliceRT { element, .. }) | ResolvedType::Array(ArrayRT { element, .. }) => {
                Rc::new(ResolvedType::Slice(SliceRT { element: fill_refused(&fs.element, element), ..fs.clone() }))
            }
            _ => from.clone(),
        },
        ResolvedType::Array(fa) => match &*t {
            ResolvedType::Slice(SliceRT { element, .. }) | ResolvedType::Array(ArrayRT { element, .. }) => {
                Rc::new(ResolvedType::Array(ArrayRT { element: fill_refused(&fa.element, element), sizes: fa.sizes.clone() }))
            }
            _ => from.clone(),
        },
        ResolvedType::ComptimeArray(fa) => match &*t {
            ResolvedType::Array(ArrayRT { element, .. }) | ResolvedType::ComptimeArray(ComptimeArrayRT { element, .. }) => {
                Rc::new(ResolvedType::ComptimeArray(ComptimeArrayRT { element: fill_refused(&fa.element, element), count: fa.count }))
            }
            _ => from.clone(),
        },
        ResolvedType::ComptimeList(fl) => match &*t {
            ResolvedType::Array(ArrayRT { element, .. }) | ResolvedType::ComptimeArray(ComptimeArrayRT { element, .. }) => {
                Rc::new(ResolvedType::ComptimeList(ComptimeListRT { elements: fl.elements.iter().map(|e| fill_refused(e, element)).collect() }))
            }
            _ => from.clone(),
        },
        _ => from.clone(),
    }
}

// checker.ts:13216
// What constants next to a refused value are, as one: a constant number
// says nothing of the type (the refused value could be any number), so it is
// refused too; a tuple or an array literal of them is still a tuple or an
// array of that many, whose parts are refused. Null where they do not all
// have one shape, which is then their own mismatch.
pub(crate) fn refused_shape(types: &[Ty]) -> Option<Ty> {
    if types.iter().all(is_comptime_number) {
        return Some(recovery());
    }
    let first = &types[0];
    match &**first {
        ResolvedType::Tuple(first) => {
            let tuples: Vec<&TupleRT> = types
                .iter()
                .filter_map(|t| match &**t {
                    ResolvedType::Tuple(t) if t.fields.len() == first.fields.len() && t.fields.iter().zip(&first.fields).all(|(f, g)| f.name == g.name) => Some(t),
                    _ => None,
                })
                .collect();
            if tuples.len() != types.len() {
                return None;
            }
            let fields: Vec<Option<Ty>> =
                (0..first.fields.len()).map(|i| refused_shape(&tuples.iter().map(|t| t.fields[i].ty.clone()).collect::<Vec<_>>())).collect();
            let fields: Option<Vec<ResolvedField>> = first.fields.iter().zip(fields).map(|(f, ty)| ty.map(|ty| f.with_type(ty))).collect();
            fields.map(tuple)
        }
        ResolvedType::ComptimeArray(first) => {
            let arrays: Vec<&ComptimeArrayRT> = types
                .iter()
                .filter_map(|t| match &**t {
                    ResolvedType::ComptimeArray(t) if t.count == first.count => Some(t),
                    _ => None,
                })
                .collect();
            if arrays.len() != types.len() {
                return None;
            }
            let element = refused_shape(&arrays.iter().map(|a| a.element.clone()).collect::<Vec<_>>())?;
            Some(Rc::new(ResolvedType::ComptimeArray(ComptimeArrayRT { element, count: first.count })))
        }
        _ => None,
    }
}

// checker.ts:13235
// Whether a type is f32, a name for it too
pub(crate) fn is_f32(ty: Option<&Ty>) -> bool {
    ty.is_some_and(|ty| matches!(&*unwrap(ty), ResolvedType::Primitive(p) if p.name == PrimitiveName::F32))
}

// checker.ts:13242
// Whether a type is a pointer to a type that did not resolve, itself: what
// it points to may or may not be an array.
pub(crate) fn points_to_refused(ty: &Ty) -> bool {
    match &*unwrap(ty) {
        ResolvedType::Pointer(p) => is_recovery(&unwrap(&p.pointee)),
        _ => false,
    }
}

// checker.ts:13250
// Whether a value's type is a refused value's, or holds one: a tuple or an
// array literal with one among its fields or elements, as (-true, 1) and
// [-true, 1] are. Next to other values, it fits whatever they are.
pub(crate) fn holds_refused(ty: &Ty) -> bool {
    if unresolved(ty) {
        return true;
    }
    match &**ty {
        ResolvedType::Tuple(t) => t.fields.iter().any(|f| holds_refused(&f.ty)),
        ResolvedType::ComptimeArray(t) => holds_refused(&t.element),
        ResolvedType::ComptimeList(t) => t.elements.iter().any(holds_refused),
        _ => false,
    }
}

// checker.ts:13259
// Whether a type is a constant's, or a tuple's or array literal's of
// constants alone: it has no type of its own, nor any part of it.
pub(crate) fn only_constants(ty: &Ty) -> bool {
    if is_comptime_number(ty) {
        return true;
    }
    match &**ty {
        ResolvedType::Tuple(t) => t.fields.iter().all(|f| only_constants(&f.ty)),
        ResolvedType::ComptimeArray(t) => only_constants(&t.element),
        ResolvedType::ComptimeList(t) => t.elements.iter().all(only_constants),
        _ => false,
    }
}

// checker.ts:13268
// Whether a value of this type can decide a type parameter. An untyped literal
// (7, 0.5, [1, 2, 3]) has no type of its own: it takes the one it is used as.
pub(crate) fn has_own_type(ty: &Ty) -> bool {
    let t = unwrap_to_cut(ty);
    match &*t {
        ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_) | ResolvedType::ComptimeList(_) | ResolvedType::ComptimeArray(_) => false,
        ResolvedType::Tuple(t) => t.fields.iter().all(|f| has_own_type(&f.ty)),
        ResolvedType::Array(t) => has_own_type(&t.element),
        ResolvedType::Slice(t) => has_own_type(&t.element),
        ResolvedType::Pointer(t) => has_own_type(&t.pointee),
        ResolvedType::Func(t) => t.params.iter().all(|p| has_own_type(&p.ty)) && t.returns.iter().all(|r| has_own_type(&r.ty)),
        _ => true,
    }
}

// checker.ts:13293
// Whether a type has no values: (), which is also what a call of a function
// without a result has. Nothing can be passed for a parameter of this type, so
// a type parameter is never bound to it.
pub(crate) fn is_unit(ty: &Ty) -> bool {
    match &*unwrap(ty) {
        ResolvedType::Void => true,
        ResolvedType::Tuple(t) => t.fields.is_empty(),
        _ => false,
    }
}

// checker.ts:13302
// A type without the aliases that only rename it: an alias of a number, a
// pointer, a slice or another alias is replaced by what it names, at any
// depth. The alias of a struct or tuple stays, since its name is how the type
// is known.
pub(crate) fn plain(ty: &Ty) -> Ty {
    let plain_fields = |fields: &[ResolvedField]| -> Vec<ResolvedField> { fields.iter().map(|f| f.with_type(plain(&f.ty))).collect() };
    let same = |made: &[ResolvedField], fields: &[ResolvedField]| made.iter().zip(fields).all(|(f, g)| Rc::ptr_eq(&f.ty, &g.ty));
    match &**ty {
        ResolvedType::Named(t) => {
            if matches!(&*t.ty, ResolvedType::Tuple(_)) {
                return ty.clone();
            }
            plain(&t.ty)
        }
        ResolvedType::Pointer(t) => {
            let pointee = plain(&t.pointee);
            if Rc::ptr_eq(&pointee, &t.pointee) {
                ty.clone()
            } else {
                Rc::new(ResolvedType::Pointer(PointerRT { pointee, ..t.clone() }))
            }
        }
        ResolvedType::Slice(t) => {
            let element = plain(&t.element);
            if Rc::ptr_eq(&element, &t.element) {
                ty.clone()
            } else {
                Rc::new(ResolvedType::Slice(SliceRT { element, ..t.clone() }))
            }
        }
        ResolvedType::Array(t) => {
            let element = plain(&t.element);
            if Rc::ptr_eq(&element, &t.element) {
                ty.clone()
            } else {
                Rc::new(ResolvedType::Array(ArrayRT { element, sizes: t.sizes.clone() }))
            }
        }
        ResolvedType::Tuple(t) => {
            let fields = plain_fields(&t.fields);
            if same(&fields, &t.fields) {
                ty.clone()
            } else {
                tuple(fields)
            }
        }
        ResolvedType::Func(t) => {
            let params = plain_fields(&t.params);
            let returns = plain_fields(&t.returns);
            if same(&params, &t.params) && same(&returns, &t.returns) {
                ty.clone()
            } else {
                func(params, returns)
            }
        }
        _ => ty.clone(),
    }
}

// checker.ts:13335
// What a value's type is as a type argument: without a range the value was
// only known to lie in. A loop counter that is a u32#12 here decides u32, also
// as part of a tuple. A range someone wrote stays where a value cannot have
// picked it up: behind a pointer, in a slice, under a struct's name.
pub(crate) fn without_ranges(ty: &Ty) -> Ty {
    let u = unwrap(ty);
    if let ResolvedType::Primitive(u) = &*u {
        return if u.max.is_some() { primitive(u.name, None) } else { ty.clone() };
    }
    let ResolvedType::Tuple(t) = &**ty else { return ty.clone() };
    let fields: Vec<ResolvedField> = t.fields.iter().map(|f| f.with_type(without_ranges(&f.ty))).collect();
    if fields.iter().zip(&t.fields).all(|(f, g)| Rc::ptr_eq(&f.ty, &g.ty)) {
        ty.clone()
    } else {
        tuple(fields)
    }
}

// checker.ts:13344
// The error for a type too large to write out
pub(crate) fn too_large(name: &str) -> String {
    format!("type '{name}' is too large: written out in full it has more than {} parts", js_number(MAX_TYPE_PARTS))
}

// checker.ts:13349
// The names a type is made of where it stands, not those they are made of
pub(crate) fn type_names_in(ty: &Ty, found: &mut Vec<Str>) {
    match &**ty {
        ResolvedType::Named(t) => found.push(t.name.clone()),
        ResolvedType::ForwardRef(t) => found.push(t.name.clone()),
        ResolvedType::Pointer(t) => type_names_in(&t.pointee, found),
        ResolvedType::Slice(t) => type_names_in(&t.element, found),
        ResolvedType::Array(t) => type_names_in(&t.element, found),
        ResolvedType::Tuple(t) => {
            for f in &t.fields {
                type_names_in(&f.ty, found);
            }
        }
        ResolvedType::Func(t) => {
            for f in t.params.iter().chain(&t.returns) {
                type_names_in(&f.ty, found);
            }
        }
        _ => {}
    }
}

// checker.ts:13375
// Whether a type holds one of these forward references as a value: as itself,
// a field, an element of an array, at any depth, through the types it names.
// Behind a pointer or a slice it holds an address, not the value.
pub(crate) fn contains_by_value(ty: &Ty, refs: &[Ty], seen: &mut TySet) -> bool {
    if refs.iter().any(|r| Rc::ptr_eq(r, ty)) {
        return true;
    }
    if seen.contains(ty) {
        return false;
    }
    seen.insert(ty);
    match &**ty {
        ResolvedType::Named(t) => contains_by_value(&t.ty, refs, seen),
        ResolvedType::ForwardRef(t) => match t.target() {
            Some(target) => contains_by_value(&target, refs, seen),
            None => false,
        },
        ResolvedType::Tuple(t) => t.fields.iter().any(|f| contains_by_value(&f.ty, refs, seen)),
        ResolvedType::Array(t) => contains_by_value(&t.element, refs, seen),
        ResolvedType::Enum(t) => t.variants.iter().any(|v| v.fields.as_deref().unwrap_or(&[]).iter().any(|f| contains_by_value(&f.ty, refs, seen))),
        _ => false,
    }
}

// checker.ts:13398
// The name of a type that is referred to but not resolved yet, if there is
// one. A type that refers to itself keeps a forward reference inside its own
// alias; that one is resolved.
pub(crate) fn unresolved_name(ty: &Ty, inside: &[Str]) -> Option<String> {
    // TypeScript `if (name) return name`: an empty name is none
    fn first<'a>(mut fields: impl Iterator<Item = &'a ResolvedField>, inside: &[Str]) -> Option<String> {
        fields.find_map(|f| unresolved_name(&f.ty, inside).filter(|name| !name.is_empty()))
    }
    match &**ty {
        ResolvedType::ForwardRef(t) => {
            if t.target().is_some() || inside.iter().any(|n| *n == t.name) {
                None
            } else {
                Some(t.name.to_string())
            }
        }
        ResolvedType::Named(t) => {
            if inside.iter().any(|n| *n == t.name) {
                return None;
            }
            let mut within = inside.to_vec();
            within.push(t.name.clone());
            unresolved_name(&t.ty, &within)
        }
        ResolvedType::Pointer(t) => unresolved_name(&t.pointee, inside),
        ResolvedType::Array(t) => unresolved_name(&t.element, inside),
        ResolvedType::Slice(t) => unresolved_name(&t.element, inside),
        ResolvedType::Tuple(t) => first(t.fields.iter(), inside),
        ResolvedType::Func(t) => first(t.params.iter().chain(&t.returns), inside),
        _ => None,
    }
}

// checker.ts:13427
// Whether a parameter's declared type names a type parameter that nothing has
// decided yet.
pub(crate) fn mentions_unbound(ty: &Type, type_params: &[Str], bound: &IndexMap<Str, Ty>, mut expand: Option<&mut ExpandTypeApply<'_>>, expanding: &[Str]) -> bool {
    let open = |name: &str| type_params.iter().any(|p| &**p == name) && !bound.contains_key(name);
    // A value parameter is mentioned by a length or a bound, also in arithmetic
    let in_expr = |e: Option<&Expr>| e.is_some_and(|e| names_read(e).iter().any(|n| open(&n.name)));
    match ty {
        Type::Ref(t) => open(&t.name),
        Type::Optional(t) => mentions_unbound(&t.ty, type_params, bound, expand, expanding),
        Type::Pointer(t) => mentions_unbound(&t.pointee, type_params, bound, expand, expanding),
        Type::Indexed(t) => mentions_unbound(&t.element, type_params, bound, expand, expanding) || in_expr(t.length.as_ref()),
        Type::Primitive(t) => in_expr(t.bound.as_ref()),
        Type::Composite(t) => {
            for f in &t.fields {
                if mentions_unbound(&f.ty, type_params, bound, rb!(expand), expanding) {
                    return true;
                }
            }
            false
        }
        Type::Func(t) => mentions_unbound(&t.input, type_params, bound, rb!(expand), expanding) || mentions_unbound(&t.output, type_params, bound, expand, expanding),
        Type::Apply(t) => {
            // Seen through, where the generic type is known: Tagged(T) mentions T
            // only if a field of Tagged is made of it. Inside its own body a
            // generic type that refers to itself, the same application again, is
            // read by its arguments; Vec(T) inside Vec(Vec(T)) is another one.
            let applied = type_text(ty);
            let body = if expanding.iter().any(|e| **e == *applied) { None } else { expand.as_mut().and_then(|f| f(t)) };
            if let Some(body) = body {
                let mut inside = expanding.to_vec();
                inside.push(Str::from(applied));
                return mentions_unbound(&body, type_params, bound, expand, &inside);
            }
            for a in &t.args {
                let mentioned = match a {
                    TypeArg::Value(v) => in_expr(Some(&v.value)),
                    TypeArg::Type(a) => mentions_unbound(a, type_params, bound, rb!(expand), expanding),
                };
                if mentioned {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

// checker.ts:13467
// The lengths, bounds and value arguments written in a signature's types
pub(crate) fn signature_lengths(node: &AnyNode, found: &mut Vec<Expr>) {
    match node {
        AnyNode::IndexedType(n) => found.extend(n.length.clone()),
        AnyNode::PrimitiveType(n) => found.extend(n.bound.clone()),
        AnyNode::ValueArg(n) => found.push(n.value.clone()),
        _ => {}
    }
    for (key, child) in node.entries() {
        if key != "length" && key != "bound" {
            signature_lengths(&child, found);
        }
    }
}

// checker.ts:13482
// The value parameter a length decides: one that is the parameter's name
// alone, [n] (D5). Arithmetic, [n * 2], decides nothing.
pub(crate) fn length_name(ty: &P<IndexedType>) -> Option<String> {
    if ty.size != IndexedSize::Expr {
        return None;
    }
    match ungrouped(ty.length.as_ref()?) {
        Expr::Ident(length) => Some(length.name.to_string()),
        _ => None,
    }
}

// checker.ts:13490
/// TypeScript `(applied: AST.TypeApply) => AST.Type | null`
pub(crate) type ExpandTypeApply<'a> = dyn FnMut(&P<TypeApply>) -> Option<Type> + 'a;

// checker.ts:13496
// Lays a parameter's declared type over its argument's type and binds the type
// parameters it finds. It looks through the conversions an argument gets
// anyway (*mut to *, an array pointer to a slice) and only binds: whether the
// argument fits is decided afterwards, by the ordinary argument check.
pub(crate) fn match_type(pattern: &Type, actual: &Ty, type_params: &[Str], bound: &mut IndexMap<Str, Ty>, value: bool, mut expand: Option<&mut ExpandTypeApply<'_>>, expanding: &[Str]) {
    let u = unwrap(actual);
    let is_param = |name: &str| type_params.iter().any(|p| &**p == name);
    match pattern {
        Type::Ref(pattern) => {
            // A later argument never re-decides, and () decides nothing, nor does
            // an untyped literal, also where it is a part of a typed tuple.
            if !is_param(&pattern.name) || bound.contains_key(&*pattern.name) || is_unit(actual) || !has_own_type(actual) {
                return;
            }
            // `value`: nothing but tuples lies between the argument and this part
            // of it, so it is a value the argument holds, not memory it points to.
            bound.insert(pattern.name.clone(), if value { without_ranges(actual) } else { actual.clone() });
        }
        Type::Optional(pattern) => {
            // ?T laid over a host reference, a pointer or a slice, optional or not,
            // gives T the plain one. Over anything else it gives T that type, which
            // ?T then says has no none.
            if let ResolvedType::Host(host) = &*u {
                match_type(&pattern.ty, &host_ref(&host.name, None), type_params, bound, value, expand, expanding);
            } else {
                let inner = if is_optional(&u) { unwrap_optional(&u) } else { actual.clone() };
                match_type(&pattern.ty, &inner, type_params, bound, value, expand, expanding);
            }
        }
        Type::Pointer(pattern) => {
            // A many-pointer is not a pointer to something T could be: what it
            // points to is an array of unknown length, which is no type by itself.
            // Only [*]T matches it.
            if let ResolvedType::Pointer(up) = &*u {
                if !matches!(&*up.pointee, ResolvedType::Array(a) if a.sizes.is_none()) {
                    match_type(&pattern.pointee, &up.pointee, type_params, bound, false, expand, expanding);
                }
            }
        }
        Type::Indexed(pattern) => {
            // [n] laid over an array of one length gives n that length: a value
            // array, or the array a pointer points to. A slice, a many-pointer, a
            // framed or packed array has no such length.
            if let Some(length) = length_name(pattern) {
                if is_param(&length) && !bound.contains_key(length.as_str()) {
                    if let ResolvedType::Array(a) = &*u {
                        if let Some(n) = a.value_length() {
                            bound.insert(Str::from(length), comptime_int(BigInt::from_f64(n).unwrap_or_default(), false));
                        }
                    }
                }
            }
            let element = match &*u {
                ResolvedType::Slice(s) => Some(s.element.clone()),
                ResolvedType::Array(a) => Some(a.element.clone()),
                _ => pointee_array(&u).and_then(|a| a.as_array().map(|a| a.element.clone())),
            };
            if let Some(element) = element {
                match_type(&pattern.element, &element, type_params, bound, false, expand, expanding);
            }
        }
        Type::Composite(fields) => {
            let ungrouped = ungrouped_type(pattern);
            if ungrouped.id() != pattern.id() {
                match_type(&ungrouped, actual, type_params, bound, value, expand, expanding);
            } else if let ResolvedType::Tuple(ut) = &*u {
                if ut.fields.len() == fields.fields.len() {
                    // A field is laid over the argument's field of its name, which a
                    // tuple literal with names gives in any order, or else over the
                    // one at its place.
                    for (i, f) in fields.fields.iter().enumerate() {
                        let named = match &f.ident {
                            Some(ident) if !ident.is_empty() => ut.fields.iter().find(|g| g.name.as_ref() == Some(ident)),
                            _ => None,
                        };
                        let part = named.unwrap_or(&ut.fields[i]).ty.clone();
                        match_type(&f.ty, &part, type_params, bound, value, rb!(expand), expanding);
                    }
                }
            }
        }
        Type::Func(pattern) => {
            // The types of a function's parameters and results are written by
            // someone, like what stands behind a pointer: they bind as they are.
            let ResolvedType::Func(uf) = &*u else { return };
            for (written, fields) in [(&pattern.input, &uf.params), (&pattern.output, &uf.returns)] {
                let types: Vec<Type> = match written {
                    Type::Composite(c) => c.fields.iter().map(|f| f.ty.clone()).collect(),
                    _ => vec![written.clone()],
                };
                if types.len() != fields.len() {
                    continue;
                }
                for (t, f) in types.iter().zip(fields.iter()) {
                    match_type(t, &f.ty, type_params, bound, false, rb!(expand), expanding);
                }
            }
        }
        Type::Apply(apply) => {
            // A generic type is seen through: its body is laid over the argument,
            // however the argument's type was written.
            // Inside its own body, a generic type that refers to itself, the same
            // application again, has bound all it can already; Vec(T) inside
            // Vec(Vec(T)) is another one, and binds T.
            let applied = type_text(pattern);
            let body = if expanding.iter().any(|e| **e == *applied) { None } else { expand.as_mut().and_then(|f| f(apply)) };
            if let Some(body) = body {
                let mut inside = expanding.to_vec();
                inside.push(Str::from(applied));
                match_type(&body, actual, type_params, bound, value, expand, &inside);
            }
        }
        _ => {}
    }
}

// checker.ts:13591
pub(crate) fn bind_types(of: &P<FuncDecl>, params: &[P<Field>], values: &[ComptimeValue], delta: Offset, signature_only: bool) -> P<FuncDecl> {
    let mut bound: IndexMap<Str, Ty> = IndexMap::default();
    for (p, value) in params.iter().zip(values) {
        let ident = p.ident.clone().unwrap_or_else(|| Str::from(""));
        match value {
            ComptimeValue::Type { ty } => {
                bound.insert(ident, ty.clone());
            }
            ComptimeValue::Int { value } => {
                bound.insert(ident, comptime_int(value.clone(), false));
            }
            _ => {}
        }
    }
    let mut subst = bound_subst(&bound);
    // part: { ...of, signature: cloneAst(of.signature, delta, subst) }, the
    // generic's own body and span
    let decl = if signature_only {
        Rc::new(FuncDecl {
            id: fresh_id(),
            span: of.span,
            inline: of.inline,
            ident: of.ident.clone(),
            ident_span: of.ident_span,
            signature: clone_signature(&of.signature, delta, &mut subst, None),
            body: of.body.clone(),
        })
    } else {
        clone_func_decl(of, delta, &mut subst, None)
    };
    // input.fields = input.fields.filter((f) => !f.comptime): the copy's
    // parameter list is made again without them, the node it is
    let Type::Composite(input) = &decl.signature.input else { return decl };
    let input = Type::Composite(Rc::new(CompositeType {
        id: input.id,
        span: input.span,
        fields: input.fields.iter().filter(|f| !f.comptime).cloned().collect(),
    }));
    let signature = Rc::new(FuncSignature { id: decl.signature.id, span: decl.signature.span, input, output: decl.signature.output.clone() });
    Rc::new(FuncDecl { id: decl.id, span: decl.span, inline: decl.inline, ident: decl.ident.clone(), ident_span: decl.ident_span, signature, body: decl.body.clone() })
}

/// The declaration under another name: TypeScript `decl.ident = name`, which
/// instantiate does to the copy bindTypes made. The node it was (its id).
pub(crate) fn with_ident(decl: &P<FuncDecl>, ident: &str) -> P<FuncDecl> {
    Rc::new(FuncDecl {
        id: decl.id,
        span: decl.span,
        inline: decl.inline,
        ident: Some(Str::from(ident)),
        ident_span: decl.ident_span,
        signature: decl.signature.clone(),
        body: decl.body.clone(),
    })
}

// checker.ts:13607
/// The marks of a literal: TypeScript `{ mut?: boolean; dataId?: number }`.
/// A tuple has no `data_id`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LiteralMarks {
    pub mutable: bool,
    pub data_id: Option<Offset>,
}

// checker.ts:13608
// The marks the checker leaves on the literals of an expression (that it is
// writable data, and which data entry it is), to put them back as they were.
pub(crate) fn literal_marks(node: &AnyNode, skip: &mut dyn FnMut(&P<CallExpr>) -> bool, found: &mut Vec<(Expr, LiteralMarks)>) {
    match node {
        AnyNode::CallExpr(call) => {
            if skip(call) {
                return;
            }
        }
        AnyNode::LiteralExpr(n) => found.push((Expr::Literal(n.clone()), LiteralMarks { mutable: n.mutable.get(), data_id: n.data_id.get() })),
        AnyNode::ArrayExpr(n) => found.push((Expr::Array(n.clone()), LiteralMarks { mutable: n.mutable.get(), data_id: n.data_id.get() })),
        AnyNode::RepeatExpr(n) => found.push((Expr::Repeat(n.clone()), LiteralMarks { mutable: n.mutable.get(), data_id: n.data_id.get() })),
        AnyNode::TupleExpr(n) => found.push((Expr::Tuple(n.clone()), LiteralMarks { mutable: n.mutable.get(), data_id: None })),
        _ => {}
    }
    for child in node.children() {
        literal_marks(&child, skip, found);
    }
}

// checker.ts:13627
pub const TEST_EXPORT_PREFIX: &str = "test:";

/// An entry of `tests_to_run`
pub struct TestToRun {
    pub decl: P<TestDecl>,
    pub export_name: String,
    pub title: String,
}

// checker.ts:13636
pub fn tests_to_run(items: &[Declaration]) -> Vec<TestToRun> {
    fn visit(decl: &P<TestDecl>, path: &str, title: &str, found: &mut Vec<TestToRun>) {
        let own = match &decl.name {
            Some(name) if !name.is_empty() => {
                let joined = if path.is_empty() { name.to_string() } else { format!("{path}__{name}") };
                joined.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
            }
            _ => path.to_string(),
        };
        let own_title = match &decl.name {
            Some(name) if !name.is_empty() => {
                if title.is_empty() {
                    name.to_string()
                } else {
                    format!("{title} > {name}")
                }
            }
            _ => title.to_string(),
        };
        let mut nested = 0;
        for child in &decl.children {
            if let TestItem::Test(child) = child {
                nested += 1;
                visit(child, &own, &own_title, found);
            }
        }
        if nested == 0 && decl.name.as_ref().is_some_and(|n| !n.is_empty()) {
            found.push(TestToRun { decl: decl.clone(), export_name: format!("{TEST_EXPORT_PREFIX}{own}"), title: own_title });
        }
    }
    let mut found = Vec::new();
    for item in items {
        if let Declaration::Test(decl) = item {
            visit(decl, "", "", &mut found);
        }
    }
    found
}

// checker.ts:13652
// Text of at most `max` characters, cut with ... after it where it is longer:
// cut between characters, never inside a surrogate pair or an escape of a
// spelled string (\u{1F600}, \n, \"), which a test's name holds
pub(crate) fn shortened(text: &str, max: usize) -> String {
    if utf16_len(text) as usize <= max {
        return text.to_string();
    }
    // /\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[\s\S]/gu
    let chars: Vec<char> = text.chars().collect();
    let hex = |i: usize| chars.get(i).is_some_and(|c| c.is_ascii_hexdigit());
    let mut kept = String::new();
    let mut kept_len = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let mut end = i + 1;
        if chars[i] == '\\' {
            if chars.get(i + 1) == Some(&'u') && chars.get(i + 2) == Some(&'{') {
                let mut j = i + 3;
                while hex(j) {
                    j += 1;
                }
                if j > i + 3 && chars.get(j) == Some(&'}') {
                    end = j + 1;
                }
            }
            if end == i + 1 && chars.get(i + 1) == Some(&'x') && hex(i + 2) && hex(i + 3) {
                end = i + 4;
            }
            if end == i + 1 && chars.get(i + 1).is_some_and(|c| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')) {
                end = i + 2;
            }
        }
        let unit: String = chars[i..end].iter().collect();
        let unit_len = utf16_len(&unit) as usize;
        // kept.length + unit.length > max - 3
        if kept_len + unit_len + 3 > max {
            break;
        }
        kept.push_str(&unit);
        kept_len += unit_len;
        i = end;
    }
    format!("{kept}...")
}

// checker.ts:13670
pub fn test_ids(items: &[Declaration]) -> NodeMap<P<TestDecl>, Str> {
    fn visit(decl: &P<TestDecl>, ids: &mut NodeMap<P<TestDecl>, Str>) {
        let id = format!("__test{}", ids.len() + 1);
        ids.insert(decl, Str::from(id));
        for child in &decl.children {
            if let TestItem::Test(child) = child {
                visit(child, ids);
            }
        }
    }
    let mut ids = NodeMap::new();
    for item in items {
        if let Declaration::Test(decl) = item {
            visit(decl, &mut ids);
        }
    }
    ids
}

// checker.ts:13683
pub(crate) fn instance_name(generic: &str, key: &str, site: Option<&str>, taken: &mut dyn FnMut(&str) -> bool) -> String {
    let suffix = match site {
        None => ">".to_string(),
        Some(site) => format!(">@{site}"),
    };
    keyed_name(&format!("{generic}<"), key, &suffix, taken)
}

// checker.ts:13691
// A name made of a prefix, a key of types and a suffix: an instance's
// (max<u32>), and that of a function that shares its name (hash:''u8). The
// key of a large struct type runs to kilobytes, so a long one is cut and told
// apart by a hash of the whole.
pub(crate) fn keyed_name(prefix: &str, key: &str, suffix: &str, taken: &mut dyn FnMut(&str) -> bool) -> String {
    let units: Vec<u16> = key.encode_utf16().collect();
    if units.len() <= MAX_NAME_KEY {
        return format!("{prefix}{key}{suffix}");
    }
    // FNV-1a, 32 bits from each end of the key
    let hash = |text: &[u16]| {
        let mut h: u32 = 0x811c9dc5;
        for &unit in text {
            h = (h ^ unit as u32).wrapping_mul(0x01000193);
        }
        format!("{h:08x}")
    };
    let reversed: Vec<u16> = key.chars().rev().collect::<String>().encode_utf16().collect();
    let short = format!("{prefix}{}~{}{}", String::from_utf16_lossy(&units[..MAX_NAME_KEY / 2]), hash(&units), hash(&reversed));
    // Two keys with one hash would be one name: number them apart.
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{short}{suffix}") } else { format!("{short}~{n}{suffix}") };
        if !taken(&name) {
            return name;
        }
        n += 1;
    }
}

// checker.ts:13710
// The parameter types of a function as one key: two functions may share a
// name when theirs differ. A type that is no type of a value (int(5), written
// out as a parameter's) has no canonical key and is told apart as it reads.
pub(crate) fn params_key(ty: &Ty) -> String {
    let ResolvedType::Func(ty) = &**ty else { unreachable!("paramsKey: not a function type") };
    ty.params.iter().map(|p| wat_safe(&if has_own_type(&p.ty) { key_of(&p.ty) } else { type_to_string(&p.ty) })).collect::<Vec<_>>().join("|")
}

// checker.ts:13714
pub(crate) fn params_text(ty: &Ty) -> String {
    let ResolvedType::Func(ty) = &**ty else { unreachable!("paramsText: not a function type") };
    ty.params.iter().map(|p| type_to_string(&p.ty)).collect::<Vec<_>>().join(", ")
}

// checker.ts:13720
pub fn declared_name(name: &str) -> String {
    // An import that cannot be called is known with a % first (callableName)
    let written = name.strip_prefix('%').unwrap_or(name);
    match written.find(':') {
        Some(cut) => written[..cut].to_string(),
        None => written.to_string(),
    }
}

// checker.ts:13731
// A source import's path as one spelling of it, where there is no file to
// resolve it from: ./lib, ./lib.ents and ./sub/../lib.ents are one file. It
// starts with ./, ../ or / as a source import's path does, so that no host
// module's name ("lib.ents") is one of its spellings (7.1).
pub(crate) fn spelled_alike(module: &str) -> String {
    let normal = posix_normalize(module);
    let path = if normal == ".." || normal.starts_with("../") || normal.starts_with('/') { normal } else { format!("./{normal}") };
    if path.ends_with(".ents") {
        path
    } else {
        format!("{path}.ents")
    }
}

// Node's `path.posix.normalize`: a trailing slash stays
fn posix_normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            part => parts.push(part),
        }
    }
    let mut joined = parts.join("/");
    if joined.is_empty() {
        if absolute {
            return "/".to_string();
        }
        return if trailing { "./".to_string() } else { ".".to_string() };
    }
    if trailing {
        joined.push('/');
    }
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

// checker.ts:13739
// Whether a function an import brings in without a local name can be called
// by the import's name: whether that is an identifier (7.1)
pub fn is_callable_name(name: &str) -> bool {
    use unicode_general_category::{get_general_category, GeneralCategory::*};
    // /^[a-z][\p{L}0-9_-]*$/u
    let mut chars = name.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_lowercase()) {
        return false;
    }
    chars.all(|c| {
        c.is_ascii_digit()
            || c == '_'
            || c == '-'
            || matches!(get_general_category(c), UppercaseLetter | LowercaseLetter | TitlecaseLetter | ModifierLetter | OtherLetter)
    })
}

// checker.ts:13747
// The name the checker knows a function import by: its local name, or the
// import's where that can be called, and otherwise the import's with a %
// first, which no declaration, nested function's path, instance or test's
// function has (see isCallableName)
pub fn callable_name(item: &P<ImportItem>) -> String {
    if let ImportItemKind::Func(f) = &item.item {
        if let Some(ident) = &f.ident {
            if !ident.is_empty() {
                return ident.to_string();
            }
        }
    }
    if is_callable_name(&item.name) {
        item.name.to_string()
    } else {
        format!("%{}", item.name)
    }
}

// checker.ts:13753
// A number literal as it would be written, for a message
pub(crate) fn literal_text(grouped: &Expr) -> Option<String> {
    let Expr::Literal(expr) = ungrouped(grouped) else { return None };
    match &expr.value {
        LiteralValue::Int { value, .. } => Some(value.to_string()),
        LiteralValue::Float { value, .. } => {
            // Number.isInteger(v) ? v.toFixed(1) : String(v)
            if value.is_finite() && value.fract() == 0.0 {
                if value.abs() >= 1e21 {
                    Some(js_number(*value))
                } else if *value == 0.0 {
                    Some("0.0".to_string())
                } else {
                    Some(format!("{value:.1}"))
                }
            } else {
                Some(js_number(*value))
            }
        }
        _ => None,
    }
}

// checker.ts:13766
thread_local! {
    // TypeScript: a WeakMap<AST.FuncDecl | AST.TypeFuncDecl, Set<string>>, a
    // cache; here by the declaration's id, kept for the life of the thread.
    static DECLARED_NAMES: RefCell<HashMap<NodeId, Rc<IndexSet<Str>>>> = RefCell::new(HashMap::default());
}

// checker.ts:13767
// The names a function declares for itself: parameters, results and locals.
// The editor asks this of every name it shows in a generic: it is read off
// the declaration once.
pub fn local_names(decl: &P<FuncDecl>) -> Rc<IndexSet<Str>> {
    if let Some(names) = DECLARED_NAMES.with(|d| d.borrow().get(&decl.id).cloned()) {
        return names;
    }
    let names = Rc::new(names_in(decl).locals);
    DECLARED_NAMES.with(|d| d.borrow_mut().insert(decl.id, names.clone()));
    names
}

// checker.ts:13781
// The generic function around `offset` that declares `name` for itself: a
// parameter, a type parameter, a result or a local. Such a name is in no
// table of names, so looked up by name alone it would be taken for whatever
// else is spelled the same: a global, another function's local, a builtin.
// A generic type declares its type parameters and the fields of its body.
pub fn generic_declaring(module: &Module, offset: Offset, name: &str) -> Option<GenericDecl> {
    for decl in &module.decls {
        let (span, func, type_func) = match decl {
            Declaration::Export(e) => match &e.item {
                ExportItem::Func(f) => (f.span, Some(f), None),
                ExportItem::TypeFunc(t) => (t.span, None, Some(t)),
                item => (item.span(), None, None),
            },
            Declaration::Func(f) => (f.span, Some(f), None),
            Declaration::TypeFunc(t) => (t.span, None, Some(t)),
            item => (item.span(), None, None),
        };
        if offset < span.start || offset >= span.end {
            continue;
        }
        if let Some(item) = func {
            if is_generic_decl(item) {
                return if local_names(item).contains(name) { Some(GenericDecl::Func(item.clone())) } else { None };
            }
        }
        if let Some(item) = type_func {
            let names = match DECLARED_NAMES.with(|d| d.borrow().get(&item.id).cloned()) {
                Some(names) => names,
                None => {
                    let mut found = IndexSet::default();
                    field_names(&AnyNode::List(vec![AnyNode::list(&item.params), AnyNode::from(&item.body)]), &mut found);
                    let names = Rc::new(found);
                    DECLARED_NAMES.with(|d| d.borrow_mut().insert(item.id, names.clone()));
                    names
                }
            };
            return if names.contains(name) { Some(GenericDecl::TypeFunc(item.clone())) } else { None };
        }
    }
    None
}

// checker.ts:13803
// Whether the name that starts at `offset` was read as a name of the module:
// the checker recorded it as a use of one. In a generic that declares a
// variable of that name it is still the module's outside the variable's
// scope: a loop variable named like a function hides it in the loop's body
// only, and after the loop the name calls the function.
pub fn read_as_module_name(check: &TypeCheckResult, offset: Offset) -> bool {
    let Some(def) = check.symbol_refs.get(&offset) else { return false };
    check.symbol_def_offsets.values().any(|at| at == def)
}

// checker.ts:13818
// Whether the name that starts at `offset` is a field's: in a type written
// out (`type Pt = (x: i32)`, a parameter of a function type), after a point
// (`p.x`, but not the name of a method called), or naming an argument or a
// part of a pattern (`Pt(x: 1)`, `let (x: a) = p`). A field is in no table of
// names, so looked up by name it would be taken for whatever else is spelled
// the same: a global, another function's parameter. A parameter of a
// function is a Field too, and is found where it is defined before this is
// asked.
pub fn field_named_at(module: &Module, offset: Offset) -> bool {
    fn visit(node: &AnyNode, offset: Offset, called: &mut HashSet<NodeId>) -> bool {
        if let Some(span) = node.span() {
            if offset < span.start || offset >= span.end {
                return false;
            }
        }
        match node {
            AnyNode::Field(n) => {
                if n.ident.is_some() && n.ident_span.unwrap_or(n.span).start == offset {
                    return true;
                }
            }
            AnyNode::CallExpr(n) => {
                called.insert(n.callee.id());
            }
            AnyNode::MemberExpr(n) => {
                if let MemberAccess::Field { name } = &n.member {
                    if !called.contains(&n.id) && n.span.end == offset + utf16_len(name) {
                        return true;
                    }
                }
            }
            AnyNode::Arg(n) => {
                if n.name.is_some() && n.value.is_some() && n.span.start == offset {
                    return true;
                }
            }
            AnyNode::PatternElement(e) => {
                // (x: a): x is the field, a the variable. In (x:) the name is both.
                if let PatternElementKind::Named { binding: Some(_), span, .. } = e.kind() {
                    if span.start == offset {
                        return true;
                    }
                }
            }
            _ => {}
        }
        node.children().iter().any(|child| visit(child, offset, called))
    }
    visit(&AnyNode::list(&module.decls), offset, &mut HashSet::default())
}

// checker.ts:13860
// Tuples written out with the same fields (by place, or all by name in any
// order), with a field that is a pointer to a fixed array of other lengths in
// each (strings of other lengths): that field as a slice of the arrays'
// element, in each of them, writable if each pointer is (see settleTuples).
// Other types are given back as they are.
pub(crate) fn arrays_of_other_lengths_as_slices(types: &[Ty]) -> Vec<Ty> {
    let tuples: Option<Vec<&TupleRT>> = types.iter().map(|t| t.as_tuple()).collect();
    let Some(tuples) = tuples else { return types.to_vec() };
    let Some(&first) = tuples.first() else { return types.to_vec() };
    let distinct: HashSet<&Option<Str>> = first.fields.iter().map(|f| &f.name).collect();
    let by_name = first.fields.iter().all(|f| f.name.is_some()) && distinct.len() == first.fields.len();
    // Where each of the first tuple's fields is in each tuple.
    let places: Vec<Vec<Option<usize>>> = tuples
        .iter()
        .map(|t| {
            first
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    if t.fields.len() != first.fields.len() {
                        None
                    } else if t.fields[i].name == f.name {
                        Some(i)
                    } else if by_name {
                        t.fields.iter().position(|g| g.name == f.name)
                    } else {
                        None
                    }
                })
                .collect()
        })
        .collect();
    if places.iter().any(|p| p.iter().any(Option::is_none)) {
        return types.to_vec();
    }
    let places: Vec<Vec<usize>> = places.into_iter().map(|p| p.into_iter().flatten().collect()).collect();
    // { element, size, mutable }
    let array = |t: &Ty| -> Option<(Ty, f64, bool)> {
        let p = unwrap(t);
        let ResolvedType::Pointer(p) = &*p else { return None };
        let a = unwrap(&p.pointee);
        let ResolvedType::Array(a) = &*a else { return None };
        a.value_length().map(|size| (a.element.clone(), size, p.mutable))
    };
    let sliced: Vec<Option<Ty>> = (0..first.fields.len())
        .map(|i| {
            let arrays: Option<Vec<(Ty, f64, bool)>> = tuples.iter().enumerate().map(|(k, t)| array(&t.fields[places[k][i]].ty)).collect();
            let arrays = arrays?;
            let a0 = &arrays[0];
            if arrays.iter().all(|a| a.1 == a0.1) || !arrays.iter().all(|a| type_equals(&a.0, &a0.0)) {
                return None;
            }
            Some(slice(a0.0.clone(), arrays.iter().all(|a| a.2), None))
        })
        .collect();
    if sliced.iter().all(Option::is_none) {
        return types.to_vec();
    }
    tuples
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let mut fields = t.fields.clone();
            for (i, s) in sliced.iter().enumerate() {
                if let Some(s) = s {
                    let at = places[k][i];
                    fields[at] = field(fields[at].name.as_deref(), s.clone());
                }
            }
            tuple(fields)
        })
        .collect()
}

/// An entry of `for_names`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForName {
    pub name: Str,
    pub offset: Offset,
    pub index: bool,
}

// checker.ts:13893
pub fn for_names(binding: &P<ForBinding>) -> Vec<ForName> {
    let (span, value) = (binding.span, &binding.value);
    match &binding.index {
        None => vec![ForName { name: value.clone(), offset: span.start, index: false }],
        Some(index) => vec![
            ForName { name: value.clone(), offset: span.end - crate::utils::utf16_len(value), index: false },
            ForName { name: index.clone(), offset: span.start, index: true },
        ],
    }
}

// checker.ts:13901
pub fn named_part_at(element: &PatternElement) -> Offset {
    match element.kind() {
        PatternElementKind::Named { binding: None, span, .. } => span.start,
        PatternElementKind::Named { binding: Some(binding), span, .. } => span.end - crate::utils::utf16_len(binding),
        PatternElementKind::Positional { .. } => unreachable!("namedPartAt: a positional element"),
    }
}

// checker.ts:13906
// The generic function whose declaration `offset` lies in
pub fn generic_around(module: &Module, offset: Offset) -> Option<P<FuncDecl>> {
    for decl in &module.decls {
        let func = match decl {
            Declaration::Func(f) => Some(f),
            Declaration::Export(e) => match &e.item {
                ExportItem::Func(f) => Some(f),
                _ => None,
            },
            _ => None,
        };
        if let Some(func) = func {
            if is_generic_decl(func) && offset >= func.span.start && offset < func.span.end {
                return Some(func.clone());
            }
        }
    }
    None
}

// checker.ts:13916
// The names of the fields written under an AST node, at any depth: the
// parameters of a generic type, and the fields of the struct it is.
pub(crate) fn field_names(node: &AnyNode, found: &mut IndexSet<Str>) {
    if let AnyNode::Field(n) = node {
        if let Some(ident) = &n.ident {
            found.insert(ident.clone());
        }
    }
    for child in node.children() {
        field_names(&child, found);
    }
}

/// TypeScript `{ name: string; offset: number; called: boolean }`
pub(crate) struct NameUse {
    pub name: Str,
    pub offset: Offset,
    pub called: bool,
}

pub(crate) struct NamesIn {
    pub names: Vec<NameUse>,
    pub locals: IndexSet<Str>,
}

// checker.ts:13930
// The names a declaration refers to, with where, and the names it declares.
// `called`: the name is what a call is of, f in f(a) or in x.f(a), which in a
// generic's body can be one function in one instance and another in the next.
pub(crate) fn names_in(decl: &P<FuncDecl>) -> NamesIn {
    struct Visit {
        names: Vec<NameUse>,
        locals: IndexSet<Str>,
        callees: HashSet<NodeId>,
    }
    fn visit(node: &AnyNode, v: &mut Visit) {
        match node {
            AnyNode::IdentExpr(n) => v.names.push(NameUse { name: n.name.clone(), offset: n.span.start, called: v.callees.contains(&n.id) }),
            AnyNode::TypeRef(n) => v.names.push(NameUse { name: n.name.clone(), offset: n.span.start, called: v.callees.contains(&n.id) }),
            AnyNode::TypeApply(n) => v.names.push(NameUse { name: n.name.clone(), offset: n.span.start, called: v.callees.contains(&n.id) }),
            AnyNode::Arg(n) => {
                // A shorthand `n:` reads the variable n
                if let (Some(name), None) = (&n.name, &n.value) {
                    v.names.push(NameUse { name: name.clone(), offset: n.span.start, called: false });
                }
            }
            AnyNode::CallExpr(n) => {
                // x.f(a) may be a call of the function f.
                v.callees.insert(n.callee.id());
                if let Expr::Member(callee) = &n.callee {
                    if let MemberAccess::Field { name } = &callee.member {
                        v.names.push(NameUse { name: name.clone(), offset: callee.span.end - utf16_len(name), called: true });
                    }
                }
            }
            AnyNode::Field(n) => v.locals.extend(n.ident.clone()),
            AnyNode::IdentPattern(n) => {
                v.locals.insert(n.name.clone());
            }
            AnyNode::MatchPattern(p) => {
                if let MatchPatternKind::Binding { name, .. } = p.kind() {
                    v.locals.insert(name.clone());
                }
            }
            // kind 'named': declares(n.binding ?? n.field), of a tuple pattern
            // and of a match pattern, which has no binding
            AnyNode::PatternElement(e) => {
                if let PatternElementKind::Named { field, binding, .. } = e.kind() {
                    v.locals.insert(binding.clone().unwrap_or_else(|| field.clone()));
                }
            }
            AnyNode::MatchPatternElement(MatchPatternElement::Named { field, .. }) => {
                v.locals.insert(field.clone());
            }
            AnyNode::ForBinding(n) => {
                v.locals.insert(n.value.clone());
                v.locals.extend(n.index.clone());
            }
            _ => {}
        }
        for child in node.children() {
            visit(&child, v);
        }
    }
    let mut v = Visit { names: Vec::new(), locals: IndexSet::default(), callees: HashSet::default() };
    visit(&AnyNode::from(&decl.signature), &mut v);
    visit(&AnyNode::from(&decl.body), &mut v);
    NamesIn { names: v.names, locals: v.locals }
}

// checker.ts:14048
// cloneAst (13993), negatedNumber (14037), Subst and NO_SUBST (14048),
// TYPE_KINDS and isTypeNode (14051) are in `crate::ast_any`: `clone_ast` and
// its typed forms `clone_expr`, `clone_type`, `clone_func_decl`,
// `clone_signature`; `negated_number`; `Subst`, `no_subst`;
// `ExprOrType::is_type_node` / `AnyNode::as_type`.
pub(crate) use crate::ast_any::{clone_ast, clone_expr, clone_func_decl, clone_signature, clone_type, negated_number, no_subst, Subst};

// checker.ts:14061
pub(crate) fn value_literal(name: &str, value: &BigInt) -> P<LiteralExpr> {
    Rc::new(LiteralExpr {
        id: fresh_id(),
        span: Span { start: 0, end: 0 },
        value: LiteralValue::Int { value: value.clone(), radix: 10 },
        quoted: false,
        param: Some(Str::from(name)),
        mutable: Cell::new(false),
        data_id: Cell::new(None),
    })
}

// checker.ts:14068
pub(crate) fn bound_subst(bound: &IndexMap<Str, Ty>) -> impl FnMut(&str) -> Option<ExprOrType> + '_ {
    move |name: &str| {
        let to = bound.get(name)?;
        if let ResolvedType::ComptimeInt(n) = &**to {
            return Some(ExprOrType::Expr(Expr::Literal(value_literal(name, &n.value))));
        }
        Some(ExprOrType::Type(Type::Bound(Rc::new(BoundType { id: fresh_id(), span: Span { start: 0, end: 0 }, name: Str::from(name), ty: to.clone() }))))
    }
}

// checker.ts:14081
// expandedIn (14081) is `ContextTable::expanded_in`.

// checker.ts:14084
// The generic types applied in a type, without going into the nodes in `skip`
pub(crate) fn applications_outside(node: &AnyNode, skip: &HashSet<NodeId>, found: &mut Vec<P<TypeApply>>) {
    if node.id().is_some_and(|id| skip.contains(&id)) {
        return;
    }
    if let AnyNode::TypeApply(n) = node {
        found.push(n.clone());
    }
    for child in node.children() {
        applications_outside(&child, skip, found);
    }
}

// checker.ts:14100
// Each node of a generic's declaration with its copy in one instance. What
// the checker recorded by node is the instance's; the editor asks about the
// generic's own nodes, and finds the answer of an instance through this. The
// copy is cloneAst's: the same shape, save that the comptime parameters are
// gone from its parameter list.
pub fn instance_nodes(of: &P<FuncDecl>, decl: &P<FuncDecl>) -> IndexMap<NodeId, AnyNode> {
    fn pair(node: &AnyNode, copy: &AnyNode, copies: &mut IndexMap<NodeId, AnyNode>) {
        if let Some(id) = node.id() {
            copies.insert(id, copy.clone());
        }
        // The properties of the node, each with the copy's of its name: an
        // array of nodes is the run of entries under one name
        let entries = node.entries();
        let theirs = copy.entries();
        let mut i = 0;
        while i < entries.len() {
            let key = entries[i].0;
            let mut j = i;
            while j < entries.len() && entries[j].0 == key {
                j += 1;
            }
            let nodes = &entries[i..j];
            let copied: Vec<&AnyNode> = theirs.iter().filter(|(k, _)| *k == key).map(|(_, n)| n).collect();
            let kept: Vec<&AnyNode> = if nodes.len() == copied.len() {
                nodes.iter().map(|(_, n)| n).collect()
            } else {
                nodes.iter().map(|(_, n)| n).filter(|n| !matches!(n, AnyNode::Field(f) if f.comptime)).collect()
            };
            for (n, c) in kept.into_iter().zip(copied) {
                pair(n, c, copies);
            }
            i = j;
        }
    }
    let mut copies = IndexMap::default();
    pair(&AnyNode::from(of), &AnyNode::from(decl), &mut copies);
    copies
}

// checker.ts:14120
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<u16> = a.encode_utf16().collect();
    let b: Vec<u16> = b.encode_utf16().collect();
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut dp: Vec<Vec<usize>> = (0..=a.len()).map(|i| (0..=b.len()).map(|j| if i == 0 { j } else if j == 0 { i } else { 0 }).collect()).collect();
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            dp[i][j] = if a[i - 1] == b[j - 1] { dp[i - 1][j - 1] } else { 1 + dp[i - 1][j].min(dp[i][j - 1]).min(dp[i - 1][j - 1]) };
        }
    }
    dp[a.len()][b.len()]
}

// checker.ts:14136
pub(crate) const COMPARISON_OPS: &[&str] = &["==", "!=", "<", ">", "<=", ">="];

// checker.ts:14137
pub(crate) const SHIFT_OPS: &[&str] = &["<<", ">>", "<<<", ">>>"];

// checker.ts:14138
pub(crate) const BITWISE_OPS: &[&str] = &["&", "|", "^"];

// checker.ts:14139
pub(crate) const SATURATING_OPS: &[&str] = &["+|", "-|", "*|"];

// checker.ts:14141
pub(crate) fn is_comptime_number(t: &Ty) -> bool {
    matches!(&**t, ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_))
}

// checker.ts:14147
// A single number or bool: what the arithmetic, bitwise and comparison
// operators work on.
pub(crate) fn is_scalar(t: &Ty) -> bool {
    matches!(&**t, ResolvedType::Primitive(_)) || is_comptime_number(t)
}

// checker.ts:14153
pub(crate) const MAX_ARRAY_BYTES: f64 = 4294967295.0;

// checker.ts:14156
// What is wrong with a length, if anything: a length is a u32's.
pub(crate) fn length_problem(length: &BigInt) -> Option<String> {
    if length.is_negative() {
        return Some(format!("array length cannot be negative: it is {length}"));
    }
    if *length > BigInt::from(4294967295u32) {
        return Some(format!("array length {length} is too large: an array has at most 4294967295 elements"));
    }
    None
}

// checker.ts:14164
// What is wrong with a range bound for an unsigned type, if anything: it has
// a value below it, and no more values than its type.
pub(crate) fn bound_problem(name: &str, bound: &BigInt) -> Option<String> {
    if *bound < BigInt::one() {
        return Some(format!("range bound must be at least 1: {name}#{bound} has no values"));
    }
    // BigInt(name.slice(1)): the bits of an unsigned type's name
    let bits: u32 = name.get(1..).and_then(|digits| digits.parse().ok()).unwrap_or(0);
    let values = BigInt::one() << bits;
    if *bound > values {
        return Some(format!("range bound {bound} is too large for {name}, which has {values} values"));
    }
    None
}

// checker.ts:14172
// The bytes an array holds, where all its lengths are known
pub(crate) fn array_bytes(t: &Ty) -> Option<f64> {
    let ResolvedType::Array(a) = &**t else { return None };
    if !is_fixed_sizes_all(&a.sizes) {
        return None;
    }
    byte_size(t)
}

// `t.sizes && t.sizes.every((s) => typeof s === 'number')`
fn is_fixed_sizes_all(sizes: &Option<Vec<ArraySize>>) -> bool {
    sizes.as_ref().is_some_and(|sizes| sizes.iter().all(|s| s.fixed().is_some()))
}

// checker.ts:14177
pub(crate) fn array_too_large(t: &Ty, bytes: f64) -> String {
    format!("array {} is too large: {} bytes, more than the 4294967295 a 32-bit memory addresses", type_to_string(t), js_number(bytes))
}

// checker.ts:14182
// A message without the name it suggests (' — did you mean 'k'?')
pub(crate) fn without_hint(message: &str) -> String {
    // message.replace(/ — did you mean '[^']*'\?/, '')
    const OPEN: &str = " — did you mean '";
    let mut from = 0;
    while let Some(found) = message[from..].find(OPEN) {
        let start = from + found;
        let name = start + OPEN.len();
        if let Some(close) = message[name..].find('\'') {
            let end = name + close + 1;
            if message[end..].starts_with('?') {
                return format!("{}{}", &message[..start], &message[end + 1..]);
            }
        }
        from = start + 1;
        while !message.is_char_boundary(from) {
            from += 1;
        }
    }
    message.to_string()
}

// checker.ts:14188
// The outermost annotations of an expression (42:u8), but for those of a type
// in it (sizeof)
pub(crate) fn annotations_in(expr: &AnyNode, found: &mut Vec<P<AnnotationExpr>>) {
    match expr {
        AnyNode::AnnotationExpr(n) => {
            found.push(n.clone());
            return;
        }
        AnyNode::SizeofExpr(_) => return,
        _ => {}
    }
    for child in expr.children() {
        annotations_in(&child, found);
    }
}

// checker.ts:14205
// Whether an expression, or any part of it, is a node `is` says it is.
pub(crate) fn holds_node(expr: &AnyNode, is: &mut dyn FnMut(&AnyNode) -> bool) -> bool {
    if let AnyNode::List(nodes) = expr {
        return nodes.iter().any(|e| holds_node(e, is));
    }
    if is(expr) {
        return true;
    }
    expr.children().iter().any(|child| holds_node(child, is))
}

// checker.ts:14213
// The names an expression reads, but none inside a node `skip` says to leave.
pub(crate) fn unknown_names(expr: &AnyNode, found: &mut Vec<P<IdentExpr>>, mut skip: Option<&mut dyn FnMut(&AnyNode) -> bool>) {
    if let AnyNode::List(nodes) = expr {
        for e in nodes {
            unknown_names(e, found, rb!(skip));
        }
        return;
    }
    if skip.as_mut().is_some_and(|skip| skip(expr)) {
        return;
    }
    match expr {
        AnyNode::IdentExpr(n) => found.push(n.clone()),
        // A member's name and a type's are no names of values.
        AnyNode::SizeofExpr(_) => return,
        _ => {}
    }
    for (key, child) in expr.entries() {
        if key != "member" {
            unknown_names(&child, found, rb!(skip));
        }
    }
}

// checker.ts:14227
pub(crate) fn strip_max(t: &Ty) -> Ty {
    match &**t {
        ResolvedType::Primitive(p) if p.max.is_some() => primitive(p.name, None),
        _ => t.clone(),
    }
}

// checker.ts:14235
// What an operator or a compound assignment is told when it has no meaning
// for its operands: a struct, a tuple, a slice or an array on either side, or
// a pointer with something that is no address. The one place for the wording,
// which a generic's users meet whenever a type argument lacks an operator.
pub(crate) fn no_operator(op: &str, left: &Ty, right: &Ty) -> String {
    let said = format!("'{op}' cannot be applied to {} and {}", type_to_string(left), type_to_string(right));
    // A host reference is opaque: not even two of them are compared.
    let Some(host) = host_in(left).or_else(|| host_in(right)) else { return said };
    if op != "==" && op != "!=" {
        return format!("{said}: {} is a host reference, which has no value the module can compute with", type_to_string(&host));
    }
    let (name, optional) = host_parts(&host);
    if optional {
        format!("{said}: {} is a host reference that may be none, which is only compared with 0, to ask whether it is", type_to_string(&host))
    } else {
        format!("{said}: {name} is a host reference, which is not compared (one that may be none, a ?{name}, is compared with 0)")
    }
}

// The name of a host type, and whether it is the optional one
fn host_parts(host: &Ty) -> (Str, bool) {
    match &**host {
        ResolvedType::Host(h) => (h.name.clone(), h.optional),
        _ => unreachable!("not a host reference"),
    }
}

// checker.ts:14248
// Why an optional pointer, slice or host reference is not its plain form:
// it may be none, until it is resolved. Null for any other two types.
pub(crate) fn unresolved_optional(from: &Ty, to: &Ty) -> Option<String> {
    if !is_optional(from) || is_optional(to) || !type_assignable(to, &unwrap_optional(from)) {
        return None;
    }
    Some("it may be none — resolve it with 'if let' or '??' first".to_string())
}

// checker.ts:14254
// "a" or "an", as a type's name is said: an Element, a Canvas
pub(crate) fn article(name: &str) -> String {
    let vowel = name.chars().next().is_some_and(|c| matches!(c.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u'));
    (if vowel { "an" } else { "a" }).to_string()
}

// checker.ts:14260
// Why a constant that is not the literal 0 is no none of an optional host
// reference
pub(crate) fn none_is_written(host: &Ty) -> String {
    format!("none of a {} is written 0, the literal, and nothing computed is one", type_to_string(host))
}

// checker.ts:14267
// What to say where a host reference is asked a question it has no answer
// to (a condition, ??, if let, match): whether it is null, and how that is
// asked. Empty for any other type.
pub(crate) fn null_question(ty: &Ty) -> String {
    let Some(host) = host_in(ty) else { return String::new() };
    let u = unwrap(ty);
    let ResolvedType::Host(h) = &*u else {
        return format!(": {} holds {}, a host reference", type_to_string(ty), type_to_string(&host));
    };
    if h.optional {
        format!(": {} is a host reference that may be none: ask with == 0 or != 0, or resolve it with if let or ??", type_to_string(&u))
    } else {
        format!(": {}", never_null(&u))
    }
}

// checker.ts:14278
// Why 0, or a question of null, does not fit a plain host reference
pub(crate) fn never_null(host: &Ty) -> String {
    let (name, _) = host_parts(host);
    format!("{} {name} is never null (a host reference that may be null is a ?{name})", article(&name))
}

// checker.ts:14284
// Why a variable of a type has no default, where it holds a plain host
// reference, or null
pub(crate) fn no_default(ty: &Ty) -> Option<String> {
    let host = plain_host_in(ty)?;
    let (name, _) = host_parts(&host);
    let shown = type_to_string(ty);
    Some(if shown == *name {
        format!("{} {name} has no default (a ?{name} starts as none)", article(&name))
    } else {
        format!("{shown} holds {name}, which has no default")
    })
}

// checker.ts:14296
// What a global of a type with no default can be: no constant is a plain
// host reference, so one that holds it is imported, and the module's own
// holds an optional one.
pub(crate) fn no_constant(ty: &Ty) -> String {
    let name = match plain_host_in(ty) {
        Some(host) => host_parts(&host).0.to_string(),
        None => type_to_string(ty),
    };
    format!("and no constant is {} {name}: import the global from the host, or make it hold a ?{name}, which starts as none", article(&name))
}

// checker.ts:14303
// Why an operator can't take an operand of this type, or null when it can.
pub(crate) fn operand_problem(op: &str, ty: &Ty) -> Option<String> {
    let t = unwrap(ty);
    if matches!(&*t, ResolvedType::ComptimeFloat(_)) || is_float(&t) {
        let integer_only = op == "%" || BITWISE_OPS.contains(&op) || SHIFT_OPS.contains(&op) || SATURATING_OPS.contains(&op);
        return if integer_only { Some(format!("'{op}' needs integer operands, not {}", type_to_string(ty))) } else { None };
    }
    if is_bool(&t) {
        let boolean = op == "==" || op == "!=" || BITWISE_OPS.contains(&op);
        return if boolean { None } else { Some(format!("'{op}' cannot be applied to bool: cast it to an integer first")) };
    }
    if is_wide(&t) && (op == "/" || op == "%" || SATURATING_OPS.contains(&op)) {
        return Some(format!("'{op}' on {} is not supported yet", type_to_string(ty)));
    }
    None
}

// `x.kind === 'primitive' && (byteSize(x) ?? 0) >= 16`
fn is_wide(x: &Ty) -> bool {
    matches!(&**x, ResolvedType::Primitive(_)) && byte_size(x).unwrap_or(0.0) >= 16.0
}

// checker.ts:14323
// Why a value of one type can't be cast to another, or null when it can. A
// cast converts between numbers, bools and addresses: single values. Anything
// else (a slice, a struct) can only be cast to a type it's already held as.
pub(crate) fn cast_problem(from: &Ty, to: &Ty) -> Option<String> {
    let f = unwrap(from);
    let t = unwrap(to);
    let single = |x: &Ty| matches!(&**x, ResolvedType::Primitive(_) | ResolvedType::Pointer(_) | ResolvedType::Func(_)) || is_comptime_number(x);
    let cannot = format!("cannot cast {} to {}", type_to_string(from), type_to_string(to));
    // An enum is cast to its own type alone: it is no number, and no number
    // is one of its values.
    let f_enum = matches!(&*f, ResolvedType::Enum(_));
    let t_enum = matches!(&*t, ResolvedType::Enum(_));
    if f_enum || t_enum {
        if f_enum && t_enum && type_equals(&f, &t) {
            return None;
        }
        return Some(if f_enum { format!("{cannot}: an enum is no number; match on it") } else { format!("{cannot}: an enum value is made by naming its variant") });
    }
    let zero = matches!(&*f, ResolvedType::ComptimeInt(c) if c.value.is_zero());
    // 0 is none for an optional slice, as it is for an optional pointer.
    if zero && matches!(&*t, ResolvedType::Slice(s) if s.optional) {
        return None;
    }
    // And 0 is none for an optional host reference.
    if zero && matches!(&*t, ResolvedType::Host(h) if h.optional) {
        return None;
    }
    if !single(&f) || !single(&t) {
        let same = !single(&f) && !single(&t) && type_assignable(to, from) && same_representation(&f, &t);
        return if same { None } else { Some(cannot) };
    }
    let float = |x: &Ty| is_float(x) || matches!(&**x, ResolvedType::ComptimeFloat(_));
    if (is_wide(&f) && float(&t)) || (float(&f) && is_wide(&t)) {
        return Some(format!("{cannot}: not supported yet"));
    }
    // A bool is 0 or 1. Cutting a number down to its low bits doesn't make one
    // (256 isn't false), and which test is meant is for the program to say.
    if is_bool(&t) && !is_bool(&f) {
        return Some(format!("{cannot}: compare it instead (x != 0)"));
    }
    None
}

// checker.ts:14352
// The operand of a cast: `x as T`, or `T(x)` with a primitive type.
pub(crate) fn cast_operand(expr: &Expr) -> Option<Expr> {
    match expr {
        Expr::Cast(e) => Some(e.expr.clone()),
        Expr::Call(e) => {
            let Expr::Ident(callee) = &e.callee else { return None };
            if !is_primitive_name(&callee.name) {
                return None;
            }
            let mut args = e.args.iter().filter_map(|a| a.value.clone());
            match (args.next(), args.next()) {
                (Some(only), None) => Some(only),
                _ => None,
            }
        }
        _ => None,
    }
}

// BigInt.asUintN(bits, value)
fn as_uint_n(bits: u32, value: &BigInt) -> BigInt {
    let modulus = BigInt::one() << bits;
    let low = value % &modulus;
    if low.is_negative() {
        low + modulus
    } else {
        low
    }
}

// BigInt.asIntN(bits, value)
fn as_int_n(bits: u32, value: &BigInt) -> BigInt {
    if bits == 0 {
        return BigInt::zero();
    }
    let low = as_uint_n(bits, value);
    if low >= BigInt::one() << (bits - 1) {
        low - (BigInt::one() << bits)
    } else {
        low
    }
}

// checker.ts:14361
// A constant as a type holds it: an integer wrapped to the type's width and
// sign, a float rounded to it. Any other type holds the value as it is.
pub(crate) fn constant_in(value: &ComptimeValue, ty: &Ty) -> ComptimeValue {
    let t = unwrap(ty);
    let ResolvedType::Primitive(p) = &*t else { return value.clone() };
    if is_bool(&t) || !matches!(value, ComptimeValue::Int { .. } | ComptimeValue::Float { .. }) {
        return value.clone();
    }
    if is_float(&t) {
        if p.name == PrimitiveName::F64 {
            return ComptimeValue::Float {
                value: match value {
                    ComptimeValue::Int { value } => crate::utils::bigint_to_number(value),
                    ComptimeValue::Float { value, .. } => *value,
                    _ => unreachable!(),
                },
                f32: None,
            };
        }
        return ComptimeValue::Float {
            value: match value {
                ComptimeValue::Int { value } => nearest_f32(value),
                ComptimeValue::Float { value, f32 } => crate::utils::f32_of(*value, *f32),
                _ => unreachable!(),
            },
            f32: None,
        };
    }
    let ComptimeValue::Int { value: int } = value else { return value.clone() };
    let bits = (byte_size(&t).unwrap_or(4.0) * 8.0) as u32;
    ComptimeValue::Int { value: if is_signed(&t) { as_int_n(bits, int) } else { as_uint_n(bits, int) } }
}

// checker.ts:14376
// The f32 nearest an integer. Past 53 bits a double is already rounded, and
// rounding it again can land on the other side of a tie. So keep 53 bits,
// the lowest of them set if any bit below it is: that rounds as the integer does.
pub(crate) fn nearest_f32(n: &BigInt) -> f64 {
    let size = n.abs();
    // size.toString(2).length: 1 for 0
    let digits = size.bits().max(1);
    let cut = digits.saturating_sub(53);
    let sticky = if (&size & ((BigInt::one() << cut) - BigInt::one())).is_zero() { BigInt::zero() } else { BigInt::one() };
    let kept: BigInt = ((&size >> cut) | sticky) << cut;
    let nearest = crate::utils::bigint_to_number(&kept) as f32 as f64;
    if n.is_negative() {
        -nearest
    } else {
        nearest
    }
}

// checker.ts:14387
// What a cast makes of a constant: the value its conversion gives at run
// time (10.2). Null where there isn't one to give: a float outside the
// integer type traps, and an address is only known once data is laid out.
pub(crate) fn cast_constant(value: &ComptimeValue, to: &Ty) -> Option<ComptimeValue> {
    let t = unwrap(to);
    if matches!(value, ComptimeValue::DataPtr { .. }) {
        return None;
    }
    if is_bool(&t) {
        return if matches!(value, ComptimeValue::Bool { .. }) { Some(value.clone()) } else { None };
    }
    // A float operand of no type of its own (a literal, an untyped def) is an
    // f64 at run time, which the cast rounds: its f32 is that of the f64, not
    // the one nearest its decimals (decimalF32). One typed f32 is already
    // that f32.
    let number = match value {
        ComptimeValue::Bool { value } => ComptimeValue::Int { value: if *value { BigInt::one() } else { BigInt::zero() } },
        ComptimeValue::Float { value, .. } => ComptimeValue::Float { value: *value, f32: None },
        other => other.clone(),
    };
    if let ComptimeValue::Float { value, .. } = &number {
        if !is_float(&t) {
            // Toward zero, into the i32 or i64 the type is held in, then cut to the type.
            let whole = value.trunc();
            let bits = if byte_size(&t).unwrap_or(4.0) > 4.0 { 64 } else { 32 };
            let (low, high) = if is_signed(&t) { (-(2f64.powi(bits - 1)), 2f64.powi(bits - 1)) } else { (0.0, 2f64.powi(bits)) };
            if !(whole >= low && whole < high) {
                return None;
            }
            return Some(constant_in(&ComptimeValue::Int { value: BigInt::from_f64(whole).unwrap_or_default() }, to));
        }
    }
    Some(constant_in(&number, to))
}

// checker.ts:14411
// The width a shift of this type is done in, which its count is taken
// modulo: that of the wasm integer the value is held in (32 bits for a u8),
// or of the whole of a wide integer, whose helpers do the same. None for a
// constant's own type.
pub(crate) fn shift_width(ty: Option<&Ty>) -> Option<u32> {
    let t = unwrap(ty?);
    let size = if matches!(&*t, ResolvedType::Primitive(_)) && is_integer(&t) { byte_size(&t) } else { None }?;
    Some(if size <= 4.0 { 32 } else { (size * 8.0) as u32 })
}

// checker.ts:14418
// Whether a type holds an address whole: a pointer, or a 32-bit integer.
pub(crate) fn holds_address(ty: Option<&Ty>) -> bool {
    let Some(ty) = ty else { return false };
    match &*unwrap(ty) {
        ResolvedType::Pointer(_) => true,
        ResolvedType::Primitive(p) => p.name == PrimitiveName::I32 || p.name == PrimitiveName::U32,
        _ => false,
    }
}

// checker.ts:14426
// The type a slice literal's bytes are counted in, to give its length: its
// element. Null when each element is a literal of its own (a slice, an array
// or a pointer), and the literal is the list of them.
pub(crate) fn counted_element(element: &Ty) -> Option<Ty> {
    match &*unwrap(element) {
        ResolvedType::Slice(_) | ResolvedType::Array(_) | ResolvedType::Pointer(_) => None,
        _ => Some(element.clone()),
    }
}

// checker.ts:14433
// The integer type a constant has as an address or an offset from one: 32
// bits, signed only when it's negative.
pub(crate) fn address_type(constant: &Ty) -> Ty {
    let negative = matches!(&**constant, ResolvedType::ComptimeInt(c) if c.value.is_negative());
    primitive(if negative { PrimitiveName::I32 } else { PrimitiveName::U32 }, None)
}

// checker.ts:14439
// The wasm value(s) a primitive is held in: bool and the integers up to 32
// bits share an i32.
pub(crate) fn representation(t: &Ty) -> String {
    if let ResolvedType::Primitive(p) = &**t {
        if p.name == PrimitiveName::F32 || p.name == PrimitiveName::F64 {
            return p.name.as_str().to_string();
        }
    }
    let size = byte_size(t).unwrap_or(4.0);
    if size <= 4.0 {
        "i32".to_string()
    } else {
        format!("i{}", js_number(size * 8.0))
    }
}

// checker.ts:14447
// Whether a value of one type can be used as another it's assignable to
// without converting any of the wasm values it's held in.
pub(crate) fn same_representation(from: &Ty, to: &Ty) -> bool {
    let a = unwrap(from);
    let b = unwrap(to);
    // A slice is two values, a pointer to an array one
    if matches!(&*a, ResolvedType::Slice(_)) != matches!(&*b, ResolvedType::Slice(_)) {
        return false;
    }
    match (&*a, &*b) {
        (ResolvedType::Primitive(_), ResolvedType::Primitive(_)) => representation(&a) == representation(&b),
        (ResolvedType::Tuple(ta), ResolvedType::Tuple(tb)) => ta.fields.iter().enumerate().all(|(i, f)| tb.fields.get(i).is_some_and(|g| same_representation(&f.ty, &g.ty))),
        (ResolvedType::Array(aa), ResolvedType::Array(ab)) => same_representation(&aa.element, &ab.element),
        _ => true,
    }
}

// checker.ts:14460
pub(crate) fn is_unsigned_name(name: &str) -> bool {
    name.starts_with('u')
}

// checker.ts:14466
// One past the largest value an unsigned primitive can hold (u8 → 256), or
// null for types that aren't unsigned integers.
pub(crate) fn unsigned_limit(t: &Ty) -> Option<BigInt> {
    let ResolvedType::Primitive(p) = &**t else { return None };
    let name = p.name.as_str();
    if !is_unsigned_name(name) {
        return None;
    }
    let bits: u32 = name[1..].parse().ok()?;
    if bits > 0 {
        Some(BigInt::one() << bits)
    } else {
        None
    }
}

// checker.ts:14473
#[derive(Clone)]
pub struct Branch {
    pub body: ArmBody,
    pub ty: Ty,
}

// checker.ts:14476
/// A name a pattern binds: its type, and where it is written
#[derive(Clone)]
pub struct Binding {
    pub name: Str,
    pub ty: Ty,
    pub at: Offset,
}

/// What `once_each` reads of a binding: TypeScript `B extends { name: string; type: ResolvedType }`
pub trait HasName {
    fn name(&self) -> &Str;
    /// TypeScript `{ ...b, type }`
    fn with_type(&self, ty: Ty) -> Self;
}

impl HasName for Binding {
    fn name(&self) -> &Str {
        &self.name
    }
    fn with_type(&self, ty: Ty) -> Binding {
        Binding { name: self.name.clone(), ty, at: self.at }
    }
}

// checker.ts:14481
/// The matches on an enum that handle every variant, or have a _ arm: no
/// value falls through one (exprTerminates). A check keeps its own
/// (CheckContext.exhaustive). TypeScript `{ has(match: AST.MatchExpr): boolean }`:
/// the ids of the matches.
pub type Exhaustive = HashSet<NodeId>;

// checker.ts:14485
// Whether a branch's value is an array literal with no type of its own that
// is to be laid out in memory as the pointer or slice the branches are.
pub(crate) fn laid_out_literal(value: &Expr, own: &Ty, ty: &Ty) -> bool {
    let literal = ungrouped(value);
    let to = unwrap(ty);
    let from = unwrap(own);
    matches!(literal, Expr::Array(_) | Expr::Repeat(_))
        && matches!(&*from, ResolvedType::ComptimeArray(_) | ResolvedType::ComptimeList(_))
        && matches!(&*to, ResolvedType::Slice(_) | ResolvedType::Pointer(_))
}

// checker.ts:14496
// The loops that zero each row of a table, one for each table in it: a row
// of *[2][2][2]i32 is a table itself, whose rows are the cells.
pub(crate) fn zero_rows(table: &Ty, name: &str) -> String {
    let mut depth = 0usize;
    let mut row = table_row(table);
    while let Some(r) = row {
        depth += 1;
        row = table_row(&r);
    }
    let mut binders: Vec<String> = vec!["row".to_string()];
    if depth != 1 {
        binders.extend((0..depth.saturating_sub(2)).map(|i| format!("row{}", i + 2)));
        binders.push("cells".to_string());
    }
    // A binder with the table's own name would hide it: row is r there.
    let own: Vec<String> = binders
        .iter()
        .map(|b| {
            if b == name {
                format!("{}{}", &b[..1], b.chars().filter(|c| c.is_ascii_digit()).collect::<String>())
            } else {
                b.clone()
            }
        })
        .collect();
    let mut body = format!("memzero({})", own[own.len() - 1]);
    for i in (0..own.len()).rev() {
        body = format!("for {} in {} {{ {body} }}", own[i], if i == 0 { name } else { own[i - 1].as_str() });
    }
    body
}

// checker.ts:14509
// What to write instead where a type parameter that is a fixed array made a
// table (2.5): rows in place are a struct's array field, or say pointers.
pub(crate) fn rows_advice(row: &Ty) -> String {
    let text = type_to_string(row);
    format!("for packed rows use a struct with an array field, (cells: {text}), or *{text} for the pointers")
}

// checker.ts:14517
// Whether a literal with no type written has to be converted to the type it
// settled on (settleLiteral): it holds slices, or it writes out rows, each of
// which has to be a row of that type.
pub(crate) fn settles(expr: &Expr, ty: &Ty) -> bool {
    holds_slice(ty, &mut TySet::new()) || writes_rows(expr)
}

// checker.ts:14522
// An array literal of array literals, itself or as an element of a tuple.
pub(crate) fn writes_rows(expr: &Expr) -> bool {
    match ungrouped(expr) {
        Expr::Tuple(value) => value.elements.iter().any(|e| e.value.as_ref().is_some_and(writes_rows)),
        Expr::Array(value) => value.elements.iter().any(|e| {
            let element = ungrouped(e);
            matches!(element, Expr::Array(_) | Expr::Repeat(_)) || writes_rows(&element)
        }),
        _ => false,
    }
}

// checker.ts:14534
// Whether a value of this type holds a slice in registers: is one, or has one
// as an element of a fixed array or as a field. (A type that holds itself by
// value is an error of its own: `seen` only keeps this from going round.)
pub(crate) fn holds_slice(t: &Ty, seen: &mut TySet) -> bool {
    let u = unwrap(t);
    if seen.contains(&u) {
        return false;
    }
    seen.insert(&u);
    match &*u {
        ResolvedType::Slice(_) => true,
        ResolvedType::Array(a) => is_value_array(a) && holds_slice(&a.element, seen),
        ResolvedType::Tuple(tuple) => tuple.fields.iter().any(|f| holds_slice(&f.ty, seen)),
        _ => false,
    }
}

// checker.ts:14550
pub(crate) const NOT_CODE: &[&str] = &["span", "type", "signature", "pattern", "patterns", "binding"];

// checker.ts:14555
// The functions declared in a body, at any depth, and those nested in them,
// that are checked as nested functions: not one without a name or a generic
// one, which is refused before its signature is read (checkNestedDecl)
pub(crate) fn nested_decls_in(body: &AnyNode) -> Vec<P<FuncDecl>> {
    fn walk(node: &AnyNode, found: &mut Vec<P<FuncDecl>>) {
        if let AnyNode::FuncDecl(decl) = node {
            if given_name(&decl.ident).is_none() || is_generic_decl(decl) {
                return;
            }
            found.push(decl.clone());
        }
        for child in code_entries(node) {
            walk(&child, found);
        }
    }
    let mut found = Vec::new();
    walk(body, &mut found);
    found
}

// A name that is one: TypeScript's `if (name)`, false for none and for ''
fn given_name(name: &Option<Str>) -> Option<&Str> {
    name.as_ref().filter(|n| !n.is_empty())
}

// checker.ts:14574
pub(crate) fn code_entries(node: &AnyNode) -> smallvec::SmallVec<[AnyNode; 4]> {
    node.entries().into_iter().filter(|(key, _)| !NOT_CODE.contains(key)).map(|(_, child)| child).collect()
}

// checker.ts:14581
// The variable an assignment target is a part of, or that a range or an
// element through it is taken of: x in x, p.x, s[i], q.*.x
pub(crate) fn target_root(target: &LValue) -> Option<P<IdentExpr>> {
    let LValue::Expr(target) = target else { return None };
    let mut t = target.clone();
    loop {
        t = match &t {
            Expr::Member(e) => e.object.clone(),
            Expr::Index(e) => e.object.clone(),
            Expr::Slice(e) => e.object.clone(),
            Expr::Group(e) => e.expr.clone(),
            _ => break,
        };
    }
    match t {
        Expr::Ident(t) => Some(t),
        _ => None,
    }
}

// checker.ts:14595
// Whether assigning to `target` assigns the variable at its root (N13): each
// step from the root is a field or a tuple element of a struct or tuple, an
// index of a fixed array, or the ptr or len of a slice, all of them held in
// the variable's registers. A step through memory (.*, a type view, a range,
// an index of a slice or of what a pointer points to, a field of what a
// pointer points to) writes memory, and only reads the variable.
pub(crate) fn assigns_its_root(target: &LValue, root_type: &Ty) -> bool {
    let LValue::Expr(target) = target else { return false };
    let mut steps: Vec<Expr> = Vec::new();
    let mut t = target.clone();
    loop {
        let next = match &t {
            Expr::Member(e) => e.object.clone(),
            Expr::Index(e) => e.object.clone(),
            Expr::Slice(e) => e.object.clone(),
            Expr::Group(e) => e.expr.clone(),
            _ => break,
        };
        if !matches!(t, Expr::Group(_)) {
            steps.push(t.clone());
        }
        t = next;
    }
    if !matches!(t, Expr::Ident(_)) {
        return false;
    }
    let mut ty = root_type.clone();
    for step in steps.iter().rev() {
        let u = unwrap(&ty);
        ty = match (step, &*u) {
            (Expr::Member(step), ResolvedType::Tuple(u)) if matches!(step.member, MemberAccess::Field { .. } | MemberAccess::Index { .. }) => {
                let f = match &step.member {
                    MemberAccess::Field { name } => u.fields.iter().find(|g| g.name.as_ref() == Some(name)),
                    MemberAccess::Index { value } if *value >= 0.0 && value.fract() == 0.0 => u.fields.get(*value as usize),
                    _ => None,
                };
                match f {
                    Some(f) => f.ty.clone(),
                    None => return false,
                }
            }
            (Expr::Member(step), ResolvedType::Slice(_)) if matches!(&step.member, MemberAccess::Field { name } if &**name == "ptr" || &**name == "len") => {
                primitive(PrimitiveName::U32, None)
            }
            (Expr::Index(_), ResolvedType::Array(u)) if is_value_array(u) => u.element.clone(),
            _ => return false,
        };
    }
    true
}

// checker.ts:14624
// The names a set pattern assigns, with where each stands
pub(crate) fn set_pattern_names(pattern: &Pattern, found: &mut Vec<NameAt>) {
    match pattern {
        Pattern::Ident(pattern) => found.push(NameAt { name: pattern.name.clone(), at: pattern.span.start }),
        Pattern::Tuple(pattern) => {
            for e in &pattern.elements {
                match e.kind() {
                    PatternElementKind::Positional { pattern } => set_pattern_names(pattern, found),
                    PatternElementKind::Named { field, binding, .. } => found.push(NameAt { name: binding.clone().unwrap_or_else(|| field.clone()), at: named_part_at(e) }),
                }
            }
        }
    }
}

// setPatternNames(pattern), from nothing
fn pattern_names(pattern: &Pattern) -> Vec<NameAt> {
    let mut found = Vec::new();
    set_pattern_names(pattern, &mut found);
    found
}

// checker.ts:14640
pub(crate) struct BodyNames {
    pub values: IndexMap<Str, Vec<Offset>>,
    pub methods: IndexSet<Str>,
    pub targets: Vec<BodyTarget>,
}

pub(crate) struct BodyTarget {
    pub root: Str,
    pub target: Option<LValue>,
}

/// TypeScript `{ name: string; at: number }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NameAt {
    pub name: Str,
    pub at: Offset,
}

// checker.ts:14646
pub(crate) fn names_in_body(body: &FuncBody) -> BodyNames {
    fn add(names: &mut BodyNames, name: &Str, at: Offset) {
        names.values.entry(name.clone()).or_default().push(at);
    }
    fn walk(node: &AnyNode, names: &mut BodyNames) {
        match node {
            AnyNode::IdentExpr(e) => {
                add(names, &e.name, e.span.start);
                return;
            }
            AnyNode::Arg(a) => {
                match (&a.value, given_name(&a.name)) {
                    (None, Some(name)) => add(names, name, a.span.start),
                    (Some(value), _) => walk(&AnyNode::from(value), names),
                    (None, None) => {}
                }
                return;
            }
            AnyNode::SetStmt(st) => {
                for NameAt { name, at } in pattern_names(&st.pattern) {
                    add(names, &name, at);
                    names.targets.push(BodyTarget { root: name, target: None });
                }
                walk(&AnyNode::from(&st.value), names);
                return;
            }
            AnyNode::AssignmentStmt(st) => {
                if let Some(root) = target_root(&st.target) {
                    names.targets.push(BodyTarget { root: root.name.clone(), target: Some(st.target.clone()) });
                }
                walk(&AnyNode::from(&st.target), names);
                walk(&AnyNode::from(&st.value), names);
                return;
            }
            AnyNode::CallExpr(call) => {
                if let Expr::Member(callee) = &call.callee {
                    if let MemberAccess::Field { name } = &callee.member {
                        names.methods.insert(name.clone());
                    }
                }
            }
            AnyNode::FuncDecl(decl) => {
                walk(&AnyNode::from(&decl.body), names);
                return;
            }
            AnyNode::TypeFuncDecl(_) => return,
            _ => {}
        }
        for child in code_entries(node) {
            walk(&child, names);
        }
    }
    let mut names = BodyNames { values: IndexMap::default(), methods: IndexSet::default(), targets: Vec::new() };
    walk(&AnyNode::from(body), &mut names);
    names
}

// checker.ts:14714
// The names a function's body uses (as namesInBody counts them) that the
// function does not declare itself where the use is, with the offsets of
// those uses: not a parameter, a named result or a `let` of the function or
// of a nested function the use is in (all seen in the whole of their
// function), nor a nested function declared in one of them, nor the
// binding of a `for`, an `if let`, an `elif let` or a match arm around the
// use. Method names and assignment roots count too, with no offset of their
// own.
pub(crate) fn free_names_of(decl: &P<FuncDecl>) -> IndexMap<Str, Vec<Offset>> {
    type Free = IndexMap<Str, Vec<Offset>>;
    fn use_name(free: &mut Free, name: &Str, bound: &HashSet<Str>, at: Option<Offset>) {
        if bound.contains(name) {
            return;
        }
        let list = free.entry(name.clone()).or_default();
        list.extend(at);
    }
    fn with(bound: &HashSet<Str>, names: impl IntoIterator<Item = Str>) -> HashSet<Str> {
        let mut more = bound.clone();
        more.extend(names);
        more
    }
    fn matched_names(p: &MatchPattern, found: &mut Vec<Str>) {
        match p.kind() {
            MatchPatternKind::Binding { name, .. } => found.push(name.clone()),
            MatchPatternKind::Constructor { elements, .. } | MatchPatternKind::Tuple { elements, .. } => {
                for e in elements {
                    match e {
                        MatchPatternElement::NamedShort { field, .. } => found.push(field.clone()),
                        MatchPatternElement::Named { pattern, .. } | MatchPatternElement::Positional { pattern } => matched_names(pattern, found),
                    }
                }
            }
            _ => {}
        }
    }
    // The names a function declares for the whole of itself: its parameters,
    // named results, lets, and the nested functions declared in it
    fn function_names(d: &P<FuncDecl>) -> Vec<Str> {
        fn lets(node: &AnyNode, found: &mut Vec<Str>) {
            match node {
                AnyNode::FuncDecl(inner) => {
                    found.extend(given_name(&inner.ident).cloned());
                    return;
                }
                AnyNode::TypeFuncDecl(_) => return,
                AnyNode::LetStmt(st) => found.extend(pattern_names(&st.pattern).into_iter().map(|n| n.name)),
                _ => {}
            }
            for child in code_entries(node) {
                lets(&child, found);
            }
        }
        let mut found = Vec::new();
        for t in [&d.signature.input, &d.signature.output] {
            if let Type::Composite(t) = t {
                found.extend(t.fields.iter().filter_map(|f| given_name(&f.ident).cloned()));
            }
        }
        lets(&AnyNode::from(&d.body), &mut found);
        found
    }
    fn walk(node: &AnyNode, bound: &HashSet<Str>, free: &mut Free) {
        match node {
            AnyNode::IdentExpr(e) => {
                use_name(free, &e.name, bound, Some(e.span.start));
                return;
            }
            AnyNode::Arg(a) => {
                match (&a.value, given_name(&a.name)) {
                    (None, Some(name)) => use_name(free, name, bound, Some(a.span.start)),
                    (Some(value), _) => walk(&AnyNode::from(value), bound, free),
                    (None, None) => {}
                }
                return;
            }
            AnyNode::SetStmt(st) => {
                for NameAt { name, at } in pattern_names(&st.pattern) {
                    use_name(free, &name, bound, Some(at));
                }
                walk(&AnyNode::from(&st.value), bound, free);
                return;
            }
            AnyNode::AssignmentStmt(st) => {
                if let Some(root) = target_root(&st.target) {
                    use_name(free, &root.name, bound, None);
                }
                walk(&AnyNode::from(&st.target), bound, free);
                walk(&AnyNode::from(&st.value), bound, free);
                return;
            }
            AnyNode::CallExpr(call) => {
                if let Expr::Member(callee) = &call.callee {
                    if let MemberAccess::Field { name } = &callee.member {
                        use_name(free, name, bound, None);
                    }
                }
            }
            AnyNode::FuncDecl(d) => {
                walk(&AnyNode::from(&d.body), &with(bound, function_names(d)), free);
                return;
            }
            AnyNode::TypeFuncDecl(_) => return,
            AnyNode::ForStmt(st) => {
                walk(&AnyNode::from(&st.iterable), bound, free);
                walk(&AnyNode::from(&st.body), &with(bound, for_names(&st.binding).into_iter().map(|b| b.name)), free);
                return;
            }
            AnyNode::IfExpr(e) => {
                if let Some(pattern) = &e.pattern {
                    walk(&AnyNode::from(&e.condition), bound, free);
                    let mut names = Vec::new();
                    matched_names(pattern, &mut names);
                    walk(&AnyNode::from(&e.then_branch), &with(bound, names), free);
                    for elif in &e.elifs {
                        walk(&AnyNode::from(elif), bound, free);
                    }
                    if let Some(else_) = &e.else_ {
                        walk(&AnyNode::from(else_), bound, free);
                    }
                    return;
                }
            }
            AnyNode::ElifBranch(e) => {
                if let Some(pattern) = &e.pattern {
                    walk(&AnyNode::from(&e.condition), bound, free);
                    let mut names = Vec::new();
                    matched_names(pattern, &mut names);
                    walk(&AnyNode::from(&e.then_branch), &with(bound, names), free);
                    return;
                }
            }
            AnyNode::MatchArm(arm) => {
                let mut names = Vec::new();
                for p in &arm.patterns {
                    matched_names(p, &mut names);
                }
                walk(&AnyNode::from(&arm.body), &with(bound, names), free);
                return;
            }
            _ => {}
        }
        for child in code_entries(node) {
            walk(&child, bound, free);
        }
    }
    let mut free = Free::default();
    let bound: HashSet<Str> = function_names(decl).into_iter().collect();
    walk(&AnyNode::from(&decl.body), &bound, &mut free);
    free
}

// checker.ts:14840
// The first of a function's declarations of a name (ownNamesOf), of those
// before `at`: the one a message refusing a later one names.
pub(crate) fn first_own_before(own: &[OwnName], at: Offset) -> Option<OwnName> {
    let mut first: Option<&OwnName> = None;
    for e in own {
        if e.at < at && first.is_none_or(|first| e.at < first.at) {
            first = Some(e);
        }
    }
    first.cloned()
}

// checker.ts:14851
// The names a function declares itself, wherever in it, with where (N8):
// its parameters and named results, the variables its body declares, and
// its nested functions with the block each is seen in. The names declared
// in its nested functions are theirs. At the top of a test, what is
// declared there beside the statements (functions, defs, data, imports,
// tests) is not counted: a function there that becomes a nested function of
// the test's is added when it does (see checkTestItems).
pub(crate) fn own_names_of(signature: Option<&P<FuncSignature>>, body: &FrameBody, span: Span, name_at: &mut dyn FnMut(&P<FuncDecl>) -> Offset) -> IndexMap<Str, Vec<OwnName>> {
    type Names = IndexMap<Str, Vec<OwnName>>;
    fn add(names: &mut Names, name: &Str, at: Offset, block: Span, func: Option<&P<FuncDecl>>) {
        names.entry(name.clone()).or_default().push(OwnName { at, func: func.cloned(), block });
    }
    fn pattern(p: &Pattern, block: Span, names: &mut Names) {
        match p {
            Pattern::Ident(p) => add(names, &p.name, p.span.start, block, None),
            Pattern::Tuple(p) => {
                for e in &p.elements {
                    match e.kind() {
                        PatternElementKind::Positional { pattern: inner } => pattern(inner, block, names),
                        PatternElementKind::Named { field, binding, .. } => add(names, binding.as_ref().unwrap_or(field), named_part_at(e), block, None),
                    }
                }
            }
        }
    }
    // `at` (where the arm or the if starts) is for a pattern made without
    // places, which has none here: every binding has its span
    fn matched(p: &MatchPattern, at: Offset, block: Span, names: &mut Names) {
        match p.kind() {
            MatchPatternKind::Binding { name, span } => add(names, name, span.start, block, None),
            MatchPatternKind::Constructor { elements, .. } | MatchPatternKind::Tuple { elements, .. } => {
                for e in elements {
                    match e {
                        MatchPatternElement::NamedShort { field, span } => add(names, field, span.start, block, None),
                        MatchPatternElement::Named { pattern, .. } | MatchPatternElement::Positional { pattern } => matched(pattern, at, block, names),
                    }
                }
            }
            _ => {}
        }
    }
    fn walk(node: &AnyNode, block: Span, names: &mut Names, name_at: &mut dyn FnMut(&P<FuncDecl>) -> Offset) {
        match node {
            AnyNode::FuncDecl(d) => {
                if let Some(ident) = given_name(&d.ident) {
                    let at = name_at(d);
                    add(names, ident, at, block, Some(d));
                }
                return;
            }
            AnyNode::TypeFuncDecl(_) => return,
            AnyNode::Block(b) => {
                for st in &b.stmts {
                    walk(&AnyNode::from(st), b.span, names, name_at);
                }
                return;
            }
            AnyNode::LetStmt(st) => pattern(&st.pattern, block, names),
            AnyNode::ForStmt(st) => {
                for ForName { name, offset, .. } in for_names(&st.binding) {
                    add(names, &name, offset, block, None);
                }
            }
            AnyNode::IfExpr(e) => {
                if let Some(p) = &e.pattern {
                    matched(p, e.span.start, block, names);
                }
            }
            AnyNode::ElifBranch(e) => {
                if let Some(p) = &e.pattern {
                    matched(p, e.span.start, block, names);
                }
            }
            AnyNode::MatchArm(arm) => {
                for p in &arm.patterns {
                    matched(p, arm.span.start, block, names);
                }
            }
            _ => {}
        }
        for child in code_entries(node) {
            walk(&child, block, names, name_at);
        }
    }
    let mut names = Names::default();
    if let Some(signature) = signature {
        for t in [&signature.input, &signature.output] {
            if let Type::Composite(t) = t {
                for f in &t.fields {
                    if let Some(ident) = given_name(&f.ident) {
                        if !f.comptime {
                            add(&mut names, ident, f.span.start, span, None);
                        }
                    }
                }
            }
        }
    }
    match body {
        FrameBody::Items(items) => {
            for item in items.iter() {
                if STATEMENT_KINDS.contains(&item.kind()) {
                    walk(&AnyNode::from(item), span, &mut names, name_at);
                }
            }
        }
        FrameBody::Body(body) => {
            let block = match body {
                FuncBody::Block(b) => b.span,
                FuncBody::Arrow(_) => span,
            };
            walk(&AnyNode::from(body), block, &mut names, name_at);
        }
    }
    names
}

// checker.ts:14928
pub(crate) const STATEMENT_KINDS: &[&str] = &[
    "LetStmt", "SetStmt", "WhileStmt", "ForStmt", "LoopStmt", "ReturnStmt", "BreakStmt",
    "DeferStmt", "ContinueStmt", "AssertStmt", "AssignmentStmt", "ExpressionStmt",
];

// checker.ts:14939
// How many returns, breaks and continues there are in some code, at any
// depth: at most the exits that write a deferred expression out again.
// Types are left out: a type in an instance's copy can be a resolved type,
// which can refer to itself; and so are the bytes of a literal. `known`
// holds the counts of the nodes counted already, so that each node of a
// function is counted once however many defers it follows.
pub(crate) fn exits_in(node: &AnyNode, known: &mut HashMap<NodeId, f64>) -> f64 {
    let id = node.id();
    if let Some(seen) = id.and_then(|id| known.get(&id)) {
        return *seen;
    }
    let mut n = 0.0;
    if matches!(node, AnyNode::ReturnStmt(_) | AnyNode::BreakStmt(_) | AnyNode::ContinueStmt(_)) {
        n = 1.0;
    }
    for (key, child) in node.entries() {
        if key != "type" && key != "signature" {
            n += exits_in(&child, known);
        }
    }
    n = n.min(MAX_SAFE_INTEGER);
    if let Some(id) = id {
        known.insert(id, n);
    }
    n
}

// checker.ts:14959
// The expression inside (x), which parses as a group or a one-element tuple.
pub(crate) fn grouped_expr(expr: &Expr) -> Option<Expr> {
    match expr {
        Expr::Group(e) => Some(e.expr.clone()),
        Expr::Tuple(e) if e.elements.len() == 1 && given_name(&e.elements[0].name).is_none() => e.elements[0].value.clone(),
        _ => None,
    }
}

// checker.ts:14968
// What a name a `for`, an `if let` or a match arm cannot bind is, as the
// error says: a variable, a `def` or `data` block, or a comptime function
// parameter. Null for a name it can hide: a function's.
pub(crate) fn taken_name(sym: &Sym) -> Option<String> {
    let said = match &**sym {
        Symbol::Param { .. } => "a parameter",
        Symbol::Return { .. } => "a named result",
        Symbol::Global { .. } => "a global",
        Symbol::Local { binding, .. } => match binding {
            Some(BindingKind::Loop) => "a loop variable in scope",
            Some(BindingKind::IfLet) => "an if let binding in scope",
            Some(BindingKind::Match) => "a match binding in scope",
            None => "a variable in scope",
        },
        Symbol::Def { value, value_param, .. } => {
            if *value_param {
                "a comptime value parameter"
            } else if matches!(value, ComptimeValue::DataPtr { .. }) {
                "a data block"
            } else {
                "a def"
            }
        }
        // A comptime function parameter, in an instance.
        Symbol::Func(f) if f.alias.as_ref().is_some_and(|a| !a.is_empty()) => "a parameter",
        _ => return None,
    };
    Some(said.to_string())
}

// checker.ts:14995
// The variables an instance takes for the functions given for its comptime
// function parameters (N30): those the first one captures in its order, then
// those of the next not listed yet, and so on; and of them those some given
// function writes, in the same order.
pub(crate) fn hidden_captures(args: &[ComptimeValue]) -> CaptureSets {
    let mut captures: Vec<Var> = Vec::new();
    let mut written: HashSet<u32> = HashSet::default();
    for arg in args {
        let ComptimeValue::Func { sets: Some(sets), .. } = arg else { continue };
        for v in &sets.captures {
            if !captures.iter().any(|c| c.id == v.id) {
                captures.push(v.clone());
            }
        }
        for v in &sets.writes {
            written.insert(v.id);
        }
    }
    let writes = captures.iter().filter(|v| written.contains(&v.id)).cloned().collect();
    CaptureSets { captures, writes }
}

// checker.ts:15009
// A name a pattern binds twice, `Rgb(r, r, _)`, is refused as a name that
// clashes is, said through `error`; the names given back are declared once,
// as refused values (onceEach).
pub(crate) fn bound_twice(pattern: &MatchPattern, kind: BindingKind, clashes: &mut IndexSet<Str>, error: &mut dyn FnMut(&str), where_: &mut dyn FnMut(Offset) -> String) -> Vec<Str> {
    let mut first: IndexMap<Str, Offset> = IndexMap::default();
    let mut twice: Vec<Str> = Vec::new();
    for NameAt { name, at } in pattern_bindings(pattern, 0) {
        let Some(&seen) = first.get(&name) else {
            first.insert(name, at);
            continue;
        };
        if clashes.contains(&name) || twice.contains(&name) {
            continue;
        }
        twice.push(name.clone());
        let what = if kind == BindingKind::IfLet { "an if let binding" } else { "a match binding" };
        let place = where_(seen);
        error(&format!("'{name}' is already declared: {what} cannot reuse the name of another in its pattern{place}"));
    }
    twice
}

// checker.ts:15028
// The bindings of a pattern with each name once: a name bound twice
// (`twice`) is declared once, as a refused value.
pub(crate) fn once_each<B: HasName + Clone>(bindings: &[B], twice: &[Str]) -> Vec<B> {
    let mut seen: HashSet<Str> = HashSet::default();
    let mut once = Vec::new();
    for b in bindings {
        if !twice.contains(b.name()) {
            once.push(b.clone());
        } else if seen.insert(b.name().clone()) {
            once.push(b.with_type(recovery()));
        }
    }
    once
}

// checker.ts:15040
// A pattern as it is written, for a message
pub(crate) fn pattern_text(pattern: &MatchPattern) -> String {
    fn part(e: &MatchPatternElement) -> String {
        match e {
            MatchPatternElement::NamedShort { field, .. } => format!("{field}:"),
            MatchPatternElement::Named { field, pattern, .. } => format!("{field}: {}", pattern_text(pattern)),
            MatchPatternElement::Positional { pattern } => pattern_text(pattern),
        }
    }
    match pattern.kind() {
        MatchPatternKind::Binding { name, .. } => name.to_string(),
        MatchPatternKind::Variant { ty, .. } => ty.to_string(),
        MatchPatternKind::Constructor { ty, elements, .. } => format!("{ty}({})", elements.iter().map(part).collect::<Vec<_>>().join(", ")),
        MatchPatternKind::Tuple { elements, .. } => format!("({})", elements.iter().map(part).collect::<Vec<_>>().join(", ")),
        MatchPatternKind::Wildcard => "_".to_string(),
        MatchPatternKind::Literal { value } => match value {
            LiteralValue::Int { value, .. } => value.to_string(),
            LiteralValue::Float { value, .. } => js_number(*value),
            LiteralValue::Bool { value } => value.to_string(),
            LiteralValue::String { .. } => "...".to_string(),
        },
    }
}

// checker.ts:15059
// The let pattern that takes apart what a struct pattern names: (x, y)
pub(crate) fn struct_pattern_hint(pattern: &MatchPattern) -> String {
    let elements: &[MatchPatternElement] = match pattern.kind() {
        MatchPatternKind::Constructor { elements, .. } | MatchPatternKind::Tuple { elements, .. } => elements,
        _ => &[],
    };
    let parts: Vec<String> = elements
        .iter()
        .enumerate()
        .map(|(i, e)| match e {
            MatchPatternElement::Positional { pattern } => match pattern.kind() {
                MatchPatternKind::Binding { name, .. } => name.to_string(),
                _ => format!("_{i}"),
            },
            MatchPatternElement::Named { field, .. } | MatchPatternElement::NamedShort { field, .. } => format!("{field}:"),
        })
        .collect();
    format!("({})", parts.join(", "))
}

// checker.ts:15066
// The names a match pattern binds, wherever they are in it, with where each
// is defined: where the name stands, a field written alone's too (`at`, where
// its arm starts, for a pattern made without places: here each has its span)
pub(crate) fn pattern_bindings(pattern: &MatchPattern, at: Offset) -> Vec<NameAt> {
    match pattern.kind() {
        MatchPatternKind::Binding { name, span } => vec![NameAt { name: name.clone(), at: span.start }],
        MatchPatternKind::Constructor { elements, .. } | MatchPatternKind::Tuple { elements, .. } => elements
            .iter()
            .flat_map(|e| match e {
                MatchPatternElement::NamedShort { field, span } => vec![NameAt { name: field.clone(), at: span.start }],
                MatchPatternElement::Named { pattern, .. } | MatchPatternElement::Positional { pattern } => pattern_bindings(pattern, at),
            })
            .collect(),
        _ => Vec::new(),
    }
}

// checker.ts:15079
pub(crate) const READ_ONLY_IMPORT: &str = "a global imported from the host is read-only (its value is the host's, given once)";

// checker.ts:15082
// Why a name cannot be assigned to: what it is, where that is not plain
pub(crate) fn not_a_variable(sym: &Sym) -> String {
    (if matches!(&**sym, Symbol::Def { value_param: true, .. }) { "it is a comptime value parameter" } else { "it is not a variable" }).to_string()
}

// checker.ts:15087
pub(crate) fn is_variable(sym: &Sym) -> bool {
    matches!(&**sym, Symbol::Local { .. } | Symbol::Param { .. } | Symbol::Return { .. } | Symbol::Global { .. })
}

// checker.ts:15092
// `expr` without the parentheses around it, however many there are.
pub(crate) fn ungrouped(expr: &Expr) -> Expr {
    match grouped_expr(expr) {
        Some(inner) => ungrouped(&inner),
        None => expr.clone(),
    }
}

// `e = ungrouped(expr); while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)`
fn unannotated(expr: &Expr) -> Expr {
    let mut e = ungrouped(expr);
    while let Expr::Annotation(a) = &e {
        e = ungrouped(&a.expr);
    }
    e
}

// checker.ts:15099
// Whether an expression is a number as written, with its type written
// (0:f32) or not
pub(crate) fn is_number_literal(expr: &Expr) -> bool {
    matches!(unannotated(expr), Expr::Literal(e) if matches!(e.value, LiteralValue::Int { .. } | LiteralValue::Float { .. }))
}

// checker.ts:15107
// What to say of a struct value whose fields are those of the struct
// wanted, in another order: only a literal gives fields by name.
pub(crate) fn reordered(from: &Ty, to: &Ty, shown: &str) -> String {
    let (ResolvedType::Tuple(from), ResolvedType::Tuple(to)) = (&**from, &**to) else { return String::new() };
    if from.fields.len() != to.fields.len() {
        return String::new();
    }
    let a: Vec<&Option<Str>> = from.fields.iter().map(|f| &f.name).collect();
    let b: Vec<&Option<Str>> = to.fields.iter().map(|f| &f.name).collect();
    if a.iter().any(|name| name.is_none()) || a.iter().zip(&b).all(|(x, y)| x == y) {
        return String::new();
    }
    let distinct: HashSet<&Option<Str>> = a.iter().copied().collect();
    if !a.iter().all(|name| b.contains(name)) || distinct.len() != a.len() {
        return String::new();
    }
    format!(": its fields have the names of {shown}'s in another order, and only a literal gives fields by name; give the value the type {shown} where it is made")
}

// checker.ts:15117
// Names as a list is said: `x`, `x and y`, `x, y and z`.
pub(crate) fn spoken(names: &[Str], last: &str) -> String {
    match names.split_last() {
        Some((end, rest)) if !rest.is_empty() => format!("{} {last} {end}", rest.join(", ")),
        _ => names.concat(),
    }
}

// checker.ts:15123
// What an enum's own name, written as a value, is told: it is no value, and
// its values are its variants.
pub(crate) fn enum_as_value(name: &str, e: &Ty) -> String {
    let e = unwrap(e);
    let variants: Vec<Str> = e.as_enum().map(|e| e.variants.iter().map(|v| v.name.clone()).collect()).unwrap_or_default();
    format!("'{name}' is an enum: a value of it is one of its variants ({})", spoken(&variants, "or"))
}

// checker.ts:15129
// How a payload variant is written with its payload: its fields by name, or
// by type where they have none (Rgb(r, g, b), Number(f64))
pub(crate) fn variant_form(v: &EnumVariantRT) -> String {
    let fields: Vec<String> = v
        .fields
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|f| match &f.name {
            Some(name) => name.to_string(),
            None => type_to_string(&f.ty),
        })
        .collect();
    format!("{}({})", v.name, fields.join(", "))
}

// checker.ts:15135
// A tuple literal with names among its elements, in parentheses or not: it
// gives the fields of a struct by name.
pub(crate) fn named_literal(expr: &Expr) -> bool {
    matches!(ungrouped(expr), Expr::Tuple(value) if value.elements.iter().any(|element| element.name.is_some()))
}

// checker.ts:15142
// Whether a named literal is the value of `expr`, or the value of one of the
// branches of an if or a match `expr` is.
pub(crate) fn gives_named_literal(expr: &Expr) -> bool {
    let value = ungrouped(expr);
    match &value {
        Expr::If(value) => {
            body_gives_named_literal(&value.then_branch)
                || value.elifs.iter().any(|elif| body_gives_named_literal(&elif.then_branch))
                || value.else_.as_ref().is_some_and(body_gives_named_literal)
        }
        Expr::Match(value) => value.arms.iter().any(|arm| match &arm.body {
            ArmBody::Body(body) => body_gives_named_literal(body),
            ArmBody::Expr(body) => gives_named_literal(body),
        }),
        _ => named_literal(&value),
    }
}

// checker.ts:15155
pub(crate) fn body_gives_named_literal(body: &FuncBody) -> bool {
    match body {
        FuncBody::Arrow(body) => gives_named_literal(&body.expr),
        FuncBody::Block(body) => matches!(body.stmts.last(), Some(Statement::Expression(last)) if gives_named_literal(&last.expr)),
    }
}

// checker.ts:15163
// What `&` takes the address of, through parentheses and a type annotation:
// `&(8)` and `&(8:i32)` lay out the literal 8, as `&8` does.
pub fn addressed_literal(operand: &Expr) -> Expr {
    match ungrouped(operand) {
        Expr::Annotation(inner) => ungrouped(&inner.expr),
        inner => inner,
    }
}

/// What `quoted_codepoints` gives for an element that is no integer literal,
/// or whose number is no codepoint: TypeScript's `NaN`, which is none either.
pub(crate) const NO_CODEPOINT: u32 = u32::MAX;

// checker.ts:15170
// The codepoints of a literal written in single quotes ('a', 'ok'), seen
// through parentheses and a type annotation; null for anything else.
pub(crate) fn quoted_codepoints(expr: &Expr) -> Option<Vec<u32>> {
    fn value(lit: Option<&Expr>) -> u32 {
        match lit {
            Some(Expr::Literal(lit)) => match &lit.value {
                LiteralValue::Int { value, .. } => value.to_u32().unwrap_or(NO_CODEPOINT),
                _ => NO_CODEPOINT,
            },
            _ => NO_CODEPOINT,
        }
    }
    let e = unannotated(expr);
    match &e {
        Expr::Literal(lit) if lit.quoted => Some(vec![value(Some(&e))]),
        Expr::Tuple(tuple) if tuple.quoted => Some(tuple.elements.iter().map(|arg| value(arg.value.as_ref())).collect()),
        _ => None,
    }
}

// checker.ts:15182
// The bytes of a string literal ("abc", x"61"), seen through parentheses and
// a type annotation; null for anything else.
pub(crate) fn string_bytes(expr: &Expr) -> Option<Rc<[u8]>> {
    match unannotated(expr) {
        Expr::Literal(e) => match &e.value {
            LiteralValue::String { bytes } => Some(bytes.clone()),
            _ => None,
        },
        _ => None,
    }
}

// `[...new TextDecoder('utf-8', { fatal: true }).decode(bytes)]` as
// codepoints, None where it throws: a byte order mark first is left out, as
// the decoder leaves it out
fn decoded(bytes: &[u8]) -> Option<Vec<u32>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    Some(text.chars().map(|c| c as u32).collect())
}

// checker.ts:15190
// The one character a string's bytes are in UTF-8, or null when they are
// not exactly one.
pub(crate) fn one_character(bytes: &[u8]) -> Option<u32> {
    match decoded(bytes)?.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

// checker.ts:15203
// Text written as a string literal is, between double quotes and escaped
// where it has to be (1.x): how messages and the editor show a test's name
pub fn spell_string(text: &str) -> String {
    spell_codepoints(&text.chars().map(|c| c as u32).collect::<Vec<_>>(), '"')
}

// checker.ts:15208
// Codepoints written between quotes, each escaped where it has to be.
pub(crate) fn spell_codepoints(codepoints: &[u32], quote: char) -> String {
    let mut out = String::from(quote);
    for &cp in codepoints {
        // String.fromCodePoint(cp): what is no character here (half a
        // surrogate pair) is written as U+FFFD
        let c = char::from_u32(cp).unwrap_or('\u{fffd}');
        if c == quote || c == '\\' {
            out.push('\\');
            out.push(c);
        } else if c == '\n' {
            out.push_str("\\n");
        } else if c == '\t' {
            out.push_str("\\t");
        } else if c == '\r' {
            out.push_str("\\r");
        } else if cp < 0x20 || (0x7f..0xa0).contains(&cp) {
            out.push_str(&format!("\\u{{{cp:x}}}"));
        } else {
            out.push(c);
        }
    }
    out.push(quote);
    out
}

// checker.ts:15224
// A literal written out again, for an error that shows how to write it: in
// full when it is short, else as its brackets or quotes around an ellipsis.
pub(crate) fn written_literal(expr: &Expr, type_of: &mut dyn FnMut(&Expr) -> Option<Ty>) -> String {
    fn text(e: Option<&Expr>, type_of: &mut dyn FnMut(&Expr) -> Option<Ty>) -> String {
        match e {
            Some(e) if written_mut(e) && !matches!(e, Expr::Annotation(_)) => format!("mut {}", bare(Some(e), type_of)),
            _ => bare(e, type_of),
        }
    }
    fn args(args: &[P<Arg>], type_of: &mut dyn FnMut(&Expr) -> Option<Ty>) -> String {
        args.iter()
            .map(|a| match given_name(&a.name) {
                Some(name) => format!("{name}: {}", text(a.value.as_ref(), type_of)),
                None => text(a.value.as_ref(), type_of),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
    fn bare(e: Option<&Expr>, type_of: &mut dyn FnMut(&Expr) -> Option<Ty>) -> String {
        let Some(e) = e else { return "...".to_string() };
        match e {
            Expr::Literal(lit) => match &lit.value {
                LiteralValue::String { bytes } => match decoded(bytes) {
                    Some(chars) => spell_codepoints(&chars, '"'),
                    None => format!("x\"{}\"", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
                },
                LiteralValue::Int { value, .. } if lit.quoted => spell_codepoints(&[value.to_u32().unwrap_or(NO_CODEPOINT)], '\''),
                LiteralValue::Int { value, radix: 16 } => format!("{}0x{}", if value.is_negative() { "-" } else { "" }, value.abs().to_str_radix(16)),
                LiteralValue::Int { value, .. } => value.to_string(),
                LiteralValue::Float { value, .. } => js_number(*value),
                LiteralValue::Bool { value } => value.to_string(),
            },
            Expr::Array(array) => {
                if array.template {
                    spell_template(array, &mut |e| text(Some(e), type_of))
                } else {
                    format!("[{}]", array.elements.iter().map(|e| text(Some(e), type_of)).collect::<Vec<_>>().join(", "))
                }
            }
            Expr::Repeat(repeat) => {
                let value = text(Some(&repeat.value), type_of);
                format!("[{value}; {}]", text(Some(&repeat.count), type_of))
            }
            Expr::Tuple(tuple) => {
                if tuple.quoted {
                    let codepoints: Vec<u32> = tuple
                        .elements
                        .iter()
                        .map(|a| match &a.value {
                            Some(Expr::Literal(lit)) => match &lit.value {
                                LiteralValue::Int { value, .. } => value.to_u32().unwrap_or(NO_CODEPOINT),
                                _ => 0,
                            },
                            _ => 0,
                        })
                        .collect();
                    spell_codepoints(&codepoints, '\'')
                } else {
                    format!("({})", args(&tuple.elements, type_of))
                }
            }
            Expr::Annotation(annotation) => {
                let ty = match &annotation.ty {
                    Type::Primitive(t) => Some(t.name.to_string()),
                    Type::Ref(t) => Some(t.name.to_string()),
                    _ => type_of(e).map(|t| type_to_string(&t)),
                };
                match ty {
                    Some(ty) if !ty.is_empty() => format!("{}:{ty}", text(Some(&annotation.expr), type_of)),
                    _ => text(Some(&annotation.expr), type_of),
                }
            }
            Expr::Group(group) => format!("({})", text(Some(&group.expr), type_of)),
            Expr::Ident(ident) => ident.name.to_string(),
            Expr::Call(call) => {
                let callee = text(Some(&call.callee), type_of);
                format!("{callee}({})", args(&call.args, type_of))
            }
            _ => "...".to_string(),
        }
    }
    let full = text(Some(expr), type_of);
    if utf16_len(&full) <= 40 {
        return full;
    }
    match ungrouped(expr) {
        Expr::Literal(_) => "\"...\"".to_string(),
        Expr::Tuple(_) => "(...)".to_string(),
        _ => "[...]".to_string(),
    }
}

// checker.ts:15272
// A template literal written out again: its fragments as text, each value
// in ${}.
pub(crate) fn spell_template(e: &P<ArrayExpr>, text: &mut dyn FnMut(&Expr) -> String) -> String {
    let mut out = String::from("`");
    for element in &e.elements {
        let bytes = match element {
            Expr::Literal(lit) => match &lit.value {
                LiteralValue::String { bytes } => Some(bytes),
                _ => None,
            },
            _ => None,
        };
        let Some(bytes) = bytes else {
            out.push_str(&format!("${{{}}}", text(element)));
            continue;
        };
        let Some(chars) = decoded(bytes) else {
            out.push_str(&bytes.iter().map(|b| format!("\\x{b:02x}")).collect::<String>());
            continue;
        };
        let quoted = spell_codepoints(&chars, '"');
        let spelled = quoted[1..quoted.len() - 1].replace("\\\"", "\"");
        out.push_str(&spelled.replace('`', "\\`").replace("${", "\\${"));
    }
    out.push('`');
    out
}

// checker.ts:15294
// What a single-quoted literal that meets an address type is told: it is no
// string, and how the string it looks like is written.
pub(crate) fn not_a_string(codepoints: &[u32]) -> String {
    format!("a single-quoted literal is codepoints, not a string: a string is written with double quotes ({})", spell_codepoints(codepoints, '"'))
}

// checker.ts:15300
// What a string that meets a number is told: how the character it looks like
// is written, or its byte as a number.
pub(crate) fn not_a_character(bytes: &[u8]) -> String {
    if let Some(one) = one_character(bytes) {
        return format!("a string is bytes in memory, not a character: a character is written in single quotes ({})", spell_codepoints(&[one], '\''));
    }
    if bytes.len() == 1 {
        return format!("a string is bytes in memory, not a character; write its byte as a number ({})", bytes[0]);
    }
    "a string is bytes in memory, not a character".to_string()
}

// checker.ts:15308
// Whether `target` is `type`, a mutable pointer or slice, made const.
pub(crate) fn const_of(ty: &Ty, target: &Ty) -> bool {
    let t = unwrap(ty);
    let to = unwrap(target);
    let made_const = match (&*t, &*to) {
        (ResolvedType::Pointer(t), ResolvedType::Pointer(to)) if t.mutable && !to.mutable => Rc::new(ResolvedType::Pointer(PointerRT { mutable: false, ..t.clone() })),
        (ResolvedType::Slice(t), ResolvedType::Slice(to)) if t.mutable && !to.mutable => Rc::new(ResolvedType::Slice(SliceRT { mutable: false, ..t.clone() })),
        _ => return false,
    };
    type_equals(&made_const, &to)
}

// checker.ts:15316
// Where an address is wanted: a pointer, a slice, a framed array.
pub(crate) fn wants_address(ty: &Ty) -> bool {
    match &*unwrap(ty) {
        ResolvedType::Pointer(_) | ResolvedType::Slice(_) => true,
        ResolvedType::Array(a) => a.has_size(ArraySize::Null) || a.has_size(ArraySize::Prefix),
        _ => false,
    }
}

// checker.ts:15324
// An array written out, element by element or as a repeat: passed for a
// pointer, it is laid out in memory.
pub(crate) fn is_array_literal(expr: &Expr) -> bool {
    matches!(ungrouped(expr), Expr::Array(_) | Expr::Repeat(_))
}

// checker.ts:15330
// How far from zero a constant integer is.
pub(crate) fn magnitude(t: &Ty) -> BigInt {
    match &**t {
        ResolvedType::ComptimeInt(t) => t.value.abs(),
        _ => BigInt::zero(),
    }
}

// checker.ts:15338
// Whether constant `a` stands in for `b` too, where one type has to hold
// both: it's further from zero, or as far and positive, which takes a bit
// more as a signed value (-2147483648 is an i32, 2147483648 isn't).
pub(crate) fn stands_in_for(a: &Ty, b: &Ty) -> bool {
    if magnitude(a) != magnitude(b) {
        return magnitude(a) > magnitude(b);
    }
    match (&**a, &**b) {
        (ResolvedType::ComptimeInt(a), ResolvedType::ComptimeInt(b)) => a.value > b.value,
        _ => false,
    }
}

// checker.ts:15345
// The constant that stands in for all of these: a float if any of them is
// one, or else the integer that stands in for the others.
pub(crate) fn stand_in(constants: &[Ty]) -> Ty {
    let mut ty = constants[0].clone();
    for t in constants {
        if matches!(&*ty, ResolvedType::ComptimeFloat(_)) {
            break;
        }
        if matches!(&**t, ResolvedType::ComptimeFloat(_)) || stands_in_for(t, &ty) {
            ty = t.clone();
        }
    }
    ty
}

// checker.ts:15355
// Whether a type is a constant's, or a tuple's with one among its fields.
pub(crate) fn holds_constant(t: &Ty) -> bool {
    is_comptime_number(t) || matches!(&**t, ResolvedType::Tuple(tuple) if tuple.fields.iter().any(|f| holds_constant(&f.ty)))
}

// checker.ts:15361
// Whether an integer type's bits can hold a constant, signed or unsigned:
// what its wasm constant can be written as.
pub(crate) fn has_bits_for(ty: &Ty, value: &BigInt) -> bool {
    let t = unwrap(ty);
    if !matches!(&*t, ResolvedType::Primitive(_)) || !is_integer(&t) {
        return true;
    }
    let bits = (byte_size(&t).unwrap_or(4.0) * 8.0) as u32;
    *value >= -(BigInt::one() << (bits - 1)) && *value < BigInt::one() << bits
}

// checker.ts:15369
// The expression a branch takes its value from, if it ends in one.
pub(crate) fn body_value(body: &ArmBody) -> Option<Expr> {
    match body {
        ArmBody::Body(FuncBody::Arrow(body)) => Some(body.expr.clone()),
        ArmBody::Expr(body) => Some(body.clone()),
        ArmBody::Body(FuncBody::Block(body)) => match body.stmts.last() {
            Some(Statement::Expression(last)) => Some(last.expr.clone()),
            _ => None,
        },
    }
}

// checker.ts:15377
// Whether control never reaches the end of a branch, so it needs no value.
pub(crate) fn body_exits(body: &ArmBody, exhaustive: &Exhaustive) -> bool {
    body_terminates(body, exhaustive) || matches!(body, ArmBody::Body(block @ FuncBody::Block(_)) if always_exits(block))
}

// checker.ts:15382
// Whether a body ends in an unconditional return, break or continue.
pub(crate) fn always_exits(body: &FuncBody) -> bool {
    let FuncBody::Block(body) = body else { return false };
    match body.stmts.last() {
        Some(Statement::Return(last)) => last.when.is_none(),
        Some(Statement::Break(last)) => last.when.is_none(),
        Some(Statement::Continue(last)) => last.when.is_none(),
        _ => false,
    }
}

// checker.ts:15390
// The literals laid out as parts of `expr`: its elements, the value it
// repeats, the fields of a struct it holds, down to any depth.
pub(crate) fn literal_parts(expr: &Expr, parts: &mut IndexSet<NodeId>) {
    let inner: Vec<Option<Expr>> = match expr {
        Expr::Array(e) => e.elements.iter().cloned().map(Some).collect(),
        Expr::Repeat(e) => vec![Some(e.value.clone())],
        Expr::Tuple(e) => e.elements.iter().map(|e| e.value.clone()).collect(),
        Expr::Call(e) => e.args.iter().map(|a| a.value.clone()).collect(),
        Expr::Annotation(e) => vec![Some(e.expr.clone())],
        Expr::Group(e) => vec![Some(e.expr.clone())],
        _ => Vec::new(),
    };
    for part in inner.into_iter().flatten() {
        if !parts.insert(part.id()) {
            continue;
        }
        literal_parts(&part, parts);
    }
}

// checker.ts:15405
thread_local! {
    // The literals the checker flagged as mutable, which were not written so.
    // TypeScript: a WeakSet<AST.Expr>; here the ids of the expressions.
    static IMPLIED_MUT: RefCell<HashSet<NodeId>> = RefCell::new(HashSet::default());
}

// checker.ts:15408
pub(crate) fn mark_mut(expr: &Expr) {
    let mutable = match expr {
        Expr::Literal(e) => &e.mutable,
        Expr::Array(e) => &e.mutable,
        Expr::Repeat(e) => &e.mutable,
        Expr::Tuple(e) => &e.mutable,
        _ => return,
    };
    if !mutable.get() {
        IMPLIED_MUT.with(|m| m.borrow_mut().insert(expr.id()));
    }
    mutable.set(true);
}

// checker.ts:15416
pub(crate) fn written_mut(expr: &Expr) -> bool {
    let mutable = match expr {
        Expr::Annotation(e) => return written_mut(&e.expr),
        Expr::Literal(e) => e.mutable.get(),
        Expr::Array(e) => e.mutable.get(),
        Expr::Repeat(e) => e.mutable.get(),
        Expr::Tuple(e) => e.mutable.get(),
        _ => return false,
    };
    mutable && !IMPLIED_MUT.with(|m| m.borrow().contains(&expr.id()))
}

// checker.ts:15429
// === Control-flow termination ===

// Whether control can never fall off the end of these statements: they end in
// an unconditional return, a loop with no break out of it, or an if/else whose
// every branch terminates.
pub fn block_terminates(stmts: &[Statement], exhaustive: &Exhaustive) -> bool {
    match stmts.last() {
        Some(Statement::Return(last)) => last.when.is_none(),
        Some(Statement::Loop(last)) => !breaks_out(&last.body),
        Some(Statement::Expression(last)) => expr_terminates(&last.expr, exhaustive),
        _ => false,
    }
}

// checker.ts:15444
pub(crate) fn body_terminates(body: &ArmBody, exhaustive: &Exhaustive) -> bool {
    match body {
        ArmBody::Body(body) => func_body_terminates(body, exhaustive),
        ArmBody::Expr(body) => expr_terminates(body, exhaustive),
    }
}

// bodyTerminates of a body that is no expression
fn func_body_terminates(body: &FuncBody, exhaustive: &Exhaustive) -> bool {
    match body {
        FuncBody::Block(body) => block_terminates(&body.stmts, exhaustive),
        FuncBody::Arrow(body) => expr_terminates(&body.expr, exhaustive),
    }
}

// checker.ts:15450
pub(crate) fn expr_terminates(expr: &Expr, exhaustive: &Exhaustive) -> bool {
    match expr {
        Expr::If(expr) => match &expr.else_ {
            Some(else_) => {
                func_body_terminates(&expr.then_branch, exhaustive)
                    && expr.elifs.iter().all(|e| func_body_terminates(&e.then_branch, exhaustive))
                    && func_body_terminates(else_, exhaustive)
            }
            None => false,
        },
        Expr::Match(expr) => {
            // Every arm returns, and some arm catches everything (a wildcard or a bare
            // binding), so no value falls through.
            // A match on an enum that handles every variant does too (exhaustive).
            let catch_all = exhaustive.contains(&expr.id)
                || expr.arms.iter().any(|arm| arm.patterns.iter().any(|p| matches!(p.kind(), MatchPatternKind::Wildcard | MatchPatternKind::Binding { .. })));
            catch_all && expr.arms.iter().all(|arm| body_terminates(&arm.body, exhaustive))
        }
        _ => false,
    }
}

// checker.ts:15466
// Whether a loop body contains a break for that loop (not for a nested loop).
pub(crate) fn breaks_out(body: &FuncBody) -> bool {
    fn visit_body(b: &FuncBody, found: &mut bool) {
        match b {
            FuncBody::Block(b) => {
                for st in &b.stmts {
                    visit_stmt(st, found);
                }
            }
            FuncBody::Arrow(b) => visit_expr(&b.expr, found),
        }
    }
    fn visit_stmt(st: &Statement, found: &mut bool) {
        if *found {
            return;
        }
        match st {
            Statement::Break(_) => *found = true,
            // a break in there leaves the inner loop
            Statement::While(_) | Statement::Loop(_) | Statement::For(_) => {}
            Statement::Expression(st) => visit_expr(&st.expr, found),
            Statement::Defer(st) => visit_expr(&st.expr, found),
            Statement::Let(st) => {
                if let Some(value) = &st.value {
                    visit_expr(value, found);
                }
            }
            Statement::Assignment(st) => visit_expr(&st.value, found),
            Statement::Return(st) => {
                if let Some(value) = &st.value {
                    visit_expr(value, found);
                }
            }
            _ => {}
        }
    }
    fn visit_expr(e: &Expr, found: &mut bool) {
        if *found {
            return;
        }
        match e {
            Expr::If(e) => {
                visit_body(&e.then_branch, found);
                for elif in &e.elifs {
                    visit_body(&elif.then_branch, found);
                }
                if let Some(else_) = &e.else_ {
                    visit_body(else_, found);
                }
            }
            Expr::Match(e) => {
                for arm in &e.arms {
                    match &arm.body {
                        ArmBody::Body(body) => visit_body(body, found),
                        ArmBody::Expr(body) => visit_expr(body, found),
                    }
                }
            }
            _ => {}
        }
    }
    let mut found = false;
    visit_body(body, &mut found);
    found
}

// What these functions give for hand-built values, for free.oracle.ents and
// for the examples, against what checker.ts gives for the same: the lines
// `bun crates/tools/checker-free-oracle.ts` builds, section by section, of
// which free.oracle.txt has the number and a hash. The lines here are built
// the same, in the same order: change both together. To see where a section
// differs, give the script a directory to write its lines to, run the tests
// with ENCANTIS_FREE_DUMP set to another, and compare the two.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{parse, ParseOptions};
    use PrimitiveName::*;

    trait Show {
        fn show(&self) -> String;
    }
    macro_rules! show_as_text {
        ($($t:ty),*) => { $(impl Show for $t { fn show(&self) -> String { self.to_string() } })* };
    }
    show_as_text!(str, String, bool, usize, u32, u64, i32, BigInt);
    impl Show for Str {
        fn show(&self) -> String {
            self.to_string()
        }
    }
    impl Show for f64 {
        fn show(&self) -> String {
            js_number(*self)
        }
    }
    impl<T: Show + ?Sized> Show for &T {
        fn show(&self) -> String {
            (**self).show()
        }
    }
    impl<T: Show> Show for Option<T> {
        fn show(&self) -> String {
            match self {
                Some(v) => v.show(),
                None => "null".to_string(),
            }
        }
    }
    impl<T: Show> Show for [T] {
        fn show(&self) -> String {
            format!("[{}]", self.iter().map(Show::show).collect::<Vec<_>>().join(","))
        }
    }
    impl<T: Show> Show for Vec<T> {
        fn show(&self) -> String {
            self.as_slice().show()
        }
    }
    impl<T: Show, const N: usize> Show for [T; N] {
        fn show(&self) -> String {
            self.as_slice().show()
        }
    }

    macro_rules! out {
        ($lines:expr, $($v:expr),+ $(,)?) => { $lines.push([$(Show::show(&$v)),+].join("\t")) };
    }

    type Sections = Vec<(String, Vec<String>)>;

    fn hash(text: &str) -> String {
        let mut h: u32 = 0x811c9dc5;
        for unit in text.encode_utf16() {
            h = (h ^ unit as u32).wrapping_mul(0x01000193);
        }
        format!("{h:08x}")
    }

    fn check(sections: Sections) {
        let fixture: HashMap<&str, (&str, &str)> = include_str!("free.oracle.txt")
            .lines()
            .map(|line| {
                let mut parts = line.split('\t');
                (parts.next().unwrap(), (parts.next().unwrap(), parts.next().unwrap()))
            })
            .collect();
        let dump = std::env::var("ENCANTIS_FREE_DUMP").ok();
        let mut wrong = Vec::new();
        for (name, lines) in &sections {
            let text = lines.join("\n");
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(format!("{dir}/{}.txt", name.replace(['/', '#'], "_")), format!("{text}\n")).unwrap();
            }
            let got = (lines.len().to_string(), hash(&text));
            match fixture.get(name.as_str()) {
                Some((count, hash)) if *count == got.0 && *hash == got.1 => {}
                expected => wrong.push(format!("{name}: {} lines, hash {}; the oracle has {expected:?}", got.0, got.1)),
            }
        }
        assert!(wrong.is_empty(), "sections that differ from checker.ts:\n{}", wrong.join("\n"));
    }

    fn ty(t: &Ty) -> String {
        type_to_string(t)
    }
    fn opt_ty(t: Option<Ty>) -> String {
        t.map_or("null".to_string(), |t| type_to_string(&t))
    }
    fn big(n: i64) -> BigInt {
        BigInt::from(n)
    }
    fn pow2(bits: u32) -> BigInt {
        BigInt::one() << bits
    }

    #[test]
    fn strings() {
        let mut l = Vec::new();
        for (t, v) in [(1, 0), (2, 0), (0, 1), (0, 3), (2, 1)] {
            out!(l, "comptimeArgsText", comptime_args_text(t, v, "the"));
        }
        for s in ["Pt", "x", "", "Éa"] {
            out!(l, "lowerFirst", lower_first(s));
        }
        for (s, n) in [
            ("abc", 10),
            ("hello world foo", 8),
            ("a\\u{1F600}bcdefgh", 8),
            ("ab\\n\\x41\\\"cdefgh", 9),
            ("😀😀😀😀😀", 7),
            ("abcdef", 3),
            ("abcdef", 2),
            ("\\u{zz}\\x4\\", 6),
        ] {
            out!(l, "shortened", shortened(s, n));
        }
        let long_key = format!("({}é😀)", "x:i32,".repeat(40));
        out!(l, "instanceName", instance_name("max", "u32", None, &mut |_| false));
        out!(l, "instanceName", instance_name("max", "u32", Some("main"), &mut |_| false));
        out!(l, "instanceName", instance_name("max", &long_key, None, &mut |_| false));
        out!(l, "instanceName", instance_name("max", &long_key, Some("lib~2"), &mut |name| !name.contains("~3>")));
        out!(l, "keyedName", keyed_name("hash:", "''u8", "", &mut |_| false));
        for s in ["hash:''u8", "%env-log", "f", "%a:b", ""] {
            out!(l, "declaredName", declared_name(s));
        }
        for s in ["./lib", "lib", "./sub/../lib.ents", "../x", "/abs/y.ents", "./a/", "./", "..", "a/../..", "", "/", "//a//b/./c/.."] {
            out!(l, "spelledAlike", spelled_alike(s));
        }
        for s in ["log", "env-log", "Log", "a_b9", "9a", "aé", "a.b", "", "a b", "aǅ", "a١", "aʰ"] {
            out!(l, "isCallableName", is_callable_name(s));
        }
        for (a, b) in [("kitten", "sitting"), ("", "abc"), ("abc", ""), ("flaw", "lawn"), ("a", "a"), ("😀a", "a")] {
            out!(l, "editDistance", edit_distance(a, b));
        }
        for n in [big(-1), big(0), big(4294967295), big(4294967296)] {
            out!(l, "lengthProblem", length_problem(&n));
        }
        for (name, n) in [("u8", big(0)), ("u8", big(256)), ("u8", big(257)), ("u32", big(1)), ("u64", pow2(64) + big(1))] {
            out!(l, "boundProblem", bound_problem(name, &n));
        }
        for s in ["unknown 'x' — did you mean 'k'?", "no hint", "a — did you mean 'k' b — did you mean 'z'? c", " — did you mean ''?"] {
            out!(l, "withoutHint", without_hint(s));
        }
        for s in ["Element", "Canvas", "apple", "Umbrella", ""] {
            out!(l, "article", article(s));
        }
        for s in ["plain", "a\"b\\c", "tab\there\nnl\r'", "\u{1}\u{7f}\u{9f}\u{a0}é😀"] {
            out!(l, "spellString", spell_string(s));
        }
        out!(l, "spellCodepoints", spell_codepoints(&[39, 97, 34, 92, 10], '\''));
        out!(l, "notAString", not_a_string(&[111, 107, 34]));
        let byte_lists: [&[u8]; 8] = [&[0x61], &[0xc3, 0xa9], &[0xff], &[0x61, 0x62], &[0xef, 0xbb, 0xbf, 0x61], &[], &[0xf0, 0x9f, 0x98, 0x80], &[0x27]];
        for bytes in byte_lists {
            out!(l, "notACharacter", not_a_character(bytes), one_character(bytes));
        }
        let bigs = [
            big(0),
            big(1),
            big(-1),
            big(16777217),
            pow2(53) + big(1),
            pow2(60) + pow2(36),
            pow2(60) + pow2(36) + big(1),
            pow2(24) + big(1),
            pow2(25) + big(3),
            -(pow2(70) + big(12345)),
            pow2(200) - big(1),
        ];
        for n in bigs {
            out!(l, "nearestF32", nearest_f32(&n));
        }
        for list in [vec![], vec!["x"], vec!["x", "y"], vec!["x", "y", "z"]] {
            let list: Vec<Str> = list.into_iter().map(Str::from).collect();
            out!(l, "spoken", spoken(&list, "and"), spoken(&list, "or"));
        }
        out!(l, "tooLarge", too_large("Big"));
        out!(l, "arrayTooLarge", array_too_large(&array(primitive(U8, None), Some(vec![ArraySize::Fixed(5.0)])), 2f64.powi(33)));
        out!(l, "isUnsignedName", is_unsigned_name("u8"), is_unsigned_name("i8"));
        check(vec![("strings".to_string(), l)]);
    }

    // The types of the oracle's TYPES, with those it names
    struct Types {
        all: Vec<Ty>,
        fns: Vec<Ty>,
        u8: Ty,
        pt: Ty,
        named_pt: Ty,
        pu8: Ty,
        ci5: Ty,
        fwd: Ty,
    }

    fn types() -> Types {
        let p = |name: PrimitiveName| primitive(name, None);
        let (u8, i8, i32, u32, i64, u64, u128, f32, f64, bool) = (p(U8), p(I8), p(I32), p(U32), p(I64), p(U64), p(U128), p(F32), p(F64), p(Bool));
        let f = |name: &str, t: &Ty| field(Some(name), t.clone());
        let g = |t: &Ty| field(None, t.clone());
        let fixed = |sizes: &[f64]| Some(sizes.iter().map(|n| ArraySize::Fixed(*n)).collect::<Vec<_>>());
        let pt = tuple(vec![f("x", &i32), f("y", &f64)]);
        let named_pt = named("Pt", pt.clone());
        let ci5 = comptime_int(big(5), false);
        let cf15 = comptime_float(1.5);
        let pu8 = pointer(u8.clone(), false, false, false);
        let en = enum_type(vec![variant("Red", None), variant("Rgb", Some(vec![f("r", &u8), f("g", &u8), f("b", &u8)])), variant("Num", Some(vec![g(&f64)]))], Some("Color"));
        let fwd = forward_ref("Later");
        let canvas = host_ref("Canvas", false);
        let rec = recovery();
        let acc = named("Acc", tuple(vec![f("sum", &f64), f("n", &u32)]));
        let fns = vec![
            func(vec![f("a", &i32), f("b", &i32)], vec![g(&bool)]),
            func(vec![g(&f64)], vec![f("sum", &f64), f("n", &u32)]),
            func(vec![g(&f64)], vec![g(&acc)]),
            func(vec![f("p", &named_pt), g(&slice(u8.clone(), false, false))], vec![]),
            func(vec![g(&i32), g(&i32)], vec![f("ok", &bool)]),
        ];
        let all = vec![
            u8.clone(),
            i8,
            i32.clone(),
            u32.clone(),
            i64,
            u64,
            u128,
            f32.clone(),
            f64.clone(),
            bool.clone(),
            primitive(U32, Some(12.0)),
            pt.clone(),
            named_pt.clone(),
            named("Idx", u32.clone()),
            tuple(vec![g(&u8), g(&bool)]),
            ci5.clone(),
            comptime_int(big(-3), false),
            comptime_int(big(0), false),
            comptime_int(big(-2147483648), false),
            comptime_int(big(2147483648), false),
            cf15.clone(),
            tuple(vec![f("y", &ci5), f("x", &u8)]),
            tuple(vec![g(&ci5), g(&cf15)]),
            tuple(vec![f("y", &f64), f("x", &i32)]),
            pu8.clone(),
            pointer(named_pt.clone(), false, true, false),
            pointer(named_pt.clone(), false, false, true),
            pointer(pt.clone(), false, false, false),
            pointer(u8.clone(), true, false, false),
            slice(u8.clone(), false, false),
            slice(u8.clone(), true, false),
            slice(u8.clone(), false, true),
            slice(named_pt.clone(), false, false),
            array(u8.clone(), fixed(&[4.0])),
            array(f32, fixed(&[3.0, 4.0])),
            array(u8.clone(), Some(vec![ArraySize::Null])),
            array(u8.clone(), Some(vec![ArraySize::Fixed(4.0), ArraySize::Prefix])),
            many_pointer(u8.clone(), false),
            ptr_array(u8.clone(), 4.0),
            pointer(array(u8.clone(), fixed(&[5.0])), false, true, false),
            array(slice(u8.clone(), false, false), fixed(&[2.0])),
            comptime_array_literal(ci5.clone(), 3.0),
            comptime_list(vec![ci5.clone(), cf15.clone()]),
            comptime_array_literal(u8.clone(), 3.0),
            canvas.clone(),
            host_ref("Canvas", true),
            host_ref("Element", false),
            tuple(vec![f("c", &canvas), f("n", &u32)]),
            en.clone(),
            named("Color", en),
            fwd.clone(),
            fns[0].clone(),
            fns[1].clone(),
            rec.clone(),
            pointer(rec.clone(), false, false, false),
            slice(rec.clone(), false, false),
            tuple(vec![g(&rec), g(&ci5)]),
            named("P8", pu8.clone()),
            named("Bad", rec.clone()),
            array(rec.clone(), fixed(&[2.0])),
            pointer(array(rec, fixed(&[2.0])), false, false, false),
            pointer(array(array(array(i32.clone(), fixed(&[2.0])), fixed(&[2.0])), fixed(&[2.0])), false, false, false),
            pointer(array(array(u8.clone(), fixed(&[4.0])), fixed(&[3.0])), false, true, false),
            slice(array(u8.clone(), fixed(&[4.0])), false, false),
            void(),
            tuple(vec![]),
            tuple(vec![f("name", &ptr_array(u8.clone(), 3.0)), f("n", &u32)]),
            tuple(vec![f("name", &ptr_array(u8.clone(), 5.0)), f("n", &u32)]),
            tuple(vec![f("n", &u32), f("name", &pointer(array(u8.clone(), fixed(&[7.0])), false, true, false))]),
            tuple(vec![f("a", &tuple(vec![g(&primitive(U32, Some(12.0))), g(&named_pt)])), f("b", &named("Idx", primitive(U8, Some(16.0))))]),
        ];
        Types { all, fns, u8, pt, named_pt, pu8, ci5, fwd }
    }

    const OPS: [&str; 8] = ["+", "%", "&", "<<", "+|", "==", "/", "<"];

    #[test]
    fn types_alone() {
        let t = types();
        let mut l = Vec::new();
        let ident = Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), span: Span { start: 0, end: 1 }, name: Str::from("x") }));
        let refs = [t.fwd.clone(), t.pt.clone(), t.u8.clone()];
        for (i, t) in t.all.iter().enumerate() {
            out!(l, i, ty(t), t.kind());
            out!(l, i, "hasNoLength", has_no_length(t));
            out!(l, i, "hasMember", ["x", "ptr", "len", "wid", "n"].map(|n| has_member(t, n)));
            out!(l, i, "unresolved", unresolved(t), unresolved_kind(t), holds_refused(t), points_to_refused(t));
            out!(l, i, "constants", only_constants(t), has_own_type(t), is_unit(t), is_comptime_number(t), is_scalar(t), holds_constant(t));
            out!(l, i, "plain", ty(&plain(t)), Rc::ptr_eq(&plain(t), t));
            out!(l, i, "withoutRanges", ty(&without_ranges(t)), Rc::ptr_eq(&without_ranges(t), t));
            out!(l, i, "stripMax", ty(&strip_max(t)), Rc::ptr_eq(&strip_max(t), t));
            let mut names = Vec::new();
            type_names_in(t, &mut names);
            out!(l, i, "typeNamesIn", names);
            out!(l, i, "unresolvedName", unresolved_name(t, &[]), unresolved_name(t, &[Str::from("Later")]));
            out!(l, i, "containsByValue", contains_by_value(t, &refs, &mut TySet::new()));
            out!(l, i, "isF32", is_f32(Some(t)), is_f32(None));
            out!(l, i, "arrayBytes", if t.as_array().is_some() { array_bytes(t).show() } else { "none".to_string() });
            out!(l, i, "nullQuestion", null_question(t));
            out!(l, i, "noDefault", no_default(t));
            out!(l, i, "noConstant", no_constant(t));
            out!(l, i, "operandProblem", OPS.map(|op| operand_problem(op, t)));
            out!(l, i, "shiftWidth", shift_width(Some(t)), shift_width(None), holds_address(Some(t)), holds_address(None));
            out!(l, i, "countedElement", opt_ty(counted_element(t)));
            out!(l, i, "unsignedLimit", unsigned_limit(t));
            out!(l, i, "holdsSlice", holds_slice(t, &mut TySet::new()), wants_address(t));
            out!(l, i, "magnitude", magnitude(t));
            let values = [big(-129), big(255), big(256), pow2(31), pow2(32), -pow2(31) - big(1), pow2(127), pow2(128)];
            out!(l, i, "hasBitsFor", values.map(|v| has_bits_for(t, &v)));
            out!(l, i, "rowsAdvice", rows_advice(t));
            out!(l, i, "zeroRows", zero_rows(t, "row"), zero_rows(t, "t"), zero_rows(t, "cells"), zero_rows(t, "row2"));
            match &**t {
                ResolvedType::Primitive(_) => out!(l, i, "representation", representation(t)),
                ResolvedType::ComptimeInt(_) => out!(l, i, "addressType", ty(&address_type(t))),
                ResolvedType::Host(_) => out!(l, i, "host", none_is_written(t), never_null(t)),
                ResolvedType::Enum(e) => out!(l, i, "enum", enum_as_value("Color", t), e.variants.iter().map(variant_form).collect::<Vec<_>>()),
                _ => {}
            }
            out!(l, i, "settles", settles(&ident, t));
        }
        check(vec![("types".to_string(), l)]);
    }

    #[test]
    fn types_in_pairs() {
        let t = types();
        let mut l = Vec::new();
        for (i, a) in t.all.iter().enumerate() {
            for (j, b) in t.all.iter().enumerate() {
                out!(l, i, j, "byFieldNames", ty(&by_field_names(a, b)));
                out!(l, i, j, "literalsAs", ty(&literals_as(a, b)));
                out!(l, i, j, "fillRefused", ty(&fill_refused(a, b)));
                out!(l, i, j, "noOperator", no_operator("==", a, b), no_operator("+", a, b));
                out!(l, i, j, "unresolvedOptional", unresolved_optional(a, b));
                out!(l, i, j, "castProblem", cast_problem(a, b));
                out!(l, i, j, "sameRepresentation", same_representation(a, b), const_of(a, b), stands_in_for(a, b));
                out!(l, i, j, "reordered", reordered(a, b, "Pt"));
            }
        }
        check(vec![("pairs".to_string(), l)]);
    }

    #[test]
    fn types_in_lists() {
        let t = types();
        let mut l = Vec::new();
        for (i, a) in t.fns.iter().enumerate() {
            out!(l, i, "signatureText", signature_text(a), params_key(a), params_text(a));
            for (j, b) in t.fns.iter().enumerate() {
                out!(l, i, j, "sameSignature", same_signature(a, b));
            }
        }
        let lists: [&[usize]; 16] = [
            &[15, 16],
            &[15, 20],
            &[22, 22],
            &[21, 22],
            &[41, 41],
            &[41, 43],
            &[15, 2],
            &[16, 17, 18, 19],
            &[19, 18],
            &[20, 15],
            &[64, 65],
            &[64, 66],
            &[64, 65, 66],
            &[64, 11],
            &[11, 12],
            &[64, 64],
        ];
        for (i, list) in lists.iter().enumerate() {
            let list: Vec<Ty> = list.iter().map(|k| t.all[*k].clone()).collect();
            let shape = refused_shape(&list);
            out!(l, i, "refusedShape", opt_ty(shape.clone()), shape.is_some_and(|s| is_recovery(&s)));
            out!(l, i, "standIn", ty(&stand_in(&list)));
            out!(l, i, "arraysOfOtherLengthsAsSlices", arrays_of_other_lengths_as_slices(&list).iter().map(ty).collect::<Vec<_>>());
        }
        check(vec![("lists".to_string(), l)]);
    }

    fn value(v: Option<ComptimeValue>) -> String {
        match v {
            None => "null".to_string(),
            Some(ComptimeValue::Int { value }) => format!("int:{value}:null"),
            Some(ComptimeValue::Float { value, f32 }) => format!("float:{}:{}", js_number(value), f32.show()),
            Some(ComptimeValue::Bool { value }) => format!("bool:{value}:null"),
            Some(ComptimeValue::DataPtr { id }) => format!("data_ptr:{id}:null"),
            Some(other) => other.kind().to_string(),
        }
    }

    #[test]
    fn constants() {
        let t = types();
        let int = |value: BigInt| ComptimeValue::Int { value };
        let float = |value: f64| ComptimeValue::Float { value, f32: None };
        let mut values = vec![int(big(0)), int(big(5)), int(big(-3)), int(big(300)), int(big(-129)), int(pow2(40)), int(pow2(70) + big(7)), int(-pow2(63) - big(1)), int(big(16777217))];
        values.extend([1.5, -2.7, 3e10, 1e30, -0.5, 255.9, -129.2, 4294967296.0, f64::NAN, 0.1].map(float));
        values.push(ComptimeValue::Float { value: 0.1, f32: Some(0.10000000149011612) });
        values.push(ComptimeValue::Bool { value: true });
        values.push(ComptimeValue::Bool { value: false });
        values.push(ComptimeValue::DataPtr { id: 12 });
        let mut l = Vec::new();
        for (i, v) in values.iter().enumerate() {
            for j in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 24, 44] {
                out!(l, i, j, value(Some(constant_in(v, &t.all[j]))), value(cast_constant(v, &t.all[j])));
            }
        }
        check(vec![("constants".to_string(), l)]);
    }

    #[test]
    fn symbols() {
        let t = types();
        let u8 = &t.u8;
        let one = ComptimeValue::Int { value: big(1) };
        let alias = Rc::new(Symbol::Func(FuncSym { alias: Some(Str::from("lt")), ..FuncSym::new(t.fns[0].clone(), false) }));
        let symbols = [
            Symbol::new_param(u8.clone()),
            Symbol::new_return(u8.clone()),
            Symbol::new_global(u8.clone(), false),
            Symbol::new_local(u8.clone(), None),
            Symbol::new_local(u8.clone(), Some(BindingKind::Loop)),
            Symbol::new_local(u8.clone(), Some(BindingKind::IfLet)),
            Symbol::new_local(u8.clone(), Some(BindingKind::Match)),
            Symbol::new_def(u8.clone(), one.clone(), false),
            Symbol::new_def(u8.clone(), one, true),
            Symbol::new_def(t.pu8.clone(), ComptimeValue::DataPtr { id: 3 }, false),
            Symbol::new_func(t.fns[0].clone(), false),
            alias,
            Symbol::new_type(u8.clone(), false),
            Symbol::new_variant(t.all[48].clone(), 1),
        ];
        let mut l = Vec::new();
        for sym in &symbols {
            out!(l, sym.kind(), taken_name(sym), not_a_variable(sym), is_variable(sym), opt_ty(type_of_symbol(Some(sym))));
        }
        out!(l, opt_ty(type_of_symbol(None)));
        let captured: Vec<Var> = ["a", "b", "c"].iter().enumerate().map(|(i, name)| CapturedVar::new(i as u32 + 1, name, u8.clone())).collect();
        let given = |name: &str, sets: Option<CaptureSets>| ComptimeValue::Func { name: Str::from(name), ty: t.fns[0].clone(), inline: false, sets: sets.map(Rc::new), shown: None };
        let hidden = hidden_captures(&[
            ComptimeValue::Type { ty: u8.clone() },
            given("f", Some(CaptureSets { captures: vec![captured[0].clone(), captured[1].clone()], writes: vec![captured[1].clone()] })),
            given("g", None),
            given("h", Some(CaptureSets { captures: vec![captured[2].clone(), captured[0].clone()], writes: vec![captured[0].clone(), captured[2].clone()] })),
        ]);
        out!(l, "hiddenCaptures", hidden.captures.iter().map(|v| v.name.clone()).collect::<Vec<_>>(), hidden.writes.iter().map(|v| v.name.clone()).collect::<Vec<_>>());
        let five = value_literal("n", &big(5));
        let LiteralValue::Int { value, radix } = &five.value else { panic!("valueLiteral: not an integer") };
        out!(l, "valueLiteral", "LiteralExpr", value, *radix as u32, five.param, five.span.start, five.span.end);
        check(vec![("symbols".to_string(), l)]);
    }

    fn kind_of(e: Option<&Expr>) -> &'static str {
        e.map_or("null", Expr::kind)
    }
    fn type_text_of(t: Option<Type>) -> String {
        t.map_or("null".to_string(), |t| type_text(&t))
    }
    fn name_at(d: &P<FuncDecl>) -> Offset {
        d.ident_span.map_or(d.span.start, |s| s.start)
    }
    fn own_names(own: &IndexMap<Str, Vec<OwnName>>) -> Vec<String> {
        own.iter()
            .map(|(k, v)| {
                let places: Vec<String> = v.iter().map(|o| format!("{}/{}/{}-{}", o.at, o.func.as_ref().map_or("-".to_string(), |f| f.ident.show()), o.block.start, o.block.end)).collect();
                format!("{k}={}", places.join("+"))
            })
            .collect()
    }
    fn offsets(names: &IndexMap<Str, Vec<Offset>>) -> Vec<String> {
        names.iter().map(|(k, v)| format!("{k}={}", v.show())).collect()
    }
    // Every node under these, parents first
    fn nodes(under: &AnyNode) -> Vec<AnyNode> {
        let mut found = Vec::new();
        under.walk(&mut |n| {
            if !matches!(n, AnyNode::List(_)) {
                found.push(n.clone());
            }
            true
        });
        found
    }

    fn read(n: &AnyNode, skip: Option<&mut dyn FnMut(&AnyNode) -> bool>) -> Vec<Str> {
        let mut found = Vec::new();
        unknown_names(n, &mut found, skip);
        found.iter().map(|i| i.name.clone()).collect()
    }

    fn from_source(name: &str, text: &str, every: usize, sections: &mut Sections) {
        let t = types();
        let module = parse(text, &ParseOptions::default()).module.unwrap_or_else(|| panic!("{name} does not parse"));
        let all = nodes(&AnyNode::list(&module.decls));
        let none = Exhaustive::default();

        let mut l = Vec::new();
        for n in &all {
            if let Some(ty) = n.as_type() {
                out!(l, n.kind(), type_text(&ty), shown_type_text(&ty));
            }
        }
        sections.push((format!("{name}#types"), l));

        let mut l = Vec::new();
        let places: HashMap<NodeId, String> = all.iter().filter_map(|n| n.as_expr()).map(|e| (e.id(), format!("{}@{}", e.kind(), e.span().start))).collect();
        for n in &all {
            let Some(e) = n.as_expr() else { continue };
            let count = literal_count(&e, &mut |c| match c {
                Expr::Literal(c) => match &c.value {
                    LiteralValue::Int { value, .. } => Some(ComptimeValue::Int { value: value.clone() }),
                    _ => None,
                },
                _ => None,
            });
            let mut annotations = Vec::new();
            annotations_in(n, &mut annotations);
            out!(
                l,
                e.kind(),
                e.span().start,
                expr_text(&e),
                cast_text(&e),
                length_text(&e),
                literal_text(&e),
                is_number_literal(&e),
                named_literal(&e),
                gives_named_literal(&e),
                is_array_literal(&e),
                written_literal(&e, &mut |_| None),
                written_literal(&e, &mut |_| Some(t.u8.clone())),
                type_text_of(type_of_arg(&e, None, None)),
                type_text_of(type_of_arg(&e, None, Some(&mut |v: &str| v == "Rgb" || v == "Red"))),
                writes_rows(&e),
                quoted_codepoints(&e),
                string_bytes(&e).map(|bytes| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
                ungrouped(&e).kind(),
                addressed_literal(&e).kind(),
                kind_of(grouped_expr(&e).as_ref()),
                count,
                kind_of(cast_operand(&e).as_ref()),
                expr_terminates(&e, &none),
                written_mut(&e),
                laid_out_literal(&e, &comptime_list(vec![t.ci5.clone()]), &t.pu8),
                read(n, None),
                read(n, Some(&mut |s: &AnyNode| matches!(s, AnyNode::CallExpr(_)))),
                annotations.len(),
                holds_node(n, &mut |s| matches!(s, AnyNode::CallExpr(_))),
            );
            let mut parts = IndexSet::default();
            literal_parts(&e, &mut parts);
            out!(l, "parts", parts.iter().map(|id| places[id].clone()).collect::<Vec<_>>());
        }
        // Last of the expressions: it marks them
        for n in &all {
            let Some(e) = n.as_expr() else { continue };
            mark_mut(&e);
            let marked = match &e {
                Expr::Literal(e) => e.mutable.get(),
                Expr::Array(e) => e.mutable.get(),
                Expr::Repeat(e) => e.mutable.get(),
                Expr::Tuple(e) => e.mutable.get(),
                _ => false,
            };
            out!(l, "markMut", marked, written_mut(&e));
        }
        sections.push((format!("{name}#exprs"), l));

        let mut l = Vec::new();
        let roots = [
            t.pt.clone(),
            t.named_pt.clone(),
            slice(t.u8.clone(), false, false),
            array(t.u8.clone(), Some(vec![ArraySize::Fixed(4.0)])),
            t.pu8.clone(),
            tuple(vec![field(Some("s"), slice(t.u8.clone(), false, false)), field(Some("a"), array(t.named_pt.clone(), Some(vec![ArraySize::Fixed(2.0)])))]),
        ];
        let nested_in_module = nested_decls_in(&AnyNode::list(&module.decls)).len();
        for n in &all {
            match n {
                AnyNode::FuncDecl(d) => {
                    let body = AnyNode::from(&d.body);
                    let arm = ArmBody::Body(d.body.clone());
                    out!(l, "func", d.ident, is_generic_decl(d), is_generic_signature(&d.signature), generic_params(d).len(), [0, 1, 2, 3, 4, 5, 6].map(|k| receiver_slot(d, k)));
                    out!(l, "localNames", local_names(d).iter().cloned().collect::<Vec<_>>());
                    let NamesIn { names, locals } = names_in(d);
                    out!(
                        l,
                        "namesIn",
                        names.iter().map(|u| format!("{}@{}{}", u.name, u.offset, if u.called { "!" } else { "" })).collect::<Vec<_>>(),
                        locals.iter().cloned().collect::<Vec<_>>()
                    );
                    out!(l, "freeNamesOf", offsets(&free_names_of(d)));
                    let own = own_names_of(Some(&d.signature), &FrameBody::Body(d.body.clone()), d.span, &mut name_at);
                    out!(l, "ownNamesOf", own_names(&own));
                    for (k, v) in &own {
                        out!(l, "firstOwnBefore", k, [0, v[0].at, v[0].at + 1, 1_000_000_000].map(|a| first_own_before(v, a).map(|o| o.at)));
                    }
                    let names = names_in_body(&d.body);
                    out!(l, "namesInBody", offsets(&names.values), names.methods.iter().cloned().collect::<Vec<_>>());
                    out!(l, "targets", names.targets.iter().map(|t| format!("{}/{}", t.root, t.target.as_ref().map_or("null", LValue::kind))).collect::<Vec<_>>());
                    out!(l, "nestedDeclsIn", nested_decls_in(&body).iter().map(|x| x.ident.show()).collect::<Vec<_>>(), nested_in_module);
                    out!(l, "exitsIn", exits_in(n, &mut HashMap::default()), exits_in(&body, &mut HashMap::default()));
                    let ends = match &d.body {
                        FuncBody::Block(b) => block_terminates(&b.stmts, &none).to_string(),
                        FuncBody::Arrow(_) => "arrow".to_string(),
                    };
                    out!(
                        l,
                        "ends",
                        ends,
                        body_terminates(&arm, &none),
                        body_exits(&arm, &none),
                        breaks_out(&d.body),
                        always_exits(&d.body),
                        body_gives_named_literal(&d.body),
                        kind_of(body_value(&arm).as_ref())
                    );
                    let mut lengths = Vec::new();
                    signature_lengths(&AnyNode::from(&d.signature), &mut lengths);
                    out!(l, "signatureLengths", lengths.iter().map(length_text).collect::<Vec<_>>());
                    let mut uses = Vec::new();
                    type_uses(n, &mut uses);
                    let mut outside = Vec::new();
                    applications_outside(n, &HashSet::default(), &mut outside);
                    out!(l, "typeUses", uses.iter().map(|u| format!("{}:{}", u.kind(), u.name())).collect::<Vec<_>>(), type_applications(n).len(), outside.len());
                    let mut fields = IndexSet::default();
                    field_names(n, &mut fields);
                    out!(l, "fieldNames", fields.iter().cloned().collect::<Vec<_>>());
                    let mut marks = Vec::new();
                    literal_marks(&body, &mut |_| false, &mut marks);
                    out!(l, "literalMarks", marks.iter().map(|(e, m)| format!("{}:{}:{}", e.kind(), m.mutable, m.data_id.show())).collect::<Vec<_>>());
                    let mut marks = Vec::new();
                    literal_marks(&body, &mut |c| matches!(c.callee, Expr::Ident(_)), &mut marks);
                    out!(l, "literalMarks", marks.len());
                    let fields = generic_params(d);
                    if is_generic_decl(d) && fields.iter().all(|x| !x.comptime || !matches!(x.ty, Type::Func(_))) {
                        // An instance: u8 for each type parameter, 3 for each value parameter
                        let comptime: Vec<P<Field>> = fields.iter().filter(|x| x.comptime).cloned().collect();
                        let values: Vec<ComptimeValue> =
                            comptime.iter().map(|x| if matches!(x.ty, Type::TypeType(_)) { ComptimeValue::Type { ty: t.u8.clone() } } else { ComptimeValue::Int { value: big(3) } }).collect();
                        for signature_only in [false, true] {
                            let copy = bind_types(d, &comptime, &values, 1000, signature_only);
                            out!(l, "bindTypes", type_text(&copy.signature.input), type_text(&copy.signature.output), copy.signature.span.start, copy.body.span().start);
                            let copies = instance_nodes(d, &copy);
                            let pairs: Vec<String> = nodes(n)
                                .iter()
                                .filter(|o| o.as_expr().is_some() || o.as_type().is_some() || matches!(o, AnyNode::Field(_)))
                                .map(|o| format!("{}>{}", o.kind(), o.id().and_then(|id| copies.get(&id)).map_or("null", AnyNode::kind)))
                                .collect();
                            out!(l, "instanceNodes", pairs);
                        }
                    }
                    let type_params: Vec<Str> = fields.iter().filter(|x| x.comptime).map(|x| x.ident.clone().unwrap()).collect();
                    let mut type_func = |applied: &P<TypeApply>| {
                        module.decls.iter().find_map(|x| match x {
                            Declaration::TypeFunc(x) if x.ident == applied.name => Some(x.body.clone()),
                            _ => None,
                        })
                    };
                    let decided: IndexMap<Str, Ty> = [(Str::from("T"), t.u8.clone()), (Str::from("n"), t.ci5.clone())].into_iter().collect();
                    for field in &fields {
                        if field.comptime {
                            continue;
                        }
                        for expanded in [false, true] {
                            macro_rules! expand {
                                () => {
                                    if expanded {
                                        Some(&mut type_func as &mut ExpandTypeApply<'_>)
                                    } else {
                                        None
                                    }
                                };
                            }
                            out!(
                                l,
                                "mentionsUnbound",
                                field.ident,
                                mentions_unbound(&field.ty, &type_params, &IndexMap::default(), expand!(), &[]),
                                mentions_unbound(&field.ty, &type_params, &decided, expand!(), &[])
                            );
                            let uses: Vec<String> = length_uses(&field.ty, "n", expand!(), None, &[])
                                .iter()
                                .map(|u| {
                                    format!(
                                        "{}/{}/{}",
                                        u.alone,
                                        u.length.as_ref().map_or("null".to_string(), length_text),
                                        u.applied.as_ref().map_or("null".to_string(), |a| type_text(&Type::Apply(a.clone())))
                                    )
                                })
                                .collect();
                            out!(l, "lengthUses", uses);
                            for (i, actual) in t.all.iter().enumerate() {
                                for by_value in [true, false] {
                                    let mut bound = IndexMap::default();
                                    match_type(&field.ty, actual, &type_params, &mut bound, by_value, expand!(), &[]);
                                    if !bound.is_empty() {
                                        out!(l, "matchType", field.ident, i, by_value, bound.iter().map(|(k, v)| format!("{k}={}", ty(v))).collect::<Vec<_>>());
                                    }
                                }
                            }
                        }
                    }
                }
                AnyNode::TypeFuncDecl(d) => out!(l, "typeFuncForm", type_func_form(d)),
                AnyNode::TestDecl(d) => {
                    let own = own_names_of(None, &FrameBody::Items(d.children.clone().into()), d.span, &mut name_at);
                    out!(l, "test", d.name, own_names(&own));
                }
                AnyNode::AssignmentStmt(st) => out!(l, "assign", target_root(&st.target).map(|r| r.name.clone()), roots.clone().map(|r| assigns_its_root(&st.target, &r))),
                AnyNode::LetStmt(_) | AnyNode::SetStmt(_) | AnyNode::GlobalDecl(_) => {
                    let pattern = match n {
                        AnyNode::LetStmt(st) => &st.pattern,
                        AnyNode::SetStmt(st) => &st.pattern,
                        AnyNode::GlobalDecl(st) => &st.pattern,
                        _ => unreachable!(),
                    };
                    let mut found = Vec::new();
                    set_pattern_names(pattern, &mut found);
                    out!(l, "setPatternNames", found.iter().map(|x| format!("{}@{}", x.name, x.at)).collect::<Vec<_>>());
                }
                AnyNode::Block(_) | AnyNode::ArrowBody(_) => out!(l, "codeEntries", code_entries(n).iter().map(AnyNode::kind).collect::<Vec<_>>()),
                _ => {}
            }
        }
        sections.push((format!("{name}#decls"), l));

        let mut l = Vec::new();
        for n in &all {
            match n {
                AnyNode::MatchPattern(pattern) => {
                    let mut said: Vec<String> = Vec::new();
                    let kind = if n.kind() == "tuple" { BindingKind::IfLet } else { BindingKind::Match };
                    let mut clashes: IndexSet<Str> = [Str::from("b")].into_iter().collect();
                    let twice = bound_twice(pattern, kind, &mut clashes, &mut |m| said.push(m.to_string()), &mut |a| format!(" (at {a})"));
                    let bindings: Vec<Binding> = pattern_bindings(pattern, 7).into_iter().map(|b| Binding { name: b.name, ty: t.u8.clone(), at: b.at }).collect();
                    out!(
                        l,
                        n.kind(),
                        pattern_text(pattern),
                        pattern_bindings(pattern, 7).iter().map(|b| format!("{}@{}", b.name, b.at)).collect::<Vec<_>>(),
                        if n.kind() == "constructor" { struct_pattern_hint(pattern) } else { "-".to_string() },
                        twice,
                        said,
                        once_each(&bindings, &twice).iter().map(|b| format!("{}:{}", b.name, if is_recovery(&b.ty) { "refused".to_string() } else { ty(&b.ty) })).collect::<Vec<_>>(),
                    );
                }
                AnyNode::ForBinding(binding) => out!(l, "forNames", for_names(binding).iter().map(|x| format!("{}@{}/{}", x.name, x.offset, x.index)).collect::<Vec<_>>()),
                AnyNode::TuplePattern(pattern) => {
                    for e in &pattern.elements {
                        if matches!(e.kind(), PatternElementKind::Named { .. }) {
                            out!(l, "namedPartAt", named_part_at(e));
                        }
                    }
                }
                _ => {}
            }
        }
        sections.push((format!("{name}#patterns"), l));

        let mut l = Vec::new();
        out!(l, "testsToRun", tests_to_run(&module.decls).iter().map(|t| format!("{}|{}|{}", t.export_name, t.title, shortened(&spell_string(&t.title), 12))).collect::<Vec<_>>());
        out!(l, "testIds", test_ids(&module.decls).iter().map(|(d, id)| format!("{id}={}", d.name.show())).collect::<Vec<_>>());
        for n in &all {
            if let AnyNode::ImportItem(item) = n {
                out!(l, "callableName", callable_name(item));
            }
        }
        let length = utf16_len(text);
        out!(l, "fieldNamedAt", (0..=length).step_by(every).filter(|offset| field_named_at(&module, *offset)).collect::<Vec<_>>());
        for offset in (0..=length).step_by(13) {
            let around = generic_around(&module, offset);
            let declaring = ["T", "x", "n", "a", "first"].map(|id| match generic_declaring(&module, offset, id) {
                Some(GenericDecl::Func(d)) => format!("FuncDecl:{}", d.ident.show()),
                Some(GenericDecl::TypeFunc(d)) => format!("TypeFuncDecl:{}", d.ident),
                None => "null".to_string(),
            });
            if around.is_some() || declaring.iter().any(|d| d != "null") {
                out!(l, "generic", offset, around.map_or("null".to_string(), |d| d.ident.show()), declaring);
            }
        }
        sections.push((format!("{name}#module"), l));
    }

    #[test]
    fn the_oracle_source() {
        let mut sections = Vec::new();
        from_source("free.oracle.ents", include_str!("free.oracle.ents"), 1, &mut sections);
        check(sections);
    }

    #[test]
    fn the_examples() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut sections = Vec::new();
        for dir in ["examples/types", "examples/generics"] {
            let mut files: Vec<String> = std::fs::read_dir(root.join(dir)).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).filter(|file| file.ends_with(".ents")).collect();
            files.sort();
            for file in files {
                let text = std::fs::read_to_string(root.join(dir).join(&file)).unwrap();
                from_source(&format!("{dir}/{file}"), &text, 7, &mut sections);
            }
        }
        check(sections);
    }
}
