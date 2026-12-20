// The WAT preview: a program compiled with what it imports, shown in each
// mode, and measured as the CLI would write it.

import { describe, expect, test } from 'bun:test'
import { mappedFunctions } from '@encantis/cli/src/sourcemap'
import { optimizeByPlan, optimizeWasm, watToWasm } from '@encantis/cli/src/wasm'
import { readFile } from 'node:fs/promises'
import { basename, join, resolve } from 'node:path'
import { compileToWat, type OptLevel, type Optimizer, renderWat, type ReadFile, type WatDisplayMode } from './wat'
import { linesOf, linksOf, sourceOf } from './watLinks'

const examples = resolve(import.meta.dir, '../../../examples')
const fromDisk: ReadFile = path => readFile(path, 'utf8').catch(() => null)
const optimizer: Optimizer = { optimize: optimizeByPlan, places: async build => (await mappedFunctions(build)).functions }

async function watOf(path: string, read: ReadFile = fromDisk, withTests = false): Promise<string> {
  const compiled = await compileToWat(path, read, withTests)
  if ('error' in compiled) throw new Error(compiled.error)
  return compiled.wat
}

describe('compileToWat', () => {
  test('compiles a program with the module it imports', async () => {
    const wat = await watOf(join(examples, 'modular/main.ents'))
    expect(wat).toContain('(export "square_sum"')
    expect(wat).toContain('i32.mul')
  })

  test('reads each file through readFile, the text being edited included', async () => {
    const main = join(examples, 'modular/main.ents')
    const asked: string[] = []
    const edited = 'export func twice(a: i32) -> i32 => a * 2\n'
    const wat = await watOf(main, path => {
      asked.push(path)
      return path === main ? Promise.resolve(edited) : fromDisk(path)
    })
    expect(asked).toEqual([main])
    expect(wat).toContain('(export "twice"')
  })

  test('says why a program does not compile', async () => {
    const path = '/virtual/bad.ents'
    const typeError = await compileToWat(path, async () => 'export func f() -> i32 => nope\n', false)
    expect(typeError).toEqual({ error: expect.stringContaining(';; Type errors:') })
    const missing = await compileToWat(path, async p => (p === path ? 'import "./gone" ("g" func g())\n' : null), false)
    expect(missing).toEqual({ error: expect.stringContaining('Module not found') })
    // Nested deeper than wabt reads (reference 2.12): 75 whiles
    let body = 'acc += 1'
    for (let i = 74; i >= 0; i--) body = `let w${i}: u32 = 0\nwhile w${i} < 1 {\nw${i} += 1\n${body}\n}`
    const deep = await compileToWat(path, async () => `export func run() -> u32 {\nlet acc: u32 = 0\n${body}\nreturn acc\n}\n`, false)
    expect(deep).toEqual({ error: expect.stringContaining(";; function 'run' nests its code 7620 deep in wasm") })
  })

  test('includes the tests only when asked', async () => {
    const main = join(examples, 'modular/main.ents')
    expect(await watOf(main)).not.toContain('(export "test:')
    expect(await watOf(main, fromDisk, true)).toContain('(export "test:')
  })
})

describe('renderWat', () => {
  const file = join(examples, 'math/arithmetic.ents')

  test('raw is the compiler WAT, measured as `encantis wasm` writes it', async () => {
    const wat = await watOf(file)
    const { text, wasmSize } = await renderWat(wat, 'raw', 'none')
    expect(text).toBe(wat)
    expect(wasmSize).toBe((await watToWasm(file, wat)).length)
  })

  test('flat and folded are what wabt reads back, with the compiler names', async () => {
    const wat = await watOf(file)
    const flat = await renderWat(wat, 'flat', 'none')
    const folded = await renderWat(wat, 'folded', 'none')
    expect(flat.text).toContain('(module')
    expect(folded.text).not.toBe(flat.text)
    expect(flat.wasmSize).toBe(folded.wasmSize)
    const name = wat.match(/\(func (\$[\w-]+)/)?.[1] ?? ''
    expect(name).not.toBe('')
    expect(flat.text).toContain(name)
  })

  test('optimized as `encantis wasm -O` and `--release` optimize', async () => {
    const wat = await watOf(file)
    const wasm = await watToWasm(file, wat)
    for (const level of ['optimize', 'release'] as const) {
      const { text, wasmSize } = await renderWat(wat, 'folded', level, optimizer)
      expect(wasmSize).toBe((await optimizeWasm(wasm, level)).length)
      expect(text).toContain('(module')
    }
  })

  test('without an optimizer (the web) is never optimized', async () => {
    const wat = await watOf(file)
    const { wasmSize } = await renderWat(wat, 'folded', 'release')
    expect(wasmSize).toBe((await watToWasm(file, wat)).length)
  })

  test('says why the optimizer failed', async () => {
    const wat = await watOf(file)
    const { text, wasmSize } = await renderWat(wat, 'folded', 'optimize', { ...optimizer, optimize: () => Promise.reject(new Error('no binaryen')) })
    expect(wasmSize).toBeNull()
    expect(text).toContain(';; optimization error: no binaryen')
  })
})

describe('the links of the preview and its source', () => {
  const MAIN = `import "./lib" "half" func half(x: i32) -> i32
global count: u32 = 0
export func f(a: i32, n: u32) -> i32 {
  let s: i32 = 0
  for i in n {
    if a > 3 { s += a / (s + 2) }
  }
  count += 1
  while s > 9 {
    s -= half(s)
  }
  return s
}
// wabt writes the value of a float in a comment
export func scaled(x: f32) -> f32 => x * 0.5
test "f" {
  assert f(1, 2) == 0
}
`
  const LIB = 'export func half(x: i32) -> i32 {\n  return x / 2\n}\n'
  // (with the platform's own paths, as the loader makes them)
  const [main, lib, other] = ['main', 'lib', 'other'].map(name => resolve(`/w/${name}.ents`))
  const files: Record<string, string> = { [main]: MAIN, [lib]: LIB }
  const lineOf = (text: string, find: string) => text.slice(0, text.indexOf(find)).split('\n').length - 1

  async function linked(mode: WatDisplayMode, level: OptLevel, withTests = false) {
    const program = await compileToWat(main, async path => files[path] ?? null, withTests)
    if ('error' in program) throw new Error(program.error)
    const rendered = await renderWat(program.wat, mode, level, optimizer)
    const links = await linksOf(program, rendered, mode, optimizer)
    const { text } = rendered
    const from = (offset: number) => {
      const place = sourceOf(links, text, offset)
      return place && `${basename(place.path)}:${place.line + 1}`
    }
    const shown = (path: string, line: number) => linesOf(links, text, p => p === path, line, line).flatMap(([a, b]) => text.split('\n').slice(a, b + 1)).join('\n')
    return { text, links, from, shown }
  }

  const forms: [WatDisplayMode, OptLevel][] = [['raw', 'none'], ['flat', 'none'], ['folded', 'none'], ['flat', 'optimize'], ['folded', 'optimize'], ['folded', 'release']]
  for (const [mode, level] of forms) {
    test(`${mode}, ${level === 'none' ? 'not optimized' : level}`, async () => {
      const { text, links, from, shown } = await linked(mode, level)
      // Each function's instructions are linked, and most have a place
      expect(links.length).toBeGreaterThan(0)
      for (const f of links) {
        expect(f.instructions.length).toBeGreaterThan(0)
        expect(f.instructions.filter(i => i.place).length).toBeGreaterThan(f.instructions.length * 0.9)
      }
      // From the code to its source, and from the source to its code
      expect(from(text.indexOf('i32.div_s'))).toBe('main.ents:6')
      expect(from(text.indexOf('global.set'))).toBe('main.ents:8')
      expect(shown(main, lineOf(MAIN, 'a / '))).toContain('i32.div_s')
      expect(shown(main, lineOf(MAIN, 'count += 1'))).toContain('global.set')
      expect(shown(main, lineOf(MAIN, 'count += 1'))).not.toContain('i32.div_s')
      // Nothing comes from the line of the global, or of another file's name
      expect(shown(main, lineOf(MAIN, 'global count'))).toBe('')
      expect(shown(other, 5)).toBe('')
    })
  }

  test('a function goes to its declaration, from its name and from a call of it', async () => {
    for (const mode of ['raw', 'flat', 'folded'] as const) {
      const { text, from, shown } = await linked(mode, 'none')
      expect(from(text.indexOf('(func $f') + 7)).toBe('main.ents:3')
      const call = /call (\$[\w$]*half)/.exec(text)
      expect(from((call?.index ?? 0) + 8)).toBe('lib.ents:1')
      expect(from(text.indexOf('(func $lib$half') + 7)).toBe('lib.ents:1')
      // The line a function is declared on, which no instruction is of
      expect(shown(lib, 0)).toContain('(func $lib$half')
      expect(from(text.indexOf('(memory'))).toBeNull()
    }
  })

  test('with the tests in it', async () => {
    const { text, links, from, shown } = await linked('folded', 'none', true)
    expect(links.every(f => f.instructions.length > 0)).toBe(true)
    expect(shown(main, lineOf(MAIN, 'assert f'))).toContain('(call $f')
    expect(from(text.indexOf('(call $f') + 1)).toBe('main.ents:3')
  })
})
