// node run3.mjs <seed> [target] [deepMax] : head, prev, main: wasm + run vs interpreter; head test
// Checkouts: HEAD, PREV and MAIN in the environment. Programs go to $OUT (default out/), named <PREFIX><seed>-<target>.ents (PREFIX default s).
import { genProgram, emit, run, rng } from './gen.mjs'
import { writeFileSync, readFileSync, existsSync, rmSync, mkdirSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
const seed = Number(process.argv[2])
const target = process.argv[3] ? Number(process.argv[3]) : undefined
const deepMax = process.argv[4] ? Number(process.argv[4]) : undefined
const prog = genProgram(seed, { target, deepMax, noEnum: !!process.env.NOENUM })
const R = rng(seed + 7)
const vals = []
const collect = (n) => { if (!n) return; if (n.arms) { for (const a of n.arms) { vals.push(a.v); collect(a.body) } collect(n.otherwise) } if (n.v !== undefined && (n.k === 'brk' || n.k === 'cont' || n.k === 'ret')) vals.push(n.v); collect(n.body); collect(n.rest) }
collect(prog.root)
for (const h of prog.helpers) for (const a of h.arms) vals.push(a.v)
const pickv = () => (R() < 0.85 && vals.length ? vals[Math.floor(R() * vals.length)] + (R() < 0.3 ? 70 * Math.floor(R() * 3) : 0) : Math.floor(R() * 300))
const inputs = []
for (let i = 0; i < 16; i++) inputs.push([pickv(), pickv(), pickv()])
const tests = inputs.map(([a, b, c]) => [a, b, c, run(prog, a, b, c)])
const src = emit(prog, { test: tests.slice(0, 5) })
mkdirSync(process.env.OUT ?? 'out', { recursive: true })
const base = `${process.env.OUT ?? 'out'}/${process.env.PREFIX ?? 's'}${seed}-${target ?? 'x'}`
writeFileSync(`${base}.ents`, src)
const roots = { head: process.env.HEAD, prev: process.env.PREV, main: process.env.MAIN }
const res = {}
for (const [tag, root] of Object.entries(roots)) {
  const out = `${base}-${tag}.wasm`
  const t0 = Date.now()
  const w = spawnSync('bun', [`${root}/packages/cli/src/cli.ts`, 'wasm', `${base}.ents`, '-o', out], { encoding: 'utf8', timeout: 60000 })
  const msg = ((w.stdout ?? '') + (w.stderr ?? '')).split('\n').filter((l) => l.trim() && l !== 'Aborted()').slice(0, 1).join(' ').slice(0, 160)
  if (w.signal) { res[tag] = `HANG(${w.signal})`; continue }
  if (w.status !== 0 || !existsSync(out)) { const m = /nests its code (\d+) deep/.exec(msg); res[tag] = m ? `LIMIT ${m[1]}` : `FAIL ${msg}`; continue }
  const { instance } = await WebAssembly.instantiate(readFileSync(out), {})
  let bad = 0
  for (const [a, b, c, want] of tests) { let got; try { got = instance.exports.run(a, b, c) >>> 0 } catch (e) { got = 'TRAP' } if (got !== want) bad++ }
  res[tag] = bad ? `${bad} WRONG` : 'ok'
  rmSync(out)
}
let tr = ''
if (res.head === 'ok') { const t = spawnSync('bun', [`${roots.head}/packages/cli/src/cli.ts`, 'test', `${base}.ents`], { encoding: 'utf8', timeout: 60000 }); tr = t.signal ? 'TEST HANG' : t.status === 0 ? 'test ok' : 'TEST FAILED' }
let flat = ''
if (res.head === 'ok' && res.prev === 'ok') {
  const wat = (r) => spawnSync('bun', [`${r}/packages/cli/src/cli.ts`, 'compile', `${base}.ents`], { encoding: 'utf8', timeout: 60000 }).stdout ?? ''
  const h = wat(roots.head), p = wat(roots.prev)
  flat = h === p ? 'same-wat' : `wat-differs flat ${(p.match(/block \$__tests/g) ?? []).length}->${(h.match(/block \$__tests/g) ?? []).length}`
}
console.log(`s${seed} t${prog.target}: head ${res.head} | prev ${res.prev} | main ${res.main} | ${tr} ${flat}`)
