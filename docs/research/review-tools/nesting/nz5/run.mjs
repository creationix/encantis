// node run.mjs seed [target] : head, prev and main: compile, run vs interpreter; head test
// Checkouts: HEAD, PREV and MAIN in the environment (TAGS=head,prev to skip one). Programs go to $OUT (default out/).
import { genProgram, emit, run, rng } from './gen.mjs'
import { writeFileSync, readFileSync, existsSync, rmSync, mkdirSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
const seed = Number(process.argv[2])
const target = process.argv[3] ? Number(process.argv[3]) : undefined
const prog = genProgram(seed, { target })
const R = rng(seed + 11)
const inputs = []
for (let i = 0; i < 24; i++) inputs.push([Math.floor(R() * 95), Math.floor(R() * 95), Math.floor(R() * 95)])
const tests = inputs.map(([a, b, c]) => [a, b, c, run(prog, a, b, c)])
const src = emit(prog, tests.slice(0, 6))
mkdirSync(process.env.OUT ?? 'out', { recursive: true })
const base = `${process.env.OUT ?? 'out'}/c${seed}`
writeFileSync(`${base}.ents`, src)
const roots = { head: process.env.HEAD, main: process.env.MAIN, prev: process.env.PREV }
function build(tag) {
  const out = `${base}-${tag}.wasm`
  const w = spawnSync('bun', [`${roots[tag]}/packages/cli/src/cli.ts`, 'wasm', `${base}.ents`, '-o', out], { encoding: 'utf8', timeout: 60000 })
  const msg = ((w.stdout ?? '') + (w.stderr ?? '')).split('\n').filter((l) => l.trim() && l !== 'Aborted()').slice(0, 1).join(' ').slice(0, 140)
  if (w.signal) return `HANG`
  if (w.status !== 0 || !existsSync(out)) { const m = /nests its code (\d+) deep/.exec(msg); return m ? `LIMIT ${m[1]}` : `FAIL ${msg}` }
  return { out }
}
async function runs(out) {
  const { instance } = await WebAssembly.instantiate(readFileSync(out), {})
  let bad = 0
  for (const [a, b, c, want] of tests) { let got; try { got = instance.exports.run(a, b, c) >>> 0 } catch (e) { got = 'TRAP' } if (got !== want) bad++ }
  rmSync(out)
  return bad ? `${bad} WRONG` : 'ok'
}
const res = {}
for (const tag of (process.env.TAGS ?? 'head,prev,main').split(',')) { const b = build(tag); res[tag] = typeof b === 'string' ? b : await runs(b.out) }
let tr = ''
if (res.head === 'ok') { const t = spawnSync('bun', [`${roots.head}/packages/cli/src/cli.ts`, 'test', `${base}.ents`], { encoding: 'utf8', timeout: 60000 }); tr = t.signal ? 'TEST HANG' : t.status === 0 ? 'test ok' : 'TEST FAILED ' + ((t.stdout ?? '') + (t.stderr ?? '')).split('\n').filter((l) => /fail|nests|error/i.test(l)).slice(0, 1).join('').slice(0, 120) }
console.log(`c${seed} t${prog.target}: head ${res.head ?? '-'} | prev ${res.prev ?? '-'} | main ${res.main ?? '-'} | ${tr}`)
