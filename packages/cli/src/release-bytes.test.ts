// The release size of what the code generator writes in fewer bytes: never
// more than the plain form took, also where binaryen knows more of a value.

import { describe, expect, test } from 'bun:test'
import { watOfSource } from '@encantis/compiler/test-utils'
import { optimizeWasm, watToWasm } from './wasm'

const debug = (source: string) => watToWasm('bytes.ents', watOfSource(source))
const release = async (source: string) => optimizeWasm(await debug(source), 'release')

// Each function's size, and that of the select on a comparison or the address
// always held in a local that it had before (#644, #631)
async function sizes(cases: [source: string, size: number, plain: number][]) {
  const got: [string, number][] = []
  for (const [source, size, plain] of cases) {
    expect(size).toBeLessThanOrEqual(plain)
    got.push([source, (await release(source)).length])
  }
  expect(got).toEqual(cases.map(([source, size]) => [source, size]))
}

describe('release bytes', () => {
  test('min and max with 0 or 1 of a value whose range binaryen knows', async () => {
    const f = (type: string, value: string, call: string) => `export func f(x: ${type}) -> ${type} { let y: ${type} = ${value}  return ${call} }`
    await sizes([
      // A multiplication by x > 0 was 46, 47 and 43
      ['export func f(x: i32) -> i32 => max(x & 7, 0)', 38, 38],
      ['export func f(x: i64) -> i64 => max(x & 7, 0)', 38, 38],
      ['export func f(x: i64) -> i64 => max(x & 1, 0)', 38, 38],
      ['export func f(x: i32) -> i32 => min(x & 7, 0)', 35, 35],
      ['export func f(x: i64) -> i64 => min(x >> 31, 0)', 46, 48],
      [f('u32', 'x & 7', 'min(y, 1)'), 40, 45],
      [f('u64', 'x & 7', 'min(y, 1)'), 41, 46],
      [f('u32', 'x >> 24', 'max(y, 1)'), 45, 48],
      [f('u64', 'x >> 24', 'max(y, 1)'), 46, 48],
      [f('u32', 'if x == 3 { 1 } else { 2 }', 'max(y, 1)'), 50, 53],
      ['export func f(p: *u8) -> u32 => max(p.*, 1)', 71, 74],
      ['export func f(p: *u8) -> i32 => min(p.* as i32, 0)', 67, 67],
    ])
  })

  // A proven range is the pair written by hand: before, it chose the address
  // of an empty one, as a range tested when it runs still does (#764)
  test('a proven range given as a value, filled or copied', async () => {
    const part = (body: string, result = ' -> []u8') => `export memory
export func part(row: []mut u8, from: u32, end: u32)${result} {
  assert from <= end && end <= row.len
  ${body}
}`
    await sizes([
      [part('return row[from..end]'), 113, 130],
      [part('return (row.ptr + from, end - from)'), 113, 113],
      [part('row[from..end] = 0', ''), 111, 131],
      [part('row[from..end] = row[..end - from]', ''), 124, 144],
      ['export memory\nexport func part(row: []mut u8, from: u32, end: u32) { row[from..end] = 0 }', 111, 131],
      ['export memory\nexport func part(row: []u8, from: u32, end: u32) -> ?[]u8 => row[from..end]', 133, 133],
    ])
  })

  test('a row at a placed address', async () => {
    const row = (n: number) => `data a @ 0x10000 = [[0:u8; ${n}]; 1]\nexport func f() -> [${n}]u8 => a[0]`
    await sizes([
      [row(8), 90, 96],
      [row(16), 138, 144],
      ['data a @ 0x10000 = mut [0:u8; 16]\nexport func f(v: [16]u8) { a.* = v }', 170, 198],
    ])
  })

  test('values at a constant address are read and written whole, written out or held', async () => {
    const source = `
enum E { A, B(x: u32), C(a: u8, b: u8, c: u16, d: u32, e: u32, f: u64) }
type P = (e: E, n: u32)
data rows @ 0x10000 = mut [[0:u8; 16]; 2]
data ps: *mut [2]P @ 0x20000 = mut [(A, 1), (C(1, 2, 3, 4, 5, 6), 2)]
func three() -> [3]u32 => [7, 8, 9]
data few @ 0x200000 = mut [[0:u32; 3]; 2]
export func run(k: u8) -> u64 {
  let v: [16]u8 = [k; 16]
  v[15] = 9
  rows[1] = v
  rows[0] = rows[1]
  ps[0] = ps[1]
  ps[1] = P(B(k), 20)
  few[1] = three()
  let sum: u64 = 0
  for &r in rows { for b in r { sum += b } }
  if let C(a, b, c, d, e, f) = ps[0].e { sum += (a as u32) * 100 + (b as u32) * 100 + c * 100 + d * 100 + e * 100 + f * 100 }
  if let B(x) = ps[1].e { sum += x * 10000 }
  let t = few[1]
  return sum + ps[0].n * 1000000 + ps[1].n * 1000000 + t[0] + t[1] + t[2]
}
`
    const wasm = await debug(source)
    for (const bytes of [wasm, await optimizeWasm(wasm, 'release')]) {
      const { instance } = await WebAssembly.instantiate(bytes)
      // 2 * (15 * 3 + 9) + 2100 + 30000 + 22000000 + 24
      expect((instance.exports.run as (k: number) => bigint)(3)).toBe(22032232n)
    }
  })
})
