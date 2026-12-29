// A def exported by one source module and imported by another (reference 7.1,
// 7.2): the constant it is where it is declared, and nothing in the wasm

import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import { typecheck, typecheckProgram } from './checker'
import { moduleToWat, programToWat } from './codegen'
import { parse } from './parser'
import { loadFiles, runTestsOfFiles, wasmOfWat } from './test-utils'

const BLOCKS = `func is_stone(b: u8) -> bool => b == stone
export def stone = 2
export def width = 16
export def cells = width * width
export def pi = 3.14159
export def half = 0.5:f32
export def on = true
export "limit" def max_items = 300
export type RopeId = brand u32
export def nobody = 0:RopeId
data table = [1, 2, 3]
export def count = table.len
export def big = 1 << 40 >> 38
export func stone_of() -> u8 => if is_stone(2) { stone } else { 0 }
`
const blocks = parse(BLOCKS).module!
const [MAIN, LIB, BLOCKS_AT] = ['main', 'lib', 'blocks'].map((name) => resolve(`/p/${name}.ents`))
// The errors of a module that imports it, each where it is
function errs(source: string): string[] {
  const modules = new Map([[MAIN, { module: parse(source).module!, source }], [BLOCKS_AT, { module: blocks, source: BLOCKS }]])
  return typecheckProgram(modules, MAIN).errors.map((e) => `${source.slice(0, e.offset).split('\n').length}: ${e.message}`)
}

describe('an imported def', () => {
  test('stands wherever a def of the module can, above its import too', async () => {
    const main = `func early(x: [cells]u8) -> u32#cells => x[0] as u32#256
import "./blocks" (
  "stone" def stone
  "cells" def cells
  "pi" def pi
  "half" def half
  "on" def on
  "limit" def limit
  "nobody" def nobody
  "RopeId" type RopeId = brand u32
  "count" def count
  "stone_of" func stone_of() -> u8
)
import "./blocks" "width" def cols
data map = mut [stone:u8; cells]
global g: u8 = stone
def next = stone + 1
func Grid(comptime n: u32) -> type => (at: [n]u8)
global small: Grid(cols) = (at: [0; cols])
func twice(comptime k: u32) -> u32 => k * 2
test "defs" {
  import "./blocks" "stone" def rock
  assert map.len == 256 && map[5] == 2 && g == 2 && next == 3 && rock == 2
  assert twice(cols) == 32 && small.at.len == 16 && early([7:u8; cells]) == 7
  let x: f32 = pi
  let y: f64 = half
  let z: u16 = limit
  assert x > 3.0 && y == 0.5 && on && z == 300 && count == 3
  assert nobody == 0 && stone_of() == 2
}
`
    const { ran, failed } = await runTestsOfFiles({ 'main.ents': main, 'blocks.ents': BLOCKS }, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['defs'], []])
  })

  test('compiles to the bytes of the number written there, and its export to none', async () => {
    const body = (n: string) => `export func f(b: u8) -> bool => b == ${n}\nexport func g() -> [2]u32 => [${n}, ${n}]\n`
    const wasmOf = async (files: Record<string, string>) => {
      const { load, path } = await loadFiles(files, { includeTests: false })
      return wasmOfWat(programToWat(load.modules, typecheckProgram(load.modules, path).results, path))
    }
    const imported = await wasmOf({ 'main.ents': `import "./lib" "stone" def stone\n${body('stone')}`, 'lib.ents': 'export def stone = 2' })
    const written = await wasmOf({ 'main.ents': body('2') })
    const own = await wasmOf({ 'main.ents': `export def stone = 2\n${body('stone')}` })
    expect(imported).toEqual(written)
    expect(own).toEqual(written)
  })

  test('takes the types its value takes where it is declared, and says so at each use', () => {
    expect(errs('import "./blocks" ("limit" def limit "big" def big "half" def half "nobody" def nobody)\nfunc a() -> u8 => limit\nfunc b() -> u16 => limit\nfunc c() -> u8 => big\nfunc d() -> u32 => half\nfunc e() -> u32 => nobody')).toEqual([
      '2: cannot assign int(300) to u8',
      '4: cannot assign int(1099511627776) to u8',
      '5: cannot assign f32 to u32',
      '6: cannot assign RopeId to u32',
    ])
  })

  test('that cannot be imported is one error, and its uses are none', () => {
    expect(errs(`import "./blocks" (
  "nope" def nope
  "stone_of" def stone_of
  "is_stone" def is_stone
)
import "env" "x" def x
func a(p: [nope]u8) -> u8 => nope + stone_of + p[nope]
data d = [0:u8; x]
func b() { x = 1 }`)).toEqual([
      `2: 'nope' is not exported from './blocks'`,
      `3: 'stone_of' in './blocks' is not a def`,
      `4: 'is_stone' is not exported from './blocks'`,
      `6: a host import cannot be a def: its value is known only to the host, so import a global`,
      `9: cannot assign to 'x': it is not a variable`,
    ])
    expect(errs('import "./blocks" ("stone" func stone() -> u32 "width" global width: u32)')).toEqual([
      `1: 'stone' in './blocks' is not a function`,
      `1: 'width' in './blocks' is not a global`,
    ])
  })

  test('of a written number takes a sign as the number does', async () => {
    const lib = 'export def n = 128\nexport def f = 0.1\nexport def sum = 100 + 28'
    const files = (body: string) => ({ 'main.ents': `import "./lib" ("n" def n "f" def f "sum" def sum)\n${body}`, 'lib.ents': lib })
    expect((await runTestsOfFiles(files('func low() -> i8 => -n\ntest "t" { let x: f32 = -f  assert low() == -128 && x == -0.1:f32 && -sum == -128 }'), undefined, 'main.ents')).failed).toEqual([])
    expect((await runTestsOfFiles(files('def alias = n\ndef again = alias\nfunc low() -> i8 => -again\ntest "t" { assert low() == -128 && -alias == -128 }'), undefined, 'main.ents')).failed).toEqual([])
    const own = typecheck(parse('def sum = 100 + 28\nfunc low() -> i8 => -sum').module!).errors.map((e) => e.message)
    expect(own).toHaveLength(1)
  })

  test('is seen by a value below its import only, as a def of the module is', () => {
    const said = [
      'global g: u8 = stone',
      'def next = stone + 1',
      'data d = [0:u8; cells]',
      'data d = [stone:u8]',
      'type Row = [cells]u8\nfunc f(x: *Row) -> u8 => x[0] + stone',
      'func f(x: [table.len]u8) -> u8 => x[0]\ndata table = [0:u8; cells]',
      'func f(comptime stone: u32) -> u32 => 1',
      'func f(stone: u32) -> u32 => 1',
    ].map((above) => {
      const imported = errs(`${above}\nimport "./blocks" ("stone" def stone "cells" def cells)`)
      const own = errs(`${above}\ndef stone = 1 + 1 def cells = 16 * 16`)
      const plain = (errors: string[]) => errors.map((e) => e.replace(/ \(first declared.*/, ''))
      expect([above, plain(imported)]).toEqual([above, plain(own)])
      return own.length
    })
    expect(said.map((n) => n > 0)).toEqual([true, true, true, true, false, true, true, true])
  })

  test('imported twice under two names is two names of one number', () => {
    expect(errs('import "./blocks" ("stone" def a "stone" def b)\ntest "t" { import "./blocks" ("stone" def c "stone" def d)  assert a == b && c == d }')).toEqual([])
  })

  // A look at a signature takes its errors back: what a def it collects is
  // refused for is said at the def
  test('refused where a type names it first is refused all the same', () => {
    const named = (decl: string) => errs(`func Row(comptime m: u32) -> type => (a: [m]u8)\nfunc f(x: Row(sizeof([n]u8))) -> u32 => n\n${decl}`)
    expect(named('import "env" "n" def n')).toEqual(['3: a host import cannot be a def: its value is known only to the host, so import a global'])
    expect(named('import "./blocks" ("no" def n)')).toEqual([`3: 'no' is not exported from './blocks'`])
    expect(named('def n = 200 + 100:u8')).toEqual(['3: 300 does not fit u8: a constant does not wrap. To wrap, write 44:u8'])
    expect(named('import "./blocks" ("stone" def n)')).toEqual([])
  })

  test('is in the value of a def that a type above both names', () => {
    expect(errs('type Row = [width]u8\nimport "./blocks" ("stone" def stone)\ndef next = stone + 1\ndef width = next + 1\nfunc f(x: *Row) -> u8 => x[3]')).toEqual([])
    expect(errs('type Row = [width]u8\ndef next = sizeof(u64)\ndef width = next + 1\nfunc f(x: *Row) -> u8 => x[8]')).toEqual([])
  })

  test('has its name to itself', () => {
    const taken = (rest: string) => errs(`import "./blocks" "stone" def stone\n${rest}`)
    expect(taken('def stone = 4')).toEqual([`2: 'stone' is already declared`])
    expect(taken('func stone() {}')).toEqual([`2: 'stone' is already declared`])
    expect(errs('func stone() {}\nimport "./blocks" "stone" def stone')).toEqual([`2: 'stone' is already declared`])
    expect(errs('def stone = 4\nimport "./blocks" "stone" def stone')).toEqual([`2: 'stone' is already declared`])
    expect(taken('func f(stone: u32) {}')).toEqual([`2: 'stone' is already declared: a parameter cannot reuse the name of a def (first declared at 1:31)`])
    expect(taken('func f(comptime stone: u32) -> u32 => 1')).toEqual([`2: comptime parameter 'stone' has the name of a def declared in this module`])
    expect(taken('func f() { let stone = 1 }')).toEqual([`2: 'stone' is already declared in this scope (first declared at 1:31)`])
  })

  test('whose value is refused where it is declared is that one error', () => {
    const lib = 'global g: u32 = 1\nexport def late = g\nexport def bad = 300:u8\nexport def list = [1, 2]\n'
    const main = 'import "./lib" ("bad" def bad "list" def list "late" def late)\nexport func f(w: [64 / late]u8, x: [bad]u8, y: [4 / (bad + 0)]u8, z: u32#bad) -> u8 => bad + list'
    const modules = new Map([[MAIN, { module: parse(main).module!, source: main }], [LIB, { module: parse(lib).module!, source: lib }]])
    expect(typecheckProgram(modules, MAIN).errors.map((e) => e.message)).toEqual(['def value must be a compile-time constant', 'cannot assign int(300) to u8', `def cannot contain array/string literals — use 'data list = ...' instead`])
  })

  test('is unknown in a file checked alone, which says so once', () => {
    const source = 'import "./lib" "n" def n\nexport func f(x: [n]u8) -> u8 => x[0] + n'
    const { errors, warnings } = typecheck(parse(source).module!, { source })
    expect([errors, warnings.map((w) => w.message)]).toEqual([[], ['imported defs are resolved only when the program is checked']])
  })
})

test('the names of exports are apart, a def\'s too', () => {
  const source = 'export def f = 1\nexport "f" func g() {}\nexport "f" def h = 2'
  expect(typecheck(parse(source).module!, { source }).errors.map((e) => e.message)).toEqual([
    `export name 'f' is used twice: give one an explicit name, as in export "f_2" func g(...)`,
    `export name 'f' is used twice: give one an explicit name, as in export "f_2" def h = ...`,
  ])
})

// A def is the same wherever it is declared: each use of each value is refused
// for the same, or compiles to the same bytes, with the def in the module and
// with it imported
describe('an imported def is what one of the module is', () => {
  const VALUES = ['2', '-3', '128', '300', '0.5', '0.1', '1.5e30', 'true', '2:u8', '-3:i8', '0.5:f32', 'true:bool', '(7)', '1 + 1', '1.0 / 4.0', '1.0 / 3.0', '(1 + 1):u8', '2:u8 + 1', '1 << 40 >> 38', '1.5 to u32', '300 as u8', '!true', '(300 as u8):u16', '(0.1:f32):f64', '(300 as Byte) as i32', '2:u128', '1:u128 << 100', '(1:u8 << 3) + 2', '0 - 1 >> 40', '2:(u8)', '2:u8#(sizeof(u32))', '2:Code', '3 as Code', '16 * 16', '~3', '-(2 * 3)', '1 << 40', '3 as u8', 'sizeof(u64)', '2:u32#9', '2:Byte', '(2:Byte)', '0x1F', `'a'`, '300 >> 40']
  const USES = [
    'data cell = n\nexport func f() -> u32 => cell as u32',
    'data cell: *u8 = n\nexport func f() -> u8 => cell.*',
    'data list = [n, n]\nexport func f() -> u32 => list.len',
    'data list = mut [n:u8; 4]\nexport func f() -> u8 => list[0]',
    'data row = (n, 1:u8)\nexport func f() -> u32 => row as u32',
    'data row: *(a: u16, b: u8) = (n, 1)\nexport func f() -> u16 => row.a',
    'export func f() -> *u8 => &n',
    'export func f() -> *i32 => &n',
    'export func f() -> *f32 => &n',
    'export func f() -> *bool => &n',
    'export func f() -> *u8 => &-n',
    'export func f() -> *i8 => &- -n',
    'data cell = mut -n\nexport func f() { cell.* = 1 }',
    'def m = n\ndata cell = mut m\nexport func f() { cell.* = 1 }',
    'def m = n\ntype Row = [m]u8\nexport func f(p: *Row) -> u32 => p.len',
    'export func f() -> *(a: u8, b: u8) => &(n, n)',
    'export func f() -> []u8 => &[n, n]',
    'type Flag = brand bool\nexport func f() -> Flag => n',
    'type Flag = brand bool\nexport func f(x: Flag) -> bool => x == n',
    'type Id = brand u32\nexport func f() -> Id => n',
    'type Id = brand u32\nexport func f(x: Id) -> bool => x == n',
    'export func f() -> u8 => n',
    'export func f() -> i8 => -n',
    'export func f() -> i64 => - n',
    'export func f() -> f32 => -n',
    'export func f() -> u8 => ~n',
    'export func f() -> bool => !n',
    'export func f(x: u32) -> u32 => x + n',
    'export func f(x: u32) -> u32 => x << n',
    'export func f(x: u32) -> u32 => x >> n',
    'export func f(x: u8) -> bool => x < n',
    'export func f(x: f32) -> f32 => x * n',
    'export func f(x: bool) -> bool => x && n',
    'export func f() -> u32 => n as u32',
    'export func f() -> u32 { let x = n  return x as u32 }',
    'export func f() -> u32 { let x = n  x = 1  return x as u32 }',
    'data cell = mut n\nexport func f() { cell.* = 1 }',
    'data cell: *mut u8 = mut n\nexport func f() { cell.* = 1 }',
    'data cell = mut n:u8\nexport func f() { cell.* = 1 }',
    'export func f() { let x = mut n }',
    'export func f(p: *[4]u8) -> u8 => p[n]',
    'export func f(p: *[4]u8) -> u8 { return p[n] ?? n }',
    'export func f(p: *[n]u8) -> u32 => p.len',
    'export func f(x: u32#n) -> u32 => x',
    'type Row = [n]u8\nexport func f(p: *Row) -> u32 => p.len',
    'type Point = (n: u8, m: u8)\nexport func f() -> u8 { let p: Point = (n:, m: 1)  return p.n }',
    'func pick(comptime k: u32) -> u32 => k\nexport func f() -> u32 => pick(n)',
    'func same(comptime T: type, x: T) -> T => x\nexport func f() -> u8 => same(u8, n)',
    'func same(comptime T: type, x: T) -> T => x\nexport func f() -> u32 => same(n) as u32',
    'func add(comptime T: int, x: T) -> T => x + n\nexport func f() -> u8 => add(u8, 1)',
    'global g: u32 = n\nexport func f() -> u32 => g',
    'global g = n\nexport func f() -> u32 { g = n  return g as u32 }',
    'def m = n\nexport func f() -> i8 => -m',
    'def m = n + 1\nexport func f() -> u32 => m',
    'def m = n * 2\nexport func f() -> *u32 => &m',
    'export func f() -> *f64 => &n',
    'def m = n\ndata cell = m\nexport func f() -> *u8 => &m',
    'export func f() { n = 1 }',
    'export func f() { n.x = 1 }',
    'export func f() { n[n] = 1 }',
    'export func f() -> u32 => n()',
    'export func f() -> u32 => n.len',
    'export func f(x: u32) -> u32 { return n when x == n  for i in n { return i }  return 0 }',
    'export func f(x: u32) -> u32 => if x > 1 { n } else { 3 }',
    'export func f() -> u32 => min(n, 4)',
    'export func f(n: u32) -> u32 => n',
    'export func f() -> u32 { let n = 1  return n }',
    'export func f() -> u32 { func inner() -> u32 => n  return inner() }',
  ]
  // What a module that starts with `head` is
  async function compiled(head: string, use: string, value: string): Promise<string> {
    const [main, lib] = [`${head}\nexport memory\n${use}\n`, `${/Byte|Code/.test(value) ? 'type Byte = u8\ntype Code = brand u16\n' : ''}export def n = ${value}\n`]
    const parsed = parse(main)
    // (mut before what is no literal is refused by the parser, or by the checker)
    if (!parsed.module) return /mut -?[nm]/.test(use) ? 'no mut' : 'syntax error'
    const modules = new Map([[MAIN, { module: parsed.module, source: main }], [LIB, { module: parse(lib).module!, source: lib }]])
    const check = typecheckProgram(modules, MAIN)
    if (check.errors.some((e) => /^mut goes|^`mut` lays out/.test(e.message))) return 'no mut'
    // (where its declaration is differs)
    if (check.errors.length > 0) return check.errors.map((e) => `${main.slice(0, e.offset).split('\n').length}:${e.offset - main.lastIndexOf('\n', e.offset)} ${e.message.replace(/first declared at [^)]*/, '').replaceAll('Byte', 'u8')}`).sort().join('\n')
    return Buffer.from(await wasmOfWat(programToWat(modules, check.results, MAIN))).toString('base64')
  }
  // The bytes are the same. So are the errors, but for one that is computed or
  // in parentheses, where they say what it is made of or where that is.
  const refused = (it: string) => it === 'no mut' || it.includes(' ')
  const same = (value: string, own: string, imported: string) => own === imported
    || (/[ (~!]/.test(value) && refused(own) && refused(imported))
    // (known in the module that imports it: 9, for its 8 + 1)
    || (value === 'sizeof(u64)' && !refused(own) && !refused(imported))
  for (const value of VALUES) {
    test(value, async () => {
      const differ: unknown[] = []
      for (const use of USES) {
        const [own, imported] = [await compiled(`${/Byte|Code/.test(value) ? 'type Byte = u8  type Code = brand u16  ' : ''}def n = ${value}`, use, value), await compiled('import "./lib" "n" def n', use, value)]
        if (!same(value, own, imported)) differ.push({ use, own, imported })
      }
      expect(differ).toEqual([])
    })
  }

  // The errors of a file that imports n = 2, and what its tests say
  const imports = (rest: string) => ({ 'main.ents': `import "./lib" "n" def n\n${rest}`, 'lib.ents': 'export def n = 2\nexport def f = 0.1' })
  const wrong = (rest: string) => {
    const modules = new Map(Object.entries(imports(rest)).map(([name, source]) => [name === 'main.ents' ? MAIN : LIB, { module: parse(source).module, source }]))
    return modules.get(MAIN)!.module ? typecheckProgram(modules as Map<string, { module: NonNullable<ReturnType<typeof parse>['module']>; source: string }>, MAIN).errors.map((e) => e.message) : ['no module']
  }

  test('is its number where it is computed, however long the chain', async () => {
    const lib = `export def bytes = sizeof(u64) - sizeof(u8)\nexport def cells = 16 * 16\nexport def low = ~3\nexport def third = 1.0 / 3.0\nexport def cast = 300 as u16\nexport def a = 1`
    const chain = Array.from({ length: 24 }, (_, i) => `def a${i + 1} = a${i} | a${i}`).join('\n')
    const main = `import "./lib" ("bytes" def bytes "cells" def cells "low" def low "third" def third "cast" def cast "a" def a0)\n${chain}
test "t" {
  let x: i64 = bytes  let y: i64 = cells  let z: i64 = low
  assert x == 7 && y == 256 && z == -4 && cast == 300 && a24 == 1
  assert third > 0.33 && third < 0.34 && (&cells:u32).* == 256
}`
    const { ran, failed } = await runTestsOfFiles({ 'main.ents': main, 'lib.ents': lib }, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['t'], []])
  })

  test('refused where it is declared is one error', () => {
    const of = (source: string, lib: string) => typecheckProgram(new Map([[MAIN, { module: parse(source).module!, source }], [LIB, { module: parse(lib).module!, source: lib }]]), MAIN).errors.map((e) => e.message)
    expect(of('import "./lib" "n" def n\nfunc f() -> u32 => n + n', 'export def n = 6 as u32#2')).toHaveLength(1)
    expect(of('import "./lib" "n" def n\nfunc f() -> *u32 => &n', 'type Small = u32#8\nexport def n = 2:Small')).toEqual([])
    expect(of('import "./lib" "n" def n\nfunc f() -> u32 => n + n', 'export def n = 1 / 0')).toHaveLength(1)
    expect(of('import "./lib" "n" def n\nfunc f() -> u8 => n + n', 'export def n = 300:u8')).toHaveLength(1)
    expect(of('type Row = [m]u8\nfunc f(p: *Row) -> u32 => p.len\ndef m = 1 / n\nimport "./lib" "n" def n', 'export def n = 0')).toHaveLength(1)
    expect(of('import "./lib" "n" def n\nfunc f() -> *u32 => &n', `export def n = ${'1 + '.repeat(99)}1`)).toEqual([])
    // (a bound declared below the def is a name in it, of the module too)
    const below = ['& requires a literal, a value in memory, or an element of an array, slice or many-pointer']
    expect(of('func f() -> *u32 => &m\ndef m = 2:u32#n\nimport "./lib" "n" def n', 'export def n = 8')).toEqual(below)
    expect(of('func f() -> *u32 => &m\ndef m = 2:u32#n\ndef n = 8', '')).toEqual(below)
    expect(of('func f() -> *u32 => &m\nimport "./lib" "n" def n\ndef m = 2:u32#n', 'export def n = 8')).toEqual([])
  })

  // The errors of a module, with n a def of it and with n imported
  const both = (rest: string, value: string, options?: { includeTests: boolean }) => [`def n = ${value}\n`, 'import "./lib" "n" def n\n'].map((n) => {
    const [source, lib] = [rest.replace('N\n', n), `export def n = ${value}`]
    const parsed = parse(source)
    if (!parsed.module) return parsed.errors.map((e) => e.message)
    return typecheckProgram(new Map([[MAIN, { module: parsed.module, source }], [LIB, { module: parse(lib).module!, source: lib }]]), MAIN, options).errors.map((e) => e.message)
  })

  test('stays small where a chain doubles in a type', () => {
    const chain = Array.from({ length: 16 }, (_, i) => `def a${i + 1} = 1:u32#(a${i} | a${i} | 2)`).join('\n')
    const source = `import "./lib" "n" def a0\n${chain}\nexport func f() -> u32 => a16`
    const modules = new Map([[MAIN, { module: parse(source).module!, source }], [LIB, { module: parse('export def n = 1').module!, source: '' }]])
    const { results, errors } = typecheckProgram(modules, MAIN)
    expect(errors).toEqual([])
    expect(JSON.stringify(results.get(MAIN)!.module, (_, v) => typeof v === 'bigint' ? String(v) : v).length).toBeLessThan(400_000)
    expect(programToWat(modules, results, MAIN)).toContain('(i32.const 1)')
  })

  test('is put in a def that measures a string, which stays a constant', async () => {
    const main = 'import "./lib" "n" def n\ndef x = "abc".len + n\ndef y = ("abc".len as i32) * -n\ntest "t" { let wide: i64 = y  assert x == 5 && wide == -6 }'
    const { ran, failed } = await runTestsOfFiles({ 'main.ents': main, 'lib.ents': 'export def n = 2' }, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['t'], []])
  })

  test('takes the sign in a type above a def that is another name of it', () => {
    expect(both('type Row = [(1.0:f32 * -m + 4.0:f32) to u32]u8\nN\ndef m = n\nexport func f(p: *Row) -> u32 => p.len', '0.1')).toEqual([[], []])
    expect(both('type Row = [(1.0:f32 * -n + 4.0:f32) to u32]u8\nN\nexport func f(p: *Row) -> u32 => p.len', '0.1')).toEqual([[], []])
    expect(both('type Row = [(1.0:f32 * (n * 1.0) + 4.0:f32) to u32]u8\nN\nexport func f(p: *Row) -> u32 => p.len', '0.1')).toEqual(Array(2).fill(['cannot assign float(0.1) to f32: not exactly representable']))
  })

  test('is one constant of a function, however it is computed', () => {
    const sum = `${'1 + '.repeat(62)}1`
    expect(both('N\nexport func f() -> [500]u32 => [n; 500]', sum)).toEqual([[], []])
    expect(both('N\nexport func f() -> [500]u64 => [n * 2; 500]', sum)).toEqual([[], []])
    expect(both('N\nexport func f() -> [500]f64 => [n; 500]', `${'1.0 + '.repeat(62)}1.0`)).toEqual([[], []])
  })

  test('is seen by a test above it, as a def of the module is', async () => {
    const tests = 'test "t" {\n  data cell = mut n\n  data row = [m, n]\n  def twice = m * 2\n  cell.* = 3\n  assert cell.* == 3 && row[0] == 2 && twice == 4 && (&m:u8).* == 2\n}\n'
    for (const n of ['def n = 2', 'import "./lib" "n" def n']) {
      const { ran, failed } = await runTestsOfFiles({ 'main.ents': `${tests}${n}\ndef m = n\n`, 'lib.ents': 'export def n = 2' }, undefined, 'main.ents')
      expect([n, ran, failed]).toEqual([n, ['t'], []])
    }
  })

  test('is no quote where its name is written', () => {
    expect(both('N\ndata cell: *u8 = n\nexport func f() -> u8 => cell.*', `'a'`)).toEqual([[], []])
    expect(both('N\nexport func f(s: [*]u8) -> bool => s == n', `'a'`).map((errors) => errors.length)).toEqual([1, 1])
  })

  test('has the types written in it as leaves, also one that refers to itself', async () => {
    const lib = `type Link = (next: ?*Link, v: u32)
func get(l: Link) -> u32 => l.v
func Tagged(comptime T: type, comptime f: (T) -> u32) -> type => brand u32
export def n = (4:Tagged(Link, get)) as u32
export def shifted = 1 << (n as u8)`
    const main = `import "./lib" ("n" def n "shifted" def shifted)
def more = shifted + 1
data cell = mut [n; 2]
global total: u32 = n
type Row = [n]u8
func Rows(comptime T: type) -> type => (xs: [n]T, last: u32#n)
func sum(comptime T: int, x: T) -> u32 { let y = [n; 4]  return y[0] + n + sizeof(T) }
func plus(comptime k: u32, x: u32) -> u32 => x + k + n
func inner(x: u32) -> u32 { func by(y: u32) -> u32 => y + n  return by(x) }
func small() -> u32 => more as u32
test "t" {
  assert sum(u8, 1) == 9 && plus(n, 1) == 9 && inner(1) == 5 && small() == 17
  assert cell.len == 2 && total == 4 && sizeof(Row) == 4 && sizeof(Rows(u16)) == 12
}`
    const { ran, failed } = await runTestsOfFiles({ 'main.ents': main, 'lib.ents': lib }, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['t'], []])
  })

  test('compiles from the result alone, with the module it was given', () => {
    const source = 'import "./lib" "n" def n\nexport func f(x: u8) -> u8 => x + n'
    const module = parse(source).module!
    const { results } = typecheckProgram(new Map([[MAIN, { module, source }], [LIB, { module: parse('export def n = 2').module!, source: '' }]]), MAIN)
    expect(moduleToWat(module, results.get(MAIN)!)).toContain('(i32.const 2)')
  })

  test('stays small through a chain of modules', () => {
    const sources = Array.from({ length: 30 }, (_, i) => i === 0 ? 'export def x = 1' : `import "./m${i - 1}" "x" def a\nexport def x = a | a`)
    sources.push('import "./m29" "x" def x\nexport func f() -> [2]u8 => [x, x]')
    const modules = new Map(sources.map((source, i) => [resolve(`/p/m${i}.ents`), { module: parse(source).module!, source }]))
    const { results, errors } = typecheckProgram(modules, resolve('/p/m30.ents'))
    expect(errors).toEqual([])
    expect(Math.max(...[...results.values()].map((r) => JSON.stringify(r.module, (_, v) => typeof v === 'bigint' ? String(v) : v).length))).toBeLessThan(200_000)
    expect(programToWat(modules, results, resolve('/p/m30.ents'))).toContain('(i32.const 1)')
  })

  test('in a test is nothing where the tests are not checked', () => {
    const source = 'func f(n: u32) -> u32 => n\nexport func g() -> u32 => f(1)\ntest "t" { import "./nowhere" "n" def n  def a = n  data cell = mut a  cell.* = 3 }\nimport "./lib" "n" def k'
    const modules = new Map([[MAIN, { module: parse(source).module!, source }], [LIB, { module: parse('export def n = 2').module!, source: '' }]])
    expect(typecheckProgram(modules, MAIN, { includeTests: false }).errors).toEqual([])
    // (n is the parameter there, as it is with no test)
    expect(parse(source.replace('=> n\n', '=> mut n\n')).errors).toHaveLength(1)
    const names = `${source}\ndef sum = k + 1\ndata cell = mut sum`
    modules.set(MAIN, { module: parse(names).module!, source: names })
    expect(typecheckProgram(modules, MAIN, { includeTests: false }).errors.map((e) => e.message)).toEqual(['mut goes before a literal (an array, a string or a tuple), not before sum'])
  })

  test('gives way to what a test declares of its name', async () => {
    const tests = [
      'test "def" { data table = [1, 2, 3]  def n = table.len  assert n == 3 && at() == 2 }',
      'test "data" { data n = [1, 2, 3]  assert n.len == 3 && at() == 2 }',
      'test "none" { assert n == 2 }',
    ]
    const { ran, failed } = await runTestsOfFiles(imports(`func at() -> u32 => n\n${tests.join('\n')}`), undefined, 'main.ents')
    expect([ran.length, failed]).toEqual([3, []])
    // (so does a def of the module)
    const own = await runTestsOfFiles({ 'main.ents': `def n = 2\nfunc at() -> u32 => n\n${tests.join('\n')}` }, undefined, 'main.ents')
    expect([own.ran.length, own.failed]).toEqual([3, []])
  })

  test('is one also in a type above its import', () => {
    const source = 'type Row = [(1.0:f32 * -n + 4.0:f32) to u32]u8\nimport "./lib" "f" def n\nexport func f(p: *Row) -> u32 => p.len\n'
    const modules = new Map([[MAIN, { module: parse(source).module!, source }], [LIB, { module: parse('export def f = 0.1').module!, source: '' }]])
    expect(typecheckProgram(modules, MAIN).errors.map((e) => e.message)).toEqual([])
  })

  test('mut goes before nothing else of its name', () => {
    const refused = (source: string) => parse(`import "./lib" "n" def n\n${source}`).errors.map((e) => e.message.replace(/^.*: mut/, 'mut'))
    expect(refused('export func f(m: u32) -> u32 => mut m')).toEqual(['mut goes before a literal (an array, a string or a tuple), not before m'])
    expect(parse('func f(m: u32) -> u32 => mut m').errors).toHaveLength(1)
    expect(wrong('def m = n + 1\ndata cell = mut m')).toEqual(['mut goes before a literal (an array, a string or a tuple), not before m'])
    expect(wrong('data cell = mut -n:u8')).toEqual(['no module'])
    expect(wrong('def k = sizeof(u32)\ndata cell = mut k')).toEqual(['no module'])
    expect(wrong('test "t" { def m = n  data cell = mut m  cell.* = 3  assert cell.* == 3 }')).toEqual([])
    expect(wrong('export func f() -> u32 { test_only()  return 1 }\nfunc test_only() { let x = mut n }')).toHaveLength(1)
    const uses = 'func get() -> u32 => 2\nfunc use(comptime g: () -> u32) -> u32 => g()\nexport func f() -> u32 => use(mut get)'
    expect(refused(uses)).toEqual(['mut goes before a literal (an array, a string or a tuple), not before get'])
    expect(parse('mut foo', { startRule: 'Expr' }).errors).toHaveLength(1)
    expect(parse('export func f(n: u32) -> u32 => mut n\ntest "t" { import "./blocks" "stone" def n }').errors).toHaveLength(1)
    // (checked alone, what n is, is not known: nothing is said of it)
    const alone = 'import "./lib" "n" def n\ndata cell = mut n'
    expect(typecheck(parse(alone).module!, { source: alone }).errors).toEqual([])
  })

  test('leaves the module given, and what an earlier check says of it, as they are', async () => {
    const source = 'import "./lib" "n" def n\nexport func f() -> u32 => n\n'
    const main = { module: parse(source).module!, source }
    const program = (lib: string) => {
      const modules = new Map([[MAIN, main], [LIB, { module: parse(lib).module!, source: lib }]])
      const { results } = typecheckProgram(modules, MAIN)
      return () => programToWat(modules, results, MAIN)
    }
    const [two, three] = [program('export def n = 2'), program('export def n = 3')]
    expect([two(), three()].map((wat) => /\(i32\.const (\d)\)/.exec(wat)?.[1])).toEqual(['2', '3'])
  })

  test('is put in anew each time the module is checked', () => {
    const source = 'import "./lib" "n" def n\ndata cell = n\nexport func f() -> i8 => -n\n'
    const main = { module: parse(source).module!, source }
    const before = structuredClone(main.module)
    const errors = (lib: string) => typecheckProgram(new Map([[MAIN, main], [LIB, { module: parse(lib).module!, source: lib }]]), MAIN).errors.map((e) => e.message)
    expect(errors('export def n = 128')).toEqual([])
    expect(errors('export def n = 300')).toEqual(['cannot assign int(-300) to i8'])
    expect(errors('export def n = 1')).toEqual([])
    expect(errors('')).toContain(`'n' is not exported from './lib'`)
    expect(main.module).toEqual(before)
  })
})
