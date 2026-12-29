// `encantis references` and `encantis rename`: a name's places in its file,
// and where files share it (an export, or an import of one), in the files
// that have it, found as the language server finds them (lsp/src/shared.ts).

import { isAbsolute, relative, resolve } from 'node:path'
import type { Module } from '@encantis/compiler/ast'
import type { TypeCheckResult } from '@encantis/compiler/checker'
import { LineMap } from '@encantis/compiler/position'
import { fieldAt, fieldLocations, findReferences, rename, renamedAlone, type RenameLocation, wordStart } from '@encantis/compiler/queries'
import { filesAround, sharedOnDisk } from '@encantis/lsp/src/disk'
import { fileOf, pathFor, uriOf } from '@encantis/lsp/src/paths'
import { planRename } from '@encantis/lsp/src/rename'
import { checkedAlone, type FieldFound, fieldsTo, importersOf, referencesTo, sameNameIn, type SharedName, sharedNamed } from '@encantis/lsp/src/shared'

export interface Checked {
  module: Module
  check: TypeCheckResult
}

// A place as it is printed, from 1
export interface Place {
  file: string
  line: number
  col: number
}

type Told = (why: string) => void

// The places of a text of the file a URI names: printed by the path the
// command was given, for the file it was given, and else as that is
// written, absolute or from the current directory
export function placesIn(uri: string, text: string, given: string): (at: number) => Place {
  const path = pathFor(uri) ?? uri
  const own = fileOf(uri) === fileOf(uriOf(resolve(given)))
  const file = own ? given : isAbsolute(given) ? path : relative(process.cwd(), path)
  const lines = new LineMap(text)
  return (at) => {
    const { line, col } = lines.offsetToPosition(at)
    return { file, line: line + 1, col: col + 1 }
  }
}

function sharedHere(file: string, source: string, { module, check }: Checked, offset: number): SharedName | null {
  const start = wordStart(source, offset)
  // (the name an import writes in quotes is known by its quote)
  return sharedNamed(sharedOnDisk(module, check, source, resolve(file)), source[start - 1] === '"' ? start - 1 : start)
}

// A field's places in every file of the folder that names it (shared.ts,
// fieldsTo), and in this file where its program does not load
async function fieldAcross(file: string, source: string, { check }: Checked, declared: { file: string | null; offset: number }[], name: string, told: Told): Promise<FieldFound[]> {
  const own = uriOf(resolve(file))
  const at = declared.map((d) => ({ uri: d.file === null ? own : uriOf(d.file), offset: d.offset }))
  const { found, unchecked } = await fieldsTo(filesAround(file, told), at, name)
  for (const uri of unchecked) told(`${pathFor(uri) ?? uri} does not load with the files it imports`)
  if (found.some((f) => fileOf(f.uri) === fileOf(own))) return found
  const places = fieldLocations(check, declared, name.length)
  return [{ uri: own, text: source, places, declared: declared.flatMap((d) => (d.file === null ? [d.offset] : [])) }, ...found]
}

// The uses of the name at an offset of a file, but for where it is declared
export async function referencesAcross(file: string, source: string, checked: Checked, offset: number, told: Told): Promise<Place[] | null> {
  const shared = sharedHere(file, source, checked, offset)
  if (shared) {
    const found = await referencesTo(filesAround(file, told), shared, false)
    return found.flatMap(({ uri, text, places }) => places.map(({ at }) => at).map(placesIn(uri, text, file)))
  }
  const field = fieldAt(source, checked.module, checked.check, offset)
  if (field) {
    const found = await fieldAcross(file, source, checked, field.declared, field.name, told)
    return found.flatMap(({ uri, text, places, declared }) => places.filter((l) => !declared.includes(l.offset)).map((l) => placesIn(uri, text, file)(l.offset)))
  }
  const found = findReferences(source, checked.module, checked.check, offset)
  return found && found.references.map((r) => r.offset).map(placesIn(uriOf(resolve(file)), source, file))
}

type Edited = Place & Pick<RenameLocation, 'length' | 'field' | 'both'>

// The edits that rename the name at an offset of a file: each location is
// the name, to be written as the new one, and each of `exports` is where an
// export is given the name it has, which it keeps
export async function renameAcross(
  file: string,
  source: string,
  checked: Checked,
  offset: number,
  inProgram: (file: string, module: Module) => Promise<Checked>,
  told: Told,
): Promise<{ oldName: string; locations: Edited[]; exports: (Place & { insert: string })[] } | { refused: string } | null> {
  const locations: Edited[] = []
  const exports: (Place & { insert: string })[] = []
  const add = (uri: string, text: string, { module, check }: Checked, at: number) => {
    const found = rename(text, module, check, at)
    if (!found || found.refused) return found
    // A name imported alone is the name exported, which stays: but for a
    // brand's, which is exported by its own
    if (found.alone && !shared?.byOwnName) return found
    const place = placesIn(uri, text, file)
    for (const { offset, length, field, both } of found.locations) locations.push({ ...place(offset), length, ...(field ? { field } : {}), ...(both ? { both } : {}) })
    const plan = planRename(text, module, check, at)
    for (const start of plan && 'exports' in plan ? plan.exports : []) exports.push({ ...place(start), insert: `"${found.oldName}" ` })
    return found
  }
  const own = uriOf(resolve(file))
  const found = rename(source, checked.module, checked.check, offset)
  if (!found) return null
  if (found.refused) return { refused: found.refused }
  if (found.alone) return { refused: renamedAlone(found.oldName) }
  // A field: in every file that names it
  if (found.declared) {
    for (const { uri, text, places } of await fieldAcross(file, source, checked, found.declared, found.oldName, told)) {
      const place = placesIn(uri, text, file)
      for (const { offset, length, field, both } of places) locations.push({ ...place(offset), length, ...(field ? { field } : {}), ...(both ? { both } : {}) })
    }
    return { oldName: found.oldName, locations, exports }
  }
  const shared = sharedHere(file, source, checked, offset)
  add(own, source, checked, offset)
  if (shared?.uri === own) {
    const files = filesAround(file, told)
    // A brand is exported by its own name: each import of it names it anew,
    // in quotes, also one that gives it another name
    for (const uri of shared.byOwnName ? await importersOf(files, own, shared.exported) : []) {
      const text = (await files.read(uri)) ?? ''
      const place = placesIn(uri, text, file)
      for (const s of await files.shared(uri)) {
        // (the name in quotes of an import of it alone is its name there, below)
        if (s.exported === shared.exported && fileOf(s.uri) === fileOf(own) && s.quoted !== undefined && s.at !== s.quoted + 1) locations.push({ ...place(s.quoted + 1), length: shared.exported.length })
      }
    }
    for (const { uri, text, at } of await sameNameIn(files, shared)) {
      const alone = checkedAlone(text)
      // (where it imports a generic type, its program says what that is)
      if (alone) add(uri, text, alone.check.partial ? await inProgram(pathFor(uri)!, alone.module) : alone, at)
    }
  }
  return { oldName: found.oldName, locations, exports }
}
