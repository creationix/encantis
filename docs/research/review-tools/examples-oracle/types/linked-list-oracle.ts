// Structured-input oracle for examples/types/linked-list.ents: builds lists,
// Link chains, trees of slices and Even/Odd chains in memory, writes the same
// bytes into the base and the new build (both with memory exported by
// wasm-dis/wasm-as, nothing else changed) and compares sum, third, depth and
// hop, and the memory after each call. Also checks each result against a
// model computed here.
//
//   bun oracle.ts <base-mem.wasm> <new-mem.wasm> [cases]
import { readFileSync } from 'node:fs'

const [baseP, newP, casesArg] = process.argv.slice(2)
const cases = Number(casesArg ?? 20000)
let seed = 12345
const rnd = () => {
  seed ^= seed << 13; seed >>>= 0
  seed ^= seed >>> 17
  seed ^= seed << 5; seed >>>= 0
  return seed
}
const pick = (n: number) => rnd() % n

async function inst(p: string) {
  const { instance } = await WebAssembly.instantiate(readFileSync(p), {})
  return instance.exports as any
}
const A = await inst(baseP)
const B = await inst(newP)
const memA = new DataView(A.mem.buffer)
const memB = new DataView(B.mem.buffer)
const SIZE = A.mem.buffer.byteLength
const w32 = (a: number, v: number) => { memA.setUint32(a, v >>> 0, true); memB.setUint32(a, v >>> 0, true) }
const clear = () => { new Uint8Array(A.mem.buffer).fill(0); new Uint8Array(B.mem.buffer).fill(0) }
const sameMem = () => Buffer.compare(Buffer.from(A.mem.buffer), Buffer.from(B.mem.buffer)) === 0
const val = () => (pick(4) === 0 ? [0, 1, 0xffffffff, 0x80000000][pick(4)] : rnd())

let mismatches = 0, checked = 0, modelBad = 0
function cmp(name: string, a: number, b: number, model: number | undefined, info: string) {
  checked++
  if ((a >>> 0) !== (b >>> 0) || !sameMem()) {
    mismatches++
    if (mismatches < 10) console.log(`MISMATCH ${name} ${info}: base ${a >>> 0} new ${b >>> 0}`)
  }
  if (model !== undefined && (b >>> 0) !== (model >>> 0)) {
    modelBad++
    if (modelBad < 10) console.log(`MODEL ${name} ${info}: new ${b >>> 0} model ${model >>> 0}`)
  }
}

// Allocator over memory, 8-byte nodes at random (non-overlapping) places.
for (let c = 0; c < cases; c++) {
  clear()
  const kind = c % 4
  if (kind === 0 || kind === 1) {
    // A list of n nodes: (next: ?*Node, v: u32), scattered over memory.
    const n = pick(10) === 0 ? pick(2000) : pick(12)
    const slots = new Set<number>()
    const addrs: number[] = []
    while (addrs.length < n) {
      const a = 8 + pick((SIZE - 16) / 8) * 8 + (pick(3) === 0 ? pick(4) : 0)
      const k = a >> 3
      if (slots.has(k) || slots.has(k + 1)) continue
      slots.add(k); slots.add(k + 1)
      addrs.push(a)
    }
    let total = 0
    const vs: number[] = []
    for (let i = 0; i < n; i++) {
      const v = val(); vs.push(v)
      w32(addrs[i], i + 1 < n ? addrs[i + 1] : 0)
      w32(addrs[i] + 4, v)
      total = (total + v) >>> 0
    }
    const head = n > 0 ? addrs[0] : 0
    if (kind === 0) cmp('sum', A.sum(head), B.sum(head), total, `n=${n}`)
    else if (n > 0) cmp('third', A.third(head), B.third(head), n >= 3 ? vs[2] : 0, `n=${n}`)
  } else if (kind === 2) {
    // A tree: Tree = (kids: []Tree, v: u32), each element 12 bytes, laid out
    // from 8 up; depth(t) takes t by value (ptr, len, v).
    let next = 8
    const maxDepth = 1 + pick(9)
    function build(d: number): { ptr: number, len: number, depth: number } {
      const len = d >= maxDepth ? 0 : (pick(3) === 0 ? 0 : pick(4))
      const ptr = len === 0 && pick(2) === 0 ? 0 : next
      next += 12 * len
      let deepest = 0
      for (let i = 0; i < len; i++) {
        const k = build(d + 1)
        w32(ptr + 12 * i, k.ptr)
        w32(ptr + 12 * i + 4, k.len)
        w32(ptr + 12 * i + 8, val())
        deepest = Math.max(deepest, k.depth)
      }
      return { ptr, len, depth: deepest + 1 }
    }
    const t = build(0)
    if (next < SIZE) cmp('depth', A.depth(t.ptr, t.len, 7), B.depth(t.ptr, t.len, 7), t.depth, `len=${t.len} depth=${t.depth} bytes=${next}`)
  } else {
    // Even -> Odd -> Even: hop(e) is the value of the Even two links on, or 0.
    const e = 8 + pick(100) * 8, o = 2000 + pick(100) * 8, f = 4000 + pick(100) * 8
    const hasO = pick(4) !== 0, hasF = pick(4) !== 0
    const fv = val()
    w32(e, hasO ? o : 0); w32(e + 4, val())
    w32(o, hasF ? f : 0); w32(o + 4, val())
    w32(f, pick(2) ? e : 0); w32(f + 4, fv)
    cmp('hop', A.hop(e), B.hop(e), hasO && hasF ? fv : 0, `o=${hasO} f=${hasF}`)
  }
}
console.log(`${checked} calls compared, ${mismatches} mismatches (results or memory), ${modelBad} differ from the model`)
process.exit(mismatches || modelBad ? 1 : 0)
