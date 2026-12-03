// bun probe.ts <WT> <file.ents> : compiles the probe with WT's compiler (debug,
// -O and --release) and calls each export named in the file's `// call:` lines,
// each call in a fresh instance. Prints JSON { mode: { call: result } }.
// A `// call: f(1, 2)` line gives a call; arguments are JS expressions.
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

const WT = resolve(process.argv[2])
const file = process.argv[3]
const { watOfSource } = await import(`${WT}/packages/compiler/test-utils.ts`)
const { watToWasm, optimizeWasm } = await import(`${WT}/packages/cli/src/wasm.ts`)
const source = readFileSync(file, 'utf8')
const calls = [...source.matchAll(/^\/\/ call: (.*?)\s*$/gm)].map(m => m[1])
const out: Record<string, Record<string, unknown>> = {}
let wat: string
try { wat = watOfSource(source) } catch (e: any) { console.log(JSON.stringify({ error: e.message })); process.exit(0) }
if (process.env.WAT) console.error(wat)
const debug = await watToWasm('probe', wat)
const modes: [string, Uint8Array][] = [['debug', debug]]
if (!process.env.DEBUG_ONLY) {
  modes.push(['optimize', await optimizeWasm(debug, 'optimize')])
  modes.push(['release', await optimizeWasm(debug, 'release')])
}
for (const [mode, bytes] of modes) {
  const r: Record<string, unknown> = {}
  out[mode] = r
  const mod = await WebAssembly.compile(bytes)
  const show = (v: unknown): unknown => typeof v === 'bigint' ? `${v}n` : Array.isArray(v) ? v.map(show) : v
  for (const key of calls) {
    // `f(1, 2); g()`: calls in one instance, a later one after an earlier one traps too.
    const inst = await WebAssembly.instantiate(mod, {})
    const res: unknown[] = []
    for (const part of key.split(';')) {
      const m = /^\s*(\w+)\((.*)\)\s*$/.exec(part)!
      try {
        res.push(show((inst.exports[m[1]] as Function)(...eval(`[${m[2]}]`))))
      } catch (e: any) {
        res.push('trap: ' + e.message)
      }
    }
    r[key] = res.length === 1 ? res[0] : res
  }
}
console.log(JSON.stringify(out))
