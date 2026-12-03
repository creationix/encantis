// Usage: bun oracle.ts <repoRoot>
// Runs every binary operator on every accepted pair of integer/float operand types and
// compares the wasm result with BigInt / Math arithmetic done in the common type.
import wabt from 'wabt'
const root = process.argv[2]
const { parse } = await import(`${root}/packages/compiler/parser.ts`)
const { typecheck } = await import(`${root}/packages/compiler/checker.ts`)
const { moduleToWat } = await import(`${root}/packages/compiler/codegen.ts`)
const w = await wabt()
const ints = ['i8', 'u8', 'i16', 'u16', 'i32', 'u32', 'i64', 'u64']
const floats = ['f32', 'f64']
const bitsOf = (t: string) => Number(t.slice(1))
const signed = (t: string) => t[0] === 'i'
const isInt = (t: string) => ints.includes(t)
const wrap = (v: bigint, t: string) => signed(t) ? BigInt.asIntN(bitsOf(t), v) : BigInt.asUintN(bitsOf(t), v)
const range = (t: string): [bigint, bigint] => signed(t) ? [-(1n << BigInt(bitsOf(t) - 1)), (1n << BigInt(bitsOf(t) - 1)) - 1n] : [0n, (1n << BigInt(bitsOf(t))) - 1n]
// t1 widens to t2?
function widens(a: string, b: string): boolean {
  if (a === b) return true
  if (isInt(a) && isInt(b)) { const [la, ha] = range(a), [lb, hb] = range(b); return la >= lb && ha <= hb }
  if (a === 'f32' && b === 'f64') return true
  if (isInt(a) && !isInt(b)) { const m = b === 'f32' ? 24n : 53n; const [l, h] = range(a); return l >= -(1n << m) && h <= (1n << m) }
  return false
}
const common = (a: string, b: string) => widens(a, b) ? b : widens(b, a) ? a : null
const samples = (t: string): (bigint | number)[] => {
  if (!isInt(t)) return [0, 1, -1, 1.5, -2.75, 1e10, 3]
  const [lo, hi] = range(t)
  return [...new Set([0n, 1n, 2n, 3n, 7n, hi, hi - 1n, lo, lo + 1n, wrap(-1n, t), wrap(100n, t), wrap(200n, t), wrap(-56n, t), wrap(0x8000n, t), wrap(0x12345678n, t), wrap(0x9abcdef012345678n, t)])]
}
const toArg = (v: bigint | number, t: string) => !isInt(t) ? v : bitsOf(t) === 64 ? BigInt.asIntN(64, v as bigint) : Number(BigInt.asIntN(32, v as bigint))
const fromRes = (v: any, t: string): bigint | number => t === 'bool' ? BigInt(v) : !isInt(t) ? v : wrap(BigInt(v), t)
const fl = (v: number, t: string) => t === 'f32' ? Math.fround(v) : v
const conv = (v: bigint | number, from: string, to: string): bigint | number => isInt(to) ? (v as bigint) : fl(Number(v), to)
const rot = process.argv[3] ?? 'shr'   // what >>> means: 'shr' (logical shift) or 'rotr'
const arith = ['+', '-', '*', '/', '%', '&', '|', '^']
const cmps = ['==', '!=', '<', '>', '<=', '>=']
const shifts = ['<<', '>>', '<<<', '>>>']
let ran = 0, mismatches = 0, built = 0, skipped = 0
const shown = new Set<string>()
function report(key: string, msg: string) { mismatches++; if (!shown.has(key) && shown.size < 40) { shown.add(key); console.log(msg) } }
async function build(src: string): Promise<Function | null> {
  const p = parse(src)
  if (p.errors.length) return null
  const c = typecheck(p.module)
  if (c.errors.length) return null
  const wat = moduleToWat(p.module, c)
  const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true })
  m.validate()
  const bin = m.toBinary({}).buffer; m.destroy()
  const inst = await WebAssembly.instantiate(await WebAssembly.compile(bin), {})
  built++
  return inst.exports.f as Function
}
for (const a of [...ints, ...floats]) for (const b of [...ints, ...floats]) {
  for (const op of [...arith, ...cmps, ...shifts]) {
    let T: string | null, R: string
    const shift = shifts.includes(op)
    if (shift) {
      const rotation = rot === 'rotr' && (op === '<<<' || op === '>>>')
      if (!isInt(a) || !isInt(b)) { T = null } else T = !rotation && bitsOf(b) > bitsOf(a) ? (signed(a) ? 'i' : 'u') + bitsOf(b) : a
    } else T = common(a, b)
    if (T && !isInt(T) && ['%', '&', '|', '^'].includes(op)) T = null
    R = cmps.includes(op) ? 'bool' : (T ?? a)
    let f: Function | null
    try { f = await build(`export func f(a: ${a}, b: ${b}) -> ${R} => a ${op} b`) } catch (e: any) { report(`build ${op}`, `BROKEN ${a} ${op} ${b}: ${e.message.split('\n')[1] ?? e.message}`); continue }
    if (!T) { if (f) report(`accept ${op} ${a} ${b}`, `ACCEPTED but oracle rejects: ${a} ${op} ${b}`); skipped++; continue }
    if (!f) { report(`reject ${op} ${a} ${b}`, `REJECTED but oracle accepts: ${a} ${op} ${b} -> ${R}`); continue }
    for (const x of samples(a)) for (const y of samples(b)) {
      let want: bigint | number | null
      const bits = isInt(T) ? BigInt(bitsOf(T)) : 0n
      if (shift) {
        // Counts past the width aren't specified: an 8-bit shift is done in 32 bits and cut.
        if ((y as bigint) < 0n || (y as bigint) >= BigInt(Math.min(bitsOf(a), bitsOf(T)))) continue
        const v = BigInt.asUintN(Number(bits), wrap(x as bigint, T))   // value in T, as raw bits
        const sv = wrap(x as bigint, T)
        const k = BigInt.asUintN(64, y as bigint) % bits
        const rotl = (n: bigint) => wrap((v << n) | (v >> ((bits - n) % bits)), T!)
        want = op === '<<' ? wrap(v << k, T) : op === '>>' ? wrap(signed(T) ? sv >> k : v >> k, T)
          : op === '<<<' ? rotl(k) : rot === 'rotr' ? rotl((bits - k) % bits) : wrap(v >> k, T)
      } else if (isInt(T)) {
        const l = x as bigint, r = y as bigint
        if ((op === '/' || op === '%') && r === 0n) continue
        if (op === '/' && signed(T) && l === range(T)[0] && r === -1n) continue   // traps in wasm
        switch (op) {
          case '+': want = wrap(l + r, T); break
          case '-': want = wrap(l - r, T); break
          case '*': want = wrap(l * r, T); break
          case '/': want = wrap(l / r, T); break
          case '%': want = wrap(l % r, T); break
          case '&': want = wrap(l & r, T); break
          case '|': want = wrap(l | r, T); break
          case '^': want = wrap(l ^ r, T); break
          case '==': want = l === r ? 1n : 0n; break
          case '!=': want = l !== r ? 1n : 0n; break
          case '<': want = l < r ? 1n : 0n; break
          case '>': want = l > r ? 1n : 0n; break
          case '<=': want = l <= r ? 1n : 0n; break
          default: want = l >= r ? 1n : 0n
        }
      } else {
        const l = conv(x, a, T) as number, r = conv(y, b, T) as number
        switch (op) {
          case '+': want = fl(l + r, T); break
          case '-': want = fl(l - r, T); break
          case '*': want = fl(l * r, T); break
          case '/': want = fl(l / r, T); break
          case '==': want = l === r ? 1n : 0n; break
          case '!=': want = l !== r ? 1n : 0n; break
          case '<': want = l < r ? 1n : 0n; break
          case '>': want = l > r ? 1n : 0n; break
          case '<=': want = l <= r ? 1n : 0n; break
          default: want = l >= r ? 1n : 0n
        }
      }
      let got: bigint | number
      try { got = fromRes(f(toArg(x, a), toArg(y, b)), R) } catch (e: any) { report(`trap ${op} ${T}`, `TRAP ${a} ${op} ${b} (${x}, ${y}): ${e.message}`); continue }
      ran++
      if (!(got === want || (Number.isNaN(got) && Number.isNaN(want)))) report(`${op} ${a} ${b}`, `WRONG ${a} ${op} ${b} as ${T}: (${x}, ${y}) -> ${got}, expected ${want}`)
    }
  }
}
console.log(`${built} functions built, ${ran} results compared, ${mismatches} mismatches`)
