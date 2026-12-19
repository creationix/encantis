// What the check of a generic's body says where it is declared, where numbers
// are among its comptime parameters (reference 8.7): what is wrong for every
// number, and nothing that some number makes right (#431, #646). The rest is
// each instance's to say. The cases users are meant to read are in
// spec/generics.md.

import { describe, expect, test } from 'bun:test'
import type * as AST from './ast'
import { typecheck } from './checker'
import { parse } from './parser'

function errorsOf(source: string): string[] {
  const parsed = parse(source)
  expect(parsed.errors.map((e) => `${e.message}\n${source}`)).toEqual([])
  return typecheck(parsed.module as AST.Module, { source }).errors.map((e) => e.message)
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
      'cannot assign u32#_ to T'],
    ['a function parameter of a type the number is in',
      'func f(comptime n: u32, comptime g: (*[n]u8) -> u8, p: *[n]u8) -> bool => g(p)',
      'cannot assign u8 to bool'],
  ]
  for (const [name, source, message] of wrong) {
    test(name, () => {
      expect(errorsOf(source)).toEqual([message])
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
      expect(errorsOf(body)).toEqual([])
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
    ['a cast from a range', 5001, `func f(comptime n: u32, x: u64#n) -> u32 => x as u32`],
  ]
  for (const [name, n, source] of right) {
    test(name, () => {
      const byHand = source.replace('func f(comptime n: i32, ', 'func f(').replace(/func f\(comptime n: u32(#\d+)?(, )?/, 'func f(').replace(/(?<!\.)\bn\b/g, `(${n}:u32)`)
      expect(byHand).not.toContain('func f(comptime n')
      expect(errorsOf(byHand)).toEqual([])
      expect(errorsOf(source)).toEqual([])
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
      const kind = roll(depth > 0 ? 18 : 13)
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
        const [of, then] = [condition(), block(depth)]
        return (by) => `if ${of(by)} {\n${then(by)}\n}`
      }
      if (kind === 15) {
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
      const said = errorsOf(generic)
      if (said.length === 0) continue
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
