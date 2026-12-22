// A pure integer expression as a sum: values with constant factors, and a
// constant, in wasm's 32-bit arithmetic, which wraps. Two sums that are the
// same are equal whatever the values are, wrapped or not, so this proves
// that two lengths are equal (reference 4.8), and never that one is less.

import { type Amount, computedAmount, fixedAmount, leastMore } from './amounts'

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
  // Where a number of a generic decides it, in the look at its declaration:
  // what the constant is for any number, and whether one picks more than that
  // (which place a value is read from, or its factor)
  amount?: Amount
  picked?: boolean
  // The most its values are, without the constant, by the type of the one
  // place they are read from
  most?: Most
}

// The most a value is by its type, and what that is for any number of a generic
export interface Most { value: bigint; amount: () => Amount }

// Whether a sum is a number, whatever its values are
export const isNumber = (sum: Linear) => sum.terms.size === 0 && !sum.picked

const word = (n: bigint) => BigInt.asUintN(32, n)

export const constantSum = (n: bigint, amount?: Amount): Linear => ({ constant: word(n), terms: new Map(), lengths: new Map(), paths: [], shared: false, global: false, amount })

export const valueSum = (key: string, { paths, shared, global }: Reads): Linear => ({ constant: 0n, terms: new Map([[key, 1n]]), lengths: new Map(), paths, shared, global })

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
  const amount = a.amount || b.amount ? computedAmount('+', [constantOf(a), computedAmount('*', [constantOf(b), fixedAmount(factor)])]) : undefined
  // (a number added leaves the values what they were)
  const most = isNumber(b) ? a.most : isNumber(a) && factor === 1n ? b.most : undefined
  return { constant: word(a.constant + b.constant * factor), terms, lengths, paths, shared: a.shared || b.shared, global: a.global || b.global, amount, picked: a.picked || b.picked, most }
}
// What the constant of a sum is, for any number
export const constantOf = (a: Linear): Amount => a.amount ?? fixedAmount(a.constant)

export function mulSums(a: Linear, b: Linear): Linear | null {
  if (a.terms.size > 0 && b.terms.size > 0) return null
  const [sum, by] = a.terms.size > 0 ? [a, b] : [b, a]
  const product = addSums({ ...constantSum(0n), paths: by.paths, shared: by.shared, global: by.global, picked: by.picked }, sum, by.constant)
  if (!product || !by.amount) return product
  return sum.terms.size > 0 ? { ...product, picked: true } : { ...product, amount: computedAmount('*', [constantOf(sum), by.amount]) }
}

export function sameSum(a: Linear, b: Linear): boolean {
  return a.constant === b.constant && a.terms.size === b.terms.size && [...a.terms].every(([key, n]) => b.terms.get(key) === n)
}

// Whether some number makes two sums one. (They wrap, so constants that are
// 2 ** 32 apart are one too.)
export function mayBeOne(a: Linear, b: Linear): boolean {
  if (a.picked || b.picked) return true
  if (!a.amount && !b.amount) return sameSum(a, b)
  if (a.terms.size !== b.terms.size || [...a.terms].some(([key, n]) => b.terms.get(key) !== n)) return false
  const [least, most] = [leastMore(constantOf(a), constantOf(b)), -leastMore(constantOf(b), constantOf(a))]
  return most - word(most) >= least
}

// A sum as text, the same for the same sum: the index in a place's key
export function sumKey(a: Linear): string {
  return [...[...a.terms].sort(([x], [y]) => (x < y ? -1 : 1)).map(([key, n]) => `${n}*${key}`), a.amount ? `(${a.amount.key})` : a.constant, ...(a.picked ? ['?'] : [])].join('+')
}
