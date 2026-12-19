// What the check of a generic's body says where it is declared, where numbers
// are among its comptime parameters (reference 8.7): what is wrong for every
// number, and nothing that some number makes right (#431, #646). The rest is
// each instance's to say. The cases users are meant to read are in
// spec/generics.md.

import { describe, expect, test } from 'bun:test'
import type * as AST from './ast'
import { typecheck } from './checker'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { parse } from './parser'
import { granted } from './types'

function errorsOf(source: string): string[] {
  const parsed = parse(source)
  expect(parsed.errors.map((e) => `${e.message}\n${source}`)).toEqual([])
  return typecheck(parsed.module as AST.Module, { source }).errors.map((e) => e.message)
}

// Every case holds with the sample numbers and without: they are asked only to
// hide an error a missing question would make (checkGenericBody), so without
// them each question has to be there (types.ts, `granted.alone`).
function withoutSamples<T>(check: () => T): T {
  granted.alone = true
  try {
    return check()
  } finally {
    granted.alone = false
  }
}
function declared(source: string): string[] {
  const said = errorsOf(source)
  expect(withoutSamples(() => errorsOf(source))).toEqual(said)
  return said
}

// Each is declared and never called
describe('what no number makes right is said at the declaration', () => {
  const wrong: [string, string, string][] = [
    ['a bool through a pointer to a ranged number (#646)',
      'export func clear(comptime n: u32, v: *mut u32#n) { v.* = true }',
      'cannot assign bool to u32#n'],
    ['a ranged index for an element (#646)',
      'export func get(comptime n: u32, comptime T: type, p: *[n]T, i: u32#n) -> T { return i }',
      'cannot assign u32#n to T'],
    ['a runtime index that no length proves (#646)',
      'export func last(comptime n: u32, comptime T: type, p: *[n]T, len: u32) -> T { return p[len - 1] }',
      "runtime index on *[n]T requires 'if let' or '??' (no optional type for T)"],
    ['an i32 index, which has no range',
      'func f(comptime n: u32, p: *[n]u8, i: i32) -> u8 => p[i]',
      "runtime index on *[n]u8 requires 'if let' or '??' (no optional type for u8)"],
    ['a field of a struct with a length in it (#646)',
      `func FixedVec(comptime n: u32, comptime T: type) -> type => (len: u32#(n + 1), buf: *mut [n]T)
       func pop(comptime n: u32, comptime T: type, v: *mut FixedVec(n, T)) -> T { v.len = true\n return v.buf[0] }`,
      'cannot assign bool to u32#(n + 1)'],
    ['elements of another type (#431)',
      'func f(comptime n: u32, a: *[4]bool) -> *[4]u32 => a',
      'cannot assign *[4]bool to *[4]u32'],
    ['elements of another type, of a length that is the number',
      'func f(comptime n: u32, a: *[n]bool) -> *[n]u32 => a',
      'cannot assign *[n]bool to *[n]u32'],
    ['a result wider than its type, where the number is not used',
      'func f(comptime n: u32, p: *[n]u8, x: u32) -> u8 => x',
      'cannot assign u32 to u8'],
    ['a value wider than the elements it is stored in',
      'func f(comptime n: u32, p: *mut [n]u8, i: u32#n, x: u32) { p[i] = x }',
      'cannot assign u32 to u8'],
    ['an operator the class does not give',
      'func f(comptime n: u32, comptime T: type, p: *[n]T, i: u32#n) -> T => p[i] + p[i]',
      "'+' needs T to be int or float: declare comptime T: int or comptime T: float"],
    ['a write through a const pointer',
      'func f(comptime n: u32, p: *[n]u32, i: u32#n) { p[i] = 1 }',
      'cannot write through const pointer — use *mut for mutable access'],
    ['an index of a slice, whose length no number is',
      'func f(comptime n: u32, s: []u32, i: u32#n) -> u32 => s[i]',
      "runtime index on []u32 requires 'if let' or '??' (no optional type for u32)"],
    ['a constant index past a length the number is not in',
      'func f(comptime n: u32, p: *[1]u32) -> u32 => p[4]',
      'index 4 out of bounds for *[1]u32'],
    ['the size of a type',
      'func f(comptime T: type, p: *[sizeof(T)]bool) -> *[sizeof(T)]u8 => p',
      'cannot assign *[sizeof(T)]bool to *[sizeof(T)]u8'],
    ['a number the type of an expression has, which the source does not write',
      'func f(comptime n: u32, comptime T: type, i: u32#n) -> T => i + 1',
      'cannot assign u32#_ to T (_ depends on n)'],
    ['two numbers, and the size of a type',
      'func f(comptime n: u32, comptime m: u32, comptime T: type, i: u32#n, j: u32#m) -> T { let a = i + j + sizeof(T)\nreturn a }',
      'cannot assign u32#_ to T (_ depends on n or m or sizeof(T))'],
    ['a number of a small type', 'func f(comptime n: u8, p: *[n]u8) -> bool => p[0]', 'cannot assign u8 to bool'],
    ['a number with a range', 'func f(comptime n: u32#65, x: u64) -> bool { let y: u32#n = 0\nreturn y }', 'cannot assign u32#n to bool'],
    ['a number few are legal for', 'func f(comptime n: u32, v: *mut u8#n) { v.* = true }', 'cannot assign bool to u8#n'],
    ['a number of one value', 'func f(comptime n: u32#1, p: *[n + 1]u8) -> bool => p[n]', 'cannot assign u8 to bool'],
    ['a difference, which has no range', 'func f(comptime n: u32, x: u32#n, y: u32#n) -> i32 => x - y', 'cannot assign u32 to i32'],
    ['a sum with a wider number', 'func f(comptime n: u32, x: u8) -> u8 => x + n', 'cannot assign u32 to u8'],
    ['a variable of a plain type', 'func f(comptime n: u32, q: *mut u8) { let k = n - 5000\nq.* = k }', 'cannot assign u32 to u8'],
    ['a quotient', 'func f(comptime n: u32, x: u32) -> u8 => x / n', 'cannot assign u32 to u8'],
    ['a result of a type no number is in', 'func g(comptime n: u32, p: *[4]u8, q: *[n]u8) -> *[5]u8 => p', 'cannot assign *[4]u8 to *[5]u8'],
    ['and one returned', 'func g(comptime n: u32, p: *[4]u8, q: *[n]u8) -> *[5]u8 { return p }', 'cannot assign *[4]u8 to *[5]u8'],
    ['an argument of a type no number is in', 'func h(p: *[5]u8, i: u32) -> u8 => p[4]\nfunc g(comptime n: u32, p: *[4]u8) -> u8 => h(p, n)', "no function 'h' accepts (*[4]u8, u32)"],
    ['a function parameter of a type the number is in',
      'func f(comptime n: u32, comptime g: (*[n]u8) -> u8, p: *[n]u8) -> bool => g(p)',
      'cannot assign u8 to bool'],
  ]
  for (const [name, source, message] of wrong) {
    test(name, () => {
      expect(declared(source)).toEqual([message])
    })
  }

  test('and an instance adds nothing to it', () => {
    const body = 'func f(comptime n: u32, p: *[n]u32) -> bool => p[4]'
    expect(errorsOf(`${body}\ndata d: *[2]u32 = [1, 2]\nexport func g() -> bool => f(2, d)`)).toEqual(['cannot assign u32 to bool'])
  })
})

// Each is right for the numbers given, and for few others
describe('what some number makes right is accepted at the declaration', () => {
  const right: [string, string, string][] = [
    ['a constant index far past every sample', 'func f(comptime n: u32, p: *[n]u32) -> u32 => p[123456]', 'p: *[123457]u32 | f(123457, p)'],
    ['n = 0: a slice from the start (#640)', 'func f(comptime n: u32, s: []u8) -> u32 { let t: []u8 = s[n..]\nreturn t.len }', 's: []u8 | f(0, s)'],
    ['n = 0: no element to prove', 'func f(comptime n: u32, p: *[n + 1]u32) -> u32 => p[n * 9]', 'p: *[1]u32 | f(0, p)'],
    ['n = 1: a length of one', 'func f(comptime n: u32, p: *[n]u32) -> u32 { let q: *[1]u32 = p\nreturn q[n - 1] }', 'p: *[1]u32 | f(1, p)'],
    ['one number only', 'func f(comptime n: u32, p: *[n]u32) -> u32 { let q: *[12345]u32 = p\nreturn q[0] }', 'p: *[12345]u32 | f(12345, p)'],
    ['a divisor that is zero for small numbers', 'func f(comptime n: u32, x: u32#8) -> u32 { let a = [1:u32; 100 / (n / 100000)]\nreturn a[0] + x }', 'x: u32#8 | f(200000, x)'],
    ['a range that is all of its type', 'func g(comptime T: int, x: T) -> T => x\nfunc f(comptime n: u32, x: u8#n) -> u32 => g(u8, x) as u32', 'x: u8 | f(256, x)'],
    ['a sum that wraps in every sample', 'func f(comptime n: u32, p: *[9]u32, i: u32#(n + 5000000)) -> u32 => p[i * 1000]', 'p: *[9]u32, i: u32#1 | f(4289967297, p, i)'],
    ['two numbers with a relation', 'func f(comptime a: u32, comptime b: u32, p: *[a]u32, q: *[b]u32, i: u32#b) -> u32 => p[i] + q[a - b - 777]', 'p: *[778]u32, q: *[1]u32, i: u32#1 | f(778, 1, p, q, i)'],
    ['two numbers that are one', 'func f(comptime a: u32, comptime b: u32, p: *[a * 2]u32) -> *[a + b]u32 => p', 'p: *[6]u32 | f(3, 3, p)[0]'],
    ['the size of a type', 'func f(comptime T: type, p: *[sizeof(T)]u8, x: T) -> u32 { let q: *[12]u8 = p\nreturn q[11] as u32 }', 'p: *[12]u8 | f((u32, u32, u32), p, (1, 2, 3))'],
    ['a bound a comparison gives', 'func f(comptime n: u32, p: *[70000]u32, i: u32) -> u32 { if i < n / 1000 { return p[i] }\nreturn 0 }', 'p: *[70000]u32, i: u32 | f(70000000, p, i)'],
  ]
  for (const [name, body, call] of right) {
    test(name, () => {
      expect(declared(body)).toEqual([])
      const [params, value] = call.split(' | ')
      expect(errorsOf(`${body}\nexport func main(${params}) -> u32 => ${value}`)).toEqual([])
    })
  }
})

// Each is right for the number given where it is written by hand for it
describe('what one number makes right, in each kind of place', () => {
  const right: [string, number, string][] = [
    ['a pointer moved by elements of a size it divides', 5000, `func f(comptime n: u32, p: [*][n / 5000]u8) -> [*][n / 5000]u8 => p + 1`],
    ['a shift count less a number', 900001, `func f(comptime n: u32, x: u32) -> u32 => x >> (n - 900000)`],
    ['one length inferred from two', 0, `func g(comptime k: u32, a: *[k]u8, b: *[k]u8) -> u32 => k
func f(comptime n: u32, a: *[n]u8, b: *[n * 2]u8) -> u32 => g(a, b)`],
    ['a nested function', 5000, `func f(comptime n: u32, p: *[n]u8) -> u8 {
 func g(q: *[5000]u8) -> u8 => q[4999]
 return g(p)
}`],
    ['a method of a plain length', 5000, `func g(p: *[5000]u8) -> u8 => p[0]
func f(comptime n: u32, p: *[n]u8) -> u8 => p.g()`],
    ['a literal of as many elements', 7, `func f(comptime n: u32) -> u32 { let a: [n]u32 = [1, 2, 3, 4, 5, 6, 7]
 return a[0] }`],
    ['a constant cell of as many elements', 7, `func f(comptime n: u32) -> u32 { let a: *[n]u32 = &[1, 2, 3, 4, 5, 6, 7]
 return a[0] }`],
    ['a string of as many bytes', 7, `func f(comptime n: u32) -> u8 { let a: *[n]u8 = "abcdefg"
 return a[0] }`],
    ['bytes under the number', 100, `func f(comptime n: u32) -> u8 { let a: *[3]u8#n = "abc"
 return a[0] }`],
    ['the arms of an if', 7, `func f(comptime n: u32, a: [n]u8, b: [7]u8, c: bool) -> u8 { let r = if c { a } else { b }
 return r[0] }`],
    ['a tuple with a range in it', 7, `func f(comptime n: u32, a: (u32#n, bool)) -> (u32#7, bool) => a`],
    ['a mutable slice of ranged elements', 7, `func f(comptime n: u32, a: []mut u8#n) -> []mut u8#7 => a`],
    ['a call of a function given', 7, `func f(comptime n: u32, comptime g: (*[n]u8) -> u8, p: *[7]u8) -> u8 => g(p)`],
    ['a function given on', 7, `func h(p: *[7]u8) -> u8 => p[0]
func g(comptime k: u32, comptime q: (*[k]u8) -> u8, p: *[k]u8) -> u8 => q(p)
func f(comptime n: u32, p: *[n]u8) -> u8 => g(n, h, p)`],
    ['a generic type of one number', 9, `func B(comptime k: u32) -> type => (at: u32#k, of: *[k * 4096]u8)
func f(comptime n: u32, v: *B(n), i: u32) -> u8 { let w: *B(9) = v
 if i < v.at { return v.of[i] }
 return w.of[4096 * 9 - 1] }`],
    ['a count that is less', 9001, `func f(comptime n: u32, p: *[4000]u8) -> u32 { let t: u32 = 0
 for i in n - 9000 { t += p[i] }
 return t }`],
    ['the index of a loop over elements', 1, `func f(comptime n: u32, p: *[n + 9000]u8, q: *[9001]u8) -> u32 { let t: u32 = 0
 for i, x in p { t += q[i] }
 return t }`],
    ['an i32', 5000, `func f(comptime n: i32, p: *[70]u8) -> u8 => p[n - 5000]`],
    ['a least of two', 5000, `func f(comptime n: u32, p: *[7]u8, i: u32) -> u8 => p[min(i, n - 5000)]`],
    ['a length past an i32', 2147483648, `func f(comptime n: u32#2147483649, p: *[n]u8) -> u8 => p[2147483647]`],
    ['a copy', 7, `func f(comptime n: u32, p: *mut [n]u8, q: *[7]u8) { p[..] = q }`],
    ['a compound assignment', 256, `func f(comptime n: u32, x: u32#n) -> u32 { let i: u32#9000 = x
 i += 8000
 return i }`],
    ['a pattern', 3, `func f(comptime n: u32, x: (u32#n, u32)) -> u32 { let a: u32#3 = 0
 let b: u32 = 0
 (a, b) = x
 return a + b }`],
    ['the address of an element', 7001, `func f(comptime n: u32, p: *[n]u8) -> *u8 => &p[7000]`],
    ['a remainder', 9, `func f(comptime n: u32, p: *[9]u8, i: u32) -> *u8 => &p[i % n]`],
    ['a range where a class is asked for', 256, `func g(comptime T: int, x: *T) -> T => x.*
func f(comptime n: u32, x: *u8#n) -> u32 => g(x) as u32`],
    ['a view', 256, `func f(comptime n: u32, p: *[8]u8#n) -> u32 => view(u8#n, p).len`],
    ['an index into a single value', 5000, `func f(comptime n: u32, p: *u32) -> u32 => p[n - 5000]`],
    ['a tuple with a pointer in it', 7, `func f(comptime n: u32, p: (a: *[n]u8, b: u32)) -> (*[7]u8, u32) => p`],
    ['two pointers compared', 7, `func f(comptime n: u32, p: *[n]u8, q: *[7]u8) -> bool => p == q`],
    ['a named result', 8, `func f(comptime n: u32, p: *[n]u8) -> (r: u32#9) { r = p.len }`],
    ['a bound a break gives', 9, `func f(comptime n: u32, p: *[9]u8, x: u32) -> u8 { let i = x
 do { break when x >= n
 return p[x] }
 return 0 }`],
    ['a bound through another name', 9, `func f(comptime n: u32, p: *[9]u8, x: u32, y: u32) -> u8 { if x < n && y < x { return p[y] }
 return 0 }`],
    ['a range a mask gives', 7, `func f(comptime n: u32, x: u32) -> u8 => x & (n - 1)`],
    ['a range a remainder gives', 8, `func f(comptime n: u32, x: u32) -> u8 => x % (n - 3)`],
    ['a range a shift gives', 255, `func f(comptime n: u32, x: u32) -> u8 => x >> n`],
    ['a range a product gives', 9, `func f(comptime n: u32, x: u32#16) -> u8 => x * (n - 8)`],
    ['a range a sum of two gives', 100, `func f(comptime n: u32, x: u32#n, y: u32#n) -> u8 => x + y`],
    ['a range a difference from it gives', 100, `func f(comptime n: u32, x: u32#8) -> u8 => n - x`],
    ['a range a loop gives', 9, `func f(comptime n: u32, q: *mut u8) { for i in n - 8 { q.* = i } }`],
    ['a range a comparison gives', 13, `func f(comptime n: u32, q: *mut u8, x: u32) { if x <= n - 9 { q.* = x } }`],
    ['a range the larger has', 9, `func f(comptime n: u32, x: u8) -> u8 => max(x, n - 9)`],
    ['a range the smaller has', 9, `func f(comptime n: u32, x: u32) -> u8 => min(x, n - 9)`],
    ['a constant for a signed number', 9, `func f(comptime n: u32) -> i8 => n - 9`],
    ['a class asked of a range that is all of its type', 256, `func g(comptime T: int, x: T) -> T => x\nfunc f(comptime n: u32, x: u8#n) -> u32 => g(u8#n, x) as u32`],
    ['a constant below a range', 501, `func f(comptime n: u32) -> u32 { let y: u32#n = 500\nreturn y }`],
    ['a constant stored in a range', 501, `func f(comptime n: u32, p: *mut [4]u32#n) { p[0] = 500 }`],
    ['an array in a tuple that drops its names', 7, `func f(comptime n: u32, x: (a: [n]u8, b: u32)) -> ([7]u8, u32) => x`],
    ['a struct of a legal size', 1, `func f(comptime n: u32, p: *[4]u8) -> u32 { let q = p as *(a: [n * 1000000000]u8, b: [n * 1000000000]u8)\nreturn q.a[0] as u32 }`],
    ['the index over elements there may be none of', 9, `func f(comptime n: u32, p: *[n - 8]u32, q: *mut u8) { for i, x in p { q.* = i } }`],
    ['the index over rows there may be none of', 9, `func f(comptime n: u32, p: *[n - 8][4]u32, q: *mut u8) { for i, x in p { q.* = i } }`],
    ['a quotient that overflows for one number', 9, `func f(comptime n: i32) -> i32 => (n - 2147483647 - 9) / (7 - n)`],
    ['a type of not too many parts', 1, `func f(comptime n: u32, p: *[4]u8) -> u32 { let q = p as *([n * 20000]u8, u32)\nreturn q.1 }`],
    ['a compound assignment within a range', 0, `func f(comptime n: u32) -> u32 { let i: u32#300 = 0\ni += n\nreturn i }`],
    ['a legal length', 10, `func f(comptime n: u32, p: *[1]u8) -> u8 { let q: *[n - 9]u8 = p\nreturn q[0] }`],
    ['an array of a legal size', 1, `func f(comptime n: u32, p: *[1000000000]u8) -> u8 { let q: *[n * 1000000000]u8 = p\nreturn q[0] }`],
    ['a signature of not too many registers', 1, `func f(comptime n: u32) -> u32 { func g(a: [n * 900]u32) -> u32 => a[0]\nreturn g([1:u32; n * 900]) }`],
    ['a division of floats by 0 for one number', 9, `func f(comptime n: u32, x: u32) -> u32 { let a = (1.0 / ((n - 8) to f64)) to u32\nreturn a }`],
    ['a least that is all of its type for one number', 13, `func f(comptime n: u32, x: u32) -> u8 => min(x, n - 9)`],
    ['a choice by a number', 9, `func f(comptime n: u32, c: bool) -> u32 => if n > 3 { 4 } else { 5 }`],
    ['a division that traps', 8, `func f(comptime n: u32, x: u32) -> u32 { let a = x / (n - 8)\n}`],
    ['a divisor that is 0 for one number', 9, `func f(comptime n: u32, x: u32) -> u32 => x / (n - 8)`],
    ['a product of two ranges that may wrap', 1, `func f(comptime n: u32, x: u32#(n * 10000), y: u32#(n * 10000)) -> i32 => x * y`],
    ['a mask that is all ones for one number', 13, `func f(comptime n: u32, x: u32) -> u8 => x & (n - 9)`],
    ['a remainder by 0 for one number', 9, `func f(comptime n: u32, x: u32) -> u8 => x % (n - 8)`],
    ['a difference from a number that may be less', 100, `func f(comptime n: u32, x: u32#16) -> u8 => n - x`],
    ['a constant that wraps for one number', 13, `func f(comptime n: u32) -> u8 => n - 9`],
    ['a float that is not exact for some numbers', 4, `func f(comptime n: u32) -> f32 => 1.0 / (n to f32)`],
    ['the arms of an if, one wrapped for one number', 13, `func f(comptime n: u32, x: u8, c: bool) -> u8 => if c { x } else { n - 9 }`],
    ['a comparison with all there is for one number', 13, `func f(comptime n: u32, q: *mut u8, x: u32) { if x <= n - 9 { q.* = x } }`],
    ['a constant division by 0 for one number', 9, `func f(comptime n: u32) -> u32 { let a = [1:u32; 100 / (n - 8)]\nreturn a[0] }`],
    ['a constant that a cast cuts', 300, `func f(comptime n: u32) -> u8 { let a = [1:u8; (n as u8) as u32 - 8]\nreturn a[3] }`],
    ['a view of as many bytes', 4, `func f(comptime n: u32, p: *[4]u8) -> u32 => p.u32.len + n`],
    ['a cast to as many bytes', 4, `func g(p: *mut [4]u8) { }\nfunc f(comptime n: u32, p: *mut (a: [n]u8)) { g(p as *mut [4]u8) }`],
    ['a block that ends in a trap', 12345, `func f(comptime n: u32, x: u32) -> u32 { let a = x / (n - 12345)\n}`],
    ['a shift by none for one number', 32, `func f(comptime n: u32, x: u32) -> u8 => x >> (n - 8)`],
    ['a u8 under 256', 256, `func f(comptime n: u32, x: u8) -> u8#n => x`],
    ['a tuple in a tuple that drops its names', 7, `func f(comptime n: u32, x: ((a: [n]u8, b: u32), u8)) -> (([7]u8, u32), u8) => x`],
    ['an argument that drops its names', 7, `func g(x: ([7]u8, u32)) -> u32 => x.1\nfunc f(comptime n: u32, x: (a: [n]u8, b: u32)) -> u32 => g(x)`],
    ['the index over rows in a row', 9, `func f(comptime n: u32, p: *[2][n - 8][4]u32, q: *mut u8) { for i, x in p[0] { q.* = i } }`],
    ['a length that is no number for one number', 10, `func f(comptime n: u32, p: *[2]u8) -> u8 { let q: *[(n - 9) * 2]u8 = p\nreturn q[0] }`],
    ['a length that is negative for one number', 10, `func f(comptime n: i32, p: *[1]u8) -> u8 { let q: *[n - 9]u8 = p\nreturn q[0] }`],
    ['an array of wider elements of a legal size', 1, `func f(comptime n: u32, p: *[100000000]u64) -> u64 { let q: *[n * 100000000]u64 = p\nreturn q[0] }`],
    ['a value of not too many parts', 1, `func f(comptime n: u32, p: *([2000]u8, u32)) -> u32 { let q: *([n * 2000]u8, u32) = p\nreturn q.1 }`],
    ['a block that ends in a cast that traps', 13, `func f(comptime n: u32) -> u32 { let a = (((n - 8) to f64) * 1000000000.0) to u32\n}`],
    ['a constant range past every sample', 256, `func f(comptime n: u32, p: *[n]u8) -> []u8 => p[100..200]`],
    ['a constant range that starts past its end for one number', 9, `func f(comptime n: u32, p: *[9]u8) -> []u8 => p[(9 - n) * 9..5]`],
    ['a copy of as many', 7, `func f(comptime n: u32, p: *mut [9]u8, q: *[n]u8) { p[0..7] = q }`],
    ['a legal repeat count', 10, `func f(comptime n: u32) -> u8 { let a = [1:u8; (n - 8) as u64 - 1]\nreturn a[0] }`],
    ['a repeat count that is negative for one number', 10, `func f(comptime n: i32) -> u8 { let a = [1:u8; n - 9]\nreturn a[0] }`],
    ['a constant cut to its type', 2, `func f(comptime n: u32) -> u8 { let a = [1:u8; (n * 100) as u8]\nreturn a[0] }`],
    ['a cast of a pointer to a tuple of as many bytes', 7, `func f(comptime n: u32, p: *(a: [n]u8, b: u8)) -> *([7]u8, u8) => p as *([7]u8, u8)`],
    ['a quotient that overflows, for a count', 9, `func f(comptime n: i32) -> u8 { let a = [1:u8; (n - 2147483647 - 9) / (7 - n) / 1000000000]\nreturn a[0] }`],
    ['a count from a float that is negative for one number', 10, `func f(comptime n: u32) -> u8 { let a = [1:u8; ((n to f64) - 9.0) to u32]\nreturn a[0] }`],
    ['a copy of tuples of as many bytes', 7, `func f(comptime n: u32, p: *mut [4](a: [n]u8), q: *[4](a: [7]u8)) { p[..] = q }`],
    ['a capture of not too many registers', 1, `func f(comptime n: u32, a: [n * 500]u32) -> u32 { func g(b: u32) -> u32 => a[0] + b\nreturn g(1) }`],
    ['a pointer to a u8 under 256', 256, `func f(comptime n: u32, p: *mut u8) -> *mut u8#n => p`],
    ['a tuple written with not too many parts', 1, `func f(comptime n: u32, p: *[4]u8) -> u32 { let q = p as *([n * 40000]u8, [n * 20000]u8)\nreturn 0 }`],
    ['a value of not too many parts', 1, `func f(comptime n: u32) -> u32 { let a = [1:u8; n * 900]\nreturn a[0] as u32 }`],
    ['a copy of a constant range of as many', 7, `func f(comptime n: u32, p: *mut [9]u8, q: *[9]u8) { p[0..7] = q[0..(n)] }`],
    ['a copy of elements that lie alike', 7, `func f(comptime n: u32, p: *mut [4](a: [n]u8, b: *u8), q: *[4](a: [7]u8, b: *mut u8)) { p[..] = q }`],
    ['rows that are slices for most numbers', 9, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> u32 { let a = [p, q]\nlet r: [2][]u8 = a\nreturn r[0].len }`],
    ['rows that are as long for one number', 7, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> *[7]u8 { let a = [p, q]\nreturn a[0] }`],
    ['an argument of rows that are slices for most numbers', 9, `func g(r: [2][]u8) -> u32 => r[0].len\nfunc f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> u32 { let a = [p, q]\nreturn g(a) }`],
    ['fresh rows that are slices for most numbers', 9, `func f(comptime n: u32) -> u32 { let a = [&[1:u8, 2], &[1:u8; n]]\nlet r: [2][]u8 = a\nreturn r[1].len }`],
    ['a slice stored in a row', 9, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8, s: []u8) -> u32 { let a = [p, q]\na[0] = s\nreturn a[0].len }`],
    ['an addressed literal compared', 3, `func f(comptime n: u32, q: *[n]u8) -> bool => q == &[1, 2, 3]`],
    ['arms of structs as long for one number', 3, `func f(comptime n: u32, c: bool) -> u32 { let a = if c { (x: [1:u8; n]) } else { (x: [1:u8, 2, 3]) }\nreturn a.x[2] }`],
    ['rows in a field', 9, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> u32 { let a = (r: [p, q], k: n)\nlet r: [2][]u8 = a.r\nreturn r[0].len + a.k }`],
    ['rows of rows', 9, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> u32 { let a = [[p, q], [q, p]]\nlet r: [2][2][]u8 = a\nreturn r[0][1].len }`],
    ['rows chosen by an if', 9, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8, c: bool) -> u32 { let a = if c { [p, q] } else { [q, p] }\nlet r: [2][]u8 = a\nreturn r[0].len }`],
    ['rows repeated', 9, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> u32 { let a = [[p, q]; 3]\nlet r: [3][2][]u8 = a\nreturn r[0][1].len }`],
    ['rows at an address', 9, `func f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> *[2][]u8 => &[p, q]`],
    ['rows mutable', 9, `func f(comptime n: u32, p: *mut [7]u8, q: *mut [n]u8) -> []mut u8 { let a = [p, q]\nlet r: [2][]mut u8 = a\nreturn r[0] }`],
    ['rows to a generic', 9, `func g(comptime T: type, r: [2][]T) -> u32 => r[0].len\nfunc f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> u32 { let a = [p, q]\nreturn g(a) }`],
    ['rows given by their type', 9, `func id(comptime T: type, a: T) -> T => a\nfunc f(comptime n: u32, p: *[7]u8, q: *[n]u8) -> u32 { let r: [2][]u8 = id([p, q])\nreturn r[0].len }`],
    ['a u8 as a u32 under 256', 256, `func f(comptime n: u32, x: u8) -> u32#n => x`],
    ['a range of as many bytes as memory holds', 0, `func f(comptime n: u32, p: *mut [9]u64, q: [*]u64) { p[0..0] = q[0..(n) * 1000000000] }`],
    ['function types of not too many parts', 1, `func f(comptime n: u32, p: *[4]u8) -> u32 { let q = p as *(a: ([n * 900]u32) -> u32, b: ([n * 900]u32) -> u32, c: ([n * 900]u32) -> u32, d: ([n * 900]u32) -> u32, e: ([n * 900]u32) -> u32, f: ([n * 900]u32) -> u32, g: ([n * 900]u32) -> u32, h: ([n * 900]u32) -> u32, i: ([n * 900]u32) -> u32, j: ([n * 900]u32) -> u32)\nreturn 0 }`],
    ['a variable of not too many parts', 1, `func f(comptime n: u32) -> u32 { let a: [n * 9000]u8 = [1; n * 9000]\nreturn a[0] as u32 }`],
    ['a value written with not too many parts', 1, `func f(comptime n: u32) -> u32 { let a = [1:u8; n * 9000]\nreturn a[0] as u32 }`],
    ['a def as an index', 13, `def k = 10\nfunc f(comptime n: u32, p: *[n]u8) -> u8 => p[k]`],
    ['a def past every sample, in a range', 5001, `def k = 5000\nfunc f(comptime n: u32) -> u32#n => k`],
    ['a def in an array of ranges', 5001, `def k = 5000\nfunc f(comptime n: u32) { let a: [2]u32#n = [k, 1] }`],
    ['a def divided by a number', 1, `def k = 300\nfunc f(comptime n: u32) -> u8 => k / (n * 2)`],
    ['a def that measures data', 13, `data table = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10]\ndef k = table.len\nfunc f(comptime n: u32, p: *[n]u8) -> u8 => p[k]`],
    ['an index of data', 5, `data table = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10]\nfunc f(comptime n: u32) -> u8 => table[n + 4]`],
    ['the length of a range of data', 5, `data table = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10]\nfunc f(comptime n: u32) -> u8 { let a = [1:u8; table[..(n)].len]\nreturn a[4] }`],
    ['the length of data in a range', 11, `data table = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10]\nfunc f(comptime n: u32) -> u32#n => table.len`],
    ['a length that measures data', 4, `data table = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10]\ntype R = [table.len]u8\nfunc f(comptime n: u32, p: *[n + 6]u8) -> *R => p`],
    ['a view of a struct over a number of bytes', 4, `type P = (a: u8, b: u8)\nfunc f(comptime n: u32, p: *[n]u8) -> u8 => view(P, p)[1].a`],
    ['a view over elements of another size', 8, `func f(comptime n: u32, p: *[8]u8) -> *[n - 6]u32 => p.u32`],
    ['a cast from a range', 5001, `func f(comptime n: u32, x: u64#n) -> u32 => x as u32`],
  ]
  for (const [name, n, source] of right) {
    test(name, () => {
      const byHand = source.replace(/func f\(comptime n: i32(, )?/, 'func f(').replace(/func f\(comptime n: u32(#\d+)?(, )?/, 'func f(').replace(/(?<!\.)\bn\b/g, `(${n}:${source.includes('comptime n: i32') ? 'i32' : 'u32'})`)
      expect(byHand).not.toContain('func f(comptime n')
      expect(errorsOf(byHand)).toEqual([])
      expect(declared(source)).toEqual([])
    })
  }
})

// A sample may make a type of more parts than one may have: the look must not
// build it (it took minutes)
test('a value of millions of registers for a sample is not built', () => {
  expect(errorsOf(`func f(comptime n: u32) -> u32 { let a: [n * 100000]u32 = [0; n * 100000]
return a[0] }
func g(comptime n: u32, p: [n * 100000]u32) -> u32 => p[7]
func h(comptime n: u32, x: u32) -> bool { let a = [0:u32; n * 100000]
return x }`)).toEqual(['cannot assign u32 to bool'])
})

// Random bodies: where one compiles written by hand for some number, the
// generic is not refused where it is declared. GENERIC_NUMBERS sets how many.
describe('a declaration is never refused where an instance compiles', () => {
  // A program written twice: as the generic, and by hand for numbers
  type Numbers = { n: bigint; m: bigint; T: string } | null
  type Text = (by: Numbers) => string
  const CONSTANTS = [0, 1, 2, 3, 4, 5, 7, 8, 16, 31, 32, 100, 255, 256, 257, 1000, 4096, 5000, 65536, 123456]

  const random = (seed: number) => {
    let state = seed
    return (below: number) => {
      state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff
      return (state >>> 8) % below
    }
  }

  // A body of a few statements, over parameters whose types have the numbers
  function program(seed: number): { generic: string; byHand: (by: Exclude<Numbers, null>) => string; used: bigint[] } {
    const roll = random(seed)
    const pick = <T>(from: readonly T[]): T => from[roll(from.length)]
    const used = new Set<bigint>()
    const constant = (): string => {
      const c = pick(CONSTANTS)
      used.add(BigInt(c))
      return String(c)
    }
    const number = (name: 'n' | 'm'): Text => (by) => (by ? `(${by[name]}:u32)` : name)
    // A number known when the program is compiled
    const known = (depth = 2): Text => {
      const kind = depth === 0 ? roll(3) : roll(7)
      if (kind === 0) {
        const c = constant()
        return () => c
      }
      if (kind < 3) return roll(6) === 0 ? (by) => `sizeof(${by?.T ?? 'T'})` : number(roll(4) === 0 ? 'm' : 'n')
      const [a, b, op] = [known(depth - 1), known(depth - 1), pick(['+', '-', '*', '/', '%', '+', '-', '>>', '&'])]
      return (by) => `(${a(by)} ${op} ${b(by)})`
    }
    const length = (): Text => (roll(3) === 0 ? number('n') : known(1))
    const params: [string, Text][] = []
    const param = (name: string, type: Text) => params.push([name, type])
    const [lp, lq, li, lv] = [length(), length(), length(), length()]
    param('p', (by) => `*mut [${lp(by)}]u32`)
    param('q', (by) => `*[${lq(by)}]u8`)
    param('i', (by) => `u32#(${li(by)})`)
    param('s', () => '[]u8')
    param('j', () => 'u32')
    param('b', () => 'u8')
    param('v', (by) => `*mut (len: u32#(${lv(by)}), at: u32, of: *[${lp(by)}]u32)`)
    param('a', (by) => `[${lq(by)}]u32#(${li(by)})`)
    param('t', (by) => `*[${lp(by)}]${by?.T ?? 'T'}`)
    let locals = ['i', 'j', 'b', 'v.len', 'v.at']
    let fresh = 0
    const value = (depth = 2): Text => {
      const kind = depth === 0 ? roll(4) : roll(17)
      if (kind < 3) {
        const name = pick(locals)
        return () => name
      }
      if (kind === 3) return known(1)
      if (kind === 4) {
        const at = value(depth - 1)
        return (by) => `p[${at(by)}]`
      }
      if (kind === 5) {
        const at = value(depth - 1)
        return (by) => `q[${at(by)}]`
      }
      if (kind === 6) return pick<Text>([() => 'p.len', () => 'q.len', () => 's.len', (by) => `v.of[${by ? `${by.n}:u32` : 'n'}]`])
      if (kind === 7) {
        const [a, b] = [value(depth - 1), value(depth - 1)]
        const name = pick(['min', 'max'])
        return (by) => `${name}(${a(by)}, ${b(by)})`
      }
      if (kind === 8) {
        const [a, at] = [value(depth - 1), value(depth - 1)]
        return (by) => `(q[${at(by)}] ?? ${a(by)})`
      }
      if (kind === 9) {
        const [at, of] = [known(1), pick(['a', 'p.*', 'v.of.*'])]
        return (by) => `${of}[${at(by)}]`
      }
      if (kind === 10) {
        const [a, to] = [value(depth - 1), pick(['u8', 'u32', 'u16'])]
        return (by) => `(${a(by)} as ${to})`
      }
      if (kind === 11) {
        const [a, b, of] = [value(depth - 1), value(depth - 1), condition()]
        return (by) => `(if ${of(by)} { ${a(by)} } else { ${b(by)} })`
      }
      if (kind === 12) {
        const a = value(depth - 1)
        return pick<Text>([() => 'size(p)', () => 'size(q)', (by) => `both(${a(by)}, ${number('n')(by)})`, () => 'p.u8.len', (by) => `inner(${a(by)})`])
      }
      const [a, b, op] = [value(depth - 1), value(depth - 1), pick(['+', '-', '*', '/', '%', '&', '>>', '<<'])]
      return (by) => `(${a(by)} ${op} ${b(by)})`
    }
    const condition = (): Text => {
      const [a, b, op] = [value(1), value(1), pick(['<', '<=', '>', '==', '!=', '<'])]
      return (by) => `${a(by)} ${op} ${b(by)}`
    }
    const block = (depth: number): Text => {
      const outer = locals
      const of = statements(1 + roll(2), depth - 1)
      locals = outer
      return of
    }
    const statement = (depth: number): Text => {
      const kind = roll(depth > 0 ? 20 : 15)
      if (kind < 2) {
        const given = value()
        const name = `x${fresh++}`
        locals = [...locals, name]
        return (by) => `let ${name} = ${given(by)}`
      }
      if (kind === 2) {
        const [given, bound] = [value(), known(1)]
        const name = `x${fresh++}`
        locals = [...locals, name]
        return (by) => `let ${name}: u32#(${bound(by)}) = ${given(by)}`
      }
      if (kind === 3) {
        const [at, given] = [value(1), value(1)]
        return (by) => `p[${at(by)}] = ${given(by)}`
      }
      if (kind === 4) {
        const given = value(1)
        const name = pick(['v.len', 'v.at'])
        return (by) => `${name} = ${given(by)}`
      }
      if (kind === 5) {
        const of = condition()
        return (by) => `assert ${of(by)}`
      }
      if (kind === 6) {
        const [from, to] = [value(1), value(1)]
        const what = pick(['p', 'q', 's'])
        const ends = roll(3)
        const name = `x${fresh++}`
        const type = what === 'p' ? 'u32' : 'u8'
        return (by) => `let ${name}: []${type} = ${what}[${ends === 1 ? '' : from(by)}..${ends === 2 ? '' : to(by)}]`
      }
      if (kind === 7) {
        const [of, given] = [known(1), value(1)]
        const name = `x${fresh++}`
        return (by) => `let ${name}: [${of(by)}]u32 = [${given(by)}; ${known2(by)}]`
      }
      if (kind === 8) {
        const of = known(1)
        const [what, type] = pick([['p', 'u32'], ['q', 'u8'], ['v.of', 'u32']])
        const name = `x${fresh++}`
        return (by) => `let ${name}: *[${of(by)}]${type} = ${what}`
      }
      if (kind === 9) {
        const given = value(1)
        const name = `x${fresh++}`
        locals = [...locals, name]
        return (by) => `let ${name}: u8 = ${given(by)}`
      }
      if (kind === 10) {
        const given = value(1)
        const name = `x${fresh++}`
        return (by) => `let ${name}: u32 = take(${given(by)} as u32)`
      }
      if (kind === 11) {
        const [a, b] = [value(1), value(1)]
        const pair = `x${fresh++}`
        locals = [...locals, `${pair}.0`, `${pair}.1`]
        return (by) => `let ${pair} = (${a(by)}, ${b(by)})`
      }
      if (kind === 12) {
        const [a, b, c] = [value(1), value(1), known(1)]
        const name = `x${fresh++}`
        return (by) => `let ${name}: (u32#(${c(by)}), u8) = (${a(by)}, ${b(by)})`
      }
      if (kind < 15) {
        // Rows, which are slices where they aren't as long as each other
        const row = (): Text => {
          const [of, given] = [known(1), roll(5)]
          return (by) => ['q', 'q', '&[1:u8, 2]', `&[1:u8; ${of(by)}]`, 's'][given]
        }
        const [a, b, c, d] = [row(), row(), row(), row()]
        const [of, nested] = [known(1), roll(3) === 0]
        const type = pick<Text>([() => '[]u8', () => '[]u8', (by) => `*[${of(by)}]u8`])
        const [name, held] = [`x${fresh++}`, `x${fresh++}`]
        locals = [...locals, `${held}[0]${nested ? '[1]' : ''}.len`]
        return (by) => `let ${name} = ${nested ? `[[${a(by)}, ${b(by)}], [${c(by)}, ${d(by)}]]` : `[${a(by)}, ${b(by)}]`}\nlet ${held}: ${nested ? '[2]' : ''}[2]${type(by)} = ${name}`
      }
      if (kind < 17) {
        const [of, then] = [condition(), block(depth)]
        return (by) => `if ${of(by)} {\n${then(by)}\n}`
      }
      if (kind === 17) {
        const over = pick<Text>([known(1), value(1), () => 'p', () => 'q'])
        const name = `k${fresh++}`
        const outer = locals
        locals = [...locals, name]
        const then = block(depth)
        locals = outer
        return (by) => `for ${name} in ${over(by)} {\n${then(by)}\n}`
      }
      const at = value(1)
      const name = `k${fresh++}`
      const outer = locals
      locals = [...locals, name]
      const then = block(depth)
      locals = outer
      return (by) => `if let ${name} = p[${at(by)}] {\n${then(by)}\n}`
    }
    const known2 = known(1)
    const statements = (count: number, depth: number): Text => {
      const all = Array.from({ length: count }, () => statement(depth))
      return (by) => all.map((s) => s(by)).join('\n')
    }
    const body = statements(1 + roll(3), 2)
    const result = value(1)
    const bound = known(1)
    const takes = `func take(x: u32) -> u32 => x
func size(comptime k: u32, comptime E: type, p: *[k]E) -> u32 => k
func both(comptime I: int, x: I, y: I) -> I => x + y
`
    const inner: Text = (by) => `func inner(x: u32#(${bound(by)})) -> u32 => x * 3`
    const written: Text = (by) =>
      `${takes}func f(${by ? '' : 'comptime n: u32, comptime m: u32, comptime T: type, '}${params.map(([name, type]) => `${name}: ${type(by)}`).join(', ')}) -> u32 {\n${inner(by)}\n${body(by)}\nreturn ${result(by)}\n}`
    return { generic: written(null), byHand: written, used: [...used] }
  }

  const count = Number(process.env.GENERIC_NUMBERS ?? 150)
  test('random bodies', () => {
    const first = Number(process.env.GENERIC_NUMBERS_SEED ?? 1)
    let [refused, held] = [0, 0]
    for (let seed = first; seed < first + count; seed++) {
      const { generic, byHand, used } = program(seed)
      // (with the samples it says no more than without them)
      const said = withoutSamples(() => errorsOf(generic))
      if (said.length === 0) continue
      expect(errorsOf(generic).filter((e) => !said.includes(e))).toEqual([])
      refused++
      // It is refused: no number may make it right. Those the body is about
      // are the ones near its own constants.
      const roll = random(seed * 7919)
      const near = [0n, 1n, 2n, 3n, 9n, 64n, 256n, ...used.flatMap((c) => [c, c + 1n, c * 2n, c > 0n ? c - 1n : 4294967295n])]
      const tries = near.flatMap((n) => [near[roll(near.length)], n].map((m) => ({ n, m, T: ['u8', 'u64', 'bool', '(u32, u16)', '[100]u32'][roll(5)] })))
      for (const by of tries) {
        held++
        const hand = byHand(by)
        if (errorsOf(hand).length === 0) throw new Error(`seed ${seed}: refused (${said.join('; ')}), and right for n = ${by.n}, m = ${by.m}:\n${generic}`)
      }
    }
    // (that the bodies are some of each kind)
    expect(refused).toBeGreaterThan(count / 20)
    expect(refused).toBeLessThan(count)
    expect(held).toBeGreaterThan(refused)
  }, 60_000 + count * 1000)
})

// The functions of the spec, the reference, lib/ and the examples, each with
// a comptime number in the place of a constant: where the function compiles
// with the constant written as that typed number, its generic is not refused.
// So a new check that asks about a number is tried here by its own examples.
// GENERIC_VARIANTS sets how many variants are made.
describe('a function of the repository with a number for a constant', () => {
  const root = join(import.meta.dir, '../..')
  // The sources that compile by themselves
  function sources(): { at: string; source: string }[] {
    // (a Windows checkout has its own line ends and separators)
    const read = (glob: string) => [...new Bun.Glob(glob).scanSync(root)].map((file) => file.replaceAll('\\', '/')).sort()
      .map((file) => ({ file, text: readFileSync(join(root, file), 'utf8').replaceAll('\r\n', '\n') }))
    const written = [...read('spec/*.md'), ...read('docs/encantis.md')].flatMap(({ file, text }) =>
      [...text.matchAll(/^```ents\n([\s\S]*?)^```/gm)].map((m) => ({ at: `${file}:${text.slice(0, m.index).split('\n').length}`, source: m[1] })))
    const files = [...read('lib/*.ents'), ...read('examples/**/*.ents')].map(({ file, text }) => ({ at: file, source: text }))
    return [...written, ...files].filter(({ source }) => !/^\s*import\s+"\.|import\s+"\.\.?\//m.test(source))
  }
  const NAME = 'num_1'
  type Variant = { generic: string; byHand: string; start: number; end: number; shift: number }
  // A function's text with one constant of it, or each that is written the
  // same, a number `n` gives: n itself, n - 1 for one more, or n * 1
  function variant(source: string, decl: AST.FuncDecl, roll: (below: number) => number): Variant | null {
    const { start, end } = decl.span
    const text = source.slice(start, end)
    const open = /\bfunc\s+[a-z]\w*\s*\(\s*/.exec(text)
    if (!open || decl.ident === null || new RegExp(`\\b${decl.ident}\\b`).test(text.slice(open[0].length + open.index))) return null
    // (not in a comment, a string or a name, and no part of a float)
    const skipped = /\/\/[^\n]*|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|[A-Za-z_]\w*|\d[\w]*(?:\.\d[\w]*)?/g
    const found = [...text.matchAll(skipped)].filter((m) => /^\d+$/.test(m[0]) && text[(m.index ?? 0) - 1] !== '.' && Number(m[0]) < 4294967295)
    if (found.length === 0) return null
    const one = found[roll(found.length)]
    const all = roll(3) === 0
    const places = found.filter((m) => m === one || (all && m[0] === one[0]))
    const form = roll(4)
    const value = BigInt(one[0]) + (form === 1 ? 1n : 0n)
    const type = ['u32', 'u32', 'u32', 'u64', 'u8', 'i32'][roll(6)]
    if (type === 'u8' && value > 255n) return null
    const write = (n: string) => (form === 1 ? `(${n} - 1)` : form === 2 ? `(${n} * 1)` : n)
    const put = (n: string) => {
      let [out, from] = ['', 0]
      for (const m of places) {
        const at = m.index as number
        // u32#8 takes a bound, and 8:u32 has a type of its own
        const typed = /^\s*:\s*[uif]\d/.test(text.slice(at + m[0].length))
        if (typed) return null
        out += text.slice(from, at) + (text[at - 1] === '#' ? `(${write(n)})` : write(n))
        from = at + m[0].length
      }
      return out + text.slice(from)
    }
    const [generic, byHand] = [put(NAME), put(`(${value}:${type})`)]
    if (generic === null || byHand === null) return null
    const at = open.index + open[0].length
    const comma = text.slice(at).startsWith(')') ? '' : ', '
    const declaration = `${generic.slice(0, at)}comptime ${NAME}: ${type}${comma}${generic.slice(at)}`
    // (a generic is no export of the wasm)
    const before = source.slice(0, start)
    return { generic: before + declaration + source.slice(end), byHand: before + byHand + source.slice(end), start, end: start + declaration.length, shift: start + byHand.length }
  }
  const within = (source: string, from: number, to: number): string[] | null => {
    const parsed = parse(source)
    if (parsed.errors.length > 0) return null
    return typecheck(parsed.module as AST.Module, { source }).errors.filter((e) => e.offset >= from && e.offset < to).map((e) => e.message)
  }

  const count = Number(process.env.GENERIC_VARIANTS ?? 200)
  test('is not refused where it compiles', () => {
    const roll = ((state) => (below: number) => {
      state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff
      return (state >>> 8) % below
    })(Number(process.env.GENERIC_VARIANTS_SEED ?? 7))
    const functions = sources().flatMap(({ at, source }) => {
      const parsed = parse(source)
      if (parsed.errors.length > 0) return []
      const module = parsed.module as AST.Module
      if (typecheck(module, { source }).errors.length > 0) return []
      return module.decls.flatMap((d) => {
        const decl = d.kind === 'ExportDecl' && d.item.kind === 'FuncDecl' ? d.item : d
        return decl.kind === 'FuncDecl' ? [{ at, source, decl }] : []
      })
    })
    expect(functions.length).toBeGreaterThan(1000)
    let [compiled, misses] = [0, 0]
    const refused: string[] = []
    while (compiled < count && misses < count * 20) {
      const { at, source, decl } = functions[roll(functions.length)]
      const made = variant(source, decl, roll)
      const hand = made && within(made.byHand, made.start, made.shift)
      if (!made || !hand || hand.length > 0) {
        misses++
        continue
      }
      const said = withoutSamples(() => within(made.generic, made.start, made.end))
      if (said === null) {
        misses++
        continue
      }
      compiled++
      if (said.length > 0) refused.push(`${at}: ${said.join('; ')}\n${made.generic.slice(made.start, made.end)}`)
    }
    expect(refused.join('\n\n')).toBe('')
    expect(compiled).toBe(count)
  }, 60_000 + count * 1000)
})
