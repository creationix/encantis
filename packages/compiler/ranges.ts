// What an index, a range and a view compute (reference 4.8, 5.15), in wasm's
// 32-bit words: written once, for the code that computes it when the program
// runs (codegen, where a word is WAT) and for what is computed when it is
// compiled (the checker, where a word is a number).

import { byteSize, pointeeArray, type ResolvedType } from './types'

export interface Words<W> {
  num(n: bigint): W
  // The last address, 0xFFFFFFFF
  last: W
  // The number a word is, where that is known as it stands
  known(word: W): bigint | null
  // Whether two words are the same one, and whether a word is only read
  same(a: W, b: W): boolean
  simple(word: W): boolean
  add(a: W, b: W): W
  sub(a: W, b: W): W
  mul(a: W, b: W): W
  div(a: W, b: W): W
  // a * by / per, with no overflow in between
  scale(a: W, by: number, per: number): W
  and(a: W, b: W): W
  or(a: W, b: W): W
  eq(a: W, b: W): W
  ne(a: W, b: W): W
  le(a: W, b: W): W
  eqz(a: W): W
  select(yes: W, no: W, test: W): W
}

const word = (n: bigint) => BigInt.asUintN(32, n)
const truth = (b: boolean) => (b ? 1n : 0n)

// Words that are numbers
export const NUMBERS: Words<bigint> = {
  num: word,
  last: 0xffffffffn,
  known: (n) => n,
  same: (a, b) => a === b,
  simple: () => true,
  add: (a, b) => word(a + b),
  sub: (a, b) => word(a - b),
  mul: (a, b) => word(a * b),
  div: (a, b) => a / b,
  scale: (a, by, per) => word((a * BigInt(by)) / BigInt(per)),
  and: (a, b) => a & b,
  or: (a, b) => a | b,
  eq: (a, b) => truth(a === b),
  ne: (a, b) => truth(a !== b),
  le: (a, b) => truth(a <= b),
  eqz: (a) => truth(a === 0n),
  select: (yes, no, test) => (test !== 0n ? yes : no),
}

// The bytes from one element to the next of what an index reads: a row of a
// packed *[NxM]T is its M elements.
export function strideOf(held: ResolvedType): number | null {
  if (held.kind === 'slice' || held.kind === 'array') return byteSize(held.element)
  if (held.kind !== 'pointer') return null
  const array = pointeeArray(held)
  if (!array) return byteSize(held.pointee)
  const element = byteSize(array.element)
  return element && (array.sizes ?? []).slice(1).reduce<number>((n, size) => n * (typeof size === 'number' ? size : 1), element)
}

// The address of an element. A known index is a known number of bytes on, and
// an add of them, not the `offset=` of a load: the address wraps at 32 bits,
// where a load at an offset past them traps.
export function elementAt<W>(w: Words<W>, ptr: W, index: W, stride: number): W {
  const at = w.known(index)
  if (at === null) return w.add(ptr, stride === 1 ? index : w.mul(index, w.num(BigInt(stride))))
  const bytes = at * BigInt(stride)
  const start = w.known(ptr)
  return start !== null ? w.num(start + bytes) : bytes === 0n ? ptr : w.add(ptr, w.num(bytes))
}

// How many elements of `to` bytes a view of `count` of `from` bytes has
export function viewCount<W>(w: Words<W>, count: W, from: number, to: number): W {
  if (from === to) return count
  return from % to === 0 ? w.mul(count, w.num(BigInt(from / to)))
    : to % from === 0 ? w.div(count, w.num(BigInt(to / from)))
    : w.scale(count, from, to)
}

// The number of elements of items[start..end]
export function rangeCount<W>(w: Words<W>, start: W, end: W): W {
  return w.known(start) === 0n ? end : w.sub(end, start)
}

// What a range items[start..end] is, from the address and length of its
// object (no length for a many-pointer), its bounds and its count.
export function rangeOf<W>(w: Words<W>, parts: { ptr: W; len: W | null; start: W; end: W; count: W; stride: number }) {
  const { ptr, len, start, end, count, stride } = parts
  const a = w.known(start)
  const zero = w.num(0n)
  // A constant offset wraps as the i32.mul would: in 32 bits, every bit kept
  const offset = a !== null ? w.num(a * BigInt(stride)) : stride === 1 ? start : w.mul(start, w.num(BigInt(stride)))
  const at = a === 0n ? ptr : w.add(ptr, offset)
  const empty = w.simple(count) ? w.eqz(count) : w.eq(start, end)
  // The empty range at the end of an object that ends at the last byte of
  // memory would start at 2^32: it starts at 0xFFFFFFFF instead (9.4),
  // which only that range can compute as 0 with a start that isn't. A range
  // of a many-pointer, which has no length, starts where it computes, as
  // (w + a)[..n] does.
  const first = a === 0n || len === null ? at
    : w.select(w.last, at, w.and(w.eqz(at), a !== null ? empty : w.and(empty, w.ne(start, zero))))
  // start <= end <= length, with no test of what holds for any value: a
  // start of 0, an end that is the length
  const bounds = len === null ? [] : [...(a === 0n ? [] : [w.le(start, end)]), ...(w.same(end, len) ? [] : [w.le(end, len)])]
  const fits = len === null ? null : bounds.length === 0 ? w.num(1n) : bounds.reduce((x, y) => w.and(x, y))
  // The address of a range that fits, as a ?[]T has it: an empty range
  // that fits is not none, so one that would start at address 0 starts at
  // 0xFFFFFFFF where its start isn't 0 (the end of memory, above), and at
  // 8, the end of the null page, which lies in memory, where it is (an
  // empty range of the empty slice (0, 0)), so an empty fill or copy there
  // is one. Its parts are locals and constants, read twice.
  const nowhere = a === 0n ? w.num(8n) : a !== null ? w.last : w.select(w.last, w.num(8n), start)
  const present = w.select(nowhere, at, w.eqz(w.or(at, count)))
  return { at, first, fits, present, nowhere }
}

// The slice a range is, of its type: its address and count, and the test
// that it has them, where a ?[]T is none, (0, 0), if it fails. A part of a
// slice (s[..b], s[a..b], and s[a..] but for s[0..], which is s) that is
// proven starts where it does tested, also an empty one of a slice at
// address 0: it is never none.
export function rangeSlice<W>(range: ReturnType<typeof rangeOf<W>>, count: W, optional: boolean, part: boolean): { test: W | null; ptr: W; count: W } {
  return optional && range.fits !== null ? { test: range.fits, ptr: range.present, count } : { test: null, ptr: part ? range.present : range.first, count }
}
