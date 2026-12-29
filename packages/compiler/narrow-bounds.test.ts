// A comparison with a value bounds a variable by what that value's type
// allows (#641), and a sum or a product of ranged values has its range. A
// wrong range lets an index skip its check, so most of these are about what
// must not narrow, and the last is random programs run against the ranges
// the checker proved in them.
import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource, watOfSource } from './test-utils'

const PRELUDE = `export memory
data xs = mut [0:u32; 10]
global n: u32#11 = 0
global g: u32 = 0
`

function errorsOf(body: string): { at: number; message: string }[] {
  const source = PRELUDE + body
  const parsed = parse(source)
  expect(parsed.errors).toEqual([])
  return typecheck(parsed.module!, { source }).errors.map((e) => ({ at: e.offset, message: e.message }))
}
const errs = (body: string) => errorsOf(body).map((e) => e.message)
const ok = (body: string) => expect({ body, errors: errs(body) }).toEqual({ body, errors: [] })
// A u32 where a u32#10 is needed: the range is not there
// (whatever is said of how to keep it)
const plain = (body: string, name = 'u32') => expect({ body, errors: errs(body).map((e) => e.replace(/: assigning .* (to keep it|only values in it)$/, '')) }).toEqual({ body, errors: [`cannot assign ${name} to u32#10`] })
const ten = (params: string, ...lines: string[]) => `func f(${params}) -> u32#10 {\n  ${lines.join('\n  ')}\n}`

describe('a comparison with a ranged value narrows (#641)', () => {
  test('whatever the value is: a global, a field in memory, a parameter, a call, a loop variable', () => {
    ok(ten('i: u32', 'assert i < n', 'return i'))
    ok(`type R = (n: u32#11)\ndata row = mut R(0)\n${ten('i: u32', 'assert i < row.n', 'return i')}`)
    ok(`type R = (n: u32#11)\n${ten('i: u32, p: *mut R', 'assert i < p.n', 'p.n = 0', 'return i')}`)
    ok(ten('i: u32, m: u32#11', 'assert i < m', 'return i'))
    ok(`func most() -> u32#11 => 4\n${ten('i: u32', 'assert i < most()', 'return i')}`)
    ok(ten('i: u32, m: u32', 'assert i < m % 11', 'return i'))
    ok(ten('i: u32, ms: *[4]u32#11', 'assert i < ms[2]', 'return i'))
    ok(`type Count = u32#11\n${ten('i: u32, m: Count', 'assert i < m', 'return i')}`)
    ok('func f(i: u32) { assert i < n  xs[i] = 1 }')
  })

  test('each of the comparisons, on either side, and where one is false', () => {
    for (const c of ['i < n', 'n > i', 'i <= m', 'm >= i', 'i == m', 'm == i', '!(i >= n)', '!(n <= i)', '!(i > m)', '!(i != m)', '(i) < (n)']) {
      ok(ten('i: u32, m: u32#10', `assert ${c}`, 'return i'))
      ok(ten('i: u32, m: u32#10', `if ${c} { return i }`, 'return 0'))
      ok(ten('i: u32, m: u32#10', `return 0 when !(${c})`, 'return i'))
    }
    for (const c of ['i > n', 'n < i', 'i >= n', 'n <= i', 'i != n', '!(i < n)', 'i < n || g == 0']) plain(ten('i: u32', `assert ${c}`, 'return i'))
    // One more than the range: i <= n, and i == n, can be 10
    for (const c of ['i <= n', 'n >= i', 'i == n']) plain(ten('i: u32', `assert ${c}`, 'return i'), 'u32#11')
  })

  test('both sides, where both are variables', () => {
    ok(ten('i: u32#10, m: u32', 'assert i >= m', 'return m'))
    ok(ten('i: u32#11, m: u32', 'assert m < i', 'return m'))
    plain(ten('i: u32#10, m: u32', 'assert i <= m', 'return m'))
    plain(ten('i: u32, m: u32#10', 'assert i > m', 'return i'))
  })

  test('the ends of the ranges', () => {
    // n is 0, and nothing is below it: what is after the assert never runs
    ok('func f(i: u32, z: u32#1) -> u32#1 {\n  assert i < z\n  return i\n}')
    ok('func f(i: u32, z: u32#1) -> u32#1 {\n  assert i <= z\n  return i\n}')
    ok('func f(i: u32, z: u32#2) -> u32#1 {\n  assert i < z\n  return i\n}')
    // The largest value of the type: no bound past it, and no wrap to 0
    plain(ten('i: u32, m: u32', 'assert i <= m', 'return i'))
    plain(ten('i: u32, m: u32', 'assert i < m', 'return i'))
    expect(errs('func f(i: u8, m: u8) -> u8#10 {\n  assert i <= m\n  return i\n}')).toEqual(['cannot assign u8 to u8#10'])
    expect(errs('func f(i: u64, m: u64) -> u64#10 {\n  assert i <= m\n  return i\n}')).toEqual(['cannot assign u64 to u64#10'])
  })

  test('between widths, by the value and not the type', () => {
    ok(ten('i: u32, m: u64#11', 'assert i < m', 'return i'))
    ok('func f(i: u64, m: u32#11) -> u64#10 {\n  assert i < m\n  return i\n}')
    plain(ten('i: u32, m: u64', 'assert i < m', 'return i'))
    // A bound past the index's type is none
    plain(ten('i: u32, m: u64#4294967300', 'assert i < m', 'return i'))
    ok('func f(i: u32, m: u8) -> u32#255 {\n  assert i < m\n  return i\n}')
    plain(ten('i: u32, m: i64', 'assert i < m', 'return i'))
    // A signed variable has no range
    expect(errs('func f(i: i64, m: u32#11) -> u32 {\n  assert i < m\n  return xs[i as u32] ?? 0\n}').length).toBeLessThanOrEqual(1)
    expect(errs('func f(i: i64, m: u32#11) -> u32#10 {\n  assert i < m\n  return i to u32\n}')).toEqual(['cannot assign u32 to u32#10'])
  })

  test('the bound is the one of the moment: the other side may be written later', () => {
    ok(ten('i: u32', 'assert i < n', 'n = 3', 'return i'))
    ok(ten('i: u32, m: u32', 'assert m <= 10 && i < m', 'm = 5000', 'return i'))
    ok(ten('i: u32, m: u32', 'assert m <= 10', 'assert i < m', 'm = 5000', 'return i'))
    // Written before it is compared with, it bounds nothing
    plain(ten('i: u32, m: u32', 'assert m <= 10', 'm = 5000', 'assert i < m', 'return i'))
    // A loop compares with what an earlier pass wrote
    plain(ten('i: u32, m: u32', 'assert m <= 10', 'loop {', 'if i < m { return i }', 'm = 5000', '}'))
  })

  test('a write of the variable ends it', () => {
    plain(ten('i: u32', 'assert i < n', 'i += 1', 'return i'))
    plain(ten('i: u32', 'assert i < n', 'if n == 2 { i = 50 }', 'return i'))
    plain(ten('i: u32', 'assert i < n', '(i, _) = (50, 1)', 'return i'))
    plain(ten('i: u32', 'func put() { i = 50 }', 'assert i < n', 'put()', 'return i'))
    // ...also one the other side of the comparison makes, after i is read
    plain(ten('i: u32', 'func top() -> u32#11 { i = 50  return 10 }', 'assert i < top()', 'return i'))
    plain(ten('i: u32', 'func top() -> u32#11 { i = 50  return 10 }', 'if i < top() { return i }', 'return 0'))
    plain(ten('i: u32', 'func put() -> bool { i = 50  return true }', 'assert i < n', 'return i when put()', 'return 0'))
    ok(ten('i: u32', 'func put() -> bool { i = 50  return false }', 'assert i < n', 'return i when n == 3', 'return 0 when put()', 'return 0'))
  })

  test('in loops, repeats, nested functions and defer', () => {
    expect(errs('func f(i: u32) { assert i < n  loop { xs[i] = 1  i += 1 } }').length).toBe(1)
    ok('func f(i: u32) { loop { break when i >= n  xs[i] = 1  i += 1 } }')
    ok('func f(i: u32, count: u32) { assert count <= 10  loop { break when i >= count  xs[i] = 1  i += 1 } }')
    expect(errs('func at(y: u32#10) -> u32 => y\nfunc f(i: u32) -> u32 {\n  func go(y: u32#10) -> u32 { i = 50  return y }\n  assert i < n\n  return [go(i); 2][1]\n}')).toEqual(['argument 1: cannot assign u32 to u32#10'])
    ok('func keep(v: u32) {}\nfunc f(i: u32) {\n  assert i < n\n  defer keep(xs[i])\n}')
    expect(errs('func keep(v: u32) {}\nfunc f(i: u32) {\n  assert i < n\n  defer keep(xs[i])\n  i = 50\n}').length).toBe(1)
    // A bound by a variable a deferred call or a nested function reads late
    expect(errs('func keep(v: u32) {}\nfunc f(i: u32, m: u32) {\n  assert m <= 10\n  defer keep(if i < m { xs[i] } else { 0 })\n  m = 5000\n}').length).toBe(1)
    expect(errs('func f(i: u32, m: u32) -> u32 {\n  assert m <= 10\n  func get() -> u32 => if i < m { xs[i] } else { 0 }\n  m = 5000\n  return get()\n}').length).toBe(1)
    ok('func f(i: u32, m: u32) -> u32 {\n  assert m <= 10\n  func get() -> u32 => if i < m { xs[i] } else { 0 }\n  return get()\n}')
    ok('func f(i: u32) -> u32 {\n  assert i < n\n  func get() -> u32 => xs[i]\n  return get()\n}')
  })

  test('after an if, what each end allows', () => {
    ok(ten('i: u32, m: u32#5', 'if i < n { } elif i < m { } else { return 0 }', 'return i'))
    plain(ten('i: u32, m: u32', 'if i < n { } elif i < m { } else { return 0 }', 'return i'))
    ok(ten('i: u32', 'if i >= n { assert false }', 'return i'))
  })

  test('in a generic, by the numbers of the instance', () => {
    const generic = 'func at(comptime m: u32, p: *[m]u32, len: u32#(m + 1), i: u32) -> u32 {\n  assert i < len\n  return p[i]\n}\n'
    ok(`${generic}func f(i: u32) -> u32 => at(10, xs, n, i)`)
    ok('func at(comptime T: type, p: *[10]T, i: u32) -> T {\n  assert i < n\n  return p[i]\n}\nfunc f(i: u32) -> u32 => at(u32, xs, i)')
    expect(errs(`func at(comptime m: u32, p: *[m]u32, len: u32#(m + 2), i: u32) -> u32 {\n  assert i < len\n  return p[i]\n}\nfunc f(i: u32) -> u32 => at(10, xs, n, i)`).length).toBe(1)
  })

  test('the same wasm as with the constant', () => {
    const module = (c: string) => `export memory\ndata xs = mut [0:u32; 10]\nexport func f(i: u32, m: u32#11) -> u32 {\n  assert i < m\n  return ${c}\n}`
    expect(watOfSource(module('xs[i]'))).toBe(watOfSource(module('xs[i as u32#10]')))
  })
})

describe('the right side of && and || is narrowed by the left (#641)', () => {
  test('it runs where the left holds, or where it is false', () => {
    ok('func f(i: u32) -> bool => i < n && xs[i] == 1')
    ok('func f(i: u32) -> bool => i >= n || xs[i] == 1')
    ok('func f(i: u32) -> bool => !(i >= n) && n != 3 && xs[i] == 1')
    ok('func f(i: u32) -> bool => n == 3 && (i < n && xs[i] == 1)')
    ok('func f(i: u32, j: u32) -> bool => (i < n && j < i) && xs[j] == 1')
    expect(errs('func f(i: u32) -> bool => i < n || xs[i] == 1').length).toBe(1)
    expect(errs('func f(i: u32) -> bool => i >= n && xs[i] == 1').length).toBe(1)
    expect(errs('func f(i: u32) -> bool => xs[i] == 1 && i < n').length).toBe(1)
    expect(errs('func f(i: u32) -> bool => (i < n && n == 3) || xs[i] == 1').length).toBe(1)
    // ...and no further than the condition
    expect(errs('func f(i: u32) -> u32 {\n  let b = i < n && xs[i] == 1\n  return xs[i]\n}').length).toBe(1)
  })

  test('a chain bounds each by the one before', () => {
    for (const c of ['m <= 10 && i < m', '!(m > 10 || i >= m)', 'm <= 10 && g == 1 && i < m', 'm <= k && k <= 10 && i < 10']) ok(ten('i: u32, m: u32, k: u32', `assert ${c}`, 'return i'))
    ok(ten('i: u32, m: u32', 'return 0 when m > 10 || i >= m', 'return i'))
    ok(ten('i: u32, m: u32', 'if m <= 10 && i < m { return i }', 'return 0'))
    ok(ten('i: u32, m: u32', 'if m > 10 || i >= m { return 0 } else { return i }'))
    ok(ten('i: u32, m: u32, k: u32', 'assert k < 12 && m < k && i < m', 'return i'))
    // In the order they run: i is compared with an m that may be anything
    plain(ten('i: u32, m: u32', 'assert i < m && m <= 10', 'return i'))
  })

  test('a write between the two comparisons ends the first', () => {
    const set = 'func put() -> bool { m = 5000  return true }'
    plain(ten('i: u32, m: u32', set, 'assert m <= 10 && put() && i < m', 'return i'))
    plain(ten('i: u32, m: u32', set, 'assert (m <= 10 && put()) && i < m', 'return i'))
    plain(ten('i: u32, m: u32', set, 'return 0 when m > 10 || !put() || i >= m', 'return i'))
    plain(ten('i: u32, m: u32', 'assert m <= 10 && (if true { m = 5000  true } else { false }) && i < m', 'return i'))
    // After both, it is i's bound that stands
    ok(ten('i: u32, m: u32', set, 'assert m <= 10 && i < m && put()', 'return i'))
    plain(ten('i: u32, m: u32', 'func put() -> bool { i = 5000  return true }', 'assert m <= 10 && i < m && put()', 'return i'))
    expect(errs('func f(i: u32) -> bool {\n  func put() -> bool { i = 5000  return true }\n  return i < n && put() && xs[i] == 1\n}').length).toBe(1)
  })

  test('a long chain is checked in one pass', () => {
    const terms = Array.from({ length: 1500 }, (_, i) => `i < ${5000 - i}`).join(' && ')
    ok(ten('i: u32', `assert ${terms} && i < n && xs[i] == 0`, 'return i'))
    // ...also of as many variables, whose bounds are one map: counted, as a
    // copy of it at each && is quadratic
    const sets = (count: number) => {
      const names = Array.from({ length: count }, (_, i) => `x${i}`)
      const source = `${PRELUDE}func f(i: u32) {\n${names.map((x) => `let ${x} = i`).join('\n')}\nassert ${names.map((x) => `${x} < n`).join(' && ')}\nxs[x0] = 1\nxs[x${count - 1}] = 1\n}`
      const module = parse(source).module!
      const set = Map.prototype.set
      let calls = 0
      Map.prototype.set = function (...args: [unknown, unknown]) { calls++; return set.apply(this, args) }
      try { expect(typecheck(module, { source }).errors).toEqual([]) } finally { Map.prototype.set = set }
      return calls
    }
    expect(sets(1000) / sets(500)).toBeLessThan(2.2)
  }, 30_000)
})

describe('each part of a variable is a variable (#641)', () => {
  const start = (...lines: string[]) => ten('x: u32, z: u32', ...lines)

  test('a let gives a part its range up to its first assignment, and any value after', () => {
    for (const [value, part] of [['(x % 10, z)', 't.0'], ['(z, x % 10)', 't.1'], ['(a: x % 10, b: z)', 't.a'], ['(a: x % 10, b: z)', 't.0'], ['[x % 10, 3]', 't[0]'], ['((z, x % 10), z)', 't.0.1'],
      ['(z, [x % 4, x % 10])', 't.1[1]'], ['[(x % 10, z), (x % 3, z)]', 't[1].0'], ['[x % 10; 3]', 't[2]'], ['two(x)', 't.0'], ['if z > 1 { (x % 10, z) } else { (x % 4, 2) }', 't.0']]) {
      const two = 'func two(x: u32) -> (u32#10, u32) => (x % 10, 1)\n'
      ok(two + start(`let t = ${value}`, `return ${part}`))
      plain(two + start(`let t = ${value}`, `${part} = z`, `return ${part}`))
      plain(two + start(`let t = ${value}`, `${part} += 1`, `return ${part}`))
      plain(two + start(`let t = ${value}`, `t = t`, `return ${part}`))
    }
    ok(start('let (t, u) = ((x % 10, z), z)', 't.1 = u', 'return t.0'))
    plain(start('let (t, u) = ((x % 10, z), z)', 't.0 = u', 'return t.0'))
    // A plain type written narrows the same, as of a number
    ok(start('let t: (u32, u32) = (x % 10, z)', 'return t.0'))
    plain(start('let t: (u32, u32) = (x % 10, z)', 't.0 = z', 'return t.0'))
    ok(start('let t: (a: u32, b: [2]u32) = (b: [z, x % 10], a: x % 3)', 'return min(t.a + 7, t.b[1])'))
    ok(start('let t = [z, x % 10]', 'return t[1]'))
    plain(start('let t = [z, x % 10]', 'return t[0]'))
    ok('func f(x: u32, y: u32#5, w: u32#6, z: u32) -> u32 {\n  let t = [y + w]\n  t[0] = z\n  return t[0]\n}')
  })

  test('the parts are apart, and one part however it is written', () => {
    ok(start('let t = (a: x % 10, b: z)', 't.b = 50', 'return t.a'))
    ok(start('let t = ((x % 10, z), z)', 't.0.1 = 50', 't.1 = 50', 'return t.0.0'))
    plain(start('let t = (a: x % 10, b: z)', 't.0 = 50', 'return t.a'))
    plain(start('let t = (a: x % 10, b: z)', 't.a = 50', 'return t.0'))
    plain(start('let t = ((x % 10, z), z)', 't.0 = (50, 50)', 'return t.0.0'))
    plain(`def zero = 0\n${start('let t = [x % 10, z]', 't[zero] = 50', 'return t[0]')}`)
    plain(start('let t = [x % 10, z]', 't[1 - 1] = 50', 'return t[0]'))
    plain(start('let t = [[x % 10], [z]]', 't[1 - 1][0] = 50', 'return t[0][0]'))
  })

  test('written anywhere the code goes before the read', () => {
    const t = 'let t = (x % 10, z)'
    plain(start(t, 'if z > 1 { t.0 = 50 }', 'return t.0'))
    plain(start(t, '(t, _) = ((50, 50), 1)', 'return t.0'))
    plain(start(t, 'func put() { t.0 = 50 }', 'put()', 'return t.0'))
    plain(start(t, 'func put() { t = (50, 50) }', 'put()', 'return t.0'))
    ok(start(t, 'func put() { t.1 = 50 }', 'put()', 'return t.0'))
    ok(start(t, 'func put() { t.1 = 50 }', 'func twice() { put()  put() }', 'loop {', 'twice()', 'return t.0 when z == 1', '}'))
    plain(start(t, 'func put() { t.0 = 50 }', 'func twice() { t.1 = 3  put() }', 'loop {', 'return t.0 when z == 1', 'twice()', '}'))
    plain(start('let t = ((x % 10, 1), z)', 'func put() { t.0 = (50, 50) }', 'if z > 1 { func all() { put() }  all() }', 'return t.0.0'))
    plain(start(t, 'func put() -> bool { t.0 = 50  return true }', 'return t.0 when put()', 'return 0'))
    plain(start(t, 'loop {', 'return t.0 when z == 1', 't.0 = 50', '}'))
    ok(start(t, 'loop {', 'return t.0 when z == 1', 't.1 = 50', '}'))
    expect(errs(`func keep(v: u32) {}\nfunc f(x: u32) {\n  ${t.replace('z', '1')}\n  defer keep(xs[t.0])\n  t.0 = 50\n}`).length).toBe(1)
    ok(`func keep(v: u32) {}\nfunc f(x: u32) {\n  ${t.replace('z', '1')}\n  defer keep(xs[t.0])\n  t.1 = 50\n}`)
    // ...in the value assigned it is read before
    ok(start(t, 't.0 = xs[t.0]', 'return 0'))
  })

  test('a type that is written, or named, keeps its ranges', () => {
    const r = 'type R = (n: u32#10, m: u32)\nfunc make() -> R => R(1, 2)\n'
    for (const value of ['t: (u32#10, u32) = (x % 10, z)', 't: R = (x % 10, z)', 't = R(x % 10, z)', 't = R(n: x % 10, m: z)', 't = make()']) {
      ok(`${r}${start(`let ${value}`, 't.0 = z % 10', 'return t.0')}`)
      expect(errs(`${r}${start(`let ${value}`, 't.0 = z', 'return 0')}`)).toEqual(['cannot assign u32 to u32#10'])
    }
    expect(errs(`${r}${start('let t = [make(), make()]', 't[1].n = z', 'return 0')}`)).toEqual(['cannot assign u32 to u32#10'])
  })

  test('a constructor gives its parts the ranges of its arguments', () => {
    const p = 'type P = (a: u32, b: u32)\n'
    ok(p + start('let p = P(x % 10, z)', 'return p.a'))
    ok(p + start('let p = P(b: x % 10, a: z)', 'return p.b'))
    plain(p + start('let p = P(b: x % 10, a: z)', 'return p.a'))
    plain(p + start('let p = P(x % 10, z)', 'p.0 = z', 'return p.a'))
    ok(`func V(comptime T: type) -> type => (a: T, b: u32)\n${start('let p = V(u32)(x % 10, z)', 'return p.a')}`)
  })

  test('the type that would keep a range an assignment ends is said, where it fits', () => {
    const read = "runtime index on *mut [10]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"
    const use = (...lines: string[]) => errs(`func f(x: u32, n: u32) -> u32 {\n  ${lines.join('\n  ')}\n}`)
    const ring = 'let c = (head: x & 7, count: n)'
    const hint = (place: string, written: string) => `${read}: assigning '${place}' ends its initial range: write let c: ${written} = ... to keep it`
    expect(use(ring, 'c.head = (c.head + 1) & 7', 'return xs[c.head]')).toEqual([hint('c.head', '(head: u32#8, count: u32)')])
    expect(use('let c = [x & 7, n & 7]', 'c[1] = x & 3', 'return xs[c[1]]')).toEqual([hint('c[1]', '[2]u32#8')])
    expect(use('let c = ((x & 7, n), n)', 'c.0.0 = n & 7', 'return xs[c.0.0]')).toEqual([hint('c.0.0', '((u32#8, u32), u32)')])
    // Where one wouldn't fit, none is written out (#574)
    const rule = `${read}: assigning 'c.head' ends its initial range, u32#8: a let with that range in its type keeps it, and is assigned only values in it`
    expect(use(ring, 'c.head = n', 'return xs[c.head]')).toEqual([rule])
    expect(use(ring, 'c.head += 1', 'return xs[c.head]')).toEqual([rule])
    expect(use(ring, 'c.head = n & 7', 'c.head = n', 'return xs[c.head]')).toEqual([rule])
  })

  test('a comparison narrows a part', () => {
    const r = 'type R = (n: u32, at: (u32, u32))\n'
    ok(`${r}${ten('r: R', 'assert r.n < 10', 'return r.n')}`)
    ok(`${r}${ten('r: R', 'assert r.at.1 < n && xs[r.at.1] == 0', 'return r.at.1')}`)
    ok(`${r}${ten('r: R', 'return 0 when r.n >= 10', 'r.at = (50, 50)', 'return r.n')}`)
    plain(`${r}${ten('r: R', 'assert r.n < 10', 'r.n += 1', 'return r.n')}`)
    plain(`${r}${ten('r: R, q: R', 'assert r.n < 10', 'r = q', 'return r.n')}`)
    plain(`${r}${ten('r: R, q: R', 'assert r.n < 10', 'return q.n')}`)
    plain(`${r}${ten('r: R', 'assert r.at.0 < 10', 'return r.at.1')}`)
    ok(ten('s: []u32', 'assert s.len <= 9', 'return s.len'))
    plain(ten('s: []u32, q: []u32', 'assert s.len <= 9', 's = q', 'return s.len'))
    plain(ten('s: []u32', 'assert s.len <= 9', 's = s[..] ', 'return s.len'))
    ok(ten('v: [3]u32', 'assert v[1] < n', 'v[0] = 50', 'return v[1]'))
    // A variable of the same name declared inside is another
    plain(`${r}${ten('r: R', 'assert r.n < 10', 'func h(q: R) -> u32#10 => q.n', 'return h(r)')}`)
  })

  test('a value with ranged parts is one with the plain parts, read or copied whole', () => {
    const fs = 'func pair(p: (u32, u32)) {}\nfunc vals(p: [2]u32) {}\nfunc ranged(p: (u32#10, u32)) {}\n'
    ok(`${fs}func f(x: u32) {\n  let t = (x % 10, 1:u32)\n  pair(t)\n  ranged(t)\n  let v = [x % 10, x % 4]\n  vals(v)\n}`)
    expect(errs(`${fs}func f(x: u32) {\n  let t = (x % 10, 1:u32)\n  t.0 = x\n  ranged(t)\n}`).length).toBe(1)
    ok(start('let t = (x % 10, z)', 'let u = t', 't.0 = z', 'return u.0'))
    plain(start('let t = (x % 10, z)', 't.0 = z', 'let u = t', 'return u.0'))
    ok(start('let t = [x % 10, x % 4]', 'let u = t', 'return u[1]'))
    plain(start('let t = [x % 10, x % 4]', 't[0] = z', 'let u = t', 'return u[1]'))
    // Nothing else of a value is converted
    expect(errs('func pair(p: (u32, u32)) {}\nfunc f(x: u8) {\n  let t = (x % 10, 1:u32)\n  pair(t)\n}').length).toBe(1)
    // What is in memory keeps its bytes, and is only read as the plain type
    ok('func f(x: u32) -> u32 {\n  let t = &[x % 10, x % 4]\n  let q: *[2]u32 = t\n  return q[0]\n}')
    expect(errs('data t: *mut [2]u32#4 = mut [0; 2]\nfunc f() { let q: *mut [2]u32 = t }').length).toBe(1)
  })

  test('a type argument is without them, so one instance serves', () => {
    const id = 'func id(comptime T: type, x: T) -> T => x\n'
    const calls = (first: string) => watOfSource(`${id}export func f(a: u32#5, b: u32#6, z: u32) -> u32 => id(${first})[0] + id([z])[0]`)
    expect(calls('[a + b]').match(/\(func \$id/g)?.length).toBe(1)
    expect(calls('[a + b]').length).toBe(calls('[a ^ b]').length)
    ok(`func sum(comptime T: int, p: *[2]T) -> T => p[0] + p[1]\nfunc f(x: u32) -> u32 {\n  let t = &[x % 10, x % 4]\n  return sum(t)\n}`)
  })
})

describe('a proven index is taken by if let and ?? with nothing to test (#641)', () => {
  const body = (text: string) => `export memory\ndata xs = [1:u32; 10]\ndata names: [][]u8 = ["ab", "c"]\nexport func f(i: u32, n: u32#11) -> u32 {\n  ${text}\n}`
  const PROOFS: [before: string, index: string][] = [['assert i < n', 'i'], ['assert i < 10', 'i'], ['', 'i % 10'], ['', '3'], ['let k: u32#4 = i & 3', 'k'], ['let t = (i & 7, 1)', 't.0']]

  test('whatever proves it: the element, its address, and a variable that holds it', async () => {
    const USES = ['if let p = &xs[@] { return p.* }\nreturn 0', 'if let v = xs[@] { return v }\nreturn 0', 'return xs[@] ?? 0', 'return ((&xs[@]) ?? &0).*', 'return if let v = xs[@] { v } else { 7 }',
      'let p = &xs[@]\nif let q = p { return q.* }\nreturn 0', 'if i > 90 { return 1 } elif let v = xs[@] { return v } else { return 4 }', 'if (&xs[@]) == none { return 9 }\nreturn 1']
    for (const [before, index] of PROOFS) {
      for (const use of USES) {
        const source = body(`${before}\n${use.replace('@', index)}`)
        const wat = watOfSource(source)
        expect({ source, test: /i32\.lt_u \(local\.get \$__|__iflet_idx|__coal_idx_\d+\)\s*\(i32\.const 10/.test(wat.replace(/\(local \$\S+ i32\)/g, '')) }).toEqual({ source, test: false })
        const { instance } = await WebAssembly.instantiate(await wasmOfSource(source) as BufferSource) as unknown as WebAssembly.WebAssemblyInstantiatedSource
        expect((instance.exports.f as (i: number, n: number) => number)(1, 4)).toBe(1)
      }
    }
    expect(watOfSource(body('return xs[i % 10] ?? 0'))).toBe(watOfSource(body('return xs[i % 10]')))
  }, 60_000)

  test('one that is not proven is tested as before, and what holds no index is refused', () => {
    expect(watOfSource(body('if let p = &xs[i] { return p.* }\nreturn 0'))).toContain('(i32.lt_u')
    expect(watOfSource(body('assert i < n\ni += 1\nreturn xs[i] ?? 0'))).toContain('(if (result i32) (i32.lt_u')
    expect(errs('func f(i: u32) -> u32 => i ?? 1')).toEqual(['?? requires an optional expression or bounds-checked index'])
    expect(errs('func f() -> u32 {\n  let v = xs[3]\n  return v ?? 1\n}')).toEqual(['?? requires an optional expression or bounds-checked index'])
    expect(errs('func f(p: (u32, u32)) -> u32 {\n  if let q = p { return q.0 }\n  return 0\n}')).toEqual(['if let requires an optional expression or bounds-checked index'])
    expect(errs('func f(i: u32) -> bool => i == none')).toEqual(["'==' cannot be applied to u32 and none: u32 is no optional, and is never none"])
    // An index that is never checked is not one to check, nor its address
    for (const value of ['p[1]', '&p[1]']) expect(errs(`func f(p: [*]u32) {\n  if let q = ${value} { }\n}`)).toEqual(['if let has nothing to check here: [*]u32 has no length, so its index is never checked — index it directly'])
  })

  test('a plain pointer or slice is taken wherever it comes from, and only what runs is computed', async () => {
    const run = async (text: string) => {
      const source = `export memory
data buf = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
global calls: u32 = 0
func next() -> *u8 { calls += 1  return &buf[1] }
func more() -> []u8 { calls += 1  return buf[..2] }
func spare() -> *u8 { calls += 10  return &buf[2] }
export func f(i: u32, n: u32#13) -> u32 {\n  ${text}\n}`
      const { instance } = await WebAssembly.instantiate(await wasmOfSource(source) as BufferSource) as unknown as WebAssembly.WebAssemblyInstantiatedSource
      return (instance.exports.f as (i: number, n: number) => number)(3, 4)
    }
    const guard = 'return 0 when i >= n\n'
    expect(await run(`${guard}let t = (&buf[i], n)\nif let p = t.0 { return p.* }\nreturn 99`)).toBe(4)
    expect(await run(`${guard}let (p, m) = (&buf[i], n)\nif let q = p { return q.* }\nreturn 99`)).toBe(4)
    expect(await run(`${guard}let p = if n > 3 { &buf[i] } else { &buf[0] }\nif let q = p { return q.* }\nreturn 99`)).toBe(4)
    expect(await run('return 0 when i > n\nlet t = (buf[..i], n)\nreturn (t.0 ?? "").len')).toBe(3)
    expect(await run('let p: *u8 = &buf[3]\nif let q = p { return q.* } else { return 7 }')).toBe(4)
    expect(await run('if i > 90 { return 1 } elif let q = next() { return q.* + calls } else { return 9 }')).toBe(3)
    expect(await run('let q = next() ?? spare()\nreturn q.* + calls')).toBe(3)
    expect(await run('if next() == none { return 50 }\nreturn calls')).toBe(1)
    expect(await run('let b = none != more()\nreturn if b { calls } else { 99 }')).toBe(1)
    expect(errs('func f(p: *u32) -> u32 => (p ?? "ab").*').length).toBe(1)
    const fold = (c: string) => watOfSource(`data b = [1:u8]\nexport func f(p: *u8) -> bool => ${c}`)
    expect(fold('p == none')).toBe(fold('false'))
    expect(fold('p != none')).toBe(fold('true'))
  })
})

describe('a sum or a product of ranged values has its range (#641)', () => {
  test('where it cannot wrap', () => {
    ok('data kinds = [7:u8; 38]\nfunc pick(row: u32#5, k: u32#6) -> u8 => kinds[row * 8 + k]')
    expect(errs('data kinds = [7:u8; 37]\nfunc pick(row: u32#5, k: u32#6) -> u8 => kinds[row * 8 + k]')).toEqual(['index type u32#38 may exceed *[37]u8 bounds (max index 37 >= 37) — narrow the index range to fit, or use \'??\''])
    ok(ten('a: u32#5, b: u32#6', 'return a + b'))
    ok(ten('a: u32#4, b: u32#4', 'return a * b'))
    ok(ten('a: u32#1, b: u32', 'return a * (b % 100)'))
    plain(ten('a: u32#6, b: u32#6', 'return a + b'), 'u32#11')
    plain(ten('a: u32#5, b: u32#4', 'return a * b'), 'u32#13')
    // Of two widths, computed in the wider
    ok('func f(a: u8#200, b: u32#200) -> u32#399 => a + b')
    ok('type Slot = u32#4\nfunc f(a: Slot, b: Slot) -> u32#10 => a * b')
  })

  test('nothing where it may wrap, or a side has no range', () => {
    expect(errs('func f(a: u8#200, b: u8#58) -> u8#200 => a + b')).toEqual(['cannot assign u8 to u8#200'])
    expect(errs('func f(a: u8#200, b: u8#57) -> u8#200 => a + b')).toEqual(['cannot assign u8 to u8#200'])
    expect(errs('func f(a: u8#200, b: u8#56) -> u8#200 => a + b')).toEqual(['cannot assign u8#255 to u8#200'])
    expect(errs('func f(a: u8#17, b: u8#17) -> u8#200 => a * b')).toEqual(['cannot assign u8 to u8#200'])
    plain(ten('a: u32#65537, b: u32#65537', 'return a * b'))
    // 65535 * 65537 is the largest u32, and 65535 * 65536 is below it
    plain(ten('a: u32#65536, b: u32#65538', 'return a * b'))
    plain(ten('a: u32#65536, b: u32#65537', 'return a * b'), 'u32#4294901761')
    plain(ten('a: u32#4294967295, b: u32#3', 'return a + b'))
    plain(ten('a: u32#4, b: u32', 'return a + b'))
    for (const op of ['-', '|', '^', '<<']) plain(ten('a: u32#4, b: u32#4', `return a ${op} b`))
    expect(errs('func f(a: i32, b: i32) -> u32#10 => (a + b) as u32')).toEqual(['cannot assign u32 to u32#10'])
  })

  test('a remainder is below a ranged divisor, and no more than what is divided', () => {
    ok(ten('i: u32, m: u32#11', 'return i % m'))
    ok(ten('i: u32, m: u32#11', 'return (i + 1) % m'))
    plain(ten('i: u32, m: u32#12', 'return i % m'), 'u32#11')
    plain(ten('i: u32, m: u32', 'return i % m'))
    ok(ten('i: u32#10, m: u32', 'return i % m'))
    ok(ten('i: u32#10, m: u32#99', 'return i % m'))
    plain(ten('i: u32#99, m: u32#12', 'return i % m'), 'u32#11')
    // (and of a constant, with a type or none)
    for (const k of ['17', '17:u32', 'k17']) ok(`def k17 = 17:u32\n${ten('m: u32#11', `return ${k} % m`)}`)
    // (what is divided keeps its own, whatever it is divided by)
    for (const op of ['%', '/']) {
      ok(ten('i: u32#10, b: bool', `return i ${op} (if b { 1 } else { 2 })`))
      ok(ten('', `let k = 9:u32 ${op} 100`, 'return k'))
    }
    // A divisor that is only 0 traps, and a signed one gives nothing
    plain(ten('i: u32, m: u32#1', 'return i % m'))
    expect(errs(ten('i: i32, m: i32', 'return i % m'))).toEqual(['cannot assign i32 to u32#10'])
    // Of two widths, by the value
    ok('func f(i: u64, m: u32#11) -> u64#10 => i % m')
    ok('func f(i: u8, m: u32#11) -> u8#10 => i % m')
    ok('func f(j: u32#5) {\n  let i: u32#10 = 3\n  i %= j\n  i /= j\n}')
  })

  test('a quotient is no more than what is divided', () => {
    ok(ten('i: u32#40, m: u32', 'return i / 4'))
    plain(ten('i: u32#41, m: u32', 'return i / 4'), 'u32#11')
    ok(ten('i: u32#40', 'return i / 4:u32'))
    ok(ten('i: u32#10, m: u32', 'return i / m'))
    ok(ten('i: u32', 'return i / 0x1999999a'))
    plain(ten('i: u32', 'return i / 0x19999999'), 'u32#11')
    plain(ten('i: u32, m: u32#10', 'return m / 1 + i / m'))
    // The constant on the left is divided by 1 or more
    plain(ten('m: u32#4', 'return 40 / m'), 'u32#41')
    for (const by of ['9 / m', '9 % m', '9:u32 / m', '9:u32 % m']) ok(ten('m: u32', `return ${by}`))
    plain(ten('m: u32#99', 'return 10 % m'), 'u32#11')
    ok('func f(i: u8) -> u8#26 => i / 10')
    expect(errs(ten('i: i32', 'return i / 100'))).toEqual(['cannot assign i32 to u32#10'])
  })

  test('the range of a remainder and of a quotient is exactly the most each gives', () => {
    // (the range the error names, or 1 past the largest where there is none)
    const range = (x: string, m: string, value: string) => {
      const [error] = errs(`func f(x: ${x}, m: ${m}) -> u32#1 => ${value}`)
      return error ? Number(/^cannot assign u32#(\d+) to/.exec(error)?.[1] ?? 2 ** 32) : 1
    }
    const most = (n: number, ms: number[], of: (x: number, m: number) => number) =>
      1 + Math.max(...ms.flatMap((m) => Array.from({ length: n }, (_, x) => of(x, m))))
    for (let n = 1; n <= 9; n++) {
      for (let m = 1; m <= 9; m++) {
        const below = Array.from({ length: m }, (_, i) => i).filter((i) => i > 0)
        const got = ['x % m', 'x / m', `x % ${m}`, `x / ${m}`].map((value) => range(`u32#${n}`, `u32#${m}`, value))
        // A divisor that can only be 0 traps, and x is all that is known
        const by = (of: (x: number, m: number) => number) => (m === 1 ? n : most(n, below, of))
        const want = [by((x, k) => x % k), by((x, k) => Math.floor(x / k)), most(n, [m], (x, k) => x % k), most(n, [m], (x, k) => Math.floor(x / k))]
        expect({ n, m, got }).toEqual({ n, m, got: want })
        if (m > 1) expect(range('u32', `u32#${m}`, 'x % m')).toBe(m - 1)
      }
    }
  })

  test('a difference that a comparison says does not wrap', () => {
    // Less a constant, by the constant
    ok(ten('i: u32#11', 'assert i > 0', 'return i - 1'))
    ok(ten('i: u32#13', 'return 0 when i < 3', 'return i - 3'))
    ok(ten('i: u32#13', 'return 0 when i < 3', 'return i - 3:u32'))
    plain(ten('i: u32#14', 'return 0 when i < 3', 'return i - 3'), 'u32#11')
    ok(ten('i: u32, m: u32', 'assert i >= 5 && i < 15', 'return i - 5'))
    // Less a value, what it is taken from
    ok(ten('i: u32#10, m: u32', 'assert m <= i', 'return i - m'))
    ok(ten('i: u32#10, m: u32#3', 'assert i > 2', 'return i - m'))
    plain(ten('i: u32#11, m: u32', 'assert m <= i', 'return i - m'), 'u32#11')
    // Not where it may wrap, or a write has come between
    for (const lines of [['return i - 1'], ['assert i > 0', 'return i - 2'], ['assert i > 0', 'i = m % 3', 'return i - 1'], ['assert i <= m', 'return i - m'], ['assert m <= i', 'm = 9', 'return i - m'], ['if i > 0 { }', 'return i - 1']]) {
      plain(ten('i: u32#10, m: u32', ...lines))
    }
    plain(ten('i: u32, m: u32', 'assert m <= i', 'return i - m'))
    expect(errs(ten('i: i32, m: i32', 'assert m <= i', 'return i - m'))).toEqual(['cannot assign i32 to u32#10'])
    ok('func f(i: u8#11) -> u8#10 {\n  assert i > 0\n  return i - 1\n}')
    // Known by another name, and with the constant's own range the wider
    ok(ten('i: u32#11', 'let m = i', 'assert m > 0', 'return i - 1'))
    ok('func f(i: u32#32) -> u32#32 => 31:u32#100 - i')
    ok(ten('i: u32#10', 'return i - 0'))
    // One that never runs has one value at least
    ok('func f(i: u32#3) -> u32#1 {\n  assert i > 5\n  return i - 5\n}')
    // Written with the assignment
    ok('func f(i: u32#10) { if i > 0 { i -= 1 } }')
    ok('func f(i: u32#10, m: u32) { if i >= m { i -= m } }')
    ok('type R = (n: u32#10)\nfunc f(p: *mut R) { while p.n > 0 { p.n -= 1 } }')
    expect(errs('func f(i: u32#10) { if i > 0 { i -= 2 } }')).toEqual(["cannot assign u32 to u32#10 (the result of '-=')"])
    // (the value is read before what is assigned is written)
    expect(errs('func f(i: u32#10, m: u32#5) {\n  assert m <= i\n  m = 3\n  i -= m\n}')).toEqual(["cannot assign u32 to u32#10 (the result of '-=')"])
  })

  test('what is above another value is above 0', () => {
    for (const c of ['i < n', 'n > i', '!(i >= n)', 'g < n', 'next() < n', 'i * j < n']) {
      const f = (value: string) => `func next() -> u32 => 1\nfunc f(i: u32, j: u32, n: u32#11) -> u32 {\n  assert ${c}\n  return xs[${value}]\n}`
      ok(f('n - 1'))
      expect(errs(f('n - 2')).length).toBe(1)
    }
    for (const c of ['i <= n', 'i != n', 'n < i', 's < b']) {
      expect(errs(`func f(i: u32, s: i32, b: u8#11, n: u32#11) -> u32 {\n  assert ${c}\n  return xs[${c === 's < b' ? 'b as u32' : 'n'} - 1]\n}`).length).toBe(1)
    }
    ok('func f(s: []u32, i: u32) -> u32 {\n  return 0 when i >= s.len\n  return s[s.len - 1]\n}')
    ok('func f(n: u32#11) { for _ in n { xs[n - 1] = 1 } }')
    ok('func f(s: []mut u32) { for i, x in s { s[s.len - 1] = i } }')
    expect(errs('func f(n: u32#11) { for _ in n { }  xs[n - 1] = 1 }').length).toBe(1)
    for (const f of ['func f(n: u32#12) { for _ in n { xs[n - 2] = 1 } }', 'func f(s: []mut u32) { for i, x in s { s[s.len - 2] = i } }', 'func f(n: u32#11) { for _ in n { n = 0  xs[n - 1] = 1 } }']) expect(errs(f).length).toBe(1)
  })

  test('an assignment of one, as the operator written out', () => {
    ok('func f(j: u32#2) {\n  let i: u32#10 = 3\n  i *= j\n  i = i * j\n}')
    expect(errs('func f(j: u32#3) {\n  let i: u32#10 = 3\n  i += j\n}')).toEqual(["cannot assign u32#12 to u32#10 (the result of '+=')"])
    ok('func f(j: u32#3) {\n  let i: u32#10 = 3\n  i -= j\n}')
    expect(errs('func f(i: u32#10, j: u32#3) {\n  i -= j\n}')).toEqual(["cannot assign u32 to u32#10 (the result of '-=')"])
    // x on the right of x = x op v is read with the range it has there
    for (const op of ['i += j', 'i = i + j', 'i *= 2', 'i *= j', 'i += 5']) ok(`func f(i: u32#10, j: u32#2) -> u32#10 {\n  assert i < 5\n  ${op}\n  return i\n}`)
    expect(errs('func f(i: u32#10, j: u32#2) {\n  assert i < 5\n  i += 5\n  i += j\n}')).toEqual(["cannot assign u32#11 to u32#10 (the result of '+=')"])
    ok('type R = (n: u32#10)\nfunc f(r: R) {\n  assert r.n < 5\n  r.n += 5\n}')
    // A let keeps it up to its first assignment, and takes any u32
    ok('func f(a: u32#5, b: u32#6) -> u32 {\n  let k = a + b\n  let v = xs[k]\n  k = 5000\n  return v + k\n}')
  })
})

describe('a place that a comparison does not narrow says so (#641)', () => {
  const row = 'type R = (n: u32, size: u32#20)\ndata row = mut R(0, 0)\n'
  const memory = (name: string, local: string) => `: a comparison doesn't narrow ${name}, a field in memory, since a call or a write through a pointer could change it: copy it to a local before the comparison${local && ` (let ${local} = ${name})`}, and compare that`
  const signed = (name: string, local = 'i') => `cannot assign i32 to u32#10: a comparison doesn't narrow ${name}, of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let ${local} = ${name.replace(/'/g, '')} as u32), and compare that with a u32`
  const write = 'writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])'
  const read = "runtime index on *mut [10]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"

  // Of an index, where what the comparison said has ended, that is all it says
  const ended = (name: string, line: number) => `. '${name}' and '10' were compared, but what is on line ${line} may write what is in memory: compare them again before this index`

  test('a field in memory', () => {
    // (an index is proven by what the comparison says, with no type of its own)
    ok(`${row}func f() { assert row.n < 10  xs[row.n] = 1 }`)
    ok(`${row}func f() -> u32 => if row.n < 10 { xs[row.n] } else { 0 }`)
    ok(`${row}func f(p: *R) -> u32 {\n  return 0 when p.size >= 10\n  return xs[p.size]\n}`)
    // a call may have changed it
    expect(errs(`${row}func k() { }\nfunc f() { assert row.n < 10  k()  xs[row.n] = 1 }`)).toEqual([write + ended('row.n', 8)])
    expect(errs(`${row}func k() { }\nfunc f() -> u32 => if row.n < 10 { k()  xs[row.n] } else { 0 }`)).toEqual([read + ended('row.n', 8)])
    expect(errs(`${row}func k() { }\nfunc f(p: *R) -> u32 {\n  return 0 when p.size >= 10\n  k()\n  return xs[p.size]\n}`)).toEqual([`index type u32#20 may exceed *mut [10]u32 bounds (max index 19 >= 10) — narrow the index range to fit, or use '??'${ended('p.size', 10)}`])
    expect(errs(`${row}func f() -> u32#10 {\n  assert row.n < 10\n  return row.n\n}`)).toEqual([`cannot assign u32 to u32#10${memory('row.n', 'i')}`])
    ok(`${row}func f() {\n  let i = row.n\n  assert i < 10\n  xs[i] = 1\n}`)
  })

  test('a global, and a field of one', () => {
    expect(errs('func f() { assert g < 10  xs[g] = 1 }')).toEqual([`${write}: a comparison doesn't narrow 'g', a global, since a call could change it: copy it to a local before the comparison (let i = g), and compare that`])
expect(errs(`${row}global h: R = (0, 0)\nfunc f() -> u32 {\n  assert h.n < 10\n  return xs[h.n]\n}`)).toEqual([`${read}: a comparison doesn't narrow h.n, part of a global, since a call could change it: copy it to a local before the comparison (let i = h.n), and compare that`])
  })

  test('the local it names is a new one, and a signed place is told what it is', () => {
    expect(errs('func f(i: u32, at: u32, copy: u32, copy2: u32) { assert g < 10  xs[g] = 1 }')).toEqual([`${write}: a comparison doesn't narrow 'g', a global, since a call could change it: copy it to a local before the comparison (let copy3 = g), and compare that`])
    expect(errs(`global s: i32 = 0\n${ten('', 'assert s < 10', 'return s')}`)).toEqual([signed("'s'")])
    expect(errs(`type S = (n: i32)\n${ten('p: *S', 'assert p.n < 10', 'return p.n')}`)).toEqual([signed('p.n')])
    // A variable and a part of one, up to its first assignment
    expect(errs(ten('s: i32', 'assert s < 10', 'return s'))).toEqual([signed("'s'")])
    expect(errs(ten('t: (a: i32, b: u32)', 'assert t.a < 10', 'return t.a'))).toEqual([signed('t.a')])
    expect(errs('func f(s: i32) { assert s < 10  xs[s] = 1 }')).toEqual([`${write}: ${signed("'s'").split(': ').slice(1).join(': ')}`])
    expect(errs(ten('s: i32', 'assert s < 10', 's = 100', 'return s'))).toEqual(['cannot assign i32 to u32#10'])
    expect(errs(ten('s: i32', 'assert s < 11', 'return s'))).toEqual(['cannot assign i32 to u32#10'])
    for (const type of ['i8', 'i16', 'i32', 'i64']) ok(ten(`s: ${type}`, `let i = s as u${type.slice(1)}`, 'assert i < 10', 'return i'))
    ok('func f(s: i32) { let i = s as u32  assert i < 10  xs[i] = 1 }')
  })

  test('nothing of a place written since, and no let where one may not fit', () => {
    const said = (body: string) => errs(`${row}global s: i32 = 0\nfunc k() { }\n${body}`)
    const stays = (body: string, message: string, place: string) => {
      const [error] = said(body)
      expect(error).toContain(`doesn't narrow ${place}`)
      expect(error).toContain(message)
      expect(error).not.toContain('(let')
    }
    // Written by name, through a pointer that may be to it, or by another index
    expect(said(ten('p: *mut [2]i32', 'assert p[0] < 10', 'p[0] = 100', 'return p[0]'))).toEqual(['cannot assign i32 to u32#10'])
    expect(said(ten('p: *[2]u32, q: *mut u32', 'assert p[0] < 10', 'q.* = 100', 'return p[0]'))).toEqual(['cannot assign u32 to u32#10'])
    expect(said(ten('p: *[2]u32, i: u32#2', 'assert p[i] < 10', 'i = 1', 'return p[i]'))).toEqual(['cannot assign u32 to u32#10'])
    expect(said(ten('', 'assert s < 10', 's = 100', 'return s'))).toEqual(['cannot assign i32 to u32#10'])
    expect(said(ten('p: *[2]u32', 'func put() { row.n = 1 }', 'assert p[0] < 10', 'return p[0]'))[0]).toContain('(let i = p[0])')
    // A call may have changed it
    stays(ten('', 'assert s < 10', 'k()', 'return s'), 'cast it to a u32 before the comparison, and', "'s'")
    stays(ten('p: *[2]u32', 'assert p[0] < 10', 'k()', 'return p[0]'), 'copy it to a local before the comparison, and', 'p[0]')
    // A let has no place before the comparison, or would read too early
    stays('func at(i: u32#10) -> u32 => xs[i]\nfunc f(p: *[2]u32) { while p[0] < 10 && at(p[0]) == 0 { } }', 'copy it to a local before the comparison, and', 'p[0]')
    stays(ten('p: *[2]u32, i: u32', 'assert i < 2 && p[i] < 10', 'return p[i]'), 'copy it to a local before the comparison, and', 'p[i]')
    // The name is one the function has nowhere, and a typed constant is one of the cast's type
    expect(said(ten('v: i32', 'assert v < 10:i32', 'let x: u32#10 = v', 'let i = 1', 'return x'))).toEqual([signed("'v'", 'at')])
  })

  test('an element in memory, and one of a global', () => {
    const element = (name: string, local: string) => memory(name, local).replace('a field', 'an element')
    ok('func f(ids: *[4]u32) -> u32 { assert ids[1] < 10  return xs[ids[1]] }')
    ok('func f(ids: [*]u32, i: u32) { assert ids[i] < 10  xs[ids[i]] = 1 }')
    ok('type R = (ids: [4]u32)\nfunc f(r: *R, k: u32#4) -> u32 => if r.ids[k] < 10 { xs[r.ids[k]] } else { 0 }')
    expect(errs(ten('ids: *[4]u32', 'assert ids[1] < 10', 'return ids[1]'))).toEqual([`cannot assign u32 to u32#10${element('ids[1]', 'i')}`])
    expect(errs(ten('ids: [*]u32, i: u32', 'assert ids[i] < 10', 'return ids[i]'))).toEqual([`cannot assign u32 to u32#10${element('ids[i]', 'at')}`])
    expect(errs(ten('ids: *[4]u32, q: *mut u32', 'assert ids[1] < 10', 'q.* = 99', 'let _ = xs[ids[1]]', 'return 0'))).toEqual([read + ended('ids[1]', 7)])
    expect(errs('global h: [2]u32 = [0, 0]\nfunc f() -> u32 { assert h[1] < 10  return xs[h[1]] }')).toEqual([`${read}: a comparison doesn't narrow h[1], part of a global, since a call could change it: copy it to a local before the comparison (let i = h[1]), and compare that`])
    expect(errs('func f(ids: *[4]u32) -> u32 { assert ids[1] < 10  return xs[ids[2]] }')).toEqual([read])
    ok('func f(ids: *[4]u32) -> u32 { let i = ids[1]  assert i < 10  return xs[i] }')
  })

  test('only where the comparison would have narrowed a variable enough', () => {
    expect(errs(`${row}func f() { xs[row.n] = 1 }`)).toEqual([write])
    expect(errs(`${row}func f() { assert row.n < 11  xs[row.n] = 1 }`)).toEqual([write])
    expect(errs(`${row}func f() { if row.n < 10 { }  xs[row.n] = 1 }`)).toEqual([write])
    // A local of the global's name is another place
    expect(errs('func f(c: bool) {\n  assert g < 10\n  xs[g as u32#10] = 1\n}\nfunc h(i: u32) { xs[i] = 1 }')).toEqual([write])
  })
})

// Random bodies of comparisons, writes, loops, nested functions, defers and
// early exits. Wherever the checker takes a variable as a u32#K the host is
// given it, and sees whether it is below K.
describe('every range proven in a random program holds when it runs', () => {
  const rng = (seed: number) => () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  // The parts of t, v, u and r, one of them by two names
  const PARTS = ['t.a', 't.0', 't.1', 'v[0]', 'v[1]', 'u.0.1', 'u.1', 'r.n']
  const BOUNDS = [1, 2, 3, 4, 5, 7, 9, 12, 16, 24]

  function program(seed: number): string {
    const random = rng(seed)
    const below = (k: number) => Math.floor(random() * k)
    const pick = <T>(list: readonly T[]): T => list[below(list.length)]
    const locals = ['i', 'j', 'k', 'i', 'j', 'k', ...PARTS]
    const start = () => pick(['i', 'j', 'k % 7', 'i % 3', 'j % 2 + 1', 'n'])
    const value = (): string => pick([() => pick(locals), () => String(below(14)), () => `${pick(locals)} + ${below(3)}`, () => `${pick(locals)} % 5`, () => 'n', () => 'p.n',
      () => `(${pick(locals)} % 4) * (${pick(locals)} % 3)`, () => `${pick(locals)} % 4 + n`, () => 'top()', () => 'w',
      () => `${pick(locals)} % (n + 1)`, () => `${pick(locals)} / 3`, () => `${pick(locals)} / (k % 3 + 1)`])()
    // Often a variable below something with a range, so that much is proven
    const ranged = () => pick(['n', 'p.n', 'w', '9', '12', 'top()', 'i', 'j', 'k', 'k % 5'])
    const compare = (): string => random() < 0.7 ? `${pick(locals)} ${pick(['<', '<=', '==', '<'])} ${ranged()}`
      : `${random() < 0.7 ? pick(locals) : value()} ${pick(['<', '<=', '>', '>=', '==', '!='])} ${value()}`
    const condition = (depth: number): string => {
      const r = random()
      if (depth === 0 || r < 0.45) return compare()
      if (r < 0.75) return `(${condition(depth - 1)} && ${condition(depth - 1)})`
      if (r < 0.88) return `(${condition(depth - 1)} || ${condition(depth - 1)})`
      if (r < 0.94) return `!(${condition(depth - 1)})`
      return pick(['put()', 'probe(i)', 'probe(j)'])
    }
    // A comparison that proves something of a variable, unless what is
    // written on the way to the variable's use undoes it
    const guard = (): [condition: string, name: string] => {
      const [name, count] = random() < 0.35 ? [pick(locals), pick(locals)] : random() < 0.5 ? ['i', 'j'] : random() < 0.5 ? ['j', 'k'] : ['k', 'i']
      const most = pick(['n', 'p.n', 'w', '9', '12', 'top()', 'k % 5 + n'])
      const chained = pick(['', '', ' && put()', ' && n != 4', ` && probe(${name})`])
      const first = pick([`${count} <= ${most}`, `${most} > ${count}`])
      return [pick([`${name} < ${most}`, `${most} >= ${name}`, `${first}${chained} && ${name} < ${count}`, `(${first}${chained}) && ${count} >= ${name}`, `!(${count} > 11 || ${name} >= ${count})${chained}`]), name]
    }
    const probe = () => `see${pick(BOUNDS)}(${random() < 0.8 ? pick(locals) : pick([`${pick(locals)} ${pick(['+', '*'])} ${pick(locals)}`, `${pick(locals)} ${pick(['%', '/', '-', '-'])} ${pick(['n', 'n', '2'])}`, `${pick(locals)} - ${pick(['1', '1', '3', pick(locals)])}`])})`
    const block = (depth: number, loop: boolean): string => `{\n${Array.from({ length: 1 + below(4) }, () => statement(depth, loop)).join('\n')}\n}`
    const statement = (depth: number, loop: boolean): string => {
      const r = random()
      if (r < 0.3) {
        const [c, name] = guard()
        const use = () => `${random() < 0.3 ? `${statement(0, loop)}\n` : ''}see1(${name})\nsee1(${name} ${pick(['+', '*'])} ${pick(locals)})\nsee1(${name} - ${pick(['1', '2', pick(locals)])})`
        return pick([() => `if ${c} {\n${use()}\n}`, () => `if !(${c}) { ${pick(['return', probe()])} } else {\n${use()}\n}`, () => `return when !(${c})\n${use()}`, () => `assert ${c}\n${use()}`, () => `if ${c} && probe(${name}) { ${use()} }`])()
      }
      if (r < 0.38) return probe()
      if (r < 0.46) return `${pick(locals)} ${pick(['=', '=', '+=', '*='])} ${value()}`
      if (r < 0.5) return `n = ${below(12)}`
      if (r < 0.53) return `p.n = ${below(12)}`
      if (r < 0.54) return pick([() => `t = (${value()}, ${value()})`, () => `t = t`, () => `v = [${value().replace('w', 'n')}, ${pick(locals)}]`, () => `u.0 = (${value()}, t.0)`, () => `(t, _) = ((${value()}, v[0]), 1)`, () => `u = (t, ${value()})`, () => `r = S(${value()})`])()
      if (r < 0.55) return pick(['if true { let c = t\nsee1(c.0)\nsee1(c.a) }', 'if true { let c = v\nsee1(c[0])\nsee1(c[1]) }', 'if true { let (c, e) = u\nsee1(c.1)\nsee1(e) }'])
      if (r < 0.56) { const most = 1 + below(11); return `assert h < ${most}\nh += ${pick(locals)} % ${13 - most}\nsee1(h)` }
      if (r < 0.58) return `(${pick(['i, j', 'j, k', 'k, i'])}) = (${value()}, ${value()})`
      if (r < 0.59) return `return when !(${condition(2)})\n${probe()}`
      if (r < 0.62) return `assert ${condition(2)}\n${probe()}`
      if (r < 0.64) return `return when ${condition(2)}`
      if (r < 0.67) return `return see${pick(BOUNDS)}(${pick(locals)}) when ${condition(1)}`
      if (r < 0.7) return 'put()'
      if (r < 0.73) return `defer ${probe()}`
      if (loop && r < 0.79) return `${pick(['break', 'continue'])} when ${condition(1)}`
      if (depth === 0) return probe()
      if (r < 0.86) return `for _ in 3 ${block(depth - 1, true)}`
      if (r < 0.9) return `do ${block(depth - 1, true).replace(/continue/g, 'break')}`
      const tail = pick([() => '', () => ` else ${block(depth - 1, loop)}`, () => ` elif ${condition(2)} ${block(depth - 1, loop)} else ${block(depth - 1, loop)}`])()
      return `if ${condition(2)} {\n${probe()}\n${probe()}\n${block(depth - 1, loop).slice(2)}${tail}`
    }
    return `export memory
import "host" "see" func see(k: u32, x: u32)
type R = (n: u32#12)
type S = (n: u32)
data p = mut R(3)
global n: u32#12 = 5
${BOUNDS.map((k) => `func see${k}(x: u32#${k}) { see(${k}, x) }`).join('\n')}
export func f(i: u32, j: u32, k: u32, w: u64#9) {
let t = (a: ${start()}, b: ${start()})
let v = [${start()}, ${start()}]
let u = ((${start()}, ${start()}), ${start()})
let r = S(${start()})
let h: u32#12 = j % 12
func put() -> bool { ${pick(locals)} = ${below(40)}  return ${pick(['true', 'false', 'j > 3'])} }
func top() -> u32#12 { ${random() < 0.5 ? `${pick(locals)} = ${below(40)}  ` : ''}return ${below(12)} }
func probe(x: u32#4) -> bool { see4(x)  ${random() < 0.3 ? 'j += 9  ' : ''}return x != 1 }
${Array.from({ length: 7 }, () => statement(2, false)).join('\n')}
}`
  }

  // Each call refused is given the range its argument has, or 0 where it has
  // none, until the checker takes all of them: what is left is the tightest
  // of the ranges it has proven. Null for a program refused for another reason.
  function accepted(source: string): string | null {
    for (;;) {
      const parsed = parse(source)
      if (parsed.errors.length > 0) throw new Error(`${parsed.errors[0].message}\n${source}`)
      const errors = typecheck(parsed.module!, { source }).errors
      if (errors.length === 0) return source
      for (const e of new Map(errors.map((e) => [e.offset, e])).values().toArray().sort((x, y) => y.offset - x.offset)) {
        const at = e.offset
        const call = /(?:see\d+|probe)\($/.exec(source.slice(0, at))
        if (!call) return null
        const has = BigInt(/cannot assign u32#(\d+) to/.exec(e.message)?.[1] ?? 1n << 32n)
        const wider = call[0] === 'probe(' ? undefined : BOUNDS.find((k) => BigInt(k) >= has)
        source = wider === undefined
          ? `${source.slice(0, at)}0${source.slice(source.indexOf(')', at))}`
          : `${source.slice(0, call.index)}see${wider}(${source.slice(at)}`
      }
    }
  }

  // (more of them, from another seed: NARROW_PROGRAMS=1000 NARROW_SEED=5000)
  const count = Number(process.env.NARROW_PROGRAMS ?? 100)
  test('random programs', async () => {
    const first = Number(process.env.NARROW_SEED ?? 1)
    let ran = 0
    let seen = 0
    for (let seed = first; seed < first + count; seed++) {
      const source = accepted(program(seed))
      if (source === null) continue
      const bytes = await wasmOfSource(source)
      const wrong: string[] = []
      const host = { see: (k: number, x: number) => { if (x >>> 0 !== 0) seen++; if (x >>> 0 >= k) wrong.push(`${x >>> 0} as a u32#${k}`) } }
      const { instance } = await WebAssembly.instantiate(bytes as BufferSource, { host }) as unknown as WebAssembly.WebAssemblyInstantiatedSource
      const f = instance.exports.f as (...args: (number | bigint)[]) => void
      const random = rng(seed * 7919)
      const value = () => [0, 1, 1, 2, 3, 4, 8, 11, 40, -1][Math.floor(random() * 10)]
      for (let run = 0; run < 30; run++) {
        const args = [value(), value(), value(), BigInt(Math.floor(random() * 9))]
        try { f(...args) } catch (e) { if (!(e instanceof WebAssembly.RuntimeError)) throw e }
      }
      if (wrong.length > 0) throw new Error(`seed ${seed}: ${wrong[0]}\n${source}`)
      ran++
    }
    expect(ran).toBeGreaterThan(count * 0.8)
    expect(seen).toBeGreaterThan(count * 20)
  }, 60_000 + count * 200)
})
