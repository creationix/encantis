// node check.mjs m.wasm m.json : every place an f32 literal reaches, against its exact f32
import { readFileSync } from 'node:fs'
const exp = JSON.parse(readFileSync(process.argv[3], 'utf8'))
const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[2]), {})
const X = instance.exports
const mem = () => new DataView(X.memory.buffer)
const b32 = (v) => { const d = new DataView(new ArrayBuffer(4)); d.setFloat32(0, v, true); return d.getUint32(0, true) }
const b64 = (v) => { const d = new DataView(new ArrayBuffer(8)); d.setFloat64(0, v, true); return d.getBigUint64(0, true) }
const f32of = (bits) => { const d = new DataView(new ArrayBuffer(4)); d.setUint32(0, bits, true); return d.getFloat32(0, true) }
const wide = (bits) => b64(f32of(bits))
const n = exp.length
const bad = []
const cmp = (where, i, got, want) => { if (got !== want) bad.push(`${where}[${i}] ${exp[i].t}: got ${got.toString(16)} want ${want.toString(16)}`) }
for (let i = 0; i < n; i++) {
  const e = exp[i], w = e.f32 >>> 0, nw = (w ^ 0x80000000) >>> 0, w64 = BigInt(e.f64)
  for (const f of ['c', 'cp', 'ca', 'l']) cmp(f, i, b32(X[`${f}${i}`]()), w)
  cmp('cn', i, b32(X[`cn${i}`]()), nw)
  cmp('cw', i, b64(X[`cw${i}`]()), wide(w))
  cmp('c64', i, b64(X[`c64_${i}`]()), w64)
  cmp('u64', i, b64(X[`u64_${i}`]()), w64)
  cmp('g', i, b32(X[`g${i}_`]()), w)
  cmp('gn', i, b32(X[`gn${i}_`]()), nw)
  cmp('d', i, b32(X[`d${i}_`]()), w)
  cmp('dn', i, b32(X[`dn${i}_`]()), nw)
  cmp('u', i, b32(X[`u${i}_`]()), w)
  cmp('gv', i, b32(X[`gv${i}_`]()), w)
  cmp('gsa', i, b32(X[`gsa${i}`]()), w)
  cmp('gsb', i, b64(X[`gsb${i}`]()), w64)
  cmp('ls', i, b32(X[`ls${i}`]()), w)
  cmp('dsa', i, b32(X[`dsa${i}`]()), w)
  cmp('dsb', i, b64(X[`dsb${i}`]()), w64)
  cmp('o', i, mem().getUint32(X[`o${i}_`](), true), w)
  cmp('od', i, mem().getUint32(X[`od${i}_`](), true), w)
  cmp('ow', i, mem().getBigUint64(X[`ow${i}_`](), true), wide(w))
  for (let j = 0; j < 3; j++) cmp(`r.${j}`, i, mem().getUint32(X[`r${i}_`]() + 4 * j, true), w)
  cmp('m', i, X[`m${i}`](f32of(w)), 1)
  cmp('arr', i, mem().getUint32(X.arr_() + 4 * i, true), w)
  cmp('arr64', i, mem().getBigUint64(X.arr64_() + 8 * i, true), w64)
  cmp('tab0', i, b32(X.tab0(i)), w)
  cmp('tab1', i, b32(X.tab1(i)), w)
  cmp('neg', i, mem().getUint32(X.neg_() + 4 * i, true), nw)
  cmp('dv', i, mem().getUint32(X.dv_() + 9 * i + 1, true), w)
}
const kinds = {}
for (const b of bad) { const k = b.split('[')[0]; kinds[k] = (kinds[k] ?? 0) + 1 }
console.log(`${n} literals, ${bad.length} wrong ${JSON.stringify(kinds)}`)
for (const b of bad.slice(0, Number(process.env.SHOW ?? 12))) console.log('  ' + b)
