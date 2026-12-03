// Assembles and validates every ```wat block of a design file with wabt (multi-value on).
// Usage, in a checkout of encantis with its dependencies installed: bun checkwat.mjs <DESIGN.md>
import { readFileSync } from 'fs'
import wabtInit from 'wabt'
const md = readFileSync(process.argv[2], 'utf8')
const blocks = [...md.matchAll(/```wat\n([\s\S]*?)```/g)].map((m) => m[1])
const stubs = { pick: '(func $pick (result i32 i64 i32) (i32.const 2) (i64.const 0) (i32.const 0))' }
const wabt = await wabtInit()
let ok = 0
blocks.forEach((b, i) => {
  const defined = new Set([...b.matchAll(/\(func \$([^\s()]+)/g)].map((m) => m[1]))
  const called = [...b.matchAll(/\(call \$([^\s()]+)/g)].map((m) => m[1]).filter((n) => !defined.has(n))
  const extra = [...new Set(called)].map((n) => stubs[n] ?? '').join('\n')
  const text = `(module (memory 1)\n${extra}\n${b})`
  try {
    const mod = wabt.parseWat(`block${i}.wat`, text, { multi_value: true })
    mod.resolveNames()
    mod.validate()
    ok++
  } catch (e) {
    console.log(`--- block ${i} failed: ${e.message}\n${b.slice(0, 300)}`)
  }
})
console.log(`${ok}/${blocks.length} wat blocks valid`)
