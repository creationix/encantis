// usage: bun fz.ts <firstSeed> <batches> <perBatch> [levels...]
// Generative fuzz with an oracle (gen.ts). Each batch is run through vp.ts in one process per level, so no
// process holds more than a batch. For every program and level:
//   OK      -> the values must equal the oracle's            (else VALUE; "as 0.2.1" when 0.2.1 gives the same wrong value)
//   REJECT  -> the generator only writes programs the reference accepts: listed by message shape
//   INVALID / THROW -> a violation; "as 0.2.1" when 0.2.1 fails the same way
// Failing programs are saved under fz/<class>/.
import { spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { generate } from './gen.ts'
const V = import.meta.dir
// each level's checkout: ROOT_<level>=<path> in the environment (ROOT_main, ROOT_L1, ROOT_L2, ROOT_W3, ROOT_W4, ...)
const roots: Record<string, string> = Object.fromEntries(Object.entries(process.env).filter(([k]) => k.startsWith('ROOT_')).map(([k, v]) => [k.slice(5), v as string]))
const first = Number(process.argv[2] ?? 1)
const batches = Number(process.argv[3] ?? 1)
const per = Number(process.argv[4] ?? 100)
// FZ_STRICT=1: programs 0.2.1 accepts too (no implicit widening), to compare what 0.2.1 built with what the levels build
const strict = !!process.env.FZ_STRICT
const levels = process.argv.slice(5).length ? process.argv.slice(5) : ['L1', 'L2', 'W3', 'W4']
const tally: Record<string, number> = {}
const shapes = new Map<string, { n: number; example: string }>()
const bump = (k: string) => { tally[k] = (tally[k] ?? 0) + 1 }
const klass = (s: string) => s.split(' ')[0]
for (let b = 0; b < batches; b++) {
  const seed = first + b
  const { text, expected } = generate(seed, per, true, strict)
  const file = `${V}/fz/batch-${seed}.txt`
  mkdirSync(`${V}/fz`, { recursive: true })
  writeFileSync(file, text)
  const sources = new Map(text.split(/^### /m).slice(1).map((c) => { const nl = c.indexOf('\n'); return [c.slice(0, nl).trim(), c.slice(nl + 1)] as [string, string] }))
  const out: Record<string, Map<string, any>> = {}
  for (const l of ['main', ...levels]) {
    const r = spawnSync('bash', ['-c', `ulimit -v 7000000; exec timeout 600 bun ${V}/vp.ts ${roots[l]} ${file} --json`], { encoding: 'utf8', maxBuffer: 1 << 28 })
    try { out[l] = new Map(JSON.parse(r.stdout.trim().split('\n').pop()!).map((x: any) => [x.name, x])) } catch { console.log(`!! ${l} seed ${seed}: probe failed ${(r.stderr || '').slice(0, 300)}`); out[l] = new Map() }
  }
  for (const [name, exp] of Object.entries(expected)) {
    const m = out.main.get(name)
    const vals = (r: any) => (r?.calls ?? []).map((c: string) => c.slice(c.lastIndexOf(' = ') + 3))
    const mainVals = vals(m).join(' | ')
    const want = exp.join(' | ')
    bump(`main ${klass(m?.status ?? 'MISSING')}${m?.status?.startsWith('OK') ? (mainVals === want ? ' =oracle' : ' !=oracle') : ''}`)
    for (const l of levels) {
      // structs through pointers and bools in memory are the third pull request's: not expected below it
      if ((l === 'L1' || l === 'L2') && sources.get(name)!.includes('cellmem')) continue
      const r = out[l].get(name)
      const st: string = r?.status ?? 'MISSING'
      let cls = ''
      let shape = ''
      if (st.startsWith('OK')) {
        const got = vals(r).join(' | ')
        if (got === want) {
          bump(`${l} ok`)
          if (m?.status?.startsWith('OK') && mainVals !== want && l === levels[levels.length - 1]) {
            const dir = `${V}/fz/0.2.1-wrong`
            mkdirSync(dir, { recursive: true })
            writeFileSync(`${dir}/${name}.ents`, `${sources.get(name)}\n// oracle and ${l}: ${want}\n// 0.2.1:  ${mainVals}\n`)
          }
          continue
        }
        cls = got === mainVals ? 'VALUE-as-0.2.1' : m?.status?.startsWith('OK') && mainVals === want ? 'VALUE-REGRESSION' : 'VALUE-new'
        shape = cls
      } else if (st.startsWith('REJECT')) {
        cls = m?.status?.startsWith('REJECT') ? 'REJECT-as-0.2.1' : 'REJECT'
        shape = st.slice(7).split(' ;; ')[0].replace(/\d+/g, 'N').replace(/'[^']*'/g, "'X'").slice(0, 110)
      } else {
        cls = klass(st) + (klass(m?.status ?? '') === klass(st) ? '-as-0.2.1' : '-NEW')
        shape = st.replace(/\d+/g, 'N').slice(0, 110)
      }
      bump(`${l} ${cls}`)
      const key = `${l} ${cls}: ${shape}`
      const dir = `${V}/fz/${cls}`
      const path = `${dir}/${l}-${name}.ents`
      if (!shapes.has(key)) {
        mkdirSync(dir, { recursive: true })
        writeFileSync(path, `${sources.get(name)}\n// level ${l}: ${st}\n// oracle: ${want}\n// got:    ${vals(r).join(' | ')}\n// 0.2.1:  ${m?.status} ${mainVals}\n`)
        shapes.set(key, { n: 1, example: path })
      } else shapes.get(key)!.n++
    }
  }
  console.log(`batch ${seed} done: ${JSON.stringify(tally)}`)
}
console.log('--- shapes')
for (const [k, v] of [...shapes].sort((a, b) => b[1].n - a[1].n)) console.log(`${String(v.n).padStart(5)}  ${k}\n       ${v.example}`)
