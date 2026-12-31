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

import { typecheck } from '@encantis/compiler/checker'
import { parse } from '@encantis/compiler/parser'
import { runTestsOfSource, wasmOfWat, watOfSource } from '@encantis/compiler/test-utils'
import { brotliSize, gzipSize, optimizeWasm } from '../../packages/cli/src/wasm'

const release = process.argv.includes('--release')

type Case = { id: string; rule: string; content: string; compile: boolean; checkHost: boolean; twin: { content: string; checkHost: boolean } | null }

const lineCol = (text: string, offset: number) => {
  const before = text.slice(0, offset)
  const line = before.split('\n').length
  return { line, col: offset - (before.lastIndexOf('\n') + 1) + 1 }
}

const input = await Bun.stdin.text()
for (const row of input.split('\n').filter(Boolean)) {
  const c = JSON.parse(row) as Case
  const out: Record<string, unknown> = { id: c.id }
  try {
    const parsed = parse(c.content, { startRule: c.rule })
    out.parse = parsed.errors.length > 0 ? parsed.errors[0].message : null
    if (parsed.errors.length === 0 && c.rule === 'Module') {
      const check = typecheck(parsed.module as never, { source: c.content })
      out.errors = check.errors.map((e: { message: string; offset: number }) => ({ message: e.message, ...lineCol(c.content, e.offset) }))
      if (check.errors.length === 0) {
        out.warnings = check.warnings.map((w: { message: string; offset: number }) => ({ message: w.message, ...lineCol(c.content, w.offset) }))
        try {
          const wat = watOfSource(c.content, { checkHost: c.checkHost })
          out.wat = wat
          const wasm = await wasmOfWat(wat, c.id)
          out.wasm = Buffer.from(wasm).toString('hex')
          if (release) {
            out.sizes = { wasm: [gzipSize(wasm), brotliSize(wasm)] }
            for (const [key, mode] of [['optimized', 'optimize'], ['release', 'release']] as const) {
              try {
                const made = await optimizeWasm(wasm, mode)
                out[key] = Buffer.from(made).toString('hex')
                ;(out.sizes as Record<string, number[]>)[key] = [gzipSize(made), brotliSize(made)]
              } catch (e) {
                out[key] = { failed: String((e as Error).message).split('\n')[0] }
              }
            }
          }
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
