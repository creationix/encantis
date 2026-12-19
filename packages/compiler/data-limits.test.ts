// A literal laid out as data costs what its bytes do, and one that can't be
// in a module is refused before its bytes are written (reference 2.12, #688).
// Nothing here takes more than a few MB: written out, each refused literal is
// gigabytes.

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { BuildError, moduleToWat } from './codegen'
import { buildDataSection, dataToWat } from './data-pack'
import { parse } from './parser'

const TYPES = 'type P = (x: u8, y: u32)\n'
const errorsOf = (source: string) => typecheck(parse(TYPES + source).module!).errors.map((e) => e.message)

function watOf(source: string): string {
  const { module } = parse(TYPES + source)
  const check = typecheck(module!)
  expect(check.errors.map((e) => e.message)).toEqual([])
  return moduleToWat(module!, check)
}

const held = (bytes: number) => `the module would hold ${bytes} bytes of data, more than the 1073741824 (1 GiB) a wasm module can be`
const taken = (bytes: number) => `the data takes ${bytes} bytes of memory, more than the 4294967296 (4 GiB) a wasm memory can hold`
const segments = (count: number) => `the data is ${count} data segments, more than the 100000 a wasm module can have`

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
    ['of a pointer to a string', 'data d: [][]u8 = ["hello"; 400000000]', held(3199999997)],
    ['of a cell each', 'data d: []*mut u32 = [mut 7; 1000000]', segments(1000000)],
    ['of many cells', 'data d: []*mut u32 = [mut 0; 1000000000]', held(3999999997)],
    ['of rows of their own', 'data d: *[2]*mut [600000000]u8 = [mut [1; 600000000]; 2]', held(1200000000)],
    ['of zeros', 'data d: []*mut [1000000]u8 = [mut [0; 1000000]; 5000]', taken(5000000000)],
    ['placed', 'data d: []u8 @ 4096 = [7; 4000000000]', held(4000000000)],
  ])('%s', (_name, source, message) => {
    expect(errorsOf(source)).toEqual([message])
  })

  test('also in an instance of a generic, for its number', () => {
    const source = (n: number) => `func g(comptime n: u32) -> u32 { let s: []u8 = &[1; n]\n return s.len }\nexport func f() -> u32 => g(${n})`
    expect(errorsOf(source(4000000000))).toEqual([`${held(4000000000)}, in g(n = 4000000000)`])
    expect(errorsOf(source(40))).toEqual([])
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

  test('is an error at the literal that goes over', () => {
    const a = 'data a: []*mut u8 = [mut 1; 60000]\n'
    expect(refusal(`${a}data b: []*mut u8 = [mut 2; 60000]`)).toEqual([segments(100001), a.length + 'data b: []*mut u8 = '.length])
    const zeros = 'data a = mut [0:u8; 3000000000]\n'
    expect(refusal(`${zeros}data b = mut [0:u8; 2000000000]`)).toEqual([taken(5000000008), zeros.length + 'data b = mut '.length])
  })
})

describe('a repeat is laid out as what it is written out', () => {
  const sectionOf = (source: string) => {
    const { module } = parse(TYPES + source)
    const check = typecheck(module!)
    expect(check.errors.map((e) => e.message)).toEqual([])
    return buildDataSection(check.literals, check.types, { constants: check.constants, calls: check.calls, writable: check.writable, cells: check.cells }).dataBuilder.result()
  }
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

  test('a million bytes, and a billion zeros of any form, are soon laid out', () => {
    expect(sectionOf('data d: *[1000][1000]u8 = [[1; 1000]; 1000]').entries.map((e) => [e.length, e.head.length])).toEqual([[1000000, 1000000]])
    for (const zeros of ['*[1000000][1000]u8 = [[0; 1000]; 1000000]', '[]P = [(0, 0); 200000000]', '[]?*u8 = [none; 250000000]', '[]u8 = ["\\x00"; 1000000000]']) {
      expect(sectionOf(`data d: ${zeros}`).entries.map((e) => [e.length, e.head.length])).toEqual([[1000000000, 0]])
    }
  })
})
