//! What a generic is in each instance the program makes of it, for the editor
//! (queries.rs and meta.rs, which the language server shows): the port of
//! `packages/compiler/instances.ts`.
//!
//! A generic function's body is checked only in its instances, each a copy of
//! the declaration at offsets of its own (instance i at i * INSTANCE_STRIDE +
//! original). What a name in the body is, it is in an instance, and it may be
//! something else in the next: a parameter `x: T` is a u32 in
//! index_of(T = u32) and an f64 in index_of(T = f64), and a call eq(y, x) calls
//! one function of that name in one instance and another in the next. So a
//! generic's own names are shown with the type they are declared with, in
//! terms of its type parameters, and with what they are in each instance; a
//! call in its body with the function each instance calls. A generic type is
//! shown with each of its applications.
//!
//! Nothing here reads a file: meta.rs runs in the language server's web
//! worker too.
//!
//! # The tables of a check
//!
//! TypeScript keeps, in WeakMaps keyed by the check's result, by the module
//! and by a generic's declaration, tables it makes once (`caches`,
//! `writtenTypes`, `genericsOf`). Here they are one `Cache`, which lives
//! while a scope is open for the module and its check: `cached(module, check,
//! || ..)`. Every function of the editor opens one around what it does, so a
//! caller needs none; one who asks many things of one check (a language
//! server answering for a document, a test) opens one around them all, and
//! the tables are then made once. The checker's tables are keyed by a node's
//! id, and the editor asks by offset: the nodes are found in the module, which
//! is why the functions that TypeScript gives the check alone take the module
//! too (`ident_type_at`, `member_type_at`, `binding_type_at`, `own_name`).

use std::cell::{OnceCell, RefCell};
use crate::hash::HashMap;
use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};

use crate::ast::{self, arg_value, CallExpr, Expr, FuncDecl, MemberAccess, Module, NodeId, Offset, Span, Str, Type, TypeFuncDecl, P};
use crate::ast_any::AnyNode;
use crate::checker::{declared_name, instance_nodes, is_generic_decl, type_key, Application, ComptimeValue, GenericDecl, Instance, InstanceInfo, LoweredCall, Symbol, TypeCheckResult};
use crate::types::{canonical_key, named, type_to_string, unwrap, ArrayRT, FuncRT, PointerRT, ResolvedField, ResolvedType, SliceRT, TupleRT, Ty};
use crate::utils::utf16_len;

// How many instances (or applications) are listed; past that they are counted
pub const MAX_LISTED: usize = 12;

// One instance of a generic function as the editor reads it
#[derive(Clone)]
pub struct InstanceView {
    pub info: InstanceInfo,
    // How far the copy's offsets lie from the generic's
    pub shift: Offset,
    // Each comptime parameter, by name, with what this instance was given
    pub bound: IndexMap<Str, ComptimeValue>,
}

// What a name is in some instances: those named in `in_` (as messages name
// them, index_of(T = u32)), in which it is `ty`. Instances in which it is
// the same are listed together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerInstance {
    /// TypeScript `in`
    pub in_: Vec<String>,
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub instances: Vec<PerInstance>,
    // How many instances there are past the ones listed
    pub more: Option<usize>,
}

// What hover shows of a name for which a generic's instances matter. `ty`
// and `kind` replace what the name would be shown as by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenericInfo {
    pub kind: Option<String>,
    pub ty: Option<String>,
    // The function a call at this name calls, where the name alone does not
    // say it: an instance of a generic (index_of(T = u32)), the function a
    // comptime function parameter stands for
    pub calls: Option<String>,
    // For x.f(a), the call it is: f(x, a)
    /// TypeScript `as`
    pub as_: Option<String>,
    pub instances: Option<Vec<PerInstance>>,
    pub more: Option<usize>,
    /// Whether `as` was set before `calls` (a call in a generic's body): the
    /// order JavaScript lists the two in, which `JSON.stringify` writes
    pub as_first: bool,
}

// What a type looks like in a listing: queries.rs adds what it costs
pub type Show<'a> = &'a dyn Fn(&Ty) -> String;

/// `(type) => typeToString(type)`: how `own_name` and `member_in` write a
/// type where TypeScript leaves `write` out
pub fn write_plain(ty: &Ty) -> String {
    type_to_string(ty)
}

// === The source as JavaScript holds it ===

/// A source as JavaScript indexes it, by UTF-16 code unit: the bytes
/// themselves where they are all ASCII.
pub(crate) enum Src<'a> {
    Ascii(&'a [u8]),
    Wide(Vec<u16>),
}

impl<'a> Src<'a> {
    pub(crate) fn new(source: &'a str) -> Src<'a> {
        if source.is_ascii() {
            Src::Ascii(source.as_bytes())
        } else {
            Src::Wide(source.encode_utf16().collect())
        }
    }
    /// The code units themselves
    pub(crate) fn units(&self) -> std::borrow::Cow<'_, [u16]> {
        match self {
            Src::Ascii(bytes) => std::borrow::Cow::Owned(bytes.iter().map(|b| *b as u16).collect()),
            Src::Wide(units) => std::borrow::Cow::Borrowed(units),
        }
    }
    /// `source.length`
    pub(crate) fn len(&self) -> i64 {
        match self {
            Src::Ascii(bytes) => bytes.len() as i64,
            Src::Wide(units) => units.len() as i64,
        }
    }
    /// `source[i]`: None (undefined) outside the source
    pub(crate) fn at(&self, i: i64) -> Option<u16> {
        if i < 0 {
            return None;
        }
        match self {
            Src::Ascii(bytes) => bytes.get(i as usize).map(|b| *b as u16),
            Src::Wide(units) => units.get(i as usize).copied(),
        }
    }
    /// `source[i] === c`
    pub(crate) fn is(&self, i: i64, c: char) -> bool {
        self.at(i) == Some(c as u16)
    }
    /// `source.slice(start, end)`: a negative offset counts from the end,
    /// and one past the end is the end.
    pub(crate) fn slice(&self, start: i64, end: i64) -> String {
        let len = self.len();
        let place = |at: i64| if at < 0 { (len + at).max(0) } else { at.min(len) };
        let (start, end) = (place(start) as usize, place(end) as usize);
        if start >= end {
            return String::new();
        }
        match self {
            Src::Ascii(bytes) => String::from_utf8_lossy(&bytes[start..end]).into_owned(),
            Src::Wide(units) => String::from_utf16_lossy(&units[start..end]),
        }
    }
    /// `source.indexOf(c, from)`
    pub(crate) fn index_of(&self, c: char, from: i64) -> Option<i64> {
        (from.max(0)..self.len()).find(|i| self.is(*i, c))
    }
    /// `source.indexOf(needle, from)`
    pub(crate) fn find(&self, needle: &str, from: i64) -> Option<i64> {
        let needle: Vec<u16> = needle.encode_utf16().collect();
        let from = from.clamp(0, self.len());
        (from..=self.len() - needle.len() as i64).find(|i| needle.iter().enumerate().all(|(k, u)| self.at(i + k as i64) == Some(*u)))
    }
}

/// `source.slice(start, end)`, where the offsets count UTF-16 code units
pub(crate) fn js_slice(source: &str, start: i64, end: i64) -> String {
    Src::new(source).slice(start, end)
}

/// `source.slice(span.start, span.end)`
pub(crate) fn span_text(source: &str, span: Span) -> String {
    js_slice(source, span.start as i64, span.end as i64)
}

/// `path.replace(/^.*[\\/]/, '')`: a path's file name
pub(crate) fn file_name(path: &str) -> &str {
    match path.rfind(['\\', '/']) {
        Some(cut) => &path[cut + 1..],
        None => path,
    }
}

// === The tables ===

// The tables the editor asks of one check, made once: the checker records the
// type of an expression by node, and the editor asks by offset.
struct Tables {
    idents: HashMap<Offset, Ty>,
    members: HashMap<Offset, Ty>,
    calls: HashMap<Offset, P<CallExpr>>,
}

/// What is made once for a module and its check (see the module docs)
#[derive(Default)]
pub struct Cache {
    tables: OnceCell<Tables>,
    views: RefCell<HashMap<NodeId, Rc<Vec<InstanceView>>>>,
    nodes: RefCell<HashMap<*const Instance, Rc<IndexMap<NodeId, AnyNode>>>>,
    // TypeScript `writtenTypes`
    written_types: RefCell<HashMap<NodeId, Rc<HashMap<Offset, Type>>>>,
    // TypeScript `genericsOf`
    generics_of: OnceCell<Rc<Vec<GenericDecl>>>,
}

thread_local! {
    // The scopes that are open, by the addresses of the module and the check
    // each is for: both are borrowed while their scope is open.
    static CACHES: RefCell<Vec<(usize, usize, Rc<Cache>)>> = const { RefCell::new(Vec::new()) };
}

fn open_cache(module: &Module, check: &TypeCheckResult) -> Option<Rc<Cache>> {
    let key = (module as *const Module as usize, check as *const TypeCheckResult as usize);
    CACHES.with(|c| c.borrow().iter().rev().find(|(m, k, _)| (*m, *k) == key).map(|(_, _, cache)| cache.clone()))
}

/// Runs `run` with the tables of `module` and its `check` kept: whatever it
/// asks of the editor's functions for them makes each table once. Scopes
/// nest, and one inside another for the same module and check is that one.
pub fn cached<R>(module: &Module, check: &TypeCheckResult, run: impl FnOnce() -> R) -> R {
    if open_cache(module, check).is_some() {
        return run();
    }
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            CACHES.with(|c| {
                c.borrow_mut().pop();
            });
        }
    }
    CACHES.with(|c| c.borrow_mut().push((module as *const Module as usize, check as *const TypeCheckResult as usize, Rc::new(Cache::default()))));
    let _open = Open;
    run()
}

/// As `cached`, with tables that outlive the scope: `cache` is one the caller
/// keeps beside the module and the check it is for, neither of which moves or
/// changes while it does (the language server's analysis of a document), so
/// that questions asked one at a time, each in a scope of its own, make each
/// table once between them.
pub fn cached_with<R>(cache: &Rc<Cache>, module: &Module, check: &TypeCheckResult, run: impl FnOnce() -> R) -> R {
    if open_cache(module, check).is_some() {
        return run();
    }
    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            CACHES.with(|c| {
                c.borrow_mut().pop();
            });
        }
    }
    CACHES.with(|c| c.borrow_mut().push((module as *const Module as usize, check as *const TypeCheckResult as usize, cache.clone())));
    let _open = Open;
    run()
}

// The cache of the scope that is open for the module and the check, or one
// that lasts for this question only
fn cache(module: &Module, check: &TypeCheckResult) -> Rc<Cache> {
    open_cache(module, check).unwrap_or_default()
}

// Every node the checker may have recorded something for, by its id: the
// module's own, the copies its instances are, and the calls the checker built
fn nodes_by_id(module: &Module, check: &TypeCheckResult) -> HashMap<NodeId, AnyNode> {
    fn visit(node: &AnyNode, found: &mut HashMap<NodeId, AnyNode>) {
        if let Some(id) = node.id() {
            if found.insert(id, node.clone()).is_some() {
                return;
            }
        }
        // A shorthand `x:` stands for the variable x, which the checker typed
        if let AnyNode::Arg(arg) = node {
            if arg.value.is_none() {
                if let Some(value) = arg_value(arg) {
                    visit(&AnyNode::from(&value), found);
                }
            }
        }
        for child in node.children() {
            visit(&child, found);
        }
    }
    let mut found = HashMap::default();
    for decl in &module.decls {
        visit(&AnyNode::from(decl), &mut found);
    }
    for inst in &check.instances {
        visit(&AnyNode::from(inst.decl()), &mut found);
    }
    for nested in check.nested.values() {
        visit(&AnyNode::from(&nested.decl), &mut found);
    }
    for call in check.calls.values() {
        visit(&AnyNode::from(&call.to_expr()), &mut found);
    }
    for payload in check.payloads.values() {
        visit(&AnyNode::TupleExpr(payload.clone()), &mut found);
    }
    found
}

fn tables<'a>(cache: &'a Cache, module: &Module, check: &TypeCheckResult) -> &'a Tables {
    cache.tables.get_or_init(|| {
        let nodes = nodes_by_id(module, check);
        let mut idents: HashMap<Offset, Ty> = HashMap::default();
        let mut members: HashMap<Offset, Ty> = HashMap::default();
        for (id, ty) in &check.expr_types {
            // The first one recorded at an offset is the one found: a def's value is
            // pasted at each use with its offsets.
            match nodes.get(id) {
                Some(AnyNode::IdentExpr(expr)) => {
                    idents.entry(expr.span.start).or_insert_with(|| ty.clone());
                }
                Some(AnyNode::MemberExpr(expr)) => {
                    if let MemberAccess::Field { name } = &expr.member {
                        let at = expr.span.end.wrapping_sub(utf16_len(name));
                        members.entry(at).or_insert_with(|| ty.clone());
                    }
                }
                _ => {}
            }
        }
        // A call recorded as another, by where the name it calls is written: f in
        // f(a), and f in x.f(a), where the call written is kept before the call
        // f(x, a) it stands for, which starts at the same name.
        let mut calls: HashMap<Offset, P<CallExpr>> = HashMap::default();
        let recorded: Vec<&P<CallExpr>> = check
            .calls
            .keys()
            .filter_map(|id| match nodes.get(id) {
                Some(AnyNode::CallExpr(call)) => Some(call),
                _ => None,
            })
            .collect();
        for call in &recorded {
            if let Expr::Member(callee) = &call.callee {
                if let MemberAccess::Field { name } = &callee.member {
                    calls.insert(callee.span.end.wrapping_sub(utf16_len(name)), (*call).clone());
                }
            }
        }
        for call in &recorded {
            if let Expr::Ident(callee) = &call.callee {
                calls.entry(callee.span.start).or_insert_with(|| (*call).clone());
            }
        }
        Tables { idents, members, calls }
    })
}

// The type of the identifier used (not declared) at an offset
pub fn ident_type_at(module: &Module, check: &TypeCheckResult, offset: Offset) -> Option<Ty> {
    let cache = cache(module, check);
    tables(&cache, module, check).idents.get(&offset).cloned()
}

// The type of the field named at an offset after a point (`p.x`)
pub fn member_type_at(module: &Module, check: &TypeCheckResult, offset: Offset) -> Option<Ty> {
    let cache = cache(module, check);
    tables(&cache, module, check).members.get(&offset).cloned()
}

// What a parameter, a local or a use of one at an offset is: by the binding
// declared there (by a let, a for, an if let or a function's signature), or
// by the identifier used there.
pub fn binding_type_at(module: &Module, check: &TypeCheckResult, offset: Offset) -> Option<Ty> {
    check
        .types
        .get(&type_key(offset, "IdentPattern"))
        .or_else(|| check.types.get(&type_key(offset, "Binding")))
        .cloned()
        .or_else(|| ident_type_at(module, check, offset))
        .or_else(|| check.types.get(&type_key(offset, "Field")).cloned())
}

// The instances of a generic function, in the order they were asked for
pub fn instances_of(module: &Module, check: &TypeCheckResult, generic: &P<FuncDecl>) -> Rc<Vec<InstanceView>> {
    let cache = cache(module, check);
    if let Some(known) = cache.views.borrow().get(&generic.id) {
        return known.clone();
    }
    let comptime = comptime_params(generic);
    let made: Vec<InstanceView> = check
        .instances
        .iter()
        .filter(|inst| inst.of().id == generic.id)
        .map(|info| InstanceView {
            info: info.clone(),
            shift: info.decl().span.start.wrapping_sub(generic.span.start),
            bound: comptime
                .iter()
                .enumerate()
                .filter_map(|(i, p)| Some((p.ident.clone().unwrap_or_else(|| Str::from("")), info.args().get(i)?.clone())))
                .collect(),
        })
        .collect();
    let made = Rc::new(made);
    cache.views.borrow_mut().insert(generic.id, made.clone());
    made
}

// The copy of one of a generic's nodes in an instance
pub fn copy_in(module: &Module, check: &TypeCheckResult, view: &InstanceView, node: NodeId) -> Option<AnyNode> {
    let cache = cache(module, check);
    let known = cache.nodes.borrow().get(&view.info.key()).cloned();
    let copies = match known {
        Some(copies) => copies,
        None => {
            let copies = Rc::new(instance_nodes(view.info.of(), view.info.decl()));
            cache.nodes.borrow_mut().insert(view.info.key(), copies.clone());
            copies
        }
    };
    copies.get(&node).cloned()
}

fn comptime_params(generic: &P<FuncDecl>) -> Vec<P<ast::Field>> {
    match &generic.signature.input {
        Type::Composite(input) => input.fields.iter().filter(|f| f.comptime).cloned().collect(),
        _ => Vec::new(),
    }
}

// What a name is in each of the first instances, those that agree together
pub fn listing<T>(items: &[T], label: impl Fn(&T) -> String, what: impl Fn(&T) -> Option<String>) -> Option<Listing> {
    let mut groups: Vec<PerInstance> = Vec::new();
    for item in items.iter().take(MAX_LISTED) {
        let Some(ty) = what(item) else { continue };
        match groups.iter_mut().find(|g| g.ty == ty) {
            Some(group) => group.in_.push(label(item)),
            None => groups.push(PerInstance { in_: vec![label(item)], ty }),
        }
    }
    if groups.is_empty() {
        return None;
    }
    Some(if items.len() > MAX_LISTED { Listing { instances: groups, more: Some(items.len() - MAX_LISTED) } } else { Listing { instances: groups, more: None } })
}

// `{ ...info, ...listed(list) }`
fn listed(info: GenericInfo, list: Option<Listing>) -> GenericInfo {
    match list {
        None => info,
        Some(list) => GenericInfo { instances: Some(list.instances), more: list.more, ..info },
    }
}

// The type that is each of these in its own instance, written with the type
// parameters where the instances differ as their type arguments do: a local
// that is a u32 in index_of(T = u32) and an f64 in index_of(T = f64) is a T.
// Where all of them are one type, that is the type, also when it is what a
// type parameter is bound to (with one instance, n: u32 and x: T would read
// alike). None where they differ in some other way, or as two type parameters
// do that every instance binds alike.
pub fn generalize(types: &[Ty], views: &[InstanceView]) -> Option<Ty> {
    let bound = |v: &InstanceView, name: &str| match v.bound.get(name) {
        Some(ComptimeValue::Type { ty }) => Some(ty.clone()),
        _ => None,
    };
    let params: Vec<Str> = match views.first() {
        Some(first) => first.bound.keys().filter(|name| views.iter().all(|v| bound(v, name).is_some())).cloned().collect(),
        None => Vec::new(),
    };
    // Types compare as instances do, structurally: an instance holds the
    // struct Pt by its name, and a local of it may have the struct itself.
    fn key(ty: &Ty) -> String {
        canonical_key(ty).unwrap_or_else(|_| type_to_string(ty))
    }
    struct Go<'a> {
        params: &'a [Str],
        views: &'a [InstanceView],
        bound: &'a dyn Fn(&InstanceView, &str) -> Option<Ty>,
    }
    impl Go<'_> {
        fn fields(&self, lists: &[&[ResolvedField]]) -> Option<Vec<ResolvedField>> {
            let model = lists[0];
            if lists.iter().any(|l| l.len() != model.len() || l.iter().enumerate().any(|(i, f)| f.name != model[i].name)) {
                return None;
            }
            let mut out: Vec<ResolvedField> = Vec::new();
            for (i, field) in model.iter().enumerate() {
                let ty = self.go(&lists.iter().map(|l| l[i].ty.clone()).collect::<Vec<_>>())?;
                out.push(field.with_type(ty));
            }
            Some(out)
        }
        fn go(&self, here: &[Ty]) -> Option<Ty> {
            let texts: Vec<String> = here.iter().map(key).collect();
            if texts.iter().all(|t| *t == texts[0]) {
                return Some(here[0].clone());
            }
            // The type parameter whose arguments these follow; where two of them are
            // bound alike in every instance, which one it is cannot be told.
            let following: Vec<&Str> = self
                .params
                .iter()
                .filter(|name| self.views.iter().enumerate().all(|(i, v)| (self.bound)(v, name).map(|t| key(&t)) == texts.get(i).cloned()))
                .collect();
            if following.len() > 1 {
                return None;
            }
            if following.len() == 1 {
                return Some(named(following[0], here[0].clone()));
            }
            let first = &here[0];
            if here.iter().any(|t| t.kind() != first.kind()) {
                // An alias in some instances and not in others is what it names.
                return if here.iter().any(|t| matches!(&**t, ResolvedType::Named(_))) { self.go(&here.iter().map(unwrap).collect::<Vec<_>>()) } else { None };
            }
            match &**first {
                ResolvedType::Named(_) => self.go(&here.iter().map(unwrap).collect::<Vec<_>>()),
                ResolvedType::Pointer(first) => {
                    let all: Vec<&PointerRT> = here.iter().filter_map(|t| t.as_pointer()).collect();
                    if all.iter().any(|t| t.mutable != first.mutable || t.optional != first.optional || t.boundary != first.boundary) {
                        return None;
                    }
                    let pointee = self.go(&all.iter().map(|t| t.pointee.clone()).collect::<Vec<_>>())?;
                    Some(Rc::new(ResolvedType::Pointer(PointerRT { pointee, ..first.clone() })))
                }
                ResolvedType::Slice(first) => {
                    let all: Vec<&SliceRT> = here.iter().filter_map(|t| t.as_slice()).collect();
                    if all.iter().any(|t| t.mutable != first.mutable || t.optional != first.optional) {
                        return None;
                    }
                    let element = self.go(&all.iter().map(|t| t.element.clone()).collect::<Vec<_>>())?;
                    Some(Rc::new(ResolvedType::Slice(SliceRT { element, ..first.clone() })))
                }
                ResolvedType::Array(first) => {
                    let all: Vec<&ArrayRT> = here.iter().filter_map(|t| t.as_array()).collect();
                    if all.iter().any(|t| t.sizes != first.sizes) {
                        return None;
                    }
                    let element = self.go(&all.iter().map(|t| t.element.clone()).collect::<Vec<_>>())?;
                    Some(Rc::new(ResolvedType::Array(ArrayRT { element, sizes: first.sizes.clone() })))
                }
                ResolvedType::Tuple(_) => {
                    let all: Vec<&TupleRT> = here.iter().filter_map(|t| t.as_tuple()).collect();
                    let out = self.fields(&all.iter().map(|t| &t.fields[..]).collect::<Vec<_>>())?;
                    Some(Rc::new(ResolvedType::Tuple(TupleRT { fields: out })))
                }
                ResolvedType::Func(_) => {
                    let all: Vec<&FuncRT> = here.iter().filter_map(|t| t.as_func()).collect();
                    let params = self.fields(&all.iter().map(|t| &t.params[..]).collect::<Vec<_>>())?;
                    let returns = self.fields(&all.iter().map(|t| &t.returns[..]).collect::<Vec<_>>())?;
                    Some(Rc::new(ResolvedType::Func(FuncRT { params, returns })))
                }
                _ => None,
            }
        }
    }
    if types.is_empty() {
        return None;
    }
    Go { params: &params, views, bound: &bound }.go(types)
}

// What a name whose type is not written is declared as, from what it is in
// each instance: in terms of the type parameters where that says it, or else
// each type it is ("f32 or i64"). None where no instance has it.
fn declared(types: &[Option<Ty>], views: &[InstanceView], write: Show) -> Option<String> {
    let known: Vec<Ty> = types.iter().flatten().cloned().collect();
    if known.is_empty() {
        return None;
    }
    let general = if known.len() == types.len() { generalize(&known, views) } else { None };
    Some(match general {
        Some(general) => write(&general),
        None => known.iter().map(write).collect::<IndexSet<String>>().into_iter().collect::<Vec<_>>().join(" or "),
    })
}

// A function by its name, with its signature: eq(a: u32, b: u32) -> bool
fn signed(name: &str, ty: &Ty) -> String {
    let text = type_to_string(ty);
    match text.strip_prefix("func") {
        Some(rest) if ty.as_func().is_some() => format!("{name}{rest}"),
        _ => format!("{name}: {text}"),
    }
}

// How a function the module knows by `known` is named for the editor: an
// instance as messages name it, a function that shares its name by that name.
fn shown_name(check: &TypeCheckResult, known: &str) -> String {
    if let Some(inst) = check.instances.iter().find(|inst| &**inst.name() == known) {
        return inst.label().to_string();
    }
    if let Some(label) = check.externs.get(known).and_then(|e| e.label.as_ref()) {
        return label.to_string();
    }
    declared_name(known)
}

// `for (let next = check.calls.get(last); next?.kind === 'CallExpr'; ...) last = next`
pub(crate) fn last_call(check: &TypeCheckResult, first: &P<CallExpr>) -> P<CallExpr> {
    let mut last = first.clone();
    while let Some(LoweredCall::Call(next)) = check.calls.get(&last.id) {
        last = next.clone();
    }
    last
}

struct CallAt {
    built: Option<P<CallExpr>>,
    last: P<CallExpr>,
}

// The call written at an offset, and what it is in the end: f(x, a) for
// x.f(a), and then the instance or the function of a shared name that one
// means. None where the call at the offset is only what it says, or
// there is none.
fn call_at(module: &Module, check: &TypeCheckResult, offset: Offset) -> Option<CallAt> {
    let cache = cache(module, check);
    let written = tables(&cache, module, check).calls.get(&offset)?.clone();
    let built = match (&written.callee, check.calls.get(&written.id)) {
        (Expr::Member(_), Some(LoweredCall::Call(first))) => Some(first.clone()),
        _ => None,
    };
    let last = last_call(check, &written);
    Some(CallAt { built, last })
}

#[derive(Default)]
struct CallInfo {
    calls: Option<String>,
    as_: Option<String>,
    known: Option<Str>,
}

// What a call at the name at `offset` is: the function it calls (where its
// name does not say it) and, for x.f(a), the call f(x, a). `shift` takes the
// offsets of a generic's body to those of one of its instances.
fn call_info(module: &Module, check: &TypeCheckResult, source: &str, offset: Offset, name: &str, shift: Offset) -> CallInfo {
    let Some(CallAt { built, last }) = call_at(module, check, offset.wrapping_add(shift)) else { return CallInfo::default() };
    let mut out = CallInfo::default();
    if let Expr::Ident(callee) = &last.callee {
        out.known = Some(callee.name.clone());
        let shown = shown_name(check, &callee.name);
        if shown != name {
            out.calls = Some(shown);
        }
    }
    if let Some(built) = &built {
        if let Expr::Ident(callee) = &built.callee {
            let text = |span: Span| js_slice(source, span.start as i64 - shift as i64, span.end as i64 - shift as i64);
            let args: Vec<String> = built.args.iter().filter_map(|a| a.value.as_ref().map(|v| text(v.span()))).collect();
            out.as_ = Some(format!("{}({})", callee.name, args.join(", ")));
        }
    }
    out
}

fn generic_id(decl: &GenericDecl) -> NodeId {
    match decl {
        GenericDecl::Func(d) => d.id,
        GenericDecl::TypeFunc(d) => d.id,
    }
}

fn generic_span(decl: &GenericDecl) -> Span {
    match decl {
        GenericDecl::Func(d) => d.span,
        GenericDecl::TypeFunc(d) => d.span,
    }
}

// The types a generic writes for what it declares, by where each name
// stands: a parameter or a result (`x: T`), a local whose let says its type
// (`let y: T = x`), a field of a generic type. Read off the declaration once.
fn written_at(module: &Module, check: &TypeCheckResult, decl: &GenericDecl, offset: Offset, source: &str) -> Option<String> {
    let cache = cache(module, check);
    let known = cache.written_types.borrow().get(&generic_id(decl)).cloned();
    let types = match known {
        Some(types) => types,
        None => {
            let mut found: HashMap<Offset, Type> = HashMap::default();
            let root = match decl {
                GenericDecl::Func(d) => AnyNode::List(vec![AnyNode::from(&d.signature), AnyNode::from(&d.body)]),
                GenericDecl::TypeFunc(d) => AnyNode::List(vec![AnyNode::list(&d.params), AnyNode::from(&d.body)]),
            };
            root.walk(&mut |node| {
                match node {
                    AnyNode::Field(n) if n.ident.is_some() => {
                        let at = n.ident_span.unwrap_or(n.span).start;
                        found.entry(at).or_insert_with(|| n.ty.clone());
                    }
                    AnyNode::LetStmt(n) => {
                        if let (ast::Pattern::Ident(pattern), Some(ty)) = (&n.pattern, &n.ty) {
                            found.entry(pattern.span.start).or_insert_with(|| ty.clone());
                        }
                    }
                    _ => {}
                }
                true
            });
            let found = Rc::new(found);
            cache.written_types.borrow_mut().insert(generic_id(decl), found.clone());
            found
        }
    };
    types.get(&offset).map(|ty| span_text(source, ty.span()))
}

fn type_param_of(params: &[P<ast::Field>], name: &str) -> Option<P<ast::Field>> {
    params.iter().find(|p| p.comptime && p.ident.as_deref() == Some(name)).cloned()
}

// A field of a generic type's body at `offset`, by the steps that lead to it
// from the body: the name of each field that holds the next written out, and
// ELEMENT where the next is the element of pointers, slices or arrays written
// around it (`items: [*](k: K, v: V)`)
const ELEMENT: &str = "[]";

fn field_path(body: &Type, offset: Offset) -> Option<Vec<Str>> {
    let inside = match body {
        Type::Pointer(t) => Some(&t.pointee),
        Type::Indexed(t) => Some(&t.element),
        _ => None,
    };
    if let Some(inside) = inside {
        let inner = field_path(inside, offset)?;
        return Some(if &*inner[0] == ELEMENT { inner } else { std::iter::once(Str::from(ELEMENT)).chain(inner).collect() });
    }
    let Type::Composite(body) = body else { return None };
    for field in &body.fields {
        let Some(ident) = &field.ident else { continue };
        if field.span.start == offset {
            return Some(vec![ident.clone()]);
        }
        if let Some(inner) = field_path(&field.ty, offset) {
            return Some(std::iter::once(ident.clone()).chain(inner).collect());
        }
    }
    None
}

fn field_type(ty: &Ty, path: &[Str]) -> Option<Ty> {
    let mut here: Option<Ty> = Some(ty.clone());
    for step in path {
        let mut structure: Option<Ty> = here.as_ref().map(unwrap);
        if &**step == ELEMENT {
            // [*]X is a pointer to an array of X, *[2]X too: every layer down.
            while let Some(s) = &structure {
                let next = match &**s {
                    ResolvedType::Pointer(p) => unwrap(&p.pointee),
                    ResolvedType::Slice(p) => unwrap(&p.element),
                    ResolvedType::Array(p) => unwrap(&p.element),
                    _ => break,
                };
                structure = Some(next);
            }
            here = structure;
            continue;
        }
        here = match structure.as_deref() {
            Some(ResolvedType::Tuple(t)) => t.fields.iter().find(|f| f.name.as_deref() == Some(&**step)).map(|f| f.ty.clone()),
            _ => None,
        };
    }
    here
}

// What a name that a generic declares for itself is, at `offset` (where the
// word starts): a type parameter, a comptime function parameter, a parameter,
// a result or a local of a generic function, or a field of a generic type.
// None where there is nothing to show.
// `write`: how the type declared is written where it is not written in the
// source (TypeScript's default: `write_plain`)
#[allow(clippy::too_many_arguments)]
pub fn own_name(source: &str, module: &Module, check: &TypeCheckResult, generic: &GenericDecl, offset: Offset, name: &str, show: Show, write: Show) -> Option<GenericInfo> {
    cached(module, check, || own_name_in(source, module, check, generic, offset, name, show, write))
}

#[allow(clippy::too_many_arguments)]
fn own_name_in(source: &str, module: &Module, check: &TypeCheckResult, generic: &GenericDecl, offset: Offset, name: &str, show: Show, write: Show) -> Option<GenericInfo> {
    let info = |kind: &str, ty: String| GenericInfo { kind: Some(kind.to_string()), ty: Some(ty), ..GenericInfo::default() };
    let generic = match generic {
        GenericDecl::TypeFunc(generic) => return own_name_of_type(source, module, check, generic, offset, name, show),
        GenericDecl::Func(generic) => generic,
    };

    let views = instances_of(module, check, generic);
    let label = |v: &InstanceView| v.info.label().to_string();
    let param = type_param_of(&comptime_params(generic), name);
    if let Some(param) = &param {
        if matches!(param.ty, Type::TypeType(_)) {
            let list = listing(&views, label, |v| match v.bound.get(name) {
                Some(ComptimeValue::Type { ty }) => Some(show(ty)),
                _ => None,
            });
            return Some(listed(info("type parameter", "type".to_string()), list));
        }
        if views.iter().any(|v| matches!(v.bound.get(name), Some(ComptimeValue::Int { .. }))) {
            // A value parameter: each instance was given a number.
            let list = listing(&views, label, |v| match v.bound.get(name) {
                Some(ComptimeValue::Int { value }) => Some(value.to_string()),
                _ => None,
            });
            return Some(listed(info("value parameter", span_text(source, param.ty.span())), list));
        }
        // A comptime function parameter: each instance was given a function.
        let list = listing(&views, label, |v| {
            // A nested function, or a function of a test, by the name its source
            // gives it (by_low_bits, by_distance.closer), not its WAT name, and a
            // function of another module by its name there and its file, as the
            // instance's label names it: inc (b.ents), not inc@b, and x/b.ents
            // where two files of the program share the name
            let Some(ComptimeValue::Func { name: value_name, ty, shown, .. }) = v.bound.get(name) else { return None };
            let shown = match shown {
                Some(shown) => shown.to_string(),
                None => match check.externs.get(value_name) {
                    Some(external) => {
                        let file = match check.file_names.as_ref().and_then(|names| names.get(&external.module)) {
                            Some(file) => file.to_string(),
                            None => file_name(&external.module).to_string(),
                        };
                        format!("{} ({file})", external.name)
                    }
                    None => declared_name(value_name),
                },
            };
            Some(signed(&shown, ty))
        });
        return Some(listed(info("comptime parameter", span_text(source, param.ty.span())), list));
    }

    // A parameter, a result or a local: where it is defined or used. At a
    // use, it is what the use is in each instance (a loop may know more of a
    // value than its declaration says).
    let definition = check.symbol_refs.get(&offset).copied().unwrap_or(offset);
    let types: Vec<Option<Ty>> = views.iter().map(|v| binding_type_at(module, check, offset.wrapping_add(v.shift))).collect();
    let ty = written_at(module, check, &GenericDecl::Func(generic.clone()), definition, source).or_else(|| declared(&types, &views, write))?;
    let each: Vec<(&InstanceView, &Option<Ty>)> = views.iter().zip(&types).collect();
    let list = listing(&each, |e| e.0.info.label().to_string(), |e| e.1.as_ref().map(show));
    Some(listed(info("local", ty), list))
}

// own_name, for a name of a generic type
fn own_name_of_type(source: &str, module: &Module, check: &TypeCheckResult, generic: &P<TypeFuncDecl>, offset: Offset, name: &str, show: Show) -> Option<GenericInfo> {
    let info = |kind: &str, ty: String| GenericInfo { kind: Some(kind.to_string()), ty: Some(ty), ..GenericInfo::default() };
    let none: Vec<Application> = Vec::new();
    let applied = check.applications.get(generic).unwrap_or(&none);
    let shown_app = |a: &Application| a.shown.to_string();
    let param = generic.params.iter().position(|p| p.ident.as_deref() == Some(name));
    if let Some(param) = param {
        if !matches!(generic.params[param].ty, Type::TypeType(_)) {
            // A value parameter: each application gave it a number.
            let declared = &generic.params[param].ty;
            let number = |a: &Application| match a.args.get(param).map(|arg| &**arg) {
                Some(ResolvedType::ComptimeInt(arg)) => Some(arg.value.to_string()),
                _ => None,
            };
            return Some(listed(info("value parameter", span_text(source, declared.span())), listing(applied, shown_app, number)));
        }
        return Some(listed(info("type parameter", "type".to_string()), listing(applied, shown_app, |a| a.args.get(param).map(show))));
    }
    let written = written_at(module, check, &GenericDecl::TypeFunc(generic.clone()), offset, source);
    let path = field_path(&generic.body, offset);
    let written = written?;
    let list = match &path {
        Some(path) => listing(applied, shown_app, |a| field_type(&a.ty, path).map(|ty| show(&ty))),
        None => None,
    };
    Some(listed(info("field", written), list))
}

// What a call at `offset` (where the name starts) calls: the instance of a
// generic, the function a comptime function parameter stands for, and for
// x.f(a), the call f(x, a). In a generic's body, the function each instance
// calls, listed where they are not all one function. None where the name is
// not what a call is of.
pub fn call_of(source: &str, module: &Module, check: &TypeCheckResult, offset: Offset, name: &str) -> Option<GenericInfo> {
    cached(module, check, || {
        let Some(generic) = generic_at(module, check, offset) else {
            let CallInfo { calls, as_, .. } = call_info(module, check, source, offset, name, 0);
            if calls.is_none() && as_.is_none() {
                return None;
            }
            return Some(GenericInfo { calls, as_, ..GenericInfo::default() });
        };
        let views = instances_of(module, check, &generic);
        let each: Vec<(&InstanceView, CallInfo)> = views.iter().map(|v| (v, call_info(module, check, source, offset, name, v.shift))).collect();
        // With no instance there is no call to go by.
        let first = &each.first()?.1;
        // The function a call recorded as another ends up calling
        let called = |call: &CallInfo| -> Option<String> {
            let known = call.known.as_ref()?;
            match check.symbols.get(known).map(|s| &**s) {
                Some(Symbol::Func(f)) if !known.is_empty() => Some(signed(&shown_name(check, known), &f.ty.get())),
                _ => None,
            }
        };
        // A plain call of the one function of its name records nothing: it is the
        // function its callee was typed as.
        let shown: Vec<Option<String>> = each
            .iter()
            .map(|(view, call)| {
                if call.known.as_ref().is_some_and(|k| !k.is_empty()) {
                    return called(call);
                }
                let ty = ident_type_at(module, check, offset.wrapping_add(view.shift))?;
                if ty.as_func().is_some() {
                    Some(signed(name, &ty))
                } else {
                    None
                }
            })
            .collect();
        let mut result = GenericInfo::default();
        let mut any = false;
        // The call written is the same in every instance.
        if let Some(as_) = &first.as_ {
            result.as_ = Some(as_.clone());
            result.as_first = true;
            any = true;
        }
        if shown.iter().collect::<IndexSet<_>>().len() > 1 {
            let labelled: Vec<(String, Option<String>)> = each.iter().zip(&shown).map(|((view, _), shown)| (view.info.label().to_string(), shown.clone())).collect();
            if let Some(list) = listing(&labelled, |e| e.0.clone(), |e| e.1.clone()) {
                result = listed(result, Some(list));
                any = true;
            }
        } else if let Some(calls) = &first.calls {
            result.calls = Some(calls.clone());
            any = true;
        }
        if any {
            Some(result)
        } else {
            None
        }
    })
}

// What a field named after a point (`p.x`) in a generic's body is in each
// instance: the generic's body has no types of its own. None where no
// instance has a member there.
// `write`: TypeScript's default is `write_plain`
pub fn member_in(module: &Module, check: &TypeCheckResult, offset: Offset, show: Show, write: Show) -> Option<GenericInfo> {
    cached(module, check, || {
        let generic = generic_at(module, check, offset)?;
        let views = instances_of(module, check, &generic);
        let types: Vec<Option<Ty>> = views.iter().map(|v| member_type_at(module, check, offset.wrapping_add(v.shift))).collect();
        let ty = declared(&types, &views, write)?;
        let list = listing(&views, |v| v.info.label().to_string(), |v| member_type_at(module, check, offset.wrapping_add(v.shift)).map(|ty| show(&ty)));
        Some(listed(GenericInfo { kind: Some("field".to_string()), ty: Some(ty), ..GenericInfo::default() }, list))
    })
}

// The instances of a generic function, each with its signature: what hover
// shows at its declaration
pub fn instances_listed(module: &Module, check: &TypeCheckResult, generic: &P<FuncDecl>) -> GenericInfo {
    let views = instances_of(module, check, generic);
    let list = listing(&views, |v| v.info.label().to_string(), |v| match check.symbols.get(v.info.name()).map(|s| &**s) {
        Some(Symbol::Func(f)) => Some(type_to_string(&f.ty.get())),
        _ => None,
    });
    listed(GenericInfo::default(), list)
}

// The applications of a generic type, each with the type it is
pub fn applications_listed(check: &TypeCheckResult, decl: &P<TypeFuncDecl>, show: Show) -> GenericInfo {
    let none: Vec<Application> = Vec::new();
    let applied = check.applications.get(decl).unwrap_or(&none);
    listed(GenericInfo::default(), listing(applied, |a| a.shown.to_string(), |a| Some(show(&unwrap(&a.ty)))))
}

// The module's generic functions and generic types, found once: the editor
// asks for every name it shows whether one of them is around it.
fn generics(module: &Module, check: &TypeCheckResult) -> Rc<Vec<GenericDecl>> {
    let cache = cache(module, check);
    cache
        .generics_of
        .get_or_init(|| {
            Rc::new(
                module
                    .decls
                    .iter()
                    .filter_map(|decl| match decl {
                        ast::Declaration::Export(e) => match &e.item {
                            ast::ExportItem::TypeFunc(item) => Some(GenericDecl::TypeFunc(item.clone())),
                            ast::ExportItem::Func(item) if is_generic_decl(item) => Some(GenericDecl::Func(item.clone())),
                            _ => None,
                        },
                        ast::Declaration::TypeFunc(item) => Some(GenericDecl::TypeFunc(item.clone())),
                        ast::Declaration::Func(item) if is_generic_decl(item) => Some(GenericDecl::Func(item.clone())),
                        _ => None,
                    })
                    .collect(),
            )
        })
        .clone()
}

// The generic function or type whose declaration `offset` lies in
// (`check`: whose scope the module's generics are kept in, see `cached`)
pub fn generic_around(module: &Module, check: &TypeCheckResult, offset: Offset) -> Option<GenericDecl> {
    generics(module, check).iter().find(|g| offset >= generic_span(g).start && offset < generic_span(g).end).cloned()
}

// The generic function whose body (or signature) `offset` lies in
fn generic_at(module: &Module, check: &TypeCheckResult, offset: Offset) -> Option<P<FuncDecl>> {
    match generic_around(module, check, offset) {
        Some(GenericDecl::Func(around)) => Some(around),
        _ => None,
    }
}
