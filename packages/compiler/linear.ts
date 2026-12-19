// A pure integer expression as a sum: values with constant factors, and a
// constant, in wasm's 32-bit arithmetic, which wraps. Two sums that are the
// same are equal whatever the values are, wrapped or not, so this proves
// that two lengths are equal (reference 4.8), and never that one is less.

// What a value is read from, which a write could change: a variable or a
// part of one, as every way to write each step to it; whether it lies in
// memory, where a call or a write through any pointer could write it; and
// whether it is read from a global, which another name can write too (one
// global can be imported under two)
export interface Reads {
  paths: string[][][]
  shared: boolean
  global: boolean
}

export interface Linear extends Reads {
  constant: bigint
  // The factor of each value, by the key of the place it is read from
  terms: Map<string, bigint>
  // The sums among these that are the length of a slice, by sumKey, and how
  // many bytes wide its elements are
  lengths: Map<string, number>
}

const word = (n: bigint) => BigInt.asUintN(32, n)

export const constantSum = (n: bigint): Linear => ({ constant: word(n), terms: new Map(), lengths: new Map(), paths: [], shared: false, global: false })

export const valueSum = (key: string, reads: Reads): Linear => ({ constant: 0n, terms: new Map([[key, 1n]]), lengths: new Map(), ...reads })

// The most places a sum reads. A variable given a sum of others given sums
// could otherwise read ever more of them.
const MOST_READS = 32

// a + b * factor, or null where it would read too many places. What the sum
// reads is all that either reads, also a value that cancels: at + n - at is
// n only where at is one value.
export function addSums(a: Linear, b: Linear, factor = 1n): Linear | null {
  const paths = [...new Map([...a.paths, ...b.paths].map((path) => [path.join(), path])).values()]
  if (paths.length > MOST_READS) return null
  const terms = new Map(a.terms)
  for (const [key, n] of b.terms) {
    const sum = word((terms.get(key) ?? 0n) + n * factor)
    if (sum === 0n) terms.delete(key)
    else terms.set(key, sum)
  }
  const lengths = new Map([...a.lengths, ...b.lengths])
  for (const [key, width] of a.lengths) lengths.set(key, Math.max(width, lengths.get(key) ?? 0))
  return { constant: word(a.constant + b.constant * factor), terms, lengths, paths, shared: a.shared || b.shared, global: a.global || b.global }
}

export function mulSums(a: Linear, b: Linear): Linear | null {
  if (a.terms.size > 0 && b.terms.size > 0) return null
  const [sum, by] = a.terms.size > 0 ? [a, b] : [b, a]
  return addSums({ ...constantSum(0n), paths: by.paths, shared: by.shared, global: by.global }, sum, by.constant)
}

export function sameSum(a: Linear, b: Linear): boolean {
  return a.constant === b.constant && a.terms.size === b.terms.size && [...a.terms].every(([key, n]) => b.terms.get(key) === n)
}

// A sum as text, the same for the same sum: the index in a place's key
export function sumKey(a: Linear): string {
  return [...[...a.terms].sort(([x], [y]) => (x < y ? -1 : 1)).map(([key, n]) => `${n}*${key}`), a.constant].join('+')
}
