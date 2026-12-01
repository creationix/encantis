// nz2: chains of every kind nested in one another, in loops, defers, values,
// with break / continue / return to outer levels, payloads of several slot
// shapes through memory, helper functions with arrow bodies and named
// results. An interpreter gives the expected result.
export function rng(seed) {
  let s = (seed * 2654435761) >>> 0 || 1
  return () => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s / 4294967296 }
}
export const NV = 70
const shape = (k) => k % 5 // 0 unit, 1 (a: u32), 2 (u64, u32), 3 (i64), 4 (x: u8, y: i16)
const varDecl = (k) => [`V${k}`, `V${k}(a: u32)`, `V${k}(u64, u32)`, `V${k}(i64)`, `V${k}(x: u8, y: i16)`][shape(k)]
export const enumDecl = () => `enum E { ${Array.from({ length: NV }, (_, k) => varDecl(k)).join(', ')} }`
// payload of mk(n) for variant k, and its hash (u32)
const mkVal = (k) => [`V${k}`, `V${k}(n)`, `V${k}((n as u64) * 3 + 0x100000000, n % 97)`, `V${k}(-(n as i64) - 5)`, `V${k}((n % 200) as u8, (n % 300) as i16)`][shape(k)]
const hashModel = (k, n) => [0, n % 1000, ((n * 3 + 0x100000000) % 1000) + (n % 97), (n + 5) % 1000, (n % 200) + (n % 300)][shape(k)]
// pattern binding names p<d>, q<d>, and a u32 expression of them
const patOf = (k, d) => [`V${k}`, `V${k}(p${d})`, `V${k}(p${d}, q${d})`, `V${k}(p${d})`, `V${k}(p${d}, q${d})`][shape(k)]
const hashOf = (k, d) => [null, `p${d} % 1000`, `((p${d} % 1000) as u32) + q${d}`, `((-p${d}) % 1000) as u32`, `(p${d} as u32) + (q${d} as u32)`][shape(k)]

export function genProgram(seed, opts = {}) {
  const R = rng(seed)
  const pick = (a) => a[Math.floor(R() * a.length)]
  const int = (lo, hi) => lo + Math.floor(R() * (hi - lo + 1))
  const chance = (p) => R() < p
  let uid = 0
  const target = opts.target ?? int(80, 240)
  const kinds = ['matchNum', 'matchEnum', 'ifChain', 'ifLet', 'for', 'while', 'loop', 'defer', 'store', 'matchExpr', 'ifExpr', 'letMatch', 'matchNum', 'matchEnum', 'matchExpr', 'for', 'while']
  if ((opts.helperWeight ?? 1) > 0 && !opts.noEnum) kinds.push('helper')
  if (opts.noEnum) for (const bad of ['matchEnum', 'ifLet', 'store']) while (kinds.includes(bad)) kinds.splice(kinds.indexOf(bad), 1)
  const helpers = []
  function chainLen(budget, enumy) { return Math.max(1, Math.min(chance(0.4) ? int(40, 69) : chance(0.5) ? int(2, 12) : int(12, 40), Math.max(1, budget), enumy ? NV - 1 : 200)) }
  function leaf(inLoop) {
    if (chance(opts.deepChance ?? 0.35)) return { k: 'deep', sel: int(0, 2), m: int(10, opts.deepMax ?? 170), v: int(1, 999), f: int(0, 2) }
    if (inLoop && chance(0.25)) return { k: chance(0.5) ? 'brk' : 'cont', sel: int(0, 2), v: int(0, 60) }
    if (chance(0.06)) return { k: 'ret', sel: int(0, 2), v: int(0, 60), w: int(1, 999) }
    return { k: 'step', v: int(1, 999) }
  }
  function gen(budget, inLoop, side = false) {
    if (budget <= 2 || (side && chance(0.4))) return leaf(inLoop)
    const k = pick(kinds)
    switch (k) {
      case 'matchNum': case 'matchEnum': case 'ifChain': case 'ifLet': case 'matchExpr': case 'ifExpr': case 'letMatch': {
        const enumy = k === 'matchEnum' || k === 'ifLet'
        const n = chainLen(budget, enumy)
        const sel = int(0, 2)
        const deepArm = chance(0.5) ? -1 : int(0, n - 1)
        const arms = []
        const used = new Set()
        for (let i = 0; i < n; i++) {
          let v
          do { v = enumy ? int(0, NV - 1) : int(0, 80) } while (used.has(v))
          used.add(v)
          const sub = i === deepArm ? gen(budget - (i + 1), inLoop) : chance(0.15) ? gen(Math.min(6, budget - i - 1), inLoop, true) : leaf(inLoop)
          arms.push({ v, body: sub, val: int(1, 5000) })
        }
        const otherwise = deepArm < 0 ? gen(budget - n, inLoop) : leaf(inLoop)
        // a match on enum without _ when it covers all? keep _ always
        return { k, sel, arms, otherwise, oval: int(1, 5000), id: uid++ }
      }
      case 'for': case 'while': case 'loop': {
        const times = int(1, 3)
        const body = gen(budget - (k === 'for' ? 3 : 2), true)
        return { k, times, body, id: uid++ }
      }
      case 'defer': return { k: 'defer', v: int(1, 999), body: gen(budget - 3, true), id: uid++ }
      case 'store': return { k: 'store', sel: int(0, 2), slot: int(0, 2), body: gen(budget - 2, inLoop), id: uid++ }
      case 'helper': {
        // a helper function with an arrow body that is a match (value), or
        // named results set in a match; called with x and e of a selector
        const id = uid++
        const kind = chance(0.5) ? 'arrow' : 'named'
        const n = chainLen(budget, true)
        const arms = []
        const used = new Set()
        const deepArm = chance(0.5) ? -1 : int(0, n - 1)
        for (let i = 0; i < n; i++) {
          let v
          do { v = int(0, NV - 1) } while (used.has(v))
          used.add(v)
          arms.push({ v, val: int(1, 5000), body: i === deepArm ? genH(budget - i - 1) : null })
        }
        helpers.push({ id, kind, arms, oval: int(1, 5000), obody: deepArm < 0 ? genH(budget - n) : null })
        return { k: 'call', id, sel: int(0, 2), rest: gen(Math.min(budget - 1, 8), inLoop, true) }
      }
    }
  }
  // a helper's inner value: a numeric match giving a value
  function genH(budget) {
    if (budget <= 2 || chance(0.3)) return null
    const n = Math.max(1, Math.min(int(2, 66), budget))
    const used = new Set(); const arms = []
    const deepArm = chance(0.5) ? -1 : int(0, n - 1)
    for (let i = 0; i < n; i++) { let v; do { v = int(0, 80) } while (used.has(v)); used.add(v); arms.push({ v, val: int(1, 5000), body: i === deepArm ? genH(budget - i - 1) : null }) }
    return { arms, oval: int(1, 5000), obody: deepArm < 0 ? genH(budget - n) : null }
  }
  const root = gen(target, false)
  return { root, target, helpers, noEnum: !!opts.noEnum }
}

// --- source ---
export function emit(prog, opts = {}) {
  const L = []
  L.push('export memory')
  if (!prog.noEnum) L.push(enumDecl())
  L.push('global acc: u32 = 0')
  if (!prog.noEnum) L.push('data cells = mut [V0, V0, V0]')
  L.push('func step(k: u32) {\n  acc = acc * 7 + k\n}')
  if (!prog.noEnum) L.push(`func mk(n: u32) -> E => match n % ${NV} {\n${Array.from({ length: NV }, (_, k) => `  ${k} => ${mkVal(k)}`).join('\n')}\n  _ => V0\n}`)
  // tag and hash of an E, with a full match (70 arms: flat)
  if (!prog.noEnum) L.push(`func hash(e: E) -> u32 => match e {\n${Array.from({ length: NV }, (_, k) => `  ${patOf(k, 0)} => ${shape(k) ? hashOf(k, 0) : '0'}`).join('\n')}\n}`)
  // helper values
  const hv = (h, I) => {
    if (!h) return null
    const o = []
    o.push(`match x {`)
    for (const a of h.arms) { const inner = hv(a.body, I + '  '); o.push(`${I}  ${a.v} => ${inner ? inner + ` + ${a.val}` : a.val}`) }
    { const inner = hv(h.obody, I + '  '); o.push(`${I}  _ => ${inner ? inner + ` + ${h.oval}` : h.oval}`) }
    o.push(`${I}}`)
    return o.join('\n')
  }
  for (const h of prog.helpers) {
    const armsSrc = (val) => h.arms.map((a) => { const inner = hv(a.body, '    '); return `  ${patOf(a.v, 9)} => ${val(inner ? `(${inner}) + ${a.val}` : `${a.val}`, a)}` })
    const oinner = hv(h.obody, '    ')
    const ov = oinner ? `(${oinner}) + ${h.oval}` : `${h.oval}`
    if (h.kind === 'arrow') {
      L.push(`func h${h.id}(x: u32, e: E) -> u32 => match e {\n${armsSrc((v, a) => shape(a.v) ? `${v} + ${hashOf(a.v, 9)}` : v).join('\n')}\n  _ => ${ov}\n}`)
    } else {
      L.push(`func h${h.id}(x: u32, e: E) -> (r: u32, s: u32) {\n  r = 1\n  s = 2\n  match e {\n${armsSrc((v, a) => `{ r = ${v}\n    s = ${shape(a.v) ? hashOf(a.v, 9) : '3'} }`).map((l) => '  ' + l).join('\n')}\n    _ => { r = ${ov} }\n  }\n}`)
    }
  }
  const ind = (d) => '  '.repeat(d)
  const out = []
  const node = (n, d) => {
    const I = ind(d)
    switch (n.k) {
      case 'step': out.push(`${I}step(${n.v})`); break
      case 'deep': {
        const X = `((x${n.sel} % 1000) as f64)`
        if (n.f === 0) out.push(`${I}step(x${n.sel} + ${Array(n.m).fill('1').join(' + ')} + ${n.v})`)
        else if (n.f === 1) out.push(`${I}step(((${X} + ${Array(n.m).fill('0.5').join(' + ')}) as u32) + ${n.v})`)
        else out.push(`${I}step(((${Array(n.m).fill('0.5').join(' + ')} + ${X}) as u32) + ${n.v})`)
        break
      }
      case 'brk': out.push(`${I}break when x${n.sel} == ${n.v}`); break
      case 'cont': out.push(`${I}continue when x${n.sel} == ${n.v}`); break
      case 'ret': out.push(`${I}if x${n.sel} == ${n.v} {`); out.push(`${I}  step(${n.w})`); out.push(`${I}  return acc`); out.push(`${I}}`); break
      case 'matchNum': case 'matchExpr': case 'letMatch': {
        const val = n.k !== 'matchNum'
        if (n.k === 'matchExpr') out.push(`${I}step(match x${n.sel} {`)
        else if (n.k === 'letMatch') out.push(`${I}let m${n.id}: u32 = match x${n.sel} {`)
        else out.push(`${I}match x${n.sel} {`)
        for (const a of n.arms) { out.push(`${I}  ${a.v} => {`); node(a.body, d + 2); if (val) out.push(`${I}    ${a.val}`); out.push(`${I}  }`) }
        out.push(`${I}  _ => {`); node(n.otherwise, d + 2); if (val) out.push(`${I}    ${n.oval}`); out.push(`${I}  }`)
        out.push(`${I}}${n.k === 'matchExpr' ? ')' : ''}`)
        if (n.k === 'letMatch') out.push(`${I}step(m${n.id})`)
        break
      }
      case 'matchEnum': {
        out.push(`${I}match e${n.sel} {`)
        for (const a of n.arms) {
          out.push(`${I}  ${patOf(a.v, d)} => {`)
          if (shape(a.v)) out.push(`${I}    step(${hashOf(a.v, d)})`)
          node(a.body, d + 2); out.push(`${I}  }`)
        }
        out.push(`${I}  _ => {`); node(n.otherwise, d + 2); out.push(`${I}  }`)
        out.push(`${I}}`)
        break
      }
      case 'ifChain': case 'ifExpr': {
        const val = n.k === 'ifExpr'
        if (val) out.push(`${I}step(if x${n.sel} == ${n.arms[0].v} {`)
        n.arms.forEach((a, i) => { if (i || !val) out.push(`${I}${i === 0 ? 'if' : '} elif'} x${n.sel} == ${a.v} {`); node(a.body, d + 1); if (val) out.push(`${I}  ${a.val}`) })
        out.push(`${I}} else {`); node(n.otherwise, d + 1); if (val) out.push(`${I}  ${n.oval}`); out.push(`${I}}${val ? ')' : ''}`)
        break
      }
      case 'ifLet': {
        n.arms.forEach((a, i) => {
          out.push(`${I}${i === 0 ? 'if let' : '} elif let'} ${patOf(a.v, d)} = e${n.sel} {`)
          if (shape(a.v)) out.push(`${I}  step(${hashOf(a.v, d)})`)
          node(a.body, d + 1)
        })
        out.push(`${I}} else {`); node(n.otherwise, d + 1); out.push(`${I}}`)
        break
      }
      case 'for': out.push(`${I}for i${n.id} in ${n.times} {`); out.push(`${I}  step(i${n.id})`); node(n.body, d + 1); out.push(`${I}}`); break
      case 'while':
        out.push(`${I}let w${n.id}: u32 = 0`)
        out.push(`${I}while w${n.id} < ${n.times} {`); out.push(`${I}  w${n.id} += 1`); node(n.body, d + 1); out.push(`${I}}`); break
      case 'loop':
        out.push(`${I}let l${n.id}: u32 = 0`)
        out.push(`${I}loop {`); out.push(`${I}  break when l${n.id} >= ${n.times}`); out.push(`${I}  l${n.id} += 1`); node(n.body, d + 1); out.push(`${I}}`); break
      case 'defer':
        out.push(`${I}for z${n.id} in 1 {`)
        out.push(`${I}  defer step(${n.v})`); node(n.body, d + 1); out.push(`${I}}`); break
      case 'store':
        out.push(`${I}cells[${n.slot}] = e${n.sel}`)
        out.push(`${I}let back${n.id} = cells[${n.slot}]`)
        out.push(`${I}e${n.sel} = back${n.id}`)
        out.push(`${I}step(hash(e${n.sel}))`)
        node(n.body, d)
        break
      case 'call': {
        const h = prog.helpers.find((h) => h.id === n.id)
        if (h.kind === 'arrow') out.push(`${I}step(h${n.id}(x${n.sel}, e${n.sel}))`)
        else { out.push(`${I}let (r${n.id}, s${n.id}) = h${n.id}(x${n.sel}, e${n.sel})`); out.push(`${I}step(r${n.id})`); out.push(`${I}step(s${n.id})`) }
        node(n.rest, d)
        break
      }
    }
  }
  node(prog.root, 1)
  L.push(`export func run(a: u32, b: u32, c: u32) -> u32 {\n  acc = 0\n  let x0 = a\n  let x1 = b\n  let x2 = c\n${prog.noEnum ? '' : '  let e0 = mk(a)\n  let e1 = mk(b)\n  let e2 = mk(c)\n'}${out.join('\n')}\n  return acc\n}`)
  if (opts.test) L.push(`test "run" {\n${opts.test.map(([a, b, c, r]) => `  assert run(${a}, ${b}, ${c}) == ${r}`).join('\n')}\n}`)
  if (opts.inTest) {
    // the same body in a test, checked against the first input
    const [a, b, c, r] = opts.inTest
    L.push(`test "inline" {\n  acc = 0\n  let x0: u32 = ${a}\n  let x1: u32 = ${b}\n  let x2: u32 = ${c}\n  let e0 = mk(x0)\n  let e1 = mk(x1)\n  let e2 = mk(x2)\n  assert run(${a}, ${b}, ${c}) == ${r}\n}`)
  }
  return L.join('\n') + '\n'
}

// --- interpreter ---
class Brk {} class Cont {} class Ret { constructor(v) { this.v = v } }
export function run(prog, a, b, c) {
  let acc = 0
  const step = (k) => { acc = (Math.imul(acc, 7) + (k >>> 0)) >>> 0 }
  const x = [a, b, c]
  const mkE = (n) => ({ tag: n % NV, n })
  const e = x.map(mkE)
  const cells = [mkE(0), mkE(0), mkE(0)]
  const hashE = (v) => hashModel(v.tag, v.n) >>> 0
  const hvModel = (h, xv) => {
    if (!h) return null
    const arm = h.arms.find((m) => m.v === xv)
    if (arm) { const inner = hvModel(arm.body, xv); return ((inner ?? 0) + arm.val) >>> 0 }
    const inner = hvModel(h.obody, xv); return ((inner ?? 0) + h.oval) >>> 0
  }
  const exec = (n) => {
    switch (n.k) {
      case 'step': step(n.v); break
      case 'deep': step(n.f === 0 ? (x[n.sel] + n.m + n.v) >>> 0 : (Math.trunc((x[n.sel] % 1000) + n.m * 0.5) + n.v) >>> 0); break
      case 'brk': if (x[n.sel] === n.v) throw new Brk(); break
      case 'cont': if (x[n.sel] === n.v) throw new Cont(); break
      case 'ret': if (x[n.sel] === n.v) { step(n.w); throw new Ret(acc) } break
      case 'matchNum': case 'ifChain': { const arm = n.arms.find((m) => m.v === x[n.sel]); exec(arm ? arm.body : n.otherwise); break }
      case 'matchExpr': case 'ifExpr': case 'letMatch': { const arm = n.arms.find((m) => m.v === x[n.sel]); exec(arm ? arm.body : n.otherwise); step(arm ? arm.val : n.oval); break }
      case 'matchEnum': case 'ifLet': {
        const arm = n.arms.find((m) => m.v === e[n.sel].tag)
        if (arm && shape(arm.v)) step(hashE(e[n.sel]))
        exec(arm ? arm.body : n.otherwise)
        break
      }
      case 'for': case 'while': case 'loop':
        for (let i = 0; i < n.times; i++) {
          if (n.k === 'for') step(i)
          try { exec(n.body) } catch (z) { if (z instanceof Brk) break; if (z instanceof Cont) continue; throw z }
        }
        break
      case 'defer':
        try { exec(n.body) } catch (z) { if (z instanceof Brk || z instanceof Cont) { step(n.v); break } step(n.v); throw z }
        step(n.v)
        break
      case 'store': cells[n.slot] = e[n.sel]; e[n.sel] = cells[n.slot]; step(hashE(e[n.sel])); exec(n.body); break
      case 'call': {
        const h = prog.helpers.find((h) => h.id === n.id)
        const ev = e[n.sel], xv = x[n.sel]
        const arm = h.arms.find((m) => m.v === ev.tag)
        if (h.kind === 'arrow') {
          if (arm) { const inner = hvModel(arm.body, xv); step((((inner ?? 0) + arm.val) + (shape(arm.v) ? hashE(ev) : 0)) >>> 0) }
          else { const inner = hvModel(h.obody, xv); step(((inner ?? 0) + h.oval) >>> 0) }
        } else {
          let r = 1, s = 2
          if (arm) { const inner = hvModel(arm.body, xv); r = ((inner ?? 0) + arm.val) >>> 0; s = shape(arm.v) ? hashE(ev) : 3 }
          else { const inner = hvModel(h.obody, xv); r = ((inner ?? 0) + h.oval) >>> 0 }
          step(r); step(s)
        }
        exec(n.rest)
        break
      }
    }
  }
  try { exec(prog.root) } catch (z) { if (!(z instanceof Ret)) throw z; return z.v }
  return acc
}
