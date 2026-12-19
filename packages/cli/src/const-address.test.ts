// A constant of static storage is what the same expression gives when it runs
// (reference 3.3, Addresses in Static Storage): initializers made at random
// over addresses, ranges, views, casts and arithmetic, each stored in a
// global and in data, and computed by a function. CONST_SEEDS=n tries n
// times as many.

import { afterAll, beforeAll, describe, expect, test } from 'bun:test'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { typecheck } from '@encantis/compiler/checker'
import { parse } from '@encantis/compiler/parser'
import { typeToString } from '@encantis/compiler/types'
import { watOfSource } from '@encantis/compiler/test-utils'
import { findWasm2c } from './lib'
import { optimizeWasm, watToWasm } from './wasm'

const DATA = `
type Pt = (x: u8, y: u32)
type Board = (count: u32, seats: [4]u16, at: Pt, rows: [2][3]u16)
data bytes = [1:u8, 2, 3, 4, 5, 6, 7]
data words = mut [9:u32, 8, 7, 6, 5]
data grid = [[1:u16, 2, 3], [4, 5, 6]]
data points: []Pt = [(1, 2), (3, 4), (5, 6)]
data name: []u8 = "hello"
data zed: *[!]u8 = "zed"
data nothing: []u32 = []
data board: *mut Board = mut (3, [1, 2, 3, 4], (5, 6), [[0; 3], [0; 3]])
data far @ 0xfff0 = [1:u16, 2, 3, 4, 5, 6, 7, 8]
`

// The same initializers for the same seed, on every machine
function random(seed: number) {
  let state = seed >>> 0
  const below = (n: number) => {
    state = (state + 0x6d2b79f5) >>> 0
    let t = Math.imul(state ^ (state >>> 15), state | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) % n
  }
  const pick = <T>(...from: T[]): T => from[below(from.length)]
  return { below, pick }
}

function initializers(seed: number) {
  const { below, pick } = random(seed)
  const one = (...makers: (() => string)[]) => pick(...makers)()
  const type = () => pick('u8', 'u16', 'u32', 'Pt')
  const small = () => `${below(6)}`
  // An array, with its length in elements
  const array = () => pick<[string, number]>(['bytes', 7], ['words', 5], ['grid[1]', 3], ['board.seats', 4], ['board.rows[1]', 3], ['far', 8], ['"literal"', 7], ['&[7:u32, 8, 9]', 3])
  const bounds = (length: number) => {
    const a = below(length + 1)
    const b = a + below(length + 1 - a)
    return pick(`${a}..${b}`, `${a}..`, `..${b}`, `${a}..${b}`)
  }
  const many = (d: number): string => d <= 0 ? one(() => `(${array()[0]} as [*]${type()})`, () => `(${pick(0, 1, 8, 0x1000, 0xffffffff)} as [*]${type()})`) : one(
    () => `(${many(d - 1)} ${pick('+', '-')} ${below(40)})`,
    () => `(${many(d - 1)} as [*]${type()})`,
    () => `(${word(d - 1)} as [*]${type()})`,
    () => `${slice(d - 1)}.ptr`,
    () => `(${place(d - 1)} as [*]${type()})`,
    () => `${many(d - 1)}.u16`,
  )
  const slice = (d: number): string => {
    const [items, length] = array()
    return d <= 0 ? one(() => `(${items})[${bounds(length)}]`, () => pick('points', 'name', 'nothing')) : one(
      () => `(${items})[${bounds(length)}]`,
      () => `${many(d - 1)}[${pick('', small())}..${small()}]`,
      () => `${slice(d - 1)}.${pick('u8', 'u16', 'u32')}`,
      () => `view(Pt, ${slice(d - 1)})`,
      () => `(&[7:u32, 8, 9])[${bounds(3)}]`,
      () => `${slice(d - 1)}[..]`,
      () => `${slice(d - 1)}[..0]`,
    )
  }
  const place = (d: number): string => `(${cell(d)})`
  const cell = (d: number): string => one(
    () => { const [items, length] = array(); return `&(${items})[${below(length)}]` },
    () => `&board.${pick('count', 'seats', 'seats[2]', 'at.y', 'rows[1][2]', 'rows[0]')}`,
    () => `&points[${below(5)}]`,
    () => `&${many(d - 1)}[${small()}]`,
    () => pick('board', 'grid', 'zed', '&grid[1]', '&(&Pt(1, 2)).y', '&7'),
  )
  const word = (d: number): string => d <= 0 ? one(() => `(${array()[0]} as u32)`, () => `${slice(0)}.len`, () => `(${below(1000)}:u32)`) : one(
    () => `(${many(d - 1)} as u32)`,
    () => `(${place(d - 1)} as u32)`,
    () => `${slice(d - 1)}.len`,
    () => `(${word(d - 1)} ${pick('+', '-', '*', '&', '|', '^')} ${word(d - 1)})`,
    () => `(${word(d - 1)} ${pick('/', '%', '<<', '>>', '+', '*')} ${1 + below(40)})`,
    () => `${pick('min', 'max')}(${word(d - 1)}, ${word(d - 1)})`,
    () => `~${word(d - 1)}`,
  )
  const number = (d: number): string => one(
    () => word(d),
    () => `(${word(d)} as ${pick('i32', 'u64', 'i64')})`,
    () => `((${word(d)} as i32) ${pick('/', '%', '>>', '*', '-')} ${pick(1, 2, 7, 31)})`,
    () => `((${word(d)} as i32) / -${1 + below(3)})`,
    () => `((${word(d)} as u64) * 0x100000001)`,
    () => `-(${word(d)} as i32)`,
    () => `((${word(d)} to f64) ${pick('+', '-', '*', '/')} ${pick('2.0', '0.1', '3.0')})`,
    () => `(${word(d)} to f32)`,
    () => `(${word(d)} to u8)`,
  )
  const d = () => below(4)
  return {
    storage: () => one(() => many(d()), () => slice(d()), () => slice(d()), () => `${slice(d())}[${small()}..${small()}]`, () => place(d()), () => number(d()), () => number(d())),
    number: () => number(d()),
    below,
  }
}

const NOT_CONSTANT = 'global initializer must be a compile-time constant'

// What checking a module says, and the type of its global `g`
function check(source: string): { errors: string[]; type: string } {
  const { module, errors } = parse(source)
  if (!module) throw new Error(`${errors[0]?.message}: ${source}`)
  const result = typecheck(module, { includeTests: false })
  const g = result.symbols.get('g')
  return { errors: result.errors.map((e) => e.message), type: g?.kind === 'global' ? typeToString(g.type) : '' }
}

const build = async (source: string) => {
  const debug = await watToWasm('random.wat', watOfSource(source))
  return [debug, await optimizeWasm(debug, 'release')]
}

const COUNT = 400 * Number(process.env.CONST_SEEDS ?? 1)
const made = initializers(499)
const tried = [...new Set(Array.from({ length: COUNT }, made.storage))].map((value) => ({ value, ...check(`${DATA}\nglobal g = ${value}`) }))
const taken = tried.filter((t) => t.errors.length === 0)
const refused = tried.filter((t) => t.errors.length > 0)

describe('a constant of static storage', () => {
  test('is the value the expression has when it runs, in debug and release builds', async () => {
    expect(taken.length).toBeGreaterThan(tried.length / 2)
    for (let from = 0; from < taken.length; from += 100) {
      const cases = taken.slice(from, from + 100)
      const source = DATA + cases.map(({ value, type }, i) => `
        global g${i}: ${type} = ${value}
        data d${i}: *[1]${type} = [${value}]
        export func global${i}() -> ${type} => g${i}
        export func data${i}() -> ${type} => d${i}[0]
        export func run${i}() -> ${type} => ${value}`).join('\n')
      for (const [mode, wasm] of Object.entries(await build(source))) {
        const { instance } = await WebAssembly.instantiate(wasm as Uint8Array<ArrayBuffer>)
        const call = (name: string) => (instance.exports[name] as () => unknown)()
        const shown = (kind: string) => cases.map(({ value, type }, i) => `${mode} ${value}: ${type} = ${call(`${kind}${i}`)}`)
        const runs = shown('run')
        expect(shown('global')).toEqual(runs)
        expect(shown('data')).toEqual(runs)
      }
    }
  }, 120_000)

  test('is refused only where the expression reads memory or could trap, or is refused when it runs too', () => {
    for (const { value, errors } of refused) {
      if (errors.some((e) => e.includes('out of bounds'))) expect({ value, errors }).not.toEqual({ value, errors: expect.arrayContaining([NOT_CONSTANT]) })
      if (errors[0] === NOT_CONSTANT) continue
      expect({ value, runs: check(`${DATA}\nfunc f() { let g = ${value} }`).errors.length === 0 }).toEqual({ value, runs: false })
    }
  }, 60_000)

  test('is no value of a def, whose use or not never changes what is laid out', async () => {
    const lengths = initializers(7)
    const module = (def: string) => `data first = "ab"
      ${DATA}
      ${def}
      global kept = "kept"
      export func f() -> u32 => (kept as *[4]u8)[1] + bytes[2]`
    const [plain] = await build(module(''))
    let taken = 0
    for (let i = 0; i < COUNT / 8; i++) {
      const value = lengths.number()
      const def = `def unused = ${value}`
      const { errors } = check(module(def))
      if (errors.length > 0) {
        expect({ value, said: errors.filter((e) => e.startsWith('def value')).length <= 1 }).toEqual({ value, said: true })
        continue
      }
      taken++
      expect({ value, same: Buffer.compare((await build(module(def)))[0], plain) === 0 }).toEqual({ value, same: true })
      // It is a number wherever it lies: more data before it changes nothing
      const type = check(`${DATA}\ndef n = ${value}\nglobal g = n`).type
      const of = async (before: string) => {
        const [wasm] = await build(`${before}\n${DATA}\ndef n = ${value}\nglobal g = n\nexport func v() -> ${type} => g`)
        return ((await WebAssembly.instantiate(wasm as Uint8Array<ArrayBuffer>)).instance.exports.v as () => unknown)()
      }
      expect({ value, is: await of('data moved = [1:u32, 2, 3]') }).toEqual({ value, is: await of('') })
    }
    expect(taken).toBeGreaterThan(5)
  }, 120_000)
})

// An operation on constants, spelled with plain numbers, with a builtin
// around each, with a def for each, and with a def of a builtin for each
function operations(seed: number) {
  const { below, pick } = random(seed)
  return () => {
    const type = pick('f32', 'f64', 'i32', 'u8', 'u64', 'i64')
    const float = type[0] === 'f'
    const typed = below(3) === 0 ? pick(type, type, float ? 'f32' : 'u32') : null
    const leaf = () => {
      const n = float ? pick('0.0', '1.0', '3.0', '0.1', '0.2', '0.5', '10.0', '3.0e38', '1.0e300', '16777217.0', '1.0e-45') : pick('0', '1', '2', '3', '7', '100', '200', '255', '300', '65536', '4294967295', '9007199254740993')
      return typed ? `${n}:${typed}` : n
    }
    const defs: string[] = []
    const define = (value: string) => `k${defs.push(`def k${defs.length}_ = ${value}`) - 1}_`
    const tree = (d: number): string[] => {
      if (d === 0) {
        const n = leaf()
        return [n, `max(${n}, ${n})`, define(n), define(`min(${n}, ${n})`)]
      }
      const left = tree(below(d))
      if (below(4) === 0) return left.map((l) => `-(${l})`)
      const op = float ? pick('+', '-', '*', '/', '/') : pick('+', '-', '*', '/', '%', '&', '|', '^')
      const right = tree(below(d))
      const around = below(6) === 0 ? (e: string) => `abs(${e})` : float && below(8) === 0 ? (e: string) => `copysign(${e}, ${e})` : (e: string) => `(${e})`
      return left.map((l, i) => around(`(${l}) ${op} (${right[i]})`))
    }
    const spelled = tree(1 + below(3))
    return { type, defs: defs.join('\n'), spelled, named: spelled.map((e) => `def named_ = ${e}`) }
  }
}

describe('a def is the constant it is written as', () => {
  const make = operations(664)
  const cases = [...new Map(Array.from({ length: COUNT / 4 }, make).map((c) => [`${c.type} ${c.spelled[0]}`, c])).values()]
  const bits = (type: string) => (type === 'f32' ? ' asbits u32' : type === 'f64' ? ' asbits u64' : '')
  const result = (type: string) => (type === 'f32' ? 'u32' : type === 'f64' ? 'u64' : type)
  // (`_` ends each name a module declares, for each to have its own in one)
  const uses = {
    local: (type: string, value: string) => `export func v_() -> ${result(type)} {\n  let x: ${type} = ${value}\n  return x${bits(type)}\n}`,
    global: (type: string, value: string) => `global g_: ${type} = ${value}\nexport func v_() -> ${result(type)} => g_${bits(type)}`,
    data: (type: string, value: string) => `data d_: *[1]${type} = [${value}]\nexport func v_() -> ${result(type)} => d_[0]${bits(type)}`,
    operand: (type: string, value: string) => `func of_(x: ${type}) -> ${type} => x + ${value}\nexport func v_() -> ${result(type)} => of_(${type[0] === 'f' ? '1.0' : '1'})${bits(type)}`,
  }

  test('taken or refused alike, with the same bits, however it is spelled', async () => {
    const taken: { use: string; type: string; spelled: string[]; ways: string[] }[] = []
    const apart: unknown[] = []
    let refused = 0
    for (const { type, defs, spelled, named } of cases) {
      const isDef = check(`${defs}\n${named[0]}`).errors.length === 0
      for (const [use, of] of Object.entries(uses)) {
        const ways = [...spelled.map((e) => `${defs}\n${of(type, `(${e})`)}`), ...(isDef ? named.map((def) => `${defs}\n${def}\n${of(type, 'named_')}`) : [])]
        const said = ways.map((source) => check(source).errors.length === 0)
        if (said.some((ok) => ok !== said[0])) apart.push({ use, type, spelled, said })
        else if (said[0]) taken.push({ use, type, spelled, ways })
        else refused++
      }
    }
    for (let from = 0; from < taken.length; from += 100) {
      const batch = taken.slice(from, from + 100)
      const source = batch.flatMap(({ ways }, i) => ways.map((way, j) => way.replace(/\b(k\d+|named|v|g|d|of)_/g, `$1_${i}_${j}`))).join('\n')
      const { instance } = await WebAssembly.instantiate((await watToWasm('def.wat', watOfSource(source))) as Uint8Array<ArrayBuffer>)
      for (const [i, { use, type, spelled, ways }] of batch.entries()) {
        const gave = ways.map((_, j) => {
          try {
            const value = (instance.exports[`v_${i}_${j}`] as () => number | bigint)()
            // Which NaN an operation gives is the machine's choice
            const [exponent, fraction] = type === 'f32' ? [0x7f800000n, 0x7fffffn] : [0x7ff0000000000000n, 0xfffffffffffffn]
            const n = BigInt(value)
            return type[0] === 'f' && (n & exponent) === exponent && (n & fraction) !== 0n ? 'NaN' : String(value)
          } catch {
            return 'trap'
          }
        })
        if (gave.some((value) => value !== gave[0])) apart.push({ use, type, spelled, gave })
      }
    }
    expect(apart).toEqual([])
    expect(taken.length).toBeGreaterThan(cases.length)
    expect(refused).toBeGreaterThan(cases.length / 2)
  }, 120_000)
})

let wasm2c = true
try {
  findWasm2c()
} catch {
  wasm2c = false
}

describe('check, compile, wasm and lib agree', () => {
  const CLI = join(import.meta.dir, 'cli.ts')
  let dir = ''
  beforeAll(async () => { dir = await mkdtemp(join(tmpdir(), 'encantis-const-')) })
  afterAll(() => rm(dir, { recursive: true, force: true }))

  const ways = [['check'], ['compile'], ['wasm', '-o', 'out.wasm'], ...(wasm2c ? [['lib', '-o', 'out', '--checks', 'bounds']] : [])]
  const run = async (source: string) => {
    await writeFile(join(dir, 'a.ents'), source)
    return Promise.all(ways.map(async ([command, ...rest]) => {
      const p = Bun.spawn([process.execPath, CLI, command, join(dir, 'a.ents'), ...rest], { cwd: dir, stdout: 'ignore', stderr: 'ignore' })
      return (await p.exited) === 0
    }))
  }

  test('on what is accepted', async () => {
    expect(await run(`${DATA}\n${taken.map(({ value, type }, i) => `global g${i}: ${type} = ${value}`).join('\n')}\nexport func f() -> u32 => 1`)).toEqual(ways.map(() => true))
  }, 60_000)

  test('on what is refused', async () => {
    const some = [
      'export func f() -> u64 => k(bytes as u64)\nfunc k(comptime x: u64) -> u64 => x',
      'def d = bytes as u64', 'def d = bytes', 'type T = [bytes as u32]u8',
      ...refused.slice(0, 4).map(({ value }) => `global g = ${value}`),
    ]
    for (const source of some) expect({ source, ways: await run(`${DATA}\n${source}`) }).toEqual({ source, ways: ways.map(() => false) })
  }, 60_000)
})
