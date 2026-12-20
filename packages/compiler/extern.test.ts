// type T = extern (...): wasm32's C layout for a struct, and data, literal
// cells and allocations aligned to their type (type-system.md 5.17).

import { describe, expect, test } from 'bun:test'
import { formatEncantis } from './formatter'
import { buildMeta } from './meta'
import { parse } from './parser'
import { typecheck } from './checker'
import { buildDataSection } from './data-pack'
import { alignOf, fieldByteOffset, memoryParts, primitive, slice, structLayout, tuple, byteSize, type ResolvedField } from './types'
import { wasmOfSource, wasmOfWat, watOfSource } from './test-utils'
import { loadModule } from './loader'
import { typecheckProgram } from './checker'
import { programToWat } from './codegen'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

// A program of several files, instantiated with `host` as its host module
async function program(files: Record<string, string>, host: Record<string, unknown>): Promise<WebAssembly.Exports> {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-extern-'))
  try {
    for (const [name, source] of Object.entries(files)) await writeFile(join(dir, name), source)
    const path = join(dir, 'main.ents')
    const load = await loadModule(path, { includeTests: false })
    const checked = typecheckProgram(load.modules, path, { includeTests: false })
    if (checked.errors.length > 0) throw new Error(checked.errors.map((e) => e.message).join('\n'))
    const bytes = await wasmOfWat(programToWat(load.modules, checked.results, path))
    const { instance } = await WebAssembly.instantiate(bytes, { host } as WebAssembly.Imports)
    return instance.exports
  } finally {
    await rm(dir, { recursive: true })
  }
}

async function compileAndInstantiate(source: string): Promise<{ exports: WebAssembly.Exports }> {
  const { instance } = await WebAssembly.instantiate(await wasmOfSource(source))
  return { exports: instance.exports }
}

const field = (name: string, type: ResolvedField['type']): ResolvedField => ({ name, type })
const u8 = primitive('u8')
const u16 = primitive('u16')
const u64 = primitive('u64')

function errorsOf(source: string): string[] {
  const parsed = parse(source)
  if (!parsed.module) return parsed.errors.map((e) => e.message)
  return typecheck(parsed.module).errors.map((e) => e.message)
}

describe('the layout pass', () => {
  test('an extern struct aligns each field and rounds its size up', () => {
    const fdstat = tuple([field('filetype', u8), field('flags', u16), field('base', u64), field('inheriting', u64)], true)
    expect(structLayout(fdstat)).toEqual({ offsets: [0, 2, 8, 16], size: 24 })
    expect(alignOf(fdstat)).toBe(8)
    expect(fieldByteOffset(fdstat, 'base')).toBe(8)
    expect(memoryParts(fdstat)?.map((p) => p.offset)).toEqual([0, 2, 8, 16])
    const tail = tuple([field('a', u64), field('b', u8)], true)
    expect(byteSize(tail)).toBe(16)
  })

  test('a packed struct of the same fields stays packed', () => {
    const packed = tuple([field('filetype', u8), field('flags', u16), field('base', u64)])
    expect(structLayout(packed)).toEqual({ offsets: [0, 1, 3], size: 11 })
  })

  test('a slice in an extern struct is two words, aligned to 4', () => {
    const s = tuple([field('tag', u8), field('bytes', slice(u8))], true)
    expect(structLayout(s)).toEqual({ offsets: [0, 4], size: 12 })
  })
})

describe('extern types', () => {
  test('extern is a keyword, kept by the formatter', () => {
    expect(formatEncantis('type T = extern (a: u8,   b: u32)\n')).toBe('type T = extern (a: u8, b: u32)\n')
    expect(errorsOf('func f(extern: u32) -> u32 => extern').length).toBeGreaterThan(0)
  })

  test('extern (u32) is a struct of one field', async () => {
    const { exports } = await compileAndInstantiate('type One = extern (u32)\nexport func f() -> u32 => sizeof(One) + sizeof((u8, One))')
    expect((exports.f as () => number)()).toBe(4 + 5)                    // the tuple around it is packed
  })

  test('a field with no C layout is refused, also one declared further down', () => {
    expect(errorsOf('type A = extern (x: u8, e: E)\nenum E { X, Y }')).toEqual([
      'field e: E has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them',
    ])
    expect(errorsOf('type A = extern (w: u128)')).toHaveLength(1)
    expect(errorsOf('type A = extern (p: P)\ntype P = (a: u8)')).toHaveLength(1)
    expect(errorsOf('type A = extern (p: [2]B, q: *P, s: []P)\ntype B = extern (a: u8)\ntype P = (a: u8)')).toEqual([])
  })

  test('an extern struct and a packed one of the same fields are apart in memory, and convert as values', async () => {
    expect(errorsOf('type E = extern (a: u8, b: u32)\nfunc f(p: *E) -> *(a: u8, b: u32) => p')).toEqual(['cannot assign *E to *(a: u8, b: u32)'])
    const { exports } = await compileAndInstantiate(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
data e: *mut E = mut (1, 0x01020304)
data p: *mut P = mut (0, 0)
export func f() -> u32 {
  let v: P = e.*
  p.* = e.*
  return v.b + p.b + (p as [*]u8)[1] as u32
}`)
    expect((exports.f as () => number)()).toBe(0x01020304 * 2 + 4)
  })

  test('a struct read out of memory is of the type it is read as', () => {
    // A (x: i8) is no (x: i32): a struct value is never converted, and the
    // load is of the type the pointer says
    expect(errorsOf('type W = (x: i32)\nexport func g(q: *(x: i8)) -> i32 {\n  let p: W = q.*\n  return p.x\n}'))
      .toEqual(['cannot convert (x: i8) to W implicitly: convert its fields'])
    const wat = watOfSource('export func g(q: *(x: i8)) -> i32 {\n  let p = q.*\n  return p.x\n}')
    expect(wat).toContain('(i32.load8_s (local.get $q))')
  })

  test('padding is zero in data, and stores leave it', async () => {
    const { exports } = await compileAndInstantiate(`type T = extern (a: u8, b: u64)
data t: *mut [2]T = mut [(1, 2), (3, 4)]
export func f(i: u32#2) -> u32 {
  t[i].a = 0xFF
  let bytes = t as [*]u8
  return (bytes[16] as u32) + (bytes[17] as u32) * 256 + (bytes[24] as u32) * 65536
}`)
    expect((exports.f as (i: number) => number)(1)).toBe(0xFF + 0 + 4 * 65536)
  })
})

describe('aligned data', () => {
  function sectionOf(source: string) {
    const parsed = parse(source)
    const check = typecheck(parsed.module!)
    return buildDataSection(check.literals, check.types).dataBuilder.result()
  }

  test('each entry starts at a multiple of its alignment, up to 8', () => {
    const section = sectionOf('data a = "abc"\ndata b = [1:u32]\ndata c = [2:u64]\ndata d = [3:u128]')
    expect(section.entries.map((e) => e.offset)).toEqual([8, 12, 16, 24])
  })

  test('shared bytes are shared only where they lie aligned', () => {
    // [2:u16] is the bytes 2, 0, which lie at 9 inside a: it is laid out again
    const section = sectionOf('data a = [1:u8, 2, 0, 0]\ndata b = [2:u16]\ndata c = [1:u8, 2]')
    expect(section.entries.map((e) => e.offset)).toEqual([8, 12])
  })

  test('a literal cell starts aligned', async () => {
    const { exports } = await compileAndInstantiate('data s = "x"\nexport func f(x: u64) -> u32 => (&[x, 0]) as u32')
    expect((exports.f as (x: bigint) => number)(1n) % 8).toBe(0)
  })
})

describe('found in review', () => {
  test('an array read out of memory keeps its own layout', async () => {
    const { exports } = await compileAndInstantiate(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
data e: *[1]E = [(1, 0x01020304)]
export func f() -> u32 {
  let x: [1]P = e.*
  return x[0].b
}`)
    expect((exports.f as () => number)()).toBe(0x01020304)
  })

  test('a generic inferred from an extern struct with a ranged field keeps its layout', async () => {
    const { exports } = await compileAndInstantiate(`type E = extern (a: u8#2, b: u32)
func size(comptime T: type, x: T) -> u32 => sizeof(T)
export func f() -> u32 => size(E(1, 2)) * 10 + size(E, E(1, 2))`)
    expect((exports.f as () => number)()).toBe(88)
  })

  // One memory.fill: the padding holds nothing (reference 11.4)
  test('filling a range with zeros writes the padding', async () => {
    const { exports } = await compileAndInstantiate(`type E = extern (a: u8, b: u32)
data e: *mut [2]E = mut [(1, 2), (3, 4)]
export func f() -> u32 {
  let bytes = e as [*]mut u8
  bytes[1] = 77
  e[..] = E(0, 0)
  return (bytes[1] as u32) * 1000 + e[1].b
}`)
    expect((exports.f as () => number)()).toBe(0)
  })

  test('a pointer to an extern struct is checked for alignment where it is given to the host', async () => {
    const source = `type E = extern (a: u8, b: u32)
type Outer = (tag: u8, e: E)
import "host" "take" func take(p: *E) -> u32
data box: *Outer = (0, (1, 2))
data alone: *E = (1, 2)
export func inside() -> u32 => take(&box.e)
export func aligned() -> u32 => take(alone)`
    const { instance } = await WebAssembly.instantiate(await wasmOfSource(source), { host: { take: (p: number) => p % 4 } })
    expect((instance.exports.aligned as () => number)()).toBe(0)
    expect(() => (instance.exports.inside as () => number)()).toThrow()
  })

  test('an aligned copy of constant bytes is shared', async () => {
    const { exports } = await compileAndInstantiate(`data a = [9:u8]
data b = [1:u8, 0, 0, 0]
data c = [1:u32]
data d = [1:u32]
export func f() -> u32 => (d as u32) - (c as u32) + (c as u32) % 4`)
    expect((exports.f as () => number)()).toBe(0)
  })
})

test('the editor shows an extern struct as declared, extern too', () => {
  const source = 'type Word = u32\ntype E = extern (a: u8, b: Word)\n'
  const built = buildMeta(parse(source).module!, source)
  const e = built.symbols.find((s) => s.name === 'E')
  expect(built.types[e?.type ?? -1].type).toBe('extern (a: u8, b: Word)')
})

describe('found in the second review', () => {
  test('a host function reached through a generic of another module is checked too', async () => {
    const exports = await program({
      'lib.ents': 'export func apply(comptime T: type, comptime cb: (T) -> u32, x: T) -> u32 => cb(x)',
      'main.ents': `type E = extern (a: u8, b: u32)
type Outer = (tag: u8, e: E)
import "./lib" "apply" func apply(comptime T: type, comptime cb: (T) -> u32, x: T) -> u32
import "host" "take" func take(p: *E) -> u32
data box: *Outer = (0, (1, 2))
data alone: *E = (1, 2)
export func inside() -> u32 => apply(*E, take, &box.e)
export func aligned() -> u32 => apply(*E, take, alone) % 4`,
    }, { take: (p: number) => p })
    expect((exports.aligned as () => number)()).toBe(0)
    expect(() => (exports.inside as () => number)()).toThrow()
  })

  test('a slice a host function gives back through a generic of another module is checked (#451)', async () => {
    let given = [8, 4]
    const exports = await program({
      'lib.ents': 'export func call(comptime cb: () -> []u32) -> u32 => cb().len',
      'main.ents': `memory 1
import "./lib" "call" func call(comptime cb: () -> []u32) -> u32
import "host" "get" func get() -> []u32
export func direct() -> u32 => get().len
export func through() -> u32 => call(get)`,
    }, { get: () => given })
    const [direct, through] = [exports.direct as () => number, exports.through as () => number]
    expect([direct(), through()]).toEqual([4, 4])
    given = [0xFFF0, 5]
    expect(() => direct()).toThrow()
    expect(() => through()).toThrow()
  })

  test('a pointer to an extern struct in a struct given to the host is checked', async () => {
    const exports = await program({
      'main.ents': `type E = extern (a: u8, b: u32)
type Outer = (tag: u8, e: E)
type Arg = (p: *E, n: u32)
import "host" "take" func take(arg: Arg) -> u32
data box: *Outer = (0, (1, 2))
export func f() -> u32 => take(Arg(&box.e, 1))`,
    }, { take: (p: number) => p })
    expect(() => (exports.f as () => number)()).toThrow()
  })

  test('none for an optional slice of extern structs reaches the host', async () => {
    const exports = await program({
      'main.ents': `type E = extern (a: u32)
import "host" "take" func take(p: ?[]E) -> u32
export func f() -> u32 => take(none)`,
    }, { take: () => 42 })
    expect((exports.f as () => number)()).toBe(42)
  })
})

describe('found in the third review', () => {
  test('a struct passes for another only where its fields lie alike in memory', () => {
    expect(errorsOf(`type A = extern (buf: *[2]u8, tag: u32)
type B = extern (buf: []u8, tag: u32)
func tag(xs: []B) -> u32 => 0
func f(a: *[1]A) -> u32 => tag(a)`)).toHaveLength(1)
  })

  test('a slice is checked unless it is empty or none, at any address', async () => {
    const exports = await program({
      'main.ents': `type E = extern (x: u32)
import "host" "take" func take(s: []E) -> u32
export func last() -> u32 => take(((0xffffffff:u32) as [*]E, 1))
export func empty() -> u32 => take((3 as [*]E, 0))`,
    }, { take: () => 7 })
    expect(() => (exports.last as () => number)()).toThrow()
    expect((exports.empty as () => number)()).toBe(7)
  })

  test('a pointer in the payload an enum holds is checked', async () => {
    const exports = await program({
      'main.ents': `type E = extern (a: u8, b: u32)
type Outer = (tag: u8, e: E)
enum Arg { Empty, Some(*E), Wide(u64) }
data box: *Outer = (0, (1, 2))
import "host" "take" func take(p: Arg) -> u32
export func some() -> u32 => take(Some(&box.e))
export func wide() -> u32 => take(Wide(9))`,
    }, { take: () => 5 })
    expect(() => (exports.some as () => number)()).toThrow()
    expect((exports.wide as () => number)()).toBe(5)
  })

  test('a ?*E none goes to the host as 0, and is not checked', async () => {
    const exports = await program({
      'main.ents': `type E = extern (x: u32)
import "host" "take" func take(p: ?*E) -> u32
export func f(at: u32) -> u32 => take(none) + take(at as *E)`,
    }, { take: (p: number) => p || 1 })
    expect((exports.f as (at: number) => number)(8)).toBe(9)
    expect(() => (exports.f as (at: number) => number)(9)).toThrow()
  })
})

describe('found in the fourth review', () => {
  test('a *[N]T field does not read as a []T field in memory', () => {
    expect(errorsOf(`type A = extern (v: []*[2]u8)
type B = extern (v: [][]u8)
func length(bs: []B) -> u32 => 0
func f(a: *[1]A) -> u32 => length(a)`)).toHaveLength(1)
  })

  test('an enum in an enum with a 64-bit slot is checked once', async () => {
    const exports = await program({
      'main.ents': `type E = extern (n: u32)
enum Inner { Ptr(*E), Wide(u64) }
enum Outer { Box(Inner) }
import "host" "take" func take(x: Outer) -> u32
export func f(p: u32) -> u32 => take(Box(Ptr(p as *E)))`,
    }, { take: () => 3 })
    expect((exports.f as (p: number) => number)(8)).toBe(3)
    expect(() => (exports.f as (p: number) => number)(9)).toThrow()
  })
})

test('the import a host check calls has a name no module gives (#438)', async () => {
  const exports = await program({
    'lib.ents': `type E = extern (x: u32)
import "host" "take" func take(p: *E) -> u32
export func go() -> u32 => take(8 as *E)`,
    '__host_lib.ents': 'export func take() -> u32 => 1',
    'main.ents': `import "./lib" "go" func go() -> u32
import "./__host_lib" "take" func take() -> u32
export func f() -> u32 => go() + take()`,
  }, { take: (p: number) => p })
  expect((exports.f as () => number)()).toBe(9)
})

describe('found in the fifth review', () => {
  test('an array of a type declared further down is measured', () => {
    expect(errorsOf(`type Rows = *[536870912]E
type E = extern (a: u8, b: u32)
export func f(rows: Rows) -> u32 => rows.len`)).toEqual([expect.stringContaining('is too large: 4294967296 bytes')])
  })

  test('only an optional slice is let through as none', async () => {
    const exports = await program({
      'main.ents': `type E = extern (x: u32)
import "host" "take" func take(s: []E) -> u32
export func f() -> u32 => take(((0xffffffff:u32) as [*]E, 0xffffffff))`,
    }, { take: () => 77 })
    expect(() => (exports.f as () => number)()).toThrow()
  })
})

test('the checked import keeps a name of its own beside unnamed imports', async () => {
  const exports = await program({
    'main.ents': `type E = extern (x: u32)
import "host" "a!" func(p: *E) -> u32
import "host" "a!%host" func() -> u32
import "host" "a!!host" func() -> u32
export func f() -> u32 => 1`,
  }, { 'a!': () => 0, 'a!%host': () => 0, 'a!!host': () => 0 })
  expect((exports.f as () => number)()).toBe(1)
})

describe('found in the sixth review', () => {
  test('a pointer to an array type declared further down steps by its element', async () => {
    const { instance } = await WebAssembly.instantiate(await wasmOfSource(`type E = extern (a: u8, b: u32)
type Box = extern (p: *Row)
type Row = [2]E
data a: *[2]E = [(1, 42), (2, 43)]
data box: *Box = (p: a)
export func f() -> u32 => box.p[1].b`))
    expect((instance.exports.f as () => number)()).toBe(43)
  })

  test('a constructor laid out in a cell is the struct it names', () => {
    const errors = errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
func offset(p: *P) -> u32 => 0
func f() -> u32 => offset(&E(1, 42))
func g() -> u32 => offset(&P(1, 42))`)
    expect(errors).toEqual([expect.stringContaining('cannot convert *E to *P')])
  })

  test('a string fills no address and no padding', () => {
    expect(errorsOf(`type E = extern (p: *u8)
data x: *[1]E = "ABCD"`)).toEqual([expect.stringContaining('cannot use a string literal as *u8')])
    expect(errorsOf(`type E = extern (a: u8, b: u32)
data e: *[1]E = "ABCDEFGH"`)).toEqual([expect.stringContaining('cannot use a string literal as E')])
    expect(errorsOf(`type E = extern (a: u32, b: u32)
data e: *[1]E = "ABCDEFGH"`)).toEqual([])
  })
})

describe('found in the seventh review', () => {
  test('a constructor of a generic type or with fields laid out apart keeps its pointer', () => {
    expect(errorsOf(`type E = extern (a: u8, b: u32)
func Pair(comptime T: type) -> type => (a: u8, b: T)
func take(p: *E) -> u32 => 7
func f() -> u32 => take(&Pair(u32)(1, 42))`)).toEqual([expect.stringContaining('cannot convert *Pair(u32) to *E')])
    expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
type A = (v: E)
type B = (v: P)
func take(x: *A) -> u32 => 9
func f() -> u32 => take(&B(P(1, 42)))`)).toEqual([expect.stringContaining('cannot convert *B to *A')])
  })

  test('a string is no floats', () => {
    expect(errorsOf('data fs: *[1]f32 = "ABCD"')).toEqual([expect.stringContaining('cannot use a string literal as f32')])
  })

  test('a pointer to an array type declared further down has its length', async () => {
    const { instance } = await WebAssembly.instantiate(await wasmOfSource(`type Box = extern (p: *Row)
type Row = [2]u32
data a: *[2]u32 = [42, 43]
data box: *Box = (p: a)
export func count() -> u32 => box.p.len
export func pick(i: u32) -> u32 => box.p[i] ?? 99
export func branch(i: u32) -> u32 { if let v = box.p[i] { return v } return 99 }`))
    const e = instance.exports as Record<string, (i?: number) => number>
    expect([e.count(), e.pick(1), e.branch(1), e.pick(2)]).toEqual([2, 43, 43, 99])
  })
})

describe('found in the eighth review', () => {
  test('a literal that names its struct is that struct in data and under &', () => {
    expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
data p: *P = E(1, 42)`)).toEqual([expect.stringContaining('cannot convert *E to *P')])
    expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
func take(p: *P) -> u32 => 0
func f() -> u32 => take(&((1, 42):E))`)).toEqual([expect.stringContaining('cannot convert *E to *P')])
    expect(errorsOf(`type E = extern (a: u8, b: u32)
data e: *E = E(1, 42)
data q: *E = (1, 42):E`)).toEqual([])
  })

  test('the address of an element through a named array type', async () => {
    const { instance } = await WebAssembly.instantiate(await wasmOfSource(`type Box = (p: *Row)
type Row = [2]u32
data a: *[2]u32 @ 64 = [42, 43]
data box: *Box @ 128 = (p: a)
export func f() -> u32 => (&box.p[1]) as u32`))
    expect((instance.exports.f as () => number)()).toBe(68)
  })

  test('a string fills no address in rows', () => {
    expect(errorsOf('data x: *[1][1]*u8 = "ABCD"')).toEqual([expect.stringContaining('cannot use a string literal as *u8')])
  })
})

describe('found in the ninth review', () => {
  test('a mut cell written with its struct keeps its layout', () => {
    expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
type Box = (p: *mut P)
data box: *Box = (p: mut (1, 42):E)`)).toEqual([expect.stringContaining('cannot convert *E to *mut P')])
  })

  test('a string is no rows of floats', () => {
    expect(errorsOf('data a: *[1][1]f32 = "ABCD"')).toEqual([expect.stringContaining('cannot use a string literal as f32')])
  })

  test('a named array type is an array where an element is stored and checked', async () => {
    const { instance } = await WebAssembly.instantiate(await wasmOfSource(`type Box = (p: *Row)
type Row = [2]u32
type Ptrs = (p: *Pair)
type Pair = [2]*u32
data n: *u32 = 42
data row: *[2]*u32 = [n, n]
data ptrs: *Ptrs = (p: row)
export func f(x: u32) -> u32 {
  let b: *Box = &(p: &[x, 2])
  return b.p[0]
}
export func g(i: u32) -> u32 {
  if let p = ptrs.p[i] { return p.* }
  return 0
}`))
    const e = instance.exports as Record<string, (x: number) => number>
    expect([e.f(1), e.g(1), e.g(2)]).toEqual([1, 42, 0])
  })
})

test('a pointer written on a data value is given for the one declared (#447)', () => {
  expect(errorsOf('data q: *[1]u32 = "ABCD":*[4]u8')).toEqual(['cannot assign *[4]u8 to *[1]u32'])
  expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
data q: *[1]E = [(1, 2)]:*[1]P`)).toEqual([expect.stringContaining('cannot assign *[1]P to *[1]E')])
  expect(errorsOf('data s: []u8 = "abc":*[3]u8')).toEqual([])
})

describe('found in the last review', () => {
  test('an array written on a data value with its struct is that array', () => {
    expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
data a: *[2]P = [(1, 42), (2, 43)]:[2]E`)).toEqual([expect.stringContaining('cannot assign *[2]E to *[2]P')])
    expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
data q: *[1]E = [(1, 42)]:[1]P`)).toEqual([expect.stringContaining('cannot assign *[1]P to *[1]E')])
    expect(errorsOf(`data x: *[3]u8 = [1, 2, 3]:[3]u8
data y: []u8 = [1, 2]:[2]u8`)).toEqual([])
  })

  test('an import whose input is a type name takes its fields, checked at the host', async () => {
    const exports = await program({
      'main.ents': `type E = extern (x: u32)
type Arg = (p: *E, n: u32)
import "host" "take" func take Arg -> u32
export func f(at: u32) -> u32 => take(Arg(at as *E, 1))`,
    }, { take: (p: number, n: number) => p + n })
    expect((exports.f as (at: number) => number)(8)).toBe(9)
    expect(() => (exports.f as (at: number) => number)(9)).toThrow()
  })
})

test('an array written on a data value is given for a slice declared, and a mut one is as mutable', () => {
  expect(errorsOf(`type E = extern (a: u8, b: u32)
type P = (a: u8, b: u32)
data a: []P = [(1, 42)]:[1]E
export func f() -> u32 => a.ptr[0].b`)).toEqual([expect.stringContaining('cannot assign *[1]E to []P')])
  expect(errorsOf(`data a: *mut [2]u32 = mut [1, 2]:[2]u32
export func f() -> u32 => a[1]`)).toEqual([])
  expect(errorsOf(`data q: *[1]u32 = "ABCD":*[4]u8
export func f() -> u32 => q.len`)).toEqual(['cannot assign *[4]u8 to *[1]u32'])
})

// #466: the name took the type written on the value
test('a data is of the type declared, whatever type is written on its value', () => {
  const first = 'func first(p: *[1]u8) -> u8 => p[0]\nexport func f() -> u8 => first(a)'
  for (const value of ['[7]', '[7]:*[1]u8', '[7]:[1]u8', '[7]:[]u8']) {
    expect(errorsOf(`data a: []u8 = ${value}\n${first}`)).toEqual([expect.stringContaining('cannot assign []u8 to *[1]u8')])
    expect(errorsOf(`data a: []u8 = ${value}\nexport func f() -> u32 => a.len`)).toEqual([])
  }
  expect(errorsOf(`data a = [7]:*[1]u8\n${first}`)).toEqual([])
  // The type written on the value still holds the value
  expect(errorsOf('data a: []u32 = [1, 9]:[]u32#4')).toEqual([expect.stringContaining('cannot assign int(9) to u32#4')])
  expect(errorsOf('data a: []u32 = [1, 2]:[]u32#4\nexport func f() -> u32#4 => a.ptr[0]')).toEqual([expect.stringContaining('cannot assign u32 to u32#4')])
})
