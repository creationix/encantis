//! What a part of a body may write, told from its syntax before it is
//! checked. Three places need it, where code runs that is not next in the
//! text: a loop, whose body runs again after itself; a nested function,
//! which may be called anywhere in the rest of its block; and a deferred
//! call, which runs where its block is left. What is known where such
//! code starts holds in it only of what nothing that can have run since
//! writes (reference, Ranged Integers: How long it lasts).
//!
//! It is the one place that says what a write is, for these: the root of
//! an assignment's target, a name of a pattern that is assigned, and a
//! name of a nested function that writes the variable.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use super::check::{Checker, Named};
use super::hir::LocalId;
use crate::syntax::ast::{self, Body, Cond, DeclKind, ExprId, ExprKind, PatternElem, PatternKind, StmtId, StmtKind};

/// What a region may write.
#[derive(Clone, Debug, Default)]
pub struct Written {
    /// The variables it assigns, or a part of them, by name. (No name of a
    /// function is another's where one is seen, so a name is enough.)
    pub names: BTreeSet<String>,
    /// Whether it may write memory: a store, or a call
    pub memory: bool,
}

impl Written {
    pub(super) fn add(&mut self, other: &Written) {
        self.names.extend(other.names.iter().cloned());
        self.memory |= other.memory;
    }
}

/// What the statements of a block write, by the last statement that
/// writes each: what follows a statement writes what a later one does.
#[derive(Debug, Default)]
pub struct BlockWrites {
    last: HashMap<String, usize>,
    memory: Option<usize>,
}

impl BlockWrites {
    /// Whether a statement after the `at`th writes the variable.
    pub fn after(&self, at: usize, name: &str) -> bool {
        self.last.get(name).is_some_and(|&last| last > at)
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
    /// Whether a nested function of it has been passed
    nested: bool,
}

/// What the statements after one write, in its block.
#[derive(Clone)]
pub struct Later {
    writes: Rc<BlockWrites>,
    at: usize,
}

impl Later {
    fn writes(&self, name: &str) -> bool {
        self.writes.after(self.at, name)
    }
}

/// In a nested function: what can have written a variable of the function
/// around it between the function's declaration and a call of it. With
/// no `later`, anything can.
pub struct Capturing {
    own: Written,
    later: Option<Later>,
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
}

impl<'a> Checker<'a> {
    fn scan(&self, leaving: bool) -> Scan<'_, 'a> {
        Scan { checker: self, declared: HashMap::new(), leaving, inner: 0, loops: 0, again: false }
    }

    /// What a loop writes that a later pass of it can follow: its
    /// condition, where it has one, and its body.
    pub(super) fn loop_writes(&self, cond: Option<&'a Cond>, body: ast::BlockId) -> Written {
        let mut scan = self.scan(true);
        let mut out = Written::default();
        if let Some(cond) = cond {
            scan.cond(cond, &mut out);
        }
        scan.block(body, &mut out);
        out
    }

    /// What an expression that is computed again and again writes.
    pub(super) fn repeated_writes(&self, value: ExprId) -> Written {
        let mut out = Written::default();
        self.scan(true).expr(value, &mut out);
        out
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
        for (at, &stmt) in stmts.iter().enumerate() {
            let mut out = Written::default();
            scan.stmt(stmt, &mut out);
            for name in out.names {
                writes.last.insert(name, at);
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
        for &(theirs, written) in captures {
            if written {
                out.names.insert(locals[theirs.0 as usize].name.clone());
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
        if again {
            out.add(&own);
            // (where it goes on from is outside a branch around this one
            // unless a loop of that branch is between them)
            self.again |= was_loops == 0;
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
                self.block(*body, out);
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

    /// What an assignment writes: the variable at the root of its target,
    /// or memory, where the target is reached through an address.
    fn target(&mut self, target: ExprId, out: &mut Written) {
        let ast = self.checker.ast;
        let mut at = target;
        let mut part = false;
        loop {
            match &ast.expr(at).kind {
                ExprKind::Paren(inner) => at = *inner,
                ExprKind::Field { expr, .. } | ExprKind::TupleIndex { expr, .. } | ExprKind::Pun { expr, .. } => {
                    part = true;
                    at = *expr;
                }
                ExprKind::Index { expr, index } => {
                    self.expr(*index, out);
                    part = true;
                    at = *expr;
                }
                ExprKind::Range { expr, from, to } => {
                    for e in from.iter().chain(to) {
                        self.expr(*e, out);
                    }
                    part = true;
                    at = *expr;
                }
                ExprKind::Ident(name) => {
                    // A part of a variable that holds an address is in
                    // memory; of one declared later, either
                    let checker = self.checker;
                    let held = checker.variable_named(&name.text).map(|local| checker.locals[local.0 as usize].ty);
                    let address = held.map(|ty| checker.types().is_pointer(ty));
                    if !part || address != Some(true) {
                        out.names.insert(name.text.clone());
                    }
                    if part && address != Some(false) {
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
                out.memory = true;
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
        self.blocks.push(BlockAt { stmts, at: 0, writes: None, nested: false });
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

    /// Each variable that a region writes holds a value of which nothing
    /// is known: where a loop starts, and at a block's first nested function.
    pub(super) fn wrote_all(&mut self, written: &Written) {
        for name in &written.names {
            if let Some(local) = self.variable_named(name) {
                let count = self.types().count(self.locals[local.0 as usize].ty) as u32;
                self.write(local, 0, count);
            }
        }
    }

    /// A loop starts: what a pass of it writes that a later pass can
    /// follow is written, whichever pass this is.
    pub(super) fn loop_starts(&mut self, cond: Option<&'a Cond>, body: ast::BlockId) {
        if self.state.is_none() {
            return;
        }
        let written = self.loop_writes(cond, body);
        // (it is the loop that writes, where a pass follows another)
        self.cause.1 = true;
        self.wrote_all(&written);
        if written.memory {
            self.memory_written();
        }
        self.cause.1 = false;
    }

    /// The value of a repeat is computed again for each element.
    pub(super) fn repeat_starts(&mut self, value: ExprId) {
        if self.state.is_none() {
            return;
        }
        let written = self.repeated_writes(value);
        self.wrote_all(&written);
        if written.memory {
            self.memory_written();
        }
    }

    /// What a nested function declared here may find written when it is
    /// called: what its own body writes, and the rest of its block.
    pub(super) fn capturing(&mut self, body: &'a Body) -> Capturing {
        Capturing { own: self.body_writes(body), later: self.later() }
    }

    /// A nested function takes a variable of the function around it: where
    /// nothing can have written it between the declaration and a call,
    /// each of its registers is below what it is there.
    pub(super) fn captured(&mut self, theirs: LocalId, local: LocalId) {
        let Some(outer) = self.outer.last() else { return };
        let name = &outer.locals[theirs.0 as usize].name;
        let kept = match &self.capturing {
            Some(Capturing { own, later: Some(later) }) => !own.names.contains(name) && !later.writes(name),
            _ => false,
        };
        let Some(state) = outer.state.as_ref().filter(|_| kept) else { return };
        let count = self.types().count(outer.locals[theirs.0 as usize].ty) as u32;
        let mut most = Vec::new();
        for index in 0..count {
            let Some(&register) = outer.registers.get(&(theirs.0, index)) else { continue };
            let held = state.facts.value(register);
            if let Some(known) = state.facts.most(held).into_iter().chain(outer.sums.typed(held)).min() {
                most.push((index, known));
            }
        }
        // (the value it has where the nested function starts is one that
        // the variable had at a call, on every path)
        for (index, most) in most {
            let register = self.register(local, index);
            self.sums.typed_most(register, most);
        }
    }

    /// A deferred call starts: it reads each variable as it is where the
    /// block is left.
    pub(super) fn freeze(&mut self) -> Option<Frozen> {
        let later = self.later();
        // (what it reads from memory is what is there where it runs)
        if later.as_ref().is_none_or(|later| later.writes.memory_after(later.at)) {
            self.memory_written();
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
        if frozen.later.as_ref().is_some_and(|later| !later.writes(&variable.name)) {
            return;
        }
        let count = self.types().count(variable.ty) as u32;
        // (no statement of the function writes it here: no error puts
        // what it finds down to one)
        let cause = std::mem::replace(&mut self.cause, (u32::MAX, false));
        self.write(local, 0, count);
        self.cause = cause;
    }
}
