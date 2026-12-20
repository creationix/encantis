// Inline functions (reference 3.5): each call is the body put in at the call.
// The reference's own examples pin what one compiles to and that a call is
// the body written out by hand, to the byte; these pin what they cannot:
// other modules, what is emitted, and the editor's view of one.

import { describe, expect, test } from 'bun:test'
import { mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { parse } from './parser'
import { typecheck, typecheckProgram } from './checker'
import { funcToWat, moduleToWat, programToWat } from './codegen'
import { loadModule } from './loader'
import { formatEncantis } from './formatter'
import { buildMeta } from './meta'
import { runTestsOfSource, wasmOfSource, wasmOfWat, watOfSource } from './test-utils'

function errorsOf(source: string): string[] {
  const parsed = parse(source)
  if (!parsed.module) return parsed.errors.map((e) => e.message)
  return typecheck(parsed.module, { source }).errors.map((e) => e.message)
}

// The functions a module's WAT defines, by name
function funcs(wat: string): string[] {
  return [...wat.matchAll(/^\s*\(func \$([^\s()]+)/gm)].map((m) => m[1])
}

// The WAT of a program of files, by name, from main.ents
async function programWat(files: Record<string, string>): Promise<string> {
  const { errors, wat } = await program(files)
  expect(errors).toEqual([])
  return wat as string
}

// The errors of a program of files, from main.ents, and its WAT if none
async function program(files: Record<string, string>): Promise<{ errors: string[]; wat?: string }> {
  const dir = await mkdtemp(join(tmpdir(), 'encantis-inline-'))
  try {
    for (const [name, text] of Object.entries(files)) await writeFile(join(dir, name), text)
    const entry = join(dir, 'main.ents')
    const load = await loadModule(entry)
    expect(load.errors).toEqual([])
    const checked = typecheckProgram(load.modules, entry, { includeTests: false })
    const errors = checked.errors.map((e) => e.message)
    return errors.length > 0 ? { errors } : { errors, wat: programToWat(load.modules, checked.results, entry) }
  } finally {
    await rm(dir, { recursive: true })
  }
}

// What each export of a module gives, called with no arguments
async function exportsOf(source: string): Promise<Record<string, () => unknown>> {
  const { instance } = await WebAssembly.instantiate(await wasmOfSource(source))
  return instance.exports as Record<string, () => unknown>
}

describe('inline functions', () => {
  test('a call is the body, with no call, and the function emits nothing', () => {
    const wat = watOfSource(`
inline func sq(x: i32) -> i32 => x * x
inline func unused(x: i32) -> i32 => x + 1
export func f(a: i32) -> i32 => sq(a) + sq(a + 1)
`)
    expect(funcs(wat)).toEqual(['f'])
    expect(wat).not.toContain('(call ')
    // each call has its own local for x
    expect(new Set(wat.match(/\$__sq_x_\d+/g)).size).toBe(2)
  })

  test('an instance of an inline generic, and an inline function given at compile time, emit nothing', () => {
    const wat = watOfSource(`
inline func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
inline func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)
inline func inc(x: u32) -> u32 => x + 1
func plain(comptime f: (u32) -> u32, x: u32) -> u32 => f(f(x))
export func a(x: u32, y: u32) -> u32 => larger(x, y) + larger(u32, y, 3)
export func b(x: i64) -> i64 => larger(x, 0)
export func c(x: u32) -> u32 => apply(inc, x) + plain(inc, x)
`)
    // plain<inc> is a function, whose calls of inc are inc's body
    expect(funcs(wat)).toEqual(['plain<inc>', 'a', 'b', 'c'])
    expect(wat.match(/\(call /g)).toHaveLength(1)
  })

  test('an exported inline function is a function for the host, and its calls in the module are its body', async () => {
    const wat = watOfSource(`
export inline func twice(x: u32) -> u32 => x * 2
export func four(x: u32) -> u32 => twice(twice(x))
`)
    expect(funcs(wat)).toEqual(['twice', 'four'])
    expect(wat).not.toContain('(call ')
    expect(wat).toContain('(export "twice" (func $twice))')
    const { instance } = await WebAssembly.instantiate(await wasmOfWat(wat))
    const e = instance.exports as { twice(x: number): number; four(x: number): number }
    expect(e.twice(5)).toBe(10)
    expect(e.four(5)).toBe(20)
  })

  test('returns, named results, defer, do and loops run as in a function', async () => {
    const { ran, failed } = await runTestsOfSource(`
global log: u32 = 0
func note(d: u32) { log = log * 10 + d }

inline func first_even(xs: []u32) -> u32 {
  for x in xs {
    return x when x % 2 == 0
  }
  return 0
}

inline func find(xs: []u32, v: u32) -> (at: u32, found: bool) {
  found = false
  at = 0
  do search {
    for i, x in xs {
      if x == v {
        at = i
        found = true
        break search
      }
    }
  }
}

inline func traced(x: u32) -> u32 {
  defer note(1)
  return x when x > 9
  note(2)
  return x * 2
}

func loops(n: u32) -> u32 {
  let acc: u32 = 0
  for i in n {
    continue when i == 2
    acc += first_even(&[i, i * 2])
    break when acc > 100
  }
  return acc
}

test "control flow in an inline body" {
  assert first_even(&[1, 3, 4, 6]) + first_even(&[1, 3]) == 4
  let (at, found) = find(&[5, 6, 7], 7)
  assert at == 2 && found
  let (_, missing) = find(&[5, 6, 7], 8)
  assert !missing
  assert traced(3) == 6 && log == 21
  assert traced(10) == 10 && log == 211
  assert loops(5) == 12
}
`)
    expect(failed).toEqual([])
    expect(ran).toHaveLength(1)
  })

  test('two calls in one expression, and a call in its own argument, keep their locals apart', async () => {
    const { failed } = await runTestsOfSource(`
inline func mix(a: u32, b: u32) -> u32 {
  let t = a * 3
  return t + b
}

test "locals apart" {
  assert mix(mix(1, 2), mix(3, 4)) == mix(5, 13)
  assert mix(1, 2) * mix(2, 1) == 35
}
`)
    expect(failed).toEqual([])
  })

  test("another module's inline function and inline generic are put in where they are called", async () => {
    const wat = await programWat({
      'lib.ents': `
export inline func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
export inline func twice(x: u32) -> u32 => x * 2
export inline func scale(comptime k: u32, x: u32) -> u32 => x * k
export func plain(x: u32) -> u32 => twice(x)
`,
      'main.ents': `
import "./lib" (
  "larger" func larger(comptime T: ord, a: T, b: T) -> T
  "twice" func twice(x: u32) -> u32
  "scale" func scale(comptime k: u32, x: u32) -> u32
  "plain" func plain(x: u32) -> u32
)
export func a(x: f32, y: f32) -> f32 => larger(x, y)
export func b(x: u32) -> u32 => x.twice() + scale(5, x) + plain(x)
`,
    })
    // lib's plain is a function, with twice put in; nothing else of lib is
    expect(funcs(wat)).toEqual(['a', 'b', 'lib$plain'])
    expect(wat.match(/\(call /g)).toHaveLength(1)
    expect(wat).toContain('(f32.gt (local.get $__larger_a_')
  })

  // #630 review: a call put in is one expression of its results, whatever
  // its body does before them (sets its arguments, calls a function that
  // gives nothing, defers one, returns early), so a value next to it of
  // several values takes none of it, in either order
  test('a call put in is one expression of its values, beside one of several values, in either order', async () => {
    const program = (inline: string) => `
global cur: u32 = 0
global log: u32 = 0
func advance() { cur += 1 }
func note(d: u32) { log = log * 10 + d }
func noop() {}
func word() -> []u8 => "hello"
func pair() -> (i32, i32) => (1, 2)
func big() -> u128 => 50
type Tok = (text: []u8, kind: u32)
${inline}func next() -> u32 {
  advance()
  return cur
}
${inline}func fd() -> i32 {
  defer note(2)
  return 6
}
${inline}func wide() -> u128 {
  note(3)
  return 5
}
${inline}func with_arg(x: u32) -> u32 {
  note(x)
  return x + 1
}
${inline}func many(x: i32) -> (i32, i32) {
  defer noop()
  return (x, 9) when x > 5
  return pair()
}
${inline}func after_call() -> (i32, i32) {
  noop()
  return pair()
}
${inline}func deferred() -> (i32, i32) {
  defer noop()
  return pair()
}
export func a() -> u32 {
  let t = Tok(word(), next())
  let u = (next(), word())
  return t.text.len * 100 + t.kind * 10 + u.0 + u.1.len * 1000
}
export func b() -> i32 {
  let t = (pair(), fd())
  let u = (fd(), pair())
  return t.0.0 * 10000 + t.0.1 * 1000 + t.1 * 100 + u.0 * 10 + u.1.0 + u.1.1
}
export func c() -> u128 {
  let t = (wide(), big())
  let u = (big(), wide())
  return t.0 * 1000 + t.1 * 10 + u.0 * 100000 + u.1
}
export func d() -> u32 {
  let t = (pair(), with_arg(4))
  let u = (with_arg(5), pair())
  return t.1 * 100 + u.0 * 10 + (t.0.0 + u.1.1) as u32
}
export func e() -> i32 {
  let p = deferred()
  let (x, y) = after_call()
  let (m, n) = many(1)
  let (o, q) = many(7)
  let t = (many(8), pair())
  return 10 * p.0 + p.1 + 100 * (10 * x + y) + 10000 * (10 * m + n) + 1000000 * (10 * o + q) + t.0.0 + t.1.1
}
`
    const inline = await exportsOf(program('inline '))
    const called = await exportsOf(program(''))
    // (each module's globals are its own, and each export is called once)
    const names = ['a', 'b', 'c', 'd', 'e']
    const got = names.map((name) => inline[name]())
    expect(got).toEqual(names.map((name) => called[name]()))
    expect([got[0], got[1], got[3], got[4]]).toEqual([5512, 12663, 563, 79121222])
    expect(got[2]).toEqual([5005505n, 0n])
  })

  // Text is split into values only where each part is one value: a call
  // that gives nothing beside one that gives two is two parts, and not the
  // two values. In a body put in, and written in a tuple with no inline.
  test('a part that gives nothing beside one of several values is not taken for a value', async () => {
    const program = (inline: string) => `
global log: u32 = 0
func noop() { log += 1 }
func pair() -> (i32, i32) => (1, 2)
${inline}func f() -> ((), i32) => (noop(), 3)
${inline}func g() -> ((), i32) {
  return (noop(), 4)
}
${inline}func h() -> ((), i32, ()) => (noop(), 5, noop())
export func run() -> i32 {
  let r = (pair(), f())
  return r.0.0 * 100 + r.0.1 * 10 + r.1.1
}
export func back() -> i32 {
  let r = (g(), pair())
  return r.0.1 * 100 + r.1.0 * 10 + r.1.1
}
export func both() -> i32 {
  let r = (pair(), h(), pair(), g())
  return r.0.0 * 10000 + r.1.1 * 1000 + r.2.0 * 100 + r.2.1 * 10 + r.3.1
}
export func written() -> i32 {
  let r = (pair(), (noop(), 3))
  let (a, b) = ((noop(), 7), pair())
  return r.0.0 * 10000 + r.0.1 * 1000 + r.1.1 * 100 + a.1 * 10 + b.1
}
export func counted() -> u32 {
  let r = (f(), pair(), h())
  return log * 10 + r.1.0 as u32
}
`
    const names = ['run', 'back', 'both', 'written', 'counted']
    const inline = await exportsOf(program('inline '))
    const called = await exportsOf(program(''))
    const got = names.map((name) => inline[name]())
    expect(got).toEqual(names.map((name) => called[name]()))
    expect(got).toEqual([123, 412, 15124, 12372, 101])
  })

  // What needs a value's parts and cannot have them takes the values from
  // the stack: a wide count, a wide operand, a slice repeated in an array
  test('a call put in is an operand of wide arithmetic and a repeated element, as a call is', async () => {
    const program = (inline: string) => `
global n: u32 = 0
func tick() { n += 1 }
${inline}func count() -> u128 => 3
${inline}func big() -> u256 {
  tick()
  return 0x10000000000000000000000005
}
${inline}func mid(x: u64) -> u128 => x as u128 * 0x100000001
${inline}func word() -> []u8 => "hello"
${inline}func s() -> []u8 {
  tick()
  return "ab"
}
func low(v: u256) -> u64 => (v & 0xffffffff) as u64 + ((v >> 128) & 0xffff) as u64 * 1000000
export func shl() -> u64 => low(1:u256 << count()) + low(big() << count()) + low(big() << (if n > 0 { count() } else { 1:u128 }))
export func shr(c: i32) -> u64 => low(big() >> count()) + low((if c > 0 { big() } else { 7:u256 }) >>> mid(1))
export func cmp(c: u64) -> u32 {
  let a: u32 = if big() > mid(c) as u256 { 1 } else { 0 }
  let b: u32 = if mid(c) == mid(c + 1) { 10 } else { 0 }
  let d: u32 = if count() < mid(c) { 100 } else { 0 }
  let e: u32 = if big() != big() { 1000 } else { 0 }
  return a + b + d + e
}
export func arith(c: u64) -> u64 => low(big() + mid(c) as u256) + low(big() * mid(c) as u256) + low(~big() & mid(c) as u256) + low(-mid(c) as u256 ^ big() | count() as u256)
export func stored(c: u64) -> u64 {
  let cell: *mut (a: u128, b: u256) = 64 as *mut (a: u128, b: u256)
  cell.a = mid(c)
  cell.b = big() << count()
  return low(cell.a as u256) + low(cell.b)
}
export func rep() -> u32 {
  let a: [][]u8 = &[s(); 2]
  let b = &[word(); 3]
  return a.len * 1000 + b.len * 100 + (a[1] ?? "").len * 10 + (b[2] ?? "").len + n * 10000
}
`
    const calls: [string, unknown[]][] = [['shl', []], ['shr', [1]], ['shr', [0]], ['cmp', [0n]], ['cmp', [5n]], ['arith', [3n]], ['stored', [9n]], ['rep', []]]
    const run = async (source: string) => {
      const exports = (await exportsOf(source)) as Record<string, (...args: unknown[]) => unknown>
      return calls.map(([name, args]) => String(exports[name](...args)))
    }
    const got = await run(program('inline '))
    expect(got).toEqual(await run(program('')))
    expect(got.at(-1)).toBe('' + (2325 + 10000 * Number(BigInt(got.at(-1) as string) / 10000n)))
  })

  test('a call put in that is more than its values is no block in the output, where nothing branches out of it', () => {
    const wat = watOfSource(`
global cur: u32 = 0
func advance() { cur += 1 }
inline func next(by: u32) -> u32 {
  advance()
  return cur + by
}
export func f() -> u32 => next(1) * next(2)
`)
    expect(wat).not.toContain('block')
    expect(wat).not.toContain('splice')
  })

  test('an inline function that calls itself is refused, once for each cycle', () => {
    expect(errorsOf(`
inline func f(x: u32) -> u32 => if x == 0 { 0 } else { f(x - 1) }
inline func g(x: u32) -> u32 => h(x)
inline func h(x: u32) -> u32 => if x > 3 { g(x - 1) } else { x }
inline func apply(comptime k: (u32) -> u32, x: u32) -> u32 => k(x)
inline func loopy(x: u32) -> u32 => apply(loopy, x)
inline func gen(comptime T: int, x: T) -> T => gen(T, x)
func ok(x: u32) -> u32 => if x == 0 { 0 } else { calls_ok(x - 1) }
inline func calls_ok(x: u32) -> u32 => ok(x)
export func a(x: u32) -> u32 => f(x) + g(x) + loopy(x) + gen(x) + calls_ok(x)
`)).toEqual([
      "inline 'f' calls itself: its body would be put in at its own calls without end; declare it without inline",
      "inline 'g' calls itself through 'h': its body would be put in at its own calls without end; declare it without inline",
      "inline 'loopy' calls itself through 'apply': its body would be put in at its own calls without end; declare it without inline",
      "inline 'gen' calls itself: its body would be put in at its own calls without end; declare it without inline",
    ])
  })

  test('a cycle is refused where it is declared: in a generic nothing instantiates, and through another module', async () => {
    expect(errorsOf(`
inline func f(comptime T: type, x: T) -> T => f(T, x)
inline func p(comptime T: int, x: T) -> T => q(T, x)
inline func q(comptime T: int, x: T) -> T => x.p()
inline func ignore(comptime k: (u32) -> u32, x: u32) -> u32 => x
inline func fine(x: u32) -> u32 => ignore(fine, x)
`)).toEqual([
      "inline 'f' calls itself: its body would be put in at its own calls without end; declare it without inline",
      "inline 'p' calls itself through 'q': its body would be put in at its own calls without end; declare it without inline",
    ])
    const { errors } = await program({
      'lib.ents': 'export inline func apply(comptime f: () -> ()) { f() }\n',
      'main.ents': 'import "./lib" ( "apply" func apply(comptime f: () -> ()) )\nexport inline func rec() { apply(rec) }\n',
    })
    expect(errors).toEqual(["inline 'rec' calls itself through 'apply': its body would be put in at its own calls without end; declare it without inline"])
  })

  test('a function an argument\'s type carries is given to its parameter, and a given function only to the parameter it fills', () => {
    expect(errorsOf(`
func Set(comptime K: type, comptime hash: (K) -> u32) -> type => (n: u32)
inline func look(comptime K: type, comptime hash: (K) -> u32, s: *Set(K, hash), k: K) -> u32 => hash(k) + s.n
data s0: *mut Set(u32, h) = mut (n: 5)
inline func h(k: u32) -> u32 => if k == 0 { 1 } else { look(s0, k - 1) }
export func run(v: u32) -> u32 => h(v & 3)
`)).toEqual(["inline 'h' calls itself through 'look': its body would be put in at its own calls without end; declare it without inline"])
    // pick never calls g: h given as g is no call of h, in any form
    expect(errorsOf(`
inline func pick(comptime T: type, comptime f: (T) -> T, comptime g: (T) -> T, x: T) -> T => f(x)
func inc(x: u32) -> u32 => x + 1
inline func h(x: u32) -> u32 => pick(inc, h, x)
inline func h2(x: u32) -> u32 => x.pick(inc, h2)
inline func h3(x: u32) -> u32 => pick(u32, inc, h3, x)
inline func g(comptime T: int, x: u32) -> u32 => pick(inc, g_f, x)
inline func g_f(x: u32) -> u32 => g(u32, x)
inline func bad(x: u32) -> u32 => pick(bad, inc, x)
export func run(v: u32) -> u32 => h(v) + h2(v) + h3(v) + bad(v) + g(u32, v)
`)).toEqual(["inline 'bad' calls itself through 'pick': its body would be put in at its own calls without end; declare it without inline"])
  })

  // The calls are those the checker recorded, in the module each function
  // is declared in: what codegen puts in
  test('a cycle is one of the calls made: a function given is the one of its module, also through a wrapper', async () => {
    // other is alib's h, an ordinary function, and not main's h
    const files = (inline: string) => ({
      'alib.ents': 'export func h() -> u32 => 8\n',
      'main.ents': `
import "./alib" ( "h" func other() -> u32 )
${inline}func call(comptime k: () -> u32) -> u32 => k()
export ${inline}func h() -> u32 => call(other)
`,
    })
    const wat = await programWat(files('inline '))
    const run = async (text: string) => ((await WebAssembly.instantiate(await wasmOfWat(text))).instance.exports.h as () => number)()
    expect(await run(wat)).toBe(8)
    expect(await run(await programWat(files('')))).toBe(8)
    // h is given through the type of wrap's argument to call, which calls it
    expect(errorsOf(`
func Box(comptime T: type, comptime f: () -> u32) -> type => (v: T)
inline func call(comptime T: type, comptime f: () -> u32, b: Box(T, f)) -> u32 => f()
inline func wrap(comptime n: u32) -> u32 => call(Box(u32, h)(n))
export inline func h() -> u32 => wrap(0)
`)).toEqual(["inline 'h' calls itself through 'wrap', 'call': its body would be put in at its own calls without end; declare it without inline"])
    // two instances of one generic are two bodies: a calls b through call, and b calls c through it
    expect(errorsOf(`
inline func call(comptime k: () -> u32) -> u32 => k()
func c() -> u32 => 1
inline func b() -> u32 => call(c)
export inline func a() -> u32 => call(b)
`)).toEqual([])
  })

  test('an inline function nothing puts in emits nothing: no nested function, no data, no memory', async () => {
    const wat = watOfSource(`
inline func dead() -> []u8 => "dead"
inline func outer() -> []u8 {
  func inner() -> []u8 => "inner"
  return inner()
}
inline func used() -> []u8 {
  func inner() -> []u8 => "used"
  return inner()
}
export func live() -> u32 => 1
`)
    expect(funcs(wat)).toEqual(['live'])
    expect(wat).not.toContain('memory')
    expect(wat).not.toContain('data')
    // one that is put in keeps its own
    const with_used = watOfSource('inline func used() -> []u8 {\n  func inner() -> []u8 => "used"\n  return inner()\n}\ninline func dead() -> []u8 => "dead"\nexport func live() -> u32 => used().len\n')
    expect(funcs(with_used)).toEqual(['live', 'used.inner'])
    expect(with_used).toContain('"used"')
    expect(with_used).not.toContain('"dead"')
  })

  test('an instance only the body of an inline function nothing puts in asks for is not in the build', async () => {
    const source = `
func make(comptime T: type) -> []u8 => "dead"
func deep(comptime T: type) -> []u8 => "deeper"
func other(comptime T: type) -> []u8 => "live"
func both(comptime T: type) -> []u8 => "both"
inline func through(comptime T: type) -> []u8 => deep(T)
inline func dead() -> []u8 => make(u32)
inline func dead2() -> u32 => through(u32).len + both(u32).len
inline func used() -> u32 => other(u32).len + both(u32).len
export func run() -> u32 => used()
`
    const wat = watOfSource(source)
    expect(funcs(wat)).toEqual(['other<u32>', 'both<u32>', 'run'])
    expect(wat).not.toContain('dead')
    expect(wat).not.toContain('deeper')
    expect((await exportsOf(source)).run()).toBe(8)
    // in a program of modules too, where the inline function is another module's
    const program = await programWat({
      'lib.ents': 'func make(comptime T: type) -> []u8 => "dead"\nfunc other(comptime T: type) -> []u8 => "live"\nexport inline func dead() -> []u8 => make(u32)\nexport inline func used() -> []u8 => other(u32)\n',
      'main.ents': 'import "./lib" ( "used" func used() -> []u8  "dead" func dead() -> []u8 )\nexport func run() -> u32 => used().len\n',
    })
    expect(funcs(program)).toEqual(['run', 'lib$other<u32>'])
    expect(program).not.toContain('dead')
  })

  test('a function in a type an instance is given leads to no call of the instance', async () => {
    const set = 'func Set(comptime K: type, comptime hash: (K) -> u32) -> type => (key: K)\nfunc hash(x: u32) -> u32 => x\n'
    // main's call of tagged, reached through hash from size's instance, is main's
    const wat = await programWat({
      'lib.ents': `
func count(x: u32, s: []u8) -> u32 => x + s.len
func same(comptime T: type, x: T) -> T => x
export func size(comptime T: type) -> u32 => sizeof(T)
export inline func tagged(x: u32) -> u32 => count(same(x), "tag")
`,
      'main.ents': `
import "./lib" ( "size" func size(comptime T: type) -> u32  "tagged" func put(x: u32) -> u32 )
${set}export func run() -> u32 => size(Set(u32, hash)) + put(1)
`,
    })
    const { instance } = await WebAssembly.instantiate(await wasmOfWat(wat))
    expect((instance.exports.run as () => unknown)()).toBe(8)
    // and an inline instance's body is looked through for its own calls alone
    const source = `${set}inline func size(comptime T: type) -> u32 => sizeof(T)
inline func of(x: u32) -> u32 => size(Set(u32, hash)) + x
export func run() -> u32 => of(2)
`
    expect((await exportsOf(source)).run()).toBe(6)
  })

  test("an inline function a test imports is put in the test, with its data and the functions its body declares", async () => {
    for (const inline of ['inline ', '']) {
      const lib = `
func helper(x: u8) -> u8 => x + 1
export ${inline}func a() -> u8 => "A"[0]
export ${inline}func b() -> u8 {
  func inner(x: u8) -> u8 => x + 2
  return inner(helper("B"[0]))
}
export ${inline}func c() -> u8 => "C"[0]
`
      const ran = await runTestsOfSource(`
test "read" {
  import "./qlib" ( "a" func a() -> u8  "b" func b() -> u8 )
  assert a() == 65
  assert b() == 69
}
test "group" {
  import "./qlib" ( "c" func see() -> u8 )
  test "in a group" {
    import "./qlib" ( "a" func first() -> u8 )
    assert see() == 67
    assert first() == 65
  }
}
`, { 'qlib.ents': lib })
      expect(ran).toEqual({ ran: ['read', 'group > in a group'], failed: [] })
    }
  })

  test("each compilation puts in its own module's inline functions", () => {
    const compile = (source: string) => {
      const module = parse(source).module as NonNullable<ReturnType<typeof parse>['module']>
      return { module, checked: typecheck(module, { source }) }
    }
    const a = compile('inline func f() -> i32 => 1\nexport func g() -> i32 => f()\n')
    const b = compile('inline func f() -> i32 => 99\nexport func g() -> i32 => f()\n')
    expect(moduleToWat(b.module, b.checked)).toContain('(i32.const 99)')
    const g = a.module.decls.find((d) => d.kind === 'ExportDecl') as { item: Parameters<typeof funcToWat>[0] }
    const wat = funcToWat(g.item, a.checked)
    expect(wat).toContain('(i32.const 1)')
    expect(wat).not.toContain('99')
  })

  test("the body's locals lie with the caller's of their type, as lets written at the call would", async () => {
    const inline = await wasmOfSource(`
inline func f(x: i32) -> f64 => x to f64
export func g(a: i32) -> f64 {
  let b = a + 1
  let y = f(b)
  return y
}
`)
    const byHand = await wasmOfSource(`
export func g(a: i32) -> f64 {
  let b = a + 1
  let x = b
  let y = x to f64
  return y
}
`)
    expect(inline).toEqual(byHand)
  })

  test('inline is declared at module level, and is a keyword', () => {
    expect(errorsOf('func f() -> u32 {\n  inline func g() -> u32 => 1\n  return g()\n}\n')).toEqual([
      'an inline function is declared at module level, not inside a function',
    ])
    expect(errorsOf('test "t" {\n  inline func g() -> u32 => 1\n  assert g() == 1\n}\n')).toEqual([
      'an inline function is declared at module level, not inside a test',
    ])
    expect(errorsOf('func f() -> u32 {\n  let inline = 3\n  return inline\n}\n').join('\n')).toContain("'inline' is a keyword: choose another name")
  })

  test('the formatter keeps inline, and the editor says it', () => {
    const source = 'inline   func sq(x: i32) -> i32 => x * x\nexport func f(a: i32) -> i32 => sq(a)\n'
    expect(formatEncantis(source)).toStartWith('inline func sq(x: i32) -> i32 => x * x\n')
    const parsed = parse(source)
    const meta = buildMeta(parsed.module!, source)
    expect(meta.symbols.find((s) => s.name === 'sq')?.inline).toBe(true)
    expect(meta.symbols.find((s) => s.name === 'f')?.inline).toBeUndefined()
    // A comment that says func is no keyword
    const commented = 'inline /* func */ func sq(x: i32) -> i32 => x\nexport func g() -> i32 => sq(1)\n'
    const sq = buildMeta(parse(commented).module!, commented).symbols.find((s) => s.name === 'sq')
    expect(sq?.def).toBe(`0:${commented.indexOf('sq(')}`)
    expect(sq?.refs).toEqual([`1:${commented.split('\n')[1].indexOf('sq(')}`])
  })
})
