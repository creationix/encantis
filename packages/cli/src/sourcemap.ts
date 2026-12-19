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
// the module of the build, and tells each one's place. Both are checked, and
// a function where they don't hold is left out of the map.

import { basename, dirname, isAbsolute, relative, resolve, sep } from 'node:path'
import type { TypeCheckResult } from '@encantis/compiler/checker'
import { programToWat, SPLICE } from '@encantis/compiler/codegen'
import type { LoadedModule } from '@encantis/compiler/loader'
import { Marks, type Place, Places, type WatInstruction, watFunctions } from '@encantis/compiler/marks'
import wabt from 'wabt'
import { ELSE, END, type FunctionCode, functionsOf } from './instructions'
import { type Plan, traceWasm, WABT_FEATURES } from './wasm'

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
  // The functions mapped in part or not at all, as not all of their code was
  // found again: there is none unless something is wrong here
  partial: string[]
}

// The module of a build with a source map for the file `output`, whose map
// is the file beside it named `output` and `.map`. What can't be matched is
// left out of the map; it throws where there is nothing to match at all.
export async function withSourceMap(build: Build, output: string): Promise<Mapped> {
  const program = programFunctions(build)
  const { flat, functions } = await flatText(build.unoptimized, program.functions)
  const made = build.plan ? await optimizedCode(build, { ...program, functions }, flat) : { imports: program.imports, functions }
  const code = functionsOf(build.wasm)
  if (code.length !== made.functions.length) throw new Error(`the module has ${code.length} functions, and ${made.functions.length} were found`)
  const partial = new Set([...program.partial, ...functions.filter((f) => !f.places).map((f) => f.name)])
  const segments = code.flatMap((f, n): Segment[] => {
    const { name, declared, places } = made.functions[n]
    const instructions = named(f)
    if (places?.length === instructions.length) return [[f.start, declared], ...instructions.map((i, k): Segment => [i.at, places[k]])]
    partial.add(name ?? `function ${n}`)
    return [[f.start, null]]
  })
  const map = JSON.stringify(sourceMap(segments, build.modules, output))
  const names = [...made.imports, ...made.functions.map((f) => f.name)]
  const extra = [...section('name', nameMap(names)), ...section('sourceMappingURL', text(encodeURIComponent(`${basename(output)}.map`)))]
  const wasm = new Uint8Array(build.wasm.length + extra.length)
  wasm.set(build.wasm)
  wasm.set(extra, build.wasm.length)
  return { wasm, map, partial: [...partial] }
}

// === The program's WAT ===

interface MappedFunction {
  name: string | null // null for one that isn't known
  declared: Place | null
  places: (Place | null)[] | null // Of each instruction; null where they can't be told
}

interface ProgramFunction extends MappedFunction {
  name: string
  texts: string[] // Its instructions
  places: (Place | null)[]
}

interface FlatFunction extends MappedFunction {
  name: string
  count: number // Of its instructions in the module
}

interface Program<F> {
  imports: (string | null)[] // The names of its imported functions
  functions: F[]
}

function programFunctions({ modules, checked, entry, checkHost, wat }: Build): Program<ProgramFunction> & { partial: string[] } {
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
// the place `i:<n>:0` on the n-th of the module, counted from 1; and its
// functions, with no places where one's instructions aren't the WAT's.
async function flatText(wasm: Uint8Array, functions: ProgramFunction[]): Promise<{ flat: string; functions: FlatFunction[] }> {
  const module = (await wabt()).readWasm(wasm, { readDebugNames: false, ...WABT_FEATURES })
  let text: string
  try {
    text = module.toText({ foldExprs: false, inlineExport: false })
  } finally {
    module.destroy()
  }
  const found: string[][] = []
  let n = 0
  const lines = text.split('\n').map((line) => {
    if (line.startsWith('  (func ')) found.push([])
    const name = /^ {4,}([a-z][\w.]*)/.exec(line)?.[1]
    if (!name || name === 'else' || name === 'end') return line
    found.at(-1)?.push(name)
    return `;;@ i:${++n}:0\n${line}`
  })
  if (found.length !== functions.length) throw new Error(`the module has ${found.length} functions and its WAT ${functions.length}`)
  return {
    flat: lines.join('\n'),
    functions: functions.map(({ name, declared, texts, places }, f) => {
      const same = texts.length === found[f].length && texts.every((t, i) => t.split(' ', 1)[0] === found[f][i])
      return { name, declared, places: same ? places : null, count: found[f].length }
    }),
  }
}

// === The optimized module ===

// The functions of the optimized module, in its order, and the place of each
// instruction, from a module traced through the same plan. One whose code
// isn't the traced one's is not known, not even by its name. The imports are
// those the optimized module still has: binaryen removes what nothing uses.
async function optimizedCode(build: Build, program: Program<FlatFunction>, flat: string): Promise<Program<MappedFunction>> {
  const traced = await traceWasm(flat, build.plan as Plan)
  const code = functionsOf(traced.wasm)
  const written = functionsOf(build.wasm)
  const places = program.functions.flatMap((f) => f.places ?? Array<null>(f.count).fill(null))
  const segments = decodeMappings((JSON.parse(traced.map) as { mappings: string }).mappings)
  // binaryen names a function without a name by its index among them all, an
  // import fimport$<index>, and a function it makes of several alike
  // (byn$mgfn-shared$5) by the first of them
  const index = (name: string) => Number(/\d+$/.exec(name)?.[0] ?? -1)
  let next = 0
  return {
    imports: traced.imports.map((name) => program.imports[index(name)] ?? null),
    functions: code.map((f, n) => {
      const name = traced.functions[n]
      const of = program.functions[index(name) - program.imports.length]
      const found = named(f).map((i) => {
        while (next < segments.length && segments[next].column <= i.at) next++
        const from = segments[next - 1]?.source
        return from ? places[from.line] ?? null : null
      })
      if (!written[n] || !sameCode(build.wasm, written[n], traced.wasm, f)) return { name: null, declared: null, places: null }
      return { name: of && !/^\d+$/.test(name) ? `${of.name}%shared` : of?.name ?? null, declared: of?.declared ?? null, places: found }
    }),
  }
}

// The instructions whose immediates are the number of a type, where they are
// no value type: block, loop, if and call_indirect
const TYPED = new Set([0x02, 0x03, 0x04, 0x11])

// Whether a function of one module and one of another are the same code,
// instruction by instruction. Only the numbers of types may differ, which
// binaryen gives in another order to a module it reads as text.
function sameCode(a: Uint8Array, inA: FunctionCode, b: Uint8Array, inB: FunctionCode): boolean {
  const [p, q] = [inA.instructions, inB.instructions]
  const sameBytes = (from: number, to: number, fromB: number, toB: number) => Buffer.compare(a.subarray(from, to), b.subarray(fromB, toB)) === 0
  // (what is before the first instruction is the locals)
  return p.length === q.length && sameBytes(inA.start, p[0].at, inB.start, q[0].at) &&
    p.every((i, k) => i.opcode === q[k].opcode && (TYPED.has(i.opcode) || sameBytes(i.at, i.end, q[k].at, q[k].end)))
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
    file: basename(output),
    sources: sourceNames(paths, output),
    sourcesContent: paths.map((path) => modules.get(path)?.source ?? null),
    names: [],
    mappings,
  }
}

// What the map calls the sources: URLs from the map's folder. Where a source
// has nothing in common with that folder but the root of the disk (or not
// even that, on two drives), the way there would spell out the build
// machine's folders, and it is named from the folder it shares with the
// others of its kind. Each has a URL of its own, also at a server whose root
// is the map's folder or one around it, where a `..` too many is none:
// `../a.ents` is `a.ents` there. A later one with the URL of another is
// `@<its number>/a.ents`, which no folder is called (its `@` would be %40).
export function sourceNames(paths: string[], output: string, path = { dirname, isAbsolute, relative, resolve, sep }): string[] {
  const url = (name: string) => name.split(path.sep).map((part) => encodeURIComponent(part)).join('/')
  const root = (p: string) => path.dirname(p) === p
  const inside = (dir: string, p: string) => path.relative(dir, p).split(path.sep)[0] !== '..' && !path.isAbsolute(path.relative(dir, p))
  const shared = (a: string, b: string): string => (root(a) || inside(a, b) ? a : shared(path.dirname(a), b))
  const folder = path.dirname(path.resolve(output))
  const full = paths.map((p) => path.resolve(p))
  const far = full.filter((p) => root(shared(path.dirname(p), folder))).map(path.dirname)
  const around = [folder]
  while (!root(around[0])) around.unshift(path.dirname(around[0]))
  const servers = around.map((dir, i) => `http://${i}.a/${dir === folder ? '' : `${url(path.relative(dir, folder))}/`}`)
  const taken = new Set<string>()
  return full.map((p, i) => {
    const dir = path.dirname(p)
    const from = far.includes(dir) ? far.filter((d) => !root(shared(d, dir))).reduce(shared, dir) : folder
    const at = (name: string) => servers.map((server) => new URL(name, server).href)
    let name = url(path.relative(from, p))
    if (at(name).some((u) => taken.has(u))) name = `@${i + 1}/${url(path.relative(dir, p))}`
    for (const u of at(name)) taken.add(u)
    return name
  })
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
function nameMap(names: (string | null)[]): number[] {
  const known = names.flatMap((name, i) => (name === null ? [] : [[...leb(i), ...text(name)]]))
  const body = [...leb(known.length), ...known.flat()]
  return [1, ...leb(body.length), ...body]
}
