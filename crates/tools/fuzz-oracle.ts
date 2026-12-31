// What the TypeScript compiler makes of a program the fuzzer wrote
// (`fuzz`, docs/design/rust-compiler.md): one JSON object a line on standard
// input, `{ id, content, run, wat }`, and one a line out, as soon as it is known,
// so that one process answers a whole run and the fuzzer waits for no start.
//
// An answer has the syntax error, or the errors with their places, and for a
// program with none its wasm, what its tests do in a test build, and what
// each exported function of no parameters gives. `run: false` asks for no
// running: the Rust side found that the program does not end.
//
// The TypeScript compiler is scaffolding, not truth (devlog/rewrite-rules.md).

import { typecheck, typecheckProgram } from '@encantis/compiler/checker'
import { moduleToWat, programToWatWithTests } from '@encantis/compiler/codegen'
import { parse } from '@encantis/compiler/parser'
import { createTestHost } from '@encantis/compiler/test-host'
import { loadFiles, wasmOfWat } from '@encantis/compiler/test-utils'

type Ask = { id: number; content: string; run: boolean; wat?: boolean }

const lineCol = (text: string, offset: number) => {
  const before = text.slice(0, offset)
  const line = before.split('\n').length
  return { line, col: offset - (before.lastIndexOf('\n') + 1) + 1 }
}

const first = (e: unknown) => String((e as Error)?.message ?? e).split('\n')[0]

// A result as the Rust side writes it: an i64 in decimal, any other number
// by the bits of the f64 it is, so that -0.0 is not 0 and a NaN is one NaN.
const shown = (value: unknown): string => {
  if (value === undefined) return 'none'
  // (a value of several registers is each of them, in order)
  if (Array.isArray(value)) return value.map(shown).join(',')
  if (typeof value === 'bigint') return `i${BigInt.asIntN(64, value)}`
  const n = value as number
  if (Number.isNaN(n)) return 'nan'
  return new BigUint64Array(new Float64Array([n]).buffer)[0].toString(16)
}

async function answer(ask: Ask): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = { id: ask.id }
  const source = ask.content
  try {
    const parsed = parse(source)
    out.parse = parsed.errors.length > 0 ? parsed.errors[0].message : null
    if (parsed.errors.length > 0 || !parsed.module) return out
    const check = typecheck(parsed.module as never, { source })
    const hasTests = /\btest\b/.test(source)
    out.errors = check.errors.map((e: { message: string; offset: number }) => ({ message: e.message, ...lineCol(source, e.offset) }))
    if (check.errors.length > 0) return out
    // The module as `encantis compile` builds it, without its tests
    let bytes: Uint8Array
    try {
      // (a module that has no test is checked the same without them)
      const plain = hasTests ? typecheck(parsed.module as never, { includeTests: false }) : check
      if (plain.errors.length > 0) throw new Error(`without its tests: ${plain.errors[0].message}`)
      const wat = moduleToWat(parsed.module as never, plain)
      if (ask.wat) out.wat = wat
      bytes = await wasmOfWat(wat, 'fuzz.wat')
      out.wasm = Buffer.from(bytes).toString('hex')
    } catch (e) {
      out.build = first(e)
      return out
    }
    if (!ask.run) return out
    try {
      const module = new WebAssembly.Module(bytes)
      const instance = new WebAssembly.Instance(module, {})
      const calls: [string, string][] = []
      for (const { name, kind } of WebAssembly.Module.exports(module)) {
        if (kind !== 'function') continue
        const f = instance.exports[name] as (...args: unknown[]) => unknown
        if (f.length !== 0) continue
        try {
          calls.push([name, shown(f())])
        } catch {
          calls.push([name, 'trap'])
        }
      }
      out.calls = calls
    } catch (e) {
      out.callsFailed = first(e)
    }
    // The test build, as `encantis test` runs it: one instance, in order
    if (!hasTests) {
      out.tests = { ran: [], failed: [] }
      return out
    }
    try {
      const { load, path } = await loadFiles({ 'module.ents': source }, { includeTests: true }, 'module.ents')
      const program = typecheckProgram(load.modules, path, { includeTests: true })
      if (program.errors.length > 0) throw new Error(`as a program: ${program.errors[0].message}`)
      const { wat, testExports } = programToWatWithTests(load.modules, program.results, path, undefined, {})
      const built = await wasmOfWat(wat, 'fuzz-tests.wat')
      const module = new WebAssembly.Module(built)
      const host = createTestHost(module, () => {}, undefined, built)
      const instance = new WebAssembly.Instance(module, host.imports as never)
      host.attach(instance)
      const failed: string[] = []
      for (const name of testExports) {
        try {
          ;(instance.exports[name] as () => void)()
        } catch {
          failed.push(name)
        }
      }
      out.tests = { ran: testExports, failed }
    } catch (e) {
      out.testBuild = first(e)
    }
  } catch (e) {
    out.threw = first(e)
  }
  return out
}

for await (const line of console) {
  if (!line.trim()) continue
  let ask: Ask
  try {
    ask = JSON.parse(line)
  } catch {
    continue
  }
  const out = await answer(ask)
  process.stdout.write(`${JSON.stringify(out)}\n`)
}
