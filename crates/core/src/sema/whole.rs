//! A number as large as an integer type can count: the bound of a range, and
//! the most and the least that is known of a value (`Count`). A `u512` has
//! 2^512 values, so a number of 512 bits is one bit short, and one of 128
//! does for no wide integer.

use std::cmp::Ordering;
use std::fmt;

use num_bigint::{BigInt, BigUint};

const LIMBS: usize = 9;

/// A number that is not negative, its least significant 64 bits first. What
/// is computed stops at its ends: no type has as many values as its most,
/// and nothing is less than none.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Whole([u64; LIMBS]);

impl Whole {
    pub const ZERO: Whole = Whole([0; LIMBS]);
    pub const ONE: Whole = Whole([1, 0, 0, 0, 0, 0, 0, 0, 0]);
    const MOST: Whole = Whole([u64::MAX; LIMBS]);

    /// 2 to the power of `bits`: how many values a type of so many bits has.
    pub fn power(bits: u16) -> Whole {
        let mut limbs = [0; LIMBS];
        match limbs.get_mut(usize::from(bits / 64)) {
            Some(limb) => *limb = 1 << (bits % 64),
            None => return Whole::MOST,
        }
        Whole(limbs)
    }

    /// The number where a `u64` holds it.
    pub fn small(self) -> Option<u64> {
        self.0[1..].iter().all(|&limb| limb == 0).then_some(self.0[0])
    }

    /// The number, and the most of a `u64` for a larger one: no memory holds
    /// as much.
    pub fn narrow(self) -> u64 {
        self.small().unwrap_or(u64::MAX)
    }

    /// Its lowest 32 bits: the number as a sum has it.
    pub fn low(self) -> u32 {
        self.0[0] as u32
    }

    pub fn is_zero(self) -> bool {
        self == Whole::ZERO
    }

    pub fn plus(self, other: Whole) -> Whole {
        let (mut sum, mut carry) = ([0; LIMBS], false);
        for (i, limb) in sum.iter_mut().enumerate() {
            let (partial, past) = self.0[i].overflowing_add(other.0[i]);
            let (whole, past_too) = partial.overflowing_add(carry.into());
            (*limb, carry) = (whole, past || past_too);
        }
        if carry {
            Whole::MOST
        } else {
            Whole(sum)
        }
    }

    pub fn less(self, other: Whole) -> Whole {
        let (mut difference, mut borrow) = ([0; LIMBS], false);
        for (i, limb) in difference.iter_mut().enumerate() {
            let (partial, below) = self.0[i].overflowing_sub(other.0[i]);
            let (whole, below_too) = partial.overflowing_sub(borrow.into());
            (*limb, borrow) = (whole, below || below_too);
        }
        if borrow {
            Whole::ZERO
        } else {
            Whole(difference)
        }
    }

    pub fn times(self, other: Whole) -> Whole {
        if let (Some(a), Some(b)) = (self.small(), other.small()) {
            return (u128::from(a) * u128::from(b)).into();
        }
        Whole::stopped(&(BigUint::from(self) * BigUint::from(other)))
    }

    /// How many times the other goes into it: none for a 0.
    pub fn over(self, other: Whole) -> Whole {
        match (self.small(), other.small()) {
            (_, Some(0)) => Whole::ZERO,
            (Some(a), Some(b)) => (a / b).into(),
            _ => Whole::stopped(&(BigUint::from(self) / BigUint::from(other))),
        }
    }

    /// It without so many of its low bits.
    pub fn shifted(self, by: Whole) -> Whole {
        match by.small() {
            Some(by) if by < 64 * LIMBS as u64 => Whole::stopped(&(BigUint::from(self) >> by)),
            _ => Whole::ZERO,
        }
    }

    fn stopped(n: &BigUint) -> Whole {
        let mut limbs = [0; LIMBS];
        for (i, limb) in n.iter_u64_digits().enumerate() {
            match limbs.get_mut(i) {
                Some(place) => *place = limb,
                None => return Whole::MOST,
            }
        }
        Whole(limbs)
    }

    /// An integer constant as one: none of a number below 0.
    pub fn of(n: &BigInt) -> Option<Whole> {
        n.to_biguint().map(|n| Whole::stopped(&n))
    }
}

impl Ord for Whole {
    fn cmp(&self, other: &Whole) -> Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }
}

impl PartialOrd for Whole {
    fn partial_cmp(&self, other: &Whole) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl From<u128> for Whole {
    fn from(n: u128) -> Whole {
        Whole([n as u64, (n >> 64) as u64, 0, 0, 0, 0, 0, 0, 0])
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
        BigUint::new(n.0.iter().flat_map(|&limb| [limb as u32, (limb >> 32) as u32]).collect())
    }
}

impl From<Whole> for BigInt {
    fn from(n: Whole) -> BigInt {
        BigUint::from(n).into()
    }
}

impl fmt::Display for Whole {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.small() {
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
        assert_eq!((Whole::power(64).small(), Whole::power(64).narrow(), Whole::from(7u32).small()), (None, u64::MAX, Some(7)));
    }
}
