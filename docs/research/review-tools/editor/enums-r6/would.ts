// For listed renames [file, "line:col", newName, oldName] (files relative to $PROBES, default the current folder),
// apply the worktree's plan (planRename/applyRename) and compare the renamed program's
// errors with the original's, places mapped back through the edits (as rensweep2).
// Usage: bun would.ts <worktree> <list.json> <out.jsonl>
import { readFileSync, writeFileSync, appendFileSync } from 'node:fs'
import { resolve } from 'node:path'
const [wt, listFile, outFile] = process.argv.slice(2)
writeFileSync(outFile, '')
const { parse } = await import(resolve(wt, 'packages/compiler/parser.ts'))
const { typecheck } = await import(resolve(wt, 'packages/compiler/checker.ts'))
const rn = await import(resolve(wt, 'packages/lsp/src/rename.ts'))
const S = process.env.PROBES ?? '.'
const wp = (m: string) => m.replace(/\b\d+:\d+\b/g, 'L:C')
const namedRe = (n: string) => new RegExp(`(?<![\\w-])${n.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?![\\w-])`, 'g')
type Ed = { start: number; end: number; newText: string }
const errs = (text: string) => { const p = parse(text); if (!p.module) return null; return typecheck(p.module, { source: text }).errors.map((e: any) => ({ off: e.offset ?? 0, msg: e.message })) }
const compare = (before0: any[], old: string, nn: string, after0: any[] | null, edits: Ed[]) => {
  const es = [...edits].sort((a, b) => a.start - b.start)
  const lead = (e: Ed) => (e.start === e.end && e.newText === ' ' + nn ? old.length + 1 : 0)
  const origAt = (o: number) => { for (const e of es) if (o >= e.start - lead(e) && o <= e.end) return e.start; return o }
  const backAt = (o: number) => { let shift = 0; for (const e of es) { const s = e.start + shift; if (o < s - lead(e)) break; if (o <= s + e.newText.length) return e.start; shift += e.newText.length - (e.end - e.start) } return o - shift }
  if (!after0) return { verdict: 'diff', lost: [], extra: ['<no parse>'] }
  const ro = namedRe(old), rnn = namedRe(nn)
  const left = before0.map((e) => ({ at: origAt(e.off), m: wp(e.msg), m2: wp(e.msg.replace(ro, nn)) }))
  const extra: string[] = []
  for (const a of after0) {
    const at = backAt(a.off), m = wp(a.msg), m3 = wp(a.msg.replace(rnn, old))
    const i = left.findIndex((b) => b.at === at && (b.m === m || b.m2 === m || b.m === m3))
    if (i < 0) extra.push(`${at}|${a.msg}`); else left.splice(i, 1)
  }
  return { verdict: extra.length === 0 && left.length === 0 ? 'same' : extra.length === 0 ? 'fewer' : 'diff', lost: left.map((b) => `${b.at}|${b.m}`), extra }
}
for (const [f0, at, nn, old] of JSON.parse(readFileSync(listFile, 'utf8'))) {
  const f = resolve(S, f0)
  const text = readFileSync(f, 'utf8')
  const p = parse(text); const check = typecheck(p.module, { source: text })
  const [l, c] = at.split(':').map(Number)
  const offset = text.split('\n').slice(0, l - 1).reduce((n: number, x: string) => n + x.length + 1, 0) + c - 1
  const plan = rn.planRename(text, p.module, check, offset)
  const row: any = { file: f0, at, old, new: nn }
  if (!plan || 'refused' in plan) row.verdict = 'noplan'
  else { const ap = rn.applyRename(text, plan, nn); Object.assign(row, compare(check.errors.map((e: any) => ({ off: e.offset ?? 0, msg: e.message })), plan.name, nn, errs(ap.text), ap.edits)) }
  appendFileSync(outFile, JSON.stringify(row) + '\n')
}
process.exit(0)
