//! Compile-time values, and literal types: the set of exact values an
//! expression of literals can be before it meets a concrete type
//! (reference 3.3). A constant has one number, computed exactly; nothing is
//! masked or wrapped when it is evaluated.

use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};

use super::amount::{Amount, FloatStep, Side, Step};
use super::count::Count;
use super::hir::{Builtin, Conversion, Expr, ExprKind};
use super::types::{TyId, TyKind, Types, ValType};
use crate::syntax::ast::BinOp;

#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    Int(BigInt),
    Float(Float),
    Bool(bool),
    /// In the check of a generic's declaration: one that each instance has
    /// otherwise, and is as much a constant there. Of what kind it is, its
    /// type says
    Open(Amount),
}

impl From<Side> for Const {
    fn from(number: Side) -> Const {
        match number {
            Side::Known(n) => Const::Int(n),
            Side::Open(amount) => Const::Open(amount),
            Side::Real(..) | Side::None => unreachable!("a whole number"),
        }
    }
}

impl From<Count> for Const {
    fn from(count: Count) -> Const {
        match count {
            Count::Known(n) => Const::Int(n.get().into()),
            Count::Open(amount) => Const::Open(amount),
        }
    }
}

impl Const {
    pub fn is_open(&self) -> bool {
        matches!(self, Const::Open(_))
    }

    /// What a step on numbers gives, one of which each instance has
    /// otherwise.
    pub fn stepped(step: Step, a: &Const, b: Option<&Const>) -> Const {
        Amount::computed(step, [a.operand(), b.map_or(Side::None, Const::operand)]).into()
    }

    /// What a step on a number that is known gives in the type that a type
    /// parameter is, `300 as T`. `size`: the size of that type, which is one
    /// for each type parameter, as the step has the type.
    pub fn stepped_in(step: Step, number: &Const, size: &Amount) -> Const {
        Amount::computed(step, [number.operand(), Side::Open(size.clone())]).into()
    }

    fn operand(&self) -> Side {
        match self {
            Const::Int(n) => Side::Known(n.clone()),
            Const::Float(f) => Side::Real(f.value.to_bits(), f.to_f32().to_bits()),
            Const::Bool(b) => Side::Known(BigInt::from(*b as u8)),
            Const::Open(amount) => Side::Open(amount.clone()),
        }
    }

    /// The whole number that it is.
    pub fn side(&self) -> Option<Side> {
        match self {
            Const::Int(n) => Some(Side::Known(n.clone())),
            Const::Open(amount) => Some(Side::Open(amount.clone())),
            Const::Float(_) | Const::Bool(_) => None,
        }
    }

    /// It as an error writes it.
    pub fn text(&self) -> String {
        match self {
            Const::Int(n) => n.to_string(),
            Const::Float(f) => show_f64(f.value),
            Const::Bool(b) => b.to_string(),
            Const::Open(amount) => amount.alone(),
        }
    }

    /// The number as one of a type: a length, a bound or a size. None for
    /// one that no type has: below 0, or no whole number.
    pub fn count(&self) -> Option<Count> {
        match self {
            Const::Int(n) => n.to_u128().map(Count::from),
            Const::Open(amount) => Some(Count::Open(amount.clone())),
            Const::Float(_) | Const::Bool(_) => None,
        }
    }

    /// The bytes it takes in memory, so many.
    pub fn bytes(&self, size: usize) -> Vec<u8> {
        match self {
            Const::Bool(b) => vec![*b as u8],
            Const::Int(v) => low_bits(v).to_le_bytes()[..size.min(8)].to_vec(),
            Const::Float(f) => match size {
                4 => f.to_f32().to_bits().to_le_bytes().to_vec(),
                8 => f.value.to_bits().to_le_bytes().to_vec(),
                // (of a type parameter, whose size is its instances': the
                // look at a declaration lays nothing out)
                _ => vec![0; size],
            },
            Const::Open(_) => vec![0; size],
        }
    }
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

/// The NaN that the compiler gives where it computes one, the canonical
/// one. WebAssembly leaves its sign to the engine, and what it keeps of an
/// operand's, and so do the machines the compiler runs on: one source is
/// one module (#938).
const NAN: f64 = f64::from_bits(0x7ff8 << 48);

impl Float {
    /// What a step of float arithmetic gives, or a conversion from one
    /// float type to the other.
    pub fn computed(value: f64) -> Float {
        Float::exact(if value.is_nan() { NAN } else { value })
    }

    /// These bits: a value as it is, or with another sign. A NaN that is
    /// written by its bits keeps them.
    pub fn exact(value: f64) -> Float {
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

/// A float as a program writes it: `0.0`, `2.5`, `1.0e300`.
pub fn written_f64(value: f64) -> String {
    if !value.is_finite() {
        return show_f64(value);
    }
    let text = if value == 0.0 && value.is_sign_negative() { "-0".to_string() } else { show_f64(value).replace("e+", "e") };
    // (a whole number has its `.0`, before an exponent too)
    let digits =
        text.trim_start_matches('-').chars().take_while(char::is_ascii_digit).count() + (text.len() - text.trim_start_matches('-').len());
    if text[digits..].is_empty() || text[digits..].starts_with('e') {
        format!("{}.0{}", &text[..digits], &text[digits..])
    } else {
        text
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

    /// The values of all of several sets, or None for integers with floats.
    ///
    /// (the elements of an array have one type, so what is asked of all of
    /// them gives one set as often as there are elements: it is read once)
    pub fn of_all(sets: &[&LitSet]) -> Option<LitSet> {
        let mut read = std::collections::HashSet::new();
        let sets: Vec<&LitSet> = sets.iter().copied().filter(|&set| read.insert(std::ptr::from_ref(set))).collect();
        fn distinct<'s, T: Clone + Eq + std::hash::Hash + 's>(values: impl Iterator<Item = &'s T>) -> Vec<T> {
            let mut seen = std::collections::HashSet::new();
            values.filter(|&value| seen.insert(value)).cloned().collect()
        }
        // (the elements of one array have the set of all of them, each: a
        // set that is there many times is read once)
        let mut met = std::collections::HashSet::new();
        let sets: Vec<&LitSet> = sets.iter().copied().filter(|&set| met.insert(set as *const LitSet)).collect();
        let ints: Option<Vec<&Vec<BigInt>>> = sets.iter().map(|set| if let LitSet::Ints(v) = set { Some(v) } else { None }).collect();
        if let Some(ints) = ints {
            return Some(LitSet::Ints(distinct(ints.into_iter().flatten())));
        }
        let floats: Option<Vec<&Vec<Float>>> = sets.iter().map(|set| if let LitSet::Floats(v) = set { Some(v) } else { None }).collect();
        floats.map(|floats| LitSet::Floats(distinct(floats.into_iter().flatten())))
    }

    /// `int(300)`, `int(1|300)`, `float(2.5)`
    pub fn show(&self) -> String {
        match self {
            LitSet::Ints(_) => format!("int({})", self.show_values()),
            LitSet::Floats(_) => format!("float({})", self.show_values()),
        }
    }

    /// The values as a program writes them: `300`, `2.0`, `1.5|-0.0`
    pub fn show_written(&self) -> String {
        match self {
            LitSet::Ints(_) => self.show_values(),
            LitSet::Floats(v) => listed(v, |f| written_f64(f.value)),
        }
    }

    /// The values alone: `300`, `1|300`
    pub fn show_values(&self) -> String {
        match self {
            LitSet::Ints(v) => listed(v, BigInt::to_string),
            LitSet::Floats(v) => listed(v, Float::show),
        }
    }
}

/// The values of a set as a message gives them: all of them while an
/// operator takes as many (reference 3.3), and of a table's thousands the
/// first few and how many they are.
fn listed<T>(values: &[T], show: impl Fn(&T) -> String) -> String {
    let some = if values.len() > MAX_VALUES { 8 } else { values.len() };
    let shown = values[..some].iter().map(show).collect::<Vec<_>>().join("|");
    match values.len() {
        all if all > some => format!("{shown}|... {all} values"),
        _ => shown,
    }
}

/// Whether an integer is a value of a type.
pub fn int_fits(types: &Types, value: &BigInt, ty: TyId) -> bool {
    types.is_int(ty) && types.takes(ty, &Side::Known(value.clone())).may()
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

/// Whether a number is one an integer literal can be: in the range of the
/// integer types together, -2^63 to 2^512 - 1 (reference 3.3).
pub fn in_literal_range(value: &BigInt) -> bool {
    let one = BigInt::from(1);
    *value >= -(&one << 63u32) && *value < (&one << 512u32)
}

pub const OUT_OF_RANGE: &str = "integer literal outside the range -2^63 to 2^512-1";

/// Why an operator on constants has no value.
#[derive(Debug, PartialEq)]
pub enum Refused {
    DivisionByZero,
    /// A shift count below 0
    ShiftCount,
    /// A number no integer literal is: outside -2^63 to 2^512 - 1
    OutOfRange,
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
            if b.is_negative() {
                return Err(Refused::ShiftCount);
            }
            // (no integer literal has more than 512 bits: a count past
            // them leaves the sign of a right shift, and no literal of a
            // left one)
            match (b.to_u32().filter(|&c| c <= 1024), op == BinOp::Shl) {
                (Some(count), true) => a << count,
                (Some(count), false) => a >> count,
                (None, true) if a.is_zero() => BigInt::zero(),
                (None, true) => return Err(Refused::OutOfRange),
                (None, false) if a.is_negative() => -BigInt::from(1),
                (None, false) => BigInt::zero(),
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

/// The number of an expression of constants, float arithmetic and
/// conversions included, which a global's value has to be. `convert`: a
/// constant as another type, where that is known when the program is
/// compiled.
pub fn constant_value(e: &Expr, types: &Types, convert: &dyn Fn(Conversion, &Const, TyId, TyId) -> Option<Const>) -> Option<Const> {
    let value = |e: &Expr| constant_value(e, types, convert);
    // (of a number that each instance has otherwise)
    let stepped = |step: Step, a: &Const, b: Option<&Const>| Some(Const::stepped(types.step_in(step, e.ty()), a, b));
    match &e.kind {
        ExprKind::Const(c) => Some(c.clone()),
        ExprKind::Size(_) => e.number(),
        // (what a length that has to run is computed with is no constant)
        ExprKind::Known { .. } => e.number(),
        ExprKind::Neg(a) => match value(a)? {
            Const::Float(f) => Some(Const::Float(Float::exact(-f.value))),
            // (an integer that is no constant by itself: a bool counted)
            Const::Int(v) => Some(Const::Int(-v)),
            Const::Bool(_) => None,
            of @ Const::Open(_) => stepped(Step::Neg, &of, None),
        },
        ExprKind::Binary(op, a, b) => match (value(a)?, value(b)?) {
            (Const::Float(x), Const::Float(y)) => {
                // (an f32 is computed as one)
                let computed = if e.ty() == TyId::F32 {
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
                Some(Const::Float(Float::computed(computed)))
            }
            // (integers too: a step on a number that is computed where the
            // program runs, a cast of float arithmetic)
            (Const::Int(x), Const::Int(y)) => int_op(*op, &x, &y).ok().map(Const::Int),
            (a, b) if a.is_open() || b.is_open() => stepped(Step::Op(*op), &a, Some(&b)),
            _ => None,
        },
        ExprKind::ShrExact(a, b) => match (value(a)?, value(b)?) {
            (Const::Int(x), Const::Int(y)) => int_op(BinOp::Shr, &x, &y).ok().map(Const::Int),
            _ => None,
        },
        ExprKind::Convert(how, a) => convert(*how, &value(a)?, a.ty(), e.ty()),
        ExprKind::Promised { value: of, .. } => value(of),
        // (these pick one of their operands, or its sign: nothing is
        // rounded. Of a NaN they pick none: it is one computed)
        ExprKind::Builtin(builtin @ (Builtin::Min | Builtin::Max), operands) => match (value(&operands[0])?, value(&operands[1])?) {
            (Const::Int(x), Const::Int(y)) => Some(Const::Int(if (*builtin == Builtin::Min) == (x < y) { x } else { y })),
            (Const::Float(x), Const::Float(y)) => {
                Some(Const::Float(Float::computed(float_min_max(*builtin == Builtin::Min, x.value, y.value))))
            }
            (a, b) if a.is_open() || b.is_open() => stepped(if *builtin == Builtin::Min { Step::Min } else { Step::Max }, &a, Some(&b)),
            _ => None,
        },
        ExprKind::Builtin(Builtin::Abs, operands) => match value(&operands[0])? {
            Const::Int(x) => Some(Const::Int(x.abs())),
            Const::Float(x) => Some(Const::Float(Float::exact(x.value.abs()))),
            Const::Bool(_) => None,
            of @ Const::Open(_) => stepped(Step::Abs, &of, None),
        },
        ExprKind::Builtin(Builtin::Copysign, operands) => match (value(&operands[0])?, value(&operands[1])?) {
            (Const::Float(x), Const::Float(y)) => Some(Const::Float(Float::exact(x.value.copysign(y.value)))),
            (a, b) if a.is_open() || b.is_open() => stepped(Step::Float(FloatStep::Copysign, e.ty()), &a, Some(&b)),
            _ => None,
        },
        // A part of a literal of numbers alone is its number where the
        // tree is made; the length of data, or of a range of it, is known
        // with nothing to run; what is left runs, or is no one number
        ExprKind::Part { .. } | ExprKind::After(..) => e.number(),
        ExprKind::Tuple { .. } | ExprKind::Repeat(..) => None,
        ExprKind::Error | ExprKind::AtFloat | ExprKind::Local(..) | ExprKind::Global(..) => None,
        ExprKind::Call(..) | ExprKind::Builtin(..) | ExprKind::If { .. } => None,
        // (a value of an enum is no number, and its tag is read where it runs)
        ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => None,
        // (what gives a bool is computed where the tree is made, or runs)
        ExprKind::Complement(_) | ExprKind::Not(_) | ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) => None,
        // (an address, and what lies at one, is known where the program runs)
        ExprKind::At { .. }
        | ExprKind::Move { .. }
        | ExprKind::Element { .. }
        | ExprKind::Coalesce { .. }
        | ExprKind::Range { .. }
        | ExprKind::None
        | ExprKind::IsNone { .. }
        | ExprKind::Bind { .. }
        | ExprKind::View { .. }
        | ExprKind::Offset { .. }
        | ExprKind::Data(_)
        | ExprKind::Cell { .. }
        | ExprKind::Stored(_) => None,
    }
}

/// `min` or `max` of two floats, as the wasm instruction gives it: the NaN
/// where either is one, and of the two zeros the negative one is less.
pub fn float_min_max(min: bool, x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return NAN;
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

/// A constant of a register of an enum's payload, as the bits its slot
/// holds (reference 2.9): an `i32` in an `i64` slot is extended with zeros,
/// and a float in an integer slot is its bits.
pub fn in_slot(value: &Const, own: ValType, slot: ValType) -> Const {
    if own == slot {
        return value.clone();
    }
    let bits: u64 = match (value, own) {
        (Const::Float(f), ValType::F32) => f.to_f32().to_bits() as u64,
        (Const::Float(f), _) => f.value.to_bits(),
        (Const::Int(v), _) => low_bits(v) as u32 as u64,
        (Const::Bool(b), _) => *b as u64,
        // (the look at a declaration lays nothing out)
        (Const::Open(_), _) => return value.clone(),
    };
    Const::Int(BigInt::from(bits))
}

/// The zero a slot holds where its variant's payload does not reach it.
pub fn zero_of(slot: ValType) -> Const {
    match slot {
        ValType::I32 | ValType::I64 => Const::Int(BigInt::from(0)),
        ValType::F32 | ValType::F64 => Const::Float(Float::computed(0.0)),
    }
}

#[cfg(test)]
mod tests {
    use crate::{compile, Options};

    fn module(source: &str) -> Vec<u8> {
        let compiled = compile(source, Options::default());
        assert!(compiled.diagnostics.is_empty(), "{source}: {:?}", compiled.diagnostics);
        crate::wasm::emit::emit(&compiled.module.expect("a module"))
    }

    /// Each NaN that is computed is the canonical one. The operand has a
    /// payload, which any machine that did the arithmetic would keep, so
    /// this says the same on each of them, whatever sign one gives a NaN.
    #[test]
    fn a_nan_that_is_computed_is_the_canonical_one() {
        let same = |computed: &str, of: &str, bits: &str| {
            for (written, number) in
                [(computed, format!("({bits}) asbits {of}")), (&format!("({computed}) asbits u{}", &of[1..]), bits.to_string())]
            {
                let of = if written == computed { of.to_string() } else { format!("u{}", &of[1..]) };
                // (its bits are a number, and left to run is nothing)
                let whole = |value: &str| match written == computed {
                    true => format!("data row: *[1]{of} = [{value}]\nglobal g: {of} = {value}"),
                    false => format!("data row: *[1]{of} = [{value}]\nglobal g = {value}\nexport func f() -> {of} => {value}"),
                };
                assert_eq!(module(&whole(written)), module(&whole(&number)), "{written}");
            }
        };
        for (a, of, nan) in [
            ("(0xffc00001:u32) asbits f32", "f32", "0x7fc00000:u32"),
            ("(0xfff8000000000001:u64) asbits f64", "f64", "0x7ff8000000000000:u64"),
        ] {
            let one = format!("1.0:{of}");
            for op in ["+", "-", "*", "/"] {
                same(&format!("({a}) {op} ({one})"), of, nan);
                same(&format!("({one}) {op} ({a})"), of, nan);
            }
            same(&format!("(0.0:{of}) / (0.0:{of})"), of, nan);
            same(&format!("min({a}, {one})"), of, nan);
            same(&format!("max({one}, {a})"), of, nan);
        }
        same("((0xffc00001:u32) asbits f32) to f64", "f64", "0x7ff8000000000000:u64");
        same("((0xfff8000020000000:u64) asbits f64) to f32", "f32", "0x7fc00000:u32");
        // One that is written by its bits keeps them, but for its sign
        same("-((0x7fa00001:u32) asbits f32)", "f32", "0xffa00001:u32");
        same("abs((0xffa00001:u32) asbits f32)", "f32", "0x7fa00001:u32");
        same("copysign((0x7fa00001:u32) asbits f32, -1.0)", "f32", "0xffa00001:u32");
        same("-((0.0:f64) / (0.0:f64))", "f64", "0xfff8000000000000:u64");
        same("copysign(1.0:f64, (0.0:f64) / (0.0:f64))", "f64", "0x3ff0000000000000:u64");
        // Also where the operand is left to run, as a size is
        let least = "min(sizeof(u32) to f64, (0xfff8000000000001:u64) asbits f64)";
        same(least, "f64", "0x7ff8000000000000:u64");
        let sign = |value: &str| module(&format!("export func f() -> i32 => {value}"));
        assert_eq!(sign(&format!("copysign(1.0:f64, {least}) to i32")), sign("1"));
    }
}
