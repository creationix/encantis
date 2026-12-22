/** biome-ignore-all lint/style/noNonNullAssertion: this is a test, it's fine */
import { runTestsOfSource } from './test-utils'
import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import { isConcreteType, typecheck, typecheckProgram, typeKey, type TypeCheckResult } from './checker'
import { parse } from './parser'
import { parseType as parseTypeLib } from './type-lib'
import {
  comptimeFloat,
  comptimeInt,
  field,
  func,
  array,
  slice,
  named,
  pointer,
  primitive,
  tuple,
  typeAssignable,
  typeAssignResult,
  typeToString,
  VOID,
  type ResolvedType,
} from './types'

// Helper to parse and typecheck a module
function checkModule(source: string): TypeCheckResult {
  const result = parse(source)
  if (result.errors.length > 0) {
    throw new Error(`Parse error: ${result.errors[0].message}`)
  }
  return typecheck(result.module!)
}

// Helper to get the type of an expression/pattern at a specific offset
// kind defaults to 'IdentPattern' since most tests check variable types
function typeAt(result: TypeCheckResult, offset: number, kind: string = 'IdentPattern'): string | undefined {
  const type = result.types.get(typeKey(offset, kind))
  return type ? typeToString(type) : undefined
}

describe('type inference', () => {
  describe('let statements', () => {
    test('let with explicit type and comptime int', () => {
      const result = checkModule(`
        func main() {
          let a: i32 = 4
        }
      `)
      expect(result.errors).toHaveLength(0)
    })

    test('let with explicit type rejects incompatible value', () => {
      const result = checkModule(`
        func main() {
          let a: u8 = 256
        }
      `)
      expect(result.errors).toHaveLength(1)
      expect(result.errors[0].message).toContain('cannot assign')
    })

    test('let infers i32 for small comptime int', () => {
      const result = checkModule(`
        func main() {
          let a = 42
        }
      `)
      expect(result.errors).toHaveLength(0)
      // Check that 'a' has type i32 (find its offset)
      const aOffset = result.symbolDefOffsets.get('a')
      if (aOffset !== undefined) {
        const aType = result.types.get(typeKey(aOffset, 'IdentPattern'))
        expect(aType).toBeDefined()
        expect(typeToString(aType!)).toBe('i32')
      }
    })

    test('an unannotated integer must fit i32', () => {
      const result = checkModule('func main() { let big = 9999999999 }')
      expect(result.errors.map(e => e.message)).toEqual(["9999999999 doesn't fit i32: write the type it is used as, 9999999999:i64 or 9999999999:u64"])
    })

    test('let infers f64 for float literal', () => {
      const result = checkModule(`
        func main() {
          let f = 3.14
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('f')
      if (offset !== undefined) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        expect(type).toBeDefined()
        expect(typeToString(type!)).toBe('f64')
      }
    })

    test('let allows f32 for float literal with annotation', () => {
      const result = checkModule(`
        func main() {
          let f: f32 = 3.14
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('f')
      if (offset !== undefined) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        expect(type).toBeDefined()
        expect(typeToString(type!)).toBe('f32')
      }
    })
  })

  describe('type annotations on expressions', () => {
    test('100:u8 is valid', () => {
      const result = checkModule(`
        func main() {
          let x = 100:u8
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('x')
      if (offset !== undefined) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        expect(type).toBeDefined()
        expect(typeToString(type!)).toBe('u8')
      }
    })

    test('256:u8 is rejected (overflow)', () => {
      const result = checkModule(`
        func main() {
          let x = 256:u8
        }
      `)
      expect(result.errors).toHaveLength(1)
      expect(result.errors[0].message).toContain('cannot assign')
    })

    test('(-1):u32 is rejected (negative to unsigned)', () => {
      const result = checkModule(`
        func main() {
          let x = (-1):u32
        }
      `)
      expect(result.errors).toHaveLength(1)
      expect(result.errors[0].message).toContain('cannot assign')
    })

    test('3.14:f32 is valid', () => {
      const result = checkModule(`
        func main() {
          let x = 3.14:f32
        }
      `)
      expect(result.errors).toHaveLength(0)
    })
  })

  describe('function calls', () => {
    test('string literal to []u8 (slice) parameter', () => {
      const result = checkModule(`
        import "test" "log" func log(s: []u8)
        func main() {
          log("hello")
        }
      `)
      expect(result.errors).toHaveLength(0)
    })

    test('string literal to []u8 (slice) parameter', () => {
      const result = checkModule(`
        import "test" "log" func log(s: []u8)
        func main() {
          log("hello")
        }
      `)
      expect(result.errors).toHaveLength(0)
    })

    test('comptime int coerces to parameter type', () => {
      const result = checkModule(`
        import "test" "process" func process(n: i64)
        func main() {
          process(42)
        }
      `)
      expect(result.errors).toHaveLength(0)
    })

    test('argument type mismatch is rejected', () => {
      const result = checkModule(`
        import "test" "process" func process(n: u8)
        func main() {
          process(256)
        }
      `)
      expect(result.errors).toHaveLength(1)
      expect(result.errors[0].message).toContain('argument 1')
    })

    test('integer widening in function call', () => {
      const result = checkModule(`
        import "test" "process" func process(n: i64)
        func main() {
          let x: i32 = 10
          process(x)
        }
      `)
      expect(result.errors).toHaveLength(0)
    })

    test('narrowing in function call is rejected', () => {
      const result = checkModule(`
        import "test" "process" func process(n: i32)
        func main() {
          let x: i64 = 10
          process(x)
        }
      `)
      expect(result.errors).toHaveLength(1)
      expect(result.errors[0].message).toContain('cannot assign')
    })
  })

  describe('array literals', () => {
    test('array literal with annotation gets concrete type', () => {
      const result = checkModule(`
        func main() {
          let arr:*[3]i32 = &[1, 2, 3]
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('arr')
      if (offset !== undefined) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        expect(type).toBeDefined()
        expect(typeToString(type!)).toBe('*[3]i32')
      }
    })

    test('unannotated array literal gets inferred length', () => {
      const result = checkModule(`
        func main() {
          let arr = [1, 2, 3]
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('arr')
      if (offset !== undefined) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        expect(type).toBeDefined()
        // Without annotation, array literal concretizes to value array [N]T
        expect(typeToString(type!)).toBe('[3]i32')
      }
    })

    test('empty array literal requires annotation', () => {
      const result = checkModule(`
        func main() {
          let arr = []
        }
      `)
      expect(result.errors).toHaveLength(1)
      expect(result.errors[0].message).toContain('cannot infer')
    })

    test('array element overflow is caught', () => {
      const result = checkModule(`
        func main() {
          let arr:*[4]u8 = &[1, 10, 100, 1000]
        }
      `)
      expect(result.errors).toHaveLength(1)
      expect(result.errors[0].message).toContain('cannot assign')
    })
  })

  describe('array and string layouts', () => {
    test('string literal without annotation gets concrete length', () => {
      const result = checkModule(`
        func main() {
          let s = "hello"
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('s')
      if (offset) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        // Without annotation, string literal gets *[N]u8 (pointer to N-byte array)
        expect(typeToString(type!)).toBe('*[5]u8')
      }
    })

    test('nested array without annotation gets inferred lengths', () => {
      const result = checkModule(`
        func main() {
          let arr = ["hello", "world"]
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('arr')
      if (offset) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        // Outer: array of 2 elements, inner: *[5]u8 pointer to 5-byte string
        expect(typeToString(type!)).toBe('[2]*[5]u8')
      }
    })

    // TODO: String literal coercion to *[!]u8 and *[5]u8 needs semantic work
    test.skip('explicit type annotation is preserved', () => {
      const result = checkModule(`
        func main() {
          let a: *[!]u8 = "hello"
          let b: *[5]u8 = "world"
        }
      `)
      expect(result.errors).toHaveLength(0)
      const aOffset = result.symbolDefOffsets.get('a')
      const bOffset = result.symbolDefOffsets.get('b')
      if (aOffset && bOffset) {
        expect(typeToString(result.types.get(typeKey(aOffset, 'IdentPattern'))!)).toBe('*[!]u8')
        expect(typeToString(result.types.get(typeKey(bOffset, 'IdentPattern'))!)).toBe('*[5]u8')
      }
    })

    test('explicit []u8 annotation is preserved (not replaced with length)', () => {
      const result = checkModule(`
        func main() {
          let s: []u8 = "hello"
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('s')
      if (offset) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        // Explicit []u8 annotation should be preserved
        expect(typeToString(type!)).toBe('[]u8')
      }
    })

    test('nested array without annotation gets inferred lengths', () => {
      const result = checkModule(`
        func main() {
          let arr = ["hello", "world"]
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('arr')
      if (offset) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        // Outer: array of 2 elements, inner: *[5]u8 pointer to 5-byte string
        expect(typeToString(type!)).toBe('[2]*[5]u8')
      }
    })

    // TODO: String literal coercion to *[!]u8 and *[5]u8 needs semantic work
    test.skip('explicit type annotation is preserved', () => {
      const result = checkModule(`
        func main() {
          let a: *[!]u8 = "hello"
          let b: *[5]u8 = "world"
        }
      `)
      expect(result.errors).toHaveLength(0)
      const aOffset = result.symbolDefOffsets.get('a')
      const bOffset = result.symbolDefOffsets.get('b')
      if (aOffset && bOffset) {
        expect(typeToString(result.types.get(typeKey(aOffset, 'IdentPattern'))!)).toBe('*[!]u8')
        expect(typeToString(result.types.get(typeKey(bOffset, 'IdentPattern'))!)).toBe('*[5]u8')
      }
    })

    test('explicit []u8 annotation is preserved (not replaced with length)', () => {
      const result = checkModule(`
        func main() {
          let s: []u8 = "hello"
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('s')
      if (offset) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        // Explicit []u8 annotation should be preserved
        expect(typeToString(type!)).toBe('[]u8')
      }
    })

    // TODO: String literal coercion to *[_]u8 needs semantic work
    test.skip('*[_]u8 annotation gets filled in with concrete length', () => {
      const result = checkModule(`
        func main() {
          let s: *[_]u8 = "hello"
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('s')
      if (offset) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        // *[_]u8 should be filled in with actual length
        expect(typeToString(type!)).toBe('*[5]u8')
      }
    })
  })
})

// Parse type with extended syntax for testing: Name=underlying for an alias,
// and int(N) and float(N) for the type of a constant, which no source writes
function parseType(s: string): ResolvedType {
  s = s.trim()

  const constant = /^(int|float)\((.*)\)$/.exec(s)
  if (constant) return constant[1] === 'int' ? comptimeInt(BigInt(constant[2])) : comptimeFloat(Number(constant[2]))
  // A tuple that holds the type of a constant: (x:int(1), y:int(2))
  if (s.startsWith('(') && /\b(int|float)\(/.test(s)) {
    const parts = s.slice(1, -1).split(/,\s*(?![^()]*\))/)
    return tuple(parts.map((part) => {
      const named = /^([a-z_]\w*)\s*:\s*(.*)$/.exec(part.trim())
      return named ? field(named[1], parseType(named[2])) : field(null, parseType(part))
    }))
  }

  // Named type: Name=underlying
  if (s.includes('=')) {
    const eqIdx = s.indexOf('=')
    const typeName = s.slice(0, eqIdx).trim()
    const underlying = s.slice(eqIdx + 1).trim()
    return named(typeName, parseType(underlying))
  }

  // Use grammar-based parser for everything else
  return parseTypeLib(s)
}

describe('typeAssignable', () => {
  // Table-driven tests: [target, source, expected]
  const cases: [string, string, boolean][] = [
    // Exact matches
    ['i32', 'i32', true],
    ['u8', 'u8', true],
    ['f64', 'f64', true],
    ['bool', 'bool', true],

    // Primitive mismatches
    ['i32', 'u32', false],
    ['i32', 'i64', false],
    ['f32', 'f64', false],
    ['i32', 'bool', false],

    // Comptime int coercion
    ['i32', 'int(42)', true],
    ['i64', 'int(42)', true],
    ['u8', 'int(255)', true],
    ['u8', 'int(256)', false], // overflow
    ['i8', 'int(127)', true],
    ['i8', 'int(128)', false], // overflow
    ['i8', 'int(-128)', true],
    ['i8', 'int(-129)', false], // underflow
    ['u32', 'int(-1)', false], // negative to unsigned

    // Comptime float coercion
    ['f32', 'float(3.14)', true],
    ['f64', 'float(3.14)', true],
    ['i32', 'float(3.14)', false],

    // Slice compatibility
    ['[]u8', '[]u8', true],
    // TODO: *[N]u8 -> []u8 coercion needs semantic work (pointer-to-array vs slice)
    // ['[]u8', '*[10]u8', true], // fixed size to slice
    // ['[]u8', '*[!]u8', true], // null-term to slice is ok

    // Array size must match
    ['*[10]u8', '*[10]u8', true],
    ['*[10]u8', '*[5]u8', false],
    // ['*[10]u8', '[]u8', false], // TODO: needs semantic work

    // Null-terminated / framing specifier coercion
    ['*[!]u8', '*[!]u8', true],
    // ['*[!]u8', '[]u8', false], // TODO: needs semantic work
    // ['*[!]u8', '*[10]u8', true], // TODO: sized array can coerce to framing type

    // Tuple coercion
    ['(x:i32, y:i32)', '(x:int(1), y:int(2))', true],
    ['(i32, i32)', '(int(1), int(2))', true],
    ['(x:i32, y:i32)', '(x:i32, y:i64)', false], // field type mismatch
    ['(x:i32, y:i32)', '(a:i32, b:i32)', false], // field name mismatch
    ['(i32, i32)', '(i32)', false], // field count mismatch

    // Named types (aliases)
    ['Point=(x:i32, y:i32)', '(x:int(1), y:int(2))', true],
    ['i32', 'Index=i32', true], // alias unwraps

    // Pointers
    ['*i32', '*i32', true],
    ['*i32', '*i64', false],

    // Integer widening (implicit, generates extend instruction)
    ['i16', 'i8', true],
    ['i32', 'i8', true],
    ['i64', 'i8', true],
    ['i32', 'i16', true],
    ['i64', 'i16', true],
    ['i64', 'i32', true],

    // Unsigned widening
    ['u16', 'u8', true],
    ['u32', 'u8', true],
    ['u64', 'u8', true],
    ['i16', 'u8', true], // u8 fits in i16
    ['i32', 'u8', true],
    ['i64', 'u8', true],
    ['i32', 'u16', true], // u16 fits in i32
    ['i64', 'u16', true],
    ['i64', 'u32', true], // u32 fits in i64

    // Float widening
    ['f64', 'f32', true],

    // Changing numeric kind always takes a cast
    ['f32', 'i8', false],
    ['f32', 'u16', false],
    ['f32', 'i32', false],
    ['f64', 'i32', false],
    ['f64', 'u32', false],
    ['f64', 'i64', false],
    ['f64', 'u64', false],
    ['i32', 'f32', false], // never the other way
    ['f32', 'int(16777216)', false],
    ['f32', 'int(16777217)', false],
    ['f64', 'int(9007199254740992)', false],
    ['f64', 'int(9007199254740993)', false],

    // A constant integer is no address, and no none: none is written none
    ['*u8', 'int(0)', false],
    ['*u8', 'int(256)', false],
    ['?*u8', 'int(0)', false],
    ['?*u8', 'int(5)', false],
    ['[]u8', 'int(0)', false],
    ['?[]u8', 'int(0)', false],
    // A pointer becomes a ?*T, never the other way
    ['?*u8', '*u8', true],
    ['?*u8', '*mut u8', true],
    ['*u8', '?*u8', false],
    ['?[]u8', '[]mut u8', true],

    // A pointer becomes a slice by itself only when it knows its length
    ['[]u8', '*[10]u8', true],
    ['[]u8', '[*]u8', false],
    ['[]u8', '*[!]u8', false],

    // Narrowing is NOT implicit
    ['i8', 'i16', false],
    ['i16', 'i32', false],
    ['i32', 'i64', false],
    ['u8', 'u16', false],
    ['f32', 'f64', false],

    // Cross-signed narrowing not allowed
    ['u8', 'i8', false], // i8 can be negative
    ['u16', 'i16', false],
    ['i8', 'u8', false], // u8 can exceed i8 max
  ]

  for (const [target, source, expected] of cases) {
    test(`${source} -> ${target} = ${expected}`, () => {
      const t = parseType(target)
      const s = parseType(source)
      expect(typeAssignable(t, s)).toBe(expected)
    })
  }
})

describe('typeAssignResult', () => {
  // Helper to check result
  const check = (target: string, source: string) => {
    const t = parseType(target)
    const s = parseType(source)
    return typeAssignResult(t, s)
  }

  describe('lossless + reinterpretable', () => {
    test('exact match', () => {
      const r = check('i32', 'i32')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossless')
        expect(r.reinterpret).toBe(true)
      }
    })

    test('slice coercion', () => {
      // Slice to pointer-to-array coercion is now supported
      const r = check('[]u8', '*[10]u8')
      expect(r.compatible).toBe(true)
    })
  })

  describe('lossless + not reinterpretable', () => {
    test('comptime int to concrete', () => {
      const r = check('i32', 'int(42)')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossless')
        expect(r.reinterpret).toBe(false)
      }
    })

    test('integer widening', () => {
      const r = check('i64', 'i32')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossless')
        expect(r.reinterpret).toBe(false)
      }
    })

    test('float widening', () => {
      const r = check('f64', 'f32')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossless')
        expect(r.reinterpret).toBe(false)
      }
    })
  })

  describe('lossy + reinterpretable (type punning)', () => {
    test('same-size signed/unsigned', () => {
      const r = check('u32', 'i32')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossy')
        expect(r.reinterpret).toBe(true)
      }
    })

    test('pointer to same-size type', () => {
      const r = check('*u8', '*i8')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossy')
        expect(r.reinterpret).toBe(true)
      }
    })

    test('f32 and i32 same size', () => {
      const r = check('f32', 'i32')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossy')
        // f32 <-> i32 is same size but NOT reinterpretable (different value domains)
        expect(r.reinterpret).toBe(false)
      }
    })
  })

  describe('lossy + not reinterpretable', () => {
    test('narrowing i64 to i32', () => {
      const r = check('i32', 'i64')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossy')
        expect(r.reinterpret).toBe(false)
      }
    })

    test('float to int', () => {
      const r = check('i32', 'f64')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossy')
        expect(r.reinterpret).toBe(false)
      }
    })

    test('int to float', () => {
      const r = check('f32', 'i64')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossy')
        expect(r.reinterpret).toBe(false)
      }
    })

    test('f64 narrowing to f32', () => {
      const r = check('f32', 'f64')
      expect(r.compatible).toBe(true)
      if (r.compatible) {
        expect(r.lossiness).toBe('lossy')
        expect(r.reinterpret).toBe(false)
      }
    })
  })

  describe('incompatible', () => {
    test('different pointer target sizes', () => {
      const r = check('*i32', '*i64')
      expect(r.compatible).toBe(false)
    })

    test('bool to int', () => {
      const r = check('i32', 'bool')
      expect(r.compatible).toBe(false)
    })
  })

  describe('indexed type reinterpretability', () => {
    // TODO: pointer-wrapped indexed coercion needs full implementation
    // These tests document expected behavior once implemented

    test('a slice is a view: its elements have to be laid out the same', () => {
      // A u8 widens to a u16, but a []u8 read as []u16 would take two bytes
      // for each element, and run past the end.
      expect(check('[]u16', '[]u8').compatible).toBe(false)
      expect(check('[]u16', '*[10]u8').compatible).toBe(false)
      expect(check('[*]u16', '*[10]u8').compatible).toBe(false)
      expect(check('[]i64', '[]i32').compatible).toBe(false)
      // The same elements, a narrower range, or less mutability are all fine.
      expect(check('[]u8', '[]u8')).toMatchObject({ compatible: true, reinterpret: true })
      expect(check('[]u8', '[]mut u8').compatible).toBe(true)
      expect(check('[][]u8', '[][]mut u8').compatible).toBe(true)
      expect(check('[*]u8', '*[10]u8').compatible).toBe(true)
    })

    test('array with same elements is reinterpretable', () => {
      const r = check('[]u8', '*[10]u8')
      // Fixed array to slice is now compatible
      expect(r.compatible).toBe(true)
    })

    test('array with widening elements is NOT reinterpretable', () => {
      // *[10]u8 -> *[10]u16 needs 10 bytes extended to 20 bytes
      const r = check('*[10]u16', '*[10]u8')
      // TODO: should be compatible with lossless element widening
      expect(r.compatible).toBe(false)
    })

    // Note: *[2]u8 -> *[1]u16 (same total bytes, different view) would require
    // explicit array reinterpret cast, not handled by implicit assignability
  })
})

// === isConcreteType Tests ===

describe('isConcreteType', () => {
  test('primitives are concrete', () => {
    expect(isConcreteType(primitive('i32'))).toBe(true)
    expect(isConcreteType(primitive('f64'))).toBe(true)
    expect(isConcreteType(primitive('bool'))).toBe(true)
    expect(isConcreteType(primitive('u8'))).toBe(true)
  })

  test('comptime_int is not concrete', () => {
    expect(isConcreteType(comptimeInt(42n))).toBe(false)
  })

  test('comptime_float is not concrete', () => {
    expect(isConcreteType(comptimeFloat(3.14))).toBe(false)
  })

  test('an array with a literal element type is not concrete', () => {
    expect(isConcreteType(array(comptimeInt(1n), [1]))).toBe(false)
  })

  test('tuple with comptime field is not concrete', () => {
    const type = tuple([field('a', primitive('i32')), field('b', comptimeInt(0n))])
    expect(isConcreteType(type)).toBe(false)
  })

  test('tuple with all concrete fields is concrete', () => {
    const type = tuple([field('a', primitive('i32')), field('b', primitive('f64'))])
    expect(isConcreteType(type)).toBe(true)
  })

  test('void is concrete', () => {
    expect(isConcreteType(VOID)).toBe(true)
  })

  test('pointer to comptime is not concrete', () => {
    expect(isConcreteType(pointer(comptimeInt(0n)))).toBe(false)
  })

  test('pointer to primitive is concrete', () => {
    expect(isConcreteType(pointer(primitive('u8')))).toBe(true)
  })
})

// === typecheck integration tests ===

describe('typecheck', () => {
  test('produces concrete types for all expressions', () => {
    const code = `func test() -> i32 => 42`
    const parseResult = parse(code)
    const checkResult = typecheck(parseResult.module!)

    // All types should be concrete after typecheck
    expect(checkResult.exprTypes.size).toBeGreaterThan(0)
    for (const type of [...checkResult.types.values(), ...checkResult.exprTypes.values()]) {
      expect(isConcreteType(type)).toBe(true)
    }
  })

})

describe('globals', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  function initializers(source: string) {
    const module = parse(source).module!
    const result = typecheck(module)
    expect(result.errors).toEqual([])
    return module.decls.filter(d => d.kind === 'GlobalDecl').map(d => result.constants.get(d.value))
  }

  test('an initializer is a constant the compiler can work out', () => {
    const values = initializers(`
      def page = 64 * 1024
      data table = [1:u8, 2, 3]
      global size: u32 = 4 * page
      global ratio: f64 = 3.0 / 2.0
      global count: i64 = table.len
      global wide: f64 = 5.0:f32
      global mask: u8 = 255 & ~0xf:u8
      global base: [*]u8 = table
      global name: [*]u8 = "name"
    `)
    // The values go to codegen by initializer, in the order written.
    expect(values.slice(0, 5)).toEqual([
      { kind: 'int', value: 262144n },
      { kind: 'float', value: 1.5 },
      { kind: 'int', value: 3n },
      { kind: 'float', value: 5 },
      // As a u8 holds it.
      { kind: 'int', value: 240n },
    ])
  })

  test('a constant is worked out in its type, as it would be at run time', () => {
    const values = initializers(`
      def half = 7 / 2
      global real: f64 = (7 / 2) to f64
      global third: f32 = (1 / 3) to f32
      global named: f64 = half to f64
      global whole: i32 = half
      global byte: i32 = 200:u8 + 55:u8
      global word: u64 = 0xFFFFFFFE:u32 + 1
      global under: u32 = (9:u32 - 7:u32) / 2
      global count: u32 = 1:u32 << 8
      global down: i32 = -16:i32 >> 2
      global far: u128 = 5:u128 >> 2
      global single: f64 = 0.1:f32 + 0.2:f32
      global big: i64 = 1 << 40
    `)
    expect(values).toEqual([
      // Each cast receives the exact integer quotient.
      { kind: 'float', value: 3 },
      { kind: 'float', value: 0 },
      { kind: 'float', value: 3 },
      { kind: 'int', value: 3n },
      // Typed arithmetic is computed in its type (2.10).
      { kind: 'int', value: 255n },
      { kind: 'int', value: 4294967295n },
      { kind: 'int', value: 1n },
      // A shift, of a wide integer too.
      { kind: 'int', value: 256n },
      { kind: 'int', value: -4n },
      { kind: 'int', value: 1n },
      { kind: 'float', value: Math.fround(Math.fround(0.1) + Math.fround(0.2)) },
      { kind: 'int', value: 1099511627776n },
    ])
  })

  test('an operator of typed constants is computed in their type, as at run time (2.10)', () => {
    const values = (src: string) => [...checkModule(src).constants.values()]
    expect(values(`global byte: i32 = 200:u8 + 55:u8`)).toContainEqual({ kind: 'int', value: 255n })
    expect(values(`global under: i32 = (7:i32 - 9:i32) / 2`)).toContainEqual({ kind: 'int', value: -1n })
    // and each step has to fit it
    expect(errs(`global byte: i32 = 200:u8 + 100:u8`)).toEqual(['300 does not fit u8: a constant does not wrap. To wrap, write 44:u8'])
    expect(errs(`global word: u64 = 0xFFFFFFFF:u32 + 1`)).toEqual(['4294967296 does not fit u32: a constant does not wrap. To wrap, write 0:u32'])
    expect(errs(`global under: u32 = (7:u32 - 9:u32) / 2`)).toEqual(['-2 does not fit u32: a constant does not wrap. To wrap, write 4294967294:u32'])
    expect(errs(`global ones: u32 = ~0:u32\nglobal top: u32 = 1:u32 << 31`)).toEqual([])
  })

  test('a division that traps at run time is not a constant', () => {
    const message = 'global initializer must be a compile-time constant'
    expect(errs(`global g: i32 = (-2147483648):i32 / -1`)).toEqual(['2147483648 does not fit i32: a constant does not wrap'])
    expect(errs(`global g: i32 = 1 / (0:i32)`)).toEqual([message])
    expect(errs(`global g: i32 = 1 / 0`)).toEqual(["integer '/' by zero: it always traps"])
    expect(errs(`global g: i32 = (-2147483648):i32 % -1`)).toEqual([])
  })

  test('an initializer that has to be computed at run time is an error', () => {
    const message = 'global initializer must be a compile-time constant'
    expect(errs(`func one() -> i32 => 1\nglobal g: i32 = one()`)).toEqual([message])
    expect(errs(`global a: i32 = 1\nglobal b: i32 = a`)).toEqual([message])
    expect(errs(`func one() -> i32 => 1\nglobal g: i64 = one() as i64`)).toEqual([message])
    expect(errs(`global g: u8 = 200 + 100`)).toEqual(['cannot assign int(300) to u8'])
  })

  test('a cast of a constant is a constant: the value the cast gives at run time', () => {
    const values = initializers(`
      def k = 7
      global same: u32 = 5 as u32
      global bits: u32 = -1 as u32
      global wide: i64 = k as i64
      global byte: u8 = 300 as u8
      global small: i8 = 200 as i8
      global whole: i32 = 2.9 to i32
      global down: i32 = -2.9 to i32
      global real: f64 = k to f64
      global single: f64 = (0.1 to f32) as f64
      global nearest: f32 = (9007199791611905:i64) to f32
      global flag: u8 = true as u8
      global again: i64 = (-1 as u8) as i64
    `)
    expect(values).toEqual([
      { kind: 'int', value: 5n },
      { kind: 'int', value: 4294967295n },
      { kind: 'int', value: 7n },
      { kind: 'int', value: 44n },
      { kind: 'int', value: -56n },
      { kind: 'int', value: 2n },
      { kind: 'int', value: -2n },
      { kind: 'float', value: 7 },
      { kind: 'float', value: Math.fround(0.1) },
      // Rounded once, as f32.convert_i64_s does: by way of a double it would be 2^53.
      { kind: 'float', value: 9007200328482816 },
      { kind: 'int', value: 1n },
      { kind: 'int', value: 255n },
    ])
  })

  test('an address cast to a pointer or a 32-bit integer is still the address', () => {
    const table = 'data table = mut [1:i32, 2, 3, 4]\n'
    expect(errs(`${table}
      global words: [*]i32 = table as [*]i32
      global bytes: [*]mut u8 = table as [*]mut u8
      global start: u32 = table as u32
      global name: [*]u8 = "name" as [*]u8
      global fixed: *mut i32 = 4096 as *mut i32
    `)).toEqual([])
    // Cut down or widened, it's the number the laid-out module has.
    expect(errs(`${table}global low: u8 = table as u8\nglobal wide: u64 = table as u64`)).toEqual([])
  })

  test('every value of a float literal type must fit after truncation', () => {
    const message = 'global initializer must be a compile-time constant'
    expect(errs(`global g: u32 = (-1.5) to u32`)).toEqual(['-1.5 is out of the range of u32', message])
    expect(errs(`global g: i32 = 3000000000.0 to i32`)).toEqual(['3000000000 is out of the range of i32', message])
    expect(errs(`func f() -> u32 => 1 / ((-1.5) to u32)`)).toEqual(['-1.5 is out of the range of u32'])
    expect(errs(`func f() -> u8 => 300.5 to u8`)).toEqual(['300.5 is out of the range of u8'])
    // The cast gives a concrete u32, so the division traps at run time.
    expect(errs(`func f() -> u32 => 1 / ((0.5) to u32)`)).toEqual([])
    expect(errs(`global g: u32 = -0.5 to u32\nglobal h: u32 = 3000000000.0 to u32`)).toEqual([])
  })

  test('a tuple or struct of constants is a constant too', () => {
    const size = 'type Size = (w: i32, h: i32)\n'
    const message = 'global initializer must be a compile-time constant'
    expect(errs(`${size}global size: Size = Size(3, 4)\nglobal span: (i32, i32) = (1 + 2, 4)\nglobal view: []u8 = (8 as [*]u8, 0)`)).toEqual([])
    expect(errs(`${size}func one() -> i32 => 1\nglobal size: Size = Size(one(), 4)`)).toEqual([message])
    expect(errs(`global a: i32 = 1\nglobal pair: (i32, i32) = (a, 2)`)).toEqual([message])
  })

  test('each part of a tuple, struct or array of constants has its value', () => {
    const result = checkModule(`
      type Size = (w: i32, h: i64)
      global size: Size = Size(1 + 2, 4:i32)
      global span: (i64, u128) = (1 << 40, 5)
      global row: [2]i32 = [2 * 3, 7]
    `)
    expect(result.errors).toEqual([])
    expect([...result.constants.values()].map(v => v.kind === 'int' && v.value)).toEqual([3n, 4n, 1n << 40n, 5n, 6n, 7n])
    expect(errs(`func one() -> i32 => 1\nglobal row: [2]i32 = [one(), 2]`)).toEqual(['global initializer must be a compile-time constant'])
  })

  test('a global keeps its pointer annotation over a literal initializer', () => {
    const result = checkModule(`
      type Slot = (key: u32, value: u32)
      global words: [*]mut u32 = 64 as [*]mut u32
      global slots: [*]mut Slot = 64 as [*]mut Slot
      func f(p: u32) -> u32 {
        words = p as [*]mut u32
        slots = p as [*]mut Slot
        words[1] = 5
        slots[0].value = words[1]
        return slots[0].value
      }
    `)
    expect(result.errors).toHaveLength(0)
    const words = result.symbols.get('words')
    expect(words?.kind === 'global' && typeToString(words.type)).toBe('[*]mut u32')
  })
})

describe('writes through pointers', () => {
  const errs = (body: string, params = 'p: *Spot, m: *mut Spot') =>
    checkModule(`
      type Spot = (c: i32, di: i32)
      type Row = (tag: u8, v: [3]i32, at: Spot)
      func f(${params}) {
        ${body}
      }
    `).errors.map(e => e.message)
  const constPointer = 'cannot write through const pointer — use *mut for mutable access'

  test('a field of the struct a pointer points to needs a mutable pointer', () => {
    expect(errs('p.c = 5')).toEqual([constPointer])
    expect(errs('p.di += 1')).toEqual([constPointer])
    expect(errs('m.c = 5\nm.di += 1')).toEqual([])
  })

  test('a field of a field goes through whatever holds the outermost struct', () => {
    expect(errs('rows[1].at.c = 5', 'rows: [*]Row')).toEqual([constPointer])
    expect(errs('rows[1].at.c = 5', 'rows: [*]mut Row')).toEqual([])
    expect(errs('r.at.c = 5\nr.at = Spot(1, 2)', 'r: *Row')).toEqual([constPointer, constPointer])
    expect(errs('r.at.c = 5\nr.at = Spot(1, 2)', 'r: *mut Row')).toEqual([])
    expect(errs('rows[1].at.c = 5', 'rows: []Row')).toContain('cannot write through const slice — use []mut for mutable access')
  })

  test('an element of a fixed array in a struct goes through the struct', () => {
    expect(errs('r.v[0] = 1', 'r: *Row')).toEqual([constPointer])
    expect(errs('r.v[0] = 1', 'r: *mut Row')).toEqual([])
    expect(errs('rows[0].v[2] += 1', 'rows: [*]Row')).toEqual([constPointer])
  })

  test('a struct in a variable is written without a pointer', () => {
    expect(errs('r.at.c = 5\nr.v[0] = 1\nr.at = Spot(1, 2)', 'r: Row')).toEqual([])
    // A pointer held in a field of a variable still gates writes through it.
    expect(errs('h.p.c = 5', 'h: (p: *Spot)')).toEqual([constPointer])
    expect(errs('h.p.c = 5', 'h: (p: *mut Spot)')).toEqual([])
  })

  test('a type view is the memory seen as its type, not a place: the place is its element', () => {
    const pun = (type: string, view: string) =>
      `cannot assign to .${type}: it is the memory seen as ${view}, not the ${type} at its start — write .${type}[0] = value to store one`
    for (const type of ['u8', 'i8', 'u16', 'i16', 'u32', 'i32', 'u64', 'i64', 'f32', 'f64']) {
      expect(errs(`b.${type} = 1`, 'b: [*]mut u8')).toEqual([pun(type, `[*]mut ${type}`)])
      expect(errs(`b.${type}[0] = ${type.startsWith('f') ? '1.0' : '1'}`, 'b: [*]mut u8')).toEqual([])
    }
    // Whatever is viewed and whatever is assigned, also with an operator.
    expect(errs('s.u16 = 1', 's: []mut u8')).toEqual([pun('u16', '[]mut u16')])
    expect(errs('m.u32 = m.u32', 'm: *mut Spot')).toEqual([pun('u32', '*mut [2]u32')])
    expect(errs('b.u32 += 1', 'b: [*]mut u8')).toEqual([pun('u32', '[*]mut u32')])
    expect(errs('b.u32 = 1', 'b: [*]u8')).toEqual([pun('u32', '[*]u32')])
    expect(errs('n.u8 = 1', 'n: u32')).toEqual([".u8 views memory through a pointer: 'n' is a u32 held in a register (write n as u8 to convert it)"])
    // The value is still checked.
    expect(errs('b.u32 = nothing', 'b: [*]mut u8')).toEqual([pun('u32', '[*]mut u32'), "unknown identifier 'nothing'"])
  })

  test('a type view keeps its source\'s extent, counted in its own elements, and is as mutable', () => {
    const view = (body: string, params: string) => {
      const r = checkModule(`type Spot = (c: i32, di: i32)\nfunc f(${params}) -> u32 {\n${body}\n}`)
      return r.errors.map((e) => e.message)
    }
    const typeOf = (expr: string, params: string) => {
      const source = `type Spot = (c: i32, di: i32)\nfunc f(${params}) -> u32 {\n  let v = ${expr}\n  return 0\n}`
      const r = checkModule(source)
      expect(r.errors.map((e) => e.message)).toEqual([])
      return typeAt(r, source.indexOf('let v') + 4)
    }
    // A slice is a slice of n * sizeof(U) / sizeof(T), rounded down
    expect(typeOf('s.u32', 's: []u8')).toBe('[]u32')
    expect(typeOf('s.u8', 's: []mut u64')).toBe('[]mut u8')
    // A pointer to anything of a known size is a pointer to that many
    expect(typeOf('p.u32', 'p: *[8]u8')).toBe('*[2]u32')
    expect(typeOf('p.u16', 'p: *mut [7]u8')).toBe('*mut [3]u16')
    expect(typeOf('p.u32', 'p: *u64')).toBe('*[2]u32')
    expect(typeOf('p.u8', 'p: *Spot')).toBe('*[8]u8')
    expect(typeOf('p.u64', 'p: *[2][3]u32')).toBe('*[3]u64')
    // A many-pointer stays one, unchecked
    expect(typeOf('p.u32', 'p: [*]mut u8')).toBe('[*]mut u32')
    // view(T, p) is the same for a struct, a tuple or an array of numbers
    expect(typeOf('view(Spot, s)', 's: []u8')).toBe('[]Spot')
    expect(typeOf('view([2]u16, p)', 'p: *mut [3]u32')).toBe('*mut [3][2]u16')
    expect(typeOf('view((u8, u8, u8), p)', 'p: *[2]u32')).toBe('*[2](u8, u8, u8)')
    // An index of a view of a fixed extent is checked as any index
    expect(view('return p.u32[i]', 'p: *[8]u8, i: u32')).toEqual(["runtime index on *[2]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
    expect(view('return p.u32[i] ?? 0', 'p: *[8]u8, i: u32')).toEqual([])
    expect(view('return p.u32[1]', 'p: *[8]u8')).toEqual([])
    expect(view('return p.u32[2]', 'p: *[8]u8')).toEqual(['index 2 out of bounds for *[2]u32'])
    // Writable only where the source is
    expect(view('p.u32[0] = 1\n return 0', 'p: *[8]u8')).toEqual(['cannot write through const pointer — use *mut for mutable access'])
  })

  test('only a type whose every bit pattern is a value is viewed', () => {
    const view = (body: string, params: string) =>
      checkModule(`type Spot = (c: i32, di: i32)\nenum E { A, B }\nfunc f(${params}) -> u32 {\n${body}\n}`).errors.map((e) => e.message)
    expect(view('return p.bool[0] as u32', 'p: [*]u8')).toEqual(['.bool is no view: a bool has bit patterns that are no bool; read the bytes, .u8, and compare them (b != 0)'])
    for (const type of ['bool', 'E', '*u8', '[]u8', '(a: u8, b: bool)', '[2]bool', 'u8#4']) {
      expect(view(`let v = view(${type}, s)\n return 0`, 's: []u8')).toEqual([`cannot view memory as ${type}: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern`])
    }
    // A terminated or counted array has no extent here
    expect(view('return z.u32.len', 'z: *[!]u8')).toEqual(['cannot view *[!]u8: a terminated array has no length to view; make it a slice first, cstr(z)'])
    // An optional is resolved first
    expect(view('return view(Spot, s).len', 's: ?[]u8')).toEqual(["cannot view ?[]u8 as Spot: it may be none — resolve it with 'if let' or '??' first"])
    expect(view('return view(Spot, 5).len', '')).toEqual(['cannot view int(5) as Spot: view reads memory through a pointer or a slice'])
    // A function has no size: memory of functions is no bytes
    expect(checkModule('type F = (u32) -> u32\nfunc f(s: []F) -> u32 => s.u8.len\nfunc g(s: []F) -> u32 => view(u8, s).len').errors.map((e) => e.message))
      .toEqual(['cannot view []F: its elements have no size in memory', expect.stringContaining('cannot view []F as u8')])
    // Bytes written into a bool would make it no bool: the view of one reads only
    expect(view('let b = view(u8, p)\n b[0] = 2\n return 0', 'p: *mut bool')).toEqual(['cannot write through const pointer — use *mut for mutable access'])
    expect(view('let b = view(u8, p)\n b[0] = 2\n return 0', 'p: *mut (a: u8, b: bool)')).toEqual(['cannot write through const pointer — use *mut for mutable access'])
    expect(view('return s.u8.len', 's: []mut E')).toEqual([])
    expect(view('let w = view(u8, p)\n w[0] = 2\n return 0', 'p: *mut Spot')).toEqual([])
  })
})

describe('arrays of arrays', () => {
  // *[N][M]T, [][M]T and [*][M]T point at rows of M in place: an element is
  // a row, [M]T, and &m[i] its address, *[M]T.
  const nested = `
    data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
    data board: *mut [2][3]i32 = mut [[0; 3]; 2]
    data rows: [][2]i32 = [[7, 1], [3, 4], [5, 6]]
    data many: [*][2]i32 = [[7, 1], [3, 4]]
    data cube: *[2][2][2]i32 = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]
    data spare: *mut [3]i32 = mut [1, 2, 3]
    data fixed: *[3]i32 = [1, 2, 3]
    data pair: *[2]i32 = [5, 6]
  `
  const check = (body: string, params = '') => checkModule(`${nested}\nfunc f(${params}) {\n${body}\n}`)
  const errs = (body: string, params = '') => check(body, params).errors.map(e => e.message)
  const letType = (value: string, params = '') => {
    const source = `${nested}\nfunc f(${params}) {\nlet r = ${value}\n}`
    const result = checkModule(source)
    expect(result.errors.map(e => e.message)).toEqual([])
    return typeAt(result, source.indexOf('let r =') + 4)
  }

  test('an element is its row, and its address a pointer to the row', () => {
    expect(letType('grid[1]')).toBe('[3]i32')
    expect(letType('board[1]')).toBe('[3]i32')
    expect(letType('many[5]')).toBe('[2]i32')
    expect(letType('cube[1]')).toBe('[2][2]i32')
    expect(letType('grid[1][2]')).toBe('i32')
    expect(letType('grid[i][j]', 'i: u32#2, j: u32#3')).toBe('i32')
    expect(letType('&grid[1]')).toBe('*[3]i32')
    expect(letType('&board[1]')).toBe('*mut [3]i32')
    expect(letType('&cube[1][0]')).toBe('*[2]i32')
    expect(letType('(&rows[i]) ?? pair', 'i: u32')).toBe('*[2]i32')
    // A fixed array that is a field of a struct lies in place too.
    expect(letType('ps[1].v', 'ps: *[2](k: u8, v: [2]i32)')).toBe('[2]i32')
  })

  test('a run-time index works on both, each checked on its own', () => {
    expect(errs('let a = grid[i][j]\nlet b = cube[i][k][k]', 'i: u32#2, j: u32#3, k: u32#2')).toEqual([])
    expect(errs('let a = grid[i][j]', 'i: u32#3, j: u32#3')).toEqual([
      'index type u32#3 may exceed *[2][3]i32 bounds (max index 2 >= 2) — narrow the index range to fit, or use \'??\'',
    ])
    expect(errs('let a = grid[2][0]')).toEqual(['index 2 out of bounds for *[2][3]i32'])
  })

  test('an unproven row index is resolved where the row is taken', () => {
    expect(errs('let r = rows[i][0]', 'i: u32')).toEqual([
      "runtime index on [][2]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
    // ?? and if let resolve the index they are given, not the row it is taken from.
    expect(errs('let r = grid[i][0] ?? 0', 'i: u32')).toEqual([
      "runtime index on *[2][3]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
    expect(errs('let r = grid[0][j] ?? 0\nlet s = (&grid[i]) ?? spare', 'i: u32, j: u32')).toEqual([])
    expect(errs('if let r = &rows[i] { let x = r[1] }', 'i: u32')).toEqual([])
    // A many-pointer has no length: its rows are never checked.
    expect(errs('let r = many[i][1]', 'i: u32')).toEqual([])
  })

  test('writes go in place', () => {
    const constPointer = 'cannot write through const pointer — use *mut for mutable access'
    expect(errs('board[i][j] = 5\nboard[1][0] += 1', 'i: u32#2, j: u32#3')).toEqual([])
    expect(errs('grid[1][0] = 5')).toEqual([constPointer])
    // m[i] = r copies the row value r into row i.
    expect(errs('board[1] = spare.*\nboard[0] = [1, 2, 3]')).toEqual([])
    expect(errs('grid[1] = fixed.*')).toEqual([constPointer])
    expect(errs('board[1] = fixed')).toEqual(['cannot assign *[3]i32 to [3]i32'])
  })

  test('the rows of a literal laid out in a function are stored as its elements are', () => {
    expect(errs('let t: *[2][3]i32 = &[[a, 2, 3], [4, 5, 6]]\nlet u: *[2][3]i32 = &[v, [1, 2, 3]]\nlet w: [][2]i32 = &[[a; 2]; 3]', 'a: i32, v: [3]i32')).toEqual([])
  })

  test('len is a u32 constant (#203)', () => {
    // x % K is a u32#K, which pins the constant down: n < 3.
    expect(errs('let n: u32#2 = x % grid.len\nlet r: u32#3 = x % grid[0].len', 'x: u32')).toEqual([])
    expect(errs('let n: u32#1 = x % grid.len', 'x: u32')).toEqual([
      'cannot assign u32#2 to u32#1',
    ])
    // A u32 constant's range is its value: 2 fits an i8
    expect(errs('let n = grid.len\nlet i: u32 = 0\nlet b = i < n\nlet s: i8 = grid.len', 's8: []u16')).toEqual([])
  })

  test('each element of a loop is a row', () => {
    const source = `${nested}\nfunc f() {\nfor r in grid { let a = r[2] }\nfor s in rows { let b = s[1] }\n}`
    const result = checkModule(source)
    expect(result.errors.map(e => e.message)).toEqual([])
    expect(typeAt(result, source.indexOf('r in grid'), 'ForBinding')).toBe('[3]i32')
    expect(typeAt(result, source.indexOf('s in rows'), 'ForBinding')).toBe('[2]i32')
  })

  test('a row passes by its address as a pointer or a slice, and the whole loads as one value', () => {
    const fns = 'func sum(r: *[3]i32) -> i32 => r[0]\nfunc total(s: []i32) -> i32 => s[0] ?? 0\n'
    const source = (body: string) => `${nested}\n${fns}func f() {\n${body}\n}`
    expect(checkModule(source('let a = sum(&grid[1]) + total(&grid[1])\nlet v = grid.*\nlet w = (&grid[1]).*')).errors.map(e => e.message)).toEqual([])
    expect(checkModule(source('let a = sum(grid[1])')).errors.map(e => e.message)).toEqual([
      'argument 1: cannot assign [3]i32 to *[3]i32: write &grid[1] for its address',
    ])
  })
})

describe('indexes not known to be in range', () => {
  // Reference 2.5 (Optional Types) and 4.7: an index that isn't proven gives
  // an optional element where there is one, which is resolved before anything
  // is read through it; a slice's length is only known at run time.
  const prelude = `
    type Pt = (x: i32, y: i32)
    data names: [][]u8 = ["Alice", "Bob"]
    data one = 1:i32
    data two = 2:i32
    data ps: *mut [2]*i32 = mut [one, two]
    data bytes: *mut [4]u8 = mut [0; 4]
  `
  const errs = (body: string, params = '') =>
    checkModule(`${prelude}\nfunc f(${params}) {\n${body}\n}`).errors.map(e => e.message)
  const unresolved = (what: string, type: string) => `cannot ${what} ${type}: it may be none — resolve it with 'if let' or '??' first`
  const letType = (value: string, params = '') => {
    const source = `${prelude}\nfunc f(${params}) {\nlet r = ${value}\n}`
    const result = checkModule(source)
    expect(result.errors.map(e => e.message)).toEqual([])
    return typeAt(result, source.indexOf('let r =') + 4)
  }

  // A proof never changes a type (type-system.md §5.14): the element has
  // its own type, and an index not known to be in range is an error outside
  // if let and ??, which check it.
  test('an element at an index not known to be in range is resolved where it is read', () => {
    expect(errs('let r = names[i]', 'i: u32')).toEqual(["runtime index on [][]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
    expect(errs('let r = ps[i]', 'i: u32')).toEqual(["runtime index on *mut [2]*i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
    expect(errs('let n = names[i].len', 'i: u32')).toEqual(["runtime index on [][]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
    expect(errs('let n = (names[i] ?? "")[0] ?? 0', 'i: u32')).toEqual([])
    expect(errs('if let n = names[i] { let k = n.len }', 'i: u32')).toEqual([])
    expect(letType('names[i] ?? ""', 'i: u32')).toBe('[]u8')
  })

  test('an optional is not indexed, dereferenced, ranged, iterated, moved, or read through', () => {
    expect(errs('let a = q[0]', 'q: ?*[3]i32')).toEqual([unresolved('index', '?*[3]i32')])
    expect(errs('let a = p.*', 'p: ?*u8')).toEqual([unresolved('dereference', '?*u8')])
    expect(errs('let a = p.x\nlet b = p.1', 'p: ?*Pt')).toEqual([unresolved('use .x on', '?*Pt'), unresolved('use .1 on', '?*Pt')])
    expect(errs('let a = s.ptr\nlet b = s[1..]', 's: ?[]u8')).toEqual([unresolved('use .ptr on', '?[]u8'), unresolved('take a range of', '?[]u8')])
    expect(errs('for c in s { }', 's: ?[]u8')).toEqual([unresolved('iterate over', '?[]u8')])
    expect(errs('let a = p + 1\np -= 1', 'p: ?[*]u8')).toEqual([unresolved("use '+' on", '?[*]u8'), unresolved("use '-=' on", '?[*]u8')])
    expect(errs('let a = &q[1]', 'q: ?*[3]i32')).toEqual([unresolved('index', '?*[3]i32')])
    expect(errs('let a = p.u32', 'p: ?*u8')).toEqual([unresolved('use .u32 on', '?*u8')])
    // Comparing one, with none too, and passing it on as an optional are fine.
    expect(errs('let a = p == none\nlet c = p == q\nlet b: ?*u8 = p', 'p: ?*u8, q: ?*u8')).toEqual([])
  })

  test('a write needs an index known to be in range, whatever the element is', () => {
    expect(errs('ps[i] = q', 'i: u32, q: *i32')).toEqual([
      'writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])',
    ])
    expect(errs('ps[i] = q\nps[1] = q\nif let p = &ps[j] { p.* = q }', 'i: u32#2, j: u32, q: *i32')).toEqual([])
    expect(errs('s[i] = t', 's: []mut []u8, i: u32, t: []u8')).toEqual([
      'writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)',
    ])
    expect(errs('if let p = &s[i] { p.* = t }', 's: []mut []u8, i: u32, t: []u8')).toEqual([])
    // An element of numbers, which has no none, is written the same way: the
    // message is about the write, which no ?? can resolve.
    const slice = 'writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)'
    expect(errs('s[0] = 1\ns[i] = 2\ns[i] += 3', 's: []mut u8, i: u32')).toEqual([slice, slice, slice])
    expect(errs('b[i] = 1\nb[i] |= 2', 'b: *mut [16]u8, i: u32')).toEqual([
      'writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])',
      'writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])',
    ])
    expect(errs('z[0] = 1', 'z: *mut [!]u8')).toEqual([
      '*mut [!]u8 is no type: a terminated array is read-only, *[!]u8 (write a buffer, then end it with a zero)',
      'cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)',
      'cannot write through const pointer — use *mut for mutable access',
    ])
    // A field of the element is written as the element is: once, as a write.
    expect(errs('s[i].x = 1\ns[0].y += 2\nm[i].x = 3', 's: []mut Pt, i: u32, m: *mut [4]Pt')).toEqual([
      slice, slice,
      'writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])',
    ])
    // Only the element written to: the row it is in is read.
    expect(errs('m[i][0] = 1', 'm: *mut [2][3]u8, i: u32')).toEqual([
      "runtime index on *mut [2][3]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
    expect(errs('if let p = &s[i] { p.* = 1 }\nb[i & 15] = 1', 's: []mut u8, b: *mut [16]u8, i: u32')).toEqual([])
  })

  test("a slice's length is only known at run time: a constant index is not proven either, but by a comparison with it", () => {
    const constant = (k: number, type: string) =>
      `index ${k} on ${type} requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })`
    expect(errs('let a = s[0]', 's: []u8')).toEqual([constant(0, '[]u8')])
    expect(errs('let a = rows[1][0]', 'rows: [][2]i32')).toEqual([constant(1, '[][2]i32')])
    expect(errs('s[0] = 1', 's: []mut u8')).toEqual(['writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)'])
    expect(errs('let a = s[0]  let b = s[4]', 's: []u8').length).toBe(2)
    expect(errs('assert s.len > 4\nlet a = s[0]  let b = s[4]  let c = s[5]', 's: []u8')).toEqual([constant(5, '[]u8')])
    // the length of data is a number
    expect(errs('let a = names[0]')).toEqual([])
    expect(errs('let a = names[9]')).toEqual([constant(9, '[][]u8')])
    expect(errs('let a = s[0] ?? 0\nif let b = s[2] { }\nlet c = s.ptr[0]', 's: []u8')).toEqual([])
  })

  test('a *[!]T is not indexed; what has no length is not checked', () => {
    expect(errs('let a = z[i]', 'z: *[!]i32, i: u32')).toEqual(['cannot index *[!]i32: loop over it (for x in z), or make it a slice with cstr(z)'])
    expect(errs('let a = cstr(z)[1] ?? 0\nlet n = cstr_len(z)', 'z: *[!]i32')).toEqual([])
    expect(errs('let r = m[0][1] ?? 0\nlet s = m[i]', 'm: *[2][3]u8, i: u32')).toEqual([
      "runtime index on *[2][3]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
    expect(errs('let n = s.len', 's: *[!]u8')).toEqual(['*[!]u8 has no .len: its length is found by a scan for its zero, cstr_len(s)'])
    expect(errs('let n = 0', 's: *[!]Pt')).toEqual([
      '*[!]Pt: the elements of a terminated array are integers or pointers, which end it where they are zero',
    ])
    const nothing = (what: string, type: string) => `${what} has nothing to check here: ${type} has no length, so its index is never checked — index it directly`
    expect(errs('let a = mp[i] ?? 0\nif let b = mp[i] { }', 'mp: [*]i32, i: u32')).toEqual([nothing('??', '[*]i32'), nothing('if let', '[*]i32')])
    expect(errs('if let r = many[i] { }', 'many: [*][2]i32, i: u32')).toEqual([nothing('if let', '[*][2]i32')])
    // A many-pointer's element that is an optional is still checked.
    expect(errs('if let p = mp[i] { }', 'mp: [*]?*i32, i: u32')).toEqual([])
  })

  test('a *T is one T: an index past it is refused', () => {
    const past = (type: string, element: string) => `cannot index ${type} past its one element: read it with .*, or index a [*]${element}`
    expect(errs('let a = p[0]\nlet b = q[0]', 'p: *u8, q: *mut Pt')).toEqual([])
    expect(errs('let a = p[1]\nlet b = p[i]', 'p: *u8, i: u32')).toEqual([past('*u8', 'u8'), past('*u8', 'u8')])
    expect(errs('p[3] = 1', 'p: *mut u8')).toEqual([past('*mut u8', 'u8')])
    expect(errs('let a = p[i]\np[i] = 1', 'p: [*]mut u8, i: u32')).toEqual([])
  })

  test('a range that may pass N proves nothing: the index is checked as one with no range', () => {
    // An element that is a pointer too: if let and ?? check it.
    expect(errs('let a = ps[j]', 'j: u32#3')).toEqual(["runtime index on *mut [2]*i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
    // One that can't is resolved where it is taken, if let and ?? checking it.
    expect(errs('let a = bytes[j] ?? 0\nif let b = bytes[j] { }', 'j: u32#5')).toEqual([])
    // Elsewhere the range was what was meant to prove it.
    expect(errs('let a = bytes[j]', 'j: u32#5')).toEqual([
      'index type u32#5 may exceed *mut [4]u8 bounds (max index 4 >= 4) — narrow the index range to fit, or use \'??\'',
    ])
  })
})

describe('arrays where a pointer is wanted', () => {
  test('a cast can take the address of an array only where it lies in memory', () => {
    const check = (param: string, expr: string) => checkModule(`type Board = (seats: [7]i32)
func f(board: ${param}) -> [*]i32 => ${expr} as [*]i32`).errors.map(e => e.message)
    expect(check('*Board', 'board.seats')).toEqual(["cannot cast [7]i32 to [*]i32: take the array's address first, (&board.seats) as [*]i32"])
    expect(check('*Board', '(&board.seats)')).toEqual([])
    expect(check('Board', 'board.seats')).toEqual(['cannot cast [7]i32 to [*]i32'])
  })

  const errs = (source: string) => checkModule(source).errors.map(e => e.message)
  const prelude = 'func sum(r: *[3]i32) -> i32 => r[0] + r[1] + r[2]\nfunc len(s: []i32) -> u32 => s.len\nfunc raw(p: [*]i32) -> i32 => p[0]\n'

  test('a value array has no address: it is no pointer, slice or many-pointer', () => {
    expect(errs(`${prelude}func f(v: [3]i32) -> i32 => sum(v) + len(v) as i32 + raw(v)`)).toEqual([
      'argument 1: cannot assign [3]i32 to *[3]i32',
      'argument 1: cannot assign [3]i32 to []i32',
      'argument 1: cannot assign [3]i32 to [*]i32',
    ])
    expect(errs(`${prelude}func f(x: i32) -> i32 {\n  let v: [3]i32 = [x, 2, 3]\n  return v.sum()\n}`)).toEqual([
      'sum takes *[3]i32 first; the receiver is a [3]i32, which is held in registers and has no address',
    ])
    // A literal after & is laid out in memory.
    expect(errs(`${prelude}func f() -> i32 => sum(&[1, 2, 3]) + len(&[1, 2]) as i32`)).toEqual([])
    // A *[!]T has no length to make a slice with until it is scanned for:
    // cstr(v) is the slice (9.5).
    expect(errs('func n(s: []u8) -> u32 => s.len\nfunc f(v: *[!]u8) -> u32 => n(v)\nfunc g(v: *[!]u8) -> u32 {\n  let s: []u8 = v\n  return s.len\n}')).toEqual([
      'argument 1: cannot assign *[!]u8 to []u8',
      'cannot assign *[!]u8 to []u8',
    ])
    expect(errs('func m(p: [*]u8) -> u8 => p[1]\nfunc z(p: *[!]u8) -> u32 => cstr_len(p)\nfunc f(v: *[!]u8) -> u32 => m(v) as u32 + z(v)')).toEqual([])
    // A framed array is written with its * (#84, #202), and is what was
    // meant all the same: its uses say nothing more.
    expect(errs('func f(z: [!]u8) -> u32 => cstr_len(z)')).toEqual([
      '[!]u8 is a terminated array, held as its pointer: write *[!]u8',
    ])
    expect(errs('func f() -> [!]u16 => "abcd"\nfunc h(p: [!]u16) -> u32 => 1')).toEqual(Array(2).fill(
      '[!]u16 is a terminated array, held as its pointer: write *[!]u16',
    ))
    expect(errs('type E = (name: [!]u8, n: u32)\ndata t: *[2][!]u8 = ["a", "b"]\nfunc f() -> u32 => sizeof([!]u8)')).toEqual([
      '[!]u8 is a terminated array, held as its pointer: write *[!]u8',
      '[!]u8 is a terminated array, held as its pointer: write *[!]u8',
      '[!]u8 is a terminated array, held as its pointer: write *[!]u8',
    ])
  })

  test('the elements of a literal for a *[N]T are its elements, not arrays or strings', () => {
    expect(errs(`${prelude}func f() -> i32 => sum(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]])`)).toEqual([
      'argument 1: cannot assign [3]int(1|2|3) to i32',       'argument 1: cannot assign [3]int(4|5|6) to i32',       'argument 1: cannot assign [3]int(7|8|9) to i32',
    ])
    expect(errs(`${prelude}func f() -> i32 => sum(["ab", "c", "d"])`)).toEqual(Array(3).fill(
      'argument 1: cannot use a string literal among i32 elements — a string is bytes ([]u8); write the i32 elements as an array literal ([1, 2, 3])',
    ))
    // Among bytes a string is its bytes.
    expect(errs('func b(r: *[3]u8) -> u8 => r[0]\nfunc f() -> u8 => b(&["ab", "c"])')).toEqual([])
    // So a table literal is no flat one.
    expect(errs('func total(m: *[2][3]i32) -> i32 => m[0][0]\nfunc f() -> i32 => total(&[[1, 2, 3], [4, 5, 6]])')).toEqual([])
  })
})

describe('struct elements of an array literal', () => {
  const check = (decl: string) =>
    checkModule(`
      type Mixed = (a: u64, b: u8, name: []u8)
      ${decl}
    `)

  test('a tuple element is checked field by field', () => {
    expect(check('data ok: *[2]Mixed = [(1, 2, "x"), Mixed(3, 4, "yz")]').errors).toEqual([])
    expect(check('data bad: *[1]Mixed = [(1.5, 2, "x")]').errors.map(e => e.message)).toEqual([
      'cannot assign float(1.5) to u64',
    ])
    expect(check('data bad: *[1]Mixed = [(1, 300, "x")]').errors.length).toBe(1)
    expect(check('func f(n: u8) { let l: *[1]Mixed = &[(1, n, "x")] }').errors).toEqual([])
    expect(check('func f(n: u64) { let l: *[1]Mixed = &[(1, n, "x")] }').errors.map(e => e.message)).toEqual([
      'cannot assign u64 to u8',
    ])
  })

  test('its literals take the types of their fields', () => {
    const result = check('func f(n: u8) { let l: *[1]Mixed = [(5, n, "x")] }')
    const five = [...result.exprTypes].find(([expr]) => expr.kind === 'LiteralExpr')
    expect(five && typeToString(five[1])).toBe('u64')
  })
})

describe('a literal for a mutable pointer or slice', () => {
  const errs = (source: string) => checkModule(source).errors.map(e => e.message)
  const constant = (literal: string, type: string) => `a literal is constant: write \`mut ${literal}\` for a ${type}`
  // (typed: a data of the literal alone is not what is wanted)
  const cell = (literal: string, type: string, typed = false) =>
    `a literal is constant, and a ${type} is writable: declare a cell, \`data name${typed ? `: ${type}` : ''} = mut ${literal}\`, and use its name, or allocate the memory (lib/stack.ents)`
  // (with the type of the cell where the literal alone would be another)
  const mutCell = (text: string, type?: string) =>
    `\`${text}\` would be a writable cell, which only \`data\` declares: declare \`data name${type ? `: ${type}` : ''} = ${text}\` and use its name, allocate the memory (lib/stack.ents), or drop \`mut\` where nothing writes it`

  test('is written with mut, and the error shows it so', () => {
    expect(errs('data s: []mut i32 = [20, 8]')).toEqual([constant('[20, 8]', '[]mut i32')])
    expect(errs('data s: []mut i32 = mut [20, 8]')).toEqual([])
    expect(errs('data s: *mut [2]u8 = "ab"')).toEqual([constant('"ab"', '*mut [2]u8')])
    expect(errs('data s: *mut [3]u8 = mut "a\\n\\""')).toEqual([])
    expect(errs('data s: *mut [3]u8 = "a\\n\\""')).toEqual([constant('"a\\n\\""', '*mut [3]u8')])
    expect(errs('data s: []mut u16 = [0xff; 4]')).toEqual([constant('[0xff; 4]', '[]mut u16')])
    expect(errs('data s: []mut u8 = x"ff 00"')).toEqual([constant('x"ff00"', '[]mut u8')])
    // A long one is shown by its brackets.
    expect(errs('data s: []mut u16 = [1000, 2000, 3000, 4000, 5000, 6000, 7000, 8000]')).toEqual([constant('[...]', '[]mut u16')])
  })

  test('mut covers what the literal lays out apart', () => {
    const source = 'type B = (bytes: []mut u8, n: u32)\n'
    expect(errs(`${source}data bs: *mut [2]B = mut [([0:u8; 2], 0), B("ab", 1)]`)).toEqual([])
    expect(errs('data ts: *mut [2][2]i32 = [mut [1, 2], [3, 4]]')).toEqual([constant('[mut [1, 2], [3, 4]]', '*mut [2][2]i32')])
    // A constructor's arguments are checked before the literal it is in
    // meets its type: the one keyword is the fix for both.
    expect(errs(`${source}data bs: *mut [2]B = [([0:u8; 2], 0), B("ab", 1)]`))
      .toEqual([`field bytes: ${constant('"ab"', '[]mut u8')}`, constant('[([0:u8; 2], 0), B("ab", 1)]', '*mut [2]B')])
    // In a value, a constructor's fields are what is checked.
    expect(errs(`${source}data ef = mut "ef"\nfunc f() -> u32 {\n  let a: [2]B = [B("cd", 1), B(ef, 2)]\n  let t: (B, u32) = (B("gh", 1), 2)\n  return 0\n}`))
      .toEqual([`field bytes: ${cell('"cd"', '[]mut u8')}`, `field bytes: ${cell('"gh"', '[]mut u8')}`])
    expect(errs(`${source}data bs: *[2]B = [([0:u8; 2], 0), B("ab", 1)]`)).toEqual([`field bytes: ${constant('"ab"', '[]mut u8')}`, constant('[0:u8; 2]', '[]mut u8')])
    // Nothing else wrong with it, or the other error is the one.
    expect(errs('data s: []mut u32 = "abcd"')).toEqual([expect.stringContaining('cannot assign a string literal to []mut u32')])
  })

  test('a literal for a mutable parameter is told to declare a cell, also in a generic body, where its type is T', () => {
    expect(errs('func fill(b: []mut u8) -> u32 => b.len\nfunc f() -> u32 => fill([0:u8; 4])'))
      .toEqual([`argument 1: ${cell('[0:u8; 4]', '[]mut u8')}`])
    expect(errs('func zeros(comptime T: type, n: T) -> u32 {\n  let b: []mut T = [n; 4]\n  return b.len\n}\nfunc f() -> u32 => zeros(u8, 1)'))
      .toEqual(['a literal is constant, and a []mut T is writable: declare a `data` cell, store the values into it and use its name, or allocate the memory (lib/stack.ents)'])
    // [] has nothing to write: it is the empty slice, writable or not; a
    // pointer has no length that keeps it empty
    expect(errs('func fill(b: []mut u8) -> u32 => b.len\nfunc f() -> u32 => fill([])')).toEqual([])
    expect(errs('func f() -> [*]mut u8 => &[]')).toEqual([cell('[]', '[*]mut u8', true)])
    // A comptime parameter's name is no constant a module's data sees
    expect(errs('func zeros(comptime n: u32) -> *mut [n]u8 => mut [0:u8; n]\nfunc f() -> u32 => zeros(4).len')).toEqual([
      expect.stringContaining('declare a `data` cell, store the values into it and use its name'),
    ])
  })

  test('& before a literal is a constant cell; only data declares a writable one (5.16)', () => {
    // A mut literal anywhere but in a data's value is refused, with what to write
    expect(errs('func f() -> u32 {\n  let n: *mut u32 = mut 0\n  n.* = 1\n  let p: *mut i32 = mut 5\n  let a = mut [1, 2]\n  a[0] = 3\n  return n.*\n}')).toEqual([
      mutCell('mut 0', '*mut u32'), mutCell('mut 5'), mutCell('mut [1, 2]'),
    ])
    expect(errs('global g: *mut u32 = mut 5\ntest "t" {\n  let u = mut [2:u8]\n  assert u[0] == 2\n}')).toEqual([mutCell('mut 5', '*mut u32'), mutCell('mut [2:u8]')])
    // Only a data's value: not its address
    expect(errs('data b @ (mut [1, 2]).len = 4:u8')).toEqual([expect.stringContaining('`mut [1, 2]` would be a writable cell')])
    // A view's pointer and length are worked out, not stored
    expect(errs('func f(s: []mut u32) { s.u8.len = 5 }')).toEqual(['cannot assign to a part of a type view: it is worked out from its source, not stored — write to its elements, or to the source'])
    // A data is never none: the cell suggested is the plain pointer
    expect(errs('func f() -> ?*mut [2]u32 => [1, 2]')).toEqual([expect.stringContaining('`data name: *mut [2]u32 = mut [1, 2]`')])
    // In a generic the type a number takes is the instance's
    expect(errs('func z(comptime T: int) -> *mut T => mut 0\nfunc g() -> u32 => z(u32).*')).toEqual([
      expect.stringContaining('declare a `data` cell, store the values into it and use its name'),
    ])
    // A type that points at itself is named without walking it forever
    expect(errs('type Node = (v: i32, next: ?*Node)\nfunc f() -> *mut Node => mut (1, none)')).toEqual([
      expect.stringContaining('`mut (1, none)` would be a writable cell'),
    ])
    // A constructor in a generic is a literal too (a type parameter has none)
    expect(errs('type P = (x: u32, y: u32)\nfunc make(comptime T: type, t: T) -> *mut P => &mut P(1, 2)\nfunc g() -> u32 => make(u8, 1).x'))
      .toEqual(['`mut P(1, 2)` would be a writable cell, which only `data` declares: declare `data name = mut P(1, 2)` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it'])
    expect(errs('func k(x: u32) -> u32 => x\nfunc j() -> u32 => mut k(1)'))
      .toEqual(['mut goes before a literal (an array, a string, a tuple or a constructor), not before k(1)'])
    // The type is written where a data of the literal alone has another that
    // is not given for it: what is declared as told is what was wanted (#433)
    for (const [type, literal, typed] of [
      ['*mut u32', '1:u16', true], ['*mut u32', '1:u32', false], ['*mut u32', '1', true], ['*mut i32', '1', false], ['*mut f32', '1.5', true],
      ['[]mut u32', '[1:u16, 2]', true], ['[]mut u32', '[1:u32, 2]', false], ['*mut [2]u16', '[1:u8; 2]', true],
      ['*mut Pt', 'Pt(1:u8, 2)', false], ['*mut Pt', '(1:u32, 2:u32)', true], ['[]mut u8', '"ab"', false], ['*mut ?*u8', 'none', true],
    ] as [string, string, boolean][]) {
      const told = errs(`type Pt = (x: u32, y: u32)\nfunc f() -> ${type} => mut ${literal}`)
      expect(told).toEqual([mutCell(`mut ${literal}`, typed ? type : undefined)])
      const data = /`(data name.*?)` and/.exec(told[0])?.[1]
      expect(errs(`type Pt = (x: u32, y: u32)\n${data}\nfunc f() -> ${type} => name`)).toEqual([])
    }
    // Where the literal's numbers have no type, the cell is given the one wanted
    expect(errs('func f() -> []mut u8 => [0; 8]')).toEqual([
      'a literal is constant, and a []mut u8 is writable: declare a cell, `data name: []mut u8 = mut [0; 8]`, and use its name, or allocate the memory (lib/stack.ents)',
    ])
    // A build without tests checks no test
    const tested = parse('export func f() -> u32 => 1\ntest "t" {\n  let x = mut 4:u32\n}').module
    expect(tested && typecheck(tested, { includeTests: false }).errors).toEqual([])
    expect(tested && typecheck(tested).errors.map(e => e.message)).toEqual([mutCell('mut 4:u32')])
    expect(errs('data n: *mut u32 = mut 0\ndata a = mut [1, 2]\nfunc f() -> u32 {\n  n.* = 1\n  a[0] = 3\n  return n.*\n}\ntest "t" {\n  data u = mut [2:u8]\n  u[0] = 3\n}')).toEqual([])
    expect(errs('func f() {\n  let n = &0:u32\n  n.* = 1\n  let a = &[1, 2]\n  a[0] = 3\n}')).toEqual([
      'cannot write through const pointer — use *mut for mutable access',
      'cannot write through const pointer — use *mut for mutable access',
    ])
    // Any literal is a writable cell of data, written `mut`, its parts too.
    const put = 'type Pt = (x: i32, y: i32)\nfunc put(p: *mut [2]i32) -> i32 => p[0]\nfunc pts(p: *mut [1]Pt) -> i32 => p[0].x\nfunc rows(p: *mut [1][]mut u8) -> u32 => p.len\nfunc one(p: *mut Pt) -> i32 => p.x\nfunc cell(p: *mut u32) -> u32 => p.*\n'
    const cells = 'data a: *mut [2]i32 = mut [1, 2]\ndata b: *mut [2]i32 = mut [3; 2]\ndata c: *mut [1]Pt = mut [(y: 5, x: 6)]\ndata d: *mut [1][]mut u8 = mut [mut [1:u8, 2]]\ndata e: *mut Pt = mut (1, 2)\ndata g: *mut Pt = mut Pt(1, 2)\ndata h: *mut u32 = mut 1\n'
    expect(errs(`${put}${cells}func f() -> i32 => put(a) + put(b) + pts(c) + rows(d) as i32 + one(e) + one(g) + cell(h) as i32`)).toEqual([])
    expect(errs(`${put}func f() -> i32 => put(&[1, 2]) + one(&(1, 2)) + cell(&1) as i32 + put([1, 2]) + one((1, 2))`)).toEqual([
      `argument 1: ${cell('[1, 2]', '*mut [2]i32')}`,
      `argument 1: ${cell('(1, 2)', '*mut Pt', true)}`,
      `argument 1: ${cell('1', '*mut u32', true)}`,
      `argument 1: ${cell('[1, 2]', '*mut [2]i32')}`,
      'argument 1: cannot assign (int(1), int(2)) to *mut Pt: a writable cell is declared, `data name: *mut Pt = mut (1, 2)`, and used by its name',
    ])
    // In data, the fix is the keyword.
    expect(errs(`${put}data a: *mut [2]i32 = [1, 2]\ndata e: *mut [1]*mut Pt = mut [(1, 2)]`)).toEqual([
      constant('[1, 2]', '*mut [2]i32'),
      'cannot assign (int(1), int(2)) to *mut Pt: write `mut (1, 2)` to lay it out in memory',
    ])
    // What a const `&` holds is constant too (#353 review).
    expect(errs('data p: *[1][]mut u8 = ["x"]\ndata q: *[1][]mut u8 = [mut "x"]')).toEqual([constant('"x"', '[]mut u8')])
    expect(errs('func f() -> u32 {\n  let p: *[1][]mut u8 = &["x"]\n  return p.len\n}')).toEqual([cell('"x"', '[]mut u8')])
    // Where no pointer is wanted, no cell is laid out.
    expect(errs('func pick(a: u32, b: u32) -> u32 => a + b\ndata n = mut 1:u32\nexport func f() -> u32 => pick(n.*, 2)')).toEqual([])
    expect(errs('data t = mut (1:u32, 2:u32)\nfunc pick(a: (u32, u32)) -> u32 => a.0\nexport func f() -> u32 => pick(mut (1, 2))')).toEqual([mutCell('mut (1, 2)', '*mut (u32, u32)')])
    // A cell's contents meet what the pointer points to: no second cell.
    expect(errs('func f() -> *mut *mut (u32, u32) => mut (1, 2)')).toEqual(['cannot assign (int(1), int(2)) to *mut (u32, u32)'])
    // `&mut` before a literal is no spelling of its own: in data, drop the &
    expect(errs('data p: *[1]*mut [3]u8 = [&mut "abc"]')).toEqual([
      '`mut "abc"` is a writable cell of its own already: drop the &',
    ])
    // and elsewhere it is a cell all the same
    expect(errs('func f() -> u32 {\n  let p = &mut "abc"\n  return p.len\n}')).toEqual([mutCell('mut "abc"')])
  })
})

describe('what a literal error says, wherever the literal is', () => {
  const errs = (source: string) => checkModule(source).errors.map(e => e.message)
  // (typed: a data of the literal alone is not what is wanted)
  const cell = (literal: string, type: string, typed = false) =>
    `a literal is constant, and a ${type} is writable: declare a cell, \`data name${typed ? `: ${type}` : ''} = mut ${literal}\`, and use its name, or allocate the memory (lib/stack.ents)`
  const empty = (type: string) => `a literal is constant: write \`[]\` for an empty ${type}`
  const notAString = (quoted: string, type: string) =>
    `cannot assign '${quoted}' to ${type} — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("${quoted}")`

  test('a data slice of a single-quoted literal is told to use double quotes', () => {
    expect(errs("data d: []u8 = 'h'")).toEqual([notAString('h', '[]u8')])
    expect(errs("data d: []u8 = ('h')")).toEqual([notAString('h', '[]u8')])
    expect(errs("data d: []u8 = 'h':[]u8")).toEqual([notAString('h', '[]u8')])
    // A (ptr, len) pair written as numbers is still one.
    expect(errs('data d: []u8 = (104, 105)')).toEqual(['data value must be a literal to lay out: a (ptr, len) pair is a slice already'])
  })

  // A tuple is not an array (2.7). At 0f1b047 one given for a row of a
  // table, an element of a slice of arrays, an array pointer or a framed
  // array was accepted and laid out as zeros.
  test('a tuple given for an array behind a pointer or as a row is refused', () => {
    expect(errs('data g: *[2][3]u8 = [[97, 98, 99], (120, 121, 122)]')).toEqual(['cannot assign (int(120), int(121), int(122)) to [3]u8'])
    expect(errs('data d: [][2]u8 = [(1, 2)]\nfunc f() -> u32 => d.len')).toEqual(['cannot assign (int(1), int(2)) to [2]u8'])
    expect(errs('data r: *[3]u8 = (1, 2, 3)')).toEqual(['cannot assign (int(1), int(2), int(3)) to *[3]u8'])
    expect(errs('func put(p: *[3]u8) -> u8 => p[0]\nfunc f() -> u8 => put((1, 2, 3))')).toEqual(['argument 1: cannot assign (int(1), int(2), int(3)) to *[3]u8'])
    expect(errs('func f() -> u32 {\n  let s: []*[2]u8 = [(1, 2)]\n  return s.len\n}')).toEqual(['cannot assign (int(1), int(2)) to *[2]u8'])
    expect(errs('func f() -> u32 {\n  let s: *[!]u8 = (1, 2)\n  return 0\n}')).toEqual(['cannot assign (int(1), int(2)) to *[!]u8'])
    // What is right stays so: strings as rows, tuples for struct elements,
    // a slice built from its fields.
    expect(errs('type Pt = (x: i32, y: i32)\ndata ok: *[2][3]u8 = [[97, 98, 99], "xyz"]\ndata pts: *[2]Pt = [(1, 2), (y: 4, x: 3)]\nfunc first(p: [*]u8, n: u32) -> []u8 => (len: n, ptr: p)')).toEqual([])
  })

  test('the receiver of a method call is told to declare a cell', () => {
    const source = 'func fill(s: []mut u8) -> u32 => s.len\n'
    expect(errs(`${source}data ok = mut "ok"\nfunc f() -> u32 => "ab".fill() + [1, 2].fill() + ok.fill()`))
      .toEqual([`receiver: ${cell('"ab"', '[]mut u8')}`, `receiver: ${cell('[1, 2]', '[]mut u8', true)}`])
    // mut before "ab".fill() is told to go on the literal itself
    const parsed = parse(`${source}func f() -> u32 => mut "ab".fill()`)
    expect(parsed.errors.map(e => e.shortMessage)).toEqual(['mut goes on the literal itself: write (mut "ab").fill()'])
    expect(parse('func f(x: u8) -> u8 => mut x').errors.map(e => e.shortMessage))
      .toEqual(['mut goes before a literal (an array, a string or a tuple), not before x'])
  })

  test('a generic body has the error a literal has of its own, said once where it is declared', () => {
    const source = 'func fill(s: []mut u8) -> u32 => s.len\nfunc greet(s: []u8) -> u32 => s.len\nfunc take(c: u8) -> u8 => c\nfunc first(p: *u8) -> u8 => p.*\n'
    expect(errs(`${source}func h(comptime T: type, x: T) -> u32 => fill("ab")\nfunc f() -> u32 => h(u8, 1)`))
      .toEqual([`argument 1: ${cell('"ab"', '[]mut u8')}`])
    expect(errs(`${source}func h(comptime T: type, x: T) -> u32 => greet('h') + take("a") + first('a')\nfunc f() -> u32 => h(u8, 1)`))
      .toEqual([
        `argument 1: ${notAString('h', '[]u8')}`,
        `argument 1: cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('a')`,
        `argument 1: cannot assign 'a' to *u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("a")`,
      ])
    // A type parameter is no type a function takes, whatever its arguments.
    expect(errs(`${source}func h(comptime T: type, x: T) -> u32 => greet(x)\nfunc f() -> u32 => h(u8, 1)`))
      .toEqual(["no function 'greet' accepts (T)"])
  })

  test('the fallback of ?? is given for what the whole is given for', () => {
    const source = 'func first(s: []u8) -> u32 => s.len\n'
    // A const slice is wanted: "" needs no mut.
    expect(errs(`${source}func f(x: []mut u8, i: u32) -> u32 => first(x[i..] ?? "")`)).toEqual([])
    expect(errs(`${source}func f(t: [][]mut u8) -> u32 {\n  let s: []u8 = t[0] ?? "ab"\n  return first(s)\n}`)).toEqual([])
    // So for a parameter whose type is inferred from the argument.
    expect(errs('func count(comptime T: type, s: []T) -> u32 => s.len\nfunc f(x: []mut u8, i: u32) -> u32 => count(x[i..] ?? "")')).toEqual([])
    // A mutable one is: it does, and the empty one is [].
    expect(errs(`${source}func f(x: []mut u8, i: u32) -> u32 {\n  let s: []mut u8 = x[i..] ?? ""\n  return s.len\n}`)).toEqual([empty('[]mut u8')])
    expect(errs('func fill(comptime T: type, s: []mut T) -> u32 => s.len\nfunc f(x: []mut u8, i: u32) -> u32 => fill(x[i..] ?? "")')).toEqual([empty('[]mut u8')])
    expect(errs(`${source}func f(x: []mut u8, i: u32) -> u32 {\n  let s = x[i..] ?? ""\n  return s.len\n}`)).toEqual([empty('[]mut u8')])
    expect(errs(`${source}func f(x: []mut u8, i: u32) -> u32 {\n  let s = x[i..] ?? []\n  return s.len\n}`)).toEqual([])
    expect(errs(`${source}func f(x: []mut u8, i: u32) -> u32 {\n  let s = x[i..] ?? "ab"\n  return s.len\n}`)).toEqual([cell('"ab"', '[]mut u8')])
  })
})

describe('a string literal as a slice', () => {
  const errs = (source: string) => checkModule(`type Pt = (x: i32, y: i32)\n${source}`).errors.map(e => e.message)
  const assign = (to: string, element = to.replace(/^\??\[\](mut )?/, '')) =>
    `cannot assign a string literal to ${to} — a string is bytes ([]u8); write the ${element} elements as an array literal${/^[iuf]\d+$/.test(element) ? ' ([1, 2, 3])' : ''}`
  const among = (element: string) =>
    `cannot use a string literal among ${element} elements — a string is bytes ([]u8); write the ${element} elements as an array literal ([1, 2, 3])`

  test('is a slice of elements of one byte', () => {
    for (const type of ['[]u8', '?[]u8', '[]i8', '[]u8#128']) {
      expect(errs(`func f() -> u32 { let s: ${type} = "abc"\n return 1 }`)).toEqual([])
    }
    for (const type of ['[]mut u8', '?[]mut u8', '*mut [3]u8']) {
      expect(errs(`data s: ${type} = mut "abc"`)).toEqual([])
    }
    expect(errs('data names: [][]u8 = ["ab", "c"]\ndata rows: [][][]u8 = [["ab"], ["c", "d"]]\ndata joined: []u8 = ["ab", "c"]')).toEqual([])
  })

  test('is never bools: a bool is 0 or 1, a byte of a string any byte (#417)', () => {
    const bools = "cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])"
    expect(errs('func f() -> u32 { let s: []bool = "abc"\n return s.len }')).toEqual([bools])
    for (const data of ['*[4]bool = ["ab"; 2]', '*[2]bool = "ab"', '[]bool = "ab"', '[*]bool = "ab"', '[]bool = ["ab", true]', '*[1](bool, bool) = "ab"', '[][]bool = ["ab"]']) {
      expect(errs(`data d: ${data}`)).toEqual([bools])
    }
    expect(errs('data d: *[2][2]bool = ["ab", "cd"]')).toEqual([bools, bools])
    expect(errs('func take(b: []bool) -> u32 => b.len\nfunc f() -> u32 => take("ab")')).toEqual([`argument 1: ${bools}`])
    // A type written on the string changes nothing of its bytes
    expect(errs('data d: *[2]bool = ["ab":*[2]u8; 1]')).toEqual([bools])
    // A bool in an enum's payload too
    expect(errs('enum E { A(b: bool), B }\ndata d: *[1]E = x"0002"')).toEqual([bools])
    // Told where it is checked for real, after a look at a method call took it back
    expect(errs('func take(s: []bool) -> u32 => s.len\nfunc plus(x: u32) -> u32 => x + 1\nfunc g() -> u32 => (take("ab") + 1).plus()')).toEqual([`argument 1: ${bools}`])
    // Written as bools, they are
    expect(errs('data d: *[4]bool = [true; 4]\ndata e: []bool = [true, false]')).toEqual([])
  })

  test('is never enum values: a tag names a variant, a byte of a string any byte (#426)', () => {
    const tags = (e: string, variants: string) => `cannot use a string literal as ${e} values — an enum's tag names a variant, and a string's bytes are any byte; write the variants as an array literal ([${variants}])`
    const enums = 'enum E { A, B, C }\nenum F { X(e: E), Y }\n'
    for (const data of ['*[2]E = "ab"', '[]E = "a"', '*[1](n: u8, e: E) = "ab"', '[][]E = ["ab"]']) {
      expect(errs(`${enums}data d: ${data}`)).toEqual([tags('E', 'A, B')])
    }
    expect(errs(`${enums}data d: *[2][2]E = ["ab", "cd"]`)).toEqual([tags('E', 'A, B'), tags('E', 'A, B')])
    expect(errs(`${enums}data d: *[1]F = x"0002"`)).toEqual([tags('F', 'X(...), Y')])
    expect(errs(`${enums}func take(s: []E) -> u32 => s.len\nfunc f() -> u32 => take("ab")`)).toEqual([`argument 1: ${tags('E', 'A, B')}`])
    // Written as variants, they are; plain bytes take a string
    expect(errs(`${enums}data d: *[3]E = [A, B, C]\ndata e: *[2]u8 = "ab"\ndata g: *[1](n: u8, m: u8) = "ab"`)).toEqual([])
  })

  test('is not a slice of anything wider: its bytes are not that many elements', () => {
    for (const type of ['[]u16', '[]u32', '[]mut u32', '?[]u32', '[]u64', '[]f32', '[]f64', '[]Pt', '[][]u8']) {
      expect(errs(`func f() -> u32 { let s: ${type} = "abcd"\n return 1 }`)).toEqual([assign(type)])
    }
  })

  test('wherever it meets the slice type', () => {
    const take = 'func take(xs: []u32) -> u32 => xs.len\n'
    expect(errs(`${take}func f() -> u32 => take("str")`)).toEqual([`argument 1: ${assign('[]u32')}`])
    expect(errs('func f() -> []u32 => "str"')).toEqual([assign('[]u32')])
    expect(errs('func f() -> []u32 { return "str" }')).toEqual([assign('[]u32')])
    expect(errs('func f(c: bool) -> []u16 => if c { "ab" } else { "abcd" }')).toEqual([assign('[]u16'), assign('[]u16')])
    expect(errs('func f(s: []u32) -> u32 { s = "str"\n return s.len }')).toEqual([assign('[]u32')])
    expect(errs('func f(s: []u32) -> u32 { let t: []u32 = s[0..1] ?? "str"\n return t.len }')).toEqual([assign('[]u32')])
    expect(errs('func f() -> u32 { let s = "str":[]u32\n return s.len }')).toEqual([assign('[]u32')])
    expect(errs('data d: []u32 = "str"')).toEqual([assign('[]u32')])
    expect(errs('global g: []u32 = "str"')).toEqual([assign('[]u32')])
    expect(errs('type R = (name: []u32, n: i32)\nfunc f() -> u32 { let r = R("str", 1)\n return r.n as u32 }')).toEqual([
      `field name: ${assign('[]u32')}`,
    ])
    expect(errs('type R = (name: []u32, n: i32)\ndata rs: []R = [("str", 1)]')).toEqual([assign('[]u32')])
  })

  test('nor one of the elements of a slice of anything wider', () => {
    expect(errs('data d: []i32 = [1, "ab"]')).toEqual([among('i32')])
    expect(errs('data d: []u32 = ["abc"; 2]')).toEqual([among('u32')])
    expect(errs('data d: []u32 = [[1, 2], ["abc"]]')).toEqual(['cannot assign [2]int(1|2) to u32', 'cannot assign [1]*[3]u8 to u32'])
    expect(errs('data d: []u32 = [("abc")]')).toEqual([among('u32')])
    expect(errs('data d: [][]u16 = ["ab", [1, 2]]')).toEqual([assign('[]u16')])
    expect(errs('data d: [][]u32 = [["abc"], [1, 2]]')).toEqual([among('u32')])
    expect(errs('data d: *[2][]u32 = ["abc", "de"]')).toEqual([assign('[]u32'), assign('[]u32')])
    // A struct inside a nested literal is checked as any struct is.
    expect(errs('data d: [][1]Pt = [[(1, 2)], [(3, 4)]]')).toEqual([])
    expect(errs('data d: [][1]Pt = [[("abc", 1)]]')).toEqual(['cannot assign *[3]u8 to i32'])
    // and an array is no struct
    expect(errs('data d: []Pt = [[(1, 2)], [(3, 4)]]')).toEqual(['cannot assign [1](int(1), int(2)) to Pt', 'cannot assign [1](int(3), int(4)) to Pt'])
  })

  test('behind a pointer there is no length to get wrong', () => {
    expect(errs('data a: *[2]u16 = "abcd"\ndata b: [*]u32 = "abcd"\ndata d: *[!]u8 = "abc"')).toEqual([])
  })

  test('the same bytes are rejected when they come from a variable', () => {
    expect(errs('data s = "str"\nfunc take(xs: []u32) -> u32 => xs.len\nfunc f() -> u32 => take(s)')).toEqual([
      'argument 1: cannot assign *[3]u8 to []u32',
    ])
  })
})

describe('the values in a literal that is laid out', () => {
  const errs = (source: string) => checkModule(`type Pt = (x: i32, y: i32)\n${source}`).errors.map(e => e.message)

  test('the value of a repeat literal meets the element type, as an element of an array literal does', () => {
    // These were laid out as they came: three bytes as three u32s, 300 as 44.
    expect(errs('data d: []u32 = [true; 3]')).toEqual(['cannot assign bool to u32'])
    expect(errs('data d: *[3]u32 = [1.5; 3]')).toEqual(['cannot assign float(1.5) to u32'])
    expect(errs('data d: []u8 = [300; 3]')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('data d: []Pt = [5; 3]')).toEqual(['cannot assign int(5) to Pt'])
    expect(errs('func f() -> u32 { let d: []u32 = &[true; 3]\n return d.len }')).toEqual(['cannot assign bool to u32'])
    expect(errs('type R = (v: []u32, n: i32)\ndata rs: []R = [([true; 3], 1)]')).toEqual(['cannot assign bool to u32'])
    expect(errs('data z: *mut [4]u8 = mut [0; 4]\ndata w: []f32 = [1.0; 2]\ndata t: []u32 = [7:u8; 3]\ndata b: []bool = [true; 2]\ndata p: []Pt = [(1, 2); 2]')).toEqual([])
  })

  test('a value known at run time widens to the element type or is an error', () => {
    const result = checkModule('func f(n: i32) -> i64 { let d: *[3]i64 = &[n; 3]\n return d[2] }')
    expect(result.errors).toEqual([])
    const widened = [...result.coercions].find(([expr]) => expr.kind === 'IdentExpr' && expr.name === 'n')
    expect(widened && typeToString(widened[1])).toBe('i64')
    expect(errs('func take(s: []f64) -> u32 => s.len\nfunc f(n: f32) -> u32 => take(&[n; 3])')).toEqual([])
    expect(errs('func f(n: i32) -> u8 { let d: *[3]u8 = [n; 3]\n return d[2] }')).toEqual(['cannot assign i32 to u8'])
    expect(errs('func f(x: f64) -> u32 { let d: []i32 = [x; 3]\n return d.len }')).toEqual(['cannot assign f64 to i32'])
  })

  test('so do the elements of a literal inside another', () => {
    expect(errs('data d: [][]u32 = [[true, false], [3, 4]]')).toEqual(['cannot assign bool to u32', 'cannot assign bool to u32'])
    expect(errs('data d: [][]u32 = [[1.5, 2:u32], [3, 4]]')).toEqual(['cannot assign float(1.5) to u32'])
    expect(errs('data d: *[2][2]u32 = [[1.5; 2], [3:u32, 4]]')).toEqual(['cannot assign float(1.5) to u32'])
    expect(errs('data d: [][]u8 = [[300, 1], [3, 4]]')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('data d: [][]u32 = [[1, 2], [3, 4]]\ndata e: *[2][2]u8 = [[1, 2], [3, 4]]')).toEqual([])
  })

  test('a tuple given for data of a number or a bool meets it; one given for a pointer to a struct is laid out', () => {
    expect(errs('data t: *u32 = (1, 2)\ndata b: *bool = (1, 2)')).toEqual(['cannot assign (int(1), int(2)) to u32', 'cannot assign (int(1), int(2)) to bool'])
    // 3.2: the type written is the name's (#204, #80)
    expect(errs('data p: *mut Pt = mut (0, 0)\ndata q: *(u32, u32) = (1, 2)\ndata s: *Pt = (1, 2)')).toEqual([])
    // and the value's type is refused, with the pointer to write (#71)
    expect(errs('data s: Pt = (1, 2)\ndata c: [3]i32 = mut [1, 2, 3]')).toEqual([
      "the type written on data is the name's, a pointer to what is laid out: write `*Pt`",
      "the type written on data is the name's, a pointer to what is laid out: write `*mut [3]i32`",
    ])
    // A *mut needs a mut literal
    expect(errs('data p: *mut Pt = (0, 0)')).toEqual(['a literal is constant: write `mut (0, 0)` for a *mut Pt'])
    // A tuple is no element of numbers (#287)
    expect(errs('data a: *[2]u32 = [(1, 2), 7]')).toEqual(['cannot assign (int(1), int(2)) to u32'])
  })
})

describe('a slice from a pointer and a length', () => {
  test('is a value, not a literal for the data section', () => {
    const result = checkModule(`
      type Spot = (c: i32, di: i32)
      type Lane = (cells: []i32, at: Spot)
      global lanes: []Lane = (8 as [*]Lane, 0)
      global rows: [][]i32 = (8 as [*][]i32, 0)
      func f(p: [*]u8, q: [*][]i32, n: u32) -> u32 {
        let s: []u8 = (p, n)
        let all: [][]i32 = (q, n)
        return s.len + all.len
      }
    `)
    expect(result.errors).toEqual([])
    expect(result.literals).toEqual([])
  })

  test('its parts are a pointer to the elements and a length an i32 holds', () => {
    const errs = (body: string) =>
      checkModule(`func f(p: [*]i32, m: [*]mut i32, n: u32, w: u64, b: u8, i: i32) {\n${body}\n}`).errors.map(e => e.message)
    expect(errs('let s: []i32 = (p, n)\nlet t: []i32 = (m, b)\nlet u: []mut i32 = (m, i)\nlet z: []i32 = (8 as [*]i32, 0)')).toEqual([])
    // Only as makes an address of a number.
    expect(errs('let z: []i32 = (64, 2)')).toEqual(["slice pointer: cannot assign int(64) to [*]i32: an address needs an explicit cast (64 as [*]i32)"])
    expect(errs('let s: []mut i32 = (p, n)')).toEqual(['slice pointer: cannot assign [*]i32 to [*]mut i32'])
    expect(errs('let s: []u8 = (p, n)')).toEqual(['slice pointer: cannot assign [*]i32 to [*]u8'])
    expect(errs('let s: []i32 = (n, n)')).toEqual(['slice pointer: cannot assign u32 to [*]i32'])
    expect(errs('let s: []i32 = (p, w)')).toEqual(['slice length: cannot assign u64 to u32'])
    expect(errs('let s: []i32 = (p, 2.5)')).toEqual(['slice length: cannot assign float(2.5) to u32'])
  })

  test('no other tuple is a slice, in a variable or in a global', () => {
    const errs = (source: string) => checkModule(source).errors.map(e => e.message)
    expect(errs('global g: []mut i32 = (0)')).toEqual(['cannot assign int(0) to []mut i32'])
    expect(errs('global g: []i32 = (1, 2, 3)')).toEqual(['cannot assign (int(1), int(2), int(3)) to []i32'])
    expect(errs('type R = (name: []u8, n: i32)\nglobal g: R = ((0), 1)')).toEqual(['cannot assign int(0) to []u8'])
    expect(errs('func f() { let s: []i32 = () }')).toEqual(['cannot assign () to []i32'])
    expect(errs('func f() { let s: []u8 = (len: 3) }')).toEqual(['[]u8 expects 2 fields, got 1: no value for ptr'])
    expect(errs('func take(s: []u8) {}\nfunc f() { take((1, 2, 3)) }')).toEqual([
      'argument 1: cannot assign (int(1), int(2), int(3)) to []u8',
    ])
  })

  test('is not the value of a data declaration: there is nothing to lay out', () => {
    // These built invalid wasm, or threw while the data section was laid out.
    const errs = (source: string) => checkModule(source).errors.map(e => e.message)
    const message = 'data value must be a literal to lay out: a (ptr, len) pair is a slice already'
    expect(errs('data s: []i32 = (64 as [*]i32, 3)')).toEqual([message])
    expect(errs('data s = ((64 as [*]i32, 3)):[]i32')).toEqual([message])
    expect(errs('type Bytes = []u8\ndata s: Bytes = (64 as [*]u8, 3)')).toEqual([message])
    // A struct of two fields is a literal, and so is an array of pairs.
    expect(errs('type Point = (x: i32, y: i32)\ndata p: *Point = (1, 2)\ndata q = (1, 2)\ndata lists: [][]i32 = [(64 as [*]i32, 3)]')).toEqual([])
  })

  test('an element of an array of slices is checked as a slice too', () => {
    const errs = (source: string) => checkModule(source).errors.map(e => e.message)
    expect(errs('data lists: [][]i32 = [(64 as [*]i32, 3), [1, 2], ((8 as [*]i32, 0))]')).toEqual([])
    expect(errs('data lists: [][]i32 = [(1.5, 2.5)]')).toEqual([
      'slice pointer: cannot assign float(1.5) to [*]i32',
      'slice length: cannot assign float(2.5) to u32',
    ])
    expect(errs('data lists: [][]i32 = [(0, 3, 4)]')).toEqual(['cannot assign (int(0), int(3), int(4)) to []i32'])
    expect(errs('func f(n: u64) { let lists: [][]u8 = &[("ab", n)] }')).toEqual(['slice length: cannot assign u64 to u32'])
  })

  test('(x) is x: a slice, a string, an array literal or a pair in parentheses is that slice', () => {
    const result = checkModule(`
      global g: []u8 = ("abc")
      func take(s: []u8) -> u32 => s.len
      func f(s: []u8, p: [*]u8) -> u32 {
        let a: []u8 = (s)
        let b: []i32 = &([1, 2, 3])
        let c: []u8 = ((p, 2))
        return take((s)) + take(("ab")) + a.len + b.len + c.len
      }
    `)
    expect(result.errors).toEqual([])
  })
})

describe('defer', () => {
  test('defer takes a call', () => {
    const result = checkModule(`func g(x: u32) {}\nfunc f(n: u32) {\n  defer if n > 0 { g(1) }\n  defer n + 1\n}`)
    expect(result.errors.map(e => e.message)).toEqual(['defer takes a call: defer f(x)', 'defer takes a call: defer f(x)'])
  })

  test('a deferred call cannot return', () => {
    const result = checkModule(`func g(x: u32) {}\nfunc f(n: u32) { defer g(if n > 0 { return } else { 1 }) }`)
    expect(result.errors.map(e => e.message)).toEqual(['cannot return from inside a deferred expression'])
  })

  test('a deferred call cannot break or continue an outer loop', () => {
    const result = checkModule(`
      func g(x: u32) {}
      func f(n: u32) {
        loop {
          defer g(if n > 1 { break } else { 1 })
          defer g(if n > 2 { continue } else { 1 })
          break
        }
      }
    `)
    expect(result.errors.map(e => e.message)).toEqual(['cannot break out of a deferred expression', 'cannot continue out of a deferred expression'])
  })

  test('a loop inside a deferred call can break and continue', () => {
    const result = checkModule(`
      func g(x: u32) {}
      func f() {
        defer g(if true {
          for j in 3 {
            continue when j == 1
            break when j == 2
          }
          1
        } else { 2 })
      }
    `)
    expect(result.errors).toHaveLength(0)
  })
})

describe('missing return', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('a block body with a result must return', () => {
    expect(errs(`func f(x: i32) -> i32 { let y = x }`)).toContain("a block body returns with 'return x'; for a single expression write '=> x'")
    expect(errs(`func f(x: i32) -> i32 {
      return 1 when x > 0
    }`)).toContain("a block body returns with 'return x'; for a single expression write '=> x'")
  })

  test('a bare return needs a value in a function with results', () => {
    expect(errs(`func sign(x: i32) -> i32 {
      if x < 0 { return }
      return 1
    }`)).toEqual(['return needs a value: the function returns i32'])
    expect(errs(`func f(x: i32) -> (i32, f64) {
      return when x < 0
      return (x, 1.0)
    }`)).toEqual(['return needs a value: the function returns (i32, f64)'])
  })

  test('a bare return reads all named results', () => {
    expect(errs(`func f(x: i32) { return when x < 0 }`)).toEqual([])
    expect(errs(`func divmod(a: u32, b: u32) -> (q: u32, r: u32) {
      return when b == 0
      return (a / b, a % b)
    }`)).toEqual([
      "'q' may be unassigned here: assign it on every path before returning",
      "'r' may be unassigned here: assign it on every path before returning",
    ])
  })

  test('returns on every path are accepted', () => {
    expect(errs(`func f(x: i32) -> i32 { return x }`)).toEqual([])
    expect(errs(`func f(x: i32) -> i32 {
      if x > 0 { return 1 } elif x < 0 { return -1 } else { return 0 }
    }`)).toEqual([])
    expect(errs(`func f(x: i32) -> i32 {
      loop {
        return x when x > 10
      }
    }`)).toEqual([])
  })

  test('a chain of if lets that names every variant, where every branch returns, is accepted', () => {
    expect(errs(`enum D { A, B }
    func f(d: D) -> i32 {
      if let A = d { return 1 } elif let B = d { return 2 }
    }`)).toEqual([])
    expect(errs(`enum D { A, B, C }
    func f(d: D) -> i32 {
      if let A = d { return 1 } elif let B = d { return 2 }
    }`)).toContain("a block body returns with 'return x'; for a single expression write '=> x'")
  })

  test('a loop that can break can reach the end', () => {
    expect(errs(`func f(x: i32) -> i32 {
      loop {
        break when x > 10
      }
    }`)).toContain("a block body returns with 'return x'; for a single expression write '=> x'")
  })

  test('a trailing value does not assign named results', () => {
    for (const body of ['', '(1, 2)', 'if c { (1, 2) } else { (3, 4) }']) {
      expect(errs(`func f(c: bool) -> (x: i32, y: i32) { ${body} }`)).toEqual([
        "'x' may be unassigned here: assign it on every path before returning",
        "'y' may be unassigned here: assign it on every path before returning",
      ])
    }
    expect(errs(`func unknown() -> (x: u32, y: u32) => (x, 2)`)).toEqual(["unknown identifier 'x'"])
    expect(errs(`func f(x: i32) { let y = x }`)).toEqual([])
  })
})

describe('if expressions as values', () => {
  // The value is the last expression of each branch, whatever kind it is.
  test('an operator, an index or a field in the first branch gives the value its type', () => {
    const source = `
      type Pair = (x: i32, y: i32)
      func f(c: bool, p: i32, l: i32, xs: [*]i32, pair: Pair) -> i32 {
        let a = if c { p - l } else { -1 }
        let b = if c { xs[2] } else { -1 }
        let d = if c { pair.x } else { -1 }
        return a + b + d
      }
    `
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    for (const name of ['a', 'b', 'd']) {
      expect(typeAt(result, source.indexOf(`let ${name} =`) + 4)).toBe('i32')
    }
  })
})

describe('operand types', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('operands widen to a common type', () => {
    expect(errs(`
      func a(r: f64, n: i32) -> f64 => r * n to f64
      func b(n: i32, r: f64) -> bool => n to f64 < r
      func c(x: u8, y: i16, z: i64) -> i64 => x + y + z
      func d(x: f32, y: f64) -> f64 => x / y
      func e(x: u32, y: i64) -> bool => x == y
      func f(x: f32, n: u16) -> f32 => x - n to f32
    `)).toEqual([])
  })

  test('the checker records each widening for codegen', () => {
    const result = checkModule(`func f(a: i32, b: i64) -> i64 => a + b`)
    const widened = [...result.coercions].map(([expr, type]) => [expr.kind === 'IdentExpr' ? expr.name : expr.kind, typeToString(type)])
    expect(widened).toEqual([['a', 'i64']])
  })

  test('types neither of which holds the other need a cast', () => {
    expect(errs(`func f(a: i32, b: u64) -> bool => a < b`)).toEqual(["mismatched operands for '<': i32 and u64 (write a cast, as in x as T)"])
    expect(errs(`func f(a: i64, b: f32) -> bool => a == b`)).toEqual(["an integer never becomes a float implicitly: write a to f32"])
    expect(errs(`func f(a: i32, b: u32, x: f32) -> bool => a < b && a == x`)).toEqual(["mismatched operands for '<': i32 and u32 (write a cast, as in x as T)", "an integer never becomes a float implicitly: write a to f32"])
    expect(errs(`func f(a: i64, b: f64) { let x = a * b }`)).toEqual(["an integer never becomes a float implicitly: write a to f64"])
    expect(errs(`func f(a: i8, b: u8) { let x = a + b }`)).toEqual(["mismatched operands for '+': i8 and u8 (write a cast, as in x as T)"])
  })

  test('bool is not a number', () => {
    expect(errs(`func f(a: bool, b: i32) { let x = a + b }`)).toEqual(["'+' cannot be applied to bool: cast it to an integer first"])
    expect(errs(`func f(a: bool) { let x = -a }`)).toEqual(["'-' needs a number, not bool"])
    expect(errs(`func f(a: bool, b: bool) -> bool => a == b && (a | b) != (a ^ b)`)).toEqual([])
  })

  test('integer operators reject floats', () => {
    expect(errs(`func f(a: f64) { let x = a % 2.0 }`)).toEqual(["'%' needs integer operands, not f64"])
    expect(errs(`func f(a: f64, b: f64) { let x = a & b }`)).toEqual(["'&' needs integer operands, not f64"])
    expect(errs(`func f(a: f32) { let x = a << 1 }`)).toEqual(["'<<' needs integer operands, not f32"])
    expect(errs(`func f(a: f64) { let x = ~a }`)).toEqual(["'~' needs an integer, not f64"])
    // Integer constants stay integers: 7 % 2 is the integer 1, given as 1.0
    expect(errs(`func f() { let x: f32 = 7 % 2 }`)).toEqual(["integer literal at f32: floats have no '%', so write the value as a float"])
    expect(errs(`func f() { let x: f32 = 7.0 % 2 }`)).toEqual(["'%' needs integer operands, not float(7)"])
  })

  test('logical operators and conditions take bools only', () => {
    expect(errs(`func f(a: i32, b: bool) -> bool => a && b`)).toEqual(["operand of '&&' must be bool, not i32"])
    expect(errs(`func f(a: i64) -> bool => !a`)).toEqual(["operand of '!' must be bool, not i64"])
    expect(errs(`func f(a: i32) { if a { } }`)).toEqual(['condition must be bool, not i32'])
    expect(errs(`func f(a: f64) { while a { break } }`)).toEqual(['condition must be bool, not f64'])
    expect(errs(`func f(a: i64) { return when a }`)).toEqual(['condition must be bool, not i64'])
    expect(errs(`func f(a: i64) { assert a }`)).toEqual(['condition must be bool, not i64'])
    expect(errs(`func f(a: i32) { if a != 0 { } }`)).toEqual([])
  })

  test('a shift takes any integer count and has its value\'s type (#465)', () => {
    const source = `func f(a: i32, n: u8, w: u64) {
      let x = a >> n
      let y = a << w
      let z = 1 << w
    }`
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    expect(typeAt(result, source.indexOf('x ='))).toBe('i32')
    expect(typeAt(result, source.indexOf('y ='))).toBe('i32')
    // (a constant shifted is a constant: its default, or the type it is used as)
    expect(typeAt(result, source.indexOf('z ='))).toBe('i32')
    expect(errs('func f(w: u64) -> u64 => 1 << w')).toEqual(['cannot assign i32 to u64: type the literal, (1:u64) << w'])
    expect(errs('func table(n: u32) {}\nfunc f(bits: u32) { table(1 << bits) }')).toEqual(['argument 1: cannot assign i32 to u32: type the literal, (1:u32) << bits'])
    expect(errs('func f(bits: u32) -> u32 => -1 << bits')).toEqual(['cannot assign i32 to u32'])
    expect(errs('func f(w: u64) -> u64 => 1:u64 << w')).toEqual([])
    expect(errs('func f(v: u16, h: u64) -> u16 => v << h')).toEqual([])
    expect(errs('func f(a: u8, b: u64) -> u8 {\n let w: u8 = a\n w = w << b\n return w\n}')).toEqual([])
    expect(errs('func f(i: u32) -> u32 => ~(1:u32 << (i & 31))')).toEqual([])
  })

  test('a rotation stays in the value\'s type, whatever the count\'s', () => {
    const source = `func f(a: u16, w: u64) {
      let x = a <<< w
      let y = a >>> w
    }`
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    expect(typeAt(result, source.indexOf('x ='))).toBe('u16')
    expect(typeAt(result, source.indexOf('y ='))).toBe('u16')
  })

  test('constants take the type they are used as, each literal by its own value', () => {
    expect(errs(`func f() {
      let a: f32 = 1.0 + 42.0
      let b: f32 = 1.0:f32 + 16777216.0
      let c: f64 = 1.0 + 2.0
      let d: i64 = 2 * (3 + 4)
    }`)).toEqual([])
    expect(errs(`func f() { let z: f32 = 1.0 + 16777217 }`)).toEqual(['integer and float literals do not mix: write 16777217.0'])
    expect(errs(`func f() { let z: u8 = 200 + 100 }`)).toEqual(['cannot assign int(300) to u8'])
    expect(errs(`func f(n: i32) -> i32 => n * 1.5`)).toEqual(['float literal 1.5 meets i32: write n to f64'])
  })

  test('a complement of a constant is its exact value', () => {
    // The complement of a typed constant has its type's bits.
    expect(errs(`func f(x: u32, y: u8, z: u64, w: u128) {
      let a = x & ~3:u32
      let b: u32 = ~0:u32
      let c = y & ~1:u8
      let d = z & ~0xff:u64
      let e: u8 = ~0xf:u8
      let g = x == ~0:u32
      let h = w ^ ~0:u128
      x &= ~7:u32
    }`)).toEqual([])
    // ~3 is -4: beside a u32 it makes an i64, and beside a u64 nothing.
    expect(errs(`func f(x: u32) -> u32 => x & ~3`)).toEqual(['cannot assign int(-4) to u32'])
    expect(errs(`func f(z: u64) -> u64 => z & ~0xff`)).toEqual(['cannot assign int(-256) to u64'])
    expect(errs(`func f() { let b: u32 = ~0 }`)).toEqual(['cannot assign int(-1) to u32'])
    expect(errs(`func f() { let a: u8 = ~300 }`)).toEqual(['cannot assign int(-301) to u8'])
    expect(errs(`func f() { let a: u32 = ~0 - 1 }`)).toEqual(['cannot assign int(-2) to u32'])
    expect(errs(`func f(x: u32) -> u32 => x & -4`)).toEqual(['cannot assign int(-4) to u32'])
    // A range is a bound on the value, not a width.
    expect(errs(`func f() { let i: u32#8 = ~3 }`)).toEqual(['cannot assign int(-4) to u32#8'])
    // an integer constant's complement is an integer, -4, which meets the f64 as -4.0
    expect(errs(`func f(x: f64) -> f64 => x * ~3`)).toEqual(["integer literal at f64: floats have no '~', so write the value as a float"])
  })

  test('a range comes only from a constant whose value is known', () => {
    const index = (expr: string) => errs(`data t = [0:u8; 16]\nfunc f(x: u32, c: bool, k: i32) -> u8 => t[${expr}]`)
    const unproven = ["runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"]
    expect(index('x >> 28')).toEqual([])
    expect(index('x & (3 | 12)')).toEqual([])
    expect(index('x % (4 * 4)')).toEqual([])
    // An if of constants is no constant: an i32 known only at run time.
    expect(index('x >> (if c { 1 } else { 28 })')).toEqual(unproven)
    expect(index('x >> (if k == 0 { 28 } else { 0 })')).toEqual(unproven)
    expect(index('x & (if c { 3 } else { 15 })')).toEqual(unproven)
    // ~15:u32 is 4294967280, which bounds nothing below 16
    expect(index('x & ~15:u32')).toEqual(['index type u32#4294967281 may exceed *[16]u8 bounds (max index 4294967280 >= 16) — narrow the index range to fit, or use \'??\''])
    expect(index('x & (~0 & 7 | 16)')).toEqual(['cannot assign int(-1) to u32', 'index type u32#24 may exceed *[16]u8 bounds (max index 23 >= 16) — narrow the index range to fit, or use \'??\''])
  })

  test('every possible float must fit the integer it is cast to', () => {
    const cast = (branches: string) => errs(`func f(p: bool) -> u8 => (if p ${branches}) to u8`)
    expect(cast('{ -1.5 } else { 1.0 }')).toEqual(['-1.5 is out of the range of u8'])
    expect(cast('{ 1.0 } else { -1.5 }')).toEqual(['-1.5 is out of the range of u8'])
    expect(cast('{ 1.0 } else { 256.5 }')).toEqual(['256.5 is out of the range of u8'])
    expect(cast('{ 1.0 } else { if p { 0.0 / 0.0 } else { 2.0 } }')).toEqual(["divisor of '/' may be zero"])
    expect(cast('{ -0.5 } else { 255.5 }')).toEqual([])
  })

  test('a literal shift count is below the width of the type shifted', () => {
    const index = (type: string, size: number, expr: string) => errs(`data t = [0:u8; ${size}]\nfunc f(x: ${type}) -> u8 => t[${expr}]`)
    const past = (count: number, type: string, width: number) => [`shift count ${count} is not below the width of ${type}, ${width} bits`]
    // Every count in a literal type must fit.
    expect(index('u32', 16, 'x >> 32')).toEqual(past(32, 'u32', 32))
    expect(index('u32', 16, 'x >> (16 + 16)')).toEqual(past(32, 'u32', 32))
    expect(index('u32', 16, 'x >> 60')).toEqual(past(60, 'u32', 32))
    expect(index('u32', 16, 'x >> 28')).toEqual([])
    expect(index('u8', 1, 'x >> 8')).toEqual(past(8, 'u8', 8))
    expect(index('u8', 2, 'x >> 7')).toEqual([])
    expect(index('u16', 1, 'x >> 16')).toEqual(past(16, 'u16', 16))
    expect(errs('func f(x: u32) -> u32 => x >>> 32')).toEqual(past(32, 'u32', 32))
    // A rotation keeps every bit: no range.
    const unproven = (size: number) => [`runtime index on *[${size}]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })`]
    expect(index('u32', 16, 'x >>> 28')).toEqual(unproven(16))
    expect(index('u32', 16, 'x <<< 4')).toEqual(unproven(16))
    // 64 bits, and the wide integers.
    const ranged = (type: string, range: number, count: number) => errs(`func f(x: ${type}) { let i: ${type}#${range} = x >> ${count} }`)
    expect(ranged('u64', 16, 60)).toEqual([])
    expect(ranged('u64', 16, 64)).toEqual(past(64, 'u64', 64))
    expect(ranged('u128', 16, 124)).toEqual([])
    expect(ranged('u128', 1, 128)).toEqual(past(128, 'u128', 128))
    expect(ranged('u256', 1, 256)).toEqual(past(256, 'u256', 256))
    // Literal shifts have no machine width
    expect(errs(`func f() -> u32 => 60 >> 34`)).toEqual([])
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[16 >> 32] = 1 }`)).toEqual([])
    expect(errs(`func f() -> u32 => 1 >> 300`)).toEqual([])
    expect(errs(`func f() -> u128 => 1 << 100`)).toEqual([])
    expect(errs(`func f() -> u128 => 1:u128 << 100`)).toEqual([])
    // a typed one in its own width, in a def too
    expect(errs(`def top = 1:u128 << 100\nfunc f() -> u128 => top`)).toEqual([])
    // and is 0 to the width less one: no negative count
    expect(errs(`func f() -> u32 => 1 >> (-1)`)).toEqual(['shift count -1 is negative'])
    expect(errs(`func f(x: i32) -> i32 => x >> (-1)`)).toEqual(['shift count -1 is negative'])
    // in abs, min, max and a def too
    expect(errs(`def k = 1 >> 300\nfunc f() -> u32 => (1 >> 70).abs()`)).toEqual([])
    // The rotation itself is a run-time count. Its own count is checked.
    expect(errs(`func f(x: u8) -> u8 => x >> (1 <<< 3)`)).toEqual([])
    expect(errs(`func f(x: u8) -> u8 => x >> (1 <<< 32)`)).toEqual(past(32, 'i32', 32))
    expect(errs(`func f(x: u8, p: bool) -> u8 => x >>> (if p { 8 } else { 0 })`)).toEqual(past(8, 'u8', 8))
    expect(errs(`func f(x: u8, p: bool) { x <<= if p { 0 } else { 8 } }`)).toEqual(past(8, 'u8', 8))
    expect(errs(`func f(p: bool) -> i32 => 1 << (if p { 32 } else { 0 })`)).toEqual(['cannot assign int(4294967296|1) to i32: write a type'])
    expect(errs(`func f(p: bool) -> i32 => 1 <<< (if p { 0 } else { -1 })`)).toEqual(['shift count -1 is negative'])
    // An x <<= is checked as x << is
    expect(errs(`func f(x: u32) -> u32 {\n  let y = x\n  y <<= 33\n  return y\n}`)).toEqual(past(33, 'u32', 32))
    // A count known only at run time is taken modulo the width.
    expect(errs(`func f(x: u32, n: u32) -> u32 => x >> n`)).toEqual([])
  })

  test('a loop count is an integer of at most 32 bits', () => {
    const loop = (type: string) => errs(`func f(n: ${type}) -> u32 {\n  let t: u32 = 0\n  for i in n { t += i }\n  return t\n}`)
    for (const type of ['u8', 'i8', 'u16', 'i16', 'u32', 'i32', 'u32#9']) expect(loop(type)).toEqual([])
    for (const type of ['i64', 'u64', 'u128', 'f32', 'f64', 'bool']) {
      expect(loop(type)).toEqual([`a loop count must be an integer of at most 32 bits, not ${type}`])
    }
  })

  test('a compound assignment keeps a range only where x = x op v would', () => {
    // x op= v is x = x op v: the result goes back into x, so it has to fit
    // x's range, or an index the range proved would pass the end.
    const over = (result: string, range: string, op: string) => [`cannot assign ${result} to ${range} (the result of '${op}')`]
    // Through a parameter and an element of a ranged type.
    expect(errs('data buf = mut [0:u8; 16]\nfunc f(i: u32#16) {\n  i += 1\n  buf[i] = 1\n}')).toEqual(over('u32#17', 'u32#16', '+='))
    expect(errs('data buf = mut [0:u8; 16]\nfunc f(i: u32#16) {\n  i <<= 3\n  buf[i] = 1\n}')).toEqual(over('u32', 'u32#16', '<<='))
    expect(errs('data buf = mut [0:u8; 16]\nfunc f(i: u32#16) {\n  i = i + 1\n  buf[i] = 1\n}')).toEqual(['cannot assign u32#17 to u32#16'])
    expect(errs('data buf = mut [0:u8; 16]\nfunc f(i: u32#16) {\n  i &= 7\n  i >>= 1\n  i %= 9\n  i += 0\n  buf[i] = 1\n}')).toEqual([])
    expect(errs('data g: *mut [4]u8#4 = mut [0; 4]\nfunc f(k: u32#4) {\n  g[k] += 1\n}')).toEqual(over('u8#5', 'u8#4', '+='))
    // A let's range is no type: it holds up to the variable's first
    // assignment, after which the index is no longer known to be in range.
    const body = (init: string, update: string) => errs(`data buf = mut [0:u8; 16]\nfunc f(x: u32) {\n  let i = ${init}\n  ${update}\n  buf[i] = 1\n}`)
    const unproven = ['writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])']
    expect(body('x & 15', 'i += 1')).toEqual(unproven)
    expect(body('x & 15', 'i &= 7')).toEqual(unproven)
    expect(body('x & 15', 'let j = i')).toEqual([])
  })

  test('every part of a constant expression must fit', () => {
    const index = (expr: string) => errs(`data t = mut [0:u8; 16]\nfunc f(x: u32) -> u8 => t[${expr}]`)
    // An index defaults to i32. The same expression as a u32 mask cannot use -1.
    expect(index('(0 - 1) / 268435455')).toEqual([])
    expect(index('(1 - 2) % 20 + 1')).toEqual([])
    expect(index('x & ((0 - 1) / 268435455)')).toEqual(['cannot assign int(-1) to u32'])
    expect(errs(`func f() -> u32 => 2 - 3`)).toEqual(['cannot assign int(-1) to u32'])
    expect(errs(`func f() -> u8 => 100 - 200`)).toEqual(['cannot assign int(-100) to u8'])
    expect(errs(`func f() -> u32 => 5000000000 - 4999999999`)).toEqual(['cannot assign int(5000000000) to u32', 'cannot assign int(4999999999) to u32'])
    expect(errs(`func f() -> u32 => 3 - 2`)).toEqual([])
    expect(errs(`func f() -> i32 => -(-2147483648 / -1)`)).toEqual(['cannot assign int(2147483648) to i32: write a type'])
    expect(errs(`func f() -> u32 => ~(0 - 1)`)).toEqual(['cannot assign int(-1) to u32'])
    expect(errs(`func f() -> i8 => -128`)).toEqual([])
    // ~0 >> 28 is -1; a typed constant's operators are its type's: ~0:u32 >> 28 is 15.
    expect(index('~0 >> 28')).toEqual(['index -1 out of bounds for *mut [16]u8'])
    expect(index('(~0:u32 >> 28) + 1')).toEqual(['index 16 out of bounds for *mut [16]u8'])
    expect(index('x & (~0:u32 >> 28)')).toEqual([])
    // A range and a count come from the exact value.
    expect(errs(`def n = 8\ndata two = [7:u32, 9]\nfunc f() -> u32 { let t: u32 = 0\n for k in n / 4 { t += two[k] }\n return t }`)).toEqual([])
    expect(errs(`data t = [1:u32, 2, 3]\nfunc f() -> u32 { let s: u32 = 0\n for i in 2 - 3 { s += t[i] }\n return s }`))
      .toEqual(["runtime index on *[3]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
    // A signed type holds -1 as it is: -64 / 4 + 17 is 1.
    expect(errs(`data t = mut [0:u8; 16]\nfunc f(x: i32) -> i32 { let i: i32 = (0 - 64) / 4 + 17\n return i }`)).toEqual([])
    // An if of constants is no constant operand: beside constants alone it is an i32.
    expect(errs(`func f(c: bool) -> i32 { let v = if c { 2147483647 } else { (2147483647 + 1) / 2 }\n return v }`)).toEqual(['cannot assign int(2147483648) to i32: write a type'])
    expect(errs(`func f(c: bool) -> i32 { let v = 1 + (if c { 2147483648 } else { 2147483649 })\n return v }`)).toEqual(["2147483648 doesn't fit i32: write a type on the literals it is computed from"])
    expect(errs(`func f(c: bool) -> i32 => 2147483647 + (if c { 0 } else { 1 })`)).toEqual(['cannot assign int(2147483647|2147483648) to i32: write a type'])
    expect(errs(`func f(p: bool) -> u8 => (if p { 127 } else { 128 }) * 2 / 2`)).toEqual(['cannot assign int(254|256) to u8'])
  })

  test('a range bound or a length is the value its constant has in its type', () => {
    // ~4294967200:u32 is 95.
    const past = ['range 0..95 is out of bounds for *mut [16]u8']
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[~4294967295:u32..~4294967200:u32] = 1 }`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[0..~4294967200:u32] = 1 }`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() -> []u8 => t[~4294967295:u32..~4294967200:u32]`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[~4294967295:u32..~4294967279:u32] = 1 }`)).toEqual([])
    expect(errs(`data t = mut [0:u8; 16]\ndata s = [0:u8; 128]\nfunc f() { t[..~4294967200:u32] = s[..~4294967200:u32] }`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\ndata s = [0:u8; 16]\nfunc f() { t[..~0:u32] = s[..16] }`)).toEqual(['range 0..4294967295 is out of bounds for *mut [16]u8', 'cannot copy 16 elements into a range of 4294967295'])
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[..~4294967279:u32] = t[..~4294967279:u32] }`)).toEqual([])
    // The operand of the complement must itself fit the default i32.
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[0..~4294967200] = 1 }`)[0]).toContain("4294967200 doesn't fit i32")
  })

  test('pointer arithmetic takes 32-bit integers', () => {
    expect(errs(`func f(p: [*]u8, n: u32, q: [*]u8) -> bool => p + n < q`)).toEqual([])
    expect(errs(`func f(p: [*]u8, n: i64) { let q = p + n }`)).toEqual(["'+' cannot be applied to [*]u8 and i64"])
    // Slices compare by their address and length
    expect(errs(`func f(a: []u8, b: []u8) -> bool => a == b`)).toEqual([])
    expect(errs(`func f(a: []u8, b: []u8) -> bool => a < b`)).toEqual(["'<' cannot be applied to []u8 and []u8: a slice compares with == and != only"])
  })

  test('an index is an integer of at most 32 bits', () => {
    expect(errs(`func f(p: [*]i32, i: i64) -> i32 => p[i]`)).toEqual(['an index must be an integer of at most 32 bits, not i64'])
    expect(errs(`func f(p: [*]i32, i: u8) -> i32 => p[i]`)).toEqual([])
  })

  test('casts convert between numbers, bools and addresses', () => {
    expect(errs(`func f(a: f64, p: *u8, b: bool) -> i64 => (a to i64) + (p as u32) + (b as u8)`)).toEqual([])
    expect(errs(`func f(a: i32) -> []u8 => a as []u8`)).toEqual(['cannot cast i32 to []u8'])
    expect(errs(`func f(a: []u8) -> u32 => a as u32`)).toEqual(['cannot cast []u8 to u32'])
    // A primitive type has no constructor: the call form is no cast
    expect(errs(`func f(a: i64) -> u32 => u32(a)`)).toEqual(['u32 is a primitive type, which has no constructor: to convert a value write x to u32'])
    expect(errs(`func f(a: u128) -> f64 => a to f64`)).toEqual(['cannot cast u128 to f64: not supported yet'])
  })

  test('a number is not cast to a bool', () => {
    expect(errs(`func f(a: i32) -> bool => a as bool`)).toEqual(['cannot cast i32 to bool: compare it instead (a != 0)'])
    expect(errs(`func f(p: *u8) -> bool => p as bool`)).toEqual(['cannot cast *u8 to bool: compare its address instead ((p as u32) != 0)'])
    expect(errs(`func f(a: bool) -> bool => (a as bool) == (a as u8 != 0)`)).toEqual([])
  })
})

describe('values meeting an expected type', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('a narrower value widens in every position', () => {
    expect(errs(`
      type Pair = (a: i64, b: f64)
      global total: f64 = 0.0
      func take(x: i64, y: f64) -> f64 => y
      func f(n: i32, x: f32) -> f64 {
        let a: i64 = n
        let b: f64 = x
        a = n
        b += x
        total = x
        a = n
        let p = Pair(n, x)
        let q: (i64, f64) = (n, x)
        return take(n, x)
      }
      func g(c: bool, n: i32, x: f64) -> f64 => if c { n to f64 } else { x }
      func h(k: i32, n: i32, big: i64) -> i64 => if k == 0 { n } else { big }
    `)).toEqual([])
  })

  test('narrowing and lossy conversions stay errors', () => {
    expect(errs(`func f(a: i64) -> i32 => a`)).toEqual(['cannot assign i64 to i32'])
    expect(errs(`func f(a: i32) -> f32 => a`)).toEqual(['an integer never becomes a float implicitly: write a to f32'])
    expect(errs(`func f(a: i64) { let x: f64 = a }`)).toEqual(['an integer never becomes a float implicitly: write a to f64'])
    expect(errs(`func f(a: f64) { let x: f32 = 0.0\n x += a }`)).toEqual(['cannot assign f64 to f32'])
    expect(errs(`func f(a: i64) { let x: i32 = 0\n x = a }`)).toEqual(['cannot assign i64 to i32'])
  })

  test('(x) is x: a struct in parentheses meets a type as the struct does', () => {
    // One element, whatever the type inside has: this threw in the checker.
    expect(errs(`
      type Point = (x: i32, y: i32)
      type Wide = (a: i64, b: f32)
      type Seg = (a: Point, b: Point)
      data points: *[2]Point = [(Point(1, 2)), ((3, 4))]
      global g: Wide = ((1, 2.0))
      func mk(n: i32) -> Point { return (Point(n, 2)) }
      func sum(p: Point) -> i32 => p.x + p.y
      func f(c: bool, p: *mut Point) -> i32 {
        let a: Point = (Point(1, 2))
        let w: Wide = (((1, 2.0)))
        let s: Seg = ((Point(1, 2)), ((3, 4)))
        let b: Point = if c { (Point(1, 2)) } else { ((3, 4)) }
        let d = ((1, 2)):Point
        p.* = (Point(5, 6))
        return sum((Point(1, 2))) + sum(((3, 4)))
      }
    `)).toEqual([])
    // What is inside still has to be that type.
    expect(errs('type Point = (x: i32, y: i32)\nfunc f() { let p: Point = ((1, 2, 3)) }')).toEqual([
      'cannot assign (int(1), int(2), int(3)) to Point',
    ])
    expect(errs('type Point = (x: i32, y: i32)\ndata points: *[1]Point = [((1, 2.5))]')).toEqual([
      'cannot assign float(2.5) to i32',
    ])
  })

  test('the branches of an if settle on one type', () => {
    const source = `func f(c: bool, n: i32, big: i64, x: f64) {
      let a = if c { n } else { big }
      let b = if c { 1.0 } else { x }
      let d = if n == 0 { n } elif n == 1 { 1 } else { big }
      let e = if c { 1 } else { 2 }
    }`
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    expect(typeAt(result, source.indexOf('a ='))).toBe('i64')
    expect(typeAt(result, source.indexOf('b ='))).toBe('f64')
    expect(typeAt(result, source.indexOf('d ='))).toBe('i64')
    expect(typeAt(result, source.indexOf('e ='))).toBe('i32')
  })

  test('unions default by kind, independently of size and branch order', () => {
    for (const pair of [['-2147483648', '2147483648'], ['2147483648', '-2147483648'], ['-1', '18446744073709551615']]) {
      const choice = `if p { ${pair[0]} } else { ${pair[1]} }`
      const error = pair.includes('2147483648') ? "2147483648 doesn't fit i32: write 2147483648:i64"
        : `cannot assign int(${pair.join('|')}) to i32: write a type`
      expect(errs(`func f(p: bool) { let n = ${choice} }`)).toEqual([error])
    }
    expect(errs('func f(p: bool) -> i64 => if p { -2147483648 } else { 2147483648 }')).toEqual([])
    expect(errs('func f(p: bool) -> f64 => if p { 1.0 } else { 2.0 }')).toEqual([])
    expect(errs('func f(p: bool) -> f64 => if p { 1.0 } else { 2 }')).toEqual(['integer and float literals do not mix: write 2.0'])
  })

  test('a concrete field decides before the tuple meets a wider destination', () => {
    expect(errs('func f(p: bool, a: u8) -> (u32, u32) => if p { (a, 1) } else { (300, 2) }')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('func f(a: u8) -> [2](u32, u32) => [(a, 1), (300, 2)]')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('func f(p: bool, a: u8, b: i8) -> (i16, i16) => if p { (a, 1) } else { (b, 2) }')[0]).toContain('branches have different types')
  })

  test('the limit counts distinct results of the Cartesian product', () => {
    const sums = (n: number, base: number) => Array.from({length: n}, (_, i) => `(if p { 0 } else { ${base ** i} })`).join(' + ')
    expect(errs(`func f(p: bool) -> i32 => ${sums(8, 2)}`)).toEqual([])
    expect(errs(`func f(p: bool) -> i32 => ${sums(9, 2)}`)).toEqual(['too many values: write a type'])
    expect(errs(`func f(p: bool) -> i32 => ${sums(12, 1)}`)).toEqual([])
  })

  test('the branches of an if keep their ranges: the join is the widest, a constant inside it too', () => {
    expect(errs(`func f(c: bool, y: u32#8, z: u32#4) -> u32#8 => if c { y } else { z }`)).toEqual([])
    expect(errs(`func f(x: u32) -> u32#8 => if x < 8 { x } else { 7 }`)).toEqual([])
    expect(errs(`func f(x: u32) -> u32#8 => if x < 8 { x } else { 8 }`)).toEqual(['cannot assign u32#9 to u32#8'])
    expect(errs(`func f(c: bool, y: u32#8, z: u32) -> u32#8 => if c { y } else { z }`)).toEqual(['cannot assign u32 to u32#8'])
  })

  test('a field of a tuple written out is what is in it, folded where every part is a constant', () => {
    expect(errs(`func f() -> u16 => -(0, 1).0`)).toEqual([])
    expect(errs(`func f(a: u8) -> u8 => (1, a).0`)).toEqual([])
    expect(errs(`func f(a: u8) -> u8 => (300, a).0`)).toEqual(['cannot assign int(300) to u8'])
    // A tuple field keeps its literal type even when the tuple must run.
    expect(errs(`func f(a: u8) -> u8 { let v: u8 = (1, a).0 | 1\n return v }`)).toEqual([])
    expect(errs(`func f(a: u8) -> u8 => a | (1, a).0`)).toEqual([])
    expect(errs(`func f() -> u32 => max((60 >> 64, 0).0, 1)`)).toEqual([])
    expect(errs(`func f(a: u8) -> u8 => (a, 2).0`)).toEqual([])
    expect(errs(`def k = (x: 1, y: 2).y\nfunc f(a: u8) -> u8 => a | (1, 1).1 | k`)).toEqual([])
    expect(errs(`func f(a: u8) -> u8 => (2 << 63, a).1`)).toEqual(['cannot assign int(18446744073709551616) to i32: write a type'])
  })

  test('nested tuple fields reuse the value of the selected element', () => {
    let value = '1'
    for (let i = 0; i < 40; i++) value = `(${value}, 1).0`
    expect(errs(`def k = ${value}\nfunc f() -> u8 => k`)).toEqual([])
  })

  test('all possible results and runtime intermediates must fit', () => {
    const check = (t: string, expr: string) => errs(`func f(p: bool) -> ${t} => ${expr}`)
    const choice = '(if p { 1 } else { 2 })'
    expect(check('u8', choice + ' + 3')).toEqual([])
    expect(check('u8', choice + ' * (if p { 1 } else { 200 })')).toEqual(['cannot assign int(1|200|2|400) to u8'])
    expect(check('u8', '10 / (' + choice + ' - 1)')).toEqual(["divisor of '/' may be zero"])
    expect(check('u8', 'max(1, (if p { 200 } else { 201 }) + 100) - 100')).toEqual(['cannot assign int(300|301) to u8'])
    expect(check('u8', 'min(1, (if p { 200 } else { 201 }) + 100)')).toEqual(['cannot assign int(300|301) to u8'])
    expect(check('u8', '(200 + 100) - 100')).toEqual(['cannot assign int(300) to u8'])
    expect(check('u8', '(if p { 300 } else { 300 }) - 100')).toEqual(['cannot assign int(300) to u8'])
    expect(check('u8', '(if p { 300 } else { 301 }) * 0')).toEqual(['cannot assign int(300|301) to u8'])
    expect(check('u128', choice + ' / 2')).toEqual(["operator '/' on u128 is not supported yet"])
    expect(check('f32', 'if p { 0.1 } else { 0.2 }')).toEqual([])
    expect(check('f32', '(if p { 0.1 } else { 0.2 }) + 0.0')[0]).toContain('not exactly representable')
    expect(check('f32', '(if p { 0.5 } else { 0.25 }) + 0.5')).toEqual([])
    expect(check('f64', '(if p { 7 } else { 9 }) / 2')).toEqual(["integer literal at f64: write the literals it is made of as floats, whose '/' keeps the fraction"])
  })

  test('the branches of an if let agree before meeting the result', () => {
    expect(errs(`func f(p: ?*u8, a: i32, b: u32) -> i64 => if let q = p { a as i64 } else { b }`)).toEqual([])
    expect(errs(`func f(p: ?*u8, a: i32, b: u32) -> i64 { let v: i64 = if let q = p { a as i64 } else { b }\n return v }`)).toEqual([])
    expect(errs(`func f(p: ?*u8, c: bool, a: i32, b: u32) -> i64 => if let q = p { q.* } elif c { a as i64 } else { b }`)).toEqual([])
    expect(errs(`func f(p: ?*u8) -> u8 => if let q = p { 1 } else { 300 }`)).toEqual(['cannot assign int(1|300) to u8'])
    expect(errs(`func f(p: ?*u8, x: f64) -> i64 => if let q = p { q.* } else { x }`)).toEqual(['an integer never becomes a float implicitly: write q.* to f64'])
    expect(errs(`func f(p: ?*u8, a: i32) -> i64 => if let q = p { a } else { }`)).toEqual(['cannot assign () to i64'])
    // The binding is the then branch's alone.
    expect(errs(`func f(p: ?*u8, b: u32) -> i64 => if let q = p { 1 } else { q.* }`)[0]).toContain("unknown identifier 'q'")
    // With no type wanted, the branches meet at their join, or have none.
    expect(errs(`func f(p: ?*u8, a: i32, b: u32) -> i64 { let v = if let q = p { a as i64 } else { b }\n return v }`)).toEqual([])
    expect(errs(`func f(p: ?*u8, a: i32, b: u64) -> i64 { let v = if let q = p { a } else { b }\n return 0 }`))
      .toEqual(['branches have different types: i32 and u64 (write a cast, as in x as T)'])
  })

  test('branches that are tuples with constants in them agree field by field', () => {
    // 0.2.1 built these; comparing the tuples whole, (0, 1) wasn't a (1, 0).
    expect(errs(`func f(d: i32) -> i32 { let (dx, dy) = if d == 0 { (1, 0) } elif d == 1 { (0, 1) } else { (-1, -1) }\n return dx + dy }`)).toEqual([])
    expect(errs(`func f(c: bool) -> i32 { let t = if c { (1, 2) } else { (3, 4) }\n return t.1 }`)).toEqual([])
    expect(errs(`func f(c: bool, x: i32) -> i32 { let t = if c { (x, 2) } else { (3, 4) }\n return t.0 }`)).toEqual([])
    expect(errs(`func f(c: bool, x: i32) -> i32 { let t = if c { ((1, 2), x) } else { ((3, 4), 5) }\n return t.0.1 }`)).toEqual([])
    expect(errs(`func f(p: ?*u8) -> i32 { let (a, b) = if let q = p { (1, 2) } else { (3, 4) }\n return a + b }`)).toEqual([])
    // A field takes the type its values would as branches by themselves.
    const source = `func f(c: bool, x: i64) { let t = if c { (-2147483648:i64, 1.5, 1) } else { (2147483648, 2.0, x) } }`
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    expect(typeAt(result, source.indexOf('t ='))).toBe('(i64, f64, i64)')
    expect(errs(`func f(c: bool) -> i32 { let t: (i64, i32) = if c { (-2147483648, 1) } else { (2147483648, 2) }\n return t.0 }`)).toEqual(['cannot assign i64 to i32'])
    // Tuples that aren't alike still don't agree.
    expect(errs(`func f(c: bool) { let t = if c { (1, 2) } else { (3, 4, 5) } }`))
      .toEqual(['branches have different types: (int(1), int(2)) and (int(3), int(4), int(5)): give the value its type, as in let v: T = ..., and each branch is checked against T'])
    expect(errs(`func f(c: bool) { let t = if c { (x: 1, y: 2) } else { (y: 3, x: 4) } }`))
      .toEqual(['branches have different types: (x: int(1), y: int(2)) and (y: int(3), x: int(4)): give the value its type, as in let v: T = ..., and each branch is checked against T'])
    expect(errs(`func f(c: bool, x: f64) { let t = if c { (x, 2) } else { (3, true) } }`))
      .toEqual(['branches have different types: (f64, int(2)) and (int(3), bool): give the value its type, as in let v: T = ..., and each branch is checked against T'])
  })

  test('branches that cannot agree are an error where the value is used', () => {
    expect(errs(`func f(c: bool, a: i32, b: u64) { let v = if c { a } else { b } }`))
      .toEqual(['branches have different types: i32 and u64 (write a cast, as in x as T)'])
    expect(errs(`func f(c: bool, a: i32) -> i32 => if c { a } else { a = 2 }`))
      .toEqual(['cannot assign () to i32'])
  })

  test('an if statement\'s branches need not agree', () => {
    expect(errs(`
      func a() -> i32 => 1
      func b() -> u32 => 2
      func f(c: bool, n: i32) {
        if c { a() } else { b() }
        if c { a() } else { n = 2 }
        if n == 0 { a() } elif n == 1 { b() }
      }
    `)).toEqual([])
  })

  test('the elements of an untyped array literal settle on one type', () => {
    const source = `
      func f(a: u8, b: i32, c: i64, x: f64, i: u32#4) {
        let ints = [a, b, c]
        let consts = [1, c, -2]
        let floats = [b to f64, x, 2.0]
        let halves = [b to f64, 0.5]
        let wide = [a, 300:u16]
        let big = [1, 5000000000:i64]
        let mixed = [1.0, 2.5]
        let ranged = [i, 9:u32]
      }
    `
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    const type = (name: string) => typeAt(result, source.indexOf(`let ${name} =`) + 4)
    expect(type('ints')).toBe('[3]i64')
    expect(type('consts')).toBe('[3]i64')
    expect(type('floats')).toBe('[3]f64')
    expect(type('halves')).toBe('[2]f64')
    expect(type('wide')).toBe('[2]u16')
    expect(type('big')).toBe('[2]i64')
    expect(type('mixed')).toBe('[2]f64')
    // The second element supplies the plain type.
    expect(type('ranged')).toBe('[2]u32')
  })

  test('elements that cannot agree are an error', () => {
    expect(errs(`func f(a: i32, b: u64) { let r = [a, b] }`)).toEqual(['elements have different types: i32 and u64 (write a cast, as in x as T)'])
    expect(errs(`func f(a: i32, b: bool) { let r = [a, b] }`)).toEqual(['elements have different types: bool and i32 (cast one explicitly)'])
    expect(errs(`func f(a: i64, x: f64) { let r = [x, a] }`)).toEqual(['an integer never becomes a float implicitly: write a to f64'])
  })

  test('tuples in an untyped array literal settle on one type as branches do', () => {
    // 445731f took the first element's type and laid the others over it as
    // they came: (3, 4, 5) went into two (i32, i32) slots, (x: 3, y: 4)
    // after a (y:, x:) had an x of 4, and 300 sat in a u8.
    const source = `
      func f(n: i64) {
        let wide = [(x: 1:u8, y: 2), (x: 300:u16, y: 4)]
        let big = [(1, 2), (3, 5000000000:i64)]
        let mixed = [(1, n), (2, 3)]
        let turned: [2](y: i32, x: i32) = [(y: 1, x: 2), (x: 3, y: 4)]
      }
    `
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    const type = (name: string) => typeAt(result, source.indexOf(`let ${name} =`) + 4)
    expect(type('wide')).toBe('[2](x: u16, y: i32)')
    expect(type('big')).toBe('[2](i32, i64)')
    expect(type('mixed')).toBe('[2](i32, i64)')
    // Only a written or concrete layout can put mismatched field orders together.
    expect(typeAt(result, source.indexOf('turned:'))).toBe('[2](y: i32, x: i32)')
    for (const rows of ['(1, 2), (3, 4, 5)', '(y: 1, x: 2), (a: 3, b: 4)', '(1, 2), (x: 3, y: 4)', '(y: 1, x: 2), (x: 3, y: 4)']) {
      expect(errs(`func f() { let r = [${rows}] }`)).toEqual([expect.stringContaining('elements have different types')])
    }
    expect(errs(`type Pt = (x: i32, y: i32)\ntype Rv = (y: i32, x: i32)\nfunc f(p: Pt, q: Rv) { let r = [p, q] }`)).toEqual([
      'elements have different types: Pt and Rv (give the array its type)',
    ])
    // Strings of other lengths still go together, as they did, and are
    // slices, as they are in an array by themselves: each keeps its length
    // (at the merge of claude/dec-named "bc" met a *[1]u8 and was refused;
    // on either branch alone it was laid over one and read as "b").
    expect(errs(`func f() -> i32 { let r = [("a", 1), ("bc", 2)]\n return r[1].1 }`)).toEqual([])
    const strings = `
      data a = mut "a"
      data bc = mut "bc"
      func f(x: []u8) {
        let plain = [("a", 1), ("bc", 2)]
        let named = [(n: 1, s: "a"), (n: 2, s: "bc")]
        let both = [("a", "xy"), ("bc", "z")]
        let same = [("a", 1), ("b", 2)]
        let held = [(a, 1), (bc, 2)]
      }
    `
    const settled = checkModule(strings)
    expect(settled.errors).toEqual([])
    const typeOf = (name: string) => typeAt(settled, strings.indexOf(`let ${name} =`) + 4)
    expect(typeOf('plain')).toBe('[2]([]u8, i32)')
    expect(typeOf('named')).toBe('[2](n: i32, s: []u8)')
    expect(typeOf('both')).toBe('[2]([]u8, []u8)')
    expect(typeOf('same')).toBe('[2](*[1]u8, i32)')
    expect(typeOf('held')).toBe('[2]([]mut u8, i32)')
    // With its type given, each element is checked against it, by name where it has names.
    expect(errs(`type Pt = (x: i32, y: i32)\nfunc f() -> i32 { let r: [2]Pt = [(y: 1, x: 2), (x: 3, y: 4)]\n return r[1].x }`)).toEqual([])
  })

  test('elements agree before the array meets its declared type', () => {
    expect(errs(`func f(m: u8, x: f32, n: i32) {
      let a: [2]i16 = [300, m]
      let b: [2]f32 = [0.5, x]
      let c: [2]i64 = [5000000000, n]
      let d: [2]i64 = [m, n]
    }`)).toEqual([
      'array elements must agree (widen m or give this element a type): cannot assign int(300) to u8',
      "array elements must agree (widen n or give this element a type): 5000000000 doesn't fit i32",
    ])
    expect(errs(`func f(n: i32) { let a: [2]i16 = [300, n] }`)).toEqual(['cannot assign i32 to i16'])
    expect(errs(`func f(m: u8) { let a: [3]i16 = [300, m as u16] }`)).toEqual(['cannot assign [2]u16 to [3]i16'])
  })

  test('return fills several fields in order', () => {
    const pair = 'func pair(n: u32) -> (u32, u32) => (n, n)\n'
    const named = 'func pair(n: u32) -> (x: u32, y: u32) => (n, n)\n'
    expect(errs(`func f(n: i32) -> (r: i32, s: i32) { return (n, n) }`)).toEqual([])
    expect(errs(`func f(n: i32) -> (r: i64, s: f64) { return (n, n to f64) }`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32) { return pair(n) }`)).toEqual([])
    expect(errs(`${named}func f(n: u32) -> (q: u32, r: u32) { return pair(n) }`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> (q: u64, r: u64) { return pair(n) }`)).toEqual(['cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields'])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: bool) { return pair(n) }`)).toEqual(['cannot assign (u32, u32) to (u32, bool)'])
    expect(errs(`func f(n: u32) -> (q: u32, r: u32) { return n }`)).toEqual(['cannot assign u32 to (q: u32, r: u32)'])
  })

  test('an expression body checks each value', () => {
    expect(errs(`func f(n: i32) -> i64 => n`)).toEqual([])
    expect(errs(`func f(n: i32) -> (r: i64, s: f64) => (n, n to f64)`)).toEqual([])
    expect(errs(`func f(x: f64) -> i64 => x`)).toEqual(['cannot assign f64 to i64'])
  })

  test('an expression body fills several fields in order, like return', () => {
    const pair = 'func pair(n: u32) -> (u32, u32) => (n / 10, n % 10)\n'
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32) => pair(n)`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32) { return pair(n) }`)).toEqual([])
    // Whatever the value's own fields are called.
    expect(errs(`func other(n: u32) -> (r: u32, x: u32) => (n, n)\nfunc f(n: u32) -> (q: u32, r: u32) => other(n)`)).toEqual([])
    expect(errs(`func f(t: (u32, u32)) -> (q: u32, r: u32) => t`)).toEqual([])
    expect(errs(`${pair}func f(n: u32, c: bool) -> (q: u32, r: u32) => if c { pair(n) } else { (0, 0) }`)).toEqual([])
    expect(errs(`${pair}func f(n: u32, k: i32) -> (q: u32, r: u32) => if k == 0 { pair(n) } else { (n, 1) }`)).toEqual([])
    // Each still has to fit the result it fills, and there have to be as many.
    expect(errs(`${pair}func f(n: u32) -> (q: u64, r: u64) => pair(n)`))
      .toEqual(['cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields'])
    expect(errs(`${pair}func f(n: u32) -> (q: u16, r: u16) => pair(n)`)).toEqual(['cannot assign (u32, u32) to (u16, u16)'])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32, s: u32) => pair(n)`)).toEqual(['cannot assign (u32, u32) to (q: u32, r: u32, s: u32)'])
    // Elsewhere a tuple's field names count.
    expect(errs(`${pair}func f(n: u32) { let t: (q: u32, r: u32) = pair(n) }`)).toEqual(['cannot assign (u32, u32) to (q: u32, r: u32)'])
  })

  test('a tuple value in parentheses is checked as it is without them', () => {
    // (e) is e. Taken for a tuple literal of one field, a call in
    // parentheses made the checker throw.
    const pair = 'func pair(n: u32) -> (u32, u32) => (n / 10, n % 10)\n'
    expect(errs(`${pair}func f(n: u32) -> (u32, u32) => (pair(n))`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32) => ((pair(n)))`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> u32 { let t: (u32, u32) = (pair(n))\n return t.0 }`)).toEqual([])
    expect(errs(`func f(t: (u32, u32)) -> (u32, u32) { return (t) }`)).toEqual([])
    expect(errs(`${pair}func f(n: u32, c: bool) -> (u32, u32) => (if c { pair(n) } else { (1, 2) })`)).toEqual([])
    // A literal in parentheses still takes the expected type field by field.
    expect(errs(`func f(n: u8) -> (i64, u32) => ((n, 300))`)).toEqual([])
    expect(errs(`func f(n: u8) -> (i64, u8) => ((n, 300))`)).toEqual(['cannot assign int(300) to u8'])
    // And the same errors are reported as without the parentheses.
    expect(errs(`${pair}func f(n: u32) { let t: (q: u32, r: u32) = (pair(n)) }`)).toEqual(['cannot assign (u32, u32) to (q: u32, r: u32)'])
    expect(errs(`${pair}func f(n: u32) -> (u64, u64) => (pair(n))`))
      .toEqual(['cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields'])
    expect(errs(`${pair}func f(n: u32) -> (q: u64, r: u64) { return (pair(n)) }`))
      .toEqual(['cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields'])
  })

  test('a struct value is not widened field by field', () => {
    expect(errs(`
      type Small = (a: i32, b: i32)
      type Big = (a: i64, b: i64)
      func f(s: Small) -> Big => s
    `)).toEqual(['cannot convert Small to Big implicitly: convert its fields'])
  })

  test('a variable is assigned by one part of a pattern', () => {
    const twice = (name: string) => [`'${name}' is assigned by two parts of the pattern`]
    expect(errs('func f(x: i32) { let a: i32 = 0\n (a, a) = (x, x + 1) }')).toEqual(twice('a'))
    expect(errs('func f(v: ((i32, i32), i32)) { let a: i32 = 0\n let b: i32 = 0\n ((a, b), a) = v }')).toEqual(twice('a'))
    expect(errs('global g: i32 = 0\nfunc f(v: (x: i32, y: i32)) { (x: g, y: g) = v }')).toEqual(twice('g'))
    expect(errs('func f(v: (i32, i32, i32)) { let a: i32 = 0\n (_, a, _) = v }')).toEqual([])
  })

  test('a variable of a pattern is assigned its field as by =, with the same conversions (#444)', () => {
    const types = ['bool', 'i8', 'u8', 'i32', 'u32', 'u32#9', 'i64', 'u64', 'u128', 'f32', 'f64', '*u8', '*mut u8', '?*u8', '[*]u8', '[]u8', '?[]u8', '*[4]u8', '(u8, u8)', '(u8#4, u8)', '(u32, u32)', '(x: u8, y: u8)', '(*u8, u8)', '(*mut u8, u8)', '[2]u8', '[2]u32']
    const pairs = types.flatMap((from) => types.map((to) => [from, to]))
    // The pairs refused, each in a function on a line of its own
    const refused = (set: string) => {
      const source = pairs.map(([from, to], i) => `func f${i}(v: (${from}, u8), t: ${to}) { ${set} }`).join('\n')
      const lines = new Set(checkModule(source).errors.map((e) => source.slice(0, e.offset).split('\n').length - 1))
      return pairs.filter((_, i) => lines.has(i)).map(([from, to]) => `${from} to ${to}`)
    }
    const apart = refused('(t, _) = v')
    expect(apart).toEqual(refused('t = v.0'))
    expect(apart).toContain('u32 to u8')
    expect(apart).toContain('i32 to f64')
    expect(apart).not.toContain('i32 to i64')
    expect(apart.length).toBeLessThan(pairs.length)
  })
})

describe('struct constructors', () => {
  test('arguments are checked against their fields', () => {
    const result = checkModule(`
      type Point = (x: i32, y: i32)
      func f(n: i32) -> Point => Point(n, n * 2)
      func g() -> Point => Point(y: 1, x: -2)
    `)
    expect(result.errors).toHaveLength(0)
  })

  test('the wrong number of arguments is an error', () => {
    const result = checkModule(`
      type Point = (x: i32, y: i32)
      func f() -> Point => Point(1)
    `)
    expect(result.errors.map(e => e.message)).toContain('Point expects 2 fields, got 1: no value for y')
  })

  test('an unknown field name is an error', () => {
    const result = checkModule(`
      type Point = (x: i32, y: i32)
      func f() -> Point => Point(x: 1, z: 2)
    `)
    expect(result.errors.map(e => e.message)).toContain("field 'z' not found in Point, whose fields are x and y")
  })
})

// The name after a dot is a whole identifier, as it is everywhere else
// (reference 1.2, 4.6), and a - after it is a subtraction.
describe('members and a subtraction after them', () => {
  test('a field named like a type pun and more is reached as a member', () => {
    const src = `
      type S = (u32_count: u32, bool_ish: bool)
      func f(x: S, p: *S) -> u32 => if x.bool_ish { x.u32_count } else { p.u32_count }
    `
    const result = checkModule(src)
    expect(result.errors.map(e => e.message)).toEqual([])
    const at = src.indexOf('x.u32_count')
    const member = [...result.exprTypes].find(([e]) => e.kind === 'MemberExpr' && e.span.start === at)
    expect(member && typeToString(member[1])).toBe('u32')
  })

  test('a - after a member, with no spaces, subtracts', () => {
    const src = `type Pt = (x: u32, y: u32)
func get(p: Pt) -> Pt => p
func f(p: Pt, q: *Pt, t: (Pt, u8), b: [*]u8, s: []u8) -> u32 => get(p).y-2 + q.*.x-1 + (p).y-1 + t.0.x-1 + ((b.u32-1) as u32) + s.len-1
`
    expect(checkModule(src).errors.map(e => e.message)).toEqual([])
  })
})

// A struct, a tuple, a slice and an array have no operators: the types a
// generic's type argument can be and its body cannot assume operators for.
describe('operands of operators', () => {
  const errs = (source: string) => checkModule(source).errors.map(e => e.message)
  // The checker's wording (noOperator), written once
  const noOperator = (op: string, left: string, right = left) => `'${op}' cannot be applied to ${left} and ${right}`

  test('a struct has no comparison and no arithmetic', () => {
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func a(p: Pt, q: Pt) -> bool => p > q
      func b(p: Pt, q: Pt) -> bool => p == q
      func c(p: Pt, q: Pt) -> Pt => p + q
    `)).toEqual([noOperator('>', 'Pt'), noOperator('==', 'Pt'), noOperator('+', 'Pt')])
  })

  test('a tuple and an array have none either; a slice compares for equality only', () => {
    expect(errs(`
      func a(x: []u8, y: []u8) -> bool => x == y && x != y
      func b(x: (i32, i32), y: (i32, i32)) -> bool => x != y
      func c(x: [4]u8, y: [4]u8) -> bool => x < y
      func d(x: []u8) -> bool => x == 0
    `)).toEqual([
      noOperator('!=', '(i32, i32)'),
      noOperator('<', '[4]u8'),
      noOperator('==', '[]u8', 'int(0)'),
    ])
  })

  test('what has no value has no operators', () => {
    expect(errs(`
      func nothing() { }
      func a() -> bool => nothing() == nothing()
      func b(x: u32) -> u32 => x + nothing()
    `)).toEqual([noOperator('==', '()'), noOperator('+', 'u32', '()')])
  })

  test('the error is the only one: a comparison is still a bool', () => {
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func f(p: Pt, q: Pt) -> u32 {
        if p > q { return 1 }
        let same: bool = p == q
        return 0
      }
    `)).toEqual([noOperator('>', 'Pt'), noOperator('==', 'Pt')])
  })

  test('a unary operator and a compound assignment have no struct or slice operand either', () => {
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func a(p: Pt) -> Pt => -p
      func b(p: Pt) -> Pt => ~p
      func c(p: Pt) -> bool => !p
      func d(xs: []u8) -> []u8 => -xs
      func e(p: Pt, q: Pt) {
        let t = p
        t += q
      }
      func f(xs: []u8, n: u32) {
        let t = xs
        t += n
        t <<= 1
      }
    `)).toEqual([
      "'-' needs a number, not Pt",
      "'~' needs an integer, not Pt",
      "operand of '!' must be bool, not Pt",
      "'-' needs a number, not []u8",
      noOperator('+=', 'Pt'),
      noOperator('+=', '[]u8', 'u32'),
      noOperator('<<=', '[]u8', 'int(1)'),
    ])
  })

  test('function values can be told apart', () => {
    // f == g compiled to one i32.eq on 0.2.1, and still does.
    expect(errs(`
      func same(f: (i32) -> i32, g: (i32) -> i32) -> bool => f == g
      func differ(f: (i32) -> i32, g: (i32) -> i32) -> bool => f != g
    `)).toEqual([])
  })

  test('numbers, bools and pointers keep their operators', () => {
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func a(x: u32, y: u8) -> bool => x > y
      func b(x: bool, y: bool) -> bool => x == y
      func c(p: *Pt, q: *Pt) -> bool => p == q
      func d(p: ?*Pt) -> bool => p != none
      func e(p: Pt, q: Pt) -> bool => p.q == q.q && p.r < q.r
      func f(xs: []u8, ys: []u8) -> bool => xs.len == ys.len || xs.ptr == ys.ptr
    `)).toEqual([])
  })
})

describe('builtins', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  // The type the builtin call `call` computes in, and the type it returns.
  // The type the builtin computes in, and the type of the call's value
  const types = (params: string, call: string) => {
    const src = `func f(${params}) { let r = ${call} }`
    const result = checkModule(src)
    expect(result.errors.map(e => e.message)).toEqual([])
    const value = [...result.exprTypes].find(([e]) => e.kind === 'CallExpr' && e.span.start === src.indexOf(call))?.[1]
    return [typeAt(result, src.indexOf(call), 'BuiltinCall'), value && typeToString(value)]
  }

  test('a literal takes the type of the other operand, in either position', () => {
    expect(types('x: f64', 'max(1.0, x)')).toEqual(['f64', 'f64'])
    expect(types('x: f64', 'max(x, 1.0)')).toEqual(['f64', 'f64'])
    expect(types('x: f32', 'min(0.5, x)')).toEqual(['f32', 'f32'])
    expect(types('x: i64', 'max(0, x)')).toEqual(['i64', 'i64'])
    expect(types('x: u8', 'min(200, x)')).toEqual(['u8', 'u8#201'])
    expect(types('x: f32', 'copysign(1.0, x)')).toEqual(['f32', 'f32'])
  })

  test('a literal must fit the concrete operand in either position', () => {
    expect(errs(`func f(x: u8) -> u8 => max(x, 300)`)).toEqual(['max: cannot assign int(300) to u8'])
    expect(errs(`func f(x: u8) -> u8 => max(300, x)`)).toEqual(['max: cannot assign int(300) to u8'])
    expect(errs(`func f(x: u8) -> u16 => max(300, x)`)).toEqual(['max: cannot assign int(300) to u8'])
    expect(errs(`func f(x: i32) -> i32 => min(1.5, x)`)).toEqual(['float literal 1.5 meets i32: write x to f64'])
  })

  test('with only literals the operands take their default type', () => {
    expect(types('', 'sqrt(2.0)')).toEqual(['f64', 'f64'])
    expect(types('', 'nearest(2.5)')).toEqual(['f64', 'f64'])
    expect(types('', 'copysign(5.0, -1.0)')).toEqual(['f64', 'f64'])
    // abs, min and max of constants are constants (2.10), of the default type as a let's value;
    // their operands get that type even when the call folds
    expect(types('', 'min(3.0, 5.0)')).toEqual(['f64', 'f64'])
    expect(types('', 'abs(-5.5)')).toEqual(['f64', 'f64'])
    expect(types('', 'abs(-5)')).toEqual(['i32', 'i32'])
    expect(types('', 'max(1, 2)')).toEqual(['i32', 'i32'])
    expect(errs('func f() { let v = max(1, 5000000000) }')).toEqual(["5000000000 doesn't fit i32: write a type on the literals it is computed from"])
  })


  test('typed operands meet at the wider type', () => {
    expect(types('a: i32, b: i64', 'max(a, b)')).toEqual(['i64', 'i64'])
    expect(types('a: i64, b: i32', 'max(a, b)')).toEqual(['i64', 'i64'])
    expect(types('a: u8, b: u16', 'min(a, b)')).toEqual(['u16', 'u16'])
    expect(types('a: f32, b: f64', 'min(a, b)')).toEqual(['f64', 'f64'])
    expect(types('a: f32, b: f64', 'copysign(a, b)')).toEqual(['f64', 'f64'])
    expect(types('a: u128, b: u64', 'min(a, b)')).toEqual(['u128', 'u128'])
  })

  test('a narrower operand is marked for widening, as the operand of an operator is', () => {
    const widened = (src: string) => [...checkModule(src).coercions].map(([expr, type]) => [expr.kind === 'IdentExpr' ? expr.name : expr.kind, typeToString(type)])
    expect(widened(`func f(a: i32, b: i64) -> i64 => max(a, b)`)).toEqual([['a', 'i64']])
    expect(widened(`func f(a: f32, b: f64) -> f64 => copysign(a, b)`)).toEqual([['a', 'f64']])
    expect(widened(`func f(a: u32, b: u8) -> u64 => mul_hi(a, b)`)).toEqual([['a', 'u64'], ['b', 'u64']])
    expect(widened(`func f(a: i64, b: i64) -> i64 => max(a, b)`)).toEqual([])
    // An if with a type of its own is widened as a whole.
    expect(widened(`func f(x: i64, a: i32, c: bool) -> i64 => max(x, if c { a } else { 5 })`)).toEqual([['IfExpr', 'i64']])
    // So is a constant that is not a literal: the length of an array is an i32.
    expect(widened(`func f(x: i64, p: *[4]i32) -> i64 => max(x, p.len)`)).toEqual([['MemberExpr', 'i64']])
  })

  test('operands that share no type are an error', () => {
    const none = '(write a cast, as in x as T)'
    expect(errs(`func f(a: u64, b: i32) -> u64 => max(a, b)`)).toEqual([`max: mismatched operands: i32 and u64 ${none}`])
    expect(errs(`func f(a: i32, b: u64) -> i32 => max(a, b)`)).toEqual([`max: mismatched operands: i32 and u64 ${none}`])
    expect(errs(`func f(a: f32, b: i64) -> f32 => min(a, b)`)).toEqual([`an integer never becomes a float implicitly: write b to f32`])
    // (a u32 and an i32 meet at an i64)
    expect(errs(`func f(a: u32, b: i32) -> i64 => max(a as i64, b)`)).toEqual([])
  })

  test('each builtin takes only its own kind of operand', () => {
    expect(errs(`func f(x: i32) -> f64 => sqrt(x)`)).toEqual(['sqrt requires a float type, got i32: write a cast'])
    expect(errs(`func f(x: i64) -> f64 => sqrt(x)`)).toContain('sqrt requires a float type, got i64: write a cast')
    expect(errs(`func f(x: f64, n: i64) -> f64 => copysign(x, n)`)).toContain('copysign requires a float type, got i64: write a cast')
    expect(errs(`func f(x: bool) -> bool => max(x, x)`)).toContain('max requires a numeric type, got bool')
    expect(errs(`func f(p: *u8) -> *u8 => abs(p)`)).toContain('abs requires a numeric type, got *u8')
  })

  test('clz, ctz and popcnt return u8', () => {
    expect(types('x: u32', 'clz(x)')).toEqual(['u32', 'u8'])
    expect(types('x: u64', 'ctz(x)')).toEqual(['u64', 'u8'])
    expect(types('x: u64', 'popcnt(x)')).toEqual(['u64', 'u8'])
    expect(types('x: u8', 'clz(x)')).toEqual(['u8', 'u8'])
    expect(types('x: u16', 'popcnt(x)')).toEqual(['u16', 'u8'])
    expect(types('x: u32#8', 'ctz(x)')).toEqual(['u32#8', 'u8'])
    expect(types('x: i64', 'ctz(x)')).toEqual(['i64', 'u8'])
    expect(types('', 'clz(1)')).toEqual(['i32', 'u8'])
  })

  test('clz, ctz and popcnt take integers of up to 64 bits', () => {
    expect(errs(`func f(x: i8) -> u8 => popcnt(x)`)).toEqual([])
    expect(errs(`func f(x: i16) -> u8 => ctz(x)`)).toEqual([])
    expect(errs(`func f(x: u128) -> u8 => popcnt(x)`)).toEqual(['popcnt requires an integer of at most 64 bits, got u128'])
    expect(errs(`func f(x: f64) -> u8 => clz(x)`)).toEqual(['clz requires an integer type, got f64'])
    expect(errs(`func f() -> u8 => popcnt(1.5)`)).toEqual(['popcnt requires an integer type, got float(1.5)'])
  })

  test('min has the smallest range of its operands, and max the largest bound', () => {
    expect(types('i: u32#8, j: u32#4', 'max(i, j)')).toEqual(['u32#8', 'u32#8'])
    expect(types('i: u32#8, j: u32', 'min(i, j)')).toEqual(['u32', 'u32#8'])
    expect(types('i: u32#8, j: u32#4', 'min(i, j)')).toEqual(['u32#8', 'u32#4'])
    expect(types('i: u32#8', 'min(3, i)')).toEqual(['u32#8', 'u32#4'])
    expect(types('n: u32', 'min(n, 8)')).toEqual(['u32', 'u32#9'])
    expect(types('n: i32', 'min(n, 8)')).toEqual(['i32', 'i32'])
    // A constant is #(K + 1) even where its type has a wider range
    expect(types('n: u32', 'min(n, 2:u32#8)')).toEqual(['u32', 'u32#3'])
    expect(types('i: u32#8', 'max(i, 3)')).toEqual(['u32#8', 'u32#8'])
    expect(types('i: u32#8', 'max(i, 100)')).toEqual(['u32#101', 'u32#101'])
    expect(types('i: u32#8, n: u32', 'max(i, n)')).toEqual(['u32', 'u32'])
    expect(types('i: u32#4, b: u8', 'max(i, b)')).toEqual(['u32#256', 'u32#256'])
  })

  test('every value of a literal operand must fit the range', () => {
    // A def is a constant like a literal.
    expect(types('i: u32#8', 'max(i, 2)')).toEqual(['u32#8', 'u32#8'])
    expect(types('i: u32#8, c: bool', 'max(i, if c { 1:u32 } else { 100 })')).toEqual(['u32#101', 'u32#101'])
    expect(types('i: u32#8, c: bool', 'max(if c { 1:u32 } else { 100 }, i)')).toEqual(['u32#101', 'u32#101'])
    expect(types('i: u32#8, c: bool', 'max(i, if c { 1 } else { 7 })')).toEqual(['u32#8', 'u32#8'])
    expect(errs(`
      data table = [10:u8, 20, 30, 40]
      func f(i: u32#4, c: bool) -> u8 => table[max(i, if c { 1 } else { 100 })]
    `)).toEqual(["index type u32#101 may exceed *[4]u8 bounds (max index 100 >= 4) — narrow the index range to fit, or use '??'"])
  })

  test('a declared function takes the place of the builtin of the same name', () => {
    const result = checkModule(`
      func max(a: i32, b: i32, c: i32) -> i32 => a + b + c
      export func f() -> i32 => max(1, 2, 3)
    `)
    expect(result.errors.map(e => e.message)).toEqual([])
    expect(result.warnings.map(e => e.message)).toEqual(["'max' replaces the builtin max in this module"])
    // A variable of that name is not a function to call: the builtin is still meant.
    expect(errs(`func f(a: i32, b: i32) -> i32 {
      let max = max(a, b)
      return max(max, 0)
    }`)).toEqual([])
  })

  test('an if operand is checked branch by branch', () => {
    // Its branches give it the type of the other operand, or widen to it as a whole.
    expect(types('x: i64, c: bool', 'max(x, if c { 0 - x } else { x })')).toEqual(['i64', 'i64'])
    expect(types('x: i64, c: bool', 'max(if c { 0 - x } else { x }, x)')).toEqual(['i64', 'i64'])
    expect(types('x: f32, c: bool', 'copysign(x, if c { x - 1.0 } else { 1.0 })')).toEqual(['f32', 'f32'])
    expect(types('x: u64, c: bool', 'mul_hi(x, if c { x - 1 } else { x })')).toEqual(['u64', 'u64'])
    expect(errs(`func f(x: i32, c: bool) -> i32 {
      let m = max(x, if c { return -1 } else { 1 })
      return m
    }`)).toEqual([])
    // Its literals take the type of its other branches.
    expect(types('x: i64, k: i32', 'max(x, if k == 0 { x + 1 } else { 5 })')).toEqual(['i64', 'i64'])
    expect(types('x: i64, a: i32, c: bool', 'max(x, if c { a } else { 5 })')).toEqual(['i64', 'i64'])
    expect(types('a: i32, b: i64, c: bool', 'max(a, if c { b } else { 5 })')).toEqual(['i64', 'i64'])
    expect(errs(`func f(x: f32, c: bool) -> f32 => max(x, if c { x } else { 1.5:f64 })`)).toEqual(['cannot assign f64 to f32'])
  })

  test('a let in a branch of an operand is declared once, however often the operand is checked', () => {
    // A constant operand is checked again against the type of the others,
    // and the source of a range copy against its destination.
    expect(errs(`func f(x: u64, c: bool) -> u64 => mul_hi(if c { let k = 1\n 5 } else { 2 }, x)`)).toEqual([])
    expect(errs(`func f(x: i64, k: i32) -> i64 => max(if k == 0 { let one = 1\n 5 } else { 2 }, x)`)).toEqual([])
    expect(errs(`func f(x: f32, c: bool) -> f32 => copysign(if c { let k = 1\n 5.0:f32 } else { 2.0 }, x)`)).toEqual([])
    expect(errs(`
      data buf = mut [0:u8; 8]
      func f(c: bool) { buf[..4] = if c { let k = 1\n "ABCD" } else { "abcd" } }
    `)).toEqual([])
    // A second let of the name is still one too many.
    expect(errs(`func f(x: i64, c: bool) -> i64 => max(if c { let k = 1\n let k = 2\n 5 } else { 2 }, x)`))
      .toEqual(["'k' is already declared in this scope"])
    expect(errs(`func f(x: i64, c: bool) -> i64 => max(if c { let x = 1\n 5 } else { 2 }, x)`))
      .toEqual(["'x' is already declared in this scope"])
  })

  test('an if operand agrees before meeting its peer', () => {
    expect(types('i: u32#4, j: u32#4, c: bool', 'max(i, if c { j } else { 9:u32 })')).toEqual(['u32#10', 'u32#10'])
    expect(types('i: u32#4, j: u32#4, c: bool', 'max(if c { j } else { 9:u32 }, i)')).toEqual(['u32#10', 'u32#10'])
    expect(errs(`
      data table = [10:u8, 20, 30, 40]
      func f(i: u32#4, j: u32#4, c: bool) -> u8 => table[max(i, if c { j } else { 9 })]
    `)).toEqual(["index type u32#10 may exceed *[4]u8 bounds (max index 9 >= 4) — narrow the index range to fit, or use '??'"])
  })

  test('a function that replaces a builtin is warned of once, where it is declared', () => {
    const src = `
      func max(a: f64, b: f64) -> f64 => a
      func min(comptime T: type, a: T, b: T) -> T => a
      import "env" "abs" func abs(x: i32) -> i32
      func maximum(a: u32) -> u32 => a
      func clz_of(a: u32) -> u32 => a
      export func f(a: u32, b: f64, sqrt: f64) -> f64 {
        let popcnt = min(a, a) + maximum(a) + clz_of(a) + abs(1) as u32
        return max(b, b) + sqrt(sqrt) + popcnt to f64
      }
      test "t" {
        func ceil(x: f64) -> f64 => x
        assert ceil(1.5) == 1.5
      }
    `
    const result = checkModule(src)
    expect(result.errors.map(e => e.message)).toEqual([])
    // One for each declaration, plain, generic, imported or in a
    // test, and none for a call or for a parameter or local of the name.
    const replaced = result.warnings.filter(w => w.message.includes('replaces'))
    expect(replaced.map(w => w.message)).toEqual([
      "'max' replaces the builtin max in this module",
      "'min' replaces the builtin min in this module",
      "'abs' replaces the builtin abs in this module",
      "'ceil' replaces the builtin ceil in the body of test \"t\"",
    ])
    expect(replaced.map(w => w.offset)).toEqual([
      src.indexOf('func max(a: f64'),
      src.indexOf('func min'),
      src.indexOf('func abs'),
      src.indexOf('ceil(x'),
    ])
  })

  test('a comptime function parameter that replaces a builtin in its body is warned of once, where it is declared', () => {
    // Inside the body `max` is the function given for it, not the builtin:
    // the same surprise as a declared function of the name, in a smaller
    // place. Said once, not for each instance.
    const src = `
      func pick(a: u32, b: u32) -> u32 => a * 100 + b
      func last(a: u32, b: u32) -> u32 => b
      func app(comptime max: (u32, u32) -> u32, a: u32) -> u32 => max(a, 1)
      func id(comptime f: (u32, u32) -> u32, max: u32) -> u32 => f(max, 1)
      export func g(a: u32) -> u32 => app(pick, a) + app(last, a) + id(pick, a)
    `
    const result = checkModule(src)
    expect(result.errors.map(e => e.message)).toEqual([])
    const replaced = result.warnings.filter(w => w.message.includes('replaces'))
    expect(replaced.map(w => w.message)).toEqual(["'max' replaces the builtin max in the body of 'app'"])
    expect(replaced.map(w => w.offset)).toEqual([src.indexOf('comptime max')])
  })

  test('a variable in scope hides the declared function, and the builtin is meant again', () => {
    const src = `
      func max(a: i32, b: i32, c: i32) -> i32 => a + b + c
      func f(max: i32) -> i32 => max(max, 2)
      export func g() -> i32 => max(1, 2, 3) + f(4)
    `
    const result = checkModule(src)
    expect(result.errors.map(e => e.message)).toEqual([])
    // Only the call the checker typed as the builtin is marked for codegen.
    expect(typeAt(result, src.indexOf('max(max, 2)'), 'BuiltinCall')).toBe('i32')
    expect(typeAt(result, src.indexOf('max(1, 2, 3)'), 'BuiltinCall')).toBeUndefined()
  })

  test('mul_hi takes operands that widen to u64', () => {
    expect(types('a: u64, b: u64', 'mul_hi(a, b)')).toEqual(['u64', 'u64'])
    expect(types('a: u32, b: u8', 'mul_hi(a, b)')).toEqual(['u64', 'u64'])
    expect(types('a: u32', 'mul_hi(a, 3)')).toEqual(['u64', 'u64'])
    expect(types('', 'mul_hi(0x8000000000000000, 4)')).toEqual(['u64', 'u64'])
    expect(errs(`func f(a: i64, b: u64) -> u64 => mul_hi(a, b)`)).toEqual(['mul_hi: cannot assign i64 to u64'])
    expect(errs(`func f(a: u64, b: u128) -> u64 => mul_hi(a, b)`)).toEqual(['mul_hi: cannot assign u128 to u64'])
    expect(errs(`func f(a: u64) -> u64 => mul_hi(-1, a)`)).toEqual(['mul_hi: cannot assign int(-1) to u64'])
    expect(errs(`func f(a: u64, x: f64) -> u64 => mul_hi(a, x)`)).toEqual(['mul_hi requires an integer type, got f64'])
  })

  test('a range copy takes a source of any kind of the element type', () => {
    const src = (param: string, from = 's') => `
      data buf = mut [0:u8; 16]
      func f(${param}) { buf[..8] = ${from} }
    `
    expect(errs(src('s: *[8]u8'))).toEqual([])
    expect(errs(src('s: [*]u8', 's[..8]'))).toEqual([])
    // A slice's length is compared when the program runs.
    expect(errs(src('s: []u8'))).toEqual([])
    expect(errs(src('s: i32'))).toEqual(['fill value: cannot assign i32 to u8'])
  })

  test('a fill of structs with 0 says the struct zero to write (#618)', () => {
    const src = (types: string, fill: string) => `export memory
${types}
data cells = mut [0:u8; 64]
export func clear(n: u32) {
  let a = cells as [*]mut P
  a[..n] = ${fill}
}`
    expect(errs(src('type P = (x: i32, y: i32)', '0'))).toEqual(['fill value: cannot assign int(0) to P: a fill takes a P, such as (0, 0)'])
    expect(errs(src('type P = (x: i32, y: i32)', '(0, 0)'))).toEqual([])
    expect(errs(src('type Q = (x: i32, y: i32)\ntype P = (q: Q, w: f64)', '0'))).toEqual(['fill value: cannot assign int(0) to P: a fill takes a P, such as ((0, 0), 0.0)'])
    expect(errs(src('type Q = (x: i32, y: i32)\ntype P = (q: Q, w: f64)', '((0, 0), 0.0)'))).toEqual([])
    expect(errs(src('type P = (n: u8)', '0'))).toEqual(['fill value: cannot assign int(0) to P: a fill takes a P, such as (n: 0)'])
    expect(errs(src('type P = (n: u8)', '(n: 0)'))).toEqual([])
    // A struct with a pointer has no zero literal
    expect(errs(src('type P = (p: *u8, n: u32)', '0'))).toEqual(['fill value: cannot assign int(0) to P'])
  })
})

describe('one function per name', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('a second function of a name is an error at the second, whatever its parameters', () => {
    const src = 'func hash(k: u32) -> u32 => k\nfunc hash(k: u64) -> u32 => 1\nexport func f(x: u32) -> u32 => hash(x)'
    const result = checkModule(src)
    expect(result.errors.map(e => ({ ...e, message: e.message.replace(/ \(first.*$/, '') }))).toEqual([{ offset: src.indexOf('func hash(k: u64)'), message: "'hash' is already declared" }])
    // The name is the first one's: its calls are of it, and the second is no symbol.
    expect([...result.symbols.keys()]).toEqual(['hash', 'f'])
    expect(errs('func hash(k: u32) -> u32 => k\nfunc hash(k: u32) -> u32 => 1')).toEqual(["'hash' is already declared"])
  })

  test('calls still check against the first declaration after a duplicate', () => {
    expect(errs(`func hash(x: u32) -> u32 => x
func hash(x: u32) -> u32 => 1
func f() {
  hash(1, 2)
  let b: bool = hash(1)
  hash()
}`)).toEqual([
      "'hash' is already declared",
      "'hash' expected 1 argument, got 2",
      'cannot assign u32 to bool',
      "'hash' expected 1 argument, got 0",
    ])
  })

  test('each import reports a mismatch and checks calls against its written signature (#595)', () => {
    const files = [
      ['lib', 'export func alloc(n: u32) -> (p: u64) => n'],
      ['a', 'import "./lib" "alloc" func alloc(n: u32) -> u32\nexport func a() -> u32 => alloc(1) + alloc(2)'],
      ['b', `import "./lib" "alloc" func alloc(n: u32) -> u32
import "./lib" "alloc" func take(size: u32) -> u32
export func b() -> u32 => take(3) + alloc(1, 2, 3)`],
      ['main', `import "./a" "a" func a() -> u32
import "./b" "b" func b() -> u32
import "./lib" "alloc" func alloc(n: i32) -> i32
func f() -> i32 => alloc(-1)`],
    ]
    const path = (name: string) => resolve(`/p/${name}.ents`)
    const modules = new Map(files.map(([name, source]) => [path(name), { module: parse(source).module!, source }]))
    const program = typecheckProgram(modules, path('main'))
    const mismatch = { offset: files[1][1].indexOf('"alloc"'), message: "import 'alloc' of './lib' writes func(n: u32) -> u32, but the module exports func(n: u32) -> (p: u64)" }
    expect(program.results.get(path('a'))!.errors).toEqual([mismatch])
    expect(program.results.get(path('b'))!.errors).toEqual([
      mismatch,
      { offset: files[2][1].lastIndexOf('"alloc"'), message: "import 'alloc' of './lib' writes func(size: u32) -> u32, but the module exports func(n: u32) -> (p: u64)" },
      { offset: files[2][1].indexOf('alloc(1, 2, 3)'), message: "'alloc' expected 1 argument, got 3" },
    ])
    expect(program.results.get(path('main'))!.errors).toEqual([
      { offset: files[3][1].indexOf('"alloc"'), message: "import 'alloc' of './lib' writes func(n: i32) -> i32, but the module exports func(n: u32) -> (p: u64)" },
    ])
  })

  test('one function of another source module imported twice is that function, not a second one', () => {
    const twice = `
      import "./keys" "hash" func hash(k: u32) -> u32
      import "./keys" (
        "hash" func hash(k: u32) -> u32
        "hash_bytes" func hash_bytes(k: []u8) -> u32
        "hash_bytes" func hash_bytes(k: []u8) -> u32
      )
      func f(k: u32, s: []u8) -> u32 => hash(k) + hash_bytes(s)
    `
    const result = checkModule(twice)
    expect(result.errors).toEqual([])
    expect([...result.symbols.keys()]).toEqual(['hash', 'hash_bytes', 'f'])
    // Two imports of one name from the host are two functions of one name in the module.
    expect(errs('import "env" "now" func now() -> u64\nimport "env" "now" func now() -> u64').map(m => m.replace(/ \(first.*$/, ''))).toEqual(["'now' is already declared"])
    // So are two exports of another module under one local name.
    expect(errs('import "./keys" ("hash_u32" func hash(k: u32) -> u32  "hash_u64" func hash(k: u64) -> u32)').map(m => m.replace(/ \(first.*$/, ''))).toEqual(["'hash' is already declared"])
  })

  test('one global of another source module imported twice is that global, not a second one', () => {
    expect(errs(`
      import "./keys" "seed" global seed: u32
      import "./keys" ( "seed" global seed: u32 )
      func f() -> u32 => seed
    `)).toEqual([])
    // Another global under that name is a second declaration of it.
    expect(errs(`
      import "./keys" "seed" global seed: u32
      import "./keys" "salt" global seed: u32
      import "env" "now" global now: u64
      import "env" "now" global now: u64
    `)).toEqual(["'seed' is already declared", "'now' is already declared"])
  })

  test("a function or import a test declares takes no name of the module's functions", () => {
    const module = `
      func hash(k: u32) -> u32 => 1
      func bucket(comptime K: int, k: K) -> u32 => hash(k to u32)
      export func f(k: u32) -> u32 => bucket(k) * 10 + hash(k)
    `
    const refused = "'hash' is already declared: a function declared in a test cannot reuse the name of a function of the module"
    for (const params of ['k: f32', 'k: u32', 'a: u32, b: u32']) {
      const result = checkModule(`${module}
      test "t" {
        func hash(${params}) -> u32 => 3
        assert f(1) == 11
      }`)
      expect(result.errors.map(e => e.message.replace(/ \(first.*$/, ''))).toEqual([refused])
      // What the module's code calls is what it calls without the test.
      expect([...result.symbols.keys()]).toEqual(['hash', 'bucket', 'f', 'bucket<u32>'])
    }
    expect(errs(`${module}
      test "t" {
        import "env" "hash" func hash(k: f32) -> u32
        assert f(1) == 11
      }`).map(m => m.replace(/ \(first.*$/, ''))).toEqual(["'hash' is already declared: an import in a test cannot reuse the name of a function of the module"])
  })

  test('each export needs a name of its own', () => {
    const src = 'export func hash(k: u32) -> u32 => k\nexport "hash" func hash_bytes(k: []u8) -> u32 => k.len'
    expect(checkModule(src).errors).toEqual([{
      offset: src.lastIndexOf('export'),
      message: `export name 'hash' is used twice: give one an explicit name, as in export "hash_2" func hash_bytes(...)`,
    }])
    expect(errs('export "x" func a() { }\nexport "x" global g: u32 = 0')).toEqual([
      `export name 'x' is used twice: give one an explicit name, as in export "x_2" global g`,
    ])
    // Of several memory declarations only the first is the module's memory,
    // so only its export is one: the others are refused as memory declared
    // again (#40), not as names exported twice.
    const twice = 'memory is already declared: a program has one memory declaration at most'
    expect(errs('export memory\nexport memory 8\nexport "mem" memory 8\nexport "mem" func f() { }')).toEqual([twice, twice])
    expect(errs('export "memory" func f() { }\nexport memory 8')).toEqual([
      `export name 'memory' is used twice: give one an explicit name, as in export "memory_2" memory`,
    ])
    expect(errs('memory 1\nexport "memory" func f() { }\nexport memory 8')).toEqual([twice])
  })

  test('the name of a function is no function value', () => {
    // A function has no run-time value yet (#59).
    const one = "'inc' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter"
    expect(errs('func inc(a: u32) -> u32 => a + 1\nfunc ap(g: (u32) -> u32, x: u32) -> u32 => x\nfunc f(x: u32) -> u32 => ap(inc, x)')).toEqual([one])
    expect(errs('func inc(a: u32) -> u32 => a + 1\nfunc f(x: u32) -> u32 {\n  let g = inc\n  return x\n}')).toEqual([one])
  })

  test('a declaration that repeats another is that one error, exported or not', () => {
    // It is no function of the module, so it exports nothing: a name for its
    // export would not help.
    expect(errs('export func f(x: u32) -> u32 => 1\nexport func f(x: u64) -> u32 => 2').map(m => m.replace(/ \(first.*$/, ''))).toEqual(["'f' is already declared"])
  })
})

describe('calling a function value', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const refused = (type: string) =>
    `calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: ${type}), can be called`

  test('is one error, wherever the value is held', () => {
    const inc = 'func inc(a: u32) -> u32 => a + 1\n'
    expect(errs(`${inc}func apply(g: (u32) -> u32, x: u32) -> u32 => g(x)`)).toEqual([refused('(u32) -> u32')])
    expect(errs(`${inc}func f(h: (u32) -> u32, x: u32) -> u32 {\n  let g = h\n  return g(x)\n}`)).toEqual([refused('(u32) -> u32')])
    expect(errs(`type S = (cb: (u32, u32) -> bool, n: u32)\nfunc f(s: S) -> bool => s.cb(s.n, 1)`)).toEqual([refused('(u32, u32) -> bool')])
    expect(errs(`type S = (cb: (u32) -> u32, n: u32)\nfunc f(s: *S) -> u32 => s.cb(1)`)).toEqual([refused('(u32) -> u32')])
  })

  test('says nothing more of the call, and still checks its arguments', () => {
    expect(errs('func apply(g: (u32) -> u32, x: u32) -> u64 => g(x)')).toEqual([refused('(u32) -> u32')])
    expect(errs('func apply(g: (u32) -> u32, x: f64) -> u32 => g(x)')).toEqual([refused('(u32) -> u32'), 'argument 1: cannot assign f64 to u32'])
  })

  test('a function named directly is called as before', () => {
    expect(errs('func inc(a: u32) -> u32 => a + 1\nfunc f(x: u32) -> u32 => inc(inc(x))')).toEqual([])
    expect(errs('import "env" "now" func now() -> u64\nfunc f() -> u64 => now()')).toEqual([])
  })
})

describe('types that refer to themselves', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const holds = (name: string) => `type '${name}' contains itself: a type can only refer to itself through a pointer or a slice`

  test('through a pointer or a slice, a field is the type again, at any depth', () => {
    const node = 'type Node = (next: ?*Node, v: u32)\n'
    expect(errs(`${node}func f(h: *Node) -> ?*Node => h.next`)).toEqual([])
    expect(errs(`${node}func f(h: *Node) -> u32 => if let a = h.next { if let b = a.next { if let c = b.next { c.v } else { 0 } } else { 0 } } else { 0 }`)).toEqual([])
    expect(errs(`${node}func f(h: *Node, p: ?*Node) -> bool {\n  let q: ?*Node = h.next\n  return q == p\n}`)).toEqual([])
    expect(errs('type Tree = (kids: []Tree, v: u32)\nfunc f(t: Tree) -> u32 => if let k = t.kids[0] { if let l = k.kids[1] { l.v } else { 0 } } else { 0 }')).toEqual([])
    expect(errs('type Tree = (kids: [*]Tree, n: u32)\nfunc f(t: *Tree) -> u32 => t.kids[0].kids[1].n')).toEqual([])
    // Through each other, and through another name for it
    expect(errs('type A = (b: ?*B, v: u32)\ntype B = (a: ?*A, w: u32)\nfunc f(a: *A) -> u32 => if let b = a.b { if let c = b.a { c.v } else { 0 } } else { 0 }')).toEqual([])
    expect(errs(`${node}type Link = Node\nfunc f(h: *Link) -> ?*Link => h.next\nfunc g(h: *Node) -> ?*Node => f(h)`)).toEqual([])
  })

  test('two types that refer to themselves are one type when nothing on the way round tells them apart', () => {
    const two = 'type A = (next: ?*A, v: u32)\ntype B = (next: ?*B, v: u32)\ntype C = (next: ?*C, v: u16)\n'
    expect(errs(`${two}func f(a: *A) -> *B => a`)).toEqual([])
    expect(errs(`${two}func f(a: *A) -> *C => a`)).toEqual(['cannot assign *A to *C'])
    expect(errs('type A = (kids: []A, v: u32)\ntype B = (kids: []B, v: u64)\nfunc f(a: []A) -> []B => a')).toEqual(['cannot assign []A to []B'])
  })

  test('holding itself, not through a pointer or a slice, it has no size', () => {
    expect(errs('type N = (a: N, v: u32)\nfunc f(n: *N) -> u32 => n.v')).toEqual([holds('N')])
    expect(errs('type N = (a: [2]N, v: u32)\nfunc f(n: *N) -> u32 => n.v')).toEqual([holds('N')])
    expect(errs('type L = L\nfunc f(n: L) -> u32 => 1')).toEqual([holds('L')])
    // Said where the round is closed
    expect(errs('type A = (b: B, v: u32)\ntype B = (a: ?*A, w: A)\nfunc f(a: A, b: B) -> u32 => a.v')).toEqual([holds('B')])
    expect(errs('type A = B\ntype B = A\nfunc f(n: A) -> u32 => 1')).toEqual([holds('B')])
    expect(errs('func L(comptime T: type) -> type => (head: T, rest: ?*T)\ntype Knot = L(Knot)\nfunc f(p: *Knot) -> u32 => sizeof(Knot)')).toEqual([holds('Knot')])
  })
})

describe('types declared further down', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('a chain of names resolves in whatever order it is declared', () => {
    const chain = 'type A = B\ntype B = C\ntype C = u32\n'
    expect(errs(`${chain}func f(a: A) -> u32 => a + 1\nfunc g(x: u32) -> A => x\nfunc h() -> u32 => sizeof(A)`)).toEqual([])
    expect(errs(`${chain}func f(a: A, b: B) -> bool => a == b`)).toEqual([])
    // Through the fields of structs
    const fields = 'type S = (t: T, v: A)\ntype T = (u: U, w: B)\ntype U = (x: C)\n'
    expect(errs(`${fields}${chain}func f(s: S) -> u32 => s.t.u.x + s.t.w + s.v\nfunc g() -> u32 => sizeof(S)`)).toEqual([])
    expect(errs(`${fields}${chain}func f(s: *S) -> u32 => s.t.u.x\nfunc g(x: (t: (u: (x: u32), w: u32), v: u32)) -> S => x`)).toEqual([])
  })

  test('a global, a def or a data that names a type declared below it is checked against that type', () => {
    expect(errs('global one: Byte = 1\nglobal origin: (first: Byte, second: u16) = (1, 2)\ntype Byte = u8\nfunc f() -> u32 => origin.second + one')).toEqual([])
    expect(errs('global origin: P = P(1, 2)\ntype P = (first: Byte, second: u16)\ntype Byte = u8\nfunc f() -> u32 => origin.second')).toEqual([])
    expect(errs('data table = [P(3, 4)]\ndef four = 4:Byte\ntype P = (first: Byte, second: u16)\ntype Byte = u8\nfunc f() -> u32 => (table as *P).second + four')).toEqual([])
    // And refused where it does not fit, as it is above
    expect(errs('global one: Byte = 300\ntype Byte = u8')).toEqual(['cannot assign int(300) to Byte'])
  })
})

describe('types too large to write out', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const large = (name: string) => `type '${name}' is too large: written out in full it has more than 65536 parts`
  // D(k) = (a: D(k - 1), b: D(k - 1)) has 2^(k + 1) - 1 parts: D15 is the largest under the limit.
  const doubling = (n: number, order: 'up' | 'down' = 'up') => {
    const decls = ['type D0 = u8', ...Array.from({ length: n }, (_, i) => `type D${i + 1} = (a: D${i}, b: D${i})`)]
    return `${(order === 'up' ? decls : decls.reverse()).join('\n')}\n`
  }

  test('is one error, where the first type too large is declared, in whatever order', () => {
    expect(errs(`${doubling(15)}func f(p: *D15) -> u8 => p.a.b.a.b.a.b.a.b.a.b.a.b.a.b.a`)).toEqual([])
    expect(errs(`${doubling(16)}func f(p: *D16) -> u32 => 1`)).toEqual([large('D16')])
    expect(errs(`${doubling(40)}func first(comptime T: type, p: *T) -> *T => p\nfunc f(p: *D40) -> u32 => sizeof(D40)\nfunc g(d: D40, p: *D40) -> *D40 => first(p)`)).toEqual([large('D16')])
    expect(errs(`${doubling(40, 'down')}func f(p: *D40) -> u32 => sizeof(D40)`)).toEqual([large('D16')])
    // Through pointers too: the pointers are written out with what they point to
    expect(errs(`type P0 = u8\n${Array.from({ length: 30 }, (_, i) => `type P${i + 1} = (p: *P${i}, q: *P${i})`).join('\n')}\nfunc f(p: *P30) -> u32 => 1`)).toEqual([large('P15')])
  })

  test('a generic type that doubles is one error where it is applied', () => {
    const D = 'func D(comptime T: type) -> type => (a: T, b: T)\n'
    const nest = (n: number, inner: string) => `${'D('.repeat(n)}${inner}${')'.repeat(n)}`
    expect(errs(`${D}func f(p: *${nest(15, 'u8')}) -> u32 => 1`)).toEqual([])
    expect(errs(`${D}func f(p: *${nest(40, 'u8')}) -> u32 => 1`)).toEqual([large(nest(16, 'u8'))])
    // Inside the body of another, said where that one is applied
    expect(errs(`${D}func Big(comptime T: type) -> type => (x: ${nest(18, 'T')})\nfunc f(p: *Big(u8)) -> u32 => 1`)).toEqual([large('Big(u8)')])
  })

  test('a type made deep by its names is counted however deep it is', () => {
    // 3000 types in a ring through pointers: each is written out through all
    // the others before it comes round, 12000 parts and 9000 levels deep.
    const ring = Array.from({ length: 3000 }, (_, i) => `type T${i} = (n: ?*T${(i + 1) % 3000}, v: u32)`).join('\n')
    expect(errs(`${ring}\nfunc f(t: *T0) -> u32 => if let n = t.n { n.v } else { t.v }`)).toEqual([])
  })

  test('a type written in place is one error where it is written, as a whole', () => {
    // *(a: D14, b: D14) has 65536 parts, *(a: D15, b: D15) 131072
    expect(errs(`${doubling(15)}func f(p: *(a: D14, b: D14)) -> u32 => 1`)).toEqual([])
    expect(errs(`${doubling(15)}func f(p: *(a: D15, b: D15)) -> u32 => 1`)).toEqual([large('*(a: D15, b: D15)')])
    const many = Array.from({ length: 300 }, (_, i) => `f${i}: D15`).join(', ')
    expect(errs(`${doubling(15)}func f(p: *D15) -> u32 {\n  let q = p as *(${many})\n  return 1\n}`)).toEqual([large(`*(${many})`)])
    // As a type argument, and inside a generic, once for each instance it is in
    expect(errs(`${doubling(15)}func id(comptime T: type, p: *T) -> u32 => 1\nfunc f(p: *D15) -> u32 => id((D15, D15), p)`)).toEqual([large('(D15, D15)')])
    expect(errs(`${doubling(15)}func g(comptime T: type, x: *T) -> u32 {\n  let q = 8 as *(a: T, b: T)\n  return 1\n}\nfunc f(d: *D15) -> u32 => g(D15, d)`)).toEqual([`${large('*(a: D15, b: D15)')}, in g(T = D15)`])
  })

  // [2][2]...[2]u8, thirty deep: 61 parts written once, 2^30 values held by value
  const halves = `${'[2]'.repeat(30)}u8`
  const at = (i: number) => (i % 2 ? '[0]' : '[1]')
  const reach = Array.from({ length: 30 }, (_, i) => at(i)).join('')

  test('held by value, an array counts each of its elements', () => {
    // The parameter would be 2^30 registers: codegen ran out of memory laying them out.
    expect(errs(`func f(x: ${halves}) -> u8 => 0`)).toEqual([large(halves)])
    expect(errs(`type T = ${halves}\nfunc f(x: T) -> u8 => 0`)).toEqual([large('T')])
    expect(errs('func f(x: [1073741824]u8) -> u8 => 0')).toEqual([large('[1073741824]u8')])
    // [N]T is the array and N of T: 65535 bytes are 65536 parts, the limit.
    // (A parameter is held to 1000 registers besides: see the size of a function.)
    expect(errs('global x: [65535]u8 = [0; 65535]\nfunc f() -> u8 => x[0]')).toEqual([])
    expect(errs('global x: [65536]u8 = [0; 65536]\nfunc f() -> u8 => x[0]')).toEqual([large('[65536]u8')])
    expect(errs('func f(x: [65536]u8) -> u8 => x[0]')).toEqual([large('[65536]u8')])
    // An array of none still writes out its element once.
    expect(errs(`func f(x: [0]${halves}) -> u8 => 0`)).toEqual([large(`[0]${halves}`)])
  })

  test('so is a result, a variable, a global, and a field or element of one', () => {
    const big = '[1048576]u8'
    const S = `type S = (a: ${big}, b: u8)\n`
    expect(errs(`func f(p: *${big}) -> ${big} => p.*`)).toEqual([large(big)])
    expect(errs(`func f(p: *${big}) -> (a: ${big}, b: u8) => (p.*, 1)`)).toEqual([large(big)])
    // Said where the type is written, or else at the variable
    expect(errs(`func f(p: *${big}) -> u8 {\n  let x: ${big} = p.*\n  return 0\n}`)).toEqual([large(big)])
    expect(errs(`func f(p: *${big}) -> u8 {\n  let x = p.*\n  return 0\n}`)).toEqual([large(big)])
    // A pattern of it is one error, whatever names it binds
    expect(errs(`func f(p: *${big}) -> u8 {\n  let (a, b) = (p.*, 1)\n  return b\n}`)).toEqual([large(`(${big}, i32)`)])
    // and its names are declared as a let's are: seen to the end of the
    // block, and never taking the name of a variable already declared
    const named = large(`(a: ${big}, b: i32)`)
    expect(errs(`func f(p: *${big}) -> i32 {\n  for i in 2 {\n    let (a:, b:) = (a: p.*, b: 1)\n    return b\n  }\n  return 0\n}`)).toEqual([named])
    expect(errs(`func f(p: *${big}) -> i32 {\n  let b = 2\n  let (a:, b:) = (a: p.*, b: 1)\n  return b\n}`)).toEqual([named, "'b' is already declared in this scope"])
    expect(errs(`global g: ${big} = [0; 1048576]\nfunc f() -> u8 => 0`)).toEqual([large(big)])
    expect(errs(`import "m" "g" global g: ${big}\nimport "m" "h" func h(x: ${big}) -> u8\nfunc f() -> u8 => 0`)).toEqual([large(big), large(big)])
    // A struct is held with its fields, and the element of a loop or an if let is held
    expect(errs(`${S}func f(s: S) -> u8 => s.b`)).toEqual([large('S')])
    expect(errs(`${S}func f(p: *[2]S) -> u8 {\n  for s in p { }\n  return 0\n}`)).toEqual([large('S')])
    expect(errs(`${S}func f(q: []S, i: u32) -> u8 {\n  if let s = q[i] { return 1 }\n  return 0\n}`)).toEqual([large('S')])
    // The parameters of a function type are held whenever it is called
    expect(errs(`func f(g: (x: ${big}) -> u8) -> u8 => 0`)).toEqual([large(`(x: ${big}) -> u8`)])
    expect(errs(`type Op = (x: ${big}) -> u8\nfunc f() -> u8 => 0`)).toEqual([large('Op')])
    // And those of an instance, once it is made
    expect(errs(`func id(comptime T: type, x: T) -> u32 => 1\nfunc f(p: *${big}) -> u32 => id(p.*)`)).toEqual([`${large(big)}, in id(T = ${big})`])
  })

  test('a pointer to an array, or a slice of it, is in memory: its length counts nothing', () => {
    expect(errs(`func f(p: *${halves}) -> u8 => p${reach}`)).toEqual([])
    expect(errs(`type T = ${halves}\nfunc f(p: *T, s: []T) -> u32 => s.len`)).toEqual([])
    expect(errs(`type S = (b: u8, a: ${halves})\nfunc f(p: *S) -> u8 => p.a${reach}`)).toEqual([])
    expect(errs('type Page = [65536]u8\ndata page = mut [0:u8; 65536]\ndata buf = mut [0:u8; 1048576]\nfunc f(p: *mut Page) -> u8 => p[65535] + buf[1048575]\nfunc g() -> u8 => f(page)')).toEqual([])
    expect(errs('func first(comptime T: type, p: *T) -> *T => p\nfunc f(p: *[1048576]u8) -> u8 => first(p)[7]')).toEqual([])
  })
})

describe('the size of a function', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  // The errors with what they are said at
  const at = (src: string) => checkModule(src).errors.map(e => `${src.slice(e.offset, e.offset + 3)}: ${e.message}`)
  const fix = 'keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)'
  const over = (here: string | null, owner = "function 'f'") =>
    `${owner} needs more than 50000 registers, the most a wasm function has${here ? ` (here ${here})` : ''} — ${fix}`
  const params = (n: number) => `the parameters are ${n} registers, more than the 1000 a wasm function takes — pass a large value by pointer`
  const results = (n: number) => `the results are ${n} registers, more than the 1000 a wasm function gives back — give a large value back through a pointer`
  const block = (what: string, type: string, n: number) =>
    `${what} that gives ${type} gives ${n} registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead`

  test('a value no variable holds counts: a value statement, a fill, but not a copy from memory to memory', () => {
    // p is a register, and the value of p.* 49999: 50000 in all
    expect(errs('func f(p: *[49999]u8) { p.* }')).toEqual([])
    expect(at('func f(p: *[50000]u8) { p.* }')).toEqual([`p.*: ${over('[50000]u8 is 50000')}`])
    // A copy moves bytes, in no registers
    expect(errs('func f(p: *mut [1073741824]u8, q: *[1073741824]u8) { p.* = q.* }')).toEqual([])
    expect(errs('type S = (b: u8, a: [1073741824]u8)\nfunc f(p: *mut S, q: *S) {\n  p.a = q.a\n  p.* = q.*\n  p.a[..] = q.a\n}')).toEqual([])
    // but not where the two hold the value in other ways
    expect(errs('type S = (b: u8, a: [60000]u8)\ntype T = (a: [60000]u8, b: u8)\nfunc f(p: *mut S, q: *T) { p.* = (q.b, q.a) }').length).toBe(1)
    // A whole value 2^30 bytes long: compiling it ran out of memory
    expect(errs('func f(p: *[1073741824]u8) { p.* }')).toEqual([over('[1073741824]u8 is 1073741824')])
    // A fill writes its value out once for each element, but for one that is one memory.fill
    expect(errs('func f(p: *mut [1073741824]u8) { p.* = [0:u8; 1073741824] }')).toEqual([])
    expect(errs('func f(p: *mut [1000000]u32) { p.* = [1:u32; 1000000] }')).toEqual([over('u32, written out 1000000 times, is 1000000')])
    expect(errs('func f(p: *mut [49998]u8) { p.* = [0; 49998] }')).toEqual([])
    expect(errs('func k(x: u32) -> u8 => x as u8\nfunc f(p: *mut [25000]u8, a: u32) { p.* = [k(a); 25000] }')).toEqual([over('u32, written out 25000 times, is 25000')])
    // The values of a function add up, the variables with them
    expect(at('func f(q: *[20000]u8) {\n  q.*\n  q.*\n  q.* // the third\n}')).toEqual([`q.*: ${over('[20000]u8 is 20000')}`])
    expect(at('func f(p: *[30000]u8) -> u8 {\n  let x: [30000]u8 = p.*\n  return x[1]\n}')).toEqual([])
    // What a let computes is in the variable's own registers (#401), also part by part
    expect(errs('func f() -> u8 {\n  let x: [49998]u8 = [0; 49998]\n  return x[2]\n}')).toEqual([])
    expect(errs('func f(a: u8) -> u8 {\n  let (x, y) = ([a; 24997], [(a); 24997])\n  return x[2] + y[3]\n}')).toEqual([])
    expect(errs('func f(a: u32) -> u32 {\n  let x: [9999]u32 = [a * 3 + 1; 9999]\n  return x[2]\n}')).toEqual([])
    expect(errs('func f(a: u32) -> u32 {\n  let x: [10001]u32 = [a * 3 + 1; 10001]\n  return x[2]\n}')).toHaveLength(1)
    expect(at('func f(p: *[30000]u8) -> u8 {\n  let x: [30000]u8 = p.*\n  let y: [30000]u8 = p.*\n  return x[1] + y[1]\n}')).toEqual([`y: : ${over('y: [30000]u8 is 30000')}`])
  })

  test('a place read in part is not computed, nor one written', () => {
    const S = 'type S = (n: u32, body: [1073741824]u8)\n'
    expect(errs(`${S}func f(p: *[1073741824]u8, s: *S) -> u8 => (p.*)[3] + p.*[4] + s.body[5] + s.*.body[6]`)).toEqual([])
    expect(errs(`${S}func f(p: *mut [1073741824]u8, s: *mut S) {\n  p.*[3] = 1\n  s.body[4] = 2\n  &p[5]\n  p[..] = 0\n}`)).toEqual([])
    // Nor is a literal laid out in memory, unless a value in it is only known when the program runs
    expect(errs('func sum(p: *[100000]u8) -> u8 => p[0]\nfunc f() -> u8 => sum(&[0; 100000])')).toEqual([])
    expect(errs('func sum(p: *[100000]u8) -> u8 => p[0]\nfunc k(x: u32) -> u8 => x as u8\nfunc f(a: u32) -> u8 => sum(&[k(a); 100000])')).toEqual([over('u8, written out 100000 times, is 100000')])
    // A field written (a:) is the variable a
    expect(errs('func f(q: *[20000]u8) -> u8 {\n  let a: [20000]u8 = q.*\n  let p: *[2](a: [20000]u8) = &[(a:), (a:)]\n  return p[1].a[0]\n}')).toEqual([over('[20000]u8 is 20000')])
  })

  test('a deferred expression counts at each exit that writes it out', () => {
    const body = (returns: number) => Array.from({ length: returns }, (_, i) => `  return ${i} when a == ${i}\n`).join('')
    const src = (returns: number) => `func k(p: [1000]u8) -> u8 => p[0]\nfunc f(p: *[1000]u8, a: u32) -> u8 {\n  defer k(p.*)\n${body(returns)}  return 99\n}`
    // 1001 registers each time (the call and p.*), written out at each return and at the end
    expect(errs(src(47))).toEqual([])
    expect(errs(src(48))).toEqual([over('[1000]u8, written out 50 times, is 50000')])
  })

  test('the exits after a defer are counted in time linear in the function', () => {
    // Each defer counted what follows it again, the bytes of a literal among them: this took 15 s
    const src = `func k() -> u8 => 1\nfunc f() -> u8 {\n${'  defer k()\n'.repeat(2000)}  let t = "${'y'.repeat(20000)}"\n  return t[0]\n}`
    expect(errs(src)).toEqual([])
  }, 4000)

  test('an if or a ?? gives at most 1000 registers', () => {
    const value = (n: number) => `func f(c: bool, p: *[${n}]u8, q: *[${n}]u8) -> u8 => (if c { p.* } else { q.* })[3]`
    expect(errs(value(1000))).toEqual([])
    expect(errs(value(1001))).toEqual([block('an if', '[1001]u8', 1001)])
    expect(errs(value(1073741824))).toEqual([block('an if', '[1073741824]u8', 1073741824)])
    expect(errs('func f(c: u32, p: *[1001]u8, q: *[1001]u8) -> u8 => (if c == 0 { p.* } elif c == 1 { q.* } else { p.* })[2]')).toEqual([block('an if', '[1001]u8', 1001)])
    expect(errs('type R = (a: [1001]u8)\nfunc f(s: []R, q: *R, i: u32) -> u8 => (s[i] ?? q.*).a[2]')).toEqual([block('a ??', 'R', 1001)])
  })

  test('the parameters and the results are at most 1000 registers each', () => {
    expect(errs('func f(x: [999]u8, y: u32) -> u8 => x[0]\nfunc g(p: *[1000]u8) -> [1000]u8 => p.*')).toEqual([])
    // Said at the parameter that goes over
    expect(at('func f(x: [1000]u8, y: u32) -> u8 => x[0]')).toEqual([`y: : ${params(1001)}`])
    expect(errs('func g(p: *[1001]u8) -> [1001]u8 => p.*')).toEqual([results(1001)])
    expect(errs('func g(p: *[600]u8) -> (a: [600]u8, b: [401]u8) => (p.*, [0; 401])')).toEqual([results(1001)])
    // 40 parameters of 65535 bytes each: compiling it took minutes
    const many = Array.from({ length: 40 }, (_, i) => `a${i}: [65535]u8`).join(', ')
    expect(errs(`func f(${many}) -> u8 => 0`)).toEqual([params(2621400)])
    // A function type, an imported function, an instance
    expect(errs('type Op = (x: [1001]u8) -> u8\nfunc f(o: *Op) -> u8 => 0')).toEqual([params(1001)])
    expect(errs('import "m" "h" func h(x: [600]u8, y: [401]u8) -> u8\nfunc f() -> u8 => 0')).toEqual([params(1001)])
    expect(errs('func id(comptime T: type, x: T) -> u32 => 1\nfunc f(p: *[1001]u8) -> u32 => id(p.*)')).toEqual([`${params(1001)}, in id(T = [1001]u8)`])
  })

  test('the globals, imports and exports of a program are those of one wasm module', () => {
    const globals = (n: number) => Array.from({ length: n }, (_, i) => `global g${i}: [65535]u8 = [0; 65535]\n`).join('')
    // 15 are 983025 wasm globals, 16 more than the 1000000 a module has
    expect(errs(globals(15))).toEqual([])
    expect(at(globals(16))).toEqual(['g15: the program has more than 1000000 wasm globals, the most a wasm module has (here g15: [65535]u8 is 65535) — keep a large value in memory, as data'])
    const share = 'share a large value through memory, behind a pointer'
    expect(errs('export global a: [65535]u8 = [0; 65535]\nexport global b: [65535]u8 = [0; 65535]')).toEqual([`the program exports more than 100000 wasm functions, globals and memories, the most a wasm module has (here b: [65535]u8 is 65535) — ${share}`])
    expect(errs('import "m" "a" global a: [65535]u8\nimport "m" "b" global b: [65535]u8')).toEqual([`the program imports more than 100000 wasm functions and globals, the most a wasm module has (here b: [65535]u8 is 65535) — ${share}`])
    // The modules of a program are one wasm module: their globals add up, in
    // the order the modules are checked, the imported one first. Only the
    // entry module's exports are the module's. A module is named by the path
    // the loader resolves its import to (on Windows with a drive and
    // backslashes).
    const [lib, main] = [resolve('/p/lib.ents'), resolve('/p/main.ents')]
    const modules = new Map([
      [lib, `${globals(8)}export global big: [65535]u8 = [0; 65535]\nexport global more: [65535]u8 = [0; 65535]\n`],
      [main, `import "./lib" "big" global big: [65535]u8\n${globals(8)}export func f() -> u8 => big[0]\n`],
    ].map(([path, src]) => [path, { module: parse(src).module!, source: src }]))
    const program = typecheckProgram(modules, main)
    expect(program.errors.map((e) => e.message)).toEqual(['the program has more than 1000000 wasm globals, the most a wasm module has (here g5: [65535]u8 is 65535) — keep a large value in memory, as data'])
    expect(program.results.get(main)!.errors.length).toBe(1)
  })

  test('a test is a function, and so is an instance', () => {
    expect(errs('test "big" {\n  let p = 8 as *mut [60000]u8\n  p[..] = [0; 60000]\n}')).toEqual([over('u8, written out 60000 times, is 60000', 'test "big"')])
    const copy = 'func copy(comptime T: type, p: *mut T, q: *T) { let v = q.*  p.* = v }\n'
    expect(errs(`${copy}func f(p: *mut [600]u8, q: *[600]u8) { copy(p, q) }`)).toEqual([])
    expect(errs(`${copy}func f(p: *mut [60000]u8, q: *[60000]u8) { copy(p, q) }`)).toEqual([`${over('v: [60000]u8 is 60000', "function 'copy'")}, in copy(T = [60000]u8)`])
  })
})

// #40: two memory declarations passed the check, and the compiler then
// stopped with a stack trace.
describe('a program declares its memory once', () => {
  const twice = 'memory is already declared: a program has one memory declaration at most'
  const errsOf = (src: string) => typecheck(parse(src).module!, { source: src }).errors.map((e) => e.message)
  const programOf = (files: [string, string][], entry: string) => {
    const modules = new Map(files.map(([path, src]) => [resolve(path), { module: parse(src).module!, source: src }]))
    const program = typecheckProgram(modules, resolve(entry))
    return [...program.results].flatMap(([path, r]) => r.errors.map((e) => `${path.replace(/^.*[\\/]/, '')}: ${e.message}`))
  }

  test('in one module, at the second, saying where the first is', () => {
    const src = 'memory 1\nexport func f() -> u32 => 1\nexport memory 2\n'
    const found = typecheck(parse(src).module!, { source: src }).errors
    expect(found.map((e) => e.message)).toEqual([`${twice} (first declared at 1:1)`])
    expect(found[0].offset).toBe(src.indexOf('export memory'))
    // Exported twice, it is still this one error, not an export name used twice too.
    expect(errsOf('export memory\nexport memory 2')).toEqual([`${twice} (first declared at 1:1)`])
    // Three: each after the first
    expect(errsOf('memory\nmemory 2\nmemory 3')).toEqual([`${twice} (first declared at 1:1)`, `${twice} (first declared at 1:1)`])
  })

  test('in two modules, in the one checked later, naming the other', () => {
    // main imports lib: lib is checked first
    expect(programOf([
      ['/p/lib.ents', 'export memory 2\nexport func one() -> u32 => 1\n'],
      ['/p/main.ents', 'import "./lib" ("one" func one() -> u32)\n\nmemory 4\nexport func two() -> u32 => one() + 1\n'],
    ], '/p/main.ents')).toEqual([`main.ents: ${twice} (first declared at lib.ents:1:1)`])
    // Two imports of the entry: the second one has it.
    expect(programOf([
      ['/p/a.ents', '// a\n\n  memory 2\nexport func one() -> u32 => 1\n'],
      ['/p/b.ents', 'export memory\nexport func two() -> u32 => 2\n'],
      ['/p/main.ents', 'import "./a" ("one" func one() -> u32)\nimport "./b" ("two" func two() -> u32)\nexport func f() -> u32 => one() + two()\n'],
    ], '/p/main.ents')).toEqual([`b.ents: ${twice} (first declared at a.ents:3:3)`])
    // One module with a memory declaration is no error, wherever it is.
    expect(programOf([
      ['/p/lib.ents', 'export memory 2\nexport func one() -> u32 => 1\n'],
      ['/p/main.ents', 'import "./lib" ("one" func one() -> u32)\nexport func two() -> u32 => one() + 1\n'],
    ], '/p/main.ents')).toEqual([])
  })

  test('two modules with one file name are told apart by their paths', () => {
    expect(programOf([
      ['/p/x/lib.ents', 'export memory 2\nexport func one() -> u32 => 1\n'],
      ['/p/y/lib.ents', '\nmemory 1\nexport func two() -> u32 => 2\n'],
      ['/p/main.ents', 'import "./x/lib" ("one" func one() -> u32)\nimport "./y/lib" ("two" func two() -> u32)\nexport func three() -> u32 => one() + two()\n'],
    ], '/p/main.ents')).toEqual([`lib.ents: ${twice} (first declared at x/lib.ents:1:1)`])
    // One beside the entry's directory, and one of the entry's name
    expect(programOf([
      ['/p/main.ents', 'export memory 2\nexport func one() -> u32 => 1\n'],
      ['/q/main.ents', 'import "../p/main" ("one" func one() -> u32)\nmemory 1\nexport func two() -> u32 => one()\n'],
    ], '/q/main.ents')).toEqual([`main.ents: ${twice} (first declared at ../p/main.ents:1:1)`])
  })

  test('a module only a test imports counts where the tests are built', () => {
    const files: [string, string][] = [
      ['/p/lib.ents', 'export memory 2\nexport func one() -> u32 => 1\n'],
      ['/p/main.ents', 'memory 1\nexport func f() -> u32 => 1\ntest "t" {\n  import "./lib" ("one" func one() -> u32)\n  assert one() == 1\n}\n'],
    ]
    expect(programOf(files, '/p/main.ents')).toEqual([`main.ents: ${twice} (first declared at lib.ents:1:1)`])
    const modules = new Map(files.map(([path, src]) => [resolve(path), { module: parse(src).module!, source: src }]))
    expect(typecheckProgram(modules, resolve('/p/main.ents'), { includeTests: false }).errors).toEqual([])
  })
})

describe('a name for a pointer, a slice, an array or an optional', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const names = `type P = *mut u16
type S = []f64
type A = [4]i8
type M = [*]u32
type O = ?*i32
type PP = *mut P
type PA = *mut [3]u8
type E = []P
`

  test('is the type it names: dereferenced, measured, indexed and unwrapped', () => {
    expect(errs(`${names}func a(p: P) -> u16 => p.*
func b(s: S) -> f64 => s.ptr[0]
func c(s: S) -> u32 => s.len
func d(x: A) -> i8 => x[2]
func e(m: M, i: u32) -> u32 => m[i]
func f(p: O) -> i32 => if let q = p { q.* } else { 4 }
func g(p: PP, q: P) { p.* = q }
func h(p: PA) -> u32 => p.len + p[2]
func i(p: O, q: *i32) -> i32 => (p ?? q).*
func j(e: E, i: u32) -> u16 => if let p = e[i] { p.* } else { 0 }
func k(s: S) -> f64 {
  let t: f64 = 0.0
  for v in s { t += v }
  return t
}`)).toEqual([])
  })

  test('lays out a literal, in data or in place, and makes a pointer to it a slice', () => {
    // A data declared with the name, or a literal given for it after a colon
    // (PA is a *mut [3]u8: its literal is written with mut, as for the
    // pointer it names)
    expect(errs(`${names}type B = [3]u16\ntype PB = *B\ndata s: S = [1.5, 2.5]\ndata pa: PA = mut [1, 2, 3]\ndata pb: PB = [4, 5, 6]\ndata ms = mut [0.0:f64; 4]:S\nfunc f() -> u32 => s.len + pa[1] + pb.len + ms.len`)).toEqual([])
    // A pointer to a name for an array, whatever names the pointer
    expect(errs(`${names}type B = [3]u16\ntype PB = *B\nfunc f() -> []u16 {\n  let q: *B = &[1, 2, 3]\n  let r: PB = q\n  let m: [*]u16 = r\n  let s: []u16 = r\n  return q\n}`)).toEqual([])
    // Not as writable as a slice that is: the same refusal as written out
    expect(errs(`${names}type B = [3]u16\nfunc f(q: *B) -> []mut u16 => q`)).toEqual(['cannot assign *B to []mut u16'])
  })

  test('and what cannot be done with the type cannot be done with the name', () => {
    expect(errs(`${names}func a(s: S) -> f64 => s.*`)).toEqual(['cannot use .* on S - use [0] to access the first element'])
    expect(errs(`${names}func a(x: A, i: u32) -> i8 => x[i]`)).toEqual(['dynamic index on value type [4]i8 — use a pointer or slice for dynamic access'])
    expect(errs(`${names}func a(m: M) -> u32 => m.len`)).toEqual(['cannot get .len on unbounded array [*]u32 - length is unknown'])
    expect(errs(`${names}func a(p: P) -> u32 => p[0..2].len`)).toEqual(['cannot take a range of *mut u16: use a slice or a pointer to an array of N elements, *[N]T'])
  })
})

describe('arguments by place and by name', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('a function or a builtin is called with positional arguments only', () => {
    expect(errs(`
      func f(a: i32, b: i32) -> i32 => a - b
      func g() -> i32 => f(b: 1, a: 2)
      func h(b: i32) -> i32 => f(b:, 3)
      func k(x: i32) -> i32 => x.f(b: 2)
      func m(x: i32, y: i32) -> i32 => min(a: x, b: y)
    `)).toEqual([
      "'f' takes positional arguments",
      "'f' takes positional arguments",
      "'f' takes positional arguments",
      "'min' takes positional arguments",
    ])
    expect(errs(`
      func h(k: u32) -> u32 => k
      func g(x: u32) -> u32 => h(k: x)
    `)).toEqual(["'h' takes positional arguments"])
  })

  test('a constructor gives each field once, by name or by place', () => {
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func a() -> Pt => Pt(1, q: 2)
      func b() -> Pt => Pt(r: 2, 1)
      func c(q: i32) -> Pt => Pt(q, r: 2)
    `)).toEqual(["Pt: field 'q' is given twice", "Pt: field 'r' is given twice"])
  })

  test('a tuple literal with names gives each field of the struct once, by name or by place', () => {
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func a() -> Pt => (q: 1, z: 2)
      func b() -> Pt => (q: 1)
      func c() -> Pt => (q: 1, q: 2)
      func d() -> Pt => (r: 2, 1)
      func e(q: i32) -> Pt => (q, r: 2)
      func f(r: i32) -> Pt => (r:, q: 1)
    `)).toEqual([
      "field 'z' not found in Pt, whose fields are q and r",
      'Pt expects 2 fields, got 1: no value for r',
      "Pt: field 'q' is given twice",
      "Pt: field 'r' is given twice",
    ])
    expect(errs(`
      type One = (v: i32)
      func a() -> One => (w: 5)
    `)).toEqual(["field 'w' not found in One, whose only field is v"])
    expect(errs(`
      func a(p: [*]u8) -> []u8 => (len: 2)
      func b(p: [*]u8) -> []u8 => (ptr: p, len: 2, wid: 3)
    `)).toEqual(['[]u8 expects 2 fields, got 1: no value for ptr', '[]u8 expects 2 fields, got 3'])
    // A value keeps its order: the error says where to give it the type.
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func mk() -> (r: i32, q: i32) => (1, 2)
      func a() -> Pt => mk()
      func b() -> (a: i32, q: i32) => (1, 2)
      func c() -> Pt => b()
    `)).toEqual([
      "cannot assign (r: i32, q: i32) to Pt: its fields have the names of Pt's in another order, and only a literal gives fields by name; give the value the type Pt where it is made",
      'cannot assign (a: i32, q: i32) to Pt',
    ])
    // A tuple type without names, a slice and a tuple result have the
    // fields they have.
    expect(errs(`
      func f() -> (i32, i32) => (y: 1, x: 2)
      func g(p: [*]u8) -> []u8 => (len: 3, p: p)
      func h(p: [*]u8) -> []u8 => (len: 3, len: 4)
      func k() -> (q: i32, r: i32) => (a: 1, r: 2)
      func m(p: [*]u8, n: i64) -> []u8 => (len: n, ptr: p)
    `)).toEqual([
      "field 'y' not found in (i32, i32), whose fields have no names: give the values by position",
      "field 'x' not found in (i32, i32), whose fields have no names: give the values by position",
      "field 'p' not found in []u8: a slice's fields are ptr and len",
      "[]u8: field 'len' is given twice",
      "field 'a' not found in (q: i32, r: i32), whose fields are q and r",
      'slice length: cannot assign i64 to u32',
    ])
  })

  test('branches can give the result fields in different orders', () => {
    expect(errs(`
      func orders(c: bool, n: u32) -> (lo: u32, hi: u32) {
        let k: u32 = n + 1
        return if c { (hi: k, lo: 3) } else { (lo: 4, hi: k) }
      }
      func chained(m: u32) -> (lo: u32, hi: u32) {
        return if m == 0 { (hi: m, lo: 3:u32) } elif m == 1 { (lo: m, hi: 1:u8) } else { (lo: 2, hi: m) }
      }
    `)).toEqual([])
  })

  test('a tuple laid out as a struct in data gives each field a value of its type', () => {
    expect(errs(`
      type Small = (b: u8, w: u32)
      data s: *Small = (300, 1)
      data t: *Small = (w: 1.5, b: 2)
      data u: *Small = (w: 1, b: 2)
    `)).toEqual(['cannot assign int(300) to u8', 'cannot assign float(1.5) to u32'])
  })

  test('a value of a struct type is not a constructor', () => {
    expect(errs(`
      type Pt = (q: i32, r: i32)
      func f(p: Pt) { p(3, 4) }
      func g() {
        let p = Pt(1, 2)
        p(3, 4)
      }
    `)).toEqual(['cannot call non-function type: Pt', 'cannot call non-function type: Pt'])
  })
})

describe('a name declared twice at the top of a module', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('is one thing', () => {
    const twice = (name: string) => `'${name}' is already declared`
    expect(errs(`
      global x: i32 = 1
      global x: i64 = 2
      export global y: i32 = 1
      global y: i32 = 2
      def d = 1
      global d: i32 = 2
      global e: i32 = 2
      def e = 1
      data b = [1, 2]
      global b: i32 = 2
      import "m" "g" global g: i32
      global g: i32 = 1
      func f() -> i32 => 1
      global f: i32 = 3
      global h: i32 = 3
      func h() -> i32 => 1
      def k = 4
      import "m" "k" func k() -> i32
    `)).toEqual(['x', 'y', 'd', 'e', 'b', 'g', 'f', 'h', 'k'].map(twice))
    // So is a function, whatever its parameters.
    expect(errs(`
      func f(a: u32) -> u32 => a
      func f(a: u64) -> u32 => 1
      import "m" "f" func f(a: f64) -> u32
    `).map(m => m.replace(/ \(first.*$/, ''))).toEqual([twice('f'), twice('f')])
  })

  test('the first declaration is the one the name stands for', () => {
    expect(errs(`
      global x: i64 = 1
      global x: f64 = 2.5
      func f() -> i64 => x
    `)).toEqual(["'x' is already declared"])
  })

  test('a test takes no name of the module\'s', () => {
    expect(errs(`
      global x: i32 = 5
      def k = 4
      data b = [1, 2]
      func f() -> i32 => 1
      func get() -> i32 => x + k + b[0] + f()
      test "t" {
        func x() -> i32 => 7
        func k() -> i32 => 7
        func b() -> i32 => 7
        import "env" "x" global x: i32
        import "env" "f" global f: i32
        import "env" "k" func k() -> i32
        assert get() == 11
      }
    `).map((m) => m.replace(/ \(first.*$/, ''))).toEqual([
      "'x' is already declared: a function declared in a test cannot reuse the name of a global",
      "'k' is already declared: a function declared in a test cannot reuse the name of a def",
      "'b' is already declared: a function declared in a test cannot reuse the name of a data block",
      "'x' is already declared: an import in a test cannot reuse the name of a global",
      "'f' is already declared: an import in a test cannot reuse the name of a function of the module",
      "'k' is already declared: an import in a test cannot reuse the name of a def",
    ])
    // A test's own names, which another test can declare too
    expect(errs(`
      func f() -> i32 => 1
      test "t" {
        func h() -> i32 => 3
        import "env" "g" global g: i32
        assert f() + h() + g == 4
      }
      test "u" {
        func h() -> i32 => 4
        assert h() == 4
      }
    `)).toEqual([])
  })
})

describe('only a variable is assigned', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('by = or by a pattern: a def, a data block or a function is not one', () => {
    expect(errs(`
      func f() -> i32 => 1
      def k = 3
      data d = [1:u8]
      data e = [2:u8]
      func a() {
        d = e
        k += 1
        f = 5
      }
      func b(p: i32) {
        d = e
        (p, k) = (1, 2)
        (x: p, y: f) = (x: 1, y: 2)
      }
    `)).toEqual([
      "cannot assign to 'd': it is not a variable",
      "cannot assign to 'k': it is not a variable",
      "cannot assign to 'f': it is not a variable",
      "cannot assign to 'd': it is not a variable",
      "cannot assign to 'k': it is not a variable",
      "cannot assign to 'f': it is not a variable",
    ])
    // Locals, params and globals are.
    expect(errs(`
      global g: i32 = 0
      func a(p: i32) -> i32 {
        let v = 0
        (g, p, v) = (1, 2, 3)
        let q = g + p + v
        g = 4
        p += 1
        return q
      }
    `)).toEqual([])
  })
})

describe('a function named where a value is', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const none = "'f' is a function, which has no run-time value yet"

  test('is no number to cast or to compare', () => {
    expect(errs(`
      func f() -> i32 => 1
      func a() -> i64 => f as i64
      func b() -> u32 => f as u32
      func c(p: *u8) -> bool => f == p
      func d() -> bool => (f) != f
    `)).toEqual([
      `cannot cast func() -> i32 to i64: ${none}`,
      `cannot cast func() -> i32 to u32: ${none}`,
      `'==' cannot be applied to func() -> i32 and *u8: ${none}`,
      `'!=' cannot be applied to func() -> i32 and func() -> i32: ${none}`,
    ])
  })

  test('while a function value held in a parameter still is one', () => {
    expect(errs(`
      func a(g: (i32) -> i32, h: (i32) -> i32) -> bool => g == h
      func b(g: (i32) -> i32) -> u32 => g as u32
    `)).toEqual([])
  })
})

// #38, #138: a def's name is read as the def wherever it is written, so a
// parameter of the name was written to and never read.
describe('a parameter cannot have a def\'s name', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const param = (name: string) => `'${name}' is already declared: a parameter cannot reuse the name of a def`

  test('in a function, said at the name', () => {
    const src = 'def k = 3\nfunc g(x: u32, k: u32) -> u32 => k'
    const found = checkModule(src).errors
    expect(found.map(e => e.message)).toEqual([param('k')])
    expect(found[0].offset).toBe(src.indexOf('k: u32'))
    expect(errs('def k = 3\nfunc f(x: u32) -> (k: u32) => x')).toEqual([])
    expect(errs('def k = 3\nexport func f(k: u32) -> (k: u32) => k')).toEqual([param('k')])
    expect(errs('func f(k: u32) -> u32 => k\ndef k = 3')).toEqual([param('k')])
    // A typed def, one whose value is an expression
    expect(errs('def k = 3:u8\ndef m = k + 1\nfunc f(k: u32, m: u32) -> u32 => k + m')).toEqual([param('k'), param('m')])
  })

  test('in a generic, once where it is declared, called or not', () => {
    expect(errs('def k = 3\nfunc h(comptime T: type, k: T) -> T => k')).toEqual([param('k')])
    expect(errs('def k = 3\nfunc h(comptime T: type, x: T) -> (k: T) => x\nfunc use() -> u32 => h(u32, 5) + h(u32, 6)')).toEqual([])
    // A comptime value parameter has its own message.
    expect(errs('def n = 3\nfunc h(comptime n: u32, x: u32) -> u32 => x')).toEqual(["comptime parameter 'n' has the name of a def declared in this module"])
    // A comptime function parameter, which the body calls by its name: at
    // the name, once, called or not, its type written out or an alias.
    const pick = 'func pick(comptime less: (u32, u32) -> bool, a: u32, b: u32) -> u32 => if less(a, b) { a } else { b }'
    const lt = 'func lt(a: u32, b: u32) -> bool => a < b'
    const src = `def less = 3\n${lt}\n${pick}\nexport func use() -> u32 => pick(lt, 1, 2) + pick(lt, 3, 4)`
    const found = checkModule(src).errors
    expect(found.map(e => e.message)).toEqual([param('less')])
    expect(found[0].offset).toBe(src.indexOf('less: ('))
    expect(errs(`def less = 3\n${pick}`)).toEqual([param('less')])
    expect(errs('def less = 3\ntype Cmp = (u32, u32) -> bool\nfunc pick(comptime less: Cmp, a: u32) -> u32 => a')).toEqual([param('less')])
  })

  test('in a test, the test\'s defs as well', () => {
    expect(errs('test "t" {\n def z = 4\n func inner(z: u32) -> u32 => z\n assert inner(9) == 9\n}')).toEqual([param('z')])
    // A def a test declares is not the rest of the module's.
    expect(errs('test "t" {\n def z = 4\n assert z == 4\n}\nfunc outer(z: u32) -> u32 => z')).toEqual([])
  })

  test('a data block, a global, a function and an import are names a parameter can hide', () => {
    expect(errs(`
      data s = [1:u8, 2]
      global g: u32 = 1
      func f() -> u32 => 1
      import "env" "log" func log(k: u32)
      def k = 3
      func a(s: []u8, g: u32, f: u32, log: u32) -> u32 => s.len + g + f + log
    `)).toEqual([])
  })
})

// #170: a name clash said nothing of where the first declaration is.
describe('a name declared again says where the first declaration is', () => {
  // With the module's text, as the command line and the editor check it
  const errs = (src: string) => typecheck(parse(src).module!, { source: src }).errors.map(e => e.message)

  test('a let, at the name of the variable, the parameter or the module\'s declaration', () => {
    expect(errs('func f(c: bool) -> u32 {\n  let t: u32 = 0\n  if c {\n    let t: u32 = 1\n  }\n  return t\n}'))
      .toEqual(["'t' is already declared in this scope (first declared at 2:7)"])
    expect(errs('func f(n: u32) -> u32 {\n  let n: u32 = 2\n  return n\n}')).toEqual(["'n' is already declared in this scope (first declared at 1:8)"])
    expect(errs('func f() -> (r: u32) {\n  let r: u32 = 2\n  return 2\n}')).toEqual(["'r' is already declared in this scope (first declared at 1:14): 'r' is a named result; assign it, r = …"])
    // Names of the module: at the name after the keywords
    const module = 'global g: u32 = 1\ndef k = 30\ndata xs = [1:u8]\nexport func helper() -> u32 => 1\nimport "env" "log" func log(x: u32)\n'
    expect(errs(`${module}func f() {\n  let g = 1\n  let k = 2\n  let xs = 3\n  let helper = 4\n  let log = 5\n}`)).toEqual([
      "'g' is already declared in this scope (first declared at 1:8)",
      "'k' is already declared in this scope (first declared at 2:5)",
      "'xs' is already declared in this scope (first declared at 3:6)",
    ])
    // A let that takes its names from fields
    expect(errs('type P = (x: u32, y: u32)\nfunc f(p: P, x: u32) -> u32 {\n  let (x:, y:) = p\n  return y\n}'))
      .toEqual(["'x' is already declared in this scope (first declared at 2:14)"])
    // Imported globals, from the host and from another module, at their
    // local names, as imported functions are
    const imports = 'import "env" (\n  "width" global width: i32\n  "log" func log(x: i32)\n)\nimport "env" "h" global height: i32\nimport "./lib" "total" global total: u32\n'
    expect(errs(`${imports}func f() {\n  let width = 1\n  let log = 2\n  let height = 3\n  let total = 4\n}`)).toEqual([
      "'width' is already declared in this scope (first declared at 2:18)",
      "'height' is already declared in this scope (first declared at 5:25)",
      "'total' is already declared in this scope (first declared at 6:31)",
    ])
  })

  test('a third declaration, and every later one, names the first', () => {
    const src = 'func f(c: bool) -> u32 {\n  let t: u32 = 1\n  if c {\n    let t: u32 = 2\n  } else {\n    let t: u32 = 3\n  }\n  for t in 3 { }\n  return t\n}'
    expect(errs(src)).toEqual([
      "'t' is already declared in this scope (first declared at 2:7)",
      "'t' is already declared in this scope (first declared at 2:7)",
      "'t' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)",
    ])
    // Field lets, and a binding after a refused let, which says what the
    // first is
    expect(errs('type P = (x: i32, y: i32)\nfunc f(p: P) -> i32 {\n  let (x:, y:) = p\n  let x = 1\n  let (y:, x:) = p\n  return x\n}')).toEqual([
      "'x' is already declared in this scope (first declared at 3:8)",
      "'y' is already declared in this scope (first declared at 3:12)",
      "'x' is already declared in this scope (first declared at 3:8)",
    ])
    expect(errs('enum O { S(u32), N }\nfunc g(p: ?*u32, o: O) -> u32 {\n  if let v = p {\n    let v = 3\n    return if let S(v) = o { v } else { 0 }\n  }\n  return 0\n}')).toEqual([
      "'v' is already declared in this scope (first declared at 3:10)",
      "'v' is already declared: an if let binding cannot reuse the name of an if let binding in scope (first declared at 3:10)",
    ])
    // A let that hides a function is the first of its name there
    expect(errs('import "env" "log" func log(x: i32)\nfunc f() {\n  let log = 2\n  for log in 3 { }\n}')).toEqual([
      "'log' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 3:7)",
    ])
  })

  // #575: a parameter could take a function's name, and a let could not
  test('every local can take the name of a function of the module, and none that of a nested function', () => {
    const module = 'func port(x: i32) -> i32 => x\nimport "env" "log" func log(x: i32)\nfunc same(comptime T: int, x: T) -> T => x\ntype P = (port: i32, log: i32)\n'
    for (const body of [
      'let port = port(y) return port',
      'log(y) let log = y return log',
      'let same = y.same() return same',
      'let (port:, log: same) = P(y, 2) return port + same',
      'if y > 0 { let port = y } return port(y)',
      'for port in 3 { } return port(y)',
    ]) expect(errs(`${module}export func f(y: i32) -> i32 { ${body} }`)).toEqual([])
    expect(errs(`${module}export func f(port: i32) -> i32 => port`)).toEqual([])
    // After the let the name is the variable
    expect(errs(`${module}export func f(y: i32) -> i32 { let port = y return port(y) }`)).toEqual(['cannot call non-function type: i32'])
    const nested = (local: string) => errs(`export func f(y: i32) -> i32 {\n  func h() -> i32 => 1\n  func inner() -> i32 {\n    ${local}\n    return y\n  }\n  return h() + inner()\n}`)
    expect(nested('let h = 3')).toEqual(["'h' is already declared in this scope (first declared at 2:8)"])
    expect(nested('for h in 3 { }')).toEqual(["'h' is already declared: a loop variable cannot reuse the name of a nested function in scope (first declared at 2:8)"])
  })

  test('a loop variable and an if let binding', () => {
    expect(errs('func f(n: u32) -> u32 {\n  for n in 3 { }\n  return 0\n}'))
      .toEqual(["'n' is already declared: a loop variable cannot reuse the name of a parameter (first declared at 1:8)"])
    expect(errs('func f() {\n  for i in 3 {\n    for i in 4 { }\n  }\n}'))
      .toEqual(["'i' is already declared: a loop variable cannot reuse the name of a loop variable in scope (first declared at 2:7)"])
    expect(errs('func f(p: ?*u32) -> u32 {\n  if let p = p { return 1 }\n  return 0\n}'))
      .toEqual(["'p' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 1:8)"])
    expect(errs('enum O { S(u32), N }\ndef size = 4\nfunc f(o: O) -> u32 => if let S(size) = o { 1 } else { 0 }'))
      .toEqual(["'size' is already declared: an if let binding cannot reuse the name of a def (first declared at 2:5)"])
  })

  test('a parameter with a def\'s name, declared before or after the function, or in its test', () => {
    expect(errs('def k = 3\nfunc f(k: u32) -> u32 => k')).toEqual(["'k' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)"])
    expect(errs('func f(k: u32) -> u32 => k\n\ndef k = 3')).toEqual(["'k' is already declared: a parameter cannot reuse the name of a def (first declared at 3:5)"])
    expect(errs('test "t" {\n  def z = 4\n  func inner(z: u32) -> u32 => z\n  assert inner(9) == 9\n}'))
      .toEqual(["'z' is already declared: a parameter cannot reuse the name of a def (first declared at 2:7)"])
  })

  test('in a test, and in an instance of a generic, in the generic\'s source', () => {
    expect(errs('global count: u32 = 0\ntest "t" {\n  let count = 7\n}')).toEqual(["'count' is already declared in this scope (first declared at 1:8)"])
    expect(errs('test "t" {\n  func inner() -> u32 => 1\n  let inner = 6\n}')).toEqual(["'inner' is already declared in test \"t\": a nested function's name is its own in the whole test that declares it (first declared at 2:8)"])
    const generic = 'func f(comptime T: type, x: T) -> u32 {\n  let x = 2\n  return 0\n}\nfunc g(comptime n: u32, y: u32) -> u32 {\n  for n in 3 { }\n  return y\n}\n'
    // The generic says it once, where it is declared, whatever its instances
    expect(errs(`${generic}export func use() -> u32 => f(u32, 1) + f(i32, 2) + g(4, 1)`)).toEqual([
      "'x' is already declared in this scope (first declared at 1:26)",
      "'n' is already declared: a loop variable cannot reuse the name of a comptime value parameter (first declared at 5:17)",
    ])
  })

  test('in a generic of a module whose file name another module has too, it is said in that module', () => {
    const [lib, other, main] = [resolve('/p/x/lib.ents'), resolve('/p/y/lib.ents'), resolve('/p/main.ents')]
    const modules = new Map([
      [lib, 'export func each(comptime T: type, xs: []T) -> u32 {\n  let t: u32 = 0\n  for x in xs {\n    let t: u32 = 1\n  }\n  return t\n}\n'],
      [other, 'export func two() -> u32 => 2\n'],
      [main, 'import "./x/lib" "each" func each(comptime T: type, xs: []T) -> u32\nimport "./y/lib" "two" func two() -> u32\nexport func f(xs: []u8) -> u32 => each(xs) + two()\n'],
    ].map(([path, src]) => [path, { module: parse(src).module!, source: src }]))
    // A generic's body is checked where it is declared: its module says it,
    // and the module that calls it has nothing of its own to say.
    const program = typecheckProgram(modules, main)
    expect(program.results.get(lib)!.errors.map((e) => e.message)).toEqual(["'t' is already declared in this scope (first declared at 2:7)"])
    expect(program.results.get(main)!.errors.map((e) => e.message)).toEqual(["each is refused where it is declared (x/lib.ents:4:9): 't' is already declared in this scope (first declared at x/lib.ents:2:7)"])
  })

  test('in a generic another module calls, it is said in the generic\'s module, with its file at the call', () => {
    const [lib, main] = [resolve('/p/lib.ents'), resolve('/p/main.ents')]
    const modules = new Map([
      [lib, 'export func each(comptime T: type, xs: []T) -> u32 {\n  let t: u32 = 0\n  for x in xs {\n    let t: u32 = 1\n  }\n  return t\n}\n'],
      [main, 'import "./lib" "each" func each(comptime T: type, xs: []T) -> u32\nexport func f(xs: []u8) -> u32 => each(xs)\n'],
    ].map(([path, src]) => [path, { module: parse(src).module!, source: src }]))
    const program = typecheckProgram(modules, main)
    expect(program.results.get(lib)!.errors.map((e) => e.message)).toEqual(["'t' is already declared in this scope (first declared at 2:7)"])
    expect(program.results.get(main)!.errors.map((e) => e.message)).toEqual(["each is refused where it is declared (lib.ents:4:9): 't' is already declared in this scope (first declared at lib.ents:2:7)"])
  })

  test('without the module\'s text it is not said', () => {
    expect(checkModule('func f(n: u32) -> u32 {\n  let n: u32 = 2\n  return n\n}').errors.map(e => e.message)).toEqual(["'n' is already declared in this scope"])
  })
})

describe('a let with no type that a value is refused for', () => {
  const errorsOf = (source: string) => typecheck(parse(source).module!, { source }).errors.map((e) => e.message)
  const said = (name: string, type: string, wanted: string, value: string) => `'${name}' is an ${type}, as its let writes no type: write let ${name}: ${wanted} = ${value}`

  test('says the let to write where the value is assigned, given or returned', () => {
    expect(errorsOf('func f(x: f32) -> f32 {\n  let k = 0.5\n  return x * k\n}')).toEqual([`cannot assign f64 to f32: ${said('k', 'f64', 'f32', '0.5')}`])
    expect(errorsOf('func f(x: f32) -> f32 {\n  let k = 0.5\n  let y: f32 = k\n  return x + y\n}')).toEqual([`cannot assign f64 to f32: ${said('k', 'f64', 'f32', '0.5')}`])
    expect(errorsOf('func g(x: u8) -> u8 => x\nfunc f() -> u8 {\n  let n = 2 * 3 + 1\n  return g(n)\n}')).toEqual([`argument 1: cannot assign i32 to u8: ${said('n', 'i32', 'u8', '2 * 3 + 1')}`])
    expect(errorsOf('func f(x: u16, n: u32) -> u16 {\n  let k = 3\n  return (x << n) | k\n}')).toEqual([`cannot assign i32 to u16: ${said('k', 'i32', 'u16', '3')}`])
  })

  test('says it of a variable among other operands', () => {
    expect(errorsOf('func f(x: f32) -> f32 {\n  let k = 0.5\n  return k * 2.0 + x\n}')).toEqual([`cannot assign f64 to f32: ${said('k', 'f64', 'f32', '0.5')}`])
    expect(errorsOf('func f(x: u8) -> u8 {\n  let a = 1\n  let b = 2\n  return x + a * b\n}')).toEqual([`cannot assign i32 to u8: ${said('a', 'i32', 'u8', '1')}`])
  })

  test('says it where the variable meets an operand of another type', () => {
    expect(errorsOf('func f(n: u32) -> u32 {\n  let k = 1\n  return n + k\n}')).toEqual([`mismatched operands for '+': i32 and u32 (${said('k', 'i32', 'u32', '1')})`])
    expect(errorsOf('func f(n: u32#8, m: u64) -> bool {\n  let k = 1\n  return k < n && m > k\n}')).toEqual([
      `mismatched operands for '<': i32 and u32#8 (${said('k', 'i32', 'u32', '1')})`,
      `mismatched operands for '>': i32 and u64 (${said('k', 'i32', 'u64', '1')})`,
    ])
  })

  test('says it in a generic, of the type parameter', () => {
    expect(errorsOf('func half(comptime T: float, x: T) -> T {\n  let k = 0.5\n  return x * k\n}')).toEqual([`'*' cannot be applied to T and f64: ${said('k', 'f64', 'T', '0.5')}`])
  })

  test('says nothing where the let is not what refuses it', () => {
    // the constant is no value of the type wanted
    expect(errorsOf('func f() -> u8 {\n  let k = 300\n  return k\n}')).toEqual(['cannot assign i32 to u8'])
    expect(errorsOf('func f(n: u32) -> u32 {\n  let k = -1\n  return n + k\n}')).toEqual(["mismatched operands for '+': i32 and u32 (write a cast, as in x as T)"])
    // the value refused is of another type than the variable
    expect(errorsOf('func f(x: u8, big: i64) -> u8 {\n  let k = 3\n  return x + k + big\n}')).toEqual(['cannot assign i64 to u8'])
    // the variable was given a value, not a constant, or has a type written
    expect(errorsOf('func f(x: f32) -> f32 {\n  let k = 0.5\n  let t = k * 2.0\n  return x * t\n}')).toEqual(['cannot assign f64 to f32'])
    expect(errorsOf('func f(x: f32) -> f32 {\n  let k: f64 = 0.5\n  return x * k\n}')).toEqual(['cannot assign f64 to f32'])
    // a range or a brand is wanted, which arithmetic with the variable does not give
    expect(errorsOf('func f(x: u8#3) -> u8#3 {\n  let k = 1\n  return x + k\n}')).toEqual(['cannot assign i32 to u8#3'])
    expect(errorsOf('type Id = brand u32\nfunc f() -> Id {\n  let k = 1\n  return k\n}')[0]).not.toContain('its let')
    // the operator is not one of the type parameter's class
    expect(errorsOf('func f(comptime T: float, x: T) -> T {\n  let k = 1.0\n  return x & k\n}')[0]).not.toContain('its let')
    // an integer never becomes a float: that error has its own fix
    expect(errorsOf('func f(x: f32) -> f32 {\n  let k = 2\n  return x * k\n}')).toEqual(['an integer never becomes a float implicitly: write k to f32'])
  })
})

describe('the variables of a for or an if let', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const loop = (name: string, what: string) => `'${name}' is already declared: a loop variable cannot reuse the name of ${what}`
  const ifLet = (name: string, what: string) => `'${name}' is already declared: an if let binding cannot reuse the name of ${what}`

  test('a loop variable cannot have the name of a variable seen where the loop is', () => {
    // Bug 11 of the board-builder port: the loop took the variable over.
    expect(errs('func f() -> u32 {\n let c: u32 = 5\n for c in 3 { }\n return c\n}')).toEqual([loop('c', 'a variable in scope')])
    expect(errs('func f(n: u32) -> u32 {\n let t: u32 = 0\n for n in n { t += 1 }\n return t\n}')).toEqual([loop('n', 'a parameter')])
    expect(errs('func f() -> (n: u32) {\n for n in 3 { }\n return 0\n}')).toEqual([loop('n', 'a variable in scope')])
    expect(errs('func f() {\n for i in 3 {\n for i in 4 { }\n }\n}')).toEqual([loop('i', 'a loop variable in scope')])
    // A let is seen in the blocks inside its own, and not after it.
    expect(errs('func f(c: bool) -> i64 {\n let i: i64 = 5000000000\n if c {\n for i in 3 { }\n }\n return i\n}'))
      .toEqual([loop('i', 'a variable in scope')])
    expect(errs('func f(c: bool) {\n if c {\n let k: u32 = 1\n }\n for k in 3 { }\n}')).toEqual([])
    expect(errs('global g: u32 = 1\nfunc f() {\n for g in 3 { }\n}')).toEqual([loop('g', 'a global')])
    // A def stands for its value wherever it is written: the loop's would never be seen.
    expect(errs('def k = 30\nfunc f() -> u32 {\n let t: u32 = 0\n for k in 3 { t += k }\n return t\n}')).toEqual([loop('k', 'a def')])
    // So does a data block, also in a deferred expression run inside the body.
    expect(errs('data d = [5:u8, 6]\nfunc use(p: *[2]u8) { }\nfunc f(xs: []u8) -> u32 {\n defer use(d)\n for d in xs {\n return 1 when d == 3\n }\n return 0\n}'))
      .toEqual([loop('d', 'a data block')])
  })

  test('both names of a loop are checked, each where it is written', () => {
    const src = 'data xs = [1:u32, 2]\nfunc f() -> u32 {\n let v: u32 = 100\n for i, v in xs { }\n return v\n}'
    const found = checkModule(src).errors
    expect(found.map(e => e.message)).toEqual([loop('v', 'a variable in scope')])
    expect(found[0].offset).toBe(src.indexOf('v in'))
    expect(errs('data xs = [1:u32, 2]\nfunc f(i: u32) {\n for i, v in xs { }\n}')).toEqual([loop('i', 'a parameter')])
    expect(errs('data xs = [1:u32, 2]\nfunc f() {\n for i, i in xs { }\n}')).toEqual([loop('i', 'a loop variable in scope')])
  })

  test('an if let binding cannot have the name of a variable seen where it is', () => {
    expect(errs('func f(p: ?*u32) -> u32 {\n if let p = p {\n return p.*\n }\n return 0\n}')).toEqual([ifLet('p', 'a parameter')])
    // Of the binding's type or another: either was a variable the branch could not see.
    expect(errs('func f(p: ?*u32) -> u32 {\n let q: ?*u32 = none\n if let q = p {\n return q.*\n }\n return 7\n}'))
      .toEqual([ifLet('q', 'a variable in scope')])
    expect(errs('func f(p: ?*u32) -> f64 {\n let q: f64 = 0.5\n if let q = p {\n return q.* to f64\n }\n return q\n}'))
      .toEqual([ifLet('q', 'a variable in scope')])
    expect(errs('data cells = [7:u32, 8]\nfunc f(i: u32) -> u32 {\n if let v = cells[i] {\n if let v = cells[0] {\n return v\n }\n }\n return 0\n}'))
      .toEqual([ifLet('v', 'an if let binding in scope')])
    expect(errs('data cells = [7:u32, 8]\nfunc f() {\n for v in 2 {\n if let v = cells[v] { }\n }\n}'))
      .toEqual([ifLet('v', 'a loop variable in scope')])
    expect(errs('data cells = [7:u32, 8]\nfunc f(i: u32) {\n if let v = cells[i] {\n for v in 2 { }\n }\n}'))
      .toEqual([loop('v', 'an if let binding in scope')])
    // An elif let binds as an if let does.
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n let v: u32 = 9\n if c {\n return 1\n } elif let v = p {\n return 2\n }\n return v\n}'))
      .toEqual([ifLet('v', 'a variable in scope')])
  })

  test('a part of a variant pattern cannot have the name of a variable seen where it is', () => {
    const O = 'enum O { S(u32), N }\n'
    expect(errs(`${O}func f(n: u32, o: O) -> u32 => if let S(n) = o { n } else { 0 }`)).toEqual([ifLet('n', 'a parameter')])
    expect(errs(`${O}func f(o: O) -> u32 {\n let t: u32 = 0\n for n in 3 {\n t += if let S(n) = o { 1 } else { 0 }\n }\n return t\n}`))
      .toEqual([ifLet('n', 'a loop variable in scope')])
  })

  // An argument that decides a type parameter is looked at before it is
  // checked. What the look declares is taken back with it: at the merge of
  // claude/dec-generics, whose looks took back only a let's patterns, an if
  // let or a loop in such an argument had its name taken over without a word.
  test('a binding in an argument that is looked at first is checked as anywhere', () => {
    const calls = 'func id(comptime T: type, x: T) -> T => x\n'
    for (const call of ['id']) {
      expect(errs(`${calls}func f(p: ?*u32, v: u32) -> u32 => ${call}(if let v = p { v.* } else { 0 })`)).toEqual([ifLet('v', 'a parameter')])
      expect(errs(`${calls}func f(c: bool, i: u32) -> u32 => ${call}(if c {\n let t: u32 = 0\n for i in 3 { t += i }\n t\n} else { 0 })`))
        .toEqual([loop('i', 'a parameter')])
      expect(errs(`${calls}enum O { S(u32), N }\nfunc f(o: O, n: u32) -> u32 => ${call}(if let S(n) = o { n } else { 0 })`)).toEqual([ifLet('n', 'a parameter')])
      // And without a clash it is one declaration, however often it is looked at.
      expect(errs(`${calls}func f(p: ?*u32) -> u32 => ${call}(if let v = p { v.* } else { 0 }) + ${call}(if let v = p { v.* } else { 1 })`)).toEqual([])
    }
  })

  test('the names are free again after the body', () => {
    expect(errs(`
      data bytes = [1:u8, 2, 3]
      data wides = [1.5, 2.5]
      data cells = [7:u32, 8]
      func f(p: ?*f64) -> f64 {
        let s: f64 = 0.0
        for i in 3 { s += i to f64 }
        for i in 4 { s += i to f64 }
        for v in bytes { s += v to f64 }
        for v in wides { s += v }
        if let q = cells[1] { s += q to f64 }
        if let q = p { s += q.* }
        let v: f64 = 1.0
        let i: i64 = 5000000000
        let q: u32 = 2
        return s + v
      }
    `)).toEqual([])
    // A function of the module has no value: a binding hides it in its body.
    expect(errs('func b() -> u32 => 1\nfunc f(k: []u8) -> u32 {\n let t: u32 = 0\n for b in k { t += b as u32 }\n return t + b()\n}'))
      .toEqual([])
    // In a test, as in a function.
    expect(errs('test "t" {\n for i in 3 { }\n let i: u32 = 4\n assert i == 4\n}')).toEqual([])
    expect(errs('test "t" {\n let i: u32 = 4\n for i in 3 { }\n}')).toEqual([loop('i', 'a variable in scope')])
  })

  test('a let that takes its names from fields has a name of its own too', () => {
    const P = 'type P = (x: u32, y: u32)\n'
    const taken = (name: string) => `'${name}' is already declared in this scope`
    // In a loop of its name it took over the loop's counter: the loop ran once.
    expect(errs(`${P}func f(p: P) -> u32 {\n let t: u32 = 0\n for x in 3 {\n let (x:, y:) = p\n t += y\n }\n return t\n}`)).toEqual([taken('x')])
    expect(errs(`${P}data cells = [7:u32, 8]\nfunc f(p: P, i: u32) -> u32 {\n if let v = cells[i] {\n let (x: v, y:) = p\n return v + y\n }\n return 0\n}`))
      .toEqual([taken('v')])
    expect(errs(`${P}func f(p: P, x: u32) -> u32 {\n let (x:, y:) = p\n return x + y\n}`)).toEqual([taken('x')])
    expect(errs(`${P}func f(p: P) -> u32 {\n let y: u32 = 1\n let (x:, y:) = p\n return x + y\n}`)).toEqual([taken('y')])
    // Its names are free after a loop of them, and in another function.
    expect(errs(`${P}func f(p: P) -> u32 {\n let t: u32 = 0\n for x in 3 { t += x }\n let (x:, y: k) = p\n return t + x + k\n}\nfunc g(p: P) -> u32 {\n let (x:, y:) = p\n return x\n}`))
      .toEqual([])
    // Checked again as an operand of a builtin, it is the same declaration.
    expect(errs(`${P}func f(p: P, z: i64, c: bool) -> i64 => max(if c {\n let (x:, y:) = p\n 5\n } else { 2 }, z)`)).toEqual([])
  })

  test('a let keeps its rules: in a loop body it is seen to the end of the body', () => {
    expect(errs('func f() -> u32 {\n for i in 3 {\n let last = i\n }\n return last\n}'))
      .toEqual(["unknown identifier 'last': a let is seen to the end of its block only"])
    expect(errs('func f() {\n for i in 3 {\n let x = i\n }\n let x = 2\n}')).toEqual([])
    expect(errs('func f() {\n let x = 2\n for i in 3 {\n let x = i\n }\n}')).toEqual(["'x' is already declared in this scope"])
    expect(errs('func f() {\n for i in 3 {\n let i = 2\n }\n}')).toEqual(["'i' is already declared in this scope"])
    expect(errs('global g: u32 = 1\nfunc f() {\n let g: u32 = 2\n}')).toEqual(["'g' is already declared in this scope"])
    // A let in the first branch of an if let is seen there alone.
    expect(errs('func f(p: ?*u32) -> u32 {\n if let v = p {\n let x: u32 = v.*\n }\n let x: u32 = 2\n return x\n}')).toEqual([])
  })

  test('a binding checked again is the same declaration', () => {
    // A constant operand of a builtin is checked twice, statements and all:
    // the let after the loop is then already there.
    expect(errs('func f(x: i64, c: bool) -> i64 => max(if c {\n for i in 3 { }\n let i = 1\n 5\n } else { 2 }, x)')).toEqual([])
    expect(errs('func f(x: i64, c: bool, p: ?*u32) -> i64 => max(if c {\n if let v = p { }\n let v = 1\n 5\n } else { 2 }, x)')).toEqual([])
    // And a real collision is reported once.
    expect(errs('func f(x: i64, c: bool) -> i64 => max(if c {\n for x in 3 { }\n 5\n } else { 2 }, x)')).toEqual([loop('x', 'a parameter')])
  })
})

// An `elif let` is an `if let` in the place of an `elif`: issue #43, where
// it was accepted and bound nothing.
describe('elif let', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const unproven = (n: number) => `runtime index on *[${n}]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })`
  const cells = 'data cells = [7:u32, 8, 9, 10]\n'

  test('binds its name in its branch, as an if let does', () => {
    expect(errs(`${cells}func f(c: bool, p: ?*u32, i: u32) -> u32 {\n if c {\n return 1\n } elif let v = p {\n return v.*\n } elif let w = cells[i] {\n return w\n }\n return 0\n}`)).toEqual([])
    expect(errs('func f(p: ?[]u8, q: ?*u8) -> u32 {\n if let a = q {\n return 1\n } elif let s = p {\n return s.len\n }\n return 0\n}')).toEqual([])
    expect(errs('func f(s: []mut u8, i: u32, c: bool) {\n if c { } elif let e = &s[i] {\n e.* = 1\n }\n}')).toEqual([])
    expect(errs('func f(s: []u8, a: u32, c: bool) -> u32 {\n if c { } elif let r = s[a..a + 2] {\n return r.len\n }\n return 0\n}')).toEqual([])
  })

  test('is a value with an else, its type settled with the other branches', () => {
    expect(errs(`${cells}func f(c: bool, p: ?*u32, i: u32) -> u32 => if c { 1 } elif let v = p { v.* } elif let w = cells[i] { w } else { 0 }`)).toEqual([])
    expect(errs('func f(c: bool, p: ?*u8, a: i32, b: u32) -> i64 => if c { a as i64 } elif let q = p { q.* } else { b }')).toEqual([])
    expect(errs('func f(c: bool, p: ?*u8) -> u8 => if c { 1 } elif let q = p { q.* } else { 300 }')).toEqual(['cannot assign int(300) to u8'])
    // With no type given, the branches settle on one type together, as an elif's do.
    expect(errs('func f(c: bool, p: ?*u32) -> i64 {\n let r = if c { 1:u8 } elif let v = p { v.* } else { 5000000000:i64 }\n return r\n}')).toEqual([])
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n let r = if c { 1:u8 } elif let v = p { v.* } else { 5000000000:i64 }\n return r\n}')).toEqual(['cannot assign i64 to u32'])
    expect(errs('func f(c: bool, p: ?*u32, xs: []i32) -> u32 {\n let v = if c { xs } elif let q = p { &[1] } else { &[] }\n return v.len\n}')).toEqual([])
    expect(errs('func f(c: bool, p: ?*u64, x: i32) -> u32 {\n let v = if c { 1 } elif let q = p { q.* } else { x }\n return 0\n}'))
      .toEqual(['branches have different types: i32, int(1) and u64 (write a cast, as in x as T)'])
  })

  test('its binding and its lets are seen in its branch only', () => {
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n if c { } elif let v = p { }\n return v.*\n}')[0]).toContain("unknown identifier 'v'")
    expect(errs('func f(c: bool, p: ?*u32) -> u32 => if c { 1 } elif let v = p { 2 } else { v.* }')[0]).toContain("unknown identifier 'v'")
    expect(errs('func f(c: bool, p: ?*u32, d: bool) -> u32 => if c { 1 } elif let v = p { 2 } elif d { v.* } else { 0 }')[0]).toContain("unknown identifier 'v'")
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n if c { } elif let v = p {\n let t = v.*\n }\n return t\n}')[0]).toContain("unknown identifier 't'")
    // So two of them can each bind a name and declare a variable of one name.
    expect(errs('func f(p: ?*u32, q: ?*f64) -> f64 {\n if let v = p {\n let t = v.* to f64\n return t\n } elif let v = q {\n let t = v.*\n return t\n }\n return 0.0\n}')).toEqual([])
    // So is a let in a later plain branch.
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n if c { } elif let v = p { } else {\n let t: u32 = 4\n }\n return t\n}'))
      .toEqual(["unknown identifier 't': a let is seen to the end of its block only"])
  })

  // A nested function's lets are its own: the function around it is not
  // told of them
  test('the lets of a nested function are not told of around it', () => {
    expect(errs('func f() -> u32 {\n func nested() {\n let x: u32 = 0\n }\n let y = x\n return y\n}'))
      .toEqual(["unknown identifier 'x' — did you mean 'f'?"])
  })

  test('takes what an if let takes, with its messages', () => {
    expect(errs('func f(c: bool, n: u32) -> u32 {\n if c { } elif let m = n {\n return m\n }\n return 0\n}')).toEqual(['if let requires an optional expression or bounds-checked index'])
    expect(errs('func f(c: bool, mp: [*]i32, i: u32) {\n if c { } elif let b = mp[i] { }\n}'))
      .toEqual(['if let has nothing to check here: [*]i32 has no length, so its index is never checked — index it directly'])
    // Reported at the elif.
    const src = 'func f(c: bool, n: u32) -> u32 {\n if c { } elif let m = n {\n return m\n }\n return 0\n}'
    expect(checkModule(src).errors[0].offset).toBe(src.indexOf('elif'))
  })

  test('a condition narrows in the branches of a chain with an if let or an elif let in it', () => {
    // Where x >= 4 is false, x < 4: in the elif let's branch and after it.
    expect(errs(`${cells}func f(x: u32, p: ?*u32) -> u32 {\n if x >= 4 {\n return 0\n } elif let v = p {\n return v.* + cells[x]\n } else {\n return cells[x]\n }\n}`)).toEqual([])
    // An elif's own condition holds in its branch, also after an if let.
    expect(errs(`${cells}func f(p: ?*u32, x: u32) -> u32 {\n if let v = p {\n return v.*\n } elif x < 4 {\n return cells[x]\n }\n return 0\n}`)).toEqual([])
    expect(errs(`${cells}func f(p: ?*u32, x: u32) -> u32 => if let v = p { v.* } elif x >= 4 { 0 } else { cells[x] }`)).toEqual([])
    expect(errs(`${cells}func f(x: u32, p: ?*u32) -> u32 => if x >= 9 { 0 } elif let v = p { v.* } elif x < 4 { cells[x] } else { 1 }`)).toEqual([])
    // The value of an if let is no condition: it narrows nothing.
    expect(errs(`${cells}func f(x: u32, p: ?*u32) -> u32 => if x < 9 { 0 } elif let v = p { cells[x] } else { 1 }`)).toEqual([unproven(4)])
  })
})

describe('the export names of tests', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const both = (first: string, second: string, name: string) =>
    `tests "${first}" and "${second}" are both exported as 'test:${name}' in the test build: give each test a name of its own`

  test('two tests of one export name are an error at the second', () => {
    expect(errs('test "same" { assert true }\ntest "same" { assert true }')).toEqual([both('same', 'same', 'same')])
    // Each character that is not a letter, a digit or _ is _ in the name.
    expect(errs('test "a b" { assert true }\ntest "a_b" { assert true }\ntest "a-b" { assert true }')).toEqual([
      both('a b', 'a_b', 'a_b'),
      both('a b', 'a-b', 'a_b'),
    ])
    // A character is a code point: one outside ASCII is one _.
    expect(errs('test "\u{1F600}" { assert true }\ntest "_" { assert true }\ntest "__" { assert true }')).toEqual([both('\u{1F600}', '_', '_')])
    // A group and its tests are joined by __.
    expect(errs('test "a" {\n  test "b" { assert true }\n}\ntest "a__b" { assert true }')).toEqual([both('a > b', 'a__b', 'a__b')])
    expect(errs('test "g" {\n  test "x" { assert true }\n  test "x" { assert true }\n}')).toEqual([both('g > x', 'g > x', 'g__x')])
    // A test that is empty is a test all the same.
    expect(errs('test "todo" {}\ntest "todo" {}')).toEqual([both('todo', 'todo', 'todo')])
  })

  test('a test whose name is empty is an error, in source order with the others', () => {
    const empty = "a test's name is empty: give it one"
    expect(errs('test "" { assert false }\ntest "g" {\n  test "" { assert false }\n}')).toEqual([empty, empty])
    expect(errs('test "a" { assert true }\ntest "a" { assert true }\ntest "" {\n  test "x" { assert true }\n}')).toEqual([both('a', 'a', 'a'), empty])
  })

  test('a group is no export: its name may be that of a test', () => {
    expect(errs('test "g" {\n  test "x" { assert true }\n}\ntest "g" { assert true }\ntest "x" { assert true }')).toEqual([])
    expect(errs('test "g" {\n  test "x" { assert true }\n}\ntest "h" {\n  test "x" { assert true }\n}')).toEqual([])
  })

  test('the module names nothing a test is exported as', () => {
    // A function or an export of the module named test_ and a test's name
    // are no collision: the test build exports the tests as test:...
    expect(errs(`
      func test_xor() -> u32 => 1
      export func test_and() -> u32 => 2
      export "test_or" func g() -> u32 => 3
      export "test" global t: (a: u32, b: u32) = (1, 2)
      test "xor" { assert test_xor() == 1 }
      test "and" { assert test_and() == 2 }
      test "or" { assert g() == 3 }
      test "a" { assert t.a == 1 }
    `)).toEqual([])
    const refused = (name: string) => `export name '${name}' begins with 'test:', which the test build gives its tests: give it another name`
    expect(errs(`
      export "test:xor" func f() -> u32 => 1
      export "test:" global g: u32 = 0
      export "test:mem" memory 1
      export "test:id" func id(comptime T: type, x: T) -> T => x
    `)).toEqual([refused('test:xor'), refused('test:'), refused('test:mem'), refused('test:id')])
    // Without its tests the module is checked as the program is compiled:
    // still no export takes a name of the tests.
    const parsed = parse('export "test:xor" func f() -> u32 => 1\ntest "same" {}\ntest "same" {}').module
    expect(parsed && typecheck(parsed, { includeTests: false }).errors.map(e => e.message)).toEqual([refused('test:xor')])
  })
})

describe('the names a test declares', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const plain = (src: string) => errs(src).map((m) => m.replace(/ \(first.*$/, ''))

  // A test's functions and imports take names new where they stand, as
  // nested functions do: no two of a test share a name.
  test('a test gives a name to one function or import', () => {
    expect(plain('test "a" {\n  func h(x: u32) -> u32 => x\n  func h(x: u64) -> u64 => x + 1\n  assert h(1:u64) == 2\n}'))
      .toEqual(["'h' is already declared: a function declared in a test cannot reuse the name of a nested function in scope"])
    expect(plain(`
      test "a" {
        import "env" "f" func f() -> u32
        func f() -> u32 => 1
        import "env" "g" global g: u32
        import "env" "h" global g: u32
        import "env" "k" func k() -> u32
        import "env" "k" func k() -> u32
        assert true
      }
    `)).toEqual([
      "'f' is already declared: a function declared in a test cannot reuse the name of an import",
      "'g' is already declared: an import in a test cannot reuse the name of an import",
      "'k' is already declared: an import in a test cannot reuse the name of an import",
    ])
  })

  test('a test nested in another takes no name the other declares, and two tests each take a name', () => {
    expect(plain(`
      test "a" {
        func f() -> u32 => 1
        import "env" "g" func g() -> u32
        test "x" {
          func f() -> u32 => 2
          import "env" "g" func g() -> u32
          assert f() == 2
        }
      }
    `)).toEqual([
      "'f' is already declared: a function declared in a test cannot reuse the name of a nested function in scope",
      "'g' is already declared: an import in a test cannot reuse the name of an import",
    ])
    expect(errs(`
      test "a" {
        func f() -> u32 => 1
        import "env" "g" func g() -> u32
        assert f() == 1
      }
      test "b" {
        import "env" "f" func f() -> u32
        func g() -> u32 => 2
        assert g() == 2
      }
    `)).toEqual([])
  })
})

// A refused value (a refused operator, a builtin given the wrong kind of
// operand, a type's name where a value is wanted, a value of a type that did
// not resolve) is one error: where it is used, nothing more is said, and an
// error that does not depend on it is still said.
describe('a refused value says nothing more where it is used', () => {
  const errs = (source: string) => checkModule(source).errors.map(e => e.message)
  // Each line below is wrong whatever the refused value or the type that did
  // not resolve is, or right whatever it is
  const placed = (source: string) => checkModule(source).errors.map((e) => {
    const before = source.slice(0, e.offset).split('\n')
    return `${before.length}:${before[before.length - 1].length + 1} ${e.message}`
  })
  test('a value refused for the type written on it, or that it is cast to, is no constant either', () => {
    const color = 'enum Color { Red, Grey(v: u8) }\n'
    expect(errs(`${color}def j = Red:u32\nfunc f() -> u32 => j`)).toEqual(['cannot assign Color to u32'])
    expect(errs(`${color}def j = (Grey(3):u32) + 1`)).toEqual(['cannot assign Color to u32'])
    expect(errs(`${color}def j = Red as u32`)).toEqual(['cannot cast Color to u32: an enum is no number; take it apart with if let'])
    expect(errs(`${color}func f() -> u32 {\n  let x = [0:u8; Red:u32]\n  return 1\n}`)).toEqual(['cannot assign Color to u32'])
    expect(errs(`${color}func g(comptime n: u32) -> u32 => n\nfunc f() -> u32 => g(Red:u32)`)).toEqual(['cannot assign Color to u32'])
    // What is read when the program runs is no constant whatever its type
    expect(errs('global g: u64 = 1\ndef j = g:u32')).toEqual(['cannot assign u64 to u32', 'def value must be a compile-time constant'])
  })

  test('the .len of an array whose type did not resolve is a constant all the same, refused', () => {
    expect(placed('def k = -true\nglobal xs: [k]u8 = [0; 4]\nglobal ys: Nope = 0\ndef m = xs.len\nglobal g: u32 = ys.len\ndata d = [xs.len, 1:u32]\nexport func f(p: *[k]u8, q: *Nope, s: []Nope, n: u32) -> u32 {\n  let a = [0:u8; p.len]\n  let b = [0:u8; q.len]\n  let c = [0:u8; s.len]\n  let e = [0:u8; p.len + n]\n  return m + g\n}')).toEqual([
      "1:9 '-' needs a number, not bool",
      "3:12 unknown type 'Nope'",
      "7:30 unknown type 'Nope'",
      "7:41 unknown type 'Nope'",
      '10:18 repeat count must be a compile-time integer',
      '11:18 repeat count must be a compile-time integer',
    ])
  })
  test('an if is no constant, whatever its branches hold', () => {
    expect(placed('func idf(comptime n: u32) -> u32 => n\ndef k1 = if true { -true } else { 1 }\nexport func f() -> u32 {\n  let a = [0:u8; if false { -true } elif true { 2 } else { 1 }]\n  return idf(if true { -true } else { 1 })\n}')).toEqual([
      "2:20 '-' needs a number, not bool",
      '2:1 def value must be a compile-time constant',
      "4:29 '-' needs a number, not bool",
      '4:18 repeat count must be a compile-time integer',
      "5:24 '-' needs a number, not bool",
      "5:14 argument 1 of 'idf' must be a compile-time constant: n is a comptime value parameter",
    ])
  })
  test('a tuple that holds a refused value still meets the other branches in its other parts', () => {
    expect(placed('func f(c: bool, a: u32) -> u32 {\n  let t1 = if c { (-true, 1) } else { (a, 2, 3) }\n  let t2 = if c { (x: -true, y: 1) } else { (x: a, z: 2) }\n  let t3 = if c { (-true, 1) } else { (a, true) }\n  let t4 = if c { (-true, 1) } else { (a, 2) }\n  return t4.0\n}').map((e) => e.replace(/: give the value.*/, ''))).toEqual([
      "2:20 '-' needs a number, not bool",
      '2:19 branches have different types: (i32, int(1)) and (u32, int(2), int(3))',
      "3:23 '-' needs a number, not bool",
      '3:19 branches have different types: (x: i32, y: int(1)) and (x: u32, z: int(2))',
      "4:20 '-' needs a number, not bool",
      '4:19 branches have different types: (i32, int(1)) and (u32, bool)',
      "5:20 '-' needs a number, not bool",
    ])
  })
  test('constants next to a refused value keep their kind: a tuple is no number', () => {
    expect(placed('func f(c: bool, a: u32) -> u32 {\n  let x = if c { -true } else { (1, 2) }\n  let y: u32 = x\n  let z: (u8, u8) = x\n  let xs = [-true, 1]\n  let s = xs[a]\n  return 0\n}')).toEqual([
      "2:18 '-' needs a number, not bool",
      '3:16 cannot assign (i32, i32) to u32',
      "5:13 '-' needs a number, not bool",
      '6:14 dynamic index on value type [2]i32 — use a pointer or slice for dynamic access',
    ])
  })
  test('what holds a type that did not resolve fits where the rest of it does', () => {
    expect(placed('func takes(x: []u8) -> u32 => x.len\nexport func f(t: *[4]Nope, r: *mut [4]u8, p: *Nope, q: *u8) -> u32 {\n  r[0..2] = t[0..2]\n  let a: []u8 = t[0..2]\n  let x = [(p, 1), (q, 2)]\n  let b = t[5]\n  return takes(t[1..3])\n}')).toEqual([
      "2:22 unknown type 'Nope'",
      "2:47 unknown type 'Nope'",
      '6:13 index 5 out of bounds for *[4]Nope',
    ])
  })
  test('a cast of what holds a type that did not resolve is checked as the cast of what it is', () => {
    expect(placed('export func f(p: *[4]Nope, s: []Nope, a: [4]Nope, r: *Nope) -> u32 {\n  let c1 = s as *u8\n  let c2 = p as []u8\n  let c3 = a as [4]u32\n  let c4 = r as *u8\n  let c5 = p as *[4]u8\n  return 0\n}')).toEqual([
      "1:22 unknown type 'Nope'",
      "1:33 unknown type 'Nope'",
      "1:45 unknown type 'Nope'",
      "1:55 unknown type 'Nope'",
      '2:12 cannot cast []Nope to *u8',
    ])
  })
  test('data of a type that did not resolve is checked in what does not depend on it', () => {
    expect(placed('data d1: *[4]Nope = [1, 2]\ndata d2: *mut [4]Nope = [1, 2, 3, 4]\ndata d3: []Nope = (1, 2)\ndef k = -true\ndata d4: []mut [k]u8 = [[1, 2]]')).toEqual([
      "1:14 unknown type 'Nope'",
      '1:21 cannot assign 2 elements to *[4]Nope',
      "2:18 unknown type 'Nope'",
      '2:25 a literal is constant: write `mut [1, 2, 3, 4]` for a *mut [4]Nope',
      "3:12 unknown type 'Nope'",
      '3:1 data value must be a literal to lay out: a (ptr, len) pair is a slice already',
      "4:9 '-' needs a number, not bool",
      '5:24 a literal is constant: write `mut [[1, 2]]` for a []mut i32',
    ])
  })
  test('a run-time value given for a comptime parameter is that one error', () => {
    expect(placed('data d = [1:u32, 2]\nfunc idf(comptime n: u32) -> u32 => n\nexport func f1(i: u32) -> u32 => idf(d[i])\nexport func f2(s: []u32, b: bool) -> u32 => idf(s[0]) + idf(-b)')).toEqual([
      "3:38 argument 1 of 'idf' must be a compile-time constant: n is a comptime value parameter",
      "4:49 argument 1 of 'idf' must be a compile-time constant: n is a comptime value parameter",
      "4:61 '-' needs a number, not bool",
      "4:61 argument 1 of 'idf' must be a compile-time constant: n is a comptime value parameter",
    ])
  })
  test('a variant of an enum left out is refused where a constant is wanted too', () => {
    expect(placed('enum Q { A }\nenum Q { B }\nfunc idf(comptime n: u32) -> u32 => n\nfunc Buf(comptime n: u32) -> type => (items: [n]u8)\nglobal g: [B]u8 = [0; 4]\ndata dd: *[B]u8 = [1, 2]\nexport func f1() -> u32 => idf(B)\nexport func f2(r: Buf(B), p: *[B]u8) -> u32 => 0')).toEqual([
      "2:6 'Q' is already declared",
    ])
  })
  test('data given a refused value is declared, refused', () => {
    expect(placed('data dk = -true\nexport func f() -> u32 {\n  let m = dk\n  return 0\n}')).toEqual(["1:11 '-' needs a number, not bool"])
  })
  test('data of a type written, given a refused value, is of that type all the same', () => {
    expect(placed('data dk: *u32 = -true\ndata dp: *[2]u8 = -true\nexport func h() -> bool => dk\nexport func i() -> *[2]u8 => dp')).toEqual([
      "1:17 '-' needs a number, not bool",
      "2:19 '-' needs a number, not bool",
      '3:28 cannot assign *u32 to bool',
    ])
  })
  test('a run-time value for a comptime parameter says what is wrong with its code', () => {
    expect(placed('type P = (x: u32, y: u32)\nfunc ct(comptime n: u32) -> u32 => n\nfunc two(a: u32) -> u32 => a\nexport func f(s: P, b: bool, i: u32, t: []u32, p: *u32) -> u32 {\n  let a = ct(s < s) + ct(!i) + ct(t.nofield) + ct(two(1, 2)) + ct(p[3]) + ct(t[i])\n  return 0\n}')).toEqual([
      "5:14 '<' cannot be applied to P and P",
      "5:14 argument 1 of 'ct' must be a compile-time constant: n is a comptime value parameter",
      "5:27 operand of '!' must be bool, not u32",
      "5:26 argument 1 of 'ct' must be a compile-time constant: n is a comptime value parameter",
      "5:35 no field 'nofield' on type []u32",
      "5:35 argument 1 of 'ct' must be a compile-time constant: n is a comptime value parameter",
      "5:51 'two' expected 1 argument, got 2",
      "5:51 argument 1 of 'ct' must be a compile-time constant: n is a comptime value parameter",
      "5:69 cannot index *u32 past its one element: read it with .*, or index a [*]u32",
      "5:67 argument 1 of 'ct' must be a compile-time constant: n is a comptime value parameter",
      "5:78 argument 1 of 'ct' must be a compile-time constant: n is a comptime value parameter",
    ])
  })
  test('a variant of an enum left out leaves what else is wrong where a constant is wanted', () => {
    expect(placed('enum Q { A }\nenum Q { B }\nfunc idf(comptime n: u32) -> u32 => n\nglobal g2: [B + nofunc()]u8 = [0; 4]\nglobal g3: [B + -true]u8 = [0; 4]\nglobal g4: [B + 1]u8 = [0; 4]\nexport func f(x: u32) -> u32 => idf(B + x) + idf(-true + B) + idf(B + zz) + idf(B * 2)')).toEqual([
      "2:6 'Q' is already declared",
      "4:17 unknown identifier 'nofunc'",
      '5:13 array length must be a compile-time constant',
      "7:37 argument 1 of 'idf' must be a compile-time constant: n is a comptime value parameter",
      "7:50 '-' needs a number, not bool",
      "7:71 unknown identifier 'zz' — did you mean 'x'?",
    ])
  })
  test('a read of an element whose type did not resolve may be optional, and is refused', () => {
    expect(placed('export func f(t: *[4]*u8, u: *[4]Nope, w: *mut [4]Nope, n: u32) -> u32 {\n  let a = t[n]\n  let b = u[n]\n  let c = u[5]\n  w[n] = 5\n  return 0\n}')).toEqual([
      "1:34 unknown type 'Nope'",
      "1:51 unknown type 'Nope'",
      "2:13 runtime index on *[4]*u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
      '4:13 index 5 out of bounds for *[4]Nope',
      '5:5 writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])',
    ])
  })
  test('an element that is a pointer or a slice to a type that did not resolve is checked by if let, whatever that type is', () => {
    expect(placed('func take(x: u32) {}\nfunc f(xs: *[4]*[2]Nope, ys: *[4][]Nope, i: u32) {\n  if let p = xs[i] { p[0] = p[1] }\n  if xs[i] { return }\n  if let s = ys[i] { take(s) }\n}')).toEqual([
      "2:20 unknown type 'Nope'",
      "2:36 unknown type 'Nope'",
      '3:22 cannot write through const pointer — use *mut for mutable access',
      '4:6 condition must be bool, not *[2]i32',
      '5:27 argument 1: cannot assign []i32 to u32',
    ])
  })
  test('a variant of an enum left out is a constant to what is around it in a comptime argument', () => {
    expect(placed('enum Q { A }\nenum Q { B }\nfunc idf(comptime n: u32) -> u32 => n\nfunc two() -> u32 => 2\nfunc Buf(comptime n: u32) -> type => (items: [n]u8)\nglobal g: [B / 0]u8 = [0; 4]\nexport func f(r: Buf(B + two())) -> u32 => idf(B + two()) + idf(B % 0) + idf(B + true)')).toEqual([
      "2:6 'Q' is already declared",
      '6:12 array length divides by zero',
      "7:22 argument 1 of 'Buf' must be a compile-time constant: n is a comptime value parameter",
      "7:48 argument 1 of 'idf' must be a compile-time constant: n is a comptime value parameter",
      "7:65 argument 1 of 'idf' divides by zero",
      "7:78 '+' cannot be applied to bool: cast it to an integer first",
    ])
  })
  test('a def of a float type is that float where an integer is wanted', () => {
    expect(placed('func idf(comptime n: u32) -> u32 => n\ndef m = 1.0e308 * 2.0\ndef nn = 0.5:f32\nglobal g1: [m]u8 = [0; 4]\nglobal g2: [nn]u8 = [0; 4]\nexport func f(x: u32#(m)) -> u32 => idf(m)')).toEqual([
      '4:13 array length must be an integer: it is float(Infinity)',
      '5:13 array length must be an integer: it is float(0.5)',
      '6:23 range bound must be an integer: it is float(Infinity)',
      '6:41 argument 1: cannot assign float(Infinity) to u32',
    ])
  })
  test('next to other values: elements and branches', () => {
    expect(errs('type P = (x: u32, y: u32)\nfunc a(b: bool, s: P, x: f32) -> u32 {\n  let t = [-b, true]\n  let u = [s & 1, s]\n  let v = [~x, true]\n  let w = if b { -b } else { P(1, 2) }\n  return 0\n}')).toEqual([
      "'-' needs a number, not bool",
      "'&' cannot be applied to P and int(1)",
      "'~' needs an integer, not f32",
      "'-' needs a number, not bool",
    ])
  })
  test('cast, given to a builtin, ranged', () => {
    expect(errs('type P = (x: u32, y: u32)\ndata buf = mut [0:u8; 8]\nfunc a(b: bool) -> bool => (-b) as bool\nfunc c(b: bool) -> P => (-b) as P\nfunc e(b: bool) { buf[..] = -b }\nfunc f(b: bool) -> u32 {\n  let q = (-b)[0..1]\n  return 0\n}')).toEqual(Array(4).fill("'-' needs a number, not bool"))
  })
  test('in a constant: data, a global, a def and its uses', () => {
    expect(errs('type Point = (x: f32, y: f32)\ndata d: *[2]u32 = [-true, 1]\ndata e = [-true, 1:u32]\ndata f = [Point, 1:u32]\nglobal g: u32 = -true\nglobal h: u32 = u32\ndef k = -true\ndef unit = Point\ndef n = Point\ndef t = u32\nfunc u() -> u32 => k + unit + 1\nfunc v() -> [n]u8 => [0; n]\nfunc w() -> u32 => t')).toEqual([
      "'-' needs a number, not bool",
      "'-' needs a number, not bool",
      "'Point' is a type; a type can only be passed for a comptime parameter",
      "'-' needs a number, not bool",
      "'u32' is a type; a type can only be passed for a comptime parameter",
      "'-' needs a number, not bool",
      "'Point' is a type; a type can only be passed for a comptime parameter",
      "'Point' is a type; a type can only be passed for a comptime parameter",
      "'u32' is a type; a type can only be passed for a comptime parameter",
    ])
  })
  test('an arithmetic operator refused on a bool or a float; a comparison is a bool', () => {
    expect(errs('func a(b: bool) -> u32 => b + 1\nfunc c(f: f32) -> u32 => f & 1\nfunc d(b: bool) -> u32 {\n  let x = b << 1\n  return x\n}\nfunc e(b: bool) -> u32 => b < true')).toEqual([
      "'+' cannot be applied to bool: cast it to an integer first",
      "'&' needs integer operands, not f32",
      "'<<' cannot be applied to bool: cast it to an integer first",
      "'<' cannot be applied to bool: cast it to an integer first",
      'cannot assign bool to u32',
    ])
  })
  test('the other operand of && and || is checked as ever', () => {
    expect(errs('func a(b: bool) -> bool => -b && 5\nfunc c(b: bool) -> bool => 7 || -b\nfunc e(z: Nope) -> bool => z && 5')).toEqual([
      "unknown type 'Nope'",
      "'-' needs a number, not bool",
      "operand of '&&' must be bool, not int(5)",
      "'-' needs a number, not bool",
      "operand of '||' must be bool, not int(7)",
      "operand of '&&' must be bool, not int(5)",
    ])
  })
  test('a type pun on a pointer to a type that did not resolve is still the pointer', () => {
    expect(errs('func f(p: *mut S) {\n  p.u32 = 1\n}')).toEqual([
      "unknown type 'S'",
      'cannot assign to .u32: it is the memory seen as [*]mut u32, not the u32 at its start — write .u32[0] = value to store one',
    ])
  })
  test('next to constants alone, a refused value is the whole: no type is guessed from them', () => {
    expect(errs('type Point = (x: i32, y: i32)\nfunc f(a: u32, c: bool) -> u32 {\n  let xs = [-true, 1]\n  let p: u8 = xs[0]\n  let ys = [Point, 1]\n  let q: u8 = ys[0]\n  let x = if c { -true } else { 1 }\n  let r: u8 = x\n  let y = if a == 0 { min(true, 1) } else { 1 }\n  let s: u8 = y\n  return xs[1] + x + a\n}')).toEqual([
      "'-' needs a number, not bool",
      "'Point' is a type; a type can only be passed for a comptime parameter",
      "'-' needs a number, not bool",
      'min requires a numeric type, got bool',
    ])
  })
  test('a tuple or an array holding a refused value is never the odd one, and the others still meet', () => {
    const source = 'func f(a: u32, b: i64, c: bool, d: bool) -> u32 {\n  let t = if c { (-true, 1) } elif d { (a, 2) } else { (b, 3) }\n  let v = if c { (a, 2) } else { (-true, 1) }\n  let xs = [(-true, 1), (a, 2), (b, 3)]\n  let ys = [(Nope, 1), (a, 2), (b, 3)]\n  let zs = [[-true, 1], [a, 2], [b, 3]]\n  let ws = [(x: Nope, y: a), (x: a, y: a), (x: b, y: a)]\n  return 0\n}'
    const at = (offset: number) => { const before = source.slice(0, offset).split('\n'); return `${before.length}:${before[before.length - 1].length + 1}` }
    expect(checkModule(source).errors.map((e) => `${at(e.offset)} ${e.message}`)).toEqual([
      "2:19 '-' needs a number, not bool",
      "3:35 '-' needs a number, not bool",
      "4:14 '-' needs a number, not bool",
      "5:14 unknown identifier 'Nope'",
      "6:14 '-' needs a number, not bool",
      "7:17 unknown identifier 'Nope'",
    ])
  })
  test('a pointer to a type that did not resolve is checked as a pointer all the same', () => {
    expect(errs('type Point = (x: i32, y: i32)\nfunc g() -> u32 => 1\nfunc f(p: *[4]Nope, q: [*]Nope, s: []Nope, m: *mut [4]u8, r: *Nope) {\n  p[..] = m\n  q[..4] = m\n  let a = p[5..9]\n  let b = q[1..]\n  let c = p as Point\n  let d = s as u32\n  let e = g as *Nope\n  let h = p as *u8\n  let i = r[0..2]\n  r[..] = m\n}')).toEqual([
      "unknown type 'Nope'",
      "unknown type 'Nope'",
      "unknown type 'Nope'",
      "unknown type 'Nope'",
      'cannot write through a const range — use *mut or []mut for mutable access',
      'cannot write through a const range — use *mut or []mut for mutable access',
      'range 5..9 is out of bounds for *[4]Nope',
      'a range on a many-pointer needs an end: it has no length',
      'cannot cast *[4]Nope to Point',
      'cannot cast []Nope to u32',
      "unknown type 'Nope'",
      "cannot cast func() -> u32 to *Nope: 'g' is a function, which has no run-time value yet",
    ])
  })
  test('a value read when the program runs is no constant, whether or not its type resolved', () => {
    expect(errs('global h: Nope = 1\nglobal k: u32 = 2\nglobal g: u32 = h\ndata d = [h, 1]\ndef j = h\nglobal g2: u32 = (-true) + k\nfunc f(n: Nope) -> u32 {\n  let m = -true\n  let a = [0; n]\n  let b = [0; m]\n  return 0\n}')).toEqual([
      "unknown type 'Nope'",
      'global initializer must be a compile-time constant',
      "data 'd' is laid out at compile time: its values must be constants",
      'def value must be a compile-time constant',
      "'-' needs a number, not bool",
      'global initializer must be a compile-time constant',
      "unknown type 'Nope'",
      "'-' needs a number, not bool",
      'repeat count must be a compile-time integer',
      'repeat count must be a compile-time integer',
    ])
  })
  test('data whose declared type did not resolve is declared, and its uses say nothing more', () => {
    expect(errs('type Point = (x: i32)\ndef k = Point\ndef m = -true\ndata d3: *[k]u8 = mut [0; 4]\ndata d4: *[m]u8 = [0; 4]\nglobal h: [m]u8 = [0; 4]\nexport func f() -> u8 => d3[0] + d4[1] + h[0]')).toEqual([
      "'Point' is a type; a type can only be passed for a comptime parameter",
      "'-' needs a number, not bool",
    ])
    // Its values are constants or not whatever its type is
    expect(errs('global g: u32 = 1\ndata d: *[2]Nope = [g, 1]\nexport func f() -> u32 => 0')).toEqual([
      "unknown type 'Nope'",
      "data 'd' is laid out at compile time: its values must be constants",
    ])
  })
  test('a refused value given for a comptime value parameter says nothing more', () => {
    expect(errs('type Point = (x: i32, y: i32)\ndef bad = Point\ndef worse = -true\nfunc id(comptime n: u32) -> u32 => n\nfunc Buf(comptime n: u32) -> type => (items: [n]u8)\nfunc f(r: Buf(bad), s: Buf(worse), t: Buf(-true), x: u32) -> u32 {\n  return id(-true) + id(true + 1) + id(bad) + id(worse) + id(x)\n}')).toEqual([
      "'Point' is a type; a type can only be passed for a comptime parameter",
      "'-' needs a number, not bool",
      "'-' needs a number, not bool",
      "'-' needs a number, not bool",
      "'+' cannot be applied to bool: cast it to an integer first",
      "argument 1 of 'id' must be a compile-time constant: n is a comptime value parameter",
    ])
  })
})

describe('narrowing lasts up to the first assignment (#195, #196)', () => {
  const errs = (src: string) => checkModule(`data buf = mut [0:u8; 12]\n${src}`).errors.map(e => e.message)
  const unproven = "runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"

  test('a branch keeps a let range up to its first write, in inferred and checked blocks', () => {
    expect(errs('func f(x: u32, p: bool) -> u8 => if p { let i = x & 3\n buf[i] } else { 0 }')).toEqual([])
    expect(errs('func f(x: u32, p: bool) -> bool => if p { let i = x & 3\n buf[i] == 1 } else { false }')).toEqual([])
    expect(errs('func f(x: u32, p: bool) -> u8 => if p { let i = x & 3\n i = buf[i]\n buf[i] } else { 0 }')).toEqual([`${unproven}: assigning 'i' ends its initial range, u32#4: a let with that range in its type keeps it, and is assigned only values in it`])
    expect(errs('func f(x: u32, p: bool) -> u8 => if p { return 0 when x >= 12\n buf[x] } else { 0 }')).toEqual([])
  })

  test('an assignment in a loop ends the initial range at the loop entry', () => {
    const source = `func dir(x: u32) -> u32#6 => x % 6
func go(d: u32#6) {}
func f(a: *[6]u32, d0: u32) {
  let d = dir(d0)
  go(d)
  loop {
    let x = a[d]
    go(d)
    d = dir(x)
  }
}`
    const hint = ": assigning 'd' ends its initial range: write let d: u32#6 = ... to keep it"
    // Where the type wouldn't fit what is assigned, none is written out (#574)
    const rule = ": assigning 'd' ends its initial range, u32#6: a let with that range in its type keeps it, and is assigned only values in it"
    expect(errs(source)).toEqual([
      `runtime index on *[6]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })${hint}`,
      `argument 1: cannot assign u32 to u32#6${hint}`,
    ])
    expect(errs(source.replace('let d =', 'let d: u32#6 ='))).toEqual([])
    const step = source.replace('d = dir(x)', 'd = (d + 1) % 6')
    expect(errs(step)).toEqual(errs(source))
    expect(errs(step.replace('let d =', 'let d: u32#6 ='))).toEqual([])
    for (const write of ['d = d + 1', 'd = dir(x)\n d = x', 'd += 1', '(d, _) = (x, x)']) {
      expect(errs(source.replace('d = dir(x)', write))).toEqual([
        `runtime index on *[6]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })${rule}`,
        `argument 1: cannot assign u32 to u32#6${rule}`,
      ])
    }
    expect(errs('func f(x: u32) -> u32#3 { let i = x % 6\n i = x\n return i }')).toEqual(['cannot assign u32 to u32#3'])
  })

  test('a write that widens a range rules out the annotation even before the next read', () => {
    const source = `func dir(x: u32) -> u32#6 => x % 6
func f(x: u32) -> u32#6 {
  let d = dir(x)
  d = d + 1
  return d
}`
    expect(errs(source)).toEqual(["cannot assign u32 to u32#6: assigning 'd' ends its initial range, u32#6: a let with that range in its type keeps it, and is assigned only values in it"])
    expect(errs(source.replace('let d =', 'let d: u32#6 ='))).toEqual(['cannot assign u32#7 to u32#6'])
  })

  test('many ranged lets share one block', () => {
    const lets = Array.from({ length: 5000 }, (_, i) => `let y${i} = x & 3`).join('\n')
    expect(errs(`func f(x: u32) -> u8 {\n${lets}\nreturn buf[y0] + buf[y4999]\n}`)).toEqual([])
    // (a long source: a slow runner needs more than the default 5 s, #607)
  }, 30_000)

  test('an assignment reads a narrowed variable, and ends the narrowing', () => {
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  x = buf[x]\n  return buf[x]\n}')).toEqual([unproven + ". 'x' and '12' were compared, but 'x' is assigned: compare them again before this index"])
    expect(errs('func f(x: u32) {\n  return when x >= 12\n  x += buf[x]\n}')).toEqual([])
  })

  test('a nested function narrows only where nothing after the comparison assigns', () => {
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  func get() -> u8 => buf[x]\n  return get()\n}')).toEqual([])
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  func get() -> u8 => buf[x]\n  x = 40\n  return get()\n}')).toEqual([unproven])
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  func bump() { x = 40 }\n  bump()\n  return buf[x]\n}')).toEqual([unproven + ". 'x' and '12' were compared, but 'x' is assigned: compare them again before this index"])
  })

  test('a bound between nested declarations lasts up to the first remaining declaration if any writes', () => {
    expect(errs(`func f(x: u32) -> u8 {
  func earlier() {}
  return 0 when x >= 12
  let a = buf[x]
  func read() -> u8 => buf[x]
  let b = buf[x]
  func bump() { x = 40 }
  return a + b + read()
}`)).toEqual([unproven, unproven + ". 'x' and '12' were compared, but 'x' is assigned: compare them again before this index"])
  })

  test('after an if, what holds in every branch that ends', () => {
    expect(errs('func f(x: u32, c: bool) -> u8 {\n  if c { return 0 } elif x < 12 { } else { return 0 }\n  return buf[x]\n}')).toEqual([])
    expect(errs('func f(x: u32) -> u8 {\n  if x < 4 { } elif x < 20 { } else { return 0 }\n  return buf[x]\n}')).toEqual(['index type u32#20 may exceed *mut [12]u8 bounds (max index 19 >= 12) — narrow the index range to fit, or use \'??\''])
    expect(errs('func f(x: u32, p: ?*u8) -> u8 {\n  if let b = p { } elif x < 12 { } else { return 0 }\n  return buf[x]\n}')).toEqual([unproven])
  })

  test('a comparison with a number narrows a variable', () => {
    expect(errs('func f(x: u32) -> u8 => if x == 11 { buf[x] } else { 0 }')).toEqual([])
    expect(errs('func f(x: u32) -> u8 => if x == 12 { buf[x] } else { 0 }')).toEqual(['index type u32#13 may exceed *mut [12]u8 bounds (max index 12 >= 12) — narrow the index range to fit, or use \'??\''])
  })

  test('the constant on either side (#120)', () => {
    expect(errs('def n = 12:u32\nfunc f(x: u32) -> u8 {\n  if n > x { return buf[x] }\n  if 3 == x { return buf[x] }\n  if 3 != x { return 0 }\n  return buf[x]\n}')).toEqual([])
  })
})

describe('loop variables (#232, #230, #231, #105)', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const readOnly = (name: string) => `cannot assign to '${name}': a loop variable is read-only: copy it into a let to change it`

  test('a loop variable is read-only, also in a nested function', () => {
    expect(errs('func f() {\n  for i in 4 { i = 2 }\n}')).toEqual([readOnly('i')])
    expect(errs('func f() {\n  for i in 4 {\n    func g() { i += 1 }\n    g()\n  }\n}')).toEqual([readOnly('i')])
    expect(errs('type P = (x: i32, y: i32)\nfunc f(ps: []P) {\n  for p in ps { p.x = 1 }\n}')).toEqual([readOnly('p')])
  })

  test('the index of a loop over a *[N]T is a u32#N; over a slice, a u32', () => {
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(xs: *[3]u8) -> u8 {\n  let t: u8 = 0\n  for i, x in xs { t += ys[i] }\n  return t\n}')).toEqual([])
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(xs: []u8) -> u8 {\n  let t: u8 = 0\n  for i, x in xs { t += ys[i] }\n  return t\n}')).toEqual(["runtime index on *[3]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
  })

  test('a ranged count gives the counter the range below its largest value', () => {
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(n: u32#4) -> u8 {\n  let t: u8 = 0\n  for i in n { t += ys[i] }\n  return t\n}')).toEqual([])
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(n: u32#5) -> u8 {\n  let t: u8 = 0\n  for i in n { t += ys[i] }\n  return t\n}')).toEqual(['index type u32#4 may exceed *[3]u8 bounds (max index 3 >= 3) — narrow the index range to fit, or use \'??\''])
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f() -> u8 {\n  let t: u8 = 0\n  for i in ys.len { t += ys[i] }\n  for i in sizeof(u16) { t += ys[i] }\n  return t\n}')).toEqual([])
  })

  test('a count loop has one variable', () => {
    expect(errs('func f() {\n  for i, j in 5 { }\n}')).toEqual(['a count loop has one variable: for j in n counts, and an index is for an element loop over an array or slice'])
  })
})

describe('typed constants give a range (#194)', () => {
  const errs = (src: string) => checkModule(`data sq = [0:u32, 1, 4, 9, 16, 25, 36, 49]\n${src}`).errors.map(e => e.message)

  test('a typed literal, a typed def and sizeof are each a K', () => {
    expect(errs('def mask = 7:u32\nfunc f(x: u32) -> u32 => sq[x & 7:u32] + sq[x & mask] + sq[x % sizeof(u64)] + sq[x >> 29:u32]')).toEqual([])
    expect(errs('def mask = 7:u32\nfunc f(x: u32) -> u32 {\n  let k = x & mask\n  return sq[k]\n}')).toEqual([])
  })

  test('a typed shift count is in range, and gives the range of the shift', () => {
    const past = (n: number) => `shift count ${n} is not below the width of u32, 32 bits`
    expect(errs('data one = [5:u8]\nfunc f(x: u32) -> u8 => one[x >> 32:u32]')).toEqual([past(32)])
    expect(errs('func f(x: u32) -> u32 => x << 40:u32')).toEqual([past(40)])
    expect(errs('func f(x: u32) -> u32#2 => x >> 31:u32')).toEqual([])
    expect(errs('func f(x: u32) -> u32#2 => x >> (-1:i32)')).toEqual(['shift count -1 is negative'])
  })

  test('an operator of typed constants is computed in their type', () => {
    expect(errs('func f(x: u32) {\n  let k: u32#1 = x % (~0:u8 + 2:u32)\n}')).toEqual(['cannot assign u32#257 to u32#1'])
    const big = '((255:u8 + 0:u8) + 2:u32)'
    expect(errs(`func f(x: u32) {\n  let k: u32#1 = x % ${big}\n}`)).toEqual(['cannot assign u32#257 to u32#1'])
    expect(errs(`func f() {\n  for i in ${big} {\n    let k: u32#1 = i\n  }\n}`)).toEqual(['cannot assign u32#257 to u32#1'])
    expect(errs(`func f(x: u32) {\n  if x < ${big} {\n    let k: u32#1 = x\n  }\n}`)).toEqual(['cannot assign u32#257 to u32#1'])
  })

  test('a ranged value converts to a narrower or signed type that holds its whole range', () => {
    // Every value of a u16#256 is a u8: at a let, an argument, a return, a field
    expect(errs('func f(sum: u16) {\n  let c: u8 = (256 - (sum % 256)) % 256\n}')).toEqual([])
    expect(errs('func g(b: u8) {}\nfunc f(x: u64) { g(x & 255) }')).toEqual([])
    expect(errs('func f(x: u32) -> i8 => x & 127')).toEqual([])
    expect(errs('type P = (b: u8)\nfunc f(x: u32) -> P => P(x >> 24)')).toEqual([])
    expect(errs('func f(x: u32) -> u8#16 => x & 15')).toEqual([])
    // A narrowing (a comparison, a loop's counter) is a range too
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 200\n  return x\n}')).toEqual([])
    expect(errs('func f() {\n  for i in 100 {\n    let b: i8 = i\n  }\n}')).toEqual([])
    // In x += n, n converts to x's type, and the sum is x's
    expect(errs('func f(a: u8, c: u16) -> u8 {\n  a += c % 200\n  return a\n}')).toEqual([])
    // A value the range does not prove is still refused
    expect(errs('func f(sum: u16) {\n  let c: u8 = 1 + sum % 256\n}')).toEqual(['cannot assign u16#257 to u8'])
    expect(errs('func f(x: u16, y: u16) -> u8 => x % 256 + y')).toEqual(['cannot assign u16 to u8'])
    expect(errs('func f(x: u32) -> i8 => x & 255')).toEqual(['cannot assign u32#256 to i8'])
    expect(errs('func f(x: u32) -> u8#16 => x & 31')).toEqual(['cannot assign u32#32 to u8#16'])
    expect(errs('func f(x: u32) -> u8 => x')).toEqual(['cannot assign u32 to u8'])
    expect(errs('func f(x: u64) -> f32 => x & 255')).toEqual(['an integer never becomes a float implicitly: write a cast, as in x to f32'])
    // Memory keeps its layout: a slice of u32#4 is no slice of u8
    expect(errs('func f(s: []u32#4) -> []u8 => s')).toEqual(['cannot assign []u32#4 to []u8'])
  })

  test('a bound is exact however large: 2^53 + 1, 2^63 + 1, 2^64 + 1', () => {
    expect(errs('func f(x: u64#9007199254740993) -> u64#9007199254740992 => x')).toEqual(['cannot assign u64#9007199254740993 to u64#9007199254740992'])
    expect(errs('func f(x: u64#9007199254740992) -> u64#9007199254740993 => x')).toEqual([])
    expect(errs('func f(x: u64#9223372036854775809) -> i64 => x')).toEqual(['cannot assign u64#9223372036854775809 to i64'])
    expect(errs('func f(x: u64#9223372036854775808) -> i64 => x')).toEqual([])
    expect(errs('func f(x: u128#18446744073709551617) -> u64 => x')).toEqual(['cannot assign u128#18446744073709551617 to u64'])
    expect(errs('func f(x: u128#18446744073709551616) -> u64 => x')).toEqual([])
    // One below the width is a range of its own, not the plain type
    expect(errs('func f(x: u64) -> u64#18446744073709551615 => x')).toEqual(['cannot assign u64 to u64#18446744073709551615'])
    expect(errs('func f(x: u64#18446744073709551616) -> u64 => x')).toEqual([])
  })

  test('members agree by widening: a range never makes the agreed type narrower', () => {
    const typeOf = (params: string, value: string) => {
      const source = `func f(${params}) {\n  let v = ${value}\n}`
      const result = checkModule(source)
      expect(result.errors.map(e => e.message)).toEqual([])
      return typeAt(result, source.indexOf('let v') + 4)
    }
    expect(typeOf('p: bool, a: u8, c: u16', 'if p { a } else { c % 200 }')).toBe('u16')
    expect(typeOf('p: bool, a: u8, c: u16', 'if p { c % 256 } else { a }')).toBe('u16')
    expect(typeOf('a: u8, c: u16', '[a, c % 200]')).toBe('[2]u16')
    expect(typeOf('a: u8, c: u16', 'a + c % 200')).toBe('u16')
  })

  test('a ranged operand widened to the other operand\'s type keeps its range', () => {
    expect(errs('data eight = [1:u8; 8]\nfunc f(i: u8#4, p: *[2]u8) -> u8 => eight[i * p.len]')).toEqual([])
    expect(errs('data eight = [1:u8; 8]\nfunc f(i: u8#4) -> u8 => eight[i + 4:u32]')).toEqual([])
    expect(errs('data eight = [1:u8; 8]\nfunc f(i: u8#4) -> u8 => eight[i + 5:u32]')).toEqual(['index type u32#9 may exceed *[8]u8 bounds (max index 8 >= 8) — narrow the index range to fit, or use \'??\''])
  })
})

describe('a look takes back what it said', () => {
  // Rename looks at the parameter types of a generic no instance checks
  // (fieldsNamedIn): an application that fails there is said again where
  // the module's code applies it, not cached as said.
  test('a generic type that fails in a look fails where it is used', () => {
    const errs = (src: string) => checkModule(src).errors.map(e => e.message)
    const bad = 'func Bad(comptime n: u32) -> type => [10 / n]u8\n'
    const use = 'export func f() -> u32 => sizeof(Bad(0))\n'
    const alone = errs(bad + use)
    expect(alone).toEqual(['array length divides by zero, in Bad(0)'])
    expect(errs(`${bad}func g(comptime T: type, p: *Bad(0), t: T) -> u32 => 0\n${use}`)).toEqual(alone)
  })
})

describe('an address from a number', () => {
  const errs = (source: string) => typecheck(parse(source).module!, { source }).errors.map(e => e.message)

  test('a literal zero needs an optional pointer or a real address', () => {
    expect(errs('func f() {\n  let w: [*]mut i32 = 0\n  let gen: *u8 = 0\n}')).toEqual([
      'cannot assign int(0) to [*]mut i32: a plain pointer is never 0: use ?[*]mut i32 with none, or a real address such as a data cell (an empty slice is &[])',
      'cannot assign int(0) to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell',
    ])
  })

  test('a constant zero never suggests casting it to a plain pointer', () => {
    const hint = 'a plain pointer is never 0: use ?*mut u8 with none, or a real address such as a data cell'
    expect(errs('func f() { let w: *mut u8 = 1 - 1 }')).toEqual([`cannot assign int(0) to *mut u8: ${hint}`])
    expect(errs('func f() { let w: *mut u8 = 1:u32 - 1 }')).toEqual([`cannot assign u32 to *mut u8: ${hint}`])
  })

  test('is made with as, which a message writes around the whole constant', () => {
    expect(errs('func f() {\n  let p: *u8 = 256 + 4\n  let q: ?*u8 = 5\n  let r: *u8 = 64 as *u8\n  let s: ?*u8 = 0\n}')).toEqual([
      "cannot assign int(260) to *u8: an address needs an explicit cast ((256 + 4) as *u8)",
      "cannot assign int(5) to ?*u8: an address needs an explicit cast (5 as *u8)",
      'cannot assign int(0) to ?*u8: none is written none, and 0 is a number',
    ])
  })
})

describe('values that need no else, constants and sources that may be none', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('a literal laid out for a global holds constants only', () => {
    const message = 'global initializer must be a compile-time constant'
    expect(errs('func get() -> u8 => 1\nglobal g: *[2]u8 = &[get(), 1]')).toEqual([message])
    expect(errs('func get() -> u8 => 1\nglobal g: *mut [2]u8 = mut [get(), 1]')).toEqual([message])
    expect(errs('global g: []u8 = &[1, 2]\nglobal e: []i32 = &[]\nglobal m: []mut u8 = []')).toEqual([])
  })

  test('a range copy from a pointer that may be none is resolved first', () => {
    expect(errs('func f(d: []mut u8, s: ?*[2]u8) { d[..] = s }')).toEqual(['the source may be none: resolve it with ?? or if let first'])
  })

  test('a range copy takes its length from its source, in parentheses too', () => {
    expect(errs('func f(d: []mut u8, s: [*]u8) { d[..] = s }')).toEqual(['[*]u8 has no length to copy: copy a range of it, s[..n]'])
    expect(errs('func f(d: []mut u8, t: []u8) { d[0..4] = (t[0..3]) }')).toEqual(['cannot copy 3 elements into a range of 4'])
    expect(errs('func f(d: []mut u8, s: [*]u8) { d[..] = (s[..d.len]) }')).toEqual([])
  })

  test('a complete chain assigned through a pattern widens a field another one leaves out', () => {
    expect(errs('enum E { A(x: i32), B(y: u32) }\nfunc f(e: E) -> i64 {\n  let a: i64 = 0\n  (a, _) = if let A(x) = e { (x as i64, 0) } elif let B(y) = e { (y, 0) }\n  return a\n}')).toEqual([])
  })

  test('a chain that only assigns a local needs no branch for every variant', () => {
    expect(errs('enum E { A, B }\nfunc f(e: E) -> u32 {\n  let r: u32 = 0\n  if let A = e { r = 1 }\n  return r\n}')).toEqual([])
  })

  test('an if let in parentheses as a statement has no value to take', () => {
    expect(errs('enum E { A, B }\nfunc log() {}\nfunc f(x: E) {\n  (if let A = x { log() })\n}')).toEqual([])
  })

  test('a constructor is no call to defer, and a range of more bytes than memory is refused', () => {
    expect(errs('type Pt = (x: i32, y: i32)\nfunc f() { defer Pt(1, 2) }')).toEqual(['defer takes a call of a function: Pt(...) makes a value, which nothing would take'])
    expect(errs('func f(d: [*]mut u32, s: [*]u32) { d[..1073741824] = s[..1073741824] }')).toEqual(['a range of 1073741824 u32 is 4294967296 bytes, more than memory holds'])
    expect(errs('global xs: []i32 = &([1, 2])')).toEqual([])
    expect(errs('func f(d: []mut u32, s: [*]u32) { d[..] = s[..1073741824] }')).toEqual(['a range of 1073741824 u32 is 4294967296 bytes, more than memory holds'])
  })

  test('a call in parentheses is a call to defer', () => {
    expect(errs('func flush() {}\nfunc f() { defer (flush()) }')).toEqual([])
  })

  test('a complete chain assigned through a pattern gives its literals the variables\' types', () => {
    expect(errs('enum E { A, B }\nfunc f(e: E) -> u8 {\n  let a: u8 = 0\n  let b: u8 = 0\n  (a, b) = if let A = e { (1, 2) } elif let B = e { (3, 4) }\n  return a + b\n}')).toEqual([])
  })
})

// The type of a `let` with no type that holds a number is settled by the
// whole body (type-system.md §5.2, §5.14, §5.15)
describe('a variable with no type written', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)
  const typeOf = (src: string, name: string) => typeAt(checkModule(src), src.indexOf(`let ${name}`) + 4)
  const fns = 'func f8(x: u8) -> u8 => x\nfunc wide(x: u64) -> u64 => x\n'

  test('the address of an empty literal has no type to infer', () => {
    expect(errs('func f() -> u8 {\n let a = &[]\n return 0\n}')).toEqual(['cannot infer element type of empty array literal'])
    // nor in a tuple, nor as a global's value
    expect(errs('func f() -> i32 {\n let a = (&[], 1)\n return a.1\n}')).toEqual(['cannot infer element type of empty array literal'])
    expect(errs('global a = &[]')).toEqual(['cannot infer element type of empty array literal'])
    // nor has an empty literal itself, there
    expect(errs('func f() -> i32 {\n let a = ([], 1)\n return a.1\n}')).toEqual(['cannot infer element type of empty array literal'])
    expect(errs('global a = []')).toEqual(['cannot infer element type of empty array literal'])
    // nor an array of them
    expect(errs('func f() {\n let a = [[]; 2]\n}')).toEqual(['cannot infer element type of empty array literal'])
    expect(errs('global a = [[]; 2]')).toEqual(['cannot infer element type of empty array literal'])
    // nor what a branch gives
    expect(errs('func f(c: bool) {\n let a = if c { ([], 1) } else { ([], 2) }\n}')).toEqual(['cannot infer element type of empty array literal'])
    // nor in a tuple a pattern takes apart, nor in a data's value
    expect(errs('func f() {\n let (a, b) = (&[], 1)\n}')).toEqual(['cannot infer element type of empty array literal'])
    expect(errs('data b = ([], 1)')).toEqual(['cannot infer element type of empty array literal'])
    // a data's value is of its default type, which has to hold it
    expect(errs('data a = 18446744073709551616')).toEqual(['cannot assign int(18446744073709551616) to i32: write a type'])
    expect(errs('data a = 9223372036854775808')).toEqual(['cannot assign int(9223372036854775808) to i32: write a type'])
    // and a constant repeated is checked against the element type it is given
    expect(errs('func f() -> i64 {\n let a = [18446744073709551616; 2]\n return a[0]\n}')).toEqual(['cannot assign int(18446744073709551616) to i32: write a type'])
    // also in a data's value, and there an empty one has no type either
    expect(errs('data a = [18446744073709551616; 2]')).toEqual(['cannot assign int(18446744073709551616) to i32: write a type'])
    expect(errs('data a = [[]; 2]')).toEqual(['cannot infer element type of empty array literal'])
    // an empty row beside one that is not is no array of one type
    expect(errs('func f() {\n let a = &[[], [1]]\n}')).toEqual([expect.stringContaining('rows of different lengths')])
    // and a none laid out with nothing to type it has no type
    const none = 'none takes its type from where it is used: give it one, as in let p: ?*u8 = none'
    expect(errs('func f() {\n let a = &[none]\n}')).toEqual([none])
    expect(errs('global a = &[none]')).toEqual([none])
    expect(errs('func f() {\n let a = [(none, 1)]\n}')).toEqual([none])
    expect(errs('global a = [(none, 1)]')).toEqual([none])
    // a constant laid out is of its default type, which has to hold it
    expect(errs('func f() -> i64 {\n let a = &18446744073709551616\n return a.*\n}')).toEqual(['cannot assign int(18446744073709551616) to i32: write a type'])
    expect(errs('func f() -> i64 {\n let a = &(18446744073709551616, 1)\n return a.1\n}')).toEqual(['cannot assign int(18446744073709551616) to i32: write a type'])
  })

  test('an operator result never flows back into its operands', () => {
    expect(typeOf(`${fns}func f() -> u64 {\n let v = 0\n return wide(v + 1)\n}`, 'v')).toBe('i32')
  })

  test('a constant of a type of its own is a typed value in a branch, in either order', () => {
    const branch = (one: string, two: string) => `func f(c: bool) -> u64 {\n let a = 1:u8\n let b = if c { ${one} } else { ${two} }\n return b as u64\n}`
    expect(typeOf(branch('a', '1:u64'), 'b')).toBe('u64')
    expect(typeOf(branch('1:u64', 'a'), 'b')).toBe('u64')
    expect(typeOf(branch('a', '(300 as u16)'), 'b')).toBe('u16')
    expect(typeOf(branch('a', '1'), 'b')).toBe('u8')
  })

  test('a value of a type parameter is shifted by a count of any integer type, and keeps its type', () => {
    expect(errs('func sh(comptime T: int, x: T, n: u32) -> T => x << n\nexport func e(x: u8, n: u32) -> u8 => sh(x, n)')).toEqual([])
    expect(errs('func sh(comptime T: int, comptime U: int, x: T, n: U) -> T => x >>> n\nexport func e(x: u8, n: u64) -> u8 => sh(x, n)')).toEqual([])
    expect(errs('func sh(comptime T: int, x: T, n: u32) -> T {\n let y = x\n y <<= n\n return y\n}\nexport func e(x: u16, n: u32) -> u16 => sh(x, n)')).toEqual([])
    expect(errs('func sh(comptime T: int, comptime U: int, x: T, n: U) -> T {\n let y = x\n y >>= n\n return y\n}\nexport func e(x: u16, n: i8) -> u16 => sh(x, n)')).toEqual([])
    const past = ['shift count 8 is not below the width of every type T: int may be, which is 8 bits at least']
    for (const [count, said] of [['7:u32', []], ['8:u32', past]] as const) {
      expect(errs(`func t(comptime T: int, x: T) -> T => x << (${count})`)).toEqual(said)
      expect(errs(`func s(comptime T: int, x: T) -> T {\n let y = x\n y <<= (${count})\n return y\n}`)).toEqual(said)
    }
    expect(errs('func sh(comptime T: ord, x: T, n: u32) -> T => x << n')).toEqual(["'<<' needs T to be int, and T is ord: declare comptime T: int"])
  })

  test('a compound assignment carries no bound back to what is added', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let t = x\n t += x\n let r = 0\n r += t\n return r\n}', 't')).toBe('u8')
  })

  test('a receiver goes to the sites it is given to as any variable does', () => {
    const fns = 'func narrow(x: u8) -> u8 => x\nfunc size(comptime T: type, x: T) -> u32 => sizeof(T)\n'
    expect(errs(`${fns}func f(a: u16) -> u8 {\n let v = a\n return v.narrow()\n}`)).toEqual(['receiver: cannot assign u16 to u8'])
    expect(errs(`${fns}func f(a: u16) -> u8 {\n let v = a\n let n = v.size()\n return narrow(v)\n}`)).toEqual(['argument 1: cannot assign u16 to u8'])
  })

  test('a name in a nested pattern has its field\'s type, as a flat one has', async () => {
    const src = 'export func f(x: u8) -> i32 {\n  let ((t, _), _) = ((x, x), x)\n  t += x\n  return t\n}'
    expect(typeAt(checkModule(src), src.indexOf('(t, _)') + 1)).toBe('u8')
    expect(await runTestsOfSource(`${src}\ntest "nested" { assert f(100) == 200 && f(200) == 144 }`)).toEqual({ ran: ['nested'], failed: [] })
  })

  test('an array of two integer types and an if of them are both given for a narrower one that holds each', () => {
    expect(errs('func f(a: u8, c: u32) -> [2]u8 => [a, c % 200]')).toEqual([])
    expect(errs('func f(p: bool, a: u8, c: u32) -> u8 => if p { a } else { c % 200 }')).toEqual([])
  })

  test('the names a tuple value gives are its fields\' types, as if written', () => {
    const src = 'func pair(x: u8) -> (u8, u8) => (x, x)\nfunc f(x: u8) -> i32 {\n let (t, _) = pair(x)\n t += x\n return t\n}'
    expect(typeAt(checkModule(src), src.indexOf('(t, _)') + 1)).toBe('u8')
  })

  test('a compound assignment into a typed place gives its operand no bound', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let t = x\n t += x\n let r: i32 = 0\n r += t\n return r\n}', 't')).toBe('u8')
  })

  test('a struct value set through a pattern is not widened', () => {
    expect(errs('type A = (x: u8, y: u8)\ntype B = (x: u32, y: u32)\nfunc f(a: (A, u32), b: B) -> B {\n let t: B = b\n (t, _) = a\n return t\n}')).toEqual([
      "cannot assign to 't' (B) from a field of type A",
    ])
  })

  test('a tuple literal with names taken apart by position', () => {
    expect(errs('func f(x: u8) -> i32 {\n let (t, _) = (n: x, m: 1)\n t += x\n return t\n}')).toEqual([])
  })

  test('a long chain of variables settles', () => {
    const lets = Array.from({ length: 10 }, (_, i) => ` let v${i + 1} = v${i} + x`).join('\n')
    expect(errs(`func f(x: u8) -> i32 {\n let v0 = x\n v0 += x\n${lets}\n let z: i32 = v0\n return v10\n}`)).toEqual([])
  })

  // Operands decide (2.10, 3.3): a let with no type is the type of its
  // value, a constant's its default, and nothing later changes it
  test('a let is the type of its value, fixed where it is declared', () => {
    const n = 'func f8(x: u8) -> u8 => x\nfunc f(big: u64) -> u8 {\n let n = 1\n return f8(n)\n}'
    expect([typeOf(n, 'n'), errs(n)]).toEqual(['i32', ["argument 1: cannot assign i32 to u8: 'n' is an i32, as its let writes no type: write let n: u8 = 1"]])
    expect(errs('func f(big: u64) -> i32 {\n let n = 1\n n = big\n return n\n}')).toEqual(['cannot assign u64 to i32'])
    expect(errs(`${fns}func f() -> u8 {\n let n: u8 = 1\n let x: u8 = 100 + 50\n return f8(n) + x\n}`)).toEqual([])
    // what is assigned later widens into it, or is refused
    expect(errs('func f(a: u8, b: u16) -> u16 {\n let v = b\n v = a\n return v\n}')).toEqual([])
    expect(errs('func f(a: u8, b: u16) -> u16 {\n let v = a\n v = b\n return v\n}')).toEqual(['cannot assign u16 to u8'])
    // a counter of a u32 bound has its type written
    expect(errs('func f(n: u32) -> u32 {\n let i = 0\n while i < n { i += 1 }\n return i\n}')).toEqual(["mismatched operands for '<': i32 and u32 ('i' is an i32, as its let writes no type: write let i: u32 = 0)", "cannot assign i32 to u32: 'i' is an i32, as its let writes no type: write let i: u32 = 0"])
    expect(errs('func f(n: u32) -> u32 {\n let i: u32 = 0\n while i < n { i += 1 }\n return i\n}')).toEqual([])
    expect(typeOf('func f() {\n let x = 1:i64 << 40\n}', 'x')).toBe('i64')
    expect(typeOf('func f() {\n let x = 18446744073709551615:u64\n}', 'x')).toBe('u64')
  })

  test('a destination only widens: it never changes how a value is computed', () => {
    expect(errs('func f(a: u8, b: u8) -> u32 => a + b')).toEqual([])
    expect(typeOf('func f(a: u8, b: u8) -> u32 {\n let s = a + b\n return s\n}', 's')).toBe('u8')
    expect(typeOf('func f(a: u8, b: u8) -> f64 {\n let m = (a + b) to f32 / 2.0\n return m\n}', 'm')).toBe('f32')
    expect(errs('func f(a: u8, b: u8) -> f64 => (a / b) to f64')).toEqual([])
    expect(errs('func f(a: u32) -> u8 => a')).toEqual(['cannot assign u32 to u8'])
  })

  test('concrete operands agree on one of their own types', () => {
    const of = (expr: string) => typeOf(`func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }\nfunc f(a: u8, s: i8, b: u16, c: u32, i: i32, x: f32, p: bool) {\n let v = ${expr}\n}`, 'v')
    for (const expr of ['a + b', 'b + a', 'max(a, b)', 'larger(b, a)', 'if p { a } else { b }']) expect(of(expr)).toBe('u16')
    expect(of('[a, 3, 1]')).toBe('[3]u8')
    expect(of('[a, s, 0:i16]')).toBe('[3]i16')
    expect(of('a to f32 + x')).toBe('f32')
    expect(of('a << c')).toBe('u8')
    expect(of('1 << c')).toBe('i32')
    expect(of('1:u64 << a')).toBe('u64')
  })

  test('incompatible operands ask for a cast', () => {
    const none = '(write a cast, as in x as T)'
    expect(errs('func f(a: i32, h: u64) -> bool => a + h > 0')).toEqual([`mismatched operands for '+': i32 and u64 ${none}`])
    expect(errs('func f(a: i64, x: f64) -> f64 => a * x')).toEqual([`an integer never becomes a float implicitly: write a to f64`])
    expect(errs('func f(a: i32, h: u64, p: bool) {\n let v = if p { a } else { h }\n}')).toEqual([`branches have different types: i32 and u64 ${none}`])
    expect(errs('func f(a: i32, h: u64) {\n let v = [a, h]\n}')).toEqual([`elements have different types: i32 and u64 ${none}`])
    expect(errs('func f(a: i32, h: u64) {\n let v = max(a, h)\n}')).toEqual([`max: mismatched operands: i32 and u64 ${none}`])
    expect(errs('func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }\nfunc f(a: i32, h: u64) {\n let v = larger(a, h)\n}')).toEqual([`cannot infer T for 'larger': its arguments are i32 and u64 ${none}`])
  })

  test('a failed join names all operands in either order, also in rows and tuple fields', () => {
    for (const [left, right] of [['[a]', '[h]'], ['(a, 1)', '(h, 2)'], ['(x: a, y: 1)', '(y: 2, x: h)']]) {
      const messages = (x: string, y: string) => errs(`func f(a: i32, h: u64) { let v = [${x}, ${y}] }`)
      expect(messages(left, right)).toEqual(messages(right, left))
      expect(messages(left, right)[0]).toMatch(/elements have different types: .*i32.*u64/)
    }
  })

  test('a constant takes the type it meets: an operand joins by its value, a destination has to hold it', () => {
    expect(errs('func f() -> u8 {\n let x: u8 = 200 + 100\n return x\n}')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('func f() -> u8 {\n let x: u8 = 100 + 50\n return x\n}')).toEqual([])
    expect(errs('func f(x: u8) -> u8 => x + 300')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('func f(x: u8) -> u16 => x + 300')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('func f(x: u8) -> bool => x < 300')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('func f(x: u8, p: bool) -> i16 => if p { x } else { -1 }')).toEqual(['cannot assign int(-1) to u8'])
    expect(errs('func f(x: u8) -> [2]u16 => [x, 300]')).toEqual(['array elements must agree (widen x or give this element a type): cannot assign int(300) to u8'])
    expect(errs('func f(x: u8) -> u16 => max(x, 300)')).toEqual(['max: cannot assign int(300) to u8'])
    expect(errs('func f(x: u16) -> i32 => min(x, -100)')).toEqual(['min: cannot assign int(-100) to u16'])
    // a destination widens the value, and changes nothing of how it is computed
    expect(errs('func f(x: u8, p: bool) -> i32 {\n let v: i32 = if p { x } else { -1 }\n return v\n}')).toEqual(['cannot assign int(-1) to u8'])
    // integer constants stay integers
    expect(errs('func f() -> f64 {\n let r: f64 = (7 / 2) to f64\n assert r == 3.0 && 7 / 2 == 3\n return r\n}')).toEqual([])
    // a literal count is below the width of the type shifted, and a literal divisor is not zero
    expect(errs('func f(a: u8) -> u8 => a << 8')).toEqual(['shift count 8 is not below the width of u8, 8 bits'])
    expect(errs('func f(x: u32) -> u32 => x / 0')).toEqual(["integer '/' by zero: it always traps"])
    // 1 << n is an i32 shift, whatever it is given to
    expect(errs('func f(n: u8) -> u32 {\n let w: u32 = 1 << n\n return w\n}')).toEqual(['cannot assign i32 to u32: type the literal, (1:u32) << n'])
    expect(errs('func f(n: u8) -> u32 {\n let w: u32 = 1:u32 << n\n return w\n}')).toEqual([])
  })

  test('a named value and the same expression in its place agree', () => {
    for (const [type, expr] of [['i16', 'a as i16 + s'], ['u8', 'a + a'], ['i64', 'c as i64 + i'], ['u16', 'min(a, b)'], ['f64', 'sqrt(a to f64)'], ['i32', '1 << c']]) {
      const sig = `func f(a: u8, s: i8, b: u16, c: u32, i: i32) -> ${type}`
      expect(errs(`${sig} => ${expr}`)).toEqual([])
      expect(errs(`${sig} {\n let v = ${expr}\n return v\n}`)).toEqual([])
    }
    // (a constant differs by design: named, it is an i32)
    expect(errs('func f() -> u16 => -(-7)')).toEqual(['cannot assign int(-7) to u16'])
    expect(errs('func f() -> u16 {\n let v = -7\n return -v\n}')).toEqual(['cannot assign i32 to u16'])
  })
})

describe('values that are not widened', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)

  test('a struct, tuple or array value keeps its own type', () => {
    expect(errs('type P = (x: i8, y: i8)\ntype Q = (x: i32, y: i32)\nfunc f(p: P) -> Q => p')).toEqual(['cannot convert P to Q implicitly: convert its fields'])
    expect(errs('func f(v: [3]u8) -> [3]u32 => v')).toEqual(['cannot convert [3]u8 to [3]u32 implicitly: convert its fields'])
    expect(errs('func f(t: (p: *mut u8, n: u32)) -> ((p: *u8, n: u32)) => t')).toEqual(['cannot convert (p: *mut u8, n: u32) to (p: *u8, n: u32) implicitly: convert its fields'])
  })

  test('a literal still converts element by element', () => {
    expect(errs('type Q = (x: i32, y: i32)\nfunc f(a: i8, b: i8) -> Q => (a, b)')).toEqual([])
  })
})

describe('integer constants stay integers', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)

  test('an integer operation needs a cast to a float', () => {
    expect(typecheck(parse('func f() -> f64 => 7 / 2').module!, { source: 'func f() -> f64 => 7 / 2' }).errors.map((e) => e.message)).toEqual(["integer literal at f64: write the literals it is made of as floats, whose '/' keeps the fraction"])
    expect(typecheck(parse('func f() -> f64 => (7 % 4) / 2').module!, { source: 'func f() -> f64 => (7 % 4) / 2' }).errors.map((e) => e.message)).toEqual(["integer literal at f64: floats have no '%', so write the value as a float"])
    expect(typecheck(parse('func f() -> f64 => 0x10 / 2').module!, { source: 'func f() -> f64 => 0x10 / 2' }).errors.map((e) => e.message)).toEqual(["integer literal at f64: write the literals it is made of as floats, whose '/' keeps the fraction"])
    expect(errs('func f() -> f32 => 16777216 + 1')).toEqual(['integer literal at f32: write the literals it is made of as floats'])
    expect(errs('func f() -> f32 => 1.0 * (8388608 * 4)')).toEqual(['integer and float literals do not mix: write the literals it is made of as floats'])
    expect(errs('func f() -> f64 => 1 / 0')).toEqual(["integer '/' by zero: it always traps"])
  })
})

test('a tuple result can hold plain pointers, including in arrays and enums', () => {
  const code = `enum E { A(p: *u8), B }
func f(p: *u8) -> (q: *u8, a: [2]*u8, e: E) => (p, [p, p], A(p))
func one(p: *u8) -> (q: *u8) => p
func use(p: *u8) -> *u8 => one(p)`
  expect(checkModule(code).errors).toEqual([])
})

describe('changing between integers and floats takes a cast', () => {
  const errors = (source: string) => typecheck(parse(source).module!, { source }).errors.map(e => e.message)
  const message = 'an integer never becomes a float implicitly: write x to f64'

  test('a constructor suggestion works for every type in the class', () => {
    for (const [target, op] of [['u32', 'to'], ['u64', 'as']]) {
      expect(errors(`func f(comptime T: int, x: T) -> ${target} => ${target}(x)`)[0]).toContain(`write x ${op} ${target}`)
      expect(errors(`func f(comptime T: int, x: T) -> ${target} => x ${op} ${target}`)).toEqual([])
    }
  })

  test('a float literal leaves room to suggest the destination width', () => {
    for (const expr of ['x * 0.5', '0.5 * x', 'x * 0.5 + 1.0', 'min(x, 0.5)']) {
      expect(errors(`func f(x: u32) -> f32 => ${expr}`)).toEqual(['float literal 0.5 meets u32: write x to f32'])
    }
    expect(errors('func f(x: u32) -> f32 => x to f32 * 0.5')).toEqual([])
  })

  test('the suggestion names the integer on either side', () => {
    for (const expr of ['x * y', 'y * x', 'min(x, y)', 'max(y, x)']) {
      expect(errors(`func f(x: i32, y: f64) -> f64 => ${expr}`)).toEqual([message])
    }
    for (const expr of ['x * 0.2', '0.2 * x']) {
      expect(errors(`func f(x: i32) -> f64 => ${expr}`)).toEqual(['float literal 0.2 meets i32: write x to f64'])
    }
    expect(errors('func f(p: (n: u8)) -> f32 => 2.0:f32 * p.n')).toEqual(['an integer never becomes a float implicitly: write p.n to f32'])
    expect(errors('func f(x: i32) -> f64 => x + 1')).toEqual(['an integer never becomes a float implicitly: write (x + 1) to f64'])
    expect(errors('func f(x: i32) -> f64 => (x +\n 1) * 0.2')).toEqual(['float literal 0.2 meets i32: write a cast, as in x to f64'])
  })

  test('a refused mix says nothing more where it is used, and names every integer of a sum (#608)', () => {
    expect(errors('func f(x: f64, n: i32) -> i32 => floor(x * n) to i32')).toEqual(['an integer never becomes a float implicitly: write n to f64'])
    expect(errors('func f(x: f64, n: i32) -> f64 => floor(x * n)')).toEqual(['an integer never becomes a float implicitly: write n to f64'])
    expect(errors('func f(a: f64, b: i32, c: i32) -> f64 => a + b + c')).toEqual(['b', 'c'].map(x => message.replace('x to', `${x} to`)))
    expect(errors('func f(a: f64, b: i32, c: i32) -> f64 => a * b - c * 2')).toEqual([message.replace('x to', 'b to'), message.replace('x to', '(c * 2) to')])
    expect(errors('func f(a: f64, b: i32, c: i32) -> bool => a + b < c')).toEqual(['b', 'c'].map(x => message.replace('x to', `${x} to`)))
    expect(errors('func f(a: f64, b: i32, c: f64) -> f64 => (a + b) * c')).toEqual([message.replace('x to', 'b to')])
  })

  test('a conversion hint names no operand it does not show (#608)', () => {
    expect(errors('func f(y: f64) -> i32 => floor(\n  y\n) as i32')).toEqual(["'as i32' on an f64 changes the kind of number: write 'to' instead of 'as'"])
    expect(errors('func f(y: f64) -> i32 => y as i32')).toEqual(['y as i32 on an f64 changes the kind of number: write y to i32'])
  })

  test('a destination cannot change the kind, even for a small range', () => {
    for (const body of ['let z: f64 = x', 'y = x', 'y += x', 'return x', 'return x:f64']) {
      expect(errors(`func f(x: u32#4, y: f64) -> f64 { ${body}\n return y }`)).toEqual([message])
    }
    expect(errors('func take(y: f64) {}\nfunc f(x: i32) { take(x) }')).toEqual([`argument 1: ${message}`])
    expect(errors('type P = (v: f64)\nfunc f(x: i32) -> P => P(x)')).toEqual([`field v: ${message}`])
    expect(errors('func f(x: f64) -> i32 => x')).toEqual(['cannot assign f64 to i32'])
    expect(errors('func f(x: u8) -> f64 => floor(x)')).toEqual(['floor requires a float type, got u8: write a cast'])
  })

  test('constants and generic calls follow the same rule', () => {
    for (const declaration of ['global a: f64 = x', 'data a: *f64 = x', 'def a = x:f64']) {
      expect(errors(`def x = 1:i32\n${declaration}`)[0]).toContain('an integer never becomes a float implicitly')
    }
    const pick = 'func pick(comptime T: type, a: T, b: T) -> T => a\n'
    expect(errors(pick + 'func f(x: i32, y: f64) -> f64 => pick(x, y)')).toEqual([message])
    expect(errors(pick + 'func f(x: i32, y: f64) -> f64 => pick(f64, x, y)')).toEqual([`argument 2: ${message}`])
    // A value parameter is a typed constant, 1:u32 in f(1): an integer, in every instance (8.7)
    expect(errors('func f(comptime n: u32) -> f64 => n\nfunc g() -> f64 => f(1)')).toEqual(['an integer never becomes a float implicitly: write (n) to f64'])
    expect(errors('func f(comptime n: u32) -> f64 => n to f64\nfunc g() -> f64 => f(1)')).toEqual([])
  })
})

describe('integer constants meeting a float type', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)
  test('an exact result still has integer kind', () => {
    expect(errs('func f() -> f32 => 33554432 - 33554432')).toEqual(['integer literal at f32: write the literals it is made of as floats'])
    expect(errs('func f() -> f64 => ~1')).toEqual(["integer literal at f64: floats have no '~', so write the value as a float"])
  })
})

describe('if let and ?? check the index they are given', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)
  test('not an index under a member: xs[i].p checks p only', () => {
    expect(errs('type S = (p: ?*u8, x: u32)\nfunc f(xs: []S, i: u32) -> i32 => if let q = xs[i].p { 1 } else { 0 }')).toEqual([
      "runtime index on []S requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
  })

  test('an index in parentheses is checked', () => {
    expect(errs('func f(xs: []*u8, i: u32) -> u8 => if let q = (xs[i]) { q.* } else { 0 }')).toEqual([])
  })

  test('not the row a range is taken of', () => {
    expect(errs('func f(xs: [][2]u8, i: u32) -> []u8 => xs[i][..] ?? ""')).toEqual([
      "runtime index on [][2]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
  })

  test('not an index a range bound is read from', () => {
    expect(errs('func f(xs: []u8, ys: []u32, i: u32) -> []u8 => xs[ys[i]..] ?? ""')).toEqual([
      "runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
  })

  test('not an index its index is read from', () => {
    expect(errs('func f(xs: []u32, ys: []u8, i: u32) -> u8 => ys[xs[i]] ?? 99')).toEqual([
      "runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
  })

  test('not an index in a call inside it', () => {
    expect(errs('func opt(p: ?*u8) -> ?*u8 => p\nfunc f(xs: []*u8, i: u32) -> u8 {\n if let p = opt(xs[i]) { return p.* }\n return 0\n}')).toEqual([
      "runtime index on []*u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })",
    ])
  })
})

describe('from the Monkey Fist 0.8 idiom pass (#624)', () => {
  // With the module's text, as the command line and the editor check it
  const errs = (src: string) => typecheck(parse(src).module!, { source: src }).errors.map(e => e.message)
  const unchecked = 'writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)'

  test('a write to an unchecked element of optionals says only that', () => {
    expect(errs('export func f(s: []mut ?[]u8, i: u32) { s[i] = none }')).toEqual([unchecked])
    expect(errs('export func f(s: []mut ?*u8, i: u32) { s[i] = none }')).toEqual([unchecked])
    expect(errs('export func f(s: []mut ?[]u8, i: u32) { if let p = &s[i] { p.* = none } }')).toEqual([])
  })

  test('a subtraction that drops a range says to write the constant part first', () => {
    const f = (body: string) => errs(`export func f(u: u32) -> u8 {\n  let x = u % 36\n  return ${body}\n}`)
    const hint = (fix: string) => `cannot assign u32 to u8: a range bounds a value from above only, so '-' drops it; write the constant part first, ${fix}`
    expect(f('0x41 + x - 10')).toEqual([hint('0x37 + x')])
    expect(f('(x + 65) - 10')).toEqual([hint('55 + x')])
    expect(f('0x37 + x')).toEqual([])
    // Where the constant part first would not fit either, nothing is said of it
    expect(f('250 + x - 10')).toEqual(['cannot assign u32 to u8'])
    expect(f('5 + x - 10')).toEqual(['cannot assign u32 to u8'])
  })

  test('a copy takes elements whose bytes pass for the range\'s as they are', () => {
    const copy = (range: string, source: string) => errs(`export memory\ntype Pt = (x: i32, y: i32)\nexport func f(p: [*]mut ${range}, s: []${source}) { p[0..s.len] = s }`)
    expect(copy('?[]Pt', '[]Pt')).toEqual([])
    expect(copy('?*Pt', '*Pt')).toEqual([])
    expect(copy('*Pt', '*mut Pt')).toEqual([])
    expect(copy('u8', 'u8#4')).toEqual([])
    expect(copy('u32', 'u8')).toEqual(['cannot copy []u8 into a range of u32'])
    expect(copy('[]Pt', '?[]Pt')).toEqual(['cannot copy []?[]Pt into a range of []Pt'])
    // the same size is not enough: each part lies where it does in the other
    expect(copy('(u8, u32#256)', '(u32#256, u8)')).toEqual(['cannot copy [](u32#256, u8) into a range of (u8, u32#256)'])
    expect(copy('(i8, u8)', '(u8, u8)')).toEqual(['cannot copy [](u8, u8) into a range of (i8, u8)'])
    expect(copy('(x: u32, y: [2]u8)', '(x: u32#9, y: [2]u8)')).toEqual([])
  })
})

describe('conversions left from the review of #598 (#600)', () => {
  const errs = (src: string) => typecheck(parse(src).module!, { source: src }).errors.map(e => e.message)

  test('a function type\'s value converts as an address does: to and from integers, never a float', () => {
    const f = (body: string, result = 'u32') => errs(`type F = (u32) -> u32\nfunc g(comptime T: int, comptime U: float, f: F, x: T, y: U, n: u32) -> ${result} => ${body}`)
    expect(f('f to f32', 'f32')).toEqual(["cannot cast F to f32: a function type's value is no float — cast through u32, (f as u32) to f32"])
    expect(f('(y as f64) to F', 'F')).toEqual(["the target of 'to' must be a number or pointer type, got F"])
    expect(f('f as u32')).toEqual([])
    expect(f('f as T', 'T')).toEqual([])
    expect(f('f to U', 'U')).toEqual(["cannot cast F to U where U is f32: a function type's value is no float — cast through u32, (f as u32) to U"])
  })

  test('a value parameter is a constant of its declared type, an untyped number is not', () => {
    expect(errs('func c(comptime n: u32) -> u64 => n as u64\nexport func f() -> u64 => c(0xffffffff)')).toEqual([])
    expect(errs('func c(comptime n: u32) -> f64 => n to f64\nexport func f() -> f64 => c(0xffffffff)')).toEqual([])
    expect(errs('export memory\nfunc c(comptime n: u32) -> *u8 => n as *u8\nexport func f() -> *u8 => c(0xfffffff0)')).toEqual([])
    expect(errs('export func f() -> u64 => 4294967295 as u64')).toEqual(["4294967295 doesn't fit i32: write 4294967295:u64, with no cast"])
  })

  test('a hint for a type parameter holds for each type of its class', () => {
    const f = (decl: string) => errs(`export memory\n${decl}`)
    expect(f('func g(comptime T: int, x: T) -> bool => x as bool')).toEqual(['cannot cast T to bool: compare it instead (x != 0)'])
    expect(f('func g(comptime T: float, x: T) -> bool => x as bool')).toEqual(['cannot cast T to bool: compare it instead (x != 0.0)'])
    expect(f('func g(comptime T: int, x: T) -> ?*u8 => x to ?*u8')).toEqual(['cannot cast T to ?*u8 where T is i8: none is written none, and an address is made a plain pointer, x to *u8'])
    // (what a colon of the operand or of a type cut the reason at, #750)
    expect(f('func g(comptime T: int, x: T) -> *u8 => (0:T) as *u8')).toEqual(['cannot cast T to *u8 where T is i64: write (0:T) to *u8'])
    expect(f('func g(comptime T: float, p: *(a: u8, b: u8)) -> T => p to T')).toEqual(['cannot cast *(a: u8, b: u8) to T where T is f32: an address is no float — cast through u32, (p as u32) to T'])
    expect(f('func g(comptime T: float, x: T) -> *(a: u8, b: u8) => x to *(a: u8, b: u8)')).toEqual(['cannot cast T to *(a: u8, b: u8) where T is f32: an address is no float — cast through u32, (x to u32) as *(a: u8, b: u8)'])
    expect(f('func g(comptime T: float, p: *u8) -> T => p to T')).toEqual(['cannot cast *u8 to T where T is f32: an address is no float — cast through u32, (p as u32) to T'])
    expect(f('func g(p: *u8) -> f32 => p to f32')).toEqual(['cannot cast *u8 to f32: an address is no float — cast through u32, (p as u32) to f32'])
  })
})

describe('assert narrows as if !c { trap } does (#581)', () => {
  const errs = (src: string) => typecheck(parse(src).module!, { source: src }).errors.map(e => e.message)
  const module = (body: string) => `export memory\ndata xs = mut [0:u32; 6]\n${body}`

  test('a range after it', () => {
    expect(errs(module('func f(k: u32) -> u32#6 {\n  assert k < 6\n  return k\n}'))).toEqual([])
    expect(errs(module('func f(i: u32) {\n  assert i < 6\n  xs[i] = 1\n}'))).toEqual([])
    expect(errs(module('func f(i: u32, j: u32) -> u32 {\n  assert i < 6 && j < 2\n  return xs[i]\n}'))).toEqual([])
    expect(errs(module('func f(i: u32) -> u32 {\n  assert !(i >= 6)\n  return xs[i]\n}'))).toEqual([])
  })

  test('only what holds, up to an assignment', () => {
    const index = "runtime index on *mut [6]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"
    expect(errs(module('func f(i: u32, c: bool) -> u32 {\n  assert i < 6 || c\n  return xs[i]\n}'))).toEqual([index])
    expect(errs(module('func f(i: u32) -> u32 {\n  assert i < 6\n  i += 1\n  return xs[i]\n}'))).toEqual([index + ". 'i' and '6' were compared, but 'i' is assigned on line 5: compare them again before this index"])
    expect(errs(module('func f(i: u32) -> u32 {\n  assert i < 7\n  return xs[i]\n}'))).toEqual(['index type u32#7 may exceed *mut [6]u32 bounds (max index 6 >= 6) — narrow the index range to fit, or use \'??\''])
  })

  test('a write that runs before the read ends the range (when, repeats)', () => {
    for (const guard of ['assert i < 6', 'if i >= 6 { unreachable }']) {
      expect(errs(`export func f(i: u32) -> u32#6 {\n  func g() -> bool { i = 9  return true }\n  ${guard}\n  return i when g()\n  return 0\n}`)).toEqual(['cannot assign u32 to u32#6'])
      expect(errs(`export func f(i: u32) -> u32#6 {\n  func g(x: u32#6) -> u32#6 { i = 9  return x }\n  ${guard}\n  return [g(i); 2][1]\n}`)).toEqual(['argument 1: cannot assign u32 to u32#6'])
      expect(errs(`export func f(i: u32) -> u32#6 {\n  ${guard}\n  return i when i > 2\n  return [i; 2][1]\n}`)).toEqual([])
    }
    // c false after return 0 when c: what c wrote still ends it
    expect(errs('export func f(i: u32) -> u32#6 {\n  func g() -> bool { i = 9  return false }\n  return 0 when i >= 6 || g()\n  return i\n}')).toEqual(['cannot assign u32 to u32#6'])
  })

  test('assert false ends a path', () => {
    expect(errs(module('func f(k: u32) -> u32#6 {\n  if k >= 6 { assert false }\n  return k\n}'))).toEqual([])
    expect(errs(module('func f(n: u32) -> *u8 {\n  assert false\n}'))).toEqual([])
    expect(errs(module('func f(c: bool) -> u32 {\n  let x: u32\n  if c { x = 1 } else { assert false }\n  return x\n}'))).toEqual([])
  })
})

describe('names drop (#624)', () => {
  const errs = (src: string) => typecheck(parse(src).module!, { source: src }).errors.map(e => e.message)
  const types = 'type Step = (dx: i32, dy: i32)\ntype Edge = (a: i32, b: i32)\nfunc step() -> Step => Step(1, 2)\nfunc pair() -> (i32, i32) => (3, 4)\n'

  test('a struct passes for the unnamed tuple of its parts', () => {
    expect(errs(`${types}func f() -> (i32, i32) => step()`)).toEqual([])
    expect(errs(`${types}func f() -> i32 {\n  let t: (i32, i32) = step()\n  return t.0\n}`)).toEqual([])
    expect(errs(`${types}func f() -> i32 => (step() as (i32, i32)).1`)).toEqual([])
    expect(errs(`${types}func g(t: (i32, i32)) -> i32 => t.0\nfunc f() -> i32 => g(step())`)).toEqual([])
  })

  test('branches meet as the unnamed tuple', () => {
    expect(errs(`${types}func f(c: bool) -> (i32, i32) => if c { step() } else { pair() }`)).toEqual([])
    expect(errs(`${types}func f(c: bool) -> i32 {\n  let v = if c { step() } else { pair() }\n  return v.0\n}`)).toEqual([])
    expect(errs(`${types}func f(c: bool) -> i32 {\n  let v = if c { step() } else { pair() }\n  return v.dx\n}`)).toEqual(['no field \'dx\' on type (i32, i32)'])
  })

  test('a part that drops its name is not converted', () => {
    expect(errs('func f(p: (x: i8, y: i8)) -> (i32, i32) => p as (i32, i32)')).toEqual(['cannot cast (x: i8, y: i8) to (i32, i32)'])
    expect(errs('func f(p: (x: i8, y: i8)) -> (i8, i8) => p as (i8, i8)')).toEqual([])
  })

  test('a tuple literal at a join takes the struct\'s names by position', () => {
    const mk = 'type Pt = (x: i32, y: i32)\nfunc mk(a: i32) -> Pt => Pt(a, 2)\nfunc first(comptime T: type, a: T, b: T) -> T => a\n'
    expect(errs(`${mk}export func f(a: i32) -> i32 {\n  let p = if a == 3 { mk(a) } else { (a, a) }\n  return p.x\n}`)).toEqual([])
    expect(errs(`${mk}export func f(a: i32) -> i32 {\n  let p = if a == 3 { (5:i32, 6:i32) } else { mk(a) }\n  return p.x\n}`)).toEqual([])
    expect(errs(`${mk}export func f(a: i32) -> i32 => first(mk(a), (a, a)).x`)).toEqual([])
  })

  test('names never drop through a pointer, a slice or a many-pointer', () => {
    const pt = 'export memory\ntype Pt = (x: i32, y: i32)\ntype R = (a: u32#6, b: u32)\n'
    expect(errs(`${pt}func n(t: [](i32, i32)) -> u32 => t.len\nexport func f(s: []Pt) -> u32 => n(s)`)).toEqual(['argument 1: cannot assign []Pt to [](i32, i32)'])
    expect(errs(`${pt}func n(t: ?[](i32, i32)) -> u32 => 0\nexport func f(s: []Pt) -> u32 => n(s)`)).toEqual(['argument 1: cannot assign []Pt to ?[](i32, i32)'])
    expect(errs(`${pt}func n(t: [](u32, u32)) -> u32 => t.len\nexport func f(s: []R) -> u32 => n(s)`)).toEqual(['argument 1: cannot assign []R to [](u32, u32)'])
    expect(errs(`${pt}func n(t: [*](i32, i32)) -> i32 => 0\nexport func f(s: [*]Pt) -> i32 => n(s)`)).toEqual(['argument 1: cannot assign [*]Pt to [*](i32, i32)'])
    expect(errs(`${pt}func n(t: *(i32, i32)) -> i32 => t.0\nexport func f(s: *Pt) -> i32 => n(s)`)).toEqual(['argument 1: cannot assign *Pt to *(i32, i32)'])
    expect(errs(`${pt}export func f(p: [*]mut (i32, i32), s: []Pt) { p[0..s.len] = s }`)).toEqual(['cannot copy []Pt into a range of (i32, i32)'])
  })

  test('names drop in a pattern assignment too', () => {
    expect(errs('func f(r: ((x: i32, y: i32), i32), t: (i32, i32), i: i32) -> i32 {\n  (t, i) = r\n  return t.0\n}')).toEqual([])
    expect(errs('func f(r: ((x: i8, y: i8), i32), t: (i32, i32), i: i32) -> i32 {\n  (t, i) = r\n  return t.0\n}')).toEqual(["cannot assign to 't' ((i32, i32)) from a field of type (x: i8, y: i8)"])
  })

  test('names are never added, and two structs stay apart', () => {
    expect(errs(`${types}func f() -> Step => pair()`)).toEqual(['cannot assign (i32, i32) to Step'])
    expect(errs(`${types}func f(e: Edge) -> Step => e`)).toEqual(['cannot assign Edge to Step'])
    expect(errs(`${types}func f(c: bool, e: Edge) -> Step => if c { step() } else { e }`)).toEqual(['cannot assign Edge to (dx: i32, dy: i32)'])
  })
})

// Each fix a message gives, written in, compiles
describe('suggestions compile', () => {
  const messages = (src: string) => {
    const parsed = parse(src)
    if (parsed.errors.length || !parsed.module) return parsed.errors.map(e => e.message)
    return typecheck(parsed.module, { source: src }).errors.map(e => e.message)
  }
  const cases: [string, string, string, string][] = [
    // source, what the message says, the suggestion, the source with it in
    ['func f(x: u32) -> u8 => x:u32 as u8', 'a value takes one conversion', '((x):u32) as u8', 'func f(x: u32) -> u8 => ((x):u32) as u8'],
    ['export memory\nfunc f(x: u64) -> [*]u8 => x to u32 as [*]u8', 'a value takes one conversion', '(x to u32) as [*]u8', 'export memory\nfunc f(x: u64) -> [*]u8 => (x to u32) as [*]u8'],
    ['func f() -> u32 => 5.0e-2:f64 to u32', 'a value takes one conversion', '(5.0e-2:f64) to u32', 'func f() -> u32 => (5.0e-2:f64) to u32'],
    ['func f(p: *u8) -> bool => p as bool', 'compare its address', '(p as u32) != 0', 'func f(p: *u8) -> bool => (p as u32) != 0'],
    ['func f(p: ?*u8) -> bool => p as bool', 'compare it with none', 'p != none', 'func f(p: ?*u8) -> bool => p != none'],
    ['func f(a: u32, b: u32) -> bool => (a & b) as bool', 'compare it instead', '(a & b) != 0', 'func f(a: u32, b: u32) -> bool => (a & b) != 0'],
    ['func f(x: u32#6) -> u8 => x + 200 - 10', 'write the constant part first', '190 + x', 'func f(x: u32#6) -> u8 => 190 + x'],
    ['type P = (x: i32, y: i32)\nfunc f(a: *mut P, a_x: i32) {\n  (a.x, a.y) = (a_y, 3)\n}', 'a pattern assigns variables only',
      "'a.x = a_y' and 'a.y = 3'", 'type P = (x: i32, y: i32)\nfunc f(a: *mut P, a_y: i32) {\n  a.x = a_y\n  a.y = 3\n}'],
    ['type P = (x: u32, y: u32)\nfunc f(a: *mut P, a_x: u32) {\n  (a.x, a.y) = (a.y, a_x)\n}', 'a pattern assigns variables only',
      "'let a_x2 = a.y', then 'a.x = a_x2' and 'a.y = a_x'", 'type P = (x: u32, y: u32)\nfunc f(a: *mut P, a_x: u32) {\n  let a_x2 = a.y\n  a.x = a_x2\n  a.y = a_x\n}'],
    ['type P = (x: u32, y: u32)\nfunc f(p: *mut P) {\n  (p.x, p.y) = (1, 2)\n}', 'a pattern assigns variables only',
      "'p.x = 1' and 'p.y = 2'", 'type P = (x: u32, y: u32)\nfunc f(p: *mut P) {\n  p.x = 1\n  p.y = 2\n}'],
    ['type P = (x: u32, y: u32)\nfunc f(p: *mut P, c: u32) -> u32 {\n  ((p.x, p.y), c) = ((1, 2), 3)\n  return c\n}', 'a pattern assigns variables only',
      "'p.x = 1', 'p.y = 2' and 'c = 3'", 'type P = (x: u32, y: u32)\nfunc f(p: *mut P, c: u32) -> u32 {\n  p.x = 1\n  p.y = 2\n  c = 3\n  return c\n}'],
    ['type P = (x: u32, y: u32)\nfunc g() -> ((u32, u32), u32) => ((1, 2), 3)\nfunc f(a: *mut P, c: u32) -> u32 {\n  ((a.x, a.y), c) = g()\n  return c\n}', 'a pattern assigns variables only',
      "'let ((a_x, a_y), c2) = g()', then 'a.x = a_x', 'a.y = a_y' and 'c = c2'", 'type P = (x: u32, y: u32)\nfunc g() -> ((u32, u32), u32) => ((1, 2), 3)\nfunc f(a: *mut P, c: u32) -> u32 {\n  let ((a_x, a_y), c2) = g()\n  a.x = a_x\n  a.y = a_y\n  c = c2\n  return c\n}'],
    ['type P = (x: u32, y: u32)\nfunc g(v: u32) -> *mut P => (v * 8) as *mut P\nfunc f(v: u32) {\n  g(v).x = 1\n}', 'bind it first',
      "'let v2 = g(v)', then 'v2.x = 1'", 'type P = (x: u32, y: u32)\nfunc g(v: u32) -> *mut P => (v * 8) as *mut P\nfunc f(v: u32) {\n  let v2 = g(v)\n  v2.x = 1\n}'],
    ['export memory\nfunc zero(p: u32, n: u32) {\n  (p as [*]u8)[..n] = 0\n}', 'bind what it is reached through first',
      "'let v = p as [*]mut u8', then 'v[..n] = 0'", 'export memory\nfunc zero(p: u32, n: u32) {\n  let v = p as [*]mut u8\n  v[..n] = 0\n}'],
  ]
  for (const [src, says, suggestion, fixed] of cases) {
    test(suggestion, () => {
      const got = messages(src)
      expect(got.some(m => m.includes(says) && m.includes(suggestion))).toBe(true)
      expect(messages(fixed)).toEqual([])
    })
  }

  // The operand is written out, wherever it starts (#655): `«` and `»` are
  // around what the message says to write in another way, which the test does
  const conversions: [string, string, string][] = [
    ['a field', 'type S = (out: u32, n: u32)\ndata a: *[1]S = [(out: «-1:i32 as u32», n: 2)]', '(-1:i32) as u32'],
    ['a later field', 'type S = (n: u32, out: u32)\nfunc f(x: u16) -> S => (n: 2, out: «x:u16 as u32»)', '((x):u16) as u32'],
    ['a field of a constructor', 'type S = (out: u32, n: u32)\nfunc f(x: u16) -> S => S(out: «x as u8 as u32», n: 2)', '(x as u8) as u32'],
    ['a field of an argument', 'type P = (v: u32, w: u32)\nfunc g(p: P) -> u32 => p.v\nfunc f(x: u16) -> u32 => g((v: «x:u16 as u32», w: 2))', '((x):u16) as u32'],
    ['an argument', 'func g(a: u32, v: u32) -> u32 => v\nfunc f(x: u16) -> u32 => g(1, «x as u8 as u32»)', '(x as u8) as u32'],
    ['an argument after a ( in a string', 'func g(a: []u8, v: u32) -> u32 => v\nfunc f(x: u16) -> u32 => g("(", «x as u8 as u32»)', '(x as u8) as u32'],
    ['an element', 'func f(x: u16) -> [2]u32 => [«x:u16 as u32», 1]', '((x):u16) as u32'],
    ['an element repeated', 'func f(x: u16) -> [2]u32 => [«x as u8 as u32»; 2]', '(x as u8) as u32'],
    ['an element of data', 'data d = [1:u32, «-1:i32 as u32»]', '(-1:i32) as u32'],
    ['a def', 'def d = «-1:i32 as u32»', '(-1:i32) as u32'],
    ['a global', 'global g: u32 = «-1:i32 as u32»', '(-1:i32) as u32'],
    ['a let', 'func f(x: u16) -> u32 {\n  let y: u32 = «x as u8 as u32»\n  return y\n}', '(x as u8) as u32'],
    ['a result', 'func f() -> u32 {\n  return «-1:i32 as u32»\n}', '(-1:i32) as u32'],
    ['a condition', 'func f(x: u16) -> u32 {\n  return 1 when «x as u8 as u32» > 3\n  return 2\n}', '(x as u8) as u32'],
    ['a fallback', 'func f(xs: []u32, x: u16) -> u32 => xs[0] ?? «x as u8 as u32»', '(x as u8) as u32'],
    ['an end of a range', 'func f(xs: [*]u8, x: u16) -> []u8 => xs[0..«x:u16 as u32»]', '((x):u16) as u32'],
    ['nested parentheses', 'func f(x: u16) -> u32 => ((«x as u8 as u32» + 1) * 2)', '(x as u8) as u32'],
    ['after an operator', 'func f(x: u32) -> u32 => x * «-1:i32 as u32»', '(-1:i32) as u32'],
    ['a number with an exponent', 'func f() -> u32 => 1 + «5.0e+2:f64 to u32»', '(5.0e+2:f64) to u32'],
    ['a negative number with a point', 'func f() -> i32 => «-1.5:f64 to i32»', '(-1.5:f64) to i32'],
    ['what is subtracted', 'func f(x: u32) -> u32 => x -«1:i32 as u32»', '(1:i32) as u32'],
    ['what is subtracted from a number', 'func f() -> u32 => 5 -«1:i32 as u32»', '(1:i32) as u32'],
    ['a value in parentheses', 'func f(x: u16) -> u32 => «(x + 1) as u8 as u32»', '((x + 1) as u8) as u32'],
    ['a part of a tuple', 'func f(x: u16) -> u32 => «(1:u8, x).1 as u8 as u32»', '((1:u8, x).1 as u8) as u32'],
    ['a call', 'func f(x: u16) -> u32 => 1 + «min(x, 2) as u8 as u32»', '(min(x, 2) as u8) as u32'],
    ['a sizeof', 'func f() -> u32 => «sizeof(u32) as u8 as u32»', '(sizeof(u32) as u8) as u32'],
    ['an if', 'func f(x: u16) -> u32 => «if x > 1 { 1:u8 } else { 2 } as u16 as u32»', '(if x > 1 { 1:u8 } else { 2 } as u16) as u32'],
    ['inside an if', 'func f(x: u16) -> u32 => if x > 1 { «x as u8 as u32» } else { 2 }', '(x as u8) as u32'],
    ['a literal', "func f() -> u32 => «'(' as u8 as u32»", "('(' as u8) as u32"],
    ['a statement after a call', 'func g() { }\nfunc f(x: u16) -> u32 {\n  g()\n  return «(x) as u8 as u32»\n}', '((x) as u8) as u32'],
    ['three conversions', 'func f(x: u16) -> u32 => «x as u8 as u16 as u32»', '((x as u8) as u16) as u32'],
    ['a generic type', 'export memory\nfunc Box(comptime T: type) -> type => *T\nfunc f(x: u64) -> Box(u8) => «x to u32 as Box(u8)»', '(x to u32) as Box(u8)'],
    ['a pointer type first', 'func f(p: *[4]u8) -> u32 => «p as *[2]u8 as u32»', '(p as *[2]u8) as u32'],
  ]
  for (const [name, marked, write] of conversions) {
    test(`one conversion: ${name}`, () => {
      expect(messages(marked.replace(/[«»]/g, ''))[0]?.split('\n').at(-1)).toBe(`a value takes one conversion: write the first in parentheses, ${write}`)
      expect(messages(marked.replace(/«.*»/, () => write))).toEqual([])
    })
  }

  test('a constant part first that would not fit is not suggested', () => {
    expect(messages('func f(x: u32#6) -> u8#10 => x + 200 - 10')).toEqual(['cannot assign u32 to u8#10'])
  })

  test('every operand of a mixed sum that has to change is named', () => {
    expect(messages('func f(a: f64, b: i32, c: i32) -> f64 => a + b + a + c')).toEqual([
      'an integer never becomes a float implicitly: write b to f64',
      'an integer never becomes a float implicitly: write c to f64',
    ])
  })
})

// #599: within saturates to the 32- or 64-bit type, and its range was claimed
describe('within a ranged type is refused, with the saturation to write', () => {
  const errs = (src: string) => typecheck(parse(src).module!, { source: src }).errors.map(e => e.message)
  const refused = (target: string, shown: string, fix: string, from = 'f64') =>
    `x within ${target} on an ${from} has no wasm instruction: saturate to ${fix.includes('u64') ? 'u64' : 'u32'}, then to ${shown}'s range, ${fix}`

  test('each target, whose fix compiles', () => {
    const cases: [target: string, fix: string][] = [
      ['u32#8', 'min(x within u32, 7)'],
      ['u32#1', 'min(x within u32, 0)'],
      ['u64#8', 'min(x within u64, 7)'],
      ['u8#8', 'min(x within u32, 7) as u8#8'],
      ['u16#300', 'min(x within u32, 299) as u16#300'],
      ['Slot', 'min(x within u32, 7)'],
    ]
    for (const [target, fix] of cases) {
      for (const from of ['f32', 'f64']) {
        const of = (value: string) => errs(`type Slot = u32#8\nfunc f(x: ${from}) -> ${target} => ${value}`)
        expect(of(`x within ${target}`)).toEqual([refused(target, target, fix, from)])
        expect(of(fix)).toEqual([])
      }
    }
    for (const whole of ['i32', 'u32', 'i64', 'u64']) expect(errs(`func f(x: f64) -> ${whole} => x within ${whole}`)).toEqual([])
  })

  test('a range with a name in it is said as it is written', () => {
    const generic = (target: string, value: string) => errs(`func f(comptime n: u32, x: f64) -> ${target} => ${value}\nexport func g(x: f64) -> ${target.split('#')[0]} => f(5, x) + f(6, x)`)
    for (const [target, fix] of [['u32#n', 'min(x within u32, n - 1)'], ['u32#(n + 1)', 'min(x within u32, (n + 1) - 1)'], ['u8#n', 'min(x within u32, n - 1) as u8#n']]) {
      const messages = generic(target, `x within ${target}`)
      expect(messages.length).toBeGreaterThan(0)
      for (const message of messages) expect(message).toContain(`, ${fix}`)
      expect(generic(target, fix)).toEqual([])
    }
    const classed = (value: string) => errs(`func f(comptime T: float, x: T) -> u32#8 => ${value}\nexport func g(x: f64) -> u32 => f(x)`)
    expect(classed('x within u32#8')).toEqual(["cannot cast T to u32#8 where T is f32: saturate to u32, then to u32#8's range, min(x within u32, 7)"])
    expect(classed('min(x within u32, 7)')).toEqual([])
  })
})
