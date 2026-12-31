//! The types a value can have. A type is interned: two types are the same
//! type exactly when their ids are equal.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TyId(u32);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TyKind {
    /// What a refused expression has: it fits wherever it is used, so one
    /// mistake is one error, and it is never shown.
    Error,
    /// `()`: no value
    Unit,
    Bool,
    /// `bound` is the N of `u32#N`: the values are 0 to N - 1.
    Int {
        bits: u16,
        signed: bool,
        bound: Option<u64>,
    },
    F32,
    F64,
}

/// The wasm value a scalar is held as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValType {
    I32,
    I64,
    F32,
    F64,
}

impl ValType {
    pub fn text(self) -> &'static str {
        match self {
            ValType::I32 => "i32",
            ValType::I64 => "i64",
            ValType::F32 => "f32",
            ValType::F64 => "f64",
        }
    }
}

#[derive(Debug)]
pub struct Types {
    kinds: Vec<TyKind>,
    ids: HashMap<TyKind, TyId>,
}

impl TyId {
    pub const ERROR: TyId = TyId(0);
    pub const UNIT: TyId = TyId(1);
    pub const BOOL: TyId = TyId(2);
    pub const I8: TyId = TyId(3);
    pub const I16: TyId = TyId(4);
    pub const I32: TyId = TyId(5);
    pub const I64: TyId = TyId(6);
    pub const U8: TyId = TyId(7);
    pub const U16: TyId = TyId(8);
    pub const U32: TyId = TyId(9);
    pub const U64: TyId = TyId(10);
    pub const F32: TyId = TyId(11);
    pub const F64: TyId = TyId(12);
}

impl Default for Types {
    fn default() -> Types {
        let mut types = Types { kinds: Vec::new(), ids: HashMap::new() };
        let int = |bits, signed| TyKind::Int { bits, signed, bound: None };
        // In the order of the constants above
        for kind in [
            TyKind::Error,
            TyKind::Unit,
            TyKind::Bool,
            int(8, true),
            int(16, true),
            int(32, true),
            int(64, true),
            int(8, false),
            int(16, false),
            int(32, false),
            int(64, false),
            TyKind::F32,
            TyKind::F64,
        ] {
            types.intern(kind);
        }
        types
    }
}

impl Types {
    pub fn intern(&mut self, kind: TyKind) -> TyId {
        if let Some(&id) = self.ids.get(&kind) {
            return id;
        }
        let id = TyId(self.kinds.len() as u32);
        self.kinds.push(kind.clone());
        self.ids.insert(kind, id);
        id
    }

    pub fn kind(&self, ty: TyId) -> &TyKind {
        &self.kinds[ty.0 as usize]
    }

    /// The primitive type of a name, if it is one this compiler has.
    pub fn primitive(name: &str) -> Option<TyId> {
        Some(match name {
            "bool" => TyId::BOOL,
            "i8" => TyId::I8,
            "i16" => TyId::I16,
            "i32" => TyId::I32,
            "i64" => TyId::I64,
            "u8" => TyId::U8,
            "u16" => TyId::U16,
            "u32" => TyId::U32,
            "u64" => TyId::U64,
            "f32" => TyId::F32,
            "f64" => TyId::F64,
            _ => return None,
        })
    }

    pub fn is_int(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Int { .. })
    }
    pub fn is_float(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::F32 | TyKind::F64)
    }
    pub fn is_number(&self, ty: TyId) -> bool {
        self.is_int(ty) || self.is_float(ty)
    }

    /// (bits, signed) of an integer type.
    pub fn int(&self, ty: TyId) -> Option<(u16, bool)> {
        match self.kind(ty) {
            TyKind::Int { bits, signed, .. } => Some((*bits, *signed)),
            _ => None,
        }
    }

    pub fn bound(&self, ty: TyId) -> Option<u64> {
        match self.kind(ty) {
            TyKind::Int { bound, .. } => *bound,
            _ => None,
        }
    }

    /// The type without its range: `u32` for `u32#6`.
    pub fn base(&mut self, ty: TyId) -> TyId {
        match *self.kind(ty) {
            TyKind::Int { bits, signed, bound: Some(_) } => self.intern(TyKind::Int { bits, signed, bound: None }),
            _ => ty,
        }
    }

    /// `base#bound`, or the base where the bound is all of it.
    pub fn ranged(&mut self, base: TyId, bound: u64) -> TyId {
        match *self.kind(base) {
            TyKind::Int { bits, signed: false, .. } => {
                let all = bits < 64 && bound >= 1u64 << bits;
                self.intern(TyKind::Int { bits, signed: false, bound: if all { None } else { Some(bound) } })
            }
            _ => base,
        }
    }

    /// The least and the most an integer type holds.
    pub fn int_range(&self, ty: TyId) -> Option<(i128, i128)> {
        match *self.kind(ty) {
            TyKind::Int { bound: Some(n), .. } => Some((0, n as i128 - 1)),
            TyKind::Int { bits, signed: true, .. } => Some((-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)),
            TyKind::Int { bits, signed: false, .. } => Some((0, (1i128 << bits) - 1)),
            _ => None,
        }
    }

    /// Whether a value of `from` is a value of `to` with nothing written: the
    /// same type, or a number that widens within its kind (reference 2.10).
    pub fn widens(&self, from: TyId, to: TyId) -> bool {
        if from == to || from == TyId::ERROR || to == TyId::ERROR {
            return true;
        }
        match (self.kind(from), self.kind(to)) {
            (TyKind::F32, TyKind::F64) => true,
            (TyKind::Int { bits: fb, signed: fs, bound: fbound }, TyKind::Int { bits: tb, signed: ts, bound: tbound }) => {
                // A range fits any integer type that holds all of it
                if let Some(n) = fbound {
                    let most = *n as i128 - 1;
                    let (_, to_most) = self.int_range(to).unwrap();
                    return most <= to_most;
                }
                if tbound.is_some() {
                    return false;
                }
                match (fs, ts) {
                    (false, false) | (true, true) => fb <= tb,
                    (false, true) => fb < tb,
                    (true, false) => false,
                }
            }
            _ => false,
        }
    }

    pub fn val_type(&self, ty: TyId) -> Option<ValType> {
        Some(match self.kind(ty) {
            TyKind::Bool => ValType::I32,
            TyKind::Int { bits, .. } => {
                if *bits <= 32 {
                    ValType::I32
                } else {
                    ValType::I64
                }
            }
            TyKind::F32 => ValType::F32,
            TyKind::F64 => ValType::F64,
            TyKind::Unit | TyKind::Error => return None,
        })
    }

    /// The type as a message shows it.
    pub fn show(&self, ty: TyId) -> String {
        match self.kind(ty) {
            TyKind::Error => "?".into(),
            TyKind::Unit => "()".into(),
            TyKind::Bool => "bool".into(),
            TyKind::F32 => "f32".into(),
            TyKind::F64 => "f64".into(),
            TyKind::Int { bits, signed, bound } => {
                let name = format!("{}{bits}", if *signed { 'i' } else { 'u' });
                match bound {
                    Some(n) => format!("{name}#{n}"),
                    None => name,
                }
            }
        }
    }

    /// The type with its article: `an i32`, `an f64`, `a u64`.
    pub fn show_a(&self, ty: TyId) -> String {
        let shown = self.show(ty);
        format!("{} {shown}", article_for(&shown))
    }
}

fn article_for(shown: &str) -> &'static str {
    // an i32, an f64 (an "eff"), a u8, a bool
    if shown.starts_with('i') || shown.starts_with('f') {
        "an"
    } else {
        "a"
    }
}
