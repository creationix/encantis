//! A number as large as an integer type can count: the bound of a range, and
//! the most and the least that is known of a value (`Count`). A `u512` has
//! 2^512 values, so a number of 512 bits is one bit short, and one of 128
//! does for no wide integer.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use num_bigint::{BigInt, BigUint};

/// A number that is not negative. What is computed stops at its ends: no
/// type has as many values as its most, and nothing is less than none.
///
/// Every range, fact and proof holds some and copies them, and few programs
/// have one past 128 bits. So one of up to 128 bits lies in place, which two
/// of 64 bits added or multiplied do too, and a larger one is a reference.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Whole(Held);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Held {
    Small(Packed),
    /// Only one that is not small, so that a number is held in one way
    Large(&'static Limbs),
}

/// (A `u128` by itself is aligned to 16 bytes, and what holds it as well.)
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(C, packed(8))]
struct Packed(u128);

/// The least significant 64 bits first.
type Limbs = [u64; 9];

/// Each large number that was made, once, for as long as the compiler runs:
/// a program has as many as it has types and constants so large, and what
/// is computed of them.
static LARGE: Mutex<BTreeSet<&'static Limbs>> = Mutex::new(BTreeSet::new());

fn kept(limbs: Limbs) -> &'static Limbs {
    let mut large = LARGE.lock().unwrap_or_else(PoisonError::into_inner);
    large.get(&limbs).copied().unwrap_or_else(|| {
        let limbs: &'static Limbs = Box::leak(Box::new(limbs));
        large.insert(limbs);
        limbs
    })
}

impl Whole {
    pub const ZERO: Whole = Whole::small_of(0);
    pub const ONE: Whole = Whole::small_of(1);
    const MOST: Whole = Whole(Held::Large(&[u64::MAX; 9]));

    const fn small_of(n: u128) -> Whole {
        Whole(Held::Small(Packed(n)))
    }

    /// 2 to the power of `bits`: how many values a type of so many bits has.
    pub fn power(bits: u16) -> Whole {
        match 1u128.checked_shl(bits.into()) {
            Some(n) => n.into(),
            None => Whole::stopped(&(BigUint::from(1u32) << bits)),
        }
    }

    /// The number where 128 bits hold it.
    fn in_place(self) -> Option<u128> {
        match self.0 {
            Held::Small(n) => Some(n.0),
            Held::Large(_) => None,
        }
    }

    /// The number where a `u64` holds it.
    pub fn small(self) -> Option<u64> {
        self.in_place().and_then(|n| n.try_into().ok())
    }

    /// The number, and the most of a `u64` for a larger one: no memory holds
    /// as much.
    pub fn narrow(self) -> u64 {
        self.small().unwrap_or(u64::MAX)
    }

    /// Its lowest 32 bits: the number as a sum has it.
    pub fn low(self) -> u32 {
        match self.0 {
            Held::Small(n) => n.0 as u32,
            Held::Large(limbs) => limbs[0] as u32,
        }
    }

    pub fn is_zero(self) -> bool {
        self == Whole::ZERO
    }

    /// What `small` gives of two that lie in place, where 128 bits hold it,
    /// and `large` of any two.
    fn with(self, other: Whole, small: fn(u128, u128) -> Option<u128>, large: fn(BigUint, BigUint) -> BigUint) -> Whole {
        match self.in_place().zip(other.in_place()).and_then(|(a, b)| small(a, b)) {
            Some(n) => n.into(),
            None => Whole::stopped(&large(self.into(), other.into())),
        }
    }

    pub fn plus(self, other: Whole) -> Whole {
        self.with(other, u128::checked_add, |a, b| a + b)
    }

    pub fn less(self, other: Whole) -> Whole {
        if self <= other {
            return Whole::ZERO;
        }
        self.with(other, u128::checked_sub, |a, b| a - b)
    }

    pub fn times(self, other: Whole) -> Whole {
        self.with(other, u128::checked_mul, |a, b| a * b)
    }

    /// How many times the other goes into it: none for a 0.
    pub fn over(self, other: Whole) -> Whole {
        if other.is_zero() {
            return Whole::ZERO;
        }
        self.with(other, u128::checked_div, |a, b| a / b)
    }

    /// It without so many of its low bits.
    pub fn shifted(self, by: Whole) -> Whole {
        match (self.in_place(), by.small()) {
            (Some(n), Some(by @ ..=127)) => (n >> by).into(),
            (None, Some(by @ ..=575)) => Whole::stopped(&(BigUint::from(self) >> by)),
            _ => Whole::ZERO,
        }
    }

    fn stopped(n: &BigUint) -> Whole {
        if let Ok(n) = u128::try_from(n) {
            return n.into();
        }
        let mut limbs = Limbs::default();
        for (i, limb) in n.iter_u64_digits().enumerate() {
            match limbs.get_mut(i) {
                Some(place) => *place = limb,
                None => return Whole::MOST,
            }
        }
        Whole(Held::Large(kept(limbs)))
    }

    /// An integer constant as one: none of a number below 0.
    pub fn of(n: &BigInt) -> Option<Whole> {
        match n.try_into() {
            Ok(n) => Some(Whole::small_of(n)),
            Err(_) => n.to_biguint().map(|n| Whole::stopped(&n)),
        }
    }
}

impl Ord for Whole {
    fn cmp(&self, other: &Whole) -> Ordering {
        match (self.0, other.0) {
            (Held::Small(a), Held::Small(b)) => { a.0 }.cmp(&{ b.0 }),
            (Held::Small(_), Held::Large(_)) => Ordering::Less,
            (Held::Large(_), Held::Small(_)) => Ordering::Greater,
            (Held::Large(a), Held::Large(b)) => a.iter().rev().cmp(b.iter().rev()),
        }
    }
}

impl PartialOrd for Whole {
    fn partial_cmp(&self, other: &Whole) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<u128> for Whole {
    fn from(n: u128) -> Whole {
        Whole::small_of(n)
    }
}

impl From<u64> for Whole {
    fn from(n: u64) -> Whole {
        u128::from(n).into()
    }
}

impl From<u32> for Whole {
    fn from(n: u32) -> Whole {
        u128::from(n).into()
    }
}

impl From<Whole> for BigUint {
    fn from(n: Whole) -> BigUint {
        match n.0 {
            Held::Small(n) => n.0.into(),
            Held::Large(limbs) => BigUint::new(limbs.iter().flat_map(|&limb| [limb as u32, (limb >> 32) as u32]).collect()),
        }
    }
}

impl From<Whole> for BigInt {
    fn from(n: Whole) -> BigInt {
        match n.0 {
            Held::Small(n) => n.0.into(),
            Held::Large(_) => BigUint::from(n).into(),
        }
    }
}

impl fmt::Display for Whole {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.in_place() {
            Some(n) => n.fmt(f),
            None => BigUint::from(*self).fmt(f),
        }
    }
}

impl fmt::Debug for Whole {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each operation is the one on numbers of any size, stopped at the ends.
    #[test]
    fn it_computes_as_numbers_do() {
        let most = (BigUint::from(1u32) << 576u32) - 1u32;
        let mut numbers: Vec<BigUint> = vec![0u32.into(), 1u32.into(), 2u32.into(), 3u32.into(), 100u32.into(), most.clone()];
        for bits in [8u16, 31, 32, 63, 64, 65, 127, 128, 129, 255, 256, 511, 512, 575] {
            let power = BigUint::from(1u32) << bits;
            assert_eq!(BigUint::from(Whole::power(bits)), power);
            numbers.extend([&power - 1u32, power.clone(), power + 1u32]);
        }
        let of = |n: &BigUint| Whole::of(&n.clone().into()).unwrap();
        let stopped = |n: BigUint| n.min(most.clone());
        for a in &numbers {
            assert_eq!((BigUint::from(of(a)), of(a).to_string()), (a.clone(), a.to_string()));
            for b in &numbers {
                let (x, y) = (of(a), of(b));
                assert_eq!(BigUint::from(x.plus(y)), stopped(a + b), "{a} + {b}");
                assert_eq!(BigUint::from(x.times(y)), stopped(a * b), "{a} * {b}");
                assert_eq!(BigUint::from(x.less(y)), if a < b { 0u32.into() } else { a - b }, "{a} - {b}");
                assert_eq!(BigUint::from(x.over(y)), if y.is_zero() { 0u32.into() } else { a / b }, "{a} / {b}");
                assert_eq!(x.cmp(&y), a.cmp(b), "{a} and {b}");
            }
            for by in [0u32, 1, 63, 64, 65, 128, 511, 512, 575, 576, 1000] {
                assert_eq!(BigUint::from(of(a).shifted(by.into())), a >> by, "{a} >> {by}");
            }
        }
        assert_eq!((Whole::power(576), Whole::of(&(-1).into())), (Whole::MOST, None));
        // (a number is held in one way, however it was made)
        let twice = || Whole::power(200).plus(5u32.into());
        assert_eq!((twice(), Whole::power(128).less(Whole::ONE)), (twice(), u128::MAX.into()));
        assert!(twice().0 == twice().0 && matches!(Whole::power(128).less(Whole::ONE).0, Held::Small(_)));
        // (every range and fact holds one: this is what wide integers cost the others)
        assert!(std::mem::size_of::<Option<super::super::count::Count>>() <= 24);
        assert_eq!((Whole::power(64).small(), Whole::power(64).narrow(), Whole::from(7u32).small()), (None, u64::MAX, Some(7)));
    }
}
