//! WebAssembly Text (WAT) code generator for Encantis: the port of
//! `packages/compiler/codegen.ts`. Generates S-expression format WAT from the
//! AST and a `TypeCheckResult`.
//!
//! # Layout
//!
//! | file     | codegen.ts lines | what                                                   |
//! |----------|------------------|--------------------------------------------------------|
//! | `mod.rs` | 1–285, and below | the context, every type, constant and regex of the file, the helpers on WAT text, the errors, the entry points |
//! | `g1.rs`  | 286–2094         | `expr_to_wat` … `member_of_stack_value`                |
//! | `g2.rs`  | 2095–3946        | `member_to_wat` … `body_to_wat`                        |
//! | `g3.rs`  | 3948–5764        | `func_to_wat_once` … `program_wat`                     |
//!
//! Ported for real in `mod.rs`, out of the ranges of the three files (do not
//! port them again): `scratch_id` (167), `type_to_wasm` … `flatten_type`
//! (177–282), `CONSTANT`/`CONSTANTS` (297, 300), `number_text` (427),
//! `float_text` (519), `limbs`/`limbs_equal`/`inline_wide_op` (648–656),
//! `try_split_multi_value` (658), `scratch_local` (684), `MAX_NESTED_TESTS`,
//! `MAX_NESTED_DEPTH`, `control_depth` (704), `MAX_NESTING`, `nesting_of`
//! (745), `decimal_float` (777), `NestingLimitError`, `check_nesting` (791),
//! `in_module` (801), `is_simple` … `writes_memory` (880–902),
//! `sets_local_of` (907), `commutes` (920), `at_offset` (947),
//! `split_multi_value` (1308), `STATEMENT` as `is_statement` (1333),
//! `lookup_expr_type` (1336), `value_type` (1356), `COMPARISON_OPS`,
//! `SHIFT_OPS` (1360), `PLAIN_READ` (1554), `func_to_wat` (3948),
//! `MEMORY_LIMIT`, `memory_holds` (4658), `MUL_HI_WAT` (5318),
//! `program_to_wat_with_tests` (5741), and the public `module_to_wat` and
//! `program_to_wat`, which run `g3::module_wat` and `g3::program_wat` (the
//! bodies of `moduleToWat` and `programToWat`).
//!
//! Every stub is `todo!("codegen.ts:<line> <name>")` under a comment
//! `// codegen.ts:<line>`. Port the body; do not change a signature, a type
//! or the context (if one is really wrong, say so in your report instead of
//! working around). The three files see each other's functions and
//! everything here through `use super::*`.
//!
//! # The context
//!
//! TypeScript's `CodegenContext` is one mutable object per function being
//! emitted (`funcToWatOnce` makes one), and one per module for what is
//! emitted at module level. It is never copied: `codegen.ts` has no
//! `{ ...ctx }`. So a context is passed as `ctx: &mut CodegenContext`, and
//! its fields are of three kinds (each says which on the struct):
//!
//! - **The checker's tables** (`types`, `expr_types`, `coercions`, `calls`,
//!   ...): read only, borrowed from the `TypeCheckResult` for `'a`. A lookup
//!   borrows the result, not the context: `ctx.expr_types.get(&expr.id())`
//!   can be held across a call that takes `ctx`.
//! - **What TypeScript shares between contexts by passing the same `Map`**
//!   (`symbols`, `name_map`, `program_globals`, `literal_refs`, `func_at`):
//!   an `Rc`, with a `RefCell` where codegen writes to it. `ctx.symbols` is
//!   `checkResult.symbols` in TypeScript, which codegen writes to
//!   (`funcToWatOnce`'s `extraSymbols`, `emitTestDecl`): here every context
//!   of a module shares the module's `SymbolTable` (see `ModuleCheck`).
//!   Rule, as in the checker: borrow, copy out what is needed (`Sym`, `Ty`
//!   and strings are cheap to clone), drop the borrow, then call on. Never
//!   hold `ctx.symbols.borrow()` or `ctx.name_map.borrow()` across a call
//!   that takes `ctx`; use `ctx.symbol(name)`, `ctx.wat_name(name)`.
//!   `funcToWatOnce` copies `extraSymbols` into `ctx.symbols`, and
//!   `emitTestDecl` gives `ctx.symbols` itself for it: where the two are one
//!   table (`Rc::ptr_eq`) there is nothing to copy, and copying would borrow
//!   it twice.
//! - **The function's own state** (`locals`, `params`, `scratch`,
//!   `claimed`, `declared`, `defer_frames`, ...): plain fields.
//!   `ctx.locals = new Map()` is an assignment. Clone what `ctx.locals.get`
//!   gives before calling on with `ctx`.
//!
//! A TypeScript field that is optional only because it is filled lazily
//! (`scratch`, `claimed`, `bindings`, `declared`, `deferFrames`,
//! `captureRegs`, `patternLocals`) is here from the start, empty: every read
//! of one takes "not there" and "empty" alike. `writesBack` is a `String`,
//! empty where TypeScript has `undefined` (it is only tested for truth).
//!
//! # `checkResult`
//!
//! Wherever TypeScript passes `checkResult: TypeCheckResult`, the port passes
//! `check: &ModuleCheck`: the result, with the tables codegen keeps for it in
//! `WeakMap`s (`funcsByPlaceCache`, `programGlobals`) and the module's
//! symbol table as codegen may write to it. `check.symbols` is that table,
//! **never** `check.result.symbols`; everything else of the result is read
//! through `check.result` (or through `Deref`: `check.nested`). An entry
//! point makes one `ModuleCheck` for each module, once
//! (`ModuleCheck::new`, `ProgramChecks::new`), and `checkResults` (the `Map`
//! of a program's results) is a `&ProgramChecks`, which also holds
//! `withoutTestsCache`. What codegen writes to a symbol table is put back
//! before the entry point returns, as in TypeScript, so the copy is not seen.
//!
//! # Errors
//!
//! - The entry points (`module_to_wat`, `program_to_wat`,
//!   `program_to_wat_with_tests`) and `func_to_wat` return
//!   `Result<_, CodegenError>`.
//! - `NestingLimitError`, the one error a caller catches, is a real `Err`,
//!   carried out with `?` by the few functions on its way: `check_nesting`,
//!   `func_to_wat`, `nested_to_wat`, `emit_test_decl`, the `unchecked` of a
//!   `HostEntry`, `route_host_entries`, `in_module`, `module_wat`,
//!   `program_wat`. No function that compiles an expression or a statement
//!   returns a `Result`.
//! - An `Error` thrown where a module is refused as a whole (`moduleToWat`'s
//!   two, `memoryHolds`, "Multiple memory declarations", a literal the data
//!   section cannot lay out) is `Err(CodegenError::Other(message))`.
//! - An `Error` thrown deep in an expression for something a program the
//!   checker accepts can still ask for (`operator '/' on u128 is not
//!   supported yet` at 677, `a range on a many-pointer needs an end` at 2377,
//!   `&items[i] on a slice expression: ...` at 2506, `global destructuring is
//!   not supported yet` at 5264, `Array length must be compile-time known` at
//!   2151 and 2196) is `refuse(message)`: the message is kept (the first one
//!   wins, as the first throw would), the function gives back something
//!   harmless (`String::new()`, `"(unreachable)".to_string()`) and codegen
//!   goes on; the entry point then returns `Err(CodegenError::Other(..))`
//!   instead of the WAT. No panic is caught anywhere: wasm32 aborts on one.
//! - Every other `throw new Error(...)` is an internal invariant (`Missing
//!   type for ...`, `Unknown identifier`, `Unhandled expression kind`):
//!   `panic!` with the TypeScript message.
//! - `try { splitMultiValue(..) } catch` is `try_split_multi_value(..)`,
//!   which gives `None`.
//!
//! # Signatures
//!
//! - Free functions, `pub(crate) fn name(.., ctx: &mut CodegenContext)`,
//!   parameters in TypeScript order. A default parameter is a plain
//!   parameter (pass the default); an optional one is an `Option`.
//! - Nodes: `&P<X>` for a struct node, `&Expr` / `&Statement` / `&FuncBody` /
//!   `&LValue` / `&Pattern` / `&Type` for the enums. `AST.IfExpr |
//!   AST.ElifBranch` is `&checker::IfArm`; `AST.FuncDecl | AST.TestDecl` is
//!   `&checker::FrameOwner`; `AST.ArrayExpr | AST.RepeatExpr` is
//!   `&ArrayOrRepeat`; `AST.LetStmt | AST.ForStmt` where only its identity is
//!   used is its `NodeId`; `node: unknown` is `&AnyNode`.
//! - Types: `&Ty` in, `Ty` out, also where TypeScript narrows (`RT.EnumRT`,
//!   `RT.TupleRT`, `RT.SliceRT`, `RT.ArrayRT`): the body takes it apart.
//! - WAT text: `&str` in, `String` out. A wasm type is `&str` in; the types
//!   `types::wasm_types` gives are `&'static str`.
//! - `number`: a source offset or a `uid` made from one is `Offset`; a count,
//!   an index, a variant's tag or a number of wasm values is `usize`; a
//!   byte offset or size in memory, and what a constant index or a repeat
//!   count evaluates to, is `f64` (it comes from `byte_size`, a `DataRef` or
//!   `Number(bigint)`): write one with `utils::js_number`. The data
//!   section's size is `u64`.
//! - A callback that compiles something gets the context as an argument
//!   (`&mut dyn FnMut(&mut CodegenContext) -> String`), since `ctx` is
//!   borrowed while the function it is given to runs. One that only works on
//!   text (`test_chain`'s `nested`, `use_twice`'s `widen`) does not. A
//!   closure TypeScript returns and calls later (`MemoryPlace.base`,
//!   `addressOnce`, `wideningOf`, `memberOf`'s `values`) is an `Rc<dyn Fn>` or
//!   a `Box<dyn FnMut>` that owns what it needs (clone the nodes).
//! - Node-keyed tables are keyed by `NodeId`. A node TypeScript makes up on
//!   the spot (`{ kind: 'IdentExpr', name, span }`, the `Block` of a test)
//!   is a new node with `ast::fresh_id()`: it is in no table, as in
//!   TypeScript.
//!
//! # For the porters
//!
//! - **An `if` with an empty else branch has no `(else)` at all.** wabt
//!   drops an empty `(else)`, the Rust `wat` assembler keeps it (an `else`
//!   opcode in the binary), and the output must assemble to wabt's bytes:
//!   wherever a template can write `(else ${x})` with `x` empty (or
//!   whitespace only), write nothing instead. Most templates already guard
//!   (`elseBody ? ` (else ${elseBody})` : ''`); `ifExprToWat`'s elif chain
//!   (`(else ${current})` at 2845) and `testChain`'s callers are the ones to
//!   look at.
//! - Regexes: `js_re!(r"...")` is the JavaScript regex of that source, made
//!   once (`js_regex` translates `\w`, `\d`, `\s`, `\b` and `.` to what
//!   JavaScript means by them, which the `regex` crate's Unicode classes are
//!   not). The crate has no lookaround and no backreferences: the one regex
//!   of the file with a lookahead is `STATEMENT`, which is `is_statement`.
//!   A regex made at run time (`useTwice`, `routeHostEntries`) is
//!   `js_regex(&format!(..))` with `regex::escape` for the name.
//! - Text: JavaScript indexes strings by UTF-16 unit. WAT's structure is
//!   ASCII, so scanning bytes for `(`, `)`, `"`, `;` and slicing at the
//!   places found is the same; `wat.slice(0, 80)` in a message is the one
//!   place that counts units of anything else.
//! - Numbers in text: `${n}` of a `number` is `js_number(n)` (`-0` prints as
//!   `0`: `number_text` and `float_text` are the ones that write `-0`); of a
//!   `bigint`, its `to_string()`. `BigInt.asIntN`/`asUintN` have no
//!   num-bigint twin: mask and re-sign.
//! - Order: a TypeScript `Map` or `Set` that is walked is an `IndexMap` /
//!   `IndexSet` here; `Array.prototype.sort` is stable (`sort_by`).
//! - The checker's free functions (`test_ids`, `tests_to_run`,
//!   `modules_without_tests`, `is_callable_name`, `addressed_literal`,
//!   `type_key`, `is_generic_decl`) may still be stubs: call them.
//!   `modules_without_tests` takes the checker's `LoadedModule`s:
//!   `checker_modules(modules)` makes them of the loader's.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

mod g1;
mod g2;
mod g3;

use std::cell::RefCell;
use crate::hash::{HashMap, HashSet};
use std::fmt;
use std::ops::Deref;
use std::rc::Rc;
use std::sync::LazyLock;

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;
use regex::Regex;

use crate::ast::{self, Expr, FuncBody, LValue, NodeId, Offset, Pattern, Statement, Str, Type, P};
use crate::ast_any::AnyNode;
use crate::checker::{
    self, tests_to_run, type_key, CapturedVar, ComptimeValue, FrameOwner, FuncLike, IfArm, InstanceInfo, LoweredCall, NestedCall, NodeMap, Sym, Symbol,
    TypeCheckResult, Var, INSTANCE_STRIDE,
};
use crate::data_pack::{DataRef, DataSectionBuilder};
use crate::loader::LoadedModule;
use crate::types::{self, enum_slots, unwrap, wasm_types, ResolvedField, ResolvedType, Ty};
use crate::utils::js_number;

pub(crate) use g1::*;
pub(crate) use g2::*;
pub(crate) use g3::*;

// === Shared tables ===

/// A module's symbol table as codegen reads and writes it: TypeScript's
/// `checkResult.symbols`, which is `ctx.symbols` of every context of the
/// module.
pub type SymbolTable = Rc<RefCell<IndexMap<Str, Sym>>>;

/// Multi-module: local function name → mangled WAT name. One map can be the
/// `nameMap` of several contexts (`emitTestDecl` gives its own on).
pub type NameMap = Rc<RefCell<IndexMap<String, String>>>;

/// Literal refs from data section (AST offset → DataRef), of one module
pub type LiteralRefs = Rc<IndexMap<Offset, DataRef>>;

/// The wasm globals of the globals of a program, by the name each global is
/// known by in the WAT (its module's prefix and its name): TypeScript's
/// `programGlobals.get(symbols)`. The modules of a program share one.
pub type GlobalNames = Rc<RefCell<IndexMap<String, Vec<String>>>>;

/// A new, empty name map
pub fn new_name_map() -> NameMap {
    Rc::new(RefCell::new(IndexMap::default()))
}

/// What TypeScript passes as `checkResult`: a module's check result, with
/// what codegen keeps for it (see the header). Cheap to clone: a clone is
/// the same module, sharing its tables.
#[derive(Clone)]
pub struct ModuleCheck<'a> {
    /// The checker's result. Its `symbols` are not read from here.
    pub result: &'a TypeCheckResult,
    /// `checkResult.symbols`, as codegen writes to it
    pub symbols: SymbolTable,
    /// Each function the module or a test declares or imports, by where the
    /// checker recorded its definition (`funcsByPlace(checkResult)`)
    pub func_at: Rc<HashMap<Offset, Sym>>,
    /// `programGlobals.get(checkResult.symbols)`: empty until `claim_globals`
    /// fills it
    pub globals: GlobalNames,
}

impl<'a> ModuleCheck<'a> {
    /// A module compiled on its own
    pub fn new(result: &'a TypeCheckResult) -> ModuleCheck<'a> {
        ModuleCheck::with_globals(result, Rc::new(RefCell::new(IndexMap::default())))
    }

    /// A module of a program, whose modules share `globals`
    pub fn with_globals(result: &'a TypeCheckResult, globals: GlobalNames) -> ModuleCheck<'a> {
        ModuleCheck { result, symbols: Rc::new(RefCell::new(result.symbols.clone())), func_at: Rc::new(funcs_by_place(result)), globals }
    }

    /// `checkResult.symbols.get(name)`
    pub fn symbol(&self, name: &str) -> Option<Sym> {
        self.symbols.borrow().get(name).cloned()
    }

    /// `checkResult.funcNames.get(decl) ?? decl.ident ?? 'anonymous'`
    pub fn func_name(&self, decl: &P<ast::FuncDecl>) -> Str {
        self.result.func_names.get_id(decl.id).cloned().or_else(|| decl.ident.clone()).unwrap_or_else(|| Str::from("anonymous"))
    }
}

impl Deref for ModuleCheck<'_> {
    type Target = TypeCheckResult;
    fn deref(&self) -> &TypeCheckResult {
        self.result
    }
}

/// What TypeScript passes as `checkResults`: the results of a program's
/// modules by path, in the order they were checked.
pub struct ProgramChecks<'a> {
    pub results: IndexMap<Str, ModuleCheck<'a>>,
    /// The wasm globals of all of them (`programGlobals`)
    pub globals: GlobalNames,
    /// `withoutTestsCache.get(checkResults)`: for each result, by its
    /// address, the instances a build without tests leaves out. Filled by
    /// `untested_instance_set`.
    pub(crate) without_tests: RefCell<Option<Rc<HashMap<*const TypeCheckResult, Rc<IndexSet<Str>>>>>>,
}

impl<'a> ProgramChecks<'a> {
    pub fn new(results: &'a IndexMap<Str, TypeCheckResult>) -> ProgramChecks<'a> {
        let globals: GlobalNames = Rc::new(RefCell::new(IndexMap::default()));
        ProgramChecks {
            results: results.iter().map(|(path, result)| (path.clone(), ModuleCheck::with_globals(result, globals.clone()))).collect(),
            globals,
            without_tests: RefCell::new(None),
        }
    }

    /// `new Map([['', checkResult]])`: a module compiled on its own
    pub fn single(check: &ModuleCheck<'a>) -> ProgramChecks<'a> {
        let mut results = IndexMap::default();
        results.insert(Str::from(""), check.clone());
        ProgramChecks { results, globals: check.globals.clone(), without_tests: RefCell::new(None) }
    }

    /// `checkResults.get(path)`
    pub fn get(&self, path: &str) -> Option<&ModuleCheck<'a>> {
        self.results.get(path)
    }
}

/// The loader's modules as `checker::modules_without_tests` takes them
pub fn checker_modules(modules: &indexmap::IndexMap<String, LoadedModule>) -> indexmap::IndexMap<Str, checker::LoadedModule> {
    modules.iter().map(|(path, loaded)| (Str::from(path.as_str()), checker::LoadedModule { module: loaded.module.clone(), source: Some(loaded.source.clone()) })).collect()
}

// === Context ===

/// A scratch local or a declared one: its name (without `$`) and wasm type
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalDecl {
    pub name: String,
    pub ty: String,
}

/// The deferred expressions of one open block; loop bodies are marked so
/// break and continue run exactly the blocks they leave.
#[derive(Clone, Default)]
pub struct DeferFrame {
    pub loop_: bool,
    pub defers: Vec<Expr>,
}

/// See the header for the three kinds of field: (c) the checker's, read
/// only; (s) shared between contexts; (f) the function's own.
pub struct CodegenContext<'a> {
    /// (c) Types of bindings and declarations from the checker ("offset:kind" keys)
    pub types: &'a IndexMap<String, Ty>,
    /// (c) Types of expressions from the checker, by AST node
    pub expr_types: &'a IndexMap<NodeId, Ty>,
    /// (c) Implicit widenings from the checker: expression → the wider type
    /// its value is used as
    pub coercions: &'a IndexMap<NodeId, Ty>,
    /// (c) The checker's value for each constant in a global's initializer
    pub constants: &'a IndexMap<NodeId, ComptimeValue>,
    /// (s) Symbol table from checker: the module's, see `ModuleCheck`
    pub symbols: SymbolTable,
    /// (f) Local variable names → WASM local names (handles flattening)
    pub locals: IndexMap<String, Vec<String>>,
    /// (f) Parameters (flattened)
    pub params: IndexMap<String, Vec<String>>,
    /// (s) Literal refs from data section (AST offset → DataRef)
    pub literal_refs: LiteralRefs,
    /// (f) Indentation level for formatting
    pub indent: usize,
    /// (s) Multi-module: local function name → mangled WAT name
    pub name_map: NameMap,
    /// (f) Track whether __mul_hi helper is needed
    pub needs_mul_hi: bool,
    /// (f) Named return locals for early return statements
    pub named_return_locals: Vec<String>,
    /// (f) Total data section size in bytes (for sizeof(data))
    pub data_section_size: Option<u64>,
    /// (f) When true, asserts call $__assert_fail with source offset
    pub test_mode: bool,
    /// (f) Deferred expressions per open block, innermost last
    pub defer_frames: Vec<DeferFrame>,
    /// (c) Calls the checker resolved to something else: the written call →
    /// what to compile in its place (see TypeCheckResult.calls)
    pub calls: &'a IndexMap<NodeId, LoweredCall>,
    /// (c) Which element of a tuple gives each field, where that is not the
    /// one at the field's place (see TypeCheckResult.field_order)
    pub field_order: &'a IndexMap<NodeId, Vec<usize>>,
    /// (c) The name a function that shares its name is known by (see
    /// TypeCheckResult.func_names)
    pub func_names: &'a NodeMap<FuncLike, Str>,
    /// (f) Scratch locals the current function's code asked for (see scratch_local)
    pub scratch: Vec<LocalDecl>,
    /// (f) The current function's wasm locals and params, each with the
    /// variable part it holds (see claim_locals)
    pub claimed: HashMap<String, String>,
    /// (f) The locals of the variable an `if let` binds, which is seen only
    /// in its then-branch (see with_binding): by the `IfExpr` or `ElifBranch`
    pub bindings: HashMap<NodeId, Vec<String>>,
    /// (f) The variables a `let` or a `for` declares, with their locals: from
    /// there on its names stand for them (see let_to_wat, for_to_wat)
    pub declared: HashMap<NodeId, Vec<(String, Vec<String>)>>,
    /// (c) Indexes that aren't known to be in range, read as an optional (see
    /// TypeCheckResult.unproven): checked, none when out of range
    pub unproven: &'a IndexSet<NodeId>,
    /// (c) Places in memory that stand for their address (see
    /// TypeCheckResult.addressed)
    pub addressed: &'a IndexSet<NodeId>,
    /// (c) Range assignments that fill (see TypeCheckResult.fills)
    pub fills: &'a IndexSet<NodeId>,
    /// (c) The calls that pass captured variables (see TypeCheckResult.nested_calls)
    pub nested_calls: &'a IndexMap<NodeId, NestedCall>,
    /// (f) The registers of the variables the function being emitted takes as
    /// captures, by variable (CapturedVar.id): a nested function's, and an
    /// instance's hidden ones (N21, N30)
    pub capture_regs: HashMap<u32, Vec<String>>,
    /// (f) What each exit of the function being emitted gives back after its
    /// own results: the registers of the variables it writes (N25). Empty
    /// for none.
    pub writes_back: String,
    /// (c) What each function declaration or import is
    /// (TypeCheckResult.func_syms), and (s) the function a call outside an
    /// instance calls, by where the checker recorded the callee's
    /// definition: by name, the last function a test declares or imports
    /// under a name has it (#74)
    pub func_syms: &'a NodeMap<FuncLike, Sym>,
    pub func_at: Rc<HashMap<Offset, Sym>>,
    /// (c)
    pub symbol_refs: &'a IndexMap<Offset, Offset>,
    /// (c) The variant each variant value and constructor is, its payload,
    /// and the variant each variant pattern names (see
    /// TypeCheckResult.variants, payloads and pattern_variants)
    pub variants: &'a IndexMap<NodeId, usize>,
    pub payloads: &'a IndexMap<NodeId, P<ast::TupleExpr>>,
    pub pattern_variants: &'a NodeMap<ast::MatchPattern, usize>,
    /// (f) The locals of each name a variant pattern binds, by where it is
    /// written (see collect_locals)
    pub pattern_locals: HashMap<Offset, Vec<String>>,
    /// (f) Set while a function whose code, as written first, nests more than
    /// MAX_NESTED_DEPTH deep is written again: each chain of tests then takes
    /// the form that nests less (see test_chain, func_to_wat)
    pub shallow: bool,
    /// (s) TypeScript `programGlobals.get(ctx.symbols)` (see global_names)
    pub program_globals: GlobalNames,
}

impl CodegenContext<'_> {
    /// `ctx.symbols.get(name)`, the borrow dropped
    pub fn symbol(&self, name: &str) -> Option<Sym> {
        self.symbols.borrow().get(name).cloned()
    }

    /// `ctx.nameMap.get(name)`, the borrow dropped
    pub fn mapped(&self, name: &str) -> Option<String> {
        self.name_map.borrow().get(name).cloned()
    }

    /// `ctx.nameMap.get(name) ?? name`
    pub fn wat_name(&self, name: &str) -> String {
        self.mapped(name).unwrap_or_else(|| name.to_string())
    }

    /// `ctx.locals.get(name) ?? ctx.params.get(name)`, cloned
    pub fn registers(&self, name: &str) -> Option<Vec<String>> {
        self.locals.get(name).or_else(|| self.params.get(name)).cloned()
    }
}

// codegen.ts:120
/// `name_map`: `None` for a new, empty one.
pub fn create_context<'a>(check: &ModuleCheck<'a>, literal_refs: &LiteralRefs, name_map: Option<&NameMap>, data_section_size: Option<u64>) -> CodegenContext<'a> {
    let result = check.result;
    CodegenContext {
        types: &result.types,
        expr_types: &result.expr_types,
        coercions: &result.coercions,
        constants: &result.constants,
        symbols: check.symbols.clone(),
        locals: IndexMap::default(),
        params: IndexMap::default(),
        literal_refs: literal_refs.clone(),
        indent: 0,
        name_map: name_map.cloned().unwrap_or_else(new_name_map),
        needs_mul_hi: false,
        named_return_locals: Vec::new(),
        data_section_size,
        test_mode: false,
        defer_frames: Vec::new(),
        calls: &result.calls,
        field_order: &result.field_order,
        func_names: &result.func_names,
        scratch: Vec::new(),
        claimed: HashMap::default(),
        bindings: HashMap::default(),
        declared: HashMap::default(),
        unproven: &result.unproven,
        addressed: &result.addressed,
        fills: &result.fills,
        nested_calls: &result.nested_calls,
        capture_regs: HashMap::default(),
        writes_back: String::new(),
        func_syms: &result.func_syms,
        func_at: check.func_at.clone(),
        symbol_refs: &result.symbol_refs,
        variants: &result.variants,
        payloads: &result.payloads,
        pattern_variants: &result.pattern_variants,
        pattern_locals: HashMap::default(),
        shallow: false,
        program_globals: check.globals.clone(),
    }
}

// codegen.ts:153
// Each function the module or a test declares or imports, by where the
// checker recorded its definition (see CodegenContext.func_at). TypeScript
// keeps it in a WeakMap by result: here a `ModuleCheck` is made with it.
fn funcs_by_place(check_result: &TypeCheckResult) -> HashMap<Offset, Sym> {
    check_result.func_syms.iter().map(|(decl, sym)| (decl.span().start, sym.clone())).collect()
}

// codegen.ts:167
// A scratch local or label is named after the place in the source that needs
// it. In an instance that is the place in the generic, not the offset of the
// instance's private copy, which depends on how many instances were asked for
// before it: the text of a function must not change with unrelated code.
// Within one function the two are equally unique.
pub(crate) fn scratch_id(offset: Offset) -> Offset {
    offset % INSTANCE_STRIDE
}

// === Type Mapping ===

// codegen.ts:177
/// Convert a resolved type to WASM type string(s).
/// Primitives map to i32/i64/f32/f64.
/// Tuples flatten to multiple values.
/// Comptime types should have been concretized before calling this.
pub fn type_to_wasm(t: &Ty) -> Vec<&'static str> {
    wasm_types(t)
}

// codegen.ts:186
// The value a wasm type starts as: zero, or the null reference.
pub fn zero_of(wasm_type: &str) -> String {
    if wasm_type == "externref" {
        "(ref.null extern)".to_string()
    } else {
        format!("({wasm_type}.const 0)")
    }
}

// codegen.ts:196
// Which of the wasm values of a type (in typeToWasm's order) hold a plain
// host reference. The module never makes a null one, so only a value the host
// gives (an exported function's parameter, an imported function's result, an
// imported global) can be null against its type; each is checked where it
// comes in. A later backend can hold a plain one as a (ref extern), which the
// engine checks instead.
pub fn non_null_slots(t: &Ty) -> Vec<bool> {
    let u = unwrap(t);
    match &*u {
        ResolvedType::Host(h) => vec![!h.optional],
        ResolvedType::Tuple(tuple) => tuple.fields.iter().flat_map(|f| non_null_slots(&f.ty)).collect(),
        ResolvedType::Array(a) if a.value_length().is_some() => {
            let element = non_null_slots(&a.element);
            let count = a.value_length().unwrap_or(0.0) as usize;
            let mut slots = Vec::with_capacity(element.len() * count);
            for _ in 0..count {
                slots.extend_from_slice(&element);
            }
            slots
        }
        _ => type_to_wasm(t).iter().map(|_| false).collect(),
    }
}

// codegen.ts:207
// A trap where the host broke its promise: a null for a plain host reference
pub(crate) fn null_trap(value: &str) -> String {
    format!("(if (ref.is_null {value}) (then (unreachable)))")
}

// codegen.ts:211
/// Get the single WASM type for a resolved type.
/// For multi-value types (tuples), returns the first type.
pub(crate) fn type_to_wasm_single(t: &Ty) -> &'static str {
    match type_to_wasm(t).first() {
        Some(first) => first,
        None => panic!("Expected non-void type"),
    }
}

/// One wasm value of a flattened type: `flatten_type`'s `{ suffix, wasmType }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatPart {
    pub suffix: String,
    pub wasm_type: &'static str,
}

// codegen.ts:225
/// Flatten a type to WASM types with field suffixes.
/// For slices: ['ptr', 'len']
/// For tuples: field names or indices
/// Returns pairs of [suffix, wasmType]
pub(crate) fn flatten_type(t: &Ty) -> Vec<FlatPart> {
    let u = unwrap(t);
    let part = |suffix: String, wasm_type: &'static str| FlatPart { suffix, wasm_type };

    match &*u {
        // Slices have ptr and len fields
        ResolvedType::Slice(_) => vec![part("ptr".to_string(), "i32"), part("len".to_string(), "i32")],

        ResolvedType::Array(a) => {
            if let Some(n) = a.value_length() {
                let nested = flatten_type(&a.element);
                let mut out = Vec::new();
                for i in 0..(n as usize) {
                    if nested.len() == 1 && nested[0].suffix.is_empty() {
                        out.push(part(i.to_string(), nested[0].wasm_type));
                    } else {
                        out.extend(nested.iter().map(|f| part(format!("{}_{}", i, f.suffix), f.wasm_type)));
                    }
                }
                return out;
            }
            vec![part(String::new(), "i32")]
        }

        // Flatten all fields
        ResolvedType::Tuple(tuple) => {
            let mut out = Vec::new();
            for (i, f) in tuple.fields.iter().enumerate() {
                let field_suffix = f.name.as_ref().map_or_else(|| i.to_string(), |name| name.to_string());
                let nested = flatten_type(&f.ty);
                if nested.len() == 1 && nested[0].suffix.is_empty() {
                    out.push(part(field_suffix, nested[0].wasm_type));
                } else {
                    out.extend(nested.iter().map(|n| part(if n.suffix.is_empty() { field_suffix.clone() } else { format!("{}_{}", field_suffix, n.suffix) }, n.wasm_type)));
                }
            }
            out
        }

        ResolvedType::Enum(e) => {
            // Its tag, then its slots by number; one of unit variants only is its
            // tag alone, named as the variable is.
            let slots = enum_slots(e);
            if slots.is_empty() {
                return vec![part(String::new(), "i32")];
            }
            let mut out = vec![part("tag".to_string(), "i32")];
            out.extend(slots.iter().enumerate().map(|(i, wt)| part(i.to_string(), wt)));
            out
        }

        _ => {
            let types = type_to_wasm(t);
            if types.len() == 1 {
                return vec![part(String::new(), types[0])];
            }
            types.iter().enumerate().map(|(i, wt)| part(i.to_string(), wt)).collect()
        }
    }
}

// === Regexes ===

/// The JavaScript regex of this source, as a regex of the `regex` crate that
/// matches the same text: `\w`, `\d` and `\b` are ASCII's, `\s` is
/// JavaScript's white space, `.` is anything but a line end, and a `[`
/// inside a class is itself. Panics on a lookaround (the crate has none:
/// write the test by hand, as `is_statement` does).
pub(crate) fn js_regex_source(source: &str) -> String {
    const SPACE: &str = r"\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
    const WORD: &str = "0-9A-Za-z_";
    const DIGIT: &str = "0-9";
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut in_class = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '\\' => {
                let Some(&escaped) = chars.get(i) else { panic!("a regex ends in a backslash: {source}") };
                i += 1;
                let class = match escaped {
                    'w' | 'W' => Some(WORD),
                    'd' | 'D' => Some(DIGIT),
                    's' | 'S' => Some(SPACE),
                    _ => None,
                };
                match (escaped, class) {
                    (_, Some(class)) if escaped.is_ascii_uppercase() => out.push_str(&format!("[^{class}]")),
                    (_, Some(class)) if in_class => out.push_str(class),
                    (_, Some(class)) => out.push_str(&format!("[{class}]")),
                    ('b', _) if in_class => out.push_str(r"\x08"),
                    ('b', _) => out.push_str(r"(?-u:\b)"),
                    ('B', _) => panic!("\\B has no twin in the regex crate: {source}"),
                    ('0', _) => out.push_str(r"\x00"),
                    ('/', _) => out.push('/'),
                    _ => {
                        out.push('\\');
                        out.push(escaped);
                    }
                }
            }
            '[' if !in_class => {
                in_class = true;
                out.push('[');
                if chars.get(i) == Some(&'^') {
                    out.push('^');
                    i += 1;
                }
                if chars.get(i) == Some(&']') {
                    panic!("an empty class has no twin in the regex crate: {source}");
                }
            }
            '[' => out.push_str(r"\["),
            ']' if in_class => {
                in_class = false;
                out.push(']');
            }
            '&' | '~' if in_class => {
                out.push('\\');
                out.push(c);
            }
            '-' if in_class && chars.get(i) == Some(&'-') => panic!("-- in a class is an operator of the regex crate: {source}"),
            '.' if !in_class => out.push_str(r"[^\n\r\u{2028}\u{2029}]"),
            '(' if !in_class => {
                if chars.get(i) == Some(&'?') && matches!(chars.get(i + 1), Some('=') | Some('!') | Some('<')) {
                    panic!("the regex crate has no lookaround: {source}");
                }
                out.push('(');
            }
            _ => out.push(c),
        }
    }
    out
}

/// `new RegExp(source)`, see `js_regex_source`
pub(crate) fn js_regex(source: &str) -> Regex {
    let translated = js_regex_source(source);
    Regex::new(&translated).unwrap_or_else(|e| panic!("regex {source} (as {translated}): {e}"))
}

/// `/\(op name[\s)]/.test(wat)`, for an instruction and a name written as
/// they are: a regex made of a name is made for each name.
pub(crate) fn op_on(wat: &str, op: &str, name: &str) -> bool {
    let needle = format!("({op} {name}");
    let mut from = 0;
    while let Some(found) = wat[from..].find(&needle) {
        let after = from + found + needle.len();
        if wat[after..].chars().next().is_some_and(|c| c == ')' || g1::is_js_space(c)) {
            return true;
        }
        // The next place the needle can start
        from += found + 1;
        while !wat.is_char_boundary(from) {
            from += 1;
        }
    }
    false
}

/// A JavaScript regex literal, made once: `js_re!(r"^\(local\.get \$[\w-]+\)$").is_match(wat)`
macro_rules! js_re {
    ($source:expr) => {{
        static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| $crate::codegen::js_regex($source));
        &*RE
    }};
}
pub(crate) use js_re;

// codegen.ts:297
pub(crate) static CONSTANT: LazyLock<Regex> = LazyLock::new(|| js_regex(r"^\((?:[if](?:32|64)\.const|ref\.func) [^\s()]+\)$"));
// codegen.ts:300
// One constant instruction, or several: the parts of a value that takes more
// than one wasm value (a u128 is two i64)
pub(crate) static CONSTANTS: LazyLock<Regex> =
    LazyLock::new(|| js_regex(r"^\((?:[if](?:32|64)\.const|ref\.func) [^\s()]+\)(?:\s+\((?:[if](?:32|64)\.const|ref\.func) [^\s()]+\))*$"));

// codegen.ts:427
// A number as WAT writes it. -0 is a float of its own: `${-0}` is "0".
/// Of a `number`. TypeScript gives it a `bigint` too (an int literal's
/// value, in `matchToWat`): that is the bigint's `to_string()`.
pub(crate) fn number_text(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        "-0".to_string()
    } else {
        js_number(value)
    }
}

// codegen.ts:519
pub(crate) fn float_text(v: f64) -> String {
    if v.is_nan() {
        "nan".to_string()
    } else if !v.is_finite() {
        if v > 0.0 { "inf" } else { "-inf" }.to_string()
    } else if v == 0.0 && v.is_sign_negative() {
        "-0".to_string()
    } else {
        js_number(v)
    }
}

/// TypeScript `'into' | 'out'` (`to_slot`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotWay {
    Into,
    Out,
}

// codegen.ts:648
fn limbs(op: &str, l: &[String], r: &[String]) -> String {
    l.iter().zip(r).map(|(x, y)| format!("(i64.{op} {x} {y})")).collect::<Vec<_>>().join(" ")
}
// codegen.ts:649
/// Panics on no limbs, as `reduce` of an empty array throws.
pub(crate) fn limbs_equal(l: &[String], r: &[String]) -> String {
    l.iter().zip(r).map(|(x, y)| format!("(i64.eq {x} {y})")).reduce(|a, b| format!("(i32.and {a} {b})")).expect("Reduce of empty array with no initial value")
}
// codegen.ts:650
/// `INLINE_WIDE_OPS[op]`: what the operator is on the limbs of two wide
/// integers, for the ones written out in place.
pub(crate) fn inline_wide_op(op: &str) -> Option<fn(&[String], &[String]) -> String> {
    match op {
        "&" => Some(|l, r| limbs("and", l, r)),
        "|" => Some(|l, r| limbs("or", l, r)),
        "^" => Some(|l, r| limbs("xor", l, r)),
        "==" => Some(limbs_equal),
        "!=" => Some(|l, r| format!("(i32.eqz {})", limbs_equal(l, r))),
        _ => None,
    }
}

// codegen.ts:658
pub(crate) fn try_split_multi_value(wat: &str, n: usize) -> Option<Vec<String>> {
    split_values(wat, n).ok()
}

// codegen.ts:684
// A fresh wasm local for a value that has to wait while other code runs: an
// address that is used several times, or values that come off the stack in an
// order they can't be used in. Each has its own name, so their uses can nest.
/// Gives the name with its `$`.
pub(crate) fn scratch_local(ctx: &mut CodegenContext, wasm_type: &str) -> String {
    let name = format!("__tmp_{}", ctx.scratch.len());
    ctx.scratch.push(LocalDecl { name: name.clone(), ty: wasm_type.to_string() });
    format!("${name}")
}

// codegen.ts:697
// Tests tried in turn, as a load of an enum, a store of one and a match try
// them, are ifs each in the else of the one before, up to this many. Text
// tools read nested code to a depth of only about 150 (wabt, which the
// command line assembles with, reads about 150 ifs or blocks one inside
// another), so a longer chain is written flat: in one block, each if leaving
// it with its value.
pub(crate) const MAX_NESTED_TESTS: usize = 64;
// codegen.ts:701
// So is a chain that, nested, would put what it holds deeper than this, and a
// function whose code would nest deeper than this is written again with each
// chain in the form that nests less (see func_to_wat).
pub(crate) const MAX_NESTED_DEPTH: usize = 100;

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

// Skips what is no code from `i`, where a string or a comment starts: gives
// the index of its last byte (the closing quote, or the line end), as the
// loops of control_depth, nesting_of and last_instruction_at leave `i`.
pub(crate) fn skip_string(wat: &[u8], mut i: usize) -> usize {
    // A string's bytes are no code
    i += 1;
    while i < wat.len() && wat[i] != b'"' {
        if wat[i] == b'\\' {
            i += 1;
        }
        i += 1;
    }
    i
}
pub(crate) fn skip_comment(wat: &[u8], mut i: usize) -> usize {
    while i < wat.len() && wat[i] != b'\n' {
        i += 1;
    }
    i
}

// codegen.ts:704
// How many ifs, blocks and loops of some WAT are inside one another, at most.
pub(crate) fn control_depth(wat: &str) -> usize {
    if !js_re!(r"\((?:if|block|loop)\b").is_match(wat) {
        return 0;
    }
    let bytes = wat.as_bytes();
    let mut open: Vec<bool> = Vec::new();
    let mut depth = 0usize;
    let mut max = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' {
            i = skip_string(bytes, i);
        } else if c == b';' && bytes.get(i + 1) == Some(&b';') {
            i = skip_comment(bytes, i);
        } else if c == b'(' {
            // /^(?:if|block|loop)\b/ of the six characters after it
            let rest = &bytes[i + 1..];
            let control = ["if", "block", "loop"].iter().any(|word| rest.starts_with(word.as_bytes()) && !rest.get(word.len()).is_some_and(|b| is_word_byte(*b)));
            open.push(control);
            if control {
                depth += 1;
                if depth > max {
                    max = depth;
                }
            }
        } else if c == b')' && open.pop() == Some(true) {
            depth -= 1;
        }
        i += 1;
    }
    max
}

// codegen.ts:742
// The deepest a function's code can nest. wabt, which the command line
// assembles with, reads nested code on a stack of its own, and code nested
// deeper than it holds makes wabt fail, or never finish. Each instruction on
// the way to the deepest one counts what wabt's stack was seen to take for it
// at most, with a little to spare: a block or a loop 50, an if 46 (wabt
// reads one if inside another 154 deep, a block 141 deep where its label is
// used), any other instruction 30 (243 deep), and so does a block or a loop
// that is the condition of an if; an if that is the condition of an if counts
// 28 (an `a || b || c` chain: wabt reads 255 of them one inside another). A
// float constant written in decimals counts 1200: wabt reads it with the C
// library's strtod, whose stack frame is large (an f64.const in each of 208
// additions one inside another is as deep as wabt reads, where a local is
// read 243 deep); `nan`, `inf` and hex floats are read by wabt itself and
// count 30. A function nested deeper is one error (NestingLimitError): 151
// ifs, 139 blocks or loops or 233 other instructions, or a mix of them.
pub const MAX_NESTING: usize = 7000;

// codegen.ts:745
// How deep some WAT nests, as MAX_NESTING counts it.
pub fn nesting_of(wat: &str) -> usize {
    // Each open instruction's weight, and for an if whether its condition is
    // still being read (it has had no `then` yet)
    struct Open {
        weight: usize,
        condition: bool,
    }
    let bytes = wat.as_bytes();
    let mut open: Vec<Open> = Vec::new();
    let mut depth = 0usize;
    let mut max = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' {
            i = skip_string(bytes, i);
        } else if c == b';' && bytes.get(i + 1) == Some(&b';') {
            i = skip_comment(bytes, i);
        } else if c == b'(' {
            // /^[\w.]*/ of the 23 characters after it
            let rest = &bytes[i + 1..];
            let length = rest.iter().take(23).take_while(|b| is_word_byte(**b) || **b == b'.').count();
            let word = &wat[i + 1..i + 1 + length];
            if let Some(parent) = open.last_mut() {
                if word == "then" || word == "else" {
                    parent.condition = false;
                }
            }
            let in_condition = open.last().is_some_and(|parent| parent.condition) && !matches!(word, "result" | "param" | "type");
            let mut weight = match word {
                "block" | "loop" => 50,
                "if" => 46,
                "func" | "then" | "else" | "result" | "param" | "local" | "type" => 0,
                _ => 30,
            };
            if in_condition && weight > 30 {
                weight = if word == "if" { 28 } else { 30 };
            }
            if (word == "f32.const" || word == "f64.const") && decimal_float(wat, i + 1 + word.len()) {
                weight = 1200;
            }
            open.push(Open { weight, condition: word == "if" });
            depth += weight;
            if depth > max {
                max = depth;
            }
        } else if c == b')' {
            depth -= open.pop().map_or(0, |o| o.weight);
        }
        i += 1;
    }
    max
}

// codegen.ts:777
// Whether the float constant written at `at` (after its instruction's name)
// is in decimals, which wabt reads with strtod: not nan, inf or a hex float.
/// `at` is a byte offset in `wat`.
pub(crate) fn decimal_float(wat: &str, at: usize) -> bool {
    // /^\s*([^\s()]*)/ of the 64 characters from `at`
    let mut window = String::new();
    let mut units = 0;
    for c in wat[at..].chars() {
        units += c.len_utf16();
        if units > 64 {
            break;
        }
        window.push(c);
    }
    let text = js_re!(r"^\s*([^\s()]*)").captures(&window).and_then(|m| m.get(1)).map_or("", |m| m.as_str());
    !js_re!(r"^[+-]?(?:nan|inf|0x)").is_match(text)
}

// === Errors ===

// codegen.ts:784
// A function, or a test, whose code nests deeper than MAX_NESTING: at the
// function's name (or the test's), in the module at `path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NestingLimitError {
    pub message: String,
    pub offset: Offset,
    pub path: Option<String>,
}

/// What an entry point of codegen fails with (see the header)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodegenError {
    /// TypeScript's `NestingLimitError`, which callers catch and report at
    /// its place
    NestingLimit(NestingLimitError),
    /// Any other `Error` a module or a program is refused with: its message
    Other(String),
}

impl CodegenError {
    pub fn message(&self) -> &str {
        match self {
            CodegenError::NestingLimit(e) => &e.message,
            CodegenError::Other(message) => message,
        }
    }
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for CodegenError {}

thread_local! {
    // The first error `refuse` was given since an entry point began
    static REFUSED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// TypeScript `throw new Error(message)` deep in an expression, for what a
/// checked program can still ask of codegen (see the header): the entry
/// point fails with the first message given. The caller goes on with
/// something harmless in place of the WAT it could not write.
pub(crate) fn refuse(message: impl Into<String>) {
    REFUSED.with(|refused| {
        let mut refused = refused.borrow_mut();
        if refused.is_none() {
            *refused = Some(message.into());
        }
    });
}

/// Whether codegen has refused something since the entry point began: what
/// is written from then on is thrown away.
pub(crate) fn refused() -> bool {
    REFUSED.with(|refused| refused.borrow().is_some())
}

// An entry point: `write` run with no error refused before it, and failing
// with the first one refused while it ran. That one came before any error
// `write` returns, which stops codegen where it is found.
fn guarded<T>(write: impl FnOnce() -> Result<T, CodegenError>) -> Result<T, CodegenError> {
    REFUSED.with(|refused| *refused.borrow_mut() = None);
    let written = write();
    match REFUSED.with(|refused| refused.borrow_mut().take()) {
        Some(message) => Err(CodegenError::Other(message)),
        None => written,
    }
}

// codegen.ts:791
pub(crate) fn check_nesting(wat: &str, what: &str, offset: Offset) -> Result<(), CodegenError> {
    let nesting = nesting_of(wat);
    if nesting <= MAX_NESTING {
        return Ok(());
    }
    Err(CodegenError::NestingLimit(NestingLimitError {
        message: format!(
            "{what} nests its code {nesting} deep in wasm, more than the {MAX_NESTING} that wasm text tools read (a block or a loop counts 50 and an if 46, 30 and 28 in the condition of an if, a float constant 1200, any other instruction 30): keep fewer loops, ifs and matches one inside another"
        ),
        offset,
        path: None,
    }))
}

// codegen.ts:801
// Codegen of the module at `path`, which a NestingLimitError says it is in.
pub(crate) fn in_module<T>(path: &str, write: impl FnOnce() -> Result<T, CodegenError>) -> Result<T, CodegenError> {
    write().map_err(|e| match e {
        CodegenError::NestingLimit(mut e) => {
            if e.path.is_none() {
                e.path = Some(path.to_string());
            }
            CodegenError::NestingLimit(e)
        }
        other => other,
    })
}

// === What WAT text does ===

// codegen.ts:880
// A local or a constant: free to repeat, and nothing that runs in between
// changes it.
pub(crate) fn is_simple(wat: &str) -> bool {
    js_re!(r"^\((local\.get \$[\w-]+|i32\.const -?\d+)\)$").is_match(wat)
}

// codegen.ts:884
// Whether an expression can be evaluated again for the same value and nothing
// else: it makes no calls, sets and stores nothing, and has no control flow.
pub(crate) static EFFECTS: LazyLock<Regex> = LazyLock::new(|| {
    js_regex(r"\((?:call|call_indirect|local\.set|local\.tee|global\.set|memory\.\w+|block|loop|if|br|br_if|br_table|return|unreachable|[if](?:32|64)\.store(?:8|16|32)?)\b")
});
pub(crate) fn is_repeatable(wat: &str) -> bool {
    !EFFECTS.is_match(wat)
}

// codegen.ts:891
// Whether an expression whose value is not needed can be left out: it has no
// effects and cannot trap. Integer division and remainder trap (by zero, and
// the one quotient that overflows), and so do a float converted to an integer
// that cannot hold it and a load from outside memory.
pub(crate) static TRAPS: LazyLock<Regex> = LazyLock::new(|| js_regex(r"\((?:i(?:32|64)\.(?:div|rem)_[su]|i(?:32|64)\.trunc_f(?:32|64)_[su]|[if](?:32|64)\.load)"));
pub(crate) fn is_droppable(wat: &str) -> bool {
    is_repeatable(wat) && !TRAPS.is_match(wat)
}

// codegen.ts:895
// Whether an expression reads linear memory, or a global.
pub(crate) fn loads_memory(wat: &str) -> bool {
    js_re!(r"\([if](?:32|64)\.load").is_match(wat)
}
pub(crate) fn reads_global(wat: &str) -> bool {
    js_re!(r"\(global\.get\b").is_match(wat)
}

// codegen.ts:899
// Whether an expression reads memory, or could through a call.
pub(crate) fn reads_memory(wat: &str) -> bool {
    loads_memory(wat) || js_re!(r"\((?:call|call_indirect)\b").is_match(wat)
}

// codegen.ts:902
// Whether an expression writes memory, or could through a call.
pub(crate) fn writes_memory(wat: &str) -> bool {
    js_re!(r"\((?:call|call_indirect|memory\.(?:copy|fill)|[if](?:32|64)\.store(?:8|16|32)?)\b").is_match(wat)
}

// codegen.ts:907
// Whether `wat` sets a local that `address` reads: an if or a block that is a
// value can assign on its way to it (p.* = if c { p = q ... }), and then the
// address is another one after the value than before it.
pub(crate) fn sets_local_of(wat: &str, address: &str) -> bool {
    for read in js_re!(r"\(local\.get (\$[\w-]+)\)").captures_iter(address) {
        let name = &read[1];
        if wat.contains(&format!("(local.set {name} ")) || wat.contains(&format!("(local.set {name})")) || wat.contains(&format!("(local.tee {name} ")) {
            return true;
        }
    }
    false
}

// codegen.ts:920
// Whether `second` can be evaluated before `first` for the same values:
// `first` has no effects and cannot trap, `second` sets none of the locals
// it reads, and where `first` reads a global, `second` makes no call and sets
// no global. The object of a checked index or a range is evaluated before
// the index (N16, reference 4), and where this holds either way the order
// does not matter.
pub(crate) fn commutes(first: &str, second: &str) -> bool {
    is_droppable(first) && !sets_local_of(second, first) && (!reads_global(first) || !js_re!(r"\((?:call|call_indirect|global\.set)\b").is_match(second))
}

// codegen.ts:947
pub(crate) fn at_offset(offset: f64) -> String {
    if offset == 0.0 {
        String::new()
    } else {
        format!(" offset={}", js_number(offset))
    }
}

/// A part of a value as it lies in memory: where it starts, the scalar it is
/// stored as (a primitive or a pointer), and its value
#[derive(Clone, Debug)]
pub struct StoredPart {
    pub offset: f64,
    pub ty: Ty,
    pub value: String,
}

// The parts of some WAT at its top level, when they are `n` values: what
// splitMultiValue gives, or the message it throws with.
fn split_values(wat: &str, n: usize) -> Result<Vec<String>, String> {
    if n == 1 {
        return Ok(vec![wat.to_string()]);
    }
    let bytes = wat.as_bytes();
    let mut parts: Vec<String> = Vec::new();
    let mut depth = 0i64;
    let mut start: Option<usize> = None;
    for (i, c) in bytes.iter().enumerate() {
        if *c == b'(' {
            if depth == 0 {
                start = Some(i);
            }
            depth += 1;
        } else if *c == b')' {
            depth -= 1;
            if depth == 0 {
                if let Some(from) = start.take() {
                    parts.push(wat[from..=i].to_string());
                }
            }
        }
    }
    // The right count of parts is only the values if none is a statement: x ?? y
    // sets its scratch locals first, then yields its whole value from an `if`.
    if parts.len() == n && !parts.iter().any(|part| is_statement(part)) {
        return Ok(parts);
    }
    // wat.slice(0, 80): eighty UTF-16 units
    let mut shown = String::new();
    let mut units = 0;
    for c in wat.chars() {
        units += c.len_utf16();
        if units > 80 {
            break;
        }
        shown.push(c);
    }
    Err(format!("Expected {} v128 components, got {}: {}...", n, parts.len(), shown))
}

// codegen.ts:1308
/// Panics where TypeScript throws: where that is caught, the call is
/// `try_split_multi_value`.
pub(crate) fn split_multi_value(wat: &str, n: usize) -> Vec<String> {
    match split_values(wat, n) {
        Ok(parts) => parts,
        Err(message) => panic!("{message}"),
    }
}

// codegen.ts:1333
// An instruction that leaves nothing on the stack. The one call among them is
// the wide-integer store helper, which an array literal uses for its slots.
/// TypeScript's `STATEMENT.test(part)`. Its regex ends in a lookahead,
/// `(?:block|loop|if)(?!\s+\(result)\b`, which the `regex` crate has not:
/// a block, loop or if is matched without it, and what follows is looked at
/// here.
pub(crate) fn is_statement(part: &str) -> bool {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| {
        js_regex(r"^\((?:local\.set|global\.set|drop|nop|br|br_if|return|unreachable|memory\.(?:copy|fill)|[if](?:32|64)\.store(?:8|16|32)?|call \$__w\d+_store)\b")
    });
    if PLAIN.is_match(part) {
        return true;
    }
    match js_re!(r"^\((?:block|loop|if)").find(part) {
        // (?!\s+\(result) and then \b, both where the word ends
        Some(word) => {
            let rest = &part[word.end()..];
            !js_re!(r"^\s+\(result").is_match(rest) && !rest.as_bytes().first().is_some_and(|b| is_word_byte(*b))
        }
        None => false,
    }
}

// codegen.ts:1336
// The type the checker recorded for an expression.
pub(crate) fn lookup_expr_type(expr: &Expr, ctx: &CodegenContext) -> Option<Ty> {
    ctx.expr_types.get(&expr.id()).cloned()
}

// codegen.ts:1356
// The type of the value expr_to_wat leaves on the stack: the expression's own,
// or the one the checker widens it to where it's used.
pub(crate) fn value_type(expr: &Expr, ctx: &CodegenContext) -> Option<Ty> {
    ctx.coercions.get(&expr.id()).cloned().or_else(|| lookup_expr_type(expr, ctx))
}

// codegen.ts:1360
pub(crate) const COMPARISON_OPS: &[&str] = &["==", "!=", "<", ">", "<=", ">="];
pub(crate) const SHIFT_OPS: &[&str] = &["<<", ">>", "<<<", ">>>"];

// codegen.ts:1554
// A read of a local, a global or a constant: free to repeat.
/// Group 1 is `local` or `global`, group 2 the name with its `$`.
pub(crate) static PLAIN_READ: LazyLock<Regex> = LazyLock::new(|| js_regex(r"^\((?:(local|global)\.get (\$[^\s()]+)|(?:i32|i64|f32|f64)\.const [^\s()]+)\)$"));

// === Types of the three files ===

/// What `nested_call_of` gives: a call that passes captured variables
#[derive(Clone)]
pub struct NestedCallOf {
    pub call: P<ast::CallExpr>,
    pub info: NestedCall,
}

/// Which of an object's wasm values a member of it is (`member_of`'s `values()`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberValues {
    pub start: usize,
    pub count: usize,
}

/// What `member_of` gives: the object, and the values of it the member is,
/// worked out only when asked for
pub struct MemberOf {
    pub object: Expr,
    pub values: Box<dyn Fn() -> MemberValues>,
}

/// The registers that hold a place: wasm locals, or wasm globals
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registers {
    pub names: Vec<String>,
    pub global: bool,
}

/// WAT made when asked for, by a closure that owns what it compiles
pub type MakeWat = Rc<dyn Fn(&mut CodegenContext) -> String>;

// Where an expression's value lies in memory, when it names a place there: an
// indexed element (xs[i]), a dereference (p.*), a field reached through a
// pointer (p.x reads the struct p points to), or a member of any of those
// (xs[i].b.c). The address is `base`, made when asked for, plus a constant.
#[derive(Clone)]
pub struct MemoryPlace {
    pub base: MakeWat,
    pub offset: f64,
}

/// What `index_offset` gives
#[derive(Clone, Debug, PartialEq)]
pub struct IndexOffset {
    pub offset: String,
    pub elem_size: f64,
}

/// TypeScript `AST.ArrayExpr | AST.RepeatExpr`: a literal laid out in memory
#[derive(Clone, Debug)]
pub enum ArrayOrRepeat {
    Array(P<ast::ArrayExpr>),
    Repeat(P<ast::RepeatExpr>),
}

impl ArrayOrRepeat {
    pub fn id(&self) -> NodeId {
        match self {
            ArrayOrRepeat::Array(e) => e.id,
            ArrayOrRepeat::Repeat(e) => e.id,
        }
    }
    pub fn span(&self) -> ast::Span {
        match self {
            ArrayOrRepeat::Array(e) => e.span,
            ArrayOrRepeat::Repeat(e) => e.span,
        }
    }
    pub fn to_expr(&self) -> Expr {
        match self {
            ArrayOrRepeat::Array(e) => Expr::Array(e.clone()),
            ArrayOrRepeat::Repeat(e) => Expr::Repeat(e.clone()),
        }
    }
    /// The literal an expression is, if it is one
    pub fn of(expr: &Expr) -> Option<ArrayOrRepeat> {
        match expr {
            Expr::Array(e) => Some(ArrayOrRepeat::Array(e.clone())),
            Expr::Repeat(e) => Some(ArrayOrRepeat::Repeat(e.clone())),
            _ => None,
        }
    }
}

// An exported function whose parameters hold a plain host reference checks
// them as they come in from the host (func_to_wat's entry checks). A call the
// module makes to it passes values that are never null already, so when the
// module calls it too, it is emitted without the checks, and exported through
// a wrapper that checks and then calls it: the checks run once, where a value
// comes in from the host, and nowhere else. A function the module does not
// call keeps them in its own entry, and has no wrapper.
pub struct HostEntry<'e> {
    pub at: usize,
    pub wat_name: String,
    pub unchecked: Box<dyn FnMut() -> Result<String, CodegenError> + 'e>,
    pub wrapper: String,
}

// The globals imported from the host that hold a plain host reference are
// checked once, when the module starts: a start function that traps if the
// host gave null for one. Nothing for a module without such a global. Each
// wasm global checked comes with the names it is imported by, for a test
// host to give it a value that keeps the promise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostGlobalCheck {
    pub module: String,
    pub name: String,
    pub check: String,
}

/// What becomes of a literal in a build (`literal_fates`): TypeScript
/// `'program' | 'late' | 'none'`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiteralFate {
    Program,
    Late,
    None,
}

// The names of the tests of a test build (test_build_names).
#[derive(Clone, Default)]
pub struct TestBuildNames {
    /// __test<n> for the nth test of the build, a group too: by `TestDecl`
    pub ids: HashMap<NodeId, String>,
    /// the checker's (tests_to_run), for each test that is run: by `TestDecl`
    pub exports: HashMap<NodeId, String>,
    /// the WAT name of what each import a test declares imports: of a global,
    /// the name its wasm globals are known by (program_globals): by `ImportItem`
    pub imports: HashMap<NodeId, String>,
}

/// What `get_memory_decl` gives
#[derive(Clone, Debug, PartialEq)]
pub struct MemoryDeclInfo {
    pub export_name: Option<Str>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// An imported global that holds a plain host reference, which a test host
/// gives a stand-in for (see host_global_checks)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandIn {
    pub module: String,
    pub name: String,
}

/// `program_to_wat`'s options
#[derive(Clone, Debug, Default)]
pub struct ProgramOptions {
    pub include_tests: bool,
    pub test_files: Option<Vec<String>>,
    /// Filled in, in a test build, with the imported globals that hold a
    /// plain host reference (see host_global_checks): `Some` to ask for them
    pub stand_ins: Option<Vec<StandIn>>,
}

/// What `program_to_wat_with_tests` gives
#[derive(Clone, Debug)]
pub struct TestProgram {
    pub wat: String,
    pub test_exports: Vec<String>,
    pub test_titles: Vec<String>,
    pub stand_ins: Vec<StandIn>,
}

// === Function Codegen ===

// codegen.ts:3948
/// `literal_refs`: TypeScript's default is an empty map. `exported`:
/// exported to the host, so a plain host reference among its parameters is
/// checked as it comes in.
pub fn func_to_wat(
    decl: &P<ast::FuncDecl>,
    check: &ModuleCheck,
    literal_refs: &LiteralRefs,
    name_map: Option<&NameMap>,
    wat_name: Option<&str>,
    extra_symbols: Option<&SymbolTable>,
    data_section_size: Option<u64>,
    exported: bool,
) -> Result<String, CodegenError> {
    let write = |shallow: bool| func_to_wat_once(decl, check, literal_refs, name_map, wat_name, extra_symbols, data_section_size, exported, shallow);
    // Code nested deeper than MAX_NESTED_DEPTH, as chains of tests in loops
    // or in one another's arms can be, is written again with each chain in the
    // form that nests less: the depth that counts is the function's.
    let mut wat = write(false);
    if control_depth(&wat) > MAX_NESTED_DEPTH || nesting_of(&wat) > MAX_NESTING {
        wat = write(true);
    } else {
        // Its nesting was just measured, and is within the limit
        return Ok(wat);
    }
    let name = check.func_name(decl);
    check_nesting(&wat, &format!("function '{name}'"), scratch_id(decl.span.start))?;
    Ok(wat)
}

// === Module Codegen ===

// codegen.ts:4656
// A wasm memory has at most 65536 pages of 64 KiB: 4 GiB. Laying out zeros
// costs nothing, so data can be declared that no memory can hold, and its
// addresses would not be i32s.
pub(crate) const MEMORY_LIMIT: u64 = 65536 * 65536;

// codegen.ts:4658
pub(crate) fn memory_holds(size: u64) -> Result<(), CodegenError> {
    if size > MEMORY_LIMIT {
        return Err(CodegenError::Other(format!("the data takes {size} bytes of memory, more than the {MEMORY_LIMIT} (4 GiB) a wasm memory can hold")));
    }
    Ok(())
}

// codegen.ts:4664
pub fn module_to_wat(module: &Rc<ast::Module>, check_result: &TypeCheckResult) -> Result<String, CodegenError> {
    guarded(|| module_wat(module, check_result))
}

// codegen.ts:5318
pub(crate) const MUL_HI_WAT: &str = "(func $__mul_hi (param $a i64) (param $b i64) (result i64)
  (local $al i64) (local $ah i64) (local $bl i64) (local $bh i64) (local $t i64) (local $u i64)
  (local.set $al (i64.and (local.get $a) (i64.const 4294967295)))
  (local.set $ah (i64.shr_u (local.get $a) (i64.const 32)))
  (local.set $bl (i64.and (local.get $b) (i64.const 4294967295)))
  (local.set $bh (i64.shr_u (local.get $b) (i64.const 32)))
  (local.set $t (i64.shr_u (i64.mul (local.get $al) (local.get $bl)) (i64.const 32)))
  (local.set $t (i64.add (local.get $t) (i64.mul (local.get $ah) (local.get $bl))))
  (local.set $u (i64.add (i64.and (local.get $t) (i64.const 4294967295)) (i64.mul (local.get $al) (local.get $bh))))
  (i64.add (i64.add (i64.shr_u (local.get $t) (i64.const 32)) (i64.shr_u (local.get $u) (i64.const 32))) (i64.mul (local.get $ah) (local.get $bh)))
)";

// === Multi-module Codegen ===

// codegen.ts:5385
/// `modules`: the loader's, by path. `check_results`: the checker's
/// (`ProgramCheckResult::results`). `options`: `None` for the defaults.
pub fn program_to_wat(
    modules: &indexmap::IndexMap<String, LoadedModule>,
    check_results: &IndexMap<Str, TypeCheckResult>,
    entry_path: &str,
    options: Option<&mut ProgramOptions>,
) -> Result<String, CodegenError> {
    let mut defaults = ProgramOptions::default();
    let options = options.unwrap_or(&mut defaults);
    guarded(|| program_wat(modules, check_results, entry_path, options))
}

// codegen.ts:5741
pub fn program_to_wat_with_tests(
    modules: &indexmap::IndexMap<String, LoadedModule>,
    check_results: &IndexMap<Str, TypeCheckResult>,
    entry_path: &str,
    test_files: Option<&[String]>,
) -> Result<TestProgram, CodegenError> {
    // test_exports are the names the tests are exported under (test:<name>), in
    // the order to run them; test_titles are the names as written, nested ones
    // joined with ' > ', for display.
    let mut test_exports: Vec<String> = Vec::new();
    let mut test_titles: Vec<String> = Vec::new();
    let files_to_test: Vec<String> = match test_files {
        Some(files) => files.to_vec(),
        None => vec![entry_path.to_string()],
    };
    for file_path in &files_to_test {
        let decls = modules.get(file_path).map_or(&[][..], |loaded| &loaded.module.decls[..]);
        for test in tests_to_run(decls) {
            test_exports.push(test.export_name);
            test_titles.push(test.title);
        }
    }
    // The imported globals of a plain host type: a test host gives each one a
    // value that is not null (createTestHost), as the host promises to.
    let mut options = ProgramOptions { include_tests: true, test_files: Some(files_to_test), stand_ins: Some(Vec::new()) };
    let wat = program_to_wat(modules, check_results, entry_path, Some(&mut options))?;
    Ok(TestProgram { wat, test_exports, test_titles, stand_ins: options.stand_ins.unwrap_or_default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_regexes_are_javascript_s() {
        // \w and \b are ASCII's
        assert!(js_regex(r"^\w+$").is_match("a_9"));
        assert!(!js_regex(r"^\w+$").is_match("é"));
        assert!(js_regex(r"\(if\b").is_match("(if (x))"));
        assert!(!js_regex(r"\(if\b").is_match("(ifx)"));
        assert!(js_regex(r"\(if\b").is_match("(ifé)"));
        // \s is JavaScript's: the byte order mark is, the next-line control is not
        assert!(js_regex(r"^\s$").is_match("\u{feff}"));
        assert!(!js_regex(r"^\s$").is_match("\u{85}"));
        assert!(js_regex(r"^[^\s()]+$").is_match("\u{85}x"));
        // A [ in a class is itself
        assert_eq!(js_regex(r"[.*+?^${}()|[\]\\]").replace_all("a.b[c]", "_"), "a_b_c_");
        assert!(js_regex(r"^[\w.+$-]+$").is_match("$a.b+c-d"));
    }

    // Every regex literal of codegen.ts but STATEMENT (see is_statement)
    #[test]
    fn the_regexes_of_codegen_ts_translate() {
        let sources = [
            r#"^\(([if](?:32|64))\.const ([^\s()]+)\)$"#,
            r#"\((?:if|block|loop)\b"#,
            r#"^(?:if|block|loop)\b"#,
            r#"^[\w.]*"#,
            r#"^(?:result|param|type)$"#,
            r#"^(?:func|then|else|result|param|local|type)$"#,
            r#"^\s*([^\s()]*)"#,
            r#"^[+-]?(?:nan|inf|0x)"#,
            r#"\s"#,
            r#"^\((local\.get \$[\w-]+|i32\.const -?\d+)\)$"#,
            r#"\([if](?:32|64)\.load"#,
            r#"\(global\.get\b"#,
            r#"\((?:call|call_indirect)\b"#,
            r#"\((?:call|call_indirect|memory\.(?:copy|fill)|[if](?:32|64)\.store(?:8|16|32)?)\b"#,
            r#"\(local\.get (\$[\w-]+)\)"#,
            r#"\((?:call|call_indirect|global\.set)\b"#,
            r#"^\((?:local\.get|global\.get|[if](?:32|64)\.const) [^\s()]+\)$"#,
            r#"[^\w-]"#,
            r#"\((?:call|call_indirect) "#,
            r#"^[\w.+$-]"#,
            r#"^\((i32|i64|f32|f64)\.const (0|0x0|-?0\.0+|0e0)\)$"#,
            r#"^\(i32\.wrap_i64 (\(i64\.(?:clz|ctz|popcnt) [\s\S]*\))\)$"#,
            r#"^[A-Z]"#,
            r#"^(?:\((?:local\.get|global\.get|[if](?:32|64)\.const) [^\s()]+\)\s*)*$"#,
            r#"^\((?:local\.get|global\.get) [^\s()]+\)$"#,
            r#"^\(local\.get \$[\w-]+\)$"#,
            r#"^\(global\.get \$[\w-]+\)$"#,
            r#"^\(i32\.const (-?\d+)\)$"#,
            r#"[.*+?^${}()|[\]\\]"#,
            r#"\$[\w.+-]+"#,
            r#"[^a-zA-Z0-9_]"#,
            r#"[^A-Za-z0-9!#&'*+\-./:<=>?@^_`|~]"#,
        ];
        for source in sources {
            js_regex(source);
        }
        assert!(js_regex(r"^\(i32\.wrap_i64 (\(i64\.(?:clz|ctz|popcnt) [\s\S]*\))\)$").is_match("(i32.wrap_i64 (i64.ctz (local.get $x)\n))"));
        assert_eq!(js_regex(r"[^A-Za-z0-9!#&'*+\-./:<=>?@^_`|~]").replace_all("a b&c~d[e", "%"), "a%b&c~d%e");
    }

    #[test]
    fn statements_and_values() {
        assert!(is_statement("(local.set $x (i32.const 1))"));
        assert!(is_statement("(if (local.get $c) (then (nop)))"));
        assert!(is_statement("(block $b (nop))"));
        assert!(!is_statement("(if (result i32) (local.get $c) (then (i32.const 1)) (else (i32.const 2)))"));
        assert!(!is_statement("(block  (result i32) (i32.const 1))"));
        assert!(is_statement("(call $__w2_store (i32.const 8) (i64.const 1) (i64.const 2))"));
        assert!(!is_statement("(call $f)"));
        assert!(!is_statement("(i32.const 1)"));
        assert!(!is_statement("(br_table 0 1)"));
        assert!(!is_statement("(iffy)"));
        assert_eq!(try_split_multi_value("(i32.const 1) (i32.const 2)", 2), Some(vec!["(i32.const 1)".to_string(), "(i32.const 2)".to_string()]));
        assert_eq!(try_split_multi_value("(local.set $a (i32.const 1)) (i32.const 2)", 2), None);
        assert_eq!(try_split_multi_value("(call $f)", 2), None);
        assert_eq!(try_split_multi_value("anything", 1), Some(vec!["anything".to_string()]));
    }

    #[test]
    fn what_wat_does() {
        assert!(is_simple("(local.get $a-b)"));
        assert!(is_simple("(i32.const -12)"));
        assert!(!is_simple("(i32.add (local.get $a) (i32.const 1))"));
        assert!(is_repeatable("(i32.add (local.get $a) (i32.const 1))"));
        assert!(!is_repeatable("(call $f)"));
        assert!(!is_repeatable("(i32.store8 (i32.const 0) (i32.const 1))"));
        assert!(is_repeatable("(br_tables)"));
        assert!(!is_droppable("(i32.div_u (local.get $a) (local.get $b))"));
        assert!(reads_memory("(i64.load offset=8 (local.get $p))"));
        assert!(writes_memory("(memory.fill (i32.const 0) (i32.const 0) (i32.const 8))"));
        assert!(sets_local_of("(local.tee $p (i32.const 1))", "(i32.add (local.get $p) (i32.const 4))"));
        assert!(!sets_local_of("(local.set $pp (i32.const 1))", "(local.get $p)"));
        assert!(commutes("(local.get $a)", "(call $f)"));
        assert!(!commutes("(global.get $g)", "(call $f)"));
        assert!(CONSTANTS.is_match("(i64.const 1) (i64.const -2)"));
        assert!(!CONSTANT.is_match("(i64.const 1) (i64.const -2)"));
        assert_eq!(&PLAIN_READ.captures("(global.get $g)").unwrap()[2], "$g");
        assert_eq!(at_offset(0.0), "");
        assert_eq!(at_offset(12.0), " offset=12");
        assert_eq!(number_text(-0.0), "-0");
        assert_eq!(float_text(f64::NEG_INFINITY), "-inf");
        assert_eq!(float_text(1.5), "1.5");
    }

    #[test]
    fn nesting() {
        assert_eq!(control_depth("(i32.const 1)"), 0);
        assert_eq!(control_depth("(if (x) (then (block (loop (nop)))))"), 3);
        assert_eq!(control_depth("(if (x) (then (call $f \"(block (loop\")))"), 1);
        assert_eq!(control_depth(";; (block (loop\n(blocks)"), 0);
        // a block 50, an if 46, an if in an if's condition 28, another instruction 30
        assert_eq!(nesting_of("(block (nop))"), 80);
        assert_eq!(nesting_of("(if (if (result i32) (x) (then (y)) (else (z))) (then (nop)))"), 46 + 28 + 30);
        assert_eq!(nesting_of("(if (x) (then (if (y) (then (nop)))))"), 46 + 46 + 30);
        assert_eq!(nesting_of("(f64.const 1.5)"), 1200);
        assert_eq!(nesting_of("(f64.const nan)"), 30);
        assert_eq!(nesting_of("(f32.const -0x1p3)"), 30);
        assert!(check_nesting(&"(a ".repeat(300), "function 'f'", 3).is_err());
        let error = in_module("lib.ents", || check_nesting(&"(a ".repeat(300), "function 'f'", 3)).unwrap_err();
        match error {
            CodegenError::NestingLimit(e) => {
                assert_eq!(e.path.as_deref(), Some("lib.ents"));
                assert_eq!(e.offset, 3);
                assert!(e.message.starts_with("function 'f' nests its code 9000 deep in wasm, more than the 7000 that"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn refusals_fail_the_entry_point() {
        let written: Result<String, CodegenError> = guarded(|| {
            refuse("operator '/' on u128 is not supported yet");
            refuse("a later one");
            Ok("(module)".to_string())
        });
        assert_eq!(written, Err(CodegenError::Other("operator '/' on u128 is not supported yet".to_string())));
        assert_eq!(guarded(|| Ok(1)), Ok(1));
    }

    #[test]
    fn zeros_and_wide_ops() {
        assert_eq!(zero_of("externref"), "(ref.null extern)");
        assert_eq!(zero_of("i64"), "(i64.const 0)");
        let l = vec!["(a)".to_string(), "(b)".to_string()];
        let r = vec!["(c)".to_string(), "(d)".to_string()];
        assert_eq!(inline_wide_op("&").unwrap()(&l, &r), "(i64.and (a) (c)) (i64.and (b) (d))");
        assert_eq!(inline_wide_op("!=").unwrap()(&l, &r), "(i32.eqz (i32.and (i64.eq (a) (c)) (i64.eq (b) (d))))");
        assert!(inline_wide_op("+").is_none());
    }
}
