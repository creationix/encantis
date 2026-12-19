// A literal laid out as data costs what its bytes do, and one that can't be
// in a module is refused before its bytes are written (reference 2.12, #688).
// Nothing here takes more than a few MB: written out, each refused literal is
// gigabytes.

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { BuildError, moduleToWat } from './codegen'
import { buildDataSection, dataToWat, type DataSection } from './data-pack'
import { buildMeta } from './meta'
import { parse } from './parser'

const TYPES = 'type P = (x: u8, y: u32)\n'
const errorsOf = (source: string) => typecheck(parse(TYPES + source).module!).errors.map((e) => e.message)

function watOf(source: string): string {
  const { module } = parse(TYPES + source)
  const check = typecheck(module!)
  expect(check.errors.map((e) => e.message)).toEqual([])
  return moduleToWat(module!, check)
}

function sectionOf(source: string): DataSection {
  const { module } = parse(TYPES + source)
  const check = typecheck(module!)
  expect(check.errors.map((e) => e.message)).toEqual([])
  return buildDataSection(check.literals, check.types, check).dataBuilder.result()
}

const held = (bytes: number) => `the module would hold at least ${bytes} bytes of data, more than the 1073741824 (1 GiB) a wasm module can be`
const taken = (bytes: number) => `the data takes at least ${bytes} bytes of memory, more than the 4294967296 (4 GiB) a wasm memory can hold`
const segments = (count: number) => `the data is at least ${count} data segments, more than the 100000 a wasm module can have`

describe('a literal over a limit is one error that says its size and the limit', () => {
  test.each([
    ['a repeat', 'data d = [1:u8; 4000000000]', held(4000000000)],
    ['one byte over', 'data d = [1:u8; 1073741825]', held(1073741825)],
    ['of wider numbers', 'data d = [1:u64; 500000000]', held(3999999993)],
    ['in a function', 'export func f() -> u32 { let s: []u8 = &[1; 4000000000]\n return s.len }', held(4000000000)],
    ['in a repeat', 'data d: *[60000][70000]u8 = [[1; 70000]; 60000]', held(4200000000)],
    ['in two', 'data d: *[2000][1000][1000]u8 = [[[1; 1000]; 1000]; 2000]', held(2000000000)],
    ['of structs', 'data d: []P = [(1, 2); 400000000]', held(1999999997)],
    ['of a string', 'data d: []u8 = ["hello world"; 300000000]', held(3300000000)],
    ['of a pointer to a string', 'data d: [][]u8 = ["hello"; 400000000]', held(3199999993)],
    ['of a cell each', 'data d: []*mut u32 = [mut 7; 1000000]', segments(1000001)],
    ['of many cells', 'data d: []*mut u32 = [mut 0; 1000000000]', held(3999999997)],
    ['of rows of their own', 'data d: *[2]*mut [600000000]u8 = [mut [1; 600000000]; 2]', held(1200000005)],
    ['of zeros', 'data d: []*mut [1000000]u8 = [mut [0; 1000000]; 5000]', taken(5000020000)],
    ['placed', 'data d: []u8 @ 4096 = [7; 4000000000]', held(4000000000)],
  ])('%s', (_name, source, message) => {
    expect(errorsOf(source)).toEqual([message])
  })

  test('also in an instance of a generic, for its number', () => {
    const source = (n: number) => `func g(comptime n: u32) -> u32 { let s: []u8 = &[1; n]\n return s.len }\nexport func f() -> u32 => g(${n})`
    expect(errorsOf(source(4000000000))).toEqual([`${held(4000000000)}, in g(n = 4000000000)`])
    expect(errorsOf(source(40))).toEqual([])
  })

  test('what depends on where data lies is no part of it', () => {
    // The values are zeros only where `a` is at 8, which it isn't
    expect(dataToWat(sectionOf('data pad = 5:u8\ndata a = 0:u8\ndata d: []*mut [1]u32 @ 64 = [mut [(a as u32) ^ 8]; 3]')).filter((line) => line.includes('"\\01"'))).toHaveLength(3)
    expect(errorsOf('data a = 0:u8\ndata d: []*mut [1]u32 @ 8 = [mut [(a as u32) ^ 400012]; 100001]')).toEqual([])
  })

  test('a repeat in a repeat is sized once', () => {
    expect(errorsOf(`data d: ${'[]'.repeat(41)}u8 = ${'['.repeat(40)}"a"${'; 2]'.repeat(40)}`)).toEqual([])
  })
})

describe('the data of a program over a limit', () => {
  const refusal = (source: string): [string, number] => {
    try {
      watOf(source)
    } catch (e) {
      expect(e).toBeInstanceOf(BuildError)
      return [(e as BuildError).message, (e as BuildError).offset - TYPES.length]
    }
    throw new Error('built')
  }

  // The bytes that are written out while it is refused
  const written = (source: string): number => {
    const { module } = parse(source)
    const check = typecheck(module!)
    const all = globalThis.Uint8Array
    let most = 0
    globalThis.Uint8Array = new Proxy(all, {
      construct(target, args, self) {
        if (typeof args[0] === 'number') most = Math.max(most, args[0])
        return Reflect.construct(target, args, self)
      },
    })
    try {
      expect(() => moduleToWat(module!, check)).toThrow(BuildError)
    } finally {
      globalThis.Uint8Array = all
    }
    return most
  }

  test('counts the pointers to its cells, which other data may have by chance', () => {
    expect(refusal('data d: []*mut u32 = [mut 7; 100000]')).toEqual([segments(100001), 'data d: []*mut u32 = '.length])
    // Rows of one pointer each, found in a table of numbers
    const numbers = `data numbers: *[100]u32 = [${Array.from({ length: 100 }, (_, i) => i + 400).join(', ')}]\n`
    expect(watOf(`${numbers}data d: [][]*mut u8 = [[mut 1]; 3]`).match(/\(data /g)).toHaveLength(1 + 3 + 1)
  })

  test('zeros of a constant that points at a cell hold those of others', () => {
    const zeros = (n: number) => `data z: *[${n}]u8 = [0; ${n}]`
    expect(watOf(`data d: *[1](p: *mut u8, z: [3000000000]u8) = [(mut 1, [0; 3000000000])]\n${zeros(2000000000)}`)).toContain('(memory')
  })

  test('is known before any of it is written', () => {
    expect(written('data a = mut [65:u8; 4000000]\ndata b = mut [66:u8; 1073741824]')).toBeLessThan(100000)
    expect(written('data a: []*mut u8 = [mut 1; 60000]\ndata b: []*mut u8 = [mut 1; 60000]')).toBeLessThan(100000)
  })

  test('leaves the editor its metadata', () => {
    for (const source of ['data a: []*mut u8 = [mut 1; 60000]\ndata b: []*mut u8 = [mut 1; 60000]\n', 'data a @ 16 = [1:u8; 8]\ndata b @ 20 = [2:u8; 8]\n']) {
      const { module } = parse(source)
      const meta = buildMeta(module!, source, { checkResult: typecheck(module!) })
      expect(Object.values(meta.symbols).map((s) => s.name)).toEqual(['a', 'b'])
    }
  })

  test('is an error at the literal that goes over', () => {
    const a = 'data a: []*mut u8 = [mut 1; 60000]\n'
    expect(refusal(`${a}data b: []*mut u8 = [mut 2; 60000]`)).toEqual([segments(120002), a.length + 'data b: []*mut u8 = '.length])
    const zeros = 'data a = mut [0:u8; 3000000000]\n'
    expect(refusal(`${zeros}data b = mut [0:u8; 2000000000]`)).toEqual([taken(5000000000), zeros.length + 'data b = mut '.length])
  })
})

describe('a repeat is laid out as what it is written out', () => {
  const times = (n: number, value: string) => `[${Array(n).fill(value).join(', ')}]`

  test.each([
    ['numbers', '[]u16', '258', 5000],
    ['rows', '[][3]u8', '[1, 0, 2]', 3000],
    ['rows ending in zeros', '[][3]u8', '[1, 0, 0]', 3000],
    ['structs', '[]P', '(1, 2)', 1000],
    ['rows to an end', '[]*[!]u8', '"ab"', 1500],
    ['strings', '[][]u8', '"ab"', 700],
    ['cells', '[]*mut u32', 'mut 7', 300],
    ['cells of zeros', '[]*mut u32', 'mut 0', 300],
    ['rows of their own', '[]*mut [2]u8', 'mut [1, 0]', 300],
    ['nones', '[]?*u8', 'none', 300],
    ['two', '[][]u8', '"ab"', 2],
    ['one', '[][]u8', '"ab"', 1],
    ['no strings', '[][]u8', '"ab"', 0],
  ])('%s', (_name, type, value, count) => {
    expect(dataToWat(sectionOf(`data d: ${type} = [${value}; ${count}]`))).toEqual(dataToWat(sectionOf(`data d: ${type} = ${times(count, value)}`)))
  })

  // Each value of each type, by itself and in rows, repeated as many times as
  // written out, with data of its own around it, and at an address
  const VALUES: [type: string, value: string][] = [
    ['u8', '0'], ['u8', '97'], ['u16', '258'], ['f32', '1.5'], ['P', '(1, 2)'], ['P', '(0, 0)'],
    ['[3]u8', '[0, 1, 0]'], ['[2][2]u8', '[[1; 2]; 2]'],
    ['[]u8', '"ab"'], ['[]u8', '[]'], ['[]u8', 'seed[1..3]'], ['[]u16', '[513, 0]'], ['*[!]u8', '"ab"'], ['*u8', 'near'], ['?*u8', 'none'],
    ['u32', 'near as u32'], ['u32', '(near as u32) ^ 8'],
    ['*mut u32', 'mut 7'], ['*mut u8', 'mut 0'], ['*mut P', 'mut (1, 2)'], ['*mut [2]u8', 'mut [1, 0]'], ['[]mut u8', 'mut [0, 0]'], ['[]mut u8', 'mut []'],
    ['(x: []u8, y: *mut u8)', '("ab", mut 3)'], ['[2]*mut u8', '[mut 7; 2]'],
  ]
  test('for every value, count, depth and place', () => {
    for (const [type, value] of VALUES) {
      // Repeated no times, a cell of one value and constant data behind an
      // address are there all the same; rows and other cells are not
      const stays = /mut [^[]/.test(value) || type === '*[!]u8'
      for (const count of stays ? [1, 2, 3] : [0, 1, 2, 3]) {
        const rows = (form: (n: number, value: string) => string) => [
          ...['', ' @ 4096', ' @ 8'].map((at) => `data d: []${type}${at} = ${form(count, value)}`),
          ...(stays ? [1, 3] : [0, 1, 3]).flatMap((n) => ['[][]', ...(n * count > 0 ? [`*[${n}][${count}]`] : [])].map((rows) => `data d: ${rows}${type} = ${form(n, form(count, value))}`)),
          `data d: [][][]${type} = ${form(2, form(count, form(2, value)))}`,
        ].map((data) => `data near = 5:u8\ndata seed = "abab"\n${data}\ndata after = mut 9:u8`)
        const written = rows(times)
        for (const [i, source] of rows((n, v) => `[${v}; ${n}]`).entries()) {
          expect([source, ...dataToWat(sectionOf(source))]).toEqual([source, ...dataToWat(sectionOf(written[i]))])
        }
      }
    }
  }, 60000)

  test('cells of zeros past the number a module can have are no entry over other data', () => {
    const { entries } = sectionOf('data d: []*mut u8 = [mut 0; 100002]\ndata x @ 100009 = 7:u8')
    expect(entries.length).toBeLessThan(100010)
    expect(entries.filter((entry, i) => i > 0 && entry.offset < entries[i - 1].offset + entries[i - 1].length)).toEqual([])
  })

  test('a million bytes, and a billion zeros of any form, are soon laid out', () => {
    expect(sectionOf('data d: *[1000][1000]u8 = [[1; 1000]; 1000]').entries.map((e) => [e.length, e.head.length])).toEqual([[1000000, 1000000]])
    for (const zeros of ['*[1000000][1000]u8 = [[0; 1000]; 1000000]', '[]P = [(0, 0); 200000000]', '[]?*u8 = [none; 250000000]', '[]u8 = ["\\x00"; 1000000000]']) {
      expect(sectionOf(`data d: ${zeros}`).entries.map((e) => [e.length, e.head.length])).toEqual([[1000000000, 0]])
    }
  })
})
