// A comparison of two sums proves the range between them (#657, #693), and
// two lengths that are one sum of the same values are not compared (#642). A
// wrong proof reads or writes outside an array without a trap, so most of
// these are about what must not be proven, and the last is random programs,
// each run beside a twin that checks every range and every copy by hand.
import { describe, expect, test } from 'bun:test'
import type * as AST from './ast'
import { typecheck, typecheckProgram } from './checker'
import { programToWat } from './codegen'
import { loadModule } from './loader'
import { parse } from './parser'
import { wasmOfSource, wasmOfWat, watOfSource } from './test-utils'

const PRELUDE = `export memory
type R = (used: u32, cap: u32, ids: []mut u8, inner: (at: u32, n: u32))
data row = mut [0:u8; 16]
data other = mut R(0, 0, row, (0, 0))
global count: u32 = 0
func call() { }
def k8 = 8
def t8 = 8:u32
`

function checked(body: string) {
  const source = PRELUDE + body
  const parsed = parse(source)
  expect(parsed.errors).toEqual([])
  const check = typecheck(parsed.module!, { source })
  return { source, check }
}
const errs = (body: string) => checked(body).check.errors.map((e) => e.message)

// Whether the range written `xs` is a plain slice, in a function of these
// parameters, after these lines
const PARAMS = 'a: u32, b: u32, c: u32, s: []mut u8, t: (x: u32, y: u32), w: u8, v: u8, i: i32, p: *mut R, d: [*]mut u8, q: [*]u8'
function proves(range: string, ...before: string[]): boolean {
  const { source, check } = checked(`export func f(${PARAMS}) {\n${before.join('\n')}\nlet _ = ${range}\n}`)
  expect({ before, errors: check.errors.map((e) => e.message) }).toEqual({ before, errors: [] })
  const at = source.lastIndexOf(range)
  for (const [e, type] of check.exprTypes) if (e.kind === 'SliceExpr' && e.span.start === at) return type.kind === 'slice' && !type.optional
  throw new Error(`no range ${range}`)
}
// Whether a copy compares no lengths
function same(copy: string, ...before: string[]): boolean {
  const { check } = checked(`export func f(${PARAMS}) {\n${before.join('\n')}\n${copy}\n}`)
  expect({ copy, errors: check.errors.map((e) => e.message) }).toEqual({ copy, errors: [] })
  return check.lengthChecked.size === 0
}

// The two are read one after the other, and a call between them may write what
// both read: they are then not one number, though they are written alike
describe('a call that writes what an expression reads twice', () => {
  const f = (type: string, set: string, value: string) => errs(`export func f(n: u32#17) -> ${type} {
    func get() -> [*]mut u8 { ${set}  return row.ptr }
    return ${value}
  }`)
  const CASES: [string, string, string][] = [
    ['a difference', 'u32#17', 'n - get()[..n].len'],
    ['a range', 'u32', 'row[n..get()[..n].len].len'],
    ['a range of a slice made of it', 'u32', 'row[..n][get()[..n].len..].len'],
    ['an index that cancels', 'u8', 'row[2 * n - n - get()[..n].len]'],
    ['an index in a block', 'u8', 'row[n - (if n > 3 { get() } else { row.ptr })[..n].len]'],
  ]
  test('but one in a branch that leaves, which no value is computed after', () => {
    const range = (leaves: string) => errs(`export func f(n: u32#17, b: bool) -> u32 => row[n..(if b { n = 0  ${leaves} } else { row.ptr })[..n].len].len`)
    expect(range('return 0')).toEqual([])
    expect(range('row.ptr').length).toBe(1)
  })
  for (const [name, type, value] of CASES) {
    test(name, () => {
      expect(f(type, 'n = 2', value).length).toBe(1)
      expect(f(type, '', value)).toEqual([])
    })
  }
})

// What a write writes is known by the type of its variable, whenever it is
// first asked what is written: a call before the `let` asks before the
// variable is declared
describe('a write through a slice declared later writes no length of it', () => {
  const f = (...lines: string[]) => errs(`export func f(${PARAMS}) {\n${lines.join('\n')}\n}`)
  const LOOP = 'for k in n { xs[k] = 0 }'
  test('after a call, a reassigned count, and in a nested function', () => {
    for (const lines of [
      ['let n = p.used', 'call()', 'let xs = d[..n]', LOOP],
      ['let n = p.used', 'call()', 'let xs = d[..n]', 'for k in n { call()  xs[k] = 0 }'],
      ['let n = a', 'n += 1', 'let xs = d[..n]', LOOP],
      ['let n = a', 'n += 1', 'let m = n', 'let xs = d[..m]', 'for k in m { xs[k] = 0 }'],
      ['let n = p.used', 'call()', 'if a > 3 { let xs = d[..n]', `${LOOP} }`],
      ['let n = s.len', 'let xs = d[..n]', 'func inner() -> u8 { for k in n { return xs[k] }  return 0 }', 'for k, x in s { xs[k] = x }'],
      ['let n = p.used', 'call()', 'let r = (xs: d[..n], m: n)', 'for k in r.xs.len { r.xs[k] = 0 }'],
    ]) expect({ lines, errors: f(...lines) }).toEqual({ lines, errors: [] })
  })

  test('and one of the slice, its length or its count still ends the proof', () => {
    for (const lines of [
      ['let n = p.used', 'call()', 'let xs = d[..n]', 'for k in n { xs[k] = 0  xs = s }'],
      ['let n = p.used', 'call()', 'let xs = d[..n]', 'for k in n { xs = s  xs[k] = 0 }'],
      ['let n = p.used', 'call()', 'let xs = d[..n]', 'n = 90', LOOP],
      ['let n = p.used', 'call()', 'let xs = d[..n]', 'for k in n { xs[k] = 0  xs.len = 0 }'],
      ['let n = p.used', 'call()', 'let xs = d[..n]', 'p.used = 90', 'for k in p.used { xs[k] = 0 }'],
      ['let n = p.used', 'call()', 'let r = (xs: d[..n], m: n)', 'for k in r.xs.len { r.xs[k] = 0  r.xs = s }'],
      ['let n = p.used', 'call()', 'let r = (xs: d[..n], m: n)', 'for k in r.xs.len { r.xs[k] = 0  r = (s, 1) }'],
      // (an array in registers holds its elements)
      ['let n = p.used', 'call()', 'let v = [a, b]', 'assert v[0] < s.len', 'for _ in 2 { s[v[0]] = 0  v[0] = 99 }'],
      ['let n = p.used', 'call()', 'let xs = d[..n]', 'func swap() { xs = s }', 'for k in n { swap()  xs[k] = 0 }'],
    ]) expect({ lines, refused: f(...lines).length > 0 }).toEqual({ lines, refused: true })
  })
})

describe('two compared variables prove the range between them (#657)', () => {
  test('a let of a tuple or of a generic\'s result says how to hold a range that may be none', () => {
    const start = `func gen(comptime T: type, v: T) -> T => v\nexport func f(${PARAMS}) {\nassert a <= b && b <= 16\n`
    expect(errs(`${start}let tup = (row[a..b], 1:u32)\ntup.0 = row[c..b]\n}`)).toEqual([expect.stringContaining("'tup.0' is a []mut u8, the type of what its let gives it, which is always there: for one that may be none, write let tup: (?[]mut u8, u32) = ...")])
    expect(errs(`${start}let g = gen(row[a..b])\ng = row[c..b]\n}`)).toEqual([expect.stringContaining('write let g: ?[]mut u8 = ...')])
    // and what it says to write compiles
    expect(errs(`${start}let tup: (?[]mut u8, u32) = (row[a..b], 1:u32)\ntup.0 = row[c..b]\nlet g: ?[]mut u8 = gen(row[a..b])\ng = row[c..b]\n}`)).toEqual([])
  })

  test('a range refused since a bound was assigned says which, and where', () => {
    const said = (...lines: string[]) => errs(`export func f(${PARAMS}) -> []mut u8 {\n${lines.join('\n')}\n}`)
    const first = PRELUDE.split('\n').length + 1
    expect(said('assert a <= b && b <= 16', 'a += 1', 'return row[a..b]')).toEqual([expect.stringContaining(`'a' and 'b' were compared, but 'a' is assigned on line ${first + 1}: compare them again before this range`)])
    expect(said('assert b <= s.len', 's.len = 2', 'return s[b..]')).toEqual([expect.stringContaining(`'b' and 's.len' were compared, but 's.len' is assigned on line ${first + 1}`)])
    expect(said('assert a <= b && b <= 16', 'loop { return row[a..b] when c > 1  b += c }', 'return row')).toEqual([expect.stringContaining(`the loop on line ${first + 1} assigns 'b'`)])
    // a fill or a copy limits its count with nothing compared
    const big = 'let all = 65536 as *mut [1073741823]u8 let wide = d as [*]mut u32'
    for (const value of ['0', '(q as [*]u32)[..a]']) {
      expect(said(big, `wide[..a] = ${value}`, 'a += 1', 'return all[..a]')).toEqual([expect.stringContaining(`The fill or copy of 'wide[..a]' limited its count, but 'a' is assigned on line ${first + 2}: compare the bounds before this range`)])
    }
    // nothing of a comparison that was never made, or holds
    expect(said('assert a <= b', 'return row[a..b]')[0]).not.toContain('compared')
    expect(said('a += 1', 'return row[a..b]')[0]).not.toContain('compared')
  })

  test('on an array, with the end in its range', () => {
    for (const c of ['a <= b && b <= row.len', 'a < b && b <= 16', 'b >= a && 16 >= b', 'b > a && b < 5', '!(a > b) && b <= 16', '!(a > b || b > 16)', 'a == b && b <= 16', 'b <= 16 && a <= b']) {
      expect([c, proves('row[a..b]', `assert ${c}`)]).toEqual([c, true])
    }
    for (const c of ['a <= b', 'a <= b && b <= 17', 'b <= 16', 'b <= a && a <= 16', 'a <= b || b <= 16', 'a != b && b <= 16', 'a >= b && a <= 16']) {
      expect([c, proves('row[a..b]', `assert ${c}`)]).toEqual([c, false])
    }
    expect(proves('row[w..v]', 'assert w <= v && v <= 16')).toBe(true)
    expect(proves('row[t.x..t.1]', 'assert t.0 <= t.y && t.y <= 16')).toBe(true)
  })

  test('on a slice, with the end compared with its length', () => {
    expect(proves('s[a..b]', 'assert a <= b && b <= s.len')).toBe(true)
    expect(proves('s[..b]', 'assert b <= s.len')).toBe(true)
    expect(proves('s[0..b]', 'assert s.len > b')).toBe(true)
    expect(proves('s[a..]', 'assert a < s.len')).toBe(true)
    expect(proves('s[a..s.len]', 'assert a <= s.len')).toBe(true)
    expect(proves('s[a..b]', 'assert a <= b')).toBe(false)
    expect(proves('s[a..b]', 'assert b <= s.len')).toBe(false)
    expect(proves('s[a..b]', 'assert a <= s.len && b <= s.len')).toBe(false)
    expect(proves('s[..b]', 'assert s.len <= b')).toBe(false)
    expect(proves('s[..b]', 'assert b <= 4')).toBe(false)
  })

  test('only the two compared: nothing is worked out, and nothing that wraps', () => {
    expect(proves('row[a..c]', 'assert a <= b && b <= c && c <= 16')).toBe(false)
    expect(proves('row[a..b]', 'assert a + 4 <= b && b <= 16')).toBe(false)
    expect(proves('row[a..a + c]', 'assert a + c <= 16')).toBe(false)
    expect(proves('row[a + 1..b]', 'assert a < b && b <= 16')).toBe(false)
    expect(proves('row[a..b]', 'let e = a + c', 'assert b <= 16', 'assert a <= e && e <= b')).toBe(false)
  })

  // `let n = p.used`, then a range up to `n`: its length is `n`, whatever is
  // written to memory after
  test('a slice as long as a local copy of what is in memory, past a write to memory', () => {
    const lets = ['let n = p.used', 'let xs = d[0..n]']
    for (const write of ['p.used = 3', 'd[0] = 1', 'call()', 'count = 2']) {
      expect([write, proves('xs[..b]', ...lets, write, 'assert b <= n')]).toEqual([write, true])
      expect([write, proves('xs[..b]', ...lets, 'assert b <= n', write)]).toEqual([write, true])
      // (not of the place in memory, which may be another number now)
      expect([write, proves('xs[..b]', ...lets, write, 'assert b <= p.used')]).toEqual([write, write === 'count = 2'])
    }
    for (const write of ['n = 40', 'xs = row', 'xs.len = 2', 'if c == 1 { n += 1 }']) {
      expect([write, proves('xs[..b]', ...lets, write, 'assert b <= n')]).toEqual([write, false])
    }
    expect(proves('xs[..b]', 'let n = count', 'let xs = d[0..n]', 'call()', 'assert b <= n')).toBe(true)
    // the loop over a table whose size is a field beside it, which it writes
    const table = 'let n = p.used  let xs = d[0..n]  let ys = d[n..n + n]'
    expect(errs(`export func f(${PARAMS}) { ${table}  for k in n { xs[k] = 1  p.cap = k } }`)).toEqual([])
    expect(errs(`export func f(${PARAMS}) { ${table}  for k in n { xs[k] = 1  n += 1 } }`)).toHaveLength(1)
  })

  test('not signed ones, or a global', () => {
    expect(proves('row[a..i]', 'assert a as i32 <= i && i <= 16')).toBe(false)
    expect(proves('row[a..count]', 'assert a <= count && count <= 16')).toBe(false)
  })

  test('what is in memory, up to the first write to memory or call', () => {
    expect(proves('row[p.used..b]', 'assert p.used <= b && b <= 16')).toBe(true)
    expect(proves('p.ids[a..p.used]', 'assert a <= p.used && p.used <= p.ids.len')).toBe(true)
    expect(proves('p.ids[a..]', 'let n = p.ids.len', 'assert a <= n')).toBe(true)
    expect(proves('p.ids[..b]', 'assert b <= p.ids.len', 'a = 1  s.len = 2')).toBe(true)
    for (const write of ['p.used = 3', 'p.ids = row', 'd[0] = 1', 'd[..4] = 0', 'call()', 'p = other', 'b = 1', 'for &x in row { x.* = 1 }', 'if a == 1 { call() }']) {
      expect([write, proves('p.ids[..b]', 'assert b <= p.ids.len', write)]).toEqual([write, false])
    }
    // also between the parts of the range, of which the slice is read first
    expect(proves('p.ids[g()..p.used]', 'func g() -> u8 { p.used = 400  return 1 }', 'assert p.used >= 255 && p.used <= p.ids.len')).toBe(false)
    expect(proves('p.ids[0..g()]', 'func g() -> u8 { p.ids.len = 4  return 9 }', 'assert p.ids.len >= 255')).toBe(false)
    expect(proves('s[0..g()]', 'func g() -> u8 { s = row  return 99 }', 'assert s.len >= 255')).toBe(false)
  })

  test('a sum, as it was compared: never rearranged, as it may wrap', () => {
    expect(proves('s[a..a + 4]', 'assert a <= a + 4 && a + 4 <= s.len')).toBe(true)
    expect(proves('s[a + 1..]', 'assert 1 + a <= s.len')).toBe(true)
    expect(proves('s[a..e]', 'let e = a + b', 'assert a <= a + b && a + b <= s.len')).toBe(true)
    expect(proves('s[..b - a]', 'assert b - a <= s.len')).toBe(true)
    for (const [range, c] of [
      ['s[a..a + 4]', 'a + 4 <= s.len'], ['s[a..]', 'a + 1 <= s.len'], ['s[a..]', 'a + 1 < s.len'], ['s[a..]', 'a - 1 < s.len'], ['s[a..b]', 'a + 1 <= b && b <= s.len'],
      ['s[a + 1..]', 'a < s.len'], ['s[a + 1..]', 'a <= s.len - 1'], ['s[a..]', 'a + b <= s.len'], ['s[..b - a]', 'a <= b && b <= s.len'], ['s[a..]', '0 <= s.len - a'], ['s[w..w + v]', 'w <= w + v && w + v <= s.len'],
      ['row[a..]', 'a + 1 <= 16'],
    ]) expect([range, c, proves(range, `assert ${c}`)]).toEqual([range, c, false])
  })

  // (#763)
  test('a number taken from a sum that is at least it, or added to one with room, cannot wrap', () => {
    for (const [range, c] of [
      ['s[a - 1..b]', 'a >= 1 && a <= b && b <= s.len'], ['s[..b - 1]', 'b > 0 && b <= s.len'], ['s[..s.len - 1]', 's.len != 0'], ['s[b - 2..b]', '2 <= b && b <= s.len'], ['s[a..b - 1]', 'a <= b - 1 && 0 != b && b <= s.len'],
      ['s[a - b - 1..]', 'a - b > 0 && a - b <= s.len'], ['p.ids[p.used - 1..]', 'p.used > 0 && p.used <= p.ids.len'], ['row[a - 3..]', 'a > 2 && a < 17'], ['s[t.x - 1..]', 't.0 != 0 && t.x <= s.len'],
      ['row[a..a + 4]', 'a <= 12'], ['s[a..a + 4]', 'a <= 1000 && a + 4 <= s.len'], ['s[a..a + k8]', 'a < 9 && a + 8 <= s.len'], ['s[a - 1..a + 1]', 'a > 0 && a < 99 && a + 1 <= s.len'], ['s[a..a + 4]', 'a <= 4294967291 && a + 4 <= s.len'],
      ['s[a + b..a + b + 2]', 'a + b <= 5 && a + b + 2 <= s.len'],
    ]) expect([range, c, proves(range, `assert ${c}`)]).toEqual([range, c, true])
    for (const [range, c] of [
      ['s[a - 1..b]', 'a <= b && b <= s.len'], ['s[a - 2..b]', 'a >= 1 && a <= b && b <= s.len'], ['s[..b - 1]', 'b != 1 && b <= s.len'], ['s[..b - 1]', 'b > 0'], ['s[a..b - 1]', 'a <= b && 0 != b && b <= s.len'],
      ['s[a - 1..]', 'a - 1 > 0 && a <= s.len'], ['s[1 - a..]', 'a > 0 && a <= s.len'], ['s[i as u32 - 1..]', 'i > 0 && i as u32 <= s.len'], ['s[w - 1..]', 'w > 0 && w <= s.len'], ['s[count - 1..]', 'count > 0 && count <= s.len'],
      ['row[a..a + 4]', 'a <= 13'], ['s[a..a + 4]', 'a <= 4294967292 && a + 4 <= s.len'], ['s[a..a + c]', 'a <= 9 && a + c <= s.len'], ['s[a..]', 'a <= 9 && a + 1 <= s.len'], ['s[a + 1..a + 4]', 'a <= 9 && a + 4 <= s.len'],
      ['s[w..w + 4]', 'w <= 9 && w + 4 <= s.len'],
    ]) expect([range, c, proves(range, `assert ${c}`)]).toEqual([range, c, false])
    // up to the first write of what it reads
    for (const write of ['a = 0', 'a += 1', 's = p.ids', 's.len = 0', 'loop { break when c == 1  a -= 1  c = 1 }']) {
      expect([write, proves('s[a - 1..]', 'assert a > 0 && a <= s.len', write)]).toEqual([write, false])
      expect([write, proves('s[a..a + 4]', 'assert a < 9 && a + 4 <= s.len', write)]).toEqual([write, false])
    }
    for (const write of ['p.used = 3', 'd[0] = 1', 'call()', 'p = other']) expect([write, proves('p.ids[p.used - 1..]', 'assert p.used > 0 && p.used <= p.ids.len', write)]).toEqual([write, false])
    expect(proves('s[a - 1..]', 'assert a > 0 && a <= s.len', 'b = 0  c = 1')).toBe(true)
    // and where each of the two comparisons holds
    expect(proves('s[a - 1..]', 'assert a <= s.len', 'if a > 0 { call() }')).toBe(false)
    expect(proves('s[a - 1..]', 'assert a <= s.len', 'if a == 0 { return }')).toBe(true)
    expect(proves('s[a - 1..]', 'if a > 1 { call() } elif a > 0 { } else { return }', 'assert a <= s.len')).toBe(true)
    expect(proves('s[a - 2..]', 'if a > 1 { call() } elif a > 0 { } else { return }', 'assert a <= s.len')).toBe(false)
  })

  test('a number on either side', () => {
    for (const [range, c] of [
      ['s[a..8]', 'a <= 8 && 8 <= s.len'], ['s[a..8:u32]', 'a < 9:u32 && s.len > 7'], ['s[a..k8]', 'a <= k8 && s.len >= t8'], ['s[2..6]', 's.len >= 8'], ['s[1..]', 's.len > 0'], ['s[a..]', 'a <= 4 && 4 <= s.len'],
      ['s[a..4 + 4]', 'a <= 8 && 8 == s.len'], ['s[..w]', 's.len >= 255'], ['s[a..b]', 'a <= 4 && 4 <= b && b <= s.len'], ['row[a..b]', 'a <= 4 && b >= 4 && b <= 16'], ['s[a..]', '!(a > 4 || s.len < 4)'],
    ]) expect([range, c, proves(range, `assert ${c}`)]).toEqual([range, c, true])
    for (const [range, c] of [
      ['s[a..8]', 'a <= 9 && 8 <= s.len'], ['s[a..8]', 'a <= 8 && 7 <= s.len'], ['s[a..8]', 'a <= 8 && 7 < s.len && s.len < 8 || a < 99'], ['s[a..8]', 'a <= 8 || 8 <= s.len'], ['s[6..2]', 's.len >= 8'], ['s[..w]', 's.len >= 254'],
      ['s[..i]', 'i <= 8 && s.len >= 8'], ['s[..b]', 'b as u64 <= 4294967304 && s.len >= 8'], ['s[a..8]', 'a <= 8 && 8 != s.len'], ['s[a..b]', 'a <= 5 && b >= 4 && b <= s.len'],
    ]) expect([range, c, proves(range, `assert ${c}`)]).toEqual([range, c, false])
    expect(proves('s[a..8]', 'if b == 1 { assert a <= 8 && 8 <= s.len } else { assert a <= 4 && 9 <= s.len }')).toBe(false)
    expect(proves('s[a..8]', 'if a <= 8 && 8 <= s.len { call() } elif a <= 4 && s.len >= 9 { } else { return }')).toBe(true)
    expect(proves('s[a..8]', 'if a <= 8 && 8 <= s.len { } elif a <= 4 && s.len >= 7 { } else { return }')).toBe(false)
    expect(proves('s[..8]', 'assert 8 <= s.len', 's = p.ids')).toBe(false)
    expect(proves('s[..8]', 's = row')).toBe(true)
  })

  test('a number a generic is given: the instance is the function written by hand', async () => {
    const f = (head: string, n: string) => `${PRELUDE}func cut(${head}s: []u8, a: u32) -> u32 {\n  assert a <= ${n} && s.len >= ${n}\n  return s[a..${n}].len + s[..${n}].len\n}\nexport func f(a: u32) -> u32 => cut(${head ? '8, ' : ''}row, a)`
    const [generic, byHand] = [f('comptime n: u32, ', 'n'), f('', '8')]
    expect(await wasmOfSource(generic)).toEqual(await wasmOfSource(byHand))
    expect(errs(f('comptime n: u32, ', 'n').slice(PRELUDE.length))).toEqual([])
    expect((await run(generic.replace('export memory\n', ''))).f(3)).toBe(13)
    // what a number decides is asked of each instance
    const past = 'func cut(comptime n: u32, s: []u8) -> u32 {\n  assert s.len >= n\n  return s[..n + 1].len\n}\n'
    expect(errs(past)).toEqual([])
    expect(errs(`${past}func g() -> u32 => cut(4, row)`)).toEqual([expect.stringContaining('cannot use .len on ?[]u8')])
  })

  test('a variable given a length is that length, until either is written', () => {
    const n = 'let n = s.len'
    const writes = ['s = row', 's.len = 2', 'n = 9', 'n += 1', 'if b == 1 { n = 9 }', 'if b == 1 { s.len = 1 }', 'loop { s.len = 1  break }', 'func g() { s.len = 1 }\ng()']
    for (const [range, c] of [['s[a..n]', 'a <= n'], ['s[a..]', 'a <= n'], ['s[a..n]', 'a <= s.len'], ['s[a..b]', 'a <= b && b <= n']]) {
      expect([range, c, proves(range, n, `assert ${c}`)]).toEqual([range, c, true])
      // written before the comparison, they are two values
      for (const write of writes) expect([range, c, write, proves(range, n, write, `assert ${c}`)]).toEqual([range, c, write, false])
      // and after it, what it said of the two holds for neither's new value
      for (const write of writes) {
        const unread = /\bn \+?=/.test(write) && !range.includes('n')
        expect([range, c, write, proves(range, n, `assert ${c}`, write)]).toEqual([range, c, write, unread])
      }
    }
    // what was compared is also of the variable itself, which lasts
    expect(proves('row[a..n]', n, 'assert a <= n && n <= 16', 's = row')).toBe(true)
    expect(proves('row[a..n]', n, 'assert a <= n && n <= 16', 'n = 20')).toBe(false)
  })

  test('where a narrowing holds, and up to the first assignment of either', () => {
    const both = 'a <= b && b <= 16'
    expect(proves('row[a..b]', `return when !(${both})`)).toBe(true)
    expect(proves('row[a..b]', `if ${both} { call() } else { return }`)).toBe(true)
    expect(proves('row[a..b]', `if a < b && b < 9 { call() } elif ${both} { } else { return }`)).toBe(true)
    expect(proves('row[a..b]', 'if a < b && b < 9 { call() } elif b <= 16 { } else { return }')).toBe(false)
    expect(proves('row[a..b]', `if ${both} { call() }`)).toBe(false)
    for (const write of ['a = 3', 'b = 3', 'a += 1', '(b, _) = (9, 1)', 'if c == 1 { a = 20 }', 'loop { break when c == 1  b = 0  c = 1 }']) {
      expect([write, proves('row[a..b]', `assert ${both}`, write)]).toEqual([write, false])
      expect([write, proves('row[a..b]', write, `assert ${both}`)]).toEqual([write, true])
    }
    expect(proves('row[a..b]', 'func put() { a = 20 }', `assert ${both}`, 'put()')).toBe(false)
    expect(proves('row[a..b]', 'func put() { a = 20 }', `assert ${both}`)).toBe(true)
    expect(proves('s[a..b]', 'assert a <= b && b <= s.len', 's = row')).toBe(false)
    expect(proves('s[a..b]', 'assert a <= b && b <= s.len', 's.len = 2')).toBe(false)
    expect(proves('s[a..b]', 'assert a <= b && b <= s.len', 'c = 2')).toBe(true)
    expect(proves('row[t.x..t.y]', 'assert t.x <= t.y && t.y <= 16', 't = (9, 2)')).toBe(false)
    // In the statement itself: the source of the bound writes the start
    expect(proves('(if c == 1 { b = 0  row } else { row })[a..b]', `assert ${both}`)).toBe(false)
    expect(proves('(if c == 1 { s = row  s } else { s })[a..s.len]', 'assert a <= s.len')).toBe(false)
  })

  test('in loops, nested functions and defer', () => {
    const body = (code: string) => errs(`func keep(x: []u8) { }\nexport func f(a: u32, b: u32) {\n${code}\n}`)
    expect(body('assert a <= b && b <= 16\ndefer keep(row[a..b])')).toEqual([])
    expect(body('assert a <= b && b <= 16\ndefer keep(row[a..b])\na = 20').length).toBe(1)
    expect(body('assert a <= b && b <= 16\nfunc g() { keep(row[a..b]) }\ng()')).toEqual([])
    expect(body('assert a <= b && b <= 16\nfunc g() { keep(row[a..b]) }\na = 20\ng()').length).toBe(1)
    expect(body('assert a <= b && b <= 16\nloop { keep(row[a..b])  a += 1 }').length).toBe(1)
    expect(body('loop { break when a > b || b > 16\nkeep(row[a..b])  a += 1 }')).toEqual([])
    expect(body('let _ = a <= b && b <= 16 && row[a..b].len == 2')).toEqual([])
    expect(body('let _ = a > b || b > 16 || row[a..b].len == 2')).toEqual([])
    // Two variables of one name are two
    expect(body('if true { let e = b  assert a <= e && e <= 16 }\nif true { let e = 99:u32  keep(row[a..e]) }').length).toBe(1)
  })

  test('the message where a let was given what is proven says how to write its type', () => {
    const body = (let_: string) => `export func f(a: u32, b: u32) -> u32 {\nassert a <= b && b <= 16\nlet ${let_} = row[a..b]\nr = row[b..a]\nreturn (r ?? []).len\n}`
    expect(errs(body('r'))[0]).toContain("'r' is a []mut u8, the type of what its let gives it, which is always there: for one that may be none, write let r: ?[]mut u8 = ...")
    expect(errs(body('r: ?[]mut u8'))).toEqual([])
  })

  test('a proven range is a plain slice: an empty one at address 0 is none where a ?[]T is wanted (#764)', async () => {
    const f = (proof: string) => `func gone(r: ?[]u8) -> u32 => if r == none { 1 } else { 0 }
export func f(p: u32, n: u32, a: u32) -> u32 {
  let s: []u8 = (p as [*]u8, n)
  ${proof}
  let r: ?[]u8 = s[..a]
  let t: (?[]u8, u32) = (s[a..], 1)
  return gone(s[..a]) + gone(r) + gone(t.0) + gone(s[a..]) + gone(s[..a] ?? "") + gone(s[a..a] ?? "")
}`
    const proven = await run(f('assert a <= s.len'))
    // Of the empty slice (0, 0) each of the six is it; of one that ends at
    // 2^32, the three that start at its end are
    expect([proven.f(0, 0, 0), proven.f(64, 0, 0), proven.f(64, 4, 4), proven.f(4294967295, 1, 1)]).toEqual([6, 0, 0, 3])
    // Tested when it runs, a range that fits is never none
    const tested = await run(f(''))
    expect([tested.f(0, 0, 0), tested.f(64, 0, 0), tested.f(64, 4, 4), tested.f(4294967295, 1, 1)]).toEqual([0, 0, 0, 0])
  })
})

// A row of an array of arrays is a value, and &p.rows[i] its address (#707)
describe('rows and elements of arrays in memory (#693)', () => {
  // Whether the range written last is a plain slice
  const plain = (...lines: string[]) => {
    const source = `type P = (n: u32, rows: [4][8]u8, names: [4][]u8, grid: [2][3][]u8, recs: [4](n: u32, ids: []u8, row: [8]u8))
func call() { }
func f(p: *mut P, q: *mut P, m: *mut [4][8]u8, g: *mut [2][3][]u8, i: u32#4, j: u32#3, k: u32#2, a: u32, b: u32) {\n${lines.join('\n')}\n}`
    const parsed = parse(source)
    expect(parsed.errors).toEqual([])
    const check = typecheck(parsed.module!, { source })
    expect({ lines, errors: check.errors.map((e) => e.message) }).toEqual({ lines, errors: [] })
    const last = [...check.exprTypes].filter(([e]) => e.kind === 'SliceExpr').sort(([a], [b]) => b.span.start - a.span.start)[0][1]
    return last.kind === 'slice' && !last.optional
  }
  const proven = (...lines: string[]) => expect({ lines, proven: plain(...lines) }).toEqual({ lines, proven: true })
  const tested = (...lines: string[]) => expect({ lines, proven: plain(...lines) }).toEqual({ lines, proven: false })

  test('a range of a row is proven by its length, as a value, by its address and in a variable', () => {
    const fits = 'assert a <= b && b <= 8'
    for (const row of ['p.rows[i]', 'm[i]', 'p.recs[i].row', 'p.rows[1]']) {
      proven(fits, `let _ = ${row}[a..b]`)
      proven(fits, `let _ = (&${row})[a..b]`)
      proven(fits, `let r = &${row}`, 'let _ = r[a..b]')
      proven(fits, `if let r = &${row} { let _ = r[a..b] }`)
      // what is in the row is no bound of it
      proven(fits, `${row}[0] = 9`, `${row} = q.rows[j]`, 'call()', `let _ = ${row}[a..b]`)
      tested(fits, 'a += 1', `let _ = ${row}[a..b]`)
      tested('assert a <= b && b <= 9', `let _ = ${row}[a..b]`)
    }
  })

  test('the length of a slice in an array in memory is one number up to a write or a call', () => {
    for (const s of ['p.names[i]', 'p.grid[k][j]', 'g[k][j]', 'p.recs[i].ids', 'p.names[1]', 'p.grid[1][j]', 'g[1][2]']) {
      const fits = `assert a <= b && b <= ${s}.len`
      const range = `let _ = ${s}[a..b]`
      proven(fits, range)
      proven(`let n = ${s}.len`, 'assert a <= b && b <= n', range)
      for (const write of ['q.n = 1', 'call()', 'm[0] = [1; 8]', `${s} = ""`, 'q.rows[i] = p.rows[j]', 'q.grid[k] = p.grid[0]', 'b += 1', 'p = q\ng = &q.grid']) tested(fits, write, range)
      proven(`let s = ${s}`, 'assert a <= b && b <= s.len', 'q.n = 1', 'let _ = s[a..b]')
    }
    tested('assert b <= p.names[i].len', 'i = 0', 'let _ = p.names[i][..b]')
    for (const write of ['k = 0', 'j = 0']) for (const g of ['g', 'p.grid']) tested(`assert b <= ${g}[k][j].len`, write, `let _ = ${g}[k][j][..b]`)
    for (const [one, other] of [['p.names[i]', 'p.names[j]'], ['p.names[i]', 'q.names[i]'], ['p.grid[k][j]', 'p.grid[k][i % 3]'], ['p.grid[0][j]', 'p.grid[1][j]'], ['p.grid[k][1]', 'p.grid[1][k]'], ['g[k][j]', 'p.grid[k][j]']]) {
      tested(`assert b <= ${other}.len`, `let _ = ${one}[..b]`)
    }
  })

  test('a row that is copied is its own, and one by its address is in memory', () => {
    const write = 'p.n = 1'
    proven('let r = p.grid[k]', 'assert b <= r[1].len', write, 'let _ = r[1][..b]')
    tested('let r = p.grid[k]', 'assert b <= r[1].len', 'r[1] = ""', 'let _ = r[1][..b]')
    tested('let r = p.grid[k]', 'assert b <= r[1].len', 'r = p.grid[0]', 'let _ = r[1][..b]')
    proven('let r = &p.grid[k]', 'assert b <= r[j].len', 'let _ = r[j][..b]')
    tested('let r = &p.grid[k]', 'assert b <= r[j].len', write, 'let _ = r[j][..b]')
    proven('for r in p.grid {', 'assert b <= r[0].len', write, 'let _ = r[0][..b] }')
    proven('for &r in p.grid {', 'assert b <= r[0].len', 'let _ = r[0][..b] }')
    tested('for &r in p.grid {', 'assert b <= r[0].len', write, 'let _ = r[0][..b] }')
  })
})

describe('what the conditions of a chain say (#693)', () => {
  // Whether the ranges of a body are plain slices, in their order
  const plain = (body: string) => {
    const { source, check } = checked(`export func f(${PARAMS}) {\nfunc bump() -> bool { b += 1 return b > 3 }\n${body}\n}`)
    expect(check.errors.map((e) => e.message)).toEqual([])
    return [...check.exprTypes].filter(([e]) => e.kind === 'SliceExpr' && source.slice(e.span.start).startsWith('row['))
      .sort(([a], [b]) => a.span.start - b.span.start).map(([, type]) => type.kind === 'slice' && !type.optional)
  }

  test('a later branch has what each condition before it said, until one of them writes', () => {
    expect(plain('if a > b { } elif b > 16 { } elif c > 1 { let _ = row[a..b] } else { let _ = row[a..b] }')).toEqual([true, true])
    expect(plain('if a > b || b > 16 { } elif bump() { let _ = row[a..b] } else { let _ = row[a..b] }')).toEqual([false, false])
    expect(plain('if a > b || b > 16 { let _ = row[a..b] } elif c > 1 { let _ = row[a..b] } elif c > bump() as u32 { } else { let _ = row[a..b] }')).toEqual([false, true, false])
    expect(plain('if a > b || b > 16 { } elif let x = s[if bump() { 1 } else { 0 }] { let _ = row[a..b] } else { let _ = row[a..b] }')).toEqual([false, false])
    // a write in a branch is none of the next one's
    expect(plain('if a > b || b > 16 { b += 1 } elif c > 1 { let _ = row[a..b] b += 1 let _ = row[a..b] } else { let _ = row[a..b] }')).toEqual([true, false, true])
  })

  // #717: the branches of a chain run one instead of another
  test('a fact from before a chain outlasts a write in a branch that did not run', () => {
    const FITS = 'assert a <= b && b <= 16\n'
    const use = 'let _ = row[a..b]'
    const cases: [string, boolean[]][] = [
      [`if c > 1 { b += 1 } else { ${use} }`, [true]],
      [`if c > 1 { ${use} } else { b += 1 }`, [true]],
      [`if c > 1 { b += 1 } elif c > 0 { ${use} a += 1 ${use} } else { ${use} }`, [true, false, true]],
      [`if c > 1 { b += 1 } elif row[a..b].len == 1 { ${use} } else { ${use} }`, [true, true, true]],
      [`if c > 1 { b += 1 } else { if c > 0 { a += 1 } else { ${use} } }`, [true]],
      [`if c > 1 { b += 1 } elif let x = s[c] { if x > 1 { b += 1 } else { ${use} } } else { ${use} }`, [true, true]],
      [`if c > 1 { b += 1 } else { loop { ${use} break } }`, [true]],
      [`loop { assert a <= b && b <= 16 if c > 1 { b += 1 } else { ${use} } }`, [true]],
      // after the chain, either may have run
      [`if c > 1 { b += 1 }\n${use}`, [false]],
      [`if c > 1 { b += 1 } else { }\n${use}`, [false]],
      // in the branch itself, and in one around it
      [`if c > 1 { b += 1 } else { b += 1 ${use} }`, [false]],
      [`if c > 1 { b += 1 } else { a += 1 if c > 0 { b += 1 } else { ${use} } }`, [false]],
      [`if c > 1 { b += 1 } else { if c > 0 { b += 1 } ${use} }`, [false]],
      [`if c > 1 { b += 1 } else { if c > 0 { b += 1 } if c < 1 { } else { ${use} } }`, [false]],
      // a loop runs the chain again, and its other branch before this one
      [`loop { if c > 1 { b += 1 } else { ${use} } }`, [false]],
      [`if c > 2 { b += 1 } else { while c > 1 { if c > 3 { b += 1 } else { ${use} } } }`, [false]],
      [`if c > 2 { b += 1 } else { loop { ${use} b += 1 } }`, [false]],
      // the conditions before a branch have run
      [`func put() -> bool { b += 1 return true }\n${FITS}if put() { } else { ${use} }`, [false]],
      [`func put() -> bool { b += 1 return true }\n${FITS}if c > 1 { b = 1 } elif put() { ${use} } else { ${use} }`, [false, false]],
      [`func put() -> bool { b += 1 return true }\n${FITS}if c > 1 { put() } else { ${use} }`, [true]],
      // a nested function may run after any of them
      [`if c > 1 { b += 1 } else { func get() { ${use} } get() }`, [false]],
    ]
    for (const [code, proven] of cases) expect([code, ...plain(FITS + code)]).toEqual([code, ...proven])
    // an index, and what a let gives, as well as a range
    expect(errs(`export func f(${PARAMS}) -> u8 {\nassert b < 16\nif c > 1 { b += 20 } else { return row[b] }\nreturn 0\n}`)).toEqual([])
    expect(errs(`export func f(${PARAMS}) -> u8 {\nassert b < 16\nlet y = if c > 1 { b += 20  0 } else { row[b] }\nreturn y\n}`)).toEqual([])
    expect(proves('s[a..n]', 'let n = s.len', 'assert a <= n', 'if c > 1 { n = 99 } else { }')).toBe(false)
    expect(errs(`export func f(${PARAMS}) -> []mut u8 {\nlet n = s.len\nassert a <= s.len\nif c > 1 { n = 99 } else { return s[a..n] }\nreturn s\n}`)).toEqual([])
  })

  test('a block has what those around it said, the innermost that still holds', () => {
    expect(plain('if a <= b && b <= 16 { if a <= b && b <= 9 { if c > 1 { let _ = row[a..b] } let _ = row[a..b] } let _ = row[a..b] }')).toEqual([true, true, true])
    expect(plain('if a <= b && b <= 16 { if a <= b && b <= 9 { b += 1 let _ = row[a..b] } let _ = row[a..b] }')).toEqual([false, false])
    expect(plain('if a <= b && b <= 16 { if c > 1 { b += 1 if a <= b && b <= 9 { let _ = row[a..b] } let _ = row[a..b] } }')).toEqual([true, false])
  })

  test('a comparison made again after a write holds again', () => {
    const fits = 'assert a <= b && b <= 16'
    expect(plain(`${fits}\nlet _ = row[a..b]\na += 1\nlet _ = row[a..b]\n${fits}\nlet _ = row[a..b]`)).toEqual([true, false, true])
    expect(plain(`let n = c + 1\nassert a <= n && n <= 16\na += 1\nassert a <= n\nlet _ = row[a..n]`)).toEqual([true])
  })

  test('a condition of many parts is read whole', () => {
    expect(plain(`assert ${'c <= 9 && '.repeat(2000)}a <= b && b <= 16\nlet _ = row[a..b]`)).toEqual([true])
    expect(plain(`assert ${'c <= 9 && '.repeat(1000)}a <= b && b <= 16 ${'&& c <= 8 '.repeat(1000)}&& bump()\nlet _ = row[a..b]`)).toEqual([false])
  })

  test('after a chain, what every branch that ends says holds', () => {
    const after = (chain: string) => plain(`${chain}\nlet _ = row[a..b]`)
    expect(after('if a > b { return } elif b > 16 { return } elif c > 1 { call() } elif c > 2 { call() }')).toEqual([true])
    expect(after('if a > b { return } elif b > 16 { call() } elif c > 1 { return }')).toEqual([false])
    expect(after('if a <= b && b <= 4 { } elif a <= b && b <= 9 { } elif a <= b && b <= 16 { } else { return }')).toEqual([true])
    expect(after('if a <= b && b <= 4 { } elif a <= b && b <= 17 { } elif a <= b && b <= 9 { } else { return }')).toEqual([false])
    expect(after('if a <= b && b <= 16 { } elif c > 1 { } else { return }')).toEqual([false])
    // the same of the most a variable can be, and of an index
    const most = (chain: string) => plain(`${chain}\nlet _ = row[..b]\nlet _ = row[b..16]`)
    expect(most('if b <= 4 { } elif b <= 9 { } elif b <= 16 { } else { return }')).toEqual([true, true])
    expect(most('if b <= 4 { } elif c > 1 { } else { return }')).toEqual([false, false])
    expect(most('if b <= 4 { } elif b <= 17 { } elif b <= 9 { } else { return }')).toEqual([false, false])
    expect(most('if b <= 4 { } elif b <= 9 { } else { }')).toEqual([false, false])
    expect(most('if b > 16 { return } elif b > 9 { } elif c > 1 { }')).toEqual([true, true])
    expect(errs(`export func f(${PARAMS}) -> u8 {\nif b < 4 { } elif b < 9 { } else { return 0 }\nreturn row[b]\n}`)).toEqual([])
    expect(errs(`export func f(${PARAMS}) -> u8 {\nif b < 4 { } elif b < 19 { } else { return 0 }\nreturn row[b]\n}`)).toEqual([expect.stringContaining('index type u32#19 may exceed')])
    expect(errs(`export func f(${PARAMS}) -> u8 {\nif b < 4 { } elif c < 9 { } else { return 0 }\nreturn row[b]\n}`)).toEqual([expect.stringContaining('runtime index')])
  })
})

describe('two lengths that are one sum are not compared (#642)', () => {
  test('each form of the issue', () => {
    expect(same('d[p.used..p.used + s.len] = s')).toBe(true)
    expect(same('d[a..e] = s', 'let e = a + s.len')).toBe(true)
    expect(same('d[a..b - 1] = q[a + 1..b]')).toBe(true)
    expect(same('d[a + 2..n + 1] = s.ptr[a + 1..n]', 'let n = s.len')).toBe(true)
    expect(same('d[..p.ids.len] = p.ids')).toBe(true)
  })

  test('sums of what reads the same, however they are written', () => {
    for (const [to, from] of [
      ['a..a + b', '..b'], ['a..b + a', 'c..c + b'], ['a * 2..a * 3', '..a'], ['a..a + (b - c)', 'c..b'], ['..-a', 'a..0'],
      ['t.x..t.y', 't.0..t.1'], ['..p.inner.n', '..p.*.inner.1'], ['..count', 'a..a + count'], ['a..a + 4', 'c - 4..c'],
      ['..w', 'a..a + w'], ['..i as u32', 'a..(a as i32 + i)'], ['..(a + b):u32', 'c..a + c + b'],
    ]) expect([to, from, same(`d[${to}] = q[${from}]`)]).toEqual([to, from, true])
    for (const [to, from] of [
      ['..a', '..b'], ['a..b', 'a + 1..b'], ['..a * b', '..b * a'], ['..a / 2', '..a / 2'], ['a..b', 'b..a'], ['..t.x', '..t.y'], ['..p.used', '..p.cap'],
      // A sum of two u8s wraps at 8 bits, before the start is taken off
      ['w..w + v', '..v'], ['a..a + (w + v)', 'a + w..a + w + w + v'],
    ]) expect([to, from, same(`d[${to}] = q[${from}]`)]).toEqual([to, from, false])
  })

  test('a variable is the sum it was given, up to a write of either', () => {
    const copy = 'd[a..e] = s'
    expect(same(copy, 'let e = a + s.len', 'b = 3  t.x = 1  call()')).toBe(true)
    expect(same(copy, 'let e: u32 = 0', 'e = a + s.len')).toBe(true)
    expect(same('d[..e - a] = s', 'let n = s.len', 'let e = a + n', 'n = 0')).toBe(true)
    for (const write of ['a += 1', 'e = 4', 's = row', 's.len = 3', 'if c == 1 { a = 2 }', 'func g() { a = 2 }\ng()']) {
      expect([write, same(copy, 'let e = a + s.len', write)]).toEqual([write, false])
    }
    expect(same('loop { d[a..e] = s  a += 1 }', 'let e = a + s.len')).toBe(false)
    expect(same('e = e + 1\nd[..e] = q[..e + 1]', 'let e = a')).toBe(false)
    // Also where it was given a variable that was given a sum: each lasts by itself
    expect(same('d[n..e] = s', 'let n = p.used', 'let e = n + s.len', 'call()')).toBe(true)
    expect(same('d[n..e] = s', 'let n = p.used', 'let e = n + s.len', 'call()', 'n = 1')).toBe(false)
    // What a slice was given
    expect(same('d[c..c + b - a] = r', 'let r = q[a..b]')).toBe(true)
    expect(same('d[c..c + b - a] = r', 'let r = q[a..b]', 'a = 1')).toBe(false)
  })

  test('what is in memory, up to the first write to memory or call', () => {
    const copy = 'd[p.used..e] = s'
    expect(same(copy, 'let e = p.used + s.len')).toBe(true)
    for (const write of ['p.used = 3', 'p.cap = 3', 'd[0] = 1', 'd[..4] = 0', 'call()', 'p = other', 'for &x in row { x.* = 1 }']) {
      expect([write, same(copy, 'let e = p.used + s.len', write)]).toEqual([write, false])
    }
  })

  test('a global only within a statement that writes and calls nothing', () => {
    expect(same('d[count..count + s.len] = s')).toBe(true)
    expect(same('d[a..a + count] = q[..count]')).toBe(true)
    // (not longer: whatever is written in between, or nothing)
    expect(same('d[count..e] = s', 'let e = count + s.len')).toBe(false)
    expect(same('d[n..e] = s', 'let n = count', 'let e = n + s.len', 'count = 3')).toBe(true)
    expect(same('d[..count] = (if b == 1 { count = 2  q } else { q })[..count]')).toBe(false)
    expect(same('d[..count] = (if b == 1 { a = 2  q } else { q })[..count]')).toBe(false)
  })

  // One global imported twice has two names, and is written by either
  const ALIASED: Record<string, string> = {
    '/g.ents': 'data ds = mut [5:u8; 8]\nexport global n: u32 = 3\nexport global s: []mut u8 = ds\nexport func store(v: u32) { n = v }\n',
    '/main.ents': `export memory
import "./g" (
  "n" global n: u32
  "n" global m: u32
  "s" global s: []mut u8
  "s" global t: []mut u8
  "store" func store(v: u32)
)
data a = mut [0:u8; 32]
data b = mut [7:u8; 32]
inline func copy_after(x: u32, at: u32) {
  let (d, f): ([*]mut u8, [*]u8) = (a, b)
  let end = at + x
  m = 9
  d[at..end] = f[..x]
}
inline func wipe() { m = 9 }
export func between(at: u32) {
  let (d, f): ([*]mut u8, [*]u8) = (a, b)
  let end = at + n
  m = 9
  d[at..end] = f[..n]
}
export func inlined(at: u32) {
  let (d, f): ([*]mut u8, [*]u8) = (a, b)
  let end = at + n
  wipe()
  d[at..end] = f[..n]
}
export func called(at: u32) {
  let (d, f): ([*]mut u8, [*]u8) = (a, b)
  let end = at + n
  store(9)
  d[at..end] = f[..n]
}
export func inside(at: u32) {
  let (d, f): ([*]mut u8, [*]u8) = (a, b)
  d[at..at + n] = (if at > 0 { m = 9  f } else { f })[..n]
}
export func slice(at: u32) {
  let (d, f): ([*]mut u8, [*]u8) = (a, b)
  d[at..at + s.len] = (if at > 0 { t.len = 2  f } else { f })[..s.len]
}
export func passed(at: u32) -> u32 {
  n = 3
  copy_after(n, at)
  let t: u32 = 0
  for x in a { t += x }
  return t
}`,
  }
  const aliased = async () => {
    const bytes = await (await wasmOfFiles(ALIASED)).bytes
    return (await WebAssembly.instantiate(new WebAssembly.Module(bytes as BufferSource), {})).exports as Record<string, (at: number) => number>
  }
  test('a comparison with a global proves nothing, under either name', async () => {
    const main = (compared: string, used: string) => ALIASED['/main.ents'].replace(/data a =[\s\S]*/, `data a = mut [0:u8; 32]\nexport func f(x: u32) -> u32 {\n  assert x <= ${compared} && ${compared} <= 16\n  m = 40\n  return a[x..${used}].len\n}`)
    for (const [compared, used] of [['n', 'n'], ['m', 'm'], ['n', 'm']]) {
      const { errors } = await wasmOfFiles({ ...ALIASED, '/main.ents': main(compared, used) })
      expect(errors.map((e) => e.message)).toEqual([expect.stringContaining('cannot use .len on ?[]mut u8')])
    }
  })
  test('two names of one global are one value, within a statement', async () => {
    const copies = async (copy: string) => {
      const { errors, check } = await wasmOfFiles({ ...ALIASED, '/main.ents': ALIASED['/main.ents'].replace(/inline func copy_after[\s\S]*/, `export func f(at: u32) {\n  let (d, f): ([*]mut u8, [*]u8) = (a, b)\n  ${copy}\n}`) })
      expect(errors).toEqual([])
      return check.lengthChecked.size === 0
    }
    expect(await copies('d[at..at + n] = f[..m]')).toBe(true)
    expect(await copies('d[..s.len] = t')).toBe(true)
    expect(await copies('d[at..at + n] = (if at > 0 { m = 9  f } else { f })[..n]')).toBe(false)
    expect(await copies('d[at..at + n] = (if at > 0 { n = 9  f } else { f })[..m]')).toBe(false)
  })
  for (const name of ['between', 'inlined', 'called', 'inside', 'slice']) {
    test(`a global written under its other name: ${name}`, async () => {
      const e = await aliased()
      expect(() => e[name](1)).toThrow()
    })
  }
  test('an argument is the value it had, also in an inlined function that writes the global it is', async () => {
    const e = await aliased()
    expect(e.passed(1)).toBe(21)
  })

  test('not what the statement itself writes between its reads', () => {
    expect(same('d[..a] = (if b == 1 { a = 2  q } else { q })[..a]')).toBe(false)
    expect(same('d[..a] = q[..g()]', 'func g() -> u32 { a = 2  return a }')).toBe(false)
    expect(same('d[a..a + b] = q[g()..c + b]', 'func g() -> u32 { a = 2  return c }')).toBe(false)
    expect(same('d[..p.used] = g()[..p.used]', 'func g() -> [*]u8 { p.used = 2  return q }')).toBe(false)
    expect(same('d[..count] = (if b == 1 { call()  q } else { q })[..count]')).toBe(false)
  })

  test('a copy of unequal lengths still traps, whatever wrapped', async () => {
    const e = await run(`data dst = mut [0:u8; 8]
data src = [1:u8, 2, 3, 4]
export func f(a: u32, b: u32, n: u32) -> u32 {
  let (d, q) = (dst.ptr, src.ptr)
  d[a..b - 1] = q[a + 1..b]
  d[..n] = q[a..b]
  return dst[0] as u32
}`)
    expect(e.f(1, 3, 2)).toBe(2)
    expect(() => e.f(1, 3, 1)).toThrow()
    expect(() => e.f(0, 4294967295, 0)).toThrow()
  })
})

describe('a count that is the length of a slice has its bytes in memory (#642)', () => {
  const tests = (code: string) => watOfSource(`export memory\ntype P = (a: u32, b: u32, c: u32)\nexport func f(s: []mut u32, r: []u32, d: [*]mut u32, q: [*]u32, w: [*]mut u64, z: [*]mut u16, n: u32, at: u32) {\n${code}\n}`).match(/i32\.le_u \S+ \S+ \(i32\.const \d{6,}\)|i32\.shr_u \S+ \S+ \(i32\.const (29|30|31)\)/g)?.length ?? 0

  test('no test of one, nor of a range of one', () => {
    for (const code of ['s[..] = 0', 'd[..s.len] = 0', 'd[at..at + s.len] = 0', 's[..] = r', 'd[..n] = r', 's[..n] = q[..n]', 's[at..n] = 0', 'let k = s.len\nd[..k] = 0', 'let x = q[..n]\nd[..x.len] = 0', 'z[..s.len] = 0', 'd[..r.len] = r\nd[..r.len] = 0']) {
      expect([code, tests(code)]).toEqual([code, 0])
    }
  })

  test('one of any other count, also of a slice of narrower elements', () => {
    for (const code of ['d[..n] = 0', 'd[..n] = q[..n]', 'd[at..n] = 0', 'w[..s.len] = 0', 'd[..s.len + 1] = 0', 'd[..s.len - n] = 0', 'let k = s.len\nk += n\nd[..k] = 0']) {
      expect([code, tests(code)]).toEqual([code, 1])
    }
  })

  // A def is an exact number in a length (#687), and in a bound the value of
  // its type, which is what runs
  test('none where the count is known to be few, by its type, a comparison or an earlier test', () => {
    expect(tests('d[..n] = 0')).toBe(1)
    expect(tests('assert n <= 100\nd[..n] = 0')).toBe(0)
    expect(tests('assert at <= n && n <= 100\nd[at..n] = 0')).toBe(0)
    expect(tests('assert n <= 100\nd[at..n] = 0')).toBe(1)
    expect(tests('assert at + n <= 100\nd[at..at + n] = 0')).toBe(1)
    expect(tests('assert n <= 100\nd[at..at + n] = 0')).toBe(0)
    // (the assert's own comparison is the one that is left)
    expect(tests('assert n <= 1073741823\nd[..n] = 0')).toBe(1)
    expect(tests('assert n <= 1073741824\nd[..n] = 0')).toBe(2)
    expect(tests('d[..n] = 0\nd[..n] = 1')).toBe(1)
    expect(tests('d[..n] = 0\nif at == 1 { d[at..at + n] = 1 }')).toBe(1)
    expect(tests('d[at..at + n] = 0\nfor i in 3 { d[..n] = 1 }')).toBe(1)
    expect(tests('d[..n] = 0\nn += 1\nd[..n] = 1')).toBe(2)
    expect(tests('if at == 1 { d[..n] = 0 }\nd[..n] = 1')).toBe(2)
    expect(tests('d[..n] = 0\nw[..n] = 1')).toBe(2)
    expect(tests('w[..n] = 0\nd[..n] = 1')).toBe(1)
    expect(tests('z[..n] = 0\nd[..n] = 1')).toBe(2)
    // whatever the fill is: one memory.fill, or a loop
    expect(tests('d[..n] = 7')).toBe(1)
    expect(tests('d[..n] = at')).toBe(1)
    expect(tests('d[..n] = 7\nd[..n] = at')).toBe(1)
    expect(tests('d[..n] = 7\nd[..n] = 0')).toBe(1)
    expect(tests('d[..n] = 0\nd[..n] = 7')).toBe(1)
    expect(tests('w[..n] = 7\nd[..n] = 7')).toBe(1)
    expect(tests('d[..n] = 7\nw[..n] = 7')).toBe(2)
  })

  test('a def of typed arithmetic is its value in a bound', () => {
    const copy = (n: string) => {
      const { check } = checked(`def large = 4294967291:u32\ndef half = (4294967295:u32 - 4) / 2\nexport func f(${PARAMS}) {\n${n} = q[..2147483645]\n}`)
      expect(check.errors.map((e) => e.message)).toEqual([])
      return check.lengthChecked.size === 0
    }
    expect(copy('d[a..a + half]')).toBe(true)
    expect(copy('d[a..a + (large / 2)]')).toBe(true)
    expect(copy('d[a..a + large]')).toBe(false)
  })

  // A fill with a value that is no one byte is a loop, up to the end of
  // memory, or, where that is 2^32, through address 0 (reference 9.4)
  test('a looped fill of an impossible length writes to the end of memory, and traps there', async () => {
    const source = (pages: number) => `export memory ${pages}\nexport func sevens(p: u32, n: u32) { let s: []mut u32 = (p as [*]mut u32, n)  s[..] = 7 }`
    const start = async (pages: number) => (await WebAssembly.instantiate(new WebAssembly.Module((await wasmOfSource(source(pages))) as BufferSource), {})).exports as unknown as { memory: WebAssembly.Memory; sevens(p: number, n: number): void }
    const small = await start(2)
    expect(() => small.sevens(1024, 2 ** 30 + 1)).toThrow()
    const words = new Uint32Array(small.memory.buffer)
    expect([words[255], words[256], words[32767], words.filter((w) => w === 7).length]).toEqual([0, 7, 7, 130048 / 4])
  })

  // A length the program states too large wraps its bytes: what is moved is
  // less than the slice says, never outside of it.
  for (const [type, size] of [['u16', 2], ['u32', 4], ['u64', 8], ['(a: u32, b: u32, c: u32)', 12]] as const) {
    test(`a stated length of 2^32 bytes of ${size} or more writes less, and only inside the slice`, async () => {
      const zero = size === 12 ? '(0, 0, 0)' : '0'
      const e = await run(`type T = ${type}
export func fill(p: u32, n: u32) { let d: []mut T = (p as [*]mut T, n)  d[..] = ${zero} }
export func copy(p: u32, q: u32, n: u32) {
  let d: []mut T = (p as [*]mut T, n)
  let s: []T = (q as [*]T, n)
  d[..] = s
}`)
      const memory = new Uint8Array((e.memory as unknown as WebAssembly.Memory).buffer)
      const reset = () => { for (let i = 0; i < 65536; i++) memory[i] = i % 251 + 1 }
      // Where the memory differs from what it was
      const written = () => { const at: number[] = []; for (let i = 0; i < 65536; i++) if (memory[i] !== i % 251 + 1) at.push(i); return at }
      const limit = Math.floor(0xffffffff / size)
      for (const n of [limit - 1, limit, limit + 1, limit + 2, limit + 3, 2 ** 30 - 1, 2 ** 30, 2 ** 30 + 1, 2 ** 29 + 1, 2 ** 31 + 1, 2 ** 32 - 1]) {
        const bytes = Number((BigInt(n) * BigInt(size)) & 0xffffffffn)
        for (const [p, q] of [[1024, 8192], [1024, 1030], [1030, 1024]]) {
          const moved = bytes + Math.max(p, q) <= 65536 ? bytes : null
          reset()
          if (p + bytes <= 65536) {
            e.fill(p, n)
            expect(written()).toEqual(Array.from({ length: bytes }, (_, i) => p + i))
          } else {
            expect(() => e.fill(p, n)).toThrow()
            expect(written()).toEqual([])
          }
          reset()
          if (moved === null) {
            expect(() => e.copy(p, q, n)).toThrow()
            expect(written()).toEqual([])
          } else {
            e.copy(p, q, n)
            for (let i = 0; i < 65536; i++) if (memory[i] !== (i >= p && i < p + bytes ? (q + i - p) % 251 + 1 : i % 251 + 1)) throw new Error(`byte ${i} after a copy of ${n}`)
          }
        }
      }
    })
  }
})

async function run(body: string): Promise<Record<string, (...args: number[]) => number>> {
  const bytes = await wasmOfSource(`export memory\n${body}`)
  const { instance } = (await WebAssembly.instantiate(bytes as BufferSource, {})) as unknown as WebAssembly.WebAssemblyInstantiatedSource
  return Object.fromEntries(Object.entries(instance.exports).map(([name, f]) => [name, typeof f === 'function' ? (...args: number[]) => (f(...args) ?? 0) >>> 0 : f])) as Record<string, (...args: number[]) => number>
}

// A program of several files, by path: what the checker says of /main.ents,
// and its wasm
async function wasmOfFiles(files: Record<string, string>) {
  const load = await loadModule('/main.ents', { readFile: async (path) => files[path.replace(/^[A-Z]:/, '').replaceAll('\\', '/')] ?? null, realPath: (path) => path })
  if (load.errors.length > 0) throw new Error(`${load.errors[0].message}\n${files['/main.ents']}`)
  const program = typecheckProgram(load.modules, load.entry.path, { includeTests: false })
  const check = program.results.get(load.entry.path)!
  return { errors: program.errors, check, get bytes() { return wasmOfWat(programToWat(load.modules, program.results, load.entry.path)) } }
}

// Random bodies of comparisons, sums, writes, loops, nested functions,
// defers and early exits around ranges and copies. In the twin each range is
// made and each copy done by a function that tests it, and notes which test
// failed. Where the checker had proven it, that is a wrong proof.
describe('every range and length proven in a random program holds when it runs', () => {
  const rng = (seed: number) => () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  const CONSTANTS = ['0', '1', '1', '2', '3', '2147483648', '4294967295'].map((n) => `${n}:u32`)

  // A program with nothing between most of its statements, or a condition and
  // its block: what a let or an assignment gives is in parentheses, so that
  // the next word may touch it (#737)
  const packed = (body: string, sites: readonly Site[], random: () => number): string => {
    const closed = (line: string) => /[)}\]{]$/.test(line.replace(/@(\d+)@$/, (_, k) => sites[Number(k)].plain))
    const whole = (value: string) => value.split('{').length === value.split('}').length
    return body.split('\n')
      .map((line) => line.replace(/^(let \w+: u32 =|\w+ \+?=) (.+)$/, (all, start, value) => (whole(value) ? `${start} (${value})` : all)).replace(/\) \{/g, '){').replace(/\) when /g, ')when '))
      .reduce((out, line) => `${out}${closed(out) && /^[a-z}]/.test(line) && random() < 0.9 ? '' : '\n'}${line}`)
  }

  // A program, with @k where its site k is: a range that is read, or a copy
  interface Site { plain: string; twin: string; away?: boolean }
  function program(seed: number): { body: string; sites: Site[] } {
    const random = rng(seed)
    const below = (k: number) => Math.floor(random() * k)
    const pick = <T>(list: readonly T[]): T => list[below(list.length)]
    const sites: Site[] = []
    const site = (plain: string, twin: (k: number) => string) => {
      sites.push({ plain, twin: twin(sites.length) })
      return `@${sites.length - 1}@`
    }
    // The variables in scope, and the sums the last of them were given
    let scope = ['a', 'b', 'c', 'n', 't.x', 't.1', 'm']
    let sums: [name: string, start: string, count: string][] = []
    let funcs = ['put']
    let names = 0
    // In a nested function, which declares none
    let inside = false
    const SHARED = ['g', 'g2', 'gs.len', 'cell.used', 'p.used', 'p.ids.len', 'cell.inner.at']
    // (one global has two names, and is written by the other as well)
    const OTHER: Record<string, string> = { g: 'g2', g2: 'g', 'gs.len': 'gs2.len', 'p.used': 'cell.used', 'cell.used': 'p.used' }
    const atom = (): string => (random() < 0.7 ? pick(scope) : random() < 0.5 ? pick(SHARED) : pick(['s.len', 's.len', 'w', 'v', '(j as u32)']))
    const term = (): string => random() < 0.75 ? atom() : pick([() => pick(CONSTANTS), () => `(${atom()} * ${1 + below(3)})`, () => '(w + v)', () => 'take()', () => `${atom()} % 9`])()
    const sum = (): string => random() < 0.5 ? term() : `(${term()} ${pick(['+', '+', '-'])} ${term()})`
    const u32s = () => scope.filter((x) => x !== 'm')

    // An object to range, and how the twin gives it: its slice, and whether
    // it is a many-pointer, whose ranges are not tested
    // (a place that is assigned starts with a name)
    const object = (assigned = false): [plain: string, twin: string, many: boolean] => pick([
      () => ['s', 's', false] as [string, string, boolean], () => ['s', 's', false] as [string, string, boolean], () => ['arr', 'arr', false] as [string, string, boolean],
      () => ['q', '(q, 0)', true] as [string, string, boolean], () => ['q', '(q, 0)', true] as [string, string, boolean], () => ['p.ids', 'p.ids', false] as [string, string, boolean],
      () => { if (assigned) return ['s', 's', false] as [string, string, boolean]
        const e = `(if ${compare()} { ${write()}  s } else { s })`; return [e, e, false] as [string, string, boolean] },
    ])()
    const ranged = (o: string, x: string, y: string) => `${o}[${x === '0' && random() < 0.5 ? '' : x}..${y}]`
    const look = (o: string, twin: string, x: string, y: string) => site(`(${ranged(o, x, y)} ?? zs)`, (k) => `look(${k}, ${twin}, ${x}, ${y})`)
    const see = (view: string) => `h = h * 31 + ${view}.len`

    // A copy of as many elements as often as not, in two spellings
    // A fill of 4-byte elements, whose count must be one memory holds
    const wide = (): string => {
      const word = () => pick(u32s())
      const [x, y] = [pick([word(), word(), '0']), random() < 0.5 ? word() : `${word()} ${pick(['+', '-'])} ${word()}`]
      const c = pick([`${y} - ${x} <= 6`, `${x} <= ${y} && ${y} <= 6`, `${y} <= 6`, `${y} <= 2000000000`, `${y} - ${x} < 1073741824`])
      const [from, to] = pick([[x, y], [x, y], [x, `${x} + ${y}`]])
      const fill = () => site(`qw[${from}..${to}] = 9`, (k) => `fill(${k}, ${from}, ${to})`)
      return pick([fill, () => `assert ${c}\n${fill()}`, () => `if ${c} {\n${fill()}\n}`, () => `${fill()}\n${random() < 0.4 ? `${write()}\n` : ''}${fill()}`])()
    }
    const copy = (): string => {
      if (random() < 0.12) return wide()
      const known = sums.length > 0 && random() < 0.6 ? pick(sums) : null
      const count = known ? known[2] : term()
      const spell = (start: string): [string, string] => [start, known && start === known[1] ? known[0] : pick([`${start} + ${count}`, `${count} + ${start}`, `(${start} + 1 + ${count}) - 1`, `${start} - n + ${count} + n`])]
      const [d, dTwin, dMany] = random() < 0.7 ? ['q', '(q, 0)', true] : object(true)
      const [x, y] = random() < 0.75 ? spell(known ? known[1] : pick(['0', atom(), sum()])) : [atom(), atom()]
      if (random() < 0.3) {
        const [from] = pick([['s'], ['p.ids'], ['arr']])
        const end = random() < 0.6 ? pick([`${x} + ${from}.len`, `${from}.len + ${x}`]) : y
        return site(`${d}[${x}..${end}] = ${from}`, (k) => `copy_all(${k}, ${dTwin}, ${dMany}, ${x}, ${end}, ${from})`)
      }
      // (a source that writes the count both are made of, on its way)
      const written = OTHER[count] ?? count
      const writes = `(if ${compare()} { ${written} = ${term()}  s } else { s })`
      const [o, oTwin, oMany] = (written !== count || u32s().includes(count)) && random() < 0.15 ? [writes, writes, false] : random() < 0.6 ? ['q', '(q, 0)', true] : object()
      const [z, w] = random() < 0.8 ? spell(pick(['0', atom(), sum()])) : [atom(), atom()]
      return site(`${d}[${x}..${y}] = ${o}[${z}..${w}]`, (k) => `copy(${k}, ${dTwin}, ${dMany}, ${x}, ${y}, ${oTwin}, ${oMany}, ${z}, ${w})`)
    }

    const write = (): string => pick([
      () => `${pick(u32s())} = ${sum()}`, () => `${pick(u32s())} = ${sum()}`, () => `${pick(u32s())} += ${pick(CONSTANTS)}`, () => `(${pick(u32s().filter((x) => !x.includes('.')))}, _) = (${sum()}, 1)`,
      () => `t = (${sum()}, ${sum()})`, () => `s.len = ${term()}`, () => 's = buf', () => 's = p.ids', () => `g = ${sum()}`, () => `g2 = ${sum()}`, () => `gs2.len = ${below(9)}`, () => 'gs = p.ids', () => 'reset()', () => `p.used = ${sum()}`, () => 'cell.ids.len = 3',
      () => 'p = other', () => 'p = cell', () => 'touch()', () => `${pick(funcs)}()`, () => 'w += 200', () => 'v = w', () => `j = ${atom()} as i32`,
    ])()
    const compare = (): string => `${atom()} ${pick(['<', '<=', '>', '>=', '==', '!='])} ${random() < 0.7 ? atom() : pick(CONSTANTS)}`

    // A view of a range whose length is a number, which is a number too:
    // rounded down at each step (#752), and the let it is of, if any
    const knownView = (): [string, string] => {
      const range = pick(['arr[..]', 'arr[..5]', 'arr[3..]', 'arr[1..7]', 'buf[..]', 'buf[1..]', 'buf[2..11]', 'buf[3..6]'])
      const views = pick(['.u16.u8', '.u32.u8', '.u32.u16.u8', '.u16.u32.u8', '.u16.u16.u8'])
      if (inside || random() < 0.4) return ['', `${range}${views}`]
      const name = `v${names++}`
      return [`let ${name} = ${range}\n`, `${name}${views}`]
    }

    // A comparison that proves the range it guards, unless what is written
    // on the way there undoes it
    const guarded = (loop: boolean): string => {
      const array = random() < 0.35
      // (a view's length is its source's rounded down, and no other's)
      const [viewed, known] = !array && random() < 0.2 ? knownView() : ['', null]
      const o = array ? 'arr' : known ?? pick(['s', 's', 's', 'p.ids', 'p.ids', 'cell.ids', 's.u16.u8', 'p.ids.u32.u8'])
      // (the length by the name of a variable that was given it, where it is
      // compared, where it is an end, or both)
      const named = !array && random() < 0.4 ? fresh() : null
      const len = array ? pick(['arr.len', '8']) : named && random() < 0.7 ? named : `${o}.len`
      const VARS = [...scope, 'w', 's.len', 'g', 'g2', ...(named ? [named, named, named] : []), 'p.used', 'cell.used', 'p.ids.len']
      const part = () => {
        const v = pick(VARS)
        return random() < 0.25 && v !== 'w' ? pick([() => `${v} + ${1 + below(3)}`, () => `${v} - ${1 + below(3)}`, () => `${v} + ${pick(u32s())}`])() : random() < 0.2 ? pick(['0', '1', '2', '4', '6', '8']) : v
      }
      const [x, y] = [part(), part()]
      const form = array ? 0 : below(4)
      if (named) scope = [...scope, named]
      const held = viewed + (named ? `let ${named}: u32 = ${o}.len\n${random() < 0.25 ? `${write()}\n` : ''}` : '')
      // (a range of a bound near the one compared, which says nothing of it)
      const near = (v: string) => (random() < 0.06 ? v.replace(/ [+-] \S+$/, '') : random() < 0.06 && v !== 'w' ? `${v} + 1` : v)
      const le = (l: string, h: string) => pick([`${l} <= ${h}`, `${h} >= ${l}`, `${l} < ${h}`, `!(${l} > ${h})`, `${h} > ${l}`])
      // (now and then the bounds the other way round, both within the length)
      const swapped = (form === 0 || form === 3) && random() < 0.15
      const c = form === 1 ? le(y, len) : form === 2 ? le(x, len) : `${le(x, y)} && ${le(y, len)}${swapped ? ` && ${le(x, len)}` : ''}`
      const use = () => {
        const [x_, y_] = [near(x), near(y)]
        const range = swapped ? look(o, o, y, x) : form === 1 ? look(o, o, '0', y_) : form === 2 ? site(`(${o}[${x_}..] ?? zs)`, (k) => `look(${k}, ${o}, ${x_}, ${o}.len)`) : look(o, o, x_, y_)
        const step = random() < 0.35 ? `${random() < 0.7 ? write() : copy()}\n` : ''
        return `${step}${pick([() => see(range), () => see(range), () => see(range), () => `defer note(${range}.len)`, () => `for el in ${range}[..2] ?? zs { h += el }`])()}`
      }
      return held + pick([
        () => `if ${c} {\n${use()}\n}`, () => `assert ${c}\n${use()}`, () => `return when !(${c})\n${use()}`, () => `if !(${c}) { ${pick(['return', write()])} } else {\n${use()}\n}`,
        () => `if !(${c}) { return }\n${use()}\n${use()}`, () => `if ${compare()} && ${c} {\n${use()}\n}`, () => `if ${c} && ${look(o, o, x, y)}.len != 5 { ${write()} }`,
        () => (loop ? `break when !(${c})\n${use()}` : `do { break when !(${c})\n${use()} }`),
        () => `assert ${c}\n${leaving(loop, use, [x, y, len])}\n${use()}`,
        () => `assert ${c}\n${pick(['do', 'for _ in 2', 'loop'])} {\n${leaving(true, use, [x, y, len]).replace(/continue/g, 'break')}\n${use()}\n${pick(['', use()])}\nbreak\n}\n${pick(['', use()])}`,
        // (a branch of a chain that writes, beside others that use what was
        // compared before it, also in a loop around it and after it)
        () => `assert ${c}\n${pick(['', '', write()])}\nif ${compare()} { ${write()} } elif ${pick([compare, () => `take() ${pick(['<', '>'])} ${atom()}`])()} {\n${use()}\n} else {\n${use()}\n}`,
        () => `assert ${c}\n${pick(['do', 'for _ in 2'])} {\nif ${compare()} { ${write()} } else {\n${use()}\n}\n${pick(['', use()])}\n}`,
        () => `assert ${c}\nif ${compare()} { ${write()} } else {\n${pick(['', write()])}\nif ${compare()} { ${write()} } else {\n${use()}\n}\n${pick(['', use()])}\n}`,
      ])()
    }
    // A branch that writes and always leaves, whose write has run for nothing
    // after it but where it goes. Mostly it writes one of what was compared,
    // out of range
    const leaving = (loop: boolean, use: () => string, compared: string[] = []): string => {
      const places = compared.filter((v) => /^(?!w$|m$|arr\b)[a-z]\w*(\.\w+)?$/.test(v))
      const put = () => {
        if (!places.length || random() < 0.3) return write()
        const place = pick(places)
        return place.endsWith('.len') ? `${place} = ${below(3)}` : `${place} ${pick(['=', '+='])} ${pick([7, 9, 40])}`
      }
      const go = () => pick(['return', 'return', random() < 0.3 ? 'unreachable' : 'return', ...(loop ? ['continue', 'continue', 'continue', 'break', 'break', 'break'] : [])])
      const then = () => `${put()}\n${random() < 0.3 ? `${use()}\n` : ''}${go()}`
      return pick([
        () => `if ${compare()} {\n${then()}\n}`, () => `if ${compare()} {\n${then()}\n}`, () => `if ${compare()} { h += 1 } else {\n${then()}\n}`,
        () => `if ${compare()} {\n${then()}\n} elif ${compare()} { h += 2 }`, () => `if ${compare()} {\nif ${compare()} {\n${then()}\n} else {\n${then()}\n}\n}`,
        // (one that goes to one of two places, and one that may go on)
        () => `if ${compare()} {\n${put()}\nif ${compare()} { ${go()} }\n${then()}\n}`,
        () => `if ${compare()} {\n${put()}\nif ${compare()} { ${go()} }\n}`,
      ])()
    }
    // An element that is read or written, by a comparison of its index with a
    // length: in what it guards, in the value of a return, in a while and
    // after one, and in a loop that counts to the length
    const element = (o: string, x: string): string => random() < 0.65
      ? `h = h * 31 + ${site(`(${o}[${x}] ?? 99)`, (k) => `at(${k}, ${o}, ${x})`)}`
      : site(`if let slot = &${o}[${x}] { slot.* = 5 }`, (k) => `set_at(${k}, ${o}, ${x})`)
    // (a loop that goes on traps, as its twin does)
    const fuel = (): [before: string, pass: string] => {
      const name = `fuel${names++}`
      return [`let ${name}: u32 = 0`, `${name} += 1\nif ${name} > 24 { unreachable }`]
    }
    const indexed = (loop: boolean): string => {
      const [viewed, known] = random() < 0.2 ? knownView() : ['', null]
      const o = known ?? pick(['s', 's', 's', 's', 'arr', 'p.ids', 'cell.ids', 's.u16.u8', 'p.ids.u32.u8'])
      const named = o !== 'arr' && random() < 0.4 ? fresh() : null
      const len = o === 'arr' ? pick(['arr.len', '8']) : named && random() < 0.7 ? named : o.endsWith('.u8') && random() < 0.2 ? pick(['s.len', 's.u16.len', 's.u32.u8.len']) : `${o}.len`
      const [before, pass] = fuel()
      if (named) scope = [...scope, named]
      const held = viewed + (named ? `let ${named}: u32 = ${o}.len\n${random() < 0.2 ? `${write()}\n` : ''}` : '')
      const step = (odds: number) => (random() < odds ? `${write()}\n` : '')
      if (random() < 0.3) {
        const i = `i${names++}`
        const [head, index] = pick([[`${i} in ${len}`, i], [`${i} in ${len}`, i], [`${i}, el${i} in ${o}`, i], [`${i}, _ in ${o}`, `${i}${random() < 0.1 ? ' + 1' : ''}`], [`${i} in ${pick(u32s())}`, i]])
        const use = () => (random() < 0.8 ? element(o, index) : see(look(o, o, ...pick<[string, string]>([['0', index], [index, len]]))))
        return `${held}${before}\nfor ${head} {\n${pass}\n${step(0.15)}${use()}\n${pick(['', step(0.3), `continue when ${compare()}\n${use()}`, `for _ in 2 {\n${use()}\n${step(0.3)}}`])}\n}`
      }
      const x = pick([() => pick([...scope, ...scope, 'w', 'p.used', 'cell.used', 'g']), () => `${pick(scope)} + ${1 + below(3)}`, () => `${pick(scope)} - ${1 + below(3)}`, () => pick(['0', '1', '3', '7', '8'])])()
      const at = random() < 0.08 ? (/ [+-] /.test(x) ? x.replace(/ [+-] \S+$/, '') : /^\d$/.test(x) ? String(below(9)) : `${x} + 1`) : x
      const c = random() < 0.08 ? `${x} <= ${len}` : pick([`${x} < ${len}`, `${len} > ${x}`, `!(${x} >= ${len})`, `!(${len} <= ${x})`])
      const use = () => `${step(0.25)}${random() < 0.1 ? see(look(o, o, '0', x)) : element(o, at)}`
      // (a variable that starts in range, and is stepped past it by a loop)
      if (random() < 0.2) {
        const i = `i${names++}`
        const from = below(2)
        const head = pick([`while ${i} < ${pick(['9', 'n'])} {`, `loop {\nbreak when ${i} > 9`, 'for _ in 4 {'])
        const used = () => (random() < 0.7 ? element(o, i) : see(look(o, o, ...pick<[string, string]>([['0', i], [i, len]]))))
        return `${held}${before}\nlet ${i}: u32 = ${from}\n${head}\n${pass}\nassert ${len} > ${from}\n${step(0.1)}${used()}\n${i} += ${pick([1, 3, 5])}\n${pick(['', '', used()])}\n}`
      }
      const next = /^(?!g$|w$)[\w.]+$/.test(x) && !/^\d/.test(x) && x !== 'm' ? x : null
      return held + pick([
        () => `if ${c} {\n${use()}\n}`, () => `assert ${c}\n${use()}\n${use()}`, () => `return when !(${c})\n${use()}`, () => `if !(${c}) { return }\n${use()}`, () => `if ${compare()} && ${c} {\n${use()}\n}`,
        () => (loop ? `break when !(${c})\n${use()}` : `do { break when !(${c})\n${use()} }`),
        () => {
          if (inside) return `if ${c} { ${use()} }`
          const name = `r${names++}`
          const value = site(`(${o}[${at}] ?? 99)`, (k) => `at(${k}, ${o}, ${at})`)
          return `func ${name}() -> u32 {\n${step(0.2)}return ${pick(['', '', 'take() + '])}${value} when ${c}${pick(['', '', ' && take() > 0'])}\nreturn 7\n}\nh += ${name}()`
        },
        () => `${before}\nwhile ${c}${pick(['', '', ` && ${compare()}`, ' && take() > 0'])} {\n${pass}\n${use()}\n${next && random() < 0.8 ? `${next} += ${1 + below(2)}` : write()}\n${pick(['', `continue when ${compare()}`, `break when ${compare()}`, use()])}\n}`,
        () => `${before}\nwhile !(${c})${pick(['', '', '', ` || take() > 1`])} {\n${pass}\n${next ? `${next} = ${next} / ${2 + below(9)}` : write()}\n${pick(['', '', '', `break when ${compare()}`, 'do { break }'])}\n}\n${use()}`,
        () => `assert ${c}\n${leaving(loop, use, [x, len])}\n${use()}`,
        // (a return in a function that's called goes back to the call)
        () => inside ? `assert ${c}\n${use()}` : `assert ${c}\nfunc in${names}() {\n${leaving(false, () => 'h += 1', [x, len])}\nh += 1\n}\nin${names}()\n${use()}`,
        () => `${before}\nwhile ${c} {\n${pass}\n${leaving(true, use, [x, len])}\n${use()}\n${next ? `${next} += ${1 + below(2)}` : write()}\n}\n${pick(['', use()])}`,
        () => `${before}\nassert ${c}\n${pick(['for _ in 3', 'loop', 'loop'])} {\n${pass}\n${pick(['', use()])}\n${leaving(true, use, [x, len])}\n${use()}\n${pick(['', `break when ${compare()}`])}\n}\n${pick(['', use()])}`,
        () => `${before}\nwhile ${c} {\n${pass}\nfor _ in 2 {\n${use()}\n}\n${pick(['', inside ? '' : `func in${names}() { ${element(o, at)} }\nin${names}()`, `do { defer note(${site(`(${o}[${at}] ?? 99)`, (k) => `at(${k}, ${o}, ${at})`)})\n${step(0.4)}}`])}\n${next ?? 'a'} += 1\n}`,
      ])()
    }
    // A bound or an index a number away from a value: what is taken from it
    // may be more than it is known to be, and what is added more than it has
    // room for (#763). What the value is at most is compared, or as often as
    // not left to its type: `r` is at most 8, and `w` at most 255.
    const away = (loop: boolean): string => {
      const o = pick(['s', 's', 'arr', 'arr', 'p.ids'])
      const len = o === 'arr' ? pick(['arr.len', '8']) : `${o}.len`
      const v = pick([...u32s(), ...u32s(), 'p.used', 's.len', `${o}.len`, `(${pick(u32s())} - ${pick(u32s())})`, 'r', 'r', 'r', '(w as u32)'])
      const [j, k] = [1 + below(3), below(4)]
      const taken = random() < 0.6
      const typed = /^r$|^\(w/.test(v) && random() < 0.6
      const least = pick([`${v} > ${k}`, `${v} >= ${k}`, `${v} != ${k}`, `${k} < ${v}`, `!(${v} == ${k})`, `!(${v} < ${k})`])
      const most = `${v} ${pick(['<=', '<'])} ${pick(['3', '9', `${4294967295 - j}`, `${4294967296 - j}`, '4294967295'])}`
      const end = `${taken ? v : `${v} + ${j}`} ${pick(['<=', '<=', '<'])} ${len}`
      const c = typed ? (taken ? least : end) : `${taken ? least : most} && ${end}`
      const use = () => {
        const step = random() < 0.3 ? `${write()}\n` : ''
        if (!taken) return step + see(look(o, o, v, `${v} + ${j}`))
        return step + pick([() => element(o, `${v} - ${j}`), () => element(o, `${v} - ${j}`), () => see(look(o, o, `${v} - ${j}`, pick([v, len]))), () => see(look(o, o, '0', `${v} - ${j}`))])()
      }
      const [before, pass] = fuel()
      const first = sites.length
      const text = pick([
        () => `if ${c} {\n${use()}\n}`, () => `assert ${c}\n${use()}\n${use()}`, () => `return when !(${c})\n${use()}`, () => `if !(${c}) { return }\n${use()}`,
        () => (loop ? `break when !(${c})\n${use()}` : `do { break when !(${c})\n${use()} }`),
        () => `${before}\nwhile ${c} {\n${pass}\n${use()}\n${write()}\n}`,
        () => `assert ${c}\n${leaving(loop, use, [v, len])}\n${use()}`,
      ])()
      for (const made of sites.slice(first)) made.away = true
      return text
    }
    const block = (depth: number, loop: boolean): string => {
      const [outer, outerSums, outerFuncs] = [scope, sums, funcs]
      ;[scope, sums, funcs] = [[...scope], [...sums], [...funcs]]
      const body = Array.from({ length: 1 + below(4) }, () => statement(depth, loop)).join('\n')
      ;[scope, sums, funcs] = [outer, outerSums, outerFuncs]
      return `{\n${body}\n}`
    }
    // (siblings take each other's names: two variables of one name)
    const fresh = () => pick(['x', 'y', 'z', 'e'].filter((x) => !scope.includes(x)).concat([`k${names++}`]))
    // A sum of what is in memory or a global, and a copy that uses it, with
    // a write or a call between them as often as not
    const shared = (): string => {
      const name = fresh()
      const [start, count] = [pick([...SHARED, 'a']), pick(SHARED)]
      scope = [...scope, name]
      sums = [...sums, [name, start, count]]
      const between = pick([() => '', () => '', () => 'touch()', () => 'cell.used = 1', () => 'other.ids.len = 2', () => 'p.used += 1', () => 'g += 1', () => 'g2 += 1', () => 'gs2.len = 2', () => 'reset()', () => `${OTHER[count] ?? 'g2'} = ${term()}`, () => `${pick(funcs)}()`, () => 'h += 1'])()
      const from = random() < 0.5 ? `..${count}` : `${start}..${name}`
      const to = from.startsWith('..') ? `${start}..${name}` : `${start}..${count} + ${start}`
      const parts = (range: string) => range.startsWith('..') ? `0, ${range.slice(2)}` : range.replace('..', ', ')
      return `let ${name}: u32 = ${start} + ${count}\n${between}\n${site(`q[${to}] = q[${from}]`, (k) => `copy(${k}, (q, 0), true, ${parts(to)}, (q, 0), true, ${parts(from)})`)}`
    }
    const statement = (depth: number, loop: boolean): string => {
      if (random() < 0.08) return shared()
      if (random() < 0.08) return away(loop)
      const r = random()
      if (r < 0.14) return indexed(loop)
      if (r < 0.28) return guarded(loop)
      if (r < 0.5) return copy()
      if (r < 0.62) return write()
      if (r < 0.74) {
        const name = fresh()
        const [start, count] = [pick([atom(), '0']), term()]
        const text = `let ${name}: u32 = ${start} + ${count}`
        scope = [...scope, name]
        sums = [...sums, [name, start, count]]
        return text
      }
      if (r < 0.755) return `return when ${compare()}`
      if (r < 0.775) return leaving(loop, () => copy())
      if (loop && r < 0.8) return `${pick(['break', 'continue'])} when ${compare()}`
      if (depth === 0) return see(look('s', 's', pick(scope), pick(scope)))
      if (r < 0.84) {
        const i = `i${names++}`
        const outer = scope
        scope = scope.concat([])
        const text = `for ${i} in 3 ${block(depth - 1, true).replace('{', `{\nlet l${i}: u32 = ${i} + ${atom()}\nh += l${i}`)}`
        scope = outer
        return text
      }
      if (r < 0.87) return `do ${block(depth - 1, true).replace(/continue/g, 'break')}`
      if (r < 0.9) {
        const name = `f${names++}`
        inside = true
        const text = `func ${name}() ${block(0, false)}`
        inside = false
        funcs = [...funcs, name]
        return `${text}\n${random() < 0.7 ? `${name}()` : `defer ${name}()`}`
      }
      return `if ${compare()} ${block(depth - 1, loop)}${random() < 0.5 ? ` else ${block(depth - 1, loop)}` : ''}`
    }
    const lines = Array.from({ length: 8 }, () => statement(2, false)).join('\n')
    const body = seed % 2 === 0 ? packed(lines, sites, rng(seed * 31)) : lines
    return { body: `func put() { ${pick(['a', 'b', 'c', 'n', 't.x', 's.len', 'g', 'cell.used'])} = ${pick([...CONSTANTS, 'a', 'b', 'n'])} }
func take() -> u32 { ${random() < 0.6 ? `${pick(['a', 'b', 'c', 'n', 't.x', 's.len', 'g', 'p.used'])} = ${pick([...CONSTANTS, 'b', 'n'])}  ` : ''}return ${pick(['1', '2', 'a', 'n'])} }
${body}`, sites }
  }

  const GLOBALS = 'data gd = mut [2:u8; 8]\nexport global g: u32 = 2\nexport global gs: []mut u8 = gd\n'
  const module = (body: string) => `export memory
import "./g" (
  "g" global g: u32
  "g" global g2: u32
  "gs" global gs: []mut u8
  "gs" global gs2: []mut u8
)
type R = (used: u32, cap: u32, ids: []mut u8, inner: (at: u32, n: u32))
data fails = mut [0:u8; 1024]
data buf = mut [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
data pool = mut [3:u8; 64]
data arr = mut [4:u8; 8]
data zs = mut [0:u8; 1]
data qwords = mut [1:u32; 64]
data cell = mut R(3, 5, buf, (1, 2))
data other = mut R(2, 9, arr, (0, 4))
inline func reset() { g2 = 4  gs2.len = 1 }
global h: u32 = 7
func touch() { cell.used += 1  g += 1 }
func note(x: u32) { h = h * 33 + x }
func failed(k: u32, why: u8) { if let p = &fails[k] { p.* = why } }
func fits(k: u32, s: []mut u8, many: bool, x: u32, y: u32) {
  if !many && (x > y || y > s.len) { failed(k, 1)  unreachable }
}
func look(k: u32, s: []mut u8, x: u32, y: u32) -> []mut u8 {
  if x > y || y > s.len { failed(k, 1)  return zs }
  return s.ptr[x..y]
}
func at(k: u32, s: []u8, x: u32) -> u8 {
  if x >= s.len { failed(k, 1)  return 99 }
  return s.ptr[x]
}
func set_at(k: u32, s: []mut u8, x: u32) {
  if x >= s.len { failed(k, 1)  return }
  let to_ = s.ptr
  to_[x] = 5
}
func copy(k: u32, d: []mut u8, many: bool, x: u32, y: u32, s: []mut u8, from_many: bool, z: u32, w: u32) {
  fits(k, d, many, x, y)
  fits(k, s, from_many, z, w)
  if y - x != w - z { failed(k, 2)  unreachable }
  let (to_, from_) = (d.ptr + x, s.ptr + z)
  to_[..y - x] = from_[..y - x]
}
func fill(k: u32, x: u32, y: u32) {
  if y - x > 1073741823 { failed(k, 3)  unreachable }
  let to_ = qwords.ptr + x
  for i in y - x { to_[i] = 9 }
}
func copy_all(k: u32, d: []mut u8, many: bool, x: u32, y: u32, s: []mut u8) {
  fits(k, d, many, x, y)
  if y - x != s.len { failed(k, 2)  unreachable }
  let to_ = d.ptr + x
  to_[..y - x] = s.ptr[..y - x]
}
export func place() -> u32 => fails as u32
export func hash() -> u32 => h
export func f(a: u32, b: u32, c: u32, n: u32, w: u8, v: u8) {
let t = (x: c, y: a)
let m: u32 = 9
let r = n % 9
let j = 3:i32
let s: []mut u8 = (buf, if n < 12 { n } else { 12 })
let q: [*]mut u8 = pool
let qw: [*]mut u32 = qwords
let p: *mut R = cell
${body}
}`

  // (more of them, from another seed: PROOF_PROGRAMS=1000 PROOF_SEED=5000)
  const count = Number(process.env.PROOF_PROGRAMS ?? 120)
  test('random programs', async () => {
    const first = Number(process.env.PROOF_SEED ?? 1)
    const totals = { ran: 0, ranges: 0, indexes: 0, lengths: 0, held: 0, away: 0, reached: 0 }
    for (let seed = first; seed < first + count; seed++) {
      const { body, sites } = program(seed)
      const fill = (which: 'plain' | 'twin') => {
        // Where each site begins, to find what the checker said of it
        const at: number[] = []
        let out = ''
        for (const part of module(body).split(/@(\d+)@/).entries()) {
          if (part[0] % 2 === 0) { out += part[1]; continue }
          at[Number(part[1])] = out.length
          out += sites[Number(part[1])][which]
        }
        return { source: out, at }
      }
      const plain = fill('plain')
      const parsed = parse(plain.source)
      if (parsed.errors.length > 0) throw new Error(`seed ${seed}: ${parsed.errors[0].message}\n${plain.source}`)
      const compiled = await wasmOfFiles({ '/main.ents': plain.source, '/g.ents': GLOBALS })
      const { check } = compiled
      // (constant bounds past an array's end, or of two lengths, are refused,
      // and so is a sum of constants that does not fit its type)
      if (check.errors.length > 0 && check.errors.every((e) => /out of bounds|cannot copy \d+ elements|does not fit u32: a constant does not wrap/.test(e.message))) continue
      if (check.errors.length > 0) throw new Error(`seed ${seed}: ${check.errors[0].message} at ${plain.source.slice(check.errors[0].offset, check.errors[0].offset + 60)}\n${plain.source}`)
      const ranges = new Map<number, AST.SliceExpr>()
      const indexes = new Map<number, AST.IndexExpr>()
      // (of those that start at one place, the outermost: arr[..5].u16[i..j]
      // starts where arr[..5] does)
      const outer = <T extends AST.Expr>(map: Map<number, T>, e: T) => { if ((map.get(e.span.start)?.span.end ?? -1) < e.span.end) map.set(e.span.start, e) }
      for (const e of check.exprTypes.keys()) {
        if (e.kind === 'SliceExpr') outer(ranges, e)
        if (e.kind === 'IndexExpr') outer(indexes, e)
      }
      // What was proven at each site: 1, that the range is in bounds, and 2,
      // that the lengths are equal
      const proven = sites.map((s, k) => {
        // (an element is read or written by at or set_at in the twin)
        const element = /^(at|set_at)\(/.test(s.twin) ? /^(\(|if let slot = &)/.exec(s.plain) : null
        if (element) {
          // (one that the program was written without is none of its)
          if (plain.at[k] === undefined) return { fits: false, same: false, held: false }
          const index = indexes.get(plain.at[k] + element[1].length)
          if (!index) throw new Error(`seed ${seed}: no index at ${s.plain}\n${plain.source}`)
          const fits = check.proven.has(index)
          if (fits) totals.indexes++
          return { fits, same: false, held: false }
        }
        const copies = !s.plain.startsWith('(') || s.plain.includes('] = ')
        const of = (start: number) => {
          const range = ranges.get(start)
          const type = range && check.exprTypes.get(range)
          return { range, fits: !type || (type.kind === 'slice' && !type.optional) }
        }
        if (!copies) return { fits: of(plain.at[k] + 1).fits, same: false, held: false }
        const target = of(plain.at[k])
        if (s.plain.startsWith('qw')) return { fits: false, same: false, held: !!target.range && check.countFits.has(target.range) }
        const from = of(plain.at[k] + s.plain.lastIndexOf('] = ') + 4)
        return { fits: target.fits && from.fits, same: !!target.range && !check.lengthChecked.has(target.range), held: false }
      })
      const twin = fill('twin').source
      const start = async (source: string) => {
        const { instance } = (await WebAssembly.instantiate((await (await wasmOfFiles({ '/main.ents': source, '/g.ents': GLOBALS })).bytes) as BufferSource, {})) as unknown as WebAssembly.WebAssemblyInstantiatedSource
        const e = instance.exports as Record<string, (...args: number[]) => number> & { memory: WebAssembly.Memory }
        const initial = new Uint8Array(e.memory.buffer).slice()
        return { e, initial }
      }
      const modules = [await start(plain.source), await start(twin)]
      totals.ran++
      totals.ranges += proven.filter((p, k) => p.fits && sites[k].plain.includes('..')).length
      totals.lengths += proven.filter((p) => p.same).length
      totals.held += proven.filter((p) => p.held).length
      totals.away += proven.filter((p, k) => p.fits && sites[k].away).length
      const random = rng(seed * 7919)
      const value = () => [0, 0, 1, 1, 2, 3, 4, 5, 8, 12, 2 ** 31 - 1, 2 ** 31, 2 ** 32 - 2, 2 ** 32 - 1][Math.floor(random() * 14)]
      for (let run = 0; run < 24; run++) {
        const small = run % 2 === 0
        const args = Array.from({ length: 6 }, () => (small ? Math.floor(random() * 7) : value()))
        const results = modules.map(({ e, initial }) => {
          const memory = new Uint8Array(e.memory.buffer)
          const failsAt = e.place()
          memory.set(initial.subarray(0, 4096))
          let trapped = false
          try { e.f(args[0], args[1], args[2], args[3], args[4] & 255, args[5] & 255) } catch (error) {
            if (!(error instanceof WebAssembly.RuntimeError)) throw error
            trapped = true
          }
          const fails = memory.slice(failsAt, failsAt + sites.length)
          memory.fill(0, failsAt, failsAt + 1024)
          return { trapped, hash: e.hash() >>> 0, memory: memory.slice(0, 4096).join(), fails }
        })
        const said = () => `seed ${seed}, f(${args.join(', ')})`
        results[1].fails.forEach((why, k) => {
          if (why === 1 && proven[k].fits) throw new Error(`${said()}: ${sites[k].plain} was proven to fit\n${plain.source}`)
          if (why === 3 && proven[k].held) throw new Error(`${said()}: ${sites[k].plain} was proven to have its bytes in memory\n${plain.source}`)
          if (why === 2 && proven[k].same) throw new Error(`${said()}: ${sites[k].plain} was proven of one length\n${plain.source}`)
        })
        const [x, y] = results
        if (x.trapped !== y.trapped || x.hash !== y.hash || x.memory !== y.memory) throw new Error(`${said()}: the program and its twin differ: ${x.trapped}/${x.hash} and ${y.trapped}/${y.hash}\n${plain.source}\n=== twin\n${twin}`)
        if (!x.trapped) totals.reached++
      }
    }
    if (process.env.PROOF_PROGRAMS) console.log(totals)
    expect(totals.ran).toBeGreaterThan(count * 0.8)
    expect(totals.ranges).toBeGreaterThan(count)
    expect(totals.indexes).toBeGreaterThan(count)
    expect(totals.lengths).toBeGreaterThan(count)
    expect(totals.held).toBeGreaterThan(count / 8)
    expect(totals.away).toBeGreaterThan(count / 8)
    expect(totals.reached).toBeGreaterThan(count * 2)
  }, 60_000 + count * 400)
})
