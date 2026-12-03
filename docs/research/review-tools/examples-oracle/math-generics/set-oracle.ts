// Review oracle for examples/generics/set.ents: hashset/add/has/count for u32
// keys and []u32 keys, through exported wrappers appended to copies of the
// base and new files, against a JS model of the new semantics (open
// addressing, linear probing, the same hash functions) and against base.
//
// bun set-oracle.ts <base.wasm> <new.wasm> [sequences] [seed]
//
// Base is compared until its state can differ: a set whose last empty slot
// new refuses to fill (base fills it, and then hangs on any absent key, so it
// is not called again), or an allocation new refuses for want of room.
const [basePath, newPath, seqArg, seedArg] = process.argv.slice(2)
const SEQS = Number(seqArg ?? 2000)
let seed = Number(seedArg ?? 1)
const rnd = () => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return seed >>> 8 }
const pick = (n: number) => rnd() % n
const mk = async (p: string) => {
  const mod = await WebAssembly.compile(new Uint8Array(await Bun.file(p).arrayBuffer()))
  return () => new WebAssembly.Instance(mod, {}).exports as any
}
const [B, N] = await Promise.all([mk(basePath), mk(newPath)])
const SPACE = 8192
const pool = [3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7, 9, 3, 2, 3, 8, 4, 6, 2, 6, 4, 3, 3, 8, 3, 2, 7, 9, 5]
const hashU32 = (k: number) => { let h = Math.imul((k ^ (k >>> 16)) >>> 0, 0x45d9f3b) >>> 0; h = (h ^ (h >>> 16)) >>> 0; return h }
const hashS = (ws: number[]) => { let h = 0x811c9dc5; for (const w of ws) h = Math.imul((h ^ w) >>> 0, 0x01000193) >>> 0; return h }

type MSet = { size: number; mask: number; slots: (null | { h: number; k: string })[]; count: number; slice: boolean; baseOk: boolean }
function slot(s: MSet, h: number, k: string): number {
  let i = h & s.mask
  for (let n = 0; n <= s.size; n++) {
    const e = s.slots[i]
    if (!e) return i
    if (e.h === h && e.k === k) return i
    i = (i + 1) & s.mask
  }
  return -1 // full: the wasm loops forever
}
const call = (ex: any, name: string, ...args: any[]) => {
  try { const r = ex[name](...args); return typeof r === 'number' ? String(r >>> 0) : String(r) } catch { return 'trap' }
}
let mismatches = 0, ops = 0, fullTraps = 0, baseCut: Record<string, number> = {}
for (let q = 0; q < SEQS; q++) {
  const b = B(), n = N()
  let top = 0
  let baseAlive = true
  const sets: { a: number; ab: number; m: MSet }[] = []
  const steps = 5 + pick(120)
  for (let k = 0; k < steps; k++) {
    const r = pick(100)
    if (r < 6 || sets.length === 0) {
      const slice = pick(3) === 0
      const bits = pick(15) === 0 ? pick(12) : pick(6)
      const size = (1 << (bits % 32)) >>> 0
      const slotNew = slice ? 13 : 9
      const okH = 12 <= SPACE - top
      const top1 = top + 12
      const okS = okH && size * slotNew <= SPACE - top1
      const want = okS ? 'addr' : 'trap'
      const rn = call(n, slice ? 't_news' : 't_new', bits)
      if ((rn === 'trap') !== (want === 'trap')) { mismatches++; console.log(`new hashset(${bits}) = ${rn}, model ${want} (top ${top})`) }
      if (rn === 'trap') { if (baseAlive) baseCut['hashset with no room'] = (baseCut['hashset with no room'] ?? 0) + 1; break }
      top = top1 + size * slotNew
      // base: its slots are bigger; compare it only while its sets lie in space
      let rb = 'skip'
      if (baseAlive) {
        rb = call(b, slice ? 't_news' : 't_new', bits)
        const topB = Number(call(b, 't_top'))
        if (topB > SPACE) { baseAlive = false; baseCut['base set past space'] = (baseCut['base set past space'] ?? 0) + 1 }
      }
      sets.push({ a: Number(rn), ab: Number(rb), m: { size, mask: size - 1, slots: Array(size).fill(null), count: 0, slice, baseOk: baseAlive } })
      continue
    }
    const si = pick(sets.length)
    const { a, ab, m } = sets[si]
    let key: string, args: number[], h: number
    if (m.slice) {
      const off = pick(pool.length), len = pick(Math.min(4, pool.length - off) + 1)
      const ws = pool.slice(off, off + len)
      key = ws.join(','); args = [off, len]; h = hashS(ws)
    } else {
      const x = pick(4) === 0 ? rnd() >>> 0 : pick(3) === 0 ? 0 : pick(40)
      key = String(x); args = [x]; h = hashU32(x)
    }
    const i = slot(m, h, key)
    if (r < 60) {
      // add
      let want: string
      if (i >= 0 && m.slots[i]) want = '0'
      else if (m.count >= m.mask) want = 'trap'
      else { want = '1'; m.slots[i] = { h, k: key }; m.count++ }
      const rn = call(n, m.slice ? 't_adds' : 't_add', a, ...args)
      if (rn !== want) { mismatches++; console.log(`new add(${si}, ${key}) = ${rn}, model ${want}`) }
      if (want === 'trap') fullTraps++
      if (m.baseOk && baseAlive) {
        if (want === 'trap') { m.baseOk = false; baseCut['add to the last empty slot'] = (baseCut['add to the last empty slot'] ?? 0) + 1 }
        else {
          const rb = call(b, m.slice ? 't_adds' : 't_add', ab, ...args)
          if (rb !== rn) { mismatches++; console.log(`base add(${si}, ${key}) = ${rb}, new ${rn}`) }
        }
      }
      if (rn === 'trap') { sets.splice(si, 1) } // the set is full: stop using it (a trap ends the call)
    } else if (r < 92) {
      const want = i >= 0 && !!m.slots[i] ? '1' : '0'
      const rn = call(n, m.slice ? 't_hass' : 't_has', a, ...args)
      if (rn !== want) { mismatches++; console.log(`new has(${si}, ${key}) = ${rn}, model ${want}`) }
      if (m.baseOk && baseAlive) {
        const rb = call(b, m.slice ? 't_hass' : 't_has', ab, ...args)
        if (rb !== rn) { mismatches++; console.log(`base has(${si}, ${key}) = ${rb}, new ${rn}`) }
      }
    } else {
      const rn = call(n, m.slice ? 't_counts' : 't_count', a)
      if (rn !== String(m.count)) { mismatches++; console.log(`new count(${si}) = ${rn}, model ${m.count}`) }
      if (m.baseOk && baseAlive) {
        const rb = call(b, m.slice ? 't_counts' : 't_count', ab)
        if (rb !== rn) { mismatches++; console.log(`base count = ${rb}, new ${rn}`) }
      }
    }
    ops++
    if (Number(call(n, 't_top')) !== top) { mismatches++; console.log(`top new ${call(n, 't_top')} model ${top}`); break }
  }
}
console.log(`set: ${SEQS} sequences, ${ops} operations, ${fullTraps} adds refused on a set with one empty slot left; mismatches: ${mismatches}`)
console.log('base comparison cut short:', JSON.stringify(baseCut))
process.exit(mismatches ? 1 : 0)
