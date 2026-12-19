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
const plain = (body: string, name = 'u32') => expect({ body, errors: errs(body) }).toEqual({ body, errors: [`cannot assign ${name} to u32#10`] })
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
  }, 30_000)
})

describe('a sum or a product of ranged values has its range (#641)', () => {
  test('where it cannot wrap', () => {
    ok('data kinds = [7:u8; 38]\nfunc pick(row: u32#5, k: u32#6) -> u8 => kinds[row * 8 + k]')
    expect(errs('data kinds = [7:u8; 37]\nfunc pick(row: u32#5, k: u32#6) -> u8 => kinds[row * 8 + k]')).toEqual(['index type u32#38 may exceed *[37]u8 bounds (max index 37 >= 37) — narrow the index range to fit'])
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
    for (const op of ['-', '/', '|', '^', '<<']) plain(ten('a: u32#4, b: u32#4', `return a ${op} b`))
    expect(errs('func f(a: i32, b: i32) -> u32#10 => (a + b) as u32')).toEqual(['cannot assign u32 to u32#10'])
  })

  test('an assignment of one, as the operator written out', () => {
    ok('func f(j: u32#2) {\n  let i: u32#10 = 3\n  i *= j\n  i = i * j\n}')
    expect(errs('func f(j: u32#3) {\n  let i: u32#10 = 3\n  i += j\n}')).toEqual(["cannot assign u32#12 to u32#10 (the result of '+=')"])
    expect(errs('func f(j: u32#3) {\n  let i: u32#10 = 3\n  i -= j\n}')).toEqual(["cannot assign u32 to u32#10 (the result of '-=')"])
    // A let keeps it up to its first assignment, and takes any u32
    ok('func f(a: u32#5, b: u32#6) -> u32 {\n  let k = a + b\n  let v = xs[k]\n  k = 5000\n  return v + k\n}')
  })
})

describe('a place that a comparison does not narrow says so (#641)', () => {
  const row = 'type R = (n: u32, size: u32#20)\ndata row = mut R(0, 0)\n'
  const memory = (name: string, local: string) => `: a comparison doesn't narrow ${name}, a field in memory, since a call or a write through a pointer could change it: copy it to a local first (let ${local} = ${name}), and compare that`
  const write = 'writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])'
  const read = "runtime index on *mut [10]u32 requires 'if let' or '??' (no optional type for u32)"

  test('a field in memory', () => {
    expect(errs(`${row}func f() { assert row.n < 10  xs[row.n] = 1 }`)).toEqual([write + memory('row.n', 'i')])
    expect(errs(`${row}func f() -> u32 => if row.n < 10 { xs[row.n] } else { 0 }`)).toEqual([read + memory('row.n', 'i')])
    expect(errs(`${row}func f(p: *R) -> u32 {\n  return 0 when p.size >= 10\n  return xs[p.size]\n}`)).toEqual([`index type u32#20 may exceed *mut [10]u32 bounds (max index 19 >= 10) — narrow the index range to fit${memory('p.size', 'size')}`])
    expect(errs(`${row}func f() -> u32#10 {\n  assert row.n < 10\n  return row.n\n}`)).toEqual([`cannot assign u32 to u32#10${memory('row.n', 'i')}`])
    ok(`${row}func f() {\n  let i = row.n\n  assert i < 10\n  xs[i] = 1\n}`)
  })

  test('a global, and a field of a variable', () => {
    expect(errs('func f() { assert g < 10  xs[g] = 1 }')).toEqual([`${write}: a comparison doesn't narrow 'g', a global, since a call could change it: copy it to a local first (let i = g), and compare that`])
    expect(errs(`${row}func f(r: R) -> u32 {\n  assert r.n < 10\n  return xs[r.n]\n}`)).toEqual([`${read}: a comparison narrows a variable, and r.n is a field of one: copy it to a local first (let i = r.n), and compare that`])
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
  const BOUNDS = [1, 2, 3, 4, 5, 7, 9, 12, 16, 24]

  function program(seed: number): string {
    const random = rng(seed)
    const below = (k: number) => Math.floor(random() * k)
    const pick = <T>(list: readonly T[]): T => list[below(list.length)]
    const locals = ['i', 'j', 'k']
    const value = (): string => pick([() => pick(locals), () => String(below(14)), () => `${pick(locals)} + ${below(3)}`, () => `${pick(locals)} % 5`, () => 'n', () => 'p.n',
      () => `(${pick(locals)} % 4) * (${pick(locals)} % 3)`, () => `${pick(locals)} % 4 + n`, () => 'top()', () => 'w'])()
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
      const [name, count] = random() < 0.5 ? ['i', 'j'] : random() < 0.5 ? ['j', 'k'] : ['k', 'i']
      const most = pick(['n', 'p.n', 'w', '9', '12', 'top()', 'k % 5 + n'])
      const chained = pick(['', '', ' && put()', ' && n != 4', ` && probe(${name})`])
      const first = pick([`${count} <= ${most}`, `${most} > ${count}`])
      return [pick([`${name} < ${most}`, `${most} >= ${name}`, `${first}${chained} && ${name} < ${count}`, `(${first}${chained}) && ${count} >= ${name}`, `!(${count} > 11 || ${name} >= ${count})${chained}`]), name]
    }
    const probe = () => `see${pick(BOUNDS)}(${random() < 0.8 ? pick(locals) : `${pick(locals)} ${pick(['+', '*'])} ${pick(locals)}`})`
    const block = (depth: number, loop: boolean): string => `{\n${Array.from({ length: 1 + below(4) }, () => statement(depth, loop)).join('\n')}\n}`
    const statement = (depth: number, loop: boolean): string => {
      const r = random()
      if (r < 0.3) {
        const [c, name] = guard()
        const use = () => `${random() < 0.3 ? `${statement(0, loop)}\n` : ''}see1(${name})\nsee1(${name} ${pick(['+', '*'])} ${pick(locals)})`
        return pick([() => `if ${c} {\n${use()}\n}`, () => `if !(${c}) { ${pick(['return', probe()])} } else {\n${use()}\n}`, () => `return when !(${c})\n${use()}`, () => `assert ${c}\n${use()}`, () => `if ${c} && probe(${name}) { ${use()} }`])()
      }
      if (r < 0.38) return probe()
      if (r < 0.46) return `${pick(locals)} ${pick(['=', '=', '+=', '*='])} ${value()}`
      if (r < 0.5) return `n = ${below(12)}`
      if (r < 0.53) return `p.n = ${below(12)}`
      if (r < 0.56) return `(${pick(['i, j', 'j, k', 'k, i'])}) = (${value()}, ${value()})`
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
data p = mut R(3)
global n: u32#12 = 5
${BOUNDS.map((k) => `func see${k}(x: u32#${k}) { see(${k}, x) }`).join('\n')}
export func f(i: u32, j: u32, k: u32, w: u64#9) {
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
