//! Range proofs: what the most is that a number can be (reference, Ranged
//! Integers).
//!
//! Three places ask whether a number is small enough: an index, which has
//! to be below a length; the bounds of a range; and a value given to a
//! narrower type. Every rule that answers is here.
//!
//! The range of a value. A value of an unsigned type that is known to be
//! below a bound has the bound in its type, `u32#16`: the typed tree says
//! it, where the value is computed. The rules are the functions of
//! `Operand`s below: what an operator gives from the ranges and the
//! constants of its operands. Values that join keep the largest of their
//! bounds (`with_bounds`). Whether such a value fits a place is then the
//! one relation between types (`Types::holds`), which knows that a range
//! fits every integer type that holds all of it.
//!
//! What a comparison says of a variable is not here yet: a use that it
//! would decide is not supported.

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};

use super::check::Checker;
use super::consts::{Const, LitSet};
use super::hir::{Expr, ExprKind, Ty};
use super::types::{TyId, TyKind};
use crate::syntax::ast::BinOp;

/// What an operator knows of one of its operands, as a value of the type
/// the operator computes in.
#[derive(Clone, Debug, Default)]
pub struct Operand {
    /// Its range: every value of it is below this. None for a plain type,
    /// whatever its width.
    pub range: Option<u128>,
    /// The number it is, where that is known
    pub known: Option<BigInt>,
}

impl Operand {
    fn constant(&self) -> Option<u128> {
        self.known.as_ref().filter(|n| !n.is_negative()).and_then(ToPrimitive::to_u128)
    }
}

/// The tighter of two ranges, each none where nothing is known.
pub fn tighter(a: Option<u128>, b: Option<u128>) -> Option<u128> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// A bound, where it says less than the type's `width` values do.
fn within(bound: u128, width: u128) -> Option<u128> {
    (bound < width).then_some(bound)
}

/// The range of an unsigned value, of range `range`, combined with a
/// constant `k` that is the right operand, or the left one.
///
/// `&` and what divides bound any value. A sum, a product and `K - x` are
/// bounded only where the value has a range, and only where the result
/// cannot pass the type's `width` values: one that may wraps, and is any
/// value of the type.
fn with_constant(op: BinOp, range: Option<u128>, k: u128, on_right: bool, width: u128) -> Option<u128> {
    let current = range.unwrap_or(width);
    // No more than the value's own range, and none where that is all
    let limit = |bound: u128| within(current.min(bound), width);
    match (op, on_right) {
        (BinOp::BitAnd, _) => limit(k.saturating_add(1)),
        // K / x and K % x are at most K
        (BinOp::Div | BinOp::Rem, false) => within(k.saturating_add(1), width),
        (BinOp::Rem, true) if k > 0 => limit(k),
        (BinOp::Shr, true) => limit(((current - 1) >> k.min(127)) + 1),
        (BinOp::Div, true) if k > 0 => limit((current - 1) / k + 1),
        // K - x, with x below N: from K - (N - 1) up to K
        (BinOp::Sub, false) => range.filter(|&n| k >= n - 1).and_then(|_| within(k.saturating_add(1), width)),
        (BinOp::Add, _) => range.and_then(|n| within(n.saturating_add(k), width)),
        (BinOp::Mul, _) if k > 0 => range.and_then(|n| within((n - 1).saturating_mul(k).saturating_add(1), width)),
        _ => None,
    }
}

/// The range of an operator on two values. A sum or a product of two
/// ranged ones is at most the sum or the product of the most each can be,
/// where that cannot wrap. A remainder is below a ranged divisor, and
/// neither it nor a quotient is more than a ranged dividend.
fn of_two(op: BinOp, a: Option<u128>, b: Option<u128>, width: u128) -> Option<u128> {
    match op {
        BinOp::Div => a,
        // (a divisor of 0 traps, so one that is only 0 gives nothing)
        BinOp::Rem => tighter(a, b.filter(|&n| n >= 2).map(|n| n - 1)),
        BinOp::Add => within((a? - 1).saturating_add(b? - 1).saturating_add(1), width),
        BinOp::Mul => within((a? - 1).saturating_mul(b? - 1).saturating_add(1), width),
        _ => None,
    }
}

/// The range of `a op b`, computed in an unsigned type of `width` values:
/// the bound every result is below, or none.
///
/// `in_order` says whether `b` is known to be at most `a`, for a
/// difference: asked only where the answer decides something.
pub fn operator_range(op: BinOp, a: &Operand, b: &Operand, width: u128, in_order: impl FnOnce() -> bool) -> Option<u128> {
    // `a - b` of a ranged `a` does not wrap where `b` is at most `a`, and
    // is then at most what `a` is, less a constant `b`
    let less = match (op, a.range) {
        (BinOp::Sub, Some(range)) => {
            let taken = b.constant();
            // (what can only be 0 needs no comparison)
            let none = match &b.known {
                Some(_) => taken == Some(0),
                None => b.range == Some(1),
            };
            let fits = b.known.as_ref().is_none_or(|n| !n.is_negative());
            // (one that never runs has one value at least)
            (fits && (none || in_order())).then(|| range.saturating_sub(taken.unwrap_or(0)).max(1))
        }
        _ => None,
    };
    let constant = tighter(
        b.constant().and_then(|k| with_constant(op, a.range, k, true, width)),
        a.constant().and_then(|k| with_constant(op, b.range, k, false, width)),
    );
    tighter(tighter(less, constant), of_two(op, a.range, b.range, width))
}

/// The range of a shift by a count: only `x >> K` has one.
pub fn shift_range(op: BinOp, a: &Operand, count: &Operand, width: u128) -> Option<u128> {
    match (op, count.constant()) {
        (BinOp::Shr, Some(k)) => with_constant(op, a.range, k, true, width),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// How many values an unsigned integer type has, without its range.
    pub(super) fn width(&self, ty: TyId) -> Option<u128> {
        match self.types().int(ty) {
            Some((bits, false)) => Some(1u128 << bits),
            _ => None,
        }
    }

    /// What an operator knows of an operand, before the operands agree on
    /// a type: a value widened to that type keeps its range.
    pub(super) fn operand(&self, value: &Expr) -> Operand {
        let known = match (&value.ty, value.known()) {
            (Ty::Lit(set), _) => match set.single() {
                Some(Const::Int(n)) => Some(n),
                _ => None,
            },
            (_, Some((Const::Int(n), _))) => Some(n),
            _ => None,
        };
        let range = match value.ty {
            Ty::Is(ty) if self.width(ty).is_some() => self.types().bound(ty).map(u128::from),
            _ => None,
        };
        Operand { range, known }
    }

    /// The type of a value below `range`, of the unsigned type `ty`.
    pub(super) fn below(&mut self, ty: TyId, range: Option<u128>) -> TyId {
        let base = self.program.types.base(ty);
        match (range, self.width(base)) {
            (Some(range), Some(width)) if range < width => self.program.types.ranged(base, range as u64),
            _ => base,
        }
    }

    /// Gives the value of an operator the range its operands give it. A
    /// number that is known is a constant, which is its own range.
    pub(super) fn ranged(&mut self, op: BinOp, mut value: Expr, a: &Operand, b: &Operand) -> Expr {
        let Ty::Is(ty) = value.ty else { return value };
        let Some(width) = self.width(ty) else { return value };
        if !matches!(value.kind, ExprKind::Binary(..)) || value.known().is_some() {
            return value;
        }
        let range = match op {
            BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr => shift_range(op, a, b, width),
            _ => operator_range(op, a, b, width, || self.in_order(&value)),
        };
        value.ty = Ty::Is(self.below(ty, range));
        value
    }

    /// Whether the right operand of a difference is known to be at most
    /// the left one, so that it does not wrap.
    fn in_order(&self, _difference: &Expr) -> bool {
        false
    }

    /// What a member of a set is known to be below: its range, a
    /// constant's value and one more, or all that its type holds. None
    /// for what is not unsigned.
    fn bound_of(&self, ty: TyId, site: Option<&Expr>) -> Option<u128> {
        if let TyKind::Lit(set) = self.types().written(ty) {
            return match set {
                LitSet::Ints(values) => {
                    values.iter().try_fold(0u128, |most, v| if v.is_negative() { None } else { Some(most.max(v.to_u128()? + 1)) })
                }
                LitSet::Floats(_) => None,
            };
        }
        let width = self.width(ty)?;
        match site.and_then(Expr::known) {
            Some((Const::Int(n), _)) if !n.is_negative() => n.to_u128().map(|n| n + 1),
            _ => Some(self.types().bound(ty).map_or(width, u128::from)),
        }
    }

    /// The type that numbers agree on, with the largest of their bounds
    /// (reference, Ranged Integers: joins). Where that is all of the type,
    /// it is the type.
    pub(super) fn with_bounds<'m>(&mut self, agreed: TyId, members: impl Iterator<Item = (TyId, Option<&'m Expr>)>) -> TyId {
        let Some(width) = self.width(agreed) else { return agreed };
        let mut most = 0;
        for (ty, site) in members {
            match self.bound_of(ty, site) {
                Some(bound) => most = most.max(bound),
                None => return agreed,
            }
            if most >= width {
                return self.program.types.base(agreed);
            }
        }
        if most == 0 {
            return agreed;
        }
        self.below(agreed, Some(most))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const U32: u128 = 1 << 32;

    fn ranged(n: u128) -> Operand {
        Operand { range: Some(n), known: None }
    }

    fn number(n: i64) -> Operand {
        Operand { range: None, known: Some(BigInt::from(n)) }
    }

    fn plain() -> Operand {
        Operand::default()
    }

    fn range(op: BinOp, a: &Operand, b: &Operand) -> Option<u128> {
        operator_range(op, a, b, U32, || false)
    }

    #[test]
    fn a_constant_bounds_a_value() {
        assert_eq!(range(BinOp::BitAnd, &plain(), &number(15)), Some(16));
        assert_eq!(range(BinOp::BitAnd, &number(15), &plain()), Some(16));
        assert_eq!(range(BinOp::BitAnd, &ranged(4), &number(15)), Some(4));
        assert_eq!(range(BinOp::Rem, &plain(), &number(12)), Some(12));
        assert_eq!(range(BinOp::Rem, &plain(), &number(0)), None);
        assert_eq!(range(BinOp::Div, &plain(), &number(16)), Some(1 << 28));
        assert_eq!(range(BinOp::Div, &number(9), &plain()), Some(10));
        assert_eq!(range(BinOp::Rem, &number(9), &plain()), Some(10));
        assert_eq!(shift_range(BinOp::Shr, &plain(), &number(28), U32), Some(16));
        assert_eq!(shift_range(BinOp::Shl, &ranged(4), &number(1), U32), None);
    }

    #[test]
    fn a_sum_that_may_wrap_is_plain() {
        assert_eq!(range(BinOp::Add, &ranged(9), &number(1)), Some(10));
        assert_eq!(range(BinOp::Add, &plain(), &number(1)), None);
        assert_eq!(range(BinOp::Add, &ranged(9), &number(4294967290)), None);
        assert_eq!(range(BinOp::Add, &ranged(9), &number(4294967286)), Some(U32 - 1));
        assert_eq!(operator_range(BinOp::Add, &ranged(200), &number(100), 256, || false), None);
        assert_eq!(range(BinOp::Mul, &ranged(9), &number(3)), Some(25));
        assert_eq!(range(BinOp::Mul, &ranged(9), &number(0)), None);
        assert_eq!(range(BinOp::Mul, &ranged(65536), &ranged(65536)), Some(65535 * 65535 + 1));
        assert_eq!(range(BinOp::Mul, &ranged(65537), &ranged(65537)), None);
        assert_eq!(range(BinOp::Add, &ranged(4), &ranged(5)), Some(8));
        assert_eq!(range(BinOp::Add, &ranged(4), &plain()), None);
    }

    #[test]
    fn a_difference_needs_an_order() {
        assert_eq!(range(BinOp::Sub, &ranged(9), &number(1)), None);
        assert_eq!(operator_range(BinOp::Sub, &ranged(9), &number(1), U32, || true), Some(8));
        assert_eq!(operator_range(BinOp::Sub, &ranged(9), &number(20), U32, || true), Some(1));
        assert_eq!(range(BinOp::Sub, &ranged(9), &number(0)), Some(9));
        assert_eq!(range(BinOp::Sub, &ranged(9), &ranged(1)), Some(9));
        assert_eq!(operator_range(BinOp::Sub, &ranged(9), &ranged(3), U32, || true), Some(9));
        assert_eq!(range(BinOp::Sub, &number(8), &ranged(9)), Some(9));
        assert_eq!(range(BinOp::Sub, &number(7), &ranged(9)), None);
        assert_eq!(range(BinOp::Sub, &plain(), &plain()), None);
    }

    #[test]
    fn a_remainder_is_below_its_divisor() {
        assert_eq!(range(BinOp::Rem, &plain(), &ranged(85)), Some(84));
        assert_eq!(range(BinOp::Rem, &ranged(9), &plain()), Some(9));
        assert_eq!(range(BinOp::Rem, &ranged(9), &ranged(4)), Some(3));
        assert_eq!(range(BinOp::Rem, &plain(), &ranged(1)), None);
        assert_eq!(range(BinOp::Div, &ranged(9), &plain()), Some(9));
        assert_eq!(range(BinOp::Div, &ranged(9), &number(2)), Some(5));
    }
}
