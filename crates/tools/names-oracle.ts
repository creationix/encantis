// Where the released library finds each name of each program written, for the
// Rust one's names to be compared with: the programs come on standard input,
// a JSON object a line with its `id` and its `source`, and go out the same
// way with `names`, the places of each name in bytes, whether the program has
// an error, and `unchecked`, where it is taken at its word (`check
// --unchecked`). A program that does not parse is left out.
//
//   spec --format-cases | bun crates/tools/names-oracle.ts > names.jsonl
//   spec --names names.jsonl

import { typecheck } from '@encantis/compiler/checker'
import { parse } from '@encantis/compiler/parser'
import { rename } from '@encantis/compiler/queries'
import { uncheckedPlaces } from '@encantis/compiler/unchecked'

const rows = (await Bun.stdin.text()).split('\n').filter(Boolean)
for (const row of rows) {
  const { id, source } = JSON.parse(row) as { id: string; source: string }
  const { module } = parse(source)
  if (!module) continue
  const bytes = (units: number) => Buffer.byteLength(source.slice(0, units))
  try {
    const check = typecheck(module, { source })
    const seen = new Set<number>()
    const names: number[][] = []
    for (const word of source.matchAll(/[A-Za-z_][A-Za-z0-9_]*/g)) {
      if (seen.has(word.index)) continue
      const places = rename(source, check.module, check, word.index)?.locations.map((l) => l.offset) ?? []
      if (places.length === 0) continue
      for (const at of places) seen.add(at)
      names.push([...new Set(places)].sort((a, b) => a - b).map(bytes))
    }
    const alone = typecheck(parse(source).module as typeof module, { source, includeTests: false })
    const unchecked = uncheckedPlaces([['', alone.module]], new Map([['', alone]])).map(({ offset, what }) => [bytes(offset), what])
    console.log(JSON.stringify({ id, source, errors: check.errors.length > 0, names, unchecked }))
  } catch (e) {
    console.error(`${id}: ${String((e as Error).message).split('\n')[0]}`)
  }
}
