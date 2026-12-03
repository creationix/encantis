// if comptime: an if or elif whose condition is a `comptime` expression is
// decided when the program is compiled. The rules are section 8.9 of
// docs/encantis.md ("Comptime Conditions"); these tests pin them one by one.

import { describe, expect, test } from 'bun:test'
import { parse } from './parser'
import { COMPTIME_ONLY_CONDITION, typecheck } from './checker'
import { hover, hoverText } from './queries'
import { runTestsOfSource, wasmOfSource, watOfSource } from './test-utils'

function check(source: string) {
  const parsed = parse(source)
  expect(parsed.errors.map((e) => e.message)).toEqual([])
  if (!parsed.module) throw new Error('no module')
  return { module: parsed.module, result: typecheck(parsed.module, { source }) }
}

const errorsOf = (source: string) => check(source).result.errors.map((e) => e.message)

const POW = `func pow(comptime e: u32, x: u64) -> u64 {
  if comptime e == 0 {
    return 1
  } else {
    return x * pow(e - 1, x)
  }
}
`

describe('if comptime', () => {
  test('comptime binds the whole condition', () => {
    const parsed = parse('def n = 1\ndef m = 2\nfunc f() -> u32 => if comptime n > 0 && m < 4 { 1 } else { 2 }\n')
    const decl = parsed.module?.decls[2] as unknown as { body: { expr: { condition: { kind: string; expr: { kind: string; op: string } } } } }
    const cond = decl.body.expr.condition
    expect(cond.kind).toBe('ComptimeExpr')
    expect(cond.expr).toMatchObject({ kind: 'BinaryExpr', op: '&&' })
  })

  test('in a generic, each instance has the branch it chose, so a recursion on a value parameter ends', async () => {
    const source = `${POW}export func cube(x: u64) -> u64 => pow(3, x)
test "cube" {
  assert cube(2) == 8
  assert pow(0, 9) == 1
}
`
    const { result } = check(source)
    expect(result.errors).toEqual([])
    expect(result.instances.map((i) => i.decl.ident).sort()).toEqual(['pow<0>', 'pow<1>', 'pow<2>', 'pow<3>'])
    expect(await runTestsOfSource(source)).toEqual({ ran: ['cube'], failed: [] })
  })

  test('an instance is the function written by hand with the branch it chose', async () => {
    const generic = `${POW}export func sq(x: u64) -> u64 => pow(2, x)\n`
    const byHand = `func pow_0(x: u64) -> u64 {
  return 1
}
func pow_1(x: u64) -> u64 {
  return x * pow_0(x)
}
func pow_2(x: u64) -> u64 {
  return x * pow_1(x)
}
export func sq(x: u64) -> u64 => pow_2(x)
`
    expect(Buffer.from(await wasmOfSource(generic)).equals(Buffer.from(await wasmOfSource(byHand)))).toBe(true)
  })

  test('outside a generic it is decided on defs, with elif and else, as a statement and as a value', async () => {
    const source = `def size = 64
def mode = 2
func shift() -> u32 => if comptime size == 32 { 5 } elif comptime size == 64 { 6 } else { 0 }
func tag(x: u32) -> u32 {
  if comptime mode == 1 {
    return x
  } elif comptime mode == 2 && size > 8 {
    return x + 100
  }
  return 0
}
test "decided" {
  assert shift() == 6
  assert tag(1) == 101
}
`
    expect(errorsOf(source)).toEqual([])
    expect(await runTestsOfSource(source)).toEqual({ ran: ['decided'], failed: [] })
  })

  test('with no branch chosen and no else, it is nothing', () => {
    const wat = watOfSource(`def debug = 0
global hits: u32 = 0
export func f(x: u32) -> u32 {
  if comptime debug != 0 {
    hits += 1
  }
  return x
}
`)
    expect(wat).not.toContain('global.set')
  })

  test('a chain mixes the two: run-time conditions before the comptime one that chooses stay an ordinary if, with it as their else', async () => {
    const mixed = `def wide = 1
export func f(x: u32) -> u32 => if x == 0 { 10 } elif comptime wide == 0 { 20 } elif x == 1 { 30 } elif comptime wide == 1 { 40 } elif x == 2 { 50 } else { 60 }
export func g(x: u32) -> u32 => if comptime wide == 0 { 1 } elif x > 5 { 2 } else { 3 }
test "mixed" {
  assert f(0) == 10
  assert f(1) == 30
  assert f(2) == 40
  assert g(9) == 2
  assert g(1) == 3
}
`
    const byHand = `export func f(x: u32) -> u32 => if x == 0 { 10 } elif x == 1 { 30 } else { 40 }
export func g(x: u32) -> u32 => if x > 5 { 2 } else { 3 }
`
    expect(errorsOf(mixed)).toEqual([])
    expect(await runTestsOfSource(mixed)).toEqual({ ran: ['mixed'], failed: [] })
    expect(Buffer.from(await wasmOfSource(mixed.slice(0, mixed.indexOf('test')))).equals(Buffer.from(await wasmOfSource(byHand)))).toBe(true)
  })

  test('a branch not chosen is not checked, and asks for no instance', () => {
    const { result } = check(`func width(comptime T: type) -> u32 => if comptime sizeof(T) == 8 { 64 } else { nope(T) }
export func a() -> u32 => width(u64)
`)
    expect(result.errors).toEqual([])
    expect(result.instances.map((i) => i.decl.ident)).toEqual(['width<u64>'])
  })

  test('the conditions: comparisons, && || !, sizeof and .len, computed exactly', () => {
    expect(errorsOf(`data table = [1:u8, 2, 3]
func f(comptime n: u32) -> u32 => if comptime !(n - 10 < 0) || (sizeof(u16) == 2 && table.len == 3) { 1 } else { 2 }
export func g() -> u32 => f(4)
`)).toEqual([])
    // n - 10 is -6, not a u32 that wrapped
    const wat = watOfSource(`func f(comptime n: u32) -> u32 => if comptime n - 10 < 0 { 1 } else { 2 }
export func g() -> u32 => f(4)
`)
    expect(wat).toContain('(i32.const 1)')
    expect(wat).not.toContain('(i32.const 2)')
  })

  test('the right side of && and || is looked at only where the left does not decide', () => {
    expect(errorsOf(`def n = 0
func f(x: u32) -> u32 => if comptime n != 0 && x > 1 { 1 } else { 2 }
`)).toEqual([])
  })

  test('a condition that is no compile-time constant, or no bool, is refused', () => {
    expect(errorsOf(`global g: u32 = 1
func a(x: u32) -> u32 => if comptime x > 1 { 1 } else { 2 }
func b() -> u32 => if comptime 3 { 1 } else { 2 }
func c() -> u32 => if comptime g == 1 { 1 } else { 2 }
func d() -> u32 => if comptime a(1) == 1 { 1 } else { 2 }
`)).toEqual([
      "a comptime condition must be a compile-time constant: 'x' is not one",
      'a comptime condition is a bool: this is int(3)',
      "a comptime condition must be a compile-time constant: 'g' is not one",
      'a comptime condition must be a compile-time constant: a call is not one',
    ])
  })

  test('types are not compared', () => {
    expect(errorsOf(`func c(comptime T: type) -> u32 => if comptime T == u32 { 1 } else { 2 }
export func f() -> u32 => c(u32)
`)).toEqual(['a comptime condition compares numbers, not types, in c(T = u32)'])
  })

  test('comptime anywhere but an if\'s or elif\'s condition is reserved', () => {
    expect(errorsOf(`def n = 2
func a() -> u32 => comptime n * 2
func b(x: bool) -> u32 => if x && (comptime n > 1) { 1 } else { 2 }
func c() {
  while comptime n > 3 {}
}
`)).toEqual([COMPTIME_ONLY_CONDITION, COMPTIME_ONLY_CONDITION, COMPTIME_ONLY_CONDITION])
  })

  test('there is no if comptime let', () => {
    expect(parse('func f(p: ?*u32) -> u32 => if comptime let q = p { 1 } else { 2 }\n').errors.length).toBeGreaterThan(0)
    expect(parse('def n = 1\nfunc f(p: ?*u32) -> u32 => if comptime n == 0 { 1 } elif comptime let q = p { 2 } else { 3 }\n').errors.length).toBeGreaterThan(0)
  })

  test('the editor sees the chosen branch of a generic through its instance', () => {
    const source = `func f(comptime n: u32, x: u32) -> u32 {
  if comptime n > 1 {
    let doubled = x * 2
    return doubled
  }
  return x
}
export func g(x: u32) -> u32 => f(2, x)
`
    const { module, result } = check(source)
    const h = hover(source, module, result, source.indexOf('doubled\n'))
    expect(h && hoverText(h)).toContain('doubled: u32')
  })
})
