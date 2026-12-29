import { expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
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
  '(p: bool) -> i32 { if p { 1 }\nreturn 0 }',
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

test('a constant address widens to i64', async () => {
  const f = await run(`global p: i64 = (8 as *u8) as u32
    export func f() -> i64 => p`)
  expect(f()).toBe(8n)
})

test('a constant address needs a cast to f64', () => {
  expect(() => watOfSource('global p: f64 = (8 as *u8) as u32')).toThrow('an integer never becomes a float implicitly')
})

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
  for (const values of ['[(0:u8) to f64, 1.0]', '[1.0:f32, 0.1]']) {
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
  'f64 => ((if p { 5000000000 } else { 7 }) / 2) to f64',
  'i64 => (5000000000 - 5000000000) as i64',
]) {
  test('default before cast in ' + body, () => {
    expect(() => watOfSource('func f(p: bool) -> ' + body)).toThrow(`5000000000 doesn't fit i32: write ${/ [/-] /.test(body) ? 'a type on the literals it is computed from' : '5000000000:i64'}`)
  })
}

test('a folded quotient still checks its intermediate sum before a cast', () => {
  expect(() => watOfSource('func f() -> f64 => ((2147483647 + 1) / 2) to f64')).toThrow('cannot assign int(2147483648) to i32')
})

test('a typed large literal is converted after its computation', async () => {
  const f = await run('export func f() -> u8 => (~(18446744073709551615:u64 - 2)) to u8')
  expect(f()).toBe(2)
})

test('a cast converts the computed value', async () => {
  const f = await run('export func f(p: bool) -> f64 => ((if p { 5000000000:i64 } else { 7 }) / 2) to f64')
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
  ["func f(p: bool) -> i32 => if p { missing } else { 1 }", "unknown identifier 'missing'"],
  ['func f(p: bool) -> i32 => if p { "a" } else { "bc" }', 'branches have different types'],
]) {
  test('reject ' + source, () => expect(() => watOfSource(source)).toThrow(reason))
}

test('unreachable traps unless bound as a name', async () => {
  const f = await run('export func f(p: bool) -> i32 => if p { unreachable } else { 1 }')
  expect(f(0)).toBe(1)
  expect(() => f(1)).toThrow(WebAssembly.RuntimeError)
  const g = await run('export func f(unreachable: u32) -> u32 { unreachable\n return unreachable }')
  expect(g(5)).toBe(5)
})

test('string table layout still infers slices', async () => {
  const f = await run('export func f() -> u32 { let xs = ["a", "bc"]\nreturn xs[1].len }')
  expect(f()).toBe(2)
})

for (const body of [
  '() -> i8 => 1 / (0:i8)',
  '(a: u16) -> u16 => a / ((0.25) to u16)',
  '(a: u32) -> u32 { a %= (0:u32)\nreturn a }',
  '() -> u8 => floor(-1.5) to u8',
  '() -> u8 => (-1.5:f32) to u8',
]) {
  test('concrete operands can trap at run time in f' + body, async () => {
    const f = await run('export func f' + body)
    expect(() => f(9)).toThrow(WebAssembly.RuntimeError)
  })
}

test('a concrete float converts the same way with or without a name', async () => {
  const f = await run(`export func f() -> (u8, u8) {
    let v = (300) to f32
    return (((300) to f32) to u8, v to u8)
  }`)
  expect(f()).toEqual([44, 44])
  expect(() => watOfSource('func g() -> u8 => (-1.5) to u8')).toThrow('out of the range of u8')
})

test('concrete float divisors can round to zero', async () => {
  const f = await run('export func f(a: f32) -> f32 => a / (1.0e-60:f32)')
  expect(f(1)).toBe(Infinity)
})

test('a shift count known only at run time is taken by its low bits', async () => {
  const f = await run(`def seven = 7:u32 >> (0:u32)
    global top: u32 = 1:u32 << (31:i32)
    export func f(d: u32, n: u32) -> (u32, u32, u32, u32) {
      let x = d
      x >>= n + 1
      return (d >> n, x, seven, top)
    }`)
  expect(f(7, 32)).toEqual([7, 3, 7, -2147483648])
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

const counter = `global calls = 0
func tick() -> bool { calls += 1
  return true }`

for (const [body, args, result] of [
  ['(a:u8) -> [1][1]i64 => [([a])]', [7], 7n],
  ['(a:u8) -> [1]i64 => ([a],0).0', [7], 7n],
  ['() -> u8 { let v: [2]*[1]u8 = ["a","b"]\nreturn v[1][0] }', [], 98],
  ['() -> u8 { let v: (*[1]u8,i32) = ("a",0)\nreturn v.0[0] }', [], 97],
  ['() -> u32 => (["abc","d"][0] ?? "x").len', [], 3],
  ['() -> u32 => if let x = [1:u32,2][0] { x } else { 0 }', [], 1],
  ['(p:bool) -> [0]i32 => if p {[]} else {[]}', [0], undefined],
  ['(p:bool,q:bool) -> [1]i64 => if p {[1]} else {if q {[2]} else {[3]}}', [0,1], 2n],
  ['(p:bool,q:bool) -> (i64,i64) => if p {(1,2)} else {if q {(3,4)} else {(5,6)}}', [0,0], [5n,6n]],
  ['(p:bool) -> (i32,?*u8) => if p {(1:i32,none)} else {(2:i32,none)}', [0], [2,0]],
  ['(x:u32#8,y:u32#16) -> [2]u32#16 => [x,y]', [7,14], [7,14]],
  ['(x:u32#8) -> [2]u32#8 => [x,1]', [7], [7,1]],
  ['(p:bool) -> f32 => if p {3.4028235677973366e38} else {0.0}', [1], 3.4028234663852886e38],
  ['(p:bool) -> i32 => (if p {1} else {1}) >> 32', [1], 0],
  ['(p:bool) -> i32 => 5 / (if p {return 2\n0} else {1})', [1], 2],
] as const) {
  test('compositional inference in f' + body, async () => {
    const f = await run('export func f' + body)
    expect(f(...args)).toEqual(result)
  })
}

for (const elements of ['[(y:3,x:4),a][0]', '[a,(y:3,x:4)][1]']) {
  test('the concrete struct supplies layout in ' + elements, async () => {
    const f = await run('type R = (x:u8,y:u16)\nexport func f(a:R) -> u8 => ' + elements + '.x')
    expect(f(8, 9)).toBe(4)
  })
}

for (const fields of ['(a,b)', '(b,a)']) {
  test('generic agreement through ' + fields, async () => {
    const f = await run(`func g(comptime T:type, x:T, v:(T,T)) -> T => x
      export func f(a:u8,b:u16) -> u16 => g(b,${fields})`)
    expect(f(7, 500)).toBe(500)
  })
}

test('agreement preserves a range behind an alias', async () => {
  const f = await run('type R = u32#8\nexport func f(p:bool,x:R) -> R => if p {x} else {x}')
  expect(f(1, 7)).toBe(7)
})

test('an array length evaluates the receiver', async () => {
  const f = await run(`${counter}
    export func f() -> i32 { let n = (if tick() {[1]} else {[2]}).len
      return calls }`)
  expect(f()).toBe(1)
})

for (const [source, reason] of [
  [counter + '\nglobal n = (if tick() {[1]} else {[2]}).len', 'compile-time constant'],
  ['func g(comptime T:float,x:T) -> T => x + (1.0 / 3.0)', 'not exactly representable'],
  ['func f() -> i32 => 1 << 9999999999', 'fit i32'],
  ['func f(k:u32) -> i32 => match k { 0 => 1\n_ => 2 }', 'match was removed'],
]) {
  test('diagnose ' + source, () => expect(() => watOfSource(source)).toThrow(reason))
}

test('exact right shifts preserve sign and evaluate both operands once', async () => {
  const f = await run(`${counter}
    export func f() -> (i32, i32, i32, i32) {
      let n = (if tick() { -3 } else { 3 }) >> (if tick() { 32 } else { 1 })
      return (1 >> 32, n, calls, 1 >> (if tick() { 0 } else { 32 }))
    }`)
  expect(f()).toEqual([0, -1, 2, 1])
})

test('a literal shift can use the full width of u512', async () => {
  const f = await run('export func f() -> u512 { let x: u512 = 1 << 300\nreturn x }')
  expect(f()).toEqual([0n, 0n, 0n, 0n, 1n << 44n, 0n, 0n, 0n])
})

test('an exact shift past 128 bits gives zero for an unsigned operand', async () => {
  const f = await run('export func f(p: bool) -> u128 => (if p { 1 } else { 2 }) >> 128')
  expect(f(1)).toEqual([0n, 0n])
})

test('a repeat length evaluates every element', async () => {
  const f = await run(`${counter}
    export func f() -> i32 { let n = [tick(); 3].len
      return calls }`)
  expect(f()).toBe(3)
})

test('an empty row can take its element type from a peer', async () => {
  const f = await run('export func f(a: [0]f64) -> u32 { let rows = [[], a]\nreturn rows.len }')
  expect(f()).toBe(2)
})

for (const [source, reason] of [
  ['func f(a:u8) -> [2](i64,?*u8) => [(a,none),(1000,none)]', 'cannot assign int(1000) to u8'],
  ['func f(p:bool) -> i32 => if p {return 2\n2147483648} else {1}', 'fit i32'],
  ['func f(p:bool) -> f32 => if p {3.4028235677973366e38} else {3.4028235677973367e38}', 'to f32'],
  ['func f() -> u128 => 1 << 128', 'to u128'],
  ['func f() -> u512 => 1 << 600', 'integer literal outside'],
  ['func f() -> i32 => 1 << 2147483647', 'integer literal outside'],
  [`func f() -> u512 => ${1n << 512n} - 1`, 'integer literal outside'],
  [`func f() -> i32 => (-${(1n << 511n) + 1n}) >> 511`, 'integer literal outside'],
]) {
  test('reject ' + source, () => expect(() => watOfSource(source)).toThrow(reason))
}

for (const [source, args, expected] of [
  ['data a=[1]\ndata x:*[2]i64=[a as u32,123]\nexport func f()->i64=>x[1]', [], 123n],
  ['data a @ 128 = [1]\nglobal x:i64=(a,0).0 as u32\nexport func f()->i64=>x', [], 128n],
  ['data a=[1]\ndata x:*[2]u32=[a as u32,123]\nexport func f()->f64=>x[1] to f64', [], 123],
  ['data a @ 128 = [1]\nglobal x:u32=(a,0).0 as u32\nexport func f()->f64=>x to f64', [], 128],
  ['export func f()->i32=>(&[1])[0]', [], 1],
  ['export func f(p:bool)->i32 {let x=if p {&[1]} else {&[2]}\nreturn x[0]}', [0], 2],
  ['export func f(p:bool)->i64 {let v:(*i64,i32)=(&3000000000,0)\nlet w=if p {v.0} else {&3000000001}\nreturn w.*}', [0], 3000000001n],
  ['export func f(p:bool)->u8{let s:[]u8=(if p {[("a",1)]}else{[("bc",2)]})[0].0\nreturn s[1] ?? 0}', [0], 99],
  ['export func f(p:bool)->i32 => if p {loop {loop {break}\nreturn 4}\n0} else {3}', [1], 4],
  ['export func f() -> i32 {loop {(if true {break})}\nreturn 7}', [], 7],
  ['export func f() -> i32 {loop {let x = 1 + if true {break} else {2}}\nreturn 7}', [], 7],
  ['export func f(p:bool,q:bool) -> i32 => if p {if q {return 2} else {return 3}\nlet k=1} else {1}', [1,0], 3],
  ['export func f(p:bool)->i32{let v:([]i32,i32)=if p {let x=2\n(&[x],1)} else {(&[1],2)}\nreturn (v.0[0] ?? 0) + v.1}', [1], 3],
  ['func pair() -> (*i64,i32) => (&3000000000,0)\nexport func f()->i64=>pair().0.*', [], 3000000000n],
  ['func g(comptime T:type,x:T,v:[]T)->T=>x\nexport func f()->i64=>g(1:i64,&[2])', [], 1n],
  ['func g(comptime T:int,x:T,y:T)->T=>x+y\nexport func f(a:u8#256,b:u8)->u8=>g(a,b)', [3,4], 7],
  ['func g(comptime T:int,x:T,y:T)->T=>x+y\nexport func f(a:u8#256,b:u8)->u8=>g(b,a)', [3,4], 7],
  ['func g(comptime T:type,x:T,v:[]T)->T=>v[0] ?? x\nexport func f()->i64=>g(1:i64,&[2])', [], 2n],
  ['export func f(p:bool) -> u8 {return 1\nreturn 2}', [1], 1],
  ['type R=(x:u8,y:u16)\nexport func f(a:R)->u8=>[a,(4,3)][1].x', [5,6], 4],
  ['export func f()->u32=>[(x:1:u8,y:2:u16),(y:3,x:4)][1].x', [], 4],
  ['type R=(x:i32,y:i32)\nexport func f(a:R)->i32=>[[a],[(y:3:i32,x:4:i32)]][1][0].x', [5,6], 4],
  ['func pair(p:bool) -> ([]u8,i32) => if p {("a",1)} else {("bc",2)}\nexport func f(p:bool)->u8=>pair(p).0[0] ?? 0', [1], 97],
  ['export func f()->i64{let a:i64=0\nlet b:i64=0\n(a,b)=[(1,2)][0]\nreturn b}', [], 2n],
] as const) {
  test('recorded layouts and control flow in ' + source, async () => {
    const f = await run(source)
    expect(f(...args)).toEqual(expected)
  })
}

test('a known length preserves traps in its receiver under a builtin', async () => {
  const f = await run('export func f() -> u32 => max([1/(0:i32)].len,1)')
  expect(() => f()).toThrow(WebAssembly.RuntimeError)
})

for (const [source, reason] of [
  ['global x=1\nglobal n=[x].len', 'compile-time constant'],
  ['global x=[1]\nglobal n=x[0]', 'compile-time constant'],
  ['export func f() -> i32 => [2;(1,2147483648).0][0]', 'fit i32'],
  ['export func f()->u32=>sizeof([(-9223372036854775809 * 0)+1]u8)', 'integer literal outside'],
  ...['~a', '-a', 'a << 1'].map(op => ['func f(a:u32#8)->u32#8=>' + op, 'cannot assign u32 to u32#8']),
]) {
  test('check ' + source, () => expect(() => watOfSource(source)).toThrow(reason))
}

test('the length of a global is a constant, as nothing of the global is read', () => {
  expect(watOfSource('global x=[1]\nglobal n=x.len')).toContain('(global $n (mut i32) (i32.const 1))')
})

test('a range fill supplies the layout of an addressed cell', () => {
  expect(() => watOfSource('func fill(x:*mut [2]*i64) { x[..] = &3000000000 }')).not.toThrow()
})

test('depth 30 addressed tuples are checked once', () => {
  const depth = 30
  const source = 'func deep(x:u32)->u32 { let p = ' + '&(x, '.repeat(depth) + '0:u32' + ')'.repeat(depth) + '\nreturn p.1.*.1.*.0 }'
  const module = parse(source).module!
  const start = performance.now()
  expect(typecheck(module).errors).toEqual([])
  expect(performance.now() - start).toBeLessThan(1000)
})

test('inferred int uses the base integer type of ranged arguments', async () => {
  const f = await run(`
    func twice(comptime T: int, v: T) -> T => v + v
    export func f(a: u8) -> (u8, u8, u8) {
      let r: u8#128 = a >> 1
      return (twice(a % 8), twice(a >> 1), twice(r))
    }
  `)
  expect(f(255)).toEqual([14, 254, 254])
})

test('inference drops the agreed range and an explicit type argument keeps it', () => {
  const wat = watOfSource(`
    func keep(comptime T: type, v: T) -> T => v
    func inferred(a: u8#8) -> u8 => keep(a)
    func written(a: u8#8) -> u8#8 => keep(u8#8, a)
  `)
  expect(wat).toContain('call $keep<u8>')
  expect(wat).toContain('call $keep<u8#8>')
})

for (const value of ['a', '3']) {
  test(`a parenthesised branch preserves nested tuple layout with ${value === 'a' ? 'mixed' : 'literal'} fields`, async () => {
    const f = await run(`
      export func f(p: u8, a: u8) -> u8 {
        let v: ((u8, u8, u8), u8) = if p > 7 {
          (if p != 100 { ((${value}, ${value}, 1), ${value}) } else { ((${value}, ${value}, 2), ${value}) })
        } else { ((${value}, ${value}, ${value}), ${value}) }
        return v.0.2
      }
    `)
    expect([f(8, 42), f(100, 42), f(7, 42)]).toEqual([1, 2, value === 'a' ? 42 : 3])
  })
}

// A range is a fact about a value: members keep it only when one member's
// range holds the others, and otherwise agree on their base types.
for (const [body, args, want] of [
  ['(x: u8, d: u32) -> u32 => if 1 < d { x } else { d }', [200, 5], 200],
  ['(x: u8, d: u32) -> u32 => if 1 < d { x } else { d }', [200, 1], 1],
  ['(p: u8, d: u32) -> u32 => if p > 1 { d % 8 } else { 9 }', [0, 12], 9],
  ['(p: u8, d: u32) -> u32 => if p > 1 { d % 8 } else { 9 }', [2, 12], 4],
  ['(d: u32, x: u8) -> u32 => max(d % 8, x)', [15, 3], 7],
  ['(p: bool, a: u8, d: u32) -> u32 { let v = if p { a } else { d & 1 }\nreturn v }', [0, 7, 3], 1],
] as const) {
  test(`ranges agree on their base types: f${body} (${args})`, async () => {
    const f = await run('export func f' + body)
    expect(f(...args)).toBe(want)
  })
}

test('a member range that holds the others is kept', () => {
  for (const body of ['(a: u32#8, b: u8, p: bool) -> u32 => if p { a } else { b }', '(x: u32#8, y: u32#16) -> [2]u32#16 => [x, y]', '(x: u32#8) -> [2]u32#8 => [x, 1]', '(x: u32#8) -> [2]u32 => [x, 8]']) {
    expect(typecheck(parse('export func f' + body).module!).errors).toEqual([])
  }
  const errors = typecheck(parse('export func f(x: u32#8) -> [2]u32#8 => [x, 8]').module!).errors.map(e => e.message)
  expect(errors).toEqual(['cannot assign u32#9 to u32#8: 8 does not fit'])
})

// A constant expression of literals is a literal under &: `&(1 << 40)` is
// `&1099511627776`, its cell taking the pointee type the number would.
for (const [body, want] of [
  ['() -> u64 { let p: *u64 = &(1 << 40)\nreturn p.* }', 1099511627776n],
  ['() -> u64 { let p: *u64 = &((1 << 40):u64)\nreturn p.* }', 1099511627776n],
  ['() -> i32 { let p: *i32 = &(-(2 * 3))\nreturn p.* }', -6],
  ['() -> u64 { let v: (*u64, i32) = (&(1 << 40), 0)\nreturn v.0.* }', 1099511627776n],
  ['() -> i32 { let p = &(2 * 3)\nreturn p.* }', 6],
  ['() -> i32 { let p = &(-5)\nreturn p.* }', -5],
] as const) {
  test(`a constant expression is laid out under &: f${body}`, async () => {
    const f = await run('export func f' + body)
    expect(f()).toBe(want)
  })
}

test('a constant expression under & with nothing to meet is an i32', () => {
  expect(() => watOfSource('func f() { let p = &(1 << 40) }')).toThrow('i32')
  expect(() => watOfSource('func f(x: i32) { let p = &(x + 1) }')).toThrow('& requires a literal')
})

const branded = `
  func B(comptime T:type,comptime h:(T)->T)->type=>(v:T)
  func a(x:u8)->u8=>x
  func b(x:u8)->u8=>x+1
`

for (const [source, reason] of [
  ['export func f()->i64=>[true,2:i64][0]', 'elements have different types'],
  ['export func f()->i64=>[true,2][0]', 'elements have different types'],
  ['export func f(p:bool)->u32=>if p {(3000000000,if p {return 2}else{return 3}).0}else{1}', 'fit i32'],
  [branded + 'export func f(p:bool,x:B(u8,a),y:B(u8,b))->B(u8,a){let z=if p {x}else{y}\nreturn z}', 'branches have different types'],
  ['export func f()->i64{let y:i64=0\n(y:)=(x:3000000000,y:1)\nreturn y}', 'fit i32'],
  ['func g(comptime T:int)->T=>300.0 to T', 'out of the range of'],
  ['func g(comptime T:type,x:T)->T=>x\nexport func f(a:u32#12)->u32#12=>g(a)', 'cannot assign u32 to u32#12'],
]) {
  test('diagnose ' + source, () => expect(() => watOfSource(source)).toThrow(reason))
}

for (const [source, args, expected] of [
  ['export func f(p:bool)->i32=>if p {(1,if p {return 2}else{return 3}).0}else{4}', [1], 2],
  ['export func f()->i32=>if true {let x=[if true {return 3} else {return 4};0]\n1} else {2}', [], 1],
  ['export func f()->i32=>if true {let x=[if true {return 3} else {return 4};1-1]\n1} else {2}', [], 1],
  ['export func f(p:bool)->f64{let v=if p {&(0.1:f32)}else{&(1.0:f64)}\nreturn v.*}', [1], Math.fround(0.1)],
  ['export func f()->u8{let y:u8=0\n(y:)=(x:300,y:1)\nreturn y}', [], 1],
  ['export func f(a:u32,p:bool)->u32=>if p {a%8} else {10-9}', [123, 0], 1],
  ['export func f(p:bool,q:bool)->i64{let x=if p {&(1:i64)}else{if q {&2}else{&3}}\nreturn x.*}', [0,0], 3n],
  ['export func f(p:bool)->i64{let x=if p {&(1:i64)}else{(&2,0).0}\nreturn x.*}', [0], 2n],
  ['export func f(p:bool)->i64{let x=if p {&(1:i64)}else{[&2][0]}\nreturn x.*}', [0], 2n],
  ['export func f(p:bool,q:bool)->i64{let x=if p {&(1:i64)}else{(if q {(&2,0)}else{(&3,0)}).0}\nreturn x.*}', [0,1], 2n],
  ['global n="abc".len\nexport func f()->u32=>n', [], 3],
  ['export func f()->i32=>[10,20,30]["x".len]', [], 20],
  ['export func f()->i32=>[10,20,30][(&[1]).len]', [], 20],
  ['global n=[(1,2),(3,4)].len\nexport func f()->u32=>n', [], 2],
  ['export func f(a:[0]bool,p:bool)->[0]bool=>if p {a} else {[]}', [0], undefined],
  ['export func f(a:u32)->u32{let (i,j)=(a%8,0)\ni=a\nreturn i}', [18], 18],
  ['export func f(a:u32)->u32{let (i:,j:)=(i:a%8,j:0)\ni=a\nreturn i}', [18], 18],
  ['type A=(x:u8,y:u16)\nexport func f(p:bool,a:A)->(u8,u16)=>if p {a}else{(1,2)}', [0,3,4], [1,2]],
  ['export func f(p:bool,q:bool)->f64=>if p {1.0:f64} elif q {2.0:f32} else {0.1}', [0,0], 0.1],
  ['export func f(p:bool,q:bool)->f64=>if p {1.0:f64} else {if q {2.0:f32} else {0.1}}', [0,0], 0.1],
] as const) {
  test('evaluate ' + source, async () => {
    const f = await run(source)
    expect(f(...args)).toEqual(expected)
  })
}

for (const [storage, read] of [['global n:i64=a as i32', 'n'], ['data b:*[1]i64=[a as i32]', 'b[0]']]) {
  test('widen a signed address in ' + storage, async () => {
    const f = await run(`data a @ 2147483648=[1]\n${storage}\nexport func f()->(i64,i64)=>(${read},a as i32)`)
    expect(f()).toEqual([-2147483648n, -2147483648n])
  })
}

test('each inferred binding retains its own proof until its first write', () => {
  for (const pattern of ['(i,j)=(a%8,0)', '(i:,j:)=(j:0,i:a%8)', '((i,j),k)=((a%8,0),1)']) {
    const body = `func f(a:u32)->u32#8{let ${pattern}\n`
    expect(() => watOfSource(body + 'return i}')).not.toThrow()
    expect(() => watOfSource(body + 'i=a\nreturn i}')).toThrow('cannot assign u32 to u32#8')
  }
})

test('a concrete float divisor follows IEEE 754 in a global initializer', async () => {
  const f = await run('global r = 1.0 / (0.0:f64)\nexport func f() -> f64 => r')
  expect(f()).toBe(Infinity)
})

for (const rows of ['[&[1], &[2, 3]]', '[&[1], &[1, 1]]', '[&[1], &[2:i64, 3]]', '[&[&1], &[&2, &3]]']) {
  test('agree on the element layout of ' + rows, async () => {
    const f = await run(`export func f() -> u32 {
      let a = ${rows}
      return a[1].len
    }`)
    expect(f()).toBe(2)
  })
}

for (const value of ['v', '(v)', '((v))']) {
  test('assign the fields of ' + value + ' to wider registers', async () => {
    const f = await run(`export func f(v: (u8, u8)) -> u16 {
      let a: u16 = 0
      let b: u16 = 0
      (a, b) = ${value}
      return a
    }`)
    expect(f(7, 8)).toBe(7)
  })
}

test('a generic agrees on fresh cells inside a tuple argument', async () => {
  const f = await run(`func g(comptime T: type, p: (T, T)) -> T => p.0
    export func f() -> i64 => g((&1, &(2:i64))).*`)
  expect(f()).toBe(1n)
})

test('a generic agrees on fresh cells inside an array argument', async () => {
  const f = await run(`func g(comptime T: type, x: [1]T, y: T) -> T => x[0]
    export func f() -> i64 => g([&1], &(2:i64)).*`)
  expect(f()).toBe(1n)
})

test('an exiting branch contributes no storage to a generic argument', async () => {
  const f = await run(`func g(comptime T: type, x: T, y: []T) -> T => y[0] ?? x
    export func f(p: bool) -> i64 => g(2:i64, if p { &[1:u8] } else { return 2 })`)
  expect([f(1), f(0)]).toEqual([1n, 2n])
})

for (const value of ['1', '5000000000']) {
  test('fresh slice rows wait for the other argument to decide T with ' + value, async () => {
    const f = await run(`func g(comptime T: type, x: [2][]T, y: T) -> T => x[1][0] ?? y
      export func f() -> i64 => g([&[1], &[${value}, 1]], 5:i64)`)
    expect(f()).toBe(BigInt(value))
  })
}

test('fresh slice rows still decide T when given alone', async () => {
  const f = await run(`func g(comptime T: type, x: [2][]T) -> u32 => sizeof(T)
    export func f() -> u32 => g([&[1], &[2, 3]])`)
  expect(f()).toBe(4)
})

test('an always-present if let still evaluates its exiting condition', async () => {
  const f = await run(`export func f(p: bool) -> i32 =>
    if let x = [(1:i32, if p { return 2 } else { return 3 }).0][0] { x } else { 0 }`)
  expect([f(1), f(0)]).toEqual([2, 3])
})

for (const tail of ['{ 300 } else { 4 }', '{ 1.0 } elif p { 4:i64 } else { false }']) {
  test('an exiting elif condition cuts off ' + tail, async () => {
    const f = await run(`export func f(p: bool) -> u8 =>
      if p { 1 } elif (false, if p { return 2 } else { return 3 }).0 ${tail}`)
    expect([f(1), f(0)]).toEqual([1, 3])
  })
}

test('only reachable branches supply bounds after the chain', async () => {
  const f = await run(`export func f(x: u32, p: bool) -> u32#8 {
    if x < 8 {} elif (false, if p { return 2 } else { return 3 }).0 {} else {}
    return x
  }`)
  expect([f(7, 1), f(8, 0)]).toEqual([7, 3])
})

for (const expr of ['7:u32 & max(255:u32, 5)', 'max(255:u32, 5) & 7:u32']) {
  test('the tighter bound of ' + expr, async () => {
    const f = await run('export func f() -> u32#8 => ' + expr)
    expect(f()).toBe(7)
  })
}

test('range checks do not revisit the start of a chain of 3500 additions', () => {
  const module = parse('func f(x: u32) -> u32 => x' + ' + 1'.repeat(3500)).module!
  const fn = module.decls[0]
  if (fn.kind !== 'FuncDecl' || fn.body.kind !== 'ArrowBody') throw new Error('expected an expression body')
  let first = fn.body.expr
  while (first.kind === 'BinaryExpr') first = first.left
  // Count visits to x instead of timing the checker. Re-evaluating each
  // prefix would reach it thousands of times, even on a fast machine.
  const kind = first.kind
  let reads = 0
  Object.defineProperty(first, 'kind', { get() { reads++; return kind } })
  expect(typecheck(module).errors).toEqual([])
  expect(reads).toBeGreaterThan(0)
  expect(reads).toBeLessThan(200)
})

for (const [type, arg] of [['[0]T', '[]'], ['[]T', '&[]']]) {
  test(arg + ' needs another argument to decide T', async () => {
    const g = `func g(comptime T: type, x: ${type}) -> u32 => sizeof(T)\n`
    expect(() => watOfSource(g + `export func f() -> u32 => g(${arg})`)).toThrow("cannot infer T for 'g'")
    const f = await run(`func g(comptime T: type, x: ${type}, y: T) -> u32 => sizeof(T)
      export func f() -> u32 => g(${arg}, 2:i64)`)
    expect(f()).toBe(8)
  })
}

for (const expr of ['p == &1', '&1 == p', 'p != &1']) {
  test('the peer supplies the layout in ' + expr, async () => {
    const f = await run('export func f(p: *i64) -> bool => ' + expr)
    expect(f(4096)).toBe(expr.includes('!=') ? 1 : 0)
  })
}

function messages(source: string) {
  return typecheck(parse(source).module!).errors.map(e => e.message)
}

test('a definite integer zero always traps in compound assignments too', () => {
  for (const op of ['/=', '%=']) {
    expect(messages(`func f(x: u8) { x ${op} 0 }`)).toEqual([`integer '${op}' by zero: it always traps`])
  }
})

test('a literal set that does not fit is reported once, including inside a tuple', () => {
  for (const body of ['u8 => if p { 1 } else { 300 }', '(u8, u8) => if p { (1, 2) } else { (300, 3) }']) {
    expect(messages('func f(p: bool) -> ' + body)).toEqual(['cannot assign int(1|300) to u8'])
  }
  expect(messages('func f(p: bool) -> u8 => (if p { 200 } else { 201 }) + 100 - 100')).toEqual(['cannot assign int(300|301) to u8'])
})

for (const value of ['*u64 = &(x + 1)', '*(u8, u8) = &(if s < 0 { (1, a) } else { (2, 3) })']) {
  test('no follow-on assignment error for ' + value, () => {
    expect(messages(`func f(x: u8, s: i32, a: u8) { let q: ${value} }`)).toEqual([
      '& requires a literal, a value in memory, or an element of an array, slice or many-pointer',
    ])
  })
}

test('a refused address of a pointer has no type to assign', () => {
  expect(messages('func f(x: *i32) -> *u8 => &x')).toEqual(["'x' is already a pointer (*i32): drop the &"])
})

test('a literal outside a narrowed range agrees on the base element type', async () => {
  const f = await run(`export func f(a: u8) -> u8 {
    let v0: *[2]u8 = if 1 < a { &[a, a] } else { &[127, a] }
    return v0[0]
  }`)
  expect([f(4), f(1)]).toEqual([4, 127])
})

test('a numeric def in a shorthand result field takes the field type', async () => {
  const f = await run('def n = 3\nexport func f() -> (n: u32) => n')
  expect(f()).toBe(3)
  const source = 'def n = 1 << 40\ndef x = 1.5\nexport func f() -> (n: u64, x: f32) => '
  expect(watOfSource(source + '(x:, n:)')).toBe(watOfSource(source + '(x: x, n: n)'))
})

test('a def is substituted under &', async () => {
  const f = await run('def n = 5\nexport func f() -> u64 { let q: *u64 = &n\nreturn q.* }')
  expect(f()).toBe(5n)
})
