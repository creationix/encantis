// Oracle for examples/generics/sort.ents: bun sort-oracle.ts <base.wasm> <new.wasm>
//
// Random arrays of i32 written at an address of free memory on fresh
// instances, sorted by both builds:
// - sort_up: the same array in both, and JavaScript's stable sort ascending;
// - sort_ids with ids from 0 to 5: the same in both, and a stable sort by
//   cost, highest first;
// - sort_ids with any ids: the new build against a stable sort by
//   costs[(id as u32) % 6]; the base build read past the table for these.
const costs = [5, 1, 5, 3, 1, 9]
const [basePath, newPath] = process.argv.slice(2)
const mk = async (p: string) => {
  const mod = await WebAssembly.compile(new Uint8Array(await Bun.file(p).arrayBuffer()))
  return () => {
    const ex = new WebAssembly.Instance(mod, {}).exports as any
    const mem = (ex.memory ?? null) as WebAssembly.Memory | null
    return { ex, mem }
  }
}
// The builds export no memory: read it through a wrapper module built from the
// same bytes with an export added.
import { exposeInternals } from '../wasm-info.ts'
const mkx = async (p: string) => {
  const { bytes } = exposeInternals(new Uint8Array(await Bun.file(p).arrayBuffer()), { memory: true, globals: false })
  const mod = await WebAssembly.compile(bytes)
  return () => {
    const ex = new WebAssembly.Instance(mod, {}).exports as any
    return { ex, mem: (ex.memory ?? ex.__oracle_memory) as WebAssembly.Memory }
  }
}
const [B, N] = await Promise.all([mkx(basePath), mkx(newPath)])
let seed = 99
const rnd = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed }
const at = 4096
const run = (mk: typeof B, f: string, xs: number[]) => {
  const { ex, mem } = mk()
  const v = new Int32Array(mem.buffer, at, xs.length)
  v.set(xs)
  ex[f](at, xs.length)
  return Array.from(new Int32Array(mem.buffer, at, xs.length))
}
const stable = (xs: number[], key: (x: number) => number, desc: boolean) =>
  xs.map((x, i) => [x, i]).sort((p, q) => (desc ? key(q[0]) - key(p[0]) : key(p[0]) - key(q[0])) || p[1] - q[1]).map(p => p[0])
let bad = 0
const counts = { up: 0, idsIn: 0, idsAny: 0, baseDiffers: 0 }
for (let k = 0; k < 3000; k++) {
  const n = rnd() % 40
  const any = Array.from({ length: n }, () => (rnd() << 1) | (rnd() & 1))
  const inRange = Array.from({ length: n }, () => rnd() % 6)
  const up = [run(B, 'sort_up', any), run(N, 'sort_up', any), stable(any, x => x, false)]
  counts.up++
  if (JSON.stringify(up[0]) !== JSON.stringify(up[1]) || JSON.stringify(up[1]) !== JSON.stringify(up[2])) { bad++; if (bad < 5) console.log('sort_up', any, up) }
  const ids = [run(B, 'sort_ids', inRange), run(N, 'sort_ids', inRange), stable(inRange, x => costs[x], true)]
  counts.idsIn++
  if (JSON.stringify(ids[0]) !== JSON.stringify(ids[1]) || JSON.stringify(ids[1]) !== JSON.stringify(ids[2])) { bad++; if (bad < 5) console.log('sort_ids', inRange, ids) }
  let nb: string
  try { nb = JSON.stringify(run(B, 'sort_ids', any)) } catch { nb = 'trap' }
  const nn = run(N, 'sort_ids', any)
  counts.idsAny++
  if (JSON.stringify(nn) !== JSON.stringify(stable(any, x => costs[(x >>> 0) % 6], true))) { bad++; if (bad < 5) console.log('sort_ids any', any, nn) }
  if (nb !== JSON.stringify(nn)) counts.baseDiffers++
}
console.log(`sort_up: ${counts.up} arrays, base = new = JS stable ascending`)
console.log(`sort_ids, ids 0 to 5: ${counts.idsIn} arrays, base = new = JS stable by cost descending`)
console.log(`sort_ids, any ids: ${counts.idsAny} arrays, new = JS stable by costs[(id as u32) % 6]; base differs (or traps) in ${counts.baseDiffers}`)
console.log(bad === 0 ? 'OK' : `${bad} PROBLEMS`)
