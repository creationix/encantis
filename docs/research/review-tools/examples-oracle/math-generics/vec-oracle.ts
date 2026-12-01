// Review oracle for examples/generics/vec.ents and methods.ents: the generic
// vector driven through exported wrappers (appended to copies of the base and
// new files), against a JS model of the new semantics and against the base.
//
// bun vec-oracle.ts <base.wasm> <new.wasm> <methods|vec> [sequences] [seed]
//
// Mode "valid": only operations whose base behaviour is defined (get below
// len, pop of a non-empty vector, cap > 0, allocations with room): base, new
// and model must agree on every result and on top after every operation.
// Mode "full": anything, including get past len, pop of an empty vector,
// vec(u32, 0), allocations with no room, sum_to: new must agree with the
// model; every place base differs is counted by kind.
const [basePath, newPath, kind, seqArg, seedArg] = process.argv.slice(2)
const isMethods = kind === 'methods'
const SEQS = Number(seqArg ?? 2000)
let seed = Number(seedArg ?? 1)
const rnd = () => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return seed >>> 8 }
const pick = (n: number) => rnd() % n

const mk = async (p: string) => {
  const mod = await WebAssembly.compile(new Uint8Array(await Bun.file(p).arrayBuffer()))
  return () => new WebAssembly.Instance(mod, {}).exports as any
}
const [B, N] = await Promise.all([mk(basePath), mk(newPath)])
const SPACE = 4096
const pool = [3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7, 9, 3, 2, 3, 8, 4, 6, 2, 6, 4, 3, 3, 8, 3, 2, 7, 9, 5]

class Model {
  top = 0
  vecs = new Map<number, { w: number; xs: number[]; cap: number }>()
  base = 0 // address of space, learnt from the first t_top/alloc
  alloc(n: number): number | 'trap' {
    this.top = (this.top + 7) & ~7
    if (n > SPACE - this.top) return 'trap'
    const p = this.top
    this.top += n
    return p
  }
}

function call(ex: any, name: string, ...args: any[]): string {
  try {
    const r = ex[name](...args)
    return r === undefined ? 'ok' : String(typeof r === 'number' ? r >>> 0 : r)
  } catch (e: any) {
    return `trap`
  }
}

let mismatches = 0
const baseDiff: Record<string, number> = {}
let opsRun = 0
const note = (k: string) => { baseDiff[k] = (baseDiff[k] ?? 0) + 1 }

for (const mode of (process.env.NOSUMTO ? ['valid'] : ['valid', 'full']) as ('valid' | 'full')[]) {
  for (let s = 0; s < SEQS; s++) {
    const b = B(), n = N()
    const m = new Model()
    const addrs: number[] = [] // vector header addresses (new build)
    const addrsB: number[] = []
    let baseBroken = false // base has diverged in state; stop comparing base for this sequence
    const log: string[] = []
    const steps = 5 + pick(60)
    for (let k = 0; k < steps; k++) {
      const r = pick(100)
      let op = ''
      let rn: string, rb: string, want: string
      if (r < 8 || addrs.length === 0) {
        // a new vector
        let cap = mode === 'valid' ? 1 + pick(12) : pick(10) === 0 ? 0 : pick(20) === 0 ? 300 + pick(2000) : pick(12)
        const w = pick(4) === 0 ? 1 : 4
        op = `vec${w === 1 ? 8 : ''}(${cap})`
        // model: alloc(12) header, then alloc(room * w)
        const room = Math.max(cap, 1)
        const top0 = m.top
        const h = m.alloc(12)
        let ok = h !== 'trap'
        let dataAt: number | 'trap' = 'trap'
        if (ok) { dataAt = m.alloc(room * w); ok = dataAt !== 'trap' }
        if (mode === 'valid' && !ok) { m.top = top0; continue }
        want = ok ? 'addr' : 'trap'
        rn = call(n, w === 1 ? 't_vec8' : 't_vec', cap)
        rb = baseBroken ? 'skip' : call(b, w === 1 ? 't_vec8' : 't_vec', cap)
        if ((rn === 'trap') !== (want === 'trap')) { mismatches++; console.log(`[${mode}] new ${op} = ${rn}, model ${want}`, log.slice(-5)) }
        if (rn !== 'trap') {
          if (m.base === 0) m.base = Number(rn) - (h as number)
          if (Number(rn) !== m.base + (h as number)) { mismatches++; console.log(`[${mode}] new ${op} at ${rn}, model ${m.base + (h as number)}`) }
          addrs.push(Number(rn)); addrsB.push(Number(rb))
          m.vecs.set(Number(rn), { w, xs: [], cap: room })
        }
        if (!baseBroken && rb !== rn) {
          note(cap === 0 ? 'vec cap 0' : 'vec alloc'); baseBroken = true
          if (mode === 'valid') { mismatches++; console.log(`[valid] base ${op} = ${rb}, new ${rn}`) }
        }
        if (cap === 0 && !baseBroken) { note('vec cap 0 (base cap 0)'); baseBroken = true }
        log.push(`${op}=${rn}`)
        if (rn === 'trap') break
        continue
      }
      const vi = pick(addrs.length)
      const v = addrs[vi], vb = addrsB[vi]
      const st = m.vecs.get(v)!
      const w8 = st.w === 1
      if (r < 55) {
        const x = w8 ? pick(256) : pick(5) === 0 ? rnd() >>> 0 : pick(1000)
        op = `push(${vi}, ${x})`
        let want = 'ok'
        const top0 = m.top
        if (st.xs.length === st.cap) {
          const p = m.alloc(st.cap * 2 * st.w)
          if (p === 'trap') want = 'trap'
          else { st.cap *= 2 }
        }
        if (mode === 'valid' && want === 'trap') { m.top = top0; continue }
        if (want === 'ok') st.xs.push(x)
        rn = call(n, w8 ? 't_push8' : 't_push', v, x)
        rb = baseBroken ? 'skip' : call(b, w8 ? 't_push8' : 't_push', vb, x)
        if (rn !== want) { mismatches++; console.log(`[${mode}] new ${op} = ${rn}, model ${want}`, log.slice(-5)) }
        if (!baseBroken && rb !== rn) { note('push alloc trap'); baseBroken = true; if (mode === 'valid') { mismatches++; console.log(`[valid] base ${op} ${rb} new ${rn}`) } }
        if (rn === 'trap' && !baseBroken) {
          // both trapped: base moved top past space, new did not
          const tb = call(b, 't_top'), tn = call(n, 't_top')
          if (tb !== tn) { note('top after a trapping alloc'); baseBroken = true }
        }
      } else if (r < 70) {
        const len = st.xs.length
        const i = mode === 'valid' ? (len === 0 ? -1 : pick(len)) : pick(4) === 0 ? len + pick(3) : len === 0 ? 0 : pick(len)
        if (i < 0) continue
        op = `get(${vi}, ${i})`
        const want = i < len ? String(st.xs[i]) : 'trap'
        rn = call(n, w8 ? 't_get8' : 't_get', v, i)
        rb = baseBroken ? 'skip' : call(b, w8 ? 't_get8' : 't_get', vb, i)
        if (rn !== want) { mismatches++; console.log(`[${mode}] new ${op} = ${rn}, model ${want}`, log.slice(-5)) }
        if (!baseBroken && rb !== rn) { note(i >= len ? 'get past len' : 'get'); if (mode === 'valid' || i < len) { mismatches++; console.log(`[${mode}] base ${op} ${rb} new ${rn}`) } }
      } else if (r < 78 && isMethods && !w8) {
        const len = st.xs.length
        if (mode === 'valid' && len === 0) continue
        op = `pop(${vi})`
        const want = len > 0 ? String(st.xs.pop()) : 'trap'
        rn = call(n, 't_pop', v)
        rb = baseBroken ? 'skip' : call(b, 't_pop', vb)
        if (rn !== want) { mismatches++; console.log(`[${mode}] new ${op} = ${rn}, model ${want}`, log.slice(-5)) }
        if (!baseBroken && rb !== rn) { note(len === 0 ? 'pop empty' : 'pop'); baseBroken = true; if (mode === 'valid' || len > 0) { mismatches++; console.log(`[${mode}] base ${op} ${rb} new ${rn}`) } }
      } else if (r < 86 && !w8) {
        op = `len/cap/sum/items(${vi})`
        const want = [st.xs.length, st.cap, st.xs.reduce((a, c) => (a + c) >>> 0, 0), st.xs.length].join(',')
        rn = ['t_len', 't_cap', 't_sum', 't_items_len'].map(f => call(n, f, v)).join(',')
        rb = baseBroken ? 'skip' : ['t_len', 't_cap', 't_sum', 't_items_len'].map(f => call(b, f, vb)).join(',')
        if (rn !== want) { mismatches++; console.log(`[${mode}] new ${op} = ${rn}, model ${want}`, log.slice(-5)) }
        if (!baseBroken && rb !== rn) { mismatches++; console.log(`[${mode}] base ${op} ${rb} new ${rn}`) }
        if (isMethods) {
          const x = st.xs.length && pick(2) ? st.xs[pick(st.xs.length)] : pick(1000)
          const wantF = String(st.xs.indexOf(x) < 0 ? st.xs.length : st.xs.indexOf(x))
          const fn = call(n, 't_find', v, x)
          if (fn !== wantF) { mismatches++; console.log(`[${mode}] new find(${vi}, ${x}) = ${fn}, model ${wantF}`) }
          if (!baseBroken && call(b, 't_find', vb, x) !== fn) { mismatches++; console.log(`[${mode}] base find differs`) }
        }
      } else if (r < 92 && isMethods) {
        const off = pick(pool.length), len = pick(pool.length - off + 1)
        op = `unique(${off}, ${len})`
        const xs = pool.slice(off, off + len)
        const u = xs.filter((x, i) => xs.indexOf(x) === i)
        const top0 = m.top
        const h = m.alloc(12)
        let ok = h !== 'trap'
        let cap = Math.max(len, 1)
        if (ok) ok = m.alloc(cap * 4) !== 'trap'
        // pushes never grow: unique has at most len elements and room for max(len, 1)
        if (mode === 'valid' && !ok) { m.top = top0; continue }
        rn = call(n, 't_unique', off, len)
        rb = baseBroken ? 'skip' : call(b, 't_unique', off, len)
        if ((rn === 'trap') !== !ok) { mismatches++; console.log(`[${mode}] new ${op} = ${rn}, model ok=${ok}`) }
        if (rn !== 'trap') {
          const got = Array.from({ length: n.t_len(Number(rn)) }, (_, i) => n.t_get(Number(rn), i) >>> 0)
          if (got.join() !== u.join()) { mismatches++; console.log(`[${mode}] new ${op} = [${got}], model [${u}]`) }
          if (n.t_cap(Number(rn)) !== cap) { mismatches++; console.log(`[${mode}] new ${op} cap ${n.t_cap(Number(rn))}, model ${cap}`) }
          addrs.push(Number(rn)); addrsB.push(Number(rb)); m.vecs.set(Number(rn), { w: 4, xs: u.slice(), cap })
        }
        if (!baseBroken && rb !== rn) {
          // len 0: base vec(u32, 0) has cap 0; no push happens, so results agree but layout differs
          note(len === 0 ? 'unique of nothing (cap 0)' : 'unique alloc'); baseBroken = true
          if (mode === 'valid' && len > 0) { mismatches++; console.log(`[valid] base ${op} ${rb} new ${rn}`) }
        }
        if (len === 0 && !baseBroken) { note('unique of nothing (base cap 0)'); baseBroken = true }
        if (rn === 'trap') break
      } else {
        // sum_to
        if (mode === 'valid' && process.env.NOSUMTO) continue
        const cnt = mode === 'valid' ? pick(30) : pick(10) === 0 ? 500 + pick(1000) : pick(60)
        op = `sum_to(${cnt})`
        // model: mark top, vec(u32, 4 or 2), push cnt, restore
        const top0 = m.top
        const initial = isMethods ? 4 : 2
        let ok = m.alloc(12) !== 'trap' && m.alloc(initial * 4) !== 'trap'
        let cap = initial
        for (let i = 0; ok && i < cnt; i++) {
          if (i === cap) { if (m.alloc(cap * 2 * 4) === 'trap') ok = false; else cap *= 2 }
        }
        const want = ok ? String((cnt * (cnt - 1) / 2) >>> 0) : 'trap'
        if (ok) m.top = top0
        if (mode === 'valid' && !ok) { m.top = top0; continue }
        rn = call(n, 'sum_to', cnt)
        rb = baseBroken ? 'skip' : call(b, 'sum_to', cnt)
        if (rn !== want) { mismatches++; console.log(`[${mode}] new ${op} = ${rn}, model ${want}`, log.slice(-5)) }
        if (!baseBroken && rb !== rn) { note('sum_to result'); baseBroken = true }
        if (!baseBroken && call(b, 't_top') !== call(n, 't_top')) { note('sum_to leaves top'); baseBroken = true }
        if (rn === 'trap') break
      }
      opsRun++
      const tn = call(n, 't_top')
      const tm = String(m.top + m.base - (m.base ? m.base : 0) )
      if (m.base && Number(tn) !== m.top) { mismatches++; console.log(`[${mode}] top after ${op}: new ${tn}, model ${m.top}`); break }
      if (mode === 'valid' && !baseBroken && call(b, 't_top') !== tn) { mismatches++; console.log(`[valid] top after ${op}: base ${call(b, 't_top')}, new ${tn}`); break }
      log.push(`${op}=${rn}`)
    }
  }
}
console.log(`${kind}: ${SEQS} sequences per mode, ${opsRun} operations; mismatches against the model or (valid mode) base: ${mismatches}`)
console.log('places base differs (full mode, each ends the base comparison of its sequence except get):', JSON.stringify(baseDiff))
process.exit(mismatches ? 1 : 0)
