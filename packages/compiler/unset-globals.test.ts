// Globals declared with no value (#579): which types may be, what they compile
// to, and the check of each read in the build of the tests.

import { describe, expect, test } from 'bun:test'
import { basename } from 'node:path'
import { typecheck, typecheckProgram } from './checker'
import { programToWat, programToWatWithTests } from './codegen'
import { parse } from './parser'
import { loadFiles, runTestsOfFiles, wasmOfSource, wasmOfWat, watOfSource } from './test-utils'

const errs = (source: string) => typecheck(parse(source).module!, { source }).errors.map((e) => e.message)

const TYPES = `type Rng = (state: u32, next: ?*Rng)
type Heap = (len: u64, items: [*]mut u32, name: []u8)
enum Shape { Dot, At(x: f64), Line(end: *u32, n: u8) }
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
`

// Each type, and one of the same wasm values that has a zero to write
const HELD: [type: string, twin: string][] = [
  ['*mut Rng', '?*mut Rng = none'],
  ['*Rng', '?*Rng = none'],
  ['[*]u8', '?[*]u8 = none'],
  ['[*]mut f64', '?[*]mut f64 = none'],
  ['*[4]u32', '?*[4]u32 = none'],
  ['*mut [2][3]u8', '?*mut [2][3]u8 = none'],
  ['*[!]u8', '?*[!]u8 = none'],
  ['**u8', '?**u8 = none'],
  ['Heap', '(len: u64, items: u32, name: ?[]u8) = (0, 0, none)'],
  ['Vec(u16)', '(ptr: u32, len: u32, cap: u32) = (0, 0, 0)'],
  ['(*u8, f32, f64)', '(u32, f32, f64) = (0, 0.0, 0.0)'],
  ['[3]*u8', '[3]u32 = [0; 3]'],
  ['[2](big: u128, p: [2]*u8)', '[2](big: u128, p: [2]u32) = [(0, [0; 2]); 2]'],
  ['(s: Shape, p: *u8)', '(s: Shape, p: u32) = (Dot, 0)'],
]

describe('a global declared with no value', () => {
  test('is one whose type holds a plain pointer, and starts as zeros alone', async () => {
    for (const [type, twin] of HELD) {
      expect([type, errs(`${TYPES}global g: ${type}`)]).toEqual([type, []])
      const build = (global: string) => wasmOfSource(`${TYPES}memory 1\nexport global g: ${global}\nexport func f() -> u32 => 1`)
      expect([type, await build(type)]).toEqual([type, await build(twin)])
    }
  })

  test('any other takes a value, and the one the error writes is taken', () => {
    for (const type of ['u8', 'i64', 'u256', 'f32', 'bool', '?*u8', '?[*]u8', '[]u8', '[]*u8', '?[]*u8', 'Shape', '(a: u8, b: [2]?*u8, c: []u8)', '[2][3]f64', 'u32#6', '(u8, (f64, bool))']) {
      const [message, ...more] = errs(`${TYPES}global g: ${type}`)
      expect([type, more]).toEqual([type, []])
      const written = /^a global takes a value: (global g: .*) \(only one that holds a plain pointer may be set later\)$/.exec(message)?.[1]
      expect([type, errs(`${TYPES}${written}`)]).toEqual([type, []])
    }
    // Those with no such value are told that one is wanted
    expect(errs('enum F { One(p: *u8) }\nglobal g: F')[0]).toStartWith('a global takes a value: global g: F = v')
    expect(errs('global g: (i32) -> i32')[0]).toStartWith('a global takes a value: global g: (i32) -> i32 = v')
    // and a type that did not resolve has its own error alone
    expect(errs('global g: Nope')).toEqual(["unknown type 'Nope'"])
  })

  test('is no constant for another value to be worked out from', () => {
    const why = ": 'g' has no value until the program sets it"
    expect(errs('global g: *u8\nglobal h: *u8 = g\ndata d: *[1]*u8 = [g]\ndef n = g as u32')).toEqual([
      `global initializer must be a compile-time constant${why}`,
      `data 'd' is laid out at compile time: its values must be constants${why}`,
      `def value must be a compile-time constant${why}`,
    ])
  })

  test('only the build of the tests checks a read', async () => {
    const source = `${TYPES}export global g: Heap\nexport func f() -> u32 => g.items[0]\ntest "t" { assert f() == 0 }`
    const plain = watOfSource(source.slice(0, source.indexOf('test "t"')))
    expect(plain).toContain('(i32.load (global.get $g_items))')
    expect(plain).not.toContain('__assert_fail')
    // and the program's, which encantis wasm and lib build
    const { load, path } = await loadFiles({ 'main.ents': source }, { includeTests: false })
    const program = programToWat(load.modules, typecheckProgram(load.modules, path, { includeTests: false }).results, path)
    expect(program).toContain('(i32.load (global.get $g_items))')
    expect(program).not.toContain('__assert_fail')
    const { wat } = await runTestsOfFiles({ 'main.ents': source })
    expect(wat).toContain('(call $__assert_fail (i32.const -1))')
  })
})

describe('a read of a global before it is set, in a test', () => {
  // The titles of the tests that fail, each run on an instance of its own, and
  // what the build says each is
  const failures = async (files: Record<string, string>): Promise<Record<string, string>> => {
    const { load, path } = await loadFiles(files, { includeTests: true })
    const check = typecheckProgram(load.modules, path, { includeTests: true })
    expect(check.errors).toEqual([])
    const { testExports, testTitles, failureSites, wat } = programToWatWithTests(load.modules, check.results, path)
    const said: Record<string, string> = {}
    let at: number | null = null
    const module = new WebAssembly.Module(await wasmOfWat(wat))
    for (const [i, name] of testExports.entries()) {
      at = null
      const instance = new WebAssembly.Instance(module, { test: { __assert_fail: (n: number) => { at = n } } })
      try {
        ;(instance.exports[name] as () => void)()
      } catch {
        const site = at === null || at >= 0 ? undefined : failureSites[-at - 1]
        const source = site && load.modules.get(site.path)?.source
        said[testTitles[i]] = site && source ? `${site.unset} at ${basename(site.path)}:${source.slice(0, site.offset).split('\n').length}` : 'other'
      }
    }
    return said
  }

  test('traps at the part that is read, by its name', async () => {
    expect(await failures({
      'main.ents': `${TYPES}global gen: *mut Rng
global heap: Heap
global ends: [2]*[1]u32
global both: (s: Shape, p: *[1]u32)
data one: *[1]u32 = [3:u32]
data cells = mut [0:u32; 4]
data own: *mut Rng = mut (7, none)
func same(h: Heap) -> bool => h.len == 0
test "set" { gen = own  assert gen.state == 7 }
test "not set" { assert gen.state == 7 }
test "written through" { gen.state = 1 }
test "compound" { gen.state += 1 }
test "a part that is no pointer" { heap.len += 1  assert heap.len == 1 && heap.name.len == 0 }
test "one that is" { heap.items[0] = 1 }
test "the whole" { let h = heap  assert h.len == 0 }
test "the whole, given" { assert same(heap) }
test "the whole, its pointer set" { heap.items = cells  assert same(heap) }
test "an element" { ends[0] = one  assert ends[0][0] == 3 }
test "the other element" { ends[0] = one  assert ends[1][0] == 3 }
test "the array" { ends[1] = one  let all = ends  assert all[1][0] == 3 }
test "an enum's first variant" { assert if let Dot = both.s { true } else { false } }
test "a variant with no pointer, all zeros" { both.s = At(0.0)  assert if let At(x) = both.s { x == 0.0 } else { false } }
test "a variant with a pointer" { both.s = Line(one, 1)  assert if let Line(end, n) = both.s { end[0] == 3 && n == 1 } else { false } }
`.replace('Line(end: *u32', 'Line(end: *[1]u32'),
    })).toEqual({
      'not set': 'gen at main.ents:14',
      'written through': 'gen at main.ents:15',
      compound: 'gen at main.ents:16',
      'one that is': 'heap.items at main.ents:18',
      'the whole': 'heap.items at main.ents:19',
      'the whole, given': 'heap.items at main.ents:20',
      'the other element': 'ends[1] at main.ents:23',
      'the array': 'ends[0] at main.ents:24',
    })
  })

  test('is not one once an earlier test has set it: the tests share one instance', async () => {
    const { ran, failed } = await runTestsOfFiles({
      'main.ents': `type Rng = (a: u32)
global ready = false
global gen: *mut Rng
data cell: *mut Rng = mut (a: 7)
func next() -> u32 { if !ready { gen = cell  ready = true }  gen.a += 1  return gen.a }
test "first" { assert next() == 8 }
test "second" { assert next() == 9 }
`,
    })
    expect({ ran, failed }).toEqual({ ran: ['first', 'second'], failed: [] })
  })

  test('in an enum whose first variant holds a pointer, at any depth and in a wide slot', async () => {
    expect(await failures({
      'main.ents': `enum In { P(p: *[1]u32), N(n: u32) }
enum Out { One(a: In), Two(w: u64) }
global g: (o: Out, q: *u8)
data one: *[1]u32 = [3:u32]
test "unset" { let o = g.o  assert if let Two(w) = o { w == 0 } else { true } }
test "another of the inner" { g.o = One(N(0))  let o = g.o  assert if let Two(w) = o { false } else { true } }
test "another of the outer" { g.o = Two(0)  let o = g.o  assert if let Two(w) = o { w == 0 } else { false } }
test "set" { g.o = One(P(one))  let o = g.o  assert if let One(i) = o { if let P(p) = i { p[0] == 3 } else { false } } else { false } }
`,
    })).toEqual({ unset: 'g.o at main.ents:5' })
  })

  test('in another module, an inline function and an instance, at their own lines', async () => {
    expect(await failures({
      'lib.ents': `export global gen: *mut u32
export func peek() -> u32 => gen.*

export inline func quick() -> u32 => gen.* + 1
export func add(comptime T: int, x: T) -> u32 {
  return gen.* + (x to u32)
}
`,
      'main.ents': `import "./lib" (
  "gen" global cell: *mut u32
  "peek" func peek() -> u32
  "quick" func quick() -> u32
  "add" func add(comptime T: int, x: T) -> u32
)
data seven = mut 7:u32
test "set" { cell = seven  assert peek() + quick() + add(1:u8) == 23 }
test "func" { assert peek() == 7 }
test "inline" { assert quick() == 8 }
test "instance" { assert add(1:u16) == 8 }
test "imported" { assert cell.* == 7 }
`,
    })).toEqual({ func: 'gen at lib.ents:2', inline: 'gen at lib.ents:4', instance: 'gen at lib.ents:6', imported: 'cell at main.ents:12' })
  })
})

describe('a constant 0 cast to a plain pointer', () => {
  const hint = (type: string) => `a plain pointer is never 0: use ?${type} with none, or a real address such as a data cell`

  test('is refused wherever its value is known', () => {
    for (const value of ['0', '0x0', '(0:u32)', '(0:u64)', '(0x100000000:u64)', '(4 - 2 * 2)', 'zero', '(zero * 8)', 'false']) {
      const op = value.includes(':u64') ? 'to' : 'as'
      const source = (type: string) => `def zero = 0\nfunc f() -> ${type} => ${value} ${op} ${type}`
      for (const type of ['*u8', '*mut u32', '*[4]u8', '*[!]u8']) {
        expect([value, errs(source(type))]).toEqual([value, [`cannot cast ${value} to ${type}: ${hint(type)}`]])
      }
      expect(errs(source('[*]u8'))).toEqual([`cannot cast ${value} to [*]u8: ${hint('[*]u8')} (an empty slice is &[])`])
    }
    expect(errs('data d: *[1]*u8 = [0 as *u8]')).toEqual([`cannot cast 0 to *u8: ${hint('*u8')}`])
    expect(errs('func f(p: *[4]u8) -> *u8 => (p.len - 4) as *u8')).toEqual([`cannot cast (p.len - 4) to *u8: ${hint('*u8')}`])
  })

  test('is said of the instance whose number it is, and of the generic where every number gives it', () => {
    const at = 'func at(comptime n: u32) -> *u8 => n as *u8\n'
    expect(errs(`${at}func f() -> *u8 => at(8)`)).toEqual([])
    expect(errs(`${at}func f() -> *u8 => at(0)`)).toEqual([expect.stringContaining(`cannot cast n to *u8: ${hint('*u8')}, in at(n = 0)`)])
    expect(errs('func at(comptime n: u32) -> *u8 => (n - n) as *u8')).toEqual([`cannot cast (n - n) to *u8: ${hint('*u8')}`])
  })

  test('is not where the number is known only when the program runs, or is not 0', () => {
    expect(errs('func f(n: u32) -> *u8 => n as *u8\nfunc g() -> *u8 { let z = 0  return z as *u8 }\nfunc h() -> *u8 => 1 as *u8')).toEqual([])
  })

  test('for a global, says to leave the value out', () => {
    const said = (type: string) => `a plain pointer is never 0: declare the global with no value, global g: ${type}, and set it before it is read`
    expect(errs('global g: *u8 = 0 as *u8')).toEqual([`cannot cast 0 to *u8: ${said('*u8')}`])
    expect(errs('global g = 0 as [*]u8')).toEqual([`cannot cast 0 to [*]u8: ${said('[*]u8')}`])
    expect(errs('global g: *u8 = 0')).toEqual([`cannot assign int(0) to *u8: ${said('*u8')}`])
    expect(errs('global g: (n: u32, p: *u8) = (1, 0 as *u8)')).toEqual([`cannot cast 0 to *u8: ${said('(n: u32, p: *u8)')}`])
    // not for one that has a value for nothing
    expect(errs('global g: ?*u8 = 0 as *u8')).toEqual([`cannot cast 0 to *u8: ${hint('*u8')}`])
  })
})
