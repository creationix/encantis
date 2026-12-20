// =============================================================================
// A type as a module writes it: what the editor shows for a name bound with
// no type written (its inlay hint, its hover), which written there means the
// same type
// =============================================================================

import { isConcreteType } from './checker'
import { brandOf, canonicalKey, isOptional, named, type ResolvedType, typeToString, unwrap, unwrapOptional } from './types'

// What a module has names for: the types it declares or imports, as they
// are declared (with the functions their applications are given), the
// applications of generic types it writes (Box(Local)), by how they read,
// and how it writes an application made anywhere (null: it can't)
export interface ModuleNames {
  types: Iterable<[string, ResolvedType]>
  applied: Iterable<[string, ResolvedType]>
  application: (type: ResolvedType, write: (type: ResolvedType) => string) => string | null
}

// How a type is written by the names a module has for it. A struct or an
// enum the module names (a type it declares, a generic type applied:
// Vec(Cell)) is written by that name, also behind a pointer, in a slice, an
// array or a field: by the one name that fits it, or by its own or the
// first of several that are one type. An application given functions,
// Set(K, hash, eq), is a type of its own: it is written by a name that is
// it, never by one only its fields fit. An alias of anything else (type
// Index = u32) is not used for it, and no name of another module is: a
// struct or an enum this module has no name for is written out.
export function writer(module: ModuleNames): (type: ResolvedType) => string {
  const names = new Map<string, Set<string>>()
  // (the names of types given functions, or holding one that is: a plain
  // struct of their fields is none of them)
  const branded = new Set<string>()
  const aliases: [string, ResolvedType][] = []
  const add = (name: string, type: ResolvedType) => {
    if (holdsBrand(type)) {
      branded.add(name)
      aliases.push([name, type])
    }
    const shape = unwrap(type)
    if (shape.kind !== 'tuple' && shape.kind !== 'enum') return
    const key = shapeKey(shape)
    names.set(key, (names.get(key) ?? new Set()).add(name))
  }
  for (const [name, type] of module.types) add(name, type)
  for (const [name, type] of module.applied) add(name, type)
  // The type with each part that a name of the module fits under that name:
  // the part itself, or what a pointer, a slice, an array or a field holds
  const local = (type: ResolvedType, seen: Set<ResolvedType>): ResolvedType => {
    const brand = holdsBrand(type)
    if (brand) {
      // (the same type with each function where it is: a key of it, as
      // typeEquals takes a plain struct for any application of its fields)
      const key = canonicalKey(type)
      const alias = aliases.find(([, t]) => canonicalKey(t) === key)
      if (alias) return named(alias[0], unwrap(type))
      // (or an optional of one: ?P for a ?Ptr(u32, hash))
      const some = isOptional(type) ? canonicalKey(unwrapOptional(type)) : null
      const of = some && aliases.find(([, t]) => canonicalKey(t) === some)
      if (of) return named(`?${of[0]}`, unwrap(type))
    }
    const shape = unwrap(type)
    const candidates = brand ? [] : [...(names.get(shapeKey(shape)) ?? [])].filter((c) => !branded.has(c))
    const own = type.kind === 'named' && candidates.includes(type.name) ? type.name : candidates[0]
    if (own) return named(own, shape)
    const applied = module.application(type, write)
    if (applied) return named(applied, shape)
    if (seen.has(shape)) return type
    seen.add(shape)
    switch (shape.kind) {
      case 'pointer':
        return { ...shape, pointee: local(shape.pointee, seen) }
      case 'slice':
      case 'array':
        return { ...shape, element: local(shape.element, seen) }
      case 'tuple':
        return { ...shape, fields: shape.fields.map((f) => ({ ...f, type: local(f.type, seen) })) }
      case 'func':
        return {
          ...shape,
          params: shape.params.map((f) => ({ ...f, type: local(f.type, seen) })),
          returns: shape.returns.map((f) => ({ ...f, type: local(f.type, seen) })),
        }
      default:
        return structure(type)
    }
  }
  const write = (type: ResolvedType) => typeToString(local(type, new Set()), { written: true })
  return write
}

// Whether a type is or holds an application of a generic type given
// functions, behind a pointer, in a slice, an array, a field or a function's
// parameter or result
export function holdsBrand(type: ResolvedType, seen = new Set<ResolvedType>()): boolean {
  if (seen.has(type)) return false
  seen.add(type)
  if (brandOf(type)) return true
  const u = unwrap(type)
  if (u.kind === 'pointer') return holdsBrand(u.pointee, seen)
  if (u.kind === 'slice' || u.kind === 'array') return holdsBrand(u.element, seen)
  if (u.kind === 'func') return [...u.params, ...u.returns].some((f) => holdsBrand(f.type, seen))
  return u.kind === 'tuple' && u.fields.some((f) => holdsBrand(f.type, seen))
}

// The same for two types that are one type, whatever they are called, also
// where they refer to themselves ((next: ?*Node) and (next: ?*Link)). A
// literal's type has no key, and is none that a name is for.
function shapeKey(shape: ResolvedType): string {
  return isConcreteType(shape) ? canonicalKey(shape) : typeToString(structure(shape))
}

// A type with no names left in it, at any depth. A type that refers to itself (type Node =
// (next: ?*Node)) keeps the reference, which is written by its name.
function structure(type: ResolvedType, seen = new Set<ResolvedType>()): ResolvedType {
  let t = type
  while (t.kind === 'named') t = t.type
  if (seen.has(t)) return t
  seen.add(t)
  switch (t.kind) {
    case 'pointer':
      return { ...t, pointee: structure(t.pointee, seen) }
    case 'slice':
    case 'array':
      return { ...t, element: structure(t.element, seen) }
    case 'tuple':
      return { ...t, fields: t.fields.map((f) => ({ ...f, type: structure(f.type, seen) })) }
    case 'enum':
      return { ...t, name: undefined, variants: t.variants.map((v) => ({ ...v, fields: v.fields?.map((f) => ({ ...f, type: structure(f.type, seen) })) ?? null })) }
    case 'func':
      return {
        ...t,
        params: t.params.map((f) => ({ ...f, type: structure(f.type, seen) })),
        returns: t.returns.map((f) => ({ ...f, type: structure(f.type, seen) })),
      }
    default:
      return t
  }
}
