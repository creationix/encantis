// --check-host: every value the host gives, an exported function's parameter
// or an imported function's result, is checked to be of its type where it
// comes in, and a value that is not traps. Without the flag the host is
// trusted, and nothing but its pointers and slices is checked.

import { describe, expect, test } from 'bun:test'
import { watOfSource, wasmOfSource } from './test-utils'

const ON = { checkHost: true }

// The text of the function `name` in the WAT, from `(func $name ` to its end
function funcOf(wat: string, name: string): string | null {
  const start = wat.indexOf(`(func $${name} `)
  if (start < 0) return null
  return wat.slice(start, wat.indexOf('\n  )', start) + 4)
}

// The checks of `f%entry`, one line each, in the module with and without the flag
function entryChecks(source: string): { on: string[]; off: string | null; export: string } {
  const on = watOfSource(source, ON)
  const off = watOfSource(source)
  const entry = funcOf(on, 'f%entry')
  if (!entry) throw new Error(`no f%entry in\n${on}`)
  const lines = entry.split('\n').slice(1, -1).map((l) => l.trim())
  return { on: lines, off: funcOf(off, 'f%entry'), export: on.match(/\(export "f" \(func \$(\S+)\)\)/)?.[1] ?? '' }
}

describe('the values --check-host checks', () => {
  const cases: [string, string, string[]][] = [
    ['u8', 'export func f(x: u8) -> u32 => x', ['(if (i32.gt_u (local.get 0) (i32.const 255)) (then (unreachable)))']],
    ['u16', 'export func f(x: u16) -> u32 => x', ['(if (i32.gt_u (local.get 0) (i32.const 65535)) (then (unreachable)))']],
    ['i8', 'export func f(x: i8) -> i32 => x', ['(if (i32.ne (local.get 0) (i32.extend8_s (local.get 0))) (then (unreachable)))']],
    ['i16', 'export func f(x: i16) -> i32 => x', ['(if (i32.ne (local.get 0) (i32.extend16_s (local.get 0))) (then (unreachable)))']],
    ['bool', 'export func f(x: bool) -> u32 => if x { 1 } else { 0 }', ['(if (i32.gt_u (local.get 0) (i32.const 1)) (then (unreachable)))']],
    ['u32#6', 'export func f(x: u32#6) -> u32 => x', ['(if (i32.gt_u (local.get 0) (i32.const 5)) (then (unreachable)))']],
    ['u8#16', 'export func f(x: u8#16) -> u32 => x', ['(if (i32.gt_u (local.get 0) (i32.const 15)) (then (unreachable)))']],
    ['u32#1, whose one value is 0: the value is the test', 'export func f(x: u32#1) -> u32 => x', ['(if (local.get 0) (then (unreachable)))']],
    ['u64#10', 'export func f(x: u64#10) -> u64 => x', ['(if (i64.gt_u (local.get 0) (i64.const 9)) (then (unreachable)))']],
    ['u128#5', 'export func f(x: u128#5) -> u32 => 0', [
      '(if (i32.or (i64.ne (local.get 1) (i64.const 0)) (i64.gt_u (local.get 0) (i64.const 4))) (then (unreachable)))',
    ]],
    ['u128#1: its words OR-ed, one compare', 'export func f(x: u128#1) -> u32 => 0', [
      '(if (i64.ne (i64.or (local.get 1) (local.get 0)) (i64.const 0)) (then (unreachable)))',
    ]],
    ['u512#5: its high words OR-ed, one compare, then the low word', 'export func f(x: u512#5) -> u32 => 0', [
      '(if (i32.or (i64.ne (i64.or (local.get 7) (i64.or (local.get 6) (i64.or (local.get 5) (i64.or (local.get 4) (i64.or (local.get 3) (i64.or (local.get 2) (local.get 1))))))) (i64.const 0)) (i64.gt_u (local.get 0) (i64.const 4))) (then (unreachable)))',
    ]],
    ['u128#(1 << 64), whose low word is any', 'export func f(x: u128#(1 << 64)) -> u32 => 0', [
      '(if (i64.ne (local.get 1) (i64.const 0)) (then (unreachable)))',
    ]],
    ['u128#((1 << 64) + 3), whose high word may be 1', 'export func f(x: u128#((1 << 64) + 3)) -> u32 => 0', [
      '(if (i32.or (i64.gt_u (local.get 1) (i64.const 1)) (i32.and (i64.eq (local.get 1) (i64.const 1)) (i64.gt_u (local.get 0) (i64.const 2)))) (then (unreachable)))',
    ]],
    ['a struct, a fixed array in it', 'export func f(p: (a: u8, b: [2]i8)) -> u32 => p.a', [
      '(if (i32.gt_u (local.get 0) (i32.const 255)) (then (unreachable)))',
      '(if (i32.ne (local.get 1) (i32.extend8_s (local.get 1))) (then (unreachable)))',
      '(if (i32.ne (local.get 2) (i32.extend8_s (local.get 2))) (then (unreachable)))',
    ]],
    ['a tuple', 'export func f(p: (bool, u16)) -> u32 => p.1', [
      '(if (i32.gt_u (local.get 0) (i32.const 1)) (then (unreachable)))',
      '(if (i32.gt_u (local.get 1) (i32.const 65535)) (then (unreachable)))',
    ]],
    ['an enum of unit variants', 'enum Dir { N, E, S, W }\nexport func f(d: Dir) -> u32 => if d == N { 1 } else { 0 }', [
      '(if (i32.ge_u (local.get 0) (i32.const 4)) (then (unreachable)))',
    ]],
    ['an enum of one variant', 'enum One { Only(n: u32) }\nexport func f(o: One) -> u32 => if let Only(n:) = o { n } else { 0 }', [
      '(if (local.get 0) (then (unreachable)))',
    ]],
    ['an enum of one variant: its payload, with no compare of the tag once checked', 'enum One { Only(n: u8) }\nexport func f(o: One) -> u32 => if let Only(n:) = o { n } else { 0 }', [
      '(if (local.get 0) (then (unreachable)))',
      '(if (i32.gt_u (local.get 1) (i32.const 255)) (then (unreachable)))',
    ]],
    ['an enum: its tag, then the payload of the variant it holds', 'enum E { A(x: u8), B(y: i16, z: bool), C }\nexport func f(e: E) -> u32 => if let A(x:) = e { x } else { 0 }', [
      '(if (i32.ge_u (local.get 0) (i32.const 3)) (then (unreachable)))',
      '(if (i32.eq (local.get 0) (i32.const 0)) (then (if (i32.gt_u (local.get 1) (i32.const 255)) (then (unreachable)))))',
      '(if (i32.eq (local.get 0) (i32.const 1)) (then (if (i32.ne (local.get 1) (i32.extend16_s (local.get 1))) (then (unreachable))) (if (i32.gt_u (local.get 2) (i32.const 1)) (then (unreachable)))))',
    ]],
    ['a u8 in a 64-bit slot, wrapped as the body reads it', 'enum E { A(x: u8), B(y: u64) }\nexport func f(e: E) -> u32 => if let A(x:) = e { x } else { 0 }', [
      '(if (i32.ge_u (local.get 0) (i32.const 2)) (then (unreachable)))',
      '(if (i32.eqz (local.get 0)) (then (if (i32.gt_u (i32.wrap_i64 (local.get 1)) (i32.const 255)) (then (unreachable)))))',
    ]],
    ['a nested enum', 'enum In { P, Q(b: bool) }\nenum Out { X(i: In), Y }\nexport func f(o: Out) -> u32 => if let Y = o { 1 } else { 0 }', [
      '(if (i32.ge_u (local.get 0) (i32.const 2)) (then (unreachable)))',
      '(if (i32.eqz (local.get 0)) (then (if (i32.ge_u (local.get 1) (i32.const 2)) (then (unreachable))) (if (local.get 1) (then (if (i32.gt_u (local.get 2) (i32.const 1)) (then (unreachable)))))))',
    ]],
  ]
  for (const [name, source, checks] of cases) {
    test(name, () => {
      const { on, off, export: exported } = entryChecks(`memory 1\n${source}`)
      expect(on).toEqual([...checks, expect.stringMatching(/^\(call \$f /)])
      expect(exported).toBe('f%entry')
      // Without the flag the host is trusted: nothing to check, no %entry
      expect(off).toBeNull()
    })
  }

  test('a pointer and a value: the pointer is checked with or without the flag', () => {
    const source = 'memory 1\nexport func f(p: *u32, b: u8) -> u32 => p.* + b'
    const off = funcOf(watOfSource(source), 'f%entry') ?? ''
    const on = funcOf(watOfSource(source, ON), 'f%entry') ?? ''
    expect(off).toContain('(i32.eqz (local.get 0))')
    expect(off).not.toContain('255')
    expect(on).toContain('(i32.eqz (local.get 0))')
    expect(on).toContain('(if (i32.gt_u (local.get 1) (i32.const 255)) (then (unreachable)))')
  })

  test('nothing to check: the function is exported as it is', () => {
    const wat = watOfSource('export func f(x: u32, y: i64, z: f64, w: u128) -> u32 => x', ON)
    expect(wat).not.toContain('%entry')
    expect(wat).toContain('(export "f" (func $f))')
  })

  test("an imported function's result, called through a function that checks it", () => {
    const source = 'import "env" "get" func get() -> (a: u8, b: bool)\nexport func f() -> u8 => get().a'
    const off = watOfSource(source)
    expect(off).toContain('(import "env" "get" (func $get  (result i32 i32)))')
    expect(off).not.toContain('%host')
    const on = watOfSource(source, ON)
    expect(on).toContain('(import "env" "get" (func $get%host  (result i32 i32)))')
    expect(funcOf(on, 'get')).toBe([
      '(func $get  (result i32 i32) (local i32 i32)',
      '    (call $get%host )',
      '    (local.set 1) (local.set 0)',
      '    (if (i32.gt_u (local.get 0) (i32.const 255)) (then (unreachable)))',
      '    (if (i32.gt_u (local.get 1) (i32.const 1)) (then (unreachable)))',
      '    (local.get 0) (local.get 1)',
      '  )',
    ].join('\n'))
    // One result is kept by the check that reads it first (local.tee)
    const one = watOfSource('import "env" "get" func get() -> u8\nexport func f() -> u8 => get()', ON)
    expect(funcOf(one, 'get')).toBe([
      '(func $get  (result i32) (local i32)',
      '    (if (i32.gt_u (local.tee 0 (call $get%host )) (i32.const 255)) (then (unreachable)))',
      '    (local.get 0)',
      '  )',
    ].join('\n'))
    // An export's result, and an import's parameter, the program gives
    expect(watOfSource('import "env" "put" func put(b: u8)\nexport func f() -> u8 { put(1)\n return 7 }', ON)).not.toMatch(/%host|%entry/)
  })

  test('an imported global is trusted, a pointer in one included', () => {
    const wat = watOfSource('import "env" "g" global g: u8\nexport func f() -> u8 => g', ON)
    expect(wat).not.toMatch(/%host|%entry|unreachable/)
    const slice = watOfSource('import "env" "g" global g: []u8\nexport func f() -> u32 => g.len', ON)
    expect(slice).not.toMatch(/%host|%entry|unreachable/)
  })
})

// Where several variants hold the same at the same registers, it is checked
// once (#713), and as strictly as each of them apart: every combination of
// small values against what the reference says traps (What the host sees).
describe('the checks of an enum are those of the variant its tag names', () => {
  type Rule = (regs: number[], checkHost: boolean) => boolean
  const pointer: Rule = ([p]) => p > 0 && p < 65536
  const byte: Rule = ([b], on) => !on || (b >= 0 && b <= 255)
  const any: Rule = () => true
  const both = (a: Rule, b: Rule): Rule => (regs, on) => a(regs, on) && b(regs.slice(1), on)
  // Without --check-host a tag no variant has names none, but for the second
  // of an enum of two
  const variants = (...of: Rule[]): Rule => ([tag, ...regs], on) => {
    if (tag >= of.length || tag < 0) return !on && (of.length !== 2 || of[1](regs, on))
    return of[tag](regs, on)
  }
  const inner = variants(pointer, pointer)
  const cases: [string, string, number, Rule][] = [
    ['two alike', 'enum E { A(p: *u8), B(q: *u8) }', 2, inner],
    ['one', 'enum E { A(p: *u8) }', 2, variants(pointer)],
    ['three alike', 'enum E { A(p: *u8), B(q: *u8), C(r: *u8) }', 2, variants(pointer, pointer, pointer)],
    ['all but the first', 'enum E { U, A(p: *u8), B(q: *u8) }', 2, variants(any, pointer, pointer)],
    ['all but one within', 'enum E { A(p: *u8), U, B(q: *u8), C(r: *u8) }', 2, variants(pointer, any, pointer, pointer)],
    ['a run of them', 'enum E { U, A(p: *u8), B(q: *u8), C(r: *u8), V }', 2, variants(any, pointer, pointer, pointer, any)],
    ['every other', 'enum E { A(p: *u8), U, B(q: *u8), V, C(r: *u8) }', 2, variants(pointer, any, pointer, any, pointer)],
    ['alike in part', 'enum E { A(p: *u8, n: u8), B(q: *u8), C(r: *u8, m: *u8) }', 3, variants(both(pointer, byte), pointer, both(pointer, pointer))],
    ['nested', 'enum I { A(p: *u8), B(q: *u8) }\nenum E { C(i: I), D(j: I) }', 3, variants(inner, inner)],
    ['nested, and more', 'enum I { A(p: *u8), B(q: *u8) }\nenum E { C(i: I, n: u8), D(j: I), U }', 4, variants((r, on) => inner(r, on) && byte(r.slice(2), on), inner, any)],
    ['nested at other depths', 'enum I { A(p: *u8), B(n: u8) }\nenum J { C(i: I), D(j: I) }\nenum E { F(i: I), G(j: J) }', 4, variants(variants(pointer, byte), variants(variants(pointer, byte), variants(pointer, byte)))],
  ]
  const values = [0, 1, 2, 3, 4, 5, 6, 255, 256, 65535, 65536, -1]
  for (const [name, type, registers, passes] of cases) {
    for (const checkHost of [false, true]) {
      test(`${name}${checkHost ? ', --check-host' : ''}`, async () => {
        const bytes = await wasmOfSource(`export memory 1\n${type}\nimport "env" "give" func give() -> E\nexport func f(e: E) -> u32 => 1\nexport func g() -> u32 { let e = give()  return 1 }`, { checkHost })
        let regs: number[] = []
        const { instance } = await WebAssembly.instantiate(bytes, { env: { give: () => regs } })
        const { f, g } = instance.exports as Record<string, (...args: number[]) => number>
        const traps = (call: () => number) => {
          try {
            return call() !== 1
          } catch {
            return true
          }
        }
        const wrong: unknown[] = []
        for (let i = 0; i < values.length ** registers; i++) {
          regs = Array.from({ length: registers }, (_, k) => values[Math.floor(i / values.length ** k) % values.length])
          const expected = !passes(regs, checkHost)
          if (traps(() => f(...regs)) !== expected || traps(g) !== expected) wrong.push({ regs, expected })
        }
        expect(wrong.slice(0, 3)).toEqual([])
      })
    }
  }

  test('a chain of enums is checked in bytes that grow with its length', async () => {
    const chain = (n: number) =>
      wasmOfSource(`export memory 1\nenum E0 { A0(p: *u8), B0(q: *u8) }\n${Array.from({ length: n }, (_, i) => `enum E${i + 1} { A${i + 1}(a: E${i}), B${i + 1}(b: E${i}) }\n`).join('')}export func f(x: E${n}) -> u32 => 1\n`, ON)
    const sizes = await Promise.all([1, 4, 7, 10].map(async (n) => (await chain(n)).length))
    expect(sizes[3] - sizes[0]).toBeLessThan(9 * 16)
  })

  test('an address given to an import is checked once for the variants that hold it', () => {
    const wat = watOfSource('export memory 1\ntype X = extern (a: u32)\nenum E { A(p: *X), U, B(q: *X) }\nimport "env" "take" func take(e: E)\nexport func f(x: *X) { take(A(x)) }')
    expect(funcOf(wat, 'take')?.match(/i32\.const 3\)/g)).toHaveLength(1)
  })
})

describe('a module built with --check-host, called from JavaScript', () => {
  const SOURCE = `memory 1
data table = mut [0:u32; 256]
data six = [1:u32, 2, 3, 4, 5, 6]
enum Shape { Dot, Circle(r: u8), Box(w: i16, h: bool) }
import "env" "level" func level() -> u32#4

export func by_byte(b: u8) -> u32 => table[b]
export func by_range(i: u32#6) -> u32 => six[i]
export func signed(x: i8, y: i16) -> i32 => x + y
export func flag(b: bool) -> u32 => if b { 1 } else { 2 }
export func shape(s: Shape) -> u32 {
  if let Circle(r:) = s { return r }
  if let Box(w:, h:) = s { return if h { w as u32 } else { 0 } }
  return 9
}
export func big(x: u64#10) -> u64 => x
export func one(x: u32#1) -> u32 => x
enum Single { Only(n: u8) }
export func single(s: Single) -> u32 => if let Only(n:) = s { n } else { 9 }
export func wide(x: u512#5) -> u32 => 1
export func lvl() -> u32 => level()
export func inside() -> u32 => by_range(5)
`
  type Exports = Record<string, (...args: (number | bigint)[]) => number | bigint>
  async function instance(checkHost: boolean, level: number): Promise<Exports> {
    const bytes = await wasmOfSource(SOURCE, { checkHost })
    const { instance } = await WebAssembly.instantiate(bytes, { env: { level: () => level } })
    return instance.exports as Exports
  }

  test('good values pass, bad ones trap where they come in', async () => {
    const e = await instance(true, 3)
    expect(e.by_byte(255)).toBe(0)
    expect(() => e.by_byte(300)).toThrow('unreachable')
    expect(() => e.by_byte(-1)).toThrow('unreachable')
    expect(e.by_range(5)).toBe(6)
    expect(() => e.by_range(6)).toThrow('unreachable')
    expect(() => e.by_range(7)).toThrow('unreachable')
    expect(e.signed(-128, -2)).toBe(-130)
    expect(() => e.signed(128, 0)).toThrow('unreachable')
    expect(() => e.signed(0, 0x8000)).toThrow('unreachable')
    expect(e.flag(1)).toBe(1)
    expect(e.flag(0)).toBe(2)
    expect(() => e.flag(2)).toThrow('unreachable')
    expect(e.shape(0, 0, 0)).toBe(9)
    expect(e.shape(1, 200, 0)).toBe(200)
    expect(e.shape(0, 300, 5)).toBe(9) // what a unit variant's slots hold is not looked at
    expect(() => e.shape(3, 0, 0)).toThrow('unreachable')
    expect(() => e.shape(1, 256, 0)).toThrow('unreachable')
    expect(e.shape(2, 7, 1)).toBe(7)
    expect(() => e.shape(2, 7, 2)).toThrow('unreachable')
    expect(() => e.shape(2, 0x8000, 1)).toThrow('unreachable')
    expect(e.big(9n)).toBe(9n)
    expect(() => e.big(10n)).toThrow('unreachable')
    expect(() => e.big(-1n)).toThrow('unreachable')
    expect(e.one(0)).toBe(0)
    expect(() => e.one(1)).toThrow('unreachable')
    expect(() => e.one(-1)).toThrow('unreachable')
    expect(e.single(0, 255)).toBe(255)
    expect(() => e.single(1, 0)).toThrow('unreachable')
    expect(() => e.single(0, 256)).toThrow('unreachable')
    const words = (low: bigint, high: number, at = 7) => [low, ...Array.from({ length: 7 }, (_, i) => (i + 1 === at ? BigInt(high) : 0n))]
    expect(e.wide(...words(4n, 0))).toBe(1)
    expect(() => e.wide(...words(5n, 0))).toThrow('unreachable')
    for (let at = 1; at <= 7; at++) expect(() => e.wide(...words(0n, 1, at))).toThrow('unreachable')
    expect(e.lvl()).toBe(3)
    expect(e.inside()).toBe(6) // a call from inside checks nothing, and needs nothing checked
  })

  test("an imported function's result out of its range traps", async () => {
    const e = await instance(true, 4)
    expect(() => e.lvl()).toThrow('unreachable')
  })

  test('without the flag the host is trusted: nothing traps, and a bad value is used as it is', async () => {
    const e = await instance(false, 4)
    expect(e.flag(2)).toBe(1)
    expect(e.lvl()).toBe(4)
    expect(e.by_range(6)).toBe(0) // past six, in whatever lies there
    expect(e.signed(128, 0)).toBe(128)
  })
})
