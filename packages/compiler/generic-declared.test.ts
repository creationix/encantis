// What is said where a generic is declared, and what is left for an instance
// (reference 8.7): an error that no number and no type makes right is the
// declaration's, any other the instance's. What a number may be is worked out
// by amounts.ts.

import { describe, expect, test } from 'bun:test'
import { resolve } from 'node:path'
import type * as AST from './ast'
import { lookChecks, typecheckProgram } from './checker'
import { programToWat } from './codegen'
import { rolls } from './generic-variants'
import { parse } from './parser'

interface Said {
  line: number
  file: string
  message: string
  from: string[] // where its notes are, `file:line`
}
function program(files: Record<string, string>): { said: Said[]; wat: () => string } {
  const pathOf = (name: string) => resolve(`/p/${name}.ents`)
  const lineOf = (source: string, offset: number) => source.slice(0, offset).split('\n').length
  const modules = new Map(Object.entries(files).map(([name, source]) => {
    const parsed = parse(source)
    if (parsed.errors.length > 0) throw new Error(`${parsed.errors[0].message}\n${source}`)
    const imports = [...source.matchAll(/^import "\.\/(\w+)"/gm)].map((m) => pathOf(m[1]))
    return [pathOf(name), { path: pathOf(name), module: parsed.module as AST.Module, source, imports }] as const
  }))
  const entry = pathOf(Object.keys(files)[0])
  const { results } = typecheckProgram(modules, entry, { includeTests: false })
  const said = Object.entries(files).flatMap(([file, source]) =>
    (results.get(pathOf(file))?.errors ?? []).map((e) => ({
      file,
      line: lineOf(source, e.offset),
      message: e.message,
      from: (e.notes ?? []).map((n) => {
        const name = n.path ? n.path.replace(/^.*[\\/]|\.ents$/g, '') : file
        return `${name}:${lineOf(files[name] ?? '', n.offset)}`
      }),
    })))
  return { said, wat: () => programToWat(modules as never, results, entry) }
}
const errorsOf = (source: string) => program({ main: source }).said.map((e) => e.message)

// An error is the declaration's with every number, so a look at it with another
// one has the same (checker.ts, `lookChecks.ofOne`)
function declared(source: string): string[] {
  const before = lookChecks.ofOne
  const said = errorsOf(source)
  expect([source, lookChecks.ofOne]).toEqual([source, before])
  return said
}

const MAX = 4294967295

describe('a value no number has a place for is refused where the generic is declared (#672)', () => {
  const vec = (n: string, items: string) => `func Vec(comptime n: ${n}, comptime T: type) -> type => (len: u32#(n + 1), items: ${items})\n`
  // (n + 1 is no u32 for the largest n: in a wider type it is)
  const wide = (n: string, items: string) => vec(n, items).replace('n + 1', '(n as u64) + 1')
  const pop = 'v.len = v.len - 1'
  const keep = (T: string) => `func keep(xs: []${T}) -> u32 => xs.len\n`
  const wrong: [string, string, string][] = [
    ['a plain u32 in a struct whose other field leaves no room for 4294967295', `${vec('u32', '[n]T')}func pop(comptime n: u32, comptime T: int, v: *mut Vec(n, T)) { ${pop} }`, 'cannot assign u32 to u32#(n + 1)'],
    ['of u8s', `${vec('u32', '[n]T')}func pop(comptime n: u32, v: *mut Vec(n, u8)) { ${pop} }`, 'cannot assign u32 to u32#(n + 1)'],
    ['of pointers', `${vec('u32', '[n]*T')}func pop(comptime n: u32, comptime T: type, v: *mut Vec(n, T)) { ${pop} }`, 'cannot assign u32 to u32#(n + 1)'],
    ['of elements of no bytes too, as n + 1 is no u32 for 4294967295', `${vec('u32', '[n]T')}func pop(comptime n: u32, comptime T: type, v: *mut Vec(n, T)) { ${pop} }`, 'cannot assign u32 to u32#(n + 1)'],
    ['a u8 in one more than a u8 holds', 'func f(comptime n: u8, x: u8) -> u32#(n + 1) => x', 'cannot assign u8 to u32#(n + 1)'],
    ['any u32 in one more than a u32 holds', 'func f(comptime n: u32, x: u32) -> u32#(n + 1) => x', 'cannot assign u32 to u32#(n + 1)'],
    ['a number of a small type', `${vec('u16', '[n]T')}func pop(comptime n: u16, comptime T: type, v: *mut Vec(n, T)) { ${pop} }`, 'cannot assign u32 to u32#(n + 1)'],
    ['a range that is not proven, of elements of four bytes', `${keep('u32')}func f(comptime n: u32, xs: *[n]u32, a: u32, b: u32) -> u32 {\nassert a <= b\nreturn keep(xs[a..b]) }`, "no function 'keep' accepts (?[]u32)"],
    ['a range that is not proven, of a u16', `${keep('u8')}func f(comptime n: u16, xs: *[n]u8, a: u32, b: u32) -> u32 {\nassert a <= b\nreturn keep(xs[a..b]) }`, "no function 'keep' accepts (?[]u8)"],
    ['a range with a signed end', `${keep('u8')}func f(comptime n: u32, xs: *[n]u8, b: i32) -> u32 => keep(xs[0..b])`, "no function 'keep' accepts (?[]u8)"],
    ['a constant past a range', 'func f(comptime n: u8) -> u32#n => 255', 'cannot assign int(255) to u32#n'],
    ['a constant index past a length', 'func f(comptime n: u8, p: *[n]u8) -> u8 => p[255]', 'index 255 out of bounds for *[n]u8'],
    ['a length', 'func f(comptime n: u8, p: *[256]u8) -> *[n]u8 => p', 'cannot assign *[256]u8 to *[n]u8'],
    ['a u8', 'func f(comptime n: u8, x: u8) -> u32#n => x', 'cannot assign u8 to u32#n'],
    ['a number with a range', 'func f(comptime n: u32#17, x: u8) -> u32#(n * 15) => x', 'cannot assign u8 to u32#(n * 15)'],
    ['a range wider than its place', 'func f(comptime n: u32, x: u32#(n + 257)) -> u8 => x', 'cannot assign u32#(n + 257) to u8'],
    ['a number whose type names another', 'func f(comptime n: u8, comptime m: u32#(n + 1), x: u8) -> u32#m => x', 'cannot assign u8 to u32#m'],
    ['a number of a generic type, which the error gives in those of the function', 'func W(comptime k: u16) -> type => (a: u32#(k + 1))\nfunc f(comptime n: u16, p: *mut W(n)) { p.a = 70000 }', 'cannot assign int(70000) to u32#(n + 1)'],
    ['a computed one', 'func W(comptime k: u16) -> type => (a: u32#(k + 1))\nfunc f(comptime n: u16, x: u32, p: *mut W(n / 2)) { p.a = x }', 'cannot assign u32 to u32#((n / 2) + 1)'],
    ['a range past every length', 'func f(comptime n: u8, p: *[n]u8) -> []u8 => p[0..300]', 'range 0..300 is out of bounds for *[n]u8'],
    ['one that nothing uses as a []u8', 'func f(comptime n: u8, p: *[n]u8) { let r = p[..256] }', 'range 0..256 is out of bounds for *[n]u8'],
    ['more bits than are left of the largest u512', 'func f(comptime n: u512, x: u32) -> u32#(((n * n * n) >> 511) >> 489) => x', 'cannot assign u32 to u32#(((n * n * n) >> 511) >> 489)'],
    ['a literal larger than a module', 'func f(comptime n: u32) -> u32 { let x = &[1:u8; n + 2000000000]\nreturn x.len }', 'the module would hold at least 2000000000 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be'],
    ['an i32 given for a u32', 'func W(comptime k: u32) -> type => (a: [k]u8)\nfunc f(comptime n: u32, p: *W(1 << n)) -> u32 => p.a.len', "argument 1 of 'W': cannot assign i32 to u32: type the literal, (1:u32) << n"],
    ['one of two applications', 'func R(comptime n: u32) -> type => (at: u32#n)\nfunc f(comptime n: u32, p: *mut R(8), q: *mut R(n)) { q.at = 100\np.at = 100 }', 'cannot assign int(100) to u32#8'],
  ]
  for (const [name, source, message] of wrong) test(name, () => expect(declared(source)).toEqual([message]))

  // Nearly the same, and right for the number used
  const right: [string, string, string][] = [
    ['in a struct of elements of no bytes', `${wide('u32', '[n]T')}func pop(comptime n: u32, comptime T: type, v: *mut Vec(n, T)) { ${pop} }`, `export func g(v: *mut Vec(${MAX}, [0]u8)) { pop(v) }`],
    ['in a struct with a pointer to them', `${wide('u32', '*[n]T')}func pop(comptime n: u32, comptime T: int, v: *mut Vec(n, T)) { ${pop} }`, `export func g(v: *mut Vec(${MAX}, u8)) { pop(v) }`],
    ['a constant in a range', 'func f(comptime n: u8) -> u32#n => 254', 'export func g() -> u32 => f(255)'],
    ['a constant index', 'func f(comptime n: u8, p: *[n]u8) -> u8 => p[254]', 'export func g(p: *[255]u8) -> u8 => f(p)'],
    ['a length', 'func f(comptime n: u8, p: *[255]u8) -> *[n]u8 => p', 'export func g(p: *[255]u8) -> u8 => f(255, p)[0]'],
    ['a u8', 'func f(comptime n: u8, x: u8) -> u32#((n as u32) + 1) => x', 'export func g(x: u8) -> u32 => f(255, x)'],
    ['a number with a range', 'func f(comptime n: u32#17, x: u8) -> u32#(n * 16) => x', 'export func g(x: u8) -> u32 => f(16, x)'],
    ['a range as wide as its place', 'func f(comptime n: u32, x: u32#(n + 256)) -> u8 => x', 'export func g(x: u8) -> u8 => f(0, x)'],
    ['the whole u32', 'func f(comptime n: u32, x: u32) -> u32#((n as u64) + 1) => x', `export func g(x: u32) -> u32 => f(${MAX}, x)`],
    ['a constant past the range of a parameter it meets', 'func f(comptime n: u32#17, a: u32) -> u32#((n as u64) + 4294967291) => max(4294967295, n) + a', 'export func g(a: u32) -> u32 => f(5, a)'],
    ['the same in a length', 'func f(comptime n: u32#17, p: *[max(4294967295, n) >> 1]u8) -> u32 => p.len', 'export func g(p: *[2147483647]u8) -> u32 => f(5, p)'],
    ['a number whose type names another', 'func f(comptime n: u32, comptime m: u32#(n + 1), x: u16) -> u32#(m + 1) => x', 'export func g(x: u16) -> u32 => f(65535, 65535, x)'],
    ['one that names a later one', 'func f(comptime m: u32#(n + 1), comptime n: u32, x: u16) -> u32#(m + 1) => x', 'export func g(x: u16) -> u32 => f(65535, 65536, x)'],
    ['a literal of so many elements', 'func f(comptime n: u32) -> u32 { let x = &[1:u8; n * 300000000]\nreturn x.len }', 'export func g() -> u32 => f(0)'],
    ['one of fewer', 'func f(comptime n: u32) -> u32 { let x = &[1:u8; n - 1000]\nreturn x.len }', 'export func g() -> u32 => f(1001)'],
    ['a type that holds itself', 'func L(comptime n: u32) -> type => (next: ?*L(n), a: [n]u8)\nfunc f(comptime n: u32, p: *L(n), q: *L(n + 1)) -> u32 => p.a.len + q.a.len', 'export func g(p: *L(3), q: *L(4)) -> u32 => f(3, p, q)'],
  ]
  for (const [name, source, use] of right) {
    test(`accepted: ${name}`, () => {
      expect(declared(source)).toEqual([])
      expect(declared(`${source}\n${use}`)).toEqual([])
    })
  }

  test('the look leaves the literals of the next function to be checked', () => {
    expect(errorsOf('func g(comptime n: u32) -> u32 { let x = &[1:u8; 3]\nreturn x.len + n }\nexport func f() -> u32 { let x = &[1:u8; 2000000000]\nreturn x.len }')).toEqual(['the module would hold at least 2000000000 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be'])
  })

  // Each number is one, however often it is written: a type that doubles its
  // own at each level is as many types as it has levels
  for (const k of ['k + k', 'k * 2 + k', 'max(k, k + 1)', '(k + 1) * (k + 1)', '2 * k']) {
    test(`twenty generic types, each applied to ${k}`, () => {
      const levels = (count: number, body: (next: string) => string) => Array.from({ length: count }, (_, i) => `func T${i}(comptime k: u32) -> type => ${body(`T${i + 1}`)}`).join('\n')
      const source = `${levels(20, (next) => `(x: *${next}(${k}), y: *${next}(${k}))`)}\nfunc T20(comptime k: u32) -> type => (z: u32#(k + 1))`
      const started = performance.now()
      // (in a pointer to one: written out, the whole type has 2^20 parts)
      declared(`${source}\nfunc f(comptime n: u32, p: *T8(n)) -> u32 => 1`)
      declared(`${source.replace(/y: \*T\d+\(.*\)\)$/gm, 'y: u8)')}\nfunc f(comptime n: u32, p: *T0(n)) -> u32 => 1\nexport func g(p: *T0(0)) -> u32 => f(0, p)`)
      expect(performance.now() - started).toBeLessThan(2000)
    })
  }

  // Its numbers come round, or come to an end, where what they may be does not
  for (const next of ['8', 'n % 8', 'n / 2', 'min(n + 1, 12)']) {
    test(`a type that applies itself to ${next}`, () => {
      const source = (T: string) => `func L(comptime n: u32) -> type => (next: ?*L(${next}), at: u32#(n + 9))\nfunc f(comptime n: u32, p: *L(n)) -> ${T} => p.at`
      expect(declared(source('bool'))).toEqual(['cannot assign u32#(n + 9) to bool'])
      expect(declared(`${source('u32')}\nexport func g(p: *L(9)) -> u32 => f(9, p)`)).toEqual([])
    })
  }

  // A step that does not fit its type (#692) for any number is the
  // declaration's error, and one that fits for a number an instance's
  const step = (e: string, use = '') => `func f(comptime n: u32, comptime b: u8, comptime k: i8, comptime T: type) -> u64 => ${e} as u64${use && `\nexport func g() -> u64 => f(${use})`}`
  for (const [e, message] of [
    ['((n + 5000000) * 1000)', 'this is at least 5000000000 for every number it can be given, which does not fit u32'],
    ['(0:u8 - b - 1)', 'this is at most -1 for every number it can be given, which does not fit u8'],
    ['(b * 2 + 255 + 1)', 'this is at least 256 for every number it can be given, which does not fit u8'],
    ['((1:u32) << 31 << (n / 4294967295 + 1))', 'this is at least 4294967296 for every number it can be given, which does not fit u32'],
    ['((1:u32) << (n + 32))', 'shift count is at least 32 for every number it can be given, which is not below the width of u32, 32 bits'],
    ['((n >> 32:u32) - 1)', 'shift count 32 is not below the width of u32, 32 bits'],
    ['(b << (-1 - abs(k / 2)))', 'shift count is at most -1 for every number it can be given, which is negative'],
  ] as const) {
    test(`no number gives ${e} one of its type`, () => expect(declared(step(e))).toEqual([message]))
  }
  for (const [e, use] of [
    ['(n - 5000000)', '5000000, 0, 0, u8'],
    ['(n + 4294967295)', '0, 0, 0, u8'],
    ['(n * 4294967295)', '1, 0, 0, u8'],
    ['(100000:u32 / n * 4294967295)', '100000, 0, 0, u8'],
    ['(0:u8 - b)', '0, 0, 0, u8'],
    ['(-b)', '0, 0, 0, u8'],
    ['(b + 255)', '0, 0, 0, u8'],
    ['((1:u32) << n << 30)', '1, 0, 0, u8'],
    ['(b >> (n + 7))', '0, 1, 0, u8'],
    ['(b << (k - 100))', '0, 0, 107, u8'],
    ['(n >> sizeof(T))', '9, 0, 0, u16'],
    ['(abs(k * 64 - 64) as u8)', '1, 0, 0, u8'],
    ['(sizeof(T) + 4294967295)', '1, 0, 0, [0]u8'],
    ['(sizeof(T) - 5000)', '1, 0, 0, [5000]u8'],
    ['[1:u8; n - 4294967290].len', '4294967291, 0, 0, u8'],
  ] as const) {
    test(`a number gives ${e} one of its type`, () => {
      expect(declared(step(e))).toEqual([])
      expect(declared(step(e, use))).toEqual([])
    })
  }

  test('a value of a type parameter is shifted by what some type of its class has bits for', () => {
    const shift = (count: string, use = '') => declared(`func f(comptime T: int, comptime n: u32, x: T) -> T => x << (${count})${use}`)
    expect(shift('n + 8', '\nexport func g(x: u64) -> u64 => f(u64, 50, x)')).toEqual([])
    expect(shift('sizeof(T) * 8 - 1', '\nexport func g(x: u8) -> u8 => f(u8, 0, x)')).toEqual([])
    expect(shift('n + 64')).toEqual(['shift count is at least 64 for every number it can be given, which is not below the width of any type T: int may be, 64 bits at most'])
    expect(shift('(300:i32) to T')).toEqual([])
  })

  test('the type of a parameter that another decides is told to the module that gives it', () => {
    const params = 'comptime n: u32, comptime m: u32#(n - 1)'
    const is = (of: string) => `-1 does not fit u32: a constant does not wrap. To wrap, compute it in i64 and write to u32 after it${of}`
    const { said } = program({
      main: `import "./a" (\n  "f" func f(${params}) -> u32\n  "G" func G(${params}) -> type\n)\nexport func g() -> u32 => f(0, 0)\nexport func h(p: *G(0, 0)) {}`,
      a: `export func f(${params}) -> u32 => m\nexport func G(${params}) -> type => [m]u8`,
    })
    expect(said.toSorted((x, y) => (x.file + x.line < y.file + y.line ? -1 : 1))).toEqual([
      { file: 'a', line: 1, message: is(', in f(n = 0)'), from: ['main:5'] },
      { file: 'a', line: 2, message: is(', in G(n = 0)'), from: ['main:6'] },
      { file: 'main', line: 5, message: `f(n = 0) cannot be instantiated: ${is('')} (a.ents:1:49)`, from: [] },
      { file: 'main', line: 6, message: `G(n = 0) cannot be applied: ${is('')} (a.ents:2:49)`, from: [] },
    ])
  })

  // Every u32 is an end within 4294967295 elements, so a checker that proves
  // ranges may take this one
  test('accepted: a range that the longest array may prove', () => {
    expect(declared(`${keep('u8')}func f(comptime n: u32, xs: *[n]u8, a: u32, b: u32) -> u32 {\nassert a <= b\nreturn keep(xs[a..b]) }`)).toEqual([])
  })
})

// A number decides whether an address or a range is an optional, so what is
// wrong only of the one is said by the instances that have it (#693)
describe('an address or a range that a number proves', () => {
  const ps = 's: []mut u8, r: *mut [8]u8, i: u32'
  // What the body does, and the numbers it is right for, of 2 and 9
  const CASES: [string, number[]][] = [
    ['assert s.len > 4  let p = &s[N]  p = none', [9]],
    ['assert s.len > 4  let p = s[N..]  p = none', [9]],
    ['assert i < 4  let p = &r[i + N]  p = none', [9]],
    ['assert i < 4  let p = r[..i + N]  p = none', [9]],
    ['assert s.len > 4  let p = if i == 1 { &s[N] } else { none }', [9]],
    ['assert s.len > 4  let t = (&s[N], i)  t.0 = none', [9]],
    ['assert s.len > 4  let p = &s[N]  p.* = 1', [2]],
    ['assert s.len > 4  let p = s[N..]  p[..] = 1', [2]],
    // (the number is below the length, and nothing says that i is)
    ['assert N < s.len  let p = &s[i]  p = none', [2, 9]],
    ['assert N < s.len && i < 4  let p = &s[i]  p = none', [2]],
  ]
  for (const [body, right] of CASES) {
    test(body, () => {
      const by = (n: string) => body.replaceAll('N', n)
      const f = `func f(comptime n: u32, ${ps}) {\n${by('n')}\n}`
      expect(declared(f)).toEqual([])
      for (const n of [2, 9]) {
        const instance = errorsOf(`${f}\nexport func run(${ps}) { f(${n}, s, r, i) }`)
        expect({ n, right: instance.length === 0 }).toEqual({ n, right: right.includes(n) })
        expect({ n, right: errorsOf(`func f(${ps}) {\n${by(`${n}`)}\n}`).length === 0 }).toEqual({ n, right: right.includes(n) })
      }
    })
  }
  test('an index that no number bounds is the declaration\'s', () => {
    expect(declared(`func f(comptime n: u32, ${ps}) {\nassert n < s.len\ns[i] = 1\n}`).length).toBe(1)
    expect(declared(`func f(comptime n: u32, ${ps}) {\nassert n < s.len && i < 4\ns[i] = 1\n}`)).toEqual([])
  })
  test('what is wrong of both is the declaration\'s', () => {
    expect(declared(`func f(comptime n: u32, ${ps}) {\nassert s.len > 4\nlet p = &s[n]\np = none\nlet q: u32 = &s[n]\n}`).length).toBe(1)
  })
})

// Whether a comparison proves an index is asked of any number: the generic is
// refused where it's declared just where no number makes it right by hand (#693)
describe('an index a comparison proves for some number', () => {
  const ps = 's: []u8, t: []u8, p: *[N]u8, h: *(at: u32), i: u32, j: u32, c: u8'
  const BODIES = [
    'assert N < s.len\nlet x = s[i]', 'assert N < s.len\nlet x = s[c]', 'assert N < s.len\nlet x = s[N]', 'assert N < s.len\nlet x = s[N + 1]', 'assert N < s.len\nlet x = s[N - 1]', 'assert N < s.len\nlet x = s[2]',
    'assert N <= s.len\nlet x = s[N]', 'assert N <= s.len\nlet x = s[0]', 'assert N < s.len\nlet x = t[N]', 'let x = s[N]', 'let x = s[N - N]',
    'assert i < s.len\nlet x = s[i + N]', 'assert i < s.len\nlet x = s[i + N + 1]', 'assert i < s.len\nlet x = s[i * N]', 'assert i + N < s.len\nlet x = s[i + 2]', 'assert i + 1 < s.len\nlet x = s[i + N - N]', 'assert i <= s.len\nlet x = s[i + N]',
    'assert i + j < N\nlet x = p[i + j]', 'assert i + j <= N\nlet x = p[i + j]', 'assert i + j < N\nlet x = p[i + j + 1]', 'assert i + j < N + 1\nlet x = p[i + j]', 'assert i + j < N - 1\nlet x = p[i + j]', 'assert i + j < 4\nlet x = p[i + j]', 'assert i + j < N\nlet x = p[j + i]', 'assert i + j < p.len\nlet x = p[i + j]',
    'assert h.at < N\nlet x = p[h.at]', 'assert h.at <= N\nlet x = p[h.at]', 'assert h.at < N\nlet x = p[h.at + 1]', 'assert h.at < s.len\nlet x = s[h.at + N]',
    'let r = s[..N] ?? t\nlet x = r[N]', 'let r = p[0..N]\nlet x = r[N]', 'let r = p[0..N]\nassert i < N\nlet x = r[i]', 'let k = s.len\nassert i + N < k\nlet x = s[i]',
    'if i + j < N || i + j < 3 { let x = p[i + j] }', 'if i + j < N + 1 || i + j < N + 2 { let x = p[i + j] }', 'if i < s.len || i + N < s.len { let x = s[i] }', 'if i < s.len && i + N < t.len { let x = t[i] }', 'if i < s.len || j < s.len { let x = s[i + N] }',
    'while i + N < s.len {\nlet x = s[i + 2]\ni += 1\n}', 'for k in N {\nassert k < s.len\nlet x = s[k + N]\n}', 'for k in s.len { let x = s[k + N] }', 'for k in s.len { let x = s[k + N + 1] }', 'return when i + j >= N\nlet x = p[i + j]', 'return when i + j > N\nlet x = p[i + j]',
    // (what each branch that ends says, so the weakest of them)
    ...['3', 'N - 1', 'N + 1', 'N'].map((most) => `if i + j < N { c += 1 } elif i + j < ${most} { c += 1 } else { return }\nlet x = p[i + j]`),
    ...['i + 2', 'i + N', 'i + 2 + N'].map((x) => `if i + N < s.len { c += 1 } elif i + 2 < s.len { c += 1 } else { return }\nlet x = s[${x}]`),
    ...['i + 2', 'i + N', 'i + 8', 'i + 3'].map((x) => `if i + 2 < s.len { c += 1 } elif i + N < s.len { c += 1 } else { return }\nlet x = s[${x}]`),
    'assert i + j < N && i + j < 3\nlet x = p[i + j]', 'assert i + j < N + 1 && i + j < N\nlet x = p[i + j]', 'assert i + j < N && i + j < N + 1\nlet x = p[i + j]', 'assert i + j < N + 1 && i + j < N + 2\nlet x = p[i + j]',
    'assert i < N + 2\nassert i < N\nlet x = p[i]', 'assert i + j < N\nassert i + j < N + 2\nlet x = p[i + j]', 'assert i + N < t.len && i + 1 < s.len\nlet x = s[i + N]', 'assert i < s.len && i + N < t.len\nlet x = t[i + 3]',
    'assert i < s.u32.len\nlet x = s.u32[i + N]', 'assert i < s.u32.len\nlet x = s.u32[i + N + 1]', 'let a = [s, t]\nassert i < a[0].u32.len\nlet x = a[N % 2].u32[i]',
    ...['0', 'N % 2'].map((k) => `let a = [s, t]\nassert i < a[${k}].len\nassert i < a[${k === '0' ? 'N % 2' : '0'}].len\nlet x = a[1][i]`),
    // (one past it, in each place a comparison holds: #704)
    ...['i', 'i + 1', 'N'].flatMap((x) => [`if i < N { let x = p[${x}] }`, `while i < N {\nlet x = p[${x}]\ni += 1\n}`, `for i in N { let x = p[${x}] }`]),
    ...['i', 'i + 1', 'N'].map((x) => `return when i >= N\nlet x = p[${x}]`),
    'let a = [s, t]\nassert i < a[N % 2].len\nlet x = a[1][i]', 'let a = [s, t]\nassert i < a[0].len\nlet x = a[N % 2][i]', 'let a = [s, t]\nassert i < a[0].len\nlet x = a[N % 2][i + 1]', 'assert i < s.len\ni += N\nlet x = s[i]',
    // (a number taken from a value that is at least it, which cannot wrap: #763)
    'assert s.len > 0\nlet x = s[s.len - 1]', 'assert s.len > 0\nlet x = s[s.len - 2]', 'assert s.len >= N\nlet x = s[s.len - N]', 'assert s.len > N\nlet x = s[s.len - N]', 'assert s.len > N\nlet x = s[s.len - N - 1]', 'assert s.len > N\nlet x = s[s.len - N - 2]',
    'let x = s[s.len - N]', 'let x = s[s.len - N - 1]', 'assert s.len != N\nlet x = s[s.len - 1]', 'assert s.len != N\nlet x = s[s.len - 2]', 'assert s.len != N + 1\nlet x = s[s.len - 1]', 'assert s.len >= 2\nlet x = s[s.len - N]', 'assert s.len >= 2\nlet x = s[s.len + N]',
    'assert i > N && i <= s.len\nlet x = s[i - N - 1]', 'assert i >= N && i <= s.len\nlet x = s[i - N]', 'assert i > N && i <= s.len\nlet x = s[i - N - 2]', 'assert i > 0 && i <= s.len\nlet x = s[i + N]', 'assert i > 0 && i <= s.len\nlet x = s[i - N + N]',
    'assert i >= N && i <= N\nlet x = p[i - 1]', 'assert i > 0 && i <= N\nlet x = p[i - 1]', 'assert i > 0 && i < N\nlet x = p[i - 2]', 'assert i >= N && i <= s.len\nlet x = t[i - N]', 'assert h.at > 0 && h.at <= s.len\nlet x = s[h.at - 1]', 'assert c > 0 && c <= s.len\nlet x = s[c - 1]',
    'if i > N && i <= s.len || i < s.len { let x = s[i - 1] }', 'while i > N && i <= s.len {\nlet x = s[i - 1]\ni -= 1\n}', 'return when i <= N || i > s.len\nlet x = s[i - 1]', 'for k in N {\nassert k < s.len\nlet x = s[s.len - N]\n}',
  ]
  for (const body of BODIES) {
    test(body.replaceAll('\n', '; '), () => {
      const of = (n: string) => `${body.replaceAll('N', n)}\n}`
      const refused = declared(`func f(comptime n: u32, ${ps.replaceAll('N', 'n')}) {\n${of('n')}`).length > 0
      const hand = [0, 1, 2, 3, 4, 8, 255, 4294967295].filter((n) => errorsOf(`func f(${ps.replaceAll('N', `${n}`)}) {\n${of(`(${n}:u32)`)}`).length === 0)
      expect({ refused, hand }).toEqual({ refused: hand.length === 0, hand })
    })
  }
})

// Random bodies over a few parameters: where the declaration is refused, every
// instance is, its function written by hand, over the small numbers and those
// around every edge. GENERIC_DECLARED sets how many.
describe('what is compared with a number is computed from it (#704)', () => {
  // Each is refused where the generic is declared just where no small n and m
  // make it right written by hand
  const BODIES = [
    'for i in n { p[i + 1] = 0 }',
    'for i in n { p[i] = q[i + 1] }',
    'for i, x in p { let y = p[i + 1] }',
    'for i in n - 1 { p[i + 2] = 0 }',
    'for i, x in q { p[i] = x }',
    'for i in n / 2 { let y: u32#(n / 2) = i + 1 }',
    'for i in n * 2 { p[i] = 0 }',
    'for i in n + 1 { p[i] = 0 }',
    'for i in n { if i < m { p[i + 1] = 0 } }',
    'for i, x in p { if i < m { p[i + 1] = x } }',
    'for i in min(n, m) { p[i + 1] = 0 }',
    'let i: u32#(n + 1) = j\np[i] = 0',
    'let i: u32#(m + 1) = j\np[i] = 0',
    'let i = j\np[i] = 0',
    'p[j + 1] = 0',
    'p[(j as u64) as u32] = 0',
    'p[j * 2] = 0',
    'p[j * n] = 0',
    'p[n - 1 - j] = 0',
    'p[n - j] = 0',
    'p[j >> 1] = 0',
    'p[j & n] = 0',
    'p[x & n] = 0',
    'p[x % n] = 0',
    'p[x % (n + m)] = 0',
    'p[x % max(n, 1)] = 0',
    'p[x & (n - 1)] = 0',
    'let s = p[j..n + 1]',
    'let s = p[j + 1..n]',
    'let s = p[n..]',
    'let s = p[n + 1..]',
    'let s = p[m..n]',
    'let s = p[..j + 1]',
    'let s = p[..j + 2]',
    'let s = p[n..n - 1]',
    'let v: [n]u8 = p.*\nlet y = v[n]',
    'let v: *[n + 1]u8 = p',
    'let v: *[n * 2]u8 = p',
    'let v: *[m]u8 = p',
    'let v: *[n + m]u8 = p',
    'let v: *[n * 1]u8 = p',
    'let v: *[n - m]u8 = p',
    'let v: u32#n = if x < n { x } else { n }',
    'let v: u32#n = if x < n { x } else { j }',
    'let v: u32#n = if x == 0 { m } else { j }',
    'if j < m { let v: u32#(n - 1) = j }',
    'if j + 1 < n { let v: u32#(n - 1) = j }',
    'if j + 1 < n { let v: u32#(n - 1) = j + 1 }',
    'if x < n - 1 { p[x + 1] = 0 }',
    'if x < n { p[x + 1] = 0 }',
    'if x < n && x < m { p[x + 1] = 0 }',
    'if x <= n { p[x] = 0 }',
    'if x <= n && x != n { p[x] = 0 }',
    'if x < p.len { p[x] = 0 }',
    'if x <= p.len { p[x] = 0 }',
    'assert x <= n\np[x] = 0',
    'let h = j\nh += 1\np[h] = 0',
    'let h: u32#n = j\nh += 1',
    'let h: u32#n = j\nh += m',
    'let h: u32#n = j\nh *= 2',
    'let h: u32#n = j\nh %= n + 1',
    'let h: u32#n = j\nh >>= 1',
    'let h: u32#n = j\nh &= n',
    'let h: u32#n = 0\nh = n',
    'let h: u32#n = n - 1',
    'let h: u32#n = n - 1\np[h] = 0',
    'let h: u32#n = p.len - 1',
    'let h: u32#n = p.len',
    'let y = p[n] ?? 0',
    'if let y = p[n] { p[0] = y }',
    'if let y = p[j + 1] { p[0] = y }',
    'let y: [n]u8 = [0; n + 1]',
    'let y: [n + 1]u8 = [0; n]',
    'let y = &p[n]',
    'let (a, b) = (j + 1, j)\np[a] = 0',
    'let r: u32#n = (j + 1) % n',
    'let r: u32#n = max(j, m)',
    'let r: u32#n = max(j, n)',
    'let r: u32#n = min(x, n)',
    'let r: u32#n = min(x, n - 1)',
    'let r: u8 = n + 256',
    'let r: u8 = n - n',
    'let r: u32#1 = n - n',
    'let r: u32#1 = n / (n + 1)',
    'let r: i32 = n - (n + 1)',
    'let r: u32 = m - (m + 1)',
  ]
  // (no number makes these right, and each is an instance's to refuse: a
  // value that wraps, and a literal's length)
  const LEFT = ['for i in n * 2 { p[i] = 0 }', 'let h: u32#n = j\nh *= 2', 'let y: [n]u8 = [0; n + 1]', 'let y: [n + 1]u8 = [0; n]']
  const PARAMS = 'p: *mut [n]u8, q: *[n + 1]u8, j: u32#n, x: u32'
  const right = (body: string): boolean => {
    for (let n = 0; n < 6; n++) {
      for (let m = 0; m < 6; m++) {
        const by = (text: string) => text.replace(/\bn\b/g, `(${n}:u32)`).replace(/\bm\b/g, `(${m}:u32)`)
        // (u32#0 has no values: n is at least 1 in it)
        if (errorsOf(`func f(${by(PARAMS.replace('u32#n', `u32#${n || 1}`))}) {\n${by(body)}\n}`).length === 0) return true
      }
    }
    return false
  }
  for (const body of BODIES) {
    test(body.replace(/\n/g, ' ; '), () => {
      const said = declared(`func f(comptime n: u32, comptime m: u32, ${PARAMS}) {\n${body}\n}`)
      expect(said.length === 0).toBe(right(body) || LEFT.includes(body))
    })
  }
})

// An element in registers that a number picks has the range of one element, and
// a bound of 0 is that of a range with one value
describe('what another number picks, or makes nothing of, refuses no right one (#704)', () => {
  // The write leaves vs[1] as it was for some numbers: each instance says so
  test('an element that a number picks to write is any element (#773)', () => {
    for (const at of ['n % 3', '(n * n) % 3', '(n * 2) % 3', '1 + n % 2']) {
      const f = `func f(comptime n: u16, a: u32, c: u8, w: *[2]u8) -> u8 {
  let vs: [3]u32 = [c & 1, 0, 0]
  vs[${at}] = a
  return w[vs[1]]
}
export func g(a: u32, c: u8, w: *[2]u8) -> u8 => f(`
      expect([at, declared(`${f}3, a, c, w)`)]).toEqual([at, []])
    }
  })
  test('and keeps its brand, and the other parts of its variable are as they were', () => {
    expect(declared('type Id = brand u32\nfunc f(comptime n: u16, a: [3]Id, x: Id) -> Id {\n  a[n % 3] = x\n  return a[1]\n}')).toEqual([])
    expect(declared('func f(comptime n: u16, a: ([3]u32, u32), x: u32) -> u8 {\n  a.0[n % 3] = x\n  return a.1\n}')).toEqual(['cannot assign u32 to u8'])
    for (const pair of ['brand (a: u32, b: u32)', 'brand [2]u32']) {
      const first = pair.endsWith(')') ? 'a[1].a' : 'a[1][0]'
      expect(declared(`type Pair = ${pair}\nfunc f(comptime n: u16, a: [2]Pair, x: Pair) -> Pair {\n  assert ${first} < 5\n  a[n % 2] = x\n  return a[1]\n}`)).toEqual([])
    }
    const column = (read: string) => `func f(comptime n: u16, x: u32, c: u8) -> u8 {\n  let a: [2][2]u32 = [[c & 1, x], [c & 1, x]]\n  a[n % 2][0] = x\n  return ${read}\n}`
    expect(declared(column('a[1][0]'))).toEqual([])
    expect(declared(column('a[1][1]'))).toEqual(['cannot assign u32 to u8'])
    expect(declared('func f(comptime n: u16, a: [2][2]u32, row: [2]u32) -> [3]u32 {\n  assert a[1][0] < 5\n  a[n % 2] = row\n  return a[1]\n}')).toEqual(['cannot assign [2]u32 to [3]u32'])
    expect(declared('type Pair = (v: u32#10, y: u32)\nfunc f(comptime n: u16, a: [2]Pair, x: Pair) -> u8 {\n  assert a[1].v < 5\n  a[n % 2] = x\n  let p = a[1]\n  p.v = 0\n  return p.v\n}')).toEqual([])
    expect(declared('func f(comptime n: u16, a: [2][n % 4 + 2]u32, row: [n % 4 + 2]u32) -> bool {\n  assert a[1][0] < 5\n  a[n % 2] = row\n  return a[1]\n}')).toEqual(['cannot assign [n % 4 + 2]u32 to bool'])
    const rows = (read: string) => `func f(comptime n: u16, a: u32, c: u8, w: *[2]u8) -> u8 {\n  let vs: [2][3]u32 = [[c & 1, 0, 0], [0, 0, 0]]\n  vs[0][n % 3] = a\n  vs[1][2] = a\n  return w[${read}]\n}`
    expect(declared(rows('vs[0][1]'))).toEqual([])
    expect(declared(rows('vs[1][2]'))).toEqual(["runtime index on *[2]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"])
  })
  test('an index of a slice is shown as it is written, never as a number of the look (#782)', () => {
    for (const at of ['300 << m', '300 + m', 'm']) {
      expect([at, declared(`func f(comptime n: u32, comptime m: u16, r: []u8) -> u8 => r[${at}]`)]).toEqual([at, [`index ${at} on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })`]])
    }
  })
  const PARAMS = 'i: u32#2, j: u32#1, x: u32, y: u32, p: *[1]u8, s: []u8, t: (u32#2, u32#1), c: bool'
  for (const body of [
    'let a = [i, j]\nreturn p[a[n % 2]]',
    'let a: [2]u32 = [i, j]\nreturn p[a[n % 2]]',
    'let a: [2]u32 = [x, j]\nreturn p[a[n % 2]]',
    'let a = [x, j]\nreturn p[a[n % 2]]',
    'return p[[i, j][n % 2]]',
    'let a = [i, j]\na[n % 2] = x\nreturn p[a[1]]',
    'let a = [i, j]\na[n % 2 + 1 - 1] = 0\nreturn p[a[0]]',
    'let a = [x, x]\nif a[n % 2] < 1 { return p[a[1]] }\nreturn 0',
    'let a = [x, x]\nif a[1] < 1 { return p[a[n % 2]] }\nreturn 0',
    'let a = [x, x]\nif a[n % 2] < 1 { return p[a[n % 2]] }\nreturn 0',
    'let a = [x, x]\nif a[n % 2] <= 1 { return p[a[n % 2]] }\nreturn 0',
    'let a = [(i, 1), (j, 2)]\nreturn p[a[n % 2].0]',
    'let a = [[i, x], [x, j]]\nreturn p[a[n % 2][n % 2]]',
    'let a = [i, j]\nlet b = a[n % 2]\nreturn p[b]',
    'let a = [i, j]\nlet (b, d) = (a[n % 2], 1)\nreturn p[b]',
    'let b = if c { i } else { j }\nreturn p[b]',
    'let b = if n == 1 { j } else { i }\nreturn p[b]',
    'if n == 1 { return p[j] }\nreturn 0',
    'if n != 1 { return 0 }\nreturn p[i]',
    'let a = [i, j]\nreturn p[a[n % 2] * 1]',
    'let a = [i, j]\nreturn p[min(a[n % 2], 5)]',
    'let a = [i, j]\na[n % 2] += 0\nreturn p[0]',
    'let a = [i, j]\na[0] = x\nreturn p[a[n % 2]]',
    'let a = (i, [j, i])\nreturn p[a.1[n % 2]]',
    'let a: [2]u32 = [i, j]\na[n % 2] = 0\nif a[0] < 1 { return p[a[0]] }\nreturn 0',
    'let a = [i, j]\nlet b: [2]u32#1 = [a[n % 2], 0]\nreturn 0',
    'let a = [i, j]\nlet b: u32#1 = a[n % 2]\nreturn 0',
    'let a = [x, j]\nlet b: u32#1 = a[n % 2]\nreturn 0',
    'let a = [x, j]\nlet b: u8 = a[n % 2]\nreturn 0',
    'let a = [x, j]\nfor q in a[n % 2] { return p[q + 1] }\nreturn 0',
    'let a = [p[0..i], p[0..j]]\nreturn p[a[n % 2].len]',
    'if x < n - n { return p[x * x] }\nreturn 0',
    'if x < n * 0 { return p[x * x] }\nreturn 0',
    'assert x < n - n\nreturn p[x * x]',
    'if x >= n - n || x >= n { return 0 }\nreturn p[x * x]',
    'if x < n - n && x < n { return p[x * x] }\nreturn 0',
    'if x < n - n { return p[x + x] }\nreturn 0',
    'if x < n - n { return p[x >> 1] }\nreturn 0',
    'if x < n - n { return p[x * 3] }\nreturn 0',
    'if x < n - n { return p[x * n] }\nreturn 0',
    'if x < n - n { return p[x - x] }\nreturn 0',
    'if x < n - n { return p[(n - n) - x] }\nreturn 0',
    'if x < n - n { return p[1 - x] }\nreturn 0',
    'for q in n - n { return p[q * q] }\nreturn 0',
    'for q in n - n { return p[q + 1] }\nreturn 0',
    'for q in n - n { return p[x] }\nreturn 0',
    'return p[x % (n - n + 1)]',
    'if x < n - n { let y = x * x\nreturn p[y * y] }\nreturn 0',
    'if x <= n - n { return p[x * x] }\nreturn 0',
    'if x == n - n { return p[x * x] }\nreturn 0',
    'if x < n - n { return p[(x + 1) * (x + 1) - 1] }\nreturn 0',
    'if x < n - n { let y: u32#1 = x * x }\nreturn 0',
    'if x < i { return p[x * x] }\nreturn 0',
    'if x < j { return p[x * x] }\nreturn 0',
    'if i < n && x < n - i { return p[x * x] }\nreturn 0',
    'if x < n - n { return p[(x & 7) * (x & 7)] }\nreturn 0',
    'if x < n - n { return p[min(x, 3) * max(x, 0)] }\nreturn 0',
    'for q in min(x, n - n) { return p[q * q] }\nreturn 0',
    'let s = p[0..n - n]\nfor q in s.len { return p[q * q] }\nreturn 0',
    'if x < 1 { for q in x { return p[q * q] } }\nreturn 0',
    'if x < n - n { for q in x { return p[q * q] } }\nreturn 0',
    'if x < n - n { for q in x { return p[q] } }\nreturn 0',
    'for q in j { return p[q * q] }\nreturn 0',
    'for q in j { for r in q { return p[r * r] } }\nreturn 0',
    'let a = [x, y]\nif a[n % 2] < s.len { return s[a[1]] }\nreturn 0',
    'let a = [x, y]\nif a[1] < s.len { return s[a[n % 2]] }\nreturn 0',
    'let a = [x, y]\nif a[n % 2] < s.len { return s[a[n % 2]] }\nreturn 0',
    'let a = [x, j]\nif a[n] < s.len { return s[a[1]] }\nreturn 0',
    'let a = [x, j]\nreturn p[a[n]]',
    'let a = [j, j]\na[n] = x\nreturn p[a[1]]',
    'let a = [j, j]\na[n] = x\nreturn p[a[0]]',
    'let a = [x, x]\na[n] = 0\nreturn p[a[1]]',
    'let a = [j, j]\na[1] = x\nreturn p[a[n]]',
    'let a = [j, j]\na[n] += x\nreturn p[a[0]]',
    'let a = [[j, j], [j, j]]\na[n][0] = x\nreturn p[a[1][0]]',
    'let a = [x, y]\nif a[n] < 1 { let b = a\nreturn p[b[1]] }\nreturn 0',
    'let a = [x, y]\nif a[0] < 1 { let b = a\nreturn p[b[n]] }\nreturn 0',
    'let a = [s, s]\nif x < a[n].len { return a[1][x] }\nreturn 0',
    'let a = [s, s]\nif x < a[1].len { return a[n][x] }\nreturn 0',
    'let a = [s, s]\nif x < a[n].len { return a[n][x] }\nreturn 0',
    'let a = [s, s]\na[n] = s[1..] ?? s\nif x < a[1].len { return a[1][x] }\nreturn 0',
    'let a = [s, s]\nif x < a[1].len { a[n] = s[1..] ?? s\nreturn a[1][x] }\nreturn 0',
    'let a = [x, y]\nif a[1] < s.len { a[n] = 5\nreturn s[a[1]] }\nreturn 0',
    'let a = [x, y]\nif a[1] < 1 { a[n] = 5\nreturn p[a[1]] }\nreturn 0',
    'let a = [x, y]\nif a[1] < 1 { a[n % 2] = 5\nreturn p[a[1]] }\nreturn 0',
    'let a = [x, y]\na[n] = min(a[n], 0)\nreturn p[a[1]]',
    'let a = ([x, y], 1)\nif a.0[n] < 1 { return p[a.0[0]] }\nreturn 0',
    'let a = [x, y]\nassert a[n] < 1 && a[0] < 2\nreturn p[a[1]]',
    'let a = [x, y]\nif a[n] == 0 { return p[a[0]] }\nreturn 0',
    'let a = [p[0..n], p[0..1]]\nif a[n].len > 0 { return a[n][0] }\nreturn 0',
    'let a = [x, j]\nfor k in a[n] { return s[k] ?? 0 }\nreturn 0',
    'let a = [x, j]\nlet q = [a[n], a[n]]\nreturn p[q[n]]',
    'let a = [(x, j), (j, x)]\nlet t = a[n]\nreturn p[t.0]',
    'let a = [(x, j), (j, x)]\nlet (t, u) = a[n]\nreturn p[t]',
    'let a = [x, j]\nfunc g() -> u32 => a[n]\nreturn p[a[n]]',
    'let a = [x, j]\nfunc g() -> u8 => p[a[n]]\nreturn g()',
    'let a = [x, j]\nwhile c { if a[n] < 1 { return p[a[0]] } }\nreturn 0',
    'let a = [x, y]\nif x < s.len { if a[n] < x { return s[a[1]] } }\nreturn 0',
    'let a = [x, y]\nif a[n] < 2 { return p[a[0] >> 1] }\nreturn 0',
    'let a = [x, y]\nif a[n] < s.len { return s[a[0] - 0] }\nreturn 0',
    'let a = [x, y]\nlet r: []u8 = s[a[0]..]\nreturn 0',
    'let a = [x, y]\nif a[n] <= s.len { let r: []u8 = s[a[0]..]\nreturn 1 }\nreturn 0',
    'let a = [x, y]\nif a[0] <= s.len { let r: []u8 = s[a[n]..]\nreturn 1 }\nreturn 0',
    'let a = [x, y]\nif a[0] <= a[1] && a[1] <= s.len { let r: []u8 = s[a[0]..a[n]]\nreturn 1 }\nreturn 0',
    'let k = [0:u32, 1]\nreturn p[k[n]]',
    'let a = [x, y]\na[0] = 0\na[1] = 0\nreturn p[a[n]]',
    'let a = [x, y]\na[0] = 0\nreturn p[a[n]]',
    'let a = [x, y]\na[n] = 0\nreturn p[a[n]]',
    'let a = [5:u32, 6]\na[n] = 0\nreturn p[a[n]]',
    'let a = [x, j]\nlet r: u32#1 = a[n % 2] ?? j\nreturn p[r]', 'let a = [x, j]\nlet r: u32#1 = 0\nr = a[n] ?? j\nreturn p[r]', 'let a = [x, j]\nlet r: u32#1 = if c { a[n % 2] } else { j }\nreturn p[r]',
    'let a = [x, j]\nif let y = a[n % 2] { return p[y] }\nreturn 0', 'let a = [x, j]\nreturn p[a[n % 2] ?? j]', 'let a = [x, j]\nreturn p[max(a[n % 2], j)]', 'let a = [i, j, x]\nlet b = if c { a[n] } else { a[n - 1] }\nreturn p[b]',
  ]) {
    test(body.replace(/\n/g, ' ; '), () => {
      const said = declared(`func f(comptime n: u32, ${PARAMS}) -> u8 {\n${body}\n}`)
      const right = [0, 1, 2, 3].filter((n) => errorsOf(`func f(${PARAMS}) -> u8 {\n${body.replace(/\bn\b/g, `(${n}:u32)`)}\n}`).length === 0)
      if (said.length > 0) expect([said, right]).toEqual([said, []])
    })
  }
  // An array as long as the number says, beside one of a length written out
  for (const [params, body, n] of [
    ['a: [2]u32#1, p: *[1]u8', 'let b: [n]u32 = a\nreturn p[b[0]]', 2],
    ['a: [n]u32#1, p: *[1]u8', 'let b: [2]u32 = a\nreturn p[b[0]]', 2],
    ['a: [n]u32#1, p: *[1]u8', 'let b = a\nreturn p[b[100]]', 101],
    ['a: [n - 8]u32#1, p: *[1]u8', 'let b: [n - 8]u32 = a\nreturn p[b[1]]', 10],
    ['t: (a: [2]u32#1, b: u32#n), p: *[1]u8', 'let s: (a: [n]u32, b: u32) = t\nreturn p[s.a[0]]', 2],
    ['x: u8#(n * 32), p: *[128]u8', 'return p[x]', 4], ['x: u8#(n * 32), p: *[128]u8', 'return p[max(x, 3)]', 4], ['x: u16#(n * 8192), p: *[4]u8', 'return p[x >> 13]', 4],
    ['x: u32, p: *[536870919]u8', 'return p[min(x, n * 536870911 + 7)]', 1], ['x: u32, p: *[536870919]u8', 'return p[x & (n * 536870911 + 7)]', 1],
    ['x: u8#(n * 32), p: *[1]u8', 'let z: u8#128 = x\nreturn z', 4], ['a: *[2]u8#(n * 32), p: *[1]u8', 'let z: *[2]u8#100 = a\nreturn z[0]', 3],
    ['t: [n]u32, p: *[1]u8', 'let a = t\nif a[0] < 1 { let b: [n]u32#1 = a }\nreturn 0', 1],
    ['t: [n - 8]u32, p: *[1]u8', 'let a = t\nif a[0] < 1 && a[1] < 1 { let b: [n - 8]u32#1 = a }\nreturn 0', 10],
  ] as [string, string, number][]) {
    test(`${params} ; ${body.replace(/\n/g, ' ; ')}`, () => {
      const of = (is: string) => `${body.replace(/\bn\b/g, is)}\n}`
      expect(declared(`func f(comptime n: u32, ${params}) -> u8 {\n${of('n')}`)).toEqual([])
      expect(errorsOf(`func f(${params.replace(/\bn\b/g, String(n))}) -> u8 {\n${of(String(n))}`)).toEqual([])
    })
  }
  test('a length that only 0 makes legal is 0, whatever the numbers looked at', () => {
    expect(declared('func f(comptime n: u8, comptime m: u32#n, q: *[(-(m & n))]u8, c: u8) {\nlet x: []u8 = q[0..c]\n}')).toHaveLength(1)
    // (nor too large for a local, where the only length there is is 0)
    const copied = (comptime: string, length: string) => `func f(${comptime}q: *[${length}]u8) {\nlet x = q.*\n}`
    expect(errorsOf(copied('', '0'))).toEqual([])
    expect(declared(copied('comptime m: u32, ', '(0 - m)'))).toEqual([])
  })
  test('a range that is all of its type for the numbers looked at proves nothing', () => {
    expect(declared('func f(comptime n: u32, q: *[9]u8, i: u16#(n * 8192 + 8192)) {\nlet x: []u8 = q[0..i]\n}')).toHaveLength(1)
  })
  test('an element that an array has for some numbers only is the same whatever the numbers looked at', () => {
    const f = 'func f(comptime n: u32#17, a: u32, c: u8, w: *[1]u8) {\nlet vs: [3]u32 = [c >> 7, min(a, 0), min(a, 0)]\nif (vs[(-n) % 3] ?? (c & 1)) == 1 {\nlet x: [n - 8]u32 = vs\nlet y = w[x[1]]\n}\nlet z: bool = a\n}'
    expect(declared(f)).toEqual(['cannot assign u32 to bool'])
  })
  // A range that is all of its type for some numbers, 8 among them, and not for
  // others: what is made of it for those is not lost (right for an n of 1)
  for (const [params, body, result = 'u8'] of [
    ['p: *[255]u8', 'return p[x]'], ['p: *[255]u8, y: u8', 'return if y < x { p[y + 1] } else { 0 }'], ['p: *[255]u8, y: u8', 'return 0 when y > x\nreturn p[y]'], ['p: *[255]u8, y: u8', 'assert y == x\nreturn p[y]'],
    ['p: *[255]u8', 'let y: u16 = x\nreturn p[y]'], ['p: *[509]u8', 'let y: u16 = x\nreturn p[y + y]'], ['p: *[255]u8', 'let t = [x, x]\nreturn p[t[0]]'], ['p: *[255]u8', 'for i in x { let y = p[i] }\nreturn 0'], ['p: *[254]u8', 'let r: []u8 = p[..x]\nreturn 0'],
    ['c: bool', 'return x', 'u8#255'], ['c: bool', 'return if c { x } else { 3 }', 'u8#255'], ['c: bool', 'return max(x, 3)', 'u8#255'], ['c: u8', 'return min(x, c)', 'u8#255'], ['c: bool', 'return x & 255', 'u8#255'], ['c: bool', 'let y: u16 = x\nreturn y + 1', 'u16#256'], ['c: bool', 'let y: u16 = x\nreturn y * 2', 'u16#509'],
    ['c: u16', 'return c % (256 - n % 4)', 'u16#255'], ['c: bool', 'return (x, 1)', '(u8#255, u8)'], ['c: bool', 'return [x, x]', '[2]u8#255'], ['t: *u8#(256 - n % 4)', 'return t', '*u8#255'], ['t: *[4]u8#(256 - n % 4)', 'return t', '*[4]u8#255'], ['t: []u8#(256 - n % 4)', 'return t', '[]u8#255'],
    ['y: u16#(65536 - n % 4)', 'return y', 'u16#65535'], ['y: u32#(4294967296 - (n as u64) % 4)', 'return y', 'u32#4294967295'],
  ] as [string, string, string?][]) {
    test(`x: u8#(256 - n % 4), ${params} ; ${body.replace(/\n/g, ' ; ')} ; ${result}`, () => {
      const of = (is: string) => `x: u8#(256 - n % 4), ${params}) -> ${result} {\n${body}\n}`.replace(/\bn\b/g, is)
      expect(declared(`func f(comptime n: u32, ${of('n')}`)).toEqual([])
      expect(errorsOf(`func f(${of('(1:u32)')}`)).toEqual([])
    })
  }
  test('an element of an array that no number reaches has its own range', () => {
    expect(declared('func f(comptime n: u32, a: u32, w: *[3]u8) -> u8 {\nlet vs = [min(a, 0), min(a, 0), a % 2]\nreturn w[vs[1]]\n}')).toEqual([])
    expect(declared('func f(comptime n: u32, a: u32, w: *[1]u8) -> u8 {\nlet vs = [min(a, 0), min(a, 0), a % 2]\nreturn w[vs[2]]\n}')).toHaveLength(1)
  })
  test('a generic type of a type of n is not that of the number looked at', () => {
    const types = 'func Ring(comptime m: u32) -> type => (a: u8, items: [m]u8)\nfunc Box(comptime T: type) -> type => (r: *T)\n'
    expect(declared(`${types}func f(comptime n: u32, p: *Box(Ring(8)), q: *Box(Ring(n))) -> *Box(Ring(9)) => q`)).toEqual([])
  })
  test('an application is shown with what it is written with', () => {
    const types = 'func Ring(comptime m: u32) -> type => (a: u8, len: u32#m, items: [m]u8)\nfunc Two(comptime m: u32) -> type => (r: *Ring(m * 2))\n'
    expect(declared(`${types}func f(comptime n: u32, r: *Ring(n % 4 + 1)) -> *Ring(n % 4) => r`)).toEqual(['cannot assign *Ring(n % 4 + 1) to *Ring(n % 4)'])
    expect(declared(`${types}func f(comptime n: u32, r: *Ring(n + 1)) -> *Ring(n) => r`)).toEqual(['cannot assign *Ring(n + 1) to *Ring(n)'])
    expect(declared(`${types}func f(comptime n: u32, r: *Ring(n + 1)) -> bool => r.len`)).toEqual(['cannot assign u32#(n + 1) to bool'])
    expect(declared(`${types}func f(comptime n: u32, r: *Two(n + 1)) -> bool => r.r`)).toEqual(['cannot assign *Ring((n + 1) * 2) to bool'])
    expect(declared('func f(comptime n: u32, x: u32#(n % 4 + 2), p: *[1]u8) -> u8 => p[x]')[0]).toStartWith('index type u32#(n % 4 + 2) may exceed *[1]u8 bounds')
  })
  test('an element that may be none, for a variable of a range that n gives', () => {
    const f = 'func f(comptime n: u32#6, b: u32#n, i: u32#2, j: u32#1) -> u32 {\nlet t = [i, j, b]\nlet r: u32#n = 0\nr = t[8 / n] ?? j\nreturn r\n}\n'
    expect(declared(f)).toEqual([])
    expect(errorsOf(`${f}export func g(b: u32#3) -> u32 => f(3, b, 1, 0)`)).toEqual([])
  })
})

describe('random generics', () => {
  type By = { n: bigint; m: bigint; T: string } | null
  type Text = (by: By) => string
  const TYPES: Record<string, bigint> = { u8: 255n, u16: 65535n, u32: 4294967295n, 'u32#17': 16n }
  const CLASSES: Record<string, string[]> = { type: ['u8', 'u64', '[0]u8', 'bool', '(u16, [0]u32)', '*u8'], int: ['u8', 'i8', 'u16', 'u64'], eq: ['bool', 'u8', 'u512', '*u8'] }

  function made(seed: number) {
    const roll = rolls(seed)
    const pick = <T>(from: readonly T[]): T => from[roll(from.length)]
    const [N, M, C] = [roll(8) === 0 ? 'u512' : pick(Object.keys(TYPES)), pick(Object.keys(TYPES)), pick(Object.keys(CLASSES))]
    const most = N === 'u512' ? (1n << 512n) - 1n : TYPES[N]
    // The type of m may name n, and then m is at most n
    const within = N !== 'u512' && roll(4) === 0
    const typeM: Text = (by) => (within ? `u32#(${by ? `(${by.n}:${N})` : 'n'} + 1)` : M)
    const used: bigint[] = []
    const constant = (): string => {
      const c = pick([0, 1, 2, 3, 4, 8, 15, 16, 17, 63, 100, 254, 255, 256, 257, 300, 65535, 65536, MAX - 5, MAX - 4, MAX - 1, MAX])
      used.push(BigInt(c))
      return String(c)
    }
    const name = (of: 'n' | 'm'): Text => (by) => (by ? `(${by[of]}:${of === 'n' ? N : typeM(by)})` : of)
    const number = (depth = 2): Text => {
      // (a product past every type, and some bits of it)
      if (depth > 0 && roll(N === 'u512' ? 2 : 16) === 0) {
        const [of, times, down] = [name('n'), 2 + roll(5), [roll(512), roll(512)]]
        return (by) => `(((${Array.from({ length: times }, () => of(by)).join(' * ')}) >> ${down[0]}) >> ${down[1]})`
      }
      const kind = roll(depth === 0 ? 4 : 11)
      if (kind < 3) return name(roll(4) === 0 ? 'm' : 'n')
      if (kind === 3) {
        const c = constant()
        return () => c
      }
      if (kind === 9) {
        // (a wider type, where more steps fit)
        const [of, to] = [number(depth - 1), pick(['i64', 'u64'])]
        return (by) => `(${of(by)} as ${to})`
      }
      if (kind === 10) {
        const of = number(depth - 1)
        return (by) => `(-${of(by)})`
      }
      const [a, b] = [number(depth - 1), number(depth - 1)]
      const op = pick(['+', '+', '+', '-', '*', '/', '%', '>>', '<<', '&', 'min', 'max'])
      if (op.length === 3) return (by) => `${op}(${a(by)}, ${b(by)})`
      return (by) => `(${a(by)} ${op} ${b(by)})`
    }
    const T: Text = (by) => by?.T ?? 'T'
    const size = (): Text => (roll(4) === 0 ? (by) => `sizeof(${T(by)})` : number())
    const element = (): Text => pick<Text>([T, () => 'u8', () => 'u32', (by) => `*${T(by)}`, (by) => `(${T(by)}, u8)`])
    const wide = pick(['u8', 'u16', 'u32', 'u64'])
    // (a range that is all of its type where n is 8, and not where it is less)
    const eighth = wide === 'u64' || roll(4) > 0 ? 0 : { u8: 5, u16: 13, u32: 29 }[wide as 'u8']
    const [len, bound, of, other] = [size(), eighth ? (roll(2) ? (by: By) => `((${name('n')(by)} as u64) * ${2 ** eighth})` : (by: By) => `(${2 ** (eighth + 3)} - (${name('n')(by)} as u64) % 4)`) : number(), element(), number()]
    // The struct, whose other fields leave its lengths less room
    const fields = pick<Text[]>([
      [(by) => `len: ${wide}#(${bound(by)})`, (by) => `items: [${len(by)}]${of(by)}`],
      [(by) => `items: [${len(by)}]${of(by)}`, (by) => `len: ${wide}#(${bound(by)})`, (by) => `more: [${other(by)}]u8`],
      [(by) => `len: ${wide}#(${bound(by)})`, (by) => `items: *[${len(by)}]${of(by)}`],
      [(by) => `len: ${wide}#(${bound(by)})`, (by) => `items: [${len(by)}][2]${of(by)}`],
    ])
    // Written in place, or as a generic type of its own
    const applied = roll(2) === 0
    const struct: Text = (by) => (applied && !by ? 'S(n, m, T)' : `(${fields.map((f) => f(by)).join(', ')})`)
    const short = 1 + roll(3)
    const params: [string, Text][] = [
      ['v', (by) => `*mut ${struct(by)}`],
      ['p', (by) => `*mut [${len(by)}]${of(by)}`],
      ['q', (by) => `*[${other(by)}]u8`],
      ['i', (by) => `${wide}#(${bound(by)})`],
      ['a', () => 'u32'],
      ['b', () => 'u32'],
      ['c', () => 'u8'],
      ['d', () => 'i32'],
      ['s', () => '[]u8'],
      ['t', () => '[]u8'],
      ['w', () => `*[${short}]u8`],
    ]
    // (the type of m is legal, which by hand nothing else would ask)
    if (within) params.push(['e', typeM])
    // An array of values each with a range of its own, one picked by a
    // number, and a bound that cancels, mostly to 0
    const ranged = () => pick(['c', 'a', 'c & 1', 'min(a, 0)', 'b % 2', 'min(b, 1)', 'a & 3', '0', 'c >> 7'])
    const held = [ranged(), ranged(), ranged()]
    const picked = (): Text => {
      const [z, at] = [number(1), roll(12)]
      return (by) => (at < 3 ? `vs[${at}]` : `vs[${z(by)} % 3]`)
    }
    const nothing = (): Text => {
      const z = number(roll(2))
      const form = roll(4)
      return (by) => (form === 0 ? `(${z(by)} * 0)` : `(${z(by)} - ${z(by)}${form === 1 ? ' + 1' : ''})`)
    }
    // An index as small as `w` is long, for some numbers
    const small = (depth = 2): Text => {
      const kind = roll(depth === 0 ? 4 : 8)
      if (kind < 2) return picked()
      if (kind < 4) {
        const is = pick(['a', '(c & 1)', '(a & 3)', eighth ? `(i >> ${eighth})` : 'i', '(b % 2)'])
        return () => is
      }
      const x = small(depth - 1)
      if (kind < 6) {
        // (or a value of two: an element that may be none, or a branch)
        const [z, form] = [small(0), roll(4)]
        return (by) => (form < 2 ? `(${x(by)} * ${x(by)})` : form === 2 ? `(${x(by)} ?? ${z(by)})` : `(if b < 9 { ${x(by)} } else { ${z(by)} })`)
      }
      const [y, op] = [roll(2) ? small(depth - 1) : number(0), pick(['+', '*', '%', '>>', '&', 'min'])]
      return (by) => (op === 'min' ? `min(${x(by)}, ${y(by)})` : `(${x(by)} ${op} ${y(by)})`)
    }
    // A number written in the types, a little more or less: what it is
    // compared with is the same number (#704)
    const beside = (): Text => {
      const [is, by_] = [pick([len, bound, other, bound]), pick(['', ' + 1', ' + 1', ' - 1', ' + 2', ' * 2'])]
      return (by) => `(${is(by)}${by_})`
    }
    const value = (depth = 1): Text => {
      const kind = roll(depth === 0 ? 8 : 13)
      if (kind === 12) return beside()
      if (kind < 6) {
        const is = pick(['a', 'b', 'c', 'i', 'v.len', 'd', 'a', 'q.len', 'p.len', 'i'])
        return () => is
      }
      if (kind < 8) return number(1)
      const [x, y, op] = [value(depth - 1), value(depth - 1), pick(['+', '-', '*', '/', '%', '&', '>>', 'min', 'max'])]
      return (by) => (op.length === 3 ? `${op}(${x(by)}, ${y(by)})` : `(${x(by)} ${op} ${y(by)})`)
    }
    let fresh = 0
    // An array held by value as long as a number says: its elements are in the
    // ranges of what it is given, or of what a condition says
    const array = (): Text => {
      const [local, long, less, form] = [`x${fresh++}`, name(roll(4) ? 'n' : 'm'), pick(['', '', ' - 8', ' - 2', ' + 1', ' / 2']), roll(4)]
      const [value, at, z] = [pick(held), pick(['0', '1', '2', '40']), number(0)]
      const length: Text = (by) => `${long(by)}${less}`
      if (form === 0) return (by) => `let ${local}: [${length(by)}]u32 = [a; ${length(by)}]\nif ${local}[0] < 1${at === '1' ? ` && ${local}[1] < 1` : ''} {\nlet y${local}: [${length(by)}]u32#1 = ${local}\n}`
      const given: Text = form === 1 ? () => 'vs' : (by) => `[${value}; ${length(by)}]`
      return (by) => `let ${local}: [${length(by)}]u32 = ${given(by)}\nlet y${local}: u8 = w[${local}[${form === 3 ? `${z(by)} % 3` : at}]]`
    }
    const statement = (depth = 1): Text => {
      const kind = roll(depth === 0 ? 15 : 24)
      const [x, y, z] = [value(), value(), roll(3) === 0 ? beside() : number(1)]
      const local = `x${fresh++}`
      const to = pick(['u8', 'u16', 'u32', 'u64'])
      if (kind < 2) return (by) => `v.len = ${x(by)}`
      if (kind === 2) return (by) => `let ${local}: ${to}#(${z(by)}) = ${x(by)}`
      if (kind === 3) return (by) => `let ${local}: ${to} = ${x(by)}`
      if (kind === 4) {
        const range = pick<Text>([(by) => `${x(by)}..${y(by)}`, (by) => `0..${y(by)}`, (by) => `${x(by)}..q.len`])
        return (by) => `let ${local}: []u8 = q[${range(by)}]`
      }
      if (kind === 5) return (by) => `let ${local}: u8 = q[${x(by)}]`
      if (kind === 6) return (by) => `let ${local}: *[${z(by)}]u8 = q`
      if (kind === 7) return (by) => `let ${local}: *[${z(by)}]${of(by)} = p`
      if (kind === 8) return (by) => `let ${local} = take(${x(by)} as u32, q[0..${y(by)}])`
      if (kind === 9 || kind === 20) {
        const at = small()
        return (by) => `let ${local}: u8 = w[${at(by)}]`
      }
      if (kind === 10) {
        const [at, put] = [picked(), small()]
        return (by) => `${at(by)} = ${put(by)}`
      }
      if (kind === 11) {
        // (a range it is assigned to, at once or later)
        const [put, range, first] = [small(), roll(2) ? nothing() : number(0), roll(2)]
        return (by) => (first ? `let ${local}: u32#(${range(by)}) = ${put(by)}` : `let ${local}: u32#(${range(by)}) = 0\n${local} = ${put(by)}`)
      }
      if (kind === 12) return array()
      // An element of a slice, or of an array, whose index is compared with
      // its length, or with a number (#693)
      const list = pick(['s', 's', 'q', 'r'])
      const at = pick<Text>([x, x, x, z, (by) => `${x(by)} + 1`, (by) => `${x(by)} - 1`, (by) => `${x(by)} - ${z(by)}`])
      // (an address or a range is an optional where no number proves it)
      const read = pick<Text>([
        (by) => `let ${local}: u8 = ${list}[${at(by)}]`,
        (by) => `let ${local}: u8 = ${list}[${at(by)}]`,
        (by) => `let ${local} = &${list}[${at(by)}]\n${local} = none`,
        (by) => `let ${local} = ${list}[${at(by)}..]\n${local} = none`,
      ])
      if (kind === 13) return read
      if (kind === 14) {
        const most = pick<Text>([() => `${list}.len`, () => `${list}.len`, () => `${list}.len`, z])
        // (and what a number says of it, which lets one a number below it be proven: #763)
        const least = pick<Text>([() => '', () => '', (by) => ` && ${x(by)} > 0`, (by) => ` && ${x(by)} >= ${z(by)}`, (by) => ` && ${x(by)} != 0`])
        const c: Text = (by) => `${x(by)} ${op} ${most(by)}${least(by)}`
        const op = pick(['<', '<', '<', '<='])
        const form = pick<Text>([(by) => `assert ${c(by)}\n${read(by)}`, (by) => `while ${c(by)} {\n${read(by)}\nbreak\n}`, (by) => `return when !(${c(by)})\n${read(by)}`, (by) => `if ${c(by)} { ${read(by)} }`, (by) => `if true { for k${local} in ${most(by)} { let ${local}: u8 = ${list}[k${local}] } }`])
        return form
      }
      const inner = statement(depth - 1)
      if (kind === 15 || kind === 16) {
        const [side, than, op, also] = [small(1), roll(3) ? nothing() : number(0), pick(['<', '<', '<=', '==']), pick(['', '', ' && a < 3', ' && i < b'])]
        const form = roll(3)
        return (by) => (form === 0 ? `assert ${side(by)} ${op} ${than(by)}\n${inner(by)}` : `if ${side(by)} ${op} ${than(by)}${also} {\n${inner(by)}\n}`)
      }
      if (kind === 17) return (by) => `if ${x(by)} < ${y(by)} {\n${inner(by)}\n}`
      if (kind === 18) return (by) => `for k${local} in ${z(by)} {\nlet y${local}: u8 = q[k${local}]\n${inner(by)}\n}`
      if (kind === 21) return (by) => `while ${x(by)} < ${y(by)} {\n${inner(by)}\nbreak\n}`
      if (kind === 22) return (by) => `for k${local}, _ in s {\nlet y${local}: u8 = s[k${local}]\n${inner(by)}\n}`
      if (kind === 23) return (by) => `while ${x(by)} >= ${y(by)} {\na += 1\n}\n${inner(by)}`
      return (by) => `assert ${x(by)} <= ${y(by)}\n${inner(by)}`
    }
    const body = Array.from({ length: 1 + roll(3) }, () => statement())
    const typed: Text = (by) => params.map(([p, type]) => `${p}: ${type(by)}`).join(', ')
    const text = (by: By, extra = ''): string => {
      const type = applied && !by ? `func S(comptime n: ${N}, comptime m: ${typeM(null)}, comptime T: type) -> type => (${fields.map((f) => f(null)).join(', ')})\n` : ''
      const comptime = by ? '' : `comptime n: ${N}, comptime m: ${typeM(null)}, comptime T: ${C}, `
      return `func take(x: u32, s: []u8) -> u32 => x\n${type}func f(${comptime}${typed(by)}) {\nlet vs: [3]u32 = [${held.join(', ')}]\n${extra}let r: []u8 = t[..${other(by)}] ?? t\n${body.map((s) => s(by)).join('\n')}\n}`
    }
    const used_ = (by: Exclude<By, null>, extra: string) =>
      `${text(null, extra)}\nexport func run(${typed(by)}) { f(${by.n}, ${by.m}, ${by.T}, ${params.map(([p]) => p).join(', ')}) }`
    // Every small number, and those around each edge: of the parameter's
    // type, of each constant, and of what memory holds
    const around = (most: bigint) => {
      const powers = most < 1n << 64n ? [] : Array.from({ length: 64 }, (_, k) => 1n << BigInt(k * 8))
      const near = [...powers, 0n, most, 4294967295n, 4294967291n, 4294967287n, 2147483648n, 1073741824n, 256n, 65536n, ...used].flatMap((c) => [c - 1n, c, c + 1n, c / 2n, most - c])
      return [...new Set([...Array.from({ length: 10 }, (_, k) => BigInt(k)), ...near])].filter((c) => c >= 0n && c <= most)
    }
    // (all the small ones, and some 40 of the others)
    const every = around(most)
    const [step, from] = [Math.ceil(every.length / 40), roll(1000)]
    const ns = every.filter((n, i) => n < 10n || (i + from) % step === 0)
    const tries = ns.flatMap((n) => {
      const [top, ms] = within ? [n, [n, n / 2n, 0n]] : [TYPES[M], around(TYPES[M])]
      return [n <= top ? n : ms[0], ms[roll(ms.length)]].map((m) => ({ n, m, T: pick(CLASSES[C]) }))
    })
    return { text, use: used_, tries, roll }
  }

  const count = Number(process.env.GENERIC_DECLARED ?? 120)
  const first = Number(process.env.GENERIC_DECLARED_SEED ?? 1)
  test('a refused declaration has no instance that is right', () => {
    let refused = 0
    for (let seed = first; seed < first + count; seed++) {
      const { text, tries } = made(seed)
      const source = text(null)
      const said = declared(source)
      if (said.length === 0) continue
      refused++
      for (const by of tries) {
        if (errorsOf(text(by)).length === 0) throw new Error(`seed ${seed}: refused (${said.join('; ')}), and right for n = ${by.n}, m = ${by.m}, T = ${by.T}:\n${source}\nby hand:\n${text(by)}`)
      }
    }
    expect(refused).toBeGreaterThan(count / 5)
    expect(refused).toBeLessThan(count)
  }, 60_000 + count * 2000)

  // An instance's errors are the same beside a mistake of the body's (#428)
  test('a mistake in a body hides no error of an instance, and adds none', () => {
    let seen = 0
    for (let seed = first; seed < first + count; seed++) {
      const { text, use, tries, roll } = made(seed)
      if (errorsOf(text(null)).length > 0) continue
      const by = tries[roll(tries.length)]
      const said = (extra: string) =>
        program({ main: use(by, extra) }).said.filter((e) => e.message !== "unknown identifier 'nope'").map((e) => `${e.line} ${e.message}`)
      const [plain, beside] = [said('let z = 0\n'), said('let z = nope\n')]
      if (plain.length > 0) seen++
      // and it is right where the function written by hand is
      const hand = errorsOf(text(by))
      if ((plain.length > 0) !== (hand.length > 0)) throw new Error(`seed ${seed}: ${JSON.stringify({ plain, hand }, null, 1)}\n${use(by, '')}\nby hand:\n${text(by)}`)
      if (plain.join('\n') !== beside.join('\n')) throw new Error(`seed ${seed}: ${JSON.stringify({ plain, beside }, null, 1)}\n${use(by, '')}`)
    }
    expect(seen).toBeGreaterThan(count / 20)
  }, 60_000 + count * 1000)
})

// Each error is said once, in both orders of declaration, and by the module
// that has it
describe('an instance of a refused generic says what its arguments make wrong (#428)', () => {
  const g = 'func g(comptime T: type, x: u32) -> u32 {\nlet y = nope\nlet a: *[sizeof(T)]u8 = 64 as *[4]u8\nreturn x\n}'
  const use = 'export func f(x: u32) -> u32 => g(u8, x) + g(u32, x)'
  const nope = { message: "unknown identifier 'nope'" }
  const length = { message: 'cannot assign *[4]u8 to *[1]u8, in g(T = u8)' }

  test('in both orders', () => {
    expect(program({ main: `${g}\n${use}` }).said).toEqual([{ file: 'main', line: 2, ...nope, from: [] }, { file: 'main', line: 3, ...length, from: ['main:6'] }])
    expect(program({ main: `${use}\n${g}` }).said).toEqual([{ file: 'main', line: 3, ...nope, from: [] }, { file: 'main', line: 4, ...length, from: ['main:1'] }])
  })

  test('across modules', () => {
    const { said } = program({ main: `import "./lib" "g" func g(comptime T: type, x: u32) -> u32\n${use}`, lib: `export ${g}` })
    // (and in the file that asks, where an editor shows it: at each call that
    // the generic is refused, and at the one whose argument is wrong, that)
    const refused = { file: 'main', line: 2, message: "g is refused where it is declared (lib.ents:2:9): unknown identifier 'nope'", from: [] }
    expect(said).toEqual([refused, refused, { file: 'main', line: 2, message: 'g(T = u8) cannot be instantiated: cannot assign *[4]u8 to *[1]u8 (lib.ents:3:25)', from: [] }, { file: 'lib', line: 2, ...nope, from: [] }, { file: 'lib', line: 3, ...length, from: ['main:2'] }])
  })

  // (#738: the call is all its author may see)
  test('a module that asks for an instance of one is told that it is refused', () => {
    const { said } = program({ main: 'import "./lib" "g" func g(comptime n: u8, p: *[n]u8) -> u8\nexport func f(p: *[5]u8) -> u8 => g(5, p)', lib: 'export func g(comptime n: u8, p: *[n]u8) -> u8 => p[300]' })
    const why = 'index 300 out of bounds for *[n]u8'
    expect(said).toEqual([{ file: 'main', line: 2, message: `g is refused where it is declared (lib.ents:1:53): ${why}`, from: [] }, { file: 'lib', line: 1, message: why, from: [] }])
  })

  test('and nothing more of a statement that is refused', () => {
    expect(errorsOf('func f(comptime n: u32, p: *[n]u32) -> bool => p[4]\nexport func g(p: *[2]u32) -> bool => f(p)')).toEqual(['cannot assign u32 to bool'])
  })

  test('nor what its types make wrong, which the declaration is asked', () => {
    expect(errorsOf('func f(comptime T: type, x: T, y: u64) -> u32 {\nlet z = nope\nreturn y\n}\nexport func g(y: u64) -> u32 => f(1:u8, y)')).toEqual(["unknown identifier 'nope'", 'cannot assign u64 to u32'])
  })
})

describe('the type of a comptime parameter may name the others (8.7)', () => {
  const f = 'func f(comptime n: u32, comptime m: u32#(n + 1), x: u16) -> u32 => x + m\n'
  const G = 'func G(comptime n: u32, comptime m: u32#(n + 1)) -> type => (a: [n]u8, b: [m]u8)\n'
  for (const [name, source, errors] of [
    ['written', `${f}export func g(x: u16) -> u32 => f(300, 200, x)`, []],
    ['past it', `${f}export func g(x: u16) -> u32 => f(100, 200, x)`, ['argument 2: cannot assign int(200) to u32#101']],
    ['a later one', 'func f(comptime m: u32#(n + 1), comptime n: u32, x: u16) -> u32 => x + m\nexport func g(x: u16) -> u32 => f(200, 300, x)', []],
    ['found from arguments', 'func f(comptime n: u32, comptime m: u32#(n + 1), p: *[n]u8, q: *[m]u8) -> u32 => p.len + q.len\nexport func g(p: *[300]u8, q: *[200]u8) -> u32 => f(p, q)', []],
    ['found, and past it', 'func f(comptime n: u32, comptime m: u32#(n + 1), p: *[n]u8, q: *[m]u8) -> u32 => p.len + q.len\nexport func g(p: *[300]u8, q: *[200]u8) -> u32 => f(q, p)', ["cannot infer m for 'f': the argument gives 300, which is not a u32#201"]],
    ['the size of a type', 'func f(comptime T: type, comptime m: u32#(sizeof(T) + 1), x: T) -> u32 => m\nexport func g(x: u64) -> u32 => f(u64, 8, x)', []],
    ['from a generic', `${f}func h(comptime k: u32, x: u16) -> u32 => f(k, k, x) + f(k + 200, 200, x)\nexport func g(x: u16) -> u32 => h(300, x)`, []],
    ['of a generic type', `${G}export func g(p: *G(300, 200)) -> u32 => p.a.len`, []],
    ['of a generic type, past it', `${G}export func g(p: *G(200, 300)) -> u32 => p.a.len`, ["argument 2 of 'G': cannot assign int(300) to u32#201"]],
    ['its own', 'func f(comptime m: u32#(m + 1), x: u16) -> u32 => x + m', ["the type of comptime parameter 'm' needs its own number"]],
    ['round', 'func G(comptime m: u32#(n + 1), comptime n: u32#(m + 1)) -> type => (a: [n]u8, b: [m]u8)', ["the type of comptime parameter 'm' needs its own number", "the type of comptime parameter 'n' needs its own number"]],
  ] as [string, string, string[]][]) test(name, () => expect(declared(source)).toEqual(errors))
})

describe('an error of a signature that waits for its types says what it is required from (#386)', () => {
  const lib = 'func hash(x: u32) -> u32 => x\nfunc Box(comptime K: type, comptime h: (K) -> u32) -> type => (k: K)\nfunc Wrap(comptime K: type) -> type => (b: Box(K, hash))'
  const needs = (K: string) => `'hash' is (u32) -> u32, but 'Box' needs h: (${K}) -> u32, in Wrap(${K})`

  test('in both orders, for each use that is wrong', () => {
    const uses = 'type Good = Wrap(u32)\ntype Bad = Wrap(u64)\ntype Worse = Wrap(u16)'
    expect(program({ main: `${lib}\n${uses}` }).said).toEqual([
      { file: 'main', line: 3, message: needs('u64'), from: ['main:5'] },
      { file: 'main', line: 3, message: needs('u16'), from: ['main:6'] },
    ])
    expect(program({ main: `${uses}\n${lib}` }).said).toEqual([
      { file: 'main', line: 6, message: needs('u64'), from: ['main:2'] },
      { file: 'main', line: 6, message: needs('u16'), from: ['main:3'] },
    ])
  })

  test('across modules', () => {
    const { said } = program({ main: 'import "./lib" "Wrap" func Wrap(comptime K: type) -> type\ntype Bad = Wrap(u64)\nexport func f(p: *Bad) -> u32 => 1', lib: lib.replace('func Wrap', 'export func Wrap') })
    const there = `Wrap(u64) cannot be applied: ${needs('u64').replace(', in Wrap(u64)', '')} (lib.ents:3:58)`
    expect(said).toEqual([{ file: 'main', line: 2, message: there, from: [] }, { file: 'lib', line: 3, message: needs('u64'), from: ['main:2'] }])
  })

  // The other checks that wait for a type declared further down
  for (const [name, source, message, from] of [
    ['a class', 'func Num(comptime T: int) -> type => (a: T)\nfunc W(comptime K: type) -> type => (a: K, b: Num(Late))\ntype Bad = W(u64)\ntype Late = (x: u8)', "'Num' needs T: int, and Late is not int, in W(u64)", 'main:3'],
    ['a size', 'func W(comptime n: u32) -> type => (a: [n]u8, b: Late)\ntype Bad = W(4294967295)\ntype Late = (x: u32)', 'type (a: [4294967295]u8, b: Late) is too large: 4294967299 bytes, more than the 4294967295 a 32-bit memory addresses, in W(4294967295)', 'main:2'],
    ['the elements of a terminated array', 'func W(comptime T: type) -> type => (a: *[!]T)\ntype Bad = W(Late)\ntype Late = (x: u32)', '*[!]Late: the elements of a terminated array are integers or pointers, which end it where they are zero, in W(Late)', 'main:2'],
  ]) {
    test(name, () => expect(program({ main: source }).said.map((e) => [e.message, e.from])).toEqual([[message, [from]]]))
  }
})

describe('constants of a type parameter (#430, #432)', () => {
  const at = (value: string) => `func f(comptime T: int, x: T) -> T => ${value}`
  test('one that does not fit every type of the class is refused where it is written', () => {
    for (const value of ['x / 256', 'x << 8', 'x + (500 << 2)', '(500:T) << x']) expect([value, declared(at(value)).length]).toEqual([value, 1])
    expect(declared(at('x / 0'))).toHaveLength(1)
  })
  // It wraps to a 0 of T in some types, which traps where it divides as any
  // zero of a type does, when the program runs
  test('a divisor cast to T is a value of T, in the declaration and in an instance', () => {
    for (const value of ['x / (256 as T)', 'x / ((256 as T) + (0 as T))']) expect([value, declared(`${at(value)}\nexport func g(x: u8) -> u8 => f(x)`)]).toEqual([value, []])
  })
  test('a constant shifted by a T is an i32, which is no T', () => {
    expect(declared('func f(comptime T: int, n: T) -> T => 500 << n\nexport func g(n: u8) -> u8 => f(n)')).toEqual(['cannot assign i32 to T'])
  })
})

// Which instances a body asks for is the same each time it is checked
test('a body checked again leaves no instance that nothing calls (#440)', () => {
  const size = 'func size(comptime T: type, p: *[sizeof(T) + 1]u8) -> u32 => p.len\n'
  for (const use of ['export func f(p: *[2]u8) -> u32 => size(u8, p)', 'func h(comptime T: type, p: *[sizeof(T) + 1]u8) -> u32 { let n = size(T, p)\nreturn n }\nexport func f(p: *[2]u8) -> u32 => h(u8, p)']) {
    for (const source of [size + use, `${use}\n${size}`]) {
      const { said, wat } = program({ main: source })
      expect(said).toEqual([])
      expect([...wat().matchAll(/\(func \$(size\S*)/g)].map((m) => m[1])).toEqual(['size<u8>'])
    }
  }
})
