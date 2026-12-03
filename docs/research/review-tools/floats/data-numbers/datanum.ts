import { run } from './h.ts'
const types = ['u8','u16','u32','u64','u128','u256','u512','i8','i16','i32','i64','i128','f32','f64']
const ints = ['0','1','-1','127','128','-128','-129','255','256','32767','32768','-32768','-32769','65535','65536','2147483647','2147483648','-2147483648','-2147483649','4294967295','4294967296','9223372036854775807','9223372036854775808','-9223372036854775808','-9223372036854775809','18446744073709551615','18446744073709551616','340282366920938463463374607431768211455','340282366920938463463374607431768211456','16777217','0x80','0xff']
const floats = ['1.5','0.1','-0.5','2.0','-0.0','1e39','3.5e38','16777217.0','1.000000059604644775390625']
const vals: { defs: string; v: string }[] = []
for (const v of [...ints, ...floats]) vals.push({ defs: '', v })
const small = ['1', '-1', '300', '1.5', '0', '0.1', '128', '-129', '70000']
for (const S of types) for (const n of small) {
  vals.push({ defs: '', v: `${n}:${S}` })
  vals.push({ defs: `def k: ${S} = ${n}`, v: 'k' })
  vals.push({ defs: `def k: ${S} = ${n}`, v: '-k' })
  vals.push({ defs: `def k = ${n}:${S}`, v: 'k' })
}
for (const n of [...small, '255', '256', '-128', '4294967296']) {
  vals.push({ defs: `def k = ${n}`, v: 'k' })
  vals.push({ defs: `def k = ${n}`, v: '-k' })
}
for (const e of ['7 / 2', '1 / 2', '-7 / 2', '1:f32 / 0', '1:f64 / 0', '0:f32 / 0', '-1:f32 / 0', '1 / 0', '255 + 1', '-(0:f32)', '-(0:f64)', '3:f32 / 2', '7:u8 / 2', '(7 / 2):f32', '7.0 / 2', '1 << 8', '256 - 1', '0 - 1', '7 % 2', '-(128)', '2 * 64']) vals.push({ defs: '', v: e })
for (const [d, v] of [['def z: f32 = 0', '-z'], ['def z: f64 = 0', '-z'], ['def z = 0:f32', '-z'], ['def z: f32 = 0', 'z / 0'], ['def z: f32 = 1', 'z / 0'], ['def a: f32 = 7\ndef b: f32 = 2', 'a / b'], ['def a: u8 = 7\ndef b: u8 = 2', 'a / b'], ['def a = 7\ndef b = 2', 'a / b'], ['def a: f64 = 7\ndef b = 2', 'a / b'], ['def a: i32 = -7\ndef b: i32 = 2', 'a / b'], ['def t: f32 = 0.1', 't'], ['def t: f32 = 0.1\ndef w: f64 = t', 'w'], ['def h: f32 = 1:f32 / 0', 'h'], ['def z: f32 = 0', '-(z)'], ['def z: f32 = 0', '-z * 1'], ['def z: f32 = 0', '0 - z']]) vals.push({ defs: d, v })
const segOf = (wat: string) => { const m = /\(data \(i32\.const \d+\) "([^"]*)"\)\s*;;[^\n]*\bd:/.exec(wat); return m ? m[1] : 'NOSEG' }
const strip = (e: any[]) => e.flat().map((x) => String(x).replace(/^\d+:\d+ /, ''))
let n = 0, diffs = 0
const lines: string[] = []
for (const T of types) for (const { defs, v } of vals) {
  const a = `${defs}\ndata d: ${T} = ${v}\nexport memory 1\n`
  const b = `${defs}\ndata d: *[1]${T} = [${v}]\nexport memory 1\n`
  const g = `${defs}\nglobal d: ${T} = ${v}\n`
  const [na, nb, oa, ng] = [await run('new', a), await run('new', b), await run('old', a), await run('new', g, { wat: false })]
  n++
  const ea = JSON.stringify(strip(na.errs ?? [na.throw ?? na.parse ?? ''])), eb = JSON.stringify(strip(nb.errs ?? [nb.throw ?? nb.parse ?? '']))
  const sa = na.wat ? segOf(na.wat) : (na.watThrow ? 'THROW ' + na.watThrow : '')
  const sb = nb.wat ? segOf(nb.wat) : (nb.watThrow ? 'THROW ' + nb.watThrow : '')
  const eo = JSON.stringify(strip(oa.errs ?? [oa.throw ?? oa.parse ?? '']))
  const so = oa.wat ? segOf(oa.wat) : (oa.watThrow ? 'THROW ' + oa.watThrow : '')
  const eg = JSON.stringify(strip(ng.errs ?? [ng.throw ?? ng.parse ?? '']))
  const tag = (ea !== eb ? 'E' : '-') + (sa !== sb ? 'B' : '-') + (ea !== eo || sa !== so ? 'O' : '-') + ((ea === '[]') !== (eg === '[]') ? 'G' : '-')
  lines.push(JSON.stringify({ tag, T, defs, v, ea, eb, eo, eg, sa, sb, so }))
  if (tag !== '----') diffs++
}
await Bun.write(process.argv[2], lines.join('\n') + '\n')
console.log(n, 'cases', diffs, 'with a difference')
