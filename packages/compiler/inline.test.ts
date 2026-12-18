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
import { programToWat } from './codegen'
import { loadModule } from './loader'
import { formatEncantis } from './formatter'
import { buildMeta } from './meta'
import { runTestsOfSource, wasmOfWat, watOfSource } from './test-utils'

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
  const dir = await mkdtemp(join(tmpdir(), 'encantis-inline-'))
  try {
    for (const [name, text] of Object.entries(files)) await writeFile(join(dir, name), text)
    const entry = join(dir, 'main.ents')
    const load = await loadModule(entry)
    expect(load.errors).toEqual([])
    const program = typecheckProgram(load.modules, entry, { includeTests: false })
    expect(program.errors.map((e) => e.message)).toEqual([])
    return programToWat(load.modules, program.results, entry)
  } finally {
    await rm(dir, { recursive: true })
  }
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
  })
})
