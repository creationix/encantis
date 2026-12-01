// bun diag.ts <worktree> <file.ents>...: errors and warnings of each file's program, tests included
import { resolve, basename } from 'node:path'
const [wt, ...files] = process.argv.slice(2)
const { typecheckProgram } = await import(`${wt}/packages/compiler/checker.ts`)
const { loadModule } = await import(`${wt}/packages/compiler/loader.ts`)
const lc = (src: string, off: number) => { const before = src.slice(0, off).split('\n'); return `${before.length}:${before.at(-1)!.length + 1}` }
for (const f of files) {
  const path = resolve(f)
  const load = await loadModule(path, { includeTests: true })
  const out: string[] = [`### ${basename(f)}`]
  if (load.errors.length) { for (const e of load.errors) out.push(`LOAD ${e.message}`); console.log(out.join('\n')); continue }
  const check = typecheckProgram(load.modules, path, { includeTests: true })
  for (const [p, r] of check.results) {
    const src = load.modules.get(p)!.source
    for (const e of r.errors) out.push(`E ${basename(p)}:${lc(src, e.offset)} ${e.message}`)
    for (const w of r.warnings) out.push(`W ${basename(p)}:${lc(src, w.offset)} ${w.message}`)
  }
  console.log(out.join('\n'))
}
