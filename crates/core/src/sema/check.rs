//! The checker: a syntax tree in, a checked program and what is wrong with
//! the source out. It walks each declaration once. Nothing is checked
//! speculatively and nothing recorded is taken back: an expression is
//! inferred from its operands up, and what meets it then gives a literal its
//! type (`expr.rs`).
//!
//! What this compiler does not do yet is said as such (`Severity::Unsupported`)
//! and stops the build: it never gives a wrong answer for it.

use std::collections::HashMap;

use super::expr::Taken;
use super::nested::{own_names, FuncCx, Outer};

use super::consts::{Const, LitSet};
use super::hir::{self, FuncId, GlobalId, LocalId, Place, Program, Stmt, Ty};
use super::types::{TyId, Types};
use crate::diag::{Diagnostic, Severity};
use crate::span::{LineIndex, Span};
use crate::syntax::ast::{self, AssignOp, Ast, Body, Cond, Decl, DeclKind, ExprId, ParamKind, PatternKind, StmtId, StmtKind, TypeKind};
use crate::syntax::parser::{is_primitive, MAX_DEPTH};

/// Inline bodies and def values are put in at most this deep, one inside
/// another (reference 2.12).
pub const MAX_PUT_IN: u32 = 100;
/// One function takes in at most this many of them in all, counted through
/// what each of them takes in.
pub const MAX_TAKEN_IN: u32 = 10000;
/// What a message about either names, and one about how deep they nest:
/// the TypeScript compiler has no such limit, and what compares the two
/// compilers knows a program over one by this.
pub const PUT_IN: &str = "inline bodies and def values";

pub struct Options {
    /// Whether the `test` blocks are functions of the program.
    pub tests: bool,
}

pub struct Checked {
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn check(ast: &Ast, source: &str, options: &Options) -> Checked {
    let mut checker = Checker::new(ast, source);
    checker.module(options);
    // One error for one mistake: what is said at a place is said there once,
    // also where a name like the unknown one is declared by then
    let mut said: Vec<(u32, String)> = Vec::new();
    let mut diagnostics = checker.diagnostics;
    diagnostics.retain(|d| {
        if !matches!(d.severity, crate::diag::Severity::Error) {
            return true;
        }
        let message = match (d.message.find(" — did you mean '"), d.message.rfind("'?")) {
            (Some(from), Some(to)) if from < to => format!("{}{}", &d.message[..from], &d.message[to + 2..]),
            _ => d.message.clone(),
        };
        let key = (d.span.start, message);
        let again = said.contains(&key);
        said.push(key);
        !again
    });
    Checked { program: checker.program, diagnostics }
}

#[derive(Clone, Copy)]
pub(super) enum Symbol {
    Func(FuncId),
    Global(GlobalId),
    Def(usize),
    /// A declaration of a kind this compiler does not do yet
    Other,
}

pub(super) struct FuncInfo {
    pub name: String,
    pub params: Vec<TyId>,
    pub result: TyId,
    /// Of a nested function: the variables of the function around it that
    /// it uses, and whether it assigns each. Known once its body is checked.
    pub captures: Option<Vec<(LocalId, bool)>>,
    /// Of a nested function: how many functions and groups are around the
    /// one that declares it
    pub home: usize,
    pub inline: bool,
    /// What its body takes in, and once every body is checked, what that
    /// comes to: none where it is refused
    pub takes: Takes,
    pub taken: Option<TakenIn>,
}

/// What is put in where it is named: a def's value, or the body of an
/// inline function.
#[derive(Clone, Copy)]
pub enum Take {
    Def(usize),
    Inline(FuncId),
}

/// A name of a def, or a call of an inline function: where it is, how deep
/// in its body, and how many times it is written out, which is once unless
/// a deferred call holds it.
pub struct Use {
    pub what: Take,
    pub at: u32,
    pub depth: u32,
    pub times: u32,
}

/// A deferred call that takes something in: it is written out at each way
/// out of its block, and counts there.
pub struct Deferred {
    /// Its uses, among those of the body
    uses: std::ops::Range<usize>,
    /// What they take in, written out once
    cost: u32,
    /// How deep its statement is, and how deep the call is in itself
    depth: u32,
    height: u32,
    /// How many ways out there are so far, and how much deeper than the
    /// statement the deepest of them is
    times: u32,
    lift: u32,
}

/// What a body takes in (reference 2.12), as checking it finds it: the body
/// of a function or a test, or the value of a def or a global.
#[derive(Default)]
pub struct Takes {
    /// In the order checked
    pub uses: Vec<Use>,
    /// How deep in the body the part being checked is, as the parser counts
    /// it (`MAX_DEPTH`), and the deepest part of the body
    pub depth: u32,
    pub deepest: u32,
    /// The least the uses so far take in: what each def does, and each call
    /// its one body
    pub least: u32,
}

/// What a body takes in, counted through what those take in: how many
/// bodies and values in all, how deep one inside another, and how deep its
/// code nests with them put in.
#[derive(Clone, Copy)]
pub struct TakenIn {
    pub total: u32,
    pub deep: u32,
    pub nest: u32,
}

pub(super) struct Def {
    pub name: String,
    pub state: DefState,
    /// What its value takes in: none while it has no value
    pub taken: Option<TakenIn>,
}

pub(super) struct GlobalInfo {
    pub ty: TyId,
}

pub(super) enum DefState {
    /// Its value, and where it is declared
    Pending(ExprId, u32),
    Busy,
    /// None where its value was refused
    Done(Option<hir::Expr>),
}

pub(super) struct Binding {
    pub name: String,
    pub local: LocalId,
    /// Where the name is declared
    pub at: u32,
    pub loop_var: bool,
    pub param: bool,
    /// A `def` of a test, which is no variable: `local` is none of its own
    pub def: Option<usize>,
}

/// What a name declared in a body is, where it is seen.
#[derive(Clone, Copy)]
pub enum Named {
    Local {
        local: LocalId,
        loop_var: bool,
        param: bool,
    },
    Def(usize),
    /// A nested function: none where it was refused and is a name alone
    Func(Option<FuncId>),
}

#[derive(Default)]
pub(super) struct Scope {
    pub names: Vec<Binding>,
    /// The variables of the blocks that ended in this one, and where each was declared
    pub ended: Vec<(String, u32)>,
    /// The nested functions declared in the block so far
    pub funcs: Vec<NestedName>,
    /// The block's deferred calls, which run at every way out of it
    pub deferred: Vec<DeferredCall>,
    /// The block's deferred calls that take something in
    pub defers: Vec<Deferred>,
}

/// What a deferred call asks of the ways out of its block, and does there.
pub struct DeferredCall {
    /// The variables it reads that had no value where the `defer` is, and
    /// where each is read: they need one where the block is left
    reads: Vec<(LocalId, u32)>,
    /// It traps wherever it runs
    traps: bool,
}

/// A nested function's name in the block that declares it. One refused as
/// a function is known by its name alone.
pub struct NestedName {
    pub name: String,
    pub id: Option<FuncId>,
    pub at: u32,
}

/// What is so on every path to a place in a body.
#[derive(Clone, Debug, Default)]
pub struct Flow {
    /// Which locals have a value.
    assigned: Vec<bool>,
    /// Something before it traps wherever it runs: an integer divided by a
    /// constant zero, `assert false`. Nothing runs from there on, so no
    /// variable is asked for a value and a join takes the other path. It is
    /// no way out of a block all the same, as a `return` is: what stands
    /// there has its type, and is a branch's value (reference 4.2).
    pub trapped: bool,
}

impl Flow {
    /// With a value for each of `n` locals.
    pub fn assigned_all(n: usize) -> Flow {
        Flow { assigned: vec![true; n], trapped: false }
    }

    pub fn assign(&mut self, local: LocalId) {
        let i = local.0 as usize;
        if self.assigned.len() <= i {
            self.assigned.resize(i + 1, false);
        }
        self.assigned[i] = true;
    }

    /// Whether the local has a value wherever this runs.
    pub fn has(&self, local: LocalId) -> bool {
        self.trapped || self.assigned.get(local.0 as usize).copied().unwrap_or(false)
    }
}

/// Which locals are assigned at a place in a body; `None` where control
/// does not reach it, past a `return`, a `break` or a `continue`.
pub type Assigned = Option<Flow>;

/// A `test` block that holds no other: a function of a test build.
struct TestFunc<'a> {
    /// `test:` and its name, after its groups'
    export: String,
    /// Its name as a message shows it: `group > name`
    shown: String,
    test: &'a ast::TestDecl,
    span: Span,
}

#[derive(Clone, Copy, PartialEq)]
enum FrameKind {
    Loop,
    Do,
}

pub struct Frame {
    kind: FrameKind,
    pub label: Option<String>,
    /// What is assigned at each `break` that leaves it
    breaks: Vec<Flow>,
    broke: bool,
    continued: bool,
    /// How many blocks were open where it starts: a `break` or a
    /// `continue` leaves the ones opened since
    scopes: usize,
}

pub(super) struct Checker<'a> {
    pub ast: &'a Ast,
    pub source: &'a str,
    pub lines: LineIndex,
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
    /// The module's names, in the order declared
    /// with where each name is written
    pub symbols: Vec<(String, Symbol, u32)>,
    pub by_name: HashMap<String, usize>,
    pub funcs: Vec<FuncInfo>,
    pub globals: Vec<GlobalInfo>,
    pub defs: Vec<Def>,
    /// In a `def` or a global's value: functions are not declared yet.
    pub constant: bool,
    /// There too: how many of the defs are declared above it.
    pub defs_above: usize,
    /// And how many of the globals.
    pub globals_above: u32,
    /// How many functions of the module are declared above the constant
    /// being checked: it sees no function declared below it
    pub funcs_above: u32,
    /// The parts of constants that are refused where they are: a value
    /// that holds one is not said to be no constant too
    pub refused_parts: Vec<Span>,
    /// Whether the literal being given a type is one an operation is
    /// computed from
    pub exact: bool,
    /// A function of the module as a message shows its type:
    /// `func(a: u8) -> bool`
    pub func_shown: HashMap<u32, String>,
    /// The value a `let` with no type was given, for a message about its type
    pub let_values: HashMap<LocalId, (Span, LitSet)>,
    // The function being checked
    pub locals: Vec<hir::Local>,
    pub scopes: Vec<Scope>,
    pub frames: Vec<Frame>,
    /// In a deferred call: how many loops and `do`s were open where the
    /// `defer` is. Those are not left from inside it.
    pub deferring: Option<usize>,
    /// Which locals have a value on every path to here; None where control
    /// does not reach.
    pub state: Assigned,
    /// What each body being checked has found unassigned (`flow_error`),
    /// the innermost last
    pub flow: Vec<Vec<Diagnostic>>,
    /// Whether each def's value names something (`names_something`)
    pub(super) def_named: std::collections::HashMap<usize, bool>,
    /// After a condition is inferred: what is assigned where it is true and
    /// where it is false, if the two differ.
    pub branches: Option<(Assigned, Assigned)>,
    /// In a deferred call: the reads of variables that have no value yet
    pub pending: Option<Vec<(LocalId, u32)>>,
    pub result: TyId,
    /// What is known of the function being checked, and the functions
    /// around it where it is a nested one
    pub cx: FuncCx,
    pub outer: Vec<Outer>,
    /// The nested functions checked, of the module function being checked
    pub nested_done: Vec<hir::Func>,
    /// The nested functions refused their names, by where each name is
    pub refused_nested: std::collections::HashSet<u32>,
    /// The names the tests and their groups have in the test build
    test_paths: std::collections::HashSet<String>,
}

impl<'a> Checker<'a> {
    fn new(ast: &'a Ast, source: &'a str) -> Checker<'a> {
        Checker {
            ast,
            source,
            lines: LineIndex::new(source),
            program: Program::default(),
            diagnostics: Vec::new(),
            symbols: Vec::new(),
            by_name: HashMap::new(),
            funcs: Vec::new(),
            globals: Vec::new(),
            defs: Vec::new(),
            constant: false,
            defs_above: 0,
            globals_above: 0,
            funcs_above: u32::MAX,
            refused_parts: Vec::new(),
            exact: false,
            func_shown: HashMap::new(),
            let_values: HashMap::new(),
            locals: Vec::new(),
            scopes: Vec::new(),
            frames: Vec::new(),
            deferring: None,
            state: Some(Flow::default()),
            branches: None,
            pending: None,
            result: TyId::UNIT,
            cx: FuncCx::default(),
            outer: Vec::new(),
            nested_done: Vec::new(),
            flow: Vec::new(),
            def_named: Default::default(),
            refused_nested: Default::default(),
            test_paths: Default::default(),
        }
    }

    // ------------------------------------------------------------ diagnostics

    pub fn error(&mut self, at: u32, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic::error(Span::new(at, at), message));
    }

    /// Says that a variable may have no value where it is read. What is
    /// assigned is looked at once the types of a body are, so it is said
    /// after what else is wrong in the body (`flow_said`). `around`: it is
    /// said of the body around the one being checked.
    pub fn flow_error(&mut self, at: u32, message: impl Into<String>, around: bool) {
        let diagnostic = Diagnostic::error(Span::new(at, at), message);
        let body = self.flow.len().checked_sub(1 + around as usize);
        match body {
            Some(body) => self.flow[body].push(diagnostic),
            None => self.diagnostics.push(diagnostic),
        }
    }

    /// The end of a body: what it found unassigned is said.
    pub fn flow_said(&mut self) {
        let found = self.flow.pop().unwrap_or_default();
        self.diagnostics.extend(found);
    }

    /// Says once that a variable may have no value: `before` reading it,
    /// or returning.
    pub fn unassigned(&mut self, local: LocalId, at: u32, before: &str) {
        if self.cx.unassigned.contains(&local) {
            return;
        }
        self.cx.unassigned.push(local);
        let name = &self.locals[local.0 as usize].name;
        let message = format!("'{name}' may be unassigned here: assign it on every path before {before}");
        self.flow_error(at, message, false);
    }

    /// Says that the program uses what this compiler does not do yet.
    pub fn unsupported(&mut self, span: Span, what: &str) {
        self.diagnostics.push(Diagnostic::unsupported(span, what));
    }

    /// A refusal that range proofs may lift: until this compiler has them,
    /// it cannot tell that the error is right, and says so.
    pub fn range_error(&mut self, at: u32, message: impl Into<String>) {
        self.error(at, message);
        if !self.diagnostics.iter().any(|d| d.severity == Severity::Unsupported && d.message.starts_with("range proofs")) {
            self.unsupported(Span::new(at, at), "range proofs: an integer that may be proven to fit a narrower type");
        }
    }

    pub fn types(&self) -> &Types {
        &self.program.types
    }

    pub fn show(&self, ty: TyId) -> String {
        self.program.types.show(ty)
    }

    pub fn show_ty(&self, ty: &Ty) -> String {
        match ty {
            Ty::Is(ty) => self.show(*ty),
            Ty::Lit(set) => set.show(),
        }
    }

    pub fn line_col(&self, offset: u32) -> String {
        let (line, col) = self.lines.line_col(self.source, offset);
        format!("{line}:{col}")
    }

    // ----------------------------------------------------------------- module

    fn module(&mut self, options: &Options) {
        let ast = self.ast;
        // 1. The names of the module
        let mut funcs: Vec<(FuncId, &'a Decl, Option<String>)> = Vec::new();
        let mut globals: Vec<(GlobalId, &'a Decl, Option<String>, u32)> = Vec::new();
        let mut tests: Vec<&'a Decl> = Vec::new();
        let mut defs: Vec<(&'a Decl, usize)> = Vec::new();
        let mut memory: Option<u32> = None;
        let mut exports: Vec<(String, u32, &'a Decl)> = Vec::new();
        // What is wrong with a declaration's name is said in its turn,
        // with what else is wrong with it
        let mut said_from: Vec<usize> = Vec::new();
        // (a function that has the name of what is no function has no
        // signature looked at)
        let mut taken: Vec<*const Decl> = Vec::new();
        for outer in &ast.decls {
            said_from.push(self.diagnostics.len());
            let (decl, export) = match &outer.kind {
                DeclKind::Export { name, item } => {
                    let name = match name {
                        Some(name) => match String::from_utf8(name.bytes.clone()) {
                            Ok(name) => Some(name),
                            Err(_) => {
                                self.unsupported(name.span, "an export name that is not UTF-8");
                                None
                            }
                        },
                        None => None,
                    };
                    (&**item, Some(name))
                }
                _ => (outer, None),
            };
            let at = outer.span.start;
            match &decl.kind {
                DeclKind::Func(f) => {
                    let Some(name) = &f.name else {
                        // (a generic one says so with what else is wrong with it)
                        if f.sig.params.iter().any(|p| p.comptime || matches!(p.kind, ParamKind::Type { .. })) {
                            self.unsupported(decl.span, "a generic function");
                        } else {
                            self.error(decl.span.start, "a function needs a name: func name(x: T) -> R => ...");
                        }
                        continue;
                    };
                    let generic = f.sig.params.iter().any(|p| p.comptime || matches!(p.kind, ParamKind::Type { .. }));
                    if generic || f.sig.plain {
                        let what = if generic { "a generic function" } else { "a function type written without parentheses" };
                        self.unsupported(decl.span, what);
                        self.declare(name, Symbol::Other, at);
                        continue;
                    }
                    // (a second function of a name is checked as the first
                    // is, though no call names it)
                    let id = FuncId(self.funcs.len() as u32);
                    let first = self.declare(name, Symbol::Func(id), decl.span.start);
                    let again = first.is_some();
                    if first.is_some_and(|first| !matches!(self.symbols[first].1, Symbol::Func(_))) {
                        taken.push(decl as *const Decl);
                    } else if !again && is_primitive(&name.text) {
                        self.error(decl.span.start, format!("'{}' is a primitive type's name: a function cannot take it", name.text));
                    }
                    self.funcs.push(FuncInfo {
                        name: name.text.clone(),
                        params: Vec::new(),
                        result: TyId::ERROR,
                        captures: None,
                        home: 0,
                        inline: f.inline,
                        takes: Takes::default(),
                        taken: None,
                    });
                    let export = export.filter(|_| !again).map(|written| written.unwrap_or_else(|| name.text.clone()));
                    if let Some(export) = &export {
                        exports.push((export.clone(), at, decl));
                    }
                    funcs.push((id, decl, export));
                }
                DeclKind::Global { pattern, .. } => {
                    let name = match &pattern.kind {
                        PatternKind::Name(name) => name,
                        PatternKind::Discard => {
                            self.error(pattern.span.start, "a global needs a name: _ binds nothing");
                            continue;
                        }
                        PatternKind::Tuple(_) => {
                            self.error(pattern.span.start, "global destructuring is not supported yet");
                            continue;
                        }
                    };
                    let export = export.map(|written| written.unwrap_or_else(|| name.text.clone()));
                    if let Some(export) = &export {
                        exports.push((export.clone(), at, decl));
                    }
                    let id = GlobalId(self.globals.len() as u32);
                    if self.declare(name, Symbol::Global(id), decl.span.start).is_some() {
                        continue;
                    }
                    self.globals.push(GlobalInfo { ty: TyId::ERROR });
                    globals.push((id, decl, export, at));
                }
                DeclKind::Def { name, value } => {
                    if export.is_some() {
                        self.unsupported(decl.span, "an exported def");
                    }
                    // (the value of a second def of a name is checked too)
                    let id = self.defs.len();
                    self.declare(name, Symbol::Def(id), decl.span.start);
                    self.defs.push(Def { name: name.text.clone(), state: DefState::Pending(*value, decl.span.start), taken: None });
                    defs.push((decl, id));
                }
                DeclKind::Memory { pages } => {
                    if let Some(first) = memory {
                        let first = self.line_col(first);
                        self.error(
                            at,
                            format!("memory is already declared: a program has one memory declaration at most (first declared at {first})"),
                        );
                        continue;
                    }
                    memory = Some(at);
                    let pages = match pages {
                        // What the data needs, which is 1 page while a program has no data
                        None => 1,
                        Some(pages) => match &ast.expr(*pages).kind {
                            ast::ExprKind::Int { negative, radix, digits } => {
                                let size = num_bigint::BigInt::parse_bytes(digits.as_bytes(), *radix).unwrap_or_default();
                                if *negative && size.sign() != num_bigint::Sign::NoSign {
                                    self.error(at, format!("memory size -{size} is negative: a size is a number of pages"));
                                    0
                                } else if size > num_bigint::BigInt::from(65536) {
                                    self.error(
                                        at,
                                        format!("memory size {size} is more than 65536 pages, the 4 GiB a 32-bit memory addresses"),
                                    );
                                    0
                                } else {
                                    num_traits::ToPrimitive::to_u32(&size).unwrap_or(0)
                                }
                            }
                            _ => {
                                self.unsupported(decl.span, "a memory size that is not a number");
                                0
                            }
                        },
                    };
                    let export = export.map(|written| written.unwrap_or_else(|| "memory".to_string()));
                    if let Some(export) = &export {
                        exports.push((export.clone(), at, decl));
                    }
                    self.program.memory = Some(hir::Memory { pages, export });
                }
                DeclKind::Test(_) => {
                    if export.is_some() {
                        self.unsupported(decl.span, "an exported test");
                    }
                    tests.push(decl);
                }
                DeclKind::Import(_) => self.unsupported(decl.span, "an import"),
                DeclKind::TypeFunc(f) => {
                    self.unsupported(decl.span, "a generic type");
                    self.declare(&f.name, Symbol::Other, at);
                }
                DeclKind::Type(t) => {
                    self.unsupported(decl.span, "a type declaration");
                    self.declare(&t.name, Symbol::Other, at);
                }
                DeclKind::Enum(e) => {
                    self.unsupported(decl.span, "an enum");
                    self.declare(&e.name, Symbol::Other, at);
                }
                DeclKind::Data(d) => {
                    self.unsupported(decl.span, "data");
                    self.declare(&d.name, Symbol::Other, at);
                }
                DeclKind::Export { .. } => self.unsupported(decl.span, "an export of an export"),
            }
        }
        said_from.push(self.diagnostics.len());
        let mut said_first: Vec<Vec<Diagnostic>> = Vec::new();
        for from in said_from.iter().rev() {
            said_first.push(self.diagnostics.split_off(*from));
        }
        said_first.reverse();
        for (i, (name, at, decl)) in exports.iter().enumerate() {
            if name.starts_with("test:") {
                self.error(
                    *at,
                    format!("export name '{name}' begins with 'test:', which the test build gives its tests: give it another name"),
                );
            } else if exports[..i].iter().any(|(n, _, _)| n == name) {
                let written = match &decl.kind {
                    DeclKind::Func(f) => format!("func {}(...)", f.name.as_ref().map_or("", |n| n.text.as_str())),
                    DeclKind::Global { pattern, .. } => format!("global {}", pattern.span.text(self.source)),
                    _ => "memory".to_string(),
                };
                self.error(
                    *at,
                    format!("export name '{name}' is used twice: give one an explicit name, as in export \"{name}_2\" {written}"),
                );
            }
        }
        // The tests' export names
        let mut test_funcs: Vec<TestFunc<'a>> = Vec::new();
        for decl in &tests {
            self.collect_tests(decl, "", "", &mut test_funcs);
        }
        self.test_paths = test_funcs.iter().map(|t| t.export.clone()).collect();
        // (what is wrong with a test is said where the tests are built)
        let named = if options.tests { test_funcs.as_slice() } else { &[] };
        let mut found: Vec<(u32, String)> = Vec::new();
        for (i, test) in named.iter().enumerate() {
            if let Some(first) = named[..i].iter().find(|t| t.export == test.export) {
                let message = format!(
                    "tests \"{}\" and \"{}\" are both exported as '{}' in the test build: give each test a name of its own",
                    first.shown, test.shown, test.export
                );
                found.push((test.span.start, message));
            }
        }
        // (a group has a name too, though it is no export)
        if options.tests {
            for decl in &ast.decls {
                self.empty_test_names(decl, &mut found);
            }
        }
        found.sort_by_key(|(at, _)| *at);
        for (at, message) in found {
            self.error(at, message);
        }

        // 2. Signatures: a constant's value may call a function, which is
        // then no constant, and says so
        let mut said_of: Vec<(*const Decl, Vec<Diagnostic>)> = Vec::new();
        for (id, decl, _) in &funcs {
            let DeclKind::Func(f) = &decl.kind else { continue };
            let said = self.diagnostics.len();
            let mut params = Vec::new();
            self.signature_names(f);
            for param in &f.sig.params {
                let ParamKind::Value { ty, .. } = &param.kind else { continue };
                params.push(self.resolve_type(*ty));
            }
            let result = self.result_type(&f.sig);
            let written: Vec<String> = f
                .sig
                .params
                .iter()
                .zip(&params)
                .map(|(param, ty)| match &param.kind {
                    ParamKind::Value { name: Some(name), .. } => format!("{}: {}", name.text, self.show(*ty)),
                    _ => self.show(*ty),
                })
                .collect();
            let gives = match self.result_name(&f.sig) {
                _ if result == TyId::UNIT => String::new(),
                Some(ast::Field { name: Some(name), .. }) => format!(" -> ({}: {})", name.text, self.show(result)),
                _ => format!(" -> {}", self.show(result)),
            };
            self.func_shown.insert(id.0, format!("func({}){gives}", written.join(", ")));
            let info = &mut self.funcs[id.0 as usize];
            info.params = params;
            info.result = result;
            // (what is wrong with a signature is said in the order written)
            let mut said = self.diagnostics.split_off(said);
            if taken.contains(&(*decl as *const Decl)) {
                said.clear();
            }
            said_of.push((*decl as *const Decl, said));
        }
        // (what is wrong with the names of the exports and the tests is said
        // once every declaration had its turn)
        let said_last = self.diagnostics.split_off(said_from[0]);

        // 3. Constants and globals, in the order written
        self.constant = true;
        self.funcs_above = 0;
        // (each list is in the order declared, so the next of it is looked at)
        let (mut global_at, mut func_at, mut def_at) = (0, 0, 0);
        for (outer, first) in ast.decls.iter().zip(&mut said_first) {
            let decl = match &outer.kind {
                DeclKind::Export { item, .. } => &**item,
                _ => outer,
            };
            // (a signature before the name: the function is declared with it)
            let func = funcs.get(func_at).filter(|(_, of, _)| std::ptr::eq(*of, decl)).map(|(id, ..)| *id);
            if func.is_some() {
                self.diagnostics.append(&mut said_of[func_at].1);
                func_at += 1;
            }
            self.diagnostics.append(first);
            if let Some(id) = func {
                self.funcs_above = id.0 + 1;
            }
            match &decl.kind {
                DeclKind::Def { .. } => {
                    if let Some(&(_, id)) = defs.get(def_at).filter(|(of, _)| std::ptr::eq(*of, decl)) {
                        def_at += 1;
                        if matches!(self.defs[id].state, DefState::Pending(..)) {
                            self.defs_above = id;
                            self.def_value(id);
                            self.defs_above = id + 1;
                        }
                    }
                }
                DeclKind::Global { pattern, ty, value } => {
                    let Some((id, of, export, at)) = globals.get(global_at) else { continue };
                    if !std::ptr::eq(*of, decl) {
                        continue;
                    }
                    global_at += 1;
                    let PatternKind::Name(name) = &pattern.kind else { continue };
                    self.globals_above = id.0;
                    self.global(*id, name, *ty, *value, decl.span, export.clone(), *at);
                    self.globals_above = id.0 + 1;
                }
                _ => {}
            }
        }
        self.diagnostics.extend(said_last);
        self.constant = false;
        self.defs_above = self.defs.len();
        self.globals_above = u32::MAX;
        self.funcs_above = u32::MAX;

        // 4. Bodies, in the order written
        let mut next_func = 0;
        let mut next_test = 0;
        for outer in &ast.decls {
            let decl = match &outer.kind {
                DeclKind::Export { item, .. } => &**item,
                _ => outer,
            };
            match &decl.kind {
                DeclKind::Func(_) => {
                    let Some((id, at, export)) = funcs.get(next_func) else { continue };
                    if !std::ptr::eq(*at, decl) {
                        continue;
                    }
                    next_func += 1;
                    let func = self.function(*id, decl, export.clone(), outer.span);
                    self.program.funcs.push(func);
                    // Its nested functions follow it, in the order written
                    self.program.funcs.append(&mut self.nested_done);
                }
                DeclKind::Test(_) => {
                    // (a build without the tests says nothing of them)
                    if !options.tests {
                        continue;
                    }
                    // (nothing of the function checked before it is around it)
                    self.begin_function(TyId::UNIT);
                    self.scopes.clear();
                    self.cx = FuncCx::default();
                    self.test_tree(decl, "", &test_funcs, &mut next_test, options.tests);
                }
                _ => {}
            }
        }
        self.put_in();
        // A function's number is its place among the functions declared,
        // which a test between them must not move: tests come after.
        if options.tests {
            let (tests, funcs): (Vec<_>, Vec<_>) = std::mem::take(&mut self.program.funcs).into_iter().partition(|f| f.of_test);
            self.program.funcs = funcs;
            self.program.funcs.extend(tests);
        }
    }

    /// Declares a name of the module. Gives where it was first declared if it
    /// is declared already, having said so.
    fn declare(&mut self, name: &ast::Name, symbol: Symbol, at: u32) -> Option<usize> {
        if let Some(&first) = self.by_name.get(&name.text) {
            // Two functions: the second says where the first is
            let both_funcs = matches!((self.symbols[first].1, symbol), (Symbol::Func(_), Symbol::Func(_)));
            let whence = if both_funcs { format!(" (first declared at {})", self.line_col(self.symbols[first].2)) } else { String::new() };
            self.error(at, format!("'{}' is already declared{whence}", name.text));
            return Some(first);
        }
        self.by_name.insert(name.text.clone(), self.symbols.len());
        self.symbols.push((name.text.clone(), symbol, name.span.start));
        None
    }

    /// The module's symbol of a name, as the code being checked sees it: a
    /// constant sees no def declared below it.
    pub fn visible_symbol(&self, name: &str) -> Option<Symbol> {
        self.lookup_symbol(name).filter(|symbol| match symbol {
            Symbol::Def(id) => !self.constant || *id < self.defs_above,
            // (nor a global declared below it; one above is no constant)
            Symbol::Global(id) => !self.constant || id.0 < self.globals_above,
            Symbol::Func(id) => !self.constant || id.0 < self.funcs_above,
            _ => true,
        })
    }

    pub fn lookup_symbol(&self, name: &str) -> Option<Symbol> {
        // (a test's own def is before the module's name)
        if let Some((Named::Def(id), ..)) = self.scoped(name) {
            return Some(Symbol::Def(id));
        }
        self.by_name.get(name).map(|&i| self.symbols[i].1)
    }

    /// Whether a def's value names something: a builtin it calls, or a def
    /// whose value does. One that names nothing is put in, as it is
    /// written, where the def is named.
    fn names_something(&self, e: ExprId) -> bool {
        use ast::ExprKind::*;
        let names = |e: &ExprId| self.names_something(*e);
        match &self.ast.expr(e).kind {
            Ident(name) => match self.visible_symbol(&name.text) {
                Some(Symbol::Def(id)) => self.def_named.get(&id).copied().unwrap_or(true),
                _ => true,
            },
            Call { .. } => true,
            Paren(a) | Unary { operand: a, .. } | Cast { expr: a, .. } | Annotation { expr: a, .. } | Field { expr: a, .. } => names(a),
            Binary { lhs, rhs, .. } => names(lhs) || names(rhs),
            _ => false,
        }
    }

    /// Whether a constant's value holds a part refused where it is.
    fn holds_refused(&self, value: Span) -> bool {
        self.refused_parts.iter().any(|part| part.start >= value.start && part.end <= value.end)
    }

    /// Whether an expression calls a function of the module: it is no
    /// constant then, whatever else is wrong with it.
    fn calls_function(&self, e: ExprId) -> bool {
        use ast::ExprKind::*;
        let calls = |e: &ExprId| self.calls_function(*e);
        match &self.ast.expr(e).kind {
            Paren(a) | Unary { operand: a, .. } | Cast { expr: a, .. } | Annotation { expr: a, .. } | Field { expr: a, .. } => calls(a),
            Binary { lhs, rhs, .. } => calls(lhs) || calls(rhs),
            Call { callee, args } => {
                let named = match &self.ast.expr(*callee).kind {
                    Ident(name) => matches!(self.visible_symbol(&name.text), Some(Symbol::Func(_))),
                    Field { expr, name } => matches!(self.visible_symbol(&name.text), Some(Symbol::Func(_))) || calls(expr),
                    _ => false,
                };
                named || args.iter().filter_map(|a| a.value.as_ref()).any(calls)
            }
            _ => false,
        }
    }

    /// The name of a `do` or a `loop` is that of none around it in its
    /// function: a `break` names one of them.
    fn label_is_new(&mut self, label: &Option<ast::Name>) {
        let Some(label) = label else { return };
        if self.frames.iter().any(|f| f.label.as_deref() == Some(&label.text)) {
            let message = format!("'{}' already names a do or loop around this one: give this one another name", label.text);
            self.error(label.span.start, message);
        }
    }

    // ------------------------------------------------------ what is put in

    /// The part being checked is `levels` deeper in its body than what holds it.
    pub fn deeper(&mut self, levels: u32) {
        let takes = &mut self.cx.takes;
        takes.depth += levels;
        takes.deepest = takes.deepest.max(takes.depth);
    }

    pub fn shallower(&mut self, levels: u32) {
        self.cx.takes.depth -= levels;
    }

    /// A name of a def or a call of an inline function, in the body being
    /// checked. False where the body takes in too much with it for the
    /// value to be put in: what takes it in says so, once it is counted
    /// (`taken_in`).
    pub fn take(&mut self, what: Take, at: u32) -> bool {
        let least = self.least(what);
        let takes = &mut self.cx.takes;
        takes.least = takes.least.saturating_add(least);
        takes.uses.push(Use { what, at, depth: takes.depth, times: 1 });
        takes.least <= MAX_TAKEN_IN
    }

    /// The least a use takes in: itself, and for a def what its value does.
    /// What an inline function's body takes in is known once every body is
    /// checked.
    fn least(&self, what: Take) -> u32 {
        match what {
            Take::Def(id) => self.defs[id].taken.map_or(1, |taken| taken.total.saturating_add(1)),
            Take::Inline(_) => 1,
        }
    }

    /// A deferred call was checked, from the `from`th use of the body on:
    /// what it takes in counts where it is written out, not here.
    fn deferred_takes(&mut self, from: usize, least: u32, deepest: u32) {
        let takes = &self.cx.takes;
        let uses = from..takes.uses.len();
        let (depth, height) = (takes.depth, takes.deepest - takes.depth);
        let cost = takes.uses[from..].iter().fold(0u32, |cost, used| cost.saturating_add(self.least(used.what).saturating_mul(used.times)));
        let takes = &mut self.cx.takes;
        takes.least = least;
        takes.deepest = takes.deepest.max(deepest);
        if !uses.is_empty() {
            let defers = &mut self.scopes.last_mut().expect("a statement is in a block").defers;
            defers.push(Deferred { uses, cost, depth, height, times: 0, lift: 0 });
        }
    }

    /// A way out of the blocks from the `from`th open one on, at a
    /// statement `depth` deep: their deferred calls are written out there
    /// (reference 5.4), with what they take in.
    fn written_deferred(&mut self, from: usize, depth: u32) {
        let takes = &mut self.cx.takes;
        for deferred in self.scopes[from..].iter_mut().flat_map(|scope| &mut scope.defers) {
            deferred.times += 1;
            deferred.lift = deferred.lift.max(depth.saturating_sub(deferred.depth));
            takes.least = takes.least.saturating_add(deferred.cost);
            takes.deepest = takes.deepest.max(depth + deferred.height);
        }
    }

    /// The end of a block, where control falls off it: its deferred calls
    /// are written out there, unless its last statement leaves it.
    pub fn falls_off(&mut self, stmts: &[Stmt]) {
        if !hir::exits(stmts) {
            self.written_deferred(self.scopes.len() - 1, self.cx.takes.depth + 1);
        }
    }

    /// What a body takes in, counted through what its defs and inline
    /// functions take in (reference 2.12): a use counts one and what the
    /// value or body put in takes in, is one deeper than the deepest in
    /// it, and nests what is put in as deep as it is itself. Over a limit
    /// is one error, at the use that goes over, and none where the body
    /// takes in what is refused: nothing more is said of that.
    fn taken_in(&mut self, takes: &Takes, body: &dyn Fn(&Self) -> String) -> Option<TakenIn> {
        let mut all = TakenIn { total: 0, deep: 0, nest: takes.deepest };
        for used in &takes.uses {
            // (a value stands where its name does, a body in its call)
            let (taken, around) = match used.what {
                Take::Def(id) => (self.defs[id].taken?, used.depth.saturating_sub(1)),
                Take::Inline(id) => (self.funcs[id.0 as usize].taken?, used.depth),
            };
            let total = all.total.saturating_add(taken.total.saturating_add(1).saturating_mul(used.times));
            let (deep, nest) = (taken.deep + 1, around + taken.nest);
            if deep > MAX_PUT_IN || total > MAX_TAKEN_IN || nest > MAX_DEPTH {
                let (what, name, advice) = match used.what {
                    Take::Def(id) => ("def", &self.defs[id].name, "write the number it comes to as its value"),
                    Take::Inline(id) => ("inline", &self.funcs[id.0 as usize].name, "declare it without inline"),
                };
                let message = if deep > MAX_PUT_IN {
                    format!("{what} '{name}' is put in {deep} deep here: {PUT_IN} are at most {MAX_PUT_IN} one inside another; {advice}")
                } else if total > MAX_TAKEN_IN {
                    format!(
                        "{} takes in more than {MAX_TAKEN_IN} {PUT_IN}, counted through what each takes in (here '{name}' is {} of them); {advice}",
                        body(self),
                        taken.total.saturating_add(1)
                    )
                } else {
                    format!(
                        "{what} '{name}' put in here nests {nest} deep: operators, calls, statements and blocks nest {MAX_DEPTH} deep at most, counted through the {PUT_IN} put in; {advice}"
                    )
                };
                self.error(used.at, message);
                return None;
            }
            all = TakenIn { total, deep: all.deep.max(deep), nest: all.nest.max(nest) };
        }
        Some(all)
    }

    /// A function as a message names it.
    fn shown_func(&self, f: usize) -> String {
        let info = &self.funcs[f];
        match info.name.strip_prefix("test:") {
            Some(test) => format!("test '{test}'"),
            None if info.inline => format!("inline '{}'", info.name),
            None => format!("function '{}'", info.name),
        }
    }

    /// The next inline function `f` calls, from its `from`th use on: the
    /// use after the call, the function, and where the call is.
    fn next_call(&self, f: usize, from: usize) -> Option<(usize, usize, u32)> {
        self.funcs[f].takes.uses.get(from..)?.iter().enumerate().find_map(|(i, used)| match used.what {
            Take::Inline(callee) => Some((from + i + 1, callee.0 as usize, used.at)),
            Take::Def(_) => None,
        })
    }

    /// What every function takes in, once every body is checked and before
    /// any is put in (reference 2.12), and the inline functions that call
    /// themselves. One walk of the calls of inline functions gives both:
    /// it comes to each function after the ones it calls, where what those
    /// take in is known, and finds the ones that call each other in a round
    /// (Tarjan's strongly connected components). The walk keeps its own
    /// list of where it is, so a long chain of calls costs it no stack.
    fn put_in(&mut self) {
        const NEW: u32 = u32::MAX;
        let n = self.funcs.len();
        let said_from = self.diagnostics.len();
        // When each function was first reached, and the earliest reached
        // that its calls lead back to
        let (mut reached, mut back) = (vec![NEW; n], vec![0; n]);
        // The functions reached whose round is not closed yet
        let (mut open, mut is_open) = (Vec::new(), vec![false; n]);
        // The round each function that calls itself is in, by its first
        let mut round = vec![NEW; n];
        let mut walk: Vec<(usize, usize)> = Vec::new();
        let mut count = 0;
        for root in 0..n {
            if reached[root] != NEW {
                continue;
            }
            walk.push((root, 0));
            while let Some(&(f, from)) = walk.last() {
                if reached[f] == NEW {
                    (reached[f], back[f]) = (count, count);
                    count += 1;
                    open.push(f);
                    is_open[f] = true;
                }
                if let Some((next, callee, _)) = self.next_call(f, from) {
                    walk.last_mut().unwrap().1 = next;
                    if reached[callee] == NEW {
                        walk.push((callee, 0));
                    } else if is_open[callee] {
                        back[f] = back[f].min(reached[callee]);
                    }
                    continue;
                }
                walk.pop();
                if let Some(&(caller, _)) = walk.last() {
                    back[caller] = back[caller].min(back[f]);
                }
                if back[f] != reached[f] {
                    continue;
                }
                // The functions reached from `f` on that lead back to it are
                // one round; alone, it calls itself or it does not
                let first = open.iter().rposition(|&g| g == f).expect("the function is open");
                let alone = first + 1 == open.len()
                    && !self.funcs[f].takes.uses.iter().any(|u| matches!(u.what, Take::Inline(g) if g.0 as usize == f));
                for g in open.drain(first..) {
                    is_open[g] = false;
                    if !alone {
                        round[g] = f as u32;
                    }
                }
                if alone {
                    let takes = std::mem::take(&mut self.funcs[f].takes);
                    self.funcs[f].taken = self.taken_in(&takes, &|checker| checker.shown_func(f));
                    self.funcs[f].takes = takes;
                }
            }
        }
        // An inline function that calls itself, directly or through other
        // inline functions, would be put in without end (reference 3.5). Said
        // once for the functions of one such round, at the first of them.
        let mut said = vec![false; n];
        let mut tried = vec![NEW; n];
        let mut search = 0;
        for f in 0..n {
            if round[f] == NEW || said[f] {
                continue;
            }
            let mut from = 0;
            while let Some((next, callee, at)) = self.next_call(f, from) {
                from = next;
                search += 1;
                let Some(through) = self.leads_to(callee, f, &round, &mut tried, search) else { continue };
                let name = &self.funcs[f].name;
                let via = if through.is_empty() {
                    String::new()
                } else {
                    let names: Vec<String> = through.iter().map(|&g| format!("'{}'", self.funcs[g].name)).collect();
                    format!(" through {}", names.join(", "))
                };
                let message = format!(
                    "inline '{name}' calls itself{via}: its body would be put in at its own calls without end; declare it without inline"
                );
                self.error(at, message);
                said[f] = true;
                for g in through {
                    said[g] = true;
                }
                break;
            }
        }
        // (in the order written)
        self.diagnostics[said_from..].sort_by_key(|d| d.span.start);
    }

    /// The inline functions from `from` on that a call of `from` puts in
    /// before it reaches `to`: none where `from` is `to`. Every function
    /// between them is of the round of `to`, and each is tried once in a
    /// search (`tried` holds the search that tried it).
    fn leads_to(&self, from: usize, to: usize, round: &[u32], tried: &mut [u32], search: u32) -> Option<Vec<usize>> {
        if from == to {
            return Some(Vec::new());
        }
        if round[from] != round[to] {
            return None;
        }
        tried[from] = search;
        let mut path = vec![(from, 0)];
        while let Some(&(f, at)) = path.last() {
            let Some((next, callee, _)) = self.next_call(f, at) else {
                path.pop();
                continue;
            };
            path.last_mut().unwrap().1 = next;
            if callee == to {
                return Some(path.iter().map(|&(f, _)| f).collect());
            }
            if round[callee] == round[to] && tried[callee] != search {
                tried[callee] = search;
                path.push((callee, 0));
            }
        }
        None
    }

    /// What a name declared in a body means here, how many functions out
    /// it is declared (0: in this one), and where. The innermost block's
    /// is the name's, and in one block the one declared last.
    pub fn scoped(&self, name: &str) -> Option<(Named, usize, u32)> {
        let levels = std::iter::once(&self.scopes).chain(self.outer.iter().rev().map(|outer| &outer.scopes));
        for (level, scopes) in levels.enumerate() {
            for scope in scopes.iter().rev() {
                let variable = scope.names.iter().rev().find(|b| b.name == name);
                let func = scope.funcs.iter().rev().find(|f| f.name == name);
                let of = |b: &Binding| match b.def {
                    Some(def) => Named::Def(def),
                    None => Named::Local { local: b.local, loop_var: b.loop_var, param: b.param },
                };
                match (variable, func) {
                    (Some(b), Some(f)) if f.at > b.at => return Some((Named::Func(f.id), level, f.at)),
                    (Some(b), _) => return Some((of(b), level, b.at)),
                    (None, Some(f)) => return Some((Named::Func(f.id), level, f.at)),
                    (None, None) => {}
                }
            }
        }
        None
    }

    /// A `test` declaration: a test's statements are a function's, and a
    /// group's declarations are seen by the tests in it that follow them.
    fn test_tree(&mut self, decl: &'a Decl, prefix: &str, tests: &[TestFunc<'a>], next: &mut usize, keep: bool) {
        let ast = self.ast;
        let DeclKind::Test(test) = &decl.kind else { return };
        let is_test = |s: StmtId| matches!(&ast.stmt(s).kind, StmtKind::Item(d) if matches!(d.kind, DeclKind::Test(_)));
        let written = String::from_utf8_lossy(&test.name.bytes).into_owned();
        if !test.items.iter().any(|&s| is_test(s)) {
            let Some(leaf) = tests.get(*next) else { return };
            *next += 1;
            let func = self.test(&leaf.export, written, leaf.test, leaf.span);
            let mut nested = std::mem::take(&mut self.nested_done);
            if keep {
                self.program.funcs.push(func);
                self.program.funcs.append(&mut nested);
            }
            return;
        }
        // A group: no function, and a name of its own for what it declares
        let own: String = written.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let name = if prefix.is_empty() { own } else { format!("{prefix}__{own}") };
        let mut path = format!("test:{name}");
        let mut n = 1;
        while !self.test_paths.insert(path.clone()) {
            n += 1;
            path = format!("test:{name}~{n}");
        }
        let id = FuncId(self.funcs.len() as u32);
        self.funcs.push(FuncInfo {
            name: path.clone(),
            params: Vec::new(),
            result: TyId::UNIT,
            captures: None,
            home: 0,
            inline: false,
            takes: Takes::default(),
            taken: None,
        });
        let cx =
            FuncCx { id, path, own: own_names(ast, None, &test.items, decl.span), test: Some(written), group: true, ..FuncCx::default() };
        self.enter(cx, TyId::UNIT);
        let mut said = false;
        let mut out = Vec::new();
        for &item in &test.items {
            match &ast.stmt(item).kind {
                StmtKind::Item(inner) if matches!(inner.kind, DeclKind::Test(_)) => self.test_tree(inner, &name, tests, next, keep),
                StmtKind::Item(_) => self.statement(item, &mut out),
                _ => {
                    // Its statements are never run: they are checked, so
                    // that what they declare is known by name
                    if !said {
                        said = true;
                        self.error(
                            ast.stmt(item).span.start,
                            "a test that holds tests runs only them: move this statement into a test of its own",
                        );
                    }
                    self.statement(item, &mut out);
                }
            }
        }
        self.leave_nested();
    }

    /// The leaf tests of a `test` declaration, with the names they are
    /// exported under: a group's name, `__`, and the test's. `misplaced`
    /// gets the first statement of each group that holds tests and more.
    /// The tests with no name, groups among them, each where it is declared.
    fn empty_test_names(&self, decl: &'a Decl, found: &mut Vec<(u32, String)>) {
        let DeclKind::Test(test) = &decl.kind else { return };
        if test.name.bytes.is_empty() {
            found.push((decl.span.start, "a test's name is empty: give it one".to_string()));
        }
        for &item in &test.items {
            if let StmtKind::Item(inner) = &self.ast.stmt(item).kind {
                self.empty_test_names(inner, found);
            }
        }
    }

    fn collect_tests(&mut self, decl: &'a Decl, prefix: &str, shown: &str, out: &mut Vec<TestFunc<'a>>) {
        let DeclKind::Test(test) = &decl.kind else { return };
        let written = String::from_utf8_lossy(&test.name.bytes).into_owned();
        let own: String = written.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let name = if prefix.is_empty() { own } else { format!("{prefix}__{own}") };
        let shown = if shown.is_empty() { written } else { format!("{shown} > {written}") };
        let item = |s: StmtId| match &self.ast.stmt(s).kind {
            StmtKind::Item(decl) => Some(&**decl),
            _ => None,
        };
        let nested: Vec<&'a Decl> = test.items.iter().filter_map(|&s| item(s)).filter(|d| matches!(d.kind, DeclKind::Test(_))).collect();
        if nested.is_empty() {
            out.push(TestFunc { export: format!("test:{name}"), shown, test, span: decl.span });
            return;
        }
        for decl in nested {
            self.collect_tests(decl, &name, &shown, out);
        }
    }

    /// The value of a `def`, checked where it is first asked for.
    pub fn def_value(&mut self, id: usize) -> Option<hir::Expr> {
        match &self.defs[id].state {
            DefState::Done(value) => return value.clone(),
            DefState::Busy => return None,
            DefState::Pending(..) => {}
        }
        let DefState::Pending(value, at) = std::mem::replace(&mut self.defs[id].state, DefState::Busy) else { unreachable!() };
        let was = std::mem::replace(&mut self.constant, true);
        // (what the value takes in is its own, not the body's that names the def)
        let around = std::mem::take(&mut self.cx.takes);
        let mut expr = self.infer(value);
        let takes = std::mem::replace(&mut self.cx.takes, around);
        self.constant = was;
        // The defs it names are above it, so what they take in is known
        let said = self.diagnostics.len();
        let taken = self.taken_in(&takes, &|checker| format!("def '{}'", checker.defs[id].name));
        let over = self.diagnostics.len() > said;
        // A value that names something is no text to put in where the def
        // is named: the def is the number it comes to
        let named = self.names_something(value);
        self.def_named.insert(id, named);
        if let (true, Ty::Is(_), Some(number)) = (named, &expr.ty, self.constant_value(&expr)) {
            expr.kind = hir::ExprKind::Const(number);
        }
        let value = if over || expr.is_error() || self.holds_refused(expr.span) {
            None
        } else if self.is_constant(&expr) {
            Some(expr)
        } else if matches!(expr.ty, Ty::Lit(_)) || self.types().is_number(expr.ty()) || expr.ty() == TyId::BOOL {
            // (a number that is computed where the program runs)
            self.error(at, "def value must be a compile-time constant");
            None
        } else {
            self.unsupported(expr.span, "a def whose value is not a number");
            None
        };
        self.defs[id].taken = taken.filter(|_| value.is_some());
        self.defs[id].state = DefState::Done(value.clone());
        value
    }

    #[allow(clippy::too_many_arguments)]
    fn global(
        &mut self,
        id: GlobalId,
        name: &ast::Name,
        ty: Option<ast::TypeId>,
        value: Option<ExprId>,
        span: Span,
        export: Option<String>,
        at: u32,
    ) {
        let name_at = name.span.start;
        let name = name.text.as_str();
        let declared = ty.map(|ty| self.resolve_type(ty));
        let Some(value) = value else {
            match (ty, declared) {
                (Some(written), Some(declared)) if declared != TyId::ERROR => {
                    let zero = if self.types().is_float(declared) {
                        "0.0"
                    } else if declared == TyId::BOOL {
                        "false"
                    } else {
                        "0"
                    };
                    let written = self.ast.ty(written).span.text(self.source);
                    self.error(
                        name_at,
                        format!("a global takes a value: global {name}: {written} = {zero} (it may leave it out only if no value of its type can be written without an address)"),
                    );
                }
                (None, _) => self.error(name_at, "a global needs a type or a value"),
                _ => {}
            }
            return;
        };
        // (a value of a type of its own that is computed where the program
        // runs is no constant, whether or not the global's type takes it)
        let mut runs = false;
        let around = std::mem::take(&mut self.cx.takes);
        let expr = match declared {
            Some(ty) => {
                let value = self.infer(value);
                runs = !value.is_error() && matches!(value.ty, Ty::Is(_)) && self.constant_value(&value).is_none();
                self.coerce(value, ty, "")
            }
            None => {
                let expr = self.infer(value);
                self.defaulted(expr, Taken::Any)
            }
        };
        let takes = std::mem::replace(&mut self.cx.takes, around);
        let ty = expr.ty();
        self.globals[id.0 as usize].ty = declared.unwrap_or(ty);
        // (a value that takes in too much says so, and nothing more)
        let said = self.diagnostics.len();
        self.taken_in(&takes, &|_| format!("global '{name}'"));
        if self.diagnostics.len() > said || self.holds_refused(expr.span) {
            return;
        }
        if ty == TyId::ERROR {
            // A value of another type than the global's is still asked to
            // be a constant, and so is one that is refused and calls a function
            if runs || !matches!(expr.kind, hir::ExprKind::Error) || self.calls_function(value) {
                self.error(expr.span.start, "global initializer must be a compile-time constant");
            }
            return;
        }
        match self.constant_value(&expr) {
            Some(value) => {
                let ty = self.globals[id.0 as usize].ty;
                if self.types().val_type(ty).is_none() {
                    self.unsupported(span, "a global with no value");
                    return;
                }
                self.program.globals.push(hir::Global { name: name.to_string(), ty, value, export, at });
            }
            None => self.error(expr.span.start, "global initializer must be a compile-time constant"),
        }
    }

    // ------------------------------------------------------------------ types

    /// The type a type expression writes.
    /// The one named result of a signature, `-> (total: u32)`: a variable
    /// of a block body, which the function gives back.
    pub fn result_name(&self, sig: &'a ast::FuncSig) -> Option<&'a ast::Field> {
        match &self.ast.ty(sig.result?).kind {
            TypeKind::Composite(fields) => match fields.as_slice() {
                [one] if one.name.is_some() => Some(one),
                _ => None,
            },
            _ => None,
        }
    }

    /// The type a function gives: a result with a name is its type.
    pub fn result_type(&mut self, sig: &'a ast::FuncSig) -> TyId {
        match (self.result_name(sig), sig.result) {
            (Some(named), _) => self.resolve_type(named.ty),
            (None, Some(ty)) => self.resolve_type(ty),
            (None, None) => TyId::UNIT,
        }
    }

    /// The named result where the function returns with no value: it has
    /// to be assigned on every path there.
    pub fn read_result(&mut self, local: LocalId, at_return: &Assigned, at: u32) -> Option<hir::Expr> {
        let assigned = match at_return {
            None => true,
            Some(state) => state.has(local),
        };
        let variable = &self.locals[local.0 as usize];
        let ty = variable.ty;
        if !assigned {
            self.unassigned(local, at, "returning");
        }
        (ty != TyId::UNIT).then(|| hir::Expr { kind: hir::ExprKind::Local(local), ty: Ty::Is(ty), span: Span::new(at, at) })
    }

    pub fn resolve_type(&mut self, ty: ast::TypeId) -> TyId {
        let written = self.ast.ty(ty);
        match &written.kind {
            TypeKind::Prim { name, bound } => {
                let Some(prim) = Types::primitive(&name.text) else {
                    self.unsupported(written.span, &format!("the type {}", name.text));
                    return TyId::ERROR;
                };
                match bound {
                    None => prim,
                    Some(ast::Bound::Number(n)) => match &self.ast.expr(*n).kind {
                        ast::ExprKind::Int { negative: false, radix, digits } => {
                            match (u128::from_str_radix(digits, *radix), self.types().int(prim)) {
                                // (a type has no more values than its bits hold;
                                // with all of them it is the type)
                                (Ok(n), Some((bits, false))) if n > 1u128 << bits => {
                                    let message =
                                        format!("range bound {n} is too large for {}, which has {} values", name.text, 1u128 << bits);
                                    self.error(written.span.start, message);
                                    TyId::ERROR
                                }
                                (Ok(n), Some((bits, false))) if n == 1u128 << bits => prim,
                                (Ok(n), Some((_, false))) if n > 0 => self.program.types.ranged(prim, n as u64),
                                _ => {
                                    self.unsupported(written.span, "this ranged integer");
                                    TyId::ERROR
                                }
                            }
                        }
                        _ => {
                            self.unsupported(written.span, "this ranged integer");
                            TyId::ERROR
                        }
                    },
                    Some(_) => {
                        self.unsupported(written.span, "a ranged integer whose bound is a name or an expression");
                        TyId::ERROR
                    }
                }
            }
            TypeKind::Composite(fields) => match fields.as_slice() {
                [] => TyId::UNIT,
                [one] if one.name.is_none() => self.resolve_type(one.ty),
                _ => {
                    self.unsupported(written.span, "a struct or tuple type");
                    TyId::ERROR
                }
            },
            other => {
                let what = match other {
                    TypeKind::Named(_) => "a named type",
                    TypeKind::Apply { .. } => "a generic type",
                    TypeKind::Optional(_) => "an optional type",
                    TypeKind::Pointer { .. } | TypeKind::ManyPointer { .. } => "a pointer type",
                    TypeKind::Slice { .. } => "a slice type",
                    TypeKind::Array { .. } => "an array type",
                    TypeKind::Func { .. } => "a function type",
                    TypeKind::Prim { .. } | TypeKind::Composite(_) => unreachable!(),
                };
                self.unsupported(written.span, what);
                TyId::ERROR
            }
        }
    }

    // -------------------------------------------------------------- functions

    fn begin_function(&mut self, result: TyId) {
        self.outer.clear();
        self.locals.clear();
        self.let_values.clear();
        self.scopes.clear();
        self.scopes.push(Scope::default());
        self.frames.clear();
        self.deferring = None;
        self.state = Some(Flow::default());
        self.result = result;
    }

    fn function(&mut self, id: FuncId, decl: &'a Decl, export: Option<String>, span: Span) -> hir::Func {
        let DeclKind::Func(f) = &decl.kind else { unreachable!() };
        let info = &self.funcs[id.0 as usize];
        let (name, result) = (info.name.clone(), info.result);
        let types = info.params.clone();
        self.begin_function(result);
        let stmts: &[StmtId] = match &f.body {
            Body::Block(block) => &self.ast.block(*block).stmts,
            Body::Arrow(_) => &[],
        };
        self.cx = FuncCx {
            id,
            path: name.clone(),
            own: own_names(self.ast, Some(&f.sig), stmts, decl.span),
            inline: f.inline,
            ..FuncCx::default()
        };
        let (params, body) = self.signature_and_body(f, &types, result, decl.span);
        self.funcs[id.0 as usize].takes = std::mem::take(&mut self.cx.takes);
        hir::Func {
            id,
            inline: f.inline,
            stmts: std::mem::take(&mut self.cx.stmts),
            of_test: false,
            captures: Vec::new(),
            nested_in: None,
            name,
            params,
            locals: std::mem::take(&mut self.locals),
            result,
            body,
            ends: self.reached(),
            export,
            test: None,
            span,
        }
    }

    fn test(&mut self, name: &str, written: String, test: &'a ast::TestDecl, span: Span) -> hir::Func {
        // (a test is no function a call names: its number is its own)
        let id = FuncId(self.funcs.len() as u32);
        self.funcs.push(FuncInfo {
            name: name.to_string(),
            params: Vec::new(),
            result: TyId::UNIT,
            captures: None,
            home: 0,
            inline: false,
            takes: Takes::default(),
            taken: None,
        });
        let cx = FuncCx {
            id,
            path: name.to_string(),
            own: own_names(self.ast, None, &test.items, span),
            test: Some(written),
            ..FuncCx::default()
        };
        // The groups around it are set aside: it sees what they declare
        self.enter(cx, TyId::UNIT);
        self.scopes.push(Scope::default());
        self.flow.push(Vec::new());
        let body = self.statements(&test.items);
        self.falls_off(&body);
        self.end_scope();
        self.flow_said();
        let ends = self.reached();
        let (locals, cx) = self.leave_nested();
        hir::Func {
            inline: false,
            stmts: cx.stmts,
            id,
            of_test: true,
            captures: Vec::new(),
            nested_in: None,
            name: name.to_string(),
            params: 0,
            locals,
            result: TyId::UNIT,
            body,
            ends,
            export: None,
            test: Some(name.to_string()),
            span,
        }
    }

    pub fn new_local(&mut self, name: &str, ty: TyId, at: u32) -> LocalId {
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(hir::Local { name: name.to_string(), ty, at, temp: false, result: false });
        id
    }

    // ------------------------------------------------------------------- flow

    pub fn assign(&mut self, local: LocalId) {
        if let Some(state) = &mut self.state {
            state.assign(local);
        }
    }

    /// Whether control goes on from here.
    pub fn reached(&self) -> bool {
        self.state.as_ref().is_some_and(|state| !state.trapped)
    }

    /// What was just checked traps wherever it runs.
    pub fn traps(&mut self) {
        if let Some(state) = &mut self.state {
            state.trapped = true;
        }
    }

    /// Whether the local has a value on every path to here.
    pub fn assigned(&self, local: LocalId) -> bool {
        match &self.state {
            None => true,
            // (a captured variable has its value from where the function is called)
            Some(state) => state.has(local) || self.cx.captures.iter().any(|c| c.local == local),
        }
    }

    /// What is assigned where either path may have been taken.
    pub(super) fn join(a: Assigned, b: Assigned) -> Assigned {
        match (a, b) {
            (None, other) | (other, None) => other,
            // (nothing comes from a path that traps)
            (Some(trap), other) | (other, Some(trap)) if trap.trapped => other,
            (Some(a), Some(b)) => {
                let assigned = a.assigned.iter().zip(&b.assigned).map(|(a, b)| *a && *b).collect();
                Some(Flow { assigned, trapped: false })
            }
        }
    }

    // ------------------------------------------------------------- statements

    /// A block's statements, in a scope of its own.
    pub fn block(&mut self, block: ast::BlockId) -> Vec<Stmt> {
        let ast = self.ast;
        self.deeper(1);
        self.scopes.push(Scope::default());
        let stmts = self.statements(&ast.block(block).stmts);
        self.falls_off(&stmts);
        self.end_scope();
        self.shallower(1);
        stmts
    }

    /// The blocks from the `from`th open one are left where `state` is
    /// what is assigned: their deferred calls run there, the last first,
    /// and read their variables as they are there. One that traps is the
    /// last thing that runs.
    fn leave(&mut self, from: usize, state: &mut Assigned) {
        let Some(state) = state else { return };
        let mut unassigned = Vec::new();
        for call in self.scopes[from..].iter_mut().rev().flat_map(|scope| scope.deferred.iter_mut().rev()) {
            call.reads.retain(|&(local, at)| {
                let assigned = state.has(local);
                if !assigned {
                    unassigned.push((local, at));
                }
                assigned
            });
            state.trapped |= call.traps;
        }
        unassigned.sort_by_key(|&(_, at)| at);
        for (local, at) in unassigned {
            self.unassigned(local, at, "reading it");
        }
    }

    pub fn end_scope(&mut self) {
        let mut state = self.state.take();
        self.leave(self.scopes.len() - 1, &mut state);
        self.state = state;
        let scope = self.scopes.pop().expect("a scope to end");
        // What its deferred calls take in, as often and as deep as written out
        for deferred in scope.defers {
            for used in &mut self.cx.takes.uses[deferred.uses] {
                used.times = used.times.saturating_mul(deferred.times);
                used.depth += deferred.lift;
            }
        }
        if let Some(parent) = self.scopes.last_mut() {
            // (the variables of its lets: a loop's variable is none)
            parent.ended.extend(scope.names.into_iter().filter(|b| !b.loop_var && !b.param && b.def.is_none()).map(|b| (b.name, b.at)));
            parent.ended.extend(scope.ended);
        }
    }

    pub fn statements(&mut self, stmts: &[StmtId]) -> Vec<Stmt> {
        let mut out = Vec::new();
        for &stmt in stmts {
            self.statement(stmt, &mut out);
        }
        out
    }

    /// A condition, with what is assigned where it is true and where it is
    /// false. `self.state` is left as it is after the condition, whichever
    /// it was.
    pub fn condition(&mut self, cond: &Cond) -> (hir::Expr, Assigned, Assigned) {
        match cond {
            Cond::Expr(e) => self.bool_condition(*e),
            Cond::Let { pattern, .. } => {
                self.unsupported(pattern.span, "if let");
                (hir::Expr::error(pattern.span), self.state.clone(), self.state.clone())
            }
        }
    }

    fn bool_condition(&mut self, e: ExprId) -> (hir::Expr, Assigned, Assigned) {
        let cond = self.infer(e);
        let (when_true, when_false) = self.take_branches();
        if cond.is_error() || cond.ty == Ty::Is(TyId::BOOL) {
            return (cond, when_true, when_false);
        }
        let shown = self.show_ty(&cond.ty);
        self.error(cond.span.start, format!("condition must be bool, not {shown}"));
        (hir::Expr::error(cond.span), when_true, when_false)
    }

    fn statement(&mut self, id: StmtId, out: &mut Vec<Stmt>) {
        self.deeper(1);
        self.statement_at(id, out);
        self.shallower(1);
    }

    fn statement_at(&mut self, id: StmtId, out: &mut Vec<Stmt>) {
        let ast = self.ast;
        let stmt = ast.stmt(id);
        let at = stmt.span.start;
        let declares = if matches!(stmt.kind, StmtKind::Let { .. }) { stmt.span.end } else { at };
        self.cx.stmts.push((at, stmt.span.end, declares));
        match &stmt.kind {
            StmtKind::Item(decl) => match &decl.kind {
                DeclKind::Test(_) => {}
                DeclKind::Func(f) => self.nested_function(decl, f),
                DeclKind::Def { name, value } if self.cx.test.is_some() => {
                    // A test's own def, from here to the end of the test.
                    // It takes any name, and is the name from here on.
                    let id = self.defs.len();
                    self.defs.push(Def { name: name.text.clone(), state: DefState::Pending(*value, decl.span.start), taken: None });
                    self.defs_above = id;
                    self.def_value(id);
                    self.defs_above = self.defs.len();
                    let local = LocalId(u32::MAX);
                    let binding =
                        Binding { name: name.text.clone(), local, at: name.span.start, loop_var: false, param: false, def: Some(id) };
                    self.scopes.last_mut().unwrap().names.push(binding);
                }
                DeclKind::Import(_) => self.unsupported(decl.span, "an import"),
                DeclKind::Data(_) => self.unsupported(decl.span, "data"),
                DeclKind::TypeFunc(f) => {
                    let inside = if self.cx.test.is_some() { "a test" } else { "a function" };
                    self.error(decl.span.start, format!("a generic type is declared at module level, not inside {inside}"));
                    // Known by name all the same, so that its uses say nothing more
                    self.scopes.last_mut().unwrap().funcs.push(NestedName { name: f.name.text.clone(), id: None, at: f.name.span.start });
                }
                _ => self.unsupported(decl.span, "a declaration in a body"),
            },
            StmtKind::Let { pattern, ty, value } => {
                let name = match &pattern.kind {
                    PatternKind::Name(name) => Some(name),
                    PatternKind::Discard => None,
                    PatternKind::Tuple(_) => {
                        if value.is_none() {
                            self.error(pattern.span.start, "a declaration without a value needs one variable name");
                        } else {
                            self.unsupported(pattern.span, "a pattern in a let");
                        }
                        return;
                    }
                };
                let declared = ty.map(|ty| self.resolve_type(ty));
                // (the constant a let with no type gives its variable)
                let mut constant = None;
                let value = match (declared, value) {
                    (Some(ty), Some(value)) => Some(self.check_to(*value, ty, "")),
                    (None, Some(value)) => {
                        let value = self.infer(*value);
                        if let Ty::Lit(set) = &value.ty {
                            constant = Some(set.clone());
                        }
                        Some(self.defaulted(value, Taken::Any))
                    }
                    (Some(_), None) => None,
                    (None, None) => {
                        self.error(pattern.span.start, "a declaration needs a type or a value");
                        return;
                    }
                };
                // A variable has the plain type of its value: a range is a
                // fact about a value, not a type to hold others in
                let ty = match declared {
                    Some(ty) => ty,
                    None => {
                        let ty = value.as_ref().map_or(TyId::ERROR, hir::Expr::ty);
                        self.program.types.base(ty)
                    }
                };
                let local = self.new_local(name.map_or("_", |n| n.text.as_str()), ty, name.map_or(0, |n| n.span.start));
                if let Some(name) = name {
                    self.bind(name, local, false);
                }
                if let (Some(value), Some(constant)) = (&value, constant) {
                    self.let_values.insert(local, (value.span, constant));
                }
                if let Some(mut value) = value {
                    self.assign(local);
                    if value.ty() != ty && !value.is_error() {
                        value = hir::Expr {
                            span: value.span,
                            ty: Ty::Is(ty),
                            kind: hir::ExprKind::Convert(hir::Conversion::Widen, Box::new(value)),
                        };
                    }
                    out.push(Stmt::Set(Place::Local(local), value));
                }
            }
            StmtKind::Assign { target, op, value } => {
                let target_expr = ast.expr(*target);
                let ast::ExprKind::Ident(name) = &target_expr.kind else {
                    self.unsupported(target_expr.span, "an assignment to a field, an element or memory");
                    self.infer(*value);
                    return;
                };
                let Some((place, ty)) = self.place(name) else {
                    self.infer(*value);
                    return;
                };
                match op {
                    AssignOp::Set => {
                        let value = self.check_to(*value, ty, "");
                        if let Place::Local(local) = place {
                            self.assign(local);
                        }
                        out.push(Stmt::Set(place, value));
                    }
                    AssignOp::Op(op) => {
                        let read = self.read_place(place, ty, name.span);
                        let value = self.compound(*op, read, *value, stmt.span);
                        out.push(Stmt::Set(place, value));
                    }
                }
            }
            StmtKind::Expr(e) => {
                // (in parentheses or not, an `if` that is a statement is
                // one: its branches have no value to agree on)
                let mut written = ast.expr(*e);
                // (the `if` is as deep as an expression is, with its parentheses)
                let mut levels = 1;
                while let ast::ExprKind::Paren(inner) = &written.kind {
                    written = ast.expr(*inner);
                    levels += 1;
                }
                match &written.kind {
                    ast::ExprKind::If { branches, else_block } => {
                        self.deeper(levels);
                        let stmt = self.if_statement(branches, *else_block);
                        self.shallower(levels);
                        out.push(stmt);
                    }
                    _ => {
                        let value = self.infer(*e);
                        let value = self.defaulted(value, Taken::Nothing);
                        out.push(Stmt::Expr(value));
                    }
                }
            }
            StmtKind::While { cond, body } => {
                // A loop owns its condition: a break there leaves the loop
                self.frames.push(Frame {
                    kind: FrameKind::Loop,
                    label: None,
                    breaks: Vec::new(),
                    broke: false,
                    continued: false,
                    scopes: self.scopes.len(),
                });
                let (cond, when_true, when_false) = self.condition(cond);
                self.state = when_true;
                let body = self.block(*body);
                let frame = self.frames.pop().unwrap();
                // The loop is left where the condition is false, or by a break
                self.state = frame.breaks.into_iter().fold(when_false, |state, at_break| Self::join(state, Some(at_break)));
                out.push(Stmt::While { cond, body });
            }
            StmtKind::Loop { label, body } => {
                self.label_is_new(label);
                let label = label.as_ref().map(|l| l.text.clone());
                self.frames.push(Frame {
                    kind: FrameKind::Loop,
                    label: label.clone(),
                    breaks: Vec::new(),
                    broke: false,
                    continued: false,
                    scopes: self.scopes.len(),
                });
                let body = self.block(*body);
                let frame = self.frames.pop().unwrap();
                self.state = frame.breaks.into_iter().fold(None, |state, at_break| Self::join(state, Some(at_break)));
                out.push(Stmt::Loop { label, body });
            }
            StmtKind::Do { label, body } => {
                self.label_is_new(label);
                let label = label.as_ref().map(|l| l.text.clone());
                self.frames.push(Frame {
                    kind: FrameKind::Do,
                    label: label.clone(),
                    breaks: Vec::new(),
                    broke: false,
                    continued: false,
                    scopes: self.scopes.len(),
                });
                let body = self.block(*body);
                let frame = self.frames.pop().unwrap();
                let end = self.state.take();
                self.state = frame.breaks.into_iter().fold(end, |state, at_break| Self::join(state, Some(at_break)));
                out.push(Stmt::Do { label, body });
            }
            StmtKind::For { index, value, iter, body } => self.for_loop(index.as_ref(), value, *iter, *body, out),
            StmtKind::Return { value, when } => {
                if self.deferring.is_some() {
                    self.error(at, "cannot return from inside a deferred expression");
                }
                let result = self.result;
                let named = self.cx.result;
                // The condition runs first, and holds where the value is
                // computed: what the value assigns is assigned where the
                // function returns, and nowhere past the statement
                let guard = when.map(|c| self.bool_condition(c));
                if let Some((_, when_true, _)) = &guard {
                    self.state = when_true.clone();
                }
                let value = match value {
                    Some(value) => Some(self.check_to(*value, result, "")),
                    None => {
                        if result != TyId::UNIT && result != TyId::ERROR && named.is_none() {
                            let shown = self.show(result);
                            self.error(at, format!("return needs a value: the function returns {shown}"));
                        }
                        None
                    }
                };
                let mut at_return = self.state.clone();
                // A bare return gives the named result back, as it is there
                let value = match (value, named) {
                    (None, Some(local)) => self.read_result(local, &at_return, at),
                    (value, _) => value,
                };
                self.leave(0, &mut at_return);
                self.written_deferred(0, self.cx.takes.depth);
                let (when, after) = match guard {
                    Some((cond, _, when_false)) => (Some(cond), when_false),
                    None => (None, None),
                };
                self.state = after;
                out.push(Stmt::Return { value, when });
            }
            StmtKind::Break { label, when } => {
                let frame = match label {
                    None => self.frames.len().checked_sub(1),
                    Some(label) => self.frames.iter().rposition(|f| f.label.as_deref() == Some(&label.text)),
                };
                let when = when.map(|c| self.when(c));
                let Some(frame) = frame else {
                    match label {
                        None if self.cx.nested.is_some() => self.error(at, "cannot break out of a nested function"),
                        None => self.error(at, "cannot break outside a loop or do"),
                        Some(label) if self.names_outside(&label.text) => self.error(at, "cannot break out of a nested function"),
                        Some(label) => {
                            self.error(label.span.start, format!("'{}' names no do block or loop around this break", label.text))
                        }
                    }
                    // (refused, it is no way on from here all the same)
                    if when.is_none() {
                        self.state = None;
                    }
                    return;
                };
                if self.deferring.is_some_and(|inside| frame < inside) {
                    // (it is no way on from here all the same)
                    self.error(at, "cannot break out of a deferred expression");
                }
                // What is assigned where it breaks: where its condition is true
                let mut at_break = match &when {
                    Some((_, when_true)) => when_true.clone(),
                    None => self.state.clone(),
                };
                self.leave(self.frames[frame].scopes, &mut at_break);
                self.written_deferred(self.frames[frame].scopes, self.cx.takes.depth);
                if let Some(state) = at_break {
                    self.frames[frame].breaks.push(state);
                }
                self.frames[frame].broke = true;
                if when.is_none() {
                    self.state = None;
                }
                out.push(Stmt::Break { frame: (self.frames.len() - 1 - frame) as u32, when: when.map(|(cond, _)| cond) });
            }
            StmtKind::Continue { label, when } => {
                let frame = match label {
                    None => self.frames.iter().rposition(|f| f.kind == FrameKind::Loop),
                    Some(label) => self.frames.iter().rposition(|f| f.label.as_deref() == Some(&label.text)),
                };
                let when = when.map(|c| self.when(c));
                let frame = match frame {
                    Some(frame) if self.frames[frame].kind == FrameKind::Loop => frame,
                    Some(_) => {
                        let label = label.as_ref().expect("a do is found by its name");
                        let message = format!(
                            "'{0}' is a do, which has no head to continue to: break {0} leaves it, and continue goes to the head of a loop",
                            label.text
                        );
                        self.error(label.span.start, message);
                        if when.is_none() {
                            self.state = None;
                        }
                        return;
                    }
                    None => {
                        match label {
                            Some(label) if self.names_outside(&label.text) => self.error(at, "cannot continue out of a nested function"),
                            Some(label) => {
                                self.error(label.span.start, format!("'{}' names no do block or loop around this continue", label.text))
                            }
                            None if self.cx.nested.is_some() => self.error(at, "cannot continue out of a nested function"),
                            None if self.frames.is_empty() => self.error(at, "cannot continue outside a loop"),
                            None => self.error(at, "cannot continue outside a loop: a do has no head to continue to, and break leaves it"),
                        }
                        if when.is_none() {
                            self.state = None;
                        }
                        return;
                    }
                };
                if self.deferring.is_some_and(|inside| frame < inside) {
                    // (it is no way on from here all the same)
                    self.error(at, "cannot continue out of a deferred expression");
                }
                let mut at_continue = match &when {
                    Some((_, when_true)) => when_true.clone(),
                    None => self.state.clone(),
                };
                self.leave(self.frames[frame].scopes, &mut at_continue);
                self.written_deferred(self.frames[frame].scopes, self.cx.takes.depth);
                self.frames[frame].continued = true;
                if when.is_none() {
                    self.state = None;
                }
                out.push(Stmt::Continue { frame: (self.frames.len() - 1 - frame) as u32, when: when.map(|(cond, _)| cond) });
            }
            StmtKind::Assert(cond) => {
                // Past an assert its condition is true
                let (cond, when_true, _) = self.bool_condition(*cond);
                // (and past one that is false as it is written, nothing runs)
                let never = matches!(cond.kind, hir::ExprKind::Const(Const::Bool(false)));
                self.state = when_true;
                if never {
                    self.traps();
                }
                out.push(Stmt::Assert { cond, offset: at });
            }
            StmtKind::Defer(e) => {
                // (in parentheses or not)
                let mut call = ast.expr(*e);
                while let ast::ExprKind::Paren(inner) = &call.kind {
                    call = ast.expr(*inner);
                }
                if !matches!(call.kind, ast::ExprKind::Call { .. }) {
                    self.error(call.span.start, "defer takes a call: defer f(x)");
                    return;
                }
                // The call runs where its block is left, not here: what it
                // assigns is not assigned here, and a variable it reads
                // needs its value there
                let before = self.state.clone();
                let outer = self.pending.replace(Vec::new());
                // (and nothing in it leaves it: no return, and no break or
                // continue of a loop around the defer)
                let was = self.deferring.replace(self.frames.len());
                // (and what it takes in, it takes in where it is written out)
                let takes = &mut self.cx.takes;
                let (from, least, deepest) = (takes.uses.len(), takes.least, std::mem::replace(&mut takes.deepest, takes.depth));
                let value = self.infer(*e);
                self.deferred_takes(from, least, deepest);
                let value = self.defaulted(value, Taken::Nothing);
                self.deferring = was;
                let reads = std::mem::replace(&mut self.pending, outer).unwrap_or_default();
                let traps = std::mem::replace(&mut self.state, before).is_some_and(|state| state.trapped);
                if let Some(scope) = self.scopes.last_mut() {
                    scope.deferred.push(DeferredCall { reads, traps });
                }
                out.push(Stmt::Defer(value));
            }
            StmtKind::PatternAssign { pattern, .. } => self.unsupported(pattern.span, "an assignment to a pattern"),
        }
    }

    /// The condition of a `when`: the statement is left where it is true,
    /// so what follows runs where it is false. Gives what is assigned where
    /// it is true.
    fn when(&mut self, e: ExprId) -> (hir::Expr, Assigned) {
        let (cond, when_true, when_false) = self.bool_condition(e);
        self.state = when_false;
        (cond, when_true)
    }

    /// Declares a variable's name in the innermost scope.
    fn bind(&mut self, name: &ast::Name, local: LocalId, loop_var: bool) {
        // A name is one variable to the end of its block: no block inside
        // declares it again
        // (nor has it the name of a global or a def of the module; a
        // function's name it may have, which it hides)
        let taken = self.taken(&name.text).filter(|(kind, _)| *kind != "a function of the module");
        if let Some(nested) = self.nested_named_before(&name.text, name.span.start) {
            let message = self.own_name_error(&name.text, nested);
            self.error(name.span.start, message);
            // (a nested function seen here stays the name)
            if self.lookup_nested(&name.text).is_some() {
                return;
            }
        } else if let Some((kind, first)) = taken {
            let first = first.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
            let result = match (self.scoped(&name.text), self.cx.result) {
                (Some((Named::Local { local, .. }, 0, _)), Some(result)) if local == result => {
                    format!(": '{0}' is a named result; assign it, {0} = …", name.text)
                }
                _ => String::new(),
            };
            let message = if loop_var {
                format!("'{}' is already declared: a loop variable cannot reuse the name of {kind}{first}", name.text)
            } else {
                format!("'{}' is already declared in this scope{first}{result}", name.text)
            };
            self.error(name.span.start, message);
            // (the name stays what had it, unless that is a function)
            if kind != "a nested function in scope" {
                return;
            }
        }
        self.scopes.last_mut().unwrap().names.push(Binding {
            name: name.text.clone(),
            local,
            at: name.span.start,
            loop_var,
            param: false,
            def: None,
        });
    }

    /// The variable a name assigns to, and its type.
    fn place(&mut self, name: &ast::Name) -> Option<(Place, TyId)> {
        if let Some(binding) = self.lookup_local(&name.text, name.span.start) {
            let (local, loop_var) = (binding.local, binding.loop_var);
            if loop_var {
                self.error(
                    name.span.start,
                    format!("cannot assign to '{}': a loop variable is read-only: copy it into a let to change it", name.text),
                );
                return None;
            }
            self.wrote(local);
            // A named result is declared where it is first assigned
            if self.cx.result == Some(local) && !self.cx.result_claimed {
                self.cx.result_claimed = true;
                self.locals[local.0 as usize].at = name.span.start;
            }
            return Some((Place::Local(local), self.locals[local.0 as usize].ty));
        }
        // (a nested function in scope is none either)
        if self.lookup_nested(&name.text).is_some() {
            self.error(name.span.start, format!("cannot assign to '{}': it is not a variable", name.text));
            return None;
        }
        match self.lookup_symbol(&name.text) {
            Some(Symbol::Global(id)) => Some((Place::Global(id), self.globals[id.0 as usize].ty)),
            Some(Symbol::Def(_) | Symbol::Func(_)) => {
                self.error(name.span.start, format!("cannot assign to '{}': it is not a variable", name.text));
                None
            }
            Some(Symbol::Other) => None,
            None => {
                let message = self.unknown_identifier(&name.text, name.span.start);
                self.error(name.span.start, message);
                None
            }
        }
    }

    fn if_statement(&mut self, branches: &[ast::IfBranch], else_block: Option<ast::BlockId>) -> Stmt {
        let mut out = Vec::new();
        let mut after: Assigned = None;
        for branch in branches {
            let (cond, when_true, when_false) = self.condition(&branch.cond);
            self.state = when_true;
            let body = self.block(branch.block);
            after = Self::join(after, self.state.take());
            self.state = when_false;
            out.push((cond, body));
        }
        let otherwise = match else_block {
            Some(block) => self.block(block),
            None => Vec::new(),
        };
        self.state = Self::join(after, self.state.take());
        Stmt::If { branches: out, otherwise }
    }

    fn for_loop(&mut self, index: Option<&ast::ForName>, value: &ast::ForName, iter: ExprId, body: ast::BlockId, out: &mut Vec<Stmt>) {
        // A loop owns its count: a break there leaves the loop, and a
        // continue computes the count again
        self.frames.push(Frame {
            kind: FrameKind::Loop,
            label: None,
            breaks: Vec::new(),
            broke: false,
            continued: false,
            scopes: self.scopes.len(),
        });
        let count = self.infer(iter);
        let count = self.defaulted(count, Taken::Bits32);
        let frame = self.frames.last_mut().unwrap();
        let (count_breaks, count_continues) = (frame.broke, frame.continued);
        frame.broke = false;
        let ty = count.ty();
        if ty != TyId::ERROR {
            match self.types().int(ty) {
                Some((bits, _)) if bits <= 32 => {}
                _ if self.types().is_number(ty) => {
                    let shown = self.show(ty);
                    self.error(count.span.start, format!("a loop count must be an integer of at most 32 bits, not {shown}"));
                }
                _ => self.unsupported(count.span, "a loop over elements"),
            }
        }
        if let Some(index) = index {
            if ty != TyId::ERROR {
                let name = value.name.as_ref().map_or("_", |n| n.text.as_str());
                self.error(
                    index.span.start,
                    format!(
                        "a count loop has one variable: for {name} in n counts, and an index is for an element loop over an array or slice"
                    ),
                );
            }
        }
        if value.by_ref {
            self.unsupported(value.span, "a loop variable by reference");
        }
        // The variable is below the count: a constant's, or its range's
        let below = match count.constant() {
            Some(Const::Int(n)) => u64::try_from(n).ok(),
            _ => self.types().bound(ty).map(|b| b - 1),
        };
        let var_ty = match below {
            Some(n) if n > 0 => self.program.types.ranged(TyId::U32, n),
            _ => TyId::U32,
        };
        self.scopes.push(Scope::default());
        // (it is declared after what its count keeps in locals)
        let var = self.new_local(value.name.as_ref().map_or("_", |n| n.text.as_str()), var_ty, self.ast.block(body).span.start);
        self.assign(var);
        if let Some(name) = &value.name {
            self.bind(name, var, true);
        }
        let entry = self.state.clone();
        let body = self.block(body);
        let frame = self.frames.pop().unwrap();
        self.end_scope();
        self.state = frame.breaks.into_iter().fold(entry, |state, at_break| Self::join(state, Some(at_break)));
        out.push(Stmt::For { var, count, body, breaks: frame.broke, count_breaks, count_continues });
    }
}
