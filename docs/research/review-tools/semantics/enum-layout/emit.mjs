import { PRIM, regs, slots, size, tagBytes, valRegs, enumRegs, valBytes, zeroVal, typeSrc, structBody } from './model.mjs'
import { canConst, constSrc, randVal } from './gen.mjs'

// Emits source for a module of enums; returns {src, plan} where plan lists what was emitted
export function emit(mod) {
  const { enums, structs, R } = mod
  const L = []
  const plan = { enums: [] }
  L.push('export memory')
  L.push('def kd = 7')
  L.push('func gid(comptime T: type, x: T) -> T => x')
  L.push('func put(comptime T: type, p: *mut T, x: T) { p.* = x }')
  L.push('func Box(comptime T: type) -> type => (pre: u8, val: T)')
  for (const s of structs) L.push(`type ${s.name} = ${structBody(s)}`)
  for (const e of enums) {
    L.push(`enum ${e.name} { ${e.variants.map(v => v.fields.length ? `${v.name}(${v.fields.map(f => (f.name ? f.name + ': ' : '') + typeSrc(f.t)).join(', ')})` : v.name).join(', ')} }`)
  }
  enums.forEach((e, i) => {
    const E = e.name
    const P = { i, e, globals: [], data: null, td: null, ifl: null }
    plan.enums.push(P)
    const unitOnly = e.variants.every(v => v.fields.length === 0)
    L.push(`type W${i} = (a: u8, v: ${E}, b: u16)`)
    L.push(`export func sz_${i}() -> u32 => sizeof(${E})`)
    L.push(`export func st_${i}(ptr: *mut ${E}, v: ${E}) { ptr.* = v }`)
    L.push(`export func ld_${i}(ptr: *${E}) -> ${E} => ptr.*`)
    e.variants.forEach((v, k) => {
      const params = v.fields.map((f, j) => `x${j}: ${typeSrc(f.t)}`)
      let args
      const style = R.int(3)
      if (v.fields.length && v.fields.every(f => f.name) && style === 1) {
        const order = v.fields.map((f, j) => j).sort(() => R() - 0.5)
        args = order.map(j => `${v.fields[j].name}: x${j}`)
      } else if (v.fields.length > 1 && v.fields.every(f => f.name) && style === 2) {
        args = v.fields.map((f, j) => j === 0 ? `x0` : `${f.name}: x${j}`)
      } else args = v.fields.map((f, j) => `x${j}`)
      const ctor = v.fields.length ? `${v.name}(${args.join(', ')})` : v.name
      L.push(`export func mk_${i}_${k}(${params.join(', ')}) -> ${E} => ${ctor}`)
      L.push(`export func swk_${i}_${k}(${['ptr: *mut W' + i, 'a: u8', ...params, 'b: u16'].join(', ')}) { ptr.* = W${i}(a, ${ctor}, b) }`)
      L.push(`export func sk_${i}_${k}(${['ptr: *mut ' + E, ...params].join(', ')}) { ptr.* = ${ctor} }`)
      if (v.fields.length) {
        L.push(`export func mc_${i}_${k}(${params.join(', ')}) -> ${E} => ${v.name}(${v.fields.map((f, j) => `gid(x${j})`).join(', ')})`)
        if (!v.fields.some(f => f.t.k === 'array' && f.t.t.k === 'array')) L.push(`export func ml_${i}_${k}(${v.fields.map((f, j) => `y${j}: *${typeSrc(f.t)}`).join(', ')}) -> ${E} => ${v.name}(${v.fields.map((f, j) => `y${j}.*`).join(', ')})`)
        L.push(`export func mi_${i}_${k}(${['c: bool', ...params].join(', ')}) -> ${E} => ${v.name}(${v.fields.map((f, j) => `if c { x${j} } else { x${j} }`).join(', ')})`)
        const res = v.fields.map((f, j) => `r${j}: ${typeSrc(f.t)}`).join(', ')
        const byName = v.fields.every(f => f.name) && R.chance(0.5)
        const pat = byName ? `${v.name}(${v.fields.map((f, j) => `${f.name}: b${j}`).join(', ')})` : `${v.name}(${v.fields.map((f, j) => `b${j}`).join(', ')})`
        const sets = v.fields.map((f, j) => `      r${j} = b${j}`).join('\n')
        L.push(`export func gm_${i}_${k}(v: ${E}) -> (${res}) {\n  match v {\n    ${pat} => {\n${sets}\n    }\n    _ => {}\n  }\n}`)
        L.push(`export func gi_${i}_${k}(v: ${E}) -> (${res}) {\n  if let ${pat} = v {\n${sets}\n  }\n}`)
        L.push(`export func gp_${i}_${k}(ptr: *${E}) -> (${res}) {\n  match ptr.* {\n    ${pat} => {\n${sets}\n    }\n    _ => {}\n  }\n}`)
        L.push(`export func gq_${i}_${k}(ptr: *${E}) -> (${res}) {\n  if let ${pat} = ptr.* {\n${sets}\n  }\n}`)
      }
    })
    // exhaustive match on the tag
    const form = (v) => v.fields.length && R.chance(0.5) ? `${v.name}(${v.fields.map(() => '_').join(', ')})` : v.name
    const arms = []
    P.tgCode = []
    const NV = e.variants.length
    for (let k = 0; k < NV; k++) {
      if (NV > 40 && k >= 4 && k < NV - 3) {
        const grp = []
        const g = Math.floor((k - 4) / 20)
        while (k < NV - 3 && Math.floor((k - 4) / 20) === g) { grp.push(form(e.variants[k])); P.tgCode[k] = 1000 + g; k++ }
        k--
        arms.push(`  ${grp.join(', ')} => ${1000 + g}`)
      } else { arms.push(`  ${form(e.variants[k])} => ${k}`); P.tgCode[k] = k }
    }
    L.push(`export func tg_${i}(v: ${E}) -> u32 => match v {\n${arms.join('\n')}\n}`)
    L.push(`export func tgp_${i}(ptr: *${E}) -> u32 => match ptr.* {\n${arms.join('\n')}\n}`)
    // match with a _ arm over a subset
    const sub = e.variants.map((v, k) => k).filter(() => R.chance(e.variants.length > 40 ? 0.08 : 0.6))
    P.td = sub
    L.push(`export func td_${i}(v: ${E}) -> u32 => match v {\n${sub.map(k => `  ${e.variants[k].name} => ${k}`).join('\n')}\n  _ => 999\n}`)
    // if let / elif let chain over a subset
    const sub2 = e.variants.map((v, k) => k).filter(() => R.chance(e.variants.length > 40 ? 0.08 : 0.6))
    if (sub2.length) {
      P.ifl = sub2
      const chain = sub2.map((k, n) => {
        const v = e.variants[k]
        const pat = v.fields.length && R.chance(0.5) ? `${v.name}(${v.fields.map(() => '_').join(', ')})` : v.name
        return `${n === 0 ? 'if' : 'elif'} let ${pat} = v { ${k} }`
      }).join(' ')
      L.push(`export func ifl_${i}(v: ${E}) -> u32 => ${chain} else { 999 }`)
    }
    // arrays, slices, many-pointers
    L.push(`export func sa_${i}(ptr: *mut [4]${E}, j: u32#4, v: ${E}) { ptr[j] = v }`)
    L.push(`export func la_${i}(ptr: *[4]${E}, j: u32#4) -> ${E} => ptr[j]`)
    L.push(`export func lm_${i}(ptr: [*]${E}, j: u32) -> ${E} => ptr[j]`)
    L.push(`export func ls_${i}(s: []${E}, j: u32) -> (r: ${E}) {\n  if let x = s[j] {\n    r = x\n  }\n}`)
    L.push(`export func fs_${i}(s: []${E}) -> (t: u32) {\n  for c in s {\n    t = t * 31 + tg_${i}(c) + 1\n  }\n}`)
    L.push(`export func ss_${i}(s: []mut ${E}, j: u32, v: ${E}) -> bool {\n  if let q = &s[j] {\n    q.* = v\n    return true\n  }\n  return false\n}`)
    L.push(`export func sm_${i}(ptr: [*]mut ${E}, j: u32, v: ${E}) { ptr[j] = v }`)
    L.push(`export func fl_${i}(ptr: *mut [4]${E}, v: ${E}) { ptr[1..3] = v }`)
    L.push(`export func cp_${i}(d: *mut [4]${E}, s: *[4]${E}) { d[..] = s }`)
    L.push(`export func ar_${i}(a: ${E}, b: ${E}) -> [2]${E} => [a, b]`)
    L.push(`export func sar_${i}(ptr: *mut [2]${E}, a: ${E}, b: ${E}) {\n  let xs: [2]${E} = [a, b]\n  ptr[..] = xs\n}`)
    // structs
    L.push(`export func sw_${i}(ptr: *mut W${i}, w: W${i}) { ptr.* = w }`)
    L.push(`export func lw_${i}(ptr: *W${i}) -> W${i} => ptr.*`)
    L.push(`export func mw_${i}(a: u8, v: ${E}, b: u16) -> W${i} => W${i}(a, v, b)`)
    L.push(`export func swc_${i}(ptr: *mut W${i}, a: u8, v: ${E}, b: u16) { ptr.* = W${i}(a, v, b) }`)
    L.push(`export func fw_${i}(ptr: *W${i}) -> ${E} => ptr.v`)
    L.push(`export func swf_${i}(ptr: *mut W${i}, v: ${E}) { ptr.v = v }`)
    L.push(`type V${i} = (n: u8, xs: [2]${E}, m: u16)`)
    L.push(`export func sxv_${i}(ptr: *mut V${i}, j: u32#2, v: ${E}) { ptr.xs[j] = v }`)
    L.push(`export func lxv_${i}(ptr: *V${i}, j: u32#2) -> ${E} => ptr.xs[j]`)
    L.push(`export func mxv_${i}(ptr: *V${i}, j: u32#2) -> u32 => tg_${i}(ptr.xs[j])`)
    L.push(`export func lv_${i}(ptr: *V${i}) -> V${i} => ptr.*`)
    L.push(`export func sv_${i}(ptr: *mut V${i}, w: V${i}) { ptr.* = w }`)
    L.push(`export func fa_${i}(ptr: *[4]${E}) -> (t: u32) {\n  for c in ptr {\n    t = t * 31 + tg_${i}(c) + 1\n  }\n}`)
    L.push(`export func fws_${i}(s: []W${i}) -> (t: u32) {\n  for i, w in s {\n    t = t * 31 + tg_${i}(w.v) + i + 1\n  }\n}`)
    L.push(`export func ri_${i}(a: ${E}, b: ${E}, j: u32#2) -> ${E} {\n  let xs = [a, b]\n  return if j == 0 { xs[0] } else { xs[1] }\n}`)
    // tuples, named results, generics
    L.push(`export func tp_${i}(v: ${E}, x: u32) -> (${E}, u32) => (v, x)`)
    L.push(`export func tq_${i}(v: ${E}, x: u32) -> (u32, ${E}, u32) {\n  let (a, b) = (v, x)\n  return (b, a, b + 1)\n}`)
    L.push(`export func nr_${i}(v: ${E}) -> (n: u32, r: ${E}) {\n  r = v\n  n = 7\n}`)
    L.push(`export func gn_${i}(v: ${E}) -> ${E} => gid(${E}, v)`)
    L.push(`export func gn2_${i}(v: ${E}) -> ${E} => gid(v)`)
    L.push(`export func gb_${i}(v: ${E}) -> Box(${E}) => Box(${E})(3, v)`)
    L.push(`export func gs_${i}(ptr: *mut ${E}, v: ${E}) { put(${E}, ptr, v) }`)
    L.push(`export func gsb_${i}(ptr: *mut Box(${E}), b: Box(${E})) { ptr.* = b }`)
    L.push(`export func glb_${i}(ptr: *Box(${E})) -> Box(${E}) => ptr.*`)
    // globals
    L.push(`global z_${i}: ${E}`)
    L.push(`export func rz_${i}() -> ${E} => z_${i}`)
    L.push(`export global h_${i}: ${E}`)
    L.push(`export func sh_${i}(v: ${E}) { h_${i} = v }`)
    L.push(`export func rh_${i}() -> ${E} => h_${i}`)
    e.variants.forEach((v, k) => {
      if (!v.fields.every(f => canConst(f.t))) return
      if (e.variants.length > 20 && k > 3 && k < e.variants.length - 3) return
      const val = constVal(R, e, k)
      const src = constSrc(R, e, val, { def: 'kd' })
      P.globals.push({ k, val, name: `g_${i}_${k}` })
      L.push(`export global g_${i}_${k}: ${E} = ${src}`)
      L.push(`export func rg_${i}_${k}() -> ${E} => g_${i}_${k}`)
    })
    // data
    const dvals = []
    for (let n = 0; n < 3; n++) {
      const cands = e.variants.map((v, k) => k).filter(k => e.variants[k].fields.every(f => canConst(f.t)))
      if (!cands.length) break
      const k = R.pick(cands)
      dvals.push(constVal(R, e, k))
    }
    if (dvals.length) {
      P.data = dvals
      L.push(`data d_${i}: *[${dvals.length}]${E} = [${dvals.map(v => constSrc(R, e, v, { def: 'kd' })).join(', ')}]`)
      L.push(`export func dd_${i}() -> u32 => d_${i} as u32`)
    }
    if (unitOnly) {
      L.push(`export func eq_${i}(a: ${E}, b: ${E}) -> bool => a == b`)
      L.push(`export func ne_${i}(a: ${E}, b: ${E}) -> bool => a != b`)
    }
  })
  return { src: L.join('\n') + '\n', plan }
}

// a random value of variant k whose parts can all be constants (nested enums pick such variants)
export function constVal(R, e, k) {
  const v = e.variants[k]
  return { tag: k, fields: v.fields.map(f => constValOf(R, f.t)) }
}
function constValOf(R, t) {
  switch (t.k) {
    case 'enum': {
      const cands = t.variants.map((v, k) => k).filter(k => t.variants[k].fields.every(f => canConst(f.t)))
      return constVal(R, t, R.pick(cands))
    }
    case 'struct': return t.fields.map(f => constValOf(R, f.t))
    case 'array': return Array.from({ length: t.n }, () => constValOf(R, t.t))
    default: return randVal(R, t)
  }
}
