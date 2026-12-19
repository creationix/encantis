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

// Whether a byte is itself in WAT, or \ and two digits of hex (escapeWatString)
const PLAIN = Array.from({ length: 256 }, (_, byte) => byte >= 32 && byte < 127 && byte !== 0x22 && byte !== 0x5c)

// The bytes of a literal: `used` of them, up to the last one that isn't zero,
// then a run of zeros. They are a way to write them, not the bytes: a repeat
// is the bytes of its one value and a count, so it costs what its value does
// until its entry is made (headOf), once it is known to fit. The zeros are
// never written: memory starts as zeros, so `[0:u8; 16777216]` is no bytes,
// here and in a data segment.
export interface Bytes {
  used: number
  zeros: number
  // How many are themselves in WAT (PLAIN)
  plain: number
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
  let plain = 0
  for (let i = 0; i < end; i++) if (PLAIN[head[i]]) plain++
  return { used: end, zeros: bytes.length - end, plain, put: (into, at) => into.set(head, at) }
}

const nothing = (): void => {}
function zerosOf(count: number): Bytes {
  return { used: 0, zeros: count, plain: 0, put: nothing }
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

function made(bytes: Bytes): Bytes {
  if (bytes.used === 0 || bytes.used > FEW) return bytes
  const head = headOf(bytes)
  return { ...bytes, put: (into, at) => into.set(head, at) }
}

// One after another. Only the zeros after the last byte used stay a count.
function concat(parts: Bytes[]): Bytes {
  if (parts.length === 1) return parts[0]
  let used = 0
  let size = 0
  let plain = 0
  for (const part of parts) {
    if (part.used > 0) used = size + part.used
    size += sizeOf(part)
    plain += part.plain
  }
  return made({
    used,
    zeros: size - used,
    plain,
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
    plain: bytes.plain * count,
    put(into, at) {
      bytes.put(into, at)
      // Each copy doubles what is there.
      for (let done = stride; done < used; done *= 2) into.copyWithin(at + done, at, at + Math.min(done, used - done))
    },
  })
}

// Memory, its bytes up to the last that is not zero, and data segments
interface Amount {
  memory: number
  bytes: number
  segments: number
}
const amount = (memory = 0, bytes = 0, segments = 0): Amount => ({ memory, bytes, segments })

// The data a value lays out apart from itself, behind its pointers. Writable
// data is its own. Constant data is there once where other data has the same
// bytes: of it, what points at writable data is counted (`tables`), as its
// bytes are hardly ever other data's, and otherwise only the `largest` is
// sure to be there.
interface Need {
  own: Amount
  tables: Amount
  largest: Amount
}
const NOTHING: Need = { own: amount(), tables: amount(), largest: amount() }

// What `count` copies need, and the rest
function plus(a: Need, b: Need, count = 1): Need {
  if (b === NOTHING || count === 0) return a
  const sum = (a: Amount, b: Amount) => amount(a.memory + b.memory * count, a.bytes + b.bytes * count, a.segments + b.segments * count)
  return { own: sum(a.own, b.own), tables: sum(a.tables, b.tables), largest: amount(Math.max(a.largest.memory, b.largest.memory), Math.max(a.largest.bytes, b.largest.bytes)) }
}

// A value in data before any of it has an address: how large it is and what
// it needs, which its address changes nothing of, and how to lay it out. So
// sizes and limits are known before anything is written.
interface Plan {
  size: number
  // How many of its bytes are used at least: an address is not zero, and a
  // number worked out from one may be
  used: number
  // Its bytes, where no part of it depends on where data lies
  bytes?: Bytes
  // What it lays out, and what a later copy of it in a repeat does, where
  // each of its cells is a new one
  first: Need
  fresh: Need
  // Whether each copy in a repeat is laid out by itself: it has the address
  // of a cell that is written through it
  own: boolean
  // Lays out what it points at, and gives its bytes
  lay(): Bytes
}

function known(given: Uint8Array | Bytes): Plan {
  const bytes = given instanceof Uint8Array ? bytesOf(given) : given
  return { size: sizeOf(bytes), used: bytes.used, bytes, first: NOTHING, fresh: NOTHING, own: false, lay: () => bytes }
}

const blank = (size: number): Plan => known(zerosOf(size))

// A value that depends on where data lies, and lays out none itself
function placed(size: number, used: number, bytes: () => Uint8Array): Plan {
  return { size, used, first: NOTHING, fresh: NOTHING, own: false, lay: () => bytesOf(bytes()) }
}

// Values one after another
function join(parts: Plan[]): Plan {
  if (parts.length === 1) return parts[0]
  if (parts.every((part) => part.bytes)) return known(concat(parts.map((part) => part.bytes!)))
  let [size, used, first, fresh, own] = [0, 0, NOTHING, NOTHING, false]
  for (const part of parts) {
    if (part.used > 0) used = size + part.used
    size += part.size
    first = plus(first, part.first)
    fresh = plus(fresh, part.fresh)
    own ||= part.own
  }
  return { size, used, first, fresh, own, lay: () => concat(parts.map((part) => part.lay())) }
}

// `count` copies of a value. Where it has no cell of its own they are its
// bytes, but for the rows of a table (`rows`): each is laid out like a row
// written out, a later one as all after it.
function copies(value: Plan, count: number, builder: DataSectionBuilder, rows = false): Plan {
  if (count === 1) return value
  if (value.bytes) return known(repeat(value.bytes, count))
  const { size, own } = value
  if (count === 0) {
    if (own || rows) return blank(0)
    // No copy of a value with no cell of its own still lays out what it
    // points at, which other data may share
    return { ...value, size: 0, used: 0, lay: () => (value.lay(), zerosOf(0)) }
  }
  const later = own ? count - 1 : rows ? 1 : 0
  return {
    size: size * count,
    used: value.used > 0 ? size * (count - 1) + value.used : 0,
    first: plus(value.first, value.fresh, later),
    fresh: plus(value.fresh, value.fresh, later),
    own,
    lay() {
      if (!own) {
        const first = value.lay()
        return !rows || builder.freshCells ? repeat(first, count) : concat([first, repeat(builder.freshly(value.lay), count - 1)])
      }
      const all = new Uint8Array(size * count)
      value.lay().put(all, 0)
      for (let i = 1; i < count; i++) builder.freshly(value.lay).put(all, i * size)
      return bytesOf(all)
    },
  }
}

// A literal that is an entry of the data: its value, whether it shares its
// bytes with no other, the alignment of what it holds, and its length where
// that is not its bytes (a table counts its rows)
interface Entry {
  value: Plan
  alone: boolean
  align: number
  len?: number
}

// What an entry needs, with what its value does
function needOf({ value: { size, used }, alone }: Entry, inner: Need): Need {
  const all = amount(size, used, used > 0 ? 1 : 0)
  return plus(inner, alone ? { ...NOTHING, own: all } : { own: NOTHING.own, tables: inner.own.memory > 0 ? all : NOTHING.tables, largest: all })
}

function layEntry({ value, alone, align, len }: Entry, builder: DataSectionBuilder, at?: number): DataRef {
  const ref = builder.internBytes(value.lay(), alone, at, align)
  return len === undefined ? ref : { ptr: ref.ptr, len }
}

// The address of an entry, and for a slice its length. `own`: whether it is
// written through this address. `id`: the literal of the module that the
// entry is, where it is one: a later copy of a repeat lays out its own.
function addressOf(entry: Entry, own: boolean, length: ((ref: DataRef, named: boolean) => number) | null, builder: DataSectionBuilder, id?: number, laid?: (ref: DataRef) => void): Plan {
  return {
    size: length ? 8 : 4,
    used: 1,
    first: id === undefined ? needOf(entry, entry.value.first) : NOTHING,
    fresh: needOf(entry, entry.value.fresh),
    own,
    lay() {
      const named = id !== undefined && !builder.freshCells ? builder.dataRef?.(id) : null
      const ref = named ?? layEntry(entry, builder)
      laid?.(ref)
      return bytesOf(addressBytes(ref.ptr, length?.(ref, !!named)))
    },
  }
}

function addressBytes(ptr: number, len?: number): Uint8Array {
  return len === undefined ? serializeI32(ptr) : concatBytes([serializeI32(ptr), serializeI32(len)])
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

// The limit that data of so much memory, bytes in the module and segments, at
// least, is over, if any
function limitOver(memory: number, bytes: number, segments: number): DataLimitError | null {
  if (memory > MAX_DATA_MEMORY) return new DataLimitError(`the data takes at least ${memory} bytes of memory, more than the ${MAX_DATA_MEMORY} (4 GiB) a wasm memory can hold`)
  if (bytes > MAX_DATA_BYTES) return new DataLimitError(`the module would hold at least ${bytes} bytes of data, more than the ${MAX_DATA_BYTES} (1 GiB) a wasm module can be`)
  if (segments > MAX_DATA_SEGMENTS) return new DataLimitError(`the data is at least ${segments} data segments, more than the ${MAX_DATA_SEGMENTS} a wasm module can have`)
  return null
}

// The same for what data needs: over a limit only where it is sure to be
function needOver({ own, tables, largest }: Need): DataLimitError | null {
  if (limitOver(own.memory, own.bytes, own.segments)) return limitOver(own.memory + tables.memory, own.bytes + tables.bytes, own.segments + tables.segments)
  return limitOver(largest.memory, largest.bytes, 0)
}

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
// so past the number of segments a module can have, one that follows another
// (`after`: where the data before it ends, but for its alignment) is one
// entry with it
class ZeroCells {
  readonly entries: DataEntry[] = []

  push(offset: number, length: number, after: number): void {
    const last = this.entries.at(-1)
    if (last && this.entries.length >= MAX_DATA_SEGMENTS && last.offset + last.length === after) last.length = offset + length - last.offset
    else this.entries.push(dataEntry(NO_BYTES, length, offset, false))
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
  /** The literal whose cell is being read: it is its own bytes there, not
   *  the address of its cell. */
  inCell: AST.Expr | null = null
  /** Whether a literal with this id has a place of its own (see dataRef) */
  named: (id: number) => boolean = () => false
  /** What was laid out so far takes */
  taken = { bytes: 0, segments: 0, text: 0 }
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

  // Reads a literal as what is in its cell, not as its address
  asCell<T>(lit: AST.Expr | null, read: () => T): T {
    const was = this.inCell
    this.inCell = lit
    try {
      return read()
    } finally {
      this.inCell = was
    }
  }

  // Lays out a later copy of a repeated value
  freshly<T>(lay: () => T): T {
    const was = this.freshCells
    this.freshCells = true
    try {
      return lay()
    } finally {
      this.freshCells = was
    }
  }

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

  // Keeps [start, start + size) for an entry placed there. What it overlaps
  // (an error of the checker's) is the result.
  reserve(start: number, size: number): string | undefined {
    // An empty entry takes no bytes
    if (size === 0) return
    for (const r of this.reserved) {
      if (start < r.end && r.start < start + size) return `data placed at ${start} overlaps data placed at ${r.start} to ${r.end}`
    }
    this.reserved.push({ start, end: start + size })
    this.placedEnd = Math.max(this.placedEnd, start + size)
  }

  // The limit that these bytes, ending at `end`, would take the data over,
  // before they are written
  private over(bytes: Bytes, end: number): DataLimitError | null {
    const { taken } = this
    const text = taken.text + textOf(bytes)
    return limitOver(end, taken.bytes + bytes.used, taken.segments + (bytes.used > 0 ? 1 : 0)) ??
      (text > MAX_TEXT ? new DataLimitError(`the data takes at least ${text} characters in the module's text, more than the ${MAX_TEXT} a string can have`) : null)
  }

  private take(bytes: Bytes): void {
    this.taken.bytes += bytes.used
    this.taken.segments += bytes.used > 0 ? 1 : 0
    this.taken.text += textOf(bytes)
  }

  // Bytes placed at an address of their own, shared with no other data
  private placeAt(bytes: Bytes, at: number): DataRef {
    const over = this.over(bytes, at + sizeOf(bytes))
    if (over) throw over
    this.take(bytes)
    const entry = dataEntry(headOf(bytes), sizeOf(bytes), at, true)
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
    if (at !== undefined) return this.placeAt(bytes, at)
    // No bytes need no place of their own, mutable or not. An empty literal
    // is where the data starts, which is never 0 (see NULL_PAGE).
    if (size === 0) return { ptr: alignUp(Math.max(this.dataStart, NULL_PAGE), align), len: 0 }

    // Where they go if they are not found: the next free multiple of align
    const after = this.currentOffset
    let ptr = this.freeFrom(alignUp(after, align), size)
    while (ptr % align !== 0) ptr = this.freeFrom(alignUp(ptr, align), size)
    // Bytes over a limit are written only to find them in other data, which
    // is at least as long
    const over = this.over(bytes, ptr + size)
    if (over && (skipDedup || !this.immutableRegions().some((r) => r.at(-1)!.offset + r.at(-1)!.length - r[0].offset >= size))) throw over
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

    // 3. Not found (or skipDedup) - write new bytes
    if (over) throw over
    this.take(bytes)
    this.currentOffset = ptr + size
    if (this.freshCells && skipDedup && head.length === 0) {
      this.zeroCells.push(ptr, size, ptr === alignUp(after, align) ? after : -1)
      return { ptr, len: size }
    }
    const entry = dataEntry(head, size, ptr, false)
    // Mutable data is tracked apart and shared with no later lookup.
    if (skipDedup) this.mutEntries.push(entry)
    else {
      // Immutable data: cache for deduplication. Bytes laid out again
      // aligned, where the same bytes lie unaligned, are kept under a key of
      // their own: the others stay where they are, for what points at them.
      this.internedMap.set(known ? `${key}@${align}` : key, entry)
      this.regions = null
    }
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
const textOf = (bytes: Bytes): number => 3 * bytes.used - 2 * bytes.plain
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

// A value the checker worked out, as an element or field of this type, or
// null when it has no bytes there.
function constantPlan(value: StoredValue, type: ResolvedType, builder: DataSectionBuilder): Plan | null {
  const t = unwrap(type)
  if (!isAddress(value)) {
    const bytes = constantBytes(value, t)
    return bytes && known(bytes)
  }
  if (t.kind !== 'slice' && t.kind !== 'primitive' && t.kind !== 'pointer') return null
  // (data is never at 0, but what is worked out from where it is may be 0)
  return placed(byteSize(t) ?? 8, value.kind === 'data_ptr' ? 1 : 0, () => {
    const address = settled(value, (id) => placeOf({ id }, builder).ptr)
    if (t.kind !== 'slice') {
      const bytes = constantBytes(address, t)
      if (!bytes) throw new Error(`No bytes for a ${address.kind} as a ${t.kind}`)
      return bytes
    }
    const len = value.kind === 'data_ptr' ? literalLength(placeOf(value, builder), t.element) : value.len
    if (len === undefined || address.kind !== 'int') throw new Error('A slice of static storage has no known length')
    return addressBytes(Number(address.value), Number(len))
  })
}

function constantBytes(value: StoredValue, t: ResolvedType): Uint8Array | null {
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
  return layEntry(literalEntry(expr, targetType, builder, mutable, childRefs), builder, at)
}

// A literal as an entry of the data. `childRefs` is given the places of a
// table's rows as they are laid out.
function literalEntry(expr: AST.Expr, targetType: ArrayRT, builder: DataSectionBuilder, mutable: boolean, childRefs?: Map<number, DataRef>): Entry {
  const alone = mutable || isMutExpr(expr, builder) || hasRuntimePart(expr, builder)
  // A none alone is its words, as an element of a row would be
  let bare: AST.Expr = expr
  while (bare.kind === 'AnnotationExpr' || bare.kind === 'GroupExpr' || bare.kind === 'CastExpr') bare = bare.expr
  const none = bare.kind === 'LiteralExpr' && bare.value.kind === 'none'
  // Arrays of arrays are nested, laid out in place one after another (5.16);
  // an array of slices holds (ptr, len) pairs, each slice laid out apart.
  const elem = unwrap(targetType.element)
  if (none || isMergedBrackets(targetType) || elem.kind !== 'slice') {
    return { value: mergedPlan(expr, targetType, builder), alone, align: dataAlign(targetType) }
  }
  return { ...tableOf(expr, targetType, elem, builder, childRefs), alone, align: 4 }
}

// The elements of a literal one after another, for merged brackets
// Framing order: leftmost is outermost, rightmost is innermost
// e.g., [?,!]u8 means: ! applies to each element, ? applies to whole array
function mergedPlan(expr: AST.Expr, targetType: ArrayRT, builder: DataSectionBuilder): Plan {
  const framings = getFramings(targetType.sizes)
  const elementType = targetType.element

  if (expr.kind === 'LiteralExpr') return ended(known(literalToBytes(expr, elementType)), framings, getElementSize(elementType))

  // A number laid out by itself uses the same checked value as an element,
  // including a cast or a widening (`data x: *f64 = 0.1:f32`).
  if (expr.kind === 'AnnotationExpr' || expr.kind === 'CastExpr' || expr.kind === 'UnaryExpr' || expr.kind === 'BinaryExpr') return elementPlan(expr, elementType, framings, builder)

  if (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') return elementsPlan(expr, elementType, framings, builder)

  // A single tuple (data origin = (0.0, 0.0)) or constructor (data origin =
  // Point(0, 0)): its fields, as for an element
  if ((expr.kind === 'TupleExpr' || expr.kind === 'CallExpr') && unwrap(elementType).kind === 'tuple') {
    return elementPlan(expr, elementType, [], builder)
  }

  // Runtime expression — emit zero placeholder, filled at runtime
  return blank(getElementSize(elementType))
}

// The elements written in an array literal, or repeated. The leftmost framing
// is the whole array's, the others are each element's.
function elementsPlan(expr: AST.ArrayExpr | AST.RepeatExpr, type: ResolvedType, framings: ArraySize[], builder: DataSectionBuilder): Plan {
  const one = (element: AST.Expr) => elementPlan(element, type, framings.slice(1), builder)
  const all = expr.kind === 'ArrayExpr' ? join(expr.elements.map(one)) : copies(one(expr.value), getRepeatCount(expr, builder), builder)
  return ended(all, framings.slice(0, 1), getElementSize(type))
}

// A value with the zeros that end each of its framings ('!') after it
function ended(value: Plan, framings: ArraySize[], elementSize: number): Plan {
  const zeros = framings.filter(isFraming).length * elementSize
  return zeros === 0 ? value : join([value, blank(zeros)])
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

// A literal without the parentheses and annotations around it
function bare(expr: AST.Expr): AST.Expr {
  let e = ungroup(expr)
  while (e.kind === 'AnnotationExpr') e = ungroup(e.expr)
  return e
}

// The address of the cell a literal is laid out in where a pointer is wanted
// (`data ps: *[1]*mut u32 = [mut 5]`), for a slice with the literal's length
// after it, or null for anything else.
function cellPlan(expr: AST.Expr, type: ResolvedType, builder: DataSectionBuilder): Plan | null {
  const t = unwrap(type)
  const lengthOf = (lit: AST.Expr) => t.kind !== 'slice' ? null : (ref: DataRef): number =>
    lit.kind === 'ArrayExpr' || lit.kind === 'RepeatExpr' || (lit.kind === 'LiteralExpr' && lit.value.kind === 'string')
      ? laidOutElements(lit, t.element, (e) => getRepeatCount(e, builder)) as number
      : literalLength(ref, t.element)
  const there = (lit: AST.Expr): Plan => {
    const length = lengthOf(lit)
    return placed(length ? 8 : 4, 1, () => {
      const ref = placeOf({ id: lit.span.start }, builder)
      return addressBytes(ref.ptr, length?.(ref))
    })
  }
  // & of a literal is the address of its cell as well, also where a part of
  // it is only known when the program runs: that part is stored into the
  // cell, and its address is no part to store again.
  const amp = bare(expr)
  if (amp.kind === 'UnaryExpr' && amp.op === '&') {
    const lit = bare(amp.operand)
    if ((lit.kind === 'TupleExpr' || lit.kind === 'ArrayExpr' || lit.kind === 'RepeatExpr' || lit.kind === 'CallExpr') && builder.named(lit.span.start)) return there(lit)
  }
  let e = expr
  while (!builder.cells?.has(e)) {
    const inner = e.kind === 'AnnotationExpr' ? e.expr : ungroup(e)
    if (inner === e) return null
    e = inner
  }
  const lit = bare(e)
  if (lit === builder.inCell) return null
  const cell = builder.cells?.get(e) as PointerRT | undefined
  if (cell && ((lit.kind === 'LiteralExpr' && lit.value.kind !== 'string') || lit.kind === 'TupleExpr' || lit.kind === 'CallExpr')) {
    const own = (t.kind === 'pointer' || t.kind === 'slice') && !!t.mutable
    const value = builder.asCell(lit, () => elementPlan(lit, cell.pointee, [], builder))
    return addressOf({ value, alone: true, align: dataAlign(cell.pointee) }, own, lengthOf(lit), builder, builder.named(lit.span.start) ? lit.span.start : undefined)
  }
  return builder.named(lit.span.start) ? there(lit) : null
}

// How many elements a literal for a run of `element`s lays out: each element
// written is one, and a string among one-byte numbers is its bytes (["ab",
// "c"] is three, ["ab"; 3] six), as a string given whole is. `times` is the
// count of a repeat, null where it has none. The checker, the packer and the
// stores of a literal's run-time values all count with it.
export function laidOutElements(literal: AST.Expr, element: ResolvedType, times: (repeat: AST.RepeatExpr) => number | null): number | null {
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

// One field of a struct. A slice or array-pointer field given as a literal
// points at that literal, which is laid out on its own.
function fieldPlan(expr: AST.Expr, fieldType: ResolvedType, builder: DataSectionBuilder): Plan {
  const t = unwrap(fieldType)
  if (t.kind === 'pointer' && t.optional) return elementPlan(expr, fieldType, [], builder)
  const cell = cellPlan(expr, fieldType, builder)
  if (cell) return cell
  const lit = bare(expr)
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
    const id = !isString && builder.named(lit.span.start) ? lit.span.start : undefined
    // A literal given for a mutable pointer or slice is a copy of its own.
    // Its length is the elements laid out, a string among bytes spread.
    if (t.kind === 'slice') {
      const entry = literalEntry(lit, { kind: 'array', element: t.element, sizes: ['_'] }, builder, t.mutable ?? false)
      const spread = unwrap(t.element).kind === 'primitive'
      return addressOf(entry, !!t.mutable, (ref, named) => (named && !spread ? count : literalLength(ref, t.element)), builder, id)
    }
    if (t.kind === 'pointer' && pointee?.kind === 'array') {
      // A many-pointer has no count of its own: the literal's.
      const target = pointee.sizes === null ? { ...pointee, sizes: [count] } : pointee
      return addressOf(literalEntry(lit, target, builder, t.mutable ?? false), !!t.mutable, null, builder, id)
    }
  }
  return elementPlan(expr, fieldType, [], builder)
}

// A single element with inner framings
// Framings are ordered: leftmost is outermost, rightmost is innermost
function elementPlan(
  expr: AST.Expr,
  elementType: ResolvedType,
  framings: ArraySize[],
  builder: DataSectionBuilder,
): Plan {
  if (isNone(expr, elementType)) return ended(known(noneBytes(elementType)), framings, getElementSize(elementType))
  // A ?*T that is present: its address, as a plain pointer's
  const optional = unwrap(elementType)
  if (optional.kind === 'pointer' && optional.optional) {
    const plain: PointerRT = { ...optional }
    delete plain.optional
    return elementPlan(expr, plain, framings, builder)
  }
  const cell = cellPlan(expr, elementType, builder)
  if (cell) return ended(cell, framings, cell.size)
  // Use the value in its computation type before widening to storage.
  const constant = builder.constants?.get(expr)
  const value = constant && constantPlan(constant, elementType, builder)
  if (value) return ended(value, framings, getElementSize(elementType))
  if (expr.kind === 'AnnotationExpr') return elementPlan(expr.expr, elementType, framings, builder)
  // A name, or a reference to a type declared further down (also where a
  // type refers to itself), is laid out as the type it names.
  elementType = unwrap(elementType)

  // An element that is a pointer to an array, given as a literal
  // (*[2]*[3]i32 = [[1, 2, 3], [4, 5, 6]], *[2][*]u8 = ["ab", "cd"]): the
  // literal is laid out apart, and the element is its address, as a field's.
  const lit = bare(expr)
  const laidOut = (lit.kind === 'LiteralExpr' && lit.value.kind === 'string') || lit.kind === 'ArrayExpr' || lit.kind === 'RepeatExpr'
  if (elementType.kind === 'pointer' && laidOut) return ended(fieldPlan(lit, elementType, builder), framings, 4)
  // So is a slice among the elements of a row in place (*[2][2][]u8): the
  // element is its address and length.
  if (elementType.kind === 'slice' && laidOut && framings.length === 0) return fieldPlan(lit, elementType, builder)

  if (expr.kind === 'LiteralExpr') {
    // If elementType is a slice, we need to unwrap it to get the actual element type
    // for serialization. This happens when a literal is used where a slice is expected.
    const actualType = elementType.kind === 'slice' ? unwrap(elementType.element) : elementType
    return ended(known(literalToBytes(expr, actualType)), framings, getElementSize(actualType))
  }

  if (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') return elementsPlan(expr, arrayElementType(elementType), framings, builder)

  // (x) is grouping: the element itself, whatever its type is.
  const struct = elementType
  const inner = ungroup(expr)
  if (inner !== expr) return elementPlan(inner, elementType, framings, builder)

  // A slice written as its two parts, (ptr, len).
  if (struct.kind === 'slice' && isSlicePair(expr)) return slicePairPlan(expr, struct, builder)

  // A variant: its tag, its payload's fields as a struct's are laid out,
  // and zeros for the padding (reference 2.9). One only known when the
  // program runs stays zero here, and is stored when it runs.
  if (struct.kind === 'enum') {
    const layout = enumLayout(struct)
    const k = builder.variants?.get(expr)
    if (!layout || k === undefined) {
      if (!hasRuntimePart(expr, builder)) throw new Error(`No bytes for the ${expr.kind} at offset ${expr.span.start}`)
      return blank(byteSize(struct) ?? 0)
    }
    const tag = new Uint8Array(layout.tagBytes)
    for (let i = 0; i < layout.tagBytes; i++) tag[i] = (k >> (8 * i)) & 0xff
    const parts: Plan[] = [known(tag)]
    const fields = struct.variants[k].fields ?? []
    const payload = expr.kind === 'CallExpr' ? builder.payloads?.get(expr) : undefined
    let size = layout.tagBytes
    if (payload) {
      byField(payload, builder).forEach((arg, i) => {
        const f = fields[i]
        if (!f) return
        const value = arg ? argValue(arg) : null
        parts.push(value ? fieldPlan(value, f.type, builder) : blank(byteSize(f.type) ?? 0))
        size += byteSize(f.type) ?? 0
      })
    }
    parts.push(blank(layout.size - size))
    return ended(join(parts), framings, layout.size)
  }

  // A struct written out, as a tuple or a constructor: its fields one after
  // another, as they lie in memory, with zeros for the padding of an extern
  // struct. A field only known when the program runs stays zero here.
  const values = struct.kind === 'tuple' ? structFieldValues(expr, struct, builder) : null
  const layout = struct.kind === 'tuple' ? structLayout(struct) : null
  if (values && layout && struct.kind === 'tuple') {
    const parts: Plan[] = []
    let at = 0
    struct.fields.forEach((f, i) => {
      parts.push(blank(layout.offsets[i] - at))
      const value = values[i]
      parts.push(value ? fieldPlan(value, f.type, builder) : blank(byteSize(f.type) ?? 0))
      at = layout.offsets[i] + (byteSize(f.type) ?? 0)
    })
    parts.push(blank(layout.size - at))
    return join(parts)
  }

  // Runtime expressions (calls, identifiers, etc.) — emit zero placeholder
  // The actual value will be filled in at runtime via i32.store. A value that
  // is known has been written above: zeros would be a wrong one.
  if (!hasRuntimePart(expr, builder)) throw new Error(`No bytes for the ${expr.kind} at offset ${expr.span.start}`)
  return blank(byteSize(elementType) ?? 8) // default: ptr + len for slice
}

// (ptr, len) where a slice is expected is that slice, built from its parts.
function isSlicePair(expr: AST.Expr): expr is AST.TupleExpr {
  return expr.kind === 'TupleExpr' && expr.elements.length === 2
}

// The eight bytes of a slice given as (ptr, len): the address, a number or a
// literal that is laid out on its own, and the count of elements. A part only
// known when the program runs stays zero here.
function slicePairPlan(expr: AST.TupleExpr, type: SliceRT, builder: DataSectionBuilder): Plan {
  const [ptr, len] = byField(expr, builder).map((part) => (part ? argValue(part) : null))
  return join([
    ptr ? fieldPlan(ptr, manyPointer(type.element, type.mutable), builder) : blank(4),
    len ? elementPlan(len, primitive('u32'), [], builder) : blank(4),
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

// An array of slices: each element is its address and length, and what is
// written for it is laid out apart.
function tableOf(expr: AST.Expr, targetType: ArrayRT, elem: SliceRT, builder: DataSectionBuilder, childRefs?: Map<number, DataRef>): { value: Plan; len: number } {
  if (expr.kind !== 'ArrayExpr' && expr.kind !== 'RepeatExpr') {
    throw new Error(`Expected ArrayExpr for separate brackets, got ${expr.kind}`)
  }
  const rowType: ArrayRT = { kind: 'array', element: elem.element, sizes: ['_'] }
  const row = (element: AST.Expr): Plan => {
    const child = ungroup(element)
    // The name of other data, or a (ptr, len) pair
    if (isNone(child, elem) || !isSerializableExpr(child)) return elementPlan(child, elem, [], builder)
    // The elements of a slice of mutable slices are written through: each is
    // its own, shared with no other data.
    const entry = literalEntry(child, rowType, builder, elem.mutable ?? false)
    return addressOf(entry, needOf(entry, entry.value.fresh).own.memory > 0, (ref) => literalLength(ref, elem.element), builder, undefined,
      (ref) => { if (child.span.start !== 0) childRefs?.set(child.span.start, ref) })
  }
  const [rows, len] = expr.kind === 'ArrayExpr'
    ? [join(expr.elements.map(row)), expr.elements.length]
    : [copies(row(expr.value), getRepeatCount(expr, builder), builder, true), getRepeatCount(expr, builder)]
  return { value: ended(rows, getFramings(targetType.sizes).slice(-1), 8), len }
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
function noneBytes(type: ResolvedType): Uint8Array {
  return new Uint8Array(unwrap(type).kind === 'slice' ? 8 : 4)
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
    return noneBytes(elementType)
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
  const { dataBuilder, literalRefs } = layOutLiterals(sources, options)
  return { dataBuilder, literalRefs }
}

// The same for a program's memory: data over a limit is an error, at the
// first literal that goes over it.
export function buildMemoryData(sources: LiteralSource[], options: DataSectionOptions): ReturnType<typeof buildProgramDataSection> {
  const { over, ...section } = layOutLiterals(sources, options)
  if (over) throw over
  return section
}

// How many bytes each entry that `data name @ address` places is laid out as,
// by its id. One that has no layout (it has an error) is left out.
export function placedSizes(source: LiteralSource, options: DataSectionOptions = {}): Map<number, number> {
  const { planned } = planLiterals([source], { ...options, tolerant: true }, (lit) => lit.at !== undefined)
  return new Map(planned.filter(({ entry }) => !needOver(needOf(entry, entry.value.fresh))).map(({ lit, entry }) => [lit.id, entry.value.size]))
}

// What is wrong with the size of each literal of a module that alone is more
// than a program's data can be, by its id
export function oversized(source: LiteralSource, options: DataSectionOptions): Map<number, string> {
  const { planned } = planLiterals([source], { ...options, tolerant: true })
  return new Map(planned.flatMap(({ lit, entry }) => {
    const over = needOver(needOf(entry, entry.value.fresh))
    return over ? [[lit.id, over.message] as const] : []
  }))
}

interface Planned {
  lit: PendingLiteral
  source: number
  type: ArrayRT
  entry: Entry
}

// What each literal is, before any has an address. `refs` is given the places
// of the literals as they are laid out.
function planLiterals(sources: LiteralSource[], options: DataSectionOptions, wanted: (lit: PendingLiteral) => boolean = () => true): { builder: DataSectionBuilder; planned: Planned[]; refs: Map<number, DataRef>[] } {
  const builder = new DataSectionBuilder()
  builder.built = options.calls
  builder.constants = options.constants
  builder.fieldOrder = options.fieldOrder
  builder.variants = options.variants
  builder.payloads = options.payloads
  builder.cells = options.cells
  builder.writable = options.writable
  const refs = sources.map(() => new Map<number, DataRef>())
  const planned: Planned[] = []
  for (const [source, { literals, types }] of sources.entries()) {
    // The serialization types are the checker's
    const typeOf = (id: number) => types.get(typeKey(id, 'DataTarget')) as ArrayRT | undefined
    const ids = new Set(literals.map((lit) => lit.id).filter(typeOf))
    for (const lit of literals) {
      const type = typeOf(lit.id)
      if (!type || !wanted(lit)) continue
      builder.named = (id) => id !== lit.id && ids.has(id)
      try {
        // A cell's one value is laid out as an array's one element is. Where
        // that is a pointer to another cell (`data p: **u32 = 5`), the value
        // is the other cell's, which has an id of its own.
        const value = bare(lit.expr)
        const entry = builder.asCell(value.span.start === lit.id ? value : null, () =>
          literalEntry(lit.cell ? oneElement(lit.expr) : lit.expr, type, builder, isMutExpr(lit.expr, builder), refs[source]))
        planned.push({ lit, source, type, entry: lit.at === undefined ? entry : { ...entry, alone: true } })
      } catch (e) {
        // Laying a literal out takes for granted that it passed the checker.
        // In a module that didn't (the editor asks for metadata as it is
        // typed), a literal with an element of the wrong type has no layout:
        // it is left without an address, and the others keep theirs.
        if (!options.tolerant) throw e
      }
    }
  }
  return { builder, planned, refs }
}

// Lays out every literal. `over`: the data is more than a module can have,
// and is laid out only up to the literal that goes over, or not at all where
// that is known before.
function layOutLiterals(sources: LiteralSource[], options: DataSectionOptions): { dataBuilder: DataSectionBuilder; literalRefs: Map<number, DataRef>[]; over?: DataLimitError } {
  const { builder, planned, refs } = planLiterals(sources, options)
  // Data the compiler places starts above 0 (reference 9.0), so a pointer to
  // it is never 0, the none of a ?*T: the first 8 bytes are left, keeping
  // 8-byte alignment.
  builder.setAutoDataStart(NULL_PAGE)

  let all = NOTHING
  let first: Planned | undefined
  for (const one of planned) {
    all = plus(all, needOf(one.entry, one.entry.value.first))
    if (!first && needOver(all)) first = one
  }
  if (first) return { dataBuilder: builder, literalRefs: refs, over: Object.assign(needOver(all)!, { source: first.source, id: first.lit.id }) }

  // Each module's literals by id, for the data a literal names, which is
  // laid out before it when it isn't yet. Data can only name data declared
  // before it, so this never comes back to a literal being laid out.
  const byId = sources.map(() => new Map<number, Planned>())
  for (const one of planned) if (!byId[one.source].has(one.lit.id)) byId[one.source].set(one.lit.id, one)
  const done = new Set<Planned>()
  const layOut = (one: Planned): void => {
    if (done.has(one)) return
    done.add(one)
    const { lit, source, entry } = one
    const { dataRef, freshCells } = builder
    builder.freshCells = false
    builder.dataRef = (id) => {
      const target = byId[source].get(id)
      if (target && !done.has(target)) layOut(target)
      return refs[source].get(id) ?? null
    }
    try {
      refs[source].set(lit.id, layEntry(entry, builder, lit.at))
    } catch (e) {
      // The innermost literal laid out is the one that goes over
      if (e instanceof DataLimitError && e.source < 0) Object.assign(e, { source, id: lit.id })
      if (!options.tolerant || e instanceof DataLimitError) throw e
    } finally {
      builder.dataRef = dataRef
      builder.freshCells = freshCells
    }
  }

  // What `data name @ address` places is kept clear of everything else
  for (const { lit, entry } of planned) {
    if (lit.at === undefined) continue
    const overlap = builder.reserve(lit.at, entry.value.size)
    if (overlap && !options.tolerant) throw new Error(overlap)
  }

  // Sort by priority for better deduplication
  // Priority: more specifiers > fixed-size > slices
  const sorted = [...planned].sort((a, b) => literalSortScore(b.type) - literalSortScore(a.type))

  // Lay out each literal, those laid out late after all the others
  const late = options.late
  try {
    for (const one of sorted) if (!late?.(one.source, one.lit.id)) layOut(one)
    for (const one of sorted) layOut(one)
  } catch (e) {
    if (e instanceof DataLimitError) return { dataBuilder: builder, literalRefs: refs, over: e }
    throw e
  }
  return { dataBuilder: builder, literalRefs: refs }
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
