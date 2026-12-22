// What the bytes of a module are: those of each function, by its name, and of
// what is no function; and what differs between two modules. It is what
// `encantis wasm --functions`, `--compare` and `--expect` print.
//
// A function's bytes are its entry in the code section: its locals and its
// instructions, with the count of their bytes before them. They are what the
// file has. binaryen inlines a function into its callers, and makes one of
// several alike: such bytes are counted where they are, in the function that
// has them.

import { Reader, sections } from './instructions'

export interface Sized {
  name: string
  bytes: number
}

// What is no function's code: the data, the imports, the exports, the custom
// sections (the names and the map's address a source map adds), and the rest
// (the types, the globals, the table, the memory, and what the file and the
// code section start with)
const PARTS = ['functions', 'data', 'imports', 'exports', 'custom', 'rest'] as const
type Part = (typeof PARTS)[number]

interface Code {
  name: string
  code: Uint8Array
  exported: string | null // The first name it is exported by
}

export interface Measured {
  wasm: Uint8Array
  functions: Code[] // In the module's order
  named: boolean // Whether its functions have names
  parts: Record<Part, Uint8Array> // The bytes of each, one after the other
  // The bytes the code section starts with, which are of the rest, and not in
  // its bytes above: they say how long the functions are, and nothing else
  start: number
}

// A module's functions and parts. `names` are those of its functions, the
// imported ones first, as a build knows them; without them, those of the
// module's name section, which a build with a source map has. A function with
// no name is `function 12`, by its number in the module.
export function measure(wasm: Uint8Array, names: readonly (string | null)[] | null = namesIn(wasm)): Measured {
  if (wasm.length < 8 || [0, 0x61, 0x73, 0x6d, 1, 0, 0, 0].some((byte, i) => wasm[i] !== byte)) throw new Error('it does not start as a wasm module does')
  const ranges: Record<Part, [from: number, to: number][]> = { functions: [], data: [], imports: [], exports: [], custom: [], rest: [[0, 8]] }
  let imported = 0
  let start = 0
  let exported = new Map<number, string>()
  for (const s of sections(wasm)) {
    if (s.end > wasm.length) throw new Error('it ends in the middle of a section')
    if (s.id === 10) {
      const r = new Reader(wasm, s.start)
      const count = r.number()
      start += r.at - s.at
      for (let i = 0; i < count; i++) {
        const at = r.at
        const size = r.number()
        r.at += size
        if (r.at > s.end) throw new Error('it ends in the middle of a function')
        ranges.functions.push([at, r.at])
      }
      continue
    }
    if (s.id === 2) imported = importedFunctions(new Reader(wasm, s.start))
    if (s.id === 7) exported = exportedFunctions(new Reader(wasm, s.start))
    ranges[s.id === 2 ? 'imports' : s.id === 7 ? 'exports' : s.id === 11 || s.id === 12 ? 'data' : s.id === 0 ? 'custom' : 'rest'].push([s.at, s.end])
  }
  const bytes = (part: Part) => {
    const all = new Uint8Array(ranges[part].reduce((sum, [from, to]) => sum + to - from, 0))
    let at = 0
    for (const [from, to] of ranges[part]) {
      all.set(wasm.subarray(from, to), at)
      at += to - from
    }
    return all
  }
  return {
    wasm,
    functions: ranges.functions.map(([from, to], i) => ({
      name: names?.[imported + i] ?? `function ${imported + i}`,
      code: wasm.subarray(from, to),
      exported: exported.get(imported + i) ?? null,
    })),
    named: names !== null,
    parts: Object.fromEntries(PARTS.map((part) => [part, bytes(part)])) as Record<Part, Uint8Array>,
    start,
  }
}

const utf8 = new TextDecoder()

function text(r: Reader): string {
  const length = r.number()
  r.at += length
  return utf8.decode(r.bytes.subarray(r.at - length, r.at))
}

// How many of a module's imports are functions: its own are numbered after them
function importedFunctions(r: Reader): number {
  const limits = () => r.numbers(r.byte() & 1 ? 2 : 1)
  let functions = 0
  for (let count = r.number(); count > 0; count--) {
    text(r)
    text(r)
    const kind = r.byte()
    if (kind === 0) {
      functions++
      r.number()
    } else if (kind === 1) {
      r.byte()
      limits()
    } else if (kind === 2) limits()
    else if (kind === 3) r.at += 2
    else throw new Error(`it imports something of a kind this does not know (${kind})`)
  }
  return functions
}

// The name each exported function is exported by, the first where it has
// several, by the function's number
function exportedFunctions(r: Reader): Map<number, string> {
  const functions = new Map<number, string>()
  for (let count = r.number(); count > 0; count--) {
    const name = text(r)
    const kind = r.byte()
    const index = r.number()
    if (kind === 0 && !functions.has(index)) functions.set(index, name)
  }
  return functions
}

// The names of a module's functions, by their numbers, from its name section;
// null where it has none
function namesIn(wasm: Uint8Array): (string | null)[] | null {
  for (const s of sections(wasm)) {
    if (s.id !== 0 || s.end > wasm.length) continue
    const r = new Reader(wasm, s.start)
    if (text(r) !== 'name') continue
    while (r.at < s.end) {
      const id = r.byte()
      const end = r.number() + r.at
      if (id !== 1) {
        r.at = end
        continue
      }
      const names: (string | null)[] = []
      for (let count = r.number(); count > 0; count--) {
        const index = r.number()
        while (names.length < index) names.push(null)
        names[index] = text(r)
      }
      return names
    }
  }
  return null
}

// === A module's functions ===

export interface Sizes {
  functions: Sized[] // Largest first
  parts: Record<Part | 'total', number>
}

export function sizesOf(module: Measured): Sizes {
  return {
    functions: module.functions.map(({ name, code }) => ({ name, bytes: code.length })).sort(largestFirst),
    parts: { ...(Object.fromEntries(PARTS.map((part) => [part, partSize(module, part)])) as Record<Part, number>), total: module.wasm.length },
  }
}

const partSize = ({ parts, start }: Measured, part: Part) => parts[part].length + (part === 'rest' ? start : 0)

const largestFirst = (a: Sized, b: Sized) => b.bytes - a.bytes || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0)

// What a part is called in a listing
const partName = (part: Part | 'total', functions: string) => (part === 'functions' ? `functions (${functions})` : part === 'custom' ? 'custom sections' : part === 'rest' ? 'the rest' : part)

export function sizesText({ functions, parts }: Sizes): string {
  const rows = [
    ['bytes', 'function'],
    ...functions.map(({ name, bytes }) => [`${bytes}`, name]),
    [],
    ...[...PARTS, 'total' as const].map((part) => [`${parts[part]}`, partName(part, `${functions.length}`)]),
  ]
  return table(rows)
}

// Lines of numbers, each column as wide as its widest, and what they are of
// after them; an empty row is an empty line
function table(rows: string[][]): string {
  const widths = rows[0].map((_, column) => rows.reduce((most, row) => Math.max(most, column < row.length - 1 ? row[column].length : 0), 0))
  return rows.map((row) => row.map((cell, column) => (column < row.length - 1 ? cell.padStart(widths[column]) : cell)).join('  ').trimEnd()).join('\n')
}

// === Two modules ===

export interface Comparison {
  same: boolean // The two are the same bytes
  // Whether each names its functions. Where both do, the functions of one are
  // found in the other by their names; else by their bytes and their order
  named: { before: boolean; after: boolean }
  changed: { name: string; before: number; after: number }[] // Of another size, the one that grew most first
  sameSize: Sized[] // Of other bytes, as many
  removed: Sized[] // Only in the module before
  added: Sized[] // Only in the one after
  functions: { before: number; after: number } // How many each has
  // (a part of another size is not the same, also where only the size the code section states of itself grew a byte)
  parts: Record<Part | 'total', { before: number; after: number; same: boolean }>
}

export function compare(before: Measured, after: Measured): Comparison {
  const pairs = before.named && after.named ? byName(before.functions, after.functions) : byBytes(before.functions, after.functions)
  const name = (b: Code | null, a: Code | null) => ((after.named ? a : b) ?? a ?? b)?.name ?? ''
  const both = pairs.flatMap(([b, a]) => (a && b && !sameBytes(a.code, b.code) ? [{ name: name(b, a), before: b.code.length, after: a.code.length }] : []))
  const only = (side: 0 | 1) => pairs.flatMap((pair) => (pair[1 - side] ? [] : [{ name: name(pair[0], pair[1]), bytes: (pair[side] as Code).code.length }])).sort(largestFirst)
  return {
    same: sameBytes(before.wasm, after.wasm),
    named: { before: before.named, after: after.named },
    changed: both.filter((f) => f.before !== f.after).sort((x, y) => y.after - y.before - (x.after - x.before) || largestFirst({ name: x.name, bytes: x.after }, { name: y.name, bytes: y.after })),
    sameSize: both.filter((f) => f.before === f.after).map((f) => ({ name: f.name, bytes: f.after })).sort(largestFirst),
    removed: only(0),
    added: only(1),
    functions: { before: before.functions.length, after: after.functions.length },
    parts: {
      ...(Object.fromEntries(PARTS.map((p) => [p, { before: partSize(before, p), after: partSize(after, p), same: partSize(before, p) === partSize(after, p) && sameBytes(before.parts[p], after.parts[p]) }])) as Record<Part, Comparison['parts'][Part]>),
      total: { before: before.wasm.length, after: after.wasm.length, same: sameBytes(before.wasm, after.wasm) },
    },
  }
}

const sameBytes = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((byte, i) => byte === b[i])

type Pair = [before: Code | null, after: Code | null]

// The functions of two modules that have a name in both: where a module has
// several of a name, they are taken in order
function byName(before: Code[], after: Code[]): Pair[] {
  const named = new Map<string, Code[]>()
  for (const f of before) named.set(f.name, [...(named.get(f.name) ?? []), f])
  const pairs = after.map((f): Pair => [named.get(f.name)?.shift() ?? null, f])
  return [...pairs, ...[...named.values()].flat().map((f): Pair => [f, null])]
}

// Where a module names no function, its functions are found as `diff` finds
// lines. A function exported by the same name in both is the same function;
// of these, the most that are in the same order in both are kept, and the
// functions between two of them are looked at the same way. Where none is
// exported so, those that are the same bytes in both, and are there once in
// each, are found so; and where none is, those that are as long in both: a
// function that another one moved has other numbers in its calls, and is as
// long as it was. What is left between two functions found is taken in order
// where the two modules have as many there, and is only in one of the two
// where they do not.
function byBytes(before: Code[], after: Code[]): Pair[] {
  const bytes = ({ code }: Code) => Buffer.from(code.buffer, code.byteOffset, code.length).toString('latin1')
  return alike(before, after, [({ exported }) => exported, bytes, ({ code }) => code.length])
}

function alike(before: Code[], after: Code[], by: ((f: Code) => string | number | null)[]): Pair[] {
  const [what, ...then] = by
  if (!what) return before.length === after.length ? before.map((f, i) => [f, after[i]]) : [...before.map((f): Pair => [f, null]), ...after.map((f): Pair => [null, f])]
  const once = (functions: Code[]) => {
    const found = new Map<string | number, number>()
    functions.forEach((f, i) => {
      const key = what(f)
      if (key !== null) found.set(key, found.has(key) ? -1 : i)
    })
    return found
  }
  const inBefore = once(before)
  const same = [...once(after)].flatMap(([key, a]): [number, number][] => {
    const b = inBefore.get(key) ?? -1
    return a < 0 || b < 0 ? [] : [[b, a]]
  })
  const found = inOrder(same)
  if (found.length === 0) return alike(before, after, then)
  const pairs: Pair[] = []
  let [b, a] = [0, 0]
  for (const [nextB, nextA] of [...found, [before.length, after.length]]) {
    for (const pair of alike(before.slice(b, nextB), after.slice(a, nextA), by)) pairs.push(pair)
    if (nextB < before.length) pairs.push([before[nextB], after[nextA]])
    ;[b, a] = [nextB + 1, nextA + 1]
  }
  return pairs
}

// The longest run of pairs, given in the order of their second numbers, whose
// first numbers go up too
function inOrder(pairs: [number, number][]): [number, number][] {
  const ends: number[] = [] // For each length of a run, the pair the best one ends with
  const previous: number[] = []
  pairs.forEach(([first], i) => {
    let [low, high] = [0, ends.length]
    while (low < high) {
      const middle = (low + high) >> 1
      if (pairs[ends[middle]][0] < first) low = middle + 1
      else high = middle
    }
    previous[i] = low > 0 ? ends[low - 1] : -1
    ends[low] = i
  })
  const run: [number, number][] = []
  for (let i = ends.at(-1) ?? -1; i >= 0; i = previous[i]) run.push(pairs[i])
  return run.reverse()
}

// The listing of a comparison of this build with the file `other`: the
// functions that are no longer the size they were, those only in one of the
// two, those of other bytes and the same size, and the parts
export function comparisonText(c: Comparison, other: string): string {
  if (c.same) return `The same bytes as ${other}: ${c.parts.total.after}`
  const signed = (n: number) => (n > 0 ? `+${n}` : `${n}`)
  const functions = c.functions.before === c.functions.after ? `${c.functions.after}` : `${c.functions.after}, were ${c.functions.before}`
  const rows = [
    ['before', 'after', 'change', 'function'],
    ...c.changed.map((f) => [`${f.before}`, `${f.after}`, signed(f.after - f.before), f.name]),
    ...c.added.map((f) => ['', `${f.bytes}`, signed(f.bytes), `${f.name} (only in this build)`]),
    ...c.removed.map((f) => [`${f.bytes}`, '', signed(-f.bytes), `${f.name} (only in ${other})`]),
    [],
    ...[...PARTS, 'total' as const].map((part) => {
      const { before, after, same } = c.parts[part]
      return [`${before}`, `${after}`, signed(after - before), `${partName(part, functions)}${!same && before === after && part !== 'total' ? ' (other bytes)' : ''}`]
    }),
  ]
  const notes = [
    ...(c.sameSize.length > 0 ? [`Of other bytes and the same size (${c.sameSize.length}): ${c.sameSize.map((f) => f.name).join(', ')}`] : []),
    ...(c.named.before && c.named.after ? [] : [`${c.named.before ? 'This build' : other} names no functions: the functions of the two are matched by their exports, their bytes and their order`]),
  ]
  return [table(rows), ...notes].join('\n')
}
