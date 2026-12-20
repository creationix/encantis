// The length of a fixed array: a constant that reads nothing (#681), and a
// number computed exactly wherever one is written (#682).

import { describe, expect, test } from 'bun:test'
import type * as AST from './ast'
import { typecheck } from './checker'
import { moduleToWat } from './codegen'
import { parse } from './parser'
import { wasmOfWat } from './test-utils'

function check(source: string) {
  const parsed = parse(source)
  expect(parsed.errors.map((e) => e.message)).toEqual([])
  const result = typecheck(parsed.module as AST.Module, { source })
  return { errors: result.errors.map((e) => e.message), globals: () => [...result.constants.values()], wat: () => moduleToWat(parsed.module as AST.Module, result, { source }) }
}

// The code of the function f
function code(source: string): string {
  const { errors, wat } = check(source)
  expect(errors).toEqual([])
  const body = /\(func \$f\s+(?:\((?:param|export)[^()]*\)\s+)*\(result i32\)([\s\S]*?)\n {2}\)/.exec(wat())
  return (body?.[1] ?? '').replace(/\s+/g, ' ').trim()
}

describe('the .len of a fixed array in memory is a constant', () => {
  const types = (n: number) => `type B = (n: u32, items: [${n}]u8)
type C = (k: u32, b: B)
type M = (rows: [4][${n}]u8)
import "env" "h" func h(x: u32) -> u32
import "env" "g" func g(x: u32) -> *B
`
  const places: [string, string][] = [
    ['a field', 'b: *B) -> u32 => b.items.len'],
    ['a field of a field', 'c: *C) -> u32 => c.b.items.len'],
    ['a dereference', 'b: *B) -> u32 => b.*.items.len'],
    ['with its type written', 'b: *B) -> u32 => (b.items: [N]u8).len'],
    ['an array a pointer points to', 'p: *[N]u8) -> u32 => p.*.len'],
    ['a row', 'm: *M) -> u32 => m.rows[2].len'],
    ['a row at a proven index', 'm: *[4][N]u8, i: u32#4) -> u32 => m[i].len'],
    ['an element of many', 'b: [*]B, i: u32) -> u32 => b[i].items.len'],
    ['a part of a tuple', 'p: *(u32, [N]u8)) -> u32 => p.1.len'],
  ]
  // (a length no compiler could lay out, and one it could)
  for (const n of [40, 1000000000]) {
    for (const [name, rest] of places) {
      test(`${name}, ${n} long`, () => {
        expect(code(`${types(n)}func f(${rest.replaceAll('N', String(n))}`)).toBe(`(i32.const ${n})`)
      })
    }

    test(`what the receiver does runs, ${n} long`, () => {
      expect(code(`${types(n)}func f(b: [*]B, i: u32) -> u32 => b[h(i)].items.len`)).toBe(`(block (result i32) (call $h (local.get $i)) (drop) (i32.const ${n}))`)
      expect(code(`${types(n)}func f(i: u32) -> u32 => g(i).items.len`)).toBe(`(block (result i32) (call $g (local.get $i)) (drop) (i32.const ${n}))`)
    })

    test(`in a comparison, a count and arithmetic, ${n} long`, () => {
      expect(code(`${types(n)}func f(b: *B, i: u32) -> bool => i < b.items.len`)).toBe(`(i32.lt_u (local.get $i) (i32.const ${n}))`)
      expect(code(`${types(n)}func f(b: *B) -> u32 => b.items.len / 2`)).not.toContain('load')
      expect(code(`${types(n)}func f(b: *B) -> u32 { let t: u32 = 0\nfor i in b.items.len { t += i }\nreturn t }`)).not.toContain('load')
    })
  }

  test('loading a huge one is an error that says the limit', () => {
    expect(check(`${types(1000000000)}func f(b: *B) -> u8 { let x = b.*\nreturn x.items[1] }`).errors).toEqual(["type 'B' is too large: written out in full it has more than 65536 parts"])
    expect(check(`${types(1000000000)}func f(a: *mut B, b: *B) { a.* = b.* }`).errors).toEqual([])
    expect(check(`${types(1000000000)}func f(b: *B) { b.* }`).errors[0]).toStartWith("function 'f' needs more than 50000 registers, the most a wasm function has (here B is 1000000001)")
  })

  test('a call in the receiver runs once', async () => {
    const { wat } = check(`type B = (n: u32, items: [9]u8)
export memory 1
global calls: u32 = 0
func at() -> *B { calls += 1
  return 64 as *B }
export func f() -> u32 => at().items.len * 10 + calls`)
    const { instance } = await WebAssembly.instantiate(await wasmOfWat(wat()) as BufferSource) as unknown as WebAssembly.WebAssemblyInstantiatedSource
    expect((instance.exports.f as () => number)()).toBe(91)
  })
})

describe('each step of a constant is exact, and fits its type (#692)', () => {
  // Each number written in the five places, above and below a def of it
  const forms = (n: string): [string, string][] => [
    ['a length', `func f(p: *[${n}]u8) -> u32 => p.len`],
    ['a count', `func f() -> u32 => [1:u8; ${n}].len`],
    ['a count laid out', `func f() -> u32 => (&[1:u8; ${n}]).len`],
    ['a def above', `def d = ${n}\nfunc f(p: *[d]u8) -> u32 => p.len`],
    ['a def below', `func f(p: *[d]u8) -> u32 => p.len\ndef d = ${n}`],
    ['a def of a def', `def c = ${n}\ndef d = c\nfunc f(p: *[d]u8) -> u32 => p.len`],
    ['the arguments of a generic type', `func G(comptime n: u32) -> type => *[${n}]u8\nfunc f(p: G(1)) -> u32 => p.len`],
    ['the body of a generic', `func g(comptime n: u32) -> u32 { let p = 64 as *[${n}]u8\nreturn p.len }\nexport func f() -> u32 => g(1)`],
  ]
  const fits: [string, number][] = [
    ['(200:u8) + 55', 255],
    ['(200:u16) + 100', 300],
    ['(1:i32) - 3 + 4', 2],
    ['((4:i32) - 9) & 7', 3],
    ['abs((4:i32) - 9)', 5],
    ['((4:i32) - 9) as u8', 251],
    ['~(4:u8)', 251],
  ]
  for (const [n, length] of fits) {
    test(`${n} is ${length}`, () => {
      for (const [name, source] of forms(n)) {
        const got = name === 'the body of a generic' ? check(source).errors : code(source)
        expect([name, got]).toEqual([name, name === 'the body of a generic' ? [] : `(i32.const ${length})`])
      }
    })
  }

  for (const [n, is] of [['(4:i32) - 9', -5], ['((4:i32) - 9) / 2', -2], ['min((4:i32) - 9, 8)', -5], ['-(4:i32)', -4]] as const) {
    test(`${n} is negative`, () => {
      for (const [name, source] of forms(n)) {
        const [error, ...more] = check(source).errors
        expect([name, more]).toEqual([name, []])
        expect(error).toStartWith(name.startsWith('a count') ? 'repeat count cannot be negative' : `array length cannot be negative: it is ${is}`)
      }
      expect(check(`func f(p: u32#(${n})) -> u32 => p`).errors).toEqual([`range bound must be at least 1: u32#${is} has no values`])
    })
  }

  test('a bound of a parameter is the same in a signature, a body and a generic type', () => {
    const max = 4294967295
    const [whole, past] = ['(n as u64) + 1', 'n + 1']
    const sources = (bound: string) => [
      `func g(comptime n: u32, p: *u32#(${bound})) -> u32 => p.*\nexport func f(p: *u32) -> u32 => g(${max}, p)`,
      `func g(comptime n: u32) -> u32 { let p = 64 as *u32#(${bound})\nreturn p.* }\nexport func f() -> u32 => g(${max})`,
      `func G(comptime n: u32) -> type => *u32#(${bound})\nexport func f(p: G(${max})) -> u32 => p.*`,
    ]
    for (const source of sources(whole)) expect(check(source).errors).toEqual([])
    for (const source of sources(past)) expect(check(source).errors.filter((e) => !e.startsWith('4294967296 does not fit u32'))).toEqual([])
    for (const source of sources(past)) expect(check(source).errors).toHaveLength(1)
    const short = '-5 does not fit u32: a constant does not wrap. '
    expect(check('func G(comptime n: u32) -> type => *[sizeof(u32) - n]u8\nfunc f(p: G(9)) -> u32 => p.len').errors[0]).toStartWith(short)
    expect(check('func g(comptime n: u32) -> u32 { let p = 64 as *[sizeof(u32) - n]u8\nreturn p.len }\nexport func f() -> u32 => g(9)').errors).toEqual([`${short}To wrap, compute it in i64 and write to u32 after it, in g(n = 9)`])
  })

  test('a value parameter has its type in a generic type, as in a function', () => {
    expect(code('func G(comptime n: u8) -> type => *[~n]u8\nfunc f(p: G(4)) -> u32 => p.len')).toBe('(i32.const 251)')
    expect(code('func G(comptime n: u8) -> type => *[(n as u32) + 1]u8\nfunc f(p: G(255)) -> u32 => p.len')).toBe('(i32.const 256)')
  })

  test('an argument of a generic type is a number in a type', () => {
    const g = 'func G(comptime n: u32) -> type => *[n]u8\n'
    const said = (source: string) => check(g + source).errors
    expect(said('func f(p: G((4:i32) - 9)) -> u32 => p.len')).toEqual(["argument 1 of 'G': cannot assign i32 to u32"])
    expect(said('def short = (4:i32) - 9\nfunc f(p: G(short)) -> u32 => p.len')).toEqual(["argument 1 of 'G': cannot assign i32 to u32"])
    const step = '-5 does not fit u32: '
    for (const source of ['func f(p: G((4:u32) - 9)) -> u32 => p.len', 'func H(comptime n: u32) -> type => (g: G(n - 9))\nfunc f(p: H(4)) -> u32 => p.g.len', 'func h(comptime n: u32) -> u32 { let p = 64 as G(n - 9)\nreturn p.len }\nexport func f() -> u32 => h(4)']) {
      const [first, ...more] = said(source)
      expect([source, more]).toEqual([source, []])
      expect(first).toStartWith(step)
    }
    expect(code(`${g}func f(p: G(((4:i32) - 9) as u32)) -> u32 => p.len`)).toBe('(i32.const 4294967291)')
  })

  // One expression is one number, or one error, wherever it is written: in a
  // type, a count or a value, through defs, in a generic type and an instance
  describe('the same in every place', () => {
    const G = 'func G(comptime k: u32) -> type => *[k]u8\n'
    const n = 'comptime n: u32'
    const places: [string, (e: string) => string][] = [
      ['a signature', (e) => `func f(p: *[${e}]u8) -> u32 => p.len`],
      ['a body', (e) => `func f() -> u32 { let p = 64 as *[${e}]u8\nreturn p.len }`],
      ['a count', (e) => `func f() -> u32 => [1:u8; ${e}].len`],
      ['a bound', (e) => `func f(p: u32#(${e})) -> u32#1 => p`],
      ['a def', (e) => `def d = ${e}\nfunc f(p: *[d]u8) -> u32 => p.len`],
      ['a def of a def', (e) => `def c = ${e}\ndef d = c\nfunc f(p: *[d]u8) -> u32 => p.len`],
      ['an argument', (e) => `${G}func f(p: G(${e})) -> u32 => p.len`],
      ['an argument, by a def', (e) => `${G}def d = ${e}\nfunc f(p: G(d)) -> u32 => p.len`],
      ['a value', (e) => `func f() -> u32 => (${e}) as u32`],
      ['a value, by a def', (e) => `def d = ${e}\nfunc f() -> u32 => d as u32`],
      ['the start of a variable', (e) => `func f() -> u32 { let x = ${e}\nreturn x as u32 }`],
      ['an index', (e) => `func f(p: *[1]u8) -> u8 => p[${e}]`],
      ['a global', (e) => `global g = ${e}\nfunc f() -> u32 => g as u32`],
      ['data', (e) => `data d: *[1]u32 = [(${e}) as u32]\nfunc f() -> u32 => d[0]`],
      ['the type of an argument', (e) => `${G}func f(p: (G(${e}), u8)) -> u32 => p.0.nope`],
    ]
    const within: [string, (e: string) => string][] = [
      ['the body of a generic type', (e) => `func H(${n}) -> type => *[${e}]u8\nfunc f(p: H(4)) -> u32 => p.len`],
      ['an argument in a generic type', (e) => `${G}func H(${n}) -> type => (g: G(${e}))\nfunc f(p: H(4)) -> u32 => p.g.len`],
      ['the signature of an instance', (e) => `func g(${n}, p: ?*[${e}]u8) -> u32 => if let q = p { q.len } else { 0 }\nexport func f() -> u32 => g(4, none)`],
      ['the body of an instance', (e) => `func g(${n}) -> u32 { let p = 64 as *[${e}]u8\nreturn p.len }\nexport func f() -> u32 => g(4)`],
      ['a value in an instance', (e) => `func g(${n}) -> u32 => (${e}) as u32\nexport func f() -> u32 => g(4)`],
      ['a count in an instance', (e) => `func g(${n}) -> u32 => [1:u8; ${e}].len\nexport func f() -> u32 => g(4)`],
      ['an argument in an instance', (e) => `${G}func g(${n}) -> u32 { let p = 64 as G(${e})\nreturn p.len }\nexport func f() -> u32 => g(4)`],
      ['a bound in an instance', (e) => `func g(${n}) -> u32#(n / 4) { let p = 64 as *u32#(${e})\nreturn p.* }\nexport func f() -> u32 => g(4)`],
    ]
    // What a program says its number is: what its code, its data or its one
    // error has
    const said = (source: string): string => {
      const { errors, wat, globals } = check(source)
      const bytes = /\(data [^"]*"((?:[^"\\]|\\.)*)"/
      if (errors.length === 0) {
        if (/^global/m.test(source)) return String(globals().find((v) => v.kind === 'int')?.value)
        if (/^data/m.test(source)) return String([...bytes.exec(wat())?.[1].matchAll(/\\([0-9a-f]{2})|./g) ?? []].reduce((sum, [c, hex], i) => sum + (hex ? Number.parseInt(hex, 16) : c.charCodeAt(0)) * 256 ** i, 0))
        return /\(i32\.const (\d+)\)\s*\)/.exec(wat().replaceAll('(i32.const 64)', ''))?.[1] ?? 'nothing'
      }
      const one = errors.filter((e, i) => errors.indexOf(e) === i)
      if (one.length > 1) return one.join('\n')
      const step = /^(-?\d+ does not fit \w+(?=: a constant does not wrap)|shift count -?\d+ is (negative|not below the width of \w+, \d+ bits))/.exec(one[0])
      if (step) return step[0]
      const is = /cannot assign u32#(\d+) to u32#1\b|\*\[(\d+)\]u8|G\((\d+)\)|index (\d+) out of bounds/.exec(one[0])
      if (is) return is[1] ?? is[2] ?? is[3] ?? is[4]
      return /by zero/.test(one[0]) ? 'divides by zero' : one[0]
    }
    for (const [e, is] of [
      ['(n as u8) * 50 + 55', '255'],
      ['(n as u8) * 50 + 100', '300 does not fit u8'],
      // (a step that does not fit is one whatever comes after it)
      ['(n as u8) * 50 + 100 - 50', '300 does not fit u8'],
      ['max(n - 9, 3)', '-5 does not fit u32'],
      ['n - 9 + 10', '-5 does not fit u32'],
      ['n + 10 - 9', '5'],
      ['((n + 1) << 29) >> 29', '5'],
      ['((n + 1) << 30) >> 30', '5368709120 does not fit u32'],
      ['(n - 9) as u8', '-5 does not fit u32'],
      ['((n as i64) - 9) to u8', '251'],
      ['abs((n as i32) - 9) as u32', '5'],
      ['abs((n as i8) * -32) as u32', '128 does not fit i8'],
      ['((n as i8) * -32 / (-1:i8)) as u32', '128 does not fit i8'],
      ['-n', '-4 does not fit u32'],
      ['9 - n', '5'],
      ['~n & 255', '251'],
      ['(2:u32) << (n - 4)', '2'],
      ['(1:u32) << (n - 5)', '-1 does not fit u32'],
      ['sizeof(u32) - n - 1', '-1 does not fit u32'],
      ['[1:u8, 2, 3].len - n', '-1 does not fit u32'],
      // A constant count is at least 0 and below the width, typed or not
      ['(1:u32) << (n + 28)', 'shift count 32 is not below the width of u32, 32 bits'],
      ['(1:u32) >> (36:u32 - n)', 'shift count 32 is not below the width of u32, 32 bits'],
      ['(1:u32) << (n + 27) >> 30', '2'],
      ['(1:u32) << ((n as i32) - 5)', 'shift count -1 is negative'],
      ['(1:u8) >> (n * 2)', 'shift count 8 is not below the width of u8, 8 bits'],
      ['((true & false) as u32) + n', '4'],
      ['(true ^ false | false) as u32 - n', '-3 does not fit u32'],
      ['(-(n as i8) * 32 - 1) as u32', '-129 does not fit i8'],
    ]) {
      test(e, () => {
        const by = (value: string) => e.replace(/\bn\b/g, value)
        for (const [name, place] of places) {
          expect([name, said(place(by('(4:u32)')))]).toEqual([name, is])
          expect([name, said(`def four = 4:u32\n${place(by('four'))}`)]).toEqual([name, is])
        }
        for (const [name, place] of within) expect([name, said(place(e))]).toEqual([name, is])
      })
    }
  })

  // What the error suggests for a step that is meant to wrap is right, and the
  // number the operation gives where it runs
  test('the way to wrap that an error gives compiles to the wrapped number', () => {
    let seen = 0
    for (const [type, bits, signed] of [['u8', 8], ['i8', 8, 1], ['u16', 16], ['i16', 16, 1], ['u32', 32], ['i32', 32, 1], ['u64', 64], ['i64', 64, 1], ['u128', 128], ['u512', 512]] as [string, number, number?][]) {
      const max = (1n << BigInt(bits - (signed ?? 0))) - 1n
      const min = signed ? -max - 1n : 0n
      const of = (n: bigint) => `(${n}:${type})`
      const steps: [string, bigint][] = [
        [`${of(max)} + 1`, max + 1n], [`${of(min)} - 1`, min - 1n], [`${of(max)} * 3`, max * 3n], [`${of(max)} << 1`, max << 1n],
        [`${of(max - 5n)} << ${bits - 1}`, (max - 5n) << BigInt(bits - 1)], [`${of(max)} << (${bits} - 3)`, max << BigInt(bits - 3)],
        ...(signed
          ? [[`-${of(min)}`, -min], [`abs(${of(min)})`, -min], [`${of(min)} / ${of(-1n)}`, -min], [`${of(min)} << 1`, min << 1n], [`${of(-5n)} << ${bits - 1}`, -5n << BigInt(bits - 1)]] as [string, bigint][]
          : [[`-${of(5n)}`, -5n], [`~${of(0n)} << 2`, max << 2n]] as [string, bigint][]),
      ]
      for (const [step, exact] of steps) {
        const { errors } = check(`func f() -> ${type} => ${step}`)
        expect([type, step, errors.length, errors[0]?.startsWith(`${exact} does not fit ${type}: `)]).toEqual([type, step, 1, true])
        if (step.includes('/')) { // which would trap, and has no other meaning
          expect(errors).toEqual([`${exact} does not fit ${type}: a constant does not wrap`])
          continue
        }
        const { errors: more, globals } = check(`global g: ${type} = ${/ write (.*)$/.exec(errors[0])?.[1]}`)
        expect([errors[0], more]).toEqual([errors[0], []])
        expect([errors[0], globals().some((v) => v.kind === 'int' && v.value === (signed ? BigInt.asIntN(bits, exact) : BigInt.asUintN(bits, exact)))]).toEqual([errors[0], true])
        seen++
      }
    }
    expect(seen).toBeGreaterThan(80)
  })

  // In a generic it gives the form, as each instance has another number
  test('and so does the way to wrap that it gives in a generic', () => {
    for (const [type, n, step, wide, is] of [
      ['u8', 200, 'n + 100', '(n as u64) + 100', 44], ['u8', 3, 'n - 5', '(n as i64) - 5', 254], ['i8', -128, '-n', '-(n as i64)', -128], ['u16', 60000, 'n * 3', '(n as u64) * 3', 48928],
      ['i32', 2147483647, 'n + 1', '(n as i64) + 1', -2147483648], ['u32', 0, 'n - 1', '(n as i64) - 1', 4294967295], ['u32', 4000000000, 'n * 7', '(n as u64) * 7', 2230196224], ['u64', 2, 'n * 0xffffffffffffffff', '(n as u128) * 0xffffffffffffffff', 18446744073709551614n],
    ] as [string, number, string, string, number | bigint][]) {
      const source = (e: string) => `func f(comptime n: ${type}) -> ${type} => ${e}\nexport func g() -> ${type} => f(${n})`
      const { errors } = check(source(step))
      expect([step, errors.length, errors[0]?.endsWith(`To wrap, compute it in ${/as (\w+)/.exec(wide)?.[1]} and write to ${type} after it, in f(n = ${n})`)]).toEqual([step, 1, true])
      const after = check(source(`(${wide}) to ${type}`))
      expect([step, after.errors]).toEqual([step, []])
      expect([step, after.globals().some((v) => v.kind === 'int' && v.value === BigInt(is))]).toEqual([step, true])
    }
    // Bits that are dropped have one that needs no wider type
    const shifted = (e: string) => check(`func f(comptime n: u64) -> u64 => ${e}\nexport func g() -> u64 => f(60)`)
    expect(shifted('0xff:u64 << n').errors).toEqual([`${0xffn << 60n} does not fit u64: a constant does not wrap. To drop the bits past it, write ((0xff:u64) & (~0:u64 >> n)) << n, in f(n = 60)`])
    expect(shifted('((0xff:u64) & (~0:u64 >> n)) << n').errors).toEqual([])
  })

  test('a type with a name has its own', () => {
    const said = (e: string) => check(`type Byte = u8\ntype Small = i8\n${e}`).errors.map((m) => m.replace(/: a constant does not wrap\./, ''))
    expect(said('func f() -> Byte => (200:Byte) + 100')).toEqual(['300 does not fit Byte To wrap, write 44:Byte'])
    expect(said('func f() -> Byte => (200:Byte) << 1')).toEqual(['400 does not fit Byte To drop the bits past it, write 0x90:Byte'])
    expect(said('func f() -> Small => -(-128:Small)')).toEqual(['128 does not fit Small To wrap, write -128:Small'])
    expect(said('func f() -> Byte => 44:Byte\nfunc g() -> Byte => 0x90:Byte\nfunc h() -> Small => -128:Small')).toEqual([])
  })

  test('arithmetic with a value known when the program runs wraps', () => {
    for (const source of [
      'func f() -> u8 { let a: u8 = 200\nreturn a + 100 }', 'func f(a: u8) -> u8 => a + 100', 'global g: u8 = 200\nfunc f() -> u8 => g + 100',
      'func f() -> u8 { let a: u8 = 200\na += 100\na <<= 3\nreturn -a }', 'func f(p: *[0]u8, s: []u8) -> u32 => s.len - 1', 'func f(n: u32) -> i32 => 1 << n',
    ]) expect([source, check(source).errors]).toEqual([source, []])
    // (the value a compound assignment is given is one by itself)
    expect(check('func f(a: u8) -> u8 { a += (200:u8) + 100\nreturn a }').errors).toEqual(['300 does not fit u8: a constant does not wrap. To wrap, write 44:u8'])
    expect(check('func f(p: *[0]u8) -> u32 => p.len - 1').errors).toEqual(['-1 does not fit u32: a constant does not wrap. To wrap, write 4294967295:u32'])
  })

  test('an argument of a generic type is the number it is in a length', () => {
    const g = 'func G(comptime n: u32) -> type => (a: [n]u8)\n'
    // One type, whatever it is written as, also to a generic
    expect(check(`${g}func k(p: *G(300)) -> u32 => p.a.len
func i(comptime n: u32, p: *G(n)) -> u32 => n
func s(comptime T: type) -> u32 => sizeof(T)
export func f(p: *G((200:u16) + 100)) -> u32 => k(p) + i(p) + s(G(300)) + s(G((200:u16) + 100))`).errors).toEqual([])
    const { wat } = check(`${g}func s(comptime T: type) -> u32 => sizeof(T)\nexport func f() -> u32 => s(G(300)) + s(G((200:u16) + 100))`)
    expect(wat().match(/\(func \$s</g)).toHaveLength(1)
    expect(check(`${g}func f(p: *G((200:u16) + 100)) -> u32 => p.b`).errors).toEqual(["no field 'b' on type *G(300)"])
    // It has to fit the parameter's type too
    const h = 'func H(comptime n: u8) -> type => *[n]u8\nfunc R(comptime n: u32#10) -> type => *[n]u8\n'
    expect(code(`${h}func f(p: R(max((4:u32) - 2, 3))) -> u32 => p.len`)).toBe('(i32.const 3)')
    expect(check(`${h}func f(p: R((250:u16) + 10)) -> u32 => p.len`).errors).toEqual(["argument 1 of 'R': cannot assign u16 to u32#10: 260 does not fit"])
    expect(check(`${h}func f(p: R(12)) -> u32 => p.len`).errors).toEqual(["argument 1 of 'R': cannot assign int(12) to u32#10"])
  })

  test('a number that is refused has one error, in every place', () => {
    for (const [e, is] of [
      ['(1:u32) << 33', 'shift count 33 is not below the width of u32, 32 bits'], ['(1:u32) << 5000:u32', 'shift count 5000 is not below the width of u32, 32 bits'],
      ['(1:u8) << -1:i32', 'shift count -1 is negative'], ['(1:u32) <<< 32:u32', 'shift count 32 is not below the width of u32, 32 bits'], ['-(128:i8)', 'cannot assign int(128) to i8'], ['300:u8', 'cannot assign int(300) to u8'],
    ]) {
      for (const source of [
        `func f() -> u32 => [1:u8; ${e}].len`, `func f(p: *[${e}]u8) {}`, `func f(x: u32#(${e})) {}`, `def d = ${e}\nfunc f() -> u32 => d as u32`, `global g = ${e}`, `data d = [${e}]`,
        `func G(comptime n: u32) -> type => *[n]u8\nfunc f(p: G(${e})) {}`, `func g(comptime n: u32) -> u32 => n\nfunc f() -> u32 => g(${e})`,
      ]) expect([source, check(source).errors]).toEqual([source, [is]])
    }
  })

  test('a count known only when the program runs is taken as it is', () => {
    for (const source of ['func f(x: u32, n: u32) -> u32 => x << n', 'func f(x: u32) -> u32 {\nlet k = 33:u32\nreturn x >> k }', 'global k = 33:u32\nfunc f(x: u32) -> u32 => x <<< k'])
      expect([source, check(source).errors]).toEqual([source, []])
    for (const source of ['def k = 33:u32\nfunc f(x: u32) -> u32 {\nx <<= k\nreturn x }', 'func f(x: u32, p: *[33]u8) -> u32 => x << p.*.len', 'func g(comptime n: u32, x: u32) -> u32 => x >>> n\nfunc f(x: u32) -> u32 => g(33, x)'])
      expect([source, check(source).errors[0]]).toEqual([source, expect.stringContaining('shift count 33 is not below the width of u32, 32 bits')])
  })

  // However the array is reached, and though reaching it runs
  test('the length of a fixed array is a constant that does not wrap', () => {
    const before = 'type R = (k: u8, items: [1]u8)\nglobal a = [1:u8]\nglobal r: R = (1, [1:u8])\nimport "env" "h" func h() -> *[1]u8\n'
    for (const length of ['p.len', 'p.*.len', 's.items.len', 'a.len', 'r.items.len', 'h().len', '(h()).*.len', '[k, k].len - 1', '(p.*.len as u32)']) {
      const f = (e: string) => `${before}func f(p: *[1]u8, s: *R, k: u8) -> u32 => ${e}`
      expect([length, check(f(`${length} - 2`)).errors]).toEqual([length, [expect.stringMatching(/^-1 does not fit u32: a constant does not wrap/)]])
      expect([length, check(f(`${length} - 1 + 1 << 31`)).errors]).toEqual([length, []])
      expect([length, check(f(`1:u32 << (${length} + 31)`)).errors]).toEqual([length, ['shift count 32 is not below the width of u32, 32 bits']])
    }
    // What reaches it still runs, once
    expect(code(`${before}func f() -> u32 => h().len + 4`)).toContain('call $h')
    expect(check(`${before}func f() -> u32 => h().len - 2`).errors).toEqual(['-1 does not fit u32: a constant does not wrap'])
    expect(check(`${before}def d = h().len`).errors).toEqual(['def value must be a compile-time constant'])
  })

  test('in a generic, an error says nothing that is right for one instance alone', () => {
    const only = (is: string, at: string) => [`${is}: a constant does not wrap, in ${at}`]
    expect(check('func f(comptime T: int) -> T => 100:T + 100\nexport func g() -> i8 => f(i8)').errors).toEqual(only('200 does not fit i8', 'f(T = i8)'))
    expect(check('func f(comptime T: int) -> T => 0:T - 1\nexport func g() -> u8 => f(u8)').errors).toEqual(only('-1 does not fit u8', 'f(T = u8)'))
    expect(check(`func f(comptime n: u512) -> u512 => n + 1\nexport func g() -> u512 => f(~0:u512)`).errors[0]).toStartWith(`${1n << 512n} does not fit u512: a constant does not wrap, in f(n = `)
    expect(check('func f(comptime n: i64) -> i64 => n - 1\nexport func g() -> i64 => f(-9223372036854775808)').errors).toEqual(only('-9223372036854775809 does not fit i64', 'f(n = -9223372036854775808)'))
    expect(check('func G(comptime T: type) -> type => *[sizeof(T) - 2]u8\nfunc f(p: G(u8)) {}').errors).toEqual(only('-1 does not fit u32', 'G(u8)'))
    // (one that is the same for each is the declaration's, and has its number)
    expect(check('func f(comptime n: u32) -> u8 => 200:u8 + 100\nexport func g() -> u8 => f(1)').errors).toEqual(['300 does not fit u8: a constant does not wrap. To wrap, write 44:u8'])
  })

  test('a parameter whose type another decides says which number is wrong, and where it is given', () => {
    for (const [source, at] of [
      ['func f(comptime n: u32, comptime m: u32#(n - 1)) -> u32 => m\nfunc g() -> u32 => f(0, 0)', 'f(n = 0)'],
      ['func f(comptime n: u32, comptime m: u32#(n - 1), p: *[n]u8, q: *[m]u8) -> u32 => m\nfunc g(p: *[0]u8) -> u32 => f(p, p)', 'f(n = 0)'],
      ['func G(comptime n: u32, comptime m: u32#(n - 1)) -> type => [m]u8\nfunc g(p: *G(0, 0)) {}', 'G(n = 0)'],
    ]) {
      const { errors } = typecheck(parse(source).module as AST.Module, { source })
      expect(errors.map((e) => e.message)).toEqual([`-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it, in ${at}`])
      expect(errors[0].notes?.map((n) => [n.message, n.offset > source.indexOf('func g')])).toEqual([['required from', true]])
    }
  })
})
