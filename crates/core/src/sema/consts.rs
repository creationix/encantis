//! Compile-time values, and literal types: the set of exact values an
//! expression of literals can be before it meets a concrete type
//! (reference 3.3). A constant has one number, computed exactly; nothing is
//! masked or wrapped when it is evaluated.

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};

use super::types::{TyId, TyKind, Types};
use crate::syntax::ast::BinOp;

#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    Int(BigInt),
    Float(Float),
    Bool(bool),
}

/// A float constant. A literal keeps its decimal text until it takes a type,
/// so that `0.1` at `f32` rounds once, from the decimal, and not through `f64`.
#[derive(Clone, Debug)]
pub struct Float {
    pub value: f64,
    pub text: Option<String>,
}

impl PartialEq for Float {
    fn eq(&self, other: &Float) -> bool {
        self.value.to_bits() == other.value.to_bits()
    }
}

impl Eq for Float {}

impl std::hash::Hash for Float {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.value.to_bits().hash(state);
    }
}

impl Float {
    pub fn computed(value: f64) -> Float {
        Float { value, text: None }
    }

    /// The nearest `f32`, from the decimal text where there is one.
    pub fn to_f32(&self) -> f32 {
        match &self.text {
            Some(text) => text.parse::<f32>().unwrap_or(narrow_f64(self.value)),
            None => narrow_f64(self.value),
        }
    }

    /// The number as a message shows it.
    pub fn show(&self) -> String {
        show_f64(self.value)
    }
}

/// A float as JavaScript writes a number, which is how the messages of the
/// TypeScript compiler show one: the shortest digits that read back, with
/// an exponent from 1e21 up and below 1e-6.
pub fn show_f64(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-Infinity".into() } else { "Infinity".into() };
    }
    if value == 0.0 {
        return "0".into();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    // d.ddde±x, with the shortest digits
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap();
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exponent.parse::<i32>().unwrap() + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let sign = if e < 0 { '-' } else { '+' };
        if k == 1 {
            format!("{digits}e{sign}{}", e.abs())
        } else {
            format!("{}.{}e{sign}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    format!("{sign}{body}")
}

/// The values an expression of literals may be: integers or floats, never
/// both, in the order they were first computed, each once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LitSet {
    Ints(Vec<BigInt>),
    Floats(Vec<Float>),
}

/// An operator on literal types takes at most this many values a side, and
/// gives at most this many.
pub const MAX_VALUES: usize = 256;

impl LitSet {
    pub fn int(value: BigInt) -> LitSet {
        LitSet::Ints(vec![value])
    }
    pub fn float(value: Float) -> LitSet {
        LitSet::Floats(vec![value])
    }

    pub fn is_int(&self) -> bool {
        matches!(self, LitSet::Ints(_))
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        match self {
            LitSet::Ints(v) => v.len(),
            LitSet::Floats(v) => v.len(),
        }
    }

    /// The one value, if there is only one.
    pub fn single(&self) -> Option<Const> {
        match self {
            LitSet::Ints(v) if v.len() == 1 => Some(Const::Int(v[0].clone())),
            LitSet::Floats(v) if v.len() == 1 => Some(Const::Float(v[0].clone())),
            _ => None,
        }
    }

    /// Both sets' values, or None for integers with floats.
    pub fn union(&self, other: &LitSet) -> Option<LitSet> {
        match (self, other) {
            (LitSet::Ints(a), LitSet::Ints(b)) => {
                let mut all = a.clone();
                for v in b {
                    if !all.contains(v) {
                        all.push(v.clone());
                    }
                }
                Some(LitSet::Ints(all))
            }
            (LitSet::Floats(a), LitSet::Floats(b)) => {
                let mut all = a.clone();
                for v in b {
                    if !all.contains(v) {
                        all.push(v.clone());
                    }
                }
                Some(LitSet::Floats(all))
            }
            _ => None,
        }
    }

    /// `int(300)`, `int(1|300)`, `float(2.5)`
    pub fn show(&self) -> String {
        match self {
            LitSet::Ints(v) => format!("int({})", v.iter().map(BigInt::to_string).collect::<Vec<_>>().join("|")),
            LitSet::Floats(v) => format!("float({})", v.iter().map(Float::show).collect::<Vec<_>>().join("|")),
        }
    }

    /// The values alone: `300`, `1|300`
    pub fn show_values(&self) -> String {
        match self {
            LitSet::Ints(v) => v.iter().map(BigInt::to_string).collect::<Vec<_>>().join("|"),
            LitSet::Floats(v) => v.iter().map(Float::show).collect::<Vec<_>>().join("|"),
        }
    }
}

/// Whether an integer is a value of a type.
pub fn int_fits(types: &Types, value: &BigInt, ty: TyId) -> bool {
    match types.int_range(ty) {
        Some((least, most)) => *value >= BigInt::from(least) && *value <= BigInt::from(most),
        None => false,
    }
}

/// Whether a float constant is a value of a float type. A literal as it is
/// written rounds once, to a finite number; what literals were computed to
/// has to be the number exactly.
pub fn float_fits(types: &Types, value: &Float, ty: TyId) -> bool {
    match types.kind(ty) {
        TyKind::F64 => true,
        TyKind::F32 if !value.value.is_finite() => true,
        TyKind::F32 if value.text.is_some() => value.to_f32().is_finite(),
        TyKind::F32 => value.value.is_nan() || widen_f32(narrow_f64(value.value)) == value.value,
        _ => false,
    }
}

/// Why an operator on constants has no value.
#[derive(Debug, PartialEq)]
pub enum Refused {
    DivisionByZero,
    /// A shift count below 0, or one too large to compute with
    ShiftCount,
    /// No such operator on these constants
    NotDefined,
}

/// An arithmetic or bitwise operator on two exact integers.
pub fn int_op(op: BinOp, a: &BigInt, b: &BigInt) -> Result<BigInt, Refused> {
    Ok(match op {
        BinOp::Add => a + b,
        BinOp::Sub => a - b,
        BinOp::Mul => a * b,
        BinOp::Div | BinOp::Rem => {
            if b.is_zero() {
                return Err(Refused::DivisionByZero);
            }
            // Truncated toward zero, as wasm divides
            if op == BinOp::Div {
                a / b
            } else {
                a % b
            }
        }
        BinOp::BitAnd => a & b,
        BinOp::BitOr => a | b,
        BinOp::BitXor => a ^ b,
        BinOp::Shl | BinOp::Shr => {
            let count = b.to_u32().filter(|&c| c <= 1024).ok_or(Refused::ShiftCount)?;
            if b.is_negative() {
                return Err(Refused::ShiftCount);
            }
            if op == BinOp::Shl {
                a << count
            } else {
                a >> count
            }
        }
        _ => return Err(Refused::NotDefined),
    })
}

pub fn float_op(op: BinOp, a: f64, b: f64) -> Result<f64, Refused> {
    Ok(match op {
        BinOp::Add => a + b,
        BinOp::Sub => a - b,
        BinOp::Mul => a * b,
        BinOp::Div => a / b,
        _ => return Err(Refused::NotDefined),
    })
}

/// A comparison of two constants of one kind.
pub fn compare(op: BinOp, a: &Const, b: &Const) -> Option<bool> {
    use std::cmp::Ordering::*;
    let ordering = match (a, b) {
        (Const::Int(a), Const::Int(b)) => Some(a.cmp(b)),
        (Const::Float(a), Const::Float(b)) => a.value.partial_cmp(&b.value),
        (Const::Bool(a), Const::Bool(b)) => Some(a.cmp(b)),
        _ => return None,
    };
    Some(match (op, ordering) {
        (BinOp::Eq, o) => o == Some(Equal),
        (BinOp::Ne, o) => o != Some(Equal),
        (BinOp::Lt, o) => o == Some(Less),
        (BinOp::Le, o) => matches!(o, Some(Less | Equal)),
        (BinOp::Gt, o) => o == Some(Greater),
        (BinOp::Ge, o) => matches!(o, Some(Greater | Equal)),
        _ => return None,
    })
}

/// The integer a literal's digits write.
pub fn parse_int(negative: bool, radix: u32, digits: &str) -> BigInt {
    let value = BigInt::parse_bytes(digits.as_bytes(), radix).unwrap_or_default();
    if negative {
        -value
    } else {
        value
    }
}

/// The low 64 bits of an integer constant, as wasm's constant holds it.
pub fn low_bits(value: &BigInt) -> u64 {
    let modulus = BigInt::from(1u8) << 64;
    let wrapped: BigInt = ((value % &modulus) + &modulus) % &modulus;
    wrapped.to_u64().unwrap_or(0)
}

/// The number of an expression of constants, float arithmetic included,
/// which a global's value has to be. `single`: it is computed as an `f32`.
pub fn constant_value(e: &super::hir::Expr, single: bool) -> Option<Const> {
    use super::hir::ExprKind;
    match &e.kind {
        ExprKind::Const(c) => Some(c.clone()),
        ExprKind::Neg(a) => match constant_value(a, single)? {
            Const::Float(f) => Some(Const::Float(Float::computed(-f.value))),
            _ => None,
        },
        ExprKind::ShrExact(..) => None,
        ExprKind::Binary(op, a, b) => match (constant_value(a, single)?, constant_value(b, single)?) {
            (Const::Float(x), Const::Float(y)) => {
                let value = if single {
                    let (x, y) = (narrow_f64(x.value), narrow_f64(y.value));
                    widen_f32(match op {
                        BinOp::Add => x + y,
                        BinOp::Sub => x - y,
                        BinOp::Mul => x * y,
                        BinOp::Div => x / y,
                        _ => return None,
                    })
                } else {
                    float_op(*op, x.value, y.value).ok()?
                };
                Some(Const::Float(Float::computed(value)))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The numbers of a compound value of constants, one for each register,
/// in their order. False where it is no constant.
pub fn constant_values(types: &super::types::Types, e: &super::hir::Expr, out: &mut Vec<Const>) -> bool {
    use super::hir::ExprKind;
    match &e.kind {
        ExprKind::Tuple { parts, order, .. } => match order {
            None => parts.iter().all(|part| constant_values(types, part, out)),
            Some(order) => order.iter().all(|&part| constant_values(types, &parts[part as usize], out)),
        },
        ExprKind::Repeat(element, n) => {
            let mut one = Vec::new();
            if !constant_values(types, element, &mut one) {
                return false;
            }
            // (a repeat too large to hold was refused where its type is)
            for _ in 0..*n {
                out.extend(one.iter().cloned());
            }
            true
        }
        _ => {
            let single = matches!(types.kind(e.ty()), super::types::TyKind::F32);
            match constant_value(e, single) {
                Some(c) => {
                    out.push(c);
                    true
                }
                None => false,
            }
        }
    }
}

/// `min` or `max` of two floats, as the wasm instruction gives it: a NaN
/// where either is one, and of the two zeros the negative one is less.
pub fn float_min_max(min: bool, x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == y {
        // 0.0 and -0.0 compare equal
        return if x.is_sign_negative() == min { x } else { y };
    }
    if (x < y) == min {
        x
    } else {
        y
    }
}

/// An `f32` constant in the `f64` every float constant is held in. A NaN
/// keeps its sign and its payload, which a conversion would not: the
/// constant is the same bits when it is taken back (`narrow_f64`).
pub fn widen_f32(x: f32) -> f64 {
    if !x.is_nan() {
        return x as f64;
    }
    let bits = x.to_bits();
    f64::from_bits(((bits >> 31) as u64) << 63 | 0x7ff << 52 | ((bits & 0x7f_ffff) as u64) << 29)
}

/// The `f32` a held constant is: rounded to nearest, a NaN with its sign
/// and the payload bits an `f32` has room for.
pub fn narrow_f64(x: f64) -> f32 {
    if !x.is_nan() {
        return x as f32;
    }
    let bits = x.to_bits();
    let payload = ((bits >> 29) & 0x7f_ffff) as u32;
    f32::from_bits(((bits >> 63) as u32) << 31 | 0x7f80_0000 | if payload == 0 { 0x40_0000 } else { payload })
}
