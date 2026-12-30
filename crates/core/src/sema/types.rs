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

use super::consts::LitSet;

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
    /// A tuple, and with names a struct: its fields in order
    Tuple(Vec<Field>),
    /// `[N]T`, held by value
    Array {
        len: u32,
        elem: TyId,
    },
    /// `type Name = T`: the type `of`, which a message shows by its name.
    /// `brand`: `type Name = brand T`, a type of its own that is held as
    /// `of` is.
    Named {
        name: String,
        of: TyId,
        brand: bool,
    },
    /// An enum: its variants in order (reference 2.9). Two enums are one
    /// type when their variants are written alike.
    Enum(Vec<Variant>),
    /// The type of a literal that has met no concrete type yet, as a part
    /// of a tuple or an array (`(1, x)` is an `(int(1), u8)`). Alone it is
    /// `hir::Ty::Lit`, and no variable has it.
    Lit(LitSet),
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
    /// What it counts as it is declared (reference 2.12): an array once
    parts: u64,
    /// What it counts held by value: an array once for each element
    held: u64,
    /// A literal type is among its parts
    literal: bool,
    /// Whether it holds an enum by value, at any depth
    enums: bool,
    /// The brand it is, as it is declared: its own for a brand, and for a
    /// name what it names
    brand: Option<TyId>,
    /// The type a value of it is read as where a brand is compared: the
    /// type its brand is of, and that one's if it is a brand too
    unbranded: TyId,
    /// Every value in it is of a literal type: a tuple or an array
    /// written out of untyped constants alone
    untyped: bool,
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
        let mut types = Types { kinds: Vec::new(), facts: Vec::new(), ids: HashMap::new(), wide: HashMap::new(), enums: HashMap::new() };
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
        if let TyKind::Enum(variants) = &kind {
            let layout = self.layout_of(variants, facts.held <= MAX_PARTS);
            self.enums.insert(id, layout);
        }
        self.kinds.push(kind.clone());
        self.facts.push(facts);
        self.ids.insert(kind, id);
        id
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
        let scalar = |registers, size| Facts {
            bare: id,
            plain: id,
            unranged: id,
            registers,
            size,
            parts: 1,
            held: 1,
            literal: false,
            enums: false,
            brand: None,
            unbranded: id,
            untyped: false,
        };
        match kind {
            TyKind::Error | TyKind::Unit => scalar(0, 0),
            TyKind::Bool => scalar(1, 1),
            TyKind::Int { bits, signed, bound: Some(_) } => {
                let unranged = self.intern(TyKind::Int { bits: *bits, signed: *signed, bound: None });
                Facts { unranged, ..scalar(1, *bits as u64 / 8) }
            }
            TyKind::Int { bits, .. } => scalar(1, *bits as u64 / 8),
            TyKind::F32 => scalar(1, 4),
            TyKind::F64 => scalar(1, 8),
            TyKind::Lit(_) => Facts { literal: true, untyped: true, ..scalar(1, 0) },
            TyKind::Named { name, of, brand: true } => {
                let facts = self.facts[of.0 as usize];
                // A brand keeps its name where names are taken out, and
                // its range where a variable holds it: it is the brand of
                // the plain type it is of
                let plain =
                    if facts.plain == *of { id } else { self.intern(TyKind::Named { name: name.clone(), of: facts.plain, brand: true }) };
                Facts { plain, unranged: id, brand: Some(id), unbranded: facts.unbranded, untyped: false, ..facts }
            }
            TyKind::Named { of, .. } => {
                let facts = self.facts[of.0 as usize];
                // (a name for a type with a range in it names that type)
                let unbranded = if facts.brand.is_some() { facts.unbranded } else { id };
                Facts { unranged: if facts.unranged == *of { id } else { facts.unranged }, unbranded, ..facts }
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
                    parts: of.parts.saturating_add(1),
                    held: of.held.saturating_mul(n.max(1)).saturating_add(1),
                    literal: of.literal,
                    enums: of.enums,
                    brand: None,
                    unbranded: id,
                    untyped: of.untyped,
                }
            }
            TyKind::Enum(variants) => {
                // 1 for the enum, 1 for each variant, and what each field
                // counts: a payload is a struct, which counts 1 and its fields
                let mut facts = Facts { enums: true, ..scalar(1, 0) };
                let mut plain = Vec::with_capacity(variants.len());
                let (mut widest, mut largest) = (0u64, 0u64);
                for variant in variants {
                    let of = variant.payload.map(|payload| self.facts[payload.0 as usize]);
                    widest = widest.max(of.map_or(0, |of| of.registers));
                    largest = largest.max(of.map_or(0, |of| of.size));
                    facts.parts = facts.parts.saturating_add(of.map_or(1, |of| of.parts));
                    facts.held = facts.held.saturating_add(of.map_or(1, |of| of.held));
                    plain.push(Variant { name: variant.name.clone(), payload: of.map(|of| of.plain) });
                }
                facts.registers = widest.saturating_add(1);
                // The tag is the smallest unsigned integer that counts the variants
                let tag = match variants.len() {
                    0..=256 => 1,
                    257..=65536 => 2,
                    _ => 4,
                };
                facts.size = largest.saturating_add(tag);
                if plain != *variants {
                    facts.plain = self.intern(TyKind::Enum(plain));
                }
                facts
            }
            TyKind::Tuple(fields) => {
                let mut facts = Facts { untyped: !fields.is_empty(), ..scalar(0, 0) };
                let mut plain = Vec::with_capacity(fields.len());
                let mut unranged = Vec::with_capacity(fields.len());
                for field in fields {
                    let of = self.facts[field.ty.0 as usize];
                    facts.registers = facts.registers.saturating_add(of.registers);
                    facts.size = facts.size.saturating_add(of.size);
                    facts.parts = facts.parts.saturating_add(of.parts);
                    facts.held = facts.held.saturating_add(of.held);
                    facts.literal |= of.literal;
                    facts.enums |= of.enums;
                    facts.untyped &= of.untyped;
                    plain.push(Field { name: field.name.clone(), ty: of.plain });
                    unranged.push(Field { name: field.name.clone(), ty: of.unranged });
                }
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

    /// Whether two types are one type: a name is the type it names.
    pub fn same(&self, a: TyId, b: TyId) -> bool {
        self.plain(a) == self.plain(b)
    }

    pub fn is_bool(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Bool)
    }
    pub fn is_unit(&self, ty: TyId) -> bool {
        matches!(self.kind(ty), TyKind::Unit)
    }

    pub fn tuple(&mut self, fields: Vec<Field>) -> TyId {
        self.intern(TyKind::Tuple(fields))
    }
    pub fn array(&mut self, len: u32, elem: TyId) -> TyId {
        self.intern(TyKind::Array { len, elem })
    }
    pub fn named(&mut self, name: &str, of: TyId) -> TyId {
        self.intern(TyKind::Named { name: name.to_string(), of, brand: false })
    }
    /// `type Name = brand T`: a type of its own, held as `of` is.
    pub fn branded(&mut self, name: &str, of: TyId) -> TyId {
        self.intern(TyKind::Named { name: name.to_string(), of, brand: true })
    }

    /// The brand a type is, as it is declared: a name for a brand is the
    /// brand. None for a type that is no brand.
    pub fn brand(&self, ty: TyId) -> Option<TyId> {
        self.facts[ty.0 as usize].brand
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
    pub fn fields(&self, ty: TyId) -> Option<&[Field]> {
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

    /// Whether a literal type is among its parts: it is no type to hold yet.
    pub fn literal(&self, ty: TyId) -> bool {
        self.facts[ty.0 as usize].literal
    }

    /// The field of a struct that has the name: the first of them.
    pub fn field_named(&self, ty: TyId, name: &str) -> Option<usize> {
        let fields = self.fields(ty)?;
        match self.wide.get(&self.facts[ty.0 as usize].bare) {
            Some(wide) => wide.by_name.get(name).map(|&index| index as usize),
            None => fields.iter().position(|f| f.name.as_deref() == Some(name)),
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
                // (an enum of one register is named as a number is)
                TyKind::Enum(_) if self.count(ty) > 1 => {
                    out.push((named("tag".to_string()), ValType::I32));
                    out.extend(self.slots(ty).iter().enumerate().map(|(j, slot)| (named(j.to_string()), *slot)));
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
                // The tag, then the slots
                TyKind::Enum(_) => {
                    out.push(ValType::I32);
                    out.extend(self.slots(ty));
                }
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
        if self.same(from, to) || from == TyId::ERROR || to == TyId::ERROR {
            return true;
        }
        // (a brand is a value of its own brand alone, and nothing else is one of it)
        if self.brand(from).is_some() || self.brand(to).is_some() {
            return false;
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
            // An enum that is its tag alone
            TyKind::Enum(_) if self.count(ty) == 1 => ValType::I32,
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
                TyKind::Unit => out.push_str("()"),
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
                TyKind::Named { name, .. } => out.push_str(name),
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
                    out.push('(');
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
    // an i32, an f64 (an "eff"), a u8, a bool
    if shown.starts_with('i') || shown.starts_with('f') {
        "an"
    } else {
        "a"
    }
}
