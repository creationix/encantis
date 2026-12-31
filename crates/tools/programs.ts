// The programs of the repository as the released command builds them, for
// `spec --release` to hold this command's optimizer and sizes to: each
// .ents file under the directories given (examples and lib where none is)
// that builds, with its module, its -O and --release builds and their
// compressed sizes, a JSON object a line, as oracle.ts --release writes a
// case.
//
//   bun crates/tools/programs.ts > programs.jsonl
//   cargo run --release -p encantis-tools --features binaryen --bin spec -- --release programs.jsonl
//
// These are larger than the spec's cases: a release build of one runs its
// rounds, and some are kept as they came.

import { readdirSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'
import { typecheckProgram } from '@encantis/compiler/checker'
import { programToWat } from '@encantis/compiler/codegen'
import { loadModule } from '@encantis/compiler/loader'
import { brotliSize, gzipSize, optimizeWasm, watToWasm } from '../../packages/cli/src/wasm'

const root = resolve(import.meta.dir, '../..')
const dirs = process.argv.slice(2)
const files = (dirs.length > 0 ? dirs : ['examples', 'lib'])
  .flatMap((dir) => readdirSync(resolve(root, dir), { recursive: true, encoding: 'utf8' }).map((name) => join(resolve(root, dir), name)))
  .filter((file) => file.endsWith('.ents'))
  .sort()

for (const file of files) {
  try {
    const load = await loadModule(file)
    if (load.errors.length > 0) continue
    const check = typecheckProgram(load.modules, file, { includeTests: false })
    if (check.errors.length > 0) continue
    const wasm = await watToWasm(file, programToWat(load.modules, check.results, file, {}))
    const out: Record<string, unknown> = { id: relative(root, file), wasm: Buffer.from(wasm).toString('hex') }
    const sizes: Record<string, number[]> = { wasm: [gzipSize(wasm), brotliSize(wasm)] }
    for (const [key, mode] of [['optimized', 'optimize'], ['release', 'release']] as const) {
      const made = await optimizeWasm(wasm, mode)
      out[key] = Buffer.from(made).toString('hex')
      sizes[key] = [gzipSize(made), brotliSize(made)]
    }
    console.log(JSON.stringify({ ...out, sizes }))
  } catch (e) {
    console.error(`${relative(root, file)}: ${String((e as Error).message).split('\n')[0]}`)
  }
}
