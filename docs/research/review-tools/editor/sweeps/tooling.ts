#!/usr/bin/env bun
// usage: bun tooling.ts <file.ents>...
// Sweeps every offset of each source through the editor queries of the merged compiler and checks:
//  - nothing throws; no offset or line:col returned lies outside the source;
//  - buildMeta lists no instance (no symbol or type-name with an instance's `name<...>` spelling as a symbol);
//  - gotoDefinition / findReferences / rename started inside a generic's declaration never leave it for a name the
//    generic declares itself (parameters, locals), and rename from outside never edits inside for such a name.
// Prints spot values on request: `// @hover NAME#k` comment lines ask for the hover at the k-th occurrence of NAME.
import { readFileSync } from 'node:fs'
// ENC_HEAD in the environment: the encantis checkout under test
const HEAD = process.env.ENC_HEAD ?? '.'
const { parse } = await import(`${HEAD}/packages/compiler/parser.ts`)
const { typecheck, isGenericDecl, localNames } = await import(`${HEAD}/packages/compiler/checker.ts`)
const q = await import(`${HEAD}/packages/compiler/queries.ts`)
const { buildMeta } = await import(`${HEAD}/packages/compiler/meta.ts`)
let bad = 0
const fail = (msg: string) => { bad++; console.log('  PROBLEM: ' + msg) }
for (const file of process.argv.slice(2)) {
  const source = readFileSync(file, 'utf8')
  const parsed = parse(source)
  if (!parsed.module) { console.log(`${file}: parse error`); continue }
  const module = parsed.module
  const check = typecheck(module, { source })
  const len = source.length
  const inside = (o: number, what: string) => { if (!(o >= 0 && o <= len)) fail(`${what}: offset ${o} outside the source (${len})`) }
  const generics: any[] = []
  for (const d of module.decls) { const f = d.kind === 'FuncDecl' ? d : d.kind === 'ExportDecl' && d.item.kind === 'FuncDecl' ? d.item : null; if (f && isGenericDecl(f)) generics.push(f) }
  const genericAt = (o: number) => generics.find((g) => o >= g.span.start && o < g.span.end)
  let hovers = 0, defs = 0, refsN = 0, renames = 0, sigs = 0
  for (let o = 0; o < len; o++) {
    try {
      const h = q.hover(source, module, check, o)
      if (h) { hovers++; if (/<[^>]*>/.test(h.name) ) fail(`hover at ${o} names an instance: ${h.name}`) }
      const d = q.gotoDefinition(source, module, check, o)
      if (d) { defs++; inside(d.location.offset, `definition from ${o}`) }
      const r = q.findReferences(source, module, check, o)
      if (r) { refsN++; inside(r.definition.offset, `references def from ${o}`); for (const x of r.references) inside(x.offset, `reference from ${o}`) }
      const rn = q.rename(source, module, check, o, 'renamed_x')
      if (rn) {
        renames++
        const edits: any[] = (rn as any).edits ?? (rn as any).locations ?? []
        for (const e of edits) inside(e.offset, `rename edit from ${o}`)
        const g = genericAt(o)
        const word = source.slice(o).match(/^[a-zA-Z0-9_-]*/)?.[0] ?? ''
        let s = o; while (s > 0 && /[a-zA-Z0-9_-]/.test(source[s - 1])) s--
        const name = source.slice(s).match(/^[a-zA-Z0-9_-]*/)?.[0] ?? ''
        if (g && localNames(g).has(name)) {
          for (const e of edits) if (!(e.offset >= g.span.start && e.offset < g.span.end)) fail(`rename of ${name} from inside generic ${g.ident} (offset ${o}) edits outside it at ${e.offset}`)
        }
        if (!g) {
          for (const e of edits) { const eg = genericAt(e.offset); if (eg && localNames(eg).has(name)) fail(`rename of ${name} from outside (offset ${o}) edits a generic's own name at ${e.offset} in ${eg.ident}`) }
        }
        // an edit inside a generic's declaration, for one of its own names, must cover exactly the name
        for (const e of edits) { const eg = genericAt(e.offset); if (eg && e.offset > eg.span.start && source.slice(e.offset, e.offset + (e.length ?? name.length)) !== name) fail(`rename of ${name} from ${o}: edit at ${e.offset} covers "${source.slice(e.offset, e.offset + (e.length ?? name.length))}"`) }
      }
      const sh = q.signatureHelp(source, module, check, o)
      if (sh) sigs++
    } catch (e: any) { fail(`query at ${o} threw: ${String(e.message).split('\n')[0]}`) }
  }
  let meta: any
  try { meta = buildMeta(module, source) } catch (e: any) { fail(`buildMeta threw: ${e.message}`) }
  if (meta) {
    const lines = source.split('\n')
    const posOk = (p: string, what: string) => { const [l, c] = p.split(':').map(Number); if (!(l >= 0 && l < lines.length && c >= 0 && c <= lines[l].length)) fail(`${what}: position ${p} outside the source`) }
    for (const s of meta.symbols) { if (s.name.includes('<')) fail(`meta symbol is an instance: ${s.name}`); posOk(s.def, `symbol ${s.name} def`); for (const r of s.refs) posOk(r, `symbol ${s.name} ref`) }
    for (const [p, h] of Object.entries<any>(meta.hints)) { posOk(p, 'hint'); const [l, c] = p.split(':').map(Number); if (c + h.len > lines[l].length) fail(`hint at ${p} runs past its line`) }
    for (const e of [...(meta.errors ?? []), ...(meta.warnings ?? [])]) posOk(e.pos, 'diagnostic')
    for (const s of q.documentSymbols(source, module, check)) { if (s.name.includes('<')) fail(`documentSymbols lists an instance: ${s.name}`); inside(s.offset, 'document symbol') }
  }
  // spot values
  for (const m of source.matchAll(/^\/\/ @(hover|def|refs|sig) (\S+)#(\d+)\s*$/gm)) {
    const [, kind, name, k] = m
    const re = new RegExp(`(?<![A-Za-z0-9_])${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![A-Za-z0-9_])`, 'g')
    const occ = [...source.matchAll(re)].filter((x) => !source.slice(source.lastIndexOf('\n', x.index!) + 1, x.index!).startsWith('//'))[Number(k) - 1]
    if (!occ) { console.log(`  @${kind} ${name}#${k}: no such occurrence`); continue }
    const o = occ.index!
    const before = source.slice(0, o); const at = `${before.split('\n').length}:${o - before.lastIndexOf('\n')}`
    const at2 = (x: number) => { const b = source.slice(0, x); return `${b.split('\n').length}:${x - b.lastIndexOf('\n')}` }
    if (kind === 'hover') console.log(`  hover ${name}#${k} @${at}: ${JSON.stringify(q.hover(source, module, check, o))}`)
    if (kind === 'sig') console.log(`  sig ${name}#${k} @${at}: ${JSON.stringify(q.signatureHelp(source, module, check, o))}`)
    if (kind === 'def') { const d = q.gotoDefinition(source, module, check, o); console.log(`  def ${name}#${k} @${at}: ${d ? at2(d.location.offset) : null}`) }
    if (kind === 'refs') { const r = q.findReferences(source, module, check, o); console.log(`  refs ${name}#${k} @${at}: ${r ? `def ${at2(r.definition.offset)} refs [${r.references.map((x: any) => at2(x.offset)).join(', ')}]` : null}`) }
  }
  console.log(`${file.split('/').pop()}: ${len} offsets swept; hover ${hovers}, definition ${defs}, references ${refsN}, rename ${renames}, signature ${sigs}; meta ${meta ? `${meta.symbols.length} symbols, ${Object.keys(meta.hints).length} hints` : 'FAILED'}; errors ${check.errors.length}`)
}
console.log(bad ? `${bad} PROBLEM(S)` : 'no problems')
process.exit(bad ? 1 : 0)
