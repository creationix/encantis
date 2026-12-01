// Rename sweep through packages/lsp of a worktree (after verify-r5 rensweep.ts).
// For each file (one module, no source imports), each distinct rename target and
// each candidate new name, ask the server to rename. Where it goes through, apply
// the edits, check and compare errors with the original's renamed (old -> new,
// columns dropped, lines kept). Where it is refused by the server's check, apply
// the plan's edits anyway (planRename/applyRename of the worktree) and classify
// what the rename would have given: 'refused' + would = same|fewer|diff.
// Usage: bun rensweep2.ts <worktree> <out.jsonl> <file>...
import { readFileSync, appendFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

const [wt, outFile, ...files] = process.argv.slice(2)
writeFileSync(outFile, '')
const serve = await import(resolve(wt, 'packages/lsp/src/serve.ts'))
const { parse } = await import(resolve(wt, 'packages/compiler/parser.ts'))
const { typecheck } = await import(resolve(wt, 'packages/compiler/checker.ts'))
const rn = await import(resolve(wt, 'packages/lsp/src/rename.ts'))
type Handler = (params: unknown) => unknown
const handlers = new Map<string, Handler>()
const sent = new Map<string, unknown>()
const connection = new Proxy({}, {
  get(_t, name: string) {
    if (name === 'languages') return { semanticTokens: { on: () => {} }, inlayHint: { on: () => {} } }
    if (name === 'listen') return () => {}
    if (name === 'sendDiagnostics') return (p: any) => sent.set(p.uri, p.diagnostics)
    if (name === 'console') return { log() {}, error() {}, warn() {}, info() {} }
    return (handler: Handler) => { handlers.set(name, handler); return { dispose() {} } }
  },
})
serve.startServer(connection, { readFile: async (p: string) => { try { return readFileSync(p, 'utf8') } catch { return null } } })
const KW = /^(func|export|import|let|enum|type|match|if|elif|else|return|global|data|def|for|in|test|assert|mut|true|false|comptime|loop|break|continue|while|as|u8|u16|u32|u64|i8|i16|i32|i64|f32|f64|bool|u128|i128|set|and|or|not|inline|memory|host|int|float|sizeof|null|step|by)$/
const off = (text: string, p: { line: number; character: number }) => text.split('\n').slice(0, p.line).reduce((n, l) => n + l.length + 1, 0) + p.character
const pos = (text: string, offset: number) => { const b = text.slice(0, offset); return { line: b.split('\n').length - 1, character: offset - b.lastIndexOf('\n') - 1 } }
const errorsOf = (text: string): string[] | null => {
  const parsed = parse(text)
  if (!parsed.module) return null
  const check = typecheck(parsed.module, { source: text })
  return check.errors.map((e: any) => `${pos(text, e.offset ?? 0).line + 1}|${e.message}`)
}
const norm = (m: string) => m.replace(/\b(\d+):\d+\b/g, '$1:C')
const ask = async (name: string, params: any) => { try { return await handlers.get(name)?.(params) } catch (e) { return { error: (e as any)?.message ?? String(e) } } }
const wp = (m: string) => m.replace(/\b\d+:\d+\b/g, 'L:C')
const namedRe = (n: string) => new RegExp(`(?<![\\w-])${n.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\w-])`, 'g')
type Ed = { start: number; end: number; newText: string }
const errs = (text: string): { off: number; msg: string }[] | null => {
  const parsed = parse(text)
  if (!parsed.module) return null
  return typecheck(parsed.module, { source: text }).errors.map((e: any) => ({ off: e.offset ?? 0, msg: e.message }))
}
// precise: places mapped back through the edits (an edit's whole region is one place)
const compare = (before0: { off: number; msg: string }[], old: string, nn: string, after0: { off: number; msg: string }[] | null, edits: Ed[]) => {
  const es = [...edits].sort((a, b) => a.start - b.start)
  // a variable's shorthand written out (`x:` -> `x: y`, an insertion after the colon) is one place with the name before it
  const lead = (e: Ed) => (e.start === e.end && e.newText === ' ' + nn ? old.length + 1 : 0)
  const origAt = (o: number) => { for (const e of es) if (o >= e.start - lead(e) && o <= e.end) return e.start; return o }
  const backAt = (o: number) => { let shift = 0; for (const e of es) { const s = e.start + shift; if (o < s - lead(e)) break; if (o <= s + e.newText.length) return e.start; shift += e.newText.length - (e.end - e.start) } return o - shift }
  if (!after0) return { verdict: 'diff', want: [], got: ['<no parse>'] }
  const ro = namedRe(old), rn = namedRe(nn)
  const left = before0.map((e) => ({ at: origAt(e.off), m: wp(e.msg), m2: wp(e.msg.replace(ro, nn)) }))
  const extra: string[] = []
  for (const a of after0) {
    const at = backAt(a.off), m = wp(a.msg), m3 = wp(a.msg.replace(rn, old))
    const i = left.findIndex((b) => b.at === at && (b.m === m || b.m2 === m || b.m === m3))
    if (i < 0) extra.push(`${at}|${a.msg}`); else left.splice(i, 1)
  }
  const verdict = extra.length === 0 && left.length === 0 ? 'same' : extra.length === 0 ? 'fewer' : 'diff'
  return { verdict, want: left.map((b) => `${b.at}|${b.m}`), got: extra }
}
let n = 0
const extraNames = (process.env.EXTRA ?? '').split(',').filter(Boolean)
for (const f0 of files) {
  const f = resolve(f0)
  let text: string
  try { text = readFileSync(f, 'utf8') } catch { continue }
  if (/^\s*import\s+"\.{0,2}\/?[^"]*\.ents"/m.test(text) || /^\s*import\s+"\.{1,2}\//m.test(text)) continue
  const before = errs(text)
  if (!before) continue
  const parsed0 = parse(text)
  const check0 = typecheck(parsed0.module, { source: text })
  const uri = 'file://' + f
  sent.delete(uri)
  handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version: 1, text } })
  for (let i = 0; i < 400 && !sent.has(uri); i++) await Bun.sleep(5)
  const words = [...text.matchAll(/[A-Za-z_][A-Za-z0-9_-]*/g)].filter((m) => !KW.test(m[0]) && !text.slice(text.lastIndexOf('\n', m.index!) + 1, m.index!).includes('//'))
  const names = [...new Set(words.map((m) => m[0]))]
  const seen = new Set<string>()
  for (const m of words) {
    const p = pos(text, m.index!)
    const pr: any = await ask('onPrepareRename', { textDocument: { uri }, position: p })
    if (!pr || pr.error) continue
    const refs: any = await ask('onReferences', { textDocument: { uri }, position: p, context: { includeDeclaration: true } })
    const key = `${m[0]}@${Array.isArray(refs) ? refs.map((r: any) => `${r.range.start.line}:${r.range.start.character}`).sort().join(',') : p.line + ':' + p.character}`
    if (seen.has(key)) continue
    seen.add(key)
    const cap = /^[A-Z]/.test(m[0])
    const fresh = cap ? 'Zfresh' : 'zfresh'
    const same = names.filter((x) => x !== m[0] && /^[A-Z]/.test(x) === cap && !x.endsWith('-'))
    // prefix/suffix forms of the old name, and of other names
    const fix = [m[0] + 's', m[0].length > 1 ? m[0].slice(0, -1) : '', ...same.slice(0, 3).map((x) => x + 's')].filter((x) => x && x !== m[0])
    const cands = [...new Set([fresh, ...same.slice(0, 12), ...fix, ...extraNames.filter((x) => /^[A-Z]/.test(x) === cap)])]
    for (const nn of cands) {
      const r: any = await ask('onRenameRequest', { textDocument: { uri }, position: p, newName: nn })
      const row: any = { file: f0, at: `${p.line + 1}:${p.col ?? p.character + 1}`, old: m[0], new: nn }
      row.at = `${p.line + 1}:${p.character + 1}`
      if (!r || r.error) {
        row.verdict = 'refused'; row.why = r?.error ?? 'null'
        // what it would have given
        if (r?.error && !rn.refusedName(m[0], nn)) {
          try {
            const plan = rn.planRename(text, parsed0.module, check0, m.index!)
            if (plan && !('refused' in plan)) {
              const ap = rn.applyRename(text, plan, nn)
              const c = compare(before, plan.name, nn, errs(ap.text), ap.edits)
              row.would = c.verdict
              if (c.verdict !== 'same') { row.want = c.want; row.got = c.got }
            }
          } catch (e) { row.would = 'error ' + (e as any)?.message }
        }
      } else {
        const edits = (r.changes?.[uri] ?? r.documentChanges?.[0]?.edits ?? [])
        const sorted = [...edits].sort((a: any, b: any) => off(text, b.range.start) - off(text, a.range.start))
        const out = sorted.reduce((acc: string, e: any) => acc.slice(0, off(text, e.range.start)) + e.newText + acc.slice(off(text, e.range.end)), text)
        const c = compare(before, m[0], nn, errs(out), edits.map((e: any) => ({ start: off(text, e.range.start), end: off(text, e.range.end), newText: e.newText })))
        row.verdict = c.verdict
        row.edits = edits.length
        if (c.verdict !== 'same') { row.want = c.want; row.got = c.got }
      }
      appendFileSync(outFile, JSON.stringify(row) + '\n')
      n++
    }
  }
  handlers.get('onDidCloseTextDocument')?.({ textDocument: { uri } })
}
console.log(`renames: ${n}`)
process.exit(0)
