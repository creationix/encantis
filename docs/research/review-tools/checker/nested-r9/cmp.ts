// bun cmp.ts <worktree> <file.ents>...: per file, errors and warnings (tests included), the test run, and
// a hash of the test build's and the plain build's WAT. Everything goes to stdout.
import { resolve, basename } from 'node:path'
import { createHash } from 'node:crypto'
const [wt, ...files] = process.argv.slice(2)
const { typecheckProgram } = await import(`${wt}/packages/compiler/checker.ts`)
const { loadModule } = await import(`${wt}/packages/compiler/loader.ts`)
const { programToWat, programToWatWithTests } = await import(`${wt}/packages/compiler/codegen.ts`)
const { createTestHost } = await import(`${wt}/packages/compiler/test-host.ts`)
const wabt = (await import(`${wt}/node_modules/wabt/index.js`)).default
const w = await wabt()
const lc = (src: string, off: number) => { const before = src.slice(0, off).split('\n'); return `${before.length}:${before.at(-1)!.length + 1}` }
const h = (s: string) => createHash('sha256').update(s).digest('hex').slice(0, 12)
for (const f of files) {
  const path = resolve(f)
  const out: string[] = [`### ${basename(f)}`]
  try {
    const load = await loadModule(path, { includeTests: true })
    if (load.errors.length) { for (const e of load.errors) out.push(`LOAD ${e.message}`); console.log(out.join('\n')); continue }
    const check = typecheckProgram(load.modules, path, { includeTests: true })
    let errs = 0
    for (const [p, r] of check.results) {
      const src = load.modules.get(p)!.source
      for (const e of r.errors) { errs++; out.push(`E ${basename(p)}:${lc(src, e.offset)} ${e.message}`) }
      for (const x of r.warnings) out.push(`W ${basename(p)}:${lc(src, x.offset)} ${x.message}`)
    }
    if (check.errors.length && !errs) for (const e of check.errors) out.push(`E? ${e.message}`)
    if (!check.errors.length) {
      const { wat, testExports, testTitles, standIns } = programToWatWithTests(load.modules, check.results, path)
      out.push(`TESTWAT ${h(wat)}`)
      try {
        const m = w.parseWat(f, wat, { simd: true, multi_value: true, bulk_memory: true })
        m.validate()
        const { buffer } = m.toBinary({})
        m.destroy()
        const mod = await WebAssembly.compile(buffer)
        let failedAt = -1
        const host = createTestHost(mod, (o: number) => { failedAt = o }, undefined, buffer, standIns)
        const inst = await WebAssembly.instantiate(mod, host.imports)
        host.attach(inst)
        for (const [t, name] of testExports.entries()) {
          try { failedAt = -1; (inst.exports[name] as Function)(); out.push(`  pass ${testTitles[t]}`) } catch (e: any) { out.push(`  FAIL ${testTitles[t]} ${e.message} at ${failedAt}`) }
        }
      } catch (e: any) { out.push(`TESTWAT ERROR ${String(e.message).split('\n')[0]}`) }
      const plain = typecheckProgram(load.modules, path, { includeTests: false })
      if (plain.errors.length) out.push(`PLAIN errors ${plain.errors.length}`)
      else {
        const pw = programToWat(load.modules, plain.results, path)
        let ok = 'ok'
        try { const m = w.parseWat(f, pw, { simd: true, multi_value: true, bulk_memory: true }); m.validate(); m.destroy() } catch (e: any) { ok = `INVALID ${String(e.message).split('\n')[0]}` }
        out.push(`WAT ${h(pw)} ${ok}`)
      }
    }
  } catch (e: any) { out.push(`CRASH ${e?.stack?.split('\n').slice(0, 3).join(' | ')}`) }
  console.log(out.join('\n'))
}
