// The CLI's queries at every word of each file, in process, as cli.ts calls
// them: hover (hoverText), definition, references, signature, rename, and the
// file's symbols. Usage: bun clisweep.ts <worktree> <file>...
import { resolve } from 'node:path'

const [wt, ...files] = process.argv.slice(2)
const { parse } = await import(resolve(wt, 'packages/compiler/parser.ts'))
const { typecheck, typecheckProgram } = await import(resolve(wt, 'packages/compiler/checker.ts'))
const { getSourceImports, loadModule } = await import(resolve(wt, 'packages/compiler/loader.ts'))
const q = await import(resolve(wt, 'packages/compiler/queries.ts'))
const { LineMap } = await import(resolve(wt, 'packages/compiler/position.ts'))
const KW = /^(func|export|import|let|enum|type|match|if|elif|else|return|global|data|def|for|in|test|assert|mut|true|false|comptime|loop|break|continue|while|as|set|and|or|not|inline|memory)$/
const safe = (f: () => unknown) => { try { return f() } catch (e) { return { error: String((e as Error)?.message ?? e).slice(0, 80) } } }
for (const f0 of files) {
  const file = resolve(f0)
  const source = await Bun.file(file).text()
  const parsed = parse(source, { filePath: file })
  console.log(`=== ${f0}`)
  if (parsed.errors.length > 0 || !parsed.module) { console.log('parse error'); continue }
  let module = parsed.module
  let check: any
  if (getSourceImports(module, true).length > 0) {
    const load = await loadModule(file, { includeTests: true })
    const pc = load.errors.length === 0 ? typecheckProgram(load.modules, load.entry.path, { includeTests: true }) : null
    const r = pc?.results.get(load.entry.path)
    if (r) { module = load.entry.module; check = r }
  }
  check ??= typecheck(module)
  const lm = new LineMap(source)
  const at = (o: number) => { const p = lm.offsetToPosition(o); return `${p.line + 1}:${p.col + 1}` }
  for (const s of (safe(() => q.documentSymbols(source, module, check)) as any[]) ?? []) {
    console.log(`symbol ${at(s.offset)} ${s.kind} ${s.name}${s.type ? `: ${JSON.stringify(s.type)}` : ''}${s.exported ? ' [exported]' : ''}`)
  }
  for (const m of source.matchAll(/[A-Za-z_][A-Za-z0-9_-]*/g)) {
    if (KW.test(m[0])) continue
    const ls = source.lastIndexOf('\n', m.index!) + 1
    if (source.slice(ls, m.index!).includes('//')) continue
    const o = m.index!
    const h: any = safe(() => q.hover(source, module, check, o))
    const d: any = safe(() => q.gotoDefinition(source, module, check, o))
    const r: any = safe(() => q.findReferences(source, module, check, o))
    const s: any = safe(() => q.signatureHelp(source, module, check, o))
    const n: any = safe(() => q.rename(source, module, check, o))
    const hs = h?.error ? `ERR ${h.error}` : h ? q.hoverText(h).replace(/\n/g, ' ⏎ ') : '-'
    const ds = d?.error ? `ERR` : d ? at(d.location.offset) : '-'
    const rs = r?.error ? 'ERR' : r ? r.references.map((x: any) => at(x.offset)).join(',') + (r.elsewhere?.length ? `+${r.elsewhere.length}` : '') : '-'
    const ss = s?.error ? 'ERR' : s ? `${s.name}(${s.params.map((p: any) => `${p.name}: ${p.type}`).join(', ')}) -> ${s.returnType}` : '-'
    const ns = n?.error ? 'ERR' : n ? (n.refused ? `refused: ${n.refused.slice(0, 60)}` : n.locations.map((x: any) => at(x.offset)).join(',')) : '-'
    console.log(`${at(o)} ${m[0]} | hover: ${hs} | def: ${ds} | refs: ${rs} | sig: ${ss} | rename: ${ns}`)
  }
}
process.exit(0)
