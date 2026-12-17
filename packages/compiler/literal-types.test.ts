import { expect, test } from 'bun:test'
import { wasmOfSource, watOfSource } from './test-utils'

async function run(source: string) {
  const { instance } = await WebAssembly.instantiate(await wasmOfSource(source))
  return instance.exports.f as (...args: number[]) => unknown
}

for (const body of [
  '() -> (i32, i32) => (1, 2) as (i32, i32)',
  '() -> [2]i32 => [1, 2] as [2]i32',
  '(p: bool) { let x = if p { 1 } }',
  '(p: bool) { let x = if p { 1 } else {} }',
  '(p: bool) -> (x: i32) { if p { 1 } }',
  '() { defer max(1, 2) }',
  '() { defer abs(-1) }',
  '(p: bool) { for i in (if p { -1 } else { 2 }) + 1 { break } }',
  '(p: bool, x: u32#8) -> u32#8 => if p { x } else { if p { 1 } else { 2 } }',
  '(x: u32#8) -> [2]u32#8 => [x, x]',
  '(x: u32#8) -> [2]u32#8 => [x; 2]',
  '() -> u128 => 1 << 70',
  '(p: bool) -> u128 => (if p { 1 } else { 2 }) << 70',
]) {
  test('validate f' + body, async () => {
    await run('export func f' + body)
  })
}

for (const expr of ['[1, 2][0] ?? 1', 'if let x = [1, 2][0] { x } else { 0 }']) {
  test('concrete binding in ' + expr, async () => {
    const f = await run('export func f() -> i32 => ' + expr)
    expect(f()).toBe(1)
  })
}

for (const t of ['i64', 'f64']) {
  test('widened constant address as ' + t, async () => {
    const f = await run(`global p: ${t} = (8 as *u8) as u32
      export func f() -> ${t} => p`)
    expect(f()).toBe(t === 'i64' ? 8n : 8)
  })
}

for (const expr of ['1.0000000596046448', '(1.0000000596046448)', 'if p { 1.0000000596046448 } else { 1.0000000596046447 }']) {
  test('round once for ' + expr, async () => {
    const f = await run('export func f(p: bool) -> f32 => ' + expr)
    expect(f(1)).toBe(1.0000001192092896)
    if (expr.startsWith('if')) expect(f(0)).toBe(1)
  })
}

for (const expr of ['(1, cstr_len(z)).0', 'if cstr_len(z) > 0 { 1 } else { 1 }']) {
  test('a singleton still runs ' + expr, async () => {
    const f = await run('export func f(z: *[!]u8) -> i32 => ' + expr)
    expect(() => f(65536)).toThrow(WebAssembly.RuntimeError)
  })
}

for (const declaration of ['global xs: [2]f64', 'data xs: *[2]f64']) {
  for (const values of ['[0:u8, 1]', '[1.0:f32, 0.1]']) {
    test(declaration + ' = ' + values, async () => {
      const f = await run(`${declaration} = ${values}
        export func f() -> f64 => xs[1]`)
      expect(f()).toBe(values.includes('u8') ? 1 : Math.fround(0.1))
    })
  }
}

for (const body of [
  'i64 => 5000000000 as i64',
  'i64 => (if p { 5000000000 } else { 1 }) as i64',
  'f64 => ((if p { 5000000000 } else { 7 }) / 2) as f64',
  'i64 => (5000000000 - 5000000000) as i64',
]) {
  test('default before cast in ' + body, () => {
    expect(() => watOfSource('func f(p: bool) -> ' + body)).toThrow("5000000000 doesn't fit i32: write 5000000000:i64")
  })
}

test('a folded quotient still checks its intermediate sum before a cast', () => {
  expect(() => watOfSource('func f() -> f64 => ((2147483647 + 1) / 2) as f64')).toThrow('cannot assign int(2147483648) to i32')
})

test('a typed large literal is converted after its computation', async () => {
  const f = await run('export func f() -> u8 => (~(1 - 18446744073709551615:u64)) as u8')
  expect(f()).toBe(253)
})

test('a cast converts the computed value', async () => {
  const f = await run('export func f(p: bool) -> f64 => ((if p { 5000000000:i64 } else { 7 }) / 2) as f64')
  expect([f(0), f(1)]).toEqual([3, 2500000000])
})

test('written rows widen element by element after agreeing', async () => {
  const f = await run('export func f(a: u8) -> [2][1]i64 => [[a], [1]]')
  expect(f(8)).toEqual([8n, 1n])
})

for (const body of ['() -> (i32, i32) => pick((1, 2), (3, 4))', '(a: u8, b: u16) -> (u16, u8) => pick((b, 1), (a, a))']) {
  test('direct generic argument agreement in ' + body, async () => {
    const f = await run('func pick(comptime T: type, x: T, y: T) -> T => x\nexport func f' + body)
    expect(f(3, 500)).toEqual(body.startsWith('()') ? [1, 2] : [500, 1])
  })
}

for (const [source, reason] of [
  ['func f(p: bool) -> u8 => (if p { 1 } else { 2 }) + (200 + 100 - 200)', '300'],
  ['func f(p: bool) -> u8 => (if p { 300 } else { 300 }) - 100', '300'],
  ['func f(p: bool) -> u8 => (if p { let x = 0\n300 } else { 300 }) - 100', '300'],
  ['func f(x: f32) -> f32 => x / 1.0e-60', 'zero'],
  ['func f(x: f32) { x /= 1.0e-60 }', 'zero'],
  ['func f(x: f32, p: bool) -> f32 => x / (if p { 1.0 } else { 1.0e-60 })', 'zero'],
  ['func d(comptime T: int, x: T, p: bool) -> T => x / (if p { 0 } else { 1 })', 'zero'],
  ['func d(comptime T: float, x: T) -> T => x / 0.0', 'zero'],
  ['func f(a: u8, b: i8) -> [2][1]i16 => [[a], [b]]', 'different types'],
  ['func f(a: u8, b: i8) -> [2](i16, bool) => [(a, true), (b, false)]', 'different types'],
  ['global p = true\nglobal q = if p { 1 } else { 1 }', 'compile-time constant'],
  ['func f() { for i in 3000000000 { break } }', 'i32'],
  ['func f(p: [*]u8) -> [*]u8 => p + 3000000000', 'i32'],
  ["func f(p: bool) -> i32 => if p { unreachable } else { 1 }", "unknown identifier 'unreachable'"],
  ['func f(p: bool) -> i32 => if p { "a" } else { "bc" }', 'branches have different types'],
]) {
  test('reject ' + source, () => expect(() => watOfSource(source)).toThrow(reason))
}

test('string table layout still infers slices', async () => {
  const f = await run('export func f() -> u32 { let xs = ["a", "bc"]\nreturn xs[1].len }')
  expect(f()).toBe(2)
})

for (const body of [
  '() -> i8 => 1 / (0:i8)',
  '(a: u16) -> u16 => a / ((0.25) as u16)',
  '(a: u32) -> u32 { a %= (0:u32)\nreturn a }',
  '() -> u8 => floor(-1.5) as u8',
  '() -> u8 => (-1.5:f32) as u8',
]) {
  test('concrete operands can trap at run time in f' + body, async () => {
    const f = await run('export func f' + body)
    expect(() => f(9)).toThrow(WebAssembly.RuntimeError)
  })
}

test('a concrete float converts the same way with or without a name', async () => {
  const f = await run(`export func f() -> (u8, u8) {
    let v = (300) as f32
    return (((300) as f32) as u8, v as u8)
  }`)
  expect(f()).toEqual([44, 44])
  expect(() => watOfSource('func g() -> u8 => (-1.5) as u8')).toThrow('out of the range of u8')
})

test('concrete float divisors can round to zero', async () => {
  const f = await run('export func f(a: f32) -> f32 => a / (1.0e-60:f32)')
  expect(f(1)).toBe(Infinity)
})

test('concrete shift counts use the same low bits in constants and wasm', async () => {
  const f = await run(`def same = 7:u32 >> (32:u32)
    global top: u32 = 1:u32 << (-1:i32)
    export func f(d: u32) -> (u32, u32, u32, u32) {
      let x = d
      x >>= 33:u32
      return (d >> (32:u32), x, same, top)
    }`)
  expect(f(7)).toEqual([7, 3, 7, -2147483648])
})

test('literal shifts have no machine width', async () => {
  expect((await run('export func f() -> u128 => 1 << 64'))()).toEqual([0n, 1n])
  expect((await run('export func f() -> i32 => (1 >> 127).abs()'))()).toBe(0)
})

for (const pair of ['(a, 2147483648)', '(1, 2147483648)', '((0:i8), 4294967295)']) {
  test('discarded field defaults in ' + pair, () => {
    expect(() => watOfSource(`func f(a: u8) { let v = ${pair}.0 }`)).toThrow("doesn't fit i32")
  })
}

test('array elements agree before widening, tuple fields widen independently', async () => {
  expect(() => watOfSource('func f(a: u8) { let v: [2]i64 = [a, 1000] }')).toThrow('widen a')
  const f = await run(`export func f(a: u8) -> (i64, i64, i64, i64) {
    let v: [2]i64 = [a, 1000:i64]
    let t: (i64, i64) = (a, 1000)
    return (v[0], v[1], t.0, t.1)
  }`)
  expect(f(7)).toEqual([7n, 1000n, 7n, 1000n])
})
