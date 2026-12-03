// runwat.mjs with the checks of the revision (the stores, fills and the host tag of 259).
// Usage, in a checkout of encantis with its dependencies installed: bun runwat2.mjs <DESIGN.md>
import { readFileSync } from 'fs'
import wabtInit from 'wabt'

const md = readFileSync(process.argv[2], 'utf8')
const blocks = [...md.matchAll(/```wat\n([\s\S]*?)```/g)].map((m) => m[1])
const wabt = await wabtInit()
const funcs = blocks.filter((b) => /^\(func /m.test(b)).join('\n')
const names = [...funcs.matchAll(/\(func \$([^\s()]+)/g)].map((m) => m[1])
const exportsText = names.map((n) => `(export "${n}" (func $${n}))`).join('\n')
// pick() gives Number(3.5)
const stub = '(func $pick (result i32 i64 i32) (i32.const 2) (i64.const 4615063718147915776) (i32.const 0))'
const text = `(module (memory (export "mem") 1)\n${stub}\n${funcs}\n${exportsText})`
const mod = wabt.parseWat('all.wat', text, { multi_value: true })
mod.resolveNames()
mod.validate()
const { buffer } = mod.toBinary({})
const { instance } = await WebAssembly.instantiate(buffer)
const e = instance.exports
const bytes = new Uint8Array(e.mem.buffer)
const show = (v) => JSON.stringify(v, (k, x) => (typeof x === 'bigint' ? `${x}n` : x))
const eq = (a, b, what) => {
  const sa = show(a)
  const sb = show(b)
  console.log(sa === sb ? 'ok  ' : 'FAIL', what, sa, sa === sb ? '' : `expected ${sb}`)
}

eq(e.grey(7), [5, 7, 0, 0], 'grey')
eq(e.red(), [0, 0, 0, 0], 'red')
eq(e.number(1.5), [2, 4609434218613702656n, 0], 'number')
eq(e.flag(1), [1, 1n, 0], 'flag')
eq(e.text(100, 3), [3, 100n, 3], 'text')
eq(e.disk(1.0, 2.0, 2.5), [1, 1065353216, 1073741824, 2.5], 'disk')
eq(e['is-red'](0, 0, 0, 0), 1, 'is-red Red')
eq(e['is-red'](5, 7, 0, 0), 0, 'is-red Grey')
eq(e['is-north'](0), 1, 'is-north')
for (const v of [[0, 0, 0, 0], [3, 10, 20, 30], [4, 1, 2, 3], [5, 9, 0, 0], [6, 1234567, 0, 0], [2, 0, 0, 0]]) {
  bytes.fill(0xff, 64, 80)
  e.copy(64, ...v)
  eq(e.load(64), v, `copy then load ${v}`)
}
bytes.fill(0xff, 64, 80)
e.put(64, 42)
eq([...bytes.slice(64, 69)], [5, 42, 255, 255, 255], 'put writes the tag and the field only')
eq(e['load-dir'](64), 5, 'load-dir')
eq(e['red-part'](0, 0, 0, 0), 255, 'red-part Red')
eq(e['red-part'](3, 10, 20, 30), 10, 'red-part Rgb')
eq(e['red-part'](5, 7, 0, 0), 7, 'red-part Grey')
eq(e['red-part'](1, 0, 0, 0), 0, 'red-part Blue')
eq(e['as-number'](2, 4609434218613702656n, 0), 1.5, 'as-number Number')
eq(e['as-number'](1, 1n, 0), 1, 'as-number Boolean')
eq(e['as-number'](0, 0n, 0), 0, 'as-number Null')
eq(e.picked(), 3.5, 'picked')
eq([0, 1, 2, 3].map((d) => e.turn(d)), [1, 2, 3, 0], 'turn')
try {
  e.turn(9)
  console.log('FAIL turn(9) did not trap')
} catch (err) {
  console.log('ok   turn(9) traps:', err.message)
}
bytes.set([5, 77, 0, 0, 0], 96)
eq(e.level(96), 77, 'level Grey')
bytes.set([3, 1, 2, 3, 0], 96)
eq(e.level(96), 0, 'level Rgb')
eq(e['grey-of'](5, 7, 0, 0), 7, 'grey-of Grey')
eq(e['grey-of'](3, 1, 2, 3), 2, 'grey-of Rgb')
eq(e['grey-of'](0, 0, 0, 0), 0, 'grey-of Red')
bytes.set([0], 96)
eq(e['is-red-at'](96), 1, 'is-red-at Red')
bytes.set([1], 96)
eq(e['is-red-at'](96), 0, 'is-red-at Blue')

// Revision 1 additions
eq(e.solid(), [1, 5, 3, 0, 0, 0, 0, 0, 0], 'solid: tag 1, then make-color, then zeros')
eq(e.dot(), [0, 1065353216, 1073741824, 0], 'dot: f32 bits in i32 slots')
const px = (v) => { bytes.fill(0xff, 128, 140); e['store-px'](128, ...v); return [...bytes.slice(128, 134)] }
eq(px([5, 7, 0, 0, 9]), [5, 7, 255, 255, 255, 9], 'store-px Grey(7), a=9: padding kept')
eq(e['load-px'](128), [5, 7, 0, 0, 9], 'load-px after store')
eq(px([3, 1, 2, 3, 4]), [3, 1, 2, 3, 255, 4], 'store-px Rgb')
eq(e['load-px'](128), [3, 1, 2, 3, 4], 'load-px Rgb')
bytes.fill(0xff, 128, 140); e['put-px'](128, 42)
eq([...bytes.slice(128, 134)], [5, 42, 255, 255, 255, 9], 'put-px writes tag, field, a')
bytes.fill(0xff, 128, 140); e['call-px'](128)
eq([...bytes.slice(128, 134)], [3, 1, 2, 3, 255, 4], 'call-px stores make-px')
bytes.fill(0xff, 160, 190); e.clear(160)
eq([...bytes.slice(160, 181)], [0,255,255,255,255, 0,255,255,255,255, 0,255,255,255,255, 0,255,255,255,255, 255], 'clear: tag 0 per element, padding kept')
bytes.fill(0xff, 160, 190); e.greys(160, 7)
eq([...bytes.slice(160, 181)], [5,7,255,255,255, 5,7,255,255,255, 5,7,255,255,255, 5,7,255,255,255, 255], 'greys')
bytes.set([3, 1, 2, 3, 0], 96)
eq(e.level(96), 0, 'level on Rgb (loaded whole)')
bytes.set([6, 1, 2, 3, 4], 96)
eq(e.level(96), 0, 'level on Darker')
bytes.set([0, 9, 9, 9, 9], 96)
eq(e['is-red-at'](96), 1, 'is-red-at Red, loaded whole')
bytes.set([5, 9, 9, 9, 9], 96)
eq(e['is-red-at'](96), 0, 'is-red-at Grey')
// a host tag 259 stored by copy: byte 0 becomes 3, fields not written
bytes.fill(0xaa, 64, 80)
e.copy(64, 259, 1, 2, 3)
eq([...bytes.slice(64, 69)], [3, 0xaa, 0xaa, 0xaa, 0xaa], 'copy of tag 259: truncated to Rgb, stale fields')
eq(e.load(64), [3, 0xaa, 0xaa, 0xaa], 'and it loads as Rgb with stale fields')
