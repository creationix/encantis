//! The types a value can have. A type is interned: two ids are equal exactly
//! when the types are written alike, names included. A name is the type it
//! names (reference 2.11), so two types are the same type when they are
//! equal with every name taken out (`same`, `plain`). A brand is a name
//! that is a type of its own (reference 2.13): it is never taken out, and
//! what it is held in, its size and its layout are its type's (`kind`).
//!
//! What a type is made of is known when it is interned, so what is asked of
//! it (its registers, its size, what it counts) is computed then from its
//! parts' answers: no walk here goes as deep as a type nests.

use std::collections::HashMap;

use num_bigint::BigInt;

use super::amount::{Amount, Ends, FloatStep, Side, Step};
use super::consts::LitSet;
use super::count::{Answer, Count};
use super::hir::FuncId;
use crate::syntax::ast::BinOp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TyId(u32);

/// Whether a name makes a type of its own (reference 2.13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Brand {
    /// The type is the one it names
    No,
    /// `type Name = brand T`: the number of the declaration, which tells
    /// the brands of one name of two modules apart. Another module may have
    /// a name of its own for it.
    Declared(u32),
    /// What a generic type whose body is a brand gives for a list of
    /// arguments, which the type holds as a tuple: the number of the generic
    /// type, and that tuple. A function given is a unit made with it, and a
    /// number is as many units as it is more than the least one that a type
    /// has (`BELOW`).
    Applied(u32, TyId),
    /// `[Name]T`: the brand is what indexes the table
    Table(TyId),
}

/// So far below 0 lies the least number of a type.
const BELOW: u64 = 1 << 63;

/// A part of a type (`Types::has`).
pub enum Has<'t> {
    Type(TyId),
    Number(&'t Count),
    Func(FuncId),
}

/// What a type stands in for inside itself: a declared type by its number,
/// or an application of a generic type by its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Itself {
    Declared(u32),
    Applied(u32),
}

/// What a type is known by that another module may have one of under the
/// same name: a brand that is declared, one that a generic type gives, by
/// the number of either, and a function that a type is made with.
pub enum Home {
    Declared(u32),
    Applied(u32),
    Func(FuncId),
}

/// What a generic type whose body is a brand is given.
pub enum BrandArg {
    Type(TyId),
    Func(FuncId, String),
    Number(Side),
}

/// What a type parameter is declared to be (reference 8.3): what every type
/// given for it can do. The classes nest: `int` and `float` include `ord`,
/// which includes `eq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Eq,
    Ord,
    Int,
    Float,
}

impl Class {
    pub fn named(name: &str) -> Option<Class> {
        Some(match name {
            "eq" => Class::Eq,
            "ord" => Class::Ord,
            "int" => Class::Int,
            "float" => Class::Float,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Class::Eq => "eq",
            Class::Ord => "ord",
            Class::Int => "int",
            Class::Float => "float",
        }
    }

    /// Whether every type of this class is of the other too.
    pub fn includes(self, other: Class) -> bool {
        self == other || other == Class::Eq || (other == Class::Ord && self != Class::Eq)
    }

    /// The one of two classes that includes the other. None for `int` and
    /// `float`: no type is of both.
    pub fn both(self, other: Class) -> Option<Class> {
        [(self, other), (other, self)].into_iter().find(|(a, b)| a.includes(*b)).map(|(a, _)| a)
    }

    /// The number types a parameter of the class may be, in the order a
    /// message names the first that does not do. None where the class says
    /// nothing of numbers: it may be a pointer, or a bool.
    pub fn numbers(self) -> Option<&'static [TyId]> {
        match self {
            Class::Int => Some(&[TyId::I8, TyId::I16, TyId::I32, TyId::I64, TyId::U8, TyId::U16, TyId::U32, TyId::U64]),
            Class::Float => Some(&[TyId::F32, TyId::F64]),
            Class::Eq | Class::Ord => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TyKind {
    /// What a refused expression has: it fits wherever it is used, so one
    /// mistake is one error, and it is never shown.
    Error,
    /// What an expression has whose type the numbers of a generic decide, in
    /// the look at its declaration, where neither type accepts all that the
    /// other does. It fits wherever it is used, as what is refused does,
    /// but nothing is wrong with it: what is made of it is not known either.
    Unsure,
    /// An address or a slice there that a proof gave which the numbers of the
    /// generic decide: `&s[n]` after `s.len > 4`. It is one where they prove
    /// it, and an optional one where they do not. So it is taken for either:
    /// it is what it is of, and a place that has it takes a none too.
    Either(TyId),
    Bool,
    /// `bound` is the N of `u32#N`: the values are 0 to N - 1.
    Int {
        bits: u16,
        signed: bool,
        bound: Option<Count>,
    },
    F32,
    F64,
    /// A tuple, and with names a struct: its fields in order
    Tuple(Fields),
    /// `[N]T`, held by value
    Array {
        len: Count,
        elem: TyId,
    },
    /// `type Name = T`: the type `of`, which a message shows by its name.
    /// A brand is a type of its own that is held as `of` is. (That of an
    /// application has the name of the generic type, and a table none.)
    Named {
        name: String,
        of: TyId,
        brand: Brand,
    },
    /// An enum: its variants in order (reference 2.9). Two enums are one
    /// type when their variants are written alike.
    Enum(Vec<Variant>),
    /// The type of a literal that has met no concrete type yet, as a part
    /// of a tuple or an array (`(1, x)` is an `(int(1), u8)`). Alone it is
    /// `hir::Ty::Lit`, and no variable has it.
    Lit(LitSet),
    /// The address of a literal that has met no type yet, `&5` or
    /// `&(&1, x)`: the pointer, or the slice, that it would be of the
    /// literal as it is written. It is a literal as what it points to is:
    /// nothing is laid out for it before it meets the type of its place, or
    /// takes its default where nothing gives it one.
    Unlaid(TyId),
    /// `*T`, `*mut T`: the address of one `T`. Of an array, `*[N]T`, the
    /// address of its N elements.
    Pointer {
        mutable: bool,
        to: TyId,
    },
    /// `[*]T`, `[*]mut T`: the address of elements whose number nothing says
    Many {
        mutable: bool,
        to: TyId,
    },
    /// `*[!]T`: the address of elements that a zero ends, read-only
    Terminated {
        elem: TyId,
    },
    /// `[]T`, `[]mut T`: an address and a length, in two registers
    Slice {
        mutable: bool,
        of: TyId,
    },
    /// `?*T`, `?[]T`: a pointer or a slice, or none, which is the address 0
    /// (reference 2.5). It is held and laid out as what it is of, and is
    /// a kind of its own, so that nothing reads through one that may be
    /// none.
    Optional(TyId),
    /// `(A, B) -> R`: a function, by the types of what it takes and gives.
    /// The names written for them are only shown. No program makes a value
    /// of one (reference, Function Types and Pointers): where one is
    /// declared it is an `i32`.
    Func {
        params: Fields,
        results: Fields,
    },
    /// The type of a `none` that has met no type yet, as a part of a literal
    /// or the value of a branch: it takes the type of what it is given to,
    /// or the one the values beside it agree on, and no variable has it.
    None,
    /// A declared type that is named inside itself, behind a pointer or a
    /// slice: `type Node = (next: *Node)`. It is the type the declaration
    /// names once that is resolved (`Types::close`), and nothing asks what
    /// it holds before. An application of a generic type that is named
    /// inside itself is one too: `of` tells it from another of its name.
    Rec {
        name: String,
        of: Itself,
    },
    /// A generic type made with functions (reference 8.5), `Tally(u32,
    /// exact)`, under its name: held as `of` is, and one type with what is
    /// written alike and made with no function, or with the same ones.
    Made {
        of: TyId,
        with: Vec<(FuncId, String)>,
    },
    /// A type parameter where the body of its generic is checked for every
    /// type it may be given (reference 8.3): a type of its own that does
    /// what its class says, and that nothing else is known of, its size
    /// neither. `of` is which generic it is a parameter of.
    Param {
        name: String,
        class: Option<Class>,
        of: u32,
    },
}

/// A variant of an enum. Its tag is its place among them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Variant {
    pub name: String,
    /// Of a payload variant: the struct of its fields, a `Tuple`
    pub payload: Option<TyId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Field {
    pub name: Option<String>,
    pub ty: TyId,
}

/// The fields of a tuple or a struct, and how they lie in memory (reference
/// 9.6): packed, each where the one before it ends, or as wasm32's C lays
/// them out (`type T = extern (...)`), each at the next multiple of its
/// alignment. In registers the two are alike.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Fields {
    list: Vec<Field>,
    pub aligned: bool,
}

impl std::ops::Deref for Fields {
    type Target = [Field];
    fn deref(&self) -> &[Field] {
        &self.list
    }
}

impl std::ops::DerefMut for Fields {
    fn deref_mut(&mut self) -> &mut [Field] {
        &mut self.list
    }
}

/// No fields: of what is no struct.
impl Default for &Fields {
    fn default() -> Self {
        static NONE: Fields = Fields { list: Vec::new(), aligned: false };
        &NONE
    }
}

// (by reference alone. Who makes a struct type out of another of them does
// it with `Fields::with` or `Fields::of`, which keep how it lies, and
// `Fields::packed` is for a new one. A copy that forgot which of the two it
// had would read an extern struct at the places of a packed one)
impl<'a> IntoIterator for &'a Fields {
    type Item = &'a Field;
    type IntoIter = std::slice::Iter<'a, Field>;
    fn into_iter(self) -> Self::IntoIter {
        self.list.iter()
    }
}

impl Fields {
    /// The fields of a new struct: a literal's, the results of a function,
    /// a type that is written.
    pub fn packed(list: Vec<Field>) -> Fields {
        Fields { list, aligned: false }
    }

    /// The fields of a new extern struct, `type T = extern (...)`.
    pub fn aligned(list: Vec<Field>) -> Fields {
        Fields { list, aligned: true }
    }

    /// Where a part of this alignment starts that comes after `end` bytes.
    fn next(&self, end: u64, align: u8) -> u64 {
        if self.aligned {
            end.div_ceil(align as u64).saturating_mul(align as u64)
        } else {
            end
        }
    }

    /// Whether as many fields lie in memory the same way.
    fn laid_as(&self, other: &Fields) -> bool {
        self.aligned == other.aligned && self.len() == other.len()
    }

    /// The same fields with other types, laid out the same way.
    pub fn with(&self, mut ty: impl FnMut(&Field) -> TyId) -> Fields {
        self.of(self.list.iter().map(|f| Field { name: f.name.clone(), ty: ty(f) }).collect())
    }

    /// Other fields, laid out the way these are.
    pub fn of(&self, list: Vec<Field>) -> Fields {
        Fields { list, aligned: self.aligned }
    }
}

/// What is known of a type from its parts.
#[derive(Clone, Copy, Debug)]
struct Facts {
    /// The type with the names taken off it: what `kind` reads
    bare: TyId,
    /// The type with every name in it taken out
    plain: TyId,
    /// The type with every range in it taken off: what a variable holds
    unranged: TyId,
    /// The wasm values a value of it is held in
    registers: u64,
    /// Its bytes in memory: none where each instance has its own, as a type
    /// parameter is in it by value (`Types::sizes`)
    size: Option<u64>,
    /// The same with one byte for each such parameter, for what tells the
    /// parts of a value apart by where they lie (`Types::laid`)
    laid: u64,
    /// What an address of it is a multiple of where the compiler places it
    /// (reference 9.6): 1, 2, 4 or 8
    align: u8,
    /// What it counts as it is declared (reference 2.12): an array once
    parts: u64,
    /// What it counts held by value: an array once for each element
    held: u64,
    /// A literal type is among its parts
    literal: bool,
    /// Whether it holds an enum by value, at any depth
    enums: bool,
    /// Whether it is a function or holds one by value, at any depth
    funcs: bool,
    /// The brand it is, as it is declared: its own for a brand, and for a
    /// name what it names
    brand: Option<TyId>,
    /// The type a value of it is read as where a brand is compared: the
    /// type its brand is of, and that one's if it is a brand too
    unbranded: TyId,
    /// Every value in it is of a literal type: a tuple or an array
    /// written out of untyped constants alone
    untyped: bool,
    /// The address of a literal that is not laid out yet is among its parts
    unlaid: bool,
    /// A declared type that names itself is in it, behind a pointer or a
    /// slice or not: it may be one type with another that is written apart
    knotted: bool,
    /// A type made with functions is in it, behind a pointer or a slice or
    /// not: it is one type with what has none in that place
    made: bool,
    /// A length or a bound in it is not known, behind a pointer or a slice
    /// or not: it may be one type with another of another number
    unsure: bool,
    /// A value of it is an address or a slice, or holds one in a part
    address: bool,
    /// Of an optional: the pointer or slice it is where it is not none
    present: Option<TyId>,
    /// A stand-in that is not resolved yet is in it by value: nothing is
    /// known of its size
    open: bool,
}

/// What is asked of two types (reference 2.10): whether they are one type,
/// whether what lies in memory as the first is read as the second where it
/// lies, and whether a value of the first is a value of the second with
/// nothing written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Asked {
    Same,
    /// One type, made with the same functions: what tells one brand of a
    /// generic type from another
    Exact,
    Reads,
    Widens,
}

/// What is asked of a struct of many fields at each use of a field: which
/// field has a name, and which register each field starts at.
#[derive(Debug)]
struct Wide {
    by_name: HashMap<String, u32>,
    first: Vec<u32>,
}

/// A struct or tuple of more fields than this has those tables.
const WIDE: usize = 16;

/// What is asked of an enum at each use of it: the wasm type of each slot
/// (reference 2.9, Stack Representation), and which variant has a name.
#[derive(Debug)]
struct Layout {
    slots: Vec<ValType>,
    by_name: HashMap<String, u32>,
}

/// The type being interned, in what is known of it, until it has its id.
const SELF: TyId = TyId(u32::MAX);

/// A type written out in full has at most this many parts (reference 2.12).
pub const MAX_PARTS: u64 = 65536;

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
    facts: Vec<Facts>,
    ids: HashMap<TyKind, TyId>,
    /// The tables of the structs of many fields, by the struct's own id
    wide: HashMap<TyId, Wide>,
    /// The layout of each enum, by the enum's own id
    enums: HashMap<TyId, Layout>,
    /// For the plain form of a declared type that names itself: the name's
    /// own stand-in (`TyKind::Rec`), which a pointer to that form points to
    folded: HashMap<TyId, TyId>,
    /// The name each brand is declared by, by the number of its declaration
    brands: HashMap<u32, String>,
    /// The type each stand-in is, once that is known
    closed: HashMap<TyId, TyId>,
    /// The types that are open, in the order they are made: each is of
    /// types made before it
    waiting: Vec<TyId>,
    /// The size of each type that has a type parameter in it by value, or an
    /// array of a length that is not known
    sizes: HashMap<TyId, Count>,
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
    pub const NONE: TyId = TyId(13);
    /// What the numbers of a generic decide (`TyKind::Unsure`)
    pub const UNSURE: TyId = TyId(14);

    /// Whether nothing is known of the type of what has it, so that nothing
    /// more is said of that: it is refused, or the numbers decide it.
    pub fn is_error(self) -> bool {
        self == TyId::ERROR || self == TyId::UNSURE
    }
}

impl Default for Types {
    fn default() -> Types {
        let mut types = Types {
            kinds: Vec::new(),
            facts: Vec::new(),
            ids: HashMap::new(),
            wide: HashMap::new(),
            enums: HashMap::new(),
            brands: HashMap::new(),
            folded: HashMap::new(),
            closed: HashMap::new(),
            waiting: Vec::new(),
            sizes: HashMap::new(),
        };
        let int = |bits, signed| TyKind::Int { bits, signed, bound: None };
        // In the order of the constants above
        for kind in [
            TyKind::Error,
            TyKind::Tuple(Fields::packed(Vec::new())),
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
            TyKind::None,
            TyKind::Unsure,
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
        // (what it is made of may be interned first: its plain form, say)
        let mut facts = self.facts_of(&kind, SELF);
        let id = TyId(self.kinds.len() as u32);
        for of in [&mut facts.bare, &mut facts.plain, &mut facts.unranged, &mut facts.unbranded] {
            if *of == SELF {
                *of = id;
            }
        }
        if facts.brand == Some(SELF) {
            facts.brand = Some(id);
        }
        if facts.open {
            self.waiting.push(id);
        }
        self.tables(id, &kind, &facts);
        self.kinds.push(kind.clone());
        self.facts.push(facts);
        self.ids.insert(kind, id);
        id
    }

    /// What is asked of a struct of many fields and of an enum at each use,
    /// and a size that is not known.
    fn tables(&mut self, id: TyId, kind: &TyKind, facts: &Facts) {
        if facts.size.is_none() {
            let size = match kind {
                TyKind::Named { of, .. } | TyKind::Made { of, .. } | TyKind::Either(of) => self.size(*of),
                TyKind::Array { len, elem } => self.size(*elem).times(len),
                TyKind::Param { name, class, .. } => {
                    let number = matches!(class, Some(Class::Int | Class::Float));
                    Count::Open(Amount::size(Some(format!("sizeof({name})")), Vec::new(), number.then(|| 1.into())))
                }
                // (it is no sum: what is before a field depends on what the
                // others are aligned to)
                TyKind::Tuple(fields) => {
                    let of = fields.iter().filter_map(|field| match self.size(field.ty) {
                        Count::Open(of) => Some(of),
                        Count::Known(_) => None,
                    });
                    // (with a field of a size that is any number it is any)
                    let least = fields.iter().map(|field| match self.size(field.ty) {
                        Count::Open(of) if !of.is_one() => None,
                        size => size.ends().least,
                    });
                    let least = least.sum::<Option<BigInt>>();
                    Count::Open(Amount::size(None, of.collect(), least))
                }
                _ => Count::Open(Amount::size(None, Vec::new(), None)),
            };
            self.sizes.insert(id, size);
        }
        if let TyKind::Tuple(fields) = kind {
            if fields.len() > WIDE {
                let mut wide = Wide { by_name: HashMap::with_capacity(fields.len()), first: Vec::with_capacity(fields.len()) };
                let mut registers: u64 = 0;
                for (i, field) in fields.iter().enumerate() {
                    if let Some(name) = &field.name {
                        wide.by_name.entry(name.clone()).or_insert(i as u32);
                    }
                    wide.first.push(registers.min(u32::MAX as u64) as u32);
                    registers = registers.saturating_add(self.count(field.ty));
                }
                self.wide.insert(id, wide);
            }
        }
        if let TyKind::Enum(variants) = kind {
            let layout = self.layout_of(variants, facts.held <= MAX_PARTS);
            self.enums.insert(id, layout);
        }
    }

    /// The slots of an enum (reference 2.9): as many as its longest payload
    /// has registers, each of the one wasm type the payloads have there, or
    /// an `i64` where one has an `i64` or an `f64`, or else an `i32`.
    /// `held`: the enum is small enough to hold by value; one that is not is
    /// never laid out, and has no slots here.
    fn layout_of(&self, variants: &[Variant], held: bool) -> Layout {
        let mut by_name = HashMap::with_capacity(variants.len());
        for (i, variant) in variants.iter().enumerate() {
            by_name.entry(variant.name.clone()).or_insert(i as u32);
        }
        // For each slot: the type of the first value there, whether a value
        // of another type is there too, and whether one is 64 bits wide
        let mut found: Vec<(ValType, bool, bool)> = Vec::new();
        if held {
            for payload in variants.iter().filter_map(|v| v.payload) {
                for (j, ty) in self.val_types(payload).into_iter().enumerate() {
                    let wide = matches!(ty, ValType::I64 | ValType::F64);
                    match found.get_mut(j) {
                        Some((first, mixed, any_wide)) => {
                            *mixed |= *first != ty;
                            *any_wide |= wide;
                        }
                        None => found.push((ty, false, wide)),
                    }
                }
            }
        }
        let slots = found
            .into_iter()
            .map(|(first, mixed, wide)| match (mixed, wide) {
                (false, _) => first,
                (true, true) => ValType::I64,
                (true, false) => ValType::I32,
            })
            .collect();
        Layout { slots, by_name }
    }

    /// What a type being interned as `id` is, from what its parts are.
    fn facts_of(&mut self, kind: &TyKind, id: TyId) -> Facts {
        let scalar = |registers, size: u64| Facts {
            bare: id,
            plain: id,
            unranged: id,
            registers,
            size: Some(size),
            laid: size,
            align: size.clamp(1, 8) as u8,
            parts: 1,
            held: 1,
            literal: false,
            enums: false,
            funcs: false,
            brand: None,
            unbranded: id,
            untyped: false,
            unlaid: false,
            knotted: false,
            made: false,
            unsure: false,
            address: false,
            present: None,
            open: false,
        };
        match kind {
            TyKind::Error | TyKind::Unsure => scalar(0, 0),
            TyKind::Bool => scalar(1, 1),
            TyKind::Int { bits, signed, bound: Some(bound) } => {
                let unranged = self.intern(TyKind::Int { bits: *bits, signed: *signed, bound: None });
                Facts { unranged, unsure: bound.known().is_none(), ..scalar(1, *bits as u64 / 8) }
            }
            TyKind::Int { bits, .. } => scalar(1, *bits as u64 / 8),
            TyKind::F32 => scalar(1, 4),
            TyKind::F64 => scalar(1, 8),
            TyKind::Lit(_) => Facts { literal: true, untyped: true, ..scalar(1, 0) },
            TyKind::None => Facts { literal: true, untyped: true, ..scalar(1, 4) },
            TyKind::Named { name, of, brand } if *brand != Brand::No => {
                let mut facts = self.facts[of.0 as usize];
                let (mut named, mut plain_brand) = (None, *brand);
                if let Brand::Applied(_, ty) | Brand::Table(ty) = &mut plain_brand {
                    named = Some(self.facts[ty.0 as usize]);
                    *ty = self.plain(*ty);
                }
                // (it may be one with another where what it is named by may)
                if let Some(named) = named {
                    facts.knotted |= named.knotted;
                    facts.made |= named.made;
                    facts.unsure |= named.unsure;
                }
                // A brand keeps its name where names are taken out, the one
                // it is declared by, and its range where a variable holds
                // it: it is the brand of the plain type it is of
                let declared = match brand {
                    Brand::Declared(id) => &self.brands[id],
                    _ => name,
                };
                let plain = if (declared, facts.plain, plain_brand) == (name, *of, *brand) {
                    id
                } else {
                    self.intern(TyKind::Named { name: declared.clone(), of: facts.plain, brand: plain_brand })
                };
                // (a brand of an optional is there as that brand of what is there)
                let present = facts.present.map(|of| self.intern(TyKind::Named { name: name.clone(), of, brand: *brand }));
                Facts { plain, unranged: id, brand: Some(id), unbranded: facts.unbranded, untyped: false, present, ..facts }
            }
            TyKind::Rec { .. } => Facts { knotted: true, open: true, ..scalar(0, 0) },
            TyKind::Unlaid(of) => {
                let facts = self.facts[of.0 as usize];
                let plain = if facts.plain == *of { id } else { self.intern(TyKind::Unlaid(facts.plain)) };
                Facts { plain, unranged: id, unbranded: id, unlaid: true, ..facts }
            }
            TyKind::Either(of) => {
                let facts = self.facts[of.0 as usize];
                let unbranded = if facts.brand.is_some() { facts.unbranded } else { id };
                Facts { unranged: id, unbranded, ..facts }
            }
            TyKind::Made { of, with } => {
                let facts = self.facts[of.0 as usize];
                let mut made = |ty: TyId| if ty == *of { id } else { self.intern(TyKind::Made { of: ty, with: with.clone() }) };
                let (plain, unranged, present) = (made(facts.plain), made(facts.unranged), facts.present.map(&mut made));
                let unbranded = if facts.brand.is_some() { facts.unbranded } else { id };
                Facts { plain, unranged, present, unbranded, made: true, ..facts }
            }
            // (one register and one byte, for what counts them: nothing is
            // laid out or written where a parameter is a type)
            TyKind::Param { .. } => Facts { size: None, ..scalar(1, 1) },
            TyKind::Pointer { mutable, to } => {
                let (plain, behind) = self.pointee(*to, scalar(1, 4));
                let plain = if plain == *to { id } else { self.intern(TyKind::Pointer { mutable: *mutable, to: plain }) };
                Facts { plain, ..behind }
            }
            TyKind::Many { mutable, to } => {
                let (plain, behind) = self.pointee(*to, scalar(1, 4));
                let plain = if plain == *to { id } else { self.intern(TyKind::Many { mutable: *mutable, to: plain }) };
                Facts { plain, ..behind }
            }
            TyKind::Terminated { elem } => {
                let (plain, behind) = self.pointee(*elem, scalar(1, 4));
                let plain = if plain == *elem { id } else { self.intern(TyKind::Terminated { elem: plain }) };
                Facts { plain, ..behind }
            }
            TyKind::Slice { mutable, of } => {
                let (plain, behind) = self.pointee(*of, scalar(2, 8));
                let plain = if plain == *of { id } else { self.intern(TyKind::Slice { mutable: *mutable, of: plain }) };
                Facts { plain, align: 4, ..behind }
            }
            TyKind::Func { params, results } => {
                let mut facts = Facts { funcs: true, ..scalar(1, 4) };
                for part in params.iter().chain(results) {
                    let of = &self.facts[part.ty.0 as usize];
                    facts.parts = facts.parts.saturating_add(of.held);
                    facts.knotted |= of.knotted;
                    facts.made |= of.made;
                    facts.unsure |= of.unsure;
                }
                facts.held = facts.parts;
                // (its parts end a type that names itself, as an address does)
                let plain = |parts: &Fields| parts.of(parts.iter().map(|f| Field { name: None, ty: self.behind(f.ty) }).collect());
                let plain = TyKind::Func { params: plain(params), results: plain(results) };
                if plain != *kind {
                    facts.plain = self.intern(plain);
                }
                facts
            }
            TyKind::Optional(of) => {
                let facts = self.facts[of.0 as usize];
                let plain = if facts.plain == *of { id } else { self.intern(TyKind::Optional(facts.plain)) };
                Facts { bare: id, plain, unranged: id, brand: None, unbranded: id, present: Some(*of), ..facts }
            }
            TyKind::Named { of, .. } => {
                let facts = self.facts[of.0 as usize];
                // (a name for an integer with a range names that integer;
                // a named struct, tuple or array is a type that was written,
                // and keeps the ranges of its parts)
                let written = matches!(self.kind(*of), TyKind::Tuple(_) | TyKind::Array { .. });
                let unbranded = if facts.brand.is_some() { facts.unbranded } else { id };
                Facts { unranged: if written || facts.unranged == *of { id } else { facts.unranged }, unbranded, ..facts }
            }
            TyKind::Array { len, elem } => {
                let of = self.facts[elem.0 as usize];
                let n = len.laid();
                let plain = if of.plain == *elem { id } else { self.intern(TyKind::Array { len: len.clone(), elem: of.plain }) };
                let unranged = if of.unranged == *elem { id } else { self.intern(TyKind::Array { len: len.clone(), elem: of.unranged }) };
                Facts {
                    bare: id,
                    plain,
                    unranged,
                    registers: of.registers.saturating_mul(n),
                    size: of.size.zip(len.known()).map(|(size, len)| size.saturating_mul(len)),
                    laid: of.laid.saturating_mul(n),
                    align: of.align,
                    parts: of.parts.saturating_add(1),
                    held: of.held.saturating_mul(n.max(1)).saturating_add(1),
                    literal: of.literal,
                    enums: of.enums,
                    funcs: of.funcs,
                    brand: None,
                    unbranded: id,
                    untyped: of.untyped,
                    unlaid: of.unlaid,
                    knotted: of.knotted,
                    made: of.made,
                    unsure: of.unsure || len.known().is_none(),
                    // (an array of no elements holds none)
                    address: of.address && n > 0,
                    present: None,
                    open: of.open,
                }
            }
            TyKind::Enum(variants) => {
                // 1 for the enum, 1 for each variant, and what each field
                // counts: a payload is a struct, which counts 1 and its fields
                let mut facts = Facts { enums: true, ..scalar(1, 0) };
                let mut plain = Vec::with_capacity(variants.len());
                let (mut widest, mut known, mut laid) = (0u64, true, 0u64);
                // The tag is the smallest unsigned integer that counts the variants
                let tag = match variants.len() {
                    0..=256 => 1,
                    257..=65536 => 2,
                    _ => 4,
                };
                facts.align = tag as u8;
                for variant in variants {
                    let of = variant.payload.map(|payload| self.facts[payload.0 as usize]);
                    widest = widest.max(of.map_or(0, |of| of.registers));
                    known &= of.is_none_or(|of| of.size.is_some());
                    laid = laid.max(of.map_or(0, |of| of.laid));
                    facts.align = facts.align.max(of.map_or(1, |of| of.align));
                    facts.parts = facts.parts.saturating_add(of.map_or(1, |of| of.parts));
                    facts.held = facts.held.saturating_add(of.map_or(1, |of| of.held));
                    facts.knotted |= of.is_some_and(|of| of.knotted);
                    facts.made |= of.is_some_and(|of| of.made);
                    facts.unsure |= of.is_some_and(|of| of.unsure);
                    facts.address |= of.is_some_and(|of| of.address);
                    facts.funcs |= of.is_some_and(|of| of.funcs);
                    facts.open |= of.is_some_and(|of| of.open);
                    plain.push(Variant { name: variant.name.clone(), payload: of.map(|of| of.plain) });
                }
                facts.registers = widest.saturating_add(1);
                facts.laid = laid.saturating_add(tag);
                facts.size = known.then_some(facts.laid);
                if plain != *variants {
                    facts.plain = self.intern(TyKind::Enum(plain));
                }
                facts
            }
            TyKind::Tuple(fields) => {
                // (`()` is a tuple of no parts, none of them typed)
                let mut facts = Facts { align: 1, untyped: true, ..scalar(0, 0) };
                let mut known = true;
                for field in fields.iter() {
                    let of = self.facts[field.ty.0 as usize];
                    facts.registers = facts.registers.saturating_add(of.registers);
                    facts.laid = fields.next(facts.laid, of.align).saturating_add(of.laid);
                    known &= of.size.is_some();
                    facts.align = facts.align.max(of.align);
                    facts.parts = facts.parts.saturating_add(of.parts);
                    facts.held = facts.held.saturating_add(of.held);
                    facts.literal |= of.literal;
                    facts.enums |= of.enums;
                    facts.funcs |= of.funcs;
                    facts.untyped &= of.untyped;
                    facts.unlaid |= of.unlaid;
                    facts.knotted |= of.knotted;
                    facts.made |= of.made;
                    facts.unsure |= of.unsure;
                    facts.address |= of.address;
                    facts.open |= of.open;
                }
                // (each element of an array of it is aligned too)
                facts.laid = fields.next(facts.laid, facts.align);
                facts.size = known.then_some(facts.laid);
                let plain = fields.with(|f| self.facts[f.ty.0 as usize].plain);
                let unranged = fields.with(|f| self.facts[f.ty.0 as usize].unranged);
                if plain != *fields {
                    facts.plain = self.intern(TyKind::Tuple(plain));
                }
                if unranged != *fields {
                    facts.unranged = self.intern(TyKind::Tuple(unranged));
                }
                facts
            }
        }
    }

    /// What a pointer to `to` points to with every name taken out, and what
    /// the pointer is, `scalar` with what is known of a type from what is
    /// behind its address: it counts one more than that, which lies in
    /// memory however the address is held.
    fn pointee(&self, to: TyId, scalar: Facts) -> (TyId, Facts) {
        let of = &self.facts[to.0 as usize];
        let parts = of.parts.saturating_add(1);
        let (literal, knotted, made, unsure) = (of.literal, of.knotted, of.made, of.unsure);
        (self.behind(to), Facts { parts, held: parts, literal, knotted, made, unsure, address: true, ..scalar })
    }

    /// A type behind an address with every name taken out. A declared type
    /// that names itself is its own stand-in there, however it is written.
    fn behind(&self, ty: TyId) -> TyId {
        let plain = self.facts[ty.0 as usize].plain;
        self.folded.get(&plain).copied().unwrap_or(plain)
    }

    /// The stand-in of a declared type that names itself, while it is
    /// resolved. `of`: what it is the stand-in of.
    pub fn rec(&mut self, name: &str, of: Itself) -> TyId {
        self.intern(TyKind::Rec { name: name.to_string(), of })
    }

    /// A type with the functions it was made with.
    pub fn made(&mut self, of: TyId, with: Vec<(FuncId, String)>) -> TyId {
        self.intern(TyKind::Made { of, with })
    }

    /// The functions a type was made with, and the type without them.
    pub fn made_with(&self, ty: TyId) -> Option<(&[(FuncId, String)], TyId)> {
        if !self.facts[ty.0 as usize].made {
            return None;
        }
        let mut ty = ty;
        loop {
            match self.written(ty) {
                TyKind::Named { of, brand: Brand::No, .. } => ty = *of,
                TyKind::Either(of) => ty = *of,
                TyKind::Made { of, with } => return Some((with, *of)),
                TyKind::Rec { .. } => ty = *self.closed.get(&ty)?,
                _ => return None,
            }
        }
    }

    /// Whether two types were made with other functions.
    pub fn made_apart(&self, a: TyId, b: TyId) -> bool {
        self.made_with(a).zip(self.made_with(b)).is_some_and(|((a, _), (b, _))| a != b)
    }

    /// The functions a type was made with, also of a brand and of an optional.
    pub fn functions_of(&self, ty: TyId) -> Option<&[(FuncId, String)]> {
        let mut ty = ty;
        loop {
            if let Some((with, _)) = self.made_with(ty) {
                return Some(with);
            }
            ty = match self.present(ty) {
                Some(there) if there != ty => there,
                _ => self.brand_of(ty)?,
            };
        }
    }

    /// The declaration that names itself is resolved: its stand-in is the
    /// type from here on, and what holds it by value is known now.
    pub fn close(&mut self, rec: TyId, named: TyId) {
        let of = self.facts[named.0 as usize];
        self.folded.insert(of.plain, rec);
        self.closed.insert(rec, named);
        // (its plain form stays itself: that is what stops the type)
        self.facts[rec.0 as usize] = Facts { plain: rec, unranged: rec, knotted: true, ..of };
        if of.size.is_none() {
            let size = self.size(named);
            self.sizes.insert(rec, size);
        }
        for id in std::mem::take(&mut self.waiting) {
            if id == rec {
                continue;
            }
            let kind = self.kinds[id.0 as usize].clone();
            let facts = self.facts_of(&kind, id);
            self.tables(id, &kind, &facts);
            self.facts[id.0 as usize] = facts;
            if facts.open {
                self.waiting.push(id);
            }
        }
    }

    /// Whether the type is a stand-in that is not resolved yet, or holds
    /// one by value: nothing is known of its size.
    pub fn open(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].open
    }

    /// A type parameter of a generic, by the generic's number.
    pub fn type_param(&mut self, name: &str, class: Option<Class>, of: u32) -> TyId {
        self.intern(TyKind::Param { name: name.to_string(), class, of })
    }

    /// Whether the type names itself somewhere in it.
    pub fn knotted(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].knotted
    }

    /// The type parameter a type is, where it is one: its name and its class.
    pub fn param(&self, ty: TyId) -> Option<(&str, Option<Class>)> {
        match self.kind(ty) {
            TyKind::Param { name, class, .. } => Some((name, *class)),
            _ => None,
        }
    }

    /// Whether a type is of a class, by what the operators of the class do
    /// with two values of it (reference 8.3).
    pub fn in_class(&self, ty: TyId, class: Class) -> bool {
        // (a brand compares as what it is of, and has no arithmetic)
        if let Some(of) = self.brand_of(ty) {
            return matches!(class, Class::Eq | Class::Ord) && self.in_class(of, class);
        }
        match (class, self.kind(ty)) {
            (_, TyKind::Param { class: own, .. }) => own.is_some_and(|own| own.includes(class)),
            // (a range is no type to compute in: what an operator gives is
            // outside it)
            (Class::Int, TyKind::Int { .. }) => self.whole(ty).may(),
            (Class::Int, _) => false,
            (Class::Float, kind) => matches!(kind, TyKind::F32 | TyKind::F64),
            (Class::Ord, kind) => matches!(kind, TyKind::Int { .. } | TyKind::F32 | TyKind::F64 | TyKind::Many { .. }),
            (Class::Eq, TyKind::Bool | TyKind::Int { .. } | TyKind::F32 | TyKind::F64) => true,
            (Class::Eq, TyKind::Enum(_)) => self.unit_variants(ty),
            (Class::Eq, _) => self.takes_pointer(ty),
        }
    }

    /// What a type parameter is in an instance: a name for the type given,
    /// as one that is declared, so a struct, a tuple or an array keeps the
    /// ranges of its parts whether the type given had a name or not. It is
    /// shown as the type.
    pub fn as_parameter(&mut self, ty: TyId) -> TyId {
        if self.base(ty) == ty || !matches!(self.written(ty), TyKind::Tuple(_) | TyKind::Array { .. }) {
            return ty;
        }
        let shown = self.show(ty);
        self.named(&shown, ty)
    }

    /// The type with the names taken off that only rename one: a struct, an
    /// enum and a brand are known by their names, and a name for any other
    /// type is that type. It is what a generic holds its type arguments as.
    pub fn renamed(&mut self, ty: TyId) -> TyId {
        match self.written(ty).clone() {
            TyKind::Named { of, brand: Brand::No, .. }
                if self.brand(of).is_some()
                    || (!matches!(self.kind(of), TyKind::Tuple(_) | TyKind::Enum(_)) && self.made_with(of).is_none()) =>
            {
                self.renamed(of)
            }
            TyKind::Pointer { mutable, to } => {
                let to = self.renamed(to);
                self.pointer(mutable, to)
            }
            TyKind::Many { mutable, to } => {
                let to = self.renamed(to);
                self.many(mutable, to)
            }
            TyKind::Slice { mutable, of } => {
                let of = self.renamed(of);
                self.slice(mutable, of)
            }
            TyKind::Terminated { elem } => {
                let elem = self.renamed(elem);
                self.terminated(elem)
            }
            TyKind::Optional(of) => {
                let of = self.renamed(of);
                self.optional(of)
            }
            TyKind::Array { len, elem } => {
                let elem = self.renamed(elem);
                self.array(len, elem)
            }
            TyKind::Tuple(fields) => {
                let fields = fields.with(|f| self.renamed(f.ty));
                self.tuple(fields)
            }
            TyKind::Func { params, results } => {
                let (params, results) = (params.with(|f| self.renamed(f.ty)), results.with(|f| self.renamed(f.ty)));
                self.func(params, results)
            }
            _ => ty,
        }
    }

    /// What the type is, a name being the type it names.
    pub fn kind(&self, ty: TyId) -> &TyKind {
        &self.kinds[self.facts[ty.0 as usize].bare.0 as usize]
    }

    /// What a value of the type is held and laid out as: an optional as
    /// the pointer or slice it is of.
    pub fn held(&self, ty: TyId) -> &TyKind {
        self.kind(self.there(ty))
    }

    /// Of an optional: the pointer or slice it is where it is not none.
    pub fn present(&self, ty: TyId) -> Option<TyId> {
        self.facts[ty.0 as usize].present
    }

    /// What a value of the type is where it is there: of an optional the
    /// pointer or slice, and of any other type the type.
    pub fn there(&self, ty: TyId) -> TyId {
        match self.written(ty) {
            TyKind::Either(of) => *of,
            _ => self.present(ty).unwrap_or(ty),
        }
    }

    /// An address or a slice that is there for some numbers of a generic,
    /// and an optional one for others (`TyKind::Either`).
    pub fn either(&mut self, of: TyId) -> TyId {
        if self.present(of).is_some() || self.is_either(of) {
            return of;
        }
        self.intern(TyKind::Either(of))
    }

    pub fn is_either(&self, ty: TyId) -> bool {
        matches!(self.written(ty), TyKind::Either(_))
    }

    /// Whether a `none` is a value of the type.
    pub fn has_none(&self, ty: TyId) -> bool {
        self.present(ty).is_some() || self.is_either(ty)
    }

    /// `?T` of a pointer or a slice, a name for one taken off: with a
    /// brand it is the optional of that brand. An optional is its own.
    pub fn optional(&mut self, of: TyId) -> TyId {
        if self.present(of).is_some() {
            return of;
        }
        // (and so with the functions it is made with)
        let of = if self.made_with(of).is_some() { of } else { self.brand(of).unwrap_or(self.bare(of)) };
        self.intern(TyKind::Optional(of))
    }

    /// The type as it is written: a name is a name.
    pub fn written(&self, ty: TyId) -> &TyKind {
        &self.kinds[ty.0 as usize]
    }

    /// The type with the names taken off it: `(x: A, y: A)` for a `Point`
    /// that names it.
    pub fn bare(&self, ty: TyId) -> TyId {
        self.facts[ty.0 as usize].bare
    }

    /// The type with every name in it taken out.
    pub fn plain(&self, ty: TyId) -> TyId {
        self.facts[ty.0 as usize].plain
    }

    /// Whether two types are one type: a name is the type it names, and
    /// two types that name themselves are one where nothing on the way
    /// round tells them apart (reference 2.8).
    pub fn same(&self, a: TyId, b: TyId) -> bool {
        self.alike(a, b) || (self.apart(a, b) && self.holds(Asked::Same, a, b))
    }

    /// Whether they are one type that is made with the same functions too:
    /// what tells two brands of a generic type apart, and two instances.
    pub fn exactly(&self, a: TyId, b: TyId) -> bool {
        self.alike(a, b) || (self.apart(a, b) && self.holds(Asked::Exact, a, b))
    }

    /// Whether two types may be one that are written apart: both name
    /// themselves, one is made with functions, or a number in one is not
    /// known.
    fn apart(&self, a: TyId, b: TyId) -> bool {
        let (a, b) = (&self.facts[a.0 as usize], &self.facts[b.0 as usize]);
        (a.knotted && b.knotted) || a.made || b.made || a.unsure || b.unsure
    }

    /// Two types that are written alike, names taken out.
    pub(super) fn alike(&self, a: TyId, b: TyId) -> bool {
        let (a, b) = (self.plain(a), self.plain(b));
        a == b || self.folded.get(&a).unwrap_or(&a) == self.folded.get(&b).unwrap_or(&b)
    }

    /// The one relation over two types, which `same`, `reads_as` and
    /// `widens` ask. Each pair of types has one rule, which says what is
    /// asked of their parts in turn, so the answer is yes where no rule
    /// on the way says no: a pair that is met again, in a type that names
    /// itself, is not asked again. Nothing here goes as deep as types nest.
    fn holds(&self, asked: Asked, from: TyId, to: TyId) -> bool {
        let mut todo = vec![(asked, from, to)];
        let mut met: Option<std::collections::HashSet<(Asked, TyId, TyId)>> = None;
        while let Some((asked, from, to)) = todo.pop() {
            if self.alike(from, to) {
                continue;
            }
            let (f, t) = (&self.facts[from.0 as usize], &self.facts[to.0 as usize]);
            if f.knotted && t.knotted && !met.get_or_insert_with(Default::default).insert((asked, f.plain, t.plain)) {
                continue;
            }
            if (matches!(asked, Asked::Same | Asked::Exact) && !self.apart(from, to)) || !self.rule(asked, from, to, &mut todo) {
                return false;
            }
        }
        true
    }

    /// The rule for two types that are not written alike: false, or what
    /// it asks of their parts. The rows of reference 2.10, Every Implicit
    /// Conversion, are the arms of `Widens`.
    fn rule(&self, asked: Asked, from: TyId, to: TyId, todo: &mut Vec<(Asked, TyId, TyId)>) -> bool {
        use TyKind::*;
        let mut ask = |asked: Asked, from: TyId, to: TyId| {
            todo.push((asked, from, to));
            true
        };
        // What is read through an address that writes is written as the
        // type it is read as, so it is that type; what is only read may be
        // any type that is read alike
        let target = |writes: bool| if writes { Asked::Same } else { Asked::Reads };
        // How many values an unsigned type or a range of it has: none where
        // those of 64 bits and more are not counted
        let values = |bits: u16, bound: &Option<Count>| bound.clone().or((bits < 64).then(|| Count::from(1u64 << bits)));
        // What is there is a value of its optional, with the same bits, and
        // converts on the way as it does alone; an optional that may be none
        // is no value of anything plain (reference 2.5)
        let there = self.present(from);
        if let Some(to) = self.present(to) {
            let one = matches!(asked, Asked::Same | Asked::Exact);
            return (there.is_some() || !one) && ask(asked, there.unwrap_or(from), to);
        }
        if let Some(there) = there {
            return asked == Asked::Widens && self.is_either(to) && ask(asked, there, to);
        }
        // The functions a type is made with tell it from one made with
        // others, and from nothing else (reference 8.5)
        let (f, t) = (self.made_with(from), self.made_with(to));
        if f.is_some() || t.is_some() {
            let apart = if asked == Asked::Exact { f.map(|(with, _)| with) != t.map(|(with, _)| with) } else { self.made_apart(from, to) };
            return !apart && ask(asked, f.map_or(from, |(_, of)| of), t.map_or(to, |(_, of)| of));
        }
        // A brand is a value of its own brand alone, and nothing else is one
        // of it. (Two tables of one brand convert as what they are.)
        if self.brand(from).is_some() || self.brand(to).is_some() {
            let one = self.one_brand(from, to).is_some_and(|named| named.into_iter().all(|(a, b)| ask(Asked::Exact, a, b)));
            if !one || self.table_of(from).is_none() {
                return one;
            }
        }
        // (the address of a literal that is not laid out yet is no address
        // that exists, whatever numbers are in what it points to)
        if matches!(asked, Asked::Same | Asked::Exact) && self.is_unlaid(from) != self.is_unlaid(to) {
            return false;
        }
        match (asked, self.kind(from), self.kind(to)) {
            // One type, written apart (`apart`)
            (Asked::Same | Asked::Exact, from, to) => match (from, to) {
                (Pointer { mutable: fm, to: ft }, Pointer { mutable: tm, to: tt })
                | (Many { mutable: fm, to: ft }, Many { mutable: tm, to: tt })
                | (Slice { mutable: fm, of: ft }, Slice { mutable: tm, of: tt }) => fm == tm && ask(asked, *ft, *tt),
                (Terminated { elem: fe }, Terminated { elem: te }) => ask(asked, *fe, *te),
                (Int { bits: fb, signed: fs, bound: n }, Int { bits: tb, signed: ts, bound: m }) => {
                    fb == tb && fs == ts && values(*fb, n).zip(values(*tb, m)).is_some_and(|(n, m)| n.is(m).may())
                }
                (Array { len: fl, elem: fe }, Array { len: tl, elem: te }) => fl.is(tl).may() && ask(asked, *fe, *te),
                (Tuple(fs), Tuple(ts)) => {
                    fs.laid_as(ts) && fs.iter().zip(ts.iter()).all(|(f, t)| f.name == t.name && ask(asked, f.ty, t.ty))
                }
                (Func { params: fp, results: fr }, Func { params: tp, results: tr }) => {
                    let parts = fp.iter().chain(fr).zip(tp.iter().chain(tr));
                    fp.len() == tp.len() && fr.len() == tr.len() && parts.into_iter().all(|(f, t)| ask(asked, f.ty, t.ty))
                }
                (Enum(fs), Enum(ts)) => {
                    let payload = |ask: &mut dyn FnMut(Asked, TyId, TyId) -> bool, f: Option<TyId>, t: Option<TyId>| match (f, t) {
                        (Some(f), Some(t)) => ask(asked, f, t),
                        (f, t) => f == t,
                    };
                    fs.len() == ts.len() && fs.iter().zip(ts).all(|(f, t)| f.name == t.name && payload(&mut ask, f.payload, t.payload))
                }
                _ => false,
            },

            // Read alike: the same bytes, and every value of the one a value
            // of the other. A range of a type is read as the type, an
            // address as any address it converts to, and an array or a
            // struct part by part
            (Asked::Reads, Int { bits: fb, signed: fs, bound: n }, Int { bits: tb, signed: ts, bound: m }) => {
                fb == tb && fs == ts && m.as_ref().is_none_or(|m| values(*fb, n).is_some_and(|n| n.at_most(m).may()))
            }
            (Asked::Reads, Pointer { .. } | Many { .. } | Terminated { .. }, Pointer { .. } | Many { .. } | Terminated { .. })
            | (Asked::Reads, Slice { .. }, Slice { .. }) => ask(Asked::Widens, from, to),
            (Asked::Reads, Array { len: fl, elem: fe }, Array { len: tl, elem: te }) => fl.is(tl).may() && ask(Asked::Reads, *fe, *te),
            (Asked::Reads, Tuple(fs), Tuple(ts)) => {
                fs.laid_as(ts) && fs.iter().zip(ts.iter()).all(|(f, t)| f.name == t.name && ask(Asked::Reads, f.ty, t.ty))
            }
            (Asked::Reads, ..) => false,

            // A narrower number is a wider one of its kind
            (Asked::Widens, F32, F64) => true,
            (Asked::Widens, Int { bits: fb, signed: fs, bound: fbound }, Int { bits: tb, signed: ts, bound: tbound }) => {
                // A range fits any integer type that holds all of it
                if let Some(n) = fbound {
                    let most = tbound.as_ref().map_or_else(|| Count::from(self.int_range(to).unwrap().1 as u64), |to| to.less(1u64));
                    return n.less(1u64).at_most(most).may();
                }
                // And a plain unsigned type a range that holds all of it
                if let Some(n) = tbound {
                    return !*fs && *fb < 64 && Count::from(1u64 << *fb).at_most(n).may();
                }
                match (fs, ts) {
                    (false, false) | (true, true) => fb <= tb,
                    (false, true) => fb < tb,
                    (true, false) => false,
                }
            }
            // `*mut T` to `*T`. Under a pointer that only reads, what it
            // points to converts as the element of a slice that only reads
            // does: a number, a pointer, a tuple or a fixed array, and a
            // slice stays the slice it is
            (Asked::Widens, Pointer { mutable: fm, to: ft }, Pointer { mutable: tm, to: tt }) => {
                let slice = matches!(self.held(*ft), Slice { .. });
                (*fm || !*tm) && ask(target(*tm || slice), *ft, *tt)
            }
            // `[]mut T` to `[]T`, and to `[]U`, which only reads, where
            // each `T` is read as a `U` is
            (Asked::Widens, Slice { mutable: fm, of: ft }, Slice { mutable: tm, of: tt }) => (*fm || !*tm) && ask(target(*tm), *ft, *tt),
            // `[*]mut T` to `[*]T`: a many-pointer keeps its target type
            (Asked::Widens, Many { mutable: fm, to: ft }, Many { mutable: tm, to: tt }) => (*fm || !*tm) && ask(Asked::Same, *ft, *tt),
            // `*[N]T` to `[*]T`: the address of an array is the address of
            // its elements
            (Asked::Widens, Pointer { mutable: fm, to: ft }, Many { mutable: tm, to: tt }) => match self.kind(*ft) {
                Array { elem, .. } => (*fm || !*tm) && ask(target(*tm), *elem, *tt),
                _ => false,
            },
            // `*[!]T` to `[*]T`
            (Asked::Widens, Terminated { elem }, Many { mutable: false, to: tt }) => ask(Asked::Reads, *elem, *tt),
            // `[*]T` to `*T`: a pointer to the element it points at
            (Asked::Widens, Many { mutable: fm, to: ft }, Pointer { mutable: tm, to: tt }) => (*fm || !*tm) && ask(Asked::Same, *ft, *tt),
            (Asked::Widens, ..) => false,
        }
    }

    pub fn pointer(&mut self, mutable: bool, to: TyId) -> TyId {
        let plain = self.intern(TyKind::Pointer { mutable: false, to });
        if mutable {
            self.intern(TyKind::Pointer { mutable, to })
        } else {
            plain
        }
    }
    pub fn many(&mut self, mutable: bool, to: TyId) -> TyId {
        let plain = self.intern(TyKind::Many { mutable: false, to });
        if mutable {
            self.intern(TyKind::Many { mutable, to })
        } else {
            plain
        }
    }
    pub fn terminated(&mut self, elem: TyId) -> TyId {
        self.intern(TyKind::Terminated { elem })
    }
    pub fn func(&mut self, params: Fields, results: Fields) -> TyId {
        self.intern(TyKind::Func { params, results })
    }
    /// Of a function type: what a function of it takes and what it gives.
    pub fn signature(&self, ty: TyId) -> Option<(&Fields, &Fields)> {
        match self.kind(ty) {
            TyKind::Func { params, results } => Some((params, results)),
            _ => None,
        }
    }
    /// The address of a literal that is not laid out yet: `of` is the
    /// pointer or the slice it is of the literal as it is written.
    pub fn unlaid(&mut self, of: TyId) -> TyId {
        self.intern(TyKind::Unlaid(of))
    }

    /// Whether it is the address of a literal that is not laid out yet.
    pub fn is_unlaid(&self, ty: TyId) -> bool {
        matches!(self.written(ty), TyKind::Unlaid(_))
    }

    /// Whether the address of a literal that is not laid out yet is among
    /// its parts.
    pub fn holds_unlaid(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].unlaid
    }

    /// Whether a number of no type yet is among its parts, also behind the
    /// address of a literal.
    pub fn undecided(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].literal
    }

    pub fn slice(&mut self, mutable: bool, of: TyId) -> TyId {
        // (its address is a many-pointer of the type's own)
        self.many(mutable, of);
        let plain = self.intern(TyKind::Slice { mutable: false, of });
        if mutable {
            self.intern(TyKind::Slice { mutable, of })
        } else {
            plain
        }
    }

    /// Whether the type is an address in one register: `*T`, `[*]T`, `*[!]T`.
    pub fn is_address(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. })
    }

    /// Whether a value of the type is an `i32` that is no number: an
    /// address, or one of a function type.
    pub fn is_word(&self, ty: TyId) -> bool {
        self.is_address(ty) || self.signature(ty).is_some()
    }

    /// The first function type that a value of the type holds, itself or in
    /// a part of it.
    pub fn func_in(&self, ty: TyId) -> Option<TyId> {
        if !self.facts[ty.0 as usize].funcs {
            return None;
        }
        let mut todo = vec![ty];
        let mut met = std::collections::HashSet::new();
        while let Some(ty) = todo.pop() {
            if !met.insert(ty) {
                continue;
            }
            match self.kind(ty) {
                TyKind::Func { .. } => return Some(self.bare(ty)),
                TyKind::Array { elem, .. } => todo.push(*elem),
                TyKind::Tuple(fields) => todo.extend(fields.iter().rev().map(|f| f.ty)),
                TyKind::Enum(variants) => todo.extend(variants.iter().rev().filter_map(|variant| variant.payload)),
                _ => {}
            }
        }
        None
    }

    /// Whether the type is an address, or a slice, which holds one.
    pub fn is_pointer(&self, ty: TyId) -> bool {
        self.is_address(ty) || self.is_slice(ty)
    }

    pub fn is_slice(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Slice { .. })
    }

    /// Whether a place of the type takes an address or a slice: it is one,
    /// or an optional of one.
    pub fn takes_pointer(&self, ty: TyId) -> bool {
        self.is_pointer(self.there(ty))
    }

    /// The pointer or slice type that writes nothing: `*T` of a `*mut T`.
    pub fn unwritable(&self, ty: TyId) -> TyId {
        let kind = match self.kind(ty) {
            TyKind::Pointer { mutable: true, to } => TyKind::Pointer { mutable: false, to: *to },
            TyKind::Many { mutable: true, to } => TyKind::Many { mutable: false, to: *to },
            TyKind::Slice { mutable: true, of } => TyKind::Slice { mutable: false, of: *of },
            _ => return ty,
        };
        // (a type that writes is made of the one that does not, which is interned with it)
        self.ids.get(&kind).copied().unwrap_or(ty)
    }

    /// Whether a value of the type holds an address: it is one, or a
    /// struct or an array with one in it.
    pub fn holds_address(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].address
    }

    /// The many-pointer type to an element, where the program has it.
    pub fn many_of(&self, mutable: bool, to: TyId) -> Option<TyId> {
        self.ids.get(&TyKind::Many { mutable, to }).copied()
    }

    /// Whether a type holds an address that is no slice's: no value of it
    /// can be written without one. (An array of no elements holds none.)
    pub fn needs_address(&self, ty: TyId) -> bool {
        let mut todo = vec![ty];
        while let Some(ty) = todo.pop() {
            match self.kind(ty) {
                TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => return true,
                TyKind::Tuple(fields) => todo.extend(fields.iter().map(|f| f.ty)),
                TyKind::Array { elem, len } if !len.any().no() => todo.push(*elem),
                TyKind::Enum(variants) if variants.iter().all(|v| v.payload.is_some_and(|payload| self.needs_address(payload))) => {
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// Whether what lies in memory as a `from` is read as a `to` where it
    /// lies: the same bytes, and every value of the one a value of the
    /// other. Where it is `written` too, the two are one type.
    pub fn reads_as(&self, from: TyId, to: TyId, written: bool) -> bool {
        self.holds(if written { Asked::Same } else { Asked::Reads }, from, to)
    }

    pub fn is_array(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Array { .. })
    }

    /// Whether a value of the type has a bool among its parts.
    pub fn holds_bool(&self, ty: TyId) -> bool {
        let mut todo = vec![ty];
        let mut seen = 0;
        while let Some(ty) = todo.pop() {
            seen += 1;
            if seen > 4096 {
                return false;
            }
            match self.kind(ty) {
                TyKind::Bool => return true,
                TyKind::Array { elem, .. } => todo.push(*elem),
                TyKind::Tuple(fields) => todo.extend(fields.iter().take(64).map(|f| f.ty)),
                TyKind::Enum(variants) => todo.extend(variants.iter().take(64).filter_map(|variant| variant.payload)),
                _ => {}
            }
        }
        false
    }

    /// The first enum that a value of the type holds, by its name.
    pub fn enum_in(&self, ty: TyId) -> Option<TyId> {
        if !self.holds_enum(ty) {
            return None;
        }
        match self.kind(ty) {
            TyKind::Array { elem, .. } => self.enum_in(*elem),
            TyKind::Tuple(fields) => fields.iter().find_map(|field| self.enum_in(field.ty)),
            _ => Some(ty),
        }
    }

    /// What the bytes of a string fill nothing of in a struct: an address,
    /// or an extern struct with padding, which is zeros (reference 2.5). None
    /// where they fill all of it.
    pub fn no_bytes(&self, ty: TyId) -> Option<TyId> {
        let mut todo = vec![ty];
        while let Some(ty) = todo.pop() {
            match self.kind(ty) {
                TyKind::Array { elem, .. } => todo.push(*elem),
                TyKind::Tuple(fields) => {
                    if self.padding(ty).is_some_and(|after| after.iter().any(|&bytes| bytes > 0)) {
                        return Some(ty);
                    }
                    todo.extend(fields.iter().rev().map(|field| field.ty));
                }
                _ if self.is_number(ty) => {}
                _ => return Some(ty),
            }
        }
        None
    }

    /// The type of a field of a struct or of an element of an array.
    pub fn part(&self, ty: TyId, index: usize) -> TyId {
        match self.kind(ty) {
            TyKind::Tuple(fields) => fields[index].ty,
            TyKind::Array { elem, .. } => *elem,
            _ => TyId::ERROR,
        }
    }

    pub fn holds_slice(&self, ty: TyId) -> bool {
        let mut todo = vec![ty];
        let mut seen = 0;
        while let Some(ty) = todo.pop() {
            seen += 1;
            if seen > 64 {
                return false;
            }
            match self.held(ty) {
                TyKind::Slice { .. } => return true,
                TyKind::Pointer { to, .. } | TyKind::Many { to, .. } | TyKind::Terminated { elem: to } => todo.push(*to),
                TyKind::Array { elem, .. } => todo.push(*elem),
                _ => {}
            }
        }
        false
    }

    /// Whether what a pointer or a slice reaches is written through it,
    /// or through what an optional is of.
    pub fn writable(&self, ty: TyId) -> bool {
        matches!(
            self.held(ty),
            TyKind::Pointer { mutable: true, .. } | TyKind::Many { mutable: true, .. } | TyKind::Slice { mutable: true, .. }
        )
    }

    /// The elements a sequence in memory has: of a `*[N]T`, a `[]T`, a
    /// `[*]T` or a `*[!]T`, the `T`, and so of an optional of one.
    pub fn element(&self, ty: TyId) -> Option<TyId> {
        match self.held(ty) {
            TyKind::Pointer { to, .. } => match self.kind(*to) {
                TyKind::Array { elem, .. } => Some(*elem),
                _ => None,
            },
            TyKind::Many { to, .. } => Some(*to),
            TyKind::Terminated { elem } => Some(*elem),
            TyKind::Slice { of, .. } => Some(*of),
            _ => None,
        }
    }

    /// Of a `*[N]T`, or an optional of one: N.
    pub fn pointed_len(&self, ty: TyId) -> Option<Count> {
        match self.held(ty) {
            TyKind::Pointer { to, .. } => match self.kind(*to) {
                TyKind::Array { len, .. } => Some(len.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Where field or element `index` of a value of the type starts in
    /// memory, in bytes from the value's start.
    pub fn offset_of(&self, ty: TyId, index: usize) -> u64 {
        match self.held(ty) {
            TyKind::Tuple(fields) => self.offsets(fields).nth(index).unwrap_or(0),
            TyKind::Array { elem, .. } => self.laid(*elem).saturating_mul(index as u64),
            // (a slice is its address, then its length)
            TyKind::Slice { .. } => 4 * index as u64,
            _ => 0,
        }
    }

    /// Where each field of a struct starts in memory, in their order: the
    /// one place that says how one is laid out, with the size that
    /// `facts_of` adds up (`Fields::next`).
    fn offsets<'t>(&'t self, fields: &'t Fields) -> impl Iterator<Item = u64> + 't {
        let mut end = 0;
        fields.iter().map(move |field| {
            let at = fields.next(end, self.facts[field.ty.0 as usize].align);
            end = at + self.laid(field.ty);
            at
        })
    }

    /// How many bytes of padding come after each field of an extern struct,
    /// which are zeros where it is laid out. None for any other type.
    pub fn padding(&self, ty: TyId) -> Option<Vec<u64>> {
        let TyKind::Tuple(fields) = self.kind(ty) else { return None };
        if !fields.aligned {
            return None;
        }
        let starts = self.offsets(fields).skip(1).chain([self.laid(ty)]);
        let ends = self.offsets(fields).zip(fields).map(|(at, field)| at + self.laid(field.ty));
        Some(ends.zip(starts).map(|(end, next)| next - end).collect())
    }

    /// Whether a value of one type lies in memory as one of another does:
    /// the same numbers and addresses at the same places, whatever their
    /// ranges and names. A struct and an extern struct of the same fields
    /// are the same registers, and lie so only where there is no padding.
    pub fn lies_as(&self, a: TyId, b: TyId) -> bool {
        let mut todo = vec![(a, b)];
        while let Some((a, b)) = todo.pop() {
            if self.same(a, b) {
                continue;
            }
            if self.size(a).is(self.size(b)).no() {
                return false;
            }
            match (self.kind(a), self.kind(b)) {
                (TyKind::Tuple(from), TyKind::Tuple(to)) => {
                    if from.len() != to.len() || self.offsets(from).ne(self.offsets(to)) {
                        return false;
                    }
                    todo.extend(from.iter().zip(to).map(|(f, t)| (f.ty, t.ty)));
                }
                (TyKind::Array { len, elem }, TyKind::Array { len: other, elem: to }) if len.is(other).may() => todo.push((*elem, *to)),
                (TyKind::Tuple(_) | TyKind::Array { .. }, _) | (_, TyKind::Tuple(_) | TyKind::Array { .. }) => return false,
                _ => {
                    if self.is_float(a) != self.is_float(b) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// The parts of a value of the type that are no struct, tuple or array,
    /// in the order of their registers: where each starts in memory, and
    /// what it is.
    pub fn leaves(&self, ty: TyId) -> Vec<(u64, TyId)> {
        let mut out = Vec::new();
        let mut todo: Vec<(TyId, u64)> = vec![(ty, 0)];
        while let Some((ty, at)) = todo.pop() {
            match self.held(ty) {
                TyKind::Tuple(fields) => {
                    let start = todo.len();
                    todo.extend(self.offsets(fields).zip(fields.iter()).map(|(offset, field)| (field.ty, at + offset)));
                    todo[start..].reverse();
                }
                TyKind::Array { len, elem } => {
                    let each = self.laid(*elem);
                    if self.count(*elem) > 0 {
                        todo.extend((0..len.laid()).rev().map(|i| (*elem, at + i * each)));
                    }
                }
                TyKind::Error | TyKind::Unsure => {}
                _ => out.push((at, ty)),
            }
        }
        out
    }

    /// What a struct, a tuple or an array `to` is made of, in the order of its
    /// registers: each field, and an element with how many of it there are,
    /// with the type of what it is given in a value of `from`, none where
    /// that has nothing for it. None for what has no parts.
    ///
    /// The two types are gone through together, as a literal is given to a
    /// place part by part, so what comes after an address that becomes a
    /// slice, or a field that is given by its name, is still met by its own.
    /// What is said of two types by their registers is said by this: the
    /// numbers of the registers are not the same in both.
    pub fn given_below(&self, from: Option<TyId>, to: TyId) -> Option<Vec<(Option<TyId>, TyId, u64)>> {
        match self.held(to) {
            TyKind::Tuple(fields) => {
                let given = |at| from.and_then(|from| self.field_given(from, to, at));
                Some(fields.iter().enumerate().map(|(at, field)| (given(at), field.ty, 1)).collect())
            }
            TyKind::Array { len, elem } => {
                let given = match from.map(|from| self.held(from)) {
                    Some(TyKind::Array { elem, .. }) => Some(*elem),
                    _ => None,
                };
                Some(vec![(given, *elem, len.laid())])
            }
            _ => None,
        }
    }

    /// The parts of a value of `to` that are no struct, tuple or array, each
    /// with the type of what it is given in a value of `from`
    /// (`given_below`). Parts of the same two types are one: what is asked is
    /// asked of all of them, and an array may have a billion elements.
    pub fn parts_given(&self, from: TyId, to: TyId) -> Vec<(Option<TyId>, TyId)> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut todo = vec![(Some(from), to)];
        while let Some((from, to)) = todo.pop() {
            if !seen.insert((from, to)) {
                continue;
            }
            match self.given_below(from, to) {
                Some(parts) => todo.extend(parts.into_iter().filter(|(_, _, times)| *times > 0).map(|(from, to, _)| (from, to))),
                None => out.push((from, to)),
            }
        }
        out
    }

    /// The type that the part for a field of `ty` has in `given`, the type
    /// of a literal that is given for one of `ty`. That type has the fields
    /// as they are written, so one that is given by its name is found by it.
    pub fn field_given(&self, given: TyId, ty: TyId, field: usize) -> Option<TyId> {
        match (self.kind(given), self.kind(ty)) {
            (TyKind::Tuple(fields), of) => {
                let name = match of {
                    TyKind::Tuple(own) => own.get(field)?.name.as_ref(),
                    _ => None,
                };
                let named = name.and_then(|name| fields.iter().find(|field| field.name.as_ref() == Some(name)));
                let placed = || fields.get(field).filter(|field| name.is_none() || field.name.is_none());
                named.or_else(placed).map(|field| field.ty)
            }
            (TyKind::Array { elem, .. }, _) => Some(*elem),
            _ => None,
        }
    }

    /// The same with the two numbers that a slice is: each register of a
    /// value that holds no enum, where it starts, and the scalar it is.
    pub fn layout(&self, ty: TyId) -> Vec<(u64, TyId)> {
        let mut out = Vec::new();
        for (at, ty) in self.leaves(ty) {
            match self.held(ty) {
                TyKind::Slice { .. } => out.extend([(at, TyId::U32), (at + 4, TyId::U32)]),
                _ => out.push((at, ty)),
            }
        }
        out
    }

    pub fn is_bool(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Bool)
    }
    pub fn is_unit(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Tuple(fields) if fields.is_empty())
    }

    pub fn tuple(&mut self, fields: Fields) -> TyId {
        self.intern(TyKind::Tuple(fields))
    }
    pub fn array(&mut self, len: impl Into<Count>, elem: TyId) -> TyId {
        self.intern(TyKind::Array { len: len.into(), elem })
    }
    pub fn named(&mut self, name: &str, of: TyId) -> TyId {
        self.intern(TyKind::Named { name: name.to_string(), of, brand: Brand::No })
    }
    /// `type Name = brand T`: a type of its own, held as `of` is.
    /// `declared`: the number of the declaration, among those of types.
    pub fn branded(&mut self, name: &str, of: TyId, declared: u32) -> TyId {
        self.brands.insert(declared, name.to_string());
        self.intern(TyKind::Named { name: name.to_string(), of, brand: Brand::Declared(declared) })
    }
    /// A declared type under another name, which another module has for it.
    pub fn known_as(&mut self, ty: TyId, name: &str) -> TyId {
        let (of, brand) = match *self.written(ty) {
            TyKind::Named { of, brand, .. } => (of, brand),
            _ => (ty, Brand::No),
        };
        self.intern(TyKind::Named { name: name.to_string(), of, brand })
    }
    /// The brand that a generic type, `name`, gives for these arguments.
    /// `number`: which generic type.
    pub fn applied(&mut self, name: &str, number: u32, of: TyId, args: Vec<BrandArg>) -> TyId {
        let args = args.into_iter().map(|arg| match arg {
            BrandArg::Type(ty) => ty,
            BrandArg::Func(id, name) => self.made(TyId::UNIT, vec![(id, name)]),
            BrandArg::Number(number) => {
                let units = match number {
                    Side::Known(n) => Side::Known(n + BELOW),
                    open => Amount::computed(Step::Op(BinOp::Add), [open, Side::Known(BELOW.into())]),
                };
                self.array(units.count().expect("a number of a type"), TyId::UNIT)
            }
        });
        let args = args.map(|ty| Field { name: None, ty }).collect();
        let args = self.tuple(Fields::packed(args));
        self.intern(TyKind::Named { name: name.to_string(), of, brand: Brand::Applied(number, args) })
    }

    /// `[Name]T`, the table that the brand `index` indexes: a brand too, of
    /// the slice or the array `of`.
    pub fn table(&mut self, of: TyId, index: TyId) -> TyId {
        self.intern(TyKind::Named { name: String::new(), of, brand: Brand::Table(index) })
    }

    /// Whether two types are of one brand, or neither is of any. Two
    /// tables that claim one brand are: whether the elements of one are
    /// those of the other is asked as of any slice or array. Two types made
    /// with other functions are of two brands, and one made with some is of
    /// none beside what is made with none (reference 8.5).
    pub fn same_brand(&self, a: TyId, b: TyId) -> bool {
        !self.made_apart(a, b) && self.one_brand(a, b).is_some_and(|named| named.into_iter().all(|(a, b)| self.exactly(a, b)))
    }

    /// What has to be one type for two types to be of one brand, or neither
    /// of any: what indexes two tables, and what a generic type was given
    /// for each. None where they are of two whatever is.
    fn one_brand(&self, a: TyId, b: TyId) -> Option<Vec<(TyId, TyId)>> {
        let (Some(a), Some(b)) = (self.brand(a), self.brand(b)) else {
            return (self.brand(a) == self.brand(b)).then(Vec::new);
        };
        match (self.written(a), self.written(b)) {
            (TyKind::Named { brand: Brand::Table(a), .. }, TyKind::Named { brand: Brand::Table(b), .. }) => Some(vec![(*a, *b)]),
            (TyKind::Named { brand: Brand::Applied(x, a), .. }, TyKind::Named { brand: Brand::Applied(y, b), .. }) => {
                (x == y).then(|| vec![(*a, *b)])
            }
            _ => (self.plain(a) == self.plain(b)).then(Vec::new),
        }
    }

    /// The table a type is, or an address of, and the brand that indexes it.
    pub fn table_of(&self, ty: TyId) -> Option<(TyId, TyId)> {
        let table = |ty: TyId| match self.written(self.brand(ty)?) {
            TyKind::Named { brand: Brand::Table(index), .. } => Some((ty, *index)),
            _ => None,
        };
        table(ty).or_else(|| match self.kind(ty) {
            TyKind::Pointer { to, .. } => table(*to),
            _ => None,
        })
    }

    /// The brand a type is, as it is declared: a name for a brand is the
    /// brand. None for a type that is no brand.
    pub fn brand(&self, ty: TyId) -> Option<TyId> {
        self.facts[ty.0 as usize].brand
    }

    /// The number of the declaration of the brand that a type is, and its
    /// name there: none for one that a generic type gives, or a table.
    pub fn declared_brand(&self, ty: TyId) -> Option<(u32, &str)> {
        match self.written(self.brand(ty)?) {
            TyKind::Named { brand: Brand::Declared(id), .. } => Some((*id, &self.brands[id])),
            _ => None,
        }
    }

    /// The first two declared brands, at one place of two types, that are
    /// two brands and read alike: the `RopeId` of two files.
    pub fn brands_alike(&self, a: TyId, b: TyId) -> Option<(TyId, TyId)> {
        let mut todo = vec![(a, b)];
        let mut met = std::collections::HashSet::new();
        while let Some((a, b)) = todo.pop() {
            if a == b || !met.insert((a, b)) {
                continue;
            }
            if let (Some((x, _)), Some((y, _))) = (self.declared_brand(a), self.declared_brand(b)) {
                if x != y && self.show(a) == self.show(b) {
                    return Some((a, b));
                }
            }
            if self.brand(a).is_some() || self.brand(b).is_some() {
                continue;
            }
            match (self.kind(a), self.kind(b)) {
                (TyKind::Pointer { to: a, .. }, TyKind::Pointer { to: b, .. })
                | (TyKind::Many { to: a, .. }, TyKind::Many { to: b, .. })
                | (TyKind::Terminated { elem: a }, TyKind::Terminated { elem: b })
                | (TyKind::Slice { of: a, .. }, TyKind::Slice { of: b, .. })
                | (TyKind::Array { elem: a, .. }, TyKind::Array { elem: b, .. })
                | (TyKind::Optional(a), TyKind::Optional(b)) => todo.push((*a, *b)),
                (TyKind::Tuple(a), TyKind::Tuple(b)) if a.len() == b.len() => {
                    todo.extend(a.iter().zip(b).rev().map(|(a, b)| (a.ty, b.ty)));
                }
                _ => {}
            }
        }
        None
    }

    /// Whether a value of the type is of a brand, or is a struct or an
    /// array with one in it.
    pub fn holds_brand(&self, ty: TyId) -> bool {
        self.brand(ty).is_some()
            || match self.kind(ty) {
                TyKind::Tuple(fields) => fields.iter().any(|field| self.holds_brand(field.ty)),
                TyKind::Array { elem, .. } => self.holds_brand(*elem),
                _ => false,
            }
    }

    /// Whether a type that was refused is in it by value.
    pub fn holds_refused(&self, ty: TyId) -> bool {
        match self.kind(ty) {
            TyKind::Error | TyKind::Unsure => true,
            TyKind::Tuple(fields) => fields.iter().any(|field| self.holds_refused(field.ty)),
            TyKind::Array { elem, .. } => self.holds_refused(*elem),
            _ => false,
        }
    }

    /// The type a brand is a brand of, as its declaration writes it.
    pub fn brand_of(&self, ty: TyId) -> Option<TyId> {
        match self.written(self.brand(ty)?) {
            TyKind::Named { of, .. } => Some(*of),
            _ => None,
        }
    }

    /// The type a value of a brand is read as where it is compared: the
    /// type the brand is of, and that one's if it is a brand too. A type
    /// that is no brand is read as it is.
    pub fn unbranded(&self, ty: TyId) -> TyId {
        self.facts[ty.0 as usize].unbranded
    }

    /// Whether every value in a value of the type is of a literal type:
    /// it is written out of untyped constants alone.
    pub fn untyped(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].untyped
    }
    pub fn lit(&mut self, set: LitSet) -> TyId {
        self.intern(TyKind::Lit(set))
    }
    pub fn enumeration(&mut self, variants: Vec<Variant>) -> TyId {
        self.intern(TyKind::Enum(variants))
    }

    /// Whether a value of the type holds an enum, at any depth: such a
    /// value is held whole in registers wherever it is used.
    pub fn holds_enum(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].enums
    }

    /// Whether an assignment of a value of the type may be left with some
    /// of its parts set and others not, where one of them leaves the
    /// statement: a value of several registers, but for an enum, which is
    /// always one of its variants (reference 4.5).
    pub fn set_by_parts(&self, ty: TyId) -> bool {
        self.count(ty) > 1 && self.variants(ty).is_none()
    }

    /// The variants of an enum.
    pub fn variants(&self, ty: TyId) -> Option<&[Variant]> {
        match self.kind(ty) {
            TyKind::Enum(variants) => Some(variants),
            _ => None,
        }
    }

    /// The variant of an enum that has the name: the first of them.
    pub fn variant_named(&self, ty: TyId, name: &str) -> Option<usize> {
        self.enums.get(&self.bare(ty))?.by_name.get(name).map(|&index| index as usize)
    }

    /// Whether an enum's every variant is a unit variant: such enums are
    /// compared with `==`.
    pub fn unit_variants(&self, ty: TyId) -> bool {
        self.variants(ty).is_some_and(|variants| variants.iter().all(|v| v.payload.is_none()))
    }

    /// What the tag of an enum is in memory: the smallest unsigned integer
    /// that counts the variants.
    pub fn tag(&self, ty: TyId) -> TyId {
        match self.variants(ty).map_or(0, <[Variant]>::len) {
            0..=256 => TyId::U8,
            257..=65536 => TyId::U16,
            _ => TyId::U32,
        }
    }

    /// The wasm type of each slot of an enum, in order: its registers after
    /// the tag.
    pub fn slots(&self, ty: TyId) -> &[ValType] {
        self.enums.get(&self.bare(ty)).map_or(&[], |layout| &layout.slots)
    }

    /// Which registers of a value of the enum are field `field` of its
    /// variant `variant`: the first, and how many.
    pub fn payload_field(&self, ty: TyId, variant: usize, field: usize) -> (u32, u32) {
        match self.variants(ty).and_then(|variants| variants[variant].payload) {
            Some(payload) => {
                let (first, count) = self.field_registers(payload, field);
                (first + 1, count)
            }
            None => (0, 0),
        }
    }

    /// The registers of one field of a variant's payload: for each, the
    /// wasm type its value has by itself and the type of its slot.
    pub fn field_slots(&self, ty: TyId, variant: usize, field: usize) -> Vec<(ValType, ValType)> {
        let payload = self.variants(ty).and_then(|variants| variants[variant].payload);
        let Some(of) = payload.and_then(|payload| self.fields(payload)).map(|fields| fields[field].ty) else { return Vec::new() };
        // (the payload's first register is the enum's second, after the tag)
        let first = self.payload_field(ty, variant, field).0 as usize - 1;
        self.val_types(of).into_iter().zip(self.slots(ty)[first..].iter().copied()).collect()
    }

    /// The registers of a variant's payload, in order: for each, the wasm
    /// type its value has by itself and the type of the slot it is held
    /// in. The payload's first register is the enum's second, after the tag.
    pub fn variant_registers(&self, ty: TyId, variant: usize) -> Vec<(ValType, ValType)> {
        let payload = self.variants(ty).and_then(|variants| variants[variant].payload);
        let own = payload.map_or(Vec::new(), |payload| self.val_types(payload));
        own.into_iter().zip(self.slots(ty).iter().copied()).collect()
    }

    /// The fields of a tuple or a struct.
    pub fn fields(&self, ty: TyId) -> Option<&Fields> {
        match self.kind(ty) {
            TyKind::Tuple(fields) => Some(fields),
            _ => None,
        }
    }

    /// How many wasm values a value of the type is held in.
    pub fn count(&self, ty: TyId) -> u64 {
        self.facts[ty.0 as usize].registers
    }

    /// The fewest wasm values that a value of the type is held in, whatever
    /// the numbers and the types are that a generic's own declaration does
    /// not know, and whether it may be more. A type parameter with no class
    /// may be a type of none, `()` or a `[0]u8`.
    pub fn fewest(&self, ty: TyId) -> (u64, bool) {
        let sum = |a: (u64, bool), b: (u64, bool)| (a.0.saturating_add(b.0), a.1 || b.1);
        match self.kind(ty) {
            TyKind::Param { class: None, .. } => (0, true),
            TyKind::Param { .. } => (1, true),
            TyKind::Array { len, elem } => {
                let (each, more) = self.fewest(*elem);
                (each.saturating_mul(len.least()), more || len.known().is_none())
            }
            TyKind::Tuple(fields) => fields.iter().map(|field| self.fewest(field.ty)).fold((0, false), sum),
            TyKind::Enum(variants) => {
                let payloads = variants.iter().filter_map(|variant| variant.payload).map(|payload| self.fewest(payload));
                sum((1, false), payloads.fold((0, false), |a, b| (a.0.max(b.0), a.1 || b.1)))
            }
            TyKind::Optional(of) => self.fewest(*of),
            _ => (self.count(ty), false),
        }
    }

    /// Its bytes in memory (reference 10.4).
    pub fn size(&self, ty: TyId) -> Count {
        self.facts[ty.0 as usize].size.map_or_else(|| self.sizes[&ty].clone(), Count::from)
    }

    /// How many bytes a value of the type takes where it is laid out: its
    /// size, with one byte for each type parameter. In the check of a
    /// generic's declaration it tells the parts of a value apart by where
    /// they lie, and nothing that is said may rest on it.
    pub fn laid(&self, ty: TyId) -> u64 {
        self.facts[ty.0 as usize].laid
    }

    /// Whether C has a layout for a type too, so that it may be a field of
    /// an extern struct (reference 9.6).
    pub fn has_c_layout(&self, ty: TyId) -> bool {
        match self.kind(ty) {
            TyKind::Array { elem, .. } => self.has_c_layout(*elem),
            TyKind::Tuple(fields) => fields.aligned,
            TyKind::Bool | TyKind::Int { .. } | TyKind::F32 | TyKind::F64 => self.laid(ty) <= 8,
            TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } | TyKind::Slice { .. } | TyKind::Optional(_) => true,
            // (one that names itself is behind an address)
            _ => false,
        }
    }

    /// What an address of it is a multiple of, where the compiler places it.
    pub fn align(&self, ty: TyId) -> u64 {
        self.facts[ty.0 as usize].align as u64
    }

    /// What the type counts written out in full (reference 2.12): as it is
    /// declared, and `held` by value, where an array counts each element.
    pub fn parts(&self, ty: TyId, held: bool) -> u64 {
        let facts = &self.facts[ty.0 as usize];
        if held {
            facts.held
        } else {
            facts.parts
        }
    }

    /// Whether a literal type is among its parts, or the address of a
    /// literal that is not laid out yet: it is no type to hold yet.
    pub fn literal(&self, ty: TyId) -> bool {
        let facts = &self.facts[ty.0 as usize];
        facts.literal || facts.unlaid
    }

    /// The field of a struct that has the name: the first of them.
    pub fn field_named(&self, ty: TyId, name: &str) -> Option<usize> {
        let fields = self.fields(ty)?;
        match self.wide.get(&self.facts[ty.0 as usize].bare) {
            Some(wide) => wide.by_name.get(name).map(|&index| index as usize),
            None => fields.iter().position(|f| f.name.as_deref() == Some(name)),
        }
    }

    /// Whether `x.name` is a part of an `x` of the type: a field, also of
    /// the struct a pointer points to, and the address and the length of
    /// what has elements. A many-pointer has no length.
    pub fn has_member(&self, ty: TyId, name: &str) -> bool {
        if matches!(self.kind(ty), TyKind::Many { .. }) {
            return name == "ptr";
        }
        let held = match *self.kind(ty) {
            TyKind::Pointer { to, .. } => to,
            _ => ty,
        };
        match self.kind(held) {
            TyKind::Slice { .. } | TyKind::Array { .. } | TyKind::Terminated { .. } => matches!(name, "ptr" | "len"),
            _ => self.field_named(held, name).is_some(),
        }
    }

    /// Which registers of a value of the type are field `index` of it:
    /// the first, and how many.
    pub fn field_registers(&self, ty: TyId, index: usize) -> (u32, u32) {
        match self.held(ty) {
            TyKind::Tuple(fields) => {
                let first = match self.wide.get(&self.facts[ty.0 as usize].bare) {
                    Some(wide) => wide.first[index],
                    None => fields[..index].iter().map(|f| self.count(f.ty)).sum::<u64>() as u32,
                };
                (first, self.count(fields[index].ty) as u32)
            }
            TyKind::Array { elem, .. } => {
                let each = self.count(*elem);
                ((each * index as u64) as u32, each as u32)
            }
            // (a slice is its address, then its length)
            TyKind::Slice { .. } => (index as u32, 1),
            _ => (0, 0),
        }
    }

    /// The registers of a value of the type, in order, each with what
    /// tells it apart in the name of a variable's local: `x`, `origin_x`,
    /// `0`, and nothing for a value of one register that is no part.
    pub fn registers(&self, ty: TyId) -> Vec<(String, ValType)> {
        let mut out = Vec::new();
        // (type, the name so far, whether it is a part)
        let mut todo: Vec<(TyId, String, bool)> = vec![(ty, String::new(), false)];
        while let Some((ty, prefix, part)) = todo.pop() {
            let named = |inner: String| if part { format!("{prefix}_{inner}") } else { inner };
            match self.held(ty) {
                TyKind::Tuple(fields) => {
                    for (i, field) in fields.iter().enumerate().rev() {
                        let name = field.name.clone().unwrap_or_else(|| i.to_string());
                        todo.push((field.ty, named(name), true));
                    }
                }
                TyKind::Array { len, elem } => {
                    for i in (0..len.laid()).rev() {
                        todo.push((*elem, named(i.to_string()), true));
                    }
                }
                // (an enum of one register is named as a number is)
                TyKind::Enum(_) if self.count(ty) > 1 => {
                    out.push((named("tag".to_string()), ValType::I32));
                    out.extend(self.slots(ty).iter().enumerate().map(|(j, slot)| (named(j.to_string()), *slot)));
                }
                TyKind::Slice { .. } => {
                    out.push((named("ptr".to_string()), ValType::I32));
                    out.push((named("len".to_string()), ValType::I32));
                }
                _ => {
                    if let Some(val) = self.val_type(ty) {
                        out.push((prefix, val));
                    }
                }
            }
        }
        out
    }

    /// The names of the registers of a global named `name`, which are the
    /// names its wasm globals have and, from the name it is exported
    /// under, the names of its exports: the name itself for a global of
    /// one register, whatever its type, and the name with what tells the
    /// register apart for one of several (`size_w`, `size_h`).
    pub fn global_names(&self, ty: TyId, name: &str) -> Vec<String> {
        let registers = self.registers(ty);
        if registers.len() == 1 {
            return vec![name.to_string()];
        }
        registers.into_iter().map(|(suffix, _)| format!("{name}_{suffix}")).collect()
    }

    /// The wasm values a value of the type is held in, in order.
    pub fn val_types(&self, ty: TyId) -> Vec<ValType> {
        let mut out = Vec::new();
        let mut todo = vec![ty];
        while let Some(ty) = todo.pop() {
            match self.held(ty) {
                TyKind::Tuple(fields) => todo.extend(fields.iter().rev().map(|f| f.ty)),
                TyKind::Array { len, elem } => {
                    if self.count(*elem) > 0 {
                        todo.extend((0..len.laid()).map(|_| *elem));
                    }
                }
                // The tag, then the slots
                TyKind::Enum(_) => {
                    out.push(ValType::I32);
                    out.extend(self.slots(ty));
                }
                TyKind::Slice { .. } => out.extend([ValType::I32, ValType::I32]),
                _ => out.extend(self.val_type(ty)),
            }
        }
        out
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
    /// An integer, or a value of a type parameter that is one.
    pub fn is_whole(&self, ty: TyId) -> bool {
        self.is_int(ty) || self.in_class(ty, Class::Int)
    }
    /// A step on numbers as it is made in a type: the one on floats is another
    /// than the one on whole numbers, and another in each float type.
    pub fn step_in(&self, step: Step, ty: TyId) -> Step {
        let ty = self.plain(self.unbranded(ty));
        if !self.is_float(ty) && !self.in_class(ty, Class::Float) {
            return step;
        }
        let float = match step {
            Step::Op(op) => FloatStep::Op(op),
            Step::Neg => FloatStep::Neg,
            Step::Abs => FloatStep::Abs,
            Step::Min => FloatStep::Min,
            Step::Max => FloatStep::Max,
            Step::Complement(_) | Step::Float(..) | Step::Cast(..) | Step::Within => return step,
        };
        Step::Float(float, ty)
    }
    pub fn is_float(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::F32 | TyKind::F64)
    }
    pub fn is_number(&self, ty: TyId) -> bool {
        self.is_int(ty) || self.is_float(ty)
    }
    pub fn is_number_or_literal(&self, ty: TyId) -> bool {
        self.is_number(ty) || matches!(self.written(ty), TyKind::Lit(_))
    }

    /// (bits, signed) of an integer type.
    pub fn int(&self, ty: TyId) -> Option<(u16, bool)> {
        match self.kind(ty) {
            TyKind::Int { bits, signed, .. } => Some((*bits, *signed)),
            _ => None,
        }
    }

    pub fn bound(&self, ty: TyId) -> Option<Count> {
        match self.kind(ty) {
            TyKind::Int { bound, .. } => bound.clone(),
            _ => None,
        }
    }

    /// The type without its ranges: `u32` for `u32#6`, `(u32, u8)` for
    /// `(u32#6, u8)`.
    pub fn base(&self, ty: TyId) -> TyId {
        self.facts[ty.0 as usize].unranged
    }

    /// `base#bound`, or the base where the bound is all of it. A brand is
    /// its own type whatever is known of a value of it: it has the range
    /// its declaration writes.
    pub fn ranged(&mut self, base: TyId, bound: impl Into<Count>) -> TyId {
        if self.brand(base).is_some() {
            return base;
        }
        match *self.kind(base) {
            TyKind::Int { bits, signed: false, .. } => {
                let bound = bound.into();
                let all = bits < 64 && Count::from(1u64 << bits).at_most(&bound) == Answer::Yes;
                self.intern(TyKind::Int { bits, signed: false, bound: if all { None } else { Some(bound) } })
            }
            _ => base,
        }
    }

    /// The parts that a type held by value has where each length that is not
    /// known is the least it may be, and one at least.
    pub fn least_parts(&self, ty: TyId) -> u64 {
        if self.facts[ty.0 as usize].unsure && self.parts(ty, true) <= MAX_PARTS {
            let of = |ty: TyId| self.least_parts(ty);
            return match self.kind(ty) {
                TyKind::Array { len, elem } => len.least().max(1).saturating_mul(of(*elem)).saturating_add(1),
                TyKind::Tuple(fields) => fields.iter().fold(1, |sum: u64, field| sum.saturating_add(of(field.ty))),
                TyKind::Enum(variants) => variants.iter().filter_map(|v| v.payload).fold(1, |sum: u64, ty| sum.saturating_add(of(ty))),
                _ => self.parts(ty, true),
            };
        }
        self.parts(ty, true)
    }

    /// The least bytes that a type has, for any number in it.
    fn least_size(&self, ty: TyId) -> BigInt {
        self.size(ty).ends().least.unwrap_or_default()
    }

    /// Takes a type to have at most so many bytes, as each that an instance
    /// has does: the numbers that would give it more are none's.
    pub fn limit(&self, ty: TyId, most: &BigInt) {
        let Count::Open(size) = self.size(ty) else { return };
        match self.kind(ty) {
            TyKind::Tuple(fields) => {
                let rest = most - self.least_size(ty);
                for field in fields.iter() {
                    self.limit(field.ty, &(&rest + self.least_size(field.ty)));
                }
            }
            _ => size.limit(most),
        }
    }

    /// The least and the most an integer type holds, for any bound of it.
    pub fn ends(&self, ty: TyId) -> Ends {
        let Some((bits, signed)) = self.int(ty) else { return Ends::default() };
        let half = BigInt::from(1) << (bits - 1);
        if signed {
            return Ends { least: Some(-half.clone()), most: Some(half - 1) };
        }
        let most = match self.bound(ty) {
            Some(bound) => bound.ends().most.map(|bound| bound - 1),
            None => Some(half * 2 - 1),
        };
        Ends { least: Some(BigInt::ZERO), most }
    }

    /// Whether an integer type has every value of its bits: a range of all
    /// of them is the type.
    pub fn whole(&self, ty: TyId) -> Answer {
        match self.kind(ty) {
            TyKind::Int { bits, bound: Some(bound), .. } => bound.is(1u128 << bits),
            _ => Answer::Yes,
        }
    }

    /// Whether a number is a value of an integer type.
    pub fn takes(&self, ty: TyId, number: &Side) -> Answer {
        let ends = self.ends(ty);
        let (Some(least), Some(most)) = (ends.least, ends.most) else { return Answer::Some };
        // (each is past the one before the least)
        let above = Side::Known(least - 1).below(number);
        above.and(match self.bound(ty) {
            Some(bound) => number.below(&Side::from(&bound)),
            None => number.below(&Side::Known(most + 1)),
        })
    }

    /// The least and the most an integer type holds: of a range whose bound
    /// is not known, the most that it may hold for some bound.
    pub fn int_range(&self, ty: TyId) -> Option<(i128, i128)> {
        match *self.kind(ty) {
            TyKind::Int { bound: Some(Count::Known(n)), .. } => Some((0, n.get() as i128 - 1)),
            TyKind::Int { bits, signed: true, .. } => Some((-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)),
            TyKind::Int { bits, signed: false, .. } => Some((0, (1i128 << bits) - 1)),
            _ => None,
        }
    }

    /// Whether a value of `from` is a value of `to` with nothing written: the
    /// same type, or a number that widens within its kind (reference 2.10).
    pub fn widens(&self, from: TyId, to: TyId) -> bool {
        from.is_error() || to.is_error() || self.holds(Asked::Widens, from, to)
    }

    /// Whether a `from` is given where a `to` is wanted: a value of it is
    /// one of `to` as it is (`widens`), or it is a `*[N]T` and `to` a
    /// slice, which is that address and the length N.
    pub fn converts(&self, from: TyId, to: TyId) -> bool {
        self.widens(from, to) || self.slices(from, to).is_some()
    }

    /// Whether the address of what is laid out as `laid` is, as it is, one
    /// of the type `ty`: a pointer to it, or to the elements of an array.
    pub fn laid_for(&self, laid: TyId, ty: TyId) -> bool {
        match *self.held(ty) {
            TyKind::Pointer { mutable, to } => self.reads_as(laid, to, mutable),
            TyKind::Many { mutable, to: of } | TyKind::Slice { mutable, of } => {
                matches!(*self.kind(laid), TyKind::Array { elem, .. } if self.reads_as(elem, of, mutable))
            }
            _ => false,
        }
    }

    /// Of a `*[N]T` given for a slice: N. A slice that only reads may read
    /// each element as a type it is read as. An optional of one is given
    /// for an optional of the other: none stays none, as its address is 0.
    pub fn slices(&self, from: TyId, to: TyId) -> Option<Count> {
        let from = match (self.present(from), self.present(to)) {
            (Some(_), None) => return None,
            (of, _) => of.unwrap_or(from),
        };
        // (a brand of a slice is made of one with `as`)
        if self.brand(self.there(to)).is_some() {
            return None;
        }
        match (self.kind(from), self.held(to)) {
            (TyKind::Pointer { mutable: fm, to: ft }, TyKind::Slice { mutable: tm, of }) => match self.kind(*ft) {
                TyKind::Array { len, elem } if (*fm || !*tm) && self.reads_as(*elem, *of, *tm) => Some(len.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn val_type(&self, ty: TyId) -> Option<ValType> {
        Some(match self.held(ty) {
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
            // An enum that is its tag alone
            TyKind::Enum(_) if self.count(ty) == 1 => ValType::I32,
            TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } | TyKind::Func { .. } => ValType::I32,
            _ => return None,
        })
    }

    /// The type in the name of an instance: the same text for two types
    /// exactly where they are one, with the names taken out but for a brand's.
    /// Its characters are those a name in a WAT file may have: `<` and `>`
    /// for parentheses, `'` for brackets, `|` for a comma, `.` for a space.
    /// A type that names itself ends where it comes round again, in how deep
    /// that was (`@0`). The text of a type may be far longer than the type:
    /// it is cut where nothing can come of the rest (`MAX_KEY`).
    pub fn key(&self, ty: TyId, home: &dyn Fn(Home) -> String) -> String {
        const MAX_KEY: usize = 1 << 20;
        // What is still to write: a type and how deep it is in the whole,
        // text, or the end of the last name that was opened
        enum Piece {
            Type(TyId, u32),
            Text(String),
            Close,
        }
        let mut out = String::new();
        let mut open: Vec<(&str, u32)> = Vec::new();
        let mut todo = vec![Piece::Type(ty, 0)];
        while let Some(piece) = todo.pop() {
            if out.len() > MAX_KEY {
                break;
            }
            let (ty, depth) = match piece {
                Piece::Text(text) => {
                    out.push_str(&text);
                    continue;
                }
                Piece::Close => {
                    open.pop();
                    continue;
                }
                Piece::Type(ty, depth) => (ty, depth),
            };
            let back = |name: &str| open.iter().find(|(of, _)| *of == name).map(|&(_, depth)| depth);
            // A type that names itself, written out one time or more, is
            // the type of the name in it that it is
            let kind = self.written(ty);
            if self.knotted(ty) && matches!(kind, TyKind::Tuple(_) | TyKind::Enum(_)) {
                let whole = self.names_in(ty).into_iter().find(|&named| {
                    let (TyKind::Named { name, .. } | TyKind::Rec { name, .. }) = self.written(named) else { return false };
                    back(name) != Some(depth) && self.same(ty, named)
                });
                if let Some(named) = whole {
                    todo.push(Piece::Type(named, depth));
                    continue;
                }
            }
            match kind {
                TyKind::Error | TyKind::Unsure => out.push('?'),
                TyKind::None => out.push_str("none"),
                TyKind::Bool => out.push_str("bool"),
                TyKind::F32 => out.push_str("f32"),
                TyKind::F64 => out.push_str("f64"),
                TyKind::Int { bits, signed, bound } => {
                    out.push_str(&format!("{}{bits}", if *signed { 'i' } else { 'u' }));
                    if let Some(n) = bound {
                        out.push_str(&format!("#{n}"));
                    }
                }
                TyKind::Lit(set) => out.push_str(&set.show()),
                TyKind::Param { name, .. } => out.push_str(name),
                TyKind::Unlaid(of) | TyKind::Either(of) => todo.push(Piece::Type(*of, depth)),
                TyKind::Named { name, of, brand } => {
                    // (neither has a name of its own that what is in it may
                    // be known by)
                    if let Brand::Applied(_, by) | Brand::Table(by) = *brand {
                        let (end, begin) = match *brand {
                            Brand::Applied(id, _) => ("", format!("~{}:{name}", home(Home::Applied(id)))),
                            _ => ("'", "~'".into()),
                        };
                        todo.push(Piece::Text(end.into()));
                        todo.push(Piece::Type(by, 0));
                        todo.push(Piece::Text(begin));
                        todo.push(Piece::Type(*of, depth));
                        continue;
                    }
                    // (a name for a type of the same name is that one)
                    if matches!((brand, self.written(*of)), (Brand::No, TyKind::Named { name: inner, .. }) if inner == name) {
                        todo.push(Piece::Type(*of, depth));
                        continue;
                    }
                    if let Some(depth) = back(name) {
                        out.push_str(&format!("@{depth}"));
                        continue;
                    }
                    if let Brand::Declared(_) = brand {
                        todo.push(Piece::Text(self.brand_in_key(*brand, name, home)));
                    }
                    todo.push(Piece::Close);
                    todo.push(Piece::Type(*of, depth));
                    open.push((name, depth));
                }
                TyKind::Made { of, with } => {
                    let with: Vec<String> = with.iter().map(|(id, name)| format!("{}:{name}", home(Home::Func(*id)))).collect();
                    todo.push(Piece::Text(format!("~{}", with.join("|"))));
                    todo.push(Piece::Type(*of, depth));
                }
                TyKind::Rec { name, .. } => match back(name) {
                    Some(depth) => out.push_str(&format!("@{depth}")),
                    None => {
                        let of = self.facts[ty.0 as usize].bare;
                        if of == ty {
                            out.push_str(&format!("@{name}"));
                            continue;
                        }
                        if let Some(TyKind::Named { brand, .. }) = self.brand(ty).map(|brand| self.written(brand)) {
                            todo.push(Piece::Text(self.brand_in_key(*brand, name, home)));
                        }
                        todo.push(Piece::Close);
                        todo.push(Piece::Type(of, depth));
                        open.push((name, depth));
                    }
                },
                TyKind::Pointer { mutable, to } => {
                    out.push_str(if *mutable { "*mut." } else { "*" });
                    todo.push(Piece::Type(*to, depth + 1));
                }
                TyKind::Many { mutable, to } => {
                    out.push_str(if *mutable { "'*'mut." } else { "'*'" });
                    todo.push(Piece::Type(*to, depth + 1));
                }
                TyKind::Terminated { elem } => {
                    out.push_str("*'!'");
                    todo.push(Piece::Type(*elem, depth + 1));
                }
                TyKind::Slice { mutable, of } => {
                    out.push_str(if *mutable { "''mut." } else { "''" });
                    todo.push(Piece::Type(*of, depth + 1));
                }
                TyKind::Optional(of) => {
                    out.push('?');
                    todo.push(Piece::Type(*of, depth));
                }
                TyKind::Array { len, elem } => {
                    out.push_str(&format!("'{len}'"));
                    todo.push(Piece::Type(*elem, depth + 1));
                }
                TyKind::Tuple(fields) => {
                    out.push_str(if fields.aligned { "extern<" } else { "<" });
                    todo.push(Piece::Text(">".into()));
                    for (i, field) in fields.iter().enumerate().rev() {
                        todo.push(Piece::Type(field.ty, depth + 1));
                        let name = field.name.as_ref().map_or(String::new(), |name| format!("{name}:"));
                        todo.push(Piece::Text(if i > 0 { format!("|{name}") } else { name }));
                    }
                }
                // (the names of what it takes and gives are no part of it)
                TyKind::Func { params, results } => {
                    todo.push(Piece::Text(">".into()));
                    for (at, parts) in [("=><", results), ("<", params)] {
                        for (i, part) in parts.iter().enumerate().rev() {
                            todo.push(Piece::Type(part.ty, depth + 1));
                            if i > 0 {
                                todo.push(Piece::Text("|".into()));
                            }
                        }
                        todo.push(Piece::Text(at.into()));
                        if at != "<" {
                            todo.push(Piece::Text(">".into()));
                        }
                    }
                }
                TyKind::Enum(variants) => {
                    out.push_str("enum<");
                    todo.push(Piece::Text(">".into()));
                    for (i, variant) in variants.iter().enumerate().rev() {
                        if let Some(payload) = variant.payload {
                            todo.push(Piece::Type(payload, depth));
                        }
                        todo.push(Piece::Text(if i > 0 { format!("|{}", variant.name) } else { variant.name.clone() }));
                    }
                }
            }
        }
        out
    }

    /// What a type is made with, one step in: each type it names, each number
    /// that is a length or a bound of it, and each function it was made with.
    /// It is read as it is written, so a name has what it names and what its
    /// generic type was applied to. Every kind of type says here what it has:
    /// the match has no arm for the rest, so a kind that is added does not
    /// compile until it says so too. What asks whether something is in a type
    /// asks here (`Checker::mentions`), and forgets no part.
    pub fn has(&self, ty: TyId) -> Vec<Has<'_>> {
        let types = |of: &[TyId]| of.iter().map(|&ty| Has::Type(ty)).collect();
        fn fields(of: &Fields) -> impl Iterator<Item = Has<'_>> {
            of.iter().map(|field| Has::Type(field.ty))
        }
        match self.written(ty) {
            TyKind::Error | TyKind::Unsure | TyKind::Bool | TyKind::F32 | TyKind::F64 | TyKind::Lit(_) | TyKind::None => Vec::new(),
            // (a parameter is itself, and a type that names itself is the
            // one around it)
            TyKind::Param { .. } | TyKind::Rec { .. } => Vec::new(),
            TyKind::Int { bound, .. } => bound.iter().map(Has::Number).collect(),
            TyKind::Array { len, elem } => vec![Has::Number(len), Has::Type(*elem)],
            TyKind::Named { of, brand, .. } => match brand {
                Brand::No | Brand::Declared(_) => types(&[*of]),
                Brand::Applied(_, given) | Brand::Table(given) => types(&[*of, *given]),
            },
            TyKind::Made { of, with } => with.iter().map(|&(id, _)| Has::Func(id)).chain([Has::Type(*of)]).collect(),
            TyKind::Either(of) | TyKind::Unlaid(of) | TyKind::Optional(of) | TyKind::Slice { of, .. } => types(&[*of]),
            TyKind::Pointer { to, .. } | TyKind::Many { to, .. } => types(&[*to]),
            TyKind::Terminated { elem } => types(&[*elem]),
            TyKind::Tuple(of) => fields(of).collect(),
            TyKind::Func { params, results } => fields(params).chain(fields(results)).collect(),
            TyKind::Enum(variants) => variants.iter().filter_map(|variant| variant.payload).map(Has::Type).collect(),
        }
    }

    /// What follows a type that is a brand in the name of an instance: where
    /// the brand is declared, and the name it has there. `name`: the one it
    /// is written by.
    fn brand_in_key(&self, brand: Brand, name: &str, home: &dyn Fn(Home) -> String) -> String {
        match brand {
            Brand::Declared(id) => format!("~{}:{}", home(Home::Declared(id)), self.brands[&id]),
            Brand::Applied(id, _) => format!("~{}:{}", home(Home::Applied(id)), in_key(name)),
            _ => format!("~:{}", in_key(name)),
        }
    }

    /// The names written in a type, each once, and nothing of what they name.
    fn names_in(&self, ty: TyId) -> Vec<TyId> {
        let mut names = Vec::new();
        let mut todo = vec![ty];
        while let Some(ty) = todo.pop() {
            match self.written(ty) {
                TyKind::Named { .. } | TyKind::Rec { .. } => {
                    if !names.contains(&ty) {
                        names.push(ty);
                    }
                }
                TyKind::Pointer { to, .. } | TyKind::Many { to, .. } => todo.push(*to),
                TyKind::Slice { of, .. } | TyKind::Optional(of) | TyKind::Made { of, .. } | TyKind::Either(of) => todo.push(*of),
                TyKind::Array { elem, .. } | TyKind::Terminated { elem } => todo.push(*elem),
                TyKind::Tuple(fields) => todo.extend(fields.iter().rev().map(|field| field.ty)),
                TyKind::Func { params, results } => todo.extend(params.iter().chain(results).rev().map(|part| part.ty)),
                TyKind::Enum(variants) => todo.extend(variants.iter().rev().filter_map(|variant| variant.payload)),
                _ => {}
            }
        }
        names
    }

    /// The type as a message shows it.
    pub fn show(&self, ty: TyId) -> String {
        // What is still to write: a type, or text between types
        enum Piece {
            Type(TyId),
            Text(String),
        }
        fn listed(fields: &[Field], todo: &mut Vec<Piece>) {
            todo.push(Piece::Text(")".into()));
            for (i, field) in fields.iter().enumerate().rev() {
                todo.push(Piece::Type(field.ty));
                let name = field.name.as_ref().map_or(String::new(), |name| format!("{name}: "));
                todo.push(Piece::Text(if i > 0 { format!(", {name}") } else { name }));
            }
        }
        let mut out = String::new();
        let mut todo = vec![Piece::Type(ty)];
        while let Some(piece) = todo.pop() {
            let ty = match piece {
                Piece::Text(text) => {
                    out.push_str(&text);
                    continue;
                }
                Piece::Type(ty) => ty,
            };
            match self.written(ty) {
                TyKind::Error | TyKind::Unsure => out.push('?'),
                TyKind::None => out.push_str("none"),
                TyKind::Bool => out.push_str("bool"),
                TyKind::F32 => out.push_str("f32"),
                TyKind::F64 => out.push_str("f64"),
                TyKind::Int { bits, signed, bound } => {
                    out.push_str(&format!("{}{bits}", if *signed { 'i' } else { 'u' }));
                    if let Some(n) = bound {
                        out.push_str(&match n {
                            Count::Known(n) => format!("#{}", n.get()),
                            Count::Open(n) => n.as_bound().map(|n| format!("#{n}")).unwrap_or_default(),
                        });
                    }
                }
                TyKind::Lit(set) => out.push_str(&set.show()),
                TyKind::Named { name, brand: Brand::Applied(_, args), .. } => {
                    out.push_str(name);
                    if let TyKind::Tuple(args) = self.written(*args) {
                        out.push('(');
                        listed(args, &mut todo);
                    }
                }
                TyKind::Named { of, brand: Brand::Table(index), .. } => {
                    let writes = matches!(self.kind(*of), TyKind::Slice { mutable: true, .. });
                    let elem = match self.kind(*of) {
                        TyKind::Slice { of: elem, .. } | TyKind::Array { elem, .. } => *elem,
                        _ => *of,
                    };
                    out.push('[');
                    todo.extend([Piece::Type(elem), Piece::Text(if writes { "]mut ".into() } else { "]".into() }), Piece::Type(*index)]);
                }
                TyKind::Named { name, .. } | TyKind::Rec { name, .. } | TyKind::Param { name, .. } => out.push_str(name),
                // (one of a brand's arguments is a function alone)
                TyKind::Made { of: TyId::UNIT, with } => {
                    out.push_str(&with.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", "))
                }
                TyKind::Made { of, .. } => todo.push(Piece::Type(*of)),
                TyKind::Unlaid(of) | TyKind::Either(of) => todo.push(Piece::Type(*of)),
                TyKind::Pointer { mutable, to } => {
                    out.push_str(if *mutable { "*mut " } else { "*" });
                    todo.push(Piece::Type(*to));
                }
                TyKind::Many { mutable, to } => {
                    out.push_str(if *mutable { "[*]mut " } else { "[*]" });
                    todo.push(Piece::Type(*to));
                }
                TyKind::Terminated { elem } => {
                    out.push_str("*[!]");
                    todo.push(Piece::Type(*elem));
                }
                TyKind::Slice { mutable, of } => {
                    out.push_str(if *mutable { "[]mut " } else { "[]" });
                    todo.push(Piece::Type(*of));
                }
                TyKind::Optional(of) => {
                    out.push('?');
                    todo.push(Piece::Type(*of));
                }
                TyKind::Array { len, elem } => {
                    out.push_str(&format!("[{len}]"));
                    todo.push(Piece::Type(*elem));
                }
                TyKind::Enum(variants) => {
                    out.push_str("enum { ");
                    todo.push(Piece::Text(" }".into()));
                    for (i, variant) in variants.iter().enumerate().rev() {
                        if let Some(payload) = variant.payload {
                            todo.push(Piece::Type(payload));
                        }
                        todo.push(Piece::Text(if i > 0 { format!(", {}", variant.name) } else { variant.name.clone() }));
                    }
                }
                TyKind::Tuple(fields) => {
                    out.push_str(if fields.aligned { "extern (" } else { "(" });
                    listed(fields, &mut todo);
                }
                TyKind::Func { params, results } => {
                    out.push_str("func(");
                    // (a result that is a tuple written out is in
                    // parentheses of its own: `() -> ((u32, u32))`)
                    match &results[..] {
                        [] => {}
                        [Field { name: None, ty }] if !matches!(self.written(*ty), TyKind::Tuple(_)) => todo.push(Piece::Type(*ty)),
                        results => {
                            listed(results, &mut todo);
                            todo.push(Piece::Text("(".into()));
                        }
                    }
                    if !results.is_empty() {
                        todo.push(Piece::Text(" -> ".into()));
                    }
                    listed(params, &mut todo);
                }
            }
        }
        out
    }

    /// A function type as it is written, `(u32, u32) -> bool`: what a
    /// message says a function given has to be.
    pub fn show_signature(&self, params: &[Field], results: &[Field]) -> String {
        let list = |parts: &[Field], names: bool| {
            let part = |part: &Field| match &part.name {
                Some(name) if names => format!("{name}: {}", self.show(part.ty)),
                _ => self.show(part.ty),
            };
            parts.iter().map(part).collect::<Vec<_>>().join(", ")
        };
        let results = match results {
            [one] => self.show(one.ty),
            _ => format!("({})", list(results, true)),
        };
        format!("({}) -> {results}", list(params, false))
    }

    /// The type with its article: `an i32`, `an f64`, `a u64`.
    pub fn show_a(&self, ty: TyId) -> String {
        let shown = self.show(ty);
        format!("{} {shown}", article_for(&shown))
    }
}

/// The name of a brand in the name of an instance: that of an application,
/// `Set(u32, []u8)`, in the characters a type is written in there.
fn in_key(name: &str) -> String {
    name.replace(", ", "|").replace(": ", ":").replace('(', "<").replace(')', ">").replace(['[', ']'], "'").replace(' ', ".")
}

fn article_for(shown: &str) -> &'static str {
    // As the name is read: an i32, an f64 (an "eff"), an F, an Entity, a
    // u8, a bool, a Point
    let mut rest = shown.chars();
    let first = rest.next().unwrap_or('_');
    let letter = "AEFHILMNORSX".contains(first) && rest.clone().all(|c| c.is_ascii_digit());
    let number = matches!(first, 'i' | 'f') && rest.next().is_some_and(|c| c.is_ascii_digit());
    if letter || "AEIOaeio".contains(first) || number {
        "an"
    } else {
        "a"
    }
}
