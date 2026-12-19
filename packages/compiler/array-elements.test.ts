// The elements of an array literal agree on one type first, and a destination
// receives what they agreed on (3.3, #649). The forms a literal is given in are
// listed by hand, and the last test is random literals in all of them, against
// the rule written out again here and the elements given one at a time.
import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

function errorsOf(source: string): string[] {
  const parsed = parse(source)
  expect({ source, errors: parsed.errors }).toEqual({ source, errors: [] })
  return typecheck(parsed.module!, { source }).errors.map((e) => e.message)
}

const PARAMS = 'c: bool, j: u32, k: u32#5, r: u32#9, w: u64#9, b: u8, l: i64'
const body = (statements: string, before = '') => `${before}export func f(${PARAMS}) {\n  ${statements}\n}`
const AGREE = 'cannot assign u64 to u32, the type the elements agree on: cast w, as in w as u32'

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
  'rows spread into a slice': (x, y) => body(`let v: []u32 = &[[${x}, ${x}], [${y}, ${y}]]`),
  'tuples in memory': (x, y) => body(`let v: *[2](u32, u32) = &[(${x}, 1), (${y}, 2)]`),
  'a branch': (x, y) => body(`let v: [2]u32 = if c { [${x}, ${y}] } else { [1, 2] }`),
  'two branches': (x, y) => body(`let v: [2]u32 = if c { [${x}, ${x}] } else { [${y}, ${y}] }`),
  'branches of tuples': (x, y) => body(`let v: (u32, u32) = if c { (${x}, ${x}) } else { (${y}, ${y}) }`),
  fallback: (x, y) => body(`let v: *[2]u32 = m() ?? &[${x}, ${y}]`, 'func m() -> ?*[2]u32 => none\n'),
  'inline function': (x, y) => body('let v = g(w, j, k)', `inline func g(w: u64#9, j: u32, k: u32#5) -> [2]u32 => [${x}, ${y}]\n`),
  'generic call': (x, y) => body(`let v = g(u32, [${x}, ${y}])`, 'func g(comptime T: int, a: [2]T) -> [2]T => a\n'),
  'generic instance': (x, y) => body('let v = g(2, w, j, k)', `func g(comptime n: u32, w: u64#9, j: u32, k: u32#5) -> [n]u32 => [${x}, ${y}]\n`),
}

describe('the elements of an array literal agree before a destination receives them (#649)', () => {
  for (const [place, given] of Object.entries(PLACES)) {
    test(place, async () => {
      // A u64#9 and a u32 agree on u64, which is no u32
      for (const source of [given('w', 'j'), given('j', 'w')]) {
        expect({ source, errors: errorsOf(source).map((e) => e.replace(/^(argument \d|field a): |, in g\(.*\)$/g, '').replace('branches', 'elements')) }).toEqual({ source, errors: [AGREE] })
      }
      // A u64#9 and a u32#5 on u64#9, which is one: each is converted from its own type
      for (const source of [given('w', 'k'), given('k', 'w'), given('w', 'w')]) {
        expect({ source, errors: errorsOf(source) }).toEqual({ source, errors: [] })
        expect(WebAssembly.validate(await wasmOfSource(source) as BufferSource)).toBe(true)
      }
    })
  }

  test('what the error says', () => {
    const one = (type: string, literal: string) => errorsOf(body(`let v: ${type} = ${literal}`))
    // An element that doesn't fit by itself has its own error
    expect(one('[2]u32', '[l as u64, j]')).toEqual(['cannot assign u64 to u32'])
    expect(one('[2]u32', '[j, 5000000000:u64]')).toEqual(['cannot assign u64 to u32: 5000000000 does not fit'])
    // A literal takes the agreed type, as beside an operand
    expect(one('[2]u8', '[j & 15, 255]')).toEqual(['cannot assign u32 to u8, the type the elements agree on: cast j & 15, as in (j & 15) as u8'])
    expect(one('[2]u8', '[(j & 15) as u8, 255]')).toEqual([])
    expect(one('[2]u8', '[j & 255, b]')).toEqual([])
    expect(one('[2]u8', '[r, b]')).toEqual(['cannot assign u32 to u8, the type the elements agree on: cast r, as in r as u8'])
    expect(one('[2]u8', 'if c { [r, r] } else { [b, b] }')).toEqual(['cannot assign u32 to u8, the type the branches agree on: cast r, as in r as u8'])
    // One that is refused already says nothing more
    expect(one('[2]u8', '[r, nothing]')).toEqual(["unknown identifier 'nothing'"])
  })

  test('a typed unsigned constant fits by its value, in registers, a global and data', async () => {
    const source = `global g: [2]u32 = [5:u64, 4294967295:u32]
data d: *[2]u32 = [5:u64, 6:u32]
func pair(comptime n: u32, b: u8) -> [2]u8 => [b, n]
${body('let v = pair(200, b)')}`
    expect(errorsOf(source)).toEqual([])
    expect(WebAssembly.validate(await wasmOfSource(source) as BufferSource)).toBe(true)
  })
})

describe('random array literals', () => {
  // A number as the rule sees it: a type with the values it holds, the values
  // of an untyped literal, or a typed unsigned constant
  type Num = { base: string; end: bigint }
  type Member = Num | { values: bigint[] } | (Num & { constant: bigint })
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
  // (a type of 64 bits with a small range widens as the 64-bit type does)
  const holds = (a: Num, b: Num) => converts(b, a) && converts(full(b.base), full(a.base))
  const least = (t: Num) => (t.base[0] === 'i' ? -t.end : 0n)
  const takes = (t: Num, values: bigint[]) => !isFloat(t.base) && values.every((v) => v >= least(t) && v < t.end)

  // The type of a set (3.3, rule 2), or null where its members don't agree
  function agree(members: Member[]): Member | null {
    const values = members.flatMap((m) => ('values' in m ? m.values : []))
    const types = members.filter((m): m is Num => !('values' in m)).map(({ base, end }) => ({ base, end }))
    if (types.length === 0) return { values }
    return [...types, ...types.map((t) => full(t.base))].find((t) => types.every((o) => holds(t, o)) && takes({ ...t }, values) || (values.length === 0 && types.every((o) => holds(t, o)))) ?? null
  }
  // A set of elements, and of rows, each of which is a set that agrees first
  type Sets = (number | Sets)[]
  const agreed = (set: Sets, type: (i: number) => Member): Member | null => {
    const members = set.map((m) => (typeof m === 'number' ? type(m) : agreed(m, type)))
    return members.every((m) => m !== null) ? agree(members) : null
  }
  // Whether a set goes to a destination: it agrees, each of its members fits,
  // and so does what they agree on. (The constants of a literal fit by value,
  // and those of a choice are typed values.)
  function given(set: Sets, elements: Element[], to: Num, byValue: boolean): boolean {
    if (!agreed(set, (i) => elements[i].type)) return false
    const fits = (set.flat(2) as number[]).every((i) => {
      const type = elements[i].type
      return 'values' in type ? takes(to, type.values) : 'constant' in type ? type.constant < to.end : converts(type, to)
    })
    const rest = agreed(set, (i) => (byValue && 'constant' in elements[i].type ? { values: [] } : elements[i].type))
    return fits && rest !== null && ('values' in rest || converts(rest, to))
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
          return { text: `${value}:${base}`, type: { ...full(base), constant: value } }
        }
        const [name, base, end] = pick(random() < 0.85 ? near : VARIABLES)
        return { text: name, type: { base, end: end ?? full(base).end } }
      }
      const elements = [element(), element(), element(), element()]
      const texts = elements.map((e) => e.text)
      const form = pick(forms(T, texts))
      const fits = form.sets.every((set) => given(set, elements, cell, !form.choice))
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
})
