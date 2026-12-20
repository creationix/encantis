import { describe, test, expect } from 'bun:test'
import { loadModule, isSourceImport, resolveModulePath } from './loader'
import { typecheckProgram } from './checker'
import { programToWat, programToWatWithTests } from './codegen'
import { resolve } from 'path'
import { compileToWasm, instantiate, loadFiles } from './test-utils'
import { createTestHost } from './test-host'
import wabt from 'wabt'
import { mkdir, mkdtemp, rm, symlink, writeFile } from 'node:fs/promises'
import { readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

const fixtures = resolve(import.meta.dir, 'tests/fixtures/modular')

describe('isSourceImport', () => {
  test('relative paths are source imports', () => {
    expect(isSourceImport('./foo')).toBe(true)
    expect(isSourceImport('../bar')).toBe(true)
    expect(isSourceImport('/absolute/path')).toBe(true)
  })

  test('host module names are not source imports', () => {
    expect(isSourceImport('env')).toBe(false)
    expect(isSourceImport('wasi_snapshot_preview1')).toBe(false)
  })
})

describe('resolveModulePath', () => {
  test('appends .ents extension', () => {
    const result = resolveModulePath('./util', '/project/main.ents')
    expect(result).toBe(resolve('/project/util.ents'))
  })

  test('does not double-append .ents', () => {
    const result = resolveModulePath('./util.ents', '/project/main.ents')
    expect(result).toBe(resolve('/project/util.ents'))
  })

  test('resolves relative to importing file directory', () => {
    const result = resolveModulePath('../lib/hash', '/project/src/main.ents')
    expect(result).toBe(resolve('/project/lib/hash.ents'))
  })
})

describe('loadModule', () => {
  test('loads a single file', async () => {
    const result = await loadModule(resolve(fixtures, 'util.ents'))
    expect(result.errors).toEqual([])
    expect(result.modules.size).toBe(1)
    expect(result.entry.module.decls.length).toBeGreaterThan(0)
  })

  test('loads multi-file project', async () => {
    const result = await loadModule(resolve(fixtures, 'main.ents'))
    expect(result.errors).toEqual([])
    expect(result.modules.size).toBe(2)
    expect(result.modules.has(resolve(fixtures, 'main.ents'))).toBe(true)
    expect(result.modules.has(resolve(fixtures, 'util.ents'))).toBe(true)
  })

  // The files of the cycle are named by their names, on every platform
  test('detects import cycles', async () => {
    const result = await loadModule(resolve(fixtures, 'cycle-a.ents'))
    expect(result.errors.length).toBe(1)
    expect(result.errors[0].message).toBe('Import cycle detected: cycle-a.ents → cycle-b.ents → cycle-a.ents')
  })

  test('reports missing modules', async () => {
    const result = await loadModule(resolve(fixtures, 'nonexistent.ents'))
    expect(result.errors.length).toBe(1)
    expect(result.errors[0].message).toContain('not found')
  })

  test('reads files through the reader it is given', async () => {
    // The editor gives the documents it has open, which can differ from
    // what is on disk, and has no disk at all in a browser.
    const files = new Map([
      [resolve('/memory/main.ents'), 'import "./lib" "max" func max(comptime T: ord, a: T, b: T) -> T\nexport func f(a: u32) -> u32 => max(a, 1)\n'],
      [resolve('/memory/lib.ents'), 'export func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }\n'],
    ])
    const read: string[] = []
    const readFile = async (path: string) => {
      read.push(path)
      return files.get(path) ?? null
    }
    const result = await loadModule('/memory/main.ents', { readFile })
    expect(result.errors).toEqual([])
    expect([...result.modules.keys()]).toEqual([resolve('/memory/main.ents'), resolve('/memory/lib.ents')])
    expect(read).toEqual([resolve('/memory/main.ents'), resolve('/memory/lib.ents')])
    const check = typecheckProgram(result.modules, resolve('/memory/main.ents'))
    expect(check.errors).toEqual([])
    const missing = await loadModule('/memory/other.ents', { readFile })
    expect(missing.errors.map((e) => e.message)).toEqual([`Module not found: ${resolve('/memory/other.ents')}`])
  })

  test('caches modules loaded via multiple paths', async () => {
    // main.ents imports util.ents — loading util directly and via main
    // should result in the same cached module
    const result = await loadModule(resolve(fixtures, 'main.ents'))
    expect(result.errors).toEqual([])
    expect(result.modules.size).toBe(2)
  })
})

describe('cross-module type checking', () => {
  test('resolves symbols from imported module', async () => {
    const load = await loadModule(resolve(fixtures, 'main.ents'))
    expect(load.errors).toEqual([])
    const entryPath = resolve(fixtures, 'main.ents')
    const result = typecheckProgram(load.modules, entryPath)
    expect(result.errors).toEqual([])
    const entryResult = result.results.get(entryPath)!
    expect(entryResult.symbols.has('add')).toBe(true)
    expect(entryResult.symbols.has('double')).toBe(true)
  })

  test('reports symbol-not-found in imported module', async () => {
    const load = await loadModule(resolve(fixtures, 'bad-import.ents'))
    expect(load.errors).toEqual([])
    const entryPath = resolve(fixtures, 'bad-import.ents')
    const result = typecheckProgram(load.modules, entryPath)
    expect(result.errors.length).toBeGreaterThan(0)
    expect(result.errors[0].message).toContain('nonexistent')
    expect(result.errors[0].message).toContain('not exported')
  })
})

describe('unified codegen', () => {
  test('unifies data sections from multiple modules', async () => {
    const load = await loadModule(resolve(fixtures, 'data-main.ents'))
    expect(load.errors).toEqual([])
    const entryPath = resolve(fixtures, 'data-main.ents')
    const check = typecheckProgram(load.modules, entryPath)
    expect(check.errors).toEqual([])
    const wat = programToWat(load.modules, check.results, entryPath)
    // Both data segments should appear in one data section
    expect(wat).toContain('hello')
    expect(wat).toContain('goodbye')
    // Only one memory declaration
    const memoryCount = (wat.match(/\(memory /g) || []).length
    expect(memoryCount).toBe(1)
  })

  test('each module reads its own literals, also where two stand at the same offset', async () => {
    // Literals are known by their offset in their module's source, and an
    // instance's by a private offset that is the same in every module for
    // the same place in the generic: lit-util.ents is padded so that both
    // pairs meet.
    const main = await Bun.file(resolve(fixtures, 'lit-main.ents')).text()
    const util = await Bun.file(resolve(fixtures, 'lit-util.ents')).text()
    expect(util.indexOf('"abcd"')).toBe(main.indexOf('"ABCD"'))
    expect(util.indexOf('"util"')).toBe(main.indexOf('"MAIN"'))
    expect(util.indexOf('func upick')).toBe(main.indexOf('func mpick'))
    const instance = await instantiate(resolve(fixtures, 'lit-main.ents'))
    const both = (instance.exports.both as () => number)() >>> 0
    // 'A', 'a', 'M', 'u'
    expect(both.toString(16)).toBe('41614d75')
  })

  test('errors on multiple memory declarations', async () => {
    const load = await loadModule(resolve(fixtures, 'mem-conflict.ents'))
    expect(load.errors).toEqual([])
    const entryPath = resolve(fixtures, 'mem-conflict.ents')
    const check = typecheckProgram(load.modules, entryPath)
    // The checker refuses the second, in the module checked later (#40)...
    expect(check.errors.map((e) => e.message)).toEqual([
      'memory is already declared: a program has one memory declaration at most (first declared at mem-util.ents:1:1)',
    ])
    expect(check.results.get(entryPath)?.errors).toHaveLength(1)
    // ...and the compiler, given the program all the same, still will not
    // choose one.
    expect(() => programToWat(load.modules, check.results, entryPath)).toThrow(/Multiple memory declarations/)
  })

  test('compiles multi-file project to single WAT', async () => {
    const load = await loadModule(resolve(fixtures, 'main.ents'))
    expect(load.errors).toEqual([])
    const entryPath = resolve(fixtures, 'main.ents')
    const check = typecheckProgram(load.modules, entryPath)
    expect(check.errors).toEqual([])
    const wat = programToWat(load.modules, check.results, entryPath)
    // util's add should be mangled
    expect(wat).toContain('$util$add')
    // main's double should not be mangled (entry module)
    expect(wat).toContain('$double')
    // call to add should use mangled name
    expect(wat).toContain('(call $util$add')
    // only entry module exports reach wasm wall
    expect(wat).toContain('(export "double"')
    // util's export should NOT be a wasm-level export
    expect(wat).not.toContain('(export "add"')
    // no wasm-level source imports
    expect(wat).not.toContain('(import "./util"')
  })
})

// Generics across modules. tests/fixtures/generics has the plan's a09: a
// library of containers (containers.ents, on the bump stack of stack.ents)
// used by main.ents for a type it declares, with the hash and eq it writes;
// and other.ents, a second module that does the same next to main.
describe('generics across modules', () => {
  const generics = resolve(import.meta.dir, 'tests/fixtures/generics')
  const at = (name: string) => resolve(generics, name)

  async function program(entry: string, includeTests = false) {
    const load = await loadModule(entry, { includeTests })
    expect(load.errors).toEqual([])
    const check = typecheckProgram(load.modules, entry, { includeTests })
    return { load, check }
  }

  async function watOf(entry: string): Promise<string> {
    const { load, check } = await program(entry)
    expect(check.errors).toEqual([])
    return programToWat(load.modules, check.results, entry)
  }

  // The names of the functions of a module, in order
  const funcs = (wat: string) => [...wat.matchAll(/^ {2}\(func \$(\S+)/gm)].map((m) => m[1])
  // The functions a function calls, each once
  const callsIn = (wat: string, name: string) => {
    const start = wat.indexOf(`(func $${name} `)
    const end = wat.indexOf('\n  (func ', start + 1)
    return [...new Set([...wat.slice(start, end < 0 ? undefined : end).matchAll(/\(call \$(\S+?)[\s)]/g)].map((m) => m[1]))]
  }

  // The names of the tests of a program that fail
  async function failingTests(entry: string): Promise<string[]> {
    const { load, check } = await program(entry, true)
    expect(check.errors).toEqual([])
    const { wat, testExports } = programToWatWithTests(load.modules, check.results, entry)
    const w = await wabt()
    const parsed = w.parseWat('test.wat', wat, { simd: true, multi_value: true, bulk_memory: true })
    parsed.validate()
    const mod = await WebAssembly.compile(parsed.toBinary({}).buffer)
    parsed.destroy()
    expect(testExports.length).toBeGreaterThan(0)
    const failed: string[] = []
    for (const name of testExports) {
      let failedAt = -1
      const host = createTestHost(mod, (offset) => {
        failedAt = offset
      })
      const instance = await WebAssembly.instantiate(mod, host.imports)
      host.attach(instance)
      ;(instance.exports[name] as () => void)()
      if (failedAt >= 0) failed.push(name)
    }
    return failed
  }

  const cell = '<<x:i32|y:i32>>'
  // The instances for a Set(Cell, hash, eq) of main's Cell, hash and eq: each
  // operation on it has the set's pair in its key, also where it calls only
  // one of them (slot) or neither (table, hashset).
  const ofMain = '<<x:i32|y:i32>|hash@main|eq@main>'
  const [tableMain, hashsetMain, slotMain, addMain] = ['table', 'hashset', 'slot', 'add'].map((f) => `containers$${f}${ofMain}`)

  test("a09: the library's generics, instantiated for the importer's type, pass its test", async () => {
    expect(await failingTests(at('main.ents'))).toEqual([])
  })

  test("a09: one instance per generic and type, calling the importer's hash and eq directly", async () => {
    const wat = await watOf(at('main.ents'))
    expect(funcs(wat)).toEqual([
      'hash',
      'eq',
      'visited',
      'total',
      'stack$mark',
      'stack$reset',
      'stack$alloc',
      'stack$extend',
      `containers$vec${cell}`,
      'containers$vec<u32>',
      `containers$push${cell}`,
      'containers$push<u32>',
      'containers$items<u32>',
      'containers$zeroed',
      tableMain,
      hashsetMain,
      slotMain,
      addMain,
    ])
    expect(callsIn(wat, addMain)).toEqual(['hash', slotMain, tableMain])
    expect(callsIn(wat, slotMain)).toEqual(['eq'])
    expect(wat).not.toMatch(/call_indirect|\(table|\(elem|ref\.func|funcref/)
  })

  // Z9: the program of three modules is the module written out by hand in
  // one file (byhand.ents): the same functions with the same bodies, once
  // each name of a function or global is read as its counterpart and scratch
  // locals, which are named after where they are in the source, are read
  // alike; and, since names do not reach the .wasm file, the same bytes.
  test('a09 is its single-file hand specialisation: function for function, and byte for byte', async () => {
    const renamed: Record<string, string> = {
      'stack$mark': 'mark',
      'stack$reset': 'reset',
      'stack$alloc': 'alloc',
      'stack$extend': 'extend',
      'stack$top': 'top',
      [`containers$vec${cell}`]: 'vec_cell',
      'containers$vec<u32>': 'vec_u32',
      [`containers$push${cell}`]: 'push_cell',
      'containers$push<u32>': 'push_u32',
      'containers$items<u32>': 'items_u32',
      'containers$zeroed': 'zeroed',
      [tableMain]: 'table_cell',
      [hashsetMain]: 'hashset_cell',
      [slotMain]: 'slot_cell',
      [addMain]: 'add_cell',
    }
    const read = (wat: string, names: Record<string, string>) => {
      let text = wat
      for (const [from, to] of Object.entries(names)) {
        for (const end of [' ', ')', '\n']) text = text.split(`$${from}${end}`).join(`$${to}${end}`)
      }
      text = text.replace(/\$(__[a-z_]+?)_\d+/g, (_m, name) => `$${name}_#`)
      const bodies = [...text.matchAll(/^ {2}\(func \$(\S+)[\s\S]*?^ {2}\)$/gm)].map((m) => m[0])
      const rest = text.replace(/^ {2}\(func \$(\S+)[\s\S]*?^ {2}\)$/gm, '').split('\n').filter((l) => l.trim())
      return { bodies, rest }
    }
    const generic = read(await watOf(at('main.ents')), renamed)
    const byHand = read(await watOf(at('byhand.ents')), {})
    expect(generic.bodies).toHaveLength(18)
    expect(generic.bodies).toEqual(byHand.bodies)
    expect(generic.rest).toEqual(byHand.rest)
    expect(Buffer.from(await compileToWasm(at('main.ents'))).equals(Buffer.from(await compileToWasm(at('byhand.ents'))))).toBe(true)
  })

  test('a09: the library compiled alone emits no generic and exports nothing', async () => {
    const wat = await watOf(at('containers.ents'))
    // zeroed is an ordinary function, and is emitted as every function is.
    expect(funcs(wat)).toEqual(['zeroed', 'stack$mark', 'stack$reset', 'stack$alloc', 'stack$extend'])
    expect(wat).not.toContain('(export')
  })

  test("two modules that push to a Vec(u32) share one instance, and each module's set calls its own hash", async () => {
    expect(await failingTests(at('other.ents'))).toEqual([])
    const wat = await watOf(at('other.ents'))
    const names = funcs(wat)
    for (const shared of ['vec<u32>', 'push<u32>', 'items<u32>']) {
      expect(names.filter((n) => n === `containers$${shared}`)).toHaveLength(1)
    }
    // Each module's hash and eq make a set type, and instances, of their own.
    expect(callsIn(wat, addMain)).toEqual(['main$hash', slotMain, tableMain])
    expect(callsIn(wat, slotMain)).toEqual(['main$eq'])
    const ofOther = '<<x:i32|y:i32>|hash@other|eq@other>'
    const [tableOther, slotOther, addOther] = ['table', 'slot', 'add'].map((f) => `containers$${f}${ofOther}`)
    expect(names).toContain(`containers$hashset${ofOther}`)
    expect(callsIn(wat, addOther)).toEqual(['hash', slotOther, tableOther])
    expect(callsIn(wat, slotOther)).toEqual(['eq'])
  })

  // Sources written to a directory of their own, for the cases a fixture
  // would only repeat
  async function inDir<T>(files: Record<string, string>, run: (dir: string) => Promise<T>): Promise<T> {
    const dir = await mkdtemp(join(tmpdir(), 'encantis-modules-'))
    try {
      for (const [name, source] of Object.entries(files)) {
        await mkdir(dirname(join(dir, name)), { recursive: true })
        await writeFile(join(dir, name), source)
      }
      return await run(dir)
    } finally {
      await rm(dir, { recursive: true })
    }
  }

  const SORT = `export func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  let p = xs.ptr
  for i in xs.len {
    let x = p[i]
    let j = i
    while j > 0 && before(x, p[j - 1]) {
      p[j] = p[j - 1]
      j -= 1
    }
    p[j] = x
  }
}
`
  const IMPORT_SORT = 'import "./sorting" "sort" func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool)\n'

  test("a comparator of a third module is called by its module's name, and one function makes one instance", async () => {
    const files = {
      'sorting.ents': SORT,
      'order.ents': 'export func descending(a: i32, b: i32) -> bool => a > b\n',
      'other.ents': `${IMPORT_SORT}import "./order" "descending" func descending(a: i32, b: i32) -> bool
export func down2(xs: []mut i32) { sort(xs, descending) }
`,
      'main.ents': `${IMPORT_SORT}import "./order" "descending" func descending(a: i32, b: i32) -> bool
import "./other" "down2" func down2(xs: []mut i32)
func ascending(a: i32, b: i32) -> bool => a < b
export func down(xs: []mut i32) { sort(xs, descending) }
export func up(xs: []mut i32) { xs.sort(ascending) }
`,
    }
    const wat = await inDir(files, (dir) => watOf(join(dir, 'main.ents')))
    expect(funcs(wat).filter((n) => n.startsWith('sorting$'))).toEqual(['sorting$sort<i32|ascending@main>', 'sorting$sort<i32|descending@order>'])
    expect(callsIn(wat, 'sorting$sort<i32|descending@order>')).toEqual(['order$descending'])
    expect(callsIn(wat, 'sorting$sort<i32|ascending@main>')).toEqual(['ascending'])
    expect(callsIn(wat, 'down')).toEqual(['sorting$sort<i32|descending@order>'])
    expect(callsIn(wat, 'other$down2')).toEqual(['sorting$sort<i32|descending@order>'])
  })

  // A function given for a comptime parameter is the function, under
  // whichever name a module imports it.
  test('one function given under two names makes one instance', async () => {
    const files = {
      'util.ents': 'export func inc(x: i32) -> i32 => x + 1\n',
      'lib.ents': 'import "./util" "inc" func uinc(x: i32) -> i32\nexport func apply(comptime T: type, x: T, comptime f: (T) -> T) -> T => f(x)\nexport func lib_inc(x: i32) -> i32 => apply(x, uinc)\n',
      'main.ents': 'import "./lib" (\n  "apply" func apply(comptime T: type, x: T, comptime f: (T) -> T) -> T\n  "lib_inc" func lib_inc(x: i32) -> i32\n)\nimport "./util" "inc" func inc(x: i32) -> i32\nexport func f(x: i32) -> i32 => apply(x, inc) + lib_inc(x)\n',
    }
    await inDir(files, async (dir) => {
      const wat = await watOf(join(dir, 'main.ents'))
      expect(funcs(wat).filter((n) => n.startsWith('lib$apply'))).toEqual(['lib$apply<i32|inc@util>'])
      expect(callsIn(wat, 'lib$apply<i32|inc@util>')).toEqual(['util$inc'])
    })
  })

  // However deep in the library the error is, the module that asked has one
  // error at its call, naming the error and where it is; and the calls in
  // between, in whichever modules, have none.
  test('an error deep in a chain is told once at the call of ordinary code that started it', async () => {
    const chain = {
      'b.ents': 'export func g(comptime n: u32, xs: *[n]u32) -> u32 => xs[2]\n',
      'a.ents': 'import "./b" "g" func g(comptime n: u32, xs: *[n]u32) -> u32\nexport func f(comptime n: u32, xs: *[n]u32) -> u32 => g(xs)\n',
      'main.ents': 'import "./a" "f" func f(comptime n: u32, xs: *[n]u32) -> u32\ndata two = [1:u32, 2]\nexport func h() -> u32 => f(two)\n',
    }
    await inDir(chain, async (dir) => {
      const { check } = await program(join(dir, 'main.ents'))
      const errors = (name: string) => check.results.get(join(dir, name))?.errors.map((e) => e.message)
      expect(errors('b.ents')).toEqual(['index 2 out of bounds for *[2]u32, in g(n = 2)'])
      expect(errors('a.ents')).toEqual([])
      expect(errors('main.ents')).toEqual(['f(n = 2) cannot be instantiated: index 2 out of bounds for *[2]u32, in g(n = 2) (b.ents:1:58)'])
    })
  })

  // A generic refused where it is declared is an error of each call of it in
  // another module (#738)
  test('a generic that another module refuses is an error where it is called', async () => {
    const errors = async (files: Record<string, string>): Promise<string[]> => {
      const { load, path } = await loadFiles(files, { includeTests: true }, 'main.ents')
      const check = typecheckProgram(load.modules, path, { includeTests: true })
      return [...check.results].flatMap(([file, r]) => r.errors.map((e) => `${file.replace(/^.*[\\/]/, '')}:${load.modules.get(file)?.source?.slice(0, e.offset).split('\n').length}: ${e.message}`))
    }
    const lib = 'export func last(comptime n: u32, p: *[n]u8) -> bool => p[0]\n'
    const last = 'import "./lib" "last" func last(comptime n: u32, p: *[n]u8) -> bool\n'
    const why = 'cannot assign u8 to bool'
    const refused = `last is refused where it is declared (lib.ents:1:57): ${why}`
    // At each call, one after another too, and in a test
    expect(await errors({
      'lib.ents': lib,
      'main.ents': `${last}export func g(p: *[4]u8) -> bool => last(4, p)
export func h(p: *[4]u8) -> bool => last(p) || p.last()
test "t" { assert last(cells) }
data cells = [1:u8, 2, 3, 4]
`,
    })).toEqual([`lib.ents:1: ${why}`, ...[2, 3, 3, 4].map((line) => `main.ents:${line}: ${refused}`)])
    // where nothing calls it there is none
    expect(await errors({ 'lib.ents': lib, 'main.ents': `${last}export func g() -> u32 => 1` })).toEqual([`lib.ents:1: ${why}`])
    // What the call's arguments make wrong as well is told too (#428)
    expect(await errors({
      'lib.ents': 'export func last(comptime n: u32, p: *[n]u8) -> bool {\n  let a = p[3]\n  return p[0]\n}\n',
      'main.ents': `${last}export func g(p: *[2]u8) -> bool => last(p)`,
    })).toEqual([`lib.ents:3: ${why}`, 'lib.ents:2: index 3 out of bounds for *[2]u8, in last(n = 2)', `main.ents:2: last is refused where it is declared (lib.ents:3:10): ${why}`, 'main.ents:2: last(n = 2) cannot be instantiated: index 3 out of bounds for *[2]u8 (lib.ents:2:13)'])
    // A call in a generic refuses that one, whether anything calls it or not
    const mid = `${last}export func outer(comptime n: u32, p: *[n]u8) -> bool => !last(p)\n`
    expect(await errors({ 'lib.ents': lib, 'main.ents': mid })).toEqual([`lib.ents:1: ${why}`, `main.ents:2: ${refused}`])
    expect(await errors({
      'lib.ents': lib,
      'mid.ents': mid,
      'main.ents': 'import "./mid" "outer" func outer(comptime n: u32, p: *[n]u8) -> bool\nexport func g(p: *[4]u8) -> bool => outer(p)',
    })).toEqual([`lib.ents:1: ${why}`, `mid.ents:2: ${refused}`, `main.ents:2: outer is refused where it is declared (mid.ents:2:59): ${refused}`])
  })

  // Messages name a function given for a comptime parameter as its module
  // does, with the file, not by the name the generic's module calls it.
  test("an instance for another module's function names it with its file", async () => {
    const files = {
      'lib.ents': 'export func apply(comptime n: u32, xs: *[n]i32, comptime f: (i32) -> i32) -> i32 => f(xs[2])\n',
      'main.ents': 'import "./lib" ("apply" func apply(comptime n: u32, xs: *[n]i32, comptime f: (i32) -> i32) -> i32)\nfunc twice(x: i32) -> i32 => x * 2\ndata two = [1:i32, 2]\nexport func g() -> i32 => apply(two, twice)\n',
    }
    await inDir(files, async (dir) => {
      const { check } = await program(join(dir, 'main.ents'))
      expect(check.errors.map((e) => e.message)).toEqual([
        'index 2 out of bounds for *[2]i32, in apply(n = 2, f = twice (main.ents))',
        'apply(n = 2, f = twice (main.ents)) cannot be instantiated: index 2 out of bounds for *[2]i32 (lib.ents:1:90)',
      ])
    })
  })

  // Two modules with one file name are two modules in the output too: their
  // functions and instances have a prefix each.
  test('two modules with one file name have their own functions and instances', async () => {
    const files = {
      'x/lib.ents': 'export func big(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }\nexport func tag() -> u32 => 1\n',
      'y/lib.ents': 'export func big(comptime T: ord, a: T, b: T) -> T => if a < b { a } else { b }\nexport func tag() -> u32 => 2\n',
      'main.ents': 'import "./x/lib" ("big" func xbig(comptime T: ord, a: T, b: T) -> T  "tag" func xtag() -> u32)\nimport "./y/lib" ("big" func ybig(comptime T: ord, a: T, b: T) -> T  "tag" func ytag() -> u32)\nexport func run() -> u32 => xbig(3:u32, 5) * 1000 + ybig(3:u32, 5) * 100 + xtag() * 10 + ytag()\n',
    }
    await inDir(files, async (dir) => {
      const wat = await watOf(join(dir, 'main.ents'))
      expect(funcs(wat)).toEqual(['run', 'lib$big<u32>', 'lib$tag', 'lib~2$big<u32>', 'lib~2$tag'])
      const instance = await instantiate(join(dir, 'main.ents'))
      expect((instance.exports.run as () => number)()).toBe(5312)
    })
  })

  // Each mistake in importing a generic is one error, and the uses of what
  // was not imported say nothing more.
  test('a wrong generic import is one error', async () => {
    const LIB = 'export func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)\nexport func len(comptime T: type, v: *Vec(T)) -> u32 => v.len\nexport func plain(x: u32) -> u32 => x\n'
    const cases: [string, string][] = [
      ['import "./lib" "Vec" func Vec(comptime T: type) -> type\nfunc Vec(comptime T: type) -> type => (ptr: [*]T)\nexport func f(v: *Vec(u32)) -> u32 => v.ptr[0]\n', "'Vec' is already declared (first declared at 1:27)"],
      ['import "./lib" "plain" func Plain(comptime T: type) -> type\nexport func f(v: *Plain(u32)) -> u32 => 0\n', "'plain' in './lib' is not a generic type"],
      ['import "./lib" "Nope" func Nope(comptime T: type) -> type\nexport func f(v: *Nope(u32)) -> u32 => 0\n', "'Nope' is not exported from './lib'"],
      ['import "./lib" "len" func len(comptime T: type, v: *Vec(T)) -> u32\nfunc len(x: u32) -> u32 => x\n', "'len' is already declared: a generic function's name is unique in its module"],
      ['import "./lib" "nope" func nope(comptime T: type, x: T) -> T\nexport func f(x: u32) -> u32 => nope(x)\n', "'nope' is not exported from './lib'"],
    ]
    for (const [main, message] of cases) {
      const errors = await inDir({ 'lib.ents': LIB, 'main.ents': main }, async (dir) => (await program(join(dir, 'main.ents'))).check.errors)
      expect(errors.map((e) => e.message)).toEqual([message])
    }
  })

  // A source import writes the export's types, and a mismatch is said at the
  // import, with both (#216). Names are not compared.
  test("an import's written types are checked against the export", async () => {
    const LIB = 'export func width() -> u32 => 7\nexport func pair(d: f64, e: f64) -> u32 => 1\nexport global count: u32 = 0\n'
    const cases: [string, string[]][] = [
      ['import "./lib" "width" func width() -> u64\nexport func f() -> u32 => width()\n', ["import 'width' of './lib' writes func() -> u64, but the module exports func() -> u32", "cannot assign u64 to u32"]],
      ['import "./lib" "pair" func pair(d: f64) -> u32\nexport func f() -> u32 => pair(1.0, 2.0)\n', ["import 'pair' of './lib' writes func(d: f64) -> u32, but the module exports func(d: f64, e: f64) -> u32", "'pair' expected 1 argument, got 2"]],
      ['import "./lib" "count" global count: u8\nexport func f() -> u32 => count\n', ["import 'count' of './lib' writes u8, but the module exports u32"]],
      ['import "./lib" ("pair" func pair(a: f64, b: f64) -> u32  "width" func w() -> u32  "count" global n: u32)\nexport func f() -> u32 => pair(1.0, 2.0) + w() + n\n', []],
      // The same global imported again is checked again
      ['import "./lib" ("count" global count: u32  "count" global count: u8)\nexport func f() -> u32 => count\n', ["import 'count' of './lib' writes u8, but the module exports u32"]],
      // A type that does not resolve is its own error, as in the file alone
      ['import "./lib" "width" func width() -> Missing\nexport func f() -> u32 => width()\n', ["unknown type 'Missing'"]],
    ]
    for (const [main, messages] of cases) {
      const errors = await inDir({ 'lib.ents': LIB, 'main.ents': main }, async (dir) => (await program(join(dir, 'main.ents'))).check.errors)
      expect(errors.map((e) => e.message)).toEqual(messages)
    }
    // A test's imports are checked as the module's are, also one that
    // imports again what the module does
    const tests: [string, string[]][] = [
      ['export func f() -> u32 => 1\ntest "t" {\n  import "./lib" ("width" func width() -> u64  "count" global count: u8)\n  assert width() == 7 && count == 0\n}\n', ["import 'width' of './lib' writes func() -> u64, but the module exports func() -> u32", "import 'count' of './lib' writes u8, but the module exports u32"]],
      ['import "./lib" "width" func width() -> u32\nexport func f() -> u32 => width()\ntest "t" {\n  import "./lib" "width" func width() -> u8\n  assert width() == 7\n}\n', ["import 'width' of './lib' writes func() -> u8, but the module exports func() -> u32"]],
      ['export func f() -> u32 => 1\ntest "t" {\n  import "./lib" ("width" func width() -> u32  "count" global count: u32)\n  assert width() == 7 && count == 0\n}\n', []],
    ]
    for (const [main, messages] of tests) {
      const errors = await inDir({ 'lib.ents': LIB, 'main.ents': main }, async (dir) => (await program(join(dir, 'main.ents'), true)).check.errors)
      expect(errors.map((e) => e.message)).toEqual(messages)
    }
  })

  // The literals of an instance are its module's: they are laid out with
  // that module's, where an instance asked for there would have them, and
  // read through that module's map, also where an offset of the module that
  // asked meets one of the instance's.
  test("an instance another module asks for reads its own module's literals", async () => {
    const files = {
      'names.ents': 'export func name(comptime T: type, x: T) -> []u8 => "lib"\n',
      'main.ents': `import "./names" "name" func name(comptime T: type, x: T) -> []u8
export func f() -> u32 {
  let mine = "MAIN"
  let theirs = name(1:u8)
  return ((mine[0] ?? 0) as u32) << 8 | ((theirs[0] ?? 0) as u32)
}
`,
    }
    await inDir(files, async (dir) => {
      const instance = await instantiate(join(dir, 'main.ents'))
      expect((instance.exports.f as () => number)()).toBe(('M'.charCodeAt(0) << 8) | 'l'.charCodeAt(0))
    })
  })

  // The containers of lib/, used from another module. They are copied next
  // to it and imported as source names a file: the path of lib/ is not one
  // on Windows, where it has a drive and backslashes (escapes in a string),
  // and the temporary directory can be on another drive.
  const lib = resolve(import.meta.dir, '../../lib')
  const LIB = Object.fromEntries(['stack', 'vec', 'set', 'sort'].map((name) => [`lib/${name}.ents`, readFileSync(join(lib, `${name}.ents`), 'utf8')]))
  const VEC = `import "./lib/vec" (
  "Vec" func Vec(comptime T: type) -> type
  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)
  "push" func push(comptime T: type, v: *mut Vec(T), x: T)
  "items" func items(comptime T: type, v: *Vec(T)) -> []T
)
`

  // lib/sort's sort calls the builtin min, which a function of the module
  // that asks, named like it, changes nothing about: two modules that sort
  // one type with one comparator share the instance.
  test("two modules that sort one type with one comparator share the instance", async () => {
    const SORT = `import "./lib/sort" "sort" func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool)\nimport "./order" "descending" func descending(a: u32, b: u32) -> bool\n`
    const files = {
      ...LIB,
      'order.ents': 'export func descending(a: u32, b: u32) -> bool => a > b\n',
      'other.ents': `${SORT}export func down2(xs: []mut u32) { xs.sort(descending) }\n`,
      // A function of the module named like the builtin changes nothing.
      'main.ents': `${SORT}import "./other" "down2" func down2(xs: []mut u32)\nfunc min(a: u32, b: u32) -> u32 => a\nexport func down(xs: []mut u32) { xs.sort(descending) }\nexport func least(a: u32) -> u32 => min(a, 1)\n`,
    }
    const wat = await inDir(files, (dir) => watOf(join(dir, 'main.ents')))
    expect(funcs(wat).filter((n) => n.startsWith('sort$sort<'))).toEqual(['sort$sort<u32|descending@order>'])
    expect(callsIn(wat, 'down')).toEqual(['sort$sort<u32|descending@order>'])
    expect(callsIn(wat, 'other$down2')).toEqual(['sort$sort<u32|descending@order>'])
    expect(callsIn(wat, 'sort$sort<u32|descending@order>')).not.toContain('min')
  })

  // To find K, *Set(K) is laid over the argument's type: Set is written out
  // in the module that applies it, Pair in lib, which names it, and Inner in
  // c, the only module that has it.
  test("a generic type's body is written out where its names are, three modules deep", async () => {
    const files = {
      'c.ents': 'func Inner(comptime T: type) -> type => (x: T)\nexport func Pair(comptime T: type) -> type => (a: Inner(T), b: u32)\n',
      'lib.ents': 'import "./c" "Pair" func Pair(comptime T: type) -> type\nexport func Set(comptime K: type) -> type => (p: Pair(K), n: u32)\nexport func size(comptime K: int, s: *Set(K)) -> u32 => s.n + s.p.b + (s.p.a.x to u32)\n',
      'main.ents': `import "./lib" (
  "Set" func Set(comptime K: type) -> type
  "size" func size(comptime K: int, s: *Set(K)) -> u32
)
data store = mut [0:u32, 3, 4, 5]
test "laid over a struct of the same shape, and over the type itself" {
  let s = store as *(p: (a: (x: u16), b: u32), n: u32)
  assert size(s) == 0x40000 + 0x30000
  let t = store as *Set(u8)
  assert t.size() == 0x4000000 + 0x3000000
}
`,
    }
    expect(await inDir(files, (dir) => failingTests(join(dir, 'main.ents')))).toEqual([])
  })

  // An allocation that does not fit traps, and leaves the stack as it was:
  // also one whose size would wrap the top past 2^32, which was checked
  // after it was added (#39) and handed out the stack itself. A reset to an
  // address outside the stack traps too, so the top is never past the end,
  // which the check of the room left counts on.
  test('lib/stack traps on what does not fit, a size near 2^32 too', async () => {
    const { instance } = await WebAssembly.instantiate(await compileToWasm(join(lib, 'stack.ents')), {})
    const { mark, reset, alloc, extend, zeroed } = instance.exports as Record<string, (n?: number) => number>
    const capacity = 262144
    const base = mark()
    expect(alloc(16)).toBe(base)
    for (const call of [() => alloc(0xfffffff0), () => extend(0xfffffff8), () => zeroed(0xffffffff), () => alloc(capacity - 15), () => extend(capacity - 15)]) {
      expect(call).toThrow(/unreachable/)
      expect(mark()).toBe(base + 16)
    }
    // What is left fits exactly, and then nothing more does.
    expect(extend(capacity - 17)).toBe(base + 16)
    expect(extend(1)).toBe(base + capacity - 1)
    expect(() => extend(1)).toThrow(/unreachable/)
    expect(() => alloc(1)).toThrow(/unreachable/)
    expect(extend(0)).toBe(base + capacity)
    expect(alloc(0)).toBe(base + capacity)
    for (const m of [base - 1, base + capacity + 1, 0]) {
      expect(() => reset(m)).toThrow(/unreachable/)
      expect(mark()).toBe(base + capacity)
    }
    reset(base + capacity)
    reset(base)
    expect(alloc(capacity)).toBe(base)
  })

  // A size whose bytes wrap a u32 traps before it is allocated.
  test('lib/fixedalloc traps on a capacity whose bytes do not fit a u32', async () => {
    const fixture = resolve(import.meta.dir, 'tests/fixtures/generics/fixedalloc-big.ents')
    const { instance } = await WebAssembly.instantiate(await compileToWasm(fixture), {})
    const { big_ring, big_vec, small } = instance.exports as Record<string, () => number>
    expect(big_ring).toThrow(/unreachable/)
    expect(big_vec).toThrow(/unreachable/)
    expect(small()).toBe(0)
  })

  // The stack the generics fixtures use checks as lib/stack does.
  test("the generics fixtures' stack traps on a size near 2^32 too", async () => {
    const fixture = resolve(import.meta.dir, 'tests/fixtures/generics/stack.ents')
    const { instance } = await WebAssembly.instantiate(await compileToWasm(fixture), {})
    const { mark, reset, alloc, extend } = instance.exports as Record<string, (n?: number) => number>
    const base = mark()
    expect(alloc(16)).toBe(base)
    for (const call of [() => alloc(0xfffffff0), () => extend(0xfffffff8), () => reset(0)]) {
      expect(call).toThrow(/unreachable/)
      expect(mark()).toBe(base + 16)
    }
    expect(extend(65536 - 16)).toBe(base + 16)
    expect(() => extend(1)).toThrow(/unreachable/)
    reset(base)
  })

  test('a library file compiled alone emits no generic, and exports none', async () => {
    for (const name of ['stack', 'vec', 'set', 'map', 'sort']) {
      const wat = await watOf(join(lib, `${name}.ents`))
      expect(funcs(wat).filter((n) => n.includes('<'))).toEqual([])
      const exported = [...wat.matchAll(/\(export "([^"]+)"/g)].map((m) => m[1])
      for (const generic of ['Vec', 'vec', 'push', 'pop', 'items', 'Set', 'hashset', 'add', 'has', 'Map', 'map', 'insert', 'lookup', 'sort']) {
        expect(exported).not.toContain(generic)
      }
    }
  })

  // A fixed array for T is a table of rows (reference 2.5, owner decision
  // Q1): an element of the Vec's [*]mut [3]i32 is a pointer to its row, and
  // push, which stores a T there and computes the storage in sizeof(T), is
  // refused for it, never compiled to something that is wrong. A struct of
  // one field lies in place.
  test('Vec([3]i32) holds rows in place, as Vec((cells: [3]i32)) does', async () => {
    const files = {
      ...LIB,
      'rows.ents': `${VEC}export func f(n: i32) -> i32 {
  let rows = vec([3]i32, 1)
  for i in 3 {
    rows.push([n, i as i32, 7])
  }
  let words = rows.ptr as [*]i32
  return words[8] + words[3] * 10
}
`,
      'packed.ents': `${VEC}type Row = (cells: [3]i32)
export func f(n: i32) -> i32 {
  let rows = vec(Row, 1)
  for i in 3 {
    rows.push(Row([n, i as i32, 7]))
  }
  let words = rows.ptr as [*]i32
  return words[8] + words[3] * 10
}
`,
    }
    await inDir(files, async (dir) => {
      // Rows of 12 bytes one after another: word 8 is the last row's 7, word 3 the second row's n.
      for (const file of ['rows.ents', 'packed.ents']) {
        const instance = await instantiate(join(dir, file))
        expect((instance.exports.f as (n: number) => number)(5)).toBe(57)
      }
    })
  })

})

// A file read through a link is the module of the path the program read it by
// first; each program keeps its own, so loading another program that reads
// the file by the link alone leaves the first one's as it was (#279)
test('the aliases of a file reached through a link are each program\'s own', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-alias-'))
  try {
    await writeFile(join(dir, 'lib.ents'), 'export global g: u32 = 7\n')
    await symlink('lib.ents', join(dir, 'link.ents'))
    await writeFile(join(dir, 'a.ents'), 'import "./lib" "g" global g: u32\nimport "./link" "g" global g2: u32\nexport func f() -> u32 => g + g2\n')
    await writeFile(join(dir, 'b.ents'), 'import "./link" "g" global g: u32\nexport func f() -> u32 => g\n')
    const a = await loadModule(join(dir, 'a.ents'))
    expect([...a.modules.keys()].map((p) => p.slice(dir.length + 1)).sort()).toEqual(['a.ents', 'lib.ents'])
    const b = await loadModule(join(dir, 'b.ents'))
    expect([...b.modules.keys()].map((p) => p.slice(dir.length + 1)).sort()).toEqual(['b.ents', 'link.ents'])
    for (const load of [a, b]) {
      const check = typecheckProgram(load.modules, load.entry.path)
      expect(check.errors).toEqual([])
      const wat = programToWat(load.modules, check.results, load.entry.path)
      expect(wat.match(/\(global \$/g)).toHaveLength(1)
    }
  } finally {
    await rm(dir, { recursive: true })
  }
})

// A test's import of a file through a link, before the program's own import
// of it: the file is the program's all the same, and its data lies where it
// lies in the build without tests
test("a module a test imports through a link first is laid out as the program's", async () => {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-alias-'))
  try {
    await writeFile(join(dir, 'lib.ents'), 'data word = "library"\nexport func first() -> u8 => word[0] ?? 0\n')
    await symlink('lib.ents', join(dir, 'link.ents'))
    await writeFile(join(dir, 'main.ents'), 'test "t" {\n  import "./link" "first" func first2() -> u8\n  assert first2() == \'l\'\n}\nimport "./lib" "first" func first() -> u8\ndata mine = "main"\nexport func f() -> u8 => first() + (mine[0] ?? 0)\n')
    const load = await loadModule(join(dir, 'main.ents'), { includeTests: true })
    expect(load.errors).toEqual([])
    const check = typecheckProgram(load.modules, load.entry.path, { includeTests: true })
    expect(check.errors).toEqual([])
    const dataOf = (wat: string) => wat.split('\n').filter((line) => line.includes('(data ')).join('\n')
    const plain = dataOf(programToWat(load.modules, check.results, load.entry.path))
    const tested = dataOf(programToWatWithTests(load.modules, check.results, load.entry.path).wat)
    expect(plain).toContain('library')
    expect(tested).toBe(plain)
  } finally {
    await rm(dir, { recursive: true })
  }
})
