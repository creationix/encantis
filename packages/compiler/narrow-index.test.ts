// What a comparison says holds wherever it must have been true, up to the
// first write that can have run since (#693): in the value of a
// `return v when c`, the body of a `while` and after it, the body of a `for`,
// and at an index, which is proven where it is below the length.

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { runTestsOfSource, wasmOfSource, watOfSource } from './test-utils'

const errorsOf = (source: string) => {
  const parsed = parse(source)
  expect(parsed.errors).toEqual([])
  return typecheck(parsed.module!, { source }).errors.map((e) => e.message)
}

describe('a comparison holds up to the first write that can have run since', () => {
  // What it is, the program, and whether each index and range in it is proven
  const CASES: [string, string, boolean][] = [
    ['while, after step', 'func f(s: []mut u8, b: u32) { while b < s.len { b += 1  s[b] = 1 } }', false],
    ['while, continue', 'func f(s: []mut u8, b: u32) { while b < s.len { s[b] = 1  b += 1  continue when b > 3  b += 1 } }', true],
    ['while, c writes', 'func f(s: []mut u8, b: u32) { func g() -> bool { b += 1  return true }  while b < s.len && g() { s[b] = 1 } }', false],
    ['while, c writes first', 'func f(s: []mut u8, b: u32) { func g() -> bool { b += 1  return true }  while g() && b < s.len { s[b] = 1 } }', false],
    ['while, nested writer called in body', 'func f(s: []mut u8, b: u32) { func g() { b += 1 }  while b < s.len { g()  s[b] = 1 } }', false],
    ['while, nested writer after use', 'func f(s: []mut u8, b: u32) { func g() { b += 1 }  while b < s.len { s[b] = 1  g() } }', true],
    ['while, inner loop steps', 'func f(s: []mut u8, b: u32) { while b < s.len { loop { break when b > 9  s[b] = 1  b += 1 } } }', false],
    ['while, inner for steps after', 'func f(s: []mut u8, b: u32) { while b < s.len { for k in 3 { s[b] = 1 }  b += 1 } }', true],
    ['while, s replaced', 'func f(s: []mut u8, b: u32) { while b < s.len { s = s[1..] ?? s  s[b] = 1 } }', false],
    ['while in a loop', 'func f(s: []mut u8, b: u32) { for j in 3 { while b < s.len { s[b] = 1  b += 1 }  b = 0 } }', true],
    ['while, memory write', 'type T = (n: u32)  func f(s: []mut u8, t: *mut T) { while t.n < s.len { s[0:u32*t.n + t.n] = 1  s[t.n] = 1 } }', false],
    ['while, memory', 'type T = (n: u32)  func f(s: []mut u8, t: *mut T) { while t.n < s.len { s[t.n] = 1  t.n += 1 } }', true],
    ['after while', 'func f(s: []mut u8, b: u32) -> []mut u8 { while b > s.len { b -= 1 } return s[b..] }', true],
    ['after while, break', 'func f(s: []mut u8, b: u32) -> []mut u8 { while b > s.len { b -= 1  break when b == 9 } return s[b..] }', false],
    ['after while, inner break', 'func f(s: []mut u8, b: u32) -> []mut u8 { while b > s.len { b -= 1  loop { break } } return s[b..] }', true],
    ['after while, outer break', 'func f(s: []mut u8, b: u32) -> []mut u8 { do o { while b > s.len { b -= 1  break o } return s[b..] } return s }', true],
    ['after while, outer break, outside', 'func f(s: []mut u8, b: u32) -> []mut u8 { do o { while b > s.len { b -= 1  break o } } return s[b..] }', false],
    ['after while, c writes', 'func f(s: []mut u8, b: u32) -> []mut u8 { func g() -> bool { b += 1  return false } while b > s.len || g() { b -= 1 } return s[b..] }', false],
    ['after while, then written', 'func f(s: []mut u8, b: u32) -> []mut u8 { while b > s.len { b -= 1 } b += 1 return s[b..] }', false],
    ['after while, &&', 'func f(s: []mut u8, b: u32, c: bool) -> []mut u8 { while b > s.len && c { b -= 1 } return s[b..] }', false],
    ['for, n written', 'func f(s: []mut u8) { for k in s.len { s[k] = 1  s = s[..1] ?? s } }', false],
    ['for, n written before', 'func f(s: []mut u8) { for k in s.len { s = s[..1] ?? s  s[k] = 1 } }', false],
    ['for, copy of n', 'func f(s: []mut u8) { let n = s.len for k in n { s[k] = 1  n = 0 } }', false],
    ['for, n written by nested', 'func f(s: []mut u8) { func g() { s = s[..1] ?? s } for k in s.len { s[k] = 1  g() } }', false],
    ['for, other', 'func f(s: []mut u8, t: []u8) { for k in t.len { s[k] = 1 } }', false],
    ['for, inner', 'func f(s: []mut u8, t: []mut u8) { for k in t.len { for j in s.len { s[j] = t[k] } } }', true],
    ['for, shadow', 'func f(s: []mut u8, n: u32) { for k in s.len { s[k] = 1 } for k in n { s[k] = 1 } }', false],
    ['for element index', 'func f(s: []mut u8) { for k, v in s { s[k] = v } }', true],
    ['for range element index', 'func f(s: []mut u8) { for k, v in s[1..] ?? [] { s[k] = v } }', false],
    ['for signed count', 'func f(s: []mut u8, n: i32) { assert n as u32 < s.len for k in n { s[k] = 1 } }', false],
    ['for, <= is not <', 'func f(s: []mut u8, b: u32) { assert b <= s.len  s[b] = 1 }', false],
    ['==', 'func f(s: []mut u8, b: u32) { assert b == s.len  s[b] = 1 }', false],
    ['or keeps the weaker', 'func f(s: []mut u8, b: u32, c: bool) { if (c && b < s.len) || (!c && b <= s.len) { s[b] = 1 } }', false],
    ['if or', 'func f(s: []mut u8, b: u32, c: bool) { if b >= s.len { if c { return } else { return } } s[b] = 1 }', true],
    ['after elifs, the weaker', 'func f(s: []mut u8, b: u32, c: bool) { if c && b < s.len {} elif !c && b <= s.len {} else { return } s[b] = 1 }', false],
    ['after elifs, both strict', 'func f(s: []mut u8, b: u32, c: bool) { if c && b < s.len {} elif !c && b < s.len {} else { return } s[b] = 1 }', true],
    ['or, both strict', 'func f(s: []mut u8, b: u32, c: bool) { return when b >= s.len || (c && b > 3)  s[b] = 1 }', true],
    ['compared in a branch, used in an inner one', 'func f(s: []mut u8, b: u32, c: bool) { if c { b = b / 2  assert b < s.len  if b > 3 { b = 0 } else { s[b] = 1 } } }', true],
    ['compared in a branch, written in the inner one', 'func f(s: []mut u8, b: u32, c: bool) { if c { b = b / 2  assert b < s.len  if b > 3 { b = 0 } else { b += 1  s[b] = 1 } } }', false],
    ['return when, c writes after', 'func f(s: []mut u8, b: u32) -> u8 { func g() -> bool { b += 1  return true } return s[b] when b < s.len && g()  return 0 }', false],
    ['return when, v writes first', 'func f(s: []mut u8, b: u32) -> u8 { func g() -> u8 { b += 1  return 1 } return g() + s[b] when b < s.len  return 0 }', false],
    ['return when, v writes after', 'func f(s: []mut u8, b: u32) -> u8 { func g() -> u8 { b += 1  return 1 } return s[b] + g() when b < s.len  return 0 }', true],
    ['return when, range', 'func f(s: []u8, a: u32, b: u32) -> []u8 { return s[a..b] when a <= b && b <= s.len  return "" }', true],
    ['return when, type', 'func f(p: *[8]u8, b: u32) -> u8 { return p[b] when b < 8  return 0 }', true],
    ['defer in while', 'func k(x: u8) {}  func f(s: []mut u8, b: u32) { while b < s.len { defer k(s[b])  b += 1 } }', false],
    ['defer in while, no write', 'func k(x: u8) {}  func f(s: []mut u8, b: u32) { while b < s.len { do { defer k(s[b]) } break } }', true],
    ['defer in for', 'func k(x: u8) {}  func f(s: []mut u8) { for b in s.len { defer k(s[b]) } }', true],
    ['a deferred write', 'func f(s: []mut u8, b: u32) { func g() { b += 1 } while b < s.len { do { defer g() } s[b] = 1 } }', false],
    ['nested fn body', 'func f(s: []mut u8, b: u32) { while b < s.len { func g() -> u8 { return s[b] } let x = g() b += 1 } }', false],
    ['nested fn body in for', 'func f(s: []mut u8) { for b in s.len { func g() -> u8 { return s[b] } let x = g() } }', true],
    ['index by a sum', 'func f(s: []u8, b: u32) -> u8 { assert b + 1 < s.len return s[b + 1] + s[b] }', false],
    ['index by a sum ok', 'func f(s: []u8, b: u32) -> u8 { assert b + 1 < s.len return s[1 + b] }', true],
    ['constant', 'func f(s: []u8) -> u8 { assert s.len > 2 return s[2] }', true],
    ['constant past', 'func f(s: []u8) -> u8 { assert s.len > 2 return s[3] }', false],
    ['negative', 'func f(s: []u8, b: i32) -> u8 { assert b < s.len as i32 return s[b] }', false],
    ['u8 sums', 'func f(s: []u8, a: u8, b: u8) -> u8 { assert (a + b) as u32 < s.len return s[a as u32 + b as u32] }', false],
    ['a literal view', 'func f(s: []u8, b: u32) -> u32 { assert b < s.len return s.u32[b] }', false],
    ['address', 'func f(s: []mut u8, b: u32) -> *mut u8 { assert b < s.len return &s[b] }', true],
    ['the last of data', 'data names: [][]u8 = ["a", "b", "c"]  func f() -> []u8 => names[2]', true],
    ['past the last of data', 'data names: [][]u8 = ["a", "b", "c"]  func f() -> []u8 => names[3]', false],
    ['below the length of data', 'data names: [][]u8 = ["a", "b", "c"]  func f(i: u32) -> []u8 { assert i < 3  return names[i] }', true],
    ['at most the length of data', 'data names: [][]u8 = ["a", "b", "c"]  func f(i: u32) -> []u8 { assert i < 4  return names[i] }', false],
    ['a range that may be another', 'func f(s: []u8, t: []u8, a: u32, i: u32) -> u8 { assert i < a  return (s[..a] ?? t)[i] }', false],
    ['a range that is always there', 'func f(s: []u8, t: []u8, a: u32, i: u32) -> u8 { assert i < a && a <= s.len  return (s[..a] ?? t)[i] }', true],
    ['generic, no numbers', 'func f(comptime T: type, s: []T, b: u32) -> T { return s[b] }', false],
    ['generic, proven', 'func f(comptime T: type, s: []T, b: u32) -> T { assert b < s.len return s[b] }', true],
    ['generic, number', 'func f(comptime n: u32, s: []u8) -> u8 { assert n < s.len return s[n] }', true],
    ['generic, number used', 'func f(comptime n: u32, s: []u8) -> u8 { assert n < s.len return s[n] } func g(s: []u8) -> u8 => f(3, s)', true],
    ['generic, less than number', 'func f(comptime n: u32, s: []u8) -> u8 { assert n < s.len return s[n - 1] + s[2] } func g(s: []u8) -> u8 => f(3, s)', true],
    ['generic, some number only', 'func f(comptime n: u32, s: []u8, i: u32) -> u8 { assert i + n < s.len return s[i + 4] } func g(s: []u8) -> u8 => f(4, s, 1)', true],
    ['generic, not that number', 'func f(comptime n: u32, s: []u8, i: u32) -> u8 { assert i + n < s.len return s[i + 4] } func g(s: []u8) -> u8 => f(5, s, 1)', false],
    ['generic, number, not compared', 'func f(comptime n: u32, s: []u8) -> u8 { return s[n] }', false],
    ['generic while', 'func f(comptime n: u32, p: *mut [n]u8) { let i: u32 = 0  while i < n { p[i] = 1  i += 1 } } func g(p: *mut [4]u8) { f(p) }', true],
    ['generic array sum', 'func f(comptime n: u32, p: *[n]u8, i: u32) -> u8 { assert i + 1 < n return p[i + 1] } func g(p: *[4]u8) -> u8 => f(p, 1)', true],
    ['generic array sum, less', 'func f(comptime n: u32, p: *[4]u8, i: u32) -> u8 { assert i + 1 < n return p[i + 1] } func g(p: *[4]u8) -> u8 => f(4, p, 1)', true],
    ['generic array sum, more', 'func f(comptime n: u32, p: *[4]u8, i: u32) -> u8 { assert i + 1 < n return p[i + 1] } func g(p: *[4]u8) -> u8 => f(5, p, 1)', false],
    ['generic for', 'func f(comptime T: type, s: []mut T, v: T) { for k in s.len { s[k] = v } }', true],
    ['global', 'global n: u32 = 0  func f(s: []u8) -> u8 { assert n < s.len return s[n] }', false],
    ['struct el', 'type P = (x: u32, y: u32)  func f(s: []mut P) { for k in s.len { s[k].x = s[k].y } }', true],
    ['compound', 'func f(s: []mut u32) { for k in s.len { s[k] += 1 } }', true],
    ['2d', 'func f(s: []mut *mut [3]u32) { for k in s.len { for j in 3 { s[k][j] = 1 } } }', true],
    ['2d slices', 'func f(s: [][]mut u32) { for k in s.len { for j in s[k].len { s[k][j] = 1 } } }', false],
    ['a weaker one after it', 'func f(s: []u8, i: u32, j: u32) -> u8 { assert i + j < s.len  assert i + j <= s.len  return s[i + j] }', true],
    ['a weaker number after it', 'func f(p: *[4]u8, i: u32, j: u32) -> u8 { return 0 when i + j >= 4  return 0 when i + j >= 9  return p[i + j] }', true],
    ['view', 'func f(s: []u8, b: u32) -> u32 { assert b < s.u32.len return s.u32[b] }', true],
    ['view, view()', 'func f(s: []u8, b: u32) -> u32 { assert b < view(u32, s).len return s.u32[b] }', true],
    ['view, for', 'func f(s: []mut u8) { for k in s.u32.len { s.u32[k] = 1 } }', true],
    ['view, while', 'func f(s: []mut u8, b: u32) { while b < s.u32.len { s.u32[b] = 1  b += 1 } }', true],
    ['view, range', 'func f(s: []u8, n: u32) -> []u32 { assert n <= s.u32.len return s.u32[..n] }', true],
    ['view, wider', 'func f(s: []u32, b: u32) -> u8 { assert b < s.u8.len return s.u8[b] }', true],
    ['view, held', 'func f(s: []u8, b: u32) -> u32 { let v = s.u32 assert b < s.u32.len return v[b] }', true],
    ['view, in memory', 'func f(p: *(s: []u8), b: u32) -> u32 { assert b < p.s.u32.len return p.s.u32[b] }', true],
    ['view, its source', 'func f(s: []u8, b: u32) -> u32 { assert b < s.len return s.u32[b] }', false],
    ['view, another width', 'func f(s: []u8, b: u32) -> u32 { assert b < s.u16.len return s.u32[b] }', false],
    ['view, of a view', 'func f(s: []u8, b: u32) -> u8 { assert b < s.len return s.u16.u8[b] }', false],
    ['view, <=', 'func f(s: []u8, b: u32) -> u32 { assert b <= s.u32.len return s.u32[b] }', false],
    ['view, another', 'func f(s: []u8, t: []u8, b: u32) -> u32 { assert b < t.u32.len return s.u32[b] }', false],
    ['view, source written', 'func f(s: []u8, t: []u8, b: u32) -> u32 { assert b < s.u32.len s = t return s.u32[b] }', false],
    ['view, memory written', 'func f(p: *mut (s: []u8, n: u8), b: u32) -> u32 { assert b < p.s.u32.len p.n = 1 return p.s.u32[b] }', false],
    ['2d slices, held', 'func f(s: [][]mut u32) { for k in s.len { let r = s[k] for j in r.len { r[j] = 1 } } }', true],
  ]
  for (const [name, source, proven] of CASES) {
    test(`${name}: ${proven ? 'proven' : 'refused'}`, () => {
      const errors = errorsOf(source)
      if (proven) expect(errors).toEqual([])
      else expect(errors.join('\n')).toMatch(/needs its index checked|requires 'if let' or '\?\?'|it may be none|an index known to be in range/)
    })
  }
})

// A sum that cannot wrap is on the side of its values that its number moves
// it to (#763): x - K, where a comparison says that x is K or more, is below
// what x is at most, and x + K, where one says that x is at most the largest
// number less K, is above what is at most x.
describe('a number taken from a value that is at least it, or added to one that has room', () => {
  const H = 'type H = (n: u32)  func call() { }  def two = 2  data row = mut [0:u8; 16]  '
  const CASES: [string, string, boolean][] = [
    ['the last, >', 'func f(v: []u8) -> u8 { assert v.len > 0  return v[v.len - 1] }', true],
    ['the last, == 0 left', 'func f(v: []u8) -> u8 { if v.len == 0 { return 0 }  return v[v.len - 1] }', true],
    ['the last, !=', 'func f(v: []u8) -> u8 { if v.len != 0 { return v[v.len - 1] }  return 0 }', true],
    ['the last, 0 !=', 'func f(v: []u8) -> u8 { return 0 when !(0 != v.len)  return v[v.len - 1] }', true],
    ['the last, in a loop', 'func f(v: []u8) -> u32 { let t: u32 = 0  while v.len != 0 { t += v[v.len - 1]  v = v[..v.len - 1] }  return t }', true],
    ['one below one that is at most the length', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  return v[n - 1] }', true],
    ['two below', 'func f(v: []u8, n: u32) -> u8 { assert 2 <= n && n <= v.len  return v[n - 2] + v[n - 1] }', true],
    ['two below, in two steps', 'func f(v: []u8) -> u8 { assert v.len > 1  return v[v.len - 1 - 1] }', true],
    ['a def', `${H}func f(v: []u8) -> u8 { assert v.len >= two  return v[v.len - two] }`, true],
    ['a sizeof', 'func f(v: []u8) -> u8 { assert v.len >= sizeof(u32)  return v[v.len - sizeof(u32)] }', true],
    ['an array', `${H}func f(n: u32) -> u8 { assert n > 0 && n <= 16  return row[n - 1] }`, true],
    ['a sum of two', 'func f(v: []u8, n: u32, m: u32) -> u8 { assert n - m > 0 && n - m <= v.len  return v[n - m - 1] }', true],
    ['a variable given the difference', 'func f(v: []u8) -> u8 { let n = v.len  assert n > 0  let i = n - 1  return v[i] }', true],
    ['in memory', `${H}func f(v: []u8, h: *H) -> u8 { assert h.n > 0 && h.n <= v.len  return v[h.n - 1] }`, true],
    ['a range from one below', `${H}func f(from: u32, end: u32) -> []mut u8 { assert from >= 1 && from <= end && end <= row.len  return row[from - 1..end] }`, true],
    ['a range to one below', 'func f(v: []u8) -> []u8 { return v when v.len == 0  return v[..v.len - 1] }', true],
    ['a range of one', 'func f(v: []u8, n: u32) -> []u8 { assert n != 0 && n <= v.len  return v[n - 1..n] }', true],
    ['a u8 as a u32', 'func f(v: []u8, n: u8) -> u8 { assert n > 0 && n as u32 <= v.len  return v[n as u32 - 1] }', true],
    ['generic, no numbers', 'func f(comptime T: type, v: []T) -> T { assert v.len > 0  return v[v.len - 1] }', true],
    ['generic, a number', 'func f(comptime n: u32, v: []u8) -> u8 { assert v.len > 0  return v[v.len - 1] }', true],
    ['generic, the number taken', 'func f(comptime n: u32, v: []u8) -> u8 { assert v.len >= n  return v[v.len - n] }\nexport func g(v: []u8) -> u8 => f(3, v)', true],
    ['generic, the number taken, of 0', 'func f(comptime n: u32, v: []u8) -> u8 { assert v.len >= n  return v[v.len - n] }\nexport func g(v: []u8) -> u8 => f(0, v)', false],
    ['generic, more than the number', 'func f(comptime n: u32, v: []u8) -> u8 { assert v.len > n  return v[v.len - n - 2] }\nexport func g(v: []u8) -> u8 => f(3, v)', false],
    ['generic, more than the number, which wraps for the largest', 'func f(comptime n: u32, v: []u8) -> u8 { assert v.len > n  return v[v.len - n - 2] }', true],
    ['generic, the length of an array by its type', 'func f(comptime n: u32, p: *(len: u32#(n + 1), buf: *[n]u8)) -> u8 { assert p.len > 0  return p.buf[p.len - 1] }\nexport func g(p: *(len: u32#5, buf: *[4]u8)) -> u8 => f(4, p)', true],
    ['generic, the length of an array by its type, two below', 'func f(comptime n: u32, p: *(len: u32#(n + 1), buf: *[n]u8)) -> u8 { assert p.len > 0  return p.buf[p.len - 2] }', false],
    ['generic, a length past the array', 'func f(comptime n: u32, p: *(len: u32#(n + 2), buf: *[n]u8)) -> u8 { assert p.len > 0  return p.buf[p.len - 1] }', false],
    ['by its type', `${H}func f(n: u32#17) -> u8 { assert n > 0  return row[n - 1] }`, true],
    ['by its type, past the array', `${H}func f(n: u32#18) -> u8 { assert n > 0  return row[n - 1] }`, false],
    ['by the type of what it was compared with', `${H}func f(n: u32, m: u32#17) -> u8 { assert n > 0 && n <= m  return row[n - 1] }`, true],
    ['by the type of a field in memory', `${H}func f(p: *(len: u32#17)) -> u8 { assert p.len > 0  return row[p.len - 1] }`, true],
    ['by the type of a u8', 'func f(p: *[255]u8, n: u8) -> u8 { assert n > 0  return p[n as u32 - 1] }', true],
    ['by the type of a u8, past the array', 'func f(p: *[254]u8, n: u8) -> u8 { assert n > 0  return p[n as u32 - 1] }', false],
    ['by the type of a variable given the difference', `${H}func f(n: u32#17) -> u8 { assert n > 0  let i = n - 1  return row[i] }`, true],
    ['by the type of what a copy was given, the copy written since', `${H}func f(n: u32#17, m: u32) -> u8 { assert n > 0  let k: u32 = n  let i = k - 1  k = m  return row[i] }`, true],
    ['by a type, given before a write', `${H}func f(n: u32#17) -> u8 { assert n > 0  let i = n - 1  n = 0  return row[i] }`, true],
    ['by a type, written since', `${H}func f(n: u32#17) -> u8 { assert n > 0  n = 0  let i = n - 1  return row[i] }`, false],
    ['by a type, the difference written since', `${H}func f(n: u32#17, m: u32) -> u8 { assert n > 0  let i = n - 1  i = m  return row[i] }`, false],
    ['by a type, in memory, after a call', `${H}func f(p: *(len: u32#17)) -> u8 { assert p.len > 0  call()  return row[p.len - 1] }`, false],
    ['by a type, in memory, given before a call', `${H}func f(p: *(len: u32#17)) -> u8 { assert p.len > 0  let i = p.len - 1  call()  return row[i] }`, true],
    ['added, with room by its type', `${H}func f(at: u32#13) -> []mut u8 => row[at..at + 4]`, true],
    ['added, past the array by its type', `${H}func f(at: u32#14) -> []mut u8 => row[at..at + 4]`, false],
    ['added, a u8 that wraps at its width', `${H}func f(at: u8) -> []mut u8 { assert at <= 12  return row[at..at + 4] }`, false],
    ['generic, nothing compared', 'func f(comptime n: u32, v: []u8) -> u8 { return v[v.len - n] }', false],
    ['generic, not the number', 'func f(comptime n: u32, v: []u8) -> u8 { assert v.len != n  return v[v.len - 1] }\nexport func g(v: []u8) -> u8 => f(1, v)', false],
    ['generic, not the number, of 0', 'func f(comptime n: u32, v: []u8) -> u8 { assert v.len != n  return v[v.len - 1] }\nexport func g(v: []u8) -> u8 => f(0, v)', true],
    ['more than is known', 'func f(v: []u8) -> u8 { assert v.len > 0  return v[v.len - 2] }', false],
    ['nothing taken', 'func f(v: []u8) -> u8 { assert v.len > 0  return v[v.len - 0] }', false],
    ['nothing known', 'func f(v: []u8) -> u8 { return v[v.len - 1] }', false],
    ['not known to be at least 1', 'func f(v: []u8, n: u32) -> u8 { assert n <= v.len  return v[n - 1] }', false],
    ['not known to be at most the length', 'func f(v: []u8, n: u32) -> u8 { assert n > 0  return v[n - 1] }', false],
    ['!= another number', 'func f(v: []u8, n: u32) -> u8 { assert n != 1 && n <= v.len  return v[n - 1] }', false],
    ['written since', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  n = v.len + 1  return v[n - 1] }', false],
    ['the slice written since', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  v = v[..0]  return v[n - 1] }', false],
    ['in memory, after a call', `${H}func f(v: []u8, h: *H) -> u8 { assert h.n > 0 && h.n <= v.len  call()  return v[h.n - 1] }`, false],
    ['stepped by a loop', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  while n > 0 { n -= 1 }  return v[n - 1] }', false],
    ['a loop that counts down', 'func f(v: []u8) -> u32 { let t: u32 = 0  let n = v.len  while n != 0 { let i = n - 1  t += v[i]  n = i }  return t }', false],
    ['signed', 'func f(v: []u8, n: i32) -> u8 { assert n > 0 && n as u32 <= v.len  return v[n - 1] }', false],
    ['signed, != 0', 'func f(v: []u8, n: i32) -> u8 { assert n != 0 && n as u32 <= v.len  return v[n as u32 - 1] }', false],
    ['a u8, which wraps at its width', 'func f(v: []u8, n: u8) -> u8 { assert n > 0 && n <= v.len  return v[n - 1] }', false],
    ['a u16', 'func f(v: []u8, n: u16) -> u8 { assert n > 0 && n <= v.len  return v[n - 1] }', false],
    ['a u64', 'func f(v: []u8, n: u64) -> u8 { assert n > 0 && n <= v.len as u64  return v[(n - 1) to u32] }', false],
    ['taken from a number', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  return v[1 - n] }', false],
    ['of twice the value', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  return v[n * 2 - 1] }', false],
    ['one above', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n < v.len  return v[n + 1] }', false],
    ['one below one that is one below', 'func f(v: []u8, n: u32) -> u8 { assert n > 0 && n - 1 < v.len  return v[n - 2] }', false],
    ['the difference of two that were compared', 'func f(v: []u8, a: u32, b: u32) -> []u8 { assert a <= b && b <= v.len  return v[..b - a] }', false],
    ['a count less its index', 'func f(v: []u8, n: u32) -> u32 { assert n <= v.len  let t: u32 = 0  for i in n { t += v[n - 1 - i] }  return t }', false],
    ['added, with room', 'func f(s: []u8, at: u32) -> []u8 { assert at <= 1000 && at + 4 <= s.len  return s[at..at + 4] }', true],
    ['added, to an array', `${H}func f(a: u32) -> []mut u8 { assert a <= 12  return row[a..a + 4] }`, true],
    ['added, to one below', 'func f(s: []u8, at: u32) -> []u8 { assert at >= 1 && at <= 1000 && at + 4 <= s.len  return s[at - 1..at + 4] }', true],
    ['added, generic', 'func f(comptime n: u32, s: []u8, at: u32) -> []u8 { assert at <= 1000 && at + n <= s.len  return s[at..at + n] }\nexport func g(s: []u8) -> []u8 => f(4, s, 1)', true],
    ['added, may wrap', 'func f(s: []u8, at: u32) -> []u8 { assert at + 4 <= s.len  return s[at..at + 4] }', false],
    ['added, one too many for the room', 'func f(s: []u8, at: u32) -> []u8 { assert at <= 4294967292 && at + 4 <= s.len  return s[at..at + 4] }', false],
    ['added, just room', 'func f(s: []u8, at: u32) -> []u8 { assert at <= 4294967291 && at + 4 <= s.len  return s[at..at + 4] }', true],
    ['added, past the array', `${H}func f(a: u32) -> []mut u8 { assert a <= 13  return row[a..a + 4] }`, false],
    ['added, written since', 'func f(s: []u8, at: u32) -> []u8 { assert at <= 1000 && at + 4 <= s.len  at = 4294967295  return s[at..at + 4] }', false],
    ['added, the sum compared is not the index', 'func f(s: []u8, i: u32) -> u8 { assert i < 100 && i + 1 < s.len  return s[i] }', false],
  ]
  for (const [name, source, proven] of CASES) {
    test(`${name}: ${proven ? 'proven' : 'refused'}`, () => {
      const errors = errorsOf(source)
      if (proven) expect(errors).toEqual([])
      else expect(errors.join('\n')).toMatch(/requires 'if let' or '\?\?'|may exceed|it may be none|cannot use .len on \?/)
    })
  }

  test('each is the load it is by hand, with no check', async () => {
    const PAIRS = [
      ['(v: []u8) -> u8 { assert v.len > 0  return v[v.len - 1] }', '(v: []u8) -> u8 { assert v.len > 0  return v.ptr[v.len - 1] }'],
      ['(v: []u8) -> u8 { if v.len == 0 { return 0 }  return v[v.len - 1] }', '(v: []u8) -> u8 { if v.len == 0 { return 0 }  return v.ptr[v.len - 1] }'],
      ['(v: []u32, n: u32) -> u32 { assert n > 0 && n <= v.len  return v[n - 1] }', '(v: []u32, n: u32) -> u32 { assert n > 0 && n <= v.len  return v.ptr[n - 1] }'],
      ['(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  return v[n - 1] ?? 9 }', '(v: []u8, n: u32) -> u8 { assert n > 0 && n <= v.len  return v.ptr[n - 1] }'],
    ]
    for (const [proven, byHand] of PAIRS) {
      const [a, b] = await Promise.all([proven, byHand].map((f) => wasmOfSource(`export memory\nexport func f${f}`)))
      expect(a).toEqual(b)
    }
    const wat = watOfSource('export memory\nfunc last(v: []u8) -> u8 { assert v.len > 0  return v[v.len - 1] }\nexport func f(v: []u8) -> u8 => last(v)')
    expect(wat).toContain('(i32.load8_u (i32.add (local.get $v_ptr) (i32.sub (local.get $v_len) (i32.const 1))))')
    expect(wat.split('(func $last ')[1].split('(func ')[0].match(/unreachable/g)?.length).toBe(1)
  })

  test('and reads what it says, at each edge', async () => {
    const result = await runTestsOfSource(`export memory
data row = mut [1:u8, 2, 3, 4, 5, 6, 7, 8]
func last(v: []u8) -> u8 { return 0 when v.len == 0  return v[v.len - 1] }
func before(v: []u8, n: u32) -> u8 { return 0 when n == 0 || n > v.len  return v[n - 1] }
func all_but_last(v: []u8) -> []u8 { return v when v.len == 0  return v[..v.len - 1] }
func four(v: []u8, at: u32) -> []u8 { return "" when at > 4 || at + 4 > v.len  return v[at..at + 4] }
func total(v: []u8) -> u32 { let t: u32 = 0  while v.len != 0 { t += v[v.len - 1]  v = v[..v.len - 1] }  return t }

test "edges" {
  assert last(row) == 8 && last(row[..1]) == 1 && last(row[..0]) == 0
  assert before(row, 1) == 1 && before(row, 8) == 8 && before(row, 9) == 0 && before(row, 0) == 0
  assert all_but_last(row).len == 7 && all_but_last(row[..1]).len == 0 && all_but_last(row[..0]).len == 0
  assert four(row, 4).len == 4 && (four(row, 4)[0] ?? 0) == 5 && four(row, 5).len == 0 && four(row[..7], 4).len == 0
  assert total(row) == 36 && total(row[..0]) == 0
}
`)
    expect(result.failed).toEqual([])
    expect(result.ran).toEqual(['edges'])
  })
})

// A view of a range whose length is a number has a length that is a number:
// that many bytes over the width of its element, rounded down (#752)
describe('a view of a known length has a known length', () => {
  const CASES: [string, string, boolean][] = [
    ['the issue', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  return v.u32[1] }', true],
    ['past it', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  return v.u32[2] }', false],
    ['rounded down', 'func f(a: *mut [7]u8) -> u32 { let v = a[..]  return v.u32[1] }', false],
    ['rounded down, first', 'func f(a: *mut [7]u8) -> u32 { let v = a[..]  return v.u32[0] }', true],
    ['a range of it', 'func f(a: *mut [8]u8) -> u32 { let v = a[2..6]  return v.u16[1] }', true],
    ['a range of it, past', 'func f(a: *mut [8]u8) -> u32 { let v = a[2..6]  return v.u16[2] }', false],
    ['data', 'data text = "abcdefgh"\nfunc f() -> u32 { return text.u32[1] }', true],
    ['data, past', 'data text = "abcdefgh"\nfunc f() -> u32 { return text.u32[2] }', false],
    ['a view of a view', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  return v.u16.u32[1] }', true],
    ['a view of a view, past', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  return v.u16.u32[2] }', false],
    ['narrowing views', 'func f(a: *mut [8]u32) -> u32 { let v = a[..]  return v.u8[31] as u32 }', true],
    ['narrowing views, past', 'func f(a: *mut [8]u32) -> u32 { let v = a[..]  return v.u8[32] as u32 }', false],
    ['written since', 'func f(a: *mut [8]u8, s: []mut u8) -> u32 { let v = a[..]  v = s  return v.u32[1] }', false],
    ['a run-time index', 'func f(a: *mut [8]u8, i: u32) -> u32 { let v = a[..]  return v.u32[i % 2] }', true],
    ['a run-time index, past', 'func f(a: *mut [8]u8, i: u32) -> u32 { let v = a[..]  return v.u32[i % 3] }', false],
    ['a range of the view', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  let w = v.u16[1..4]  return w.len }', true],
    ['a range of the view, past', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  let w = v.u16[1..5]  return w.len }', false],
    ['a loop over it', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  let t: u32 = 0  for k in 2 { t += v.u32[k] }  return t }', true],
    ['a loop over it, past', 'func f(a: *mut [8]u8) -> u32 { let v = a[..]  let t: u32 = 0  for k in 3 { t += v.u32[k] }  return t }', false],
    ['a generic', 'func f(comptime n: u32, a: *mut [n]u8) -> u32 { let v = a[..]  return v.u32[1] }\nexport func g(a: *mut [8]u8) -> u32 => f(8, a)', true],
    ['a generic, of an index some number proves', 'func f(comptime n: u32, a: *mut [n]u8) -> u32 { let v = a[..]  return v.u32[5] }\nexport func g(a: *mut [24]u8) -> u32 => f(24, a)', true],
    ['a generic, declared alone', 'func f(comptime n: u32, a: *mut [n]u8) -> u32 { let v = a[..]  return v.u32[5] }', true],
    ['a generic, too short', 'func f(comptime n: u32, a: *mut [n]u8) -> u32 { let v = a[..]  return v.u32[1] }\nexport func g(a: *mut [7]u8) -> u32 => f(7, a)', false],
  ]
  for (const [name, source, proven] of CASES) {
    test(`${name}: ${proven ? 'proven' : 'refused'}`, () => {
      const errors = errorsOf(source)
      if (proven) expect(errors).toEqual([])
      else expect(errors.length).toBeGreaterThan(0)
    })
  }
})

// A write in a branch that always leaves has run only for what is in it, and
// where the branch goes (#747)
describe('a branch that always leaves ends nothing after it', () => {
  const CASES: [string, string, boolean][] = [
    ['continue, the issue', 'while i < s.len {  if s[i] == 0 { i += 1  continue }  s[i] = 1  i += 1  }', true],
    ['return', 'assert x < 12  if c { x += 100  return }  b[x] = 1', true],
    ['trap', 'assert x < 12  if c { x += 100  unreachable }  b[x] = 1', true],
    ['else leaves', 'assert x < 12  if c { i = 0 } else { x = 99  return }  b[x] = 1', true],
    ['elif leaves', 'assert x < 12  if c { i = 0 } elif i > 3 { x = 99  return }  b[x] = 1', true],
    ['break, in the loop', 'assert x < 12  loop {  if c { x = 99  break }  b[x] = 1  }', true],
    ['return in a loop', 'assert x < 12  for k in 3 {  b[x] = 1  if c { x = 99  return }  b[x] = 1  }  b[x] = 1', true],
    ['do break, before its end', 'assert x < 12  do {  if c { x = 99  break }  b[x] = 1  }', true],
    ['nested leave', 'assert x < 12  if c { if i > 3 { x = 99  return }  b[x] = 2 }  b[x] = 1', true],
    ['both leave', 'assert x < 12  loop {  if c { if i == 1 { x = 99  break } else { x = 98  return } }  b[x] = 1  }', true],
    ['s written', 'while i < s.len {  if c { s = s[..i]  continue }  s[i] = 1  i += 1  }', true],
    ['range', 'assert i <= s.len  if c { i = 99  return }  let r: []mut u8 = s[..i]', true],
    ['in the branch, before', 'assert x < 12  if c { b[x] = 1  x = 99  return }', true],
    ['after a while', 'while i > s.len {  if c { i /= 3  continue }  i /= 2  }  let r: []mut u8 = s[..i]', true],
    ['labelled continue', 'loop outer {  assert x < 12  for k in 3 { if c { x = 99  continue outer } }  b[x] = 1  }', true],
    ['continue, next pass', 'assert x < 12  loop {  b[x] = 1  if c { x = 99  continue }  break  }', false],
    ['continue, after the if too', 'assert x < 12  loop {  if c { x = 99  continue }  b[x] = 1  break  }', false],
    ['break, after the loop', 'assert x < 12  loop {  if c { x = 99  break }  break when i > 3  }  b[x] = 1', false],
    ['do break, after it', 'assert x < 12  do {  if c { x = 99  break }  b[x] = 1  }  b[x] = 1', false],
    ['may not leave', 'assert x < 12  if c { x = 99  return when i > 3 }  b[x] = 1', false],
    ['in the branch, after', 'assert x < 12  if c { x = 99  b[x] = 1  return }', false],
    ['break in a do in a loop', 'assert x < 12  for k in 3 {  do { if c { x = 99  break }  b[x] = 1 }  }', false],
    ['labelled break, after', 'assert x < 12  do out {  for k in 3 { if c { x = 99  break out }  b[x] = 1 }  }  b[x] = 1', false],
    ['one of two goes on', 'assert x < 12  loop {  if c { x = 99  if i > 3 { return }  continue }  b[x] = 1  }', false],
    ['the else goes on', 'assert x < 12  if c { return } else { x = 99 }  b[x] = 1', false],
    ['a called function returns', 'assert x < 12  func g() { if c { x = 99  return }  i = 1 }  g()  b[x] = 1', false],
    ['a do in a loop, compared in it', 'for k in 3 {  assert x < 12  do { if c { x = 99  break } }  b[x] = 1  }', false],
    ['a do in the branch is left', 'assert x < 12  if c { do { x = 99  break } }  b[x] = 1', false],
    ['a named do in the branch is left, and the branch after it', 'assert x < 12  if c { do out { if i > 3 { x = 99  break out }  return }  return }  b[x] = 1', true],
    ['a named do in the branch is left, and used after it', 'assert x < 12  if c { do out { if i > 3 { x = 99  break out }  return }  b[x] = 1  return }', false],
    ['continue, in the condition', 'assert x < 12  while b[x] == 0 { if c { x = 99  continue }  i += 1 }', false],
    ['a loop in the branch goes on', 'assert x < 12  if c { loop { if i > 3 { x = 99  continue }  b[x] = 1  return } }', false],
    ['a value of a branch', 'assert x < 12  let w = if c { x = 99  return } else { 1 }  b[x] = 1', true],
    ['two traps, one after a use', 'assert x < 12 && i < 12  if c { i = 99  unreachable }  b[i] = 1  if c { x = 99  unreachable }  b[x] = 1', true],
    ['every variant leaves, after a use', 'assert x < 12 && i < 12  if c { i = 99  return }  b[i] = 1  if c { x = 99  if let Round(r) = v { return } elif let Square(w) = v { return } }  b[x] = 1', true],
    ['a branch in it goes on, after the write', 'assert x < 12  loop { b[x] = 1  if c { x = 99  if i > 3 { continue }  return } }', false],
    ['a branch in it breaks, after the write', 'assert x < 12  loop { if c { x = 99  if i > 3 { break }  return } }  b[x] = 1', false],
    ['in a branch of the branch, after', 'assert x < 12  if c { if i > 3 { x = 99  b[x] = 1  return }  return }', false],
    ['continue out of a do, used after the do', 'loop { assert x < 12  do { if c { x = 99  continue } }  b[x] = 1 }', true],
    ['a loop in the branch goes on, before the write', 'assert x < 12  if c { for k in 3 { continue when i > 3 }  b[x] = 1  x = 99  return }', true],
    ['a loop in the branch goes on in a branch, before', 'assert x < 12  if c { for k in 3 { if i > 3 { continue } }  b[x] = 1  x = 99  return }', true],
    ['a variant is left out', 'assert x < 12 && i < 12  if c { i = 99  return }  b[i] = 1  if c { x = 99  if let Round(r) = v { return } }  b[x] = 1', false],
    ['a called function returns, in a block', 'assert x < 12  do { func g() { if c { x = 99  return }  i = 1 }  g() }  b[x] = 1', false],
    ['nested function', 'assert x < 12  func g() { b[x] = 1 }  if c { x = 99  g()  return }', false],
    ['defer', 'assert x < 12  func w() { x = 99 }  loop {  if c { defer w()  break }  break  }  b[x] = 1', false],
    ['deferred use', 'assert x < 12  func g(v: u8) { i += v as u32 }  defer g(b[x])  if c { x = 99  return }', false],
    ['labelled continue, outer fact', 'assert x < 12  loop outer {  for k in 3 { if c { x = 99  continue outer } }  b[x] = 1  }', false],
    ['inner break of inner loop', 'assert x < 12  for k in 3 {  for j in 3 { if c { x = 99  break } }  b[x] = 1  }', false],
  ]
  for (const [name, body, proven] of CASES) {
    test(`${name}: ${proven ? 'proven' : 'refused'}`, () => {
      const errors = errorsOf(`enum Shape { Round(r: u32), Square(w: u32) }  func f(s: []mut u8, b: *mut [12]u8, x: u32, i: u32, c: bool, v: Shape) { ${body} }`)
      if (proven) expect(errors).toEqual([])
      else expect(errors.join('\n')).toMatch(/requires 'if let' or '\?\?'|an index known to be in range/)
    })
  }
  // Whether a branch leaves is what checking it found: a local named
  // unreachable is no trap, wherever it is declared
  const UNREACHABLE: [string, string, boolean][] = [
    ['a local in the branch, before the write', 'if c { let unreachable: u32 = 1  b += 100  unreachable }', false],
    ['a local in the branch, after the write', 'if c { b += 100  let unreachable: u32 = 1  unreachable }', false],
    ['a local in a block in the branch', 'if c { b += 100  do { let unreachable: u32 = 1  unreachable } }', false],
    ['a local in the branch, in a loop', 'for k in 3 { t += s[b]  if c { let unreachable: u32 = 1  b += 100  unreachable } }', false],
    ['a parameter', 'if c { b += 100  unreachable }', false],
    ['an earlier local', 'let unreachable: u32 = 1  if c { b += 100  unreachable }', false],
    ['a loop variable', 'for unreachable in 2 { if c { b += 100  unreachable } }', false],
    ['an if let', 'if let unreachable = s[0] { if c { b += 100  unreachable } }', false],
    ['the trap', 'if c { b += 100  unreachable }', true],
    ['the trap, in a block', 'if c { b += 100  do { unreachable } }', true],
  ]
  for (const [name, body, proven] of UNREACHABLE) {
    test(`unreachable, ${name}: ${proven ? 'proven' : 'refused'}`, () => {
      const given = name === 'a parameter' ? ', unreachable: u32' : ''
      const errors = errorsOf(`func f(s: []u8, b: u32, c: bool${given}) -> u32 {  assert b < s.len  let t: u32 = 0  ${body}  return t + s[b] as u32  }`)
      if (proven) expect(errors).toEqual([])
      else expect(errors.join('\n')).toMatch(/requires 'if let' or '\?\?'/)
    })
  }
  test('a write that a break carries on is said to be where it is', () => {
    const source = 'func f(s: []u8, i: u32) -> []u8 {\n  assert i <= s.len\n  loop {\n    if s.len == 3 {\n      i = 9\n      break\n    }\n    break\n  }\n  return s[..i]\n}'
    expect(errorsOf(source).join('\n')).toContain("'i' is assigned on line 5")
  })
})

// A write at a constant index is of that element, also where the constant is
// a comptime parameter's (#751)
describe('a write at a constant index ends what was said of that element', () => {
  const lens = (write: string) => `let lens = [i, j, 9]  assert lens[0] < s.len  ${write}  return s[lens[0]] as u32 }`
  const CASES: [write: string, right: number[]][] = [['lens[N] = 9', [1, 2]], ['lens[N + 1] = 9', [0, 1]], ['lens[2 - N] = 9', [0, 1]], ['for k in 2 { lens[N] = k }', [1, 2]], ['func g() { lens[N] = 9 }  g()', [1, 2]]]
  for (const [write, right] of CASES) {
    for (const n of [0, 1, 2]) {
      if (write.includes('N + 1') && n === 2) continue
      test(`${write}, N = ${n}`, () => {
        const given = 's: []u8, i: u32, j: u32'
        const sources = [
          `func f(${given}) -> u32 { ${lens(write.replaceAll('N', `(${n}:u32)`))}`,
          `def n = ${n}:u32  func f(${given}) -> u32 { ${lens(write.replaceAll('N', 'n'))}`,
          `func f(comptime n: u32, ${given}) -> u32 { ${lens(write.replaceAll('N', 'n'))}  export func run(${given}) -> u32 => f(${n}, s, i, j)`,
        ]
        expect(sources.map((source) => errorsOf(source).length === 0)).toEqual(sources.map(() => right.includes(n)))
      })
    }
  }
})

describe('an index that was compared, and is written since, says so', () => {
  const said = (source: string) => errorsOf(source).join('\n')
  test('by the body, before it', () => {
    expect(said('func f(s: []mut u8, b: u32) {\nwhile b < s.len {\nb += 1\ns[b] = 1\n}\n}')).toContain("'b' and 's.len' were compared, but 'b' is assigned on line 3: compare them again before this index")
  })
  test('by a loop around it', () => {
    expect(said('func f(s: []mut u8) {\nfor k in s.len {\ns[k] = 1\ns = s[..1] ?? s\n}\n}')).toContain("'k' and 's.len' were compared, but the loop on line 2 assigns 's.len': compare them again before this index")
  })
  test('in memory, by a write', () => {
    expect(said('func f(p: *(at: u32), s: []mut u8) -> u8 {\nassert p.at < s.len\ns[0] = 1\nreturn s[p.at]\n}')).toContain("were compared, but what is on line 3 may write what is in memory")
  })
  test('and nothing where <= is all that was said', () => {
    expect(said('func f(s: []u8, b: u32) -> u8 {\nassert b <= s.len\nb += 1\nreturn s[b]\n}')).not.toContain('were compared')
  })
})

describe('a proven index is the load or store it is by hand', () => {
  const PAIRS: [string, string, string][] = [
    ['for, a store', '(s: []mut u32) { for k in s.len { s[k] = 1 } }', '(s: []mut u32) { for k in s.len { s.ptr[k] = 1 } }'],
    ['while', '(s: []mut u8, b: u32) { while b < s.len { s[b] = 1  b += 2 } }', '(s: []mut u8, b: u32) { while b < s.len { s.ptr[b] = 1  b += 2 } }'],
    ['return when', '(s: []u8, b: u32) -> u8 { return s[b] when b < s.len  return 0 }', '(s: []u8, b: u32) -> u8 { return s.ptr[b] when b < s.len  return 0 }'],
    ['assert', '(s: []u8, b: u32) -> u8 { assert b < s.len  return s[b] }', '(s: []u8, b: u32) -> u8 { assert b < s.len  return s.ptr[b] }'],
    ['an address', '(s: []u32, b: u32) -> *u32 { assert b < s.len  return &s[b] }', '(s: []u32, b: u32) -> *u32 { assert b < s.len  return &s.ptr[b] }'],
    ['with a ??', '(s: []u8, b: u32) -> u8 { assert b < s.len  return s[b] ?? 9 }', '(s: []u8, b: u32) -> u8 { assert b < s.len  return s.ptr[b] }'],
    ['after a while', '(s: []u8, b: u32) -> u8 { while b >= s.len { b /= 2 }  return s[b] }', '(s: []u8, b: u32) -> u8 { while b >= s.len { b /= 2 }  return s.ptr[b] }'],
  ]
  for (const [name, proven, byHand] of PAIRS) {
    test(name, async () => {
      const [a, b] = await Promise.all([proven, byHand].map((f) => wasmOfSource(`export memory\nexport func f${f}`)))
      expect(a).toEqual(b)
    })
  }
})

// The count is limited by the loop's own condition (#615)
test('a fill in a while tests no count that the condition limits', () => {
  const fill = (loop: string) => watOfSource(`export memory\ndata d: [*]mut u32 = mut [0:u32; 8]\nexport func f(k: u32) { ${loop} }`)
  expect(fill('while k < 8 { d[..k] = 0  k += 1 }')).not.toContain('unreachable')
  expect(fill('while k < 8 { k += 1  d[..k] = 0 }')).toContain('unreachable')
})

// An index is read before what is stored, proven or not
test('a store at a proven index writes where the index was', async () => {
  const result = await runTestsOfSource(`export memory
type P = (x: u32, y: u64)
enum E { A, B(u32) }
data buf = mut [1:u32, 2, 3, 4]
data ps = mut [P(1, 2), P(3, 4), P(5, 6)]
data names: [][]u8 = ["ab", "cde"]
data opt = mut [none:?*u32, none]

func order(s: []mut u32, i: u32) -> u32 {
  func bump() -> u32 { i += 100  return 9 }
  assert i < s.len
  s[i] = bump()
  return i
}
func order2(s: []mut P, i: u32) -> u32 {
  func bump() -> P { i += 100  return P(7, 8) }
  assert i < s.len
  s[i] = bump()
  return i
}
func order3(s: []mut u32, i: u32) -> u32 {
  func bump() -> u32 { i += 100  return 9 }
  assert i < s.len
  s[i] += bump()
  return i
}
func order4(s: []mut u32, i: u32) -> u32 {
  func bump() -> []mut u32 { s = s[..0]  return s }
  assert i < s.len
  s[i] = bump().len + 5
  return s.len
}
func pick(s: []mut u32) -> []mut u32 { buf[0] += 1  return s }
func name(v: [][]u8, i: u32) -> []u8 { assert i < v.len  return v[i] }
func opts(s: []?*u32, i: u32) -> u32 { assert i < s.len  if let p = s[i] { return p.* } return if s[i] == none { 1 } else { 0 } }
func swap(s: []mut u32, a: u32, b: u32) { assert a < s.len && b < s.len  let t = s[a]  s[a] = s[b]  s[b] = t }
func rev(s: []mut u32) { let i: u32 = 0  let j = s.len  while i < j { j -= 1  if i < s.len && j < s.len { swap(s, i, j) } i += 1 } }

test "stores" {
  assert order(buf, 1) == 101 && buf[1] == 9
  assert order2(ps, 1) == 101 && ps[1].x == 7 && ps[1].y == 8
  assert order3(buf, 2) == 102 && buf[2] == 12
  assert order4(buf, 3) == 0 && buf[3] == 5
  assert name(names, 1).len == 3
  assert opts(opt, 1) == 1
  opt[1] = &buf[3]
  assert opts(opt, 1) == 5
  buf[..] = [1, 2, 3, 4]
  rev(buf)
  assert buf[0] == 4 && buf[3] == 1 && buf[1] == 3
}
`)
  expect(result.failed).toEqual([])
  expect(result.ran).toEqual(['stores'])
})

// Nothing need stand between two statements, nor between a condition and its
// block: what ends where the next thing starts has still run before it (#737)
describe('what touches runs in the order it is written', () => {
  // What it is, the body of a function of a slice of 1 byte, `a`, with ~ where
  // a space may be left out, and what it gives
  const CASES: [string, string, number][] = [
    ['let, while', 'let i = (0:u32)~while i < 2 { assert s.len > 0  let v = (s[i] ?? 99) as u32  return v when i > 0  i += 1 } return 0', 99],
    ['let, while, a range', 'let i = (1:u32)~while i < 6 { assert s.len >= 1  let v = (s[..i] ?? "").len  return v when i > 1  i += 4 } return 1', 0],
    ['let, loop', 'let i = (0:u32)~loop { assert s.len > 0  let v = (s[i] ?? 99) as u32  return v when i > 0  i += 1 } return 0', 99],
    ['let, for', 'let i = (0:u32)~for k in 2 { assert s.len > 0  let v = (s[i] ?? 99) as u32  return v when i > 0  i += 1 } return 0', 99],
    ['=, loop', 'let i: u32 = 7  i = (0)~loop { assert s.len > 0  let v = (s[i] ?? 99) as u32  return v when i > 0  i += 1 } return 0', 99],
    ['(_, _) =, loop', 'let i: u32 = 7  let k = i + (0)\n(i, k) = (0, 1)~loop { assert s.len > 0  let v = (s[i] ?? 99) as u32  return v when i > 0  i += 1 } return 0', 99],
    ['let of a length, loop', 'let n = (s.len)~loop { let v = (s[..n] ?? "").len  return v + n when n > 1  n += 1 } return 0', 2],
    ['=, return when', 'let i: u32 = 3  func g() -> bool { i = 5  return true }  assert s.len > 0  i = (0)~return (s[i] ?? 99) as u32 when g()  return 0', 99],
    ['=, func that writes', 'let i: u32 = 3  assert s.len > 0  i = (0)~func h() { i = 5 } h()  return (s[i] ?? 99) as u32', 99],
    ['=, func that reads', 'let i: u32 = 3  assert s.len > 0  i = (0)~func g() -> u32 { return (s[i] ?? 99) as u32 } i = 5  return g()', 99],
    ['assert, =', 'let i: u32 = 0  assert (i < s.len)~i = (5)~return (s[i] ?? 99) as u32', 99],
    ['assert, loop', 'let i: u32 = 0  assert (i < s.len)~loop { let v = (s[i] ?? 99) as u32  return v when i > 0  i += 5 } return 0', 99],
    ['assert, a repeat', 'let i: u32 = 0  func g() -> u32 { i += 5  return i }  assert (i < s.len)~let a = [g(); 2]  return (s[i] ?? 99) as u32', 99],
    ['assert, return when', 'let i: u32 = 0  func g() -> bool { i = 5  return true }  assert (i < s.len)~return (s[i] ?? 99) as u32 when g()  return 0', 99],
    ['if, +=', 'let i: u32 = 0  if (i >= s.len)~{ return 0 }~i += (5)~return (s[i] ?? 99) as u32', 99],
    ['a condition that writes, its block', 'let i: u32 = 0  func g() -> bool { i = 5  return true }  if i < s.len && g()~{~return (s[i] ?? 99) as u32~}~return 0', 99],
    ['a condition that writes, else', 'let i: u32 = 0  func g() -> bool { i = 5  return false }  if i >= s.len || g()~{~return 0~}~else~{~return (s[i] ?? 99) as u32~}', 99],
    ['a condition that writes, elif', 'let i: u32 = 0  func g() -> bool { i = 5  return false }  if i >= s.len || g()~{~return 0~}~elif (i < 9)~{~return (s[i] ?? 99) as u32~}~return 0', 99],
    ['a while whose condition writes', 'let i: u32 = 0  func g() -> bool { i += 5  return true }  while i < s.len && g()~{~return (s[i] ?? 99) as u32~}~return 0', 99],
    ['after a while, loop', 'let i: u32 = 0  while (i >= s.len)~{ i = 0 }~loop { let v = (s[i] ?? 99) as u32  return v when i > 0  i += 5 } return 0', 99],
    ['in a for, =', 'for k in s.len~{~s = (s[..0])~loop { return (s[k] ?? 99) as u32 } } return 0', 99],
    ['in range', 'let i = (0:u32)~while (i < s.len)~{~let v = (s[i]) as u32  i += (1)~return v when v > 96~}~return 0', 97],
  ]
  for (const [what, body, gives] of CASES) {
    test(what, async () => {
      for (const between of ['', ' ', '\n']) {
        const source = `data m = "abcdef"\nfunc of(s: []u8) -> u32 { ${body.replaceAll('~', between)} }\nexport func f() -> u32 => of(m[..1])`
        expect(errorsOf(source)).toEqual([])
        const { instance } = (await WebAssembly.instantiate(await wasmOfSource(source) as BufferSource, {})) as unknown as WebAssembly.WebAssemblyInstantiatedSource
        expect([between, (instance.exports.f as () => number)()]).toEqual([between, gives])
      }
    })
  }
})
