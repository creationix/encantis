// The checks of what a cast promises, in the build of the tests alone (#800):
// a ranged type's limit, and that a number made a plain pointer is not 0.

import { describe, expect, test } from 'bun:test'
import { basename } from 'node:path'
import type * as AST from './ast'
import { type TypeCheckResult, typecheck, typecheckProgram } from './checker'
import { funcToWat, programToWat, programToWatWithTests } from './codegen'
import { parse } from './parser'
import { loadFiles, wasmOfWat } from './test-utils'

// What each test that fails says, each run on an instance of its own: the
// cast's type and place
async function failures(files: Record<string, string>): Promise<Record<string, string>> {
  const { load, path } = await loadFiles(files, { includeTests: true })
  const check = typecheckProgram(load.modules, path, { includeTests: true })
  expect(check.errors).toEqual([])
  const { testExports, testTitles, failureSites, wat } = programToWatWithTests(load.modules, check.results, path)
  const module = new WebAssembly.Module(await wasmOfWat(wat))
  const said: Record<string, string> = {}
  for (const [i, name] of testExports.entries()) {
    let at = 0
    const instance = new WebAssembly.Instance(module, { test: { __assert_fail: (n: number) => { at = n } } })
    try {
      ;(instance.exports[name] as () => void)()
    } catch {
      const site = at < 0 ? failureSites[-at - 1] : undefined
      const line = site && load.modules.get(site.path)?.source.slice(0, site.offset).split('\n').length
      said[testTitles[i]] = site?.cast ? `${site.cast.type} at ${basename(site.path)}:${line}` : 'other'
    }
  }
  return said
}

describe('a cast of a constant to a ranged type', () => {
  const errs = (source: string) => typecheck(parse(source).module!, { source }).errors.map((e) => e.message.replace(/\n.*/s, ''))

  test('is an error where the converted value is not below its limit', () => {
    for (const [cast, type, value] of [['9 as', 'u32#4', 9], ['k as', 'u32#4', 9], ['(9:u32) as', 'u128#4', 9], ['true as', 'u32#1', 1], ['(2 + 3) as', 'u32#4', 5], ['-1 as', 'u32#8', 4294967295], ['7.9 to', 'u32#4', 7]] as const) {
      expect(errs(`def k = 9:u32\nfunc f() -> ${type} => ${cast} ${type}`)).toEqual([`cannot cast ${cast.slice(0, -3)} to ${type}: it is ${value}, not below ${type.split('#')[1]}`])
    }
    expect(errs('func f() -> u32#4 => (4294967299:u64) to u32#4\nfunc g() -> u8#4 => 256 as u8#4\nfunc h() -> u32#4 => 3 as u32#4')).toEqual([])
  })

  test('in a generic is refused where no number makes it right, else in the instances that are wrong', () => {
    const past = 'no value it may have is in the range'
    expect(errs('func f(comptime n: u32) -> u32#n => n as u32#n')).toEqual([`cannot cast n to u32#n: ${past}`])
    expect(errs('func f(comptime n: u32) -> u32#n => (n + 1) as u32#n')).toEqual([`cannot cast (n + 1) to u32#n: ${past}`])
    // (a sum of a variable may wrap into the range)
    expect(errs('func f(comptime n: u32, x: u32) -> u32#4 => (max(x + n, 4294967292) + 4) as u32#4')).toEqual([])
    const generic = 'func f(comptime n: u32) -> u32#n => 5 as u32#n\nfunc g(comptime n: u32) -> u32#n => (n - 1) as u32#n\n'
    expect(errs(generic)).toEqual([])
    expect(errs(`${generic}func use() -> u32 => f(6) + g(3)`)).toEqual([])
    expect(errs(`${generic}func use() -> u32 => f(3)`)).toEqual(['cannot cast 5 to u32#3: it is 5, not below 3, in f(n = 3)'])
  })
})

describe('a cast in a test build', () => {
  test('to a ranged type traps where the converted value is not below its limit', async () => {
    expect(await failures({
      'main.ents': `data table = [10:u32, 20, 30, 40]
func pick(x: u32) -> u32 => table[(
  x
) as u32#4]
func wide(x: u64) -> u32#8 => x to u32#8
func long(x: u64) -> u64#5 => x as u64#5
func narrow(x: u32) -> u8 { let y = x to u8#16  return y + 1 }
func again(x: u64) -> u64 => (x to u32#8) as u64
test "pick" { assert pick(3) == 40 }
test "pick, past" { assert pick(4) != 1 }
test "wide, of the low bits" { assert wide(4294967303) == 7 }
test "wide, past" { assert wide(4294967304) == 8 }
test "long" { assert long(4) == 4 }
test "long, past in the high half" { assert long(4294967296) > 0 }
test "narrow" { assert narrow(256 + 15) == 16 }
test "narrow, past" { assert narrow(16) == 17 }
test "widened as it is cast" { assert again(8) == 8 }
`,
    })).toEqual({
      'pick, past': 'u32#4 at main.ents:4',
      'wide, past': 'u32#8 at main.ents:5',
      'long, past in the high half': 'u64#5 at main.ents:6',
      'narrow, past': 'u8#16 at main.ents:7',
      'widened as it is cast': 'u32#8 at main.ents:8',
    })
  })

  test('to a ranged wide integer compares all of its parts', async () => {
    expect(await failures({
      'main.ents': `func small(x: u128) -> u128#5 => x as u128#5
func big(x: u128) -> u128#36893488147419103232 => x as u128#36893488147419103232
func twice(x: u128) -> u128 => ((x as u128#5) & 7) + (x as u128#5)
test "small" { assert small(4) == 4 && twice(4) == 8 }
test "low part" { assert small(5) > 0 }
test "high part" { assert small(18446744073709551617) > 0 }
test "big" { assert big(36893488147419103231) == 36893488147419103231 }
test "big, past" { assert big(36893488147419103232) > 0 }
`,
    })).toEqual({
      'low part': 'u128#5 at main.ents:1',
      'high part': 'u128#5 at main.ents:1',
      'big, past': 'u128#36893488147419103232 at main.ents:2',
    })
  })

  test('of a number to a plain pointer traps where it is 0', async () => {
    expect(await failures({
      'main.ents': `memory 1
func at(n: u32) -> *u8 => n as *u8
func low(n: u64) -> [*]mut u32 => n to [*]mut u32
func bit(b: bool) -> *u8 => b as *u8
test "at" { assert at(8) as u32 == 8 }
test "at 0" { assert at(0) as u32 == 0 }
test "the low bits are 0" { assert low(4294967296) as u32 == 0 }
test "true" { assert bit(true) as u32 == 1 }
test "false" { assert bit(false) as u32 == 0 }
`,
    })).toEqual({ 'at 0': '*u8 at main.ents:2', 'the low bits are 0': '[*]mut u32 at main.ents:3', false: '*u8 at main.ents:4' })
  })

  test('is checked where it is written, in another module, an instance and an inline function', async () => {
    expect(await failures({
      'lib.ents': `// two lines
// of comments
export inline func low(x: u32) -> u32#4 => x as u32#4
export func at(comptime T: type, n: u32) -> *T => n as *T
`,
      'main.ents': `import "./lib.ents" (
  "low" func low(x: u32) -> u32#4
  "at" func at(comptime T: type, n: u32) -> *T
)
memory 1
func get(comptime n: u32, xs: *[n]u32, i: u32) -> u32 => xs[i as u32#n]
data three = [1:u32, 2, 3]
test "inline" { let x = 4:u32  assert low(x) == 4 }
test "generic" { let x = 0:u32  assert at(u16, x) as u32 == 0 }
test "sized" { assert get(three, 2) == 3 }
test "sized, past" { assert get(three, 3) != 1 }
`,
    })).toEqual({ inline: 'u32#4 at lib.ents:3', generic: '*u16 at lib.ents:4', 'sized, past': 'u32#3 at main.ents:6' })
  })

  test('is named by no text of the program', async () => {
    expect(await failures({ 'main.ents': 'test "calls (call $__cast_x arg)" { assert true }\n' })).toEqual({})
  })

  test('is not checked in any other build', async () => {
    const source = `export memory 1
data table = [10:u32, 20, 30, 40]
export func pick(x: u32) -> u32 => table[x as u32#4]
export func at(n: u32) -> *u8 => n as *u8
`
    const { load, path } = await loadFiles({ 'main.ents': source })
    const { results } = typecheckProgram(load.modules, path, { includeTests: false })
    const module = load.modules.get(path)?.module
    const pick = module?.decls.flatMap((d) => (d.kind === 'ExportDecl' ? [d.item] : [])).find((d) => d.kind === 'FuncDecl')
    const alone = () => funcToWat(pick as AST.FuncDecl, results.get(path) as TypeCheckResult)
    const before = alone()
    await failures({ 'main.ents': `${source}test "t" { let n = 1:u32  assert pick(n) == 20 }` })
    expect(alone()).toBe(before)
    const wat = programToWat(load.modules, results, path)
    expect(wat).not.toContain('__cast')
    expect(wat).not.toContain('unreachable')
  })
})
