// What is parsed stays as it was parsed: what the checker finds out is in its
// TypeCheckResult, so a module checked and compiled again is what a fresh
// parse of it gives (#691). Each program is frozen, checked and compiled
// twice from one parse, without its tests and with them.

import { describe, expect, test } from 'bun:test'
import { Glob } from 'bun'
import { join } from 'node:path'
import { typecheck, typecheckProgram } from './checker'
import { moduleToWat, programToWat, programToWatWithTests } from './codegen'
import { type LoadResult, loadModule } from './loader'
import { parse } from './parser'

const ROOT = join(import.meta.dir, '../..')

function freeze<T>(root: T): T {
  const todo: unknown[] = [root]
  for (let node = todo.pop(); node !== undefined; node = todo.pop()) {
    if (node === null || typeof node !== 'object' || ArrayBuffer.isView(node) || Object.isFrozen(node)) continue
    Object.freeze(node)
    for (const value of Object.values(node)) if (value !== undefined) todo.push(value)
  }
  return root
}

// What a build says: its errors, or the module it writes
function said(build: () => { errors: { offset?: number; message: string }[]; wat: () => string }): string {
  const { errors, wat } = build()
  if (errors.length > 0) return errors.map((e) => `${e.offset}: ${e.message}`).join('\n')
  try {
    return wat()
  } catch (e) {
    return `throws ${(e as Error).message}`
  }
}

function moduleRound(module: NonNullable<ReturnType<typeof parse>['module']>, includeTests: boolean): string {
  return said(() => {
    const check = typecheck(module, { includeTests })
    return { errors: check.errors, wat: () => moduleToWat(module, check) }
  })
}

function programRound({ modules }: LoadResult, path: string, includeTests: boolean): string {
  return said(() => {
    const { errors, results } = typecheckProgram(modules, path, { includeTests })
    return { errors, wat: () => (includeTests ? programToWatWithTests(modules, results, path).wat : programToWat(modules, results, path, {})) }
  })
}

// Without the tests, with them, and the same again: each as from a fresh parse
const ROUNDS = [false, true, false, true]

const load = async (path: string) => {
  const loaded = await loadModule(path)
  expect(loaded.errors).toEqual([])
  for (const { module } of loaded.modules.values()) freeze(module)
  return loaded
}

describe('a program compiled again from one parse is the same', () => {
  const files = [...new Glob('{examples,lib}/**/*.ents').scanSync(ROOT)].filter((f) => !f.includes('node_modules')).sort()
  test.each(files)('%s', async (file) => {
    const path = join(ROOT, file)
    const once = await load(path)
    for (const tests of ROUNDS) expect(programRound(once, path, tests)).toBe(programRound(await load(path), path, tests))
  }, 60000)
})

describe('a block of the reference compiled again from one parse is the same', async () => {
  const text = await Bun.file(join(ROOT, 'docs/encantis.md')).text()
  const blocks = [...text.matchAll(/^```ents\n([\s\S]*?)^```/gm)].map((m) => ({ line: text.slice(0, m.index).split('\n').length, source: m[1] }))
  test.each(blocks.map((b) => [b.line, b.source] as const))('docs/encantis.md:%d', (_line, source) => {
    const { module } = parse(source)
    if (!module) return
    freeze(module)
    for (const tests of ROUNDS) expect(moduleRound(module, tests)).toBe(moduleRound(parse(source).module!, tests))
  }, 60000)
})

test('a string copied into data is laid out each time (#691)', () => {
  const { module } = parse('export memory 1\ndata bytes = mut [0:u8; 8]\nexport func go() { bytes[..] = "abcdefgh" }')
  const first = moduleRound(module!, false)
  expect(first).toContain('"abcdefgh"')
  expect(moduleRound(module!, false)).toBe(first)
})
