//! The checker: a syntax tree in, a checked program and what is wrong with
//! the source out. It walks each declaration once. Nothing is checked
//! speculatively and nothing recorded is taken back: an expression is
//! inferred from its operands up, and what meets it then gives a literal its
//! type (`expr.rs`).
//!
//! What this compiler does not do yet is said as such (`Severity::Unsupported`)
//! and stops the build: it never gives a wrong answer for it.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

use super::amount::depends;
use super::expr::Taken;
use super::flow::{Facts, Flow, Moments, Registers, Value, When, FIRST_MADE};
use super::generics::{Generic, GivenNames, Instances};
use super::hints::{Cause, Hints, Made, Shown};
use super::imports::{known_as, Imported};
use super::modules::{Begun, Called, Module};
use super::names::{Kind, Names, Naming, Thing};
use super::nested::{own_names, test_names, FuncCx, Outer};
use super::noted::{Noted, Notes};
use super::offered::Offered;
use super::sums::{Compares, Side, Sums};
use super::values::{given_over, Need};
use super::warnings::Watched;
use super::writes::{Again, BlockAt, Capturing, Frozen, Run, Setting, Start};

use super::consts::{Const, LitSet};
use super::count::Count;
use super::hir::{self, FuncId, GlobalId, LocalId, Place, Program, Stmt, Ty};
use super::types::{Field, Fields, TyId, Types, NO_TYPE};
use super::unchecked::Unchecked;
use crate::diag::Diagnostic;
use crate::load::Sources;
use crate::order::{sort, sort_by_key};
use crate::span::Span;
use crate::syntax::ast::{self, AssignOp, Ast, Body, Cond, Decl, DeclKind, ExprId, ParamKind, PatternKind, StmtId, StmtKind, TypeKind};
use crate::syntax::lexer::Token;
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

const READ_ONLY_IMPORT: &str = "a global imported from the host is read-only (its value is the host's, given once)";

/// A value that is an error, in a program with no error.
pub(super) const REFUSED: &str = "the compiler refuses this value and does not know why: a mistake of the compiler's, not of the program";

/// A proof was asked of a number that only a generic's declaration has, in
/// a function that is compiled.
pub(super) const OPEN_OUTSIDE: &str =
    "a proof asks a number that only the declaration of a generic has: a mistake of the compiler's, not of the program";

#[cfg(test)]
thread_local! {
    /// What a test keeps from being said, as a mistake of the compiler's
    /// would: the errors with this in their message.
    pub(super) static UNSAID: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// A value that was refused while nothing was said of it: where it is, the
/// statement or declaration that it is in, and how much was said before it.
/// One of what is said there from then on may be its reason.
pub struct Silent {
    pub at: u32,
    pub within: Span,
    pub began: usize,
}

/// How a value is written to a place in memory, where it is written as
/// bytes and never held in registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// One `memory.fill`, or the stores of its constant
    Fill,
    /// From where it lies in memory: a copy
    Bytes,
}

/// A variable that holds a copy of a value in memory.
pub struct Copied {
    /// What it is a copy of, as written
    pub of: String,
    /// The address the variable would hold with a `&` written there
    pub address: TyId,
    /// How to write that
    pub write: String,
}

pub struct Options<'a> {
    /// Whether the `test` blocks are functions of the program.
    pub tests: bool,
    /// Where an index or a range that the program tests is taken for one
    /// that nothing proves (`compile_testing`)
    pub tested: &'a [u32],
    /// Where a name stands after a dot of which `offered` says what it could
    /// be
    pub asked: Option<u32>,
}

pub struct Checked {
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
    /// Where the program tests an index or a range that is proven
    pub untested: Vec<u32>,
    /// Where the program is taken at its word, in the order written
    pub unchecked: Vec<(u32, Unchecked)>,
    /// What each name in the source is
    pub names: Names,
    /// What could stand at `Options::asked`
    pub offered: Option<Offered>,
}

pub fn check(sources: &Sources, options: &Options) -> Checked {
    checked(sources, options, false)
}

/// As `check`, and the program says where each statement starts
/// (`Stmt::At`), which a source map is made of.
pub fn check_placed(sources: &Sources, options: &Options) -> Checked {
    checked(sources, options, true)
}

fn checked(sources: &Sources, options: &Options, placed: bool) -> Checked {
    let mut checker = Checker::new(sources);
    checker.says_where = placed;
    checker.tests = options.tests;
    checker.left_tested = options.tested.to_vec();
    checker.asked = options.asked;
    checker.all_modules(options.tests);
    // (what is told once the whole program is checked)
    let mut cells = std::mem::take(&mut checker.cells_outside);
    sort_by_key(&mut cells, |(at, _)| *at);
    // (one of a generic is said of its declaration, and of no instance)
    cells.dedup_by_key(|(at, _)| *at);
    let late = std::mem::take(&mut checker.late_errors);
    let shared = std::mem::take(&mut checker.shared_errors);
    for (at, message) in late.into_iter().chain(cells).chain(shared) {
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
    // (a proof that a number of a generic would give to code that is written)
    if let Some(at) = checker.open_outside.get() {
        checker.error(at, OPEN_OUTSIDE);
    }
    // (The same net for a value that was refused with nothing said: no
    // program should come to this. A value that is an error is no value to
    // lower or to lay out.)
    let said: Vec<(usize, u32)> = checker
        .diagnostics
        .iter()
        .enumerate()
        .filter(|(_, d)| d.severity != crate::diag::Severity::Warning)
        .map(|(i, d)| (i, d.span.start))
        .collect();
    // (in a program that is refused for something else, one that has no
    // reason where it is; in one that is not, any that is left in it)
    if !said.is_empty() {
        for Silent { at, within, began } in std::mem::take(&mut checker.silent) {
            let holds = |decl: &&Decl| (decl.span.start..decl.span.end).contains(&at);
            let within = match within.end {
                0 => checker.ast.decls.iter().find(holds).map_or(within, |decl| decl.span),
                _ => within,
            };
            if !said.iter().any(|&(i, said)| i >= began && (within.start..within.end).contains(&said)) {
                checker.error(at, REFUSED);
            }
        }
    }
    if checker.diagnostics.iter().all(|d| d.severity == crate::diag::Severity::Warning) {
        if let Some(at) = checker.refused_apart.or_else(|| checker.program.refused()) {
            checker.error(at, REFUSED);
        }
    }
    let names = checker.all_names();
    checker.warn_of_names(&names);
    checker.by_file();
    // One error for one mistake: what is said at a place is said there once,
    // also where a name like the unknown one is declared by then
    let mut said: HashSet<(u32, String)> = HashSet::new();
    let mut diagnostics = checker.diagnostics;
    diagnostics.retain(|d| {
        if !matches!(d.severity, crate::diag::Severity::Error) {
            return true;
        }
        let message = match (d.message.find(" — did you mean '"), d.message.rfind("'?")) {
            (Some(from), Some(to)) if from < to => format!("{}{}", &d.message[..from], &d.message[to + 2..]),
            _ => d.message.clone(),
        };
        said.insert((d.span.start, message))
    });
    let mut unchecked = checker.unchecked;
    sort(&mut unchecked);
    unchecked.dedup();
    Checked { program: checker.program, diagnostics, untested: checker.untested, unchecked, names, offered: checker.offered }
}

#[derive(Clone, Copy)]
pub(super) enum Symbol {
    Func(FuncId),
    Global(GlobalId),
    Def(usize),
    /// A `type` or an `enum`: its number among them
    Type(usize),
    /// A variant of an enum: the enum's number among the types, and the
    /// variant's among its variants
    Variant(usize, u32),
    /// A `data`: its number among them
    Data(usize),
    /// A generic function: its number among them
    Generic(usize),
    /// A generic type: its number among them
    TypeFunc(usize),
    /// While a generic is checked: a type parameter of it, which is a type
    /// (`given_type`)
    Given,
    /// And a number parameter of it (`given_number`)
    Number,
    /// A declaration of a kind this compiler does not do yet
    Other,
}

/// What declares a type of the module.
#[derive(Clone, Copy)]
pub(super) enum TypeSource<'a> {
    Type(&'a ast::TypeDecl),
    Enum(&'a ast::EnumDecl),
}

impl<'a> TypeSource<'a> {
    pub fn name(&self) -> &'a ast::Name {
        match self {
            TypeSource::Type(decl) => &decl.name,
            TypeSource::Enum(decl) => &decl.name,
        }
    }
}

/// A `type` or `enum` declaration: resolved where it is first asked for.
pub(super) enum TypeState<'a> {
    Pending(TypeSource<'a>, Span),
    /// Being resolved: a use of it now is the type inside itself
    Busy(TypeSource<'a>, Span),
    Done(TyId),
}

/// A type of an import that writes it, `"Point" type Spot = (x: f32, y: f32)`.
#[derive(Clone, Copy)]
pub(super) struct TypeOfImport<'a> {
    pub import: &'a ast::ImportDecl,
    pub item: &'a ast::ImportItem,
    pub written: &'a ast::TypeDecl,
    /// As it is written, and as the file exports it: once it is resolved
    pub both: Option<(TyId, TyId)>,
}

pub(super) struct FuncInfo {
    pub name: String,
    pub params: Vec<TyId>,
    pub result: TyId,
    /// Of a function of the module, and of a comptime function parameter: its
    /// type, with the names it writes
    pub ty: TyId,
    /// Its signature writes several results: they are filled by position
    pub several: bool,
    /// Of a nested function: the variables of the function around it that
    /// it uses, and whether it assigns each. Known once its body is checked.
    pub captures: Option<Vec<(LocalId, bool)>>,
    /// Of a nested function: what its body was seen to write, by its
    /// syntax (`Capturing::own`). Known with `captures`.
    pub writes: Option<std::rc::Rc<super::writes::Written>>,
    /// Of a nested function: the registers of which it took what was
    /// known, as they were where it is declared
    pub(super) kept: std::rc::Rc<super::writes::Kept>,
    /// Of a nested function: how many functions and groups are around the
    /// one that declares it
    pub home: usize,
    pub inline: bool,
    /// What its body takes in, and once every body is checked, what that
    /// comes to: none where it is refused
    pub takes: Takes,
    pub taken: Option<TakenIn>,
    /// The instance of a generic that it is, or that declares it
    pub instance: Option<usize>,
    /// The generic that it stands for, in the check of a declaration that
    /// calls it
    pub generic: Option<usize>,
    /// Of a function of another file that an import writes another
    /// signature for: the function that the file exports
    pub exported: Option<FuncId>,
}

impl FuncInfo {
    pub fn new(name: String, params: Vec<TyId>, result: TyId) -> FuncInfo {
        FuncInfo {
            name,
            params,
            result,
            ty: TyId::ERROR,
            several: false,
            captures: None,
            writes: None,
            kept: Default::default(),
            home: 0,
            inline: false,
            takes: Takes::default(),
            taken: None,
            instance: None,
            generic: None,
            exported: None,
        }
    }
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

/// What is said of an inline function that calls itself, `via` others.
pub(super) fn endless(name: &str, via: &str) -> String {
    format!("inline '{name}' calls itself{via}: its body would be put in at its own calls without end; declare it without inline")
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
    /// Whether its value is `true` or `false` as it is written, or a def
    /// that is: an untyped constant, which a brand of `bool` takes
    pub written_bool: bool,
}

pub(super) struct GlobalInfo {
    pub ty: TyId,
    /// Imported from the host, which gives it once: it is read-only
    pub from_host: bool,
    /// It has no value until the program sets it (`hir::Global::unset`)
    pub unset: bool,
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
    /// A `def` or `data` of a test, which is no variable: `local` is none
    /// of its own
    pub own: Option<Symbol>,
    /// Of a name declared again, which is refused: what had the name
    /// first, and where
    pub first: Option<(&'static str, Option<u32>)>,
}

/// What a name declared in a body is, where it is seen.
#[derive(Clone, Copy)]
pub(super) enum Named {
    Local {
        local: LocalId,
        loop_var: bool,
        param: bool,
    },
    /// A test's own def or data, or what it imports
    Own(Symbol),
    /// A nested function: none where it was refused and is a name alone
    Func(Option<FuncId>),
}

#[derive(Default)]
pub(super) struct Scope {
    pub names: Vec<Binding>,
    /// Where the binding of each name is among them, the last of a name:
    /// a block of many variables looks none up among all of them
    last: HashMap<String, usize>,
    /// The variables refused a def's name: the name is the def's value
    /// wherever it is read, and the variable where it is assigned
    pub behind: Vec<Binding>,
    /// The variables of the blocks that ended in this one, and where each was declared
    pub ended: Vec<(String, u32)>,
    /// The nested functions declared in the block so far
    pub funcs: Vec<NestedName>,
    /// The block's deferred calls, which run at every way out of it, in the
    /// order declared
    pub deferred: Vec<DeferredCall>,
    /// What comparisons had said where the block began
    pub known: Option<Facts>,
    /// Whether control does not reach where it began
    unreached: bool,
    /// The block's deferred calls that take something in
    pub defers: Vec<Deferred>,
    /// Of the scope of the names an `if let` or a `while let` binds, around
    /// its branch: which of the two
    pub let_word: Option<&'static str>,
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

/// What a deferred call asks of the ways out of its block, and does there.
pub struct DeferredCall {
    /// The variables it reads that had no value where the `defer` is, and
    /// where each is read: they need one where the block is left
    reads: Vec<(LocalId, u32)>,
    /// It traps wherever it runs
    traps: bool,
    /// What it was assumed to find, and what it writes
    run: Option<Run>,
}

/// A nested function's name in the block that declares it. One refused as
/// a function is known by its name alone.
pub struct NestedName {
    pub name: String,
    pub id: Option<FuncId>,
    pub at: u32,
}

/// Which locals are assigned at a place in a body, and what is known of
/// their values there; `None` where control does not reach it, past a
/// `return`, a `break` or a `continue`.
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
    pub label: Option<ast::Name>,
    /// What is assigned at each `break` that leaves it
    breaks: Vec<Flow>,
    broke: bool,
    continued: bool,
    /// How many blocks were open where it starts: a `break` or a
    /// `continue` leaves the ones opened since
    scopes: usize,
    /// Whether control does not reach it
    unreached: bool,
    /// Of a loop: what is there wherever a `continue` goes back to
    start: Option<Start>,
}

impl Frame {
    /// Whether it has this name.
    pub fn named(&self, label: &str) -> bool {
        self.label.as_ref().is_some_and(|name| name.text == label)
    }
}

pub(super) struct Checker<'a> {
    pub ast: &'a Ast,
    pub source: &'a str,
    /// Its words and signs, once something asks for them (`words`)
    pub(super) tokens: OnceCell<Vec<Token>>,
    /// The files of the program, whose one text and one tree those are
    pub sources: &'a Sources,
    /// Which of them is being checked
    pub current: usize,
    /// The names of each
    pub modules: Vec<Module<'a>>,
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
    /// While the value a function with several results gives back is
    /// looked at: its fields fill the results in order
    pub results_in_order: bool,
    /// While the types of a signature are resolved: the signature. A
    /// length there reads none of its parameters.
    pub signature: Option<&'a ast::FuncSig>,
    /// And where the name of its function is
    pub signing: u32,
    /// The generic types of the module, and what they are applied to
    pub type_funcs: Vec<super::applied::TypeFunc<'a>>,
    pub applied: super::applied::Applied<'a>,
    /// While a number is read that has to be a constant
    pub number_at: Option<super::numbers::NumberAt>,
    /// While a number of a type is read: it asked for the size of a type
    /// that is still being resolved, which is said of it
    pub sizeless: bool,
    /// A parameter of the signature was named where it has no value, and
    /// nothing is said of it yet: the length that names it says it
    pub unsaid: bool,
    /// While the module's types and the signatures of its functions are
    /// resolved: no function has its signature yet, so a call in a length
    /// is only said to be no constant
    pub declaring: bool,
    /// What takes the literals of a compound literal that get their
    /// default type
    pub taking: super::expr::Taken,
    /// While a pattern by name declares its variables: where the pattern
    /// starts, which is where a name it may not have is said
    pub bind_at: Option<u32>,
    /// While a value given to a place is looked at: which place, as a
    /// message says it (`argument 1: `)
    pub given_as: String,
    /// While a value given to a place of a float type is looked at: that
    /// type, which a message that proposes a cast to a float names
    pub float_to: Option<TyId>,
    /// Set for the expression inferred next: it is an operand of an
    /// operator, which holds a refused meeting of a float and an integer
    /// to the float's type (`hir::ExprKind::AtFloat`)
    pub operand: bool,
    /// The `if` that is about to be read as the value of a branch of
    /// another, by where it is
    pub branch_if: Option<Span>,
    /// The expressions that are such an `if`, or parentheses around one,
    /// whose branches are not held to a type yet
    pub branch_ifs: Vec<ExprId>,
    pub funcs: Vec<FuncInfo>,
    pub globals: Vec<GlobalInfo>,
    pub defs: Vec<Def>,
    /// The value each def is written with
    pub def_exprs: Vec<ExprId>,
    /// What is noted of the expressions of the body being checked, and of
    /// those of the module's constants
    pub notes: Notes,
    pub type_decls: Vec<TypeState<'a>>,
    /// The name of each of them
    pub type_names: Vec<&'a str>,
    /// Where a struct, an array or an enum is cast: such a cast is computed
    /// where the program runs, so it is no value of a global or of data
    /// (`cast_runs`)
    pub casts: HashSet<Span>,
    /// In a `def` or a global's value: functions are not declared yet.
    pub constant: bool,
    /// There too: the number of the first def of the module that is not
    /// declared above it.
    pub defs_above: usize,
    /// Where the constant being checked is declared: what is imported above
    /// it is seen, and of the data that has not been laid out yet what
    /// stands above, by the value of a def that is asked for before its turn.
    pub data_before: u32,
    /// In the length of a type: what is declared below is seen as what is
    /// above, also in a constant.
    pub below_seen: bool,
    /// The number of the first global that is not declared above the constant
    pub globals_above: u32,
    /// And of the first function: it sees none that is declared below it
    pub funcs_above: u32,
    /// And of the first generic one
    pub generics_above: usize,
    /// Whether the literal being given a type is one an operation is
    /// computed from
    pub exact: bool,
    /// In a literal that is stored into its cell where the program runs:
    /// each part of it is, where it has been computed (`part_computed`)
    pub storing: bool,
    /// The variable a compound assignment is to, and where its name is
    /// written: the name is read as that variable
    pub assigned_root: Option<(u32, LocalId)>,
    /// Whether the layout an expression is given is only for a set that
    /// does not agree by itself: the receiver of a method call is what it
    /// is alone, and where it is nothing alone, what the function's first
    /// parameter makes of it (`agree`), and so is an array written out of
    /// which one element is taken. `met`: a set took the layout.
    pub alone_first: bool,
    pub met_layout: bool,
    /// The fallback of a `??` that decides a type parameter, as it is read,
    /// and the type of the parameter that it is an argument for
    pub fallback_of: Option<(ExprId, TyId)>,
    /// The type of the address that the `&` that is read next is given to,
    /// where it is a layout that the sets of the literal after it take only
    /// if they do not agree by themselves
    pub pointed: Option<TyId>,
    /// The array literal that is read next is the one after such an `&`,
    /// or an element of it: the strings in it lie as the elements they are
    pub strings_lie: bool,
    /// The type of a target that was refused, where it has one all the
    /// same (an element at an index that is refused): what is assigned to
    /// it is still checked against it.
    pub refused_target: Option<TyId>,
    /// The range that an assignment writes or copies, while it is read:
    /// where it is. Its bounds are tested where it runs, and need no
    /// proof; what is known of them is in `ranged` once it is read.
    pub tested: Option<Span>,
    pub ranged: Option<super::bulk::Ranged>,
    /// In an assignment to a range: a global is one value in it while
    /// nothing assigns or calls (`Sums::globals`)
    pub global_sums: bool,
    /// What the literal being laid out is given to, as a message begins
    /// with it (`argument 1: `): a string among its elements says it too.
    pub string_prefix: String,
    /// The uses of a group's variables in the function being checked, each
    /// with the error that says so: they are said first (`nested_function`).
    pub group_uses: Vec<(LocalId, usize)>,
    /// Whether what is being converted is a part of a literal
    /// (`coerce_part`).
    pub part_of_literal: bool,
    /// The value a `let` with no type was given, for a message about its type
    pub let_values: HashMap<LocalId, (Span, LitSet)>,
    /// The variables that hold a copy of a value in memory, as a `let` or
    /// a loop gave them: an error that refuses the copy says how to have
    /// its address
    pub copies: HashMap<LocalId, Copied>,
    /// The literals in memory of the function being checked whose stores
    /// were more than a function computes, and were not written out
    pub unstored: Vec<Span>,
    /// The values that were refused with nothing said of them
    pub silent: Vec<Silent>,
    /// The statement or declaration being checked, and how many values in
    /// it were of something refused elsewhere, which is said there
    pub heard: (Span, u32),
    /// The first refused value that is in no function of the program: where
    /// the `data` is declared that has it, or where it is in a generic, as
    /// that was checked where it is declared
    pub refused_apart: Option<u32>,
    /// The numbers of the generic whose declaration is checked decide the
    /// type of something in it (`TyId::UNSURE`): that is no mistake, and
    /// what is made of it may be refused with nothing said, as each
    /// instance says it
    pub unsure: bool,
    /// Whether what is given a type is given it by a set
    pub noting_own: bool,
    /// Whether what is given a type is given it by no place: by a set
    /// that nothing has said the type of, or by default
    pub no_place: bool,
    /// While a literal behind an address is laid out: what it holds the
    /// address of meets its type as a part of it.
    pub within: bool,
    /// Whether one of those was given another type than its own
    pub noted_other: bool,
    /// The length being read is of a fill, as it is written
    pub measuring: bool,
    /// An assignment writes a part of its variable
    pub writing_part: bool,
    /// While the types are declared: the sequences in memory to look at
    /// once they all are (where, as written, of what, whether a zero
    /// ends it)
    pub sequence_checks: Option<Vec<(u32, String, TyId, bool)>>,
    /// The types that hold one being resolved, whose size is looked at
    /// once it is known
    pub sized_checks: Vec<(TyId, Span)>,
    /// The fields of extern structs, each with its name and its place, which
    /// are looked at after them
    pub extern_fields: Option<Vec<(String, TyId, u32)>>,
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
    /// What there was where control last went elsewhere (`leaves`)
    pub gone: Flow,
    /// The blocks whose statements are being checked, the innermost last
    pub blocks: Vec<BlockAt<'a>>,
    /// The assignments whose values are being checked, the innermost last
    pub settings: Vec<Setting>,
    /// What was held at each moment that something was read, in the
    /// statement being checked
    pub moments: Moments,
    /// In a nested function: what can have written what it takes
    pub capturing: Option<Capturing>,
    /// In a deferred call: what it reads where its block is left
    pub frozen: Option<Frozen>,
    /// What the comparison just made says where it holds, and where it
    /// does not
    pub said: Option<(Assigned, Assigned)>,
    /// The operands of the comparison being checked, each as the sum it
    /// was where it was computed
    pub comparing: Option<(Compares, Compares)>,
    /// The sums of the function being checked
    pub sums: Sums,
    /// The number of the last value a write or a meeting of paths made
    pub made: Cell<Value>,
    /// How each value that took the place of another was made, for an
    /// error to say what ended a proof
    pub history: RefCell<HashMap<Value, Made>>,
    /// The statement being checked, and whether what is written now is
    /// what a loop writes in a later pass: what a write is put down to
    pub cause: Cause,
    pub hints: Hints,
    /// The whole of the function being checked that is no nested one
    pub whole: Span,
    /// The type with its ranges of the literal last laid out that took
    /// the plain type
    pub laid_ranged: Option<TyId>,
    /// The ranged type a cast is written to, while the cast to its plain
    /// type is checked: what refuses that one names the type as written
    pub cast_as: Option<TyId>,
    /// The numbers of the registers that facts are about
    pub registers: Registers,
    /// What each body being checked has found unassigned (`flow_error`),
    /// the innermost last
    pub flow: Vec<Vec<Diagnostic>>,
    /// Whether each def's value names something (`names_something`)
    pub(super) def_named: std::collections::HashMap<usize, bool>,
    /// The defs whose value is refused where it is written: such a def is
    /// refused where it is named, and no variable of its name is read
    pub(super) def_refused: std::collections::HashSet<usize>,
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
    /// The generic functions of the module, in the order written
    pub generics: Vec<Generic<'a>>,
    pub instances: Instances,
    /// In a generic: its type parameters, and what each is in this check
    pub given: GivenNames,
    /// The fields of the payloads of the module's enums, by where each is
    /// written and its variant: looked at once every type is known
    pub payload_checks: Vec<(TyId, u32, &'a str)>,
    /// While the declaration of a generic is checked
    pub look: bool,
    /// How many errors were of a literal as it is written (it lacks an `&`,
    /// it is in the wrong quotes): whatever a generic is given, it has them
    pub literal_mistakes: u32,
    /// Where the imports are named, each with where a message says it is
    pub imported_at: HashMap<u32, u32>,
    /// The names the tests and their groups have in the test build
    test_paths: std::collections::HashSet<String>,
    /// What the type that is resolved is needed for: behind an address, or
    /// for its size alone, a type that is being resolved may be named
    pub(super) needs: Need,
    /// The stand-in handed out for each declared type that names itself
    pub recs: HashMap<usize, TyId>,
    /// The types that an import writes, by their number
    pub(super) imported_types: HashMap<usize, TypeOfImport<'a>>,
    /// The modules in the order they are checked, each with what there was
    /// before it
    pub(super) begun: Vec<Begun>,
    /// The `data` declarations, in the order written
    pub datas: Vec<super::memory::DataState>,
    /// Their declarations, for one that is looked at before its turn
    pub data_decls: Vec<(&'a ast::DataDecl, Span)>,
    /// What the wasm module has a limited number of, as `wasm_limits` counts
    /// it: globals, imports and exports, each with where it is written, how
    /// many it is, and how it is shown where that is more than one
    pub wasm_uses: [Vec<(u32, u64, Option<String>)>; 3],
    /// Whether data is looked at before its turn (`Checker::data_below`)
    pub looking_below: bool,
    /// The bytes of each string laid out
    pub strings: HashMap<hir::DataId, Vec<u8>>,
    /// The literal of each address written with no type given, as it was
    /// read: what it is laid out from, where it meets a type
    pub open_literals: HashMap<hir::DataId, std::rc::Rc<super::memory::Open>>,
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
    /// them, its name, and where that is written. No two overlap, so what a
    /// new one overlaps is found beside where it would lie.
    pub placed: std::collections::BTreeMap<u64, (u64, u32, String, u32)>,
    /// What is told once the module is checked, with where
    pub late_errors: Vec<(u32, String)>,
    /// And after that: what a module declares of the one memory that another
    /// has declared already
    pub shared_errors: Vec<(u32, String)>,
    /// The writable cells that no `data` declares, told after those in the
    /// order written
    pub cells_outside: Vec<(u32, String)>,
    /// A value of the program is an address or a slice, or holds one: its
    /// memory has the page that address 0, null, is in
    pub addressed: bool,
    /// Where the last cast of a place in memory is written: `p[1] as u32`
    /// How many members of a set (the elements of an array literal, the
    /// value of a repeat) the expression being checked is inside: what
    /// one lays out waits for what the set is given to
    pub agreeing: u32,
    /// The literals after `&` that wait so, in a set that was read before
    /// it is given to its place
    pub agreed: HashSet<hir::DataId>,
    /// Where the first member of the set that agrees is written: a part of
    /// a member that is no literal has no place of its own
    pub set_at: u32,
    /// A test build: its typed tree marks what the program is trusted with
    /// and the build checks (reference 12.5)
    pub tests: bool,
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
    /// (the type of what it assigns to)
    pub compounding: Option<TyId>,
    pub cast_place: Option<u32>,
    /// The cast written right after the `&` being checked, by where it
    /// starts
    pub under_address: Option<u32>,

    /// The index of the element an assignment writes, while its place is read
    pub writing: Vec<ExprId>,
    /// The indexes that `??`, `if let` or `&` test where nothing proves
    /// them, and whether the element is read (`&` takes its address)
    pub testing: Vec<(ExprId, bool)>,
    /// Where those are that are proven, and where one is tested all the
    /// same (`Options::tested`)
    pub untested: Vec<u32>,
    /// A proof asked what is so for some numbers of a generic (`for_some`)
    pub by_some: std::cell::Cell<bool>,
    /// Where a proof was asked of a number that is open outside the look
    /// at a generic's declaration, which there is none of (`for_some`)
    pub open_outside: std::cell::Cell<Option<u32>>,
    /// The index that was proven by such, for the `&` before it
    pub proven_for_some: Option<Span>,
    pub left_tested: Vec<u32>,
    /// Where the program is taken at its word
    pub unchecked: Vec<(u32, Unchecked)>,
    /// The place of `Options::asked`, until it is answered
    pub(super) asked: Option<u32>,
    pub(super) offered: Option<Offered>,
    /// Whether the program says where its statements are (`places`)
    pub says_where: bool,
    /// The turns among the data that are taken, each with which took it:
    /// one that has another turn since is not laid out in this one
    pub turns: Vec<hir::DataId>,
    /// What the literal that is being read for a type has laid out so far:
    /// all of it has its turn once the literal is read (`meets`)
    pub meeting: Option<Vec<hir::DataId>>,
    /// The addresses of literals given no type, in the function being
    /// checked, and its strings: laid out where it ends (`settle_data`)
    pub fresh: Vec<hir::DataId>,
    /// The strings that wait with an array literal they are elements of
    pub with_cell: HashMap<hir::DataId, Vec<hir::DataId>>,
    /// The literals that have a place in `fresh`: one that is given its
    /// type later waits at the place where it is written
    pub in_fresh: HashSet<hir::DataId>,
    /// Those of them that were given another type than they have by
    /// themselves: one in another literal has its turn just before that one
    pub retyped: HashSet<hir::DataId>,
    /// Those of `fresh` that still wait (one that met a type since has
    /// had its turn)
    pub waiting: HashSet<hir::DataId>,
    pub unplaced: Vec<hir::DataId>,
    /// The strings that have met the type of their place
    pub met: HashSet<hir::DataId>,
    /// The global whose value is being checked: its name and its type as written
    pub global_value: Option<(String, Option<String>)>,
    /// While a global's value is checked: the expressions known to be 0
    /// (true), or to be the address 0 only, as a `0x100000000:u64` is
    pub zeros: HashMap<u32, bool>,
    /// While a global's value is checked: the casts refused for the
    /// address 0, each with its error's place among the diagnostics, the
    /// cast's span, the pointer type and what is cast as it is shown
    pub nulls: Vec<(usize, Span, TyId, String)>,
    /// What each name looked at so far is
    pub naming: Naming,
    pub watched: Watched,
}

/// The name that a declaration is exported by, where it is: the one written
/// before it, or its own.
fn exported_by(export: Option<Option<String>>, own: &ast::Name) -> Option<String> {
    export.map(|written| written.unwrap_or_else(|| own.text.clone()))
}

impl<'a> Checker<'a> {
    pub(super) fn new(sources: &'a Sources) -> Checker<'a> {
        Checker {
            ast: &sources.ast,
            source: &sources.text,
            tokens: OnceCell::new(),
            sources,
            current: 0,
            modules: sources.files.iter().map(|_| Module::default()).collect(),
            program: Program {
                files: sources.files.iter().map(|file| file.span.start).zip(sources.all_shown()).collect(),
                ..Program::default()
            },
            diagnostics: Vec::new(),
            results_in_order: false,
            signature: None,
            number_at: None,
            type_funcs: Vec::new(),
            applied: Default::default(),
            sizeless: false,
            unsaid: false,
            signing: 0,
            declaring: false,
            taking: super::expr::Taken::Nothing,
            bind_at: None,
            given_as: String::new(),
            float_to: None,
            operand: false,
            branch_if: None,
            branch_ifs: Vec::new(),
            funcs: Vec::new(),
            globals: Vec::new(),
            defs: Vec::new(),
            def_exprs: Vec::new(),
            notes: Notes::new(sources.ast.exprs.len()),
            type_decls: Vec::new(),
            type_names: Vec::new(),
            casts: HashSet::new(),
            constant: false,
            defs_above: 0,
            data_before: 0,
            below_seen: false,
            globals_above: 0,
            funcs_above: u32::MAX,
            generics_above: usize::MAX,
            exact: false,
            storing: false,
            assigned_root: None,
            alone_first: false,
            fallback_of: None,
            met_layout: false,
            pointed: None,
            strings_lie: false,
            refused_target: None,
            tested: None,
            ranged: None,
            global_sums: false,
            string_prefix: String::new(),
            group_uses: Vec::new(),
            part_of_literal: false,
            let_values: HashMap::new(),
            copies: HashMap::new(),
            unstored: Vec::new(),
            silent: Vec::new(),
            heard: (Span::new(0, 0), 0),
            refused_apart: None,
            unsure: false,
            writing_part: false,
            sequence_checks: Some(Vec::new()),
            sized_checks: Vec::new(),
            extern_fields: Some(Vec::new()),
            locals: Vec::new(),
            scopes: Vec::new(),
            frames: Vec::new(),
            deferring: None,
            state: Some(Flow::default()),
            gone: Flow::default(),
            branches: None,
            pending: None,
            result: TyId::UNIT,
            cx: FuncCx::default(),
            outer: Vec::new(),
            nested_done: Vec::new(),
            flow: Vec::new(),
            def_named: Default::default(),
            def_refused: Default::default(),
            generics: Vec::new(),
            instances: Instances::default(),
            given: GivenNames::default(),
            payload_checks: Vec::new(),
            look: false,
            literal_mistakes: 0,
            imported_at: Default::default(),
            test_paths: Default::default(),
            needs: Need::Whole,
            recs: HashMap::new(),
            imported_types: HashMap::new(),
            begun: Vec::new(),
            datas: Vec::new(),
            data_decls: Vec::new(),
            wasm_uses: Default::default(),
            looking_below: false,
            strings: HashMap::new(),
            open_literals: HashMap::new(),
            writing: Vec::new(),
            testing: Vec::new(),
            untested: Vec::new(),
            unchecked: Vec::new(),
            by_some: Default::default(),
            open_outside: Default::default(),
            proven_for_some: None,
            left_tested: Vec::new(),
            asked: None,
            offered: None,
            says_where: false,
            turns: Vec::new(),
            meeting: None,
            fresh: Vec::new(),
            in_fresh: HashSet::new(),
            retyped: HashSet::new(),
            with_cell: HashMap::new(),
            waiting: HashSet::new(),
            unplaced: Vec::new(),
            met: HashSet::new(),
            agreeing: 0,
            agreed: HashSet::new(),
            set_at: 0,
            placing: 0,
            said: None,
            comparing: None,
            sums: Sums::default(),
            blocks: Vec::new(),
            settings: Vec::new(),
            moments: Moments::default(),
            capturing: None,
            frozen: None,
            made: Cell::new(FIRST_MADE),
            history: RefCell::new(HashMap::new()),
            cause: Cause::Nothing,
            hints: Hints::default(),
            whole: Span::new(0, 0),
            laid_ranged: None,
            cast_as: None,
            noting_own: false,
            no_place: false,
            within: false,
            noted_other: false,
            measuring: false,
            registers: Registers::default(),
            tests: false,
            took: 0,
            part_at: None,
            compounding: None,
            cast_place: None,
            under_address: None,

            in_data: false,
            laid_in: None,
            coerced: None,
            laying: 0,
            covering: 0,
            placed: Default::default(),
            late_errors: Vec::new(),
            shared_errors: Vec::new(),
            cells_outside: Vec::new(),
            addressed: false,
            global_value: None,
            zeros: HashMap::new(),
            nulls: Vec::new(),
            naming: Naming::default(),
            watched: Watched::default(),
        }
    }

    // ------------------------------------------------------------ diagnostics

    pub fn error(&mut self, at: u32, message: impl Into<String>) {
        let message = depends(message.into());
        // (what is wrong with a type that it shows is said already)
        if message.contains(NO_TYPE) {
            self.heard.1 += 1;
            return;
        }
        #[cfg(test)]
        if UNSAID.get().is_some_and(|unsaid| message.contains(unsaid)) {
            return;
        }
        self.diagnostics.push(Diagnostic::error(Span::new(at, at), message));
    }

    /// Says what is no error: the program is built all the same.
    pub fn warn(&mut self, at: u32, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic::warning(Span::new(at, at), depends(message.into())));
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

    /// How much was found unassigned in the body being checked, and nothing
    /// that was found since.
    pub fn unassigned_so_far(&self) -> (usize, usize) {
        (self.flow.last().map_or(self.diagnostics.len(), Vec::len), self.cx.unassigned.len())
    }

    pub fn unassigned_until(&mut self, (said, locals): (usize, usize)) {
        if let Some(found) = self.flow.last_mut() {
            found.truncate(said);
            self.cx.unassigned.truncate(locals);
        }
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

    // ----------------------------------------------------------------- module

    /// Checks one module of the program, `current`. `with_tests`: its tests
    /// too.
    pub(super) fn module(&mut self, with_tests: bool) {
        let ast = self.ast;
        let decls = self.sources.decls(self.current);
        // (what is known of the modules before it stays, and what each
        // module finds of its own begins anew)
        let entry = self.current == 0;
        self.no_body(Span::new(0, 0));
        self.notes.constants_begin();
        let first_type = self.type_decls.len();
        (self.defs_above, self.globals_above, self.funcs_above) = (0, 0, u32::MAX);
        self.sequence_checks = Some(Vec::new());
        self.extern_fields = Some(Vec::new());
        let first_type_func = self.type_funcs.len();
        // 1. The names of the module
        let mut funcs: Vec<(FuncId, &'a Decl, Option<String>)> = Vec::new();
        let mut globals: Vec<(GlobalId, &'a Decl, Option<String>, u32)> = Vec::new();
        let mut tests: Vec<&'a Decl> = Vec::new();
        let mut defs: Vec<(&'a Decl, usize)> = Vec::new();
        // (a type and a variant have no other name than their own: another
        // export of one is the second, also one above it)
        let mut exports: Vec<(String, u32, &'a Decl)> = Vec::new();
        let mut exported_types: HashSet<&str> = HashSet::new();
        let mut datas: Vec<(usize, &'a Decl)> = Vec::new();
        let mut memory: Option<u32> = None;
        let mut imports: Vec<Vec<Imported<'a>>> = Vec::new();
        // What is wrong with a declaration's name is said in its turn,
        // with what else is wrong with it
        let mut said_from: Vec<usize> = Vec::new();
        // (a function that has the name of what is no function has no
        // signature looked at)
        let mut taken: HashSet<*const Decl> = HashSet::new();
        // The generic functions
        let mut generics: Vec<(usize, &Decl)> = Vec::new();
        let mut said_types: Vec<Diagnostic> = Vec::new();
        let mut said_no_type: Vec<Diagnostic> = Vec::new();
        for outer in decls {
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
                    // (one with an export name has none outside: each of its
                    // instances is a function of the module)
                    if super::generics::is_generic(&f.sig) {
                        let number = self.generic_named(decl, f);
                        let by = f.name.as_ref().and_then(|name| exported_by(export, name));
                        exports.extend(by.filter(|_| self.generics[number].valid).map(|by| (by, at, decl)));
                        generics.push((number, decl));
                        continue;
                    }
                    // (one with no name, or a second one of a name, is
                    // checked as any is, though no call names it)
                    let id = FuncId(self.funcs.len() as u32);
                    let Some(name) = &f.name else {
                        self.error(decl.span.start, "a function needs a name: func name(x: T) -> R => ...");
                        self.funcs.push(FuncInfo::new(String::new(), Vec::new(), TyId::ERROR));
                        funcs.push((id, decl, None));
                        exports.extend(export.flatten().map(|written| (written, at, decl)));
                        continue;
                    };
                    // (one refused a type's name leaves the name to what else has it)
                    let capital = name.text.starts_with(|c: char| c.is_ascii_uppercase());
                    let held = self.names().symbol(&name.text).filter(|held| capital && !matches!(held, Symbol::Func(_)));
                    let first = held.or_else(|| self.declare(name, Symbol::Func(id), decl.span.start));
                    let again = first.is_some();
                    let both = matches!(first, Some(Symbol::Func(_)));
                    if held.is_none() && again && !both {
                        taken.insert(decl as *const Decl);
                    } else if !again {
                        self.no_primitive(name, decl.span.start);
                    }
                    self.funcs.push(FuncInfo { inline: f.inline, ..FuncInfo::new(name.text.clone(), Vec::new(), TyId::ERROR) });
                    // (a second function of a name exports nothing; one
                    // that has a global's name is said to export its name too)
                    let export = exported_by(export, name).filter(|_| !both);
                    if let Some(export) = &export {
                        exports.push((export.clone(), at, decl));
                    }
                    let export = export.filter(|_| !again);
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
                    let export = exported_by(export, name);
                    if let Some(export) = &export {
                        exports.push((export.clone(), at, decl));
                    }
                    let id = GlobalId(self.globals.len() as u32);
                    if self.declare(name, Symbol::Global(id), decl.span.start).is_some() {
                        continue;
                    }
                    self.globals.push(GlobalInfo { ty: TyId::ERROR, from_host: false, unset: false });
                    globals.push((id, decl, export, at));
                }
                DeclKind::Def { name, value } => {
                    exports.extend(exported_by(export, name).map(|by| (by, at, decl)));
                    // (the value of a second def of a name is checked too)
                    let id = self.defs.len();
                    self.declare(name, Symbol::Def(id), decl.span.start);
                    self.defs.push(Def {
                        name: name.text.clone(),
                        state: DefState::Pending(*value, decl.span.start),
                        taken: None,
                        written_bool: false,
                    });
                    self.def_exprs.push(*value);
                    defs.push((decl, id));
                }
                DeclKind::Memory { pages } => {
                    let given = pages.is_some();
                    let pages = match pages {
                        // What the data needs, which is 1 page while a program has no data
                        None => 1,
                        Some(pages) => match &ast.expr(*pages).kind {
                            ast::ExprKind::Int { negative, radix, digits } => {
                                let size = num_bigint::BigInt::parse_bytes(digits.as_bytes(), *radix).unwrap_or_default();
                                if *negative && size.sign() != num_bigint::Sign::NoSign {
                                    // (a size that is refused is no size of 0:
                                    // nothing more is said of it)
                                    self.error(at, format!("memory size -{size} is negative: a size is a number of pages"));
                                    1
                                } else if size > num_bigint::BigInt::from(65536) {
                                    self.error(
                                        at,
                                        format!("memory size {size} is more than 65536 pages, the 4 GiB a 32-bit memory addresses"),
                                    );
                                    1
                                } else {
                                    num_traits::ToPrimitive::to_u32(&size).unwrap_or(0)
                                }
                            }
                            _ => {
                                self.unsupported(decl.span, "a memory size that is not a number");
                                1
                            }
                        },
                    };
                    if let Some(first) = memory {
                        let said = self.memory_twice(first);
                        self.error(at, said);
                        continue;
                    }
                    memory = Some(at);
                    // A program has one: the module that is checked first
                    if let Some(first) = self.program.memory.as_ref().map(|memory| memory.at) {
                        let said = self.memory_twice(first);
                        self.shared_errors.push((at, said));
                    }
                    let export = export.map(|written| written.unwrap_or_else(|| "memory".to_string()));
                    if let Some(export) = &export {
                        exports.push((export.clone(), at, decl));
                    }
                    self.program.memory.get_or_insert(hir::Memory { pages, given, export, at });
                }
                DeclKind::Test(_) => {
                    if export.is_some() {
                        self.unsupported(decl.span, "an exported test");
                    }
                    tests.push(decl);
                }
                DeclKind::Import(import) => {
                    let mut named = Vec::new();
                    // (a type that is imported is one of the module's: what
                    // is wrong with its name is said with those of the types)
                    for item in &import.items {
                        let said = self.diagnostics.len();
                        named.extend(self.import_name(import, item, decl.span));
                        let name = known_as(item);
                        let is_new = self.names().declared(&name.text).is_some_and(|declared| declared.at == name.span.start);
                        let t = match &item.kind {
                            // (one of a file that was not loaded is declared)
                            ast::ImportKind::Type(t) if !is_new => t,
                            ast::ImportKind::Type(_) | ast::ImportKind::TypeFunc { .. } | ast::ImportKind::Name(_) => {
                                // (that its name is taken, and after all of
                                // those that there is no such type)
                                if name.text.starts_with(char::is_uppercase) {
                                    let of = if is_new { &mut said_no_type } else { &mut said_types };
                                    of.extend(self.diagnostics.split_off(said));
                                }
                                continue;
                            }
                            _ => continue,
                        };
                        let id = self.type_decls.len();
                        if self.declare(&t.name, Symbol::Type(id), t.name.span.start).is_none() {
                            self.type_decls.push(TypeState::Pending(TypeSource::Type(t), item.span));
                            self.type_names.push(&t.name.text);
                            self.imported_types.insert(id, TypeOfImport { import, item, written: t, both: None });
                        }
                        said_types.extend(self.diagnostics.split_off(said));
                    }
                    imports.push(named);
                }
                DeclKind::TypeFunc(f) => {
                    let said = self.diagnostics.len();
                    if self.type_func_named(f, decl.span.start) {
                        exports.extend(exported_by(export, &f.name).map(|by| (by, at, decl)));
                    }
                    said_types.extend(self.diagnostics.split_off(said));
                }
                DeclKind::Type(t) => {
                    if export.is_some() {
                        exported_types.insert(&t.name.text);
                    }
                    let id = self.type_decls.len();
                    let said = self.diagnostics.len();
                    if self.declare(&t.name, Symbol::Type(id), t.name.span.start).is_some() {
                        // (the types are looked at before the other
                        // declarations have their turn: their names too)
                        said_types.extend(self.diagnostics.split_off(said));
                        continue;
                    }
                    self.type_decls.push(TypeState::Pending(TypeSource::Type(t), decl.span));
                    self.type_names.push(&t.name.text);
                }
                DeclKind::Enum(e) => {
                    if export.is_some() {
                        exported_types.insert(&e.name.text);
                        exported_types.extend(e.variants.iter().map(|variant| variant.name.text.as_str()));
                    }
                    let id = self.type_decls.len();
                    let said = self.diagnostics.len();
                    if self.declare(&e.name, Symbol::Type(id), e.name.span.start).is_some() {
                        // (one left out declares no variants: their names
                        // are free, and a use of one says nothing more)
                        said_types.extend(self.diagnostics.split_off(said));
                        let module = self.names_mut();
                        module.left_out.extend(e.variants.iter().map(|v| v.name.text.as_str()));
                        module.left_out_enums.insert(&e.name.text);
                        continue;
                    }
                    self.type_decls.push(TypeState::Pending(TypeSource::Enum(e), decl.span));
                    self.type_names.push(&e.name.text);
                    // Its variants, after its own name: one whose name is
                    // declared already stays in the enum's type, and the
                    // bare name is the first declaration's
                    for (index, variant) in e.variants.iter().enumerate() {
                        self.declare(&variant.name, Symbol::Variant(id, index as u32), variant.name.span.start);
                    }
                    said_types.extend(self.diagnostics.split_off(said));
                }
                DeclKind::Data(d) => {
                    if export.is_some() {
                        self.unsupported(decl.span, "exported data");
                    }
                    let id = self.datas.len();
                    // (what is wrong with its name is said in its turn,
                    // after what the first of the name says of its value)
                    if self.declare(&d.name, Symbol::Data(id), decl.span.start).is_some() {
                        continue;
                    }
                    self.datas.push(super::memory::DataState::Pending);
                    self.data_decls.push((d, decl.span));
                    datas.push((id, decl));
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
        self.diagnostics.extend(said_types);
        self.diagnostics.extend(said_no_type);
        // The tests' export names
        let mut test_funcs: Vec<TestFunc<'a>> = Vec::new();
        for decl in &tests {
            self.collect_tests(decl, "", "", &mut test_funcs);
        }
        if entry {
            self.test_paths = test_funcs.iter().map(|t| t.export.clone()).collect();
        }
        self.type_funcs_declared(first_type_func);
        // The types, in the order written: what is wrong with one is said
        // once, before the other declarations have their turn
        self.declaring = true;
        self.applied.typing = true;
        for (id, decl, _) in &funcs {
            if let DeclKind::Func(f) = &decl.kind {
                self.applied.unsigned.insert(*id, (f, false));
            }
        }
        for id in first_type..self.type_decls.len() {
            self.type_decl(id);
        }
        let imported = (first_type..self.type_decls.len()).filter(|id| self.imported_types.contains_key(id));
        let unlike: Vec<(u32, String)> = imported.filter_map(|id| self.unlike_exported(id)).collect();
        // (one that another names is resolved before it, and has its turn
        // where it stands all the same)
        let mut said_by = std::mem::take(&mut self.applied.said_by_type);
        sort_by_key(&mut said_by, |&(at, _)| at);
        self.diagnostics.extend(said_by.into_iter().map(|(_, error)| error));
        for (at, said) in unlike {
            self.error(at, said);
        }
        for (ty, at, variant) in std::mem::take(&mut self.payload_checks) {
            self.payload_check(ty, at, variant);
        }
        // (the size of what holds one of them, and what a sequence in
        // memory is of, are looked at now that each is known)
        let mut sized = std::mem::take(&mut self.sized_checks);
        sort_by_key(&mut sized, |(_, span)| span.start);
        for (ty, span) in sized {
            self.sized(ty, span);
        }
        for (at, written, elem, terminated) in self.sequence_checks.take().unwrap_or_default() {
            self.sequence_check(at, &written, elem, terminated);
        }
        self.applied.typing = false;
        self.late_type_checks(0);

        for (name, ty, at) in self.extern_fields.take().unwrap_or_default() {
            self.extern_field(&name, ty, at);
        }

        // 2. Signatures: a constant's value may call a function, which is
        // then no constant, and says so
        let mut said_of: HashMap<*const Decl, Vec<Diagnostic>> = HashMap::new();
        for (id, decl, export) in &funcs {
            let DeclKind::Func(f) = &decl.kind else { continue };
            let said = self.diagnostics.len();
            self.applied.unsigned.insert(*id, (f, true));
            self.function_name(f);
            self.signing = f.name.as_ref().map_or(0, |name| name.span.start);
            self.signature = Some(&f.sig);
            if f.name.is_some() {
                self.signature_names(f);
            }
            let (params, result) = self.signature_types(&f.sig);
            self.signature = None;
            if export.is_some() {
                self.many_pointer_params(&f.sig, &params);
            }
            self.declared_as_func(*id, &f.sig, params, result);
            // (what is wrong with a signature is said in the order written)
            let mut said = self.diagnostics.split_off(said);
            if taken.contains(&(*decl as *const Decl)) {
                said.clear();
            }
            said_of.insert(*decl as *const Decl, said);
        }
        for &(number, decl) in &generics {
            let said = self.diagnostics.len();
            self.generic_declared(number);
            said_of.insert(decl as *const Decl, self.diagnostics.split_off(said));
        }
        // (a function that its own signature gives to a generic type)
        self.late_type_checks(0);
        let mut imports_said: Vec<Vec<Diagnostic>> = imports.iter().map(|items| self.import_types(items)).collect();
        let mut imports = imports.into_iter();
        imports_said.reverse();
        self.declaring = false;
        // (each declaration is looked up by itself, not among all of them)
        let func_of: HashMap<*const Decl, FuncId> = funcs.iter().map(|(id, of, _)| (*of as *const Decl, *id)).collect();
        let generic_of: HashMap<*const Decl, usize> = generics.iter().map(|&(number, of)| (of as *const Decl, number)).collect();
        let def_of: HashMap<*const Decl, usize> = defs.iter().map(|(of, id)| (*of as *const Decl, *id)).collect();

        // 3. Constants and globals, in the order written
        // (nothing of the module is above the first. What it imports goes by
        // where the import stands, and not by these counts)
        self.constant = true;
        (self.funcs_above, self.generics_above) = (0, 0);
        let mut global_at = 0;
        let mut data_at = 0;
        for (outer, first) in decls.iter().zip(&mut said_first) {
            self.data_before = outer.span.start;
            let decl = match &outer.kind {
                DeclKind::Export { item, .. } => &**item,
                _ => outer,
            };
            // (a signature before the name: the function is declared with it)
            if let DeclKind::Func(_) = &decl.kind {
                if let Some(said) = said_of.get_mut(&(decl as *const Decl)) {
                    self.diagnostics.append(said);
                }
            }
            if let DeclKind::Import(import) = &decl.kind {
                // (of each item what is wrong with its types, and then with
                // its name)
                first.splice(0..0, imports_said.pop().unwrap_or_default());
                sort_by_key(first, |said| import.items.partition_point(|item| item.span.start <= said.span.start));
                self.import_items(imports.next().unwrap_or_default());
            }
            self.diagnostics.append(first);
            if let DeclKind::Func(_) = &decl.kind {
                if let Some(id) = func_of.get(&(decl as *const Decl)) {
                    self.funcs_above = id.0 + 1;
                }
                if let Some(number) = generic_of.get(&(decl as *const Decl)) {
                    self.generics_above = number + 1;
                }
            }
            match &decl.kind {
                DeclKind::Def { .. } => {
                    if let Some(&id) = def_of.get(&(decl as *const Decl)) {
                        // (a signature that names it has asked for its
                        // value already)
                        if matches!(self.defs[id].state, DefState::Pending(..)) {
                            self.defs_above = id;
                            self.def_value(id);
                        }
                        self.defs_above = id + 1;
                    }
                }
                DeclKind::Global { pattern, ty, value } => {
                    let Some((id, of, export, at)) = globals.get(global_at) else { continue };
                    if !std::ptr::eq(*of, decl) {
                        continue;
                    }
                    global_at += 1;
                    let PatternKind::Name(name) = &pattern.kind else { continue };
                    self.global(*id, name, *ty, *value, export.clone(), *at);
                    self.globals_above = id.0 + 1;
                    self.settle_data();
                }
                DeclKind::Data(d) => {
                    let Some((id, of)) = datas.get(data_at) else { continue };
                    if !std::ptr::eq(*of, decl) {
                        continue;
                    }
                    data_at += 1;
                    self.data(*id, d, decl.span);
                    self.settle_data();
                }
                _ => {}
            }
        }
        self.constant = false;
        self.notes.constants_end();
        self.defs_above = self.defs.len();
        self.globals_above = u32::MAX;
        self.settle_data();
        self.funcs_above = u32::MAX;
        self.generics_above = usize::MAX;

        // Two exports of one name would be one name for two things. A
        // global of several values is exported a wasm global a value, each
        // under the name with its part's suffix: size_w, size_h
        // (a global of many registers has as many names: each is looked up
        // in a set, not among all the names so far)
        let mut used: HashSet<String> = HashSet::new();
        let mut written: HashSet<&str> = exported_types;
        // (a def and a generic are exported to source files alone)
        let in_wasm = |decl: &Decl| match &decl.kind {
            DeclKind::Func(f) => !super::generics::is_generic(&f.sig),
            DeclKind::Global { .. } | DeclKind::Memory { .. } => true,
            _ => false,
        };
        // The one memory of the program is exported by any of its files,
        // beside what the entry exports
        let theirs = self.program.memory.as_ref().filter(|_| entry && memory.is_none());
        let theirs = theirs.and_then(|memory| Some((memory.at, memory.export.clone()?)));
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
            let memory = theirs.as_ref().filter(|_| in_wasm(decl)).map(|(_, name)| name);
            let is_used = |name: &&String| used.contains(*name) || memory == Some(*name);
            let taken = if written.contains(name.as_str()) { Some(name.clone()) } else { names.iter().find(is_used).cloned() };
            written.insert(name);
            let Some(taken) = taken else {
                used.extend(names);
                continue;
            };
            let example = match &decl.kind {
                DeclKind::Func(f) => format!("func {}(...)", f.name.as_ref().map_or("", |n| n.text.as_str())),
                DeclKind::TypeFunc(f) => format!("func {}(...)", f.name.text),
                DeclKind::Def { name, .. } => format!("def {} = ...", name.text),
                DeclKind::Global { pattern, .. } => match &pattern.kind {
                    PatternKind::Name(name) => format!("global {}", name.text),
                    _ => "global ...".to_string(),
                },
                _ => "memory".to_string(),
            };
            self.error(*at, format!("export name '{taken}' is used twice: give one an explicit name, as in export \"{name}_2\" {example}"));
        }

        // (what is wrong with a test is said where the tests are built)
        let named = if with_tests { test_funcs.as_slice() } else { &[] };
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
        if with_tests {
            for decl in decls {
                self.empty_test_names(decl, &mut found);
            }
        }
        sort_by_key(&mut found, |(at, _)| *at);
        for (at, message) in found {
            self.error(at, message);
        }

        // 4. Bodies, in the order written
        let mut next_func = 0;
        let mut next_test = 0;
        for outer in decls {
            let decl = match &outer.kind {
                DeclKind::Export { item, .. } => &**item,
                _ => outer,
            };
            match &decl.kind {
                DeclKind::Func(_) => {
                    if let Some(&number) = generic_of.get(&(decl as *const Decl)) {
                        self.generic_body(number);
                        continue;
                    }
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
                    // (a build without the tests says nothing of them)
                    if !with_tests {
                        continue;
                    }
                    self.no_body(decl.span);
                    self.test_tree(decl, "", &test_funcs, &mut next_test, with_tests);
                }
                _ => {}
            }
        }
        self.check_instances();
        let (mut held, mut exported) = (Vec::new(), Vec::new());
        for (id, decl, export, _) in &globals {
            let DeclKind::Global { pattern, .. } = &decl.kind else { continue };
            let name = match &pattern.kind {
                PatternKind::Name(name) => name.text.as_str(),
                _ => "",
            };
            let registers = self.wasm_globals(pattern.span.start, name, self.globals[id.0 as usize].ty);
            if export.is_some() && entry {
                exported.push(registers.clone());
            }
            held.push(registers);
        }
        // (a global is counted with its registers)
        let is_one = |decl: &Decl| in_wasm(decl) && !matches!(decl.kind, DeclKind::Global { .. });
        if entry {
            exported.extend(exports.iter().filter(|(.., decl)| is_one(decl)).map(|&(_, at, _)| (at, 1, None)));
            exported.extend(theirs.map(|(at, _)| (at, 1, None)));
        }
        let mut uses = [held, self.imports_held(), exported];
        for (all, own) in self.wasm_uses.iter_mut().zip(&mut uses) {
            sort_by_key(own, |(at, ..)| *at);
            all.append(own);
        }
    }

    fn memory_twice(&self, first: u32) -> String {
        let first = self.line_col(first);
        format!("memory is already declared: a program has one memory declaration at most (first declared at {first})")
    }

    /// The wasm module has at most 1000000 globals, 100000 imports and
    /// 100000 exports: a global held by value is a wasm global for each of
    /// its registers, and an import or an export for each too. Going over is
    /// one error for each, where the count goes over.
    pub(super) fn wasm_limits(&mut self) {
        const SHARE: &str = "share a large value through memory, behind a pointer";
        let limits = [
            (1_000_000, "the program has more than 1000000 wasm globals", "keep a large value in memory, as data"),
            (100_000, "the program imports more than 100000 wasm functions and globals", SHARE),
            (100_000, "the program exports more than 100000 wasm functions, globals and memories", SHARE),
        ];
        let uses = std::mem::take(&mut self.wasm_uses);
        for (uses, (most, said, fix)) in uses.into_iter().zip(limits) {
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
    }

    /// Whether a def's value names something: a builtin it calls, or a def
    /// whose value does. One that names nothing is put in, as it is
    /// written, where the def is named.
    fn names_something(&self, e: ExprId) -> bool {
        use ast::ExprKind::*;
        let names = |e: &ExprId| self.names_something(*e);
        match &self.ast.expr(e).kind {
            Ident(name) => match self.visible_symbol(name) {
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
    pub(super) fn holds_refused(&self, value: Span) -> bool {
        let inside = |notes: &Noted| notes.refused.iter().any(|part| part.start >= value.start && part.end <= value.end).then_some(());
        self.noted(inside).is_some()
    }

    /// Whether an expression is written with literals alone: numbers and
    /// bools, and the tuples, arrays and values of a type made of them.
    fn literals_alone(&self, e: ExprId) -> bool {
        use ast::ExprKind::*;
        let alone = |e: &ExprId| self.literals_alone(*e);
        match &self.ast.expr(e).kind {
            Int { .. } | Float(_) | Bool(_) => true,
            Paren(a) | Annotation { expr: a, .. } => alone(a),
            Tuple(args) => args.iter().all(|arg| arg.value.as_ref().is_some_and(alone)),
            Array(elements) => elements.iter().all(alone),
            Repeat { value, count } => alone(value) && alone(count),
            Call { callee, args } => self.constructs(*callee) && args.iter().all(|arg| arg.value.as_ref().is_some_and(alone)),
            _ => false,
        }
    }

    /// Whether an expression calls a function of the module: it is no
    /// constant then, whatever else is wrong with it.
    fn calls_function(&self, e: ExprId) -> bool {
        use ast::ExprKind::*;
        let calls = |e: &ExprId| self.calls_function(*e);
        match &self.ast.expr(e).kind {
            Paren(a) | Unary { operand: a, .. } | Cast { expr: a, .. } | Annotation { expr: a, .. } | Field { expr: a, .. } => calls(a),
            TupleIndex { expr: a, .. } => calls(a),
            Index { expr, index } => calls(expr) || calls(index),
            Binary { lhs, rhs, .. } => calls(lhs) || calls(rhs),
            Call { callee, args } => {
                let named = match &self.ast.expr(*callee).kind {
                    Ident(name) => matches!(self.visible_symbol(name), Some(Symbol::Func(_) | Symbol::Generic(_))),
                    Field { expr, name } => matches!(self.visible_symbol(name), Some(Symbol::Func(_) | Symbol::Generic(_))) || calls(expr),
                    _ => false,
                };
                named || args.iter().filter_map(|a| a.value.as_ref()).any(calls)
            }
            Tuple(args) => args.iter().filter_map(|a| a.value.as_ref()).any(calls),
            Array(elements) => elements.iter().any(calls),
            Repeat { value, count } => calls(value) || calls(count),
            _ => false,
        }
    }

    /// The name of a `do` or a `loop` is that of none around it in its
    /// function: a `break` names one of them.
    fn label_is_new(&mut self, label: &Option<ast::Name>) {
        let Some(label) = label else { return };
        self.name_declared(label, Kind::Label);
        if self.frames.iter().any(|f| f.named(&label.text)) {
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

    /// How many uses the body has so far, to tell those of a part of it
    /// (`written_times`).
    pub fn uses_so_far(&self) -> usize {
        self.cx.takes.uses.len()
    }

    /// The uses `part` of the body are in code written out `n` times, as
    /// the element of a repeat is: an inline body in it counts as often. A
    /// def's value does not: the count of registers walks it at its name,
    /// as often as it is written out (`size.rs`), and holds it.
    pub fn written_times(&mut self, part: std::ops::Range<usize>, n: u32) {
        let takes = &mut self.cx.takes;
        let (mut once, mut often) = (0u32, 0u32);
        for used in &mut takes.uses[part] {
            if let Take::Inline(_) = used.what {
                once = once.saturating_add(used.times);
                used.times = used.times.saturating_mul(n);
                often = often.saturating_add(used.times);
            }
        }
        takes.least = takes.least.saturating_sub(once).saturating_add(often);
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
            None if info.inline => format!("inline '{}'", self.func_name(f)),
            None => format!("function '{}'", self.func_name(f)),
        }
    }

    /// The name a function is declared with: an instance has what it was
    /// given in its own (`larger<u32>`).
    fn func_name(&self, f: usize) -> &str {
        let info = &self.funcs[f];
        let end = if info.instance.is_some() { info.name.find('<') } else { None };
        &info.name[..end.unwrap_or(info.name.len())]
    }

    /// An error in what functions take in, said of an instance as one.
    fn error_in(&mut self, f: usize, at: u32, message: String) {
        let from = self.diagnostics.len();
        self.error(at, message);
        if let Some(instance) = self.funcs[f].instance {
            self.said_in_instance(instance, from);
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
    pub(super) fn put_in(&mut self) {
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
                    let from = self.diagnostics.len();
                    self.funcs[f].taken = self.taken_in(&takes, &|checker| checker.shown_func(f));
                    self.funcs[f].takes = takes;
                    if let Some(instance) = self.funcs[f].instance {
                        self.said_in_instance(instance, from);
                    }
                }
            }
        }
        // An inline function that calls itself, directly or through other
        // inline functions, would be put in without end (reference 3.5). Said
        // once for the functions of one such round, at the first of them that
        // the module writes: a round of instances alone is one of the
        // generics as they are written.
        self.generics_in_rounds();
        let mut said = vec![false; n];
        let mut tried = vec![NEW; n];
        let mut search = 0;
        for f in 0..n {
            if round[f] == NEW || said[f] || self.funcs[f].instance.is_some_and(|i| self.calls_itself(i)) {
                continue;
            }
            let mut from = 0;
            while let Some((next, callee, at)) = self.next_call(f, from) {
                from = next;
                search += 1;
                let Some(through) = self.leads_to(callee, f, &round, &mut tried, search) else { continue };
                let name = self.func_name(f);
                let via = if through.is_empty() {
                    String::new()
                } else {
                    let names: Vec<String> = through.iter().map(|&g| format!("'{}'", self.func_name(g))).collect();
                    format!(" through {}", names.join(", "))
                };
                let message = endless(name, &via);
                self.error_in(f, at, message);
                said[f] = true;
                for g in through {
                    said[g] = true;
                }
                break;
            }
        }
        // (in the order written)
        sort_by_key(&mut self.diagnostics[said_from..], |d| d.span.start);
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

    /// The value of a `data`: it takes in the defs it names, as a global's
    /// does.
    pub(super) fn data(&mut self, id: usize, d: &'a ast::DataDecl, span: Span) {
        let around = std::mem::take(&mut self.cx.takes);
        self.data_decl(id, d, span);
        let takes = std::mem::replace(&mut self.cx.takes, around);
        let name = &d.name.text;
        if self.taken_in(&takes, &|_| format!("data '{name}'")).is_none() {
            self.datas[id] = super::memory::DataState::Refused;
        }
    }

    /// A function has no primitive type's name, wherever it is declared or
    /// imported.
    pub(super) fn no_primitive(&mut self, name: &ast::Name, at: u32) {
        if is_primitive(&name.text) {
            self.error(at, format!("'{}' is a primitive type's name: a function cannot take it", name.text));
        }
    }

    /// A test's own def or data, seen from here to the end of the test. It
    /// takes any name, and is the name from here on.
    pub(super) fn bind_own(&mut self, name: &ast::Name, own: Symbol) {
        self.name_declared(name, Kind::of(own));
        self.symbol_typed(name.span.start, own);
        let local = LocalId(u32::MAX);
        let binding =
            Binding { name: name.text.clone(), local, at: name.span.start, loop_var: false, param: false, own: Some(own), first: None };
        self.scopes.last_mut().expect("a block to declare it in").bind(binding);
    }

    /// A nested function's name, seen from here to the end of the block:
    /// known by its name alone where it is refused.
    pub(super) fn bind_func(&mut self, name: &ast::Name, id: Option<FuncId>) {
        self.name_declared(name, Kind::Func);
        let func = NestedName { name: name.text.clone(), id, at: name.span.start };
        self.scopes.last_mut().expect("a block to declare it in").funcs.push(func);
    }

    /// What a name declared in a body means here, how many functions out
    /// it is declared (0: in this one), and where. The innermost block's
    /// is the name's, and in one block the one declared last.
    /// (A name of another module is none of them.)
    pub(super) fn scoped<'n>(&self, name: impl Into<Called<'n>>) -> Option<(Named, usize, u32)> {
        let Called { text: name, at } = name.into();
        if !self.is_here(at) {
            return None;
        }
        let levels = std::iter::once(&self.scopes).chain(self.outer.iter().rev().map(|outer| &outer.scopes));
        for (level, scopes) in levels.enumerate() {
            for scope in scopes.iter().rev() {
                let variable = scope.named(name);
                let func = scope.funcs.iter().rev().find(|f| f.name == name);
                let of = |b: &Binding| match b.own {
                    Some(symbol) => Named::Own(symbol),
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

    /// What a name is where no variable and no nested function has it: one
    /// of the module, or the test's own, which it may have imported. Who
    /// asks what a name means asks this, or `type_of_name`: what a test
    /// imports is in its scope and is no variable.
    pub(super) fn symbol_named<'n>(&self, name: impl Into<Called<'n>>) -> Option<Symbol> {
        let name = name.into();
        match self.scoped(name) {
            Some((Named::Local { .. } | Named::Func(_), ..)) => None,
            Some((Named::Own(symbol), ..)) => Some(symbol),
            None => self.visible_symbol(name),
        }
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
        self.funcs.push(FuncInfo::new(path.clone(), Vec::new(), TyId::UNIT));
        let cx = FuncCx { id, path, own: test_names(ast, &test.items, decl.span), test: Some(written), group: true, ..FuncCx::default() };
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

    /// What a constant that has to be known when the program is laid out
    /// reads and cannot: the first global written in it that has no value
    /// yet.
    pub(super) fn unset_hint(&self, value: Span) -> String {
        let unset = |name: &&ast::Name| matches!(self.lookup_symbol(*name), Some(Symbol::Global(id)) if self.globals[id.0 as usize].unset);
        let names = self.ast.exprs.iter().filter(|e| value.start <= e.span.start && e.span.end <= value.end);
        let names = names.filter_map(|e| match &e.kind {
            ast::ExprKind::Ident(name) => Some(name),
            _ => None,
        });
        names.into_iter().find(unset).map_or(String::new(), |name| format!(": '{}' has no value until the program sets it", name.text))
    }

    /// What a def stands for where it is named: its value as it is written.
    /// None where that is refused, or has not had its turn: it may name the
    /// def itself, and who follows the names of defs comes to an end.
    pub(super) fn written_as(&self, id: usize) -> Option<ExprId> {
        matches!(self.defs[id].state, DefState::Done(Some(_))).then(|| self.def_exprs[id])
    }

    /// The value of a `def`, checked where it is first asked for.
    pub fn def_value(&mut self, id: usize) -> Option<hir::Expr> {
        match &self.defs[id].state {
            DefState::Done(value) => return value.clone(),
            DefState::Busy => return None,
            DefState::Pending(..) => {}
        }
        let DefState::Pending(value, at) = std::mem::replace(&mut self.defs[id].state, DefState::Busy) else { unreachable!() };
        // A def is one number or bool: a tuple is none, also one given a type
        let mut written = value;
        while let ast::ExprKind::Paren(inner) | ast::ExprKind::Annotation { expr: inner, .. } = &self.ast.expr(written).kind {
            written = *inner;
        }
        // (nor is what lies in memory)
        let ast = self.ast;
        let no_number = match &ast.expr(written).kind {
            ast::ExprKind::Tuple(_) | ast::ExprKind::Unit => {
                Some("def cannot hold a tuple: a def is one number or bool — write a def for each part".to_string())
            }
            ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } | ast::ExprKind::Str(_) => {
                Some(format!("def cannot contain array/string literals — use 'data {} = ...' instead", self.defs[id].name))
            }
            _ => None,
        };
        let was = std::mem::replace(&mut self.constant, true);
        // (it sees the defs above it, wherever its value is first asked
        // for: a signature that names it is read before any def is)
        let above = std::mem::replace(&mut self.defs_above, id);
        // (also where a type's length names it, which sees what is below)
        let below = std::mem::replace(&mut self.below_seen, false);
        let data_before = std::mem::replace(&mut self.data_before, at);
        // (what the value takes in is its own, not the body's that names the def)
        let around = std::mem::take(&mut self.cx.takes);
        let met = self.all_met();
        let mut expr = self.infer(value);
        self.def_met(self.ast.expr(value).span, met);
        let takes = std::mem::replace(&mut self.cx.takes, around);
        self.defs[id].written_bool = self.written_bool(&expr);
        self.constant = was;
        self.defs_above = above;
        self.below_seen = below;
        self.data_before = data_before;
        // (what is wrong in it is said first)
        if let Some(problem) = no_number {
            self.error(at, problem);
            self.defs[id].state = DefState::Done(None);
            return None;
        }
        // The defs it names are above it, so what they take in is known
        let said = self.diagnostics.len();
        let taken = self.taken_in(&takes, &|checker| format!("def '{}'", checker.defs[id].name));
        let over = self.diagnostics.len() > said;
        // A value that names something is no text to put in where the def
        // is named: the def is the number it comes to
        let named = self.names_something(value);
        self.def_named.insert(id, named);
        if expr.is_error() {
            self.def_refused.insert(id);
        }
        if let (true, Ty::Is(_), Some(number)) = (named, &expr.ty, self.constant_value(&expr)) {
            expr.kind = hir::ExprKind::Const(number);
        }
        // A def that reads the length of a literal in memory is the
        // number: the literal is looked at for it, and is not laid out
        let mut names_data = false;
        expr.each(&mut |e| names_data |= matches!(e.kind, hir::ExprKind::Data(_) | hir::ExprKind::Cell { .. }));
        let expr = match expr.number().filter(|_| names_data && matches!(expr.ty, Ty::Is(_))) {
            Some(number) => hir::Expr { kind: hir::ExprKind::Const(number), ty: expr.ty, span: expr.span },
            None => expr,
        };
        let value = if over || expr.is_error() || self.holds_refused(expr.span) {
            None
        } else if self.is_constant(&expr) {
            Some(expr)
        } else if self.types().variants(expr.ty()).is_some() {
            // A variant is no number: that is its one error, and each use
            // of the def is a refused value
            let written = match &self.ast.expr(value).kind {
                ast::ExprKind::Annotation { expr, .. } => *expr,
                _ => value,
            };
            match self.written_text(written) {
                Some(text) => {
                    let shown = self.show(expr.ty());
                    self.error(at, format!("def value must be a number or a bool: {text} is a value of the enum {shown}; use a global"));
                }
                None => self.error(at, "def value must be a compile-time constant"),
            }
            None
        } else {
            // (what is computed where the program runs, or is no number)
            let hint = self.unset_hint(self.ast.expr(value).span);
            self.error(at, format!("def value must be a compile-time constant{hint}"));
            None
        };
        self.defs[id].taken = taken.filter(|_| value.is_some());
        self.defs[id].state = DefState::Done(value.clone());
        value
    }

    #[allow(clippy::too_many_arguments)]
    fn global(&mut self, id: GlobalId, name: &ast::Name, ty: Option<ast::TypeId>, value: Option<ExprId>, export: Option<String>, at: u32) {
        let name_at = name.span.start;
        let name = name.text.as_str();
        let export = export.filter(|_| self.current == 0);
        let declared = ty.map(|ty| {
            let declared = self.resolve_type(ty);
            self.held(declared, self.ast.ty(ty).span.start)
        });
        let Some(value) = value else {
            match (ty, declared) {
                // A global that holds an address may have no value: it is
                // 0 until the program sets it. (Of one that may be none
                // that is a none, which is written.)
                (Some(_), Some(declared)) if !declared.is_error() && self.types().needs_address(declared) => {
                    self.globals[id.0 as usize].ty = declared;
                    let zeros = self
                        .types()
                        .val_types(declared)
                        .into_iter()
                        .map(|register| {
                            use super::consts::Const;
                            hir::Init::Const(match register {
                                crate::wasm::ValType::F32 | crate::wasm::ValType::F64 => Const::Float(super::consts::Float::computed(0.0)),
                                _ => Const::Int(num_bigint::BigInt::from(0)),
                            })
                        })
                        .collect();
                    self.addressed |= self.program.types.holds_address(declared);
                    let mut unset = Vec::new();
                    self.unset_parts(declared, name.to_string(), &[], &mut unset);
                    self.globals[id.0 as usize].unset = !unset.is_empty();
                    self.program.globals.push(hir::Global {
                        name: format!("{}{name}", self.names().prefix),
                        ty: declared,
                        value: zeros,
                        export,
                        at,
                        unset,
                        from_host: false,
                    });
                }
                (Some(written), Some(declared)) if !declared.is_error() => {
                    let written = self.ast.ty(written).span.text(self.source);
                    let shown = self.empty_text(declared).map_or(String::new(), |empty| format!(": global {name}: {written} = {empty}"));
                    self.error(
                        name_at,
                        format!("a global takes a value{shown} (it may leave it out only if no value of its type can be written without an address)"),
                    );
                }
                (None, _) => self.error(name_at, "a global needs a type or a value"),
                _ => {}
            }
            return;
        };
        self.global_value = Some((name.to_string(), ty.map(|ty| self.ast.ty(ty).span.text(self.source).to_string())));
        // (a value of a type of its own that is computed where the program
        // runs is no constant, whether or not the global's type takes it)
        let mut runs = false;
        self.casts.clear();
        let around = std::mem::take(&mut self.cx.takes);
        let expr = match (declared, self.written_none(value)) {
            // (a `none` takes the global's type)
            (Some(ty), Some(none_at)) => self.none_to(none_at, self.ast.expr(value).span, ty, ""),
            // (an address or a slice takes a literal that is laid out for it)
            (Some(ty), None) if self.types().takes_pointer(ty) => self.check_to(value, ty, ""),
            (Some(ty), None) if self.string_bytes(value).is_some() && self.types().int(ty).is_some() => {
                match self.string_as_number(value, ty, "") {
                    Some(refused) => hir::Expr::error(refused.span),
                    None => {
                        let value = self.infer(value);
                        self.coerce(value, ty, "")
                    }
                }
            }
            (Some(ty), None) => {
                // (a struct type written gives the literals of a set their layout)
                let layout = self.is_compound(ty).then_some(ty);
                let float = self.types().is_float(ty).then_some(ty);
                let float_to = std::mem::replace(&mut self.float_to, float);
                let value = self.infer_with(value, layout);
                self.float_to = float_to;
                // (an address that is known where the program is compiled
                // is a constant too; a variant that is refused is a value of
                // its enum all the same, and has its error)
                runs = !value.is_error()
                    && matches!(value.ty, Ty::Is(_))
                    && !self.constants_but_refused(&value)
                    && !self.initial_values(&value, &mut Vec::new());
                self.coerce(value, ty, "")
            }
            (None, _) => {
                let expr = self.infer(value);
                let expr = self.declared_as(expr, Taken::Any);
                self.unranged(expr)
            }
        };
        let takes = std::mem::replace(&mut self.cx.takes, around);
        self.global_value = None;
        let cast_runs = !self.casts.is_empty();
        // A 0 where the whole value is what the global has with no value
        // written says to declare it with none
        for (said, at, to, refused) in std::mem::take(&mut self.nulls) {
            let whole = self.ast.expr(self.ungrouped(value)).span == at;
            let held = declared.or(whole.then_some(to));
            if held.is_some_and(|held| self.types().needs_address(held) && self.is_unset_value(value, held)) {
                let written = ty.map_or_else(|| self.show(to), |ty| self.ast.ty(ty).span.text(self.source).to_string());
                self.diagnostics[said].message = format!(
                    "{refused}: a plain pointer is never 0: declare the global with no value, global {name}: {written}, and set it before it is read"
                );
            }
        }
        self.zeros.clear();
        let ty = expr.ty();
        // (a global with no type written is of its value's type without a
        // range: it is assigned any value of that type)
        self.globals[id.0 as usize].ty = declared.unwrap_or_else(|| self.program.types.base(ty));
        // (a value that takes in too much says so, and nothing more; a
        // literal that is refused is still one: nothing would run for it)
        let said = self.diagnostics.len();
        self.taken_in(&takes, &|_| format!("global '{name}'"));
        if self.diagnostics.len() > said
            || self.holds_refused(expr.span)
            || (matches!(expr.kind, hir::ExprKind::Error) && self.reads_memory(value))
            || (!ty.is_error() && expr.refused() && self.literals_alone(value))
        {
            return;
        }
        if ty.is_error() {
            // A value of another type than the global's is still asked to
            // be a constant, and so is one that is refused and calls a function
            if runs || cast_runs || !matches!(expr.kind, hir::ExprKind::Error) || self.calls_function(value) {
                let hint = self.unset_hint(self.ast.expr(value).span);
                self.error(expr.span.start, format!("global initializer must be a compile-time constant{hint}"));
            }
            return;
        }
        let mut values = Vec::new();
        // (a cast of a struct, an array or an enum is no constant)
        if !cast_runs && self.initial_values(&expr, &mut values) {
            let ty = self.globals[id.0 as usize].ty;
            self.addressed |= self.program.types.holds_address(ty);
            self.program.globals.push(hir::Global {
                name: format!("{}{name}", self.names().prefix),
                ty,
                value: values,
                export,
                at,
                unset: Vec::new(),
                from_host: false,
            });
        } else if !cast_runs && self.constants_but_refused(&expr) {
            // (what is no constant here is a variant that is refused)
        } else if cast_runs
            || !(expr.refused() && (self.is_compound(ty) || self.types().is_pointer(ty) || self.types().variants(ty).is_some()))
            || self.calls_function(value)
        {
            // (a struct, an array, an address or a variant that is refused
            // says nothing more, unless it calls a function or holds a cast)
            let hint = self.unset_hint(self.ast.expr(value).span);
            self.error(expr.span.start, format!("global initializer must be a compile-time constant{hint}"));
        }
    }

    /// Whether a value is, as it is written, an element, a range or the
    /// address of one.
    fn reads_memory(&self, value: ExprId) -> bool {
        match &self.ast.expr(self.ungrouped(value)).kind {
            ast::ExprKind::Index { .. } | ast::ExprKind::Range { .. } => true,
            ast::ExprKind::Unary { op: ast::UnOp::Ref, operand } => self.reads_memory(*operand),
            ast::ExprKind::Binary { op: ast::BinOp::Coalesce, lhs, .. } => self.reads_memory(*lhs),
            _ => false,
        }
    }

    /// The plain pointers of a global declared with no value, for each
    /// register of its type: how a report names the one that is read
    /// before it is set (`gen`, `heap.items`, `ends[1]`).
    fn unset_parts(&self, ty: TyId, path: String, tags: &[u32], out: &mut Vec<Option<hir::Unset>>) {
        use super::types::TyKind;
        match self.types().kind(ty).clone() {
            TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => {
                out.push(Some(hir::Unset { shown: path, tags: tags.to_vec() }));
            }
            TyKind::Tuple(fields) => {
                for (i, field) in fields.iter().enumerate() {
                    let part = match &field.name {
                        Some(name) => format!("{path}.{name}"),
                        None => format!("{path}.{i}"),
                    };
                    self.unset_parts(field.ty, part, tags, out);
                }
            }
            TyKind::Array { len, elem } if self.types().count(elem) > 0 => {
                for i in 0..len.laid() {
                    self.unset_parts(elem, format!("{path}[{i}]"), tags, out);
                }
            }
            // (the tag is a register of its own, and then the slots, of
            // which the first variant has the first)
            TyKind::Enum(variants) => {
                let first = out.len();
                let tags: Vec<u32> = tags.iter().copied().chain([first as u32]).collect();
                out.push(None);
                let payload = variants.first().and_then(|variant| variant.payload);
                for field in payload.and_then(|payload| self.types().fields(payload)).unwrap_or_default() {
                    self.unset_parts(field.ty, path.clone(), &tags, out);
                }
                out.resize(first + self.types().count(ty) as usize, None);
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
            (TyKind::Optional(_), _) => self.written_none(e).is_some(),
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
            (TyKind::Tuple(fields), ast::ExprKind::Call { callee, args }) => self.constructs(*callee) && parts(args, fields),
            (TyKind::Tuple(_), _) => false,
            (TyKind::Array { elem, .. }, ast::ExprKind::Repeat { value, .. }) => self.is_unset_value(*value, *elem),
            (TyKind::Array { elem, .. }, ast::ExprKind::Array(elements)) => elements.iter().all(|&part| self.is_unset_value(part, *elem)),
            (TyKind::Array { .. }, _) => false,
            // (the first variant, and zeros in it)
            (TyKind::Enum(_), kind) => {
                let (name, args) = match kind {
                    ast::ExprKind::Call { callee, args } => (&ast.expr(*callee).kind, args.as_slice()),
                    name => (name, &[][..]),
                };
                let ast::ExprKind::TypeName(name) = name else { return false };
                let first = self.types().variants(ty).and_then(<[_]>::first);
                let fields = first.and_then(|first| first.payload).and_then(|payload| self.types().fields(payload));
                matches!(self.visible_symbol(name), Some(Symbol::Variant(_, 0))) && parts(args, fields.unwrap_or_default())
            }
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

    /// The type of a function with such a signature, and the types its
    /// parameters and its result have.
    pub(super) fn type_of_func(&mut self, sig: &'a ast::FuncSig, params: &[TyId], result: TyId) -> TyId {
        let names = sig.params.iter().filter_map(|param| match &param.kind {
            ParamKind::Value { name, .. } if !param.comptime => Some(name.as_ref()),
            _ => None,
        });
        let params: Vec<Field> = names.zip(params).map(|(name, &ty)| Field::new(name, ty)).collect();
        let types = &self.program.types;
        let results: Fields = match (types.fields(result), self.result_names(sig).as_slice()) {
            _ if types.is_unit(result) => Fields::packed(Vec::new()),
            (Some(fields), _) if self.several_results(sig) => fields.clone(),
            (_, [ast::Field { name: Some(name), .. }]) => Fields::packed(vec![Field::new(Some(name), result)]),
            _ => Fields::packed(vec![Field::part(result)]),
        };
        self.program.types.func(Fields::packed(params), results)
    }

    /// An exported function that takes a `[*]T` is given an address by the
    /// host and no length, which nothing can check (reference 7.2).
    fn many_pointer_params(&mut self, sig: &ast::FuncSig, params: &[TyId]) {
        for (param, &ty) in sig.params.iter().zip(params) {
            let ParamKind::Value { name: Some(name), .. } = &param.kind else { continue };
            if let super::types::TyKind::Many { mutable, to } = *self.types().held(ty) {
                let (name, of, writes) = (&name.text, self.show(to), if mutable { "mut " } else { "" });
                self.warn(
                    param.span.start,
                    format!("exported function parameter '{name}' uses [*] many-pointer — consider []{writes}{of} slice for a safe API"),
                );
            }
        }
    }

    /// The types of a signature: its parameters', and what it gives.
    pub fn signature_types(&mut self, sig: &'a ast::FuncSig) -> (Vec<TyId>, TyId) {
        let mut params = Vec::new();
        for param in &sig.params {
            let ParamKind::Value { ty, .. } = &param.kind else { continue };
            let param = self.resolve_type(*ty);
            params.push(self.held(param, self.ast.ty(*ty).span.start));
        }
        let result = self.result_type(sig, &params);
        (params, result)
    }

    /// What a call of a function of the module is checked against, and how
    /// a message shows its type.
    pub fn declared_as_func(&mut self, id: FuncId, sig: &'a ast::FuncSig, params: Vec<TyId>, result: TyId) {
        let several = self.several_results(sig);
        let ty = self.type_of_func(sig, &params, result);
        let info = &mut self.funcs[id.0 as usize];
        info.ty = ty;
        info.params = params;
        info.result = result;
        info.several = several;
        self.applied.unsigned.remove(&id);
    }

    /// The type a function gives: a result with a name is its type, and
    /// several are a tuple, or a struct where they have names.
    /// `params`: the types of its parameters, whose registers are counted
    /// once every type of the signature is resolved.
    pub fn result_type(&mut self, sig: &'a ast::FuncSig, params: &[TyId]) -> TyId {
        let Some(written) = sig.result else {
            self.registers_of_params(params, sig);
            return TyId::UNIT;
        };
        let at = self.ast.ty(written).span.start;
        let mut parts = Vec::new();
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
                // (each result is held by itself, as a variable where it is named)
                for field in fields {
                    let ty = self.resolve_type(field.ty);
                    let ty = self.held(ty, self.ast.ty(field.ty).span.start);
                    refused |= ty.is_error();
                    parts.push((ty, self.begins(field.name.as_ref(), field.ty)));
                    out.push(super::types::Field::new(field.name.as_ref(), ty));
                }
                // (one that a block body names is its variable from there on)
                self.fields_declared(fields);
                if refused {
                    TyId::ERROR
                } else if let [one] = out.as_slice() {
                    one.ty
                } else {
                    self.program.types.tuple(super::types::Fields::packed(out))
                }
            }
            _ => {
                let ty = self.resolve_type(written);
                self.held(ty, at)
            }
        };
        self.registers_of_params(params, sig);
        if parts.is_empty() || ty.is_error() {
            parts = vec![(ty, at)];
        }
        if !self.registers_within(&parts, given_over) {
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
                Some(state) => state.has(local),
            };
            let ty = self.locals[local.0 as usize].ty;
            if !assigned {
                self.unassigned(local, at, "returning");
            }
            parts.push(hir::Expr { kind: hir::ExprKind::Local(local, When::default()), ty: Ty::Is(ty), span });
        }
        let result = self.result;
        if self.types().is_unit(result) {
            return None;
        }
        if parts.len() == 1 {
            return parts.pop();
        }
        Some(hir::Expr { kind: hir::ExprKind::Tuple { parts, order: None, literal: None, constants: false }, ty: Ty::Is(result), span })
    }

    /// The type a type expression writes, in a signature, a cast or after a
    /// colon: as a whole it is held to the size that a declared type is.
    pub fn resolve_type(&mut self, ty: ast::TypeId) -> TyId {
        let resolved = self.type_part(ty);
        self.held_to_parts(resolved, false, self.ast.ty(ty).span.start)
    }

    /// The type that a part of a type is written as, or a declared one's
    /// body, which is held to its size where it is declared.
    pub fn type_part(&mut self, ty: ast::TypeId) -> TyId {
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
                [one] if one.name.is_none() => self.type_part(one.ty),
                _ => self.composite_type(fields, written.span),
            },
            TypeKind::Named(name) => self.named_type(name),
            TypeKind::Array { len, mut_after, of } => self.array_type(len, *mut_after, *of, written.span),
            TypeKind::Pointer { mutable, to } => self.pointer_type(*mutable, *to, written.span),
            TypeKind::ManyPointer { mutable, to } => self.many_type(*mutable, *to, written.span),
            TypeKind::Slice { mutable, of } => self.slice_type(*mutable, *of, written.span),
            TypeKind::Optional(of) => self.optional_type(*of, written.span),
            TypeKind::Func { param, result } => self.func_type(*param, *result),
            TypeKind::Apply { name, args } => self.apply(name, args, written.span),
        }
    }

    // -------------------------------------------------------------- functions

    /// Nothing of the body checked before is left for the one written at
    /// `span`.
    fn begin_function(&mut self, result: TyId, span: Span) {
        self.notes.begin(span);
        self.outer.clear();
        self.locals.clear();
        self.let_values.clear();
        self.copies.clear();
        self.scopes.clear();
        self.scopes.push(Scope::default());
        self.frames.clear();
        self.deferring = None;
        self.state = Some(Flow::default());
        self.gone = Flow::default();
        self.registers = Registers::default();
        self.made.set(FIRST_MADE);
        self.sums = Sums::default();
        self.history.borrow_mut().clear();
        self.hints = Hints::default();
        self.cause = Cause::Nothing;
        self.blocks.clear();
        self.capturing = None;
        self.frozen = None;
        self.result = result;
    }

    /// No function is around what is checked next, written at `span`: also
    /// none that was checked before it, of this module or of another.
    fn no_body(&mut self, span: Span) {
        self.begin_function(TyId::UNIT, span);
        self.scopes.clear();
        self.cx = FuncCx::default();
        self.whole = span;
        self.state = None;
    }

    pub(super) fn function(&mut self, id: FuncId, decl: &'a Decl, export: Option<String>, span: Span) -> hir::Func {
        let DeclKind::Func(f) = &decl.kind else { unreachable!() };
        let info = &self.funcs[id.0 as usize];
        let (name, result, ty) = (info.name.clone(), info.result, info.ty);
        let types = info.params.clone();
        // (what the host may call is the entry's alone)
        // (the host sees what the entry exports, and no other module)
        let export = export.filter(|_| self.current == 0);
        self.begin_function(result, decl.span);
        self.cx = FuncCx { id, path: name.clone(), own: own_names(self.ast, f, decl.span), inline: f.inline, ..FuncCx::default() };
        self.whole = decl.span;
        let (params, body) = self.signature_and_body(f, &types, result, decl.span);
        self.finish_range_hints();
        let owner = format!("function '{}'", f.name.as_ref().map_or("anonymous", |n| n.text.as_str()));
        // (what a generic's declaration comes to is not compiled)
        if !self.look {
            self.check_size(&owner, decl.span, self.counted(&f.body), &body, matches!(f.body, Body::Block(_)));
        }
        self.funcs[id.0 as usize].takes = std::mem::take(&mut self.cx.takes);
        hir::Func {
            id,
            inline: f.inline,
            stmts: hir::in_source_order(std::mem::take(&mut self.cx.stmts)),
            of_test: false,
            captures: Vec::new(),
            nested_in: None,
            name: format!("{}{name}", self.names().prefix),
            params,
            ty,
            locals: std::mem::take(&mut self.locals),
            result,
            body,
            ends: self.reached(),
            export,
            test: None,
            title: None,
            span,
        }
    }

    fn test(&mut self, name: &str, written: String, test: &'a ast::TestDecl, span: Span) -> hir::Func {
        // (a test is no function a call names: its number is its own)
        let id = FuncId(self.funcs.len() as u32);
        self.funcs.push(FuncInfo::new(name.to_string(), Vec::new(), TyId::UNIT));
        let cx =
            FuncCx { id, path: name.to_string(), own: test_names(self.ast, &test.items, span), test: Some(written), ..FuncCx::default() };
        // The groups around it are set aside: it sees what they declare
        self.enter(cx, TyId::UNIT);
        self.scopes.push(Scope::default());
        self.block_begins();
        self.whole = span;
        self.flow.push(Vec::new());
        let body = self.statements(&test.items);
        self.falls_off(&body);
        self.finish_range_hints();
        self.widened_late(&body);
        self.block_ends();
        self.end_scope();
        self.flow_said();
        let ends = self.reached();
        let owner = format!("test \"{}\"", String::from_utf8_lossy(&test.name.bytes));
        self.check_size(&owner, span, super::size::Counted::Stmts(&test.items), &body, true);
        let (locals, cx) = self.leave_nested();
        hir::Func {
            inline: false,
            stmts: hir::in_source_order(cx.stmts),
            id,
            of_test: true,
            captures: Vec::new(),
            nested_in: None,
            name: name.to_string(),
            params: 0,
            ty: TyId::ERROR,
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
            bound: false,
            reads: hir::Reads::All,
        });
        id
    }

    // ------------------------------------------------------------------- flow

    pub fn assign(&mut self, local: LocalId) {
        // (and the named result whose name the variable has)
        let result = self.cx.result_names.iter().find(|(named, _)| *named == local).map(|&(_, result)| result);
        if let Some(state) = &mut self.state {
            for local in std::iter::once(local).chain(result) {
                state.assign(local);
            }
        }
        // (what it held, it holds no more)
        self.sets(&self.whole(Place::Local(local), self.locals[local.0 as usize].ty));
    }

    /// Whether control goes on from here.
    pub fn reached(&self) -> bool {
        self.state.as_ref().is_some_and(Flow::reached)
    }

    /// What was just checked traps wherever it runs.
    pub fn traps(&mut self) {
        if let Some(state) = &mut self.state {
            state.trapped += 1;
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

    /// The path being checked ends here and meets another: what is known
    /// where either was taken.
    pub(super) fn path_joins(&mut self, other: Assigned) -> Assigned {
        let here = self.state.take();
        self.join(other, here)
    }

    /// What is assigned where either path may have been taken.
    ///
    /// In the look at a generic's declaration, an order that one path said
    /// and the other knows for some number is known so after them: with
    /// `x + n < len` on one and `x + 2 < len` on the other, both are, as
    /// they are one where `n` is 2 (reference 8.7).
    pub(super) fn join(&mut self, a: Assigned, b: Assigned) -> Assigned {
        match (a, b) {
            (None, other) | (other, None) => other,
            (Some(a), Some(b)) if self.look && self.sums.has_open() => {
                let mut one_sided = Vec::new();
                let paths = [b.clone(), a.clone()];
                let mut met = a.meet_noting(b, &|a, b| self.joined_value(a, b), &mut one_sided);
                if one_sided.is_empty() {
                    return Some(met);
                }
                let (around, by_some) = (self.state.take(), self.by_some.get());
                for (other, ours) in paths.into_iter().zip([true, false]) {
                    // (the path that did not say it)
                    self.state = Some(other);
                    for &(pair, strict, _) in one_sided.iter().filter(|(_, _, of)| *of == ours) {
                        let Some((low, high)) = self.sums.pair_of(pair) else { continue };
                        let (low, high) = (self.side_of(self.value_sum(low)), self.side_of(self.value_sum(high)));
                        if self.at_most(&low, &high, strict) {
                            met.facts.ordered_for_some(pair, strict);
                        }
                    }
                }
                self.by_some.set(by_some);
                self.state = around;
                Some(met)
            }
            (Some(a), Some(b)) => Some(a.meet(b, &|a, b| self.joined_value(a, b))),
        }
    }

    /// What holds where a condition is either of two that hold, or
    /// not both of two: `||` narrows only where it is false, and `&&`
    /// where it is true (reference, Ranged Integers), so what was said
    /// is what had been said `before` the condition.
    pub(super) fn either(&mut self, a: Assigned, b: Assigned, before: &Option<Facts>) -> Assigned {
        let mut met = self.join(a, b);
        if let (Some(met), Some(before)) = (&mut met, before) {
            met.facts.known_as(before);
        }
        met
    }

    /// A block begins: what comparisons say in it is known to its end
    /// (reference, Ranged Integers: Where a comparison holds).
    pub(super) fn block_begins(&mut self) {
        self.goes_on();
        let unreached = self.unreached();
        let known = self.state.as_ref().map(|state| state.facts.clone());
        if let Some(scope) = self.scopes.last_mut() {
            (scope.known, scope.unreached) = (known, unreached);
        }
    }

    /// A block ends: what was said in it is said no more, and its
    /// deferred calls run.
    pub(super) fn block_ends(&mut self) {
        let innermost = self.scopes.len() - 1;
        let state = self.state.take();
        self.state = self.left(innermost, state);
        // (what is not reached in it is not gone on from)
        if self.unreached() && !self.scopes[innermost].unreached {
            self.leaves();
        }
    }

    /// Control goes elsewhere from here: what is next is not reached.
    pub(super) fn leaves(&mut self) {
        if let Some(state) = self.state.take() {
            self.gone = state;
        }
    }

    /// Something is next that control may not reach. That is read as if
    /// what is before it had gone on, to the end of the block, so that code
    /// after a `return` that is there for a while is right where it was;
    /// and nothing that is said or written there counts for code that runs
    /// (`Flow::meet`, `block_ends`).
    pub(super) fn goes_on(&mut self) {
        if self.state.is_none() {
            self.state = Some(self.gone.clone().gone());
        }
    }

    /// Whether control does not reach here.
    pub(super) fn unreached(&self) -> bool {
        self.state.as_ref().is_none_or(Flow::unreached)
    }

    /// The loop or the `do` around this that has a name.
    fn frame_named(&mut self, label: &ast::Name) -> Option<usize> {
        let frame = self.frames.iter().rposition(|f| f.named(&label.text));
        let declared = frame.and_then(|frame| self.frames[frame].label.as_ref()).map(|label| label.span.start);
        self.name_of(label, declared.map_or(Thing::Unknown, Thing::Declared));
        frame
    }

    /// A loop or a `do` starts here.
    fn opens(&mut self, kind: FrameKind, label: Option<&ast::Name>) {
        let label = label.cloned();
        let (scopes, unreached) = (self.scopes.len(), self.unreached());
        self.frames.push(Frame { kind, label, breaks: Vec::new(), broke: false, continued: false, scopes, unreached, start: None });
    }

    /// What is known where the blocks from the `from`th open one are left
    /// for, from `state` where the way out is: what was said in them is
    /// said no more, what an assignment that is left was setting is
    /// written, and their deferred calls have run, the last declared first. Each finds what it was assumed to find, reads its variables
    /// as they are there, and writes what it writes; one that traps is the
    /// last thing that runs.
    fn left(&mut self, from: usize, state: Assigned) -> Assigned {
        let mut state = state?;
        if let Some(known) = self.scopes[from..].iter().find_map(|scope| scope.known.as_ref()) {
            state.facts.known_as(known);
        }
        let here = self.state.replace(state);
        let mut unassigned = Vec::new();
        let mut settings = self.settings.len();
        for scope in (from..self.scopes.len()).rev() {
            while settings > 0 && self.settings[settings - 1].inside(scope) {
                settings -= 1;
                self.set_in_part(settings);
            }
            let mut calls = std::mem::take(&mut self.scopes[scope].deferred);
            for call in calls.iter_mut().rev() {
                self.runs(&call.run);
                let Some(state) = &mut self.state else { continue };
                call.reads.retain(|&(local, at)| {
                    let assigned = state.has(local);
                    if !assigned {
                        unassigned.push((local, at));
                    }
                    assigned
                });
                state.trapped += u32::from(call.traps);
            }
            self.scopes[scope].deferred = calls;
        }
        let state = std::mem::replace(&mut self.state, here);
        sort_by_key(&mut unassigned, |&(_, at)| at);
        for (local, at) in unassigned {
            self.unassigned(local, at, "reading it");
        }
        state
    }

    /// The number of a new value: no number is given twice.
    pub(super) fn make(&self) -> Value {
        self.make_run(1)
    }

    /// The first of the numbers of `count` new values, one after another.
    pub(super) fn make_run(&self, count: u32) -> Value {
        let first = self.made.get().checked_add(1);
        let last = first.and_then(|first| first.checked_add(count.saturating_sub(1)));
        self.made.set(last.expect("fewer values than numbers for them"));
        first.unwrap_or_default()
    }

    // ------------------------------------------------------------- statements

    /// A block's statements, in a scope of its own.
    pub fn block(&mut self, block: ast::BlockId) -> Vec<Stmt> {
        let ast = self.ast;
        self.deeper(1);
        self.scopes.push(Scope::default());
        self.block_begins();
        let stmts = self.statements(&ast.block(block).stmts);
        self.falls_off(&stmts);
        self.block_ends();
        self.end_scope();
        self.shallower(1);
        stmts
    }

    /// A block's scope ends, whose end was said (`block_ends`).
    pub fn end_scope(&mut self) {
        let scope = self.scopes.pop().expect("a scope to end");
        // What its deferred calls take in, as often and as deep as written out
        for deferred in scope.defers {
            for used in &mut self.cx.takes.uses[deferred.uses] {
                used.times = used.times.saturating_mul(deferred.times);
                used.depth += deferred.lift;
            }
        }
        if let Some(parent) = self.scopes.last_mut() {
            // (the variables of its lets: a loop's variable is none, nor is
            // a name an `if let` binds)
            let lets = scope.let_word.is_none();
            let ended = scope.names.into_iter().filter(|b| lets && !b.loop_var && !b.param && b.own.is_none());
            parent.ended.extend(ended.map(|b| (b.name, b.at)));
            parent.ended.extend(scope.ended);
        }
    }

    /// A condition that is a bool, with what is assigned where it is true
    /// and where it is false. `self.state` is left as it is after the
    /// condition, whichever it was. (A condition that takes a value apart
    /// is `arm`'s.)
    pub(super) fn bool_condition(&mut self, e: ExprId) -> (hir::Expr, Assigned, Assigned) {
        let cond = self.infer(e);
        let (when_true, when_false) = self.take_branches();
        if cond.is_error() || self.is_bool(&cond.ty) {
            return (cond, when_true, when_false);
        }
        let (shown, tested) = (self.show_ty(&cond.ty), self.brand_tested(&cond));
        self.error(cond.span.start, format!("condition must be bool, not {shown}{tested}"));
        (hir::Expr::error(cond.span), when_true, when_false)
    }

    pub(super) fn statement(&mut self, id: StmtId, out: &mut Vec<Stmt>) {
        self.deeper(1);
        // (it is no part of an expression that it is in)
        let (in_range, storing) = (std::mem::take(&mut self.global_sums), std::mem::take(&mut self.storing));
        // (nothing is asked of its expressions after it)
        let kept = self.moments.kept();
        let within = std::mem::replace(&mut self.heard.0, self.ast.stmt(id).span);
        let from = out.len();
        self.statement_at(id, out);
        self.places(self.ast.stmt(id).span.start, from, out);
        self.heard.0 = within;
        self.moments.keep(kept);
        (self.global_sums, self.storing) = (in_range, storing);
        self.shallower(1);
    }

    /// What is wrong with a `let` that has no value.
    fn valueless(&mut self, pattern: &ast::Pattern, declared: Option<TyId>) {
        let needs = if declared.is_some() { "without a value needs one variable name" } else { "needs a type or a value" };
        self.error(pattern.span.start, format!("a declaration {needs}"));
    }

    /// Says where the statements from the one numbered `from` on start in
    /// the source, for a source map.
    pub(super) fn places(&self, at: u32, from: usize, out: &mut Vec<Stmt>) {
        if self.says_where {
            let code = out.split_off(from);
            out.extend(code.into_iter().flat_map(|stmt| [Stmt::At(at), stmt]));
        }
    }

    /// The value given to a target that is refused: the target is one
    /// mistake, and the value another, so it is checked for what it is by
    /// itself, against the target's type where it has one all the same
    /// (`refused_target`).
    fn value_of_refused(&mut self, op: AssignOp, value: ExprId, target: Span, stmt: Span) {
        let known = self.refused_target.take();
        match (op, known) {
            (AssignOp::Op(op), _) => {
                let read = hir::Expr { kind: hir::ExprKind::Error, ty: Ty::Is(known.unwrap_or(TyId::ERROR)), span: target };
                self.compound(op, read, known.unwrap_or(TyId::ERROR), value, stmt);
            }
            (AssignOp::Set, Some(ty)) => {
                self.check_to(value, ty, "");
            }
            // (a none and an empty literal have their type from the target)
            (AssignOp::Set, None) => {
                self.check_to(value, TyId::ERROR, "");
            }
        }
    }

    fn statement_at(&mut self, id: StmtId, out: &mut Vec<Stmt>) {
        let ast = self.ast;
        let stmt = ast.stmt(id);
        let at = stmt.span.start;
        let declares = if matches!(stmt.kind, StmtKind::Let { .. }) { stmt.span.end } else { at };
        self.cx.stmts.push((at, stmt.span.end, declares));
        // (what the statement writes is put down to it, and its
        // comparisons are the ones a `let` before it can hold a side of)
        self.cause = Cause::Stmt(at);
        self.statement_states(&stmt.kind);
        match &stmt.kind {
            StmtKind::Item(decl) => match &decl.kind {
                DeclKind::Test(_) => {}
                DeclKind::Func(f) => self.nested_function(decl, f),
                DeclKind::Def { name, value } if self.cx.test.is_some() => {
                    let id = self.defs.len();
                    self.defs.push(Def {
                        name: name.text.clone(),
                        state: DefState::Pending(*value, decl.span.start),
                        taken: None,
                        written_bool: false,
                    });
                    self.def_exprs.push(*value);
                    self.defs_above = id;
                    self.def_value(id);
                    self.defs_above = self.defs.len();
                    self.bind_own(name, Symbol::Def(id));
                }
                DeclKind::Data(d) if self.cx.test.is_some() => {
                    let id = self.datas.len();
                    self.datas.push(super::memory::DataState::Pending);
                    self.data_decls.push((d, decl.span));
                    let was = std::mem::replace(&mut self.constant, true);
                    self.data(id, d, decl.span);
                    self.constant = was;
                    self.bind_own(&d.name, Symbol::Data(id));
                }
                // (the parser takes one in a test alone)
                DeclKind::Import(import) => self.import_in_test(import, decl.span),
                DeclKind::Data(_) => self.unsupported(decl.span, "data"),
                DeclKind::TypeFunc(f) => {
                    let inside = if self.cx.test.is_some() { "a test" } else { "a function" };
                    self.error(decl.span.start, format!("a generic type is declared at module level, not inside {inside}"));
                    // Known by name all the same, so that its uses say nothing more
                    self.bind_func(&f.name, None);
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
                            self.valueless(pattern, declared);
                            // (its names are variables all the same)
                            self.refused_pattern(pattern, false);
                            return;
                        };
                        let written = *value;
                        let value = match declared {
                            Some(ty) => self.check_to(*value, ty, ""),
                            None => {
                                let value = self.infer(*value);
                                self.declared_as(value, Taken::Any)
                            }
                        };
                        // (a `let` holds its value, whoever wrote the type,
                        // and a type that is written is the pattern's
                        // where the value is refused)
                        let ty = match declared {
                            Some(ty) if value.is_error() => ty,
                            None if value.is_error() => self.refused_shape(&value, written, pattern),
                            Some(_) => value.ty(),
                            None => {
                                let ty = if value.is_error() { TyId::ERROR } else { self.with_ranges(&value) };
                                let ty = self.held(ty, pattern.span.start);
                                self.program.types.base(ty)
                            }
                        };
                        let mut takers = Vec::new();
                        self.let_pattern(pattern, ty, value.is_nothing(), &mut takers);
                        if !value.is_error() {
                            // (each variable is at most what its part
                            // of the value is)
                            self.pattern_holds(&takers, &value, declared.is_some());
                            out.push(Stmt::Unpack(takers, value));
                        }
                        return;
                    }
                };
                let mut constant = None;
                let mut given = None;
                let value = match (declared, value) {
                    (Some(ty), Some(value)) => {
                        self.laid_ranged = None;
                        // (a plain type written takes the value's range as
                        // one with no type does: a ranged one has its own)
                        let (value, had) = self.check_given(*value, ty, "");
                        given = had;
                        Some(value)
                    }
                    (None, Some(written)) => {
                        self.laid_ranged = None;
                        let value = self.infer(*written);
                        if let Ty::Lit(set) = &value.ty {
                            constant = Some((value.span, set.clone()));
                        }
                        let value = self.declared_as(value, Taken::Any);
                        // (one of several literals has not the type to write)
                        let own = &self.ast.expr(self.ungrouped(*written)).kind;
                        if !matches!(own, ast::ExprKind::Unary { op: ast::UnOp::Ref, .. }) {
                            self.laid_ranged = None;
                        }
                        Some(value)
                    }
                    (Some(_), None) if name.is_some() => None,
                    (_, None) => {
                        self.valueless(pattern, declared);
                        Some(hir::Expr::error(pattern.span))
                    }
                };
                // A variable has the plain type of its value: a range is a
                // fact about a value, not a type to hold others in
                let ty = match declared {
                    Some(ty) => ty,
                    None => {
                        // (a `let` holds its value, whoever wrote the type:
                        // one too large is said with the ranges it has)
                        let ty =
                            value.as_ref().map_or(TyId::ERROR, |value| if value.is_error() { value.ty() } else { self.with_ranges(value) });
                        let ty = self.held(ty, pattern.span.start);
                        self.program.types.base(ty)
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
                let copy = value.as_ref().and_then(|value| self.copy_of(value, ty, &name.text, "let"));
                let local = self.new_local(&name.text, ty, name.span.start);
                self.locals[local.0 as usize].plain_if_one = true;
                self.bind(name, local, false);
                if let Some(copy) = copy {
                    self.holds_copy(name, &copy);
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
                            self.hints.placed.insert(local);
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
                    // (a range, or a fallback where it is none: whether
                    // anything after reads it whole)
                    if matches!(value.kind, hir::ExprKind::Range { .. } | hir::ExprKind::Coalesce { .. }) && self.types().is_slice(ty) {
                        self.locals[local.0 as usize].reads = self.reads_after(&name.text);
                    }
                    out.push(Stmt::Let(self.whole(Place::Local(local), ty), value));
                }
            }
            StmtKind::Assign { target, op, value } if matches!(ungrouped(ast, *target), ast::ExprKind::Range { .. }) => {
                self.range_assigned(*target, *op, *value, at, out);
            }
            StmtKind::Assign { target, op, value } => {
                self.refused_target = None;
                if let Some(place) = self.memory_target(*target) {
                    if place.is_error() {
                        self.value_of_refused(*op, *value, place.span, stmt.span);
                        return;
                    }
                    self.part_at_word(*target);
                    let ty = place.ty();
                    let written = *value;
                    self.setting_starts(at, Vec::new(), self.types().set_by_parts(ty));
                    let value = match op {
                        AssignOp::Set => self.check_to(*value, ty, ""),
                        // (`p op= e` computes with what `p = p op e` reads:
                        // what was said of what the place holds is said of
                        // this read, until something is written. The store
                        // reads it at the address it works out once.)
                        AssignOp::Op(op) => {
                            let mut value = self.compound(*op, place.clone(), ty, *value, stmt.span);
                            value.reads_stored(place.span);
                            value
                        }
                    };
                    self.setting_ends();
                    // What is stored as bytes: a literal that is one byte
                    // over and over, of more parts than are stored one by
                    // one, and a value that lies in memory as the place
                    // holds it (reference 11.4)
                    if matches!(op, AssignOp::Set) && !value.is_error() {
                        let types = self.types();
                        if types.count(ty) > hir::MOST_MOVED && hir::literal_byte(types, &value).is_some() {
                            self.notes.body.stores.insert(written, Stored::Fill);
                        } else if matches!(value.kind, hir::ExprKind::At { .. }) && types.same(value.ty(), ty) {
                            self.notes.body.stores.insert(written, Stored::Bytes);
                        }
                    }
                    out.push(Stmt::Store(place, value));
                    // (what is read from memory after it is another value)
                    self.stored();
                    self.hints.stores += 1;
                    return;
                }
                let target_expr = ast.expr(*target);
                let part = !matches!(ungrouped(ast, *target), ast::ExprKind::Ident(_));
                self.writing_part = part;
                self.refused_target = None;
                let found = self.target(*target);
                self.writing_part = false;
                let Some((place, ty)) = found else {
                    // The target is one mistake, and the value another: it
                    // is checked for what it is by itself, against the
                    // target's type where it has one all the same
                    self.value_of_refused(*op, *value, target_expr.span, stmt.span);
                    return;
                };
                self.part_at_word(*target);
                // (a variable assigned whole is no copy any more)
                if let (Place::Local(local), false) = (place.root, part) {
                    self.copies.remove(&local);
                    self.copy_replaced(self.locals[local.0 as usize].at);
                }
                // A part is written to a variable that has a value
                if let (Place::Local(local), true) = (place.root, part) {
                    if !self.assigned(local) {
                        let name = self.locals[local.0 as usize].name.clone();
                        // (said with what else is found unassigned, once)
                        if !self.cx.unassigned.contains(&local) {
                            self.cx.unassigned.push(local);
                            self.flow_error(
                                target_expr.span.start,
                                format!("'{name}' may be unassigned here: assign the whole variable before writing a part"),
                                false,
                            );
                        }
                        self.assign(local);
                    }
                }
                let set = place;
                let by_parts = self.types().set_by_parts(ty).then_some(set);
                self.setting_starts(at, by_parts.into_iter().collect(), false);
                // (what a whole variable is given: its value, as a `let`
                // gives one)
                let (mut gives, mut given) = (None, None);
                match op {
                    AssignOp::Set => {
                        let written = *value;
                        let said = self.diagnostics.len();
                        let value;
                        (value, given) = self.check_given(written, ty, "");
                        if self.diagnostics.len() > said {
                            let seen = self.seen_type(written);
                            let why = self.always_there(*target, written, seen, ty);
                            let refused = &mut self.diagnostics[said];
                            refused.hint = Some(refused.message.len());
                            refused.message.push_str(&why);
                        }
                        if let (Place::Local(local), false) = (place.root, part) {
                            // (asked before the variable is written:
                            // what it held says whether it was given it)
                            gives = self.assignment_holds(local, written, &value);
                            self.assign(local);
                        }
                        out.push(Stmt::Set(place, value));
                    }
                    AssignOp::Op(op) => {
                        // (what is read is the variable that is assigned,
                        // also where a def has its name)
                        let mut root = target_expr;
                        while let ast::ExprKind::Paren(of)
                        | ast::ExprKind::Field { expr: of, .. }
                        | ast::ExprKind::TupleIndex { expr: of, .. }
                        | ast::ExprKind::Index { expr: of, .. } = &root.kind
                        {
                            root = ast.expr(*of);
                        }
                        let around = match place.root {
                            Place::Local(local) => self.assigned_root.replace((root.span.start, local)),
                            Place::Global(_) => self.assigned_root.take(),
                        };
                        let read = self.infer(*target);
                        self.assigned_root = around;
                        let value = self.compound(*op, read, ty, *value, stmt.span);
                        // (what an operator gives is of no type that a
                        // range written for the variable is known to take)
                        out.push(Stmt::Set(place, value));
                    }
                }
                // (what the assignment computes is read before it: from its
                // end on, what was known of the registers it writes is not)
                self.setting_ends();
                self.cause = Cause::Stmt(at);
                self.sets(&set);
                if let Place::Local(local) = set.root {
                    self.hints.assigned(local, set.first, set.count, target_expr.span, given);
                    if let Some(held) = gives {
                        self.assignment_gives(local, held);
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
                    // The name alone traps, unless something declares it. It
                    // is a way out of the block, as a `return` is, where
                    // another trap is none (reference, How long it lasts)
                    _ if self.is_unreachable(*e) => {
                        out.push(Stmt::Unreachable);
                        self.leaves();
                    }
                    _ => {
                        let value = self.infer(*e);
                        let value = self.declared_as(value, Taken::Nothing);
                        out.push(Stmt::Expr(value));
                    }
                }
            }
            StmtKind::While { cond, body } => {
                // A loop owns its condition: a break there leaves the loop
                self.opens(FrameKind::Loop, None);
                // (what is wrong with a `while let` is said where its `let` is)
                let branch_at = match cond {
                    Cond::Let { at, .. } => *at,
                    Cond::Expr(_) => at,
                };
                self.loop_starts(Again::While(cond, *body));
                let arm = self.arm(cond, branch_at, "while let", *body);
                self.state = arm.when_true;
                let mut body = self.block(*body);
                let binds = arm.binds.is_some();
                self.end_arm(arm.binds, &mut body);
                let frame = self.loop_ends();
                // The loop is left where the condition is false, or by a break
                self.state = frame.breaks.into_iter().fold(arm.when_false, |state, at_break| self.join(state, Some(at_break)));
                if binds {
                    // A `while let` is the loop whose one `if let` leaves it
                    let leave = vec![Stmt::Break { frame: 0, when: None }];
                    let mut body = vec![Stmt::If { branches: vec![(arm.cond, body)], otherwise: leave }];
                    self.places(branch_at, 0, &mut body);
                    out.push(Stmt::Loop { label: None, body });
                } else {
                    out.push(Stmt::While { cond: arm.cond, body });
                }
            }
            StmtKind::Loop { label, body } => {
                self.label_is_new(label);
                let named = label.as_ref().map(|l| l.text.as_str());
                self.opens(FrameKind::Loop, label.as_ref());
                let label = label.as_ref().map(|l| l.text.clone());
                self.loop_starts(Again::Body(named, *body));
                let body = self.block(*body);
                let frame = self.loop_ends();
                self.leaves();
                self.state = frame.breaks.into_iter().fold(None, |state, at_break| self.join(state, Some(at_break)));
                out.push(Stmt::Loop { label, body });
            }
            StmtKind::Do { label, body } => {
                self.label_is_new(label);
                self.opens(FrameKind::Do, label.as_ref());
                let label = label.as_ref().map(|l| l.text.clone());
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
                        if !self.types().is_unit(result) && !result.is_error() && !named {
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
                self.left(0, at_return);
                self.written_deferred(0, self.cx.takes.depth);
                let (when, after) = match guard {
                    Some((cond, _, when_false)) => (Some(cond), when_false),
                    None => (None, None),
                };
                if when.is_some() {
                    self.state = after;
                } else {
                    self.leaves();
                }
                out.push(Stmt::Return { value, when });
            }
            StmtKind::Break { label, when } => {
                let frame = match label {
                    None => self.frames.len().checked_sub(1),
                    Some(label) => self.frame_named(label),
                };
                // (where it goes is said before what its condition is)
                match (frame, label) {
                    (Some(frame), _) => {
                        if self.deferring.is_some_and(|inside| frame < inside) {
                            // (it is no way on from here all the same)
                            self.error(at, "cannot break out of a deferred expression");
                        }
                    }
                    (None, None) if self.cx.nested.is_some() => self.error(at, "cannot break out of a nested function"),
                    (None, None) => self.error(at, "cannot break outside a loop or do"),
                    (None, Some(label)) if self.names_outside(&label.text) => self.error(at, "cannot break out of a nested function"),
                    (None, Some(label)) => {
                        self.error(label.span.start, format!("'{}' names no do block or loop around this break", label.text))
                    }
                }
                let when = when.map(|c| self.when(c));
                let Some(frame) = frame else {
                    // (refused, it is no way on from here all the same)
                    if when.is_none() {
                        self.leaves();
                    }
                    return;
                };
                // What is assigned where it breaks: where its condition is true
                let at_break = match &when {
                    Some((_, when_true)) => when_true.clone(),
                    None => self.state.clone(),
                };
                let at_break = self.left(self.frames[frame].scopes, at_break);
                self.written_deferred(self.frames[frame].scopes, self.cx.takes.depth);
                // (what is not reached in the loop does not leave it)
                let left = &mut self.frames[frame];
                left.breaks.extend(at_break.filter(|state| left.unreached || !state.unreached()));
                left.broke = true;
                if when.is_none() {
                    self.leaves();
                }
                out.push(Stmt::Break { frame: (self.frames.len() - 1 - frame) as u32, when: when.map(|(cond, _)| cond) });
            }
            StmtKind::Continue { label, when } => {
                let frame = match label {
                    None => self.frames.iter().rposition(|f| f.kind == FrameKind::Loop),
                    Some(label) => self.frame_named(label),
                };
                // (where it goes is said before what its condition is)
                let frame = match frame {
                    Some(frame) if self.frames[frame].kind == FrameKind::Loop => {
                        if self.deferring.is_some_and(|inside| frame < inside) {
                            // (it is no way on from here all the same)
                            self.error(at, "cannot continue out of a deferred expression");
                        }
                        Some(frame)
                    }
                    Some(_) => {
                        let label = label.as_ref().expect("a do is found by its name");
                        let message = format!(
                            "'{0}' is a do, which has no head to continue to: break {0} leaves it, and continue goes to the head of a loop",
                            label.text
                        );
                        self.error(label.span.start, message);
                        None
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
                        None
                    }
                };
                let when = when.map(|c| self.when(c));
                let Some(frame) = frame else {
                    if when.is_none() {
                        self.leaves();
                    }
                    return;
                };
                let at_continue = match &when {
                    Some((_, when_true)) => when_true.clone(),
                    None => self.state.clone(),
                };
                let at_continue = self.left(self.frames[frame].scopes, at_continue);
                self.written_deferred(self.frames[frame].scopes, self.cx.takes.depth);
                self.goes_back(at_continue, frame);
                self.frames[frame].continued = true;
                if when.is_none() {
                    self.leaves();
                }
                out.push(Stmt::Continue { frame: (self.frames.len() - 1 - frame) as u32, when: when.map(|(cond, _)| cond) });
            }
            StmtKind::Assert(cond) => {
                // Past an assert its condition is true
                let (cond, when_true, _) = self.bool_condition(*cond);
                // (one that is never true is a trap: nothing is past it)
                let never = matches!(cond.known(), Some((Const::Bool(false), _)));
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
                // A name by itself is that one error; what else is written
                // is checked still, for its own errors
                let is_call = matches!(call.kind, ast::ExprKind::Call { .. });
                if !is_call {
                    self.error(ast.expr(*e).span.start, "defer takes a call: defer f(x)");
                    if matches!(call.kind, ast::ExprKind::Ident(_)) {
                        return;
                    }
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
                // (and what it takes in, it takes in where it is written out)
                let takes = &mut self.cx.takes;
                let (from, least, deepest) = (takes.uses.len(), takes.least, std::mem::replace(&mut takes.deepest, takes.depth));
                // (what it writes is written where the block is left)
                let written = self.expr_writes(*e);
                let value = self.infer(*e);
                self.deferred_takes(from, least, deepest);
                let value = self.declared_as(value, Taken::Nothing);
                self.deferring = was;
                let reads = std::mem::replace(&mut self.pending, outer).unwrap_or_default();
                let traps = self.state.as_ref().is_some_and(|state| state.trapped > 0);
                self.cause = Cause::Stmt(at);
                let run = self.defers(&written, around, before);
                if !is_call {
                    return;
                }
                // A constructor is written as a call, and makes a value only
                if let ast::ExprKind::Call { callee, .. } = &call.kind {
                    let made = match &ast.expr(*callee).kind {
                        ast::ExprKind::TypeName(name) | ast::ExprKind::Ident(name) => {
                            matches!(self.visible_symbol(name), Some(Symbol::Type(_))) && self.lookup_local(name).is_none()
                        }
                        _ => self.reads_as_type(*callee),
                    };
                    if made {
                        let made = self.type_text(ast.expr(*callee).span);
                        self.error(
                            ast.expr(*e).span.start,
                            format!("defer takes a call of a function: {made}(...) makes a value, which nothing would take"),
                        );
                        return;
                    }
                }
                if let Some(scope) = self.scopes.last_mut() {
                    scope.deferred.push(DeferredCall { reads, traps, run });
                }
                out.push(Stmt::Defer(value));
            }
            StmtKind::PatternAssign { pattern, value } => self.pattern_assign(pattern, *value, at, out),
        }
    }

    /// Whether an expression that is a statement is the trap `unreachable`:
    /// the name alone, where no declaration gives it another meaning.
    pub(super) fn is_unreachable(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ast::ExprKind::Ident(name) => name.text == "unreachable" && self.scoped(name).is_none() && self.lookup_symbol(name).is_none(),
            _ => false,
        }
    }

    /// A part of the innermost loop that runs again after itself starts
    /// here: its body, or the count of a `for`.
    fn loop_starts(&mut self, again: Again<'a>) {
        let start = self.starts(again);
        if let Some(frame) = self.frames.last_mut() {
            frame.start = start;
        }
    }

    /// The body of the innermost loop ends here, and goes back to its start.
    fn loop_ends(&mut self) -> Frame {
        let end = self.state.clone();
        self.goes_back(end, self.frames.len() - 1);
        self.frames.pop().expect("a loop to end")
    }

    /// Control goes back from a place in a loop to its start, with what
    /// `state` says is there.
    fn goes_back(&mut self, state: Assigned, frame: usize) {
        let here = std::mem::replace(&mut self.state, state);
        let start = self.frames[frame].start.take();
        self.confirms_start(&start);
        self.frames[frame].start = start;
        self.state = here;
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
        self.variable_declared(name, Kind::Variable, local);
        // A name is one variable to the end of its block: no block inside
        // declares it again
        // (nor has it the name of a global or a def of the module; a
        // function's name it may have, which it hides)
        let taken = self.taken(name).filter(|(kind, _)| *kind != "a function of the module");
        let mut redeclares = None;
        if let Some(nested) = self.nested_named_before(&name.text, name.span.start) {
            let message = self.own_name_error(&name.text, nested);
            self.error(name.span.start, message);
            // (a nested function seen here stays the name)
            if self.lookup_nested(name).is_some() {
                return;
            }
        } else if let Some((kind, first_at)) = taken {
            let first = first_at.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
            // (a named result's name, whatever variable has it by now)
            let named_result = self.cx.results.iter().copied().find(|r| self.locals[r.0 as usize].name == name.text);
            let result = match (self.scoped(name), named_result) {
                (Some((Named::Local { .. }, 0, _)), Some(_)) => format!(": '{0}' is a named result; assign it, {0} = …", name.text),
                _ => String::new(),
            };
            let message = if loop_var {
                format!("'{}' is already declared: a loop variable cannot reuse the name of {kind}{first}", name.text)
            } else {
                format!("'{}' is already declared in this scope{first}{result}", name.text)
            };
            self.error(self.bind_at.unwrap_or(name.span.start), message);
            // (a def's name is its value wherever it is read, as a comptime
            // value parameter's is; where it is assigned, it is the
            // variable)
            if matches!(kind, "a def" | "a comptime value parameter") {
                let binding =
                    Binding { name: name.text.clone(), local, at: name.span.start, loop_var, param: false, own: None, first: None };
                self.scopes.last_mut().unwrap().behind.push(binding);
                return;
            }
            // The name is the new variable from here on all the same. A
            // named result is asked for a value by its name: it has one
            // where a variable declared with the name has. (A loop's
            // variable is none of these.)
            if let (Some(result), false) = (named_result, loop_var) {
                self.cx.result_names.push((local, result));
                if self.assigned(local) {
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
            own: None,
            first: redeclares,
        });
    }

    /// The variable that was refused a def's name, where one is in scope.
    /// In a nested function it may be one of the function around it,
    /// which is captured as any variable of it is.
    pub(super) fn behind(&mut self, name: &ast::Name) -> Option<(LocalId, bool)> {
        let (name, at) = (&name.text, name.span.start);
        if !self.is_here(at) {
            return None;
        }
        let hidden = |scopes: &[Scope]| {
            scopes.iter().rev().find_map(|scope| scope.behind.iter().rev().find(|b| b.name == *name)).map(|b| (b.local, b.loop_var))
        };
        if let Some(own) = hidden(&self.scopes) {
            return Some(own);
        }
        self.cx.nested?;
        let (theirs, loop_var) = hidden(&self.outer.last()?.scopes)?;
        Some((self.capture(theirs, at), loop_var))
    }

    /// The variable a name assigns to, and its type.
    pub(super) fn place(&mut self, name: &ast::Name) -> Option<(Place, TyId)> {
        self.name_used(name);
        if self.writing_part {
            self.part_assigned(name);
        }
        let found = self.lookup_local(name).map(|binding| (binding.local, binding.loop_var));
        // (a variable refused a def's name is the variable where the name is assigned)
        let found = match found {
            Some(found) => Some(found),
            None => self.behind(name),
        };
        if let Some((local, loop_var)) = found {
            if loop_var {
                // (a part of a copy of an element that can be written says how)
                let copy = self.copies.get(&local).filter(|copy| self.writing_part && self.types().writable(copy.address));
                let why = match copy {
                    Some(copy) => format!("a loop variable is a copy of the element: to change it in memory, {}", copy.write),
                    None => "a loop variable is read-only: copy it into a let to change it".to_string(),
                };
                self.error(name.span.start, format!("cannot assign to '{}': {why}", name.text));
                return None;
            }
            self.gives_back(local);
            // A named result is declared where it is first assigned
            if self.cx.results.contains(&local) && !self.cx.results_claimed.contains(&local) {
                self.cx.results_claimed.push(local);
                self.locals[local.0 as usize].at = name.span.start;
            }
            return Some((Place::Local(local), self.locals[local.0 as usize].ty));
        }
        // (a nested function in scope is none either)
        if self.lookup_nested(name).is_some() {
            self.error(name.span.start, format!("cannot assign to '{}': it is not a variable", name.text));
            return None;
        }
        match self.lookup_symbol(name) {
            Some(Symbol::Global(id)) => {
                if self.globals[id.0 as usize].from_host {
                    self.error(name.span.start, format!("cannot assign to '{}': {READ_ONLY_IMPORT}", name.text));
                    return None;
                }
                Some((Place::Global(id), self.globals[id.0 as usize].ty))
            }
            Some(
                Symbol::Def(_)
                | Symbol::Func(_)
                | Symbol::Generic(_)
                | Symbol::Type(_)
                | Symbol::TypeFunc(_)
                | Symbol::Given
                | Symbol::Variant(..)
                | Symbol::Data(_),
            ) => {
                self.error(name.span.start, format!("cannot assign to '{}': it is not a variable", name.text));
                None
            }
            Some(Symbol::Number) => {
                self.error(name.span.start, format!("cannot assign to '{}': it is a comptime value parameter", name.text));
                None
            }
            Some(Symbol::Other) => None,
            None => {
                self.unknown(name);
                None
            }
        }
    }

    fn if_statement(&mut self, branches: &[ast::IfBranch], else_block: Option<ast::BlockId>) -> Stmt {
        // Branches that take every variant of one variable apart are an
        // `if` with an `else`: one of them runs
        let chain = self.variant_chain(branches);
        let mut out = Vec::new();
        let mut after: Assigned = None;
        for branch in branches {
            let arm = self.arm(&branch.cond, branch.at, "if let", branch.block);
            self.state = arm.when_true;
            let mut body = self.block(branch.block);
            self.end_arm(arm.binds, &mut body);
            after = self.path_joins(after);
            self.state = arm.when_false;
            out.push((arm.cond, body));
        }
        self.taken_again(&chain);
        let otherwise = match (else_block, &chain) {
            (Some(block), _) => self.block(block),
            (None, Some(chain)) if chain.missing.is_empty() => {
                // Nothing is reached where none runs. Of an enum of two
                // variants the last branch is the one left, with no test.
                self.state = None;
                match out.pop() {
                    Some((cond, mut last)) if chain.two => {
                        last.insert(0, Stmt::Known(cond));
                        last
                    }
                    Some(last) => {
                        out.push(last);
                        vec![Stmt::NoVariant]
                    }
                    None => Vec::new(),
                }
            }
            (None, _) => Vec::new(),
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
        self.opens(FrameKind::Loop, None);
        self.loop_starts(Again::Count(iter));
        let said = self.diagnostics.len();
        let count = self.infer(iter);
        let mut count = self.decided(count);
        // (a brand is no count)
        if !count.is_error() && self.brand_count(&count) {
            count = hir::Expr::error(count.span);
        }
        // (what was refused here, and not where it was declared)
        let told = self.diagnostics.len() != said;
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
        let count = self.resolved_first(count, self.ast.expr(iter).span.start, "iterate over");
        let frame = self.frames.last_mut().unwrap();
        let (count_breaks, count_continues) = (frame.broke, frame.continued);
        frame.broke = false;
        // A sequence in memory is looped over element by element: a fixed
        // array that lies there as the `*[N]T` it is there
        let claimed = self.types().table_of(count.ty()).map(|(_, index)| index);
        let (count, elements) = self.sequence(count);
        let ty = count.ty();
        if let Some((elem, mutable, len)) = elements {
            let mut frame = self.frames.pop().expect("a loop to end");
            (frame.broke, frame.continued) = (count_breaks, count_continues);
            return self.each_loop((index, value), (count, frame), (elem, mutable, len, claimed), body, at, out);
        }
        // (a count of a narrow type is below no number by its width alone:
        // the loop's variable has the range that the count's type writes)
        let of_count = self.side(&count).map(|mut side| {
            if side.number.is_none() {
                side.typed = self.most_written(ty);
            }
            side
        });
        let shown_count = count.span;
        let name = value.name.as_ref().map_or("_", |n| n.text.as_str());
        // A count is a number, or a bool, which is none
        let counts = !float && (self.types().is_number(ty) || ty == TyId::BOOL);
        // (where the numbers of a generic decide what is looped over, they
        // decide what its variables are)
        let unsure = count.unsure();
        let mut var_ty = None;
        // (what is refused here counts, as far as the loop's variables go)
        if unsure || (ty.is_error() && !told) {
            // (refused where it was declared: nothing is said of it here)
            var_ty = Some(if unsure { TyId::UNSURE } else { TyId::ERROR });
        } else if counts || ty.is_error() {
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
            if !ty.is_error() && !self.types().int(ty).is_some_and(|(bits, _)| bits <= 32) {
                let shown = self.show(ty);
                self.error(count.span.start, format!("a loop count must be an integer of at most 32 bits, not {shown}"));
            }
        } else {
            // An array held in registers, in a variable or written out
            // where it is looped over: its body says nothing more of it.
            // (a struct or an array that has a name is shown as what it is
            // made of, which is why it is no sequence)
            let written = if self.is_compound(ty) && written == self.show(ty) { self.show(self.types().bare(ty)) } else { written };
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
            Some((number, _)) => number.count(),
            _ => self.types().bound(ty).map(|b| b.less(1u64)),
        };
        let var_ty = match (var_ty, below) {
            (Some(ty), _) => ty,
            (None, Some(n)) if n.any().may() => self.program.types.ranged(TyId::U32, n),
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
        // (an index a loop has no use for is declared all the same, as the
        // number it would be)
        if let Some(ast::ForName { name: Some(name), .. }) = index {
            let ty = if unsure { TyId::UNSURE } else { claimed.unwrap_or(TyId::U32) };
            let local = self.new_local(&name.text, ty, self.ast.block(body).span.start);
            self.assign(local);
            self.bind(name, local, true);
        }
        let since = self.made.get();
        self.loop_starts(Again::Body(None, body));
        self.hints.since = since;
        let entry = self.state.clone();
        // (the loop compares as it counts: in its body the variable is
        // below the count, as that was where the loop started)
        // (a count that is 0 runs no body, and says nothing: no number is
        // below 0)
        if let Some(count) = of_count.as_ref().filter(|count| self.may_run(count)) {
            self.counts_below(Some(var), count, (Shown::of(value.span), Shown::of(shown_count)));
        }
        let body = self.block(body);
        let frame = self.loop_ends();
        self.end_scope();
        self.state = frame.breaks.into_iter().fold(entry, |state, at_break| self.join(state, Some(at_break)));
        if var_ty.is_error() {
            return;
        }
        out.push(Stmt::For { var, count, body, breaks: frame.broke, count_breaks, count_continues });
    }
}

impl<'a> Checker<'a> {
    /// Whether a loop over so many has a pass, for all that is known.
    fn may_run(&self, count: &Side) -> bool {
        self.most(count).is_none_or(|most| most.any().may())
    }

    /// `for x in xs` over a sequence in memory of `elem`s: `len` of them
    /// behind a pointer to an array. `claimed`: the brand that indexes it,
    /// where it is a table. `left`: how the loop was left, or started
    /// again, while the sequence was computed.
    fn each_loop(
        &mut self,
        (index, value): (Option<&ast::ForName>, &ast::ForName),
        (of, left): (hir::Expr, Frame),
        (elem, mutable, len, claimed): (TyId, bool, Option<Count>, Option<TyId>),
        body: ast::BlockId,
        at: u32,
        out: &mut Vec<Stmt>,
    ) {
        if self.types().open(elem) {
            self.unsupported(of.span, "a type that names itself, read where it is declared");
        }
        let of_len = self.length_side(&of).or_else(|| len.clone().map(|len| self.side_of_len(len)));
        let shown_of = of.span;
        // (a range that has a start is walked from its start to its end,
        // by the size of an element)
        if matches!(of.kind, hir::ExprKind::Range { start: Some(_), .. }) && self.types().size(elem).any().no() {
            self.unsupported(of.span, "a loop over a range that has a start, of elements of no size");
        }
        self.opens(FrameKind::Loop, None);
        // The element by value, or its address, as writable as the sequence
        let var_ty = if value.by_ref { self.program.types.pointer(mutable, elem) } else { elem };
        // The index is below the length of a `*[N]T`, and that of a table
        // is the brand it claims
        let index_ty = match &len {
            _ if claimed.is_some() => claimed.unwrap_or(TyId::U32),
            Some(n) if n.any().may() => self.program.types.ranged(TyId::U32, n),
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
        let since = self.made.get();
        self.loop_starts(Again::Body(None, body));
        self.hints.since = since;
        let entry = self.state.clone();
        // (the loop compares as it counts: in its body the index is below
        // the length the sequence had where the loop started)
        // (of a sequence of no elements nothing is said, as of a count of 0)
        if let Some(len) = of_len.as_ref().filter(|len| self.may_run(len)) {
            let shown = Shown::of(index.map_or(value.span, |index| index.span));
            self.counts_below(counter, len, (shown, Shown { span: shown_of, len: true }));
        }
        let body = self.block(body);
        let frame = self.loop_ends();
        self.end_scope();
        self.state = left.breaks.into_iter().chain(frame.breaks).fold(entry, |state, at_break| self.join(state, Some(at_break)));
        let (address, breaks, of_breaks, of_continues) = (value.by_ref, frame.broke, left.broke, left.continued);
        out.push(Stmt::Each { var, index: counter, of, of_breaks, of_continues, elem, address, body, breaks, at, body_at });
    }
}

/// What an expression is, through the parentheses around it.
pub(super) fn ungrouped(ast: &Ast, mut e: ExprId) -> &ast::ExprKind {
    while let ast::ExprKind::Paren(inner) = &ast.expr(e).kind {
        e = *inner;
    }
    &ast.expr(e).kind
}
