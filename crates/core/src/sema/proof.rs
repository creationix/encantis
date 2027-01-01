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
//! What a comparison says. A comparison of two unsigned numbers says
//! that one is at most the other, or less, of the two as sums
//! (`sema/sums.rs`), and what it says is kept with the flow of control
//! (`sema/flow.rs`): the most and the least a sum is, and the pairs that
//! are in order. `at_most` is the one answer to whether an index is below
//! a length, the bounds of a range are in order, and a difference does
//! not wrap. A register that is read has the range that the most its
//! value is known to be gives it (`narrowed`).

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};

use super::amount::Ends;
use super::check::Checker;
use super::consts::{Const, LitSet};
use super::count::{Answer, Count};
use super::flow::{Facts, Flow, Value, When};
use super::hints::{Fact, Shown};
use super::hir::{part_of, Expr, ExprKind, LocalId, Ty};
use super::sums::{Asked, Compares, Side, Sum};
use super::types::{TyId, TyKind};
use super::writes::Part;
use crate::span::Span;
use crate::syntax::ast::{BinOp, ExprId};

/// What an operator knows of one of its operands, as a value of the type
/// the operator computes in.
#[derive(Clone, Debug, Default)]
pub struct Operand {
    /// Its range: every value of it is below this. None for a plain type,
    /// whatever its width.
    pub range: Option<Count>,
    /// The number it is, where it is a constant
    pub known: Option<Const>,
}

impl Operand {
    fn constant(&self) -> Option<Count> {
        self.known.as_ref()?.count()
    }
}

/// The tighter of two ranges, each none where nothing is known.
pub fn tighter(a: Option<Count>, b: Option<Count>) -> Option<Count> {
    Count::least_of(a.into_iter().chain(b))
}

/// A bound, where it says less than the type's `width` values do. (One that
/// is not known does for some number.)
fn within(bound: Count, width: u128) -> Option<Count> {
    bound.below(width).may().then_some(bound)
}

/// The range of an unsigned value, of range `range`, combined with a
/// constant `k` that is the right operand, or the left one.
///
/// `&` and what divides bound any value. A sum, a product and `K - x` are
/// bounded only where the value has a range, and only where the result
/// cannot pass the type's `width` values: one that may wraps, and is any
/// value of the type.
fn with_constant(op: BinOp, range: Option<&Count>, k: &Count, on_right: bool, width: u128) -> Option<Count> {
    let current = range.cloned().unwrap_or(Count::from(width));
    // No more than the value's own range, and none where that is all
    let limit = |bound: Count| within(current.min(bound), width);
    match (op, on_right) {
        (BinOp::BitAnd, _) => limit(k.plus(1u32)),
        // K / x and K % x are at most K
        (BinOp::Div | BinOp::Rem, false) => within(k.plus(1u32), width),
        (BinOp::Rem, true) if k.any().may() => limit(k.clone()),
        (BinOp::Shr, true) => limit(current.less(1u32).shifted(k).plus(1u32)),
        // (nothing goes on past a division by 0)
        (BinOp::Div, true) if k.any().may() => limit(current.less(1u32).over(k.max(1u32)).plus(1u32)),
        // K - x, with x below N: from K - (N - 1) up to K
        (BinOp::Sub, false) => range.filter(|n| n.less(1u32).at_most(k).may()).and_then(|_| within(k.plus(1u32), width)),
        (BinOp::Add, _) => range.and_then(|n| within(n.plus(k), width)),
        (BinOp::Mul, _) if k.any().may() => range.and_then(|n| within(n.less(1u32).times(k).plus(1u32), width)),
        _ => None,
    }
}

/// The range of an operator on two values. A sum or a product of two
/// ranged ones is at most the sum or the product of the most each can be,
/// where that cannot wrap. A remainder is below a ranged divisor, and
/// neither it nor a quotient is more than a ranged dividend.
fn of_two(op: BinOp, a: Option<&Count>, b: Option<&Count>, width: u128) -> Option<Count> {
    match op {
        BinOp::Div => a.cloned(),
        // (a divisor of 0 traps, so one that is only 0 gives nothing)
        BinOp::Rem => tighter(a.cloned(), b.map(|n| n.less(1u32)).filter(|n| n.any().may())),
        BinOp::Add => within(a?.plus(b?).less(1u32), width),
        BinOp::Mul => within(a?.less(1u32).times(b?.less(1u32)).plus(1u32), width),
        _ => None,
    }
}

/// The range of `a op b`, computed in an unsigned type of `width` values:
/// the bound every result is below, or none.
///
/// `in_order` says whether `b` is known to be at most `a`, for a
/// difference: asked only where the answer decides something.
pub fn operator_range(op: BinOp, a: &Operand, b: &Operand, width: u128, in_order: impl FnOnce() -> bool) -> Option<Count> {
    // `a - b` of a ranged `a` does not wrap where `b` is at most `a`, and
    // is then at most what `a` is, less a constant `b`
    let less = match (op, &a.range) {
        (BinOp::Sub, Some(range)) => {
            let taken = b.constant();
            // (what can only be 0 needs no comparison)
            let none = match &b.known {
                Some(_) => taken.as_ref().is_some_and(|taken| taken.any().no()),
                None => b.range.as_ref().is_some_and(|range| range.at_most(1u32) == Answer::Yes),
            };
            let fits = b.known.is_none() || taken.is_some();
            // (one that never runs has one value at least)
            (fits && (none || in_order())).then(|| range.less(taken.unwrap_or(Count::from(0u32))).max(1u32))
        }
        _ => None,
    };
    let constant = tighter(
        b.constant().and_then(|k| with_constant(op, a.range.as_ref(), &k, true, width)),
        a.constant().and_then(|k| with_constant(op, b.range.as_ref(), &k, false, width)),
    );
    tighter(tighter(less, constant), of_two(op, a.range.as_ref(), b.range.as_ref(), width))
}

/// The range of a shift by a count: only `x >> K` has one.
pub fn shift_range(op: BinOp, a: &Operand, count: &Operand, width: u128) -> Option<Count> {
    match (op, count.constant()) {
        (BinOp::Shr, Some(k)) => with_constant(op, a.range.as_ref(), &k, true, width),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    // ------------------------------------------------- the values of registers

    /// The number of a register of a variable: none where the variable has
    /// more than a function has, and is refused where they are counted.
    pub(super) fn register(&mut self, local: LocalId, index: u32) -> Option<u32> {
        let count = self.types().count(self.locals[local.0 as usize].ty);
        self.registers.number(local, count)?;
        self.registers.of(local, index)
    }

    /// Registers of a variable are written by the statement being checked.
    pub(super) fn write(&mut self, local: LocalId, part: Part) {
        if self.state.is_some() {
            self.writes(local, part.first, part.count);
            self.renew_part(local, part);
        }
    }

    /// Registers of a variable hold new values, or some of them do.
    pub(super) fn renew_part(&mut self, local: LocalId, part: Part) {
        if part.picked {
            self.holds_either(local, part.first, part.count);
        } else {
            self.renew(local, part.first, part.count);
        }
    }

    /// `count` registers of a variable from `first` on hold what they held
    /// or something else, as each instance has it: they hold open values,
    /// of which any question is answered `Some` (`Sums::is_open`).
    pub(super) fn holds_either(&mut self, local: LocalId, first: u32, count: u32) {
        for index in first..first + count {
            let Some(register) = self.register(local, index) else { return };
            self.renew(local, index, 1);
            if let Some(state) = &self.state {
                self.sums.is_open(state.facts.value(register));
            }
        }
    }

    /// `count` registers of a variable from `first` on hold new values, of
    /// which nothing is known.
    pub(super) fn renew(&mut self, local: LocalId, first: u32, count: u32) {
        // (of a variable that nothing asked of there is nothing to lose)
        let Some(register) = self.registers.of(local, first) else { return };
        let Some(held) = self.state.as_ref().map(|state| state.facts.held()) else { return };
        let made = self.make_run(count);
        for index in 0..count {
            self.made_by_write(made + index, held.value(register + index), Some((local, first + index)));
        }
        if let Some(state) = &mut self.state {
            state.facts.write_run(register, count, made);
        }
    }

    /// The moment that this is, for what is read here to say (`When`).
    pub(super) fn now(&mut self) -> When {
        match &self.state {
            Some(state) => self.moments.now(&state.facts),
            None => When::default(),
        }
    }

    /// The register a value is read from, where it is one: a variable,
    /// or a part of one that is held in registers.
    pub(super) fn register_read(&self, value: &Expr) -> Option<(LocalId, u32)> {
        self.read_when(value).map(|(local, register, _)| (local, register))
    }

    /// The same, with when it is read.
    fn read_when(&self, value: &Expr) -> Option<(LocalId, u32, When)> {
        match &value.kind {
            ExprKind::Local(local, when) => Some((*local, 0, *when)),
            ExprKind::Part { of, index } => {
                let (local, first, when) = self.read_when(of)?;
                let (at, _) = self.types().field_registers(of.ty(), *index as usize);
                Some((local, first + at, when))
            }
            _ => None,
        }
    }

    /// The value that an expression read from a register, where it read
    /// one: what the register held when it did, whatever it holds now.
    pub(super) fn value_read(&self, read: &Expr) -> Option<Value> {
        self.values_read(read)?.next()?
    }

    /// The value of each register that an expression read, where it is a
    /// variable or a part of one.
    fn values_read(&self, read: &Expr) -> Option<impl Iterator<Item = Option<Value>> + '_> {
        let (local, first, when) = self.read_when(read)?;
        let held = self.moments.held(when);
        let count = self.types().count(read.ty()) as u32;
        Some((first..first + count).map(move |index| Some(self.sums.known_by(held?.value(self.registers.of(local, index)?)))))
    }

    /// A value has just been read, from a register or from memory. Every
    /// value there is one of its declared type, and so is this one: that
    /// is said here, on the path that reads it, and of no other path that
    /// has the value. And one read from a register has the range that a
    /// comparison or a `let` gave what the register holds (reference,
    /// Ranged Integers: Narrowing), and an optional that a comparison said
    /// is there is what it is of (reference 2.5).
    pub(super) fn narrowed(&mut self, mut value: Expr) -> Expr {
        let Ty::Is(ty) = value.ty else { return value };
        if let Some(there) = self.types().present(ty) {
            match self.is_there(&value) {
                Answer::Yes => value.ty = Ty::Is(there),
                // (of those of a generic that is looked at)
                Answer::Some => value.ty = Ty::Is(self.program.types.either(there)),
                Answer::No => {}
            }
            return value;
        }
        if self.width(ty).is_none() {
            return value;
        }
        if let ExprKind::At { .. } = value.kind {
            // (what is in memory is not narrowed)
            if self.most_of_type(ty).is_some() {
                if let Some((held, 0)) = self.sum(&value).and_then(|sum| sum.one_value()) {
                    self.holds_width(held, ty);
                    if let Some(most) = self.most_written(ty) {
                        self.holds_at_most(held, most);
                    }
                }
            }
            return value;
        }
        let Some(held) = self.value_read(&value) else { return value };
        self.holds_width(held, ty);
        let declared = self.declared(&value).and_then(|ty| self.most_written(ty));
        if let Some(most) = Count::least_of(declared.into_iter().chain(self.most_at_start(held))) {
            self.holds_at_most(held, most);
        }
        let known = self.state.as_ref().and_then(|state| state.facts.most(held));
        let some = self.most_for_some(held, known.as_ref());
        if let Some(most) = Count::least_of(known.into_iter().chain(some)) {
            value.ty = Ty::Is(self.at_most_in(ty, most));
        }
        value
    }

    /// A value was read as one of a type, and is no more than the type
    /// holds: what a narrow type says is no range of the value, and proves
    /// the more that is computed of it in a wider one.
    fn holds_width(&mut self, held: Value, ty: TyId) {
        if self.types().bound(ty).is_some() {
            return;
        }
        if let (Some(most), Some(state)) = (self.most_of_type(ty), &mut self.state) {
            state.facts.read_as_wide(held, most);
        }
    }

    /// In the check of a generic's declaration: the most that a value may be
    /// where some number makes that less than what is known of it. That is at
    /// least the most of a sum that the value may be one with, `x + n`
    /// (`Sums::alike`), which a value that each instance has otherwise may be
    /// with any.
    fn most_for_some(&self, held: Value, known: Option<&Count>) -> Option<Count> {
        if !self.look {
            return None;
        }
        let sum = self.sums.sum_of(held);
        let facts = &self.state.as_ref()?.facts;
        let open = self.sums.open(&sum);
        let any = open.then(|| facts.least_most()).flatten();
        // (the least that anything is at most is at most what each of them
        // is. Otherwise only a sum that is known to be at most something
        // answers: where those are fewer than the sums it may be, they are
        // the ones asked)
        let few = if open || !self.sums.has_open() { None } else { facts.most_of_few(self.sums.asked_of(&sum)) };
        let alike = if open { Vec::new() } else { self.sums.alike_among(&sum, few.as_deref()) };
        let mosts = alike.iter().filter_map(|sum| facts.most(self.sums.id(sum)?));
        let least = Count::least_of(mosts.chain(self.most_alike_at_start(&sum)).chain(any))?;
        let less = known.is_none_or(|known| known.at_most(&least) != Answer::Yes);
        less.then(|| self.sums.unknown(held, Asked::Most(least.clone())).max(least))
    }

    // ------------------------------------------------------ what is known

    /// The most a sum is known to be, by what was said of it and what the
    /// types of its values say.
    fn most_said(&self, id: Option<Value>, typed: Option<Count>) -> Option<Count> {
        let said = id.and_then(|id| self.state.as_ref().and_then(|state| state.facts.most(id)));
        // (and what a sum of a captured variable was at most at every
        // call of the nested function)
        let entered = id.and_then(|id| self.most_at_start(id));
        Count::least_of(said.into_iter().chain(typed).chain(entered))
    }

    fn least_said(&self, id: Option<Value>) -> Count {
        let least = id.and_then(|id| self.state.as_ref().map(|state| state.facts.least(id))).unwrap_or(Count::from(0u32));
        id.and_then(|id| self.least_at_start(id)).into_iter().fold(least, |a, b| a.max(b))
    }

    /// The most a side can be: the number it is, or what was said of its
    /// sum and what its type says.
    pub(super) fn most(&self, side: &Side) -> Option<Count> {
        side.number.clone().or_else(|| self.most_said(side.id, side.typed.clone()))
    }

    /// The same for a proof, which knows also what a fill or a copy of so
    /// many elements tested. No variable has a range by that.
    fn most_known(&self, id: Option<Value>, typed: Option<Count>) -> Option<Count> {
        let filled = id.and_then(|id| self.state.as_ref().and_then(|state| state.facts.most_proven(id)));
        Count::least_of(self.most_said(id, typed).into_iter().chain(filled))
    }

    fn most_proven(&self, side: &Side) -> Option<Count> {
        side.number.clone().or_else(|| self.most_known(side.id, side.typed.clone()))
    }

    /// The least a side can be.
    pub(super) fn least_of(&self, side: &Side) -> Count {
        side.number.clone().unwrap_or_else(|| self.least_said(side.id))
    }

    /// Whether `a` is known to be at most `b`, or less where `strict`,
    /// as each is: they are one sum, a comparison said so, or the most
    /// one can be is at most the least the other can.
    fn at_most_as_is(&self, a: &Side, b: &Side, strict: bool) -> bool {
        if let (Some(a), Some(b)) = (a.id, b.id) {
            if a == b {
                return !strict;
            }
            let said = self.sums.pair(a, b).and_then(|pair| self.order_said(pair));
            let there = || self.order_at_start(&self.sums.sum_of(a), &self.sums.sum_of(b));
            if said.into_iter().chain(there()).any(|less| less || !strict) {
                return true;
            }
        }
        self.most_proven(a).is_some_and(|most| self.for_some(most.ordered(self.least_of(b), strict)))
    }

    /// Whether the low sum of a pair is known to be at most the high one,
    /// and whether to be less: what a comparison said, or what two paths
    /// that met know for some number (`Checker::join`).
    fn order_said(&self, pair: u32) -> Option<bool> {
        let facts = &self.state.as_ref()?.facts;
        facts.order(pair).or_else(|| {
            let less = facts.order_for_some(pair)?;
            self.by_some.set(true);
            Some(less)
        })
    }

    /// Whether something is so for some number, in a proof. Where it is not
    /// for all, that is noted: what the proof gives is there in some
    /// instances of a generic alone (`TyKind::Either`).
    ///
    /// Only the look at a generic's declaration has a number that is open: an
    /// instance and a plain function have each of theirs. An answer for some
    /// number anywhere else would be a proof for code that is written, so it
    /// is none, and is said as a mistake of the compiler's (`OPEN_OUTSIDE`).
    fn for_some(&self, answer: Answer) -> bool {
        if answer == Answer::Some {
            if !self.look {
                self.open_outside.set(Some(self.heard.0.start));
                return false;
            }
            self.by_some.set(true);
        }
        answer.may()
    }

    /// Whether a proof holds, and whether it does by such an answer.
    pub(super) fn proven_by(&mut self, proof: impl FnOnce(&mut Self) -> bool) -> (bool, bool) {
        self.by_some.set(false);
        let proven = proof(self);
        (proven, proven && self.look && self.by_some.get())
    }

    /// Whether `a` is known to be at most `b`, or less where `strict`:
    /// the one answer to whether an index is below a length, a range's
    /// bounds are in order and in what it is of, and a difference does
    /// not wrap.
    ///
    /// One thing is worked out, of a sum and its own constant: `x - K` is
    /// below `x` where `x` is at least `K`, and so below all that `x` is
    /// at most; `x + K` is above `x` where it cannot wrap, and so above
    /// all that is at most `x`. Nothing else is: a fact is used as it was
    /// compared, and two facts meet only in a number. Of `x - K` and
    /// `y + M` both are so, and `x` at most `y` does for the two.
    ///
    /// And a variable that was given a number holds that number
    /// (`Sums::given`): a side is asked again with the number in the
    /// place of the value, and what was compared with such a value was
    /// compared with the number. That is a matter of this proof alone:
    /// the variable has no range by it, and neither has what was
    /// compared with it.
    pub(super) fn at_most(&self, a: &Side, b: &Side, strict: bool) -> bool {
        if self.at_most_said(a, b, strict) {
            return true;
        }
        // (of a value that each instance has otherwise nothing is known. It
        // may be right, but nothing is below itself, or below 0)
        let open = |a: &Side, b: &Side| self.sums.open(&a.sum) || self.sums.open(&b.sum);
        let may = |a: &Side, b: &Side| {
            self.by_some.set(true);
            a.sum != b.sum && !(strict && self.most(b).is_some_and(|most| most.any().no()))
        };
        if open(a, b) {
            return may(a, b);
        }
        let (given_a, given_b) = (self.as_given(a), self.as_given(b));
        let asked_again = given_a.is_some() || given_b.is_some();
        // (each side as it was compared, and as it is with its numbers)
        let (as_a, as_b) = (a.id, b.id);
        let (a, b) = (given_a.as_ref().unwrap_or(a), given_b.as_ref().unwrap_or(b));
        if asked_again && self.at_most_said(a, b, strict) {
            return true;
        }
        if asked_again && open(a, b) {
            return may(a, b);
        }
        let order = |pair: u32| self.order_said(pair);
        // (what is below a value that is a number is below the number,
        // and what is above one is above it; nothing is below 0, so what
        // is said to be is where nothing runs, and 0 does for it)
        let most = as_a
            .into_iter()
            .chain(a.id.filter(|id| Some(*id) != as_a))
            .flat_map(|id| self.sums.above(id))
            .filter_map(|&(high, pair)| Some(self.number_given(high)?.less(u64::from(order(pair)?))));
        let least = as_b
            .into_iter()
            .chain(b.id.filter(|id| Some(*id) != as_b))
            .flat_map(|id| self.sums.below(id))
            .filter_map(|&(low, pair)| Some(self.number_given(low)?.plus(u64::from(order(pair)?))));
        let most = Count::least_of(self.most_proven(a).into_iter().chain(most));
        let least = least.fold(self.least_of(b), |a, b| a.max(b));
        if most.is_some_and(|most| self.for_some(most.ordered(least, strict))) {
            return true;
        }
        self.by_some.set(true);
        self.may_be_known(a, b, strict)
    }

    /// Whether that is known of what a side is for some number. Of `x - n`
    /// it is, too, where it is of `x` and `x` is more than 0, and of
    /// `x + n` where it cannot wrap.
    ///
    /// Each side may be another sum for some number, and so may both: after
    /// `i + n < len + n`, `i` is below `len` where `n` is 0. Whether one
    /// number makes both what they were compared as is not asked: an
    /// instance is checked with its own.
    fn may_be_known(&self, a: &Side, b: &Side, strict: bool) -> bool {
        let alike = |side: &Side| self.sums.alike(&side.sum).into_iter().map(|sum| self.side_of(sum));
        let beside = |side: &Side| self.sums.beside(&side.sum).map(|sum| self.moved_from(sum));
        let (as_a, as_b): (Vec<Side>, Vec<Side>) = (alike(a).collect(), alike(b).collect());
        let both = || {
            let said = |pair: u32| self.order_said(pair).is_some_and(|less| less || !strict);
            let high = |high: Value| as_b.iter().any(|b| b.id == Some(high));
            let mut above = as_a.iter().filter_map(|a| a.id).flat_map(|low| self.sums.above(low));
            above.any(|&(above, pair)| high(above) && said(pair))
        };
        as_a.iter().any(|a| self.at_most_said(a, b, strict))
            || self.most_alike_at_start(&a.sum).into_iter().any(|most| most.ordered(self.least_of(b), strict).may())
            || self.ordered_alike_at_start(&a.sum, &b.sum, strict)
            || as_b.iter().any(|b| self.at_most_said(a, b, strict))
            || both()
            || {
                let above = beside(a).filter(|x| self.least_said(x.id).any().may());
                let below = beside(b).filter(|x| self.most_proven(x).is_some());
                self.at_most_between(a, b, above, below)
            }
    }

    /// The number that a sum is by the numbers its values were made for.
    pub(super) fn number_given(&self, id: Value) -> Option<Count> {
        let sum = self.value_sum(id);
        let given = self.sums.with_given(&sum).unwrap_or(sum);
        let open = self.sums.open(&given).then(|| self.sums.unknown(id, Asked::Number));
        self.sums.number_of(&given).or(open)
    }

    /// A side with the number in the place of each value that was made
    /// for one: none where it has no such value.
    pub(super) fn as_given(&self, side: &Side) -> Option<Side> {
        side.number.is_none().then_some(())?;
        self.sums.with_given(&side.sum).map(|sum| self.side_of(sum))
    }

    fn at_most_said(&self, a: &Side, b: &Side, strict: bool) -> bool {
        if self.at_most_as_is(a, b, strict) {
            return true;
        }
        let values = |side: &Side| {
            let (values, by) = side.number.is_none().then(|| side.sum.moved())??;
            Some((self.moved_from(values), by))
        };
        // (`x` for `x - K`, and `x` for `x + K`. What a constant adds is
        // less than `x` where the sum wraps and more where it does not,
        // whichever of the two it is written as)
        let above = values(a).filter(|(x, by)| self.for_some(Count::from(by.wrapping_neg()).at_most(self.least_said(x.id))));
        let below = values(b).filter(|(x, by)| self.most_proven(x).is_some_and(|most| self.for_some(most.plus(*by).at_most(u32::MAX))));
        self.at_most_between(a, b, above.map(|(x, _)| x), below.map(|(x, _)| x))
    }

    /// The side that a sum is a number more or less than, and the most that
    /// its type says it is.
    fn moved_from(&self, sum: Sum) -> Side {
        let mut side = self.side_of(sum);
        side.typed = side.id.and_then(|id| self.width_read(id));
        side
    }

    /// Whether `a` is at most `b` by what `a` is at most (`above`), by what
    /// `b` is at least (`below`), or by the two.
    fn at_most_between(&self, a: &Side, b: &Side, above: Option<Side>, below: Option<Side>) -> bool {
        above.as_ref().is_some_and(|above| self.at_most_as_is(above, b, false))
            || below.as_ref().is_some_and(|below| self.at_most_as_is(a, below, false))
            || above.zip(below).is_some_and(|(above, below)| self.at_most_as_is(&above, &below, false))
    }

    /// The most a value is by the unsigned type it was read as.
    fn width_read(&self, value: Value) -> Option<Count> {
        let known = self.state.as_ref()?.facts.wide(value);
        known.or_else(|| self.known_at_start(value, Facts::wide))
    }

    /// A comparison said that `low` is at most `high`, or less where
    /// `strict`, on the path that `flow` is of. A side that is no number
    /// is bounded by the most the other can be, as that is known where
    /// they are compared (`self.state`). `shown`: the two as they are
    /// written, for an error to say what was compared.
    fn learn(&mut self, flow: &mut Flow, low: &Side, high: &Side, strict: bool, shown: (Shown, Shown)) {
        let less = u64::from(strict);
        match (low.id, high.id) {
            (None, None) => {}
            (Some(low_id), None) => {
                let bound = high.number.clone().unwrap_or(Count::from(0u32));
                let most = bound.less(less);
                flow.facts.at_most(low_id, most.clone());
                self.hints.said(Fact::Most(low_id), most, shown.0, shown.1);
                // (nothing is below 0)
                if Count::from(less).at_most(bound).may() {
                    self.read_bounded(low, shown.0);
                }
            }
            (None, Some(high)) => {
                let least = low.number.clone().unwrap_or(Count::from(0u32)).plus(less);
                flow.facts.at_least(high, least.clone());
                self.hints.said(Fact::Least(high), least, shown.0, shown.1);
            }
            (Some(low_id), Some(high_id)) => {
                let pair = self.sums.pair_made(low_id, high_id);
                flow.facts.ordered(pair, strict);
                self.hints.said(Fact::Order(pair), Count::from(less), shown.0, shown.1);
                // (what is above another value is above 0)
                flow.facts.at_least(high_id, Count::from(less));
                if let Some(most) = self.most(high) {
                    flow.facts.at_most(low_id, most.less(less));
                    self.read_bounded(low, shown.0);
                }
            }
        }
    }

    /// The same of the sides of a comparison, one of which may be a place
    /// that it does not narrow.
    fn learn_sides(&mut self, flow: &mut Flow, low: &Compares, high: &Compares, strict: bool, shown: (Shown, Shown)) {
        match (low, high) {
            (Compares::Value(low), Compares::Value(high)) => self.learn(flow, low, high, strict, shown),
            _ => self.learn_place(flow, low, high, strict, shown),
        }
    }

    /// What a comparison of two unsigned numbers says where it holds and
    /// where it does not (reference, Ranged Integers: Narrowing, Two
    /// values). The sides are the operands as they were where each was
    /// computed.
    fn says(&mut self, comparison: &Expr, sides: Option<(Compares, Compares)>) {
        self.said = None;
        let (ExprKind::Compare(op, left, right), Some((a, b))) = (&comparison.kind, sides) else { return };
        let nothing_said = match (&a, &b) {
            (Compares::Value(a), Compares::Value(b)) => self.width(left.ty()).is_none() || (a.id.is_none() && b.id.is_none()),
            _ => false,
        };
        if nothing_said {
            return;
        }
        let (of_a, of_b) = (Shown::of(left.span), Shown::of(right.span));
        let (Some(mut holds), Some(mut fails)) = (self.state.clone(), self.state.clone()) else { return };
        // What is 0 or not: `x != 0` says that `x` is at least 1, and so
        // does `x != n` where `n` may be 0
        let differ = |flow: &mut Flow| {
            for (x, n) in [(&a, &b), (&b, &a)] {
                if let (Compares::Value(Side { id: Some(x), .. }), Compares::Value(Side { number: Some(n), .. })) = (x, n) {
                    if n.is(0u32).may() {
                        flow.facts.at_least(*x, Count::from(1u32));
                    }
                }
            }
        };
        match op {
            BinOp::Lt => {
                self.learn_sides(&mut holds, &a, &b, true, (of_a, of_b));
                self.learn_sides(&mut fails, &b, &a, false, (of_b, of_a));
            }
            BinOp::Le => {
                self.learn_sides(&mut holds, &a, &b, false, (of_a, of_b));
                self.learn_sides(&mut fails, &b, &a, true, (of_b, of_a));
            }
            BinOp::Gt => {
                self.learn_sides(&mut holds, &b, &a, true, (of_b, of_a));
                self.learn_sides(&mut fails, &a, &b, false, (of_a, of_b));
            }
            BinOp::Ge => {
                self.learn_sides(&mut holds, &b, &a, false, (of_b, of_a));
                self.learn_sides(&mut fails, &a, &b, true, (of_a, of_b));
            }
            BinOp::Eq | BinOp::Ne => {
                let (same, other) = if *op == BinOp::Eq { (&mut holds, &mut fails) } else { (&mut fails, &mut holds) };
                self.learn_sides(same, &a, &b, false, (of_a, of_b));
                self.learn_sides(same, &b, &a, false, (of_b, of_a));
                differ(other);
            }
            _ => return,
        }
        self.said = Some((Some(holds), Some(fails)));
    }

    /// A loop's counter is below what it counts to, in the loop's body.
    /// One that no variable holds is 0 at least.
    pub(super) fn counts_below(&mut self, counter: Option<LocalId>, count: &Side, shown: (Shown, Shown)) {
        let register = counter.and_then(|counter| self.register(counter, 0));
        let Some(mut flow) = self.state.clone() else { return };
        let counter = match register {
            Some(register) => {
                let value = flow.facts.value(register);
                Side { number: None, sum: Sum::value(value), id: Some(value), typed: None }
            }
            None => Side::of_number(0),
        };
        self.learn(&mut flow, &counter, count, true, shown);
        self.state = Some(flow);
    }

    /// A `let` gives its variable what its value is: each register holds
    /// the sum that the value is there, or a value of its own, which is
    /// at most what the value's type says (reference, Ranged Integers:
    /// Assigning, Two values).
    pub(super) fn let_holds(&mut self, local: LocalId, value: &Expr, given: Option<TyId>) -> Vec<Option<Count>> {
        // (nothing is said of a value of more registers than a function
        // has: it is refused where they are counted, and is not written
        // out here to be measured)
        if self.types().count(value.ty()) > super::size::MAX_FUNCTION_REGISTERS {
            return Vec::new();
        }
        let mut held = Vec::new();
        self.registers_held(value, given, &mut held);
        self.number_held(value, &held);
        for (index, (holds, most)) in held.iter().enumerate() {
            let Some(register) = self.register(local, index as u32) else { continue };
            if let Some(state) = &mut self.state {
                state.facts.write(register, *holds);
                if let Some(most) = most {
                    state.facts.at_most(*holds, most.clone());
                }
                self.sums.gave(register, *holds);
            }
        }
        held.into_iter().map(|(_, most)| most).collect()
    }

    /// What an assignment of a whole variable gives it, asked where its
    /// value has just been computed and before the variable is written:
    /// the value each register is to hold, as a `let` gives one. Only of
    /// a number of 32 bits or fewer and of a slice, and none where the
    /// value names the variable: `x = x + 1` gives a value of which
    /// nothing is known, as `x += 1` does. The type of the value says
    /// nothing here: from the assignment on the variable is of its
    /// declared type (reference, Ranged Integers: How long it lasts).
    pub(super) fn assignment_holds(&mut self, local: LocalId, written: ExprId, value: &Expr) -> Option<Vec<Value>> {
        if value.is_error() || self.state.is_none() {
            return None;
        }
        let variable = &self.locals[local.0 as usize];
        let ty = variable.ty;
        if !self.word(ty) && !matches!(self.types().kind(ty), TyKind::Slice { .. }) {
            return None;
        }
        // (what the variable was before is gone: `x = x + 1` is no sum of
        // `x`, unless `x` was given what it holds, which nothing writes)
        if self.names_variable(written, &variable.name) && !self.holds_given(local) {
            return None;
        }
        let mut held = Vec::new();
        self.registers_held(value, None, &mut held);
        self.number_held(value, &held);
        // (the registers are asked of from here on, so that the write
        // gives each a value that remembers what it took the place of)
        self.register(local, 0);
        Some(held.into_iter().map(|(holds, _)| holds).collect())
    }

    /// A whole variable of one register is given a number: the value it
    /// holds is that number (`Sums::is_number`), which a proof reads
    /// (`at_most`). It is no range of the variable's type: `x = 50` then
    /// `buf[x]` is an index that nothing proves, and `let n: u32#6 = x`
    /// after `x = 5` takes a `u32`.
    fn number_held(&mut self, value: &Expr, held: &[(Value, Option<Count>)]) {
        let Ty::Is(ty) = value.ty else { return };
        let [(made, _)] = held else { return };
        if !self.word(ty) {
            return;
        }
        // (a number below 0 is held as the bits it is)
        let n = match self.width(ty) {
            None if !self.types().is_address(ty) => self.signed_number(value).map(|n| Count::from(n as u32)),
            _ => self.sum(value).and_then(|sum| self.sums.number_of(&sum)),
        };
        match n {
            Some(n) => self.holds_number(*made, n),
            None => match self.sum(value).filter(|sum| self.sums.open(sum)) {
                Some(sum) => self.sums.is_open_of(*made, &[&sum]),
                None if self.number_open(value) => self.sums.is_open(*made),
                None => {}
            },
        }
    }

    /// The assignment has been said (`write`): its registers hold what
    /// the value was. The value the write made stays in the history, as
    /// what the register held next, for the hints.
    pub(super) fn assignment_gives(&mut self, local: LocalId, held: Vec<Value>) {
        for (index, holds) in held.into_iter().enumerate() {
            let Some(register) = self.register(local, index as u32) else { return };
            let Some(state) = &mut self.state else { return };
            let made = state.facts.value(register);
            state.facts.write(register, holds);
            self.sums.gave(register, holds);
            self.hints.gave(holds, made);
        }
    }

    /// The variables of a pattern in a `let` take the parts of a value:
    /// each register holds a new value, which is at most what its part of
    /// the value is at most, as it was read (`part_most`). A pattern
    /// gives its variables no sum: what is said later of the value is not
    /// said of them.
    pub(super) fn pattern_holds(&mut self, takers: &[super::hir::Taker], value: &Expr, declared: bool) {
        let count = self.types().count(value.ty());
        if self.state.is_none() || count > super::size::MAX_FUNCTION_REGISTERS {
            return;
        }
        let mut most = Vec::new();
        self.part_most(value, declared, &mut most);
        if most.len() as u64 != count {
            return;
        }
        let mut at = 0;
        for taker in takers {
            let part = most.get(at..at + taker.count as usize).unwrap_or(&[]);
            at += taker.count as usize;
            let Some(super::hir::Target { root: super::hir::Place::Local(local), first, .. }) = taker.to else { continue };
            for (index, most) in part.iter().enumerate() {
                let Some(most) = most else { continue };
                let Some(register) = self.register(local, first + index as u32) else { continue };
                let made = self.make();
                if let Some(state) = &mut self.state {
                    state.facts.write(register, made);
                    state.facts.at_most(made, most.clone());
                }
            }
        }
    }

    /// What each register of a value that a pattern takes apart is at
    /// most: by the type the pattern declares, where it declares one; of a
    /// variable or a part of one, what its registers hold; and else by the
    /// type the value has with the ranges of its parts (`with_ranges`),
    /// where a number that is written has the type it is written with.
    fn part_most(&mut self, value: &Expr, declared: bool, out: &mut Vec<Option<Count>>) {
        let ty = value.ty();
        let typed = |checker: &Self, given: TyId, out: &mut Vec<Option<Count>>| out.extend(checker.registers_most(given, ty));
        if declared {
            return typed(self, ty, out);
        }
        if let Some(values) = self.values_read(value) {
            // (and what the type it is declared with says)
            let state = self.state.as_ref();
            let held = values.map(|held| state?.facts.most(held?));
            out.extend(held.zip(self.registers_most(ty, ty)).map(|(held, most)| Count::least_of(held.into_iter().chain(most))));
            return;
        }
        match &value.kind {
            ExprKind::Tuple { parts, order: None, literal: Some(_), .. } if matches!(self.types().kind(ty), TyKind::Tuple(fields) if fields.len() == parts.len()) => {
                for part in parts {
                    self.part_most(part, false, out);
                }
            }
            _ if value.known().is_some() => typed(self, ty, out),
            _ => {
                let ranged = self.with_ranges(value);
                typed(self, ranged, out)
            }
        }
    }

    /// Whether the length of a slice value is given as the number it is:
    /// not that of a string, nor of a literal with a part computed where
    /// it runs, of which the TypeScript compiler has no number either (it
    /// has one of data whose address it knows).
    fn length_given(&self, value: &Expr) -> bool {
        match value.pair(self.types()).map(|[address, _]| &address.kind) {
            Some(ExprKind::Cell { stores, .. }) => stores.is_empty(),
            Some(ExprKind::Data(data)) => {
                let datum = &self.program.data[data.0 as usize];
                datum.name.is_some() || !datum.span.text(self.source).starts_with('"')
            }
            _ => true,
        }
    }

    /// Whether each register of a variable holds a value that a `let` or
    /// an assignment gave it.
    fn holds_given(&self, local: LocalId) -> bool {
        let Some(state) = &self.state else { return false };
        let count = self.types().count(self.locals[local.0 as usize].ty) as u32;
        (0..count)
            .all(|index| self.registers.of(local, index).is_some_and(|register| self.sums.was_given(register, state.facts.value(register))))
    }

    /// Whether an expression that may be a sum names a variable. What is
    /// no part of a sum (a call, an `if`) counts as naming it: such a
    /// value is no sum.
    fn names_variable(&self, e: ExprId, name: &str) -> bool {
        use crate::syntax::ast::ExprKind as E;
        let each = |e: &ExprId| self.names_variable(*e, name);
        match &self.ast.expr(e).kind {
            E::Ident(written) => written.text == name,
            E::Int { .. } | E::Float(_) | E::Str(_) | E::Codepoint(_) | E::Bool(_) | E::None | E::Unit | E::TypeName(_) | E::Sizeof(_) => {
                false
            }
            E::Paren(a)
            | E::Unary { operand: a, .. }
            | E::Cast { expr: a, .. }
            | E::Annotation { expr: a, .. }
            | E::Field { expr: a, .. }
            | E::TupleIndex { expr: a, .. }
            | E::Deref(a)
            | E::Pun { expr: a, .. } => each(a),
            E::Binary { lhs, rhs, .. } => each(lhs) || each(rhs),
            E::Index { expr, index } => each(expr) || each(index),
            E::Range { expr, from, to } => each(expr) || from.as_ref().is_some_and(each) || to.as_ref().is_some_and(each),
            E::Array(elements) => elements.iter().any(each),
            E::Repeat { value, count } => each(value) || each(count),
            E::Tuple(args) => args.iter().any(|arg| match (&arg.name, &arg.value) {
                (_, Some(value)) => each(value),
                (Some(field), None) => field.text == name,
                (None, None) => true,
            }),
            _ => true,
        }
    }

    /// The parts of a literal have been computed, each of the type given:
    /// what it had where it was, before it was given to a field or to the
    /// elements' type. With it goes the range that a `let` is told
    /// (`registers_held`).
    pub(super) fn parts_of(&mut self, literal: Span, types: Vec<Option<TyId>>) {
        self.notes.body.part_types.insert((literal.start, literal.end), types);
    }

    /// The elements of a literal agree on a type: one that had none, a
    /// number or a literal of numbers, has that.
    pub(super) fn parts_meet(&mut self, literal: Span, agreed: TyId) {
        let types = &self.program.types;
        let Some(parts) = self.notes.body.part_types.get_mut(&(literal.start, literal.end)) else { return };
        parts.iter_mut().filter(|ty| ty.is_none_or(|ty| types.untyped(ty))).for_each(|ty| *ty = Some(agreed));
    }

    /// What each register of a value holds, and the most its type says it
    /// is. `given`: the type the value had before it was given to a place
    /// of a type written.
    fn registers_held(&mut self, value: &Expr, given: Option<TyId>, out: &mut Vec<(Value, Option<Count>)>) {
        let ty = value.ty();
        let count = self.types().count(ty) as usize;
        // (a struct or an array of one register is its part)
        if count == 1 && !self.is_compound(ty) {
            let most = Count::least_of(self.most_written(given.unwrap_or(ty)).into_iter().chain(self.most_widened(value, given)));
            let holds = match self.side(value) {
                Some(Side { id: Some(id), .. }) => id,
                _ => match self.sum(value).filter(|sum| self.sums.number_of(sum).is_none()) {
                    Some(sum) => self.sum_id(&sum),
                    None => self.make(),
                },
            };
            // (and what the width of an unsigned number says of it, which
            // the type of a signed or a wider variable does not)
            if let (Some(most), Some(state)) = (self.most_by_width(value), &mut self.state) {
                state.facts.read_as_wide(holds, most);
            }
            return out.push((holds, most));
        }
        // A variable or a part of one: what its registers held. An optional
        // in it is one in the copy too, of which nothing is known: a
        // comparison with none is of the variable it names (reference 2.5)
        if let Some(values) = self.values_read(value) {
            let values: Vec<Option<Value>> = values.collect();
            let most = self.registers_most(given.unwrap_or(ty), ty);
            let optional: Vec<bool> = self.optional_registers(ty).collect();
            return out.extend(values.into_iter().zip(optional).zip(most).map(|((held, optional), most)| {
                let held = held.filter(|_| !optional);
                (held.unwrap_or_else(|| self.make()), most)
            }));
        }
        match &value.kind {
            ExprKind::Tuple { parts, order, .. } if matches!(self.types().kind(ty), TyKind::Tuple(_) | TyKind::Array { .. }) => {
                let types =
                    self.notes.body.part_types.get(&(value.span.start, value.span.end)).filter(|types| types.len() == parts.len()).cloned();
                for field in 0..parts.len() {
                    let part = part_of(order, field);
                    let from = out.len();
                    // (one that had no type where it was written has the one
                    // that its literal met)
                    let own = types.as_ref().and_then(|types| types[part]).filter(|&ty| !self.types().untyped(ty));
                    let own = own.or_else(|| self.types().field_given(given?, ty, field));
                    self.registers_held(&parts[part], own, out);
                    // (a number is also what the type it has in the literal
                    // says: a constant that had no type where it was
                    // written has one here)
                    if let [(_, most)] = &mut out[from..] {
                        *most = Count::least_of(most.take().into_iter().chain(self.most_written(parts[part].ty())));
                    }
                }
            }
            // A slice: its address, and its length
            _ if matches!(self.types().kind(ty), TyKind::Slice { .. }) => {
                out.push((self.make(), None));
                let holds = match self.length_sum(value) {
                    // (a length that is a number: a value that is it)
                    Some(sum) => match self.sums.number_of(&sum) {
                        Some(n) if self.length_given(value) => {
                            let made = self.make();
                            self.holds_number(made, n);
                            made
                        }
                        Some(_) => self.make(),
                        None => self.sum_id(&sum),
                    },
                    None => self.make(),
                };
                out.push((holds, None));
            }
            _ => {
                let most = self.registers_most(given.unwrap_or(ty), ty);
                // (what is read whole is read in each of its parts)
                let read = match &value.kind {
                    ExprKind::At { address, offset, when, .. } => {
                        let memory = self.moments.held(*when).map(|held| held.memory());
                        let place = self.sum(address).and_then(|sum| sum.add(&Sum::number(*offset), 1));
                        memory.zip(place)
                    }
                    _ => None,
                };
                let Some((memory, place)) = read else {
                    return out.extend(most.into_iter().map(|most| (self.make(), most)));
                };
                let mut most = most.into_iter();
                for (at, part) in self.types().leaves(ty) {
                    // (an optional is another at each read, as in a copy, and
                    // a slice is two numbers)
                    let number = match self.types().held(part) {
                        _ if self.types().present(part).is_some() => None,
                        TyKind::Slice { .. } => Some(TyId::U32),
                        _ => self.word(part).then(|| self.types().base(part)),
                    };
                    let count = self.types().count(part) as usize;
                    for (i, most) in (0..).zip(most.by_ref().take(count)) {
                        let at = u32::try_from(at + 4 * i).ok().and_then(|at| place.add(&Sum::number(at), 1));
                        let held = number.zip(at).map(|(number, at)| self.read_at(&at, number, memory));
                        out.push((held.unwrap_or_else(|| self.make()), most));
                    }
                }
            }
        }
    }

    /// The most a number is by the narrower unsigned types that it was
    /// widened from: a `u8` given to a `u32` is below 256 there (reference,
    /// Ranged Integers: Assigning). The width of the variable's own type is
    /// no range of it.
    fn most_widened(&self, value: &Expr, given: Option<TyId>) -> Option<Count> {
        let width = self.width(value.ty())?;
        let narrower = |ty: TyId| self.width(ty).is_some_and(|own| own < width);
        let mut most = given.filter(|&ty| narrower(ty)).and_then(|ty| self.most_of_type(ty));
        let mut e = value;
        while let ExprKind::Convert(super::hir::Conversion::Widen, of) | ExprKind::Known { of, .. } = &e.kind {
            let from = of.ty();
            most = Count::least_of(most.into_iter().chain(self.most_of_type(from).filter(|_| narrower(from))));
            e = of;
        }
        most
    }

    /// Whether a type is one that has a name of its own.
    fn is_named(&self, ty: TyId) -> bool {
        matches!(self.types().written(ty), TyKind::Named { .. })
    }

    /// The type agreed on with the bound that one member has in it.
    pub(super) fn own_bound(&mut self, agreed: TyId, ty: TyId, site: &Expr) -> TyId {
        match self.bound_of(ty, Some(site)) {
            _ if agreed == ty && self.is_named(ty) => ty,
            Some(bound) if self.width(agreed).is_some() => self.below(agreed, Some(bound)),
            _ => agreed,
        }
    }

    /// The type of a value with the range each number of a literal has,
    /// and each register of a variable: what a `let` that writes no type is
    /// said to hold, and what is given to a type that is written.
    pub(super) fn with_ranges(&mut self, value: &Expr) -> TyId {
        let ty = value.ty();
        match &value.kind {
            // (a variable of more registers than a function has is refused,
            // and nothing of it is counted)
            ExprKind::Local(..) | ExprKind::Part { .. }
                if self.width(ty).is_none() && self.types().count(ty) <= super::size::MAX_FUNCTION_REGISTERS =>
            {
                let Some(values) = self.values_read(value) else { return ty };
                let state = self.state.as_ref();
                let most: Vec<Option<Count>> = values.map(|held| state?.facts.most(held?)).collect();
                if most.iter().all(Option::is_none) {
                    return ty;
                }
                self.with_most(ty, &most)
            }
            ExprKind::Repeat(element, n, _) => {
                let elem = self.with_ranges(element);
                self.program.types.array(n, elem)
            }
            ExprKind::Tuple { parts, order: None, literal: Some(_), .. } => match self.types().kind(ty) {
                TyKind::Tuple(fields) if fields.len() == parts.len() => {
                    let (fields, mut parts) = (fields.clone(), parts.iter());
                    let fields = fields.with(|field| parts.next().map_or(field.ty, |part| self.with_ranges(part)));
                    self.program.types.tuple(fields)
                }
                _ => ty,
            },
            _ if self.width(ty).is_some() => self.own_bound(ty, ty, value),
            _ => ty,
        }
    }

    /// The type `ty` of a value with the ranges it was read with: a
    /// variable of several registers, or a part of one, has the range that
    /// each of them has, as one of one register has where it is read.
    pub(super) fn type_read(&mut self, ty: TyId, value: Option<&Expr>) -> TyId {
        match value {
            Some(value) if matches!(value.kind, ExprKind::Local(..) | ExprKind::Part { .. }) && self.is_compound(ty) => {
                self.with_ranges(value)
            }
            _ => ty,
        }
    }

    /// The type of a value that is one of `ty` and at most `most`: the
    /// type itself, and its name, where that says no more than it does.
    fn at_most_in(&mut self, ty: TyId, most: Count) -> TyId {
        // (of a type with no range written, what its width holds)
        let own = self.types().bound(ty).or_else(|| self.width(ty).map(Count::from));
        let below = most.plus(1u32);
        match own.map(|own| (own.at_most(&below), own)) {
            Some((Answer::Yes, _)) => ty,
            Some((Answer::Some, own)) => self.below(ty, Some(own.min(below))),
            Some((Answer::No, _)) | None => self.below(ty, Some(below)),
        }
    }

    /// A type with the range that each register of a value of it has, given
    /// what each is at most: every part takes the registers that are its own.
    /// A type with a name is what its name says, and the elements of an array
    /// have one range, the largest of theirs.
    fn with_most(&mut self, ty: TyId, most: &[Option<Count>]) -> TyId {
        if most.is_empty() || self.is_named(ty) {
            return ty;
        }
        match self.types().kind(ty).clone() {
            TyKind::Tuple(fields) => {
                let of = |at| self.types().field_registers(ty, at);
                let parts: Vec<(u32, u32)> = (0..fields.len()).map(of).collect();
                let mut parts = parts.into_iter().map(|(first, count)| &most[first as usize..][..count as usize]);
                let fields = fields.with(|field| parts.next().map_or(field.ty, |most| self.with_most(field.ty, most)));
                self.program.types.tuple(fields)
            }
            TyKind::Array { len, elem } => {
                let mut elements = most.chunks(self.types().count(elem) as usize);
                let mut joined = elements.next().unwrap_or_default().to_vec();
                for element in elements {
                    for (register, one) in joined.iter_mut().zip(element) {
                        *register = register.take().zip(one.clone()).map(|(a, b)| a.max(b));
                    }
                }
                let elem = self.with_most(elem, &joined);
                self.program.types.array(len, elem)
            }
            _ => match &most[0] {
                Some(most) if self.width(ty).is_some() => self.at_most_in(ty, most.clone()),
                _ => ty,
            },
        }
    }

    /// A type with the range that each number in it is given by a value of
    /// the type `given`, part by part as `registers_most` has it. No register
    /// is written out for it: a value that lies in memory may have a billion.
    pub(super) fn ranged_as(&mut self, given: Option<TyId>, ty: TyId) -> TyId {
        if self.is_named(ty) {
            return ty;
        }
        let parts = self.types().given_below(given, ty).unwrap_or_default();
        let mut parts = parts.into_iter().map(|(given, ty, _)| self.ranged_as(given, ty)).collect::<Vec<_>>().into_iter();
        match self.types().kind(ty).clone() {
            TyKind::Tuple(fields) => {
                let fields = fields.with(|field| parts.next().unwrap_or(field.ty));
                self.program.types.tuple(fields)
            }
            TyKind::Array { len, elem } => self.program.types.array(len, parts.next().unwrap_or(elem)),
            _ if self.width(ty).is_some() => match given.and_then(|given| self.most_written(given)) {
                Some(most) => self.at_most_in(ty, most),
                None => ty,
            },
            _ => ty,
        }
    }

    /// Whether each register of a value of a type is one of an optional.
    fn optional_registers(&self, ty: TyId) -> impl Iterator<Item = bool> + '_ {
        let types = self.types();
        types.leaves(ty).into_iter().flat_map(|(_, part)| std::iter::repeat_n(types.present(part).is_some(), types.count(part) as usize))
    }

    /// The most that each register of a value of `ty` is, as `given` says
    /// it: the type of what that value is made of, or `ty` itself. Each part
    /// has the range of the part it comes from (`Types::given_below`), and a
    /// slice has none, whatever gives it. Asked of a value that registers
    /// hold, which a function has so many of (`MAX_FUNCTION_REGISTERS`).
    fn registers_most(&self, given: TyId, ty: TyId) -> Vec<Option<Count>> {
        let mut out = Vec::with_capacity(self.types().count(ty) as usize);
        self.most_given(Some(given), ty, &mut out);
        out
    }

    fn most_given(&self, given: Option<TyId>, ty: TyId, out: &mut Vec<Option<Count>>) {
        let count = self.types().count(ty) as usize;
        let Some(parts) = self.types().given_below(given, ty) else {
            let most = given.filter(|_| count == 1).and_then(|given| self.most_written(given));
            return out.resize(out.len() + count, most);
        };
        // (what has no register may be there a billion times)
        for (given, ty, times) in parts.into_iter().filter(|_| count > 0) {
            let first = out.len();
            if times > 0 {
                self.most_given(given, ty, out);
            }
            let each = first..out.len();
            (1..times).filter(|_| !each.is_empty()).for_each(|_| out.extend_from_within(each.clone()));
        }
    }

    /// The most a word is by the width of the unsigned type it had, however
    /// it is converted since, where the number is still the same one. So
    /// `p[b as i32]` with a `b: u8` is proven as `p[b]` is, and `p[i]`
    /// after `let i: i32 = b`, or after `i = b` in a wider variable.
    fn most_by_width(&self, mut e: &Expr) -> Option<Count> {
        while let ExprKind::Known { of, .. } = &e.kind {
            e = of;
        }
        let Ty::Is(ty) = e.ty else { return None };
        if !self.word(ty) {
            return None;
        }
        if let ExprKind::Convert(how, of) = &e.kind {
            if self.same_bits(*how, of.ty(), ty) {
                return self.most_by_width(of);
            }
        }
        let given = self.value_read(e).and_then(|value| self.width_read(value));
        Count::least_of(given.into_iter().chain(self.most_of_type(ty)))
    }

    /// An expression as a side that an index or a bound of a range is:
    /// the bits of a word, read as an unsigned number. A signed one below
    /// 0 is above every length so, and is known by the sum it is. One of
    /// which there is no sum is a value of its own.
    pub(super) fn side_asked(&mut self, e: &Expr) -> Side {
        let mut side = self.side(e).unwrap_or_else(|| {
            let sum = self.sum(e).unwrap_or_else(|| Sum::value(self.make()));
            match sum.as_number() {
                Some(n) => Side::of_number(u64::from(n)),
                None => Side { number: None, id: Some(self.sum_id(&sum)), sum, typed: None },
            }
        });
        if side.number.is_none() {
            side.typed = Count::least_of(side.typed.into_iter().chain(self.most_by_width(e)));
        }
        side
    }

    /// The length of a slice as a side, where the slice has just been
    /// computed: none for what is no slice.
    pub(super) fn length_side(&mut self, of: &Expr) -> Option<Side> {
        let Ty::Is(ty) = of.ty else { return None };
        if !matches!(self.types().kind(ty), TyKind::Slice { .. }) {
            return None;
        }
        let sum = match self.length_sum(of) {
            Some(sum) => sum,
            None => Sum::value(self.make()),
        };
        Some(self.sum_side(sum))
    }

    /// Whether an index is known to be below a length (reference 4.7).
    pub(super) fn index_proven(&mut self, index: &Expr, len: &Side) -> bool {
        let index = self.side_asked(index);
        self.at_most(&index, len, true)
    }

    /// Whether a range fits what it is taken of: its start is at most
    /// its end, and its end at most the length (reference 4.8). A start
    /// not written is 0, and an end not written is the length.
    pub(super) fn range_proven(&self, start: Option<&Side>, end: Option<&Side>, len: Option<&Side>) -> bool {
        let zero = Side::of_number(0);
        let start = start.unwrap_or(&zero);
        // (a bound is a word, and no word is more than 4294967295: a length
        // that is that much holds each)
        let every = Count::from(u64::from(u32::MAX));
        let ends = match (end, len) {
            (Some(end), Some(len)) => self.at_most(end, len, false) || self.for_some(every.ordered(self.least_of(len), false)),
            _ => true,
        };
        ends && end.or(len).is_none_or(|end| self.at_most(start, end, false))
    }

    /// The code being checked writes memory: a store, a call, a literal
    /// that is stored into its cell.
    pub(super) fn stored(&mut self) {
        if self.state.is_some() {
            self.stores();
            self.memory_written();
        }
    }

    /// Memory may have been written: what is read from it is another value.
    pub(super) fn memory_written(&mut self) {
        if self.state.is_some() {
            let made = self.make();
            if let Some(state) = &mut self.state {
                let before = state.facts.memory();
                state.facts.memory_written(made);
                self.made_by_write(made, before, None);
            }
        }
    }

    /// Globals may have been written: what is read of one is another value.
    pub(super) fn globals_written(&mut self) {
        let made = self.make();
        if let Some(state) = &mut self.state {
            state.facts.globals_written(made);
        }
    }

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
        let known = match &value.ty {
            Ty::Lit(set) => set.single(),
            Ty::Is(_) => value.known().map(|(number, _)| number),
        };
        let range = match value.ty {
            Ty::Is(ty) if self.width(ty).is_some() => self.types().bound(ty),
            _ => None,
        };
        // (a number in a range that each instance has otherwise is one of it
        // where it is right: it is below what is past it)
        let range = match (range, known.as_ref().and_then(Const::count)) {
            (Some(Count::Open(_)), Some(number)) => Some(number.plus(1u32)),
            (range, _) => range,
        };
        Operand { range, known }
    }

    /// The type of a value below `range`, of the unsigned type `ty`. (There
    /// is a value, so a range that is not known is of one at least.)
    pub(super) fn below(&mut self, ty: TyId, range: Option<Count>) -> TyId {
        let base = self.program.types.base(ty);
        let range = range.map(|range| match range {
            Count::Open(n) => Count::Open(n.fitting(&Ends { least: Some(1.into()), most: None })),
            range => range,
        });
        match (range, self.width(base)) {
            (Some(range), Some(width)) if range.below(width).may() => self.program.types.ranged(base, range),
            _ => base,
        }
    }

    /// Gives the value of an operator the range its operands give it, a
    /// number that is known too: what is made with it has the type.
    pub(super) fn ranged(&mut self, op: BinOp, mut value: Expr, a: &Operand, b: &Operand) -> Expr {
        let Ty::Is(ty) = value.ty else { return value };
        if matches!(value.kind, ExprKind::Compare(..)) {
            let sides = self.comparing.take();
            self.says(&value, sides);
            return value;
        }
        let Some(width) = self.width(ty) else { return value };
        let computed = match &value.kind {
            ExprKind::Binary(..) | ExprKind::Const(_) => true,
            ExprKind::Known { of, .. } => matches!(of.kind, ExprKind::Binary(..)),
            _ => false,
        };
        if !computed {
            return value;
        }
        let range = match op {
            BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr => shift_range(op, a, b, width),
            _ => {
                let mut in_order = None;
                let range = operator_range(op, a, b, width, || *in_order.insert(true));
                // (asked only where the answer decides something)
                match in_order {
                    Some(_) if !self.in_order(&value, a, b) => operator_range(op, a, b, width, || false),
                    _ => range,
                }
            }
        };
        value.ty = Ty::Is(self.below(ty, range));
        value
    }

    /// Whether the right operand of a difference is known to be at most
    /// the left one, so that it does not wrap. Each has the range it had
    /// before the two agreed on a type.
    fn in_order(&mut self, difference: &Expr, a: &Operand, b: &Operand) -> bool {
        let difference = match &difference.kind {
            ExprKind::Known { of, .. } => of,
            _ => difference,
        };
        let ExprKind::Binary(BinOp::Sub, left, right) = &difference.kind else { return false };
        let mut side = |value: &Expr, operand: &Operand| {
            let mut side = self.side(value)?;
            if side.number.is_none() {
                side.typed = Count::least_of(side.typed.into_iter().chain(operand.range.as_ref().map(|range| range.less(1u32))));
            }
            Some(side)
        };
        match (side(left, a), side(right, b)) {
            (Some(a), Some(b)) => self.at_most(&b, &a, false),
            _ => false,
        }
    }

    /// What a member of a set is known to be below: its range, a
    /// constant's value and one more, or all that its type holds. None
    /// for what is not unsigned.
    fn bound_of(&self, ty: TyId, site: Option<&Expr>) -> Option<Count> {
        if let TyKind::Lit(set) = self.types().written(ty) {
            return match set {
                LitSet::Ints(values) => {
                    let most = |most: u128, v: &BigInt| if v.is_negative() { None } else { Some(most.max(v.to_u128()? + 1)) };
                    values.iter().try_fold(0, most).map(Count::from)
                }
                LitSet::Floats(_) => None,
            };
        }
        let width = self.width(ty)?;
        match site.and_then(Expr::known) {
            Some((number, _)) if number.count().is_some() => number.count().map(|n| n.plus(1u32)),
            _ => Some(self.types().bound(ty).unwrap_or(Count::from(width))),
        }
    }

    /// The type that numbers agree on, with the largest of their bounds
    /// (reference, Ranged Integers: joins). It is the type of the first
    /// member that holds a value of each other's, with its name, where
    /// they all have that type or the bound is the one it has.
    pub(super) fn with_bounds<'m>(&mut self, agreed: TyId, members: impl Iterator<Item = (TyId, Option<&'m Expr>)>) -> TyId {
        let Some(width) = self.width(agreed) else { return agreed };
        let members: Vec<_> = members.collect();
        // (a literal has no type to hold the others)
        let own = |ty: TyId| match self.types().written(ty) {
            TyKind::Lit(_) => None,
            _ => Some(self.types().bound(ty).unwrap_or_else(|| self.width(ty).unwrap_or(width).into())),
        };
        let widest = members.iter().filter_map(|&(ty, _)| own(ty)).reduce(|a, b| a.max(b));
        let first = members.iter().map(|&(ty, _)| ty).find(|&ty| self.types().same(self.types().base(ty), agreed) && own(ty) == widest);
        let first = first.unwrap_or(agreed);
        if members.iter().all(|&(ty, _)| ty == first) && self.is_named(first) {
            return first;
        }
        let mut most = Count::from(0u32);
        // (the values of a literal type say it for all of its members)
        let mut met = std::collections::HashSet::new();
        for (ty, site) in members {
            if own(ty).is_none() && !met.insert(ty) {
                continue;
            }
            match self.bound_of(ty, site) {
                Some(bound) => most = most.max(bound),
                None => return agreed,
            }
        }
        match own(first) {
            Some(own) if own == most => first,
            _ if most.any().no() => agreed,
            _ => self.below(agreed, Some(most)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const U32: u128 = 1 << 32;

    fn ranged(n: u128) -> Operand {
        Operand { range: Some(n.into()), ..Operand::default() }
    }

    fn number(n: i64) -> Operand {
        Operand { known: Some(Const::Int(n.into())), ..Operand::default() }
    }

    fn plain() -> Operand {
        Operand::default()
    }

    fn in_type(op: BinOp, a: &Operand, b: &Operand, width: u128, in_order: bool) -> Option<u128> {
        operator_range(op, a, b, width, || in_order).map(|range| range.number().into())
    }

    fn range(op: BinOp, a: &Operand, b: &Operand) -> Option<u128> {
        in_type(op, a, b, U32, false)
    }

    /// The one guard between an answer for some number and code that is
    /// written: nothing makes such an answer outside the look at a
    /// generic's declaration, so no program reaches it.
    #[test]
    fn an_answer_for_some_number_proves_nothing_outside_the_look() {
        let sources = crate::load::Sources::of("main.ents", "func f() {}\n").expect("a program");
        let mut checker = Checker::new(&sources);
        checker.heard = (Span::new(5, 6), 0);
        assert!(!checker.look);
        assert!(checker.for_some(Answer::Yes) && !checker.for_some(Answer::No));
        assert_eq!(checker.open_outside.get(), None);
        assert!(!checker.for_some(Answer::Some), "a proof for code that is written, by a number that no instance has");
        assert_eq!(checker.open_outside.get(), Some(5), "and it is said, as a mistake of the compiler's");
        assert!(!checker.by_some.get());
        // (in the look it is one, and noted as one for some number alone)
        checker.look = true;
        assert!(checker.for_some(Answer::Some) && checker.by_some.get());
        assert_eq!(checker.proven_by(|checker| checker.for_some(Answer::Yes)), (true, false));
        assert_eq!(checker.proven_by(|checker| checker.for_some(Answer::Some)), (true, true));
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
        assert_eq!(shift_range(BinOp::Shr, &plain(), &number(28), U32), Some(16u32.into()));
        assert_eq!(shift_range(BinOp::Shl, &ranged(4), &number(1), U32), None);
    }

    #[test]
    fn a_sum_that_may_wrap_is_plain() {
        assert_eq!(range(BinOp::Add, &ranged(9), &number(1)), Some(10));
        assert_eq!(range(BinOp::Add, &plain(), &number(1)), None);
        assert_eq!(range(BinOp::Add, &ranged(9), &number(4294967290)), None);
        assert_eq!(range(BinOp::Add, &ranged(9), &number(4294967286)), Some(U32 - 1));
        assert_eq!(in_type(BinOp::Add, &ranged(200), &number(100), 256, false), None);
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
        assert_eq!(in_type(BinOp::Sub, &ranged(9), &number(1), U32, true), Some(8));
        assert_eq!(in_type(BinOp::Sub, &ranged(9), &number(20), U32, true), Some(1));
        assert_eq!(range(BinOp::Sub, &ranged(9), &number(0)), Some(9));
        assert_eq!(range(BinOp::Sub, &ranged(9), &ranged(1)), Some(9));
        assert_eq!(in_type(BinOp::Sub, &ranged(9), &ranged(3), U32, true), Some(9));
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
