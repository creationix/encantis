// Generator of small typed Encantis programs with an oracle of its own.
// Every expression carries the static type the reference gives it and a function that computes its value in JS
// (integers as BigInt wrapped to the type, f32 through Math.fround). The programs avoid traps and anything whose
// meaning the reference leaves open; what a level computes must equal what the oracle computes.
//
// usage (as a module): generate(seed, count) -> { text, expected: Record<name, string[]> }

export type Ty = 'i8' | 'u8' | 'i16' | 'u16' | 'i32' | 'u32' | 'i64' | 'u64' | 'f32' | 'f64' | 'bool'
const INTS: Ty[] = ['i8', 'u8', 'i16', 'u16', 'i32', 'u32', 'i64', 'u64']
const bits = (t: Ty) => (t === 'bool' ? 1 : Number(t.slice(1)))
const isInt = (t: Ty) => t[0] === 'i' || t[0] === 'u'
const isFloat = (t: Ty) => t[0] === 'f'
const signed = (t: Ty) => t[0] === 'i'
const norm = (t: Ty, v: bigint) => (signed(t) ? BigInt.asIntN(bits(t), v) : BigInt.asUintN(bits(t), v))
const lo = (t: Ty) => (signed(t) ? -(1n << BigInt(bits(t) - 1)) : 0n)
const hi = (t: Ty) => (signed(t) ? (1n << BigInt(bits(t) - 1)) - 1n : (1n << BigInt(bits(t))) - 1n)

// implicit widening (reference 2.10)
export function widens(from: Ty, to: Ty): boolean {
  if (from === to) return true
  if (from === 'bool' || to === 'bool') return false
  if (isInt(from) && isInt(to)) return bits(from) < bits(to) && (signed(from) === signed(to) || signed(to))
  if (isInt(from) && to === 'f32') return bits(from) <= 16
  if (isInt(from) && to === 'f64') return bits(from) <= 32
  return from === 'f32' && to === 'f64'
}
function widen(v: any, from: Ty, to: Ty): any {
  if (from === to) return v
  if (isInt(from) && isInt(to)) return v
  if (isInt(from)) return Number(v)
  return v
}
// explicit cast
function cast(v: any, from: Ty, to: Ty): any {
  if (from === 'bool') return v ? 1n : 0n
  if (isInt(from) && isInt(to)) return norm(to, v)
  if (isInt(from) && to === 'f64') return Number(v)
  if (isInt(from) && to === 'f32') return Math.fround(Number(v))
  if (to === 'f32') return Math.fround(v)
  return v
}

interface Env { vars: Map<string, any>; g: Record<string, any>; words: bigint[]; bytes: bigint[]; cell: { x: bigint; y: bigint }; flags: boolean[] }
export interface E { src: string; ty: Ty; ev: (env: Env) => any; lit?: boolean }

class Rng {
  s: number
  constructor(seed: number) { this.s = seed >>> 0 || 1 }
  next() { this.s ^= this.s << 13; this.s >>>= 0; this.s ^= this.s >>> 17; this.s ^= this.s << 5; this.s >>>= 0; return this.s }
  n(k: number) { return this.next() % k }
  pick<T>(xs: T[]): T { return xs[this.n(xs.length)] }
  chance(p: number) { return this.n(1000) < p * 1000 }
}

interface Var { name: string; ty: Ty; mutable: boolean }
interface Fn { name: string; params: Var[]; ret: Ty; body: (args: any[], env: Env) => any }

// `3:u8 as u32` does not parse: an annotated literal goes in parentheses before `as`
const paren = (src: string) => (/:\w+\)?$/.test(src) && !src.startsWith('(') ? `(${src})` : /^\(-\d+:\w+\)$/.test(src) ? src : src)
function showLit(t: Ty, v: bigint): string { return v < 0n ? `(${v})` : `${v}` }

class Gen {
  r: Rng
  vars: Var[] = []
  fns: Fn[] = []
  level3: boolean
  // strict: only what 0.2.1 accepts too (no implicit widening anywhere)
  strict: boolean
  uid = 0
  constructor(r: Rng, level3: boolean, strict = false) { this.r = r; this.level3 = level3 && !strict; this.strict = strict }

  intLit(t: Ty): bigint {
    const r = this.r
    const edge = [0n, 1n, 2n, 3n, 7n, hi(t), lo(t), hi(t) - 1n, lo(t) + 1n, 100n, 255n, 256n, 65535n, 65536n].filter((v) => v >= lo(t) && v <= hi(t))
    return r.chance(0.6) ? BigInt(r.n(10)) : r.pick(edge)
  }
  floatLit(): number { return this.r.pick([0.5, 1.5, 2.25, 3.0, 10.0, 0.125, 100.5]) }

  // a bare literal that takes the type of its context
  lit(t: Ty): E {
    if (t === 'bool') { const b = this.r.chance(0.5); return { src: String(b), ty: t, ev: () => b, lit: true } }
    if (isFloat(t)) {
      const f = this.floatLit(); const v = t === 'f32' ? Math.fround(f) : f
      return { src: f.toFixed(3).replace(/0+$/, '0').replace(/\.0$/, '.0'), ty: t, ev: () => v, lit: true }
    }
    const v = this.intLit(t)
    return { src: showLit(t, v), ty: t, ev: () => v, lit: true }
  }

  varsOf(t: Ty): Var[] { return this.vars.filter((v) => v.ty === t) }

  // an expression assignable to `t` where the context states the type (let with a type, return, argument, store)
  genW(t: Ty, d: number): E {
    const r = this.r
    if (r.chance(0.12)) return this.lit(t)
    if (d > 0 && r.chance(0.2)) {
      // branches of a typed if widen to the type (bare literals allowed)
      const c = this.exact('bool', d - 1); const a = this.genW(t, d - 1); const b = this.genW(t, d - 1)
      return { src: `if ${c.src} { ${a.src} } else { ${b.src} }`, ty: t, ev: (e) => (c.ev(e) ? widen(a.ev(e), a.ty, t) : widen(b.ev(e), b.ty, t)) }
    }
    const sources = ([...INTS, 'f32', 'f64', 'bool'] as Ty[]).filter((u) => widens(u, t))
    const u = this.strict || r.chance(0.6) ? t : r.pick(sources)
    const x = this.exact(u, d)
    return { src: x.src, ty: t, ev: (e) => widen(x.ev(e), u, t) }
  }

  // an operand next to an exact operand of type t: an exact expression of t, or a bare literal that takes t
  operand(t: Ty, d: number): E { return this.r.chance(0.25) ? this.lit(t) : this.exact(t, d) }

  // an expression whose static type is exactly `t` (never a bare literal)
  exact(t: Ty, d: number): E {
    const r = this.r
    const vs = this.varsOf(t)
    const leaf = (): E => {
      if (vs.length && r.chance(0.75)) { const v = r.pick(vs); return { src: v.name, ty: t, ev: (e) => e.vars.get(v.name) } }
      if (t === 'bool') { const a = this.exact(r.pick(['i32', 'u32', 'i64', 'u8'] as Ty[]), 0); const b = this.lit(a.ty); return { src: `(${a.src} != ${b.src})`, ty: t, ev: (e) => a.ev(e) !== b.ev(e) } }
      if (isFloat(t)) { const l = this.lit(t); return { src: `${l.src}:${t}`, ty: t, ev: l.ev } }
      const l = this.lit(t)
      return { src: `${l.src.replace(/[()]/g, '')}:${t}`.replace(/^(-\d+:\w+)$/, '($1)'), ty: t, ev: l.ev }
    }
    if (d <= 0) return leaf()
    const k = r.n(100)
    if (t === 'bool') {
      if (k < 45) {
        const u = r.pick([...INTS, 'f64', 'f32'] as Ty[]); const a = this.exact(u, d - 1); const b = this.operand(u, d - 1)
        const op = r.pick(['==', '!=', '<', '<=', '>', '>='])
        const f = (x: any, y: any) => (op === '==' ? x === y : op === '!=' ? x !== y : op === '<' ? x < y : op === '<=' ? x <= y : op === '>' ? x > y : x >= y)
        return { src: `(${a.src} ${op} ${b.src})`, ty: t, ev: (e) => f(a.ev(e), b.ev(e)) }
      }
      if (k < 65) {
        const a = this.exact('bool', d - 1); const b = this.exact('bool', d - 1); const and = r.chance(0.5)
        return { src: `(${a.src} ${and ? '&&' : '||'} ${b.src})`, ty: t, ev: (e) => (and ? a.ev(e) && b.ev(e) : a.ev(e) || b.ev(e)) }
      }
      if (k < 75) { const a = this.exact('bool', d - 1); return { src: `(!${a.src})`, ty: t, ev: (e) => !a.ev(e) } }
      return leaf()
    }
    if (isFloat(t)) {
      const fr = (v: number) => (t === 'f32' ? Math.fround(v) : v)
      if (k < 40) {
        const a = this.exact(t, d - 1); const b = this.operand(t, d - 1); const op = r.pick(['+', '-', '*'])
        return { src: `(${a.src} ${op} ${b.src})`, ty: t, ev: (e) => { const x = a.ev(e); const y = b.ev(e); return fr(op === '+' ? x + y : op === '-' ? x - y : x * y) } }
      }
      if (k < 55 && !this.strict) {
        // an integer operand widens to the float beside it
        const u = r.pick(INTS.filter((i) => widens(i, t))); const a = this.exact(t, d - 1); const b = this.exact(u, d - 1); const op = r.pick(['+', '-', '*'])
        return { src: `(${a.src} ${op} ${b.src})`, ty: t, ev: (e) => { const x = a.ev(e); const y = Number(b.ev(e)); return fr(op === '+' ? x + y : op === '-' ? x - y : x * y) } }
      }
      if (k < 70) {
        const u = r.pick((t === 'f32' ? ['i8', 'u8', 'i16', 'u16', 'i32', 'u32', 'f64'] : ['i8', 'u8', 'i16', 'u16', 'i32', 'u32', 'i64', 'u64', 'f32']) as Ty[])
        const a = this.exact(u, d - 1)
        return { src: `(${paren(a.src)} as ${t})`, ty: t, ev: (e) => cast(a.ev(e), u, t) }
      }
      if (k < 80) { const a = this.exact(t, d - 1); return { src: `abs(${a.src})`, ty: t, ev: (e) => Math.abs(a.ev(e)) } }
      if (k < 88) { const c = this.exact('bool', d - 1); const a = this.exact(t, d - 1); const b = this.exact(t, d - 1); return { src: `(if ${c.src} { ${a.src} } else { ${b.src} })`, ty: t, ev: (e) => (c.ev(e) ? a.ev(e) : b.ev(e)) } }
      return leaf()
    }
    // integers
    const W = BigInt(bits(t))
    if (k < 22) {
      const a = this.exact(t, d - 1); const b = this.operand(t, d - 1); const op = r.pick(['+', '-', '*', '&', '|', '^'])
      const f = (x: bigint, y: bigint) => (op === '+' ? x + y : op === '-' ? x - y : op === '*' ? x * y : op === '&' ? x & y : op === '|' ? x | y : x ^ y)
      return { src: `(${a.src} ${op} ${b.src})`, ty: t, ev: (e) => norm(t, f(a.ev(e), b.ev(e))) }
    }
    if (k < 30 && !this.strict) {
      // a narrower operand widens to the other's type
      const us = INTS.filter((u) => u !== t && widens(u, t))
      if (us.length) {
        const u = r.pick(us); const a = this.exact(t, d - 1); const b = this.exact(u, d - 1); const op = r.pick(['+', '-', '*', '&', '|', '^']); const flip = r.chance(0.5)
        const f = (x: bigint, y: bigint) => (op === '+' ? x + y : op === '-' ? x - y : op === '*' ? x * y : op === '&' ? x & y : op === '|' ? x | y : x ^ y)
        return flip
          ? { src: `(${b.src} ${op} ${a.src})`, ty: t, ev: (e) => { const y = b.ev(e); const x = a.ev(e); return norm(t, f(y, x)) } }
          : { src: `(${a.src} ${op} ${b.src})`, ty: t, ev: (e) => norm(t, f(a.ev(e), b.ev(e))) }
      }
    }
    if (k < 38) {
      const a = this.exact(t, d - 1); const m = BigInt(1 + r.n(7)); const rem = r.chance(0.5)
      // BigInt division truncates toward zero, as the signed wasm division does
      return { src: `(${a.src} ${rem ? '%' : '/'} ${m})`, ty: t, ev: (e) => norm(t, rem ? a.ev(e) % m : a.ev(e) / m) }
    }
    if (k < 48) {
      const a = this.exact(t, d - 1); const n = BigInt(r.n(bits(t))); const op = r.pick(['<<', '>>'])
      return { src: `(${a.src} ${op} ${n})`, ty: t, ev: (e) => norm(t, op === '<<' ? a.ev(e) << n : a.ev(e) >> n) }
    }
    // FZ_NOROT=1 leaves rotations out: 0.2.1 compiled >>> as a shift, which hides every other difference
    if (k < 53 && !process.env.FZ_NOROT) {
      const a = this.exact(t, d - 1); const n = BigInt(1 + r.n(bits(t) - 1)); const left = r.chance(0.5)
      const rot = (x: bigint) => { const u = BigInt.asUintN(bits(t), x); return left ? (u << n) | (u >> (W - n)) : (u >> n) | (u << (W - n)) }
      return { src: `(${a.src} ${left ? '<<<' : '>>>'} ${n})`, ty: t, ev: (e) => norm(t, rot(a.ev(e))) }
    }
    if (k < 58) { const a = this.exact(t, d - 1); return { src: `(~${a.src})`, ty: t, ev: (e) => norm(t, ~a.ev(e)) } }
    if (k < 62 && signed(t)) { const a = this.exact(t, d - 1); return { src: `(-${a.src})`, ty: t, ev: (e) => norm(t, -a.ev(e)) } }
    if (k < 72) {
      const u = r.pick([...INTS, 'bool'] as Ty[]); const a = this.exact(u, d - 1); const fn = r.chance(0.5) && u !== 'bool'
      return { src: fn ? `${t}(${a.src})` : `(${paren(a.src)} as ${t})`, ty: t, ev: (e) => cast(a.ev(e), u, t) }
    }
    if (k < 80) {
      const a = this.exact(t, d - 1); const b = this.operand(t, d - 1); const mx = r.chance(0.5)
      return { src: `${mx ? 'max' : 'min'}(${a.src}, ${b.src})`, ty: t, ev: (e) => { const x = a.ev(e); const y = b.ev(e); return mx ? (x > y ? x : y) : x < y ? x : y } }
    }
    if (k < 83 && signed(t)) { const a = this.exact(t, d - 1); return { src: `abs(${a.src})`, ty: t, ev: (e) => { const x = a.ev(e); return norm(t, x < 0n ? -x : x) } } }
    if (k < 88) { const c = this.exact('bool', d - 1); const a = this.exact(t, d - 1); const b = this.exact(t, d - 1); return { src: `(if ${c.src} { ${a.src} } else { ${b.src} })`, ty: t, ev: (e) => (c.ev(e) ? a.ev(e) : b.ev(e)) } }
    if (k < 92 && t === 'i32') {
      const i = this.exact('u32', d - 1)
      return { src: `words[${i.src} & 3]`, ty: t, ev: (e) => e.words[Number(i.ev(e) & 3n)] }
    }
    if (k < 94 && t === 'u8') {
      const i = this.exact('u32', d - 1)
      return { src: `bytes[${i.src} & 7]`, ty: t, ev: (e) => e.bytes[Number(i.ev(e) & 7n)] }
    }
    if (k < 97) {
      const fs = this.fns.filter((f) => f.ret === t)
      if (fs.length) {
        const f = r.pick(fs); const args = f.params.map((p) => this.genW(p.ty, d - 1))
        return { src: `${f.name}(${args.map((a) => a.src).join(', ')})`, ty: t, ev: (e) => f.body(args.map((a) => a.ev(e)), e) }
      }
    }
    if (k < 99 && (t === 'i32' || t === 'i64')) {
      const s = this.exact(t === 'i32' ? 'u32' : 'u8', d - 1)
      // with no declared type the arms have to be of one type
      const arms = [this.exact(t, d - 1), this.exact(t, d - 1), this.exact(t, d - 1)]
      return { src: `(match ${s.src} & 3 {\n    0 => ${arms[0].src}\n    1 => ${arms[1].src}\n    _ => ${arms[2].src}\n  })`, ty: t, ev: (e) => { const v = s.ev(e) & 3n; return (v === 0n ? arms[0] : v === 1n ? arms[1] : arms[2]).ev(e) } }
    }
    return leaf()
  }
}

type Stmt = { src: string; run: (env: Env) => void }

function genBody(g: Gen, ret: Ty, n: number): { src: string; run: (env: Env) => any } {
  const r = g.r
  const stmts: Stmt[] = []
  const block = (count: number, depth: number): Stmt[] => {
    const out: Stmt[] = []
    for (let i = 0; i < count; i++) {
      const k = r.n(100)
      const muts = g.vars.filter((v) => v.mutable)
      if (k < 30 || !muts.length) {
        const t = r.pick([...INTS, 'f32', 'f64', 'bool'] as Ty[]); const name = `v${g.uid++}`
        const typed = r.chance(0.5)
        if (typed) {
          const x = g.genW(t, 3)
          out.push({ src: `let ${name}: ${t} = ${x.src}`, run: (e) => { e.vars.set(name, x.ev(e)) } })
        } else {
          const x = g.exact(t, 3)
          out.push({ src: `let ${name} = ${x.src}`, run: (e) => { e.vars.set(name, x.ev(e)) } })
        }
        // A let inside a nested block is still a local of the function, but may not have run: only one at the
        // top is used afterwards. One without a type may have a ranged type, so it is never assigned again.
        if (depth === 0) g.vars.push({ name, ty: t, mutable: typed })
      } else if (k < 45) {
        const v = r.pick(muts); const x = g.genW(v.ty, 3)
        out.push({ src: `${v.name} = ${x.src}`, run: (e) => { e.vars.set(v.name, x.ev(e)) } })
      } else if (k < 60) {
        const v = r.pick(muts)
        if (isInt(v.ty)) {
          const op = r.pick(['+=', '-=', '*=', '&=', '|=', '^=']); const x = g.genW(v.ty, 2)
          const f = (a: bigint, b: bigint) => (op === '+=' ? a + b : op === '-=' ? a - b : op === '*=' ? a * b : op === '&=' ? a & b : op === '|=' ? a | b : a ^ b)
          out.push({ src: `${v.name} ${op} ${x.src}`, run: (e) => { const cur = e.vars.get(v.name); e.vars.set(v.name, norm(v.ty, f(cur, x.ev(e)))) } })
        } else if (isFloat(v.ty)) {
          const x = g.genW(v.ty, 2); const fr = (a: number) => (v.ty === 'f32' ? Math.fround(a) : a)
          out.push({ src: `${v.name} += ${x.src}`, run: (e) => { const cur = e.vars.get(v.name); e.vars.set(v.name, fr(cur + x.ev(e))) } })
        } else {
          const x = g.exact('bool', 2)
          out.push({ src: `${v.name} = ${x.src}`, run: (e) => { e.vars.set(v.name, x.ev(e)) } })
        }
      } else if (k < 68) {
        const i = g.exact('u32', 2); const x = g.genW('i32', 3)
        out.push({ src: `words[${i.src} & 3] = ${x.src}`, run: (e) => { const at = Number(i.ev(e) & 3n); e.words[at] = x.ev(e) } })
      } else if (k < 74) {
        const i = g.exact('u32', 2); const x = g.genW('u8', 3)
        out.push({ src: `bytes[${i.src} & 7] = ${x.src}`, run: (e) => { const at = Number(i.ev(e) & 7n); e.bytes[at] = x.ev(e) } })
      } else if (k < 80) {
        const t = r.pick(['i32', 'i64'] as Ty[]); const x = g.genW(t, 3); const name = t === 'i32' ? 'ga' : 'gb'
        out.push({ src: `${name} = ${x.src}`, run: (e) => { e.g[name] = x.ev(e) } })
      } else if (k < 88 && depth < 2) {
        const c = g.exact('bool', 3); const a = block(1 + r.n(2), depth + 1); const b = r.chance(0.6) ? block(1 + r.n(2), depth + 1) : null
        out.push({
          src: `if ${c.src} {\n${a.map((s) => `    ${s.src}`).join('\n')}\n  }${b ? ` else {\n${b.map((s) => `    ${s.src}`).join('\n')}\n  }` : ''}`,
          run: (e) => { if (c.ev(e)) for (const s of a) s.run(e); else if (b) for (const s of b) s.run(e) },
        })
      } else if (k < 93 && g.level3) {
        // a struct through a pointer: all of its fields are stored and read back
        const x = g.genW('i32', 2); const y = g.genW('i64', 2)
        out.push({ src: `cell.* = P(${x.src}, ${y.src})`, run: (e) => { const a = x.ev(e); const b = y.ev(e); e.cell = { x: a, y: b } } })
      } else if (k < 97 && g.level3) {
        const i = g.exact('u32', 2); const x = g.exact('bool', 2)
        out.push({ src: `flags[${i.src} & 3] = ${x.src}`, run: (e) => { const at = Number(i.ev(e) & 3n); e.flags[at] = x.ev(e) } })
      } else {
        const v = r.pick(muts.filter((m) => isInt(m.ty)).concat(muts).slice(0, 1))
        if (v && isInt(v.ty)) {
          const name = `k${g.uid++}`; const x = g.genW(v.ty, 2)
          out.push({
            src: `let ${name}: u32 = 0\n  while ${name} < 3 {\n    ${v.name} += ${x.src}\n    ${name} += 1\n  }`,
            run: (e) => { for (let q = 0; q < 3; q++) e.vars.set(v.name, norm(v.ty, e.vars.get(v.name) + x.ev(e))) },
          })
        }
      }
    }
    return out
  }
  stmts.push(...block(n, 0))
  const tail: E[] = []
  // fold state the body wrote into the result so that every store is observed
  const res = g.genW(ret, 3)
  return {
    src: `${stmts.map((s) => `  ${s.src}`).join('\n')}\n  return ${res.src}`,
    run: (e) => { for (const s of stmts) s.run(e); void tail; return res.ev(e) },
  }
}

const PARAMS: Var[] = [
  { name: 'a', ty: 'i32', mutable: true }, { name: 'b', ty: 'u32', mutable: true }, { name: 'c', ty: 'i64', mutable: true }, { name: 'd', ty: 'u64', mutable: true },
  { name: 'x', ty: 'f64', mutable: true }, { name: 'y', ty: 'f32', mutable: true }, { name: 'n', ty: 'u8', mutable: true }, { name: 'm', ty: 'i8', mutable: true },
  { name: 's', ty: 'i16', mutable: true }, { name: 'w', ty: 'u16', mutable: true }, { name: 't', ty: 'bool', mutable: true },
]
const ARGS: any[][] = [
  [5n, 7n, -3n, 9n, 1.5, 2.5, 200n, -100n, -300n, 60000n, true],
  [-2147483648n, 4294967295n, -9223372036854775808n, 18446744073709551615n, -0.25, 1024.5, 255n, -128n, 32767n, 65535n, false],
  [123456789n, 2147483648n, 4294967296n, 1n, 100.125, -3.5, 0n, 127n, -32768n, 1n, true],
]
const jsArg = (t: Ty, v: any): string => (t === 'bool' ? (v ? '1' : '0') : isFloat(t) ? String(v) : bits(t) === 64 ? `${BigInt.asIntN(64, v)}n` : String(v))
export const jsOut = (t: Ty, v: any): string =>
  t === 'bool' ? (v ? '1' : '0') : isFloat(t) ? (Object.is(v, -0) ? '0' : String(v)) : bits(t) === 64 ? `${BigInt.asIntN(64, v)}` : String(Number(BigInt.asIntN(32, v)))

export function generate(seed: number, count: number, level3 = true, strict = false): { text: string; expected: Record<string, string[]> } {
  const r = new Rng(seed)
  let text = ''
  const expected: Record<string, string[]> = {}
  for (let p = 0; p < count; p++) {
    const g = new Gen(r, level3 && r.chance(0.5), strict)
    const name = `s${seed}p${p}`
    let src = `export memory 1\ntype P = (x: i32, y: i64)\ndata words: *mut [4]i32 = mut [11, -22, 33, -44]\ndata bytes: *mut [8]u8 = mut [1, 2, 3, 4, 250, 251, 252, 253]\n`
    if (g.level3) src += `data cellmem = mut [0:u8; 16]\ndata flags: *mut [4]bool = mut [false, true, false, true]\nglobal cell: *mut P = 0 as *mut P\n`
    src += `global ga: i32 = 5\nglobal gb: i64 = -7\n`
    // two helpers, each a function of its parameters only
    for (let h = 0; h < 2; h++) {
      const ret = r.pick([...INTS, 'f64', 'bool'] as Ty[])
      const params: Var[] = Array.from({ length: 1 + r.n(3) }, (_, i) => ({ name: `p${i}`, ty: r.pick([...INTS, 'f64', 'f32', 'bool'] as Ty[]), mutable: false }))
      const hg = new Gen(r, false, strict); hg.vars = params; hg.fns = [...g.fns]
      const body = hg.genW(ret, 3)
      // a helper reads no memory and no global: only its parameters
      const pure = !/words\[|bytes\[/.test(body.src)
      const fn: Fn = { name: `h${h}`, params, ret, body: (args, env) => { const e2: Env = { ...env, vars: new Map(params.map((q, i) => [q.name, args[i]])) }; return body.ev(e2) } }
      src += `func h${h}(${params.map((q) => `${q.name}: ${q.ty}`).join(', ')}) -> ${ret} => ${body.src}\n`
      if (pure) g.fns.push(fn)
    }
    const ret = r.pick([...INTS, 'f64', 'f32', 'bool'] as Ty[])
    g.vars = PARAMS.map((v) => ({ ...v }))
    const body = genBody(g, ret, 3 + r.n(5))
    src += `export func f(${PARAMS.map((v) => `${v.name}: ${v.ty}`).join(', ')}) -> ${ret} {\n${g.level3 ? '  cell = cellmem as *mut P\n' : ''}${body.src}\n}\n`
    // what the body left behind, read back through exports
    src += `export func rw(i: u32) -> i32 => words[i & 3]\nexport func rb(i: u32) -> u8 => bytes[i & 7]\nexport func rga() -> i32 => ga\nexport func rgb() -> i64 => gb\n`
    if (g.level3) src += `export func rcx() -> i32 => cell.x\nexport func rcy() -> i64 => cell.y\nexport func rf(i: u32) -> bool => flags[i & 3]\n`
    const exp: string[] = []
    // one instance, three calls in order: state carries over, in the oracle too
    const env: Env = { vars: new Map(), g: { ga: 5n, gb: -7n }, words: [11n, -22n, 33n, -44n], bytes: [1n, 2n, 3n, 4n, 250n, 251n, 252n, 253n], cell: { x: 0n, y: 0n }, flags: [false, true, false, true] }
    let ok = true
    for (const args of ARGS) {
      env.vars = new Map(PARAMS.map((v, i) => [v.name, args[i]]))
      let out: string
      try { out = jsOut(ret, body.run(env)) } catch (e) { ok = false; break }
      const state = [...env.words.map((v) => jsOut('i32', v)), ...env.bytes.map((v) => jsOut('u8', v)), jsOut('i32', env.g.ga), jsOut('i64', env.g.gb)]
      if (g.level3) state.push(jsOut('i32', env.cell.x), jsOut('i64', env.cell.y), ...env.flags.map((v) => (v ? '1' : '0')))
      const call = `e.f(${PARAMS.map((v, i) => jsArg(v.ty, args[i])).join(', ')})`
      const reads = `[0,1,2,3].map(i => e.rw(i)), [0,1,2,3,4,5,6,7].map(i => e.rb(i)), e.rga(), e.rgb()${g.level3 ? ', e.rcx(), e.rcy(), [0,1,2,3].map(i => e.rf(i))' : ''}`
      src += `//> [${call}, ${reads}].flat().join(' ')\n`
      exp.push([out, ...state].join(' '))
    }
    if (!ok) { p--; continue }
    text += `### ${name}\n${src}`
    expected[name] = exp
  }
  return { text, expected }
}

if (import.meta.main) {
  const { text, expected } = generate(Number(process.argv[2] ?? 1), Number(process.argv[3] ?? 3))
  console.log(text)
  console.log(JSON.stringify(expected, null, 1))
}
