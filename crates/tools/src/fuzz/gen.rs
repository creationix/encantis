//! Writes a program of numbers, functions and control flow from a stream of
//! random numbers: what the Rust compiler does today (reference 1.5, 2.1, 2.2,
//! 2.10, 3.1, 3.3 to 3.5, 4, 5, 10.1, 10.2, 12), and in three programs of
//! five the values held in registers too (2.4 to 2.6, 2.12): structs, tuples
//! and fixed arrays, as types, literals, variables, parameters, results,
//! globals and patterns. Half of those have enums and brands as well (2.9,
//! 2.13, 6.3): `gen/kinds.rs`.
//!
//! The generator knows the type of each expression it writes, whether that
//! is a literal type or a concrete one, and the value of each constant, so
//! that most programs are accepted: an operand agrees with the other, a
//! literal fits what it meets, a constant does not wrap, a divisor that is a
//! literal is not zero. One program in three is given one mistake on
//! purpose (`Fault`), so that what the compilers say of a wrong program is
//! compared as well as what they build of a right one. Where the generator's
//! idea of the language is too simple the program is refused by both, which
//! is a comparison too.

use super::rng::Rng;

mod kinds;
use kinds::Kind;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum T {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    U128,
    U256,
    U512,
    F32,
    F64,
    Bool,
    Unit,
}

const INTS: [T; 11] = [T::I8, T::I16, T::I32, T::I64, T::U8, T::U16, T::U32, T::U64, T::U128, T::U256, T::U512];

impl T {
    fn name(self) -> &'static str {
        match self {
            T::I8 => "i8",
            T::I16 => "i16",
            T::I32 => "i32",
            T::I64 => "i64",
            T::U8 => "u8",
            T::U16 => "u16",
            T::U32 => "u32",
            T::U64 => "u64",
            T::U128 => "u128",
            T::U256 => "u256",
            T::U512 => "u512",
            T::F32 => "f32",
            T::F64 => "f64",
            T::Bool => "bool",
            T::Unit => "()",
        }
    }
    fn is_int(self) -> bool {
        INTS.contains(&self)
    }
    fn is_float(self) -> bool {
        matches!(self, T::F32 | T::F64)
    }
    fn bits(self) -> u32 {
        match self {
            T::I8 | T::U8 => 8,
            T::I16 | T::U16 => 16,
            T::I32 | T::U32 | T::F32 => 32,
            T::I64 | T::U64 | T::F64 => 64,
            T::U128 => 128,
            T::U256 => 256,
            T::U512 => 512,
            T::Bool | T::Unit => 1,
        }
    }
    fn signed(self) -> bool {
        matches!(self, T::I8 | T::I16 | T::I32 | T::I64)
    }
    /// An integer of several registers (reference 2.1, Wide integers).
    fn wide(self) -> bool {
        matches!(self, T::U128 | T::U256 | T::U512)
    }
    /// (of a wide one those numbers that are followed here)
    fn range(self) -> (i128, i128) {
        let bits = self.bits();
        if self.wide() {
            (0, i128::MAX)
        } else if self.signed() {
            (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
        } else {
            (0, (1i128 << bits) - 1)
        }
    }
    /// A value of `self` is a value of `to` with nothing written (2.10).
    fn widens(self, to: T) -> bool {
        if self == to {
            return true;
        }
        if self == T::F32 && to == T::F64 {
            return true;
        }
        if !self.is_int() || !to.is_int() {
            return false;
        }
        match (self.signed(), to.signed()) {
            (false, false) | (true, true) | (false, true) => self.bits() < to.bits(),
            (true, false) => false,
        }
    }
    fn narrower(self) -> Vec<T> {
        INTS.iter().chain(&[T::F32]).copied().filter(|t| *t != self && t.widens(self)).collect()
    }
}

/// The type of a value held in registers: a number, a struct or a tuple
/// of such, a fixed array of one, or an enum or a brand the module
/// declares.
#[derive(Clone, PartialEq, Debug)]
enum V {
    One(T),
    /// Fields that each have a name (a struct), or none of them (a tuple)
    Fields(Vec<(Option<String>, V)>),
    Array(u32, Box<V>),
    /// An enum or a brand, by its place among the module's (`Gen::kinds`)
    Kind(usize),
}

/// A step from a value to a part of it: a field by its name or its
/// number, or the element `.0` of the `.1` an array has.
#[derive(Clone, Debug)]
enum Seg {
    Field(String),
    At(u32, u32),
}

impl V {
    /// The numbers in it, each with the steps that reach it. (An enum and
    /// a brand have none that a path reaches.)
    fn leaves(&self, path: &mut Vec<Seg>, out: &mut Vec<(Vec<Seg>, T)>) {
        match self {
            V::One(t) => out.push((path.clone(), *t)),
            V::Kind(_) => {}
            V::Fields(fields) => {
                for (i, (name, of)) in fields.iter().enumerate() {
                    path.push(Seg::Field(name.clone().unwrap_or_else(|| i.to_string())));
                    of.leaves(path, out);
                    path.pop();
                }
            }
            V::Array(n, of) => {
                for i in 0..*n {
                    path.push(Seg::At(i, *n));
                    of.leaves(path, out);
                    path.pop();
                }
            }
        }
    }

    /// Its parts that are values of several registers themselves.
    fn parts(&self, path: &mut Vec<Seg>, out: &mut Vec<(Vec<Seg>, V)>) {
        if !path.is_empty() && !matches!(self, V::One(_)) {
            out.push((path.clone(), self.clone()));
        }
        match self {
            V::One(_) | V::Kind(_) => {}
            V::Fields(fields) => {
                for (i, (name, of)) in fields.iter().enumerate() {
                    path.push(Seg::Field(name.clone().unwrap_or_else(|| i.to_string())));
                    of.parts(path, out);
                    path.pop();
                }
            }
            V::Array(n, of) => {
                for i in 0..*n {
                    path.push(Seg::At(i, *n));
                    of.parts(path, out);
                    path.pop();
                }
            }
        }
    }

    fn named(&self) -> bool {
        matches!(self, V::Fields(fields) if fields.iter().all(|(name, _)| name.is_some()))
    }
}

/// A part of a variable as it is written with plain numbers: `p.x`, `a[1]`.
fn path_of(root: &str, steps: &[Seg]) -> String {
    let mut out = root.to_string();
    for step in steps {
        match step {
            Seg::Field(name) => out.push_str(&format!(".{name}")),
            Seg::At(i, _) => out.push_str(&format!("[{i}]")),
        }
    }
    out
}

/// A variable or a global of several registers.
#[derive(Clone, Debug)]
struct Held {
    name: String,
    v: V,
    assigned: bool,
}

/// A function with a value of several registers among its parameters or
/// for its result.
#[derive(Clone, Debug)]
struct VFunc {
    name: String,
    params: Vec<V>,
    /// None: it gives nothing
    ret: Option<V>,
}

/// The values of a literal type.
#[derive(Clone, Debug)]
enum Lit {
    I(Vec<i128>),
    F(Vec<f64>),
}

/// An expression as written, with what the generator knows of it.
#[derive(Clone, Debug)]
struct Ex {
    s: String,
    prec: u8,
    /// A literal type's values; none for a concrete type
    lit: Option<Lit>,
    /// A constant of a concrete integer type, and its value
    k: Option<i128>,
    /// A constant of a concrete type whose value is not followed
    konst: bool,
}

const P_OR: u8 = 1;
const P_AND: u8 = 2;
const P_NOT: u8 = 3;
const P_CMP: u8 = 4;
const P_BOR: u8 = 5;
const P_XOR: u8 = 6;
const P_BAND: u8 = 7;
const P_SHIFT: u8 = 8;
const P_ADD: u8 = 9;
const P_MUL: u8 = 10;
const P_PREFIX: u8 = 11;
const P_CAST: u8 = 12;
const P_ATOM: u8 = 13;

impl Ex {
    fn of(s: impl Into<String>, prec: u8) -> Ex {
        Ex { s: s.into(), prec, lit: None, k: None, konst: false }
    }
    fn atom(s: impl Into<String>) -> Ex {
        Ex::of(s, P_ATOM)
    }
    fn is_const(&self) -> bool {
        self.lit.is_some() || self.k.is_some() || self.konst
    }
    /// The integers it may be, where it is a constant whose values are known.
    fn ints(&self) -> Option<Vec<i128>> {
        match (&self.lit, self.k) {
            (Some(Lit::I(values)), _) => Some(values.clone()),
            (None, Some(k)) => Some(vec![k]),
            _ => None,
        }
    }
    /// As an operand of what binds as `prec` does.
    fn at(&self, prec: u8) -> String {
        if self.prec >= prec {
            self.s.clone()
        } else {
            paren(&self.s)
        }
    }
}

/// In parentheses. Directly after `(` a name and `:` name a field, so a
/// name with a type written on it is in parentheses of its own.
fn paren(s: &str) -> String {
    format!("({})", guard(s))
}

/// For a place where `name:` would name a field or an argument.
fn guard(s: &str) -> String {
    let name: String = s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && s[name.len()..].starts_with(':') {
        format!("({name}){}", &s[name.len()..])
    } else {
        s.to_string()
    }
}

#[derive(Clone, Debug)]
struct Var {
    name: String,
    t: T,
    bound: Option<u64>,
    assigned: bool,
    readonly: bool,
    /// A loop's own counter: nothing else writes it
    kept: bool,
}

#[derive(Clone, Debug)]
struct Def {
    name: String,
    /// Its value where it has a literal type
    lit: Option<Lit>,
    /// Its type and value where it has a type
    typed: Option<(T, Option<i128>)>,
}

#[derive(Clone, Debug)]
struct Func {
    name: String,
    params: Vec<(T, Option<u64>)>,
    ret: T,
    inline: bool,
}

/// The mistake a program is given.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault {
    WrongType,
    OutOfRange,
    ZeroDivisor,
    Undeclared,
    NoReturn,
    Unassigned,
    Duplicate,
    BadJump,
    ArgCount,
    Readonly,
    ShiftCount,
    BadCast,
    NonBool,
    Unknown,
    DeferLeaves,
    BadBound,
    InlineSelf,
    LateCapture,
    NoElse,
    Mixed,
    // Of values in registers
    BadField,
    BadIndex,
    Arity,
    PartFirst,
    ValueOp,
    Pattern,
    // Of enums and brands
    Variant,
    VariantPattern,
    Unbranded,
    BrandOp,
}

const FAULTS: [Fault; 30] = [
    Fault::WrongType,
    Fault::OutOfRange,
    Fault::ZeroDivisor,
    Fault::Undeclared,
    Fault::NoReturn,
    Fault::Unassigned,
    Fault::Duplicate,
    Fault::BadJump,
    Fault::ArgCount,
    Fault::Readonly,
    Fault::ShiftCount,
    Fault::BadCast,
    Fault::NonBool,
    Fault::Unknown,
    Fault::DeferLeaves,
    Fault::BadBound,
    Fault::InlineSelf,
    Fault::LateCapture,
    Fault::NoElse,
    Fault::Mixed,
    Fault::BadField,
    Fault::BadIndex,
    Fault::Arity,
    Fault::PartFirst,
    Fault::ValueOp,
    Fault::Pattern,
    Fault::Variant,
    Fault::VariantPattern,
    Fault::Unbranded,
    Fault::BrandOp,
];

/// Where the body being written is.
#[derive(Clone, Default)]
struct Cx {
    /// Loops around this statement, in this function
    loops: u32,
    /// Loops and dos around it
    leaves: u32,
    /// The names of the loops (true) and dos around it
    labels: Vec<(String, bool)>,
    nested: bool,
    inline: bool,
    /// Blocks around this statement
    depth: u32,
    /// Nothing but constants: a def's or a global's value
    constant: bool,
    /// A def's value: no cast of a float, no builtin but min, max and abs
    def: bool,
}

pub struct Gen<'r> {
    rng: &'r mut Rng,
    names: u32,
    defs: Vec<Def>,
    globals: Vec<Var>,
    funcs: Vec<Func>,
    /// How many of `funcs` the body being written may call
    callable: usize,
    vars: Vec<Var>,
    nested: Vec<Func>,
    /// Names used before their `let`, which a later statement declares
    pending: Vec<(String, T)>,
    fault: Option<Fault>,
    fault_in: u32,
    cx: Cx,
    ret: T,
    indent: usize,
    /// Whether the program has values of several registers
    values: bool,
    /// Whether it has integers wider than 64 bits
    wide: bool,
    /// The types the module declares by name
    types: Vec<(String, V)>,
    /// The enums and brands it declares: none in a program without them
    kinds: Vec<Kind>,
    /// The variables of several registers in scope, and the globals
    held: Vec<Held>,
    held_globals: Vec<Held>,
    vfuncs: Vec<VFunc>,
    /// How many of `vfuncs` the body being written may call
    vcallable: usize,
    vnested: Vec<VFunc>,
    /// What the body being written gives back, where that is several registers
    vret: Option<V>,
    /// Calls being written whose arguments this one is among
    in_calls: u32,
    /// Elements of an array and branches of an `if` being written: values
    /// that agree with the ones beside them before any place gives a type
    beside: u32,
}

pub fn program(rng: &mut Rng) -> String {
    let values = rng.chance(60);
    let wide = rng.chance(25);
    let fault = if rng.chance(33) { Some(*rng.pick(&FAULTS)) } else { None };
    let fault_in = rng.below(5) as u32;
    let mut gen = Gen {
        rng,
        names: 0,
        defs: Vec::new(),
        globals: Vec::new(),
        funcs: Vec::new(),
        callable: 0,
        vars: Vec::new(),
        nested: Vec::new(),
        pending: Vec::new(),
        fault,
        fault_in,
        cx: Cx::default(),
        ret: T::Unit,
        indent: 0,
        values,
        wide,
        types: Vec::new(),
        kinds: Vec::new(),
        held: Vec::new(),
        held_globals: Vec::new(),
        vfuncs: Vec::new(),
        vcallable: 0,
        vnested: Vec::new(),
        vret: None,
        in_calls: 0,
        beside: 0,
    };
    gen.module()
}

fn int_text(rng: &mut Rng, v: i128) -> String {
    if v < 0 {
        return format!("{v}");
    }
    match rng.below(12) {
        0 => format!("0x{v:x}"),
        1 => format!("0x{v:X}"),
        2 if v < 256 => format!("0b{v:b}"),
        3 if (48..=57).contains(&v) || (97..=122).contains(&v) => format!("'{}'", v as u8 as char),
        _ => format!("{v}"),
    }
}

fn float_text(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1.0e15 {
        format!("{v:.1}")
    } else {
        let s = format!("{v}");
        if s.contains('e') {
            // (a float is digits, a point, digits)
            let (mantissa, exponent) = s.split_once('e').unwrap();
            let mantissa = if mantissa.contains('.') { mantissa.to_string() } else { format!("{mantissa}.0") };
            format!("{mantissa}e{exponent}")
        } else {
            s
        }
    }
}

/// An operation on two integers, exact; none where it has no value.
fn int_op(op: &str, x: i128, y: i128) -> Option<i128> {
    match op {
        "+" => x.checked_add(y),
        "-" => x.checked_sub(y),
        "*" => x.checked_mul(y),
        "/" => (y != 0).then(|| x.checked_div(y)).flatten(),
        "%" => (y != 0).then(|| x.checked_rem(y)).flatten(),
        "&" => Some(x & y),
        "|" => Some(x | y),
        "^" => Some(x ^ y),
        "<<" => (0..=100).contains(&y).then(|| x.checked_mul(1i128 << y)).flatten(),
        ">>" => (0..=100).contains(&y).then(|| x >> y),
        _ => None,
    }
}

fn exact_f32(v: f64) -> bool {
    v.is_finite() && (v as f32) as f64 == v
}

impl Gen<'_> {
    // ------------------------------------------------------------------ names

    fn name(&mut self, prefix: &str) -> String {
        self.names += 1;
        // (f32 and i8 are types, and no name of anything else)
        if matches!(self.names, 8 | 16 | 32 | 64) {
            self.names += 1;
        }
        format!("{prefix}{}", self.names)
    }

    /// Whether the program's mistake is made here.
    fn fault(&mut self, kind: Fault) -> bool {
        if self.fault != Some(kind) {
            return false;
        }
        if self.fault_in > 0 {
            self.fault_in -= 1;
            return false;
        }
        // (now and then the same mistake twice)
        if self.rng.chance(75) {
            self.fault = None;
        } else {
            self.fault_in = self.rng.below(4) as u32;
        }
        true
    }

    /// Now and then an integer wider than 64 bits, where the program has such.
    fn wide_type(&mut self) -> Option<T> {
        (self.wide && self.rng.chance(35)).then(|| [T::U128, T::U256, T::U512][self.rng.weighted(&[6, 3, 1])])
    }

    fn any_type(&mut self) -> T {
        if let Some(wide) = self.wide_type() {
            return wide;
        }
        const TYPES: [T; 11] = [T::U32, T::I32, T::U8, T::I8, T::U16, T::I16, T::U64, T::I64, T::F64, T::F32, T::Bool];
        TYPES[self.rng.weighted(&[28, 18, 8, 5, 5, 4, 7, 7, 8, 6, 8])]
    }

    fn int_type(&mut self) -> T {
        match self.wide_type() {
            Some(wide) => wide,
            None => self.plain_int_type(),
        }
    }

    /// An integer of 64 bits at most: what a float is made of, and what has
    /// its bits counted.
    fn plain_int_type(&mut self) -> T {
        const TYPES: [T; 8] = [T::U32, T::I32, T::U8, T::I8, T::U16, T::I16, T::U64, T::I64];
        TYPES[self.rng.weighted(&[30, 20, 10, 6, 6, 5, 9, 9])]
    }

    /// A number of the range that is worth trying: an end, a power of two, a small one.
    fn interesting(&mut self, lo: i128, hi: i128) -> i128 {
        const EDGES: [i128; 41] = [
            0,
            1,
            2,
            3,
            7,
            8,
            31,
            32,
            33,
            63,
            64,
            100,
            127,
            128,
            255,
            256,
            1000,
            32767,
            32768,
            65535,
            65536,
            2147483647,
            2147483648,
            4294967295,
            4294967296,
            9223372036854775807,
            // (past a limb of a wide integer)
            18446744073709551615,
            18446744073709551616,
            18446744073709551617,
            1 << 65,
            1 << 100,
            i128::MAX - 1,
            i128::MAX,
            -1,
            -2,
            -127,
            -128,
            -129,
            -32768,
            -2147483648,
            -9223372036854775808,
        ];
        let small = self.rng.range(0, 12) as i128;
        let pick = match self.rng.below(10) {
            0..=4 => small,
            5 => -small,
            6 => lo,
            7 => hi,
            _ => *self.rng.pick(&EDGES),
        };
        if lo <= pick && pick <= hi {
            pick
        } else if lo <= small && small <= hi {
            small
        } else {
            lo
        }
    }

    // ------------------------------------------------------------ expressions

    /// An integer literal expression: each of its values, and each step that
    /// computes them, is in `lo..=hi`.
    fn lit_int(&mut self, lo: i128, hi: i128, d: u32) -> Ex {
        let leaf = |gen: &mut Gen| {
            let v = gen.interesting(lo, hi);
            let s = int_text(gen.rng, v);
            Ex { s, prec: if v < 0 { P_PREFIX } else { P_ATOM }, lit: Some(Lit::I(vec![v])), k: None, konst: false }
        };
        if d == 0 {
            return leaf(self);
        }
        let inside = |values: &[i128]| values.iter().all(|v| lo <= *v && *v <= hi);
        match self.rng.below(12) {
            0..=3 => {
                let mut op = *self.rng.pick(&["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>"]);
                // (the TypeScript compiler refuses it of a literal too that a
                // wide integer is made of, #1037)
                if hi == i128::MAX && matches!(op, "/" | "%") {
                    op = "+";
                }
                let a = self.lit_int(lo, hi, d - 1);
                let b = if op == "<<" || op == ">>" { self.lit_int(0, 12, 0) } else { self.lit_int(lo, hi, d - 1) };
                match self.binary(op, &a, &b, (lo, hi)) {
                    Some(e) => e,
                    None => a,
                }
            }
            4 => {
                // A def that names a literal
                let fitting: Vec<Def> =
                    self.defs.iter().filter(|def| matches!(&def.lit, Some(Lit::I(values)) if inside(values))).cloned().collect();
                match fitting.is_empty() {
                    true => leaf(self),
                    false => {
                        let def = self.rng.pick(&fitting).clone();
                        Ex { s: def.name, prec: P_ATOM, lit: def.lit, k: None, konst: false }
                    }
                }
            }
            5 => {
                let a = self.lit_int(lo, hi, d - 1);
                let Some(Lit::I(values)) = &a.lit else { return a };
                let (op, out): (&str, Vec<i128>) = if self.rng.chance(60) {
                    ("-", values.iter().map(|v| -v).collect())
                } else {
                    ("~", values.iter().map(|v| -v - 1).collect())
                };
                if !inside(&out) {
                    return a;
                }
                // (a minus before a number is the number's own: the operand is in parentheses)
                Ex { s: format!("{op}{}", paren(&a.s)), prec: P_PREFIX, lit: Some(Lit::I(out)), k: None, konst: false }
            }
            6 | 7 if !self.cx.constant => {
                // The literals of two branches are one literal type
                let c = self.exact(T::Bool, d - 1);
                let a = self.lit_int(lo, hi, d - 1);
                let b = self.lit_int(lo, hi, d - 1);
                let (Some(Lit::I(x)), Some(Lit::I(y))) = (&a.lit, &b.lit) else { return a };
                let mut values = x.clone();
                for v in y {
                    if !values.contains(v) {
                        values.push(*v);
                    }
                }
                if values.len() > 4 {
                    return a;
                }
                Ex {
                    s: format!("if {} {{ {} }} else {{ {} }}", c.s, a.s, b.s),
                    prec: P_PREFIX,
                    lit: Some(Lit::I(values)),
                    k: None,
                    konst: false,
                }
            }
            8 => {
                let name = *self.rng.pick(&["min", "max", "abs"]);
                let a = self.lit_int(lo, hi, d - 1);
                let Some(Lit::I(x)) = &a.lit else { return a };
                if name == "abs" {
                    let out: Vec<i128> = x.iter().map(|v| v.abs()).collect();
                    if !inside(&out) {
                        return a;
                    }
                    return Ex { s: format!("abs({})", guard(&a.s)), prec: P_ATOM, lit: Some(Lit::I(out)), k: None, konst: false };
                }
                let b = self.lit_int(lo, hi, d - 1);
                let Some(Lit::I(y)) = &b.lit else { return a };
                let mut out = Vec::new();
                for v in x {
                    for w in y {
                        let r = if name == "min" { *v.min(w) } else { *v.max(w) };
                        if !out.contains(&r) {
                            out.push(r);
                        }
                    }
                }
                Ex { s: format!("{name}({}, {})", guard(&a.s), guard(&b.s)), prec: P_ATOM, lit: Some(Lit::I(out)), k: None, konst: false }
            }
            9 => {
                let a = self.lit_int(lo, hi, d - 1);
                Ex { s: paren(&a.s), prec: P_ATOM, ..a }
            }
            _ => leaf(self),
        }
    }

    /// A float literal expression. For an `f32` each value computed is one
    /// an `f32` holds exactly.
    fn lit_float(&mut self, single: bool, d: u32) -> Ex {
        let leaf = |gen: &mut Gen| {
            const VALUES: [f64; 16] = [0.5, 1.0, 1.5, 2.0, 2.5, 0.25, 3.0, 4.0, 10.0, 100.0, 0.125, 16777216.0, 0.1, 1.0e10, 7.75, 1024.0];
            let mut v = *gen.rng.pick(&VALUES);
            if gen.rng.chance(20) {
                v = -v;
            }
            Ex { s: float_text(v), prec: if v < 0.0 { P_PREFIX } else { P_ATOM }, lit: Some(Lit::F(vec![v])), k: None, konst: false }
        };
        if d == 0 {
            return leaf(self);
        }
        let fine = |values: &[f64]| values.iter().all(|v| v.is_finite() && (!single || exact_f32(*v)));
        match self.rng.below(10) {
            0..=2 => {
                let op = *self.rng.pick(&["+", "-", "*", "/"]);
                let a = self.lit_float(single, d - 1);
                let b = self.lit_float(single, d - 1);
                let (Some(Lit::F(x)), Some(Lit::F(y))) = (&a.lit, &b.lit) else { return a };
                // (a leaf rounds once where it takes its type; what is computed of leaves has to be exact there)
                if !fine(x) || !fine(y) {
                    return a;
                }
                let mut out = Vec::new();
                for v in x {
                    for w in y {
                        let r = match op {
                            "+" => v + w,
                            "-" => v - w,
                            "*" => v * w,
                            _ => {
                                if *w == 0.0 {
                                    return a;
                                }
                                v / w
                            }
                        };
                        if !out.contains(&r) {
                            out.push(r);
                        }
                    }
                }
                if !fine(&out) || out.len() > 4 {
                    return a;
                }
                let prec = if op == "+" || op == "-" { P_ADD } else { P_MUL };
                Ex { s: format!("{} {op} {}", a.at(prec), b.at(prec + 1)), prec, lit: Some(Lit::F(out)), k: None, konst: false }
            }
            3 => {
                let fitting: Vec<Def> =
                    self.defs.iter().filter(|def| matches!(&def.lit, Some(Lit::F(values)) if fine(values))).cloned().collect();
                match fitting.is_empty() {
                    true => leaf(self),
                    false => {
                        let def = self.rng.pick(&fitting).clone();
                        Ex { s: def.name, prec: P_ATOM, lit: def.lit, k: None, konst: false }
                    }
                }
            }
            4 if !self.cx.constant => {
                let c = self.exact(T::Bool, d - 1);
                let a = self.lit_float(single, d - 1);
                let b = self.lit_float(single, d - 1);
                let (Some(Lit::F(x)), Some(Lit::F(y))) = (&a.lit, &b.lit) else { return a };
                let mut values = x.clone();
                for v in y {
                    if !values.contains(v) {
                        values.push(*v);
                    }
                }
                Ex {
                    s: format!("if {} {{ {} }} else {{ {} }}", c.s, a.s, b.s),
                    prec: P_PREFIX,
                    lit: Some(Lit::F(values)),
                    k: None,
                    konst: false,
                }
            }
            5 => {
                let name = *self.rng.pick(&["min", "max", "abs"]);
                let a = self.lit_float(single, d - 1);
                let Some(Lit::F(x)) = &a.lit else { return a };
                if name == "abs" {
                    let out: Vec<f64> = x.iter().map(|v| v.abs()).collect();
                    return Ex { s: format!("abs({})", a.s), prec: P_ATOM, lit: Some(Lit::F(out)), k: None, konst: false };
                }
                let b = self.lit_float(single, d - 1);
                let Some(Lit::F(y)) = &b.lit else { return a };
                let mut out = Vec::new();
                for v in x {
                    for w in y {
                        let r = if name == "min" { v.min(*w) } else { v.max(*w) };
                        if !out.contains(&r) {
                            out.push(r);
                        }
                    }
                }
                Ex { s: format!("{name}({}, {})", a.s, b.s), prec: P_ATOM, lit: Some(Lit::F(out)), k: None, konst: false }
            }
            6 => {
                let a = self.lit_float(single, d - 1);
                let Some(Lit::F(x)) = &a.lit else { return a };
                let out: Vec<f64> = x.iter().map(|v| -v).collect();
                Ex { s: format!("-{}", paren(&a.s)), prec: P_PREFIX, lit: Some(Lit::F(out)), k: None, konst: false }
            }
            _ => leaf(self),
        }
    }

    /// `a op b` of integers, where both may be written so: a constant does
    /// not wrap, and a divisor or a count that is a constant is a right one.
    /// `range` is what a literal result has to fit.
    fn binary(&mut self, op: &str, a: &Ex, b: &Ex, range: (i128, i128)) -> Option<Ex> {
        let prec = match op {
            "+" | "-" => P_ADD,
            "*" | "/" | "%" => P_MUL,
            "&" => P_BAND,
            "|" => P_BOR,
            "^" => P_XOR,
            _ => P_SHIFT,
        };
        let s = format!("{} {op} {}", a.at(prec), b.at(prec + 1));
        let both_literal = a.lit.is_some() && b.lit.is_some();
        if a.is_const() && b.is_const() {
            let (x, y) = (a.ints()?, b.ints()?);
            let mut out = Vec::new();
            for v in &x {
                for w in &y {
                    let r = int_op(op, *v, *w)?;
                    if r < range.0 || r > range.1 {
                        return None;
                    }
                    if !out.contains(&r) {
                        out.push(r);
                    }
                }
            }
            if out.len() > 4 {
                return None;
            }
            return Some(if both_literal {
                Ex { s, prec, lit: Some(Lit::I(out)), k: None, konst: false }
            } else if out.len() == 1 {
                Ex { s, prec, lit: None, k: Some(out[0]), konst: false }
            } else {
                Ex { s, prec, lit: None, k: None, konst: true }
            });
        }
        if matches!(op, "/" | "%") {
            // (a divisor of a literal type excludes zero; one of a type traps where it runs)
            if let Some(values) = b.ints() {
                if values.contains(&0) {
                    return None;
                }
            } else if b.is_const() {
                return None;
            }
        }
        Some(Ex::of(s, prec))
    }

    /// A value given to a place of type `t`: of that type, of one that
    /// widens to it, or a literal that fits it.
    fn fits(&mut self, t: T, d: u32) -> Ex {
        if self.fault(Fault::WrongType) {
            let wrong = loop {
                let other = self.any_type();
                if !other.widens(t) {
                    break other;
                }
            };
            return if self.rng.chance(50) { self.exact(wrong, d.min(1)) } else { self.literal(wrong, 0) };
        }
        if self.fault(Fault::OutOfRange) && t != T::Bool && t != T::F64 {
            if t == T::F32 {
                return Ex::atom(*self.rng.pick(&["1.0e40", "16777217.0", "0.1 + 0.2", "3.5e38"]));
            }
            if t.wide() {
                let past = format!("0x1{}", "0".repeat(t.bits() as usize / 4));
                return Ex::atom(if self.rng.chance(50) { "(-1)".to_string() } else { past });
            }
            let (lo, hi) = t.range();
            let v = *self.rng.pick(&[hi + 1, lo - 1, hi + 2, hi * 2 + 1, lo - 300]);
            return Ex::of(format!("{v}"), if v < 0 { P_PREFIX } else { P_ATOM });
        }
        if self.fault(Fault::Mixed) && t != T::Bool {
            // (an integer where a float is wanted, and the other way)
            return if t.is_float() { self.lit_int(-100, 100, 0) } else { self.lit_float(false, 0) };
        }
        if t == T::Bool || t == T::Unit {
            return self.exact(t, d);
        }
        match self.rng.below(100) {
            0..=54 => self.exact(t, d),
            55..=84 => self.literal(t, d.min(2)),
            _ => {
                // A ranged variable is a value of every type that holds its range
                let ranged: Vec<Var> = self
                    .vars
                    .iter()
                    .filter(|v| v.assigned && t.is_int())
                    .filter(|v| v.bound.is_some_and(|b| (b as i128 - 1) <= t.range().1) || (v.bound.is_some() && v.t.widens(t)))
                    .cloned()
                    .collect();
                if !ranged.is_empty() && !self.cx.constant && self.rng.chance(50) {
                    return Ex::atom(self.rng.pick(&ranged).name.clone());
                }
                let narrower = t.narrower();
                if narrower.is_empty() {
                    self.exact(t, d)
                } else {
                    let from = *self.rng.pick(&narrower);
                    let x = self.exact(from, d);
                    // (a float constant is widened with `to`, which both compilers
                    // compute: the TypeScript one leaves any other widening to run)
                    if t == T::F64 && x.is_const() {
                        return Ex { s: format!("{} to f64", x.at(P_ATOM)), prec: P_CAST, lit: None, k: None, konst: true };
                    }
                    x
                }
            }
        }
    }

    /// A literal expression that fits `t`.
    fn literal(&mut self, t: T, d: u32) -> Ex {
        match t {
            T::Bool => Ex::atom(if self.rng.chance(50) { "true" } else { "false" }),
            T::Unit => Ex::atom("()"),
            T::F32 => self.lit_float(true, d),
            T::F64 => self.lit_float(false, d),
            _ => {
                let (lo, hi) = t.range();
                self.lit_int(lo, hi, d)
            }
        }
    }

    /// A name of type `t`, or a literal with the type written on it.
    fn leaf(&mut self, t: T) -> Ex {
        if self.fault(Fault::Unknown) {
            return Ex::atom(*self.rng.pick(&["nope", "v0", "f", "g9", "undefined"]));
        }
        if self.fault(Fault::Undeclared) && !self.cx.constant {
            let name = self.name("v");
            self.pending.push((name.clone(), t));
            return Ex::atom(name);
        }
        if self.values && self.rng.chance(if self.cx.constant { 6 } else { 30 }) {
            if let Some(part) = self.held_leaf(t) {
                return part;
            }
        }
        let mut names: Vec<Ex> = Vec::new();
        if !self.cx.constant {
            names.extend(self.vars.iter().filter(|v| v.t == t && v.bound.is_none() && v.assigned).map(|v| Ex::atom(v.name.clone())));
            names.extend(self.globals.iter().filter(|v| v.t == t).map(|v| Ex::atom(v.name.clone())));
            if self.fault(Fault::Unassigned) {
                if let Some(v) = self.vars.iter().find(|v| !v.assigned) {
                    return Ex::atom(v.name.clone());
                }
            }
        }
        for def in &self.defs {
            if let Some((ty, k)) = def.typed {
                if ty == t {
                    names.push(Ex { s: def.name.clone(), prec: P_ATOM, lit: None, k, konst: k.is_none() });
                }
            }
        }
        if !names.is_empty() && self.rng.chance(if self.cx.constant { 40 } else { 80 }) {
            return self.rng.pick(&names).clone();
        }
        match t {
            T::Bool => Ex::atom(if self.rng.chance(50) { "true" } else { "false" }),
            T::Unit => Ex::atom("()"),
            T::F32 | T::F64 => {
                let value = self.lit_float(t == T::F32, 0);
                Ex { s: format!("{}:{}", value.s, t.name()), prec: P_CAST, lit: None, k: None, konst: true }
            }
            _ if t.wide() && self.rng.chance(20) => {
                // (one with something in each limb)
                let digits: String = (0..t.bits() / 4).map(|i| char::from(b"f0137c8e"[(self.rng.below(5) + i as usize / 9) % 8])).collect();
                Ex { s: format!("0x{digits}:{}", t.name()), prec: P_CAST, lit: None, k: None, konst: true }
            }
            _ => {
                let (lo, hi) = t.range();
                let value = self.lit_int(lo, hi, 0);
                let k = value.ints().map(|v| v[0]);
                Ex { s: format!("{}:{}", value.s, t.name()), prec: P_CAST, lit: None, k, konst: false }
            }
        }
    }

    /// An expression of the concrete type `t`.
    fn exact(&mut self, t: T, d: u32) -> Ex {
        if d == 0 || t == T::Unit {
            return self.leaf(t);
        }
        if !self.kinds.is_empty() && self.rng.chance(5) {
            if let Some(found) = self.kind_scalar(t, d) {
                return found;
            }
        }
        match t {
            T::Bool => self.exact_bool(d),
            T::F32 | T::F64 => self.exact_float(t, d),
            _ => self.exact_int(t, d),
        }
    }

    fn exact_int(&mut self, t: T, d: u32) -> Ex {
        let constant = self.cx.constant;
        let pick = self.rng.weighted(&[18, 30, 8, 9, 6, 11, if constant { 0 } else { 7 }, if constant { 0 } else { 12 }, 7, 2]);
        match pick {
            0 => self.leaf(t),
            1 | 2 => {
                let mut op =
                    if pick == 1 { *self.rng.pick(&["+", "+", "-", "*", "*", "/", "%"]) } else { *self.rng.pick(&["&", "|", "^"]) };
                let x = self.exact(t, d - 1);
                // (there is no division of them yet: only by mistake)
                if t.wide() && matches!(op, "/" | "%") && !self.fault(Fault::ZeroDivisor) {
                    op = "-";
                }
                let mut y = self.fits(t, d - 1);
                if matches!(op, "/" | "%") {
                    if self.fault(Fault::ZeroDivisor) {
                        y = Ex { s: "0".into(), prec: P_ATOM, lit: None, k: None, konst: false };
                        return Ex::of(format!("{} {op} {}", x.at(P_MUL), y.s), P_MUL);
                    }
                    if !y.is_const() && self.rng.chance(70) {
                        // (most divisors are no zero: a trap ends what a test can tell)
                        y = Ex::of(format!("{} | 1", y.at(P_BOR)), P_BOR);
                    }
                }
                // (of two constants it is one, which the TypeScript compiler
                // computes where the program runs: most are left out, so that
                // most modules are compared)
                if t.wide() && !self.cx.constant && x.is_const() && y.is_const() && self.rng.chance(90) {
                    return x;
                }
                let (l, r) = if self.rng.chance(30) && !matches!(op, "/" | "%") { (y, x.clone()) } else { (x.clone(), y) };
                self.binary(op, &l, &r, t.range()).unwrap_or(x)
            }
            3 => self.shift(t, d),
            4 => {
                let x = self.exact(t, d - 1);
                let op = if self.rng.chance(50) { "-" } else { "~" };
                let (lo, hi) = t.range();
                if t.wide() && x.is_const() {
                    return x;
                }
                let k = match (op, x.k) {
                    ("-", Some(k)) if -k < lo || -k > hi => return x,
                    ("-", Some(k)) => Some(-k),
                    ("~", Some(k)) => Some(if t.signed() { -k - 1 } else { hi - k }),
                    _ => None,
                };
                if x.konst {
                    return x;
                }
                Ex { s: format!("{op}{}", x.at(P_ATOM)), prec: P_PREFIX, lit: None, k, konst: false }
            }
            5 => self.cast_to(t, d),
            6 => self.if_value(t, d),
            7 => self.call(t, d).unwrap_or_else(|| self.leaf(t)),
            8 => self.builtin_int(t, d),
            _ => {
                let x = self.exact(t, d - 1);
                Ex { s: paren(&x.s), prec: P_ATOM, ..x }
            }
        }
    }

    fn shift(&mut self, t: T, d: u32) -> Ex {
        let x = self.exact(t, d - 1);
        let rotation = self.rng.chance(20) && !self.cx.constant;
        let op = if rotation { *self.rng.pick(&["<<<", ">>>"]) } else { *self.rng.pick(&["<<", ">>"]) };
        let bits = t.bits() as i128;
        if self.fault(Fault::ShiftCount) {
            let count = *self.rng.pick(&[bits, bits + 1, -1, 64, 1000]);
            return Ex::of(
                format!("{} {op} {}", x.at(P_SHIFT), if count < 0 { format!("({count})") } else { format!("{count}") }),
                P_SHIFT,
            );
        }
        // The count is any integer; a constant one is below the width
        let count = if self.rng.chance(65) || self.cx.constant {
            let c = self.lit_int(0, bits - 1, 0);
            if self.rng.chance(15) {
                let ty = self.int_type();
                let fits = c.ints().is_some_and(|v| v[0] <= ty.range().1);
                if fits {
                    Ex { s: format!("{}:{}", c.s, ty.name()), prec: P_CAST, lit: None, k: c.ints().map(|v| v[0]), konst: false }
                } else {
                    c
                }
            } else {
                c
            }
        } else {
            let ty = self.int_type();
            self.exact(ty, d - 1)
        };
        if let Some(values) = count.ints() {
            if values.iter().any(|v| *v < 0 || *v >= bits) {
                return x;
            }
        } else if count.is_const() {
            return x;
        }
        let s = format!("{} {op} {}", x.at(P_SHIFT), count.at(P_SHIFT + 1));
        if rotation {
            return Ex::of(s, P_SHIFT);
        }
        let (lo, hi) = t.range();
        if t.wide() && !self.cx.constant && x.is_const() && count.is_const() && self.rng.chance(90) {
            return x;
        }
        let k = match (x.k, count.ints()) {
            (Some(k), Some(c)) => {
                let r = match op {
                    "<<" => k.checked_mul(if c[0] < 127 { 1i128 << c[0] } else { i128::MAX }),
                    _ => Some(k >> c[0].min(127)),
                };
                match r {
                    Some(r) if lo <= r && r <= hi => Some(r),
                    _ => return x,
                }
            }
            _ => None,
        };
        if x.konst && count.is_const() {
            return x;
        }
        Ex { s, prec: P_SHIFT, lit: None, k, konst: false }
    }

    /// A conversion to `t` of a value of another type (2.10).
    fn cast_to(&mut self, t: T, d: u32) -> Ex {
        if self.fault(Fault::BadCast) {
            let (from, how) = match self.rng.below(5) {
                0 => (T::F64, "as"),
                1 if t.bits() <= 32 => (T::I64, "as"),
                1 | 3 if t.wide() => (T::F64, "to"),
                1 | 3 if t.is_float() && self.wide => (T::U128, "to"),
                2 => (T::F32, "asbits"),
                3 if t.bits() < 32 => (T::F64, "within"),
                _ => (T::Bool, "within"),
            };
            let x = self.exact(from, d - 1);
            return Ex::of(format!("{} {how} {}", x.at(P_ATOM), t.name()), P_CAST);
        }
        if t.is_float() {
            // From an integer or a bool with `to`, from the other float, from bits
            let how = self.rng.below(10);
            return match how {
                0..=4 => {
                    let from = if self.rng.chance(10) { T::Bool } else { self.plain_int_type() };
                    let x = if self.rng.chance(20) && from != T::Bool { self.literal(T::I32, 1) } else { self.exact(from, d - 1) };
                    Ex { s: format!("{} to {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k: None, konst: x.is_const() }
                }
                5..=7 if !self.cx.def => {
                    let other = if t == T::F32 { T::F64 } else { T::F32 };
                    let x = self.exact(other, d - 1);
                    // (an f32 widens: `as`, `to` or its type written; an f64 is cut with `to`)
                    let word = if t == T::F64 && !x.is_const() { *self.rng.pick(&[" as ", " to "]) } else { " to " };
                    Ex { s: format!("{}{word}{}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k: None, konst: x.is_const() }
                }
                8 if !self.cx.def => {
                    let from = match (t, self.rng.chance(50)) {
                        (T::F32, true) => T::I32,
                        (T::F32, false) => T::U32,
                        (_, true) => T::I64,
                        (_, false) => T::U64,
                    };
                    let x = self.exact(from, d - 1);
                    Ex { s: format!("{} asbits {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k: None, konst: x.is_const() }
                }
                _ => {
                    let x = self.lit_float(t == T::F32, 1);
                    Ex { s: format!("{}:{}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k: None, konst: true }
                }
            };
        }
        let (lo, hi) = t.range();
        // (none for what is too large to be followed here)
        let wrap = |v: i128| {
            if t.wide() {
                return (v >= 0).then_some(v);
            }
            let m = 1i128 << t.bits();
            let r = v.rem_euclid(m);
            Some(if t.signed() && r > hi { r - m } else { r })
        };
        match self.rng.below(12) {
            // `as`: between integers, but from 64 bits to fewer
            0..=4 => {
                let from = loop {
                    let from = if self.rng.chance(8) { T::Bool } else { self.int_type() };
                    if from == T::Bool || !(from.bits() >= 64 && t.bits() < from.bits()) {
                        break from;
                    }
                };
                let how = if self.rng.chance(70) { "as" } else { "to" };
                if from != T::Bool && self.rng.chance(25) {
                    // (a literal takes its default first, and is then cut to the type)
                    let x = self.lit_int(-2147483648, 2147483647, 1);
                    let k = x.ints().filter(|v| v.len() == 1).and_then(|v| wrap(v[0]));
                    return Ex { s: format!("{} {how} {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k, konst: k.is_none() };
                }
                let x = self.exact(from, d - 1);
                let k = x.k.and_then(wrap);
                Ex { s: format!("{} {how} {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k, konst: x.is_const() && k.is_none() }
            }
            // `to`: from any number
            5 | 6 => {
                let from = self.any_type();
                let x = self.exact(from, d - 1);
                if from.is_float() && (self.cx.def || t.wide()) {
                    return self.leaf(t);
                }
                let k = if from.is_int() { x.k.and_then(wrap) } else { None };
                let konst = x.is_const() && k.is_none() && from.is_int();
                Ex { s: format!("{} to {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k, konst }
            }
            // A float literal, cut when the program is compiled
            7 if !t.wide() => {
                let x = self.lit_float(false, 1);
                let Some(Lit::F(values)) = &x.lit else { return x };
                let cut: Vec<i128> = values.iter().map(|v| v.trunc() as i128).collect();
                if cut.iter().any(|v| *v < lo || *v > hi) || values.iter().any(|v| v.abs() > 1.0e15) {
                    return self.leaf(t);
                }
                let k = (cut.len() == 1).then(|| cut[0]);
                Ex { s: format!("{} to {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k, konst: k.is_none() }
            }
            8 if matches!(t, T::I32 | T::U32 | T::I64 | T::U64) && !self.cx.def => {
                let from = if self.rng.chance(50) { T::F32 } else { T::F64 };
                let x = self.exact(from, d - 1);
                Ex { s: format!("{} within {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k: None, konst: false }
            }
            9 if matches!(t, T::I32 | T::U32 | T::I64 | T::U64) && !self.cx.def => {
                let from = if t.bits() == 32 { T::F32 } else { T::F64 };
                let x = self.exact(from, d - 1);
                Ex { s: format!("{} asbits {}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k: None, konst: x.is_const() }
            }
            // The type written on a value that widens to it, or on a literal
            _ => {
                let narrower = t.narrower();
                if narrower.is_empty() || self.rng.chance(40) {
                    let x = self.lit_int(lo, hi, 1);
                    let k = x.ints().filter(|v| v.len() == 1).map(|v| v[0]);
                    return Ex { s: format!("{}:{}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k, konst: k.is_none() };
                }
                let from = *self.rng.pick(&narrower);
                let x = self.exact(from, d - 1);
                let how = *self.rng.pick(&[":", ":", " as ", " to "]);
                Ex { s: format!("{}{how}{}", x.at(P_ATOM), t.name()), prec: P_CAST, lit: None, k: x.k, konst: x.konst }
            }
        }
    }

    /// `if c { a } else { b }` of type `t`, also with an `elif`.
    fn if_value(&mut self, t: T, d: u32) -> Ex {
        let c = self.cond(d - 1);
        let a = self.exact(t, d - 1);
        let b = self.fits(t, d - 1);
        let (a, b) = if self.rng.chance(30) { (b, a) } else { (a, b) };
        if self.fault(Fault::NoElse) {
            return Ex::of(format!("if {} {{ {} }}", c.s, a.s), P_PREFIX);
        }
        if self.rng.chance(20) {
            let c2 = self.cond(d - 1);
            let m = self.fits(t, d - 1);
            return Ex::of(format!("if {} {{ {} }} elif {} {{ {} }} else {{ {} }}", c.s, a.s, c2.s, m.s, b.s), P_PREFIX);
        }
        Ex::of(format!("if {} {{ {} }} else {{ {} }}", c.s, a.s, b.s), P_PREFIX)
    }

    fn cond(&mut self, d: u32) -> Ex {
        if self.fault(Fault::NonBool) {
            let t = self.int_type();
            return self.exact(t, d.min(1));
        }
        self.exact(T::Bool, d)
    }

    /// The arguments of a call, each given to its parameter.
    fn args(&mut self, params: &[(T, Option<u64>)], d: u32) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (t, bound) in params {
            let arg = match bound {
                Some(bound) => {
                    let ranged: Vec<String> = self
                        .vars
                        .iter()
                        .filter(|v| v.assigned && v.bound.is_some_and(|b| b <= *bound) && v.t.widens(*t))
                        .map(|v| v.name.clone())
                        .collect();
                    if !ranged.is_empty() && self.rng.chance(50) {
                        Ex::atom(self.rng.pick(&ranged).clone())
                    } else {
                        self.lit_int(0, (*bound as i128 - 1).min(t.range().1), 1)
                    }
                }
                None => self.fits(*t, d),
            };
            out.push(guard(&arg.s));
        }
        if self.fault(Fault::ArgCount) {
            if out.is_empty() || self.rng.chance(50) {
                out.push("1".into());
            } else {
                out.pop();
            }
        }
        out
    }

    /// A call of a function that gives a `t`, where one can be called.
    fn call(&mut self, t: T, d: u32) -> Option<Ex> {
        if self.cx.constant {
            return None;
        }
        if self.fault(Fault::Unknown) {
            let x = self.fits(t, 0);
            return Some(Ex::atom(if self.rng.chance(50) { format!("nope({})", guard(&x.s)) } else { format!("{}.nope()", x.at(P_ATOM)) }));
        }
        // (a function that takes values of several registers and gives a number)
        if self.values && self.rng.chance(30) {
            if let Some(call) = self.value_call(&V::One(t), d) {
                return Some(Ex::atom(call));
            }
        }
        let mut found: Vec<Func> = self.funcs[..self.callable].iter().filter(|f| f.ret == t).cloned().collect();
        found.extend(self.nested.iter().filter(|f| f.ret == t).cloned());
        if found.is_empty() {
            return None;
        }
        let func = self.rng.pick(&found).clone();
        let args = self.args(&func.params, d.saturating_sub(1));
        // `x.f(a)` is `f(x, a)`
        if !args.is_empty() && self.rng.chance(20) {
            let receiver = &args[0];
            let plain = receiver.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
            let receiver = if plain { receiver.clone() } else { format!("({receiver})") };
            return Some(Ex::atom(format!("{receiver}.{}({})", func.name, args[1..].join(", "))));
        }
        Some(Ex::atom(format!("{}({})", func.name, args.join(", "))))
    }

    fn builtin_int(&mut self, t: T, d: u32) -> Ex {
        if t == T::U8 && !self.cx.constant && self.rng.chance(50) {
            let name = *self.rng.pick(&["clz", "ctz", "popcnt"]);
            let of = self.plain_int_type();
            let x = self.exact(of, d - 1);
            return if self.rng.chance(25) {
                Ex::atom(format!("{}.{name}()", x.at(P_ATOM)))
            } else {
                Ex::atom(format!("{name}({})", guard(&x.s)))
            };
        }
        if t == T::U64 && !self.cx.constant && self.rng.chance(40) {
            let a = self.fits(T::U64, d - 1);
            let b = self.fits(T::U64, d - 1);
            return Ex::atom(format!("mul_hi({}, {})", guard(&a.s), guard(&b.s)));
        }
        let name = *self.rng.pick(&["min", "max", "abs"]);
        let x = self.exact(t, d - 1);
        if name == "abs" {
            let (_, hi) = t.range();
            let k = match x.k {
                Some(k) if k.abs() > hi => return x,
                Some(k) => Some(k.abs()),
                None => None,
            };
            if x.konst {
                return x;
            }
            let s = if self.rng.chance(20) { format!("{}.abs()", x.at(P_ATOM)) } else { format!("abs({})", guard(&x.s)) };
            return Ex { s, prec: P_ATOM, lit: None, k, konst: false };
        }
        let y = self.fits(t, d - 1);
        if t.wide() && !self.cx.constant && x.is_const() && y.is_const() && self.rng.chance(90) {
            return x;
        }
        let k = match (x.k, y.ints()) {
            (Some(a), Some(b)) if b.len() == 1 => Some(if name == "min" { a.min(b[0]) } else { a.max(b[0]) }),
            _ => None,
        };
        let konst = k.is_none() && x.is_const() && y.is_const();
        let s = if self.rng.chance(20) {
            format!("{}.{name}({})", x.at(P_ATOM), guard(&y.s))
        } else {
            format!("{name}({}, {})", guard(&x.s), guard(&y.s))
        };
        Ex { s, prec: P_ATOM, lit: None, k, konst }
    }

    fn exact_float(&mut self, t: T, d: u32) -> Ex {
        let constant = self.cx.constant;
        let pick = self.rng.weighted(&[20, 30, 5, 12, if constant { 0 } else { 7 }, if constant { 0 } else { 10 }, 12, 2]);
        match pick {
            0 => self.leaf(t),
            1 => {
                let op = *self.rng.pick(&["+", "-", "*", "/"]);
                let x = self.exact(t, d - 1);
                let mut y = self.fits(t, d - 1);
                if op == "/" {
                    if self.fault(Fault::ZeroDivisor) {
                        y = Ex::atom(*self.rng.pick(&["0.0", "1.0e-60", "(2.0 - 2.0)"]));
                    } else if let Some(Lit::F(values)) = &y.lit {
                        // (a divisor of a literal type is no zero in the type it is computed in)
                        if values.iter().any(|v| *v == 0.0 || (t == T::F32 && (*v as f32) == 0.0)) {
                            return x;
                        }
                    }
                }
                let prec = if op == "+" || op == "-" { P_ADD } else { P_MUL };
                let (l, r) = if self.rng.chance(30) && op != "/" { (y, x) } else { (x, y) };
                let konst = l.is_const() && r.is_const();
                Ex { s: format!("{} {op} {}", l.at(prec), r.at(prec + 1)), prec, lit: None, k: None, konst }
            }
            2 => {
                let x = self.exact(t, d - 1);
                Ex { s: format!("-{}", x.at(P_ATOM)), prec: P_PREFIX, lit: None, k: None, konst: x.is_const() }
            }
            3 => self.cast_to(t, d),
            4 => self.if_value(t, d),
            5 => self.call(t, d).unwrap_or_else(|| self.leaf(t)),
            6 => {
                let def = self.cx.def;
                let names: &[&str] = if def {
                    &["min", "max", "abs"]
                } else {
                    &["sqrt", "ceil", "floor", "trunc", "nearest", "copysign", "abs", "min", "max"]
                };
                let name = *self.rng.pick(names);
                let x = self.exact(t, d - 1);
                let method = self.rng.chance(20);
                if matches!(name, "copysign" | "min" | "max") {
                    let y = self.fits(t, d - 1);
                    let konst = x.is_const() && y.is_const();
                    let s = if method {
                        format!("{}.{name}({})", x.at(P_ATOM), guard(&y.s))
                    } else {
                        format!("{name}({}, {})", guard(&x.s), guard(&y.s))
                    };
                    return Ex { s, prec: P_ATOM, lit: None, k: None, konst };
                }
                let s = if method { format!("{}.{name}()", x.at(P_ATOM)) } else { format!("{name}({})", guard(&x.s)) };
                Ex { s, prec: P_ATOM, lit: None, k: None, konst: x.is_const() }
            }
            _ => {
                let x = self.exact(t, d - 1);
                Ex { s: paren(&x.s), prec: P_ATOM, ..x }
            }
        }
    }

    fn exact_bool(&mut self, d: u32) -> Ex {
        if self.cx.constant {
            return self.leaf(T::Bool);
        }
        match self.rng.weighted(&[10, 46, 18, 8, 4, 4, 8, 2]) {
            0 => self.leaf(T::Bool),
            1 => {
                let t = self.any_type();
                if t == T::Bool {
                    let a = self.exact(T::Bool, d - 1);
                    let b = self.exact(T::Bool, d - 1);
                    let op = *self.rng.pick(&["==", "!="]);
                    return Ex::of(format!("{} {op} {}", a.at(P_CMP + 1), b.at(P_CMP + 1)), P_CMP);
                }
                let op = *self.rng.pick(&["==", "!=", "<", ">", "<=", ">="]);
                let (a, b) = match self.rng.below(10) {
                    // (two literals are compared in their default type)
                    0 => {
                        let of = if t.is_float() { T::F64 } else { T::I32 };
                        (self.literal(of, 1), self.literal(of, 1))
                    }
                    1..=3 => (self.fits(t, d - 1), self.exact(t, d - 1)),
                    _ => (self.exact(t, d - 1), self.fits(t, d - 1)),
                };
                Ex::of(format!("{} {op} {}", a.at(P_CMP + 1), b.at(P_CMP + 1)), P_CMP)
            }
            2 => {
                let a = self.cond(d - 1);
                let b = self.cond(d - 1);
                if self.rng.chance(50) {
                    Ex::of(format!("{} && {}", a.at(P_AND), b.at(P_AND + 1)), P_AND)
                } else {
                    Ex::of(format!("{} || {}", a.at(P_OR), b.at(P_OR + 1)), P_OR)
                }
            }
            3 => {
                let a = self.exact(T::Bool, d - 1);
                Ex::of(format!("!{}", a.at(P_CMP)), P_NOT)
            }
            4 => {
                let a = self.exact(T::Bool, d - 1);
                let b = self.exact(T::Bool, d - 1);
                let (op, prec) = *self.rng.pick(&[("&", P_BAND), ("|", P_BOR), ("^", P_XOR)]);
                Ex::of(format!("{} {op} {}", a.at(prec), b.at(prec + 1)), prec)
            }
            5 => self.if_value(T::Bool, d),
            6 => self.call(T::Bool, d).unwrap_or_else(|| self.leaf(T::Bool)),
            _ => {
                let x = self.exact(T::Bool, d - 1);
                Ex::atom(paren(&x.s))
            }
        }
    }

    // ------------------------------------------------------------- statements

    fn line(&self, text: impl AsRef<str>) -> String {
        format!("{}{}", "  ".repeat(self.indent), text.as_ref())
    }

    fn declare(&mut self, name: &str, t: T, assigned: bool) {
        self.vars.push(Var { name: name.to_string(), t, bound: None, assigned, readonly: false, kept: false });
    }

    /// A name for a new variable: its own, or by mistake one that is taken.
    fn fresh(&mut self) -> String {
        if self.fault(Fault::Duplicate) {
            let mut taken: Vec<String> = self.vars.iter().map(|v| v.name.clone()).collect();
            taken.extend(self.globals.iter().map(|v| v.name.clone()));
            taken.extend(self.defs.iter().map(|d| d.name.clone()));
            taken.extend(self.funcs.iter().map(|f| f.name.clone()));
            taken.extend(self.nested.iter().map(|f| f.name.clone()));
            taken.extend(self.held.iter().chain(&self.held_globals).map(|h| h.name.clone()));
            taken.extend(self.types.iter().map(|(name, _)| name.clone()));
            taken.extend(["max", "u32", "sqrt"].map(String::from));
            return self.rng.pick(&taken).clone();
        }
        self.name("v")
    }

    /// A block's statements, in a scope of their own.
    fn block(&mut self, count: usize, out: &mut Vec<String>) {
        let (vars, nested) = (self.vars.len(), self.nested.len());
        let (held, vnested) = (self.held.len(), self.vnested.len());
        // (what a block assigns is assigned after it only where every path does: not followed)
        let before: Vec<bool> = self.vars.iter().map(|v| v.assigned).collect();
        let held_before: Vec<bool> = self.held.iter().map(|h| h.assigned).collect();
        self.indent += 1;
        self.cx.depth += 1;
        for _ in 0..count {
            self.stmt(out);
        }
        self.cx.depth -= 1;
        self.indent -= 1;
        self.vars.truncate(vars);
        self.nested.truncate(nested);
        self.held.truncate(held);
        self.vnested.truncate(vnested);
        for (v, was) in self.vars.iter_mut().zip(before) {
            v.assigned = was;
        }
        for (h, was) in self.held.iter_mut().zip(held_before) {
            h.assigned = was;
        }
    }

    fn targets(&self) -> Vec<Var> {
        let mut out: Vec<Var> =
            self.vars.iter().filter(|v| v.assigned && !v.readonly && !v.kept && v.bound.is_none() && v.t != T::Unit).cloned().collect();
        out.extend(self.globals.iter().cloned());
        // (the numbers in a variable of several registers, each by its path)
        for held in self.held.iter().chain(&self.held_globals).filter(|h| h.assigned) {
            let mut leaves = Vec::new();
            held.v.leaves(&mut Vec::new(), &mut leaves);
            out.extend(leaves.into_iter().filter(|(_, t)| *t != T::Unit).map(|(steps, t)| Var {
                name: path_of(&held.name, &steps),
                t,
                bound: None,
                assigned: true,
                readonly: false,
                kept: false,
            }));
        }
        out
    }

    fn stmt(&mut self, out: &mut Vec<String>) {
        // A name used before its let is declared after its use
        if !self.pending.is_empty() && self.rng.chance(60) {
            let (name, t) = self.pending.remove(0);
            let value = self.fits(t, 1);
            out.push(self.line(format!("let {name}: {} = {}", t.name(), value.s)));
            self.declare(&name, t, true);
            return;
        }
        if self.values && self.rng.chance(24) {
            return self.value_stmt(out);
        }
        let deep = self.cx.depth >= 3;
        let in_loop = self.cx.loops > 0;
        let weights = [
            16,
            8,
            5,
            12,
            10,
            if deep { 0 } else { 9 },
            if deep { 0 } else { 5 },
            if deep { 0 } else { 3 },
            if deep { 0 } else { 6 },
            if deep { 0 } else { 3 },
            5,
            4,
            3,
            6,
            if self.cx.nested || self.cx.inline || self.cx.depth > 1 { 0 } else { 5 },
            if in_loop || self.cx.leaves > 0 { 6 } else { 0 },
        ];
        let d = 1 + self.rng.below(3) as u32;
        match self.rng.weighted(&weights) {
            0 => {
                let t = self.any_type();
                let value = self.fits(t, d);
                let name = self.fresh();
                out.push(self.line(format!("let {name}: {} = {}", t.name(), value.s)));
                self.declare(&name, t, true);
            }
            1 => {
                // A let with no type: its value's, a literal's default
                let (t, value) = match self.rng.below(4) {
                    0 => (T::I32, self.lit_int(-2147483648, 2147483647, d)),
                    1 => (T::F64, self.lit_float(false, d)),
                    _ => {
                        let t = self.any_type();
                        (t, self.exact(t, d))
                    }
                };
                let name = self.fresh();
                out.push(self.line(format!("let {name} = {}", value.s)));
                self.declare(&name, t, true);
            }
            2 => self.let_later(out),
            3 => {
                let targets = self.targets();
                if self.fault(Fault::Readonly) {
                    let mut names: Vec<String> = self.vars.iter().filter(|v| v.readonly).map(|v| v.name.clone()).collect();
                    names.extend(self.defs.iter().map(|d| d.name.clone()));
                    names.extend(self.funcs.iter().map(|f| f.name.clone()));
                    if !names.is_empty() {
                        let name = self.rng.pick(&names).clone();
                        out.push(self.line(format!("{name} = 1")));
                        return;
                    }
                }
                if targets.is_empty() {
                    return self.stmt_expr(out);
                }
                let v = self.rng.pick(&targets).clone();
                let value = self.fits(v.t, d);
                out.push(self.line(format!("{} = {}", v.name, value.s)));
            }
            4 => self.compound(out),
            5 => {
                let c = self.cond(d);
                out.push(self.line(format!("if {} {{", c.s)));
                let n = 1 + self.rng.below(3);
                self.block(n, out);
                while self.rng.chance(25) {
                    let c = self.cond(d);
                    out.push(self.line(format!("}} elif {} {{", c.s)));
                    let n = 1 + self.rng.below(2);
                    self.block(n, out);
                }
                if self.rng.chance(45) {
                    out.push(self.line("} else {"));
                    let n = 1 + self.rng.below(3);
                    self.block(n, out);
                }
                out.push(self.line("}"));
            }
            6 => self.while_loop(out),
            7 => self.plain_loop(out),
            8 => self.for_loop(out),
            9 => {
                let label = self.rng.chance(40).then(|| self.name("d"));
                out.push(self.line(match &label {
                    Some(l) => format!("do {l} {{"),
                    None => "do {".into(),
                }));
                let saved = self.cx.clone();
                self.cx.leaves += 1;
                if let Some(l) = &label {
                    self.cx.labels.push((l.clone(), false));
                }
                let n = 1 + self.rng.below(3);
                self.block(n, out);
                self.cx = saved;
                out.push(self.line("}"));
            }
            10 => {
                // A way out with a condition
                let c = self.cond(d);
                if let Some(v) = self.vret.clone() {
                    let value = self.value(&v, d, false);
                    out.push(self.line(format!("return {value} when {}", c.s)));
                } else if self.ret == T::Unit {
                    out.push(self.line(format!("return when {}", c.s)));
                } else {
                    let value = self.fits(self.ret, d);
                    out.push(self.line(format!("return {} when {}", value.s, c.s)));
                }
            }
            11 => {
                if self.fault(Fault::DeferLeaves) {
                    let text = match self.rng.below(3) {
                        0 => "defer 1 + 2".to_string(),
                        1 if self.ret != T::Unit => {
                            let value = self.fits(self.ret, 0);
                            format!("defer abs(if true {{ return {} }} else {{ 2 }})", value.s)
                        }
                        _ => "defer abs(if true { break } else { 2 })".to_string(),
                    };
                    out.push(self.line(text));
                    return;
                }
                let t = self.any_type();
                let call = match self.call(t, d).or_else(|| self.call(T::Unit, d)) {
                    Some(call) => call,
                    None => {
                        let x = self.exact(T::F64, 1);
                        Ex::atom(format!("sqrt({})", guard(&x.s)))
                    }
                };
                out.push(self.line(format!("defer {}", call.s)));
            }
            12 => {
                let c = self.cond(d);
                out.push(self.line(format!("assert {}", c.s)));
            }
            13 => self.stmt_expr(out),
            14 => self.nested_func(out),
            _ => {
                // break and continue, with a name or without
                let c = self.cond(1);
                let labels = self.cx.labels.clone();
                let word = if in_loop && self.rng.chance(40) { "continue" } else { "break" };
                let label = if !labels.is_empty() && self.rng.chance(40) {
                    let usable: Vec<&(String, bool)> = labels.iter().filter(|(_, is_loop)| word == "break" || *is_loop).collect();
                    usable.is_empty().then(String::new).unwrap_or_else(|| format!(" {}", self.rng.pick(&usable).0))
                } else {
                    String::new()
                };
                out.push(self.line(format!("{word}{label} when {}", c.s)));
            }
        }
        if self.fault(Fault::BadJump) {
            let text = match self.rng.below(5) {
                0 => "break when true",
                1 => "continue when true",
                2 => "break nowhere when true",
                3 => "continue nowhere when true",
                _ => "break",
            };
            out.push(self.line(text));
        }
    }

    /// An expression whose value nothing takes.
    fn stmt_expr(&mut self, out: &mut Vec<String>) {
        let t = if self.rng.chance(40) { T::Unit } else { self.any_type() };
        let d = 1 + self.rng.below(2) as u32;
        let e = match self.call(t, d) {
            Some(call) => call,
            None => {
                let t = if t == T::Unit { self.any_type() } else { t };
                self.exact(t, d)
            }
        };
        // (a line that starts with an operator goes on the line before)
        let text =
            if e.s.starts_with('-') || e.s.starts_with('\'') || e.s.starts_with("if ") || e.s.starts_with('[') { paren(&e.s) } else { e.s };
        out.push(self.line(text));
    }

    /// `let x: T`, assigned later on every path.
    fn let_later(&mut self, out: &mut Vec<String>) {
        let t = self.any_type();
        let name = self.fresh();
        out.push(self.line(format!("let {name}: {}", t.name())));
        self.declare(&name, t, false);
        let at = self.vars.len() - 1;
        if self.rng.chance(30) {
            self.stmt(out);
        }
        let d = 1 + self.rng.below(2) as u32;
        if self.fault(Fault::Unassigned) {
            let c = self.cond(1);
            let a = self.fits(t, d);
            out.push(self.line(format!("if {} {{ {name} = {} }}", c.s, a.s)));
        } else if self.rng.chance(50) {
            let c = self.cond(1);
            let a = self.fits(t, d);
            let b = self.fits(t, d);
            if self.rng.chance(30) {
                let c2 = self.cond(1);
                let m = self.fits(t, d);
                out.push(
                    self.line(format!(
                        "if {} {{ {name} = {} }} elif {} {{ {name} = {} }} else {{ {name} = {} }}",
                        c.s, a.s, c2.s, m.s, b.s
                    )),
                );
            } else {
                out.push(self.line(format!("if {} {{ {name} = {} }} else {{ {name} = {} }}", c.s, a.s, b.s)));
            }
        } else {
            let a = self.fits(t, d);
            out.push(self.line(format!("{name} = {}", a.s)));
        }
        if let Some(v) = self.vars.get_mut(at) {
            if v.name == name {
                v.assigned = true;
            }
        }
    }

    fn compound(&mut self, out: &mut Vec<String>) {
        let targets: Vec<Var> = self.targets().into_iter().filter(|v| v.t != T::Bool).collect();
        if targets.is_empty() {
            return self.stmt_expr(out);
        }
        let v = self.rng.pick(&targets).clone();
        let d = 1 + self.rng.below(2) as u32;
        if v.t.is_float() {
            let op = *self.rng.pick(&["+=", "-=", "*=", "/="]);
            let mut value = self.fits(v.t, d);
            if op == "/=" {
                if self.fault(Fault::ZeroDivisor) {
                    value = Ex::atom("0.0");
                } else if matches!(&value.lit, Some(Lit::F(values)) if values.contains(&0.0)) {
                    value = Ex::atom("2.0");
                }
            }
            out.push(self.line(format!("{} {op} {}", v.name, value.s)));
            return;
        }
        let mut op = *self.rng.pick(&["+=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>=", "<<<=", ">>>="]);
        // (the TypeScript compiler calls a function for the operators that
        // are an instruction for each limb here: few, as above)
        if v.t.wide()
            && (matches!(op, "&=" | "|=" | "^=") && self.rng.chance(90) || matches!(op, "/=" | "%=") && !self.fault(Fault::ZeroDivisor))
        {
            op = "-=";
        }
        let bits = v.t.bits() as i128;
        let value = match op {
            "<<=" | ">>=" | "<<<=" | ">>>=" => {
                if self.fault(Fault::ShiftCount) {
                    Ex::atom(format!("{}", bits + self.rng.below(3) as i128))
                } else if self.rng.chance(70) {
                    self.lit_int(0, bits - 1, 0)
                } else {
                    let t = self.int_type();
                    let e = self.exact(t, 1);
                    match e.ints() {
                        Some(values) if values.iter().any(|c| *c < 0 || *c >= bits) => self.lit_int(0, bits - 1, 0),
                        None if e.is_const() => self.lit_int(0, bits - 1, 0),
                        _ => e,
                    }
                }
            }
            "/=" | "%=" => {
                if self.fault(Fault::ZeroDivisor) {
                    Ex::atom("0")
                } else {
                    let e = self.fits(v.t, d);
                    match e.ints() {
                        Some(values) if values.contains(&0) => Ex::atom("3"),
                        None if e.is_const() => Ex::atom("3"),
                        None if self.rng.chance(70) => Ex::of(format!("{} | 1", e.at(P_BOR)), P_BOR),
                        _ => e,
                    }
                }
            }
            _ => self.fits(v.t, d),
        };
        out.push(self.line(format!("{} {op} {}", v.name, value.s)));
    }

    fn enter_loop(&mut self, label: Option<&String>) -> Cx {
        let saved = self.cx.clone();
        self.cx.loops += 1;
        self.cx.leaves += 1;
        if let Some(l) = label {
            self.cx.labels.push((l.clone(), true));
        }
        saved
    }

    fn while_loop(&mut self, out: &mut Vec<String>) {
        let d = 1 + self.rng.below(2) as u32;
        if self.rng.chance(20) {
            // (a condition of the program's own: it may never be false, and the run is then cut short)
            let c = self.cond(d);
            out.push(self.line(format!("while {} {{", c.s)));
            let saved = self.enter_loop(None);
            let n = 1 + self.rng.below(3);
            self.block(n, out);
            self.cx = saved;
            out.push(self.line("}"));
            return;
        }
        let counter = self.name("w");
        let t = *self.rng.pick(&[T::U32, T::U32, T::I32, T::U8, T::U64]);
        out.push(self.line(format!("let {counter}: {} = 0", t.name())));
        self.vars.push(Var { name: counter.clone(), t, bound: None, assigned: true, readonly: false, kept: true });
        let limit = 1 + self.rng.below(5);
        let more = if self.rng.chance(30) {
            let c = self.cond(d);
            format!(" && {}", c.at(P_AND + 1))
        } else {
            String::new()
        };
        out.push(self.line(format!("while {counter} < {limit}{more} {{")));
        let saved = self.enter_loop(None);
        self.indent += 1;
        out.push(self.line(format!("{counter} += 1")));
        self.indent -= 1;
        let n = 1 + self.rng.below(3);
        self.block(n, out);
        self.cx = saved;
        out.push(self.line("}"));
    }

    fn plain_loop(&mut self, out: &mut Vec<String>) {
        let counter = self.name("w");
        out.push(self.line(format!("let {counter}: u32 = 0")));
        self.vars.push(Var { name: counter.clone(), t: T::U32, bound: None, assigned: true, readonly: false, kept: true });
        let label = self.rng.chance(35).then(|| self.name("l"));
        out.push(self.line(match &label {
            Some(l) => format!("loop {l} {{"),
            None => "loop {".into(),
        }));
        let saved = self.enter_loop(label.as_ref());
        self.indent += 1;
        out.push(self.line(format!("{counter} += 1")));
        let limit = 1 + self.rng.below(4);
        let named = match &label {
            Some(l) if self.rng.chance(50) => format!(" {l}"),
            _ => String::new(),
        };
        out.push(self.line(format!("break{named} when {counter} > {limit}")));
        self.indent -= 1;
        let n = 1 + self.rng.below(3);
        self.block(n, out);
        self.cx = saved;
        out.push(self.line("}"));
    }

    fn for_loop(&mut self, out: &mut Vec<String>) {
        let name = self.name("i");
        // The count: a literal, whose loop variable has its range, or a value
        let (count, t, bound) = match self.rng.below(10) {
            0..=5 => {
                let n = 1 + self.rng.below(5) as u64;
                (format!("{n}"), T::U32, Some(n))
            }
            6 | 7 => {
                let t = *self.rng.pick(&[T::U32, T::U32, T::U8, T::U16]);
                let x = self.exact(t, 1);
                (format!("{} % 5", x.at(P_MUL)), t, None)
            }
            _ => {
                let t = *self.rng.pick(&[T::U32, T::U32, T::U8, T::U16]);
                let x = self.exact(t, 1);
                (format!("min({}, 4)", guard(&x.s)), t, None)
            }
        };
        out.push(self.line(format!("for {name} in {count} {{")));
        let saved = self.enter_loop(None);
        let at = self.vars.len();
        self.vars.push(Var { name, t, bound, assigned: true, readonly: true, kept: false });
        let n = 1 + self.rng.below(3);
        self.block(n, out);
        self.vars.truncate(at);
        self.cx = saved;
        out.push(self.line("}"));
    }

    /// A function in a body: it uses the variables declared before it.
    fn nested_func(&mut self, out: &mut Vec<String>) {
        let name = self.name("n");
        let params: Vec<(String, T)> = (0..self.rng.below(3)).map(|_| (self.name("p"), self.any_type())).collect();
        let ret = if self.rng.chance(25) { T::Unit } else { self.any_type() };
        let func = Func { name: name.clone(), params: params.iter().map(|(_, t)| (*t, None)).collect(), ret, inline: false };
        let saved_cx = std::mem::take(&mut self.cx);
        let saved_ret = self.ret;
        let saved_vars = self.vars.clone();
        let saved_held = self.held.clone();
        let saved_vret = self.vret.take();
        let saved_pending = std::mem::take(&mut self.pending);
        self.cx.nested = true;
        self.cx.inline = saved_cx.inline;
        self.cx.depth = saved_cx.depth;
        self.ret = ret;
        self.held.retain(|h| h.assigned);
        // (what has no value where the function is declared is not its to use)
        if !self.fault(Fault::LateCapture) {
            self.vars.retain(|v| v.assigned);
        } else {
            for v in &mut self.vars {
                v.assigned = true;
            }
            let late = self.name("v");
            self.vars.push(Var { name: late.clone(), t: T::U32, bound: None, assigned: true, readonly: false, kept: false });
            self.pending.push((late, T::U32));
        }
        for (p, t) in &params {
            self.declare(p, *t, true);
        }
        let shown: Vec<String> = params.iter().map(|(p, t)| format!("{p}: {}", t.name())).collect();
        let head = format!("func {name}({})", shown.join(", "));
        self.body(&head, ret, out);
        let late = std::mem::replace(&mut self.pending, saved_pending);
        self.pending.extend(late);
        self.vars = saved_vars;
        self.held = saved_held;
        self.vret = saved_vret;
        self.cx = saved_cx;
        self.ret = saved_ret;
        self.nested.push(func);
    }

    /// A function's body after its head: an arrow and a value, or a block,
    /// with a result that may have a name.
    fn body(&mut self, head: &str, ret: T, out: &mut Vec<String>) {
        let d = 1 + self.rng.below(3) as u32;
        if ret != T::Unit && self.rng.chance(35) {
            let value = self.fits(ret, d);
            out.push(self.line(format!("{head} -> {} => {}", ret.name(), value.s)));
            return;
        }
        if ret == T::Unit && self.rng.chance(15) {
            if let Some(call) = self.call(T::Unit, 1) {
                out.push(self.line(format!("{head} => {}", call.s)));
                return;
            }
        }
        let count = 1 + self.rng.below(5);
        if ret == T::Unit {
            out.push(self.line(format!("{head} {{")));
            self.block(count, out);
            out.push(self.line("}"));
            return;
        }
        if self.rng.chance(15) {
            // A named result: a variable with no value at first
            let result = self.name("r");
            out.push(self.line(format!("{head} -> ({result}: {}) {{", ret.name())));
            let at = self.vars.len();
            self.declare(&result, ret, false);
            let first = self.fits(ret, d);
            self.indent += 1;
            if !self.fault(Fault::NoReturn) {
                out.push(self.line(format!("{result} = {}", first.s)));
                self.vars[at].assigned = true;
            }
            self.indent -= 1;
            self.block(count, out);
            self.vars.truncate(at);
            out.push(self.line("}"));
            return;
        }
        out.push(self.line(format!("{head} -> {} {{", ret.name())));
        let (vars, nested) = (self.vars.len(), self.nested.len());
        let (held, vnested) = (self.held.len(), self.vnested.len());
        self.indent += 1;
        self.cx.depth += 1;
        for _ in 0..count {
            self.stmt(out);
        }
        if !self.fault(Fault::NoReturn) {
            let value = self.fits(ret, d);
            out.push(self.line(format!("return {}", value.s)));
        }
        self.cx.depth -= 1;
        self.indent -= 1;
        self.vars.truncate(vars);
        self.nested.truncate(nested);
        self.held.truncate(held);
        self.vnested.truncate(vnested);
        out.push(self.line("}"));
    }

    // ----------------------------------------------------------- declarations

    fn def(&mut self) -> String {
        let name = self.name("k");
        self.cx = Cx { constant: true, def: true, ..Cx::default() };
        let d = self.rng.below(3) as u32;
        let (def, value) = match self.rng.below(10) {
            0..=3 => {
                let value = self.lit_int(-2147483648, 2147483647, d);
                (Def { name: name.clone(), lit: value.lit.clone(), typed: None }, value)
            }
            4 | 5 => {
                let single = self.rng.chance(50);
                let value = self.lit_float(single, d);
                (Def { name: name.clone(), lit: value.lit.clone(), typed: None }, value)
            }
            6 => {
                let value = Ex::atom(if self.rng.chance(50) { "true" } else { "false" });
                (Def { name: name.clone(), lit: None, typed: Some((T::Bool, None)) }, value)
            }
            _ => {
                let t = loop {
                    let t = self.any_type();
                    if t != T::Bool {
                        break t;
                    }
                };
                let value = self.exact(t, d.max(1));
                (Def { name: name.clone(), lit: None, typed: Some((t, value.k)) }, value)
            }
        };
        self.cx = Cx::default();
        self.defs.push(def);
        format!("def {name} = {}", value.s)
    }

    fn global(&mut self) -> String {
        let name = self.name("g");
        self.cx = Cx { constant: true, ..Cx::default() };
        let t = self.any_type();
        let d = self.rng.below(3) as u32;
        let export = if self.rng.chance(25) { "export " } else { "" };
        let text = if self.rng.chance(70) {
            let value = self.fits(t, d);
            format!("{export}global {name}: {} = {}", t.name(), value.s)
        } else {
            let value = self.exact(t, d);
            format!("{export}global {name} = {}", value.s)
        };
        self.cx = Cx::default();
        self.globals.push(Var { name, t, bound: None, assigned: true, readonly: false, kept: false });
        text
    }

    fn signature(&mut self) -> (Func, Vec<String>) {
        let name = self.name("f");
        let count = self.rng.weighted(&[2, 4, 4, 2]);
        let mut params = Vec::new();
        let mut names = Vec::new();
        for _ in 0..count {
            let t = self.any_type();
            // (a ranged integer: its bound is at most the values of its type)
            let bound = if (matches!(t, T::U32 | T::U8 | T::U16 | T::U64) || t.wide()) && self.rng.chance(8) {
                let most = t.range().1.saturating_add(1).min(1 << 40);
                Some(if self.fault(Fault::BadBound) {
                    (most + 1 + self.rng.below(50) as i128) as u64
                } else {
                    1 + self.rng.below(most.min(300) as usize) as u64
                })
            } else {
                None
            };
            params.push((t, bound));
            names.push(self.name("a"));
        }
        let ret = if self.rng.chance(15) { T::Unit } else { self.any_type() };
        let inline = self.rng.chance(20);
        (Func { name, params, ret, inline }, names)
    }

    fn function(&mut self, index: usize, names: &[String]) -> String {
        let func = self.funcs[index].clone();
        self.cx = Cx { inline: func.inline, ..Cx::default() };
        self.vars.clear();
        self.nested.clear();
        self.pending.clear();
        self.held.clear();
        self.vnested.clear();
        self.vret = None;
        self.vcallable = 0;
        self.ret = func.ret;
        // (an inline function that calls itself is refused: only by mistake)
        self.callable = if self.fault(Fault::InlineSelf) { index + 1 } else { index };
        let mut shown = Vec::new();
        for ((t, bound), name) in func.params.iter().zip(names) {
            let name = if !shown.is_empty() && self.fault(Fault::Duplicate) { names[0].clone() } else { name.clone() };
            shown.push(match bound {
                Some(b) => format!("{name}: {}#{b}", t.name()),
                None => format!("{name}: {}", t.name()),
            });
            self.vars.push(Var { name, t: *t, bound: *bound, assigned: true, readonly: false, kept: false });
        }
        let export = match self.rng.below(10) {
            0 | 1 => "export ".to_string(),
            2 => format!("export \"x{}\" ", func.name),
            _ => String::new(),
        };
        let inline = if func.inline { "inline " } else { "" };
        let head = format!("{export}{inline}func {}({})", func.name, shown.join(", "));
        let mut out = Vec::new();
        self.body(&head, func.ret, &mut out);
        out.join("\n")
    }

    /// An exported function of no parameters: what it gives is compared.
    fn entry(&mut self) -> String {
        let name = self.name("e");
        self.cx = Cx::default();
        self.vars.clear();
        self.nested.clear();
        self.held.clear();
        self.vnested.clear();
        self.vret = None;
        self.callable = self.funcs.len();
        self.vcallable = self.vfuncs.len();
        // (what it gives is now and then a value of several registers)
        if self.values && self.rng.chance(35) {
            let v = self.result_type();
            let mut out = Vec::new();
            self.vret = Some(v.clone());
            self.ret = T::Unit;
            self.value_body(&format!("export func {name}()"), &v, &mut out);
            self.vret = None;
            return out.join("\n");
        }
        let t = self.any_type();
        self.ret = t;
        let mut out = Vec::new();
        self.body(&format!("export func {name}()"), t, &mut out);
        out.join("\n")
    }

    fn test(&mut self, out: &mut Vec<String>, group_depth: u32) {
        let name = self.name("t");
        self.vars.clear();
        self.held.clear();
        // (a group's functions are seen by the tests in it)
        if group_depth == 0 {
            self.nested.clear();
            self.vnested.clear();
        }
        self.pending.clear();
        self.vret = None;
        self.vcallable = self.vfuncs.len();
        self.callable = self.funcs.len();
        self.ret = T::Unit;
        self.cx = Cx::default();
        out.push(self.line(format!("test \"{name}\" {{")));
        self.indent += 1;
        if group_depth < 2 && self.rng.chance(15) {
            // A group: declarations and tests, and no statement
            let defs = self.defs.len();
            if self.rng.chance(50) {
                let def = self.def();
                out.push(self.line(def));
            }
            if self.rng.chance(50) {
                self.cx.nested = false;
                self.nested_func(out);
            }
            let kept = self.nested.clone();
            for _ in 0..1 + self.rng.below(2) {
                self.test(out, group_depth + 1);
                self.nested = kept.clone();
            }
            self.defs.truncate(defs);
        } else {
            let defs = self.defs.len();
            self.cx.depth = 1;
            for _ in 0..1 + self.rng.below(5) {
                match self.rng.below(10) {
                    0..=3 => {
                        let c = self.cond(2);
                        out.push(self.line(format!("assert {}", c.s)));
                    }
                    4 if self.rng.chance(30) => {
                        let def = self.def();
                        self.cx.depth = 1;
                        out.push(self.line(def));
                    }
                    _ => self.stmt(out),
                }
            }
            self.defs.truncate(defs);
        }
        self.indent -= 1;
        out.push(self.line("}"));
    }

    fn module(&mut self) -> String {
        let mut decls: Vec<String> = Vec::new();
        for _ in 0..self.rng.weighted(&[4, 4, 2, 1]) {
            let def = self.def();
            decls.push(def);
        }
        if self.values {
            for _ in 0..self.rng.weighted(&[2, 4, 3, 1]) {
                let name = self.name("P");
                let v = self.fresh_type(1);
                let written = self.structure(&v);
                self.types.push((name.clone(), v));
                decls.push(format!("type {name} = {written}"));
            }
            // Enums and brands, and then types that hold them
            if self.rng.chance(50) {
                decls.extend(self.kind_decls());
                for _ in 0..self.rng.weighted(&[3, 4, 2]) {
                    let name = self.name("P");
                    let v = self.fresh_type(1);
                    let written = self.structure(&v);
                    self.types.push((name.clone(), v));
                    decls.push(format!("type {name} = {written}"));
                }
            }
        }
        for _ in 0..self.rng.weighted(&[3, 4, 3, 1]) {
            let global = self.global();
            decls.push(global);
        }
        if self.values {
            for _ in 0..self.rng.weighted(&[4, 4, 2]) {
                let global = self.value_global();
                decls.push(global);
            }
        }
        let count = 1 + self.rng.weighted(&[3, 4, 3, 2, 1]);
        let mut names = Vec::new();
        for _ in 0..count {
            let (func, params) = self.signature();
            self.funcs.push(func);
            names.push(params);
        }
        for (index, params) in names.iter().enumerate() {
            let function = self.function(index, params);
            decls.push(function);
        }
        if self.values {
            let count = self.rng.weighted(&[2, 4, 3, 2]);
            let mut names = Vec::new();
            for _ in 0..count {
                let (func, params) = self.value_signature();
                self.vfuncs.push(func);
                names.push(params);
            }
            for (index, params) in names.iter().enumerate() {
                let function = self.value_function(index, params);
                decls.push(function);
            }
        }
        if self.fault(Fault::Duplicate) {
            let again = self.rng.pick(&decls).clone();
            decls.push(again);
        }
        for _ in 0..self.rng.weighted(&[4, 4, 2]) {
            let entry = self.entry();
            decls.push(entry);
        }
        for _ in 0..self.rng.weighted(&[4, 4, 2]) {
            let mut out = Vec::new();
            self.indent = 0;
            self.test(&mut out, 0);
            decls.push(out.join("\n"));
        }
        if self.rng.chance(4) {
            decls.push(self.rng.pick(&["memory 1", "export memory", "memory", "export memory 2"]).to_string());
        }
        // The order of a module's declarations is the writer's
        for i in (1..decls.len()).rev() {
            if self.rng.chance(35) {
                let j = self.rng.below(i + 1);
                decls.swap(i, j);
            }
        }
        let mut text = decls.join("\n");
        text.push('\n');
        text
    }

    // ------------------------------------------------------ values in registers

    /// Declares a variable of a type that may be several registers.
    fn hold(&mut self, name: &str, v: V, assigned: bool) {
        match v {
            V::One(t) => self.declare(name, t, assigned),
            v => self.held.push(Held { name: name.to_string(), v, assigned }),
        }
    }

    /// A type of several registers: one the module declares, or a new one.
    fn value_type(&mut self, depth: u32) -> V {
        if !self.kinds.is_empty() && self.rng.chance(30) {
            return V::Kind(self.rng.below(self.kinds.len()));
        }
        if !self.types.is_empty() && self.rng.chance(40) {
            return self.rng.pick(&self.types).1.clone();
        }
        self.fresh_type(depth)
    }

    /// The type of a part: a number, or below `depth` a value of its own.
    fn part_type(&mut self, depth: u32) -> V {
        if !self.kinds.is_empty() && self.rng.chance(15) {
            return V::Kind(self.rng.below(self.kinds.len()));
        }
        if depth > 0 && self.rng.chance(22) {
            self.fresh_type(depth - 1)
        } else {
            V::One(self.any_type())
        }
    }

    /// A parameter's or a result's type: a number as often as not.
    fn param_type(&mut self) -> V {
        if self.rng.chance(60) {
            self.value_type(1)
        } else {
            V::One(self.any_type())
        }
    }

    /// A result's type of several registers. (A struct of one field with
    /// no name of its own would be written as one named result.)
    fn result_type(&mut self) -> V {
        loop {
            let v = self.value_type(1);
            let one = matches!(&v, V::Fields(fields) if fields.len() == 1 && v.named());
            if !one || self.types.iter().any(|(_, of)| *of == v) {
                return v;
            }
        }
    }

    /// A result's type as written.
    fn result_text(&mut self, v: &V) -> String {
        let one = matches!(v, V::Fields(fields) if fields.len() == 1 && v.named());
        match self.types.iter().find(|(_, of)| of == v) {
            Some((name, _)) if one => name.clone(),
            _ => self.type_text(v),
        }
    }

    fn fresh_type(&mut self, depth: u32) -> V {
        const NAMES: [&str; 6] = ["x", "y", "w", "h", "lo", "hi"];
        match self.rng.below(10) {
            0..=3 => {
                let count = 1 + self.rng.weighted(&[2, 5, 3]);
                let from = self.rng.below(NAMES.len());
                let mut fields = Vec::new();
                for i in 0..count {
                    let of = self.part_type(depth);
                    fields.push((Some(NAMES[(from + i) % NAMES.len()].to_string()), of));
                }
                V::Fields(fields)
            }
            4..=6 => {
                let count = 2 + self.rng.below(2);
                let mut fields = Vec::new();
                for _ in 0..count {
                    let of = self.part_type(depth);
                    fields.push((None, of));
                }
                V::Fields(fields)
            }
            _ => {
                let n = 1 + self.rng.below(4) as u32;
                let of = self.part_type(depth);
                V::Array(n, Box::new(of))
            }
        }
    }

    /// A type as a program writes it: by a name the module declares for
    /// it, or as it is made.
    fn type_text(&mut self, v: &V) -> String {
        if let V::One(t) = v {
            return t.name().to_string();
        }
        if let V::Kind(k) = v {
            return self.kinds[*k].name().to_string();
        }
        let named: Vec<String> = self.types.iter().filter(|(_, of)| of == v).map(|(name, _)| name.clone()).collect();
        if !named.is_empty() && self.rng.chance(70) {
            return self.rng.pick(&named).clone();
        }
        self.structure(v)
    }

    /// A type as it is made: its fields in parentheses, or its length and
    /// its element.
    fn structure(&mut self, v: &V) -> String {
        match v {
            V::One(t) => t.name().to_string(),
            V::Kind(k) => self.kinds[*k].name().to_string(),
            V::Fields(fields) => {
                let mut parts = Vec::new();
                for (name, of) in fields {
                    let of = self.type_text(of);
                    parts.push(match name {
                        Some(name) => format!("{name}: {of}"),
                        None => of,
                    });
                }
                format!("({})", parts.join(", "))
            }
            V::Array(n, of) => {
                let of = self.type_text(of);
                let length = self.known_text(*n, None);
                format!("[{length}]{of}")
            }
        }
    }

    /// A number the compiler has to know, a length, a count or an index,
    /// as written: the number, or a constant that comes to it. `last`: an
    /// array it is the last index of.
    fn known_text(&mut self, n: u32, last: Option<&str>) -> String {
        match self.rng.below(16) {
            0 => format!("{n}:u8"),
            1 => format!("{n}:u32"),
            2 if n == 1 => "sizeof(u8)".to_string(),
            2 if n == 2 => "sizeof(i16)".to_string(),
            2 if n == 4 => "sizeof(f32)".to_string(),
            3 if n == 2 => "sizeof(u8) + 1".to_string(),
            3 if n == 4 => "sizeof(u16) * 2".to_string(),
            3 if n == 3 => "sizeof(u32) - 1".to_string(),
            4 if n > 0 => format!("{} + 1", n - 1),
            5 => {
                // (a def that is the number)
                let fitting: Vec<String> = self
                    .defs
                    .iter()
                    .filter(|def| matches!(&def.lit, Some(Lit::I(values)) if values.len() == 1 && values[0] == n as i128))
                    .map(|def| def.name.clone())
                    .collect();
                if fitting.is_empty() {
                    format!("{n}")
                } else {
                    self.rng.pick(&fitting).clone()
                }
            }
            // (the length of a variable of the function's: that of a
            // global, or of a part, is known and no constant)
            6 => match last {
                Some(array) if !array.contains(['.', '[']) && !array.starts_with('g') => format!("{array}.len - 1"),
                _ => format!("{n}"),
            },
            _ => format!("{n}"),
        }
    }

    /// A part of a variable as it is written, each index a number the
    /// compiler knows.
    fn path_text(&mut self, root: &str, steps: &[Seg]) -> String {
        let mut out = root.to_string();
        for step in steps {
            match step {
                Seg::Field(name) => out.push_str(&format!(".{name}")),
                Seg::At(i, n) => {
                    let plain = !self.cx.constant && out.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
                    let array = out.clone();
                    let index = self.known_text(*i, if i + 1 == *n && plain { Some(array.as_str()) } else { None });
                    out.push_str(&format!("[{index}]"));
                }
            }
        }
        out
    }

    /// The variables and globals of several registers that have a value.
    fn held_now(&self) -> Vec<Held> {
        if self.cx.constant {
            return Vec::new();
        }
        self.held.iter().chain(&self.held_globals).filter(|h| h.assigned).cloned().collect()
    }

    /// A number of type `t` that is a part of a value of several
    /// registers: of a variable, of a call's result or of a literal; the
    /// length of an array, or the size of a type.
    fn held_leaf(&mut self, t: T) -> Option<Ex> {
        if t == T::Unit {
            return None;
        }
        // What comes out of an enum or a brand
        if !self.kinds.is_empty() && self.rng.chance(35) {
            if let Some(found) = self.kind_scalar(t, 1) {
                return Some(found);
            }
        }
        // The size of a type, which is a constant
        if t == T::U32 && self.rng.chance(if self.cx.constant { 100 } else { 8 }) {
            const SIZED: [(T, i128); 6] = [(T::U8, 1), (T::I16, 2), (T::U32, 4), (T::F32, 4), (T::I64, 8), (T::F64, 8)];
            if !self.types.is_empty() && self.rng.chance(30) {
                let name = self.rng.pick(&self.types).0.clone();
                return Some(Ex { s: format!("sizeof({name})"), prec: P_ATOM, lit: None, k: None, konst: true });
            }
            let (of, size) = *self.rng.pick(&SIZED);
            return Some(Ex { s: format!("sizeof({})", of.name()), prec: P_ATOM, lit: None, k: Some(size), konst: false });
        }
        if self.cx.constant {
            return None;
        }
        let held = self.held_now();
        // The length of an array, which is one too
        if t == T::U32 && self.rng.chance(15) {
            let mut arrays: Vec<(String, u32)> = Vec::new();
            for h in &held {
                if let V::Array(n, _) = &h.v {
                    arrays.push((h.name.clone(), *n));
                }
                let mut parts = Vec::new();
                h.v.parts(&mut Vec::new(), &mut parts);
                for (steps, of) in parts {
                    if let V::Array(n, _) = of {
                        arrays.push((path_of(&h.name, &steps), n));
                    }
                }
            }
            if !arrays.is_empty() {
                let (array, n) = self.rng.pick(&arrays).clone();
                return Some(Ex { s: format!("{array}.len"), prec: P_ATOM, lit: None, k: Some(n as i128), konst: false });
            }
        }
        match self.rng.below(10) {
            // A part of a call's result
            0 | 1 => {
                if self.in_calls >= 2 {
                    return None;
                }
                let mut found: Vec<VFunc> = self.vfuncs[..self.vcallable].to_vec();
                found.extend(self.vnested.iter().cloned());
                let mut with: Vec<(VFunc, Vec<Seg>)> = Vec::new();
                for func in found {
                    let Some(ret) = &func.ret else { continue };
                    let mut leaves = Vec::new();
                    ret.leaves(&mut Vec::new(), &mut leaves);
                    for (steps, of) in leaves {
                        if of == t && !steps.is_empty() {
                            with.push((func.clone(), steps));
                        }
                    }
                }
                if with.is_empty() {
                    return None;
                }
                let (func, steps) = self.rng.pick(&with).clone();
                let call = self.call_of(&func, 1);
                Some(Ex::atom(self.path_text(&call, &steps)))
            }
            // A part of a literal
            2 => {
                let other = self.any_type();
                let (v, steps) = match self.rng.below(3) {
                    0 => (V::Fields(vec![(None, V::One(t)), (None, V::One(other))]), vec![Seg::Field("0".into())]),
                    1 => (V::Fields(vec![(None, V::One(other)), (None, V::One(t))]), vec![Seg::Field("1".into())]),
                    _ => {
                        let n = 2 + self.rng.below(2) as u32;
                        let i = self.rng.below(n as usize) as u32;
                        (V::Array(n, Box::new(V::One(t))), vec![Seg::At(i, n)])
                    }
                };
                let literal = self.written_value(&v, 1, true);
                Some(Ex::atom(self.path_text(&literal, &steps)))
            }
            // A part of a variable
            _ => {
                let mut found: Vec<(String, Vec<Seg>)> = Vec::new();
                for h in &held {
                    let mut leaves = Vec::new();
                    h.v.leaves(&mut Vec::new(), &mut leaves);
                    found.extend(leaves.into_iter().filter(|(_, of)| *of == t).map(|(steps, _)| (h.name.clone(), steps)));
                }
                if found.is_empty() {
                    return None;
                }
                let (root, mut steps) = self.rng.pick(&found).clone();
                if self.fault(Fault::BadField) {
                    steps.push(Seg::Field(self.rng.pick(&["nope", "9", "x", "len", "0"]).to_string()));
                    return Some(Ex::atom(path_of(&root, &steps)));
                }
                if self.fault(Fault::BadIndex) {
                    // An index past the end, below the start, or no constant
                    let counter: Vec<String> = self.vars.iter().filter(|v| v.assigned && v.t == T::U32).map(|v| v.name.clone()).collect();
                    let index = match self.rng.below(4) {
                        0 => "-1".to_string(),
                        1 if !counter.is_empty() => self.rng.pick(&counter).clone(),
                        2 => "1.5".to_string(),
                        _ => "7".to_string(),
                    };
                    let at = steps.iter().rposition(|step| matches!(step, Seg::At(..)));
                    return Some(Ex::atom(match at {
                        Some(at) => format!("{}[{index}]", path_of(&root, &steps[..at])),
                        None => format!("{}[{index}]", path_of(&root, &steps)),
                    }));
                }
                Some(Ex::atom(self.path_text(&root, &steps)))
            }
        }
    }

    /// An expression for a value of type `v`. `typed`: it has that type
    /// by itself, with nothing around it to give it (the value of a `let`
    /// that writes no type).
    fn value(&mut self, v: &V, d: u32, typed: bool) -> String {
        match v {
            V::One(t) if typed => self.exact(*t, d).s,
            V::One(t) => self.fits(*t, d).s,
            _ => self.held_value(v, d, typed),
        }
    }

    fn held_value(&mut self, v: &V, d: u32, typed: bool) -> String {
        // What has the type already: a variable, a part of one, a call
        let mut names: Vec<String> = Vec::new();
        for h in self.held_now() {
            if h.v == *v {
                names.push(h.name.clone());
            }
            let mut parts = Vec::new();
            h.v.parts(&mut Vec::new(), &mut parts);
            names.extend(parts.into_iter().filter(|(_, of)| of == v).map(|(steps, _)| path_of(&h.name, &steps)));
        }
        let pick = self.rng.below(100);
        if !names.is_empty() && pick < 30 {
            return self.rng.pick(&names).clone();
        }
        if pick < 45 {
            if let Some(call) = self.value_call(v, d) {
                return call;
            }
        }
        if !self.cx.constant && d > 0 && pick < 57 {
            // The branches of an `if` agree on the value
            let c = self.cond(d - 1);
            self.beside += 1;
            let a = self.held_value(v, d - 1, typed);
            let b = self.held_value(v, d - 1, typed);
            self.beside -= 1;
            if self.fault(Fault::NoElse) {
                return format!("if {} {{ {a} }}", c.s);
            }
            if self.rng.chance(25) {
                let c2 = self.cond(d - 1);
                self.beside += 1;
                let m = self.held_value(v, d - 1, typed);
                self.beside -= 1;
                return format!("if {} {{ {a} }} elif {} {{ {m} }} else {{ {b} }}", c.s, c2.s);
            }
            return format!("if {} {{ {a} }} else {{ {b} }}", c.s);
        }
        self.written_value(v, d, typed)
    }

    /// A literal of type `v`: its parts by position, by name in any order,
    /// or after the name of the type.
    fn written_value(&mut self, v: &V, d: u32, typed: bool) -> String {
        if let V::Kind(k) = v {
            return self.kind_written(*k, d, typed);
        }
        let d = d.saturating_sub(1);
        match v {
            V::One(_) => self.value(v, d, typed),
            V::Kind(_) => unreachable!("written above"),
            V::Array(n, of) => {
                let n = *n;
                // (one value for every element)
                if self.rng.chance(30) {
                    let one = self.value(of, d, typed);
                    let count = if self.fault(Fault::Arity) { format!("{}", n + 1) } else { self.known_text(n, None) };
                    return format!("[{}; {count}]", guard(&one));
                }
                let mut parts = Vec::new();
                self.beside += 1;
                for _ in 0..n {
                    let part = self.value(of, d, typed);
                    parts.push(guard(&part));
                }
                self.beside -= 1;
                if self.fault(Fault::Arity) {
                    if parts.len() < 2 || self.rng.chance(50) {
                        parts.push("1".into());
                    } else {
                        parts.pop();
                    }
                }
                format!("[{}]", parts.join(", "))
            }
            V::Fields(fields) => {
                let named = v.named();
                let mut parts: Vec<(Option<String>, String)> = Vec::new();
                for (name, of) in fields {
                    let part = self.value(of, d, typed);
                    parts.push((name.clone(), guard(&part)));
                }
                // The name of the type before it makes a value of the type
                let of_type: Vec<String> = self.types.iter().filter(|(_, of)| of == v).map(|(name, _)| name.clone()).collect();
                let wanted = if self.cx.constant { 15 } else { 40 };
                let ctor = if !of_type.is_empty() && self.rng.chance(wanted) { self.rng.pick(&of_type).clone() } else { String::new() };
                // By position, by name in any order, or the first by
                // position and the rest by name
                // (with no type to meet, the names and their order are the
                // type's; one part in parentheses is the part)
                let how = if !named {
                    0
                } else if ctor.is_empty() && (typed || fields.len() == 1) {
                    1
                } else {
                    self.rng.below(4)
                };
                let by_name = |(name, part): &(Option<String>, String)| match name {
                    Some(name) => format!("{name}: {part}"),
                    None => part.clone(),
                };
                let mut written: Vec<String> = match how {
                    0 => parts.iter().map(|(_, part)| part.clone()).collect(),
                    1 => parts.iter().map(by_name).collect(),
                    2 => {
                        let mut all: Vec<String> = parts.iter().map(by_name).collect();
                        for i in (1..all.len()).rev() {
                            let j = self.rng.below(i + 1);
                            all.swap(i, j);
                        }
                        all
                    }
                    _ => {
                        let mut all = vec![parts[0].1.clone()];
                        all.extend(parts[1..].iter().map(by_name));
                        all
                    }
                };
                if self.fault(Fault::Arity) {
                    match self.rng.below(4) {
                        0 if written.len() > 1 => {
                            written.pop();
                        }
                        1 => written.push("1".into()),
                        2 => written.push("nope: 1".into()),
                        _ => {
                            let again = written[0].clone();
                            written.push(again);
                        }
                    }
                }
                format!("{ctor}({})", written.join(", "))
            }
        }
    }

    /// A call of a function that gives a `v`.
    fn value_call(&mut self, v: &V, d: u32) -> Option<String> {
        // (a call among the arguments of a call among the arguments of a call is deep enough)
        if self.cx.constant || self.in_calls >= 2 {
            return None;
        }
        let mut found: Vec<VFunc> = self.vfuncs[..self.vcallable].iter().filter(|f| f.ret.as_ref() == Some(v)).cloned().collect();
        found.extend(self.vnested.iter().filter(|f| f.ret.as_ref() == Some(v)).cloned());
        if found.is_empty() {
            return None;
        }
        let func = self.rng.pick(&found).clone();
        Some(self.call_of(&func, d.saturating_sub(1)))
    }

    /// A call of a function, each argument given to its parameter.
    fn call_of(&mut self, func: &VFunc, d: u32) -> String {
        let mut args: Vec<String> = Vec::new();
        self.in_calls += 1;
        for param in &func.params {
            let arg = self.value(param, d, false);
            args.push(guard(&arg));
        }
        self.in_calls -= 1;
        if self.fault(Fault::ArgCount) {
            if args.is_empty() || self.rng.chance(50) {
                args.push("1".into());
            } else {
                args.pop();
            }
        }
        // `x.f(a)` is `f(x, a)`
        if !args.is_empty() && self.rng.chance(20) {
            let receiver = &args[0];
            let plain =
                receiver.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && receiver.starts_with(|c: char| c.is_ascii_alphabetic());
            let receiver = if plain { receiver.clone() } else { format!("({receiver})") };
            return format!("{receiver}.{}({})", func.name, args[1..].join(", "));
        }
        format!("{}({})", func.name, args.join(", "))
    }

    /// A statement of values of several registers.
    fn value_stmt(&mut self, out: &mut Vec<String>) {
        let d = 1 + self.rng.below(2) as u32;
        let may_nest = !(self.cx.nested || self.cx.inline || self.cx.depth > 1);
        let deep = self.cx.depth >= 3;
        // (what takes an enum apart, where one is in scope)
        if !self.kinds.is_empty() && !deep && self.rng.chance(30) && self.kind_stmt(out) {
            return;
        }
        match self.rng.weighted(&[20, 10, 7, 16, 12, 12, 8, if deep { 0 } else { 6 }, if may_nest { 7 } else { 0 }, 4]) {
            0 => self.value_let(out),
            1 => {
                // A let with no type: its value's
                let v = self.value_type(1);
                let value = self.value(&v, d, true);
                let name = self.fresh();
                out.push(self.line(format!("let {name} = {value}")));
                self.hold(&name, v, true);
            }
            2 => {
                // A let with no value, which is assigned whole before a part is
                let v = self.value_type(1);
                let name = self.fresh();
                let ty = self.type_text(&v);
                out.push(self.line(format!("let {name}: {ty}")));
                self.hold(&name, v.clone(), false);
                let at = self.held.len() - 1;
                let mut leaves = Vec::new();
                v.leaves(&mut Vec::new(), &mut leaves);
                if !leaves.is_empty() && self.fault(Fault::PartFirst) {
                    let (steps, t) = self.rng.pick(&leaves).clone();
                    let value = self.fits(t, 1);
                    out.push(self.line(format!("{} = {}", path_of(&name, &steps), value.s)));
                } else if self.rng.chance(40) {
                    let c = self.cond(1);
                    let a = self.value(&v, d, false);
                    let b = self.value(&v, d, false);
                    out.push(self.line(format!("if {} {{ {name} = {a} }} else {{ {name} = {b} }}", c.s)));
                } else {
                    let a = self.value(&v, d, false);
                    out.push(self.line(format!("{name} = {a}")));
                }
                if self.held.get(at).is_some_and(|h| h.name == name) {
                    self.held[at].assigned = true;
                }
            }
            3 => {
                // A variable, a global or a part that is several registers, assigned whole
                let mut targets: Vec<(String, V)> = Vec::new();
                for h in self.held_now() {
                    let mut parts = Vec::new();
                    h.v.parts(&mut Vec::new(), &mut parts);
                    targets.extend(parts.into_iter().map(|(steps, of)| (path_of(&h.name, &steps), of)));
                    targets.push((h.name, h.v));
                }
                if targets.is_empty() {
                    return self.value_let(out);
                }
                let (name, v) = self.rng.pick(&targets).clone();
                let value = self.value(&v, d, false);
                out.push(self.line(format!("{name} = {value}")));
            }
            4 => self.pattern_let(out),
            5 => self.pattern_set(out),
            6 => {
                // A call whose value nothing takes, or `_` does
                let mut found: Vec<VFunc> = self.vfuncs[..self.vcallable].to_vec();
                found.extend(self.vnested.iter().cloned());
                if found.is_empty() {
                    return self.value_let(out);
                }
                let func = self.rng.pick(&found).clone();
                let call = self.call_of(&func, 1);
                let taken = func.ret.is_some() && self.rng.chance(50);
                let text = if taken { format!("let _ = {call}") } else { call };
                out.push(self.line(text));
            }
            7 => {
                // A loop whose count is a length, or a part of a variable
                let name = self.name("i");
                // (a length is known, and the loop variable has its range)
                let mut counts: Vec<(String, T, Option<u64>)> = Vec::new();
                for h in self.held_now() {
                    if let V::Array(n, _) = &h.v {
                        counts.push((format!("{}.len", h.name), T::U32, Some(*n as u64)));
                    }
                    let mut leaves = Vec::new();
                    h.v.leaves(&mut Vec::new(), &mut leaves);
                    counts.extend(
                        leaves
                            .into_iter()
                            .filter(|(_, t)| matches!(t, T::U8 | T::U16))
                            .map(|(steps, t)| (format!("{} % 5", path_of(&h.name, &steps)), t, None)),
                    );
                }
                if counts.is_empty() {
                    return self.value_let(out);
                }
                let (count, t, bound) = self.rng.pick(&counts).clone();
                out.push(self.line(format!("for {name} in {count} {{")));
                let saved = self.enter_loop(None);
                let at = self.vars.len();
                self.vars.push(Var { name, t, bound, assigned: true, readonly: true, kept: false });
                let n = 1 + self.rng.below(2);
                self.block(n, out);
                self.vars.truncate(at);
                self.cx = saved;
                out.push(self.line("}"));
            }
            8 => self.nested_value_func(out),
            _ => {
                // An operator on a value that has none: only by mistake
                let held = self.held_now();
                if held.is_empty() || !self.fault(Fault::ValueOp) {
                    return self.value_let(out);
                }
                let a = self.rng.pick(&held).name.clone();
                let b = self.rng.pick(&held).name.clone();
                let name = self.fresh();
                let text = match self.rng.below(8) {
                    0 => format!("let {name} = {a} + {b}"),
                    1 => format!("let {name} = {a} == {b}"),
                    2 => format!("let {name} = -{a}"),
                    3 => format!("{a} += {b}"),
                    4 => format!("let {name} = {a} as u32"),
                    5 => format!("let {name} = {a} << 1"),
                    6 => format!("let {name} = !{a}"),
                    _ => format!("let {name} = {a} < 1"),
                };
                out.push(self.line(text));
            }
        }
    }

    /// `let v: T = value`.
    fn value_let(&mut self, out: &mut Vec<String>) {
        let d = 1 + self.rng.below(2) as u32;
        let v = self.value_type(1);
        let value = self.value(&v, d, false);
        let name = self.fresh();
        let ty = self.type_text(&v);
        out.push(self.line(format!("let {name}: {ty} = {value}")));
        self.hold(&name, v, true);
    }

    /// A pattern for the fields of a type, and the variables it declares:
    /// by position, or for a struct by name in any order; `_` takes a part
    /// and names nothing, and a part that has fields may have a pattern of
    /// its own.
    fn pattern(&mut self, fields: &[(Option<String>, V)], bound: &mut Vec<(String, V)>) -> String {
        let by_name = fields.iter().all(|(name, _)| name.is_some()) && (fields.len() == 1 || self.rng.chance(50));
        let mut parts: Vec<String> = Vec::new();
        for (name, of) in fields {
            let inner = match of {
                V::Fields(inner) if self.rng.chance(40) => Some(inner.clone()),
                _ => None,
            };
            let variable = if let (Some(inner), false) = (inner, by_name) {
                self.pattern(&inner, bound)
            } else if self.rng.chance(15) {
                "_".to_string()
            } else {
                let variable = self.fresh();
                bound.push((variable.clone(), of.clone()));
                variable
            };
            parts.push(match name {
                Some(field) if by_name => format!("{field}: {variable}"),
                _ => variable,
            });
        }
        if by_name {
            for i in (1..parts.len()).rev() {
                let j = self.rng.below(i + 1);
                parts.swap(i, j);
            }
        }
        if self.fault(Fault::Pattern) {
            match self.rng.below(4) {
                0 if parts.len() > 1 => {
                    parts.pop();
                }
                1 => parts.push(self.name("v")),
                2 => parts.push("nope: _".into()),
                _ => {
                    let again = parts[0].clone();
                    parts.push(again);
                }
            }
        }
        format!("({})", parts.join(", "))
    }

    /// `let (a, b) = value`: a variable for each part.
    fn pattern_let(&mut self, out: &mut Vec<String>) {
        let mut v = self.value_type(1);
        if !matches!(v, V::Fields(_)) {
            let other = self.part_type(0);
            v = V::Fields(vec![(None, v), (None, other)]);
        }
        let V::Fields(fields) = v.clone() else { return };
        // The type is the value's own, or written after the pattern
        let typed = self.rng.chance(50);
        let value = self.value(&v, 1, typed);
        let mut bound = Vec::new();
        let pattern = self.pattern(&fields, &mut bound);
        let annotation = if typed { String::new() } else { format!(": {}", self.type_text(&v)) };
        out.push(self.line(format!("let {pattern}{annotation} = {value}")));
        for (name, of) in bound {
            self.hold(&name, of, true);
        }
    }

    /// `(a, b) = value`: variables assigned together; with themselves in
    /// another order, a swap.
    fn pattern_set(&mut self, out: &mut Vec<String>) {
        // (a pattern assigns variables: a field or an element only by mistake)
        let parts = self.fault(Fault::Pattern);
        let mut targets: Vec<(String, V)> =
            self.targets().into_iter().filter(|v| parts || !v.name.contains(['.', '['])).map(|v| (v.name, V::One(v.t))).collect();
        targets.extend(self.held_now().into_iter().map(|h| (h.name, h.v)));
        if targets.len() < 2 {
            return self.value_let(out);
        }
        // Variables of one type change places
        if self.rng.chance(35) {
            let (a, v) = self.rng.pick(&targets).clone();
            let others: Vec<String> = targets.iter().filter(|(name, of)| *of == v && *name != a).map(|(name, _)| name.clone()).collect();
            if !others.is_empty() {
                let b = self.rng.pick(&others).clone();
                out.push(self.line(format!("({a}, {b}) = ({b}, {a})")));
                return;
            }
        }
        let count = 2 + self.rng.below(2);
        let mut picked: Vec<(String, V)> = Vec::new();
        for _ in 0..count {
            // (`_` takes a part and assigns nothing)
            if self.rng.chance(10) {
                let t = self.any_type();
                picked.push(("_".to_string(), V::One(t)));
                continue;
            }
            let target = self.rng.pick(&targets).clone();
            if parts || !picked.iter().any(|(name, _)| *name == target.0) {
                picked.push(target);
            }
        }
        if picked.len() < 2 {
            return self.value_let(out);
        }
        let names: Vec<String> = picked.iter().map(|(name, _)| name.clone()).collect();
        let turns = picked.iter().all(|(name, v)| *v == picked[0].1 && name != "_");
        let value = if turns && self.rng.chance(50) {
            let mut turned = names.clone();
            turned.rotate_left(1);
            format!("({})", turned.join(", "))
        } else {
            let v = V::Fields(picked.iter().map(|(_, v)| (None, v.clone())).collect());
            self.value(&v, 1, false)
        };
        out.push(self.line(format!("({}) = {value}", names.join(", "))));
    }

    /// A function in a body that takes or gives values of several registers.
    fn nested_value_func(&mut self, out: &mut Vec<String>) {
        let name = self.name("n");
        let mut params: Vec<(String, V)> = Vec::new();
        for _ in 0..self.rng.below(3) {
            let param = self.name("p");
            let v = self.param_type();
            params.push((param, v));
        }
        let ret = match self.rng.below(10) {
            0 | 1 => None,
            2 | 3 => Some(V::One(self.any_type())),
            _ => Some(self.result_type()),
        };
        let func = VFunc { name: name.clone(), params: params.iter().map(|(_, v)| v.clone()).collect(), ret: ret.clone() };
        let saved_cx = std::mem::take(&mut self.cx);
        let saved_ret = self.ret;
        let saved_vret = self.vret.take();
        let saved_vars = self.vars.clone();
        let saved_held = self.held.clone();
        let saved_pending = std::mem::take(&mut self.pending);
        self.cx.nested = true;
        self.cx.inline = saved_cx.inline;
        self.cx.depth = saved_cx.depth;
        // (what has no value where the function is declared is not its to use)
        self.vars.retain(|v| v.assigned);
        self.held.retain(|h| h.assigned);
        let mut shown = Vec::new();
        for (param, v) in &params {
            shown.push(format!("{param}: {}", self.type_text(v)));
            self.hold(param, v.clone(), true);
        }
        let head = format!("func {name}({})", shown.join(", "));
        self.given_body(&head, &ret, out);
        let late = std::mem::replace(&mut self.pending, saved_pending);
        self.pending.extend(late);
        self.vars = saved_vars;
        self.held = saved_held;
        self.cx = saved_cx;
        self.ret = saved_ret;
        self.vret = saved_vret;
        self.vnested.push(func);
    }

    /// A function's body after its head, whatever it gives.
    fn given_body(&mut self, head: &str, ret: &Option<V>, out: &mut Vec<String>) {
        match ret {
            None => {
                self.ret = T::Unit;
                self.vret = None;
                self.body(head, T::Unit, out);
            }
            Some(V::One(t)) => {
                self.ret = *t;
                self.vret = None;
                self.body(head, *t, out);
            }
            Some(v) => {
                self.ret = T::Unit;
                self.vret = Some(v.clone());
                self.value_body(head, v, out);
                self.vret = None;
            }
        }
    }

    /// A function's body after its head, where it gives a value of several
    /// registers: an arrow and the value, a block that returns it, or the
    /// fields of a struct as named results, each a variable with no value
    /// at first.
    fn value_body(&mut self, head: &str, ret: &V, out: &mut Vec<String>) {
        let d = 1 + self.rng.below(2) as u32;
        if self.rng.chance(30) {
            let value = self.value(ret, d, false);
            let ty = self.result_text(ret);
            out.push(self.line(format!("{head} -> {ty} => {value}")));
            return;
        }
        let count = 1 + self.rng.below(4);
        let (vars, nested) = (self.vars.len(), self.nested.len());
        let (held, vnested) = (self.held.len(), self.vnested.len());
        // (a result's name is no other variable's)
        let taken: Vec<String> = self.vars.iter().map(|v| v.name.clone()).chain(self.held.iter().map(|h| h.name.clone())).collect();
        let results: Option<Vec<(String, V)>> = match ret {
            V::Fields(fields)
                if ret.named() && fields.len() > 1 && fields.iter().all(|(name, _)| name.as_ref().is_some_and(|n| !taken.contains(n))) =>
            {
                Some(fields.iter().map(|(name, of)| (name.clone().unwrap_or_default(), of.clone())).collect())
            }
            _ => None,
        };
        if let (Some(results), true) = (results, self.rng.chance(40)) {
            let written = self.structure(ret);
            out.push(self.line(format!("{head} -> {written} {{")));
            self.indent += 1;
            for (name, of) in &results {
                self.hold(name, of.clone(), false);
                if !self.fault(Fault::NoReturn) {
                    let value = self.value(of, d, false);
                    out.push(self.line(format!("{name} = {value}")));
                    if let Some(v) = self.vars.iter_mut().rev().find(|v| v.name == *name) {
                        v.assigned = true;
                    }
                    if let Some(h) = self.held.iter_mut().rev().find(|h| h.name == *name) {
                        h.assigned = true;
                    }
                }
            }
            self.indent -= 1;
            self.block(count, out);
        } else {
            let ty = self.result_text(ret);
            out.push(self.line(format!("{head} -> {ty} {{")));
            self.indent += 1;
            self.cx.depth += 1;
            for _ in 0..count {
                self.stmt(out);
            }
            if !self.fault(Fault::NoReturn) {
                let value = self.value(ret, d, false);
                out.push(self.line(format!("return {value}")));
            }
            self.cx.depth -= 1;
            self.indent -= 1;
        }
        self.vars.truncate(vars);
        self.nested.truncate(nested);
        self.held.truncate(held);
        self.vnested.truncate(vnested);
        out.push(self.line("}"));
    }

    /// A global of several registers: its value is constants.
    fn value_global(&mut self) -> String {
        let name = self.name("g");
        self.cx = Cx { constant: true, ..Cx::default() };
        let v = self.value_type(1);
        let export = if self.rng.chance(25) { "export " } else { "" };
        let text = if self.rng.chance(70) {
            let value = self.value(&v, 1, false);
            let ty = self.type_text(&v);
            format!("{export}global {name}: {ty} = {value}")
        } else {
            let value = self.value(&v, 1, true);
            format!("{export}global {name} = {value}")
        };
        self.cx = Cx::default();
        self.held_globals.push(Held { name, v, assigned: true });
        text
    }

    fn value_signature(&mut self) -> (VFunc, Vec<String>) {
        let name = self.name("f");
        let count = self.rng.weighted(&[1, 4, 4, 2]);
        let mut params = Vec::new();
        let mut names = Vec::new();
        for _ in 0..count {
            params.push(self.param_type());
            names.push(self.name("a"));
        }
        let ret = match self.rng.below(10) {
            0 => None,
            1..=3 => Some(V::One(self.any_type())),
            _ => Some(self.result_type()),
        };
        (VFunc { name, params, ret }, names)
    }

    /// A function of the module that takes or gives values of several
    /// registers. It may call the ones before it, and every function of
    /// numbers alone.
    fn value_function(&mut self, index: usize, names: &[String]) -> String {
        let func = self.vfuncs[index].clone();
        let inline = self.rng.chance(25);
        self.cx = Cx { inline, ..Cx::default() };
        self.vars.clear();
        self.nested.clear();
        self.pending.clear();
        self.held.clear();
        self.vnested.clear();
        self.callable = self.funcs.len();
        self.vcallable = index;
        let mut shown = Vec::new();
        for (v, name) in func.params.iter().zip(names) {
            shown.push(format!("{name}: {}", self.type_text(v)));
            self.hold(name, v.clone(), true);
        }
        let export = match self.rng.below(10) {
            0 | 1 => "export ".to_string(),
            2 => format!("export \"x{}\" ", func.name),
            _ => String::new(),
        };
        let inline = if inline { "inline " } else { "" };
        let head = format!("{export}{inline}func {}({})", func.name, shown.join(", "));
        let mut out = Vec::new();
        self.given_body(&head, &func.ret, &mut out);
        self.vret = None;
        out.join("\n")
    }
}
