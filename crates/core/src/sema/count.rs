//! A number that is about a type or about what a value may be: the length of
//! an array, the bound of a range, a size, and the most and the least that a
//! proof knows of a number (docs/design/rust-compiler.md, Generic functions).
//!
//! In a function that is compiled each is known. In the check of a generic's
//! declaration some are not: `sizeof(T)` is what each instance has. There a
//! question about two numbers is answered `Some`, for some numbers, and an
//! `Answer` is no `bool`, so whatever asks says what it does with that:
//!
//! - an error is said only of a `No` (`no`), as an instance may be right;
//! - where `Some` decides between two ways to go on, it takes the one on
//!   which more is known (`may`), which has to accept all that the other does.
//!
//! What the check goes through or lays out, it does for one (`laid`): no
//! code is made of what it finds.

use std::fmt;

use super::whole::Whole;

/// (`==` is whether two are written alike, for the tables that find a type
/// by what it is: whether they are one number is `is`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Count {
    Known(Whole),
    /// Each instance's own
    Open,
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
    /// The number: the most of a `u64` for a larger one, which is the bound
    /// of a wide integer (`whole`) and no length or size that memory holds.
    pub fn known(self) -> Option<u64> {
        self.whole().map(Whole::narrow)
    }

    pub fn whole(self) -> Option<Whole> {
        match self {
            Count::Known(n) => Some(n),
            Count::Open => None,
        }
    }

    /// The number, where code is made: each is known there.
    pub fn number(self) -> u64 {
        self.known().expect("a number of a function that is compiled is known")
    }

    /// The number, and 1 for one that is not known: for what goes through
    /// so many or lays them out, which nothing is made of there.
    pub fn laid(self) -> u64 {
        self.known().unwrap_or(1)
    }

    fn asks(self, other: impl Into<Count>, so: impl FnOnce(Whole, Whole) -> bool) -> Answer {
        match (self, other.into()) {
            (Count::Known(a), Count::Known(b)) => so(a, b).into(),
            _ => Answer::Some,
        }
    }

    /// Whether the two are one number.
    pub fn is(self, other: impl Into<Count>) -> Answer {
        self.asks(other, |a, b| a == b)
    }

    pub fn at_most(self, other: impl Into<Count>) -> Answer {
        self.asks(other, |a, b| a <= b)
    }

    pub fn below(self, other: impl Into<Count>) -> Answer {
        self.asks(other, |a, b| a < b)
    }

    /// `at_most`, or `below` where `strict`.
    pub fn ordered(self, other: impl Into<Count>, strict: bool) -> Answer {
        if strict {
            self.below(other)
        } else {
            self.at_most(other)
        }
    }

    /// Whether there is one at least.
    pub fn any(self) -> Answer {
        Count::from(0u32).below(self)
    }

    fn with(self, other: impl Into<Count>, give: impl FnOnce(Whole, Whole) -> Whole) -> Count {
        match (self, other.into()) {
            (Count::Known(a), Count::Known(b)) => Count::Known(give(a, b)),
            _ => Count::Open,
        }
    }

    // What is computed stops at the ends of a `Whole`: no type has as many
    // values, and nothing is less than none

    pub fn plus(self, other: impl Into<Count>) -> Count {
        self.with(other, Whole::plus)
    }

    pub fn less(self, other: impl Into<Count>) -> Count {
        self.with(other, Whole::less)
    }

    pub fn times(self, other: impl Into<Count>) -> Count {
        self.with(other, Whole::times)
    }

    /// How many times the other goes into it.
    pub fn over(self, other: impl Into<Count>) -> Count {
        self.with(other, Whole::over)
    }

    pub fn min(self, other: impl Into<Count>) -> Count {
        self.with(other, Whole::min)
    }

    pub fn max(self, other: impl Into<Count>) -> Count {
        self.with(other, Whole::max)
    }

    /// The least of what is known to be at least a number: none where
    /// nothing is.
    pub fn least(of: impl IntoIterator<Item = Count>) -> Option<Count> {
        of.into_iter().reduce(Count::min)
    }
}

impl From<Whole> for Count {
    fn from(n: Whole) -> Count {
        Count::Known(n)
    }
}

impl From<u64> for Count {
    fn from(n: u64) -> Count {
        Count::Known(n.into())
    }
}

impl From<u32> for Count {
    fn from(n: u32) -> Count {
        Count::Known(n.into())
    }
}

/// The number as an error shows it: `_` for one that is not known.
impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Count::Known(n) => write!(f, "{n}"),
            Count::Open => f.write_str("_"),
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
        assert_eq!(three.below(3u32), Answer::No);
        assert_eq!(three.at_most(3u32), Answer::Yes);
        for answer in [three.below(Count::Open), Count::Open.is(three), Count::Open.is(Count::Open), Count::Open.any()] {
            assert_eq!(answer, Answer::Some);
            assert!(answer.may() && !answer.no());
        }
        assert_eq!(three.plus(Count::Open), Count::Open);
        assert_eq!(three.less(4u32), Count::from(0u32));
        assert_eq!(Count::least([three, Count::from(2u32)]), Some(Count::from(2u32)));
        assert_eq!(Count::least([three, Count::Open]), Some(Count::Open));
    }

    /// The types tell a length and a bound that are not known apart from
    /// each that is, and say that they may be any.
    #[test]
    fn a_type_with_a_number_that_is_not_known_may_be_each() {
        let mut types = Types::default();
        let (three, four, open) = (types.array(3u32, TyId::U8), types.array(4u32, TyId::U8), types.array(Count::Open, TyId::U8));
        assert!(!types.same(three, four));
        assert!(open != three && types.same(open, three) && types.same(four, open));
        let [three, four, open] = [three, four, open].map(|array| types.pointer(false, array));
        assert!(!types.widens(three, four));
        assert!(types.widens(open, three) && types.widens(four, open));

        let (small, below) = (types.ranged(TyId::U32, 4u32), types.ranged(TyId::U32, Count::Open));
        assert!(!types.widens(TyId::U32, small));
        assert!(types.widens(small, below) && types.widens(below, small) && types.widens(below, TyId::U8));
        // (behind an address that writes a type is that type, and a range
        // of all of a type is the type)
        let [small, below, all] = [small, below, TyId::U32].map(|to| types.pointer(true, to));
        assert!(!types.widens(small, all) && !types.widens(all, small));
        assert!(types.widens(below, small) && types.widens(small, below) && types.widens(all, below));
        assert_eq!(types.size(open), Count::from(4u32));
        let held = types.array(Count::Open, TyId::U32);
        assert_eq!((types.size(held), types.laid(held)), (Count::Open, 4));
    }
}
