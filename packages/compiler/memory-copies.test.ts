// A value copied from one place in memory to another is moved as its bytes,
// padding and all (reference 11.4, #690).

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource, watOfSource } from './test-utils'

const TYPES = `type V3 = (x: f32, y: f32, z: f32)
type Name = (id: u16, name: []u8, at: V3)
type C = extern (a: u8, b: u32, c: u16)
type Tail = extern (a: u64, b: u8)
enum Dir { North, East, South, West }
enum Same { A(x: u32, y: u32, z: u32), B(f: f32, g: f32, h: f32) }
type Other = (z: f32, y: f32, x: f32)
enum Color { Red, Grey(b: u8), Rgb(r: u8, g: u8, b: u8) }
enum Json { Null, Boolean(bool), Number(f64), Text([]u8) }
`

async function run(source: string, imports: WebAssembly.Imports = {}) {
  const module = new WebAssembly.Module(new Uint8Array(await wasmOfSource(source)))
  const exports = new WebAssembly.Instance(module, imports).exports as Record<string, (...args: number[]) => unknown> & { memory: WebAssembly.Memory }
  return { exports, bytes: new Uint8Array(exports.memory.buffer) }
}

// The WAT of a function
const body = (wat: string, name: string) => new RegExp(`\\(func \\$${name} [\\s\\S]*?\\n  \\)`).exec(wat)?.[0] ?? ''

describe('a copy from memory to memory', () => {
  const cases: [type: string, size: number][] = [
    ...[1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 31, 64, 200].map((n): [string, number] => [`[${n}]u8`, n]),
    ['V3', 12], ['Name', 22], ['(a: u8, b: u32, c: bool)', 6], ['[]u8', 8], ['(a: []u8, b: u8)', 9], ['[3][5]i16', 30],
    ['[4]V3', 48], ['[5]Dir', 5], ['(d: Dir, e: u64)', 9], ['[2]?*u32', 8], ['[3](u8, f64)', 27],
    ['u128', 16], ['u256', 32], ['u512', 64], ['[2]u128', 32], ['(a: u8, b: u256)', 33],
    // With padding
    ['C', 12], ['Tail', 16], ['[2]Tail', 32], ['[5]C', 60], ['(a: u8, c: C, t: Tail)', 29], ['Color', 4], ['[3]Color', 12], ['(a: u8, c: Color)', 5], ['Json', 9],
  ]
  for (const [type, size] of cases) {
    test(`${type} is the bytes there were, wherever the two lie`, async () => {
      const { exports, bytes } = await run(`${TYPES}type Box = (before: u32, v: ${type}, after: u8)
export memory 1
export func whole(p: *mut ${type}, q: *${type}) { p.* = q.* }
export func field(p: *mut Box, q: *Box) { p.v = q.v }
export func item(p: [*]mut ${type}, i: u32, j: u32) { p[i] = p[j] }
export func range(p: *mut [2]${type}, q: *(u8, [2]${type})) { p[..] = q.1 }
export func ranges(p: *mut [2]${type}, q: *[2]${type}) { p[..] = q[..] }
export func array(p: *mut [2]${type}, q: *[2]${type}) { p[..] = q.* }
`)
      const check = (call: () => void, moves: [target: number, source: number][]) => {
        for (let i = 0; i < 4096; i++) bytes[i] = (i * 89 + (i >> 8) * 7 + 13) & 255
        const was = bytes.slice(0, 4096)
        const want = was.slice()
        for (const [t, s] of moves) want.set(was.subarray(s, s + size), t)
        call()
        expect(Buffer.compare(bytes.slice(0, 4096), want)).toBe(0)
      }
      for (const by of [0, 1, 3, 4, 8, size, 1000]) {
        check(() => exports.whole(1024 + by, 1024), [[1024 + by, 1024]])
        check(() => exports.whole(1024, 1024 + by), [[1024, 1024 + by]])
        check(() => exports.field(1024 + by, 1024), [[1028 + by, 1028]])
        check(() => exports.field(1024, 1024 + by), [[1028, 1028 + by]])
        // Each way to write it does the same
        for (const name of ['ranges', 'array']) {
          check(() => exports[name](1024 + by, 1024), [[1024 + by, 1024], [1024 + by + size, 1024 + size]])
          check(() => exports[name](1024, 1024 + by), [[1024, 1024 + by], [1024 + size, 1024 + size + by]])
        }
      }
      check(() => exports.item(512, 2, 1), [[512 + 2 * size, 512 + size]])
      check(() => exports.range(512, 601), [[512, 602], [512 + size, 602 + size]])
      // The last bytes of memory are read and written, and none past them
      for (const [p, q] of [[65536 - size, 64], [64, 65536 - size]]) {
        bytes.fill(0, 0, 4096)
        bytes.fill(0, 65536 - 400)
        for (let i = 0; i < size; i++) bytes[q + i] = 1
        exports.whole(p, q)
        expect(bytes.subarray(p, p + size).every((b) => b === 1)).toBe(true)
        expect(() => exports.whole(p === 64 ? 64 : p + size, q === 64 ? 64 : q + size)).toThrow()
      }
    })
  }

  test('the target is evaluated before the source, each once', async () => {
    const log: string[] = []
    const { exports, bytes } = await run(`type S = (id: u8, items: [40]u8)
import "env" "at" func at(x: u32) -> u32
export memory 1
func place(x: u32) -> *mut S => at(x) as *mut S
data ps = mut [100 as *mut S]
export func go() { ps[at(0) % 1].items = place(200).items }
export func moved() {
  let p = 100 as *mut S
  p.items = (if p.id == 3 { p = 400 as *mut S  200 as *S } else { 300 as *S }).items
}
`, { env: { at: (x: number) => { log.push(String(x)); return x } } })
    bytes.fill(5, 200, 241)
    exports.go()
    expect(log).toEqual(['0', '200'])
    expect([bytes[100], bytes[101], bytes[140], bytes[141]]).toEqual([0, 5, 5, 0])
    bytes.fill(0, 100, 141)
    bytes[100] = 3
    exports.moved()
    expect([bytes[101], bytes[401]]).toEqual([5, 0])
  })

  test('a memory.copy that traps writes nothing', async () => {
    const { exports, bytes } = await run(`type S = [100]u32
export memory 1
export func go(at: u32, of: u32) {
  let p = at as *mut S
  p.* = (of as *S).*
}
`)
    bytes.fill(9, 8, 408)
    expect(() => exports.go(65536 - 200, 8)).toThrow()
    expect(() => exports.go(1000, 65536 - 200)).toThrow()
    expect(bytes.indexOf(9, 408)).toBe(-1)
  })

  test('a value of any size takes no registers', async () => {
    const source = `type S = (id: u32, items: [1000000]u8)
export memory 40
export func go(p: *mut S, q: *S) { p.items = q.items }
export func all(p: *mut S, q: *S) { p.* = q.* }
export func range(p: *mut [1000000]u8, q: *S) { p[..] = q.items }
`
    const { exports, bytes } = await run(source)
    expect((await wasmOfSource(source)).length).toBeLessThan(400)
    bytes.fill(7, 1100000, 2100004)
    exports.go(8, 1100000)
    expect([bytes[11], bytes[12], bytes[1000011], bytes[1000012]]).toEqual([0, 7, 7, 0])
  })
})

describe('a literal of one byte written to memory', () => {
  for (const [type, value, size, byte] of [
    ['[100]u8', '[7; 100]', 100, 7], ['[5]u32', '[0; 5]', 20, 0], ['V3', '(0.0, 0.0, 0.0)', 12, 0], ['(a: u32, b: u32)', '(b: 0, a: 0)', 8, 0],
    ['[40]i16', '[-1; 40]', 80, 255], ['[3][7]u8', '[[2; 7]; 3]', 21, 2], ['(a: u64, b: [20]u8)', '(0, [0; 20])', 28, 0], ['[2]u256', '[0; 2]', 64, 0],
  ] as const) {
    test(`${value} in a ${type}`, async () => {
      const { exports, bytes } = await run(`${TYPES}type Box = (before: u32, v: ${type}, after: u8)
export memory 1
export func go(p: *mut Box) { p.v = ${value} }
`)
      bytes.fill(0x55, 0, 4096)
      exports.go(1024)
      const want = new Uint8Array(4096).fill(0x55)
      want.fill(byte, 1028, 1028 + size)
      expect(Buffer.compare(bytes.slice(0, 4096), want)).toBe(0)
    })
  }
  // Values that are not one byte over and over
  test('any other literal is stored as its parts', async () => {
    const { exports, bytes } = await run(`${TYPES}export memory 1
export func a(p: *mut [20]u32) { p.* = [1; 20] }
export func b(p: *mut V3) { p.* = (-0.0, 0.0, 0.0) }
export func c(p: *mut C) { p.* = (1, 0, 0) }
`)
    exports.a(8)
    expect([...bytes.subarray(8, 16)]).toEqual([1, 0, 0, 0, 1, 0, 0, 0])
    exports.b(200)
    expect([...bytes.subarray(200, 206)]).toEqual([0, 0, 0, 0x80, 0, 0])
    bytes.fill(0xee, 300, 312)
    exports.c(300)
    expect([...bytes.subarray(300, 312)]).toEqual([1, 0xee, 0xee, 0xee, 0, 0, 0, 0, 0, 0, 0xee, 0xee])
  })
})

describe('the instructions of a copy', () => {
  const ops = (source: string, name = 'f') => (body(watOfSource(source), name).match(/(?<=\()[\w.]+\.(load|store|copy|fill)\w*/g) ?? []).sort().join(' ')
  const copy = (type: string) => ops(`${TYPES}func f(p: *mut ${type}, q: *${type}) { p.* = q.* }`)

  test('up to five parts are as few loads and stores as cover them, six a memory.copy', () => {
    expect(copy('u32')).toBe('i32.load i32.store')
    expect(copy('[]u8')).toBe('i64.load i64.store')
    expect(copy('V3')).toBe('i32.load i32.store i64.load i64.store')
    expect(copy('[2]u64')).toBe('i64.load i64.load i64.store i64.store')
    expect(copy('[5]u8')).toBe('i32.load i32.load8_u i32.store i32.store8')
    expect(copy('[5]u32')).toBe('i32.load i32.store i64.load i64.load i64.store i64.store')
    expect(copy('[6]u8')).toBe('memory.copy')
    expect(copy('[8]u8')).toBe('i64.load i64.store')
    expect(copy('[3]u128')).toBe('memory.copy')
    // Padding is moved with what it is in
    expect(copy('C')).toBe('i32.load i32.store i64.load i64.store')
    expect(copy('Tail')).toBe('i64.load i64.load i64.store i64.store')
    expect(copy('Color')).toBe('i32.load i32.store')
    expect(copy('[1000]C')).toBe('memory.copy')
  })

  test('a zero of six parts is a memory.fill, and of fewer wide stores', () => {
    const zero = (type: string, value: string) => ops(`${TYPES}func f(p: *mut ${type}) { p.* = ${value} }`)
    expect(zero('V3', '(0.0, 0.0, 0.0)')).toBe('i32.store i64.store')
    expect(zero('[6]u32', '[0; 6]')).toBe('memory.fill')
    expect(zero('[8]u8', '[0; 8]')).toBe('i64.store')
    expect(zero('C', '(0, 0, 0)')).toBe('i32.store i64.store')
    expect(zero('[9]C', '[(0, 0, 0); 9]')).toBe('memory.fill')
    expect(zero('V3', '(0.0, 1.0, 0.0)')).toBe('f32.store f32.store f32.store')
  })

  test('a fill of zeros is a memory.fill, also of elements with padding', () => {
    const fill = (type: string, value: string) => ops(`${TYPES}func f(p: *mut [9]${type}) { p[..] = ${value} }`)
    expect(fill('C', '(0, 0, 0)')).toBe('memory.fill')
    expect(fill('Color', 'Red')).toBe('memory.fill')
    expect(fill('(c: Color, n: u32)', '(Red, 0)')).toBe('memory.fill')
    expect(fill('C', '(1, 0, 0)')).toBe('i32.store i32.store16 i32.store8')
    expect(fill('Color', 'Grey(0)')).toBe('i32.store8 i32.store8')
  })

  test('any place is copied so', () => {
    const b = `${TYPES}type Box = (id: u8, v: V3, rows: [4][7]u8, names: [2]Name)
data here: *mut Box = mut (1, (0.0, 0.0, 0.0), [[0; 7]; 4], [(0, "a", (0.0, 0.0, 0.0)), (1, "b", (0.0, 0.0, 0.0))])
`
    const of = (args: string, code: string) => ops(`${b}func f(${args}) { ${code} }`)
    expect(of('p: *mut Box, q: *Box', 'p.rows = q.rows')).toBe('memory.copy')
    expect(of('p: *mut Box', 'p.rows = here.rows')).toBe('memory.copy')
    expect(of('q: *Box', 'here.* = q.*')).toBe('memory.copy')
    expect(of('p: *mut Box, i: u32#4, j: u32#4', 'p.rows[i] = p.rows[j]')).toBe('memory.copy')
    expect(of('p: *mut Box, i: u32#2', 'p.names[i] = p.names[1]')).toBe('memory.copy')
    expect(of('p: *mut Box, q: *Box', 'p.names[..] = q.names')).toBe('memory.copy')
    expect(of('p: *mut Box, q: *V3', 'p.v = q.*')).toBe('i32.load i32.store i64.load i64.store')
  })

  test('other fields, or wider ones, are read and stored one by one', () => {
    expect(ops(`${TYPES}func f(p: *mut V3, q: *Other) { p.* = (x: q.x, y: q.y, z: q.z) }`)).toBe('f32.load f32.load f32.load f32.store f32.store f32.store')
    expect(ops(`${TYPES}func f(p: *mut [2]u64, q: *[2]u32) { p.* = [q[0], q[1]] }`)).not.toContain('copy')
  })
})

// The value of a `??` whose sides both lie in memory lies in one of the two
// places: one address is picked, and what is read is read there (#711).
describe('the one of two places that a ?? gives', () => {
  const HEAD = `export memory 1
type P = (a: u8, b: u32, c: u16)
type B = (rows: [4][8]u8, ps: [4]P, ss: [4][]u8, ptrs: [4]*u8, wide: [4][8]u16)
global calls: u32 = 0
func next() -> u32#4 { calls += 1  return calls & 3 }
`
  const bodyOf = (body: string) => {
    const wat = watOfSource(`${HEAD}export func f(p: *mut B, q: *B, xs: []P, n: u32, i: u32#4) -> u32 { ${body} }`)
    return wat.slice(wat.indexOf('(func $f '), wat.indexOf('\n)', wat.indexOf('(func $f ')))
  }
  const count = (text: string, what: RegExp) => text.match(what)?.length ?? 0
  for (const [body, loads, copies] of [
    ['return (p.rows[n] ?? p.rows[i])[1]', 1, 0],
    ['return (p.ps[n] ?? p.ps[i]).c', 1, 0],
    ['return (p.ps[n] ?? (q.ps[n] ?? p.ps[i])).c', 1, 0],
    ['return (xs[n] ?? q.ps[0]).b', 1, 0],
    ['return (p.ss[n] ?? p.ss[i]).len', 1, 0],
    ['let r = p.ps[n] ?? p.ps[i]  return r.b + r.a', 3, 0],
    ['p.rows[i] = p.rows[n] ?? q.rows[0]  return 0', 1, 0],
    ['p.wide[i] = p.wide[n] ?? q.wide[0]  return 0', 0, 1],
    // A side that is a literal, a call or of another type is in no such place
    ['return (p.rows[n] ?? [0; 8])[1]', 8, 0],
  ] as const) {
    test(body, () => {
      const text = bodyOf(body)
      expect([count(text, /\.load/g), count(text, /memory\.copy/g)]).toEqual([loads, copies])
    })
  }

  test('what it reads, and which side runs', async () => {
    const bytes = await wasmOfSource(`${HEAD}export func part(p: *B, n: u32, i: u32#4) -> u32 => (p.rows[n] ?? p.rows[i])[7]
export func lazy(p: *B, n: u32) -> u32 { let r = p.rows[n] ?? p.rows[next()]  return r[0] + calls * 1000 }
export func copy(p: *mut B, n: u32) { p.rows[1] = p.rows[n] ?? p.rows[0] }
`)
    const e = new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array(bytes))).exports as Record<string, (...args: number[]) => number> & { memory: WebAssembly.Memory }
    const memory = new Uint8Array(e.memory.buffer)
    for (let k = 0; k < 32; k++) memory[64 + k] = k
    expect([e.part(64, 2, 1), e.part(64, 4, 1), e.part(64, -1, 3)]).toEqual([23, 15, 31])
    // The fallback's call is made only where the index is out of range
    expect([e.lazy(64, 3), e.lazy(64, 9), e.lazy(64, 0)]).toEqual([24, 1008, 1000])
    e.copy(64, 3)
    expect([...memory.subarray(72, 80)]).toEqual([24, 25, 26, 27, 28, 29, 30, 31])
    e.copy(64, 4)
    expect([...memory.subarray(72, 80)]).toEqual([0, 1, 2, 3, 4, 5, 6, 7])
  })
})

describe('a literal with parts that are copied', () => {
  test('reads all of them before it writes any', async () => {
    const { exports, bytes } = await run(`${TYPES}type Two = (a: V3, n: u8, b: V3)
type Long = (a: [9]u8, b: [9]u8)
export memory 1
export func swap(p: *mut Two) { p.* = (p.b, 7, p.a) }
export func long(p: *mut Long) { p.* = (p.b, p.a) }
export func shift(p: *mut [3]V3) { p.* = [p[1], p[2], p[0]] }
`)
    const fill = (n: number) => { for (let i = 0; i < n; i++) bytes[64 + i] = i }
    const now = (n: number) => [...bytes.subarray(64, 64 + n)]
    const from = (at: number, n: number) => Array.from({ length: n }, (_, i) => at + i)
    fill(25)
    exports.swap(64)
    expect(now(25)).toEqual([...from(13, 12), 7, ...from(0, 12)])
    fill(18)
    exports.long(64)
    expect(now(18)).toEqual([...from(9, 9), ...from(0, 9)])
    fill(36)
    exports.shift(64)
    expect(now(36)).toEqual([...from(12, 24), ...from(0, 12)])
  })
})

// What a copy is has one answer (sameInMemory): what is converted on its way,
// or lies in another way there, is never moved as bytes, however it is written
describe('a value that changes on its way', () => {
  // Each two types with their sizes, the same registers and other bytes
  for (const [from, wide, as, to] of [
    ['u8', 1, 'u16#256', 2], ['u8', 1, 'u32#256', 4], ['u16', 2, 'u32#65536', 4], ['u16#256', 2, 'u8', 1], ['u32#256', 4, 'u8', 1],
  ] as const) {
    for (const n of [1, 2, 3, 5, 6, 8, 20]) {
      test(`${n} ${from} as ${as}`, async () => {
        const { exports, bytes } = await run(`type B = (id: u8, v: [${n}]${as})
type S = (id: u8, v: [${n}]${from})
export memory 1
export func range(p: *mut [${n}]${as}, q: *[${n}]${from}) { p[..] = q.* : [${n}]${as} }
export func part(p: *mut [${n}]${as}, q: *[${n}]${from}, k: u32) { p[..k] = q.* : [${n}]${as} }
export func whole(p: *mut [${n}]${as}, q: *[${n}]${from}) { p.* = q.* : [${n}]${as} }
export func field(p: *mut B, q: *S) { p.v = (q.v) : [${n}]${as} }
`)
        for (const [name, off] of [['range', 0], ['part', 0], ['whole', 0], ['field', 1]] as const) {
          // also where the source is the last bytes of memory
          for (const q of [700, 65536 - n * wide - off]) {
            bytes.fill(0xee)
            const values = Array.from({ length: n }, (_, i) => (i * 37 + 5) % 256)
            values.forEach((v, i) => { for (let b = 0; b < wide; b++) bytes[q + off + i * wide + b] = b === 0 ? v : 0 })
            exports[name](64, q, n)
            const want = values.flatMap((v) => Array.from({ length: to }, (_, b) => (b === 0 ? v : 0)))
            expect([...bytes.subarray(64 + off, 64 + off + want.length)]).toEqual(want)
            expect([bytes[63 + off], bytes[64 + off + want.length]]).toEqual([0xee, 0xee])
          }
        }
      })
    }
  }
})

// Codegen holds in registers what the checker counted, so a function that
// passes the check is one an engine takes
describe('a module that passes the check loads in an engine', () => {
  // A literal that is one memory.fill takes no registers, and any other its own
  test('a literal of one byte can be of any size', async () => {
    for (const [type, value, fits] of [
      ['[60000]u8', '[0; 60000]', true], ['[60000]u32', '[(0xffffffff); 60000]', true], ['[60000]f32', '[0.0; 60000]', true], ['[300][300]bool', '[[true; 300]; 300]', true], ['[60000]C', '[(0, 0, 0); 60000]', true],
      ['Big', '(0, [0; 60000])', true], ['Big', 'Big(0, [0; 60000])', true], ['Big', '(items: [0; 60000], id: 0)', true], ['Big', '([0; 60000], 0)', false], ['Big', '(1, [0; 60000])', false],
      ['[60000]u32', '[1; 60000]', false], ['[60000]f32', '[-0.0; 60000]', false], ['[60000]f32', '[1.0; 60000]', false],
    ] as const) {
      const source = `${TYPES}type Big = (id: u32, items: [60000]u8)\nexport memory 1\nexport func f(p: *mut ${type}) { p.* = ${value} }\n`
      const parsed = parse(source)
      expect([value, typecheck(parsed.module!).errors.length === 0]).toEqual([value, fits])
      if (!fits) continue
      const wasm = new Uint8Array(await wasmOfSource(source))
      expect(wasm.length).toBeLessThan(200)
      new WebAssembly.Module(wasm)
    }
  })
  const N = 50001
  const types = [
    `[${N}]u8`, `[${N}]u32`, `[${N}]C`, `[${N}]Tail`, `[2][${N}]u8`, `[${N}]Color`, `[${N}]Same`, `(a: [${N}]u8, b: u8)`, `[${N}](x: u8, y: u32)`, `[${N - 2}]u8`, '[300]C', '[6]u8',
  ]
  const bodies: [name: string, args: (t: string) => string, code: (t: string) => string][] = [
    ['p.* = q.*', (t) => `p: *mut ${t}, q: *${t}`, () => 'p.* = q.*'],
    ['p.v = q.v', () => 'p: *mut Held, q: *Held', () => 'p.v = q.v'],
    ['p[1] = p[0]', (t) => `p: *mut [2]${t}`, () => 'p[1] = p[0]'],
    ['p.* = q.* : T', (t) => `p: *mut ${t}, q: *${t}`, (t) => `p.* = q.* : ${t}`],
    ['p[..] = q.*', (t) => `p: *mut [2]${t}, q: *[2]${t}`, () => 'p[..] = q.*'],
    ['p[..n] = q.*', (t) => `p: [*]mut ${t}, q: *[2]${t}, n: u32`, () => 'p[..n] = q.*'],
    ['a fill', (t) => `p: *mut [2]${t}, q: *${t}`, () => 'p[..] = q.*'],
    ['p[..] = q[..]', (t) => `p: *mut [2]${t}, q: *[2]${t}`, () => 'p[..] = q[..]'],
    ['a let', (t) => `p: *mut ${t}, q: *${t}`, () => 'let v = q.*\n  p.* = v'],
    ['a part of a literal', (t) => `p: *mut (a: u8, v: ${t}), q: *${t}`, () => 'p.* = (1, q.*)'],
    ['twice', (t) => `p: *mut ${t}, q: *${t}`, () => 'p.* = q.*\n  p.* = q.*'],
  ]
  for (const type of types) {
    test(type, async () => {
      let loaded = 0
      for (const [name, args, code] of bodies) {
        const source = `${TYPES}type Held = (id: u8, v: ${type})
export memory 1
export func f(${args(type)}) {
  ${code(type)}
}
`
        const parsed = parse(source)
        expect(parsed.errors).toEqual([])
        if (parsed.module && typecheck(parsed.module).errors.length > 0) continue
        const wasm = new Uint8Array(await wasmOfSource(source))
        expect([name, WebAssembly.validate(wasm)]).toEqual([name, true])
        new WebAssembly.Module(wasm)
        loaded++
      }
      expect(loaded).toBeGreaterThan(0)
    }, 60000)
  }
})
