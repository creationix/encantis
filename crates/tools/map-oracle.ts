// The source maps the TypeScript compiler makes of each program of the
// spec, of examples/ and of lib/, plain, with -O and with --release, for
// `spec --maps` to compare the Rust command's with. The cases come from the
// Rust reader on standard input and go out as JSON lines, as with oracle.ts:
//
//   spec --cases | bun crates/tools/map-oracle.ts > maps.jsonl
//
// With --part i/n it takes every n-th case from the i-th, for several of
// these side by side, and with --plain no module is optimized.

import { typecheckProgram } from '@encantis/compiler/checker'
import { programToWat } from '@encantis/compiler/codegen'
import { loadModule } from '@encantis/compiler/loader'
import { withSourceMap } from '../../packages/cli/src/sourcemap'
import { optimizeByPlan, watToWasm } from '../../packages/cli/src/wasm'

type Case = { id: string; rule: string; content: string; checkHost: boolean; path: string; files: Record<string, string> }

// Where the module would be written: beside no source, so each is named from
// the folders it shares with the others of its program
const OUTPUT = '/out/a.wasm'

const at = process.argv.indexOf('--part')
const asked = at < 0 ? '0/1' : (process.argv[at + 1] ?? '')
const [part, parts] = asked.match(/^(\d+)\/(\d+)$/)?.slice(1).map(Number) ?? [0, 0]
if (part >= parts) {
  console.error(`--part is i/n with i from 0 to n - 1, as in 0/4, not '${asked}'`)
  process.exit(2)
}
const modes = process.argv.includes('--plain') ? [undefined] : ([undefined, 'optimize', 'release'] as const)
const rows = (await Bun.stdin.text()).split('\n').filter(Boolean)
for (const row of rows.filter((_, i) => i % parts === part)) {
  const c = JSON.parse(row) as Case
  if (c.rule !== 'Module') continue
  const texts = new Map([...Object.entries(c.files), [c.path, c.content]])
  try {
    const { modules, errors } = await loadModule(c.path, { readFile: async (file) => texts.get(file) ?? null, realPath: (file) => file })
    const { results: checked, errors: refused } = typecheckProgram(modules, c.path, { includeTests: false })
    if (errors.length + refused.length > 0) continue
    const wat = programToWat(modules, checked, c.path, { checkHost: c.checkHost })
    const unoptimized = await watToWasm(c.id, wat)
    const out: Record<string, unknown> = { id: c.id, unoptimized: Buffer.from(unoptimized).toString('hex') }
    for (const mode of modes) {
      const { wasm, plan } = mode ? await optimizeByPlan(unoptimized, mode) : { wasm: unoptimized, plan: null }
      const mapped = await withSourceMap({ modules, checked, entry: c.path, checkHost: c.checkHost, wat, unoptimized, wasm, plan }, OUTPUT)
      out[mode ?? 'plain'] = { wasm: Buffer.from(mapped.wasm).toString('hex'), map: mapped.map, partial: mapped.partial }
    }
    console.log(JSON.stringify(out))
  } catch (e) {
    console.log(JSON.stringify({ id: c.id, threw: String((e as Error).message).split('\n')[0] }))
  }
}
