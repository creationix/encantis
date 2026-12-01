// Independent model of reference 2.9 (registers and memory) written from the
// reference text: docs/encantis.md 2.2, 2.9 Stack/Memory Representation, 9.3, 9.6.
export const PRIM = {
  u8: { regs: ['i32'], size: 1, bits: 8, signed: false, cls: 'int' },
  i8: { regs: ['i32'], size: 1, bits: 8, signed: true, cls: 'int' },
  u16: { regs: ['i32'], size: 2, bits: 16, signed: false, cls: 'int' },
  i16: { regs: ['i32'], size: 2, bits: 16, signed: true, cls: 'int' },
  u32: { regs: ['i32'], size: 4, bits: 32, signed: false, cls: 'int' },
  i32: { regs: ['i32'], size: 4, bits: 32, signed: true, cls: 'int' },
  u64: { regs: ['i64'], size: 8, bits: 64, signed: false, cls: 'int' },
  i64: { regs: ['i64'], size: 8, bits: 64, signed: true, cls: 'int' },
  u128: { regs: ['i64', 'i64'], size: 16, bits: 128, signed: false, cls: 'wide' },
  i128: { regs: ['i64', 'i64'], size: 16, bits: 128, signed: true, cls: 'wide' },
  u256: { regs: ['i64', 'i64', 'i64', 'i64'], size: 32, bits: 256, signed: false, cls: 'wide' },
  i256: { regs: ['i64', 'i64', 'i64', 'i64'], size: 32, bits: 256, signed: true, cls: 'wide' },
  u512: { regs: Array(8).fill('i64'), size: 64, bits: 512, signed: false, cls: 'wide' },
  i512: { regs: Array(8).fill('i64'), size: 64, bits: 512, signed: true, cls: 'wide' },
  f32: { regs: ['f32'], size: 4, bits: 32, cls: 'float' },
  f64: { regs: ['f64'], size: 8, bits: 64, cls: 'float' },
  bool: { regs: ['i32'], size: 1, bits: 8, cls: 'bool' },
}

// t: {k:'prim',name} | {k:'ptr',src} | {k:'slice',src} | {k:'struct',name?,fields:[{name?,t}]}
//    | {k:'array',n,t} | {k:'enum',name,variants:[{name,fields:[{name?,t}]}]}
export function regs(t) {
  switch (t.k) {
    case 'prim': return PRIM[t.name].regs.slice()
    case 'ptr': return ['i32']
    case 'slice': return ['i32', 'i32']
    case 'struct': return t.fields.flatMap(f => regs(f.t))
    case 'array': { const r = regs(t.t); const out = []; for (let i = 0; i < t.n; i++) out.push(...r); return out }
    case 'enum': return ['i32', ...slots(t)]
  }
  throw new Error('regs ' + t.k)
}

export function variantList(v) { return v.fields.flatMap(f => regs(f.t)) }

const slotCache = new WeakMap()
export function slots(e) {
  if (slotCache.has(e)) return slotCache.get(e)
  const lists = e.variants.map(variantList)
  const n = Math.max(0, ...lists.map(l => l.length))
  const out = []
  for (let j = 0; j < n; j++) {
    const set = new Set(lists.filter(l => l.length > j).map(l => l[j]))
    if (set.size === 1) out.push([...set][0])
    else if (set.has('i64') || set.has('f64')) out.push('i64')
    else out.push('i32')
  }
  slotCache.set(e, out)
  return out
}

export function tagBytes(e) {
  const n = e.variants.length
  return n <= 256 ? 1 : n <= 65536 ? 2 : 4
}
export function payloadSize(v) { return v.fields.reduce((s, f) => s + size(f.t), 0) }
export function size(t) {
  switch (t.k) {
    case 'prim': return PRIM[t.name].size
    case 'ptr': return 4
    case 'slice': return 8
    case 'struct': return t.fields.reduce((s, f) => s + size(f.t), 0)
    case 'array': return t.n * size(t.t)
    case 'enum': return tagBytes(t) + Math.max(0, ...t.variants.map(payloadSize))
  }
  throw new Error('size ' + t.k)
}

// ---- values ----
// int/wide/ptr: BigInt value; bool 0n/1n; float: JS number (f32 already rounded)
// slice: [ptr, len] BigInts; struct/array: arrays; enum: {tag, fields:[...]}
const f32a = new Float32Array(1), u32a = new Uint32Array(f32a.buffer)
const f64a = new Float64Array(1), u64a = new BigUint64Array(f64a.buffer)
export function f32bits(x) { f32a[0] = x; return BigInt(u32a[0]) }
export function f64bits(x) { f64a[0] = x; return u64a[0] }
export function f32from(b) { u32a[0] = Number(b); return f32a[0] }
export function f64from(b) { u64a[0] = b; return f64a[0] }

// registers of a value: [{w, b}] with b the unsigned bits of the wasm value
export function valRegs(t, v) {
  switch (t.k) {
    case 'prim': {
      const p = PRIM[t.name]
      if (p.cls === 'int' || p.cls === 'bool') return [{ w: p.regs[0], b: BigInt.asUintN(p.regs[0] === 'i64' ? 64 : 32, v) }]
      if (p.cls === 'wide') {
        const u = BigInt.asUintN(p.bits, v); const out = []
        for (let i = 0; i < p.bits / 64; i++) out.push({ w: 'i64', b: (u >> BigInt(64 * i)) & ((1n << 64n) - 1n) })
        return out
      }
      if (t.name === 'f32') return [{ w: 'f32', b: f32bits(v) }]
      return [{ w: 'f64', b: f64bits(v) }]
    }
    case 'ptr': return [{ w: 'i32', b: BigInt.asUintN(32, v) }]
    case 'slice': return [{ w: 'i32', b: BigInt.asUintN(32, v[0]) }, { w: 'i32', b: BigInt.asUintN(32, v[1]) }]
    case 'struct': return t.fields.flatMap((f, i) => valRegs(f.t, v[i]))
    case 'array': return v.flatMap(x => valRegs(t.t, x))
    case 'enum': return enumRegs(t, v)
  }
  throw new Error('valRegs ' + t.k)
}

export function enumRegs(e, v) {
  const sl = slots(e)
  const out = [{ w: 'i32', b: BigInt.asUintN(32, BigInt(v.tag)) }]
  const variant = e.variants[v.tag]
  const list = variant ? variant.fields.flatMap((f, i) => valRegs(f.t, v.fields[i])) : []
  for (let j = 0; j < sl.length; j++) {
    if (j < list.length) {
      const from = list[j].w, to = sl[j]
      // every conversion of the reference keeps the bits: extend_u, reinterpret
      if (!(from === to || (from === 'i32' && to === 'i64') || (from === 'f32' && (to === 'i32' || to === 'i64')) || (from === 'f64' && to === 'i64')))
        throw new Error(`model: no conversion ${from} -> ${to}`)
      out.push({ w: to, b: list[j].b })
    } else out.push({ w: sl[j], b: 0n })
  }
  return out
}

function le(b, n) { const out = []; let u = b; for (let i = 0; i < n; i++) { out.push(Number(u & 255n)); u >>= 8n } return out }

// bytes of a value in memory: numbers, or null where nothing is written (padding)
export function valBytes(t, v) {
  switch (t.k) {
    case 'prim': {
      const p = PRIM[t.name]
      if (p.cls === 'float') return le(t.name === 'f32' ? f32bits(v) : f64bits(v), p.size)
      return le(BigInt.asUintN(p.size * 8, v), p.size)
    }
    case 'ptr': return le(BigInt.asUintN(32, v), 4)
    case 'slice': return [...le(BigInt.asUintN(32, v[0]), 4), ...le(BigInt.asUintN(32, v[1]), 4)]
    case 'struct': return t.fields.flatMap((f, i) => valBytes(f.t, v[i]))
    case 'array': return v.flatMap(x => valBytes(t.t, x))
    case 'enum': {
      const tb = tagBytes(t)
      const out = le(BigInt.asUintN(tb * 8, BigInt(v.tag)), tb)
      const variant = t.variants[v.tag]
      let payload = []
      // a tag no variant has (after truncation it may name one): only the tag is written
      if (variant && v.tag === Number(BigInt.asUintN(tb * 8, BigInt(v.tag)))) payload = variant.fields.flatMap((f, i) => valBytes(f.t, v.fields[i]))
      const sz = size(t)
      out.push(...payload)
      while (out.length < sz) out.push(null)
      return out
    }
  }
  throw new Error('valBytes ' + t.k)
}

// The value a load gives for bytes: inverse of valBytes on the written parts
export function zeroVal(t) {
  switch (t.k) {
    case 'prim': return PRIM[t.name].cls === 'float' ? 0 : 0n
    case 'ptr': return 0n
    case 'slice': return [0n, 0n]
    case 'struct': return t.fields.map(f => zeroVal(f.t))
    case 'array': return Array.from({ length: t.n }, () => zeroVal(t.t))
    case 'enum': return { tag: 0, fields: t.variants[0].fields.map(f => zeroVal(f.t)) }
  }
}

export function typeSrc(t) {
  switch (t.k) {
    case 'prim': return t.name
    case 'ptr': case 'slice': return t.src
    case 'struct': return t.name ?? ('(' + t.fields.map(f => (f.name ? f.name + ': ' : '') + typeSrc(f.t)).join(', ') + ')')
    case 'array': return `[${t.n}]${typeSrc(t.t)}`
    case 'enum': return t.name
  }
}
export function structBody(t) { return '(' + t.fields.map(f => (f.name ? f.name + ': ' : '') + typeSrc(f.t)).join(', ') + ')' }
