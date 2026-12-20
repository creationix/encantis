// The functions of a program's WAT with the place in the source each of their
// instructions comes from: what a source map (packages/cli/src/sourcemap.ts)
// and the editor's WAT preview are made of. See marks.ts.

import type { TypeCheckResult } from './checker'
import { programToWat, programToWatWithTests, SPLICE } from './codegen'
import type { LoadedModule } from './loader'
import { Marks, type Place, Places, type WatInstruction, watFunctions } from './marks'

// A program as it was compiled to WAT
export interface CompiledProgram {
  modules: Map<string, LoadedModule>
  checked: Map<string, TypeCheckResult>
  entry: string
  checkHost?: boolean
  // The entry's tests are in it (programToWatWithTests)
  withTests?: boolean
  wat: string
}

export interface ProgramFunction {
  name: string
  declared: Place | null
  at: number // Where its name is in the WAT
  instructions: WatInstruction[]
  places: (Place | null)[] // Of each instruction, null for none
}

// `imports` are the names of the functions the program imports, and `partial`
// those of its own whose code the second run wrote another way
export function programFunctions({ modules, checked, entry, checkHost, withTests, wat }: CompiledProgram): { imports: string[]; functions: ProgramFunction[]; partial: string[] } {
  const marks = new Marks()
  const again = withTests ? programToWatWithTests(modules, checked, entry, undefined, { checkHost, marks }).wat : programToWat(modules, checked, entry, { checkHost, marks })
  const marked = new Map(watFunctions(again, SPLICE).map((f) => [f.name, f]))
  const places = new Places(marks.list, new Map([...modules].map(([path, { source }]) => [path, source])))
  const partial: string[] = []
  const functions = watFunctions(wat, SPLICE).map(({ name, at, instructions }) => {
    const twin = marked.get(name)
    const of = twin?.instructions ?? []
    if (!sameText(instructions, of)) partial.push(name)
    const declared = twin && twin.mark !== null ? places.place(twin.mark) : null
    return { name, declared, at, instructions, places: places.of(withMarksOf(instructions, of)) }
  })
  const imports = [...wat.matchAll(/^\s*\(import "(?:[^"\\]|\\.)*" "(?:[^"\\]|\\.)*" \(func \$([^\s()]+)/gm)].map((m) => m[1])
  return { imports, functions, partial }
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
  return instructions.map(({ text, at }, i) => {
    const from = i < before ? i : i >= instructions.length - after ? marked.length - (instructions.length - i) : -1
    return { text, at, marks: from < 0 ? [] : marked[from].marks }
  })
}
