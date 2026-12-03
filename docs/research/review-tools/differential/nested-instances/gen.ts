// bun gen.ts <seed> <outdir>: a random program of modules sharing site-dependent instances
import { mkdirSync, writeFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
const seed = Number(process.argv[2])
const out = process.argv[3]
let s = seed * 2654435761 % 4294967296 || 1
const rnd = () => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s / 4294967296 }
const pick = <T>(xs: T[]): T => xs[Math.floor(rnd() * xs.length)]
const chance = (p: number) => rnd() < p
rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })
const files: Record<string, string> = {}
// Generic modules
const gens: Record<string, { file: string; base: number; extra: string }> = {
  s1: { file: 'g', base: 0x101, extra: 'tick(x)' },
  s2: { file: 'g', base: 0x102, extra: 's1(T, x)[1] + 1' },
  s3: { file: 'g', base: 0x103, extra: 's2(T, x)[1] + 1' },
  p1: { file: 'g', base: 0x104, extra: '7' },
  p2: { file: 'g', base: 0x105, extra: 's1(T, x)[1] + p1(T, x)[1]' },
  q: { file: 'h', base: 0x201, extra: 's1(T, x)[1] + 2' },
  r: { file: 'h', base: 0x202, extra: 'q(T, x)[1] + p1(T, x)[1]' },
  nest: { file: 'g', base: 0x301, extra: '' },
}
const apfSig = `func apf(comptime f: () -> u32, x: u32) -> *mut [2]u32`
const apfBody = `export ${apfSig} {\n  let c = &mut [0x401:u32, 0]\n  c[1] = f() + tick(x)\n  return c\n}\n`
const nestBody = `export ${'func nest(comptime T: type, x: u32) -> *mut [2]u32'} {\n  func helper(k: u32) -> *mut [2]u32 {\n    let c = &mut [0x301:u32, 0]\n    c[1] = tick(k) + 3\n    return c\n  }\n  return helper(x)\n}\n`
const sig = (n: string) => `func ${n}(comptime T: type, x: u32) -> *mut [2]u32`
const body = (n: string) => n === 'nest' ? nestBody : `export ${sig(n)} {\n  let c = &mut [${gens[n].base}:u32, 0]\n  c[1] = ${gens[n].extra}\n  return c\n}\n`
files['g.ents'] = `data gdata = "generic module g"\nexport func gd() -> u32 => gdata[0] as u32\n` + ['s1', 's2', 's3', 'p1', 'p2', 'nest'].map(body).join('') + apfBody
files['h.ents'] = `import "./g" (\n  "s1" ${sig('s1')}\n  "p1" ${sig('p1')}\n)\ndata hdata = "generic module h"\n` + ['q', 'r'].map(body).join('')
files['t.ents'] = `export func tick(x: u32) -> u32 => x + 1000\nexport func five() -> u32 => 5\n`
files['tu.ents'] = `export func tick(x: u32) -> u32 => x + 2000\nexport func five() -> u32 => 5\n`
const types = ['u8', 'u16', 'u32', 'u64', 'i8']
// Expected tick value per site kind
const nMods = 2 + Math.floor(rnd() * 5)
const nTestOnly = Math.floor(rnd() * 3)
type Mod = { name: string; tick: number; tickSrc: string; asks: { gen: string; T: string; how?: string }[]; imports: string[]; testOnly: boolean; dir: string }
const mods: Mod[] = []
const sameNamed = chance(0.4)
for (let i = 0; i < nMods + nTestOnly; i++) {
  const testOnly = i >= nMods
  const kind = pick(['t', 'tu', 'own', 't'])
  const tick = kind === 't' ? 1000 : kind === 'tu' ? 2000 : 100 * (i + 1)
  const asks = Array.from({ length: 1 + Math.floor(rnd() * 3) }, () => ({ gen: pick([...Object.keys(gens), 'apf', 'apf']), T: pick(types), how: pick(['plain', 'plain', 'nested', 'five', 'capture']) }))
  const dir = sameNamed && chance(0.6) ? `d${i}` : ''
  const name = dir ? 'm' : `m${i}`
  mods.push({ name, tick, tickSrc: kind, asks, imports: [], testOnly, dir })
}
const zs: Mod[] = []
for (let i = 0; i < Math.floor(rnd() * 3); i++) {
  const kind = pick(['t', 'tu', 'own'])
  const tick = kind === 't' ? 1000 : kind === 'tu' ? 2000 : 7000 + 100 * i
  zs.push({ name: `z${i}`, tick, tickSrc: kind, asks: Array.from({ length: 1 + Math.floor(rnd() * 2) }, () => ({ gen: pick([...Object.keys(gens), 'apf']), T: pick(types), how: pick(['plain', 'nested', 'five', 'capture']) })), imports: [], testOnly: true, dir: '' })
}
const pathOf = (m: Mod) => (m.dir ? `${m.dir}/${m.name}` : m.name)
const idOf = (m: Mod) => mods.indexOf(m)
// Module i may import earlier modules of the same kind (program modules import program modules)
for (const m of mods) {
  const i = idOf(m)
  for (let j = 0; j < i; j++) if (chance(0.25) && (m.testOnly || !mods[j].testOnly)) m.imports.push(pathOf(mods[j]))
}
const expect = (gen: string, tick: number, how = 'plain'): number => {
  const t = tick + 1
  if (gen === 'apf') return 0x401 * 100000 + t + (how === 'capture' ? 6 : 5)
  if (gen === 'nest') return 0x301 * 100000 + t + 3
  const v: Record<string, number> = { s1: t, s2: t + 1, s3: t + 2, p1: 7, p2: t + 7, q: t + 2, r: t + 2 + 7 }
  return gens[gen].base * 100000 + v[gen]
}
const rel = (from: Mod, to: string) => {
  const up = from.dir ? '../' : './'
  return up + to
}
const genImport = (m: Mod | null, used: Set<string>) => {
  const byFile: Record<string, string[]> = {}
  for (const g of used) (byFile[g === 'apf' ? 'g' : gens[g].file] ??= []).push(g)
  const up = m?.dir ? '../' : './'
  return Object.entries(byFile).map(([f, gs]) => `import "${up}${f}" (\n${gs.map((g) => `  "${g}" ${g === 'apf' ? apfSig : sig(g)}`).join('\n')}\n)\n`).join('')
}
// How a module asks: the call, and declarations it needs around it
const callOf = (a: { gen: string; T: string; how?: string }) => (a.gen === 'apf' ? `apf(${a.how === 'capture' ? 'nf' : 'fv'}, 1)` : `${a.gen}(${a.T}, 1)`)
const askFn = (name: string, a: { gen: string; T: string; how?: string }, expr: (call: string) => string) => {
  if (a.gen === 'apf' && a.how === 'capture') return `export func ${name}() -> u32 {\n  let y: u32 = 6\n  func nf() -> u32 => y\n  return ${expr(callOf(a))}\n}\n`
  if (a.how === 'nested') return `export func ${name}() -> u32 {\n  func inner() -> u32 => ${expr(callOf(a))}\n  return inner()\n}\n`
  return `export func ${name}() -> u32 => ${expr(callOf(a))}\n`
}
const modSource = (m: Mod, i: number, extraTop: string) => {
  const used = new Set(m.asks.map((a) => a.gen))
  let src = genImport(m, used)
  if (m.tickSrc === 't' || m.tickSrc === 'tu') src += `import "${rel(m, m.tickSrc)}" "tick" func tick(x: u32) -> u32\n`
  else src += `func tick(x: u32) -> u32 => x + ${m.tick}\n`
  src += `data own${i} = "module ${i} data"\n`
  if (m.asks.some((a) => a.gen === 'apf' && a.how !== 'capture')) {
    if (m.tickSrc === 't' || m.tickSrc === 'tu') src += `import "${rel(m, m.tickSrc)}" "five" func fv() -> u32\n`
    else src += `func fv() -> u32 => 5\n`
  }
  m.asks.forEach((a, k) => {
    src += askFn(`a${k}`, a, (c) => `${c} as u32`)
    src += askFn(`v${k}`, a, (c) => `${c}[0] * 100000 + ${c}[1]`)
  })
  return extraTop + src
}
zs.forEach((z, k) => { files[`${z.name}.ents`] = modSource(z, 900 + k, '') })
for (const m of mods) {
  const i = idOf(m)
  const used = new Set(m.asks.map((a) => a.gen))
  let src = genImport(m, used)
  if (m.tickSrc === 't' || m.tickSrc === 'tu') src += `import "${rel(m, m.tickSrc)}" "tick" func tick(x: u32) -> u32\n`
  else src += `func tick(x: u32) -> u32 => x + ${m.tick}\n`
  for (const imp of m.imports) src += `import "${rel(m, imp)}" "id" func id${mods.findIndex((o) => pathOf(o) === imp)}() -> u32\n`
  src += `data own${i} = "module ${i} data"\n`
  src += `export func id() -> u32 => own${i}[0] as u32\n`
  if (m.asks.some((a) => a.gen === 'apf' && a.how !== 'capture')) {
    if (m.tickSrc === 't' || m.tickSrc === 'tu') src += `import "${rel(m, m.tickSrc)}" "five" func fv() -> u32\n`
    else src += `func fv() -> u32 => 5\n`
  }
  m.asks.forEach((a, k) => {
    src += askFn(`a${k}`, a, (c) => `${c} as u32`)
    src += askFn(`v${k}`, a, (c) => `${c}[0] * 100000 + ${c}[1]`)
  })
  // An own test that asks first for something
  if (chance(0.5)) {
    const g = pick(Object.keys(gens)); const T = pick(types)
    const extra = used.has(g) ? '' : `  import "${m.dir ? '../' : './'}${gens[g].file}" "${g}" ${sig(g)}\n`
    let zimp = ''
    const z = zs.length && chance(0.7) ? pick(zs) : null
    if (z) {
      zimp = `  import "${m.dir ? '../' : './'}${z.name}" (\n${z.asks.map((_, j) => `    "v${j}" func zv${j}() -> u32`).join('\n')}\n  )\n`
      z.asks.forEach((a, j) => { zimp += `  assert zv${j}() == ${expect(a.gen, z.tick, a.how)}\n` })
    }
    const top = `test "own test of ${i}" {\n${extra}${zimp}  assert ${g}(${T}, 1)[1] == ${expect(g, m.tick) % 100000}\n}\n`
    src = top + src
  }
  files[`${pathOf(m)}.ents`] = src
}
// main
const prog = mods.filter((m) => !m.testOnly)
const testOnly = mods.filter((m) => m.testOnly)
const mainTick = pick([1000, 2000, 50])
let main = ''
const mainAsks = Array.from({ length: Math.floor(rnd() * 3) }, () => ({ gen: pick(Object.keys(gens)), T: pick(types) }))
const importOf = (m: Mod, k: number, prefix: string) => `import "./${pathOf(m)}" (\n${m.asks.map((_, j) => `  "a${j}" func ${prefix}a${k}_${j}() -> u32\n  "v${j}" func ${prefix}v${k}_${j}() -> u32`).join('\n')}\n)\n`
const testOf = (title: string, ms: Mod[], prefix: string, direct: { gen: string; T: string }[]) => {
  let t = `test "${title}" {\n`
  for (const m of ms) t += importOf(m, idOf(m), prefix).replace(/^/gm, '  ')
  for (const m of ms) m.asks.forEach((a, j) => { t += `  assert ${prefix}v${idOf(m)}_${j}() == ${expect(a.gen, m.tick, a.how)}\n` })
  for (const a of direct) t += `  assert ${a.gen}(${a.T}, 1)[1] == ${expect(a.gen, mainTick) % 100000}\n`
  return t + '}\n'
}
const allUsed = new Set([...mainAsks.map((a) => a.gen)])
const testDirect = Array.from({ length: Math.floor(rnd() * 3) }, () => ({ gen: pick(Object.keys(gens)), T: pick(types) }))
for (const a of testDirect) allUsed.add(a.gen)
// Tests above the imports
const aboveMods = [...testOnly.filter(() => chance(0.7)), ...prog.filter(() => chance(0.3))]
const aboveDirect = testDirect.filter(() => chance(0.5))
if (aboveMods.length || aboveDirect.length) {
  if (chance(0.5)) main += testOf('above the imports', aboveMods, 't', aboveDirect)
  else main += `test "group above" {\n` + testOf('inner', aboveMods, 'g', aboveDirect).replace(/^/gm, '  ') + `}\n`
}
const order = [...prog]
for (let i = order.length - 1; i > 0; i--) { const j = Math.floor(rnd() * (i + 1)); [order[i], order[j]] = [order[j], order[i]] }
for (const m of order) main += importOf(m, idOf(m), '')
main += genImport(null, allUsed)
main += mainTick === 50 ? `func tick(x: u32) -> u32 => x + 50\n` : `import "./${mainTick === 1000 ? 't' : 'tu'}" "tick" func tick(x: u32) -> u32\n`
main += `data mine = "main's own data"\nexport memory\nexport func size() -> u32 => sizeof data\nexport func addr_mine() -> u32 => mine as u32\n`
for (const m of prog) m.asks.forEach((a, j) => {
  main += `export func addr_${idOf(m)}_${j}() -> u32 => a${idOf(m)}_${j}()\nexport func val_${idOf(m)}_${j}() -> u32 => v${idOf(m)}_${j}()\n`
})
mainAsks.forEach((a, j) => {
  main += `export func addr_main_${j}() -> u32 => ${a.gen}(${a.T}, 1) as u32\nexport func val_main_${j}() -> u32 => ${a.gen}(${a.T}, 1)[0] * 100000 + ${a.gen}(${a.T}, 1)[1]\n`
})
main += `test "values" {\n`
for (const m of prog) m.asks.forEach((a, j) => { main += `  assert val_${idOf(m)}_${j}() == ${expect(a.gen, m.tick, a.how)}\n` })
mainAsks.forEach((a, j) => { main += `  assert val_main_${j}() == ${expect(a.gen, mainTick)}\n` })
main += `}\n`
const below = testOnly.filter((m) => !aboveMods.includes(m) || chance(0.3))
const belowDirect = testDirect.filter((a) => !aboveDirect.includes(a))
if (below.length || belowDirect.length) main += testOf('below', below, 'b', belowDirect)
files['main.ents'] = main
for (const [f, text] of Object.entries(files)) {
  mkdirSync(join(out, f, '..'), { recursive: true })
  writeFileSync(join(out, f), text)
}
