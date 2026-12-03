// bun one.mjs file.wat : 0 = wabt ok and binary equal to binaryen's reading, 1 = wabt error, 4 = binary differs, 5 = binaryen failed
// HEAD in the environment: an encantis checkout (bun install done) whose wabt and binaryen are used
import { resolve } from 'node:path'
const HEAD = resolve(process.env.HEAD ?? '.')
const wabt = (await import(`${HEAD}/node_modules/wabt/index.js`)).default
const binaryen = (await import(`${HEAD}/node_modules/binaryen/index.js`)).default
import { readFileSync } from 'node:fs'
const wat = readFileSync(process.argv[2], 'utf8')
const w = await wabt()
let bin
try { const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true }); m.validate(); bin = m.toBinary({ write_debug_names: true }).buffer; m.destroy(); await WebAssembly.compile(bin) } catch (e) { console.log('WABT ' + String(e.message ?? e).slice(0, 200)); process.exit(1) }
if (process.env.NOBIN) process.exit(0)
try {
  binaryen.setColorsEnabled?.(false)
  const a = binaryen.readBinary(bin); a.setFeatures(binaryen.Features.All)
  const b = binaryen.parseText(wat); b.setFeatures(binaryen.Features.All)
  const bodies = (m) => { const out = []; for (let i = 0; i < m.getNumFunctions(); i++) { const f = binaryen.getFunctionInfo(m.getFunctionByIndex(i)); out.push(f.body ? binaryen.emitText(f.body) : '') } return out.join('\n;;\n') }
  const ta = bodies(a), tb = bodies(b)
  if (ta !== tb) {
    // the text differs: compare what the two binaries compute instead
    const ib = (await WebAssembly.instantiate(b.emitBinary(), {})).instance.exports.f
    const ia = (await WebAssembly.instantiate(bin, {})).instance.exports.f
    for (const v of [0, 1, 2, 5, 13]) {
      const args = Array.from({ length: ia.length }, () => v)
      let x, y
      try { x = String(ia(...args)) } catch (e) { x = 'trap' }
      try { y = String(ib(...args)) } catch (e) { y = 'trap' }
      if (x !== y) { console.log(`RESULT DIFF f(${v}) wabt ${x} binaryen ${y}`); process.exit(4) }
    }
  }
} catch (e) { console.log('BINARYEN ' + String(e.message ?? e).slice(0, 200)); process.exit(5) }
process.exit(0)
