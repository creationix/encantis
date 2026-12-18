// A do block in place of a flag or a helper function (#619): Conquest's
// ferry(), cut down to what it decides, written three ways. The do is one
// wasm block and a br_if, and its release build is the smallest of the three.

import { describe, expect, test } from 'bun:test'
import { watOfSource as watOf } from '@encantis/compiler/test-utils'
import { optimizeWasm, watToWasm } from './wasm'

// A board of lands, each with an owner, a value and a list of neighbors.
// best() is the value of the best land of `me` whose neighbors are all its.
const BOARD = `export memory
data arena = mut [0:i32; 1024]
global w: [*]mut i32 = arena as [*]mut i32
type Land = (owner: i32, value: i32, adj: u32, degree: u32)
global count: u32 = 0
export func buffer() -> u32 => arena as u32
export func set_count(n: u32) { count = n }
func land(t: i32) -> *mut Land => &view(Land, w + 32)[t]
func neighbors(l: *Land) -> []i32 => (w + l.adj)[..l.degree]
`

const FLAG = `${BOARD}
export func best(me: i32) -> i32 {
  let top = 0
  for i in count {
    let from = land(i as i32)
    continue when from.owner != me
    let safe = true
    for n in from.neighbors() {
      if land(n).owner != me { safe = false }
    }
    continue when !safe
    top = max(top, from.value)
  }
  return top
}
`

const HELPER = `${BOARD}
func surrounded(from: *Land, me: i32) -> bool {
  for n in from.neighbors() {
    return false when land(n).owner != me
  }
  return true
}

export func best(me: i32) -> i32 {
  let top = 0
  for i in count {
    let from = land(i as i32)
    continue when from.owner != me || !surrounded(from, me)
    top = max(top, from.value)
  }
  return top
}
`

const DO = `${BOARD}
export func best(me: i32) -> i32 {
  let top = 0
  for i in count {
    let from = land(i as i32)
    continue when from.owner != me
    do inland {
      for n in from.neighbors() {
        break inland when land(n).owner != me
      }
      top = max(top, from.value)
    }
  }
  return top
}
`

async function release(source: string): Promise<Uint8Array> {
  return optimizeWasm(await watToWasm('ferry.ents', watOf(source)), 'release')
}

// Lands 0 to 3: 0 and 1 are ours and neighbors; 2 is ours, next to 3,
// which is not.
async function decide(wasm: Uint8Array): Promise<number> {
  const { instance } = await WebAssembly.instantiate(wasm)
  const e = instance.exports as { memory: WebAssembly.Memory; buffer(): number; set_count(n: number): void; best(me: number): number }
  const words = new Int32Array(e.memory.buffer, e.buffer())
  const lists = 32 + 4 * 4
  const lands: [owner: number, value: number, neighbors: number[]][] = [[1, 5, [1]], [1, 7, [0]], [1, 9, [3]], [2, 11, [2]]]
  let next = lists
  lands.forEach(([owner, value, ns], t) => {
    words.set([owner, value, next, ns.length], 32 + 4 * t)
    words.set(ns, next)
    next += ns.length
  })
  e.set_count(lands.length)
  return e.best(1)
}

describe('a do in place of a flag or a helper', () => {
  test('the do is a block and a br_if, with no flag and no call', () => {
    const wat = watOf(DO)
    expect(wat).toContain('(block $inland')
    expect(wat).toMatch(/\(br_if \$inland \(i32\.ne /)
    // the block and the one branch to it: nothing else names it
    expect(wat.match(/\$inland\b/g)).toHaveLength(2)
  })

  test('the three decide alike, and the do is the smallest release build', async () => {
    const [flag, helper, done] = await Promise.all([release(FLAG), release(HELPER), release(DO)])
    for (const wasm of [flag, helper, done]) expect(await decide(wasm)).toBe(7)
    expect(done.length).toBeLessThan(flag.length)
    expect(done.length).toBeLessThan(helper.length)
  })
})
