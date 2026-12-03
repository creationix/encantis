// bun cmp.ts <file.ents> : runs probe.ts on main and on the branch, prints each
// call whose result differs between them or between the builds of one of them.
import { spawnSync } from 'node:child_process'
const file = process.argv[2]
// MAIN and BRANCH in the environment: the two encantis checkouts to compare
const H = `${import.meta.dir}/probe.ts`
const run = (wt: string) => {
  const p = spawnSync('timeout', ['120', 'bun', H, wt, file], { encoding: 'utf8', env: process.env })
  if (p.status !== 0) return { error: `exit ${p.status}: ${p.stderr.slice(-2000)}` }
  return JSON.parse(p.stdout)
}
const main = run(process.env.MAIN ?? '')
const br = run(process.env.BRANCH ?? '.')
if (main.error || br.error) { console.log('main:', main.error ?? 'ok', '\nbranch:', br.error ?? 'ok') }
const modes = Object.keys(br.debug ? br : main)
const keys = Object.keys((br.debug ?? main.debug) ?? {})
let diffs = 0
for (const k of keys) {
  const vals = modes.flatMap(m => [main[m]?.[k], br[m]?.[k]].map(v => JSON.stringify(v)))
  const mainVals = modes.map(m => JSON.stringify(main[m]?.[k]))
  const brVals = modes.map(m => JSON.stringify(br[m]?.[k]))
  const same = new Set(vals).size === 1
  if (process.env.ALL || !same) {
    diffs += same ? 0 : 1
    const fmt = (vs: string[]) => new Set(vs).size === 1 ? vs[0] : modes.map((m, i) => `${m}=${vs[i]}`).join(' ')
    console.log(`${same ? '  ' : '!!'} ${k}: main ${fmt(mainVals)} | branch ${fmt(brVals)}`)
  }
}
console.log(`${keys.length} calls, ${diffs} differ`)
