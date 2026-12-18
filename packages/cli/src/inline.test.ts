// An inline function in place of a body copied by hand (#628): Monkey Fist's
// casual play copies slide_to() into its loop over the ropes, for speed. Here
// the same loop calls slide_to() as an inline function, and its release
// build is the hand copy's, byte for byte where the body ends as the copy
// does, and within a block and a branch where it returns early.

import { describe, expect, test } from 'bun:test'
import { watOfSource as watOf } from '@encantis/compiler/test-utils'
import { optimizeWasm, watToWasm } from './wasm'

// A board of ropes: each a run of cells (seq), its length (len) and where on
// its run it is (off, or -1 once it has left); occ is the rope on each cell,
// or -1.
const BOARD = `export memory 1
type Board = (n: i32, occ: [*]mut i32, seq: [*][]i32, len: [*]i32, off: [*]i32)
`

// Where rope i would stop if tapped: its new offset, or -1 if it would leave
const slideTo = (last: string) => `func slide_to(b: *Board, i: i32) -> i32 {
  let s = b.seq[i]
  let total = s.len as i32
  let l = b.len[i]
  let occ = b.occ
  let p = b.off[i] + l
  while p < total && occ[s.ptr[p]] == -1 { p += 1 }
  ${last}
}
`
const EARLY = 'return -1 when p == total\n  return p - l'
const LAST = 'return if p == total { -1 } else { p - l }'

// The ropes that would leave, and those that would move
const scan = (target: string) => `export func scan(b: *Board) -> (exits: i32, moves: i32) {
  exits = 0
  moves = 0
  for i in b.n {
    let o = b.off[i]
    if o >= 0 {
${target}
      if target < 0 { exits += 1 } elif target != o { moves += 1 }
    }
  }
}
`
const CALL = '      let target = b.slide_to(i as i32)'
const HAND = `      let s = b.seq[i]
      let total = s.len as i32
      let l = b.len[i]
      let occ = b.occ
      let p = b.off[i] + l
      while p < total && occ[s.ptr[p]] == -1 { p += 1 }
      let target = if p == total { -1 } else { p - l }`

const inline = (last: string) => `${BOARD}inline ${slideTo(last)}${scan(CALL)}`
const byHand = `${BOARD}${scan(HAND)}`

async function release(source: string): Promise<Uint8Array> {
  return optimizeWasm(await watToWasm('slide.ents', watOf(source)), 'release')
}

// Two ropes on eight cells: rope 0 runs over cells 0 to 3, two long, and
// leaves; rope 1 runs over cells 4 to 7, one long, and stops before cell 6,
// which rope 0 holds.
async function play(wasm: Uint8Array): Promise<number[]> {
  const { instance } = await WebAssembly.instantiate(wasm)
  const e = instance.exports as { memory: WebAssembly.Memory; scan(b: number): [number, number] }
  const words = new Int32Array(e.memory.buffer)
  const [board, occ, seq, len, off, cells] = [256, 512, 768, 1024, 1280, 1536]
  words.set([2, occ, seq, len, off], board / 4)
  words.set([-1, -1, -1, -1, -1, -1, 0, -1], occ / 4)
  words.set([cells, 4, cells + 16, 4], seq / 4)
  words.set([2, 1], len / 4)
  words.set([0, 0], off / 4)
  words.set([0, 1, 2, 3, 4, 5, 6, 7], cells / 4)
  return e.scan(board)
}

describe('an inline function in place of a copy by hand', () => {
  test('the loop calls no function', () => {
    const wat = watOf(inline(EARLY))
    // (the one call is the export's, which checks the host's pointer)
    expect(wat.match(/\(call \$[^\s()]+/g)).toEqual(['(call $scan'])
    expect(wat).not.toContain('(func $slide_to')
  })

  test('its release build is the copy by hand, and within a few bytes where it returns early', async () => {
    const [early, last, hand] = await Promise.all([release(inline(EARLY)), release(inline(LAST)), release(byHand)])
    for (const wasm of [early, last, hand]) expect(await play(wasm)).toEqual([1, 1])
    expect(Buffer.from(last).equals(Buffer.from(hand))).toBe(true)
    // a block with a result, and the br_if that leaves it: binaryen keeps
    // them where the copy by hand has a select
    expect(early.length - hand.length).toBeGreaterThanOrEqual(0)
    expect(early.length - hand.length).toBeLessThanOrEqual(8)
  })

  // #630 review: two values after a deferred call came back swapped
  test('several values after a deferred call come back in order in the release build', async () => {
    const source = `func noop() {}
func pair() -> (i32, i32) => (1, 2)
inline func f() -> (i32, i32) {
  defer noop()
  return pair()
}
export func g() -> i32 {
  let p = f()
  return 10 * p.0 + p.1
}
`
    const { instance } = await WebAssembly.instantiate(await release(source))
    expect((instance.exports as { g(): number }).g()).toBe(12)
  })

  // and a call that gives nothing before one value, beside several values
  test('a value after a call that gives nothing stays its own in the release build', async () => {
    const source = `global cur: u32 = 0
func advance() { cur += 1 }
func word() -> []u8 => "hello"
type Tok = (text: []u8, kind: u32)
inline func next() -> u32 {
  advance()
  return cur
}
export memory 1
export func a() -> u32 {
  let t = Tok(word(), next())
  return t.text.len * 10 + t.kind
}
`
    const { instance } = await WebAssembly.instantiate(await release(source))
    expect((instance.exports as { a(): number }).a()).toBe(51)
  })
})
