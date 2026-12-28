// A def exported by one source module and imported by another (reference 7.1,
// 7.2): the constant it is where it is declared, and nothing in the wasm

import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import { typecheck, typecheckProgram } from './checker'
import { programToWat } from './codegen'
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
