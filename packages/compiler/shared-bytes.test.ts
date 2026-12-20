// Where given bytes are in the immutable data laid out so far (#718)

import { expect, test } from 'bun:test'
import { SharedBytes } from './shared-bytes'
import { wasmOfSource } from './test-utils'

// A random sequence that is the same in each run
function random(seed: number) {
  let state = seed
  return (n: number) => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0
    return Math.floor((state / 4294967296) * n)
  }
}

// The bytes without the zeros at their end, as the data's entries have them
const headOf = (bytes: number[]) => Uint8Array.from(bytes.slice(0, bytes.findLastIndex((b) => b !== 0) + 1))

test('the place found is the first that a scan of every byte finds', () => {
  const rnd = random(1)
  let found = 0
  for (let round = 0; round < 2000; round++) {
    const shared = new SharedBytes()
    // What is at each address, null where no immutable data is
    const memory: (number | null)[] = Array(8).fill(null)
    const letters = 2 + rnd(4)
    for (let k = 2 + rnd(30); k > 0; k--) {
      const zeros = rnd(6) ? 0 : rnd(12)
      const bytes = [...Array.from({ length: 1 + rnd(rnd(3) ? 6 : 20) }, () => rnd(letters)), ...Array(zeros).fill(0)]
      const align = [1, 1, 2, 4, 8][rnd(5)]
      const place = memory.findIndex((_, at) => at % align === 0 && bytes.every((b, i) => memory[at + i] === b))
      expect(shared.find(headOf(bytes), bytes.length, align)).toBe(place)
      if (place !== -1) found++
      if (place !== -1 && rnd(5)) continue
      if (!rnd(5)) memory.push(...Array(1 + rnd(5)).fill(null))
      shared.add(memory.length, bytes.length, headOf(bytes))
      memory.push(...bytes)
    }
  }
  expect(found).toBeGreaterThan(5000)
})

test('20,000 strings that start alike are found without trying each', () => {
  const shared = new SharedBytes()
  const words = Array.from({ length: 20000 }, (_, i) => new TextEncoder().encode(`word${i}`))
  let end = 8
  for (const word of words) {
    if (shared.find(word, word.length) !== -1) continue
    shared.add(end, word.length, word)
    end += word.length
  }
  for (const word of words) expect(shared.find(word, word.length)).toBeGreaterThan(0)
})

test('a string inside another, or across two, has no bytes of its own', async () => {
  const size = async (words: string[]) => (await wasmOfSource(`data t: [][]u8 = [${words.map((w) => `"${w}"`)}]\nexport func f(i: u32) -> u32 => (t[i] ?? "").len\nexport memory 1\n`)).length
  // (its five bytes, and the five of its segment)
  const alone = await size(['hello', 'world', 'xyzzy'])
  expect(await size(['hello', 'world', 'ell'])).toBe(alone - 10)
  expect(await size(['hello', 'world', 'lowo'])).toBe(alone - 10)
})
