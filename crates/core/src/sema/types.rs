//! The types a value can have. A type is interned: two ids are equal exactly
//! when the types are written alike, names included. A name is the type it
//! names (reference 2.11), so two types are the same type when they are
//! equal with every name taken out (`same`, `plain`).
//!
//! What a type is made of is known when it is interned, so what is asked of
//! it (its registers, its size, what it counts) is computed then from its
//! parts' answers: no walk here goes as deep as a type nests.

use std::collections::HashMap;

use super::consts::LitSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TyId(u32);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TyKind {
    /// What a refused expression has: it fits wherever it is used, so one
    /// mistake is one error, and it is never shown.
    Error,
    /// `()`: no value
    Bool,
    /// `bound` is the N of `u32#N`: the values are 0 to N - 1.
    Int {
        bits: u16,
        signed: bool,
        bound: Option<u64>,
    },
    F32,
    F64,
    /// A tuple, and with names a struct: its fields in order
    Tuple(Fields),
    /// `[N]T`, held by value
    Array {
        len: u32,
        elem: TyId,
    },
    /// `type Name = T`: the type `of`, which a message shows by its name
    Named {
        name: String,
        of: TyId,
    },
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
    /// A declared type that is named inside itself, behind a pointer or a
    /// slice: `type Node = (next: *Node)`. It is the type the declaration
    /// names once that is resolved (`Types::close`), and nothing asks what
    /// it holds before.
    Rec(String),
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
    /// Its bytes in memory
    size: u64,
    /// What an address of it is a multiple of where the compiler places it
    /// (reference 9.6): 1, 2, 4 or 8
    align: u8,
    /// What it counts as it is declared (reference 2.12): an array once
    parts: u64,
    /// What it counts held by value: an array once for each element
    held: u64,
    /// A literal type is among its parts
    literal: bool,
    /// The address of a literal that is not laid out yet is among its parts
    unlaid: bool,
    /// A declared type that names itself is in it, behind a pointer or a
    /// slice or not: it may be one type with another that is written apart
    knotted: bool,
    /// A value of it is an address or a slice, or holds one in a part
    address: bool,
}

/// What is asked of two types (reference 2.10): whether they are one type,
/// whether what lies in memory as the first is read as the second where it
/// lies, and whether a value of the first is a value of the second with
/// nothing written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Asked {
    Same,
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
    /// For the plain form of a declared type that names itself: the name's
    /// own stand-in (`TyKind::Rec`), which a pointer to that form points to
    folded: HashMap<TyId, TyId>,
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
        let mut types = Types { kinds: Vec::new(), facts: Vec::new(), ids: HashMap::new(), wide: HashMap::new(), folded: HashMap::new() };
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
        for of in [&mut facts.bare, &mut facts.plain, &mut facts.unranged] {
            if *of == SELF {
                *of = id;
            }
        }
        if let TyKind::Tuple(fields) = &kind {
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
        self.kinds.push(kind.clone());
        self.facts.push(facts);
        self.ids.insert(kind, id);
        id
    }

    /// What a type being interned as `id` is, from what its parts are.
    fn facts_of(&mut self, kind: &TyKind, id: TyId) -> Facts {
        let scalar = |registers, size: u64| Facts {
            bare: id,
            plain: id,
            unranged: id,
            registers,
            size,
            align: size.clamp(1, 8) as u8,
            parts: 1,
            held: 1,
            literal: false,
            unlaid: false,
            knotted: false,
            address: false,
        };
        match kind {
            TyKind::Error => scalar(0, 0),
            TyKind::Bool => scalar(1, 1),
            TyKind::Int { bits, signed, bound: Some(_) } => {
                let unranged = self.intern(TyKind::Int { bits: *bits, signed: *signed, bound: None });
                Facts { unranged, ..scalar(1, *bits as u64 / 8) }
            }
            TyKind::Int { bits, .. } => scalar(1, *bits as u64 / 8),
            TyKind::F32 => scalar(1, 4),
            TyKind::F64 => scalar(1, 8),
            TyKind::Lit(_) => Facts { literal: true, ..scalar(1, 0) },
            TyKind::Rec(_) => Facts { knotted: true, ..scalar(0, 0) },
            TyKind::Unlaid(of) => {
                let facts = self.facts[of.0 as usize];
                let plain = if facts.plain == *of { id } else { self.intern(TyKind::Unlaid(facts.plain)) };
                Facts { plain, unranged: id, unlaid: true, ..facts }
            }
            TyKind::Pointer { mutable, to } => {
                let (plain, below) = self.pointee(*to);
                let plain = if plain == *to { id } else { self.intern(TyKind::Pointer { mutable: *mutable, to: plain }) };
                Facts { plain, registers: 1, size: 4, align: 4, ..below }
            }
            TyKind::Many { mutable, to } => {
                let (plain, below) = self.pointee(*to);
                let plain = if plain == *to { id } else { self.intern(TyKind::Many { mutable: *mutable, to: plain }) };
                Facts { plain, registers: 1, size: 4, align: 4, ..below }
            }
            TyKind::Terminated { elem } => {
                let (plain, below) = self.pointee(*elem);
                let plain = if plain == *elem { id } else { self.intern(TyKind::Terminated { elem: plain }) };
                Facts { plain, registers: 1, size: 4, align: 4, ..below }
            }
            TyKind::Slice { mutable, of } => {
                let (plain, below) = self.pointee(*of);
                let plain = if plain == *of { id } else { self.intern(TyKind::Slice { mutable: *mutable, of: plain }) };
                Facts { plain, registers: 2, size: 8, align: 4, ..below }
            }
            TyKind::Named { of, .. } => {
                let facts = self.facts[of.0 as usize];
                // (a name for an integer with a range names that integer;
                // a named struct is a type that was written, and keeps the
                // ranges of its fields)
                let written = matches!(self.kind(*of), TyKind::Tuple(_));
                Facts { unranged: if written || facts.unranged == *of { id } else { facts.unranged }, ..facts }
            }
            TyKind::Array { len, elem } => {
                let of = self.facts[elem.0 as usize];
                let n = *len as u64;
                let plain = if of.plain == *elem { id } else { self.intern(TyKind::Array { len: *len, elem: of.plain }) };
                let unranged = if of.unranged == *elem { id } else { self.intern(TyKind::Array { len: *len, elem: of.unranged }) };
                Facts {
                    bare: id,
                    plain,
                    unranged,
                    registers: of.registers.saturating_mul(n),
                    size: of.size.saturating_mul(n),
                    align: of.align,
                    parts: of.parts.saturating_add(1),
                    held: of.held.saturating_mul(n.max(1)).saturating_add(1),
                    literal: of.literal,
                    unlaid: of.unlaid,
                    knotted: of.knotted,
                    address: of.address,
                }
            }
            TyKind::Tuple(fields) => {
                let mut facts = Facts {
                    bare: id,
                    plain: id,
                    unranged: id,
                    registers: 0,
                    size: 0,
                    align: 1,
                    parts: 1,
                    held: 1,
                    literal: false,
                    unlaid: false,
                    knotted: false,
                    address: false,
                };
                for field in fields.iter() {
                    let of = self.facts[field.ty.0 as usize];
                    facts.registers = facts.registers.saturating_add(of.registers);
                    facts.size = fields.next(facts.size, of.align).saturating_add(of.size);
                    facts.align = facts.align.max(of.align);
                    facts.parts = facts.parts.saturating_add(of.parts);
                    facts.held = facts.held.saturating_add(of.held);
                    facts.literal |= of.literal;
                    facts.unlaid |= of.unlaid;
                    facts.knotted |= of.knotted;
                    facts.address |= of.address;
                }
                // (each element of an array of it is aligned too)
                facts.size = fields.next(facts.size, facts.align);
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
    /// an address of it is by what is behind it: it counts one more than
    /// that, which lies in memory however the address is held. A declared
    /// type that names itself is its own stand-in there, however it is
    /// written.
    fn pointee(&self, to: TyId) -> (TyId, Facts) {
        let of = self.facts[to.0 as usize];
        let parts = of.parts.saturating_add(1);
        let address = Facts { bare: SELF, unranged: SELF, parts, held: parts, address: true, ..of };
        (self.folded.get(&of.plain).copied().unwrap_or(of.plain), address)
    }

    /// The stand-in of a declared type that names itself, while it is
    /// resolved.
    pub fn rec(&mut self, name: &str) -> TyId {
        self.intern(TyKind::Rec(name.to_string()))
    }

    /// The declaration that names itself is resolved: its stand-in is the
    /// type from here on.
    pub fn close(&mut self, rec: TyId, named: TyId) {
        let of = self.facts[named.0 as usize];
        self.folded.insert(of.plain, rec);
        // (its plain form stays itself: that is what stops the type)
        self.facts[rec.0 as usize] = Facts { plain: rec, unranged: rec, knotted: true, ..of };
    }

    /// Whether the type is a stand-in that is not resolved yet, or holds
    /// one by value: nothing is known of its size.
    pub fn open(&self, ty: TyId) -> bool {
        let mut todo = vec![ty];
        while let Some(ty) = todo.pop() {
            match self.written(ty) {
                TyKind::Rec(_) => {
                    if self.facts[ty.0 as usize].bare == ty {
                        return true;
                    }
                }
                TyKind::Tuple(fields) => todo.extend(fields.iter().map(|f| f.ty)),
                TyKind::Array { elem, .. } => todo.push(*elem),
                TyKind::Named { of, .. } => todo.push(*of),
                _ => {}
            }
        }
        false
    }

    /// What the type is, a name being the type it names.
    pub fn kind(&self, ty: TyId) -> &TyKind {
        &self.kinds[self.facts[ty.0 as usize].bare.0 as usize]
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
        self.alike(a, b) || (self.facts[a.0 as usize].knotted && self.facts[b.0 as usize].knotted && self.holds(Asked::Same, a, b))
    }

    /// Two types that are written alike, names taken out.
    fn alike(&self, a: TyId, b: TyId) -> bool {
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
            // (two types written apart are one only where each names itself)
            if (asked == Asked::Same && !(f.knotted && t.knotted)) || !self.rule(asked, from, to, &mut todo) {
                return false;
            }
        }
        true
    }

    /// The rule for two types that are not written alike: false, or what
    /// it asks of their parts. The rows of reference 2.10, Every Implicit
    /// Conversion, are the arms of `Widens`: an optional's are not here.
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
        match (asked, self.kind(from), self.kind(to)) {
            // One type, written apart: only types that name themselves
            (Asked::Same, Pointer { mutable: fm, to: ft }, Pointer { mutable: tm, to: tt })
            | (Asked::Same, Many { mutable: fm, to: ft }, Many { mutable: tm, to: tt })
            | (Asked::Same, Slice { mutable: fm, of: ft }, Slice { mutable: tm, of: tt }) => fm == tm && ask(Asked::Same, *ft, *tt),
            (Asked::Same, Terminated { elem: fe }, Terminated { elem: te }) => ask(Asked::Same, *fe, *te),
            (Asked::Same, Array { len: fl, elem: fe }, Array { len: tl, elem: te }) => fl == tl && ask(Asked::Same, *fe, *te),
            (Asked::Same, Tuple(fs), Tuple(ts)) => {
                fs.laid_as(ts) && fs.iter().zip(ts.iter()).all(|(f, t)| f.name == t.name && ask(Asked::Same, f.ty, t.ty))
            }
            (Asked::Same, ..) => false,

            // Read alike: the same bytes, and every value of the one a value
            // of the other. A range of a type is read as the type, an
            // address as any address it converts to, and an array or a
            // struct part by part
            (Asked::Reads, Int { bits: fb, signed: fs, bound: Some(n) }, Int { bits: tb, signed: ts, bound }) => {
                fb == tb && fs == ts && bound.is_none_or(|m| *n <= m)
            }
            (Asked::Reads, Pointer { .. } | Many { .. } | Terminated { .. }, Pointer { .. } | Many { .. } | Terminated { .. })
            | (Asked::Reads, Slice { .. }, Slice { .. }) => ask(Asked::Widens, from, to),
            (Asked::Reads, Array { len: fl, elem: fe }, Array { len: tl, elem: te }) => fl == tl && ask(Asked::Reads, *fe, *te),
            (Asked::Reads, Tuple(fs), Tuple(ts)) => {
                fs.laid_as(ts) && fs.iter().zip(ts.iter()).all(|(f, t)| f.name == t.name && ask(Asked::Reads, f.ty, t.ty))
            }
            (Asked::Reads, ..) => false,

            // A narrower number is a wider one of its kind
            (Asked::Widens, F32, F64) => true,
            (Asked::Widens, Int { bits: fb, signed: fs, bound: fbound }, Int { bits: tb, signed: ts, bound: tbound }) => {
                // A range fits any integer type that holds all of it
                if let Some(n) = fbound {
                    let most = *n as i128 - 1;
                    let (_, to_most) = self.int_range(to).unwrap();
                    return most <= to_most;
                }
                // And a plain unsigned type a range that holds all of it
                if let Some(n) = tbound {
                    return !*fs && *fb < 64 && 1u64 << *fb <= *n;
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
                let slice = matches!(self.kind(*ft), Slice { .. });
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

    /// Whether the type is an address, or a slice, which holds one.
    pub fn is_pointer(&self, ty: TyId) -> bool {
        self.is_address(ty) || matches!(self.kind(ty), TyKind::Slice { .. })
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
    /// can be written without one.
    pub fn needs_address(&self, ty: TyId) -> bool {
        let mut todo = vec![ty];
        while let Some(ty) = todo.pop() {
            match self.kind(ty) {
                TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => return true,
                TyKind::Tuple(fields) => todo.extend(fields.iter().map(|f| f.ty)),
                TyKind::Array { elem, .. } => todo.push(*elem),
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

    /// Whether a pointer or a slice writes what it points to.
    pub fn writes(&self, ty: TyId) -> bool {
        matches!(
            self.kind(ty),
            TyKind::Pointer { mutable: true, .. } | TyKind::Many { mutable: true, .. } | TyKind::Slice { mutable: true, .. }
        )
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
                _ => {}
            }
        }
        false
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
            match self.kind(ty) {
                TyKind::Slice { .. } => return true,
                TyKind::Pointer { to, .. } | TyKind::Many { to, .. } | TyKind::Terminated { elem: to } => todo.push(*to),
                TyKind::Array { elem, .. } => todo.push(*elem),
                _ => {}
            }
        }
        false
    }

    /// Whether what a pointer or a slice reaches is written through it.
    pub fn writable(&self, ty: TyId) -> bool {
        matches!(
            self.kind(ty),
            TyKind::Pointer { mutable: true, .. } | TyKind::Many { mutable: true, .. } | TyKind::Slice { mutable: true, .. }
        )
    }

    /// The elements a sequence in memory has: of a `*[N]T`, a `[]T`, a
    /// `[*]T` or a `*[!]T`, the `T`.
    pub fn element(&self, ty: TyId) -> Option<TyId> {
        match self.kind(ty) {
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

    /// Of a `*[N]T`: N.
    pub fn pointed_len(&self, ty: TyId) -> Option<u32> {
        match self.kind(ty) {
            TyKind::Pointer { to, .. } => match self.kind(*to) {
                TyKind::Array { len, .. } => Some(*len),
                _ => None,
            },
            _ => None,
        }
    }

    /// Where field or element `index` of a value of the type starts in
    /// memory, in bytes from the value's start.
    pub fn offset_of(&self, ty: TyId, index: usize) -> u64 {
        match self.kind(ty) {
            TyKind::Tuple(fields) => self.offsets(fields).nth(index).unwrap_or(0),
            TyKind::Array { elem, .. } => self.size(*elem).saturating_mul(index as u64),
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
            end = at + self.size(field.ty);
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
        let starts = self.offsets(fields).skip(1).chain([self.size(ty)]);
        let ends = self.offsets(fields).zip(fields).map(|(at, field)| at + self.size(field.ty));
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
            if self.size(a) != self.size(b) {
                return false;
            }
            match (self.kind(a), self.kind(b)) {
                (TyKind::Tuple(from), TyKind::Tuple(to)) => {
                    if from.len() != to.len() || self.offsets(from).ne(self.offsets(to)) {
                        return false;
                    }
                    todo.extend(from.iter().zip(to).map(|(f, t)| (f.ty, t.ty)));
                }
                (TyKind::Array { len, elem }, TyKind::Array { len: other, elem: to }) if len == other => todo.push((*elem, *to)),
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

    /// Each register of a value of the type as it lies in memory, in the
    /// order of the registers: where it starts, and the scalar it is.
    pub fn layout(&self, ty: TyId) -> Vec<(u64, TyId)> {
        let mut out = Vec::new();
        let mut todo: Vec<(TyId, u64)> = vec![(ty, 0)];
        while let Some((ty, at)) = todo.pop() {
            match self.kind(ty) {
                TyKind::Tuple(fields) => {
                    let start = todo.len();
                    todo.extend(self.offsets(fields).zip(fields.iter()).map(|(offset, field)| (field.ty, at + offset)));
                    todo[start..].reverse();
                }
                TyKind::Array { len, elem } => {
                    let each = self.size(*elem);
                    if self.count(*elem) > 0 {
                        todo.extend((0..*len as u64).rev().map(|i| (*elem, at + i * each)));
                    }
                }
                TyKind::Slice { .. } => {
                    out.push((at, TyId::U32));
                    out.push((at + 4, TyId::U32));
                }
                TyKind::Error => {}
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
    pub fn array(&mut self, len: u32, elem: TyId) -> TyId {
        self.intern(TyKind::Array { len, elem })
    }
    pub fn named(&mut self, name: &str, of: TyId) -> TyId {
        self.intern(TyKind::Named { name: name.to_string(), of })
    }
    pub fn lit(&mut self, set: LitSet) -> TyId {
        self.intern(TyKind::Lit(set))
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

    /// Its bytes in memory (reference 10.4).
    pub fn size(&self, ty: TyId) -> u64 {
        self.facts[ty.0 as usize].size
    }

    /// Whether C has a layout for a type too, so that it may be a field of
    /// an extern struct (reference 9.6).
    pub fn has_c_layout(&self, ty: TyId) -> bool {
        match self.kind(ty) {
            TyKind::Array { elem, .. } => self.has_c_layout(*elem),
            TyKind::Tuple(fields) => fields.aligned,
            TyKind::Bool | TyKind::Int { .. } | TyKind::F32 | TyKind::F64 => self.size(ty) <= 8,
            TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } | TyKind::Slice { .. } => true,
            // (one that names itself is behind an address)
            TyKind::Error | TyKind::Named { .. } | TyKind::Lit(_) | TyKind::Unlaid(_) | TyKind::Rec(_) => false,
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
        match self.kind(ty) {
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
            match self.kind(ty) {
                TyKind::Tuple(fields) => {
                    for (i, field) in fields.iter().enumerate().rev() {
                        let name = field.name.clone().unwrap_or_else(|| i.to_string());
                        todo.push((field.ty, named(name), true));
                    }
                }
                TyKind::Array { len, elem } => {
                    for i in (0..*len).rev() {
                        todo.push((*elem, named(i.to_string()), true));
                    }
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
            match self.kind(ty) {
                TyKind::Tuple(fields) => todo.extend(fields.iter().rev().map(|f| f.ty)),
                TyKind::Array { len, elem } => {
                    if self.count(*elem) > 0 {
                        todo.extend((0..*len).map(|_| *elem));
                    }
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

    /// The type without its ranges: `u32` for `u32#6`, `(u32, u8)` for
    /// `(u32#6, u8)`.
    pub fn base(&self, ty: TyId) -> TyId {
        self.facts[ty.0 as usize].unranged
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
        from == TyId::ERROR || to == TyId::ERROR || self.holds(Asked::Widens, from, to)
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
        match *self.kind(ty) {
            TyKind::Pointer { mutable, to } => self.reads_as(laid, to, mutable),
            TyKind::Many { mutable, to: of } | TyKind::Slice { mutable, of } => {
                matches!(*self.kind(laid), TyKind::Array { elem, .. } if self.reads_as(elem, of, mutable))
            }
            _ => false,
        }
    }

    /// Of a `*[N]T` given for a slice: N. A slice that only reads may read
    /// each element as a type it is read as.
    pub fn slices(&self, from: TyId, to: TyId) -> Option<u32> {
        match (self.kind(from), self.kind(to)) {
            (TyKind::Pointer { mutable: fm, to: ft }, TyKind::Slice { mutable: tm, of }) => match self.kind(*ft) {
                TyKind::Array { len, elem } if (*fm || !*tm) && self.reads_as(*elem, *of, *tm) => Some(*len),
                _ => None,
            },
            _ => None,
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
            TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => ValType::I32,
            _ => return None,
        })
    }

    /// The type as a message shows it.
    pub fn show(&self, ty: TyId) -> String {
        // What is still to write: a type, or text between types
        enum Piece {
            Type(TyId),
            Text(String),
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
                TyKind::Error => out.push('?'),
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
                TyKind::Named { name, .. } | TyKind::Rec(name) => out.push_str(name),
                TyKind::Unlaid(of) => todo.push(Piece::Type(*of)),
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
                TyKind::Array { len, elem } => {
                    out.push_str(&format!("[{len}]"));
                    todo.push(Piece::Type(*elem));
                }
                TyKind::Tuple(fields) => {
                    out.push_str(if fields.aligned { "extern (" } else { "(" });
                    todo.push(Piece::Text(")".into()));
                    for (i, field) in fields.iter().enumerate().rev() {
                        todo.push(Piece::Type(field.ty));
                        let name = field.name.as_ref().map_or(String::new(), |name| format!("{name}: "));
                        todo.push(Piece::Text(if i > 0 { format!(", {name}") } else { name }));
                    }
                }
            }
        }
        out
    }

    /// The type with its article: `an i32`, `an f64`, `a u64`.
    pub fn show_a(&self, ty: TyId) -> String {
        let shown = self.show(ty);
        format!("{} {shown}", article_for(&shown))
    }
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
