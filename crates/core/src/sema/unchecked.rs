//! Where a program is taken at its word: what it says there of an address,
//! a length or a range is checked by nothing, in any build (reference 9.4,
//! `check --unchecked`). The checker notes each place as it comes to it.

use super::check::Checker;
use super::consts::{int_fits, truncated_fits, Const, LitSet};
use super::hir::{Expr, Ty};
use super::types::{TyId, TyKind};
use crate::span::Span;
use crate::syntax::ast::{self, ExprId};

use num_bigint::BigInt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unchecked {
    Index,
    Length,
    Address,
    Pointee,
    Range,
}

impl Unchecked {
    pub fn text(self) -> &'static str {
        match self {
            Unchecked::Index => "index of a many-pointer",
            Unchecked::Length => "length of a slice",
            Unchecked::Address => "pointer from a number",
            Unchecked::Pointee => "pointer to another type",
            Unchecked::Range => "cast to a range",
        }
    }
}

impl Checker<'_> {
    /// (The declaration of a generic is no code of the program: its
    /// instances are, and all of them say one thing at one place.)
    pub(super) fn takes_at_word(&mut self, at: u32, what: Unchecked) {
        if self.look.is_none() {
            self.unchecked.push((at, what));
        }
    }

    /// The same of a cast, noted where its `as` or `to` is.
    pub(super) fn cast_at_word(&mut self, value: &Expr, how: ast::Conversion, to: TyId, operand: ExprId, span: Span) {
        let types = self.types();
        // (a brand says nothing of the number or the memory)
        let (from, to) = (types.unbranded(value.ty()), types.unbranded(to));
        let address = |ty: TyId| types.is_address(types.there(ty));
        let what = if types.bound(to).is_some() {
            // (a number that is known, or will be once the data is laid out,
            // is held to the range when the program is compiled; but `to` of a
            // float past every integer of the register traps where it runs)
            let known = match value.known() {
                Some((Const::Float(known), _)) if how == ast::Conversion::To => truncated_fits(types, &known, to),
                known => known.is_some() || self.worked(value).is_some(),
            };
            (!known && !self.surely_in(&value.ty, to)).then_some(Unchecked::Range)
        } else if !address(to) {
            None
        } else if !address(from) {
            Some(Unchecked::Address)
        } else {
            (!types.widens(from, to)).then_some(Unchecked::Pointee)
        };
        if let Some((what, at)) = what.zip(self.conversion_word(self.ast.expr(operand).span, span)) {
            self.takes_at_word(at, what);
        }
    }

    /// Whether every number that a `from` may be is one of a ranged type.
    fn surely_in(&self, from: &Ty, range: TyId) -> bool {
        let types = self.types();
        let fits = |n: BigInt| int_fits(types, &n, range);
        match from {
            Ty::Lit(LitSet::Ints(values)) => values.iter().cloned().all(fits),
            Ty::Lit(LitSet::Floats(_)) => false,
            Ty::Is(from) if types.is_bool(*from) => fits(1.into()),
            Ty::Is(from) if types.is_word(types.there(*from)) => fits(u32::MAX.into()),
            Ty::Is(from) => types.widens(types.unbranded(*from), range),
        }
    }

    /// The same of an assignment: to `s.len`, or to `s.ptr`, which keeps the
    /// length.
    pub(super) fn part_at_word(&mut self, target: ExprId) {
        let ast::ExprKind::Field { expr: of, name } = &self.ast.expr(self.ungrouped(target)).kind else { return };
        if !matches!(name.text.as_str(), "len" | "ptr") {
            return;
        }
        let Some(of) = self.seen_type(*of) else { return };
        let of = match *self.types().held(of) {
            TyKind::Pointer { to, .. } => to,
            _ => of,
        };
        if matches!(self.types().held(of), TyKind::Slice { .. }) {
            self.takes_at_word(self.ast.expr(target).span.start, Unchecked::Length);
        }
    }
}
