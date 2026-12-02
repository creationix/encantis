//! Type checker for Encantis: the port of `packages/compiler/checker.ts`.
//! Produces a `TypeCheckResult` with concrete types attached to all AST nodes.
//!
//! # Layout
//!
//! | file      | checker.ts lines | what                                              |
//! |-----------|------------------|---------------------------------------------------|
//! | `mod.rs`  | 1–1260           | the types, `typecheck`, `finalize`, `typecheck_program`, concretization, and the `CheckContext` struct with every field of the TS class |
//! | `c1.rs`   | 1260–3478        | `settle_unseen` … `require_mut_literal`           |
//! | `c2.rs`   | 3479–5675        | `validate_data_literal_range` … `collect_defs_in` |
//! | `c3.rs`   | 5676–7989        | `unknown_identifier` … `infer_builtin`            |
//! | `c4.rs`   | 7990–10389       | `builtin_operand_type` … `in_arm`                 |
//! | `c5.rs`   | 10390–12703      | `infer_match` … `record_reference`                |
//! | `free.rs` | 12704–15510      | the free functions and constants after the class  |
//!
//! `cloneAst`, `Subst`, `negatedNumber`, `isTypeNode` and the reflection the
//! TS does over `node: unknown` are in `crate::ast_any`.
//!
//! The fields the class declares between its methods are all in the struct
//! here, and so is its one getter (`frame()`).
//!
//! Every stub is `todo!("checker.ts:<line> <name>")` under a comment
//! `// checker.ts:<line>`. Port the body; do not change a signature or a field
//! (if one is really wrong, say so in your report instead of working around).
//!
//! # Contexts: how a module's checker reaches another module's
//!
//! One `CheckContext` checks one module. TypeScript's contexts point at each
//! other freely (`sym.owner`, `inst.owner`, `inst.site`, `inst.requestedIn`,
//! `this.program`), and a method of one calls methods of another, which may
//! call back. Here a context is named by a `CtxId` and the contexts of a
//! program live in a `ContextTable` they all share (`self.table`):
//!
//! - **Exactly one context runs at a time, and it is `self`.** Methods take
//!   `&mut self`. Every other context of the program rests in the table.
//! - **To call into another context**, `self.with_ctx(id, |ctx| ctx.method(..))`.
//!   Where `id == self.id` (by far the usual case: `sym.owner === this`) the
//!   closure simply gets `self`. Otherwise `self` is put to rest in its slot,
//!   the other context is taken out and run, and then they are swapped back.
//!   So a call from A into B and back into A works: A is in the table while B
//!   runs, and what the inner call did to A is there when the outer one goes
//!   on. Rust already forbids holding a borrow of a field of `self` across
//!   `with_ctx`, which is all the care it needs.
//! - TS `owner.x(..)` where owner is a context is always
//!   `self.with_ctx(owner, |o| o.x(..))`, never a direct call, also for
//!   reading a field (`self.with_ctx(id, |c| c.file_path.clone())`).
//!   `owner === this` is `owner == self.id`.
//! - Inside the closure the outer context is not reachable (it is at rest):
//!   work out what the closure needs from `self` before, pass it in by value,
//!   and take results out by value. A closure given to a free function
//!   (`match_type`'s `expand`) may capture `self` and call `with_ctx` itself.
//! - At program level (`typecheck_program`) no context runs:
//!   `table.run(id, |ctx| ..)`.
//!
//! # Shared objects
//!
//! What TypeScript shares and mutates is an `Rc` whose few mutable parts are
//! cells; nothing is an `Rc<RefCell<Whole>>`, so matching on one borrows
//! nothing:
//!
//! - `Sym = Rc<Symbol>`. `sym.ty()` / `sym.set_ty(..)` (TS `sym.type`), the
//!   `Cell`s of the generic kinds. Identity is `Rc::ptr_eq`; a table keyed by
//!   a symbol is a `SymMap<V>` / `SymSet` (`RcMap`). `{ ...sym, type }` is
//!   `sym.with_ty(..)`, a new symbol.
//! - `Scope = Rc<ScopeData>`: `scope.get(name)`, `scope.set(name, sym)`, ...
//!   Never keep `scope.symbols.borrow()` across a call.
//! - `Inst = Rc<Instance>`, `Rc<NestedFunc>`, `Var = Rc<CapturedVar>`,
//!   `Rc<FuncFrame>`: the fields TS assigns after making them are cells.
//! - Rule for every `RefCell` here: borrow, copy out what is needed (types,
//!   symbols and nodes are cheap to clone), drop the borrow, then call on.
//!
//! # Tables
//!
//! - Keyed by AST node: by `NodeId` (`IndexMap<NodeId, V>`, `IndexSet<NodeId>`).
//!   Where the node itself is wanted back when the table is walked, a
//!   `NodeMap<N, V>`, which keeps it.
//! - Keyed by a type's identity: `types::TyMap` / `TySet`.
//! - Offsets are `ast::Offset`; counts and indices `usize`; sizes read from
//!   source `f64`.
//! - A `TypeError` has a `uid`: TS keys `errorsIn` by the error object, and
//!   `errors` is cut back after a look, so its index is no identity.
//!
//! # Module-level state of checker.ts
//!
//! - `nextVarId`: `next_var_id()`, a thread-local counter.
//! - `RECOVERY`: `recovery()` / `is_recovery(&ty)`, one type per thread,
//!   compared by identity.
//! - `concretized` (WeakSet): `ContextTable::concretized`, per program.
//! - `instanceInfos` (WeakMap): gone; an `InstanceInfo` wraps its `Inst`.
//! - `expandedIn` (WeakMap): `ContextTable::expanded_in`, by `NodeId`.
//! - `VALUE_PARAMS`, `impliedMut`, `declaredNames`: thread-locals in
//!   `free.rs`, by `NodeId`.
//!
//! # Signatures
//!
//! - Methods are `pub(crate) fn name(&mut self, ..)`, parameters in TS order.
//!   Only `lookup`, `module_tag` and `frame` take `&self`.
//! - A TS default parameter is a plain parameter: pass the TS default
//!   (`in_test = false` → `false`). An optional one (`x?: T`) is `Option`.
//!   An accumulator with a default (`found = []`, `seen = new Set()`) is a
//!   `&mut` the first caller makes.
//! - Nodes: `&P<FuncDecl>` for a struct node, `&Expr` / `&Type` / `&Pattern` /
//!   `&Statement` / `&FuncBody` / `&LValue` / `&MatchPattern` for the enums;
//!   clone to keep. `AST.FuncBody | AST.Expr` is `&ast::ArmBody`;
//!   `AST.LValue | AST.Expr` is `&LValue`; `AST.Type | AST.ValueArg` is
//!   `&ast::TypeArg`; `AST.Expr | AST.Type` is `&ExprOrType`;
//!   `AST.FuncDecl | AST.ImportFunc` is `&FuncLike`; the checker's
//!   `Declaration` union and `bindName`'s node are a `NodeId`.
//! - Types: `&Ty` in, `Ty` out, also where TS narrows (`FuncRT`, `ArrayRT`,
//!   `ResolvedType & { kind: 'func' }`): the body takes it apart again.
//!   `Symbol & { kind: .. }` is `&Sym` likewise.
//! - Text: `&str` in, `String` out; in collections `Str`.
//! - `number`: an offset is `Offset`, a count or index `usize`, a size `f64`.
//! - A callback of a method gets the context back as its first argument
//!   (`check: impl FnOnce(&mut Self) -> T`), since `self` is borrowed while
//!   the method runs: TS `this.inBlock(stmts, () => this.checkStmts(stmts))`
//!   is `self.in_block(stmts, |c| c.check_stmts(stmts, false))`.
//!   A callback of a free function is `&mut dyn FnMut(..)`.
//! - `node: unknown` is `&AnyNode` (`AnyNode::List` for an array).

#![allow(dead_code, unused_variables, clippy::too_many_arguments)]

mod c1;
mod c2;
mod c3;
mod c4;
mod c5;
pub mod free;

use std::cell::{Cell, RefCell};
use crate::hash::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;

use crate::ast::{self, Expr, FuncBody, NodeId, Offset, Span, Str, P};
use crate::types::{
    array, func, named, pointer, primitive, slice, tuple, unwrap, unwrap_to_cut, ArraySize, EnumVariantRT, FieldPlace,
    PrimitiveName, ResolvedType, Ty, TyMap, TySet, MAX_MODULE_EXPORTS, MAX_MODULE_GLOBALS, MAX_MODULE_IMPORTS, MAX_SAFE_INTEGER,
};
use crate::utils::js_number;

pub use free::{
    addressed_literal, block_terminates, callable_name, declared_name, field_named_at, for_names, generic_around, generic_declaring,
    instance_nodes, is_callable_name, is_generic_decl, local_names, named_part_at, read_as_module_name, shown_type_text, spell_string, test_ids,
    tests_to_run, type_text, BUILTIN_NAMES, TEST_EXPORT_PREFIX,
};

// === Identity tables ===

/// A table keyed by the identity of an `Rc` (TypeScript `Map<Symbol, V>`,
/// `WeakMap<Symbol, V>`, `WeakSet<Scope>`), in insertion order. It holds what
/// it is keyed by, so an address is never met again for another object.
pub struct RcMap<T, V> {
    map: IndexMap<*const T, (Rc<T>, V)>,
}

impl<T, V> RcMap<T, V> {
    pub fn new() -> RcMap<T, V> {
        RcMap { map: IndexMap::default() }
    }
    pub fn get(&self, key: &Rc<T>) -> Option<&V> {
        self.map.get(&Rc::as_ptr(key)).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, key: &Rc<T>) -> Option<&mut V> {
        self.map.get_mut(&Rc::as_ptr(key)).map(|(_, v)| v)
    }
    pub fn contains_key(&self, key: &Rc<T>) -> bool {
        self.map.contains_key(&Rc::as_ptr(key))
    }
    /// JavaScript's `set`: a key already there keeps its place.
    pub fn insert(&mut self, key: &Rc<T>, value: V) -> Option<V> {
        self.map.insert(Rc::as_ptr(key), (key.clone(), value)).map(|(_, v)| v)
    }
    /// JavaScript's `delete`: the entries after it keep their order.
    pub fn remove(&mut self, key: &Rc<T>) -> Option<V> {
        self.map.shift_remove(&Rc::as_ptr(key)).map(|(_, v)| v)
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn clear(&mut self) {
        self.map.clear()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&Rc<T>, &V)> {
        self.map.values().map(|(k, v)| (k, v))
    }
    pub fn keys(&self) -> impl Iterator<Item = &Rc<T>> {
        self.map.values().map(|(k, _)| k)
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.map.values().map(|(_, v)| v)
    }
}

impl<T, V> Default for RcMap<T, V> {
    fn default() -> Self {
        RcMap::new()
    }
}

impl<T, V: Clone> Clone for RcMap<T, V> {
    fn clone(&self) -> Self {
        RcMap { map: self.map.clone() }
    }
}

/// A set of `Rc`s by identity.
pub struct RcSet<T> {
    map: RcMap<T, ()>,
}

impl<T> RcSet<T> {
    pub fn new() -> RcSet<T> {
        RcSet { map: RcMap::new() }
    }
    pub fn contains(&self, key: &Rc<T>) -> bool {
        self.map.contains_key(key)
    }
    /// Whether it was not there yet.
    pub fn insert(&mut self, key: &Rc<T>) -> bool {
        self.map.insert(key, ()).is_none()
    }
    pub fn remove(&mut self, key: &Rc<T>) -> bool {
        self.map.remove(key).is_some()
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn clear(&mut self) {
        self.map.clear()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Rc<T>> {
        self.map.keys()
    }
}

impl<T> Default for RcSet<T> {
    fn default() -> Self {
        RcSet::new()
    }
}

impl<T> Clone for RcSet<T> {
    fn clone(&self) -> Self {
        RcSet { map: self.map.clone() }
    }
}

pub type SymMap<V> = RcMap<Symbol, V>;
pub type SymSet = RcSet<Symbol>;
pub type InstMap<V> = RcMap<Instance, V>;
pub type ScopeSet = RcSet<ScopeData>;

/// What a table keyed by a node can be keyed by.
pub trait Node {
    fn node_id(&self) -> NodeId;
}

macro_rules! node_impl {
    ($($t:ty),* $(,)?) => { $(impl Node for P<$t> { fn node_id(&self) -> NodeId { self.id } })* };
}
node_impl!(ast::FuncDecl, ast::TypeFuncDecl, ast::TestDecl, ast::ImportFunc, ast::CallExpr, ast::MatchExpr, ast::EnumDecl, ast::Field);

impl Node for Expr {
    fn node_id(&self) -> NodeId {
        self.id()
    }
}
impl Node for ast::MatchPattern {
    fn node_id(&self) -> NodeId {
        self.id()
    }
}

/// A table keyed by a node (TypeScript `Map<AST.X, V>`) that keeps the node,
/// for the tables whose keys are read back when they are walked. In insertion
/// order.
#[derive(Clone)]
pub struct NodeMap<N, V> {
    map: IndexMap<NodeId, (N, V)>,
}

impl<N: Node + Clone, V> NodeMap<N, V> {
    pub fn new() -> NodeMap<N, V> {
        NodeMap { map: IndexMap::default() }
    }
    pub fn get(&self, node: &N) -> Option<&V> {
        self.get_id(node.node_id())
    }
    pub fn get_id(&self, id: NodeId) -> Option<&V> {
        self.map.get(&id).map(|(_, v)| v)
    }
    pub fn get_mut(&mut self, node: &N) -> Option<&mut V> {
        self.map.get_mut(&node.node_id()).map(|(_, v)| v)
    }
    pub fn contains_key(&self, node: &N) -> bool {
        self.map.contains_key(&node.node_id())
    }
    pub fn contains_id(&self, id: NodeId) -> bool {
        self.map.contains_key(&id)
    }
    /// JavaScript's `set`: a key already there keeps its place.
    pub fn insert(&mut self, node: &N, value: V) -> Option<V> {
        self.map.insert(node.node_id(), (node.clone(), value)).map(|(_, v)| v)
    }
    /// JavaScript's `delete`.
    pub fn remove(&mut self, node: &N) -> Option<V> {
        self.map.shift_remove(&node.node_id()).map(|(_, v)| v)
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&N, &V)> {
        self.map.values().map(|(k, v)| (k, v))
    }
    pub fn keys(&self) -> impl Iterator<Item = &N> {
        self.map.values().map(|(k, _)| k)
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.map.values().map(|(_, v)| v)
    }
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.map.values_mut().map(|(_, v)| v)
    }
}

impl<N: Node + Clone, V> Default for NodeMap<N, V> {
    fn default() -> Self {
        NodeMap::new()
    }
}

/// A type that is assigned after its holder is made (TypeScript
/// `sym.type = ...`). Reading clones the `Rc`; no borrow gets out.
pub struct TyCell(RefCell<Ty>);

impl TyCell {
    pub fn new(ty: Ty) -> TyCell {
        TyCell(RefCell::new(ty))
    }
    pub fn get(&self) -> Ty {
        self.0.borrow().clone()
    }
    pub fn set(&self, ty: Ty) {
        *self.0.borrow_mut() = ty;
    }
}

impl Clone for TyCell {
    fn clone(&self) -> Self {
        TyCell::new(self.get())
    }
}

// === Node unions of the checker ===

/// TypeScript `AST.FuncDecl | AST.ImportFunc`: what `funcNames`, `funcSyms`
/// and `refusedOwn` are keyed by.
#[derive(Clone)]
pub enum FuncLike {
    Func(P<ast::FuncDecl>),
    Import(P<ast::ImportFunc>),
}

impl FuncLike {
    pub fn id(&self) -> NodeId {
        match self {
            FuncLike::Func(d) => d.id,
            FuncLike::Import(d) => d.id,
        }
    }
    pub fn span(&self) -> Span {
        match self {
            FuncLike::Func(d) => d.span,
            FuncLike::Import(d) => d.span,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            FuncLike::Func(_) => "FuncDecl",
            FuncLike::Import(_) => "ImportFunc",
        }
    }
    pub fn ident(&self) -> Option<&Str> {
        match self {
            FuncLike::Func(d) => d.ident.as_ref(),
            FuncLike::Import(d) => d.ident.as_ref(),
        }
    }
    pub fn signature(&self) -> &P<ast::FuncSignature> {
        match self {
            FuncLike::Func(d) => &d.signature,
            FuncLike::Import(d) => &d.signature,
        }
    }
    pub fn as_func(&self) -> Option<&P<ast::FuncDecl>> {
        match self {
            FuncLike::Func(d) => Some(d),
            FuncLike::Import(_) => None,
        }
    }
}

impl Node for FuncLike {
    fn node_id(&self) -> NodeId {
        self.id()
    }
}

impl From<&P<ast::FuncDecl>> for FuncLike {
    fn from(d: &P<ast::FuncDecl>) -> FuncLike {
        FuncLike::Func(d.clone())
    }
}
impl From<&P<ast::ImportFunc>> for FuncLike {
    fn from(d: &P<ast::ImportFunc>) -> FuncLike {
        FuncLike::Import(d.clone())
    }
}

/// TypeScript `AST.FuncDecl | AST.TestDecl`: the function or test whose body
/// declares something.
#[derive(Clone)]
pub enum FrameOwner {
    Func(P<ast::FuncDecl>),
    Test(P<ast::TestDecl>),
}

impl FrameOwner {
    pub fn id(&self) -> NodeId {
        match self {
            FrameOwner::Func(d) => d.id,
            FrameOwner::Test(d) => d.id,
        }
    }
    pub fn span(&self) -> Span {
        match self {
            FrameOwner::Func(d) => d.span,
            FrameOwner::Test(d) => d.span,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            FrameOwner::Func(_) => "FuncDecl",
            FrameOwner::Test(_) => "TestDecl",
        }
    }
    pub fn as_func(&self) -> Option<&P<ast::FuncDecl>> {
        match self {
            FrameOwner::Func(d) => Some(d),
            FrameOwner::Test(_) => None,
        }
    }
    pub fn as_test(&self) -> Option<&P<ast::TestDecl>> {
        match self {
            FrameOwner::Test(d) => Some(d),
            FrameOwner::Func(_) => None,
        }
    }
}

impl Node for FrameOwner {
    fn node_id(&self) -> NodeId {
        self.id()
    }
}

impl From<&P<ast::FuncDecl>> for FrameOwner {
    fn from(d: &P<ast::FuncDecl>) -> FrameOwner {
        FrameOwner::Func(d.clone())
    }
}
impl From<&P<ast::TestDecl>> for FrameOwner {
    fn from(d: &P<ast::TestDecl>) -> FrameOwner {
        FrameOwner::Test(d.clone())
    }
}

/// TypeScript `AST.FuncBody | readonly AST.TestItem[]`: what a frame checks.
#[derive(Clone)]
pub enum FrameBody {
    Body(FuncBody),
    Items(Rc<[ast::TestItem]>),
}

/// TypeScript `AST.FuncDecl | AST.TypeFuncDecl`
#[derive(Clone)]
pub enum GenericDecl {
    Func(P<ast::FuncDecl>),
    TypeFunc(P<ast::TypeFuncDecl>),
}

/// TypeScript `AST.TypeRef | AST.TypeApply`: a use of a type's name
#[derive(Clone)]
pub enum TypeUse {
    Ref(P<ast::TypeRef>),
    Apply(P<ast::TypeApply>),
}

impl TypeUse {
    pub fn id(&self) -> NodeId {
        match self {
            TypeUse::Ref(t) => t.id,
            TypeUse::Apply(t) => t.id,
        }
    }
    pub fn span(&self) -> Span {
        match self {
            TypeUse::Ref(t) => t.span,
            TypeUse::Apply(t) => t.span,
        }
    }
    pub fn name(&self) -> &Str {
        match self {
            TypeUse::Ref(t) => &t.name,
            TypeUse::Apply(t) => &t.name,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            TypeUse::Ref(_) => "TypeRef",
            TypeUse::Apply(_) => "TypeApply",
        }
    }
}

/// What a call is compiled as (`TypeCheckResult.calls`):
/// TypeScript `AST.CallExpr | AST.TupleExpr`
#[derive(Clone)]
pub enum LoweredCall {
    Call(P<ast::CallExpr>),
    Tuple(P<ast::TupleExpr>),
}

impl LoweredCall {
    pub fn id(&self) -> NodeId {
        match self {
            LoweredCall::Call(c) => c.id,
            LoweredCall::Tuple(t) => t.id,
        }
    }
    pub fn as_call(&self) -> Option<&P<ast::CallExpr>> {
        match self {
            LoweredCall::Call(c) => Some(c),
            LoweredCall::Tuple(_) => None,
        }
    }
    pub fn as_tuple(&self) -> Option<&P<ast::TupleExpr>> {
        match self {
            LoweredCall::Tuple(t) => Some(t),
            LoweredCall::Call(_) => None,
        }
    }
    pub fn to_expr(&self) -> Expr {
        match self {
            LoweredCall::Call(c) => Expr::Call(c.clone()),
            LoweredCall::Tuple(t) => Expr::Tuple(t.clone()),
        }
    }
}

/// `CheckContext.methodCalls`: TypeScript `AST.CallExpr | 'member' | 'failed'`
#[derive(Clone)]
pub enum MethodCall {
    Call(P<ast::CallExpr>),
    Member,
    Failed,
}

/// TypeScript `'func' | 'value'` (`topLevel`, `takenByAnother`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameKind {
    Func,
    Value,
}

/// TypeScript `'param' | 'value'` (`signatureNames`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SigName {
    Param,
    Value,
}

/// TypeScript `'param' | 'return'` (`bindFields`, `noteVariable`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamOrReturn {
    Param,
    Return,
}

impl ParamOrReturn {
    pub fn as_str(self) -> &'static str {
        match self {
            ParamOrReturn::Param => "param",
            ParamOrReturn::Return => "return",
        }
    }
}

// === Symbol Table ===

/// Compile-time constant value: what a def is bound to, and what a comptime
/// parameter is given
#[derive(Clone)]
pub enum ComptimeValue {
    Int { value: BigInt },
    /// `f32`: a literal's own f32, where it is not the f32 nearest `value`
    /// (`ast::LiteralValue`)
    Float { value: f64, f32: Option<f64> },
    Bool { value: bool },
    /// pointer to data section literal (id is AST offset for literalRefs lookup)
    DataPtr { id: Offset },
    /// the argument of `comptime T: type`
    Type { ty: Ty },
    /// The argument of a comptime function parameter: a function of the
    /// module, by the name it is called by. `ty` is a func type.
    Func { name: Str, ty: Ty, inline: bool, sets: Option<Rc<CaptureSets>>, shown: Option<Str> },
}

impl ComptimeValue {
    /// The TypeScript `kind`
    pub fn kind(&self) -> &'static str {
        match self {
            ComptimeValue::Int { .. } => "int",
            ComptimeValue::Float { .. } => "float",
            ComptimeValue::Bool { .. } => "bool",
            ComptimeValue::DataPtr { .. } => "data_ptr",
            ComptimeValue::Type { .. } => "type",
            ComptimeValue::Func { .. } => "func",
        }
    }
}

/// A symbol, shared: its identity is this `Rc`'s. The parts TypeScript
/// assigns after making one are cells.
pub type Sym = Rc<Symbol>;

pub enum Symbol {
    Type { ty: TyCell, unique: bool },
    /// See `FuncSym`
    Func(FuncSym),
    /// `from_host`: imported from the host, which gives its value once: an
    /// immutable wasm global, read-only here
    Global { ty: TyCell, from_host: bool },
    /// `value_param`: a comptime value parameter's name inside an instance
    /// (see bindComptimeValues)
    Def { ty: TyCell, value: ComptimeValue, value_param: bool },
    /// `binding`: a variable a `for`, an `if let` or a match arm binds, which
    /// its body alone sees; a `let` has none
    Local { ty: TyCell, binding: Option<BindingKind> },
    Param { ty: TyCell },
    Return { ty: TyCell },
    /// A variant of an enum: `ty` is the enum, under its name; `index` its
    /// tag, its place in the declaration
    Variant { ty: TyCell, index: usize },
    /// See `GenericSym`
    Generic(GenericSym),
    /// See `TypeFuncSym`
    TypeFunc(TypeFuncSym),
}

/// `alias`: a comptime function parameter inside an instance, which stands
/// for the function of that name, and `shown`, how its label shows that
/// function (ComptimeValue). `host`: imported from the host, whose
/// results come in from outside the module.
/// `nested`: a function declared in a body (reference 3.4). `sets`: what a
/// call of it captures and writes, for a nested function and for a
/// comptime function parameter given a function that captures (N13, N30).
pub struct FuncSym {
    /// A func type
    pub ty: TyCell,
    pub inline: bool,
    pub alias: Option<Str>,
    pub host: bool,
    /// Weak: the nested function holds its symbol, and the checker's
    /// `nested_funcs` holds the nested function. Read with `Symbol::nested()`.
    pub nested: RefCell<Weak<NestedFunc>>,
    pub sets: RefCell<Option<Rc<CaptureSets>>>,
    pub shown: Option<Str>,
}

impl FuncSym {
    pub fn new(ty: Ty, inline: bool) -> FuncSym {
        FuncSym { ty: TyCell::new(ty), inline, alias: None, host: false, nested: RefCell::new(Weak::new()), sets: RefCell::new(None), shown: None }
    }
    pub fn nested(&self) -> Option<Rc<NestedFunc>> {
        self.nested.borrow().upgrade()
    }
    /// TypeScript `sym.nested = nested; sym.sets = nested`
    pub fn set_nested(&self, nested: &Rc<NestedFunc>) {
        *self.nested.borrow_mut() = Rc::downgrade(nested);
        *self.sets.borrow_mut() = Some(nested.sets.clone());
    }
    pub fn sets(&self) -> Option<Rc<CaptureSets>> {
        self.sets.borrow().clone()
    }
}

/// A function with comptime parameters. It has no type of its own: each
/// distinct set of comptime arguments is an instance, which is an ordinary
/// function. `valid` is false when its declaration already has an error, so
/// that calls don't add theirs.
/// `signature_only`: imported from a source module while this one is
/// checked on its own, so all there is of it is the signature the import
/// writes. Its calls are checked against that, and its instances have no
/// body here.
pub struct GenericSym {
    pub decl: P<ast::FuncDecl>,
    pub owner: CtxId,
    pub instances: RefCell<IndexMap<Str, Inst>>,
    pub valid: Cell<bool>,
    pub signature_only: bool,
}

impl GenericSym {
    pub fn new(decl: P<ast::FuncDecl>, owner: CtxId, valid: bool) -> GenericSym {
        GenericSym { decl, owner, instances: RefCell::new(IndexMap::default()), valid: Cell::new(valid), signature_only: false }
    }
    pub fn instance(&self, key: &str) -> Option<Inst> {
        self.instances.borrow().get(key).cloned()
    }
    /// The instances, as they are now
    pub fn instance_list(&self) -> Vec<(Str, Inst)> {
        self.instances.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }
}

/// A generic type: a function from types to a type. Applying it resolves its
/// body with the parameters replaced, in the module that declares it, once
/// for each way its arguments were written (`cache`). The result is the body
/// itself under the name it was applied by, as any type alias is.
pub struct TypeFuncSym {
    pub decl: P<ast::TypeFuncDecl>,
    pub owner: CtxId,
    pub cache: RefCell<IndexMap<Str, Ty>>,
    pub valid: Cell<bool>,
    /// The applications being resolved, by the key of the cache: one that
    /// comes round again while its body is resolved is that type, referred
    /// to by itself. Each list holds forward references.
    pub applying: RefCell<IndexMap<Str, Vec<Ty>>>,
    /// Its body's names are checked, at its first application (checkNamesOf)
    pub named: Cell<bool>,
}

impl TypeFuncSym {
    pub fn new(decl: P<ast::TypeFuncDecl>, owner: CtxId, valid: bool) -> TypeFuncSym {
        TypeFuncSym {
            decl,
            owner,
            cache: RefCell::new(IndexMap::default()),
            valid: Cell::new(valid),
            applying: RefCell::new(IndexMap::default()),
            named: Cell::new(false),
        }
    }
    pub fn cached(&self, key: &str) -> Option<Ty> {
        self.cache.borrow().get(key).cloned()
    }
}

impl Symbol {
    pub fn new_type(ty: Ty, unique: bool) -> Sym {
        Rc::new(Symbol::Type { ty: TyCell::new(ty), unique })
    }
    pub fn new_func(ty: Ty, inline: bool) -> Sym {
        Rc::new(Symbol::Func(FuncSym::new(ty, inline)))
    }
    pub fn new_global(ty: Ty, from_host: bool) -> Sym {
        Rc::new(Symbol::Global { ty: TyCell::new(ty), from_host })
    }
    pub fn new_def(ty: Ty, value: ComptimeValue, value_param: bool) -> Sym {
        Rc::new(Symbol::Def { ty: TyCell::new(ty), value, value_param })
    }
    pub fn new_local(ty: Ty, binding: Option<BindingKind>) -> Sym {
        Rc::new(Symbol::Local { ty: TyCell::new(ty), binding })
    }
    pub fn new_param(ty: Ty) -> Sym {
        Rc::new(Symbol::Param { ty: TyCell::new(ty) })
    }
    pub fn new_return(ty: Ty) -> Sym {
        Rc::new(Symbol::Return { ty: TyCell::new(ty) })
    }
    pub fn new_variant(ty: Ty, index: usize) -> Sym {
        Rc::new(Symbol::Variant { ty: TyCell::new(ty), index })
    }

    /// The TypeScript `kind`
    pub fn kind(&self) -> &'static str {
        match self {
            Symbol::Type { .. } => "type",
            Symbol::Func(_) => "func",
            Symbol::Global { .. } => "global",
            Symbol::Def { .. } => "def",
            Symbol::Local { .. } => "local",
            Symbol::Param { .. } => "param",
            Symbol::Return { .. } => "return",
            Symbol::Variant { .. } => "variant",
            Symbol::Generic(_) => "generic",
            Symbol::TypeFunc(_) => "typefunc",
        }
    }

    fn ty_cell(&self) -> Option<&TyCell> {
        match self {
            Symbol::Type { ty, .. }
            | Symbol::Global { ty, .. }
            | Symbol::Def { ty, .. }
            | Symbol::Local { ty, .. }
            | Symbol::Param { ty }
            | Symbol::Return { ty }
            | Symbol::Variant { ty, .. } => Some(ty),
            Symbol::Func(f) => Some(&f.ty),
            Symbol::Generic(_) | Symbol::TypeFunc(_) => None,
        }
    }

    /// TypeScript `sym.type`, and `typeOfSymbol(sym)`: a generic function or
    /// type has no type until it is given its comptime arguments.
    pub fn ty(&self) -> Option<Ty> {
        self.ty_cell().map(TyCell::get)
    }

    /// TypeScript `sym.type = ty`. Nothing for a generic or a generic type.
    pub fn set_ty(&self, ty: Ty) {
        if let Some(cell) = self.ty_cell() {
            cell.set(ty);
        }
    }

    /// TypeScript `{ ...sym, type: ty }`: another symbol, the same but for
    /// its type.
    pub fn with_ty(&self, ty: Ty) -> Sym {
        Rc::new(match self {
            Symbol::Type { unique, .. } => Symbol::Type { ty: TyCell::new(ty), unique: *unique },
            Symbol::Func(f) => Symbol::Func(FuncSym {
                ty: TyCell::new(ty),
                inline: f.inline,
                alias: f.alias.clone(),
                host: f.host,
                nested: RefCell::new(f.nested.borrow().clone()),
                sets: RefCell::new(f.sets.borrow().clone()),
                shown: f.shown.clone(),
            }),
            Symbol::Global { from_host, .. } => Symbol::Global { ty: TyCell::new(ty), from_host: *from_host },
            Symbol::Def { value, value_param, .. } => Symbol::Def { ty: TyCell::new(ty), value: value.clone(), value_param: *value_param },
            Symbol::Local { binding, .. } => Symbol::Local { ty: TyCell::new(ty), binding: *binding },
            Symbol::Param { .. } => Symbol::Param { ty: TyCell::new(ty) },
            Symbol::Return { .. } => Symbol::Return { ty: TyCell::new(ty) },
            Symbol::Variant { index, .. } => Symbol::Variant { ty: TyCell::new(ty), index: *index },
            Symbol::Generic(g) => Symbol::Generic(GenericSym {
                decl: g.decl.clone(),
                owner: g.owner,
                instances: RefCell::new(g.instances.borrow().clone()),
                valid: Cell::new(g.valid.get()),
                signature_only: g.signature_only,
            }),
            Symbol::TypeFunc(t) => Symbol::TypeFunc(TypeFuncSym {
                decl: t.decl.clone(),
                owner: t.owner,
                cache: RefCell::new(t.cache.borrow().clone()),
                valid: Cell::new(t.valid.get()),
                applying: RefCell::new(t.applying.borrow().clone()),
                named: Cell::new(t.named.get()),
            }),
        })
    }

    pub fn as_func(&self) -> Option<&FuncSym> {
        match self {
            Symbol::Func(f) => Some(f),
            _ => None,
        }
    }
    pub fn as_generic(&self) -> Option<&GenericSym> {
        match self {
            Symbol::Generic(g) => Some(g),
            _ => None,
        }
    }
    pub fn as_typefunc(&self) -> Option<&TypeFuncSym> {
        match self {
            Symbol::TypeFunc(t) => Some(t),
            _ => None,
        }
    }
    /// The nested function a func symbol is, if it is one
    pub fn nested(&self) -> Option<Rc<NestedFunc>> {
        self.as_func().and_then(FuncSym::nested)
    }
}

/// One generic function with its comptime arguments fixed: a copy of the
/// declaration with the parameters substituted, collected, checked and
/// compiled as an ordinary function of the module that declares the generic.
pub type Inst = Rc<Instance>;

pub struct Instance {
    /// symbol-table key and wasm name: `max<u32>`
    pub name: Str,
    /// for messages: `max(T = u32)`
    pub label: Str,
    /// the generic's declaration
    pub of: P<ast::FuncDecl>,
    /// the substituted copy, its spans shifted by index * INSTANCE_STRIDE
    pub decl: P<ast::FuncDecl>,
    /// from 1, in the order the module's instances were asked for
    pub index: usize,
    /// the generic's first instance: the one the editor's tables are filled from
    pub first: bool,
    /// in comptime-parameter order
    pub args: Vec<ComptimeValue>,
    /// the call that first asked for it; inside an instance, at that one's offsets
    pub requested_at: Offset,
    /// the module of that call, which another module's code can be
    pub requested_in: CtxId,
    /// instantiation nesting, to stop a generic that never stops instantiating
    pub depth: usize,
    pub chain: Rc<InstanceChain>,
    /// the module that declares the generic
    pub owner: CtxId,
    /// The module whose ordinary code started the chain of instantiations that
    /// made this instance. A call in the body that the generic's own module has
    /// no function for is looked up there (see callAtSite); one that was makes
    /// the instance depend on the site (`used_site`), and so does a call of an
    /// instance that does (`requests`: the instances the body calls).
    /// `looked_up` holds what each name looked up at the site found there, as
    /// the body calls them. Another module asking for the same arguments gets
    /// the instance where its own functions of those names are the same ones,
    /// and an instance of its own where they are not (see sharedWith).
    pub site: CtxId,
    pub used_site: Cell<bool>,
    pub looked_up: RefCell<IndexMap<Str, Vec<Str>>>,
    /// Weak: an instance can ask for itself. Each is held by its owner's
    /// `instances`. Read with `requests()`, add with `add_request()`.
    pub requests: RefCell<Vec<Weak<Instance>>>,
    /// The variables the functions given for its comptime function parameters
    /// capture, which it takes as parameters after its own, and those of them
    /// they write, which it gives back after its own results (N30)
    pub hidden: Rc<CaptureSets>,
    pub asked_by: AskedBy,
    /// Those modules, whose code asked for it (askedBy.program)
    pub askers: RefCell<IndexSet<CtxId>>,
    /// The first of them, or of those whose code asked for an instance that
    /// asks for this one, in the order the build without tests checks them:
    /// where an instance that depends on its site is laid out (placeShared)
    pub placed_at: Cell<Option<CtxId>>,
}

impl Instance {
    /// The instances its body asks for (TypeScript `inst.requests`)
    pub fn requests(&self) -> Vec<Inst> {
        self.requests.borrow().iter().filter_map(Weak::upgrade).collect()
    }
    /// TypeScript `inst.requests.push(other)`
    pub fn add_request(&self, other: &Inst) {
        self.requests.borrow_mut().push(Rc::downgrade(other));
    }
    pub fn looked_up(&self, name: &str) -> Option<Vec<Str>> {
        self.looked_up.borrow().get(name).cloned()
    }
}

/// Who asked for an instance outside an instance's body: code of a module
/// that is no test's (`module`), or the tests of these modules, by path. A
/// build leaves out an instance that only tests it does not build asked for,
/// with the instances that one asks for (see untestedInstances). `program`:
/// the code of a module the build without tests has, which is not one that
/// only tests import (see modulesWithoutTests), asked for it.
#[derive(Default)]
pub struct AskedBy {
    pub module: Cell<bool>,
    pub program: Cell<bool>,
    pub tests: RefCell<IndexSet<Str>>,
}

/// Everything one call in ordinary code brought into being: the instance it
/// asked for, the instances that one's body asks for, and so on. A generic
/// that never stops instantiating itself is stopped by what its chain has
/// used.
#[derive(Default)]
pub struct InstanceChain {
    /// instances asked for so far
    pub size: Cell<usize>,
    /// size of the type arguments the chain started with
    pub key_size: usize,
    /// already reported as never ending
    pub stopped: Cell<bool>,
}

/// The copy of a declaration that instance i (from 1) of a module is made
/// from lives at source offsets i * INSTANCE_STRIDE + original. What is keyed
/// by node (the types of expressions, their conversions, lowered calls) is
/// per instance because the copy's nodes are its own. What is keyed by offset
/// (the types of bindings, literal ids, the marks on builtin calls) is per
/// instance because its offsets are; an offset at or above the stride is
/// mapped back before it is reported.
pub const INSTANCE_STRIDE: Offset = 1 << 28;
pub(crate) const MAX_INSTANCES: usize = 1 << 24;
// What one chain of instantiations may use before it is taken to be endless.
// Depth stops a generic that asks for one new instance per instance. One that
// asks for two would reach depth 64 after 2^64 instances, so their number is
// bounded too; and one that doubles its type argument would run out of memory
// writing the type down long before either, so a type argument may only be so
// much larger than what the chain started with. A call in ordinary code is
// held to none of this: its type argument is as large as the program made it.
pub(crate) const MAX_INSTANCE_DEPTH: usize = 64;
pub(crate) const MAX_CHAIN_INSTANCES: usize = 1000;
pub(crate) const MAX_CHAIN_KEY: usize = 4096;
pub(crate) const MAX_CHAIN_KEY_GROWTH: usize = 16;
// A longer key is cut and closed with a hash where it names the instance.
pub(crate) const MAX_NAME_KEY: usize = 120;
// How far out an error in an instance names the calls it was required from
pub(crate) const MAX_NOTES: usize = 4;
// A generic type that applies itself is refused where it is declared, so what
// comes this deep is honest nesting: a chain of generic types each holding
// the next. The limit is far above any written by hand and well short of
// what the stack takes.
pub(crate) const MAX_APPLY_DEPTH: usize = 1000;

thread_local! {
    // The type of an expression whose error is already reported. Compared by
    // identity, so that what the expression is used for stays silent about it.
    static RECOVERY: Ty = primitive(PrimitiveName::I32, None);
    // Ids of captured variables, unique in a process: modules are checked
    // apart, and an instance's hidden captures can be another module's
    static NEXT_VAR_ID: Cell<u32> = const { Cell::new(1) };
    static NEXT_ERROR_UID: Cell<u32> = const { Cell::new(1) };
}

/// TypeScript `RECOVERY`: the one type of an expression whose error is
/// already reported. An `i32` that is no other `i32`.
pub fn recovery() -> Ty {
    RECOVERY.with(Ty::clone)
}

/// TypeScript `type === RECOVERY`
pub fn is_recovery(ty: &Ty) -> bool {
    RECOVERY.with(|r| Rc::ptr_eq(r, ty))
}

/// TypeScript `nextVarId++`
pub(crate) fn next_var_id() -> u32 {
    NEXT_VAR_ID.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    })
}

/// Whether the binding of a pattern declared at `offset` (a match arm's, an
/// if let's) is a refused value: a name of a refused pattern. The editor
/// shows it with no type, where it is bound and where it is used.
pub fn refused_binding_at(check: &TypeCheckResult, offset: Offset) -> bool {
    check.types.get(&type_key(offset, "Binding")).is_some_and(is_recovery)
}

pub struct ForeignVariant {
    pub enum_type: Ty,
    pub variant: EnumVariantRT,
    pub index: usize,
}

/// The variant a variant pattern written at `offset` names where it is no
/// variant of the module's (of an enum another module declares, which a
/// function of it returns, or of one whose variant's name the module gave to
/// an enum declared first): the enum it takes apart and the variant's place
/// in it. The module has no declaration of it to go to.
pub fn foreign_variant_at(check: &TypeCheckResult, offset: Offset) -> Option<ForeignVariant> {
    // In a generic's body the pattern is checked in each instance, at its
    // offset there: the first instance's answers (each takes the same enum
    // apart, the one a function of the other module returns).
    let mut at = offset;
    let mut enum_type = check.pattern_enums.get(&offset).cloned();
    if enum_type.is_none() && offset < INSTANCE_STRIDE {
        for (&k, t) in &check.pattern_enums {
            if k % INSTANCE_STRIDE == offset && (enum_type.is_none() || k < at) {
                at = k;
                enum_type = Some(t.clone());
            }
        }
    }
    let enum_type = enum_type?;
    let e = unwrap(&enum_type);
    let ResolvedType::Enum(en) = &*e else { return None };
    if check.symbol_refs.contains_key(&offset) || check.symbol_refs.contains_key(&at) {
        return None;
    }
    let (_, &index) = check.pattern_variants.iter().find(|(p, _)| match p.kind() {
        ast::MatchPatternKind::Variant { span, .. } | ast::MatchPatternKind::Constructor { span, .. } => span.start == at,
        _ => false,
    })?;
    Some(ForeignVariant { enum_type: enum_type.clone(), variant: en.variants[index].clone(), index })
}

/// Whether a type is a refused value's (a name of a refused pattern, a
/// variable given a refused operator's result, a type that did not resolve):
/// the editor has no type to show for it.
pub fn is_refused_type(ty: Option<&Ty>) -> bool {
    ty.is_some_and(is_recovery)
}

/// A scope, shared: its identity is this `Rc`'s.
pub type Scope = Rc<ScopeData>;

#[derive(Default)]
pub struct ScopeData {
    pub parent: Option<Scope>,
    /// Use the methods; never keep a borrow of this across a call.
    pub symbols: RefCell<IndexMap<Str, Sym>>,
    /// The variables of a `for`, seen in its body only. A `let` in that body
    /// is declared in the scope around it: a `let` is seen in the rest of its
    /// function (see letScope).
    pub bindings: bool,
    /// The scope of a test nested in a group: the group's variables, which
    /// its statements never give a value (12.3), are left out of it (N36).
    pub cut: Option<ScopeCut>,
}

/// `group`: the group as messages name it (see groupShown)
pub struct ScopeCut {
    pub group: Str,
    pub names: IndexSet<Str>,
}

impl ScopeData {
    /// TypeScript `{ parent, symbols: new Map() }`
    pub fn new(parent: Option<&Scope>) -> Scope {
        Rc::new(ScopeData { parent: parent.cloned(), symbols: RefCell::new(IndexMap::default()), bindings: false, cut: None })
    }
    /// TypeScript `{ parent, symbols: new Map(), bindings: true }`
    pub fn new_bindings(parent: Option<&Scope>) -> Scope {
        Rc::new(ScopeData { parent: parent.cloned(), symbols: RefCell::new(IndexMap::default()), bindings: true, cut: None })
    }
    /// TypeScript `{ parent, symbols: new Map(), cut }`
    pub fn new_cut(parent: Option<&Scope>, cut: ScopeCut) -> Scope {
        Rc::new(ScopeData { parent: parent.cloned(), symbols: RefCell::new(IndexMap::default()), bindings: false, cut: Some(cut) })
    }
    /// `scope.symbols.get(name)`
    pub fn get(&self, name: &str) -> Option<Sym> {
        self.symbols.borrow().get(name).cloned()
    }
    /// `scope.symbols.has(name)`
    pub fn has(&self, name: &str) -> bool {
        self.symbols.borrow().contains_key(name)
    }
    /// `scope.symbols.set(name, sym)`: a name already there keeps its place.
    pub fn set(&self, name: &str, sym: Sym) {
        self.symbols.borrow_mut().insert(Str::from(name), sym);
    }
    /// `scope.symbols.delete(name)`: set again, the name goes to the end.
    pub fn delete(&self, name: &str) -> Option<Sym> {
        self.symbols.borrow_mut().shift_remove(name)
    }
    /// `[...scope.symbols]`, as they are now
    pub fn entries(&self) -> Vec<(Str, Sym)> {
        self.symbols.borrow().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }
    /// `[...scope.symbols.keys()]`, as they are now
    pub fn names(&self) -> Vec<Str> {
        self.symbols.borrow().keys().cloned().collect()
    }
    pub fn len(&self) -> usize {
        self.symbols.borrow().len()
    }
    pub fn is_empty(&self) -> bool {
        self.symbols.borrow().is_empty()
    }
}

// === Nested functions (reference 3.4) ===

/// A variable of a function as a nested function captures it, by an id of
/// its own in the program: a variable of an instance and one of the function
/// that gave it a nested function are two, whatever their names.
pub struct CapturedVar {
    pub id: u32,
    pub name: Str,
    pub ty: TyCell,
}

/// A captured variable, shared
pub type Var = Rc<CapturedVar>;

impl CapturedVar {
    pub fn new(id: u32, name: &str, ty: Ty) -> Var {
        Rc::new(CapturedVar { id, name: Str::from(name), ty: TyCell::new(ty) })
    }
}

/// What a call of a function captures and writes (N13), in the order its
/// wasm function takes them: its parameters after its own, its results after
/// its own
#[derive(Clone, Default)]
pub struct CaptureSets {
    pub captures: Vec<Var>,
    pub writes: Vec<Var>,
}

/// A function declared in a body. TypeScript `NestedFunc extends CaptureSets`:
/// its captures and writes are `sets`, which its symbol's `sets` is too.
pub struct NestedFunc {
    pub sets: Rc<CaptureSets>,
    pub decl: P<ast::FuncDecl>,
    pub name: Str,
    /// Its name in the module's output, the path of the functions around it
    /// (count_over.note, over<u32>.big, __test1.see for a test, see testIds)
    pub path: Str,
    /// As messages and the editor name it (by_distance.closer, test "t".see)
    pub shown: Str,
    /// A func type
    pub ty: TyCell,
    /// Captures that reach it through a comptime function parameter of the
    /// instance it is in: they have no name in its body (N30)
    pub hidden: IndexSet<u32>,
    /// The function or test whose body declares it
    pub parent: FrameOwner,
    /// Where its name is written
    pub name_at: Offset,
    /// A func symbol
    pub sym: Sym,
    /// Refused the name of a variable, a global, a def or a data block seen
    /// there (N7): the name stays theirs, so their uses say nothing more
    pub unbound: Cell<bool>,
}

impl NestedFunc {
    pub fn captures(&self) -> &[Var] {
        &self.sets.captures
    }
    pub fn writes(&self) -> &[Var] {
        &self.sets.writes
    }
}

/// A call of a nested function, or of an instance that threads captures:
/// the name it calls, and the variables it passes after its arguments and
/// assigns back from its results (N23)
#[derive(Clone)]
pub struct NestedCall {
    pub captures: Vec<Var>,
    pub writes: Vec<Var>,
    pub callee: Str,
    /// The callee's own results, which the call's value is
    pub returns: Vec<Ty>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FrameKind {
    Func,
    Test,
    Nested,
}

/// A function being checked: a function of the module, an instance, a test's
/// function, a function of a test, or a nested function
pub struct FuncFrame {
    pub kind: FrameKind,
    /// As messages name it: 'f' or test "name"
    pub shown: Str,
    /// Its name in the output (see NestedFunc.path), and its path as shown
    pub path: Str,
    pub shown_path: Str,
    pub depth: usize,
    pub parent: Option<Rc<FuncFrame>>,
    pub owner: FrameOwner,
    pub signature: Option<P<ast::FuncSignature>>,
    pub body: FrameBody,
    pub nested: Option<Rc<NestedFunc>>,
    pub instance: Option<Inst>,
    /// In a test, at any depth: its messages say "inside a test"
    pub in_test: bool,
    /// The names it declares itself, wherever in it (see ownNamesOf): made
    /// on first use (`CheckContext::own_names`)
    pub own_names: RefCell<Option<Rc<IndexMap<Str, Vec<OwnName>>>>>,
}

/// What `inFrame` is given: a frame without `depth` and `parent`, `in_test`
/// if it is known (TypeScript
/// `Omit<FuncFrame, 'depth' | 'parent' | 'inTest'> & { inTest?: boolean }`)
pub struct FrameInit {
    pub kind: FrameKind,
    pub shown: Str,
    pub path: Str,
    pub shown_path: Str,
    pub owner: FrameOwner,
    pub signature: Option<P<ast::FuncSignature>>,
    pub body: FrameBody,
    pub nested: Option<Rc<NestedFunc>>,
    pub instance: Option<Inst>,
    pub in_test: Option<bool>,
}

/// A name a function declares: where, and for a nested function the
/// declaration and the block it is seen in
#[derive(Clone)]
pub struct OwnName {
    pub at: Offset,
    pub func: Option<P<ast::FuncDecl>>,
    pub block: Span,
}

#[derive(Clone)]
pub struct VarInfo {
    pub v: Var,
    pub frame: Rc<FuncFrame>,
    pub at: Offset,
}

/// What declared a variable that a body alone sees (see bindName).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BindingKind {
    Loop,
    IfLet,
    Match,
}

impl BindingKind {
    /// The TypeScript text: `'loop' | 'if let' | 'match'`
    pub fn as_str(self) -> &'static str {
        match self {
            BindingKind::Loop => "loop",
            BindingKind::IfLet => "if let",
            BindingKind::Match => "match",
        }
    }
}

// What makes a declaration the checker can meet more than once: a pattern of
// a let, a named element of one, the variables of a for, an if let or elif
// let, a match arm (see CheckContext.declared), and a match on an enum, whose
// coverage is said once.
// TypeScript: type Declaration = AST.Pattern | AST.PatternElement |
// AST.ForBinding | AST.IfExpr | AST.ElifBranch | AST.MatchArm | AST.MatchExpr.
// Here: the node's `NodeId`.

// === Type Key Helper ===

/// The key of a binding or declaration (a pattern, a field, a loop variable)
/// in the types Map: "offset:kind". Each of those has a source offset of its
/// own. Expressions don't (`a < b / c` and its `b / c` end together, `x as T`
/// starts where `x` does, and a def's value is pasted at each use with its
/// offsets unchanged), so their types are keyed by node, in exprTypes.
pub fn type_key(offset: Offset, kind: &str) -> String {
    format!("{offset}:{kind}")
}

// === Type Check Result ===

/// One note of an error: see `TypeError::notes`
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub offset: Offset,
    pub message: String,
    pub path: Option<Str>,
}

#[derive(Clone, Debug)]
pub struct TypeError {
    pub offset: Offset,
    pub message: String,
    /// For an error inside an instance of a generic: the call that first
    /// asked for the instance, then the call that asked for the instance that
    /// call is in, and so on outwards. A call in another module of the
    /// program has that module's path; the others are in the module that has
    /// the error.
    pub notes: Option<Vec<Note>>,
    /// The identity of the error object in TypeScript (`errorsIn`). A copy
    /// has the uid of what it was copied from.
    pub uid: u32,
}

impl TypeError {
    pub fn new(offset: Offset, message: impl Into<String>, notes: Option<Vec<Note>>) -> TypeError {
        let uid = NEXT_ERROR_UID.with(|n| {
            let id = n.get();
            n.set(id + 1);
            id
        });
        TypeError { offset, message: message.into(), notes, uid }
    }
}

/// Pending literal for data section serialization (handled by codegen, not
/// checker). Serialization type is in the types map at
/// `type_key(id, "DataTarget")`.
#[derive(Clone)]
pub struct PendingLiteral {
    /// AST offset (also the key for DataTarget type lookup)
    pub id: Offset,
    /// The literal expression (check its `mutable` for the mutable flag)
    pub expr: Expr,
}

pub struct TypeCheckResult {
    /// Whether the module, checked on its own, imports a generic type from
    /// another source module: its errors are not known (and not listed) until
    /// the program is checked, and it cannot be compiled alone.
    pub partial: bool,
    /// Types of bindings and declarations: "offset:kind" → resolved type
    pub types: IndexMap<String, Ty>,
    /// The type of every expression, by AST node
    pub expr_types: IndexMap<NodeId, Ty>,
    /// Implicit widenings: an expression whose value is used as this wider
    /// type (an i32 operand of an i64 addition, an f32 argument for an f64
    /// parameter). Its entry in exprTypes stays the type it's computed in.
    pub coercions: IndexMap<NodeId, Ty>,
    /// The value of each constant in a global's initializer: the whole of it,
    /// or one for each part of a tuple, struct or array of constants.
    pub constants: IndexMap<NodeId, ComptimeValue>,
    /// Symbol table (module scope)
    pub symbols: IndexMap<Str, Sym>,
    /// Type errors
    pub errors: Vec<TypeError>,
    /// Warnings (non-blocking)
    pub warnings: Vec<TypeError>,
    /// Reference tracking: definition offset → array of reference offsets
    pub references: IndexMap<Offset, Vec<Offset>>,
    /// Reverse lookup: usage offset → definition offset
    pub symbol_refs: IndexMap<Offset, Offset>,
    /// Symbol name → definition offset
    pub symbol_def_offsets: IndexMap<Str, Offset>,
    /// Where the module's source names a field of a struct, by offset: the
    /// field, by where its name is written in its struct (a type, a
    /// function's results, a literal that makes its own struct), `file` None
    /// where that is this module. A field declared there names itself. `p.x`,
    /// `x:` in a pattern, a constructor and a literal given for a struct are
    /// uses; a use in a generic's body names the field of each instance,
    /// which may be more than one. A match pattern is not counted: it
    /// compares no field yet.
    pub field_names: IndexMap<Offset, Vec<FieldName>>,
    /// Literals that need data section serialization (for codegen)
    pub literals: Vec<PendingLiteral>,
    /// The instances of this module's generic functions, in the order they
    /// were first asked for: the generic, its copy (at offsets shifted by
    /// index * INSTANCE_STRIDE), the name the instance is known by in
    /// `symbols` and in WAT (index_of<u32>), how messages name it
    /// (index_of(T = u32)), and its comptime arguments in the order of the
    /// comptime parameters
    pub instances: Vec<InstanceInfo>,
    /// The applications of each of this module's generic types, in the order
    /// they were first resolved: as written once its arguments are resolved
    /// (Pair(u32)), those arguments, and the type it is
    pub applications: NodeMap<P<ast::TypeFuncDecl>, Vec<Application>>,
    /// What to compile in place of a call as written: for a call of a
    /// generic, the plain call of its instance; for a call of a comptime
    /// function parameter, the call of the function it stands for; for a type
    /// that is called (Vec(u32)(p, 0, cap), T(a, b)), the struct of its
    /// arguments; for a method call x.f(a), the call f(x, a); for a call of a
    /// function that shares its name, the call of the one that was meant
    pub calls: IndexMap<NodeId, LoweredCall>,
    /// Which element of a tuple gives each field of the struct it becomes, in
    /// the order of the fields, where that is not the element at the field's
    /// place: for a tuple literal with names among its elements, and for the
    /// tuple a constructor is compiled as. Its elements are computed in the
    /// order they are written, and each value goes to its field.
    pub field_order: IndexMap<NodeId, Vec<usize>>,
    /// The name a function is known by, in `symbols` and in the output, where
    /// that is not the name it was declared with: one that shares its name
    /// with a function declared before it has a name of its own (hash:''u8).
    pub func_names: NodeMap<FuncLike, Str>,
    /// Index expressions whose index isn't known to be in range, on a slice
    /// or a pointer to an array of pointers or slices: their value is an
    /// optional, and codegen checks the index, giving none (0) when it is out
    /// of range.
    pub unproven: IndexSet<NodeId>,
    /// Places in memory that stand for their address, not their value: a
    /// fixed array that lies in memory (a field of a struct a pointer points
    /// to, an element of an array there) indexed by a run-time index, ranged,
    /// looped over or given to &, and any other value there given to &. Its
    /// type in exprTypes is the pointer to it (see CheckContext.placeAddress).
    pub addressed: IndexSet<NodeId>,
    /// Ranges assigned one value that every element of them gets (a fill,
    /// `p[a..b] = v`), as opposed to the elements of an array to copy in.
    pub fills: IndexSet<NodeId>,
    /// The variant each value of an enum written as a variant is, by its tag:
    /// a unit variant's name (Red) and a variant's constructor
    /// (Rgb(1, 2, 3)). Its type in exprTypes is the enum.
    pub variants: IndexMap<NodeId, usize>,
    /// The payload of each variant constructor: the tuple of its arguments,
    /// whose type in exprTypes is the struct of the variant's fields, and
    /// whose field order (fieldOrder) is that of a constructor of that struct.
    pub payloads: IndexMap<NodeId, P<ast::TupleExpr>>,
    /// The variant each accepted variant pattern of a match, an if let or an
    /// elif let names, by its tag in the enum of the value it takes apart
    pub pattern_variants: NodeMap<ast::MatchPattern, usize>,
    /// The enum each accepted variant pattern takes apart, by where the
    /// pattern's name is written: the editor's answer there where the enum is
    /// not the module's own (another module's, which a function of it returns)
    pub pattern_enums: IndexMap<Offset, Ty>,
    /// The declarations of capitalised names declared second to one of their
    /// name (a type, an enum, a variant, a generic type): left out, as 2.9
    /// says, so the editor answers for none of their names
    pub left_out: IndexSet<NodeId>,
    /// Functions of other source modules that this module's code calls by a
    /// name of its own (see CheckContext.externs): by that name, the path of
    /// the module that has the function and the name it is known by there.
    pub externs: IndexMap<Str, Extern>,
    /// The functions of this module that instances of other modules' generics
    /// call by their name, with each such call (see callAtSite)
    pub called_from_instances: IndexMap<Str, Vec<InstanceCall>>,
    /// The module's name where the names of several modules meet: its file's
    /// name, numbered from the second file of the program with that name
    /// (lib, lib~2). Codegen prefixes the module's functions with it.
    pub tag: String,
    /// The functions declared in bodies, by declaration, and each function's
    /// or test's own, in the order they are declared (reference 3.4)
    pub nested: IndexMap<NodeId, Rc<NestedFunc>>,
    pub nested_of: NodeMap<FrameOwner, Vec<P<ast::FuncDecl>>>,
    /// The function or test that declares each variable, by where the
    /// variable is declared, as messages name it (by_distance,
    /// test "t".helper): what hover says a nested function captures it from.
    /// Code outside a generic's body only.
    pub var_frames: IndexMap<Offset, Str>,
    /// The calls of nested functions, and of instances that take captured
    /// variables, by the call that is compiled (see NestedCall)
    pub nested_calls: IndexMap<NodeId, NestedCall>,
    /// The captured variables an instance takes and gives back, by its name
    pub instance_hidden: IndexMap<Str, Rc<CaptureSets>>,
    /// A function whose name a test then took over in module scope (#74), the
    /// module's or an earlier test's, by where its declaration is recorded:
    /// what the name is there and outside the test, which the symbols by name
    /// no longer say (see seenAs)
    pub taken_over: IndexMap<Offset, Sym>,
    /// The uses of a name a test put in module scope where it is no name at
    /// all (see seenAs), a comptime argument outside the test that names a
    /// function only the test declares: the editor finds nothing there
    pub unseen: IndexSet<Offset>,
    /// What each function the module or a test declares or imports is, by its
    /// declaration: by name, a test's function of a module function's name,
    /// or of another test's, would be the last one declared (#74), and the
    /// output would give each of them that one's signature
    pub func_syms: NodeMap<FuncLike, Sym>,
    /// A test's function or import refused its name (an import's, a
    /// generic's, a global's, a name several functions of the module share):
    /// the type it has of its own all the same, which the editor shows at it.
    /// It is no name, so it is not in funcSyms.
    pub refused_own: NodeMap<FuncLike, Sym>,
    /// How the program names each of its modules, by path: by its file's
    /// name, or its path where two files share a name (see typecheckProgram)
    pub file_names: Option<Rc<IndexMap<Str, Str>>>,
}

/// An entry of `TypeCheckResult.field_names`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldName {
    pub file: Option<Str>,
    pub offset: Offset,
}

/// A call in an instance of another module's generic, at its place in the
/// source of the module that declares the generic
#[derive(Clone, Debug)]
pub struct InstanceCall {
    pub path: Str,
    pub offset: Offset,
    /// the instance's, as messages name it
    pub label: Str,
}

#[derive(Clone, Debug)]
pub struct Extern {
    pub module: Str,
    pub name: Str,
    /// For an instance, how messages name it: push(T = u32)
    pub label: Option<Str>,
}

/// What a result says of an instance. One for each instance, whichever
/// module's result lists it or asks for it: it is the instance, and two are
/// the same one when `same` says so (TypeScript compares the objects).
#[derive(Clone)]
pub struct InstanceInfo(Inst);

impl InstanceInfo {
    pub fn of(&self) -> &P<ast::FuncDecl> {
        &self.0.of
    }
    pub fn decl(&self) -> &P<ast::FuncDecl> {
        &self.0.decl
    }
    pub fn name(&self) -> &Str {
        &self.0.name
    }
    pub fn label(&self) -> &Str {
        &self.0.label
    }
    pub fn args(&self) -> &[ComptimeValue] {
        &self.0.args
    }
    /// Who asked for it outside an instance's body (see `Instance`)
    pub fn asked_by(&self) -> &AskedBy {
        &self.0.asked_by
    }
    /// The instances its body asks for, of this module or another
    pub fn requests(&self) -> Vec<InstanceInfo> {
        self.0.requests().iter().map(instance_info).collect()
    }
    pub fn same(&self, other: &InstanceInfo) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    /// The instance's identity, for a table keyed by it while it is alive
    pub fn key(&self) -> *const Instance {
        Rc::as_ptr(&self.0)
    }
    pub(crate) fn instance(&self) -> &Inst {
        &self.0
    }
}

pub(crate) fn instance_info(inst: &Inst) -> InstanceInfo {
    InstanceInfo(inst.clone())
}

#[derive(Clone)]
pub struct Application {
    pub shown: Str,
    pub args: Vec<Ty>,
    pub ty: Ty,
}

// === Concretization Options ===

/// Exports from already-typechecked modules (path → symbol table): one map
/// for the contexts of a program, filled as its modules are checked.
pub type ModuleExports = Rc<RefCell<IndexMap<Str, Rc<IndexMap<Str, Sym>>>>>;

#[derive(Clone, Default)]
pub struct TypecheckOptions {
    /// Default concrete type for untyped integers (default: i32): i32 or i64
    pub default_int: Option<PrimitiveName>,
    /// Default concrete type for untyped floats (default: f64): f32 or f64
    pub default_float: Option<PrimitiveName>,
    /// Absolute path of this module (for resolving source imports)
    pub file_path: Option<Str>,
    /// Exports from already-typechecked modules (path → symbol table)
    pub module_exports: Option<ModuleExports>,
    /// Source text (enables identifier offset resolution for hover)
    pub source: Option<Rc<str>>,
    /// Whether to typecheck test block contents (default: true)
    pub include_tests: Option<bool>,
}

impl TypecheckOptions {
    /// `{ ...DEFAULT_OPTIONS, ...options }.defaultInt`
    pub fn default_int(&self) -> PrimitiveName {
        self.default_int.unwrap_or(PrimitiveName::I32)
    }
    /// `{ ...DEFAULT_OPTIONS, ...options }.defaultFloat`
    pub fn default_float(&self) -> PrimitiveName {
        self.default_float.unwrap_or(PrimitiveName::F64)
    }
}

// === Contexts of a program ===

/// The name of a context in its `ContextTable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct CtxId(pub u32);

/// The contexts of one program (or the one context of a module checked
/// alone), and what TypeScript keeps beside them. See the module docs.
#[derive(Default)]
pub struct ContextTable {
    /// Each context at rest, by its id. `None`: it runs, or it is given away.
    /// A context is large: it is boxed, so that it goes to rest and comes
    /// back without being copied.
    slots: RefCell<Vec<Option<Box<CheckContext>>>>,
    /// Empty contexts that stand in for one at rest (see `with_ctx`)
    spare: RefCell<Vec<Box<CheckContext>>>,
    /// TypeScript `ctx.program`: the contexts of the program by module path
    pub paths: RefCell<IndexMap<Str, CtxId>>,
    /// TypeScript `concretized`: the types finalize made (see there)
    pub concretized: RefCell<TySet>,
    /// TypeScript `expandedIn`: the generic types applied in the body of
    /// another one, as expandTypeApply writes the body out, by the module
    /// whose names they are: the body names the types of its own module,
    /// while what was put in for its parameters is written in the module
    /// that applied it.
    pub expanded_in: RefCell<HashMap<NodeId, CtxId>>,
    /// The parts of the types counted so far (see `types::PartsKnown`): the
    /// types written in a program are mostly the same few, each counted
    /// wherever it is written.
    pub parts_known: RefCell<crate::types::PartsKnown>,
}

impl ContextTable {
    pub fn new() -> Rc<ContextTable> {
        Rc::new(ContextTable::default())
    }

    fn reserve(&self) -> CtxId {
        let mut slots = self.slots.borrow_mut();
        slots.push(None);
        CtxId((slots.len() - 1) as u32)
    }

    fn take(&self, id: CtxId) -> Box<CheckContext> {
        match self.slots.borrow_mut().get_mut(id.0 as usize).and_then(Option::take) {
            Some(ctx) => ctx,
            None => panic!("checker: context {} is not at rest (it runs, or it is no context of this program)", id.0),
        }
    }

    fn put(&self, id: CtxId, ctx: Box<CheckContext>) {
        self.slots.borrow_mut()[id.0 as usize] = Some(ctx);
    }

    /// Runs `f` on a context while none runs: for code at program level.
    pub fn run<R>(&self, id: CtxId, f: impl FnOnce(&mut CheckContext) -> R) -> R {
        let mut ctx = self.take(id);
        let result = f(&mut ctx);
        self.put(id, ctx);
        result
    }

    /// TypeScript `program.get(path)`
    pub fn by_path(&self, path: &str) -> Option<CtxId> {
        self.paths.borrow().get(path).copied()
    }

    /// TypeScript `[...program]`, as it is now
    pub fn path_list(&self) -> Vec<(Str, CtxId)> {
        self.paths.borrow().iter().map(|(k, v)| (k.clone(), *v)).collect()
    }
}

// === Main Entry Point ===

/// Type check a module and return concrete types for all AST nodes.
/// This is the single type checking phase that:
/// 1. Infers types for all expressions
/// 2. Validates type compatibility
/// 3. Concretizes comptime types to concrete runtime types
pub fn typecheck(module: &Rc<ast::Module>, options: Option<&TypecheckOptions>) -> TypeCheckResult {
    let table = ContextTable::new();
    let mut ctx = context_for(options, &table);
    ctx.check_module(module);
    let id = ctx.id;
    table.put(id, Box::new(ctx));
    check_module_size(&table, &[SizedModule { ctx: id, module: module.clone(), entry: true }]);
    let mut ctx = table.take(id);
    let finalized = finalize(&mut ctx, module);
    result_of(*ctx, finalized)
}

/// A place in a module that adds `n` to one of the counts its wasm module is
/// held to (moduleSizeUses), with what to say of it
#[derive(Clone, Debug)]
pub struct ModuleSizeUse {
    pub at: Offset,
    pub n: f64,
    pub shown: Option<String>,
    pub host: Option<f64>,
}

/// What `moduleSizeUses` gives: TypeScript
/// `Record<'globals' | 'imports' | 'exports', ModuleSizeUse[]>`
#[derive(Clone, Debug, Default)]
pub struct ModuleSizeUses {
    pub globals: Vec<ModuleSizeUse>,
    pub imports: Vec<ModuleSizeUse>,
    pub exports: Vec<ModuleSizeUse>,
}

// The wasm module of a program has at most 1000000 globals, 100000 imports
// and 100000 exports (MAX_MODULE_GLOBALS ..., the limits of the WebAssembly
// JS API). Going over is one error for each, where the count goes over, in
// the order the modules were checked.
// The advice where host references take a count over its limit: they have no
// memory to go to.
pub(crate) const HOLD_FEWER: &str = "a host reference is held only in registers, never in memory: hold fewer at once";
// An enum's value is held whole in registers wherever it is used: a load, a
// store and a match take all of it, so a large payload goes behind a pointer.
pub(crate) const ENUM_HELD_WHOLE: &str = "an enum is held whole in registers wherever its value is used (a load, a store, a match): keep a large payload behind a pointer (a field *[N]T, not [N]T)";

/// A module of the program with its context, for `check_module_size`
pub(crate) struct SizedModule {
    pub ctx: CtxId,
    pub module: Rc<ast::Module>,
    pub entry: bool,
}

pub(crate) fn check_module_size(table: &ContextTable, modules: &[SizedModule]) {
    let counted: Vec<(CtxId, ModuleSizeUses)> =
        modules.iter().map(|m| (m.ctx, table.run(m.ctx, |ctx| ctx.module_size_uses(&m.module, m.entry)))).collect();
    let fix = "share a large value through memory, behind a pointer";
    let limits: [(fn(&ModuleSizeUses) -> &Vec<ModuleSizeUse>, f64, String, &str); 3] = [
        (
            |u| &u.globals,
            MAX_MODULE_GLOBALS,
            format!("the program has more than {} wasm globals", js_number(MAX_MODULE_GLOBALS)),
            "keep a large value in memory, as data",
        ),
        (|u| &u.imports, MAX_MODULE_IMPORTS, format!("the program imports more than {} wasm functions and globals", js_number(MAX_MODULE_IMPORTS)), fix),
        (
            |u| &u.exports,
            MAX_MODULE_EXPORTS,
            format!("the program exports more than {} wasm functions, globals and memories", js_number(MAX_MODULE_EXPORTS)),
            fix,
        ),
    ];
    for (of, most, said, limit_fix) in &limits {
        let mut total = 0.0_f64;
        let mut host = 0.0_f64;
        'uses: for (ctx, uses) in &counted {
            let mut sorted: Vec<&ModuleSizeUse> = of(uses).iter().collect();
            // Array.prototype.sort is stable
            sorted.sort_by(|a, b| a.at.cmp(&b.at));
            for use_ in sorted {
                total = (total + use_.n).min(MAX_SAFE_INTEGER);
                host = (host + use_.host.unwrap_or(0.0)).min(MAX_SAFE_INTEGER);
                if total <= *most {
                    continue;
                }
                // What host references alone take over the limit cannot go to memory.
                let fix = if total - host <= *most { HOLD_FEWER } else { limit_fix };
                let here = match &use_.shown {
                    Some(shown) if !shown.is_empty() => format!(" (here {shown})"),
                    _ => String::new(),
                };
                let message = format!("{said}, the most a wasm module has{here} \u{2014} {fix}");
                table.run(*ctx, |c| c.error(use_.at, &message, None));
                break 'uses;
            }
        }
    }
}

/// A new context, running (not at rest in the table): the caller puts it to
/// rest (`table.put`) when it is done with it.
pub(crate) fn context_for(options: Option<&TypecheckOptions>, table: &Rc<ContextTable>) -> CheckContext {
    let opts = options.cloned().unwrap_or_default();
    let opts = TypecheckOptions { default_int: Some(opts.default_int()), default_float: Some(opts.default_float()), ..opts };
    let mut ctx = CheckContext::new(table);
    ctx.source = opts.source.clone();
    ctx.source_ascii = ctx.source.as_ref().is_some_and(|s| s.is_ascii());
    ctx.file_path = opts.file_path.clone();
    ctx.module_exports = opts.module_exports.clone();
    ctx.options = opts;
    ctx
}

/// What `finalize` works out anew each time: the parts of a result that are
/// no tables of the context. TypeScript's result shares the context's tables,
/// so what is done to them after a finalize shows in it; here the result is
/// made of the tables when the check is over (`result_of`).
pub(crate) struct Finalized {
    pub partial: bool,
    pub warnings: Vec<TypeError>,
    pub field_names: IndexMap<Offset, Vec<FieldName>>,
    pub instances: Vec<InstanceInfo>,
    pub instance_hidden: IndexMap<Str, Rc<CaptureSets>>,
    pub tag: String,
}

// What a checked module is, as codegen and the editor read it. In a program
// of several modules a module can be finalized again after another module's
// code asked it for more instances of its generics: what it does to the
// tables is done again to the same effect, and the warnings are worked out
// afresh each time.
pub(crate) fn finalize(ctx: &mut CheckContext, module: &ast::Module) -> Finalized {
    let opts = ctx.options.clone();
    ctx.settle_unseen();
    // A type a finalize made is concrete, and making it again gives the same:
    // a module finalized after each module that adds instances to it would
    // otherwise make all of its types again each time.
    let table = ctx.table.clone();
    // The expressions of a module share most of their types (every use of a
    // variable has the variable's): a type is made concrete once in a
    // finalize, and the expressions that had one type have one again.
    let made_of: RefCell<TyMap<Ty>> = RefCell::new(TyMap::new());
    let scratch: RefCell<TyMap<Ty>> = RefCell::new(TyMap::new());
    let concrete = |ty: &Ty| -> Ty {
        if table.concretized.borrow().contains(ty) {
            return ty.clone();
        }
        if let Some(made) = made_of.borrow().get(ty) {
            return made.clone();
        }
        let made = concretize_type_in(ty, &opts, &mut scratch.borrow_mut());
        table.concretized.borrow_mut().insert(&made);
        made_of.borrow_mut().insert(ty, made.clone());
        made
    };
    // Concretize all comptime types to concrete types (single source of truth)
    for ty in ctx.types.values_mut() {
        *ty = concrete(ty);
    }
    for ty in ctx.expr_types.values_mut() {
        *ty = concrete(ty);
    }
    // Symbols derive their types from the concretized types map
    for (name, sym) in ctx.module_scope.entries() {
        if matches!(&*sym, Symbol::Generic(_) | Symbol::TypeFunc(_)) {
            continue;
        }
        let Some(ty) = sym.ty() else { continue };
        // Function symbols already have correct FuncRT from resolveSignature;
        // the types map at their definition offset may hold a non-func type
        // (e.g. a return type or parameter type), so skip the map lookup.
        if matches!(&*sym, Symbol::Func(_)) {
            sym.set_ty(concrete(&ty));
            continue;
        }
        if let Some(&def_offset) = ctx.symbol_def_offsets.get(&name) {
            let from_map = ctx.types.get(&type_key(def_offset, "IdentPattern")).or_else(|| ctx.types.get(&type_key(def_offset, "Field")));
            if let Some(from_map) = from_map {
                sym.set_ty(from_map.clone());
                continue;
            }
        }
        sym.set_ty(concretize_type(&ty, &opts));
    }
    // Warn on unused symbols (dead code)
    let mut warnings = ctx.warnings.clone();
    let mut exported_names: HashSet<Str> = HashSet::default();
    for decl in &module.decls {
        if let ast::Declaration::Export(decl) = decl {
            match &decl.item {
                ast::ExportItem::Func(item) => {
                    if let Some(ident) = item.ident.as_ref().filter(|i| !i.is_empty()) {
                        exported_names.insert(ctx.func_names.get(&FuncLike::Func(item.clone())).unwrap_or(ident).clone());
                    }
                }
                ast::ExportItem::Global(item) => {
                    if let ast::Pattern::Ident(p) = &item.pattern {
                        exported_names.insert(p.name.clone());
                    }
                }
                ast::ExportItem::Memory(_) => {
                    exported_names.insert(Str::from("memory"));
                }
                ast::ExportItem::TypeFunc(_) => {}
            }
        }
    }
    for (name, &def_offset) in &ctx.symbol_def_offsets {
        if exported_names.contains(name) || ctx.called_from_instances.contains_key(name) {
            continue;
        }
        let unused = ctx.references.get(&def_offset).is_some_and(|refs| refs.iter().all(|at| ctx.imported_again.contains(at)));
        if unused {
            let sym = ctx.module_scope.get(name);
            if sym.is_some_and(|sym| matches!(&*sym, Symbol::Func(_) | Symbol::Generic(_) | Symbol::Def { .. } | Symbol::Global { .. })) {
                warnings.push(TypeError::new(def_offset, format!("'{}' is never used", declared_name(name)), None));
            }
        }
    }

    for call in ctx.nested_calls.values_mut() {
        call.returns = call.returns.iter().map(&concrete).collect();
    }
    // A nested function nothing calls or gives (N20). In a generic's body the
    // first instance stands for the generic, as it does for the editor.
    for nested in ctx.nested_funcs.values() {
        nested.ty.set(concrete(&nested.ty.get()));
        for v in nested.captures().iter().chain(nested.writes()) {
            v.ty.set(concrete(&v.ty.get()));
        }
        if nested.decl.span.start >= INSTANCE_STRIDE {
            let index = (nested.decl.span.start / INSTANCE_STRIDE) as usize - 1;
            if !ctx.instances.get(index).is_some_and(|inst| inst.first) {
                continue;
            }
        }
        let def = ctx.local_defs.get(&nested.sym).copied();
        let refs = def.and_then(|def| ctx.references.get(&def));
        // One refused its name (N7) cannot be called: that error says enough
        if let (Some(def), Some(refs)) = (def, refs) {
            if refs.is_empty() && !nested.unbound.get() {
                warnings.push(TypeError::new(def, format!("'{}' is never used", nested.name), None));
            }
        }
    }

    // A module that imports a generic type, checked on its own, cannot tell
    // what is wrong with it: its errors would be about types it could not
    // know. It says so once instead.
    let partial = ctx.types_from_elsewhere.is_some();
    if let Some(at) = ctx.types_from_elsewhere {
        warnings.insert(0, TypeError::new(at, "imported generic types are resolved only when the program is checked", None));
    }
    Finalized {
        partial,
        warnings,
        field_names: ctx.field_names(),
        instances: ctx.instances.iter().map(instance_info).collect(),
        instance_hidden: ctx.instances.iter().filter(|i| !i.hidden.captures.is_empty()).map(|i| (i.name.clone(), i.hidden.clone())).collect(),
        tag: ctx.module_tag(),
    }
}

/// The result of a context whose check is over, with what its last finalize
/// worked out: the tables are the context's own, as they are in TypeScript.
pub(crate) fn result_of(ctx: CheckContext, finalized: Finalized) -> TypeCheckResult {
    let symbols = ctx.module_scope.symbols.borrow().clone();
    TypeCheckResult {
        partial: finalized.partial,
        types: ctx.types,
        expr_types: ctx.expr_types,
        coercions: ctx.coercions,
        constants: ctx.constants,
        symbols,
        errors: if finalized.partial { Vec::new() } else { ctx.errors },
        warnings: finalized.warnings,
        references: ctx.references,
        symbol_refs: ctx.symbol_refs,
        symbol_def_offsets: ctx.symbol_def_offsets,
        field_names: finalized.field_names,
        literals: ctx.pending_literals,
        instances: finalized.instances,
        applications: ctx.applications,
        calls: ctx.calls,
        field_order: ctx.field_order,
        func_names: ctx.func_names,
        unproven: ctx.unproven,
        addressed: ctx.addressed,
        fills: ctx.fills,
        variants: ctx.variants,
        payloads: ctx.payloads,
        pattern_variants: ctx.pattern_variants,
        pattern_enums: ctx.pattern_enums,
        left_out: ctx.declared_second,
        externs: ctx.externs,
        called_from_instances: ctx.called_from_instances,
        tag: finalized.tag,
        nested: ctx.nested_funcs,
        nested_of: ctx.nested_of,
        var_frames: ctx.var_frames,
        nested_calls: ctx.nested_calls,
        instance_hidden: finalized.instance_hidden,
        taken_over: ctx.taken_over,
        unseen: ctx.unseen,
        func_syms: ctx.func_syms,
        refused_own: ctx.refused_own,
        file_names: ctx.file_names,
    }
}

/// @deprecated Use typecheck() instead
pub fn check(module: &Rc<ast::Module>, options: Option<&TypecheckOptions>) -> TypeCheckResult {
    typecheck(module, options)
}

// TypeScript takes the module's result; all it reads of it is the symbols
// and the names of the functions, which are the context's.
fn get_exported_symbols(module: &ast::Module, symbols: &Scope, func_names: &NodeMap<FuncLike, Str>) -> IndexMap<Str, Sym> {
    let mut exports: IndexMap<Str, Sym> = IndexMap::default();
    for decl in &module.decls {
        let ast::Declaration::Export(decl) = decl else { continue };
        // Where an export name is used twice, which is an error of this module,
        // the first keeps it: an importer is not told of a second mistake.
        if exports.contains_key(&decl.name) {
            continue;
        }
        match &decl.item {
            ast::ExportItem::Func(item) => {
                let Some(ident) = item.ident.as_ref().filter(|i| !i.is_empty()) else { continue };
                let sym = symbols.get(func_names.get(&FuncLike::Func(item.clone())).unwrap_or(ident));
                // A generic is exported as itself, and only where its name is its own.
                if let Some(sym) = sym {
                    let own = matches!(&*sym, Symbol::Generic(g) if Rc::ptr_eq(&g.decl, item));
                    if !is_generic_decl(item) || own {
                        exports.insert(decl.name.clone(), sym);
                    }
                }
            }
            ast::ExportItem::TypeFunc(item) => {
                if let Some(sym) = symbols.get(&item.ident) {
                    if matches!(&*sym, Symbol::TypeFunc(t) if Rc::ptr_eq(&t.decl, item)) {
                        exports.insert(decl.name.clone(), sym);
                    }
                }
            }
            ast::ExportItem::Global(item) => {
                if let ast::Pattern::Ident(p) = &item.pattern {
                    if let Some(sym) = symbols.get(&p.name) {
                        exports.insert(decl.name.clone(), sym);
                    }
                }
            }
            ast::ExportItem::Memory(_) => {}
        }
    }
    exports
}

pub struct ProgramCheckResult {
    pub results: IndexMap<Str, TypeCheckResult>,
    pub errors: Vec<TypeError>,
}

/// A module of a program as it is given to `typecheck_program`: TypeScript
/// `{ module: AST.Module; source?: string }`
#[derive(Clone)]
pub struct LoadedModule {
    pub module: Rc<ast::Module>,
    pub source: Option<Rc<str>>,
}

struct Checked {
    path: Str,
    ctx: CtxId,
    module: Rc<ast::Module>,
}

// What typecheckProgram's closures share
struct ProgramCheck<'a> {
    modules: &'a indexmap::IndexMap<Str, LoadedModule>,
    options: Option<&'a TypecheckOptions>,
    table: Rc<ContextTable>,
    finalized: IndexMap<Str, Finalized>,
    module_exports: ModuleExports,
    visited: HashSet<Str>,
    checked: Vec<Checked>,
    settled: HashMap<CtxId, usize>,
    file_names: Rc<IndexMap<Str, Str>>,
    program_rank: IndexMap<Str, usize>,
    tags: IndexMap<Str, String>,
    tags_given: IndexMap<String, usize>,
}

impl ProgramCheck<'_> {
    // Checks the instances asked for and not yet checked, in every module,
    // and then tells the modules that asked for them of their errors. Gives
    // the modules that had any: nothing else of a module changes.
    fn drain(&mut self) -> HashSet<CtxId> {
        let mut grown = HashSet::default();
        let mut more = true;
        while more {
            more = false;
            for c in &self.checked {
                if !self.table.run(c.ctx, |ctx| ctx.drain_late()) {
                    continue;
                }
                grown.insert(c.ctx);
                more = true;
            }
        }
        for c in &self.checked {
            self.table.run(c.ctx, |ctx| ctx.report_to_requesters());
        }
        grown
    }

    // An instance that calls an instance that depends on its site depends on
    // it too: another module asking for it would call the first module's
    // functions through it. Only instances made since the last time can: an
    // older one's body, and so what it calls, was settled then.
    fn settle_sites(&mut self) {
        let mut fresh: Vec<Inst> = Vec::new();
        for c in &self.checked {
            let from = self.settled.get(&c.ctx).copied().unwrap_or(0);
            self.table.run(c.ctx, |ctx| fresh.extend(ctx.instances.iter().skip(from).cloned()));
        }
        let mut more = true;
        while more {
            more = false;
            for inst in &fresh {
                if inst.used_site.get() || !inst.requests().iter().any(|r| r.used_site.get()) {
                    continue;
                }
                inst.used_site.set(true);
                more = true;
            }
        }
        for c in &self.checked {
            let n = self.table.run(c.ctx, |ctx| ctx.instances.len());
            self.settled.insert(c.ctx, n);
        }
    }

    fn give_tag(&mut self, path: &str) {
        let tag = file_tag(Some(path));
        let n = self.tags_given.get(&tag).copied().unwrap_or(0) + 1;
        self.tags_given.insert(tag.clone(), n);
        self.tags.insert(Str::from(path), if n == 1 { tag } else { format!("{tag}~{n}") });
    }

    fn visit_decls(&mut self, path: &str, decls: &[ast::Declaration]) {
        for decl in decls {
            match decl {
                ast::Declaration::Import(decl) if is_source_import(&decl.module) => {
                    let dep_path = resolve_module_path(&decl.module, path);
                    self.visit(&dep_path);
                }
                ast::Declaration::Test(decl) if self.include_tests() => self.visit_items(path, &decl.children),
                _ => {}
            }
        }
    }

    fn visit_items(&mut self, path: &str, items: &[ast::TestItem]) {
        for item in items {
            match item {
                ast::TestItem::Import(decl) if is_source_import(&decl.module) => {
                    let dep_path = resolve_module_path(&decl.module, path);
                    self.visit(&dep_path);
                }
                ast::TestItem::Test(decl) if self.include_tests() => self.visit_items(path, &decl.children),
                _ => {}
            }
        }
    }

    fn include_tests(&self) -> bool {
        self.options.and_then(|o| o.include_tests) != Some(false)
    }

    fn visit(&mut self, path: &str) {
        if self.visited.contains(path) {
            return;
        }
        self.visited.insert(Str::from(path));
        let Some(loaded) = self.modules.get(path).cloned() else { return };

        self.visit_decls(path, &loaded.module.decls);

        // Each module's own text, which messages quote (see textOf)
        let options = TypecheckOptions {
            file_path: Some(Str::from(path)),
            module_exports: Some(self.module_exports.clone()),
            source: loaded.source.clone(),
            ..self.options.cloned().unwrap_or_default()
        };
        let mut ctx = context_for(Some(&options), &self.table);
        let id = ctx.id;
        ctx.program = Some(self.table.clone());
        ctx.file_names = Some(self.file_names.clone());
        if !self.tags.contains_key(path) {
            self.give_tag(path);
        }
        ctx.tag = self.tags[path].clone();
        ctx.in_program = self.program_rank.contains_key(path);
        self.table.paths.borrow_mut().insert(Str::from(path), id);
        {
            let _span = crate::prof::span("check", path);
            ctx.check_module(&loaded.module);
        }
        // A program has one memory, declared in one module at most: the
        // modules are checked in order, each after those it imports.
        let memory = self.checked.iter().find_map(|earlier| self.table.run(earlier.ctx, |c| c.memory_at).map(|at| (earlier.ctx, earlier.path.clone(), at)));
        if let (Some((memory_ctx, memory_path, at)), Some(memory_at)) = (memory, ctx.memory_at) {
            let file = ctx.shown_file(&memory_path);
            let first = self.table.run(memory_ctx, |m| m.first_declared(at, Some(&file)));
            ctx.error(memory_at, &format!("{MEMORY_TWICE}{first}"), None);
        }
        self.table.put(id, Box::new(ctx));
        self.checked.push(Checked { path: Str::from(path), ctx: id, module: loaded.module.clone() });
        let grown = {
            let _span = crate::prof::span("instances", path);
            self.drain()
        };
        self.settle_sites();
        let _span = crate::prof::span("finalize", path);
        for i in 0..self.checked.len() {
            let earlier = &self.checked[i];
            if earlier.ctx != id && grown.contains(&earlier.ctx) {
                let finalized = self.table.run(earlier.ctx, |c| finalize(c, &earlier.module));
                self.finalized.insert(earlier.path.clone(), finalized);
            }
        }
        let (finalized, exports) = self.table.run(id, |c| {
            let finalized = finalize(c, &loaded.module);
            (finalized, get_exported_symbols(&loaded.module, &c.module_scope, &c.func_names))
        });
        self.finalized.insert(Str::from(path), finalized);
        self.module_exports.borrow_mut().insert(Str::from(path), Rc::new(exports));
    }
}

// Modules are checked one at a time, each module's dependencies before it.
// A module that imports a generic asks the module that declares it for an
// instance: the instance is a function of that module, already checked by
// then, and its body is checked there, as the owner's own instances are.
// So after each module the instances it asked for are checked wherever they
// belong, and so are the ones those ask for, until none is left; and a
// module that gained instances is finalized again, so that its result has
// them. The program's errors are taken from the results at the end, since
// an instance can bring an error to a module checked long before.
pub fn typecheck_program(modules: &indexmap::IndexMap<Str, LoadedModule>, entry_path: &str, options: Option<&TypecheckOptions>) -> ProgramCheckResult {
    // How messages name each module: by its file's name, or, where another
    // module of the program has a file of that name, by its path from the
    // entry's directory (x/lib.ents).
    let mut file_names: IndexMap<Str, Str> = IndexMap::default();
    let entry_dir = match entry_path.rfind(['\\', '/']) {
        Some(cut) => &entry_path[..cut],
        None => entry_path,
    };
    for path in modules.keys() {
        let twins = modules.keys().filter(|other| file_name(other) == file_name(path)).count();
        file_names.insert(path.clone(), if twins > 1 { Str::from(path_from(entry_dir, path)) } else { Str::from(file_name(path)) });
    }

    // The modules of the build without tests, in the order it checks them. A
    // test build numbers the files of one name, and lays out the instances
    // that several modules share, as that build does: a test's import, which
    // checks a module earlier, or a module only tests import, changes neither
    // (9.0). A module only tests import is numbered after them all.
    let program_order = modules_without_tests(modules, entry_path);
    let program_rank: IndexMap<Str, usize> = program_order.iter().enumerate().map(|(i, path)| (path.clone(), i)).collect();

    let mut program = ProgramCheck {
        modules,
        options,
        table: ContextTable::new(),
        finalized: IndexMap::default(),
        module_exports: Rc::new(RefCell::new(IndexMap::default())),
        visited: HashSet::default(),
        checked: Vec::new(),
        settled: HashMap::default(),
        file_names: Rc::new(file_names),
        program_rank,
        tags: IndexMap::default(),
        tags_given: IndexMap::default(),
    };
    for path in &program_order {
        program.give_tag(path);
    }

    program.visit(entry_path);
    place_shared(&program.table, &program.checked, &program.program_rank);
    let sized: Vec<SizedModule> =
        program.checked.iter().map(|c| SizedModule { ctx: c.ctx, module: c.module.clone(), entry: &*c.path == entry_path }).collect();
    check_module_size(&program.table, &sized);

    // The results, of the tables as the whole check left them (TypeScript's
    // results share them with the contexts all along).
    let mut results: IndexMap<Str, TypeCheckResult> = IndexMap::default();
    let table = program.table.clone();
    let contexts: HashMap<Str, CtxId> = program.checked.iter().map(|c| (c.path.clone(), c.ctx)).collect();
    for (path, finalized) in program.finalized {
        let ctx = table.take(contexts[&path]);
        results.insert(path, result_of(*ctx, finalized));
    }
    // The contexts hold the table and the table held them: let go of the rest.
    table.slots.borrow_mut().clear();
    table.spare.borrow_mut().clear();
    let errors = results.values().flat_map(|result| result.errors.iter().cloned()).collect();
    ProgramCheckResult { results, errors }
}

pub(crate) const MEMORY_TWICE: &str = "memory is already declared: a program has one memory declaration at most";

/// The modules of a build without tests, each after those it imports, in the
/// order the checker visits them (typecheckProgram): only the imports outside
/// test blocks are followed (7.1).
pub fn modules_without_tests(modules: &indexmap::IndexMap<Str, LoadedModule>, entry_path: &str) -> Vec<Str> {
    fn visit(modules: &indexmap::IndexMap<Str, LoadedModule>, path: &str, seen: &mut HashSet<Str>, order: &mut Vec<Str>) {
        if seen.contains(path) {
            return;
        }
        seen.insert(Str::from(path));
        let Some(loaded) = modules.get(path) else { return };
        for decl in &loaded.module.decls {
            if let ast::Declaration::Import(decl) = decl {
                if is_source_import(&decl.module) {
                    visit(modules, &resolve_module_path(&decl.module, path), seen, order);
                }
            }
        }
        order.push(Str::from(path));
    }
    let mut order = Vec::new();
    let mut seen = HashSet::default();
    visit(modules, entry_path, &mut seen, &mut order);
    order
}

// Where each instance that depends on its site is laid out (see
// placeInstanceLiterals): by the first module of the build without tests
// whose own code asks for it, directly or through the instances that ask for
// it. Which module asked first in a test build, a test or a module checked
// earlier for a test's import, changes nothing (9.0). The instances' data is
// then placed again in each module that has any.
fn place_shared(table: &ContextTable, checked: &[Checked], rank: &IndexMap<Str, usize>) {
    let mut all: Vec<Inst> = Vec::new();
    for c in checked {
        table.run(c.ctx, |ctx| all.extend(ctx.instances.iter().cloned()));
    }
    if !all.iter().any(|inst| inst.used_site.get()) {
        return;
    }
    let mut placed_at: InstMap<CtxId> = InstMap::new();
    // Number.MAX_SAFE_INTEGER for a module the build without tests has not
    let rank_of = |c: &Checked| -> f64 {
        let path = table.run(c.ctx, |ctx| ctx.file_path.clone()).unwrap_or_else(|| Str::from(""));
        rank.get(&path).map_or(MAX_SAFE_INTEGER, |&r| r as f64)
    };
    let mut ordered: Vec<&Checked> = checked.iter().collect();
    ordered.sort_by(|a, b| rank_of(a).total_cmp(&rank_of(b)));
    for c in ordered {
        if !table.run(c.ctx, |ctx| ctx.in_program) {
            continue;
        }
        let mut queue: Vec<Inst> = all.iter().filter(|inst| inst.askers.borrow().contains(&c.ctx)).cloned().collect();
        while let Some(inst) = queue.pop() {
            if placed_at.contains_key(&inst) {
                continue;
            }
            placed_at.insert(&inst, c.ctx);
            queue.extend(inst.requests());
        }
    }
    for inst in &all {
        inst.placed_at.set(placed_at.get(inst).copied());
    }
    for c in checked {
        table.run(c.ctx, |ctx| {
            if ctx.instances.iter().any(|inst| inst.used_site.get()) {
                ctx.place_again();
            }
        });
    }
}

/// A message of another module, told in this one: the place it says the
/// first declaration of a name is (see firstDeclared) is that module's,
/// `file` as this one names it (see shownFile).
/// TypeScript: `message.replace(/\(first declared at (\d+:\d+)\)/g,
/// "(first declared at ${file}:$1)")`
pub(crate) fn in_file(message: &str, file: Option<&str>) -> String {
    let Some(file) = file.filter(|f| !f.is_empty()) else { return message.to_string() };
    const OPEN: &str = "(first declared at ";
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(found) = rest.find(OPEN) {
        let after = &rest[found + OPEN.len()..];
        let line = after.bytes().take_while(u8::is_ascii_digit).count();
        let column = if after.as_bytes().get(line) == Some(&b':') { after[line + 1..].bytes().take_while(u8::is_ascii_digit).count() } else { 0 };
        let matched = line > 0 && column > 0 && after.as_bytes().get(line + 1 + column) == Some(&b')');
        out.push_str(&rest[..found + OPEN.len()]);
        if matched {
            out.push_str(file);
            out.push(':');
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// A path's last part, the name of the file
pub(crate) fn file_name(path: &str) -> &str {
    match path.rfind(['\\', '/']) {
        Some(cut) => &path[cut + 1..],
        None => path,
    }
}

/// The path of a file from a directory, both absolute: x/lib.ents from the
/// directory that holds x, ../lib.ents from one beside it.
pub(crate) fn path_from(dir: &str, path: &str) -> String {
    let from: Vec<&str> = dir.split(['\\', '/']).collect();
    let to: Vec<&str> = path.split(['\\', '/']).collect();
    let mut same = 0;
    while same < from.len() && same + 1 < to.len() && from[same] == to[same] {
        same += 1;
    }
    let mut parts: Vec<&str> = from[same..].iter().map(|_| "..").collect();
    parts.extend(&to[same..]);
    parts.join("/")
}

/// line:column of an offset in a source, both from 1. The offset and the
/// column count UTF-16 code units, as everywhere.
pub(crate) fn line_and_column(source: &str, offset: Offset) -> String {
    let cut = crate::utils::byte_offset(source, offset);
    let before = &source[..cut];
    let line = before.matches('\n').count() + 1;
    // offset - before.lastIndexOf('\n'), which is -1 where there is none
    let column = match before.rfind('\n') {
        Some(newline) => crate::utils::utf16_len(before) - crate::utils::utf16_offset(source, newline),
        None => crate::utils::utf16_len(before) + 1,
    };
    format!("{line}:{column}")
}

/// A module's file name as a name: what is left of its path without the
/// directories and the .ents, with anything but letters, digits and _ as _.
pub(crate) fn file_tag(path: Option<&str>) -> String {
    let name = file_name(path.unwrap_or(""));
    let name = name.strip_suffix(".ents").unwrap_or(name);
    let mut tag = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            tag.push(c);
        } else {
            // One _ for each UTF-16 code unit, as the regular expression has it
            for _ in 0..c.len_utf16() {
                tag.push('_');
            }
        }
    }
    tag
}

// === Paths of source imports (loader.ts) ===
// The loader is not ported yet; these two are its, and move there with it.

/// loader.ts `isSourceImport`
pub fn is_source_import(module_path: &str) -> bool {
    module_path.starts_with("./") || module_path.starts_with("../") || module_path.starts_with('/')
}

/// loader.ts `resolveModulePath`: `resolve(dirname(fromFile), importPath)`,
/// with `.ents` added where it is not there. POSIX paths; a path that is not
/// absolute stays relative (there is no working directory here).
pub fn resolve_module_path(import_path: &str, from_file: &str) -> String {
    let dir = match from_file.rfind('/') {
        Some(0) => "/",
        Some(cut) => &from_file[..cut],
        None => ".",
    };
    let joined = if import_path.starts_with('/') { import_path.to_string() } else { format!("{dir}/{import_path}") };
    let mut resolved = normalize_path(&joined);
    if !resolved.ends_with(".ents") {
        resolved.push_str(".ents");
    }
    resolved
}

/// `path.posix.normalize`, without a trailing slash (as `resolve` gives)
pub(crate) fn normalize_path(path: &str) -> String {
    let absolute = path.starts_with('/');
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
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

// === Concretization ===

/// Concretize a single type, replacing comptime types with concrete defaults.
pub fn concretize_type(t: &Ty, options: &TypecheckOptions) -> Ty {
    concretize_type_in(t, options, &mut TyMap::new())
}

// concretizeType, with a table to work in that is left empty: finalize makes
// thousands of types concrete, each with a table of its own in TypeScript.
fn concretize_type_in(t: &Ty, options: &TypecheckOptions, made: &mut TyMap<Ty>) -> Ty {
    let result = concretize_type_with(t, options, made);
    made.clear();
    result
}

fn concretize_type_with(t: &Ty, options: &TypecheckOptions, made: &mut TyMap<Ty>) -> Ty {
    // A type that is made of no other and is no comptime one is itself
    if !matches!(
        &**t,
        ResolvedType::ComptimeInt(_)
            | ResolvedType::ComptimeFloat(_)
            | ResolvedType::ComptimeList(_)
            | ResolvedType::Tuple(_)
            | ResolvedType::Slice(_)
            | ResolvedType::Array(_)
            | ResolvedType::Pointer(_)
            | ResolvedType::Func(_)
            | ResolvedType::Named(_)
            | ResolvedType::ForwardRef(_)
    ) {
        return t.clone();
    }
    concretize_parts(t, options, made, &mut TySet::new())
}

// concretizeType, once for each part of a type: a part that the type holds in
// several places is made once, so a type that names a type many times is
// made in a time of its own size (see typeParts). `open` holds the types
// being made, outermost first.
fn concretize_parts(t: &Ty, opts: &TypecheckOptions, made: &mut TyMap<Ty>, open: &mut TySet) -> Ty {
    if let Some(known) = made.get(t) {
        return known.clone();
    }
    let result = concretize_once(t, opts, made, open);
    made.insert(t, result.clone());
    result
}

// What a name, or a reference to a type declared further down, stands for:
// the type it names, as unwrap() has it, except where that is a type being
// made. A type that refers to itself comes round to itself through a forward
// reference, and is concrete where it does: that reference is kept.
fn through_names(t: &Ty, open: &TySet) -> Ty {
    let mut t = t.clone();
    loop {
        let next = match &*t {
            ResolvedType::Named(n) => n.ty.clone(),
            ResolvedType::ForwardRef(r) => match r.target() {
                Some(target) if !open.contains(&unwrap(&target)) => target,
                _ => return t,
            },
            _ => return t,
        };
        t = next;
    }
}

// A reference to a type declared further down, behind a pointer or a slice,
// is concrete as it is: it names a declared type, and it is where a type can
// refer to itself. Going on into it would walk every type it leads to.
fn behind_pointer(t: &Ty) -> bool {
    matches!(&*unwrap_to_cut(t), ResolvedType::ForwardRef(_))
}

fn concretize_once(t: &Ty, opts: &TypecheckOptions, made: &mut TyMap<Ty>, open: &mut TySet) -> Ty {
    let u = through_names(t, open);
    if matches!(&*u, ResolvedType::ForwardRef(_)) {
        return u;
    }
    open.insert(&u);
    let result = concretize_kind(&u, opts, made, open);
    open.remove(&u);
    result
}

fn concretize_kind(u: &Ty, opts: &TypecheckOptions, made: &mut TyMap<Ty>, open: &mut TySet) -> Ty {
    match &**u {
        ResolvedType::ComptimeInt(c) => {
            // The default the checker gives a variable (CheckContext.concretize):
            // an i32 if the value fits one, or else an i64, which also holds the
            // bits of a 64-bit pattern past it (18446744073709551615 is its -1).
            let val = &c.value;
            let pow = |bits: u32| BigInt::from(1) << bits;
            if *val >= -pow(31) && *val < pow(31) {
                return primitive(opts.default_int(), None);
            }
            if *val >= -pow(63) && *val < pow(64) {
                return primitive(PrimitiveName::I64, None);
            }
            // Auto-size to smallest power-of-two type that fits
            let wide = [
                (128, PrimitiveName::I128, PrimitiveName::U128),
                (256, PrimitiveName::I256, PrimitiveName::U256),
                (512, PrimitiveName::I512, PrimitiveName::U512),
            ];
            for (bits, signed, unsigned) in wide {
                if *val >= -pow(bits - 1) && *val < pow(bits) {
                    return primitive(if *val < BigInt::from(0) { signed } else { unsigned }, None);
                }
            }
            primitive(opts.default_int(), None)
        }

        ResolvedType::ComptimeFloat(_) => primitive(opts.default_float(), None),

        ResolvedType::ComptimeList(list) => {
            // Comptime lists become *[_]T with concretized element type (pointer to inferred-size array)
            let elem_type = match list.elements.first() {
                Some(first) => concretize_parts(first, opts, made, open),
                None => primitive(opts.default_int(), None),
            };
            pointer(array(elem_type, Some(vec![ArraySize::Inferred])), None, None, None)
        }

        ResolvedType::Tuple(t) => tuple(t.fields.iter().map(|f| f.with_type(concretize_parts(&f.ty, opts, made, open))).collect()),

        ResolvedType::Slice(s) => {
            if behind_pointer(&s.element) {
                u.clone()
            } else {
                slice(concretize_parts(&s.element, opts, made, open), s.mutable, s.optional)
            }
        }

        ResolvedType::Array(a) => {
            // Concretize element type
            let elem_type = concretize_parts(&a.element, opts, made, open);
            // Comptime arrays [_]T stay as [_]T after concretization
            array(elem_type, a.sizes.clone())
        }

        ResolvedType::Pointer(p) => {
            if behind_pointer(&p.pointee) {
                u.clone()
            } else {
                pointer(concretize_parts(&p.pointee, opts, made, open), p.boundary, p.mutable, p.optional)
            }
        }

        ResolvedType::Func(f) => func(
            f.params.iter().map(|p| p.with_type(concretize_parts(&p.ty, opts, made, open))).collect(),
            f.returns.iter().map(|r| r.with_type(concretize_parts(&r.ty, opts, made, open))).collect(),
        ),

        ResolvedType::Named(n) => named(&n.name, concretize_parts(&n.ty, opts, made, open)),

        _ => u.clone(),
    }
}

/// Check if a type is fully concrete (no comptime types).
pub fn is_concrete_type(t: &Ty) -> bool {
    let u = unwrap_to_cut(t);

    match &*u {
        ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_) | ResolvedType::ComptimeList(_) => false,

        ResolvedType::Tuple(t) => t.fields.iter().all(|f| is_concrete_type(&f.ty)),

        ResolvedType::Array(a) => is_concrete_type(&a.element),

        ResolvedType::Slice(s) => is_concrete_type(&s.element),

        ResolvedType::Pointer(p) => is_concrete_type(&p.pointee),

        ResolvedType::Func(f) => f.params.iter().all(|p| is_concrete_type(&p.ty)) && f.returns.iter().all(|r| is_concrete_type(&r.ty)),

        ResolvedType::Named(n) => is_concrete_type(&n.ty),

        _ => true,
    }
}


// === What the methods take and give ===
// The small types TypeScript writes in place in a signature.

/// `{ at: number; message: string }` (`defNamedFields`)
#[derive(Clone, Debug)]
pub struct Said {
    pub at: Offset,
    pub message: String,
}

/// `{ sym?: Symbol; where: string }` (`defNamedField`)
pub struct DefNamedField {
    pub sym: Option<Sym>,
    pub where_: String,
}

/// `number | 'inferred'` (`getLiteralSize`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LiteralSize {
    Fixed(f64),
    Inferred,
}

/// `{ name: string; scope: Scope; vars: Set<string> }`: the group a test is
/// nested in (`checkTestDecl`)
pub struct TestGroup {
    pub name: Str,
    pub scope: Scope,
    pub vars: IndexSet<Str>,
}

/// `AST.FuncBody | readonly AST.Statement[]` (`seenInItsBlock`)
#[derive(Clone, Copy)]
pub enum BodyOrStmts<'a> {
    Body(&'a FuncBody),
    Stmts(&'a [ast::Statement]),
}

/// `readonly AST.Statement[] | AST.Expr` (`checkSize`)
#[derive(Clone, Copy)]
pub enum StmtsOrExpr<'a> {
    Stmts(&'a [ast::Statement]),
    Expr(&'a Expr),
}

/// `{ call: AST.CallExpr | AST.TupleExpr; callee: ResolvedType | undefined }`
/// (`compiledCall`)
pub struct CompiledCall {
    pub call: LoweredCall,
    pub callee: Option<Ty>,
}

/// `'float' | 'integer' | 'numeric'` (`builtinOperandType`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OperandKind {
    Float,
    Integer,
    Numeric,
}

impl OperandKind {
    pub fn as_str(self) -> &'static str {
        match self {
            OperandKind::Float => "float",
            OperandKind::Integer => "integer",
            OperandKind::Numeric => "numeric",
        }
    }
}

/// `{ type: ResolvedType; odd?: ResolvedType }` (`commonType`)
pub struct CommonType {
    pub ty: Ty,
    pub odd: Option<Ty>,
}

/// `AST.IfExpr | AST.ElifBranch`: an arm of an if chain (`ifLetArm`)
#[derive(Clone)]
pub enum IfArm {
    If(P<ast::IfExpr>),
    Elif(P<ast::ElifBranch>),
}

impl IfArm {
    pub fn id(&self) -> NodeId {
        match self {
            IfArm::If(n) => n.id,
            IfArm::Elif(n) => n.id,
        }
    }
    pub fn span(&self) -> Span {
        match self {
            IfArm::If(n) => n.span,
            IfArm::Elif(n) => n.span,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            IfArm::If(_) => "IfExpr",
            IfArm::Elif(_) => "ElifBranch",
        }
    }
    pub fn pattern(&self) -> Option<&ast::MatchPattern> {
        match self {
            IfArm::If(n) => n.pattern.as_ref(),
            IfArm::Elif(n) => n.pattern.as_ref(),
        }
    }
    pub fn condition(&self) -> &Expr {
        match self {
            IfArm::If(n) => &n.condition,
            IfArm::Elif(n) => &n.condition,
        }
    }
    pub fn then_branch(&self) -> &FuncBody {
        match self {
            IfArm::If(n) => &n.then_branch,
            IfArm::Elif(n) => &n.then_branch,
        }
    }
}

/// `{ index: number | null; bindings: Binding[] | null; unknown?: true }`
/// (`variantPattern`)
pub struct VariantPattern {
    pub index: Option<usize>,
    pub bindings: Option<Vec<free::Binding>>,
    pub unknown: bool,
}

/// `ResolvedType | bigint`: an argument of a generic type (`typeFuncArgs`)
#[derive(Clone)]
pub enum TypeFuncArg {
    Type(Ty),
    Value(BigInt),
}

/// `{ param: AST.Field; arg: AST.Expr; index: number }`: an argument of a
/// call of a generic with the parameter it is for (`inferTypeArgs`)
#[derive(Clone)]
pub struct ArgPair {
    pub param: P<ast::Field>,
    pub arg: Expr,
    pub index: usize,
}

/// `{ ctx: CheckContext; name: string }` (`originOf`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub ctx: CtxId,
    pub name: Str,
}

/// `CaptureSets & { named: Map<number, number[]>; hidden: Set<number> }`
/// (`captureSets`): by the id of a captured variable
#[derive(Clone, Default)]
pub struct NamedCaptureSets {
    pub captures: Vec<Var>,
    pub writes: Vec<Var>,
    pub named: IndexMap<u32, Vec<Offset>>,
    pub hidden: IndexSet<u32>,
}

/// `{ expr: AST.Expr; indexedType: ArrayRT; ptrType: ResolvedType }`
/// (`extractDataLiteral`)
pub struct DataLiteral {
    pub expr: Expr,
    pub indexed_type: Ty,
    pub ptr_type: Ty,
}

// === Check Context ===

/// An application of one of this module's generic types whose body is being
/// resolved (`applyStack`): how it is shown, and the uses it was required from
pub struct Applying {
    pub shown: Str,
    pub from: Vec<UseIn>,
}

/// A place in a module: TypeScript `{ offset: number; in: CheckContext }`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseIn {
    pub offset: Offset,
    pub in_: CtxId,
}

/// TypeScript `{ offset: number; message: string }` (`applyError`)
#[derive(Clone, Debug)]
pub struct ApplyError {
    pub offset: Offset,
    pub message: String,
}

/// An entry of `hostChecks`
pub struct HostCheck {
    pub ty: Ty,
    pub at: Offset,
    pub doing: Str,
    pub applying: Option<Rc<Applying>>,
}

/// An entry of `framedChecks`
pub struct FramedCheck {
    pub element: Ty,
    pub at: Offset,
}

/// `namedTail`
#[derive(Clone)]
pub struct NamedTail {
    pub expr: Expr,
    pub results: Ty,
}

/// An entry of `namedNothing`
#[derive(Clone, Debug)]
pub struct NamedNothing {
    pub at: Offset,
    pub name: Str,
}

/// An entry of `testFuncNames`
#[derive(Clone, Debug)]
pub struct TestFuncName {
    pub name: Str,
    pub shown: Str,
}

/// An entry of `guessedCalls`
#[derive(Clone)]
pub struct GuessedCall {
    pub generic: P<ast::FuncDecl>,
    pub def: Offset,
    pub use_: Offset,
}

/// An entry of `importedFuncs`
#[derive(Clone, Debug)]
pub struct ImportedFunc {
    pub key: Str,
    pub at: Offset,
}

/// An entry of `payloadChecks`: `ty` is the enum
pub struct PayloadCheck {
    pub decl: P<ast::EnumDecl>,
    pub ty: Ty,
}

/// An entry of `variables`
#[derive(Clone)]
pub struct Variable {
    pub name: Str,
    pub ty: Ty,
    pub of: Option<ParamOrReturn>,
}

/// An entry of `asked`
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    pub at: Offset,
    pub told: bool,
}

/// An entry of `errorsIn`: the instance an error is in, and the message as
/// it was reported
#[derive(Clone)]
pub struct ErrorIn {
    pub inst: Inst,
    pub message: String,
}

/// The checker of one module. Every field of the TypeScript class, under its
/// name in snake_case, with the line it is declared at; the comments are
/// there.
#[derive(Default)]
pub struct CheckContext {
    /// This context's name in `table`
    pub id: CtxId,
    /// The contexts of the program, this one among them (see the module docs)
    pub table: Rc<ContextTable>,

    // checker.ts:1261
    pub source: Option<Rc<str>>,
    /// The source is ASCII: an offset into it (UTF-16 code units) is a byte's
    pub source_ascii: bool,
    // checker.ts:1262
    pub types: IndexMap<String, Ty>,
    pub expr_types: IndexMap<NodeId, Ty>,
    pub coercions: IndexMap<NodeId, Ty>,
    pub constants: IndexMap<NodeId, ComptimeValue>,
    // checker.ts:1270  WeakMap<AST.IdentExpr, Symbol>
    pub read_as: HashMap<NodeId, Sym>,
    // checker.ts:1272  WeakSet<AST.IdentExpr>
    pub(crate) callees: HashSet<NodeId>,
    // checker.ts:1276  WeakSet<object>: declarations, by node
    pub declared_second: IndexSet<NodeId>,
    // checker.ts:1279
    pub(crate) variant_names: IndexMap<Str, Str>,
    // checker.ts:1282
    pub(crate) left_out_variants: IndexSet<Str>,
    // checker.ts:1284
    pub(crate) enum_variants: IndexMap<Str, Vec<Str>>,
    // checker.ts:1287  Map<AST.Expr, number>
    pub variants: IndexMap<NodeId, usize>,
    // checker.ts:1290  Map<AST.CallExpr, AST.TupleExpr>
    pub payloads: IndexMap<NodeId, P<ast::TupleExpr>>,
    // checker.ts:1292
    pub pattern_variants: NodeMap<ast::MatchPattern, usize>,
    // checker.ts:1294
    pub pattern_enums: IndexMap<Offset, Ty>,
    // checker.ts:1297  Set<AST.Expr>
    pub statement_exprs: IndexSet<NodeId>,
    // checker.ts:1300  Map<AST.Expr, ResolvedType>
    pub branch_constants: IndexMap<NodeId, Ty>,
    // checker.ts:1308  Set<Declaration>: by node
    pub declared: IndexSet<NodeId>,
    // checker.ts:1309
    pub look_declared: Vec<NodeId>,
    // checker.ts:1313  Set<AST.IndexExpr>
    pub unproven: IndexSet<NodeId>,
    // checker.ts:1314
    pub look_unproven: Vec<NodeId>,
    // checker.ts:1318  Set<AST.Expr>
    pub addressed: IndexSet<NodeId>,
    // checker.ts:1320  WeakSet<AST.CastExpr>
    pub under_address: HashSet<NodeId>,
    // checker.ts:1322  Set<AST.SliceExpr>
    pub fills: IndexSet<NodeId>,
    // checker.ts:1325
    pub writing_to: Option<P<ast::IndexExpr>>,
    // checker.ts:1326
    pub errors: Vec<TypeError>,
    pub warnings: Vec<TypeError>,
    // checker.ts:1328
    pub module_scope: Scope,
    pub current_scope: Scope,
    pub inside_if_let_condition: bool,
    // checker.ts:1334
    pub run_time_argument: usize,
    pub current_return_type: Option<Ty>,
    // checker.ts:1338
    pub results_in_order: Option<Ty>,
    // checker.ts:1341
    pub named_tail: Option<NamedTail>,
    // checker.ts:1345
    pub loop_depth: usize,
    pub defer_loop_depth: Option<usize>,
    // checker.ts:1349
    pub type_cache: IndexMap<Str, Ty>,
    // checker.ts:1352
    pub pending_type_names: IndexSet<Str>,
    // checker.ts:1355
    pub(crate) type_uses_before: IndexMap<Str, Vec<Offset>>,
    // checker.ts:1358  Map<string, ForwardRefRT[]>: each a forward reference
    pub forward_refs: IndexMap<Str, Vec<Ty>>,
    // checker.ts:1360
    pub type_declared_at: IndexMap<Str, Offset>,
    // checker.ts:1362
    pub too_large_types: IndexMap<Str, Ty>,
    // checker.ts:1365
    pub types_grew: bool,
    // checker.ts:1368
    pub type_bodies: IndexMap<Str, ast::Type>,
    // checker.ts:1371
    pub def_names: IndexSet<Str>,
    // checker.ts:1374
    pub(crate) value_names: IndexSet<Str>,
    // checker.ts:1376
    pub(crate) def_decls: IndexMap<Str, P<ast::DefDecl>>,
    // checker.ts:1377  Set<AST.DefDecl>
    pub(crate) collected_defs: IndexSet<NodeId>,
    // checker.ts:1380  defOffset → refOffsets
    pub references: IndexMap<Offset, Vec<Offset>>,
    // checker.ts:1381  usageOffset → defOffset
    pub symbol_refs: IndexMap<Offset, Offset>,
    // checker.ts:1382  name → defOffset
    pub symbol_def_offsets: IndexMap<Str, Offset>,
    // checker.ts:1387
    pub(crate) field_uses: IndexMap<Offset, FieldPlace>,
    pub(crate) field_decls: IndexMap<Offset, FieldPlace>,
    // checker.ts:1393
    pub called_from_instances: IndexMap<Str, Vec<InstanceCall>>,
    // checker.ts:1397
    pub types_from_elsewhere: Option<Offset>,
    // checker.ts:1399
    pub file_path: Option<Str>,
    pub module_exports: Option<ModuleExports>,
    // checker.ts:1403
    pub file_names: Option<Rc<IndexMap<Str, Str>>>,
    // checker.ts:1406
    pub memory_at: Option<Offset>,
    // checker.ts:1407  with the defaults filled in
    pub options: TypecheckOptions,
    // checker.ts:1411  the contexts of the program by path (`program.paths`),
    // None for a module checked alone. It is `table`, where there is one.
    pub program: Option<Rc<ContextTable>>,
    // checker.ts:1418
    pub externs: IndexMap<Str, Extern>,
    // checker.ts:1421
    pub pending_literals: Vec<PendingLiteral>,
    // checker.ts:1426
    pub instances: Vec<Inst>,
    pub instance_queue: Vec<Inst>,
    pub current_instance: Option<Inst>,
    // checker.ts:1429  Map<AST.CallExpr, AST.CallExpr | AST.TupleExpr>
    pub calls: IndexMap<NodeId, LoweredCall>,
    // checker.ts:1432  Map<AST.TupleExpr, number[]>
    pub field_order: IndexMap<NodeId, Vec<usize>>,
    // checker.ts:1435  Map<AST.FuncDecl, number>: a place in pendingLiterals
    pub literal_slots: NodeMap<P<ast::FuncDecl>, usize>,
    // checker.ts:1438
    pub errors_reported: usize,
    // checker.ts:1443  Map<Symbol, number>
    pub local_defs: SymMap<Offset>,
    // checker.ts:1447
    pub declared_at: SymMap<Offset>,
    // checker.ts:1451  WeakMap<Symbol, Symbol>
    pub clashed_with: SymMap<Sym>,
    // checker.ts:1455
    pub(crate) first_text: SymMap<String>,
    // checker.ts:1458
    pub var_frames: IndexMap<Offset, Str>,
    // checker.ts:1461
    pub(crate) var_at: IndexMap<Offset, Sym>,
    // checker.ts:1465
    pub(crate) frames: Vec<Rc<FuncFrame>>,
    pub(crate) var_info: SymMap<VarInfo>,
    pub(crate) var_by_id: IndexMap<u32, VarInfo>,
    // checker.ts:1468  Map<AST.FuncDecl, NestedFunc>
    pub nested_funcs: IndexMap<NodeId, Rc<NestedFunc>>,
    pub nested_of: NodeMap<FrameOwner, Vec<P<ast::FuncDecl>>>,
    // checker.ts:1470  Map<AST.CallExpr, NestedCall>
    pub nested_calls: IndexMap<NodeId, NestedCall>,
    // checker.ts:1473  Map<AST.TestDecl, string>
    pub(crate) test_id_of: NodeMap<P<ast::TestDecl>, Str>,
    // checker.ts:1476
    pub test_only: IndexSet<Str>,
    // checker.ts:1479
    pub test_declared: SymSet,
    // checker.ts:1484
    pub(crate) declared_in_test: SymMap<P<ast::TestDecl>>,
    pub(crate) replaced_by_test: SymMap<Option<Sym>>,
    // checker.ts:1487
    pub taken_over: IndexMap<Offset, Sym>,
    // checker.ts:1489
    pub unseen: IndexSet<Offset>,
    // checker.ts:1493
    pub(crate) named_nothing: Vec<NamedNothing>,
    // checker.ts:1505
    pub func_syms: NodeMap<FuncLike, Sym>,
    // checker.ts:1507
    pub refused_own: NodeMap<FuncLike, Sym>,
    pub(crate) open_tests: Vec<P<ast::TestDecl>>,
    // checker.ts:1512
    pub test_func_names: SymMap<TestFuncName>,
    // checker.ts:1515
    pub(crate) test_origins: SymMap<Str>,
    // checker.ts:1517
    pub contested: IndexSet<Str>,
    // checker.ts:1520
    pub(crate) def_use_at: IndexMap<Offset, Offset>,
    // checker.ts:1523
    pub(crate) refused_defs: IndexMap<Offset, Offset>,
    // checker.ts:1526  WeakSet<AST.MatchExpr>
    pub(crate) exhaustive: free::Exhaustive,
    // checker.ts:1529  typefunc symbols
    pub type_funcs: Vec<Sym>,
    // checker.ts:1531
    pub applications: NodeMap<P<ast::TypeFuncDecl>, Vec<Application>>,
    pub apply_depth: usize,
    // checker.ts:1534
    pub apply_too_deep: bool,
    // checker.ts:1537
    pub apply_too_large: bool,
    // checker.ts:1546
    pub apply_made: IndexMap<Str, Option<Ty>>,
    // checker.ts:1549
    pub apply_failed: bool,
    // checker.ts:1553
    pub apply_stack: Vec<Rc<Applying>>,
    // checker.ts:1556
    pub apply_error: Option<ApplyError>,
    // checker.ts:1559
    pub resolving_type: bool,
    pub declaring_type: bool,
    // checker.ts:1564  Map<AST.CallExpr, Map<string, ResolvedType> | null>
    pub inferred: IndexMap<NodeId, Option<Rc<IndexMap<Str, Ty>>>>,
    // checker.ts:1569
    pub overloads: IndexMap<Str, Vec<Str>>,
    pub func_names: NodeMap<FuncLike, Str>,
    // checker.ts:1572  Set<AST.FuncDecl | AST.ImportFunc>
    pub repeated: IndexSet<NodeId>,
    // checker.ts:1575
    pub origins: IndexMap<Str, Str>,
    // checker.ts:1579  Map<AST.CallExpr, string | null>
    pub picked: IndexMap<NodeId, Option<Str>>,
    pub method_calls: IndexMap<NodeId, MethodCall>,
    // checker.ts:1585  Map<AST.CallExpr, ResolvedType>
    pub settled: IndexMap<NodeId, Ty>,
    pub failed: IndexMap<NodeId, Ty>,
    // checker.ts:1589  Map<AST.CallExpr, AST.Expr>
    pub receivers: IndexMap<NodeId, Expr>,
    pub refused: IndexSet<NodeId>,
    // checker.ts:1595
    pub guessed_calls: Vec<GuessedCall>,
    pub made_in_instances: IndexSet<Str>,
    // checker.ts:1598
    pub first_uses: IndexSet<Offset>,
    // checker.ts:1600  WeakSet<Scope>
    pub look_scopes: ScopeSet,
    // checker.ts:1603
    pub looking: usize,
    pub attempting: usize,
    // checker.ts:1611  null once the types are declared
    pub(crate) host_checks: Option<Vec<HostCheck>>,
    // checker.ts:1627
    pub(crate) framed_checks: Option<Vec<FramedCheck>>,
    // checker.ts:1675
    pub unplaced: Vec<P<ast::LiteralExpr>>,
    // checker.ts:1698
    pub literals_settled: usize,
    // checker.ts:2299
    pub(crate) top_level: IndexMap<Str, NameKind>,
    // checker.ts:2302
    pub(crate) global_origins: IndexMap<Str, Str>,
    // checker.ts:2308
    pub(crate) imported_funcs: IndexMap<Str, ImportedFunc>,
    // checker.ts:2312
    pub(crate) imported_globals: IndexMap<Str, Offset>,
    // checker.ts:2315
    pub(crate) imported_global_syms: SymSet,
    // checker.ts:2316  WeakMap<AST.ImportGlobal, Symbol>
    pub(crate) imported_global_at: HashMap<NodeId, Sym>,
    // checker.ts:2319
    pub imported_again: IndexSet<Offset>,
    // checker.ts:2723
    pub(crate) payload_checks: Vec<PayloadCheck>,
    // checker.ts:3454
    pub(crate) mut_literals: usize,
    // checker.ts:3457  WeakMap<AST.CoalesceExpr, ResolvedType>
    pub(crate) coalesce_targets: HashMap<NodeId, Ty>,
    // checker.ts:3462
    pub(crate) literal_mistakes: usize,
    // checker.ts:3839
    pub(crate) left_out_value: Option<BigInt>,
    // checker.ts:4964
    pub(crate) let_at: SymMap<Offset>,
    // checker.ts:5622
    pub(crate) unknown_in_types: IndexSet<Offset>,
    // checker.ts:5636
    pub(crate) pointee: Option<ast::Type>,
    // checker.ts:5670
    pub signature_names: Option<IndexMap<Str, SigName>>,
    // checker.ts:5781
    pub(crate) variables: Option<IndexMap<Offset, Variable>>,
    // checker.ts:9371  WeakMap<ResolvedType, ResolvedType>
    pub(crate) rows_of: TyMap<Ty>,
    // checker.ts:11724
    pub tag: String,
    // checker.ts:11727
    pub in_program: bool,
    // checker.ts:11984
    pub(crate) narrowings: Vec<IndexMap<Str, Ty>>,
    // checker.ts:12135  WeakSet<AST.FuncDecl>
    pub(crate) refused_nested: HashSet<NodeId>,
    // checker.ts:12519  WeakMap<TypeError, ..>: by the error's uid
    pub(crate) errors_in: HashMap<u32, ErrorIn>,
    // checker.ts:12523
    pub(crate) asked: InstMap<Asked>,
}

impl CheckContext {
    /// TypeScript `new CheckContext()`: a context of `table`, running.
    pub(crate) fn new(table: &Rc<ContextTable>) -> CheckContext {
        let module_scope = ScopeData::new(None);
        CheckContext {
            id: table.reserve(),
            table: table.clone(),
            current_scope: module_scope.clone(),
            module_scope,
            options: TypecheckOptions { default_int: Some(PrimitiveName::I32), default_float: Some(PrimitiveName::F64), ..TypecheckOptions::default() },
            host_checks: Some(Vec::new()),
            framed_checks: Some(Vec::new()),
            in_program: true,
            ..CheckContext::default()
        }
    }

    /// Runs `f` on the context `id` and gives what it gives: `f(self)` where
    /// that is this one, and otherwise this one rests in the table while the
    /// other runs, so that the other can come back to it. See the module docs.
    pub fn with_ctx<R>(&mut self, id: CtxId, f: impl FnOnce(&mut CheckContext) -> R) -> R {
        if id == self.id {
            return f(self);
        }
        let table = self.table.clone();
        let own = self.id;
        // This context changes places with a stand-in, and back
        let mut rest = table.spare.borrow_mut().pop().unwrap_or_default();
        std::mem::swap(self, &mut *rest);
        table.put(own, rest);
        let mut other = table.take(id);
        let result = f(&mut other);
        table.put(id, other);
        let mut rest = table.take(own);
        std::mem::swap(self, &mut *rest);
        table.spare.borrow_mut().push(rest);
        result
    }

    /// TypeScript `this.program?.get(path)`
    pub fn program_ctx(&self, path: &str) -> Option<CtxId> {
        self.program.as_ref().and_then(|p| p.by_path(path))
    }

    /// TypeScript `this.frame` (checker.ts:12073): the function being checked
    pub(crate) fn frame(&self) -> Option<Rc<FuncFrame>> {
        self.frames.last().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{comptime_int, field, forward_ref, type_equals, void};

    // The rules of the module docs as code: it only has to compile. The
    // imports are those of c1.rs ... c5.rs.
    mod rules {
        use crate::hash::IndexMap;

        use super::super::free::*;
        use super::super::*;
        use crate::ast::*;
        use crate::ast_any::AnyNode;
        use crate::types::*;

        #[allow(dead_code, clippy::too_many_arguments)]
        fn names(ctx: &mut CheckContext, a: &Type, b: &Expr, c: &Ty, d: &Scope, e: &Sym, f: &P<Field>, g: &Statement, q: &P<FuncDecl>, o: &Inst) -> Ty {
            let _ = (field(None, named("x", unwrap(c))), primitive(PrimitiveName::I32, None), tuple(vec![]), array(void(), None));
            let _: (Offset, NodeId, Str, Span) = (0, a.id(), Str::from(""), b.span());
            let _ = (AnyNode::from(g), AnyNode::from(f), d.get("x"), type_key(q.span.start, "Field"));
            // owner.resolveType(type), where the owner may be this context
            let owner = e.as_generic().map(|g| g.owner).unwrap_or(ctx.id);
            let t = ctx.with_ctx(owner, |o| o.resolve_type(a));
            // this.inBlock(stmts, () => this.checkStmts(stmts))
            ctx.in_block(&[], |c| c.check_stmts(&[], false));
            // matchType(.., (applied) => owner.expandTypeApply(applied))
            let mut expand = |applied: &P<TypeApply>| ctx.with_ctx(owner, |o| o.expand_type_apply(applied));
            let mut bound = IndexMap::default();
            match_type(a, &t, &[], &mut bound, true, Some(&mut expand), &[]);
            let copy = bind_types(q, &generic_params(q), &o.args, INSTANCE_STRIDE, false);
            let _ = with_ident(&copy, "f<u32>");
            if let Some(sym) = ctx.lookup("x") {
                sym.set_ty(t.clone());
            }
            ctx.error(b.span().start, &format!("no {}", type_to_string(&t)), None);
            if is_recovery(&t) {
                recovery()
            } else {
                t
            }
        }
    }

    #[test]
    fn recovery_is_one_type() {
        assert!(is_recovery(&recovery()));
        assert!(!is_recovery(&primitive(PrimitiveName::I32, None)));
        assert!(is_refused_type(Some(&recovery())));
        assert!(!is_refused_type(None));
    }

    #[test]
    fn keys_and_paths() {
        assert_eq!(type_key(12, "Binding"), "12:Binding");
        assert_eq!(file_name("/a/b/lib.ents"), "lib.ents");
        assert_eq!(file_name("a\\b"), "b");
        assert_eq!(path_from("/p", "/p/x/lib.ents"), "x/lib.ents");
        assert_eq!(path_from("/p/a", "/p/lib.ents"), "../lib.ents");
        assert_eq!(file_tag(Some("/a/my-lib.v2.ents")), "my_lib_v2");
        assert_eq!(file_tag(None), "");
        assert_eq!(line_and_column("ab\ncd", 4), "2:2");
        assert_eq!(line_and_column("abc", 2), "1:3");
        assert_eq!(in_file("x (first declared at 3:14) y", Some("lib.ents")), "x (first declared at lib.ents:3:14) y");
        assert_eq!(in_file("x (first declared at 3:14) y", None), "x (first declared at 3:14) y");
        assert_eq!(in_file("(first declared at here)", Some("f")), "(first declared at here)");
        assert!(is_source_import("./a") && is_source_import("../a") && is_source_import("/a") && !is_source_import("env"));
        assert_eq!(resolve_module_path("./lib", "/p/main.ents"), "/p/lib.ents");
        assert_eq!(resolve_module_path("../x/lib.ents", "/p/q/main.ents"), "/p/x/lib.ents");
        assert_eq!(resolve_module_path("/abs/lib", "/p/main.ents"), "/abs/lib.ents");
    }

    #[test]
    fn concretizes() {
        let opts = TypecheckOptions::default();
        let i = |v: i64| comptime_int(BigInt::from(v), false);
        let name = |t: &Ty| crate::types::type_to_string(t);
        assert_eq!(name(&concretize_type(&i(5), &opts)), "i32");
        assert_eq!(name(&concretize_type(&i(1 << 40), &opts)), "i64");
        assert_eq!(name(&concretize_type(&comptime_int(BigInt::from(1) << 64u32, false), &opts)), "u128");
        assert_eq!(name(&concretize_type(&comptime_int(-(BigInt::from(1) << 64u32), false), &opts)), "i128");
        assert_eq!(name(&concretize_type(&crate::types::comptime_float(1.5), &opts)), "f64");
        let t = tuple(vec![field(Some("a"), i(1)), field(None, void())]);
        let made = concretize_type(&t, &opts);
        assert!(is_concrete_type(&made) && !is_concrete_type(&t));
        assert!(type_equals(&made, &tuple(vec![field(Some("a"), primitive(PrimitiveName::I32, None)), field(None, void())])));
        // A type that refers to itself through a pointer is concrete as it is
        let node = forward_ref("Node");
        let body = tuple(vec![field(Some("next"), pointer(node.clone(), None, None, None))]);
        node.as_forward_ref().unwrap().set_target(body.clone());
        let made = concretize_type(&named("Node", body), &opts);
        assert!(is_concrete_type(&made));
        let opts64 = TypecheckOptions { default_int: Some(PrimitiveName::I64), default_float: Some(PrimitiveName::F32), ..TypecheckOptions::default() };
        assert_eq!(name(&concretize_type(&i(5), &opts64)), "i64");
    }

    #[test]
    fn contexts_call_each_other_and_back() {
        let table = ContextTable::new();
        let mut a = CheckContext::new(&table);
        let b = CheckContext::new(&table);
        let (a_id, b_id) = (a.id, b.id);
        table.put(b_id, Box::new(b));
        // a runs; it calls into b, which calls back into a, which calls b again
        let seen = a.with_ctx(b_id, |b| {
            b.errors_reported += 1;
            b.with_ctx(a_id, |a| {
                a.errors_reported += 10;
                a.with_ctx(b_id, |b| b.errors_reported += 100);
                a.with_ctx(a_id, |a| a.errors_reported)
            })
        });
        assert_eq!(seen, 10);
        assert_eq!(a.id, a_id);
        assert_eq!(a.errors_reported, 10);
        assert_eq!(a.with_ctx(b_id, |b| b.errors_reported), 101);
        table.put(a_id, Box::new(a));
        assert_eq!(table.run(a_id, |a| a.errors_reported), 10);
    }

    #[test]
    fn symbols_and_scopes() {
        let scope = ScopeData::new(None);
        let sym = Symbol::new_local(recovery(), None);
        scope.set("x", sym.clone());
        let inner = ScopeData::new_bindings(Some(&scope));
        assert!(inner.get("x").is_none() && inner.parent.as_ref().unwrap().has("x"));
        sym.set_ty(void());
        assert!(Rc::ptr_eq(&scope.get("x").unwrap().ty().unwrap(), &void()));
        let copy = sym.with_ty(recovery());
        assert!(!Rc::ptr_eq(&copy, &sym) && copy.kind() == "local");
        let mut defs: SymMap<Offset> = SymMap::new();
        defs.insert(&sym, 4);
        assert_eq!(defs.get(&sym), Some(&4));
        assert_eq!(defs.get(&copy), None);
        let mut set = SymSet::new();
        assert!(set.insert(&sym) && !set.insert(&sym) && set.contains(&sym) && !set.contains(&copy));
    }
}
