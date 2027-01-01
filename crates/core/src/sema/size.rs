//! How large a function is (reference 9.6). A function is one wasm function,
//! and an engine takes one of at most 50000 locals. What a function holds
//! and computes is counted in registers, the wasm values a value is laid
//! out in: each register of its parameters and variables, and each register
//! of each value its code computes, as often as the code is written out (a
//! fill `[x; N]` writes `x` N times, a deferred call is written at each
//! exit). A value an `if` gives is a wasm block's results, at most 1000.
//!
//! The count is over the syntax, as the reference words it, with two
//! things the syntax does not say: what the checker saw of each expression
//! where it inferred it (`Seen`: how many registers its value is, and
//! whether it was a number with no type yet), and what the typed tree has
//! where the expression stands (`Finals`: the type the value has in the
//! end, and whether it is one constant there). An expression is one number,
//! with nothing in it to count, where both say so: it had no type of its
//! own and the typed tree has a constant in its place. What was a number
//! by its type alone (a part of a literal, which still computes the
//! literal) is counted as what it is written as. The typed tree is walked
//! once for a function, whatever is asked of it.
//! Nothing is said of a function that has errors already.

use std::collections::{HashMap, HashSet};

use super::check::Checker;
use super::hir::{self, Expr, ExprKind, Stmt, Ty};
use super::types::{TyId, TyKind};
use super::values::MAX_REGISTERS;
use crate::span::Span;
use crate::syntax::ast::{self, Body, Cond, DeclKind, ExprId, StmtId, StmtKind};

/// The most registers a function has.
pub(super) const MAX_FUNCTION_REGISTERS: u64 = 50000;

/// What the checker saw of an expression where it inferred it.
#[derive(Clone, Copy)]
pub(super) struct Seen {
    /// Its type; for a number with no type yet, the one it has where
    /// nothing gives it another
    pub ty: TyId,
    pub registers: u64,
    /// A number with no type yet, of one value
    pub literal: bool,
    /// A name of a def: the def's value, which is counted in its place
    pub def: Option<ExprId>,
    /// A number that has its type written on it: `0:u8`
    pub typed: bool,
}

/// What adds to the count, where, and what to say of it if the count goes
/// over there.
struct Use {
    at: u32,
    n: u64,
    shown: Shown,
    /// It holds an enum, which is held whole in registers wherever its
    /// value is used
    enums: bool,
}

enum Shown {
    Nothing,
    Variable(String, TyId),
    /// A value of so many registers, written out so many times: the spans
    /// it may have in the typed tree, the innermost last, and in a def's
    /// value those of the name it stands for
    /// (and what was seen of it: its type, and whether it is a number
    /// written with none)
    Value(Vec<Span>, Vec<Span>, TyId, u64, bool),
}

/// What the typed tree has at each span: the type the value has in the
/// end (none for a number that still has no type), and whether it is one
/// constant.
struct Finals {
    at: HashMap<Span, (Option<TyId>, bool)>,
}

impl Finals {
    /// Of the innermost of the spans the tree has.
    fn at(&self, spans: &[Span]) -> Option<(Option<TyId>, bool)> {
        spans.iter().rev().find_map(|span| self.at.get(span).copied())
    }

    fn ty(&self, spans: &[Span]) -> Option<TyId> {
        self.at(spans).and_then(|(ty, _)| ty).filter(|&ty| !ty.is_error())
    }

    /// Whether nothing runs where an expression of these spans stands: the
    /// tree has one constant there, or nothing, as what is around it is
    /// one.
    fn idle(&self, spans: &[Span]) -> bool {
        self.at(spans).is_none_or(|(_, constant)| constant)
    }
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
    /// There: the spans of the name the value stands for
    standing: Vec<Span>,
    /// The type a number with no type meets, where it is an operand: the
    /// type of the operation
    meets: Option<TyId>,
    finals: &'c Finals,
    uses: Vec<Use>,
    /// The ifs and the `??` that give a value: what it is, its spans, and
    /// where it starts
    blocks: Vec<(&'static str, Vec<Span>, TyId, u64, u32)>,
    exits: HashMap<StmtId, u64>,
}

impl<'a> Checker<'a> {
    /// Records what an expression was inferred to be.
    pub(super) fn saw(&mut self, id: ExprId, value: &Expr) {
        self.saw_type(id, &value.ty)
    }

    /// Records the type an expression was inferred to have.
    pub(super) fn saw_type(&mut self, id: ExprId, ty: &Ty) {
        let (ty, registers, literal) = match ty {
            Ty::Is(ty) => (*ty, self.types().count(*ty), false),
            Ty::Lit(set) => (if set.is_int() { TyId::I32 } else { TyId::F64 }, 1, set.len() == 1),
        };
        // (a def's name is its value, written out where it is used)
        let def = match &self.ast.expr(id).kind {
            ast::ExprKind::Ident(name) if self.lookup_nested(&name.text).is_none() => {
                let named = match self.scoped(&name.text) {
                    Some((super::check::Named::Own(super::check::Symbol::Def(id)), ..)) => Some(id),
                    Some(_) => None,
                    None => match self.visible_symbol(&name.text) {
                        Some(super::check::Symbol::Def(id)) => Some(id),
                        _ => None,
                    },
                };
                // (one that has a value: what is refused is written out nowhere)
                let valued = named.filter(|&id| matches!(self.defs[id].state, super::check::DefState::Done(Some(_))));
                valued.and_then(|id| self.def_exprs.get(id).copied())
            }
            _ => None,
        };
        self.notes.see(id, Seen { ty, registers, literal, def, typed: false });
    }

    /// Says where a function goes over what a wasm function holds, and
    /// which of its ifs give more than a wasm block does.
    pub(super) fn check_size(&mut self, owner: &str, span: Span, body: Counted<'a>, typed: &[Stmt], block_body: bool) {
        let has_errors = |checker: &Self| checker.diagnostics.iter().any(|d| d.span.start >= span.start && d.span.start < span.end);
        // (a literal in memory with more stores than a function computes,
        // which were not written out: the count below says so)
        let unstored = std::mem::take(&mut self.unstored);
        // (nor is a body counted that takes in too much, which is said once
        // every body is checked: the count walks what is put in)
        if has_errors(self) || self.cx.takes.least > super::check::MAX_TAKEN_IN {
            return;
        }
        self.count_size(owner, span, body, typed, block_body);
        if let (Some(&at), false) = (unstored.first(), has_errors(self)) {
            self.unsupported(at, "this literal in memory");
        }
    }

    fn count_size(&mut self, owner: &str, span: Span, body: Counted<'a>, typed: &[Stmt], block_body: bool) {
        // (the typed tree is looked at once: each question after is a lookup)
        let finals = finals_of(typed);
        let mut counter = Counter {
            checker: self,
            span,
            site: span.start,
            foreign: false,
            standing: Vec::new(),
            meets: None,
            finals: &finals,
            uses: Vec::new(),
            blocks: Vec::new(),
            exits: HashMap::new(),
        };
        // Each register of its parameters and variables
        let captured: HashSet<u32> = self.cx.captures.iter().map(|c| c.local.0).collect();
        let loop_vars: HashMap<u32, u32> = self.cx.loop_vars.iter().rev().map(|(var, at)| (var.0, *at)).collect();
        for (i, local) in self.locals.iter().enumerate() {
            let named_result = local.result && !block_body;
            if local.temp || local.name.is_empty() || local.name == "_" || captured.contains(&(i as u32)) || named_result {
                continue;
            }
            let n = if local.ty.is_error() { 1 } else { self.types().count(local.ty) };
            let shown = if n > 1 { Shown::Variable(local.name.clone(), local.ty) } else { Shown::Nothing };
            // (a loop's variable is declared where its name is)
            let at = loop_vars.get(&(i as u32)).copied().unwrap_or(local.at);
            counter.uses.push(Use { at, n, shown, enums: self.types().holds_enum(local.ty) });
        }
        match body {
            Counted::Stmts(stmts) => counter.statements(stmts, 1),
            Counted::Expr(e) => counter.value(e, 1, false, false),
        }
        let Counter { mut uses, blocks, .. } = counter;
        // A block's value, which a wasm block gives back
        let mut said = false;
        for (what, spans, ty, n, at) in blocks {
            // (a `??` gives an element of memory, whose type it had at once:
            // where a part of it is read, the tree has its address)
            let ty = if what == "a ??" && !ty.is_error() { ty } else { finals.ty(&spans).unwrap_or(ty) };
            let n = if ty.is_error() { n } else { self.types().count(ty) };
            if n > MAX_REGISTERS {
                let shown = self.show(ty);
                self.error(
                    at,
                    format!(
                        "{what} that gives {shown} gives {n} registers, more than the {MAX_REGISTERS} a wasm block gives back — let it give a pointer to the value instead"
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
                Shown::Value(spans, standing, seen, copies, untyped) => {
                    let laid = || spans.iter().rev().find_map(|span| self.noted(|notes| notes.laid_types.get(span).copied()));
                    let last = finals.ty(&spans).or_else(|| finals.ty(&standing)).or_else(laid).unwrap_or(seen);
                    // (a constant is of the type it was written with, and
                    // a number with none of the type the literal it is an
                    // element of gave it: a set around them that agrees on
                    // a wider range gives them no other name)
                    let constant = finals.at(&spans).is_some_and(|(_, constant)| constant);
                    let own = match (untyped, constant) {
                        (true, _) => spans.iter().rev().find_map(|span| self.noted(|notes| notes.met_first.get(span).copied())),
                        (false, true) => Some(seen),
                        (false, false) => None,
                    };
                    let ty = own.filter(|&own| self.types().base(own) == self.types().base(last)).unwrap_or(last);
                    let times = if copies > 1 { format!(", written out {copies} times,") } else { String::new() };
                    Some(format!("{}{times} is {}", self.show(ty), u.n))
                }
            };
            let here = shown.map_or(String::new(), |shown| format!(" (here {shown})"));
            let fix = if u.enums {
                "an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)"
            } else {
                "keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)"
            };
            self.error(
                u.at,
                format!("{owner} needs more than {MAX_FUNCTION_REGISTERS} registers, the most a wasm function has{here} — {fix}"),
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
        self.checker.notes.seen(id).unwrap_or(Seen { ty: TyId::ERROR, registers: 1, literal: false, def: None, typed: false })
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
            // (what a pointer points to lies in memory)
            ast::ExprKind::Deref(_) => true,
            // A part of what lies in memory is read where it lies, however
            // its address is computed
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } | ast::ExprKind::Index { expr, .. } => {
                let of = self.seen(self.inner(*expr).0).ty;
                self.checker.types().is_pointer(of) || self.is_place(*expr)
            }
            _ => false,
        }
    }

    /// Whether an array literal was given where an address or a slice is
    /// wanted, and laid out in memory.
    fn laid_out(&self, id: ExprId) -> bool {
        let types = self.checker.types();
        let ty = self.seen(id).ty;
        types.is_pointer(ty) || matches!(types.kind(ty), TyKind::Slice { .. })
    }

    /// An element of a literal laid out in memory: a constant one is data,
    /// and only one known where the program runs is stored, by code.
    fn in_memory(&mut self, written: ExprId, n: u64) {
        let ast = self.checker.ast;
        let (id, spans) = self.inner(written);
        let e = ast.expr(id);
        let literal = matches!(
            e.kind,
            ast::ExprKind::Int { .. }
                | ast::ExprKind::Float(_)
                | ast::ExprKind::Codepoint(_)
                | ast::ExprKind::Bool(_)
                | ast::ExprKind::Str(_)
        );
        // (or a constant of a type, which is bytes of the data as well)
        if literal || self.one(id, &spans) || self.checker.noted(|notes| notes.laid_types.get(&e.span).copied()).is_some() {
            return;
        }
        match &e.kind {
            ast::ExprKind::Array(elements) => {
                for element in elements {
                    self.in_memory(*element, n);
                }
            }
            ast::ExprKind::Repeat { value, count } => {
                let times = self.repeats(id, *count);
                self.in_memory(*value, n.saturating_mul(times));
            }
            ast::ExprKind::Tuple(args) => self.fields_in_memory(args, n),
            // (a constructor with names is the tuple of them)
            ast::ExprKind::Call { callee, args }
                if args.iter().any(|a| a.name.is_some()) && self.checker.constructs(self.inner(*callee).0) =>
            {
                self.fields_in_memory(args, n)
            }
            _ => self.value(id, n, false, false),
        }
    }

    fn fields_in_memory(&mut self, args: &[ast::Arg], n: u64) {
        for arg in args {
            match arg.value {
                Some(value) => self.in_memory(value, n),
                // (the name of a constant is data too)
                None => {
                    let runs = self.checker.noted(|notes| notes.shorthand.get(&arg.span.start).copied()).is_some();
                    let spans = [Some(arg.span), arg.name.as_ref().map(|name| name.span)];
                    let data = self.checker.noted(|notes| spans.iter().flatten().find_map(|span| notes.laid_types.get(span).copied()));
                    if runs && data.is_none() {
                        self.shorthand(arg, n, false);
                    }
                }
            }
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
        let shown = if n > 1 || copies > 1 {
            Shown::Value(spans.to_vec(), self.standing.clone(), seen.ty, copies, seen.literal && !seen.typed)
        } else {
            Shown::Nothing
        };
        let enums = !seen.ty.is_error() && self.checker.types().holds_enum(seen.ty);
        self.uses.push(Use { at: self.site, n: own, shown, enums });
    }

    /// Whether an expression is one number, with nothing in it that runs:
    /// it had no type of its own, and the typed tree has a constant where
    /// it stands, or nothing.
    fn one(&self, id: ExprId, spans: &[Span]) -> bool {
        self.seen(id).literal && self.finals.idle(spans)
    }

    /// The operands of an operation, which a number with no type among
    /// them meets the type of.
    fn operands(&mut self, operands: &[ExprId], ty: TyId, n: u64) {
        let number = self.checker.types().is_number(ty);
        for &operand in operands {
            self.meets = number.then_some(ty);
            self.value(operand, n, false, false);
        }
    }

    /// An expression, its code written out `n` times; `part` where only a
    /// part of it is used (what a field or an element is read of), and
    /// `held` where it is computed into the registers of a variable a
    /// `let` makes, which are counted there.
    fn value(&mut self, written: ExprId, n: u64, part: bool, held: bool) {
        let ast = self.checker.ast;
        let (id, spans) = self.inner(written);
        let e = ast.expr(id);
        // (what is written around it may say its type: `0:u8`)
        let outer = self.seen(written);
        let mut seen = Seen { ty: outer.ty, ..self.seen(id) };
        seen.typed = seen.literal && !outer.literal;
        let one = self.one(id, &spans);
        let here = self.finals.ty(&spans).unwrap_or(seen.ty);
        // (a number with no type is shown as the type it meets, which is
        // said of this expression alone)
        let meets = self.meets.take();
        if let (true, Some(ty)) = (seen.literal, meets) {
            seen.ty = ty;
        }
        // A def's name is its value, put in at the name's place where it
        // is numbers alone: the value's own parts have their own places
        let def = seen.def.filter(|&def| !one && !self.holds_name(def));
        // (a name that stands for a value with a type is no place of the
        // function's: what is counted there is counted where the last
        // expression before it is)
        if !self.foreign && def.is_none() && e.span.start >= self.span.start && e.span.start < self.span.end {
            self.site = e.span.start;
        }
        if let Some(def) = def {
            let foreign = std::mem::replace(&mut self.foreign, true);
            let standing = (!foreign).then(|| std::mem::replace(&mut self.standing, spans));
            self.meets = meets;
            self.value(def, n, part, held);
            self.foreign = foreign;
            if let Some(standing) = standing {
                self.standing = standing;
            }
            return;
        }
        let own = !held && !(part && self.is_place(id));
        match &e.kind {
            ast::ExprKind::Binary { op, lhs, rhs } => {
                if own {
                    self.count(&spans, seen, n);
                }
                if matches!(op, ast::BinOp::Coalesce) {
                    self.blocks.push(("a ??", spans.clone(), seen.ty, seen.registers, e.span.start));
                }
                if one {
                    return;
                }
                self.operands(&[*lhs, *rhs], here, n);
            }
            // An array after `&` is laid out in memory: it is its address,
            // and of its elements only what is computed is stored
            ast::ExprKind::Unary { op: ast::UnOp::Ref, operand }
                if matches!(ast.expr(self.inner(*operand).0).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. }) =>
            {
                if own {
                    self.count(&spans, seen, n);
                }
                let (literal, literal_spans) = self.inner(*operand);
                self.count(&literal_spans, Seen { ty: seen.ty, registers: 1, literal: false, def: None, typed: false }, n);
                self.in_memory(literal, n);
            }
            // What `&` takes the address of is not computed
            ast::ExprKind::Unary { op: ast::UnOp::Ref, operand } => {
                if own {
                    self.count(&spans, seen, n);
                }
                self.value(*operand, n, true, false);
            }
            ast::ExprKind::Deref(operand) => {
                if own {
                    self.count(&spans, seen, n);
                }
                self.value(*operand, n, true, false);
            }
            ast::ExprKind::Range { expr, from, to } => {
                if own {
                    self.count(&spans, seen, n);
                }
                self.value(*expr, n, true, false);
                for bound in from.iter().chain(to) {
                    self.value(*bound, n, false, false);
                }
            }
            ast::ExprKind::Unary { operand, .. } => {
                if own {
                    self.count(&spans, seen, n);
                }
                if one {
                    return;
                }
                self.operands(&[*operand], here, n);
            }
            ast::ExprKind::Cast { expr: operand, .. } => {
                if own {
                    self.count(&spans, seen, n);
                }
                // (a number with no type that is cast is that number, of
                // the type: one constant where the cast stands)
                if self.seen(*operand).literal && self.finals.idle(&spans) {
                    return;
                }
                self.value(*operand, n, false, false);
            }
            ast::ExprKind::Call { callee, args } => {
                let called = self.inner(*callee).0;
                let callee = ast.expr(called);
                let constructor = self.checker.constructs(called);
                // With names among the arguments a constructor is the tuple
                // of them
                if constructor && args.iter().any(|a| a.name.is_some()) {
                    self.arguments(args, n, held, None);
                    return;
                }
                if own {
                    self.count(&spans, seen, n);
                }
                // A method's receiver is its first argument
                if let ast::ExprKind::Field { expr, .. } = &callee.kind {
                    self.value(*expr, n, false, false);
                }
                let number = self.checker.types().is_number(here);
                self.arguments(args, n, false, number.then_some(here));
            }
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } => {
                if own {
                    self.count(&spans, seen, n);
                }
                // What it is read of is counted, as the reference has it,
                // but for a variable or a part of one: `[0:u8; 9].len` is
                // the fill and then its length. (A part of a literal of
                // numbers alone is that number, with or without a type:
                // the tree has the constant in its place.)
                let constant = self.finals.at(&spans).is_some_and(|(_, constant)| constant);
                // (the length of a fill of a constant is a constant, which
                // what is computed with it folds: the tree then has
                // nothing where the length stands)
                let folded = matches!(&e.kind, ast::ExprKind::Field { name, .. } if name.text == "len") && self.finals.idle(&spans);
                if !one && !constant && !folded && self.checker.noted(|notes| notes.measured.get(&id).copied()).is_none() {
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
            ast::ExprKind::Tuple(args) => self.arguments(args, n, held, None),
            // (one given to an address is laid out in memory)
            ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } if self.laid_out(id) => {
                if own {
                    self.count(&spans, seen, n);
                }
                self.in_memory(id, n);
            }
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
                let binds = matches!(branches.first(), Some(ast::IfBranch { cond: Cond::Let { .. }, .. }));
                let what = if binds { "an if let" } else { "an if" };
                self.blocks.push((what, spans, seen.ty, seen.registers, e.span.start));
                for branch in branches {
                    // (the value an `if let` takes apart is a value as any other)
                    let (Cond::Expr(cond) | Cond::Let { value: cond, .. }) = &branch.cond;
                    self.value(*cond, n, false, false);
                    self.statements(&ast.block(branch.block).stmts, n);
                }
                if let Some(otherwise) = else_block {
                    self.statements(&ast.block(*otherwise).stmts, n);
                }
            }
            ast::ExprKind::Type(_) => {}
            // A name, a literal, sizeof
            _ => {
                if own {
                    self.count(&spans, seen, n);
                }
            }
        }
    }

    /// `meets`: the type a number with no type among them meets.
    fn arguments(&mut self, args: &[ast::Arg], n: u64, held: bool, meets: Option<TyId>) {
        for arg in args {
            match arg.value {
                // (a type and a function that a generic is given are no values)
                Some(value) if self.checker.notes.seen(value).is_none() && self.checker.names_no_value(value) => {}
                Some(value) => {
                    self.meets = meets;
                    self.value(value, n, false, held)
                }
                None => self.shorthand(arg, n, held),
            }
        }
    }

    /// `x:` is the variable of that name.
    fn shorthand(&mut self, arg: &ast::Arg, n: u64, held: bool) {
        if arg.span.start >= self.span.start && arg.span.start < self.span.end && !self.foreign {
            self.site = arg.span.start;
        }
        if !held {
            let ty = self.checker.noted(|notes| notes.shorthand.get(&arg.span.start).copied()).unwrap_or(TyId::ERROR);
            let registers = if ty.is_error() { 1 } else { self.checker.types().count(ty) };
            self.count(&[arg.span], Seen { ty, registers, literal: false, def: None, typed: false }, n);
        }
    }

    /// How many times `[v; count]` writes `v` out.
    fn repeats(&self, id: ExprId, count: ExprId) -> u64 {
        if let Some(times) = self.checker.noted(|notes| notes.repeat_times.get(&count).cloned()) {
            return times.laid();
        }
        match self.checker.types().kind(self.seen(id).ty) {
            TyKind::Array { len, .. } => len.laid(),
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
                    // What is written to memory as bytes is never held in
                    // registers: a fill of one byte is nothing computed,
                    // and of a copy only what finds its source is
                    match self.checker.notes.body.stores.get(value) {
                        Some(super::check::Stored::Fill) => {}
                        Some(super::check::Stored::Bytes) => self.value(*value, n, true, false),
                        None => self.value(*value, n, false, false),
                    }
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
                    let (Cond::Expr(cond) | Cond::Let { value: cond, .. }) = cond;
                    self.value(*cond, n, false, false);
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

/// What a typed body has at each span. Of two nodes of one span the one
/// met last is kept, which is the inner one; an implicit conversion has
/// the span of what it converts, and says nothing of it that is known
/// already.
fn finals_of(body: &[Stmt]) -> Finals {
    let mut finals = Finals { at: HashMap::new() };
    for stmt in body {
        find_in_stmt(stmt, &mut finals);
    }
    finals
}

fn find_in_block(block: &hir::Block, finals: &mut Finals) {
    for stmt in &block.stmts {
        find_in_stmt(stmt, finals);
    }
    if let Some(value) = &block.value {
        find_in_expr(value, finals);
    }
}

fn find_in_stmt(stmt: &Stmt, finals: &mut Finals) {
    let stmts = |body: &[Stmt], finals: &mut Finals| {
        for stmt in body {
            find_in_stmt(stmt, finals);
        }
    };
    match stmt {
        Stmt::Set(_, e) | Stmt::Let(_, e) | Stmt::Unpack(_, e) | Stmt::Expr(e) | Stmt::Defer(e) | Stmt::Assert { cond: e, .. } => {
            find_in_expr(e, finals)
        }
        Stmt::Store(place, value) => {
            find_in_expr(place, finals);
            find_in_expr(value, finals);
        }
        Stmt::Bulk(bulk) => {
            find_in_expr(&bulk.to, finals);
            find_in_expr(&bulk.value, finals);
        }
        Stmt::If { branches, otherwise } => {
            for (cond, body) in branches {
                find_in_expr(cond, finals);
                stmts(body, finals);
            }
            stmts(otherwise, finals);
        }
        Stmt::While { cond, body } => {
            find_in_expr(cond, finals);
            stmts(body, finals);
        }
        Stmt::Loop { body, .. } | Stmt::Do { body, .. } => stmts(body, finals),
        Stmt::For { count: head, body, .. } | Stmt::Each { of: head, body, .. } => {
            find_in_expr(head, finals);
            stmts(body, finals);
        }
        Stmt::Return { value, when } => {
            for e in value.iter().chain(when) {
                find_in_expr(e, finals);
            }
        }
        Stmt::Break { when, .. } | Stmt::Continue { when, .. } => {
            if let Some(when) = when {
                find_in_expr(when, finals);
            }
        }
        // (the test of a branch that is taken with none is not written)
        Stmt::Known(_) | Stmt::Unreachable | Stmt::NoVariant => {}
    }
}

fn find_in_expr(e: &Expr, finals: &mut Finals) {
    let implicit = matches!(e.kind, ExprKind::Convert(hir::Conversion::Widen, _));
    let own = |finals: &mut Finals| {
        let ty = match e.ty {
            Ty::Is(ty) => Some(ty),
            Ty::Lit(_) => None,
        };
        finals.at.insert(e.span, (ty, matches!(e.kind, ExprKind::Const(_))));
    };
    if !implicit || !finals.at.contains_key(&e.span) {
        own(finals);
    }
    match &e.kind {
        ExprKind::Neg(a) | ExprKind::Complement(a) | ExprKind::Not(a) | ExprKind::Convert(_, a) | ExprKind::Repeat(a, ..) => {
            find_in_expr(a, finals)
        }
        ExprKind::Part { of, .. }
        | ExprKind::Known { of, .. }
        | ExprKind::Promised { value: of, .. }
        | ExprKind::Tag(of)
        | ExprKind::Payload { of, .. } => find_in_expr(of, finals),
        ExprKind::Held { value, then, .. } => {
            find_in_expr(value, finals);
            find_in_expr(then, finals);
        }
        ExprKind::Binary(_, a, b)
        | ExprKind::ShrExact(a, b)
        | ExprKind::Compare(_, a, b)
        | ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::After(a, b) => {
            find_in_expr(a, finals);
            find_in_expr(b, finals);
        }
        ExprKind::Call(_, args)
        | ExprKind::Builtin(_, args)
        | ExprKind::Tuple { parts: args, .. }
        | ExprKind::Variant { parts: args, .. } => {
            for arg in args {
                find_in_expr(arg, finals);
            }
        }
        ExprKind::If { branches, otherwise, .. } => {
            for (cond, block) in branches {
                find_in_expr(cond, finals);
                find_in_block(block, finals);
            }
            if let Some(block) = otherwise {
                find_in_block(block, finals);
            }
        }
        ExprKind::At { address: a, .. } | ExprKind::Offset { base: a, .. } | ExprKind::View { of: a, .. } => find_in_expr(a, finals),
        ExprKind::Move { base, index, .. } => {
            find_in_expr(base, finals);
            find_in_expr(index, finals);
        }
        ExprKind::Element { of: a, index: b, .. } | ExprKind::Coalesce { of: a, fallback: b, .. } => {
            find_in_expr(a, finals);
            find_in_expr(b, finals);
        }
        ExprKind::IsNone { of, .. } | ExprKind::Bind { value: of, .. } => find_in_expr(of, finals),
        ExprKind::Range { of, start, end, .. } => {
            find_in_expr(of, finals);
            for bound in start.iter().chain(end.iter()) {
                find_in_expr(bound, finals);
            }
        }
        ExprKind::Cell { stores, .. } => {
            for (_, value) in stores {
                find_in_expr(value, finals);
            }
        }
        ExprKind::Error
        | ExprKind::AtFloat
        | ExprKind::Size(_)
        | ExprKind::Const(_)
        | ExprKind::Local(..)
        | ExprKind::Global(..)
        | ExprKind::Data(_)
        | ExprKind::None
        | ExprKind::Stored(_) => {}
    }
    // What is read of memory is what is written there: the address it is
    // read at is computed where the same expression stands, and is not it
    if matches!(e.kind, ExprKind::At { .. } | ExprKind::Element { .. } | ExprKind::Coalesce { .. } | ExprKind::Range { .. }) {
        own(finals);
    }
}
