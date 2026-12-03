// bun renamecheck.ts <worktree> <file.ents> <needle[#n]> <newName>: rename via queries, write <file>.ren.ents, check + test both
import { readFileSync, writeFileSync } from 'node:fs'
const [wt, file, spec, newName] = process.argv.slice(2)
const { parse } = await import(`${wt}/packages/compiler/parser.ts`)
const { typecheck, typecheckProgram } = await import(`${wt}/packages/compiler/checker.ts`)
const { getSourceImports, loadModule } = await import(`${wt}/packages/compiler/loader.ts`)
const q = await import(`${wt}/packages/compiler/queries.ts`)
const src = readFileSync(file, 'utf8')
const m = /^(.*?)(?:#(\d+))?$/s.exec(spec)!
let idx = -1
for (let n = Number(m[2] ?? 1); n > 0; n--) idx = src.indexOf(m[1], idx + 1)
let module = parse(src, { filePath: file }).module, check: any
if (getSourceImports(module, true).length > 0) {
  const load = await loadModule(file, { includeTests: true })
  const prog = typecheckProgram(load.modules, load.entry.path, { includeTests: true })
  module = load.entry.module; check = prog.results.get(load.entry.path)
} else check = typecheck(module, { source: src, filePath: file })
const r: any = q.rename(src, module, check, idx)
if (!r || r.refused) { console.log('rename:', r?.refused ?? null); process.exit(0) }
const locs = [...r.locations].sort((a: any, b: any) => b.offset - a.offset)
let out = src
for (const l of locs) out = out.slice(0, l.offset) + newName + out.slice(l.offset + r.oldName.length)
const ren = file.replace(/\.ents$/, '.ren.ents')
writeFileSync(ren, out)
const lineOf = (o: number) => { const b = src.slice(0, o); return `${b.split('\n').length}:${o - b.lastIndexOf('\n')}` }
console.log(`rename ${r.oldName} -> ${newName} at`, locs.map((l: any) => lineOf(l.offset)).reverse().join(' '))
const run = (args: string[]) => { const p = Bun.spawnSync(['bun', `${wt}/packages/cli/src/cli.ts`, ...args], { stdout: 'pipe', stderr: 'pipe' }); return (p.stdout.toString() + p.stderr.toString()).trim().replaceAll(file.replace(/\.ents$/, ''), '<F>').replaceAll(ren.replace(/\.ents$/, ''), '<F>').replace(/\.ren\.ents/g, '.ents') }
for (const cmd of ['check', 'test']) {
  const a = run([cmd, file]), b = run([cmd, ren])
  console.log(`${cmd}: ${a === b ? 'same' : `DIFFERS\n--- before\n${a}\n--- after\n${b}`}`)
}
const w = (f: string) => { const p = Bun.spawnSync(['bun', `${wt}/packages/cli/src/cli.ts`, 'compile', f], { stdout: 'pipe', stderr: 'pipe' }); return p.stdout.toString().replaceAll(r.oldName, '@').replaceAll(newName, '@') }
console.log(`wat (names masked): ${w(file) === w(ren) ? 'same' : 'DIFFERS'}`)
