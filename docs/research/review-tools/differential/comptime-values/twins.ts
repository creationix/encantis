// usage: bun twins.ts <dir> [pattern]
// For each <name>.generic.ents with a <name>.twin.ents beside it: the generic
// compiled by the head compiler, the twin by the base compiler, each through
// both assemblers (single module and program). All four .wasm must be equal.
// Also runs the generic's tests with the head compiler.
import { readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
const dir = resolve(process.argv[2])
const only = process.argv[3]
// ENC_HEAD and ENC_BASE in the environment: the head and base encantis checkouts
const H = `${process.env.ENC_HEAD ?? '.'}/packages/compiler/test-utils.ts`
const B = `${process.env.ENC_BASE ?? ''}/packages/compiler/test-utils.ts`
const head = await import(H)
const base = await import(B)
let ok = 0
let bad = 0
for (const f of readdirSync(dir).filter((f) => f.endsWith('.generic.ents')).sort()) {
  const name = f.slice(0, -'.generic.ents'.length)
  if (only && !name.includes(only)) continue
  const gPath = join(dir, f)
  const tPath = join(dir, `${name}.twin.ents`)
  try {
    const g = readFileSync(gPath, 'utf8')
    const t = readFileSync(tPath, 'utf8')
    const wasms: [string, Uint8Array][] = []
    wasms.push(['head module', await head.wasmOfWat(head.watOfSource(g))])
    wasms.push(['head program', await head.compileToWasm(gPath)])
    wasms.push(['base module', await base.wasmOfWat(base.watOfSource(t))])
    wasms.push(['base program', await base.compileToWasm(tPath)])
    const ref = Buffer.from(wasms[2][1])
    const differ = wasms.filter(([, w]) => !Buffer.from(w).equals(ref)).map(([n]) => n)
    let tests = ''
    if (/^test /m.test(g)) {
      const r = await head.runTestsOfSource(g)
      tests = `, tests ${r.ran.length - r.failed.length}/${r.ran.length}`
      if (r.failed.length) differ.push(`failed tests: ${r.failed.join(', ')}`)
    }
    if (differ.length) {
      bad++
      console.log(`DIFFER ${name}: ${differ.join('; ')} (${ref.length} bytes)`)
    } else {
      ok++
      console.log(`same ${name}: ${ref.length} bytes${tests}`)
    }
  } catch (e) {
    bad++
    console.log(`ERROR ${name}: ${(e instanceof Error ? e.message : String(e)).slice(0, 600)}`)
  }
}
console.log(`${ok} same, ${bad} not`)
