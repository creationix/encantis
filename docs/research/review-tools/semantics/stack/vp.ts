// usage: bun vp.ts <compilerRoot> <cases.txt> [--json] [-v]
// Independent verifier probe. Each case (separated by `### name`) is written to a file and taken
// through the CLI's own path: loadModule -> typecheckProgram -> programToWat -> wabt validate -> run.
// A line `//> expr` is a JS expression over the exports `e` (and `mem(addr, n)`, `u8`, `dv`).
// A line `//! tools` also runs the editor tools (meta, queries at every offset) and reports throws.
// Status: PARSE | REJECT msg | CHECK-THROW | CODEGEN-THROW | INVALID | OK n bytes ; then call values.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { tmpdir } from 'node:os'

const root = resolve(process.argv[2])
const json = process.argv.includes('--json')
const verbose = process.argv.includes('-v')
const C = `${root}/packages/compiler`
const { parse } = await import(`${C}/parser.ts`)
const checker = await import(`${C}/checker.ts`)
const codegen = await import(`${C}/codegen.ts`)
const loader = await import(`${C}/loader.ts`)
const meta = await import(`${C}/meta.ts`)
let queries: any = null
try {
  queries = await import(`${C}/queries.ts`)
} catch {}
const wabt = (await import(`${root}/node_modules/wabt/index.js`)).default
const w = await wabt()

const tmp = `${process.env.TMPDIR ?? tmpdir()}/vp-${process.pid}`
mkdirSync(tmp, { recursive: true })

const text = readFileSync(process.argv[3], 'utf8')
const cases = text
  .split(/^### /m)
  .slice(1)
  .map((c) => {
    const nl = c.indexOf('\n')
    return [c.slice(0, nl).trim(), c.slice(nl + 1)] as [string, string]
  })

const show = (v: any): string =>
  Array.isArray(v) ? `[${v.map(show).join(', ')}]` : typeof v === 'bigint' ? `${v}n` : String(v)
const first = (e: any) => String(e?.message ?? e).split('\n')[0].slice(0, 200)

function toolThrows(src: string): string[] {
  const out: string[] = []
  const p = parse(src)
  if (!p.module) return out
  try {
    meta.buildMeta(p.module, src)
  } catch (e) {
    out.push(`meta: ${first(e)}`)
  }
  if (!queries) return out
  let check: any
  try {
    check = checker.typecheck(p.module, { source: src })
  } catch (e) {
    out.push(`typecheck: ${first(e)}`)
    return out
  }
  // gotoDefinition/hover/findReferences/rename/signatureHelp(source, module, check, offset); documentSymbols(source, module, check)
  for (const name of ['gotoDefinition', 'hover', 'findReferences', 'rename', 'signatureHelp']) {
    const f = queries[name]
    if (typeof f !== 'function') continue
    const seen = new Set<string>()
    for (let off = 0; off <= src.length; off++) {
      try {
        f(src, p.module, check, off)
      } catch (e) {
        const m = `${name}: ${first(e)}`
        if (!seen.has(m)) {
          seen.add(m)
          out.push(`${m} @${off}`)
        }
      }
    }
  }
  try {
    queries.documentSymbols?.(src, p.module, check)
  } catch (e) {
    out.push(`documentSymbols: ${first(e)}`)
  }
  return out
}

const results: any[] = []
let n = 0
for (const [name, src] of cases) {
  const r: any = { name, status: '', calls: [] as string[] }
  results.push(r)
  const file = `${tmp}/c${n++}.ents`
  writeFileSync(file, src)
  try {
    if (/^\s*\/\/! tools/m.test(src)) {
      const t = toolThrows(src)
      r.tools = t.length ? t : ['tools ok']
    }
    const load = await loader.loadModule(file)
    if (load.errors.length) {
      r.status = `PARSE ${first(load.errors[0])}`
      continue
    }
    const om = src.match(/^\s*\/\/! opts (.*)$/m)
    const opts = om ? JSON.parse(om[1]) : {}
    let check: any
    try {
      // the editor's check (tests included) must not throw either
      const loadT = await loader.loadModule(file, { includeTests: true })
      const ct = checker.typecheckProgram(loadT.modules, file, { ...opts, includeTests: true })
      check = checker.typecheckProgram(load.modules, file, { ...opts, includeTests: false })
      if (ct.errors.length !== check.errors.length && !/\btest\b/.test(src)) r.note = `tests-check differs: ${ct.errors.length} vs ${check.errors.length}`
    } catch (e) {
      r.status = `CHECK-THROW ${first(e)}`
      continue
    }
    if (check.errors.length) {
      const msgs: string[] = []
      for (const [, res] of check.results) for (const e of res.errors) msgs.push(e.message)
      r.status = `REJECT ${msgs.join(' ;; ').slice(0, 300)}`
      continue
    }
    let wat: string
    try {
      wat = codegen.programToWat(load.modules, check.results, file)
    } catch (e) {
      r.status = `CODEGEN-THROW ${first(e)}`
      continue
    }
    if (verbose) console.log(wat)
    let bin: Uint8Array
    try {
      const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true })
      try {
        m.validate()
        bin = m.toBinary({}).buffer
      } finally {
        m.destroy()
      }
    } catch (e: any) {
      r.status = `INVALID ${String(e.message).split('\n').slice(1, 3).join(' / ').slice(0, 200)}`
      continue
    }
    r.status = `OK ${bin.length}b`
    const calls = [...src.matchAll(/^\s*\/\/> (.*)$/gm)].map((m) => m[1])
    if (calls.length) {
      const imports = new Proxy({}, { get: () => new Proxy({}, { get: () => () => 0 }) })
      let inst: WebAssembly.Instance
      try {
        inst = new WebAssembly.Instance(new WebAssembly.Module(bin), imports as any)
      } catch (e) {
        r.calls.push(`INSTANTIATE-THROW ${first(e)}`)
        continue
      }
      const e: any = inst.exports
      const mem = (a = 0, len = 16) => Array.from(new Uint8Array(e.memory.buffer, a, len)).join(',')
      // sweep(f, base, len): call f over edge arguments (1 or 2 integer params, i32 or i64) and report
      // every byte written outside [base, base+len): 'in-bounds (n calls, k writes)' or 'OOB @off args=..'
      const sweep = (f: any, base: number, len = 16, bits = 0) => {
        let edges = [0, 1, 2, 3, 4, 7, 8, 9, 15, 16, 17, 27, 28, 31, 32, 33, 59, 60, 63, 64, 65, 127, 128, 255, 256, 257, 4095, 65535, 65536, 0x7fffffff, 0x80000000, 0xfffffff0, 0xffffffff, -1, -2, -16]
        if (bits) edges = [...new Set(edges.map((v) => (v >>> 0) % 2 ** bits))]
        const big = [...edges.map(BigInt), 0x7fffffffffffffffn, -0x8000000000000000n, 0xffffffffn << 28n, 1n << 60n, 0xfn << 60n, (1n << 64n) - 1n]
        const u8 = new Uint8Array(e.memory.buffer)
        const argsets: any[][] = []
        const pick = (bigs: boolean) => (bigs ? big : edges)
        const shapes = f.length === 1 ? [[false], [true]] : [[false, false], [true, true], [false, true], [true, false]]
        let calls = 0
        let writes = 0
        for (const shape of shapes) {
          const lists = shape.map(pick)
          const sets = lists.length === 1 ? lists[0].map((a: any) => [a]) : lists[0].flatMap((a: any) => lists[1].map((b: any) => [a, b]))
          let typeOk = true
          for (const args of sets) {
            u8.fill(0, 0, 4096)
            try {
              f(...args)
            } catch (err) {
              if (err instanceof TypeError) {
                typeOk = false
                break
              }
              continue // a trap is not a write
            }
            calls++
            for (let i = 0; i < 4096; i++)
              if (u8[i] !== 0) {
                writes++
                if (i < base || i >= base + len) return `OOB @${i - base} args=${show(args)}`
              }
          }
          if (typeOk) argsets.push(shape)
        }
        return `in-bounds (${calls} calls, ${writes} writes)`
      }
      for (const call of calls) {
        let out: string
        try {
          out = show(new Function('e', 'mem', 'sweep', `return (${call})`)(e, mem, sweep))
        } catch (err) {
          out = `TRAP ${first(err).slice(0, 80)}`
        }
        r.calls.push(`${call} = ${out}`)
      }
    }
  } catch (e) {
    r.status = `THROW ${first(e)}`
  }
}
if (json) console.log(JSON.stringify(results))
else
  for (const r of results) {
    console.log(`${r.name} | ${r.status}${r.note ? ` [${r.note}]` : ''}`)
    for (const c of r.calls) console.log(`    ${c}`)
    for (const t of r.tools ?? []) console.log(`    !! ${t}`)
  }
