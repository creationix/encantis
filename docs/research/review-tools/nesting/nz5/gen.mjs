// nz5: conditions of every shape nested in one another: || and && chains, !, match and if as bool
// values, if/elif, while with such conditions, loops, matches; an interpreter gives the result.
export function rng(seed) {
  let s = (seed * 2654435761) >>> 0 || 1
  return () => { s ^= s << 13; s >>>= 0; s ^= s >>> 17; s ^= s << 5; s >>>= 0; return s / 4294967296 }
}
export function genProgram(seed, opts = {}) {
  const R = rng(seed)
  const int = (lo, hi) => lo + Math.floor(R() * (hi - lo + 1))
  const chance = (p) => R() < p
  const pick = (a) => a[Math.floor(R() * a.length)]
  let uid = 0
  const target = opts.target ?? int(3000, 9000)
  const fl = opts.floats ?? 0.3
  // a bool expression with about `budget` units of nesting under it
  function B(budget, srcDepth) {
    if (budget < 60 || srcDepth > 40 || chance(0.08)) return leaf()
    const k = pick(['or', 'and', 'or', 'and', 'not', 'match', 'if', 'chainMix'])
    switch (k) {
      case 'or': case 'and': case 'chainMix': {
        const n = Math.max(2, Math.min(int(2, 250), Math.floor(budget / 28)))
        const deep = chance(0.6) ? 0 : int(0, n - 1)
        const items = []
        for (let i = 0; i < n; i++) items.push(i === deep ? B(budget - 28 * (n - i), srcDepth + 1) : leaf())
        const ops = items.slice(1).map(() => k === 'chainMix' ? pick(['||', '&&']) : k === 'or' ? '||' : '&&')
        return { k: 'chain', items, ops }
      }
      case 'not': return { k: 'not', e: B(budget - 30, srcDepth + 1) }
      case 'match': {
        const n = int(1, 70)
        const sel = int(0, 2)
        const used = new Set()
        const arms = []
        const deep = int(0, n)
        for (let i = 0; i < n; i++) { let v; do { v = int(0, 90) } while (used.has(v)); used.add(v); arms.push({ v, e: i === deep ? B(budget - 46 * (i + 1), srcDepth + 1) : leaf() }) }
        return { k: 'match', sel, arms, other: deep === n ? B(budget - 46 * n, srcDepth + 1) : leaf() }
      }
      case 'if': {
        const w = int(0, 2)
        const parts = [leaf(), leaf(), leaf()]
        parts[w] = B(budget - 46, srcDepth + 1)
        return { k: 'if', c: parts[0], t: parts[1], e: parts[2] }
      }
    }
  }
  function leaf() {
    const sel = int(0, 2)
    if (chance(fl)) return { k: 'flt', sel, v: int(0, 90) + 0.5, op: pick(['<', '>', '==', '!=']) }
    return { k: 'cmp', sel, v: int(0, 90), op: pick(['==', '!=', '<', '>=']) }
  }
  function S(budget, srcDepth) {
    if (budget < 100 || srcDepth > 30 || chance(0.1)) return { k: 'step', v: int(1, 999) }
    const k = pick(['if', 'elif', 'while', 'for', 'match', 'seq', 'if', 'elif'])
    switch (k) {
      case 'if': return { k: 'if', c: B(int(0, budget - 46), srcDepth + 1), body: S(budget - 46, srcDepth + 1), v: int(1, 999) }
      case 'elif': {
        const n = int(2, 60)
        const deep = int(0, n)
        const arms = []
        for (let i = 0; i < n; i++) arms.push({ c: i === deep && chance(0.5) ? B(budget - 46 * (i + 1), srcDepth + 1) : leaf(), body: i === deep ? S(budget - 46 * (i + 1), srcDepth + 1) : { k: 'step', v: int(1, 999) } })
        return { k: 'elif', arms, other: deep === n ? S(budget - 46 * n, srcDepth + 1) : { k: 'step', v: int(1, 999) } }
      }
      case 'while': return { k: 'while', id: uid++, n: int(1, 3), c: chance(0.7) ? B(int(0, budget - 100), srcDepth + 1) : null, body: S(budget - 100, srcDepth + 1) }
      case 'for': return { k: 'for', id: uid++, n: int(1, 3), body: S(budget - 150, srcDepth + 1) }
      case 'match': {
        const n = int(1, 70)
        const sel = int(0, 2)
        const used = new Set()
        const arms = []
        const deep = int(0, n)
        for (let i = 0; i < n; i++) { let v; do { v = int(0, 90) } while (used.has(v)); used.add(v); arms.push({ v, body: i === deep ? S(budget - 46 * (i + 1), srcDepth + 1) : { k: 'step', v: int(1, 999) } }) }
        return { k: 'match', sel, arms, other: deep === n ? S(budget - 46 * n, srcDepth + 1) : { k: 'step', v: int(1, 999) } }
      }
      case 'seq': return { k: 'seq', a: S(Math.floor(budget / 2), srcDepth), b: S(budget, srcDepth) }
    }
  }
  return { root: S(target, 0), target }
}
export function emit(prog, tests) {
  const out = []
  const be = (e) => {
    switch (e.k) {
      case 'cmp': return `x${e.sel} ${e.op} ${e.v}`
      case 'flt': return `(x${e.sel} as f64) ${e.op} ${e.v.toFixed(1)}`
      case 'chain': return `(${e.items.map((it, i) => (i ? ` ${e.ops[i - 1]} ` : '') + be(it)).join('')})`
      case 'not': return `!(${be(e.e)})`
      case 'match': return `(match x${e.sel} { ${e.arms.map((a) => `${a.v} => ${be(a.e)}`).join(', ')}, _ => ${be(e.other)} })`
      case 'if': return `(if ${be(e.c)} { ${be(e.t)} } else { ${be(e.e)} })`
    }
  }
  const st = (s, d) => {
    const I = '  '.repeat(d)
    switch (s.k) {
      case 'step': out.push(`${I}step(${s.v})`); break
      case 'seq': st(s.a, d); st(s.b, d); break
      case 'if': out.push(`${I}if ${be(s.c)} {`); st(s.body, d + 1); out.push(`${I}} else {`); out.push(`${I}  step(${s.v})`); out.push(`${I}}`); break
      case 'elif': s.arms.forEach((a, i) => { out.push(`${I}${i ? '} elif' : 'if'} ${be(a.c)} {`); st(a.body, d + 1) }); out.push(`${I}} else {`); st(s.other, d + 1); out.push(`${I}}`); break
      case 'while': out.push(`${I}let w${s.id}: u32 = 0`); out.push(`${I}while w${s.id} < ${s.n}${s.c ? ` && ${be(s.c)}` : ''} {`); out.push(`${I}  w${s.id} += 1`); st(s.body, d + 1); out.push(`${I}}`); break
      case 'for': out.push(`${I}for i${s.id} in ${s.n} {`); out.push(`${I}  step(i${s.id})`); st(s.body, d + 1); out.push(`${I}}`); break
      case 'match': out.push(`${I}match x${s.sel} {`); s.arms.forEach((a) => { out.push(`${I}  ${a.v} => {`); st(a.body, d + 2); out.push(`${I}  }`) }); out.push(`${I}  _ => {`); st(s.other, d + 2); out.push(`${I}  }`); out.push(`${I}}`); break
    }
  }
  st(prog.root, 1)
  const L = ['global acc: u32 = 0', 'func step(k: u32) {\n  acc = acc * 7 + k\n}']
  L.push(`export func run(x0: u32, x1: u32, x2: u32) -> u32 {\n  acc = 0\n${out.join('\n')}\n  return acc\n}`)
  if (tests) L.push(`test "run" {\n${tests.map(([a, b, c, r]) => `  assert run(${a}, ${b}, ${c}) == ${r}`).join('\n')}\n}`)
  return L.join('\n') + '\n'
}
export function run(prog, x0, x1, x2) {
  const x = [x0, x1, x2]
  let acc = 0
  const step = (k) => { acc = (Math.imul(acc, 7) + (k >>> 0)) >>> 0 }
  const cmp = (a, op, b) => op === '==' ? a === b : op === '!=' ? a !== b : op === '<' ? a < b : op === '>' ? a > b : a >= b
  const be = (e) => {
    switch (e.k) {
      case 'cmp': case 'flt': return cmp(x[e.sel], e.op, e.v)
      case 'chain': { const groups = [[e.items[0]]]; for (let i = 1; i < e.items.length; i++) { if (e.ops[i - 1] === '||') groups.push([e.items[i]]); else groups[groups.length - 1].push(e.items[i]) } return groups.some((g) => g.every((it) => be(it))) }
      case 'not': return !be(e.e)
      case 'match': { const a = e.arms.find((a) => a.v === x[e.sel]); return be(a ? a.e : e.other) }
      case 'if': return be(e.c) ? be(e.t) : be(e.e)
    }
  }
  const st = (s) => {
    switch (s.k) {
      case 'step': step(s.v); break
      case 'seq': st(s.a); st(s.b); break
      case 'if': if (be(s.c)) st(s.body); else step(s.v); break
      case 'elif': { const a = s.arms.find((a) => be(a.c)); st(a ? a.body : s.other); break }
      case 'while': { let w = 0; while (w < s.n && (!s.c || be(s.c))) { w++; st(s.body) } break }
      case 'for': for (let i = 0; i < s.n; i++) { step(i); st(s.body) } break
      case 'match': { const a = s.arms.find((a) => a.v === x[s.sel]); st(a ? a.body : s.other); break }
    }
  }
  st(prog.root)
  return acc
}
