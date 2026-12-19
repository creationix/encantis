// One value laid out in a cell, as the one element of an array is (reference
// 3.2, #661), and whatever the checker accepts in static storage is compiled
import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { readsBack } from './data-readback'
import { parse } from './parser'
import { runTestsOfSource, wasmOfSource } from './test-utils'

const errs = (source: string) => {
  const { module, errors } = parse(source)
  expect({ source, errors }).toEqual({ source, errors: [] })
  return typecheck(module!, { includeTests: false }).errors.map((e) => e.message)
}

const BEFORE = `type Pt = (x: u8, y: u32)
type S = (s: []u8, n: u32)
enum E { A, B(v: []u8), C(n: u32) }
data d8 = [1:u8, 2, 3, 4]
data ds: []u8 = "hey"
data dn = 5:u32
def k = 3
func at(s: []u8, i: u32) -> u32 => if let x = s[i] { x as u32 } else { 999 }
func same(s: []u8, len: u32, first: u32, last: u32) -> bool => s.len == len && at(s, 0) == first && at(s, len - 1) == last
`

// Each slice a cell can be given, with its length, first and last byte
const SLICES: Record<string, string> = {
  '"ab"': "2, 'a', 'b'", '&"ab"': "2, 'a', 'b'", '("ab")': "2, 'a', 'b'", 'x"0102"': '2, 1, 2', '[7]': '1, 7, 7', '[1, 2]': '2, 1, 2', '&[1, 2]': '2, 1, 2', '&[1, 2, 3]:[]u8': '3, 1, 3',
  '[9; 3]': '3, 9, 9', '["ab", "cd"]': "4, 'a', 'd'", '(d8, 2)': '2, 1, 2', ds: "3, 'h', 'y'", d8: '4, 1, 4', 'd8[1..3]': '2, 2, 3', '"hey"[1..]': "2, 'e', 'y'", 'd8 as []u8': '4, 1, 4',
}

describe('a cell that holds a slice', () => {
  test('from each form of it, in data, a global and a function', async () => {
    const forms = Object.entries(SLICES)
    // & takes a literal alone, and data holds no address with no place
    const literal = (value: string) => /^["[x(]/.test(value) && !value.includes('..') && !value.includes(' as ')
    const addressed = forms.filter(([value]) => literal(value))
    const asserts = (name: string, of: [string, string][], read: (name: string) => string) => of.map(([, is], i) => `  assert same(${read(`${name}${i}`)}, ${is})`).join('\n')
    const source = `${BEFORE}${forms.map(([value], i) => `data a${i}: *[]u8 = ${value}\ndata o${i}: *?[]u8 = ${value}\ndata s${i}: *[1][]u8 = [${value}]`).join('\n')}
${addressed.map(([value], i) => `data p${i}: **[]u8 = &${value}\nglobal g${i}: *[]u8 = &${value}`).join('\n')}
test "data" {
${asserts('a', forms, (n) => `${n}.*`)}
${asserts('s', forms, (n) => `${n}[0]`)}
${asserts('o', forms, (n) => `(${n}.* ?? "")`)}
}
test "addressed" {
${asserts('p', addressed, (n) => `${n}.*.*`)}
${asserts('g', addressed, (n) => `${n}.*`)}
}
test "in a function" {
${addressed.map(([value], i) => `  let v${i}: *[]u8 = &${value}`).join('\n')}
${asserts('v', addressed, (n) => `${n}.*`)}
}
`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['data', 'addressed', 'in a function'], failed: [] })
  })

  test('none, a slice of slices, a placed cell and a writable one', async () => {
    const source = `${BEFORE}data empty: *?[]u8 = none
data unset: *mut ?*u8 = mut none
data names: *[][]u8 = ["ab", "cde"]
data placed: *[]u8 @ 1024 = "ab"
data after: *u8 @ 1032 = 7
data held: *mut []mut u8 = mut [7, 8]
data point: *[2]u8 = [5, 6]
data inner: **[2]u8 = [5, 6]
data five: *mut *u32 = mut 5
data pair: *mut *Pt = mut (1, 2)
test "cells" {
  assert if let _ = empty.* { false } else { true }
  assert names.*.len == 2 && same(names.*[1] ?? "", 3, 'c', 'e')
  assert placed as u32 == 1024 && same(placed.*, 2, 'a', 'b') && after.* == 7
  if let p = &held.*[1] { p.* = 9 }
  assert same(held.*, 2, 7, 9)
  held.* = held.*[..1] ?? held.*
  assert held.*.len == 1 && inner.*[1] == point[1]
  assert five.*.* == 5 && pair.*.y == 2
}
`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['cells'], failed: [] })
  })

  test('a string with its type written, and the slice of one', async () => {
    const source = `${BEFORE}global a: *[]u8 = &"ab":[]u8
global b: *[]u8 = &"ab":*[2]u8
global c: []u8 = &"ab":*[2]u8
global d: ?[]u8 = &"ab":*[2]u8
data e: *[1]*[]u8 = [&"ab":[]u8]
func give() -> []u8 => &"ab":*[2]u8
test "cells" {
  let f: *[]u8 = &"ab":[]u8
  let g: *[]u8 = &"ab":*[2]u8
  assert same(a.*, 2, 'a', 'b') && same(b.*, 2, 'a', 'b') && same(c, 2, 'a', 'b') && same(d ?? "", 2, 'a', 'b')
  assert same(e[0].*, 2, 'a', 'b') && same(f.*, 2, 'a', 'b') && same(g.*, 2, 'a', 'b') && same(give(), 2, 'a', 'b')
}
`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['cells'], failed: [] })
  })

  test('its elements are constants, as those of a slice in an array are', () => {
    expect(errs('func f(x: u8) {\n  let p: *[]u8 = &[x, 9]\n}')).toEqual(['an element of *[]u8 is laid out at compile time: its values must be constants'])
    expect(errs('func f(x: u8) {\n  let p: **[2]u8 = &[x, 9]\n}')).toEqual(['an element of **[2]u8 is laid out at compile time: its values must be constants'])
    // (known once the module is laid out is known: the address of data, part of a string)
    expect(errs('data ds: []u8 = "hey"\nfunc f() {\n  let p: *[1][][]u8 = &[[ds, "ab"[..1], &[1, 2]]]\n}')).toEqual([])
    expect(errs('func f(x: u8) {\n  let p: *[1][]u8 = &[[x, 9]]\n}')).toEqual(['an element of *[1][]u8 is laid out at compile time: its values must be constants'])
  })
})

describe('a cell of any other type', () => {
  test('takes a value known once the module is laid out', async () => {
    const source = `${BEFORE}data w: *u32 = k + 1
data size: *u32 = sizeof(u64)
data second: **u8 = &d8[1]
data spot: *E = C(7)
data unit: *E = A
test "cells" {
  assert w.* == 4 && size.* == 8 && second.*.* == 2
  assert if let C(n) = spot.* { n == 7 } else { false }
  assert if let A = unit.* { true } else { false }
}
`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['cells'], failed: [] })
  })

  test('and no other', () => {
    expect(errs('func two() -> u32 => 2\ndata a: *u32 = two()')).toEqual(["data 'a' is laid out at compile time: its values must be constants"])
    expect(errs('data a: *u32 = [1]')).toEqual(['cannot assign [1]int(1) to u32'])
    expect(errs('func two() -> u32 => 2\ndata a = two()')).toEqual(['data value must be a literal (array, string, tuple, or scalar)'])
    expect(errs(`${BEFORE}data a: *[!]u8 = d8`)).toEqual(['data value must be a literal (array, string, tuple, or scalar)'])
    expect(errs('def k = 2\ndata a: *mut u32 = k + 1')).toEqual(['data value must be a literal (array, string, tuple, or scalar)'])
  })
})

describe('what is checked is compiled', () => {
  // An array is one element: no number, struct or variant, nor what a pointer
  // to one of them points to
  test('an array fits only where an element is several', async () => {
    const refused: [string, string][] = [
      ['data a: *[2]Pt = [[(1, 2), (3, 4)]]', '[2](int(1|3), int(2|4)) to Pt'], ['data a: []Pt = [[(1, 2)]]', '[1](int(1), int(2)) to Pt'], ['data a: *[]Pt = &[[(1, 2)]]', '[1](int(1), int(2)) to Pt'],
      ['data a: []Pt = [[(1, 2)]; 2]', '[1](int(1), int(2)) to Pt'], ['data a: []Pt = [[]]', '[0]int() to Pt'], ['data a: []E = [[A, A]]', '[2]E to E'], ['data a: [][]Pt = [[[(1, 2)]]]', '[1](int(1), int(2)) to Pt'],
      ['data a: []u8 = [[1, 2]]', '[2]int(1|2) to u8'], ['data a: [*]u32 = [[1, 2]; 2]', '[2]int(1|2) to u32'], ['data a: []u8 = ["ab", [1]]', '[1]int(1) to u8'], ['data a: [][2]u8 = [[1, 2], [[3, 4]]]', '[2]int(3|4) to u8'],
      ['data a: []*Pt = [[(1, 2)]]', '[1](int(1), int(2)) to *Pt'], ['data a: []*u8 = [[1]]', '[1]int(1) to *u8'], ['data a: []*u8 = ["a"]', '*[1]u8 to *u8'], ['data a: *(p: []u8, n: u8) = ([[1]], 2)', '[1]int(1) to u8'],
      ['func f(x: u8) {\n  let a: []u8 = &[[x, 2]]\n}', '[2]u8 to u8'], ['func f(x: u8) {\n  let a: *[1]Pt = &[[(x, 2)]]\n}', '[1](u8, int(2)) to Pt'],
    ]
    for (const [source, what] of refused) expect({ source, errors: errs(BEFORE + source) }).toEqual({ source, errors: [`cannot assign ${what}`] })
    const source = `${BEFORE}data a: [][2]Pt = [[(1, 2), (3, 4)]]
data b: []u8 = ["ab", 3, "c"]
data c: []*[1]Pt = [[(1, 2)], [(3, 4)]]
test "arrays" { assert a.len == 1 && b.len == 4 && c.len == 2 }
`
    expect(await runTestsOfSource(source)).toEqual({ ran: ['arrays'], failed: [] })
  })

  test('a number or a tuple is no struct or enum it is not', () => {
    for (const [source, message] of [
      ['data a: []Pt = [1]', 'cannot assign int(1) to Pt'], ['data a: []E = [5]', 'cannot assign int(5) to E'], ['data a: []E = [(1, 2)]', 'cannot assign (int(1), int(2)) to E'],
      ['data a: []E = [d8]', 'cannot assign *[4]u8 to E'], ['data a: []*[]u8 = ["ab"; 2]', 'cannot assign a string literal to *[]u8: write & before it, for a cell that holds its slice'],
    ]) expect({ source, errors: errs(BEFORE + source) }).toEqual({ source, errors: [message] })
  })

  test('what is placed takes the bytes it is laid out as', () => {
    const sizes: [string, number][] = [
      ['*[2]Pt @ 16 = [(1, 2), (3, 4)]', 10], ['[]u8 @ 16 = ["ab", 3, "c"]', 4], ['[]u8 @ 16 = ["ab"; 3]', 6], ['*[!]u8 @ 16 = ["ab", "c"]', 4], ['[][]u8 @ 16 = ["ab", "c"]', 16], ['[][]u8 @ 16 = ["ab"; 5]', 40],
      ['*[]u8 @ 16 = "abcdefghijk"', 8], ['*E @ 16 = C(7)', 9], ['[]*Pt @ 16 = [&(1, 2); 3]', 12], ['*[2][3]u8 @ 16 = ["abc", "def"]', 6], ['*[3]*mut u32 @ 16 = [mut 5; 3]', 12],
    ]
    for (const [a, size] of sizes) for (const at of [16 + size - 1, 16 + size]) {
      const source = `${BEFORE}data a: ${a}\ndata b @ ${at} = 9:u8`
      expect({ source, errors: errs(source) }).toEqual({ source, errors: at < 16 + size ? [`cannot place b at ${at}: it overlaps a, at 16 to ${16 + size}`] : [] })
    }
    // (a repeat is counted, not written out)
    expect(errs('data a: []u8 @ 8 = [7; 4294967000]\ndata b: []u32 @ 4294966000 = [7; 4000000000]')).toEqual(['cannot place b at 4294966000: its 16000000000 bytes do not fit in a 4 GiB memory'])
  })

  test('an address, or elements of another size, are none of the elements', () => {
    for (const [source, message] of [
      // A type written on a string or an array changes nothing of its bytes
      ['data a: *[2][2]u32 = ["ab":*[2]u8; 2]', 'cannot assign a string of 2 bytes to [2]u32'],
      ['data a: [][2]u32 = ["ab":[]u8; 2]', 'cannot assign a string of 2 bytes to [2]u32'],
      ['data a: []*u32 = [[1, 2]:*[2]u8; 2]', 'cannot assign *[2]u8 to *u32'],
      ['data a: []Pt = [&(3, 4)]', 'cannot assign *(int(3), int(4)) to Pt'], ['data a: []Pt = [&[1, 2]]', 'cannot assign *[2]int(1|2) to Pt'],
      ['data a: []**u8 = ["abcd"]', 'cannot assign a string literal to **u8: write & before it, for a cell that holds its address'],
      ['data a: []*[2]u8 = [[1, 2, 3]]', 'cannot assign 3 elements to *[2]u8'],
    ]) {
      const errors = errs(BEFORE + source)
      expect({ source, errors: [...new Set(errors)] }).toEqual({ source, errors: [message] })
    }
  })

  // Every type of a cell or an element with every form of a literal: either
  // the checker refuses it, or what is read back through the type is what the
  // source says, beside data written over and with no two entries overlapping
  // (data-readback.ts)
  test('and is of its type and value, for each type and each literal', async () => {
    const types = ['u32', 'Pt', 'S', 'E', '[2]u8', '[2]u32', '*u8', '*Pt', '*[2]u8', '[]u8', '?[]u8', '[]u32', '[][]u8', '*[]u8', '**u8', '(u32, u8)', 'Num', 'Sl', '*Sl', 'Q', 'Ar', 'Pa', 'Box(u8)', '*Box(Sl)']
    const values = ['5', 'none', '"ab"', '[1, 2]', '[]', '[[1, 2], [3, 4]]', '["ab", "cd"]', '["ab"; 2]', '[(1, 2)]', '[[(1, 2), (3, 4)]]', '&5', '&[1, 2]', '&"ab"', '(1, 2)', '(d8, 2)', '("ab", 2)', '(1, "ab")', '("ab", ["cd"])', 'Pt(1, 2)', '[Pt(1, 2)]', 'B("ab")', 'ds', 'd8[..2]', '&d8[1]', 'k + 1', '"ab":[]u8', '"ab":*[2]u8', '[1, 2]:*[2]u8', '"ab"[..1]']
    const declared = ['data a: *T = ', 'data a: []T = ', 'data a: *[2]T = ', 'data a: *[1]T = ', 'data a: [*]T = ', 'data a: *T @ 16 = ', 'data a: []T @ 16 = ', 'global a: T = ', 'global a: []T = ', 'data a: *mut T = mut ', 'let a: *T = ', 'let a: []T = ']
    // (One in seven, for time; DATA_STRIDE=1 is all of them)
    const stride = Number(process.env.DATA_STRIDE ?? 7)
    let [read, at] = [0, 0]
    for (const type of types) for (const declare of declared) for (const value of values) for (const given of [value, `[${value}]`, `[${value}; 2]`, `&${value}`]) {
      if (at++ % stride !== 0) continue
      const declaration = `${declare.replace('T', type)}${given}`
      try {
        if (await readsBack(declaration) instanceof Uint8Array) read++
      } catch (e) {
        throw new Error(`${declaration}\n${(e as Error).message}`)
      }
    }
    expect(read).toBeGreaterThan(100)
  }, 120_000)
})
