import { resolve } from 'node:path'
// bun batch.ts out.jsonl root file... : check each file at root (with tests); compile when it checks
import { readFileSync, writeFileSync } from 'node:fs'
const [outFile, root, ...files] = process.argv.slice(2)
// root: an encantis checkout (path); 'main' means $MAIN
const R = resolve(root === 'main' ? (process.env.MAIN ?? '') : root)
const { typecheckProgram } = await import(`${R}/packages/compiler/checker.ts`)
const { programToWat, programToWatWithTests } = await import(`${R}/packages/compiler/codegen.ts`)
const { loadModule } = await import(`${R}/packages/compiler/loader.ts`)
const lc = (src: string, off: number) => { const b = src.slice(0, off).split('\n'); return `${b.length}:${b[b.length - 1].length + 1}` }
const out: string[] = []
for (const f of files) {
  const r: any = { f: f.split('/').pop() }
  try {
    const load = await loadModule(f, { includeTests: true })
    if (load.errors.length) { r.load = load.errors.map((e: any) => e.message.split('\n')[0]); out.push(JSON.stringify(r)); continue }
    const c = typecheckProgram(load.modules, f, { includeTests: true })
    const errs: string[] = []
    for (const [path, res] of c.results) { const src = load.modules.get(path)?.source ?? ''; for (const e of res.errors) errs.push(`${path === f ? '' : path.split('/').pop() + ':'}${lc(src, e.offset)} ${e.message}`) }
    r.errs = errs
    if (c.errors.length === 0) {
      try { r.wat = programToWat(load.modules, c.results, f).length } catch (e) { r.wat = `THROW ${String(e).slice(0, 200)}` }
      try { r.watT = programToWatWithTests(load.modules, c.results, f).wat.length } catch (e) { r.watT = `THROW ${String(e).slice(0, 200)}` }
    }
  } catch (e) { r.throw = String(e).slice(0, 300) }
  out.push(JSON.stringify(r))
}
writeFileSync(outFile, out.join('\n') + '\n')
