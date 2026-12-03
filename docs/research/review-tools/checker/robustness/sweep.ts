// usage: bun sweep.ts <compilerRoot> <rounds> <seed> <outDir> <file.ents>...
// Ill-typed (and still well-typed) variants of real sources, after the level-4 verifier's fuzz.ts:
// random small edits; whatever still parses must check without throwing; buildMeta and every
// query (hover, definition, references, rename, signature, symbols) must not throw on it,
// rejected or not; what checks without errors must compile without throwing and validate.
// Each distinct failure is printed once and its source saved in <outDir>.
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { resolve } from 'node:path'
const root = resolve(process.argv[2])
const rounds = Number(process.argv[3])
let seed = Number(process.argv[4]) >>> 0
const outDir = resolve(process.argv[5])
const { parse } = await import(`${root}/packages/compiler/parser.ts`)
const { typecheck } = await import(`${root}/packages/compiler/checker.ts`)
const { moduleToWat } = await import(`${root}/packages/compiler/codegen.ts`)
const { buildMeta } = await import(`${root}/packages/compiler/meta.ts`)
const q = await import(`${root}/packages/compiler/queries.ts`)
const wabt = (await import(`${root}/node_modules/wabt/index.js`)).default
const w = await wabt()
const rnd = (n: number) => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed % n }
const TYPES = ['u8', 'u16', 'u32', 'u64', 'i8', 'i32', 'i64', 'f32', 'f64', 'bool', '[]u8', '[]u32', '*u32', '[*]u8', '(u8, u64)', '*[4]u8', '[][]u8', 'u128']
const VALUES = ['"str"', '1.5', '0', '-1', 'true', '[1, 2]', '(1, 2)', '300', '"ab":[]u8', '[0:u8; 4]', 'x"0102"', '4000000000000']
const seen = new Map<string, string>()
let parsed = 0, clean = 0, built = 0
const report = (kind: string, msg: string, src: string) => {
  const key = kind + ': ' + msg.replace(/\d+/g, 'N').slice(0, 160)
  if (!seen.has(key)) { seen.set(key, src); console.log(`${kind}: ${msg.slice(0, 240)}`) }
}
const first = (e: any) => String(e?.message ?? e).split('\n')[0] + ' @ ' + (String(e?.stack ?? '').split('\n').find((l) => l.includes('packages/compiler'))?.trim().replace(root, '') ?? '')
for (const file of process.argv.slice(6)) {
  const orig = readFileSync(file, 'utf8')
  for (let r = 0; r < rounds; r++) {
    let src = orig
    for (let edits = 1 + rnd(3); edits > 0; edits--) {
      const kind = rnd(9)
      const pick = (re: RegExp) => { const ms = [...src.matchAll(re)]; return ms.length ? ms[rnd(ms.length)] : null }
      const put = (m: RegExpMatchArray, text: string) => { src = src.slice(0, m.index!) + text + src.slice(m.index! + m[0].length) }
      if (kind === 0) { const a = pick(/[A-Za-z_][A-Za-z0-9_]*/g), b = pick(/[A-Za-z_][A-Za-z0-9_]*/g); if (a && b && a.index! < b.index!) { src = src.slice(0, a.index!) + b[0] + src.slice(a.index! + a[0].length, b.index!) + a[0] + src.slice(b.index! + b[0].length) } }
      else if (kind === 1) { const a = pick(/, [^,()\n]+(?=[,)])/g); if (a) put(a, '') }
      else if (kind === 2) { const a = pick(/\b(u8|u16|u32|u64|i8|i16|i32|i64|f32|f64|bool)\b/g); if (a) put(a, TYPES[rnd(TYPES.length)]) }
      else if (kind === 3) { const lines = src.split('\n'); lines.splice(rnd(lines.length), 1); src = lines.join('\n') }
      else if (kind === 4) { const a = pick(/[a-z_][a-z0-9_-]*\([^()\n]*\)/g), b = pick(/[a-z_][a-z0-9_-]*\([^()\n]*\)/g); if (a && b) put(a, b[0]) }
      else if (kind === 5) { const a = pick(/ (\+|-|\*|<|>|==|\+=|=) /g); const OPS = ['+', '-', '*', '<', '>', '==', '&', '<<', '&&', '%', '=', '+=']; if (a) put(a, ` ${OPS[rnd(OPS.length)]} `) }
      else if (kind === 6) { const a = pick(/\b(0x[0-9a-fA-F]+|\d+(\.\d+)?)\b/g); if (a) put(a, VALUES[rnd(VALUES.length)]) }
      else if (kind === 7) { const a = pick(/"[^"\n]*"/g); if (a) put(a, VALUES[rnd(VALUES.length)]) }
      else { const a = pick(/\.[a-z_][a-z0-9_]*\b/g); const M = ['.len', '.ptr', '.*', '.u32', '.0', '.x', '.u8[0]', '']; if (a) put(a, M[rnd(M.length)]) }
    }
    let p: any
    try { p = parse(src) } catch (e: any) { report('PARSE THROW', first(e), src); continue }
    if (p.errors?.length || !p.module) continue
    parsed++
    let c: any
    try { c = typecheck(p.module, { source: src }) } catch (e: any) { report('CHECK THROW', first(e), src); continue }
    const state = c.errors.length ? 'rejected' : 'accepted'
    try { buildMeta(p.module, src) } catch (e: any) { report(`META THROW (${state})`, first(e), src) }
    try {
      q.documentSymbols(src, p.module, c)
      for (let o = 0; o < src.length; o += 5) { q.hover(src, p.module, c, o); q.gotoDefinition(src, p.module, c, o); q.signatureHelp(src, p.module, c, o); q.findReferences(src, p.module, c, o); q.rename(src, p.module, c, o) }
    } catch (e: any) { report(`QUERY THROW (${state})`, first(e), src) }
    if (c.errors.length) continue
    clean++
    const c2 = typecheck(p.module, { includeTests: false })
    if (c2.errors.length) continue
    let wat: string
    try { wat = moduleToWat(p.module, c2) } catch (e: any) { report('CODEGEN THROW', first(e).replace(/offset \d+/, 'offset N'), src); continue }
    try { const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true }); try { m.validate(); built++ } finally { m.destroy() } }
    catch (e: any) { report('INVALID WASM', String(e.message).split('\n').slice(1, 3).join(' / ').replace(/x\.wat:\d+:\d+/, 'x.wat'), src) }
  }
}
console.log(`parsed ${parsed}, accepted ${clean}, valid wasm ${built}; distinct failures ${seen.size}`)
mkdirSync(outDir, { recursive: true })
let i = 0
for (const [k, src] of seen) writeFileSync(`${outDir}/f${i++}.txt`, `### ${k.replace(/\n/g, ' ')}\n${src}\n`)
