//! Resolved types for type inference: the port of `packages/compiler/types.ts`.
//! These are semantic types with no source spans and all TypeRefs resolved.
//!
//! How the TypeScript is carried over:
//!
//! - A type is a `Ty`, an `Rc<ResolvedType>`, and its identity is the `Rc`'s:
//!   `a === b` is `Rc::ptr_eq`, and a function that gives back the object it
//!   was given (`unwrap`, `optional_of` of what cannot be optional) gives
//!   back the same `Rc`. A table keyed by a type's identity is a `TyMap` or
//!   a `TySet`, which keep the type alive, so that the address of one that is
//!   gone is never taken for another's (a JavaScript `WeakMap` has no such
//!   trouble).
//! - A type is never changed once made, but for a forward reference's
//!   `target` (`ForwardRefRT::set_target`), which is how a type that refers
//!   to itself is a cycle, and an enum's slots, worked out once.
//! - A `number` is an `f64` wherever it comes from the source or is worked
//!   out from what does (a size, a bound, a count, and so a byte size, an
//!   offset, a count of registers): see `ArraySize`. `utils::js_number`
//!   writes one.
//! - A flag that is `true` or absent in TypeScript (`mutable?: boolean`) is a
//!   `bool`: nothing tells absent from false. A constructor takes one as
//!   `impl Into<Option<bool>>`, so `false`, `true` and the `Option<bool>` of
//!   an AST node all do.
//! - A function that throws where nothing catches it panics with the same
//!   message (`wasm_types`, `slot_conversion`); `canonical_key`, whose error
//!   is caught, gives a `Result`.
#![allow(dead_code)]

use std::cell::{OnceCell, RefCell};
use crate::hash::{HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

use num_bigint::BigInt;
use num_traits::{One, Zero};

use crate::ast::{Offset, Str};
use crate::utils::js_number;

/// A resolved type, shared: its identity is this `Rc`'s.
pub type Ty = Rc<ResolvedType>;

/// The identity of a type, for a table keyed by it while the type is alive.
pub type TyId = *const ResolvedType;

/// The identity of a type: equal for two `Ty` exactly when `Rc::ptr_eq`.
pub fn ty_id(t: &Ty) -> TyId {
    Rc::as_ptr(t)
}

/// A table keyed by a type's identity (TypeScript `Map<ResolvedType, V>`,
/// `WeakMap<ResolvedType, V>`). It holds the types it is keyed by. Not
/// iterated: no order.
pub struct TyMap<V> {
    map: HashMap<TyId, (Ty, V)>,
}

impl<V> TyMap<V> {
    pub fn new() -> TyMap<V> {
        TyMap { map: HashMap::default() }
    }
    pub fn get(&self, t: &Ty) -> Option<&V> {
        self.map.get(&ty_id(t)).map(|(_, v)| v)
    }
    pub fn contains_key(&self, t: &Ty) -> bool {
        self.map.contains_key(&ty_id(t))
    }
    pub fn insert(&mut self, t: &Ty, value: V) -> Option<V> {
        self.map.insert(ty_id(t), (t.clone(), value)).map(|(_, v)| v)
    }
    pub fn remove(&mut self, t: &Ty) -> Option<V> {
        self.map.remove(&ty_id(t)).map(|(_, v)| v)
    }
    /// Empties it, keeping its memory for what is put in next
    pub fn clear(&mut self) {
        self.map.clear();
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

impl<V> Default for TyMap<V> {
    fn default() -> Self {
        TyMap::new()
    }
}

/// A set of types by identity (TypeScript `Set<ResolvedType>`,
/// `WeakSet<ResolvedType>`). It holds its types. Not iterated: no order.
#[derive(Default)]
pub struct TySet {
    map: TyMap<()>,
}

impl TySet {
    pub fn new() -> TySet {
        TySet { map: TyMap::new() }
    }
    pub fn contains(&self, t: &Ty) -> bool {
        self.map.contains_key(t)
    }
    /// True where the type was not in the set.
    pub fn insert(&mut self, t: &Ty) -> bool {
        self.map.insert(t, ()).is_none()
    }
    /// True where the type was in the set.
    pub fn remove(&mut self, t: &Ty) -> bool {
        self.map.remove(t).is_some()
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

// Primitive type names
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrimitiveName {
    I8,
    I16,
    I32,
    I64,
    I128,
    I256,
    I512,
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
}

use PrimitiveName::*;

impl PrimitiveName {
    /// The name as it is written: `i32`, `bool`.
    pub fn as_str(self) -> &'static str {
        match self {
            I8 => "i8",
            I16 => "i16",
            I32 => "i32",
            I64 => "i64",
            I128 => "i128",
            I256 => "i256",
            I512 => "i512",
            U8 => "u8",
            U16 => "u16",
            U32 => "u32",
            U64 => "u64",
            U128 => "u128",
            U256 => "u256",
            U512 => "u512",
            F32 => "f32",
            F64 => "f64",
            Bool => "bool",
        }
    }

    /// The primitive a name is, or None for any other name.
    pub fn from_name(name: &str) -> Option<PrimitiveName> {
        PRIMITIVES.iter().copied().find(|p| p.as_str() == name)
    }

    // An integer's sign and width, or None for a float or bool
    fn int_shape(self) -> Option<(bool, u32)> {
        match self {
            I8 => Some((true, 8)),
            I16 => Some((true, 16)),
            I32 => Some((true, 32)),
            I64 => Some((true, 64)),
            I128 => Some((true, 128)),
            I256 => Some((true, 256)),
            I512 => Some((true, 512)),
            U8 => Some((false, 8)),
            U16 => Some((false, 16)),
            U32 => Some((false, 32)),
            U64 => Some((false, 64)),
            U128 => Some((false, 128)),
            U256 => Some((false, 256)),
            U512 => Some((false, 512)),
            F32 | F64 | Bool => None,
        }
    }
}

impl fmt::Display for PrimitiveName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// Type classification constants
const SIGNED: &[PrimitiveName] = &[I8, I16, I32, I64, I128, I256, I512];
const UNSIGNED: &[PrimitiveName] = &[U8, U16, U32, U64, U128, U256, U512];
const INTEGER: &[PrimitiveName] = &[I8, I16, I32, I64, I128, I256, I512, U8, U16, U32, U64, U128, U256, U512];
const FLOAT: &[PrimitiveName] = &[F32, F64];

/// Every primitive, in the order of TypeScript's PRIMITIVE_NAMES.
pub const PRIMITIVES: &[PrimitiveName] = &[I8, I16, I32, I64, I128, I256, I512, U8, U16, U32, U64, U128, U256, U512, F32, F64, Bool];

/// The names of the primitives (TypeScript: a `ReadonlySet<string>`; ask it
/// with `is_primitive_name`).
pub const PRIMITIVE_NAMES: &[&str] = &["i8", "i16", "i32", "i64", "i128", "i256", "i512", "u8", "u16", "u32", "u64", "u128", "u256", "u512", "f32", "f64", "bool"];

/// `PRIMITIVE_NAMES.has(name)`
pub fn is_primitive_name(name: &str) -> bool {
    PRIMITIVE_NAMES.contains(&name)
}

// Integer bounds for comptime int checking
fn int_bounds(name: PrimitiveName) -> Option<(BigInt, BigInt)> {
    let (signed, bits) = name.int_shape()?;
    let one = BigInt::one();
    Some(if signed { (-(&one << (bits - 1)), (&one << (bits - 1)) - &one) } else { (BigInt::zero(), (&one << bits) - &one) })
}

// Resolved type variants
#[derive(Debug)]
pub enum ResolvedType {
    Primitive(PrimitiveRT),
    Pointer(PointerRT),
    Slice(SliceRT),
    Array(ArrayRT),
    Tuple(TupleRT),
    Func(FuncRT),
    /// Void/unit type: (). There is one, `void()`: make no other.
    Void,
    ComptimeInt(ComptimeIntRT),
    ComptimeFloat(ComptimeFloatRT),
    ComptimeList(ComptimeListRT),
    ComptimeArray(ComptimeArrayRT),
    Named(NamedRT),
    ForwardRef(ForwardRefRT),
    Host(HostRT),
    Enum(EnumRT),
}

impl ResolvedType {
    /// The TypeScript `kind` of the type: `primitive`, `comptime_int`, ...
    pub fn kind(&self) -> &'static str {
        match self {
            ResolvedType::Primitive(_) => "primitive",
            ResolvedType::Pointer(_) => "pointer",
            ResolvedType::Slice(_) => "slice",
            ResolvedType::Array(_) => "array",
            ResolvedType::Tuple(_) => "tuple",
            ResolvedType::Func(_) => "func",
            ResolvedType::Void => "void",
            ResolvedType::ComptimeInt(_) => "comptime_int",
            ResolvedType::ComptimeFloat(_) => "comptime_float",
            ResolvedType::ComptimeList(_) => "comptime_list",
            ResolvedType::ComptimeArray(_) => "comptime_array",
            ResolvedType::Named(_) => "named",
            ResolvedType::ForwardRef(_) => "forward_ref",
            ResolvedType::Host(_) => "host",
            ResolvedType::Enum(_) => "enum",
        }
    }

    pub fn as_primitive(&self) -> Option<&PrimitiveRT> {
        if let ResolvedType::Primitive(t) = self { Some(t) } else { None }
    }
    pub fn as_pointer(&self) -> Option<&PointerRT> {
        if let ResolvedType::Pointer(t) = self { Some(t) } else { None }
    }
    pub fn as_slice(&self) -> Option<&SliceRT> {
        if let ResolvedType::Slice(t) = self { Some(t) } else { None }
    }
    pub fn as_array(&self) -> Option<&ArrayRT> {
        if let ResolvedType::Array(t) = self { Some(t) } else { None }
    }
    pub fn as_tuple(&self) -> Option<&TupleRT> {
        if let ResolvedType::Tuple(t) = self { Some(t) } else { None }
    }
    pub fn as_func(&self) -> Option<&FuncRT> {
        if let ResolvedType::Func(t) = self { Some(t) } else { None }
    }
    pub fn is_void(&self) -> bool {
        matches!(self, ResolvedType::Void)
    }
    pub fn as_comptime_int(&self) -> Option<&ComptimeIntRT> {
        if let ResolvedType::ComptimeInt(t) = self { Some(t) } else { None }
    }
    pub fn as_comptime_float(&self) -> Option<&ComptimeFloatRT> {
        if let ResolvedType::ComptimeFloat(t) = self { Some(t) } else { None }
    }
    pub fn as_comptime_list(&self) -> Option<&ComptimeListRT> {
        if let ResolvedType::ComptimeList(t) = self { Some(t) } else { None }
    }
    pub fn as_comptime_array(&self) -> Option<&ComptimeArrayRT> {
        if let ResolvedType::ComptimeArray(t) = self { Some(t) } else { None }
    }
    pub fn as_named(&self) -> Option<&NamedRT> {
        if let ResolvedType::Named(t) = self { Some(t) } else { None }
    }
    pub fn as_forward_ref(&self) -> Option<&ForwardRefRT> {
        if let ResolvedType::ForwardRef(t) = self { Some(t) } else { None }
    }
    pub fn as_host(&self) -> Option<&HostRT> {
        if let ResolvedType::Host(t) = self { Some(t) } else { None }
    }
    pub fn as_enum(&self) -> Option<&EnumRT> {
        if let ResolvedType::Enum(t) = self { Some(t) } else { None }
    }
}

// Primitive types: i32, u8, f64, bool, etc.
// For unsigned integers, max is an optional upper bound (exclusive): u8#16 means [0, 16)
#[derive(Clone, Debug)]
pub struct PrimitiveRT {
    pub name: PrimitiveName,
    /// `Option`: a type with no bound is another type than one with a bound,
    /// whatever the bound (`max === undefined`). A JavaScript number: the
    /// checker works bounds out with number arithmetic (`max + n`).
    pub max: Option<f64>,
}

// Pointer type: *T or *mut T or ^T (boundary pointer)
#[derive(Clone, Debug)]
pub struct PointerRT {
    pub pointee: Ty,
    /// true for ^T - can only be compared, not dereferenced. A `bool`, as
    /// `mutable` and `optional` are: absent is false everywhere.
    pub boundary: bool,
    /// true for *mut T, false for *T (const)
    pub mutable: bool,
    /// true for ?*T - nullable pointer (0 = none)
    pub optional: bool,
}

// Slice type: []T or []mut T (fat pointer - contains pointer + length)
#[derive(Clone, Debug)]
pub struct SliceRT {
    pub element: Ty,
    /// true for []mut T, false for []T (const)
    pub mutable: bool,
    /// true for ?[]T - nullable slice (ptr=0 = none)
    pub optional: bool,
}

/// Array size specifier - can be a number or a framing marker.
/// Numbers are compile-time known sizes, the others are framing:
/// - `Inferred` (`_`) = inferred at compile-time
/// - `Null` (`!`) = null-terminated (runtime sentinel)
/// - `Prefix` (`?`) = LEB128 prefix (runtime length header)
///
/// A size is an `f64`, the JavaScript number it is in TypeScript, as it is
/// in the AST (`IndexedSize`): it is read from digits, or made with
/// `Number(bigint)` from a constant expression, and what is worked out from
/// sizes (a product of dimensions, a byte size, a count of registers) is
/// worked out in numbers, which pass 2^53 without wrapping and are compared
/// against limits there. Two sizes are equal as `===` has them, and one is
/// written as JavaScript writes it (`utils::js_number`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArraySize {
    Fixed(f64),
    /// `_`
    Inferred,
    /// `!`
    Null,
    /// `?`
    Prefix,
}

impl ArraySize {
    /// The size as it is written: `4`, `_`, `!`, `?`.
    pub fn text(self) -> String {
        match self {
            ArraySize::Fixed(n) => js_number(n),
            ArraySize::Inferred => "_".to_string(),
            ArraySize::Null => "!".to_string(),
            ArraySize::Prefix => "?".to_string(),
        }
    }

    /// The number a fixed size is (`typeof size === 'number'`).
    pub fn fixed(self) -> Option<f64> {
        if let ArraySize::Fixed(n) = self { Some(n) } else { None }
    }
}

impl From<f64> for ArraySize {
    fn from(n: f64) -> ArraySize {
        ArraySize::Fixed(n)
    }
}

// Array type: [N]T, [N,M]T, [_]T, [!]T, [?]T
// This is a value type (not a pointer). Use *[N]T (PointerRT wrapping ArrayRT) for pointer-to-array.
// sizes=None means unbounded/unknown count (many-pointer [*]T)
#[derive(Clone, Debug)]
pub struct ArrayRT {
    pub element: Ty,
    // sizes can be:
    // - Some: one or more dimensions/framings like [N], [N,M], [!], [!,!]
    // - None: unbounded/unknown count (for [*]T many-pointer)
    pub sizes: Option<Vec<ArraySize>>,
}

impl ArrayRT {
    /// `sizes?.includes(size)`
    pub fn has_size(&self, size: ArraySize) -> bool {
        self.sizes.as_ref().is_some_and(|sizes| sizes.contains(&size))
    }

    /// The length of an array of one known length (`sizes.length === 1 &&
    /// typeof sizes[0] === 'number'`), a value array's.
    pub fn value_length(&self) -> Option<f64> {
        match self.sizes.as_deref() {
            Some([ArraySize::Fixed(n)]) => Some(*n),
            _ => None,
        }
    }
}

// Tuple/struct type: (T, T) or (x: T, y: T)
#[derive(Clone, Debug)]
pub struct TupleRT {
    pub fields: Vec<ResolvedField>,
}

// Function type
#[derive(Clone, Debug)]
pub struct FuncRT {
    pub params: Vec<ResolvedField>,
    pub returns: Vec<ResolvedField>,
}

// Compile-time integer - can coerce to any integer type that fits the value
#[derive(Clone, Debug)]
pub struct ComptimeIntRT {
    pub value: BigInt,
    // A bit pattern made with ~ (~3, ~0 << 4). In an unsigned type it stands
    // for the low bits of its negative value, so it also fits an unsigned type
    // that holds its complement: ~3 is a u8 (0xfc), ~300 isn't.
    /// A `bool`: TypeScript's is `true` or absent.
    pub bits: bool,
}

// Compile-time float - can coerce to f32 or f64
#[derive(Clone, Debug)]
pub struct ComptimeFloatRT {
    pub value: f64,
}

// Compile-time list - array literal that infers element type from context
#[derive(Clone, Debug)]
pub struct ComptimeListRT {
    pub elements: Vec<Ty>, // types of each element (may be comptime types)
}

// Compile-time array - array literal with known element type and count
// Can coerce to []T, *[N]T, [N]T - more flexible than fixed arrays
#[derive(Clone, Debug)]
pub struct ComptimeArrayRT {
    pub element: Ty,
    /// A JavaScript number, as a size is (`ArraySize`): a literal's count
    /// can be written (`[0:u8; 1024]`).
    pub count: f64,
}

// Named type - wraps a type alias, preserving the name
// For display purposes: shows the name instead of the underlying type
#[derive(Clone, Debug)]
pub struct NamedRT {
    pub name: Str, // The alias name (e.g., "Point", "Index")
    pub ty: Ty,    // The underlying resolved type
}

// A host reference: a value of the host's (a JavaScript object, say) that the
// module holds and hands back but cannot look into, declared with
// `type Canvas = host`. It is nominal: `name` is the declaration's, and two
// host types are the same type when their names are. It has no bytes, so it
// is never in memory. Kept as its own kind all the way to codegen, so that a
// backend chooses its representation: wasm's is an externref.
//
// A plain one (Canvas) is never null: it has no default, and 0 is not one.
// The optional one (?Canvas) may be: 0 is none, and it starts as none.
#[derive(Clone, Debug)]
pub struct HostRT {
    pub name: Str,
    pub optional: bool, // true for ?Canvas
}

// An enum, a tagged union: a value is one of its variants, each with its
// payload, a field list as a struct's, or none (a unit variant). A variant's
// tag is its place in the list, from 0. Its identity is structural, as a
// struct's is: two enums are one type when their variants are alike, name by
// name, in order, with the same payloads (typeEquals). Its name is a NamedRT
// around it, as a struct's is.
#[derive(Clone, Debug)]
pub struct EnumRT {
    pub variants: Vec<EnumVariantRT>,
    // The name it is declared with, for messages only: it is not part of the
    // type (two enums alike in their variants are one type, whatever they are
    // called), and a type that names it shows its own name (NamedRT).
    pub name: Option<Str>,
    // enumSlots, once worked out (TypeScript: the WeakMap slotsOf)
    slots: OnceCell<Vec<&'static str>>,
}

impl EnumRT {
    pub fn new(variants: Vec<EnumVariantRT>, name: Option<Str>) -> EnumRT {
        EnumRT { variants, name, slots: OnceCell::new() }
    }
}

#[derive(Clone, Debug)]
pub struct EnumVariantRT {
    pub name: Str,
    // None for a unit variant
    pub fields: Option<Vec<ResolvedField>>,
    // Where the variant's name is written, as a field's (FieldPlace)
    pub at: Option<FieldPlace>,
}

impl EnumVariantRT {
    // `fields ?? []`
    fn payload(&self) -> &[ResolvedField] {
        self.fields.as_deref().unwrap_or(&[])
    }
}

// Forward reference - a type named before it is resolved: one declared further
// down, or one that refers to itself. `target` is set once the type is
// resolved, and unwrap() follows it. A type that refers to itself is a cycle
// that always passes through one of these, so a walk that goes into what a
// pointer points to stops here (unwrapToCut) or remembers where it has been
// (typeEquals, typeAssignResult, canonicalKey).
pub struct ForwardRefRT {
    pub name: Str, // The type name being referenced
    // The one part of a type that is assigned after the type is made
    target: RefCell<Option<Ty>>,
}

impl ForwardRefRT {
    /// The type the reference is resolved to, if it is.
    pub fn target(&self) -> Option<Ty> {
        self.target.borrow().clone()
    }

    /// `ref.target = type`. A type that refers to itself is a cycle of `Rc`
    /// from here on, and is never freed: types live as long as the process
    /// that checks, as the checker's tables do.
    pub fn set_target(&self, target: Ty) {
        *self.target.borrow_mut() = Some(target);
        TARGETS_SET.with(|n| n.set(n.get() + 1));
    }
}

// Not derived: the target of a type that refers to itself is the type.
impl fmt::Debug for ForwardRefRT {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ForwardRefRT").field("name", &self.name).field("resolved", &self.target.borrow().is_some()).finish()
    }
}

// Field in a tuple/struct or function signature
#[derive(Clone, Debug)]
pub struct ResolvedField {
    pub name: Option<Str>, // None for positional/anonymous
    pub ty: Ty,
    // Where the field's name is written in the struct it is a field of: a type
    // declared, a function's results, a literal that makes its own struct. A
    // field copied to another type (concretized, laid out as a parameter) is
    // the same field and keeps it; one made any other way has none.
    pub at: Option<FieldPlace>,
}

impl ResolvedField {
    /// The field with another type, where it is still the same field:
    /// TypeScript's `{ ...f, type }`.
    pub fn with_type(&self, ty: Ty) -> ResolvedField {
        ResolvedField { name: self.name.clone(), ty, at: self.at.clone() }
    }
}

// Where a field's name is written where its struct is: the file of the module
// that writes it ('' for a module checked without one) and the offset in its
// source, at the field's place in a generic's own source where it is written
// in the generic's body.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FieldPlace {
    pub file: Str,
    pub offset: Offset,
}

// === Type Constructors ===

/*

     *T → { kind: 'pointer', pointee: T }
     ^T → { kind: 'pointer', pointee: T, boundary: true }
    []T → { kind: 'slice', element: T }
   [_]T → { kind: 'array', element: T, sizes: ["_"] } // used for comptime
   [N]T → { kind: 'array', element: T, sizes: [N] }
   [!]T → { kind: 'array', element: T, sizes: ["!"] }
   [?]T → { kind: 'array', element: T, sizes: ["?"] }
   [*]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: null } }
  *[N]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: [N] } }
  *[_]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: ["_"] } }
  *[!]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: ["!"] } }
  *[?]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: ["?"] } }
*[N,M]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: [N,M] } }
*[!,!]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: ["!","!"] } }

*/

// A flag given as TypeScript gives one: true, false or not at all
fn flag(given: impl Into<Option<bool>>) -> bool {
    given.into().unwrap_or(false)
}

pub fn primitive(name: PrimitiveName, max: Option<f64>) -> Ty {
    Rc::new(ResolvedType::Primitive(PrimitiveRT { name, max }))
}

pub fn pointer(pointee: Ty, boundary: impl Into<Option<bool>>, mutable: impl Into<Option<bool>>, optional: impl Into<Option<bool>>) -> Ty {
    Rc::new(ResolvedType::Pointer(PointerRT { pointee, boundary: flag(boundary), mutable: flag(mutable), optional: flag(optional) }))
}

pub fn slice(element: Ty, mutable: impl Into<Option<bool>>, optional: impl Into<Option<bool>>) -> Ty {
    Rc::new(ResolvedType::Slice(SliceRT { element, mutable: flag(mutable), optional: flag(optional) }))
}

// A name for a pointer, a slice or a host type is the type it names: these
// see through it.
pub fn optional_of(ty: &Ty) -> Ty {
    let u = unwrap(ty);
    match &*u {
        ResolvedType::Pointer(p) => Rc::new(ResolvedType::Pointer(PointerRT { optional: true, ..p.clone() })),
        ResolvedType::Slice(s) => Rc::new(ResolvedType::Slice(SliceRT { optional: true, ..s.clone() })),
        ResolvedType::Host(h) => Rc::new(ResolvedType::Host(HostRT { optional: true, ..h.clone() })),
        _ => ty.clone(),
    }
}

pub fn is_optional(ty: &Ty) -> bool {
    let u = unwrap(ty);
    match &*u {
        ResolvedType::Pointer(p) => p.optional,
        ResolvedType::Slice(s) => s.optional,
        ResolvedType::Host(h) => h.optional,
        _ => false,
    }
}

pub fn unwrap_optional(written: &Ty) -> Ty {
    let ty = if is_optional(written) { unwrap(written) } else { written.clone() };
    match &*ty {
        ResolvedType::Pointer(p) if p.optional => Rc::new(ResolvedType::Pointer(PointerRT { optional: false, ..p.clone() })),
        ResolvedType::Slice(s) if s.optional => Rc::new(ResolvedType::Slice(SliceRT { optional: false, ..s.clone() })),
        ResolvedType::Host(h) if h.optional => host_ref(&h.name, false),
        _ => ty.clone(),
    }
}

// The array a pointer points to, seen through a name for it (2.11): *A for
// A = [3]u16 points to a [3]u16, as *[3]u16 does. None for anything else.
/// What is given back is an array (`as_array`).
pub fn pointee_array(t: &Ty) -> Option<Ty> {
    let u = unwrap(t);
    let p = u.as_pointer()?;
    let pointee = unwrap(&p.pointee);
    if pointee.as_array().is_some() { Some(pointee) } else { None }
}

pub fn array(element: Ty, sizes: Option<Vec<ArraySize>>) -> Ty {
    Rc::new(ResolvedType::Array(ArrayRT { element, sizes }))
}

// Convenience constructors

// Many-pointer: [*]T or [*]mut T (thin pointer to unbounded array)
pub fn many_pointer(element: Ty, mutable: impl Into<Option<bool>>) -> Ty {
    pointer(array(element, None), false, mutable, false)
}

// Pointer to sized array: *[N]T
pub fn ptr_array(element: Ty, size: f64) -> Ty {
    pointer(array(element, Some(vec![ArraySize::Fixed(size)])), false, false, false)
}

// Pointer to multi-dimensional array: *[N,M]T
pub fn ptr_packed_array(element: Ty, sizes: Vec<ArraySize>) -> Ty {
    pointer(array(element, Some(sizes)), false, false, false)
}

// Comptime array: [_]T
pub fn comptime_array(element: Ty) -> Ty {
    array(element, Some(vec![ArraySize::Inferred]))
}

// Helper to check if sizes are all fixed numbers
/// `fixed_sizes` gives the numbers.
pub fn is_fixed_sizes(sizes: &Option<Vec<ArraySize>>) -> bool {
    match sizes {
        None => false,
        Some(sizes) => sizes.iter().all(|s| matches!(s, ArraySize::Fixed(_))),
    }
}

/// The sizes as numbers where `is_fixed_sizes` (TypeScript narrows the
/// sizes to `number[]` there).
pub fn fixed_sizes(sizes: &Option<Vec<ArraySize>>) -> Option<Vec<f64>> {
    sizes.as_ref()?.iter().map(|s| s.fixed()).collect()
}

// Helper to get total element count from sizes
pub fn total_elements(sizes: &Option<Vec<ArraySize>>) -> Option<f64> {
    Some(fixed_sizes(sizes)?.into_iter().fold(1.0, |a, b| a * b))
}

// Check if an array type is a value type: [N]T with fixed 1D size, no framing
pub fn is_value_array(t: &ArrayRT) -> bool {
    t.value_length().is_some()
}

// A pointer or slice whose element is an array (*[N][M]T, [][M]T, [*][M]T,
// and rows that are framed or packed: *[N][!]T, *[N][AxB]T) is a table: each
// element is a pointer to its row, which is laid out on its own, as the data
// packer lays out the literal. A fixed array that is a field of a struct, or a
// value in registers, lies in place instead. Returns the row pointer an
// element is (*[M]T, *mut [M]T in a mutable table), or None when the type
// isn't a table. *[NxM]T is one packed block, not a table.
pub fn table_row(t: &Ty) -> Option<Ty> {
    let u = unwrap(t);
    let pointee = pointee_array(&u);
    let (element, mutable) = match (&*u, pointee.as_deref().and_then(|p| p.as_array())) {
        (ResolvedType::Slice(s), _) => (s.element.clone(), s.mutable),
        (ResolvedType::Pointer(p), Some(pointee)) if pointee.sizes.as_ref().is_none_or(|sizes| sizes.len() == 1) => (pointee.element.clone(), p.mutable),
        _ => return None,
    };
    let row = unwrap(&element);
    if !is_row_array(&row) {
        return None;
    }
    Some(pointer(row, false, mutable, false))
}

// An array type that, as the element of a pointer or slice, is a row laid
// out on its own: one with a size, fixed ([M]T), framed ([!]T) or packed
// ([AxB]T). The size of a row a literal gives ([_]T) is still to be known.
pub fn is_row_array(t: &Ty) -> bool {
    match &**t {
        ResolvedType::Array(a) => a.sizes.as_ref().is_some_and(|sizes| !sizes.is_empty() && !sizes.contains(&ArraySize::Inferred)),
        _ => false,
    }
}

// The array a null-terminated pointer reads (the [!]T of a *[!]T, or the
// [!]T itself, which is held as its pointer), or None for any other type.
/// What is given back is an array (`as_array`).
pub fn framed_array(t: &Ty) -> Option<Ty> {
    let u = unwrap(t);
    let array = match &*u {
        ResolvedType::Pointer(p) => unwrap(&p.pointee),
        _ => u.clone(),
    };
    match &*array {
        ResolvedType::Array(a) if matches!(a.sizes.as_deref(), Some([ArraySize::Null])) => Some(array.clone()),
        _ => None,
    }
}

// Helper to check if a size is a framing specifier
pub fn is_framing(size: ArraySize) -> bool {
    size == ArraySize::Null || size == ArraySize::Prefix
}

pub fn tuple(fields: Vec<ResolvedField>) -> Ty {
    Rc::new(ResolvedType::Tuple(TupleRT { fields }))
}

pub fn func(params: Vec<ResolvedField>, returns: Vec<ResolvedField>) -> Ty {
    Rc::new(ResolvedType::Func(FuncRT { params, returns }))
}

thread_local! {
    static VOID: Ty = Rc::new(ResolvedType::Void);
}

/// TypeScript's `VOID`: the one void type, the same `Rc` each time, so that
/// `t === VOID` is `Rc::ptr_eq(&t, &void())`.
pub fn void() -> Ty {
    VOID.with(|v| v.clone())
}

pub fn comptime_int(value: BigInt, bits: bool) -> Ty {
    Rc::new(ResolvedType::ComptimeInt(ComptimeIntRT { value, bits }))
}

pub fn comptime_float(value: f64) -> Ty {
    Rc::new(ResolvedType::ComptimeFloat(ComptimeFloatRT { value }))
}

pub fn comptime_list(elements: Vec<Ty>) -> Ty {
    Rc::new(ResolvedType::ComptimeList(ComptimeListRT { elements }))
}

pub fn comptime_array_literal(element: Ty, count: f64) -> Ty {
    Rc::new(ResolvedType::ComptimeArray(ComptimeArrayRT { element, count }))
}

pub fn named(name: &str, ty: Ty) -> Ty {
    Rc::new(ResolvedType::Named(NamedRT { name: name.into(), ty }))
}

pub fn host_ref(name: &str, optional: impl Into<Option<bool>>) -> Ty {
    Rc::new(ResolvedType::Host(HostRT { name: name.into(), optional: flag(optional) }))
}

/// An enum: TypeScript writes the object, `{ kind: 'enum', variants, name }`.
pub fn enum_type(variants: Vec<EnumVariantRT>, name: Option<&str>) -> Ty {
    Rc::new(ResolvedType::Enum(EnumRT::new(variants, name.map(Str::from))))
}

/// A variant of an enum: TypeScript writes the object, `{ name, fields }`.
pub fn variant(name: &str, fields: Option<Vec<ResolvedField>>) -> EnumVariantRT {
    EnumVariantRT { name: name.into(), fields, at: None }
}

// The first part of a type that `picks`, among what the type holds by value:
// the type itself, under any name, a field of a struct or tuple, an element of
// a fixed array or of an array literal. A pointer or a slice holds nothing by
// value: what it points at is asked about where it is made. This is the one
// question asked of a type wherever it may reach memory (a value with no
// bytes is never there) and wherever it would start with a default (a value
// that may not be none has none): host references ask it now, and function
// values are meant to ask it the same way.
pub fn held_in(t: &Ty, picks: &dyn Fn(&ResolvedType) -> bool) -> Option<Ty> {
    held_in_seen(t, picks, &mut HashSet::default())
}

fn held_in_seen(t: &Ty, picks: &dyn Fn(&ResolvedType) -> bool, seen: &mut HashSet<TyId>) -> Option<Ty> {
    // A type that holds no other is picked or not, seen before or not: one
    // seen before was not picked, or the search was over.
    if !matches!(
        &**t,
        ResolvedType::Named(_) | ResolvedType::ForwardRef(_) | ResolvedType::Tuple(_) | ResolvedType::Array(_) | ResolvedType::ComptimeArray(_) | ResolvedType::ComptimeList(_) | ResolvedType::Enum(_)
    ) {
        return if picks(t) { Some(t.clone()) } else { None };
    }
    if !seen.insert(ty_id(t)) {
        return None;
    }
    if picks(t) {
        return Some(t.clone());
    }
    match &**t {
        ResolvedType::Named(n) => held_in_seen(&n.ty, picks, seen),
        ResolvedType::ForwardRef(r) => r.target().and_then(|target| held_in_seen(&target, picks, seen)),
        ResolvedType::Tuple(tuple) => tuple.fields.iter().find_map(|f| held_in_seen(&f.ty, picks, seen)),
        ResolvedType::Array(ArrayRT { element, .. }) | ResolvedType::ComptimeArray(ComptimeArrayRT { element, .. }) => held_in_seen(element, picks, seen),
        ResolvedType::ComptimeList(list) => list.elements.iter().find_map(|e| held_in_seen(e, picks, seen)),
        ResolvedType::Enum(e) => e.variants.iter().flat_map(|v| v.payload()).find_map(|f| held_in_seen(&f.ty, picks, seen)),
        _ => None,
    }
}

fn is_enum(t: &ResolvedType) -> bool {
    matches!(t, ResolvedType::Enum(_))
}

// The first enum a type holds by value, at any depth (the type itself, a
// field, an element), or None. A value that holds one has no one list of
// scalars at fixed offsets in memory (memoryParts): which bytes it has
// depends on its variant.
/// What is given back is an enum (`as_enum`).
pub fn enum_in(t: &Ty) -> Option<Ty> {
    held_in(t, &is_enum)
}

fn is_host(t: &ResolvedType) -> bool {
    matches!(t, ResolvedType::Host(_))
}
fn is_plain_host(t: &ResolvedType) -> bool {
    matches!(t, ResolvedType::Host(h) if !h.optional)
}

// The first host reference a type holds by value, or None: such a type is
// never in memory.
/// What is given back is a host type (`as_host`).
pub fn host_in(t: &Ty) -> Option<Ty> {
    held_in(t, &is_host)
}

// The first plain host reference (one that is never null) a type holds by
// value, or None: such a type has no default, so it gets its value where it
// is declared, and a value of it that the host gives is checked where it
// comes in.
/// What is given back is a host type (`as_host`).
pub fn plain_host_in(t: &Ty) -> Option<Ty> {
    held_in(t, &is_plain_host)
}

pub fn forward_ref(name: &str) -> Ty {
    Rc::new(ResolvedType::ForwardRef(ForwardRefRT { name: name.into(), target: RefCell::new(None) }))
}

pub fn field(name: Option<&str>, ty: Ty) -> ResolvedField {
    ResolvedField { name: name.map(Str::from), ty, at: None }
}

// Create the default concrete type for a comptime list or array
// Comptime arrays default to *[_]T (pointer to inferred-size array)
pub fn default_array_type(t: &Ty) -> Option<Ty> {
    // Handle comptime_list: find innermost element and count depth
    if let ResolvedType::ComptimeList(list) = &**t {
        // Find common element type and max depth
        let mut depth = 1;
        let mut elem_type: Option<Ty> = None;

        for elem in &list.elements {
            let (element, nesting) = find_innermost_element(elem);
            match &elem_type {
                None => {
                    elem_type = Some(element);
                    depth = depth.max(nesting + 1);
                }
                Some(known) if !type_equals(known, &element) => {
                    // Heterogeneous list - can't create default type
                    return None;
                }
                Some(_) => depth = depth.max(nesting + 1),
            }
        }

        // Empty list defaults to *[_]u8
        let elem_type = elem_type.unwrap_or_else(|| primitive(U8, None));

        // Apply defaults to the innermost element type
        let resolved_elem = defaultize_element(&elem_type)?;

        // Build sizes: one '_' per nesting level (comptime/inferred)
        let sizes = vec![ArraySize::Inferred; depth];
        return Some(pointer(array(resolved_elem, Some(sizes)), false, false, false));
    }

    // Handle comptime array type ([_]T)
    if let ResolvedType::Array(a) = &**t {
        if a.has_size(ArraySize::Inferred) {
            let mut depth = 1;
            let mut elem = a.element.clone();
            while let Some(inner) = elem.as_array().filter(|inner| inner.has_size(ArraySize::Inferred)).map(|inner| inner.element.clone()) {
                depth += 1;
                elem = inner;
            }

            let resolved_elem = defaultize_element(&elem)?;

            let sizes = vec![ArraySize::Inferred; depth];
            return Some(pointer(array(resolved_elem, Some(sizes)), false, false, false));
        }
    }

    None
}

// Find the innermost non-comptime-list element and count nesting depth
fn find_innermost_element(t: &Ty) -> (Ty, usize) {
    match &**t {
        ResolvedType::ComptimeList(list) => {
            if list.elements.is_empty() {
                return (primitive(U8, None), 1);
            }
            let (element, nesting) = find_innermost_element(&list.elements[0]);
            (element, nesting + 1)
        }
        ResolvedType::Array(a) if a.has_size(ArraySize::Inferred) => {
            let (element, nesting) = find_innermost_element(&a.element);
            (element, nesting + 1)
        }
        _ => (t.clone(), 0),
    }
}

// Apply default rules to element types (comptime_int → i32, comptime_float → f64)
fn defaultize_element(t: &Ty) -> Option<Ty> {
    match &**t {
        ResolvedType::ComptimeInt(_) => Some(primitive(I32, None)),
        ResolvedType::ComptimeFloat(_) => Some(primitive(F64, None)),
        ResolvedType::Primitive(_) => Some(t.clone()),
        // For other types (tuples, pointers, etc.), can't auto-default
        _ => None,
    }
}

// === Type Equality ===

// Compare array sizes (handles multi-dimensional arrays)
fn sizes_equal(a: &Option<Vec<ArraySize>>, b: &Option<Vec<ArraySize>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (None, _) | (_, None) => false,
        (Some(a), Some(b)) => a.len() == b.len() && a.iter().zip(b).all(|(v, w)| v == w),
    }
}

// Check if source sizes are compatible with target sizes for coercion
// - Comptime sizes ('_') can coerce to any framing
// - Fixed sizes must match
fn sizes_compatible(target: &Option<Vec<ArraySize>>, source: &Option<Vec<ArraySize>>) -> bool {
    // Unbounded target accepts anything
    if target.is_none() {
        return true;
    }
    // Unbounded source can't satisfy bounded target
    let Some(source_sizes) = source else { return false };

    // Comptime source ('_') can coerce to any framing
    if source_sizes.len() == 1 && source_sizes[0] == ArraySize::Inferred {
        return true;
    }

    // Otherwise sizes must match exactly
    sizes_equal(target, source)
}

pub fn type_equals(a: &Ty, b: &Ty) -> bool {
    type_equals_assumed(a, b, &[])
}

fn type_equals_assumed(a: &Ty, b: &Ty, assumed: &[(TyId, TyId)]) -> bool {
    if Rc::ptr_eq(a, b) {
        return true;
    }
    // Aliases are transparent on either side, at any depth (e.g. the pointee of
    // [*]mut Slot): compare the underlying types.
    if let ResolvedType::Named(n) = &**a {
        return type_equals_assumed(&n.ty, b, assumed);
    }
    if let ResolvedType::Named(n) = &**b {
        return type_equals_assumed(a, &n.ty, assumed);
    }
    match follow_refs(a, b, assumed) {
        Followed::Assumed => return true,
        Followed::On(a, b, assumed) => return type_equals_assumed(&a, &b, &assumed),
        Followed::No => {}
    }

    let fields_equal = |fs: &[ResolvedField], gs: &[ResolvedField]| fs.len() == gs.len() && fs.iter().zip(gs).all(|(f, g)| field_equals(f, g, assumed));

    match (&**a, &**b) {
        (ResolvedType::Primitive(a), ResolvedType::Primitive(b)) => a.name == b.name && a.max == b.max,

        (ResolvedType::Pointer(a), ResolvedType::Pointer(b)) => {
            a.boundary == b.boundary && a.mutable == b.mutable && a.optional == b.optional && type_equals_assumed(&a.pointee, &b.pointee, assumed)
        }

        (ResolvedType::Slice(a), ResolvedType::Slice(b)) => a.mutable == b.mutable && a.optional == b.optional && type_equals_assumed(&a.element, &b.element, assumed),

        (ResolvedType::Array(a), ResolvedType::Array(b)) => sizes_equal(&a.sizes, &b.sizes) && type_equals_assumed(&a.element, &b.element, assumed),

        (ResolvedType::Tuple(a), ResolvedType::Tuple(b)) => fields_equal(&a.fields, &b.fields),

        (ResolvedType::Func(a), ResolvedType::Func(b)) => {
            if a.params.len() != b.params.len() {
                return false;
            }
            if a.returns.len() != b.returns.len() {
                return false;
            }
            fields_equal(&a.params, &b.params) && fields_equal(&a.returns, &b.returns)
        }

        (ResolvedType::Void, ResolvedType::Void) => true,

        (ResolvedType::ComptimeInt(a), ResolvedType::ComptimeInt(b)) => a.value == b.value,

        (ResolvedType::ComptimeFloat(a), ResolvedType::ComptimeFloat(b)) => a.value == b.value,

        (ResolvedType::ComptimeList(a), ResolvedType::ComptimeList(b)) => {
            a.elements.len() == b.elements.len() && a.elements.iter().zip(&b.elements).all(|(e, f)| type_equals_assumed(e, f, assumed))
        }

        (ResolvedType::ComptimeArray(a), ResolvedType::ComptimeArray(b)) => a.count == b.count && type_equals_assumed(&a.element, &b.element, assumed),

        // Forward refs are equal if they reference the same type name
        (ResolvedType::ForwardRef(a), ResolvedType::ForwardRef(b)) => a.name == b.name,

        (ResolvedType::Host(a), ResolvedType::Host(b)) => a.name == b.name && a.optional == b.optional,

        (ResolvedType::Enum(a), ResolvedType::Enum(b)) => {
            if a.variants.len() != b.variants.len() {
                return false;
            }
            a.variants.iter().zip(&b.variants).all(|(v, w)| {
                if v.name != w.name {
                    return false;
                }
                match (&v.fields, &w.fields) {
                    (None, None) => true,
                    (Some(fs), Some(gs)) => fields_equal(fs, gs),
                    _ => false,
                }
            })
        }

        // a.kind !== b.kind
        _ => false,
    }
}

fn field_equals(a: &ResolvedField, b: &ResolvedField, assumed: &[(TyId, TyId)]) -> bool {
    a.name == b.name && type_equals_assumed(&a.ty, &b.ty, assumed)
}

// === Type Assignability ===

// Two orthogonal dimensions of type conversion:
// 1. Lossiness: can the conversion lose information?
//    - lossless: all values preserved (implicit, no `as` needed)
//    - lossy: may truncate/lose precision (explicit `as` required)
// 2. Reinterpret: can the bytes be read directly with different type?
//    - true: same bytes, just different interpretation (e.g., i32↔u32, [4]u8→[1]u32)
//    - false: bytes must be re-encoded (e.g., i32→i64 needs sign-extend, []u8→[]u16 needs copy)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lossiness {
    Lossless,
    Lossy,
}

/// TypeScript: `{ compatible: false } | { compatible: true; lossiness; reinterpret }`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignResult {
    Incompatible,
    Compatible { lossiness: Lossiness, reinterpret: bool },
}

impl AssignResult {
    /// `result.compatible`
    pub fn compatible(self) -> bool {
        self != AssignResult::Incompatible
    }

    /// `result.compatible && result.lossiness === 'lossless'`
    pub fn is_lossless(self) -> bool {
        matches!(self, AssignResult::Compatible { lossiness: Lossiness::Lossless, .. })
    }

    /// `result.compatible && result.lossiness === 'lossy'`
    pub fn is_lossy(self) -> bool {
        matches!(self, AssignResult::Compatible { lossiness: Lossiness::Lossy, .. })
    }

    /// `result.compatible && result.reinterpret`
    pub fn reinterpret(self) -> bool {
        matches!(self, AssignResult::Compatible { reinterpret: true, .. })
    }
}

// Helper to create results
const INCOMPATIBLE: AssignResult = AssignResult::Incompatible;
fn lossless(reinterpret: bool) -> AssignResult {
    AssignResult::Compatible { lossiness: Lossiness::Lossless, reinterpret }
}
fn lossy(reinterpret: bool) -> AssignResult {
    AssignResult::Compatible { lossiness: Lossiness::Lossy, reinterpret }
}

// Mutability compatibility: mut→const OK, const→mut NOT OK
fn mut_compatible(target_mut: bool, source_mut: bool) -> bool {
    if target_mut && !source_mut {
        return false;
    }
    true
}

// Whether unwrap() goes through a forward reference on its way
fn through_ref(t: &Ty) -> bool {
    match &**unwrap_to_cut_ref(t) {
        ResolvedType::ForwardRef(r) => r.target().is_some(),
        _ => false,
    }
}

thread_local! {
    // The pairs of types whose assignability is being decided, where one of them
    // is a type that refers to itself. Coming round to one again, it holds: what
    // is still to be compared on the way is compared elsewhere.
    static ASSIGNING: RefCell<Vec<(TyId, TyId)>> = const { RefCell::new(Vec::new()) };
}

// Check if source type can be assigned to target type
// Returns lossiness and reinterpretability
pub fn type_assign_result(target: &Ty, source: &Ty) -> AssignResult {
    if !through_ref(target) && !through_ref(source) {
        return assign_result(target, source);
    }
    let pair = (ty_id(target), ty_id(source));
    if ASSIGNING.with(|assigning| assigning.borrow().contains(&pair)) {
        return lossless(true);
    }
    ASSIGNING.with(|assigning| assigning.borrow_mut().push(pair));
    // try ... finally
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            ASSIGNING.with(|assigning| assigning.borrow_mut().pop());
        }
    }
    let _pop = Pop;
    assign_result(target, source)
}

// A pointer to a name for an array, *A for A = [3]u16, as the pointer to the
// array it names (2.11): the rules below read what a pointer points to.
fn pointing_through_name(t: Ty) -> Ty {
    let ResolvedType::Pointer(p) = &*t else { return t };
    if !matches!(&*p.pointee, ResolvedType::Named(_) | ResolvedType::ForwardRef(_)) {
        return t;
    }
    let pointee = unwrap(&p.pointee);
    if pointee.as_array().is_some() {
        Rc::new(ResolvedType::Pointer(PointerRT { pointee, ..p.clone() }))
    } else {
        t
    }
}

fn assign_result(target: &Ty, source: &Ty) -> AssignResult {
    let t = pointing_through_name(unwrap(target));
    let s = pointing_through_name(unwrap(source));

    // An element that assigns with nothing lost, and one that is also read
    // as it lies
    let element_fits = |target: &Ty, source: &Ty| type_assign_result(target, source).is_lossless();
    let element_lies = |target: &Ty, source: &Ty| {
        let result = type_assign_result(target, source);
        result.is_lossless() && result.reinterpret()
    };

    // What each is, by kind: the rules below ask in turn
    let (t_prim, s_prim) = (t.as_primitive(), s.as_primitive());
    let (t_ptr, s_ptr) = (t.as_pointer(), s.as_pointer());
    let (t_slice, s_slice) = (t.as_slice(), s.as_slice());
    let (t_array, s_array) = (t.as_array(), s.as_array());
    let s_int = s.as_comptime_int();
    let s_list = s.as_comptime_list();
    let s_lit = s.as_comptime_array();
    // The array a pointer target points to (t.pointee.kind === 'array')
    let t_ptr_array = t_ptr.and_then(|p| p.pointee.as_array());

    // Exact match (after unwrapping aliases)
    if type_equals(&t, &s) {
        return lossless(true);
    }

    // Ranged integer widening: u8#8 → u8#16 → u8 (narrower range fits wider)
    if let (Some(tp), Some(sp)) = (t_prim, s_prim) {
        if tp.name == sp.name {
            if let Some(s_max) = sp.max {
                if tp.max.is_none_or(|t_max| s_max <= t_max) {
                    return lossless(true);
                }
            }
        }
    }

    // 0 is none for an optional slice, as for an optional pointer: its
    // pointer is 0 (and so is its length). Any other number is no slice.
    if s_int.is_some_and(|i| i.value.is_zero()) && t_slice.is_some_and(|ts| ts.optional) {
        return lossless(false);
    }

    // 0 is none for an optional host reference, as for an optional pointer.
    // A plain one is never null, and no number is one.
    if s_int.is_some_and(|i| i.value.is_zero()) && t.as_host().is_some_and(|h| h.optional) {
        return lossless(false);
    }

    // Non-optional widens to optional: *T → ?*T, []T → ?[]T, Canvas → ?Canvas
    if is_optional(&t) && !is_optional(&s) {
        return type_assign_result(&unwrap_optional(&t), &s);
    }

    // Comptime int can coerce to any integer type that fits, and to a float
    // that holds it exactly
    // Not reinterpretable: comptime has no bytes, concrete type does
    if let (Some(si), Some(tp)) = (s_int, t_prim) {
        let fits = comptime_int_fits(&si.value, tp) || (si.bits && tp.max.is_none() && comptime_int_fits(&!&si.value, tp));
        return if fits { lossless(false) } else { INCOMPATIBLE };
    }

    // Comptime int can coerce to pointer types (raw address). A slice is two
    // values, a pointer and a length: an address alone isn't one.
    if s_int.is_some() && t_ptr.is_some() {
        return lossless(false);
    }

    // Comptime float can coerce to f32 or f64
    if let (Some(_), Some(tp)) = (s.as_comptime_float(), t_prim) {
        return if tp.name == F32 || tp.name == F64 { lossless(false) } else { INCOMPATIBLE };
    }

    // Comptime list can coerce to slice
    if let (Some(list), Some(ts)) = (s_list, t_slice) {
        // Check all elements can be assigned to target element type
        for elem in &list.elements {
            if !element_fits(&ts.element, elem) {
                return INCOMPATIBLE;
            }
        }
        return lossless(false);
    }

    // Comptime list can coerce to array types
    if let (Some(list), Some(ta)) = (s_list, t_array) {
        // Can't assign to comptime array type [_]T - needs to be pointer-wrapped
        if ta.has_size(ArraySize::Inferred) {
            return INCOMPATIBLE;
        }
        // Check size compatibility for fixed arrays
        if let Some(total) = total_elements(&ta.sizes) {
            if total != list.elements.len() as f64 {
                return INCOMPATIBLE;
            }
        }
        // Check all elements can be assigned to target element type
        for elem in &list.elements {
            if !element_fits(&ta.element, elem) {
                return INCOMPATIBLE;
            }
        }
        return lossless(false);
    }

    // Comptime list can coerce to pointer-to-array types (*[N]T, *[!]T, etc.)
    if let (Some(list), Some(target_array)) = (s_list, t_ptr_array) {
        // Check size compatibility for fixed arrays
        if let Some(total) = total_elements(&target_array.sizes) {
            if total != list.elements.len() as f64 {
                return INCOMPATIBLE;
            }
        }
        // Check all elements can be assigned to target element type
        for elem in &list.elements {
            if !element_fits(&target_array.element, elem) {
                return INCOMPATIBLE;
            }
        }
        return lossless(false);
    }

    // Comptime array literal can coerce to slice: comptime_array -> []T
    if let (Some(lit), Some(ts)) = (s_lit, t_slice) {
        if element_fits(&ts.element, &lit.element) {
            return lossless(false);
        }
    }

    // Comptime array literal can coerce to fixed array: comptime_array -> [N]T
    if let (Some(lit), Some(ta)) = (s_lit, t_array) {
        // Can't assign to inferred-size array [_]T
        if ta.has_size(ArraySize::Inferred) {
            return INCOMPATIBLE;
        }
        // Check size compatibility
        if let Some(total) = total_elements(&ta.sizes) {
            if total != lit.count {
                return INCOMPATIBLE;
            }
        }
        if element_fits(&ta.element, &lit.element) {
            return lossless(false);
        }
    }

    // Comptime array literal can coerce to pointer-to-array: comptime_array -> *[N]T or *[N,M]T
    if let (Some(lit), Some(target_array)) = (s_lit, t_ptr_array) {
        if let Some(sizes) = fixed_sizes(&target_array.sizes) {
            if sizes.len() == 1 {
                // 1D: count must match
                if sizes[0] != lit.count {
                    return INCOMPATIBLE;
                }
                if element_fits(&target_array.element, &lit.element) {
                    return lossless(false);
                }
            } else {
                // Multi-dim: outer dimension must match count, element must coerce to *[remaining]T
                // (No sizes at all: undefined is no count.)
                if sizes.first() != Some(&lit.count) {
                    return INCOMPATIBLE;
                }
                let inner_target = pointer(array(target_array.element.clone(), Some(sizes[1..].iter().map(|n| ArraySize::Fixed(*n)).collect())), false, false, false);
                if element_fits(&inner_target, &lit.element) {
                    return lossless(false);
                }
            }
        } else {
            // Unsized: just check element compatibility
            if element_fits(&target_array.element, &lit.element) {
                return lossless(false);
            }
        }
    }

    // Comptime array [_]T can coerce to pointer-to-array *[N]T, *[!]T, etc.
    if let (Some(sa), Some(target_array)) = (s_array, t_ptr_array) {
        if sa.has_size(ArraySize::Inferred) {
            // Check element types are compatible
            if !element_fits(&target_array.element, &sa.element) {
                return INCOMPATIBLE;
            }
            return lossless(false);
        }
    }

    // An array that is a value ([N]T, held in registers) has no address, so it
    // is no pointer and no slice: only an array held as its pointer (a [!]T)
    // coerces to one.
    // Fixed array coerces to pointer-to-array: [N]T → *[N]T
    if let (Some(sa), Some(target_array)) = (s_array, t_ptr_array) {
        if !is_value_array(sa) && !sa.has_size(ArraySize::Inferred) && element_fits(&target_array.element, &sa.element) && sizes_compatible(&target_array.sizes, &sa.sizes) {
            return lossless(false);
        }
    }

    // No array without its pointer coerces to a slice: a [N]T is a value, and
    // one held as its pointer ([!]T, [?]T, a packed [NxM]T) has no length to
    // give it here: (s.ptr, s.len) is the slice (9.5). A pointer to it does.

    // Fixed array coerces to many-pointer: [N]T → [*]T
    if let (Some(sa), Some(target_array)) = (s_array, t_ptr_array) {
        if !is_value_array(sa) && target_array.sizes.is_none() && element_fits(&target_array.element, &sa.element) {
            return lossless(false);
        }
    }

    // Integer/float widening is lossless but not reinterpretable (extend instruction)
    if let (Some(tp), Some(sp)) = (t_prim, s_prim) {
        if is_widening_conversion(sp.name, tp.name) {
            return lossless(false);
        }
    }

    // Tuple field-by-field coercion (only lossless field conversions allowed)
    if let (Some(tt), Some(st)) = (t.as_tuple(), s.as_tuple()) {
        if tt.fields.len() != st.fields.len() {
            return INCOMPATIBLE;
        }
        let mut all_reinterpret = true;
        for (tf, sf) in tt.fields.iter().zip(&st.fields) {
            if tf.name != sf.name {
                return INCOMPATIBLE;
            }
            let field_result = type_assign_result(&tf.ty, &sf.ty);
            // Tuple coercion only allows lossless field conversions
            if !field_result.is_lossless() {
                return INCOMPATIBLE;
            }
            if !field_result.reinterpret() {
                all_reinterpret = false;
            }
        }
        return lossless(all_reinterpret);
    }

    // Array type coercion
    if let (Some(ta), Some(sa)) = (t_array, s_array) {
        // Can't assign to comptime array type [_]T
        if ta.has_size(ArraySize::Inferred) {
            return INCOMPATIBLE;
        }

        // Comptime source can coerce to any framing
        if sa.has_size(ArraySize::Inferred) {
            if !element_fits(&ta.element, &sa.element) {
                return INCOMPATIBLE;
            }
            return lossless(false);
        }

        // Check element type compatibility
        let elem_result = type_assign_result(&ta.element, &sa.element);
        if !elem_result.is_lossless() {
            return INCOMPATIBLE;
        }

        // Check sizes compatibility
        if !sizes_compatible(&ta.sizes, &sa.sizes) {
            return INCOMPATIBLE;
        }

        return lossless(elem_result.reinterpret());
    }

    // Slice coercion
    if let (Some(ts), Some(ss)) = (t_slice, s_slice) {
        // Optional slice cannot implicitly narrow to non-optional
        if ss.optional && !ts.optional {
            return INCOMPATIBLE;
        }
        if !mut_compatible(ts.mutable, ss.mutable) {
            return INCOMPATIBLE;
        }
        // A slice is a view of memory: its elements are read as they lie, so they
        // have to be laid out as the target's are. A []u8 isn't a []u16, though a
        // u8 is a u16.
        if !element_lies(&ts.element, &ss.element) {
            return INCOMPATIBLE;
        }
        return lossless(true);
    }

    if let (Some(tp), Some(sp)) = (t_ptr, s_ptr) {
        // Optional pointer cannot implicitly narrow to non-optional
        if sp.optional && !tp.optional {
            return INCOMPATIBLE;
        }

        // Mutable pointer coerces to const pointer: *mut T -> *T (widening)
        if sp.mutable && !tp.mutable {
            if type_equals(&tp.pointee, &sp.pointee) {
                return lossless(true);
            }
            // Also handle *mut [N]T -> *[N]T where pointees match structurally
            if tp.pointee.kind() == sp.pointee.kind() {
                let inner_result = type_assign_result(&pointer(tp.pointee.clone(), false, false, false), &pointer(sp.pointee.clone(), false, false, false));
                if inner_result.is_lossless() {
                    return lossless(true);
                }
            }
        }
    }

    // What a pointer points to, under its name as well: *A for A = [3]u16
    let s_pointee = s_ptr.map(|sp| unwrap(&sp.pointee));
    // The array it is, where it is one
    let s_pointee_array = s_pointee.as_deref().and_then(|p| p.as_array());

    // Pointer-to-array can coerce to slice: *[N]T -> []T (respects mutability).
    // The slice's length is N: a many-pointer [*]T has none to give, and a
    // *[!]T would have to be scanned for it.
    if let (Some(ts), Some(sp), Some(pointee)) = (t_slice, s_ptr, s_pointee_array) {
        if is_fixed_sizes(&pointee.sizes) {
            if !mut_compatible(ts.mutable, sp.mutable) {
                return INCOMPATIBLE;
            }
            if element_lies(&ts.element, &pointee.element) {
                return lossless(true);
            }
        }
    }

    // Pointer-to-array can coerce to framed array: *[N]T -> [!]T, [?]T
    if let (Some(ta), Some(pointee)) = (t_array, s_pointee_array) {
        if ta.sizes.as_ref().is_some_and(|sizes| sizes.iter().any(|s| is_framing(*s))) && element_lies(&ta.element, &pointee.element) {
            return lossless(true);
        }
    }

    // Pointer-to-array can coerce to many-pointer: *[N]T -> [*]T (respects mutability)
    if let (Some(tp), Some(target_array), Some(sp), Some(pointee)) = (t_ptr, t_ptr_array, s_ptr, s_pointee_array) {
        if target_array.sizes.is_none() && pointee.sizes.is_some() {
            if !mut_compatible(tp.mutable, sp.mutable) {
                return INCOMPATIBLE;
            }
            if element_lies(&target_array.element, &pointee.element) {
                return lossless(true);
            }
        }
    }

    // Comptime array can coerce to slice: [_]T -> []T
    // Array literals are always placed in data section, so implicit &array is taken
    if let (Some(ts), Some(sa)) = (t_slice, s_array) {
        if sa.has_size(ArraySize::Inferred) && element_fits(&ts.element, &sa.element) {
            return lossless(false); // Not reinterpretable - creates fat pointer from array
        }
    }

    // Many-pointer [*]T can coerce to plain pointer *T
    // This is a demotion - we lose the "multiple elements" information
    if let (Some(tp), Some(sp)) = (t_ptr, s_ptr) {
        if let Some(many) = sp.pointee.as_array().filter(|a| a.sizes.is_none()) {
            // Check element types match
            if type_equals(&tp.pointee, &many.element) {
                return lossless(true);
            }
        }
    }

    // Function type assignability (exact match required)
    // Functions are reference types (table indices), so no coercion is possible
    if let (Some(tf), Some(sf)) = (t.as_func(), s.as_func()) {
        // Must have same number of params and returns
        if tf.params.len() != sf.params.len() {
            return INCOMPATIBLE;
        }
        if tf.returns.len() != sf.returns.len() {
            return INCOMPATIBLE;
        }
        // Check each param type matches exactly
        for (tp, sp) in tf.params.iter().zip(&sf.params) {
            if !type_equals(&tp.ty, &sp.ty) {
                return INCOMPATIBLE;
            }
        }
        // Check each return type matches exactly
        for (tr, sr) in tf.returns.iter().zip(&sf.returns) {
            if !type_equals(&tr.ty, &sr.ty) {
                return INCOMPATIBLE;
            }
        }
        return lossless(true); // Exact same function type, reinterpret as same value
    }

    // Lossy+reinterpret: pointer to same-size pointee type
    if let (Some(tp), Some(sp)) = (t_ptr, s_ptr) {
        if !mut_compatible(tp.mutable, sp.mutable) {
            return INCOMPATIBLE;
        }
        let t_size = primitive_byte_size(&tp.pointee);
        let s_size = primitive_byte_size(&sp.pointee);
        if t_size.is_some() && t_size == s_size {
            return lossy(true);
        }
    }

    // Lossy+reinterpret: same-size primitive type punning within same family (i32 <-> u32)
    // Note: int<->float is lossy+not-reinterpret (different value domains)
    if t_prim.is_some() && s_prim.is_some() {
        let t_size = primitive_byte_size(&t);
        let s_size = primitive_byte_size(&s);
        let same_family = (is_integer(&t) && is_integer(&s)) || (is_float(&t) && is_float(&s));
        if t_size.is_some() && t_size == s_size && same_family {
            return lossy(true);
        }
    }

    // Lossy+not-reinterpret: narrowing conversions (i64 -> i32, etc.)
    if let (Some(tp), Some(sp)) = (t_prim, s_prim) {
        if is_narrowing_conversion(sp.name, tp.name) {
            return lossy(false);
        }
        // Float <-> int conversions
        if is_float_int_conversion(sp.name, tp.name) {
            return lossy(false);
        }
    }

    INCOMPATIBLE
}

// Convenience wrapper - check if lossless assignment is possible (no explicit cast needed)
pub fn type_assignable(target: &Ty, source: &Ty) -> bool {
    type_assign_result(target, source).is_lossless()
}

// === Type Formatting ===

// Format array sizes for display
fn sizes_to_string(sizes: &Option<Vec<ArraySize>>) -> String {
    match sizes {
        None => "*".to_string(), // unbounded [*]T
        Some(sizes) => sizes.iter().map(|s| s.text()).collect::<Vec<_>>().join("x"),
    }
}

/// TypeScript's `opts?: { compact?: boolean }`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypeTextOpts {
    pub compact: bool,
}

/// `typeToString(t)`
pub fn type_to_string(t: &Ty) -> String {
    type_to_string_with(t, TypeTextOpts::default())
}

/// `typeToString(t, opts)`
pub fn type_to_string_with(t: &Ty, opts: TypeTextOpts) -> String {
    let compact = opts.compact;
    let sep = if compact { "," } else { ", " };
    let arrow = if compact { "->" } else { " -> " };
    let fields_text = |fields: &[ResolvedField]| fields.iter().map(|f| field_to_string(f, opts)).collect::<Vec<_>>().join(sep);

    match &**t {
        ResolvedType::Primitive(p) => match p.max {
            Some(max) => format!("{}#{}", p.name, js_number(max)),
            None => p.name.to_string(),
        },

        ResolvedType::Pointer(p) => {
            let opt = if p.optional { "?" } else { "" };
            let mutable = if p.mutable { "mut " } else { "" };
            // Many-pointer: [*]T or [*]mut T
            if let Some(many) = p.pointee.as_array().filter(|a| a.sizes.is_none()) {
                return format!("{opt}[*]{mutable}{}", type_to_string_with(&many.element, opts));
            }
            let prefix = if p.boundary { "^" } else { "*" };
            format!("{opt}{prefix}{mutable}{}", type_to_string_with(&p.pointee, opts))
        }

        ResolvedType::Slice(s) => {
            let opt = if s.optional { "?" } else { "" };
            let mutable = if s.mutable { "mut " } else { "" };
            format!("{opt}[]{mutable}{}", type_to_string_with(&s.element, opts))
        }

        ResolvedType::Array(a) => {
            // [N]T, [N,M]T, [_]T, [!]T, [?]T, [*]T
            let elem = type_to_string_with(&a.element, opts);
            let sizes = sizes_to_string(&a.sizes);
            format!("[{sizes}]{elem}")
        }

        ResolvedType::Tuple(tuple) => {
            if tuple.fields.is_empty() {
                return "()".to_string();
            }
            format!("({})", fields_text(&tuple.fields))
        }

        ResolvedType::Func(f) => {
            let params = if f.params.is_empty() { "()".to_string() } else { format!("({})", fields_text(&f.params)) };
            if f.returns.is_empty() {
                return if compact { format!("{params}->()") } else { format!("func{params}") };
            }
            let returns =
                if f.returns.len() == 1 && f.returns[0].name.is_none() { type_to_string_with(&f.returns[0].ty, opts) } else { format!("({})", fields_text(&f.returns)) };
            if compact {
                format!("{params}{arrow}{returns}")
            } else {
                format!("func{params}{arrow}{returns}")
            }
        }

        ResolvedType::Void => "()".to_string(),

        ResolvedType::ComptimeInt(i) => {
            if compact {
                format!("comptime_int({})", i.value)
            } else {
                format!("int({})", i.value)
            }
        }

        ResolvedType::ComptimeFloat(f) => {
            if compact {
                format!("comptime_float({})", js_number(f.value))
            } else {
                format!("float({})", js_number(f.value))
            }
        }

        ResolvedType::ComptimeList(list) => format!("[{}]", list.elements.iter().map(|e| type_to_string_with(e, opts)).collect::<Vec<_>>().join(sep)),

        ResolvedType::ComptimeArray(a) => format!("[{}]{}", js_number(a.count), type_to_string_with(&a.element, opts)),

        // Just show the alias name
        ResolvedType::Named(n) => n.name.to_string(),

        // Forward reference - just show the type name
        ResolvedType::ForwardRef(r) => r.name.to_string(),

        ResolvedType::Host(h) => format!("{}{}", if h.optional { "?" } else { "" }, h.name),

        ResolvedType::Enum(e) => match &e.name {
            Some(name) => name.to_string(),
            None => enum_text(e, opts),
        },
    }
}

// An enum written out: enum { Red, Rgb(r: u8, g: u8, b: u8) }
pub fn enum_text(t: &EnumRT, opts: TypeTextOpts) -> String {
    let sep = if opts.compact { "," } else { ", " };
    format!("enum {{ {} }}", t.variants.iter().map(|v| variant_to_string(v, opts)).collect::<Vec<_>>().join(sep))
}

// A variant as it is declared: Red, Rgb(r: u8, g: u8, b: u8), Grey(u8)
pub fn variant_to_string(v: &EnumVariantRT, opts: TypeTextOpts) -> String {
    let sep = if opts.compact { "," } else { ", " };
    match &v.fields {
        None => v.name.to_string(),
        Some(fields) => format!("{}({})", v.name, fields.iter().map(|f| field_to_string(f, opts)).collect::<Vec<_>>().join(sep)),
    }
}

// A payload variant as the function its constructor is, what it is built
// from and the enum it makes: (r: u8, g: u8, b: u8) -> Color. A unit
// variant is its enum alone.
pub fn variant_signature(v: &EnumVariantRT, enum_name: &str) -> String {
    match &v.fields {
        None => enum_name.to_string(),
        Some(fields) => format!("({}) -> {enum_name}", fields.iter().map(|f| field_to_string(f, TypeTextOpts::default())).collect::<Vec<_>>().join(", ")),
    }
}

fn field_to_string(f: &ResolvedField, opts: TypeTextOpts) -> String {
    let sep = if opts.compact { ":" } else { ": " };
    // (A name that is the empty string is no name: `if (f.name)`.)
    match &f.name {
        Some(name) if !name.is_empty() => format!("{name}{sep}{}", type_to_string_with(&f.ty, opts)),
        _ => type_to_string_with(&f.ty, opts),
    }
}

// === Type Predicates ===

// Unwrap named types to get the underlying type
/// The same `Rc` as given where there is nothing to unwrap.
pub fn unwrap(t: &Ty) -> Ty {
    let mut t = t.clone();
    loop {
        let next = match &*t {
            ResolvedType::Named(n) => n.ty.clone(),
            ResolvedType::ForwardRef(r) => match r.target() {
                Some(target) => target,
                None => return t,
            },
            _ => return t,
        };
        t = next;
    }
}

// unwrap(), stopping at a forward reference: what a walk over the parts of a
// type uses, where going on into a type that refers to itself would never end.
pub fn unwrap_to_cut(t: &Ty) -> Ty {
    unwrap_to_cut_ref(t).clone()
}

fn unwrap_to_cut_ref(mut t: &Ty) -> &Ty {
    while let ResolvedType::Named(n) = &**t {
        t = &n.ty;
    }
    t
}

// What a forward reference's walk goes on to, once it is resolved. The pair
// of types being compared is remembered first, so that a comparison that
// comes round to it again holds: two types that refer to themselves are equal
// when nothing on the way round tells them apart.
enum Followed {
    No,
    Assumed,
    On(Ty, Ty, Vec<(TyId, TyId)>),
}

fn follow_refs(a: &Ty, b: &Ty, assumed: &[(TyId, TyId)]) -> Followed {
    let through = |t: &Ty| match &**t {
        ResolvedType::ForwardRef(r) => r.target().unwrap_or_else(|| t.clone()),
        _ => t.clone(),
    };
    let (na, nb) = (through(a), through(b));
    if Rc::ptr_eq(&na, a) && Rc::ptr_eq(&nb, b) {
        return Followed::No;
    }
    let pair = (ty_id(a), ty_id(b));
    if assumed.contains(&pair) {
        return Followed::Assumed;
    }
    let mut assumed = assumed.to_vec();
    assumed.push(pair);
    Followed::On(na, nb, assumed)
}

pub fn is_integer(t: &Ty) -> bool {
    unwrap(t).as_primitive().is_some_and(|p| INTEGER.contains(&p.name))
}

pub fn is_signed(t: &Ty) -> bool {
    unwrap(t).as_primitive().is_some_and(|p| SIGNED.contains(&p.name))
}

pub fn is_unsigned(t: &Ty) -> bool {
    unwrap(t).as_primitive().is_some_and(|p| UNSIGNED.contains(&p.name))
}

pub fn is_float(t: &Ty) -> bool {
    unwrap(t).as_primitive().is_some_and(|p| FLOAT.contains(&p.name))
}

pub fn is_numeric(t: &Ty) -> bool {
    is_integer(t) || is_float(t)
}

pub fn is_bool(t: &Ty) -> bool {
    unwrap(t).as_primitive().is_some_and(|p| p.name == Bool)
}

pub fn is_comptime(t: &Ty) -> bool {
    matches!(&*unwrap(t), ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_))
}

// Get bit width of integer type
pub fn int_bit_width(t: &Ty) -> Option<u32> {
    match unwrap(t).as_primitive()?.name {
        I8 | U8 => Some(8),
        I16 | U16 => Some(16),
        I32 | U32 => Some(32),
        I64 | U64 => Some(64),
        _ => None,
    }
}

// Get byte size of a primitive type (or None if not primitive)
pub fn primitive_byte_size(t: &Ty) -> Option<u32> {
    Some(primitive_name_byte_size(unwrap(t).as_primitive()?.name))
}

fn primitive_name_byte_size(name: PrimitiveName) -> u32 {
    match name {
        I8 | U8 | Bool => 1,
        I16 | U16 => 2,
        I32 | U32 | F32 => 4,
        I64 | U64 | F64 => 8,
        I128 | U128 => 16,
        I256 | U256 => 32,
        I512 | U512 => 64,
    }
}

// Bits of integer a float holds exactly: every integer up to 2^bits in magnitude.
fn mantissa_bits(name: PrimitiveName) -> Option<u32> {
    match name {
        F32 => Some(24),
        F64 => Some(53),
        _ => None,
    }
}

// Check if converting from one primitive to another is a safe widening conversion
// Widening: smaller type to larger type where all values are preserved
pub fn is_widening_conversion(from: PrimitiveName, to: PrimitiveName) -> bool {
    if from == to {
        return false;
    }
    if from == F32 && to == F64 {
        return true;
    }
    let Some(from_bounds) = int_bounds(from) else { return false };
    // Integer to float: the mantissa must hold every value of the integer type.
    if let Some(mantissa) = mantissa_bits(to) {
        let limit = BigInt::one() << mantissa;
        return from_bounds.0 >= -&limit && from_bounds.1 <= limit;
    }
    let Some(to_bounds) = int_bounds(to) else { return false };
    from_bounds.0 >= to_bounds.0 && from_bounds.1 <= to_bounds.1
}

// Check if converting from one primitive to another is a narrowing conversion
// Narrowing: larger type to smaller type (may lose data)
pub fn is_narrowing_conversion(from: PrimitiveName, to: PrimitiveName) -> bool {
    if from == to {
        return false;
    }
    // Narrowing is the inverse of widening within same signedness category
    if from == F64 && to == F32 {
        return true;
    }
    let (Some(from_bounds), Some(to_bounds)) = (int_bounds(from), int_bounds(to)) else { return false };
    // Same sign family: narrowing if target is strictly smaller
    let from_signed = SIGNED.contains(&from);
    let to_signed = SIGNED.contains(&to);
    let from_unsigned = UNSIGNED.contains(&from);
    let to_unsigned = UNSIGNED.contains(&to);
    if (from_signed && to_signed) || (from_unsigned && to_unsigned) {
        return to_bounds.1 < from_bounds.1;
    }
    false
}

// Check if conversion is between float and integer types
pub fn is_float_int_conversion(from: PrimitiveName, to: PrimitiveName) -> bool {
    let from_is_float = FLOAT.contains(&from);
    let to_is_float = FLOAT.contains(&to);
    let from_is_int = INTEGER.contains(&from);
    let to_is_int = INTEGER.contains(&to);
    (from_is_float && to_is_int) || (from_is_int && to_is_float)
}

/// The field `field_byte_offset` looks for: TypeScript's `string | number`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKey<'a> {
    Name(&'a str),
    Index(usize),
}

// Get byte offset of a field within a compound type stored in memory. A field
// is found by name, or by position for a number (t.0, t.1).
pub fn field_byte_offset(t: &Ty, field: FieldKey) -> Option<f64> {
    let u = unwrap(t);
    match &*u {
        ResolvedType::Slice(_) => match field {
            FieldKey::Name("ptr") => Some(0.0),
            FieldKey::Name("len") => Some(4.0),
            _ => None,
        },
        ResolvedType::Tuple(tuple) => {
            let mut offset = 0.0;
            for (i, f) in tuple.fields.iter().enumerate() {
                let found = match field {
                    FieldKey::Index(index) => i == index,
                    FieldKey::Name(name) => f.name.as_deref() == Some(name),
                };
                if found {
                    return Some(offset);
                }
                offset += byte_size(&f.ty)?;
            }
            None
        }
        _ => None,
    }
}

// One wasm value of a type as it lies in linear memory: where it starts, and
// the scalar it is read and written as.
#[derive(Clone, Debug)]
pub struct MemoryPart {
    pub offset: f64,
    /// A primitive or a pointer
    pub ty: Ty,
}

// A value type in memory, as the scalars it flattens to, in the order of its
// wasm values (typeToWasm). Fields are packed with no padding, so the offsets
// agree with byteSize and fieldByteOffset. None for a type with no fixed size.
pub fn memory_parts(t: &Ty) -> Option<Vec<MemoryPart>> {
    let u = unwrap(t);
    match &*u {
        ResolvedType::Primitive(p) => {
            let size = primitive_name_byte_size(p.name);
            // Wide integers are 64-bit limbs, least significant first.
            if size > 8 {
                return Some((0..size / 8).map(|i| MemoryPart { offset: (i * 8) as f64, ty: primitive(U64, None) }).collect());
            }
            Some(vec![MemoryPart { offset: 0.0, ty: u.clone() }])
        }
        ResolvedType::Pointer(_) => Some(vec![MemoryPart { offset: 0.0, ty: u.clone() }]),
        ResolvedType::Slice(s) => Some(vec![MemoryPart { offset: 0.0, ty: many_pointer(s.element.clone(), s.mutable) }, MemoryPart { offset: 4.0, ty: primitive(U32, None) }]),
        ResolvedType::Tuple(tuple) => {
            let mut parts: Vec<MemoryPart> = Vec::new();
            let mut offset = 0.0;
            for f in &tuple.fields {
                let field_parts = memory_parts(&f.ty);
                let size = byte_size(&f.ty);
                let (Some(field_parts), Some(size)) = (field_parts, size) else { return None };
                for p in field_parts {
                    parts.push(MemoryPart { offset: offset + p.offset, ty: p.ty });
                }
                offset += size;
            }
            Some(parts)
        }
        ResolvedType::Array(a) => {
            let length = a.value_length()?;
            let elem_parts = memory_parts(&a.element);
            let stride = byte_size(&a.element);
            let (Some(elem_parts), Some(stride)) = (elem_parts, stride) else { return None };
            // (An element of no parts is no parts however many there are.)
            if elem_parts.is_empty() {
                return Some(Vec::new());
            }
            let mut parts = Vec::new();
            let mut i = 0.0;
            while i < length {
                for p in &elem_parts {
                    parts.push(MemoryPart { offset: i * stride + p.offset, ty: p.ty.clone() });
                }
                i += 1.0;
            }
            Some(parts)
        }
        ResolvedType::Void => Some(Vec::new()),
        _ => None,
    }
}

// === Enums ===

// `Array(n).fill(list).flat()`: a list n times over
fn repeated(n: f64, list: &[&'static str]) -> Vec<&'static str> {
    if list.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0.0;
    while i < n {
        out.extend_from_slice(list);
        i += 1.0;
    }
    out
}

// The wasm values a value of a type held by value is laid out in, in order:
// a number, a bool, a pointer or a function one; a slice two (ptr, then len);
// a wide integer its 64-bit limbs, least significant first; a struct or tuple
// its fields in turn, a fixed array its elements in turn; a host reference an
// externref; an enum its i32 tag, then its slots (enumSlots). Comptime types
// have none: they are given a concrete type before they are laid out.
/// Panics, as the TypeScript throws, for a type that has none.
pub fn wasm_types(t: &Ty) -> Vec<&'static str> {
    let u = unwrap(t);
    match &*u {
        ResolvedType::Primitive(p) => match p.name {
            I8 | I16 | U8 | U16 | I32 | U32 | Bool => vec!["i32"],
            I64 | U64 => vec!["i64"],
            F32 => vec!["f32"],
            F64 => vec!["f64"],
            _ => vec!["i64"; (primitive_name_byte_size(p.name) / 8) as usize],
        },
        ResolvedType::Pointer(_) => vec!["i32"],
        ResolvedType::Slice(_) => vec!["i32", "i32"],
        ResolvedType::Array(a) => match a.value_length() {
            Some(length) => repeated(length, &wasm_types(&a.element)),
            // Non-value arrays (many-pointer, framed) are pointers
            None => vec!["i32"],
        },
        ResolvedType::ComptimeArray(a) => repeated(a.count, &wasm_types(&a.element)),
        ResolvedType::Tuple(tuple) => tuple.fields.iter().flat_map(|f| wasm_types(&f.ty)).collect(),
        ResolvedType::Func(_) => vec!["i32"],
        ResolvedType::Void => Vec::new(),
        ResolvedType::Host(_) => vec!["externref"],
        ResolvedType::Enum(e) => {
            let mut out = vec!["i32"];
            out.extend_from_slice(enum_slots(e));
            out
        }
        ResolvedType::ComptimeInt(_) => panic!("comptime_int should be concretized before codegen"),
        ResolvedType::ComptimeFloat(_) => panic!("comptime_float should be concretized before codegen"),
        ResolvedType::ComptimeList(_) => panic!("comptime_list should be concretized before codegen"),
        other => panic!("Unknown type kind: {}", other.kind()),
    }
}

// The slots of an enum in registers, after its i32 tag (reference 2.9). Each
// variant's payload is laid out as the struct of its fields would be
// (wasmTypes), and slot j holds the j-th wasm value of every variant whose
// list reaches j: its type is the one type those values have, else i64 where
// one of them is 64 bits, else i32 (i32s and f32s). So there are as many
// slots as the longest list, and a value is never moved to another slot.
pub fn enum_slots(e: &EnumRT) -> &[&'static str] {
    if let Some(known) = e.slots.get() {
        return known;
    }
    let lists: Vec<Vec<&'static str>> = e.variants.iter().map(variant_values).collect();
    let count = lists.iter().fold(0, |n, list| n.max(list.len()));
    let mut slots: Vec<&'static str> = Vec::new();
    for j in 0..count {
        let mut at: Vec<&'static str> = Vec::new();
        for list in lists.iter().filter(|list| list.len() > j) {
            if !at.contains(&list[j]) {
                at.push(list[j]);
            }
        }
        slots.push(if at.len() == 1 {
            at[0]
        } else if at.contains(&"i64") || at.contains(&"f64") {
            "i64"
        } else {
            "i32"
        });
    }
    e.slots.get_or_init(|| slots)
}

/// What `slot_conversion` gives: the instructions to wrap around a value
/// going into a slot and coming out of it, innermost first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotConversion {
    pub into: Vec<&'static str>,
    pub out: Vec<&'static str>,
}

// How a value of wasm type `from` goes into a slot of type `to`, and comes
// back out, bit for bit (reference 2.9): the instructions to wrap around it,
// innermost first. Empty where the two are one type.
/// Panics, as the TypeScript throws, where there is no such conversion.
pub fn slot_conversion(from: &str, to: &str) -> SlotConversion {
    if from == to {
        return SlotConversion { into: vec![], out: vec![] };
    }
    match (from, to) {
        ("i32", "i64") => SlotConversion { into: vec!["i64.extend_i32_u"], out: vec!["i32.wrap_i64"] },
        ("f64", "i64") => SlotConversion { into: vec!["i64.reinterpret_f64"], out: vec!["f64.reinterpret_i64"] },
        ("f32", "i32") => SlotConversion { into: vec!["i32.reinterpret_f32"], out: vec!["f32.reinterpret_i32"] },
        ("f32", "i64") => SlotConversion { into: vec!["i32.reinterpret_f32", "i64.extend_i32_u"], out: vec!["i32.wrap_i64", "f32.reinterpret_i32"] },
        _ => panic!("no slot conversion from {from} to {to}"),
    }
}

// The wasm values of a variant's payload, in order (its list), empty for a
// unit variant
pub fn variant_values(v: &EnumVariantRT) -> Vec<&'static str> {
    v.payload().iter().flat_map(|f| wasm_types(&f.ty)).collect()
}

// An enum in memory (reference 2.9): its tag, the smallest unsigned integer
// that counts its variants (1 byte for up to 256, 2 for up to 65536, else 4),
// then the payload of the variant it holds, its fields packed as a struct's,
// then padding up to the largest payload. None where a payload has no size.
#[derive(Clone, Debug)]
pub struct EnumLayout {
    /// u8, u16 or u32
    pub tag: Ty,
    /// 1, 2 or 4
    pub tag_bytes: u32,
    pub size: f64,
}

pub fn enum_layout(e: &EnumRT) -> Option<EnumLayout> {
    let tag_bytes = if e.variants.len() <= 256 {
        1
    } else if e.variants.len() <= 65536 {
        2
    } else {
        4
    };
    let mut largest: f64 = 0.0;
    for v in &e.variants {
        let mut size = 0.0;
        for f in v.payload() {
            size += byte_size(&f.ty)?;
        }
        largest = largest.max(size);
    }
    let tag = primitive(
        if tag_bytes == 1 {
            U8
        } else if tag_bytes == 2 {
            U16
        } else {
            U32
        },
        None,
    );
    Some(EnumLayout { tag, tag_bytes, size: tag_bytes as f64 + largest })
}

// A variant as it lies in memory: the struct (tag: uN, fields...) of that
// variant, which a store of the variant writes and a load of it reads. Its
// padding is not part of it.
pub fn variant_struct(e: &EnumRT, k: usize) -> Ty {
    let layout = enum_layout(e);
    let tag = layout.map(|l| l.tag).unwrap_or_else(|| primitive(U8, None));
    let mut fields = vec![field(None, tag)];
    fields.extend(e.variants[k].payload().iter().cloned());
    tuple(fields)
}

// Check if comptime int value fits in a given integer type, or is exact in a
// given float type
pub fn comptime_int_fits(value: &BigInt, target: &PrimitiveRT) -> bool {
    if let Some(mantissa) = mantissa_bits(target.name) {
        let limit = BigInt::one() << mantissa;
        return *value >= -&limit && *value <= limit;
    }
    let Some(bounds) = int_bounds(target.name) else { return false };
    if *value < bounds.0 || *value > bounds.1 {
        return false;
    }
    if let Some(max) = target.max {
        // value >= BigInt(max): a bound is a whole number
        if *value >= number_to_bigint(max) {
            return false;
        }
    }
    true
}

// BigInt(n) of a whole number n
fn number_to_bigint(n: f64) -> BigInt {
    num_traits::FromPrimitive::from_f64(n).unwrap_or_else(|| panic!("The number {} cannot be converted to a BigInt because it is not an integer", js_number(n)))
}

// Get byte size of any type (returns None for dynamically-sized types like slices)
pub fn byte_size(t: &Ty) -> Option<f64> {
    let u = unwrap(t);

    match &*u {
        ResolvedType::Primitive(p) => Some(primitive_name_byte_size(p.name) as f64),

        // Pointers are always 4 bytes in wasm32
        ResolvedType::Pointer(_) => Some(4.0),

        // Slices are fat pointers: ptr + len = 8 bytes in wasm32
        ResolvedType::Slice(_) => Some(8.0),

        ResolvedType::Array(a) => {
            // Only fixed arrays have known size
            let total = total_elements(&a.sizes)?;
            let elem_size = byte_size(&a.element)?;
            Some(total * elem_size)
        }

        ResolvedType::Tuple(tuple) => {
            let mut total = 0.0;
            for f in &tuple.fields {
                total += byte_size(&f.ty)?;
            }
            Some(total)
        }

        ResolvedType::Void => Some(0.0),

        ResolvedType::Enum(e) => enum_layout(e).map(|l| l.size),

        _ => None,
    }
}

// The length of the array a pointer points to, where that is known: what a
// pointer to an array adds to become a slice
pub fn array_length(ty: &Ty) -> Option<f64> {
    let t = unwrap(ty);
    let array = unwrap(&t.as_pointer()?.pointee);
    total_elements(&array.as_array()?.sizes)
}

// === Size of a type written out ===

// The most parts a type can have, written out in full: every name replaced by
// what it names, each field, element, pointer and number counted where it
// stands, and an array held by value counted once for each of its elements.
// Names let a type double at every level (type D2 = (a: D1, b: D1)), and an
// array held by value is that many values ([2][2][2]u8 is eight): what is
// done with a type written out (an instance key, the registers of a value)
// would then not fit in memory.
pub const MAX_TYPE_PARTS: f64 = 65536.0; // 1 << 16

/// JavaScript's Number.MAX_SAFE_INTEGER
pub const MAX_SAFE_INTEGER: f64 = 9007199254740991.0;

thread_local! {
    // How many times a forward reference was given its target: the one way a
    // type that is made changes, and so what a count kept of a type depends on
    static TARGETS_SET: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts of `type_parts` that hold whoever asks, kept from one call to the
/// next (`type_parts_known`): those of types that lead to no type that refers
/// to itself. The count of such a type is cut nowhere, so it is the same
/// counted from any type that holds it, and counted alone. It is kept for as
/// long as no forward reference is given a target, which is all that changes
/// what a type is made of.
#[derive(Default)]
pub struct PartsKnown {
    targets_set: u64,
    // Held in memory, and held by value
    known: [TyMap<f64>; 2],
}

// A type a type is made of where it stands: whether it is held by value
// there, and how many times it is (an element of an array held by value)
struct Part {
    t: Ty,
    by_value: bool,
    times: f64,
}

type Parts = smallvec::SmallVec<[Part; 4]>;

// How many parts a type has, written out in full, counted once for each place
// it stands. A type that refers to itself is cut where it comes round, as
// canonicalKey cuts it. `counted` holds what is known already, so a type that
// names the same type many times is counted in a time of its own size.
//
// `by_value`: the type is held by value, as a parameter, a result, a variable
// or a global is, and a field or an element of one. It is then laid out in
// registers, an array [N]T as N of T (typeToWasm): N times what T counts.
// What a pointer or a slice points to is in memory, written out once whatever
// its length, and the parameters and results of a function type are held by
// value wherever the function type is.
pub fn type_parts(root: &Ty, counted: Option<&mut TyMap<f64>>, by_value: bool) -> f64 {
    type_parts_known(root, counted, by_value, &mut PartsKnown::default())
}

/// `type_parts`, with the counts other calls left (see `PartsKnown`)
pub fn type_parts_known(root: &Ty, counted: Option<&mut TyMap<f64>>, by_value: bool, kept: &mut PartsKnown) -> f64 {
    let targets_set = TARGETS_SET.with(|n| n.get());
    if kept.targets_set != targets_set {
        *kept = PartsKnown { targets_set, known: [TyMap::new(), TyMap::new()] };
    }
    if let Some(n) = kept.known[if by_value { 1 } else { 0 }].get(root) {
        return *n;
    }
    // A walk with a stack of its own: a type can be deeper than the call stack,
    // through names that each add a level (type T0 = (n: ?*T1), ...).
    struct Frame {
        t: Ty,
        by_value: bool,
        parts: Parts,
        next: usize,
        n: f64,
        // Its count depends on where the walk came from: a part of it was cut
        // where it came round, or was counted so
        cut: bool,
    }
    let mut stack: Vec<Frame> = Vec::new();
    // What is known, and what is being counted, held by value and not
    let mut own = TyMap::new();
    let mut held_known = TyMap::new();
    let mut open = [TySet::new(), TySet::new()];
    let mode = |held: bool| if held { 1 } else { 0 };
    // The count of a type known already, or one cut where it comes round, or
    // None where it is to be counted from its parts (pushed)
    // The count, and whether it depends on where the walk came from. A type
    // whose count was kept leads to no type that refers to itself: it is not
    // being counted here, and what this walk would count of it is that count.
    fn enter(t: &Ty, held: bool, kept: &PartsKnown, known: &[&mut TyMap<f64>; 2], open: &mut [TySet; 2], stack: &mut Vec<Frame>) -> Option<(f64, bool)> {
        let mode = if held { 1 } else { 0 };
        if let Some(n) = kept.known[mode].get(t) {
            return Some((*n, false));
        }
        if let Some(n) = known[mode].get(t) {
            return Some((*n, true));
        }
        if open[mode].contains(t) {
            return Some((1.0, true));
        }
        open[mode].insert(t);
        let (parts, own) = parts_of(t, held);
        stack.push(Frame { t: t.clone(), by_value: held, parts, next: 0, n: own, cut: false });
        None
    }
    // A count past any limit stays a number: it is only ever compared
    let add = |a: f64, b: f64| (a + b).min(MAX_SAFE_INTEGER);
    // A type made of types whose counts are kept (a pointer to a declared
    // type, written once more) is their sum, as the walk below adds it up.
    if counted.is_none() {
        let (parts, own) = parts_of(root, by_value);
        let mut n = own;
        let all = parts.iter().all(|part| match kept.known[mode(part.by_value)].get(&part.t) {
            Some(known) => {
                n = add(n, (*known * part.times).min(MAX_SAFE_INTEGER));
                true
            }
            None => false,
        });
        if all {
            kept.known[mode(by_value)].insert(root, n);
            return n;
        }
    }
    let known: [&mut TyMap<f64>; 2] = [counted.unwrap_or(&mut own), &mut held_known];
    if let Some((first, _)) = enter(root, by_value, kept, &known, &mut open, &mut stack) {
        return first;
    }
    loop {
        let frame = stack.last_mut().expect("a frame");
        if frame.next < frame.parts.len() {
            let (part_t, part_by_value, times) = {
                let part = &frame.parts[frame.next];
                (part.t.clone(), part.by_value, part.times)
            };
            // Counted now, or when its frame is done (below)
            let Some((n, cut)) = enter(&part_t, part_by_value, kept, &known, &mut open, &mut stack) else { continue };
            let frame = stack.last_mut().expect("a frame");
            frame.n = add(frame.n, (n * times).min(MAX_SAFE_INTEGER));
            frame.cut |= cut;
            frame.next += 1;
            continue;
        }
        let frame = stack.pop().expect("a frame");
        open[mode(frame.by_value)].remove(&frame.t);
        known[mode(frame.by_value)].insert(&frame.t, frame.n);
        if !frame.cut {
            kept.known[mode(frame.by_value)].insert(&frame.t, frame.n);
        }
        let Some(parent) = stack.last_mut() else { return frame.n };
        let times = parent.parts[parent.next].times;
        parent.next += 1;
        parent.n = add(parent.n, (frame.n * times).min(MAX_SAFE_INTEGER));
        parent.cut |= frame.cut;
    }
}

// The types a type is made of where it stands, and what it counts for itself:
// a name or a resolved reference is the type it names, and counts nothing.
fn parts_of(t: &Ty, by_value: bool) -> (Parts, f64) {
    use smallvec::smallvec as vec;
    let at = |ty: &Ty| Part { t: ty.clone(), by_value, times: 1.0 };
    let held = |ty: &Ty, held: bool, times: f64| Part { t: ty.clone(), by_value: held, times };
    match &**t {
        ResolvedType::Named(n) => (vec![at(&n.ty)], 0.0),
        ResolvedType::ForwardRef(r) => match r.target() {
            Some(target) => (vec![at(&target)], 0.0),
            None => (vec![], 1.0),
        },
        ResolvedType::Pointer(p) => (vec![held(&p.pointee, false, 1.0)], 1.0),
        ResolvedType::Slice(s) => (vec![held(&s.element, false, 1.0)], 1.0),
        ResolvedType::Array(a) => {
            // Held by value, an array of one known length is its elements (none
            // still writes its element out once). Any other is held as a pointer.
            match a.value_length() {
                Some(length) if by_value => (vec![held(&a.element, true, length.max(1.0))], 1.0),
                _ => (vec![held(&a.element, false, 1.0)], 1.0),
            }
        }
        ResolvedType::ComptimeArray(a) => (vec![if by_value { held(&a.element, true, a.count.max(1.0)) } else { held(&a.element, false, 1.0) }], 1.0),
        ResolvedType::Tuple(tuple) => (tuple.fields.iter().map(|f| at(&f.ty)).collect(), 1.0),
        ResolvedType::Func(f) => (f.params.iter().chain(&f.returns).map(|f| held(&f.ty, true, 1.0)).collect(), 1.0),
        ResolvedType::ComptimeList(list) => (list.elements.iter().map(at).collect(), 1.0),
        // The enum counts 1, each variant 1, and each payload field what its
        // type counts, as a struct's field does.
        ResolvedType::Enum(e) => (e.variants.iter().flat_map(|v| v.payload()).map(|f| at(&f.ty)).collect(), 1.0 + e.variants.len() as f64),
        _ => (vec![], 1.0),
    }
}

// === Registers of a value ===

// What an engine takes of one wasm function (the limits of the WebAssembly JS
// API, which every engine shares): 1000 parameters, 1000 results, and as many
// results of a block (an if or a match that has a value); 50000 locals, its
// parameters among them; a body of 7654321 bytes.
pub const MAX_PARAM_REGISTERS: f64 = 1000.0;
pub const MAX_RESULT_REGISTERS: f64 = 1000.0;
pub const MAX_FUNCTION_REGISTERS: f64 = 50000.0;
// And of one wasm module: 1000000 globals, 100000 imports, 100000 exports.
pub const MAX_MODULE_GLOBALS: f64 = 1000000.0;
pub const MAX_MODULE_IMPORTS: f64 = 100000.0;
pub const MAX_MODULE_EXPORTS: f64 = 100000.0;

// How many wasm values a value of a type held by value is laid out in, as
// typeToWasm lays it out ([N]T is N times T, a slice two, a pointer one),
// counted without writing them out: [1073741824]u8 is a number, not a list.
// `memo` holds the counts known already. A count past any limit stays a
// number: it is only ever compared and added.
pub fn type_registers(t: &Ty, memo: Option<&mut TyMap<f64>>) -> f64 {
    let mut own = TyMap::new();
    type_registers_open(t, memo.unwrap_or(&mut own), &mut HashSet::default())
}

fn type_registers_open(t: &Ty, memo: &mut TyMap<f64>, open: &mut HashSet<TyId>) -> f64 {
    // A type that holds no other needs no table to be counted
    match &**t {
        ResolvedType::Primitive(p) => {
            let size = primitive_name_byte_size(p.name);
            return if size >= 16 { (size / 8) as f64 } else { 1.0 };
        }
        ResolvedType::Slice(_) => return 2.0,
        ResolvedType::Void => return 0.0,
        ResolvedType::Pointer(_) | ResolvedType::Func(_) | ResolvedType::Host(_) | ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_) => return 1.0,
        _ => {}
    }
    if let Some(known) = memo.get(t) {
        return *known;
    }
    // A type held by value cannot hold itself; one that does (an error said
    // elsewhere) is cut where it comes round.
    if !open.insert(ty_id(t)) {
        return 1.0;
    }
    let times = |n: f64, each: f64| (n * each).min(MAX_SAFE_INTEGER);
    let n = match &**t {
        ResolvedType::Named(n) => type_registers_open(&n.ty, memo, open),
        ResolvedType::ForwardRef(r) => match r.target() {
            Some(target) => type_registers_open(&target, memo, open),
            None => 1.0,
        },
        ResolvedType::Primitive(p) => {
            let size = primitive_name_byte_size(p.name);
            if size >= 16 {
                (size / 8) as f64
            } else {
                1.0
            }
        }
        ResolvedType::Slice(_) => 2.0,
        // A value array is its elements; any other is held as a pointer.
        ResolvedType::Array(a) => match a.value_length() {
            Some(length) => times(length, type_registers_open(&a.element, memo, open)),
            None => 1.0,
        },
        ResolvedType::ComptimeArray(a) => times(a.count, type_registers_open(&a.element, memo, open)),
        ResolvedType::Tuple(tuple) => tuple.fields.iter().fold(0.0, |sum, f| (sum + type_registers_open(&f.ty, memo, open)).min(MAX_SAFE_INTEGER)),
        ResolvedType::ComptimeList(list) => list.elements.iter().fold(0.0, |sum, e| (sum + type_registers_open(e, memo, open)).min(MAX_SAFE_INTEGER)),
        ResolvedType::Void => 0.0,
        // The tag, then the slots (enumSlots)
        ResolvedType::Enum(e) => 1.0 + enum_slots(e).len() as f64,
        // A pointer, a function (a table index), a number not yet given a type
        _ => 1.0,
    };
    open.remove(&ty_id(t));
    memo.insert(t, n);
    n
}

// Two types for one message, each as it is shown, and where the two would read
// alike but are not the same type (two modules' Canvas, one a host type and
// the other an i32 or another name for a host type), each with what it
// stands for: Canvas (i32) and Canvas (a host type).
pub fn shown_apart(a: &Ty, b: &Ty) -> (String, String) {
    let (sa, sb) = (type_to_string(a), type_to_string(b));
    if sa != sb || type_equals(a, b) {
        return (sa, sb);
    }
    let stands_for = |t: &Ty, shown: String| -> String {
        let u = unwrap(t);
        if u.as_host().is_some() {
            let own = type_to_string(&u);
            return if own == shown { format!("{shown} (a host type)") } else { format!("{shown} (host type {own})") };
        }
        let plain = match &*u {
            ResolvedType::Enum(e) => enum_text(e, TypeTextOpts::default()),
            _ => type_to_string(&u),
        };
        if plain == shown {
            shown
        } else {
            format!("{shown} ({plain})")
        }
    };
    (stands_for(a, sa), stands_for(b, sb))
}

// How many of the registers typeRegisters counts hold a host reference. A
// value too large for its registers is moved into memory, behind a pointer,
// but these cannot be: what is over the limit because of them is advised to
// hold fewer at once.
pub fn host_registers(t: &Ty) -> f64 {
    host_registers_open(t, &mut HashSet::default())
}

fn host_registers_open(t: &Ty, open: &mut HashSet<TyId>) -> f64 {
    // A type that holds no other is not on the way to itself
    match &**t {
        ResolvedType::Host(_) => return 1.0,
        ResolvedType::Named(_) | ResolvedType::ForwardRef(_) | ResolvedType::Array(_) | ResolvedType::ComptimeArray(_) | ResolvedType::Tuple(_) | ResolvedType::ComptimeList(_) => {}
        _ => return 0.0,
    }
    if !open.insert(ty_id(t)) {
        return 0.0;
    }
    let times = |n: f64, each: f64| (n * each).min(MAX_SAFE_INTEGER);
    let n = match &**t {
        ResolvedType::Host(_) => 1.0,
        ResolvedType::Named(n) => host_registers_open(&n.ty, open),
        ResolvedType::ForwardRef(r) => match r.target() {
            Some(target) => host_registers_open(&target, open),
            None => 0.0,
        },
        ResolvedType::Array(a) => match a.value_length() {
            Some(length) => times(length, host_registers_open(&a.element, open)),
            None => 0.0,
        },
        ResolvedType::ComptimeArray(a) => times(a.count, host_registers_open(&a.element, open)),
        ResolvedType::Tuple(tuple) => tuple.fields.iter().fold(0.0, |total, f| (total + host_registers_open(&f.ty, open)).min(MAX_SAFE_INTEGER)),
        ResolvedType::ComptimeList(list) => list.elements.iter().fold(0.0, |total, e| (total + host_registers_open(e, open)).min(MAX_SAFE_INTEGER)),
        _ => 0.0,
    };
    open.remove(&ty_id(t));
    n
}

// === Instance keys ===

// A string that is the same for two types exactly when they are the same type:
// aliases are unwrapped at every depth, so Pt and the struct it names give one
// key. It tells the instances of a generic apart and, through watSafe, names
// them. Only a concrete type has a key.
//
// `open` holds the aliases being written out and how deep in the type each was
// met. A type that refers to itself is cut where it comes round again, and the
// cut is written as that depth, not as the alias's name: a type that recurses
// through an alias of itself (Node holds a ?*Link, and Link = Node) is the same
// type whichever of its names it was reached by.
/// `Err` is the message of the error the TypeScript throws for a type that
/// is not concrete (`not a concrete type: comptime_int`).
pub fn canonical_key(t: &Ty) -> Result<String, String> {
    canonical_key_open(t, &[], 0)
}

fn canonical_key_open(t: &Ty, open: &[(Str, usize)], depth: usize) -> Result<String, String> {
    let inner = |ty: &Ty| canonical_key_open(ty, open, depth + 1);
    let fields = |fs: &[ResolvedField], names: bool| -> Result<String, String> {
        let parts: Result<Vec<String>, String> = fs
            .iter()
            .map(|f| match &f.name {
                Some(name) if names && !name.is_empty() => Ok(format!("{name}:{}", inner(&f.ty)?)),
                _ => inner(&f.ty),
            })
            .collect();
        Ok(parts?.join(","))
    };
    let back = |name: &Str| open.iter().find(|(o, _)| o == name).map(|(_, depth)| format!("@{depth}"));
    Ok(match &**t {
        ResolvedType::Named(n) => {
            if let Some(back) = back(&n.name) {
                return Ok(back);
            }
            let mut open = open.to_vec();
            open.push((n.name.clone(), depth));
            return canonical_key_open(&n.ty, &open, depth);
        }
        ResolvedType::ForwardRef(r) => {
            if let Some(back) = back(&r.name) {
                return Ok(back);
            }
            // A resolved forward reference is the type it names: its target is
            // that type under its name.
            return match r.target() {
                Some(target) => canonical_key_open(&target, open, depth),
                None => Ok(format!("@{}", r.name)),
            };
        }
        ResolvedType::Primitive(p) => match p.max {
            Some(max) => format!("{}#{}", p.name, js_number(max)),
            None => p.name.to_string(),
        },
        ResolvedType::Pointer(p) => {
            let opt = if p.optional { "?" } else { "" };
            let mutable = if p.mutable { "mut " } else { "" };
            if let Some(many) = p.pointee.as_array().filter(|a| a.sizes.is_none()) {
                return Ok(format!("{opt}[*]{mutable}{}", inner(&many.element)?));
            }
            format!("{opt}{}{mutable}{}", if p.boundary { "^" } else { "*" }, inner(&p.pointee)?)
        }
        ResolvedType::Slice(s) => format!("{}[]{}{}", if s.optional { "?" } else { "" }, if s.mutable { "mut " } else { "" }, inner(&s.element)?),
        // An array of unknown length is only ever what a many-pointer points to,
        // and is written with it above. By itself it must not read as one.
        ResolvedType::Array(a) => format!(
            "[{}]{}",
            match &a.sizes {
                None => "...".to_string(),
                Some(sizes) => sizes.iter().map(|s| s.text()).collect::<Vec<_>>().join("x"),
            },
            inner(&a.element)?
        ),
        ResolvedType::Tuple(tuple) => format!("({})", fields(&tuple.fields, true)?),
        ResolvedType::Void => "()".to_string(),
        // Nominal: its name is the type (id<Canvas>).
        ResolvedType::Host(h) => format!("{}{}", if h.optional { "?" } else { "" }, h.name),
        // The names of parameters and results are not part of a function's
        // type: (x: i32) -> i32 and (y: i32) -> i32 take the same functions.
        ResolvedType::Func(f) => format!("({})->({})", fields(&f.params, false)?, fields(&f.returns, false)?),
        // Its structure: the variants, their names and payloads, in order
        // (enum(Red,Rgb(r:u8,g:u8,b:u8))). Its name is not part of it.
        ResolvedType::Enum(e) => {
            let variants: Result<Vec<String>, String> = e
                .variants
                .iter()
                .map(|v| match &v.fields {
                    None => Ok(v.name.to_string()),
                    Some(fs) => Ok(format!("{}({})", v.name, fields(fs, true)?)),
                })
                .collect();
            format!("enum({})", variants?.join(","))
        }
        other => return Err(format!("not a concrete type: {}", other.kind())),
    })
}

// A canonicalKey made legal inside a WAT identifier. Distinct keys stay
// distinct: a replacement is a character canonicalKey does not produce where
// the replaced one stands, and the two brackets, which share one, never nest,
// so the first of each pair is the opening one.
pub fn wat_safe(key: &str) -> String {
    key.replace("->", "=>")
        .chars()
        .map(|c| match c {
            ' ' => '.',
            '(' => '<',
            ')' => '>',
            ',' => '|',
            '[' | ']' => '\'',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! `types.test.ts`
    use super::*;
    use crate::hash::HashSet;

    fn prim(name: &str) -> Ty {
        primitive(PrimitiveName::from_name(name).unwrap(), None)
    }
    fn ptr(pointee: Ty) -> Ty {
        pointer(pointee, false, false, false)
    }
    fn sl(element: Ty) -> Ty {
        slice(element, false, false)
    }
    fn sizes(ns: &[u32]) -> Option<Vec<ArraySize>> {
        Some(ns.iter().map(|n| ArraySize::Fixed(*n as f64)).collect())
    }
    fn anon(types: &[&Ty]) -> Vec<ResolvedField> {
        types.iter().map(|t| field(None, (*t).clone())).collect()
    }
    fn body_of(named: &Ty) -> Ty {
        named.as_named().unwrap().ty.clone()
    }

    // === type constructors ===

    #[test]
    fn primitive_creates_primitive_type() {
        let ty = prim("i32");
        assert_eq!(ty.kind(), "primitive");
        assert_eq!(ty.as_primitive().unwrap().name, I32);
    }

    #[test]
    fn pointer_creates_pointer_type() {
        let ty = ptr(prim("i32"));
        assert_eq!(ty.kind(), "pointer");
        assert_eq!(ty.as_pointer().unwrap().pointee.kind(), "primitive");
    }

    #[test]
    fn slice_creates_slice_type() {
        let ty = sl(prim("u8"));
        assert_eq!(ty.kind(), "slice");
        assert_eq!(ty.as_slice().unwrap().element.kind(), "primitive");
    }

    #[test]
    fn array_creates_array_type() {
        let ty = array(prim("u8"), sizes(&[10]));
        assert_eq!(ty.kind(), "array");
        assert_eq!(ty.as_array().unwrap().sizes, sizes(&[10]));
        assert_eq!(ty.as_array().unwrap().element.kind(), "primitive");
    }

    #[test]
    fn tuple_creates_tuple_type() {
        let ty = tuple(vec![field(Some("x"), prim("i32")), field(Some("y"), prim("i32"))]);
        assert_eq!(ty.kind(), "tuple");
        assert_eq!(ty.as_tuple().unwrap().fields.len(), 2);
    }

    #[test]
    fn named_creates_named_type() {
        let ty = named("Point", tuple(vec![field(Some("x"), prim("i32"))]));
        assert_eq!(ty.kind(), "named");
        assert_eq!(&*ty.as_named().unwrap().name, "Point");
    }

    #[test]
    fn comptime_int_creates_comptime_int_type() {
        let ty = comptime_int(BigInt::from(42), false);
        assert_eq!(ty.kind(), "comptime_int");
        assert_eq!(ty.as_comptime_int().unwrap().value, BigInt::from(42));
    }

    #[test]
    fn comptime_float_creates_comptime_float_type() {
        let ty = comptime_float(3.14);
        assert_eq!(ty.kind(), "comptime_float");
        assert_eq!(ty.as_comptime_float().unwrap().value, 3.14);
    }

    #[test]
    fn void_is_void_type_and_one_object() {
        assert_eq!(void().kind(), "void");
        assert!(Rc::ptr_eq(&void(), &void()));
    }

    #[test]
    fn flags_are_taken_as_bools_and_as_options() {
        let p = pointer(prim("u8"), None::<bool>, Some(true), true);
        let p = p.as_pointer().unwrap();
        assert!(!p.boundary && p.mutable && p.optional);
    }

    // === typeToString ===

    #[test]
    fn formats_primitive_types() {
        assert_eq!(type_to_string(&prim("i32")), "i32");
        assert_eq!(type_to_string(&prim("f64")), "f64");
    }

    #[test]
    fn formats_pointer_types() {
        assert_eq!(type_to_string(&ptr(prim("i32"))), "*i32");
    }

    #[test]
    fn formats_tuple_types() {
        let ty = tuple(vec![field(Some("x"), prim("i32")), field(Some("y"), prim("i32"))]);
        assert!(type_to_string(&ty).contains('x'));
        assert!(type_to_string(&ty).contains('y'));
    }

    // === typeAssignable ===

    #[test]
    fn same_primitive_types_are_assignable() {
        assert!(type_assignable(&prim("i32"), &prim("i32")));
    }

    #[test]
    fn different_primitive_types_are_not_assignable() {
        assert!(!type_assignable(&prim("i32"), &prim("i64")));
    }

    #[test]
    fn pointers_to_the_same_named_type_are_assignable() {
        let slot = || named("Slot", tuple(vec![field(Some("a"), prim("u32")), field(Some("b"), prim("u32"))]));
        // [*]mut Slot, *Slot, and a pointer to the alias's underlying tuple.
        assert!(type_assignable(&pointer(array(slot(), None), false, true, false), &pointer(array(slot(), None), false, true, false)));
        assert!(type_assignable(&ptr(slot()), &ptr(slot())));
        assert!(type_assignable(&ptr(slot()), &ptr(body_of(&slot()))));
        assert!(type_assignable(&ptr(body_of(&slot())), &ptr(slot())));
        assert!(!type_assignable(&ptr(slot()), &ptr(prim("u32"))));
    }

    // === type predicates ===

    #[test]
    fn is_signed_detects_signed_types() {
        assert!(is_signed(&prim("i32")));
        assert!(!is_signed(&prim("u32")));
    }

    #[test]
    fn is_unsigned_detects_unsigned_types() {
        assert!(is_unsigned(&prim("u32")));
        assert!(!is_unsigned(&prim("i32")));
    }

    #[test]
    fn is_integer_detects_integer_types() {
        assert!(is_integer(&prim("i32")));
        assert!(is_integer(&prim("u32")));
        assert!(!is_integer(&prim("f32")));
    }

    #[test]
    fn is_float_detects_float_types() {
        assert!(is_float(&prim("f32")));
        assert!(is_float(&prim("f64")));
        assert!(!is_float(&prim("i32")));
    }

    #[test]
    fn is_numeric_detects_numeric_types() {
        assert!(is_numeric(&prim("i32")));
        assert!(is_numeric(&prim("f64")));
        assert!(!is_numeric(&prim("bool")));
    }

    // === instance keys ===

    struct Keys {
        u32: Ty,
        u8: Ty,
        f64: Ty,
        bool: Ty,
        pt: Ty,
        node: Ty,
        distinct: Vec<Ty>,
    }

    fn keys() -> Keys {
        let u32 = prim("u32");
        let u8 = prim("u8");
        let f64 = prim("f64");
        let bool = prim("bool");
        let pt = tuple(vec![field(Some("x"), f64.clone()), field(Some("y"), f64.clone())]);
        // A type that refers to itself, as the checker leaves it: the alias wraps a
        // struct that still holds the forward reference.
        let node = named("Node", tuple(vec![field(Some("next"), pointer(forward_ref("Node"), false, false, true)), field(Some("value"), u32.clone())]));
        let p = |t: &Ty| ptr(t.clone());
        let fn_u32 = || func(anon(&[&u32]), anon(&[&u32]));

        // Types that are all different from each other.
        let distinct = vec![
            u32.clone(),
            u8.clone(),
            primitive(U8, Some(16.0)),
            bool.clone(),
            f64.clone(),
            prim("u128"),
            p(&u32),
            pointer(u32.clone(), false, true, false),
            pointer(u32.clone(), false, false, true),
            pointer(u32.clone(), true, false, false),
            many_pointer(u32.clone(), false),
            many_pointer(u32.clone(), true),
            p(&p(&u32)),
            p(&many_pointer(u32.clone(), false)),
            sl(u32.clone()),
            slice(u32.clone(), true, false),
            slice(u32.clone(), false, true),
            sl(sl(u32.clone())),
            array(u8.clone(), sizes(&[4])),
            array(u8.clone(), sizes(&[4, 3])),
            array(array(u8.clone(), sizes(&[3])), sizes(&[4])),
            p(&array(u8.clone(), sizes(&[4]))),
            p(&array(u8.clone(), Some(vec![ArraySize::Null]))),
            p(&array(u8.clone(), Some(vec![ArraySize::Prefix]))),
            pt.clone(),
            tuple(anon(&[&f64, &f64])),
            tuple(vec![field(Some("y"), f64.clone()), field(Some("x"), f64.clone())]),
            tuple(anon(&[&f64])),
            tuple(anon(&[&tuple(anon(&[&f64, &f64]))])),
            tuple(vec![field(Some("used"), bool.clone()), field(Some("hash"), u32.clone()), field(Some("key"), sl(u32.clone()))]),
            func(anon(&[&u32, &u32]), anon(&[&bool])),
            func(vec![field(Some("a"), u32.clone())], vec![]),
            func(vec![], vec![field(Some("q"), u32.clone()), field(Some("r"), u32.clone())]),
            func(vec![], anon(&[&tuple(vec![field(Some("q"), u32.clone()), field(Some("r"), u32.clone())])])),
            func(vec![field(Some("f"), fn_u32())], anon(&[&u32])),
            func(anon(&[&u32]), anon(&[&fn_u32()])),
            node.clone(),
            // What a many-pointer points to, by itself: not a many-pointer
            array(u32.clone(), None),
            // The same fields as Node, written out once more around it
            tuple(vec![field(Some("next"), pointer(node.clone(), false, false, true)), field(Some("value"), u32.clone())]),
        ];
        Keys { u32, u8, f64, bool, pt, node, distinct }
    }

    fn key(t: &Ty) -> String {
        canonical_key(t).unwrap()
    }

    #[test]
    fn different_types_have_different_keys_also_once_they_are_names() {
        let k = keys();
        assert_eq!(k.distinct.len(), 39);
        assert_eq!(k.distinct.iter().map(key).collect::<HashSet<_>>().len(), k.distinct.len());
        assert_eq!(k.distinct.iter().map(|t| wat_safe(&key(t))).collect::<HashSet<_>>().len(), k.distinct.len());
    }

    #[test]
    fn an_alias_and_the_type_it_names_have_one_key_at_any_depth() {
        let k = keys();
        let same = [
            (named("Pt", k.pt.clone()), k.pt.clone()),
            (pointer(named("Pt", k.pt.clone()), false, true, false), pointer(k.pt.clone(), false, true, false)),
            (named("Meters", k.f64.clone()), named("Feet", k.f64.clone())),
            (sl(named("Byte", k.u8.clone())), sl(k.u8.clone())),
            (tuple(vec![field(Some("at"), named("Pt", k.pt.clone()))]), tuple(vec![field(Some("at"), k.pt.clone())])),
        ];
        for (a, b) in &same {
            assert!(type_equals(a, b));
            assert_eq!(key(a), key(b));
        }
        assert_eq!(key(&named("Pt", k.pt.clone())), "(x:f64,y:f64)");
    }

    #[test]
    fn keys_read_as_the_types_are_written() {
        let k = keys();
        assert_eq!(key(&void()), "()");
        assert_eq!(key(&tuple(vec![])), "()");
        assert_eq!(key(&primitive(U8, Some(16.0))), "u8#16");
        assert_eq!(key(&many_pointer(k.u8.clone(), true)), "[*]mut u8");
        assert_eq!(key(&pointer(array(k.u8.clone(), sizes(&[4])), false, false, true)), "?*[4]u8");
        assert_eq!(key(&func(anon(&[&k.u32, &k.u32]), anon(&[&k.bool]))), "(u32,u32)->(bool)");
        assert_eq!(key(&k.node), "(next:?*@0,value:u32)");
        assert_eq!(key(&sl(k.node.clone())), "[](next:?*@1,value:u32)");
    }

    #[test]
    fn a_type_that_recurses_through_an_alias_of_itself_has_one_key_whichever_name_it_is_reached_by() {
        // type Node = (next: ?*Link, v: i32) and type Link = Node, as the checker
        // leaves them: each alias wraps what the other was when it was resolved.
        let body = |link: Ty| tuple(vec![field(Some("next"), pointer(link, false, false, true)), field(Some("v"), prim("i32"))]);
        let node0 = body(forward_ref("Link"));
        let link = named("Link", named("Node", node0));
        let node = named("Node", body(link.clone()));
        assert_eq!(key(&node), "(next:?*@0,v:i32)");
        assert_eq!(key(&link), key(&node));
        assert_eq!(key(&ptr(link.clone())), key(&ptr(node.clone())));
        // Two types that refer to each other are told apart by where they start.
        let a = named("A", tuple(vec![field(Some("b"), ptr(named("B", tuple(vec![field(Some("a"), ptr(forward_ref("A")))]))))]));
        let b = named("B", tuple(vec![field(Some("a"), ptr(named("A", tuple(vec![field(Some("b"), ptr(forward_ref("B")))]))))]));
        assert_eq!(key(&a), "(b:*(a:*@0))");
        assert_eq!(key(&b), "(a:*(b:*@0))");
    }

    #[test]
    fn the_names_of_a_function_types_parameters_and_results_are_not_part_of_it() {
        let i32 = prim("i32");
        let k = key(&func(anon(&[&i32]), anon(&[&i32])));
        assert_eq!(key(&func(vec![field(Some("x"), i32.clone())], anon(&[&i32]))), k);
        assert_eq!(key(&func(vec![field(Some("y"), i32.clone())], vec![field(Some("r"), i32.clone())])), k);
        // A struct's field names are.
        assert_ne!(key(&tuple(vec![field(Some("x"), i32.clone())])), key(&tuple(anon(&[&i32]))));
    }

    #[test]
    fn a_type_that_is_not_concrete_has_no_key() {
        let fails = |t: Ty| canonical_key(&t).unwrap_err().contains("not a concrete type");
        assert!(fails(comptime_int(BigInt::from(1), false)));
        assert!(fails(comptime_float(1.5)));
        assert!(fails(comptime_list(vec![comptime_int(BigInt::from(1), false)])));
        assert!(fails(sl(comptime_array_literal(prim("u8"), 3.0))));
    }

    #[test]
    fn wat_safe_keeps_what_is_legal_in_a_wat_name_and_replaces_the_rest() {
        assert_eq!(wat_safe("(q:i32,r:i32)"), "<q:i32|r:i32>");
        assert_eq!(wat_safe("[]u8"), "''u8");
        assert_eq!(wat_safe("*mut [4]u8"), "*mut.'4'u8");
        assert_eq!(wat_safe("(u32,u32)->(bool)"), "<u32|u32>=><bool>");
    }

    // ('wabt accepts every key as part of a function name' needs wabt: the
    // keys are compared with TypeScript's in tests/types_fixture.rs.)

    // === memory layout ===

    fn spot() -> Ty {
        tuple(vec![field(Some("c"), prim("i32")), field(Some("di"), prim("i32")), field(Some("room"), prim("i32"))])
    }
    fn lane() -> Ty {
        tuple(vec![field(Some("cells"), sl(prim("i32"))), field(Some("free"), prim("i32"))])
    }
    fn layout(t: &Ty) -> Option<Vec<String>> {
        memory_parts(t).map(|parts| parts.iter().map(|p| format!("{}:{}", js_number(p.offset), type_to_string(&p.ty))).collect())
    }
    fn strs(list: &[&str]) -> Option<Vec<String>> {
        Some(list.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn a_struct_is_its_fields_in_order_packed() {
        assert_eq!(layout(&spot()), strs(&["0:i32", "4:i32", "8:i32"]));
        let mixed = tuple(vec![field(Some("a"), prim("u8")), field(Some("b"), prim("i16")), field(Some("c"), prim("u64")), field(Some("d"), prim("f32"))]);
        assert_eq!(layout(&mixed), strs(&["0:u8", "1:i16", "3:u64", "11:f32"]));
        assert_eq!(byte_size(&mixed), Some(15.0));
    }

    #[test]
    fn a_slice_is_its_pointer_and_its_length() {
        assert_eq!(layout(&sl(prim("u8"))), strs(&["0:[*]u8", "4:u32"]));
        assert_eq!(layout(&slice(prim("u8"), true, false)), strs(&["0:[*]mut u8", "4:u32"]));
    }

    #[test]
    fn nested_structs_slices_and_fixed_arrays_flatten_in_order() {
        let option = tuple(vec![field(Some("d"), prim("i32")), field(Some("lane"), lane())]);
        assert_eq!(layout(&option), strs(&["0:i32", "4:[*]i32", "8:u32", "12:i32"]));
        let row = tuple(vec![field(Some("tag"), prim("u8")), field(Some("v"), array(prim("i32"), sizes(&[3])))]);
        assert_eq!(layout(&row), strs(&["0:u8", "1:i32", "5:i32", "9:i32"]));
        assert_eq!(layout(&array(spot(), sizes(&[2]))), strs(&["0:i32", "4:i32", "8:i32", "12:i32", "16:i32", "20:i32"]));
    }

    #[test]
    fn a_wide_integer_is_64_bit_limbs_low_first() {
        assert_eq!(layout(&tuple(vec![field(None, prim("u8")), field(None, prim("u128"))])), strs(&["0:u8", "1:u64", "9:u64"]));
    }

    #[test]
    fn a_scalar_is_one_part_and_a_type_without_a_size_has_none() {
        assert_eq!(layout(&prim("f64")), strs(&["0:f64"]));
        assert_eq!(layout(&ptr(prim("u8"))), strs(&["0:*u8"]));
        assert_eq!(layout(&void()), strs(&[]));
        assert!(memory_parts(&array(prim("u8"), None)).is_none());
    }

    #[test]
    fn the_parts_agree_with_the_sizes_and_field_offsets() {
        let option = tuple(vec![field(Some("d"), prim("i32")), field(Some("lane"), lane())]);
        assert_eq!(field_byte_offset(&option, FieldKey::Name("lane")), Some(4.0));
        assert_eq!(field_byte_offset(&lane(), FieldKey::Name("free")), Some(8.0));
        assert_eq!(byte_size(&option), Some(16.0));
    }

    #[test]
    fn a_field_is_found_by_position_as_well_as_by_name() {
        let pair = tuple(vec![field(None, prim("u8")), field(None, prim("u64"))]);
        assert_eq!(field_byte_offset(&pair, FieldKey::Index(0)), Some(0.0));
        assert_eq!(field_byte_offset(&pair, FieldKey::Index(1)), Some(1.0));
        assert_eq!(field_byte_offset(&pair, FieldKey::Index(2)), None);
        assert_eq!(field_byte_offset(&spot(), FieldKey::Index(2)), Some(8.0));
        assert_eq!(field_byte_offset(&spot(), FieldKey::Name("room")), Some(8.0));
    }

    // === identity ===

    #[test]
    fn what_is_given_back_unchanged_is_the_same_object() {
        let u8 = prim("u8");
        assert!(Rc::ptr_eq(&unwrap(&u8), &u8));
        assert!(Rc::ptr_eq(&optional_of(&u8), &u8));
        assert!(Rc::ptr_eq(&unwrap_optional(&u8), &u8));
        let alias = named("Byte", u8.clone());
        assert!(Rc::ptr_eq(&unwrap(&alias), &u8));
        let reference = forward_ref("Byte");
        assert!(Rc::ptr_eq(&unwrap(&reference), &reference));
        reference.as_forward_ref().unwrap().set_target(alias.clone());
        assert!(Rc::ptr_eq(&unwrap(&reference), &u8));
        assert!(Rc::ptr_eq(&unwrap_to_cut(&named("R", reference.clone())), &reference));
    }

    #[test]
    fn tables_are_keyed_by_identity() {
        let (a, b) = (prim("u8"), prim("u8"));
        let mut map = TyMap::new();
        map.insert(&a, 1);
        assert_eq!(map.get(&a), Some(&1));
        assert_eq!(map.get(&b), None);
        let mut set = TySet::new();
        assert!(set.insert(&a));
        assert!(!set.insert(&a));
        assert!(set.contains(&a) && !set.contains(&b));
        assert!(set.remove(&a) && set.is_empty());
    }
}
