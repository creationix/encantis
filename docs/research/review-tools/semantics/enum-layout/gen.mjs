import { PRIM, regs, slots, size, tagBytes, payloadSize, valRegs, enumRegs, valBytes, zeroVal, typeSrc, structBody } from './model.mjs'

export function rng(seed) {
  let a = seed >>> 0
  const r = () => { a |= 0; a = a + 0x6D2B79F5 | 0; let t = Math.imul(a ^ a >>> 15, 1 | a); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296 }
  r.int = (n) => Math.floor(r() * n)
  r.pick = (xs) => xs[r.int(xs.length)]
  r.chance = (p) => r() < p
  return r
}

const PRIMS = ['u8', 'i8', 'u16', 'i16', 'u32', 'i32', 'u64', 'i64', 'f32', 'f64', 'bool', 'u128', 'i128', 'u256', 'i256', 'u8', 'u32', 'f32', 'i64', 'u512', 'i512']
const PTRS = ['*u8', '*mut u32', '[*]u16', '*[4]u8', '?*u32', '[*]mut i64']
const SLICES = ['[]u8', '[]mut i32', '?[]u8']

export function genModule(seed, opts = {}) {
  const R = rng(seed)
  const enums = [], structs = []
  let regBudget
  function genType(depth) {
    const x = R()
    if (depth > 2 || x < 0.55) {
      const w = R()
      if (w < 0.7) return { k: 'prim', name: R.pick(PRIMS) }
      if (w < 0.85) return { k: 'ptr', src: R.pick(PTRS) }
      return { k: 'slice', src: R.pick(SLICES) }
    }
    if (x < 0.70) {
      const n = 1 + R.int(3)
      const named = R.chance(0.6)
      const fields = Array.from({ length: n }, (_, i) => ({ name: named ? `q${i}` : null, t: genType(depth + 1) }))
      const t = { k: 'struct', fields }
      if (R.chance(0.6)) { t.name = `S${structs.length}`; structs.push(t) }
      return t
    }
    if (x < 0.82) return { k: 'array', n: 1 + R.int(3), t: genType(depth + 1) }
    if (enums.length > 0) return R.pick(enums)
    return { k: 'prim', name: R.pick(PRIMS) }
  }
  const nEnums = opts.nEnums ?? 8
  for (let i = 0; i < nEnums; i++) {
    let nv = 1 + R.int(6)
    const big = R.chance(opts.bigChance ?? 0.06)
    if (big) nv = R.pick([255, 256, 257, 258, 300])
    const unitOnly = R.chance(0.15)
    const e = { k: 'enum', name: `En${i}`, variants: [] }
    for (let k = 0; k < nv; k++) {
      const v = { name: `E${i}v${k}`, fields: [] }
      const unit = unitOnly || (big && k > 3 && k < nv - 2) || R.chance(0.25)
      if (!unit) {
        const nf = 1 + R.int(4)
        const named = R.chance(0.5)
        for (let j = 0; j < nf; j++) v.fields.push({ name: named ? `p${j}` : null, t: genType(0) })
      }
      e.variants.push(v)
    }
    // keep registers modest
    if (regs(e).length > 48 || size(e) > 400) { i--; continue }
    enums.push(e)
  }
  return { enums, structs, R }
}

// ---- random values ----
function randBig(R, bits, signed) {
  let u = 0n
  for (let i = 0; i < bits; i += 32) u |= BigInt(Math.floor(R() * 4294967296)) << BigInt(i)
  u = BigInt.asUintN(bits, u)
  const pick = R()
  if (pick < 0.15) u = 0n
  else if (pick < 0.25) u = (1n << BigInt(bits)) - 1n
  else if (pick < 0.35) u = 1n << BigInt(bits - 1)
  else if (pick < 0.5) u = BigInt(R.int(200))
  return signed ? BigInt.asIntN(bits, u) : u
}
function randFloat(R, name) {
  const pick = R()
  let x
  if (pick < 0.1) x = 0
  else if (pick < 0.15) x = -0
  else if (pick < 0.6) x = (R.int(2000) - 1000) / 8
  else x = (R.int(1 << 20) - (1 << 19)) * Math.pow(2, R.int(40) - 20)
  return name === 'f32' ? Math.fround(x) : x
}
export function randVal(R, t) {
  switch (t.k) {
    case 'prim': {
      const p = PRIM[t.name]
      if (p.cls === 'bool') return BigInt(R.int(2))
      if (p.cls === 'float') return randFloat(R, t.name)
      return randBig(R, p.bits, p.signed)
    }
    case 'ptr': return t.src.startsWith('?') && R.chance(0.3) ? 0n : randBig(R, 32, false)
    case 'slice': return [randBig(R, 32, false), randBig(R, 32, false)]
    case 'struct': return t.fields.map(f => randVal(R, f.t))
    case 'array': return Array.from({ length: t.n }, () => randVal(R, t.t))
    case 'enum': { const tag = R.int(t.variants.length); return { tag, fields: t.variants[tag].fields.map(f => randVal(R, f.t)) } }
  }
}

// ---- constants written in source, with expressions that fold to the value ----
export function canConst(t) {
  switch (t.k) {
    case 'prim': return true
    case 'ptr': return !t.src.startsWith('?')
    case 'slice': return false
    case 'struct': return t.fields.every(f => canConst(f.t))
    case 'array': return canConst(t.t) && !(t.t.k === 'prim' && PRIM[t.t.name].bits >= 64 && PRIM[t.t.name].cls !== 'float') && !(t.t.k === 'array')
    case 'enum': return t.variants.some(v => v.fields.every(f => canConst(f.t)))
  }
}
function fmtFloat(x) {
  if (Object.is(x, -0)) return '-0.0'
  let s = String(x)
  if (s.includes('e')) {
    // write as an exact decimal
    s = x.toFixed(30).replace(/0+$/, '')
  }
  if (!s.includes('.')) s += '.0'
  if (s.endsWith('.')) s += '0'
  return s
}
export function constSrc(R, t, v, ctx) {
  switch (t.k) {
    case 'prim': {
      const p = PRIM[t.name]
      if (p.cls === 'bool') return v ? 'true' : 'false'
      if (p.cls === 'float') {
        const s = fmtFloat(v)
        const c = R()
        if (c < 0.25 && Number.isInteger(v * 4) && Math.abs(v) < 1e6 && !Object.is(v, -0)) return `(${fmtFloat(v * 4)} * 0.25)`
        if (c < 0.4 && v < 0) return `-${fmtFloat(-v)}`
        if (c < 0.5 && Math.abs(v) < 1e6 && Number.isInteger(v * 2) && !Object.is(v, -0)) return `(${fmtFloat(v - 0.5)} + 0.5)`
        return s
      }
      return intConstSrc(R, p, t.name, v, ctx)
    }
    case 'ptr': {
      if (R.chance(0.3) && v > 10n) return `(${v - 10n} + 10)`
      return `${v}`
    }
    case 'struct': {
      const parts = t.fields.map((f, i) => constSrc(R, f.t, v[i], ctx))
      if (t.name && t.fields.length > 1 && R.chance(0.5)) return `${t.name}(${parts.join(', ')})`
      if (t.fields.length === 1) return t.fields[0].name ? `(${t.fields[0].name}: ${parts[0]})` : parts[0]
      return `(${parts.join(', ')})`
    }
    case 'array': return `[${v.map(x => constSrc(R, t.t, x, { ...ctx, inArray: true })).join(', ')}]`
    case 'enum': {
      const variant = t.variants[v.tag]
      if (variant.fields.length === 0) return variant.name
      return `${variant.name}(${variant.fields.map((f, i) => constSrc(R, f.t, v.fields[i], ctx)).join(', ')})`
    }
  }
  throw new Error('constSrc ' + t.k)
}
function intConstSrc(R, p, name, v, ctx) {
  const c = R()
  if (ctx.inArray && p.cls === 'wide') return v < 0n ? `-${-v}` : `${v}`
  const max = (1n << BigInt(p.bits)) - 1n
  if (c < 0.3) return v < 0n ? `-${-v}` : `${v}`
  if (c < 0.4 && v >= 0n) return `0x${v.toString(16)}`
  if (c < 0.5 && v >= 4n && v < (1n << 32n) && ['u32','u64','i64','u128','i128','u256','i256'].includes(name)) return p.bits >= 64 ? `sizeof(u32) + ${v - 4n}` : `(sizeof(u32) + ${v - 4n})`
  if (c < 0.6 && v < 0n && v < -2n) {
    const a = 2n, rest = -v
    if (rest % a === 0n) return `(${rest / a} * -${a})`
    return `(${-v - 1n} * -1 - 1)`
  }
  if (c < 0.7 && ctx.def && v >= 0n) { // def k = 7
    const q = v / 7n, r = v % 7n
    return `(${ctx.def} * ${q} + ${r})`
  }
  if (c < 0.75 && v > 0n && (v & (v - 1n)) === 0n) return `(1 << ${v.toString(2).length - 1})`
  if (c < 0.85 && p.bits <= 32 && v >= 0n) {
    // a cast of a constant: (v + 2^bits) as T
    return `(${v + (1n << BigInt(p.bits))} as ${name})`
  }
  if (c < 0.92 && v < 0n && -v < (1n << BigInt(p.bits - 1))) return `(0 - ${-v})`
  if (v > 3n) return `(${v - 3n} + 3)`
  return v < 0n ? `-${-v}` : `${v}`
}
