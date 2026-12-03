// usage: bun gfuzz.ts <root> <count> [seed]
// Random constant expressions: a global started with one must hold what the same expression gives in a function.
const [root, countArg, seedArg] = process.argv.slice(2)
const { typecheckProgram } = await import(`${root}/packages/compiler/checker.ts`)
const { programToWat } = await import(`${root}/packages/compiler/codegen.ts`)
const { loadModule } = await import(`${root}/packages/compiler/loader.ts`)
const wabt = (await import(`${root}/node_modules/wabt/index.js`)).default
const w = await wabt()
let seed = Number(seedArg ?? 1)
const rnd = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff }
const pick = <T>(xs: T[]): T => xs[Math.floor(rnd() * xs.length)]
const INTS = ['u8', 'i8', 'u16', 'i16', 'u32', 'i32', 'u64', 'i64']
const FLOATS = ['f32', 'f64']
const range = (t: string): [bigint, bigint] => { const b = BigInt(t.slice(1)); return t[0] === 'u' ? [0n, (1n << b) - 1n] : [-(1n << (b - 1n)), (1n << (b - 1n)) - 1n] }
function intLit(t: string): string {
  const [lo, hi] = range(t)
  const v = pick([lo, hi, 0n, 1n, 2n, 3n, 7n, hi - 1n, lo + 1n, hi / 2n, hi / 3n, BigInt(Math.floor(rnd() * 200)), lo / 2n])
  return `(${v}:${t})`
}
const floatLit = (t: string) => `(${pick(['0.1', '0.5', '1.5', '2.9', '3.0', '100.25', '-1.5', '-0.5', '7.0', '1000000.0', '0.3333'])}:${t})`
function expr(t: string, d: number): string {
  const isF = t[0] === 'f'
  const r = rnd()
  if (d <= 0 || r < 0.25) return isF ? floatLit(t) : intLit(t)
  if (r < 0.45) { const u = pick(isF ? [...INTS.slice(0, 6), ...FLOATS] : [...INTS, ...FLOATS]); return `(${expr(u, d - 1)} as ${t})` }
  if (r < 0.5 && !isF) return `(~${expr(t, d - 1)})`
  if (r < 0.55 && (isF || t[0] === 'i')) return `(-${expr(t, d - 1)})`
  if (isF) return `(${expr(t, d - 1)} ${pick(['+', '-', '*', '/'])} ${expr(t, d - 1)})`
  const op = pick(['+', '-', '*', '/', '%', '&', '|', '^', '<<', '>>'])
  if (op === '<<' || op === '>>') return `(${expr(t, d - 1)} ${op} ${pick(['1', '3', '7', '9', '31', '33', '40', '63', '65', '(3:u8)', '(40:u8)'])})`
  return `(${expr(t, d - 1)} ${op} ${expr(t, d - 1)})`
}
const show = (v: unknown) => typeof v === 'bigint' ? `${v}n` : Object.is(v, -0) ? '-0' : String(v)
const tally: Record<string, number> = {}
const bump = (k: string) => { tally[k] = (tally[k] ?? 0) + 1 }
import { mkdirSync } from 'node:fs'
import { resolve } from 'node:path'
const tmp = resolve(import.meta.dir, '../fuzz-tmp')
mkdirSync(tmp, { recursive: true })
for (let i = 0; i < Number(countArg); i++) {
  const t = pick([...INTS, ...FLOATS])
  const e = expr(t, 3)
  let path = `${tmp}/c${i}.ents`
  const src = `global g: ${t} = ${e}\nexport func f() -> ${t} => g\nexport func r() -> ${t} {\n  let v: ${t} = ${e}\n  return v\n}\n`
  await Bun.write(path, src)
  const l = await loadModule(path)
  if (l.errors.length) { bump('parse error'); if (process.env.V) console.log('PARSE', e, l.errors[0].message.split('\n')[0]); continue }
  const check = typecheckProgram(l.modules, path, { includeTests: false })
  const msgs: string[] = []
  for (const [, res] of check.results) for (const m of (res as any).errors) msgs.push(m.message)
  const notConstant = msgs.length > 0 && msgs.every(m => m === 'global initializer must be a compile-time constant')
  if (msgs.length && !notConstant) { bump('other checker error'); if (process.env.V) console.log('CHECK', e, msgs[0]); continue }
  // The run-time twin alone, to see what the expression gives (or that it traps).
  const src2 = `export func r() -> ${t} {\n  let v: ${t} = ${e}\n  return v\n}\n`
  path = `${tmp}/c${i}b.ents`
  await Bun.write(path, notConstant ? src2 : src)
  const l2 = await loadModule(path)
  const c2 = typecheckProgram(l2.modules, path, { includeTests: false })
  if (c2.errors.length) { bump('twin rejected'); continue }
  let inst: WebAssembly.Instance
  try {
    const wat = programToWat(l2.modules, c2.results, path)
    const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true })
    m.validate(); const buf = m.toBinary({}).buffer; m.destroy()
    inst = (await WebAssembly.instantiate(buf, {})).instance
  } catch (err) { bump('INVALID'); console.log(`INVALID  global g: ${t} = ${e}\n   ${(err as Error).message.split('\n').slice(0, 2).join(' ')}`); continue }
  let rv: unknown, trapped = false
  try { rv = (inst.exports.r as () => unknown)() } catch { trapped = true }
  if (notConstant) {
    if (trapped) bump('rejected, traps at run time')
    else { bump('REJECTED but has a value'); console.log(`REJECTED global g: ${t} = ${e}   run time: ${show(rv)}`) }
    continue
  }
  if (trapped) { bump("ACCEPTED but traps"); console.log(`TRAPS    global g: ${t} = ${e}   global: ${show((inst.exports.f as () => unknown)())}`); continue }
  const fv = (inst.exports.f as () => unknown)()
  if (Object.is(fv, rv) || (typeof fv === 'number' && Number.isNaN(fv) && Number.isNaN(rv as number))) bump('same')
  else { bump('MISMATCH'); console.log(`MISMATCH global g: ${t} = ${e}\n   global ${show(fv)}   run time ${show(rv)}`) }
}
console.log(tally)
