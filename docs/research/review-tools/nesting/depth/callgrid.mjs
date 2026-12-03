// node callgrid.mjs file.wasm fn n : fn(a, b) for a, b in 0..n-1, a fresh instance each call; prints a hash and the first values
import { readFileSync } from 'node:fs'
const [file, fn, n] = [process.argv[2], process.argv[3], Number(process.argv[4] ?? 6)]
const mod = await WebAssembly.compile(readFileSync(file))
const vals = []
for (let a = 0; a < n; a++) for (let b = 0; b < n; b++) { const inst = await WebAssembly.instantiate(mod, {}); let v; try { v = inst.exports[fn](a, b) >>> 0 } catch (e) { v = 'TRAP' } vals.push(v) }
console.log(vals.join(','))
