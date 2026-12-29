//! How large a function is (reference 9.6). A function is one wasm function,
//! and an engine takes one of at most 50000 locals. What a function holds
//! and computes is counted in registers, the wasm values a value is laid
//! out in: each register of its parameters and variables, and each register
//! of each value its code computes, as often as the code is written out (a
//! fill `[x; N]` writes `x` N times, a deferred call is written at each
//! exit). A value an `if` gives is a wasm block's results, at most 1000.
//!
//! The count is over the syntax, as the reference words it, with what the
//! checker saw of each expression (`Seen`): how many registers its value
//! is, and whether it is a constant the compiler writes as one number.
//! Nothing is said of a function that has errors already.

use std::collections::{HashMap, HashSet};

use super::check::Checker;
use super::consts::Const;
use super::hir::{self, Expr, ExprKind, Stmt, Ty};
use super::types::{TyId, TyKind};
use super::values::MAX_REGISTERS;
use crate::span::Span;
use crate::syntax::ast::{self, Body, Cond, DeclKind, ExprId, StmtId, StmtKind};

/// The most registers a function has.
const MAX_FUNCTION_REGISTERS: u64 = 50000;

/// What the checker saw of an expression where it inferred it.
#[derive(Clone, Copy)]
pub(super) struct Seen {
    /// Its type, `ERROR` for a literal that has none yet
    pub ty: TyId,
    pub registers: u64,
    /// A number the compiler worked out: written as one constant
    pub folded: bool,
    /// A name of a def: the def's value, which is counted in its place
    pub def: Option<ExprId>,
}

/// What adds to the count, where, and what to say of it if the count goes
/// over there.
struct Use {
    at: u32,
    n: u64,
    shown: Shown,
}

enum Shown {
    Nothing,
    Variable(String, TyId),
    /// A value of so many registers, written out so many times: the spans
    /// it may have in the typed tree, the innermost last
    Value(Vec<Span>, TyId, u64),
}

/// What is counted: a function's body.
pub(super) enum Counted<'a> {
    Stmts(&'a [StmtId]),
    Expr(ExprId),
}

struct Counter<'c, 'a> {
    checker: &'c Checker<'a>,
    span: Span,
    /// The last expression of the function's own met: a def's value is
    /// counted where it is used
    site: u32,
    /// In a def's value, whose places are its own
    foreign: bool,
    uses: Vec<Use>,
    /// The ifs that give a value: its spans, and where it starts
    blocks: Vec<(Vec<Span>, TyId, u64, u32)>,
    exits: HashMap<StmtId, u64>,
    /// In a literal after `&`, which is laid out in memory: its constants
    /// are data, and only what is computed is stored by the function
    laid: u32,
}

impl<'a> Checker<'a> {
    /// Records what an expression was inferred to be.
    pub(super) fn saw(&mut self, id: ExprId, value: &Expr) {
        let (ty, registers) = match &value.ty {
            Ty::Is(ty) => (*ty, self.types().count(*ty)),
            Ty::Lit(_) => (TyId::ERROR, 1),
        };
        let number = |ty: &Ty, float: bool| match ty {
            Ty::Is(ty) => {
                if float {
                    self.types().is_float(*ty)
                } else {
                    self.types().is_int(*ty)
                }
            }
            Ty::Lit(set) => set.is_int() != float && set.len() == 1,
        };
        let folded = match (&value.kind, &value.ty) {
            (ExprKind::Const(Const::Int(_)), ty) => number(ty, false),
            (ExprKind::Const(Const::Float(_)), ty) => number(ty, true),
            (ExprKind::Const(Const::Bool(_)), _) => false,
            (_, Ty::Lit(set)) => set.len() == 1,
            _ => false,
        };
        // (a def's name is its value, written out where it is used)
        let def = match &self.ast.expr(id).kind {
            ast::ExprKind::Ident(name) if self.lookup_nested(&name.text).is_none() => {
                let named = match self.scoped(&name.text) {
                    Some((super::check::Named::Def(id), ..)) => Some(id),
                    Some(_) => None,
                    None => match self.visible_symbol(&name.text) {
                        Some(super::check::Symbol::Def(id)) => Some(id),
                        _ => None,
                    },
                };
                named.and_then(|id| self.def_exprs.get(id).copied())
            }
            _ => None,
        };
        if let Some(seen) = self.seen.get_mut(id.0 as usize) {
            *seen = Some(Seen { ty, registers, folded, def });
        }
    }

    /// Says where a function goes over what a wasm function holds, and
    /// which of its ifs give more than a wasm block does.
    pub(super) fn check_size(&mut self, owner: &str, span: Span, body: Counted<'a>, typed: &[Stmt], block_body: bool) {
        let has_errors = |checker: &Self| checker.diagnostics.iter().any(|d| d.span.start >= span.start && d.span.start < span.end);
        if has_errors(self) {
            return;
        }
        let mut counter = Counter {
            checker: self,
            span,
            site: span.start,
            foreign: false,
            uses: Vec::new(),
            blocks: Vec::new(),
            exits: HashMap::new(),
            laid: 0,
        };
        // Each register of its parameters and variables
        let captured: HashSet<u32> = self.cx.captures.iter().map(|c| c.local.0).collect();
        let loop_vars: HashMap<u32, u32> = self.cx.loop_vars.iter().rev().map(|(var, at)| (var.0, *at)).collect();
        for (i, local) in self.locals.iter().enumerate() {
            let named_result = local.result && !block_body;
            if local.temp || local.name.is_empty() || local.name == "_" || captured.contains(&(i as u32)) || named_result {
                continue;
            }
            let n = if local.ty == TyId::ERROR { 1 } else { self.types().count(local.ty) };
            let shown = if n > 1 { Shown::Variable(local.name.clone(), local.ty) } else { Shown::Nothing };
            // (a loop's variable is declared where its name is)
            let at = loop_vars.get(&(i as u32)).copied().unwrap_or(local.at);
            counter.uses.push(Use { at, n, shown });
        }
        match body {
            Counted::Stmts(stmts) => counter.statements(stmts, 1),
            Counted::Expr(e) => counter.value(e, 1, false, false),
        }
        let Counter { mut uses, blocks, .. } = counter;
        // A block's value, which a wasm block gives back
        let mut said = false;
        for (spans, ty, n, at) in blocks {
            let ty = final_type(typed, &spans).unwrap_or(ty);
            let n = if ty == TyId::ERROR { n } else { self.types().count(ty) };
            if n > MAX_REGISTERS {
                let shown = self.show(ty);
                self.error(
                    at,
                    format!(
                        "an if that gives {shown} gives {n} registers, more than the {MAX_REGISTERS} a wasm block gives back — let it give a pointer to the value instead"
                    ),
                );
                said = true;
            }
        }
        if said {
            return;
        }
        // Over the limit: said once, where it goes over
        uses.sort_by_key(|u| u.at);
        let mut total: u64 = 0;
        for u in uses {
            total = total.saturating_add(u.n);
            if total <= MAX_FUNCTION_REGISTERS {
                continue;
            }
            let shown = match u.shown {
                Shown::Nothing => None,
                Shown::Variable(name, ty) => Some(format!("{name}: {} is {}", self.show(ty), u.n)),
                Shown::Value(spans, ty, copies) => {
                    let ty = final_type(typed, &spans).unwrap_or(ty);
                    let times = if copies > 1 { format!(", written out {copies} times,") } else { String::new() };
                    Some(format!("{}{times} is {}", self.show(ty), u.n))
                }
            };
            let here = shown.map_or(String::new(), |shown| format!(" (here {shown})"));
            self.error(
                u.at,
                format!(
                    "{owner} needs more than {MAX_FUNCTION_REGISTERS} registers, the most a wasm function has{here} — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)"
                ),
            );
            return;
        }
    }

    /// What a function's body is, for the count.
    pub(super) fn counted(&self, body: &'a Body) -> Counted<'a> {
        match body {
            Body::Block(block) => Counted::Stmts(&self.ast.block(*block).stmts),
            Body::Arrow(value) => Counted::Expr(*value),
        }
    }
}

impl<'a> Counter<'_, 'a> {
    fn seen(&self, id: ExprId) -> Seen {
        self.checker.seen.get(id.0 as usize).copied().flatten().unwrap_or(Seen { ty: TyId::ERROR, registers: 1, folded: false, def: None })
    }

    /// `(x)` and `x: T` are `x`. Gives the spans passed, the outermost first.
    fn inner(&self, mut id: ExprId) -> (ExprId, Vec<Span>) {
        let ast = self.checker.ast;
        let mut spans = Vec::new();
        loop {
            let e = ast.expr(id);
            spans.push(e.span);
            match &e.kind {
                ast::ExprKind::Paren(inner) | ast::ExprKind::Annotation { expr: inner, .. } => id = *inner,
                _ => return (id, spans),
            }
        }
    }

    /// Whether an expression names a place of a variable: a part of one is
    /// read where it lies, and nothing of the whole is computed.
    fn is_place(&self, id: ExprId) -> bool {
        let ast = self.checker.ast;
        match &ast.expr(id).kind {
            ast::ExprKind::Paren(inner) | ast::ExprKind::Annotation { expr: inner, .. } => self.is_place(*inner),
            // (a def's name is its value)
            ast::ExprKind::Ident(_) => self.seen(id).def.is_none(),
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } | ast::ExprKind::Index { expr, .. } => {
                self.is_place(*expr)
            }
            _ => false,
        }
    }

    /// Whether a def's value names something, or lays out a literal: such
    /// a def stays its name where it is used.
    fn holds_name(&self, id: ExprId) -> bool {
        let ast = self.checker.ast;
        match &ast.expr(id).kind {
            ast::ExprKind::Ident(_) => match self.seen(id).def {
                Some(def) => self.holds_name(def),
                None => true,
            },
            ast::ExprKind::Int { .. } | ast::ExprKind::Float(_) | ast::ExprKind::Codepoint(_) | ast::ExprKind::Bool(_) => false,
            ast::ExprKind::Sizeof(_) => false,
            ast::ExprKind::Paren(a)
            | ast::ExprKind::Unary { operand: a, .. }
            | ast::ExprKind::Cast { expr: a, .. }
            | ast::ExprKind::Annotation { expr: a, .. }
            | ast::ExprKind::Field { expr: a, .. }
            | ast::ExprKind::TupleIndex { expr: a, .. } => self.holds_name(*a),
            ast::ExprKind::Binary { lhs, rhs, .. } | ast::ExprKind::Index { expr: lhs, index: rhs } => {
                self.holds_name(*lhs) || self.holds_name(*rhs)
            }
            ast::ExprKind::Tuple(args) => args.iter().any(|arg| arg.value.is_none_or(|value| self.holds_name(value))),
            _ => true,
        }
    }

    fn count(&mut self, spans: &[Span], seen: Seen, copies: u64) {
        let n = seen.registers.max(1);
        let own = n.saturating_mul(copies);
        let shown = if n > 1 || copies > 1 { Shown::Value(spans.to_vec(), seen.ty, copies) } else { Shown::Nothing };
        self.uses.push(Use { at: self.site, n: own, shown });
    }

    /// An expression, its code written out `n` times; `part` where only a
    /// part of it is used (what a field or an element is read of), and
    /// `held` where it is computed into the registers of a variable a
    /// `let` makes, which are counted there.
    fn value(&mut self, written: ExprId, n: u64, part: bool, held: bool) {
        let ast = self.checker.ast;
        let (id, spans) = self.inner(written);
        let e = ast.expr(id);
        let seen = self.seen(id);
        if !self.foreign && e.span.start >= self.span.start && e.span.start < self.span.end {
            self.site = e.span.start;
        }
        // A def's name is its value, put in at the name's place where it
        // is numbers alone: the value's own parts have their own places
        if let Some(def) = seen.def.filter(|&def| !self.holds_name(def)) {
            let foreign = std::mem::replace(&mut self.foreign, true);
            self.value(def, n, part, held);
            self.foreign = foreign;
            return;
        }
        let own = !held && !(part && self.is_place(id));
        match &e.kind {
            ast::ExprKind::Binary { lhs, rhs, .. } => {
                if own {
                    self.count(&spans, seen, n);
                }
                if seen.folded {
                    return;
                }
                self.value(*lhs, n, false, false);
                self.value(*rhs, n, false, false);
            }
            ast::ExprKind::Unary { op: ast::UnOp::Ref, operand }
                if matches!(
                    ast.expr(self.inner(*operand).0).kind,
                    ast::ExprKind::Tuple(_) | ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. }
                ) =>
            {
                if own {
                    self.count(&spans, seen, n);
                }
                self.laid += 1;
                self.value(*operand, n, false, false);
                self.laid -= 1;
            }
            ast::ExprKind::Unary { operand, .. } | ast::ExprKind::Cast { expr: operand, .. } => {
                if own && !(self.laid > 0 && seen.folded) {
                    self.count(&spans, seen, n);
                }
                if seen.folded {
                    return;
                }
                self.value(*operand, n, false, false);
            }
            ast::ExprKind::Call { callee, args } => {
                let callee = ast.expr(self.inner(*callee).0);
                let constructor = match &callee.kind {
                    ast::ExprKind::TypeName(name) | ast::ExprKind::Ident(name) => {
                        matches!(self.checker.lookup_symbol(&name.text), Some(super::check::Symbol::Type(_)))
                    }
                    _ => false,
                };
                // With names among the arguments a constructor is the tuple
                // of them
                if constructor && args.iter().any(|a| a.name.is_some()) {
                    self.arguments(args, n, held);
                    return;
                }
                if own {
                    self.count(&spans, seen, n);
                }
                // A method's receiver is its first argument
                if let ast::ExprKind::Field { expr, .. } = &callee.kind {
                    self.value(*expr, n, false, false);
                }
                self.arguments(args, n, false);
            }
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } => {
                if own {
                    self.count(&spans, seen, n);
                }
                // (the length of an array is its constant)
                if !seen.folded {
                    self.value(*expr, n, true, false);
                }
            }
            ast::ExprKind::Index { expr, index } => {
                if own {
                    self.count(&spans, seen, n);
                }
                self.value(*expr, n, true, false);
                self.value(*index, n, false, false);
            }
            // A literal is its elements
            ast::ExprKind::Tuple(args) => self.arguments(args, n, held),
            ast::ExprKind::Array(elements) => {
                for element in elements {
                    self.value(*element, n, false, held);
                }
            }
            ast::ExprKind::Repeat { value, count } => {
                let times = self.repeats(id, *count);
                self.value(*value, n.saturating_mul(times), false, held);
            }
            ast::ExprKind::If { branches, else_block } => {
                if own {
                    self.count(&spans, seen, n);
                }
                self.blocks.push((spans, seen.ty, seen.registers, e.span.start));
                for branch in branches {
                    if let Cond::Expr(cond) = &branch.cond {
                        self.value(*cond, n, false, false);
                    }
                    self.statements(&ast.block(branch.block).stmts, n);
                }
                if let Some(otherwise) = else_block {
                    self.statements(&ast.block(*otherwise).stmts, n);
                }
            }
            ast::ExprKind::Type(_) => {}
            // A name, a literal, sizeof
            _ => {
                let constant = seen.folded
                    || matches!(
                        e.kind,
                        ast::ExprKind::Int { .. }
                            | ast::ExprKind::Float(_)
                            | ast::ExprKind::Codepoint(_)
                            | ast::ExprKind::Bool(_)
                            | ast::ExprKind::Str(_)
                    );
                if own && !(self.laid > 0 && constant) {
                    self.count(&spans, seen, n);
                }
            }
        }
    }

    fn arguments(&mut self, args: &[ast::Arg], n: u64, held: bool) {
        for arg in args {
            match arg.value {
                Some(value) => self.value(value, n, false, held),
                // `x:` is the variable of that name
                None => {
                    if arg.span.start >= self.span.start && arg.span.start < self.span.end && !self.foreign {
                        self.site = arg.span.start;
                    }
                    if !held {
                        let ty = self.checker.shorthand.get(&arg.span.start).copied().unwrap_or(TyId::ERROR);
                        let registers = if ty == TyId::ERROR { 1 } else { self.checker.types().count(ty) };
                        self.count(&[arg.span], Seen { ty, registers, folded: false, def: None }, n);
                    }
                }
            }
        }
    }

    /// How many times `[v; count]` writes `v` out.
    fn repeats(&self, id: ExprId, count: ExprId) -> u64 {
        let seen = self.seen(id);
        let _ = count;
        match self.checker.types().kind(seen.ty) {
            TyKind::Array { len, .. } => *len as u64,
            _ => 1,
        }
    }

    /// How many `return`, `break` and `continue` are written in a statement.
    fn exits_in(&mut self, id: StmtId) -> u64 {
        if let Some(known) = self.exits.get(&id) {
            return *known;
        }
        let ast = self.checker.ast;
        let mut n: u64 = 0;
        match &ast.stmt(id).kind {
            StmtKind::Item(decl) => match &decl.kind {
                DeclKind::Func(f) => match &f.body {
                    Body::Block(block) => n += self.exits_of(&ast.block(*block).stmts),
                    Body::Arrow(value) => n += self.exits_in_expr(*value),
                },
                DeclKind::Test(test) => n += self.exits_of(&test.items),
                DeclKind::Def { value, .. } => n += self.exits_in_expr(*value),
                _ => {}
            },
            StmtKind::Let { value, .. } => {
                if let Some(value) = value {
                    n += self.exits_in_expr(*value);
                }
            }
            StmtKind::While { cond, body } => {
                let (Cond::Expr(cond) | Cond::Let { value: cond, .. }) = cond;
                n += self.exits_in_expr(*cond);
                n += self.exits_of(&ast.block(*body).stmts);
            }
            StmtKind::For { iter, body, .. } => {
                n += self.exits_in_expr(*iter);
                n += self.exits_of(&ast.block(*body).stmts);
            }
            StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => n += self.exits_of(&ast.block(*body).stmts),
            StmtKind::Return { value, when } => {
                n += 1;
                for e in value.iter().chain(when) {
                    n += self.exits_in_expr(*e);
                }
            }
            StmtKind::Break { when, .. } | StmtKind::Continue { when, .. } => {
                n += 1;
                if let Some(when) = when {
                    n += self.exits_in_expr(*when);
                }
            }
            StmtKind::Defer(e) | StmtKind::Assert(e) | StmtKind::Expr(e) => n += self.exits_in_expr(*e),
            StmtKind::PatternAssign { value, .. } => n += self.exits_in_expr(*value),
            StmtKind::Assign { target, value, .. } => {
                n += self.exits_in_expr(*target);
                n += self.exits_in_expr(*value);
            }
        }
        self.exits.insert(id, n);
        n
    }

    fn exits_of(&mut self, stmts: &[StmtId]) -> u64 {
        let mut n: u64 = 0;
        for &stmt in stmts {
            n = n.saturating_add(self.exits_in(stmt));
        }
        n
    }

    fn exits_in_expr(&mut self, id: ExprId) -> u64 {
        let ast = self.checker.ast;
        let mut n: u64 = 0;
        match &ast.expr(id).kind {
            ast::ExprKind::Paren(a)
            | ast::ExprKind::Deref(a)
            | ast::ExprKind::Unary { operand: a, .. }
            | ast::ExprKind::Cast { expr: a, .. }
            | ast::ExprKind::Annotation { expr: a, .. }
            | ast::ExprKind::Field { expr: a, .. }
            | ast::ExprKind::TupleIndex { expr: a, .. }
            | ast::ExprKind::Pun { expr: a, .. } => n += self.exits_in_expr(*a),
            ast::ExprKind::Tuple(args) => {
                for arg in args {
                    if let Some(value) = arg.value {
                        n += self.exits_in_expr(value);
                    }
                }
            }
            ast::ExprKind::Array(elements) => {
                for e in elements {
                    n += self.exits_in_expr(*e);
                }
            }
            ast::ExprKind::Repeat { value: a, count: b }
            | ast::ExprKind::Binary { lhs: a, rhs: b, .. }
            | ast::ExprKind::Index { expr: a, index: b } => {
                n += self.exits_in_expr(*a);
                n += self.exits_in_expr(*b);
            }
            ast::ExprKind::Call { callee, args } => {
                n += self.exits_in_expr(*callee);
                for arg in args {
                    if let Some(value) = arg.value {
                        n += self.exits_in_expr(value);
                    }
                }
            }
            ast::ExprKind::Range { expr: a, from, to } => {
                n += self.exits_in_expr(*a);
                for e in from.iter().chain(to) {
                    n += self.exits_in_expr(*e);
                }
            }
            ast::ExprKind::If { branches, else_block } => {
                for branch in branches {
                    let (Cond::Expr(cond) | Cond::Let { value: cond, .. }) = &branch.cond;
                    n += self.exits_in_expr(*cond);
                    n += self.exits_of(&ast.block(branch.block).stmts);
                }
                if let Some(otherwise) = else_block {
                    n += self.exits_of(&ast.block(*otherwise).stmts);
                }
            }
            _ => {}
        }
        n
    }

    /// Where a value is stored, the place is not computed: what picks it
    /// out of a variable is.
    fn target(&mut self, place: ExprId, n: u64) {
        let (inner, _) = self.inner(place);
        if matches!(self.checker.ast.expr(inner).kind, ast::ExprKind::Ident(_)) && inner == place {
            return;
        }
        self.value(place, n, true, false);
    }

    fn statements(&mut self, stmts: &[StmtId], n: u64) {
        let ast = self.checker.ast;
        // (a test in a test is a function of its own, and a def no statement)
        let stmts: Vec<StmtId> = stmts
            .iter()
            .copied()
            .filter(|&s| !matches!(&ast.stmt(s).kind, StmtKind::Item(d) if !matches!(d.kind, DeclKind::Func(_))))
            .collect();
        // The exits after each statement of the list
        let mut after: Option<Vec<u64>> = None;
        for (i, &stmt) in stmts.iter().enumerate() {
            match &ast.stmt(stmt).kind {
                StmtKind::Item(_) => {}
                StmtKind::Let { value, .. } => {
                    if let Some(value) = value {
                        self.value(*value, n, false, true);
                    }
                }
                StmtKind::PatternAssign { value, .. } => self.value(*value, n, false, false),
                StmtKind::Assign { target, value, .. } => {
                    self.target(*target, n);
                    self.value(*value, n, false, false);
                }
                StmtKind::Expr(e) | StmtKind::Assert(e) => self.value(*e, n, false, false),
                StmtKind::Return { value, when } => {
                    for e in value.iter().chain(when) {
                        self.value(*e, n, false, false);
                    }
                }
                StmtKind::Break { when, .. } | StmtKind::Continue { when, .. } => {
                    if let Some(when) = when {
                        self.value(*when, n, false, false);
                    }
                }
                StmtKind::While { cond, body } => {
                    if let Cond::Expr(cond) = cond {
                        self.value(*cond, n, false, false);
                    }
                    self.statements(&ast.block(*body).stmts, n);
                }
                StmtKind::For { iter, body, .. } => {
                    self.value(*iter, n, false, false);
                    self.statements(&ast.block(*body).stmts, n);
                }
                StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => self.statements(&ast.block(*body).stmts, n),
                StmtKind::Defer(e) => {
                    // Written at the end of the block and at each exit after it
                    if after.is_none() {
                        let mut counts = vec![0u64; stmts.len()];
                        for j in (0..stmts.len().saturating_sub(1)).rev() {
                            counts[j] = counts[j + 1].saturating_add(self.exits_in(stmts[j + 1]));
                        }
                        after = Some(counts);
                    }
                    let times = 1 + after.as_ref().map_or(0, |after| after[i]);
                    self.value(*e, n.saturating_mul(times), false, false);
                }
            }
        }
    }
}

/// The type a value has in the typed tree: of the innermost node that has
/// one of the spans.
fn final_type(body: &[Stmt], spans: &[Span]) -> Option<TyId> {
    let mut found: Option<TyId> = None;
    for stmt in body {
        find_in_stmt(stmt, spans, &mut found);
    }
    found.filter(|&ty| ty != TyId::ERROR)
}

fn find_in_block(block: &hir::Block, spans: &[Span], found: &mut Option<TyId>) {
    for stmt in &block.stmts {
        find_in_stmt(stmt, spans, found);
    }
    if let Some(value) = &block.value {
        find_in_expr(value, spans, found);
    }
}

fn find_in_stmt(stmt: &Stmt, spans: &[Span], found: &mut Option<TyId>) {
    let stmts = |body: &[Stmt], found: &mut Option<TyId>| {
        for stmt in body {
            find_in_stmt(stmt, spans, found);
        }
    };
    match stmt {
        Stmt::Set(_, e) | Stmt::Unpack(_, e) | Stmt::Expr(e) | Stmt::Defer(e) | Stmt::Assert { cond: e, .. } => {
            find_in_expr(e, spans, found)
        }
        Stmt::Store(place, value) => {
            find_in_expr(place, spans, found);
            find_in_expr(value, spans, found);
        }
        Stmt::If { branches, otherwise } => {
            for (cond, body) in branches {
                find_in_expr(cond, spans, found);
                stmts(body, found);
            }
            stmts(otherwise, found);
        }
        Stmt::While { cond, body } => {
            find_in_expr(cond, spans, found);
            stmts(body, found);
        }
        Stmt::Loop { body, .. } | Stmt::Do { body, .. } => stmts(body, found),
        Stmt::For { count: head, body, .. } | Stmt::Each { of: head, body, .. } => {
            find_in_expr(head, spans, found);
            stmts(body, found);
        }
        Stmt::Return { value, when } => {
            for e in value.iter().chain(when) {
                find_in_expr(e, spans, found);
            }
        }
        Stmt::Break { when, .. } | Stmt::Continue { when, .. } => {
            if let Some(when) = when {
                find_in_expr(when, spans, found);
            }
        }
    }
}

fn find_in_expr(e: &Expr, spans: &[Span], found: &mut Option<TyId>) {
    if spans.contains(&e.span) {
        // (the innermost is met last)
        if let Ty::Is(ty) = e.ty {
            // An implicit conversion has the span of what it converts
            if !matches!(e.kind, ExprKind::Convert(hir::Conversion::Widen, _)) || found.is_none() {
                *found = Some(ty);
            }
        }
    }
    match &e.kind {
        ExprKind::Neg(a) | ExprKind::Complement(a) | ExprKind::Not(a) | ExprKind::Convert(_, a) | ExprKind::Repeat(a, _) => {
            find_in_expr(a, spans, found)
        }
        ExprKind::Part { of, .. } => find_in_expr(of, spans, found),
        ExprKind::Binary(_, a, b)
        | ExprKind::ShrExact(a, b)
        | ExprKind::Compare(_, a, b)
        | ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::After(a, b) => {
            find_in_expr(a, spans, found);
            find_in_expr(b, spans, found);
        }
        ExprKind::Call(_, args) | ExprKind::Builtin(_, args) | ExprKind::Tuple { parts: args, .. } => {
            for arg in args {
                find_in_expr(arg, spans, found);
            }
        }
        ExprKind::If { branches, otherwise } => {
            for (cond, block) in branches {
                find_in_expr(cond, spans, found);
                find_in_block(block, spans, found);
            }
            if let Some(block) = otherwise {
                find_in_block(block, spans, found);
            }
        }
        ExprKind::At { address: a, .. } | ExprKind::Offset { base: a, .. } => find_in_expr(a, spans, found),
        ExprKind::Move { base, index, .. } => {
            find_in_expr(base, spans, found);
            find_in_expr(index, spans, found);
        }
        ExprKind::Checked { of, index, fallback, .. } => {
            find_in_expr(of, spans, found);
            find_in_expr(index, spans, found);
            find_in_expr(fallback, spans, found);
        }
        ExprKind::Range { of, start, end, .. } => {
            find_in_expr(of, spans, found);
            for bound in start.iter().chain(end.iter()) {
                find_in_expr(bound, spans, found);
            }
        }
        ExprKind::Cell { stores, .. } => {
            for (_, value) in stores {
                find_in_expr(value, spans, found);
            }
        }
        ExprKind::Error
        | ExprKind::Size(_)
        | ExprKind::Const(_)
        | ExprKind::Local(_)
        | ExprKind::Global(_)
        | ExprKind::Data(_)
        | ExprKind::Stored => {}
    }
}
