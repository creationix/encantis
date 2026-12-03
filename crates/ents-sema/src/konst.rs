//! Compile-time values: one value type and the arithmetic on it
//! (docs/compiler-design.md, 5.4). Integers are exact; a float keeps its
//! decimal text, so that meeting `f32` it is the nearest `f32` to the text.

use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};

use crate::ty::{FloatTy, IntTy};

/// A value known when the program is compiled
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Const {
    Int(BigInt),
    Float(FloatConst),
    Bool(bool),
}

/// A float constant: its value as an `f64`, and the text it was written as
/// where it is a literal (empty where it was computed)
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FloatConst {
    bits: u64,
    text: Box<str>,
}

impl FloatConst {
    pub fn from_text(text: &str) -> FloatConst {
        let value: f64 = text.parse().unwrap_or(f64::NAN);
        FloatConst { bits: value.to_bits(), text: text.into() }
    }

    pub fn from_f64(value: f64) -> FloatConst {
        FloatConst { bits: value.to_bits(), text: "".into() }
    }

    pub fn value(&self) -> f64 {
        f64::from_bits(self.bits)
    }

    /// The text it was written as; empty where it was computed
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The nearest `f32`: to the text where there is one (not to the
    /// nearest `f64`, which could round twice)
    pub fn to_f32(&self) -> f32 {
        if self.text.is_empty() {
            self.value() as f32
        } else {
            self.text.parse().unwrap_or(f32::NAN)
        }
    }

    pub fn in_type(&self, ty: FloatTy) -> f64 {
        match ty {
            FloatTy::F32 => self.to_f32() as f64,
            FloatTy::F64 => self.value(),
        }
    }

    /// As messages write it: `1.5`, `1` for 1.0
    pub fn display(&self) -> String {
        display_f64(self.value())
    }
}

pub fn display_f64(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_string()
    } else if v.is_infinite() {
        if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else {
        format!("{v}")
    }
}

/// The value of an integer literal's text: `42`, `-0x2a`, `0b101`, `0o52`,
/// `0d3A`
pub fn parse_int(text: &str) -> Option<BigInt> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (radix, digits) = match digits.get(..2) {
        Some("0x") => (16, &digits[2..]),
        Some("0b") => (2, &digits[2..]),
        Some("0o") => (8, &digits[2..]),
        Some("0d") => (12, &digits[2..]),
        _ => (10, digits),
    };
    let value = BigInt::parse_bytes(digits.as_bytes(), radix)?;
    Some(if negative { -value } else { value })
}

/// The codepoints of a codepoint literal's text, quotes included
pub fn parse_codepoints(text: &str) -> Result<Vec<u32>, String> {
    let inner = text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')).unwrap_or(text);
    let mut out = Vec::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c as u32);
            continue;
        }
        match chars.next() {
            Some('n') => out.push(10),
            Some('t') => out.push(9),
            Some('r') => out.push(13),
            Some('\\') => out.push(92),
            Some('"') => out.push(34),
            Some('\'') => out.push(39),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                out.push(u32::from_str_radix(&hex, 16).map_err(|_| "\\x takes two hex digits".to_string())?);
            }
            Some('u') => {
                let hex: String = chars.by_ref().skip(1).take_while(|&c| c != '}').collect();
                let v = u32::from_str_radix(&hex, 16).map_err(|_| "\\u takes hex digits in braces".to_string())?;
                if char::from_u32(v).is_none() {
                    return Err(format!("\\u{{{hex}}} names no character"));
                }
                out.push(v);
            }
            _ => return Err("an escape is not complete".to_string()),
        }
    }
    if out.is_empty() {
        return Err("'' holds no codepoint: write one between the quotes".to_string());
    }
    Ok(out)
}

/// The bytes of a string literal's text, quotes included
pub fn parse_string(text: &str) -> Vec<u8> {
    let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text);
    let mut out = Vec::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match chars.next() {
            Some('n') => out.push(10),
            Some('t') => out.push(9),
            Some('r') => out.push(13),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                out.push(u8::from_str_radix(&hex, 16).unwrap_or(0));
            }
            Some('u') => {
                let hex: String = chars.by_ref().skip(1).take_while(|&c| c != '}').collect();
                let c = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('\u{fffd}');
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
            Some(c) => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
            None => {}
        }
    }
    out
}

/// The smallest and largest value of an integer type
pub fn int_range(ty: IntTy) -> (BigInt, BigInt) {
    let bits = u32::from(ty.bits);
    if ty.signed {
        let half = BigInt::one() << (bits - 1);
        (-half.clone(), half - 1)
    } else {
        (BigInt::zero(), (BigInt::one() << bits) - 1)
    }
}

/// Whether an exact integer is a value of an integer type
pub fn int_fits(v: &BigInt, ty: IntTy) -> bool {
    let (lo, hi) = int_range(ty);
    *v >= lo && *v <= hi
}

/// Whether an integer constant is a value of a float type: within the range
/// its mantissa counts exactly (reference 2.10)
pub fn int_fits_float(v: &BigInt, ty: FloatTy) -> bool {
    let bound = BigInt::one()
        << match ty {
            FloatTy::F32 => 24u32,
            FloatTy::F64 => 53,
        };
    v.abs() <= bound
}

/// An integer reduced to a type's width, in two's complement: how a value
/// of the type wraps
pub fn wrap(v: &BigInt, ty: IntTy) -> BigInt {
    let bits = u32::from(ty.bits);
    let modulus = BigInt::one() << bits;
    let mut r = v % &modulus;
    if r.is_negative() {
        r += &modulus;
    }
    if ty.signed && r >= (BigInt::one() << (bits - 1)) {
        r -= modulus;
    }
    r
}

/// The low 64 bits of an integer, as wasm's `i64.const` takes them
pub fn low_i64(v: &BigInt) -> i64 {
    let w = wrap(v, IntTy { bits: 64, signed: true });
    w.to_i64().unwrap_or(0)
}

/// The low 32 bits of an integer, as wasm's `i32.const` takes them
pub fn low_i32(v: &BigInt) -> i32 {
    let w = wrap(v, IntTy { bits: 32, signed: true });
    w.to_i32().unwrap_or(0)
}

/// The value of an exact integer as an f64, rounded to nearest
pub fn int_to_f64(v: &BigInt) -> f64 {
    v.to_f64().unwrap_or(f64::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals() {
        assert_eq!(parse_int("-0x10"), Some(BigInt::from(-16)));
        assert_eq!(parse_int("0d10B"), Some(BigInt::from(155)));
        assert_eq!(parse_codepoints("'ok'").unwrap(), [111, 107]);
        assert_eq!(parse_codepoints("'\\u{1F600}'").unwrap(), [0x1F600]);
        assert!(parse_codepoints("''").is_err());
    }

    #[test]
    fn wrapping() {
        let u8t = IntTy { bits: 8, signed: false };
        let i8t = IntTy { bits: 8, signed: true };
        assert_eq!(wrap(&BigInt::from(260), u8t), BigInt::from(4));
        assert_eq!(wrap(&BigInt::from(128), i8t), BigInt::from(-128));
        assert_eq!(wrap(&BigInt::from(-1), u8t), BigInt::from(255));
    }

    #[test]
    fn floats_meet_f32_from_their_text() {
        // 0.1 as an f32 directly is not 0.1 as an f64 rounded to f32 in every
        // case; this one is the textbook double-rounding example
        let f = FloatConst::from_text("1.00000005960464477539062500001");
        assert_eq!(f.to_f32(), 1.0000001_f32);
    }
}
