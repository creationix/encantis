// What the TypeScript compiler makes of a program the fuzzer wrote
// (`fuzz`, docs/design/rust-compiler.md): one JSON object a line on standard
// input, `{ id, content, run, wat }`, and one a line out, as soon as it is known,
// so that one process answers a whole run and the fuzzer waits for no start.
//
// An answer has the syntax error, or the errors with their places, and for a
// program with none its wasm, what its tests do in a test build, and what
// each exported function of no parameters gives, and what each does that the
// program says the host calls, with what it says the host gives
// (`fuzz/hostgen.rs`). `run: false` asks for no
// running: the Rust side found that the program does not end.
//
// The TypeScript compiler is scaffolding, not truth (devlog/rewrite-rules.md).

import { typecheck, typecheckProgram } from '@encantis/compiler/checker'
import { moduleToWat, programToWat, programToWatWithTests } from '@encantis/compiler/codegen'
import { parse } from '@encantis/compiler/parser'
import { createTestHost } from '@encantis/compiler/test-host'
import { loadFiles, wasmOfWat } from '@encantis/compiler/test-utils'

type Ask = { id: number; content: string; run: boolean; wat?: boolean }

const lineCol = (text: string, offset: number) => {
  const before = text.slice(0, offset)
  const line = before.split('\n').length
  return { line, col: offset - (before.lastIndexOf('\n') + 1) + 1 }
}

// What went wrong, in a line. (Of a module that wabt does not take, that line
// says nothing yet, and what is wrong follows.)
const first = (e: unknown) => {
  const [said, next] = String((e as Error)?.message ?? e).split('\n')
  return said.endsWith('failed:') && next ? `${said} ${next}` : said
}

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

// Registers as a comment of a program says them (`fuzz/hostgen.rs`).
const registers = (list: string) =>
  list
    .split(', ')
    .filter(Boolean)
    .map((said) => (said.endsWith('n') ? BigInt(said.slice(0, -1)) : Number(said)))

// An instance of a module, and what the host gives it: for each import that
// a comment of the program names, `// host gives f: (5, 7n) (1, 2n)`, those
// answers, one each time that the program calls the host, and the stand-in of
// a test for the rest, which reads the instance's memory. `asked` gets the
// first of those calls.
const instanceOf = (source: string, module: WebAssembly.Module, bytes: Uint8Array, asked: string[]) => {
  const host = createTestHost(module, () => {}, () => {}, bytes)
  const { imports } = host
  let times = 0
  for (const { module: from, name, kind } of WebAssembly.Module.imports(module)) {
    const start = `// host gives ${name}: (`
    const line = source.split('\n').find((line) => line.startsWith(start))
    if (!line || from === 'test') continue
    const answers = line.slice(start.length, -1).split(') (').map(registers)
    if (kind === 'global') {
      imports[from][name] = answers[0][0] as never
      continue
    }
    imports[from][name] = (...args: unknown[]) => {
      const answer = answers[times++ % answers.length]
      if (asked.length < 24) asked.push(`; ${name}(${args.map(shown).join(', ')})`)
      return answer.length > 1 ? answer : answer[0]
    }
  }
  const instance = new WebAssembly.Instance(module, imports as never)
  host.attach(instance)
  return instance
}

// The calls that the comments of a program say the host makes, each on an
// instance of its own: what each gives and the memory it leaves, or `trap`,
// and how it called the host (`execute::host` in Rust, whose words these are).
const hostCalls = (source: string, module: WebAssembly.Module, bytes: Uint8Array): [string, string][] => {
  const calls: [string, string][] = []
  for (const line of source.split('\n')) {
    const [, call, name, list] = /^\/\/ host: (([^(]+)\((.*)\))$/.exec(line) ?? []
    if (!call) continue
    const asked: string[] = []
    const instance = instanceOf(source, module, bytes, asked)
    const f = instance.exports[name] as ((...args: unknown[]) => unknown) | undefined
    const args = registers(list)
    if (typeof f !== 'function' || f.length !== args.length) continue
    try {
      const gave = f(...args)
      const memory = instance.exports.memory as WebAssembly.Memory | undefined
      let left = 0
      if (memory) {
        left = 0x811c9dc5
        const size = Math.min(memory.buffer.byteLength, 65536)
        if (size > 32768) for (const word of new Uint32Array(memory.buffer, 32768, (size - 32768) / 4)) left = Math.imul(left ^ word, 0x01000193)
      }
      calls.push([call, `${gave === undefined ? '' : shown(gave)}; ${(left >>> 0).toString(16)}${asked.join('')}`])
    } catch (e) {
      // (an argument of another type: the function was made smaller)
      if (e instanceof TypeError) continue
      calls.push([call, `trap${asked.join('')}`])
    }
  }
  return calls
}

// The line between the files of a program that is written as one text
// (`split.rs`): what is after it is the file that the rest imports.
const BETWEEN = '\n//// lib.ents\n'

const filesOf = (source: string): Record<string, string> => {
  const [main, lib] = source.split(BETWEEN)
  return lib === undefined ? { 'main.ents': source } : { 'main.ents': `${main}\n`, 'lib.ents': lib }
}

// What the errors of a program of two files are, by their places in the one
// text, and its module without its tests. Null where a file does not parse,
// which is said of the text.
const ofTwo = async (source: string, out: Record<string, unknown>) => {
  const files = filesOf(source)
  const start = (file: string) => (file.endsWith('lib.ents') ? source.indexOf(BETWEEN) + BETWEEN.length : 0)
  for (const [name, text] of Object.entries(files)) {
    const { errors } = parse(text)
    if (errors.length === 0) continue
    const above = source.slice(0, start(name)).split('\n').length - 1
    out.parse = errors[0].message.replace(/^Line (\d+)/, (_, line) => `Line ${Number(line) + above}`)
    return null
  }
  out.parse = null
  const { load, path } = await loadFiles(files, { includeTests: true })
  const { results } = typecheckProgram(load.modules, path, { includeTests: true })
  out.errors = [...results].flatMap(([file, { errors }]) => errors.map((e) => ({ message: e.message, ...lineCol(source, e.offset + start(file)) })))
  return async (checkHost: boolean) => {
    const { load, path } = await loadFiles(files, { includeTests: false })
    const check = typecheckProgram(load.modules, path, { includeTests: false })
    if (check.errors.length > 0) throw new Error(`without its tests: ${check.errors[0].message}`)
    return programToWat(load.modules, check.results, path, { checkHost })
  }
}

const ofOne = async (source: string, out: Record<string, unknown>) => {
  const parsed = parse(source)
  out.parse = parsed.errors.length > 0 ? parsed.errors[0].message : null
  if (parsed.errors.length > 0 || !parsed.module) return null
  const check = typecheck(parsed.module as never, { source })
  // (it cannot tell, without the file that a name is imported from)
  out.partial = check.partial
  out.errors = check.errors.map((e: { message: string; offset: number }) => ({ message: e.message, ...lineCol(source, e.offset) }))
  return async (checkHost: boolean) => {
    // (a module that has no test is checked the same without them)
    const plain = /\btest\b/.test(source) ? typecheck(parsed.module as never, { includeTests: false }) : check
    if (plain.errors.length > 0) throw new Error(`without its tests: ${plain.errors[0].message}`)
    return moduleToWat(parsed.module as never, plain, { checkHost })
  }
}

async function answer(ask: Ask): Promise<Record<string, unknown>> {
  const out: Record<string, unknown> = { id: ask.id }
  const source = ask.content
  try {
    const written = await (source.includes(BETWEEN) ? ofTwo : ofOne)(source, out)
    if (!written || (out.errors as unknown[]).length > 0) return out
    const hasTests = /\btest\b/.test(source)
    // The module as `encantis compile` builds it, without its tests
    let bytes: Uint8Array
    try {
      const wat = await written(source.split('\n').includes('// host: --check-host'))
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
      const instance = instanceOf('', module, bytes, [])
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
      out.calls = [...calls, ...hostCalls(source, module, bytes)]
    } catch (e) {
      out.callsFailed = first(e)
    }
    // The test build, as `encantis test` runs it: one instance, in order
    if (!hasTests) {
      out.tests = { ran: [], failed: [] }
      return out
    }
    try {
      const { load, path } = await loadFiles(filesOf(source), { includeTests: true })
      const program = typecheckProgram(load.modules, path, { includeTests: true })
      if (program.errors.length > 0) throw new Error(`as a program: ${program.errors[0].message}`)
      const { wat, testExports } = programToWatWithTests(load.modules, program.results, path, undefined, {})
      const built = await wasmOfWat(wat, 'fuzz-tests.wat')
      const module = new WebAssembly.Module(built)
      const host = createTestHost(module, () => {}, () => {}, built)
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
