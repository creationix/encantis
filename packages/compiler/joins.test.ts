// Values that join, as the elements of an array literal, the branches of an
// `if`, a value and its fallback or the operands of `max`, agree on one type
// and keep the larger of their bounds in it (2.2, 3.3, #649). The forms are
// listed by hand, and the last tests are random literals and joins, against
// the rule written out again here and what runs.
import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

function errorsOf(source: string): string[] {
  const parsed = parse(source)
  expect({ source, errors: parsed.errors }).toEqual({ source, errors: [] })
  return typecheck(parsed.module!, { source }).errors.map((e) => e.message)
}
async function valid(source: string): Promise<void> {
  expect({ source, errors: errorsOf(source) }).toEqual({ source, errors: [] })
  expect({ source, valid: WebAssembly.validate(await wasmOfSource(source) as BufferSource) }).toEqual({ source, valid: true })
}

const PARAMS = 'c: bool, j: u32, k: u32#5, r: u32#9, w: u64#9, b: u8, p: u64'
const body = (statements: string, before = '') => `${before}export func f(${PARAMS}) {\n  ${statements}\n}`

// What gives [x, y] for a [2]u32, in every place a literal is given
const PLACES: Record<string, (x: string, y: string) => string> = {
  let: (x, y) => body(`let v: [2]u32 = [${x}, ${y}]`),
  assignment: (x, y) => body(`let v: [2]u32 = [1, 2]\n  v = [${x}, ${y}]`),
  argument: (x, y) => body(`g([${x}, ${y}])`, 'func g(v: [2]u32) {}\n'),
  'expression body': (x, y) => `export func f(${PARAMS}) -> [2]u32 => [${x}, ${y}]`,
  return: (x, y) => `export func f(${PARAMS}) -> [2]u32 { return [${x}, ${y}] }`,
  field: (x, y) => body(`let v: S = (a: [${x}, ${y}])`, 'type S = (a: [2]u32)\n'),
  constructor: (x, y) => body(`let v = S([${x}, ${y}])`, 'type S = (a: [2]u32)\n'),
  global: (x, y) => body(`v = [${x}, ${y}]`, 'global v: [2]u32 = [1, 2]\n'),
  rows: (x, y) => body(`let v: [2][2]u32 = [[${x}, ${x}], [${y}, ${y}]]`),
  'repeated rows': (x, y) => body(`let v: [2][2]u32 = [[${x}; 2], [${y}; 2]]`),
  'in a tuple': (x, y) => body(`let v: ([2]u32, u8) = ([${x}, ${y}], 1)`),
  'of tuples': (x, y) => body(`let v: [2](u32, u32) = [(${x}, 1), (${y}, 2)]`),
  pointer: (x, y) => body(`let v: *[2]u32 = &[${x}, ${y}]`),
  slice: (x, y) => body(`let v: []u32 = &[${x}, ${y}]`),
  'many-pointer': (x, y) => body(`let v: [*]u32 = &[${x}, ${y}]`),
  'rows in memory': (x, y) => body(`let v: *[2][2]u32 = &[[${x}, ${x}], [${y}, ${y}]]`),
  'rows of a slice': (x, y) => body(`let v: [][2]u32 = &[[${x}, ${x}], [${y}, ${y}]]`),
  'tuples in memory': (x, y) => body(`let v: *[2](u32, u32) = &[(${x}, 1), (${y}, 2)]`),
  'a branch': (x, y) => body(`let v: [2]u32 = if c { [${x}, ${y}] } else { [1, 2] }`),
  'two branches': (x, y) => body(`let v: [2]u32 = if c { [${x}, ${x}] } else { [${y}, ${y}] }`),
  'branches of tuples': (x, y) => body(`let v: (u32, u32) = if c { (${x}, ${x}) } else { (${y}, ${y}) }`),
  fallback: (x, y) => body(`let v: *[2]u32 = m() ?? &[${x}, ${y}]`, 'func m() -> ?*[2]u32 => none\n'),
  'inline function': (x, y) => body('let v = g(w, j, p)', `inline func g(w: u64#9, j: u32, p: u64) -> [2]u32 => [${x}, ${y}]\n`),
  'generic call': (x, y) => body(`let v = g(u32, [${x}, ${y}])`, 'func g(comptime T: int, a: [2]T) -> [2]T => a\n'),
  'generic instance': (x, y) => body('let v = g(2, w, j, p)', `func g(comptime n: u32, w: u64#9, j: u32, p: u64) -> [n]u32 => [${x}, ${y}]\n`),
}

describe('the elements of an array literal keep the larger of their bounds (#649)', () => {
  for (const [place, given] of Object.entries(PLACES)) {
    test(place, async () => {
      // A u64#9 and a u32 agree on u64, and are below 2^32 in it
      for (const [x, y] of [['w', 'j'], ['j', 'w'], ['w', 'w'], ['w', '10'], ['j', '5:u64'], ['j & 3', 'b']]) await valid(given(x, place.startsWith('inline') || place === 'generic instance' ? y.replace('b', '3') : y))
      for (const source of [given('w', 'p'), given('p', 'j')]) {
        expect({ source, errors: errorsOf(source).filter((e) => !/cannot assign (\(?|\[2\])u64/.test(e)) }).toEqual({ source, errors: [] })
        expect(errorsOf(source).length).toBeGreaterThan(0)
      }
    })
  }
})

describe('every join keeps the larger of its bounds (#649)', () => {
  const one = (type: string, value: string, before = '') => errorsOf(body(`let v: ${type} = ${value}`, before))

  test('in registers', () => {
    for (const [type, value] of [
      ['[2]u8', '[j & 15, 255]'], ['[2]u8', '[r, b]'], ['[2]u32#8', '[j & 3, 5]'], ['[2]u32', '[w, 10]'], ['[2]u8', '[5:u32, b]'],
      ['u8', 'if c { j & 15 } else { 255 }'], ['u8', 'if c { r } elif b == 1 { 9:u64 } else { b }'], ['i8', 'if c { j & 15 } else { 127 }'],
      ['u8', 'if c { 5:u32 } else { 6:u32 }'], ['(u8, u32)', 'if c { (j & 15, w) } else { (255, j) }'], ['(u8, u8)', 'if c { (5:u32, 6:u32) } else { (7:u32, 8:u32) }'],
      ['u8', 'max(j & 15, 255)'], ['u32', 'max(w, j)'], ['u8', 'min(j, 255)'], ['u8', 'q[j] ?? 255'], ['u32', 'q[j] ?? w'], ['(u8, u8)', 't[j] ?? (255, 1)'],
    ]) {
      const tables = 'data q: []u32#16 = [1, 2]\ndata t: [](u32#16, u8) = [(1, 2)]\n'
      expect({ value, errors: one(type, value, tables) }).toEqual({ value, errors: [] })
    }
  })

  test('and no smaller one', () => {
    expect(one('u8', 'if c { j & 15 } else { 256 }')).toEqual(['cannot assign u32#257 to u8'])
    expect(one('i8', 'if c { j & 15 } else { 128 }')).toEqual(['cannot assign u32#129 to i8'])
    expect(one('u8', 'max(j & 15, j)')).toEqual(['cannot assign u32 to u8'])
    expect(one('u8', 'q[j] ?? j', 'data q: []u32#16 = [1, 2]\n')).toEqual(['cannot assign u32 to u8'])
    // Signed types and negative numbers have no range
    expect(one('u8', 'if c { j & 15 } else { -1 }').length).toBe(1)
    expect(one('i8', 'if c { 5:i32 } else { 6 }')).toEqual(['cannot assign i32 to i8'])
    // An operator computes in the type, and its result is any of it
    expect(one('u8', 'b + 5:u32')).toEqual(['cannot assign u32 to u8'])
    expect(one('u32', 'w + j')).toEqual(['cannot assign u64 to u32'])
  })

  test('a join proves an index', () => {
    const at = (index: string) => errorsOf(body(`let v = xs[${index}]`, 'data xs = [0:u32; 8]\n'))
    for (const index of ['if c { 7 } else { j & 7 }', 'max(j & 3, 7)', '[j & 3, 7][0]', 'if c { 2:u32 } else { 7:u32 }']) expect({ index, errors: at(index) }).toEqual({ index, errors: [] })
    for (const index of ['if c { 8 } else { j & 7 }', 'max(j & 3, 8)', '[j & 3, 8][0]']) expect({ index, errors: at(index).length }).toEqual({ index, errors: 1 })
  })

  test('a place that takes its type from its value keeps no bound of a join', async () => {
    // A variable is plain, with the range until it is assigned
    await valid(body('let v = if c { j & 15 } else { 255 }\n  v = j'))
    await valid(body('let v = [5:u32, 6]\n  v[0] = j\n  v = [j, j]'))
    await valid(body('let v = if c { (5:u32, 1) } else { (6:u32, 2) }\n  v.0 = j'))
    // So are a global, a data and a literal laid out, for good
    await valid(body('v = [j, j]', 'global v = [5:u32, 6]\n'))
    await valid(body('v = j', 'global v = max(5:u32, 6:u32)\n'))
    await valid(body('v[0] = j\n  g(v)', 'data v = mut [0:u32, max(5:u32, 6:u32)]\nfunc g(p: [*]u32) {}\n'))
    await valid(body('v[0][1] = j', 'data v = mut [[0:u32, 1], [2, 3]]\n'))
    await valid(body('let v = &[if c { j & 15 } else { 255 }, 1]\n  g(v)', 'func g(p: [*]u32) {}\n'))
  })

  test('nor any other range: it is of the plain type, whatever gave the value one (#678)', async () => {
    const before = 'type R = (a: u32#16, n: u8)\ndata t16 = [0:u8; 16]\ndata q16 = mut [3:u32#16; 16]\ndata d = [3:u32#4, 1]\ndata s = (n: 3:u32#4, k: 1)\nglobal g = 3:u32#4\nglobal h = [3:u32#4, 1]\n'
    const write = 'func write(p: *mut [2]u32) {}\nfunc read(p: *[2]u32) {}\n'
    // Every join gives the same type, and one place is as good as another
    for (const value of ['j & 15', 'q16[j] ?? 255', 'if c { j & 15 } else { 255 }', 'max(j & 15, 255)', '3:u32#4', 'r']) {
      await valid(body(`let v = &[${value}, 3]\n  v = &[j, j]\n  read(v)`, before + write))
    }
    await valid(body('g = j\n  h[1] = j\n  h = [j, j]\n  m[0] = j\n  write(m)', `${before}${write}data m = mut [3:u32#4, 1]\n`))
    // A type written keeps the range, that of a named struct's field too
    await valid(body('let v: *[2]u32#16 = &[j & 15, 3]\n  let s1 = &R(j & 15, 1)\n  let x = t16[v[0]] + t16[s1.a]', before))
    // An index into one that its value's range would have proven says so
    const refused = (index: string, hint: string, statement = '') => {
      const said = `runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })`
      expect({ index, errors: errorsOf(body(`${statement}let x = t16[${index}]`, before)) }).toEqual({ index, errors: [said + hint] })
    }
    const write1 = (name: string, type: string) => `: '${name}' has the plain type of its value; to keep the range, write its type, ${name}: ${type}`
    refused('v[0]', write1('v', '*[2]u32#16'), 'let v = &[j & 15, 3]\n  ')
    refused('v[k & 1]', write1('v', '*[2]u32#16'), 'let v = &[j & 15, 3]\n  ')
    refused('v.n', write1('v', '*(n: u32#4, k: i32)'), 'let v = &(n: j & 3, k: 1)\n  ')
    refused('d[0]', write1('d', '*[2]u32#4'))
    refused('s.n', write1('s', '*(n: u32#4, k: i32)'))
    refused('g', write1('g', 'u32#4'))
    refused('h[0]', write1('h', '[2]u32#4'))
    // (the value's range wouldn't have proven this one)
    refused('v[0]', '', 'let v = &[j & 31, 3]\n  ')
    // What it says to write is accepted
    const written = 'data d: *[2]u32#4 = [3, 1]\ndata s: *(n: u32#4, k: i32) = (n: 3, k: 1)\nglobal g: u32#4 = 3\nglobal h: [2]u32#4 = [3, 1]\ndata t16 = [0:u8; 16]\n'
    await valid(body('let v: *(n: u32#4, k: i32) = &(n: j & 3, k: 1)\n  let x = t16[v.n] + t16[d[0]] + t16[s.n] + t16[g] + t16[h[0]]', written))
  })

  test('an inferred type argument is plain', () => {
    const source = body('let v = g(if c { j & 15 } else { 255 })\n  let x = g(5:u32)\n  let y = h([j & 7, 9])', 'func g(comptime T: int, x: T) -> T => x + 1\nfunc h(comptime T: int, x: [2]T) -> T => x[0]\n')
    const result = typecheck(parse(source).module!, { source })
    expect(result.errors).toEqual([])
    expect(JSON.stringify([...result.calls.values()].map((call) => (call as { callee?: { name?: string } }).callee?.name))).not.toContain('#')
  })
})

describe('the rule holds alike in every form (#654)', () => {
  const tables = 'type R = (a: u32#16, n: u8)\ndata rs: []R = [(15, 2)]\ndata pairs: [][2]R = [[(1, 2), (3, 4)]]\ndata t16 = [0:u32; 16]\ndata t64 = [0:u32; 64]\ndata t256 = [0:u32; 256]\n'

  test('what is in an index is no part of the value of a place', async () => {
    for (const value of ['&[t16[max(k, 9)], 1]', '&(t16[if c { k } else { 9 }], 1)', '&[if c { t16[[k, 9][0]] } else { 1 }]']) await valid(body(`let v = ${value}`, tables))
  })

  test('each part of an array literal starts with its own range or the one its elements agreed on', async () => {
    await valid(body('let a = [j & 15, b]\n  let v = t16[a[0]] + t256[a[1]]', tables))
    await valid(body('let a = [j & 3, 9]\n  let v = t16[a[0]] + t16[a[1]]', tables))
    expect(errorsOf(body('let a = [j & 15, b]\n  a[1] = j\n  let v = t256[a[1]]', tables))).toHaveLength(1)
    expect(errorsOf(body('let a = [j & 15, b]\n  let v = t16[a[1]]', tables))).toHaveLength(1)
  })

  test('a named struct joins its fallback as the struct it names', async () => {
    await valid(body('let v = rs[j] ?? (a: j, n: 1)\n  let got: u32 = v.a', tables))
    await valid(body('let v = rs[j] ?? (a: j & 63, n: 1)\n  let got = t64[v.a]', tables))
    await valid(body('let v = pairs[j] ?? [(a: 20, n: 1), (1, 2)]\n  let got = t64[v[0].a]', tables))
    // and is still of its name where the fallback is one
    await valid(body('let v: R = rs[j] ?? (a: j & 3, n: 1)\n  let got = t16[v.a]', tables))
    expect(errorsOf(body('let v = rs[j] ?? (a: j & 63, n: 1)\n  let got = t16[v.a]', tables))).toHaveLength(1)
    expect(errorsOf(body('let v = rs[j] ?? 5', tables))).toEqual(['cannot assign int(5) to R'])
    expect(errorsOf(body('let v = rs[j] ?? (a: j, n: 300)', tables))).toEqual(['cannot assign int(300) to u8'])
    // A refused fallback takes no part
    expect(errorsOf(body('let v = rs[j] ?? (a: j, n: j)\n  let got = t16[v.a]', tables))).toEqual(['cannot assign u32 to u8'])
    // It runs as the values it joins
    const bytes = await wasmOfSource(`${tables}export func f(i: u32, x: u32) -> u32 {\n  let v = rs[i] ?? (a: x, n: 1)\n  return v.a * 10 + v.n\n}`)
    const { instance } = await WebAssembly.instantiate(bytes as BufferSource) as unknown as WebAssembly.WebAssemblyInstantiatedSource
    const f = instance.exports.f as (i: number, x: number) => number
    expect([f(0, 70000), f(1, 70000)]).toEqual([152, 700001])
  })
})

describe('a refused value says nothing more where it meets others (#669)', () => {
  const refused = '& requires a literal, a value in memory, or an element of an array, slice or many-pointer'

  test('in rows, tuples and branches', () => {
    for (const value of [
      '[[&(b + 0), &2], [&(3:i64), &4]]', '[[&(3:i64), &2], [&4, &(b + 0)]]', '[[&2, &(b + 0)], [q, &4]]',
      '[(&(b + 0), &2), (&(3:i64), &4)]', 'if c { [&(b + 0), &2] } else { [&4, &(3:i64)] }',
      'if c { [if c { &(b + 0) } else { &[5, 6] }] } else { [&[2:i64, 7]] }', '[&[&(b + 0), &2], &[&(3:i64), &4, &5]]',
    ]) expect({ value, errors: errorsOf(`func f(c: bool, b: u8, q: *i64) {\n  let v = ${value}\n}`) }).toEqual({ value, errors: [refused] })
  })

  // A random nest of literals and branches of one type, with one value of it
  // refused: one error, whatever it is given for
  test('in random literals', () => {
    type T = 'i32' | 'i64' | { kind: 'pointer' | 'array' | 'row' | 'tuple'; of: T; n: number }
    let state = 669
    const below = (n: number) => { state = (Math.imul(state, 1103515245) + 12345) >>> 0; return (state >>> 8) % n }
    const pick = <X>(xs: readonly X[]): X => xs[below(xs.length)]
    const type = (depth: number): T => depth === 0 ? pick(['i32', 'i64'] as const) : { kind: pick(['pointer', 'array', 'row', 'tuple'] as const), of: type(depth - 1), n: 1 + below(3) }
    const written = (t: T): string => typeof t === 'string' ? t : t.kind === 'pointer' ? `*${written(t.of)}` : t.kind === 'array' ? `[${t.n}]${written(t.of)}` : t.kind === 'row' ? `*[${t.n}]${written(t.of)}` : `(${written(t.of)}, ${written(t.of)})`
    let places = 0
    let bad = -1
    const number = (t: T) => `${below(9)}${t === 'i64' && below(2) ? ':i64' : ''}`
    const value = (t: T, depth = 0): string => {
      if (typeof t === 'string' || t.kind === 'pointer') {
        if (places++ === bad) return typeof t === 'string' ? pick(['-true', 'nope()']) : pick(['&(b + 0)', '&c'])
        if (typeof t === 'string') return `(${number(t)})`
      }
      if (depth < 3 && below(8) === 0) return `(if c { ${value(t, depth + 1)} } else { ${value(t, depth + 1)} })`
      if (t.kind === 'pointer') return `&${typeof t.of === 'string' ? `(${number(t.of)})` : value(t.of, 9)}`
      if (t.kind === 'tuple') return `(${value(t.of, depth)}, ${value(t.of, depth)})`
      return `${t.kind === 'row' ? '&' : ''}[${Array.from({ length: t.n }, () => value(t.of, depth)).join(', ')}]`
    }
    let tried = 0
    for (let i = 0; i < 1500; i++) {
      const t = type(1 + below(3))
      const give = pick<(v: string) => string>([(v) => `let z = ${v}`, (v) => `let z: ${written(t)} = ${v}`, (v) => `take(${v})`, (v) => `let z = id(${v})`, (v) => `let z = [o, ${v}]`, (v) => `let z = [${v}, o]`, (v) => `let z = if c { o } else { ${v} }`])
      const program = (v: string) => `func id(comptime T: type, x: T) -> T => x\nfunc take(x: ${written(t)}) {}\nfunc f(b: u8, c: bool, o: ${written(t)}) {\n  ${give(v)}\n}`
      const at = state
      places = 0
      bad = -1
      if (errorsOf(program(value(t))).length > 0) continue
      bad = below(places)
      places = 0
      state = at
      const source = program(value(t))
      const errors = errorsOf(source)
      if (errors.length !== 1) throw new Error(`${errors.length} errors, not one:\n${source}\n${errors.join('\n')}`)
      tried++
    }
    expect(tried).toBeGreaterThan(1000)
  }, 60_000)
})

describe('random array literals', () => {
  // A number as the rule sees it: a type with what its values are below (all
  // that it holds for a signed one), or the values of an untyped literal
  type Num = { base: string; end: bigint }
  type Member = Num | { values: bigint[] }
  type Element = { text: string; type: Member }

  const isFloat = (base: string) => base[0] === 'f'
  const bits = (base: string) => Number(base.slice(1))
  const full = (base: string): Num => ({ base, end: isFloat(base) ? 0n : 1n << BigInt(bits(base) - (base[0] === 'i' ? 1 : 0)) })
  // Whether a value of one type goes where another is wanted (2.10)
  const converts = (from: Num, to: Num): boolean => {
    if (isFloat(from.base) || isFloat(to.base)) return isFloat(from.base) && isFloat(to.base) && bits(from.base) <= bits(to.base)
    if (from.base[0] === 'i') return to.base[0] === 'i' && bits(from.base) <= bits(to.base)
    return from.end <= to.end
  }
  const least = (t: Num) => (t.base[0] === 'i' ? -t.end : 0n)
  const takes = (t: Num, values: bigint[]) => !isFloat(t.base) && values.every((v) => v >= least(t) && v < t.end)
  const largest = (values: bigint[]) => values.reduce((a, b) => (a > b ? a : b))

  // The type of a set (3.3, rule 2) with the largest bound in it, or null
  // where its members don't agree
  function agree(members: Member[]): Member | null {
    const values = members.flatMap((m) => ('values' in m ? m.values : []))
    const types = members.filter((m): m is Num => !('values' in m))
    if (types.length === 0) return { values }
    const base = types.map((t) => full(t.base)).find((t) => types.every((o) => converts(full(o.base), t)))
    if (!base || (values.length > 0 && !takes(base, values))) return null
    return base.base[0] === 'u' ? { base: base.base, end: largest([...types.map((t) => t.end), ...values.map((v) => v + 1n)]) } : base
  }
  // A set of elements, and of rows, each of which is a set that agrees first
  type Sets = (number | Sets)[]
  const agreed = (set: Sets, type: (i: number) => Member): Member | null => {
    const members = set.map((m) => (typeof m === 'number' ? type(m) : agreed(m, type)))
    return members.every((m) => m !== null) ? agree(members) : null
  }
  const given = (set: Sets, elements: Element[], to: Num): boolean => {
    const type = agreed(set, (i) => elements[i].type)
    return type !== null && ('values' in type ? takes(to, type.values) : converts(type, to))
  }

  const VARIABLES: [name: string, base: string, end?: bigint][] = [
    ['a', 'u8'], ['b', 'u16'], ['c', 'u32'], ['d', 'u64'], ['e', 'i8'], ['g', 'i32'], ['h', 'i64'],
    ['m', 'u8', 5n], ['n', 'u32', 5n], ['o', 'u32', 9n], ['p', 'u64', 9n], ['q', 'u64', 200n], ['r', 'u32', 256n], ['s', 'f32'], ['t', 'f64'],
  ]
  const CELLS: [text: string, type: Num][] = [
    ...['u8', 'i8', 'u16', 'i16', 'u32', 'u32', 'i32', 'u64', 'i64', 'f32', 'f64'].map((base): [string, Num] => [base, full(base)]),
    ['u32#9', { base: 'u32', end: 9n }], ['u8#16', { base: 'u8', end: 16n }],
  ]

  // Where four elements are given, for cells of type T: the sets they make,
  // and how each is read back
  type Form = { before?: string; body: string; read: string[]; sets: Sets[]; choice?: boolean }
  const flat = ['v[0]', 'v[1]', 'v[2]', 'v[3]']
  const rows = ['v[0][0]', 'v[0][1]', 'v[1][0]', 'v[1][1]']
  const all = [[0, 1, 2, 3]]
  const byRow = [[[0, 1], [2, 3]]]
  const forms = (T: string, [x, y, z, w]: string[]): Form[] => [
    { body: `let v: [4]${T} = [${x}, ${y}, ${z}, ${w}]`, read: flat, sets: all },
    { before: `global v: [4]${T} = [0${isFloat(T) ? '.0' : ''}; 4]`, body: `v = [${x}, ${y}, ${z}, ${w}]`, read: flat, sets: all },
    { before: `func id(v: [4]${T}) -> [4]${T} => v`, body: `let v = id([${x}, ${y}, ${z}, ${w}])`, read: flat, sets: all },
    { before: `func id(comptime U: type, v: [4]U) -> [4]U => v`, body: `let v = id(${T}, [${x}, ${y}, ${z}, ${w}])`, read: flat, sets: all },
    { before: `inline func id(v: [4]${T}) -> [4]${T} => v`, body: `let v = id([${x}, ${y}, ${z}, ${w}])`, read: flat, sets: all },
    { before: `type S = (x: [4]${T}, y: u8)`, body: `let v = S([${x}, ${y}, ${z}, ${w}], 1)`, read: flat.map((e) => e.replace('v', 'v.x')), sets: all },
    { body: `let v: [2][2]${T} = [[${x}, ${y}], [${z}, ${w}]]`, read: rows, sets: byRow },
    { body: `let v: [2](${T}, ${T}) = [(${x}, ${y}), (${z}, ${w})]`, read: ['v[0].0', 'v[0].1', 'v[1].0', 'v[1].1'], sets: [[0, 2], [1, 3]] },
    { body: `let v: [4][2]${T} = [[${x}; 2], [${y}; 2], [${z}; 2], [${w}; 2]]`, read: ['v[0][1]', 'v[1][0]', 'v[2][1]', 'v[3][0]'], sets: all },
    { body: `let v: ([3]${T}, ${T}) = ([${x}, ${y}, ${z}], ${w})`, read: ['v.0[0]', 'v.0[1]', 'v.0[2]', 'v.1'], sets: [[0, 1, 2], [3]] },
    { body: `let v: *[4]${T} = &[${x}, ${y}, ${z}, ${w}]`, read: flat, sets: all },
    { body: `let v: [*]${T} = &[${x}, ${y}, ${z}, ${w}]`, read: flat, sets: all },
    { body: `let v: *[2][2]${T} = &[[${x}, ${y}], [${z}, ${w}]]`, read: rows, sets: byRow },
    { before: `func none4() -> ?*[4]${T} => none`, body: `let v = none4() ?? &[${x}, ${y}, ${z}, ${w}]`, read: flat, sets: all },
    { body: `let v: [2]${T} = if first { [${x}, ${y}] } else { [${z}, ${w}] }`, read: ['v[0]', 'v[1]'], sets: byRow, choice: true },
    { body: `let v: (${T}, ${T}) = if first { (${x}, ${y}) } else { (${z}, ${w}) }`, read: ['v.0', 'v.1'], sets: [[0, 2], [1, 3]], choice: true },
  ]

  const rng = (seed: number) => () => {
    seed = (seed + 0x6d2b79f5) | 0
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }

  // (more of them, from another seed: ARRAY_PROGRAMS=5000 ARRAY_SEED=9000)
  const count = Number(process.env.ARRAY_PROGRAMS ?? 400)
  test('are taken as the rule says, and give what their elements give one at a time', async () => {
    const start = Number(process.env.ARRAY_SEED ?? 1)
    let ran = 0
    let refused = 0
    for (let seed = start; seed < start + count; seed++) {
      const random = rng(seed)
      const pick = <T>(of: readonly T[]): T => of[Math.floor(random() * of.length)]
      const [T, cell] = pick(CELLS)
      // Most are near what fits, so that many are taken
      const near = VARIABLES.filter(([, base, end]) => converts({ ...full(base), ...(end && { end }) }, cell))
      const element = (): Element => {
        if (!isFloat(T) && random() < 0.15) {
          const value = pick([0n, 3n, 10n, 100n, 255n])
          return { text: `${value}`, type: { values: [value] } }
        }
        if (!isFloat(T) && random() < 0.15) {
          const [base, value] = [pick(['u8', 'u32', 'u64']), pick([2n, 7n, 120n])]
          return { text: `${value}:${base}`, type: { base, end: value + 1n } }
        }
        const [name, base, end] = pick(random() < 0.85 ? near : VARIABLES)
        return { text: name, type: { base, end: end ?? full(base).end } }
      }
      const elements = [element(), element(), element(), element()]
      const texts = elements.map((e) => e.text)
      const form = pick(forms(T, texts))
      const fits = form.sets.every((set) => given(set, elements, cell))
      const params = `first: bool, ${VARIABLES.map(([name, base, end]) => `${name}: ${base}${end ? `#${end}` : ''}`).join(', ')}`
      const module = (more: string) => `export memory\nimport "host" "see" func see(x: ${T})\n${form.before ?? ''}\nexport func f(${params}) {\n  ${form.body}\n  ${form.read.map((e) => `see(${e})`).join('\n  ')}\n}\n${more}`
      const errors = errorsOf(module(''))
      if (!fits || errors.length > 0) {
        if (fits !== (errors.length === 0)) throw new Error(`seed ${seed}: the rule ${fits ? 'takes' : 'refuses'} this, the checker says ${JSON.stringify(errors)}\n${module('')}`)
        refused++
        continue
      }
      const single = (i: number) => `  let e${i}: ${T} = ${texts[i]}\n`
      const source = module(`export func one(${params}) {\n${form.choice
        ? `if first {\n${single(0)}${single(1)}see(e0)\nsee(e1) } else {\n${single(2)}${single(3)}see(e2)\nsee(e3) }`
        : `${[0, 1, 2, 3].map(single).join('')}${[0, 1, 2, 3].map((i) => `  see(e${i})`).join('\n')}`}\n}`)
      const seen: (number | bigint)[] = []
      const bytes = await wasmOfSource(source).catch((e) => { throw new Error(`seed ${seed}: ${e.message}\n${source}`) })
      const { instance } = await WebAssembly.instantiate(bytes as BufferSource, { host: { see: (x: number | bigint) => { seen.push(x) } } }) as unknown as WebAssembly.WebAssemblyInstantiatedSource
      const { f, one } = instance.exports as Record<string, (...args: (number | bigint)[]) => void>
      for (let run = 0; run < 6; run++) {
        const args = VARIABLES.map(([, base, end]) => {
          if (isFloat(base)) return pick([0, -1.5, 0.1, 1e30])
          const t = { base, end: end ?? full(base).end }
          const value = pick([t.end - 1n, t.end / 2n, 1n, least(t)])
          return bits(base) === 64 ? value : Number(value)
        })
        const results = [f, one].map((run1) => {
          seen.length = 0
          run1(run % 2, ...args)
          return [...seen]
        })
        if (results[0].length === 0 || results[0].some((x, i) => !Object.is(x, results[1][i]))) throw new Error(`seed ${seed}: ${results[0]}, and one at a time ${results[1]}\n${source}`)
      }
      ran++
    }
    expect(ran).toBeGreaterThan(count * 0.2)
    expect(refused).toBeGreaterThan(count * 0.1)
  }, 60_000 + count * 100)

  // Random joins in joins of numbers, each with the bound the rule gives it and
  // the value it has
  type Env = Record<string, bigint>
  type Join = { text: string; type: Member; value: (env: Env) => bigint }

  test('every value is below the bound proven for its join (JOIN_PROGRAMS, JOIN_SEED)', async () => {
    const programs = Number(process.env.JOIN_PROGRAMS ?? 150)
    const start = Number(process.env.JOIN_SEED ?? 1)
    const QS = [0n, 8n, 3n]
    let joins = 0
    let bounded = 0
    for (let seed = start; seed < start + programs; seed++) {
      const random = rng(seed)
      const pick = <T>(of: readonly T[]): T => of[Math.floor(random() * of.length)]
      const unsigned = VARIABLES.filter(([, base]) => base[0] === 'u')
      const bound = (t: Member) => ('values' in t ? largest(t.values) + 1n : t.end)
      const leaf = (): Join => {
        const r = random()
        if (r < 0.2) {
          const value = pick([0n, 3n, 10n, 100n, 255n, 256n])
          return { text: `${value}`, type: { values: [value] }, value: () => value }
        }
        if (r < 0.3) {
          const [base, value] = [pick(['u8', 'u32', 'u64']), pick([2n, 7n, 120n])]
          return { text: `(${value}:${base})`, type: { base, end: value + 1n }, value: () => value }
        }
        const [name, base, end] = random() < 0.1 ? pick(VARIABLES.filter(([, b]) => b[0] === 'i')) : pick(unsigned)
        if (base[0] === 'u' && r < 0.6) {
          const mask = pick([1n, 7n, 15n, 63n])
          const type = { base, end: end !== undefined && end < mask + 1n ? end : mask + 1n }
          return { text: `(${name} & ${mask})`, type, value: (env) => env[name] & mask }
        }
        return { text: name, type: { base, end: end ?? full(base).end }, value: (env) => env[name] }
      }
      const join = (depth: number): Join => {
        if (depth === 0) return leaf()
        for (;;) {
          const parts = [join(depth - 1), join(depth - 1), join(depth - 1)]
          const [x, y, z] = parts
          const flag = pick(['first', 'second'])
          const type = agree(parts.map((p) => p.type))
          const two = agree([x.type, y.type])
          const kind = pick(['if', 'elif', 'array', 'tuple', 'rows', 'max', 'min', 'fallback'])
          if (kind === 'if' && two) return { text: `(if ${flag} { ${x.text} } else { ${y.text} })`, type: two, value: (env) => (env[flag] ? x : y).value(env) }
          if (kind === 'elif' && type) return { text: `(if first { ${x.text} } elif second { ${y.text} } else { ${z.text} })`, type, value: (env) => (env.first ? x : env.second ? y : z).value(env) }
          if (kind === 'array' && type) {
            const at = Math.floor(random() * 3)
            return { text: `[${x.text}, ${y.text}, ${z.text}][${at}]`, type, value: parts[at].value }
          }
          if (kind === 'tuple' && two) return { text: `(if ${flag} { (${x.text}, 1) } else { (${y.text}, 2) }).0`, type: two, value: (env) => (env[flag] ? x : y).value(env) }
          if (kind === 'rows' && two) return { text: `(if ${flag} { [${x.text}; 2] } else { [${y.text}; 2] })[1]`, type: two, value: (env) => (env[flag] ? x : y).value(env) }
          if ((kind === 'max' || kind === 'min') && two) {
            const of = (a: bigint, b: bigint) => ((kind === 'max') === a > b ? a : b)
            const value = (env: Env) => of(x.value(env), y.value(env))
            const text = `${kind}(${x.text}, ${y.text})`
            if ('values' in x.type && 'values' in y.type) {
              const others = y.type.values
              // (an operand has to fit where the result goes, 3.3, so a u8)
              if ([...x.type.values, ...others].some((v) => v > 255n)) continue
              return { text, type: { values: x.type.values.flatMap((a) => others.map((b) => of(a, b))) }, value }
            }
            if (kind === 'max' || 'values' in two || two.base[0] !== 'u') return { text, type: two, value }
            // (at most each operand, where one has a range or is a constant)
            const own = [x, y].filter((p) => 'values' in p.type ? p.type.values.length === 1 : p.type.end < full(p.type.base).end).map((p) => bound(p.type))
            return { text, type: { base: two.base, end: own.length > 0 ? own.reduce((a, b) => (a < b ? a : b)) : two.end }, value }
          }
          if (kind === 'fallback') {
            const fits = 'values' in x.type ? true : converts(x.type, full('u32'))
            if (!fits) continue
            return { text: `(qs[at] ?? ${x.text})`, type: { base: 'u32', end: largest([9n, bound(x.type)]) }, value: (env) => QS[Number(env.at)] ?? x.value(env) }
          }
        }
      }
      const params = `first: bool, second: bool, at: u32, ${VARIABLES.map(([name, base, end]) => `${name}: ${base}${end ? `#${end}` : ''}`).join(', ')}`
      const made = Array.from({ length: 4 }, () => join(1 + Math.floor(random() * 2))).filter((j): j is Join & { type: Num } => !('values' in j.type))
      const wants = (type: (j: Join & { type: Num }) => string) => `export memory
${['u8', 'u16', 'u32', 'u64', 'i8', 'i16', 'i32', 'i64'].map((t) => `import "host" "${t}" func see_${t}(x: ${t})`).join('\n')}
data qs: []u32#9 = [0, 8, 3]
export func f(${params}) {
${made.map((j, i) => `  let v${i}: ${type(j)} = ${j.text}\n  see_${j.type.base}(v${i})`).join('\n')}
}`
      // Just its bound is taken, and one less is not
      const ranged = (j: Join & { type: Num }, less = 0n) => (j.type.base[0] === 'u' ? `${j.type.base}#${j.type.end - less}` : j.type.base)
      const source = wants((j) => ranged(j))
      const errors = errorsOf(source)
      if (errors.length > 0) throw new Error(`seed ${seed}: ${JSON.stringify(errors)}\n${source}`)
      const tight = made.filter((j) => j.type.base[0] === 'u' && j.type.end > 1n)
      for (const j of tight) {
        const tighter = `data qs: []u32#9 = [0, 8, 3]\nfunc f(${params}) {\n  let v: ${ranged(j, 1n)} = ${j.text}\n}`
        if (errorsOf(tighter).length === 0) throw new Error(`seed ${seed}: more is proven than the rule gives\n${tighter}`)
      }
      const seen: bigint[] = []
      const see = (type: string) => (x: number | bigint) => { seen.push(type[0] === 'u' ? BigInt.asUintN(bits(type), BigInt(x)) : BigInt(x)) }
      const host = Object.fromEntries(['u8', 'u16', 'u32', 'u64', 'i8', 'i16', 'i32', 'i64'].map((t) => [t, see(t)]))
      const bytes = await wasmOfSource(source).catch((e) => { throw new Error(`seed ${seed}: ${e.message}\n${source}`) })
      const { instance } = await WebAssembly.instantiate(bytes as BufferSource, { host }) as unknown as WebAssembly.WebAssemblyInstantiatedSource
      for (let run = 0; run < 12; run++) {
        const env: Env = { first: BigInt(run & 1), second: BigInt((run >> 1) & 1), at: pick([0n, 1n, 2n, 3n, 4294967295n]) }
        const args: (number | bigint)[] = [run & 1, (run >> 1) & 1, Number(env.at)]
        for (const [name, base, end] of VARIABLES) {
          if (isFloat(base)) { args.push(0); continue }
          const t = { base, end: end ?? full(base).end }
          env[name] = pick([t.end - 1n, t.end - 1n, t.end / 2n, 0n, least(t)])
          args.push(bits(base) === 64 ? env[name] : Number(env[name]))
        }
        seen.length = 0
        ;(instance.exports.f as (...args: (number | bigint)[]) => void)(...args)
        for (const [i, j] of made.entries()) {
          if (seen[i] !== j.value(env)) throw new Error(`seed ${seed}: v${i} is ${seen[i]}, not ${j.value(env)}\n${source}`)
          if (seen[i] >= j.type.end) throw new Error(`seed ${seed}: v${i} is ${seen[i]}, proven below ${j.type.end}\n${source}`)
        }
      }
      joins += made.length
      bounded += made.filter((j) => j.type.base[0] === 'u' && j.type.end < full(j.type.base).end).length
    }
    expect(joins).toBeGreaterThan(programs * 2)
    expect(bounded).toBeGreaterThan(programs)
  }, 60_000 + count * 100)
})
