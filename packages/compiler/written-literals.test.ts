// A literal is the same literal wherever it is written: directly, at the end
// of a branch, as a row, in a tuple or in a generic's argument (3.3). Random
// literals are put in each of these places, which have to take or refuse them
// alike, give them one type, and give back the values written, each rounded
// once, to the type it has in the end (#554, #555, #557).
//
// More of them, from another seed: LITERAL_PROGRAMS=5000 LITERAL_SEED=9000
import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource } from './test-utils'

const rng = (seed: number) => () => {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const programs = Number(process.env.LITERAL_PROGRAMS ?? 100)
const start = Number(process.env.LITERAL_SEED ?? 1)

// What two literals that meet have in common
type Shape =
  | { kind: 'number' }
  | { kind: 'tuple'; parts: Shape[]; names: boolean }
  | { kind: 'array'; of: Shape; length: number }
  | { kind: 'cell'; of: Shape }
  | { kind: 'rows'; count: number } // &[...], each of its own length
// A number in one: where it is read, its exact value, and the float type it
// has, or null for a literal that has met none. `column` is the same for the
// numbers that meet, and `cell` says that a & lies between.
type Leaf = { path: (v: string) => string; value: number | bigint; float: 'f32' | 'f64' | null; column: string; cell: boolean }
type Literal = { text: string; leaves: Leaf[] }

// The elements of one array take the type they agree on before anything else
// does, so a float literal beside an f32 is rounded there. What is behind a &
// is laid out once, for all that it meets, and stays exact until then.
function settle(leaves: Leaf[], last = false): Leaf[] {
  return leaves.map((leaf) => {
    if (typeof leaf.value === 'bigint' || (leaf.cell && !last)) return leaf
    const met = leaves.filter((other) => other.column === leaf.column).map((other) => other.float)
    const float = met.includes('f64') ? 'f64' : met.includes('f32') ? 'f32' : last ? 'f64' : null
    return { ...leaf, float, value: float === 'f32' ? Math.fround(leaf.value) : leaf.value }
  })
}

const PARAMS = 'c: bool, x: u8, n: i64'
const ARGS = { x: 9, n: -77 }

function makers(random: () => number, kinds = ['mixed', 'mixed', 'floats', 'edges']) {
  const pick = <T>(of: readonly T[]): T => of[Math.floor(random() * of.length)]
  const shape = (depth: number): Shape => {
    const kind = depth === 0 ? 'number' : pick(['number', 'tuple', 'tuple', 'array', 'cell', 'cell', 'rows'] as const)
    switch (kind) {
      case 'number': return { kind }
      case 'tuple': return { kind, parts: [shape(depth - 1), shape(depth - 1)], names: random() < 0.3 }
      case 'array': return { kind, of: shape(depth - 1), length: pick([1, 2]) }
      case 'cell': return { kind, of: shape(depth - 1) }
      case 'rows': return { kind, count: pick([1, 2]) }
    }
  }
  // Some programs are of floats, and some of the edges of an integer type
  const kind = pick(kinds)
  const edge = pick(['u8', 'i8', 'u16', 'i16', 'u32', 'i32', 'u64', 'i64'])
  const bits = BigInt(edge.slice(1))
  const [least, most] = edge[0] === 'u' ? [0n, (1n << bits) - 1n] : [-(1n << (bits - 1n)), (1n << (bits - 1n)) - 1n]
  const number = (): Literal => {
    const r = random()
    const one = (text: string, value: number | bigint, float: Leaf['float'] = null) => ({ text, leaves: [{ path: (v: string) => v, value, float, column: '', cell: false }] })
    if (kind === 'floats') {
      if (r < 0.65) {
        const text = pick(['16777217.0', '0.1', '-0.1', '-16777217.0', '0.5', '3.0000001'])
        return one(text, Number(text))
      }
      return r < 0.9 ? one(...pick([['0.0:f32', 0, 'f32'], ['0.5:f32', 0.5, 'f32'], ['0.1:f32', Math.fround(0.1), 'f32']] as const)) : one('0.25:f64', 0.25, 'f64')
    }
    if (kind === 'edges') {
      if (r < 0.6) {
        const value = pick([least, most, most - 1n, least + 1n, 1n])
        return one(`${value}`, value)
      }
      if (r < 0.9) return one(`1:${edge}`, 1n)
      return r < 0.95 ? one('2:i64', 2n) : one(`${most + 1n}`, most + 1n)
    }
    const [text, value] = r < 0.6 ? pick([['1', 1n], ['7', 7n], ['200', 200n], ['0', 0n]] as const)
      : r < 0.8 ? pick([['3:i64', 3n], ['5:u8', 5n], ['6:i32', 6n], ['4:i64', 4n]] as const)
      : r < 0.96 ? pick([['x', BigInt(ARGS.x)], ['n', BigInt(ARGS.n)], ['300', 300n], ['-2', -2n]] as const)
      : pick([['1.5', 1.5], ['5000000000', 5000000000n]] as const)
    return one(text, value)
  }
  const inside = (parts: Literal[], at: (v: string, i: number) => string, column: (i: number) => string, cell = false) =>
    parts.flatMap((part, i) => part.leaves.map((leaf) => ({ ...leaf, path: (v: string) => leaf.path(at(v, i)), column: column(i) + leaf.column, cell: cell || leaf.cell })))
  const literal = (of: Shape): Literal => {
    const some = (length: number, make: () => Literal) => Array.from({ length }, make)
    const list = (parts: Literal[]) => `[${parts.map((p) => p.text).join(', ')}]`
    switch (of.kind) {
      case 'number': return number()
      case 'tuple': {
        const parts = of.parts.map(literal)
        const names = of.names ? ['a: ', 'b: '] : ['', '']
        return { text: `(${parts.map((p, i) => names[i] + p.text).join(', ')})`, leaves: inside(parts, (v, i) => `${v}.${of.names ? 'ab'[i] : i}`, (i) => `.${i}`) }
      }
      case 'array': {
        const parts = some(of.length, () => literal(of.of))
        return { text: list(parts), leaves: settle(inside(parts, (v, i) => `${v}[${i}]`, () => '[]')) }
      }
      case 'cell': {
        // (a typed number in parentheses, (x:i64), would name a field)
        const value = literal(of.of)
        if (of.of.kind === 'number' && /^[a-z]/.test(value.text)) return literal(of)
        if (of.of.kind === 'cell' || of.of.kind === 'number') return { text: `&${of.of.kind === 'cell' ? `(${value.text}, 0)` : `(${value.text})`}`, leaves: inside([value], (v) => `${v}.*${of.of.kind === 'cell' ? '.0' : ''}`, () => '&', true) }
        return { text: `&${value.text}`, leaves: inside([value], (v) => (of.of.kind === 'array' || of.of.kind === 'rows' ? v : `${v}.*`), () => '&', true) }
      }
      case 'rows': {
        const rows = some(of.count, () => {
          const parts = some(pick([1, 2, 3]), number)
          const none = kind === 'floats' ? '0.0' : '0'
          return { text: `&${list(parts)}`, leaves: settle(inside(parts, (v, i) => `(${v}[${i}] ?? ${none})`, () => '&[]')).map((leaf) => ({ ...leaf, cell: true })) }
        })
        return { text: list(rows), leaves: inside(rows, (v, i) => `${v}[${i}]`, () => '[]') }
      }
    }
  }
  return { pick, shape, literal, number }
}

// Where two literals meet: a value of the one type they have, read as the
// first of them where c and as the second where not
type Place = { body: string; first: string; second: string }
const GENERICS = `
func two(comptime T: type, a: T, b: T) -> [2]T => [a, b]
func pair(comptime T: type, p: (T, T)) -> [2]T => [p.0, p.1]
func row(comptime T: type, p: [2]T) -> [2]T => p
func deep(comptime T: type, p: [1](T, (T, u8))) -> [2]T => [p[0].0, p[0].1.0]
`
const PLACES: Record<string, (a: string, b: string) => Place> = {
  'in an array': (a, b) => ({ body: `let v = [${a}, ${b}]`, first: 'v[0]', second: 'v[1]' }),
  'in two branches': (a, b) => ({ body: `let v = if c { ${a} } else { ${b} }`, first: 'v', second: 'v' }),
  'in nested branches': (a, b) => ({ body: `let v = (if c { (if c { ${a} } else { ${b} }) } else { (if c { ${a} } else { ${b} }) })`, first: 'v', second: 'v' }),
  'in rows': (a, b) => ({ body: `let v = [[${a}], [${b}]]`, first: 'v[0][0]', second: 'v[1][0]' }),
  'in a row of branches': (a, b) => ({ body: `let v = [if c { ${a} } else { ${b} }, if c { ${b} } else { ${a} }]`, first: 'v[0]', second: 'v[0]' }),
  'in branches of rows': (a, b) => ({ body: `let v = if c { [${a}] } else { [${b}] }`, first: 'v[0]', second: 'v[0]' }),
  'in a row of tuples': (a, b) => ({ body: `let v = [(${a}, 1), (${b}, 2)]`, first: 'v[0].0', second: 'v[1].0' }),
  'in branches of tuples': (a, b) => ({ body: `let v = if c { (1, ${a}) } else { (2, ${b}) }`, first: 'v.1', second: 'v.1' }),
  'in branches in rows in tuples': (a, b) => ({ body: `let v = ([if c { [${a}] } else { [${b}] }], 1)`, first: 'v.0[0][0]', second: 'v.0[0][0]' }),
  'picked from a row': (a, b) => ({ body: `let v = [${a}, ${b}][0]\n  let w = [${a}, ${b}][1]`, first: 'v', second: 'w' }),
  'as two arguments': (a, b) => ({ body: `let v = two(${a}, ${b})`, first: 'v[0]', second: 'v[1]' }),
  'as two arguments from branches': (a, b) => ({ body: `let v = two(if c { ${a} } else { ${b} }, if c { ${b} } else { ${a} })`, first: 'v[0]', second: 'v[0]' }),
  'in a tuple argument': (a, b) => ({ body: `let v = pair((${a}, ${b}))`, first: 'v[0]', second: 'v[1]' }),
  'in a tuple argument from a branch': (a, b) => ({ body: `let v = pair(if c { (${a}, ${b}) } else { (${b}, ${a}) })`, first: 'v[0]', second: 'v[0]' }),
  'in a row argument': (a, b) => ({ body: `let v = row([${a}, ${b}])`, first: 'v[0]', second: 'v[1]' }),
  'in a row argument from a branch': (a, b) => ({ body: `let v = row(if c { [${a}, ${b}] } else { [${b}, ${a}] })`, first: 'v[0]', second: 'v[0]' }),
  'deep in an argument from a branch': (a, b) => ({ body: `let v = deep([if c { (${a}, (${b}, 1)) } else { (${b}, (${a}, 1)) }])`, first: 'v[0]', second: 'v[0]' }),
}

// The errors in each of the functions written after `before`
function errorsIn(before: string, functions: string[]): string[][] {
  const source = [before, ...functions].join('\n')
  const parsed = parse(source)
  expect({ source, errors: parsed.errors }).toEqual({ source, errors: [] })
  const errors: string[][] = functions.map(() => [])
  const ends = functions.map((_, i) => [before, ...functions.slice(0, i + 1)].join('\n').length)
  for (const e of typecheck(parsed.module!, { source }).errors) errors[ends.findIndex((end) => e.offset <= end)].push(e.message)
  return errors
}

async function seenBy(source: string): Promise<(name: string, c: boolean) => (number | bigint)[]> {
  const seen: (number | bigint)[] = []
  const bytes = await wasmOfSource(source).catch((e) => { throw new Error(`${e.message}\n${source}`) })
  const { instance } = await WebAssembly.instantiate(bytes as BufferSource, { host: { see: (v: number) => { seen.push(v) }, seen: (v: bigint) => { seen.push(v) } } }) as unknown as WebAssembly.WebAssemblyInstantiatedSource
  return (name, c) => {
    seen.length = 0
    ;(instance.exports[name] as (...args: unknown[]) => void)(c ? 1 : 0, ARGS.x, BigInt(ARGS.n))
    return [...seen]
  }
}
const HOST = `export memory
import "host" (
  "see" func see(x: f64)
  "seen" func seen(x: i64)
)
`
const reads = (of: Literal, v: string) => of.leaves.map((leaf) =>
  (typeof leaf.value === 'bigint' ? `seen(${leaf.path(v)} as i64)` : `see(${leaf.path(v)})`)).join('\n    ')

describe('random literals', () => {
  test('meet alike wherever they are written', async () => {
    let taken = 0
    let refused = 0
    for (let seed = start; seed < start + programs; seed++) {
      const { shape, literal } = makers(rng(seed))
      const of = shape(3)
      const [a, b] = [literal(of), literal(of)]
      // The type of the value, as a refused use of it says it, without the
      // range a generic's T has not; null where the place is refused
      const places = Object.entries(PLACES).map(([name, at]) => ({ name, place: at(a.text, b.text) }))
      const said = errorsIn(`enum Probe { A, B }${GENERICS}`, places.map(({ place }, i) =>
        `export func f${i}(${PARAMS}) {\n  ${place.body}\n  let probe: Probe = ${place.first}\n}`))
      const found = places.map((at, i) => {
        const errors = said[i]
        const of = errors.length === 1 ? /^cannot assign (.*) to Probe/.exec(errors[0]) : null
        return { ...at, errors, type: of && of[1].replace(/#\d+/g, '') }
      })
      for (const { name, place, type, errors } of found) {
        if (type !== found[0].type) {
          throw new Error(`seed ${seed}: ${found[0].name} the type is ${found[0].type ?? JSON.stringify(found[0].errors)}, ${name} it is ${type ?? JSON.stringify(errors)}\n${found[0].place.body}\n${place.body}`)
        }
      }
      const type = found[0].type
      if (type === null) {
        refused++
        continue
      }
      taken++
      const met = settle([...a.leaves, ...b.leaves], true).map(({ value }) => (typeof value === 'bigint' ? BigInt.asIntN(64, value) : value))
      const source = `${HOST}${GENERICS}\n${found.map(({ place }, i) =>
        `export func f${i}(${PARAMS}) {\n  ${place.body}\n  if c {\n    ${reads(a, place.first)}\n  } else {\n    ${reads(b, place.second)}\n  }\n}`).join('\n')}`
      const run = await seenBy(source)
      for (const [i, { name }] of found.entries()) {
        for (const [c, value] of [[true, a], [false, b]] as const) {
          const got = run(`f${i}`, c)
          const want = c ? met.slice(0, a.leaves.length) : met.slice(a.leaves.length)
          if (got.join() !== want.join()) throw new Error(`seed ${seed}: ${name} ${value.text} gives ${got}, not ${want}\n${source}`)
        }
      }
    }
    expect(taken).toBeGreaterThan(programs * 0.2)
    expect(refused).toBeGreaterThan(programs * 0.05)
  }, 60_000 + programs * 1000)

  // A pattern assigns two variables from a pair, which is written or is a
  // value already, whatever gives it.
  const PAIRS: Record<string, (p: string) => string> = {
    directly: (p) => `(a, b) = ${p}`,
    'from a branch': (p) => `(a, b) = if c { ${p} } else { ${p} }`,
    'from nested branches': (p) => `(a, b) = if c { ${p} } else { (if x == 0 { ${p} } else { ${p} }) }`,
    'from a row': (p) => `(a, b) = [${p}, ${p}][1]`,
    'from a tuple': (p) => `(a, b) = (1, ${p}).1`,
    'as a part': (p) => `(_, (a, b)) = (1, ${p})`,
    'as a part, from a branch': (p) => `(_, (a, b)) = if c { (1, ${p}) } else { (2, ${p}) }`,
    'as a part that is a branch': (p) => `(_, (a, b)) = (1, if c { ${p} } else { ${p} })`,
  }
  test('are taken apart alike whatever gives them', async () => {
    let taken = 0
    let refused = 0
    const TYPES = ['u8', 'u16', 'u32', 'i32', 'i64']
    for (let seed = start; seed < start + programs; seed++) {
      const { pick, number } = makers(rng(seed), ['mixed', 'edges'])
      const part = () => {
        for (;;) {
          const made = number()
          const value = made.leaves[0].value
          if (typeof value === 'bigint') return { text: made.text, value }
        }
      }
      const stored = pick([true, false])
      const [p, q] = [part(), part()]
      const want = stored ? [11n, 12n] : [p.value, q.value]
      const [t, u] = [pick(TYPES), pick(TYPES)]
      const before = `  let a: ${t} = 0\n  let b: ${u} = 0\n  let v: (${pick(TYPES)}, ${pick(TYPES)}) = (11, 12)`
      const value = stored ? 'v' : `(${p.text}, ${q.text})`
      const module = (body: string, name: string) => `export func ${name}(${PARAMS}) {\n${before}\n  ${body}\n  seen(a as i64)\n  seen(b as i64)\n}`
      const bodies = Object.values(PAIRS).map((at) => at(value))
      const said = errorsIn(HOST, bodies.map((body, i) => module(body, `f${i}`)))
      const found = Object.keys(PAIRS).map((name, i) => ({ name, body: bodies[i], errors: said[i] }))
      for (const { name, body, errors } of found) {
        if ((errors.length === 0) !== (found[0].errors.length === 0)) {
          throw new Error(`seed ${seed}: ${JSON.stringify(found[0].errors)}, and ${name} ${JSON.stringify(errors)}\n${before}\n  ${found[0].body}\n  ${body}`)
        }
      }
      if (found[0].errors.length > 0) {
        refused++
        continue
      }
      taken++
      const source = `${HOST}${found.map(({ body }, i) => module(body, `f${i}`)).join('\n')}`
      const run = await seenBy(source)
      for (const [i, { name }] of found.entries()) {
        for (const c of [true, false]) {
          const got = run(`f${i}`, c)
          if (got.join() !== want.join()) throw new Error(`seed ${seed}: ${name} gives ${got}\n${source}`)
        }
      }
    }
    expect(taken).toBeGreaterThan(programs * 0.2)
    expect(refused).toBeGreaterThan(programs * 0.1)
  }, 60_000 + programs * 1000)
})
