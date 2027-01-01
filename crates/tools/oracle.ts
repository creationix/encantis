// What the TypeScript compiler makes of each case of the spec, for the Rust
// compiler to be compared with: the cases come from the Rust reader on
// standard input (`spec --cases`), one JSON object a line, and go out the
// same way with what was found.
//
//   cargo run -q -p encantis-tools --bin spec -- --cases | bun crates/tools/oracle.ts > oracle.jsonl
//
// With --release each module also comes as the released command optimizes it,
// with -O (`optimized`) and with --release (`release`), and with the sizes
// `--size` prints of the module and of its release build (`sizes`: gzip,
// then brotli), for `spec --release`. That is slow, and no part of the
// default run.
//
// The TypeScript compiler is scaffolding, not truth (devlog/rewrite-rules.md):
// a difference is a bug of the Rust compiler or a change made on purpose,
// and this file only says where they differ.

import { typecheck, typecheckProgram } from '@encantis/compiler/checker'
import { programToWat } from '@encantis/compiler/codegen'
import { loadModule } from '@encantis/compiler/loader'
import { parse } from '@encantis/compiler/parser'
import { runTestsOfSource, wasmOfWat, watOfSource } from '@encantis/compiler/test-utils'
import { brotliSize, gzipSize, optimizeWasm } from '../../packages/cli/src/wasm'

const release = process.argv.includes('--release')

// `files`: the others of its program, by their paths
type Case = {
  id: string; rule: string; content: string; compile: boolean; checkHost: boolean; twin: { content: string; checkHost: boolean } | null
  path: string; files: Record<string, string>
}

const lineCol = (text: string, offset: number) => {
  const before = text.slice(0, offset)
  const line = before.split('\n').length
  return { line, col: offset - (before.lastIndexOf('\n') + 1) + 1 }
}

// The module of a case, of one file or of several, from the text the
// compiler wrote of it, and with --release what the optimizer makes of its
// bytes, which are all that it is given of a program.
const writeModule = async (c: Case, wat: string, out: Record<string, unknown>) => {
  out.wat = wat
  const wasm = await wasmOfWat(wat, c.id)
  out.wasm = Buffer.from(wasm).toString('hex')
  if (!release) return
  const sizes: Record<string, number[]> = { wasm: [gzipSize(wasm), brotliSize(wasm)] }
  out.sizes = sizes
  for (const [key, mode] of [['optimized', 'optimize'], ['release', 'release']] as const) {
    try {
      const made = await optimizeWasm(wasm, mode)
      out[key] = Buffer.from(made).toString('hex')
      sizes[key] = [gzipSize(made), brotliSize(made)]
    } catch (e) {
      out[key] = { failed: String((e as Error).message).split('\n')[0] }
    }
  }
}

// What the compiler makes of a case whose source imports other files, as the
// command does of a program: its errors, each with its file, and its module.
const root = new URL('../..', import.meta.url).pathname
const ofFiles = async (c: Case, out: Record<string, unknown>) => {
  const texts = new Map([...Object.entries(c.files), [c.path, c.content]])
  const loaded = (includeTests: boolean) => loadModule(c.path, {
    includeTests,
    // (this compiler reads what the tests of an imported file import too)
    readFile: async (file) => {
      if (!texts.has(file) && await Bun.file(root + file).exists()) texts.set(file, await Bun.file(root + file).text())
      return texts.get(file) ?? null
    },
    realPath: (file) => file,
  })
  const load = await loaded(true)
  if (load.errors.length > 0) {
    out.errors = load.errors.map((e) => ({ message: e.message, file: e.filePath, line: 0, col: 0 }))
    return
  }
  const check = typecheckProgram(load.modules, c.path, { includeTests: true })
  const said = (of: 'errors' | 'warnings') => [...check.results].flatMap(([file, result]) =>
    result[of].map((e) => ({ message: e.message, file, ...lineCol(texts.get(file) as string, e.offset) })))
  out.errors = said('errors')
  if (check.errors.length > 0) return
  out.warnings = said('warnings')
  try {
    const { modules } = await loaded(false)
    const plain = typecheckProgram(modules, c.path, { includeTests: false })
    await writeModule(c, programToWat(modules, plain.results, c.path, { checkHost: c.checkHost }), out)
  } catch (e) {
    out.build = String((e as Error).message).split('\n')[0]
  }
}

const input = await Bun.stdin.text()
for (const row of input.split('\n').filter(Boolean)) {
  const c = JSON.parse(row) as Case
  const out: Record<string, unknown> = { id: c.id }
  try {
    const parsed = parse(c.content, { startRule: c.rule })
    out.parse = parsed.errors.length > 0 ? parsed.errors[0].message : null
    if (parsed.errors.length === 0 && Object.keys(c.files).length > 0) await ofFiles(c, out)
    else if (parsed.errors.length === 0 && c.rule === 'Module') {
      const check = typecheck(parsed.module as never, { source: c.content })
      out.errors = check.errors.map((e: { message: string; offset: number }) => ({ message: e.message, ...lineCol(c.content, e.offset) }))
      if (check.errors.length === 0) {
        out.warnings = check.warnings.map((w: { message: string; offset: number }) => ({ message: w.message, ...lineCol(c.content, w.offset) }))
        try {
          await writeModule(c, watOfSource(c.content, { checkHost: c.checkHost }), out)
          const tests = await runTestsOfSource(c.content, {}, { checkHost: c.checkHost })
          out.ran = tests.ran
          out.failed = tests.failed
        } catch (e) {
          out.build = String((e as Error).message).split('\n')[0]
        }
      }
    }
  } catch (e) {
    out.threw = String((e as Error).message).split('\n')[0]
  }
  console.log(JSON.stringify(out))
}
