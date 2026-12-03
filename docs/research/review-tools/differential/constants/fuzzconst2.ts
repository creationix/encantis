// usage: bun fuzzconst.ts <compilerRoot> <count> <seed>
// Random constant expressions used as an index, a mask, a modulus, a shift count, a bound and a
// memset length on a 16-byte buffer. Whatever the checker accepts is run over edge inputs and
// must not write outside the buffer.
import { resolve } from 'node:path'
const root = resolve(process.argv[2])
const count = Number(process.argv[3] ?? 500)
let seed = Number(process.argv[4] ?? 1)
const rnd = (n: number) => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed % n }
const { parse } = await import(`${root}/packages/compiler/parser.ts`)
const { typecheck } = await import(`${root}/packages/compiler/checker.ts`)
const { moduleToWat } = await import(`${root}/packages/compiler/codegen.ts`)
const wabt = (await import(`${root}/node_modules/wabt/index.js`)).default
const w = await wabt()
const lits = ['(0 - 1)', '(1 - 2)', '(0 - 64)', '(3 - 20)', '~0', '~15', '(0 - 1)', '~0', '0', '1', '2', '3', '4', '7', '15', '16', '17', '20', '28', '31', '32', '33', '60', '64', '255', '256', '65535', '268435455', '268435456', '2147483647', '2147483648', '4294967279', '4294967295']
const ops = ['+', '-', '*', '/', '%', '>>', '<<', '&', '|', '^']
const gen = (d: number): string => {
  if (d === 0 || rnd(4) === 0) return rnd(9) === 0 ? `~${lits[rnd(lits.length)]}` : lits[rnd(lits.length)]
  return `(${gen(d - 1)} ${ops[rnd(ops.length)]} ${gen(d - 1)})`
}
const forms = [
  (k: string) => `buf[${k}] = 1`,
  (k: string) => `buf[x & ${k}] = 1`,
  (k: string) => `buf[x % ${k}] = 1`,
  (k: string) => `buf[x >> ${k}] = 1`,
  (k: string) => `buf[(x & 3) + ${k}] = 1`,
  (k: string) => `buf[(x & 3) * ${k}] = 1`,
  (k: string) => `if x < ${k} { buf[x] = 1 }`,
  (k: string) => `memset(buf, 1, ${k})`,
  (k: string) => `buf[0..${k}] = 1`,
  (k: string) => `if let p = &buf[${k}] { p.* = 1 }`,
]
const edge = [0, 1, 2, 3, 7, 15, 16, 17, 31, 32, 255, 256, 65535, 65536, 0x7fffffff, 0x80000000, 0xfffffff0, 0xffffffff]
let accepted = 0, rejected = 0, bad = 0, invalid = 0, thrown = 0
for (let n = 0; n < count; n++) {
  const k = gen(1 + rnd(3))
  const stmt = forms[rnd(forms.length)](k)
  const src = `export memory\ndata buf = mut [0:u8; 16]\ndata pad = mut [0:u8; 4096]\nexport func f(x: u32) { ${stmt} }\n`
  try {
    const p = parse(src)
    if (p.errors?.length || !p.module) continue
    const c = typecheck(p.module, { source: src })
    if (c.errors.length) { rejected++; continue }
    const wat = moduleToWat(p.module, typecheck(p.module, { includeTests: false }))
    let bin: Uint8Array
    try {
      const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true })
      try { m.validate(); bin = m.toBinary({}).buffer } finally { m.destroy() }
    } catch (e: any) { invalid++; console.log(`INVALID ${stmt} :: ${String(e.message).split('\n')[1]?.slice(0, 120)}`); continue }
    accepted++
    const mod = new WebAssembly.Module(bin)
    let out = ''
    for (const x of edge) {
      const inst = new WebAssembly.Instance(mod, {})
      const mem = new Uint8Array((inst.exports as any).memory.buffer)
      const before = mem.slice()
      try { (inst.exports as any).f(x | 0) } catch { out ||= `trap at x=${x}`; continue }
      for (let i = 0; i < mem.length; i++) if (mem[i] !== before[i] && (i < 8 || i >= 24)) { out = `x=${x} wrote buf[${i - 8}]`; break }
      if (out.startsWith('x=')) break
    }
    if (out) { bad++; console.log(`BAD ${stmt} :: ${out}`) }
  } catch (e: any) { thrown++; console.log(`THROW ${stmt} :: ${String(e.message).split('\n')[0]}`) }
}
console.log(`${count} programs: ${accepted} accepted, ${rejected} rejected, ${bad} accepted with a write outside the buffer or a trap, ${invalid} invalid wasm, ${thrown} threw`)
