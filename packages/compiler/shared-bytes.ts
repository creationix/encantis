// Immutable data laid out so far, and where given bytes are in it, so that
// data that is there already is not laid out again.

import { alignUp } from './types'

interface Run { start: number; end: number }
// `head`: the bytes up to the last one that isn't zero, zeros follow up to
// `end`. `at`: the bytes of all heads before this one. `run`: the data that
// follows each other with no gap, which this is part of.
interface Part { from: number; end: number; head: Uint8Array; at: number; run: Run }

const BUCKETS = 1 << 16
const bucketOf = (a: number, b: number, c: number) => Math.imul(a | (b << 8) | (c << 16), 0x9e3779b1) >>> 16

export class SharedBytes {
  private readonly parts: Part[] = []
  // Each place of a byte that isn't zero, numbered as the heads follow each
  // other, in the bucket of the three bytes there: a chain per bucket, in the
  // order of the addresses.
  private first = new Int32Array(0)
  private last = new Int32Array(0)
  private count = new Int32Array(0)
  private next = new Int32Array(0)
  // The first place that is in no bucket yet
  private part = 0
  private offset = 0

  // The longest run of data with no gap
  longest = 0

  // Data at a higher address than all the data before it: internBytes places
  // from currentOffset on, which only grows. Data placed with @, which may lie
  // below data already laid out, is shared with nothing and never comes here.
  add(from: number, length: number, head: Uint8Array): void {
    if (length === 0) return
    const before = this.parts.at(-1)
    const run = before?.end === from ? before.run : { start: from, end: from }
    run.end = from + length
    this.longest = Math.max(this.longest, run.end - run.start)
    this.parts.push({ from, end: run.end, head, at: before ? before.at + before.head.length : 0, run })
  }

  // The lowest address, a multiple of align, where the needle's bytes are, and
  // zeros after them up to `size`, or -1. They lie in one run: mutable data
  // can change, and the gaps it leaves would otherwise read as zeros.
  find(needle: Uint8Array, size: number, align = 1): number {
    if (size > this.longest) return -1
    const first = needle.findIndex((b) => b !== 0)
    if (first === -1) return this.findZeros(size, align)
    if (size - first < 3) return this.findShort(needle, size, align, first)
    this.index()
    // The three bytes of the needle that are in the fewest places
    let bucket = -1
    let k = first
    for (let i = first; i < needle.length && i + 3 <= size; i++) {
      if (needle[i] === 0) continue
      const b = bucketOf(needle[i], needle[i + 1] ?? 0, needle[i + 2] ?? 0)
      if (this.count[b] === 0) return -1
      if (bucket === -1 || this.count[b] < this.count[bucket]) [bucket, k] = [b, i]
    }
    for (let place = this.first[bucket]; place !== 0; place = this.next[place - 1]) {
      const i = this.partOf(place - 1)
      const address = this.parts[i].from + place - 1 - this.parts[i].at - k
      if (this.matches(needle, size, align, address, i)) return address
    }
    return -1
  }

  private findZeros(size: number, align: number): number {
    let start = 0
    let run: Run | undefined
    for (const part of this.parts) {
      if (part.run !== run) [run, start] = [part.run, part.from]
      const fits = (end: number) => end - alignUp(start, align) >= size
      for (let i = 0; i < part.head.length; i++) {
        if (part.head[i] !== 0) start = part.from + i + 1
        else if (fits(part.from + i + 1)) return alignUp(start, align)
      }
      if (fits(part.end)) return alignUp(start, align)
    }
    return -1
  }

  // Fewer than three bytes from the first that isn't zero are in no bucket
  private findShort(needle: Uint8Array, size: number, align: number, first: number): number {
    for (const [i, { from, head }] of this.parts.entries()) {
      for (let at = head.indexOf(needle[first]); at !== -1; at = head.indexOf(needle[first], at + 1)) {
        if (this.matches(needle, size, align, from + at - first, i)) return from + at - first
      }
    }
    return -1
  }

  // Whether the needle is at an address, some byte of it in part i
  private matches(needle: Uint8Array, size: number, align: number, address: number, i: number): boolean {
    const { run } = this.parts[i]
    const end = address + size
    if (address < run.start || end > run.end || address % align !== 0) return false
    while (this.parts[i].from > address) i--
    for (; i < this.parts.length && this.parts[i].from < end; i++) {
      const { from, head, end: partEnd } = this.parts[i]
      const zeros = from + head.length
      for (let a = Math.max(address, from); a < Math.min(end, zeros); a++) if (head[a - from] !== (needle[a - address] ?? 0)) return false
      for (let a = Math.max(address, zeros); a < Math.min(address + needle.length, partEnd); a++) if (needle[a - address] !== 0) return false
    }
    return true
  }

  // The part that the place with this number is in
  private partOf(place: number): number {
    let lo = 0
    let hi = this.parts.length - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (this.parts[mid].at <= place) lo = mid
      else hi = mid - 1
    }
    return lo
  }

  // Puts the places that are in no bucket yet in theirs
  private index(): void {
    const end = this.parts.at(-1)
    if (!end) return
    if (this.first.length === 0) {
      this.first = new Int32Array(BUCKETS)
      this.last = new Int32Array(BUCKETS)
      this.count = new Int32Array(BUCKETS)
    }
    const places = end.at + end.head.length
    if (places > this.next.length) {
      const grown = new Int32Array(Math.max(1024, places, this.next.length * 2))
      grown.set(this.next)
      this.next = grown
    }
    for (; this.part < this.parts.length; this.part++, this.offset = 0) {
      const { from, head, at, run } = this.parts[this.part]
      for (; this.offset < head.length; this.offset++) {
        const i = this.offset
        // Three bytes that go past the end of their run are nowhere, unless
        // more data follows it
        if (from + i + 3 > run.end) {
          if (run === end.run) return
          break
        }
        if (head[i] === 0) continue
        const byte = (address: number) => {
          let part = this.part
          while (this.parts[part].end <= address) part++
          return this.parts[part].head[address - this.parts[part].from] ?? 0
        }
        const b = i + 2 < head.length ? bucketOf(head[i], head[i + 1], head[i + 2]) : bucketOf(head[i], byte(from + i + 1), byte(from + i + 2))
        const place = at + i + 1
        if (this.count[b]++ === 0) this.first[b] = place
        else this.next[this.last[b] - 1] = place
        this.last[b] = place
      }
    }
  }
}
