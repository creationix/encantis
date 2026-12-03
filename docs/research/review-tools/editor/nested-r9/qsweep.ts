// CLI-query sweep: bun qsweep.ts <worktree> <out.txt> <files...>
// Per identifier start: hover (json, key order kept), definition, references, rename.
// Per file: errors, symbols (documentSymbols), meta symbols + hints (encantis meta).
import { readFileSync, writeFileSync } from 'node:fs'
const [wt, out, ...files] = process.argv.slice(2)
const { parse } = await import(`${wt}/packages/compiler/parser.ts`)
const { typecheck, typecheckProgram } = await import(`${wt}/packages/compiler/checker.ts`)
const { getSourceImports, loadModule } = await import(`${wt}/packages/compiler/loader.ts`)
const { buildMeta } = await import(`${wt}/packages/compiler/meta.ts`)
const q = await import(`${wt}/packages/compiler/queries.ts`)
const lines: string[] = []
for (const file of files) {
  let src: string
  try { src = readFileSync(file, 'utf8') } catch { continue }
  let parsed: any
  try { parsed = parse(src, { filePath: file }) } catch (e) { lines.push(`${file} PARSE-THROW ${e}`); continue }
  if (parsed.errors.length > 0 || !parsed.module) { lines.push(`${file} PARSE-ERROR`); continue }
  let module = parsed.module, check: any, sources: any
  try {
    if (getSourceImports(module, true).length > 0) {
      const load = await loadModule(file, { includeTests: true })
      const prog = load.errors.length === 0 ? typecheckProgram(load.modules, load.entry.path, { includeTests: true }) : null
      const r = prog?.results.get(load.entry.path)
      if (r) { module = load.entry.module; check = r; sources = new Map([...load.modules].map(([p, l]: any) => [p, l.source])) }
    }
    if (!check) check = typecheck(module)
  } catch (e) { lines.push(`${file} CHECK-THROW ${String(e).slice(0, 200)}`); continue }
  for (const e of check.errors) lines.push(`${file} ERR ${e.message}`)
  for (const w of check.warnings ?? []) lines.push(`${file} WARN ${w.message}`)
  const lineOf = (o: number) => { const b = src.slice(0, o); const l = b.split('\n').length; return `${l}:${o - b.lastIndexOf('\n')}` }
  const re = /[A-Za-z_][A-Za-z0-9_-]*/g
  let m: RegExpExecArray | null
  const masked = src.replace(/\/\/[^\n]*/g, (s) => ' '.repeat(s.length)).replace(/"(?:[^"\\\n]|\\.)*"/g, (s) => ' '.repeat(s.length))
  const safe = (f: () => unknown) => { try { return f() } catch (e) { return `THROW ${String(e).slice(0, 120)}` } }
  while ((m = re.exec(masked))) {
    const at = m.index
    const tag = `${file}:${lineOf(at)} ${m[0]}`
    const h = safe(() => q.hover(src, module, check, at))
    const d: any = safe(() => q.gotoDefinition(src, module, check, at))
    const r: any = safe(() => q.findReferences(src, module, check, at))
    const n: any = safe(() => q.rename(src, module, check, at))
    const defs = d && typeof d === 'object' ? lineOf(d.location.offset) : d
    const refs = r && typeof r === 'object' ? r.references.map((x: any) => lineOf(x.offset)).join(',') + (r.elsewhere?.length ? ` +${r.elsewhere.length}` : '') : r
    const ren = n && typeof n === 'object' ? (n.refused ? `refused ${n.refused}` : n.locations.map((x: any) => lineOf(x.offset)).join(',')) : n
    lines.push(`${tag} H=${JSON.stringify(h)} D=${defs} R=${refs} N=${ren}`)
  }
  try { lines.push(`${file} SYMS ${JSON.stringify(q.documentSymbols(src, module, check))}`) } catch (e) { lines.push(`${file} SYMS-THROW ${e}`) }
  try {
    const meta = buildMeta(module, src, { checkResult: check, sources })
    const ty = (i: number) => meta.types[i]?.type
    const sy = (i: number | undefined) => i === undefined ? '-' : `${meta.symbols[i]?.name}@${meta.symbols[i]?.def}`
    lines.push(`${file} MSYMS ${JSON.stringify(meta.symbols.map((s: any) => `${s.kind} ${s.name}@${s.def}: ${ty(s.type)} refs=${s.refs.join(',')}${s.inline ? ' inline' : ''}`))}`)
    const keys = Object.keys(meta.hints).sort((a, b) => { const [x1, y1] = a.split(':').map(Number); const [x2, y2] = b.split(':').map(Number); return x1 - x2 || y1 - y2 })
    lines.push(`${file} MHINTS ${JSON.stringify(keys.map((k) => { const h: any = meta.hints[k]; return `${k}/${h.len} ${ty(h.type)} ${sy(h.symbol)}${h.calls ? ` calls=${h.calls}` : ''}${h.as ? ` as=${h.as}` : ''}` }))}`)
  } catch (e) { lines.push(`${file} META-THROW ${String(e).slice(0, 200)}`) }
}
writeFileSync(out, lines.join('\n') + '\n')
