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

use super::check::Checker;
use super::consts::{Const, LitSet};
use super::flow::{Flow, Value};
use super::hints::{Fact, Shown};
use super::hir::{Expr, ExprKind, LocalId, Ty};
use super::sums::{Side, Sum};
use super::types::{Field, TyId, TyKind};
use crate::span::Span;
use crate::syntax::ast::{BinOp, ExprId};

/// What each part of the literals in a `let`'s value held where the part
/// was computed, by the literal's place: for each part as it is written,
/// the value each of its registers holds and the most its type says of it.
pub type Naming = std::collections::HashMap<(u32, u32), Vec<Vec<(Value, Option<u64>)>>>;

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
    // ------------------------------------------------- the values of registers

    /// The number of a register of a variable.
    pub(super) fn register(&mut self, local: LocalId, index: u32) -> u32 {
        let next = self.registers.len() as u32;
        *self.registers.entry((local.0, index)).or_insert(next)
    }

    /// `count` registers of a variable from `first` on are written: each
    /// holds a new value, of which nothing is known.
    pub(super) fn write(&mut self, local: LocalId, first: u32, count: u32) {
        if self.state.is_none() {
            return;
        }
        self.expects_write(local, first, count);
        // (a variable of more registers than a function has is refused
        // where they are counted: only those that something asked of are
        // looked at, however many it is said to have)
        let written: Vec<u32> = if u64::from(count) > super::size::MAX_FUNCTION_REGISTERS {
            let mut asked: Vec<u32> = self
                .registers
                .keys()
                .filter(|(of, index)| *of == local.0 && *index >= first && index - first < count)
                .map(|&(_, index)| index)
                .collect();
            asked.sort_unstable();
            asked
        } else {
            (first..first + count).collect()
        };
        for index in written {
            // (a register that no fact was asked of has none to lose)
            let Some(&register) = self.registers.get(&(local.0, index)) else { continue };
            let made = self.make();
            if let Some(state) = &mut self.state {
                let before = state.facts.value(register);
                state.facts.write(register, made);
                self.made_by_write(made, before, Some((local, index)));
            }
        }
    }

    /// The register a value is read from, where it is one: a variable,
    /// or a part of one that is held in registers.
    pub(super) fn register_read(&self, value: &Expr) -> Option<(LocalId, u32)> {
        match &value.kind {
            ExprKind::Local(local) => Some((*local, 0)),
            ExprKind::Part { of, index } => {
                let (local, first) = self.register_read(of)?;
                let (at, _) = self.types().field_registers(of.ty(), *index as usize);
                Some((local, first + at))
            }
            _ => None,
        }
    }

    /// A value read from a register has the range that a comparison or a
    /// `let` gave what the register holds (reference, Ranged Integers:
    /// Narrowing).
    pub(super) fn narrowed(&mut self, mut value: Expr) -> Expr {
        let Ty::Is(ty) = value.ty else { return value };
        if self.width(ty).is_none() {
            return value;
        }
        let Some(read) = self.register_read(&value) else { return value };
        let (Some(&register), Some(state)) = (self.registers.get(&(read.0 .0, read.1)), &self.state) else { return value };
        let held = state.facts.value(register);
        if let Some(most) = state.facts.most(held).into_iter().chain(self.sums.entry(held)).min() {
            let own = self.types().bound(ty).map_or(u128::MAX, u128::from);
            value.ty = Ty::Is(self.below(ty, Some(own.min(u128::from(most) + 1))));
        }
        value
    }

    // ------------------------------------------------------ what is known

    /// The most a sum is known to be, by what was said of it and what the
    /// types of its values say.
    fn most_said(&self, id: Option<Value>, typed: Option<u64>) -> Option<u64> {
        let said = id.and_then(|id| self.state.as_ref().and_then(|state| state.facts.most(id)));
        // (and what a sum of a captured variable was at most at every
        // call of the nested function)
        let entered = id.and_then(|id| self.sums.entry(id));
        said.into_iter().chain(typed).chain(entered).min()
    }

    fn least_said(&self, id: Option<Value>) -> u64 {
        id.and_then(|id| self.state.as_ref().map(|state| state.facts.least(id))).unwrap_or(0)
    }

    /// The most a side can be: the number it is, or what was said of its
    /// sum and what its type says.
    pub(super) fn most(&self, side: &Side) -> Option<u64> {
        match side.number {
            Some(n) => Some(n),
            None => self.most_said(side.id, side.typed),
        }
    }

    /// The same for a proof, which knows also what a fill or a copy of so
    /// many elements tested. No variable has a range by that.
    fn most_known(&self, id: Option<Value>, typed: Option<u64>) -> Option<u64> {
        let filled = id.and_then(|id| self.state.as_ref().and_then(|state| state.facts.most_proven(id)));
        self.most_said(id, typed).into_iter().chain(filled).min()
    }

    fn most_proven(&self, side: &Side) -> Option<u64> {
        side.number.or_else(|| self.most_known(side.id, side.typed))
    }

    /// The least a side can be.
    pub(super) fn least_of(&self, side: &Side) -> u64 {
        match side.number {
            Some(n) => n,
            None => self.least_said(side.id),
        }
    }

    /// Whether `a` is known to be at most `b`, or less where `strict`,
    /// as each is: they are one sum, a comparison said so, or the most
    /// one can be is at most the least the other can.
    fn at_most_as_is(&self, a: &Side, b: &Side, strict: bool) -> bool {
        if let (Some(a), Some(b)) = (a.id, b.id) {
            if a == b {
                return !strict;
            }
            let said = self.sums.pair(a, b).and_then(|pair| self.state.as_ref().and_then(|state| state.facts.order(pair)));
            if said.is_some_and(|less| less || !strict) {
                return true;
            }
        }
        match self.most_proven(a) {
            Some(most) => most < self.least_of(b) || (!strict && most == self.least_of(b)),
            None => false,
        }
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
    /// compared, and two facts meet only in a number.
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
        let (given_a, given_b) = (self.as_given(a), self.as_given(b));
        let asked_again = given_a.is_some() || given_b.is_some();
        // (each side as it was compared, and as it is with its numbers)
        let (as_a, as_b) = (a.id, b.id);
        let (a, b) = (given_a.as_ref().unwrap_or(a), given_b.as_ref().unwrap_or(b));
        if asked_again && self.at_most_said(a, b, strict) {
            return true;
        }
        let order = |pair: u32| self.state.as_ref().and_then(|state| state.facts.order(pair));
        // (what is below a value that is a number is below the number,
        // and what is above one is above it; below 0 is nothing)
        let most = as_a
            .into_iter()
            .chain(a.id.filter(|id| Some(*id) != as_a))
            .flat_map(|id| self.sums.above(id))
            .filter_map(|&(high, pair)| u64::from(self.number_given(high)?).checked_sub(u64::from(order(pair)?)));
        let least = as_b
            .into_iter()
            .chain(b.id.filter(|id| Some(*id) != as_b))
            .flat_map(|id| self.sums.below(id))
            .filter_map(|&(low, pair)| Some(u64::from(self.number_given(low)?) + u64::from(order(pair)?)));
        let most = self.most_proven(a).into_iter().chain(most).min();
        let least = least.chain([self.least_of(b)]).max().unwrap_or(0);
        most.is_some_and(|most| most < least || (!strict && most == least))
    }

    /// The number that a sum is by the numbers its values were made for.
    fn number_given(&self, id: Value) -> Option<u32> {
        let mut sum = self.value_sum(id);
        for value in self.value_sum(id).values() {
            sum = sum.with_number(value, self.sums.given(value)?)?;
        }
        sum.as_number()
    }

    /// A side with the number in the place of each value that was made
    /// for one: none where it has no such value.
    pub(super) fn as_given(&self, side: &Side) -> Option<Side> {
        side.number.is_none().then_some(())?;
        let mut sum = side.sum.clone();
        let mut any = false;
        for value in side.sum.values() {
            if let Some(n) = self.sums.given(value) {
                sum = sum.with_number(value, n)?;
                any = true;
            }
        }
        any.then(|| self.side_of(sum))
    }

    fn at_most_said(&self, a: &Side, b: &Side, strict: bool) -> bool {
        if self.at_most_as_is(a, b, strict) {
            return true;
        }
        if let (None, Some((values, Err(less)))) = (a.number, a.sum.moved()) {
            let values = self.side_of(values);
            if self.least_said(values.id) >= u64::from(less) && self.at_most_as_is(&values, b, false) {
                return true;
            }
        }
        if let (None, Some((values, Ok(more)))) = (b.number, b.sum.moved()) {
            let values = self.side_of(values);
            let fits = self.most_known(values.id, None).is_some_and(|most| most + u64::from(more) <= u64::from(u32::MAX));
            if fits && self.at_most_as_is(a, &values, false) {
                return true;
            }
        }
        false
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
                flow.facts.at_most(low_id, high.number.unwrap_or(0).saturating_sub(less));
                self.hints.said(Fact::Most(low_id), shown.0, shown.1);
                // (nothing is below 0)
                if high.number.unwrap_or(0) >= less {
                    self.place_bounded(low, shown.0);
                }
            }
            (None, Some(high)) => {
                flow.facts.at_least(high, low.number.unwrap_or(0) + less);
                self.hints.said(Fact::Least(high), shown.0, shown.1);
            }
            (Some(low_id), Some(high_id)) => {
                let pair = self.sums.pair_made(low_id, high_id);
                flow.facts.ordered(pair, strict);
                self.hints.said(Fact::Order(pair), shown.0, shown.1);
                // (what is above another value is above 0)
                flow.facts.at_least(high_id, less);
                // (what the low one is at most now is a number that the
                // type of the other gave: no comparison wrote it)
                if let Some(most) = self.most(high) {
                    flow.facts.at_most(low_id, most.saturating_sub(less));
                    self.hints.unsaid(Fact::Most(low_id));
                    self.place_bounded(low, shown.0);
                }
            }
        }
    }

    /// What a comparison of two unsigned numbers says where it holds and
    /// where it does not (reference, Ranged Integers: Narrowing, Two
    /// values). The sides are the operands as they were where each was
    /// computed.
    fn says(&mut self, comparison: &Expr, sides: Option<(Side, Side)>) {
        self.said = None;
        let (ExprKind::Compare(op, left, right), Some((a, b))) = (&comparison.kind, sides) else { return };
        // (a side that stands for a place nothing narrows is compared for
        // an error to say so: no proof reads it)
        let stands = self.hints.stands(a.id) || self.hints.stands(b.id);
        if (self.width(left.ty()).is_none() && !stands) || (a.id.is_none() && b.id.is_none()) {
            return;
        }
        let (of_a, of_b) = (Shown::of(left.span), Shown::of(right.span));
        let (Some(mut holds), Some(mut fails)) = (self.state.clone(), self.state.clone()) else { return };
        // What is 0 or not: `x != 0` says that `x` is at least 1
        let differ = |flow: &mut Flow| {
            for (x, n) in [(&a, &b), (&b, &a)] {
                if let (Some(x), Some(0)) = (x.id, n.number) {
                    flow.facts.at_least(x, 1);
                }
            }
        };
        match op {
            BinOp::Lt => {
                self.learn(&mut holds, &a, &b, true, (of_a, of_b));
                self.learn(&mut fails, &b, &a, false, (of_b, of_a));
            }
            BinOp::Le => {
                self.learn(&mut holds, &a, &b, false, (of_a, of_b));
                self.learn(&mut fails, &b, &a, true, (of_b, of_a));
            }
            BinOp::Gt => {
                self.learn(&mut holds, &b, &a, true, (of_b, of_a));
                self.learn(&mut fails, &a, &b, false, (of_a, of_b));
            }
            BinOp::Ge => {
                self.learn(&mut holds, &b, &a, false, (of_b, of_a));
                self.learn(&mut fails, &a, &b, true, (of_a, of_b));
            }
            BinOp::Eq | BinOp::Ne => {
                let (same, other) = if *op == BinOp::Eq { (&mut holds, &mut fails) } else { (&mut fails, &mut holds) };
                self.learn(same, &a, &b, false, (of_a, of_b));
                self.learn(same, &b, &a, false, (of_b, of_a));
                differ(other);
            }
            _ => return,
        }
        self.said = Some((Some(holds), Some(fails)));
    }

    /// A loop's counter is below what it counts to, in the loop's body.
    /// One that no variable holds is 0 at least.
    pub(super) fn counts_below(&mut self, counter: Option<LocalId>, count: &Side, shown: (Shown, Shown)) {
        let register = counter.map(|counter| self.register(counter, 0));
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
    pub(super) fn let_holds(&mut self, local: LocalId, value: &Expr, given: Option<TyId>, named: &Naming) -> Vec<Option<u64>> {
        // (nothing is said of a value of more registers than a function
        // has: it is refused where they are counted, and is not written
        // out here to be measured)
        if self.types().count(value.ty()) > super::size::MAX_FUNCTION_REGISTERS {
            return Vec::new();
        }
        let mut held = Vec::new();
        self.registers_held(value, given, named, &mut held);
        self.number_held(value, &held);
        for (index, (holds, most)) in held.iter().enumerate() {
            let register = self.register(local, index as u32);
            if let Some(state) = &mut self.state {
                state.facts.write(register, *holds);
                if let Some(most) = most {
                    state.facts.at_most(*holds, *most);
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
        let number = self.word(ty) || self.types().int(ty).is_some_and(|(bits, _)| bits <= 32);
        if !number && !matches!(self.types().kind(ty), TyKind::Slice { .. }) {
            return None;
        }
        // (what the variable was before is gone: `x = x + 1` is no sum of
        // `x`, unless `x` was given what it holds, which nothing writes)
        if self.names_variable(written, &variable.name) && !self.holds_given(local) {
            return None;
        }
        let mut held = Vec::new();
        self.registers_held(value, None, &Naming::default(), &mut held);
        self.number_held(value, &held);
        // (the registers are asked of from here on, so that the write
        // gives each a value that remembers what it took the place of)
        for index in 0..held.len() as u32 {
            self.register(local, index);
        }
        Some(held.into_iter().map(|(holds, _)| holds).collect())
    }

    /// A whole variable of one register is given a number: the value it
    /// holds is that number (`Sums::is_number`), which a proof reads
    /// (`at_most`). It is no range of the variable's type: `x = 50` then
    /// `buf[x]` is an index that nothing proves, and `let n: u32#6 = x`
    /// after `x = 5` takes a `u32`.
    fn number_held(&mut self, value: &Expr, held: &[(Value, Option<u64>)]) {
        let Ty::Is(ty) = value.ty else { return };
        let [(made, _)] = held else { return };
        // (a signed variable too: a number that is not below 0)
        if !self.word(ty) && !self.types().int(ty).is_some_and(|(bits, _)| bits <= 32) {
            return;
        }
        if let Some(n) = self.sum(value).and_then(|sum| sum.as_number()) {
            self.sums.is_number(*made, n);
        }
    }

    /// The assignment has been said (`write`): its registers hold what
    /// the value was. The value the write made stays in the history, as
    /// what the register held next, for the hints.
    pub(super) fn assignment_gives(&mut self, local: LocalId, held: Vec<Value>) {
        for (index, holds) in held.into_iter().enumerate() {
            let register = self.register(local, index as u32);
            let Some(state) = &mut self.state else { return };
            let made = state.facts.value(register);
            state.facts.write(register, holds);
            self.sums.gave(register, holds);
            self.hints.gave(holds, made);
        }
    }

    /// Whether an expression that may be a sum names a variable. What is
    /// no part of a sum (a call, an `if`) counts as naming it: such a
    /// value is no sum.
    /// The variables of a pattern in a `let` take the parts of a value:
    /// each register holds a new value, which is at most what its part of
    /// the value is at most where the `let` runs (`part_most`). A pattern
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
                let Some(most) = *most else { continue };
                let register = self.register(local, first + index as u32);
                let made = self.make();
                if let Some(state) = &mut self.state {
                    state.facts.write(register, made);
                    state.facts.at_most(made, most);
                }
            }
        }
    }

    /// What each register of a value that a pattern takes apart is at
    /// most: by the type the pattern declares, where it declares one; of a
    /// variable or a part of one, what its registers hold; and else by the
    /// type the value has with the ranges of its parts (`with_ranges`),
    /// where a number that is written has the type it is written with.
    fn part_most(&mut self, value: &Expr, declared: bool, out: &mut Vec<Option<u64>>) {
        let ty = value.ty();
        let typed = |checker: &Self, ty: TyId, out: &mut Vec<Option<u64>>| {
            let mut bounds = Vec::new();
            checker.register_bounds(ty, &mut bounds);
            out.extend(bounds.into_iter().map(|bound| bound.map(|bound| bound.saturating_sub(1))));
        };
        if declared {
            return typed(self, ty, out);
        }
        if let Some((local, first)) = self.register_read(value) {
            for index in 0..self.types().count(ty) as u32 {
                let register = self.register(local, first + index);
                out.push(self.state.as_ref().and_then(|state| state.facts.most(state.facts.value(register))));
            }
            return;
        }
        match &value.kind {
            ExprKind::Tuple { parts, order: None, literal: Some(_) } if matches!(self.types().kind(ty), TyKind::Tuple(fields) if fields.len() == parts.len()) => {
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
        let ExprKind::Tuple { parts, literal: None, .. } = &value.kind else { return true };
        match parts.first().map(|address| &address.kind) {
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
        (0..count).all(|index| {
            self.registers.get(&(local.0, index)).is_some_and(|&register| self.sums.was_given(register, state.facts.value(register)))
        })
    }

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
            E::Tuple(args) => args.iter().any(|arg| match (&arg.name, &arg.value) {
                (_, Some(value)) => each(value),
                (Some(field), None) => field.text == name,
                (None, None) => true,
            }),
            _ => true,
        }
    }

    /// The literal at a place is computed from here on: nothing is said
    /// of its parts yet.
    pub(super) fn literal_begins(&mut self, literal: Span) {
        if let Some(naming) = &mut self.naming {
            naming.insert((literal.start, literal.end), Vec::new());
        }
    }

    /// A part of a literal has just been computed: what its registers
    /// hold is said here, where it is so. A part computed after it may
    /// write the variable or the memory it read, and what the registers
    /// and memory hold once the whole literal has run is another matter
    /// (reference, Ranged Integers: How long it lasts). `given`: the type
    /// it had before it was given to a field of a type written.
    pub(super) fn part_held(&mut self, literal: Span, part: &Expr, given: Option<TyId>) {
        let Some(named) = self.naming.take() else { return };
        let mut held = Vec::new();
        match part.ty {
            // (a number with no type yet is one register, and a constant)
            Ty::Lit(_) => held.push((self.make(), None)),
            Ty::Is(ty) if self.types().count(ty) <= super::size::MAX_FUNCTION_REGISTERS => {
                self.registers_held(part, given, &named, &mut held);
            }
            // (one of too many registers is not written out: with a part
            // missing, the literal says nothing of any)
            Ty::Is(_) => {
                self.naming = Some(named);
                return;
            }
        }
        let mut named = named;
        if let Some(parts) = named.get_mut(&(literal.start, literal.end)) {
            parts.push(held);
        }
        self.naming = Some(named);
    }

    /// What each register of a value holds, and the most its type says it
    /// is. `given`: the type the value had before it was given to a place
    /// of a type written. Asked where the value has just been computed:
    /// a register or memory that it read holds what it held. The parts of
    /// a literal were computed one after another, so each was asked in its
    /// turn (`part_held`), and is found in `named` by the literal's place.
    fn registers_held(&mut self, value: &Expr, given: Option<TyId>, named: &Naming, out: &mut Vec<(Value, Option<u64>)>) {
        let ty = value.ty();
        let count = self.types().count(ty) as usize;
        if count == 1 {
            // (the width of a narrow type is no range of the variable)
            let most = self.most_written(given.unwrap_or(ty));
            let holds = match self.side(value) {
                Some(Side { id: Some(id), .. }) => id,
                _ => match self.sum(value).filter(|sum| sum.as_number().is_none()) {
                    Some(sum) => self.sum_id(&sum),
                    None => self.make(),
                },
            };
            return out.push((holds, most));
        }
        // A variable or a part of one: what its registers hold
        if let Some((local, first)) = self.register_read(value) {
            for index in 0..count as u32 {
                let register = self.register(local, first + index);
                let holds = self.state.as_ref().map_or(register, |state| state.facts.value(register));
                out.push((holds, None));
            }
            return;
        }
        let before = out.len();
        match &value.kind {
            ExprKind::Tuple { parts, order, .. } if matches!(self.types().kind(ty), TyKind::Tuple(_) | TyKind::Array { .. }) => {
                // (each part as it was where it was computed: a literal
                // of which a part was not said, or that is not laid out
                // as its parts are, holds what its type says and no more)
                if let Some(said) = named.get(&(value.span.start, value.span.end)).filter(|said| said.len() == parts.len()) {
                    for field in 0..parts.len() {
                        let part = order.as_ref().map_or(field, |order| order[field] as usize);
                        match said[part][..] {
                            // (a number is also what the type it has in
                            // the literal says: a constant that had no
                            // type where it was written has one here)
                            [(holds, most)] => {
                                let typed = self.most_written(parts[part].ty());
                                out.push((holds, most.into_iter().chain(typed).min()));
                            }
                            _ => out.extend(said[part].iter().copied()),
                        }
                    }
                }
            }
            // A slice: its address, and its length
            _ if matches!(self.types().kind(ty), TyKind::Slice { .. }) => {
                out.push((self.make(), None));
                let holds = match self.length_sum(value) {
                    // (a length that is a number: a value that is it)
                    Some(sum) => match sum.as_number() {
                        Some(n) if self.length_given(value) => {
                            let made = self.make();
                            self.sums.is_number(made, n);
                            made
                        }
                        Some(_) => self.make(),
                        None => self.sum_id(&sum),
                    },
                    None => self.make(),
                };
                out.push((holds, None));
            }
            _ => {}
        }
        if out.len() - before != count {
            out.truncate(before);
            let mut bounds = Vec::new();
            self.register_bounds(given.unwrap_or(ty), &mut bounds);
            bounds.resize(count, None);
            out.extend(bounds.into_iter().map(|bound| (self.make(), bound.map(|bound| bound - 1))));
        }
    }

    /// The type agreed on with the bound that one member has in it.
    pub(super) fn own_bound(&mut self, agreed: TyId, ty: TyId, site: &Expr) -> TyId {
        match self.bound_of(ty, Some(site)) {
            Some(bound) if self.width(agreed).is_some() => self.below(agreed, Some(bound)),
            _ => agreed,
        }
    }

    /// The type of a value with the range each number of a literal has:
    /// what a `let` that writes no type is said to hold.
    pub(super) fn with_ranges(&mut self, value: &Expr) -> TyId {
        let ty = value.ty();
        match &value.kind {
            ExprKind::Repeat(element, n) => {
                let elem = self.with_ranges(element);
                self.program.types.array(*n, elem)
            }
            ExprKind::Tuple { parts, order: None, literal: Some(_) } => match self.types().kind(ty) {
                TyKind::Tuple(fields) if fields.len() == parts.len() => {
                    let names: Vec<_> = fields.iter().map(|field| field.name.clone()).collect();
                    let fields = names.into_iter().zip(parts).map(|(name, part)| Field { name, ty: self.with_ranges(part) }).collect();
                    self.program.types.tuple(fields)
                }
                _ => ty,
            },
            _ if self.width(ty).is_some() => self.own_bound(ty, ty, value),
            _ => ty,
        }
    }

    /// The bound of each register of a value of a type, where it has one.
    fn register_bounds(&self, ty: TyId, out: &mut Vec<Option<u64>>) {
        match self.types().kind(ty) {
            TyKind::Tuple(fields) => {
                for field in fields.clone() {
                    self.register_bounds(field.ty, out);
                }
            }
            TyKind::Array { len, elem } => {
                let (len, elem) = (*len, *elem);
                let mut one = Vec::new();
                self.register_bounds(elem, &mut one);
                // (an array of no range has none to give, however long)
                if one.iter().all(Option::is_none) {
                    out.resize(out.len() + one.len() * len as usize, None);
                } else {
                    for _ in 0..len {
                        out.extend(one.iter().copied());
                    }
                }
            }
            _ => {
                let count = self.types().count(ty) as usize;
                let bound = if count == 1 && self.width(ty).is_some() { self.types().bound(ty) } else { None };
                out.resize(out.len() + count.max(usize::from(bound.is_some())), bound);
            }
        }
    }

    /// The most an index or a bound of a range is by the width of the
    /// place it reads: a variable, a global or a place in memory of a narrow
    /// unsigned type that is cast to 32 bits is still at most what its
    /// width holds, so `p[b as u32]` with a `b: u8` is proven as `p[b]`
    /// is. A comparison with such a cast teaches nothing of the kind.
    fn most_before_cast(&self, e: &Expr) -> Option<u64> {
        fn unknown(mut e: &Expr) -> &Expr {
            while let ExprKind::Known { of, .. } = &e.kind {
                e = of;
            }
            e
        }
        let Ty::Is(ty) = e.ty else { return None };
        let ExprKind::Convert(_, of) = &unknown(e).kind else { return None };
        if self.width(ty) != Some(1 << 32) {
            return None;
        }
        let of = unknown(of);
        let Ty::Is(narrow) = of.ty else { return None };
        fn place(e: &Expr) -> bool {
            match &e.kind {
                ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::At { .. } => true,
                ExprKind::Part { of, .. } => place(of),
                _ => false,
            }
        }
        if !place(of) {
            return None;
        }
        let unsigned = self.types().int(narrow).is_some_and(|(_, signed)| !signed);
        self.width(narrow).filter(|&narrow| unsigned && narrow < 1 << 32).map(|narrow| narrow as u64 - 1)
    }

    /// An expression as a side that is asked of: one that is no unsigned
    /// number is a value of which nothing is known.
    pub(super) fn side_asked(&mut self, e: &Expr) -> Side {
        match self.side(e) {
            Some(mut side) => {
                if side.number.is_none() {
                    side.typed = side.typed.into_iter().chain(self.most_before_cast(e)).min();
                }
                side
            }
            None => {
                let value = self.make();
                Side { number: None, sum: Sum::value(value), id: Some(value), typed: None }
            }
        }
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
        Some(match sum.as_number() {
            Some(n) => Side::of_number(u64::from(n)),
            None => Side { number: None, id: Some(self.sum_id(&sum)), sum, typed: None },
        })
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
        let ends = match (end, len) {
            (Some(end), Some(len)) => self.at_most(end, len, false),
            _ => true,
        };
        ends && end.or(len).is_none_or(|end| self.at_most(start, end, false))
    }

    /// The code being checked writes memory: a store, a call, a literal
    /// that is stored into its cell.
    pub(super) fn stored(&mut self) {
        self.expects_store();
        self.memory_written();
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
        if matches!(value.kind, ExprKind::Compare(..)) {
            let sides = self.comparing.take();
            self.says(&value, sides);
            return value;
        }
        let Some(width) = self.width(ty) else { return value };
        // (a number that is known and written out as it stands, what is
        // computed with a size or with the length of a receiver that is
        // computed, has the range its operands give it, as any value has)
        let computed = match &value.kind {
            ExprKind::Binary(..) => true,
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
                    Some(_) if !self.in_order(&value) => operator_range(op, a, b, width, || false),
                    _ => range,
                }
            }
        };
        value.ty = Ty::Is(self.below(ty, range));
        value
    }

    /// Whether the right operand of a difference is known to be at most
    /// the left one, so that it does not wrap.
    fn in_order(&mut self, difference: &Expr) -> bool {
        let difference = match &difference.kind {
            ExprKind::Known { of, .. } => of,
            _ => difference,
        };
        let ExprKind::Binary(BinOp::Sub, a, b) = &difference.kind else { return false };
        match (self.side(a), self.side(b)) {
            (Some(a), Some(b)) => self.at_most(&b, &a, false),
            _ => false,
        }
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
