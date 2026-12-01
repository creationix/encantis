// usage: node run.mjs <seed> <root> <tag> [target]
import { genProgram, emit, run, rng } from './gen.mjs'
import { writeFileSync, readFileSync, mkdirSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
const seed = Number(process.argv[2])
const root = process.argv[3]
const tag = process.argv[4] ?? 'x'
const target = process.argv[5] ? Number(process.argv[5]) : undefined
const hw = process.argv[6] ? Number(process.argv[6]) : undefined
// DEEP_CHANCE=0 gives nz2's programs (no deep sums); the default is 0.35
const prog = genProgram(seed, { target, helperWeight: hw, deepChance: process.env.DEEP_CHANCE !== undefined ? Number(process.env.DEEP_CHANCE) : undefined })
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
const dir = process.env.OUT ?? 'out'
mkdirSync(dir, { recursive: true })
const base = `${dir}/n${seed}-${tag}`
writeFileSync(`${base}.ents`, src)
let depth = 0, maxd = 0
for (const ch of src) { if ('({['.includes(ch)) { depth++; maxd = Math.max(maxd, depth) } else if (')}]'.includes(ch)) depth-- }
const cli = `${root}/packages/cli/src/cli.ts`
const t0 = Date.now()
const w = spawnSync('bun', [cli, 'wasm', `${base}.ents`, '-o', `${base}.wasm`], { encoding: 'utf8', timeout: 120000 })
const ms = Date.now() - t0
const msg = ((w.stdout ?? '') + (w.stderr ?? '')).split('\n').filter((l) => l.trim() && l !== 'Aborted()').slice(0, 3).join(' | ').slice(0, 300)
if (w.status !== 0) {
  const lim = /nests its code \d+ deep/.test(msg)
  console.log(`n${seed} ${tag}: target ${prog.target} src-depth ${maxd}: ${lim ? 'LIMIT' : 'WASM FAILED'} (${w.signal ?? w.status}, ${ms}ms) ${msg}`)
  process.exit(lim ? 3 : 2)
}
const c = spawnSync('bun', [cli, 'compile', `${base}.ents`, '-o', `${base}.wat`], { encoding: 'utf8', timeout: 120000 })
const wat = readFileSync(`${base}.wat`, 'utf8')
let d = 0, md = 0; const stack = []
for (let i = 0; i < wat.length; i++) { if (wat[i] === '(') { const m = /^(if|block|loop)\b/.exec(wat.slice(i + 1, i + 7)); if (m) { d++; md = Math.max(md, d) } stack.push(!!m) } else if (wat[i] === ')') { if (stack.pop()) d-- } }
const flat = (wat.match(/block \$__tests/g) ?? []).length
const { instance } = await WebAssembly.instantiate(readFileSync(`${base}.wasm`), {})
let bad = 0
for (const [a, b, c2, want] of tests) {
  let got
  try { got = instance.exports.run(a, b, c2) >>> 0 } catch (e) { got = 'TRAP ' + e.message }
  if (got !== want) { bad++; if (bad < 4) console.log(`  run(${a}, ${b}, ${c2}) = ${got}, want ${want}`) }
}
const t = spawnSync('bun', [cli, 'test', `${base}.ents`], { encoding: 'utf8', timeout: 120000 })
const testRes = t.signal ? `TEST ${t.signal} (timeout?)` : t.status === 0 ? 'test ok' : `TEST FAILED ${((t.stdout ?? '') + (t.stderr ?? '')).split('\n').filter((l) => /fail|error|FAIL|nests/i.test(l)).slice(0, 2).join(' | ').slice(0, 200)}`
console.log(`n${seed} ${tag}: target ${prog.target} src-depth ${maxd} wat-depth ${md} flat ${flat} ${ms}ms: ${bad ? bad + ' WRONG' : 'ok'}; ${testRes}`)
process.exit(bad || t.status !== 0 ? 1 : 0)
