//! Arithmetic that is widened too late (reference 2.10): it is computed in
//! the type of its operands and widened after it, so `a * a` of a `u8` that
//! is given to a `u32` has lost what the `u32` had room for.

use super::amount::Ends;
use super::check::Checker;
use super::consts::Const;
use super::expr::ungrouped_span;
use super::hir::{self, part_of, Conversion, Expr, ExprKind, Stmt, Ty};
use super::types::TyId;
use crate::diag::{Diagnostic, Fix};
use crate::span::Span;
use crate::syntax::ast::{self, BinOp};
use crate::syntax::lexer::without_comments;
use num_bigint::BigInt;
use num_traits::ToPrimitive;

/// The least and the most that a value may be. (What is past them is past
/// every type, and stays so.)
type Bounds = (i128, i128);

fn within((least, most): Bounds, own: Bounds) -> Bounds {
    (least.max(own.0), most.min(own.1))
}

impl Checker<'_> {
    /// The expressions that give a value, through the branches of an `if` and
    /// the parts of a literal. (Where a type is written on the whole, or
    /// anything else gives it, or a part beside this one in an array, the
    /// part has that type.)
    fn producers<'e>(&self, e: &'e Expr, out: &mut Vec<&'e Expr>) {
        match &e.kind {
            _ if self.type_written(e) => out.push(e),
            ExprKind::If { branches, otherwise, .. } => {
                let blocks = branches.iter().map(|(_, block)| block).chain(otherwise);
                blocks.filter_map(|block| block.value.as_ref()).for_each(|value| self.producers(value, out));
            }
            ExprKind::Held { then, .. } => self.producers(then, out),
            // (a literal that no place converts any more: `closed`)
            ExprKind::Convert(Conversion::Widen, of) if of.ty == e.ty => self.producers(of, out),
            ExprKind::Part { of, index } => {
                let mut whole = Vec::new();
                self.producers(of, &mut whole);
                let literal = |of: &&Expr| matches!(of.kind, ExprKind::Tuple { .. } | ExprKind::Repeat(..)) && !self.type_written(of);
                if !whole.iter().all(literal) {
                    return out.push(e);
                }
                for of in whole {
                    match &of.kind {
                        ExprKind::Tuple { parts, .. } if self.types().is_array(of.ty()) => {
                            parts.iter().for_each(|part| self.producers(part, out));
                        }
                        ExprKind::Tuple { parts, order, .. } => self.producers(&parts[part_of(order, *index as usize)], out),
                        ExprKind::Repeat(value, ..) => self.producers(value, out),
                        _ => unreachable!("it is a literal"),
                    }
                }
            }
            _ => out.push(e),
        }
    }

    /// Warns of each value of a body that may have wrapped before it is
    /// widened. A generic is asked where it is declared, and its instances
    /// say nothing more.
    pub(super) fn widened_late(&mut self, body: &[Stmt]) {
        if self.instance_checked().is_some() {
            return;
        }
        let mut late = Vec::new();
        hir::each_expr(body, &mut |e| {
            let ExprKind::Convert(Conversion::Widen, value) = &e.kind else { return };
            let (&Ty::Is(to), &Ty::Is(from)) = (&e.ty, &value.ty) else { return };
            // (a cast that is written, `(a * a) as u32`, is meant)
            if self.conversion_word(value.span, e.span).is_some() {
                return;
            }
            let (from, to) = (self.types().base(from), self.types().base(to));
            let mut made = Vec::new();
            self.producers(value, &mut made);
            for value in made.into_iter().filter(|value| self.loses(value, from, to)) {
                late.push(self.late(value, from, to));
            }
        });
        // (what is inside another comes first)
        self.diagnostics.extend(late.into_iter().rev());
    }

    /// Whether arithmetic may give a number that its type has no room for,
    /// and the wider one has. (A difference below 0 fits no wider unsigned
    /// type.)
    fn loses(&self, e: &Expr, from: TyId, to: TyId) -> bool {
        let (Some(own), Some(wide)) = (self.types().int_range(from), self.types().int_range(to)) else { return false };
        if wide.1 <= own.1 || !self.computed(e, from) {
            return false;
        }
        let (least, most) = self.exact(e, own, from, to);
        most > own.1 || least < own.0 && wide.0 < own.0
    }

    /// Whether it is arithmetic that can leave its type, done in the type
    /// `from` where the program runs, with no type written on it.
    fn computed(&self, e: &Expr, from: TyId) -> bool {
        matches!(e.kind, ExprKind::Neg(_) | ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Shl, ..))
            && matches!(e.ty, Ty::Is(ty) if self.types().same(self.types().base(ty), from))
            && !self.type_written(e)
    }

    /// Whether a type is written on a value: by a cast, as in `(x: T)`, by
    /// calling it or by a view.
    pub(super) fn type_written(&self, e: &Expr) -> bool {
        self.watched.typed.contains(&ungrouped_span(self.source, e.span))
    }

    /// The values of the branches of an `if`, where one is such arithmetic:
    /// it is a part of the arithmetic that the `if` is an operand of.
    fn computed_in_branches<'e>(&self, e: &'e Expr, from: TyId) -> Option<Vec<&'e Expr>> {
        if !matches!(e.kind, ExprKind::If { .. } | ExprKind::Held { .. }) {
            return None;
        }
        let mut made = Vec::new();
        self.producers(e, &mut made);
        made.iter().any(|made| self.computed(made, from)).then_some(made)
    }

    /// The least and the most that arithmetic in a type would give if it had
    /// room for all of it, from what is known of its operands. A step by a
    /// constant (`n + 1`) leaves that as it is: only the numbers at the very
    /// end of the type pass it, and most comparisons that rule those out
    /// (`i < n`) are of no constant.
    fn exact(&self, e: &Expr, own: Bounds, from: TyId, to: TyId) -> Bounds {
        let exact = |e: &Expr| self.exact(e, own, from, to);
        if !self.computed(e, from) {
            return match self.computed_in_branches(e, from) {
                Some(made) => {
                    let each = made.into_iter().map(exact);
                    each.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap_or(own)
                }
                None => within(self.values(e).unwrap_or(own), own),
            };
        }
        let step = |e: &Expr| matches!(e.known(), Some((Const::Int(_) | Const::Open(_), _)));
        let ends: Vec<i128> = match &e.kind {
            ExprKind::Neg(a) => {
                let (least, most) = exact(a);
                let negated = (most.saturating_neg(), least.saturating_neg());
                // (of what a signed type holds, only its least number has no
                // negation in it)
                return if own.0 < 0 && least >= own.0 && most <= own.1 { within(negated, own) } else { negated };
            }
            ExprKind::Binary(BinOp::Add | BinOp::Sub, a, b) if step(b) => return exact(a),
            ExprKind::Binary(BinOp::Add, a, b) if step(a) => return exact(b),
            ExprKind::Binary(BinOp::Shl, a, count) => {
                let width = self.types().int(to).map_or(32, |(bits, _)| i128::from(bits));
                let by = self.values(count).map_or(0, |(_, most)| most.clamp(0, width - 1));
                let (least, most) = exact(a);
                vec![least, most, least.saturating_mul(1 << by), most.saturating_mul(1 << by)]
            }
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (exact(a), exact(b));
                match op {
                    BinOp::Add => vec![a.0.saturating_add(b.0), a.1.saturating_add(b.1)],
                    // (what a comparison says is at most what it is taken from)
                    BinOp::Sub if own.0 == 0 && a.0 >= 0 && self.watched.ordered.contains(&ungrouped_span(self.source, e.span)) => {
                        vec![0, a.1.saturating_sub(b.0)]
                    }
                    BinOp::Sub => vec![a.0.saturating_sub(b.1), a.1.saturating_sub(b.0)],
                    _ => vec![a.0.saturating_mul(b.0), a.0.saturating_mul(b.1), a.1.saturating_mul(b.0), a.1.saturating_mul(b.1)],
                }
            }
            _ => unreachable!("it is computed"),
        };
        ends.iter().fold((i128::MAX, i128::MIN), |all, &end| (all.0.min(end), all.1.max(end)))
    }

    /// What a value may be: the number it is, or any its type has, or had
    /// before a cast to a type with room for all of them.
    fn values(&self, e: &Expr) -> Option<Bounds> {
        let number = match e.known() {
            Some((Const::Int(n), _)) => Some(n),
            // (the warning is of every number that it is given: one that is
            // nearer to 0 makes less of what is computed with it)
            Some((Const::Open(n), _)) => {
                let Ends { least, most } = n.ends();
                let near = least.unwrap_or_default().max(BigInt::ZERO);
                Some(most.map_or(near.clone(), |most| near.min(most)))
            }
            _ => None,
        };
        if let Some(n) = number {
            return n.to_i128().map(|n| (n, n));
        }
        let Ty::Is(ty) = e.ty else { return None };
        let own = match self.watched.ranges.get(&e.span).cloned().or_else(|| self.types().bound(ty)) {
            // (some number that it is given may be the least one)
            Some(below) => (0, i128::from(below.least().max(1)) - 1),
            None => self.types().int_range(ty)?,
        };
        let before = match &e.kind {
            ExprKind::Convert(Conversion::Widen | Conversion::Convert, of) => self.values(of),
            _ => None,
        };
        Some(before.filter(|before| before.0 >= own.0 && before.1 <= own.1).unwrap_or(own))
    }

    /// What is said of such a value, with what to write for each of the two
    /// that may be meant.
    fn late(&self, e: &Expr, from: TyId, to: TyId) -> Diagnostic {
        let span = ungrouped_span(self.source, e.span);
        let Span { start, end } = span;
        let (text, from_name, to_name) = (self.quoted(span), self.show(from), self.show(to));
        let first = Fix { title: format!("Widen to {to_name} first"), edits: self.widened_first(e, from, &to_name) };
        let kept = vec![(Span::new(start, start), "(".to_string()), (Span::new(end, end), format!(") as {from_name}"))];
        let kept = Fix { title: format!("Keep the wrap, as {from_name}"), edits: kept };
        let why = format!("computed as {from_name} and can wrap before it widens to {to_name}");
        let message = if text.chars().count() > 60 || text.contains('\n') {
            format!("this is {why}: widen its operands first, or write as {from_name} after it if the wrap is meant")
        } else {
            let [first, kept] = [&first, &kept].map(|fix| fix.written(self.source, span));
            let (first, kept) = (without_comments(&first), without_comments(&kept));
            format!("{text} is {why}: write {first}, or {kept} if the wrap is meant")
        };
        Diagnostic { fixes: vec![first, kept], ..Diagnostic::warning(Span::new(start, start), message) }
    }

    /// The edits that widen arithmetic before it is computed: an operand of
    /// each operation that has no other operation in it, as the rest then
    /// follows.
    fn widened_first(&self, e: &Expr, from: TyId, to: &str) -> Vec<(Span, String)> {
        if !self.computed(e, from) {
            if let Some(made) = self.computed_in_branches(e, from) {
                let computed = made.into_iter().filter(|made| self.computed(made, from));
                return computed.flat_map(|made| self.widened_first(made, from, to)).collect();
            }
            let Span { start, end } = e.span;
            let literal = |kind: &ast::ExprKind| matches!(kind, ast::ExprKind::Int { .. } | ast::ExprKind::Codepoint(_));
            let (open, close) = match self.ast.exprs.iter().find(|written| written.span == e.span).map(|written| &written.kind) {
                // (a number written with its type takes the other)
                Some(kind) if literal(kind) => return vec![(Span::new(end, end), format!(":{to}"))],
                Some(ast::ExprKind::Annotation { expr, ty }) if literal(&self.ast.expr(*expr).kind) => {
                    let typed = Span::new(self.ast.expr(*expr).span.end, end);
                    let colon = Span::new(typed.start, self.ast.ty(*ty).span.start).text(self.source);
                    return vec![(typed, format!("{colon}{to}"))];
                }
                Some(
                    ast::ExprKind::Paren(_)
                    | ast::ExprKind::Ident(_)
                    | ast::ExprKind::Deref(_)
                    | ast::ExprKind::Field { .. }
                    | ast::ExprKind::TupleIndex { .. }
                    | ast::ExprKind::Pun { .. }
                    | ast::ExprKind::Index { .. }
                    | ast::ExprKind::Call { .. },
                ) => ("(", ""),
                _ => ("((", ")"),
            };
            return vec![(Span::new(start, start), open.to_string()), (Span::new(end, end), format!("{close} as {to})"))];
        }
        let operands: Vec<&Expr> = match &e.kind {
            ExprKind::Neg(a) => return self.widened_first(a, from, to),
            ExprKind::Binary(BinOp::Shl, a, _) => vec![a],
            ExprKind::Binary(_, a, b) => vec![a, b],
            _ => unreachable!("it is computed"),
        };
        let inner = operands.iter().copied().filter(|e| self.computed(e, from) || self.computed_in_branches(e, from).is_some());
        let mut widened: Vec<&Expr> = inner.collect();
        if widened.is_empty() {
            widened.push(operands.iter().copied().find(|e| e.known().is_none()).unwrap_or(operands[0]));
        }
        widened.into_iter().flat_map(|e| self.widened_first(e, from, to)).collect()
    }
}
