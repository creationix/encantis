import { expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { wasmOfSource, wasmOfWat, watOfSource } from './test-utils'

function errors(source: string) {
  const parsed = parse(source)
  expect(parsed.errors).toEqual([])
  if (!parsed.module) throw new Error('missing module')
  return typecheck(parsed.module, { source }).errors
}

test('report a read at the name and a missing result at the exit', () => {
  for (const read of ['x += 1', 'x = x + 1', 'let a = (x:, y: 1)', 'func get() -> u32 => x']) {
    const source = `func f() { let x: u32\n ${read}\n x = 2 }`
    expect(errors(source)).toEqual([{
      offset: source.indexOf(read) + read.lastIndexOf('x'),
      message: "'x' may be unassigned here: assign it on every path before reading it",
    }])
  }
  const source = 'func f(c: bool) -> (a: u32, b: u32) { a = 1\n return when c\n }'
  expect(errors(source).map(e => e.offset)).toEqual([source.indexOf('return'), source.indexOf('}')])
})

test('read on each exit of the block owning the defer, excluding traps', () => {
  const start = 'func note(n: u32) {}\nfunc f(c: bool) { let x: u32\n loop { defer note(x)\n'
  for (const exit of ['return', 'break', 'continue']) {
    const source = start + exit + ' when c\n x = 1\n break } }'
    expect(errors(source).map(e => e.offset)).toEqual([source.indexOf('note(x)') + 5])
  }
  expect(errors(start + 'if c { unreachable }\n x = 1\n break } }')).toEqual([])
  expect(errors('func f() { let x: u32\n defer note(x)\n loop {} }\nfunc note(n: u32) {}')).toEqual([])
})

test('joins include exits in expressions and only breaks of this loop', () => {
  const f = (body: string) => errors(`func f(c: bool) -> u32 { let x: u32\n ${body}\n return x }`)
  expect(f('loop { loop { break }\n x = 7\n break }')).toEqual([])
  expect(f('loop { let y: u32 = if c { break } else { 1 }\n x = y\n break }')[0]?.message).toContain("'x' may be unassigned")
  expect(f('let z = c && if c { x = 1\n true } else { return 3 }')[0]?.message).toContain("'x' may be unassigned")
  expect(f('if c { loop {} } else { x = 5 }')).toEqual([])
  expect(f('x = if c { return 3 } else { 4 }')).toEqual([])
  expect(f('return 3\n x += 1')).toEqual([])
})

test('a known trap ends a path after its operands are read', async () => {
  for (const trap of ['assert false', 'n / 0:u32', 'n %= 0:u32', '(-1.5:f32) to u8']) {
    const source = `export func f(n: u32) -> (x: u32) { if n == 0 { ${trap} } else { x = n } }`
    const wasm = await WebAssembly.instantiate(await wasmOfSource(source), {})
    const f = wasm.instance.exports.f as (n: number) => number
    expect(f(1)).toBe(1)
    expect(() => f(0)).toThrow(WebAssembly.RuntimeError)
  }
  expect(errors('func f() { let x: u32\n x / 0:u32 }')[0]?.message).toContain("'x' may be unassigned")
})

test('a test, an arrow branch and an uninstantiated generic are checked too', () => {
  for (const source of [
    'test "late" { let x: u32\n assert x == 1 }',
    'func f(b: bool) -> u32 => if b { let x: u32\n x } else { 3 }',
    'func f(comptime T: type, v: T) -> (x: T) {}',
  ]) expect(errors(source).map(e => e.message)).toEqual([expect.stringContaining("'x' may be unassigned")])
})

test('a named result and a late let need only the registers of an ordinary local', async () => {
  const late = 'export func f(n: u32) -> u32 { let x: u32\n x = n + 1\n return x }'
  const named = 'export func f(n: u32) -> (x: u32) { x = n + 1 }'
  const ordinary = 'export func f(n: u32) -> u32 { let x = n + 1\n return x }'
  const bytes = await wasmOfSource(ordinary)
  for (const source of [late, named]) expect(await wasmOfSource(source)).toEqual(bytes)
  expect(watOfSource('func f() -> (x: u32) { return 3 }')).not.toContain('(local $x')
})

test('a fresh zero must be stored on every iteration, even after an earlier write', async () => {
  const source = `export func f() -> (total: u32) {
    total = 0
    for i in 4 {
      let x: u32
      x = 0
      x += i
      total += x
    }
  }`
  const wasm = await WebAssembly.instantiate(await wasmOfSource(source), {})
  expect((wasm.instance.exports.f as () => number)()).toBe(6)
})

test('a trapping defer runs after newer defers on each exit', async () => {
  for (const exit of ['3', 'return 3', 'if c { return 3 } else { 4 }', '']) {
    const wasm = await wasmOfSource(`export global seen: u32 = 0
      func note(n: u32) { seen = seen * 10 + n }
      export func f(c: bool) -> u32 => if c {
        defer note(1)
        defer note(1:u32 / 0:u32)
        defer note(2)
        defer note(3)
        ${exit}
      } else { 4 }`)
    const { instance } = await WebAssembly.instantiate(wasm, {})
    const f = instance.exports.f as (c: number) => number
    expect(f(0)).toBe(4)
    expect(() => f(1)).toThrow(WebAssembly.RuntimeError)
    expect((instance.exports.seen as WebAssembly.Global).value).toBe(32)
  }
})

test('a known trap leaves the Wasm of a value branch unchanged', async () => {
  const wasm = await wasmOfSource('export func f(c: bool) -> u32 => if c { assert false 1 } else { 2 }')
  const original = await wasmOfWat(`(module
    (func (export "f") (param i32) (result i32)
      (if (result i32) (local.get 0)
        (then (if (i32.eqz (i32.const 0)) (then (unreachable))) (i32.const 1))
        (else (i32.const 2)))))`)
  expect(wasm).toEqual(original)
})
