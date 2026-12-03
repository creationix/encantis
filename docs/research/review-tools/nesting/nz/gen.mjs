// Nesting generator: chains of every kind nested in one another's arms, last
// else and loop bodies, with an interpreter giving the expected result.
export function rng(seed) {
  let s = (seed * 2654435761) >>> 0 || 1
  return () => {
    s ^= s << 13; s >>>= 0
    s ^= s >>> 17
    s ^= s << 5; s >>>= 0
    return s / 4294967296
  }
}

const NV = 70 // variants of E: V0..V69, every third with a payload
const hasPayload = (k) => k % 3 === 1
export const enumDecl = () => `enum E { ${Array.from({ length: NV }, (_, k) => (hasPayload(k) ? `V${k}(a: u32)` : `V${k}`)).join(', ')} }`

export function genProgram(seed, opts = {}) {
  const R = rng(seed)
  const pick = (a) => a[Math.floor(R() * a.length)]
  const int = (lo, hi) => lo + Math.floor(R() * (hi - lo + 1))
  const chance = (p) => R() < p
  let uid = 0
  const target = opts.target ?? int(90, 160) // a rough WAT depth to aim at
  const kinds = opts.kinds ?? ['matchNum', 'matchEnum', 'ifChain', 'ifLet', 'for', 'while', 'loop', 'defer', 'store', 'matchExpr']
  // A node: { k, ... }; gen returns [node, approxDepth]
  function gen(budget, inLoop, side = false) {
    if (budget <= 2 || (side && chance(0.3))) return [{ k: 'step', v: int(1, 999) }, 0]
    const k = pick(kinds)
    switch (k) {
      case 'matchNum': case 'matchEnum': case 'ifChain': case 'ifLet': case 'matchExpr': {
        const n = Math.min(chance(0.5) ? int(30, 66) : int(2, 30), budget, k === 'matchEnum' || k === 'ifLet' ? NV - 1 : 200)
        const sel = int(0, 2)
        // where the depth goes: the last else, or one arm
        const deepArm = chance(0.6) ? -1 : int(0, n - 1)
        const arms = []
        const used = new Set()
        for (let i = 0; i < n; i++) {
          let v
          do { v = k === 'matchEnum' || k === 'ifLet' ? int(0, NV - 1) : int(0, 80) } while (used.has(v))
          used.add(v)
          const sub = i === deepArm ? gen(budget - (i + 1), inLoop)[0] : chance(0.1) ? gen(Math.min(5, budget - i - 1), inLoop, true)[0] : { k: 'step', v: int(1, 999) }
          arms.push({ v, body: sub })
        }
        const otherwise = deepArm < 0 ? gen(budget - n, inLoop)[0] : { k: 'step', v: int(1, 999) }
        return [{ k, sel, arms, otherwise }, n]
      }
      case 'for': case 'while': case 'loop': {
        const times = int(1, 2)
        const per = k === 'for' ? 3 : 2
        const [body] = gen(budget - per, true)
        return [{ k, times, body, id: uid++ }, per]
      }
      case 'defer': {
        const [body] = gen(budget - 1, inLoop)
        return [{ k: 'defer', v: int(1, 999), body, id: uid++ }, 1]
      }
      case 'store': {
        const sel = int(0, 2)
        const [body] = gen(budget - 2, inLoop)
        return [{ k: 'store', sel, body, id: uid++ }, 2]
      }
    }
  }
  const [root] = gen(target, false)
  return { root, target }
}

// --- source ---
export function emit(prog, opts = {}) {
  const L = []
  L.push('export memory')
  L.push(enumDecl())
  L.push('global acc: u32 = 0')
  L.push('data cells = mut [V0, V0, V0]')
  L.push('func step(k: u32) {\n  acc = acc * 7 + k\n}')
  // mk: a u32 to an E
  L.push(`func mk(n: u32) -> E => match n % ${NV} {\n${Array.from({ length: NV }, (_, k) => `  ${k} => ${hasPayload(k) ? `V${k}(n)` : `V${k}`}`).join('\n')}\n  _ => V0\n}`)
  const ind = (d) => '  '.repeat(d)
  const out = []
  const node = (n, d) => {
    const I = ind(d)
    switch (n.k) {
      case 'step': out.push(`${I}step(${n.v})`); break
      case 'matchNum': {
        out.push(`${I}match x${n.sel} {`)
        for (const a of n.arms) { out.push(`${I}  ${a.v} => {`); node(a.body, d + 2); out.push(`${I}  }`) }
        out.push(`${I}  _ => {`); node(n.otherwise, d + 2); out.push(`${I}  }`)
        out.push(`${I}}`)
        break
      }
      case 'matchExpr': {
        // a match giving a value, its arms arrow bodies, the deep part in a call's argument
        out.push(`${I}step(match x${n.sel} {`)
        for (const a of n.arms) { out.push(`${I}  ${a.v} => {`); node(a.body, d + 2); out.push(`${I}    ${a.v + 1000}`); out.push(`${I}  }`) }
        out.push(`${I}  _ => {`); node(n.otherwise, d + 2); out.push(`${I}    7`); out.push(`${I}  }`)
        out.push(`${I}})`)
        break
      }
      case 'matchEnum': {
        out.push(`${I}match e${n.sel} {`)
        for (const a of n.arms) {
          const pat = hasPayload(a.v) ? `V${a.v}(q${d})` : `V${a.v}`
          out.push(`${I}  ${pat} => {`)
          if (hasPayload(a.v)) out.push(`${I}    step(q${d} % 1000)`)
          node(a.body, d + 2); out.push(`${I}  }`)
        }
        out.push(`${I}  _ => {`); node(n.otherwise, d + 2); out.push(`${I}  }`)
        out.push(`${I}}`)
        break
      }
      case 'ifChain': {
        n.arms.forEach((a, i) => { out.push(`${I}${i === 0 ? 'if' : '} elif'} x${n.sel} == ${a.v} {`); node(a.body, d + 1) })
        out.push(`${I}} else {`); node(n.otherwise, d + 1); out.push(`${I}}`)
        break
      }
      case 'ifLet': {
        n.arms.forEach((a, i) => {
          const pat = hasPayload(a.v) ? `V${a.v}(r${d})` : `V${a.v}`
          out.push(`${I}${i === 0 ? 'if let' : '} elif let'} ${pat} = e${n.sel} {`)
          if (hasPayload(a.v)) out.push(`${I}  step(r${d} % 1000)`)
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
        out.push(`${I}loop {`); out.push(`${I}  l${n.id} += 1`); node(n.body, d + 1); out.push(`${I}  break when l${n.id} >= ${n.times}`); out.push(`${I}}`); break
      case 'defer':
        out.push(`${I}for z${n.id} in 1 {`)
        out.push(`${I}  defer step(${n.v})`); node(n.body, d + 1); out.push(`${I}}`); break
      case 'store':
        // stores a value to memory and matches what it loads back
        out.push(`${I}cells[${n.sel}] = e${n.sel}`)
        out.push(`${I}let back${n.id} = cells[${n.sel}]`)
        out.push(`${I}e${n.sel} = back${n.id}`)
        node(n.body, d)
        break
    }
  }
  node(prog.root, 1)
  L.push(`export func run(a: u32, b: u32, c: u32) -> u32 {\n  acc = 0\n  let x0 = a\n  let x1 = b\n  let x2 = c\n  let e0 = mk(a)\n  let e1 = mk(b)\n  let e2 = mk(c)\n${out.join('\n')}\n  return acc\n}`)
  if (opts.test) L.push(`test "run" {\n${opts.test.map(([a, b, c, r]) => `  assert run(${a}, ${b}, ${c}) == ${r}`).join('\n')}\n}`)
  return L.join('\n') + '\n'
}

// --- interpreter ---
export function run(prog, a, b, c) {
  let acc = 0
  const step = (k) => { acc = (Math.imul(acc, 7) + k) >>> 0 }
  const x = [a, b, c]
  const mkE = (n) => ({ tag: n % NV, a: n })
  const e = x.map(mkE)
  const exec = (n) => {
    switch (n.k) {
      case 'step': step(n.v); break
      case 'matchNum': case 'ifChain': {
        const arm = n.arms.find((m) => m.v === x[n.sel])
        exec(arm ? arm.body : n.otherwise)
        break
      }
      case 'matchExpr': {
        const arm = n.arms.find((m) => m.v === x[n.sel])
        exec(arm ? arm.body : n.otherwise)
        step(arm ? arm.v + 1000 : 7)
        break
      }
      case 'matchEnum': case 'ifLet': {
        const arm = n.arms.find((m) => m.v === e[n.sel].tag)
        if (arm && hasPayload(arm.v)) step(e[n.sel].a % 1000)
        exec(arm ? arm.body : n.otherwise)
        break
      }
      case 'for': for (let i = 0; i < n.times; i++) { step(i); exec(n.body) } break
      case 'while': case 'loop': for (let i = 0; i < n.times; i++) exec(n.body); break
      case 'defer': exec(n.body); step(n.v); break
      case 'store': exec(n.body); break
    }
  }
  exec(prog.root)
  return acc
}
