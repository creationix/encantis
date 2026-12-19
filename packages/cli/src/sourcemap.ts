// The source map of a module `encantis wasm --source-map` writes: for each
// byte offset of an instruction, the place in the .ents source it comes from.
//
// The module itself is the one a build without a map writes, byte for byte.
// Its instructions are found in it (instructions.ts) and lined up, in order,
// with those of the program's WAT, whose places come from a second run of
// codegen (marks.ts). wabt writes exactly the WAT's instructions, so that is
// all an unoptimized module needs. For an optimized one, binaryen is given
// the module a second time, as text with a place on each instruction, and
// runs the same passes over it; what it writes has the same instructions as
// the module of the build, which is checked, and tells each one's place.

import { basename, dirname, isAbsolute, relative, resolve, sep } from 'node:path'
import type { TypeCheckResult } from '@encantis/compiler/checker'
import { programToWat, SPLICE } from '@encantis/compiler/codegen'
import type { LoadedModule } from '@encantis/compiler/loader'
import { Marks, type Place, Places, type WatInstruction, watFunctions } from '@encantis/compiler/marks'
import wabt from 'wabt'
import { ELSE, END, type FunctionCode, functionsOf } from './instructions'
import { type Plan, traceWasm, WABT_FEATURES } from './wasm'

// Why a module has no map, in a sentence for the command line.
export class SourceMapError extends Error {}

// A program as it was compiled, and what was made of it
export interface Build {
  modules: Map<string, LoadedModule>
  checked: Map<string, TypeCheckResult>
  entry: string
  checkHost?: boolean
  wat: string
  unoptimized: Uint8Array // What wabt made of the WAT
  wasm: Uint8Array // What is written
  plan: Plan | null // What made `wasm` of `unoptimized`, null where it is the same
}

export interface Mapped {
  wasm: Uint8Array // The build's, with the names of its functions and the map's address after it
  map: string
  added: number // The bytes of those two
  // The functions mapped in part only: those whose code the marks changed, so
  // that the two runs of codegen agree on a part of it
  partial: string[]
}

// The module of a build with a source map for the file `output`, whose map
// is the file beside it named `output` and `.map`; or a SourceMapError.
export async function withSourceMap(build: Build, output: string): Promise<Mapped> {
  try {
    return await mapped(build, output)
  } catch (e) {
    throw e instanceof SourceMapError ? e : new SourceMapError(e instanceof Error ? e.message : String(e), { cause: e })
  }
}

async function mapped(build: Build, output: string): Promise<Mapped> {
  const { functions, imports, partial } = programFunctions(build)
  const flat = await flatText(build.unoptimized, functions)
  const made = build.plan ? await optimizedCode(build, functions, imports.length, flat) : { order: functions, places: functions.map((f) => f.places) }
  const segments = functionsOf(build.wasm).flatMap((f, n): Segment[] => {
    const { declared } = made.order[n]
    return [[f.start, declared], ...named(f).map((i, k): Segment => [i.at, made.places[n][k]])]
  })
  const map = JSON.stringify(sourceMap(segments, build.modules, output))
  const names = [...imports, ...made.order.map((f) => f.name)]
  const extra = [...section('name', nameMap(names)), ...section('sourceMappingURL', text(encodeURIComponent(`${basename(output)}.map`)))]
  const wasm = new Uint8Array(build.wasm.length + extra.length)
  wasm.set(build.wasm)
  wasm.set(extra, build.wasm.length)
  return { wasm, map, added: extra.length, partial }
}

// === The program's WAT ===

interface ProgramFunction {
  name: string
  declared: Place | null
  texts: string[] // Its instructions
  places: (Place | null)[] // And the place of each
}

export function programFunctions({ modules, checked, entry, checkHost, wat }: Build): { functions: ProgramFunction[]; imports: string[]; partial: string[] } {
  const marks = new Marks()
  const marked = new Map(watFunctions(programToWat(modules, checked, entry, { checkHost, marks }), SPLICE).map((f) => [f.name, f]))
  const places = new Places(marks.list, new Map([...modules].map(([path, { source }]) => [path, source])))
  const partial: string[] = []
  const functions = watFunctions(wat, SPLICE).map(({ name, instructions }) => {
    const twin = marked.get(name)
    const of = twin?.instructions ?? []
    if (!sameText(instructions, of)) partial.push(name)
    const declared = twin && twin.mark !== null ? places.place(twin.mark) : null
    return { name, declared, texts: instructions.map((i) => i.text), places: places.of(withMarksOf(instructions, of)) }
  })
  const imports = [...wat.matchAll(/^\s*\(import "(?:[^"\\]|\\.)*" "(?:[^"\\]|\\.)*" \(func \$([^\s()]+)/gm)].map((m) => m[1])
  return { functions, imports, partial }
}

const sameText = (a: readonly WatInstruction[], b: readonly WatInstruction[]) => a.length === b.length && a.every((x, i) => x.text === b[i].text)

// The instructions with the marks of the marked ones: one for one where the
// two are the same, as they are unless a mark got in codegen's way; where
// they are not, those before and after what differs, which has no place.
function withMarksOf(instructions: WatInstruction[], marked: WatInstruction[]): WatInstruction[] {
  let before = 0
  while (before < instructions.length && instructions[before].text === marked[before]?.text) before++
  let after = 0
  const most = Math.min(instructions.length, marked.length) - before
  while (after < most && instructions.at(-1 - after)?.text === marked.at(-1 - after)?.text) after++
  return instructions.map(({ text }, i) => {
    const from = i < before ? i : i >= instructions.length - after ? marked.length - (instructions.length - i) : -1
    return { text, marks: from < 0 ? [] : marked[from].marks }
  })
}

// The instructions of a module's functions that a text names too: all but
// `else` and `end`
const named = (f: FunctionCode) => f.instructions.filter((i) => i.opcode !== ELSE && i.opcode !== END)

// The unoptimized module as wabt's flat text, an instruction a line, with
// the place `i:<n>:0` on the n-th of the program, counted from 1. Each is
// checked to be the WAT's, in its order.
async function flatText(wasm: Uint8Array, functions: ProgramFunction[]): Promise<string> {
  const module = (await wabt()).readWasm(wasm, { readDebugNames: false, ...WABT_FEATURES })
  let flat: string
  try {
    flat = module.toText({ foldExprs: false, inlineExport: false })
  } finally {
    module.destroy()
  }
  const texts = functions.flatMap((f) => f.texts)
  let n = 0
  const lines = flat.split('\n').map((line) => {
    const name = /^ {4,}([a-z][\w.]*)/.exec(line)?.[1]
    if (!name || name === 'else' || name === 'end') return line
    const wanted = texts[n++]?.split(' ', 1)[0]
    if (name !== wanted) throw new SourceMapError(`instruction ${n} of the module is ${name}, and of its WAT ${wanted ?? 'none'}`)
    return `;;@ i:${n}:0\n${line}`
  })
  if (n !== texts.length) throw new SourceMapError(`the module has ${n} instructions and its WAT ${texts.length}`)
  return lines.join('\n')
}

// === The optimized module ===

// The functions of the optimized module, in its order, and the place of each
// instruction, from a module traced through the same plan.
async function optimizedCode(build: Build, functions: ProgramFunction[], imports: number, flat: string): Promise<{ order: ProgramFunction[]; places: (Place | null)[][] }> {
  const traced = await traceWasm(flat, build.plan as Plan)
  const code = functionsOf(traced.wasm)
  if (!sameCode(build.wasm, functionsOf(build.wasm), traced.wasm, code)) throw new SourceMapError('binaryen made other code of the module with places than of the one without')
  const places = functions.flatMap((f) => f.places)
  const segments = decodeMappings((JSON.parse(traced.map) as { mappings: string }).mappings)
  let next = 0
  return {
    order: traced.functions.map((name) => {
      // binaryen names a function without a name by its index, and one it
      // makes of several alike (byn$mgfn-shared$5) by the first of them
      const of = functions[Number(/\d+$/.exec(name)?.[0] ?? -1) - imports]
      return /^\d+$/.test(name) ? of : { ...(of ?? { declared: null, texts: [], places: [] }), name: of ? `${of.name}%shared` : name }
    }),
    places: code.map((f) => named(f).map((i) => {
      while (next < segments.length && segments[next].column <= i.at) next++
      const from = segments[next - 1]?.source
      return from ? places[from.line] ?? null : null
    })),
  }
}

// The instructions whose immediates are the number of a type, where they are
// no value type: block, loop, if and call_indirect
const TYPED = new Set([0x02, 0x03, 0x04, 0x11])

// Whether two modules' functions are the same code, instruction by
// instruction. Only the numbers of types may differ, which binaryen gives in
// another order to a module it reads as text.
function sameCode(a: Uint8Array, inA: FunctionCode[], b: Uint8Array, inB: FunctionCode[]): boolean {
  const sameBytes = (from: number, to: number, fromB: number, toB: number) => Buffer.compare(a.subarray(from, to), b.subarray(fromB, toB)) === 0
  const same = (p: FunctionCode['instructions'][number], q: typeof p) =>
    p.opcode === q.opcode && (TYPED.has(p.opcode) || sameBytes(p.at, p.end, q.at, q.end))
  return inA.length === inB.length && inA.every((f, n) => {
    const other = inB[n].instructions
    // (what is before the first instruction is the locals)
    const locals = sameBytes(f.start, f.instructions[0].at, inB[n].start, other[0].at)
    return locals && f.instructions.length === other.length && f.instructions.every((i, k) => same(i, other[k]))
  })
}

// === The map ===

// The byte offset a place starts at, and the place from there on, null for none
type Segment = [offset: number, place: Place | null]

function sourceMap(segments: Segment[], modules: Map<string, LoadedModule>, output: string) {
  const paths: string[] = []
  let mappings = ''
  let last: Place | null = null
  const was = { offset: 0, source: 0, line: 0, column: 0 }
  for (const [offset, place] of segments) {
    if (place === last || (place && last && place.path === last.path && place.line === last.line && place.column === last.column)) continue
    last = place
    mappings += `${mappings ? ',' : ''}${vlq(offset - was.offset)}`
    was.offset = offset
    if (!place) continue
    let source = paths.indexOf(place.path)
    if (source < 0) source = paths.push(place.path) - 1
    mappings += vlq(source - was.source) + vlq(place.line - was.line) + vlq(place.column - was.column)
    Object.assign(was, { source, line: place.line, column: place.column })
  }
  return {
    version: 3,
    file: encodeURIComponent(basename(output)),
    sources: sourceNames(paths, output),
    sourcesContent: paths.map((path) => modules.get(path)?.source ?? null),
    names: [],
    mappings,
  }
}

// What the map calls the sources: URLs from the map's folder. Where that
// folder has nothing in common with a source's but the root of the disk (or
// not even that, on two drives), the way there would spell out the build
// machine's folders, and the sources are named from a folder of their own.
export function sourceNames(paths: string[], output: string, path = { dirname, isAbsolute, relative, resolve, sep }): string[] {
  const url = (name: string) => name.split(path.sep).map((part) => encodeURIComponent(part)).join('/')
  const root = (p: string) => path.dirname(p) === p
  const shared = (dirs: string[]) => dirs.reduce((a, b) => {
    let dir = a
    while (!root(dir) && (path.relative(dir, b).split(path.sep)[0] === '..' || path.isAbsolute(path.relative(dir, b)))) dir = path.dirname(dir)
    return dir
  })
  const folder = path.dirname(path.resolve(output))
  const dirs = paths.map((p) => path.dirname(path.resolve(p)))
  const apart = dirs.length > 0 && root(shared([folder, ...dirs]))
  const from = apart ? shared(dirs) : folder
  return paths.map((p) => url(apart && root(from) ? path.relative(path.dirname(p), p) : path.relative(from, path.resolve(p))))
}

const DIGITS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'

function vlq(value: number): string {
  let rest = value < 0 ? -value * 2 + 1 : value * 2
  let out = ''
  do {
    const digit = rest % 32
    rest = Math.floor(rest / 32)
    out += DIGITS[rest > 0 ? digit + 32 : digit]
  } while (rest > 0)
  return out
}

// The segments of a map's first line, the only one a wasm module's has, all
// counted from 0
export interface Mapping {
  column: number
  source: { index: number; line: number; column: number } | null
}

export function decodeMappings(mappings: string): Mapping[] {
  const was = { column: 0, index: 0, at: 0, in: 0 }
  return mappings.split(',').filter(Boolean).map((segment) => {
    const numbers: number[] = []
    let value = 0
    let scale = 1
    for (const c of segment) {
      const digit = DIGITS.indexOf(c)
      value += (digit % 32) * scale
      scale *= 32
      if (digit >= 32) continue
      numbers.push(value % 2 ? -(value - 1) / 2 : value / 2)
      value = 0
      scale = 1
    }
    was.column += numbers[0]
    if (numbers.length < 4) return { column: was.column, source: null }
    was.index += numbers[1]
    was.at += numbers[2]
    was.in += numbers[3]
    return { column: was.column, source: { index: was.index, line: was.at, column: was.in } }
  })
}

// === The sections a map adds ===

function leb(value: number): number[] {
  return value < 128 ? [value] : [(value % 128) + 128, ...leb(Math.floor(value / 128))]
}

function text(value: string): number[] {
  const bytes = new TextEncoder().encode(value)
  return [...leb(bytes.length), ...bytes]
}

function section(name: string, content: number[]): number[] {
  const body = [...text(name), ...content]
  return [0, ...leb(body.length), ...body]
}

// The part of a name section that names the functions, imports first, which
// a stack trace and DevTools show
function nameMap(names: string[]): number[] {
  const body = [...leb(names.length), ...names.flatMap((name, i) => [...leb(i), ...text(name)])]
  return [1, ...leb(body.length), ...body]
}
