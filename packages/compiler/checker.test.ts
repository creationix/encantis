/** biome-ignore-all lint/style/noNonNullAssertion: this is a test, it's fine */
import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import { concretizeType, isConcreteType, typecheck, typecheckProgram, typeKey, type TypeCheckResult } from './checker'
import { parse } from './parser'
import { parseType as parseTypeLib } from './type-lib'
import {
  comptimeFloat,
  comptimeInt,
  comptimeList,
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

    test('let infers i64 for large comptime int', () => {
      const result = checkModule(`
        func main() {
          let big = 9999999999
        }
      `)
      expect(result.errors).toHaveLength(0)
      const offset = result.symbolDefOffsets.get('big')
      if (offset !== undefined) {
        const type = result.types.get(typeKey(offset, 'IdentPattern'))
        expect(type).toBeDefined()
        expect(typeToString(type!)).toBe('i64')
      }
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

  describe('comptime list behavior', () => {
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
        // Outer: comptime_array of 2 elements, inner: *[5]u8 pointer to 5-byte string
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
        // Outer: comptime_array of 2 elements, inner: *[5]u8 pointer to 5-byte string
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

    // Integer to float: only when the mantissa holds every value
    ['f32', 'i8', true],
    ['f32', 'u16', true],
    ['f32', 'i32', false], // 24-bit mantissa
    ['f64', 'i32', true],
    ['f64', 'u32', true],
    ['f64', 'i64', false], // 53-bit mantissa
    ['f64', 'u64', false],
    ['i32', 'f32', false], // never the other way
    ['f32', 'int(16777216)', true],
    ['f32', 'int(16777217)', false],
    ['f64', 'int(9007199254740992)', true],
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

// === concretizeType Tests ===

describe('concretizeType', () => {
  describe('comptime_int', () => {
    test('converts to i32 by default', () => {
      const type = comptimeInt(42n)
      const result = concretizeType(type)
      expect(result.kind).toBe('primitive')
      expect((result as { kind: 'primitive'; name: string }).name).toBe('i32')
    })

    test('converts to i64 when specified', () => {
      const type = comptimeInt(42n)
      const result = concretizeType(type, { defaultInt: 'i64', defaultFloat: 'f64' })
      expect(result.kind).toBe('primitive')
      expect((result as { kind: 'primitive'; name: string }).name).toBe('i64')
    })

    test('preserves comptime value info by replacing with concrete type', () => {
      const type = comptimeInt(9999999999n)
      const result = concretizeType(type)
      // Value is lost, but type is concrete
      expect(result.kind).toBe('primitive')
    })

    test('past an i32 is an i64, as a variable of it is', () => {
      // A literal left with no type of its own is emitted in this type, and
      // the variable it starts in the checker's default (i64), not a u32.
      for (const value of [2147483648n, 3000000000n, 4294967295n, 9223372036854775808n, 18446744073709551615n]) {
        expect(concretizeType(comptimeInt(value))).toEqual(primitive('i64'))
      }
      expect(concretizeType(comptimeInt(-2147483649n))).toEqual(primitive('i64'))
    })
  })

  describe('comptime_float', () => {
    test('converts to f64 by default', () => {
      const type = comptimeFloat(3.14)
      const result = concretizeType(type)
      expect(result.kind).toBe('primitive')
      expect((result as { kind: 'primitive'; name: string }).name).toBe('f64')
    })

    test('converts to f32 when specified', () => {
      const type = comptimeFloat(3.14)
      const result = concretizeType(type, { defaultInt: 'i32', defaultFloat: 'f32' })
      expect(result.kind).toBe('primitive')
      expect((result as { kind: 'primitive'; name: string }).name).toBe('f32')
    })
  })

  describe('comptime_list', () => {
    test('converts to pointer to inferred-length array with concretized element', () => {
      // comptimeList takes an array of element types
      const type = comptimeList([comptimeInt(1n), comptimeInt(2n)])
      const result = concretizeType(type)
      expect(result.kind).toBe('pointer')
      const ptr = result as {
        kind: 'pointer'
        pointee: {
          kind: 'array'
          element: { kind: 'primitive'; name: string }
          sizes: Array<number | '_' | '!' | '?'> | null
        }
      }
      expect(ptr.pointee.kind).toBe('array')
      expect(ptr.pointee.sizes).toEqual(['_']) // *[_]T - pointer to inferred length array
      expect(ptr.pointee.element.kind).toBe('primitive')
      expect(ptr.pointee.element.name).toBe('i32')
    })

    test('empty list defaults to i32 element type with inferred size', () => {
      const type = comptimeList([])
      const result = concretizeType(type)
      expect(result.kind).toBe('pointer')
      const ptr = result as {
        kind: 'pointer'
        pointee: {
          kind: 'array'
          element: { kind: 'primitive'; name: string }
          sizes: Array<number | '_' | '!' | '?'> | null
        }
      }
      expect(ptr.pointee.sizes).toEqual(['_']) // *[_]T - pointer to inferred length array
      expect(ptr.pointee.element.name).toBe('i32')
    })
  })

  describe('primitives', () => {
    test('leaves i32 unchanged', () => {
      const type = primitive('i32')
      const result = concretizeType(type)
      expect(result).toEqual(type)
    })

    test('leaves f64 unchanged', () => {
      const type = primitive('f64')
      const result = concretizeType(type)
      expect(result).toEqual(type)
    })

    test('leaves bool unchanged', () => {
      const type = primitive('bool')
      const result = concretizeType(type)
      expect(result).toEqual(type)
    })
  })

  describe('tuple', () => {
    test('concretizes all fields', () => {
      const type = tuple([field('x', comptimeInt(1n)), field('y', comptimeFloat(2.0))])
      const result = concretizeType(type)

      expect(result.kind).toBe('tuple')
      const t = result as {
        kind: 'tuple'
        fields: Array<{ name: string | null; type: { kind: string; name?: string } }>
      }
      expect(t.fields[0].type.kind).toBe('primitive')
      expect(t.fields[0].type.name).toBe('i32')
      expect(t.fields[1].type.kind).toBe('primitive')
      expect(t.fields[1].type.name).toBe('f64')
    })

    test('leaves concrete fields unchanged', () => {
      const type = tuple([field('a', primitive('i32')), field('b', primitive('f64'))])
      const result = concretizeType(type)
      expect(result).toEqual(type)
    })

    test('handles nested tuples', () => {
      const inner = tuple([field('x', comptimeInt(0n))])
      const outer = tuple([field('inner', inner)])
      const result = concretizeType(outer)

      expect(result.kind).toBe('tuple')
      const t = result as {
        kind: 'tuple'
        fields: Array<{ type: { kind: string; fields?: Array<{ type: { kind: string; name?: string } }> } }>
      }
      expect(t.fields[0].type.kind).toBe('tuple')
      expect(t.fields[0].type.fields![0].type.kind).toBe('primitive')
      expect(t.fields[0].type.fields![0].type.name).toBe('i32')
    })
  })

  describe('array', () => {
    test('concretizes element type', () => {
      const type = array(comptimeInt(0n), [10])
      const result = concretizeType(type)

      expect(result.kind).toBe('array')
      const a = result as { kind: 'array'; element: { kind: string; name?: string }; sizes: Array<number | '_' | '!' | '?'> | null }
      expect(a.element.kind).toBe('primitive')
      expect(a.element.name).toBe('i32')
      expect(a.sizes).toEqual([10])
    })

    test('leaves concrete array unchanged', () => {
      const type = array(primitive('u8'), [100])
      const result = concretizeType(type)
      expect(result).toEqual(type)
    })
  })

  describe('pointer', () => {
    test('concretizes pointee type', () => {
      const type = pointer(comptimeInt(0n))
      const result = concretizeType(type)

      expect(result.kind).toBe('pointer')
      const p = result as { kind: 'pointer'; pointee: { kind: string; name?: string } }
      expect(p.pointee.kind).toBe('primitive')
      expect(p.pointee.name).toBe('i32')
    })

    test('leaves concrete pointer unchanged', () => {
      const type = pointer(primitive('u8'))
      const result = concretizeType(type)
      expect(result).toEqual(type)
    })
  })

  describe('func', () => {
    test('concretizes params and returns', () => {
      const type = func([field('x', comptimeInt(0n))], [field(null, comptimeFloat(0))])
      const result = concretizeType(type)

      expect(result.kind).toBe('func')
      const f = result as {
        kind: 'func'
        params: Array<{ type: { kind: string; name?: string } }>
        returns: Array<{ type: { kind: string; name?: string } }>
      }
      expect(f.params[0].type.kind).toBe('primitive')
      expect(f.params[0].type.name).toBe('i32')
      expect(f.returns[0].type.kind).toBe('primitive')
      expect(f.returns[0].type.name).toBe('f64')
    })
  })

  describe('void', () => {
    test('leaves void unchanged', () => {
      const result = concretizeType(VOID)
      expect(result).toEqual(VOID)
    })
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

  test('comptime_list is not concrete', () => {
    expect(isConcreteType(comptimeList([primitive('i32')]))).toBe(false)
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

  test('respects custom options', () => {
    const code = `func test() => 42`
    const parseResult = parse(code)
    const checkResult = typecheck(parseResult.module!, { defaultInt: 'i64', defaultFloat: 'f32' })

    // Check that the integer literal was concretized to i64
    let foundI64 = false
    for (const [, type] of checkResult.exprTypes) {
      if (type.kind === 'primitive' && type.name === 'i64') {
        foundI64 = true
        break
      }
    }
    expect(foundI64).toBe(true)
  })
})

describe('globals', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)

  test('an initializer is a constant the compiler can work out', () => {
    const result = checkModule(`
      def page = 64 * 1024
      data table = [1:u8, 2, 3]
      global size: u32 = 4 * page
      global ratio: f64 = 3 / 2.0
      global count: i64 = table.len
      global wide: f64 = 5:i32
      global mask: u8 = ~0 << 4
      global base: [*]u8 = table
      global name: [*]u8 = "name"
    `)
    expect(result.errors).toEqual([])
    // The values go to codegen by initializer, in the order written.
    expect([...result.constants.values()].slice(0, 5)).toEqual([
      { kind: 'int', value: 262144n },
      { kind: 'float', value: 1.5 },
      { kind: 'int', value: 3n },
      { kind: 'int', value: 5n },
      // As a u8 holds it.
      { kind: 'int', value: 240n },
    ])
  })

  test('a constant is worked out in its type, as it would be at run time', () => {
    const result = checkModule(`
      def half = 7 / 2
      global real: f64 = 7 / 2
      global third: f32 = 1 / 3
      global named: f64 = half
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
    expect(result.errors).toEqual([])
    expect([...result.constants.values()]).toEqual([
      // A register of constants is of the type it is used at: 7 / 2 is 3.5
      // where a float is wanted, and a def is its expression written there.
      { kind: 'float', value: 3.5 },
      { kind: 'float', value: Math.fround(1 / 3) },
      { kind: 'float', value: 3.5 },
      { kind: 'int', value: 3n },
      // Typed arithmetic is exact, and fits its register's type (2.10, 3.3).
      { kind: 'int', value: 255n },
      { kind: 'int', value: 4294967295n },
      { kind: 'int', value: 1n },
      // A shift, of a wide integer too.
      { kind: 'int', value: 256n },
      { kind: 'int', value: -4n },
      { kind: 'int', value: 1n },
      // (two f32 values given to an f64 are added as f64s, as variables are)
      { kind: 'float', value: Math.fround(0.1) + Math.fround(0.2) },
      { kind: 'int', value: 1099511627776n },
    ])
  })

  test('a typed constant never overflows its register (2.10, 3.3)', () => {
    // (a literal with its type is a value of it: the sum is an i32 one)
    expect(errs(`global byte: i32 = 200:u8 + 100:u8`)).toEqual([])
    expect(errs(`global byte: u8 = 200:u8 + 100:u8`)).toEqual(['cannot assign int(300) to u8'])
    expect(errs(`global word: u64 = 0xFFFFFFFF:u32 + 1`)).toEqual([])
    expect(errs(`global word: u32 = 0xFFFFFFFF:u32 + 1`)).toEqual(['cannot assign int(4294967296) to u32'])
    expect(errs(`global under: u32 = (7:u32 - 9:u32) / 2`)).toEqual(['cannot assign int(-2) to u32'])
    expect(errs(`global ones: u32 = ~0:u32\nglobal top: u32 = 1:u32 << 31`)).toEqual([])
  })

  test('a division that traps at run time is not a constant', () => {
    const message = 'global initializer must be a compile-time constant'
    expect(errs(`global g: i32 = (-2147483648):i32 / -1`)).toEqual(['cannot assign int(2147483648) to i32'])
    expect(errs(`global g: i32 = 1 / 0`)).toEqual([message])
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
    const result = checkModule(`
      def k = 7
      global same: u32 = 5 as u32
      global bits: u32 = -1 as u32
      global wide: i64 = k as i64
      global byte: u8 = 300 as u8
      global small: i8 = 200 as i8
      global whole: i32 = 2.9 as i32
      global down: i32 = -2.9 as i32
      global real: f64 = k as f64
      global single: f64 = (0.1 as f32) as f64
      global nearest: f32 = 9007199791611905 as f32
      global flag: u8 = true as u8
      global again: i64 = (-1 as u8) as i64
    `)
    expect(result.errors).toEqual([])
    expect([...result.constants.values()]).toEqual([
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
    const message = 'global initializer must be a compile-time constant'
    const table = 'data table = mut [1:i32, 2, 3, 4]\n'
    expect(errs(`${table}
      global words: [*]i32 = table as [*]i32
      global bytes: [*]mut u8 = table as [*]mut u8
      global start: u32 = table as u32
      global name: [*]u8 = "name" as [*]u8
      global fixed: *mut i32 = 4096 as *mut i32
    `)).toEqual([])
    // Cut down or widened, it's a value only the laid-out module has.
    expect(errs(`${table}global low: u8 = table as u8`)).toEqual([message])
    expect(errs(`${table}global wide: u64 = table as u64`)).toEqual([message])
  })

  test('a float cast to an integer it does not fit is not a constant', () => {
    const message = 'global initializer must be a compile-time constant'
    expect(errs(`global g: u32 = -1.5 as u32`)).toEqual([message])
    expect(errs(`global g: i32 = 3000000000.0 as i32`)).toEqual([message])
    expect(errs(`global g: u32 = -0.5 as u32\nglobal h: u32 = 3000000000.0 as u32`)).toEqual([])
  })

  test('a tuple or struct of constants is a constant too', () => {
    const size = 'type Size = (w: i32, h: i32)\n'
    const message = 'global initializer must be a compile-time constant'
    expect(errs(`${size}global size: Size = Size(3, 4)\nglobal span: (i32, i32) = (1 + 2, 4)\nglobal view: []u8 = (0 as [*]u8, 0)`)).toEqual([])
    expect(errs(`${size}func one() -> i32 => 1\nglobal size: Size = Size(one(), 4)`)).toEqual([message])
    expect(errs(`global a: i32 = 1\nglobal pair: (i32, i32) = (a, 2)`)).toEqual([message])
  })

  test('each part of a tuple, struct or array of constants has its value', () => {
    const result = checkModule(`
      type Size = (w: i32, h: f64)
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
      expect(errs(`b.${type}[0] = 1`, 'b: [*]mut u8')).toEqual([])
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
    expect(typeOf('view(Spot, s)', 's: []u8')).toBe('[](c: i32, di: i32)')
    expect(typeOf('view([2]u16, p)', 'p: *mut [3]u32')).toBe('*mut [3][2]u16')
    expect(typeOf('view((u8, u8, u8), p)', 'p: *[2]u32')).toBe('*[2](u8, u8, u8)')
    // An index of a view of a fixed extent is checked as any index
    expect(view('return p.u32[i]', 'p: *[8]u8, i: u32')).toEqual(["runtime index on *[2]u32 requires 'if let' or '??' (no optional type for u32)"])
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
      'index type u32#3 may exceed *[2][3]i32 bounds (max index 2 >= 2) — narrow the index range to fit',
    ])
    expect(errs('let a = grid[2][0]')).toEqual(['index 2 out of bounds for *[2][3]i32'])
  })

  test('an unproven row index is resolved where the row is taken', () => {
    expect(errs('let r = rows[i][0]', 'i: u32')).toEqual([
      "runtime index on [][2]i32 requires 'if let' or '??' (no optional type for [2]i32)",
    ])
    // ?? and if let resolve the index they are given, not the row it is taken from.
    expect(errs('let r = grid[i][0] ?? 0', 'i: u32')).toEqual([
      "runtime index on *[2][3]i32 requires 'if let' or '??' (no optional type for [3]i32)",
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
    expect(errs('let n = grid.len\nlet i: u32 = 0\nlet b = i < n\nlet s: i8 = grid.len', 's8: []u16')).toEqual([
      'cannot assign u32 to i8',
    ])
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
      'argument 1: cannot assign [3]i32 to *[3]i32',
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
    expect(errs('let r = names[i]', 'i: u32')).toEqual(["runtime index on [][]u8 requires 'if let' or '??'"])
    expect(errs('let r = ps[i]', 'i: u32')).toEqual(["runtime index on *mut [2]*i32 requires 'if let' or '??'"])
    expect(errs('let n = names[i].len', 'i: u32')).toEqual(["runtime index on [][]u8 requires 'if let' or '??'"])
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
      'writing to an element of a slice needs its index checked: use if let on its address (&s[i])',
    ])
    expect(errs('if let p = &s[i] { p.* = t }', 's: []mut []u8, i: u32, t: []u8')).toEqual([])
    // An element that has no optional type is written the same way: the
    // message is about the write, which no ?? can resolve.
    const slice = 'writing to an element of a slice needs its index checked: use if let on its address (&s[i])'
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
      "runtime index on *mut [2][3]u8 requires 'if let' or '??' (no optional type for [3]u8)",
    ])
    expect(errs('if let p = &s[i] { p.* = 1 }\nb[i & 15] = 1', 's: []mut u8, b: *mut [16]u8, i: u32')).toEqual([])
  })

  test("a slice's length is only known at run time: a constant index is not proven either", () => {
    const constant = (k: number, type: string, why: string) =>
      `index ${k} on ${type} requires 'if let' or '??': a slice's length is only known at run time (${why})`
    expect(errs('let a = s[0]', 's: []u8')).toEqual([constant(0, '[]u8', 'no optional type for u8')])
    expect(errs('let a = rows[1][0]', 'rows: [][2]i32')).toEqual([constant(1, '[][2]i32', 'no optional type for [2]i32')])
    expect(errs('s[0] = 1', 's: []mut u8')).toEqual(['writing to an element of a slice needs its index checked: use if let on its address (&s[i])'])
    expect(errs('let a = names[0]')).toEqual(["index 0 on [][]u8 requires 'if let' or '??': a slice's length is only known at run time"])
    expect(errs('let a = s[0] ?? 0\nif let b = s[2] { }\nlet c = s.ptr[0]', 's: []u8')).toEqual([])
  })

  test('a *[!]T is not indexed; what has no length is not checked', () => {
    expect(errs('let a = z[i]', 'z: *[!]i32, i: u32')).toEqual(['cannot index *[!]i32: loop over it (for x in z), or make it a slice with cstr(z)'])
    expect(errs('let a = cstr(z)[1] ?? 0\nlet n = cstr_len(z)', 'z: *[!]i32')).toEqual([])
    expect(errs('let r = m[0][1] ?? 0\nlet s = m[i]', 'm: *[2][3]u8, i: u32')).toEqual([
      "runtime index on *[2][3]u8 requires 'if let' or '??' (no optional type for [3]u8)",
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
    expect(errs('let a = ps[j]', 'j: u32#3')).toEqual(["runtime index on *mut [2]*i32 requires 'if let' or '??'"])
    // One that can't is resolved where it is taken, if let and ?? checking it.
    expect(errs('let a = bytes[j] ?? 0\nif let b = bytes[j] { }', 'j: u32#5')).toEqual([])
    // Elsewhere the range was what was meant to prove it.
    expect(errs('let a = bytes[j]', 'j: u32#5')).toEqual([
      'index type u32#5 may exceed *mut [4]u8 bounds (max index 4 >= 4) — narrow the index range to fit',
    ])
  })
})

describe('arrays where a pointer is wanted', () => {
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
    expect(errs('type E = (name: [!]u8, n: u32)\ndata t: *[2][!]u8 = ["a", "b"]\nfunc f() -> u32 => sizeof([!]u8)')).toEqual([
      '[!]u8 is a terminated array, held as its pointer: write *[!]u8',
      '[!]u8 is a terminated array, held as its pointer: write *[!]u8',
      '[!]u8 is a terminated array, held as its pointer: write *[!]u8',
    ])
  })

  test('the elements of a literal for a *[N]T are its elements, not arrays or strings', () => {
    expect(errs(`${prelude}func f() -> i32 => sum(&[[1, 2, 3], [4, 5, 6], [7, 8, 9]])`)).toEqual([
      'argument 1: cannot assign [3]i32 to i32', 'argument 1: cannot assign [3]i32 to i32', 'argument 1: cannot assign [3]i32 to i32',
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
  // (a literal whose numbers have no type names the type wanted, typed)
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
    expect(errs('func f() -> [*]mut u8 => &[]')).toEqual([cell('[]', '[*]mut u8')])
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
    expect(errs('func z(comptime T: num) -> *mut T => mut 0\nfunc g() -> u32 => z(u32).*')).toEqual([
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
      `argument 1: ${cell('[1, 2]', '*mut [2]i32', true)}`,
      `argument 1: ${cell('(1, 2)', '*mut Pt', true)}`,
      `argument 1: ${cell('1', '*mut u32', true)}`,
      `argument 1: ${cell('[1, 2]', '*mut [2]i32', true)}`,
      'argument 1: cannot assign (int(1), int(2)) to *mut Pt: a writable cell is declared, `data name = mut (1, 2)`, and used by its name',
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
      "data 'p' is laid out at compile time: its values must be constants",
    ])
    // and elsewhere it is a cell all the same
    expect(errs('func f() -> u32 {\n  let p = &mut "abc"\n  return p.len\n}')).toEqual([mutCell('mut "abc"')])
  })
})

describe('what a literal error says, wherever the literal is', () => {
  const errs = (source: string) => checkModule(source).errors.map(e => e.message)
  // (a literal whose numbers have no type names the type wanted, typed)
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
    expect(errs('data d: *[4]bool = [true; 4]\ndata e: []bool = [[true], [false]]')).toEqual([])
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
    expect(errs('data d: []u32 = [[1, 2], ["abc"]]')).toEqual([among('u32')])
    expect(errs('data d: []u32 = [("abc")]')).toEqual([among('u32')])
    expect(errs('data d: [][]u16 = ["ab", [1, 2]]')).toEqual([assign('[]u16')])
    expect(errs('data d: [][]u32 = [["abc"], [1, 2]]')).toEqual([among('u32')])
    expect(errs('data d: *[2][]u32 = ["abc", "de"]')).toEqual([assign('[]u32'), assign('[]u32')])
    // A struct inside a nested literal is checked as any struct is.
    expect(errs('data d: []Pt = [[(1, 2)], [(3, 4)]]')).toEqual([])
    expect(errs('data d: []Pt = [[("abc", 1)]]')).toEqual(['cannot assign *[3]u8 to i32'])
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
    expect(errs('data z: *mut [4]u8 = mut [0; 4]\ndata w: []f32 = [1; 2]\ndata t: []u32 = [7:u8; 3]\ndata b: []bool = [true; 2]\ndata p: []Pt = [(1, 2); 2]')).toEqual([])
  })

  test('a value known at run time widens to the element type or is an error', () => {
    const result = checkModule('func f(n: i32) -> i64 { let d: *[3]i64 = &[n; 3]\n return d[2] }')
    expect(result.errors).toEqual([])
    const widened = [...result.coercions].find(([expr]) => expr.kind === 'IdentExpr' && expr.name === 'n')
    expect(widened && typeToString(widened[1])).toBe('i64')
    expect(errs('func take(s: []f64) -> u32 => s.len\nfunc f(n: i32) -> u32 => take(&[n; 3])')).toEqual([])
    expect(errs('func f(n: i32) -> u8 { let d: *[3]u8 = [n; 3]\n return d[2] }')).toEqual(['cannot assign i32 to u8'])
    expect(errs('func f(x: f64) -> u32 { let d: []i32 = [x; 3]\n return d.len }')).toEqual(['cannot assign f64 to i32'])
  })

  test('so do the elements of a literal inside another', () => {
    expect(errs('data d: [][]u32 = [[true, false], [3, 4]]')).toEqual(['cannot assign bool to u32', 'cannot assign bool to u32'])
    expect(errs('data d: [][]u32 = [[1.5, 2], [3, 4]]')).toEqual(['cannot assign float(1.5) to u32'])
    expect(errs('data d: *[2][2]u32 = [[1.5; 2], [3, 4]]')).toEqual(['cannot assign float(1.5) to u32'])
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
      global lanes: []Lane = (0 as [*]Lane, 0)
      global rows: [][]i32 = (0 as [*][]i32, 0)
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
    expect(errs('let s: []i32 = (p, n)\nlet t: []i32 = (m, b)\nlet u: []mut i32 = (m, i)\nlet z: []i32 = (0 as [*]i32, 0)')).toEqual([])
    // Only as makes an address of a number.
    expect(errs('let z: []i32 = (64, 2)')).toEqual(["slice pointer: cannot assign int(64) to [*]i32: only 'as' makes an address of a number (64 as [*]i32)"])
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
    expect(errs('data lists: [][]i32 = [(64 as [*]i32, 3), [1, 2], ((0 as [*]i32, 0))]')).toEqual([])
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

  test('a block body with an unnamed result must return', () => {
    expect(errs(`func f(x: i32) -> i32 { let y = x }`)).toContain("function 'f' can reach its end without returning a value")
    expect(errs(`func f(x: i32) -> i32 {
      return 1 when x > 0
    }`)).toContain("function 'f' can reach its end without returning a value")
  })

  test('a bare return needs a value when the result is unnamed', () => {
    expect(errs(`func sign(x: i32) -> i32 {
      if x < 0 { return }
      return 1
    }`)).toEqual(['return needs a value: the function returns i32'])
    expect(errs(`func f(x: i32) -> (i32, f64) {
      return when x < 0
      return (x, 1.0)
    }`)).toEqual(['return needs a value: the function returns (i32, f64)'])
  })

  test('a bare return is fine with no result or named results', () => {
    expect(errs(`func f(x: i32) { return when x < 0 }`)).toEqual([])
    expect(errs(`func f(x: i32) -> (r: i32) {
      r = 1
      if x < 0 { return }
      r = 2
    }`)).toEqual([])
    expect(errs(`func divmod(a: u32, b: u32) -> (q: u32, r: u32) {
      return when b == 0
      q = a / b
      r = a % b
    }`)).toEqual([])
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
    }`)).toContain("function 'f' can reach its end without returning a value")
  })

  test('a loop that can break can reach the end', () => {
    expect(errs(`func f(x: i32) -> i32 {
      loop {
        break when x > 10
      }
    }`)).toContain("function 'f' can reach its end without returning a value")
  })

  test('named results and void functions need no return', () => {
    expect(errs(`func f(x: i32) -> (r: i32) { r = x }`)).toEqual([])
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
      func a(r: f64, n: i32) -> f64 => r * n
      func b(n: i32, r: f64) -> bool => n < r
      func c(x: u8, y: i16, z: i64) -> i64 => x + y + z
      func d(x: f32, y: f64) -> f64 => x / y
      func e(x: u32, y: i64) -> bool => x == y
      func f(x: f32, n: u16) -> f32 => x - n
    `)).toEqual([])
  })

  test('the checker records each widening for codegen', () => {
    const result = checkModule(`func f(a: i32, b: i64) -> i64 => a + b`)
    const widened = [...result.coercions].map(([expr, type]) => [expr.kind === 'IdentExpr' ? expr.name : expr.kind, typeToString(type)])
    expect(widened).toEqual([['a', 'i64']])
  })

  test('a name and a type after `(` or `,` is the name given the type; a value names a field', () => {
    const tuple = (src: string) => {
      const result = checkModule(src)
      expect(result.errors.map((e) => e.message)).toEqual([])
      const t = [...result.exprTypes].find(([e]) => e.kind === 'TupleExpr')
      return t && typeToString(t[1])
    }
    expect(tuple('func g(c: u8) -> u64 {\n let t = (c:u64, 1)\n return t.0\n}')).toBe('(u64, i32)')
    // (a capitalised name, by what it names: a type, or a variant)
    expect(tuple('type Index = u64\nfunc g(c: u8) -> u64 {\n let t = (c: Index, 1)\n return t.0\n}')).toBe('(u64, i32)')
    expect(tuple('enum Color { Red, Green }\nfunc g() -> bool {\n let t = (c: Red, n: 1)\n return t.c == Green\n}')).toBe('(c: Color, n: i32)')
    expect(errs('func g(x: u32) -> u32 => x\nfunc f(b: u8) -> u32 => g(b:u32)')).toEqual([])
    // (a name in parentheses takes it as well, and so does a negation in them)
    expect(errs('func g(x: u32) -> u32 => x\nfunc f(b: u8) -> u32 => g(((b)):u32) + g((b):u32)\nfunc h(x: i32) -> i64 => (-x):i64')).toEqual([])
    // (names given types are a struct where a type is wanted)
    expect(errs('func size(comptime T: type) -> u32 => sizeof(T)\nfunc f() -> u32 => size((at: u8, n: u32)) + size((p: []u8))')).toEqual([])
  })

  test('integer types neither of which holds the other meet at the least that holds both', () => {
    // (the operands are a register of the join of their types: 3.3)
    const typeOf = (src: string) => {
      const result = checkModule(src)
      expect(result.errors).toEqual([])
      const sum = [...result.exprTypes].find(([e]) => e.kind === 'BinaryExpr' && e.op === '+')
      return sum && typeToString(sum[1])
    }
    expect(typeOf(`func f(a: u32, b: i32) -> bool => a + b > 0`)).toBe('i64')
    expect(typeOf(`func f(a: i8, b: u8) { let x = a + b }`)).toBe('i16')
    expect(errs(`func f(a: i32, b: u32) -> bool => a < b`)).toEqual([])
    // (an integer and a float meet at the float that holds the integer: an
    // i32 and an f32 at an f64; with none, a cast)
    expect(errs(`func f(a: u64, b: i64) -> bool => a + b > 0`)).toEqual(["mismatched operands for '+': u64 and i64 (cast one side explicitly)"])
    expect(errs(`func f(a: i32, b: f32) -> bool => a == b`)).toEqual([])
    expect(typeOf(`func f(a: i32, b: f32) { let x = a + b }`)).toBe('f64')
    expect(errs(`func f(a: i64, b: f64) { let x = a * b }`)).toEqual(["mismatched operands for '*': i64 and f64 (cast one side explicitly)"])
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
    expect(errs(`func f() { let x: f32 = 7 % 2 }`)).toEqual([])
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
    expect(errs('func f(w: u64) -> u64 => 1 << w')).toEqual([])
    expect(errs('func f(v: u16, h: u64) -> u16 => v << h')).toEqual([])
    expect(errs('func f(a: u8, b: u64) -> u8 {\n let w: u8 = a\n w = w << b\n return w\n}')).toEqual([])
    expect(errs('func f(i: u32) -> u32 => ~(1 << (i & 31))')).toEqual([])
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
      let a: f32 = 1.0 + 42
      let b: f32 = 1.0 + 16777216
      let c: f64 = 1 + 2
      let d: i64 = 2 * (3 + 4)
    }`)).toEqual([])
    expect(errs(`func f() { let z: f32 = 1.0 + 16777217 }`)).toEqual(['cannot assign int(16777217) to f32'])
    expect(errs(`func f() { let z: u8 = 200 + 100 }`)).toEqual(['cannot assign int(300) to u8'])
    expect(errs(`func f(n: i32) -> i32 => n * 1.5`)).toEqual(['cannot assign f64 to i32'])
  })

  test('a complement of a constant fits the unsigned types its operand fits', () => {
    expect(errs(`func f(x: u32, y: u8, z: u64, w: u128) {
      let a = x & ~3
      let b: u32 = ~0
      let c = y & ~1
      let d = z & ~0xff
      let e: u8 = ~0 << 4
      let g = x == ~0
      let h = w ^ ~0
      x &= ~7
    }`)).toEqual([])
    expect(errs(`func f() { let a: u8 = ~300 }`)).toEqual(['cannot assign int(300) to u8'])
    // A complement is a number of its register's type, as `let v = ~0` is,
    // and arithmetic on it is exact there.
    expect(errs(`func f() { let a: u32 = ~0 - 1 }`)).toEqual([])
    expect(errs(`func f() { let a: u32 = ~0 + 1 }`)).toEqual(['cannot assign int(4294967296) to u32'])
    expect(errs(`func f() -> u64 => max(min(2, 255), ~(-65535))`)).toEqual(['cannot assign int(-65535) to u64'])
    expect(errs(`func f() -> u64 {\n let v = -65535\n return max(min(2, 255), ~v)\n}`)).toEqual(['cannot assign int(-65535) to u64'])
    expect(errs(`func f(x: u32) -> u32 => x & -4`)).toEqual(['cannot assign int(-4) to u32'])
    // A range is a bound on the value, not a width.
    expect(errs(`func f() { let i: u32#8 = ~3 }`)).toEqual(['cannot assign int(-4) to u32#8'])
    // an integer constant's complement is an integer, -4, which meets the f64 as -4.0
    expect(errs(`func f(x: f64) -> f64 => x * ~3`)).toEqual([])
  })

  test('a range comes only from a constant whose value is known', () => {
    const index = (expr: string) => errs(`data t = [0:u8; 16]\nfunc f(x: u32, c: bool, k: i32) -> u8 => t[${expr}]`)
    const unproven = ["runtime index on *[16]u8 requires 'if let' or '??' (no optional type for u8)"]
    expect(index('x >> 28')).toEqual([])
    expect(index('x & (3 | 12)')).toEqual([])
    expect(index('x % (4 * 4)')).toEqual([])
    // An if of constants is a constant with no one value: x >> 1 isn't
    // below 16 because x >> 28 is.
    expect(index('x >> (if c { 1 } else { 28 })')).toEqual(unproven)
    expect(index('x >> (if k == 0 { 28 } else { 0 })')).toEqual(unproven)
    expect(index('x & (if c { 3 } else { 15 })')).toEqual(unproven)
    // ~15 as the u32 it is: 4294967280, which bounds nothing below 16
    expect(index('x & ~15')).toEqual(['index type u32#4294967281 may exceed *[16]u8 bounds (max index 4294967280 >= 16) — narrow the index range to fit'])
    expect(index('x & (~0 & 7 | 16)')).toEqual(['index type u32#24 may exceed *[16]u8 bounds (max index 23 >= 16) — narrow the index range to fit'])
  })

  test('a constant shift count is below the width of the type shifted', () => {
    const index = (type: string, size: number, expr: string) => errs(`data t = [0:u8; ${size}]\nfunc f(x: ${type}) -> u8 => t[${expr}]`)
    const past = (count: number, type: string, width: number) => [`shift count ${count} is not below the width of ${type}, ${width} bits`]
    // A count at or past the width is refused, however it is written, and says nothing more.
    expect(index('u32', 16, 'x >> 32')).toEqual(past(32, 'u32', 32))
    expect(index('u32', 16, 'x >> (16 + 16)')).toEqual(past(32, 'u32', 32))
    expect(index('u32', 16, 'x >> 60')).toEqual(past(60, 'u32', 32))
    expect(index('u32', 16, 'x >> 28')).toEqual([])
    expect(index('u8', 1, 'x >> 8')).toEqual(past(8, 'u8', 8))
    expect(index('u8', 2, 'x >> 7')).toEqual([])
    expect(index('u16', 1, 'x >> 16')).toEqual(past(16, 'u16', 16))
    expect(errs('func f(x: u32) -> u32 => x >>> 32')).toEqual(past(32, 'u32', 32))
    // A rotation keeps every bit: no range.
    const unproven = (size: number) => [`runtime index on *[${size}]u8 requires 'if let' or '??' (no optional type for u8)`]
    expect(index('u32', 16, 'x >>> 28')).toEqual(unproven(16))
    expect(index('u32', 16, 'x <<< 4')).toEqual(unproven(16))
    // 64 bits, and the wide integers.
    const ranged = (type: string, range: number, count: number) => errs(`func f(x: ${type}) { let i: ${type}#${range} = x >> ${count} }`)
    expect(ranged('u64', 16, 60)).toEqual([])
    expect(ranged('u64', 16, 64)).toEqual(past(64, 'u64', 64))
    expect(ranged('u128', 16, 124)).toEqual([])
    expect(ranged('u128', 1, 128)).toEqual(past(128, 'u128', 128))
    expect(ranged('u256', 1, 256)).toEqual(past(256, 'u256', 256))
    // Both constants: the type the shift is used as; x <<= too.
    expect(errs(`func f() -> u32 => 60 >> 34`)).toEqual(past(34, 'u32', 32))
    expect(errs(`func f() -> u64 => 60 >> 34`)).toEqual([])
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[16 >> 32] = 1 }`)).toEqual(past(32, 'u32', 32))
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
    const body = (init: string, update: string, params = 'x: u32') =>
      errs(`data buf = mut [0:u8; 16]\nfunc f(${params}) {\n  let i = ${init}\n  ${update}\n  buf[i] = 1\n}`)
    const over = (result: string, range: string, op: string) => [`cannot assign ${result} to ${range} (the result of '${op}')`]
    expect(body('x & 15', 'i += 1')).toEqual(over('u32#17', 'u32#16', '+='))
    expect(body('x & 3', 'i <<= 3')).toEqual(over('u32', 'u32#4', '<<='))
    expect(body('x & 7', 'i *= 3')).toEqual(over('u32#22', 'u32#8', '*='))
    expect(body('x >> 28', 'i += 1')).toEqual(over('u32#17', 'u32#16', '+='))
    expect(body('x & 15', 'i -= 1')).toEqual(over('u32', 'u32#16', '-='))
    expect(body('x & 15', 'i += k', 'x: u32, k: u32#1')).toEqual(over('u32', 'u32#16', '+='))
    // As the plain assignment says.
    expect(body('x & 15', 'i = i + 1')).toEqual(['cannot assign u32#17 to u32#16'])
    // A result that stays in the range is fine.
    expect(body('x & 15', 'i &= 7\ni >>= 1\ni %= 9\ni += 0')).toEqual([])
    expect(body('x & 15', 'i *= 1\ni >>= 0')).toEqual([])
    // Through a parameter, a copy of a loop variable and an element of a ranged type.
    expect(errs('data buf = mut [0:u8; 16]\nfunc f(i: u32#16) {\n  i += 1\n  buf[i] = 1\n}')).toEqual(over('u32#17', 'u32#16', '+='))
    expect(errs('data buf = mut [0:u8; 16]\nfunc f() {\n  for i in 16 {\n    let j = i\n    j += 1\n    buf[j] = 1\n  }\n}')).toEqual(over('u32#17', 'u32#16', '+='))
    expect(errs('data g = mut [0:u8#4; 4]\nfunc f(k: u32#4) {\n  g[k] += 1\n}')).toEqual(over('u8#5', 'u8#4', '+='))
    // Without a range nothing changes.
    expect(body('x', 'i += 1\ni <<= 3', 'x: u32').filter((e) => e.includes('the result'))).toEqual([])
  })

  test('every step of a constant is exact and has to fit its type', () => {
    const index = (expr: string) => errs(`data t = mut [0:u8; 16]\nfunc f(x: u32) -> u8 => t[${expr}]`)
    const step = ['cannot assign int(0) to u32: one of its steps is int(-1)']
    // As a u32, 0 - 1 is no value: not as a step either, whatever follows it.
    expect(index('(0 - 1) / 268435455')).toEqual(step)
    expect(index('(1 - 2) % 20 + 1')).toEqual(step)
    expect(index('x & ((0 - 1) / 268435455)')).toEqual(step)
    expect(errs(`func f() -> u32 => 2 - 3`)).toEqual(['cannot assign int(-1) to u32'])
    expect(errs(`func f() -> u8 => 100 - 200`)).toEqual(['cannot assign int(-100) to u8'])
    expect(errs(`func f() -> u32 => 5000000000 - 4999999999`)).toEqual(['cannot assign int(1) to u32: one of its steps is int(5000000000)'])
    expect(errs(`func f() -> u32 => 3 - 2`)).toEqual([])
    // A bit pattern is its complement's bits in an unsigned type.
    expect(index('(~0 >> 28) + 1')).toEqual(['index 16 out of bounds for *mut [16]u8'])
    expect(index('~0 >> 28')).toEqual([])
    expect(index('x & (~0 >> 28)')).toEqual([])
    // A range and a count come from the exact value.
    expect(errs(`def n = 8\ndata two = [7:u32, 9]\nfunc f() -> u32 { let t: u32 = 0\n for k in n / 4 { t += two[k] }\n return t }`)).toEqual([])
    expect(errs(`data t = [1:u32, 2, 3]\nfunc f() -> u32 { let s: u32 = 0\n for i in 2 - 3 { s += t[i] }\n return s }`))
      .toEqual(["runtime index on *[3]u32 requires 'if let' or '??' (no optional type for u32)"])
    // A signed type holds -1 as it is: -64 / 4 + 17 is 1.
    expect(errs(`data t = mut [0:u8; 16]\nfunc f(x: i32) -> i32 { let i: i32 = (0 - 64) / 4 + 17\n return i }`)).toEqual([])
    // The default holds the steps of every branch, nested ones too: these
    // are i64s, and no i32 where the variable is used as one.
    const halved = ['cannot assign int(1073741824) to i32: one of its steps is int(2147483648)']
    expect(errs(`func f(c: bool) -> i32 { let v = if c { 2147483647 } else { (2147483647 + 1) / 2 }\n return v }`)).toEqual(halved)
    expect(errs(`func f(c: bool, d: bool) -> i32 { let v = if c { 1 } else { if d { 2 } else { (2147483647 + 1) / 2 } }\n return v }`)).toEqual(halved)
    expect(errs(`func f(c: bool) -> bool { let v = if c { 2147483647 } else { (2147483647 + 1) / 2 }\n return v > 0 }`)).toEqual([])
    // An operand of several values: each value of the whole is computed.
    expect(errs(`func f(c: bool) -> i32 { let v = 1 + (if c { 2147483648 } else { 2147483649 })\n return v }`)).toEqual(['cannot assign int(2147483650) to i32'])
    expect(errs(`func f(c: bool) -> i32 { let v = 2147483647 + (if c { 0 } else { 1 })\n return v }`)).toEqual(['cannot assign int(2147483648) to i32'])
    expect(errs(`func f(c: bool) -> bool { let v = 2147483647 + (if c { 0 } else { 1 })\n return v > 0 }`)).toEqual([])
    expect(errs(`func f(c: bool) -> i32 => 2147483647 + (if c { 0 } else { 1 })`)).toEqual(['cannot assign int(2147483648) to i32'])
    // A computed operand of - or ~ is a step itself; a literal is not (-128 is an i8).
    expect(errs(`func f() -> i32 => -(-2147483648 / -1)`)).toEqual(['cannot assign int(-2147483648) to i32: one of its steps is int(2147483648)'])
    expect(errs(`func f() -> u32 => ~(0 - 1)`)).toEqual(['cannot assign int(-1) to u32'])
    expect(errs(`func f() -> i8 => -128`)).toEqual([])
  })

  test('a range bound or a length is the value its constant has in its type', () => {
    // ~4294967200 is 95 as a u32. As a bare number it is negative, which
    // passed for a bound or a length that fits anything.
    const past = ['range 0..95 is out of bounds for *mut [16]u8']
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[~4294967295..~4294967200] = 1 }`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[0..~4294967200] = 1 }`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() -> []u8 => t[~4294967295..~4294967200]`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[~4294967295..~4294967279] = 1 }`)).toEqual([])
    expect(errs(`data t = mut [0:u8; 16]\ndata s = [0:u8; 128]\nfunc f() { t[..~4294967200] = s[..~4294967200] }`)).toEqual(past)
    expect(errs(`data t = mut [0:u8; 16]\ndata s = [0:u8; 16]\nfunc f() { t[..~0] = s[..16] }`)).toEqual(['range 0..4294967295 is out of bounds for *mut [16]u8', 'cannot copy 16 elements into a range of 4294967295'])
    expect(errs(`data t = mut [0:u8; 16]\nfunc f() { t[..~4294967279] = t[..~4294967279] }`)).toEqual([])
  })

  test('pointer arithmetic takes 32-bit integers', () => {
    expect(errs(`func f(p: [*]u8, n: u32, q: [*]u8) -> bool => p + n < q`)).toEqual([])
    expect(errs(`func f(p: [*]u8, n: i64) { let q = p + n }`)).toEqual(["'+' cannot be applied to [*]u8 and i64"])
    // Slices compare by their address and length
    expect(errs(`func f(a: []u8, b: []u8) -> bool => a == b`)).toEqual([])
    expect(errs(`func f(a: []u8, b: []u8) -> bool => a < b`)).toEqual(["'<' cannot be applied to []u8 and []u8: a slice compares with == and != only"])
  })

  test('an operation is checked at the width its register is decided to be', () => {
    expect(errs(`func f(x: u8) -> u32 => x << 12`)).toEqual([])
    expect(errs(`func f(x: u8) -> u32 => x + 300`)).toEqual([])
    expect(errs(`func f(x: u8) -> u8 => x << 12`)).toEqual(['shift count 12 is not below the width of u8, 8 bits'])
    expect(errs(`func f(x: u64, y: u64) -> u128 => x / y`)).toEqual(["'/' on u128 is not supported yet"])
  })

  test('a type parameter and a type alias are annotations of an argument', () => {
    expect(errs(`func id(comptime T: type, a: T) -> T => a\nfunc g(comptime T: type, a: T) -> T => id(T, a:T)\nexport func f(a: u32) -> u32 => g(u32, a)`)).toEqual([])
    // (the type is the operand next to the name: (a:Index) + b)
    expect(errs(`type Index = u32\nfunc g(x: u32) -> u32 => x\nexport func f(a: u8, b: u8) -> u32 => g(a: Index + b)`)).toEqual([])
  })

  test('an index is an integer of at most 32 bits', () => {
    expect(errs(`func f(p: [*]i32, i: i64) -> i32 => p[i]`)).toEqual(['an index must be an integer of at most 32 bits, not i64'])
    expect(errs(`func f(p: [*]i32, i: u8) -> i32 => p[i]`)).toEqual([])
    // An i32 and a u32 meet at an i64, which no index is: nothing fits both
    const sum = `global w: [*]mut i32 = 0 as [*]mut i32\nfunc f(out: i32, n: u32) -> i32 {\n let s = 0\n for j in n { s += w[out + j] }\n return s\n}`
    expect(errs(sum)).toEqual(["'out + j' needs i64 to hold i32 and u32, but an index is at most 32 bits: cast one of them"])
    expect(errs(`func f(p: []u8, a: i32, b: u32) -> []u8 => p[(a + b)..]`)).toEqual(["'a + b' needs i64 to hold i32 and u32, but a range bound is at most 32 bits: cast one of them"])
    expect(errs(`func f(a: i32, b: u32) { for i in a * b {} }`)).toEqual(["'a * b' needs i64 to hold i32 and u32, but a loop count is at most 32 bits: cast one of them"])
    expect(errs(`func f(p: [*]i32, a: i32, b: u32) -> i32 => p[a + (b as i32)]`)).toEqual([])
    // (and so is a pointer's offset, p + n, p - n, p += n, p -= n)
    expect(errs(`func f(p: [*]u32, x: u32, y: i32) -> u32 => (p + (x + y))[0]`)).toEqual(["'x + y' needs i64 to hold u32 and i32, but an offset is at most 32 bits: cast one of them"])
    expect(errs(`func f(p: [*]u32, x: u32, y: i32) -> u32 {\n let q = p\n q -= x + y\n return q[0]\n}`)).toEqual(["'x + y' needs i64 to hold u32 and i32, but an offset is at most 32 bits: cast one of them"])
    // (an offset caps a variable at 32 bits, as an index does: k is no i64)
    const offset = `func f(p: [*]u32, a: u8, e: i64) -> i64 {\n let q = p\n let k = a\n q += k\n return e + k + q[0]\n}`
    expect(typeAt(checkModule(offset), offset.indexOf('let k') + 4)).toBe('u32')
  })

  test('casts convert between numbers, bools and addresses', () => {
    expect(errs(`func f(a: f64, p: *u8, b: bool) -> i64 => (a as i64) + (p as u32) + (b as u8)`)).toEqual([])
    expect(errs(`func f(a: i32) -> []u8 => a as []u8`)).toEqual(['cannot cast i32 to []u8'])
    expect(errs(`func f(a: []u8) -> u32 => a as u32`)).toEqual(['cannot cast []u8 to u32'])
    // A primitive type has no constructor: the call form is no cast
    expect(errs(`func f(a: i64) -> u32 => u32(a)`)).toEqual(['u32 is a primitive type, which has no constructor: to convert a value write x as u32'])
    expect(errs(`func f(a: u128) -> f64 => a as f64`)).toEqual(['cannot cast u128 to f64: not supported yet'])
  })

  test('a number is not cast to a bool', () => {
    expect(errs(`func f(a: i32) -> bool => a as bool`)).toEqual(['cannot cast i32 to bool: compare it instead (x != 0)'])
    expect(errs(`func f(p: *u8) -> bool => p as bool`)).toEqual(['cannot cast *u8 to bool: compare it instead (x != 0)'])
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
        b += n
        total = n
        a = n
        let p = Pair(n, x)
        let q: (i64, f64) = (n, n)
        return take(n, n)
      }
      func g(c: bool, n: i32, x: f64) -> f64 => if c { n } else { x }
      func h(k: i32, n: i32, big: i64) -> i64 => if k == 0 { n } else { big }
    `)).toEqual([])
  })

  test('narrowing and lossy conversions stay errors', () => {
    expect(errs(`func f(a: i64) -> i32 => a`)).toEqual(['cannot assign i64 to i32'])
    expect(errs(`func f(a: i32) -> f32 => a`)).toEqual(['cannot assign i32 to f32'])
    expect(errs(`func f(a: i64) { let x: f64 = a }`)).toEqual(['cannot assign i64 to f64'])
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
      global g: Wide = ((1, 2))
      func mk(n: i32) -> Point { return (Point(n, 2)) }
      func sum(p: Point) -> i32 => p.x + p.y
      func f(c: bool, p: *mut Point) -> i32 {
        let a: Point = (Point(1, 2))
        let w: Wide = (((1, 2)))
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
      let b = if c { 1 } else { x }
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

  test('branches that are all constants default to a type that holds each of them', () => {
    // v is an i64, as its second branch is, whichever branch comes first,
    // and no i32 where it is used as one.
    expect(errs(`func f(c: bool) -> bool { let v = if c { -2147483648 } else { 2147483648 }\n return v > 0 }`)).toEqual([])
    expect(errs(`func f(c: bool) -> bool { let v = if c { 2147483648 } else { -2147483648 }\n return v > 0 }`)).toEqual([])
    const narrowed = ['cannot assign int(2147483648) to i32']
    expect(errs(`func f(c: bool) -> i32 { let v = if c { -2147483648 } else { 2147483648 }\n return v }`)).toEqual(narrowed)
    expect(errs(`func f(c: bool) -> i32 { let v = if c { 2147483648 } else { -2147483648 }\n return v }`)).toEqual(narrowed)
    expect(errs(`func f(k: i32) -> i32 { let v = if k == 0 { -2147483648 } elif k == 1 { 5 } else { 2147483648 }\n return v }`)).toEqual(narrowed)
    expect(errs(`func f(c: bool, d: bool) -> i32 { let v = if c { -2147483648 } else { if d { 1 } else { 1073741824 * 2 } }\n return v }`)).toEqual(narrowed)
    expect(errs(`func f(c: bool) -> i32 { let v = if c { -2147483648 } else { 2147483647 }\n return v }`)).toEqual([])
    // A constant no i64 holds has no default, 2^63 to 2^64 - 1 too: it would be another number.
    expect(errs(`func f(c: bool) -> i64 { let v = if c { 1 } else { 18446744073709551615 }\n return v }`))
      .toEqual(['cannot assign int(18446744073709551615) to i64'])
    expect(errs(`func f(c: bool) -> i64 { let v = if c { 1 } else { 18446744073709551616 }\n return v }`))
      .toEqual(['cannot assign int(18446744073709551616) to i64'])
    expect(errs(`func f() { let v = 18446744073709551616 }`)).toEqual(['cannot assign int(18446744073709551616) to i64'])
    expect(errs(`func f() { let v = -9223372036854775809 }`)).toEqual(['cannot assign int(-9223372036854775809) to i64'])
    expect(errs(`func f() { let v = 18446744073709551615 }`)).toEqual(['cannot assign int(18446744073709551615) to i64'])
    expect(errs(`func f() { let v = 9223372036854775808 }`)).toEqual(['cannot assign int(9223372036854775808) to i64'])
    expect(errs(`func f() { let v = 1 << 64 }`)).toEqual(['cannot assign int(18446744073709551616) to i64'])
    expect(errs(`global g = 10000000000 * 10000000000`)).toEqual(['cannot assign int(100000000000000000000) to i64'])
    expect(errs(`func f() { let v = 18446744073709551615:u64 }`)).toEqual([])
    // As an f64, an integer branch has to be one exactly.
    expect(errs(`func f(c: bool) -> f64 { let v = if c { 1.5 } else { 3 }\n return v }`)).toEqual([])
    expect(errs(`func f(c: bool) -> f64 { let v = if c { 1.5 } else { 9007199254740993 }\n return v }`))
      .toEqual(['cannot assign int(9007199254740993) to f64'])
  })

  test('constant branches of both signs have to be values of the signed default', () => {
    // An i64 has the bits of 18446744073709551615, but they are its -1:
    // both branches came out the same, with nothing said.
    const past = ['cannot assign int(18446744073709551615) to i64']
    expect(errs(`func f(c: bool) -> i64 { let v = if c { -1 } else { 18446744073709551615 }\n return v }`)).toEqual(past)
    expect(errs(`func f(c: bool) -> i64 { let v = if c { 18446744073709551615 } else { -1 }\n return v }`)).toEqual(past)
    expect(errs(`func f(k: i32) -> i64 { let v = if k == 0 { -1 } elif k == 1 { 18446744073709551615 } else { 0 }\n return v }`)).toEqual(past)
    expect(errs(`func f(c: bool, d: bool) -> i64 { let v = if c { if d { -1 } else { 5 } } else { 18446744073709551615 }\n return v }`)).toEqual(past)
    expect(errs(`func f(c: bool, d: bool) -> i64 { let v = if c { -1 } else { if d { 5 } else { 18446744073709551615 } }\n return v }`)).toEqual(past)
    expect(errs(`def k = 3\nfunc f(c: bool) -> i64 { let v = if c { 1 - k } else { 18446744073709551615 }\n return v }`)).toEqual(past)
    expect(errs(`func f(c: bool) -> i64 { let v = if c { -9223372036854775808 } else { 9223372036854775808 }\n return v }`))
      .toEqual(['cannot assign int(9223372036854775808) to i64'])
    // Every value of an i64 is fine, and so is a complement, which is one; a
    // constant past it is no i64 with nothing to type it, a 64-bit pattern too.
    expect(errs(`func f(c: bool) -> i64 { let v = if c { -9223372036854775808 } else { 9223372036854775807 }\n return v }`)).toEqual([])
    expect(errs(`func f(c: bool) -> i64 { let v = if c { 0x9E3779B97F4A7C15 } else { 0xcbf29ce484222325 }\n return v }`))
      .toEqual(['cannot assign int(11400714819323198485) to i64', 'cannot assign int(14695981039346656037) to i64'])
    expect(errs(`func f(c: bool) -> u64 { let v: u64 = if c { 0x9E3779B97F4A7C15 } else { 0xcbf29ce484222325 }\n return v }`)).toEqual([])
    expect(errs(`func f(c: bool) -> i64 { let v = if c { -1 } else { ~0 }\n return v }`)).toEqual([])
    expect(errs(`func f(c: bool) -> i64 { let v = if c { ~0 } else { 0x8000000000000000 }\n return v }`))
      .toEqual(['cannot assign int(9223372036854775808) to i64'])
  })

  test('each constant branch has to be a value of the type the expression is used as', () => {
    const negative = ['cannot assign int(-2147483648) to u32']
    expect(errs(`func f(c: bool, n: u32) -> u32 => n / (if c { -2147483648 } else { 2147483648 })`)).toEqual(negative)
    expect(errs(`func f(c: bool, n: u32) -> u32 => n / (if c { 2147483648 } else { -2147483648 })`)).toEqual(negative)
    expect(errs(`func f(k: i32, n: u32) -> u32 => n + (if k == 0 { 5 } else { -1 })`)).toEqual(['cannot assign int(-1) to u32'])
    expect(errs(`func f(c: bool, d: bool, n: u32) -> u32 => n + (if c { 1 } else { if d { 2 } else { -3 } })`)).toEqual(['cannot assign int(-3) to u32'])
    expect(errs(`func f(c: bool, n: i32) -> i32 => n + (if c { -2147483648 } else { 2147483648 })`)).toEqual(['cannot assign int(2147483648) to i32'])
    expect(errs(`func f(c: bool, n: i64) -> i64 => n + (if c { -2147483648 } else { 2147483648 })`)).toEqual([])
    // Not only literal by literal: a negation's operand is in range only once negated.
    expect(errs(`def k = 3\nfunc f(c: bool, n: u32) -> u32 => n / (if c { 5 } else { -k })`)).toEqual(['cannot assign int(-3) to u32'])
    expect(errs(`func f(c: bool, n: u8) -> u8 => n / (if c { 200 } else { -(100) })`)).toEqual(['cannot assign int(-100) to u8'])
    expect(errs(`func f(c: bool, n: i8) -> i8 => n / (if c { 100 } else { -(128) })`)).toEqual([])
    // A complement is a bit pattern of the type, as anywhere else.
    expect(errs(`func f(c: bool, n: u32) -> u32 => n & (if c { ~7 } else { 255 })`)).toEqual([])
  })

  test('the branches of an if let are checked against the type the value is used as', () => {
    // An i32 and a u32 have no type between them, but each widens to the i64 wanted.
    expect(errs(`func f(p: ?*u8, a: i32, b: u32) -> i64 => if let q = p { a } else { b }`)).toEqual([])
    expect(errs(`func f(p: ?*u8, a: i32, b: u32) -> i64 { let v: i64 = if let q = p { a } else { b }\n return v }`)).toEqual([])
    expect(errs(`func f(p: ?*u8, c: bool, a: i32, b: u32) -> i64 => if let q = p { q.* } elif c { a } else { b }`)).toEqual([])
    expect(errs(`func f(p: ?*u8) -> u8 => if let q = p { 1 } else { 300 }`)).toEqual(['cannot assign int(300) to u8'])
    expect(errs(`func f(p: ?*u8, x: f64) -> i64 => if let q = p { q.* } else { x }`)).toEqual(['cannot assign f64 to i64'])
    expect(errs(`func f(p: ?*u8, a: i32) -> i64 => if let q = p { a } else { }`)).toEqual(['this branch has no value: expected i64'])
    // The binding is the then branch's alone.
    expect(errs(`func f(p: ?*u8, b: u32) -> i64 => if let q = p { 1 } else { q.* }`)[0]).toContain("unknown identifier 'q'")
    // With no type wanted, numbers are a register of the branches (3.3).
    expect(errs(`func f(p: ?*u8, a: i32, b: u32) -> i64 { let v = if let q = p { a } else { b }\n return v }`)).toEqual([])
  })

  test('branches that are tuples with constants in them agree field by field', () => {
    // 0.2.1 built these; comparing the tuples whole, (0, 1) wasn't a (1, 0).
    expect(errs(`func f(d: i32) -> i32 { let (dx, dy) = if d == 0 { (1, 0) } elif d == 1 { (0, 1) } else { (-1, -1) }\n return dx + dy }`)).toEqual([])
    expect(errs(`func f(c: bool) -> i32 { let t = if c { (1, 2) } else { (3, 4) }\n return t.1 }`)).toEqual([])
    expect(errs(`func f(c: bool, x: i32) -> i32 { let t = if c { (x, 2) } else { (3, 4) }\n return t.0 }`)).toEqual([])
    expect(errs(`func f(c: bool, x: i32) -> i32 { let t = if c { ((1, 2), x) } else { ((3, 4), 5) }\n return t.0.1 }`)).toEqual([])
    expect(errs(`func f(p: ?*u8) -> i32 { let (a, b) = if let q = p { (1, 2) } else { (3, 4) }\n return a + b }`)).toEqual([])
    // A field takes the type its values would as branches by themselves.
    const source = `func f(c: bool, x: i64) { let t = if c { (-2147483648, 1.5, 1) } else { (2147483648, 2, x) } }`
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    expect(typeAt(result, source.indexOf('t ='))).toBe('(i64, f64, i64)')
    expect(errs(`func f(c: bool) -> i32 { let t = if c { (-2147483648, 1) } else { (2147483648, 2) }\n return t.0 }`)).toEqual(['cannot assign i64 to i32'])
    // Tuples that aren't alike still don't agree.
    expect(errs(`func f(c: bool) { let t = if c { (1, 2) } else { (3, 4, 5) } }`))
      .toEqual(['branches have different types: (int(3), int(4), int(5)) and (int(1), int(2)): give the value its type, as in let v: T = ..., and each branch is checked against T'])
    expect(errs(`func f(c: bool) { let t = if c { (x: 1, y: 2) } else { (y: 3, x: 4) } }`))
      .toEqual(['branches have different types: (y: int(3), x: int(4)) and (x: int(1), y: int(2)): give the value its type, as in let v: T = ..., and each branch is checked against T'])
    expect(errs(`func f(c: bool, x: f64) { let t = if c { (x, 2) } else { (3, true) } }`))
      .toEqual(['branches have different types: (f64, int(2)) and (f64, bool): give the value its type, as in let v: T = ..., and each branch is checked against T'])
  })

  test('branches that cannot agree are an error where the value is used', () => {
    // (numbers are a register of the branches, the type that holds both)
    expect(errs(`func f(c: bool, a: i32, b: u32) { let v = if c { a } else { b } }`)).toEqual([])
    expect(errs(`func f(c: bool, a: i64, b: u64) { let v = if c { a } else { b } }`))
      .toEqual(['branches have different types: u64 and i64 (cast one explicitly)'])
    expect(errs(`func f(c: bool, a: i32) -> i32 => if c { a } else { a = 2 }`))
      .toEqual(['this branch has no value: expected i32'])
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
        let floats = [b, x, 2]
        let halves = [b, 0.5]
        let wide = [a, 300]
        let big = [1, 5000000000]
        let mixed = [1, 2.5]
        let ranged = [i, 9]
      }
    `
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    const type = (name: string) => typeAt(result, source.indexOf(`let ${name} =`) + 4)
    expect(type('ints')).toBe('[3]i64')
    expect(type('consts')).toBe('[3]i64')
    expect(type('floats')).toBe('[3]f64')
    expect(type('halves')).toBe('[2]f64')
    expect(type('wide')).toBe('[2]i32')
    expect(type('big')).toBe('[2]i64')
    expect(type('mixed')).toBe('[2]f64')
    // One element's range says nothing about the others.
    expect(type('ranged')).toBe('[2]u32')
  })

  test('elements that cannot agree are an error', () => {
    expect(errs(`func f(a: i32, b: u32) { let r = [a, b] }`)).toEqual(['elements have different types: u32 and i32 (cast one explicitly)'])
    expect(errs(`func f(a: i32, b: bool) { let r = [a, b] }`)).toEqual(['elements have different types: bool and i32 (cast one explicitly)'])
    expect(errs(`func f(a: i64, x: f64) { let r = [x, a] }`)).toEqual(['elements have different types: i64 and f64 (cast one explicitly)'])
  })

  test('tuples in an untyped array literal settle on one type as branches do', () => {
    // 445731f took the first element's type and laid the others over it as
    // they came: (3, 4, 5) went into two (i32, i32) slots, (x: 3, y: 4)
    // after a (y:, x:) had an x of 4, and 300 sat in a u8.
    const source = `
      func f(n: i64) {
        let wide = [(x: 1:u8, y: 2), (x: 300, y: 4)]
        let big = [(1, 2), (3, 5000000000)]
        let mixed = [(1, n), (2, 3)]
        let turned = [(y: 1, x: 2), (x: 3, y: 4)]
      }
    `
    const result = checkModule(source)
    expect(result.errors).toEqual([])
    const type = (name: string) => typeAt(result, source.indexOf(`let ${name} =`) + 4)
    expect(type('wide')).toBe('[2](x: i32, y: i32)')
    expect(type('big')).toBe('[2](i32, i64)')
    expect(type('mixed')).toBe('[2](i32, i64)')
    // Tuples that don't agree are of the first one's type, which each of
    // the others meets as it would any struct.
    expect(type('turned')).toBe('[2](y: i32, x: i32)')
    expect(errs(`func f() { let r = [(1, 2), (3, 4, 5)] }`)).toEqual(['cannot assign (int(3), int(4), int(5)) to (i32, i32)'])
    expect(errs(`func f() { let r = [(y: 1, x: 2), (a: 3, b: 4)] }`)).toEqual([
      "field 'a' not found in (y: i32, x: i32), whose fields are y and x",
      "field 'b' not found in (y: i32, x: i32), whose fields are y and x",
    ])
    expect(errs(`func f() { let r = [(1, 2), (x: 3, y: 4)] }`)).toEqual([
      "field 'x' not found in (i32, i32), whose fields have no names: give the values by position",
      "field 'y' not found in (i32, i32), whose fields have no names: give the values by position",
    ])
    expect(errs(`type Pt = (x: i32, y: i32)\ntype Rv = (y: i32, x: i32)\nfunc f(p: Pt, q: Rv) { let r = [p, q] }`)).toEqual([
      "cannot assign Rv to Pt: its fields have the names of Pt's in another order, and only a literal gives fields by name; give the value the type Pt where it is made",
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
        let named = [(n: 1, s: "a"), (s: "bc", n: 2)]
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

  test('a declared element type is what each element has to fit', () => {
    expect(errs(`func f(m: u8, x: f32, n: i32) {
      let a: [2]i16 = [300, m]
      let b: [2]f32 = [0.5, x]
      let c: [2]i64 = [5000000000, n]
      let d: [2]i64 = [m, n]
    }`)).toEqual([])
    expect(errs(`func f(n: i32) { let a: [2]i16 = [300, n] }`)).toEqual(['cannot assign i32 to i16'])
    expect(errs(`func f(m: u8) { let a: [3]i16 = [300, m] }`)).toEqual(['cannot assign [2]i32 to [3]i16'])
  })

  test('a trailing expression is checked against the named result it supplies', () => {
    expect(errs(`func f(n: i32) -> (r: i64) { n }`)).toEqual([])
    expect(errs(`func f(n: i64) -> (r: i32) { n }`)).toEqual(['cannot assign i64 to i32'])
    expect(errs(`func g() {}\nfunc f(n: i64) -> (r: i32) { r = 1\n g() }`)).toEqual([])
  })

  test('a trailing value fills several named results in order', () => {
    const pair = 'func pair(n: u32) -> (u32, u32) => (n, n)\n'
    const named = 'func pair(n: u32) -> (x: u32, y: u32) => (n, n)\n'
    expect(errs(`func f(n: i32) -> (r: i32, s: i32) { (n, n) }`)).toEqual([])
    expect(errs(`func f(n: i32) -> (r: i64, s: f64) { (n, n) }`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32) { pair(n) }`)).toEqual([])
    expect(errs(`${named}func f(n: u32) -> (q: u32, r: u32) { pair(n) }`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> (q: u64, r: u64) { pair(n) }`)).toEqual(['cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields'])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: bool) { pair(n) }`)).toEqual(['cannot assign (u32, u32) to (u32, bool)'])
    expect(errs(`func f(n: u32) -> (q: u32, r: u32) { n }`)).toEqual(['cannot assign u32 to (q: u32, r: u32)'])
  })

  test('an expression body supplies named results', () => {
    expect(errs(`func f(n: i32) -> (r: i64) => n`)).toEqual([])
    expect(errs(`func f(n: i32) -> (r: i64, s: f64) => (n, n)`)).toEqual([])
    expect(errs(`func f(x: f64) -> (r: i64) => x`)).toEqual(['cannot assign f64 to i64'])
  })

  test('an expression body fills several named results in order, like a trailing value', () => {
    const pair = 'func pair(n: u32) -> (u32, u32) => (n / 10, n % 10)\n'
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32) => pair(n)`)).toEqual([])
    expect(errs(`${pair}func f(n: u32) -> (q: u32, r: u32) { pair(n) }`)).toEqual([])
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
    expect(errs(`${pair}func f(n: u32) -> (q: u64, r: u64) { (pair(n)) }`))
      .toEqual(['cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields'])
  })

  test('a struct value is not widened field by field', () => {
    expect(errs(`
      type Small = (a: i32, b: i32)
      type Big = (a: i64, b: i64)
      func f(s: Small) -> Big => s
    `)).toEqual(['cannot convert Small to Big implicitly: convert its fields'])
    expect(errs(`
      func two() -> (i32, i32) => (1, 2)
      func f() { let a: i64 = 0\n let b: i64 = 0\n (a, b) = two() }
    `)).toEqual(["cannot assign to 'a' (i64) from a field of type i32", "cannot assign to 'b' (i64) from a field of type i32"])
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
  const types = (params: string, call: string) => {
    const src = `func f(${params}) { let r = ${call} }`
    const result = checkModule(src)
    expect(result.errors.map(e => e.message)).toEqual([])
    return [typeAt(result, src.indexOf(call), 'BuiltinCall'), typeAt(result, src.indexOf('r ='))]
  }

  test('a literal takes the type of the other operand, in either position', () => {
    expect(types('x: f64', 'max(1.0, x)')).toEqual(['f64', 'f64'])
    expect(types('x: f64', 'max(x, 1.0)')).toEqual(['f64', 'f64'])
    expect(types('x: f32', 'min(0.5, x)')).toEqual(['f32', 'f32'])
    expect(types('x: i64', 'max(0, x)')).toEqual(['i64', 'i64'])
    expect(types('x: u8', 'min(200, x)')).toEqual(['u8', 'u8'])
    expect(types('x: f32', 'copysign(1.0, x)')).toEqual(['f32', 'f32'])
  })

  test('a literal that does not fit the other operand is an error in either position', () => {
    expect(errs(`func f(x: u8) -> u8 => max(x, 300)`)).toEqual(['max: cannot assign int(300) to u8'])
    expect(errs(`func f(x: u8) -> u8 => max(300, x)`)).toEqual(['max: cannot assign int(300) to u8'])
    // (a float constant makes it a float, which no integer place takes)
    expect(errs(`func f(x: i32) -> i32 => min(1.5, x)`)).toEqual(['cannot assign f64 to i32'])
    expect(errs(`func f(x: i32) -> f64 => min(1.5, x)`)).toEqual([])
  })

  test('with only literals the operands take their default type', () => {
    expect(types('', 'sqrt(2.0)')).toEqual(['f64', 'f64'])
    expect(types('', 'nearest(2.5)')).toEqual(['f64', 'f64'])
    expect(types('', 'min(3.0, 5.0)')).toEqual(['f64', 'f64'])
    expect(types('', 'copysign(5.0, -1.0)')).toEqual(['f64', 'f64'])
    expect(types('', 'abs(-5.5)')).toEqual(['f64', 'f64'])
    expect(types('', 'abs(-5)')).toEqual(['i32', 'i32'])
    expect(types('', 'max(1, 2)')).toEqual(['i32', 'i32'])
    expect(types('', 'max(1, 5000000000)')).toEqual(['i64', 'i64'])
  })

  test('with only literals the default type is the one the options give', () => {
    const typed = (call: string, options: { defaultInt?: 'i32' | 'i64'; defaultFloat?: 'f32' | 'f64' }) => {
      const src = `func f() { let r = ${call} }`
      const result = typecheck(parse(src).module!, options)
      expect(result.errors.map(e => e.message)).toEqual([])
      return typeAt(result, src.indexOf(call), 'BuiltinCall')
    }
    expect(typed('sqrt(2.0)', { defaultFloat: 'f32' })).toBe('f32')
    expect(typed('copysign(5.0, -1.0)', { defaultFloat: 'f32' })).toBe('f32')
    expect(typed('max(1, 2.5)', { defaultFloat: 'f32' })).toBe('f32')
    expect(typed('max(1, 2)', { defaultInt: 'i64' })).toBe('i64')
    expect(typed('abs(-5)', { defaultInt: 'i64', defaultFloat: 'f32' })).toBe('i64')
    expect(typed('max(1, 2)', { defaultFloat: 'f32' })).toBe('i32')
    // Too big for an i32, they are an i64 whichever is the default.
    expect(typed('max(1, 5000000000)', { defaultInt: 'i32' })).toBe('i64')
    // The result is of that type too: an f32 where an f32 is wanted.
    const result = typecheck(parse('func f() -> f32 => sqrt(2.0)').module!, { defaultFloat: 'f32' })
    expect(result.errors.map(e => e.message)).toEqual([])
    // (of constants it is a constant, which only has to fit)
    expect(errs('func f() -> f32 => sqrt(2.0)')).toEqual([])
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
    // An if is a register of its branches: each is widened, as an operand of `+` is.
    expect(widened(`func f(x: i64, a: i32, c: bool) -> i64 => max(x, if c { a } else { 5 })`)).toEqual([['a', 'i64']])
    // So is a constant that is not a literal: the length of an array is an i32.
    expect(widened(`func f(x: i64, p: *[4]i32) -> i64 => max(x, p.len)`)).toEqual([['MemberExpr', 'i64']])
  })

  test('operands that share no type are an error', () => {
    // (a u32 and an i32 meet at an i64, as in `a + b`, which is no u32 or i32)
    expect(errs(`func f(a: u32, b: i32) -> u32 => max(a, b)`)).toEqual(['cannot assign i64 to u32'])
    expect(errs(`func f(a: i32, b: u32) -> i32 => max(a, b)`)).toEqual(['cannot assign i64 to i32'])
    expect(errs(`func f(a: f32, b: i64) -> f32 => min(a, b)`)).toEqual(['min: cannot assign i64 to f32'])
  })

  test('each builtin takes only its own kind of operand', () => {
    // (a builtin of floats converts an integer, as + does)
    expect(errs(`func f(x: i32) -> f64 => sqrt(x)`)).toEqual([])
    expect(errs(`func f(x: f64, n: i32) -> f64 => copysign(x, n)`)).toEqual([])
    expect(errs(`func f(x: u64) -> f64 => sqrt(x)`)).not.toEqual([])
    expect(errs(`func f(x: bool) -> bool => max(x, x)`)).toContain('max requires a numeric type, got bool')
    expect(errs(`func f(p: *u8) -> *u8 => abs(p)`)).toContain('abs requires a numeric type, got *u8')
  })

  test('clz, ctz and popcnt return u8', () => {
    expect(types('x: u32', 'clz(x)')).toEqual(['u32', 'u8'])
    expect(types('x: i64', 'ctz(x)')).toEqual(['i64', 'u8'])
    expect(types('x: u64', 'popcnt(x)')).toEqual(['u64', 'u8'])
    expect(types('', 'clz(1)')).toEqual(['i32', 'u8'])
  })

  test('clz, ctz and popcnt take 32- and 64-bit integers only', () => {
    expect(errs(`func f(x: u8) -> u8 => clz(x)`)).toEqual(['clz requires i32, u32, i64 or u64, got u8'])
    expect(errs(`func f(x: i16) -> u8 => ctz(x)`)).toEqual(['ctz requires i32, u32, i64 or u64, got i16'])
    expect(errs(`func f(x: u128) -> u8 => popcnt(x)`)).toEqual(['popcnt requires i32, u32, i64 or u64, got u128'])
    expect(errs(`func f(x: f64) -> u8 => clz(x)`)).toEqual(['clz requires an integer type, got f64'])
    expect(errs(`func f() -> u8 => popcnt(1.5)`)).toEqual(['popcnt requires an integer type, got float(1.5)'])
  })

  test('min and max keep a range only when every operand is inside it', () => {
    expect(types('i: u32#8, j: u32#4', 'max(i, j)')).toEqual(['u32', 'u32#8'])
    expect(types('i: u32#8, j: u32', 'min(i, j)')).toEqual(['u32', 'u32'])
    expect(types('i: u32#8', 'min(3, i)')).toEqual(['u32', 'u32#8'])
    expect(types('i: u32#8', 'max(i, 3)')).toEqual(['u32', 'u32#8'])
    expect(types('i: u32#8', 'max(i, 100)')).toEqual(['u32', 'u32'])
    expect(types('i: u32#4, b: u8', 'max(i, b)')).toEqual(['u32', 'u32'])
  })

  test('a range is kept through a constant operand only', () => {
    // A def is a constant like a literal.
    const withDef = 'def two = 2\nfunc f(i: u32#8) { let r = max(i, two) }'
    expect(typeAt(checkModule(withDef), withDef.indexOf('r ='))).toBe('u32#8')
    // An if of literals has a literal's type, and any of their values.
    expect(types('i: u32#8, c: bool', 'max(i, if c { 1 } else { 100 })')).toEqual(['u32', 'u32'])
    expect(types('i: u32#8, c: bool', 'max(if c { 1 } else { 100 }, i)')).toEqual(['u32', 'u32'])
    expect(types('i: u32#8, k: i32', 'max(i, if k == 0 { 1 } elif k == 1 { 2 } else { 100 })')).toEqual(['u32', 'u32'])
    expect(errs(`
      data table = [10:u8, 20, 30, 40]
      func f(i: u32#4, c: bool) -> u8 => table[max(i, if c { 1 } else { 100 })]
    `)).toEqual(["runtime index on *[4]u8 requires 'if let' or '??' (no optional type for u8)"])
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
    expect(errs(`func f(x: f32, c: bool) -> f32 => copysign(if c { let k = 1\n 5.0 } else { 2.0 }, x)`)).toEqual([])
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

  test('an if operand takes the range away', () => {
    // The range of one branch is not the range of the others.
    expect(types('i: u32#4, j: u32#4, c: bool', 'max(i, if c { j } else { 9 })')).toEqual(['u32', 'u32'])
    expect(types('i: u32#4, j: u32#4, c: bool', 'max(if c { j } else { 9 }, i)')).toEqual(['u32', 'u32'])
    expect(errs(`
      data table = [10:u8, 20, 30, 40]
      func f(i: u32#4, j: u32#4, c: bool) -> u8 => table[max(i, if c { j } else { 9 })]
    `)).toEqual(["runtime index on *[4]u8 requires 'if let' or '??' (no optional type for u8)"])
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
        return max(b, b) + sqrt(sqrt) + popcnt as f64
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
      func bucket(comptime K: int, k: K) -> u32 => hash(k as u32)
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
    expect(errs(`${doubling(15)}func g(comptime T: type, x: *T) -> u32 {\n  let q = 0 as *(a: T, b: T)\n  return 1\n}\nfunc f(d: *D15) -> u32 => g(D15, d)`)).toEqual([`${large('*(a: D15, b: D15)')}, in g(T = D15)`])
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
    expect(errs(`func f(p: *${big}) -> u8 {\n  let (a, b) = (p.*, 1)\n  return b\n}`)).toEqual([large(`(${big}, u8)`)])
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

  test('a value no variable holds counts: a copy, a value statement, a fill', () => {
    // p and q are a register each, the copy of q.* 49998: 50000 in all
    expect(errs('func f(p: *mut [49998]u8, q: *[49998]u8) { p.* = q.* }')).toEqual([])
    expect(at('func f(p: *mut [49999]u8, q: *[49999]u8) { p.* = q.* }')).toEqual([`q.*: ${over('[49999]u8 is 49999')}`])
    // A whole value 2^30 bytes long: compiling it ran out of memory
    expect(errs('func f(p: *mut [1073741824]u8, q: *[1073741824]u8) { p.* = q.* }')).toEqual([over('[1073741824]u8 is 1073741824')])
    expect(errs('func f(p: *[1073741824]u8) { p.* }')).toEqual([over('[1073741824]u8 is 1073741824')])
    expect(errs('type S = (b: u8, a: [1073741824]u8)\nfunc f(p: *mut S, q: *S) { p.a = q.a }')).toEqual([over('[1073741824]u8 is 1073741824')])
    expect(errs('type S = (n: u32, body: [1073741824]u8)\nfunc f(p: *mut S, q: *S) { p.* = q.* }')).toEqual([over('S is 1073741825')])
    // A fill writes its value out once for each element
    expect(errs('func f(p: *mut [1073741824]u8) { p.* = [0:u8; 1073741824] }')).toEqual([over('u8, written out 1073741824 times, is 1073741824')])
    expect(errs('func f(p: *mut [49998]u8) { p.* = [0; 49998] }')).toEqual([])
    expect(errs('func k(x: u32) -> u8 => x as u8\nfunc f(p: *mut [25000]u8, a: u32) { p.* = [k(a); 25000] }')).toEqual([over('u32, written out 25000 times, is 25000')])
    // The values of a function add up, the variables with them
    expect(at('func f(p: *mut [20000]u8, q: *[20000]u8) {\n  p.* = q.*\n  p.* = q.*\n  p.* = q.* // the third\n}')).toEqual([`q.*: ${over('[20000]u8 is 20000')}`])
    expect(at('func f(p: *[30000]u8) -> u8 {\n  let x: [30000]u8 = p.*\n  return x[1]\n}')).toEqual([`p.*: ${over('[30000]u8 is 30000')}`])
    expect(at('func f(p: *[30000]u8) -> u8 {\n  let x: [30000]u8 = p.*\n  let y: [30000]u8 = p.*\n  return x[1] + y[1]\n}')).toEqual([`p.*: ${over('[30000]u8 is 30000')}`])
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

  test('a return without a value gives the named results back, each time', () => {
    // 1000 registers each time (the results read again) and 3 for the condition
    const src = (returns: number) => `func f(a: u32, p: *[1000]u8) -> (r: [1000]u8) {\n  r = p.*\n${Array.from({ length: returns }, (_, i) => `  return when a == ${i}\n`).join('')}}`
    expect(errs(src(47))).toEqual([])
    expect(at(src(48))).toEqual([`ret: ${over('the named results a return gives back are 1000')}`])
    // 3000 of them built a body of 8.6 MB, which no engine takes
    expect(errs(src(3000))).toEqual([over('the named results a return gives back are 1000')])
    // Written out as often as the code around it is
    const fill = (n: number) => `func f(a: u32, p: *[1000]u8, q: *mut [${n}]u8) -> (r: [1000]u8) {\n  r = p.*\n  q.* = [(if a == 0 { return } else { 1 }); ${n}]\n}`
    expect(errs(fill(40))).toEqual([])
    expect(errs(fill(60))).toEqual([over('the named results a return gives back, written out 60 times, are 60000')])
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
    expect(errs('test "big" {\n  let p = 0 as *mut [60000]u8\n  p.* = [0; 60000]\n}')).toEqual([over('u8, written out 60000 times, is 60000', 'test "big"')])
    const copy = 'func copy(comptime T: type, p: *mut T, q: *T) { p.* = q.* }\n'
    expect(errs(`${copy}func f(p: *mut [600]u8, q: *[600]u8) { copy(p, q) }`)).toEqual([])
    expect(errs(`${copy}func f(p: *mut [60000]u8, q: *[60000]u8) { copy(p, q) }`)).toEqual([`${over('[60000]u8 is 60000', "function 'copy'")}, in copy(T = [60000]u8)`])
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
    expect(errs(`${names}type B = [3]u16\ntype PB = *B\ndata s: S = [1.5, 2.5]\ndata pa: PA = mut [1, 2, 3]\ndata pb: PB = [4, 5, 6]\ndata ms = mut [0:f64; 4]:S\nfunc f() -> u32 => s.len + pa[1] + pb.len + ms.len`)).toEqual([])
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
    // A tuple type without names, a slice and named results have the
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

  test('branches that give named results by name, in other orders, are no different types', () => {
    expect(errs(`
      func orders(c: bool, n: u32) -> (lo: u32, hi: u32) {
        let k: u32 = n + 1
        if c { (hi: k, lo: 3) } else { (lo: 4, hi: k) }
      }
      func chained(m: u32) -> (lo: u32, hi: u32) {
        if m == 0 { (hi: m, lo: 3) } elif m == 1 { (lo: m, hi: 1:u8) } else { (lo: 2, hi: m) }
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
    `)).toEqual(['cannot call non-function type: Pt', 'cannot call non-function type: (q: i32, r: i32)'])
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
    // Locals, params, named results and globals are.
    expect(errs(`
      global g: i32 = 0
      func a(p: i32) -> (q: i32) {
        let v = 0
        (g, p, v) = (1, 2, 3)
        q = g + p + v
        g = 4
        p += 1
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
// parameter or a named result of the name was written to and never read.
describe('a parameter or a named result cannot have a def\'s name', () => {
  const errs = (src: string) => checkModule(src).errors.map(e => e.message)
  const param = (name: string) => `'${name}' is already declared: a parameter cannot reuse the name of a def`
  const result = (name: string) => `'${name}' is already declared: a named result cannot reuse the name of a def`

  test('in a function, said at the name', () => {
    const src = 'def k = 3\nfunc g(x: u32, k: u32) -> u32 => k'
    const found = checkModule(src).errors
    expect(found.map(e => e.message)).toEqual([param('k')])
    expect(found[0].offset).toBe(src.indexOf('k: u32'))
    expect(errs('def limit = 10\nfunc f() -> (limit: u32) {\n limit = 3\n return limit * 2\n}')).toEqual([result('limit')])
    // An arrow body, an export, a result that is the parameter (both names
    // are written), a def declared after the function.
    expect(errs('def k = 3\nfunc f(x: u32) -> (k: u32) => x')).toEqual([result('k')])
    expect(errs('def k = 3\nexport func f(k: u32) -> (k: u32) => k')).toEqual([param('k'), result('k')])
    expect(errs('func f(k: u32) -> u32 => k\ndef k = 3')).toEqual([param('k')])
    // A typed def, one whose value is an expression
    expect(errs('def k = 3:u8\ndef m = k + 1\nfunc f(k: u32, m: u32) -> u32 => k + m')).toEqual([param('k'), param('m')])
  })

  test('in a generic, once where it is declared, called or not', () => {
    expect(errs('def k = 3\nfunc h(comptime T: type, k: T) -> T => k')).toEqual([param('k')])
    expect(errs('def k = 3\nfunc h(comptime T: type, x: T) -> (k: T) => x\nfunc use() -> u32 => h(u32, 5) + h(u32, 6)')).toEqual([result('k')])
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
      func a(s: []u8, g: u32, f: u32, log: u32) -> (n: u32) => s.len + g + f + log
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
    expect(errs('func f() -> (r: u32) {\n  let r: u32 = 2\n}')).toEqual(["'r' is already declared in this scope (first declared at 1:14)"])
    // Names of the module: at the name after the keywords
    const module = 'global g: u32 = 1\ndef k = 30\ndata xs = [1:u8]\nexport func helper() -> u32 => 1\nimport "env" "log" func log(x: u32)\n'
    expect(errs(`${module}func f() {\n  let g = 1\n  let k = 2\n  let xs = 3\n  let helper = 4\n  let log = 5\n}`)).toEqual([
      "'g' is already declared in this scope (first declared at 1:8)",
      "'k' is already declared in this scope (first declared at 2:5)",
      "'xs' is already declared in this scope (first declared at 3:6)",
      "'helper' is already declared in this scope (first declared at 4:13)",
      "'log' is already declared in this scope (first declared at 5:25)",
    ])
    // A let that takes its names from fields
    expect(errs('type P = (x: u32, y: u32)\nfunc f(p: P, x: u32) -> u32 {\n  let (x:, y:) = p\n  return y\n}'))
      .toEqual(["'x' is already declared in this scope (first declared at 2:14)"])
    // Imported globals, from the host and from another module, at their
    // local names, as imported functions are
    const imports = 'import "env" (\n  "width" global width: i32\n  "log" func log(x: i32)\n)\nimport "env" "h" global height: i32\nimport "./lib" "total" global total: u32\n'
    expect(errs(`${imports}func f() {\n  let width = 1\n  let log = 2\n  let height = 3\n  let total = 4\n}`)).toEqual([
      "'width' is already declared in this scope (first declared at 2:18)",
      "'log' is already declared in this scope (first declared at 3:14)",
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
    // A let refused since a function has the name: a loop variable, which
    // may hide a function, may take it after it
    expect(errs('import "env" "log" func log(x: i32)\nfunc f() {\n  let log = 2\n  for log in 3 { }\n}')).toEqual([
      "'log' is already declared in this scope (first declared at 1:25)",
    ])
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
    expect(program.results.get(main)!.errors.map((e) => e.message)).toEqual([])
  })

  test('in a generic another module calls, it is said in the generic\'s module alone', () => {
    const [lib, main] = [resolve('/p/lib.ents'), resolve('/p/main.ents')]
    const modules = new Map([
      [lib, 'export func each(comptime T: type, xs: []T) -> u32 {\n  let t: u32 = 0\n  for x in xs {\n    let t: u32 = 1\n  }\n  return t\n}\n'],
      [main, 'import "./lib" "each" func each(comptime T: type, xs: []T) -> u32\nexport func f(xs: []u8) -> u32 => each(xs)\n'],
    ].map(([path, src]) => [path, { module: parse(src).module!, source: src }]))
    const program = typecheckProgram(modules, main)
    expect(program.results.get(lib)!.errors.map((e) => e.message)).toEqual(["'t' is already declared in this scope (first declared at 2:7)"])
    expect(program.results.get(main)!.errors.map((e) => e.message)).toEqual([])
  })

  test('without the module\'s text it is not said', () => {
    expect(checkModule('func f(n: u32) -> u32 {\n  let n: u32 = 2\n  return n\n}').errors.map(e => e.message)).toEqual(["'n' is already declared in this scope"])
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
    expect(errs('func f() -> (n: u32) {\n for n in 3 { }\n}')).toEqual([loop('n', 'a named result')])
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
    expect(errs('func f(p: ?*u32) -> f64 {\n let q: f64 = 0.5\n if let q = p {\n return q.* as f64\n }\n return q\n}'))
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
        let s: f64 = 0
        for i in 3 { s += i as f64 }
        for i in 4 { s += i as f64 }
        for v in bytes { s += v as f64 }
        for v in wides { s += v }
        if let q = cells[1] { s += q as f64 }
        if let q = p { s += q.* }
        let v: f64 = 1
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
  const unproven = (n: number) => `runtime index on *[${n}]u32 requires 'if let' or '??' (no optional type for u32)`
  const cells = 'data cells = [7:u32, 8, 9, 10]\n'

  test('binds its name in its branch, as an if let does', () => {
    expect(errs(`${cells}func f(c: bool, p: ?*u32, i: u32) -> u32 {\n if c {\n return 1\n } elif let v = p {\n return v.*\n } elif let w = cells[i] {\n return w\n }\n return 0\n}`)).toEqual([])
    expect(errs('func f(p: ?[]u8, q: ?*u8) -> u32 {\n if let a = q {\n return 1\n } elif let s = p {\n return s.len\n }\n return 0\n}')).toEqual([])
    expect(errs('func f(s: []mut u8, i: u32, c: bool) {\n if c { } elif let e = &s[i] {\n e.* = 1\n }\n}')).toEqual([])
    expect(errs('func f(s: []u8, a: u32, c: bool) -> u32 {\n if c { } elif let r = s[a..a + 2] {\n return r.len\n }\n return 0\n}')).toEqual([])
  })

  test('is a value with an else, its type settled with the other branches', () => {
    expect(errs(`${cells}func f(c: bool, p: ?*u32, i: u32) -> u32 => if c { 1 } elif let v = p { v.* } elif let w = cells[i] { w } else { 0 }`)).toEqual([])
    expect(errs('func f(c: bool, p: ?*u8, a: i32, b: u32) -> i64 => if c { a } elif let q = p { q.* } else { b }')).toEqual([])
    expect(errs('func f(c: bool, p: ?*u8) -> u8 => if c { 1 } elif let q = p { q.* } else { 300 }')).toEqual(['cannot assign int(300) to u8'])
    // With no type given, the branches settle on one type together, as an elif's do.
    expect(errs('func f(c: bool, p: ?*u32) -> i64 {\n let r = if c { 1:u8 } elif let v = p { v.* } else { 5000000000 }\n return r\n}')).toEqual([])
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n let r = if c { 1:u8 } elif let v = p { v.* } else { 5000000000 }\n return r\n}')).toEqual(['cannot assign int(5000000000) to u32'])
    expect(errs('func f(c: bool, p: ?*u32, xs: []i32) -> u32 {\n let v = if c { xs } elif let q = p { &[1] } else { &[] }\n return v.len\n}')).toEqual([])
    expect(errs('func f(c: bool, p: ?*u32, x: i32) -> u32 {\n let v = if c { 1 } elif let q = p { q.* } else { x }\n return 0\n}')).toEqual([])
  })

  test('its binding and its lets are seen in its branch only', () => {
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n if c { } elif let v = p { }\n return v.*\n}')[0]).toContain("unknown identifier 'v'")
    expect(errs('func f(c: bool, p: ?*u32) -> u32 => if c { 1 } elif let v = p { 2 } else { v.* }')[0]).toContain("unknown identifier 'v'")
    expect(errs('func f(c: bool, p: ?*u32, d: bool) -> u32 => if c { 1 } elif let v = p { 2 } elif d { v.* } else { 0 }')[0]).toContain("unknown identifier 'v'")
    expect(errs('func f(c: bool, p: ?*u32) -> u32 {\n if c { } elif let v = p {\n let t = v.*\n }\n return t\n}')[0]).toContain("unknown identifier 't'")
    // So two of them can each bind a name and declare a variable of one name.
    expect(errs('func f(p: ?*u32, q: ?*f64) -> f64 {\n if let v = p {\n let t = v.* as f64\n return t\n } elif let v = q {\n let t = v.*\n return t\n }\n return 0.0\n}')).toEqual([])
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
      '2:19 branches have different types: (i32, int(1)) and (u32, i32, i32)',
      "3:23 '-' needs a number, not bool",
      '3:19 branches have different types: (x: i32, y: int(1)) and (x: u32, z: i32)',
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
      '3:12 cannot cast *[4]Nope to []u8',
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
      "2:13 runtime index on *[4]*u8 requires 'if let' or '??'",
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
    expect(placed('func idf(comptime n: u32) -> u32 => n\ndef m = 1.0:f64 / 0.0\ndef nn = 0.0:f32 / 0.0\nglobal g1: [m]u8 = [0; 4]\nglobal g2: [nn]u8 = [0; 4]\nexport func f(x: u32#(m)) -> u32 => idf(m)')).toEqual([
      '4:13 array length must be an integer: it is float(Infinity)',
      '5:13 array length must be an integer: it is float(NaN)',
      '6:23 range bound must be an integer: it is float(Infinity)',
      '6:41 argument 1: cannot assign f64 to u32',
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
    const source = 'func f(a: u32, b: i32, c: bool, d: bool) -> u32 {\n  let t = if c { (-true, 1) } elif d { (a, 2) } else { (b, 3) }\n  let v = if c { (a, 2) } else { (-true, 1) }\n  let xs = [(-true, 1), (a, 2), (b, 3)]\n  let ys = [(Nope, 1), (a, 2), (b, 3)]\n  let zs = [[-true, 1], [a, 2], [b, 3]]\n  let ws = [(x: Nope, y: a), (x: a, y: a), (x: b, y: a)]\n  return 0\n}'
    const at = (offset: number) => { const before = source.slice(0, offset).split('\n'); return `${before.length}:${before[before.length - 1].length + 1}` }
    expect(checkModule(source).errors.map((e) => `${at(e.offset)} ${e.message}`)).toEqual([
      "2:19 '-' needs a number, not bool",
      '2:56 branches have different types: (i32, int(3)) and (u32, i32): give the value its type, as in let v: T = ..., and each branch is checked against T',
      "3:35 '-' needs a number, not bool",
      "4:14 '-' needs a number, not bool",
      '4:34 cannot assign i32 to u32',
      "5:14 unknown identifier 'Nope'",
      '5:33 cannot assign i32 to u32',
      "6:14 '-' needs a number, not bool",
      '6:34 cannot assign i32 to u32',
      "7:17 unknown identifier 'Nope'",
      '7:48 cannot assign i32 to u32',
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
  const unproven = "runtime index on *mut [12]u8 requires 'if let' or '??' (no optional type for u8)"

  test('an assignment reads a narrowed variable, and ends the narrowing', () => {
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  x = buf[x]\n  return buf[x]\n}')).toEqual([unproven])
    expect(errs('func f(x: u32) {\n  return when x >= 12\n  x += buf[x]\n}')).toEqual([])
  })

  test('a nested function narrows only where nothing after the comparison assigns', () => {
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  func get() -> u8 => buf[x]\n  return get()\n}')).toEqual([])
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  func get() -> u8 => buf[x]\n  x = 40\n  return get()\n}')).toEqual([unproven])
    expect(errs('func f(x: u32) -> u8 {\n  return 0 when x >= 12\n  func bump() { x = 40 }\n  bump()\n  return buf[x]\n}')).toEqual([unproven])
  })

  test('after an if, what holds in every branch that ends', () => {
    expect(errs('func f(x: u32, c: bool) -> u8 {\n  if c { return 0 } elif x < 12 { } else { return 0 }\n  return buf[x]\n}')).toEqual([])
    expect(errs('func f(x: u32) -> u8 {\n  if x < 4 { } elif x < 20 { } else { return 0 }\n  return buf[x]\n}')).toEqual(['index type u32#20 may exceed *mut [12]u8 bounds (max index 19 >= 12) — narrow the index range to fit'])
    expect(errs('func f(x: u32, p: ?*u8) -> u8 {\n  if let b = p { } elif x < 12 { } else { return 0 }\n  return buf[x]\n}')).toEqual([unproven])
  })

  test('a comparison with a number narrows a variable', () => {
    expect(errs('func f(x: u32) -> u8 => if x == 11 { buf[x] } else { 0 }')).toEqual([])
    expect(errs('func f(x: u32) -> u8 => if x == 12 { buf[x] } else { 0 }')).toEqual(['index type u32#13 may exceed *mut [12]u8 bounds (max index 12 >= 12) — narrow the index range to fit'])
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
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(xs: *[3]u8) -> (t: u8) {\n  for i, x in xs { t += ys[i] }\n}')).toEqual([])
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(xs: []u8) -> (t: u8) {\n  for i, x in xs { t += ys[i] }\n}')).toEqual(["runtime index on *[3]u8 requires 'if let' or '??' (no optional type for u8)"])
  })

  test('a ranged count gives the counter the range below its largest value', () => {
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(n: u32#4) -> (t: u8) {\n  for i in n { t += ys[i] }\n}')).toEqual([])
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f(n: u32#5) -> (t: u8) {\n  for i in n { t += ys[i] }\n}')).toEqual(['index type u32#4 may exceed *[3]u8 bounds (max index 3 >= 3) — narrow the index range to fit'])
    expect(errs('data ys = [1:u8, 2, 3]\nfunc f() -> (t: u8) {\n  for i in ys.len { t += ys[i] }\n  for i in sizeof(u16) { t += ys[i] }\n}')).toEqual([])
  })

  test('a count loop has one variable', () => {
    expect(errs('func f() {\n  for i, j in 5 { }\n}')).toEqual(['a count loop has one variable: for j in n counts, and an index is for an element loop over an array or slice'])
  })
})

describe('typed constants give a range (#194)', () => {
  const errs = (src: string) => checkModule(`data sq = [0:u32, 1, 4, 9, 16, 25, 36, 49]\n${src}`).errors.map(e => e.message)

  test('a typed literal, a typed def and sizeof are each a K', () => {
    expect(errs('def mask = 7:u32\nfunc f(x: u32) -> u32 => sq[x & 7:u32] + sq[x & mask] + sq[x % sizeof(u64)] + sq[x >> 29:u32]')).toEqual([])
    expect(errs('def mask = 7:u32\nfunc f(x: u32) {\n  let k = x & mask\n  k += 1\n}')).toEqual(["cannot assign u32#9 to u32#8 (the result of '+=')"])
  })

  test('a typed shift count at or past the width is refused, and gives no range', () => {
    expect(errs('data one = [5:u8]\nfunc f(x: u32) -> u8 => one[x >> 32:u32]')).toEqual([
      'shift count 32 is not below the width of u32, 32 bits',
      "runtime index on *[1]u8 requires 'if let' or '??' (no optional type for u8)",
    ])
    expect(errs('func f(x: u32) -> u32 => x << 40:u32')).toEqual(['shift count 40 is not below the width of u32, 32 bits'])
  })

  test('a typed constant is its exact value, which fits its type', () => {
    expect(errs('func f(x: u32) {\n  let k = x % ((0:u8 - 1:u8) + 2:u32)\n}')).toEqual(['cannot assign int(-1) to u32'])
    const big = '((255:u8 + 0:u8) + 2:u32)'
    expect(errs(`func f(x: u32) {\n  let k: u32#1 = x % ${big}\n}`)).toEqual(['cannot assign u32#257 to u32#1'])
    expect(errs(`func f() {\n  for i in ${big} {\n    let k: u32#1 = i\n  }\n}`)).toEqual(['cannot assign u32#257 to u32#1'])
    expect(errs(`func f(x: u32) {\n  if x < ${big} {\n    let k: u32#1 = x\n  }\n}`)).toEqual(['cannot assign u32#257 to u32#1'])
  })

  test('a ranged operand widened to the other operand\'s type keeps its range', () => {
    expect(errs('data eight = [1:u8; 8]\nfunc f(i: u8#4, p: *[2]u8) -> u8 => eight[i * p.len]')).toEqual([])
    expect(errs('data eight = [1:u8; 8]\nfunc f(i: u8#4) -> u8 => eight[i + 4:u32]')).toEqual([])
    expect(errs('data eight = [1:u8; 8]\nfunc f(i: u8#4) -> u8 => eight[i + 5:u32]')).toEqual(['index type u32#9 may exceed *[8]u8 bounds (max index 8 >= 8) — narrow the index range to fit'])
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

  test('is made with as, which a message writes around the whole constant', () => {
    expect(errs('func f() {\n  let p: *u8 = 256 + 4\n  let q: ?*u8 = 5\n  let r: *u8 = 64 as *u8\n  let s: ?*u8 = 0\n}')).toEqual([
      "cannot assign int(260) to *u8: only 'as' makes an address of a number ((256 + 4) as *u8)",
      "cannot assign int(5) to ?*u8: only 'as' makes an address of a number (5 as *u8)",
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
    expect(errs('enum E { A(x: i32), B(y: u32) }\nfunc f(e: E) -> i64 {\n  let a: i64 = 0\n  (a, _) = if let A(x) = e { (x, 0) } elif let B(y) = e { (y, 0) }\n  return a\n}')).toEqual([])
  })

  test('a chain that only assigns named results needs no branch for every variant', () => {
    expect(errs('enum E { A, B }\nfunc f(e: E) -> (r: u32) {\n  if let A = e { r = 1 }\n}')).toEqual([])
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
describe('inferred variables', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)
  const typeOf = (src: string, name: string) => typeAt(checkModule(src), src.indexOf(`let ${name}`) + 4)
  const fns = 'func f8(x: u8) -> u8 => x\nfunc wide(x: u64) -> u64 => x\n'

  // Every variable has one type, solved from what the program says of it,
  // and the program means what it would with that type written (3.3,
  // type-system.md §5.19; packages/lsp/src/as-written.test.ts writes the
  // editor's hints in and compares the wasm)
  test('types are solved as if written', () => {
    const solved = (src: string, name: string) => {
      expect(errs(src)).toEqual([])
      return typeOf(src, name)
    }
    // a counter meets its bound
    expect(solved('func f(n: u32) -> u32 {\n let i = 0\n while i < n { i += 1 }\n return i\n}', 'i')).toBe('u32')
    // what flows in, joined
    expect(solved('func f(a: u8, b: u16, p: bool) -> bool {\n let m = a\n if p { m = b }\n return m > 0\n}', 'm')).toBe('u16')
    // a constant only asks that its value fit
    expect(solved('func f(x: u8) -> bool {\n let lim = 200\n return x < lim\n}', 'lim')).toBe('u8')
    expect(solved('func f(x: u8) -> bool {\n let lim = 300\n return x < lim\n}', 'lim')).toBe('i32')
    // nothing else decides it: i32
    expect(solved('func f() -> bool {\n let n = 5\n return n > 0\n}', 'n')).toBe('i32')
    // a builtin's operands meet as an operator's do
    expect(solved('func f(xs: []u32) -> u32 {\n let best = 0\n for x in xs { best = max(best, x) }\n return best\n}', 'best')).toBe('u32')
    // an inferred u8 counter is a u8, which wraps as a written one does
    expect(solved('func f(x: u8) -> bool {\n let c = 0\n for i in 300 { c += 1 }\n return c > x\n}', 'c')).toBe('u8')
    // a cycle of variables takes the type that flows into it (#459)
    const search = 'func search(n: u32) -> u32 {\n let lo = 0\n let hi = n\n while lo < hi {\n  let mid = lo + (hi - lo) / 2\n  if mid < 5 { lo = mid + 1 } else { hi = mid }\n }\n return lo\n}'
    expect([solved(search, 'lo'), typeOf(search, 'mid')]).toEqual(['u32', 'u32'])
  })

  test('the order of the lets says nothing of the types', () => {
    const both = (a: string, b: string, names: string[]) => {
      expect([errs(a), errs(b)]).toEqual([[], []])
      return [names.map((n) => typeOf(a, n)), names.map((n) => typeOf(b, n))]
    }
    const [sa, sb] = both('func s(n: u8) -> i32 {\n let step = 2\n let i = n\n i += step\n return i as i32\n}', 'func s(n: u8) -> i32 {\n let i = n\n let step = 2\n i += step\n return i as i32\n}', ['step', 'i'])
    expect(sa).toEqual(sb)
    // a float among the constants of copies makes them all f64s, met first or last
    const copies = (first: string, second: string) => `func f() -> f64 {\n ${first}\n ${second}\n let d = 0\n a = b\n d = b\n b = a + d\n return d\n}`
    const [floatA, floatB] = both(copies('let a = 3.5', 'let b = 0'), copies('let b = 0', 'let a = 3.5'), ['a', 'b', 'd'])
    expect([floatA, floatB]).toEqual([['f64', 'f64', 'f64'], ['f64', 'f64', 'f64']])
    // a value of variables and typed operands, b = a + x, gives the
    // variables as copies and x's type, never what a was guessed to be
    // A variable a float flows into is a float from the start, in either
    // order: an integer that flows in is converted there, and float
    // constants alone give the default float, an f64
    const mixed = (first: string, second: string) => `func f(x: u8) {\n ${first}\n ${second}\n b = a\n b = a + x\n a = b\n a = b + x\n}`
    expect(both(mixed('let a = 1', 'let b = 3.5'), mixed('let b = 3.5', 'let a = 1'), ['a', 'b'])).toEqual([['f64', 'f64'], ['f64', 'f64']])
    // (a float of a type that flows in is the type, where it holds the
    // integers: b + y with y: u16 and z: f32 at an f32)
    const looped = (first: string, second: string) => `func f(y: u16, z: f32) {\n ${first}\n ${second}\n b = c + 1\n c = b + y\n b = z\n}`
    expect(both(looped('let b = 0', 'let c = 3.5'), looped('let c = 3.5', 'let b = 0'), ['b', 'c'])).toEqual([['f32', 'f32'], ['f32', 'f32']])
    const copied = (first: string, second: string) => `func f(x: u8) {\n ${first}\n ${second}\n b = a\n}`
    expect(both(copied('let a = x', 'let b = 3.5'), copied('let b = 3.5', 'let a = x'), ['a', 'b'])).toEqual([['f64', 'f64'], ['f64', 'f64']])
    // (an integer constant is no integer type: it fits the float)
    const constant = (first: string, second: string) => `func f() -> f64 {\n ${first}\n ${second}\n b = a\n return b\n}`
    expect(both(constant('let a = 1', 'let b = 3.5'), constant('let b = 3.5', 'let a = 1'), ['a', 'b'])).toEqual([['f64', 'f64'], ['f64', 'f64']])
    const [fa, fb] = both('func f(x: u8) -> i32 {\n let a = 100\n let b = 200\n if a < b { return (x + b) as i32 }\n return 0\n}', 'func f(x: u8) -> i32 {\n let b = 200\n let a = 100\n if a < b { return (x + b) as i32 }\n return 0\n}', ['a', 'b'])
    expect(fa).toEqual(fb)
    const [ca, cb] = both('func c(n: u16) -> u16 {\n let one = 1\n let i = n\n i -= one\n return i\n}', 'func c(n: u16) -> u16 {\n let i = n\n let one = 1\n i -= one\n return i\n}', ['one', 'i'])
    expect([ca, cb]).toEqual([['u16', 'u16'], ['u16', 'u16']])
    // (a default is chosen only once no type would undo it)
    const [da, db] = both('func f(x: u8, y: u16) -> i32 {\n let b = 300\n let c = y\n c += b\n if b < x {}\n return c as i32\n}', 'func f(x: u8, y: u16) -> i32 {\n let c = y\n let b = 300\n c += b\n if b < x {}\n return c as i32\n}', ['b', 'c'])
    expect([da, db]).toEqual([['u16', 'u16'], ['u16', 'u16']])
  })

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
    expect(errs('data a = 9223372036854775808')).toEqual(['cannot assign int(9223372036854775808) to i64'])
    // and a constant repeated is checked against the element type it is given
    expect(errs('func f() -> i64 {\n let a = [9223372036854775808; 2]\n return a[0]\n}')).toEqual(['cannot assign int(9223372036854775808) to i64'])
    // also in a data's value, and there an empty one has no type either
    expect(errs('data a = [9223372036854775808; 2]')).toEqual(['cannot assign int(9223372036854775808) to i64'])
    expect(errs('data a = [[]; 2]')).toEqual(['cannot infer element type of empty array literal'])
    // an empty row beside one that is not is no array of one type
    expect(errs('func f() {\n let a = &[[], [1]]\n}')).toEqual(['cannot infer element type of empty array literal'])
    // and a none laid out with nothing to type it has no type
    const none = 'none takes its type from where it is used: give it one, as in let p: ?*u8 = none'
    expect(errs('func f() {\n let a = &[none]\n}')).toEqual([none])
    expect(errs('global a = &[none]')).toEqual([none])
    expect(errs('func f() {\n let a = [(none, 1)]\n}')).toEqual([none])
    expect(errs('global a = [(none, 1)]')).toEqual([none])
    // a constant laid out is of its default type, which has to hold it
    expect(errs('func f() -> i64 {\n let a = &9223372036854775808\n return a.*\n}')).toEqual(['cannot assign int(9223372036854775808) to i64'])
    expect(errs('func f() -> i64 {\n let a = &(9223372036854775808, 1)\n return a.1\n}')).toEqual(['cannot assign int(9223372036854775808) to i64'])
  })

  test('a variable is the widest type its typed uses accept', () => {
    expect(typeOf(`${fns}func f(x: u8) -> i32 {\n let total = 0\n total += x\n return total\n}`, 'total')).toBe('i32')
    expect(typeOf(`${fns}func f() {\n let v = 0\n f8(v)\n wide(v)\n}`, 'v')).toBe('u8')
  })

  test('with no typed use it is the least type that holds what flows in', () => {
    expect(typeOf(`func f(xs: []u32) -> f64 {\n let total = 0\n for x in xs { total += x }\n return total / xs.len\n}`, 'total')).toBe('f64')
    expect(typeOf(`func f(x: u8) {\n let t = 0\n t += x\n}`, 't')).toBe('u8')
    expect(typeOf('func f() {\n let t = 0\n}', 't')).toBe('i32')
    expect(typeOf('func f() {\n let t = 5000000000\n}', 't')).toBe('i64')
  })

  test('upper bounds flow back through copies, and solutions forward', () => {
    const src = `${fns}func f() -> u64 {\n let a = 0\n let b = a\n f8(a)\n return wide(b)\n}`
    expect(typeOf(src, 'a')).toBe('u8')
    expect(typeOf(src, 'b')).toBe('u64')
    expect(typeOf(`func f(x: u8) -> i32 {\n let t = 0\n t += x\n let r = t\n return r\n}`, 't')).toBe('i32')
  })

  test('the order uses are written in does not matter', () => {
    expect(typeOf(`${fns}func f(a: u8, b: u16) -> u64 {\n let v = a\n v = b\n return wide(v)\n}`, 'v')).toBe('u64')
    expect(typeOf(`${fns}func f(a: u8, b: u16) -> u64 {\n let v = b\n v = a\n return wide(v)\n}`, 'v')).toBe('u64')
  })

  test('a use bounds whatever flows into the value used: copies, tuple elements, generic results, operands', () => {
    const id = 'func id(comptime T: type, v: T) -> T => v\nfunc to8(v: u8) -> u8 => v\n'
    // (a typed site of a value computed from a variable of constants, and a
    // typed operand it meets, are uses of it: #480)
    expect(typeOf(`${fns}func f() -> u64 {\n let v = 0\n return wide(v + 1)\n}`, 'v')).toBe('u64')
    expect(typeOf('func f() -> u8 {\n let a = 1\n return a + 1\n}', 'a')).toBe('u8')
    for (const lines of [['to8(n)', 'let r = n < b'], ['let r = n < b', 'to8(n)']]) {
      expect(typeOf(`${id}func f(b: u64) -> bool {\n let n = 1\n ${lines.join('\n ')}\n return r\n}`, 'n')).toBe('u8')
    }
    // (a use flows back through copies, tuple elements and generic results:
    // #481)
    expect(typeOf(`${id}func f() -> u8 {\n let a = 1\n let b = (a, 0).0\n return b\n}`, 'a')).toBe('u8')
    expect(typeOf(`${id}func f() -> u8 {\n let a = 1\n let b = id(a)\n return b\n}`, 'a')).toBe('u8')
    for (const src of ['func f(big: u64) -> u64 {\n let c = 1\n let x = c + 1\n x = big\n return x\n}', 'func f(big: u64) -> u64 {\n let x = big\n let c = 1\n x = c + 1\n return x\n}']) {
      expect(typeOf(src, 'c')).toBe('u64')
    }
    // (and through operators, to what an operator's value is computed from:
    // #487; not a shift's count)
    for (const first of ['let bit = 1 << a', 'let bit = 1']) {
      const src = `func f(x: u32, a: u32) -> u32 {\n ${first}\n let mask = bit - 1\n return x & mask\n}`
      expect([typeOf(src, 'bit'), typeOf(src, 'mask')]).toEqual(['u32', 'u32'])
    }
    expect(typeOf('func f(big: u64) -> u64 {\n let c = 1\n let x = 1 << c\n x = big\n return x\n}', 'c')).toBe('i32')
    for (const src of ['func f(x: u64) -> u64 {\n let k = 3\n let scale = k * 2\n return x * scale\n}', 'func f(x: u64) -> u64 {\n let k = 3\n let r = x\n let scale = k * 2\n r = r * scale\n return r\n}']) {
      expect([typeOf(src, 'k'), typeOf(src, 'scale')]).toEqual(['u64', 'u64'])
    }
    // (an integer use is narrower than the float that holds it: a variable
    // of constants that goes to both is the integer, in either order)
    const float = (lines: string[]) => errs(`func f(y: f64) -> f64 {\n let n = 1\n ${lines.join('\n ')}\n return s\n}`)
    expect(float(['let k: u8 = n', 'let s = n + y'])).toEqual([])
    expect(float(['let s = n + y', 'let k: u8 = n'])).toEqual([])
    // (a variable of a typed value is a register too: of the type what an
    // operator computed from it is used as, #498, and of the type of the
    // operand it meets in a comparison, as an operator there is, #504)
    expect(typeOf('func f(x: u8, b: u64) -> bool {\n let a = x\n return a < b\n}', 'a')).toBe('u64')
    expect(typeOf('func f(x: u8) -> i32 {\n let a = x\n let s = a + 1\n return s\n}', 'a')).toBe('i32')
    // (an if is a register: its branches flow in each by itself, #485)
    expect(typeOf('func f(p: bool, a: u16) -> u32 {\n let v = if p { a } else { 70000 }\n return v\n}', 'v')).toBe('u32')
    // (with no use, a branch's constant takes its default type, as in an if alone)
    expect(typeOf('func f(p: bool, a: u16) -> bool {\n let v = if p { a } else { 70000 }\n return v > 0\n}', 'v')).toBe('i32')
    // (two variables of constants that meet are one register's operands:
    // neither's first guess is a type for the other)
    expect(typeOf('func f() -> u64 {\n let a = 40000\n let b = 40000\n a = a + b\n return a\n}', 'b')).toBe('u64')
    expect(typeOf('func f() -> u64 {\n let a = 40000\n let b = 40000\n a += b\n return a\n}', 'b')).toBe('u64')
    expect(typeOf('func f(x: u8) -> bool {\n let a = 1\n let b = 2\n let c: u8 = a\n return a < b\n}', 'b')).toBe('u8')
    // (a variable a branch declares takes the site its value goes to, where
    // the call was looked at first: the scope's variable, not the look's)
    expect(typeOf('func to_u8(v: u8) -> u8 => v\nfunc f(s: i8) -> u8 => to_u8(if s < 3 {\n let j = 0\n j\n} else { 5 })', 'j')).toBe('u8')
    // (a use reaches the argument of a generic whose result is its type
    // whatever was looked at before: by itself, in a builtin, in either form)
    expect(typeOf(`${id}func f() -> u64 {\n let v = 200:u16\n return id(v)\n}`, 'v')).toBe('u64')
    expect(typeOf(`${id}func f() -> u64 {\n let v = 200:u16\n return abs(id(v))\n}`, 'v')).toBe('u64')
    expect(typeOf(`${id}func f() -> u64 {\n let v = 200:u16\n return id(v).abs()\n}`, 'v')).toBe('u64')
    // (a value computed and given its type is a use of what it is computed
    // from, as a typed let of it is, and of a variable by itself)
    expect(typeOf('func f(x: u8) -> u64 {\n let v = x\n v += 255\n return (v + 1):u64\n}', 'v')).toBe('u64')
    expect(typeOf('func f(x: u8) -> u64 {\n let v = x\n v += 255\n let r: u64 = v + 1\n return r\n}', 'v')).toBe('u64')
    expect(typeOf('func f(x: u8) -> u64 {\n let v = x\n v += 255\n return v:u64 + 1\n}', 'v')).toBe('u64')
    expect(errs('func wide(v: i64) -> i64 => v\nfunc f(m: u8, a: u8) -> i64 {\n let v = m\n let k = (a / v):u8\n return wide(v & 3) + k\n}')).toEqual([])
    // (a cap is of the signedness of what the variable holds in the end,
    // whatever it was taken for when the cap was met)
    const tbl = 'data tbl = mut [0:u32; 16]\n'
    expect(typeOf(`${tbl}func f(n: u32) -> u32 {\n let i = 7\n i = i - n\n return (tbl as [*]u32)[i]\n}`, 'i')).toBe('u32')
    expect(typeOf(`${tbl}func f(n: u32) -> u32 {\n let i = 7\n i -= n\n return (tbl as [*]u32)[i]\n}`, 'i')).toBe('u32')
    expect(typeOf(`${tbl}func f(n: u32, p: bool) -> u32 {\n let i = 7\n i = i - n\n return (tbl as [*]u32)[if p { 2 } else { i }]\n}`, 'i')).toBe('u32')
    expect(typeOf(`${tbl}func f(n: i32) -> u32 {\n let i = 7\n i = i - n\n return (tbl as [*]u32)[i]\n}`, 'i')).toBe('i32')
    expect(typeOf(`${tbl}func f(n: u32) -> u32 {\n let i = 7\n let w = n\n w = i\n return (tbl as [*]u32)[i]\n}`, 'i')).toBe('u32')
    // (a use reaches a receiver as it does an argument, whatever the call's
    // value goes to: a let with a type or with none, a return)
    for (const use of ['let r = v.abs()\n return r', 'let r: u64 = v.abs()\n return r', 'return v.abs()', 'let r = v.max(x)\n return r', 'return v.id()']) {
      expect(typeOf(`${id}func f(x: u8) -> u64 {\n let v = x\n v += 1\n ${use}\n}`, 'v')).toBe('u64')
    }
    // (a cap is of the signedness of what the variable holds but for
    // itself: `i += n` holds what `n` is, whatever wide site `i` goes to)
    const g = 'global g: i64 = 0\n'
    expect(typeOf(`${g}func f(n: u32, xs: [*]u32) -> i64 {\n let i = 3\n let r = xs[i]\n i += n\n g = i\n return g\n}`, 'i')).toBe('u32')
    expect(typeOf(`${g}func f(n: u32, xs: [*]u32) -> i64 {\n let i = 3\n let r = xs[i]\n i = n\n g = i\n return g\n}`, 'i')).toBe('u32')
    expect(typeOf(`${g}func f(a: u8, b: u8, xs: [*]u32) -> u32 {\n let k = a + b\n g = k\n return xs[k & 7]\n}`, 'k')).toBe('u32')
    // (a ranged operand meets as its type does)
    for (const cond of ['i < (h & 3)', 'i < h % 5', 'i < (h >> 60)']) {
      const src = `func f(h: u64) -> bool {\n let i = 2\n return ${cond}\n}`
      expect(errs(src)).toEqual([])
      expect(typeOf(src, 'i')).toBe('u64')
    }
    // (a constant the type that flows in does not hold takes its default
    // type, with no use: -2 beside a u8 is an i32)
    expect(typeOf('func f(a: u8) -> u8 {\n let v0 = 127\n let v1 = ((-2) + v0) - 127\n v1 &= a\n return 0\n}', 'v1')).toBe('i32')
    expect(errs('func f(a: u8) -> u8 {\n let v0 = 127\n let v1 = ((-2) + v0) - 127\n v1 &= a\n return 0\n}')).toEqual([])
    // (a cap that reaches a variable through an operator is solved as one
    // that reaches it directly)
    for (const at of ['xs[k + 1]', '(xs + (k + 1))[0]', 'xs[k]']) {
      const src = `func f(a: u32, b: u64, xs: [*]u8) -> u64 {\n let k = a\n return b + k + ${at}\n}`
      expect(errs(src)).toEqual([])
      expect(typeOf(src, 'k')).toBe('u32')
    }
    // (a builtin's method form is the call it is: its receiver is a register still)
    expect(typeOf('func f(x: u8) -> u64 {\n let v = x\n let z = v.abs() == 0\n v += 1\n return v\n}', 'v')).toBe('u64')
    expect(typeOf('func f(x: u8) -> u64 {\n let v = x\n let z = abs(v) == 0\n v += 1\n return v\n}', 'v')).toBe('u64')
    // (a bound reaches each branch of an if)
    expect(typeOf('func f(xs: [*]u8, p: bool, a: u32, b: u64) -> u64 {\n let k = a\n return b + k + xs[if p { k } else { 0 }]\n}', 'k')).toBe('u32')
    // (a branch flows in as what it is by itself, whatever the if joins at;
    // 70000 is no u16, and with no use the variable is its default type)
    expect(typeOf('func f(p: bool, m: u8, w: u16) -> u32 {\n let v = if p { ~m } else { w }\n v = 70000\n return v as u32\n}', 'v')).toBe('i32')
    // (an index, a range's bound and a count cap a register at 32 bits of
    // its signedness, #498, and widen none: a u8 index stays a u8)
    expect(typeOf('func f(xs: []u8, count: u64) -> u64 {\n let left = xs.len\n let _ = xs[..left]\n return count + left\n}', 'left')).toBe('u32')
    expect(typeOf('func f(xs: *[16]u8, b: u8) -> u8 {\n let i = b\n return xs[i >> 4]\n}', 'i')).toBe('u8')
  })

  test('a use too narrow for what flows in is refused there, as if the type were written', () => {
    expect(errs(`${fns}func f(a: u8, b: u16) -> u8 {\n let v = a\n v = b\n return f8(v)\n}`)).toEqual(['argument 1: cannot assign u16 to u8'])
    expect(errs('func f() -> u8 {\n let t = 300\n return t\n}')).toEqual(['cannot assign int(300) to u8'])
  })

  test('a variable is the least type that holds what flows in: an i8 and a u8 give an i16', () => {
    expect(typeOf('func f(a: i8, b: u8) -> i16 {\n let v = a\n v = b\n return v\n}', 'v')).toBe('i16')
    expect(typeOf('func f(a: u32, b: i32) {\n let v = a\n v = b\n}', 'v')).toBe('i64')
    expect(errs('func f(a: i8, b: u8) -> i8 {\n let v = a\n v = b\n return v\n}')).toEqual(['cannot assign i16 to i8'])
  })

  test('a u64 and a signed type, or a float and an integer it does not hold, meet at no type', () => {
    expect(errs('func f(a: u64, b: i8) {\n let v = a\n v = b\n}')).toEqual(["'v' takes a u64 and an i8: they meet at no type, write its type"])
    // (a float flows in: the variable is a float, and the integer is converted)
    expect(typeOf('func f(a: u32, b: f64) {\n let v = a\n v = b\n}', 'v')).toBe('f64')
    expect(typeOf('func f(a: u32, b: f32) {\n let v = a\n v = b\n}', 'v')).toBe('f64')
    expect(errs('func f(a: u64, b: f64) {\n let v = a\n v = b\n}')).toEqual(["'v' takes a u64 and an f64: an integer and a float meet at no type, convert one with 'as'"])
  })

  test('what has no one type is said once, where it starts, in either order of the lets', () => {
    const noType = (name: string, a: string, b: string) => `'${name}' takes ${a} and ${b}: they meet at no type, write its type`
    // (a variable refused for its own inputs is said, never compiled as some type)
    expect(errs('func f(h: u64, c: i32) -> u64 {\n let v = h\n v += c\n return v\n}')).toEqual([noType('v', 'a u64', 'an i32')])
    // (a cycle of no type says so once, at its first variable by name, in
    // either order)
    const swap = (first: string, second: string) => `func f(s: i8, b: u16, h: u64) -> u8 {\n ${first}\n ${second}\n v1 = h\n (v1, v0) = (v0, v1)\n return v1\n}`
    expect([errs(swap('let v0 = s', 'let v1 = b')), errs(swap('let v1 = b', 'let v0 = s'))]).toEqual([[noType('v0', 'an i8', 'a u64')], [noType('v0', 'an i8', 'a u64')]])
    // (of no type for the site of the variable it is copied to: said at it,
    // and the copy says nothing more)
    expect(errs('func f(e: i64) -> u64 {\n let v = e\n let w = v\n return w\n}')).toEqual(["'v' takes an i64, but goes to a u64: they meet at no type, write its type"])
    // (a receiver is the variable it is: a method call is a call)
    const size = 'func size(comptime T: type, v: T) -> u32 => sizeof(T)\n'
    expect(errs(`${size}func f(e: i64, h: u64) -> i64 {\n let v = e\n let n = v.size()\n v -= h\n return v / 2\n}`)).toEqual([noType('v', 'an i64', 'a u64')])
    expect(typeOf(`${size}func f(a: u8) -> f64 {\n let v = 3.5\n v = max(v, a)\n let n = v.size()\n return v\n}`, 'v')).toBe('f64')
    // (one of constants, copied, compared with a u64 and meeting an i64:
    // the narrowest of them, a u32, in either order)
    const meets = (first: string, second: string) => `func f(e: i64, h: u64) -> u32 {\n let hits: u32 = 0\n ${first}\n ${second}\n v2 += e\n let c5 = v1\n let cc5 = c5\n if cc5 >= h { hits += 1 }\n v2 = min(v2, v1)\n return hits\n}`
    expect([typeOf(meets('let v1 = 255', 'let v2 = 70000'), 'v1'), typeOf(meets('let v2 = 70000', 'let v1 = 255'), 'v1')]).toEqual(['u32', 'u32'])
    const sites = (first: string, second: string) => `func to_u64(v: u64) -> u64 => v\nfunc f() -> i32 {\n ${first}\n ${second}\n let _ = to_u64(v2)\n if v1 <= v2 { return 0 }\n return v1\n}`
    // (a use an operand gives that its constants do not fit gives way: the
    // other operand is widened)
    for (const order of [['let v1 = 100000', 'let v2 = 200'], ['let v2 = 200', 'let v1 = 100000']]) {
      expect([typeOf(sites(order[0], order[1]), 'v1'), typeOf(sites(order[0], order[1]), 'v2')]).toEqual(['i32', 'u16'])
    }
    // (an operator meets an integer type and a float at the float, as
    // written; v0 / 3.0 is used as an f64, and so is v0, a register)
    const floats = (first: string, second: string) => `func f(x: f32, a: u8) -> f64 {\n ${first}\n ${second}\n v0 = v1\n v0 += a\n v0 += 2.0\n return v0 / 3.0\n}`
    expect([typeOf(floats('let v0 = 1', 'let v1 = x'), 'v0'), typeOf(floats('let v1 = x', 'let v0 = 1'), 'v0')]).toEqual(['f64', 'f64'])
    // (the least type that holds both, through a cycle of copies too)
    expect(typeOf('func f(s: i8, b: u8) -> bool {\n let v = s\n let w = b\n v = w\n w = v\n return w > 0\n}', 'w')).toBe('i16')
    expect(typeOf('func f(a: u32, b: i32) -> bool {\n let v = a\n v += b\n return v > 0\n}', 'v')).toBe('i64')
    // (an integer given to a float it does not fit is refused where it is given)
    const h6 = errs('func f(d: u32, e: i64) -> u32 {\n let v3 = d\n let v1 = d\n let v2 = e\n let t0: f32 = v2\n v3 = v1 + v2\n let v4 = e\n v1 = v4\n v4 = v3 + 2.0\n return 0\n}')
    expect(h6).toEqual(['cannot assign i64 to f32'])
    // (a generic's result through a method is a copy of its receiver: the
    // cycle of no type it is in says so)
    const id = 'func id(comptime T: type, v: T) -> T => v\n'
    const loops = errs(`${id}export func f(d: u32, h: u64) -> u32 {\n let hits: u32 = 0\n let v0 = 5000000000\n let v1 = d\n let v3 = v1\n let v4 = h\n let r3 = v3.id()\n if r3 > v0 { hits += 1 }\n let t4: i32 = v1\n loop {\n v1 += v4\n if v3 > v1 { break }\n }\n loop {\n v1 += v0\n if v3 > v1 { break }\n }\n return hits\n}`)
    // (v1 takes a u64, and is given to an i32: said there)
    expect(loops).toEqual(['cannot assign u64 to i32'])
  })

  test('the body is checked last with each variable of its solved type, as if written: that check is its verdict', () => {
    const id = 'func id(comptime T: type, v: T) -> T => v\n'
    // (rounds that go round, here two generics' inference against a copy,
    // stop where they come back, whatever other variables there are; one
    // of no type only for a refused value is of its value's type in the
    // last check, which says the refusal)
    const two = 'func two(comptime T: type, v: T, w: T) -> T => v\n'
    const going = (extra: string) => errs(`${id}${two}func f(a: u8, b: u16) -> u64 {\n let v2 = b\n let g3 = id(two(a, v2))\n v2 = g3\n${extra} return 0\n}`)
    const said = ['argument 2: cannot assign u16 to u8']
    expect([going(''), going(' let z = 1\n'), going(' let z = 1\n let y = z\n')]).toEqual([said, said, said])
    expect(errs(`${id}func f(h: u64, s: i32) -> u32 {\n let v2 = h\n let g3 = id(s + v2)\n v2 = g3\n return 0\n}`)).toEqual(["'v2' takes a u64, but goes to an i32: they meet at no type, write its type"])
    // (what flows into a receiver's fixed type is checked as written: a
    // shift has its value's type, which an i32 holds)
    expect(errs(`${id}func f(b: u16, d: u32) -> i32 {\n let v1 = b\n let v2 = -32769\n let r0 = v2.id()\n v2 = v1 << d\n return v2\n}`)).toEqual([])
    expect(errs(`${id}func f(b: u16, d: u64) -> i32 {\n let v2 = -32769\n let r0 = v2.id()\n v2 = b << d\n return v2\n}`)).toEqual([])
    expect(errs(`${id}func f(b: u32, d: u8) -> i32 {\n let v2 = -32769\n let r0 = v2.id()\n v2 = b << d\n return v2\n}`)).toEqual(['cannot assign i64 to i32'])
  })

  test('a constant of a type of its own is a typed value in a branch, in either order', () => {
    const branch = (one: string, two: string) => `func f(c: bool) -> u64 {\n let a = 1:u8\n let b = if c { ${one} } else { ${two} }\n return b as u64\n}`
    expect(typeOf(branch('a', '1:u64'), 'b')).toBe('u64')
    expect(typeOf(branch('1:u64', 'a'), 'b')).toBe('u64')
    expect(typeOf(branch('a', '(300 as u16)'), 'b')).toBe('u16')
    expect(typeOf(branch('a', '1'), 'b')).toBe('u8')
  })

  test('a constant shifted is a constant until its place types it, and so is what is computed of it and constants', () => {
    const ok = [
      'func f(x: u32, n: u32) -> u32 => x & ((1 << n) - 1)',
      'func f(n: u32) -> u32 => (1 << n) - 1',
      'func f(a: u32, b: u32) -> u32 => (1 << a) | (1 << b)',
      'func f(n: u32) -> u32 => (1) << n',
      'func f(n: u32) -> u32 => (2 - 1) << n',
      'func f(n: u32) -> u32 => ~0 << n',
      'func f(x: u32, n: u32) -> u32 => x & ~(~0 << n)',
      'def three = 1 + 2\nfunc f(n: u32) -> u32 => three << n',
      'def wide = 1 << 40\nfunc f(n: u32) -> u64 => wide << n',
      'func f(n: u32) -> u64 => (1 << 5) << n',
      'func f(a: u32, b: u32) -> u64 => (1 << a) << b',
      'func f(p: bool, n: u32, x: u64) -> u64 {\n let v = if p { 1 << n } else { x }\n return v\n}',
      'func f(x: i64, n: u32) -> i64 => x & ((1 << n) - 1)',
    ]
    for (const source of ok) expect([source, errs(source)]).toEqual([source, []])
    expect(typeOf('func f(n: u32) -> i32 {\n let m = (1 << n) - 1\n return m\n}', 'm')).toBe('i32')
    // (a variable of it is one of constants, as let bit = 1 is: its type
    // is not given back through bit - 1)
    const through = (value: string) => errs(`func f(x: u32, a: u32) -> u32 {\n let bit = ${value}\n let mask = bit - 1\n return x & mask\n}`)
    expect(through('1 << a')).toEqual(through('1'))
  })

  test('a constant shift is as wide as its value, whatever its counts, and each of its steps is checked at that width', () => {
    expect(errs('func f(n: u8) -> u8 => (1 << n) << 40')).toEqual(['shift count 40 is not below the width of u8, 8 bits'])
    expect(errs('func f() -> u8 => (1 << 1:u8) + 255')).toEqual(['cannot assign int(257) to u8'])
    expect(errs('func f() -> u8 => -(1 << 1:u8)')).toEqual(['cannot assign int(-2) to u8'])
    expect(errs('func f(comptime T: int, x: T, n: u32) -> T => x << (256 << n)')).toEqual([])
    expect(errs('func g(comptime T: int, n: T) -> u64 => (1 << n) << n\nexport func h(n: u8) -> u64 => g(n)')).toEqual([])
  })

  test('an if of constants and constant shifts, and min and max of them, is a constant shift', () => {
    const ok = [
      'export func f(n: u32, p: bool) -> i32 {\n let v = if p { 1 << n } else { 0 }\n return v\n}',
      'export func g(n: u32, p: bool, x: i64) -> i64 {\n let v = x\n v = if p { 1 << n } else { 1 }\n return v\n}',
      'export func h(n: u32, p: bool, x: i64) -> bool => (if p { 1 << n } else { 0 }) == x',
      'export func k(n: u32, p: bool, x: i64) -> i64 => x + if p { 1 << n } else { 2 << n }',
      'export func m(n: u32, p: bool) -> u64 {\n let v = if p { 1 << n } else { 2 << n }\n return v\n}',
      'export func f(n: u32, z: u64) -> u64 => max(z, 1 << n)',
      'export func f(a: u32, b: u32) -> u64 => max(1 << a, 1 << b)',
    ]
    for (const source of ok) expect([source, errs(source)]).toEqual([source, []])
    expect(typeOf('export func m(n: u32, p: bool) -> u64 {\n let v = if p { 1 << n } else { 2 << n }\n return v\n}', 'v')).toBe('u64')
  })

  test('a constant its register\'s type does not hold takes its default type, with no use', () => {
    expect(typeOf('func f(x: u8) -> u32 {\n let v = 300\n v = x\n return v\n}', 'v')).toBe('u32')
    expect(typeOf('func f(x: u8) {\n let v = 300\n v = x\n}', 'v')).toBe('i32')
    expect(typeOf('func f(x: u8) {\n let v = -1\n v = x\n}', 'v')).toBe('i32')
    expect(typeOf('func f(x: i8) {\n let v = 200\n v = x\n}', 'v')).toBe('i32')
    // (an operator's and a comparison's too; a use that does not hold it is an error)
    expect(errs('func f(x: u8) -> bool => x < 300')).toEqual([])
    expect(errs('func f(x: u8) -> u8 => x + 300')).toEqual(['cannot assign int(300) to u8'])
    expect(errs('func f(x: u64) -> bool => x > -1')).toEqual(['cannot assign int(-1) to u64'])
    // (after what flows in, as a default: whatever order it comes in, 2^32
    // beside a u8 and an i64 is an i64)
    const order = (one: string, two: string) => typeOf(`func f(a: u8, e: i64) {\n let v = 4294967296\n ${one}\n ${two}\n}`, 'v')
    expect([order('v = a', 'v = e'), order('v = e', 'v = a')]).toEqual(['i64', 'i64'])
  })

  test('a value of a type parameter is shifted by a count of any integer type, and keeps its type', () => {
    expect(errs('func sh(comptime T: int, x: T, n: u32) -> T => x << n\nexport func e(x: u8, n: u32) -> u8 => sh(x, n)')).toEqual([])
    expect(errs('func sh(comptime T: int, comptime U: int, x: T, n: U) -> T => x >>> n\nexport func e(x: u8, n: u64) -> u8 => sh(x, n)')).toEqual([])
    expect(errs('func sh(comptime T: int, x: T, n: u32) -> T {\n let y = x\n y <<= n\n return y\n}\nexport func e(x: u16, n: u32) -> u16 => sh(x, n)')).toEqual([])
    expect(errs('func sh(comptime T: int, comptime U: int, x: T, n: U) -> T {\n let y = x\n y >>= n\n return y\n}\nexport func e(x: u16, n: i8) -> u16 => sh(x, n)')).toEqual([])
    const wide = 'shift count 8 is not below the width of every type T: int may be, which is 8 bits at least'
    expect(errs('func t(comptime T: int, x: T) -> T => x << (8:u32)')).toEqual([wide])
    expect(errs('func s(comptime T: int, x: T) -> T {\n let y = x\n y <<= (8:u32)\n return y\n}')).toEqual([wide])
    expect(errs('func sh(comptime T: num, x: T, n: u32) -> T => x << n')).toEqual(["'<<' needs T to be int, and T is num: declare comptime T: int"])
  })

  test('a complemented constant shift has the width of what it is used with', () => {
    expect(errs('func f(x: u64, n: u32) -> u64 => x | ~(1 << n)')).toEqual([])
    expect(errs('func f(x: u64, n: u32) -> u64 => x & -(1 << n)')).toEqual([])
  })

  test('assignments of the same type are compared as one input, however many', () => {
    const many = (extra: string) => `func f(x: u8, y: i64${extra}) -> u8 {\n let v = x\n${' v = x\n'.repeat(2000)} return v\n}`
    const t0 = performance.now()
    expect(errs(many(''))).toEqual([])
    expect(errs(`func f(x: u64, y: i8) -> u64 {\n let v = x\n${' v = x\n'.repeat(1000)} v = y\n${' v = x\n'.repeat(1000)} return 0\n}`)).toEqual([
      "'v' takes a u64 and an i8: they meet at no type, write its type",
    ])
    expect(performance.now() - t0).toBeLessThan(5000)
  })

  test('a chain of copies is solved in a time of its length, typed, of constants, or of no type', () => {
    const chain = (first: string) => {
      const lets = Array.from({ length: 4999 }, (_, i) => ` let v${i + 1} = v${i}\n`).join('')
      return parse(`func f(x: i32, y: f32) -> i32 {\n let v0 = ${first}\n${lets} return v4999\n}`).module as Parameters<typeof typecheck>[0]
    }
    const [typed, constants, none] = [chain('x'), chain('1'), chain('x\n v0 = y')]
    const t0 = performance.now()
    expect(typecheck(typed).errors).toEqual([])
    expect(performance.now() - t0).toBeLessThan(1500)
    expect(typecheck(constants).errors).toEqual([])
    expect(typecheck(none).errors.map((e) => e.message)).toEqual(['cannot assign f64 to i32'])
    expect(performance.now() - t0).toBeLessThan(4500)
    // (a constant on every link: each is solved from its own and those
    // before it, and the walks before are kept once, not again for each)
    const lets = Array.from({ length: 1999 }, (_, i) => ` let v${i + 1} = v${i}\n v${i + 1} = ${i + 1}\n`).join('')
    const each = parse(`func f() -> i32 {\n let v0 = 0\n${lets} return v1999\n}`).module as Parameters<typeof typecheck>[0]
    const t1 = performance.now()
    expect(typecheck(each).errors).toEqual([])
    expect(performance.now() - t1).toBeLessThan(1500)
  }, 30_000)

  test('a long path through a flow is followed without a call for each step', () => {
    // (each variable takes from the next, declared after it: a path as long
    // as the body, which a walk by calls would follow by as many calls)
    const n = 9000
    const lets = Array.from({ length: n }, (_, i) => ` let v${i} = x\n`).join('')
    const steps = Array.from({ length: n - 1 }, (_, i) => ` v${i} = v${i + 1} + x\n`).join('')
    expect(errs(`func f(x: f32) -> f32 {\n${lets}${steps} return v0\n}`)).toEqual([])
  }, 30_000)

  test('what a value is made of flows in, never a guess at its type, and no variable of no type is unsaid', () => {
    const noType = (name: string, a: string, b: string) => `'${name}' takes ${a} and ${b}: they meet at no type, write its type`
    const id = 'func id(comptime T: type, v: T) -> T => v\n'
    const solved = (src: string, name: string) => {
      expect(errs(src)).toEqual([])
      return typeOf(src, name)
    }
    // (a constant shifted by a variable is of its type; an element of a tuple
    // literal is that element; a generic's result of its argument's type is
    // a copy of it, also as a method)
    expect(solved('func f(h: u64) -> u64 {\n let v = 1\n v = 1 << v\n v = h\n return v\n}', 'v')).toBe('u64')
    expect(solved('func f(a: u8, h: u64) -> u64 {\n let v = 1\n v = (v, a).0\n v = h\n return v\n}', 'v')).toBe('u64')
    // (a receiver is the variable it is, of its whole-function type: a
    // method call is a call)
    expect(errs(`${id}func f(b: u16, h: u64) -> u32 {\n let v0 = 200\n let v2 = v0 * b\n let v3 = v2.id()\n v0 = v3 - h\n return 0\n}`)).toEqual([])
    expect(errs(`${id}func f(b: u16, h: u64) -> u64 {\n let v1 = b\n let v2 = v1\n let v3 = v2.id()\n v1 = h\n return v3\n}`)).toEqual([])
    const size = 'func size(comptime T: type, v: T) -> u32 => sizeof(T)\n'
    expect(errs(`${size}func f(h: u64) -> u32 {\n let v0 = 70000\n let n1 = v0.size()\n v0 += h\n return n1\n}`)).toEqual([])
    // (what the flow does not follow is said, never compiled: here the
    // refused shift, at its value's type)
    expect(errs('func f(c: i32) -> u32 {\n let v = 1.5\n v = c << v\n return 0\n}')).toEqual(["'<<' needs integer operands, not f64"])
    expect(typeOf('func f(s: i8, d: u32) -> u32 {\n let v1 = s\n v1 = d << v1\n return 0\n}', 'v1')).toBe('i64')
    // (an operator meets at the least float that holds its integers, through
    // a variable as written; one that holds none is said at the operator)
    expect(solved('func f(b: u16, x: f32) -> bool {\n let v = b\n let w = v + x\n return w > 0.0\n}', 'w')).toBe('f32')
    expect(solved('func f(b: u16, x: f32) -> bool {\n let w = b + x\n return w > 0.0\n}', 'w')).toBe('f32')
    expect(solved('func f(x: u8) -> f32 {\n let total = 0.0\n total = total + x\n return total\n}', 'total')).toBe('f32')
    expect(solved('func f(d: u32, x: f32) -> bool {\n let v = d\n let w = v + x\n return w > 0.0\n}', 'w')).toBe('f64')
    expect(errs('func f(d: u64, x: f32) -> bool {\n let v = d\n let w = v + x\n return w > 0.0\n}')).toHaveLength(1)
    // (a cycle says so once, in either order of the lets)
    const cycle = (lets: string[]) => errs(`func f(h: u64, c: i32, p: bool) -> bool {\n ${lets.join('\n ')}\n if p { a = b + h }\n if p { b = d + c }\n if p { d = a }\n return a > 0\n}`)
    // (a generic's result is a copy of the arguments given for parameters of
    // its type, no others)
    expect(solved('func first(comptime T: type, x: T, ignore: i64) -> T => x\nfunc f(a: u8, r: i64) -> u8 {\n let v = a\n let b = first(v, r)\n return b\n}', 'b')).toBe('u8')
    // (a ranged value flows in as its type)
    expect(solved('func f(q: u32#8) -> bool {\n let a = 0\n a = q\n return a > 1\n}', 'a')).toBe('u32')
    // (a hint names no function a name of the body hides there)
    const hidden = 'func Ptr(comptime T: type, comptime h: (u32) -> u32) -> type => (p: *T, n: u32)\nfunc hash(k: u32) -> u32 => k\nfunc f(p: Ptr(u32, hash), hash: u32) -> u32 {\n let a = p\n return a.n + hash\n}'
    expect(checkModule(hidden).written(hidden.indexOf('let a') + 4)).toBeNull()
    // (a chain of shifts is followed once, each part once)
    const chain = `func f(x: u32) -> u32 {\n let v = x\n let w = v${' << 1'.repeat(30)}\n return w\n}`
    const start = performance.now()
    expect(solved(chain, 'w')).toBe('u32')
    expect(performance.now() - start).toBeLessThan(1000)
    const once = [noType('a', 'a u64', 'an i32')]
    expect([cycle(['let a = 0', 'let b = 0', 'let d = 0']), cycle(['let d = 0', 'let b = 0', 'let a = 0'])]).toEqual([once, once])
  })

  test('a variable declared in a branch flows on from it', () => {
    expect(typeOf('func f(x: u8, c: bool) -> i32 {\n let r = if c {\n  let t = x\n  t += x\n  t\n } else { x }\n return r\n}', 't')).toBe('i32')
  })

  test('an element of an array literal at a typed site goes to the element type', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let t = x\n t += x\n let a: [1]i32 = [t]\n return a[0]\n}', 't')).toBe('i32')
  })

  test('the narrowest type of its uses need not be written: an i64 and a u64 meet at u32', () => {
    expect(typeOf('func s(x: i64) {}\nfunc f(x: u8) -> u64 {\n let t = x\n t += x\n s(t)\n return t\n}', 't')).toBe('u32')
  })

  test('a compound assignment carries its use back to what is added, as r = r + t does', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let t = x\n t += x\n let r = 0\n r += t\n return r\n}', 't')).toBe('i32')
  })

  test('a variable given to a generic is its whole-function type, as a receiver too', () => {
    const size = 'func size(comptime T: type, x: T) -> u32 => sizeof(T)\n'
    expect(typeOf(`${size}func f(a: u8, b: u16) -> u32 {\n let v = a\n let n = size(v)\n v = b\n return n\n}`, 'v')).toBe('u16')
    expect(typeOf(`${size}func f(a: u8, b: u16) -> u32 {\n let v = a\n let n = v.size()\n v = b\n return n\n}`, 'v')).toBe('u16')
    expect(typeOf(`${size}func f(x: u8) -> u32 {\n let t = x\n let y: i32 = t\n return t.size()\n}`, 't')).toBe('i32')
  })

  test('a receiver goes to the sites it is given to as any variable does', () => {
    const fns = 'func narrow(x: u8) -> u8 => x\nfunc size(comptime T: type, x: T) -> u32 => sizeof(T)\n'
    expect(errs(`${fns}func f(a: u16) -> u8 {\n let v = a\n return v.narrow()\n}`)).toEqual(['receiver: cannot assign u16 to u8'])
    expect(errs(`${fns}func f(a: u16) -> u8 {\n let v = a\n let n = v.size()\n return narrow(v)\n}`)).toEqual(['argument 1: cannot assign u16 to u8'])
  })

  test('a variable of constants goes to the typed operands it meets', () => {
    expect(typeOf('func f(n: u32) -> u32 {\n let i = 0\n while i < n { i += 1 }\n return i\n}', 'i')).toBe('u32')
    expect(typeOf('func f(n: u32) -> u32 {\n let total: u32 = 0\n let i = 0\n total += i\n return total\n}', 'i')).toBe('u32')
    expect(errs('func f(n: u64) {\n let i = -1\n let b = i < n\n}')).toEqual(['cannot assign int(-1) to u64'])
    // (they are its uses: it is the narrowest type of them, which need not
    // be written)
    expect(typeOf('func f(n: u32, m: i32) -> bool {\n let i = 0\n return i < n && i < m\n}', 'i')).toBe('u16')
    expect(typeOf('func f(n: u64, m: i32) -> bool {\n let i = 0\n return i < n && i < m\n}', 'i')).toBe('u16')
  })

  test('a variable a body with named results ends in goes to them', () => {
    expect(typeOf('func f(x: u8) -> (n: i32) {\n let t = x\n t += x\n t\n}', 't')).toBe('i32')
  })

  test('the value of a repeat literal at a typed site goes to the element type', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let t = x\n t += x\n let a: [2]i32 = [t; 2]\n return a[1]\n}', 't')).toBe('i32')
  })

  test('the names a tuple value gives are its fields\' types, as if written', () => {
    const src = 'func pair(x: u8) -> (u8, u8) => (x, x)\nfunc f(x: u8) -> i32 {\n let (t, _) = pair(x)\n t += x\n return t\n}'
    expect(typeAt(checkModule(src), src.indexOf('(t, _)') + 1)).toBe('u8')
  })

  test('a compound assignment into a typed place gives its operand its type, as a use', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let t = x\n t += x\n let r: i32 = 0\n r += t\n return r\n}', 't')).toBe('i32')
    // (and caps it: seen |= v with seen: u8 keeps v a u8, used as a u32 too)
    expect(typeOf('func f(p: *[4]u8, k: u32) -> u32 {\n let bits: u32 = 0\n let seen: u8 = 0\n let v = p[k & 3]\n seen |= v\n bits = (bits << 6) | v\n return bits + seen\n}', 'v')).toBe('u8')
  })

  test('a tuple a named-result body ends in gives each variable its result', () => {
    expect(typeOf('func f(x: u8) -> (n: i32, m: i32) {\n let t = x\n t += x\n (t, t)\n}', 't')).toBe('i32')
  })

  test('a parameter of a generic whose type is no type parameter is a typed site', () => {
    expect(typeOf('func g(comptime n: u32, x: i32) -> i32 => x\nfunc f(x: u8) -> i32 {\n let t = x\n t += x\n return g(1, t)\n}', 't')).toBe('i32')
  })

  test('a struct value set through a pattern is not widened', () => {
    expect(errs('type A = (x: u8, y: u8)\ntype B = (x: u32, y: u32)\nfunc f(a: (A, u32), b: B) -> B {\n let t: B = b\n (t, _) = a\n return t\n}')).toEqual([
      "cannot assign to 't' (B) from a field of type A",
    ])
  })

  test('a variable copied into a tuple let gets no bound from it', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let t = x\n let (r, _) = (t, 2)\n t += x\n return t\n}', 't')).toBe('i32')
  })

  test('a tuple literal with names taken apart by position', () => {
    expect(errs('func f(x: u8) -> i32 {\n let (t, _) = (n: x, m: 1)\n t += x\n return t\n}')).toEqual([])
  })

  test('a name by field in a nested pattern is not widened either', () => {
    expect(errs('func f(x: u8) -> i32 {\n let ((t:, s:), _) = ((t: x, s: x), x)\n t += x\n return t\n}')).toEqual(["'t' is a u8, the field it is taken from, but its uses want an i32: a name in a nested pattern is not widened, write its type"])
  })

  test('a cycle of copies takes the type that flows in, not a default', () => {
    expect(typeOf('func f(x: u8) -> i32 {\n let a = 0\n let b = a\n a = b\n b = x\n b += x\n return b as i32\n}', 'b')).toBe('u8')
  })

  test('a pattern assignment that says nothing of a variable keeps its other errors', () => {
    expect(errs('func f(a: f64, b: u64, c: bool) {\n let v = a\n v = b\n (v, _) = if c { (a, 1) } else { (a, 2) }\n}')).toHaveLength(1)
  })

  test('a name of a nested pattern its uses would widen is an error, not a wrap', () => {
    expect(errs('func f(x: u8) -> i32 {\n let ((t, _), _) = ((x, x), x)\n t += x\n return t\n}')).toEqual([
      "'t' is a u8, the field it is taken from, but its uses want an i32: a name in a nested pattern is not widened, write its type",
    ])
    expect(errs('func f(x: u8) -> u8 {\n let ((t, _), _) = ((x, x), x)\n t += x\n return t\n}')).toEqual([])
  })

  test('wide integers are number types the uses can settle on', () => {
    expect(typeOf('func f(x: u64) -> u128 {\n let t = x\n t += x\n return t\n}', 't')).toBe('u128')
  })

  test('the names of a tuple let are inferred variables', () => {
    const src = 'func f(x: u8) -> i32 {\n let (t, b) = (x, x)\n t += x\n return t\n}'
    expect(typeAt(checkModule(src), src.indexOf('(t, b)') + 1)).toBe('i32')
  })

  test('a function in a test settles its variables', () => {
    expect(typeOf('test "t" {\n func twice(x: u8) -> i32 {\n  let t = x\n  t += x\n  return t\n }\n assert twice(200) == 400\n}', 't')).toBe('i32')
  })

  test('a long chain of variables settles', () => {
    const lets = Array.from({ length: 10 }, (_, i) => ` let v${i + 1} = v${i} + x`).join('\n')
    expect(errs(`func f(x: u8) -> i32 {\n let v0 = x\n v0 += x\n${lets}\n let z: i32 = v0\n return v10\n}`)).toEqual([])
  })

  test('a variable a branch ends in takes the bound of what the if is given to', () => {
    expect(typeOf('func f(x: u8, c: bool) -> i32 {\n let t = x\n t += x\n let r = if c { t } else { x }\n return r\n}', 't')).toBe('i32')
  })

  test('a call inside the argument of a generic is a typed site', () => {
    const src = 'func id(comptime T: type, v: T) -> T => v\nfunc wide(v: i32) -> i32 => v\nfunc f(x: u8) -> u32 {\n let a = x\n a += x\n return id(u32, wide(a) as u32)\n}'
    expect(typeOf(src, 'a')).toBe('i32')
  })

  test('an integer that flows into a float variable is converted, where the float holds it', () => {
    expect(typeOf('func f(a: f64, b: u32) {\n let v = a\n v = b\n}', 'v')).toBe('f64')
    expect(errs('func f(a: f64, b: u64) {\n let v = a\n v = b\n}')).toEqual([
      "'v' takes an f64 and a u64: an integer and a float meet at no type, convert one with 'as'",
    ])
  })

  test('a body checked again says its errors again', () => {
    expect(errs('func f() -> u8 {\n let x = 1\n let q = none\n return x\n}')).toEqual(['none takes its type from where it is used: give it one, as in let p: ?*u8 = none'])
    expect(errs('func f() -> u8 {\n let x = 1\n let q: *mut u8 = &1\n q.* = 7\n return x\n}')).toHaveLength(1)
  })

  test('what a pattern assignment gives a variable flows into it', () => {
    expect(typeOf('func f(x: u8, y: u16) {\n let a = x\n let b = 0\n (a, b) = (y, 1)\n}', 'a')).toBe('u16')
    expect(typeOf('func p() -> (u32, u32) => (5, 6)\nfunc f(x: u8) {\n let a = x\n let b = 0\n (a, b) = p()\n}', 'a')).toBe('u32')
  })

  test('a test body settles its variables too', () => {
    expect(errs(`${fns}test "t" {\n let v = 0\n assert f8(v) == 0\n}`)).toEqual([])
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

describe('constants are registers', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)

  test('integer constants given to a float are computed as floats: each has to fit, no step is checked', () => {
    expect(errs('func f() -> f64 => 7 / 2')).toEqual([])
    expect(errs('func f() -> f32 => 16777216 + 1')).toEqual([])
    expect(errs('func f() -> f32 => 1.0 * (8388608 * 4)')).toEqual([])
    expect(errs('func f() -> f32 => 1.0 * 33554432')).toEqual(['cannot assign int(33554432) to f32'])
    // (given to a float it is a float division: infinity)
    expect(errs('func f() -> f64 => 1 / 0')).toEqual([])
    expect(errs('func f() -> i32 => 1 / 0')).toEqual(["integer '/' by zero: it always traps"])
  })
})

describe('plain pointers have no default', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)
  const none = (name: string, held: string, written: string) =>
    `result '${name}' has no starting value: a named result starts at zero, and ${held} is never zero; return the value instead (-> ${written}), or make it optional`

  test('a named result neither is nor holds a plain pointer', () => {
    expect(errs('func f(p: *u8) -> (q: *u8) { q = p }')).toEqual([none('q', '*u8', '*u8')])
    expect(errs('func f(p: [*]u8) -> (q: [*]u8, n: u32) { q = p }')).toEqual([none('q', '[*]u8', '[*]u8')])
    expect(errs('enum E { A(p: *u8), B }\nfunc f() -> (e: E) { }')).toEqual([none('e', '*u8', 'E')])
    expect(errs('func f(p: *u8) -> (q: [2]*u8) { }')).toEqual([none('q', '*u8', '[2]*u8')])
  })

  test('an optional, a slice and an enum whose first variant holds none have a zero', () => {
    expect(errs('enum E { B, A(p: *u8) }\nfunc f() -> (p: ?*u8, s: []u8, e: E) { }')).toEqual([])
  })
})

describe('integer constants meeting a float type', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)
  test('each meets it, as a float constant', () => {
    expect(errs('func f() -> f32 => 33554432 - 33554432')).toEqual(['cannot assign int(33554432) to f32', 'cannot assign int(33554432) to f32'])
    expect(errs('func f() -> f64 => ~1')).toEqual([])
  })
})

describe('if let and ?? check the index they are given', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)
  test('not an index under a member: xs[i].p checks p only', () => {
    expect(errs('type S = (p: ?*u8, x: u32)\nfunc f(xs: []S, i: u32) -> i32 => if let q = xs[i].p { 1 } else { 0 }')).toEqual([
      "runtime index on []S requires 'if let' or '??' (no optional type for S)",
    ])
  })

  test('an index in parentheses is checked', () => {
    expect(errs('func f(xs: []*u8, i: u32) -> u8 => if let q = (xs[i]) { q.* } else { 0 }')).toEqual([])
  })

  test('not the row a range is taken of', () => {
    expect(errs('func f(xs: [][2]u8, i: u32) -> []u8 => xs[i][..] ?? ""')).toEqual([
      "runtime index on [][2]u8 requires 'if let' or '??' (no optional type for [2]u8)",
    ])
  })

  test('not an index a range bound is read from', () => {
    expect(errs('func f(xs: []u8, ys: []u32, i: u32) -> []u8 => xs[ys[i]..] ?? ""')).toEqual([
      "runtime index on []u32 requires 'if let' or '??' (no optional type for u32)",
    ])
  })

  test('not an index its index is read from', () => {
    expect(errs('func f(xs: []u32, ys: []u8, i: u32) -> u8 => ys[xs[i]] ?? 99')).toEqual([
      "runtime index on []u32 requires 'if let' or '??' (no optional type for u32)",
    ])
  })

  test('not an index in a call inside it', () => {
    expect(errs('func opt(p: ?*u8) -> ?*u8 => p\nfunc f(xs: []*u8, i: u32) -> u8 {\n if let p = opt(xs[i]) { return p.* }\n return 0\n}')).toEqual([
      "runtime index on []*u8 requires 'if let' or '??'",
    ])
  })
})

describe('an if of numbers is a register of its branches (3.3)', () => {
  const errs = (src: string) => checkModule(src).errors.map((e) => e.message)

  test('each branch is checked once, at the type they join at, in its scope and under its conditions', () => {
    // (a branch's names are its own; a complement is of the joined width)
    expect(errs('func f(p: bool, x: u8, y: u16) -> u32 => (if p {\n let k: u8 = x\n ~k\n} else { y }) as u32')).toEqual([])
    expect(errs('func f(p: bool, q: bool, x: u8) -> u32 => (if p { if q {\n let a = x\n a\n} else { x } } else { x }) + 1')).toEqual([])
    // (an index proven by the condition stays proven)
    expect(errs('data xs = [1:u8, 2, 3, 4]\nfunc f(i: u32, b: u16) -> u32 => (if i < 4 { xs[i] } else { b }) + 1')).toEqual([])
    // (a shift's count is checked at the joined width: 10 is within a u16)
    expect(errs('func f(p: bool, x: u8, y: u16) -> u32 => (if p { x << 10 } else { y }) as u32')).toEqual([])
    expect(errs('func f(p: bool, x: u8, y: u16) -> u32 => (if p { x << 20 } else { y }) as u32')).toHaveLength(1)
  })

  test('a program means what it does with its types written in', () => {
    // (a branch that declares a name is checked as written: j is a u8)
    expect(errs('func f(p: bool, x: u8, y: u16) -> u8 => (if p {\n let j = 0\n j + x\n} else { y }) + 70000')).toEqual(errs('func f(p: bool, x: u8, y: u16) -> u8 => (if p {\n let j: u8 = 0\n j + x\n} else { y }) + 70000'))
    // (a variable's value is checked at its solved type, as written: v is a u32)
    const held = checkModule('func f(m: u8) -> u32 {\n let v = m + 1000\n return v\n}')
    expect(held.errors).toEqual([])
    expect(typeAt(held, 'func f(m: u8) -> u32 {\n let v'.length - 1)).toBe('u32')
    expect(errs('func f(m: u8) -> u32 {\n let v: u32 = m + 1000\n return v\n}')).toEqual([])
    // (a variable of constants meets the other operand of a builtin, in its own type)
    expect(errs('func f(a: u8, m: u8) -> u32 {\n let v0 = 255\n let v1: u32 = max(v0, a - m)\n return v1\n}')).toEqual([])
    // (a shift of a constant under a builtin is of the type it is used as)
    expect(errs('func f(m: u8, c: i32) -> bool => m % abs(7 >> c) == 0')).toEqual([])
  })

  test('nested operands are looked at once each: the work grows with the depth, not twice per level', () => {
    const nest = (d: number, f: (s: string) => string, leaf: string) => {
      let s = leaf
      for (let i = 0; i < d; i++) s = f(s)
      return s
    }
    const sources = [
      `func f(a: bool) -> bool => ${nest(30, (s) => `(${s} == a)`, 'a')}`,
      `func g(x: u32) -> u32 => x\nfunc f(a: u32) -> u32 => ${nest(30, (s) => `g(a + ${s})`, 'a')}`,
      `func f(a: u32) -> bool => ${nest(30, (s) => `((${s}) as u32 < a)`, 'a')}`,
      `func f(a: u8, b: u16) -> u32 => ${nest(30, (s) => `max(a + b, ${s})`, 'a')}`,
    ]
    for (const src of sources) {
      const start = performance.now()
      expect(errs(src)).toEqual([])
      expect(performance.now() - start).toBeLessThan(1000)
    }
  })
})
