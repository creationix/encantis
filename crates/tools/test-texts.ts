// Every text that a test of the TypeScript compiler gives its parser, for
// the Rust compiler to be compared on them too (`texts`,
// docs/design/rust-compiler.md): a preload for `bun test`, so that no file
// under packages/ changes for it.
//
//   TEXTS=dir bun test --preload ./crates/tools/test-texts.ts [FILE...]
//
// Each process writes a file of its own in the folder, a JSON object a line:
// the test file, the line in it that asked for the text, and the text. The
// line tells the programs written by hand from those a test makes at
// random, which all come from one (`texts --cases`). A text is written once
// for each line that asks for it.

import { mock } from 'bun:test'
import { appendFileSync, mkdirSync } from 'node:fs'
import { relative, resolve } from 'node:path'

const dir = process.env.TEXTS
const root = resolve(import.meta.dir, '../..')
const path = resolve(root, 'packages/compiler/parser.ts')

if (dir) {
  mkdirSync(dir, { recursive: true })
  const out = `${dir}/${process.pid}.jsonl`
  const real = { ...(await import(path)) }
  const seen = new Set<string>()
  const parse = (source: string, options: { startRule?: string } = {}) => {
    if ((options.startRule ?? 'Module') === 'Module') {
      // (the outermost line of a test file that led here: its own, and not
      // that of a function that many of its tests call)
      const limit = Error.stackTraceLimit
      Error.stackTraceLimit = 100
      const stack = new Error().stack ?? ''
      Error.stackTraceLimit = limit
      const at = [...stack.matchAll(/(\/[^\s():]+\.test\.ts):(\d+):\d+/g)].at(-1)
      // (where no line of one is left on the stack, the file that runs)
      const row = JSON.stringify({ file: relative(root, at ? at[1] : Bun.main), line: at ? Number(at[2]) : 0, content: source })
      const key = Bun.hash(row).toString(36)
      if (!seen.has(key)) {
        seen.add(key)
        appendFileSync(out, `${row}\n`)
      }
    }
    return real.parse(source, options)
  }
  mock.module(path, () => ({ ...real, parse }))
}
