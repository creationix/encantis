#!/usr/bin/env bun
// usage: bun vfuzz.ts <seed> <count> [paren]
// Random generic functions with value parameters, and their hand-written twins made by putting each
// value parameter's number in place of its name (textually; with `paren`, as "(V)"). Generic side
// built by HEAD (program), twin by BASE (program). Reports programs whose wasm differs or whose
// accept/reject differs. Failing pairs saved under ../p/vfuzz/<seed>-<i>.{g,h}.ents
import { HEAD, BASE, buildProgram, sha } from './lib.ts'
import { mkdirSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
const seed0 = Number(process.argv[2] ?? 1), count = Number(process.argv[3] ?? 50), paren = process.argv[4] === 'paren'
let s = seed0 >>> 0
const rnd = () => { s = (s * 1664525 + 1013904223) >>> 0; return s / 4294967296 }
const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rnd() * xs.length)]
const types = ['u8', 'u16', 'u32', 'u64', 'i8', 'i16', 'i32', 'i64'] as const
const range = (t: string): [bigint, bigint] => {
  const bits = BigInt(Number(t.slice(1)))
  return t[0] === 'u' ? [0n, (1n << bits) - 1n] : [-(1n << (bits - 1n)), (1n << (bits - 1n)) - 1n]
}
const value = (t: string): bigint => {
  const [lo, hi] = range(t)
  const r = rnd()
  const small = BigInt(Math.floor(rnd() * 33)) - (t[0] === 'i' ? 16n : 0n)
  if (r < 0.6) return small < lo ? lo : small
  if (r < 0.75) return hi
  if (r < 0.85) return lo
  return lo + BigInt(Math.floor(rnd() * Number(hi - lo > 1000000n ? 1000000n : hi - lo)))
}
function expr(d: number, vars: string[]): string {
  if (d <= 0 || rnd() < 0.25) return rnd() < 0.5 ? pick(vars) : String(Math.floor(rnd() * 20))
  const r = rnd()
  if (r < 0.55) return `(${expr(d - 1, vars)} ${pick(['+', '-', '*', '&', '|', '^', '<<', '>>', '%', '/', '+|', '-|'])} ${expr(d - 1, vars)})`
  if (r < 0.7) return `${pick(['-', '~'])}${expr(d - 1, vars)}`
  if (r < 0.8) return `(if ${expr(d - 1, vars)} ${pick(['<', '==', '>=', '!='])} ${expr(d - 1, vars)} { ${expr(d - 1, vars)} } else { ${expr(d - 1, vars)} })`
  return `(${expr(d - 1, vars)})`
}
const dir = resolve(import.meta.dir, '../p/vfuzz')
mkdirSync(dir, { recursive: true })
const tally: Record<string, number> = {}
const bump = (k: string) => (tally[k] = (tally[k] ?? 0) + 1)
for (let i = 0; i < count; i++) {
  const nf = 1 + Math.floor(rnd() * 3)
  const g: string[] = [], h: string[] = [], calls: string[] = [], hcalls: string[] = []
  const insts: { name: string; text: string }[] = []
  for (let f = 0; f < nf; f++) {
    const kt = pick(types), xt = pick(types.filter((t) => t[0] === kt[0] || true))
    const k2t = pick(types)
    const body = expr(3, ['x', 'k', 'j'])
    g.push(`func f${f}(comptime k: ${kt}, comptime j: ${k2t}, x: ${xt}) -> ${xt} => ${body}`)
    const kv = value(kt), jv = value(k2t)
    const sub = (v: bigint) => (paren ? `(${v})` : `${v}`)
    const text = body.replace(/\bk\b/g, sub(kv)).replace(/\bj\b/g, sub(jv))
    const name = `f${f}<${kv}|${jv}>`
    const hn = `f${f}_${insts.length}`
    insts.push({ name, text: `func ${hn}(x: ${xt}) -> ${xt} => ${text}` })
    calls.push(`export func c${f}(x: ${xt}) -> ${xt} => f${f}(${kv}, ${jv}, x)`)
    hcalls.push(`export func c${f}(x: ${xt}) -> ${xt} => ${hn}(x)`)
  }
  // instances sit where their generic is (one each here), in generic order
  for (const it of insts) h.push(it.text)
  const gs = [...g, ...calls].join('\n') + '\n'
  const hs = [...h, ...hcalls].join('\n') + '\n'
  const gp = `${dir}/${seed0}-${i}.g.ents`, hp = `${dir}/${seed0}-${i}.h.ents`
  writeFileSync(gp, gs); writeFileSync(hp, hs)
  const go = await buildProgram(HEAD, gp), ho = await buildProgram(BASE, hp)
  const gk = go.bytes ? 'ok' : 'rej', hk = ho.bytes ? 'ok' : 'rej'
  if (gk === 'ok' && hk === 'ok') {
    if (sha(go.bytes!) === sha(ho.bytes!)) bump('same')
    else { bump('DIFF'); console.log(`DIFF ${gp}`) }
  } else if (gk === hk) {
    const ge = go.errors.map((e) => e.replace(/^[^:]*@\d+: /, '').replace(/, in f\d.*$/, '').replace(/ \[.*$/, '')).sort().join(' | ')
    const he = ho.errors.map((e) => e.replace(/^[^:]*@\d+: /, '')).sort().join(' | ')
    if (ge === he) bump('both-reject-same')
    else { bump('both-reject-msgdiff'); console.log(`MSGDIFF ${gp}\n  g: ${ge.slice(0, 300)}\n  h: ${he.slice(0, 300)}`) }
  } else { bump(`ACCEPT-DIFF g=${gk} h=${hk}`); console.log(`ACCEPT-DIFF ${gp}\n  g: ${go.err ?? go.errors.join(' | ').slice(0, 300)}\n  h: ${ho.err ?? ho.errors.join(' | ').slice(0, 300)}`) }
}
console.log(JSON.stringify(tally))
