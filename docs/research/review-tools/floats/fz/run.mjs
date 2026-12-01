// usage: node run.mjs <seed> <root> [items]
import { genModule, emit } from './gen.mjs'
import { writeFileSync, readFileSync, mkdirSync } from 'node:fs'
import { execFileSync } from 'node:child_process'

const seed = Number(process.argv[2] ?? 1)
const root = process.argv[3]
const tag = process.argv[5] ?? root.split('/').pop()
const items = Number(process.argv[4] ?? 40)
const mod = genModule(seed, { items })
const { src, reads } = emit(mod)
const dir = process.env.OUT ?? 'out'
mkdirSync(dir, { recursive: true })
const base = `${dir}/s${seed}-${tag}`
writeFileSync(`${base}.ents`, src)
try {
  execFileSync('bun', [`${root}/packages/cli/src/cli.ts`, 'wasm', `${base}.ents`, '-o', `${base}.wasm`], { stdio: ['ignore', 'pipe', 'pipe'] })
} catch (e) {
  console.log(`seed ${seed} ${tag}: COMPILE FAILED\n${((e.stdout ?? '') + (e.stderr ?? '')).slice(0, 2000)}`)
  process.exit(2)
}
const { instance } = await WebAssembly.instantiate(readFileSync(`${base}.wasm`), {})
const X = instance.exports
// P1: an element that is annotations (also a typed def's) around a literal,
// the outer f64 and an inner f32: laid out in data as the f64 literal.
function chainP1(e) {
  const types = []
  let x = e
  for (;;) {
    if (x.k === 'grp') { x = x.e; continue }
    if (x.k === 'ann') { types.push(x.t); x = x.e; continue }
    if (x.k === 'def') { if (x.d.t) types.push(x.d.t); x = x.d.e; continue }
    break
  }
  return x.k === 'lit' && types.length >= 2 && types[0] === 'f64' && types.includes('f32')
}
const same = (a, b) => (Number.isNaN(a) && Number.isNaN(b)) || Object.is(a, b)
let bad = 0, scalarBad = 0, p1Bad = 0, p5Bad = 0
const rawBad = []
function isP5(e) { while (e.k === 'grp') e = e.e; if (e.k !== 'ann' || e.t !== 'f32') return false; let x = e.e; while (x.k === 'grp') x = x.e; return x.k !== 'lit' }
function lastLit(e) { for (;;) { if (e.k === 'grp' || e.k === 'ann') e = e.e; else if (e.k === 'def') e = e.d.e; else return e.text } }
const byExpr = new Map()
for (const r of reads) {
  let got
  if (r.call) got = X[r.call]()
  else {
    const p = X[r.mem.fn]()
    const view = new DataView(X.memory.buffer)
    got = r.mem.S === 'f32' ? view.getFloat32(p + r.mem.off, true) : view.getFloat64(p + r.mem.off, true)
  }
  if (!same(got, r.x.v) && process.env.RAW) { rawBad.push(`${r.where} :: ${r.x.text}`); continue }
  if (!same(got, r.x.v)) {
    if (r.where.startsWith('scalar data')) { scalarBad++; continue }
    if (r.mem && chainP1(r.x.e) && got === Number(lastLit(r.x.e))) { p1Bad++; continue }
    if (r.where.startsWith('repeat') && isP5(r.x.e)) { p5Bad++; continue }
    bad++
    const k = `${r.x.S} ${r.x.text}`
    if (!byExpr.has(k)) byExpr.set(k, { want: r.x.v, wrong: [] })
    byExpr.get(k).wrong.push(`${r.where}=${got}`)
  }
}
console.log(`seed ${seed} ${tag}: ${reads.length} reads, ${bad} wrong (+${scalarBad} scalar data, +${p1Bad} P1, +${p5Bad} P5)`)
for (const [k, { want, wrong }] of byExpr) console.log(`  ${k}  want ${want}  got: ${wrong.slice(0, 6).join('; ')}${wrong.length > 6 ? ` (+${wrong.length - 6})` : ''}`)
if (bad) {
  console.log('  defs: ' + mod.defs.map((d) => `${d.name}${d.t ? ':' + d.t : ''}=${JSON.stringify(d.e).length > 0 ? '' : ''}`).join(' '))
}
if (process.env.RAW) { const { writeFileSync: w } = await import('node:fs'); w(`${base}.raw`, rawBad.join('\n') + '\n') }
process.exit(bad ? 1 : 0)
