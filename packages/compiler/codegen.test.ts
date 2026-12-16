import { describe, expect, test } from 'bun:test'
import { parse } from './parser'
import { blockWork as checkerWork, typecheck } from './checker'
import type * as AST from './ast'
import {
  exprToWat,
  stmtToWat,
  funcToWat,
  moduleToWat,
  typeToWasm,
  BuildError,
  blockWork,
} from './codegen'
import { primitive, comptimeInt, comptimeFloat, tuple, field, VOID } from './types'
import { runTestsOfSource, watOfSource } from './test-utils'

// === Test Helpers ===

/**
 * Parse an expression, type-check it in a minimal context, and generate WAT.
 * Useful for testing tiny snippets like `1 + 2`.
 */
function exprWat(code: string): string {
  // Wrap in a function body to parse as expression
  // Function signature requires (params) -> return, so we use () -> i32
  const wrappedCode = `func test() -> i32 => ${code}`
  const parseResult = parse(wrappedCode)

  if (parseResult.errors.length > 0) {
    throw new Error(`Parse error: ${parseResult.errors[0].message}`)
  }

  const module = parseResult.module as AST.Module
  if (!module || !module.decls) {
    throw new Error('Failed to parse module')
  }
  const funcDecl = module.decls[0] as AST.FuncDecl

  if (funcDecl.body.kind !== 'ArrowBody') {
    throw new Error('Expected arrow body')
  }

  const expr = funcDecl.body.expr
  const checkResult = typecheck(module)

  const ctx = {
    types: checkResult.types,
    exprTypes: checkResult.exprTypes,
    coercions: checkResult.coercions,
    constants: checkResult.constants,
    symbols: checkResult.symbols,
    addressed: checkResult.addressed,
    locals: new Map<string, string[]>(),
    params: new Map<string, string[]>(),
    indent: 0,
  }

  return exprToWat(expr, ctx)
}

/**
 * Parse a statement within a function body and generate WAT.
 */
function stmtWat(code: string): string {
  const wrappedCode = `func test() { ${code} }`
  const parseResult = parse(wrappedCode)

  if (parseResult.errors.length > 0) {
    throw new Error(`Parse error: ${parseResult.errors[0].message}`)
  }

  const module = parseResult.module as AST.Module
  if (!module || !module.decls) {
    throw new Error('Failed to parse module')
  }
  const funcDecl = module.decls[0] as AST.FuncDecl

  if (funcDecl.body.kind !== 'Block') {
    throw new Error('Expected block body')
  }

  const stmt = funcDecl.body.stmts[0]
  const checkResult = typecheck(module)

  const ctx = {
    types: checkResult.types,
    exprTypes: checkResult.exprTypes,
    coercions: checkResult.coercions,
    constants: checkResult.constants,
    symbols: checkResult.symbols,
    addressed: checkResult.addressed,
    locals: new Map<string, string[]>(),
    params: new Map<string, string[]>(),
    indent: 0,
  }

  return stmtToWat(stmt, ctx)
}

/**
 * Parse a function declaration and generate WAT.
 */
function funcWat(code: string): string {
  const parseResult = parse(code)

  if (parseResult.errors.length > 0) {
    throw new Error(`Parse error: ${parseResult.errors[0].message}`)
  }

  const module = parseResult.module as AST.Module
  if (!module || !module.decls) {
    throw new Error('Failed to parse module')
  }
  const decl = module.decls[0]

  let funcDecl: AST.FuncDecl
  if (decl.kind === 'FuncDecl') {
    funcDecl = decl
  } else if (decl.kind === 'ExportDecl' && decl.item.kind === 'FuncDecl') {
    funcDecl = decl.item
  } else {
    throw new Error('Expected function declaration')
  }

  const checkResult = typecheck(module)
  return funcToWat(funcDecl, checkResult)
}

/**
 * Parse a complete module and generate WAT.
 */
function modWat(code: string): string {
  const parseResult = parse(code)

  if (parseResult.errors.length > 0) {
    throw new Error(`Parse error: ${parseResult.errors[0].message}`)
  }

  const module = parseResult.module as AST.Module
  if (!module || !module.decls) {
    throw new Error('Failed to parse module')
  }
  const checkResult = typecheck(module)
  // A program the checker refuses has no meaning to compile.
  if (checkResult.errors.length > 0) {
    throw new Error(`Check error: ${checkResult.errors.map((e) => e.message).join('; ')}`)
  }
  return moduleToWat(module, checkResult)
}

// === Type Mapping Tests ===

describe('typeToWasm', () => {
  test('primitive types', () => {
    expect(typeToWasm(primitive('i32'))).toEqual(['i32'])
    expect(typeToWasm(primitive('i64'))).toEqual(['i64'])
    expect(typeToWasm(primitive('f32'))).toEqual(['f32'])
    expect(typeToWasm(primitive('f64'))).toEqual(['f64'])
    expect(typeToWasm(primitive('bool'))).toEqual(['i32'])
  })

  test('small integer types map to i32', () => {
    expect(typeToWasm(primitive('i8'))).toEqual(['i32'])
    expect(typeToWasm(primitive('i16'))).toEqual(['i32'])
    expect(typeToWasm(primitive('u8'))).toEqual(['i32'])
    expect(typeToWasm(primitive('u16'))).toEqual(['i32'])
    expect(typeToWasm(primitive('u32'))).toEqual(['i32'])
  })

  test('large integer types map to i64', () => {
    expect(typeToWasm(primitive('i64'))).toEqual(['i64'])
    expect(typeToWasm(primitive('u64'))).toEqual(['i64'])
  })

  test('comptime types throw errors (must be concretized first)', () => {
    expect(() => typeToWasm(comptimeInt(42n))).toThrow('comptime_int should be concretized before codegen')
    expect(() => typeToWasm(comptimeFloat(3.14))).toThrow('comptime_float should be concretized before codegen')
  })

  test('tuples flatten to multiple values', () => {
    const pointType = tuple([
      field('x', primitive('f64')),
      field('y', primitive('f64')),
    ])
    expect(typeToWasm(pointType)).toEqual(['f64', 'f64'])
  })

  test('void returns empty array', () => {
    expect(typeToWasm(VOID)).toEqual([])
  })
})

// === Expression Codegen Tests ===

describe('expression codegen', () => {
  describe('literals', () => {
    test('integer literal', () => {
      expect(exprWat('42')).toBe('(i32.const 42)')
    })

    test('negative integer', () => {
      expect(exprWat('-5')).toBe('(i32.const -5)')
    })

    test('float literal', () => {
      expect(exprWat('3.14')).toBe('(f64.const 3.14)')
    })

    test('boolean true', () => {
      expect(exprWat('true')).toBe('(i32.const 1)')
    })

    test('boolean false', () => {
      expect(exprWat('false')).toBe('(i32.const 0)')
    })
  })

  describe('binary operations', () => {
    test('addition', () => {
      expect(exprWat('1 + 2')).toBe('(i32.add (i32.const 1) (i32.const 2))')
    })

    test('subtraction', () => {
      expect(exprWat('5 - 3')).toBe('(i32.sub (i32.const 5) (i32.const 3))')
    })

    test('multiplication', () => {
      expect(exprWat('4 * 5')).toBe('(i32.mul (i32.const 4) (i32.const 5))')
    })

    test('division', () => {
      const wat = exprWat('10 / 2')
      expect(wat).toContain('i32.div')
    })

    test('modulo', () => {
      const wat = exprWat('10 % 3')
      expect(wat).toContain('i32.rem')
    })

    test('float addition', () => {
      expect(exprWat('1.0 + 2.0')).toBe('(f64.add (f64.const 1) (f64.const 2))')
    })

    test('nested operations', () => {
      const wat = exprWat('1 + 2 * 3')
      // Should respect precedence: 1 + (2 * 3)
      expect(wat).toContain('i32.add')
      expect(wat).toContain('i32.mul')
    })

    test('comparison equals', () => {
      expect(exprWat('5 == 5')).toBe('(i32.eq (i32.const 5) (i32.const 5))')
    })

    test('comparison not equals', () => {
      expect(exprWat('5 != 3')).toBe('(i32.ne (i32.const 5) (i32.const 3))')
    })

    test('comparison less than', () => {
      const wat = exprWat('3 < 5')
      expect(wat).toContain('i32.lt')
    })

    test('comparison greater than', () => {
      const wat = exprWat('5 > 3')
      expect(wat).toContain('i32.gt')
    })

    test('bitwise and', () => {
      expect(exprWat('5 & 3')).toBe('(i32.and (i32.const 5) (i32.const 3))')
    })

    test('bitwise or', () => {
      expect(exprWat('5 | 3')).toBe('(i32.or (i32.const 5) (i32.const 3))')
    })

    test('bitwise xor', () => {
      expect(exprWat('5 ^ 3')).toBe('(i32.xor (i32.const 5) (i32.const 3))')
    })

    test('left shift', () => {
      expect(exprWat('1 << 4')).toBe('(i32.shl (i32.const 1) (i32.const 4))')
    })

    test('logical and', () => {
      const wat = exprWat('true && false')
      // Comptime booleans may be evaluated directly
      expect(wat).toContain('i32')
    })

    test('logical or', () => {
      const wat = exprWat('false || true')
      expect(wat).toContain('i32')
    })
  })

  describe('signed vs unsigned operations', () => {
    test('signed division uses div_s', () => {
      const wat = funcWat('func div(a: i32, b: i32) -> i32 => a / b')
      expect(wat).toContain('i32.div_s')
    })

    test('unsigned division uses div_u', () => {
      const wat = funcWat('func div(a: u32, b: u32) -> u32 => a / b')
      expect(wat).toContain('i32.div_u')
    })

    test('signed modulo uses rem_s', () => {
      const wat = funcWat('func rem(a: i32, b: i32) -> i32 => a % b')
      expect(wat).toContain('i32.rem_s')
    })

    test('unsigned modulo uses rem_u', () => {
      const wat = funcWat('func rem(a: u32, b: u32) -> u32 => a % b')
      expect(wat).toContain('i32.rem_u')
    })

    test('signed less than uses lt_s', () => {
      const wat = funcWat('func lt(a: i32, b: i32) -> bool => a < b')
      expect(wat).toContain('i32.lt_s')
    })

    test('unsigned less than uses lt_u', () => {
      const wat = funcWat('func lt(a: u32, b: u32) -> bool => a < b')
      expect(wat).toContain('i32.lt_u')
    })

    test('signed greater than uses gt_s', () => {
      const wat = funcWat('func gt(a: i32, b: i32) -> bool => a > b')
      expect(wat).toContain('i32.gt_s')
    })

    test('unsigned greater than uses gt_u', () => {
      const wat = funcWat('func gt(a: u32, b: u32) -> bool => a > b')
      expect(wat).toContain('i32.gt_u')
    })

    test('signed right shift uses shr_s', () => {
      const wat = funcWat('func shr(a: i32, b: i32) -> i32 => a >> b')
      expect(wat).toContain('i32.shr_s')
    })

    test('unsigned right shift uses shr_u', () => {
      const wat = funcWat('func shr(a: u32, b: u32) -> u32 => a >> b')
      expect(wat).toContain('i32.shr_u')
    })

    test('rotate right uses rotr, whatever the sign', () => {
      expect(funcWat('func rot(a: i32, b: i32) -> i32 => a >>> b')).toContain('(i32.rotr (local.get $a) (local.get $b))')
      expect(funcWat('func rot(a: u64, b: u64) -> u64 => a >>> b')).toContain('(i64.rotr (local.get $a) (local.get $b))')
      expect(funcWat('func rot(a: u32, b: u32) -> u32 { a >>>= b\n return a }')).toContain('(i32.rotr (local.get $a) (local.get $b))')
    })

    test('an 8- or 16-bit rotation stays within its width', () => {
      expect(funcWat('func rot(a: u8, b: u8) -> u8 => a <<< b'))
        .toContain('(i32.and (i32.rotl (i32.mul (local.get $a) (i32.const 16843009)) (local.get $b)) (i32.const 255))')
      expect(funcWat('func rot(a: u16, b: u16) -> u16 => a >>> b'))
        .toContain('(i32.and (i32.rotr (i32.mul (local.get $a) (i32.const 65537)) (local.get $b)) (i32.const 65535))')
      expect(funcWat('func rot(a: i8, b: u8) -> i8 => a <<< b'))
        .toContain('(i32.rotl (i32.mul (i32.and (local.get $a) (i32.const 255)) (i32.const 16843009)) (local.get $b))')
    })

    test('64-bit unsigned division uses i64.div_u', () => {
      const wat = funcWat('func div(a: u64, b: u64) -> u64 => a / b')
      expect(wat).toContain('i64.div_u')
    })

    test('64-bit signed division uses i64.div_s', () => {
      const wat = funcWat('func div(a: i64, b: i64) -> i64 => a / b')
      expect(wat).toContain('i64.div_s')
    })
  })

  // Every value an operator computes is a register (reference 3.3): of the
  // type it is used as where that holds what flows in, else the join of its
  // operands; a use flows back through the operators under it.
  describe('an operator is a register of the type it is used as', () => {
    const ops = (code: string) => [...funcWat(code).matchAll(/\((i32|i64|f32|f64)\.(\w+)/g)].map((m) => `${m[1]}.${m[2]}`).filter((o) => !/\.(const|get|set)$/.test(o) && !o.startsWith('local'))
    test('a typed use widens the operator, its operands widened where they stand', () => {
      // (it agrees with let v = a; v = v * b; return v, a u64 too)
      expect(ops('func g(a: u32, b: u32) -> u64 => a * b')).toEqual(['i64.mul', 'i64.extend_i32_u', 'i64.extend_i32_u'])
      // (a u32 add, with no wrap at 8 bits)
      expect(ops('func g(a: u8, b: u8) -> u32 {\n let r: u32 = a + b\n return r\n}')).toEqual(['i32.add'])
    })
    test('a use flows back through the operators under it', () => {
      expect(ops('func g(a: u32, b: u32, c: u32) -> u64 {\n let r: u64 = (a * b) + c\n return r\n}')).toEqual(['i64.add', 'i64.mul', 'i64.extend_i32_u', 'i64.extend_i32_u', 'i64.extend_i32_u'])
    })
    test('with no typed use, the operands meet at the least type that holds both', () => {
      expect(ops('func g(a: u32, b: i32) -> bool => a + b > 0')).toEqual(['i64.gt_s', 'i64.add', 'i64.extend_i32_u', 'i64.extend_i32_s'])
      expect(ops('func g(a: i8, b: u8) -> i16 {\n let s = a + b\n return s\n}')).toContain('i32.add')
    })
    test('a comparison\'s operands are a register, whose use widens the operators in it', () => {
      expect(ops('func g(a: u8, b: u32) -> bool => a < b')).toEqual(['i32.lt_u'])
      expect(ops('func g(a: u32, b: u32, c: u64) -> bool => (a * b) < c')).toEqual(['i64.lt_u', 'i64.mul', 'i64.extend_i32_u', 'i64.extend_i32_u'])
    })
    test('a shift\'s register is its value; the count is none of it', () => {
      expect(ops('func g(a: u8, n: u32) -> u32 => a << n')).toEqual(['i32.shl'])
      expect(ops('func g(a: u32, n: u32) -> u64 => a << n')).toEqual(['i64.shl', 'i64.extend_i32_u', 'i64.extend_i32_u'])
      // (a rotation too: a u8 rotated as a u32 is a u32 rotation)
      expect(ops('func g(a: u8) -> u32 => a <<< 1')).toEqual(['i32.rotl'])
      expect(ops('func g(a: u32, n: u8) -> u64 => a >>> n')).toEqual(['i64.rotr', 'i64.extend_i32_u', 'i64.extend_i32_u'])
    })
    test('a register\'s width is decided once, and the walk stops at each value it is computed from', async () => {
      // (an integer register among float operands is converted where it
      // stands: no f64.and; a complement of a typed constant is of its
      // register's width, as of a variable; an if's branches are each widened; a width-dependent check is
      // made at the width decided)
      const src = `func mixed(x: u8, y: f32) -> f64 => (x & 3) + y
func typed(x: u32) -> u64 => x + (~0:u8)
func branches(x: u32, p: bool) -> u64 => (if p { x * x } else { x }) + x
func shifted(x: u8) -> u32 => x << 12
func added(x: u8) -> u32 => x + 300
test "mixed" { assert mixed(7, 1.5) == 4.5 }
test "typed" { assert typed(0) == 18446744073709551615 }
test "branches" { assert branches(65536, true) == 4295032832 }
test "shifted" { assert shifted(255) == 1044480 }
test "added" { assert added(255) == 555 }
`
      expect(funcWat('func g(x: u8, y: f32) -> f64 => (x & 3) + y')).not.toContain('f64.and')
      expect(await runTestsOfSource(src)).toEqual({ ran: ['mixed', 'typed', 'branches', 'shifted', 'added'], failed: [] })
    })
    test('an operand of a comparison is converted however it is written: in parentheses, cast, or a constant of a type', async () => {
      const src = `func grouped(a: u8, t: i16) -> bool => (a) < t
func cast(a: u8, t: i16) -> bool => (a as u8) < t
func annotated(a: u8, t: i16) -> bool => (a:u8) < t
func wide(d: u32, e: i64) -> bool => (d) < e
func float(a: u8, y: f64) -> bool => (a as u8) < y
func constant(h: u64) -> bool => (7 as u32) <= h + h
func typed(h: u64) -> bool => 7:u32 <= h + h
test "grouped" { assert grouped(200, -1) == false }
test "cast" { assert cast(200, -1) == false }
test "annotated" { assert annotated(200, -1) == false }
test "wide" { assert wide(200, -1) == false }
test "float" { assert float(200, -1.5) == false }
test "constant" { assert constant(4) && constant(3) == false }
test "typed" { assert typed(4) && typed(3) == false }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['grouped', 'cast', 'annotated', 'wide', 'float', 'constant', 'typed'], failed: [] })
    })
    test('a float use reaches the integers it holds, through a variable or a compound assignment; an integer use beside it is narrower', async () => {
      const src = `func through(a: u8, b: u8) -> f64 {\n let v = a\n let s = v + b\n return s\n}
func halved(a: u8) -> f64 {\n let v0 = a\n let v1 = v0 / 2\n return v1\n}
func beside(a: u8, b: u8) -> f64 {\n let v = a\n let s = v + b\n let k: u8 = v\n return s\n}
func ratio(x: f32, s: i8) -> f32 {\n let v0 = 2\n return x / (s / v0)\n}
func moved(a: u8, b: u8) -> f64 {\n let v = a\n let s = v\n s += b\n return s\n}
test "through" { assert through(255, 255) == 510 }
test "halved" { assert halved(255) == 127.5 }
test "beside" { assert beside(255, 255) == 510 }
test "ratio" { assert ratio(8, 5) == 3.2 }
test "moved" { assert moved(255, 255) == 510 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['through', 'halved', 'beside', 'ratio', 'moved'], failed: [] })
    })
    test('an if is a register of its branches, in an operator and by itself, a cast its boundary outward', async () => {
      const src = `func id(comptime T: type, v: T) -> T => v
func shifted(p: bool, a: u8) -> u32 => (if p { 7 } else { 200 << a }) + 1
func added(p: bool, a: u8, d: u32) -> u32 => d + (if p { 7 } else { 1 << a })
func joined(p: bool, m: u8, s: i8) -> i16 => (if p { m } else { s }) + 1
func wider(p: bool, a: u8) -> u32 => (if p { a } else { 70000 }) + 1
func cast(p: bool, a: u8, b: u16) -> u32 => (if p { ~a } else { b }) as u32
func given(p: bool, a: u8, b: u16) -> u32 => id(if p { ~a } else { b })
func named(p: bool, a: u8, b: u16) -> u32 {\n let v = if p { ~a } else { b }\n return v as u32\n}
func compared(p: bool, a: u8, b: u16) -> bool => (if p { ~a } else { b }) > 255
func held(p: bool, m: u8) -> bool => (if p { -2 } else { m }) > 0
func used(c: i32, m: u8) -> i32 => ((if c <= 100 { m } else { 70000 }) <<< 6):i32
test "shifted" { assert shifted(false, 8) == 51201 }
test "added" { assert added(false, 20, 1) == 1048577 }
test "joined" { assert joined(true, 200, 0) == 201 && joined(false, 0, -5) == -4 }
test "wider" { assert wider(false, 0) == 70001 }
test "cast" { assert cast(true, 0, 0) == 65535 }
test "given" { assert given(true, 0, 0) == 4294967295 }
test "named" { assert named(true, 0, 0) == 65535 }
test "compared" { assert compared(true, 0, 0) }
test "held" { assert held(true, 0) == false && held(false, 1) }
test "used" { assert used(200, 0) == 4480000 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['shifted', 'added', 'joined', 'wider', 'cast', 'given', 'named', 'compared', 'held', 'used'], failed: [] })
    })
    test('a pointer\'s offset is a bound: it caps a variable at 32 bits', async () => {
      const src = `data words = [10:u32, 20, 30, 40]
func moved(a: u8, e: i64) -> i64 {\n let p = words as [*]u32\n let k = a\n p += k\n return e + k + p[0]\n}
test "moved" { assert moved(2, 5) == 37 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['moved'], failed: [] })
    })
    test('two variables of constants that meet give each other no type: a = a + b is a += b', async () => {
      const src = `func expanded() -> u64 {\n let a = 40000\n let b = 40000\n a = a + b\n return a\n}
func compound() -> u64 {\n let a = 40000\n let b = 40000\n a += b\n return a\n}
func compared(x: u64) -> u64 {\n let i = 0\n let n = 60000\n while i < n { i += 1 }\n return i + x\n}
test "expanded" { assert expanded() == 80000 }
test "compound" { assert compound() == 80000 }
test "compared" { assert compared(1) == 60001 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['expanded', 'compound', 'compared'], failed: [] })
    })
    test('a builtin\'s method form is the call it is: a use reaches its receiver', async () => {
      const src = `func method(x: u8) -> u64 {\n let v = x\n let z = v.abs() == 0\n v += 1\n return v\n}
func called(x: u8) -> u64 {\n let v = x\n let z = abs(v) == 0\n v += 1\n return v\n}
test "method" { assert method(255) == 256 }
test "called" { assert called(255) == 256 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['method', 'called'], failed: [] })
    })
    test('an if with a constant branch is of one type alone, among operands and as a let\'s value', async () => {
      const src = `func alone(p: bool, m: u8) -> u32 => (if p { ~m } else { 300 }) as u32
func among(p: bool, m: u8) -> u32 => ((if p { ~m } else { 300 }) + 0) as u32
func named(p: bool, m: u8) -> u32 {\n let v = if p { ~m } else { 300 }\n return v as u32\n}
func copied(p: bool, m: u8) -> u32 {\n let x = m\n let v = if p { ~x } else { 300 }\n return v as u32\n}
func summed(p: bool, m: u8) -> u32 {\n let v = (if p { ~m } else { 300 }) + 0\n return v as u32\n}
func used(p: bool, m: u8) -> u16 {\n let v = if p { ~m } else { 300 }\n return v\n}
test "alone" { assert alone(true, 0) == 4294967295 && alone(false, 0) == 300 }
test "among" { assert among(true, 0) == 4294967295 }
test "named" { assert named(true, 0) == 4294967295 }
test "copied" { assert copied(true, 0) == 4294967295 }
test "summed" { assert summed(true, 0) == 4294967295 }
test "used" { assert used(true, 0) == 65535 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['alone', 'among', 'named', 'copied', 'summed', 'used'], failed: [] })
    })
    test('a builtin of constants keeps the type it has by itself', async () => {
      const src = `func root(a: u8) -> f64 => a + sqrt(4)
func method(a: u8) -> f64 => a + 4.0.sqrt()
test "root" { assert root(1) == 3.0 }
test "method" { assert method(1) == 3.0 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['root', 'method'], failed: [] })
    })
    test('a builtin of constants with no type is of the type it is used as (#523)', async () => {
      const src = `func least(m: u8) -> u8 => min(1, 2) + m
func most(m: u8) -> u64 => max(1, 2) * m
func shifted(m: u8) -> u8 {\n let v = m / max(3 >>> 3, 255)\n return v\n}
test "least" { assert least(255) == 0 }
test "most" { assert most(255) == 510 }
test "shifted" { assert shifted(255) == 1 }
func product() -> i64 => max(65536, 2) * 65536
func named() -> i64 {\n let r = -abs(-65536) * 65536\n return r\n}
test "product" { assert product() == 4294967296 }
test "named" { assert named() == -4294967296 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['least', 'most', 'shifted', 'product', 'named'], failed: [] })
      expect(typecheck(parse('func f(m: u8) -> u8 => min(1, -1) + m').module as AST.Module).errors.map((e) => e.message)).toEqual(['min: cannot assign int(-1) to u8'])
    })
    test('a method call is the call it is, whatever its value goes to', async () => {
      const src = `func untyped(x: u8) -> u64 {\n let v = x\n v += 1\n let r = v.abs()\n return r\n}
func typed(x: u8) -> u64 {\n let v = x\n v += 1\n let r: u64 = v.abs()\n return r\n}
func returned(x: u8) -> u64 {\n let v = x\n v += 1\n return v.abs()\n}
func called(x: u8) -> u64 {\n let v = x\n v += 1\n let r = abs(v)\n return r\n}
test "untyped" { assert untyped(255) == 256 }
test "typed" { assert typed(255) == 256 }
test "returned" { assert returned(255) == 256 }
test "called" { assert called(255) == 256 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['untyped', 'typed', 'returned', 'called'], failed: [] })
    })
    test('a named register is the anonymous one: #504, #514, #526, #529, #533', async () => {
      const src = `func to_u8(v: u8) -> u8 => v
func met(x: u8, b: u32) -> bool {\n let a = x\n a = a + 1\n return a < b\n}
func nested(s: i8, n: u32) -> u64 {\n let v0 = 100\n v0 <<<= (to_u8(3) - (s % v0))\n return 4294967295 >> n\n}
func branch(x: f32, t: i16, p: bool) -> f32 {\n let k = 1000\n return x + (if p { t } else { k })\n}
func named(x: f32, t: i16, p: bool) -> f32 {\n let k = 1000\n let v = if p { t } else { k }\n return x + v\n}
func under(p: bool, x: u32) -> i64 => (if p { x } else { -1 }) + 1
func built() -> u64 {\n let v = max(1, 2)\n return v as u64\n}
test "met" { assert met(255, 300) }
test "nested" { assert nested(1, 2) == 1073741823 }
test "branch" { assert branch(1.5, 2, false) == 1001.5 && named(1.5, 2, false) == 1001.5 }
test "under" { assert under(false, 5) == 0 && under(true, 4294967295) == 4294967296 }
test "built" { assert built() == 2 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['met', 'nested', 'branch', 'under', 'built'], failed: [] })
    })
    test('a cap is of the signedness of what the variable holds but for itself', async () => {
      const src = `data tbl = [11:u32, 22, 33, 44, 55, 66, 77, 88]
global g: i64 = 0
func added(n: u16) -> i64 {\n let i = 2147483600\n let p = tbl as [*]u32\n let q = p + i\n i += n\n g = i\n return g\n}
func assigned(n: u16) -> i64 {\n let i = 2147483600\n let p = tbl as [*]u32\n let q = p + i\n i = n + 2147483600\n g = i\n return g\n}
func counted(h: u64) -> u32 {\n let i = 0\n let r = 0:u32\n while i < (h & 3) {\n r += 1\n i += 1\n }\n return r\n}
test "added" { assert added(100) == 2147483700 }
test "assigned" { assert assigned(100) == 2147483700 }
test "counted" { assert counted(7) == 3 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['added', 'assigned', 'counted'], failed: [] })
    })
    test('a float use reaches the floats of a register beside its integers, named or not', async () => {
      const src = `func constant(x: f32, a: u8) -> f64 => (x * x) + (a + 0.0)
func plain(x: f32, a: u8) -> f64 => (x * x) + a
func inline(x: f32, a: u8) -> f64 {\n let v = x\n v *= x\n return v + a\n}
func named(x: f32, a: u8) -> f64 {\n let v = x\n v *= x\n let r = v + a\n return r\n}
test "constant" { assert constant(1.0e20, 1) < 2.0e40 }
test "plain" { assert plain(1.0e20, 1) < 2.0e40 }
test "inline" { assert inline(1.0e20, 1) < 2.0e40 }
test "named" { assert named(1.0e20, 1) < 2.0e40 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['constant', 'plain', 'inline', 'named'], failed: [] })
    })
    test('an if among operands: a branch that exits gives no value, and a typed literal is a typed branch', async () => {
      const src = `func exits(x: u8, p: bool) -> u32 => (if p { return 0 } else { x << 12 }) + 1
func literal(p: bool) -> u16 => (if p { 1:u8 } else { 300 }) + 1
test "exits" { assert exits(255, false) == 1044481 }
test "literal" { assert literal(false) == 301 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['exits', 'literal'], failed: [] })
    })
    test('a value computed and given its type is a use, as a typed let of it is', async () => {
      const src = `func annotated(x: u8) -> u64 {\n let v = x\n v += 255\n return (v + 1):u64\n}
func named(x: u8) -> u64 {\n let v = x\n v += 255\n let r: u64 = v + 1\n return r\n}
test "annotated" { assert annotated(1) == 257 }
test "named" { assert named(1) == 257 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['annotated', 'named'], failed: [] })
    })
    test('an index, an offset, a range bound and a count cap an if\'s branches', async () => {
      const src = `data words = [10:u32, 20, 30, 40]
func index(p: bool, a: u32, b: u64) -> u64 {\n let xs = words as [*]u32\n let k = a\n return b + k + xs[if p { k } else { 0 }]\n}
func offset(p: bool, a: u32, b: u64) -> u64 {\n let xs = words as [*]u32\n let k = a\n let q = xs + (if p { k } else { 0 })\n return b + k + q[0]\n}
func bound(xs: []u32, p: bool, a: u32, b: u64) -> u64 {\n let k = a\n return if let q = xs[(if p { k } else { 0 })..] { b + k + q.len } else { 0 }\n}
func count(p: bool, a: u32, b: u64) -> u64 {\n let k = a\n let n = 0:u64\n for _ in (if p { k } else { 0 }) { n += 1 }\n return b + k + n\n}
test "index" { assert index(true, 2, 5) == 37 && index(false, 2, 5) == 17 }
test "offset" { assert offset(true, 3, 5) == 48 }
test "bound" { assert bound(words, true, 1, 5) == 9 }
test "count" { assert count(true, 3, 5) == 11 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['index', 'offset', 'bound', 'count'], failed: [] })
    })
    test('an integer branch of an if of floats is a float there, a variable too', async () => {
      const src = `func named(p: bool, a: u8, b: f32) -> f64 {\n let x = a\n let v = if p { x } else { b }\n return v\n}
func direct(p: bool, a: u8, b: f32) -> f64 {\n let v = if p { a } else { b }\n return v\n}
func summed(p: bool, a: u8, b: f32) -> f64 {\n let x = a\n let v = if p { x + 1 } else { b }\n return v\n}
test "named" { assert named(true, 3, 2.0) == 3.0 && named(false, 3, 2.5) == 2.5 }
test "direct" { assert direct(true, 3, 2.0) == 3.0 }
test "summed" { assert summed(true, 255, 2.0) == 256.0 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['named', 'direct', 'summed'], failed: [] })
    })
    test('a result, an element, a compound assignment and an index are uses like any other (review of #497, #528)', async () => {
      const src = `func id(comptime T: type, v: T) -> T => v
data words = [10:u32, 20, 30, 40]
func tail(a: u8, b: u8) -> (r: u64) { a * b }
func returned(a: u8, b: u8) -> (r: u64) { return a * b }
func element(x: u8) -> [1]u64 => [x * x]
func named(x: u8) -> [1]u64 {\n let a = x * x\n return [a]\n}
func repeated(x: u8) -> [2]u64 => [x * x; 2]
func method(a: u32, b: u64) -> u64 {\n let k = a\n return b + k + (words as [*]u32)[k.abs()]\n}
func generic(a: u32, b: u64) -> u64 {\n let k = a\n return b + k + (words as [*]u32)[id(k)]\n}
func part(a: u32, b: u64) -> u64 {\n let k = a\n return b + k + (words as [*]u32)[(k, 0).0]\n}
func rest() -> bool {\n let v = 3\n v %= 2\n return v < 1.5\n}
func spelled() -> bool {\n let v = 3\n v = v % 2\n return v < 1.5\n}
func single() -> f32 {\n let a = 1\n if a < 0.5 { return 0 }\n return a\n}
func field(u32: u32) -> u32 {\n let p = (x: u32, y: u32)\n return p.x + p.y\n}
test "tail" { assert tail(200, 2) == 400 && returned(200, 2) == 400 }
test "element" { assert element(200)[0] == 40000 && named(200)[0] == 40000 && repeated(200)[1] == 40000 }
test "index" { assert method(1, 5) == 26 && generic(1, 5) == 26 && part(1, 5) == 26 }
test "compound" { assert rest() && spelled() }
test "single" { assert single() == 1.0 }
test "field" { assert field(7) == 14 }
func pair(n: u32) -> (i32, i8) => (1, 100 << n)
func ranged(a: u8) -> u64 {\n let v = (a * 7) >> 1\n return v\n}
func under(p0: u16, p1: i8) -> f32 => p0 - p1
func ones() -> u32 => ~(0:u8)
func named_ones() -> u32 {\n let v = 0:u8\n return ~v\n}
func sum(b: u16) -> u16 {\n let v = 127:u8 + 255:u8\n return v | b\n}
test "a constant shift in a tuple is of its field's type" { assert pair(1).1 == -56 }
test "a let of a ranged value is a register" { assert ranged(255) == 892 }
test "integers under a float join at it" { assert under(1, -2) == 3.0 }
test "an operator over a typed literal is a register" { assert ones() == 0xFFFFFFFF && named_ones() == 0xFFFFFFFF && sum(0) == 382 }
`
      expect((await runTestsOfSource(src)).failed).toEqual([])
      const errs = (source: string) => typecheck(parse(source).module as AST.Module).errors.map((e) => e.message)
      expect(errs('func f(a: u64, b: u64) -> f64 => a + b')).toEqual(['cannot assign u64 to f64'])
      // (nothing is folded before it is typed: a place that types a value
      // after a look at it checks it as the register it is)
      expect(errs('data t = [1:u32, 2]\nfunc f() -> u32 => ((t as [*]u32) + ((~(-100)) & 7))[0]')).toEqual(['cannot assign int(-100) to u32'])
      expect(errs('func f(a: i32, b: i32) -> f32 {\n let v = a + b\n return v\n}')).toEqual(['cannot assign i32 to f32'])
    })
    test('one solve of a body: generic calls, nested patterns, a register let and a variable of two uses (third review of #497, #536)', async () => {
      const src = `func id(comptime T: type, x: T) -> T => x
func pick(comptime T: type, a: T, b: T) -> T => a
func dbl(comptime T: num, a: T) -> T => a + a
global g: u64 = 0
func picked(a: u8, b: u16) -> u32 => pick(a + a, b)
func picked2(a: u8, b: u16) -> u32 {\n let x = a + a\n return pick(x, b)\n}
func halved() -> i32 => id(7) / 2
func halved2() -> i32 {\n let x = id(7) / 2\n return x\n}
func nested(a: u8, b: u16) -> u32 {\n let (x, (y, z)) = (a, (a + b, 1))\n return y\n}
func flat(a: u8, b: u16) -> u32 {\n let (x, y, z) = (a, a + b, 1)\n return y\n}
func least(n: u32) -> i64 => min(-100, n)
func least2(n: u32) -> i64 {\n let v = min(-100, n)\n return v\n}
func twoUses(s: i8) -> i32 {\n let w = 256\n let v = 100\n w = s\n g -= v\n w = w - v\n return v + w\n}
func twoUses2(s: i8) -> i32 {\n let w = 256\n let v = 100\n w = w - v\n g -= v\n w = s\n return v + w\n}
func elements(a: u8, b: u16) -> u32 {\n let arr = [a + a, b]\n return arr[0] + arr[1]\n}
func elements2(a: u8, b: u16) -> u32 {\n let arr: [2]u16 = [a + a, b]\n return arr[0] + arr[1]\n}
func doubled(b: u16) -> u64 => dbl(b)
func doubled2(b: u16) -> u64 {\n let v = b\n return dbl(v)\n}
func doubled3(b: u16) -> u64 => dbl(b) as u64
test "a generic call is a register of the arguments given for its type parameter" { assert picked(255, 300) == 510 && picked2(255, 300) == 510 && halved() == 3 && halved2() == 3 }
test "every name of a tuple literal's pattern is a register" { assert nested(255, 65535) == 65790 && flat(255, 65535) == 65790 }
test "a register let is checked at its variable's type" { assert least(5) == -100 && least2(5) == -100 }
test "a variable of constants is the widest type its uses all hold" { assert twoUses(-5) == -5 && twoUses2(-5) == 95 }
test "an element that is a register is computed in the element type" { assert elements(255, 300) == 810 && elements2(255, 300) == 810 }
test "a generic call is of the type it is used as, as b + b is" { assert doubled(40000) == 80000 && doubled2(40000) == 80000 && doubled3(40000) == 14464 }
`
      expect((await runTestsOfSource(src)).failed).toEqual([])
    })
    test('a float only where one is needed, and a named register is as one with no name (second Fable review of #497)', async () => {
      const src = `func id(comptime T: type, x: T) -> T => x
func met(x: f32, a: i32, b: u8) -> bool => x == a / b
func met2(x: f32, a: i32, b: u8) -> bool {\n let w = b\n return x == a / w\n}
func sub(x: f32, c: u32, d: u32) -> f64 => (x + (c - d)) as f64
func sub2(x: f32, c: u32, d: u32) -> f64 {\n let n = c - d\n return (x + n) as f64\n}
func joined(p0: i16, p1: u16, p2: f32) -> bool {\n let s = p0 + p1\n let w2 = p2\n return s + w2 > p2\n}
func joined2(p0: i16, p1: u16, p2: f32) -> bool => (p0 + p1) + p2 > p2
func kept(a: u8) -> f64 {\n let c = a\n return c % 3 + c / 2\n}
func least(p0: i8, p1: u16) -> f64 {\n let v = (p0 + p1).min(2 as u32)\n return v\n}
func past(a: u32, b: i32, x: f32) -> bool => (a + b) + x > 4294967296.5
func through(a: u8, b: u8) -> u32 => id(a + b)
func through2(a: u8, b: u8) -> u32 {\n let v = a + b\n return id(v)\n}
func halves(a: u8, b: u8) -> f64 => id(a / b)
func halves2(a: u8, b: u8) -> f64 {\n let v = a / b\n return id(v)\n}
test "a float use reaches what flows into it" { assert met(3.5, 7, 2) && met2(3.5, 7, 2) && sub(5, 1, 2) == 4 && sub2(5, 1, 2) == 4 }
test "integers join among integers" { assert !joined(1, 0, 16777216) && !joined2(1, 0, 16777216) && !past(1, 1, 1) }
test "an integer use keeps an integer" { assert kept(7) == 4.5 && least(1, 5) == 2 }
test "what passes through is a copy" { assert through(255, 255) == 510 && through2(255, 255) == 510 && halves(7, 2) == 3.5 && halves2(7, 2) == 3.5 }
`
      expect((await runTestsOfSource(src)).failed).toEqual([])
      const written = (source: string, name: string) => {
        const check = typecheck(parse(source).module as AST.Module)
        expect(check.errors.map((e) => e.message)).toEqual([])
        return check.written?.(source.indexOf(`let ${name}`) + 4)
      }
      expect(written('func f(p0: i16, p1: u16, p2: f32) -> bool {\n let s = p0 + p1\n let w2 = p2\n return s + w2 > p2\n}', 's')).toBe('f32')
      expect(written('func f(a: u8) -> f64 {\n let c = a\n return c % 3 + c / 2\n}', 'c')).toBe('u8')
    })
    test('an operator of constants wraps in its type as any arithmetic does, named or inline', async () => {
      const src = `func sum() -> u8 => 200 + 100
func named() -> u8 {\n let v = 200\n return v + 100\n}
func ones() -> u32 => ~0 + 1
func top() -> u8 => 128:u8 << 1
func wide() -> i32 => 128:u8 << 1
func under() -> u32 => 2 - 3
func inline() -> bool => 2147483647 + 1 > 0
func let_() -> bool {\n let v = 2147483647 + 1\n return v > 0\n}
func cast() -> i64 => (2147483647 + 1) as i64
func pair() -> i64 {\n let t = (2147483647 + 1, 2)\n return t.0 as i64\n}
global g: u8 = 200 + 100
global d = 2147483647 + 1
data buf = [1:u8, 2, 3]
func at() -> u8 => buf[(0 - 1) & 1]
test "constants wrap" {
  assert sum() == 44 && named() == 44 && ones() == 0 && top() == 0 && wide() == 256 && under() == 0xFFFFFFFF
  assert !inline() && !let_() && cast() == -2147483648 && pair() == -2147483648
  assert g == 44 && d == -2147483648 && at() == 2
}
`
      expect((await runTestsOfSource(src)).failed).toEqual([])
      const errs = (source: string) => typecheck(parse(source).module as AST.Module).errors.map((e) => e.message)
      expect(errs('func f() -> u8 => 300 - 100')).toEqual(['cannot assign int(300) to u8'])
      expect(errs('func f() -> u8 => 300:u8')).toEqual(['cannot assign int(300) to u8'])
      expect(errs('func f() -> u32 => 1 << 40')).toEqual(['shift count 40 is not below the width of u32, 32 bits'])
    })
    test('no tree is declined, and no look leaves an error of a width the value does not have (second review of #497)', async () => {
      const src = `func halved(p: bool) -> f64 => (if p { 7 } else { 8 }) / 2
func named(p: bool) -> f64 {\n let v = if p { 7 } else { 8 }\n return v / 2\n}
func met(a: u32, b: u32) -> bool => a / b == 3.5
func divided(x: u32) -> u32 => x / ((~0:u8) ^ 255)
func tail(a: u8) -> (r: u32) { a << 12 }
func element(a: u8) -> [1]u32 => [a << 12]
func summed() -> [1]u32 => [255:u8 + 1:u8]
func repeated(a: u8) -> [2]u32 => [a << 12; 2]
func pair(a: u8) -> (u32, u32) => (a << 12, 255:u8 + 1:u8)
func annotated(a: u8) -> u64 => (a:u8 << 12) + 0
test "an if of constants under an operator" { assert halved(true) == 3.5 && named(true) == 3.5 }
test "a float constant is a use that holds a u32" { assert met(7, 2) }
test "a divisor at its register's width" { assert divided(510) == 0 }
test "widths of the place" { assert tail(1) == 4096 && element(1)[0] == 4096 && summed()[0] == 256 && repeated(1)[1] == 4096 && pair(1).0 == 4096 && pair(1).1 == 256 && annotated(1) == 4096 }
`
      expect((await runTestsOfSource(src)).failed).toEqual([])
      const errs = (source: string) => typecheck(parse(source).module as AST.Module).errors.map((e) => e.message)
      const zero = ["integer '/' by zero: it always traps"]
      expect(errs('func f(x: u32) -> u32 => x / ((~0:u8) ^ 4294967295)')).toEqual(zero)
      expect(errs('func f(x: u32) -> u32 {\n let y = x\n y /= ((~0:u8) ^ 4294967295)\n return y\n}')).toEqual(["integer '/=' by zero: it always traps"])
      expect(errs('func f(a: u8) -> u8 => a << 12')).toEqual(['shift count 12 is not below the width of u8, 8 bits'])
    })
    test('a builtin whose value is of its operands\' type is an operator: the use flows back into its operands (#506)', async () => {
      const src = `func top(a: u8, b: u8) -> u32 => max(a + b, a * b)
func bottom(a: u8, b: u8) -> u32 => min(a + b, a * b)
func gap(a: u8, b: u8) -> i32 => abs(b - a)
func root(a: f32) -> f64 => sqrt(a * a)
test "max" { assert top(200, 100) == 20000 }
test "min" { assert bottom(200, 100) == 300 }
test "abs" { assert gap(250, 50) == 200 }
test "sqrt" { assert root(100000000000000000000.0) > 1.0e19 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['max', 'min', 'abs', 'sqrt'], failed: [] })
      // (a builtin whose value has a type of its own is no operator: its
      // operands are registers of their own, as a comparison's are)
      expect(ops('func g(a: u32, b: u32) -> u64 => clz(a + b)')).toEqual(['i64.extend_i32_u', 'i32.clz', 'i32.add'])
      expect(ops('func g(a: u32, b: u32) -> u64 => ctz(a * b)')).toEqual(['i64.extend_i32_u', 'i32.ctz', 'i32.mul'])
      expect(ops('func g(a: u32, b: u32) -> u64 => popcnt(a - b)')).toEqual(['i64.extend_i32_u', 'i32.popcnt', 'i32.sub'])
      expect(funcWat('func g(a: u8, b: u8) -> u128 => mul_hi(a + b, b)')).toContain('(i64.extend_i32_u (i32.and (i32.add (local.get $a) (local.get $b)) (i32.const 255)))')
      expect(ops('func g(a: u8) -> u32 => sizeof(u64) + a')).toEqual(['i32.add'])
    })
    test('a builtin operator is one path with the operators: its operands meet as theirs do, in either form', async () => {
      const src = `func counted(x: u8) -> i64 {
  let c = 0
  for i in 300 { c += 1 }
  return max(c, x)
}
func over(x: u8) -> bool {
  let c = 0
  for i in 300 { c += 1 }
  return max(c, x) > 100
}
func call_max(a: u8, b: u8) -> u32 => max(a, b + 200)
func method_max(a: u8, b: u8) -> u32 => a.max(b + 200)
func call_min(a: u8, b: u8) -> u32 => min(a * b, 1000)
func method_min(a: u8, b: u8) -> u32 => (a * b).min(1000)
func call_abs(a: i8) -> i16 => abs(a)
func method_abs(a: i8) -> i16 => a.abs()
func call_sqrt(a: f32) -> f64 => sqrt(a * a)
func method_sqrt(a: f32) -> f64 => (a * a).sqrt()
func call_sign(a: f32, b: f64) -> f64 => copysign(a * a, b)
func method_sign(a: f32, b: f64) -> f64 => (a * a).copysign(b)
func call_round(a: f32) -> f64 => floor(a * a) + ceil(a * a) + trunc(a * a) + nearest(a * a)
func method_round(a: f32) -> f64 => (a * a).floor() + (a * a).ceil() + (a * a).trunc() + (a * a).nearest()
func shifted(n: u32) -> i64 => abs(1 << n)
test "a variable of constants meets the other operand" { assert counted(10) == 300 && !over(10) }
test "max" { assert call_max(1, 100) == 300 && method_max(1, 100) == 300 }
test "min" { assert call_min(200, 100) == 1000 && method_min(200, 100) == 1000 }
test "abs" { assert call_abs(-128) == 128 && method_abs(-128) == 128 }
test "sqrt" { assert call_sqrt(100000000000000000000.0) == method_sqrt(100000000000000000000.0) && call_sqrt(100000000000000000000.0) > 1.0e19 }
test "copysign" { assert call_sign(100000000000000000000.0, -1.0) == method_sign(100000000000000000000.0, -1.0) && call_sign(100000000000000000000.0, -1.0) < -1.0e39 }
test "rounding" { assert call_round(100000000000000000000.0) == method_round(100000000000000000000.0) && call_round(100000000000000000000.0) > 1.0e40 }
test "a shift of a constant" { assert shifted(40) == 1099511627776 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['a variable of constants meets the other operand', 'max', 'min', 'abs', 'sqrt', 'copysign', 'rounding', 'a shift of a constant'], failed: [] })
    })
    test('a use reaches a variable a branch declares, wherever the if is', async () => {
      const branch = 'if p {\n let j = x + 1\n j\n} else { y }'
      const src = `func w(v: u32) -> u32 => v
func added(p: bool, x: u8, y: u16) -> u32 => (${branch}) + 1
func negated(p: bool, x: u8, y: u16) -> u32 => -(${branch})
func most(p: bool, x: u8, y: u16) -> u32 => max(1, ${branch})
func given(p: bool, x: u8, y: u16) -> u32 => w((${branch}) + 1)
test "added" { assert added(true, 255, 0) == 257 }
test "negated" { assert negated(true, 255, 0) == 4294967040 }
test "most" { assert most(true, 255, 0) == 256 }
test "given" { assert given(true, 255, 0) == 257 }
`
      expect(await runTestsOfSource(src)).toEqual({ ran: ['added', 'negated', 'most', 'given'], failed: [] })
    })
    test('an if and its branches are a register: each branch flows in, and the use flows back (#485)', () => {
      expect(ops('func g(p: bool, a: u16) -> u32 {\n let v = if p { a } else { 70000 }\n return v\n}')).not.toContain('i64.extend_i32_u')
      expect(ops('func g(p: bool, a: u32, b: u32) -> u64 => if p { a * b } else { b }')).toContain('i64.mul')
    })
    test('a negation and a complement are registers too', () => {
      expect(ops('func g(a: i32) -> i64 => -a')).toEqual(['i64.sub', 'i64.extend_i32_s'])
      expect(funcWat('func g(a: u8) -> u32 => ~a')).toContain('(i32.xor (local.get $a) (i32.const -1))')
    })
    test('an annotation is a typed use; a cast is a boundary', () => {
      expect(ops('func g(a: u32, b: u32) -> u64 => (a * b):u64')).toEqual(['i64.mul', 'i64.extend_i32_u', 'i64.extend_i32_u'])
      expect(ops('func g(a: u32, b: u32) -> u64 => (a * b) as u64')).toEqual(['i64.extend_i32_u', 'i32.mul'])
      expect(ops('func g(a: u32, b: u32) -> u64 => a:u64 * b')).toEqual(['i64.mul', 'i64.extend_i32_u', 'i64.extend_i32_u'])
      expect(ops('func g(p: bool, a: u32, b: u32) -> u64 => (if p { a * b } else { b }):u64')).toContain('i64.mul')
    })
    test('integers given to a float that holds them are added as floats, and a complement of a typed constant is of its register\'s type', () => {
      expect(ops('func g(a: u16, b: u16) -> f64 => a + b')).toEqual(['f64.add', 'f64.convert_i32_u', 'f64.convert_i32_u'])
      expect(ops('func g(a: u16, b: u16) -> f64 => a % b')).toContain('i32.rem_u')
      expect(funcWat('func g() -> u32 => ~0:u8')).toContain('(i32.xor (i32.const 0) (i32.const -1))')
      expect(funcWat('func g() -> u32 => (~0:u8) as u32')).toContain('255')
    })
  })

  // An operand is typed by its own node: a nested expression that starts or
  // ends where its parent does must not take the parent's type.
  describe('nested operands keep their own types', () => {
    test('signed division on the right of a comparison', () => {
      const wat = funcWat('func f(a: i32, b: i32, c: i32) -> bool => a < b / c')
      expect(wat).toContain('(i32.lt_s (local.get $a) (i32.div_s (local.get $b) (local.get $c)))')
    })

    test('64-bit addition on the right of a comparison', () => {
      const wat = funcWat('func f(a: i64, b: i64, c: i64) -> bool => a < b + c')
      expect(wat).toContain('(i64.lt_s (local.get $a) (i64.add (local.get $b) (local.get $c)))')
    })

    test('float multiplication on the right of a comparison', () => {
      const wat = funcWat('func f(a: f64, b: f64) -> bool => a >= 0.72 * b')
      expect(wat).toContain('(f64.ge (local.get $a) (f64.mul (f64.const 0.72) (local.get $b)))')
    })

    test('a narrower product is computed in the type of the sum it is an operand of', () => {
      const wat = funcWat('func f(a: i64, b: i32, c: i32) -> i64 => a + b * c')
      expect(wat).toContain('(i64.add (local.get $a) (i64.mul (i64.extend_i32_s (local.get $b)) (i64.extend_i32_s (local.get $c))))')
      // (what `as` converts is computed in its own type)
      expect(funcWat('func f(a: i64, b: i32, c: i32) -> i64 => a + (b * c) as i64')).toContain('(i64.add (local.get $a) (i64.extend_i32_s (i32.mul (local.get $b) (local.get $c))))')
    })

    test('a narrower sum on the right of a comparison is computed in the type the operands meet at', () => {
      const wat = funcWat('func f(a: i64, b: i32, c: i32) -> bool => a < b + c')
      expect(wat).toContain('(i64.lt_s (local.get $a) (i64.add (i64.extend_i32_s (local.get $b)) (i64.extend_i32_s (local.get $c))))')
    })

    test('comparisons on both sides of a logical operator', () => {
      const wat = funcWat('func f(a: i64, b: i64) -> bool => a == b && a < b - 1')
      expect(wat).toContain('(i64.eq (local.get $a) (local.get $b))')
      expect(wat).toContain('(i64.lt_s (local.get $a) (i64.sub (local.get $b) (i64.const 1)))')
    })

    test('a member expression argument is found by a builtin', () => {
      const wat = funcWat('func f(a: []u8, b: []u8) -> u32 => min(a.len, b.len)')
      expect(wat).toContain('i32.lt_u')
    })

    test('a compound assignment computes an operator value in the type of what it assigns', () => {
      const wat = funcWat(`func f(a: i32, b: i32) -> i64 {
        let x: i64 = 1
        x += a * b
        return x
      }`)
      expect(wat).toContain('(i64.add (local.get $x) (i64.mul (i64.extend_i32_s (local.get $a)) (i64.extend_i32_s (local.get $b))))')
    })
  })

  // The checker marks each value that meets a wider type; codegen converts it
  // there, and only where the wasm type changes.
  describe('implicit widening', () => {
    test('an integer operand of a float operation', () => {
      const wat = funcWat('func f(r: f64, n: i32) -> f64 => r * n')
      expect(wat).toContain('(f64.mul (local.get $r) (f64.convert_i32_s (local.get $n)))')
    })

    test('an unsigned operand converts unsigned', () => {
      const wat = funcWat('func f(r: f64, n: u32) -> bool => n >= r')
      expect(wat).toContain('(f64.ge (f64.convert_i32_u (local.get $n)) (local.get $r))')
    })

    test('f32 promotes to f64', () => {
      const wat = funcWat('func f(a: f32, b: f64) -> f64 => a + b')
      expect(wat).toContain('(f64.add (f64.promote_f32 (local.get $a)) (local.get $b))')
    })

    test('integers extend by their own sign', () => {
      const wat = funcWat('func f(a: i32, b: u32, c: i64) -> i64 => a + c + b')
      expect(wat).toContain('(i64.add (i64.add (i64.extend_i32_s (local.get $a)) (local.get $c)) (i64.extend_i32_u (local.get $b)))')
    })

    test('widening within 32 bits costs nothing', () => {
      const wat = funcWat('func f(a: u8, b: i32) -> bool => a < b')
      expect(wat).toContain('(i32.lt_s (local.get $a) (local.get $b))')
    })

    test('a float constant makes an integer operand a float', () => {
      const wat = funcWat('func f(n: i32) -> f64 => n * 0.5')
      expect(wat).toContain('(f64.mul (f64.convert_i32_s (local.get $n)) (f64.const 0.5))')
    })

    test('let, assignment and compound assignment', () => {
      const wat = funcWat(`func f(n: i32, x: f32) -> f64 {
        let a: f64 = n
        a = x
        a += n
        a /= x
        return a
      }`)
      expect(wat).toContain('(local.set $a (f64.convert_i32_s (local.get $n)))')
      expect(wat).toContain('(local.set $a (f64.promote_f32 (local.get $x)))')
      expect(wat).toContain('(local.set $a (f64.add (local.get $a) (f64.convert_i32_s (local.get $n))))')
      expect(wat).toContain('(local.set $a (f64.div (local.get $a) (f64.promote_f32 (local.get $x))))')
    })

    test('return, with a block or an expression body', () => {
      expect(funcWat('func f(n: i32) -> i64 { return n }')).toContain('(i64.extend_i32_s (local.get $n)) (return)')
      expect(funcWat('func f(x: f32) -> f64 => x')).toContain('(f64.promote_f32 (local.get $x))')
    })

    test('call arguments and constructor fields', () => {
      const wat = modWat(`
        type Pair = (a: i64, b: f64)
        func take(x: i64, y: f64) -> f64 => y
        func f(n: i32) -> f64 => take(n, n)
        func g(a: i32, b: f32) -> Pair => Pair(a:, b:)
      `)
      expect(wat).toContain('(call $take (i64.extend_i32_s (local.get $n)) (f64.convert_i32_s (local.get $n)))')
      expect(wat).toContain('(i64.extend_i32_s (local.get $a)) (f64.promote_f32 (local.get $b))')
    })

    test('if and elif branches', () => {
      const wat = funcWat('func f(c: bool, n: i32, x: f64) -> f64 => if c { n } else { x }')
      expect(wat).toContain('(if (result f64) (local.get $c) (then (f64.convert_i32_s (local.get $n))) (else (local.get $x)))')
      const inferred = funcWat(`func f(c: bool, n: i32, big: i64) -> i64 {
        let v = if c { n } else { big }
        return v
      }`)
      expect(inferred).toContain('(if (result i64) (local.get $c) (then (i64.extend_i32_s (local.get $n))) (else (local.get $big)))')
      const chained = funcWat('func f(k: i32, n: i32, big: i64) -> i64 => if k == 0 { n } elif k == 1 { big } else { 0 }')
      expect(chained).toContain('(then (i64.extend_i32_s (local.get $n)))')
    })

    test('a constant is emitted in the type it is used as', () => {
      expect(funcWat('func f() -> f32 { let x: f32 = 1.0 / 3\n return x }')).toContain('(f32.div (f32.const 1) (f32.const 3))')
      expect(funcWat('func f(n: i64) -> i64 => n + 2 * 3')).toContain('(i64.add (local.get $n) (i64.mul (i64.const 2) (i64.const 3)))')
      expect(funcWat('func f(x: f64) -> bool => x > 0')).toContain('(f64.gt (local.get $x) (f64.const 0))')
    })

    test('the elements of an array literal', () => {
      const wat = funcWat(`func f(n: i32) -> f64 {
        let a: [2]f64 = [n, 2]
        let b: [2]i64 = [0; 2]
        return a[0]
      }`)
      expect(wat).toContain('(local.set $a_0 (f64.convert_i32_s (local.get $n)))')
      expect(wat).toContain('(local.set $a_1 (f64.const 2))')
      expect(wat).toContain('(local.set $b_1 (i64.const 0))')
    })

    test('the elements of an untyped array literal, to the widest of them', () => {
      const wat = funcWat(`func f(n: i32, big: i64) -> i64 {
        let a = [n, big, 1]
        return a[0]
      }`)
      expect(wat).toContain('(local.set $a_0 (i64.extend_i32_s (local.get $n)))')
      expect(wat).toContain('(local.set $a_1 (local.get $big))')
      expect(wat).toContain('(local.set $a_2 (i64.const 1))')
    })

    test('an integer literal is float data in a float array', () => {
      const wat = modWat(`
        export memory 1
        data halves = [1:f32, 2, 3]
        export func f() -> f32 => halves[1]
      `)
      // 1.0, 2.0, 3.0 as little-endian f32: 0000803f 00000040 00004040
      expect(wat).toContain('"\\00\\00\\80?\\00\\00\\00@\\00\\00@@"')
    })

    test('a complement is computed in the type it is used as', () => {
      expect(funcWat('func f(x: u64) -> u64 => x & ~0xff')).toContain('(i64.and (local.get $x) (i64.xor (i64.const 255) (i64.const -1)))')
      expect(funcWat('func f(x: u8) -> bool => x == ~0')).toContain('(i32.eq (local.get $x) (i32.and (i32.xor (i32.const 0) (i32.const -1)) (i32.const 255)))')
    })

    test('a constant with a fixed form is converted like a value', () => {
      const wat = funcWat('func f(p: *[4]i32) -> i64 { let n: i64 = p.len\n return n }')
      expect(wat).toContain('(local.set $n (i64.extend_i32_u (i32.const 4)))')
    })
  })

  describe('operators', () => {
    test('float division in a compound assignment', () => {
      const wat = funcWat('func f(x: f64) -> f64 { x /= 2.0\n return x }')
      expect(wat).toContain('(f64.div (local.get $x) (f64.const 2))')
    })

    test('a shift count is fitted to the value, which keeps its sign', () => {
      // (a constant shift at a float place is an i32 one, converted)
      expect(funcWat('func g(c: i32) -> f64 {\n let s: f64 = 1 << c\n return s\n}')).toContain('(f64.convert_i32_s (i32.shl (i32.const 1) (local.get $c)))')
      // (a constant shifted twice, the outer count a u64: 32-bit shifts)
      expect(funcWat('func a(n: u32, m: u64) -> bool => ((1 << n) << m) == 0')).toContain('(i32.shl (i32.shl (i32.const 1) (local.get $n)) (i32.wrap_i64 (local.get $m)))')
      expect(funcWat('func f(x: i64, n: u8) -> i64 => x >> n')).toContain('(i64.shr_s (local.get $x) (i64.extend_i32_u (local.get $n)))')
      expect(funcWat('func f(x: i32, n: u64) -> i32 => x >> n')).toContain('(i32.shr_s (local.get $x) (i32.wrap_i64 (local.get $n)))')
      // (a shift's value is a register of the type of its use; its count is not)
      expect(funcWat('func f(x: i32, n: u64) -> i64 => x >> n')).toContain('(i64.shr_s (i64.extend_i32_s (local.get $x)) (local.get $n))')
      expect(funcWat('func f(x: u32, n: u64) -> u32 { x <<= n\n return x }')).toContain('(i32.shl (local.get $x) (i32.wrap_i64 (local.get $n)))')
    })

    test('a trailing expression widens to the named result', () => {
      const wat = funcWat('func f(n: i32) -> (r: i64) { n }')
      expect(wat).toContain('(i64.extend_i32_s (local.get $n))\n(local.set $r)')
    })

    test('a trailing tuple literal fills the named results, each element widened', () => {
      const wat = funcWat('func f(n: i32) -> (r: i64, s: f64) { (n, n) }')
      expect(wat).toContain('(i64.extend_i32_s (local.get $n)) (f64.convert_i32_s (local.get $n))\n(local.set $s)\n(local.set $r)')
    })

    test('an expression body is the named results: nothing is returned after it', () => {
      const wat = funcWat('func f(n: i32) -> (r: i64, s: f64) => (n, n)')
      expect(wat).toContain('(i64.extend_i32_s (local.get $n)) (f64.convert_i32_s (local.get $n))')
      expect(wat).not.toContain('local.get $r')
    })

    test('an expression body passes a call\'s values on as the named results', () => {
      const wat = funcWat(`func f(n: u32) -> (q: u32, r: u32) => pair(n)
        func pair(n: u32) -> (u32, u32) => (n / 10, n % 10)`)
      expect(wat).toContain('(result i32 i32)')
      expect(wat).toContain('(call $pair (local.get $n))')
      expect(wat).not.toContain('local.get $q')
    })

    test('an if let chain over every variant ends with no else: a tag it has no branch for traps', () => {
      const wat = funcWat(`func f(e: E) -> i32 => if let A(n) = e { n } elif let B = e { 0 }
        enum E { A(i32), B }`)
      expect(wat).toContain('(else (unreachable))')
    })
  })

  describe('narrowing casts', () => {
    test('an i64 cast to an 8- or 16-bit type is cut to its width', () => {
      expect(funcWat('func f(x: i64) -> u8 => x as u8')).toContain('(i32.and (i32.wrap_i64 (local.get $x)) (i32.const 255))')
      expect(funcWat('func f(x: u64) -> i16 => x as i16')).toContain('(i32.shr_s (i32.shl (i32.wrap_i64 (local.get $x)) (i32.const 16)) (i32.const 16))')
    })

    test('a float cast to an 8- or 16-bit type is cut to its width', () => {
      expect(funcWat('func f(x: f64) -> u8 => x as u8')).toContain('(i32.and (i32.trunc_f64_u (local.get $x)) (i32.const 255))')
      expect(funcWat('func f(x: f32) -> i8 => x as i8')).toContain('(i32.shr_s (i32.shl (i32.trunc_f32_s (local.get $x)) (i32.const 24)) (i32.const 24))')
    })

    test('a cast to a 32-bit type needs no cut', () => {
      expect(funcWat('func f(x: i64) -> u32 => x as u32')).toContain('  (i32.wrap_i64 (local.get $x))\n')
      expect(funcWat('func f(x: f64) -> i32 => x as i32')).toContain('  (i32.trunc_f64_s (local.get $x))\n')
    })
  })

  describe('unary operations', () => {
    test('logical not', () => {
      const wat = exprWat('!true')
      expect(wat).toContain('i32.eqz')
    })

    test('bitwise not', () => {
      const wat = exprWat('~5')
      expect(wat).toContain('i32.xor')
    })
  })

  describe('conditionals', () => {
    test('if expression', () => {
      const wat = exprWat('if true { 1 } else { 2 }')
      expect(wat).toContain('if')
      expect(wat).toContain('then')
      expect(wat).toContain('else')
    })

    test('constant branches are all emitted in the type that holds each of them', () => {
      const wat = funcWat(`func f(c: bool) -> i64 {
        let v = if c { -2147483648 } else { 2147483648 }
        return v
      }`)
      expect(wat).toContain('(local $v i64)')
      expect(wat).toContain('(if (result i64) (local.get $c) (then (i64.const -2147483648)) (else (i64.const 2147483648)))')
    })

    test('tuple branches of constants are emitted field by field in one type', () => {
      const wat = funcWat(`func f(c: bool, x: i64) -> i64 {
        let (a, b) = if c { (1, 2) } else { (x, 4) }
        return a + b
      }`)
      expect(wat).toContain('(local $a i64)')
      expect(wat).toContain('(local $b i32)')
      expect(wat).toContain('(if (result i64 i32) (local.get $c) (then (i64.const 1) (i32.const 2)) (else (local.get $x) (i32.const 4)))')
    })

    test('a tuple literal in parentheses takes the expected type field by field', () => {
      const wat = funcWat('func f(n: u8) -> (i64, u32) => ((n, 300))')
      expect(wat).toContain('(i64.extend_i32_u (local.get $n)) (i32.const 300)')
    })

    test('an if let used as a value leaves the value of each branch', () => {
      const wat = funcWat('func f(s: []u8, i: u32, d: i32) -> i32 => if let b = s[i] { b } else { d }')
      expect(wat).toMatch(/\(if \(result i32\) \(i32\.lt_u [^\n]*\(then \(local\.set \$b \(i32\.load8_u [^\n]*\n\(local\.get \$b\)\) \(else \(local\.get \$d\)\)\)/)
      expect(wat).not.toContain('(drop)')
    })

    test('an if let widens each branch to the type its value is used as', () => {
      const wat = funcWat('func f(p: ?*u8, a: i32, b: u32) -> i64 => if let q = p { a } else { b }')
      expect(wat).toContain('(if (result i64)')
      expect(wat).toContain('(i64.extend_i32_s (local.get $a))')
      expect(wat).toContain('(i64.extend_i32_u (local.get $b))')
    })

    test('an if let keeps its elif branches', () => {
      const wat = funcWat(`func f(s: []u8, i: u32, c: bool) -> i32 {
        if let b = s[i] { return 1 } elif c { return 2 } else { return 3 }
      }`)
      expect(wat).toContain('(else (if  (local.get $c) (then (i32.const 2) (return)) (else (i32.const 3) (return))))')
    })

    // Issue #43: an elif let was accepted and bound nothing.
    test('an elif let tests its value and binds it as an if let does', async () => {
      const { stmt, value, write, chain } = await run(`
        data cells = mut [7:u32, 8, 9]
        data names = ["ab", "cde"]
        export func stmt(c: i32, i: u32, j: u32) -> u32 {
          if c == 1 {
            return 1
          } elif let a = names[i] {
            return a.len + 10
          } elif let b = cells[j] {
            return b + 100
          }
          return 0
        }
        export func value(c: i32, i: u32) -> u32 => if c == 1 { 1 } elif let p = &cells[i] { p.* + 20 } elif c == 2 { 2 } else { 0 }
        export func write(c: i32, i: u32, v: u32) -> u32 {
          if c == 1 { } elif let p = &cells[i] { p.* = v }
          return cells[2]
        }
        export func chain(i: u32, j: u32) -> u32 => if let a = cells[i] { a } elif let s = names[j] { s.len * 1000 } else { 5 }
      `)
      expect([stmt(1, 0, 0), stmt(0, 1, 0), stmt(0, 9, 2), stmt(0, 9, 3)]).toEqual([1, 13, 109, 0])
      expect([value(1, 0), value(0, 1), value(2, 7), value(0, 7)]).toEqual([1, 28, 2, 0])
      expect([write(1, 2, 50), write(0, 2, 60), write(0, 3, 70)]).toEqual([9, 60, 60])
      expect([chain(0, 0), chain(5, 0), chain(5, 1), chain(5, 2)]).toEqual([7, 2000, 3000, 5])
    })

    test('an elif let compiles to an if let in the else of the branch before it', () => {
      const wat = funcWat(`func f(c: bool, p: ?*u8) -> u32 {
        if c { return 1 } elif let q = p { return q.* as u32 }
        return 0
      }`)
      expect(wat).toMatch(/\(if {2}\(local\.get \$c\) \(then \(i32\.const 1\) \(return\)\) \(else \(local\.set \$__iflet_ptr_\w+ \(local\.get \$p\)\)\n\(if {2}\(local\.get \$__iflet_ptr_\w+\) \(then \(local\.set \$q \(local\.get \$__iflet_ptr_\w+\)\)/)
    })
  })
})

// === Statement Codegen Tests ===

describe('statement codegen', () => {
  test('return statement', () => {
    const wat = stmtWat('return 42')
    expect(wat).toContain('i32.const 42')
    expect(wat).toContain('return')
  })

  test('conditional return', () => {
    const wat = stmtWat('return 1 when true')
    expect(wat).toContain('if')
    expect(wat).toContain('return')
  })
})

// === Function Codegen Tests ===

describe('function codegen', () => {
  test('simple function', () => {
    const wat = funcWat('func add(a: i32, b: i32) -> i32 => a + b')
    expect(wat).toContain('(func $add')
    expect(wat).toContain('(param $a i32)')
    expect(wat).toContain('(param $b i32)')
    expect(wat).toContain('(result i32)')
    expect(wat).toContain('i32.add')
  })

  test('void function', () => {
    const wat = funcWat('func noop() {}')
    expect(wat).toContain('(func $noop')
    expect(wat).not.toContain('result')
  })

  test('function with local', () => {
    const wat = funcWat(`
      func test() -> i32 {
        let x: i32 = 5
        return x
      }
    `)
    expect(wat).toContain('(local $x i32)')
    expect(wat).toContain('local.set $x')
    expect(wat).toContain('local.get $x')
  })

  test('function with float params', () => {
    const wat = funcWat('func scale(x: f64, s: f64) -> f64 => x * s')
    expect(wat).toContain('(param $x f64)')
    expect(wat).toContain('(param $s f64)')
    expect(wat).toContain('(result f64)')
    expect(wat).toContain('f64.mul')
  })
})

// === Defer Codegen Tests ===

describe('defer codegen', () => {
  // Offsets of each needle in order; -1 where one is missing or out of order.
  const order = (wat: string, needles: string[]) => {
    let at = 0
    return needles.map(n => { const i = wat.indexOf(n, at); if (i >= 0) at = i + n.length; return i })
  }

  test('runs at the end of the block, newest first', () => {
    const wat = funcWat(`
      func f() {
        defer one()
        defer two()
        three()
      }
    `)
    expect(order(wat, ['call $three', 'call $two', 'call $one']).every((i) => i >= 0)).toBe(true)
  })

  test('runs before return, after the value is computed', () => {
    const wat = funcWat(`
      func f(x: i32) -> i32 {
        defer done()
        return x + 1
      }
    `)
    expect(order(wat, ['i32.add', 'call $done', 'return']).every((i) => i >= 0)).toBe(true)
  })

  test('conditional exits run their defers only when taken', () => {
    const wat = funcWat(`
      func f(x: i32) -> i32 {
        defer done()
        return 0 when x == 0
        return 1
      }
    `)
    // Inside the if, and again before the final return.
    expect(wat.match(/call \$done/g)?.length).toBe(2)
    expect(wat).toMatch(/\(if[\s\S]*call \$done[\s\S]*\(return\)/)
  })

  test("break and continue run the loop body defers, not the function's", () => {
    const wat = funcWat(`
      func f() {
        defer outer()
        loop {
          defer inner()
          break
        }
      }
    `)
    // inner: once, before the break that ends the body; outer: once, at the end.
    expect(wat.match(/call \$inner/g)?.length).toBe(1)
    expect(wat.match(/call \$outer/g)?.length).toBe(1)
    expect(order(wat, ['call $inner', 'br $break']).every((i) => i >= 0)).toBe(true)
  })

  test('runs at the end of a test block', async () => {
    const { mkdtemp, writeFile } = await import('fs/promises')
    const { tmpdir } = await import('os')
    const { join } = await import('path')
    const { loadModule } = await import('./loader')
    const { typecheckProgram } = await import('./checker')
    const { programToWatWithTests } = await import('./codegen')
    const file = join(await mkdtemp(join(tmpdir(), 'ents-')), 'defer-test.ents')
    await writeFile(file, `
      func done() {}
      test "cleanup" {
        defer done()
        assert true
      }
    `)
    const load = await loadModule(file, { includeTests: true })
    const check = typecheckProgram(load.modules, file, { includeTests: true })
    const { wat } = programToWatWithTests(load.modules, check.results, file)
    const testFunc = wat.slice(wat.indexOf(';; test "cleanup"'))
    expect(testFunc).toContain('call $done')
  })

  test('only defers already reached run at an early exit', () => {
    const wat = funcWat(`
      func f(x: i32) {
        return when x == 0
        defer later()
      }
    `)
    const early = wat.slice(0, wat.indexOf('(return)'))
    expect(early).not.toContain('call $later')
  })
})

// === Values in Memory ===

// Compiles a module, validates the wasm and returns its exports.
async function run(code: string): Promise<Record<string, (...args: number[]) => unknown>> {
  const { default: wabt } = await import('wabt')
  const wasm = (await wabt()).parseWat('test.wat', modWat(code), { multi_value: true, bulk_memory: true })
  wasm.validate()
  const { buffer } = wasm.toBinary({})
  wasm.destroy()
  const { instance } = await WebAssembly.instantiate(buffer, {})
  return instance.exports as Record<string, (...args: number[]) => unknown>
}

describe('a type view keeps its extent when it runs', () => {
  test("a slice's view converts its length, and a pointer's view indexes its own elements", async () => {
    const e = await run(`type Rgb = (r: u8, g: u8, b: u8)
data block = mut [1:u8, 2, 3, 4, 5, 6, 7, 8]
memory 1
func bytes(p: u32, n: u32) -> []u8 => ((p as [*]u8), n)
func words(p: u32, n: u32) -> []u32 => ((p as [*]u32), n)
export func u32s(n: u32) -> u32 => bytes(64, n).u32.len
export func u8s(n: u32) -> u32 => words(64, n).u8.len
export func u64s(n: u32) -> u32 => bytes(64, n).u64.len
export func rgbs(n: u32) -> u32 => view(Rgb, words(64, n)).len
export func second() -> u32 => block.u32[1]
export func extent() -> u32 => block.u32.len * 100 + view(Rgb, block).len * 10 + block.u16.len
export func word(i: u32) -> u32 => block.u32[i] ?? 99
export func store(i: u32, v: u16) {
  if let w = &block.u16[i] { w.* = v }
}
export func first() -> u8 => block[0]
type Grid = (n: u32, a: [2][3]u16)
data grid: *mut Grid = mut (0, [[1, 2, 3], [4, 5, 6]])
export func in_place() -> u32 {
  let q = view(u8, grid.a)
  q[0] = 7
  let r = grid.a.u8
  r[3] = 1
  return grid.a.u32.len * 100000 + grid.a[0][0] as u32 * 1000 + grid.a[0][1] as u32
}`)
    expect(e.u32s(7)).toBe(1)                     // rounded down
    expect(e.u32s(8)).toBe(2)
    expect(e.u8s(3)).toBe(12)
    expect(e.u8s(0x40000000)).toBe(0)             // 2^32 bytes: the u32 length wraps, as the bytes would
    expect(e.u64s(17)).toBe(2)
    expect(e.rgbs(4)).toBe(5)                     // 16 bytes, 3 to an Rgb: in 64 bits
    expect(e.rgbs(0x40000000)).toBe(1431655765)   // 2^32 bytes / 3, which 32 bits could not work out
    expect(e.second()).toBe(0x08070605)
    expect(e.extent()).toBe(224)
    expect(e.word(1)).toBe(0x08070605)
    expect(e.word(2)).toBe(99)                      // past the extent: none
    e.store(0, 0x0B0A)
    expect(e.first()).toBe(0x0A)
    expect(e.in_place()).toBe(3 * 100000 + 7 * 1000 + 0x102)   // a fixed array in memory is viewed where it lies
  })
})

describe('a pointer or slice from the host', () => {
  test('is checked where it comes in: what it points at lies in memory (#451)', async () => {
    const e = await run(`memory 1
type P = (a: u8, b: u32)
type E = extern (a: u8, b: u32)
export func in2(xs: []u64, i: u32) -> u64 => xs[i] ?? 7
export func packed(xs: []P, i: u32) -> u32 => if let p = xs[i] { p.b } else { 7 }
export func ext(xs: []E, i: u32) -> u32 => if let p = xs[i] { p.b } else { 7 }
export func opt(xs: ?[]u64) -> u32 => if let s = xs { s.len } else { 9 }
export func one(p: *u64) -> u32 => 1
export func row(p: *[4]u32) -> u32 => 1
export func maybe(p: ?*u64) -> u32 => 1
export func held(s: (n: u32, xs: []u8)) -> u32 => s.n
export func unknown(p: [*]u8) -> u32 => 1`)
    // 2 GiB of u64s, of 5-byte and of 8-byte structs, in 64 KiB
    expect(() => e.in2(8, 0x10000000, 1)).toThrow()
    expect(() => e.packed(8, 0x10000000, 1)).toThrow()
    expect(() => e.ext(8, 0x10000000, 1)).toThrow()
    expect(e.in2(8, 0x1FFF, 1)).toBe(0n)            // the rest of memory
    expect(() => e.in2(8, 0x2000, 1)).toThrow()      // one element past it
    expect(() => e.in2(8, 0x20000000, 1)).toThrow()  // ends at 2^32 + 8: wraps 32 bits
    expect(e.in2(0x10000, 0, 1)).toBe(7n)           // empty, at the end of memory
    expect(() => e.in2(0x10001, 0, 1)).toThrow()
    expect(e.packed(8, 13105, 0)).toBe(0)          // 65525 bytes, to 65533
    expect(() => e.packed(8, 13106, 0)).toThrow()
    expect(e.opt(0, 0x10000000)).toBe(9)           // none, at address 0: not checked
    expect(e.opt(8, 3)).toBe(3)
    expect(() => e.opt(8, 0x10000000)).toThrow()
    expect(e.one(0xFFF8)).toBe(1)
    expect(() => e.one(0xFFF9)).toThrow()
    expect(() => e.one(0)).toThrow()                // a plain pointer is never 0
    expect(e.row(0xFFF0)).toBe(1)
    expect(() => e.row(0xFFF1)).toThrow()
    expect(e.maybe(0)).toBe(1)                     // none: not checked
    expect(e.maybe(0xFFF8)).toBe(1)
    expect(() => e.maybe(0xFFF9)).toThrow()
    expect(e.held(5, 8, 10)).toBe(5)               // a slice inside a struct
    expect(() => e.held(5, 0xFFFF, 2)).toThrow()
    expect(e.unknown(0xFFFFFFFF)).toBe(1)          // a many-pointer has no extent to check
    expect(() => e.unknown(0)).toThrow()           // but is never 0
  })

  test('a plain slice at address 0 is only the empty one; an optional one there is none, whatever its length', async () => {
    const e = await run(`memory 1
export func len(xs: []u8) -> u32 => xs.len
export func first(xs: []u8) -> u32 => if let p = &xs[0] { 1 } else { 0 }
export func opt(xs: ?[]u8) -> u32 => if let s = xs { s.len } else { 9 }`)
    expect(e.len(0, 0)).toBe(0)
    expect(() => e.len(0, 1)).toThrow()
    expect(() => e.first(0, 1)).toThrow()
    expect(e.first(8, 1)).toBe(1)
    expect(e.opt(0, 5)).toBe(9)
    const { default: wabt } = await import('wabt')
    const wasm = (await wabt()).parseWat('test.wat', modWat(`memory 1
import "env" "get" func get() -> []u8
import "env" "maybe" func maybe() -> ?[]u8
export func n() -> u32 => get().len
export func m() -> u32 => if let s = maybe() { s.len } else { 9 }`), { multi_value: true, bulk_memory: true })
    wasm.validate()
    const { buffer } = wasm.toBinary({})
    wasm.destroy()
    let given = [0, 0]
    const { instance } = await WebAssembly.instantiate(buffer, { env: { get: () => given, maybe: () => given } })
    const [n, m] = [instance.exports.n as () => number, instance.exports.m as () => number]
    expect([n(), m()]).toEqual([0, 9])
    given = [0, 1]
    expect(() => n()).toThrow()
    expect(m()).toBe(9)
  })

  test('an empty range of the empty slice at address 0 fits, and is not none', async () => {
    const e = await run(`memory 1
export func or_x(s: []u8, n: u32) -> u32 => (s[..n] ?? "x").len
export func found(s: []u8, n: u32) -> u32 => if let r = s[..n] { r.len + 1 } else { 0 }
func empty() -> (s: []u8) { }
export func default_or_x(n: u32) -> u32 => (empty()[..n] ?? "x").len
export func default_found(n: u32) -> u32 => if let r = empty()[..n] { r.len + 1 } else { 0 }`)
    expect([e.or_x(0, 0, 0), e.found(0, 0, 0), e.default_or_x(0), e.default_found(0)]).toEqual([0, 1, 0, 1])
    expect([e.or_x(0, 0, 1), e.found(0, 0, 1), e.default_or_x(1), e.default_found(1)]).toEqual([1, 0, 1, 0])
  })

  test('a plain and an optional slice are compared as optionals, in either order', async () => {
    const e = await run(`memory 1
export func ab(a: []u8, b: ?[]u8) -> bool => a == b
export func ba(a: []u8, b: ?[]u8) -> bool => b == a
export func nab(a: []u8, b: ?[]u8) -> bool => a != b
export func nba(a: []u8, b: ?[]u8) -> bool => b != a`)
    const all = (...args: number[]) => [e.ab(...args), e.ba(...args), e.nab(...args), e.nba(...args)]
    expect(all(0, 0, 0, 5)).toEqual([1, 1, 0, 0])   // both none
    expect(all(8, 2, 8, 2)).toEqual([1, 1, 0, 0])
    expect(all(8, 2, 8, 3)).toEqual([0, 0, 1, 1])
    expect(all(8, 2, 0, 2)).toEqual([0, 0, 1, 1])
  })

  test("is checked where an imported function's result comes in", async () => {
    const { default: wabt } = await import('wabt')
    const wasm = (await wabt()).parseWat('test.wat', modWat(`memory 1
import "env" "get" func get() -> []u32
export func n() -> u32 => get().len`), { multi_value: true, bulk_memory: true })
    wasm.validate()
    const { buffer } = wasm.toBinary({})
    wasm.destroy()
    let given = [8, 4]
    const { instance } = await WebAssembly.instantiate(buffer, { env: { get: () => given } })
    const n = instance.exports.n as () => number
    expect(n()).toBe(4)
    given = [0xFFF0, 5]
    expect(() => n()).toThrow()
  })

  test("in an enum's payload is checked by the tag its variant is read by, a 64-bit slot's wrapped", async () => {
    const e = await run(`memory 1
enum Inner { A(xs: []u8), B }
enum Outer { X(i: Inner), Y(v: u64) }
export func f(o: Outer) -> u32 => if let X(i) = o { if let A(xs) = i { xs.len } else { 0 } } else { 1 }`)
    expect(e.f(0, 0n, 8, 3)).toBe(3)
    expect(() => e.f(0, 0n, 8, 0x20000)).toThrow()
    // The inner tag is A in its low 32 bits, which the body reads it by
    expect(() => e.f(0, 0x100000000n, 8, 0x20000)).toThrow()
    expect(e.f(0, 1n, 0, 0x20000)).toBe(0)
  })

  test('is checked only where the host calls: a call from inside checks nothing', async () => {
    const e = await run(`memory 1
export func count(xs: []u64) -> u32 => xs.len
export func inside() -> u32 => count((0 as [*]u64, 0x10000000))`)
    expect(() => e.count(0, 0x10000000)).toThrow()
    expect(e.inside()).toBe(0x10000000)
  })
})

describe('a plain pointer from the host', () => {
  test("only at the wasm's own exports: a library's export is called from inside", async () => {
    const { mkdtemp, writeFile } = await import('fs/promises')
    const { tmpdir } = await import('os')
    const { join } = await import('path')
    const { loadModule } = await import('./loader')
    const { typecheckProgram } = await import('./checker')
    const { programToWat } = await import('./codegen')
    const dir = await mkdtemp(join(tmpdir(), 'ents-'))
    await writeFile(join(dir, 'lib.ents'), 'export func first(p: *u32) -> u32 => 1\n')
    const main = join(dir, 'main.ents')
    await writeFile(main, 'import "./lib" "first" func first(p: *u32) -> u32\ndata x = 1:u32\nexport func f(p: *u32) -> u32 => first(x)\n')
    const load = await loadModule(main)
    const check = typecheckProgram(load.modules, main)
    const wat = programToWat(load.modules, check.results, main)
    const body = (name: string) => wat.slice(wat.indexOf(`(func $${name} `), wat.indexOf('\n  )', wat.indexOf(`(func $${name} `)))
    expect(body('f%entry')).toContain('unreachable')
    expect(body('f')).not.toContain('unreachable')
    expect(body('lib$first')).not.toContain('unreachable')
  })
})

describe('a range fill of a float or of an unsigned integer', () => {
  test('-1.0 is stored as -1.0, never as the bytes 255 (a NaN)', async () => {
    const e = await run(`memory 1
type S = (a: f32, b: i32)
data fl = mut [0.0:f32; 4]
data db = mut [0.0:f64; 2]
data st = mut [S(0.0, 0); 2]
export func f32s() -> f32 { fl[..] = -1.0
  return fl[3] }
export func f64s() -> f64 { db[..] = -1.0
  return db[1] }
export func many(p: [*]mut f32, n: u32) -> f32 { p[..n] = -1.0
  return p[n - 1] }
export func structs() -> f32 { st[..] = S(-1.0, -1)
  return st[1].a + (st[1].b as f32) }`)
    expect([e.f32s(), e.f64s(), e.many(64, 3), e.structs()]).toEqual([-1, -1, -1, -2])
  })

  test('the largest u32 and u64 are all ones, one memory.fill of 255', async () => {
    const source = `memory 1
export func w(p: [*]mut u32, n: u32) { p[..n] = 0xFFFFFFFF }
export func d(p: [*]mut u64, n: u32) { p[..n] = 0xFFFFFFFFFFFFFFFF }
export func at(p: [*]u32) -> u32 => p[0]`
    expect(modWat(source).match(/\(memory\.fill [^\n]*\(i32\.const 255\)/g)).toHaveLength(2)
    const e = await run(source)
    e.w(16, 1)
    e.d(24, 1)
    expect([e.at(16) >>> 0, e.at(20), e.at(24) >>> 0, e.at(28) >>> 0]).toEqual([0xFFFFFFFF, 0, 0xFFFFFFFF, 0xFFFFFFFF])
  })
})

describe('a range fill of all ones', () => {
  test('is one memory.fill of the byte 255, which tests the whole span before it writes', async () => {
    const source = `memory 1
export func fill(p: [*]mut i32, n: u32) { p[..n] = -1 }
export func fill64(p: [*]mut i64, n: u32) { p[..n] = -1 }
export func at(p: [*]i32) -> i32 => p[0]`
    const wat = modWat(source)
    expect(wat.match(/\(memory\.fill [^\n]*\(i32\.const 255\)/g)).toHaveLength(2)
    const e = await run(source)
    e.fill(16, 2)
    expect([e.at(16), e.at(20), e.at(24)]).toEqual([-1, -1, 0])
    e.fill64(32, 1)
    expect([e.at(32), e.at(36), e.at(40)]).toEqual([-1, -1, 0])
    expect(() => e.fill(0xFFF8, 4)).toThrow()
    expect(e.at(0xFFF8)).toBe(0)
  })
})

describe('a range fill with bounds tested when it runs', () => {
  test('computes its value before the bounds are tested', async () => {
    const e = await run(`data buf = mut [0:u8; 8]
data wide = mut [0:u32; 4]
global calls: u32 = 0
func next_byte() -> u8 {
  calls += 1
  return 7
}
func next_word() -> u32 {
  calls += 1
  return 9
}
export func fill_bytes(n: u32) { buf[0..n] = next_byte() }
export func fill_words(n: u32) { wide[0..n] = next_word() }
export func count() -> u32 => calls`)
    expect(() => e.fill_bytes(99)).toThrow()
    expect(() => e.fill_words(99)).toThrow()
    expect(e.count()).toBe(2)
    e.fill_bytes(3)
    expect(e.count()).toBe(3)
  })

  test('tests the bounds as they were before the value was computed', async () => {
    const e = await run(`data buf = mut [0:u8; 8]
data wide = mut [0:u32; 8]
export func bytes(k: u32) -> u8 {
  let n = k
  func value() -> u8 {
    n = 99
    return 5
  }
  buf[..n] = value()
  return buf[2]
}
export func words(k: u32) -> u32 {
  let n = k
  func value() -> u32 {
    n = 99
    return 6
  }
  wide[..n] = value()
  return wide[2]
}`)
    expect(e.bytes(3)).toBe(5)
    expect(e.words(3)).toBe(6)
    expect(() => e.bytes(9)).toThrow()
  })

  test('a chain that names every variant traps on a tag none names, as a statement too', async () => {
    const e = await run(`enum E { A(x: i32), B(y: u32) }
export func g(e: E) -> (r: u32) {
  if let A(x) = e {
    r = 1
  } elif let B(y) = e {
    r = 2
  }
}`)
    expect(e.g(0, 5)).toBe(1)
    expect(e.g(1, 5)).toBe(2)
    expect(() => e.g(7, 5)).toThrow()
  })

  test('a copy of wide elements whose bytes pass 32 bits traps', async () => {
    const e = await run(`export func copy(dp: u32, sp: u32, n: u32) -> u32 {
  let d = (dp as [*]mut u32)[..n]
  let s = (sp as [*]u32)[..n]
  d[..] = s
  return n
}`)
    expect(e.copy(64, 128, 4)).toBe(4)
    expect(() => e.copy(64, 128, 2 ** 30)).toThrow()
  })

  test('a fill of wide elements over a proven range tests its bytes too', async () => {
    const e = await run(`export func zeros(d: []mut u32) { d[..] = 0 }
export func sevens(d: []mut u64) { d[..] = 7 }
export func rows(n: u32) -> u32 {
  let d = (16 as [*]mut u32)[..n]
  d[..] = 5
  return (16 as *u32).*
}
export func peek() -> u32 => (16 as *u32).*`)
    e.zeros(64, 4)
    e.sevens(64, 2)
    expect(e.rows(2)).toBe(5)
    expect(() => e.zeros(64, 2 ** 30)).toThrow()
    expect(() => e.sevens(64, 2 ** 29)).toThrow()
    expect(() => e.rows(2 ** 30)).toThrow()
    // A trap before anything is written: the first word is as it was.
    expect(() => e.sevens(16, 2 ** 29 + 1)).toThrow()
    expect(e.peek()).toBe(5)
  })

  test('a range of a constant length tests no bytes', () => {
    const wat = modWat(`func f(d: [*]mut u32, s: [*]u32) { d[2..10] = s[..8] }
func g(d: [*]mut u32) { d[..1073741823] = 0 }`)
    expect(wat).not.toContain('unreachable')
  })

  test('a constant range inside a range the checker does not count is still tested', async () => {
    const e = await run(`func copy_into(d: [*]mut u32, s: []u32) { d[..1073741824][..] = s }
export func copy(s: []u32) { copy_into(64 as [*]mut u32, s) }`)
    expect(() => e.copy(64, 2 ** 30)).toThrow()
  })
})

// The body of one function of a module, one instruction per line.
function bodyOf(code: string, name: string): string[] {
  const parseResult = parse(code)
  if (parseResult.errors.length > 0) {
    throw new Error(`Parse error: ${parseResult.errors[0].message}`)
  }
  const module = parseResult.module as AST.Module
  const decl = module.decls.find((d): d is AST.FuncDecl => d.kind === 'FuncDecl' && d.ident === name)
  if (!decl) throw new Error(`No function ${name}`)
  const lines = funcToWat(decl, typecheck(module)).split('\n').map((l) => l.trim())
  return lines.slice(1, -1).filter((l) => l !== '' && !l.startsWith('(local $'))
}

const SPOT = `
  data space = mut [0:u8; 256]
  type Spot = (c: i32, di: i32, room: i32)
  type Lane = (cells: []i32, free: i32)
  type Option = (d: i32, lane: Lane)
  global calls: u32 = 0
  func next() -> u32 {
    calls += 1
    return calls
  }
  func make(n: i32) -> Spot => Spot(n, n + 1, n + 2)
  func pair() -> []i32 => ((space as [*]i32), 2:u32)
`

describe('counted loops', () => {
  test('a negative signed count runs the loop zero times', async () => {
    const { count, small, unsigned } = await run(`
      export func count(n: i32) -> i32 {
        let t = 0
        for i in n {
          t += 1
          break when t > 1000
        }
        return t
      }
      export func small(n: i8) -> i32 {
        let t = 0
        for i in n { t += 1 }
        return t
      }
      export func unsigned(n: u32) -> u32 {
        let t: u32 = 0
        for i in n {
          t += 1
          break when t > 1000
        }
        return t
      }
    `)
    expect([count(3), count(0), count(-1), count(-2147483648), count(2147483647)]).toEqual([3, 0, 0, 0, 1001])
    expect([small(5), small(-3)]).toEqual([5, 0])
    // An unsigned count of 2^32 - 1 is that many.
    expect([unsigned(3), unsigned(0), unsigned(-1)]).toEqual([3, 0, 1001])
  })

  // Issue #257: a signed count was compared signed, so an i given 2^31 or
  // more was below it, and the loop did not end.
  test('the variable of a signed count is a u32, compared unsigned with it', async () => {
    const code = `
      func five() -> i32 => 5
      global g: i32 = 5
      type L = (n: i8, m: u32)
      export func call() -> u32 {
        let t: u32 = 0
        for i in five() { t += 1 }
        return t
      }
      export func changed(n: i32) -> u32 {
        let t: u32 = 0
        for i in n { n = -1  t += 1 }
        return t
      }
      export func glob() -> u32 {
        let t: u32 = 0
        for i in g { t += 1 }
        return t
      }
      export func field(n: i32) -> u32 {
        let l = L(n as i8, 0)
        let t: u32 = 0
        for i in l.n { t += 1 }
        return t
      }
      export func steps(n: i32) -> u32 {
        let t: u32 = 0
        for i in n { t += i }
        return t
      }
    `
    const { call, changed, glob, field, steps } = await run(code)
    expect([call(), changed(5), glob(), field(5)]).toEqual([5, 5, 5, 5])
    // A negative count runs no pass, and one that isn't runs as many.
    expect([changed(-5), changed(0), field(-3), steps(4), steps(-4), steps(-2147483648)]).toEqual([0, 0, 0, 6, 0, 0])
    // The count is tested for being above 0 once, before the first pass,
    // and i is compared unsigned with it after each pass (11.3).
    expect(bodyOf('func steps(n: i32) -> u32 {\n let t: u32 = 0\n for i in n { t += i }\n return t\n}', 'steps')).toEqual([
      '(local.set $t (i32.const 0))',
      '(local.set $i (i32.const 0))',
      '(if $break (i32.gt_s (local.get $n) (i32.const 0)) (then',
      '(loop $next',
      '(block $continue',
      '(local.set $t (i32.add (local.get $t) (local.get $i)))',
      ')',
      '(br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $n)))',
      ')',
      '))',
      '(local.get $t) (return)',
      '(unreachable)',
    ])
  })

  test('an unsigned or constant count is compared unsigned, a signed one is guarded signed, and a constant one has no guard', () => {
    const wat = modWat(`
      def k = -3
      export func f(n: u32) -> u32 {
        let t: u32 = 0
        for i in n { t += 1 }
        for i in 4 { t += 1 }
        for i in -3 { t += 1 }
        for i in k { t += 1 }
        return t
      }
    `)
    const step = (count: string) => `(br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) ${count}))`
    expect(wat).toContain('(if $break (local.get $n) (then')
    expect(wat).toContain(step('(local.get $n)'))
    expect(wat).not.toContain('(if $break (i32.const 4)')
    expect(wat).toContain(step('(i32.const 4)'))
    // -3 and the def k of it run no pass: there is no loop for them.
    expect(wat).not.toContain('(i32.const -3)')
    expect(wat.split('(loop $next').length - 1).toBe(2)
    expect(wat).not.toMatch(/i32\.(ge|lt)_s/)
  })

  test('a constant count loop the body breaks out of is in a $break block', async () => {
    const code = `
      export func f(stop: u32) -> u32 {
        let t: u32 = 0
        for i in 4 {
          break when i == stop
          t += 1
        }
        return t
      }
    `
    expect(modWat(code)).toMatch(/\(block \$break\s+\(loop \$next/)
    const { f } = await run(code)
    expect(f(2)).toBe(2)
    expect(f(9)).toBe(4)
  })

  test('the count is evaluated once, before the loop', async () => {
    const code = `
      global calls: i32 = 0
      global limit: u32 = 3
      func next() -> u32 {
        calls += 1
        return 4
      }
      export func call() -> i32 {
        calls = 0
        let t = 0
        for i in next() { t += 1 }
        return calls * 100 + t
      }
      export func local(n: u32) -> u32 {
        let t: u32 = 0
        for i in n {
          n = 0
          t += 1
        }
        return t
      }
      export func glob() -> u32 {
        limit = 3
        let t: u32 = 0
        for i in limit {
          limit = 1
          t += 1
        }
        return t
      }
      export func steady(n: u32) -> u32 {
        let t: u32 = 0
        for i in n { t += i }
        return t
      }
      type Lim = (n: u32, m: u32)
      global glim: Lim = (n: 4, m: 0)
      export func field(n: u32) -> u32 {
        let p: Lim = (n: n, m: 0)
        let t: u32 = 0
        for i in p.n {
          p.n = 1
          t += 1
        }
        return t
      }
      export func gfield() -> u32 {
        glim = (n: 4, m: 0)
        let t: u32 = 0
        for i in glim.n {
          glim.n = 1
          t += 1
        }
        return t
      }
      export func fill(xs: []mut u8) {
        for i in xs.len { xs.ptr[i] = 7 }
      }
    `
    const { call, local, glob, steady, field, gfield } = await run(code)
    expect([call(), local(5), glob(), steady(4)]).toEqual([104, 5, 3, 6])
    // Assigning a field of the variable the count is read from changes it
    // too. (A loop variable cannot take its name: `for n in n` over a
    // parameter n is refused, see checker.test.)
    expect([field(5), gfield()]).toEqual([5, 4])
    // A variable the body doesn't change is read where it is compared; a
    // store through a pointer it holds doesn't change it.
    expect(modWat(code)).toContain('(br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $n)))')
    expect(modWat(code)).toContain('(br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $xs_len)))')
  })
})

// The lowerings of a `for` that the reference states in 11.3, instruction by
// instruction, and what follows from them in 5.2.
describe('for loop lowerings', () => {
  // A loop's scratch locals are named by its offset in the source.
  const shape = (code: string, name: string) => bodyOf(code, name).map((l) => l.replace(/__for_(ptr|end|left)_\d+/g, '__for_$1'))
  const COUNTS = `
    func next() -> u32 => 3
    func constant() -> (t: u32) { for i in 4 { t += i } }
    func variable(n: u32) -> (t: u32) { for i in n { t += i } }
    func computed(n: u32) -> (t: u32) { for i in n * 2 { t += i } }
    func called() -> (t: u32) { for i in next() { t += i } }
    func signed(n: i32) -> (t: u32) { for i in n { t += i } }
    func negative() -> (t: u32) { for i in -3 { t += i } }
  `
  // i = 0; an if on the guard around a loop whose body is the $continue
  // block, then the step, tested unsigned against the count.
  const countLoop = (guard: string, count: string) => [
    '(local.set $i (i32.const 0))',
    `(if $break ${guard} (then`,
    '(loop $next',
    '(block $continue',
    '(local.set $t (i32.add (local.get $t) (local.get $i)))',
    ')',
    `(br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) ${count}))`,
    ')',
    '))',
    '(local.get $t)',
  ]

  test('a count loop is an if on the count around a loop tested after each step', () => {
    // A constant, and a variable the body leaves alone, are read where used.
    // A constant count above 0 has a first pass: the loop alone, with no
    // $break block where nothing breaks.
    expect(shape(COUNTS, 'constant')).toEqual([
      '(local.set $i (i32.const 0))',
      '(loop $next',
      '(block $continue',
      '(local.set $t (i32.add (local.get $t) (local.get $i)))',
      ')',
      '(br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 4)))',
      ')',
      '(local.get $t)',
    ])
    expect(shape(COUNTS, 'variable')).toEqual(countLoop('(local.get $n)', '(local.get $n)'))
    // Anything else is evaluated once, into a scratch local.
    expect(shape(COUNTS, 'computed')).toEqual([
      '(local.set $__tmp_0 (i32.mul (local.get $n) (i32.const 2)))',
      ...countLoop('(local.get $__tmp_0)', '(local.get $__tmp_0)'),
    ])
    expect(shape(COUNTS, 'called')).toEqual([
      '(local.set $__tmp_0 (call $next))',
      ...countLoop('(local.get $__tmp_0)', '(local.get $__tmp_0)'),
    ])
    // A signed count is guarded by being above 0, and then compared unsigned
    // too; a negative constant is a signed count.
    expect(shape(COUNTS, 'signed')).toEqual(countLoop('(i32.gt_s (local.get $n) (i32.const 0))', '(local.get $n)'))
    // A constant count of 0 or below runs no pass, and is nothing.
    expect(shape(COUNTS, 'negative')).toEqual(['(local.get $t)'])
  })

  const WALKS = `
    type Spot = (c: i32, di: i32, room: i32)
    data words = [1:u32, 2, 3]
    data nothing: *[0]u32 = []
    func array() -> (t: u32) { for x in words { t += x } }
    func array_index() -> (t: u32) { for i, x in words { t += x + i } }
    func slice(s: []u16) -> (t: u32) { for x in s { t += x } }
    func slice_index(s: []u16) -> (t: u32) { for i, x in s { t += x + i } }
    func spots(s: []Spot) -> (t: i32) { for p in s { t += p.room } }
    func empty() -> (t: u32) { for x in nothing { t += x } }
    func empty_index() -> (t: u32) { for i, x in nothing { t += i } }
  `

  test('a *[N]T walk is tested after each pass, for the pointer being at the end', () => {
    const walk = (bind: string, body: string, step: string[]) => [
      '(local.set $__for_ptr (i32.const 0))',
      '(local.set $__for_end (i32.add (local.get $__for_ptr) (i32.const 12)))',
      '(block $break',
      '(loop $next',
      bind,
      '(block $continue',
      body,
      ')',
      ...step,
      '(br_if $next (i32.ne (local.tee $__for_ptr (i32.add (local.get $__for_ptr) (i32.const 4))) (local.get $__for_end)))',
      ')',
      ')',
      '(local.get $t)',
    ]
    const bind = '(local.set $x (i32.load (local.get $__for_ptr)))'
    expect(shape(WALKS, 'array')).toEqual(walk(bind, '(local.set $t (i32.add (local.get $t) (local.get $x)))', []))
    expect(shape(WALKS, 'array_index')).toEqual([
      '(local.set $i (i32.const 0))',
      ...walk(bind, '(local.set $t (i32.add (local.get $t) (i32.add (local.get $x) (local.get $i))))', [
        '(local.set $i (i32.add (local.get $i) (i32.const 1)))',
      ]),
    ])
    // A *[0]T has no pass: the pointer is evaluated, and that is all, after
    // the index is set, as in any walk.
    expect(shape(WALKS, 'empty')).toEqual(['(drop (i32.const 0))', '(local.get $t)'])
    expect(shape(WALKS, 'empty_index')).toEqual(['(local.set $i (i32.const 0))', '(drop (i32.const 0))', '(local.get $t)'])
  })

  test('a slice walk counts the elements it has left', () => {
    const walk = (bind: string[], body: string, stride: number, step: string[]) => [
      '(local.get $s_ptr) (local.get $s_len)',
      '(local.set $__for_left)',
      '(local.set $__for_ptr)',
      '(block $break',
      '(loop $next',
      '(br_if $break (i32.eqz (local.get $__for_left)))',
      ...bind,
      '(block $continue',
      body,
      ')',
      `(local.set $__for_ptr (i32.add (local.get $__for_ptr) (i32.const ${stride})))`,
      '(local.set $__for_left (i32.sub (local.get $__for_left) (i32.const 1)))',
      ...step,
      '(br $next)',
      ')',
      ')',
      '(local.get $t)',
    ]
    const bind = ['(local.set $x (i32.load16_u (local.get $__for_ptr)))']
    expect(shape(WALKS, 'slice')).toEqual(walk(bind, '(local.set $t (i32.add (local.get $t) (local.get $x)))', 2, []))
    expect(shape(WALKS, 'slice_index')).toEqual([
      '(local.set $i (i32.const 0))',
      ...walk(bind, '(local.set $t (i32.add (local.get $t) (i32.add (local.get $x) (local.get $i))))', 2, [
        '(local.set $i (i32.add (local.get $i) (i32.const 1)))',
      ]),
    ])
    // A struct element is loaded whole, each part at its offset.
    expect(shape(WALKS, 'spots')).toEqual(walk([
      '(i32.load (local.get $__for_ptr)) (i32.load offset=4 (local.get $__for_ptr)) (i32.load offset=8 (local.get $__for_ptr))',
      '(local.set $p_room)',
      '(local.set $p_di)',
      '(local.set $p_c)',
    ], '(local.set $t (i32.add (local.get $t) (local.get $p_room)))', 12, []))
  })

  test('counts 0, 1, 3, past 2^31, and negative ones', async () => {
    const { passes, big, bigvar, negative, span } = await run(`
      export func passes(n: u32) -> (t: u32) {
        for i in n { t += 1 }
      }
      // A count past 2^31 runs, as a u32: its first four passes
      export func big() -> (t: u32) {
        for i in 3000000000 {
          t += 1
          break when t == 4
        }
      }
      export func bigvar(n: u32) -> (t: u32) {
        for i in n {
          t += 1
          break when t == 4
        }
      }
      export func negative() -> (t: u32) {
        for i in -3 { t += 1 }
      }
      export func span(lo: i32, hi: i32) -> (t: i32) {
        for k in hi - lo { t += lo + k as i32 }
      }
    `)
    expect([passes(0), passes(1), passes(3)]).toEqual([0, 1, 3])
    expect([big(), bigvar(3000000000), negative()]).toEqual([4, 4, 0])
    expect([span(2, 5), span(5, 2), span(-2, 2)]).toEqual([9, 0, -2])
  })

  test('continue, break and defer, in count loops, walks and nested loops', async () => {
    const { skip, stop, deferred, walkDigits, walkArray, nested, logged } = await run(`
      global log: u32 = 0
      data digits = [3:u8, 0, 4, 9, 5]
      func note(k: u32) { log = log * 10 + k }
      export func skip(n: u32) -> (t: u32) {
        for i in n {
          continue when i % 2 == 0
          t += i
        }
      }
      export func stop(n: u32) -> (t: u32) {
        for i in n {
          break when i == 3
          t += 1
        }
      }
      export func deferred(n: u32) -> u32 {
        log = 0
        for i in n {
          defer note(i + 1)
          continue when i == 0
          break when i == 2
          note(7)
        }
        return log
      }
      func walk(s: []u8) -> (t: u32) {
        for i, x in s {
          defer note(i)
          continue when x == 0
          break when x == 9
          t = t * 10 + x
        }
      }
      export func walkDigits() -> u32 {
        log = 0
        return walk(digits)
      }
      export func walkArray() -> (t: u32) {
        for i, x in digits {
          continue when x == 0
          break when x == 9
          t = t * 10 + x + i
        }
      }
      export func nested(n: u32) -> (t: u32) {
        for i in n {
          for j in 3 {
            continue when j == 1
            t += 1
          }
          break when i == 2
        }
      }
      export func logged() -> u32 => log
    `)
    expect([skip(6), skip(0), stop(10), stop(2)]).toEqual([9, 0, 3, 2])
    // Each pass runs its defer on its way out: by continue, at the end, by
    // break.
    expect([deferred(5), deferred(0)]).toEqual([1723, 0])
    expect(walkDigits()).toBe(34)
    expect(logged()).toBe(123)
    expect(walkArray()).toBe(36)
    expect([nested(5), nested(1)]).toEqual([6, 2])
  })

  // A walk never compares the pointer with an end address that wraps (#161):
  // it runs its passes from any start and traps at the first element past
  // memory, here one page.
  test('a walk that leaves memory traps at the first element past it', async () => {
    const m = await run(`
      export func count8(s: []u8) -> (n: u32) {
        for x in s { n += 1 }
      }
      export func count32(s: []u32) -> (n: u32) {
        for x in s { n += 1 }
      }
      export func arr(a: u32) -> (t: u32) {
        let p = a as *[4]u32
        for x in p { t += 1 }
      }
      export func huge(a: u32) -> (t: u32) {
        let p = a as *[1073741823]u32
        for x in p {
          t += 1
          break when t == 100000
        }
      }
    `)
    const end = 65536
    // A slice that ends at 2^32, and one whose len * 4 is past it.
    expect(() => m.count8(0xfffffff0 | 0, 32)).toThrow('Out of bounds')
    expect(() => m.count32(64, 0x40000001)).toThrow('Out of bounds')
    // A *[4]u32 whose end wraps, and one of 2^30 - 1 elements at 4096,
    // whose end address 4096 + 4 * (2^30 - 1) wraps to 4092, below it.
    expect(() => m.arr(0xfffffff8 | 0)).toThrow('Out of bounds')
    expect(() => m.huge(4096)).toThrow('Out of bounds')
    // Up to the end of memory, and one element past it.
    expect([m.count8(end - 6, 6), m.count32(end - 16, 4), m.arr(end - 16)]).toEqual([6, 4, 4])
    expect(() => m.count8(end - 6, 7)).toThrow('Out of bounds')
    expect(() => m.count32(end - 16, 5)).toThrow('Out of bounds')
    expect(() => m.arr(end - 12)).toThrow('Out of bounds')
  })
})

describe('structs in memory', () => {
  test('a struct is stored one field at a time, at its offset, through one address', () => {
    const body = bodyOf(`${SPOT}
      func store(list: [*]mut Spot, k: u32, a: i32) { list[k] = Spot(a, 1, 2) }
    `, 'store')
    expect(body).toEqual([
      '(i32.store (local.tee $__tmp_0 (i32.add (local.get $list) (i32.mul (local.get $k) (i32.const 12)))) (local.get $a))',
      '(i32.store offset=4 (local.get $__tmp_0) (i32.const 1))',
      '(i32.store offset=8 (local.get $__tmp_0) (i32.const 2))',
    ])
  })

  test('a struct is loaded one field at a time, from one address', () => {
    const body = bodyOf(`${SPOT}
      func load(list: [*]Spot, k: u32) -> i32 {
        let s = list[k]
        return s.room
      }
    `, 'load')
    expect(body.slice(0, 3)).toEqual([
      '(local.set $s_c (i32.load (local.tee $__tmp_0 (i32.add (local.get $list) (i32.mul (local.get $k) (i32.const 12))))))',
      '(local.set $s_di (i32.load offset=4 (local.get $__tmp_0)))',
      '(local.set $s_room (i32.load offset=8 (local.get $__tmp_0)))',
    ])
  })

  test('an address in a local needs no scratch local', () => {
    const wat = modWat(`${SPOT}
      func copy(p: *mut Spot, q: *Spot) { p.* = q.* }
    `)
    expect(wat).toContain('(local.get $p) (i32.load (local.get $q))\n    (local.get $p) (i32.load offset=4 (local.get $q))\n    (local.get $p) (i32.load offset=8 (local.get $q))')
    expect(wat).not.toContain('$__tmp')
  })

  test('fields narrower than a word load and store at their width', () => {
    const wat = modWat(`
      type Mixed = (a: u8, b: i16, c: u64, d: f32)
      func get(p: *Mixed) -> Mixed => p.*
      func put(p: *mut Mixed, m: Mixed) { p.* = m }
    `)
    expect(wat).toContain('(i32.load8_u (local.get $p)) (i32.load16_s offset=1 (local.get $p)) (i64.load offset=3 (local.get $p)) (f32.load offset=11 (local.get $p))')
    expect(wat).toContain('(i32.store8 (local.get $p) (local.get $m_a))')
    expect(wat).toContain('(i32.store16 offset=1 (local.get $p) (local.get $m_b))')
    expect(wat).toContain('(i64.store offset=3 (local.get $p) (local.get $m_c))')
    expect(wat).toContain('(f32.store offset=11 (local.get $p) (local.get $m_d))')
  })

  test('a field through a pointer is read and written at its offset', () => {
    const body = bodyOf(`${SPOT}
      func turn(p: *mut Spot) -> i32 {
        p.c = 5
        p.di += 2
        return p.room
      }
    `, 'turn')
    expect(body.slice(0, 3)).toEqual([
      '(i32.store (local.get $p) (i32.const 5))',
      '(i32.store offset=4 (local.get $p) (i32.add (i32.load offset=4 (local.get $p)) (i32.const 2)))',
      '(i32.load offset=8 (local.get $p)) (return)',
    ])
  })

  test('fields of fields add up to one offset', () => {
    const wat = modWat(`${SPOT}
      func put(opts: [*]mut Option, i: u32) { opts[i].lane.free = 1 }
      func len(opts: [*]Option, i: u32) -> u32 => opts[i].lane.cells.len
      func lane(p: *Option) -> Lane => p.lane
    `)
    expect(wat).toContain('(i32.store offset=12 (i32.add (local.get $opts) (i32.mul (local.get $i) (i32.const 16))) (i32.const 1))')
    expect(wat).toContain('(i32.load offset=8 (i32.add (local.get $opts) (i32.mul (local.get $i) (i32.const 16))))')
    expect(wat).toContain('(i32.load offset=4 (local.get $p)) (i32.load offset=8 (local.get $p)) (i32.load offset=12 (local.get $p))')
  })

  test("a call's result is stored from scratch locals", () => {
    const body = bodyOf(`${SPOT}
      func put(list: [*]mut Spot, lists: [*]mut []i32, k: u32) {
        list[k] = make(1)
        lists[k] = pair()
      }
    `, 'put')
    expect(body).toEqual([
      '(local.tee $__tmp_0 (i32.add (local.get $list) (i32.mul (local.get $k) (i32.const 12))))',
      '(call $make (i32.const 1))',
      '(local.set $__tmp_2)',
      '(local.set $__tmp_1)',
      '(i32.store)',
      '(i32.store offset=4 (local.get $__tmp_0) (local.get $__tmp_1))',
      '(i32.store offset=8 (local.get $__tmp_0) (local.get $__tmp_2))',
      '(i32.add (local.get $lists) (i32.mul (local.get $k) (i32.const 8)))',
      '(call $pair)',
      '(local.set $__tmp_3)',
      '(i32.store)',
      '(i32.store offset=4 (i32.add (local.get $lists) (i32.mul (local.get $k) (i32.const 8))) (local.get $__tmp_3))',
    ])
  })

  test('a value that reads memory is read whole before any of it is written', () => {
    const body = bodyOf(`
      func swap(p: *mut (i32, i32)) { p.* = (p.1, p.0) }
    `, 'swap')
    expect(body).toEqual([
      '(local.get $p) (i32.load offset=4 (local.get $p))',
      '(local.get $p) (i32.load (local.get $p))',
      '(i32.store offset=4)',
      '(i32.store)',
    ])
  })

  test('a copy reads every field before it stores any', () => {
    const body = bodyOf(`${SPOT}
      func copy(a: [*]mut Spot, i: u32, j: u32) { a[i] = a[j] }
    `, 'copy')
    expect(body).toEqual([
      '(local.tee $__tmp_1 (i32.add (local.get $a) (i32.mul (local.get $i) (i32.const 12)))) (i32.load (local.tee $__tmp_0 (i32.add (local.get $a) (i32.mul (local.get $j) (i32.const 12)))))',
      '(local.get $__tmp_1) (i32.load offset=4 (local.get $__tmp_0))',
      '(local.get $__tmp_1) (i32.load offset=8 (local.get $__tmp_0))',
      '(i32.store offset=8)',
      '(i32.store offset=4)',
      '(i32.store)',
    ])
  })

  test('the address is the one the target named before the value was computed', async () => {
    // A value that assigns on its way (an if with statements) can move the
    // pointer the target names: every part still goes where it pointed.
    const { whole, field, slice, index } = await run(`
      type Point = (x: i32, y: i32)
      type P3 = (x: i32, y: i32, z: i32)
      data cells: *mut [2]Point = mut [Point(0, 0), Point(0, 0)]
      data threes: *mut [2]P3 = mut [P3(0, 0, 0), P3(0, 0, 0)]
      data names: *mut [2][]u8 = mut ["", ""]
      data three: *[1]i32 = [3]
      export func whole(c: bool) -> i32 {
        let p: *mut Point = &cells[0]
        let q: *mut Point = &cells[1]
        p.* = if c {
          p = q
          Point(1, 2)
        } else { Point(3, 4) }
        return cells[0].x * 1000 + cells[0].y * 100 + cells[1].x * 10 + cells[1].y
      }
      export func field(c: bool) -> i32 {
        let p: *mut P3 = &threes[0]
        let q: *mut P3 = &threes[1]
        p.* = P3(if c {
          p = q
          1
        } else { 4 }, 2, three[0])
        return threes[0].x * 100 + threes[0].y * 10 + threes[0].z + threes[1].x + threes[1].y + threes[1].z
      }
      export func slice(c: bool) -> u32 {
        let p: *mut []u8 = &names[0]
        let q: *mut []u8 = &names[1]
        p.* = if c {
          p = q
          "abc"
        } else { "de" }
        return names[0].len * 10 + names[1].len
      }
      export func index(c: bool) -> u32 {
        let i: u32#2 = 0
        names[i] = if c {
          i = 1
          "abcd"
        } else { "de" }
        return names[0].len * 10 + names[1].len
      }
    `)
    expect([whole(1), field(1), slice(1), index(1)]).toEqual([1200, 123, 30, 40])
  })

  test('a later part that writes memory runs before any part is stored', async () => {
    // The value is computed whole first: what a part of it stores on its way
    // is overwritten by the assignment, not the other way round.
    const { struct, three, slice, array, fill } = await run(`
      type Point = (x: i32, y: i32)
      type P3 = (x: i32, y: i32, z: i32)
      data cells: *mut [1]Point = mut [Point(0, 0)]
      data threes: *mut [1]P3 = mut [P3(0, 0, 0)]
      data names: *mut [1][]u8 = mut [""]
      data pairs: *mut [1][2]i32 = mut [[0, 0]]
      data bytes: *[3]u8 = "abc"
      export func struct(c: bool) -> i32 {
        let p: *mut Point = &cells[0]
        p.* = Point(1, if c {
          p.x = 9
          2
        } else { 2 })
        return p.x * 10 + p.y
      }
      export func three(c: bool) -> i32 {
        let p: *mut P3 = &threes[0]
        p.* = P3(1, 2, if c {
          p.x = 8
          p.y = 9
          3
        } else { 3 })
        return p.x * 100 + p.y * 10 + p.z
      }
      export func slice(c: bool) -> u32 {
        let p: *mut []u8 = &names[0]
        p.* = (bytes as [*]u8, if c {
          p.* = "zzzzzzz"
          3
        } else { 3 })
        return p.len * 10 + (if p.ptr as u32 == bytes as u32 { 1 } else { 0 })
      }
      export func array(c: bool) -> i32 {
        let p: *mut [2]i32 = &pairs[0]
        p.* = [1, if c {
          p.*[0] = 9
          2
        } else { 2 }]
        return p.*[0] * 10 + p.*[1]
      }
      export func fill(c: bool) -> i32 {
        let p: *mut Point = &cells[0]
        p.* = Point(1, if c {
          cells[..] = Point(7, 7)
          2
        } else { 2 })
        return p.x * 10 + p.y
      }
    `)
    expect([struct(1), three(1), slice(1), array(1), fill(1)]).toEqual([12, 123, 31, 12, 12])
  })

  test('a copy over a place that overlaps its source arrives whole', async () => {
    const { spots, slices } = await run(`${SPOT}
      export func spots() -> i32 {
        let list = space as [*]mut Spot
        list[0] = Spot(1, 2, 3)
        list[1] = Spot(4, 5, 6)
        // q starts one field into list[0]: the copy must not read what it wrote.
        let q = ((space as u32) + 4) as *mut Spot
        q.* = list[0]
        return list[0].c + list[0].di * 10 + list[0].room * 100 + list[1].c * 1000 + list[1].di * 10000
      }
      export func slices() -> u32 {
        let w = ((space as u32) + 64) as [*]mut u32
        w[0] = 1
        w[1] = 2
        w[2] = 3
        let a = ((space as u32) + 64) as *mut []u8
        let b = ((space as u32) + 68) as *mut []u8
        b.* = a.*
        return w[0] + w[1] * 10 + w[2] * 100
      }
    `)
    expect(spots()).toBe(1 + 10 + 200 + 3000 + 50000)
    expect(slices()).toBe(1 + 10 + 200)
  })

  test('an address with effects is evaluated once', () => {
    const code = (stmt: string) => `${SPOT}
      func f(list: [*]mut Spot, lists: [*]mut []i32, xs: [*]mut u64, ws: [*]mut u128) {
        ${stmt}
      }
    `
    for (const stmt of [
      'list[next()] = Spot(1, 2, 3)',
      'list[next()] = make(1)',
      'let s = list[next()]',
      'list[next()].di += 1',
      'lists[next()] = pair()',
      'lists[next()] = lists[0]',
      'let s = lists[next()]',
      'let n = lists[next()].len',
      'xs[next()] += 1',
      'ws[next()] = ws[0]',
      'let w = ws[next()]',
    ]) {
      expect(`${stmt}: ${bodyOf(code(stmt), 'f').join('\n').match(/call \$next/g)?.length}`).toBe(`${stmt}: 1`)
    }
  })

  test('an address that reads memory is evaluated once, before its own stores', async () => {
    const code = `${SPOT}
      export func slot() -> u32 {
        let m = space as [*]mut []u8
        let w = space as [*]mut u32
        // m[0].ptr is 0, so the target is m[0]: storing its pointer must not
        // move where its length goes.
        m[(m[0].ptr as u32)] = ((space as [*]u8), 9:u32)
        return w[1]
      }
      export func limb() -> u64 {
        let ws = ((space as u32) + 64) as [*]mut u128
        let w = ((space as u32) + 64) as [*]mut u64
        let v: u128 = 3
        ws[(w[0] as u32)] = (v << 64) | v
        return w[0] + w[1] * 10
      }
    `
    const wat = modWat(code)
    expect(wat).toContain('(i32.store (local.tee $__tmp_0 (i32.add (local.get $m) (i32.mul (i32.load (i32.add (local.get $m) (i32.mul (i32.const 0) (i32.const 8)))) (i32.const 8)))) (i32.const 8))\n    (i32.store offset=4 (local.get $__tmp_0) (i32.const 9))')
    const { slot, limb } = await run(code)
    expect(slot()).toBe(9)
    expect(limb()).toBe(33n)
  })

  test('scalar, slice and wide accesses keep their form', () => {
    const wat = modWat(`${SPOT}
      func f(xs: [*]mut i32, lists: [*]mut []i32, ws: [*]mut u128, i: u32, s: []i32, w: u128) -> u32 {
        xs[i] = 5
        xs[i] += 1
        lists[i] = s
        let t = lists[i]
        ws[i] = w
        ws[i + 1] = ws[i]
        return lists[i].len + t.len
      }
    `)
    const lists = '(i32.add (local.get $lists) (i32.mul (local.get $i) (i32.const 8)))'
    const xs = '(i32.add (local.get $xs) (i32.mul (local.get $i) (i32.const 4)))'
    const ws = '(i32.add (local.get $ws) (i32.mul (local.get $i) (i32.const 16)))'
    const after = '(i32.add (local.get $ws) (i32.mul (i32.add (local.get $i) (i32.const 1)) (i32.const 16)))'
    expect(wat).toContain(`(i32.store ${xs} (i32.const 5))`)
    expect(wat).toContain(`(i32.store ${xs} (i32.add (i32.load ${xs}) (i32.const 1)))`)
    expect(wat).toContain(`(i32.store ${lists} (local.get $s_ptr))\n    (i32.store offset=4 ${lists} (local.get $s_len))`)
    expect(wat).toContain(`(local.set $t_ptr (i32.load ${lists}))\n    (local.set $t_len (i32.load offset=4 ${lists}))`)
    expect(wat).toContain(`(i32.add (i32.load offset=4 ${lists}) (local.get $t_len))`)
    // A wide integer is one scalar: limb by limb, in order, also for a copy.
    expect(wat).toContain(`(i64.store offset=0 ${ws} (local.get $w_0))\n    (i64.store offset=8 ${ws} (local.get $w_1))`)
    expect(wat).toContain(`(i64.store offset=0 ${after} (i64.load offset=0 ${ws}))\n    (i64.store offset=8 ${after} (i64.load offset=8 ${ws}))`)
    expect(wat).not.toContain('$__tmp')
  })

  test('a slice copied from memory is read whole before it is stored', () => {
    const body = bodyOf(`${SPOT}
      func f(lists: [*]mut []i32, i: u32) { lists[i + 1] = lists[i] }
    `, 'f')
    const lists = '(i32.add (local.get $lists) (i32.mul (local.get $i) (i32.const 8)))'
    const after = '(i32.add (local.get $lists) (i32.mul (i32.add (local.get $i) (i32.const 1)) (i32.const 8)))'
    expect(body).toEqual([
      `${after} (i32.load ${lists})`,
      `${after} (i32.load offset=4 ${lists})`,
      '(i32.store offset=4)',
      '(i32.store)',
    ])
  })

  test('an element loop loads each struct into its binding', () => {
    const body = bodyOf(`${SPOT}
      func total(list: []Spot) -> i32 {
        let t = 0
        for s in list { t += s.room }
        return t
      }
    `, 'total').join('\n')
    expect(body).toMatch(/\(i32\.load \(local\.get \$__for_ptr_\d+\)\) \(i32\.load offset=4 \(local\.get \$__for_ptr_\d+\)\) \(i32\.load offset=8 \(local\.get \$__for_ptr_\d+\)\)\n\(local\.set \$s_room\)\n\(local\.set \$s_di\)\n\(local\.set \$s_c\)/)
    expect(body).toMatch(/\(local\.set \$__for_ptr_\d+ \(i32\.add \(local\.get \$__for_ptr_\d+\) \(i32\.const 12\)\)\)/)
  })

  test('an element that is a pointer is loaded', () => {
    const wat = modWat(`${SPOT}
      func room(ps: [*]*Spot, i: u32) -> i32 => ps[i].room
    `)
    expect(wat).toContain('(i32.load offset=8 (i32.load (i32.add (local.get $ps) (i32.mul (local.get $i) (i32.const 4)))))')
  })

  test('whole structs, fields and loops run', async () => {
    const { total, turned, nested, once } = await run(`${SPOT}
      func sum(s: Spot) -> i32 => s.c + s.di * 10 + s.room * 100
      func turn(p: *mut Spot) {
        p.c = 5
        p.di += 2
      }
      export func total() -> i32 {
        let list = space as [*]mut Spot
        list[0] = Spot(1, 2, 3)
        list[1] = make(4)
        list[2] = list[0]
        list[2] = Spot(list[2].room, list[2].c, list[2].di)
        let all: []Spot = (list, 3:u32)
        let t = 0
        for s in all { t += sum(s) }
        return t + sum(list[1])
      }
      export func turned() -> i32 {
        let list = space as [*]mut Spot
        list[1] = Spot(1, 40, 3)
        turn(((space as u32) + sizeof(Spot)) as *mut Spot)
        let s = list[1]
        return sum(s)
      }
      export func nested() -> i32 {
        let w = ((space as u32) + 128) as [*]mut i32
        w[0] = 3
        w[1] = 4
        let opts = ((space as u32) + 64) as [*]mut Option
        opts[1] = Option(7, Lane(w[0..2], 9))
        opts[1].lane.free += 1
        opts[2].lane = opts[1].lane
        opts[2].lane.cells = pair()
        let t = opts[1].d + opts[2].lane.free + (opts[2].lane.cells.len as i32)
        for x in opts[1].lane.cells { t += x }
        return t
      }
      export func once() -> u32 {
        let list = space as [*]mut Spot
        list[next()] = Spot(1, 2, 3)
        let s = list[next() - 1]
        list[next() - 2].c += (s.room as i32)
        return calls * 10 + (list[1].c as u32)
      }
    `)
    expect(total()).toBe(321 + 654 + 213 + 654)
    expect(turned()).toBe(5 + 420 + 300)
    expect(nested()).toBe(7 + 10 + 2 + 3 + 4)
    expect(once()).toBe(34)
  })

  test('an element is destructured into existing variables', async () => {
    const { f } = await run(`${SPOT}
      export func f() -> i32 {
        let list = space as [*]mut Spot
        list[1] = Spot(1, 2, 3)
        let (c, di, room) = list[1]
        list[2] = Spot(4, 5, 6)
        (c, di, room) = list[2]
        let p = ((space as u32) + 12) as *Spot
        (room:, c:) = p.*
        return c + di * 10 + room * 100
      }
    `)
    expect(f()).toBe(351)
  })

  test("a wide array literal's slots are not taken for values", async () => {
    // The literal stores its runtime element through a helper call and then
    // gives its address: with the slice after it, as many parts as T has values.
    const { f } = await run(`${SPOT}
      type T = (p: *[1]u128, s: []i32)
      func wide() -> u128 => 5
      export func f() -> u32 {
        let t: T = T(&[wide()], pair())
        let ts = ((space as u32) + 64) as [*]mut T
        ts[1] = T(&[wide()], pair())
        return t.s.len + (t.p[0] as u32) * 10 + ts[1].s.len * 100 + (ts[1].p[0] as u32) * 1000
      }
    `)
    expect(f()).toBe(5252)
  })

  test('a bounds-checked struct element is one value, however many parts it has', async () => {
    // The ?? form sets scratch locals before its `if`; with six fields it has
    // as many top-level parts as the struct has values.
    const { get } = await run(`
      data space = mut [0:u8; 256]
      type Six = (a: i32, b: i32, c: i32, d: i32, e: i32, f: i32)
      export func get(i: u32) -> i32 {
        let xs = space as *mut [2]Six
        xs[1] = Six(1, 2, 3, 4, 5, 6)
        let s: []Six = xs
        let q = s[i] ?? Six(9, 9, 9, 9, 9, 9)
        xs[0] = s[i] ?? Six(7, 7, 7, 7, 7, 7)
        return q.a + q.f + xs[0].e
      }
    `)
    expect(get(1)).toBe(12)
    expect(get(7)).toBe(25)
  })
})

describe('struct values in registers and on the stack', () => {
  const RECT = `
    type Point = (x: i32, y: i32)
    type Rect = (origin: Point, size: Point)
    func rect() -> Rect => Rect(Point(1, 2), Point(3, 4))
  `

  test("a field of a call's result drops the other values", () => {
    const wat = modWat(`${RECT}
      func first() -> i32 => rect().origin.x
      func third() -> i32 => rect().size.x
      func size() -> Point => rect().size
    `)
    expect(wat).toContain('(block (result i32) (call $rect) (drop) (drop) (drop))')
    expect(wat).toContain('(block (result i32) (call $rect) (drop) (local.set $__tmp_0) (drop) (drop) (local.get $__tmp_0))')
    expect(wat).toContain('(block (result i32 i32) (call $rect) (local.set $__tmp_1) (local.set $__tmp_0) (drop) (drop) (local.get $__tmp_0) (local.get $__tmp_1))')
  })

  test('a field of a struct written out in place is just that part', () => {
    const wat = modWat(`${RECT}
      func f(a: i32, b: i32) -> i32 => Rect(Point(a, b), Point(b, a)).size.x
    `)
    expect(bodyOf(`${RECT}
      func f(a: i32, b: i32) -> i32 => Rect(Point(a, b), Point(b, a)).size.x
    `, 'f')).toEqual(['(local.get $b)'])
    expect(wat).not.toContain('$__tmp')
  })

  test('a part that is left out still runs if it could trap', async () => {
    const code = `${RECT}
      type Wide = (a: i64, b: i32)
      data space = mut [0:u8; 16]
      export func div(n: i32) -> i32 => Point(7, 1 / n).x
      export func rem(n: i32) -> i32 => (5 % n, 7).1
      export func wide(n: i32) -> i32 => Wide(1:i64 / (n as i64), 7).b
      export func convert(x: f64) -> i32 => Point(7, x as i32).x
      export func load(p: *i32) -> i32 => Rect(Point(7, 8), Point(p.*, 9)).origin.x
      export func bound(n: i32) -> i32 {
        let x = (7, 1 / n).0
        return x
      }
      export func ptr(n: u32) -> u32 => ((space as [*]u8, 1 / n):[]u8).ptr as u32 - space as u32
      export func len(n: u32) -> u32 => (((1 / n) as [*]u8, 3):[]u8).len
      export func index(n: u32) -> u32 => (((space as [*]u8, 1 / n):[]u8)[0] ?? 0) as u32
      export func address(n: u32) -> u32 {
        if let p = &((space as [*]u8, 1 / n):[]u8)[0] { return p.* as u32 }
        return 9
      }
    `
    const m = await run(code)
    expect([m.div(1), m.rem(1), m.wide(1), m.convert(1.5), m.load(8), m.bound(1)]).toEqual([7, 7, 7, 7, 7, 7])
    expect([m.ptr(1), m.len(1), m.index(1), m.address(1)]).toEqual([0, 3, 0, 0])
    // Division by zero, a float no i32 holds, a load from outside memory.
    for (const name of ['div', 'rem', 'wide', 'bound', 'ptr', 'len', 'index', 'address']) expect(() => m[name](0)).toThrow()
    expect(() => m.convert(1e30)).toThrow()
    expect(() => m.load(-4)).toThrow()
    // A part that can't trap and has no effects is still just left out.
    expect(bodyOf(`${RECT}
      func f(a: i32, b: i64) -> i32 => Rect(Point(a, a + 1), Point(a * 2, (b >> 1) as i32)).origin.x
    `, 'f')).toEqual(['(local.get $a)'])
  })

  test('a slice on the stack keeps its own form', () => {
    const wat = modWat(`
      data space = mut [0:u8; 16]
      func pair() -> []i32 => ((space as [*]i32), 2:u32)
      func len() -> u32 => pair().len
      func second() -> i32 => pair().ptr[1]
    `)
    expect(wat).toMatch(/\(block \(result i32\) \(call \$pair\) \(local\.set \$__len_\d+\) \(drop\) \(local\.get \$__len_\d+\)\)/)
    expect(wat).toContain('(i32.load (i32.add (block (result i32) (call $pair) (drop)) (i32.mul (i32.const 1) (i32.const 4))))')
  })

  test('a field of a field is assigned in its own register', () => {
    const body = bodyOf(`${RECT}
      func f(r: Rect) -> i32 {
        r.origin.x = 7
        r.origin.y += 1
        r.size = Point(8, 9)
        return r.origin.x
      }
    `, 'f')
    expect(body.slice(0, 4)).toEqual([
      '(local.set $r_origin_x (i32.const 7))',
      '(local.set $r_origin_y (i32.add (local.get $r_origin_y) (i32.const 1)))',
      '(local.set $r_size_x (i32.const 8))',
      '(local.set $r_size_y (i32.const 9))',
    ])
  })

  test('a struct rebuilt from its own fields is read before it is set', () => {
    const body = bodyOf(`${RECT}
      func f(p: Point, q: Point) -> Point {
        p = Point(p.y, p.x)
        q = Point(q.x, p.y)
        return p
      }
    `, 'f')
    expect(body.slice(0, 5)).toEqual([
      '(local.get $p_y) (local.get $p_x)',
      '(local.set $p_y)',
      '(local.set $p_x)',
      // Nothing q reads is set before it is read: part by part, as before.
      '(local.set $q_x (local.get $q_x))',
      '(local.set $q_y (local.get $p_y))',
    ])
  })

  test('fields of values on the stack run', async () => {
    const { f } = await run(`${RECT}
      type Lists = (tight: []i32, chain: []i32)
      data space = mut [0:u8; 16]
      func lists() -> Lists {
        let w = space as [*]mut i32
        w[1] = 42
        return Lists((w, 1:u32), (w, 2:u32))
      }
      export func f() -> i32 {
        let r = rect()
        r.origin = Point(r.origin.y, r.origin.x)
        r.size.y += 10
        return (lists().chain.len as i32) + lists().chain.ptr[1] + rect().size.x * 100 + r.origin.x * 1000 + r.size.y * 10000
      }
    `)
    expect(f()).toBe(2 + 42 + 300 + 2000 + 140000)
  })
})

describe('what the editor is told adds no memory', () => {
  // The checker records the type of each name a for, an if let or a named
  // part of a pattern binds, at the name. A pointer bound only that way is no
  // reason for the module to have a memory: the value it is taken from never
  // was one.
  test('a pointer taken out of a struct by a named part of a pattern', () => {
    const wat = modWat(`func f(t: (a: *u8, b: u32)) -> u32 {
  let (a:, b:) = t
  return b
}`)
    expect(wat).not.toContain('memory')
  })
})

describe('code that reaches memory has a memory', () => {
  // The types the checker recorded have no pointer here: the load is the
  // module's only reason for a memory (#289, #67).
  test('a load through a pointer an if let pattern binds', async () => {
    const { shade } = await run(`enum Color { Red, Darker(c: *u8) }
export func shade(x: Color) -> u8 => if let Darker(c: inner) = x { inner.* } else { 0 }`)
    expect(shade(0, 0)).toBe(0)
  })

  test('a load through a pointer cast from an integer', async () => {
    const { z } = await run('export func z(p: u32) -> u32 => (p as *u32).*')
    expect(z(0)).toBe(0)
  })
})

describe('bools in memory', () => {
  const FLAGS = `
    data space = mut [0:u8; 16]
    type Cell = (open: bool, seen: bool, id: u16)
  `

  test('a bool is loaded and stored as the one byte it takes', () => {
    const wat = modWat(`${FLAGS}
      func get(flags: [*]bool, i: u32) -> bool => flags[i]
      func put(flags: [*]mut bool, i: u32) { flags[i] = true }
      func cell(p: *Cell) -> Cell => p.*
      func mark(p: *mut Cell) { p.seen = true }
    `)
    expect(wat).toContain('(i32.load8_u (i32.add (local.get $flags) (local.get $i)))')
    expect(wat).toContain('(i32.store8 (i32.add (local.get $flags) (local.get $i)) (i32.const 1))')
    expect(wat).toContain('(i32.load8_u (local.get $p)) (i32.load8_u offset=1 (local.get $p)) (i32.load16_u offset=2 (local.get $p))')
    expect(wat).toContain('(i32.store8 offset=1 (local.get $p) (i32.const 1))')
  })

  test('neighbouring bools keep their values', async () => {
    const { f } = await run(`${FLAGS}
      export func f() -> i32 {
        let flags = space as [*]mut bool
        flags[1] = true
        flags[2] = true
        flags[0] = true
        flags[1] = false
        let cells = ((space as u32) + 8) as [*]mut Cell
        cells[0] = Cell(false, true, 513)
        cells[0].open = true
        cells[0].seen = false
        let r = 0
        if flags[0] { r += 1 }
        if flags[1] { r += 10 }
        if flags[2] { r += 100 }
        if cells[0].open { r += 1000 }
        if cells[0].seen { r += 10000 }
        return r + (cells[0].id as i32) * 100000
      }
    `)
    expect(f()).toBe(51301101)
  })
})

// === Globals of Several Values ===

describe('globals of several wasm values', () => {
  const GLOBALS = `
    type Spot = (c: i32, di: i32, room: i32)
    type Lane = (cells: []i32, free: i32)
    global order: []i32 = (0 as [*]i32, 0)
    global here: Spot = Spot(1, 2, 3)
    global lane: Lane = Lane((0 as [*]i32, 0), 0)
    global wide: u128 = 5
    global count: u32 = 7
  `

  test('each value is its own wasm global, with its part of the initializer', () => {
    const wat = modWat(GLOBALS)
    expect(wat).toContain('(global $order_ptr (mut i32) (i32.const 0))\n  (global $order_len (mut i32) (i32.const 0))')
    expect(wat).toContain('(global $here_c (mut i32) (i32.const 1))\n  (global $here_di (mut i32) (i32.const 2))\n  (global $here_room (mut i32) (i32.const 3))')
    expect(wat).toContain('(global $lane_cells_ptr (mut i32) (i32.const 0))\n  (global $lane_cells_len (mut i32) (i32.const 0))\n  (global $lane_free (mut i32) (i32.const 0))')
    expect(wat).toContain('(global $wide_0 (mut i64) (i64.const 5))\n  (global $wide_1 (mut i64) (i64.const 0))')
    // A global of one value is declared as before.
    expect(wat).toContain('(global $count (mut i32) (i32.const 7))')
  })

  test('each part starts as one constant, whatever expression gives it', () => {
    const wat = modWat(`
      type Size = (w: u8, h: f64)
      def page = 64 * 1024
      data table = [1:u8, 2, 3]
      global size: Size = Size(200 + 55, 5:i32)
      global span: (i64, f32) = (4 * page, 1 / 4.0)
      global view: []u8 = (table, 1 + 2)
      global row: [2]i32 = [~0 << 4, page]
      global big: u128 = 1 << 100
    `)
    expect(wat).toContain('(global $size_w (mut i32) (i32.const 255))\n  (global $size_h (mut f64) (f64.const 5))')
    expect(wat).toContain('(global $span_0 (mut i64) (i64.const 262144))\n  (global $span_1 (mut f32) (f32.const 0.25))')
    expect(wat).toMatch(/\(global \$view_ptr \(mut i32\) \(i32\.const \d+\)\)\n {2}\(global \$view_len \(mut i32\) \(i32\.const 3\)\)/)
    expect(wat).toContain('(global $row_0 (mut i32) (i32.const -16))\n  (global $row_1 (mut i32) (i32.const 65536))')
    expect(wat).toContain('(global $big_0 (mut i64) (i64.const 0))\n  (global $big_1 (mut i64) (i64.const 68719476736))')
  })

  test('a cast in a part is a constant: the value the cast gives', () => {
    const wat = modWat(`
      type Size = (w: u8, h: f64)
      def page = 64 * 1024
      data table = mut [1:i32, 2, 3, 4]
      global words: []i32 = (table as [*]i32, 4:u32)
      global bytes: []mut u8 = (table as [*]mut u8, sizeof(i32) as u32)
      global size: Size = Size(300 as u8, page as f64)
      global row: [2]i64 = [-1 as i64, (-1 as u32) as i64]
      global big: u128 = -1 as u128
    `)
    expect(wat).toMatch(/\(global \$words_ptr \(mut i32\) \(i32\.const 8\)\)\n {2}\(global \$words_len \(mut i32\) \(i32\.const 4\)\)/)
    expect(wat).toMatch(/\(global \$bytes_ptr \(mut i32\) \(i32\.const 8\)\)\n {2}\(global \$bytes_len \(mut i32\) \(i32\.const 4\)\)/)
    expect(wat).toContain('(global $size_w (mut i32) (i32.const 44))\n  (global $size_h (mut f64) (f64.const 65536))')
    expect(wat).toContain('(global $row_0 (mut i64) (i64.const -1))\n  (global $row_1 (mut i64) (i64.const 4294967295))')
    expect(wat).toContain('(global $big_0 (mut i64) (i64.const -1))\n  (global $big_1 (mut i64) (i64.const -1))')
  })

  test('a cast of a value that is not constant cannot start a part', () => {
    const errors = (source: string) => {
      const parsed = parse(source)
      return parsed.module ? typecheck(parsed.module as AST.Module).errors.map(e => e.message) : ['parse error']
    }
    const message = 'global initializer must be a compile-time constant'
    expect(errors(`func one() -> i32 => 1\nglobal size: (u8, f64) = (one() as u8, 1.0)`)).toEqual([message])
    // An address cut down isn't known until data is laid out.
    expect(errors(`data table = [1:i32, 2]\nglobal words: []i32 = ((table as u8) as [*]i32, 2)`)).toEqual([message])
  })

  test('a slice global starts as a string or a data array', () => {
    const wat = modWat(`
      data buf = mut [0:u8; 16]
      global message: []u8 = "hello"
      global room: []mut u8 = buf
    `)
    expect(wat).toMatch(/\(global \$message_ptr \(mut i32\) \(i32\.const \d+\)\)\n {2}\(global \$message_len \(mut i32\) \(i32\.const 5\)\)/)
    expect(wat).toMatch(/\(global \$room_ptr \(mut i32\) \(i32\.const \d+\)\)\n {2}\(global \$room_len \(mut i32\) \(i32\.const 16\)\)/)
  })

  test('reads, writes and fields use the parts', () => {
    const body = (stmts: string) => bodyOf(`${GLOBALS}
      func f(s: []i32, p: Spot) -> i32 {
        ${stmts}
        return 0
      }
    `, 'f').slice(0, -2)
    expect(body('order = s')).toEqual(['(global.set $order_ptr (local.get $s_ptr))', '(global.set $order_len (local.get $s_len))'])
    expect(body('let t = order')).toEqual(['(local.set $t_ptr (global.get $order_ptr))', '(local.set $t_len (global.get $order_len))'])
    expect(body('let n = order.len')).toEqual(['(local.set $n (global.get $order_len))'])
    expect(body('here.di += 1')).toEqual(['(global.set $here_di (i32.add (global.get $here_di) (i32.const 1)))'])
    expect(body('lane.cells = s')).toEqual(['(global.set $lane_cells_ptr (local.get $s_ptr))', '(global.set $lane_cells_len (local.get $s_len))'])
    expect(body('let n = lane.cells.len')).toEqual(['(local.set $n (global.get $lane_cells_len))'])
    expect(body('count += 1')).toEqual(['(global.set $count (i32.add (global.get $count) (i32.const 1)))'])
    // A struct rebuilt from its own fields is read before any part is set.
    expect(body('here = Spot(here.room, here.c, here.di)')).toEqual([
      '(global.get $here_room) (global.get $here_c) (global.get $here_di)',
      '(global.set $here_room)',
      '(global.set $here_di)',
      '(global.set $here_c)',
    ])
  })

  test('exports and host imports name each part', () => {
    const wat = modWat(`
      import "env" "limit" global limit: (lo: i32, hi: i32)
      import "env" "base" global base: u32
      export global seen: []i32 = (0 as [*]i32, 0)
      export "n" global count: u32 = 0
      func f() -> i32 => limit.hi
    `)
    expect(wat).toContain('(import "env" "limit_lo" (global $limit_lo i32))\n  (import "env" "limit_hi" (global $limit_hi i32))')
    expect(wat).toContain('(import "env" "base" (global $base i32))')
    expect(wat).toContain('(export "seen_ptr" (global $seen_ptr))\n  (export "seen_len" (global $seen_len))')
    expect(wat).toContain('(export "n" (global $count))')
    expect(wat).toContain('(global.get $limit_hi)')
  })

  test('slice and struct globals run', async () => {
    const { f } = await run(`${GLOBALS}
      data buf = mut [0:u8; 64]
      func words() -> []i32 => ((buf as [*]i32), 3:u32)
      export func f() -> i32 {
        order = words()
        order.len -= 1
        let w = buf as [*]mut i32
        w[1] = 40
        lane = Lane(order, 2)
        lane.free += 1
        here = Spot(here.room, here.c, here.di)
        wide += 1
        let t = (order.len as i32) + lane.free + here.c * 10 + here.di * 100 + (wide as i32) * 1000
        for x in lane.cells { t += x }
        return t
      }
    `)
    expect(f()).toBe(2 + 3 + 30 + 100 + 6000 + 40)
  })

  test('globals of constant expressions run', async () => {
    const { f } = await run(`
      type In = (x: i32, y: f32)
      type Out = (tag: u8, pos: In, w: i64, big: u128)
      global o: Out = Out(w: 1 << 33, tag: 1 + 1, pos: In(y: 1, x: 2 * 3), big: 1 << 100)
      global row: [3]f64 = [1 + 1, 5:i32, 0.5]
      export func f() -> f64 => (o.tag as f64) * 100.0 + (o.pos.x as f64) * 10.0 + o.pos.y + (o.w as f64) + (((o.big >> 98) as u64) as f64) + row[0] + row[1] + row[2]
    `)
    expect(f()).toBe(200 + 60 + 1 + 2 ** 33 + 4 + 7.5)
  })
})

describe('arrays of arrays', () => {
  // The data packer lays *[N][M]T, [][M]T and [*][M]T out as rows one after
  // another; every read and write is in place, at the row's offset.
  const NESTED = `
    data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
    data rows: [][2]i32 = [[7, 1], [3, 4], [5, 6]]
    data many: [*][2]i32 = [[10, 11], [12, 13]]
    data cube: *[2][2][2]i32 = [[[1, 2], [3, 4]], [[5, 6], [7, 8]]]
  `
  const cells = (f: (i: number, j: number) => unknown, n: number, m: number) =>
    Array.from({ length: n }, (_, i) => Array.from({ length: m }, (_, j) => f(i, j))).flat()

  test('a cell is read in place, with constant or run-time indexes', async () => {
    const { at, k00, k12, deep, slice, many2 } = await run(`${NESTED}
      export func at(i: u32#2, j: u32#3) -> i32 => grid[i][j]
      export func k00() -> i32 => grid[0][0]
      export func k12() -> i32 => grid[1][2]
      export func deep(i: u32#2, j: u32#2, k: u32#2) -> i32 => cube[i][j][k]
      export func slice(i: u32, j: u32#2) -> i32 => if let r = &rows[i] { r[j] } else { -1 }
      export func many2(i: u32, j: u32#2) -> i32 => many[i][j]
    `)
    expect(cells(at, 2, 3)).toEqual([7, 1, 2, 3, 4, 5])
    expect([k00(), k12()]).toEqual([7, 5])
    expect(cells((i, j) => [deep(i, j, 0), deep(i, j, 1)], 2, 2).flat()).toEqual([1, 2, 3, 4, 5, 6, 7, 8])
    expect([slice(0, 0), slice(0, 1), slice(1, 0), slice(2, 1), slice(3, 0)]).toEqual([7, 1, 3, 6, -1])
    expect([many2(0, 1), many2(1, 0)]).toEqual([11, 12])
  })

  test('the rows lie one after another, and a row index is checked against N or the slice length', async () => {
    const { row, slice, gap } = await run(`${NESTED}
      export func row(i: u32) -> i32 => if let r = &grid[i] { r[0] * 10 + r[2] } else { -1 }
      export func slice(i: u32) -> i32 => (rows[i] ?? [0, 8])[1]
      export func gap() -> u32 => ((&grid[1]) as u32) - (grid as u32)
    `)
    expect([row(0), row(1), row(2), row(-1)]).toEqual([72, 35, -1, -1])
    expect([slice(0), slice(2), slice(3)]).toEqual([1, 6, 8])
    expect(gap()).toBe(12)
    expect(modWat(`${NESTED}\nexport func f(i: u32#2) -> u32 => (&grid[i]) as u32`)).toMatch(/\(i32\.mul \(local\.get \$i\) \(i32\.const 12\)\)/)
  })

  test('writes go in place, and a row is copied in', async () => {
    const { write, row, table } = await run(`
      data board = mut [[0:i32; 3]; 2]
      data spare = mut [40:i32, 41, 42]
      data t = mut [spare, mut [0:i32; 3]]
      export func write(i: u32#2, j: u32#3, v: i32) -> i32 {
        board[i][j] = v
        board[i][j] += 1
        return board[i][j]
      }
      export func row() -> i32 {
        board[1] = spare.*
        board[1][0] = 50
        return spare[0] * 100 + board[1][0]
      }
      export func table() -> i32 {
        t[1] = spare
        t[1][0] = 7
        return spare[0]
      }
    `)
    expect([write(1, 2, 8), write(0, 0, 3), write(1, 0, 0)]).toEqual([9, 4, 1])
    expect(row()).toBe(4050)
    expect(table()).toBe(7)
  })

  test('len, sizeof, loops, lets, arguments and ranges', async () => {
    const { lens, loops, pass, addr, range, copy } = await run(`${NESTED}
      data board = mut [[0:i32; 3]; 2]
      data rowsOf = mut [[7:i32, 1, 2], [3, 4, 5]]
      func sum(r: *[3]i32) -> i32 => r[0] + r[1] + r[2]
      func total(s: []i32) -> i32 {
        let t = 0
        for x in s { t += x }
        return t
      }
      export func lens() -> u32 => grid.len * 10000 + sizeof(*[3]i32) * 1000 + grid[0].len * 100 + sizeof(*[2][3]i32) * 10 + sizeof([2][3]i32) / 6
      export func loops() -> i32 {
        let t = 0
        for k, r in grid { t += r[2] * (k as i32 + 1) }
        for s in rows { t += s[0] * 100 }
        return t
      }
      export func pass(i: u32#2) -> i32 {
        let r = grid[i]
        return (r[0] + r[1] + r[2]) * 100 + total(&grid[i]) + sum(&grid[i]) * 0
      }
      export func addr(i: u32#2) -> i32 {
        let p = &grid[i]
        return p.*[1]
      }
      export func range() -> i32 {
        let s = grid[1..]
        return (s.len as i32) * 100 + s.ptr[0][2]
      }
      export func copy() -> i32 {
        board[0..2] = rowsOf[0..2]
        return board[1][2] * 10 + board[0][0]
      }
    `)
    expect(lens()).toBe(24344)
    expect(loops()).toBe(2 + 10 + 1500)
    expect([pass(0), pass(1)]).toEqual([1010, 1212])
    expect([addr(0), addr(1)]).toEqual([1, 4])
    expect(range()).toBe(105)
    expect(copy()).toBe(57)
  })
})

describe('filling a range', () => {
  test('a fill of zeros, or of the none of an optional slice, is one memory.fill, whatever the element is held in', async () => {
    const code = `
      type Pt = (x: i32, y: i32)
      data pts: *mut [3]Pt = mut [(x: 1, y: 1); 3]
      data wide = mut [1:u128; 4]
      data names: *mut [2]?[]u8 = mut ["a", "b"]
      export func zero() -> i32 {
        pts[0..3] = Pt(0, 0)
        wide[1..4] = 0
        names[0..2] = none
        let gone = if names[1] == none { 1 } else { 0 }
        return pts[2].y + (wide[0] as i32) * 10 + (wide[3] as i32) * 100 + gone * 1000
      }
    `
    const wat = modWat(code)
    expect(wat.match(/memory\.fill/g)?.length).toBe(3)
    expect(wat).not.toContain('loop')
    expect((await run(code)).zero()).toBe(1010)
  })

  test('a value that is an element fills, though it is an array of elements too', async () => {
    // A Node points to two Nodes: other is an element of cells and an array
    // of them. It is an element, so every element of the range is other.
    const code = `
      type Node = *[2]Node
      data cells: *mut [2]Node = mut [0 as Node; 2]
      data other: *mut [2]Node = mut [0 as Node; 2]
      export func fill() -> i32 {
        cells[0..2] = other
        return if cells[0] == other && cells[1] == other { 1 } else { 0 }
      }
    `
    expect(modWat(code)).not.toContain('memory.copy')
    expect((await run(code)).fill()).toBe(1)
  })
})

describe('indexes not known to be in range', () => {
  test('an element at an unproven index is checked by if let, which runs its else out of range', async () => {
    const code = `
      data names: [][]u8 = ["Alice", "Bob", "Charlie"]
      data numbers: *[2]i32 = [7, 8]
      data cells: *mut [2]*i32 = mut [0 as *i32, 0 as *i32]
      export func setup() {
        cells[0] = numbers.ptr as *i32
        cells[1] = (numbers.ptr + 1) as *i32
      }
      export func len(i: u32) -> u32 {
        if let s = names[i] { return s.len }
        return 99
      }
      export func cell(i: u32) -> i32 => if let q = cells[i] { q.* } else { -1 }
    `
    const { setup, len, cell } = await run(code)
    setup()
    expect([len(0), len(2), len(3), len(-1), len(1000000)]).toEqual([5, 7, 99, 99, 99])
    expect([cell(0), cell(1), cell(2), cell(-1)]).toEqual([7, 8, -1, -1])
  })

  test('an index whose range may pass N is checked at run time', async () => {
    const { cell, byte } = await run(`
      data numbers: *[2]i32 = [7, 8]
      data cells: *mut [2]*i32 = mut [0 as *i32, 0 as *i32]
      data bytes: *[2]u8 = [5, 6]
      export func cell(j: u32#3) -> i32 {
        cells[0] = numbers.ptr as *i32
        cells[1] = (numbers.ptr + 1) as *i32
        return if let q = cells[j] { q.* } else { -1 }
      }
      export func byte(j: u32#3) -> u32 => (bytes[j] ?? 9) as u32 * 10 + (if let b = bytes[j] { b as u32 } else { 9 })
    `)
    expect([cell(0), cell(1), cell(2)]).toEqual([7, 8, -1])
    expect([byte(0), byte(1), byte(2)]).toEqual([55, 66, 99])
  })

  test('if let and ?? on an element that is an optional itself check the element too', async () => {
    const { setup, bound, fallback } = await run(`
      data one: *[1]i32 = [7]
      data ps: *mut [2]?*i32 = mut [none, none]
      export func setup() { ps[0] = one.ptr as *i32 }
      export func bound(i: u32) -> i32 => if let p = ps[i] { p.* } else { -1 }
      export func fallback(i: u32) -> i32 => (ps[i] ?? one.ptr as *i32).* - 7
    `)
    setup()
    expect([bound(0), bound(1), bound(2), bound(-1)]).toEqual([7, -1, -1, -1])
    expect([fallback(0), fallback(1), fallback(2)]).toEqual([0, 0, 0])
  })

  test('so do they on an element of an array value of optionals, also a field in memory', async () => {
    const { run: go } = await run(`
      type U = (n: u8)
      type T = (a: [3]?*U, n: u8)
      data us: *[2]U = [(n: 7), (n: 9)]
      data cell = mut [0:u8; 16]
      func f(t: *T) -> u8 => if let x = t.a[1] { x.n } else { t.n }
      func k(t: *T) -> u8 => (t.a[2] ?? (us as *U)).n
      func v(a: [3]?*U) -> u8 => if let x = a[0] { x.n } else { 1 }
      export func run() -> u32 {
        let t = cell as *mut T
        t.* = T([none, (us as u32 + 1) as *U, none], 5)
        let first = f(t) as u32
        t.a[1] = none
        return first * 10000 + f(t) as u32 * 1000 + k(t) as u32 * 10 + v(t.a)
      }
    `)
    expect(go()).toBe(95071)
  })
})

describe('structs in data arrays', () => {
  test('of a type declared further down, through a chain of names, are laid out as that type', async () => {
    const { pair, short, real, repeat } = await run(`
      data pairs: *[2]Pair = [(1, 2), Pair(3, -4)]
      data reals: *[2]Real = [1.5, 2.5]
      type Pair = (first: Byte, second: Short)
      type Byte = u8
      type Short = Small
      type Small = i16
      type Real = Wide
      type Wide = f64
      export func pair() -> i32 => pairs[1].second * 10 + pairs[0].first
      export func short() -> i32 {
        let s: []Short = &[5, 6, 7]
        return s[2] ?? 0
      }
      export func real() -> f64 => reals[1]
      export func repeat() -> i32 {
        let r: *[3]Short = &[-2:Short; 3]
        return r[2]
      }
    `)
    expect([pair(), short(), real(), repeat()]).toEqual([-39, 7, 2.5, -2])
  })

  test('take a field written in shorthand from the name it stands for (#467)', async () => {
    const { packed, ext, nested, variant } = await run(`
      def a = 1:u8
      def b = 42:u32
      type P = (a: u8, b: u32)
      type E = extern (a: u8, b: u32)
      enum V { W(a: u8, b: u32) }
      data e: *P = (a:, b:)
      data x: *E = (b:, a:)
      data n: *[2]P = [(a:, b: 7), P(a:, b:)]
      data v: *[1]V = [W(a:, b:)]
      export func packed() -> u32 => e.b * 1000 + e.a
      export func ext() -> u32 => x.b * 1000 + x.a
      export func nested() -> u32 => n[0].b * 1000 + n[1].b
      export func variant() -> u32 => if let W(b: k) = v[0] { k } else { 0 }
    `)
    expect([packed(), ext(), nested(), variant()]).toEqual([42001, 42001, 7042, 42])
  })

  test('of a type that refers to itself are laid out as that type, at any depth', async () => {
    const { total, names, inner } = await run(`
      type Dir = (name: []u8, subs: []Dir, size: Size)
      type Size = u32
      func List(comptime T: type) -> type => (items: []List(T), v: T)
      data root: *[1]Dir = [(name: "root", subs: [(name: "bin", subs: [], size: 3), (name: "etc", subs: [(name: "x", subs: [], size: 1)], size: 2)], size: 9)]
      data lists: *[1]List(i16) = [(items: [(items: [], v: -7)], v: 5)]
      func sizes(d: Dir) -> u32 {
        let t: u32 = d.size
        for s in d.subs { t += sizes(s) }
        return t
      }
      func letters(d: Dir) -> u32 {
        let t: u32 = d.name.len
        for s in d.subs { t += letters(s) }
        return t
      }
      export func total() -> u32 => sizes(root[0])
      export func names() -> u32 => letters(root[0])
      export func inner() -> i32 => if let i = lists[0].items[0] { i.v } else { 0 }
    `)
    expect([total(), names(), inner()]).toEqual([15, 11, -7])
  })

  test('constant tuples and constructors are laid out in the data section', () => {
    const wat = modWat(`
      type Point = (x: i32, y: i32)
      data pairs = [(1, 2), (3, 4)]
      data points: *[2]Point = [Point(x: 5, y: 6), Point(y: 8, x: 7)]
      data mixed = [(1:u8, 2:i16, 3:u64)]
    `)
    // A segment stops at its last byte that isn't zero: memory starts as zeros.
    expect(wat).toContain('"\\01\\00\\00\\00\\02\\00\\00\\00\\03\\00\\00\\00\\04"')
    // A constructor can name its fields in any order.
    expect(wat).toContain('"\\05\\00\\00\\00\\06\\00\\00\\00\\07\\00\\00\\00\\08"')
    expect(wat).toContain('"\\01\\02\\00\\03"')
  })

  test('an address given for a pointer is laid out as that address', async () => {
    const { next, bytes, maybe, cell, count } = await run(`
      type Link = (value: i32, next: *Link, bytes: [*]u8, maybe: ?*i32)
      data links: *[2]Link = [(1, 64 as *Link, 72 as [*]u8, none), Link(2, 80 as *Link, 88 as [*]u8, 96 as *i32)]
      data cells: []*i32 = [16 as *i32, 24 as *i32]
      data same: *[3]*i32 = [32 as *i32; 3]
      export func next() -> u32 => links[1].next as u32
      export func bytes() -> u32 => links[0].bytes as u32
      export func maybe() -> u32 => if let p = links[1].maybe { p as u32 } else { 0 }
      export func cell() -> u32 => (cells.ptr.u32[1]) + (same[2] as u32)
      export func count() -> u32 => cells.len
    `)
    expect([next(), bytes(), maybe(), cell(), count()]).toEqual([80, 72, 96, 56, 2])
  })

  test('a tuple gives its fields by name where it names them, by position where not, in data as in a variable', async () => {
    const { f } = await run(`
      type Point = (x: i32, y: i32)
      data points: *[2]Point = [(y: 8, x: 7), (8, 7)]
      export func f(a: i32) -> i32 {
        let p: Point = (y: 8, x: 7)
        let local: *[1]Point = &[(y: a, x: 7)]
        return p.x + points[0].x * 10 + local[0].x * 100 + points[1].x * 1000
      }
    `)
    expect(f(8)).toBe(8777)
  })

  test('(x) is x: a literal in parentheses is laid out as the literal', async () => {
    const { elems, fields, whole, nested } = await run(`
      type Point = (x: i32, y: i32)
      type Row = (s: []i32, name: []u8, at: Point, tag: u8)
      data points: *[2]Point = [(Point(1, 2)), ((3, 4))]
      data rows: *[1]Row = [(Row(([4, 5, 6]), ("ab"), ((7, 8)), (9)))]
      data xs: []i32 = ([4, 5, 6])
      data k: *i32 = (5)
      data names: [][]u8 = [("ab"), ("cde")]
      export func elems() -> i32 => points[0].x * 1000 + points[0].y * 100 + points[1].x * 10 + points[1].y
      export func fields() -> u32 {
        let r = rows[0]
        return r.s.len * 10000 + (r.s.ptr[1] as u32) * 1000 + r.name.len * 100 + (r.at.y as u32) * 10 + (r.tag as u32)
      }
      export func whole() -> u32 => xs.len * 100 + (xs.ptr[2] as u32) * 10 + (k.* as u32)
      export func nested() -> u32 => names.len * 100 + names.ptr[0].len * 10 + names.ptr[1].len
    `)
    expect([elems(), fields(), whole(), nested()]).toEqual([1234, 35289, 365, 223])
  })

  test('slice and fixed-array fields', async () => {
    const code = `
      type Named = (name: []u8, at: (x: i8, y: i8), dims: [3]u16, last: u8)
      data people: *[2]Named = [("ab", (1, -2), [3:u16, 4, 5], 6), Named("cde", (7, 8), [9:u16, 10, 11], 12)]
      export func f(i: u32#2) -> u32 {
        let p = people[i]
        return p.name.len + (p.name.ptr[1] as u32) * 10 + (p.dims[2] as u32) * 10000 + (p.last as u32) * 1000000
      }
      export func y() -> i32 => people[0].at.y as i32
    `
    const { f, y } = await run(code)
    expect(f(0)).toBe(2 + 980 + 50000 + 6000000)
    expect(f(1)).toBe(3 + 1000 + 110000 + 12000000)
    expect(y()).toBe(-2)
    // The names lie apart from the array, which holds their (ptr, len).
    expect(modWat(code)).toContain('"ab"')
  })

  test('pointer fields given as literals', async () => {
    const { f } = await run(`
      type Entry = (key: *[!]u8, raw: [*]u8, fixed: *[3]u8, code: u8)
      data entries: *[2]Entry = [("ab", "cd", "efg", 1), Entry("hij", "kl", [1:u8, 2, 3], 2)]
      export func f(i: u32#2) -> u32 {
        let e = entries[i]
        let key = e.key as [*]u8
        let n: u32 = 0
        while key[n] != 0 { n += 1 }
        return n + (e.raw[1] as u32) * 10 + (e.fixed[2] as u32) * 10000 + (e.code as u32) * 10000000
      }
    `)
    expect(f(0)).toBe(2 + 1000 + 1030000 + 10000000)
    expect(f(1)).toBe(3 + 1080 + 30000 + 20000000)
  })

  test('only a struct with a runtime field is stored when its literal is reached', async () => {
    const code = `
      type Point = (x: i32, y: i32)
      export func corner(a: i32) -> i32 {
        let local: *[3]Point = &[(x: 1, y: 2), (x: a, y: 4), Point(5, 6)]
        return local[1].x + local[1].y * 10 + local[0].y * 100 + local[2].x * 1000
      }
    `
    expect(modWat(code).match(/i32\.store/g)?.length).toBe(2)
    const { corner } = await run(code)
    expect(corner(7)).toBe(5247)
  })

  test('a slice given as (ptr, len) is laid out as that pointer and length', async () => {
    // A pair of constants is data, like any tuple of constants: it read back
    // as (0, 0), in a struct and as an element of an array of slices.
    const { field, local, slices, mixed } = await run(`
      type Row = (s: []i32, tag: u8)
      type Outer = (row: Row, name: ?[]u8)
      data rows: *[2]Row = [((64 as [*]i32, 3), 7), Row((0 as [*]i32, 4), 8)]
      data outer: *Outer = (((128 as [*]i32, 5), 6), ("abc", 2))
      data lists: [][]i32 = [(64 as [*]i32, 3), [1, 2], ((128 as [*]i32, 4))]
      export func field() -> u32 {
        let name = outer.name ?? "?"
        let both = (rows[0].s.ptr as u32) * 100000 + rows[0].s.len * 10000 + rows[1].s.len * 1000 + (rows[1].tag as u32) * 100
        return both + outer.row.s.len * 10 + name.len
      }
      export func local() -> u32 {
        let two: []Row = &[((64 as [*]i32, 3), 7), Row((0 as [*]i32, 4), 8)]
        return two.ptr[0].s.len * 1000 + (two.ptr[0].tag as u32) * 100 + two.ptr[1].s.len * 10 + (two.ptr[1].tag as u32)
      }
      export func slices() -> u32 => (lists.ptr[0].ptr as u32) * 1000 + lists.ptr[0].len * 100 + lists.ptr[1].len * 10 + lists.ptr[2].len
      export func mixed(p: [*]i32, n: u32) -> u32 {
        let three: [][]i32 = &[(p, n), (64 as [*]i32, 2), [7, 8, 9]]
        return three.ptr[0].len * 100 + three.ptr[1].len * 10 + three.ptr[2].len
      }
    `)
    expect([field(), local(), slices(), mixed(8, 5)]).toEqual([6434852, 3748, 64324, 523])
  })

  test('a repeat literal of a runtime value is stored when it is reached', async () => {
    // [v; N] is data only when v is: these read back zeros.
    const code = `
      type Row = (v: [3]i32, tag: i32)
      type Named = (s: []i32, tag: i32)
      global calls: i32 = 0
      func next() -> i32 {
        calls += 1
        return calls
      }
      func sum(s: []i32) -> i32 => s.ptr[0] * 100 + s.ptr[1] * 10 + s.ptr[2]
      func read(r: Row) -> i32 => r.v[0] * 1000 + r.v[1] * 100 + r.v[2] * 10 + r.tag
      export func field(n: i32) -> i32 {
        let rows: *[1]Row = &[Row([n + 1; 3], 7)]
        return read(rows[0])
      }
      export func mutable(n: i32) -> i32 {
        let rows: *[1]Row = &[Row([n; 3], 7)]
        return read(rows[0])
      }
      export func slice(n: i32) -> i32 {
        let rows: []Named = &[(([n; 3]), 7)]
        return sum(rows.ptr[0].s) * 10 + rows.ptr[0].tag
      }
      export func whole(n: i32) -> i32 {
        let xs: *[3]i32 = &[n + 1; 3]
        let last = xs[2]
        let rows: *[2]Row = &[Row([n; 3], n); 2]
        let both = rows[1].v[2] * 100 + rows[1].tag * 10 + rows[0].tag
        return sum(&[n; 3]) * 10000 + last * 1000 + both
      }
      export func each() -> i32 {
        // The value is computed for every slot, as in a repeat that is a value.
        let rows: *[1]Row = &[Row([next(); 3], 0)]
        let value: [3]i32 = [next(); 3]
        return read(rows[0]) + value[0] * 100 + value[1] * 10 + value[2]
      }
      export func fixed() -> i32 {
        let rows: *[1]Row = &[Row([4; 3], 7)]
        return read(rows[0])
      }
    `
    const { field, mutable, slice, whole, each, fixed } = await run(code)
    expect([field(1), mutable(2), slice(2), whole(2), each(), fixed()]).toEqual([2227, 2227, 2227, 2223222, 1230 + 456, 4447])
    // A repeat of constants stays in the data section, with no stores.
    expect(modWat(`
      type Row = (v: [3]i32, tag: i32)
      func fixed() -> *[1]Row => &[Row([4; 3], 7)]
      func zeros() -> []u8 => &[0; 16]
    `)).not.toContain('store')
  })

  test('a repeated runtime value is widened to the slots it is stored in', async () => {
    // It was stored as it came, and an i32 in an i64 slot is not valid wasm.
    const { wide, real, field, arg } = await run(`
      type Row = (v: []i64, tag: u8)
      func last(s: []i64) -> i64 => s[2] ?? 9
      export func wide(n: i32) -> i64 {
        let d: *[3]i64 = &[n; 3]
        return d[0] + d[2]
      }
      export func real(n: i32) -> f64 {
        let d: *[2]f64 = &[n; 2]
        return d[1]
      }
      export func field(n: i32) -> i64 {
        let rows: *[1]Row = &[([n; 3], 7)]
        return last(rows[0].v) + rows[0].tag
      }
      export func arg(n: u8) -> i64 => last(&[n; 3])
    `)
    expect([wide(-5), real(-5), field(-5), arg(200)]).toEqual([-10n, -5, 2n, 200n])
  })

  test("a runtime struct's literal fields take the fields' types", async () => {
    const { f } = await run(`
      type Mixed = (a: u64, b: u8, c: f32)
      export func f(x: u8) -> f32 {
        let l: *[2]Mixed = &[(5, x, 1.5), (7, 2, 2.5)]
        return (l[0].a as f32) + (l[0].b as f32) + l[0].c + l[1].c
      }
    `)
    expect(f(3)).toBe(12)
  })
})

describe('a slice from an array literal', () => {
  test('has the length of the literal in elements, not bytes', async () => {
    const code = `
      type Pair = (a: i32, b: i32)
      export func f(n: i32) -> u32 {
        let s: []i32 = &[1, 2, 3]
        let r: []i32 = &[1, n]
        let p: []Pair = &[(1, 2), (n, 4)]
        let z: []u16 = &[0:u16; 7]
        let b: []u8 = "abcd"
        return s.len + r.len * 10 + p.len * 100 + z.len * 1000 + b.len * 10000
      }
    `
    expect(modWat(code)).toMatch(/\(local\.set \$s_len \(i32\.const 3\)\)/)
    const { f } = await run(code)
    expect(f(5)).toBe(47223)
  })

  test('a string is the slice of its bytes, with a whole length', async () => {
    const code = `
      data names: [][]u8 = ["ab", "cde", ""]
      func take(s: []u8) -> u32 => s.len
      export func f() -> u32 {
        let signed: []i8 = "abc"
        let joined: []u8 = &["ab", "c"]
        return take("abcd") + signed.len * 10 + joined.len * 100 + names.ptr[1].len * 1000 + names.len * 10000
      }
    `
    // Every length the literals give is a whole number.
    expect(modWat(code)).not.toMatch(/\(i32\.const [^)]*\./)
    const { f } = await run(code)
    expect(f()).toBe(33334)
  })

  test('data, arguments and nested slices count elements too', async () => {
    const { f } = await run(`
      data lists: [][]i32 = [[1, 2], [3]]
      data table: []u64 = [1, 2, 3]
      func take(s: []i32) -> u32 => s.len
      export func f() -> i32 {
        let t = 0
        for l in lists {
          for x in l { t += x }
          t += (l.len as i32) * 100
        }
        return t + (lists.len as i32) * 1000 + (table.len as i32) * 10000 + (take(&[4, 5, 6, 7]) as i32) * 100000
      }
    `)
    expect(f()).toBe(6 + 300 + 2000 + 30000 + 400000)
  })
})

describe('a slice from a pointer and a length', () => {
  test('in parentheses it is the same slice', async () => {
    const { f, g } = await run(`
      type Named = (name: []u8, n: i32)
      global word: []u8 = ("abc")
      func take(s: []u8) -> u32 => s.len
      export func f() -> u32 {
        let nums: []i32 = (&[1, 2, 3])
        let named = Named(("ab"), 1)
        return take(("abcd")) + word.len * 10 + nums.len * 100 + (nums.ptr[2] as u32) * 1000 + named.name.len * 10000
      }
      export func g(p: [*]u8, n: u32) -> u32 {
        let s: []u8 = ((p, n))
        return take((s))
      }
    `)
    expect(f()).toBe(23334)
    expect(g(8, 5)).toBe(5)
  })

  test('nothing is laid out in the data section for it', () => {
    const wat = modWat(`
      data buf = mut [0:u8; 16]
      func f(n: u32) -> u32 {
        let s: []u8 = ((buf as [*]u8), n)
        return s.len
      }
    `)
    expect(wat.match(/zero bytes|\(data /g)?.length).toBe(1)
  })

  test('slices of structs and of slices', async () => {
    const { f } = await run(`
      data space = mut [0:u8; 64]
      type Lane = (cells: []i32, free: i32)
      type Option = (d: i32, lane: Lane)
      global opts: []Option = (0 as [*]Option, 0)
      global rows: [][]i32 = (0 as [*][]i32, 0)
      export func f() -> u32 {
        let lists = space as [*]mut []i32
        lists[1] = ((space as [*]i32), 5:u32)
        let all: [][]i32 = (lists, 2:u32)
        rows = all
        opts = ((space as [*]Option), 3:u32)
        let n: u32 = 0
        for row in rows { n += row.len }
        return n + opts.len * 10 + all.len * 100
      }
    `)
    expect(f()).toBe(235)
  })
})

// === Builtin Codegen Tests ===

describe('builtin codegen', () => {
  // WAT of the first function of a module, which must check without errors.
  const funcWat = (code: string) => {
    const module = parse(code).module as AST.Module
    const checkResult = typecheck(module)
    expect(checkResult.errors.map(e => e.message)).toEqual([])
    return funcToWat(module.decls[0] as AST.FuncDecl, checkResult)
  }
  // Its body alone: no header, no local declarations.
  const body = (code: string) => funcWat(code).split('\n').slice(1, -1).map(l => l.trim()).filter(l => l && !l.startsWith('(local ')).join(' ')
  const count = (wat: string, needle: string) => wat.split(needle).length - 1
  const calls = `
    func g(x: i32) -> i32 => x
    func h(x: i32) -> i32 => x
  `

  describe('the operand type comes from the checker, whatever the operand is', () => {
    test('abs of a difference', () => {
      expect(body('func f(a: f64, b: f64) -> f64 => abs(a - b)')).toBe('(f64.abs (f64.sub (local.get $a) (local.get $b)))')
      expect(body('func f(a: i64, b: i64) -> i64 => abs(a - b)')).toContain('i64.ge_s')
    })

    test('abs of a field, an element and a dereference', () => {
      expect(body('func f(p: (x: f32, y: f32)) -> f32 => abs(p.x)')).toBe('(f32.abs (local.get $p_x))')
      expect(body('func f(p: *[4]f64) -> f64 => abs(p[1])')).toStartWith('(f64.abs (f64.load')
      expect(body('func f(p: *f64) -> f64 => abs(p.*)')).toBe('(f64.abs (f64.load (local.get $p)))')
    })

    test('min and max compare unsigned operands unsigned', () => {
      expect(body('func f(a: []u8, b: []u8) -> u32 => min(a.len, b.len)'))
        .toBe('(select (local.get $a_len) (local.get $b_len) (i32.lt_u (local.get $a_len) (local.get $b_len)))')
      expect(body('func f(a: u32, b: u32) -> u32 => max(a + 1, b)')).toContain('i32.gt_u')
      expect(body('func f(p: *[4]u32, b: u32) -> u32 => min(p[1], b)')).toContain('i32.lt_u')
    })

    test('min and max of wider and float operands', () => {
      expect(body('func f(a: i64, b: i64) -> i64 => max(a + 1, b)')).toContain('i64.gt_s')
      expect(body('func f(a: f64, b: f64) -> f64 => max(a - b, b)')).toBe('(f64.max (f64.sub (local.get $a) (local.get $b)) (local.get $b))')
    })
  })

  describe('operands used twice', () => {
    test('locals and constants are repeated, as before', () => {
      expect(body('func f(a: i32, b: i32) -> i32 => min(a, b)')).toBe('(select (local.get $a) (local.get $b) (i32.lt_s (local.get $a) (local.get $b)))')
      expect(body('func f(a: u64) -> u64 => max(a, 10)')).toBe('(select (local.get $a) (i64.const 10) (i64.gt_u (local.get $a) (i64.const 10)))')
      expect(body('func f(a: i32) -> i32 => abs(a)')).toBe('(select (local.get $a) (i32.sub (i32.const 0) (local.get $a)) (i32.ge_s (local.get $a) (i32.const 0)))')
      expect(funcWat('func f(a: i32, b: i32) -> i32 => min(a, b)')).not.toContain('(local $')
    })

    test('anything else is evaluated once, into a scratch local', () => {
      const wat = funcWat(`func f(a: i32) -> i32 => max(g(a), h(a))${calls}`)
      expect(count(wat, 'call $g')).toBe(1)
      expect(count(wat, 'call $h')).toBe(1)
      expect(wat.indexOf('call $g')).toBeLessThan(wat.indexOf('call $h'))
      expect(wat).toMatch(/\(select \(local\.tee (\$__max_0_\d+) \(call \$g \(local\.get \$a\)\)\) \(local\.tee (\$__max_1_\d+) \(call \$h \(local\.get \$a\)\)\) \(i32\.gt_s \(local\.get \1\) \(local\.get \2\)\)\)/)
      expect(wat).toMatch(/\(local \$__max_0_\d+ i32\)/)
      expect(wat).toMatch(/\(local \$__max_1_\d+ i32\)/)
    })

    test('only the operand that needs it gets a scratch local', () => {
      const wat = funcWat('func f(a: i64, b: i64) -> i64 => min(a, b * 2)')
      expect(wat).toMatch(/\(select \(local\.get \$a\) \(local\.tee (\$__min_1_\d+) \(i64\.mul \(local\.get \$b\) \(i64\.const 2\)\)\) \(i64\.lt_s \(local\.get \$a\) \(local\.get \1\)\)\)/)
      expect(wat).toMatch(/\(local \$__min_1_\d+ i64\)/)
      expect(wat).not.toContain('$__min_0_')
    })

    test('integer abs evaluates its operand once', () => {
      const wat = funcWat(`func f(a: i32) -> i32 => abs(g(a))${calls}`)
      expect(count(wat, 'call $g')).toBe(1)
      expect(wat).toMatch(/\(local \$__abs_0_\d+ i32\)/)
    })

    test('a local the other operand assigns is read once', () => {
      const src = (assigned: string) => `
        func f(x: i32, x2: i32) -> i32 => max(x, if x > 0 {
          ${assigned} = 7
          ${assigned}
        } else { 0 })
      `
      expect(funcWat(src('x'))).toMatch(/\(select \(local\.tee \$__max_0_\d+ \(local\.get \$x\)\)/)
      expect(funcWat(src('x2'))).toMatch(/\(select \(local\.get \$x\) \(local\.tee \$__max_1_\d+ /)
    })

    test('a global is read once when the other operand may change it', () => {
      const src = (second: string) => `
        global g: i32 = 0
        global h: i32 = 0
        func bump() -> i32 { g += 1
          return g }
        func set_g(a: i32) -> i32 { g = a
          return a }
        func f(a: i32) -> i32 => max(g, ${second})
      `
      const repeated = /\(select \(global\.get \$g\) .*\(i32\.gt_s \(global\.get \$g\) /
      const once = /\(select \(local\.tee \$__max_0_\d+ \(global\.get \$g\)\)/
      expect(modWat(src('a'))).toMatch(repeated)
      expect(modWat(src('a + h'))).toMatch(repeated)
      expect(modWat(src('bump()'))).toMatch(once)
      expect(modWat(src('set_g(a) + 1'))).toMatch(once)
      expect(modWat(src('if a > 0 {\n g = 7\n g } else { 0 }'))).toMatch(once)
    })

    test('scratch locals are declared wherever the call stands', () => {
      const declared = (code: string) => expect(funcWat(code + calls)).toMatch(/\(local \$__max_0_\d+ i32\)/)
      declared('func f(p: *mut [8]i32, a: i32) { p[max(g(a), 0) as u32 & 7] = 1 }')
      declared('func f(a: i32) -> (x: i32, y: i32) { (x, y) = (max(g(a), 0), 1) }')
      declared(`func f(a: i32) -> i32 {
        if max(g(a), 0) == 0 { return 1 }
        return 2
      }`)
      // A repeated value: 0.2.1 built this, pasting the operand in twice.
      declared('func f(a: i32) -> [2]i32 => [max(g(a), 0); 2]')
    })
  })

  describe('operand and result types', () => {
    test('a literal is typed by the other operand, in either position', () => {
      expect(body('func f(x: f64) -> f64 => max(1.0, x)')).toBe('(f64.max (f64.const 1) (local.get $x))')
      expect(body('func f(x: f32) -> f32 => copysign(1.0, x)')).toBe('(f32.copysign (f32.const 1) (local.get $x))')
      expect(body('func f(x: i64) -> i64 => max(0, x)')).toBe('(select (i64.const 0) (local.get $x) (i64.gt_s (i64.const 0) (local.get $x)))')
      expect(body('func f() -> f64 => sqrt(2.0)')).toBe('(f64.sqrt (f64.const 2))')
    })

    test('a narrower operand is widened to the type of the operation', () => {
      expect(body('func f(a: i64, b: i32) -> i64 => max(a, b)')).toContain('(i64.gt_s (local.get $a) (i64.extend_i32_s (local.get $b)))')
      expect(body('func f(a: u32, b: u64) -> u64 => min(a, b)')).toContain('(i64.lt_u (i64.extend_i32_u (local.get $a)) (local.get $b))')
      expect(body('func f(a: f64, b: f32) -> f64 => min(a, b)')).toBe('(f64.min (local.get $a) (f64.promote_f32 (local.get $b)))')
      expect(body('func f(a: f32, b: f64) -> f64 => copysign(a, b)')).toBe('(f64.copysign (f64.promote_f32 (local.get $a)) (local.get $b))')
      expect(body('func f(a: u32, b: u64) -> u64 => mul_hi(a, b)')).toBe('(call $__mul_hi (i64.extend_i32_u (local.get $a)) (local.get $b))')
    })

    test('a length, a u32 constant, is widened once', () => {
      expect(body('func f(x: i64, p: *[4]i32) -> i64 => max(x, p.len)'))
        .toBe('(select (local.get $x) (i64.extend_i32_u (i32.const 4)) (i64.gt_s (local.get $x) (i64.extend_i32_u (i32.const 4))))')
      expect(body('func f(x: f64, p: *[4]i32) -> f64 => min(p.len, x)')).toBe('(f64.min (f64.convert_i32_u (i32.const 4)) (local.get $x))')
      // abs of a u32 is the u32 itself
      expect(body('func f(p: *[4]i32) -> u32 => abs(p.len)')).toBe('(i32.const 4)')
    })

    test('the literal branches of an if operand take its type, and its branches are widened, as an operator\'s are', () => {
      expect(body('func f(x: i64, k: i32) -> i64 => max(x, if k == 0 { x + 1 } else { 5 })')).toContain('(else (i64.const 5))')
      expect(body('func f(x: i64, a: i32, c: bool) -> i64 => max(x, if c { a } else { 5 })'))
        .toContain('(if (result i64) (local.get $c) (then (i64.extend_i32_s (local.get $a))) (else (i64.const 5)))')
      expect(body('func f(x: i64, c: bool) -> i64 => max(x, if c { 0 - x } else { 5 })'))
        .toContain('(if (result i64) (local.get $c) (then (i64.sub (i64.const 0) (local.get $x))) (else (i64.const 5)))')
    })

    test('a declared function is called in place of the builtin of the same name', () => {
      const wat = modWat(`
        func abs(x: i32) -> i32 => x + 1
        export func f(x: i32) -> i32 => abs(x)
      `)
      expect(wat).toContain('(call $abs (local.get $x))')
      expect(wat).not.toContain('select')
    })

    test('where a variable hides that function, the builtin is compiled, as the checker typed it', () => {
      const wat = modWat(`
        func max(a: i32, b: i32, c: i32) -> i32 => a + b + c
        func f(max: i32) -> i32 => max(max, 2)
        func g(n: i32) -> i32 {
          for max in 4 { n = max(n, max as i32) }
          return n
        }
        export func h() -> i32 => max(1, 2, 3) + f(4) + g(0)
      `)
      expect(wat).toContain('(select (local.get $max) (i32.const 2) (i32.gt_s (local.get $max) (i32.const 2)))')
      expect(wat).toContain('(select (local.get $n) (local.get $max) (i32.gt_s (local.get $n) (local.get $max)))')
      expect(wat).toContain('(call $max (i32.const 1) (i32.const 2) (i32.const 3))')
    })

    test('mul_hi computes in u64: a literal is one, a narrower operand is widened', () => {
      expect(body('func f(a: u64) -> u64 => mul_hi(a, 3)')).toBe('(call $__mul_hi (local.get $a) (i64.const 3))')
      expect(body('func f(a: u8, b: u32) -> u64 => mul_hi(a, b)')).toBe('(call $__mul_hi (i64.extend_i32_u (local.get $a)) (i64.extend_i32_u (local.get $b)))')
    })

    test('a string literal copied into a range is placed in the data section', () => {
      const wat = modWat(`
        data buf = mut [0:u8; 16]
        func f() { buf[..4] = "abcd" }
      `)
      expect(wat).toContain('(data (i32.const 24) "abcd")')
      expect(wat).toMatch(/\(memory\.copy \(local\.get \$__bulk_p_\d+\) \(i32\.const 24\) \(local\.get \$__bulk_n_\d+\)\)/)
    })

    test('so is one in a branch of an if source', () => {
      const wat = modWat(`
        data buf = mut [0:u8; 16]
        func f(c: bool) { buf[..4] = if c { "abcd" } else { "wxyz" } }
      `)
      expect(wat).toContain('(data (i32.const 24) "abcd")')
      expect(wat).toContain('(data (i32.const 28) "wxyz")')
      expect(wat).toContain('(then (i32.const 24)) (else (i32.const 28))')
    })

    test('and one in a branch of an if let source', () => {
      const wat = modWat(`
        data buf = mut [0:u8; 16]
        func f(s: []u8, i: u32, c: bool) { buf[..4] = if let b = s[i] { "abcd" } elif c { "mnop" } else { "wxyz" } }
      `)
      expect(wat).toContain('(data (i32.const 24) "abcd")')
      expect(wat).toContain('(data (i32.const 28) "mnop")')
      expect(wat).toContain('(data (i32.const 32) "wxyz")')
      expect(wat).toContain('(i32.const 24)) (else (if (result i32) (local.get $c) (then (i32.const 28)) (else (i32.const 32)))))')
    })

    test('and one in parentheses', () => {
      const wat = modWat(`
        data buf = mut [0:u8; 16]
        func f(c: bool) {
          buf[..4] = ("abcd")
          buf[..4] = (if c { "mnop" } else { "wxyz" })
        }
      `)
      expect(wat).toContain('(data (i32.const 24) "abcd")')
      expect(wat).toContain('(then (i32.const 28)) (else (i32.const 32))')
    })

    test('abs of a small integer stays in its type', () => {
      expect(body('func f(a: i8) -> i8 => abs(a)'))
        .toBe('(select (local.get $a) (i32.shr_s (i32.shl (i32.sub (i32.const 0) (local.get $a)) (i32.const 24)) (i32.const 24)) (i32.ge_s (local.get $a) (i32.const 0)))')
      expect(body('func f(a: u16) -> u16 => abs(a + 1)')).toBe('(i32.and (i32.add (local.get $a) (i32.const 1)) (i32.const 65535))')
    })

    test('clz, ctz and popcnt give a u8, whatever the operand width', () => {
      expect(body('func f(a: u32) -> u8 => clz(a)')).toBe('(i32.clz (local.get $a))')
      expect(body('func f(a: u64) -> u8 => ctz(a)')).toBe('(i32.wrap_i64 (i64.ctz (local.get $a)))')
      expect(body('func f(a: u64) -> u32 => popcnt(a)')).toBe('(i32.wrap_i64 (i64.popcnt (local.get $a)))')
    })

    test('a 64-bit count used in 64-bit arithmetic is not narrowed and widened again', () => {
      expect(body('func f(a: u64) -> u64 => a >> ctz(a)')).toBe('(i64.shr_u (local.get $a) (i64.ctz (local.get $a)))')
      expect(body('func f(a: u64) -> u64 => clz(a)')).toBe('(i64.clz (local.get $a))')
      expect(body('func f(a: u64) -> u64 => popcnt(a) as u64')).toBe('(i64.popcnt (local.get $a))')
      expect(body('func f(a: u32, b: u64) -> u64 => b >> clz(a)')).toBe('(i64.shr_u (local.get $b) (i64.extend_i32_u (i32.clz (local.get $a))))')
    })
  })
})

// === Module Codegen Tests ===

describe('sizeof', () => {
  // The operand is the type the checker resolved. 0.2.1 resolved it again in
  // codegen with a resolver of its own, which took a many-pointer for the
  // array of unknown length behind it and gave it the size 0.
  test('a many-pointer has the size of a pointer', () => {
    const wat = modWat('export func f() -> u32 => sizeof([*]u64) * 16 + sizeof(*u64)')
    expect(wat).toContain('(i32.add (i32.mul (i32.const 4) (i32.const 16)) (i32.const 4))')
  })

  test('the forms 0.2.1 sized correctly are unchanged', () => {
    const sizes = (code: string) => [...modWat(code).matchAll(/\(i32\.const (\d+)\)/g)].map(m => Number(m[1]))
    expect(sizes(`type Pt = (q: i32, r: i32)
type List = (next: ?*List, v: u64)
export func a() -> u32 => sizeof(Pt) + sizeof(*Pt) + sizeof([]u8) + sizeof([4]u32)
export func b() -> u32 => sizeof([2][3]f32) + sizeof(u8#16) + sizeof((u8, u64)) + sizeof(?*u8)
export func c() -> u32 => sizeof(List) + sizeof(u512) + sizeof(bool) + sizeof(?[]u8) + sizeof(())
`)).toEqual([8, 4, 8, 16, 24, 1, 9, 4, 12, 64, 1, 8, 0])
  })
})

describe('module codegen', () => {
  test('simple module with export', () => {
    const wat = modWat(`
      export "double" func double(x: i32) -> i32 => x * 2
    `)
    expect(wat).toContain('(module')
    expect(wat).toContain('(func $double')
    expect(wat).toContain('(export "double" (func $double))')
  })

  test('module with import', () => {
    const wat = modWat(`
      import "env" "log" func log(x: i32)
    `)
    expect(wat).toContain('(import "env" "log"')
    expect(wat).toContain('(func $log')
  })

  test('module with multiple functions', () => {
    const wat = modWat(`
      export "add" func add(a: i32, b: i32) -> i32 => a + b
      export "sub" func sub(a: i32, b: i32) -> i32 => a - b
    `)
    expect(wat).toContain('(func $add')
    expect(wat).toContain('(func $sub')
    expect(wat).toContain('(export "add"')
    expect(wat).toContain('(export "sub"')
  })

  test('a global starts as one constant, whatever expression gives it', () => {
    const wat = modWat(`
      def page = 64 * 1024
      data table = [1:u8, 2, 3]
      global zero: i32 = 0
      global size: u32 = 4 * page
      global ratio: f32 = 1.0 / 3
      global count: i64 = table.len
      global wide: f64 = 5:i32
      global mask: u8 = ~0 << 4
      global ones: u64 = ~0
    `)
    expect(wat).toContain('(global $zero (mut i32) (i32.const 0))')
    expect(wat).toContain('(global $size (mut i32) (i32.const 262144))')
    expect(wat).toContain('(global $ratio (mut f32) (f32.const 0.3333333432674408))')
    expect(wat).toContain('(global $count (mut i64) (i64.const 3))')
    expect(wat).toContain('(global $wide (mut f64) (f64.const 5))')
    expect(wat).toContain('(global $mask (mut i32) (i32.const 240))')
    expect(wat).toContain('(global $ones (mut i64) (i64.const 18446744073709551615))')
  })

  test('a cast of a constant starts a global as the value the cast gives', () => {
    const wat = modWat(`
      type Spot = (c: i64, di: i32)
      def k = 7
      data table = mut [1:i32, 2, 3, 4]
      global same: u32 = 5 as u32
      global bits: u32 = -1 as u32
      global real: f64 = 1.5 as f64
      global named: u32 = k as u32
      global size: u32 = sizeof(Spot) as u32
      global start: u32 = table as u32
      global words: [*]i32 = table as [*]i32
      global bytes: [*]u8 = table as [*]u8
      global wide: i64 = 5 as i64
      global byte: u8 = 300 as u8
      global small: i8 = 200 as i8
      global single: f32 = 1.5 as f32
      global whole: i32 = 2.9 as i32
      global cut: u32 = 5000000000 as u32
    `)
    // What 0.2.1 emitted for these, when the cast left the wasm value alone.
    expect(wat).toContain('(global $same (mut i32) (i32.const 5))')
    expect(wat).toContain('(global $bits (mut i32) (i32.const -1))')
    expect(wat).toContain('(global $real (mut f64) (f64.const 1.5))')
    expect(wat).toContain('(global $named (mut i32) (i32.const 7))')
    expect(wat).toContain('(global $size (mut i32) (i32.const 12))')
    expect(wat).toContain('(global $start (mut i32) (i32.const 8))')
    expect(wat).toContain('(global $words (mut i32) (i32.const 8))')
    expect(wat).toContain('(global $bytes (mut i32) (i32.const 8))')
    // A cast that needs an instruction at run time: its result.
    expect(wat).toContain('(global $wide (mut i64) (i64.const 5))')
    expect(wat).toContain('(global $byte (mut i32) (i32.const 44))')
    expect(wat).toContain('(global $small (mut i32) (i32.const -56))')
    expect(wat).toContain('(global $single (mut f32) (f32.const 1.5))')
    expect(wat).toContain('(global $whole (mut i32) (i32.const 2))')
    expect(wat).toContain('(global $cut (mut i32) (i32.const 705032704))')
  })

  test('a global starts as the exact value of its expression', () => {
    const wat = modWat(`
      global real: f64 = 7 / 2
      global third: f32 = 1 / 3
      global byte: i32 = 200:u8 + 55:u8
      global word: u64 = 0xFFFFFFFE:u32 + 1
      global count: u32 = 1:u32 << 8
      global zero: f64 = 0.0 * -1.0
    `)
    // Constants are computed in the type they are given to
    expect(wat).toContain('(global $real (mut f64) (f64.const 3.5))')
    expect(wat).toContain('(global $third (mut f32) (f32.const 0.3333333432674408))')
    expect(wat).toContain('(global $byte (mut i32) (i32.const 255))')
    expect(wat).toContain('(global $word (mut i64) (i64.const 4294967295))')
    expect(wat).toContain('(global $count (mut i32) (i32.const 256))')
    expect(wat).toContain('(global $zero (mut f64) (f64.const -0))')
  })

  test('export without explicit name uses function name', () => {
    const wat = modWat(`
      export func multiply(a: i32, b: i32) -> i32 => a * b
    `)
    expect(wat).toContain('(func $multiply')
    expect(wat).toContain('(export "multiply" (func $multiply))')
  })

  test('export with explicit name can differ from function name', () => {
    const wat = modWat(`
      export "_start" func main() {}
    `)
    expect(wat).toContain('(func $main')
    expect(wat).toContain('(export "_start" (func $main))')
  })
})

// Where a value is a call, or the last expression of a block is not a plain
// name, its type is the one recorded for that expression itself. These were
// miscompiled while types were found by where an expression starts.
describe('a call, a member or an operator wherever a value stands', () => {
  // The body of the first function of a module that checks and assembles.
  const body = (code: string) => {
    const wat = modWat(code)
    const start = wat.indexOf('(func ')
    return wat.slice(start, wat.indexOf('\n  )', start)).split('\n').slice(1).map(l => l.trim()).filter(l => l && !l.startsWith('(local ')).join(' ')
  }
  const validates = async (code: string) => {
    const wabt = await (await import('wabt')).default()
    const module = wabt.parseWat('t.wat', modWat(code), { multi_value: true, bulk_memory: true })
    try {
      module.validate()
    } finally {
      module.destroy()
    }
  }
  const pair = 'func two(a: i64) -> (i64, i64) => (a, a + 1)\n'

  test('(a, b) = f()', async () => {
    const code = `func f(x: i64) -> i64 {\n  let a: i64 = 0\n  let b: i64 = 0\n  (a, b) = two(x)\n  return a + b\n}\n${pair}`
    expect(body(code)).toContain('(call $two (local.get $x)) (local.set $b) (local.set $a)')
    await validates(code)
  })

  test('a call as an arrow body is converted to the result type', async () => {
    const code = 'func f(x: u32) -> u64 => g(x)\nfunc g(x: u32) -> u32 => x'
    expect(body(code)).toBe('(i64.extend_i32_u (call $g (local.get $x)))')
    await validates(code)
  })

  test('a call as the value of a compound assignment', async () => {
    const code = 'func f(x: u32) -> (n: u64) {\n  n += g(x)\n  n *= g(x) + g(x)\n}\nfunc g(x: u32) -> u32 => x'
    expect(body(code)).toContain('(local.set $n (i64.add (local.get $n) (i64.extend_i32_u (call $g (local.get $x)))))')
    await validates(code)
  })

  test('min(a.len, b.len) on u32 compares unsigned', async () => {
    const code = 'func f(a: []u8, b: []u8) -> u32 => min(a.len, b.len)'
    expect(body(code)).toContain('i32.lt_u')
    expect(body(code)).not.toContain('i32.lt_s')
    await validates(code)
  })

  test('abs(a - b) on f64 keeps f64.abs', async () => {
    const code = 'func f(a: f64, b: f64) -> f64 => abs(a - b)'
    expect(body(code)).toBe('(f64.abs (f64.sub (local.get $a) (local.get $b)))')
    await validates(code)
  })

  test('let z = if c { p.x } else { p.y }', async () => {
    const code = 'func f(c: bool, p: (x: f64, y: f64)) -> f64 {\n  let z = if c { p.x } else { p.y }\n  return z\n}'
    expect(body(code)).toContain('(local.set $z (if (result f64) (local.get $c) (then (local.get $p_x)) (else (local.get $p_y))))')
    await validates(code)
  })

  test('the same where the call is written with a receiver', async () => {
    const code = `func f(x: i64) -> (n: i64) {\n  let a: i64 = 0\n  let b: i64 = 0\n  (a, b) = x.two()\n  n += a.max(b).abs()\n}\n${pair}`
    expect(body(code)).toContain('(call $two (local.get $x)) (local.set $b) (local.set $a)')
    await validates(code)
  })
})

describe('members named like a primitive type', () => {
  test('a field whose name starts like one is read and written as any field', () => {
    const wat = modWat(`
      type S = (u32s: u32, boolish: bool, i8_le: u8)
      export func f(s: *mut S, v: S) -> u32 {
        s.u32s = 7
        s.i8_le += 1
        return s.u32s + v.u32s
      }
    `)
    expect(wat).toContain('(i32.store (local.get $s) (i32.const 7))')
    expect(wat).toContain('(i32.add (i32.load (local.get $s)) (local.get $v_u32s))')
  })

  test('a function of such a name is called as a method, and the type pun is still the pun', () => {
    const wat = modWat(`
      func u32s(n: u32) -> u32 => n * 4
      export func f(n: u32, p: *u32) -> u32 => n.u32s() + p.u32[0]
    `)
    expect(wat).toContain('(i32.add (call $u32s (local.get $n)) (i32.load (i32.add (local.get $p) ')
  })

  test('a field whose name is one and a hyphen is read and written as any field', () => {
    const wat = modWat(`
      type S = (u32_count: u32, bool_ish: bool)
      func u32_twice(n: u32) -> u32 => n * 2
      export func f(s: *mut S, v: S, p: *u32) -> u32 {
        s.u32_count = 7
        return s.u32_count + v.u32_count + v.u32_count.u32_twice() + p.u32[0] - 1
      }
    `)
    expect(wat).toContain('(i32.store (local.get $s) (i32.const 7))')
    expect(wat).toContain('(i32.add (i32.load (local.get $s)) (local.get $v_u32_count))')
    expect(wat).toContain('(call $u32_twice (local.get $v_u32_count))')
    // p.u32[0] - 1, with spaces, is the subtraction.
    expect(wat).toMatch(/\(i32\.sub \(i32\.add .*\(i32\.load \(i32\.add \(local\.get \$p\) .*\(i32\.const 1\)\) \(return\)/)
  })
})

describe('declarations take the types they are checked as', () => {
  test('a constant past an i32 with no type is an i64, alone or in a tuple, local or global', async () => {
    const x = await run(`
      global big = 2147483648
      global count = 0
      export func pair() -> i64 {
        let t = (3000000000, 1)
        return t.0 + (t.1 as i64)
      }
      export func parts() -> i64 {
        let (p, q) = (3000000000, 2147483648)
        return p - q
      }
      export func named() -> i64 {
        let t = (x: 3000000000, y: 1)
        return t.x
      }
      export func wide() -> i64 => big + 1
      export func bump() -> i32 {
        count = 7
        count += 1
        return count
      }
    `)
    expect(x.pair()).toBe(3000000001n)
    expect(x.parts()).toBe(852516352n)
    expect(x.named()).toBe(3000000000n)
    expect(x.wide()).toBe(2147483649n)
    expect(x.bump()).toBe(8)
  })

  test('a constant loop count is a u32, past an i32 too', async () => {
    const x = await run(`
      def big = 3000000000
      export func lit() -> u32 {
        let n: u32 = 0
        for i in 3000000000 {
          n = i
          if i == 3 { break }
        }
        return n
      }
      export func named() -> u32 {
        let n: u32 = 0
        for i in big {
          n += 1
          if i == 4 { break }
        }
        return n
      }
      export func top() -> u32 {
        let n: u32 = 0
        for i in (1 << 31) + 1 {
          n = i
          if i == 6 { break }
        }
        return n
      }
    `)
    expect(x.lit()).toBe(3)
    expect(x.named()).toBe(5)
    expect(x.top()).toBe(6)
    const errs = typecheck(parse('func f() { for i in 5000000000 { } }').module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual(['cannot assign int(5000000000) to u32'])
  })
})

describe('set takes the types of the variables it sets', () => {
  test('constants in a tuple, or in the branches that give one, take each variable\'s type', async () => {
    const x = await run(`
      export func lits() -> i64 {
        let a: i64 = 0
        let b: i64 = 0
        (a, b) = (1, 2)
        return a * 10 + b
      }
      export func mixed() -> f64 {
        let a: f32 = 0
        let b: u64 = 0
        let c: f64 = 0
        let x: i32 = 5
        (a, b, c) = (1, 2, x)
        return (a as f64) * 100 + (b as f64) * 10 + c
      }
      export func branches(c: bool) -> i64 {
        let a: i64 = 0
        let b: u64 = 0
        (a, b) = if c { (1, 2) } else { (3, 4) }
        return a * 10 + (b as i64)
      }
      export func named() -> i64 {
        let a: i64 = 0
        let b: f64 = 0
        (x: a, y: b) = (y: 2, x: 1)
        return a * 10 + (b as i64)
      }
    `)
    expect(x.lits()).toBe(12n)
    expect(x.mixed()).toBe(125)
    expect(x.branches(1)).toBe(12n)
    expect(x.branches(0)).toBe(34n)
    expect(x.named()).toBe(12n)
  })

  test('globals, struct variables and the parts of a nested pattern are set', async () => {
    const x = await run(`
      type Pt = (x: i32, y: i32)
      global g1: i64 = 0
      global g2: f32 = 0
      global gp: Pt = Pt(0, 0)
      global gs: []u8 = "ab"
      data four = [1:u8, 2, 3, 4]
      export func globals() -> i64 {
        (g1, g2) = (4, 5)
        gp = Pt(6, 7)
        gs = four
        return g1 * 1000 + (g2 as i64) * 100 + (gp.y as i64) * 10 + (gs.len as i64)
      }
      export func local() -> i32 {
        let p = Pt(1, 2)
        p = Pt(3, 4)
        return p.x * 10 + p.y
      }
      export func nested() -> i32 {
        let a: i32 = 0
        let b: i32 = 0
        let c: i32 = 0
        (a, (b, c)) = (1, (2, 3))
        let (d, (e, f)) = (4, (5, 6))
        return a * 100000 + b * 10000 + c * 1000 + d * 100 + e * 10 + f
      }
    `)
    expect(x.globals()).toBe(4574n)
    expect(x.local()).toBe(34)
    expect(x.nested()).toBe(123456)
  })

  test('a value that is already on the stack is not widened field by field', () => {
    const errs = typecheck(parse(`
      func pair() -> (i32, i32) => (1, 2)
      func f() {
        let a: i64 = 0
        let b: i32 = 0
        (a, b) = pair()
      }
    `).module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual(["cannot assign to 'a' (i64) from a field of type i32"])
  })
})

describe('arguments by place and by name', () => {
  test('a constructor takes each named argument for its field, and the others by place', async () => {
    const x = await run(`
      type Pt = (q: i32, r: i32)
      type Wide = (a: i64, b: f64, c: u8)
      global gp: Pt = Pt(r: 4, q: 3)
      data dp: *[2]Pt = [Pt(r: 6, q: 5), Pt(7, r: 8)]
      export func mixed(q: i32) -> i32 {
        let p = Pt(q, r: 2)
        return p.q * 10 + p.r
      }
      export func swapped() -> i32 {
        let p = Pt(r: 2, q: 1)
        return p.q * 10 + p.r
      }
      export func short(q: i32, r: i32) -> i32 => Pt(r:, q:).q * 10 + Pt(r:, q:).r
      export func wide() -> f64 {
        let w = Wide(c: 3, a: 1, b: 2)
        return (w.a as f64) * 100 + w.b * 10 + (w.c as f64)
      }
      export func glob() -> i32 => gp.q * 10 + gp.r
      export func dat() -> i32 => dp[0].q * 1000 + dp[0].r * 100 + dp[1].q * 10 + dp[1].r
    `)
    expect(x.mixed(1)).toBe(12)
    expect(x.swapped()).toBe(12)
    expect(x.short(1, 2)).toBe(12)
    expect(x.wide()).toBe(123)
    expect(x.glob()).toBe(34)
    expect(x.dat()).toBe(5678)
  })

  test('the values of a constructor are computed in the order they are written', async () => {
    const x = await run(`
      type Pt = (q: i32, r: i32)
      func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
      global seen: i32 = 0
      func tick(v: i32) -> i32 {
        seen = seen * 10 + v
        return v
      }
      export func plain() -> i32 {
        seen = 0
        let p = Pt(r: tick(1), q: tick(2))
        return seen * 100 + p.q * 10 + p.r
      }
      export func generic() -> i32 {
        seen = 0
        let p = Pair(i32, i32)(second: tick(1), first: tick(2))
        return seen * 100 + p.first * 10 + p.second
      }
      export func mixed() -> i32 {
        seen = 0
        let p = Pt(tick(2), r: tick(1))
        return seen * 100 + p.q * 10 + p.r
      }
      data cell = mut [Pt(0, 0), Pt(5, 6)]
      export func stored() -> i32 {
        seen = 0
        cell[0] = Pt(r: tick(1), q: tick(2))
        return seen * 100 + cell[0].q * 10 + cell[0].r
      }
      export func read() -> i32 {
        let p: *mut Pt = &cell[1]
        let v = Pt(r: p.q, q: put(p))
        return v.q * 10 + v.r
      }
      func put(p: *mut Pt) -> i32 {
        p.q = 7
        return 8
      }
    `)
    expect(x.plain()).toBe(1221)
    expect(x.generic()).toBe(1221)
    expect(x.mixed()).toBe(2121)
    expect(x.stored()).toBe(1221)
    // The load is written first: it reads 5, before the call writes 7.
    expect(x.read()).toBe(85)
  })

  test('the fields in the order of the type, or values free to move, wait in no scratch local', () => {
    const body = (src: string) => bodyOf(`
      type Pt = (q: i32, r: i32)
      global g: i32 = 0
      func one() -> i32 => 1
      func two() -> i32 => 2
      func f(k: i32, p: *Pt) -> Pt => ${src}
    `, 'f').join(' ')
    // In the order of the type, by name or not: what the fields are written as.
    expect(body('Pt(q: one(), r: two())')).toBe(body('Pt(one(), two())'))
    // A constant or a local goes to its place as it is.
    expect(body('Pt(r: k + 1, q: two())')).toBe(body('Pt(two(), k + 1)'))
    expect(body('Pt(r: one(), q: 3)')).toBe(body('Pt(3, one())'))
    // A call, a load or a global read written before what comes first waits.
    expect(body('Pt(r: one(), q: two())')).toBe(
      '(local.set $__tmp_0 (call $one)) (call $two) (local.get $__tmp_0)')
    expect(body('Pt(r: p.q, q: two())')).toBe(
      '(local.set $__tmp_0 (i32.load (local.get $p))) (call $two) (local.get $__tmp_0)')
    expect(body('Pt(r: g, q: two())')).toBe('(local.set $__tmp_0 (global.get $g)) (call $two) (local.get $__tmp_0)')
  })

  test('a local that a value written after it sets, and a value that can trap, wait too', async () => {
    const x = await run(`
      type Pt = (q: i32, r: i32)
      global seen: i32 = 0
      func tick(v: i32) -> i32 {
        seen = seen * 10 + v
        return v
      }
      export func local() -> i32 {
        let k = 1
        let p: Pt = (r: k, q: if true { k = 4
          k } else { 0 })
        return p.q * 10 + p.r
      }
      export func trap(z: i32) -> i32 {
        let p: Pt = (r: 10 / z, q: tick(9))
        return p.q + p.r
      }
      export func calls() -> i32 => seen
    `)
    expect(x.local()).toBe(41)
    expect(() => x.trap(0)).toThrow()
    expect(x.calls()).toBe(0)
    expect(x.trap(2)).toBe(14)
    expect(x.calls()).toBe(9)
  })

  test('a value of several wasm values waits in as many scratch locals', async () => {
    const x = await run(`
      type Wide = (a: u128, b: u8)
      type Pp = (p: (u32, u32), q: u32)
      global seen: u32 = 0
      func two() -> u32 {
        seen = seen * 10 + 2
        return 2
      }
      func big() -> u128 {
        seen = seen * 10 + 3
        return 7
      }
      func pair() -> (u32, u32) {
        seen = seen * 10 + 4
        return (5, 6)
      }
      export func wide() -> u32 {
        seen = 0
        let w = Wide(b: two() as u8, a: big())
        return seen * 100 + (w.a as u32) * 10 + (w.b as u32)
      }
      export func pp() -> u32 {
        seen = 0
        let w = Pp(q: two(), p: pair())
        return seen * 1000 + w.p.0 * 100 + w.p.1 * 10 + w.q
      }
    `)
    expect(x.wide()).toBe(2372)
    expect(x.pp()).toBe(24562)
  })
})

describe('a tuple literal with names gives each field by name', () => {
  test('wherever it meets a struct', async () => {
    const x = await run(`
      type Pt = (x: i32, y: i32)
      type Box = (lo: Pt, hi: Pt)
      type Small = (b: u8, w: u32)
      global g: Pt = (y: 1, x: 2)
      data d: *[2]Pt = [(y: 3, x: 4), Pt(y: 5, x: 6)]
      data s: *Small = (w: 300, b: 7)
      data words = [1:u8, 2, 3, 4]
      func get_x(p: Pt) -> i32 => p.x
      func ret() -> Pt {
        return (y: 7, x: 8)
      }
      func arrow() -> Pt => (y: 9, x: 10)
      func store(p: *mut Pt) {
        p.* = (y: 11, x: 12)
      }
      func box() -> Box => (hi: (y: 13, x: 14), lo: (y: 15, x: 16))
      func at() -> *Pt => &(y: 17, x: 18)
      func view() -> []u8 => (len: 3, ptr: words as [*]u8)
      export func let_() -> i32 {
        let p: Pt = (y: 1, x: 2)
        return p.x * 10 + p.y
      }
      export func arg() -> i32 => get_x((y: 1, x: 2))
      export func returned() -> i32 => ret().x * 100 + arrow().x
      export func global_() -> i32 => g.x * 10 + g.y
      export func data_() -> i32 => d[0].x * 10 + d[1].x
      export func data_struct() -> i32 => (s.b as i32) * 1000 + (s.w as i32)
      data cell = mut [Pt(0, 0)]
      export func stored() -> i32 {
        store(&cell[0])
        return cell[0].x * 100 + cell[0].y
      }
      export func field() -> i32 {
        let b = box()
        return b.lo.x * 100 + b.hi.x
      }
      export func assigned() -> i32 {
        let p: Pt = (1, 2)
        p = (y: 3, x: 4)
        return p.x * 10 + p.y
      }
      export func receiver() -> i32 => (y: 1, x: 2).get_x()
      export func branch(c: bool) -> i32 {
        let p: Pt = if c { (y: 1, x: 2) } else { (x: 3, y: 4) }
        return p.x
      }
      export func address() -> i32 => at().x
      export func slice() -> i32 => (view().len as i32) * 10 + (view().ptr[2] as i32)
      export func registers() -> i32 {
        let a: [2]Pt = [(y: 1, x: 2), (3, 4)]
        return a[0].x * 1000 + a[0].y * 100 + a[1].x * 10 + a[1].y
      }
    `)
    expect(x.let_()).toBe(21)
    expect(x.arg()).toBe(2)
    expect(x.returned()).toBe(810)
    expect(x.global_()).toBe(21)
    expect(x.data_()).toBe(46)
    expect(x.data_struct()).toBe(7300)
    expect(x.stored()).toBe(1211)
    expect(x.field()).toBe(1614)
    expect(x.assigned()).toBe(43)
    expect(x.receiver()).toBe(2)
    expect(x.branch(1)).toBe(2)
    expect(x.branch(0)).toBe(3)
    expect(x.address()).toBe(18)
    expect(x.slice()).toBe(33)
    expect(x.registers()).toBe(2134)
  })

  test('computing its values in the order they are written', async () => {
    const x = await run(`
      type Pt = (q: i32, r: i32)
      global seen: i32 = 0
      func tick(v: i32) -> i32 {
        seen = seen * 10 + v
        return v
      }
      data cell = mut [Pt(0, 0)]
      export func literal() -> i32 {
        seen = 0
        let p: Pt = (r: tick(1), q: tick(2))
        return seen * 100 + p.q * 10 + p.r
      }
      export func stored() -> i32 {
        seen = 0
        cell[0] = (r: tick(1), q: tick(2))
        return seen * 100 + cell[0].q * 10 + cell[0].r
      }
    `)
    expect(x.literal()).toBe(1221)
    expect(x.stored()).toBe(1221)
    const body = (src: string) => bodyOf(`
      type Pt = (q: i32, r: i32)
      func one() -> i32 => 1
      func two() -> i32 => 2
      func f(k: i32) -> Pt => ${src}
    `, 'f').join(' ')
    expect(body('(q: one(), r: two())')).toBe(body('(one(), two())'))
    expect(body('(r: one(), q: 3)')).toBe(body('(3, one())'))
    expect(body('(r: one(), q: two())')).toBe('(local.set $__tmp_0 (call $one)) (call $two) (local.get $__tmp_0)')
  })

  test('and fills named results by name', async () => {
    const x = await run(`
      func trailing() -> (q: i32, r: i32) {
        (r: 1, q: 2)
      }
      func arrow() -> (q: i32, r: i32) => (r: 1, q: 2)
      func returned() -> (q: i32, r: i32) {
        return (r: 1, q: 2)
      }
      func by_place() -> (q: i32, r: i32) => (1, 2)
      export func f() -> i32 {
        let (q: a, r: b) = trailing()
        let (q: c, r: d) = arrow()
        let (q: e, r: h) = returned()
        let (q: k, r: m) = by_place()
        return a * 1000 + c * 100 + e * 10 + k + (b + d + h + m) * 10000
      }
    `)
    expect(x.f()).toBe(52221)
  })

  test('also through an if or an elif chain that ends a block body, as in an expression body', async () => {
    const x = await run(`
      func split(n: u32) -> (hi: u32, lo: u32) => (n >> 16, n & 0xffff)
      func trailing_if(c: bool) -> (q: i32, r: i32) {
        if c { (r: 1, q: 2) } else { (r: 3, q: 4) }
      }
      func trailing_elif(k: i32) -> (q: i32, r: i32) {
        if k == 0 { (r: 1, q: 2) } elif k == 1 { (r: 3, q: 4) } else { (r: 5, q: 6) }
      }
      func arrow_if(c: bool) -> (q: i32, r: i32) => if c { (r: 1, q: 2) } else { (r: 3, q: 4) }
      func mixed(c: bool, n: u32) -> (lo: u32, hi: u32) {
        if c { split(n) } else { (hi: 1, lo: 2) }
      }
      func orders(c: bool, n: u32) -> (lo: u32, hi: u32) {
        let k: u32 = n + 1
        if c { (hi: k, lo: 3) } else { (lo: 4, hi: k) }
      }
      export func f() -> i32 {
        let (q: a) = trailing_if(true)
        let (q: b) = trailing_if(false)
        let (q: c) = trailing_elif(0)
        let (q: d) = trailing_elif(1)
        let (q: e) = arrow_if(false)
        return a * 10000 + b * 1000 + c * 100 + d * 10 + e
      }
      export func g() -> u32 => mixed(true, 0x50006).lo * 100 + mixed(false, 0).lo * 10 + mixed(false, 0).hi
      export func h() -> u32 => orders(true, 1).lo * 1000 + orders(true, 1).hi * 100 + orders(false, 4).lo * 10 + orders(false, 4).hi
    `)
    expect(x.f()).toBe(24244)
    expect(x.g()).toBe(521)
    // Branches that give the same names in another order are not of
    // different types: each fills the results by name.
    expect(x.h()).toBe(3245)
  })

  test('in a generic, and to decide a type parameter', async () => {
    const x = await run(`
      func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
      func first_of(comptime T: type, p: (a: T, b: u8)) -> T => p.a
      func keep(comptime T: type, p: Pair(T, u8)) -> T => p.first
      func make(comptime T: type, x: T) -> Pair(T, u8) => (second: 3, first: x)
      export func f(x: u64, y: u8) -> u64 {
        let m = make(x)
        return first_of((b: y, a: x)) * 1000 + keep((second: y, first: x)) * 100 + m.first * 10 + (m.second as u64)
      }
    `)
    expect(x.f(5n as never, 1)).toBe(5553n)
  })

  test('in an array with no type, whose tuples settle on one type as branches do', async () => {
    // At 445731f the elements were laid over the first one's type as they
    // came: 300 sat in a u8 (188 below) and 5000000000 in an i32.
    const x = await run(`
      export func wide() -> i32 {
        let v = [(x: 1:u8, y: 2), (x: 300, y: 4)]
        return v[1].x * 10 + v[1].y
      }
      export func big() -> i64 {
        let v = [(1, 2), (3, 5000000000)]
        return v[1].1 + (v[0].0 as i64)
      }
      export func turned() -> i32 {
        let v = [(y: 1, x: 2), (x: 3, y: 4)]
        return v[1].x * 10 + v[1].y
      }
      global g = [(y: 1, x: 2), (x: 5, y: 6)]
      export func global_() -> i32 => g[1].x * 10 + g[1].y
      export func strings() -> i32 {
        let v = [("a", 1), ("bc", 2), ("def", 3)]
        return v[2].0.len as i32 * 100 + v[1].0.len as i32 * 10 + v[0].0.len as i32
      }
      export func named() -> i32 {
        let v = [(n: 1, s: "a"), (s: "bc", n: 2)]
        return v[1].n * 10 + v[1].s.len as i32
      }
      global gs = [("ab", 1), ("c", 2)]
      export func gstrings() -> i32 => gs[0].0.len as i32 * 10 + gs[1].0.len as i32
    `)
    // Strings of other lengths each keep their length.
    expect([x.strings(), x.named(), x.gstrings()]).toEqual([321, 22, 21])
    expect(x.wide()).toBe(3004)
    expect(x.big()).toBe(5000000001n)
    // A tuple with names meets the first one's type by name.
    expect(x.turned()).toBe(34)
    expect(x.global_()).toBe(56)
  })
})

describe('the address of an element, where a pointer is expected', () => {
  test('of a many-pointer is the element\'s address, not its value', async () => {
    const x = await run(`
      type Pt = (x: i32, y: i32)
      data cells = mut [10:i32, 20, 30, 40]
      data pts = mut [Pt(1, 2), Pt(3, 4)]
      func get(p: *i32) -> i32 => p.*
      func put(p: *mut Pt) { p.x = 9 }
      export func many(i: u32) -> i32 {
        let list = cells as [*]mut i32
        let q = &list[i]
        return get(q) + get(&list[i + 1])
      }
      export func many_struct() -> i32 {
        let list = pts as [*]mut Pt
        put(&list[1])
        return pts[1].x * 10 + pts[1].y
      }
      export func fixed() -> i32 => get(&cells[2])
      export func cell() -> i32 => get(&5)
    `)
    expect(x.many(1)).toBe(50)
    expect(x.many_struct()).toBe(94)
    expect(x.fixed()).toBe(30)
    expect(x.cell()).toBe(5)
  })

  test('of a literal in parentheses is a cell holding it', async () => {
    const x = await run(`
      func get(p: *i32) -> i32 => p.*
      func pair(p: *(i32, i32)) -> i32 => p.0 * 10 + p.1
      export func expected() -> i32 => get(&(8))
      export func typed() -> i32 => get(&(6:i32)) + get(&(1):i32)
      export func inferred() -> i32 {
        let p = &(9)
        return p.*
      }
      export func tuple() -> i32 => pair(&((1, 2)))
    `)
    expect(x.expected()).toBe(8)
    expect(x.typed()).toBe(7)
    expect(x.inferred()).toBe(9)
    expect(x.tuple()).toBe(12)
  })

  test('of a tuple with values only known when the program runs is a cell that is given them', async () => {
    // At 445731f the cell of &(y: t(1), x: t(n)) held zeros and t was never
    // called. (That such a cell shares no bytes with an equal literal is
    // claude/fix2-literals' 052c7ef.)
    const x = await run(`
      type Pt = (x: i32, y: i32)
      type Box = (lo: Pt, k: i32)
      global seen: i32 = 0
      func t(v: i32) -> i32 {
        seen = seen * 10 + v
        return v
      }
      func get(p: *Pt) -> i32 => p.x * 10 + p.y
      export func runtime(n: i32) -> i32 => get(&(y: t(1), x: t(n)))
      export func seen_() -> i32 => seen
      export func nested(n: i32) -> i32 {
        let p: *Box = &(k: t(3), lo: (y: n, x: 5))
        return p.lo.x * 100 + p.lo.y * 10 + p.k
      }
      data cell = mut Pt(0, 0)
      export func written(n: i32) -> i32 {
        let p = cell
        p.* = (y: n, x: 7)
        p.y += 1
        return get(p)
      }
    `)
    expect(x.runtime(2)).toBe(21)
    expect(x.seen_()).toBe(12)
    expect(x.nested(4)).toBe(543)
    expect(x.written(5)).toBe(76)
  })

  test('a mut literal inside a literal laid out is a cell of its own, its address there', async () => {
    const x = await run(`
      type Pt = (x: i32, y: i32)
      type Holder = (p: *mut Pt, n: u32)
      data ps: *[2]*mut u32 = [mut 5, mut 6]
      data hs: *[1]Holder = [(mut (1, 2), 3)]
      data h: *Holder = (mut Pt(7, 8), 9)
      data q: *[1]*mut u32 = [mut 4]
      export func cells() -> u32 {
        ps[1].* += 1
        return ps[0].* * 10 + ps[1].*
      }
      export func held() -> i32 {
        hs[0].p.x = 4
        return hs[0].p.x * 100 + hs[0].p.y * 10 + h.p.x
      }
      export func inner() -> u32 {
        q[0].* += 1
        return q[0].*
      }
    `)
    expect(x.cells()).toBe(57)
    expect(x.held()).toBe(427)
    expect(x.inner()).toBe(5)
    expect(x.inner()).toBe(6)
    // A part given for a pointer is a cell of its own, in a cell too.
    const y = await run(`
      data cc: *mut (p: *mut u32, n: u32) = mut (mut 5, 3)
      func g() -> *mut (p: *mut u32, n: u32) => cc
      export func h() -> u32 {
        let c = g()
        c.p.* += 1
        return c.p.* * 10 + c.n
      }
    `)
    expect(y.h()).toBe(63)
  })

  test('a literal laid out among fields given by name is one address, evaluated in order', async () => {
    const x = await run(`
      type Pt = (x: i32, y: i32)
      type R = (n: i32, p: *Pt)
      global k: i32 = 0
      func next() -> i32 {
        k += 1
        return k
      }
      func use(r: R) -> i32 => r.p.x * 10 + r.n
      export func a() -> i32 => use(R(p: &Pt(next(), 0), n: next()))
      export func b() -> i32 => use(R(p: (&Pt(next(), 0)), n: next()))
    `)
    expect(x.a()).toBe(12)
    expect(x.b()).toBe(34)
  })

  test('of an array written out is that array laid out, as it is without the &', async () => {
    const x = await run(`
      type Pt = (x: i32, y: i32)
      func row(p: *[2]i32) -> i32 => p[0] * 10 + p[1]
      func pts(p: *[2]Pt) -> i32 => p[0].x * 1000 + p[0].y * 100 + p[1].x * 10 + p[1].y
      func put(p: *mut [2]i32) -> i32 {
        p[0] = 9
        return row(p)
      }
      export func ints(v: i32) -> i32 => row(&[1, 2]) * 10000 + row(&[3; 2]) * 100 + row(&[v, 4])
      export func structs() -> i32 {
        let p: *[2]Pt = &[(y: 5, x: 6), Pt(7, 8)]
        return pts(p)
      }
      data cell = mut [1, 2]
      export func own() -> i32 => put(cell) * 100 + row(&[1, 2])
    `)
    expect(x.ints(5)).toBe(123354)
    expect(x.structs()).toBe(6578)
    expect(x.own()).toBe(9212)
  })

  test('of a row of a many-pointer to rows is where the row is', async () => {
    const x = await run(`
      data rows: *mut [2][3]i32 = mut [[1, 2, 3], [4, 5, 6]]
      func sum(r: *[3]i32) -> i32 => r[0] + r[1] * 10 + r[2] * 100
      export func row(i: u32) -> i32 {
        let q = &(rows as [*][3]i32)[i]
        return sum(q)
      }
      export func write(i: u32) -> i32 {
        let q: *mut [3]i32 = &(rows as [*]mut [3]i32)[i]
        q[0] = 9
        return sum(&rows[1])
      }
    `)
    expect(x.row(1)).toBe(654)
    expect(x.write(1)).toBe(659)
    const errs = typecheck(parse(`
      func sum(r: *[3]i32) -> i32 => r[0]
      func f(p: [*][3]i32, i: u32) -> i32 => sum(&p[i])
    `).module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual([])
  })

  test('of a variable is none', () => {
    const errs = typecheck(parse(`
      type Pt = (x: i32, y: i32)
      func get(p: *i32) -> i32 => p.*
      func put(p: *mut Pt) { p.x = 9 }
      func a(x: i32) -> i32 => get(&x)
      func b() {
        let p = Pt(1, 2)
        put(&p)
      }
    `).module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual(["'x' has no address: a variable is held in registers", "'p' has no address: a variable is held in registers"])
  })

  // #37: & before a pointer was the pointer itself, silently.
  test('of a pointer that is in no cell is an error', () => {
    const errs = typecheck(parse(`
      type Pt = (x: i32, y: i32)
      type P = *i32
      data buf = [1:u8, 2, 3]
      global where: *i32 = 16 as *i32
      func get(p: *i32) -> i32 => p.*
      func id(p: *i32) -> *i32 => p
      func a(p: *i32) -> i32 => get(&p)
      func b(s: []u8) -> u32 => (&s).len
      func c(m: [*]i32) -> [*]i32 => &m
      func d(o: ?*i32) -> ?*i32 => &o
      func e(p: *i32) -> i32 => get(&id(p))
      func f(p: *i32) -> i32 => get(&p.id())
      func g(n: u32) -> i32 => get(&(n as *i32))
      func h(base: [*]u32, k: u32) -> [*]Pt => &base[k] as [*]Pt
      func i() -> *[3]u8 => &buf
      func j() -> *i32 => &where
      func k(p: P) -> P => &p
      func l(c: bool, p: *i32, q: *i32) -> *i32 => &(if c { p } else { q })
      func m(p: ?*i32, q: *i32) -> *i32 => &(p ?? q)
      func o() -> u32 => (&(4096 as *u32)) as u32
      func q() -> bool => &(none:?*u32) == none
      func n() -> u32 {
        let s: []u8 = "ab"
        let t = &s
        return t.len
      }
    `).module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual([
      "'p' is already a pointer (*i32): drop the &",
      "'s' is already a pointer ([]u8): drop the &",
      "'m' is already a pointer ([*]i32): drop the &",
      "'o' is already a pointer (?*i32): drop the &",
      "'id(p)' is already a pointer (*i32): drop the &",
      "'p.id()' is already a pointer (*i32): drop the &",
      "'(n as *i32)' is already a pointer (*i32): drop the &",
      "'base[k] as [*]Pt' is already a pointer ([*]Pt): drop the & (a cast binds tighter than &: for the address of base[k], write (&base[k]) as [*]Pt)",
      "'buf' is already a pointer (*[3]u8): drop the &",
      "'where' is already a pointer (*i32): drop the &",
      "'p' is already a pointer (P): drop the &",
      "this value is already a pointer (*i32): drop the &",
      "this value is already a pointer (*i32): drop the &",
      "'(4096 as *u32)' is already a pointer (*u32): drop the &",
      "this value is already a pointer (?*u32): drop the &",
      "'s' is already a pointer ([]u8): drop the &",
    ])
  })

  test('of a pointer in a test, and of what another module gives', async () => {
    expect(typecheck(parse(`
      test "t" {
        let p = 8 as *i32
        let q = &p
        assert q == p
      }
    `).module as AST.Module).errors.map((e) => e.message)).toEqual(["'p' is already a pointer (*i32): drop the &"])
    const { typecheckProgram } = await import('./checker')
    const { resolve } = await import('node:path')
    const [lib, main] = [resolve('/p/lib.ents'), resolve('/p/main.ents')]
    const modules = new Map([
      [lib, 'export func cell() -> *i32 => 8 as *i32\nexport global where: *i32 = 16 as *i32\n'],
      [main, 'import "./lib" (\n  "cell" func cell() -> *i32\n  "where" global where: *i32\n)\nfunc get(p: *i32) -> i32 => p.*\nexport func a() -> i32 => get(&cell())\nexport func b() -> i32 => get(&where)\nexport func c() -> i32 => get(&cell().*)\n'],
    ].map(([path, src]) => [path, { module: parse(src).module as AST.Module, source: src }]))
    expect(typecheckProgram(modules, main).errors.map((e) => e.message)).toEqual([
      "'cell()' is already a pointer (*i32): drop the &",
      "'where' is already a pointer (*i32): drop the &",
    ])
  })

  // A value of a type parameter is held in registers whatever T is: & of
  // it is refused where the generic is declared. A field of a struct behind
  // a pointer has an address, of whatever type the field is.
  test('of a value of a type parameter, and of a field of type T behind a pointer', () => {
    const errs = typecheck(parse(`
      func g(comptime T: type, x: T) -> T => &x
      func h(comptime T: type, p: *(v: T)) -> *T => &p.v
      func use1(p: *i32) -> *i32 => g(*i32, p)
      func use2(p: *(v: *i32)) -> **i32 => h(*i32, p)
    `).module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual(["'x' has no address: a variable is held in registers", 'cannot assign *mut T to T'])
  })

  // A cast binds tighter than &: `&x as T` is `&(x as T)`. What was meant
  // is said where x has an address, and only there.
  test('of a cast says what was meant where what is cast has an address', () => {
    const errs = typecheck(parse(`
      type Pt = (x: i32, y: i32)
      func a(base: [*]Pt, k: u32) -> [*]Pt => &base[k] as [*]Pt
      func b(base: [*]Pt, k: u32) -> u32 => &base[k] as u32
      func c(p: [*]u32) -> u32 => &p[1] as u32
      func d(pp: **i32) -> u32 => &pp.* as u32
      func e(p: *Pt) -> *u8 => &p.x as *u8
      type Grid = (m: [3][4]u8)
      func f(g: *Grid, k: u32#3) -> [*]u8 => &g.m[k] as [*]u8
      func g(a: i32) -> u32 {
        let s: Pt = (a, 2)
        return (&s.x as *u8) as u32
      }
      func h(a: [4]u32) -> u32 => (&a[1] as *u8) as u32
      func i(p: *Pt) -> *u8 => &(p.x as *u8)
      func j(z: *[!]u8) -> [*]u8 => &z[0] as [*]u8
    `).module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual([
      'cannot cast Pt to [*]Pt (a cast binds tighter than &: for the address of base[k], write (&base[k]) as [*]Pt)',
      'cannot cast Pt to u32 (a cast binds tighter than &: for the address of base[k], write (&base[k]) as u32)',
      '& requires a literal, a value in memory, or an element of an array, slice or many-pointer (a cast binds tighter than &: for the address of p[1], write (&p[1]) as u32)',
      '& requires a literal, a value in memory, or an element of an array, slice or many-pointer (a cast binds tighter than &: for the address of pp.*, write (&pp.*) as u32)',
      "'p.x as *u8' is already a pointer (*u8): drop the & (a cast binds tighter than &: for the address of p.x, write (&p.x) as *u8)",
      "'g.m[k] as [*]u8' is already a pointer ([*]u8): drop the & (a cast binds tighter than &: for the address of g.m[k], write (&g.m[k]) as [*]u8)",
      "'s.x as *u8' is already a pointer (*u8): drop the &",
      "'a[1] as *u8' is already a pointer (*u8): drop the &",
      "'(p.x as *u8)' is already a pointer (*u8): drop the &",
      'cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)',
    ])
  })

  test('of a string, an array or a tuple literal is as before', () => {
    const result = typecheck(parse(`
      func a() -> u32 {
        let p = &"abc"
        return p.len
      }
      func b() -> u32 => (&"abc":[]u8).len
      func c() -> u32 => (&[1, 2]).len
      func d() -> i32 => (&(1, 2)).0
    `).module as AST.Module)
    expect(result.errors.map((e) => e.message)).toEqual([])
  })

  test('of an element of a *[!]T is refused', () => {
    const errs = typecheck(parse(`
      func a(z: *[!]u8, i: u32) -> ?*u8 => &z[i]
      func b(z: *[!]*u8) -> ?**u8 => &z[0]
    `).module as AST.Module).errors.map((e) => e.message)
    expect(errs).toEqual([
      'cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)',
      'cannot index *[!]*u8: loop over it (for x in z), or make it a slice with cstr(z)',
    ])
  })

  // At d4bce9e such an address was taken a second time where the operand
  // was inferred again: `&b.id` given to a function of a shared name was a
  // **u32, and refused. A generic's argument is inferred again too.
  test('of a place inferred again is taken once', async () => {
    const x = await run(`
      type Pt = (x: i32, y: i32)
      type Node = (id: u32, pos: Pt, next: ?*Node, row: [4]u8)
      memory 1
      func pick_i(p: *i32) -> u32 => 1
      func pick_u(p: *u32) -> u32 => 2
      func pick_n(p: *?*Node) -> u32 => 3
      func pick_p(p: *Pt) -> u32 => 4
      func pick_r(p: *[4]u8) -> u32 => 5
      func id(comptime T: type, x: T) -> T => x
      func len2(p: *Pt) -> i32 => p.x * p.x + p.y * p.y
      export func shared(n: u32) -> u32 {
        let b = n as *mut Node
        return pick_i(&b.pos.x) + pick_u(&b.id) * 10 + pick_n(&b.next) * 100 + pick_p(&b.pos) * 1000 +
          pick_r(&b.row) * 10000 + pick_u(&(b as *u32).*) * 100000
      }
      export func generic(n: u32) -> u32 {
        let b = n as *Node
        return ((id(&b.pos.y) as u32) - n) + ((id(&b.next) as u32) - n) * 100 + ((id(&b.row) as u32) - n) * 10000
      }
      export func method(n: u32) -> i32 {
        let b = n as *mut Node
        b.pos = Pt(3, 4)
        return (&b.pos).len2()
      }
    `)
    expect(x.shared(64)).toBe(254321)
    expect(x.generic(64)).toBe(161208)
    expect(x.method(64)).toBe(25)
  })

  test('of a pointer or a slice that lies in memory is where it is', async () => {
    const x = await run(`
      type Node = (val: i32, next: ?*Node, items: []u8, many: [*]u8)
      memory 1
      func link(n: *mut Node) -> *mut ?*Node => &n.next
      func items(n: *Node) -> *[]u8 => &n.items
      func many(n: *Node) -> *[*]u8 => &n.many
      func slot(a: [*]*i32, i: u32) -> **i32 => &a[i]
      func through(pp: **i32) -> **i32 => &pp.*
      func row(p: *[3][4]u8) -> *[4]u8 => &p[1]
      export func next_at(n: u32) -> u32 => link(n as *mut Node) as u32
      export func items_at(n: u32) -> u32 => items(n as *Node) as u32
      export func many_at(n: u32) -> u32 => many(n as *Node) as u32
      export func slot_at(a: u32, i: u32) -> u32 => slot(a as [*]*i32, i) as u32
      export func through_at(pp: u32) -> u32 => through(pp as **i32) as u32
      export func row_at(p: u32) -> u32 => row(p as *[3][4]u8) as u32
      export func store(n: u32, v: u32) -> u32 {
        let cell = link(n as *mut Node)
        cell.* = v as *Node
        return ((n as *Node).next ?? (0 as *Node)) as u32
      }
    `)
    expect(x.next_at(64)).toBe(68)
    // next is a ?*Node, one word: four bytes
    expect(x.items_at(64)).toBe(72)
    expect(x.many_at(64)).toBe(80)
    expect(x.slot_at(100, 3)).toBe(112)
    expect(x.through_at(40)).toBe(40)
    expect(x.row_at(200)).toBe(204)        // row 1, 4 bytes on
    expect(x.store(64, 1234)).toBe(1234)
  })
})

describe('the wasm names of variables', () => {
  test('a part of a variable is never another variable', async () => {
    const x = await run(`
      type P = (x: i32, y: i32)
      global g: P = P(1, 2)
      global g_x: f64 = 2.5
      export func local() -> f64 {
        let a_x: f64 = 2.5
        let a = P(1, 2)
        return a_x + (a.x as f64)
      }
      export func param(s: []u8) -> u32 {
        let s_ptr = s.ptr
        s_ptr += 1
        return (s_ptr as u32) - (s.ptr as u32)
      }
      export func field(r: P) -> i32 {
        let r_y: i32 = 40
        return r.y + r_y
      }
      export func both() -> f64 {
        g.x += 1
        return g_x + (g.x as f64)
      }
    `)
    expect(x.local()).toBe(3.5)
    expect(x.param(8, 3)).toBe(1)
    expect(x.field(1, 2)).toBe(42)
    expect(x.both()).toBe(4.5)
  })

  test('two parts of one variable named alike are two', async () => {
    // A field x_y, and the field y of a field x: both parts are named t_x_y.
    const source = `
      type In = (y: i32)
      type T = (x: In, x_y: i32)
      type W = (x: In, x_y: f64)
      type P = (x: i32, y: i32)
      import "env" "h" func host(a: P, a_x: f64, w: W) -> i32
      global g: T = T(In(1), 2)
      data ts = [T(In(3), 4), T(In(5), 6)]
      func mk(a: i32, b: i32) -> T => T(In(a), b)
      export func local(a: i32, b: i32) -> i32 {
        let t = mk(a, b)
        return t.x.y * 10 + t.x_y
      }
      export func param(w: W) -> f64 => (w.x.y as f64) + w.x_y
      export func glob() -> i32 => g.x.y * 10 + g.x_y
      export func walk() -> i32 {
        let s = 0
        for t in ts { s += t.x.y * 10 + t.x_y }
        return s
      }
      export func bound(i: u32) -> i32 => if let t = ts[i] { t.x.y * 10 + t.x_y } else { -1 }
    `
    const { default: wabt } = await import('wabt')
    const wasm = (await wabt()).parseWat('test.wat', modWat(source), { multi_value: true, bulk_memory: true })
    wasm.validate()
    const { buffer } = wasm.toBinary({})
    wasm.destroy()
    const { instance } = await WebAssembly.instantiate(buffer, { env: { h: () => 0 } })
    const x = instance.exports as Record<string, (...args: number[]) => unknown>
    expect(x.local(1, 2)).toBe(12)
    expect(x.param(1, 2.5)).toBe(3.5)
    expect(x.glob()).toBe(12)
    expect(x.walk()).toBe(90)
    expect(x.bound(1)).toBe(56)
  })

  // The parts of a value are named in time linear in their count: a global of
  // 65535 bytes took 9.5 seconds, a variable of 49990 six.
  test('the registers of a large value are named as fast as there are many', () => {
    const wat = modWat(`
      global g: [65535]u8 = [0; 65535]
      export func f() -> u8 {
        let x: [24990]u8 = [0; 24990]
        x[24989] = g[65534]
        return x[24989]
      }
    `)
    expect(wat).toContain('(global $g_65534 (mut i32) (i32.const 0))')
    expect(wat).toContain('(local.set $x_24989 (global.get $g_65534))')
  }, 4000)

  test('a name goes to the first variable that asks, and another gets it with a prefix', () => {
    const wat = modWat(`
      type P = (x: i32, y: i32)
      global g: P = P(1, 2)
      global g_x: f64 = 2.5
      export func f(a_x: f64) -> f64 {
        let a = P(1, 2)
        return a_x + (a.x as f64) + g_x
      }
    `)
    expect(wat).toContain('(func $f (param $a_x f64) (result f64)')
    // All the parts of the variable that asked later, so they read as one.
    expect(wat).toContain('(local $_1_a_x i32)\n    (local $_1_a_y i32)')
    expect(wat).toContain('(global $g_x (mut i32) (i32.const 1))')
    expect(wat).toContain('(global $_1_g_x (mut f64) (f64.const 2.5))')
  })

  // What the checker accepts, compiled and run.
  const accepted = async (code: string) => {
    const module = parse(code).module as AST.Module
    expect(typecheck(module).errors.map((e) => e.message)).toEqual([])
    return { x: await run(code), wat: modWat(code) }
  }

  test('if let bindings of one name in turn are variables of their own, whatever their types', async () => {
    const { x } = await accepted(`
      data cells = [7:u32, 8, 9]
      data wides = [1.5, 2.5]
      data names = ["ab", "cde"]
      export func size(i: u32) -> f64 {
        let n: f64 = 0
        if let v = cells[i] {
          n += v as f64
        }
        if let v = wides[i] {
          n += v
        }
        if let v = names[i] {
          n += v.len as f64
        }
        let v: u32 = 100
        return n + (v as f64)
      }
      func sum(p: ?*u32, q: ?*f64) -> f64 {
        let n: f64 = 0
        if let v = p {
          n += v.* as f64
        }
        if let v = q {
          n += v.*
        }
        return n
      }
      export func pointers() -> f64 => sum(&cells[1], &wides[0]) + sum(none, none)
    `)
    expect(x.size(1)).toBe(113.5)
    expect(x.size(2)).toBe(109)
    expect(x.size(5)).toBe(100)
    expect(x.pointers()).toBe(9.5)
  })

  test('a loop variable is seen in its body only, and its name is free after it', async () => {
    const { x, wat } = await accepted(`
      data bytes = [1:u8, 2, 3]
      data wides = [1.5, 2.5]
      func scale() -> u32 => 10
      export func two_loops() -> f64 {
        let s: f64 = 0
        for v in bytes {
          s += v as f64
        }
        for v in wides {
          s += v
        }
        return s
      }
      export func then_let() -> i64 {
        let t: u32 = 0
        for c in 3 {
          t += c
        }
        let c: i64 = 5000000000
        return c + (t as i64)
      }
      export func in_branch(k: bool) -> f64 {
        let s: f64 = 0
        if k {
          for c in wides {
            s += c
          }
        }
        for c in 2 {
          s += c as f64
        }
        let c: f64 = 0.25
        return s + c
      }
      export func hides() -> u32 {
        let t: u32 = 0
        for scale in 3 {
          t += scale
        }
        return t * scale()
      }
    `)
    expect(x.two_loops()).toBe(10)
    expect(x.then_let()).toBe(5000000003n)
    expect(x.in_branch(1)).toBe(5.25)
    expect(x.in_branch(0)).toBe(1.25)
    expect(x.hides()).toBe(30)
    // Variables of one name and wasm type that are never seen at once
    // share a local; another wasm type takes the next prefix.
    const body = wat.slice(wat.indexOf('(func $in_branch'), wat.indexOf('(func $hides'))
    expect(body.match(/\(local \$(?!__)\w+ \w+\)/g)).toEqual(['(local $s f64)', '(local $c f64)', '(local $_1_c i32)'])
  })
})

describe('literals', () => {
  test('-0.0 is minus zero, written as a literal, a def, a global, data or a comparison', async () => {
    const { lit, single, viaDef, inGlobal, inData, pattern } = await run(`
      def z = -0.0
      global g: f64 = -0.0
      data d: *[1]f64 = [-0.0]
      export func lit() -> f64 => 1.0 / -0.0
      export func single() -> f32 => 1.0:f32 / -0.0:f32
      export func viaDef() -> f64 => 1.0 / z
      export func inGlobal() -> f64 => 1.0 / g
      export func inData() -> f64 => 1.0 / d[0]
      export func pattern(x: f64) -> i32 => if x == -0.0 { 1 } else { 0 }
    `)
    expect([lit(), single(), viaDef(), inGlobal(), inData()]).toEqual(Array(5).fill(-Infinity))
    expect(pattern(0)).toBe(1)
  })
})

describe('a literal in single quotes is codepoints', () => {
  // Each codepoint is the int literal of its value, written there.
  const quoted = `
    def newline = '\\n'
    func take(c: u8) -> u8 => c
    export func is_a(c: u8) -> bool => c == 'a'
    export func offset(c: u8) -> u8 => c - 'a'
    export func put() -> u8 {
      let b: u8 = 'é'
      return b
    }
    export func give() -> u8 => take('\\x7f')
    export func vowel(c: u8) -> i32 => if c == 'a' || c == 'e' || c == 'i' || c == 'o' || c == 'u' { 1 } elif c == 'é' || c == '\\'' { 2 } else { 0 }
    export func lower(c: u8) -> bool => c >= 'a' && c <= 'z' || c == newline
    export func pair() -> i32 {
      let (o, k) = ('o', 'k')
      return o * 1000 + k
    }
    export func wide() -> u32 => '😀'
  `
  const numbers = quoted
    .replace("'\\n'", '10').replaceAll("'a'", '97').replaceAll("'é'", '233').replace("'\\x7f'", '127')
    .replace("c == 'e' || c == 'i' || c == 'o' || c == 'u'", 'c == 101 || c == 105 || c == 111 || c == 117').replace("'\\''", '39')
    .replace("'z'", '122').replace("('o', 'k')", '(111, 107)').replace("'😀'", '128512')

  test('compile to what their numbers do', () => {
    expect(numbers).not.toContain("'")
    expect(modWat(quoted)).toBe(modWat(numbers))
  })

  test('compare, compute, assign and pass as their numbers', async () => {
    const f = await run(quoted)
    expect([f.is_a(97), f.is_a(98), f.offset(100), f.put(), f.give()]).toEqual([1, 0, 3, 233, 127])
    expect([f.vowel(111), f.vowel(233), f.vowel(39), f.vowel(98)]).toEqual([1, 2, 2, 0])
    expect([f.lower(109), f.lower(10), f.lower(65)]).toEqual([1, 1, 0])
    expect([f.pair(), f.wide()]).toEqual([111107, 128512])
  })
})

describe('the fallback of ?? given for a const slice', () => {
  test('is a const literal, and the value is the one there is', async () => {
    const source = `
      data buf = mut [1:u8, 2, 3]
      func count(s: []u8) -> u32 => s.len
      func head(s: []u8) -> u8 => s[0] ?? 0
      export func len(i: u32) -> u32 => count(buf[i..] ?? "none")
      export func at(i: u32) -> u8 => head(buf[i..] ?? "none")
    `
    expect(typecheck(parse(source).module!).errors).toEqual([])
    const { len, at } = await run(source)
    expect([len(0), len(2), len(3), len(4), len(9)]).toEqual([3, 1, 0, 4, 4])
    expect([at(0), at(2), at(3), at(4)]).toEqual([1, 3, 0, 110])
  })
})

describe('an escape in a string', () => {
  test('\\xHH is that byte', async () => {
    const { at } = await run(`
      data s = "\\xE9\\xc3\\x41"
      export func at(i: u32#3) -> u8 => s[i]
    `)
    expect([0, 1, 2].map((i) => at(i))).toEqual([0xe9, 0xc3, 0x41])
  })
})

describe('a string with no type to meet', () => {
  test('is laid out wherever its value is used', async () => {
    const f = await run(`
      data buf = mut [0:u8; 8]
      export func untyped() -> u8 { let s = "ABCD"
        return s[0] }
      export func branch(c: bool) -> u8 { let s = if c { "AB" } else { "CD" }
        return s[0] }
      export func arm(c: u32) -> u8 { let s = if c == 0 { "AB" } elif c == 1 { "YZ" } else { "CD" }
        return s[0] }
      export func grouped() -> u8 { let s = ("EF")
        return s[0] }
      export func field() -> u8 { let t = ("GH", 1)
        return t.0[0] }
      export func index() -> u8 => "LMN"[1]
      export func ranged() -> u8 { buf[0..4] = "OPQR"
        return buf[1] }
      export func deref() -> u8 { let a = "WX".*
        return a[1] }
    `)
    const got = ['untyped', 'branch', 'arm', 'grouped', 'field', 'index', 'ranged', 'deref'].map((name) => f[name](0))
    expect(got.map((c) => String.fromCharCode(c as number))).toEqual(['A', 'C', 'A', 'E', 'G', 'M', 'P', 'X'])
  })

  test('an empty one is there, at an address that is not none', async () => {
    // Address 0 is none for an optional pointer or slice; an empty literal
    // had it, so `""` given for a ?[]u8 read as none.
    const { a, b, c, d } = await run(`
      data nothing: *[0]u8 = []
      func has(s: ?[]u8) -> i32 => if let t = s { 1 } else { 0 }
      func hasm(s: ?[]mut u8) -> i32 => if let t = s { 1 } else { 0 }
      func hasp(p: ?*[0]u8) -> i32 => if let q = p { 1 } else { 0 }
      export func a() -> i32 => has("")
      data empty = mut ""
      export func b() -> i32 => hasm(empty)
      export func c() -> i32 {
        let e: []mut u8 = []
        return hasm(e)
      }
      export func d() -> i32 => hasp(nothing)
    `)
    expect([a(), b(), c(), d()]).toEqual([1, 1, 1, 1])
  })

  test('mut in data makes it a writable copy of its own', async () => {
    const { write, same } = await run(`
      data p = mut "UV"
      export func write() -> u8 {
        p[0] = 7
        return p[0]
      }
      export func same() -> u8 {
        let q = "UV"
        return q[0]
      }
    `)
    expect([write(), same()]).toEqual([7, 85])
  })
})

describe('a mut literal of data given for a mutable pointer or slice', () => {
  test('is a copy of its own', async () => {
    const { run: go } = await run(`
      data c: []i32 = [20, 8]
      data s: []mut i32 = mut [20, 8]
      data u: *mut [2]i32 = mut [20, 8]
      data t: *mut [2][2]i32 = mut [[1, 2], [1, 2]]
      data cstr = "hi"
      data str: []mut u8 = mut "hi"
      data a2 = mut [0:u8; 2]
      data b2 = mut [0:u8; 2]
      data p: *mut [2]i32 = mut [20, 8]
      func fill(buf: []mut u8, v: u8) -> []u8 {
        if let e = &buf[0] { e.* = v }
        return buf
      }
      export func run() -> i32 {
        if let e = &s[0] { e.* = 5 }
        u[1] = 7
        t[0][0] = 9
        if let e = &str[0] { e.* = 1 }
        let a = fill(a2, 3)
        let b = fill(b2, 4)
        p[0] = 6
        return (c[0] ?? 0) * 1000000 + (c[1] ?? 0) * 10000 + t[1][0] * 1000 + (cstr[0] as i32) + ((a[0] ?? 0) as i32) * 10 + ((b[0] ?? 0) as i32) * 100
      }
    `)
    // c is untouched, t's rows are two, cstr is "h", a and b are two buffers
    expect(go()).toBe(20081000 + 104 + 30 + 400)
  })

  test('so is each element of a slice of mutable slices, and each row a mutable table points at', async () => {
    // Each element written with mut, or all of them under the mut of the literal they are in.
    const { run: go } = await run(`
      data c = "ab"
      data cc: *[2]u8 = [1, 2]
      data p: *mut [2]*mut [2]u8 = mut ["ab", "ab"]
      data q: *[2][]mut u8 = [mut "ab", mut "ab"]
      data r: [][]mut u8 = mut [[1, 2], [1, 2]]
      data s: [][]mut u8 = [mut [1, 2], mut [1, 2]]
      export func run(v: u8) -> u32 {
        p[0][0] = v
        if let e = &q[0][0] { e.* = v }
        if let b = r[0] { if let e = &b[0] { e.* = v } }
        if let d = s[0] { if let e = &d[0] { e.* = v } }
        let rows = (if let e = r[1] { e[0] ?? 0 } else { 0 }) * 10 + (if let f = s[1] { f[0] ?? 0 } else { 0 })
        return (c[0] as u32) * 100000 + (cc[0] as u32) * 10000 + ((q[1][0] ?? 0) as u32) * 100 + (rows as u32)
      }
    `)
    // c, cc, q's second row, r's and s's second rows are as written
    expect(go(9)).toBe(9700000 + 10000 + 9700 + 11)
  })
})

describe('values of literals laid out in memory', () => {
  test('a constant expression in data is its value, in a list, a table or a generic', async () => {
    const f = await run(`
      def k = 4
      data xs: *[3]i32 = [1 + 1, k * 2, -3]
      data ys: *[4]u32 = [sizeof(u16), k + 1, 1 << 3, ~0]
      data tt: *[2][2]u32 = [[sizeof(u64), k * 2], [~0, 3]]
      data fs: *[2]f32 = [1.0 / 4, k * 0.5]
      func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
      func gen(comptime T: type) -> u32 {
        let m: *[2][2]u32 = &[[sizeof(T), 1], [2, sizeof(Pair(T, T))]]
        return m[0][0] * 100 + m[1][1]
      }
      export func list() -> i32 => xs[0] * 100 + xs[1] * 10 + xs[2]
      export func words() -> u32 => ys[0] * 1000 + ys[1] * 100 + ys[2]
      export func all() -> u32 => ys[3]
      export func table() -> u32 => tt[0][0] * 100 + tt[0][1] * 10 + tt[1][1]
      export func ones() -> u32 => tt[1][0]
      export func floats() -> f32 => fs[0] + fs[1]
      export func generic() -> u32 => gen(u16) * 1000 + gen(u64)
    `)
    expect([f.list(), f.words(), (f.all() as number) >>> 0, f.table(), (f.ones() as number) >>> 0, f.floats(), f.generic()])
      .toEqual([277, 2508, 0xffffffff, 883, 0xffffffff, 2.25, 204816])
  })

  test('the name of other data in a field is its address, and for a slice its length', async () => {
    const f = await run(`
      type Ref = (p: *[3]i32, k: u32)
      type View = (s: []i32, k: u32)
      data ones: *[3]i32 = [1, 1, 1]
      data twos: *[3]i32 = [2, 2, 2]
      data refs: *[2]Ref = [(ones, 5), Ref(twos, 6)]
      data views: *[1]View = [(twos, 7)]
      data names: [][]i32 = [ones, twos]
      export func a() -> u32 => (refs[0].p as u32) * 1000 + refs[0].k
      export func b() -> u32 => (refs[1].p as u32) * 1000 + refs[1].k
      export func c() -> i32 => refs[1].p[2] * 100 + (views[0].s[1] ?? 0) * 10 + (views[0].s.len as i32)
      export func d() -> u32 => (ones as u32) * 1000 + (twos as u32)
      export func e() -> i32 => if let s = names[1] { (s[0] ?? 0) * 10 + (s.len as i32) } else { 0 }
      export func local() -> i32 {
        let r: *[1]Ref = &[(twos, 9)]
        return r[0].p[0] * 10 + (r[0].k as i32)
      }
    `)
    const [ones, twos] = [Math.floor((f.d() as number) / 1000), (f.d() as number) % 1000]
    expect([f.a(), f.b(), f.c(), f.e(), f.local()]).toEqual([ones * 1000 + 5, twos * 1000 + 6, 223, 23, 29])
  })

  test('a repeat count written as a constant expression is its value', async () => {
    // The data packer threw "RepeatExpr count must be an int literal", and a
    // repeat in registers had no values.
    const { f, g } = await run(`
      def k = 4
      data a = mut [0:u8; k]
      data b: *[4]u8 = [1; 2 + 2]
      export func f() -> u32 => a.len * 10 + (b[3] as u32)
      export func g(x: i32) -> i32 {
        let v: [4]i32 = [x; k]
        let p: *[4]i32 = &[x + 1; 2 * 2]
        return v[3] * 10 + p[3]
      }
    `)
    expect([f(), g(5)]).toEqual([41, 56])
  })

  test('a repeat whose element is a slice is that many slices', async () => {
    // The data packer threw "Expected ArrayExpr for separate brackets, got
    // RepeatExpr" for these on 0.2.1.
    const { counts, local } = await run(`
      data d: [][]u8 = [[1; 2]; 3]
      data e: *[3][]u8 = [[1, 2]; 3]
      data f: [][]u8 = ["ab"; 3]
      export func counts() -> u32 => d.len * 1000 + (d[2] ?? "").len * 100 + (e[1].len) * 10 + f.len
      export func local(n: u32) -> u32 {
        let x: []u8 = "abc"
        let a: *[3][]u8 = &[x; 3]
        let s: [][]u8 = &[x; 2]
        return a[2].len * 100 + s.len * 10 + (if let r = s[n] { r.len } else { 0 })
      }
    `)
    expect([counts(), local(1), local(5)]).toEqual([3223, 323, 320])
  })

  test('a literal with values only known at run time is a cell of its own', async () => {
    const { two } = await run(`
      export func two(x: i32, y: i32) -> i32 {
        let a: *[2]i32 = &[x, 2]
        let b: *[2]i32 = &[y, 2]
        let c: *[2]i32 = &[1 + 1, 2]
        return a[0] * 100 + b[0] * 10 + c[0]
      }
    `)
    expect(two(3, 4)).toBe(342)
  })

  test('an element of an array of pointers given a literal is the address of that literal', async () => {
    // Each was laid out in place, as if the type were *[2][2]i32: pa[1][0]
    // read 167772160, and a run-time element was stored past the cell.
    const f = await run(`
      data ones: *[3]i32 = [1, 1, 1]
      data pa: *[2]*[2]i32 = [[1, 2], [3, 4]]
      data pn: *[2]*[3]i32 = [ones, [7, 1 + 1, 9]]
      data ps: *[2][*]u8 = ["ab", "cd"]
      data pm: *[2]*mut [2]i32 = [mut [1, 2], mut [1, 2]]
      export func a() -> i32 => pa[0][1] * 10 + pa[1][0]
      export func b() -> i32 => pn[0][2] * 100 + pn[1][1] * 10 + pn[1][2]
      export func c() -> u8 => ps[1][1]
      export func d() -> i32 {
        pm[0][0] = 9
        return pm[1][0] * 10 + pa[0][0]
      }
      export func e(x: *[2]i32) -> i32 {
        let p: *[3]*[2]u8 = &["AB", [7; 2], "CD"]
        let q: *[2]*[2]i32 = &[[5, 6], x]
        return (p[2][1] as i32) * 1000 + (p[1][0] as i32) * 100 + q[0][1] * 10 + q[1][0]
      }
      export func pa1() -> *[2]i32 => pa[1]
    `)
    const pa1 = f.pa1() as number
    expect([f.a(), f.b(), f.c(), f.d(), f.e(pa1)]).toEqual([23, 129, 100, 11, 68000 + 700 + 60 + 3])
  })

  test('a parameter named like data is not that data', async () => {
    // The values of a literal are worked out at the end of the function,
    // when its names are out of scope: these read as the module's data.
    // (A binding cannot be named like data: see checker.test.)
    const f = await run(`
      type R = (p: *[3]i32, n: u32)
      data ones: *[3]i32 = [1, 1, 1]
      data twos: *[3]i32 = [2, 2, 2]
      data many: [][]i32 = [twos, twos]
      func param(ones: *[3]i32) -> i32 {
        let held: *[1]*[3]i32 = &[ones]
        let r: *[1]R = &[(ones, 1)]
        return held[0][0] * 10 + r[0].p[1]
      }
      func binding(o: ?*[3]i32) -> i32 {
        if let one = o {
          let held: *[1]*[3]i32 = &[one]
          return held[0][2]
        }
        return 0
      }
      func slices(ones: []i32) -> u32 {
        let held: [][]i32 = &[ones, ones]
        return if let r = held[1] { r.len } else { 0 }
      }
      export func a() -> i32 => param(twos)
      export func b() -> i32 => binding(twos)
      export func c() -> u32 => slices(twos[0..2])
      export func d() -> i32 {
        let t: i32 = 0
        for one in many {
          let held: [][]i32 = &[one]
          t = t + (if let r = held[0] { r[0] ?? 0 } else { 0 })
        }
        return t
      }
    `)
    expect([f.a(), f.b(), f.c(), f.d()]).toEqual([22, 2, 2, 4])
  })
})

describe('data larger than memory', () => {
  test('is an error, not addresses past what an i32 holds', () => {
    // Zeros cost nothing to lay out, so nothing stopped data that no wasm
    // memory holds: c's address was written as (i32.const 5000000008).
    expect(() => modWat('data a = mut [0:u8; 3000000000]\ndata b = mut [0:u8; 2000000000]\ndata c = [7:u8, 8]')).toThrow(
      'the data takes 5000000010 bytes of memory, more than the 4294967296 (4 GiB) a wasm memory can hold',
    )
    // 4 GiB to the byte is what a memory holds.
    expect(modWat('data a = mut [0:u8; 4294967287]\ndata c = [7:u8]\nexport func f() -> u8 => c[0]')).toContain('(memory 65536)')
  })
})

describe('a value in memory', () => {
  test('is not counted out in registers to reach a member of it', () => {
    // p.a[1] is an array in memory, 2^29 values were it held: working out which
    // of them p.a[1][0] would be ran out of memory, where it is only an address.
    const at = Array.from({ length: 30 }, (_, i) => (i % 2 ? '[0]' : '[1]')).join('')
    const wat = modWat(`type S = (b: u8, a: ${'[2]'.repeat(30)}u8)\nexport func f(p: *S) -> u8 => p.a${at}`)
    // b, then 1 at each even level: 1 + 2^29 + 2^27 + ... + 2^1
    expect(wat).toContain('(i32.load8_u offset=715827883 (local.get $p))')
  })
})

describe('a constant expression as the index of a value array', () => {
  // The checker proves the index of a value array with any constant, and
  // codegen picks the element by the value the checker worked out. Before,
  // only a literal was read here, and each of these threw in codegen.
  const twinOf = (source: string, constant: string) => {
    expect(modWat(source.replaceAll('INDEX', constant))).toBe(modWat(source.replaceAll('INDEX', '2')))
  }
  test('read from an array held in registers', () => {
    const f = 'export func f(x: f64) -> f64 {\n  let v: [3]f64 = [x, 2.0, x * 3.0]\n  return v[INDEX]\n}'
    expect(modWat(f.replace('INDEX', '1 + 1'))).toContain('(local.get $v_2)')
    for (const index of ['1 + 1', '(2)', '((2))', '3 - 1', '2:u32', 'k - 1', 'two', 'sizeof(u16)']) {
      twinOf(`def k = 3\n${f}\ndef two = 2`, index)
    }
  })
  test('a field of a struct in registers and in memory', () => {
    twinOf('type Buf = (len: u32, items: [3]u8)\nexport func f(b: Buf) -> u8 => b.items[INDEX]', '1 + 1')
    twinOf('type Buf = (len: u32, items: [3]u8)\nexport func f(b: *Buf) -> u8 => b.items[INDEX]', '1 + 1')
    twinOf('type Buf = (len: u32, items: [3]u8)\ndata held: *Buf = (3, [1, 2, 3])\nexport func f() -> u8 => held.items[INDEX]', '(2)')
  })
  test('a store', () => {
    twinOf('export func f() -> u32 {\n  let w: [3]u32 = [1, 2, 3]\n  w[INDEX] = 7\n  return w[2]\n}', '1 + 1')
    twinOf('type Buf = (len: u32, items: [3]u8)\nexport func f(b: *mut Buf) { b.items[INDEX] = 9 }', '1 + 1')
  })
})

describe('the functions and exports of tests', () => {
  // Each test is a function exported as test: and its name, which no export
  // of the module can begin with, and its function and those it declares
  // have names in the WAT that no function of the module can have.
  const runTests = async (source: string, others?: Record<string, string>) => (await import('./test-utils')).runTestsOfSource(source, others)

  test('constants given to a float are computed as floats: -(1 / 2) as an f64 is -0.5, -(1 % 2) the integer', async () => {
    expect(await runTests(`
func negz() -> f64 => -(1 / 2)
func rem() -> f64 => -(1 % 2)
test "plus zero" { assert negz() == -0.5 && rem() == -1.0 }
`)).toEqual({ ran: ['plus zero'], failed: [] })
  })

  test('a name a wide tuple value gives is its field\'s type, as if written', async () => {
    expect(await runTests(`
func pair(x: u128) -> (u128, u8) => (x, 0)
func f(x: u128) -> u256 {
  let (t, _) = pair(x)
  t += x
  return t
}
test "wide" { assert f((1 as u128) << 127) == 0 }
`)).toEqual({ ran: ['wide'], failed: [] })
  })

  test('a tuple literal with names taken apart by position gives inferred variables', async () => {
    expect(await runTests(`
func f(x: u8) -> i32 {
  let (t, _) = (n: x, m: 1)
  t += x
  return t
}
test "named" { assert f(200) == 400 }
`)).toEqual({ ran: ['named'], failed: [] })
  })

  test('inferred variables through explicit type arguments, mixed patterns, if elements and copies', async () => {
    expect(await runTests(`
func id(comptime T: type, v: T) -> T => v
func explicit(x: u8) -> i32 {
  let t = x
  t += x
  return id(i32, t)
}
func parts(p: (n: u8, k: u8)) -> i32 {
  let (n:, k) = p
  n += k
  return n
}
func element(x: u8) -> i32 {
  let a = x
  a += x
  let xs: [1]i32 = [if x > 0 { a } else { x }]
  return xs[0]
}
func narrow(v: u8) -> u8 => v
func copy() -> i32 {
  let a = 200
  narrow(a)
  let b = a
  b += a
  return b as i32
}
test "explicit" { assert explicit(200) == 400 }
test "parts" { assert parts((200, 200)) == 144 }
test "element" { assert element(200) == 400 }
test "copy" { assert copy() == 144 }
`)).toEqual({ ran: ['explicit', 'parts', 'element', 'copy'], failed: [] })
  })

  test('a tuple literal with names taken apart by name, and a copy in a pattern assignment', async () => {
    expect(await runTests(`
func named(x: u8) -> i32 {
  let (t:, y:) = (t: x, y: 1)
  t += x
  return t
}
func copied(x: u8) -> i32 {
  let a = 1
  let b = x
  (a, _) = (b, 0)
  b += x
  return b as i32
}
test "named" { assert named(200) == 400 }
test "copied" { assert copied(200) == 144 }
`)).toEqual({ ran: ['named', 'copied'], failed: [] })
  })

  test('typed and untyped targets of a tuple, operands through an if, and a typed constant in parentheses', async () => {
    expect(await runTests(`
func typed(x: u8) -> i32 {
  let t = x
  t += x
  let n: i32 = 0
  (n, _) = (t, 0)
  return n
}
func operand(x: u8) -> i32 {
  let t = x
  t += x
  let v: i32 = 0
  v += if x == 0 { t } else { t }
  return v
}
func paren() -> u32 {
  let (t, _) = ((200 as u8), 0)
  t += 100
  return t as u32
}
func empty() -> (xs: [0]*u8) {}
test "typed" { assert typed(200) == 400 }
test "operand" { assert operand(200) == 400 }
test "paren" { assert paren() == 44 }
`)).toEqual({ ran: ['typed', 'operand', 'paren'], failed: [] })
  })

  // As if written (3.3): an inferred u8 counter is a u8, and wraps as
  // `let c: u8 = 0` does; a cycle of variables a u32 flows into is a u32
  test('an inferred variable computes in the type it is solved to', async () => {
    expect(await runTests(`
func counted(x: u8) -> bool {
  let c = 0
  for i in 300 { c += 1 }
  return c > x
}
func written(x: u8) -> bool {
  let c: u8 = 0
  for i in 300 { c += 1 }
  return c > x
}
func search(n: u32) -> u32 {
  let lo = 0
  let hi = n
  while lo < hi {
    let mid = lo + (hi - lo) / 2
    if mid < 5 { lo = mid + 1 } else { hi = mid }
  }
  return lo
}
test "wraps" {
  assert !counted(50)
  assert counted(43)
  assert counted(50) == written(50)
}
test "search" { assert search(4000000000) == 5 }
`)).toEqual({ ran: ['wraps', 'search'], failed: [] })
  })

  test('a value that holds the variable itself is no bound on it', async () => {
    expect(await runTests(`
func m64(x: u64) -> u64 => x
func a(c: bool) -> f64 {
  let v = 7
  v = if c { v } else { 1 }
  v /= 2
  return v
}
func b() -> f64 {
  let v = 7
  v += v * 0
  v /= 2
  return v
}
func n() -> f64 {
  let v = 7
  v = -v
  v /= 2
  return v
}
func d() -> u64 {
  let v = 200
  v += v * v
  return v
}
func e(c: bool) -> u64 {
  let v = 7
  v = if c { 7 } else { v }
  return v
}
func f(p: u32) -> u64 {
  let v = 200
  v += v + p
  return m64(v)
}
test "self" {
  assert a(true) == 3.5
  assert a(false) == 0.5
  assert b() == 3.5
  assert n() == -3.5
  assert d() == 40200
  assert e(false) == 7
  assert f(1) == 401
}
`)).toEqual({ ran: ['self'], failed: [] })
  })

  test('a typed constant in a tuple let or pattern assignment keeps its own type', async () => {
    expect(await runTests(`
type P = (a: u64, b: u64)
func size(comptime T: type, x: T) -> u32 => sizeof(T)
func a(x: u8) -> u32 {
  let (n, m) = (sizeof(P), x)
  return size(n)
}
func b(x: u8) -> u32 {
  let (n:, m:) = (n: sizeof(P) + 1, m: x)
  return size(n)
}
func c(arr: *[4]u8, x: u8) -> u32 {
  let (n, m) = (arr.len, x)
  return size(n)
}
func d(x: u8) -> u32 {
  let n = 0
  let m = x
  (n, m) = (sizeof(P), x)
  return size(n)
}
func e(x: u8) -> u32 {
  let i = 0
  i = i + sizeof(P)
  return size(i)
}
func f(x: u8) -> u64 {
  let n = 0
  let m = x
  (n, m) = (5, x)
  return n
}
test "typed constants" {
  assert a(1) == 4
  assert b(1) == 4
  assert d(1) == 4
  assert e(1) == 4
  assert f(1) == 5
}
`)).toEqual({ ran: ['typed constants'], failed: [] })
  })

  test('receivers fixed with solved types, tuple lets widened to i64 and f64, operands, i = i + 1', async () => {
    expect(await runTests(`
func size(comptime T: type, x: T) -> u32 => sizeof(T)
func receiver(a: u16) -> u32 {
  let w = 0
  w += a
  let v = w + 1
  return v.size()
}
func t1(x: u8) -> i64 {
  let (t, u) = (x, x)
  return t
}
func t2(x: u8) -> f64 {
  let (t, u) = (7 / 2, x)
  return t
}
func t3(x: f32) -> f64 {
  let (t:, u:) = (t: x, u: 1)
  return t
}
func t4(x: u8) -> i64 {
  let t = x
  let u = x
  (t, u) = (x, x)
  return t
}
func t5(x: u8) -> i64 {
  let (p, w) = ((x, x), x)
  return w
}
func ord1(n: u32) -> u32 {
  let total = 0
  let i = 0
  while true {
    total += i
    if i >= n { break }
    i += 1
  }
  return total
}
func ord2(n: u32) -> u32 {
  let total = 0
  let i = 0
  while true {
    if i >= n { break }
    total += i
    i += 1
  }
  return total
}
func inc(n: u64) -> u64 {
  let i = 0
  while i < n { i = i + 1 }
  return i
}
test "receiver" { assert receiver(1) == 2 }
test "tuples" {
  assert t1(200) == 200
  assert t2(5) == 3.5
  assert t3(1.5) == 1.5
  assert t4(7) == 7
  assert t5(9) == 9
}
test "operands" {
  assert ord1(3) == 6
  assert ord2(3) == 3
  assert inc(5) == 5
}
`)).toEqual({ ran: ['receiver', 'tuples', 'operands'], failed: [] })
  })

  test('a part by name of a tuple value is its field\'s type', async () => {
    expect(await runTests(`
func f(p: (n: u8, k: u8)) -> i32 {
  let (n:, k:) = p
  n += k
  return n
}
test "fields" { assert f((200, 200)) == 144 }
`)).toEqual({ ran: ['fields'], failed: [] })
  })

  test('a field of a tuple value is not widened: the name wraps in its field\'s type', async () => {
    expect(await runTests(`
func pair(x: u8) -> (u8, u32) => (x, 1)
func f(x: u8) -> i64 {
  let (t, w) = pair(x)
  t += x
  w += 1
  let a: i64 = t
  let b: i64 = w
  return a + b
}
test "wide" { assert f(200) == 146 }
`)).toEqual({ ran: ['wide'], failed: [] })
  })

  test('a module function or export named as the test build names a test', async () => {
    expect(await runTests(`
      func test_xor() -> u32 => 1
      export func test_and() -> u32 => 2
      export "test_or" func g() -> u32 => 3
      func test_a_b() -> u32 => 4
      import "env" "test_host" func test_host() -> u32
      func test_two(x: u64) -> u32 => 6
      func test_id(comptime T: type, x: T) -> T => x
      test "xor" { assert test_xor() == 1 }
      test "and" { assert test_and() == 2 }
      test "or" { assert g() == 3 }
      test "a b" { assert test_a_b() == 4 }
      test "host" { assert test_two(5:u64) == 6 }
      test "two" { assert test_id(u8, 7) == 7 }
    `)).toEqual({ ran: ['xor', 'and', 'or', 'a b', 'host', 'two'], failed: [] })
  })

  test('the functions tests declare are told apart, whatever the names of the tests', async () => {
    // test "a" with b_f, test "a_b" with f; a group and a test of one name;
    // a nested test that declares a function of its own.
    expect(await runTests(`
      test "a" {
        func b_f() -> u32 => 1
        assert b_f() == 1
      }
      test "a_b" {
        func f() -> u32 => 2
        assert f() == 2
      }
      test "g" {
        func h() -> u32 => 3
        test "inner" {
          func hi() -> u32 => 3
        }
        test "x" { assert h() == 3 }
      }
      test "g" {
        func h() -> u32 => 3
        assert h() == 3
      }
    `)).toEqual({ ran: ['a', 'a_b', 'g > inner', 'g > x', 'g'], failed: [] })
  })

  test('what tests import is told apart from the module and from other tests', async () => {
    // A host function or global a test imports is named in the WAT under
    // the test, beside the same import in another test or group; a global's
    // parts are named apart, as a module global's are. A function a test
    // imports from another module is that module's, whatever the test calls
    // it, and leaves the module's function of its name there to the module.
    const lib = 'export func one() -> u32 => 1\nexport global five: u32 = 5\n'
    expect(await runTests(`
      func f() -> u32 => 2
      func one() -> u32 => 3
      export func g() -> u32 => f() + one()
      test "a" {
        import "env" "f" func hf() -> u32
        import "env" "p" global p: (x: u32, y: u32)
        import "env" "p_x" global p_x: u32
        assert g() == 5
        assert p.x == 0 && p_x == 0
      }
      test "b" {
        import "env" "f" func hf() -> u32
        import "env" "p" global p: (x: u32, y: u32)
        assert p.y == 0
      }
      test "c" {
        import "env" "f" func hf() -> u32
        test "x" { assert true }
        test "y" { assert hf() == 0 }
      }
      test "d" {
        import "./lib" ( "one" func lone() -> u32 )
        assert lone() == 1
        assert g() == 5
      }
      test "e" {
        import "./lib" (
          "one" func uno() -> u32
          "five" global five: u32
        )
        assert uno() == 1 && five == 5
      }
    `, { 'lib.ents': lib })).toEqual({ ran: ['a', 'b', 'c > x', 'c > y', 'd', 'e'], failed: ['c > y'] })
  })

  // Two tests that import two modules' generics under one name call each
  // their own, also a generic type's
  test('two tests import two modules\' generics under one name', async () => {
    const a = 'export func pick(comptime T: num, x: T) -> T => x + 1\nexport func Pair(comptime T: type) -> type => (a: T, b: T)\n'
    const b = 'export func pick(comptime T: num, x: T) -> T => x + 2\nexport func Pair(comptime T: type) -> type => (a: T, b: T, c: T)\n'
    expect(await runTests(`
      export func m() -> u32 => 0
      test "a" {
        import "./a" ( "pick" func f(comptime T: num, x: T) -> T "Pair" func P(comptime T: type) -> type )
        let p: P(u32) = (1, 2)
        assert f(u32, p.b) == 3
      }
      test "b" {
        import "./b" ( "pick" func f(comptime T: num, x: T) -> T "Pair" func P(comptime T: type) -> type )
        let p: P(u32) = (1, 2, 3)
        assert f(u32, p.c) == 5
      }
    `, { 'a.ents': a, 'b.ents': b })).toEqual({ ran: ['a', 'b'], failed: [] })
  })

  // A set of a test's imported globals writes each one, by position and by
  // name (a binding's own place says which it is)
  test('a set of the globals a test imports writes them', async () => {
    const lib = 'export global ga: u32 = 0\nexport global gb: u32 = 0\nexport func sum() -> u32 => ga * 10 + gb\n'
    expect(await runTests(`
      export func m() -> u32 => 0
      test "by position" {
        import "./lib" ( "ga" global a: u32 "gb" global b: u32 "sum" func sum() -> u32 )
        (a, b) = (1, 2)
        assert a == 1 && b == 2 && sum() == 12
      }
      test "by name" {
        import "./lib" ( "ga" global a: u32 "gb" global b: u32 "sum" func sum() -> u32 )
        (x: a, y: b) = (x: 3, y: 4)
        assert sum() == 34
      }
    `, { 'lib.ents': lib })).toEqual({ ran: ['by position', 'by name'], failed: [] })
  })

  test('the test build exports each test as test: and its name', async () => {
    const { mkdtemp, writeFile, rm } = await import('fs/promises')
    const { tmpdir } = await import('os')
    const { join } = await import('path')
    const { loadModule } = await import('./loader')
    const { typecheckProgram } = await import('./checker')
    const { programToWatWithTests } = await import('./codegen')
    const dir = await mkdtemp(join(tmpdir(), 'ents-'))
    try {
      const file = join(dir, 'names.ents')
      await writeFile(file, 'export func f() -> u32 => 1\ntest "a square" { assert true }\ntest "rectangles" {\n  test "one row" { assert true }\n}\ntest "a-z" { assert true }\ntest "two\\nlines" { assert true }\ntest "\u{1F600}" { assert true }\n')
      const load = await loadModule(file, { includeTests: true })
      const check = typecheckProgram(load.modules, file, { includeTests: true })
      const { wat, testExports, testTitles } = programToWatWithTests(load.modules, check.results, file)
      // A character is a code point, and a line end in a name ends no line of the WAT.
      expect(testExports).toEqual(['test:a_square', 'test:rectangles__one_row', 'test:a_z', 'test:two_lines', 'test:_'])
      expect(testTitles).toEqual(['a square', 'rectangles > one row', 'a-z', 'two\nlines', '\u{1F600}'])
      // A host that runs the tests itself finds them in the order to run them.
      const { wasmOfWat } = await import('./test-utils')
      const exported = WebAssembly.Module.exports(await WebAssembly.compile(await wasmOfWat(wat))).map((e) => e.name)
      expect(exported.filter((name) => name.startsWith('test:'))).toEqual(testExports)
      expect(exported).toContain('f')
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // Tests of two files that share a name are told apart by the later's file
  // (#269)
  test('a build of two files\' tests exports each test once', async () => {
    const { mkdtemp, writeFile, rm } = await import('fs/promises')
    const { tmpdir } = await import('os')
    const { join } = await import('path')
    const { loadModule } = await import('./loader')
    const { typecheckProgram } = await import('./checker')
    const { programToWatWithTests } = await import('./codegen')
    const { wasmOfWat } = await import('./test-utils')
    const dir = await mkdtemp(join(tmpdir(), 'ents-'))
    try {
      const lib = join(dir, 'lib.ents')
      const main = join(dir, 'main.ents')
      await writeFile(lib, 'export func one() -> i32 => 1\ntest "t" {\n  assert one() == 1\n}\n')
      await writeFile(main, 'import "./lib" "one" func one() -> i32\nexport func two() -> i32 => one() + 1\ntest "t" {\n  assert two() == 2\n}\n')
      const load = await loadModule(main, { includeTests: true })
      const check = typecheckProgram(load.modules, main, { includeTests: true })
      expect(check.errors).toEqual([])
      const { wat, testExports } = programToWatWithTests(load.modules, check.results, main, [main, lib])
      expect(testExports).toEqual(['test:t', 'test:lib_ents:t'])
      const exported = WebAssembly.Module.exports(await WebAssembly.compile(await wasmOfWat(wat))).map((e) => e.name)
      expect(exported.filter((name) => name.startsWith('test:'))).toEqual(testExports)
    } finally {
      await rm(dir, { recursive: true })
    }
  })

  // A source file that only an imported module's tests import is no part of
  // the importer's test build (#276)
  test('a file only another module\'s tests import is left out of the test build', async () => {
    const src = 'memory 1\nimport "env" "only_src" func only_src() -> u32\nexport func g(x: u32) -> u32 => x * 3\n'
    const lib = 'export func lib_use(x: u32) -> u32 => x\ntest "lib t" {\n  import "./src.ents" ("g" func tri(x: u32) -> u32)\n  assert tri(2) == 6\n}\n'
    const main = 'export memory 1\nimport "./lib.ents" ("lib_use" func lib_use(x: u32) -> u32)\nexport func m(x: u32) -> u32 => lib_use(x)\ntest "main t" { assert m(1) == 1 }\n'
    const { runTestsOfSource } = await import('./test-utils')
    expect(await runTestsOfSource(main, { 'lib.ents': lib, 'src.ents': src })).toEqual({ ran: ['main t'], failed: [] })
    const { mkdtemp, writeFile, rm } = await import('fs/promises')
    const { tmpdir } = await import('os')
    const { join } = await import('path')
    const { loadModule } = await import('./loader')
    const { typecheckProgram } = await import('./checker')
    const { programToWatWithTests } = await import('./codegen')
    const dir = await mkdtemp(join(tmpdir(), 'ents-'))
    try {
      for (const [name, text] of [['src.ents', src.replace('memory 1\n', '')], ['lib.ents', lib], ['main.ents', main.replace('export memory 1\n', '')]]) await writeFile(join(dir, name), text)
      const path = join(dir, 'main.ents')
      const load = await loadModule(path, { includeTests: true })
      const check = typecheckProgram(load.modules, path, { includeTests: true })
      expect(check.errors).toEqual([])
      const { wat } = programToWatWithTests(load.modules, check.results, path)
      expect(wat).not.toContain('only_src')
      // The tests of lib itself still have it
      const libPath = join(dir, 'lib.ents')
      const libLoad = await loadModule(libPath, { includeTests: true })
      const libCheck = typecheckProgram(libLoad.modules, libPath, { includeTests: true })
      expect(programToWatWithTests(libLoad.modules, libCheck.results, libPath).wat).toContain('only_src')
      // A file whose tests are built is in the build, also where only
      // another module's tests import it
      await writeFile(join(dir, 'src.ents'), `${src.replace('memory 1\n', '')}test "src t" { assert g(1) == 3 }\n`)
      const both = await loadModule(path, { includeTests: true })
      const bothCheck = typecheckProgram(both.modules, path, { includeTests: true })
      const built = programToWatWithTests(both.modules, bothCheck.results, path, [path, join(dir, 'src.ents')])
      expect(built.testExports).toEqual(['test:main_t', 'test:src_t'])
      const { wasmOfWat } = await import('./test-utils')
      const exported = WebAssembly.Module.exports(await WebAssembly.compile(await wasmOfWat(built.wat))).map((e) => e.name)
      expect(exported.filter((name) => name.startsWith('test:'))).toEqual(built.testExports)
    } finally {
      await rm(dir, { recursive: true })
    }
  })
})

describe('the length of an array literal', () => {
  const runTests = async (source: string) => (await import('./test-utils')).runTestsOfSource(source)

  test('of constants, variables and constructors is a constant wherever one is asked for, and nothing of the literal is compiled', async () => {
    const result = await runTests(`
      type P = (a: u32, b: u32)
      def n = [1, 2].len
      def m = [0:u8; 8].len
      global g: u32 = [1, 2, 3].len
      global h: u32 = ([0:u8; 5]).len
      data buf: *[[7, 7].len]u8 = [1, 2]
      export func big() -> u32 => [0:u8; 60000].len
      export func f(x: u32) -> u32 => n + m + g + h + buf.len + [x, x, x].len + [P(1, 2), P(x, x)].len
      test "lengths" {
        assert f(9) == 2 + 8 + 3 + 5 + 2 + 3 + 2
        assert big() == 60000
      }
    `)
    expect(result.failed).toEqual([])
    expect(result.ran).toEqual(['lengths'])
  })
})

// The data is in the memory when the module starts (7.3, #53): a minimum too
// small for it is an error at the memory declaration where it is built.
describe('memory sizes', () => {
  test('a minimum too small for the data is an error at the declaration', () => {
    const source = 'export func f() -> u8 => big[0]\nmemory 1\ndata big = mut [1:u8; 70000]\n'
    let error: unknown = null
    try {
      modWat(source)
    } catch (e) {
      error = e
    }
    expect(error).toBeInstanceOf(BuildError)
    expect((error as BuildError).message).toBe('memory minimum 1 is too small for the data: it ends at 70008 bytes, which needs 2 pages')
    expect((error as BuildError).offset).toBe(source.indexOf('memory'))
    expect(modWat(source.replace('memory 1', 'memory 2'))).toContain('(memory 2)')
  })
})

// Reference 11.4: a constant offset is the instruction's offset= immediate
// (#158), for a field read or written by itself as for a whole struct.
test('a field read or written through a pointer is at its offset= immediate', () => {
  const wat = modWat(`type Point = (x: f32, y: f32)
type Rect = (a: Point, b: Point)
export func get(p: *Point) -> f32 => p.y
export func put(p: *mut Point, v: f32) { p.y = v }
export func bump(p: *mut Point, v: f32) { p.y += v }
export func corner(r: *Rect) -> Point => r.b
export func at(xs: *[4]Point, i: u32#4) -> f32 => xs[i].y`)
  expect(wat).toContain('(f32.load offset=4 (local.get $p))')
  expect(wat).toContain('(f32.store offset=4 (local.get $p) (local.get $v))')
  expect(wat).toContain('(f32.load offset=8 (local.get $r)) (f32.load offset=12 (local.get $r))')
  expect(wat).toContain('(f32.load offset=4 (i32.add (local.get $xs) (i32.mul (local.get $i) (i32.const 8))))')
  expect(wat).not.toContain('(i32.const 4))')
})

// Each kind of value at a field's offset is read and written there, whatever
// it is written from: a wide integer from a call, which its store helper
// takes whole, a fixed array, a struct held by value, a slice, an enum.
test('every kind of field through a pointer is read and written at its offset', async () => {
  const { f } = await run(`
type Inner = (a: u16, b: u32)
enum E { A, B(v: u32) }
type P = (x: u64, y: u128, arr: [3]u8, s: Inner, sl: []u8, e: E, z: u32)
data cell = mut [0:u8; 128]
data text = "hey"
func get() -> u128 => 0x112233445566778899aabbccddeeff00
func wide(n: u64) -> u128 => (n as u128) << 64
export func f() -> bool {
  let p = cell as *mut P
  p.x = 7
  p.z = 9
  p.y = get()
  if p.x != 7 || p.y != get() { return false }
  p.y = wide(3)
  p.y += 1
  if p.x != 7 || p.y != wide(3) + 1 { return false }
  p.arr = [1, 2, 3]
  p.s = (a: 4, b: 5)
  p.sl = text
  p.e = B(6)
  let arr = p.arr
  let s = p.s
  if arr[2] != 3 || s.a != 4 || s.b != 5 || p.sl.len != 3 || p.x != 7 || p.z != 9 { return false }
  return if let B(v) = p.e { v == 6 } else { false }
}
`)
  expect(f()).toBe(1)
})

// Reference 11.4: the address and a field's offset are added without
// wrapping, so a field past the end of a 32-bit address traps. So does a wide
// integer stored whole from a call, which is not given to its store helper at
// an address that an add would wrap to 0.
test('a field past the end of a 32-bit address traps, a wide one from a call too', async () => {
  const { put, put_wide, get_wide } = await run(`
type P = (x: u64, y: u128, z: u32)
data cell = mut [0:u8; 32]
func get() -> u128 => 5
export func put(p: *mut P) { p.z = 1 }
export func put_wide(p: *mut P) { p.y = get() }
export func get_wide(p: *P) -> bool => p.y == 5
`)
  const top = 0xfffffff8 | 0
  expect(() => put(top)).toThrow()
  expect(() => put_wide(top)).toThrow()
  expect(() => get_wide(top)).toThrow()
  expect(modWat('type P = (x: u64, y: u128)\nfunc get() -> u128 => 5\nexport func f(p: *mut P) { p.y = get() }')).not.toContain('(i32.const 8))')
})

describe('a let is seen to the end of its block (3.3)', () => {
  // After a block its name is the variable before it.
  test('a later variable of its name is that one, after every kind of block', async () => {
    const source = `func f(c: bool, p: ?*i64, n: u32) -> i32 {
  if c { let x: i64 = 5 } elif n > 2 { let x: f64 = 1.5 } else { let x: i64 = 6 }
  if let v = p { let x: i64 = v.* }
  if n == 0 { let x: i64 = 1 } elif n == 1 { let x: f32 = 2.0 }
  for i in n { let x: i64 = i as i64 }
  while n > 100 { let x: i64 = 2 }
  let y = if c {
    let x: i64 = 7
    x as i32
  } else { 0 }
  let x: i32 = 3
  return x + y
}
test "x is the i32" { assert f(true, &9, 3) == 10 && f(false, none, 0) == 3 }`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['x is the i32'], failed: [] })
  })

  // A repeated value is computed for each element: a let in it starts again
  // for each, in registers and laid out in memory alike.
  test('a let in a repeated value starts again for each element', async () => {
    const value = `if true {
    let x: u32 = 0
    x += 1
    x
  } else { 0 }`
    const source = `func f() -> [3]u32 => [${value}; 3]
func g() -> *[3]u32 => &[${value}; 3]
test "each is 1" {
  let a = f()
  let p = g()
  assert a[0] == 1 && a[1] == 1 && a[2] == 1
  assert p[0] == 1 && p[1] == 1 && p[2] == 1
}`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['each is 1'], failed: [] })
  })

  // What a block's lets declare is taken back at its end with work that
  // grows with the block and not with the function: the checker hands on and
  // codegen puts back a few names for each block, however many came before.
  test('the names of many blocks are taken back in linear work', () => {
    // The work of compiling `body` in a function: names handed on and
    // scopes walked at blocks' ends, names put back, local names tried
    const work = (body: string) => {
      const before = [checkerWork.ended + checkerWork.walked, blockWork.restored, blockWork.probes]
      watOfSource(`export func f(c: bool) -> u32 {\n${body}\n  return 0\n}\n`)
      return [checkerWork.ended + checkerWork.walked, blockWork.restored, blockWork.probes].map((w, k) => w - before[k])
    }
    const linear = (body: (n: number) => string, small: number) => {
      const [a, b] = [work(body(small)), work(body(4 * small))]
      for (const k of [0, 1, 2]) {
        expect(a[k]).toBeGreaterThan(0)
        expect(b[k]).toBeLessThanOrEqual(4 * a[k] + 8)
      }
    }
    // Siblings, each with a name of its own
    linear((n) => Array.from({ length: n }, (_, k) => `  if c { let v${k}: u32 = ${k} }`).join('\n'), 500)
    // Siblings that each declare a variable of one name: a variable of its
    // own each, with locals of its own (#369)
    linear((n) => Array.from({ length: n }, () => `  if c { let x: u32 = 0 }`).join('\n'), 500)
    // Nested, each block inside the one before
    linear((n) => `${Array.from({ length: n }, (_, k) => `if c { let v${k}: u32 = ${k}`).join('\n')}\n${'}'.repeat(n)}`, 20)
    // Nested, declaring nothing but the innermost (#370)
    linear((n) => `${'if c { '.repeat(n)}let v: u32 = 1${' }'.repeat(n)}`, 20)
  })

  // A let starts again each time it is reached: in a loop's condition too,
  // which runs on every pass.
  test('a let in a while condition starts again on every pass', async () => {
    const source = `func f() -> u32 {
  let n: u32 = 0
  while if true {
    let x: u32 = 0
    x += 1
    x == 1
  } else { false } {
    n += 1
    if n == 5 { break }
  }
  return n
}
test "five passes" { assert f() == 5 }`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['five passes'], failed: [] })
  })
})
