// Resolved types for type inference
// These are semantic types with no source spans and all TypeRefs resolved

import { type Amount, amountOf, fixedAmount, leastMore, mayMeet } from './amounts'

// Primitive type names
export type PrimitiveName =
  | 'i8'
  | 'i16'
  | 'i32'
  | 'i64'
  | 'u8'
  | 'u16'
  | 'u32'
  | 'u64'
  | 'u128'
  | 'u256'
  | 'u512'
  | 'f32'
  | 'f64'
  | 'bool'

// Type classification constants
const SIGNED: readonly PrimitiveName[] = ['i8', 'i16', 'i32', 'i64']
const UNSIGNED: readonly PrimitiveName[] = ['u8', 'u16', 'u32', 'u64', 'u128', 'u256', 'u512']
const INTEGER: readonly PrimitiveName[] = [...SIGNED, ...UNSIGNED]
const FLOAT: readonly PrimitiveName[] = ['f32', 'f64']

export const PRIMITIVE_NAMES: ReadonlySet<string> = new Set<PrimitiveName>([...INTEGER, ...FLOAT, 'bool'])

// Integer bounds for comptime int checking
const INT_BOUNDS: Record<string, [bigint, bigint]> = {
  i8: [-128n, 127n],
  u8: [0n, 255n],
  i16: [-32768n, 32767n],
  u16: [0n, 65535n],
  i32: [-2147483648n, 2147483647n],
  u32: [0n, 4294967295n],
  i64: [-9223372036854775808n, 9223372036854775807n],
  u64: [0n, 18446744073709551615n],
  u128: [0n, 2n ** 128n - 1n],
  u256: [0n, 2n ** 256n - 1n],
  u512: [0n, 2n ** 512n - 1n],
}

// The least and the greatest value of an integer type, or null for another.
export function integerBounds(t: ResolvedType): { min: bigint; max: bigint } | null {
  const bounds = t.kind === 'primitive' ? INT_BOUNDS[t.name] : undefined
  return bounds ? { min: bounds[0], max: bounds[1] } : null
}

// Resolved type variants
export type ResolvedType =
  | PrimitiveRT
  | PointerRT
  | SliceRT
  | ArrayRT
  | TupleRT
  | FuncRT
  | VoidRT
  | ComptimeIntRT
  | ComptimeFloatRT
  | NamedRT
  | ForwardRefRT
  | EnumRT
  | ParamRT

// A type parameter in the body of a generic, where the body is checked once
// for every type it could be given (reference 8.3): a type of its own,
// opaque but for what its class allows. Two are one type when they are one
// parameter of one generic.
export interface ParamRT {
  kind: 'param'
  name: string
  // The class as declared, null for `type`; what it includes is classClosure's
  class: TypeClass | null
  // The generic it is a parameter of
  of: unknown
}

// The classes a type parameter can be of (reference 8.3)
export type TypeClass = 'eq' | 'ord' | 'int' | 'float'

// Both arithmetic classes include ord, which includes eq.
const CLASS_INCLUDES: Record<TypeClass, readonly TypeClass[]> = {
  int: ['ord'],
  float: ['ord'],
  ord: ['eq'],
  eq: [],
}

// A class, with every class it includes; none for `type`
export function classClosure(c: TypeClass | null): Set<TypeClass> {
  const all = new Set<TypeClass>()
  const add = (c: TypeClass) => {
    if (all.has(c)) return
    all.add(c)
    for (const d of CLASS_INCLUDES[c]) add(d)
  }
  if (c) add(c)
  return all
}

// The one class of these that includes all the others, null where there is
// none (int and float): the class a type of all of them is declared with.
// The classes nest, so it is the only class such a type can name.
export function including(classes: Iterable<TypeClass | null>): TypeClass | null {
  const list = [...new Set([...classes].filter((c): c is TypeClass => c !== null))]
  return list.find((c) => list.every((d) => classClosure(c).has(d))) ?? null
}

// The number types a type parameter of this class may be, or null where its
// class says nothing of numbers (it may be a pointer, a bool): what a
// constant written for it must be a value of, each of them. The wide
// integers lack / and %, so they are outside int.
export function classNumbers(c: TypeClass | null): PrimitiveRT[] | null {
  const names = c === 'int' ? CLASS_INTEGERS : c === 'float' ? FLOAT : null
  return names && names.map((name) => primitive(name))
}
const CLASS_INTEGERS: PrimitiveName[] = INTEGER.filter((n) => !['u128', 'u256', 'u512'].includes(n))

// Whether a type is of a class, by what the operators of the class do with
// two values of it (reference 8.3). A type parameter is of the class it is
// declared with and those it includes.
export function inClass(type: ResolvedType, c: TypeClass): boolean {
  const t = unwrap(type)
  if (t.kind === 'param') return classClosure(t.class).has(c)
  // A brand compares as what it is of, and has no arithmetic: it is in eq
  // and ord where its type is, and in no other class (reference 2.13)
  if (opaqueBrand(type)) return (c === 'eq' || c === 'ord') && inClass(brandBase(type), c)
  switch (c) {
    case 'int':
      // (a u8#n may be a u8#256, which is a u8)
      return t.kind === 'primitive' && (t.max === undefined || granted.level > 0) && CLASS_INTEGERS.includes(t.name)
    case 'float':
      return isFloat(t)
    case 'ord':
      // The numbers, ranged and wide integers too, and many-pointers
      if (t.kind === 'primitive') return t.name !== 'bool'
      return t.kind === 'pointer' && !t.optional && t.pointee.kind === 'array' && t.pointee.sizes === null
    case 'eq':
      // ...and bools, pointers, slices, and an enum whose every variant is a
      // unit variant
      if (t.kind === 'primitive' || t.kind === 'pointer' || t.kind === 'slice') return true
      return t.kind === 'enum' && t.variants.every((v) => v.fields === null)
  }
}

// Primitive types: i32, u8, f64, bool, etc.
// For unsigned integers, max is an optional upper bound (exclusive): u8#16 means [0, 16)
export interface PrimitiveRT {
  kind: 'primitive'
  name: PrimitiveName
  max?: bigint
}

// Pointer type: *T or *mut T
export interface PointerRT {
  kind: 'pointer'
  pointee: ResolvedType
  mutable?: boolean  // true for *mut T, false/undefined for *T (const)
  optional?: boolean // true for ?*T: one word, address 0 is none (reference 2.5)
  maybeSlice?: boolean // a *[n]T that is a []T for some numbers (`granted` only)
}

// Slice type: []T or []mut T (fat pointer - contains pointer + length)
export interface SliceRT {
  kind: 'slice'
  element: ResolvedType
  mutable?: boolean  // true for []mut T, false/undefined for []T (const)
  optional?: boolean // true for ?[]T: none where its address is 0
}

// Array size specifier - can be a number or a framing marker
// Numbers are compile-time known sizes, strings are framing:
// - "_" = inferred at compile-time
// - "!" = terminated: ends at its first zero element (*[!]T)
export type ArraySize = number | '_' | '!'

// Array type: [N]T, [_]T, [!]T. An array of arrays, [N][M]T, is nested: its
// element is an array.
// This is a value type (not a pointer). Use *[N]T (PointerRT wrapping ArrayRT) for pointer-to-array.
// sizes=null means unbounded/unknown count (many-pointer [*]T)
export interface ArrayRT {
  kind: 'array'
  element: ResolvedType
  // Its one length or framing, or null for an unknown count (what a
  // many-pointer, [*]T, points to)
  sizes: [ArraySize] | null
}

// Tuple/struct type: (T, T) or (x: T, y: T)
export interface TupleRT {
  kind: 'tuple'
  fields: ResolvedField[]
  // `type T = extern (...)`: laid out in memory as wasm32's C lays out a
  // struct, each field aligned (structLayout). In registers it is a struct
  // like any other.
  extern?: true
}

// Function type
export interface FuncRT {
  kind: 'func'
  params: ResolvedField[]
  returns: ResolvedField[]
}

// Void/unit type: ()
export interface VoidRT {
  kind: 'void'
}

// A literal type is a set of one kind. The empty set is the element of [].
export type LiteralValue = bigint | number
export type LiteralType = ComptimeIntRT | ComptimeFloatRT
export interface ComptimeIntRT {
  kind: 'comptime_int'
  values: bigint[]
}
export interface ComptimeFloatRT {
  kind: 'comptime_float'
  values: number[]
  // Decimal leaves can have equal f64 values and different f32 roundings.
  f32: number[]
}

// Named type - wraps a type alias, preserving the name
// For display purposes: shows the name instead of the underlying type
export interface NamedRT {
  kind: 'named'
  name: string // The alias name (e.g., "Point", "Index")
  type: ResolvedType // The underlying resolved type
  // An application of a generic type given functions, Set(K, hash, eq): the
  // functions, which make it a type of its own. Two applications that are
  // given other functions are two types, however alike their bodies are.
  brand?: Brand
}

// The functions an application of a generic type was given, in the order of
// its parameters: `key` names each program-wide (its module and its name
// there); `funcs` are the functions, each with the parameter it is given for.
//
// Or a brand, `type RopeId = brand u32` (reference 2.13), `opaque`: its key
// is its declaration's (its module and its name, and an application's
// arguments), and a value of it is of no other type, and of it only from
// itself, an untyped constant and `as` (brandsApart). A table, `[RopeId]T`,
// is a brand too, of the slice or array it is, that `claims` the brand
// that indexes it.
export interface Brand {
  key: string
  funcs: readonly BrandFunc[]
  opaque?: true
  claims?: ResolvedType
  // What an opaque brand is of, as declared (Slot's u32#8): a range found
  // under it later (a narrowed RopeId's u32#9) is dropped back to this
  of?: ResolvedType
  // The file of the module that declares a declared brand, for messages:
  // its key is that file and the brand's name there
  home?: string
}
export interface BrandFunc {
  param: string
  shown: string
  type: FuncRT
  origin: unknown
}

// The brand of a type, through the names it is known by
export function brandOf(t: ResolvedType): Brand | undefined {
  for (let seen = 0; seen < 64; seen++) {
    if (t.kind === 'named') {
      if (t.brand) return t.brand
      t = t.type
    } else if (t.kind === 'forward_ref' && t.target) t = t.target
    else return undefined
  }
  return undefined
}

// A brand (Brand.opaque) a type is, through its names
export function opaqueBrand(t: ResolvedType): Brand | undefined {
  const brand = brandOf(t)
  return brand?.opaque ? brand : undefined
}

// Whether a value of a type is, or has as a field or an element, a brand
export function holdsOpaqueBrand(t: ResolvedType, seen = new Set<ResolvedType>()): boolean {
  if (seen.has(t)) return false
  seen.add(t)
  if (opaqueBrand(t)) return true
  const u = unwrap(t)
  if (u.kind === 'tuple') return u.fields.some((f) => holdsOpaqueBrand(f.type, seen))
  return u.kind === 'array' && isValueArray(u) && holdsOpaqueBrand(u.element, seen)
}

// The table a type is, and the brand it claims ([RopeId]Rope)
export function claimedIndex(t: ResolvedType): ResolvedType | undefined {
  return opaqueBrand(t)?.claims
}

// The type a brand is of, under its name: u32 for RopeId. A type that is no
// brand is itself.
export function brandBase(t: ResolvedType): ResolvedType {
  for (let seen = 0; seen < 64; seen++) {
    if (t.kind === 'named') {
      if (t.brand?.opaque) return t.type
      t = t.type
    } else if (t.kind === 'forward_ref' && t.target) t = t.target
    else return t
  }
  return t
}

// Two types that are both given functions, and other ones; a brand and any
// type that is not that brand
function brandsApart(a: ResolvedType, b: ResolvedType): boolean {
  const named = (t: ResolvedType) => t.kind === 'named' || t.kind === 'forward_ref'
  if (!named(a) && !named(b)) return false
  const x = brandOf(a)
  const y = brandOf(b)
  if (x?.opaque || y?.opaque) return x?.key !== y?.key
  return !!x && !!y && x.key !== y.key
}

// An enum, a tagged union: a value is one of its variants, each with its
// payload, a field list as a struct's, or none (a unit variant). A variant's
// tag is its place in the list, from 0. Its identity is structural, as a
// struct's is: two enums are one type when their variants are alike, name by
// name, in order, with the same payloads (typeEquals). Its name is a NamedRT
// around it, as a struct's is.
export interface EnumRT {
  kind: 'enum'
  variants: EnumVariantRT[]
  // The name it is declared with, for messages only: it is not part of the
  // type (two enums alike in their variants are one type, whatever they are
  // called), and a type that names it shows its own name (NamedRT).
  name?: string
}

export interface EnumVariantRT {
  name: string
  // null for a unit variant
  fields: ResolvedField[] | null
  // Where the variant's name is written, as a field's (FieldPlace)
  at?: FieldPlace
}

// Forward reference - a type named before it is resolved: one declared further
// down, or one that refers to itself. `target` is set once the type is
// resolved, and unwrap() follows it. A type that refers to itself is a cycle
// that always passes through one of these, so a walk that goes into what a
// pointer points to stops here (unwrapToCut) or remembers where it has been
// (typeEquals, typeAssignResult, canonicalKey).
export interface ForwardRefRT {
  kind: 'forward_ref'
  name: string // The type name being referenced
  target?: ResolvedType
}

// Field in a tuple/struct or function signature
export interface ResolvedField {
  name: string | null // null for positional/anonymous
  type: ResolvedType
  // Where the field's name is written in the struct it is a field of: a type
  // declared, a function's results, a literal that makes its own struct. A
  // field copied to another type (concretized, laid out as a parameter) is
  // the same field and keeps it; one made any other way has none.
  at?: FieldPlace
}

// Where a field's name is written where its struct is: the file of the module
// that writes it ('' for a module checked without one) and the offset in its
// source, at the field's place in a generic's own source where it is written
// in the generic's body.
export interface FieldPlace {
  file: string
  offset: number
}

// === Type Constructors ===

/*

     *T → { kind: 'pointer', pointee: T }
    []T → { kind: 'slice', element: T }
   [_]T → { kind: 'array', element: T, sizes: ["_"] } // used for comptime
   [N]T → { kind: 'array', element: T, sizes: [N] }
   [!]T → { kind: 'array', element: T, sizes: ["!"] }
   [*]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: null } }
  *[N]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: [N] } }
  *[_]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: ["_"] } }
  *[!]T → { kind: 'pointer', pointee: { kind: 'array', element: T, sizes: ["!"] } }

*/


// A bound is kept exact, as a bigint: a u64#9223372036854775809 is no i64,
// though the bound would round to 2^63 as a number.
export function primitive(name: PrimitiveName, max?: number | bigint): PrimitiveRT {
  const result: PrimitiveRT = { kind: 'primitive', name }
  const bound = max === undefined ? undefined : BigInt(max)
  const all = INT_BOUNDS[name]
  if (bound !== undefined && (all === undefined || bound !== all[1] + 1n)) result.max = bound
  return result
}

export function pointer(pointee: ResolvedType, mutable?: boolean, optional?: boolean): PointerRT {
  const result: PointerRT = { kind: 'pointer', pointee }
  if (mutable) result.mutable = true
  if (optional) result.optional = true
  return result
}

// A ?[]T: none where its address is 0
export function isOptionalSlice(type: ResolvedType): boolean {
  const u = unwrap(type)
  return u.kind === 'slice' && !!u.optional
}

export function slice(element: ResolvedType, mutable?: boolean, optional?: boolean): SliceRT {
  const result: SliceRT = { kind: 'slice', element }
  if (mutable) result.mutable = true
  if (optional) result.optional = true
  return result
}

// A name for a pointer or a slice is the type it names: these see through
// it.
// A name given functions (NamedRT.brand) stays a type of its own: ?Ptr(u32,
// hash) is its own name.
export function optionalOf(type: ResolvedType): ResolvedType {
  const u = unwrap(type)
  if (u.kind !== 'pointer' && u.kind !== 'slice') return type
  const made: ResolvedType = { ...u, optional: true }
  const brand = brandOf(type)
  return brand ? named(`?${typeToString(type)}`, made, brand) : made
}

export function isOptional(type: ResolvedType): boolean {
  const u = unwrap(type)
  return (u.kind === 'pointer' || u.kind === 'slice') && !!u.optional
}

// Whether no value of the type can be written without an address: each holds a
// plain pointer (*T, *[N]T, *[!]T, [*]T), as the value itself, in any part of a
// struct, tuple or fixed array, or in every variant of an enum. A global of such
// a type may be declared without a value (reference, Globals): nothing written
// says "not set yet" for it, as `none` or `&[]` does for an optional or a slice.
export function holdsPlainPointer(type: ResolvedType): boolean {
  const t = unwrap(type)
  const among = (fields: ResolvedField[] | null) => fields?.some((f) => holdsPlainPointer(f.type)) ?? false
  if (t.kind === 'pointer') return !t.optional
  if (t.kind === 'tuple') return among(t.fields)
  if (t.kind === 'enum') return t.variants.every((v) => among(v.fields))
  return t.kind === 'array' && isValueArray(t) && t.sizes[0] > 0 && holdsPlainPointer(t.element)
}

// What is written for a value of the type that stands for nothing yet: 0,
// `none`, `&[]`, or the first variant of an enum that holds nothing, else the
// first that holds such values. Null where there is none (a function, a plain
// pointer).
export function emptyText(type: ResolvedType): string | null {
  const t = unwrap(type)
  if (isBool(t)) return 'false'
  if (t.kind === 'primitive') return isFloat(t) ? '0.0' : '0'
  if (isOptional(t)) return 'none'
  if (t.kind === 'slice') return '&[]'
  if (t.kind === 'enum') {
    const bare = t.variants.find((v) => v.fields === null)
    if (bare) return bare.name
    for (const v of t.variants) {
      const parts = (v.fields ?? []).map((f) => emptyText(f.type))
      if (!parts.includes(null)) return `${v.name}(${parts.join(', ')})`
    }
    return null
  }
  if (t.kind === 'array' && isValueArray(t)) {
    if (t.sizes[0] === 0) return '[]'
    const each = emptyText(t.element)
    return each && `[${each}; ${t.sizes[0]}]`
  }
  if (t.kind !== 'tuple') return null
  const parts = t.fields.map((f) => emptyText(f.type))
  if (parts.includes(null)) return null
  // (0) is a 0 in parentheses: a struct of one field names it
  return parts.length === 1 ? `(${t.fields[0].name}: ${parts[0]})` : `(${parts.join(', ')})`
}

export function unwrapOptional(written: ResolvedType): ResolvedType {
  const brand = isOptional(written) ? brandOf(written) : undefined
  if (brand) {
    const shown = typeToString(written)
    return named(shown.startsWith('?') ? shown.slice(1) : shown, unwrapOptional(unwrap(written)), brand)
  }
  const type = isOptional(written) ? unwrap(written) : written
  if (type.kind === 'pointer' && type.optional) {
    const result: PointerRT = { ...type }
    delete result.optional
    return result
  }
  if (type.kind === 'slice' && type.optional) {
    const result: SliceRT = { ...type }
    delete result.optional
    return result
  }
  return type
}

// The array a pointer points to, seen through a name for it (2.11): *A for
// A = [3]u16 points to a [3]u16, as *[3]u16 does. Null for anything else.
export function pointeeArray(t: ResolvedType): ArrayRT | null {
  const u = unwrap(t)
  if (u.kind !== 'pointer') return null
  const pointee = unwrap(u.pointee)
  return pointee.kind === 'array' ? pointee : null
}

export function array(element: ResolvedType, sizes: [ArraySize] | null): ArrayRT {
  return { kind: 'array', element, sizes }
}

// Convenience constructors

// Many-pointer: [*]T or [*]mut T (thin pointer to unbounded array)
export function manyPointer(element: ResolvedType, mutable?: boolean): PointerRT {
  return pointer(array(element, null), mutable)
}

// Whether a type has a known byte representation, every bit pattern of its
// size a value laid out the same everywhere: the fixed-width numbers, and
// structs, tuples and arrays of them. Not a bool, a ranged integer, an enum,
// a pointer, a slice or an optional (type-system.md §5.16). Only these are
// viewed, p.u32 or view(T, p). A type parameter is where its class has only
// such numbers, int and float.
export function viewable(t: ResolvedType): boolean {
  const u = unwrap(t)
  if (u.kind === 'param') return classNumbers(u.class) !== null
  if (u.kind === 'primitive') return u.name !== 'bool' && (u.max === undefined || granted.level > 0)
  if (u.kind === 'tuple') return u.fields.every((f) => viewable(f.type))
  if (u.kind === 'array') return isValueArray(u) && viewable(u.element)
  return false
}

// The view as T of what a pointer or slice reaches: the same memory, as
// mutable, counted in T's elements, rounded down. A slice gives a []T, a
// many-pointer a [*]T, a pointer to anything of a known size S a *[S / T]T.
// null where there is none: a *[!]T, which has no length here, an
// optional, or no pointer.
// A view writes only where the source's elements are viewable too: bytes
// written into a bool would make it no bool, so a view of one is read-only.
// `bytes` gives the size of a type, null where it has none.
export function viewOf(source: ResolvedType, view: ResolvedType, bytes = byteSize): ResolvedType | null {
  const u = unwrap(source)
  const elementSize = (t: ResolvedType) => sizeOfElement(bytes(t))
  const size = elementSize(view)
  if (!size) return null
  // (the source's elements have a size too: a function has none)
  if (u.kind === 'slice') return u.optional || !elementSize(u.element) ? null : slice(view, u.mutable && viewable(u.element))
  if (u.kind !== 'pointer' || u.optional) return null
  const pointee = unwrap(u.pointee)
  if (pointee.kind === 'array' && pointee.sizes === null) return elementSize(pointee.element) ? manyPointer(view, u.mutable && viewable(pointee.element)) : null
  if (pointee.kind === 'array' && !isValueArray(pointee)) return null
  const held = bytes(pointee)
  return held === null ? null : pointer(array(view, [Math.floor(held / size)]), u.mutable && viewable(pointee))
}

// Pointer to sized array: *[N]T
export function ptrArray(element: ResolvedType, size: number): PointerRT {
  return pointer(array(element, [size]))
}

// Whether an array type is a value type: [N]T, of a fixed length
export function isValueArray(t: ArrayRT): t is ArrayRT & { sizes: [number] } {
  return typeof t.sizes?.[0] === 'number'
}



// The array a null-terminated pointer reads (the [!]T of a *[!]T, or the
// [!]T itself, which is held as its pointer), or null for any other type.
export function framedArray(t: ResolvedType): ArrayRT | null {
  const u = unwrap(t)
  const array = u.kind === 'pointer' ? unwrap(u.pointee) : u
  return array.kind === 'array' && array.sizes?.[0] === '!' ? array : null
}

// Helper to check if a size is a framing specifier
export function isFraming(size: ArraySize): size is '!' {
  return size === '!'
}

export function tuple(fields: ResolvedField[], extern?: boolean): TupleRT {
  return extern ? { kind: 'tuple', fields, extern: true } : { kind: 'tuple', fields }
}

export function func(
  params: ResolvedField[],
  returns: ResolvedField[],
): FuncRT {
  return { kind: 'func', params, returns }
}

export const VOID: VoidRT = { kind: 'void' }

export function comptimeInt(value: bigint): ComptimeIntRT {
  return { kind: 'comptime_int', values: [value] }
}

export function comptimeFloat(value: number, f32?: number): ComptimeFloatRT {
  return { kind: 'comptime_float', values: [value], f32: [f32 ?? Math.fround(value)] }
}

// The union of the ranges of the integer types.
export const INTEGER_LITERAL_RANGE = (() => {
  const bounds = INTEGER.map(name => INT_BOUNDS[name])
  const min = bounds.reduce((m, [lo]) => lo < m ? lo : m, 0n)
  const max = bounds.reduce((m, [, hi]) => hi > m ? hi : m, 0n)
  const bits = BigInt(max.toString(2).length)
  return {
    bits, min, max,
    message: `integer literal outside the range -2^${(-min).toString(2).length - 1} to 2^${bits}-1`,
  }
})()

// The most values an operator's literal operands and its result have: it is
// evaluated for each combination.
export const LITERAL_LIMIT = 256
export const TOO_MANY_VALUES = 'too many values: write a type'

// Set uses SameValueZero, but wasm distinguishes -0 from +0.
const literalKey = (v: LiteralValue): LiteralValue | '-0' => (Object.is(v, -0) ? '-0' : v)

// Unions retain each leaf's direct f32 rounding, including where different
// decimal spellings have the same f64 value.
// What an operator gives has at most LITERAL_LIMIT values. The members of a
// set (`members`: an array's elements, the branches of an if) are written out,
// so their union has no limit.
export function literalType(values: Iterable<LiteralValue>, members?: LiteralType[]): LiteralType | string {
  const unique = new Set<LiteralValue | '-0'>()
  for (const v of values) {
    if (typeof v === 'bigint' && (v < INTEGER_LITERAL_RANGE.min || v > INTEGER_LITERAL_RANGE.max)) return INTEGER_LITERAL_RANGE.message
    unique.add(literalKey(v))
    if (!members && unique.size > LITERAL_LIMIT) return TOO_MANY_VALUES
  }
  const all = Array.from(unique, v => v === '-0' ? -0 : v)
  if (all.every(v => typeof v === 'bigint')) return { kind: 'comptime_int', values: all }
  if (all.every(v => typeof v === 'number')) {
    const f32 = members ? [...new Set(members.flatMap(t => t.kind === 'comptime_float' ? t.f32 : []))] : all.map(Math.fround)
    return { kind: 'comptime_float', values: all, f32 }
  }
  throw new Error('mixed literal kinds')
}

export function literalFits(source: LiteralType, target: PrimitiveRT, exact = false): boolean {
  if (source.kind === 'comptime_int') return source.values.every(v => comptimeIntFits(v, target))
  if (!isFloat(target)) return false
  if (target.name === 'f64') return true
  return exact ? source.values.every(v => Object.is(Math.fround(v), v)) : source.f32.every(Number.isFinite)
}

export function named(name: string, type: ResolvedType, brand?: Brand): NamedRT {
  return brand ? { kind: 'named', name, type, brand } : { kind: 'named', name, type }
}

// The first part of a type that `picks`, among what the type holds by value:
// the type itself, under any name, a field of a struct or tuple, an element of
// a fixed array or of an array literal. A pointer or a slice holds nothing by
// value: what it points at is asked about where it is made. This is the one
// question asked of a type wherever it may reach memory (a value with no
// bytes is never there): enums and function values ask it.
export function heldIn<T extends ResolvedType>(t: ResolvedType, picks: (t: ResolvedType) => t is T, seen: Set<ResolvedType> = new Set()): T | null {
  if (seen.has(t)) return null
  seen.add(t)
  if (picks(t)) return t
  switch (t.kind) {
    case 'named':
      return heldIn(t.type, picks, seen)
    case 'forward_ref':
      return t.target ? heldIn(t.target, picks, seen) : null
    case 'tuple':
      for (const f of t.fields) {
        const found = heldIn(f.type, picks, seen)
        if (found) return found
      }
      return null
    case 'array':
      return heldIn(t.element, picks, seen)
    case 'enum':
      for (const v of t.variants) {
        for (const f of v.fields ?? []) {
          const found = heldIn(f.type, picks, seen)
          if (found) return found
        }
      }
      return null
    default:
      return null
  }
}

const isEnum = (t: ResolvedType): t is EnumRT => t.kind === 'enum'

// The first enum a type holds by value, at any depth (the type itself, a
// field, an element), or null. A value that holds one has no one list of
// scalars at fixed offsets in memory (memoryParts): which bytes it has
// depends on its variant.
export function enumIn(t: ResolvedType): EnumRT | null {
  return heldIn(t, isEnum)
}

// The first function type a type holds by value, or null: a function has no
// run-time value yet, so no size either.
export function funcIn(t: ResolvedType): FuncRT | null {
  return heldIn(t, (u): u is FuncRT => u.kind === 'func')
}

export function forwardRef(name: string): ForwardRefRT {
  return { kind: 'forward_ref', name }
}

export function field(
  name: string | null,
  type: ResolvedType,
): ResolvedField {
  return { name, type }
}

// === Type Equality ===

// Compare array sizes
function sizesEqual(a: [ArraySize] | null, b: [ArraySize] | null): boolean {
  if (a === null || b === null) return a === b
  return sameLength(a[0], b[0])
}

// Check if source sizes are compatible with target sizes for coercion
// - Comptime sizes ('_') can coerce to any framing
// - Fixed sizes must match
function sizesCompatible(target: [ArraySize] | null, source: [ArraySize] | null): boolean {
  // Unbounded target accepts anything
  if (target === null) return true
  // Unbounded source can't satisfy bounded target
  if (source === null) return false

  // Comptime source ('_') can coerce to any framing
  if (source[0] === '_') return true

  // Otherwise sizes must match exactly
  return sizesEqual(target, source)
}

// What is asked of the numbers in types (a length, a range, a constant's
// value) while the look that grants them is made: the check of a generic's
// body, where it is declared, for no number in particular (the checker's
// checkGenericBody). Each such question is answered yes, as some number may
// make it so, and what is refused all the same is refused for every number.
// 0: no number is granted, as in every other check. 1: the lengths and the
// ranges of types are. 2: so is what the value itself is known to be: it may
// be a constant, or have a range, that fits.
export const granted: { level: 0 | 1 | 2 } = { level: 0 }

// Whether two lengths are one, or may be
export function sameLength(a: ArraySize | undefined, b: ArraySize | undefined): boolean {
  return a === b || (granted.level > 0 && typeof a === 'number' && typeof b === 'number')
}

// Where the numbers are granted: whether one may make two arrays as long as
// each other, and two integer types of one name the same (amounts.ts). A plain
// u32 is the u32 under 4294967296.
function mayBeAsLong(a: ArrayRT, b: ArrayRT): boolean {
  return granted.level === 0 || mayMeet(amountOf(a), amountOf(b))
}
function mayBeBound(a: PrimitiveRT, b: PrimitiveRT): boolean {
  return mayMeet(boundAmount(a), boundAmount(b))
}
// How many values an integer type has from 0 on, which a value of it is below
export function boundAmount(t: PrimitiveRT): Amount {
  const all = INT_BOUNDS[t.name]
  return t.max === undefined && all ? fixedAmount(all[1] + 1n) : amountOf(t)
}

// Whether one of two types is a pointer to an array that may be a slice, as a
// number decides (`granted`), and the other is a slice of the same elements
export function maybeSlices(a: ResolvedType, b: ResolvedType): boolean {
  const [row, other] = a.kind === 'pointer' ? [a, b] : [b, a]
  if (row.kind !== 'pointer' || !row.maybeSlice || other.kind !== 'slice') return false
  const pointee = unwrap(row.pointee)
  return pointee.kind === 'array' && typeEquals(pointee.element, other.element)
}

export function typeEquals(a: ResolvedType, b: ResolvedType, assumed?: Assumed): boolean {
  if (a === b) return true
  if (brandsApart(a, b)) return false
  // Two of one brand are what each is of, stripped of the brand together
  // (one stripped alone would be a brand beside what another is of). A
  // brand that holds itself, through a pointer, is assumed equal inside.
  if (opaqueBrand(a) && opaqueBrand(b)) {
    if (assumed?.some(([x, y]) => x === a && y === b)) return true
    return typeEquals(brandBase(a), brandBase(b), [...(assumed ?? []), [a, b]])
  }
  // Aliases are transparent on either side, at any depth (e.g. the pointee of
  // [*]mut Slot): compare the underlying types.
  if (a.kind === 'named') return typeEquals(a.type, b, assumed)
  if (b.kind === 'named') return typeEquals(a, b.type, assumed)
  const followed = followRefs(a, b, assumed)
  if (followed === 'assumed') return true
  if (followed) return typeEquals(followed.a, followed.b, followed.assumed)
  if (a.kind !== b.kind) return maybeSlices(a, b)

  switch (a.kind) {
    case 'primitive':
      // (one bound by the numbers of a look may be two by any others)
      return a.name === (b as PrimitiveRT).name && (granted.level === 0 ? a.max === (b as PrimitiveRT).max : mayBeBound(a, b as PrimitiveRT))

    case 'param':
      return a.name === (b as ParamRT).name && a.of === (b as ParamRT).of

    case 'pointer': {
      const bPtr = b as PointerRT
      return !!a.mutable === !!bPtr.mutable && !!a.optional === !!bPtr.optional && typeEquals(a.pointee, bPtr.pointee, assumed)
    }

    case 'slice': {
      const bSlice = b as SliceRT
      return !!a.mutable === !!bSlice.mutable && !!a.optional === !!bSlice.optional && typeEquals(a.element, bSlice.element, assumed)
    }

    case 'array': {
      const bArr = b as ArrayRT
      return sizesEqual(a.sizes, bArr.sizes) && mayBeAsLong(a, bArr) && typeEquals(a.element, bArr.element, assumed)
    }

    case 'tuple': {
      const bTuple = b as TupleRT
      if (a.fields.length !== bTuple.fields.length || !!a.extern !== !!bTuple.extern) return false
      return a.fields.every((f, i) => fieldEquals(f, bTuple.fields[i], assumed))
    }

    case 'func': {
      const bFunc = b as FuncRT
      if (a.params.length !== bFunc.params.length) return false
      if (a.returns.length !== bFunc.returns.length) return false
      return (
        a.params.every((p, i) => fieldEquals(p, bFunc.params[i], assumed)) &&
        a.returns.every((r, i) => fieldEquals(r, bFunc.returns[i], assumed))
      )
    }

    case 'void':
      return true

    case 'comptime_int':
    case 'comptime_float': {
      const other = b as typeof a
      if (a.values.length !== other.values.length) return false
      const values = new Set(other.values.map(literalKey))
      return a.values.every(v => values.has(literalKey(v)))
    }

    case 'forward_ref':
      // Forward refs are equal if they reference the same type name
      return b.kind === 'forward_ref' && a.name === b.name

    case 'enum': {
      const bEnum = b as EnumRT
      if (a.variants.length !== bEnum.variants.length) return false
      return a.variants.every((v, i) => {
        const w = bEnum.variants[i]
        if (v.name !== w.name || (v.fields === null) !== (w.fields === null)) return false
        if (v.fields === null || w.fields === null) return true
        const fs = w.fields
        return v.fields.length === fs.length && v.fields.every((f, j) => fieldEquals(f, fs[j], assumed))
      })
    }
  }
}

function fieldEquals(a: ResolvedField, b: ResolvedField, assumed?: Assumed): boolean {
  return a.name === b.name && typeEquals(a.type, b.type, assumed)
}

// === Type Assignability ===

// Two orthogonal dimensions of type conversion:
// 1. Lossiness: can the conversion lose information?
//    - lossless: all values preserved (implicit, no `as` needed)
//    - lossy: may truncate/lose precision (explicit `as` required)
// 2. Reinterpret: can the bytes be read directly with different type?
//    - true: same bytes, just different interpretation (e.g., i32↔u32, [4]u8→[1]u32)
//    - false: bytes must be re-encoded (e.g., i32→i64 needs sign-extend, []u8→[]u16 needs copy)

export type Lossiness = 'lossless' | 'lossy'

export type AssignResult =
  | { compatible: false }
  | { compatible: true; lossiness: Lossiness; reinterpret: boolean }

// Helper to create results
const INCOMPATIBLE: AssignResult = { compatible: false }
const lossless = (reinterpret: boolean): AssignResult => ({ compatible: true, lossiness: 'lossless', reinterpret })
const lossy = (reinterpret: boolean): AssignResult => ({ compatible: true, lossiness: 'lossy', reinterpret })

// Mutability compatibility: mut→const OK, const→mut NOT OK
function mutCompatible(targetMut: boolean | undefined, sourceMut: boolean | undefined): boolean {
  if (targetMut && !sourceMut) return false
  return true
}

// Whether unwrap() goes through a forward reference on its way
function throughRef(t: ResolvedType): boolean {
  while (t.kind === 'named') t = t.type
  return t.kind === 'forward_ref' && t.target !== undefined
}

// The pairs of types whose assignability is being decided, where one of them
// is a type that refers to itself. Coming round to one again, it holds: what
// is still to be compared on the way is compared elsewhere.
const assigning: (readonly [ResolvedType, ResolvedType])[] = []

// Whether every value of an integer type is below a ranged type's bound: a
// ranged value's bound is its own, a plain unsigned one's is the number of
// values of its type (a u8 is a u32#256), and a signed one has none.
function fitsRange(t: PrimitiveRT, s: PrimitiveRT): boolean {
  if (t.max === undefined) return true
  const bounds = INT_BOUNDS[s.name]
  const bound = s.max !== undefined ? BigInt(s.max) : bounds && bounds[0] === 0n ? bounds[1] + 1n : null
  return bound !== null && (granted.level > 0 ? leastMore(boundAmount(s), amountOf(t)) <= 0n : bound <= BigInt(t.max))
}

// Whether every value of a ranged type is a value of an integer type of
// another width or signedness (2.10): a u32#256 is a u8 and an i16, and a
// u32#128 an i8. A ranged target holds its own range, a plain one its type's
// nonnegative values. A float holds none: it is never one.
export function holdsRange(t: PrimitiveRT, s: PrimitiveRT): boolean {
  if (granted.level > 0) return isInteger(t) && s.max !== undefined && leastMore(boundAmount(s), boundAmount(t)) <= 0n
  if (s.max === undefined || !isInteger(t)) return false
  const most = INT_BOUNDS[t.name]?.[1]
  if (most === undefined) return false
  return BigInt(s.max) <= (t.max !== undefined ? BigInt(t.max) : most + 1n)
}

// Check if source type can be assigned to target type
// Returns lossiness and reinterpretability
// How deep the check is in what a pointer, a slice or a many-pointer points
// to: memory is read as it lies, so there names never drop (#624)
let inMemory = 0
function throughMemory(target: ResolvedType, source: ResolvedType): AssignResult {
  inMemory++
  try {
    return typeAssignResult(target, source)
  } finally {
    inMemory--
  }
}

export function typeAssignResult(target: ResolvedType, source: ResolvedType): AssignResult {
  if (!throughRef(target) && !throughRef(source)) return assignResult(target, source)
  if (assigning.some(([t, s]) => t === target && s === source)) return lossless(true)
  assigning.push([target, source])
  try {
    return assignResult(target, source)
  } finally {
    assigning.pop()
  }
}

// A pointer to a name for an array, *A for A = [3]u16, as the pointer to the
// array it names (2.11): the rules below read what a pointer points to.
function pointingThroughName(t: ResolvedType): ResolvedType {
  if (t.kind !== 'pointer' || (t.pointee.kind !== 'named' && t.pointee.kind !== 'forward_ref')) return t
  // (*[Slot]u8 points at a table, not at the [8]u8 it is: reference 2.13)
  if (opaqueBrand(t.pointee)) return t
  const pointee = unwrap(t.pointee)
  return pointee.kind === 'array' ? { ...t, pointee } : t
}

function assignResult(target: ResolvedType, source: ResolvedType): AssignResult {
  // An untyped constant is a value of a brand as it is of the brand's type:
  // `let r: RopeId = 3` (reference 2.13)
  if (opaqueBrand(target) && !brandOf(source) && isLiteralType(unwrap(source))) return assignResult(brandBase(target), source)
  if (brandsApart(target, source)) return INCOMPATIBLE
  const t = pointingThroughName(unwrap(target))
  const s = pointingThroughName(unwrap(source))

  // Exact match (after unwrapping aliases)
  if (typeEquals(t, s)) return lossless(true)

  // Ranged integer widening: u8#8 → u8#16 → u8 (narrower range fits wider),
  // and u8 → u8#256 (a plain unsigned value is bounded by its width).
  if (t.kind === 'primitive' && s.kind === 'primitive' && t.name === s.name) {
    if (t.max === undefined) return lossless(true)
    return fitsRange(t, s) ? lossless(true) : INCOMPATIBLE
  }

  // A ranged value converts to any integer type that holds its whole range,
  // a narrower or a signed one too: a u32#256 is a u8, a u64#100 an i8.
  // Nothing is lost, as in a widening, but the bits in memory differ, so a
  // slice of one is no slice of the other.
  if (t.kind === 'primitive' && s.kind === 'primitive' && holdsRange(t, s)) return lossless(false)

  // Non-optional widens to optional: *T → ?*T, []T → ?[]T, less writable in
  // the same step (*mut T → ?*T). The bits are the same: a plain pointer is
  // never address 0.
  if (isOptional(t) && !isOptional(s)) return typeAssignResult(unwrapOptional(t), s)

  // A constant is a value of a type parameter where it is a value of every
  // number type the parameter may be (reference 8.3)
  if ((s.kind === 'comptime_int' || s.kind === 'comptime_float') && t.kind === 'param') {
    const numbers = classNumbers(t.class)
    if (!numbers || numbers.length === 0) return INCOMPATIBLE
    return numbers.every((n) => typeAssignResult(n, s).compatible) ? lossless(false) : INCOMPATIBLE
  }

  if ((s.kind === 'comptime_int' || s.kind === 'comptime_float') && t.kind === 'primitive') {
    return literalFits(s, t) ? lossless(false) : INCOMPATIBLE
  }

  // Comptime array [_]T can coerce to pointer-to-array *[N]T, *[!]T, etc.
  if (s.kind === 'array' && s.sizes?.includes('_') && t.kind === 'pointer' && t.pointee.kind === 'array') {
    // Check element types are compatible
    const elemResult = throughMemory(t.pointee.element, s.element)
    if (!elemResult.compatible || elemResult.lossiness !== 'lossless') return INCOMPATIBLE
    return lossless(false)
  }

  // An array that is a value ([N]T, held in registers) has no address, so it
  // is no pointer and no slice: only an array held as its pointer (a [!]T)
  // coerces to one.
  // Fixed array coerces to pointer-to-array: [N]T → *[N]T
  if (s.kind === 'array' && !isValueArray(s) && t.kind === 'pointer' && t.pointee.kind === 'array') {
    if (!s.sizes?.includes('_')) {
      const elemResult = throughMemory(t.pointee.element, s.element)
      if (elemResult.compatible && elemResult.lossiness === 'lossless') {
        if (sizesCompatible(t.pointee.sizes, s.sizes) && mayBeAsLong(t.pointee, s)) return lossless(false)
      }
    }
  }

  // No array without its pointer coerces to a slice: a [N]T is a value, and
  // one held as its pointer ([!]T) has no length to
  // give it here: (s.ptr, s.len) is the slice (9.5). A pointer to it does.

  // Fixed array coerces to many-pointer: [N]T → [*]T
  if (s.kind === 'array' && !isValueArray(s) && t.kind === 'pointer' && t.pointee.kind === 'array' && t.pointee.sizes === null) {
    const elemResult = throughMemory(t.pointee.element, s.element)
    if (elemResult.compatible && elemResult.lossiness === 'lossless') return lossless(false)
  }

  // Integer/float widening is lossless but not reinterpretable (extend instruction)
  if (t.kind === 'primitive' && s.kind === 'primitive') {
    if (isWideningConversion(s.name, t.name)) {
      return t.max === undefined || fitsRange(t, s) ? lossless(false) : INCOMPATIBLE
    }
  }

  // Tuple field-by-field coercion (only lossless field conversions allowed)
  if (t.kind === 'tuple' && s.kind === 'tuple') {
    if (t.fields.length !== s.fields.length) return INCOMPATIBLE
    // Names drop: a struct passes for the unnamed tuple of the same parts,
    // as a pattern by position takes it apart. Names are never added, and
    // a part that drops its name is not converted (#624).
    const unnamed = inMemory === 0 && t.fields.every((f) => f.name === null)
    const dropped = s.fields.some((f) => f.name !== null)
    let allReinterpret = true
    for (let i = 0; i < t.fields.length; i++) {
      const tf = t.fields[i]
      const sf = s.fields[i]
      if (tf.name !== sf.name && !unnamed) return INCOMPATIBLE
      const fieldResult = typeAssignResult(tf.type, sf.type)
      // Tuple coercion only allows lossless field conversions
      if (!fieldResult.compatible || fieldResult.lossiness !== 'lossless') return INCOMPATIBLE
      const alike = fieldResult.reinterpret && (granted.level > 0 || byteSize(tf.type) === byteSize(sf.type))
      if (unnamed && dropped && !alike) return INCOMPATIBLE
      // A field held alike in registers may lie apart in memory (a *[N]T
      // is one word, the []T it passes for two): then so do the structs
      if (!alike) allReinterpret = false
    }
    // A struct and an extern struct of the same fields are the same values,
    // laid out apart in memory
    return lossless(allReinterpret && !!t.extern === !!s.extern)
  }

  // Array type coercion
  if (t.kind === 'array' && s.kind === 'array') {
    // Can't assign to comptime array type [_]T
    if (t.sizes?.includes('_')) return INCOMPATIBLE

    // Comptime source can coerce to any framing
    if (s.sizes?.includes('_')) {
      const elemResult = typeAssignResult(t.element, s.element)
      if (!elemResult.compatible || elemResult.lossiness !== 'lossless') return INCOMPATIBLE
      return lossless(false)
    }

    // Check element type compatibility
    const elemResult = typeAssignResult(t.element, s.element)
    if (!elemResult.compatible || elemResult.lossiness !== 'lossless') return INCOMPATIBLE

    // Check sizes compatibility
    if (!sizesCompatible(t.sizes, s.sizes) || !mayBeAsLong(t, s)) return INCOMPATIBLE

    return lossless(elemResult.reinterpret)
  }

  // Slice coercion
  if (t.kind === 'slice' && s.kind === 'slice') {
    // Optional slice cannot implicitly narrow to non-optional
    if (s.optional && !t.optional) return INCOMPATIBLE
    if (!mutCompatible(t.mutable, s.mutable)) return INCOMPATIBLE
    // A slice is a view of memory: its elements are read as they lie, so they
    // have to be laid out as the target's are. A []u8 isn't a []u16, though a
    // u8 is a u16. What is written through a mutable one must be a value of
    // its element type: a []mut u32#4 is no []mut u32.
    if (t.mutable && !typeEquals(t.element, s.element)) return INCOMPATIBLE
    const elemResult = throughMemory(t.element, s.element)
    if (!elemResult.compatible || elemResult.lossiness !== 'lossless' || !elemResult.reinterpret) return INCOMPATIBLE
    return lossless(true)
  }

  // Optional pointer cannot implicitly narrow to non-optional
  if (t.kind === 'pointer' && s.kind === 'pointer' && isOptional(s) && !isOptional(t)) {
    return INCOMPATIBLE
  }
  if (t.kind === 'pointer' && s.kind === 'pointer' && !!t.optional !== !!s.optional) {
    return INCOMPATIBLE
  }

  // Mutable pointer coerces to const pointer: *mut T -> *T (widening)
  if (t.kind === 'pointer' && s.kind === 'pointer' && s.mutable && !t.mutable) {
    if (typeEquals(t.pointee, s.pointee)) {
      return lossless(true)
    }
    // Also handle *mut [N]T -> *[N]T where pointees match structurally
    if (t.pointee.kind === s.pointee.kind) {
      const innerResult = throughMemory(pointer(t.pointee), pointer(s.pointee))
      if (innerResult.compatible && innerResult.lossiness === 'lossless') {
        return lossless(true)
      }
    }
  }

  // Under a const pointer, what it points to converts as a const slice's
  // elements do (#201): **mut u8 -> **u8, *u32#4 -> *u32, *[2]u32#4 ->
  // *[2]u32. Nothing can be
  // written through it, so this is sound; under *mut it is not.
  if (t.kind === 'pointer' && s.kind === 'pointer' && !t.mutable) {
    const tp = unwrap(t.pointee)
    const sp = unwrap(s.pointee)
    const alike = tp.kind === sp.kind && (tp.kind === 'pointer' || tp.kind === 'primitive' || tp.kind === 'tuple'
      || (tp.kind === 'array' && isValueArray(tp) && sp.kind === 'array' && isValueArray(sp)))
    if (alike) {
      const inner = throughMemory(t.pointee, s.pointee)
      if (inner.compatible && inner.lossiness === 'lossless' && inner.reinterpret) return lossless(true)
    }
  }

  // What a pointer points to, under its name as well: *A for A = [3]u16
  const sPointee = s.kind === 'pointer' ? unwrap(s.pointee) : null

  // Pointer-to-array can coerce to slice: *[N]T -> []T (respects mutability).
  // The slice's length is N: a many-pointer [*]T has none to give, and a
  // *[!]T would have to be scanned for it.
  if (t.kind === 'slice' && s.kind === 'pointer' && sPointee?.kind === 'array' && isValueArray(sPointee)) {
    if (isOptional(s) && !t.optional) return INCOMPATIBLE
    if (!mutCompatible(t.mutable, s.mutable)) return INCOMPATIBLE
    if (t.mutable && !typeEquals(t.element, sPointee.element)) return INCOMPATIBLE
    const elemResult = throughMemory(t.element, sPointee.element)
    if (elemResult.compatible && elemResult.lossiness === 'lossless' && elemResult.reinterpret) {
      // A slice is the pointer and a length it adds: not the same bits, so
      // a sequence of *[N]T in memory is no sequence of []T
      return lossless(false)
    }
  }

  // Pointer-to-array can coerce to framed array: *[N]T -> [!]T
  if (t.kind === 'array' && t.sizes?.[0] === '!' &&
      sPointee?.kind === 'array') {
    const elemResult = throughMemory(t.element, sPointee.element)
    if (elemResult.compatible && elemResult.lossiness === 'lossless' && elemResult.reinterpret) {
      return lossless(true)
    }
  }

  // Pointer-to-array can coerce to many-pointer: *[N]T -> [*]T (respects mutability)
  if (t.kind === 'pointer' && t.pointee.kind === 'array' && t.pointee.sizes === null &&
      s.kind === 'pointer' && sPointee?.kind === 'array' && sPointee.sizes !== null) {
    if (!mutCompatible(t.mutable, s.mutable)) return INCOMPATIBLE
    if (t.mutable && !typeEquals(t.pointee.element, sPointee.element)) return INCOMPATIBLE
    const elemResult = throughMemory(t.pointee.element, sPointee.element)
    if (elemResult.compatible && elemResult.lossiness === 'lossless' && elemResult.reinterpret) {
      return lossless(true)
    }
  }

  // Comptime array can coerce to slice: [_]T -> []T
  // Array literals are always placed in data section, so implicit &array is taken
  if (t.kind === 'slice' && s.kind === 'array' && s.sizes?.includes('_')) {
    const elemResult = throughMemory(t.element, s.element)
    if (elemResult.compatible && elemResult.lossiness === 'lossless') {
      return lossless(false)  // Not reinterpretable - creates fat pointer from array
    }
  }

  // Many-pointer [*]T can coerce to plain pointer *T
  // This is a demotion - we lose the "multiple elements" information.
  // mut never comes back: a [*]T is no *mut T (#878).
  if (t.kind === 'pointer' && s.kind === 'pointer' && s.pointee.kind === 'array' && s.pointee.sizes === null && mutCompatible(t.mutable, s.mutable)) {
    // Check element types match
    if (typeEquals(t.pointee, s.pointee.element)) {
      return lossless(true)
    }
  }

  // Function type assignability (exact match required)
  // Functions are reference types (table indices), so no coercion is possible
  if (t.kind === 'func' && s.kind === 'func') {
    // Must have same number of params and returns
    if (t.params.length !== s.params.length) return INCOMPATIBLE
    if (t.returns.length !== s.returns.length) return INCOMPATIBLE
    // Check each param type matches exactly
    for (let i = 0; i < t.params.length; i++) {
      if (!typeEquals(t.params[i].type, s.params[i].type)) return INCOMPATIBLE
    }
    // Check each return type matches exactly
    for (let i = 0; i < t.returns.length; i++) {
      if (!typeEquals(t.returns[i].type, s.returns[i].type)) return INCOMPATIBLE
    }
    return lossless(true) // Exact same function type, reinterpret as same value
  }

  // Lossy+reinterpret: pointer to same-size pointee type
  if (t.kind === 'pointer' && s.kind === 'pointer') {
    if (!mutCompatible(t.mutable, s.mutable)) return INCOMPATIBLE
    const tSize = primitiveByteSize(t.pointee)
    const sSize = primitiveByteSize(s.pointee)
    if (tSize !== null && sSize !== null && tSize === sSize) {
      return lossy(true)
    }
  }

  // Lossy+reinterpret: same-size primitive type punning within same family (i32 <-> u32)
  // Note: int<->float is lossy+not-reinterpret (different value domains)
  if (t.kind === 'primitive' && s.kind === 'primitive') {
    const tSize = primitiveByteSize(t)
    const sSize = primitiveByteSize(s)
    const sameFamily = (isInteger(t) && isInteger(s)) || (isFloat(t) && isFloat(s))
    if (tSize !== null && sSize !== null && tSize === sSize && sameFamily) {
      return lossy(true)
    }
  }

  // Lossy+not-reinterpret: narrowing conversions (i64 -> i32, etc.)
  if (t.kind === 'primitive' && s.kind === 'primitive') {
    if (isNarrowingConversion(s.name, t.name)) {
      return lossy(false)
    }
    // Float <-> int conversions
    if (isFloatIntConversion(s.name, t.name)) {
      return lossy(false)
    }
  }

  return INCOMPATIBLE
}

// Convenience wrapper - check if lossless assignment is possible (no explicit cast needed)
export function typeAssignable(target: ResolvedType, source: ResolvedType): boolean {
  const result = typeAssignResult(target, source)
  return result.compatible && result.lossiness === 'lossless'
}

// === Type Formatting ===

// Format array sizes for display
function sizesToString(sizes: [ArraySize] | null): string {
  return sizes === null ? '*' : String(sizes[0])  // unbounded [*]T
}

// A type that holds a part that did not resolve (*[4]Nope), as it was
// written: the part's own type is the checker's recovery type, which has no
// name of its own to show.
export const writtenAs = new WeakMap<ResolvedType, string>()

// The values of a literal type, as a message gives them: a table's thousands
// are its first few and how many they are
function valuesText<T>(values: T[], show: (value: T) => string = String): string {
  if (values.length <= LITERAL_LIMIT) return values.map(show).join('|')
  return `${values.slice(0, 8).map(show).join('|')}|... ${values.length} values`
}

// A float as it is written in a program: 0.0, 2.5, 1.0e300
export function floatText(value: number): string {
  const text = Object.is(value, -0) ? '-0' : String(value).replace('e+', 'e')
  return Number.isFinite(value) ? text.replace(/^(-?\d+)(?=e|$)/, '$1.0') : text
}

// (`written`: a function type as a program writes it, `(i32) -> ()`, where
// messages say `func(i32)`)
export function typeToString(t: ResolvedType, opts?: { compact?: boolean; written?: boolean }): string {
  const written = writtenAs.get(t)
  if (written !== undefined) return written
  const compact = opts?.compact ?? false
  const sep = compact ? ',' : ', '
  const arrow = compact ? '->' : ' -> '

  switch (t.kind) {
    case 'primitive':
      return t.max !== undefined ? `${t.name}#${t.max}` : t.name

    case 'pointer': {
      const opt = t.optional ? '?' : ''
      // Many-pointer: [*]T or [*]mut T
      if (t.pointee.kind === 'array' && t.pointee.sizes === null) {
        const mut = t.mutable ? 'mut ' : ''
        return `${opt}[*]${mut}${typeToString(t.pointee.element, opts)}`
      }
      const mut = t.mutable ? 'mut ' : ''
      return `${opt}*${mut}${typeToString(t.pointee, opts)}`
    }

    case 'slice': {
      const opt = t.optional ? '?' : ''
      const mut = t.mutable ? 'mut ' : ''
      return `${opt}[]${mut}${typeToString(t.element, opts)}`
    }

    case 'array': {
      // [N]T, [N,M]T, [_]T, [!]T, [?]T, [*]T
      const elem = typeToString(t.element, opts)
      const sizes = sizesToString(t.sizes)
      return `[${sizes}]${elem}`
    }

    case 'tuple': {
      if (t.fields.length === 0) return '()'
      const fields = t.fields.map((f) => fieldToString(f, opts)).join(sep)
      return `${t.extern ? 'extern ' : ''}(${fields})`
    }

    case 'func': {
      const params =
        t.params.length === 0
          ? '()'
          : `(${t.params.map((f) => fieldToString(f, opts)).join(sep)})`
      const func = opts?.written ? '' : 'func'
      if (t.returns.length === 0) return compact ? `${params}->()` : opts?.written ? `${params} -> ()` : `func${params}`
      // (one result that is a tuple written out is in parentheses of its
      // own: () -> ((u32, u32)) is no () -> (u32, u32), of two results)
      const one = t.returns.length === 1 && t.returns[0].name === null ? t.returns[0].type : null
      const group = one?.kind === 'tuple' && !one.extern
      const returns =
        one && !group
          ? typeToString(one, opts)
          : `(${t.returns.map((f) => fieldToString(f, opts)).join(sep)})`
      return compact ? `${params}${arrow}${returns}` : `${func}${params}${arrow}${returns}`
    }

    case 'void':
      return '()'

    case 'comptime_int':
      return compact ? valuesText(t.values) : `int(${valuesText(t.values)})`

    case 'comptime_float':
      return compact ? valuesText(t.values, floatText) : `float(${valuesText(t.values)})`

    case 'named':
      // Just show the alias name
      return t.name

    case 'forward_ref':
      // Forward reference - just show the type name
      return t.name

    case 'enum':
      return t.name ?? enumText(t, opts)

    case 'param':
      return t.name
  }
}

// An enum written out: enum { Red, Rgb(r: u8, g: u8, b: u8) }
export function enumText(t: EnumRT, opts?: { compact?: boolean }): string {
  const sep = opts?.compact ? ',' : ', '
  return `enum { ${t.variants.map((v) => variantToString(v, opts)).join(sep)} }`
}

// A variant as it is declared: Red, Rgb(r: u8, g: u8, b: u8), Grey(u8)
export function variantToString(v: EnumVariantRT, opts?: { compact?: boolean }): string {
  const sep = opts?.compact ? ',' : ', '
  return v.fields === null ? v.name : `${v.name}(${v.fields.map((f) => fieldToString(f, opts)).join(sep)})`
}

// A payload variant as the function its constructor is, what it is built
// from and the enum it makes: (r: u8, g: u8, b: u8) -> Color. A unit
// variant is its enum alone.
export function variantSignature(v: EnumVariantRT, enumName: string): string {
  return v.fields === null ? enumName : `(${v.fields.map((f) => fieldToString(f)).join(', ')}) -> ${enumName}`
}

function fieldToString(f: ResolvedField, opts?: { compact?: boolean; written?: boolean }): string {
  const sep = opts?.compact ? ':' : ': '
  if (f.name) {
    return `${f.name}${sep}${typeToString(f.type, opts)}`
  }
  return typeToString(f.type, opts)
}

// === Type Predicates ===

// Unwrap named types to get the underlying type
export function unwrap(t: ResolvedType): ResolvedType {
  while (t.kind === 'named' || (t.kind === 'forward_ref' && t.target)) {
    t = t.kind === 'named' ? t.type : (t.target as ResolvedType)
  }
  return t
}

// unwrap(), stopping at a forward reference: what a walk over the parts of a
// type uses, where going on into a type that refers to itself would never end.
export function unwrapToCut(t: ResolvedType): ResolvedType {
  while (t.kind === 'named') t = t.type
  return t
}

// What a forward reference's walk goes on to, once it is resolved. The pair
// of types being compared is remembered first, so that a comparison that
// comes round to it again holds: two types that refer to themselves are equal
// when nothing on the way round tells them apart.
type Assumed = readonly (readonly [ResolvedType, ResolvedType])[]
function followRefs(a: ResolvedType, b: ResolvedType, assumed: Assumed | undefined): { a: ResolvedType; b: ResolvedType; assumed: Assumed } | 'assumed' | null {
  const through = (t: ResolvedType) => (t.kind === 'forward_ref' && t.target ? t.target : t)
  const [na, nb] = [through(a), through(b)]
  if (na === a && nb === b) return null
  if (assumed?.some(([x, y]) => x === a && y === b)) return 'assumed'
  return { a: na, b: nb, assumed: [...(assumed ?? []), [a, b]] }
}

// Each two fields that have one place in two types that are equal, at any depth
export function fieldPairs(a: ResolvedType, b: ResolvedType): [ResolvedField, ResolvedField][] {
  const pairs: [ResolvedField, ResolvedField][] = []
  const seen = new Map<ResolvedType, Set<ResolvedType>>()
  const through = (t: ResolvedType): ResolvedType => (t.kind === 'named' ? through(t.type) : t.kind === 'forward_ref' && t.target ? through(t.target) : t)
  const fields = (xs: ResolvedField[], ys: ResolvedField[]) => {
    for (const [i, x] of xs.entries()) {
      pairs.push([x, ys[i]])
      walk(x.type, ys[i].type)
    }
  }
  const walk = (one: ResolvedType, other: ResolvedType): void => {
    const [x, y] = [through(one), through(other)]
    if (x === y || seen.get(x)?.has(y)) return
    seen.set(x, (seen.get(x) ?? new Set()).add(y))
    if (x.kind === 'pointer' && y.kind === 'pointer') walk(x.pointee, y.pointee)
    else if ((x.kind === 'slice' && y.kind === 'slice') || (x.kind === 'array' && y.kind === 'array')) walk(x.element, y.element)
    else if (x.kind === 'tuple' && y.kind === 'tuple') fields(x.fields, y.fields)
    else if (x.kind === 'enum' && y.kind === 'enum') for (const [i, v] of x.variants.entries()) fields(v.fields ?? [], y.variants[i].fields ?? [])
    else if (x.kind === 'func' && y.kind === 'func') {
      // (a parameter's name is no field)
      for (const [i, p] of x.params.entries()) walk(p.type, y.params[i].type)
      fields(x.returns, y.returns)
    }
  }
  walk(a, b)
  return pairs
}

export function isInteger(t: ResolvedType): boolean {
  const u = unwrap(t)
  return u.kind === 'primitive' && INTEGER.includes(u.name)
}

export function isSigned(t: ResolvedType): boolean {
  const u = unwrap(t)
  return u.kind === 'primitive' && SIGNED.includes(u.name)
}

export function isUnsigned(t: ResolvedType): boolean {
  const u = unwrap(t)
  return u.kind === 'primitive' && UNSIGNED.includes(u.name)
}

export function isFloat(t: ResolvedType): boolean {
  const u = unwrap(t)
  return u.kind === 'primitive' && FLOAT.includes(u.name)
}

export function isNumeric(t: ResolvedType): boolean {
  return isInteger(t) || isFloat(t)
}

export function isBool(t: ResolvedType): boolean {
  const u = unwrap(t)
  return u.kind === 'primitive' && u.name === 'bool'
}

export function isLiteralType(t: ResolvedType): t is LiteralType {
  return t.kind === 'comptime_int' || t.kind === 'comptime_float'
}

// Get bit width of integer type
export function intBitWidth(t: ResolvedType): number | null {
  const u = unwrap(t)
  if (u.kind !== 'primitive') return null
  switch (u.name) {
    case 'i8':
    case 'u8':
      return 8
    case 'i16':
    case 'u16':
      return 16
    case 'i32':
    case 'u32':
      return 32
    case 'i64':
    case 'u64':
      return 64
    default:
      return null
  }
}

// Get byte size of a primitive type (or null if not primitive)
export function primitiveByteSize(t: ResolvedType): number | null {
  const u = unwrap(t)
  if (u.kind !== 'primitive') return null
  switch (u.name) {
    case 'i8':
    case 'u8':
    case 'bool':
      return 1
    case 'i16':
    case 'u16':
      return 2
    case 'i32':
    case 'u32':
    case 'f32':
      return 4
    case 'i64':
    case 'u64':
    case 'f64':
      return 8
    case 'u128':
      return 16
    case 'u256':
      return 32
    case 'u512':
      return 64
    default:
      return null
  }
}

// Only numbers of the same kind widen implicitly (2.10).
export function isWideningConversion(from: PrimitiveName, to: PrimitiveName): boolean {
  if (from === to) return false
  if (from === 'f32' && to === 'f64') return true
  const fromBounds = INT_BOUNDS[from]
  if (!fromBounds) return false
  const toBounds = INT_BOUNDS[to]
  if (!toBounds) return false
  return fromBounds[0] >= toBounds[0] && fromBounds[1] <= toBounds[1]
}

// Check if converting from one primitive to another is a narrowing conversion
// Narrowing: larger type to smaller type (may lose data)
export function isNarrowingConversion(from: PrimitiveName, to: PrimitiveName): boolean {
  if (from === to) return false
  // Narrowing is the inverse of widening within same signedness category
  if (from === 'f64' && to === 'f32') return true
  const fromBounds = INT_BOUNDS[from]
  const toBounds = INT_BOUNDS[to]
  if (!fromBounds || !toBounds) return false
  // Same sign family: narrowing if target is strictly smaller
  const fromSigned = from.startsWith('i')
  const toSigned = to.startsWith('i')
  const fromUnsigned = from.startsWith('u')
  const toUnsigned = to.startsWith('u')
  if ((fromSigned && toSigned) || (fromUnsigned && toUnsigned)) {
    return toBounds[1] < fromBounds[1]
  }
  return false
}


// Check if conversion is between float and integer types
export function isFloatIntConversion(from: PrimitiveName, to: PrimitiveName): boolean {
  const fromIsFloat = FLOAT.includes(from)
  const toIsFloat = FLOAT.includes(to)
  const fromIsInt = INTEGER.includes(from)
  const toIsInt = INTEGER.includes(to)
  return (fromIsFloat && toIsInt) || (fromIsInt && toIsFloat)
}

// The place of the field of a name among a struct's fields, -1 where none
// has it. The names of a struct of many fields are indexed once: to use each
// of its fields takes time linear in their count.
const fieldPlaces = new WeakMap<readonly ResolvedField[], Map<string | null, number>>()

export function fieldIndex(fields: readonly ResolvedField[], name: string): number {
  if (fields.length <= 16) return fields.findIndex((f) => f.name === name)
  let places = fieldPlaces.get(fields)
  if (!places) {
    places = new Map()
    for (const [i, f] of fields.entries()) if (!places.has(f.name)) places.set(f.name, i)
    fieldPlaces.set(fields, places)
  }
  return places.get(name) ?? -1
}

export function fieldNamed(fields: readonly ResolvedField[], name: string): ResolvedField | undefined {
  return fields[fieldIndex(fields, name)]
}

// Get byte offset of a field within a compound type stored in memory. A field
// is found by name, or by position for a number (t.0, t.1).
export function fieldByteOffset(t: ResolvedType, field: string | number): number | null {
  const u = unwrap(t)
  if (u.kind === 'slice') {
    if (field === 'ptr') return 0
    if (field === 'len') return 4
    return null
  }
  if (u.kind === 'tuple') {
    const i = typeof field === 'number' ? (field < u.fields.length ? field : -1) : fieldIndex(u.fields, field)
    if (i < 0) return null
    return structLayout(u)?.offsets[i] ?? null
  }
  return null
}

// One wasm value of a type as it lies in linear memory: where it starts, and
// the scalar it is read and written as.
export interface MemoryPart {
  offset: number
  type: PrimitiveRT | PointerRT
}

// A value type in memory, as the scalars it flattens to, in the order of its
// wasm values (typeToWasm), at the offsets structLayout gives its fields, so
// they agree with byteSize and fieldByteOffset. Null for a type with no fixed
// size.
export function memoryParts(t: ResolvedType): MemoryPart[] | null {
  const u = unwrap(t)
  switch (u.kind) {
    case 'primitive': {
      const size = primitiveByteSize(u)
      if (size === null) return null
      // Wide integers are 64-bit limbs, least significant first.
      if (size > 8) return Array.from({ length: size / 8 }, (_, i) => ({ offset: i * 8, type: primitive('u64') }))
      return [{ offset: 0, type: u }]
    }
    case 'pointer':
      return [{ offset: 0, type: u }]
    case 'slice':
      return [
        { offset: 0, type: manyPointer(u.element, u.mutable) },
        { offset: 4, type: primitive('u32') },
      ]
    case 'tuple': {
      const layout = structLayout(u)
      if (layout === null) return null
      const parts: MemoryPart[] = []
      for (const [i, f] of u.fields.entries()) {
        const fieldParts = memoryParts(f.type)
        if (fieldParts === null) return null
        for (const p of fieldParts) parts.push({ offset: layout.offsets[i] + p.offset, type: p.type })
      }
      return parts
    }
    case 'array': {
      if (!isValueArray(u)) return null
      const elemParts = memoryParts(u.element)
      const stride = byteSize(u.element)
      if (elemParts === null || stride === null) return null
      return Array.from({ length: u.sizes?.[0] as number }, (_, i) =>
        elemParts.map((p) => ({ offset: i * stride + p.offset, type: p.type })),
      ).flat()
    }
    case 'void':
      return []
    default:
      return null
  }
}

// === Enums ===

// The wasm values a value of a type held by value is laid out in, in order:
// a number, a bool, a pointer or a function one; a slice two (ptr, then len);
// a wide integer its 64-bit limbs, least significant first; a struct or tuple
// its fields in turn, a fixed array its elements in turn; an enum its i32 tag, then its slots (enumSlots). Comptime types
// have none: they are given a concrete type before they are laid out.
export function wasmTypes(t: ResolvedType): string[] {
  const u = unwrap(t)
  switch (u.kind) {
    case 'primitive': {
      if (['i8', 'i16', 'u8', 'u16', 'i32', 'u32', 'bool'].includes(u.name)) return ['i32']
      if (u.name === 'i64' || u.name === 'u64') return ['i64']
      if (u.name === 'f32') return ['f32']
      if (u.name === 'f64') return ['f64']
      const size = primitiveByteSize(u)
      if (size !== null && size >= 16) return Array(size / 8).fill('i64')
      throw new Error(`Unknown primitive type: ${u.name}`)
    }
    case 'pointer':
      return ['i32']
    case 'slice':
      return ['i32', 'i32']
    case 'array':
      if (isValueArray(u)) {
        const elemTypes = wasmTypes(u.element)
        return Array(u.sizes[0]).fill(elemTypes).flat()
      }
      // Non-value arrays (many-pointer, framed) are pointers
      return ['i32']
    case 'tuple':
      return u.fields.flatMap((f) => wasmTypes(f.type))
    case 'func':
      return ['i32']
    case 'void':
      return []
    case 'enum':
      return ['i32', ...enumSlots(u)]
    case 'comptime_int':
      throw new Error('comptime_int should be concretized before codegen')
    case 'comptime_float':
      throw new Error('comptime_float should be concretized before codegen')
    default:
      throw new Error(`Unknown type kind: ${(u as ResolvedType).kind}`)
  }
}

const slotsOf = new WeakMap<EnumRT, string[]>()

// The slots of an enum in registers, after its i32 tag (reference 2.9). Each
// variant's payload is laid out as the struct of its fields would be
// (wasmTypes), and slot j holds the j-th wasm value of every variant whose
// list reaches j: its type is the one type those values have, else i64 where
// one of them is 64 bits, else i32 (i32s and f32s). So there are as many
// slots as the longest list, and a value is never moved to another slot.
export function enumSlots(e: EnumRT): string[] {
  const known = slotsOf.get(e)
  if (known) return known
  const lists = e.variants.map((v) => (v.fields ?? []).flatMap((f) => wasmTypes(f.type)))
  const count = lists.reduce((n, list) => Math.max(n, list.length), 0)
  const slots: string[] = []
  for (let j = 0; j < count; j++) {
    const at = new Set(lists.filter((list) => list.length > j).map((list) => list[j]))
    slots.push(at.size === 1 ? [...at][0] : at.has('i64') || at.has('f64') ? 'i64' : 'i32')
  }
  slotsOf.set(e, slots)
  return slots
}

// How a value of wasm type `from` goes into a slot of type `to`, and comes
// back out, bit for bit (reference 2.9): the instructions to wrap around it,
// innermost first. Empty where the two are one type.
export function slotConversion(from: string, to: string): { into: string[]; out: string[] } {
  if (from === to) return { into: [], out: [] }
  if (from === 'i32' && to === 'i64') return { into: ['i64.extend_i32_u'], out: ['i32.wrap_i64'] }
  if (from === 'f64' && to === 'i64') return { into: ['i64.reinterpret_f64'], out: ['f64.reinterpret_i64'] }
  if (from === 'f32' && to === 'i32') return { into: ['i32.reinterpret_f32'], out: ['f32.reinterpret_i32'] }
  if (from === 'f32' && to === 'i64') return { into: ['i32.reinterpret_f32', 'i64.extend_i32_u'], out: ['i32.wrap_i64', 'f32.reinterpret_i32'] }
  throw new Error(`no slot conversion from ${from} to ${to}`)
}

// The wasm values of a variant's payload, in order (its list), empty for a
// unit variant
export function variantValues(v: EnumVariantRT): string[] {
  return (v.fields ?? []).flatMap((f) => wasmTypes(f.type))
}

// An enum in memory (reference 2.9): its tag, the smallest unsigned integer
// that counts its variants (1 byte for up to 256, 2 for up to 65536, else 4),
// then the payload of the variant it holds, its fields packed as a struct's,
// then padding up to the largest payload. Null where a payload has no size.
export interface EnumLayout {
  tag: PrimitiveRT
  tagBytes: 1 | 2 | 4
  size: number
}

export function enumLayout(e: EnumRT): EnumLayout | null {
  const tagBytes = e.variants.length <= 256 ? 1 : e.variants.length <= 65536 ? 2 : 4
  let largest = 0
  for (const v of e.variants) {
    let size = 0
    for (const f of v.fields ?? []) {
      const n = byteSize(f.type)
      if (n === null) return null
      size += n
    }
    largest = Math.max(largest, size)
  }
  return { tag: primitive(tagBytes === 1 ? 'u8' : tagBytes === 2 ? 'u16' : 'u32'), tagBytes, size: tagBytes + largest }
}

// A variant as it lies in memory: the struct (tag: uN, fields...) of that
// variant, which a store of the variant writes and a load of it reads. Its
// padding is not part of it.
export function variantStruct(e: EnumRT, k: number): TupleRT {
  const layout = enumLayout(e)
  const tag = layout?.tag ?? primitive('u8')
  return tuple([{ name: null, type: tag }, ...(e.variants[k].fields ?? [])])
}

function comptimeIntFits(value: bigint, target: PrimitiveRT): boolean {
  const bounds = INT_BOUNDS[target.name]
  if (!bounds) return false
  if (value < bounds[0] || value > bounds[1]) return false
  // (where a number decides the value too, level 2, it may be another)
  if (target.max !== undefined && value >= (granted.level === 0 ? BigInt(target.max) : granted.level === 1 ? amountOf(target).most() : value + 1n)) return false
  return true
}

// The bytes of an element of a sequence, which has to have some: a [n]u8 may,
// whatever the number it is looked at with
export function elementSize(t: ResolvedType): number | null {
  return sizeOfElement(byteSize(t))
}
export function sizeOfElement(size: number | null): number | null {
  return size === 0 && granted.level > 0 ? 1 : size
}

// Get byte size of any type (returns null for dynamically-sized types like slices)
export function byteSize(t: ResolvedType): number | null {
  const u = unwrap(t)

  switch (u.kind) {
    case 'primitive':
      return primitiveByteSize(u)

    case 'pointer':
      // A pointer is 4 bytes in wasm32, a ?*T too
      return 4

    case 'slice':
      // Slices are fat pointers: ptr + len = 8 bytes in wasm32
      return 8

    case 'array': {
      // Only fixed arrays have known size
      if (!isValueArray(u)) return null
      const elemSize = byteSize(u.element)
      return elemSize === null ? null : u.sizes[0] * elemSize
    }

    case 'tuple':
      return structLayout(u)?.size ?? null

    case 'void':
      return 0

    case 'enum':
      return enumLayout(u)?.size ?? null

    default:
      return null
  }
}

// Data entries, literal cells and allocations start at a multiple of their
// type's alignment, up to 8 bytes (type-system 5.17)
export const MAX_ALIGN = 8

// Where a data entry or a literal cell of a type starts: at a multiple of
// its alignment, up to MAX_ALIGN
export function dataAlign(t: ResolvedType): number {
  return Math.min(alignOf(t), MAX_ALIGN)
}

// The alignment a value of a type wants in memory: a number's size, a wide
// one's too, 4 for a pointer or a slice, a struct's, an array's or an enum's
// widest part (reference 9.6). Each field of an extern struct starts at a
// multiple of it; a field of a packed struct starts where the one before it
// ends. `data name @ address` is placed at a multiple of it.
export function alignOf(t: ResolvedType): number {
  const u = unwrap(t)
  switch (u.kind) {
    case 'primitive':
      return primitiveByteSize(u) ?? 1
    case 'pointer':
    case 'slice':
    case 'func':
      return 4
    case 'array':
      return alignOf(u.element)
    case 'tuple':
      return u.fields.reduce((a, f) => Math.max(a, alignOf(f.type)), 1)
    case 'enum': {
      const layout = enumLayout(u)
      let align: number = layout?.tagBytes ?? 1
      for (const v of u.variants) for (const f of v.fields ?? []) align = Math.max(align, alignOf(f.type))
      return align
    }
    default:
      return 1
  }
}

// Rounds n up to a multiple of align
export function alignUp(n: number, align: number): number {
  return Math.ceil(n / align) * align
}

// Where each field of a struct starts in memory, and the struct's size: the
// one layout pass every offset is read from (reference 9.6). A struct is
// packed, each field starting where the one before it ends. An extern struct
// is laid out as wasm32's C lays it out: each field at the next multiple of
// its alignment, and the size rounded up to the struct's, so that in an
// array each element is aligned too. Null where a field has no size.
export interface StructLayout {
  offsets: number[]
  size: number
}

export function structLayout(t: TupleRT): StructLayout | null {
  const offsets: number[] = []
  let offset = 0
  for (const f of t.fields) {
    const size = byteSize(f.type)
    if (size === null) return null
    if (t.extern) offset = alignUp(offset, alignOf(f.type))
    offsets.push(offset)
    offset += size
  }
  return { offsets, size: t.extern ? alignUp(offset, alignOf(t)) : offset }
}

// Whether a value of type `from` in memory is, byte for byte, the same value
// of type `to`: what is copied as bytes. The same parts at the same offsets,
// whatever their ranges and the mut of their pointers; not where fields are
// in another order or a number is widened. Padding (an extern struct's, an
// enum's whose payloads differ in size) is no part of a value, and is moved
// along with it.
export function sameInMemory(from: ResolvedType, to: ResolvedType): boolean {
  const a = unwrap(from)
  const b = unwrap(to)
  if (a.kind !== b.kind) return false
  switch (a.kind) {
    case 'primitive':
      return byteSize(a) !== null && byteSize(a) === byteSize(b) && a.name.startsWith('f') === (b as PrimitiveRT).name.startsWith('f')
    case 'pointer':
    case 'slice':
      return true
    case 'array': {
      return isValueArray(a) && a.sizes[0] === (b as ArrayRT).sizes?.[0] && sameInMemory(a.element, (b as ArrayRT).element)
    }
    case 'tuple': {
      const { fields } = b as TupleRT
      const [x, y] = [structLayout(a), structLayout(b as TupleRT)]
      return !!x && !!y && x.size === y.size && a.fields.length === fields.length && a.fields.every((f, i) =>
        (f.name === fields[i].name || f.name === null || fields[i].name === null) && x.offsets[i] === y.offsets[i] && sameInMemory(f.type, fields[i].type))
    }
    case 'enum':
      return typeEquals(a, b) && byteSize(a) !== null
    default:
      return false
  }
}

// Whether a type has a layout C gives it too, and so can be a field of an
// extern struct: a number up to 64 bits or a bool, a pointer that is one
// address (*T, ?*T, [*]T, *[N]T, *[!]T), a slice (an address and a u32
// length, as C's (T *, size_t)), another extern struct, or a fixed array of
// these. Not an enum or a packed struct, which C has no layout for, nor a
// wider integer.
export function hasCLayout(t: ResolvedType): boolean {
  const u = unwrap(t)
  switch (u.kind) {
    case 'primitive':
      return (primitiveByteSize(u) ?? 16) <= 8
    case 'pointer':
    case 'slice':
      return true
    case 'array':
      return isValueArray(u) && hasCLayout(u.element)
    case 'tuple':
      return !!u.extern
    default:
      return false
  }
}

// The length of the array a pointer points to, where that is known: what a
// pointer to an array adds to become a slice
export function arrayLength(type: ResolvedType): number | null {
  const t = unwrap(type)
  const array = t.kind === 'pointer' ? unwrap(t.pointee) : null
  return array?.kind === 'array' && isValueArray(array) ? array.sizes[0] : null
}

// === Size of a type written out ===

// The most parts a type can have, written out in full: every name replaced by
// what it names, each field, element, pointer and number counted where it
// stands, and an array held by value counted once for each of its elements.
// Names let a type double at every level (type D2 = (a: D1, b: D1)), and an
// array held by value is that many values ([2][2][2]u8 is eight): what is
// done with a type written out (an instance key, the registers of a value)
// would then not fit in memory.
export const MAX_TYPE_PARTS = 1 << 16

// How many parts a type has, written out in full, counted once for each place
// it stands. A type that refers to itself is cut where it comes round, as
// canonicalKey cuts it. `counted` holds what is known already, so a type that
// names the same type many times is counted in a time of its own size.
//
// `byValue`: the type is held by value, as a parameter, a result, a variable
// or a global is, and a field or an element of one. It is then laid out in
// registers, an array [N]T as N of T (typeToWasm): N times what T counts.
// What a pointer or a slice points to is in memory, written out once whatever
// its length, and the parameters and results of a function type are held by
// value wherever the function type is.
export function typeParts(root: ResolvedType, counted: Map<ResolvedType, number> = new Map(), byValue = false): number {
  // A walk with a stack of its own: a type can be deeper than the call stack,
  // through names that each add a level (type T0 = (n: ?*T1), ...).
  type Frame = { t: ResolvedType; byValue: boolean; parts: readonly Part[]; next: number; n: number }
  const stack: Frame[] = []
  // What is known, and what is being counted, held by value and not
  const known = [counted, new Map<ResolvedType, number>()]
  const open = [new Set<ResolvedType>(), new Set<ResolvedType>()]
  const mode = (held: boolean) => (held ? 1 : 0)
  // The count of a type known already, or one cut where it comes round, or
  // null where it is to be counted from its parts (pushed)
  const enter = (t: ResolvedType, held: boolean): number | null => {
    const n = known[mode(held)].get(t)
    if (n !== undefined) return n
    if (open[mode(held)].has(t)) return 1
    open[mode(held)].add(t)
    const [parts, own] = partsOf(t, held)
    stack.push({ t, byValue: held, parts, next: 0, n: own })
    return null
  }
  // A count past any limit stays a number: it is only ever compared
  const add = (a: number, b: number) => Math.min(a + b, Number.MAX_SAFE_INTEGER)
  const first = enter(root, byValue)
  if (first !== null) return first
  for (;;) {
    const frame = stack[stack.length - 1]
    if (frame.next < frame.parts.length) {
      const part = frame.parts[frame.next]
      const n = enter(part.t, part.byValue)
      // Counted now, or when its frame is done (below)
      if (n === null) continue
      frame.n = add(frame.n, Math.min(n * part.times, Number.MAX_SAFE_INTEGER))
      frame.next++
      continue
    }
    stack.pop()
    open[mode(frame.byValue)].delete(frame.t)
    known[mode(frame.byValue)].set(frame.t, frame.n)
    if (stack.length === 0) return frame.n
    const parent = stack[stack.length - 1]
    const part = parent.parts[parent.next++]
    parent.n = add(parent.n, Math.min(frame.n * part.times, Number.MAX_SAFE_INTEGER))
  }
}

// A type a type is made of where it stands: whether it is held by value
// there, and how many times it is (an element of an array held by value)
type Part = { t: ResolvedType; byValue: boolean; times: number }

// The types a type is made of where it stands, and what it counts for itself:
// a name or a resolved reference is the type it names, and counts nothing.
function partsOf(t: ResolvedType, byValue: boolean): [readonly Part[], number] {
  const at = (type: ResolvedType, held = byValue, times = 1): Part => ({ t: type, byValue: held, times })
  switch (t.kind) {
    case 'named':
      return [[at(t.type)], 0]
    case 'forward_ref':
      return t.target ? [[at(t.target)], 0] : [[], 1]
    case 'pointer':
      return [[at(t.pointee, false)], 1]
    case 'slice':
      return [[at(t.element, false)], 1]
    case 'array': {
      // Held by value, an array of one known length is its elements (none
      // still writes its element out once). Any other is held as a pointer.
      const length = isValueArray(t) ? t.sizes[0] : null
      return [[byValue && length !== null ? at(t.element, true, Math.max(length, 1)) : at(t.element, false)], 1]
    }
    case 'tuple':
      return [t.fields.map((f) => at(f.type)), 1]
    case 'func':
      return [[...t.params, ...t.returns].map((f) => at(f.type, true)), 1]
    case 'enum':
      // The enum counts 1, each variant 1, and each payload field what its
      // type counts, as a struct's field does.
      return [t.variants.flatMap((v) => (v.fields ?? []).map((f) => at(f.type))), 1 + t.variants.length]
    default:
      return [[], 1]
  }
}

// === Registers of a value ===

// What an engine takes of one wasm function (the limits of the WebAssembly JS
// API, which every engine shares): 1000 parameters, 1000 results, and as many
// results of a block (an if that has a value); 50000 locals, its
// parameters among them; a body of 7654321 bytes.
export const MAX_PARAM_REGISTERS = 1000
export const MAX_RESULT_REGISTERS = 1000
export const MAX_FUNCTION_REGISTERS = 50000
// And of one wasm module: 1000000 globals, 100000 imports, 100000 exports.
export const MAX_MODULE_GLOBALS = 1000000
export const MAX_MODULE_IMPORTS = 100000
export const MAX_MODULE_EXPORTS = 100000

// How many wasm values a value of a type held by value is laid out in, as
// typeToWasm lays it out ([N]T is N times T, a slice two, a pointer one),
// counted without writing them out: [1073741824]u8 is a number, not a list.
// `memo` holds the counts known already. A count past any limit stays a
// number: it is only ever compared and added.
export function typeRegisters(t: ResolvedType, memo: Map<ResolvedType, number> = new Map(), open: Set<ResolvedType> = new Set()): number {
  const known = memo.get(t)
  if (known !== undefined) return known
  // A type held by value cannot hold itself; one that does (an error said
  // elsewhere) is cut where it comes round.
  if (open.has(t)) return 1
  open.add(t)
  const of = (type: ResolvedType) => typeRegisters(type, memo, open)
  const times = (n: number, each: number) => Math.min(n * each, Number.MAX_SAFE_INTEGER)
  let n: number
  switch (t.kind) {
    case 'named':
      n = of(t.type)
      break
    case 'forward_ref':
      n = t.target ? of(t.target) : 1
      break
    case 'primitive': {
      const size = primitiveByteSize(t)
      n = size !== null && size >= 16 ? size / 8 : 1
      break
    }
    case 'slice':
      n = 2
      break
    case 'array':
      // A value array is its elements; any other is held as a pointer.
      n = isValueArray(t) ? times(t.sizes[0], of(t.element)) : 1
      break
    case 'tuple':
      n = t.fields.reduce((sum, f) => Math.min(sum + of(f.type), Number.MAX_SAFE_INTEGER), 0)
      break
    case 'void':
      n = 0
      break
    case 'enum':
      // The tag, then the slots (enumSlots)
      n = 1 + enumSlots(t).length
      break
    default:
      // A pointer, a function (a table index), a number not yet given a type
      n = 1
  }
  open.delete(t)
  memo.set(t, n)
  return n
}

// Two types for one message, each as it is shown, and where the two would read
// alike but are not the same type (two modules' Id, one an i32 and the other
// a u64), each with what it stands for: Id (i32) and Id (u64).
export function shownApart(a: ResolvedType, b: ResolvedType): [string, string] {
  const [sa, sb] = [typeToString(a), typeToString(b)]
  if (sa !== sb || typeEquals(a, b)) return [sa, sb]
  const standsFor = (t: ResolvedType, shown: string): string => {
    const u = unwrap(t)
    const plain = u.kind === 'enum' ? enumText(u) : typeToString(u)
    return plain === shown ? shown : `${shown} (${plain})`
  }
  return [standsFor(a, sa), standsFor(b, sb)]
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
const paramIds = new WeakMap<object, number>()
let paramCount = 0
export function canonicalKey(t: ResolvedType, open: readonly { name: string; depth: number }[] = [], depth = 0): string {
  const inner = (type: ResolvedType) => canonicalKey(type, open, depth + 1)
  const fields = (fs: ResolvedField[], names: boolean) =>
    fs.map((f) => (names && f.name ? `${f.name}:${inner(f.type)}` : inner(f.type))).join(',')
  switch (t.kind) {
    case 'named':
    case 'forward_ref': {
      // (a name around the same name is that name, used where it is
      // declared: RopeId as a parameter's type is the brand RopeId, no
      // reference to itself)
      if (t.kind === 'named' && !t.brand && t.type.kind === 'named' && t.type.name === t.name) return canonicalKey(t.type, open, depth)
      const back = open.find((o) => o.name === t.name)
      if (back) return `@${back.depth}`
      // A resolved forward reference is the type it names: its target is
      // that type under its name.
      if (t.kind === 'forward_ref') return t.target ? canonicalKey(t.target, open, depth) : `@${t.name}`
      const body = canonicalKey(t.type, [...open, { name: t.name, depth }], depth)
      return t.brand ? `${body}~${t.brand.key}` : body
    }
    case 'primitive':
      return t.max !== undefined ? `${t.name}#${t.max}` : t.name
    case 'pointer': {
      const opt = t.optional ? '?' : ''
      const mut = t.mutable ? 'mut ' : ''
      if (t.pointee.kind === 'array' && t.pointee.sizes === null) {
        return `${opt}[*]${mut}${inner(t.pointee.element)}`
      }
      return `${opt}*${mut}${inner(t.pointee)}`
    }
    case 'slice':
      return `${t.optional ? '?' : ''}[]${t.mutable ? 'mut ' : ''}${inner(t.element)}`
    case 'array':
      // An array of unknown length is only ever what a many-pointer points to,
      // and is written with it above. By itself it must not read as one.
      return `[${t.sizes === null ? '...' : t.sizes[0]}]${inner(t.element)}`
    case 'tuple': {
      return unrolled(t, open, depth) ?? `${t.extern ? 'extern' : ''}(${fields(t.fields, true)})`
    }
    case 'void':
      return '()'
    case 'func':
      // The names of parameters and results are not part of a function's
      // type: (x: i32) -> i32 and (y: i32) -> i32 take the same functions.
      return `(${fields(t.params, false)})->(${fields(t.returns, false)})`
    case 'enum': {
      const same = unrolled(t, open, depth)
      if (same) return same
      // Its structure: the variants, their names and payloads, in order
      // (enum(Red,Rgb(r:u8,g:u8,b:u8))). Its name is not part of it.
      return `enum(${t.variants.map((v) => (v.fields === null ? v.name : `${v.name}(${fields(v.fields, true)})`)).join(',')})`
    }
    case 'param':
      // One generic's parameter, apart from another's of the name
      return `${t.name}'${paramIds.get(t.of as object) ?? paramIds.set(t.of as object, ++paramCount).get(t.of as object)}`
    default:
      throw new Error(`not a concrete type: ${t.kind}`)
  }
}

// A type that refers to itself, written out one level or more
// ((next: ?*Node, v: u32) for Node), is that type: the named type inside it
// that it equals, keyed as that type is. Not the body of a name being keyed,
// which is that name already (#272).
function unrolled(t: ResolvedType, open: readonly { name: string; depth: number }[], depth: number): string | null {
  const names: (ResolvedType & { kind: 'named' })[] = []
  const walk = (u: ResolvedType): void => {
    if (u.kind === 'named') {
      if (!names.includes(u)) names.push(u)
    } else if (u.kind === 'forward_ref') {
      if (u.target) walk(u.target)
    } else if (u.kind === 'pointer') {
      walk(u.pointee)
    } else if (u.kind === 'slice' || u.kind === 'array') {
      walk(u.element)
    } else if (u.kind === 'tuple') {
      for (const f of u.fields) walk(f.type)
    } else if (u.kind === 'enum') {
      for (const v of u.variants) for (const f of v.fields ?? []) walk(f.type)
    } else if (u.kind === 'func') {
      for (const f of [...u.params, ...u.returns]) walk(f.type)
    }
  }
  walk(t)
  for (const n of names) {
    if (!typeEquals(t, n)) continue
    // The body of a name being keyed is that name already: its key would
    // be a reference back to itself.
    const key = canonicalKey(n, open, depth)
    if (key !== `@${depth}`) return key
  }
  return null
}

// A canonicalKey made legal inside a WAT identifier. Distinct keys stay
// distinct: a replacement is a character canonicalKey does not produce where
// the replaced one stands, and the two brackets, which share one, never nest,
// so the first of each pair is the opening one.
export function watSafe(key: string): string {
  const subst: Record<string, string> = { ' ': '.', '(': '<', ')': '>', ',': '|', '[': "'", ']': "'" }
  return key.replaceAll('->', '=>').replace(/[ (),[\]]/g, (c) => subst[c])
}

/**
 * Flatten a type to WASM types with field suffixes.
 * For slices: ['ptr', 'len']
 * For tuples: field names or indices
 * Returns pairs of [suffix, wasmType]
 */
export function flattenType(t: ResolvedType): Array<{ suffix: string; wasmType: string }> {
  const u = unwrap(t)

  switch (u.kind) {
    case 'slice':
      // Slices have ptr and len fields
      return [
        { suffix: 'ptr', wasmType: 'i32' },
        { suffix: 'len', wasmType: 'i32' },
      ]

    case 'array':
      if (isValueArray(u)) {
        const n = u.sizes[0]
        const nested = flattenType(u.element)
        return Array.from({ length: n }, (_, i) => {
          if (nested.length === 1 && nested[0].suffix === '') {
            return { suffix: String(i), wasmType: nested[0].wasmType }
          }
          return nested.map(f => ({
            suffix: `${i}_${f.suffix}`,
            wasmType: f.wasmType,
          }))
        }).flat()
      }
      return [{ suffix: '', wasmType: 'i32' }]

    case 'tuple':
      // Flatten all fields
      return u.fields.flatMap((f, i) => {
        const fieldSuffix = f.name ?? String(i)
        const nested = flattenType(f.type)
        if (nested.length === 1 && nested[0].suffix === '') {
          return [{ suffix: fieldSuffix, wasmType: nested[0].wasmType }]
        }
        return nested.map((n) => ({
          suffix: n.suffix ? `${fieldSuffix}_${n.suffix}` : fieldSuffix,
          wasmType: n.wasmType,
        }))
      })

    case 'pointer':
      return [{ suffix: '', wasmType: 'i32' }]

    case 'enum': {
      // Its tag, then its slots by number; one of unit variants only is its
      // tag alone, named as the variable is.
      const slots = enumSlots(u)
      if (slots.length === 0) return [{ suffix: '', wasmType: 'i32' }]
      return [{ suffix: 'tag', wasmType: 'i32' }, ...slots.map((wt, i) => ({ suffix: String(i), wasmType: wt }))]
    }

    default: {
      const types = wasmTypes(t)
      if (types.length === 1) {
        return [{ suffix: '', wasmType: types[0] }]
      }
      return types.map((wt, i) => ({ suffix: String(i), wasmType: wt }))
    }
  }
}

// How the wasm values of a multi-value type are told apart in names: a
// variable s of type []u8 is s_ptr and s_len.
export function flatSuffixes(type: ResolvedType): string[] {
  const flat = flattenType(type)
  if (flat.length === 1) return ['']
  return flat.map((f, i) => `_${f.suffix || i}`)
}
