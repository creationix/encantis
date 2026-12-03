//! Types: interned, compared by id (docs/compiler-design.md, 5.3).

use num_bigint::BigInt;
use rustc_hash::FxHashMap;

use crate::konst::FloatConst;

/// A type: an index into the program's `Types`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntTy {
    pub bits: u16,
    pub signed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatTy {
    F32,
    F64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeData {
    /// The type of an expression that was refused: it fits everywhere, and
    /// no message ever prints it
    Error,
    /// `()`: no value
    Unit,
    Bool,
    Int(IntTy),
    Float(FloatTy),
    /// An integer constant with no type of its own, `int(300)`: the number
    /// checked against the type it meets
    IntConst(BigInt),
    /// A float constant with no type of its own, `float(1.5)`
    FloatConst(FloatConst),
    /// Constants with no type whose value is not known when the program is
    /// compiled: `if c { 1 } else { 2 }`. Like a constant, it takes the type
    /// it meets.
    Untyped { float: bool },
    /// Several values, by position: a function's results
    Tuple(Box<[TypeId]>),
}

/// The program's types
#[derive(Clone, Debug)]
pub struct Types {
    data: Vec<TypeData>,
    map: FxHashMap<TypeData, TypeId>,
}

impl Types {
    pub const ERROR: TypeId = TypeId(0);
    pub const UNIT: TypeId = TypeId(1);
    pub const BOOL: TypeId = TypeId(2);
    pub const I8: TypeId = TypeId(3);
    pub const I16: TypeId = TypeId(4);
    pub const I32: TypeId = TypeId(5);
    pub const I64: TypeId = TypeId(6);
    pub const U8: TypeId = TypeId(7);
    pub const U16: TypeId = TypeId(8);
    pub const U32: TypeId = TypeId(9);
    pub const U64: TypeId = TypeId(10);
    pub const F32: TypeId = TypeId(11);
    pub const F64: TypeId = TypeId(12);

    pub fn new() -> Types {
        let mut types = Types { data: Vec::new(), map: FxHashMap::default() };
        let fixed = [
            TypeData::Error,
            TypeData::Unit,
            TypeData::Bool,
            TypeData::Int(IntTy { bits: 8, signed: true }),
            TypeData::Int(IntTy { bits: 16, signed: true }),
            TypeData::Int(IntTy { bits: 32, signed: true }),
            TypeData::Int(IntTy { bits: 64, signed: true }),
            TypeData::Int(IntTy { bits: 8, signed: false }),
            TypeData::Int(IntTy { bits: 16, signed: false }),
            TypeData::Int(IntTy { bits: 32, signed: false }),
            TypeData::Int(IntTy { bits: 64, signed: false }),
            TypeData::Float(FloatTy::F32),
            TypeData::Float(FloatTy::F64),
        ];
        for d in fixed {
            types.intern(d);
        }
        types
    }

    pub fn intern(&mut self, data: TypeData) -> TypeId {
        if let Some(&id) = self.map.get(&data) {
            return id;
        }
        let id = TypeId(self.data.len() as u32);
        self.data.push(data.clone());
        self.map.insert(data, id);
        id
    }

    pub fn get(&self, id: TypeId) -> &TypeData {
        &self.data[id.0 as usize]
    }

    pub fn int(&mut self, bits: u16, signed: bool) -> TypeId {
        self.intern(TypeData::Int(IntTy { bits, signed }))
    }

    /// A primitive type by its name: `u8`, `i32`, `f64`, `bool`
    pub fn primitive(&mut self, name: &str) -> Option<TypeId> {
        Some(match name {
            "bool" => Types::BOOL,
            "f32" => Types::F32,
            "f64" => Types::F64,
            _ => {
                let signed = name.starts_with('i');
                if !(signed || name.starts_with('u')) {
                    return None;
                }
                let bits: u16 = name[1..].parse().ok()?;
                if !matches!(bits, 8 | 16 | 32 | 64 | 128 | 256 | 512) {
                    return None;
                }
                self.int(bits, signed)
            }
        })
    }

    pub fn is_error(&self, id: TypeId) -> bool {
        matches!(self.get(id), TypeData::Error)
    }

    pub fn as_int(&self, id: TypeId) -> Option<IntTy> {
        match self.get(id) {
            TypeData::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_float(&self, id: TypeId) -> Option<FloatTy> {
        match self.get(id) {
            TypeData::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// A number type: an integer or a float
    pub fn is_numeric(&self, id: TypeId) -> bool {
        matches!(self.get(id), TypeData::Int(_) | TypeData::Float(_))
    }

    /// A constant with no type of its own
    pub fn is_untyped(&self, id: TypeId) -> bool {
        matches!(self.get(id), TypeData::IntConst(_) | TypeData::FloatConst(_) | TypeData::Untyped { .. })
    }

    /// Whether a message may print this type: never one with an error in it
    pub fn contains_error(&self, id: TypeId) -> bool {
        match self.get(id) {
            TypeData::Error => true,
            TypeData::Tuple(parts) => parts.iter().any(|&p| self.contains_error(p)),
            _ => false,
        }
    }

    /// How a message writes the type: `u8`, `int(300)`, `(i32, u64)`
    pub fn display(&self, id: TypeId) -> String {
        match self.get(id) {
            TypeData::Error => "{error}".to_string(),
            TypeData::Unit => "()".to_string(),
            TypeData::Bool => "bool".to_string(),
            TypeData::Int(i) => format!("{}{}", if i.signed { 'i' } else { 'u' }, i.bits),
            TypeData::Float(FloatTy::F32) => "f32".to_string(),
            TypeData::Float(FloatTy::F64) => "f64".to_string(),
            TypeData::IntConst(v) => format!("int({v})"),
            TypeData::FloatConst(f) => format!("float({})", f.display()),
            TypeData::Untyped { float: false } => "int".to_string(),
            TypeData::Untyped { float: true } => "float".to_string(),
            TypeData::Tuple(parts) => {
                let parts: Vec<String> = parts.iter().map(|&p| self.display(p)).collect();
                format!("({})", parts.join(", "))
            }
        }
    }
}

impl Default for Types {
    fn default() -> Self {
        Types::new()
    }
}

/// What an implicit conversion takes at run time
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Conversion {
    /// Nothing: the value is already held as the type holds it
    Nothing,
    /// An integer of 32 bits or fewer to a 64-bit one
    ExtendI32 { signed: bool },
    /// An integer to a float
    IntToFloat { from: IntTy, to: FloatTy },
    /// `f32` to `f64`
    PromoteF32,
    /// A 64-bit integer to its low 32 bits: never implicit, the count of a
    /// shift of a 32-bit value
    WrapI64,
}

impl Types {
    /// The implicit conversion from one type to another, if there is one
    /// (reference 2.10, "Every Implicit Conversion"). Constants with no type
    /// are not here: whether one is a value of a type depends on its value.
    pub fn convert(&self, from: TypeId, to: TypeId) -> Option<Conversion> {
        if from == to {
            return Some(Conversion::Nothing);
        }
        match (self.get(from), self.get(to)) {
            (TypeData::Error, _) | (_, TypeData::Error) => Some(Conversion::Nothing),
            (TypeData::Int(a), TypeData::Int(b)) => {
                let holds = if a.signed == b.signed { b.bits >= a.bits } else { !a.signed && b.signed && b.bits > a.bits };
                if !holds || b.bits > 64 {
                    return None;
                }
                Some(if a.bits <= 32 && b.bits == 64 { Conversion::ExtendI32 { signed: a.signed } } else { Conversion::Nothing })
            }
            (TypeData::Int(a), TypeData::Float(f)) => {
                let fits = match f {
                    FloatTy::F32 => a.bits <= 16,
                    FloatTy::F64 => a.bits <= 32,
                };
                fits.then_some(Conversion::IntToFloat { from: *a, to: *f })
            }
            (TypeData::Float(FloatTy::F32), TypeData::Float(FloatTy::F64)) => Some(Conversion::PromoteF32),
            _ => None,
        }
    }

    /// The type two operand types meet at: the one that holds the other
    pub fn join(&self, a: TypeId, b: TypeId) -> Option<TypeId> {
        if self.convert(a, b).is_some() {
            Some(b)
        } else if self.convert(b, a).is_some() {
            Some(a)
        } else {
            None
        }
    }
}
