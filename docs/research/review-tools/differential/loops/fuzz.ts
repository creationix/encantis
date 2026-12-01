// bun fuzz.ts <seed> <count> : random loop nests compiled by main and by the
// branch (debug and release), each run on the same arguments. No body assigns
// an index 2^31 or more and no walk leaves memory, so every result must agree.
import { spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'

let seed = Number(process.argv[2] ?? 1)
const count = Number(process.argv[3] ?? 20)
const rnd = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x80000000 }
const pick = <T>(xs: T[]): T => xs[Math.floor(rnd() * xs.length)]
const DIR = process.env.OUT ?? 'fuzz'
mkdirSync(DIR, { recursive: true })

const HEADER = `export "mem" memory 1
global fuel: u32 = 0
global log: u32 = 0
func note(d: u32) { log = log * 7 + d }
type Spot = (c: i32, di: u16, room: u8)
data a8: *[5]u8 = [1, 2, 3, 250, 7]
data a32 = mut [10:u32, 20, 30, 40]
data one: *[1]u16 = [9]
data none: *[0]u32 = []
data spots: *[3]Spot = [Spot(1, 2, 3), Spot(-4, 65535, 255), Spot(7, 8, 9)]
data grid: *[2][3]u8 = [[1, 2, 3], [4, 5, 6]]
data words: *[3][]u8 = ["ab", "", "xyz"]
`

let depth = 0
let vars: string[] = []
function val(): string {
  const v = pick([...vars, ...vars, 'h', '3', 'log', 'fuel'])
  return v
}
function cond(): string {
  return pick([`${val()} == ${pick(['0', '1', '2', '3', '5'])}`, `${val()} > ${pick(['1', '4', '20'])}`, `(${val()} & 1) == 1`])
}
function stmts(n: number, loopVars: { name: string; kind: 'count' | 'index' | 'value' | 'ranged' }[]): string[] {
  const out: string[] = []
  for (let k = 0; k < n; k++) {
    const r = rnd()
    if (r < 0.3) out.push(`h = h * 31 + ${val()}`)
    else if (r < 0.38 && depth > 0) out.push(`continue when ${cond()}`)
    else if (r < 0.46 && depth > 0) out.push(`break when ${cond()}`)
    else if (r < 0.52) out.push(`return when ${cond()}`)
    else if (r < 0.6) out.push(`defer note(${val()})`)
    else if (r < 0.7 && loopVars.length) {
      const lv = pick(loopVars)
      if (lv.kind === 'value' || lv.kind === 'ranged') continue
      const to = pick(['0', '1', '2', '3', '7', '100', `${lv.name} + 2`])
      out.push(`if ${cond()} { ${lv.name} = ${to} }`)
    } else if (r < 0.8 && depth < 3) out.push(...loop(loopVars))
    else if (r < 0.85) out.push(`if ${cond()} {`, ...stmts(2, loopVars), `}`)
    else out.push(`note(${val()})`)
  }
  return out
}
let uniq = 0
function loop(outer: { name: string; kind: 'count' | 'index' | 'value' | 'ranged' }[]): string[] {
  depth++
  const i = `i${uniq++}`, x = `x${uniq++}`
  const r = rnd()
  let head: string
  let lv: { name: string; kind: 'count' | 'index' | 'value' | 'ranged' }[]
  let extra: string[] = []
  if (r < 0.45) {
    const count = pick(['0', '1', '3', '-3', 'n', 'm', 'n + 1', 'm - 2', 'k', 'a8.len', 's.len', 'one.len', 'none.len', '(m as u32) & 3'])
    head = `for ${i} in ${count} {`
    lv = [{ name: i, kind: /^(-?\d+|a8\.len|one\.len|none\.len)$/.test(count) ? 'ranged' : 'count' }]
  } else {
    const it = pick(['a8', 'a32', 'one', 'none', 'spots', 'grid', 'words', 's', 's[1..] ?? s', 'a32[1..3]', 'a8[0..0]'])
    const withIndex = rnd() < 0.6
    head = withIndex ? `for ${i}, ${x} in ${it} {` : `for ${x} in ${it} {`
    lv = withIndex ? [{ name: i, kind: 'index' }, { name: x, kind: 'value' }] : [{ name: x, kind: 'value' }]
    const xv = it === 'spots' ? `(${x}.c as u32) + ${x}.room` : it === 'grid' ? `${x}[0] + ${x}.len` : it === 'words' ? `${x}.len` : `${x} as u32`
    extra = [`h = h * 31 + ${xv}`]
  }
  const saved = vars
  vars = [...vars, ...lv.filter(v => v.kind !== 'value').map(v => v.name)]
  const body = [`fuel += 1`, `return when fuel > 400`, ...extra, ...stmts(1 + Math.floor(rnd() * 4), [...outer, ...lv])]
  vars = saved
  depth--
  return [head, ...body, '}']
}

const files: string[] = []
for (let f = 0; f < count; f++) {
  const funcs: string[] = []
  const calls: string[] = []
  for (let g = 0; g < 4; g++) {
    vars = ['n', 'k']
    depth = 0
    const body = stmts(2 + Math.floor(rnd() * 3), [])
    // Make sure there is at least one loop.
    body.push(...loop([]))
    funcs.push(`export func f${g}(n: u32, m: i32, s: []u32) -> (h: u32) {
  let k: u32 = n * 2
  log = 0
  fuel = 0
  ${body.join('\n  ')}
  h = h * 31 + log
}
export func r${g}(n: u32, m: i32, lo: u32) -> u32 {
  let all: []u32 = a32
  let s = all[lo..] ?? all
  return f${g}(n, m, s) * 7 + log
}`)
    for (const args of ['0, 0, 0', '1, -1, 1', '3, 2, 0', '5, -5, 2', '2, 7, 3', '4, 4, 4'])
      calls.push(`// call: r${g}(${args})`)
  }
  const src = `${HEADER}\n${funcs.join('\n')}\n${calls.join('\n')}\n`
  const path = `${DIR}/f${process.argv[2]}_${f}.ents`
  writeFileSync(path, src)
  files.push(path)
}
let bad = 0, errors = 0
for (const path of files) {
  const p = spawnSync('bun', [`${import.meta.dir}/cmp.ts`, path], { encoding: 'utf8' })
  const lines = p.stdout.trim().split('\n')
  const last = lines[lines.length - 1]
  if (/^main:|^branch:/.test(p.stdout) || p.status !== 0) { errors++; console.log(path, 'ERROR', p.stdout.slice(0, 600), p.stderr.slice(0, 300)); continue }
  if (!/ 0 differ/.test(last)) { bad++; console.log(path, '\n', p.stdout) }
}
console.log(`${files.length} files, ${bad} with differences, ${errors} errors`)
