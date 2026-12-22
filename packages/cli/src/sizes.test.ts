// The bytes of each function of a module (wasm --functions), and what
// differs between two builds (--compare, --expect).

import { describe, expect, test } from 'bun:test'
import { existsSync, readFileSync } from 'node:fs'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import wabt from 'wabt'
import { compare, comparisonText, measure, sizesOf, sizesText } from './sizes'

const CLI = join(import.meta.dir, 'cli.ts')

// A module of functions written as WAT, with their names in it or not
async function moduleOf(functions: string[], names: boolean, imports = ''): Promise<Uint8Array> {
  const module = (await wabt()).parseWat('m.wat', `(module ${imports} (memory (export "memory") 1) ${functions.join('\n')} (data (i32.const 8) "abc"))`)
  try {
    return module.toBinary({ write_debug_names: names }).buffer
  } finally {
    module.destroy()
  }
}

const LEAF = '(func $leaf (param i32) (result i32) local.get 0 i32.const 1 i32.add)'
const TWICE = '(func $twice (param i32) (result i32) local.get 0 call $leaf call $leaf)'
const BIG = '(func $big (param i32) (result i32) local.get 0 i32.const 100000 i32.mul call $twice)'
const RUN = '(func $run (export "run") (param i32) (result i32) local.get 0 call $big)'
const GONE = '(func $gone (param i32 i32) (result i32) local.get 0 local.get 1 i32.sub)'
const ADDED = '(func $added (result i64) i64.const 7)'

describe("a module's functions", () => {
  // Each function with the count of its bytes before it, as the code section
  // has it, and the rest of the file by kind: every byte is counted once
  test('the bytes of each function and of the rest add up to the file', async () => {
    const wasm = await moduleOf([LEAF, TWICE, BIG, RUN], true)
    const sizes = sizesOf(measure(wasm))
    expect(sizes.functions).toEqual([
      { name: 'big', bytes: 12 },
      { name: 'twice', bytes: 9 },
      { name: 'leaf', bytes: 8 },
      { name: 'run', bytes: 7 },
    ])
    const { total, ...parts } = sizes.parts
    expect(total).toBe(wasm.length)
    expect(Object.values(parts).reduce((sum, bytes) => sum + bytes)).toBe(total)
    expect(parts.functions).toBe(36)
    expect(sizesText(sizes)).toBe(`bytes  function
   12  big
    9  twice
    8  leaf
    7  run

   36  functions (4)
   ${parts.data}  data
    0  imports
   ${parts.exports}  exports
   ${parts.custom}  custom sections
   ${parts.rest}  the rest
  ${total}  total`)
  })

  // A module that names no function has them by their numbers, which count
  // the functions it imports first; a build gives the names it knows
  test('a function without a name is listed by its number', async () => {
    const wasm = await moduleOf([LEAF, TWICE], false, '(import "env" "log" (func (param i32))) (import "env" "table" (table 1 funcref)) (import "env" "base" (global i32))')
    expect(sizesOf(measure(wasm)).functions.map((f) => f.name)).toEqual(['function 2', 'function 1'])
    expect(sizesOf(measure(wasm, ['log', 'first', null])).functions.map((f) => f.name)).toEqual(['function 2', 'first'])
    expect(sizesOf(measure(wasm)).parts.imports).toBeGreaterThan(0)
  })

  test('what is no wasm module is refused', () => {
    expect(() => measure(new TextEncoder().encode('export func f() {}'))).toThrow('it does not start as a wasm module does')
    expect(() => measure(new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, 10, 100, 1]))).toThrow('it ends in the middle of a section')
  })
})

describe('two modules compared', () => {
  // `added` is before the others, so `leaf` has another number where `twice`
  // calls it, and `big` multiplies by a smaller constant
  const before = [LEAF, GONE, TWICE, BIG, RUN]
  const after = [ADDED, LEAF, TWICE, BIG.replace('100000', '10'), RUN]
  const listed = (other: string, gone: string) => `before  after  change  function
    12     10      -2  big
            5      +5  added (only in this build)
     8             -8  ${gone} (only in ${other})

    44     39      -5  functions (5)
    11     11       0  data
     0      0       0  imports`

  test('by the names both have', async () => {
    const comparison = compare(measure(await moduleOf(before, true)), measure(await moduleOf(after, true)))
    expect(comparison).toMatchObject({
      same: false,
      named: { before: true, after: true },
      changed: [{ name: 'big', before: 12, after: 10 }],
      sameSize: [{ name: 'twice', bytes: 9 }],
      removed: [{ name: 'gone', bytes: 8 }],
      added: [{ name: 'added', bytes: 5 }],
      functions: { before: 5, after: 5 },
    })
    const text = comparisonText(comparison, 'old.wasm')
    expect(text).toStartWith(listed('old.wasm', 'gone'))
    expect(text).toEndWith('\nOf other bytes and the same size (1): twice')
  })

  // The build before has no names, as a release build without a source map
  // has none: its functions are those of the same export, the same bytes or
  // the same length, in order, and are called what this build calls them
  test('by exports, bytes and order where one has no names', async () => {
    const comparison = compare(measure(await moduleOf(before, false)), measure(await moduleOf(after, false), ['added', 'leaf', 'twice', 'big', 'run']))
    expect(comparison).toMatchObject({
      named: { before: false, after: true },
      changed: [{ name: 'big', before: 12, after: 10 }],
      sameSize: [{ name: 'twice', bytes: 9 }],
      removed: [{ name: 'function 1', bytes: 8 }],
      added: [{ name: 'added', bytes: 5 }],
    })
    const text = comparisonText(comparison, 'old.wasm')
    expect(text).toStartWith(listed('old.wasm', 'function 1'))
    expect(text).toEndWith('\nold.wasm names no functions: the functions of the two are matched by their exports, their bytes and their order')
  })

  // Two functions that only call the next one are each the bytes the other
  // was, once a function is added before them: the names they are exported
  // by tell them apart
  test('an exported function is the one exported by that name', async () => {
    const calls = (to: string) => `(func (export "${to}") (result i32) i32.const 1 call $${to})`
    const before = [calls('a'), calls('b'), LEAF.replace('leaf', 'a'), LEAF.replace('leaf', 'b').replace('1', '2')]
    const after = [calls('a'), ADDED, calls('b'), LEAF.replace('leaf', 'a'), LEAF.replace('leaf', 'b').replace('1', '2')]
    const comparison = compare(measure(await moduleOf(before, false)), measure(await moduleOf(after, false), ['call_a', 'added', 'call_b', 'a', 'b']))
    expect(comparison).toMatchObject({ changed: [], sameSize: [{ name: 'call_a' }, { name: 'call_b' }], removed: [], added: [{ name: 'added' }] })
  })

  test('the same module', async () => {
    const wasm = await moduleOf(before, false)
    const comparison = compare(measure(wasm), measure(wasm, []))
    expect(comparison).toMatchObject({ same: true, changed: [], sameSize: [], removed: [], added: [] })
    expect(comparisonText(comparison, 'old.wasm')).toBe(`The same bytes as old.wasm: ${wasm.length}`)
  })

  // Only the data differs, in no length: the part says so
  test('a part of other bytes and the same size', async () => {
    const wasm = await moduleOf(before, false)
    const other = wasm.slice()
    other[other.length - 1]++
    const comparison = compare(measure(wasm), measure(other))
    expect(comparison.same).toBe(false)
    expect(comparison.parts.data).toEqual({ before: 11, after: 11, same: false })
    expect(comparisonText(comparison, 'old.wasm')).toContain('\n    11     11       0  data (other bytes)\n')
  })
})

describe('encantis wasm --functions, --compare and --expect', () => {
  const PROGRAM = `export func add(a: u64, b: u64) -> u64 => a + b
export func sum(n: u32) -> u64 {
  let total: u64 = 0
  for i in n {
    total = add(total, i as u64)
  }
  return total
}
`
  // `sum` adds each number twice, and `first` is new
  const CHANGED = `${PROGRAM.replace('add(total, i as u64)', 'add(add(total, i as u64), i as u64)')}export func first(n: u32) -> u32 => n * 3 + 1\n`

  // Runs `encantis wasm program.ents <flags>` in a folder of `files`, and
  // gives also what is in the folder after it
  async function inFolder<T>(files: Record<string, string | Uint8Array>, run: (wasm: (...flags: string[]) => { exitCode: number; stdout: string; stderr: string }, dir: string) => Promise<T> | T): Promise<T> {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-sizes-'))
    try {
      for (const [name, content] of Object.entries(files)) await writeFile(join(dir, name), content)
      return await run((...flags) => {
        const done = Bun.spawnSync([process.execPath, CLI, 'wasm', 'program.ents', ...flags], { cwd: dir })
        return { exitCode: done.exitCode, stdout: done.stdout.toString(), stderr: done.stderr.toString() }
      }, dir)
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  test('--functions lists the functions of the module written, as text and as JSON', async () => {
    await inFolder({ 'program.ents': PROGRAM }, (wasm, dir) => {
      for (const mode of [[], ['--release']]) {
        const json = wasm(...mode, '--functions', '--json', '-o', 'out.wasm')
        expect(json.exitCode).toBe(0)
        const { file, functions, parts } = JSON.parse(json.stdout) as { file: string; functions: { name: string; bytes: number }[]; parts: Record<string, number> }
        expect(file).toBe('out.wasm')
        expect(functions.map((f) => f.name).sort()).toEqual(['add', 'sum'])
        expect(functions.map((f) => f.bytes)).toEqual(functions.map((f) => f.bytes).sort((a, b) => b - a))
        expect(parts.functions).toBe(functions.reduce((sum, f) => sum + f.bytes, 0))
        expect(parts.total).toBe(readFileSync(join(dir, 'out.wasm')).length)
        expect(parts.functions + parts.data + parts.imports + parts.exports + parts.custom + parts.rest).toBe(parts.total)
        const text = wasm(...mode, '--functions', '-o', 'out.wasm').stdout
        expect(text).toMatch(/^bytes {2}function\n( +\d+ {2}(add|sum)\n){2}\n +\d+ {2}functions \(2\)\n +\d+ {2}data\n +0 {2}imports\n +\d+ {2}exports\n +0 {2}custom sections\n +\d+ {2}the rest\n +\d+ {2}total\n$/)
        for (const f of functions) expect(text).toMatch(new RegExp(`\\n *${f.bytes}  ${f.name}\\n`))
      }
    })
  }, 60_000)

  // As --size does: a report without -o only measures. With --size, the two
  // are one after the other, and one JSON object
  test('without -o nothing is written, and --size goes with it', async () => {
    await inFolder({ 'program.ents': PROGRAM }, (wasm, dir) => {
      const text = wasm('--size', '--functions')
      expect(text.stdout).toMatch(/^unoptimized {2}\d+\ngzip {9}\d+\nbrotli {7}\d+\n\nbytes {2}function\n/)
      expect(text.stderr).not.toContain('Wrote')
      expect(Object.keys(JSON.parse(wasm('--functions', '--size', '--json').stdout))).toEqual(['unoptimized', 'optimized', 'gzip', 'brotli', 'functions', 'parts'])
      expect(existsSync(join(dir, 'program.wasm'))).toBe(false)
    })
  }, 60_000)

  // The module with a source map has its functions' names and the map's
  // address after it, which are counted as its custom sections
  test('with --source-map, the module measured is the one written', async () => {
    await inFolder({ 'program.ents': PROGRAM }, (wasm, dir) => {
      const { functions, parts } = JSON.parse(wasm('--release', '--source-map', '-o', 'out.wasm', '--functions', '--json').stdout)
      expect(functions.map((f: { name: string }) => f.name).sort()).toEqual(['add', 'sum'])
      expect(parts.custom).toBeGreaterThan(0)
      expect(parts.total).toBe(readFileSync(join(dir, 'out.wasm')).length)
    })
  }, 60_000)

  test('--compare lists what differs from a build without names, and from one with them', async () => {
    await inFolder({ 'program.ents': PROGRAM }, async (wasm, dir) => {
      expect(wasm('--release', '-o', 'old.wasm').exitCode).toBe(0)
      expect(wasm('--release', '--source-map', '-o', 'named.wasm').exitCode).toBe(0)
      await writeFile(join(dir, 'program.ents'), CHANGED)
      for (const old of ['old.wasm', 'named.wasm']) {
        const run = wasm('--release', '--compare', old, '--json')
        expect(run.exitCode).toBe(0)
        const { compare } = JSON.parse(run.stdout)
        expect(compare).toMatchObject({ file: old, same: false, named: { before: old === 'named.wasm', after: true }, removed: [], added: [{ name: 'first' }], functions: { before: 2, after: 3 } })
        expect(compare.changed.map((f: { name: string }) => f.name)).toEqual(['sum'])
        expect(compare.changed[0].after).toBeGreaterThan(compare.changed[0].before)
        expect(compare.parts.total.before).toBe(readFileSync(join(dir, old)).length)
        const text = wasm('--release', '--compare', old).stdout
        expect(text).toMatch(/^before {2}after {2}change {2}function\n +\d+ +\d+ +\+\d+ {2}sum\n +\d+ +\+\d+ {2}first \(only in this build\)\n\n +\d+ +\d+ +\+\d+ {2}functions \(3, were 2\)\n/)
        expect(text.includes('old.wasm names no functions')).toBe(old === 'old.wasm')
      }
      expect(existsSync(join(dir, 'program.wasm'))).toBe(false)
    })
  }, 60_000)

  test('--expect passes on the same bytes, and fails on others with what differs', async () => {
    await inFolder({ 'program.ents': PROGRAM }, async (wasm, dir) => {
      expect(wasm('--release', '-o', 'old.wasm').exitCode).toBe(0)
      const size = readFileSync(join(dir, 'old.wasm')).length
      const same = wasm('--release', '--expect', 'old.wasm')
      expect(same).toMatchObject({ exitCode: 0, stdout: `The same bytes as old.wasm: ${size}\n` })
      expect(JSON.parse(wasm('--release', '--expect', 'old.wasm', '--json').stdout).compare).toMatchObject({ file: 'old.wasm', same: true, changed: [] })
      // (a build that is not optimized is not the release build)
      expect(wasm('--expect', 'old.wasm').exitCode).toBe(1)

      await writeFile(join(dir, 'program.ents'), CHANGED)
      const other = wasm('--release', '--expect', 'old.wasm')
      expect(other.exitCode).toBe(1)
      expect(other.stdout).toMatch(/^before {2}after {2}change {2}function\n +\d+ +\d+ +\+\d+ {2}sum\n/)
      expect(other.stderr).toEndWith('Error: the module is not the bytes of old.wasm\n')
      // -o may name the file compared with: it is read first
      const over = wasm('--release', '--expect', 'old.wasm', '-o', 'old.wasm')
      expect(over.exitCode).toBe(1)
      expect(over.stdout).toBe(other.stdout)
      expect(wasm('--release', '--expect', 'old.wasm').exitCode).toBe(0)
    })
  }, 60_000)

  test('what cannot be compared is an error', async () => {
    await inFolder({ 'program.ents': PROGRAM, 'notes.txt': 'not wasm' }, (wasm) => {
      const error = (...flags: string[]) => {
        const run = wasm(...flags)
        expect(run.exitCode).toBe(1)
        expect(run.stdout).toBe('')
        return run.stderr
      }
      expect(error('--compare', 'none.wasm')).toBe('Error: --compare: File not found: none.wasm\n')
      expect(error('--expect', 'notes.txt')).toBe('Error: --expect: notes.txt is not a wasm module: it does not start as a wasm module does\n')
      expect(error('--expect')).toBe('Error: --expect requires a value\n')
      expect(error('--compare', 'a.wasm', '--expect', 'b.wasm')).toBe('Error: --expect compares too: give one of --compare and --expect\n')
      expect(error('--compare', 'a.wasm', '--compare', 'b.wasm')).toBe('Error: --compare takes one file\n')
      expect(error('--function')).toBe('Error: there is no flag --function: did you mean --functions?\n')
      expect(error('--functions', '--source-map')).toBe('Error: --functions without -o writes no module for --source-map to map: give -o a file\n')
      for (const flags of [['--functions'], ['--compare', 'a.wasm'], ['--expect', 'a.wasm']]) {
        const run = Bun.spawnSync([process.execPath, CLI, 'compile', 'program.ents', ...flags])
        expect(run.stderr.toString()).toBe(`Error: ${flags[0]} is for wasm\n`)
        expect(run.exitCode).toBe(1)
      }
    })
  })
})
