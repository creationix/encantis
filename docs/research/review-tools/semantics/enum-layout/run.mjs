import { resolve, basename } from 'node:path'
import { genModule, randVal, rng } from './gen.mjs'
import { emit } from './emit.mjs'
import { PRIM, regs, slots, size, tagBytes, valRegs, enumRegs, valBytes, zeroVal, f32bits, f64bits, f32from, f64from } from './model.mjs'
import { writeFileSync, readFileSync, existsSync } from 'node:fs'
import { execFileSync } from 'node:child_process'

const seed = Number(process.argv[2] ?? 1)
const nEnums = Number(process.argv[3] ?? 6)
// argv[4]: the encantis checkout to test (its folder name tags the output files)
const wtPath = resolve(process.argv[4] ?? '.')
const wt = basename(wtPath)
const CLI = `${wtPath}/packages/cli/src/cli.ts`
const mod = genModule(seed, { nEnums, bigChance: Number(process.env.BIG ?? 0.06) })
const { src, plan } = emit(mod)
const base = `out/${wt}-s${seed}`
writeFileSync(`${base}.ents`, src)
let failures = 0, checks = 0
const fails = []
function fail(msg) { failures++; if (fails.length < 60) fails.push(msg) }
try {
  execFileSync('bun', [CLI, 'compile', `${base}.ents`, '-o', `${base}.wat`], { stdio: ['ignore', 'pipe', 'pipe'] })
  execFileSync('bun', [CLI, 'wasm', `${base}.ents`, '-o', `${base}.wasm`], { stdio: ['ignore', 'pipe', 'pipe'] })
} catch (e) {
  console.log(`seed ${seed}: COMPILE FAILED\n${(e.stdout ?? '') + (e.stderr ?? '')}`.slice(0, 3000))
  process.exit(2)
}
const wat = readFileSync(`${base}.wat`, 'utf8')
// signatures from WAT headers
const sigs = new Map()
for (const line of wat.split('\n')) {
  const m = line.match(/^\s*\(func \$(\S+)\s*(.*)$/)
  if (!m) continue
  const rest = m[2]
  const params = [...rest.matchAll(/\(param \$\S+ (i32|i64|f32|f64)\)/g)].map(x => x[1])
  const rm = rest.match(/\(result ([^)]*)\)/)
  sigs.set(m[1], { params, results: rm ? rm[1].trim().split(/\s+/) : [] })
}
const gtypes = new Map()
for (const m of wat.matchAll(/\(global \$(\S+) (?:\(export "[^"]*"\) )?(?:\(mut (i32|i64|f32|f64)\)|(i32|i64|f32|f64))/g)) gtypes.set(m[1], m[2] ?? m[3])

const { instance } = await WebAssembly.instantiate(readFileSync(`${base}.wasm`), {})
const X = instance.exports
const mem = () => new Uint8Array(X.memory.buffer)

const toJs = (r) => r.w === 'i32' ? Number(BigInt.asIntN(32, r.b)) : r.w === 'i64' ? BigInt.asIntN(64, r.b) : r.w === 'f32' ? f32from(r.b) : f64from(r.b)
const fromJs = (w, x) => w === 'i32' ? BigInt.asUintN(32, BigInt(x)) : w === 'i64' ? BigInt.asUintN(64, x) : w === 'f32' ? f32bits(x) : f64bits(x)
const fmt = (rs) => rs.map(r => `${r.w}:${r.b.toString(16)}`).join(' ')

function sigCheck(name, params, results) {
  const s = sigs.get(name)
  if (!s) { fail(`${name}: no function in WAT`); return false }
  const ps = params.join(' '), rs = results.join(' ')
  if (s.params.join(' ') !== ps || s.results.join(' ') !== rs) { fail(`${name}: signature (${s.params.join(' ')}) -> (${s.results.join(' ')}), model (${ps}) -> (${rs})`); return false }
  return true
}
function call(name, args, resultTypes) {
  const f = X[name]
  if (!f) throw new Error(`no export ${name}`)
  const ret = f(...args.map(toJs))
  if (resultTypes.length === 0) return []
  if (resultTypes.length === 1) return [{ w: resultTypes[0], b: fromJs(resultTypes[0], ret) }]
  return resultTypes.map((w, i) => ({ w, b: fromJs(w, ret[i]) }))
}
function eqRegs(label, got, want) {
  checks++
  const a = fmt(got), b = fmt(want)
  if (a !== b) fail(`${label}: got [${a}] want [${b}]`)
}
const pat = (addr) => (addr * 37 + 0x5a) & 255
function prefill(lo, hi) { const m = mem(); for (let a = lo; a < hi; a++) m[a] = pat(a) }
function memCheck(label, at, want, lo, hi) {
  checks++
  const m = mem()
  const bad = []
  for (let a = lo; a < hi; a++) {
    const off = a - at
    const w = off >= 0 && off < want.length && want[off] !== null ? want[off] : pat(a)
    if (m[a] !== w) bad.push(`+${a - at}: ${m[a]} want ${w}${off >= 0 && off < want.length && want[off] === null ? ' (padding)' : ''}`)
  }
  if (bad.length) fail(`${label}: ${bad.slice(0, 6).join(', ')}${bad.length > 6 ? ` (+${bad.length - 6})` : ''}`)
}
function writeBytes(at, bytes, garbageSeed) {
  const m = mem()
  bytes.forEach((b, i) => { m[at + i] = b === null ? ((garbageSeed * 131 + i * 29 + 7) & 255) : b })
}
const R = rng(seed * 7919 + 1)
const SCR = 40000

function tryCall(label, fn) {
  try { fn() } catch (e) { fail(`${label}: threw ${e.message}`) }
}
function u(w) { return { w, b: 0n } }

for (const P of plan.enums) {
  const { i, e } = P
  const ER = regs(e), SZ = size(e), TB = tagBytes(e), NV = e.variants.length
  const WT = { k: 'struct', fields: [{ t: { k: 'prim', name: 'u8' } }, { t: e }, { t: { k: 'prim', name: 'u16' } }] }
  const WR = regs(WT)
  const BOX = { k: 'struct', fields: [{ t: { k: 'prim', name: 'u8' } }, { t: e }] }
  const fieldRegsOf = (v) => v.fields.flatMap(f => regs(f.t))
  tryCall(`sz_${i}`, () => { sigCheck(`sz_${i}`, [], ['i32']); eqRegs(`sz_${i}`, call(`sz_${i}`, [], ['i32']), [{ w: 'i32', b: BigInt(SZ) }]) })
  sigCheck(`st_${i}`, ['i32', ...ER], [])
  sigCheck(`ld_${i}`, ['i32'], ER)
  const ks = NV > 12 ? [0, 1, 2, 3, NV - 2, NV - 1, R.int(NV), R.int(NV)] : e.variants.map((_, k) => k)
  const vals = []
  for (const k of ks) {
    const v = e.variants[k]
    const FR = fieldRegsOf(v)
    if (!sigCheck(`mk_${i}_${k}`, FR, ER)) continue
    sigCheck(`sk_${i}_${k}`, ['i32', ...FR], [])
    for (let n = 0; n < 3; n++) {
      const val = { tag: k, fields: v.fields.map(f => randVal(R, f.t)) }
      vals.push(val)
      const args = v.fields.flatMap((f, j) => valRegs(f.t, val.fields[j]))
      const want = enumRegs(e, val)
      const bytes = valBytes(e, val)
      tryCall(`mk_${i}_${k}`, () => eqRegs(`mk_${i}_${k}`, call(`mk_${i}_${k}`, args, ER), want))
      if (v.fields.length) {
        tryCall(`mc_${i}_${k}`, () => eqRegs(`mc_${i}_${k}`, call(`mc_${i}_${k}`, args, ER), want))
        if (X[`ml_${i}_${k}`]) tryCall(`ml_${i}_${k}`, () => {
          let addr = SCR + 15000 + 1
          const ptrs = v.fields.map((f, j) => { const b = valBytes(f.t, val.fields[j]); writeBytes(addr, b, j + 60); const a = addr; addr += b.length + 3; return { w: 'i32', b: BigInt(a) } })
          eqRegs(`ml_${i}_${k}`, call(`ml_${i}_${k}`, ptrs, ER), want)
        })
        tryCall(`mi_${i}_${k}`, () => eqRegs(`mi_${i}_${k} true`, call(`mi_${i}_${k}`, [{ w: 'i32', b: 1n }, ...args], ER), want))
        tryCall(`mi_${i}_${k}`, () => eqRegs(`mi_${i}_${k} false`, call(`mi_${i}_${k}`, [{ w: 'i32', b: 0n }, ...args], ER), want))
      }
      const at = SCR + 3 + n
      tryCall(`swk_${i}_${k}`, () => {
        const WT0 = { k: 'struct', fields: [{ t: { k: 'prim', name: 'u8' } }, { t: e }, { t: { k: 'prim', name: 'u16' } }] }
        const wb = valBytes(WT0, [0x5bn, val, 0x1234n])
        prefill(at - 8, at + SZ + 11); call(`swk_${i}_${k}`, [{ w: 'i32', b: BigInt(at) }, { w: 'i32', b: 0x5bn }, ...args, { w: 'i32', b: 0x1234n }], []); memCheck(`swk_${i}_${k}`, at, wb, at - 8, at + SZ + 11)
      })
      tryCall(`sk_${i}_${k}`, () => { prefill(at - 8, at + SZ + 8); call(`sk_${i}_${k}`, [{ w: 'i32', b: BigInt(at) }, ...args], []); memCheck(`sk_${i}_${k}`, at, bytes, at - 8, at + SZ + 8) })
    }
  }
  // a value of every variant sampled: registers in, out, memory
  for (const val of vals) {
    const k = val.tag, v = e.variants[k]
    const vr = enumRegs(e, val), bytes = valBytes(e, val)
    const lab = `[${k}]`
    const at = SCR + 1
    tryCall(`st_${i}${lab}`, () => { prefill(at - 8, at + SZ + 8); call(`st_${i}`, [{ w: 'i32', b: BigInt(at) }, ...vr], []); memCheck(`st_${i}${lab}`, at, bytes, at - 8, at + SZ + 8) })
    tryCall(`gs_${i}${lab}`, () => { prefill(at - 8, at + SZ + 8); call(`gs_${i}`, [{ w: 'i32', b: BigInt(at) }, ...vr], []); memCheck(`gs_${i}${lab}`, at, bytes, at - 8, at + SZ + 8) })
    tryCall(`ld_${i}${lab}`, () => { writeBytes(at, bytes, k + 1); eqRegs(`ld_${i}${lab}`, call(`ld_${i}`, [{ w: 'i32', b: BigInt(at) }], ER), vr) })
    tryCall(`tg_${i}${lab}`, () => eqRegs(`tg_${i}${lab}`, call(`tg_${i}`, vr, ['i32']), [{ w: 'i32', b: BigInt(P.tgCode[k]) }]))
    tryCall(`tgp_${i}${lab}`, () => { writeBytes(at, bytes, k + 3); eqRegs(`tgp_${i}${lab}`, call(`tgp_${i}`, [{ w: 'i32', b: BigInt(at) }], ['i32']), [{ w: 'i32', b: BigInt(P.tgCode[k]) }]) })
    tryCall(`td_${i}${lab}`, () => eqRegs(`td_${i}${lab}`, call(`td_${i}`, vr, ['i32']), [{ w: 'i32', b: BigInt(P.td.includes(k) ? k : 999) }]))
    if (P.ifl) tryCall(`ifl_${i}${lab}`, () => eqRegs(`ifl_${i}${lab}`, call(`ifl_${i}`, vr, ['i32']), [{ w: 'i32', b: BigInt(P.ifl.includes(k) ? k : 999) }]))
    // getters of every payload variant
    for (const k2 of ks) {
      const v2 = e.variants[k2]
      if (!v2.fields.length) continue
      const FR2 = fieldRegsOf(v2)
      const want = k2 === k ? v.fields.flatMap((f, j) => valRegs(f.t, val.fields[j])) : FR2.map(u)
      for (const g of ['gm', 'gi']) tryCall(`${g}_${i}_${k2}${lab}`, () => { if (sigCheck(`${g}_${i}_${k2}`, ER, FR2)) eqRegs(`${g}_${i}_${k2}${lab}`, call(`${g}_${i}_${k2}`, vr, FR2), want) })
      for (const g of ['gp', 'gq']) tryCall(`${g}_${i}_${k2}${lab}`, () => { writeBytes(at, bytes, k2 + 5); if (sigCheck(`${g}_${i}_${k2}`, ['i32'], FR2)) eqRegs(`${g}_${i}_${k2}${lab}`, call(`${g}_${i}_${k2}`, [{ w: 'i32', b: BigInt(at) }], FR2), want) })
    }
    // arrays
    const j = R.int(4)
    const arr = SCR + 2000 + 1
    tryCall(`sa_${i}${lab}`, () => { prefill(arr - 8, arr + 4 * SZ + 8); call(`sa_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: BigInt(j) }, ...vr], []); memCheck(`sa_${i}${lab} j=${j}`, arr + j * SZ, bytes, arr - 8, arr + 4 * SZ + 8) })
    tryCall(`la_${i}${lab}`, () => { writeBytes(arr + j * SZ, bytes, 9); eqRegs(`la_${i}${lab}`, call(`la_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: BigInt(j) }], ER), vr) })
    tryCall(`lm_${i}${lab}`, () => { writeBytes(arr + j * SZ, bytes, 10); eqRegs(`lm_${i}${lab}`, call(`lm_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: BigInt(j) }], ER), vr) })
    tryCall(`ls_${i}${lab}`, () => { writeBytes(arr + j * SZ, bytes, 11); eqRegs(`ls_${i}${lab}`, call(`ls_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: 4n }, { w: 'i32', b: BigInt(j) }], ER), vr) })
    tryCall(`ls_${i}${lab} out`, () => { eqRegs(`ls_${i}${lab} out of range`, call(`ls_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: BigInt(j) }, { w: 'i32', b: BigInt(j) }], ER), ER.map(u)) })
    tryCall(`ss_${i}${lab}`, () => {
      prefill(arr - 8, arr + 4 * SZ + 8)
      eqRegs(`ss_${i}${lab} result`, call(`ss_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: 4n }, { w: 'i32', b: BigInt(j) }, ...vr], ['i32']), [{ w: 'i32', b: 1n }])
      memCheck(`ss_${i}${lab}`, arr + j * SZ, bytes, arr - 8, arr + 4 * SZ + 8)
      eqRegs(`ss_${i}${lab} out of range`, call(`ss_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: BigInt(j) }, { w: 'i32', b: BigInt(j) }, ...vr], ['i32']), [{ w: 'i32', b: 0n }])
    })
    tryCall(`sm_${i}${lab}`, () => { prefill(arr - 8, arr + 4 * SZ + 8); call(`sm_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: BigInt(j) }, ...vr], []); memCheck(`sm_${i}${lab}`, arr + j * SZ, bytes, arr - 8, arr + 4 * SZ + 8) })
    tryCall(`fl_${i}${lab}`, () => {
      prefill(arr - 8, arr + 4 * SZ + 8)
      call(`fl_${i}`, [{ w: 'i32', b: BigInt(arr) }, ...vr], [])
      memCheck(`fl_${i}${lab}`, arr, [...Array(SZ).fill(null), ...bytes, ...bytes, ...Array(SZ).fill(null)], arr - 8, arr + 4 * SZ + 8)
    })
    tryCall(`cp_${i}${lab}`, () => {
      const s = SCR + 6000 + 3
      const m = mem()
      for (let a = 0; a < 4 * SZ; a++) m[s + a] = (a * 7 + k) & 255
      prefill(arr - 8, arr + 4 * SZ + 8)
      call(`cp_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: BigInt(s) }], [])
      memCheck(`cp_${i}${lab}`, arr, Array.from({ length: 4 * SZ }, (_, a) => (a * 7 + k) & 255), arr - 8, arr + 4 * SZ + 8)
    })
    // struct W
    const a8 = BigInt(R.int(256)), b16 = BigInt(R.int(65536))
    const wv = [a8, val, b16]
    const wr = valRegs(WT, wv), wb = valBytes(WT, wv)
    tryCall(`mw_${i}${lab}`, () => eqRegs(`mw_${i}${lab}`, call(`mw_${i}`, [{ w: 'i32', b: a8 }, ...vr, { w: 'i32', b: b16 }], WR), wr))
    tryCall(`sw_${i}${lab}`, () => { prefill(at - 8, at + SZ + 11); call(`sw_${i}`, [{ w: 'i32', b: BigInt(at) }, ...wr], []); memCheck(`sw_${i}${lab}`, at, wb, at - 8, at + SZ + 11) })
    tryCall(`swc_${i}${lab}`, () => { prefill(at - 8, at + SZ + 11); call(`swc_${i}`, [{ w: 'i32', b: BigInt(at) }, { w: 'i32', b: a8 }, ...vr, { w: 'i32', b: b16 }], []); memCheck(`swc_${i}${lab}`, at, wb, at - 8, at + SZ + 11) })
    tryCall(`lw_${i}${lab}`, () => { writeBytes(at, wb, 4); eqRegs(`lw_${i}${lab}`, call(`lw_${i}`, [{ w: 'i32', b: BigInt(at) }], WR), wr) })
    tryCall(`fw_${i}${lab}`, () => { writeBytes(at, wb, 5); eqRegs(`fw_${i}${lab}`, call(`fw_${i}`, [{ w: 'i32', b: BigInt(at) }], ER), vr) })
    tryCall(`swf_${i}${lab}`, () => { prefill(at - 8, at + SZ + 11); call(`swf_${i}`, [{ w: 'i32', b: BigInt(at) }, ...vr], []); memCheck(`swf_${i}${lab}`, at + 1, bytes, at - 8, at + SZ + 11) })
    // a struct holding an array of enums
    {
      const VT = { k: 'struct', fields: [{ t: { k: 'prim', name: 'u8' } }, { t: { k: 'array', n: 2, t: e } }, { t: { k: 'prim', name: 'u16' } }] }
      const other = vals[R.int(vals.length)]
      const jj = R.int(2)
      const xs = jj === 0 ? [val, other] : [other, val]
      const vv = [BigInt(R.int(256)), xs, BigInt(R.int(65536))]
      const vrr = valRegs(VT, vv), vbb = valBytes(VT, vv)
      const VS = size(VT)
      tryCall(`sxv_${i}${lab}`, () => { prefill(at - 8, at + VS + 8); call(`sxv_${i}`, [{ w: 'i32', b: BigInt(at) }, { w: 'i32', b: BigInt(jj) }, ...vr], []); memCheck(`sxv_${i}${lab}`, at + 1 + jj * SZ, bytes, at - 8, at + VS + 8) })
      tryCall(`lxv_${i}${lab}`, () => { writeBytes(at, vbb, 12); eqRegs(`lxv_${i}${lab}`, call(`lxv_${i}`, [{ w: 'i32', b: BigInt(at) }, { w: 'i32', b: BigInt(jj) }], ER), vr) })
      tryCall(`mxv_${i}${lab}`, () => { writeBytes(at, vbb, 13); eqRegs(`mxv_${i}${lab}`, call(`mxv_${i}`, [{ w: 'i32', b: BigInt(at) }, { w: 'i32', b: BigInt(jj) }], ['i32']), [{ w: 'i32', b: BigInt(P.tgCode[k]) }]) })
      tryCall(`lv_${i}${lab}`, () => { writeBytes(at, vbb, 14); eqRegs(`lv_${i}${lab}`, call(`lv_${i}`, [{ w: 'i32', b: BigInt(at) }], regs(VT)), vrr) })
      tryCall(`sv_${i}${lab}`, () => { prefill(at - 8, at + VS + 8); call(`sv_${i}`, [{ w: 'i32', b: BigInt(at) }, ...vrr], []); memCheck(`sv_${i}${lab}`, at, vbb, at - 8, at + VS + 8) })
      tryCall(`ri_${i}${lab}`, () => eqRegs(`ri_${i}${lab}`, call(`ri_${i}`, [...enumRegs(e, xs[0]), ...enumRegs(e, xs[1]), { w: 'i32', b: BigInt(jj) }], ER), vr))
    }
    // tuples, named results, generics
    const x32 = { w: 'i32', b: BigInt(R.int(1 << 30)) }
    tryCall(`tp_${i}${lab}`, () => eqRegs(`tp_${i}${lab}`, call(`tp_${i}`, [...vr, x32], [...ER, 'i32']), [...vr, x32]))
    tryCall(`tq_${i}${lab}`, () => eqRegs(`tq_${i}${lab}`, call(`tq_${i}`, [...vr, x32], ['i32', ...ER, 'i32']), [x32, ...vr, { w: 'i32', b: x32.b + 1n }]))
    tryCall(`nr_${i}${lab}`, () => eqRegs(`nr_${i}${lab}`, call(`nr_${i}`, vr, ['i32', ...ER]), [{ w: 'i32', b: 7n }, ...vr]))
    tryCall(`gn_${i}${lab}`, () => eqRegs(`gn_${i}${lab}`, call(`gn_${i}`, vr, ER), vr))
    tryCall(`gn2_${i}${lab}`, () => eqRegs(`gn2_${i}${lab}`, call(`gn2_${i}`, vr, ER), vr))
    const bx = valRegs(BOX, [3n, val]), bb = valBytes(BOX, [3n, val])
    tryCall(`gb_${i}${lab}`, () => eqRegs(`gb_${i}${lab}`, call(`gb_${i}`, vr, regs(BOX)), bx))
    tryCall(`gsb_${i}${lab}`, () => { prefill(at - 8, at + SZ + 9); call(`gsb_${i}`, [{ w: 'i32', b: BigInt(at) }, ...bx], []); memCheck(`gsb_${i}${lab}`, at, bb, at - 8, at + SZ + 9) })
    tryCall(`glb_${i}${lab}`, () => { writeBytes(at, bb, 6); eqRegs(`glb_${i}${lab}`, call(`glb_${i}`, [{ w: 'i32', b: BigInt(at) }], regs(BOX)), bx) })
    // a global set by a function, read by the host
    tryCall(`sh_${i}${lab}`, () => {
      call(`sh_${i}`, vr, [])
      const names = ER.length === 1 ? [`h_${i}`] : ['tag', ...ER.slice(1).map((_, j) => String(j))].map(s => `h_${i}_${s}`)
      const got = names.map((nm, j) => { const g = X[nm]; if (!g) throw new Error(`no global export ${nm}`); return { w: ER[j], b: fromJs(ER[j], g.value) } })
      eqRegs(`h_${i}${lab} exported parts`, got, vr)
      eqRegs(`rh_${i}${lab}`, call(`rh_${i}`, [], ER), vr)
    })
  }
  // two-element arrays held in registers
  if (vals.length >= 2) {
    const a = vals[R.int(vals.length)], b = vals[R.int(vals.length)]
    const ra = enumRegs(e, a), rb = enumRegs(e, b)
    tryCall(`ar_${i}`, () => eqRegs(`ar_${i}`, call(`ar_${i}`, [...ra, ...rb], [...ER, ...ER]), [...ra, ...rb]))
    const at = SCR + 4000 + 5
    tryCall(`sar_${i}`, () => { prefill(at - 8, at + 2 * SZ + 8); call(`sar_${i}`, [{ w: 'i32', b: BigInt(at) }, ...ra, ...rb], []); memCheck(`sar_${i}`, at, [...valBytes(e, a), ...valBytes(e, b)], at - 8, at + 2 * SZ + 8) })
    // for c in slice
    const xs = Array.from({ length: 5 }, () => vals[R.int(vals.length)])
    const s = SCR + 8000 + 1
    xs.forEach((x, n) => writeBytes(s + n * SZ, valBytes(e, x), n))
    let h = 0n; for (const x of xs) h = BigInt.asUintN(32, h * 31n + BigInt(P.tgCode[x.tag]) + 1n)
    tryCall(`fs_${i}`, () => eqRegs(`fs_${i}`, call(`fs_${i}`, [{ w: 'i32', b: BigInt(s) }, { w: 'i32', b: 5n }], ['i32']), [{ w: 'i32', b: h }]))
  }
  if (vals.length >= 1) {
    const xs = Array.from({ length: 4 }, () => vals[R.int(vals.length)])
    const s = SCR + 9000 + 3
    xs.forEach((x, n) => writeBytes(s + n * SZ, valBytes(e, x), n + 40))
    let h = 0n; for (const x of xs) h = BigInt.asUintN(32, h * 31n + BigInt(P.tgCode[x.tag]) + 1n)
    tryCall(`fa_${i}`, () => eqRegs(`fa_${i}`, call(`fa_${i}`, [{ w: 'i32', b: BigInt(s) }], ['i32']), [{ w: 'i32', b: h }]))
    const ws = xs.map(x => [BigInt(R.int(256)), x, BigInt(R.int(65536))])
    const WS = size(WT)
    const s2 = SCR + 12000 + 1
    ws.forEach((w, n) => writeBytes(s2 + n * WS, valBytes(WT, w), n + 50))
    let h2 = 0n; ws.forEach((w, n) => { h2 = BigInt.asUintN(32, h2 * 31n + BigInt(P.tgCode[w[1].tag]) + BigInt(n) + 1n) })
    tryCall(`fws_${i}`, () => eqRegs(`fws_${i}`, call(`fws_${i}`, [{ w: 'i32', b: BigInt(s2) }, { w: 'i32', b: 4n }], ['i32']), [{ w: 'i32', b: h2 }]))
  }
  // zero global
  tryCall(`rz_${i}`, () => eqRegs(`rz_${i}`, call(`rz_${i}`, [], ER), enumRegs(e, zeroVal(e))))
  // globals with constant payloads
  for (const g of P.globals) {
    const want = enumRegs(e, g.val)
    tryCall(g.name, () => {
      const names = ER.length === 1 ? [g.name] : ['tag', ...ER.slice(1).map((_, j) => String(j))].map(s => `${g.name}_${s}`)
      const got = names.map((nm, j) => { const gg = X[nm]; if (!gg) throw new Error(`no global export ${nm}`); return { w: ER[j], b: fromJs(ER[j], gg.value) } })
      names.forEach((nm, j) => { if (gtypes.get(nm) && gtypes.get(nm) !== ER[j]) fail(`${nm}: global type ${gtypes.get(nm)} model ${ER[j]}`) })
      eqRegs(`${g.name} exported`, got, want)
      eqRegs(`rg_${g.name.slice(2)}`, call(`rg_${g.name.slice(2)}`, [], ER), want)
    })
  }
  // data
  if (P.data) tryCall(`d_${i}`, () => {
    const at = Number(call(`dd_${i}`, [], ['i32'])[0].b)
    const want = P.data.flatMap(v => valBytes(e, v)).map(b => b === null ? 0 : b)
    checks++
    const m = mem()
    const bad = []
    want.forEach((b, n) => { if (m[at + n] !== b) bad.push(`+${n}: ${m[at + n]} want ${b}`) })
    if (bad.length) fail(`d_${i} data bytes: ${bad.slice(0, 8).join(', ')}`)
  })
  // equality
  if (e.variants.every(v => !v.fields.length)) {
    for (let n = 0; n < 6; n++) {
      const a = R.int(NV), b = R.chance(0.4) ? a : R.int(NV)
      tryCall(`eq_${i}`, () => eqRegs(`eq_${i}(${a},${b})`, call(`eq_${i}`, [{ w: 'i32', b: BigInt(a) }, { w: 'i32', b: BigInt(b) }], ['i32']), [{ w: 'i32', b: a === b ? 1n : 0n }]))
      tryCall(`ne_${i}`, () => eqRegs(`ne_${i}(${a},${b})`, call(`ne_${i}`, [{ w: 'i32', b: BigInt(a) }, { w: 'i32', b: BigInt(b) }], ['i32']), [{ w: 'i32', b: a !== b ? 1n : 0n }]))
    }
  }
  // unknown tags from the host
  {
    const maxTag = (1 << (8 * TB))
    const unknown = [NV < maxTag ? NV : null, maxTag + (NV > 1 ? 1 : 0), 0x7fffffff, -1 >>> 0].filter(x => x !== null)
    for (const t of unknown) {
      const val = { tag: t, fields: [] }
      const vr = enumRegs(e, val)
      const lab = `[tag ${t}]`
      checks++
      let trapped = false
      try { call(`tg_${i}`, vr, ['i32']) } catch (err) { trapped = err instanceof WebAssembly.RuntimeError }
      if (!trapped) fail(`tg_${i}${lab}: no trap on a tag no variant has`)
      tryCall(`td_${i}${lab}`, () => eqRegs(`td_${i}${lab}`, call(`td_${i}`, vr, ['i32']), [{ w: 'i32', b: 999n }]))
      if (P.ifl) tryCall(`ifl_${i}${lab}`, () => eqRegs(`ifl_${i}${lab}`, call(`ifl_${i}`, vr, ['i32']), [{ w: 'i32', b: 999n }]))
      const at = SCR + 1
      // stored truncated; where the low bits name a variant, its fields keep their bytes
      const tr = Number(BigInt.asUintN(8 * TB, BigInt(t)))
      const want = Array.from({ length: SZ }, (_, n) => n < TB ? (tr >> (8 * n)) & 255 : null)
      tryCall(`st_${i}${lab}`, () => { prefill(at - 8, at + SZ + 8); call(`st_${i}`, [{ w: 'i32', b: BigInt(at) }, ...vr], []); memCheck(`st_${i}${lab}`, at, want, at - 8, at + SZ + 8) })
      tryCall(`sw_${i}${lab}`, () => {
        const wr = [{ w: 'i32', b: 0x33n }, ...vr, { w: 'i32', b: 0xbeefn }]
        prefill(at - 8, at + SZ + 11); call(`sw_${i}`, [{ w: 'i32', b: BigInt(at) }, ...wr], [])
        memCheck(`sw_${i}${lab}`, at, [0x33, ...want, 0xef, 0xbe], at - 8, at + SZ + 11)
      })
      tryCall(`sa_${i}${lab}`, () => {
        const arr = SCR + 2000 + 1
        prefill(arr - 8, arr + 4 * SZ + 8); call(`sa_${i}`, [{ w: 'i32', b: BigInt(arr) }, { w: 'i32', b: 2n }, ...vr], []); memCheck(`sa_${i}${lab}`, arr + 2 * SZ, want, arr - 8, arr + 4 * SZ + 8)
      })
      tryCall(`fl_${i}${lab}`, () => {
        const arr = SCR + 2000 + 1
        prefill(arr - 8, arr + 4 * SZ + 8); call(`fl_${i}`, [{ w: 'i32', b: BigInt(arr) }, ...vr], []); memCheck(`fl_${i}${lab}`, arr, [...Array(SZ).fill(null), ...want, ...want, ...Array(SZ).fill(null)], arr - 8, arr + 4 * SZ + 8)
      })
      if (t < maxTag) {
        tryCall(`ld_${i}${lab}`, () => { writeBytes(at, want, 77); eqRegs(`ld_${i}${lab}`, call(`ld_${i}`, [{ w: 'i32', b: BigInt(at) }], ER), vr) })
        checks++
        let tr2 = false
        try { writeBytes(at, want, 78); call(`tgp_${i}`, [{ w: 'i32', b: BigInt(at) }], ['i32']) } catch (err) { tr2 = err instanceof WebAssembly.RuntimeError }
        if (!tr2) fail(`tgp_${i}${lab}: no trap on a tag no variant has`)
      }
    }
  }
}
console.log(`seed ${seed} [${wt}]: ${plan.enums.length} enums, ${checks} checks, ${failures} failures`)
for (const f of fails) console.log('  ' + f)
process.exit(failures ? 1 : 0)
