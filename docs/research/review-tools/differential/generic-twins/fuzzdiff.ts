// usage: bun fuzzdiff.ts <rounds> <twin.h.ents>...
// Random small edits of HAND-WRITTEN sources (no generics): the stack-top compiler and the merged compiler must agree
// on everything: parse result, the list of errors (offset and text), the warnings, the WAT, or the exception text.
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { expand } from './tw.ts'
// ENC_BASE and ENC_HEAD in the environment: the stack-top and the merged encantis checkouts
const roots = { base: process.env.ENC_BASE ?? '', merged: process.env.ENC_HEAD ?? '.' }
const c: Record<string, any> = {}
for (const [k, root] of Object.entries(roots)) c[k] = { parse: (await import(`${root}/packages/compiler/parser.ts`)).parse, check: (await import(`${root}/packages/compiler/checker.ts`)).typecheck, gen: (await import(`${root}/packages/compiler/codegen.ts`)).moduleToWat, meta: (await import(`${root}/packages/compiler/meta.ts`)).buildMeta }
const rounds = Number(process.argv[2])
let seed = 987654321
const rnd = (n: number) => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed % n }
const TYPES = ['u8', 'u16', 'u32', 'u64', 'i8', 'i32', 'i64', 'f32', 'f64', 'bool', 'Pt', '[]u8', '*u32', '(u8, u64)']
function outcome(k: string, src: string): string {
  let p: any
  try { p = c[k].parse(src) } catch (e: any) { return 'PARSE THROW' }
  if (p.errors?.length || !p.module) return 'PARSE ERROR ' + (p.errors?.[0]?.message ?? '').split('\n')[0]
  let r: any
  try { r = c[k].check(p.module, { source: src }) } catch (e: any) { return 'CHECK THROW ' + String(e.message).split('\n')[0] }
  let out = 'errors: ' + r.errors.map((e: any) => `${e.offset}:${e.message}`).join(' | ') + '\nwarnings: ' + r.warnings.map((e: any) => `${e.offset}:${e.message}`).join(' | ')
  try { out += '\nmeta: ' + JSON.stringify(c[k].meta(p.module, src)).length } catch (e: any) { out += '\nMETA THROW ' + String(e.message).split('\n')[0] }
  if (r.errors.length) return out
  try { const r2 = c[k].check(p.module, { includeTests: false }); if (!r2.errors.length) out += '\n' + c[k].gen(p.module, r2) } catch (e: any) { out += '\nCODEGEN THROW ' + String(e.message).split('\n')[0] }
  return out
}
let n = 0, same = 0, withErrors = 0, compiled = 0
const classes = new Map<string, number>()
const examples = new Map<string, string>()
mkdirSync('fuzzdiff-out', { recursive: true })
for (const file of process.argv.slice(3)) {
  const orig = expand(readFileSync(file, 'utf8')).split('\n').filter((l) => !l.startsWith('//')).join('\n')
  for (let r = 0; r < rounds; r++) {
    let src = orig
    for (let edits = 1 + rnd(3); edits > 0; edits--) {
      const idents = [...src.matchAll(/[A-Za-z_][A-Za-z0-9_]*/g)]
      const kind = rnd(6)
      if (kind === 0 && idents.length > 2) { const a = idents[rnd(idents.length)], b = idents[rnd(idents.length)]; if (a.index! < b.index!) src = src.slice(0, a.index!) + b[0] + src.slice(a.index! + a[0].length, b.index!) + a[0] + src.slice(b.index! + b[0].length) }
      else if (kind === 1) { const args = [...src.matchAll(/, [^,()\n]+(?=[,)])/g)]; if (args.length) { const a = args[rnd(args.length)]; src = src.slice(0, a.index!) + src.slice(a.index! + a[0].length) } }
      else if (kind === 2) { const ts = [...src.matchAll(/\b(u8|u16|u32|u64|i32|i64|f32|f64|bool|Pt)\b/g)]; if (ts.length) { const a = ts[rnd(ts.length)]; src = src.slice(0, a.index!) + TYPES[rnd(TYPES.length)] + src.slice(a.index! + a[0].length) } }
      else if (kind === 3) { const lines = src.split('\n'); lines.splice(rnd(lines.length), 1); src = lines.join('\n') }
      else if (kind === 4) { const calls = [...src.matchAll(/[a-z_][a-z0-9_]*\([^()\n]*\)/g)]; if (calls.length) { const a = calls[rnd(calls.length)], b = calls[rnd(calls.length)]; src = src.slice(0, a.index!) + b[0] + src.slice(a.index! + a[0].length) } }
      else { const ops = [...src.matchAll(/ (\+|-|\*|<|>|==|\+=) /g)]; const OPS = ['+', '-', '*', '<', '>', '==', '&', '<<', '&&', '%']; if (ops.length) { const a = ops[rnd(ops.length)]; src = src.slice(0, a.index!) + ` ${OPS[rnd(OPS.length)]} ` + src.slice(a.index! + a[0].length) } }
    }
    const a = outcome('base', src), b = outcome('merged', src)
    if (a.startsWith('PARSE ERROR') && b.startsWith('PARSE ERROR')) continue
    n++
    if (a.startsWith('errors: ') && !a.startsWith('errors: \n')) withErrors++
    if (a.includes('(module')) compiled++
    if (a === b) { same++; continue }
    const la = a.split('\n'), lb = b.split('\n')
    const at = la.findIndex((l, i) => l !== lb[i])
    if ((la[at] ?? '').startsWith('errors: ') && (lb[at] ?? '').startsWith('errors: ')) {
      const ea = la[at].slice(8).split(' | '), eb = lb[at].slice(8).split(' | ')
      const onlyA = ea.filter((x) => !eb.includes(x)), onlyB = eb.filter((x) => !ea.includes(x))
      const dupA = ea.length - new Set(ea).size, dupB = eb.length - new Set(eb).size
      const shape = (xs: string[]) => [...new Set(xs.map((x) => x.replace(/^\d+:/, '').replace(/'[^']*'/g, "'X'").replace(/ — did you mean.*/, '')))].sort().join(' ; ')
      const key = `only stack top: [${shape(onlyA)}]  only merged: [${shape(onlyB)}]  duplicates stack top ${dupA > 0 ? 'yes' : 'no'}, merged ${dupB > 0 ? 'yes' : 'no'}`
      classes.set(key, (classes.get(key) ?? 0) + 1)
      if (!examples.has(key)) examples.set(key, `fuzzdiff-out/d${n}.ents`)
    } else {
      const key = `OTHER: stack top "${(la[at] ?? '(none)').slice(0, 120)}" merged "${(lb[at] ?? '(none)').slice(0, 120)}"`
      classes.set(key, (classes.get(key) ?? 0) + 1)
      if (!examples.has(key)) examples.set(key, `fuzzdiff-out/d${n}.ents`)
    }
    writeFileSync(`fuzzdiff-out/d${n}.ents`, src)
  }
}
for (const [k, v] of [...classes].sort((x, y) => y[1] - x[1])) console.log(`${v} x ${k}   e.g. ${examples.get(k)}`)
console.log(`${n} programs that parse: ${same} identical in every respect (${withErrors} with errors, ${compiled} compiled), ${n - same} differing`)
