// Data section builder for Encantis
// Collects string literals, deduplicates, and calculates memory offsets

import type * as AST from './ast'
import { argValue } from './ast'
import { alignOf, alignUp, dataAlign, byteSize, structLayout, enumLayout, isOptional, isValueArray, manyPointer, pointer, primitive, unwrap, type ArrayRT, type ArraySize, type PointerRT, type ResolvedType, type SliceRT, type TupleRT } from './types'
import {
  bytesToHex,
  concatBytes,
  serializeInt,
  serializeI32,
  serializeF64,
  serializeFloat,
  f32Of,
  nanBitsAt,
} from './utils'

// Helper to extract framing specifiers from sizes array
// Framings laid out with the elements: '!', a zero element after them.
function getFramings(sizes: ArraySize[] | null): ArraySize[] {
  if (!sizes) return []
  return sizes.filter(s => s === '!')
}

// Helper to check if a size is a framing specifier
function isFraming(s: ArraySize): s is '!' {
  return s === '!'
}

// Helper to get numeric sizes from sizes array
function getNumericSizes(sizes: ArraySize[] | null): number[] {
  if (!sizes) return []
  return sizes.filter((s): s is number => typeof s === 'number')
}

// Helper to get repeat count from a RepeatExpr: a literal, or a constant
// expression ([0; k]) whose value the checker worked out
function getRepeatCount(expr: AST.RepeatExpr, builder?: DataSectionBuilder): number {
  if (expr.count.kind === 'LiteralExpr' && expr.count.value.kind === 'int') {
    return Number(expr.count.value.value)
  }
  const constant = builder?.constants?.get(expr.count)
  if (constant?.kind === 'int') return Number(constant.value)
  throw new Error('RepeatExpr count must be a literal integer')
}

/**
 * Check if array type uses merged brackets (single pass serialization)
 * vs separate brackets (depth-first with pointer arrays).
 * Merged: framings apply to contiguous data (e.g., [!x!]u8)
 * Separate: nested array types requiring pointer indirection (e.g., [!][!]u8)
 */
// A framed array of slices ([!][]u8) is separate: its elements are (ptr,
// len) pairs, the strings laid out apart, as for any array of slices.
function isMergedBrackets(type: ArrayRT): boolean {
  const framings = getFramings(type.sizes)
  return framings.length > 1 ||
    (framings.length === 1 && type.element.kind !== 'array' && type.element.kind !== 'slice')
}

// The bytes of a literal: `used` of them, up to the last one that isn't zero,
// then a run of zeros. They are a way to write them, not the bytes: a repeat
// is the bytes of its one value and a count, so it costs what its value does
// until its entry is made (headOf), once it is known to fit. The zeros are
// never written: memory starts as zeros, so `[0:u8; 16777216]` is no bytes,
// here and in a data segment.
export interface Bytes {
  used: number
  zeros: number
  // Writes the `used` bytes at `at` of `into`, which is zeros there
  put(into: Uint8Array, at: number): void
}

const NO_BYTES = new Uint8Array(0)
// What has few bytes is written at once: a run of bytes is smaller than a
// way to write it
const FEW = 4096

// Bytes written out, their trailing zeros as the run.
export function bytesOf(bytes: Uint8Array): Bytes {
  let end = bytes.length
  while (end > 0 && bytes[end - 1] === 0) end--
  if (end === 0) return zerosOf(bytes.length)
  const head = end === bytes.length ? bytes : bytes.subarray(0, end)
  return { used: end, zeros: bytes.length - end, put: (into, at) => into.set(head, at) }
}

const nothing = (): void => {}
function zerosOf(count: number): Bytes {
  return { used: 0, zeros: count, put: nothing }
}

function sizeOf(bytes: Bytes): number {
  return bytes.used + bytes.zeros
}

// The bytes up to the last one that isn't zero
function headOf(bytes: Bytes): Uint8Array {
  if (bytes.used === 0) return NO_BYTES
  const head = new Uint8Array(bytes.used)
  bytes.put(head, 0)
  return head
}

// All of the bytes, the zeros too: only for what is small.
function allOf(bytes: Bytes): Uint8Array {
  const all = new Uint8Array(sizeOf(bytes))
  bytes.put(all, 0)
  return all
}

function made(bytes: Bytes): Bytes {
  if (bytes.used === 0 || bytes.used > FEW) return bytes
  const head = headOf(bytes)
  return { used: bytes.used, zeros: bytes.zeros, put: (into, at) => into.set(head, at) }
}

// One after another. Only the zeros after the last byte used stay a count.
function concat(parts: Bytes[]): Bytes {
  if (parts.length === 1) return parts[0]
  let used = 0
  let size = 0
  for (const part of parts) {
    if (part.used > 0) used = size + part.used
    size += sizeOf(part)
  }
  return made({
    used,
    zeros: size - used,
    put(into, at) {
      for (const part of parts) {
        part.put(into, at)
        at += sizeOf(part)
      }
    },
  })
}

// `count` copies of the same bytes.
function repeat(bytes: Bytes, count: number): Bytes {
  if (count === 0) return zerosOf(0)
  const stride = sizeOf(bytes)
  if (bytes.used === 0) return zerosOf(stride * count)
  const used = stride * (count - 1) + bytes.used
  return made({
    used,
    zeros: bytes.zeros,
    put(into, at) {
      bytes.put(into, at)
      // Each copy doubles what is there.
      for (let done = stride; done < used; done *= 2) into.copyWithin(at + done, at, at + Math.min(done, used - done))
    },
  })
}

// What the data of a program can be at most (reference 2.12): the memory it
// lies in, a 32-bit memory's 4 GiB, and by the limits of the WebAssembly JS
// API, the data segments of a module and the bytes they hold, no more than
// the module itself, 1 GiB.
export const MAX_DATA_MEMORY = 65536 * 65536
export const MAX_DATA_SEGMENTS = 100000
export const MAX_DATA_BYTES = 1024 * 1024 * 1024
// The compiler writes a module as text, one string, with a byte that is no
// printable character as three (escapeWatString). No engine has a string of
// more characters than these.
const MAX_TEXT = 2 ** 31 - 1

// Data over one of these, found before its bytes are written. `id` is the
// literal that goes over, in the module `source` of those laid out.
export class DataLimitError extends Error {
  source = -1
  id = 0
}

const memoryOver = (bytes: number): DataLimitError =>
  new DataLimitError(`the data takes ${bytes} bytes of memory, more than the ${MAX_DATA_MEMORY} (4 GiB) a wasm memory can hold`)

// An interned string entry in the data section
export interface DataEntry {
  head: Uint8Array // The bytes up to the last one that isn't zero; zeros follow up to `length`
  readonly bytes: Uint8Array // All of them (includes null terminator for strings)
  offset: number // Offset in the data section
  length: number // Length in bytes (includes null terminator for strings)
  explicit: boolean // True for user-specified memory data, false for auto-interned literals
  labels: string[] // Names/descriptions of declarations using this entry
}

function dataEntry(head: Uint8Array, length: number, offset: number, explicit: boolean): DataEntry {
  return {
    head,
    get bytes() {
      if (head.length === length) return head
      const all = new Uint8Array(length)
      all.set(head)
      return all
    },
    offset,
    length,
    explicit,
    labels: [],
  }
}

// Cells of zeros, which no segment holds: a repeat can have millions of them,
// so those past the number of segments a module can have are one entry, from
// where the first of them begins to where the last ends
class ZeroCells {
  readonly entries: DataEntry[] = []

  push(offset: number, length: number): void {
    if (this.entries.length < MAX_DATA_SEGMENTS) this.entries.push(dataEntry(NO_BYTES, length, offset, false))
    else {
      const last = this.entries[MAX_DATA_SEGMENTS - 1]
      last.length = offset + length - last.offset
    }
  }
}

// Result of building the data section
export interface DataSection {
  // All unique data entries (explicit + interned literals), sorted by offset
  entries: DataEntry[]

  // Total size of the data section in bytes
  totalSize: number

  // Offset where automatic (interned) data starts
  // (after any explicit data blocks)
  autoDataStart: number

  // Errors (e.g., overlapping explicit entries)
  errors: string[]
}

/**
 * Builder for constructing a WASM data section.
 *
 * Two-pass algorithm:
 * 1. Explicit data (from memory declarations) placed at specified offsets
 * 2. Auto data (interned literals) placed after explicit entries
 *
 * Deduplicates identical byte sequences using hex-encoded keys.
 * Also deduplicates by finding substrings within already-written data.
 */
// Bytes at the start of memory that data the compiler places never takes
const NULL_PAGE = 8

export class DataSectionBuilder {
  /** What the checker read a call as, where that is no call: a type that is
   *  called, Vec(u32)(p, 0, cap), is the struct of its arguments. */
  built?: ReadonlyMap<AST.CallExpr, AST.Expr>
  /** The values the checker worked out for the parts of literals that are
   *  not literals themselves (1 + 1, sizeof(u64), a def, the name of data). */
  constants?: ReadonlyMap<AST.Expr, StoredValue>
  /** Where the literal of the module being laid out with this id is, laying
   *  it out first if it isn't yet: the place a data_ptr constant names. */
  dataRef?: (id: number) => DataRef | null
  /** Which element of a tuple gives each field, where that is not the one at
   *  the field's place (see TypeCheckResult.fieldOrder). */
  fieldOrder?: ReadonlyMap<AST.TupleExpr, number[]>
  /** The variant each variant value and constructor is, and the payload of
   *  each constructor (see TypeCheckResult.variants and payloads). */
  variants?: ReadonlyMap<AST.Expr, number>
  payloads?: ReadonlyMap<AST.CallExpr, AST.TupleExpr>
  /** `mut` literals laid out in cells of their own where a pointer is
   *  wanted (TypeCheckResult.cells): in data, the pointer is the cell's
   *  address. */
  cells?: ReadonlyMap<AST.Expr, unknown>
  /** The literals that are writable data with no `mut` written
   *  (TypeCheckResult.writable). */
  writable?: ReadonlySet<AST.Expr>
  /** Set while a later copy of a repeated value is laid out: a cell made
   *  for a value in it is laid out again, a cell of the copy's own. */
  freshCells = false
  /** The literal a fresh cell is being laid out for: its own bytes, not
   *  its cell again. */
  inCell: AST.Expr | null = null
  /** Set while literals are laid out for their sizes alone (placedSizes):
   *  a repeat is its value's bytes counted that many times, not written out,
   *  and nothing has an address. */
  sizing = false
  /** The bytes of the entry placed last (`data name @ address`) */
  placedSize: number | null = null
  /** How many entries one laid out for its size alone stands for: those in a
   *  repeated value with cells of its own are laid out once for all copies */
  copies = 1
  /** What was laid out so far takes */
  taken = { memory: 0, bytes: 0, segments: 0, text: 0 }
  /** How many entries were made so far */
  entriesMade = 0
  private internedMap = new Map<string, DataEntry>()
  /** Mutable entries that skip deduplication */
  private mutEntries: DataEntry[] = []
  /** The cells of zeros the copies of a repeated value have */
  private readonly zeroCells = new ZeroCells()
  /** Next available offset for placing new interned data */
  private currentOffset = 0
  get end(): number {
    return Math.max(this.currentOffset, this.placedEnd)
  }

  /** Where the data laid out here starts */
  private dataStart = 0

  // Set where auto data starts (for layoutLiterals with explicit addresses)
  setAutoDataStart(offset: number): void {
    this.currentOffset = offset
    this.dataStart = offset
  }

  addLabel(offset: number, label: string): void {
    for (const entry of this.internedMap.values()) {
      if (offset >= entry.offset && offset < entry.offset + entry.length) {
        if (!entry.labels.includes(label)) entry.labels.push(label)
        return
      }
    }
    for (const entry of this.mutEntries) {
      if (offset >= entry.offset && offset < entry.offset + entry.length) {
        if (!entry.labels.includes(label)) entry.labels.push(label)
        return
      }
    }
  }

  result(): DataSection {
    const interned = Array.from(this.internedMap.values())
    // Include both interned (deduplicated) and mutable entries
    const entries = [...interned, ...this.mutEntries, ...this.zeroCells.entries].sort((a, b) => a.offset - b.offset)

    return {
      entries,
      // With no data at all, there's no data section (and no reserved bytes).
      totalSize: entries.length > 0 ? this.end : 0,
      autoDataStart: 0,
      errors: [],
    }
  }

  // Intern arbitrary bytes, returning a DataRef
  // Used by type-aware serialization
  // If skipDedup is true, always allocate new space (for mutable data)
  // The ranges `data name @ address` places entries in, which data the
  // compiler places goes around
  private reserved: { start: number; end: number }[] = []
  private placedEnd = 0

  // Keeps [start, start + size) for an entry placed there
  reserve(start: number, size: number): void {
    // An empty entry takes no bytes
    if (size === 0) return
    for (const r of this.reserved) {
      if (start < r.end && r.start < start + size) throw new Error(`data placed at ${start} overlaps data placed at ${r.start} to ${r.end}`)
    }
    this.reserved.push({ start, end: start + size })
    this.placedEnd = Math.max(this.placedEnd, start + size)
  }

  // Counts `times` entries of these bytes, before they are written: data over
  // a limit is an error that says its size, and takes no memory here. (How
  // much memory all of it takes is said once all of it is laid out.)
  private take(bytes: Bytes, times = 1): void {
    const size = this.sizing ? this.taken.memory += sizeOf(bytes) * times : 0
    const used = this.taken.bytes += bytes.used * times
    const segments = this.taken.segments += bytes.used > 0 ? times : 0
    refuseOver(size, used, segments)
  }

  // Counts the characters of bytes written out
  private takeText(head: Uint8Array): void {
    let text = this.taken.text
    for (let i = 0; i < head.length; i++) text += PLAIN[head[i]] ? 1 : 3
    this.taken.text = text
    if (text > MAX_TEXT) throw new DataLimitError(`the data takes ${text} characters in the module's text, more than the ${MAX_TEXT} a string can have`)
  }

  // Bytes placed at an address of their own, shared with no other data
  private placeAt(bytes: Bytes, at: number): DataRef {
    this.take(bytes)
    const head = headOf(bytes)
    this.takeText(head)
    const entry = dataEntry(head, sizeOf(bytes), at, true)
    this.mutEntries.push(entry)
    // An empty entry takes no bytes, and asks for no memory
    if (entry.length > 0) this.placedEnd = Math.max(this.placedEnd, at + entry.length)
    return { ptr: at, len: entry.length }
  }

  // Where `size` bytes of compiler-placed data can go from `offset`: past
  // any placed range they would overlap
  private freeFrom(offset: number, size: number): number {
    for (let moved = true; moved; ) {
      moved = false
      for (const r of this.reserved) {
        if (offset < r.end && r.start < offset + size) {
          offset = r.end
          moved = true
        }
      }
    }
    return offset
  }

  // `align`: where the bytes must start at a multiple of it, the alignment
  // of what they hold, up to 8 (type-system 5.17). Shared bytes are shared
  // only where they lie at such a multiple.
  internBytes(given: Uint8Array | Bytes, skipDedup = false, at?: number, align = 1): DataRef {
    const bytes = given instanceof Uint8Array ? bytesOf(given) : given
    const size = sizeOf(bytes)
    if (at !== undefined) this.placedSize = size
    if (this.sizing) {
      // (bytes that may be shared take what they take once)
      if (skipDedup || at !== undefined) this.take(bytes, this.copies)
      else refuseOver(size, bytes.used, 1)
      return { ptr: at ?? NULL_PAGE, len: size }
    }
    if (at !== undefined) return this.placeAt(bytes, at)
    // No bytes need no place of their own, mutable or not. An empty literal
    // is where the data starts, which is never 0 (see NULL_PAGE).
    if (size === 0) return { ptr: alignUp(Math.max(this.dataStart, NULL_PAGE), align), len: 0 }

    refuseOver(size, bytes.used, 1)
    const head = headOf(bytes)
    const key = skipDedup ? '' : this.keyOf(head, size)
    const known = skipDedup ? undefined : this.internedMap.get(key)

    if (!skipDedup) {
      // 1. Check exact-match cache first (fast path)
      const copy = known && known.offset % align !== 0 ? this.internedMap.get(`${key}@${align}`) : known
      if (copy) return { ptr: copy.offset, len: copy.length }

      // 2. Scan existing data for substring match
      const existingOffset = this.findSubstring(head, size, align)
      if (existingOffset !== -1) {
        // Found! Return ref without adding to entries (we're reusing, not writing)
        return { ptr: existingOffset, len: size }
      }
    }

    // 3. Not found (or skipDedup) - write new bytes, at the next free
    // multiple of align
    this.currentOffset = this.freeFrom(alignUp(this.currentOffset, align), size)
    while (this.currentOffset % align !== 0) this.currentOffset = this.freeFrom(alignUp(this.currentOffset, align), size)
    this.take(bytes)
    this.takeText(head)
    if (this.freshCells && skipDedup && head.length === 0) {
      const ptr = this.currentOffset
      this.zeroCells.push(ptr, size)
      this.entriesMade++
      this.currentOffset += size
      return { ptr, len: size }
    }
    const entry = dataEntry(head, size, this.currentOffset, false)
    // Mutable data is tracked apart and shared with no later lookup.
    this.entriesMade++
    if (skipDedup) this.mutEntries.push(entry)
    else {
      // Immutable data: cache for deduplication. Bytes laid out again
      // aligned, where the same bytes lie unaligned, are kept under a key of
      // their own: the others stay where they are, for what points at them.
      this.internedMap.set(known ? `${key}@${align}` : key, entry)
      this.regions = null
    }
    this.currentOffset += size

    return { ptr: entry.offset, len: entry.length }
  }

  // The key of bytes in internedMap: the bytes where they are few, else a
  // number made of them, and one more for each other entry that has the same
  private keyOf(head: Uint8Array, size: number): string {
    if (head.length <= 64) return `${bytesToHex(head)}+${size - head.length}`
    let hash = 0x811c9dc5
    for (let i = 0; i < head.length; i++) hash = Math.imul(hash ^ head[i], 0x01000193)
    let key = `${hash >>> 0}:${head.length}+${size - head.length}`
    for (let entry = this.internedMap.get(key); entry && !sameBytes(entry.head, head); entry = this.internedMap.get(key)) key += "'"
    return key
  }

  // The immutable data written so far, as runs of entries that follow each
  // other with no gap, in the order of their addresses.
  private regions: DataEntry[][] | null = null

  private immutableRegions(): DataEntry[][] {
    if (this.regions) return this.regions
    const entries = [...this.internedMap.values()].filter((e) => e.length > 0).sort((a, b) => a.offset - b.offset)
    const regions: DataEntry[][] = []
    for (const entry of entries) {
      const last = regions.at(-1)
      const end = last ? last.at(-1)! : null
      if (last && end && end.offset + end.length === entry.offset) last.push(entry)
      else regions.push([entry])
    }
    this.regions = regions
    return regions
  }

  // Search the immutable data written so far for needle, returning its offset
  // or -1. Matches must lie entirely inside immutable entries: mutable data
  // can change at runtime, and the gaps it leaves would otherwise read as zeros
  // and match any run of zero bytes. The first match in address order, as a
  // scan of every byte would find it, but the zeros an entry ends with are
  // only counted, never visited. Only a match at a multiple of align counts.
  private findSubstring(needle: Uint8Array, size: number, align = 1): number {
    if (this.currentOffset < size) return -1
    if (size === 0) return 0
    for (const region of this.immutableRegions()) {
      const at = findIn(region, needle, size, align)
      if (at !== -1) return at
    }
    return -1
  }
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false
  return true
}

function refuseOver(memory: number, bytes: number, segments: number): void {
  if (memory > MAX_DATA_MEMORY) throw memoryOver(memory)
  if (bytes > MAX_DATA_BYTES) throw new DataLimitError(`the module would hold ${bytes} bytes of data, more than the ${MAX_DATA_BYTES} (1 GiB) a wasm module can be`)
  if (segments > MAX_DATA_SEGMENTS) throw new DataLimitError(`the data is ${segments} data segments, more than the ${MAX_DATA_SEGMENTS} a wasm module can have`)
}

// The first place in a run of entries with no gap between them where the
// needle's bytes are, at a multiple of align, or -1.
function findIn(region: DataEntry[], needle: Uint8Array, size: number, align = 1): number {
  const start = region[0].offset
  const end = region.at(-1)!.offset + region.at(-1)!.length
  if (end - start < size) return -1
  // The byte at an address of the region: past an entry's head, zero.
  const heads = region.map((e) => ({ from: e.offset, head: e.head }))
  const byteAt = (address: number): number => {
    let lo = 0
    let hi = heads.length - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if (heads[mid].from <= address) lo = mid
      else hi = mid - 1
    }
    const h = heads[lo]
    const i = address - h.from
    return i < h.head.length ? h.head[i] : 0
  }
  // Whether nothing but zeros lies in [from, to).
  const zerosIn = (from: number, to: number): boolean => {
    for (const h of heads) {
      const lo = Math.max(from, h.from)
      const hi = Math.min(to, h.from + h.head.length)
      for (let a = lo; a < hi; a++) if (h.head[a - h.from] !== 0) return false
    }
    return true
  }
  const matchesAt = (p: number): boolean => {
    if (p < start || p + size > end || p % align !== 0) return false
    for (let k = 0; k < needle.length; k++) if (byteAt(p + k) !== needle[k]) return false
    return zerosIn(p + needle.length, p + size)
  }
  if (needle.length === 0) {
    // All zeros: the first run of `size` of them from a multiple of align.
    let runStart = start
    const fits = (runEnd: number) => runEnd - alignUp(runStart, align) >= size
    for (const entry of region) {
      for (let i = 0; i < entry.head.length; i++) {
        if (entry.head[i] !== 0) runStart = entry.offset + i + 1
        else if (fits(entry.offset + i + 1)) return alignUp(runStart, align)
      }
      if (fits(entry.offset + entry.length)) return alignUp(runStart, align)
    }
    return -1
  }
  // The needle's first byte that isn't zero lies in some entry's head: each
  // place a byte there equals it is where a match could be.
  const first = needle.findIndex((b) => b !== 0)
  const wanted = needle[first]
  for (const h of heads) {
    for (let i = 0; i < h.head.length; i++) {
      if (h.head[i] === wanted && matchesAt(h.from + i - first)) return h.from + i - first
    }
  }
  return -1
}

/**
 * Serialize a DataSection to a single byte array for embedding in WASM.
 * @param section The data section to serialize
 * @returns Byte array with all entries at their correct offsets
 */
export function serializeDataSection(section: DataSection): Uint8Array {
  const result = new Uint8Array(section.totalSize)

  for (const entry of section.entries) {
    // Copy bytes (null terminators already included for strings); memory
    // starts as zeros, so those after the last other byte are there already.
    result.set(entry.head, entry.offset)
  }

  return result
}

/**
 * Format a DataSection as WAT data segment declarations.
 * Each entry becomes: (data (i32.const OFFSET) "ESCAPED_BYTES")
 * Non-printable bytes are escaped as \xx hex.
 * @param section The data section to format
 * @returns Array of WAT data segment strings
 */
function describeBytes(bytes: Uint8Array): string {
  const isPrintable = bytes.every(b => (b >= 0x20 && b <= 0x7e) || b === 0x0a || b === 0x0d || b === 0x09 || b === 0x00)
  if (isPrintable && bytes.length > 0) {
    // (the first 40 characters of it are shown)
    let s = new TextDecoder().decode(bytes.subarray(0, 64)).replace(/\0/g, '\\0').replace(/\n/g, '\\n')
    if (s.length > 40) s = s.slice(0, 37) + '...'
    return `"${s}"`
  }
  if (bytes.length % 4 === 0 && bytes.length <= 32) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    const vals: number[] = []
    for (let i = 0; i < bytes.length; i += 4) vals.push(view.getInt32(i, true))
    return `[${vals.join(', ')}]`
  }
  return `${bytes.length} bytes`
}

// A segment holds an entry's bytes up to the last one that isn't zero:
// memory starts as zeros, so the zeros after it need no bytes in the module,
// and an entry of zeros needs no segment. The entry keeps its place and size.
export function dataToWat(section: DataSection): string[] {
  const segments: string[] = []

  for (const entry of section.entries) {
    const label = entry.labels.length > 0 ? entry.labels.join(', ') : null
    if (entry.head.length === 0) {
      const desc = label ?? `${entry.length} zero bytes`
      segments.push(`  ;; ${entry.length} zero bytes at 0x${entry.offset.toString(16)} — ${desc}`)
      continue
    }
    // A short entry is described by all of its bytes, as it lies in memory;
    // a long one is text or a count of bytes.
    const long = entry.length > 64 ? describeBytes(entry.head) : null
    const auto = !label ? (long === null ? describeBytes(entry.bytes) : long.startsWith('"') ? long : `${entry.length} bytes`) : null
    const escaped = escapeWatString(entry.head)
    const comment = label ?? (auto && !auto.startsWith('"') ? auto : null)
    segments.push(`(data (i32.const ${entry.offset}) "${escaped}")${comment ? '  ;; ' + comment : ''}`)
  }

  return segments
}

// Escape bytes for a WAT string: printable ASCII except " and \ as it is,
// any other byte as \ and two digits of hex. A piece at a time, each of one
// run of characters, for data of many bytes.
const PLAIN = Array.from({ length: 256 }, (_, byte) => byte >= 32 && byte < 127 && byte !== 0x22 && byte !== 0x5c)
const HEX = new TextEncoder().encode('0123456789abcdef')
const PIECE = 1 << 16
function escapeWatString(bytes: Uint8Array): string {
  let result = ''
  const text = new Uint8Array(3 * Math.min(PIECE, bytes.length))
  const decoder = new TextDecoder()
  for (let from = 0; from < bytes.length; from += PIECE) {
    let n = 0
    for (let i = from; i < Math.min(from + PIECE, bytes.length); i++) {
      const byte = bytes[i]
      if (PLAIN[byte]) text[n++] = byte
      else {
        text[n++] = 0x5c
        text[n++] = HEX[byte >> 4]
        text[n++] = HEX[byte & 15]
      }
    }
    result += decoder.decode(text.subarray(0, n))
  }
  return result
}

// === Type-aware literal serialization ===

// Reference to data in the data section
export interface DataRef {
  ptr: number // Offset in data section
  len: number // Byte length or element count (for slices)
}

// === Part extraction for global sorting ===

// A serializable part extracted from literal tree
interface SerializablePart {
  id: number                        // Unique ID for this part
  expr: AST.Expr                    // The expression to serialize
  type: ArrayRT                   // Target type
  depth: number                     // Nesting depth (0=top-level, higher=inner)
  parentId: number | null           // Parent part's ID (for separate bracket children)
  childIndices: number[]            // Indices of this part's children (filled during collection)
  isPointerArray: boolean           // True if this is a pointer array (parent of separate bracket)
  literalId: number | string | undefined  // Original literal ID for refs
}

let partIdCounter = 0

// Extract all parts from a literal, returning them in a flat list
// Parts are returned in order they were discovered (depth-first)
function collectParts(
  expr: AST.Expr,
  type: ArrayRT,
  depth: number,
  parentId: number | null,
  literalId: number | string | undefined,
  parts: SerializablePart[],
): number {
  const thisId = partIdCounter++

  if (isMergedBrackets(type) || unwrap(type.element).kind !== 'slice') {
    // Merged or leaf (rows of an array of arrays lie in place): serialize as a single unit
    parts.push({
      id: thisId,
      expr,
      type,
      depth,
      parentId,
      childIndices: [],
      isPointerArray: false,
      literalId: depth === 0 ? literalId : undefined,
    })
    return thisId
  }

  // Separate brackets or slice elements: extract children first, then this part as pointer array
  if (expr.kind !== 'ArrayExpr') {
    throw new Error(`Expected ArrayExpr for separate brackets, got ${expr.kind}`)
  }

  // For slice elements []T, the inner type is an array to be allocated separately
  const innerType: ArrayRT = type.element.kind === 'slice'
    ? { kind: 'array', element: type.element.element, sizes: ['_'] }
    : type.element as ArrayRT
  const childIds: number[] = []

  // Recursively collect children at depth+1
  for (const elem of expr.elements) {
    const childId = collectParts(elem, innerType, depth + 1, thisId, undefined, parts)
    childIds.push(childId)
  }

  // Add this part as a pointer array (depends on children)
  parts.push({
    id: thisId,
    expr,
    type,
    depth,
    parentId,
    childIndices: childIds,
    isPointerArray: true,
    literalId: depth === 0 ? literalId : undefined,
  })

  return thisId
}

// Sort score for parts - higher = process first
// Priority:
//   1. Non-pointer-arrays first (sorted by specifier count, more = higher)
//   2. Pointer arrays last (sorted by depth desc, then specifier count)
function partSortScore(part: SerializablePart): number {
  const specCount = part.type.sizes?.filter(s => s === '!').length ?? 0

  if (part.isPointerArray) {
    // Pointer arrays come after ALL non-pointer-arrays
    // Among pointer arrays: deeper ones first (for nested separate brackets),
    // then by specifier count
    const hasFixedSize = part.type.sizes?.some(s => typeof s === 'number') ?? false
    const specScore = specCount > 0 ? 10 + specCount : (hasFixedSize ? 1 : 0)
    return -10000 + part.depth * 100 + specScore
  }

  // Non-pointer-arrays: sort by specifier count (more = higher priority)
  if (specCount > 0) {
    return 1000 + specCount
  } else if (part.type.sizes?.some(s => typeof s === 'number')) {
    return 100
  }
  return 0 // Slices
}

// Serialize parts in sorted order
function serializeSortedParts(
  parts: SerializablePart[],
  builder: DataSectionBuilder,
): Map<number, DataRef> {
  const refMap = new Map<number, DataRef>()

  // Sort by score descending
  const sorted = [...parts].sort((a, b) => partSortScore(b) - partSortScore(a))

  for (const part of sorted) {
    const skipDedup = isMutExpr(part.expr, builder)
    if (part.isPointerArray) {
      // Pointer array: look up child refs and encode
      const childRefs: DataRef[] = []
      for (const childId of part.childIndices) {
        const childRef = refMap.get(childId)
        if (!childRef) {
          throw new Error(`Child ${childId} not serialized before parent ${part.id}`)
        }
        childRefs.push(childRef)
      }

      // Check if INNER type (children) are slices - determines if we store (ptr,len) pairs
      const innerType = part.type.element
      const childrenAreSlices = innerType.kind === 'slice' ||
        (innerType.kind === 'array' && (innerType.sizes === null || innerType.sizes.length === 0))
      const pointerBytes = encodePointerArray(childRefs, getFramings(part.type.sizes), childrenAreSlices)
      const ref = builder.internBytes(pointerBytes, skipDedup, undefined, 4)
      refMap.set(part.id, ref)
    } else {
      // Merged or leaf: serialize directly
      const ref = serializeLiteral(part.expr, part.type, builder, undefined, skipDedup)
      refMap.set(part.id, ref)
    }
  }

  return refMap
}

// Whether each copy of a repeated value lays out cells of its own: where
// the element holds a mutable pointer or slice, at any depth in place, and
// the value is a literal that makes the cell it points at (an address
// written as a number makes none, and repeats as its bytes do).
function ownCells(element: ResolvedType, value: AST.Expr, builder: DataSectionBuilder): boolean {
  // A value holds no value of its own type: the walk ends at a pointer.
  const holds = (t: ResolvedType): boolean => {
    const u = unwrap(t)
    if (u.kind === 'pointer' || u.kind === 'slice') return !!u.mutable
    if (u.kind === 'array') return isValueArray(u) && holds(u.element)
    if (u.kind === 'tuple') return u.fields.some((f) => holds(f.type))
    if (u.kind === 'enum') return u.variants.some((v) => v.fields?.some((f) => holds(f.type)) ?? false)
    return false
  }
  // Whether `x`, for a `t`, makes a cell where a mutable pointer or slice is:
  // walked field by field, so (p: 0 as *mut u8, a: [0]) makes none, and
  // repeats as its bytes do.
  const makes = (t: ResolvedType, x: AST.Expr): boolean => {
    if (!holds(t)) return false
    const u = unwrap(t)
    let v = ungroup(x)
    while (v.kind === 'AnnotationExpr') v = ungroup(v.expr)
    if (u.kind === 'pointer' || u.kind === 'slice') {
      return isMutExpr(x, builder) || v.kind === 'ArrayExpr' || v.kind === 'RepeatExpr' || v.kind === 'TupleExpr' || v.kind === 'CallExpr' ||
        (v.kind === 'LiteralExpr' && v.value.kind === 'string') || (v.kind === 'UnaryExpr' && v.op === '&')
    }
    if (u.kind === 'array') {
      if (v.kind === 'ArrayExpr') return v.elements.some((el) => makes(u.element, el))
      if (v.kind === 'RepeatExpr') return makes(u.element, v.value)
      return false
    }
    if (u.kind === 'tuple' && (v.kind === 'TupleExpr' || v.kind === 'CallExpr')) {
      const args = v.kind === 'TupleExpr' ? v.elements : v.args
      return args.some((a, i) => {
        const value = argValue(a)
        if (!value) return false
        const f = a.name ? u.fields.find((g) => g.name === a.name) : u.fields[i]
        return f ? makes(f.type, value) : true
      })
    }
    // A variant's payload: as a value of any of its fields
    if (u.kind === 'enum' && v.kind === 'CallExpr') {
      return v.args.some((a) => {
        const value = argValue(a)
        return !!value && u.variants.some((w) => w.fields?.some((f) => makes(f.type, value)) ?? false)
      })
    }
    return isMutExpr(x, builder)
  }
  return makes(element, value)
}

// (x) is x: parentheses around one expression parse as a group or a
// one-element tuple, and what is laid out is the expression inside.
function ungroup(expr: AST.Expr): AST.Expr {
  if (expr.kind === 'GroupExpr') return ungroup(expr.expr)
  if (expr.kind === 'TupleExpr' && expr.elements.length === 1 && !expr.elements[0].name && expr.elements[0].value) {
    return ungroup(expr.elements[0].value)
  }
  return expr
}

/**
 * Serialize a literal expression to bytes based on target type.
 * Handles both merged brackets (*[![!u8]] - single contiguous write) and
 * separate brackets (*[!*[!u8]] - depth-first with pointer arrays).
 * @param expr The literal expression (LiteralExpr or ArrayExpr)
 * @param targetType The indexed type to serialize as
 * @param builder The data section builder for interning
 * @returns DataRef with pointer offset and length for codegen
 */
// Whether a literal is writable data, which shares its bytes with no other
function isMutExpr(expr: AST.Expr, builder: DataSectionBuilder): boolean {
  if (('mut' in expr && (expr as { mut?: boolean }).mut) || builder.writable?.has(expr)) return true
  if (expr.kind === 'AnnotationExpr') return isMutExpr(expr.expr, builder)
  return false
}

// A part of a literal that is only known when the program runs: neither a
// literal nor a value the checker worked out. Codegen stores such parts into
// the literal's cell each time the literal is evaluated (emitRuntimeSlots),
// so a literal with one is a cell of its own: shared with an equal literal,
// it would hold the other's values.
function hasRuntimePart(expr: AST.Expr, builder: DataSectionBuilder): boolean {
  let e = ungroup(expr)
  while (e.kind === 'AnnotationExpr') e = ungroup(e.expr)
  switch (e.kind) {
    case 'LiteralExpr':
      return false
    case 'IdentExpr':
      // A unit variant is its tag
      return !builder.variants?.has(e) && !builder.constants?.has(e)
    case 'ArrayExpr':
      return e.elements.some((element) => hasRuntimePart(element, builder))
    case 'RepeatExpr':
      return hasRuntimePart(e.value, builder)
    case 'TupleExpr':
      return e.elements.some((element) => !argValue(element) || hasRuntimePart(argValue(element)!, builder))
    case 'CallExpr': {
      const built = builder.built?.get(e)
      if (built?.kind === 'TupleExpr') return hasRuntimePart(built, builder)
      if (e.callee.kind === 'IdentExpr' && /^[A-Z]/.test(e.callee.name)) {
        return e.args.some((arg) => !argValue(arg) || hasRuntimePart(argValue(arg)!, builder))
      }
      return !builder.constants?.has(e)
    }
    default:
      return !builder.constants?.has(e)
  }
}

// Where data lies, by its id
function placeOf({ id }: { id: number }, builder: DataSectionBuilder): DataRef {
  const ref = builder.dataRef?.(id)
  if (!ref) throw new Error(`Missing the data of literal ${id}`)
  return ref
}

// The bytes of a value the checker worked out, as an element or field of
// this type, or null when it has none there.
function constantBytes(value: StoredValue, type: ResolvedType, builder: DataSectionBuilder): Uint8Array | null {
  const t = unwrap(type)
  if (isAddress(value)) {
    const known = settled(value, (id) => placeOf({ id }, builder).ptr)
    if (t.kind === 'slice') {
      const len = value.kind === 'data_ptr' ? literalLength(placeOf(value, builder), t.element) : value.len
      if (len === undefined || known.kind !== 'int') throw new Error('A slice of static storage has no known length')
      return concatBytes([serializeI32(Number(known.value)), serializeI32(Number(len))])
    }
    value = known
  }
  if (value.kind === 'bool') return new Uint8Array([value.value ? 1 : 0])
  if (value.kind === 'int' && t.kind === 'primitive') return serializeInt(value.value, t.name)
  if (value.kind === 'int' && t.kind === 'pointer') return serializeInt(value.value, 'u32')
  if (value.kind === 'float' && t.kind === 'primitive') {
    if (value.nanBits !== undefined) {
      return serializeInt(nanBitsAt(value.nanBits, t.name === 'f32'), t.name === 'f32' ? 'u32' : 'u64')
    }
    return serializeFloat(t.name === 'f32' ? f32Of(value) : value.value, t.name)
  }
  return null
}

export function serializeLiteral(
  expr: AST.Expr,
  targetType: ArrayRT,
  builder: DataSectionBuilder,
  childRefs?: Map<number, DataRef>,
  mutable = false,
  at?: number,
): DataRef {
  const writable = mutable || isMutExpr(expr, builder)
  const skipDedup = writable || hasRuntimePart(expr, builder)
  // A none alone is its words, as an element of a row would be
  let bare: AST.Expr = expr
  while (bare.kind === 'AnnotationExpr' || bare.kind === 'GroupExpr' || bare.kind === 'CastExpr') bare = bare.expr
  const none = bare.kind === 'LiteralExpr' && bare.value.kind === 'none'
  // Arrays of arrays are nested, laid out in place one after another (5.16);
  // an array of slices holds (ptr, len) pairs, each slice laid out apart.
  if (none || isMergedBrackets(targetType) || unwrap(targetType.element).kind !== 'slice') {
    return serializeMerged(expr, targetType, builder, skipDedup, at)
  } else {
    return serializeSeparate(expr, targetType, builder, skipDedup, childRefs, writable, at)
  }
}

// Serialize merged brackets (e.g., *[![!u8]]) - single contiguous write
function serializeMerged(
  expr: AST.Expr,
  targetType: ArrayRT,
  builder: DataSectionBuilder,
  skipDedup: boolean,
  at?: number,
): DataRef {
  const bytes = buildMergedBytes(expr, targetType, builder)
  return builder.internBytes(bytes, skipDedup, at, dataAlign(targetType))
}

// Build the complete byte sequence for merged brackets
// Framing order: leftmost is outermost, rightmost is innermost
// e.g., [?,!]u8 means: ! applies to each element, ? applies to whole array
function buildMergedBytes(expr: AST.Expr, targetType: ArrayRT, builder: DataSectionBuilder): Bytes {
  const framings = getFramings(targetType.sizes)
  const elementType = targetType.element

  // For single-element types (string literal, int array), serialize directly
  if (expr.kind === 'LiteralExpr') {
    const rawBytes = bytesOf(literalToBytes(expr, elementType))
    return applyFramings(rawBytes, framings, getElementSize(elementType))
  }

  // A number laid out by itself uses the same checked value as an element,
  // including a cast or a widening (`data x: *f64 = 0.1:f32`).
  if (expr.kind === 'AnnotationExpr' || expr.kind === 'CastExpr' || expr.kind === 'UnaryExpr' || expr.kind === 'BinaryExpr') return buildElementBytes(expr, elementType, framings, builder)

  // For array expressions, serialize each element then apply outer framings
  if (expr.kind === 'ArrayExpr') {
    const elementParts: Bytes[] = []

    // Leftmost framing is outermost (applies to whole array)
    // Rightmost framings are innermost (apply to each element)
    const outerFraming = framings[0]
    const innerFramings = framings.slice(1)

    for (const elem of expr.elements) {
      const elemBytes = buildElementBytes(elem, elementType, innerFramings, builder)
      elementParts.push(elemBytes)
    }

    // Concatenate all elements
    const combined = concat(elementParts)

    // Apply outer framing (final terminator or prefix)
    if (outerFraming) {
      return applyFraming(combined, outerFraming, getElementSize(elementType))
    }
    return combined
  }

  // For repeat expressions [value; count], serialize value count times
  if (expr.kind === 'RepeatExpr') {
    const count = getRepeatCount(expr, builder)

    // Leftmost framing is outermost (applies to whole array)
    // Rightmost framings are innermost (apply to each element)
    const outerFraming = framings[0]
    const innerFramings = framings.slice(1)

    // Serialize the value once, and repeat it count times; a literal given
    // for a mutable pointer or slice is a cell of its own in each copy.
    const combined = repeated(expr.value, elementType, innerFramings, count, builder)

    // Apply outer framing (final terminator or prefix)
    if (outerFraming) {
      return applyFraming(combined, outerFraming, getElementSize(elementType))
    }
    return combined
  }

  // A single tuple (data origin = (0.0, 0.0)) or constructor (data origin =
  // Point(0, 0)): its fields, as for an element
  if ((expr.kind === 'TupleExpr' || expr.kind === 'CallExpr') && unwrap(elementType).kind === 'tuple') {
    return buildElementBytes(expr, elementType, [], builder)
  }

  // Runtime expression — emit zero placeholder, filled at runtime
  return zerosOf(getElementSize(elementType))
}

// The bytes of `count` copies of a repeated value. Where each has cells of
// its own, each is laid out, as many as there can be.
function repeated(value: AST.Expr, type: ResolvedType, framings: ArraySize[], count: number, builder: DataSectionBuilder): Bytes {
  const one = () => buildElementBytes(value, type, framings, builder)
  if (count < 2 || !ownCells(type, value, builder)) return repeat(one(), count)
  const first = one()
  const size = sizeOf(first) * count
  // (one with a cell has its address, which is not zero)
  if (first.used === 0) return zerosOf(size)
  refuseOver(size, size - first.zeros, 1)
  if (builder.sizing) return repeat(inCopies(count - 1, builder, one), count)
  const all = new Uint8Array(size)
  first.put(all, 0)
  for (let i = 1; i < count; i++) copyOf(i, builder, one).put(all, i * sizeOf(first))
  return bytesOf(all)
}

// Lays out, for their size, the `count` copies of a repeated value after the
// first: one of them, counted as many times
function inCopies<T>(count: number, builder: DataSectionBuilder, build: () => T): T {
  const was = builder.copies
  builder.copies *= count
  try {
    return copyOf(1, builder, build)
  } finally {
    builder.copies = was
  }
}

// The elements of a tuple in the order of the fields they give: by position,
// or as the checker found them by name.
function byField(expr: AST.TupleExpr, builder: DataSectionBuilder): (AST.Arg | undefined)[] {
  const order = builder.fieldOrder?.get(expr)
  return order ? order.map((element) => expr.elements[element]) : expr.elements
}

// The expressions that give a struct's fields, in the order of the type, when
// `expr` writes the struct out: a tuple gives them by position, or by name
// where it has names, and so does a constructor, which the checker gives as
// the tuple of its arguments. Type names are the identifiers that start with
// a capital letter.
function structFieldValues(expr: AST.Expr, struct: TupleRT, builder: DataSectionBuilder): (AST.Expr | null)[] | null {
  let args: (AST.Arg | undefined)[]
  // A type that is called: the checker gives its arguments as a tuple.
  const built = expr.kind === 'CallExpr' ? builder.built?.get(expr) : undefined
  if (built?.kind === 'TupleExpr') expr = built
  if (expr.kind === 'TupleExpr') {
    args = byField(expr, builder)
  } else if (expr.kind === 'CallExpr' && expr.callee.kind === 'IdentExpr' && /^[A-Z]/.test(expr.callee.name)) {
    args = expr.args
  } else {
    return null
  }
  return struct.fields.map((_, i) => (args[i] ? argValue(args[i]) : null))
}

// The bytes of one field of a struct. A slice or array-pointer field given as
// a literal points at that literal, which is laid out on its own.
// The address of the cell a `mut` literal is laid out in where a pointer is
// wanted (`data ps: *[1]*mut u32 = [mut 5]`), or null for anything else.
// The address of the cell a literal is laid out in, where the value is one:
// for a slice, with the literal's length after it
function cellAddress(expr: AST.Expr, type: ResolvedType, builder: DataSectionBuilder): Bytes | null {
  const address = cellPointer(expr, builder)
  if (!address) return null
  const t = unwrap(type)
  if (t.kind !== 'slice') return bytesOf(serializeI32(address.ptr))
  let lit = ungroup(expr)
  while (lit.kind === 'AnnotationExpr' || (lit.kind === 'UnaryExpr' && lit.op === '&')) lit = ungroup(lit.kind === 'UnaryExpr' ? lit.operand : lit.expr)
  const count = lit.kind === 'ArrayExpr' || lit.kind === 'RepeatExpr' || (lit.kind === 'LiteralExpr' && lit.value.kind === 'string')
    ? laidOutElements(lit, t.element, (e) => getRepeatCount(e, builder)) as number
    : literalLength(address, t.element)
  return bytesOf(concatBytes([serializeI32(address.ptr), serializeI32(count)]))
}

// How many elements a literal for a run of `element`s lays out: each element
// written is one, and a string among one-byte numbers is its bytes (["ab",
// "c"] is three, ["ab"; 3] six), as a string given whole is. `times` is the
// count of a repeat, null where it has none. The checker, the packer and the
// stores of a literal's run-time values all count with it.
export function laidOutElements(literal: AST.Expr, element: ResolvedType, times: (repeat: AST.RepeatExpr) => number | null): number | null {
  const bare = (e: AST.Expr): AST.Expr => {
    let el = ungroup(e)
    while (el.kind === 'AnnotationExpr') el = ungroup(el.expr)
    return el
  }
  const joins = unwrap(element).kind === 'primitive' && byteSize(element) === 1
  const each = (e: AST.Expr): number => {
    const el = bare(e)
    return joins && el.kind === 'LiteralExpr' && el.value.kind === 'string' ? el.value.bytes.length : 1
  }
  const lit = bare(literal)
  if (lit.kind === 'ArrayExpr') return lit.elements.reduce((sum, e) => sum + each(e), 0)
  if (lit.kind === 'RepeatExpr') {
    const count = times(lit)
    return count === null ? null : count * each(lit.value)
  }
  return lit.kind === 'LiteralExpr' && lit.value.kind === 'string' ? lit.value.bytes.length / getElementSize(element) : 1
}

function cellPointer(expr: AST.Expr, builder: DataSectionBuilder): DataRef | null {
  // & of a literal is the address of its cell as well, also where a part of
  // it is only known when the program runs: that part is stored into the
  // cell, and its address is no part to store again.
  let amp = ungroup(expr)
  while (amp.kind === 'AnnotationExpr') amp = ungroup(amp.expr)
  if (amp.kind === 'UnaryExpr' && amp.op === '&') {
    let lit = ungroup(amp.operand)
    while (lit.kind === 'AnnotationExpr') lit = ungroup(lit.expr)
    if (lit.kind === 'TupleExpr' || lit.kind === 'ArrayExpr' || lit.kind === 'RepeatExpr' || lit.kind === 'CallExpr') {
      const ref = builder.dataRef?.(lit.span.start)
      if (ref) return ref
    }
  }
  if (!builder.cells) return null
  let e = expr
  for (;;) {
    if (builder.cells.has(e)) break
    const inner = e.kind === 'AnnotationExpr' ? e.expr : ungroup(e)
    if (inner === e) return null
    e = inner
  }
  let lit = ungroup(e)
  while (lit.kind === 'AnnotationExpr') lit = ungroup(lit.expr)
  // In a later copy of a repeated value (`[mut 7; 2]` given for
  // `*[2]*mut u32`), the value is laid out again, in a cell of its own.
  if (lit === builder.inCell) return null
  const cell = builder.cells.get(e) as PointerRT | undefined
  if (builder.freshCells && cell && ((lit.kind === 'LiteralExpr' && lit.value.kind !== 'string') || lit.kind === 'TupleExpr' || lit.kind === 'CallExpr')) {
    const was = builder.inCell
    builder.inCell = lit
    try {
      const bytes = buildElementBytes(lit, cell.pointee, [], builder)
      return builder.internBytes(bytes, true, undefined, dataAlign(cell.pointee))
    } finally {
      builder.inCell = was
    }
  }
  return builder.dataRef?.(lit.span.start) ?? null
}

// Lays out copy `i` of a repeated value: each copy after the first makes
// cells of its own.
function copyOf<T>(i: number, builder: DataSectionBuilder, build: () => T): T {
  const was = builder.freshCells
  builder.freshCells = was || i > 0
  try {
    return build()
  } finally {
    builder.freshCells = was
  }
}

function buildFieldBytes(expr: AST.Expr, fieldType: ResolvedType, builder: DataSectionBuilder): Bytes {
  const optional = unwrap(fieldType)
  if (optional.kind === 'pointer' && optional.optional) return buildElementBytes(expr, fieldType, [], builder)
  const cell = cellAddress(expr, fieldType, builder)
  if (cell) return cell
  const t = unwrap(fieldType)
  let lit = ungroup(expr)
  while (lit.kind === 'AnnotationExpr') lit = ungroup(lit.expr)
  const isString = lit.kind === 'LiteralExpr' && lit.value.kind === 'string'
  if (isString || lit.kind === 'ArrayExpr' || lit.kind === 'RepeatExpr') {
    const pointee = t.kind === 'pointer' ? unwrap(t.pointee) : null
    const element = t.kind === 'slice' ? t.element
      : pointee?.kind === 'array' && pointee.sizes === null ? pointee.element : null
    const count = element ? laidOutElements(lit, element, (e) => getRepeatCount(e, builder)) as number
      : lit.kind === 'ArrayExpr' ? lit.elements.length
      : lit.kind === 'RepeatExpr' ? getRepeatCount(lit, builder)
      : lit.kind === 'LiteralExpr' && lit.value.kind === 'string' ? lit.value.bytes.length : 0
    // An array literal that is a cell of its own, which the program stores
    // its run-time parts into, is that cell: `p: mut [x, 0]` in a tuple laid
    // out. Its address is written here once.
    // In a later copy of a repeated value it is laid out again, a cell of
    // the copy's own.
    const own = isString || builder.freshCells ? null : builder.dataRef?.(lit.span.start)
    // Among bytes its strings are spread: its length is what is laid out.
    if (own && t.kind === 'slice') return bytesOf(concatBytes([serializeI32(own.ptr), serializeI32(unwrap(t.element).kind === 'primitive' ? literalLength(own, t.element) : count)]))
    if (own && t.kind === 'pointer') return bytesOf(serializeI32(own.ptr))
    // A literal given for a mutable pointer or slice is a copy of its own.
    // Its length is the elements laid out, a string among bytes spread.
    if (t.kind === 'slice') {
      const ref = serializeLiteral(lit, { kind: 'array', element: t.element, sizes: ['_'] }, builder, undefined, t.mutable)
      return bytesOf(concatBytes([serializeI32(ref.ptr), serializeI32(literalLength(ref, t.element))]))
    }
    if (t.kind === 'pointer' && pointee?.kind === 'array') {
      // A many-pointer has no count of its own: the literal's.
      const target = pointee.sizes === null ? { ...pointee, sizes: [count] } : pointee
      return bytesOf(serializeI32(serializeLiteral(lit, target, builder, undefined, t.mutable).ptr))
    }
  }
  return buildElementBytes(expr, fieldType, [], builder)
}

// Build bytes for a single element with inner framings
// Framings are ordered: leftmost is outermost, rightmost is innermost
function buildElementBytes(
  expr: AST.Expr,
  elementType: ResolvedType,
  framings: ArraySize[],
  builder: DataSectionBuilder,
): Bytes {
  if (isNone(expr, elementType)) return applyFramings(noneBytes(elementType), framings, getElementSize(elementType))
  // A ?*T that is present: its address, as a plain pointer's
  const optional = unwrap(elementType)
  if (optional.kind === 'pointer' && optional.optional) {
    const plain: PointerRT = { ...optional }
    delete plain.optional
    return buildElementBytes(expr, plain, framings, builder)
  }
  const cell = cellAddress(expr, elementType, builder)
  if (cell) return framings.length === 0 ? cell : applyFramings(cell, framings, unwrap(elementType).kind === 'slice' ? 8 : 4)
  // Use the value in its computation type before widening to storage.
  const constant = builder.constants?.get(expr)
  const bytes = constant && constantBytes(constant, elementType, builder)
  if (bytes) return applyFramings(bytesOf(bytes), framings, getElementSize(unwrap(elementType)))
  if (expr.kind === 'AnnotationExpr') return buildElementBytes(expr.expr, elementType, framings, builder)
  // A name, or a reference to a type declared further down (also where a
  // type refers to itself), is laid out as the type it names.
  elementType = unwrap(elementType)

  // An element that is a pointer to an array, given as a literal
  // (*[2]*[3]i32 = [[1, 2, 3], [4, 5, 6]], *[2][*]u8 = ["ab", "cd"]): the
  // literal is laid out apart, and the element is its address, as a field's.
  const pointer = unwrap(elementType)
  let lit = ungroup(expr)
  while (lit.kind === 'AnnotationExpr') lit = ungroup(lit.expr)
  const laidOut = (lit.kind === 'LiteralExpr' && lit.value.kind === 'string') || lit.kind === 'ArrayExpr' || lit.kind === 'RepeatExpr'
  if (pointer.kind === 'pointer' && laidOut) {
    const address = buildFieldBytes(lit, elementType, builder)
    return framings.length === 0 ? address : applyFramings(address, framings, 4)
  }
  // So is a slice among the elements of a row in place (*[2][2][]u8): the
  // element is its address and length.
  if (pointer.kind === 'slice' && laidOut && framings.length === 0) return buildFieldBytes(lit, elementType, builder)

  if (expr.kind === 'LiteralExpr') {
    // If elementType is a slice, we need to unwrap it to get the actual element type
    // for serialization. This happens when a literal is used where a slice is expected.
    const actualType = elementType.kind === 'slice' ? unwrap(elementType.element) : elementType
    const rawBytes = bytesOf(literalToBytes(expr, actualType))
    if (framings.length === 0) {
      return rawBytes
    }
    // Apply framings - for a single literal, apply all framings
    return applyFramings(rawBytes, framings, getElementSize(actualType))
  }

  if (expr.kind === 'ArrayExpr') {
    const parts: Bytes[] = []
    const innerElementType = arrayElementType(elementType)

    if (framings.length > 0) {
      const outerFraming = framings[0]
      const innerFramings = framings.slice(1)
      for (const elem of expr.elements) {
        parts.push(buildElementBytes(elem, innerElementType, innerFramings, builder))
      }
      const combined = concat(parts)
      return applyFraming(combined, outerFraming, getElementSize(innerElementType))
    }

    for (const elem of expr.elements) {
      parts.push(buildElementBytes(elem, innerElementType, [], builder))
    }
    return concat(parts)
  }

  if (expr.kind === 'RepeatExpr') {
    // [value; count] - repeat the value bytes count times
    // If elementType is a slice, unwrap it for the inner elements
    const innerElementType = arrayElementType(elementType)
    const count = getRepeatCount(expr, builder)
    const combined = repeated(expr.value, innerElementType, framings.slice(1), count, builder)
    if (framings.length > 0) {
      return applyFraming(combined, framings[0], getElementSize(innerElementType))
    }
    return combined
  }

  // (x) is grouping: the element itself, whatever its type is.
  const struct = unwrap(elementType)
  const inner = ungroup(expr)
  if (inner !== expr) return buildElementBytes(inner, elementType, framings, builder)

  // A slice written as its two parts, (ptr, len).
  if (struct.kind === 'slice' && isSlicePair(expr)) return slicePairBytes(expr, struct, builder)

  // A variant: its tag, its payload's fields as a struct's are laid out,
  // and zeros for the padding (reference 2.9). One only known when the
  // program runs stays zero here, and is stored when it runs.
  if (struct.kind === 'enum') {
    const layout = enumLayout(struct)
    const k = builder.variants?.get(expr)
    if (!layout || k === undefined) {
      if (!hasRuntimePart(expr, builder)) throw new Error(`No bytes for the ${expr.kind} at offset ${expr.span.start}`)
      return zerosOf(byteSize(struct) ?? 0)
    }
    const tag = new Uint8Array(layout.tagBytes)
    for (let i = 0; i < layout.tagBytes; i++) tag[i] = (k >> (8 * i)) & 0xff
    const parts: Bytes[] = [bytesOf(tag)]
    const fields = struct.variants[k].fields ?? []
    const payload = expr.kind === 'CallExpr' ? builder.payloads?.get(expr) : undefined
    let size = layout.tagBytes
    if (payload) {
      byField(payload, builder).forEach((arg, i) => {
        const f = fields[i]
        if (!f) return
        const value = arg ? argValue(arg) : null
        parts.push(value ? buildFieldBytes(value, f.type, builder) : zerosOf(byteSize(f.type) ?? 0))
        size += byteSize(f.type) ?? 0
      })
    }
    parts.push(zerosOf(layout.size - size))
    return applyFramings(concat(parts), framings, layout.size)
  }

  // A struct written out, as a tuple or a constructor: its fields one after
  // another, as they lie in memory, with zeros for the padding of an extern
  // struct. A field only known when the program runs stays zero here.
  const values = struct.kind === 'tuple' ? structFieldValues(expr, struct, builder) : null
  const layout = struct.kind === 'tuple' ? structLayout(struct) : null
  if (values && layout && struct.kind === 'tuple') {
    const parts: Bytes[] = []
    let at = 0
    struct.fields.forEach((f, i) => {
      parts.push(zerosOf(layout.offsets[i] - at))
      const value = values[i]
      parts.push(value ? buildFieldBytes(value, f.type, builder) : zerosOf(byteSize(f.type) ?? 0))
      at = layout.offsets[i] + (byteSize(f.type) ?? 0)
    })
    parts.push(zerosOf(layout.size - at))
    return concat(parts)
  }

  // Runtime expressions (calls, identifiers, etc.) — emit zero placeholder
  // The actual value will be filled in at runtime via i32.store. A value that
  // is known has been written above: zeros would be a wrong one.
  if (!hasRuntimePart(expr, builder)) throw new Error(`No bytes for the ${expr.kind} at offset ${expr.span.start}`)
  const size = byteSize(elementType)
  if (size !== null) return zerosOf(size)
  return zerosOf(8) // default: ptr + len for slice
}

// (ptr, len) where a slice is expected is that slice, built from its parts.
function isSlicePair(expr: AST.Expr): expr is AST.TupleExpr {
  return expr.kind === 'TupleExpr' && expr.elements.length === 2
}

// The eight bytes of a slice given as (ptr, len): the address, a number or a
// literal that is laid out on its own, and the count of elements. A part only
// known when the program runs stays zero here.
function slicePairBytes(expr: AST.TupleExpr, type: SliceRT, builder: DataSectionBuilder): Bytes {
  const [ptr, len] = byField(expr, builder).map((part) => (part ? argValue(part) : null))
  return concat([
    ptr ? buildFieldBytes(ptr, manyPointer(type.element, type.mutable), builder) : zerosOf(4),
    len ? buildElementBytes(len, primitive('u32'), [], builder) : zerosOf(4),
  ])
}

// What the elements of an array literal are, for a target that is a slice or a
// fixed array ([N]T, as a field of a struct); anything else is the leaf type
// of merged brackets, which nested literals share.
function arrayElementType(written: ResolvedType): ResolvedType {
  const type = unwrap(written)
  if (type.kind === 'slice') return type.element
  if (type.kind === 'array' && isValueArray(type)) return type.element
  return type
}

// How many elements a literal has, from the reference to it. A reference
// counts bytes, except for a literal that is an array of slices (separate
// brackets), where it already counts elements. Rows of an array of arrays
// lie in place, counted in bytes.
export function literalLength(ref: DataRef, written: ResolvedType): number {
  const element = unwrap(written)
  if (element.kind === 'slice') return ref.len
  const size = byteSize(element)
  return size ? ref.len / size : ref.len
}

// Serialize separate brackets (e.g., [!][!]u8) - depth-first with pointer arrays
function serializeSeparate(
  expr: AST.Expr,
  targetType: ArrayRT,
  builder: DataSectionBuilder,
  skipDedup: boolean,
  refsMap?: Map<number, DataRef>,
  writable = skipDedup,
  at?: number,
): DataRef {
  if (expr.kind !== 'ArrayExpr' && expr.kind !== 'RepeatExpr') {
    throw new Error(`Expected ArrayExpr for separate brackets, got ${expr.kind}`)
  }

  const elem = unwrap(targetType.element)
  const innerType: ArrayRT = elem.kind === 'slice'
    ? { kind: 'array', element: elem.element, sizes: ['_'] }
    : elem as ArrayRT
  const isSlice = elem.kind === 'slice' || (targetType.sizes === null || targetType.sizes.length === 0)
  // An element in memory: its address, and for a slice its length
  const stride = isSlice ? 8 : 4
  const words = (ref: DataRef): Uint8Array => isSlice ? concatBytes([serializeI32(ref.ptr), serializeI32(ref.len)]) : serializeI32(ref.ptr)

  // The rows of a mutable table, or of a mutable pointer to framed arrays, are
  // written through it, and the elements of a slice of mutable slices through
  // themselves: each is its own, shared with no other data.
  const mutableChildren = elem.kind === 'slice' ? elem.mutable : writable
  const place = (element: AST.Expr): Uint8Array => {
    const child = ungroup(element)
    if (isNone(child, elem)) return new Uint8Array(stride)
    const serialized = isSerializableExpr(child)
    // The name of other data is its place, and for a slice its length.
    const constant = serialized ? undefined : constantOf(child, builder)
    if (serialized || constant?.kind === 'data_ptr') {
      const ref = serialized ? serializeLiteral(child, innerType, builder, undefined, mutableChildren) : placeOf(constant as AddressValue & { kind: 'data_ptr' }, builder)
      if (serialized && refsMap && child.span.start !== 0) refsMap.set(child.span.start, ref)
      // A (ptr, len) element holds its child's length in elements, not bytes.
      return words(isSlice ? { ptr: ref.ptr, len: literalLength(ref, innerType.element) } : ref)
    }
    // A (ptr, len) pair, or an address worked out: what it is in memory
    const pair = allOf(buildElementBytes(child, elem.kind === 'slice' ? elem : pointer(elem, false), [], builder))
    const view = new DataView(pair.buffer, pair.byteOffset, pair.byteLength)
    return words({ ptr: view.getUint32(0, true), len: elem.kind === 'slice' ? view.getUint32(4, true) : 0 })
  }

  const count = expr.kind === 'RepeatExpr' ? getRepeatCount(expr, builder) : expr.elements.length
  let combined: Bytes
  if (expr.kind === 'ArrayExpr') {
    const all = new Uint8Array(stride * count)
    for (const [i, element] of expr.elements.entries()) all.set(place(element), i * stride)
    combined = bytesOf(all)
  } else combined = repeatedRows(() => place(expr.value), count, stride, builder)

  const framing = getFramings(targetType.sizes).at(-1)
  const ref = builder.internBytes(framing ? applyFraming(combined, framing, stride) : combined, skipDedup, at, 4)
  return { ptr: ref.ptr, len: count }
}

// [row; n] is n rows, each laid out like a row written out, with cells of its
// own. A copy after the first that makes no entry of its own is what every
// copy after it is.
function repeatedRows(place: () => Uint8Array, count: number, stride: number, builder: DataSectionBuilder): Bytes {
  if (count === 0) return zerosOf(0)
  const first = place()
  if (count === 1) return bytesOf(first)
  if (builder.sizing) return concat([bytesOf(first), repeat(bytesOf(inCopies(count - 1, builder, place)), count - 1)])
  const second = copyOf(1, builder, place)
  if (count === 2) return concat([bytesOf(first), bytesOf(second)])
  const entries = builder.entriesMade
  const third = copyOf(2, builder, place)
  if (builder.entriesMade === entries) return concat([bytesOf(first), repeat(bytesOf(second), count - 1)])
  refuseOver(stride * count, stride * count, 1)
  const all = new Uint8Array(stride * count)
  for (const [i, row] of [first, second, third].entries()) all.set(row, i * stride)
  for (let i = 3; i < count; i++) all.set(copyOf(i, builder, place), i * stride)
  return bytesOf(all)
}

// `none` where an optional is wanted
function isNone(expr: AST.Expr, type: ResolvedType): boolean {
  if (!isOptional(type)) return false
  let e = ungroup(expr)
  while (e.kind === 'AnnotationExpr') e = ungroup(e.expr)
  return e.kind === 'LiteralExpr' && e.value.kind === 'none'
}

// The bytes of the none of an optional (reference 9.6): zeros, a ?*T's
// address 0, a ?[]T's address and length 0
function noneBytes(type: ResolvedType): Bytes {
  return zerosOf(unwrap(type).kind === 'slice' ? 8 : 4)
}

// The value the checker worked out for an element, through an annotation.
function constantOf(expr: AST.Expr, builder: DataSectionBuilder): StoredValue | undefined {
  let e = ungroup(expr)
  while (e.kind === 'AnnotationExpr') e = ungroup(e.expr)
  return builder.constants?.get(e)
}

function isSerializableExpr(expr: AST.Expr): boolean {
  if (expr.kind === 'LiteralExpr' || expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') return true
  if (expr.kind === 'AnnotationExpr') return isSerializableExpr(expr.expr)
  return false
}

// Encode an array of DataRefs as a pointer array
function encodePointerArray(
  refs: DataRef[],
  framings: ArraySize[],
  isSlice: boolean,
): Bytes {
  const parts: Uint8Array[] = []

  if (isSlice) {
    // Slice of slices: each element is (ptr, len) pair
    for (const ref of refs) {
      parts.push(serializeI32(ref.ptr))
      parts.push(serializeI32(ref.len))
    }
  } else {
    // Pointer array: just pointers
    for (const ref of refs) {
      parts.push(serializeI32(ref.ptr))
    }
  }

  const combined = bytesOf(concatBytes(parts))

  // Apply framings (e.g., null terminator for !)
  if (framings.length > 0) {
    const framing = framings[framings.length - 1]
    // For pointer arrays, element size is 4 (i32 pointer) or 8 (slice pair)
    const elemSize = isSlice ? 8 : 4
    return applyFraming(combined, framing, elemSize)
  }

  return combined
}

// Convert a literal expression to raw bytes based on element type
function literalToBytes(expr: AST.LiteralExpr, written: ResolvedType): Uint8Array {
  const lit = expr.value
  const elementType = unwrap(written)

  if (lit.kind === 'string') {
    return lit.bytes
  }

  if (lit.kind === 'int') {
    if (elementType.kind === 'primitive') {
      const bytes = serializeInt(lit.value, elementType.name)
      if (bytes) return bytes
    }
    // Default comptime_int to i32
    if (elementType.kind === 'comptime_int') {
      const bytes = serializeInt(lit.value, 'i32')
      if (bytes) return bytes
    }
    // A pointer given as a number is that address: four bytes in memory.
    if (elementType.kind === 'pointer') {
      const bytes = serializeInt(lit.value, 'u32')
      if (bytes) return bytes
    }
    throw new TypeError(`Cannot serialize int literal to type ${elementType.kind}`)
  }

  if (lit.kind === 'float') {
    if (elementType.kind === 'primitive') {
      // An f32 is the one nearest the decimals written (f32Of)
      const bytes = serializeFloat(elementType.name === 'f32' ? f32Of(lit) : lit.value, elementType.name)
      if (bytes) return bytes
    }
    // Default comptime_float to f64
    if (elementType.kind === 'comptime_float') {
      const bytes = serializeFloat(lit.value, 'f64')
      if (bytes) return bytes
    }
    throw new TypeError(`Cannot serialize float literal to type ${elementType.kind}`)
  }

  if (lit.kind === 'bool') {
    return new Uint8Array([lit.value ? 1 : 0])
  }

  if (lit.kind === 'none') {
    return allOf(noneBytes(elementType))
  }

  throw new TypeError(`Cannot serialize unknown literal`)
}

// Apply all framings to bytes (inside-out order)
function applyFramings(
  bytes: Bytes,
  framings: ArraySize[],
  elementSize: number,
): Bytes {
  let result = bytes
  for (const framing of framings) {
    result = applyFraming(result, framing, elementSize)
  }
  return result
}

// Apply a single framing to bytes
// Framing is '!' (null-terminated)
function applyFraming(
  bytes: Bytes,
  framing: ArraySize,
  elementSize: number,
): Bytes {
  if (framing === '!') {
    // Null terminator: append zeros of element width
    return { ...bytes, zeros: bytes.zeros + elementSize }
  }

  // Other sizes (numbers, '_') don't modify the bytes
  return bytes
}

// Get the byte size of an element type (for null terminators): a *[!]T ends
// at its first element whose bytes are all zero, so the terminator is one
// whole element, a struct's or a slice's too.
function getElementSize(written: ResolvedType): number {
  const type = unwrap(written)
  // A row of a table, or what an element pointer points at, is laid out
  // apart: the element is its address.
  if (type.kind === 'array') return 4
  // Every number (u128 is 16 bytes), pointer (a ?*T 5), slice, struct and
  // enum has its size
  return byteSize(type) || 1
}

// === Standalone Data Layout API ===

// Input for a qualified literal to be laid out
export interface QualifiedLiteral {
  // The literal value (string bytes, number array, nested arrays)
  value: LiteralValue
  // The target indexed type (determines encoding)
  type: ArrayRT
  // Optional explicit address (for memory block entries)
  address?: number
  // Optional identifier for tracking (e.g., AST offset or label)
  id?: number | string
}

// Literal value types
export type LiteralValue =
  | { kind: 'bytes'; data: Uint8Array } // String literal or raw bytes
  | { kind: 'ints'; data: bigint[] } // Integer array
  | { kind: 'floats'; data: number[] } // Float array
  | { kind: 'nested'; elements: LiteralValue[] } // Nested array

// Convert LiteralValue to mock AST.Expr for use with serializeLiteral
function literalValueToExpr(value: LiteralValue): AST.Expr {
  const span = { start: 0, end: 0 }

  switch (value.kind) {
    case 'bytes':
      return {
        kind: 'LiteralExpr',
        value: { kind: 'string', bytes: value.data },
        span,
      }
    case 'ints':
      if (value.data.length === 1) {
        return {
          kind: 'LiteralExpr',
          value: { kind: 'int', value: value.data[0], radix: 10 },
          span,
        }
      }
      return {
        kind: 'ArrayExpr',
        elements: value.data.map((v) => ({
          kind: 'LiteralExpr' as const,
          value: { kind: 'int' as const, value: v, radix: 10 as const },
          span,
        })),
        span,
      }
    case 'floats':
      if (value.data.length === 1) {
        return {
          kind: 'LiteralExpr',
          value: { kind: 'float', value: value.data[0] },
          span,
        }
      }
      return {
        kind: 'ArrayExpr',
        elements: value.data.map((v) => ({
          kind: 'LiteralExpr' as const,
          value: { kind: 'float' as const, value: v },
          span,
        })),
        span,
      }
    case 'nested':
      return {
        kind: 'ArrayExpr',
        elements: value.elements.map((elem) => literalValueToExpr(elem)),
        span,
      }
  }
}

// Result of laying out literals
export interface DataLayout {
  // Map from input id → DataRef
  refs: Map<number | string, DataRef>
  // All data entries sorted by offset
  entries: DataEntry[]
  // Total size of data section
  totalSize: number
  // Errors encountered
  errors: string[]
}

/**
 * Lay out a list of qualified literals into a data section.
 * Handles both explicit (user-specified address) and auto (interned) literals.
 *
 * Algorithm:
 * 1. Explicit literals placed at their specified addresses
 * 2. Check for overlapping explicit entries (reports errors)
 * 3. Auto literals interned after explicit entries end
 *
 * @param literals Array of qualified literals with types and optional addresses
 * @returns DataLayout with refs, entries, total size, and any errors
 */
export function layoutLiterals(literals: QualifiedLiteral[]): DataLayout {
  const builder = new DataSectionBuilder()
  const refs = new Map<number | string, DataRef>()
  const explicitEntries: { offset: number; bytes: Uint8Array }[] = []
  const errors: string[] = []

  // Separate explicit (addressed) and auto literals
  const explicit = literals.filter((lit) => lit.address !== undefined)
  const auto = literals.filter((lit) => lit.address === undefined)

  // Handle explicit entries first - serialize and place at specified address
  // (never at 0, which is null: the none of a ?*T)
  for (const lit of explicit) {
    const address = lit.address as number // filtered above
    if (address === 0) {
      errors.push('cannot place data at 0: address 0 is null, the none of a ?*T, and holds no data')
      continue
    }
    const expr = literalValueToExpr(lit.value)
    // Use a temporary builder to get the bytes
    const tempBuilder = new DataSectionBuilder()
    serializeLiteral(expr, lit.type, tempBuilder)
    const tempSection = tempBuilder.result()
    const bytes = tempSection.entries[0]?.bytes ?? new Uint8Array(0)
    explicitEntries.push({ offset: address, bytes })
    if (lit.id !== undefined) {
      refs.set(lit.id, { ptr: address, len: bytes.length })
    }
  }

  // Check for overlapping explicit entries
  const sortedExplicit = [...explicitEntries].sort((a, b) => a.offset - b.offset)
  for (let i = 0; i < sortedExplicit.length - 1; i++) {
    const current = sortedExplicit[i]
    const next = sortedExplicit[i + 1]
    const currentEnd = current.offset + current.bytes.length
    if (currentEnd > next.offset) {
      errors.push(
        `data at offset ${next.offset} overlaps entry at ${current.offset} (ends at ${currentEnd})`,
      )
    }
  }

  // Set auto data to start after explicit entries, and after the null page
  let maxExplicitEnd = NULL_PAGE
  for (const e of explicitEntries) {
    const end = e.offset + e.bytes.length
    if (end > maxExplicitEnd) maxExplicitEnd = end
  }
  builder.setAutoDataStart(maxExplicitEnd)

  // Reset part ID counter for this layout
  partIdCounter = 0

  // Collect all parts from all auto literals (including nested children)
  const allParts: SerializablePart[] = []
  const topLevelPartIds = new Map<number | string, number>() // literalId -> partId

  for (const lit of auto) {
    const expr = literalValueToExpr(lit.value)
    const partId = collectParts(expr, lit.type, 0, null, lit.id, allParts)
    if (lit.id !== undefined) {
      topLevelPartIds.set(lit.id, partId)
    }
  }

  // Sort and serialize all parts globally
  const partRefs = serializeSortedParts(allParts, builder)

  // Map top-level part refs back to literal IDs
  for (const [litId, partId] of topLevelPartIds) {
    const ref = partRefs.get(partId)
    if (ref) {
      refs.set(litId, ref)
    }
  }

  // Combine explicit and auto entries
  const section = builder.result()
  const explicitDataEntries: DataEntry[] = explicitEntries.map((e) => dataEntry(headOf(bytesOf(e.bytes)), e.bytes.length, e.offset, true))
  const allEntries = [...explicitDataEntries, ...section.entries].sort(
    (a, b) => a.offset - b.offset,
  )

  // Calculate total size (max of explicit end and auto end)
  const totalSize = Math.max(maxExplicitEnd, section.totalSize)

  return {
    refs,
    entries: allEntries,
    totalSize,
    errors: [...errors, ...section.errors],
  }
}

// === Data Section Building from Checker Literals ===

import type { AddressValue, PendingLiteral, StoredValue } from './checker'
import { isAddress, oneElement, settled, typeKey } from './checker'

// Result of building the data section
export interface DataSectionResult {
  dataBuilder: DataSectionBuilder
  literalRefs: Map<number, DataRef>  // AST offset → DataRef
}

// The literals of one module, with the types its checker gave them. A
// literal is known by where it is in its module's source (in an instance of a
// generic, a private offset of that module), so the same id in two modules is
// two literals.
export interface LiteralSource {
  literals: PendingLiteral[]
  types: Map<string, ResolvedType>
}

interface DataSectionOptions {
  tolerant?: boolean
  // Of those laid out for their sizes, every literal, not only those placed
  every?: boolean
  calls?: ReadonlyMap<AST.CallExpr, AST.Expr>
  constants?: ReadonlyMap<AST.Expr, StoredValue>
  fieldOrder?: ReadonlyMap<AST.TupleExpr, number[]>
  // Whether a literal, by its source and its id, is laid out after all the
  // others: in a test build, what only the tests use (see literalFates)
  late?: (source: number, id: number) => boolean
  variants?: ReadonlyMap<AST.Expr, number>
  payloads?: ReadonlyMap<AST.CallExpr, AST.TupleExpr>
  cells?: ReadonlyMap<AST.Expr, unknown>
  writable?: ReadonlySet<AST.Expr>
}

/**
 * Build the data section from pending literals collected during type checking.
 * Serialization types are looked up from the types map at typeKey(id, 'DataTarget').
 */
export function buildDataSection(
  literals: PendingLiteral[],
  types: Map<string, ResolvedType>,
  options: DataSectionOptions = {},
): DataSectionResult {
  const { dataBuilder, literalRefs } = buildProgramDataSection([{ literals, types }], options)
  return { dataBuilder, literalRefs: literalRefs[0] }
}

/**
 * One data section for the literals of several modules. Each module gets its
 * own map from its literal ids to their places in the section, in the order
 * of `sources`: ids are only unique within a module.
 */
export function buildProgramDataSection(
  sources: LiteralSource[],
  options: DataSectionOptions = {},
): { dataBuilder: DataSectionBuilder; literalRefs: Map<number, DataRef>[] } {
  return layOutLiterals(sources, options, placedSizes(sources, options))
}

// The same for a program's memory: more than one can hold is an error, at the
// first literal that ends past it.
export function buildMemoryData(sources: LiteralSource[], options: DataSectionOptions): ReturnType<typeof buildProgramDataSection> {
  const { dataBuilder, literalRefs, over } = layOutLiterals(sources, options, placedSizes(sources, options))
  if (over) throw Object.assign(memoryOver(dataBuilder.end), { source: over.source, id: over.id })
  return { dataBuilder, literalRefs }
}

// How many bytes each entry that `data name @ address` places is laid out as,
// by its id, for each source: from laying it out, so what it reserves, and
// what the checker says overlaps it, is what it takes. One that has no layout
// (it has an error) is left out.
export function placedSizes(sources: LiteralSource[], options: DataSectionOptions = {}): Map<number, number>[] {
  if (!sources.some((source) => source.literals.some((lit) => lit.at !== undefined))) return sources.map(() => new Map())
  return layOutLiterals(sources, { ...options, tolerant: true }, null).sizes
}

// What is wrong with the size of each literal of a module that alone is more
// than a program's data can be, by its id
export function oversized(source: LiteralSource, options: DataSectionOptions): Map<number, string> {
  return layOutLiterals([source], { ...options, tolerant: true, every: true }, null).refused[0]
}

// Lays out every literal, or, with no `placed` sizes yet, only those placed,
// for their sizes.
function layOutLiterals(sources: LiteralSource[], options: DataSectionOptions, placed: Map<number, number>[] | null): { dataBuilder: DataSectionBuilder; literalRefs: Map<number, DataRef>[]; sizes: Map<number, number>[]; refused: Map<number, string>[]; over?: { source: number; id: number } } {
  const dataBuilder = new DataSectionBuilder()
  dataBuilder.sizing = placed === null
  const sizes = sources.map(() => new Map<number, number>())
  const refused = sources.map(() => new Map<number, string>())
  dataBuilder.built = options.calls
  dataBuilder.constants = options.constants
  dataBuilder.fieldOrder = options.fieldOrder
  dataBuilder.variants = options.variants
  dataBuilder.payloads = options.payloads
  dataBuilder.cells = options.cells
  dataBuilder.writable = options.writable
  // Data the compiler places starts above 0 (reference 9.0), so a pointer to
  // it is never 0, the none of a ?*T: the first 8 bytes are left, keeping
  // 8-byte alignment.
  dataBuilder.setAutoDataStart(NULL_PAGE)
  const literalRefs = sources.map(() => new Map<number, DataRef>())

  // Resolve serialization types from each module's types map
  const withTypes = sources.flatMap((source, i) => source.literals.map(lit => ({
    ...lit,
    source: i,
    type: source.types.get(typeKey(lit.id, 'DataTarget')) as ArrayRT,
  }))).filter(lit => lit.type)
  type Pending = (typeof withTypes)[number]

  // Each module's literals by id, for the data a literal names, which is
  // laid out before it when it isn't yet. Data can only name data declared
  // before it, so this never comes back to a literal being laid out.
  const byId = sources.map(() => new Map<number, Pending>())
  for (const lit of withTypes) if (!byId[lit.source].has(lit.id)) byId[lit.source].set(lit.id, lit)
  const done = new Set<Pending>()
  // The first literal that ends past what a memory holds
  let over: Pending | undefined
  const layOut = (lit: Pending): void => {
    if (done.has(lit)) return
    done.add(lit)
    const refs = literalRefs[lit.source]
    const outer = dataBuilder.dataRef
    dataBuilder.dataRef = (id) => {
      const target = byId[lit.source].get(id)
      if (target && !done.has(target)) layOut(target)
      return refs.get(id) ?? null
    }
    try {
      // A cell's one value is laid out as an array's one element is
      const expr = lit.cell ? oneElement(lit.expr) : lit.expr
      dataBuilder.placedSize = null
      refs.set(lit.id, serializeLiteral(expr, lit.type, dataBuilder, refs, isMutExpr(lit.expr, dataBuilder), lit.at))
      if (lit.at !== undefined && dataBuilder.placedSize !== null) sizes[lit.source].set(lit.id, dataBuilder.placedSize)
      if (dataBuilder.end > MAX_DATA_MEMORY) over ??= lit
    } catch (e) {
      // The innermost literal laid out is the one that goes over
      if (e instanceof DataLimitError && e.source < 0) {
        e.source = lit.source
        e.id = lit.id
        if (placed === null) refused[lit.source].set(lit.id, e.message)
      }
      // Laying a literal out takes for granted that it passed the checker. In
      // a module that didn't (the editor asks for metadata as it is typed), a
      // literal with an element of the wrong type has no layout: it is left
      // without an address, and the others keep theirs.
      if (!options.tolerant) throw e
    } finally {
      dataBuilder.dataRef = outer
    }
  }

  // What `data name @ address` places is kept clear of everything else
  if (placed === null) {
    for (const lit of withTypes) {
      if (lit.at === undefined && !options.every) continue
      dataBuilder.taken = { memory: 0, bytes: 0, segments: 0, text: 0 }
      layOut(lit)
    }
    return { dataBuilder, literalRefs, sizes, refused }
  }
  for (const lit of withTypes) if (lit.at !== undefined) dataBuilder.reserve(lit.at, placed[lit.source].get(lit.id) ?? 0)

  // Sort by priority for better deduplication
  // Priority: more specifiers > fixed-size > slices
  const sorted = [...withTypes].sort((a, b) =>
    literalSortScore(b.type) - literalSortScore(a.type)
  )

  // Serialize each literal, those laid out late after all the others
  const late = options.late
  for (const lit of sorted) if (!late?.(lit.source, lit.id)) layOut(lit)
  for (const lit of sorted) layOut(lit)

  return { dataBuilder, literalRefs, sizes, refused, over }
}

// Sorting score for literals - higher = process first
// Priority: specifiers (terminators/prefixes) > fixed-size > slices
function literalSortScore(type: ArrayRT): number {
  const maxSpecs = maxSpecifiersInBracket(type)
  if (maxSpecs > 0) {
    return 1000 + maxSpecs // Has specifiers - highest priority
  }
  if (hasFixedSize(type)) {
    return 100 // Fixed-size arrays
  }
  return 0 // Slices (fat-pointers)
}

// Max specifiers in any single bracket level
// Merged brackets like *[![!u8]] have 2, separate *[!*[!u8]] has max 1
function maxSpecifiersInBracket(type: ArrayRT): number {
  const thisLevel = type.sizes?.filter(s => s === '!').length ?? 0
  if (type.element.kind === 'array') {
    return Math.max(thisLevel, maxSpecifiersInBracket(type.element))
  }
  return thisLevel
}

// Check if any level has a fixed size
function hasFixedSize(type: ArrayRT): boolean {
  if (type.sizes?.some(s => typeof s === 'number')) return true
  if (type.element.kind === 'array') {
    return hasFixedSize(type.element)
  }
  return false
}
