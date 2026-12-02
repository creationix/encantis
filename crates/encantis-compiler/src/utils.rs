//! Shared utility functions: the port of `packages/compiler/utils.ts`.
//!
//! Beside what `utils.ts` has, this module holds what JavaScript gives for
//! free and the port needs everywhere: a number as text (`js_number`), the
//! integer conversions of the bitwise operators (`to_int32`, `to_uint32`),
//! `Number(bigint)` (`bigint_to_number`) and UTF-16 offsets (`utf16_len`,
//! `utf16_offset`, `byte_offset`).
#![allow(dead_code)]

use num_bigint::{BigInt, Sign};
use num_traits::{ToPrimitive, Zero};

use crate::ast::Offset;

// === JavaScript numbers ===

/// A number as JavaScript writes it (`String(n)`, `` `${n}` ``,
/// Number::toString): the shortest digits that read back as the same f64,
/// in positional form for exponents from -7 to 20 and as `1.5e+21`, `1e-7`
/// outside them. `-0` is "0".
pub fn js_number(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    // Rust's `{:e}` gives the shortest digits that round-trip, as the
    // specification asks: `d.ddde<exp>`.
    let text = format!("{:e}", value.abs());
    let (mantissa, exp) = text.split_once('e').expect("an exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exp: i32 = exp.parse().expect("an exponent");
    let digits = even_of_two_nearest(value.abs(), digits, exp);
    // The specification's k and n: the value is 0.digits * 10^n
    let k = digits.len() as i32;
    let n = exp + 1;
    let mut out = String::new();
    if value < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if n - 1 < 0 { '-' } else { '+' });
        out.push_str(&(n - 1).abs().to_string());
    }
    out
}

// Where two lists of digits of the shortest length are equally near a number
// (2134930342105168.25 is halfway between ...168.2 and ...168.3, and both
// read back as it), JavaScript takes the even one and Rust the upper: the
// even one of the two, or the digits as given where there is no such tie.
// `digits` are of `value`, a positive finite number, as d.ddd * 10^exp.
fn even_of_two_nearest(value: f64, digits: String, exp: i32) -> String {
    // A number whose decimals are 15 digits or fewer in full is those
    // digits; a tie is one digit past the shortest.
    let k = digits.len() as i32;
    if k < 15 {
        return digits;
    }
    let n: BigInt = digits.parse().expect("digits");
    if (&n % 2u8).is_zero() {
        return digits;
    }
    // value is m * 2^p, and the digits are n * 10^q
    let raw = value.to_bits();
    let biased = (raw >> 52) as i32;
    let m = BigInt::from((raw & ((1u64 << 52) - 1)) | (if biased == 0 { 0 } else { 1u64 << 52 }));
    let p = (if biased == 0 { 1 } else { biased }) - 1075;
    let q = exp - (k - 1);
    let pow = |base: u32, by: i32| num_traits::pow(BigInt::from(base), by.max(0) as usize);
    // Halfway between n and a neighbour: 2 * value = (2n ± 1) * 10^q
    let twice = m * 2 * pow(2, p) * pow(10, -q);
    let scale = pow(10, q) * pow(2, -p);
    let neighbours: [BigInt; 2] = [&n - 1, &n + 1];
    for neighbour in neighbours {
        if twice != (&n + &neighbour) * &scale {
            continue;
        }
        let other = neighbour.to_string();
        // The neighbour has as many digits and reads back as the number
        if other.len() == digits.len() && format!("{other}e{q}").parse::<f64>() == Ok(value) {
            return other;
        }
    }
    digits
}

/// JavaScript's ToInt32: what `x | 0`, `x & m` and `x << n` make of a number.
pub fn to_int32(value: f64) -> i32 {
    to_uint32(value) as i32
}

/// JavaScript's ToUint32: what `x >>> 0` makes of a number.
pub fn to_uint32(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    value.trunc().rem_euclid(4294967296.0) as u32
}

/// JavaScript's `Number(bigint)`: the nearest f64, ties to even, an infinity
/// past the largest.
pub fn bigint_to_number(value: &BigInt) -> f64 {
    value.to_f64().expect("a bigint has a nearest f64")
}

/// JavaScript's `BigInt.asUintN(64, value)`: the low 64 bits of a bigint in
/// two's complement.
pub fn bigint_low_u64(value: &BigInt) -> u64 {
    let mut bytes = [if value.sign() == Sign::Minus { 0xff } else { 0u8 }; 8];
    for (i, b) in value.to_signed_bytes_le().into_iter().take(8).enumerate() {
        bytes[i] = b;
    }
    u64::from_le_bytes(bytes)
}

// === UTF-16 offsets ===

/// The length of a string in UTF-16 code units: JavaScript's `s.length`.
pub fn utf16_len(text: &str) -> Offset {
    // Source text is nearly always ASCII, where a unit is a byte
    if text.is_ascii() {
        return text.len() as Offset;
    }
    text.encode_utf16().count() as Offset
}

/// The UTF-16 offset (a JavaScript string index, what every offset of the
/// compiler is) of a byte offset into `text`.
pub fn utf16_offset(text: &str, byte: usize) -> Offset {
    utf16_len(&text[..byte])
}

/// The byte offset into `text` of a UTF-16 offset. One inside a character
/// (between the two halves of a pair) is the character's start, and one past
/// the end is the end.
pub fn byte_offset(text: &str, utf16: Offset) -> usize {
    let most = text.len().min(usize::try_from(utf16).unwrap_or(usize::MAX));
    if text.as_bytes()[..most].is_ascii() {
        return most;
    }
    let mut units: Offset = 0;
    for (at, c) in text.char_indices() {
        if units + c.len_utf16() as Offset > utf16 {
            return at;
        }
        units += c.len_utf16() as Offset;
    }
    text.len()
}

// === Hex encoding/decoding ===

// char code → nibble (0-15, or 255 for invalid)
fn hex_char_to_nibble(code: u16) -> Option<u8> {
    match code {
        48..=57 => Some((code - 48) as u8),  // '0'-'9'
        65..=70 => Some((code - 55) as u8),  // 'A'-'F'
        97..=102 => Some((code - 87) as u8), // 'a'-'f'
        0..=127 => Some(255),
        // Past the table: undefined, which the operators read as 0
        _ => None,
    }
}

const NIBBLE_TO_HEX_CHAR: &[u8; 16] = b"0123456789abcdef";

/// Convert bytes to hex string (lowercase, no prefix)
pub fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(NIBBLE_TO_HEX_CHAR[(byte >> 4) as usize] as char);
        result.push(NIBBLE_TO_HEX_CHAR[(byte & 0xf) as usize] as char);
    }
    result
}

/// Convert hex string to bytes
pub fn hex_to_bytes(hex: &str) -> Vec<u8> {
    let units: Vec<u16> = hex.encode_utf16().collect();
    let mut bytes = vec![0u8; units.len() / 2];
    for (i, byte) in bytes.iter_mut().enumerate() {
        let hi = hex_char_to_nibble(units[i * 2]).unwrap_or(0) as u32;
        let lo = hex_char_to_nibble(units[i * 2 + 1]).unwrap_or(0) as u32;
        *byte = ((hi << 4) | lo) as u8;
    }
    bytes
}

// === Byte array operations ===

/// Concatenate multiple byte arrays
pub fn concat_bytes<T: AsRef<[u8]>>(parts: &[T]) -> Vec<u8> {
    let total_len = parts.iter().map(|p| p.as_ref().len()).sum();
    let mut result = Vec::with_capacity(total_len);
    for part in parts {
        result.extend_from_slice(part.as_ref());
    }
    result
}

// === LEB128 encoding ===

/// Encode unsigned integer as LEB128. The TypeScript takes a number and
/// works on it with `&` and `>>>`: what it encodes is `to_uint32` of it.
pub fn encode_leb128(mut value: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        bytes.push(byte);
        if value == 0 {
            break;
        }
    }
    bytes
}

/// What `decode_leb128` reads: `value` is the 32-bit integer JavaScript's
/// `|=` and `<<` make (a shift is taken modulo 32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leb128 {
    pub value: i32,
    pub bytes_read: usize,
}

/// Decode unsigned LEB128 to number
pub fn decode_leb128(bytes: &[u8], offset: usize) -> Leb128 {
    let mut value: i32 = 0;
    let mut shift: u32 = 0;
    let mut bytes_read = 0;
    while offset + bytes_read < bytes.len() {
        let byte = bytes[offset + bytes_read];
        value |= ((byte & 0x7f) as i32).wrapping_shl(shift);
        bytes_read += 1;
        if (byte & 0x80) == 0 {
            break;
        }
        shift += 7;
    }
    Leb128 { value, bytes_read }
}

// === Integer serialization (little-endian) ===

// The low `size` bytes of a bigint in two's complement, least significant
// first: what BigInt.asUintN(64, value >> 64n * i) writes limb by limb.
fn twos_complement_le(value: &BigInt, size: usize) -> Vec<u8> {
    let mut bytes = value.to_signed_bytes_le();
    bytes.resize(size.max(bytes.len()), if value.sign() == Sign::Minus { 0xff } else { 0 });
    bytes.truncate(size);
    bytes
}

/// Serialize integer to little-endian bytes. Up to 32 bits the TypeScript
/// goes through `Number(value)`, so a value past 2^53 is rounded first.
pub fn serialize_int(value: &BigInt, type_name: &str) -> Option<Vec<u8>> {
    match type_name {
        "i8" | "u8" => Some(vec![(to_int32(bigint_to_number(value)) & 0xff) as u8]),
        "i16" | "u16" => Some(((to_int32(bigint_to_number(value)) & 0xffff) as u16).to_le_bytes().to_vec()),
        "i32" | "u32" => Some(to_int32(bigint_to_number(value)).to_le_bytes().to_vec()),
        "i64" | "u64" => Some(twos_complement_le(value, 8)),
        "i128" | "u128" => Some(twos_complement_le(value, 16)),
        "i256" | "u256" => Some(twos_complement_le(value, 32)),
        "i512" | "u512" => Some(twos_complement_le(value, 64)),
        _ => None,
    }
}

/// Fast i32 serialization (common for pointers). A JavaScript number, as
/// DataView.setInt32 takes it (`to_int32`).
pub fn serialize_i32(value: f64) -> Vec<u8> {
    to_int32(value).to_le_bytes().to_vec()
}

// A NaN is written as JavaScript writes one: the quiet NaN with no sign and
// no payload.
fn f32_bytes(value: f64) -> [u8; 4] {
    if value.is_nan() {
        return 0x7fc00000u32.to_le_bytes();
    }
    (value as f32).to_le_bytes()
}

fn f64_bytes(value: f64) -> [u8; 8] {
    if value.is_nan() {
        return 0x7ff8000000000000u64.to_le_bytes();
    }
    value.to_le_bytes()
}

/// Serialize float to little-endian bytes
pub fn serialize_float(value: f64, type_name: &str) -> Option<Vec<u8>> {
    match type_name {
        "f32" => Some(f32_bytes(value).to_vec()),
        "f64" => Some(f64_bytes(value).to_vec()),
        _ => None,
    }
}

// What /^([+-]?)(\d+)\.(\d+)(?:[eE]([+-]?\d+))?$/ takes of a text: whether
// its sign is a minus, its digits before and after the point, and its
// exponent as written.
fn decimal_parts(text: &str) -> Option<(bool, &str, &str, Option<&str>)> {
    let b = text.as_bytes();
    let digits = |from: usize| {
        let mut i = from;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let mut i = 0;
    let negative = b.first() == Some(&b'-');
    if negative || b.first() == Some(&b'+') {
        i += 1;
    }
    let int_end = digits(i);
    if int_end == i || b.get(int_end) != Some(&b'.') {
        return None;
    }
    let frac_end = digits(int_end + 1);
    if frac_end == int_end + 1 {
        return None;
    }
    let int = &text[i..int_end];
    let frac = &text[int_end + 1..frac_end];
    if frac_end == b.len() {
        return Some((negative, int, frac, None));
    }
    if b[frac_end] != b'e' && b[frac_end] != b'E' {
        return None;
    }
    let exp_start = frac_end + 1;
    let exp_digits = if matches!(b.get(exp_start), Some(b'+') | Some(b'-')) { exp_start + 1 } else { exp_start };
    let exp_end = digits(exp_digits);
    if exp_end == exp_digits || exp_end != b.len() {
        return None;
    }
    Some((negative, int, frac, Some(&text[exp_start..exp_end])))
}

/// The f32 nearest a decimal float literal (`1.25`, `-3.0e-5`), where it is
/// not the f32 nearest the f64 its text is read as. Rounding the decimal to
/// an f64 first and then to an f32 lands on the wrong f32 only where the f64
/// is exactly halfway between two f32s and the decimal is not:
/// 1.0000000596046448 is above 1 + 2^-24, whose f64 it is read as, and its
/// f32 is 1 + 2^-23, not 1 (ties to even). None where Math.fround of
/// the f64 is the f32 nearest the decimal.
pub fn decimal_f32(text: &str) -> Option<f64> {
    let (negative, int, frac, exp) = decimal_parts(text)?;
    let x = text.parse::<f64>().ok()?.abs();
    let near = x as f32 as f64;
    if !x.is_finite() || near == x {
        return None;
    }
    // The f32s on either side of x, and the midpoint between them (2^128
    // stands for the one past the largest f32)
    let bits = (near as f32).to_bits();
    let step = |by: i32| f32::from_bits(bits.wrapping_add(by as u32)) as f64;
    let (lo, hi) = if near < x { (near, step(1)) } else { (step(-1), near) };
    let mid = (lo + (if hi.is_finite() { hi } else { 2f64.powi(128) })) / 2.0;
    if mid != x {
        return None;
    }
    // The decimal, n * 10^e, against the midpoint, the f64 x: k * 2^p
    let n: BigInt = format!("{int}{frac}").parse().ok()?;
    // An exponent too long for an i64 is of a text whose value is 0 or
    // infinite, which is not here.
    let e = exp.map_or(Some(0), |digits| digits.parse::<i64>().ok())? - frac.len() as i64;
    let raw = x.to_bits();
    let biased = (raw >> 52) as i64;
    let k = BigInt::from((raw & ((1u64 << 52) - 1)) | (if biased == 0 { 0 } else { 1u64 << 52 }));
    let p = (if biased == 0 { 1 } else { biased }) - 1075;
    let pow = |base: u32, by: i64| num_traits::pow(BigInt::from(base), by.max(0) as usize);
    let decimal = n * pow(10, e) * pow(2, -p);
    let binary = k * pow(2, p) * pow(10, -e);
    let nearest = if decimal > binary {
        hi
    } else if decimal < binary {
        lo
    } else {
        near
    };
    if nearest == near {
        return None;
    }
    Some(if negative { -nearest } else { nearest })
}

/// The f32 a float constant is: the one worked out from its decimals where
/// that is not the f64's (decimalF32), or the f64's nearest. The two are the
/// `value` and `f32` of a float literal's value (`ast::LiteralValue::Float`)
/// or of a constant the checker folded.
pub fn f32_of(value: f64, f32: Option<f64>) -> f64 {
    f32.unwrap_or(value as f32 as f64)
}

/// Fast f64 serialization (common for floats)
pub fn serialize_f64(value: f64) -> Vec<u8> {
    f64_bytes(value).to_vec()
}

// === JSON helpers ===

// bigintReplacer (a JSON.stringify replacer that writes a bigint as its
// digits in a string) has no port of its own: what writes JSON here
// (`ast_json`) writes a `BigInt` so itself, with `bigint_text`.

/// A bigint as bigintReplacer writes it: its decimal digits.
pub fn bigint_text(value: &BigInt) -> String {
    if value.is_zero() {
        return "0".to_string();
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big(text: &str) -> BigInt {
        text.parse().unwrap()
    }

    // === js_number ===

    #[test]
    fn js_number_writes_integers_and_fractions() {
        assert_eq!(js_number(0.0), "0");
        assert_eq!(js_number(-0.0), "0");
        assert_eq!(js_number(1.0), "1");
        assert_eq!(js_number(-1.0), "-1");
        assert_eq!(js_number(42.0), "42");
        assert_eq!(js_number(1.5), "1.5");
        assert_eq!(js_number(-3.25), "-3.25");
        assert_eq!(js_number(0.1), "0.1");
        assert_eq!(js_number(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(js_number(3.14), "3.14");
        assert_eq!(js_number(123456789.125), "123456789.125");
        assert_eq!(js_number(9007199254740992.0), "9007199254740992");
        assert_eq!(js_number(4294967295.0), "4294967295");
    }

    #[test]
    fn js_number_switches_to_exponents_where_javascript_does() {
        assert_eq!(js_number(1e20), "100000000000000000000");
        assert_eq!(js_number(123456789012345680000.0), "123456789012345680000");
        assert_eq!(js_number(1e21), "1e+21");
        assert_eq!(js_number(1.5e21), "1.5e+21");
        assert_eq!(js_number(-1e21), "-1e+21");
        assert_eq!(js_number(1e-6), "0.000001");
        assert_eq!(js_number(1.5e-6), "0.0000015");
        assert_eq!(js_number(1e-7), "1e-7");
        assert_eq!(js_number(1.5e-7), "1.5e-7");
        assert_eq!(js_number(-1.25e-9), "-1.25e-9");
        assert_eq!(js_number(1e100), "1e+100");
        assert_eq!(js_number(f64::MAX), "1.7976931348623157e+308");
        assert_eq!(js_number(f64::MIN_POSITIVE), "2.2250738585072014e-308");
        assert_eq!(js_number(5e-324), "5e-324");
        assert_eq!(js_number(3.4028234663852886e38), "3.4028234663852886e+38");
    }

    #[test]
    fn js_number_takes_the_even_of_two_nearest() {
        // Halfway between two lists of digits that both read back
        assert_eq!(js_number(2134930342105168.25), "2134930342105168.2");
        assert_eq!(js_number(-12719470047215.3125), "-12719470047215.312");
        assert_eq!(js_number(-89121023667167.625), "-89121023667167.62");
        // No tie
        assert_eq!(js_number(2134930342105168.75), "2134930342105168.8");
        assert_eq!(js_number(5e-324), "5e-324");
    }

    #[test]
    fn js_number_writes_what_is_not_a_number() {
        assert_eq!(js_number(f64::NAN), "NaN");
        assert_eq!(js_number(f64::INFINITY), "Infinity");
        assert_eq!(js_number(f64::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn to_int32_wraps_as_javascript_does() {
        assert_eq!(to_int32(0.0), 0);
        assert_eq!(to_int32(-1.0), -1);
        assert_eq!(to_int32(1.9), 1);
        assert_eq!(to_int32(-1.9), -1);
        assert_eq!(to_int32(2147483648.0), -2147483648);
        assert_eq!(to_int32(4294967295.0), -1);
        assert_eq!(to_int32(4294967296.0), 0);
        assert_eq!(to_int32(f64::NAN), 0);
        assert_eq!(to_int32(f64::INFINITY), 0);
        assert_eq!(to_int32(1e21), -559939584);
        assert_eq!(to_uint32(-1.0), 4294967295);
        assert_eq!(to_uint32(4294967297.0), 1);
    }

    #[test]
    fn bigint_to_number_rounds_to_nearest_even() {
        assert_eq!(bigint_to_number(&big("9007199254740993")), 9007199254740992.0);
        assert_eq!(bigint_to_number(&big("9007199254740995")), 9007199254740996.0);
        assert_eq!(bigint_to_number(&big("-9007199254740993")), -9007199254740992.0);
        assert_eq!(bigint_to_number(&(BigInt::from(1) << 1024)), f64::INFINITY);
        assert_eq!(bigint_low_u64(&big("-1")), u64::MAX);
        assert_eq!(bigint_low_u64(&big("18446744073709551617")), 1);
    }

    #[test]
    fn utf16_offsets_count_code_units() {
        let text = "a\u{e9}\u{1F600}b";
        assert_eq!(utf16_len(text), 5);
        assert_eq!(utf16_offset(text, 0), 0);
        assert_eq!(utf16_offset(text, 1), 1);
        assert_eq!(utf16_offset(text, 3), 2);
        assert_eq!(utf16_offset(text, 7), 4);
        assert_eq!(byte_offset(text, 0), 0);
        assert_eq!(byte_offset(text, 2), 3);
        assert_eq!(byte_offset(text, 3), 3);
        assert_eq!(byte_offset(text, 4), 7);
        assert_eq!(byte_offset(text, 5), 8);
        assert_eq!(byte_offset(text, 99), 8);
    }

    // === hex encoding (utils.test.ts) ===

    #[test]
    fn bytes_to_hex_converts_bytes_to_lowercase_hex() {
        assert_eq!(bytes_to_hex(&[0x00]), "00");
        assert_eq!(bytes_to_hex(&[0xff]), "ff");
        assert_eq!(bytes_to_hex(&[0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]), "0123456789abcdef");
        assert_eq!(bytes_to_hex(&[]), "");
    }

    #[test]
    fn hex_to_bytes_converts_hex_string_to_bytes() {
        assert_eq!(hex_to_bytes("00"), vec![0x00]);
        assert_eq!(hex_to_bytes("ff"), vec![0xff]);
        assert_eq!(hex_to_bytes("0123456789abcdef"), vec![0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]);
        assert_eq!(hex_to_bytes(""), Vec::<u8>::new());
    }

    #[test]
    fn hex_to_bytes_handles_uppercase() {
        assert_eq!(hex_to_bytes("ABCDEF"), vec![0xab, 0xcd, 0xef]);
    }

    #[test]
    fn bytes_to_hex_and_hex_to_bytes_are_inverses() {
        let original = [0x48, 0x65, 0x6c, 0x6c, 0x6f]; // "Hello"
        assert_eq!(hex_to_bytes(&bytes_to_hex(&original)), original);
    }

    // === concatBytes ===

    #[test]
    fn concat_bytes_concatenates_multiple_arrays() {
        assert_eq!(concat_bytes(&[vec![1, 2], vec![3, 4, 5], vec![6]]), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn concat_bytes_handles_empty_arrays() {
        assert_eq!(concat_bytes::<Vec<u8>>(&[]), Vec::<u8>::new());
        assert_eq!(concat_bytes(&[Vec::<u8>::new()]), Vec::<u8>::new());
        assert_eq!(concat_bytes(&[vec![1], vec![]]), vec![1]);
    }

    #[test]
    fn concat_bytes_handles_single_array() {
        assert_eq!(concat_bytes(&[vec![1, 2, 3]]), vec![1, 2, 3]);
    }

    // === LEB128 encoding ===

    #[test]
    fn encode_leb128_encodes_small_values() {
        assert_eq!(encode_leb128(0), vec![0x00]);
        assert_eq!(encode_leb128(1), vec![0x01]);
        assert_eq!(encode_leb128(127), vec![0x7f]);
    }

    #[test]
    fn encode_leb128_encodes_multi_byte_values() {
        assert_eq!(encode_leb128(128), vec![0x80, 0x01]);
        assert_eq!(encode_leb128(255), vec![0xff, 0x01]);
        assert_eq!(encode_leb128(300), vec![0xac, 0x02]);
        assert_eq!(encode_leb128(16384), vec![0x80, 0x80, 0x01]);
    }

    #[test]
    fn decode_leb128_decodes_values() {
        assert_eq!(decode_leb128(&[0x00], 0), Leb128 { value: 0, bytes_read: 1 });
        assert_eq!(decode_leb128(&[0x7f], 0), Leb128 { value: 127, bytes_read: 1 });
        assert_eq!(decode_leb128(&[0x80, 0x01], 0), Leb128 { value: 128, bytes_read: 2 });
        assert_eq!(decode_leb128(&[0xac, 0x02], 0), Leb128 { value: 300, bytes_read: 2 });
    }

    #[test]
    fn decode_leb128_with_offset() {
        assert_eq!(decode_leb128(&[0x99, 0xac, 0x02, 0x77], 1), Leb128 { value: 300, bytes_read: 2 });
    }

    #[test]
    fn encode_leb128_and_decode_leb128_are_inverses() {
        for n in [0, 1, 127, 128, 255, 300, 16383, 16384, 1000000] {
            let encoded = encode_leb128(n);
            let decoded = decode_leb128(&encoded, 0);
            assert_eq!(decoded.value, n as i32);
            assert_eq!(decoded.bytes_read, encoded.len());
        }
    }

    // === integer serialization ===

    #[test]
    fn serialize_int_i8_u8() {
        assert_eq!(serialize_int(&big("0"), "i8"), Some(vec![0x00]));
        assert_eq!(serialize_int(&big("127"), "i8"), Some(vec![0x7f]));
        assert_eq!(serialize_int(&big("-1"), "i8"), Some(vec![0xff]));
        assert_eq!(serialize_int(&big("255"), "u8"), Some(vec![0xff]));
    }

    #[test]
    fn serialize_int_i16_u16_little_endian() {
        assert_eq!(serialize_int(&BigInt::from(0x0102), "i16"), Some(vec![0x02, 0x01]));
        assert_eq!(serialize_int(&BigInt::from(0xffff), "u16"), Some(vec![0xff, 0xff]));
    }

    #[test]
    fn serialize_int_i32_u32_little_endian() {
        assert_eq!(serialize_int(&BigInt::from(0x01020304), "i32"), Some(vec![0x04, 0x03, 0x02, 0x01]));
        assert_eq!(serialize_int(&BigInt::from(0xffffffffu32), "u32"), Some(vec![0xff, 0xff, 0xff, 0xff]));
    }

    #[test]
    fn serialize_int_i64_u64_little_endian() {
        assert_eq!(
            serialize_int(&BigInt::from(0x0102030405060708u64), "i64"),
            Some(vec![0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01])
        );
    }

    #[test]
    fn serialize_int_returns_none_for_unknown_types() {
        assert_eq!(serialize_int(&big("0"), "bool"), None);
        assert_eq!(serialize_int(&big("0"), "unknown"), None);
    }

    #[test]
    fn serialize_i32_little_endian() {
        assert_eq!(serialize_i32(0x01020304 as f64), vec![0x04, 0x03, 0x02, 0x01]);
        assert_eq!(serialize_i32(-1.0), vec![0xff, 0xff, 0xff, 0xff]);
        assert_eq!(serialize_i32(0.0), vec![0x00, 0x00, 0x00, 0x00]);
    }

    // === float serialization ===

    #[test]
    fn serialize_float_f32() {
        // 1.0 in f32 little-endian is 0x3f800000
        assert_eq!(serialize_float(1.0, "f32"), Some(vec![0x00, 0x00, 0x80, 0x3f]));
    }

    #[test]
    fn serialize_float_f64() {
        // 1.0 in f64 little-endian is 0x3ff0000000000000
        assert_eq!(serialize_float(1.0, "f64"), Some(vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f]));
    }

    #[test]
    fn serialize_float_returns_none_for_unknown_types() {
        assert_eq!(serialize_float(1.0, "i32"), None);
    }

    #[test]
    fn serialize_f64_writes_eight_bytes() {
        assert_eq!(serialize_f64(1.0), vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f]);
    }

    #[test]
    fn serialize_f64_handles_special_values() {
        // Zero
        assert_eq!(serialize_f64(0.0), vec![0x00; 8]);
        // Negative zero
        assert_eq!(serialize_f64(-0.0), vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80]);
    }

    // === bigintReplacer ===

    #[test]
    fn bigint_text_converts_bigint_to_string() {
        assert_eq!(bigint_text(&big("123")), "123");
        assert_eq!(bigint_text(&big("-456")), "-456");
        assert_eq!(bigint_text(&big("0")), "0");
    }

    // === decimalF32 ===

    #[test]
    fn the_f32_nearest_the_decimals_where_the_f64_they_are_read_as_is_halfway_between_two() {
        // Just past, just short of, and at the midpoint 1 + 2^-24
        assert_eq!(decimal_f32("1.0000000596046448"), Some(1.0 + 2f64.powi(-23)));
        assert_eq!(decimal_f32("-1.0000000596046448"), Some(-(1.0 + 2f64.powi(-23))));
        assert_eq!(decimal_f32("1.0000000596046447"), None);
        assert_eq!(decimal_f32("1.000000059604644775390625"), None);
        // Below the midpoint 1 + 3 * 2^-24, which ties to the f32 above it
        assert_eq!(decimal_f32("1.0000001788139343"), Some(1.0 + 2f64.powi(-23)));
        // Past the largest f32 but short of halfway to 2^128, and half the
        // smallest one, just past
        assert_eq!(decimal_f32("3.4028235677973366e38"), Some(3.4028234663852886e38));
        assert_eq!(decimal_f32("7.0064923216240854e-46"), Some(2f64.powi(-149)));
        // No midpoint: what Math.fround gives
        assert_eq!(decimal_f32("0.1"), None);
        assert_eq!(decimal_f32("1.5"), None);
    }

    #[test]
    fn f32_of_is_the_f32_given_or_the_nearest() {
        assert_eq!(f32_of(0.1, None), 0.1f32 as f64);
        assert_eq!(f32_of(1.0000000596046448, Some(1.0 + 2f64.powi(-23))), 1.0 + 2f64.powi(-23));
    }
}
