// node run.mjs <wasm>: m() with a host whose now() is 1.5 and now(x) is x * 10
import { readFileSync } from 'node:fs'
const mod = new WebAssembly.Module(readFileSync(process.argv[2]))
const imps = WebAssembly.Module.imports(mod)
const fns = [() => 1.5, (x) => x * 10]
let i = 0
const env = {}
const inst = new WebAssembly.Instance(mod, { env: new Proxy({}, { get: (_, k) => fns[i++ % 2] }) })
console.log('m() =', inst.exports.m())
