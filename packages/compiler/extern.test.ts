// type T = extern (...): wasm32's C layout for a struct, and data, literal
// cells and allocations aligned to their type (type-system.md 5.17).

import { describe, expect, test } from 'bun:test'
import { formatEncantis } from './formatter'
import { parse } from './parser'
import { typecheck } from './checker'
import { buildDataSection } from './data-pack'
import { alignOf, fieldByteOffset, memoryParts, primitive, slice, structLayout, tuple, byteSize, type ResolvedField } from './types'
import { wasmOfSource, watOfSource } from './test-utils'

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

  test('a named struct read out of memory keeps the layout it is read with', () => {
    // A (x: i8) is not loaded as the (x: i32) it is given for
    const wat = watOfSource('type W = (x: i32)\nexport func g(q: *(x: i8)) -> i32 {\n  let p: W = q.*\n  return p.x\n}')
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
