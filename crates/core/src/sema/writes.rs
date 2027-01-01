//! What a part of a body may write, told from its syntax before it is
//! checked, and the places where that is confirmed.
//!
//! Code that runs again, or later than it stands, is checked once, on
//! what is assumed of the registers and memory there: a loop, a repeat and
//! the count of a `for` run again after themselves; a nested function may
//! be called anywhere in the rest of its block; a deferred call runs where
//! its block is left. What is assumed is that they hold what they held
//! where the code was first reached, but for what may have been written
//! since, of which nothing is known (reference, Ranged Integers: How long
//! it lasts). What that is, the syntax says (`Scan`).
//!
//! Nothing rests on the syntax being read right. Where control comes to
//! such code again, the checker has the values that the registers and
//! memory hold there, and holds the assumption to them:
//!
//! - at each edge back to the start of a loop, a repeat or a count
//!   (`confirms_start`): each register that there was at the start holds the
//!   value it held there, or was let go of there;
//! - at each call of a nested function (`calls_nested`): each register of
//!   which the function took what was known holds the value it held at the
//!   declaration;
//! - at each way out of a block with deferred calls (`Checker::runs`): each
//!   register holds the value it held at the `defer`, or the call read it
//!   as one of which nothing is known.
//!
//! One that does not is an error of the compiler's own, and no module is
//! made. So a mistake in reading the syntax is a program refused, and
//! never a wrong one.
//!
//! What a write is to the syntax: the registers of the variable at the
//! root of an assignment's target that the target is, or memory where the
//! target is reached through an address (`Scan::target`, which follows the
//! target through the type of its root); a name of a pattern that is
//! assigned; a name of a nested function that writes the variable; any
//! call; and what stands after `&` and may be stored into a cell where
//! the program runs (`stored_when_run`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::check::{Checker, Named, Symbol};
use super::consts::{int_op, parse_int, Const};
use super::count::{Answer, Count};
use super::flow::{Facts, Held, Value};
use super::hints::Cause;
use super::hir::{Builtin, LocalId, Place, Target};
use super::modules::Called;
use super::sums::Sum;
use super::types::{TyId, TyKind};
use crate::syntax::ast::{self, BinOp, Body, Cond, DeclKind, ExprId, ExprKind, PatternElem, PatternKind, StmtId, StmtKind, UnOp};

/// Registers of a variable, one after another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Part {
    pub first: u32,
    pub count: u32,
    /// Of these it is some, and which they are each instance has otherwise:
    /// `v[n]`, of a comptime parameter `n`
    pub picked: bool,
}

impl Part {
    /// A whole variable of so many.
    pub fn whole(count: u32) -> Part {
        Part { first: 0, count, picked: false }
    }

    /// Whether `count` registers from `first` on are among them.
    fn holds(&self, first: u32, count: u32) -> bool {
        self.first <= first && u64::from(first) + u64::from(count) <= u64::from(self.first) + u64::from(self.count)
    }
}

/// What a part of a body may write.
#[derive(Clone, Debug, Default)]
pub struct Written {
    /// The variables it assigns whole, or a part of them that is not
    /// known, by name. (No name of a function is another's where one is
    /// seen, so a name is enough.)
    pub names: BTreeSet<String>,
    /// The registers of a variable that it assigns where its target is a
    /// part of the variable
    pub parts: BTreeMap<String, BTreeSet<Part>>,
    /// Whether it may write memory: a store, or a call
    pub memory: bool,
}

impl Written {
    pub(super) fn add(&mut self, other: &Written) {
        self.names.extend(other.names.iter().cloned());
        for (name, parts) in &other.parts {
            self.parts.entry(name.clone()).or_default().extend(parts.iter().copied());
        }
        self.memory |= other.memory;
    }

    /// Whether it was said to write `count` registers of a variable from
    /// `first` on.
    fn says(&self, name: &str, first: u32, count: u32) -> Answer {
        let parts = self.parts.get(name).into_iter().flatten();
        written(self.names.contains(name), parts, first, count)
    }

    /// The registers of a variable of `count` that it writes.
    pub(super) fn registers(&self, name: &str, count: u32) -> Vec<Part> {
        match self.parts.get(name) {
            Some(parts) if !self.names.contains(name) => parts.iter().copied().collect(),
            _ => vec![Part::whole(count)],
        }
    }
}

/// Whether registers are written where the variable is written whole, or
/// these parts of it: `Some` where each that has them is one of which some
/// are.
fn written<'p>(whole: bool, parts: impl Iterator<Item = &'p Part>, first: u32, count: u32) -> Answer {
    parts.filter(|part| part.holds(first, count)).fold(whole.into(), |found, part| match (found, part.picked) {
        (Answer::Yes, _) | (_, false) => Answer::Yes,
        _ => Answer::Some,
    })
}

/// What the statements of a block write, by the last statement that
/// writes each: what follows a statement writes what a later one does.
#[derive(Debug, Default)]
pub struct BlockWrites {
    last: HashMap<String, usize>,
    /// (the registers of a variable that are written as a part of it)
    parts: HashMap<String, HashMap<Part, usize>>,
    memory: Option<usize>,
}

impl BlockWrites {
    /// The registers of a variable of `count` that a statement after the
    /// `at`th writes.
    fn registers_after(&self, at: usize, name: &str, count: u32) -> Vec<Part> {
        if self.last.get(name).is_some_and(|&last| last > at) {
            return vec![Part::whole(count)];
        }
        let Some(parts) = self.parts.get(name) else { return Vec::new() };
        let mut out: Vec<Part> = parts.iter().filter(|(_, &last)| last > at).map(|(&part, _)| part).collect();
        out.sort_unstable();
        out
    }

    /// Whether a statement after the `at`th writes a register of a variable.
    fn touches_after(&self, at: usize, name: &str, register: u32) -> Answer {
        let parts = self.parts.get(name).into_iter().flatten().filter(|(_, &last)| last > at).map(|(part, _)| part);
        written(self.last.get(name).is_some_and(|&last| last > at), parts, register, 1)
    }

    /// Whether a statement after the `at`th may write memory.
    fn memory_after(&self, at: usize) -> bool {
        self.memory.is_some_and(|last| last > at)
    }
}

/// A block whose statements are being checked.
pub struct BlockAt<'a> {
    stmts: &'a [StmtId],
    /// Which of them is being checked
    at: usize,
    /// What they write, once something asks
    writes: Option<Rc<BlockWrites>>,
    /// Whether a nested function of it has been passed
    nested: bool,
}

/// Registers of variables.
#[derive(Debug, Default)]
struct Runs(BTreeMap<LocalId, Vec<Part>>);

impl Runs {
    /// Whether `count` registers of a variable from `first` on are among them.
    fn has(&self, local: LocalId, first: u32, count: u32) -> bool {
        self.0.get(&local).is_some_and(|runs| runs.iter().any(|run| run.holds(first, count)))
    }
}

/// Code that runs again after itself, as it was assumed to be where it
/// starts: whichever pass this is, this is what is there.
pub struct Start {
    /// How many variables there were: one declared since is no one's that
    /// anything was known of
    locals: u32,
    held: Held,
    /// What was let go of there: nothing is known of it in any pass
    renewed: Runs,
    memory: bool,
}

/// The part of a statement or an expression that runs again after itself.
#[derive(Clone, Copy)]
pub(super) enum Again<'a> {
    /// The condition of a `while`, and its body
    While(&'a Cond, ast::BlockId),
    /// The body of any other loop, of this name where it has one
    Body(Option<&'a str>, ast::BlockId),
    /// The count of a `for`: again where a `continue` is in it
    Count(ExprId),
    /// The element of a repeat
    Element(ExprId),
}

/// An assignment whose value is being checked, of a target of several
/// registers. The value may be set part by part, so where a later part of
/// it leaves the statement, by a `return`, a `break` or a `continue`, the
/// parts before it may be set or not (reference 4.5). So each way out from
/// inside the value finds its target written.
pub struct Setting {
    /// How many blocks were open where it starts
    scopes: usize,
    /// Where the statement is
    at: u32,
    targets: Vec<Target>,
    memory: bool,
}

impl Setting {
    /// Whether it is in the block of a scope: what leaves the block leaves
    /// it.
    pub fn inside(&self, scope: usize) -> bool {
        self.scopes > scope
    }
}

/// A deferred call, as it was assumed to run where it was declared.
pub struct Run {
    /// What was there after it was. (None in code that nothing reaches.)
    held: Option<Held>,
    /// How many variables there were
    locals: u32,
    /// What the rest of the block writes: what the call read of that, it
    /// read as something of which nothing is known
    later: Option<Later>,
    /// What the call itself writes
    writes: Runs,
    memory: bool,
}

/// A step of an assignment's target, from its root on.
#[derive(Clone)]
enum Step<'a> {
    /// `.name`, `.0`
    Field(&'a str),
    /// `[i]`, `[a..b]`: with the index, where it is written as a number or
    /// is a comptime parameter
    Element(Option<Count>),
    /// `.u32`
    View,
}

/// What a target writes.
#[derive(Clone, Copy, PartialEq)]
enum Reached {
    /// Registers of the variable at its root
    Variable,
    Memory,
    /// One or the other: nothing says which
    Either,
}

/// What the statements after one write, in its block.
#[derive(Clone)]
pub struct Later {
    writes: Rc<BlockWrites>,
    at: usize,
}

impl Later {
    /// Whether they write a register of a variable.
    fn touches(&self, name: &str, register: u32) -> Answer {
        self.writes.touches_after(self.at, name, register)
    }

    /// Whether they may write memory.
    fn memory(&self) -> bool {
        self.writes.memory_after(self.at)
    }
}

/// In a nested function: what can have written a variable of the function
/// around it between the function's declaration and a call of it. With
/// no `later`, anything can.
pub struct Capturing {
    own: Written,
    later: Option<Later>,
    /// The registers of the function around it of which something was
    /// taken, each with the value it held at the declaration: what each
    /// call is held to
    kept: Kept,
    /// Which value of the function around it each value here is that a
    /// captured variable starts with, where nothing writes that variable
    /// between the declaration and a call
    starts: HashMap<Value, Value>,
    /// The same from the value there: it has one here, so what two
    /// variables held of it there they hold of it here
    here: HashMap<Value, Value>,
}

/// The registers of variables that hold a value, each with that value.
pub type Kept = HashMap<(LocalId, u32), Value>;

impl Capturing {
    /// What the nested function's own body writes.
    pub(super) fn own(&self) -> &Written {
        &self.own
    }

    pub(super) fn kept(self) -> Kept {
        self.kept
    }

    /// The value that a register of the function around it held at the
    /// declaration, which it holds at each call.
    pub(super) fn held_at_start(&self, theirs: LocalId, index: u32) -> Option<Value> {
        self.kept.get(&(theirs, index)).copied()
    }
}

/// In a deferred call, which runs where its block is left: what the rest
/// of the block writes, and the variables whose values the call has read
/// as they are there.
pub struct Frozen {
    later: Option<Later>,
    /// How many variables there were where it starts
    locals: u32,
    read: HashSet<LocalId>,
    /// What the call was found to write
    wrote: Vec<(LocalId, u32, u32)>,
    stored: bool,
}

/// Whether control can go from a place on to the start of the code that
/// runs again, in one pass more: at once (`BACK`), or only if it can from
/// the heads of loops inside that code, which are being walked and have a
/// bit each. Nothing set: it cannot.
type Reach = u64;

const NOWHERE: Reach = 0;
const BACK: Reach = 1 << 63;

/// A loop or a `do` that the walk is in.
struct Around<'a> {
    label: Option<&'a str>,
    /// From its head, where it has one: where a `continue` goes
    head: Option<Reach>,
    /// From what is after it: where a `break` goes
    after: Reach,
}

/// A walk of a body for what it writes. It goes from the end to the start,
/// so that it knows at each write whether a later pass can follow it: what
/// is written on a way that leaves the loop for good is no matter to the
/// loop. Where every write counts (`all`) it says all of them.
struct Scan<'c, 'a> {
    checker: &'c Checker<'a>,
    /// The nested functions that are seen where the walk is, with what
    /// each writes
    declared: HashMap<&'a str, Rc<Written>>,
    all: bool,
    around: Vec<Around<'a>>,
    /// The assignments whose values the walk is in: how many of `around`
    /// each is in, and where control goes from the ways out of its value
    settings: Vec<(usize, Reach)>,
    /// How many loops have a bit in `Reach`
    heads: u32,
    /// What is written, by where control can go from it
    out: BTreeMap<Reach, Written>,
    /// What the value of each def comes to (`written_constant`), by how deep
    /// it was met: a def may name another more than once, and that one a
    /// third
    numbers: HashMap<(ExprId, u32), Option<Const>>,
}

impl<'a> Checker<'a> {
    fn scan(&self, all: bool, around: Vec<Around<'a>>) -> Scan<'_, 'a> {
        let (declared, settings, out, numbers) = (HashMap::new(), Vec::new(), BTreeMap::new(), HashMap::new());
        Scan { checker: self, declared, all, around, settings, heads: 0, out, numbers }
    }

    /// What code that runs again writes that a later pass of it can follow.
    fn again_writes(&self, again: Again<'a>) -> Written {
        let this = |label: Option<&'a str>| vec![Around { label, head: Some(BACK), after: NOWHERE }];
        let mut scan;
        match again {
            Again::While(cond, body) => {
                scan = self.scan(false, this(None));
                let body = scan.block(body, BACK);
                scan.cond(cond, body);
            }
            Again::Body(label, body) => {
                scan = self.scan(false, this(label));
                scan.block(body, BACK);
            }
            // (what is after the count is no later pass of it)
            Again::Count(count) => {
                scan = self.scan(false, this(None));
                scan.expr(count, NOWHERE);
            }
            Again::Element(value) => {
                scan = self.scan(false, Vec::new());
                scan.expr(value, BACK);
            }
        }
        scan.out.remove(&BACK).unwrap_or_default()
    }

    /// All that an expression writes.
    pub(super) fn expr_writes(&self, value: ExprId) -> Written {
        let mut scan = self.scan(true, Vec::new());
        scan.expr(value, BACK);
        scan.said()
    }

    /// All that the body of a function writes.
    pub(super) fn body_writes(&self, body: &'a Body) -> Written {
        self.scan(true, Vec::new()).body(body)
    }

    /// What the statements of a block write, each by its place in the block.
    fn block_writes(&self, stmts: &'a [StmtId]) -> BlockWrites {
        let mut scan = self.scan(true, Vec::new());
        let mut writes = BlockWrites::default();
        let (mut nested, _) = scan.declares(stmts);
        for (at, &stmt) in stmts.iter().enumerate() {
            scan.stmt(stmt, BACK);
            // (what the block's nested functions write counts as written
            // at the first of them: `first_nested`)
            if self.is_function(stmt) {
                scan.adds(&std::mem::take(&mut nested), BACK);
            }
            let out = scan.said();
            for name in out.names {
                writes.last.insert(name, at);
            }
            for (name, parts) in out.parts {
                let of = writes.parts.entry(name).or_default();
                for part in parts {
                    of.insert(part, at);
                }
            }
            if out.memory {
                writes.memory = Some(at);
            }
        }
        writes
    }

    /// Whether a statement declares a function.
    fn is_function(&self, stmt: StmtId) -> bool {
        matches!(&self.ast.stmt(stmt).kind, StmtKind::Item(decl) if matches!(decl.kind, DeclKind::Func(_)))
    }

    /// What a nested function of the name writes, where there is one that
    /// has been checked.
    fn named_writes(&self, name: Called, out: &mut Written) {
        // (a function's own names say whether it declares one of the name)
        let own = match self.outer.last() {
            Some(outer) if self.cx.nested.is_some() => &outer.cx.own,
            _ => &self.cx.own,
        };
        if !own.get(name.text).is_some_and(|names| names.iter().any(|own| own.func)) {
            return;
        }
        let Some((Named::Func(Some(id)), level, _)) = self.scoped(name) else { return };
        // (the nested function being checked: a call of itself writes what
        // its body does, by its syntax)
        if id == self.cx.id {
            if let Some(capturing) = &self.capturing {
                out.add(&capturing.own);
            }
            out.memory = true;
            return;
        }
        let Some(captures) = &self.funcs[id.0 as usize].captures else { return };
        let locals = match level {
            0 => &self.locals,
            _ => match self.outer.len().checked_sub(level).and_then(|at| self.outer.get(at)) {
                Some(outer) => &outer.locals,
                None => return,
            },
        };
        // (it is called: what it stores is stored)
        out.memory = true;
        let writes = self.funcs[id.0 as usize].writes.as_deref();
        for &(theirs, written) in captures {
            if !written {
                continue;
            }
            // (the registers its body was seen to write, where that is
            // not all of the variable)
            let name = &locals[theirs.0 as usize].name;
            match writes.and_then(|writes| writes.parts.get(name).filter(|_| !writes.names.contains(name))) {
                Some(parts) => out.parts.entry(name.clone()).or_default().extend(parts.iter().copied()),
                None => {
                    out.names.insert(name.clone());
                }
            }
        }
    }

    /// The variable of this function that a name is, where it is one: its
    /// own, or its own for one of the function around it.
    pub(super) fn variable_named<'n>(&self, name: impl Into<Called<'n>>) -> Option<LocalId> {
        match self.scoped(name)? {
            (Named::Local { local, .. }, 0, _) => Some(local),
            (Named::Local { local, .. }, 1, _) => self.cx.captures.iter().find(|c| c.outer == local).map(|c| c.local),
            _ => None,
        }
    }

    /// The type of the variable that a name is: its own, or one of the
    /// function around it, also where this function has not read it yet.
    fn captured_type(&self, name: &ast::Name) -> Option<TyId> {
        match self.scoped(name)? {
            (Named::Local { local, .. }, 0, _) => Some(self.locals[local.0 as usize].ty),
            (Named::Local { local, .. }, 1, _) => {
                self.outer.last().and_then(|outer| outer.locals.get(local.0 as usize)).map(|variable| variable.ty)
            }
            _ => None,
        }
    }
}

impl<'c, 'a> Scan<'c, 'a> {
    /// What it was found to write since that was last asked.
    fn said(&mut self) -> Written {
        std::mem::take(&mut self.out).into_values().fold(Written::default(), |mut all, some| {
            all.add(&some);
            all
        })
    }

    /// Where to put what is written at a place from which control can go
    /// on as `after` says: nowhere, where that is no later pass.
    fn out_at(&mut self, after: Reach) -> Option<&mut Written> {
        #[cfg(test)]
        if tests::BLIND.get() {
            return None;
        }
        let after = if self.all || after & BACK != 0 { BACK } else { after };
        (after != NOWHERE).then(|| self.out.entry(after).or_default())
    }

    fn adds(&mut self, written: &Written, after: Reach) {
        if let Some(out) = self.out_at(after) {
            out.add(written);
        }
    }

    fn memory(&mut self, after: Reach) {
        if let Some(out) = self.out_at(after) {
            out.memory = true;
        }
    }

    /// The head of a loop inside the code: what can be reached from there
    /// is known once the loop has been walked (`closes`).
    fn opens(&mut self) -> Reach {
        self.heads += 1;
        // (one of too many to tell apart counts as one that goes back)
        if self.heads > 62 {
            BACK
        } else {
            1 << (self.heads - 1)
        }
    }

    /// The loop of a head has been walked, and `start` is what can be
    /// reached from where it starts, by itself among it: a pass more
    /// reaches nothing else.
    fn closes(&mut self, head: Reach, start: Reach) -> Reach {
        self.heads -= 1;
        if head == BACK {
            return start;
        }
        let from = start & !head;
        let waiting: Vec<Reach> = self.out.keys().copied().filter(|after| after & head != 0).collect();
        for after in waiting {
            let written = self.out.remove(&after).unwrap_or_default();
            self.adds(&written, (after & !head) | from);
        }
        from
    }

    /// All that a part of the code writes that runs somewhere else than it
    /// stands. A `return` in it goes back to what called it, and a loop of
    /// it is no loop around it.
    fn whole(&mut self, part: impl FnOnce(&mut Self)) -> Written {
        use std::mem::{replace, take};
        let around = (replace(&mut self.all, true), take(&mut self.around), take(&mut self.settings), take(&mut self.out));
        part(self);
        let own = self.said();
        (self.all, self.around, self.settings, self.out) = around;
        own
    }

    /// All that the body of a function writes.
    fn body(&mut self, body: &'a Body) -> Written {
        self.whole(|scan| {
            match body {
                Body::Block(block) => scan.block(*block, BACK),
                Body::Arrow(value) => scan.expr(*value, BACK),
            };
        })
    }

    /// The nested functions that statements declare are seen from here on,
    /// each by those after it. Gives all that they write, and what the
    /// names were before.
    #[allow(clippy::type_complexity)]
    fn declares(&mut self, stmts: &'a [StmtId]) -> (Written, Vec<(&'a str, Option<Rc<Written>>)>) {
        let (mut all, mut before) = (Written::default(), Vec::new());
        for &stmt in stmts {
            let StmtKind::Item(decl) = &self.checker.ast.stmt(stmt).kind else { continue };
            let DeclKind::Func(f) = &decl.kind else { continue };
            let own = self.body(&f.body);
            all.add(&own);
            if let Some(name) = &f.name {
                before.push((name.text.as_str(), self.declared.insert(&name.text, Rc::new(own))));
            }
        }
        (all, before)
    }

    fn block(&mut self, block: ast::BlockId, after: Reach) -> Reach {
        let stmts = &self.checker.ast.block(block).stmts;
        let (nested, before) = self.declares(stmts);
        let first = stmts.iter().position(|&stmt| self.checker.is_function(stmt));
        let mut at = after;
        for (i, &stmt) in stmts.iter().enumerate().rev() {
            at = self.stmt(stmt, at);
            // (what the nested functions of the block write counts as
            // written at the first of them: `first_nested`)
            if Some(i) == first {
                self.adds(&nested, at);
            }
        }
        for (name, before) in before.into_iter().rev() {
            match before {
                Some(before) => self.declared.insert(name, before),
                None => self.declared.remove(name),
            };
        }
        at
    }

    /// Where a `break` or a `continue` goes: the loop or the `do` it
    /// names, or else the innermost, which for a `continue` is a loop. It
    /// leaves the assignments that are in that one.
    fn exit(&mut self, label: &Option<ast::Name>, goes_on: bool) -> Reach {
        let to = self.around.iter().rposition(|around| match label {
            Some(label) => around.label == Some(label.text.as_str()),
            None => !goes_on || around.head.is_some(),
        });
        let Some(to) = to else { return NOWHERE };
        let goes = if goes_on { self.around[to].head.unwrap_or(NOWHERE) } else { self.around[to].after };
        for (_, leaves) in self.settings.iter_mut().filter(|(inside, _)| *inside > to) {
            *leaves |= goes;
        }
        goes
    }

    /// The value of an assignment. Gives where it starts, and where control
    /// goes from the ways out of it: its target may be written by then.
    fn setting(&mut self, value: ExprId, after: Reach) -> (Reach, Reach) {
        self.settings.push((self.around.len(), NOWHERE));
        let start = self.expr(value, after);
        let left = self.settings.pop().map_or(NOWHERE, |(_, leaves)| leaves);
        (start, left)
    }

    /// The expressions, computed one after another.
    fn exprs(&mut self, exprs: impl DoubleEndedIterator<Item = ExprId>, after: Reach) -> Reach {
        exprs.rev().fold(after, |after, e| self.expr(e, after))
    }

    /// Whether the first is true, and the second where it is: an exit is
    /// one where its condition holds, and what follows runs where it
    /// does not.
    fn when(&mut self, when: &Option<ExprId>, leaves: Reach, after: Reach) -> Reach {
        match when {
            Some(when) => self.expr(*when, leaves | after),
            None => leaves,
        }
    }

    /// `after`: where control can go from the end of the statement. Gives
    /// where it can go from its start, as every step of the walk does.
    fn stmt(&mut self, id: StmtId, after: Reach) -> Reach {
        let ast = self.checker.ast;
        match &ast.stmt(id).kind {
            StmtKind::Item(decl) => {
                // (it is declared here, and writes where it is named. In
                // the rest of the block it counts as writing here too:
                // what was compared outside a nested function holds in it
                // only of what nothing writes at all)
                if let (DeclKind::Func(ast::FuncDecl { name: Some(name), .. }), true) = (&decl.kind, self.all) {
                    self.named(&name.text, after);
                }
                after
            }
            StmtKind::Let { value, .. } => self.exprs(value.iter().copied(), after),
            StmtKind::While { cond, body } => {
                let head = self.opens();
                self.around.push(Around { label: None, head: Some(head), after });
                let body = self.block(*body, head);
                let start = self.cond(cond, body | after);
                self.around.pop();
                self.closes(head, start)
            }
            // (a loop owns its count: a `break` in it leaves the loop, and
            // a `continue` computes the count again)
            StmtKind::For { iter, body, .. } => {
                let head = self.opens();
                self.around.push(Around { label: None, head: Some(head), after });
                let body = self.block(*body, head);
                let start = self.expr(*iter, body | after);
                self.around.pop();
                self.closes(head, start)
            }
            StmtKind::Loop { label, body } => {
                let head = self.opens();
                self.around.push(Around { label: label.as_ref().map(|label| label.text.as_str()), head: Some(head), after });
                let start = self.block(*body, head);
                self.around.pop();
                self.closes(head, start)
            }
            StmtKind::Do { label, body } => {
                self.around.push(Around { label: label.as_ref().map(|label| label.text.as_str()), head: None, after });
                let start = self.block(*body, after);
                self.around.pop();
                start
            }
            StmtKind::Return { value, when } => {
                let leaves = self.exprs(value.iter().copied(), NOWHERE);
                self.when(when, leaves, after)
            }
            StmtKind::Break { label, when } => {
                let leaves = self.exit(label, false);
                self.when(when, leaves, after)
            }
            StmtKind::Continue { label, when } => {
                let leaves = self.exit(label, true);
                self.when(when, leaves, after)
            }
            // (one that is never true is a trap)
            StmtKind::Assert(e) => {
                let never = matches!(ast.expr(self.checker.ungrouped(*e)).kind, ExprKind::Bool(false));
                self.expr(*e, if never { NOWHERE } else { after })
            }
            StmtKind::Expr(e) if self.traps(*e) => NOWHERE,
            // (a deferred call runs where its block is left, and nothing
            // that ends a path in it is on the way to there: what it writes
            // is all that it writes, as of a nested function)
            StmtKind::Defer(e) => {
                let own = self.whole(|scan| {
                    scan.expr(*e, BACK);
                });
                self.adds(&own, after);
                after
            }
            StmtKind::Expr(e) => self.expr(*e, after),
            StmtKind::PatternAssign { pattern, value } => {
                self.pattern(pattern, after);
                let (start, left) = self.setting(*value, after);
                self.pattern(pattern, left);
                start
            }
            // (the target's address, then the value, then the write)
            StmtKind::Assign { target, value, .. } => {
                let computed = self.target(*target, after);
                let (start, left) = self.setting(*value, after);
                self.target(*target, left);
                self.exprs(computed.into_iter(), start)
            }
        }
    }

    /// Whether a statement is the trap `unreachable`. In a function that
    /// declares the name anywhere it may be that one, which the walk has
    /// not seen declared: a mistake here is a write that is left out.
    fn traps(&self, e: ExprId) -> bool {
        self.checker.is_unreachable(e) && !self.checker.cx.own.contains_key("unreachable")
    }

    fn cond(&mut self, cond: &'a Cond, after: Reach) -> Reach {
        match cond {
            Cond::Expr(e) => self.expr(*e, after),
            Cond::Let { value, .. } => self.expr(*value, after),
        }
    }

    fn assigned(&mut self, name: &str, after: Reach) {
        if let Some(out) = self.out_at(after) {
            out.names.insert(name.to_string());
        }
    }

    fn pattern(&mut self, pattern: &ast::Pattern, after: Reach) {
        match &pattern.kind {
            PatternKind::Name(name) => self.assigned(&name.text, after),
            PatternKind::Discard => {}
            PatternKind::Tuple(elems) => {
                for elem in elems {
                    match elem {
                        PatternElem::Positional(inner) => self.pattern(inner, after),
                        // (`x:` assigns `x`)
                        PatternElem::Named { field, binding } => self.assigned(&binding.as_ref().unwrap_or(field).text, after),
                    }
                }
            }
        }
    }

    /// What an assignment writes: the registers of the variable at the
    /// root of its target that the target is, or memory, where the target
    /// is reached through an address. The target is followed from its root through the root's
    /// type (`target_reaches`), so a pointer held in a struct, a tuple or an
    /// array in registers is an address as one in a variable is, and the
    /// length of a slice is a register of the variable that holds it.
    ///
    /// The root is the variable of its name that is seen where the scan
    /// starts. No declaration reuses a name that is seen where it stands
    /// (`'x' is already declared in this scope`), so that variable is the
    /// one the name is in all of the code walked. A name that nothing is
    /// seen by there is a variable the code declares, of a type not known
    /// yet: a part of it is taken to be both.
    ///
    /// Gives what is computed for the target, in the order it is.
    fn target(&mut self, target: ExprId, after: Reach) -> Vec<ExprId> {
        let ast = self.checker.ast;
        let mut at = target;
        // (from the end of the target to its root)
        let mut steps: Vec<Step<'a>> = Vec::new();
        let mut computed = Vec::new();
        loop {
            match &ast.expr(at).kind {
                ExprKind::Paren(inner) => at = *inner,
                ExprKind::Field { expr, name } | ExprKind::TupleIndex { expr, index: name } => {
                    steps.push(Step::Field(&name.text));
                    at = *expr;
                }
                ExprKind::Pun { expr, .. } => {
                    steps.push(Step::View);
                    at = *expr;
                }
                ExprKind::Index { expr, index } => {
                    computed.push(*index);
                    // (an element that is written as a number is that one)
                    steps.push(Step::Element(self.written_number(*index)));
                    at = *expr;
                }
                ExprKind::Range { expr, from, to } => {
                    computed.extend(to.iter().chain(from));
                    steps.push(Step::Element(None));
                    at = *expr;
                }
                ExprKind::Ident(name) => {
                    let checker = self.checker;
                    let held = checker.captured_type(name);
                    let (reached, part) = match held {
                        _ if steps.is_empty() => (Reached::Variable, None),
                        Some(ty) => checker.target_reaches(ty, steps.iter().rev().cloned()),
                        None => (Reached::Either, None),
                    };
                    if let Some(out) = self.out_at(after) {
                        match (reached, part) {
                            (Reached::Memory, _) => {}
                            (Reached::Variable, Some(part)) => {
                                out.parts.entry(name.text.clone()).or_default().insert(part);
                            }
                            _ => {
                                out.names.insert(name.text.clone());
                            }
                        }
                        out.memory |= reached != Reached::Variable;
                    }
                    break;
                }
                _ => {
                    // (through a `.*`, a call's value, a cast)
                    self.memory(after);
                    computed.push(at);
                    break;
                }
            }
        }
        computed.reverse();
        computed
    }

    /// The number an index or a count is written as, by its digits, by the
    /// name of a def or of a comptime parameter, or by a sum of such.
    fn written_number(&mut self, e: ExprId) -> Option<Count> {
        self.written_constant(e, 0)?.count()
    }

    fn written_constant(&mut self, e: ExprId, depth: u32) -> Option<Const> {
        let (written, value) = (self.checker.ungrouped(e), self.checker.standing(e));
        if written == value {
            return self.constant_written(value, depth);
        }
        if let Some(known) = self.numbers.get(&(value, depth)) {
            return known.clone();
        }
        let number = self.constant_written(value, depth);
        self.numbers.insert((value, depth), number.clone());
        number
    }

    fn constant_written(&mut self, e: ExprId, depth: u32) -> Option<Const> {
        match &self.checker.ast.expr(e).kind {
            ExprKind::Int { negative, radix, digits } => Some(Const::Int(parse_int(*negative, *radix, digits))),
            // (the name of a comptime parameter is the parameter's wherever
            // it is written, so no scope is asked here, as `names_number`
            // asks one: a variable, a loop's, a binding or a nested function
            // of that name is refused where it is declared)
            ExprKind::Ident(name) => self.checker.given_number(name),
            ExprKind::Annotation { expr, .. } if depth < 64 => self.written_constant(*expr, depth + 1),
            ExprKind::Binary { op, lhs, rhs } if depth < 64 => {
                match (self.written_constant(*lhs, depth + 1)?, self.written_constant(*rhs, depth + 1)?) {
                    (Const::Int(a), Const::Int(b)) => int_op(*op, &a, &b).ok().map(Const::Int),
                    (a, b) => Some(Const::stepped(super::amount::Step::Op(*op), &a, Some(&b))),
                }
            }
            _ => None,
        }
    }

    fn expr(&mut self, id: ExprId, after: Reach) -> Reach {
        let ast = self.checker.ast;
        match &ast.expr(id).kind {
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Codepoint(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::TypeName(_)
            | ExprKind::Unit
            | ExprKind::Sizeof(_)
            | ExprKind::Type(_) => after,
            ExprKind::Ident(name) => {
                self.named(&name.text, after);
                after
            }
            // (in a `data`, `mut` lays a literal out as `&` does)
            ExprKind::Unary { op: UnOp::Ref | UnOp::Mut, operand } => {
                let start = self.expr(*operand, after);
                // (from its start on: `reference`)
                if self.checker.stored_when_run(*operand) {
                    self.memory(start | after);
                }
                start
            }
            ExprKind::Paren(a)
            | ExprKind::Deref(a)
            | ExprKind::Unary { operand: a, .. }
            | ExprKind::Cast { expr: a, .. }
            | ExprKind::Annotation { expr: a, .. }
            | ExprKind::TupleIndex { expr: a, .. }
            | ExprKind::Pun { expr: a, .. } => self.expr(*a, after),
            ExprKind::Field { expr: a, name } => {
                // (a method is named after its receiver)
                self.named(&name.text, after);
                self.expr(*a, after)
            }
            ExprKind::Tuple(args) => self.exprs(args.iter().filter_map(|arg| arg.value), after),
            ExprKind::Array(elements) => self.exprs(elements.iter().copied(), after),
            // (a loop of its own, which no exit in it is of. Of a count of 0
            // the element does not run, so what comes after is reached also
            // where the element always leaves)
            ExprKind::Repeat { value, count } => {
                let head = self.opens();
                let start = self.expr(*value, head | after);
                let start = self.closes(head, start);
                let runs = self.written_number(*count).is_some_and(|count| count.any().may());
                self.expr(*count, if runs { start } else { start | after })
            }
            ExprKind::Binary { .. } => {
                // (a long chain nests in its left side: a loop, as deep as
                // one operand. The outermost has the last right side)
                let mut after = after;
                let mut first = id;
                while let ExprKind::Binary { op, lhs, rhs } = &ast.expr(first).kind {
                    let right = self.expr(*rhs, after);
                    // (one that may not run)
                    after = if matches!(op, BinOp::And | BinOp::Or | BinOp::Coalesce) { right | after } else { right };
                    first = *lhs;
                }
                self.expr(first, after)
            }
            ExprKind::Index { expr: a, index: b } => {
                let index = self.expr(*b, after);
                self.expr(*a, index)
            }
            ExprKind::Call { callee, args } => {
                // (what is called writes once its arguments are computed)
                if !self.computes_alone(*callee) {
                    self.memory(after);
                }
                let args = |scan: &mut Self| scan.exprs(args.iter().filter_map(|arg| arg.value), after);
                match &ast.expr(*callee).kind {
                    ExprKind::Ident(name) => {
                        self.named(&name.text, after);
                        args(self)
                    }
                    ExprKind::Field { expr: receiver, name } => {
                        self.named(&name.text, after);
                        let args = args(self);
                        self.expr(*receiver, args)
                    }
                    _ => {
                        let args = args(self);
                        self.expr(*callee, args)
                    }
                }
            }
            ExprKind::Range { expr: a, from, to } => {
                let bounds = self.exprs(from.iter().chain(to).copied().collect::<Vec<_>>().into_iter(), after);
                self.expr(*a, bounds)
            }
            ExprKind::If { branches, else_block } => {
                let otherwise = else_block.map_or(after, |block| self.block(block, after));
                branches.iter().rev().fold(otherwise, |otherwise, branch| {
                    let block = self.block(branch.block, after);
                    self.cond(&branch.cond, block | otherwise)
                })
            }
        }
    }

    /// Whether a call computes a value and stores nothing, told from what
    /// is called: the constructor of a type, a variant of an enum, or a
    /// builtin, where no function and no variable of the name is seen or
    /// declared in the function. (The checker says a store for every other call:
    /// `infer_call`.)
    fn computes_alone(&self, callee: ExprId) -> bool {
        let checker = self.checker;
        let name = match &checker.ast.expr(callee).kind {
            ExprKind::Ident(name) | ExprKind::TypeName(name) => name,
            _ => return checker.reads_as_type(callee),
        };
        let declares = |cx: &super::nested::FuncCx| cx.own.contains_key(&name.text);
        if self.declared.contains_key(name.text.as_str())
            || declares(&checker.cx)
            || checker.outer.last().is_some_and(|outer| declares(&outer.cx))
            || matches!(checker.scoped(name), Some((Named::Local { .. } | Named::Func(_), ..)))
        {
            return false;
        }
        match checker.lookup_symbol(name) {
            Some(Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Given | Symbol::Variant(..)) => true,
            Some(_) => false,
            None => Builtin::named(&name.text).is_some(),
        }
    }

    /// A name that may be a nested function's: what that one writes.
    fn named(&mut self, name: &str, after: Reach) {
        match self.declared.get(name).cloned() {
            Some(written) => self.adds(&written, after),
            None => {
                let checker = self.checker;
                if let Some(out) = self.out_at(after) {
                    checker.named_writes(checker.here(name), out);
                }
            }
        }
    }
}

// ---------------------------------------------------- where what is known ends

impl<'a> Checker<'a> {
    /// The statements of a block, one after another.
    pub fn statements(&mut self, stmts: &'a [StmtId]) -> Vec<super::hir::Stmt> {
        self.statements_before(stmts, stmts.len())
    }

    /// The first `count` statements of a block: the last of one that is a
    /// value is its value, and runs in the block as they do.
    pub fn statements_before(&mut self, stmts: &'a [StmtId], count: usize) -> Vec<super::hir::Stmt> {
        let mut out = Vec::new();
        self.blocks.push(BlockAt { stmts, at: 0, writes: None, nested: false });
        for (at, &stmt) in stmts[..count].iter().enumerate() {
            if let Some(block) = self.blocks.last_mut() {
                block.at = at;
            }
            self.goes_on();
            self.first_nested(stmt, &stmts[at..]);
            self.by_itself(|checker| checker.statement(stmt, &mut out));
        }
        self.blocks.pop();
        out
    }

    /// The value of an assignment starts to be checked: it sets registers,
    /// or memory where it is more than one.
    pub(super) fn setting_starts(&mut self, at: u32, targets: Vec<Target>, memory: bool) {
        self.settings.push(Setting { scopes: self.scopes.len(), at, targets, memory });
    }

    pub(super) fn setting_ends(&mut self) {
        self.settings.pop();
    }

    /// Control leaves an assignment from inside its value: what it sets may
    /// be set by then, where that is several registers.
    pub(super) fn set_in_part(&mut self, setting: usize) {
        let Setting { at, targets, memory, .. } = &self.settings[setting];
        let (at, targets, memory) = (*at, targets.clone(), *memory);
        let cause = std::mem::replace(&mut self.cause, Cause::Stmt(at));
        if targets.iter().map(|target| target.count).sum::<u32>() > 1 {
            for target in &targets {
                self.sets(target);
            }
        }
        if memory {
            self.memory_written();
        }
        self.cause = cause;
    }

    /// An assignment writes its target: what was known of the registers is
    /// known no more, and what is read of a global is another value. Every
    /// write of a variable or a global by a statement is one of these.
    pub(super) fn sets(&mut self, target: &Target) {
        match target.root {
            Place::Local(local) => self.write(local, target.part()),
            Place::Global(global) => {
                self.globals_written();
                self.hints.global_written(global);
                self.asked_global_written(global);
            }
        }
    }

    /// The statements after the one being checked, in its block.
    pub(super) fn after(&self) -> &'a [StmtId] {
        match self.blocks.last() {
            Some(block) => &block.stmts[(block.at + 1).min(block.stmts.len())..],
            None => &[],
        }
    }

    /// A block's nested functions may be called from its first one on, so
    /// what any of them writes counts as written there.
    fn first_nested(&mut self, stmt: StmtId, rest: &'a [StmtId]) {
        if !self.is_function(stmt) || self.blocks.last().is_none_or(|block| block.nested) {
            return;
        }
        if let Some(block) = self.blocks.last_mut() {
            block.nested = true;
        }
        let (written, _) = self.scan(true, Vec::new()).declares(rest);
        self.cause = Cause::Stmt(self.ast.stmt(stmt).span.start);
        self.renew_all(&written);
    }

    /// What the statements after the one being checked write.
    fn later(&mut self) -> Option<Later> {
        let block = self.blocks.last()?;
        let (stmts, at) = (block.stmts, block.at);
        let writes = match &block.writes {
            Some(writes) => writes.clone(),
            None => {
                let writes = Rc::new(self.block_writes(stmts));
                self.blocks.last_mut()?.writes = Some(writes.clone());
                writes
            }
        };
        Some(Later { writes, at })
    }

    // ------------------------------------------------- what is let go of

    /// The registers that something writes, of the variables that are
    /// seen here. (Of one that this function has not taken yet from the
    /// function around it nothing is known.)
    fn runs_of(&self, written: &Written) -> Runs {
        let mut runs = Runs::default();
        for name in written.names.iter().chain(written.parts.keys()) {
            let Some(local) = self.variable_named(self.here(name)) else { continue };
            let count = self.types().count(self.locals[local.0 as usize].ty) as u32;
            runs.0.insert(local, written.registers(name, count));
        }
        runs
    }

    /// Everything that was said to be written holds something of which
    /// nothing is known. Gives the registers that do.
    fn renew_all(&mut self, written: &Written) -> Runs {
        let runs = self.runs_of(written);
        self.renew_runs(&runs);
        if written.memory {
            self.memory_written();
        }
        runs
    }

    fn renew_runs(&mut self, runs: &Runs) {
        for (&local, runs) in &runs.0 {
            for &part in runs {
                self.renew_part(local, part);
            }
        }
    }

    // ------------------------------------------------ what is confirmed

    /// Code that runs again after itself starts here: what a pass of it
    /// writes that a later pass can follow is let go of, whichever pass
    /// this is. What is assumed so is confirmed where control comes back
    /// (`confirms_start`). None where nothing is reached.
    pub(super) fn starts(&mut self, again: Again<'a>) -> Option<Start> {
        self.state.as_ref()?;
        let mut written = self.again_writes(again);
        // (each element of a repeat that is stored is one before the next)
        written.memory |= self.storing && matches!(again, Again::Element(_));
        // (it is the loop that writes, where a pass follows another; the
        // element of a repeat has no line of its own to name)
        let cause = self.cause;
        if let (Cause::Stmt(at), false) = (cause, matches!(again, Again::Element(_))) {
            self.cause = Cause::Loop(at);
        }
        let renewed = self.renew_all(&written);
        self.cause = cause;
        // (nothing is said of the globals: each pass finds others)
        self.globals_written();
        let held = self.state.as_ref().filter(|state| state.reached()).map(|state| state.facts.held())?;
        Some(Start { locals: self.locals.len() as u32, held, renewed, memory: written.memory })
    }

    /// Control goes back from here to where code that runs again starts:
    /// what is there was assumed to be what was there at first.
    pub(super) fn confirms_start(&mut self, start: &Option<Start>) {
        let Some(start) = start else { return };
        self.confirms(&start.held, start.locals, |_, local, index| start.renewed.has(local, index, 1), |_| start.memory);
    }

    /// The registers and memory hold here what they held at another place,
    /// `held`, or what they hold here is `other` there: something of which
    /// nothing was known. Of the first `locals` variables: the others were
    /// not there.
    fn confirms(&mut self, held: &Held, locals: u32, other: impl Fn(&Self, LocalId, u32) -> bool, other_memory: impl Fn(&Self) -> bool) {
        let Some(state) = self.state.as_ref().filter(|state| state.reached()) else { return };
        let here = state.facts.held();
        let mut same = here.memory() == held.memory() || other_memory(self);
        here.differing(held, &mut |register| {
            same &= self.registers.owner(register).is_some_and(|(local, index)| local.0 >= locals || other(self, local, index));
        });
        if !same {
            self.unexpected();
        }
    }

    /// A deferred call of a block that is left runs here: it finds what it
    /// was assumed to find, and what it writes is written.
    pub(super) fn runs(&mut self, run: &Option<Run>) {
        let Some(run) = run else { return };
        if let Some(held) = &run.held {
            self.confirms(
                held,
                run.locals,
                |checker, local, index| {
                    let name = &checker.locals[local.0 as usize].name;
                    run.later.as_ref().is_none_or(|later| later.touches(name, index).may())
                },
                |_| run.later.as_ref().is_none_or(|later| later.memory()),
            );
        }
        self.renew_runs(&run.writes);
        if run.memory {
            self.memory_written();
        }
    }

    /// A nested function is called in the function that declares it, or in
    /// one declared beside it: the registers of which it took what was
    /// known hold what they held where it was declared.
    pub(super) fn calls_nested(&mut self, kept: &Kept, beside: bool) {
        if !self.reached() {
            return;
        }
        let mut same = true;
        for (&(theirs, index), &value) in kept {
            same &= if beside {
                // (the function that calls it took the same of the same
                // variable, and never writes it: `writes_captured`)
                self.capturing.as_ref().is_some_and(|capturing| capturing.kept.get(&(theirs, index)) == Some(&value))
            } else {
                // (in a deferred call, what it holds where that runs)
                self.reads(theirs);
                let register = self.registers.of(theirs, index);
                register.zip(self.state.as_ref()).is_some_and(|(register, state)| state.facts.value(register) == value)
            };
        }
        if !same {
            self.unexpected();
        }
    }

    /// Registers of a variable are written by the statement being checked.
    /// In a nested function, those of a variable that it takes from the
    /// function around it are among the ones its body was said to write:
    /// what is called takes that for all that it writes, and what it took
    /// of the others is so all through it. What a deferred call writes is
    /// held to what it was said to once it has been checked (`defers`).
    pub(super) fn writes(&mut self, local: LocalId, first: u32, count: u32) {
        if let Some(frozen) = &mut self.frozen {
            frozen.wrote.push((local, first, count));
        }
        let Some(capturing) = &self.capturing else { return };
        let own = |name: &str| capturing.own.says(name, first, count).may();
        if self.cx.captures.iter().any(|c| c.local == local) && !own(&self.locals[local.0 as usize].name) {
            self.unexpected();
        }
    }

    /// A nested function calls itself: what its body writes is written, of
    /// the variables that it takes from the function around it. The body
    /// is not checked yet, so that is what its syntax says.
    pub(super) fn writes_own(&mut self) {
        let Some(own) = self.capturing.as_ref().map(|capturing| capturing.own.clone()) else { return };
        for (local, runs) in self.runs_of(&own).0 {
            // (its own variables are the call's own)
            if self.cx.captures.iter().any(|c| c.local == local) {
                for part in runs {
                    self.write(local, part);
                }
            }
        }
    }

    /// Memory is written by the statement being checked.
    pub(super) fn stores(&mut self) {
        if let Some(frozen) = &mut self.frozen {
            frozen.stored = true;
        }
    }

    /// What was assumed of the code being checked is not so, as far as the
    /// checker can tell: what was proven of it may be wrong, so the module
    /// is refused. No program should come to this.
    fn unexpected(&mut self) {
        // (a program that is refused already makes no module, and what
        // the checker does to go on after an error is no write of the
        // program's: a variable read before it has a value is taken to
        // have one from there on)
        let refused = |found: &[crate::diag::Diagnostic]| found.iter().any(|d| d.severity != crate::diag::Severity::Warning);
        // (also by what a body found unassigned, which is said at its end)
        if refused(&self.diagnostics) || self.flow.iter().any(|found| refused(found)) {
            return;
        }
        let at = self.blocks.last().and_then(|block| block.stmts.get(block.at)).map_or(0, |&stmt| self.ast.stmt(stmt).span.start);
        self.error(at, "this statement writes what the compiler did not see it write: a mistake of the compiler's, not of the program");
    }

    /// Whether what stands after `&` may be stored where the program
    /// runs: it is no place, whose address is all that is taken, and not
    /// literals alone, which are laid out when the program is compiled
    /// (reference, Ranged Integers: Facts; issue 900). Told from how it
    /// is written, as the writes of a region are found before it is
    /// checked, and so told of more than is stored: a variable, an
    /// operator or a call in it counts as computed, whatever its value
    /// turns out to be, and a def counts as what it is written as. The
    /// checker says the write of all of it where it checks the `&`
    /// (`reference`), by this same answer.
    pub(super) fn stored_when_run(&self, operand: ExprId) -> bool {
        let ast = self.ast;
        let place = matches!(
            ast.expr(self.ungrouped(operand)).kind,
            ExprKind::Ident(_)
                | ExprKind::Field { .. }
                | ExprKind::TupleIndex { .. }
                | ExprKind::Pun { .. }
                | ExprKind::Deref(_)
                | ExprKind::Index { .. }
        );
        !place && !self.written_out(operand, 0)
    }

    /// Whether an expression is literals alone: numbers, strings, tuples
    /// and arrays of them, a type written after one, a unary minus, the name
    /// of a `def` whose value is such (`standing`), and that of a comptime
    /// number parameter.
    fn written_out(&self, id: ExprId, depth: u32) -> bool {
        let ast = self.ast;
        if depth > 64 {
            return false;
        }
        let depth = depth + 1;
        match &ast.expr(self.standing(id)).kind {
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Codepoint(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Unit => true,
            ExprKind::Ident(name) => self.names_number(name),
            ExprKind::Annotation { expr, .. } => self.written_out(*expr, depth),
            ExprKind::Unary { op: UnOp::Neg, operand } => self.written_out(*operand, depth),
            ExprKind::Tuple(args) => args.iter().all(|arg| arg.value.is_some_and(|value| self.written_out(value, depth))),
            ExprKind::Array(elements) => elements.iter().all(|&e| self.written_out(e, depth)),
            ExprKind::Repeat { value, .. } => self.written_out(*value, depth),
            _ => false,
        }
    }

    /// What a nested function declared here may find written when it is
    /// called: what its own body writes, and the rest of its block.
    pub(super) fn capturing(&mut self, body: &'a Body) -> Capturing {
        Capturing { own: self.body_writes(body), later: self.later(), kept: Kept::new(), starts: HashMap::new(), here: HashMap::new() }
    }

    /// A nested function takes a variable of the function around it: each
    /// of its registers that nothing can have written between the
    /// declaration and a call is below what it is there.
    pub(super) fn captured(&mut self, theirs: LocalId, local: LocalId) {
        // (of a variable that nothing asked of nothing is known)
        if self.outer.last().is_none_or(|outer| outer.registers.of(theirs, 0).is_none()) || self.register(local, 0).is_none() {
            return;
        }
        let Some(outer) = self.outer.last() else { return };
        let name = &outer.locals[theirs.0 as usize].name;
        let Some(Capturing { own, later: Some(later), .. }) = &self.capturing else { return };
        let Some(state) = outer.state.as_ref() else { return };
        let count = self.types().count(outer.locals[theirs.0 as usize].ty) as u32;
        let mut starts = Vec::new();
        let mut kept = Vec::new();
        for index in 0..count {
            let Some(register) = outer.registers.of(theirs, index) else { continue };
            let held = state.facts.value(register);
            let (sum, open) = (outer.sums.sum_of(held), outer.sums.open_value(held));
            match (own.says(name, index, 1), later.touches(name, index)) {
                (Answer::Yes, _) | (_, Answer::Yes) => {}
                (Answer::No, Answer::No) => {
                    kept.push(((theirs, index), held));
                    starts.push((index, Some((sum, outer.sums.given(held).cloned(), open))));
                }
                // (it is what it was, or another)
                _ => starts.push((index, None)),
            }
        }
        // (what is taken is held to at each call: `calls_nested`)
        if let Some(capturing) = &mut self.capturing {
            capturing.kept.extend(kept);
        }
        // (the value it has where the nested function starts is one that
        // the variable had at a call, on every path)
        for (index, start) in starts {
            let Some(register) = self.register(local, index) else { continue };
            let Some((there, number, open)) = start else {
                self.sums.is_open(register);
                continue;
            };
            let held = self.starts_with(register, &there);
            if open {
                self.sums.is_open(held);
            }
            if let Some(n) = number {
                self.holds_number(held, n);
            }
        }
    }

    /// A register starts with what the sum `there` was: gives the value it
    /// holds, which is the same sum of the values here.
    fn starts_with(&mut self, register: Value, there: &Sum) -> Value {
        let (values, constant) = there.parts();
        let mut here = Sum::number(constant);
        for &(value, times) in values {
            let own = if self.sums.is_amount(value) { Some(value) } else { self.known_here(value, (values, constant), register) };
            let Some(sum) = own.and_then(|own| here.add(&Sum::value(own), times)) else { return register };
            here = sum;
        }
        let held = self.sum_id(&here);
        self.sums.starts_as(register, here);
        held
    }

    /// The value here of one of the function around: that of a register
    /// that holds nothing else, or one of its own.
    fn known_here(&mut self, value: Value, (values, constant): (&[(Value, u32)], u32), register: Value) -> Option<Value> {
        if let Some(&own) = self.capturing.as_ref()?.here.get(&value) {
            return Some(own);
        }
        let own = if values == [(value, 1)] && constant == 0 { register } else { self.make() };
        let capturing = self.capturing.as_mut()?;
        capturing.here.insert(value, own);
        capturing.starts.insert(own, value);
        Some(own)
    }

    /// The most that a sum is known to be since the nested function
    /// started.
    pub(super) fn most_at_start(&self, id: Value) -> Option<Count> {
        self.known_at_start(id, Facts::most)
    }

    /// What was known of a sum where the nested function was declared.
    pub(super) fn known_at_start(&self, id: Value, known: impl Fn(&Facts, Value) -> Option<Count>) -> Option<Count> {
        let there = self.at_start(&self.sums.sum_of(id))?;
        let outer = self.outer.last()?;
        known(&outer.state.as_ref()?.facts, outer.sums.id(&there)?)
    }

    /// The least that a sum was known to be there.
    pub(super) fn least_at_start(&self, id: Value) -> Option<Count> {
        self.known_at_start(id, |facts, sum| Some(facts.least(sum)))
    }

    /// Whether a comparison there said that `a` is at most `b`, and whether
    /// that it is less.
    pub(super) fn order_at_start(&self, a: &Sum, b: &Sum) -> Option<bool> {
        self.order_there(&self.at_start(a)?, &self.at_start(b)?)
    }

    /// The same of two sums there.
    fn order_there(&self, low: &Sum, high: &Sum) -> Option<bool> {
        let outer = self.outer.last()?;
        let pair = outer.sums.pair(outer.sums.id(low)?, outer.sums.id(high)?)?;
        outer.state.as_ref()?.facts.order(pair)
    }

    /// Whether one said so for some number: of `a`, or of `b`, and a sum
    /// there that the other may be (`Sums::alike`).
    pub(super) fn ordered_alike_at_start(&self, a: &Sum, b: &Sum, strict: bool) -> bool {
        let (Some(low), Some(high), Some(outer)) = (self.at_start(a), self.at_start(b), self.outer.last()) else { return false };
        let (lows, highs) = (outer.sums.alike(&low), outer.sums.alike(&high));
        let said = lows.iter().map(|low| (low, &high)).chain(highs.iter().map(|high| (&low, high)));
        said.filter_map(|(low, high)| self.order_there(low, high)).any(|less| less || !strict)
    }

    /// The most of each sum there that one may be for some number
    /// (`Sums::alike`).
    pub(super) fn most_alike_at_start(&self, sum: &Sum) -> Vec<Count> {
        let alike = || {
            let (there, outer) = (self.at_start(sum)?, self.outer.last()?);
            let facts = &outer.state.as_ref()?.facts;
            Some(outer.sums.alike(&there).iter().filter_map(|sum| facts.most(outer.sums.id(sum)?)).collect())
        };
        alike().unwrap_or_default()
    }

    /// A sum where the nested function was declared: the sum there of what
    /// its values started as.
    fn at_start(&self, sum: &Sum) -> Option<Sum> {
        let capturing = self.capturing.as_ref()?;
        let (values, constant) = sum.parts();
        let mut there = Sum::number(constant);
        for &(value, times) in values {
            there = match capturing.starts.get(&value) {
                Some(&start) => there.add(&Sum::value(start), times)?,
                None if self.sums.is_amount(value) => there.add(&Sum::value(value), times)?,
                None => return None,
            };
        }
        Some(there)
    }

    /// A deferred call starts: it reads each variable as it is where the
    /// block is left. Gives what was around the call.
    pub(super) fn freeze(&mut self) -> Option<Frozen> {
        let later = self.later();
        // (what it reads from memory and from a global is what is there
        // where it runs. No statement writes it here: no error puts what
        // it finds down to one)
        let cause = std::mem::replace(&mut self.cause, Cause::Nothing);
        self.globals_written();
        if later.as_ref().is_none_or(|later| later.memory()) {
            self.memory_written();
        }
        self.cause = cause;
        self.frozen.replace(Frozen { later, locals: self.locals.len() as u32, read: HashSet::new(), wrote: Vec::new(), stored: false })
    }

    /// The deferred call has been checked, with `before` it what is here:
    /// it writes `written` where it runs, which is what this gives. A variable is written where the
    /// code names what writes it, too (reference, How long it lasts).
    pub(super) fn defers(&mut self, written: &Written, around: Option<Frozen>, before: super::check::Assigned) -> Option<Run> {
        let locals = self.locals.len() as u32;
        let frozen = std::mem::replace(&mut self.frozen, around)?;
        // (what it writes, a deferred call that it is in writes too)
        if let Some(around) = &mut self.frozen {
            around.wrote.extend(&frozen.wrote);
            around.stored |= frozen.stored;
        }
        self.state = before;
        let writes = self.renew_all(written);
        let said = (!frozen.stored || written.memory)
            && frozen.wrote.iter().all(|&(local, first, count)| {
                // (a variable of a block in the call is no one's outside it)
                let inside = local.0 >= frozen.locals && !self.cx.captures.iter().any(|c| c.local == local);
                inside || writes.has(local, first, count)
            });
        let reached = self.state.as_ref().filter(|state| state.reached());
        let held = reached.map(|state| state.facts.held());
        // (each way out writes what was said, `runs`, so a write that was
        // not said is one that nothing would know of: this guards the scan
        // as the other confirmations do, and of a right one finds nothing)
        if held.is_some() && !said {
            self.unexpected();
        }
        Some(Run { held, locals, later: frozen.later, writes, memory: written.memory })
    }

    /// A variable is read: in a deferred call, one that the rest of the
    /// block writes holds another value where the call runs.
    pub(super) fn reads(&mut self, local: LocalId) {
        let Some(frozen) = &mut self.frozen else { return };
        if !frozen.read.insert(local) {
            return;
        }
        let variable = &self.locals[local.0 as usize];
        let count = self.program.types.count(variable.ty) as u32;
        // (the registers of it that the rest of the block writes)
        let written = match &frozen.later {
            Some(later) => later.writes.registers_after(later.at, &variable.name, count),
            None => vec![Part::whole(count)],
        };
        // (no statement of the function writes it here: no error puts
        // what it finds down to one)
        let cause = std::mem::replace(&mut self.cause, Cause::Nothing);
        for part in written {
            self.renew_part(local, part);
        }
        self.cause = cause;
    }
}

impl<'a> Checker<'a> {
    /// What an assignment to a part of a variable of a type reaches,
    /// through the steps from the variable to the part; and where it is
    /// registers of the variable, which: the first and how many. An
    /// element whose index is not written as a number is any element, so
    /// all of the array's registers.
    fn target_reaches<'s>(&self, mut ty: TyId, steps: impl Iterator<Item = Step<'s>>) -> (Reached, Option<Part>) {
        let types = self.types();
        // (a variable of more registers than a function has is refused,
        // and nothing of it is counted: all of it)
        let counted = types.count(ty) <= super::size::MAX_FUNCTION_REGISTERS;
        let mut steps = steps.peekable();
        let mut first: u32 = 0;
        let mut any: Option<Part> = None;
        while let Some(step) = steps.next() {
            match types.held(ty) {
                // (a part of what an address points to)
                TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => return (Reached::Memory, None),
                // A slice is an address and a length in registers: its
                // elements are in memory
                TyKind::Slice { .. } => {
                    return match step {
                        Step::Field(name @ ("len" | "ptr")) if steps.peek().is_none() => {
                            let part = any.unwrap_or(Part { first: first + u32::from(name == "len"), count: 1, picked: false });
                            (Reached::Variable, counted.then_some(part))
                        }
                        Step::Field("ptr") | Step::Element(_) | Step::View => (Reached::Memory, None),
                        Step::Field(_) => (Reached::Either, None),
                    };
                }
                TyKind::Tuple(fields) => {
                    let Step::Field(name) = step else { return (Reached::Either, None) };
                    let index = match name.parse::<usize>() {
                        Ok(at) => Some(at).filter(|&at| at < fields.len()),
                        Err(_) => fields.iter().position(|field| field.name.as_deref() == Some(name)),
                    };
                    let Some(index) = index else { return (Reached::Either, None) };
                    if counted {
                        first += types.field_registers(ty, index).0;
                    }
                    ty = fields[index].ty;
                }
                TyKind::Array { elem, len } => match step {
                    Step::Element(at) => {
                        let each = types.count(*elem);
                        match at.as_ref().map(Count::known) {
                            Some(Some(at)) if counted && len.known().is_some_and(|len| at < len) => first += (at * each) as u32,
                            // (one of an array of so many as each instance
                            // has is any of those too)
                            at => {
                                let picked = at.is_some_and(|at| at.is_none() || len.known().is_none());
                                any = any.or(Some(Part { first, count: types.count(ty) as u32, picked }));
                            }
                        }
                        ty = *elem;
                    }
                    _ => return (Reached::Either, None),
                },
                _ => return (Reached::Either, None),
            }
        }
        let part = any.unwrap_or(Part { first, count: types.count(ty) as u32, picked: false });
        (Reached::Variable, counted.then_some(part))
    }
}

/// What the scan leaves out is found where it matters. Nothing but these
/// tests shows that: of a right scan nothing is ever found.
#[cfg(test)]
mod tests {
    use crate::{compile, Options};
    use std::cell::Cell;

    thread_local! {
        /// The scan is wrong on purpose: it says that nothing is written
        pub static BLIND: Cell<bool> = const { Cell::new(false) };
    }

    const UNSEEN: &str = "this statement writes what the compiler did not see it write: a mistake of the compiler's, not of the program";

    /// What is said of a function `f`, by the scan as it is and by one
    /// that sees nothing.
    fn said(f: &str) -> [Vec<String>; 2] {
        let source = format!(
            "export memory
type P = (a: u32, b: u32)
data buf = mut [0:u8; 12]
data cur = mut (at: 3:u32)
global seen: u32 = 0
func keep(v: u8) {{ seen += v as u32 }}
export {f}
"
        );
        [false, true].map(|blind| {
            BLIND.set(blind);
            let compiled = compile(&source, Options::default());
            BLIND.set(false);
            assert_eq!(compiled.module.is_some(), compiled.diagnostics.is_empty(), "{f}");
            compiled.diagnostics.into_iter().map(|d| d.message).collect()
        })
    }

    /// Each reads past `buf` after a write: refused at the index where the
    /// scan sees the write, and at the place that finds it out where the
    /// scan does not.
    fn found_out(functions: &[&str]) {
        for f in functions {
            let [seen, unseen] = said(f);
            assert!(seen.len() == 1 && seen[0].starts_with("runtime index on *mut [12]u8 requires"), "{f}: {seen:?}");
            assert_eq!(unseen, [UNSEEN], "{f}");
        }
    }

    #[test]
    fn a_pass_that_writes_is_found_out_where_the_next_one_starts() {
        found_out(&[
            "func f(x: u32) { assert x < 12  for i in 3 { keep(buf[x])  x += 2000 } }",
            "func f(x: u32) { assert x < 12  loop { keep(buf[x])  x += 2000  break when x > 9000 } }",
            "func f(x: u32) { assert x < 12  while seen < 9 { keep(buf[x])  x += 2000 } }",
            "func f(x: u32) { assert x < 12  for i in 3 { keep(buf[x])  if i == 1 { x = 2000  continue }  x = 3 } }",
            "func f(x: u32, c: bool) { let p = P(x, 1)  assert p.a < 12
               for i in 3 { keep(buf[p.a])  p = P(2000, if c { continue } else { return }) } }",
            "func f() { assert cur.at < 12  for i in 3 { keep(buf[cur.at])  cur.at = 2000 } }",
            "func f(x: u32) -> *[3]u32 { assert x < 12  return &[(if buf[x] == 0 { x += 2000  1:u32 } else { 2 }); 3] }",
        ]);
    }

    #[test]
    fn a_write_before_a_call_is_found_out_at_the_call() {
        found_out(&[
            "func f(x: u32) { assert x < 12  func g() { keep(buf[x]) }  x = 2000  g() }",
            "func f(x: u32) { assert x < 12  func g() { keep(buf[x])  x += 2000 }  g()  g() }",
            "func f(x: u32) { assert x < 12  func g(n: u32) { keep(buf[x])  x = 2000  if n > 0 { g(n - 1) } }  g(2) }",
        ]);
    }

    /// (Each is of a builtin: what a call of a function writes is held to
    /// what the scan said where it is deferred.)
    #[test]
    fn a_write_before_a_block_is_left_is_found_out_where_its_deferred_call_runs() {
        found_out(&[
            "func f(x: u32) { assert x < 12  defer min(buf[x], 1)  x = 2000 }",
            "func f(x: u32, c: bool) { assert x < 12  defer min(buf[x], 1)  if c { x = 2000  return }  seen = 1 }",
            "func f(x: u32) { assert x < 12  do { defer min(buf[x], 1)  if x > 1 { x = 2000  break }  seen = 2 } }",
            "func f() { assert cur.at < 12  defer min(buf[cur.at], 1)  cur.at = 2000 }",
            // (a way out of a value, whose target may be written there)
            "func f(x: u32, c: bool) { let p = P(x, 1)  assert p.a < 12
               do { defer min(buf[p.a], 1)  p = P(2000, if c { break } else { return }) } }",
        ]);
    }

    /// What a deferred call writes is written at each way out by what the
    /// scan said of it, so it is held to that where the call has been
    /// checked.
    #[test]
    fn what_a_deferred_call_writes_is_found_out_where_it_is_deferred() {
        found_out(&[
            "func f(x: u32) { assert x < 12  do { defer min((if x > 0 { x = 2000  1:u32 } else { 2 }), 1) }  keep(buf[x]) }",
            "func f() { assert cur.at < 12  do { defer min((if seen > 0 { cur.at = 2000  1:u32 } else { 2 }), 1) }  keep(buf[cur.at]) }",
        ]);
    }

    /// A pass that writes nothing is what the scan said of it.
    #[test]
    fn a_pass_that_writes_nothing_is_proven_by_either() {
        assert_eq!(said("func f(x: u32) { assert x < 12  for i in 3 { return when buf[x] == i } }"), [Vec::<String>::new(), Vec::new()]);
    }
}
