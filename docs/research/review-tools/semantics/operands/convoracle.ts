// Usage: bun convoracle.ts <repoRoot> — every cast and implicit widening between integer and float types against a BigInt/Number oracle
import wabt from 'wabt'
const root = process.argv[2]
const { parse } = await import(`${root}/packages/compiler/parser.ts`)
const { typecheck } = await import(`${root}/packages/compiler/checker.ts`)
const { moduleToWat } = await import(`${root}/packages/compiler/codegen.ts`)
const w = await wabt()
const ints = ['i8', 'u8', 'i16', 'u16', 'i32', 'u32', 'i64', 'u64']
const all = [...ints, 'f32', 'f64']
const bitsOf = (t: string) => Number(t.slice(1))
const signed = (t: string) => t[0] === 'i'
const isInt = (t: string) => ints.includes(t)
const wrap = (v: bigint, t: string) => signed(t) ? BigInt.asIntN(bitsOf(t), v) : BigInt.asUintN(bitsOf(t), v)
const range = (t: string): [bigint, bigint] => signed(t) ? [-(1n << BigInt(bitsOf(t) - 1)), (1n << BigInt(bitsOf(t) - 1)) - 1n] : [0n, (1n << BigInt(bitsOf(t))) - 1n]
const samples = (t: string): (bigint | number)[] => {
  if (!isInt(t)) return [0, 1, -1, 1.5, -2.75, 255.9, 300.2, -129.5, 65536.5, 1e10, -1e10, 3e9, 0.1]
  const [lo, hi] = range(t)
  return [...new Set([0n, 1n, hi, hi - 1n, lo, lo + 1n, wrap(-1n, t), wrap(200n, t), wrap(-56n, t), wrap(0x8000n, t), wrap(0x1ffn, t), wrap(0x12345678n, t), wrap(0x9abcdef012345678n, t)])]
}
const toArg = (v: bigint | number, t: string) => !isInt(t) ? v : bitsOf(t) === 64 ? BigInt.asIntN(64, v as bigint) : Number(BigInt.asIntN(32, v as bigint))
const fromRes = (v: any, t: string): bigint | number => !isInt(t) ? v : BigInt(v)   // raw: must already be normalized
const norm = (v: bigint, t: string) => bitsOf(t) === 64 ? BigInt.asIntN(64, wrap(v, t)) : BigInt(Number(BigInt.asIntN(32, wrap(v, t))) )
const fl = (v: number, t: string) => t === 'f32' ? Math.fround(v) : v
function widens(a: string, b: string): boolean {
  if (a === b) return true
  if (isInt(a) && isInt(b)) { const [la, ha] = range(a), [lb, hb] = range(b); return la >= lb && ha <= hb }
  if (a === 'f32' && b === 'f64') return true
  if (isInt(a) && !isInt(b)) { const m = b === 'f32' ? 24n : 53n; const [l, h] = range(a); return l >= -(1n << m) && h <= (1n << m) }
  return false
}
async function build(src: string): Promise<Function | null> {
  const p = parse(src); if (p.errors.length) return null
  const c = typecheck(p.module); if (c.errors.length) return null
  const m = w.parseWat('x.wat', moduleToWat(p.module, c), { multi_value: true }); m.validate()
  const bin = m.toBinary({}).buffer; m.destroy()
  return (await WebAssembly.instantiate(await WebAssembly.compile(bin), {})).exports.f as Function
}
let ran = 0, bad = 0
const say = (m: string) => { bad++; if (bad <= 30) console.log(m) }
for (const a of all) for (const b of all) {
  for (const form of ['cast', 'implicit']) {
    const src = form === 'cast' ? `export func f(x: ${a}) -> ${b} => x as ${b}` : `export func f(x: ${a}) -> ${b} => x`
    let f: Function | null
    try { f = await build(src) } catch (e: any) { say(`BROKEN ${form} ${a} -> ${b}: ${e.message.split('\n')[1]}`); continue }
    if (form === 'implicit' && !!f !== widens(a, b)) { say(`${f ? 'ACCEPTED' : 'REJECTED'} implicit ${a} -> ${b}`); continue }
    if (!f) { if (form === 'cast') say(`REJECTED cast ${a} -> ${b}`); continue }
    for (const x of samples(a)) {
      let want: bigint | number
      if (isInt(a) && isInt(b)) want = norm(x as bigint, b)
      else if (isInt(a)) want = fl(Number(x), b)
      else if (isInt(b)) {
        const t = Math.trunc(x as number)
        const big = bitsOf(b) === 64 ? b : (signed(b) ? 'i32' : 'u32')
        const [lo, hi] = range(big)
        if (BigInt(t) < lo || BigInt(t) > hi) continue   // traps
        want = norm(BigInt(t), b)
      } else want = fl(x as number, b)
      let got
      try { got = fromRes(f(toArg(x, a)), b) } catch (e: any) { say(`TRAP ${form} ${a} -> ${b} (${x})`); continue }
      // compare raw wasm value (normalized form for sub-word types)
      const g = isInt(b) ? (bitsOf(b) === 64 ? BigInt.asIntN(64, got as bigint) : BigInt(Number(got) | 0)) : got
      const wv = isInt(b) ? (bitsOf(b) === 64 ? want : BigInt(Number(want) | 0)) : want
      ran++
      if (g !== wv) say(`WRONG ${form} ${a} -> ${b}: ${x} -> ${g}, expected ${wv}`)
    }
  }
}
console.log(`${ran} conversions compared, ${bad} problems`)
