//! What a part of a body may write, told from its syntax before it is
//! checked. Three places need it, where code runs that is not next in the
//! text: a loop, whose body runs again after itself; a nested function,
//! which may be called anywhere in the rest of its block; and a deferred
//! call, which runs where its block is left. What is known where such
//! code starts holds in it only of what nothing that can have run since
//! writes (reference, Ranged Integers: How long it lasts).
//!
//! It is the one place that says, before the code is checked, what a
//! write is: the registers of the variable at the root of an assignment's
//! target that the target is, or memory where the target is reached
//! through an address (`Scan::target`, which follows the target through
//! the type of its root); a name of a pattern that is
//! assigned; a name of a nested function that writes the variable; any
//! call; and what stands after `&` and may be stored into a cell where
//! the program runs (`stored_when_run`).
//!
//! What it says is held to what the code does. The checker says each
//! write where it checks the statement that makes it, with the types it
//! has there (`Checker::write`, `Checker::stored`), and each of them has
//! to be one that every region around it was said to make
//! (`expects_write`, `expects_store`). One that is not is an error of the
//! compiler's own, and no module is made: what the syntax said is never
//! less than what the checked code does.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::check::{Checker, Named, Symbol};
use super::flow::Value;
use super::hir::{Builtin, LocalId};
use super::sums::Sum;
use super::types::{TyId, TyKind};
use crate::syntax::ast::{self, Body, Cond, DeclKind, ExprId, ExprKind, PatternElem, PatternKind, StmtId, StmtKind, UnOp};

/// What a region may write.
#[derive(Clone, Debug, Default)]
pub struct Written {
    /// The variables it assigns whole, or a part of them that is not
    /// known, by name. (No name of a function is another's where one is
    /// seen, so a name is enough.)
    pub names: BTreeSet<String>,
    /// The registers of a variable that it assigns where its target is a
    /// part of the variable: the first of them, and how many
    pub parts: BTreeMap<String, BTreeSet<(u32, u32)>>,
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
    fn says(&self, name: &str, first: u32, count: u32) -> bool {
        self.names.contains(name)
            || self
                .parts
                .get(name)
                .is_some_and(|parts| parts.contains(&(first, count)) || parts.iter().any(|&part| within(part, first, count)))
    }

    /// Whether it writes a register of a variable.
    fn touches(&self, name: &str, register: u32) -> bool {
        self.names.contains(name) || self.parts.get(name).is_some_and(|parts| parts.iter().any(|&part| within(part, register, 1)))
    }

    /// The registers of a variable of `count` that it writes.
    pub(super) fn registers(&self, name: &str, count: u32) -> Vec<(u32, u32)> {
        match self.parts.get(name) {
            Some(parts) if !self.names.contains(name) => parts.iter().copied().collect(),
            _ => vec![(0, count)],
        }
    }
}

/// Whether `count` registers from `first` on are among those of a part.
fn within((from, len): (u32, u32), first: u32, count: u32) -> bool {
    from <= first && u64::from(first) + u64::from(count) <= u64::from(from) + u64::from(len)
}

/// What the statements of a block write, by the last statement that
/// writes each: what follows a statement writes what a later one does.
#[derive(Debug, Default)]
pub struct BlockWrites {
    last: HashMap<String, usize>,
    /// (the registers of a variable that are written as a part of it)
    parts: HashMap<String, HashMap<(u32, u32), usize>>,
    memory: Option<usize>,
}

impl BlockWrites {
    /// The registers of a variable of `count` that a statement after the
    /// `at`th writes.
    fn registers_after(&self, at: usize, name: &str, count: u32) -> Vec<(u32, u32)> {
        if self.last.get(name).is_some_and(|&last| last > at) {
            return vec![(0, count)];
        }
        let Some(parts) = self.parts.get(name) else { return Vec::new() };
        let mut out: Vec<(u32, u32)> = parts.iter().filter(|(_, &last)| last > at).map(|(&part, _)| part).collect();
        out.sort_unstable();
        out
    }

    /// Whether a statement after the `at`th writes a register of a variable.
    fn touches_after(&self, at: usize, name: &str, register: u32) -> bool {
        self.last.get(name).is_some_and(|&last| last > at)
            || self.parts.get(name).is_some_and(|parts| parts.iter().any(|(&part, &last)| last > at && within(part, register, 1)))
    }

    /// Whether the `at`th statement or one after it was said to write
    /// `count` registers of a variable from `first` on.
    fn says_from(&self, at: usize, name: &str, first: u32, count: u32) -> bool {
        self.last.get(name).is_some_and(|&last| last >= at)
            || self.parts.get(name).is_some_and(|parts| {
                parts.get(&(first, count)).is_some_and(|&last| last >= at)
                    || parts.iter().any(|(&part, &last)| last >= at && within(part, first, count))
            })
    }

    /// Whether a statement after the `at`th may write memory.
    pub fn memory_after(&self, at: usize) -> bool {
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
    /// How many variables the function had where that was last asked:
    /// what was asked of is one of them
    asked: u32,
    /// Whether a nested function of it has been passed
    nested: bool,
}

/// Code that is being checked, whose writes were said before: a loop, the
/// element of a repeat, a deferred call.
pub struct Region {
    /// How many variables the function had where it starts: one declared
    /// in it is not one that was known of before it
    locals: u32,
    /// What it was said to write, with what a branch that leaves it does
    written: Written,
}

/// A step of an assignment's target, from its root on.
#[derive(Clone, Copy)]
enum Step<'a> {
    /// `.name`, `.0`
    Field(&'a str),
    /// `[i]`, `[a..b]`: with the index, where it is written as a number
    Element(Option<u64>),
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
    fn touches(&self, name: &str, register: u32) -> bool {
        self.writes.touches_after(self.at, name, register)
    }
}

/// In a nested function: what can have written a variable of the function
/// around it between the function's declaration and a call of it. With
/// no `later`, anything can.
pub struct Capturing {
    own: Written,
    later: Option<Later>,
    /// The values of the function around it that a register of this one
    /// starts as, each with that register and with how much less the value
    /// is than the register: of a captured variable that nothing writes
    /// between the declaration and a call
    values: HashMap<Value, (Value, u32)>,
}

impl Capturing {
    /// What the nested function's own body writes.
    pub(super) fn own(&self) -> &Written {
        &self.own
    }
}

/// In a deferred call, which runs where its block is left: what the rest
/// of the block writes, and the variables whose values the call has read
/// as they are there.
pub struct Frozen {
    later: Option<Later>,
    read: HashSet<LocalId>,
}

struct Scan<'c, 'a> {
    checker: &'c Checker<'a>,
    /// The nested functions the walk has passed, with what each writes
    declared: HashMap<&'a str, Rc<Written>>,
    /// Whether the region is a loop's: a branch that leaves it for good
    /// writes nothing that a later pass follows
    leaving: bool,
    /// How many loops and `do` blocks of the region the walk is in: an
    /// unnamed `break` leaves the innermost
    inner: usize,
    /// In a branch that is looked at for whether it leaves: how many loops
    /// of the branch the walk is in, and whether something in it goes on
    /// to a later pass all the same
    loops: usize,
    again: bool,
    /// What the branches that leave the loop write: nothing that a later
    /// pass follows, and still written where the branch is checked
    left: Written,
}

impl<'a> Checker<'a> {
    fn scan(&self, leaving: bool) -> Scan<'_, 'a> {
        Scan { checker: self, declared: HashMap::new(), leaving, inner: 0, loops: 0, again: false, left: Written::default() }
    }

    /// What a loop writes that a later pass of it can follow: its
    /// condition, where it has one, and its body.
    /// Second: all that the loop writes, with what a branch that leaves
    /// it for good does.
    pub(super) fn loop_writes(&self, cond: Option<&'a Cond>, body: ast::BlockId) -> (Written, Written) {
        let mut scan = self.scan(true);
        let mut out = Written::default();
        if let Some(cond) = cond {
            scan.cond(cond, &mut out);
        }
        scan.pass(cond, body, &mut out);
        let mut all = scan.left;
        all.add(&out);
        (out, all)
    }

    /// What an expression that is computed again and again writes, and
    /// all that it writes.
    pub(super) fn repeated_writes(&self, value: ExprId) -> (Written, Written) {
        let mut out = Written::default();
        let mut scan = self.scan(true);
        scan.expr(value, &mut out);
        let mut all = scan.left;
        all.add(&out);
        (out, all)
    }

    /// What an expression writes.
    pub(super) fn expr_writes(&self, value: ExprId) -> Written {
        let mut out = Written::default();
        self.scan(false).expr(value, &mut out);
        out
    }

    /// What the body of a function writes.
    pub(super) fn body_writes(&self, body: &'a Body) -> Written {
        let mut out = Written::default();
        let mut scan = self.scan(false);
        match body {
            Body::Block(block) => scan.block(*block, &mut out),
            Body::Arrow(value) => scan.expr(*value, &mut out),
        }
        out
    }

    /// What the statements of a block write, each by its place in the block.
    pub(super) fn block_writes(&self, stmts: &'a [StmtId]) -> BlockWrites {
        let mut scan = self.scan(false);
        let mut writes = BlockWrites::default();
        let mut nested = false;
        for (at, &stmt) in stmts.iter().enumerate() {
            let mut out = Written::default();
            scan.stmt(stmt, &mut out);
            // (what the block's nested functions write counts as written
            // at the first of them: `first_nested`)
            let declares = matches!(&self.ast.stmt(stmt).kind, StmtKind::Item(decl) if matches!(decl.kind, DeclKind::Func(_)));
            if declares && !nested {
                nested = true;
                out.add(&self.nested_writes(&stmts[at..]));
            }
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

    /// What the nested functions that a block declares write.
    pub(super) fn nested_writes(&self, stmts: &'a [StmtId]) -> Written {
        let mut out = Written::default();
        let mut scan = self.scan(false);
        for &stmt in stmts {
            if let StmtKind::Item(decl) = &self.ast.stmt(stmt).kind {
                if let DeclKind::Func(f) = &decl.kind {
                    scan.function(f, &mut out);
                }
            }
        }
        out
    }

    /// What a nested function of the name writes, where there is one that
    /// has been checked.
    fn named_writes(&self, name: &str, out: &mut Written) {
        // (a function's own names say whether it declares one of the name)
        let own = match self.outer.last() {
            Some(outer) if self.cx.nested.is_some() => &outer.cx.own,
            _ => &self.cx.own,
        };
        if !own.get(name).is_some_and(|names| names.iter().any(|own| own.func)) {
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
    pub(super) fn variable_named(&self, name: &str) -> Option<LocalId> {
        match self.scoped(name)? {
            (Named::Local { local, .. }, 0, _) => Some(local),
            (Named::Local { local, .. }, 1, _) => self.cx.captures.iter().find(|c| c.outer == local).map(|c| c.local),
            _ => None,
        }
    }

    /// The type of the variable that a name is: its own, or one of the
    /// function around it, also where this function has not read it yet.
    fn captured_type(&self, name: &str) -> Option<TyId> {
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
    fn block(&mut self, block: ast::BlockId, out: &mut Written) {
        for &stmt in &self.checker.ast.block(block).stmts {
            self.stmt(stmt, out);
        }
    }

    /// A branch of an `if`: one that always leaves the loop, and from
    /// which nothing goes on to a later pass, writes nothing for the loop.
    fn branch(&mut self, block: ast::BlockId, out: &mut Written) {
        if !self.leaving || !self.ends_leaving(&self.checker.ast.block(block).stmts) {
            return self.block(block, out);
        }
        let mut own = Written::default();
        let (was_again, was_loops) = (std::mem::replace(&mut self.again, false), std::mem::replace(&mut self.loops, 0));
        self.block(block, &mut own);
        let again = std::mem::replace(&mut self.again, was_again);
        self.loops = was_loops;
        self.left.add(&own);
        if again {
            out.add(&own);
            // (where it goes on from is outside a branch around this one
            // unless a loop of that branch is between them)
            self.again |= was_loops == 0;
        }
    }

    /// The body of a loop. That of a `while let` is a branch: the loop is
    /// `loop { if let p = e { ... } else { break } }` (reference 6.3).
    fn pass(&mut self, cond: Option<&'a Cond>, body: ast::BlockId, out: &mut Written) {
        match cond {
            Some(Cond::Let { .. }) => self.branch(body, out),
            _ => self.block(body, out),
        }
    }

    /// Whether statements end by leaving the loop of the region: a
    /// `return`, a trap, a `break` of the loop itself, or an `if` whose
    /// branches all do.
    fn ends_leaving(&self, stmts: &[StmtId]) -> bool {
        let ast = self.checker.ast;
        let Some(&last) = stmts.last() else { return false };
        match &ast.stmt(last).kind {
            StmtKind::Return { when: None, .. } => true,
            StmtKind::Break { label: None, when: None } => self.inner == 0,
            StmtKind::Assert(e) => matches!(ast.expr(self.checker.ungrouped(*e)).kind, ExprKind::Bool(false)),
            StmtKind::Expr(e) => match &ast.expr(self.checker.ungrouped(*e)).kind {
                ExprKind::Ident(name) => name.text == "unreachable",
                ExprKind::If { branches, else_block: Some(otherwise) } => {
                    branches.iter().all(|branch| self.ends_leaving(&ast.block(branch.block).stmts))
                        && self.ends_leaving(&ast.block(*otherwise).stmts)
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn cond(&mut self, cond: &'a Cond, out: &mut Written) {
        match cond {
            Cond::Expr(e) => self.expr(*e, out),
            Cond::Let { value, .. } => self.expr(*value, out),
        }
    }

    /// A nested function that the walk passes: what it writes is written
    /// where it is named.
    fn function(&mut self, f: &'a ast::FuncDecl, out: &mut Written) {
        let mut own = Written::default();
        // (a `return` in it goes back to what called it, and a loop of it
        // is no loop of the region)
        let around = (self.leaving, self.inner, self.loops, self.again);
        (self.leaving, self.inner, self.loops) = (false, 0, 0);
        match &f.body {
            Body::Block(block) => self.block(*block, &mut own),
            Body::Arrow(value) => self.expr(*value, &mut own),
        }
        (self.leaving, self.inner, self.loops, self.again) = around;
        out.add(&own);
        if let Some(name) = &f.name {
            self.declared.insert(&name.text, Rc::new(own));
        }
    }

    fn stmt(&mut self, id: StmtId, out: &mut Written) {
        let ast = self.checker.ast;
        match &ast.stmt(id).kind {
            StmtKind::Item(decl) => {
                if let DeclKind::Func(f) = &decl.kind {
                    // (declared only: it writes where it is named)
                    let mut unnamed = Written::default();
                    self.function(f, &mut unnamed);
                }
            }
            StmtKind::Let { value, .. } => {
                if let Some(value) = value {
                    self.expr(*value, out);
                }
            }
            StmtKind::While { cond, body } => {
                self.inner += 1;
                self.loops += 1;
                self.cond(cond, out);
                self.pass(Some(cond), *body, out);
                self.inner -= 1;
                self.loops -= 1;
            }
            StmtKind::For { iter, body, .. } => {
                self.expr(*iter, out);
                self.inner += 1;
                self.loops += 1;
                self.block(*body, out);
                self.inner -= 1;
                self.loops -= 1;
            }
            StmtKind::Loop { body, .. } => {
                self.inner += 1;
                self.loops += 1;
                self.block(*body, out);
                self.inner -= 1;
                self.loops -= 1;
            }
            StmtKind::Do { body, .. } => {
                self.inner += 1;
                self.block(*body, out);
                self.inner -= 1;
            }
            StmtKind::Return { value, when } => {
                for e in when.iter().chain(value) {
                    self.expr(*e, out);
                }
            }
            StmtKind::Break { label, when } => {
                // (one that is named may leave to a block inside the loop)
                self.again |= label.is_some();
                if let Some(when) = when {
                    self.expr(*when, out);
                }
            }
            StmtKind::Continue { label, when } => {
                self.again |= label.is_some() || self.loops == 0;
                if let Some(when) = when {
                    self.expr(*when, out);
                }
            }
            StmtKind::Defer(e) | StmtKind::Assert(e) | StmtKind::Expr(e) => self.expr(*e, out),
            StmtKind::PatternAssign { pattern, value } => {
                self.expr(*value, out);
                self.pattern(pattern, out);
            }
            StmtKind::Assign { target, value, .. } => {
                self.expr(*value, out);
                self.target(*target, out);
            }
        }
    }

    fn pattern(&mut self, pattern: &ast::Pattern, out: &mut Written) {
        match &pattern.kind {
            PatternKind::Name(name) => {
                out.names.insert(name.text.clone());
            }
            PatternKind::Discard => {}
            PatternKind::Tuple(elems) => {
                for elem in elems {
                    match elem {
                        PatternElem::Positional(inner) => self.pattern(inner, out),
                        PatternElem::Named { field, binding } => {
                            // (`x:` assigns `x`)
                            out.names.insert(binding.as_ref().unwrap_or(field).text.clone());
                        }
                    }
                }
            }
        }
    }

    /// What an assignment writes: the registers of the variable at the
    /// root of its target that the target is, or memory, where the target
    /// is reached through an address. The target is followed from its root through the root's
    /// type (`reached`), so a pointer held in a struct, a tuple or an
    /// array in registers is an address as one in a variable is, and the
    /// length of a slice is a register of the variable that holds it.
    ///
    /// The root is the variable of its name that is seen where the scan
    /// starts. No declaration reuses a name that is seen where it stands
    /// (`'x' is already declared in this scope`), so that variable is the
    /// one the name is in all of the region. A name that nothing is seen
    /// by there is a variable the region declares, of a type not known
    /// yet: a part of it is taken to be both.
    fn target(&mut self, target: ExprId, out: &mut Written) {
        let ast = self.checker.ast;
        let mut at = target;
        // (from the end of the target to its root)
        let mut steps: Vec<Step<'a>> = Vec::new();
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
                    self.expr(*index, out);
                    // (an element that is written as a number is that one)
                    let written = match &ast.expr(self.checker.ungrouped(*index)).kind {
                        ExprKind::Int { negative: false, radix, digits } => u64::from_str_radix(digits, *radix).ok(),
                        _ => None,
                    };
                    steps.push(Step::Element(written));
                    at = *expr;
                }
                ExprKind::Range { expr, from, to } => {
                    for e in from.iter().chain(to) {
                        self.expr(*e, out);
                    }
                    steps.push(Step::Element(None));
                    at = *expr;
                }
                ExprKind::Ident(name) => {
                    let checker = self.checker;
                    let held = checker.captured_type(&name.text);
                    let (reached, part) = match held {
                        _ if steps.is_empty() => (Reached::Variable, None),
                        Some(ty) => checker.reached(ty, steps.iter().rev().copied()),
                        None => (Reached::Either, None),
                    };
                    match (reached, part) {
                        (Reached::Memory, _) => {}
                        (Reached::Variable, Some(part)) => {
                            out.parts.entry(name.text.clone()).or_default().insert(part);
                        }
                        _ => {
                            out.names.insert(name.text.clone());
                        }
                    }
                    if reached != Reached::Variable {
                        out.memory = true;
                    }
                    return;
                }
                _ => {
                    // (through a `.*`, a call's value, a cast)
                    out.memory = true;
                    return self.expr(at, out);
                }
            }
        }
    }

    fn expr(&mut self, id: ExprId, out: &mut Written) {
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
            | ExprKind::Type(_) => {}
            ExprKind::Ident(name) => self.named(&name.text, out),
            ExprKind::Paren(a) | ExprKind::Deref(a) => self.expr(*a, out),
            ExprKind::Unary { op: UnOp::Ref, operand } => {
                out.memory |= self.checker.stored_when_run(*operand);
                self.expr(*operand, out);
            }
            ExprKind::Unary { operand: a, .. }
            | ExprKind::Cast { expr: a, .. }
            | ExprKind::Annotation { expr: a, .. }
            | ExprKind::TupleIndex { expr: a, .. }
            | ExprKind::Pun { expr: a, .. } => self.expr(*a, out),
            ExprKind::Field { expr: a, name } => {
                // (a method is named after its receiver)
                self.expr(*a, out);
                self.named(&name.text, out);
            }
            ExprKind::Tuple(args) => {
                for arg in args {
                    if let Some(value) = arg.value {
                        self.expr(value, out);
                    }
                }
            }
            ExprKind::Array(elements) => {
                for e in elements {
                    self.expr(*e, out);
                }
            }
            ExprKind::Repeat { value, count } => {
                self.expr(*count, out);
                self.loops += 1;
                self.inner += 1;
                self.expr(*value, out);
                self.loops -= 1;
                self.inner -= 1;
            }
            ExprKind::Binary { .. } => {
                // (a long chain nests in its left side: a loop, as deep as
                // one operand)
                let mut rights = Vec::new();
                let mut first = id;
                while let ExprKind::Binary { lhs, rhs, .. } = &ast.expr(first).kind {
                    rights.push(*rhs);
                    first = *lhs;
                }
                self.expr(first, out);
                for rhs in rights.into_iter().rev() {
                    self.expr(rhs, out);
                }
            }
            ExprKind::Index { expr: a, index: b } => {
                self.expr(*a, out);
                self.expr(*b, out);
            }
            ExprKind::Call { callee, args } => {
                out.memory |= !self.computes_alone(*callee);
                self.expr(*callee, out);
                for arg in args {
                    if let Some(value) = arg.value {
                        self.expr(value, out);
                    }
                }
            }
            ExprKind::Range { expr: a, from, to } => {
                self.expr(*a, out);
                for e in from.iter().chain(to) {
                    self.expr(*e, out);
                }
            }
            ExprKind::If { branches, else_block } => {
                for branch in branches {
                    self.cond(&branch.cond, out);
                    self.branch(branch.block, out);
                }
                if let Some(otherwise) = else_block {
                    self.branch(*otherwise, out);
                }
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
            _ => return false,
        };
        let declares = |cx: &super::nested::FuncCx| cx.own.contains_key(&name.text);
        if self.declared.contains_key(name.text.as_str())
            || declares(&checker.cx)
            || checker.outer.last().is_some_and(|outer| declares(&outer.cx))
            || checker.scoped(&name.text).is_some()
        {
            return false;
        }
        match checker.lookup_symbol(&name.text) {
            Some(Symbol::Type(_) | Symbol::Variant(..)) => true,
            Some(_) => false,
            None => Builtin::named(&name.text).is_some(),
        }
    }

    /// A name that may be a nested function's: what that one writes.
    fn named(&mut self, name: &str, out: &mut Written) {
        match self.declared.get(name) {
            Some(written) => {
                let written = written.clone();
                out.add(&written);
            }
            None => self.checker.named_writes(name, out),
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
        self.blocks.push(BlockAt { stmts, at: 0, writes: None, asked: 0, nested: false });
        for (at, &stmt) in stmts[..count].iter().enumerate() {
            if let Some(block) = self.blocks.last_mut() {
                block.at = at;
            }
            self.first_nested(stmt, &stmts[at..]);
            // (one that traps in the condition of an if traps past the if)
            let around = std::mem::take(&mut self.trapped);
            // (a statement in a receiver is no part of the receiver)
            let alone_first = std::mem::take(&mut self.alone_first);
            self.statement(stmt, &mut out);
            self.alone_first = alone_first;
            if self.trapped {
                self.state = None;
            }
            self.trapped = around;
        }
        self.blocks.pop();
        out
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
        let StmtKind::Item(decl) = &self.ast.stmt(stmt).kind else { return };
        if !matches!(decl.kind, DeclKind::Func(_)) || self.blocks.last().is_none_or(|block| block.nested) {
            return;
        }
        if let Some(block) = self.blocks.last_mut() {
            block.nested = true;
        }
        let written = self.nested_writes(rest);
        self.cause = (self.ast.stmt(stmt).span.start, false);
        self.wrote_all(&written);
        // (and what any of them stores counts as stored there)
        if written.memory {
            self.memory_written();
        }
    }

    /// What the statements after the one being checked write.
    fn later(&mut self) -> Option<Later> {
        let locals = self.locals.len() as u32;
        let block = self.blocks.last_mut()?;
        block.asked = locals;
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

    /// Each variable that a region writes holds a value of which nothing
    /// is known: where a loop starts, and at a block's first nested
    /// function. Nothing is assigned here: what was known is let go of.
    pub(super) fn wrote_all(&mut self, written: &Written) {
        let around = std::mem::replace(&mut self.letting_go, true);
        self.wrote(written, false);
        self.letting_go = around;
    }

    /// Each register that is said to be written holds a new value: of the
    /// variables that this function takes from the one around it alone,
    /// where `taken`.
    pub(super) fn wrote(&mut self, written: &Written, taken: bool) {
        let taken = |checker: &Self, local: LocalId| !taken || checker.cx.captures.iter().any(|c| c.local == local);
        for name in &written.names {
            if let Some(local) = self.variable_named(name).filter(|&local| taken(self, local)) {
                let count = self.types().count(self.locals[local.0 as usize].ty) as u32;
                self.write(local, 0, count);
            }
        }
        for (name, parts) in &written.parts {
            if written.names.contains(name) {
                continue;
            }
            if let Some(local) = self.variable_named(name).filter(|&local| taken(self, local)) {
                for &(first, count) in parts {
                    self.write(local, first, count);
                }
            }
        }
    }

    /// Code starts whose writes were said before it is checked: each
    /// write in it is held to `written` up to `region_ends`.
    pub(super) fn region_begins(&mut self, written: Written) {
        self.regions.push(Region { locals: self.locals.len() as u32, written });
    }

    pub(super) fn region_ends(&mut self) {
        self.regions.pop();
    }

    /// A loop starts: what a pass of it writes that a later pass can
    /// follow is written, whichever pass this is. Ended by `region_ends`.
    pub(super) fn loop_starts(&mut self, cond: Option<&'a Cond>, body: ast::BlockId) {
        if self.state.is_none() {
            // (nothing is known in code that is not reached)
            return self.region_begins(Written::default());
        }
        let (written, all) = self.loop_writes(cond, body);
        // (it is the loop that writes, where a pass follows another)
        self.cause.1 = true;
        self.wrote_all(&written);
        if written.memory {
            self.memory_written();
        }
        self.cause.1 = false;
        self.region_begins(all);
    }

    /// The value of a repeat is computed again for each element. Ended by
    /// `region_ends`.
    pub(super) fn repeat_starts(&mut self, value: ExprId) {
        if self.state.is_none() {
            return self.region_begins(Written::default());
        }
        let (written, all) = self.repeated_writes(value);
        self.wrote_all(&written);
        if written.memory {
            self.memory_written();
        }
        self.region_begins(all);
    }

    /// Registers of a variable are written by the statement being
    /// checked: every region around it was said to write them (the
    /// module's first comment).
    pub(super) fn expects_write(&mut self, local: LocalId, first: u32, count: u32) {
        if self.letting_go || self.unreached || self.state.is_none() {
            return;
        }
        let name = &self.locals[local.0 as usize].name;
        // A loop, a repeat, a deferred call: of a variable there was
        // where it starts
        let mut said = self.regions.iter().all(|region| local.0 >= region.locals || region.written.says(name, first, count));
        // The nested function being checked: of a variable it takes from
        // the function around it
        if let Some(capturing) = &self.capturing {
            said &= !self.cx.captures.iter().any(|c| c.local == local) || capturing.own.says(name, first, count);
        }
        // A block whose later statements were asked of: of a variable
        // there was where they were
        said &= self.blocks.iter().all(|block| match &block.writes {
            Some(writes) if local.0 < block.asked => writes.says_from(block.at, name, first, count),
            _ => true,
        });
        if !said {
            self.unexpected();
        }
    }

    /// Memory is written by the statement being checked: every region
    /// around it was said to write memory.
    pub(super) fn expects_store(&mut self) {
        if self.unreached || self.state.is_none() {
            return;
        }
        let mut said = self.regions.iter().all(|region| region.written.memory);
        if let Some(capturing) = &self.capturing {
            said &= capturing.own.memory;
        }
        said &= self.blocks.iter().all(|block| match &block.writes {
            Some(writes) => writes.memory.is_some_and(|last| last >= block.at),
            None => true,
        });
        if !said {
            self.unexpected();
        }
    }

    /// The statement being checked writes what the syntax around it did
    /// not say: what was kept across it may be wrong, so the module is
    /// refused. No program should come to this.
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
    /// checked, and so told of more than is stored: a name, an operator
    /// or a call in it counts, whatever its value turns out to be. The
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
    /// and arrays of them, a type written after one, a unary minus, and
    /// the name of a `def` whose value is such (`standing`).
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
        Capturing { own: self.body_writes(body), later: self.later(), values: HashMap::new() }
    }

    /// A nested function takes a variable of the function around it: each
    /// of its registers that nothing can have written between the
    /// declaration and a call is below what it is there.
    pub(super) fn captured(&mut self, theirs: LocalId, local: LocalId) {
        let Some(outer) = self.outer.last() else { return };
        let name = &outer.locals[theirs.0 as usize].name;
        let Some(Capturing { own, later: Some(later), .. }) = &self.capturing else { return };
        let Some(state) = outer.state.as_ref() else { return };
        let count = self.types().count(outer.locals[theirs.0 as usize].ty) as u32;
        let mut most = Vec::new();
        let mut numbers = Vec::new();
        let mut based = Vec::new();
        let mut there = Vec::new();
        for index in 0..count {
            let Some(&register) = outer.registers.get(&(theirs.0, index)) else { continue };
            if own.touches(name, index) || later.touches(name, index) {
                continue;
            }
            let held = state.facts.value(register);
            there.push(index);
            numbers.extend(outer.sums.given(held).map(|n| (index, n)));
            let known = state.facts.most(held).into_iter().chain(outer.sums.entry(held)).min();
            most.extend(known.map(|most| (index, most)));
            // (the value it was given, or one more by a constant: `x + 1`)
            based.extend(outer.sums.sum_of(held).one_value().map(|(value, more)| (index, value, more)));
        }
        for index in there {
            self.captured_there((theirs, index), (local, index));
        }
        // (the value it has where the nested function starts is one that
        // the variable had at a call, on every path; and so is a sum of
        // that one value, which is what it was while the value is)
        for (index, n) in numbers {
            let register = self.register(local, index);
            self.sums.is_number(register, n);
        }
        for (index, most) in most {
            let register = self.register(local, index);
            self.sums.entry_most(register, most);
        }
        // (and so is a sum of such values: each value of the function
        // around is what a register of this one starts as, less a
        // constant, so the sum is one of what the registers start as)
        let mut new = Vec::new();
        for (index, value, more) in based {
            let register = self.register(local, index);
            let Some(capturing) = &mut self.capturing else { return };
            if let std::collections::hash_map::Entry::Vacant(entry) = capturing.values.entry(value) {
                entry.insert((register, more));
                new.push(value);
            }
        }
        let (Some(outer), Some(capturing)) = (self.outer.last(), &self.capturing) else { return };
        let Some(state) = outer.state.as_ref() else { return };
        let mut sums = Vec::new();
        // (each of the values by itself, and the sums that read one)
        let alone = new.iter().map(|&value| (value, Sum::value(value)));
        for (id, sum) in alone.chain(outer.sums.sums_reading(&new)) {
            let Some(most) = state.facts.most(id).into_iter().chain(outer.sums.entry(id)).min() else { continue };
            let (values, constant) = sum.parts();
            let mut here = Some(Sum::number(constant));
            for (value, times) in values {
                here = match (here, capturing.values.get(value)) {
                    (Some(here), Some(&(register, more))) => {
                        here.add(&Sum::value(register), *times).and_then(|here| here.add(&Sum::number(more), times.wrapping_neg()))
                    }
                    _ => None,
                };
            }
            sums.extend(here.filter(|here| here.as_number().is_none()).map(|here| (here, most)));
        }
        for (sum, most) in sums {
            let id = self.sum_id(&sum);
            self.sums.entry_most(id, most);
        }
    }

    /// A deferred call starts: it reads each variable as it is where the
    /// block is left.
    pub(super) fn freeze(&mut self) -> Option<Frozen> {
        let later = self.later();
        // (what it reads from memory is what is there where it runs)
        if later.as_ref().is_none_or(|later| later.writes.memory_after(later.at)) {
            // (no statement writes it here: no error puts what it finds
            // down to one)
            let cause = std::mem::replace(&mut self.cause, (u32::MAX, false));
            self.memory_written();
            self.cause = cause;
        }
        self.frozen.replace(Frozen { later, read: HashSet::new() })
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
            None => vec![(0, count)],
        };
        // (no statement of the function writes it here: no error puts
        // what it finds down to one)
        let cause = std::mem::replace(&mut self.cause, (u32::MAX, false));
        let around = std::mem::replace(&mut self.letting_go, true);
        for (first, count) in written {
            self.write(local, first, count);
        }
        self.letting_go = around;
        self.cause = cause;
    }
}

impl<'a> Checker<'a> {
    /// What an assignment to a part of a variable of a type reaches,
    /// through the steps from the variable to the part; and where it is
    /// registers of the variable, which: the first and how many. An
    /// element whose index is not written as a number is any element, so
    /// all of the array's registers.
    fn reached<'s>(&self, mut ty: TyId, steps: impl Iterator<Item = Step<'s>>) -> (Reached, Option<(u32, u32)>) {
        let types = self.types();
        // (a variable of more registers than a function has is refused,
        // and nothing of it is counted: all of it)
        let counted = types.count(ty) <= super::size::MAX_FUNCTION_REGISTERS;
        let mut steps = steps.peekable();
        let mut first: u32 = 0;
        let mut any: Option<(u32, u32)> = None;
        while let Some(step) = steps.next() {
            match types.held(ty) {
                // (a part of what an address points to)
                TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => return (Reached::Memory, None),
                // A slice is an address and a length in registers: its
                // elements are in memory
                TyKind::Slice { .. } => {
                    return match step {
                        Step::Field(name @ ("len" | "ptr")) if steps.peek().is_none() => {
                            let part = any.unwrap_or((first + u32::from(name == "len"), 1));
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
                        match at {
                            Some(at) if counted && at < u64::from(*len) => first += (at * each) as u32,
                            _ => any = any.or(Some((first, types.count(ty) as u32))),
                        }
                        ty = *elem;
                    }
                    _ => return (Reached::Either, None),
                },
                _ => return (Reached::Either, None),
            }
        }
        let part = any.unwrap_or((first, types.count(ty) as u32));
        (Reached::Variable, counted.then_some(part))
    }
}
