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
    ['if let r = p.rows[n] { for x in r { } }', 'cannot iterate over [7]u8: r is a copy of p.rows[n]; for its address, write if let r = &p.rows[n]'],
  ] as [string, string?][]) {
    test(body, () => {
      const got = told(body)
      if (want?.startsWith('cannot write')) expect(got).toContain('const')
      else expect(got).toBe(want ?? 'ok')
    })
  }
})

// Programs that did something to a row through r, when it was the row's
// address, with what they gave and left in memory then. Each is told what to
// write, and what it is told, written there, does the same as it did.
describe('what is advised is right', () => {
  const module = (body: string) => `export memory 1
type B = (rows: [2][3]u8)
func length(s: []u8) -> u32 => s.len
func first(comptime T: type, comptime k: u32, s: *[k]T) -> T => s[0]
export func f(p: *mut B, i: u32#2, j: u32#2, n: u32) -> u32 {
  ${body.replace(/; (?!\d)/g, '\n  ')}
}
`
  const checked = (body: string) => {
    const text = module(body)
    const parsed = parse(text)
    expect(parsed.errors).toEqual([])
    const result = typecheck(parsed.module!, { source: text, includeTests: false })
    return { errors: result.errors.map((e) => e.message), warnings: result.warnings.map((w) => w.message).filter((m) => m.includes('copy')) }
  }
  // The body with what a message says to write put where it says
  const advised = (body: string, message: string): string => {
    const declared = /write ((?:if )?let r = .*)$/.exec(message)
    if (declared) return body.replace(/(?:if )?let r = .*?(?=;| \{)/, () => declared[1])
    const loop = /loop with (for .*)$/.exec(message)
    if (loop) return body.replace(/for (k, )?r(?= in)/, loop[1])
    const cast = /address first, (.*)$/.exec(message)
    if (cast) return body.replace(/p\.rows\[i\] as [^ )]+/, () => cast[1])
    const pointer = /in memory, (.*) is its address/.exec(message)
    if (pointer) return body.replace('p.rows[i].ptr', () => pointer[1])
    if (message.endsWith('drop the .*')) return body.replace('].*', ']')
    const place = /write (\(?)(.*?)(\)?) for its address$/.exec(message)
    if (!place) throw new Error(`nothing advised: ${message}`)
    const address = place[1] && !place[2].includes('??') ? `(${place[2]})` : message.slice(message.indexOf('write ') + 6, -' for its address'.length)
    const value = address.replace(/^\(&(p\.rows\[[^\]]+\])\)$/, '$1').replace(/\(&([^()]*)\)/g, '$1').replace(/^&/, '')
    return body.replace(value, () => address)
  }
  const END = '; return p.rows[i][0]'
  const uses: [string, number, number[]][] = [
    ['r[i] = 9', 4, [1, 2, 3, 4, 9, 6]], ['r.* = [9; 3]', 9, [1, 2, 3, 9, 9, 9]], ['r[..] = 9', 9, [1, 2, 3, 9, 9, 9]],
    ...['length(r)', 'r.first()', 'first(r)', 'r.ptr', 'r as u32', 'r as *u8', '&r[0]', 'r.u8[0]'].map((use): [string, number, number[]] => [`let t = ${use}`, 4, [1, 2, 3, 4, 5, 6]]),
    ['for x in r { assert x > 3 }', 4, [1, 2, 3, 4, 5, 6]],
  ]
  const cases: [string, number, number[]][] = [
    ...uses.flatMap(([use, gives, left]): [string, number, number[]][] => [
      [`let r = p.rows[i]; ${use}${END}`, gives, left],
      [`if let r = p.rows[n] { ${use} }${END}`, gives, left],
    ]),
    ['let r = p.rows[n % 2]; r[i] = 9; return p.rows[i][0]', 4, [1, 2, 3, 4, 9, 6]],
    ['let r = p.rows[n] ?? p.rows[j]; r[i] = 9; return p.rows[i][0]', 4, [1, 2, 3, 4, 9, 6]],
    // Each row, in a loop
    ['for r in p.rows { r[0] = 9 }; return p.rows[i][0]', 9, [9, 2, 3, 9, 5, 6]],
    ['for r in p.rows { r[0] += 1 }; return p.rows[i][0]', 5, [2, 2, 3, 5, 5, 6]],
    ['for k, r in p.rows { r[0] = 9 }; return p.rows[i][0]', 9, [9, 2, 3, 9, 5, 6]],
    ['for r in p.rows { r.* = [9; 3] }; return p.rows[i][0]', 9, [9, 9, 9, 9, 9, 9]],
    ['for r in p.rows { r[..] = 9 }; return p.rows[i][0]', 9, [9, 9, 9, 9, 9, 9]],
    ['for r in p.rows { let t = length(r) }; return p.rows[i][0]', 4, [1, 2, 3, 4, 5, 6]],
    // Without a variable
    ['return length(p.rows[i])', 3, [1, 2, 3, 4, 5, 6]], ['return p.rows[i].length()', 3, [1, 2, 3, 4, 5, 6]], ['return p.rows[i].first()', 4, [1, 2, 3, 4, 5, 6]],
    ['return length(p.rows[n % 2])', 3, [1, 2, 3, 4, 5, 6]], ['return length(p.rows[n] ?? p.rows[j])', 3, [1, 2, 3, 4, 5, 6]], ['return (p.rows[n] ?? p.rows[j])[i]', 5, [1, 2, 3, 4, 5, 6]],
    ['return p.rows[i] as u32', 35, [1, 2, 3, 4, 5, 6]], ['return (p.rows[i] as *u8).*', 4, [1, 2, 3, 4, 5, 6]], ['return (p.rows[i] as []u8).len', 3, [1, 2, 3, 4, 5, 6]],
    ['return p.rows[i].ptr[0]', 4, [1, 2, 3, 4, 5, 6]], ['return p.rows[i].*[0]', 4, [1, 2, 3, 4, 5, 6]],
    // A write that changes the copy, and is lost: a warning
    ['let r = p.rows[i]; r[0] = 9; return p.rows[i][0]', 9, [1, 2, 3, 9, 5, 6]], ['let r = p.rows[1]; r[0] += 5; return p.rows[i][0]', 9, [1, 2, 3, 9, 5, 6]],
    ['let r = p.rows[n] ?? p.rows[j]; r[0] = 9; return p.rows[i][0]', 9, [1, 2, 3, 9, 5, 6]],
    ['if let r = p.rows[n] { r[0] = 9 }; return p.rows[i][0]', 9, [1, 2, 3, 9, 5, 6]],
    ['for r in p.rows { let t = r; t[0] = 9 }; return p.rows[i][0]', 9, [9, 2, 3, 9, 5, 6]],
  ]
  for (const [body, gives, left] of cases) {
    test(body, async () => {
      const said = checked(body)
      const rewritten = advised(body, [...said.errors, ...said.warnings][0] ?? 'nothing')
      expect(checked(rewritten)).toEqual({ errors: [], warnings: [] })
      const { memory, f } = new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array(await wasmOfSource(module(rewritten))))).exports as { memory: WebAssembly.Memory; f: (...args: number[]) => number }
      const bytes = new Uint8Array(memory.buffer)
      bytes.set([1, 2, 3, 4, 5, 6], 32)
      expect([f(32, 1, 0, 1), [...bytes.slice(32, 38)]]).toEqual([gives, left])
    })
  }

  // Nothing is advised that would be refused too
  test('an address that would be refused is not advised', () => {
    for (const [body, want] of [
      ['mutlen(q.rows[i])', 'argument 1: cannot assign [7]u8 to []mut T'], ['four(p.rows[i])', 'argument 1: cannot assign [7]u8 to *[4]T'],
      ['four(v)', "cannot infer T for 'four': write the type argument, as in four(u32, ...)"],
    ]) {
      const text = `${source(body)}func mutlen(comptime T: type, s: []mut T) -> u32 => s.len\nfunc four(comptime T: type, s: *[4]T) -> u32 => 4\n`
      expect(typecheck(parse(text).module!, { source: text }).errors.map((e) => e.message)).toEqual([want])
    }
    // A const place can't be written through its address either
    expect(told('for r in q.rows { r[0] = 1 }')).toBe("cannot assign to 'r': a loop variable is read-only: copy it into a let to change it")
    expect(told('for b in bs { b.id = 1 }')).toBe("cannot assign to 'b': a loop variable is a copy of the element: to change it in memory, loop with for &b")
    expect(told('for b in bs { b = bs[0] }')).toBe("cannot assign to 'b': a loop variable is read-only: copy it into a let to change it")
    // and a variable given another value is no copy of the first
    expect(told('let r = p.rows[1]; r = v; r[j] = 1')).not.toContain('copy')
  })

  // Only a copy that is written and never read
  test('a copy that is read, or whole, or of nothing in memory has no warning', () => {
    for (const body of [
      'let r = p.rows[i]; r[0] = 9; p.rows[j] = r', 'let r = p.rows[i]; r[0] = 9; return r[0]', 'let r = p.rows[i]; r[0] = r[1]', 'let r = p.rows[i]; r[r[0] & 1] = 1',
      'let r = p.rows[i]', 'let r = [1:u8, 2, 3]; r[0] = 9', 'let r = p.rows[i]; r = p.rows[j]; r[0] = 9', 'let r = &p.rows[i]; r[0] = 9',
      'let r = p.rows[i]; for k in 3 { r[0] += 1; assert r[0] > 0 }', 'let r = p.rows[i]; func g() -> u8 => r[0]; r[0] = 9; return g()',
    ]) expect([body, checked(body).warnings]).toEqual([body, []])
    // A struct is one too, and once for each place, also in a generic
    const text = `type P = (x: i32, y: i32)
func f(ps: []mut P) { if let s = ps[0] { s.x = 1 } }
func g(comptime T: type, ps: *mut [4](T, T), v: T) {
  let s = ps[0]
  s.0 = v
}
func h(ps: *mut [4](u8, u8), qs: *mut [4](u32, u32)) {
  g(ps, 1)
  g(qs, 1)
}
export func all(ps: *mut [4](u8, u8), qs: *mut [4](u32, u32), rs: []mut P) {
  h(ps, qs)
  f(rs)
}
`
    const result = typecheck(parse(text).module!, { source: text })
    expect(result.errors).toEqual([])
    expect(result.warnings.map((w) => w.message).filter((m) => m.includes('copy'))).toEqual([
      "'s' is a copy of ps[0], and what is written to it is never read: to change it in memory, write if let s = &ps[0]",
      "'s' is a copy of ps[0], and what is written to it is never read: to change it in memory, write let s = &ps[0]",
    ])
  })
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
}, 60000) // (a second by itself, and many on a busy machine)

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
