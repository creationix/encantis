// node callall.mjs file.wasm : every exported zero-arg function's result, -0 shown
import { readFileSync } from 'node:fs'
const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[2]), {})
const out = []
for (const [k, f] of Object.entries(instance.exports)) {
  if (typeof f !== 'function' || f.length !== 0) continue
  try { const v = f(); out.push(`${k}=${typeof v === 'number' && Object.is(v, -0) ? '-0' : String(v)}`) } catch (e) { out.push(`${k}=TRAP`) }
}
console.log(out.join('\n'))
