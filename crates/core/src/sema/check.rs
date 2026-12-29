//! The checker: a syntax tree in, a checked program and what is wrong with
//! the source out. It walks each declaration once. Nothing is checked
//! speculatively and nothing recorded is taken back: an expression is
//! inferred from its operands up, and what meets it then gives a literal its
//! type (`expr.rs`).
//!
//! What this compiler does not do yet is said as such (`Severity::Unsupported`)
//! and stops the build: it never gives a wrong answer for it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use super::expr::Taken;
use super::flow::{Facts, Flow, Value, FIRST_MADE};
use super::hints::{Hints, Made, Shown};
use super::nested::{own_names, FuncCx, Outer};
use super::sums::{Side, Sums};
use super::values::MAX_REGISTERS;
use super::writes::{BlockAt, Capturing, Frozen, Written};

use super::consts::{Const, LitSet};
use super::hir::{self, FuncId, GlobalId, LocalId, Place, Program, Stmt, Ty};
use super::types::{TyId, Types};
use crate::diag::Diagnostic;
use crate::span::{LineIndex, Span};
use crate::syntax::ast::{self, AssignOp, Ast, Body, Cond, Decl, DeclKind, ExprId, ParamKind, PatternKind, StmtId, StmtKind, TypeKind};
use crate::syntax::parser::is_primitive;

/// A variable that holds a copy of a value in memory.
/// How a value is written to a place in memory, where it is written as
/// bytes and never held in registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// One `memory.fill`, or the stores of its constant
    Fill,
    /// From where it lies in memory: a copy
    Bytes,
}

pub struct Copied {
    /// What it is a copy of, as written
    pub of: String,
    /// The address the variable would hold with a `&` written there
    pub address: TyId,
    /// How to write that
    pub write: String,
}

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
    checker.tests = options.tests;
    checker.module(options);
    // (what is told once the whole module is checked)
    for (at, message) in std::mem::take(&mut checker.late_errors) {
        checker.error(at, message);
    }
    // Address 0 is null, and lies in the first page: a memory of no pages
    // holds no pointer and no slice (reference 2.5, 7.3)
    if let Some(hir::Memory { pages: 0, given: true, at, .. }) = checker.program.memory {
        if checker.addressed {
            checker.error(at, "pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`");
        }
    }
    // (one that no function's count looked at)
    if let Some(&at) = checker.unstored.first() {
        checker.unsupported(at, "this literal in memory");
    }
    Checked { program: checker.program, diagnostics: checker.diagnostics }
}

#[derive(Clone, Copy)]
pub(super) enum Symbol {
    Func(FuncId),
    Global(GlobalId),
    Def(usize),
    /// A `type`: its number among them
    Type(usize),
    /// A `data`: its number among them
    Data(usize),
    /// A declaration of a kind this compiler does not do yet
    Other,
}

/// A `type` declaration: resolved where it is first asked for.
pub(super) enum TypeState<'a> {
    Pending(&'a ast::TypeDecl, Span),
    /// Being resolved: a use of it now is the type inside itself
    Busy(&'a ast::TypeDecl, Span),
    Done(TyId),
}

pub(super) struct FuncInfo {
    pub name: String,
    pub params: Vec<TyId>,
    pub result: TyId,
    /// Its signature writes several results: they are filled by position
    pub several: bool,
    /// Of a nested function: the variables of the function around it that
    /// it uses, and whether it assigns each. Known once its body is checked.
    pub captures: Option<Vec<(LocalId, bool)>>,
    /// Of a nested function: how many functions and groups are around the
    /// one that declares it
    pub home: usize,
    pub inline: bool,
    /// The functions it calls, and where each call is
    pub calls: Vec<(FuncId, u32)>,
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
    /// Of a name declared again, which is refused: what had the name
    /// first, and where
    pub first: Option<(&'static str, Option<u32>)>,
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
    /// Where the binding of each name is among them, the last of a name:
    /// a block of many variables looks none up among all of them
    last: HashMap<String, usize>,
    /// The variables of the blocks that ended in this one, and where each was declared
    pub ended: Vec<(String, u32)>,
    /// The nested functions declared in the block so far
    pub funcs: Vec<NestedName>,
    /// The variables the block's deferred calls read that had no value
    /// where the `defer` is, and where each is read: they need one at
    /// every way out of the block
    pub deferred: Vec<(LocalId, u32)>,
    /// What its deferred calls write, where the block is left
    pub deferred_writes: Written,
    /// What comparisons had said where the block began
    pub known: Option<Facts>,
}

impl Scope {
    /// Declares a name in the block.
    pub fn bind(&mut self, binding: Binding) {
        self.last.insert(binding.name.clone(), self.names.len());
        self.names.push(binding);
    }

    /// The variable of a name in the block: the one declared last.
    pub fn named(&self, name: &str) -> Option<&Binding> {
        self.last.get(name).map(|&at| &self.names[at])
    }
}

/// A nested function's name in the block that declares it. One refused as
/// a function is known by its name alone.
pub struct NestedName {
    pub name: String,
    pub id: Option<FuncId>,
    pub at: u32,
}

/// Which locals are assigned at a place in a body, and what is known of
/// their values there; `None` where control does not reach it.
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
    /// While the value a function with several results gives back is
    /// looked at: its fields fill the results in order
    pub results_in_order: bool,
    /// While the types of a signature are resolved: the signature. A
    /// length there reads none of its parameters.
    pub signature: Option<&'a ast::FuncSig>,
    /// While the length of an array type is looked at: where it is
    /// written. A division by zero there is said of the length.
    pub length_at: Option<u32>,
    /// While a length is looked at: it asked for the size of a type that
    /// is still being resolved, which is said of it
    pub sizeless: bool,
    /// A parameter of the signature was named where it has no value, and
    /// nothing is said of it yet: the length that names it says it
    pub unsaid: bool,
    /// The type each branch of an `if` had before the branches agreed,
    /// by where it is: said where an `if` among the branches of another
    /// does not agree with them
    pub branch_types: HashMap<Span, TyId>,
    pub funcs: Vec<FuncInfo>,
    pub globals: Vec<GlobalInfo>,
    pub defs: Vec<DefState>,
    /// The value each def is written with
    pub def_exprs: Vec<ExprId>,
    /// What each expression was inferred to be, for the count of a
    /// function's registers (`size`)
    pub seen: Vec<Option<super::size::Seen>>,
    /// The type of the variable each `x:` of a literal names, by where it is
    pub shorthand: HashMap<u32, TyId>,
    pub type_decls: Vec<TypeState<'a>>,
    /// In a `def` or a global's value: functions are not declared yet.
    pub constant: bool,
    /// There too: how many of the defs are declared above it.
    pub defs_above: usize,
    /// And how many of the globals.
    pub globals_above: u32,
    /// The constant a `let` with no type was given, and where it is
    /// written, for a message about its type
    pub let_values: HashMap<LocalId, (Span, LitSet)>,
    /// The variables that hold a copy of a value in memory, as a `let` or
    /// a loop gave them: an error that refuses the copy says how to have
    /// its address
    pub copies: HashMap<LocalId, Copied>,
    /// The values of assignments that are written to memory as bytes
    pub stores: HashMap<ExprId, Stored>,
    /// The literals in memory of the function being checked whose stores
    /// were more than a function computes, and were not written out
    pub unstored: Vec<Span>,
    /// How many times each `[v; count]` repeats, by its count
    pub repeat_times: HashMap<ExprId, u32>,
    /// The types of the constants of the literals a function lays out in
    /// memory, which are bytes of its data and no part of its typed tree
    pub laid_types: HashMap<Span, TyId>,
    /// An assignment writes a part of its variable
    pub writing_part: bool,
    /// While the types are declared: the sequences in memory to look at
    /// once they all are (where, as written, of what, whether a zero
    /// ends it)
    pub sequence_checks: Option<Vec<(u32, String, TyId, bool)>>,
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
    /// The type of the last value that was given to a place of a type
    /// written, as it was before it was given
    pub given: Option<TyId>,
    /// The blocks whose statements are being checked, the innermost last
    pub blocks: Vec<BlockAt<'a>>,
    /// In a nested function: what can have written what it takes
    pub capturing: Option<Capturing>,
    /// In a deferred call: what it reads where its block is left
    pub frozen: Option<Frozen>,
    /// What the comparison just made says where it holds, and where it
    /// does not
    pub said: Option<(Assigned, Assigned)>,
    /// The operands of the comparison being checked, each as the sum it
    /// was where it was computed
    pub comparing: Option<(Side, Side)>,
    /// The sums of the function being checked
    pub sums: Sums,
    /// The number of the last value a write or a meeting of paths made
    pub made: Cell<Value>,
    /// How each value that took the place of another was made, for an
    /// error to say what ended a proof
    pub history: RefCell<HashMap<Value, Made>>,
    /// The statement being checked, and whether what is written now is
    /// what a loop writes in a later pass: what a write is put down to
    pub cause: (u32, bool),
    pub hints: Hints,
    /// The whole of the function being checked that is no nested one
    pub whole: Span,
    /// The type with its ranges of the literal last laid out that took
    /// the plain type
    pub laid_ranged: Option<TyId>,
    /// The ranged type a cast is written to, while the cast to its plain
    /// type is checked: what refuses that one names the type as written
    pub cast_as: Option<TyId>,
    /// The number of each register of a variable that a fact is about:
    /// by the variable, and which of its registers
    pub registers: HashMap<(u32, u32), u32>,
    /// After a condition is inferred: what is assigned where it is true and
    /// where it is false, if the two differ.
    pub branches: Option<(Assigned, Assigned)>,
    /// In a deferred call: the reads of variables that have no value yet
    pub pending: Option<Vec<(LocalId, u32)>>,
    pub result: TyId,
    /// What is known of the function being checked, and the functions
    /// around it where it is a nested one
    pub cx: FuncCx,
    pub outer: Vec<Outer<'a>>,
    /// The nested functions checked, of the module function being checked
    pub nested_done: Vec<hir::Func>,
    /// The nested functions refused their names, by where each name is
    pub refused_nested: std::collections::HashSet<u32>,
    /// The names the tests and their groups have in the test build
    test_paths: std::collections::HashSet<String>,
    /// While the type behind a pointer is resolved: a declared type that
    /// is being resolved may be named there
    pub behind_pointer: bool,
    /// The stand-in handed out for each declared type that names itself
    pub recs: HashMap<usize, TyId>,
    /// The `data` declarations, in the order written
    pub datas: Vec<super::memory::DataState>,
    /// The literal laid out for each expression, by where it is written
    pub cells: HashMap<(u32, u32, bool), hir::DataId>,
    /// The bytes of each string laid out
    pub strings: HashMap<hir::DataId, Vec<u8>>,
    /// The literals laid out with the type they have by default: a place
    /// that asks for another type would have given it
    pub open_cells: std::collections::HashSet<hir::DataId>,
    /// Of each: the type its literal is written with, for a message
    pub open_shown: HashMap<hir::DataId, String>,
    /// While the elements of a literal laid out are checked: the type a
    /// message says the literal is given to
    pub laid_in: Option<TyId>,
    /// The expression whose value meets the type of its place
    pub coerced: Option<ExprId>,
    /// How many literals being laid out the expression checked is in
    pub laying: u32,
    /// How many literals written `mut`, or given for a place that writes
    /// through them, the one being checked is inside: what a literal lays
    /// out apart is written with it, and needs no `mut` of its own
    pub covering: u32,
    /// While the value of a `data` is checked: a `mut` in it is no error
    pub in_data: bool,
    /// What `@` placed, by where it starts: where it ends, its turn among
    /// them, and its name. No two overlap, so what a new one overlaps is
    /// found beside where it would lie.
    pub placed: std::collections::BTreeMap<u64, (u64, u32, String)>,
    /// What is told once the module is checked, with where
    pub late_errors: Vec<(u32, String)>,
    /// A value of the program is an address or a slice, or holds one: its
    /// memory has the page that address 0, null, is in
    pub addressed: bool,
    /// Where the last cast of a place in memory is written: `p[1] as u32`
    /// How many members of a set (the elements of an array literal, the
    /// value of a repeat) the expression being checked is inside: what
    /// one lays out waits for what the set is given to
    pub agreeing: u32,
    /// A test build: its typed tree marks what the program is trusted with
    /// and the build checks (reference 12.5)
    pub tests: bool,
    /// What the parts of the literal being checked laid out so far, where
    /// it is one given a type: each has its turn when the literal is read
    pub meeting: Option<Vec<hir::DataId>>,
    /// How many elements of array literals laid out in memory the
    /// expression being checked is inside
    pub placing: u32,
    /// How many times a value took something from the place it is given
    /// to (a literal its type, a value a conversion), outside of what is
    /// inferred by itself
    pub took: u32,
    /// Where the part of a tuple literal being given its place starts
    pub part_at: Option<u32>,
    /// While the operator of a compound assignment is checked: a message
    /// shows it as it is written, `+=`
    pub compounding: bool,
    pub cast_place: Option<u32>,
    /// The cast written right after the `&` being checked, by where it
    /// starts
    pub under_address: Option<u32>,
    /// The index of the element an assignment writes, while its place is read
    pub writing: Vec<ExprId>,
    /// How many turns among the data are taken
    pub data_order: u32,
    /// The addresses of literals given no type, in the function being
    /// checked, and its strings: laid out where it ends (`settle_data`)
    pub fresh: Vec<hir::DataId>,
    /// Those of `fresh` that still wait (one that met a type since has
    /// had its turn)
    pub waiting: HashSet<hir::DataId>,
    pub unplaced: Vec<hir::DataId>,
    /// The strings that have met the type of their place
    pub met: HashSet<hir::DataId>,
    /// The value being read is an `if` that is the value of a branch
    pub branch_tail: bool,
    /// The branches being agreed are those of such an `if`
    pub nested_branches: bool,
    /// The types of its branches, where they did not agree: the `if`
    /// around it says so, of all of them
    pub disagreed: Option<Vec<String>>,
    /// The global whose value is being checked: its name and its type as written
    pub global_value: Option<(String, Option<String>)>,
    /// While a global's value is checked: the expressions known to be 0
    /// (true), or to be the address 0 only, as a `0x100000000:u64` is
    pub zeros: HashMap<u32, bool>,
    /// While a global's value is checked: the casts refused for the
    /// address 0, each with its error's place among the diagnostics, the
    /// cast's span, the pointer type and what is cast as it is shown
    pub nulls: Vec<(usize, Span, TyId, String)>,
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
            results_in_order: false,
            signature: None,
            length_at: None,
            sizeless: false,
            unsaid: false,
            branch_types: HashMap::new(),
            funcs: Vec::new(),
            globals: Vec::new(),
            defs: Vec::new(),
            def_exprs: Vec::new(),
            seen: vec![None; ast.exprs.len()],
            shorthand: HashMap::new(),
            type_decls: Vec::new(),
            constant: false,
            defs_above: 0,
            globals_above: 0,
            let_values: HashMap::new(),
            copies: HashMap::new(),
            stores: HashMap::new(),
            unstored: Vec::new(),
            repeat_times: HashMap::new(),
            laid_types: HashMap::new(),
            writing_part: false,
            sequence_checks: Some(Vec::new()),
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
            refused_nested: Default::default(),
            test_paths: Default::default(),
            behind_pointer: false,
            recs: HashMap::new(),
            datas: Vec::new(),
            cells: HashMap::new(),
            strings: HashMap::new(),
            open_cells: Default::default(),
            open_shown: HashMap::new(),
            writing: Vec::new(),
            data_order: 0,
            fresh: Vec::new(),
            waiting: HashSet::new(),
            unplaced: Vec::new(),
            met: HashSet::new(),
            branch_tail: false,
            nested_branches: false,
            disagreed: None,
            agreeing: 0,
            placing: 0,
            meeting: None,
            given: None,
            said: None,
            comparing: None,
            sums: Sums::default(),
            blocks: Vec::new(),
            capturing: None,
            frozen: None,
            made: Cell::new(FIRST_MADE),
            history: RefCell::new(HashMap::new()),
            cause: (u32::MAX, false),
            hints: Hints::default(),
            whole: Span::new(0, 0),
            laid_ranged: None,
            cast_as: None,
            registers: HashMap::new(),
            tests: false,
            took: 0,
            part_at: None,
            compounding: false,
            cast_place: None,
            under_address: None,
            in_data: false,
            laid_in: None,
            coerced: None,
            laying: 0,
            covering: 0,
            placed: Default::default(),
            late_errors: Vec::new(),
            addressed: false,
            global_value: None,
            zeros: HashMap::new(),
            nulls: Vec::new(),
        }
    }

    // ------------------------------------------------------------ diagnostics

    pub fn error(&mut self, at: u32, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic::error(Span::new(at, at), message));
    }

    /// A function's name starts with a lower-case letter: a capitalised
    /// name is a type's.
    pub fn function_name(&mut self, f: &ast::FuncDecl) {
        let Some(name) = &f.name else { return };
        if name.text.starts_with(|c: char| c.is_ascii_uppercase()) {
            self.error(
                name.span.start,
                format!(
                    "a function's name starts with a lower-case letter: '{0}' is a type's name (a generic type is declared as func {0}(comptime T: type) -> type => ...)",
                    name.text
                ),
            );
        }
    }

    /// Says that the program uses what this compiler does not do yet.
    pub fn unsupported(&mut self, span: Span, what: &str) {
        self.diagnostics.push(Diagnostic::unsupported(span, what));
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
        let mut memory: Option<u32> = None;
        let mut exports: Vec<(String, u32, &'a Decl)> = Vec::new();
        let mut datas: Vec<(usize, &'a Decl)> = Vec::new();
        // What is said of a data whose name is declared already
        let mut twice: HashMap<*const Decl, Vec<Diagnostic>> = HashMap::new();
        for outer in &ast.decls {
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
                    if is_primitive(&name.text) {
                        self.error(decl.span.start, format!("'{}' is a primitive type's name: a function cannot take it", name.text));
                    }
                    let generic = f.sig.params.iter().any(|p| p.comptime || matches!(p.kind, ParamKind::Type { .. }));
                    if generic || f.sig.plain {
                        let what = if generic { "a generic function" } else { "a function type written without parentheses" };
                        self.unsupported(decl.span, what);
                        self.declare(name, Symbol::Other, at);
                        continue;
                    }
                    let id = FuncId(self.funcs.len() as u32);
                    if self.declare(name, Symbol::Func(id), at).is_some() {
                        continue;
                    }
                    self.funcs.push(FuncInfo {
                        name: name.text.clone(),
                        params: Vec::new(),
                        result: TyId::ERROR,
                        several: false,
                        captures: None,
                        home: 0,
                        inline: f.inline,
                        calls: Vec::new(),
                    });
                    let export = export.map(|written| written.unwrap_or_else(|| name.text.clone()));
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
                    if self.declare(name, Symbol::Global(id), at).is_some() {
                        continue;
                    }
                    self.globals.push(GlobalInfo { ty: TyId::ERROR });
                    globals.push((id, decl, export, at));
                }
                DeclKind::Def { name, value } => {
                    if export.is_some() {
                        self.unsupported(decl.span, "an exported def");
                    }
                    let id = self.defs.len();
                    if self.declare(name, Symbol::Def(id), at).is_some() {
                        continue;
                    }
                    self.defs.push(DefState::Pending(*value, decl.span.start));
                    self.def_exprs.push(*value);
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
                    let given = pages.is_some();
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
                    self.program.memory = Some(hir::Memory { pages, given, export, at });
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
                    if export.is_some() {
                        self.unsupported(decl.span, "an exported type");
                    }
                    if t.brand || t.extern_layout {
                        self.unsupported(decl.span, if t.brand { "a brand" } else { "an extern struct" });
                        self.declare(&t.name, Symbol::Other, at);
                        continue;
                    }
                    let id = self.type_decls.len();
                    if self.declare(&t.name, Symbol::Type(id), t.name.span.start).is_some() {
                        continue;
                    }
                    self.type_decls.push(TypeState::Pending(t, decl.span));
                }
                DeclKind::Enum(e) => {
                    self.unsupported(decl.span, "an enum");
                    self.declare(&e.name, Symbol::Other, at);
                }
                DeclKind::Data(d) => {
                    if export.is_some() {
                        self.unsupported(decl.span, "exported data");
                    }
                    let id = self.datas.len();
                    let said = self.diagnostics.len();
                    if self.declare(&d.name, Symbol::Data(id), decl.span.start).is_some() {
                        // (said in its turn among the data, after what the
                        // first of the name says of its value)
                        twice.insert(decl as *const Decl, self.diagnostics.split_off(said));
                        continue;
                    }
                    self.datas.push(super::memory::DataState::Pending);
                    datas.push((id, decl));
                }
                DeclKind::Export { .. } => self.unsupported(decl.span, "an export of an export"),
            }
        }
        // The tests' export names
        let mut test_funcs: Vec<TestFunc<'a>> = Vec::new();
        for decl in &tests {
            self.collect_tests(decl, "", "", &mut test_funcs);
        }
        self.test_paths = test_funcs.iter().map(|t| t.export.clone()).collect();
        // The types, in the order written: what is wrong with one is said once
        for id in 0..self.type_decls.len() {
            self.type_decl(id);
        }
        // (what a sequence in memory is of is looked at now that each is known)
        for (at, written, elem, terminated) in self.sequence_checks.take().unwrap_or_default() {
            self.sequence_check(at, &written, elem, terminated);
        }

        // 2. Signatures: a constant's value may call a function, which is
        // then no constant, and says so
        let mut said_of: HashMap<*const Decl, Vec<Diagnostic>> = HashMap::new();
        for (id, decl, export) in &funcs {
            let DeclKind::Func(f) = &decl.kind else { continue };
            let said = self.diagnostics.len();
            self.function_name(f);
            self.signature = Some(&f.sig);
            let mut params = Vec::new();
            for (i, param) in f.sig.params.iter().enumerate() {
                let ParamKind::Value { name, ty } = &param.kind else { continue };
                if let Some(name) = name {
                    let twice =
                        f.sig.params[..i].iter().any(|p| matches!(&p.kind, ParamKind::Value { name: Some(n), .. } if n.text == name.text));
                    if twice {
                        self.error(name.span.start, format!("parameter '{}' is declared twice", name.text));
                    }
                }
                let param = self.resolve_type(*ty);
                params.push(self.held(param, self.ast.ty(*ty).span.start));
            }
            self.registers_of_params(&params, &f.sig);
            let result = self.result_type(&f.sig);
            self.signature = None;
            // An exported function is given its addresses by the host,
            // which may give any number: they are checked where it is entered
            if export.is_some() && params.iter().any(|&param| self.types().holds_address(param)) {
                self.unsupported(decl.span, "the host contract: an exported function that takes an address");
            }
            let several = self.several_results(&f.sig);
            let info = &mut self.funcs[id.0 as usize];
            info.params = params;
            info.result = result;
            info.several = several;
            // (what is wrong with a signature is said in the order written)
            said_of.insert(*decl as *const Decl, self.diagnostics.split_off(said));
        }

        // 3. Constants and globals, in the order written
        self.constant = true;
        let mut global_at = 0;
        let mut data_at = 0;
        for outer in &ast.decls {
            let decl = match &outer.kind {
                DeclKind::Export { item, .. } => &**item,
                _ => outer,
            };
            match &decl.kind {
                DeclKind::Def { name, .. } => {
                    if let Some(Symbol::Def(id)) = self.lookup_symbol(&name.text) {
                        if matches!(self.defs[id], DefState::Pending(..)) {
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
                    self.settle_data();
                }
                DeclKind::Func(_) => {
                    if let Some(said) = said_of.get_mut(&(decl as *const Decl)) {
                        self.diagnostics.append(said);
                    }
                }
                DeclKind::Data(d) => {
                    if let Some(said) = twice.get_mut(&(decl as *const Decl)) {
                        self.diagnostics.append(said);
                    }
                    let Some((id, of)) = datas.get(data_at) else { continue };
                    if !std::ptr::eq(*of, decl) {
                        continue;
                    }
                    data_at += 1;
                    self.globals_above = global_at as u32;
                    self.data_decl(*id, d, decl.span);
                    self.globals_above = u32::MAX;
                    self.settle_data();
                }
                _ => {}
            }
        }
        self.constant = false;
        self.defs_above = self.defs.len();
        self.globals_above = u32::MAX;
        self.settle_data();

        // Two exports of one name would be one name for two things. A
        // global of several values is exported a wasm global a value, each
        // under the name with its part's suffix: size_w, size_h
        // (a global of many registers has as many names: each is looked up
        // in a set, not among all the names so far)
        let mut used: HashSet<String> = HashSet::new();
        let mut written: HashSet<&str> = HashSet::new();
        let global_of: HashMap<*const Decl, GlobalId> = globals.iter().map(|(id, of, ..)| (*of as *const Decl, *id)).collect();
        for (name, at, decl) in &exports {
            if name.starts_with("test:") {
                self.error(
                    *at,
                    format!("export name '{name}' begins with 'test:', which the test build gives its tests: give it another name"),
                );
            }
            let global = global_of.get(&(*decl as *const Decl)).map(|id| self.globals[id.0 as usize].ty);
            let names: Vec<String> = match global {
                Some(ty) => self.types().global_names(ty, name),
                None => vec![name.clone()],
            };
            let twice = {
                let mut own: HashSet<&str> = HashSet::with_capacity(names.len());
                names.iter().find(|n| !own.insert(n.as_str())).cloned()
            };
            if let Some(twice) = twice {
                self.error(
                    *at,
                    format!("export name '{twice}' is given to two parts of global '{name}': rename one of the fields whose names make it"),
                );
                used.extend(names);
                continue;
            }
            let taken =
                if written.contains(name.as_str()) { Some(name.clone()) } else { names.iter().find(|n| used.contains(*n)).cloned() };
            written.insert(name);
            let Some(taken) = taken else {
                used.extend(names);
                continue;
            };
            let example = match &decl.kind {
                DeclKind::Func(f) => format!("func {}(...)", f.name.as_ref().map_or("", |n| n.text.as_str())),
                DeclKind::Global { pattern, .. } => match &pattern.kind {
                    PatternKind::Name(name) => format!("global {}", name.text),
                    _ => "global ...".to_string(),
                },
                _ => "memory".to_string(),
            };
            self.error(*at, format!("export name '{taken}' is used twice: give one an explicit name, as in export \"{name}_2\" {example}"));
        }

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
                    self.settle_data();
                    self.program.funcs.push(func);
                    // Its nested functions follow it, in the order written
                    self.program.funcs.append(&mut self.nested_done);
                }
                DeclKind::Test(_) => {
                    // What is wrong in one test declaration is said in the
                    // order it is written
                    let said = self.diagnostics.len();
                    // (a build without the tests says nothing of them)
                    if !options.tests {
                        continue;
                    }
                    // (nothing of the function checked before it is around it)
                    self.begin_function(TyId::UNIT);
                    self.scopes.clear();
                    self.cx = FuncCx::default();
                    self.test_tree(decl, "", &test_funcs, &mut next_test, options.tests);
                    self.diagnostics[said..].sort_by_key(|d| d.span.start);
                }
                _ => {}
            }
        }
        self.inline_cycles();
        // The wasm module has at most 1000000 globals and 100000 exports: a
        // global held by value is a wasm global for each of its registers,
        // and an exported one an export for each. Going over is one error
        // for each, where the count goes over.
        let mut held: Vec<(u32, u64, Option<String>)> = Vec::new();
        let mut exported: Vec<(u32, u64, Option<String>)> = Vec::new();
        for (id, decl, export, _) in &globals {
            let DeclKind::Global { pattern, .. } = &decl.kind else { continue };
            let ty = self.globals[id.0 as usize].ty;
            let n = if ty == TyId::ERROR { 1 } else { self.types().count(ty) };
            let name = match &pattern.kind {
                PatternKind::Name(name) => name.text.as_str(),
                _ => "",
            };
            let shown = (n > 1).then(|| format!("{name}: {} is {n}", self.show(ty)));
            held.push((pattern.span.start, n, shown.clone()));
            if export.is_some() {
                exported.push((pattern.span.start, n, shown));
            }
        }
        for (_, at, decl) in &exports {
            if !matches!(decl.kind, DeclKind::Global { .. }) {
                exported.push((*at, 1, None));
            }
        }
        let limits = [
            (held, 1_000_000, "the program has more than 1000000 wasm globals", "keep a large value in memory, as data"),
            (
                exported,
                100_000,
                "the program exports more than 100000 wasm functions, globals and memories",
                "share a large value through memory, behind a pointer",
            ),
        ];
        for (mut uses, most, said, fix) in limits {
            uses.sort_by_key(|(at, ..)| *at);
            let mut total: u64 = 0;
            for (at, n, shown) in uses {
                total = total.saturating_add(n);
                if total > most {
                    let here = shown.map_or(String::new(), |shown| format!(" (here {shown})"));
                    self.error(at, format!("{said}, the most a wasm module has{here} — {fix}"));
                    break;
                }
            }
        }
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
            // Two functions, or two types: the second says where the first is
            let both_funcs =
                matches!((self.symbols[first].1, symbol), (Symbol::Func(_), Symbol::Func(_)) | (Symbol::Type(_), Symbol::Type(_)));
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
                    Ident(name) => matches!(self.lookup_symbol(&name.text), Some(Symbol::Func(_))),
                    Field { expr, name } => matches!(self.lookup_symbol(&name.text), Some(Symbol::Func(_))) || calls(expr),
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

    /// An inline function that calls itself, directly or through other
    /// inline functions, would be put in without end (reference 3.5). Said
    /// once for the functions of one such round, at the first of them.
    fn inline_cycles(&mut self) {
        let mut said = vec![false; self.funcs.len()];
        for f in 0..self.funcs.len() {
            if !self.funcs[f].inline || said[f] {
                continue;
            }
            let calls = self.funcs[f].calls.clone();
            for (callee, at) in calls {
                let mut seen = vec![false; self.funcs.len()];
                let Some(through) = self.leads_to(callee.0 as usize, f, &mut seen) else { continue };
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
    }

    /// The inline functions from `from` on that a call of `from` puts in
    /// before it reaches `to`: none where `from` is `to`.
    fn leads_to(&self, from: usize, to: usize, seen: &mut [bool]) -> Option<Vec<usize>> {
        if from == to {
            return Some(Vec::new());
        }
        if !self.funcs[from].inline || seen[from] {
            return None;
        }
        seen[from] = true;
        for &(callee, _) in &self.funcs[from].calls {
            if let Some(mut through) = self.leads_to(callee.0 as usize, to, seen) {
                through.insert(0, from);
                return Some(through);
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
                let variable = scope.named(name);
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
            let mut func = self.test(&leaf.export, written, leaf.test, leaf.span);
            func.title = Some(leaf.shown.clone());
            self.settle_data();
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
            several: false,
            captures: None,
            home: 0,
            inline: false,
            calls: Vec::new(),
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
        match &self.defs[id] {
            DefState::Done(value) => return value.clone(),
            DefState::Busy => return None,
            DefState::Pending(..) => {}
        }
        let DefState::Pending(value, at) = std::mem::replace(&mut self.defs[id], DefState::Busy) else { unreachable!() };
        // A def is one number or bool: a tuple is none, also one given a type
        let mut written = value;
        while let ast::ExprKind::Paren(inner) | ast::ExprKind::Annotation { expr: inner, .. } = &self.ast.expr(written).kind {
            written = *inner;
        }
        if matches!(self.ast.expr(written).kind, ast::ExprKind::Tuple(_)) {
            self.error(at, "def cannot hold a tuple: a def is one number or bool — write a def for each part");
            self.defs[id] = DefState::Done(None);
            return None;
        }
        let was = std::mem::replace(&mut self.constant, true);
        let expr = self.infer(value);
        self.constant = was;
        // A def that reads the length of a literal in memory is the
        // number: the literal is looked at for it, and is not laid out
        let mut names_data = false;
        expr.each(&mut |e| names_data |= matches!(e.kind, hir::ExprKind::Data(_) | hir::ExprKind::Cell { .. }));
        let expr = match expr.number().filter(|_| names_data && matches!(expr.ty, Ty::Is(_))) {
            Some(number) => hir::Expr { kind: hir::ExprKind::Const(number), ty: expr.ty, span: expr.span },
            None => expr,
        };
        let value = if expr.is_error() {
            None
        } else if self.is_constant(&expr) {
            Some(expr)
        } else if matches!(expr.ty, Ty::Lit(_)) || self.types().is_number(expr.ty()) || self.types().is_bool(expr.ty()) {
            // (a number that is computed where the program runs)
            self.error(at, "def value must be a compile-time constant");
            None
        } else if self.is_compound(expr.ty()) && !Self::open(&expr) {
            // (a struct made by its constructor is computed)
            self.error(at, "def value must be a compile-time constant");
            None
        } else {
            self.unsupported(expr.span, "a def whose value is not a number");
            None
        };
        self.defs[id] = DefState::Done(value.clone());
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
        let declared = ty.map(|ty| {
            let declared = self.resolve_type(ty);
            self.held(declared, self.ast.ty(ty).span.start)
        });
        let Some(value) = value else {
            match (ty, declared) {
                // A global that holds an address may have no value: it is
                // 0 until the program sets it
                (Some(_), Some(declared)) if declared != TyId::ERROR && self.types().needs_address(declared) => {
                    self.globals[id.0 as usize].ty = declared;
                    let zeros = self
                        .types()
                        .layout(declared)
                        .into_iter()
                        .map(|(_, scalar)| {
                            use super::consts::Const;
                            use super::types::TyKind;
                            hir::Init::Const(match self.types().kind(scalar) {
                                TyKind::F32 | TyKind::F64 => Const::Float(super::consts::Float::computed(0.0)),
                                TyKind::Bool => Const::Bool(false),
                                _ => Const::Int(num_bigint::BigInt::from(0)),
                            })
                        })
                        .collect();
                    self.addressed |= self.program.types.holds_address(declared);
                    let mut unset = Vec::new();
                    self.unset_parts(declared, name.to_string(), &mut unset);
                    self.program.globals.push(hir::Global { name: name.to_string(), ty: declared, value: zeros, export, at, unset });
                }
                (Some(written), Some(declared)) if declared != TyId::ERROR => {
                    let zero = self.empty_text(declared);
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
        self.global_value = Some((name.to_string(), ty.map(|ty| self.ast.ty(ty).span.text(self.source).to_string())));
        let expr = match declared {
            Some(ty) => self.check_to(value, ty, ""),
            None => {
                let expr = self.infer(value);
                let expr = self.defaulted(expr, Taken::Any);
                self.unranged(expr)
            }
        };
        self.global_value = None;
        // A cast of 0 where the whole value is what the global has with no
        // value written says to declare it with none
        for (said, cast, to, shown) in std::mem::take(&mut self.nulls) {
            let whole = self.ast.expr(self.ungrouped(value)).span == cast;
            let held = declared.or(whole.then_some(to));
            if held.is_some_and(|held| self.types().needs_address(held) && self.is_unset_value(value, held)) {
                let written = ty.map_or_else(|| self.show(to), |ty| self.ast.ty(ty).span.text(self.source).to_string());
                self.diagnostics[said].message = format!(
                    "cannot cast {shown} to {}: a plain pointer is never 0: declare the global with no value, global {name}: {written}, and set it before it is read",
                    self.show(to)
                );
            }
        }
        self.zeros.clear();
        let ty = expr.ty();
        self.globals[id.0 as usize].ty = declared.unwrap_or(ty);
        if ty == TyId::ERROR {
            // A value of another type than the global's is still asked to
            // be a constant, and so is one that is refused and calls a function
            if !matches!(expr.kind, hir::ExprKind::Error) || self.calls_function(value) {
                self.error(expr.span.start, "global initializer must be a compile-time constant");
            }
            return;
        }
        let mut values = Vec::new();
        if self.initial_values(&expr, &mut values) {
            let ty = self.globals[id.0 as usize].ty;
            if values.is_empty() {
                self.unsupported(span, "a global with no value");
                return;
            }
            self.addressed |= self.program.types.holds_address(ty);
            self.program.globals.push(hir::Global { name: name.to_string(), ty, value: values, export, at, unset: Vec::new() });
        } else {
            self.error(expr.span.start, "global initializer must be a compile-time constant");
        }
    }

    /// The plain pointers of a global declared with no value, for each
    /// register of its type: how a report names the one that is read
    /// before it is set (`gen`, `heap.items`, `ends[1]`).
    fn unset_parts(&self, ty: TyId, path: String, out: &mut Vec<Option<String>>) {
        use super::types::TyKind;
        match self.types().kind(ty).clone() {
            TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => out.push(Some(path)),
            TyKind::Tuple(fields) => {
                for (i, field) in fields.iter().enumerate() {
                    let part = match &field.name {
                        Some(name) => format!("{path}.{name}"),
                        None => format!("{path}.{i}"),
                    };
                    self.unset_parts(field.ty, part, out);
                }
            }
            TyKind::Array { len, elem } if self.types().count(elem) > 0 => {
                for i in 0..len {
                    self.unset_parts(elem, format!("{path}[{i}]"), out);
                }
            }
            _ => out.extend((0..self.types().count(ty)).map(|_| None)),
        }
    }

    /// Whether a value written for a global is what it has when it is
    /// declared with none: the zeros of its type, a refused 0 for a plain
    /// pointer among them. Only one that is plainly so.
    fn is_unset_value(&self, e: ExprId, ty: TyId) -> bool {
        use super::types::TyKind;
        let ast = self.ast;
        let e = self.ungrouped(e);
        if let ast::ExprKind::Annotation { expr, .. } = &ast.expr(e).kind {
            return self.is_unset_value(*expr, ty);
        }
        let parts = |args: &[ast::Arg], fields: &[super::types::Field]| {
            args.len() == fields.len()
                && args.iter().enumerate().all(|(i, arg)| {
                    let field = match &arg.name {
                        None => fields.get(i),
                        Some(name) => fields.iter().find(|f| f.name.as_deref() == Some(name.text.as_str())),
                    };
                    matches!((arg.value, field), (Some(value), Some(field)) if self.is_unset_value(value, field.ty))
                })
        };
        match (self.types().kind(ty), &ast.expr(e).kind) {
            (TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. }, kind) => {
                let cast = match kind {
                    ast::ExprKind::Cast { expr, .. } => self.ungrouped(*expr),
                    _ => e,
                };
                self.zeros.contains_key(&cast.0)
            }
            (TyKind::Slice { .. }, ast::ExprKind::Unary { op: ast::UnOp::Ref, operand }) => {
                matches!(&ast.expr(*operand).kind, ast::ExprKind::Array(elements) if elements.is_empty())
            }
            (TyKind::Slice { .. }, _) => false,
            (TyKind::Tuple(fields), ast::ExprKind::Tuple(args)) => parts(args, fields),
            (TyKind::Tuple(fields), ast::ExprKind::Call { callee, args }) => {
                matches!(ast.expr(*callee).kind, ast::ExprKind::TypeName(_)) && parts(args, fields)
            }
            (TyKind::Tuple(_), _) => false,
            (TyKind::Array { elem, .. }, ast::ExprKind::Repeat { value, .. }) => self.is_unset_value(*value, *elem),
            (TyKind::Array { elem, .. }, ast::ExprKind::Array(elements)) => elements.iter().all(|&part| self.is_unset_value(part, *elem)),
            (TyKind::Array { .. }, _) => false,
            _ => self.zeros.get(&e.0) == Some(&true),
        }
    }

    // ------------------------------------------------------------------ types

    /// The results a signature names, `-> (q: u32, r: u32)`: variables of a
    /// block body, which the function gives back.
    pub fn result_names(&self, sig: &'a ast::FuncSig) -> Vec<&'a ast::Field> {
        match sig.result.map(|ty| &self.ast.ty(ty).kind) {
            Some(TypeKind::Composite(fields)) if fields.iter().all(|f| f.name.is_some()) => fields.iter().collect(),
            _ => Vec::new(),
        }
    }

    /// The type a function gives: a result with a name is its type, and
    /// several are a tuple, or a struct where they have names.
    pub fn result_type(&mut self, sig: &'a ast::FuncSig) -> TyId {
        let Some(written) = sig.result else { return TyId::UNIT };
        let at = self.ast.ty(written).span.start;
        let mut over = at;
        let ty = match &self.ast.ty(written).kind {
            TypeKind::Composite(fields) if !fields.is_empty() && (fields.len() > 1 || fields[0].name.is_some()) => {
                let mut refused = false;
                for (i, field) in fields.iter().enumerate() {
                    let Some(name) = &field.name else { continue };
                    if fields[..i].iter().any(|f| f.name.as_ref().is_some_and(|n| n.text == name.text)) {
                        self.error(name.span.start, format!("result '{}' is declared twice", name.text));
                        refused = true;
                    }
                }
                if fields.iter().any(|f| f.name.is_some()) {
                    if let Some(unnamed) = fields.iter().find(|f| f.name.is_none()) {
                        let at = self.ast.ty(unnamed.ty).span.start;
                        self.error(at, "name every result or none: this result has no name, and another has one");
                        refused = true;
                    }
                }
                let mut out = Vec::with_capacity(fields.len());
                let mut registers = 0;
                for field in fields {
                    let ty = self.resolve_type(field.ty);
                    refused |= ty == TyId::ERROR;
                    // (the result that goes over is where it is said)
                    let before = registers;
                    registers += self.types().count(ty);
                    if before <= MAX_REGISTERS && registers > MAX_REGISTERS {
                        over = field.name.as_ref().map_or(self.ast.ty(field.ty).span.start, |name| name.span.start);
                    }
                    out.push(super::types::Field { name: field.name.as_ref().map(|n| n.text.clone()), ty });
                }
                if refused {
                    TyId::ERROR
                } else if let [one] = out.as_slice() {
                    one.ty
                } else {
                    self.program.types.tuple(out)
                }
            }
            _ => self.resolve_type(written),
        };
        let ty = self.held(ty, at);
        let registers = self.types().count(ty);
        if registers > MAX_REGISTERS {
            self.error(
                over,
                format!("the results are {registers} registers, more than the {MAX_REGISTERS} a wasm function gives back — give a large value back through a pointer"),
            );
            return TyId::ERROR;
        }
        ty
    }

    /// The named result where the function returns with no value: it has
    /// to be assigned on every path there.
    pub fn read_result(&mut self, at_return: &Assigned, at: u32) -> Option<hir::Expr> {
        let span = Span::new(at, at);
        let mut parts = Vec::new();
        for local in self.cx.results.clone() {
            let assigned = match at_return {
                None => true,
                Some(state) => state.assigned(local),
            };
            let variable = &self.locals[local.0 as usize];
            let ty = variable.ty;
            if !assigned && !self.cx.results_said.contains(&local) {
                let message = format!("'{}' may be unassigned here: assign it on every path before returning", variable.name);
                self.error(at, message);
                self.cx.results_said.push(local);
            }
            parts.push(hir::Expr { kind: hir::ExprKind::Local(local), ty: Ty::Is(ty), span });
        }
        let result = self.result;
        if self.types().is_unit(result) {
            return None;
        }
        if parts.len() == 1 {
            return parts.pop();
        }
        Some(hir::Expr { kind: hir::ExprKind::Tuple { parts, order: None, literal: None }, ty: Ty::Is(result), span })
    }

    /// The type a type expression writes.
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
                    Some(bound) => self.ranged_type(prim, &name.text, bound, written.span),
                }
            }
            TypeKind::Composite(fields) => match fields.as_slice() {
                [] => TyId::UNIT,
                [one] if one.name.is_none() => self.resolve_type(one.ty),
                _ => self.composite_type(fields, written.span),
            },
            TypeKind::Named(name) => self.named_type(name),
            TypeKind::Array { len, mut_after: false, of } => self.array_type(len, *of, written.span),
            TypeKind::Pointer { mutable, to } => self.pointer_type(*mutable, *to, written.span),
            TypeKind::ManyPointer { mutable, to } => self.many_type(*mutable, *to, written.span),
            TypeKind::Slice { mutable, of } => self.slice_type(*mutable, *of, written.span),
            other => {
                let what = match other {
                    TypeKind::Apply { .. } => "a generic type",
                    TypeKind::Optional(_) => "an optional type",
                    TypeKind::Array { .. } => "an array type with mut in it",
                    TypeKind::Func { .. } => "a function type",
                    TypeKind::Prim { .. }
                    | TypeKind::Composite(_)
                    | TypeKind::Named(_)
                    | TypeKind::Pointer { .. }
                    | TypeKind::ManyPointer { .. }
                    | TypeKind::Slice { .. } => unreachable!(),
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
        self.copies.clear();
        self.scopes.clear();
        self.scopes.push(Scope::default());
        self.frames.clear();
        self.deferring = None;
        self.state = Some(Flow::default());
        self.registers.clear();
        self.sums = Sums::default();
        self.history.borrow_mut().clear();
        self.hints = Hints::default();
        self.cause = (u32::MAX, false);
        self.blocks.clear();
        self.capturing = None;
        self.frozen = None;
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
        self.whole = decl.span;
        let (params, body) = self.signature_and_body(f, &types, result, span);
        self.finish_range_hints();
        let owner = format!("function '{}'", f.name.as_ref().map_or("anonymous", |n| n.text.as_str()));
        self.check_size(&owner, decl.span, self.counted(&f.body), &body, matches!(f.body, Body::Block(_)));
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
            ends: self.state.is_some(),
            export,
            test: None,
            title: None,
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
            several: false,
            captures: None,
            home: 0,
            inline: false,
            calls: Vec::new(),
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
        self.whole = span;
        let body = self.statements(&test.items);
        self.finish_range_hints();
        self.end_scope();
        let ends = self.state.is_some();
        let owner = format!("test \"{}\"", String::from_utf8_lossy(&test.name.bytes));
        self.check_size(&owner, span, super::size::Counted::Stmts(&test.items), &body, true);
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
            title: None,
            span,
        }
    }

    pub fn new_local(&mut self, name: &str, ty: TyId, at: u32) -> LocalId {
        let id = LocalId(self.locals.len() as u32);
        self.addressed |= self.program.types.holds_address(ty);
        self.locals.push(hir::Local {
            name: name.to_string(),
            ty,
            at,
            temp: false,
            result: false,
            plain_if_one: false,
            alone: false,
            reads: hir::Reads::All,
        });
        id
    }

    // ------------------------------------------------------------------- flow

    pub fn assign(&mut self, local: LocalId) {
        if let Some(state) = &mut self.state {
            state.assign(local);
        }
        // (what it held, it holds no more)
        let count = self.types().count(self.locals[local.0 as usize].ty) as u32;
        self.write(local, 0, count);
    }

    /// Whether the local has a value on every path to here.
    pub fn assigned(&self, local: LocalId) -> bool {
        match &self.state {
            None => true,
            // (a captured variable has its value from where the function is called)
            Some(state) => state.assigned(local) || self.cx.captures.iter().any(|c| c.local == local),
        }
    }

    /// What is assigned where either path may have been taken.
    pub(super) fn join(&self, a: Assigned, b: Assigned) -> Assigned {
        match (a, b) {
            (None, other) | (other, None) => other,
            (Some(a), Some(b)) => Some(a.meet(b, &|a, b| self.joined(a, b))),
        }
    }

    /// What holds where a condition is either of two that hold, or
    /// not both of two: `||` narrows only where it is false, and `&&`
    /// where it is true (reference, Ranged Integers), so what was said
    /// is what had been said `before` the condition.
    pub(super) fn either(&self, a: Assigned, b: Assigned, before: &Option<Facts>) -> Assigned {
        let mut met = self.join(a, b);
        if let (Some(met), Some(before)) = (&mut met, before) {
            met.facts.known_as(before);
        }
        met
    }

    /// A block begins: what comparisons say in it is known to its end
    /// (reference, Ranged Integers: Where a comparison holds).
    pub(super) fn block_begins(&mut self) {
        let known = self.state.as_ref().map(|state| state.facts.clone());
        if let Some(scope) = self.scopes.last_mut() {
            scope.known = known;
        }
    }

    /// A block ends: what was said in it is said no more, and its
    /// deferred calls have run.
    pub(super) fn block_ends(&mut self) {
        let Some(scope) = self.scopes.last_mut() else { return };
        let (known, written) = (scope.known.take(), std::mem::take(&mut scope.deferred_writes));
        if let (Some(state), Some(known)) = (&mut self.state, &known) {
            state.facts.known_as(known);
        }
        self.wrote_all(&written);
        if written.memory {
            self.memory_written();
        }
    }

    /// What is known where a `break` goes, from `state` where it is: what
    /// was said in the blocks it leaves is said no more, and their
    /// deferred calls have run.
    fn left(&mut self, from: usize, state: Assigned) -> Assigned {
        let mut state = state?;
        if let Some(known) = self.scopes[from..].iter().find_map(|scope| scope.known.as_ref()) {
            state.facts.known_as(known);
        }
        let mut written = Written::default();
        for scope in &self.scopes[from..] {
            written.add(&scope.deferred_writes);
        }
        if written.names.is_empty() && !written.memory {
            return Some(state);
        }
        let here = self.state.replace(state);
        self.wrote_all(&written);
        if written.memory {
            self.memory_written();
        }
        std::mem::replace(&mut self.state, here)
    }

    /// The number of a new value.
    pub(super) fn make(&self) -> Value {
        self.made.set(self.made.get() + 1);
        self.made.get()
    }

    // ------------------------------------------------------------- statements

    /// A block's statements, in a scope of its own.
    pub fn block(&mut self, block: ast::BlockId) -> Vec<Stmt> {
        let ast = self.ast;
        self.scopes.push(Scope::default());
        self.block_begins();
        let stmts = self.statements(&ast.block(block).stmts);
        self.block_ends();
        self.end_scope();
        stmts
    }

    /// The blocks from the `from`th open one are left where `state` is
    /// what is assigned: their deferred calls run there, and read their
    /// variables as they are there.
    fn leave(&mut self, from: usize, state: &Assigned) {
        let Some(state) = state else { return };
        let mut unassigned = Vec::new();
        for scope in &mut self.scopes[from..] {
            scope.deferred.retain(|&(local, at)| {
                let assigned = state.assigned(local);
                if !assigned {
                    unassigned.push((local, at));
                }
                assigned
            });
        }
        unassigned.sort_by_key(|&(_, at)| at);
        for (local, at) in unassigned {
            let name = self.locals[local.0 as usize].name.clone();
            self.error(at, format!("'{name}' may be unassigned here: assign it on every path before reading it"));
        }
    }

    pub fn end_scope(&mut self) {
        let state = self.state.clone();
        self.leave(self.scopes.len() - 1, &state);
        let scope = self.scopes.pop().expect("a scope to end");
        if let Some(parent) = self.scopes.last_mut() {
            parent.ended.extend(scope.names.into_iter().map(|b| (b.name, b.at)));
            parent.ended.extend(scope.ended);
        }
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
        if cond.is_error() || self.is_bool(&cond.ty) {
            return (cond, when_true, when_false);
        }
        let shown = self.show_ty(&cond.ty);
        self.error(cond.span.start, format!("condition must be bool, not {shown}"));
        (hir::Expr::error(cond.span), when_true, when_false)
    }

    pub(super) fn statement(&mut self, id: StmtId, out: &mut Vec<Stmt>) {
        let ast = self.ast;
        let stmt = ast.stmt(id);
        let at = stmt.span.start;
        let declares = if matches!(stmt.kind, StmtKind::Let { .. }) { stmt.span.end } else { at };
        self.cx.stmts.push((at, stmt.span.end, declares));
        // (what the statement writes is put down to it, and its
        // comparisons are the ones a `let` before it can hold a side of)
        self.cause = (at, false);
        self.statement_states(&stmt.kind);
        match &stmt.kind {
            StmtKind::Item(decl) => match &decl.kind {
                DeclKind::Test(_) => {}
                DeclKind::Func(f) => self.nested_function(decl, f),
                DeclKind::Def { name, value } if self.cx.test.is_some() => {
                    // A test's own def, from here to the end of the test.
                    // It takes any name, and is the name from here on.
                    let id = self.defs.len();
                    self.defs.push(DefState::Pending(*value, decl.span.start));
                    self.def_exprs.push(*value);
                    self.defs_above = id;
                    self.def_value(id);
                    self.defs_above = self.defs.len();
                    let local = LocalId(u32::MAX);
                    let binding = Binding {
                        name: name.text.clone(),
                        local,
                        at: name.span.start,
                        loop_var: false,
                        param: false,
                        def: Some(id),
                        first: None,
                    };
                    self.scopes.last_mut().unwrap().bind(binding);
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
                let declared = ty.map(|ty| {
                    let declared = self.resolve_type(ty);
                    self.held(declared, self.ast.ty(ty).span.start)
                });
                let name = match &pattern.kind {
                    PatternKind::Name(name) => Some(name),
                    PatternKind::Discard => None,
                    PatternKind::Tuple(_) => {
                        let Some(value) = value else {
                            self.error(pattern.span.start, "a declaration without a value needs one variable name");
                            return;
                        };
                        let value = match declared {
                            Some(ty) => self.check_to(*value, ty, ""),
                            None => {
                                let value = self.infer(*value);
                                self.defaulted(value, Taken::Any)
                            }
                        };
                        // (a `let` holds its value, whoever wrote the type)
                        let ty = match declared {
                            Some(_) => value.ty(),
                            None => self.held(self.types().base(value.ty()), pattern.span.start),
                        };
                        let mut takers = Vec::new();
                        self.let_pattern(pattern, ty, &mut takers);
                        if !value.is_error() {
                            out.push(Stmt::Unpack(takers, value));
                        }
                        return;
                    }
                };
                let mut constant = None;
                let mut given = None;
                let value = match (declared, value) {
                    (Some(ty), Some(value)) => {
                        self.given = None;
                        self.laid_ranged = None;
                        let value = self.check_to(*value, ty, "");
                        // (a plain type written takes the value's range as
                        // one with no type does: a ranged one has its own)
                        given = self.given.take().filter(|_| !value.is_error());
                        Some(value)
                    }
                    (None, Some(value)) => {
                        self.laid_ranged = None;
                        let value = self.infer(*value);
                        if let Ty::Lit(set) = &value.ty {
                            constant = Some((value.span, set.clone()));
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
                        let ty = self.program.types.base(ty);
                        // (a `let` holds its value, whoever wrote the type)
                        self.held(ty, pattern.span.start)
                    }
                };
                // `_` is no variable: its value is computed for what it does
                let Some(name) = name else {
                    if let Some(mut value) = value {
                        if value.ty() != ty && !value.is_error() && !self.is_compound(ty) && !self.types().same(value.ty(), ty) {
                            value = hir::Expr {
                                span: value.span,
                                ty: Ty::Is(ty),
                                kind: hir::ExprKind::Convert(hir::Conversion::Widen, Box::new(value)),
                            };
                        }
                        // A call's value is taken and let go, as by a
                        // pattern of `_`s: a call that is a statement is
                        // no value (what it writes back needs no block)
                        let count = self.types().count(value.ty()) as u32;
                        if matches!(value.kind, hir::ExprKind::Call(..)) && count > 0 {
                            out.push(Stmt::Unpack(vec![hir::Taker { count, to: None, widen: None }], value));
                        } else if !value.is_error() {
                            out.push(Stmt::Expr(value));
                        }
                    }
                    return;
                };
                let copy = value.as_ref().and_then(|value| self.copy_of(value, ty, &name.text));
                let local = self.new_local(&name.text, ty, name.span.start);
                self.locals[local.0 as usize].plain_if_one = true;
                self.bind(name, local, false);
                if let Some(copy) = copy {
                    self.copies.insert(local, copy);
                }
                if let Some(constant) = constant {
                    self.let_values.insert(local, constant);
                }
                if let Some(mut value) = value {
                    self.assign(local);
                    // (the variable has the plain type, and holds what it
                    // is given up to its first assignment)
                    if !value.is_error() {
                        let most = self.let_holds(local, &value, given);
                        // (a `let` that wrote no type: what ends a range
                        // it gave is said where the range is missed, and
                        // so is the type that a literal it holds had)
                        if declared.is_none() {
                            self.hints.let_ranges(local, most);
                            if let Some(ranged) = self.laid_ranged.take() {
                                self.hints.holds_ranged(local, ranged);
                            }
                        }
                    }
                    if value.ty() != ty && !value.is_error() {
                        if self.is_compound(ty) || self.types().same(value.ty(), ty) {
                            value.ty = Ty::Is(ty);
                        } else {
                            value = hir::Expr {
                                span: value.span,
                                ty: Ty::Is(ty),
                                kind: hir::ExprKind::Convert(hir::Conversion::Widen, Box::new(value)),
                            };
                        }
                    }
                    // (a range: whether anything after reads it whole)
                    if matches!(value.kind, hir::ExprKind::Range { .. }) {
                        self.locals[local.0 as usize].reads = self.reads_after(&name.text);
                    }
                    out.push(Stmt::Let(self.whole(Place::Local(local), ty), value));
                }
            }
            StmtKind::Assign { target, op, value } => {
                if let Some(place) = self.memory_target(*target) {
                    if place.is_error() {
                        self.infer(*value);
                        return;
                    }
                    let ty = place.ty();
                    let written = *value;
                    let value = match op {
                        AssignOp::Set => self.check_to(*value, ty, ""),
                        AssignOp::Op(op) => {
                            let read = hir::Expr { kind: hir::ExprKind::Stored, ty: Ty::Is(ty), span: place.span };
                            self.compound(*op, read, ty, *value, stmt.span)
                        }
                    };
                    // What is stored as bytes: a literal that is one byte
                    // over and over, of more parts than are stored one by
                    // one, and a value that lies in memory as the place
                    // holds it (reference 11.4)
                    if matches!(op, AssignOp::Set) && !value.is_error() {
                        let types = self.types();
                        if types.count(ty) > hir::MOST_MOVED && hir::literal_byte(types, &value).is_some() {
                            self.stores.insert(written, Stored::Fill);
                        } else if matches!(value.kind, hir::ExprKind::At { .. }) && types.same(value.ty(), ty) {
                            self.stores.insert(written, Stored::Bytes);
                        }
                    }
                    out.push(Stmt::Store(place, value));
                    // (what is read from memory after it is another value)
                    self.memory_written();
                    return;
                }
                let target_expr = ast.expr(*target);
                let part = !matches!(ungrouped(ast, *target), ast::ExprKind::Ident(_));
                self.writing_part = part;
                let found = self.target(*target);
                self.writing_part = false;
                let Some((place, ty)) = found else {
                    self.infer(*value);
                    return;
                };
                // (a variable assigned whole is no copy any more)
                if let (Place::Local(local), false) = (place.root, part) {
                    self.copies.remove(&local);
                }
                // A part is written to a variable that has a value
                if let (Place::Local(local), true) = (place.root, part) {
                    if !self.assigned(local) {
                        let name = self.locals[local.0 as usize].name.clone();
                        self.error(
                            target_expr.span.start,
                            format!("'{name}' may be unassigned here: assign the whole variable before writing a part"),
                        );
                        self.assign(local);
                    }
                }
                let (root, first, count) = (place.root, place.first, place.count);
                match op {
                    AssignOp::Set => {
                        self.given = None;
                        let value = self.check_to(*value, ty, "");
                        if let (Place::Local(local), false) = (place.root, part) {
                            self.assign(local);
                        }
                        out.push(Stmt::Set(place, value));
                    }
                    AssignOp::Op(op) => {
                        let read = self.infer(*target);
                        let value = self.compound(*op, read, ty, *value, stmt.span);
                        // (what an operator gives is of no type that a
                        // range written for the variable is known to take)
                        self.given = None;
                        out.push(Stmt::Set(place, value));
                    }
                }
                // (what the assignment computes is read before it: from its
                // end on, what was known of the registers it writes is not)
                self.cause = (at, false);
                let given = self.given.take();
                match root {
                    Place::Local(local) => {
                        self.hints.assigned(local, first, count, target_expr.span, given);
                        self.write(local, first, count);
                    }
                    Place::Global(global) => self.hints.global_written(global),
                }
            }
            StmtKind::Expr(e) => match &ast.expr(*e).kind {
                ast::ExprKind::If { branches, else_block } => {
                    let stmt = self.if_statement(branches, *else_block);
                    out.push(stmt);
                }
                _ => {
                    let value = self.infer(*e);
                    let value = self.defaulted(value, Taken::Nothing);
                    out.push(Stmt::Expr(value));
                }
            },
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
                self.loop_starts(Some(cond), *body);
                let (cond, when_true, when_false) = self.condition(cond);
                self.state = when_true;
                let body = self.block(*body);
                let frame = self.frames.pop().unwrap();
                // The loop is left where the condition is false, or by a break
                self.state = frame.breaks.into_iter().fold(when_false, |state, at_break| self.join(state, Some(at_break)));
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
                self.loop_starts(None, *body);
                let body = self.block(*body);
                let frame = self.frames.pop().unwrap();
                self.state = frame.breaks.into_iter().fold(None, |state, at_break| self.join(state, Some(at_break)));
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
                self.state = frame.breaks.into_iter().fold(end, |state, at_break| self.join(state, Some(at_break)));
                out.push(Stmt::Do { label, body });
            }
            StmtKind::For { index, value, iter, body } => self.for_loop(index.as_ref(), value, *iter, *body, at, out),
            StmtKind::Return { value, when } => {
                if self.deferring.is_some() {
                    self.error(at, "cannot return from inside a deferred expression");
                }
                let result = self.result;
                let named = !self.cx.results.is_empty();
                // The condition runs first, and holds where the value is
                // computed: what the value assigns is assigned where the
                // function returns, and nowhere past the statement
                let guard = when.map(|c| self.bool_condition(c));
                if let Some((_, when_true, _)) = &guard {
                    self.state = when_true.clone();
                }
                let value = match value {
                    Some(value) => Some(self.returned(*value)),
                    None => {
                        if !self.types().is_unit(result) && result != TyId::ERROR && !named {
                            let shown = self.show(result);
                            self.error(at, format!("return needs a value: the function returns {shown}"));
                        }
                        None
                    }
                };
                let at_return = self.state.clone();
                // A bare return gives the named result back, as it is there
                let value = match (value, named) {
                    (None, true) => self.read_result(&at_return, at),
                    (value, _) => value,
                };
                self.leave(0, &at_return);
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
                    return;
                };
                if self.deferring.is_some_and(|inside| frame < inside) {
                    // (it is no way on from here all the same)
                    self.error(at, "cannot break out of a deferred expression");
                }
                // What is assigned where it breaks: where its condition is true
                let at_break = match &when {
                    Some((_, when_true)) => when_true.clone(),
                    None => self.state.clone(),
                };
                self.leave(self.frames[frame].scopes, &at_break);
                let at_break = self.left(self.frames[frame].scopes, at_break);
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
                        return;
                    }
                };
                if self.deferring.is_some_and(|inside| frame < inside) {
                    // (it is no way on from here all the same)
                    self.error(at, "cannot continue out of a deferred expression");
                }
                let at_continue = match &when {
                    Some((_, when_true)) => when_true.clone(),
                    None => self.state.clone(),
                };
                self.leave(self.frames[frame].scopes, &at_continue);
                self.frames[frame].continued = true;
                if when.is_none() {
                    self.state = None;
                }
                out.push(Stmt::Continue { frame: (self.frames.len() - 1 - frame) as u32, when: when.map(|(cond, _)| cond) });
            }
            StmtKind::Assert(cond) => {
                // Past an assert its condition is true
                let (cond, when_true, _) = self.bool_condition(*cond);
                // (one that is never true is a trap: nothing is past it)
                let never = matches!(cond.known(), Some((Const::Bool(false), _)));
                self.state = if never { None } else { when_true };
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
                let around = self.freeze();
                let value = self.infer(*e);
                let value = self.defaulted(value, Taken::Nothing);
                self.frozen = around;
                // (what it writes is written where the block is left)
                let written = self.expr_writes(*e);
                if let Some(scope) = self.scopes.last_mut() {
                    scope.deferred_writes.add(&written);
                }
                self.deferring = was;
                let reads = std::mem::replace(&mut self.pending, outer).unwrap_or_default();
                self.state = before;
                // (and a variable is written where the code names what
                // writes it: reference, How long it lasts)
                self.cause = (at, false);
                self.wrote_all(&written);
                if written.memory {
                    self.memory_written();
                }
                // A constructor is written as a call, and makes a value only
                if let ast::ExprKind::Call { callee, .. } = &call.kind {
                    let callee = ast.expr(*callee);
                    if let ast::ExprKind::TypeName(name) | ast::ExprKind::Ident(name) = &callee.kind {
                        if matches!(self.visible_symbol(&name.text), Some(Symbol::Type(_)))
                            && self.lookup_local(&name.text, name.span.start).is_none()
                        {
                            self.error(
                                call.span.start,
                                format!("defer takes a call of a function: {}(...) makes a value, which nothing would take", name.text),
                            );
                            return;
                        }
                    }
                }
                if let Some(scope) = self.scopes.last_mut() {
                    scope.deferred.extend(reads);
                }
                out.push(Stmt::Defer(value));
            }
            StmtKind::PatternAssign { pattern, value } => self.pattern_assign(pattern, *value, out),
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
    pub(super) fn bind(&mut self, name: &ast::Name, local: LocalId, loop_var: bool) {
        // A name is one variable to the end of its block: no block inside
        // declares it again
        // (nor has it the name of a global or a def of the module; a
        // function's name it may have, which it hides)
        let taken = self.taken(&name.text).filter(|(kind, _)| *kind != "a function of the module");
        let mut redeclares = None;
        if let Some(nested) = self.nested_named_before(&name.text, name.span.start) {
            let message = self.own_name_error(&name.text, nested);
            self.error(name.span.start, message);
            // (a nested function seen here stays the name)
            if self.lookup_nested(&name.text).is_some() {
                return;
            }
        } else if let Some((kind, first_at)) = taken {
            let first = first_at.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
            let result = match self.scoped(&name.text) {
                Some((Named::Local { local, .. }, 0, _)) if self.cx.results.contains(&local) => {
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
            // (a def's name is its value wherever it is written)
            if kind == "a def" {
                return;
            }
            // The name is the new variable from here on all the same, and
            // a named result it had is not asked for again
            if let Some((Named::Local { local: result, .. }, 0, _)) = self.scoped(&name.text) {
                if self.cx.results.contains(&result) {
                    self.assign(result);
                }
            }
            redeclares = Some((kind, first_at));
        }
        self.scopes.last_mut().unwrap().bind(Binding {
            name: name.text.clone(),
            local,
            at: name.span.start,
            loop_var,
            param: false,
            def: None,
            first: redeclares,
        });
    }

    /// The variable a name assigns to, and its type.
    pub(super) fn place(&mut self, name: &ast::Name) -> Option<(Place, TyId)> {
        if let Some(binding) = self.lookup_local(&name.text, name.span.start) {
            let (local, loop_var) = (binding.local, binding.loop_var);
            if loop_var {
                // (a part of a copy of an element that can be written says how)
                let copy = self.copies.get(&local).filter(|copy| self.writing_part && self.types().writes(copy.address));
                let why = match copy {
                    Some(copy) => format!("a loop variable is a copy of the element: to change it in memory, {}", copy.write),
                    None => "a loop variable is read-only: copy it into a let to change it".to_string(),
                };
                self.error(name.span.start, format!("cannot assign to '{}': {why}", name.text));
                return None;
            }
            self.wrote(local);
            // A named result is declared where it is first assigned
            if self.cx.results.contains(&local) && !self.cx.results_claimed.contains(&local) {
                self.cx.results_claimed.push(local);
                self.locals[local.0 as usize].at = name.span.start;
            }
            return Some((Place::Local(local), self.locals[local.0 as usize].ty));
        }
        match self.lookup_symbol(&name.text) {
            Some(Symbol::Global(id)) => Some((Place::Global(id), self.globals[id.0 as usize].ty)),
            Some(Symbol::Def(_) | Symbol::Func(_) | Symbol::Type(_) | Symbol::Data(_)) => {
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
        let mut after: super::check::Assigned = None;
        for branch in branches {
            let (cond, when_true, when_false) = self.condition(&branch.cond);
            self.state = when_true;
            let body = self.block(branch.block);
            after = {
                let here = self.state.take();
                self.join(after, here)
            };
            self.state = when_false;
            out.push((cond, body));
        }
        let otherwise = match else_block {
            Some(block) => self.block(block),
            None => Vec::new(),
        };
        self.state = {
            let here = self.state.take();
            self.join(after, here)
        };
        Stmt::If { branches: out, otherwise }
    }

    fn for_loop(
        &mut self,
        index: Option<&ast::ForName>,
        value: &ast::ForName,
        iter: ExprId,
        body: ast::BlockId,
        at: u32,
        out: &mut Vec<Stmt>,
    ) {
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
        // (a literal is shown as written)
        let written = {
            let mut shown = Vec::new();
            self.branches_shown(&count, &mut shown);
            shown.pop().unwrap_or_default()
        };
        let float = matches!(&count.ty, Ty::Lit(set) if !set.is_int());
        // (the empty literal has no elements to loop over, of any type)
        let empty = matches!(&self.ast.expr(self.ungrouped(iter)).kind, ast::ExprKind::Array(elements) if elements.is_empty());
        let count = if empty && !count.is_error() {
            self.error(
                count.span.start,
                format!("cannot iterate over {written}: use a count, a slice, or a pointer to a fixed-size array"),
            );
            hir::Expr::error(count.span)
        } else {
            self.defaulted(count, Taken::Bits32)
        };
        let frame = self.frames.last_mut().unwrap();
        let (count_breaks, count_continues) = (frame.broke, frame.continued);
        frame.broke = false;
        // A sequence in memory is looped over element by element: a fixed
        // array that lies there as the `*[N]T` it is there
        let (count, elements) = self.sequence(count);
        let ty = count.ty();
        if let Some((elem, mutable, len)) = elements {
            self.frames.pop();
            if count_breaks || count_continues {
                self.unsupported(count.span, "a break or continue in what a loop is over");
            }
            return self.each_loop((index, value), count, (elem, mutable, len), body, at, out);
        }
        let of_count = self.side(&count);
        let shown_count = count.span;
        let name = value.name.as_ref().map_or("_", |n| n.text.as_str());
        // A count is a number, or a bool, which is none
        let counts = !float && (self.types().is_number(ty) || ty == TyId::BOOL);
        let mut var_ty = None;
        if ty == TyId::ERROR {
        } else if counts {
            if let Some(index) = index {
                self.error(
                    index.span.start,
                    format!(
                        "a count loop has one variable: for {name} in n counts, and an index is for an element loop over an array or slice"
                    ),
                );
            } else if value.by_ref {
                self.error(value.span.start, format!("a count loop has no elements to take the address of: for {name} in n counts"));
            }
            if !self.types().int(ty).is_some_and(|(bits, _)| bits <= 32) {
                let shown = self.show(ty);
                self.error(count.span.start, format!("a loop count must be an integer of at most 32 bits, not {shown}"));
            }
        } else {
            // An array held in registers, in a variable or written out
            // where it is looped over: its body says nothing more of it
            if value.by_ref && self.types().is_array(ty) {
                self.error(
                    count.span.start,
                    format!("for &{name} takes the address of each element: {written} is held in registers, which have no addresses"),
                );
            } else {
                let hint = self
                    .address_hint(&count, None, false)
                    .unwrap_or_else(|| ": use a count, a slice, or a pointer to a fixed-size array".to_string());
                self.error(count.span.start, format!("cannot iterate over {written}{hint}"));
            }
            var_ty = Some(TyId::ERROR);
        }
        // The variable is below the count: a constant's, or its range's
        let below = match count.known() {
            Some((Const::Int(n), _)) => u64::try_from(n).ok(),
            _ => self.types().bound(ty).map(|b| b - 1),
        };
        let var_ty = match (var_ty, below) {
            (Some(ty), _) => ty,
            (None, Some(n)) if n > 0 => self.program.types.ranged(TyId::U32, n),
            _ => TyId::U32,
        };
        self.scopes.push(Scope::default());
        // (it is declared after what its count keeps in locals)
        let var = self.new_local(value.name.as_ref().map_or("_", |n| n.text.as_str()), var_ty, self.ast.block(body).span.start);
        self.assign(var);
        match &value.name {
            Some(name) => {
                self.cx.loop_vars.push((var, name.span.start));
                self.bind(name, var, true);
            }
            // `_` is no name: no scope keeps a second one from being
            // declared while this one counts
            None => self.locals[var.0 as usize].alone = true,
        }
        // (the index of a loop that is over nothing is declared all the
        // same: its uses say nothing more)
        if let (TyId::ERROR, Some(ast::ForName { name: Some(name), .. })) = (var_ty, index) {
            let local = self.new_local(&name.text, TyId::ERROR, self.ast.block(body).span.start);
            self.assign(local);
            self.bind(name, local, true);
        }
        self.loop_starts(None, body);
        let entry = self.state.clone();
        // (the loop compares as it counts: in its body the variable is
        // below the count, as that was where the loop started)
        if let Some(count) = &of_count {
            self.counts_below(Some(var), count, (Shown::of(value.span), Shown::of(shown_count)));
        }
        let body = self.block(body);
        let frame = self.frames.pop().unwrap();
        self.end_scope();
        self.state = frame.breaks.into_iter().fold(entry, |state, at_break| self.join(state, Some(at_break)));
        if var_ty == TyId::ERROR {
            return;
        }
        out.push(Stmt::For { var, count, body, breaks: frame.broke, count_breaks, count_continues });
    }
}

impl<'a> Checker<'a> {
    /// `for x in xs` over a sequence in memory of `elem`s: `len` of them
    /// behind a pointer to an array.
    fn each_loop(
        &mut self,
        (index, value): (Option<&ast::ForName>, &ast::ForName),
        of: hir::Expr,
        (elem, mutable, len): (TyId, bool, Option<u32>),
        body: ast::BlockId,
        at: u32,
        out: &mut Vec<Stmt>,
    ) {
        if self.types().open(elem) {
            self.unsupported(of.span, "a type that names itself, read where it is declared");
        }
        let of_len = self.length_side(&of).or(len.map(|len| Side::of_number(u64::from(len))));
        let shown_of = of.span;
        // (a range that has a start is walked from its start to its end)
        if matches!(of.kind, hir::ExprKind::Range { start: Some(_), .. }) {
            self.unsupported(of.span, "a loop over a range that has a start");
        }
        self.frames.push(Frame {
            kind: FrameKind::Loop,
            label: None,
            breaks: Vec::new(),
            broke: false,
            continued: false,
            scopes: self.scopes.len(),
        });
        // The element by value, or its address, as writable as the sequence
        let var_ty = if value.by_ref { self.program.types.pointer(mutable, elem) } else { elem };
        // The index is below the length of a `*[N]T`
        let index_ty = match len {
            Some(n) if n > 0 => self.program.types.ranged(TyId::U32, n as u64),
            _ => TyId::U32,
        };
        self.scopes.push(Scope::default());
        let body_at = self.ast.block(body).span.start;
        // (an element that is `_` is not loaded, and has no variable)
        let var = value.name.as_ref().map(|name| self.new_local(&name.text, var_ty, body_at));
        let counter = index.map(|index| self.new_local(index.name.as_ref().map_or("_", |n| n.text.as_str()), index_ty, body_at));
        for (local, name) in [(counter, index.and_then(|index| index.name.as_ref())), (var, value.name.as_ref())] {
            let Some(local) = local else { continue };
            self.assign(local);
            if let Some(name) = name {
                self.cx.loop_vars.push((local, name.span.start));
                self.bind(name, local, true);
            }
        }
        // The variable holds a copy of its element
        if let (Some(var), Some(name), false) = (var, &value.name, value.by_ref) {
            if self.types().is_array(elem) || self.types().fields(elem).is_some() {
                let address = self.program.types.pointer(mutable, elem);
                let with_index = index.and_then(|index| index.name.as_ref()).map_or(String::new(), |index| format!("{}, ", index.text));
                let with_index = if index.is_some() && with_index.is_empty() { "_, ".to_string() } else { with_index };
                self.copies.insert(
                    var,
                    Copied { of: "the element".to_string(), address, write: format!("loop with for {with_index}&{}", name.text) },
                );
            }
        }
        self.loop_starts(None, body);
        let entry = self.state.clone();
        // (the loop compares as it counts: in its body the index is below
        // the length the sequence had where the loop started)
        if let Some(len) = &of_len {
            let shown = Shown::of(index.map_or(value.span, |index| index.span));
            self.counts_below(counter, len, (shown, Shown { span: shown_of, len: true }));
        }
        let body = self.block(body);
        let frame = self.frames.pop().unwrap();
        self.end_scope();
        self.state = frame.breaks.into_iter().fold(entry, |state, at_break| self.join(state, Some(at_break)));
        out.push(Stmt::Each { var, index: counter, of, elem, address: value.by_ref, body, breaks: frame.broke, at, body_at });
    }
}

/// What an expression is, through the parentheses around it.
fn ungrouped(ast: &Ast, mut e: ExprId) -> &ast::ExprKind {
    while let ast::ExprKind::Paren(inner) = &ast.expr(e).kind {
        e = *inner;
    }
    &ast.expr(e).kind
}
