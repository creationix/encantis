// What another source file exports, imported by its name alone (reference
// 7.1): the import with its declaration written, in what it means, in what
// it compiles to and in what is refused

import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import { typecheck, typecheckProgram } from './checker'
import { programToWat } from './codegen'
import { parse } from './parser'
import { findReferences, rename } from './queries'
import { loadFiles, runTestsOfFiles, wasmOfWat } from './test-utils'

const LIB = `export def stone = 2
export def cells = 4 * 4
export type RopeId = brand u32
export func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)
export func total(v: *Vec(u32)) -> (sum: u32) { sum = v.len }
export func largest(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
export func keep(comptime T: type, comptime before: (T, T) -> bool, a: T, b: T) -> T => if before(a, b) { a } else { b }
export global ticks: u32 = 5
export func rope(n: u32) -> RopeId => n as RopeId
type Cell = (x: i32, y: i32)
export func origin() -> Cell => (1, 2)
export "max-items" def most = 300
export "vec" func Pair(comptime T: type) -> type => (a: T, b: T)
export "Total" func sum_of(a: u32) -> u32 => a
export "Stone" def pebble = 1
func hidden() {}
`
// What each name's import writes, and the uses of all of them
const WRITTEN: Record<string, string> = {
  stone: 'def stone',
  cells: 'def cells',
  RopeId: 'type RopeId = brand u32',
  Vec: 'func Vec(comptime T: type) -> type',
  total: 'func total(v: *Vec(u32)) -> (sum: u32)',
  largest: 'func largest(comptime T: ord, a: T, b: T) -> T',
  keep: 'func keep(comptime T: type, comptime before: (T, T) -> bool, a: T, b: T) -> T',
  ticks: 'global ticks: u32',
  rope: 'func rope(n: u32) -> RopeId',
  origin: 'func origin() -> Cell',
}
const USES = `
type Cell = (x: i32, y: i32)
data map = mut [stone:u8; cells]
data top = mut stone:u8
data room = mut [0:u32; 4]
data v: *Vec(u32) = (room, 4)
def next = stone + 1
func early(x: [cells]u8) -> u32#cells => x[0] as u32#16
func more(a: u32, b: u32) -> bool => a > b
export func all(n: u32) -> u32 {
  ticks += n
  let id: RopeId = rope(7)
  assert id == 7
  return total(v) + largest(n, 9) + keep(u32, more, n, 3) + ticks + map.len + next + top.* + (origin().x as u32) + early([3:u8; cells])
}
`
const alone = (names: string[]) => `import "./lib" (${names.map((n) => `"${n}"`).join(' ')})\n`
const written = (names: string[]) => `import "./lib" (${names.map((n) => `"${n}" ${WRITTEN[n]}`).join('\n')})\n`
const NAMES = Object.keys(WRITTEN)

const [MAIN, LIB_AT] = ['main', 'lib'].map((name) => resolve(`/p/${name}.ents`))
const lib = parse(LIB).module!
// The errors of a module that imports lib, each where it is
function errs(source: string, others = LIB): string[] {
  const { module, errors } = parse(source)
  if (!module) return errors.map((e) => `parse: ${e.shortMessage}`)
  const modules = new Map([[MAIN, { module, source }], [LIB_AT, { module: others === LIB ? lib : parse(others).module!, source: others }]])
  return typecheckProgram(modules, MAIN).errors.sort((a, b) => a.offset - b.offset).map((e) => `${source.slice(0, e.offset).split('\n').length}: ${e.message}`)
}
const wasmOf = async (main: string) => {
  const { load, path } = await loadFiles({ 'main.ents': main, 'lib.ents': LIB }, { includeTests: false })
  const checked = typecheckProgram(load.modules, path)
  expect(checked.errors.map((e) => e.message)).toEqual([])
  return wasmOfWat(programToWat(load.modules, checked.results, path))
}

describe('an import by name alone', () => {
  test('compiles to the bytes of the import with its declaration, for each kind and all together', async () => {
    const both = async (short: string[]) => alone(short) + (short.length < NAMES.length ? written(NAMES.filter((n) => !short.includes(n))) : '')
    const long = await wasmOf(written(NAMES) + USES)
    expect(await wasmOf((await both(NAMES)) + USES)).toEqual(long)
    for (const name of NAMES) expect(await wasmOf((await both([name])) + USES)).toEqual(long)
    // (wherever it stands)
    expect(await wasmOf(USES.replace('export func all', `${alone(NAMES.filter((n) => n !== 'stone' && n !== 'cells'))}export func all`).replace(/^/, alone(['stone', 'cells'])))).toEqual(long)
  })

  test('stands beside items with declarations, and in a test', async () => {
    const main = `import "./lib" ("stone" "max-items" def most "cells" "RopeId" "total" func count(v: *Vec(u32)) -> u32 "Vec")
data room = mut [0:u32; 4]
test "mixed" {
  import "./lib" ("largest" "ticks" "origin" "stone" def rock "rope")
  data v: *Vec(u32) = (room, 4)
  let id: RopeId = rope(7)
  ticks += 1
  assert stone == 2 && most == 300 && cells == 16 && count(v) == 4
  assert largest(3, 9) == 9 && ticks == 6 && origin().y == 2 && rock == 2 && id == 7
}
`
    const { ran, failed } = await runTestsOfFiles({ 'main.ents': main, 'lib.ents': LIB }, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['mixed'], []])
  })

  test('is refused where it names nothing, or what has no such name here', () => {
    expect(errs(`import "./lib" (
  "nope"
  "hidden"
  "vec"
  "Total"
  "Stone"
  "stone"
)
func stone() {}
func f() -> u32 => nope + 1`)).toEqual([
      `2: 'nope' is not exported from './lib'`,
      `3: 'hidden' is not exported from './lib'`,
      `4: 'vec' in './lib' is a generic type, whose name starts with an upper case letter: give it one here, with its declaration after "vec"`,
      `5: 'Total' in './lib' is a function, whose name starts with a lower case letter: give it one here, with its declaration after "Total"`,
      `6: 'Stone' in './lib' is a def, whose name starts with a lower case letter: give it one here, with its declaration after "Stone"`,
      `9: 'stone' is already declared`,
    ])
    expect(errs('import "./lib" ("max-items")')).toEqual([`parse: "max-items" can't be a name here: give it one in its declaration, as in "max-items" def its_name`])
    expect(errs('import "env" ("log")')).toEqual([`parse: "log" of the host needs its declaration, as in "log" func log(x: i32): only the host knows what it is`])
  })

  test('needs parentheses, and says so', () => {
    const said = ['parse: a name imported alone goes in parentheses: import "./lib" ("stone")']
    expect(errs('import "./lib" "stone"')).toEqual(said)
    expect(errs('import "./lib" "stone"\nfunc f() -> u32 => 1')).toEqual(said)
    // (a comment and a name of its own are no part of it)
    expect(errs('import "./lib" ("stone" /* 2 */ // the stone\n "cells")\nfunc f() -> u32 => stone')).toEqual([])
  })

  test('gives the errors in its uses that its declaration gives', () => {
    const uses = [
      'func f() -> u8 => total(1)',
      'func f() { largest(1) }',
      'func f() { origin().z }',
      'func f() -> u32 => rope(1)',
      'func f() { stone = 1 }',
      'func f() -> u8 => ticks',
      'func f() { largest((1, 2), (3, 4)) }',
      'data v: *Vec = (0, 0)',
      'func f() -> i8 => cells << 4',
    ]
    for (const use of uses) {
      const [short, long] = [errs(alone(NAMES) + use), errs(`${written(NAMES)}type Cell = (x: i32, y: i32)\n${use}`)]
      const texts = (errors: string[]) => errors.map((e) => e.replace(/^\d+: /, ''))
      expect(long.length).toBeGreaterThan(0)
      expect([use, texts(short)]).toEqual([use, texts(long)])
    }
  })

  test('is unknown where the module is checked without the other: one warning, and no error', () => {
    const module = parse(alone(NAMES) + USES).module!
    const { errors, warnings, partial } = typecheck(module)
    expect(errors.map((e) => e.message)).toEqual([])
    expect(warnings.map((w) => w.message).filter((m) => m.includes('resolved only'))).toEqual(['imported names are resolved only when the program is checked'])
    expect(partial).toBeTruthy()
    // (also where one is imported again, which only its program says is the same)
    const again = 'import "./lib" ("total" func total(v: *(x: u32)) -> u32 "total")'
    expect(typecheck(parse(again).module!).errors.map((e) => e.message)).toEqual([])
  })

  test('in a test that is not checked, hides no error of the module', () => {
    const module = parse('func wrong() -> u32 => true\ntest "t" { import "./lib" ("total") }').module!
    expect(typecheck(module, { includeTests: false }).errors).toHaveLength(1)
    expect(typecheck(module).partial).toBeTruthy()
  })

  test('is found where it is imported and used, each kind from either', () => {
    const source = `${alone(NAMES)}${USES}`
    const modules = new Map([[MAIN, { module: parse(source).module!, source }], [LIB_AT, { module: lib, source: LIB }]])
    const check = typecheckProgram(modules, MAIN).results.get(MAIN)!
    for (const name of NAMES) {
      const quoted = source.indexOf(`"${name}"`) + 1
      const use = [...source.matchAll(new RegExp(`(?<![\\w"])${name}(?!\\w)`, 'g'))].at(-1)!.index
      const [from, back] = [quoted, use].map((at) => rename(source, check.module, check, at))
      expect([name, from?.alone, from?.locations.length]).toEqual([name, true, findReferences(source, check.module, check, use)!.references.length + 1])
      expect([name, back]).toEqual([name, from])
      expect(from!.locations.map((l) => l.offset)).toEqual(expect.arrayContaining([quoted, use]))
    }
  })

  test('is checked again from the same tree', () => {
    // (the checker declares it in a copy: the parsed module stays as written)
    const module = parse(`${alone(['stone'])}func f() -> u32 => stone`).module!
    const before = JSON.stringify(module, (_, v) => (typeof v === 'bigint' ? String(v) : v))
    for (const other of ['export def stone = 2', 'export global stone: u32 = 1', 'export def rock = 1']) {
      const modules = new Map([[MAIN, { module }], [LIB_AT, { module: parse(other).module! }]])
      expect(typecheckProgram(modules, MAIN).errors.map((e) => e.message)).toEqual(other.includes('rock') ? [`'stone' is not exported from './lib'`] : [])
    }
    expect(JSON.stringify(module, (_, v) => (typeof v === 'bigint' ? String(v) : v))).toBe(before)
  })
})
