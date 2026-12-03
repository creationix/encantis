// bun cmp.ts <worktree> <entry.ents> [--wat]
// Builds the program without tests and with tests, assembles both, and:
//  - compares every addr_* export (no params) between the two builds
//  - compares memory [0, size()) between the two builds (size: an export
//    that returns sizeof data of the build without tests), before any test
//  - runs each test: export with the real test host
import { resolve, join } from 'node:path'
import { writeFileSync } from 'node:fs'
const [wtArg, entryArg, ...rest] = process.argv.slice(2)
const wt = resolve(wtArg)
const { typecheckProgram } = await import(join(wt, 'packages/compiler/checker.ts'))
const { programToWat, programToWatWithTests } = await import(join(wt, 'packages/compiler/codegen.ts'))
const { loadModule } = await import(join(wt, 'packages/compiler/loader.ts'))
const { createTestHost } = await import(join(wt, 'packages/compiler/test-host.ts'))
const wabt = (await import(join(wt, 'node_modules/wabt/index.js'))).default
const w = await wabt()
const entry = resolve(entryArg)
const dump = rest.includes('--wat')
function assemble(wat: string, tag: string): { mod: WebAssembly.Module; bytes: Uint8Array } | null {
  try {
    const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true, mutable_globals: true })
    m.validate()
    const { buffer } = m.toBinary({})
    if (process.env.KEEP) writeFileSync(entry.replace(/\.ents$/, `.${tag.replace(/ /g,'_')}.wasm`), buffer)
    return { mod: new WebAssembly.Module(buffer), bytes: buffer }
  } catch (e: any) {
    console.log(`INVALID ${tag}: ${String(e.message).split('\n').slice(0, 6).join(' | ')}`)
    return null
  }
}
function stub(mod: WebAssembly.Module) {
  const imports: any = {}
  for (const imp of WebAssembly.Module.imports(mod)) {
    imports[imp.module] ??= {}
    if (imp.kind === 'function') imports[imp.module][imp.name] = () => 0
    if (imp.kind === 'global') imports[imp.module][imp.name] = 0
  }
  return imports
}
let bad = 0
const loadP = await loadModule(entry)
if (loadP.errors.length) { console.log('no-test load errors', loadP.errors.map((e: any) => e.message)); process.exit(1) }
const checkP = typecheckProgram(loadP.modules, entry, { includeTests: false })
if (checkP.errors.length) { console.log('no-test check errors', checkP.errors.map((e: any) => e.message)); process.exit(1) }
const watP = programToWat(loadP.modules, checkP.results, entry)
if (dump) writeFileSync(entry.replace(/\.ents$/, '.prog.wat'), watP)
const P = assemble(watP, 'no-test build')
const loadT = await loadModule(entry, { includeTests: true })
if (loadT.errors.length) { console.log('test load errors', loadT.errors.map((e: any) => e.message)); process.exit(1) }
const checkT = typecheckProgram(loadT.modules, entry, { includeTests: true })
if (checkT.errors.length) { console.log('test check errors', checkT.errors.map((e: any) => e.message)); process.exit(1) }
const { wat: watT, testExports, testTitles, standIns } = programToWatWithTests(loadT.modules, checkT.results, entry)
if (dump) writeFileSync(entry.replace(/\.ents$/, '.test.wat'), watT)
const T = assemble(watT, 'test build')
if (!P || !T) process.exit(2)
const prog = new WebAssembly.Instance(P.mod, stub(P.mod)).exports as any
const host = createTestHost(T.mod, (o: number) => console.log(`  assert failed at offset ${o}`), undefined, T.bytes, standIns)
const tinst = new WebAssembly.Instance(T.mod, host.imports)
host.attach(tinst)
const tst = tinst.exports as any
const snapP = prog.memory ? new Uint8Array(prog.memory.buffer).slice() : null
const snapT = tst.memory ? new Uint8Array(tst.memory.buffer).slice() : null
if (prog.size && snapP && snapT) {
  const n = prog.size()
  let diffs: number[] = []
  for (let i = 0; i < n; i++) if (snapP[i] !== snapT[i]) diffs.push(i)
  if (diffs.length) { bad++; console.log(`MEMDIFF in [0,${n}): ${diffs.length} bytes differ, first at ${diffs.slice(0, 8).join(',')}`) }
  else console.log(`memory [0,${n}) same; test build sizeof data ${tst.size()}`)
}
const addrs = Object.keys(prog).filter((n) => n.startsWith('addr_') || n.startsWith('val_'))
for (const name of addrs) {
  const a = prog[name]()
  const b = tst[name] ? tst[name]() : 'missing'
  const same = String(a) === String(b)
  if (!same) bad++
  console.log(`${same ? 'same' : 'DIFF'} ${name}: no tests ${a}, test build ${b}`)
}
for (const [i, name] of (testExports ?? Object.keys(tst).filter((n) => n.startsWith('test:'))).entries()) {
  try { tst[name](); console.log(`pass ${testTitles?.[i] ?? name}`) } catch (e: any) { bad++; console.log(`FAIL ${testTitles?.[i] ?? name}: ${e.message}`) }
}
console.log(bad ? `${bad} problem(s)` : 'all same')
