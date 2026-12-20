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
  return { errors: result.errors.map((e) => e.message), wat: () => moduleToWat(parsed.module as AST.Module, result, { source }) }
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

describe('a length, a bound and a count are computed exactly', () => {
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
    ['(200:u8) + 100', 300],
    ['(2:u8) * 200', 400],
    ['(1:i32) - 3 + 4', 2],
    ['max(sizeof(u32) - 9, 8)', 8],
    ['((4:u32) - 9) & 7', 3],
    ['abs((4:i32) - 9)', 5],
    ['((4:u32) - 9) as u8', 251],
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

  for (const [n, is] of [['(4:u32) - 9', -5], ['sizeof(u32) - 9', -5], ['((4:u32) - 9) / 2', -2], ['min((4:u32) - 9, 8)', -5], ['-(4:i32)', -4]] as const) {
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
    for (const source of [
      `func g(comptime n: u32, p: *u32#(n + 1)) -> u32 => p.*\nexport func f(p: *u32) -> u32 => g(${max}, p)`,
      `func g(comptime n: u32) -> u32 { let p = 64 as *u32#(n + 1)\nreturn p.* }\nexport func f() -> u32 => g(${max})`,
      `func G(comptime n: u32) -> type => *u32#(n + 1)\nexport func f(p: G(${max})) -> u32 => p.*`,
    ]) expect(check(source).errors).toEqual([])
    expect(check('func G(comptime n: u32) -> type => *[sizeof(u32) - n]u8\nfunc f(p: G(9)) -> u32 => p.len').errors).toEqual(['array length cannot be negative: it is -5, in G(9)'])
    expect(check('func g(comptime n: u32) -> u32 { let p = 64 as *[sizeof(u32) - n]u8\nreturn p.len }\nexport func f() -> u32 => g(9)').errors).toEqual(['array length cannot be negative: it is -5, in g(n = 9)'])
  })

  test('a value parameter has its type in a generic type, as in a function', () => {
    expect(code('func G(comptime n: u8) -> type => *[~n]u8\nfunc f(p: G(4)) -> u32 => p.len')).toBe('(i32.const 251)')
    expect(code('func G(comptime n: u8) -> type => *[n + 1]u8\nfunc f(p: G(255)) -> u32 => p.len')).toBe('(i32.const 256)')
  })

  test('an argument of a generic type is a number in a type', () => {
    const g = 'func G(comptime n: u32) -> type => *[n]u8\n'
    const wraps = (n: number) => [`argument 1 of 'G': cannot assign int(${n}) to u32`]
    expect(check(`${g}func f(p: G((4:u32) - 9)) -> u32 => p.len`).errors).toEqual(wraps(-5))
    expect(check(`${g}def short = (4:u32) - 9\nfunc f(p: G(short)) -> u32 => p.len`).errors).toEqual(wraps(-5))
    expect(check(`${g}func H(comptime n: u32) -> type => (g: G(n - 9))\nfunc f(p: H(4)) -> u32 => p.g.len`).errors).toEqual([`${wraps(-5)[0]}, in H(4)`])
    expect(check(`${g}func h(comptime n: u32) -> u32 { let p = 64 as G(n - 9)\nreturn p.len }\nexport func f() -> u32 => h(4)`).errors).toEqual([`${wraps(-5)[0]}, in h(n = 4)`])
    expect(code(`${g}func f(p: G(((4:u32) - 9) as u32)) -> u32 => p.len`)).toBe('(i32.const 4294967291)')
  })

  // One expression is one number, or one error, wherever a type or a count
  // has it: written out, through defs, in a generic type and in an instance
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
      ['the type of an argument', (e) => `${G}func f(p: (G(${e}), u8)) -> u32 => p.0.nope`],
    ]
    const within: [string, (e: string) => string][] = [
      ['the body of a generic type', (e) => `func H(${n}) -> type => *[${e}]u8\nfunc f(p: H(4)) -> u32 => p.len`],
      ['an argument in a generic type', (e) => `${G}func H(${n}) -> type => (g: G(${e}))\nfunc f(p: H(4)) -> u32 => p.g.len`],
      ['the signature of an instance', (e) => `func g(${n}, p: ?*[${e}]u8) -> u32 => if let q = p { q.len } else { 0 }\nexport func f() -> u32 => g(4, none)`],
      ['the body of an instance', (e) => `func g(${n}) -> u32 { let p = 64 as *[${e}]u8\nreturn p.len }\nexport func f() -> u32 => g(4)`],
      ['a count in an instance', (e) => `func g(${n}) -> u32 => [1:u8; ${e}].len\nexport func f() -> u32 => g(4)`],
      ['an argument in an instance', (e) => `${G}func g(${n}) -> u32 { let p = 64 as G(${e})\nreturn p.len }\nexport func f() -> u32 => g(4)`],
      ['a bound in an instance', (e) => `func g(${n}) -> u32#(n - 3) { let p = 64 as *u32#(${e})\nreturn p.* }\nexport func f() -> u32 => g(4)`],
    ]
    // What a program says its number is: what its code or its one error has
    const said = (source: string): string => {
      const { errors, wat } = check(source)
      if (errors.length === 0) return /\(i32\.const (\d+)\)\s*\)/.exec(wat().replaceAll('(i32.const 64)', ''))?.[1] ?? 'nothing'
      const one = errors.filter((e, i) => errors.indexOf(e) === i)
      if (one.length > 1) return one.join('\n')
      const is = /cannot assign u32#(\d+) to u32#1\b|\*\[(\d+)\]u8|G\((\d+)\)/.exec(one[0])
      if (is) return is[1] ?? is[2] ?? is[3]
      return /it is -\d|int\(-\d|u32#-\d|cannot be negative/.test(one[0]) ? 'negative' : /divides by zero|shift count -1 is negative/.exec(one[0])?.[0] ?? one[0]
    }
    for (const [e, is] of [
      ['(n as u8) * 50 + 100', '300'],
      ['((n as u8) * 50 + 100) * 2', '600'],
      ['max(n - 9, 3)', '3'],
      ['abs(n - 9)', '5'],
      ['n - 9 + 10', '5'],
      ['((n + 1) << 30) >> 30', '5'],
      ['(n - 9) as u8', '251'],
      ['~n & 255', '251'],
      ['n - 9', 'negative'],
      ['(n - 9) / 2', 'negative'],
      ['(1:u32) << (n - 5)', 'shift count -1 is negative'],
      ['2 + ((1:u32) << (n - 5))', 'shift count -1 is negative'],
      ['64 / (max(n - 9, 3) - 3)', 'divides by zero'],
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

  test('an argument of a generic type is the number it is in a length', () => {
    const g = 'func G(comptime n: u32) -> type => (a: [n]u8)\n'
    // One type, whatever it is written as, also to a generic
    expect(check(`${g}func k(p: *G(300)) -> u32 => p.a.len
func i(comptime n: u32, p: *G(n)) -> u32 => n
func s(comptime T: type) -> u32 => sizeof(T)
export func f(p: *G((200:u8) + 100)) -> u32 => k(p) + i(p) + s(G(300)) + s(G((200:u8) + 100))`).errors).toEqual([])
    const { wat } = check(`${g}func s(comptime T: type) -> u32 => sizeof(T)\nexport func f() -> u32 => s(G(300)) + s(G((200:u8) + 100))`)
    expect(wat().match(/\(func \$s</g)).toHaveLength(1)
    expect(check(`${g}func f(p: *G((200:u8) + 100)) -> u32 => p.b`).errors).toEqual(["no field 'b' on type *G(300)"])
    // It has to fit the parameter's type, and only it
    const h = 'func H(comptime n: u8) -> type => *[n]u8\nfunc R(comptime n: u32#10) -> type => *[n]u8\n'
    expect(check(`${h}func f(p: H((200:u8) + 100)) -> u32 => p.len`).errors).toEqual(["argument 1 of 'H': cannot assign int(300) to u8"])
    expect(code(`${h}func f(p: R(max((4:u32) - 9, 3))) -> u32 => p.len`)).toBe('(i32.const 3)')
    expect(check(`${h}func f(p: R((250:u8) + 10)) -> u32 => p.len`).errors).toEqual(["argument 1 of 'R': cannot assign int(260) to u32#10"])
    expect(check(`${h}func f(p: R(12)) -> u32 => p.len`).errors).toEqual(["argument 1 of 'R': cannot assign int(12) to u32#10"])
  })

  test('a count that is refused has one error', () => {
    expect(check('func f() -> u32 => [1:u8; (1:u32) << 33].len').errors).toEqual(['shift count 33 is not below the width of u32, 32 bits'])
  })
})
