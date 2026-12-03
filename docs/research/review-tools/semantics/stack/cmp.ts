// usage: bun cmp.ts <cases.txt> [levels...]   (levels default: main L1 L2 L3 L4; also B1..B4 = pre-round heads)
// Runs vp.ts on each level's checkout and prints, per case, one block: a single line when all
// levels agree, otherwise a line per group of levels with the same outcome.
import { spawnSync } from 'node:child_process'
const V = import.meta.dir
// each level's checkout: ROOT_<level>=<path> in the environment (ROOT_main, ROOT_L1 .. ROOT_L4, ROOT_W1 .. ROOT_W4, ROOT_B1 .. ROOT_B4)
const roots: Record<string, string> = Object.fromEntries(Object.entries(process.env).filter(([k]) => k.startsWith('ROOT_')).map(([k, v]) => [k.slice(5), v as string]))
const file = process.argv[2]
const levels = process.argv.slice(3).length ? process.argv.slice(3) : ['main', 'L1', 'L2', 'L3', 'L4']
const per: Record<string, any[]> = {}
for (const l of levels) {
  const r = spawnSync('timeout', ['300', 'bun', `${V}/vp.ts`, roots[l], file, '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 })
  try {
    per[l] = JSON.parse(r.stdout.trim().split('\n').pop()!)
  } catch {
    console.log(`!! ${l}: probe failed: ${(r.stderr || r.stdout).slice(0, 400)}`)
    per[l] = []
  }
}
const n = Math.max(...levels.map((l) => per[l].length))
for (let i = 0; i < n; i++) {
  const name = levels.map((l) => per[l][i]?.name).find(Boolean)
  const key = (l: string) => {
    const r = per[l][i]
    if (!r) return '(missing)'
    return [r.status + (r.note ? ` [${r.note}]` : ''), ...r.calls.map((c: string) => `    ${c}`), ...(r.tools ?? []).map((t: string) => `    !! ${t}`)].join('\n')
  }
  const groups = new Map<string, string[]>()
  for (const l of levels) {
    const k = key(l)
    groups.set(k, [...(groups.get(k) ?? []), l])
  }
  console.log(`### ${name}`)
  for (const [k, ls] of groups) console.log(`  [${ls.join(' ')}] ${k}`)
}
