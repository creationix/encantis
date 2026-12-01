// Generates one module of float constants in every place, and the model's
// value of each, from model.mjs (reference 2.10 and 3.1).
import { valueIn, typeOf, show, Invalid, KnownBug, isUntyped } from './model.mjs'

export function rng(seed) {
  let s = seed >>> 0 || 1
  return () => {
    s ^= s << 13; s >>>= 0
    s ^= s >>> 17
    s ^= s << 5; s >>>= 0
    return s / 4294967296
  }
}

const FLOATS = ['0.1', '0.2', '0.3', '1.5', '0.5', '2.0', '1.1', '0.0', '3.0e38', '1.0e-40', '1.0e-45', '2.5e-39', '6.0e-39',
  '123456.789', '0.333333333333333333', '16777217.0', '1.0e308', '1.0e-320', '4.0e-310', '7.25', '1.0e10', '65504.0', '0.7', '2.718281828459045', '0.10000000149011612', '3.4028234663852886e38', '1.1754942106924411e-38', '1.401298464324817e-45']
const INTS = ['0', '1', '3', '7', '255', '16777216', '16777217', '100000', '9007199254740993']
const TINTS = [['200', 'u8'], ['255', 'u8'], ['60000', 'u16'], ['3000', 'i16'], ['100000', 'i32'], ['4000000000', 'u32']]

function intZero(e) {
  switch (e.k) {
    case 'lit': return !e.float && BigInt(e.text) === 0n
    case 'def': return !e.d.t && intZero(e.d.e)
    case 'grp': case 'neg': return intZero(e.e)
  }
  return false
}

export function genModule(seed, opts = {}) {
  const R = rng(seed)
  const pick = (a) => a[Math.floor(R() * a.length)]
  const chance = (p) => R() < p
  const defs = []
  const lit = () => {
    if (chance(0.7)) return { k: 'lit', text: pick(FLOATS), float: true }
    return { k: 'lit', text: pick(INTS), float: false }
  }
  const atomE = (allowDefs = true) => {
    const r = R()
    if (allowDefs && defs.length && r < 0.35) return { k: 'def', d: pick(defs) }
    if (r < 0.55) return { k: 'ann', e: lit(), t: chance(0.6) ? 'f32' : 'f64' }
    if (r < 0.6) { const [v, t] = pick(TINTS); return { k: 'ann', e: { k: 'lit', text: v, float: false }, t } }
    return lit()
  }
  const special = () => pick([
    { k: 'bin', op: '/', l: { k: 'lit', text: '1.0', float: true }, r: { k: 'lit', text: '0.0', float: true } },
    { k: 'bin', op: '/', l: { k: 'lit', text: '0.0', float: true }, r: { k: 'lit', text: '0.0', float: true } },
    { k: 'neg', e: { k: 'lit', text: '0.0', float: true } },
    { k: 'bin', op: '/', l: { k: 'neg', e: { k: 'lit', text: '1.0', float: true } }, r: { k: 'lit', text: '0.0', float: true } },
  ])
  const expr = (depth, allowDefs = true) => {
    if (depth <= 0 || chance(0.3)) return chance(0.08) ? special() : atomE(allowDefs)
    const r = R()
    if (r < 0.15) return { k: 'grp', e: expr(depth - 1, allowDefs) }
    if (r < 0.3) return { k: 'neg', e: expr(depth - 1, allowDefs) }
    if (r < 0.4) return { k: 'ann', e: { k: 'grp', e: expr(depth - 1, allowDefs) }, t: chance(0.5) ? 'f32' : 'f64' }
    return { k: 'bin', op: pick(['+', '-', '*', '/', '+', '*']), l: expr(depth - 1, allowDefs), r: expr(depth - 1, allowDefs) }
  }
  // defs, each valid in some float type
  const nDefs = 4 + Math.floor(R() * 6)
  for (let i = 0; i < nDefs; i++) {
    for (let tries = 0; tries < 50; tries++) {
      const t = chance(0.6) ? (chance(0.6) ? 'f32' : 'f64') : null
      const e = chance(0.4) && defs.length ? { k: 'def', d: pick(defs) } : expr(2)
      const d = { name: `d${i}`, t, e }
      if (show(e).startsWith('(')) continue // def k = (1.5):f32 is refused (pre-existing, parser)
      // -k of a `def k: f32 = 0` is +0 where it should be -0 (P4, reported): keep the fuzz off it
      if (!t && intZero(e)) continue
      try {
        if (t) valueIn({ k: 'def', d }, t)
        else valueIn({ k: 'def', d }, 'f64')
        defs.push(d)
        break
      } catch (err) {
        if (!(err instanceof Invalid || err instanceof KnownBug)) throw err
      }
    }
  }
  const items = []
  const nItems = opts.items ?? 40
  for (let i = 0; i < nItems; i++) {
    for (let tries = 0; tries < 100; tries++) {
      const S = chance(0.5) ? 'f32' : 'f64'
      const e = chance(0.25) && defs.length ? { k: 'def', d: pick(defs) } : expr(3)
      try {
        const v = valueIn(e, S)
        items.push({ e, S, v, text: show(e) })
        break
      } catch (err) {
        if (!(err instanceof Invalid || err instanceof KnownBug)) throw err
      }
    }
  }
  return { defs, items }
}

// What a scalar data takes: a number, written or a def's, negated or in parentheses
function scalarOK(e) {
  switch (e.k) {
    case 'lit': return true
    case 'ann': return e.e.k === 'lit'
    case 'neg': return e.e.k === 'lit'
    case 'def': return e.d.e.k === 'lit' || (!e.d.t && scalarOK(e.d.e))
  }
  return false
}

const showDef = (d) => `def ${d.name}${d.t ? ': ' + d.t : ''} = ${show(d.e)}`

// Lays the items out in each place; returns source and a plan of reads.
// Each read: { item, how: 'mem'|'call', ... }
export function emit(mod) {
  const L = ['export memory', '']
  for (const d of mod.defs) L.push(showDef(d))
  L.push('type P = (a: f32, b: f64)')
  L.push('enum V { Z, A(x: f64), B(y: f32), C(p: f32, q: f64) }')
  L.push('')
  const reads = []
  const f32s = mod.items.filter((x) => x.S === 'f32')
  const f64s = mod.items.filter((x) => x.S === 'f64')
  const byS = { f32: f32s, f64: f64s }
  const sz = { f32: 4, f64: 8 }
  for (const S of ['f32', 'f64']) {
    const xs = byS[S]
    if (!xs.length) continue
    const list = xs.map((x) => x.text).join(', ')
    // data, mutable data, & literal, value arrays
    L.push(`data da_${S}: *[${xs.length}]${S} = [${list}]`)
    L.push(`export func pa_${S}() -> *[${xs.length}]${S} => da_${S}`)
    xs.forEach((x, i) => reads.push({ x, where: `data ${S}[${i}]`, mem: { fn: `pa_${S}`, off: i * sz[S], S } }))
    L.push(`data dm_${S}: *mut [${xs.length}]${S} = mut [${list}]`)
    L.push(`export func pm_${S}() -> *mut [${xs.length}]${S} => dm_${S}`)
    xs.forEach((x, i) => reads.push({ x, where: `mut data ${S}[${i}]`, mem: { fn: `pm_${S}`, off: i * sz[S], S } }))
    L.push(`export func amp_${S}() -> *mut [${xs.length}]${S} => &[${list}]`)
    xs.forEach((x, i) => reads.push({ x, where: `&[...] ${S}[${i}]`, mem: { fn: `amp_${S}`, off: i * sz[S], S } }))
    L.push(`global ga_${S}: [${xs.length}]${S} = [${list}]`)
    xs.forEach((x, i) => {
      L.push(`export func ga_${S}_${i}() -> ${S} => ga_${S}[${i}]`)
      reads.push({ x, where: `global value array ${S}[${i}]`, call: `ga_${S}_${i}` })
    })
    xs.forEach((x, i) => {
      L.push(`export func va_${S}_${i}() -> ${S} {\n  let v: [${xs.length}]${S} = [${list}]\n  return v[${i}]\n}`)
      reads.push({ x, where: `let value array ${S}[${i}]`, call: `va_${S}_${i}` })
    })
    xs.forEach((x, i) => {
      L.push(`global g_${S}_${i}: ${S} = ${x.text}`)
      L.push(`export func g_${S}_${i}_get() -> ${S} => g_${S}_${i}`)
      reads.push({ x, where: `global ${S} #${i}`, call: `g_${S}_${i}_get` })
      L.push(`export func c_${S}_${i}() -> ${S} => ${x.text}`)
      reads.push({ x, where: `code ${S} #${i}`, call: `c_${S}_${i}` })
      L.push(`export func cl_${S}_${i}() -> ${S} {\n  let t: ${S} = ${x.text}\n  return t\n}`)
      reads.push({ x, where: `let ${S} #${i}`, call: `cl_${S}_${i}` })
      L.push(`data dr_${S}_${i}: *[2]${S} = [${x.text}; 2]`)
      L.push(`export func dr_${S}_${i}_p() -> *[2]${S} => dr_${S}_${i}`)
      reads.push({ x, where: `repeat data ${S} #${i}[1]`, mem: { fn: `dr_${S}_${i}_p`, off: sz[S], S } })
      reads.push({ x, where: `repeat data ${S} #${i}[0]`, mem: { fn: `dr_${S}_${i}_p`, off: 0, S } })
      if (scalarOK(x.e)) {
        L.push(`data ds_${S}_${i}: ${S} = ${x.text}`)
        L.push(`export func ds_${S}_${i}_p() -> *${S} => ds_${S}_${i}`)
        reads.push({ x, where: `scalar data ${S} #${i}`, mem: { fn: `ds_${S}_${i}_p`, off: 0, S } })
      }
    })
  }
  // structs: pair f32 items with f64 items
  const n = Math.max(f32s.length, f64s.length)
  const pa = (i) => f32s[i] ?? null
  const pb = (i) => f64s[i] ?? null
  const pairs = []
  for (let i = 0; i < n; i++) pairs.push([pa(i), pb(i)])
  const ptext = ([a, b]) => `(${a ? a.text : '0.0'}, ${b ? b.text : '0.0'})`
  L.push(`data dsP: *[${n}]P = [${pairs.map(ptext).join(', ')}]`)
  L.push(`export func dsP_p() -> *[${n}]P => dsP`)
  L.push(`data dsPn: *[${n}]P = [${pairs.map(([a, b]) => `P(b: ${b ? b.text : '0.0'}, a: ${a ? a.text : '0.0'})`).join(', ')}]`)
  L.push(`export func dsPn_p() -> *[${n}]P => dsPn`)
  pairs.forEach(([a, b], i) => {
    if (a) reads.push({ x: a, where: `data struct [${i}].a`, mem: { fn: 'dsP_p', off: i * 12, S: 'f32' } })
    if (b) reads.push({ x: b, where: `data struct [${i}].b`, mem: { fn: 'dsP_p', off: i * 12 + 4, S: 'f64' } })
    if (a) reads.push({ x: a, where: `data struct ctor [${i}].a`, mem: { fn: 'dsPn_p', off: i * 12, S: 'f32' } })
    if (b) reads.push({ x: b, where: `data struct ctor [${i}].b`, mem: { fn: 'dsPn_p', off: i * 12 + 4, S: 'f64' } })
    L.push(`data dtP_${i}: P = ${ptext([a, b])}`)
    L.push(`export func dtP_${i}_p() -> *P => dtP_${i}`)
    if (a) reads.push({ x: a, where: `tuple data ${i}.a`, mem: { fn: `dtP_${i}_p`, off: 0, S: 'f32' } })
    if (b) reads.push({ x: b, where: `tuple data ${i}.b`, mem: { fn: `dtP_${i}_p`, off: 4, S: 'f64' } })
    L.push(`global gP_${i}: P = ${ptext([a, b])}`)
    if (a) { L.push(`export func gP_${i}_a() -> f32 => gP_${i}.a`); reads.push({ x: a, where: `global struct ${i}.a`, call: `gP_${i}_a` }) }
    if (b) { L.push(`export func gP_${i}_b() -> f64 => gP_${i}.b`); reads.push({ x: b, where: `global struct ${i}.b`, call: `gP_${i}_b` }) }
  })
  // variants: data and globals
  const vs = []
  mod.items.forEach((x) => vs.push(x.S === 'f64' ? { t: `A(${x.text})`, x, off: 1, S: 'f64' } : { t: `B(${x.text})`, x, off: 1, S: 'f32' }))
  // C(p, q) pairs
  pairs.forEach(([a, b]) => { if (a && b) vs.push({ t: `C(${a.text}, ${b.text})`, a, b }) })
  L.push(`data dV: *[${vs.length}]V = [${vs.map((v) => v.t).join(', ')}]`)
  L.push(`export func dV_p() -> *[${vs.length}]V => dV`)
  L.push(`export func aV_p() -> *mut [${vs.length}]V => &[${vs.map((v) => v.t).join(', ')}]`)
  vs.forEach((v, i) => {
    if (v.x) reads.push({ x: v.x, where: `&[variants] [${i}]`, mem: { fn: 'aV_p', off: i * 13 + 1, S: v.S } })
  })
  // a table of rows: each item twice in a row of two
  for (const S of ['f32', 'f64']) {
    const xs = byS[S]
    if (!xs.length) continue
    L.push(`data dT_${S}: *[${xs.length}][2]${S} = [${xs.map((x) => `[${x.text}, ${x.text}]`).join(', ')}]`)
    xs.forEach((x, i) => {
      L.push(`export func dT_${S}_${i}() -> ${S} => dT_${S}[${i}][1]`)
      reads.push({ x, where: `table ${S}[${i}][1]`, call: `dT_${S}_${i}` })
    })
  }
  vs.forEach((v, i) => {
    if (v.x) reads.push({ x: v.x, where: `data variant [${i}] ${v.t.slice(0, 1)}`, mem: { fn: 'dV_p', off: i * 13 + 1, S: v.S } })
    else {
      reads.push({ x: v.a, where: `data variant [${i}] C.p`, mem: { fn: 'dV_p', off: i * 13 + 1, S: 'f32' } })
      reads.push({ x: v.b, where: `data variant [${i}] C.q`, mem: { fn: 'dV_p', off: i * 13 + 5, S: 'f64' } })
    }
    L.push(`global gV_${i}: V = ${v.t}`)
    if (v.x) {
      const S = v.S
      const name = S === 'f64' ? 'A' : 'B'
      L.push(`export func gV_${i}_get() -> ${S} => if let ${name}(z) = gV_${i} { z } else { 99.0 }`)
      reads.push({ x: v.x, where: `global variant ${i} ${name}`, call: `gV_${i}_get` })
      L.push(`export func cV_${i}_get() -> ${S} {\n  let w: V = ${v.t}\n  return if let ${name}(z) = w { z } else { 99.0 }\n}`)
      reads.push({ x: v.x, where: `let variant ${i} ${name}`, call: `cV_${i}_get` })
    } else {
      L.push(`export func gV_${i}_p() -> f32 => if let C(p, _) = gV_${i} { p } else { 99.0 }`)
      L.push(`export func gV_${i}_q() -> f64 => if let C(_, q) = gV_${i} { q } else { 99.0 }`)
      reads.push({ x: v.a, where: `global variant ${i} C.p`, call: `gV_${i}_p` })
      reads.push({ x: v.b, where: `global variant ${i} C.q`, call: `gV_${i}_q` })
    }
  })
  return { src: L.join('\n') + '\n', reads }
}
