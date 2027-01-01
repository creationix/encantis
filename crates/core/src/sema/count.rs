//! A number that is about a type or about what a value may be: the length of
//! an array, the bound of a range, a size, and the most and the least that a
//! proof knows of a number (docs/design/rust-compiler.md, Generic functions).
//!
//! In a function that is compiled each is known. In the check of a generic's
//! declaration some are not (`Amount`): `sizeof(T)` is what each instance
//! has. There a question about two numbers is answered `Some`, for some
//! numbers, but where what is known of them decides it for each
//! (`least_more`), and an `Answer` is no `bool`, so whatever asks says what
//! it does with that:
//!
//! - an error is said only of a `No` (`no`), as an instance may be right;
//! - where `Some` decides between two ways to go on, it takes the one on
//!   which more is known (`may`), which has to accept all that the other does.
//!
//! What the check goes through or lays out, it does for one (`laid`): no
//! code is made of what it finds.

use std::fmt;

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};

use super::amount::{Amount, Ends, Side, Step};
use crate::syntax::ast::BinOp;

/// (`==` is whether two are written alike, for the tables that find a type
/// by what it is: whether they are one number is `is`)
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Count {
    Known(Wide),
    /// Each instance's own
    Open(Amount),
}

/// A number of 128 bits that lies as one of 64 does: a value holds counts,
/// and is moved about as what a step gives.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(C, packed(8))]
pub struct Wide(u128);

impl Wide {
    pub fn get(self) -> u128 {
        self.0
    }

    /// (More than a `u64` holds is its most: no memory holds as much, and
    /// no bound of a type is it.)
    pub fn narrow(self) -> u64 {
        u64::try_from(self.0).unwrap_or(u64::MAX)
    }
}

impl fmt::Debug for Wide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.get())
    }
}

/// Whether something is so of two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Answer {
    Yes,
    No,
    /// For some numbers it is, or that is all that is known here
    Some,
}

impl Answer {
    /// Whether it is so for no number: what an error may be said of.
    pub fn no(self) -> bool {
        self == Answer::No
    }

    /// Whether it is so for some number at least.
    pub fn may(self) -> bool {
        self != Answer::No
    }

    /// Whether this is so and another.
    pub fn and(self, other: Answer) -> Answer {
        match (self, other) {
            (Answer::No, _) | (_, Answer::No) => Answer::No,
            (Answer::Yes, Answer::Yes) => Answer::Yes,
            _ => Answer::Some,
        }
    }
}

impl From<bool> for Answer {
    fn from(so: bool) -> Answer {
        if so {
            Answer::Yes
        } else {
            Answer::No
        }
    }
}

impl Count {
    pub fn known(&self) -> Option<u64> {
        match self {
            Count::Known(n) => Some(n.narrow()),
            Count::Open(_) => None,
        }
    }

    /// The number, where code is made: each is known there.
    pub fn number(&self) -> u64 {
        self.known().expect("a number of a function that is compiled is known")
    }

    /// The least it may be: 0 where nothing is known of it.
    pub fn least(&self) -> u64 {
        match self {
            Count::Known(n) => n.narrow(),
            Count::Open(_) => self.ends().least.map_or(0, |least| least.to_u64().unwrap_or(if least.is_negative() { 0 } else { u64::MAX })),
        }
    }

    /// The number, and 1 for one that is not known: for what goes through
    /// so many or lays them out, which nothing is made of there.
    pub fn laid(&self) -> u64 {
        self.known().unwrap_or(1)
    }

    /// The least and the most it may be, where more than that is not known.
    pub fn ends(&self) -> Ends {
        Side::from(self).ends()
    }

    /// Whether the two are one number.
    pub fn is(&self, other: impl Into<Count>) -> Answer {
        let other = other.into();
        self.at_most(&other).and(other.at_most(self))
    }

    pub fn at_most(&self, other: impl Into<Count>) -> Answer {
        match other.into().below(self) {
            Answer::Yes => Answer::No,
            Answer::No => Answer::Yes,
            Answer::Some => Answer::Some,
        }
    }

    pub fn below(&self, other: impl Into<Count>) -> Answer {
        match (self, other.into()) {
            (Count::Known(a), Count::Known(b)) => (*a < b).into(),
            (_, other) => Side::from(self).below(&Side::from(&other)),
        }
    }

    /// `at_most`, or `below` where `strict`.
    pub fn ordered(&self, other: impl Into<Count>, strict: bool) -> Answer {
        if strict {
            self.below(other)
        } else {
            self.at_most(other)
        }
    }

    /// Whether a number is the index of one of so many.
    pub fn has(&self, index: &Side) -> Answer {
        Side::Known((-1).into()).below(index).and(index.below(&Side::from(self)))
    }

    /// Whether there is one at least.
    pub fn any(&self) -> Answer {
        Count::from(0u32).below(self)
    }

    fn with(&self, step: Step, other: impl Into<Count>, give: impl FnOnce(u128, u128) -> u128) -> Count {
        match (self, other.into()) {
            (Count::Known(a), Count::Known(b)) => give(a.get(), b.get()).into(),
            (a, b) => match Amount::computed(step, [Side::from(a), Side::from(&b)]) {
                Side::Known(n) => n.to_u128().unwrap_or(0).into(),
                Side::Open(amount) => Count::Open(amount),
                Side::Real(..) | Side::None => unreachable!("a step gives a whole number"),
            },
        }
    }

    // What is computed stops at the ends of a `u128`: no type has as many
    // values, and nothing is less than none

    pub fn plus(&self, other: impl Into<Count>) -> Count {
        match (self, other.into()) {
            (Count::Open(n), Count::Known(by)) => Count::Open(n.moved(&by.get().into())),
            (_, other) => self.with(Step::Op(BinOp::Add), other, u128::saturating_add),
        }
    }

    /// (Of a number that each instance has otherwise it is the difference:
    /// it is less than none only for the numbers of an instance that is
    /// refused, a range without a value, and where nothing runs, `x < 0`.)
    pub fn less(&self, other: impl Into<Count>) -> Count {
        match (self, other.into()) {
            (Count::Open(n), Count::Known(by)) => Count::Open(n.moved(&-BigInt::from(by.get()))),
            (_, other) => self.with(Step::Op(BinOp::Sub), other, u128::saturating_sub),
        }
    }

    pub fn times(&self, other: impl Into<Count>) -> Count {
        self.with(Step::Op(BinOp::Mul), other, u128::saturating_mul)
    }

    /// How many times the other goes into it.
    pub fn over(&self, other: impl Into<Count>) -> Count {
        self.with(Step::Op(BinOp::Div), other, |a, b| a.checked_div(b).unwrap_or(0))
    }

    /// It without so many of its low bits.
    pub fn shifted(&self, by: impl Into<Count>) -> Count {
        self.with(Step::Op(BinOp::Shr), by, |a, by| if by < 128 { a >> by } else { 0 })
    }

    pub fn min(&self, other: impl Into<Count>) -> Count {
        self.with(Step::Min, other, u128::min)
    }

    pub fn max(&self, other: impl Into<Count>) -> Count {
        self.with(Step::Max, other, u128::max)
    }

    /// The least of what is known to be at least a number: none where
    /// nothing is.
    pub fn least_of(of: impl IntoIterator<Item = Count>) -> Option<Count> {
        of.into_iter().reduce(|a, b| a.min(b))
    }
}

impl From<u128> for Count {
    fn from(n: u128) -> Count {
        Count::Known(Wide(n))
    }
}

impl From<u64> for Count {
    fn from(n: u64) -> Count {
        u128::from(n).into()
    }
}

impl From<u32> for Count {
    fn from(n: u32) -> Count {
        u128::from(n).into()
    }
}

impl From<&Count> for Count {
    fn from(of: &Count) -> Count {
        of.clone()
    }
}

/// The number as an error shows it.
impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Count::Known(n) => write!(f, "{}", n.get()),
            Count::Open(amount) => write!(f, "{amount}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::types::{TyId, Types};
    use super::*;

    #[test]
    fn a_question_about_a_number_that_is_not_known_is_answered_some() {
        let three = Count::from(3u32);
        let open = Count::Open(Amount::given("n"));
        assert_eq!(three.below(3u32), Answer::No);
        assert_eq!(three.at_most(3u32), Answer::Yes);
        for answer in [three.below(&open), open.is(&three), open.any()] {
            assert_eq!(answer, Answer::Some);
            assert!(answer.may() && !answer.no());
        }
        // (but where it is so whatever the number is)
        assert_eq!((open.is(&open), open.below(open.plus(1u32)), open.plus(1u32).is(&open)), (Answer::Yes, Answer::Yes, Answer::No));
        assert!(three.plus(&open) != three && three.plus(&open) == three.plus(&open));
        assert_eq!(three.less(4u32), 0u32.into());
        assert_eq!(Count::least_of([three.clone(), 2u32.into()]), Some(2u32.into()));
        assert_eq!(Count::least_of([open.clone(), open.clone()]), Some(open));
    }

    /// The types tell a length and a bound that are not known apart from
    /// each that is, and say that they may be any.
    #[test]
    fn a_type_with_a_number_that_is_not_known_may_be_each() {
        let mut types = Types::default();
        let n = Count::Open(Amount::given("n"));
        let (three, four, open) = (types.array(3u32, TyId::U8), types.array(4u32, TyId::U8), types.array(&n, TyId::U8));
        assert!(!types.same(three, four));
        assert!(open != three && types.same(open, three) && types.same(four, open));
        let [three, four, open] = [three, four, open].map(|array| types.pointer(false, array));
        assert!(!types.widens(three, four));
        assert!(types.widens(open, three) && types.widens(four, open));

        let (small, below) = (types.ranged(TyId::U32, 4u32), types.ranged(TyId::U32, &n));
        assert!(!types.widens(TyId::U32, small));
        assert!(types.widens(small, below) && types.widens(below, small) && types.widens(below, TyId::U8));
        // (behind an address that writes a type is that type, and a range
        // of all of a type is the type)
        let [small, below, all] = [small, below, TyId::U32].map(|to| types.pointer(true, to));
        assert!(!types.widens(small, all) && !types.widens(all, small));
        assert!(types.widens(below, small) && types.widens(small, below) && types.widens(all, below));
        assert_eq!(types.size(open), 4u32.into());
        let held = types.array(&n, TyId::U32);
        assert_eq!((types.size(held), types.laid(held)), (Count::from(4u32).times(&n), 4));
    }
}
