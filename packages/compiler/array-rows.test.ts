// A row of an array of arrays is its value at any index, wherever the array
// lies, and &row its address (reference 2.5 Nesting, 9.6, #696).

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { moduleToWat } from './codegen'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

const HEAD = `memory 1
type Box = (id: u8, rows: [4][7]u8, cube: [2][3][4]u8)
data here: *mut Box = mut (1, [[0; 7]; 4], [[[0; 4]; 3]; 2])
func row() -> [7]u8 => [1; 7]
func sum(s: []u8) -> u32 {
  let t: u32 = 0
  for x in s { t += x }
  return t
}
func size(comptime T: type, s: []T) -> u32 => s.len
func first(comptime T: type, comptime n: u32, s: *[n]T) -> T => s[0]
`
const ARGS = 'p: *mut Box, q: *Box, m: *mut [4][7]u8, bs: *mut [4]Box, mm: *mut [2][3][4]u8, i: u32#2, j: u32#2, n: u32, v: [7]u8'
// Statements are written on one line, a ; between them (no repeat's)
const BREAKS = /; (?=let |return |for |[pr][.[])/g
const source = (body: string) => `${HEAD}func f(${ARGS}) {\n  ${body.replace(BREAKS, '\n  ')}\n}\n`

// What a body is told: 'ok', with code made for it, or its errors. A body the
// check accepts is one that compiles.
function told(body: string): string {
  const parsed = parse(source(body))
  if (parsed.errors.length > 0 || !parsed.module) return 'not parsed'
  const result = typecheck(parsed.module)
  if (result.errors.length > 0) return result.errors.map((e) => e.message).join('\n')
  expect(() => moduleToWat(parsed.module as NonNullable<typeof parsed.module>, result)).not.toThrow()
  return 'ok'
}

const NO_VALUE = (index: string) => `cannot assign [7]u8 to []u8: write &${index} for its address`

describe('a row is the value of the array there', () => {
  for (const [body, want] of [
    // Assigned: from a place, a value, a call, a literal
    ['m[i] = m[j]'], ['p.rows[i] = p.rows[j]'], ['p.rows[i] = v'], ['p.rows[i] = row()'], ['p.rows[i] = [1; 7]'], ['p.rows[i] = [1, 2, 3, 4, 5, 6, 7]'],
    ['p.rows[1] = p.rows[2]'], ['p.rows[1] = v'], ['p.rows[1] = p.rows[j]'], ['p.rows[i] = p.rows[2]'], ['p.rows[i] = m[j]'], ['m[i] = p.rows[j]'],
    ['here.rows[i] = v'], ['p.*.rows[i] = v'], ['p.rows[i] = if n > 1 { v } else { p.rows[j] }'],
    // Deeper, and in an array of structs
    ['p.cube[i] = p.cube[j]'], ['p.cube[i][j] = p.cube[j][i]'], ['p.cube[1][j] = [1; 4]'], ['p.cube[i][1] = [1; 4]'], ['p.cube[i][1][2] = 3'],
    ['mm[i] = mm[j]'], ['mm[i][j] = mm[j][i]'], ['mm[i][1] = [1; 4]'], ['mm[1][j] = [1; 4]'],
    ['bs[i].rows[j] = v'], ['bs[i].rows = p.rows'], ['bs[i].rows[1] = v'], ['bs[i].rows[j] = bs[j].rows[i]'],
    // A swap goes through a variable
    ['let r = p.rows[i]; p.rows[i] = p.rows[j]; p.rows[j] = r'],
    ['(p.rows[i], p.rows[j]) = (p.rows[j], p.rows[i])', 'not parsed'], ['(m[1], m[2]) = (m[2], m[1])', 'not parsed'],
    // Nothing is added to a row, and nothing but a row is assigned to it
    ['p.rows[i] += 1', "'+=' cannot be applied to [7]u8 and int(1)"], ['m[i] += 1', "'+=' cannot be applied to [7]u8 and int(1)"], ['p.rows[1] += 1', "'+=' cannot be applied to [7]u8 and int(1)"],
    ['p.rows[i] = 5', 'cannot assign int(5) to [7]u8'],
    ['q.rows[i] = v', 'cannot write through const pointer'],
    ['p.rows[n] = v', 'writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])'],
    ['if let r = &p.rows[n] { r.* = v }'],
    // Read whole
    ['let r: [7]u8 = p.rows[i]'], ['let r: [7]u8 = m[i]'], ['let r: [7]u8 = p.rows[1]'], ['let r: [7]u8 = p.rows[i] ?? v'], ['let r: [7]u8 = p.rows[n] ?? v'],
    ['if let r = p.rows[n] { let z: [7]u8 = r }'], ['if let r = m[n] { let z: [7]u8 = r }'],
    ['for r in p.rows { let z: [7]u8 = r }'], ['for r in m { let z: [7]u8 = r }'], ['let k = p.rows; let a: [7]u8 = k[1]'], ['p.rows[i].len == 7'],
    // In place
    ['p.rows[i][2] = 3'], ['p.rows[i][j] = 3'], ['p.rows[i][..] = 0'], ['p.rows[i][..] = v'], ['p.rows[i][..] = p.rows[j]'], ['m[i][..] = m[j]'], ['p.rows[i][1..3] = [1, 2]'],
    ['let r: []mut u8 = p.rows[i][..]'], ['for x in p.rows[i] { }'], ['let r: *mut [7]u8 = &p.rows[i]'], ['let r: *[7]u8 = &q.rows[i]'], ['let r: *mut [7]u8 = &m[i]'],
    ['for &r in p.rows { r[j] = 2 }'], ['sum(&p.rows[i])'], ['sum(p.rows[i][..])'], ['(&p.rows[i]).sum()'], ['size(&p.rows[i])'], ['first(&p.rows[i])'], ['let x = (&p.rows[i]).ptr'],
    // Its address where its value is given: what to write
    ['sum(p.rows[i])', `argument 1: ${NO_VALUE('p.rows[i]')}`], ['sum(p.rows[1])', `argument 1: ${NO_VALUE('p.rows[1]')}`], ['sum(m[i])', `argument 1: ${NO_VALUE('m[i]')}`],
    ['let r: []u8 = p.rows[i]', NO_VALUE('p.rows[i]')], ['let r: *[7]u8 = p.rows[i]', 'cannot assign [7]u8 to *[7]u8: write &p.rows[i] for its address'],
    ['let r: []u8 = if n > 1 { p.rows[i] } else { &p.rows[1] }', NO_VALUE('p.rows[i]')],
    ['let r: []mut u8 = q.rows[i]', 'cannot assign [7]u8 to []mut u8'], ['sum(v)', 'argument 1: cannot assign [7]u8 to []u8'],
    ['size(p.rows[i])', 'argument 1: cannot assign [7]u8 to []T: write &p.rows[i] for its address'],
    ['first(p.rows[i])', 'argument 1: cannot assign [7]u8 to *[n]T: write &p.rows[i] for its address'],
    ['p.rows[i].sum()', 'receiver: cannot assign [7]u8 to []u8: write (&p.rows[i]) for its address'],
    ['p.rows[i].first()', 'first takes *[7]u8 first; the receiver is a [7]u8: write (&p.rows[i]) for its address'],
    ['&p.rows[i] as [*]u8', "cannot cast [7]u8 to [*]u8: take the array's address first, (&p.rows[i]) as [*]u8"],
    // The .* of the pointer it was
    ['p.rows[i].* = p.rows[j]', "cannot use .* on [7]u8: p.rows[i] is the array's value already, so drop the .*"],
    ['p.rows[i] = p.rows[j].*', "cannot use .* on [7]u8: p.rows[j] is the array's value already, so drop the .*"],
    ['let r = p.rows[i].*', "cannot use .* on [7]u8: p.rows[i] is the array's value already, so drop the .*"],
    ['sum(p.rows[i].*)', "cannot use .* on [7]u8: p.rows[i] is the array's value already, so drop the .*"],
    // A copy a loop or an if let made
    ['for r in p.rows { sum(r) }', 'argument 1: cannot assign [7]u8 to []u8: r is a copy of the element; for its address, loop with for &r'],
    ['for r in p.rows { for x in r { } }', 'cannot iterate over [7]u8: r is a copy of the element; for its address, loop with for &r'],
    ['for r in m { let x = r[i] }', 'dynamic index on value type [7]u8: r is a copy of the element; for its address, loop with for &r'],
    ['if let r = p.rows[n] { for x in r { } }', 'cannot iterate over [7]u8: r is a copy of the element; for its address, write & before it, if let r = &xs[i]'],
  ] as [string, string?][]) {
    test(body, () => {
      const got = told(body)
      if (want?.startsWith('cannot write')) expect(got).toContain('const')
      else expect(got).toBe(want ?? 'ok')
    })
  }
})

// Every place a row can be, given every way a row can be had: accepted, and
// so compiled, wherever the indexes are proven
test('every row takes every row, and the check and the compiler agree', () => {
  const places = (a: string, b: string) => [`p.rows[${a}]`, `m[${a}]`, `here.rows[${a}]`, `bs[${b}].rows[${a}]`, `p.*.rows[${a}]`, `(&bs[${b}]).rows[${a}]`, `(p.rows[${a}])`]
  const indexes = ['i', '1', '(i + j)', 'n', '9']
  const proven = (text: string) => !/\bn\b|9/.test(text)
  // All that one target is given, in one module: a function for each, told
  // apart by where the errors are
  const refused = (bodies: string[]) => {
    let text = HEAD
    const ends = bodies.map((body, i) => {
      text += `func f${i}(${ARGS}) { ${body} }\n`
      return text.length
    })
    const parsed = parse(text)
    expect(parsed.errors).toEqual([])
    const check = typecheck(parsed.module!, { includeTests: false })
    if (check.errors.length === 0) moduleToWat(parsed.module!, check)
    return new Set(check.errors.map((e) => ends.findIndex((end) => e.offset < end)))
  }
  let compiled = 0
  for (const a of indexes) {
    for (const target of places(a, 'j')) {
      if (target.startsWith('(')) continue // (a target starts with a name)
      const values = [...places('j', 'i'), ...places('2', '1'), 'v', 'row()', '[0; 7]', 'p.rows[n] ?? v', 'p.rows[n]', '5', '[1, 2]', 'p.cube[i]', '&p.rows[i]']
      const good = (value: string) => proven(target) && (value.includes('??') || proven(value)) && !['5', '[1, 2]', 'p.cube[i]', '&p.rows[i]'].includes(value)
      const assign = (value: string) => `${target} = ${value}`
      const told = refused(values.map(assign))
      expect([target, values.filter((_, i) => !told.has(i))]).toEqual([target, values.filter(good)])
      // The accepted ones compile
      expect(refused(values.filter(good).map(assign)).size).toBe(0)
      compiled += values.filter(good).length
    }
  }
  expect(compiled).toBe(270)
})

// What a row does is what the same code on its address does, to the byte
describe('a row is reached in place', () => {
  const wasm = (body: string) => wasmOfSource(`export memory 1
type Box = (id: u8, rows: [4][7]u8)
export func f(p: *mut Box, i: u32#4, j: u32#4, k: u32#7, v: u8) -> u32 {
  ${body.replace(BREAKS, '\n  ')}
}`)
  for (const [row, address] of [
    ['return p.rows[i][k]', 'let r = &p.rows[i]; return r[k]'],
    ['return p.rows[i][2]', 'let r = &p.rows[i]; return r[2]'],
    ['p.rows[i][..] = v; return 0', 'let r = &p.rows[i]; r[..] = v; return 0'],
    ['let t: u32 = 0; for x in p.rows[i] { t += x }; return t', 'let t: u32 = 0; for x in &p.rows[i] { t += x }; return t'],
    ['let s = p.rows[i][1..4]; return s.len + (s.ptr as u32)', 'let s = (&p.rows[i])[1..4]; return s.len + (s.ptr as u32)'],
  ]) {
    test(row, async () => {
      const [a, b] = await Promise.all([wasm(row), wasm(address)])
      // (an address held in a let of its own is one more local)
      expect(a.length).toBeLessThanOrEqual(b.length)
    })
  }

  test('a row copied, swapped and walked is the row', async () => {
    const bytes = await wasmOfSource(`export memory 1
type Box = (id: u8, rows: [4][7]u8)
export func copy(p: *mut Box, i: u32#4, j: u32#4) { p.rows[i] = p.rows[j] }
export func swap(p: *mut Box, i: u32#4, j: u32#4) {
  let r = p.rows[i]
  p.rows[i] = p.rows[j]
  p.rows[j] = r
}
export func sums(p: *mut Box) -> u32 {
  let t: u32 = 0
  for r in p.rows { t += r[0] * 10 + r[6] }
  return t
}
export func walk(p: *mut Box) { for &r in p.rows { for &x in r { x.* += 1 } } }
`)
    const exports = new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array(bytes))).exports as Record<string, (...args: number[]) => number> & { memory: WebAssembly.Memory }
    const memory = new Uint8Array(exports.memory.buffer)
    const rows = () => [0, 1, 2, 3].map((r) => [...memory.subarray(65 + r * 7, 72 + r * 7)])
    const set = () => { for (let i = 0; i < 28; i++) memory[65 + i] = i }
    const start = [0, 1, 2, 3].map((r) => Array.from({ length: 7 }, (_, c) => r * 7 + c))
    set()
    exports.copy(64, 3, 1)
    expect(rows()).toEqual([start[0], start[1], start[2], start[1]])
    set()
    exports.swap(64, 0, 2)
    expect(rows()).toEqual([start[2], start[1], start[0], start[3]])
    set()
    expect(exports.sums(64)).toBe((0 + 7 + 14 + 21) * 10 + 6 + 13 + 20 + 27)
    exports.walk(64)
    expect(rows()).toEqual(start.map((r) => r.map((x) => x + 1)))
    expect([memory[64], memory[93]]).toEqual([0, 0])
  })
})
