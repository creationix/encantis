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

import type { LoadedModule } from '@encantis/compiler/loader'
import { SPLICE, programToWat } from '@encantis/compiler/codegen'
import type { TypeCheckResult } from '@encantis/compiler/checker'
import { Marks, type Place, Places, type WatFunction, type WatInstruction, watFunctions } from '@encantis/compiler/marks'
import { dirname, isAbsolute, relative, resolve, sep } from 'node:path'
import { ELSE, END, type FunctionCode, functionsOf } from './instructions'

// Why a module has no map, in a sentence for the command line.
export class SourceMapError extends Error {}

// What the functions of a program's WAT are called, and the place of each of
// their instructions
export interface ProgramPlaces {
  functions: { name: string; texts: string[]; places: (Place | null)[] }[]
  imports: string[]
  // The functions whose code the marks changed, whose places are known only
  // where the two texts agree: none in any program we have
  inexact: string[]
}

export function programPlaces(
  wat: string,
  modules: Map<string, LoadedModule>,
  checked: Map<string, TypeCheckResult>,
  entry: string,
  options: { checkHost?: boolean },
): ProgramPlaces {
  const marks = new Marks()
  const marked = new Map(watFunctions(programToWat(modules, checked, entry, { ...options, marks }), SPLICE).map((f) => [f.name, f.instructions]))
  const places = new Places(marks.list, new Map([...modules].map(([path, { source }]) => [path, source])))
  const inexact: string[] = []
  const functions = watFunctions(wat, SPLICE).map(({ name, instructions }) => {
    const twin = marked.get(name) ?? []
    if (!sameText(instructions, twin)) inexact.push(name)
    return { name, texts: instructions.map((i) => i.text), places: places.of(withMarksOf(instructions, twin)) }
  })
  return { functions, imports: [...wat.matchAll(/\(import "(?:[^"\\]|\\.)*" "(?:[^"\\]|\\.)*" \(func \$([^\s()]+)/g)].map((m) => m[1]), inexact }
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

// A segment of a map: the byte offset it starts at and the place from there
// on, null for none
export type Segment = [offset: number, place: Place | null]

// The segments of the module wabt made of the program's WAT. `flat` is that
// module as wabt's flat text, an instruction a line, which says that the
// instructions are the WAT's.
export function segmentsOfDebug(wasm: Uint8Array, program: ProgramPlaces): Segment[] {
  const functions = functionsOf(wasm)
  if (functions.length !== program.functions.length) throw new SourceMapError(`the module has ${functions.length} functions and its WAT ${program.functions.length}`)
  return functions.flatMap((f, n) => {
    const { name, places } = program.functions[n]
    const code = named(f)
    if (code.length !== places.length) throw new SourceMapError(`function ${name} has ${code.length} instructions in the module and ${places.length} in its WAT`)
    return code.map((i, k): Segment => [i.at, places[k]])
  })
}
