// An address in data is a constant: what a global's initializer, and a value
// in data, can be worked out from (reference 3.3, Addresses in Static Storage)

import { describe, expect, test } from 'bun:test'
import { typecheck } from './checker'
import { parse } from './parser'
import { runTestsOfSource, wasmOfSource, watOfSource } from './test-utils'

const errs = (source: string) => {
  const { module } = parse(source)
  if (!module) throw new Error('parse error')
  return typecheck(module, { includeTests: false }).errors.map((e) => e.message)
}

// Each wasm global's name and its initializer
const globals = (source: string) =>
  [...watOfSource(source).matchAll(/\(global \$(\S+) \(mut \w+\) \((\w+)\.const (\S+)\)\)/g)].map(([, name, type, value]) => `${name} ${type} ${value}`)

const message = 'global initializer must be a compile-time constant'

describe('an address in data is a constant initializer', () => {
  test('elements, fields, rows and casts', () => {
    expect(globals(`
      type Board = (count: u32, seats: [4]i32, at: (x: i32, y: i32), rows: [2][3]u16)
      data arena = mut [0:i32; 64]
      data board: *mut Board = mut (3, [0; 4], (5, 6), [[0; 3], [0; 3]])
      data grid = [[1:i32, 2, 3], [4, 5, 6]]
      global one = &arena[1]
      global maybe: ?*mut i32 = &arena[2]
      global lands = (arena as u32 + 128) as [*]mut i32
      global rest = (arena as [*]mut i32) + 32
      global back = ((&arena[3]) as [*]mut i32) - 1
      global first = arena.ptr
      global y = &board.at.y
      global seats = &board.seats
      global seat = &board.seats[2]
      global deep = &board.rows[1][2]
      global row: *[3]i32 = &grid[1]
      global cell = &grid[1][2]
    `)).toEqual([
      'one i32 12', 'maybe i32 16', 'lands i32 136', 'rest i32 136', 'back i32 16', 'first i32 8',
      'y i32 288', 'seats i32 268', 'seat i32 276', 'deep i32 302', 'row i32 316', 'cell i32 324',
    ])
  })

  test('ranges, views and lengths', () => {
    expect(globals(`
      type Pt = (x: i32, y: i32)
      data arena = mut [0:i32; 64]
      global head = arena[..4]
      global tail: ?[]i32 = arena[4..]
      global many = ((arena as [*]mut i32) + 8)[2..6]
      global bytes = arena.u8
      global some = arena[1..3].u8
      global points = view(Pt, arena[..5])
      global fixed = view(Pt, arena)
      global n: u32 = arena[1..3].len
      global at = arena[1..3].ptr
      global all = arena as []i32
    `)).toEqual([
      'head_ptr i32 8', 'head_len i32 4', 'tail_ptr i32 24', 'tail_len i32 60', 'many_ptr i32 48', 'many_len i32 4',
      'bytes i32 8', 'some_ptr i32 12', 'some_len i32 8', 'points_ptr i32 8', 'points_len i32 2', 'fixed i32 8',
      'n i32 2', 'at i32 12', 'all_ptr i32 8', 'all_len i32 64',
    ])
  })

  test('data of a slice type: an index or a range out of it is none', () => {
    expect(globals(`
      data s: []u8 = "hello"
      global n: u32 = s.len
      global e: ?*u8 = &s[4]
      global past: ?*u8 = &s[5]
      global part: ?[]u8 = s[1..3]
      global over: ?[]u8 = s[3..6]
      global whole = s[..]
    `)).toEqual([
      'n i32 5', 'e i32 12', 'past i32 0', 'part_ptr i32 9', 'part_len i32 2', 'over_ptr i32 0', 'over_len i32 0',
      'whole_ptr i32 8', 'whole_len i32 5',
    ])
  })

  test('arithmetic on the number an address is', () => {
    expect(globals(`
      data pad = [0:u8; 100]
      data a = [1:u8, 2, 3, 4]
      data b = [1:u32]
      global page: u32 = (a as u32) >> 2
      global up: u32 = (a as u32 + 15) & 0xFFFFFFF0
      global most = max(a as u32, 4096)
      global gap = (b as u32) - (a as u32)
      global wide: u64 = a as u64
      global low: u8 = (a as u32 + 200) as u8
      global minus: i32 = -(a as i32)
      global half = (a as u32) / 2
      global real: f64 = (a as u32) to f64
    `)).toEqual([
      'page i32 27', 'up i32 112', 'most i32 4096', 'gap i32 4', 'wide i64 108', 'low i32 52', 'minus i32 -108',
      'half i32 54', 'real f64 108',
    ])
  })

  test('tuples, arrays, structs and enums of addresses', () => {
    expect(globals(`
      enum M { No, At(p: *u8, n: u32), In([]u8) }
      type Pair = (p: *u8, s: []u8)
      data a = [1:u8, 2, 3]
      global t: (*u8, []u8) = (&a[1], a[..2])
      global pair: Pair = Pair(&a[2], a[1..])
      global both: [2]*u8 = [&a[1], &a[2]]
      global m = At(&a[1], a as u32 + 2)
      global i: M = In(a[1..])
    `)).toEqual([
      't_0 i32 9', 't_1_ptr i32 8', 't_1_len i32 2', 'pair_p i32 10', 'pair_s_ptr i32 9', 'pair_s_len i32 2',
      'both_0 i32 9', 'both_1 i32 10', 'm_tag i32 1', 'm_0 i32 9', 'm_1 i32 10', 'i_tag i32 2', 'i_0 i32 9', 'i_1 i32 2',
    ])
  })

  test('empty data, terminated data and literals written in place', () => {
    expect(globals(`
      data none_yet: []u8 = []
      data zero = [0:u8; 0]
      data z: *[!]u8 = "hi"
      global a = none_yet[..]
      global b = zero[0..0]
      global c: *[!]u8 = z
      global d = z as [*]u8 + 1
      global e = "hello"[1..3]
      global f = (&[1:i32, 2, 3])[1..]
      global g = "abc".ptr
    `)).toEqual([
      'a_ptr i32 8', 'a_len i32 0', 'b_ptr i32 8', 'b_len i32 0', 'c i32 8', 'd i32 9',
      'e_ptr i32 12', 'e_len i32 2', 'f_ptr i32 20', 'f_len i32 2', 'g i32 28',
    ])
  })

  test('the empty range at the end of memory starts where its start computes, at 2^32, which wraps to 0', () => {
    expect(globals(`
      data a @ 0xFFFFFFF8 = [1:u8, 2, 3, 4, 5, 6, 7, 8]
      global end = a[8..]
      global next: i64 = (a as i32) + 1
    `)).toEqual(['end_ptr i32 0', 'end_len i32 0', 'next i64 -7'])
  })

  test('the module is the one with the addresses written as numbers', async () => {
    const program = (second: string, head: string) => `
      data arena = mut [0:i32; 8]
      global second: *mut i32 = ${second}
      global head: []i32 = ${head}
      export func f() -> i32 => second.* + head.len as i32 + arena[0]`
    expect(await wasmOfSource(program('&arena[1]', 'arena[2..5]')))
      .toEqual(await wasmOfSource(program('12 as *mut i32', '(16 as [*]i32, 3)')))
  })

  test('an untyped string is laid out where it is declared, as with its type (#474)', async () => {
    const program = (type: string) => `global name${type} = "abc"
      data table = [1:u16, 2, 3]
      export func f() -> u32 => table[1] + name[0]`
    expect(await wasmOfSource(program(''))).toEqual(await wasmOfSource(program(': *[3]u8')))
  })
})

describe('what is no constant initializer', () => {
  const a = 'data a = [1:u8, 2, 3]\n'

  test('an index or a range outside the data is its own error, said once', () => {
    expect(errs(`${a}global g = &a[3]`)).toEqual(['index 3 out of bounds for *[3]u8'])
    expect(errs(`${a}global g = &a[-1]`)).toEqual(['index -1 out of bounds for *[3]u8'])
    expect(errs(`${a}global g = a[1..5]`)).toEqual(['range 1..5 is out of bounds for *[3]u8'])
    expect(errs(`${a}data d: *[1][]u8 = [a[1..5]]`)).toEqual(['range 1..5 is out of bounds for *[3]u8'])
  })

  test('a mutable address of constant data', () => {
    expect(errs(`${a}global g: *mut u8 = &a[1]`)).toEqual(['cannot assign *u8 to *mut u8'])
    expect(errs(`${a}global g: []mut u8 = a[..1]`)).toEqual(['cannot assign []u8 to []mut u8'])
  })

  test('a load, a call, another global, data below', () => {
    for (const value of ['a[1]', 'rows[1]', '&rows[1][0]', 'p.*', '&a[i]', 'next()[1..]', 'a[..i]', 'i + (a as u32)']) {
      expect(errs(`${a}data rows: *[2]*[2]u8 = [[1, 2], [3, 4]]\ndata p = 5:u8\nglobal i: u32 = 1\nfunc next() -> *[3]u8 => a\nglobal g = ${value}`)).toEqual([message])
    }
    expect(errs('global g = &later[1]\ndata later = [1:u8, 2]')).toEqual(["unknown identifier 'later'"])
  })

  test('an operation that could trap on the address', () => {
    for (const value of ['100 / (a as u32)', '100 % (a as u32)', '(a as i32) / -1', '((a as u32) to f64) to u32']) {
      expect(errs(`${a}global g = ${value}`)).toEqual([message])
    }
  })

  test('an address is no def, length or comptime argument, and a length is', () => {
    const def = 'def value must be a compile-time constant'
    expect(errs(`${a}def d = &a[1]`)).toEqual([def])
    expect(errs(`${a}def d = (a as u32) + 1`)).toEqual([def])
    expect(errs(`${a}def d = a[1..].ptr`)).toEqual([def])
    expect(errs(`${a}func f(p: *[a as u32]u8) -> u32 => 1`)).toEqual(['array length must be a compile-time constant'])
    expect(errs(`${a}data s: []u8 = "hello"\ndef n = a[1..].len\ndef m = s.len\nglobal g = [0:u8; n]\nfunc f(p: *[m]u8) -> u32 => p[4]`)).toEqual([])
  })
})

describe('an address in data as a value in data', () => {
  test('pointers, slices, numbers and fields', async () => {
    const result = await runTestsOfSource(`
      type Link = (p: *u8, s: []u8, at: u32, o: ?*u8)
      data a = [1:u8, 2, 3, 4]
      data rows: *[4][]u8 = [a[1..], a[..2], a.u8, "pqrs"[1..]]
      data list: [][]u8 = [a[3..], "xy"]
      data ps: *[2]*u8 = [&a[1], &a[2]]
      data link: *Link = (&a[3], a[1..3], a as u32 + 1, &a[2])
      data fixed: *[1][]u8 = [4096 as *[4]u8]
      test "laid out" {
        assert rows[0].len == 3 && (rows[0][0] ?? 0) == 2
        assert rows[1].len == 2 && rows[2].len == 4
        assert rows[3].len == 3 && (rows[3][0] ?? 0) == 'q'
        assert (list[0] ?? "").len == 1
        assert ps[0].* == 2 && ps[1].* == 3
        assert link.p.* == 4 && link.s.len == 2 && link.at == (a as u32) + 1
        assert fixed[0].len == 4 && (fixed[0].ptr as u32) == 4096
      }`)
    expect(result.failed).toEqual([])
  })

  test('a name a local hides is the local', async () => {
    const result = await runTestsOfSource(`
      data a = [1:u8, 2, 3]
      data other = [7:u8, 8, 9]
      func hidden(a: *[3]u8) -> *[1]*u8 => &[&a[1]]
      func count(a: []u8) -> u32 => a[..].len
      test "the parameter's" {
        assert hidden(other)[0].* == 8
        assert count("hello") == 5
      }`)
    expect(result.failed).toEqual([])
  })

  test('through a global another module exports', async () => {
    const lib = `data shared = mut [1:i32, 2, 3, 4]
      export global mid: *mut i32 = &shared[2]
      export global tail: []i32 = shared[1..]`
    const result = await runTestsOfSource(`
      import "./lib" (
        "mid" global mid: *mut i32
        "tail" global tail: []i32
      )
      data own = [7:i32, 8]
      global second = &own[1]
      test "each module's own data" {
        assert mid.* == 3 && second.* == 8
        assert tail.len == 3 && (tail[0] ?? 0) == 2
      }`, { 'lib.ents': lib })
    expect(result.failed).toEqual([])
  })
})

// Where each data segment lies
const placed = (source: string) => [...watOfSource(source).matchAll(/\(data \(i32\.const (\d+)\) ("[^"]*")\)/g)].map(([, at, bytes]) => `${at} ${bytes}`)

describe('what a range, a view and an empty slice are, they are in storage too', () => {
  // (the address 0 is worked out from one: a cast of 0 is refused, #579)
  test('an empty proven range at address 0 is the empty slice there', () => {
    expect(globals('global g = ((1 as [*]u8) - 1)[..0][..0]')).toEqual(['g_ptr i32 0', 'g_len i32 0'])
    // none where its type says it may be, as any plain slice at address 0
    // is: memory starts as zeros, so nothing is laid out
    expect(placed('data d: *[1]?[]u8 = [((1 as [*]u8) - 1)[..0][..0]]')).toEqual([])
    expect(globals('global g: ?[]u8 = ((1 as [*]u8) - 1)[..0][..0]')).toEqual(['g_ptr i32 0', 'g_len i32 0'])
    expect(globals('global g: ?[]u8 = ((1 as [*]u8) - 1)[..4][..2][4..]')).toEqual(['g_ptr i32 0', 'g_len i32 0'])
    // as the whole of a slice is that slice
    expect(globals('global g = ((1 as [*]u8) - 1)[..0][0..]')).toEqual(['g_ptr i32 0', 'g_len i32 0'])
    expect(globals('global g = ((1 as [*]u8) - 1)[..0][..]')).toEqual(['g_ptr i32 0', 'g_len i32 0'])
  })

  test('a length wraps in 32 bits', () => {
    expect(globals('global g = (8 as [*]u16)[1..0].u8')).toEqual(['g_ptr i32 10', 'g_len i32 4294967294'])
  })

  test('operations that cannot trap on an address', () => {
    expect(globals('data a = "a"\nglobal g = (a as i32) / -2\nglobal h = ((a as u32) to f64) / 2.0')).toEqual(['g i32 -4', 'h f64 4'])
    expect(errs('data a = "a"\nglobal g = (a as i32) / -1\nglobal h = 64 / (a as u32)')).toEqual([message, message])
    expect(globals('type Pt = (x: u8, y: u32)\nglobal g = &(&Pt(1, 2)).y\nglobal h = &7')).toEqual(['g i32 9', 'h i32 16'])
  })
})

describe('an address is known in static storage alone', () => {
  test('a (ptr, len) pair in a row, with its type written on it', () => {
    expect(placed('data a = "ab"\ndata b: *[1][]u8 = [(a.ptr, 2):[]u8]')).toEqual(['8 "ab"', '12 "\\08\\00\\00\\00\\02"'])
    expect(placed('data a = "ab"\ndata b: *[1][]u8 = [(a as [*]u8, 2):[]u8]')).toEqual(['8 "ab"', '12 "\\08\\00\\00\\00\\02"'])
  })

  test('it is no comptime argument, def or length', () => {
    expect(errs('data a = "a"\nfunc k(comptime x: u64) -> u64 => x\nfunc f() -> u64 => k(a as u64)')).toEqual(["argument 1 of 'k' must be a compile-time constant: x is a comptime value parameter"])
    expect(errs('data a = "a"\ndef d = a as u64\ndef e = a\ndef f = (a as u32) * 0')).toEqual(Array(3).fill('def value must be a compile-time constant'))
    expect(errs('data a = "a"\nfunc f(p: *[a as u32]u8) { }')).toEqual(['array length must be a compile-time constant'])
  })

  test('none cast to an optional is constant, a slice too', () => {
    expect(globals('global p = none as ?*u32\nglobal s = none as ?[]u8')).toEqual(['p i32 0', 's_ptr i32 0', 's_len i32 0'])
  })

  test('a place that is not there is one error', () => {
    expect(errs('data a = "a"\nglobal g = a[1]')).toEqual(['index 1 out of bounds for *[1]u8'])
    expect(errs('data a = "a"\nglobal g = (&a[9]) as u32\ndata d = [a[9], 1]')).toEqual(Array(2).fill('index 9 out of bounds for *[1]u8'))
    expect(errs('data z: *[!]u8 = "ab"\nglobal g = z.len')).toEqual(['*[!]u8 has no .len: its length is found by a scan for its zero, cstr_len(z)'])
  })
})

describe('a def is the value it has where it is declared', () => {
  test('a name at its use does not take the place of one in it', () => {
    const wat = watOfSource('data a: []u8 = "ab"\ndef n = a.len\ndef m = n + 1\nfunc f(a: []u8) -> u32 => n * 10 + m\nfunc g(a: *[5]u8) -> u64 => n')
    expect(wat).toMatch(/func \$f [^\n]*\n\s*\(i32\.const 23\)/)
    expect(wat).toMatch(/func \$g [^\n]*\n\s*\(i64\.const 2\)/)
    expect(wat).not.toContain('local.get')
  })

  test('a NaN keeps its bits', () => {
    expect(watOfSource('data a = "ab"\ndef n = (0x7fc00000 + a.len) asbits f32\nfunc f(a: []u8) -> u32 => n asbits u32')).toContain('(i32.const 2143289346)')
  })

  test('also in an instance, a test and a generic type', async () => {
    const { ran, failed } = await runTestsOfSource(`
      data a = [1:u8, 2, 3]
      def n = a.len
      func Buf(comptime T: type) -> type => (cells: [n]T)
      type B = Buf(u16)
      func size(comptime T: type, a: []T) -> u32 => n * sizeof(T) + a.len
      test "one" {
        data a = [1:u8]
        def k = a.len + n
        assert size(u16, &[1, 2]) == 8 && sizeof(B) == 6 && k == 4
      }`)
    expect({ ran, failed }).toEqual({ ran, failed: [] })
    expect(ran.length).toBe(1)
  })

  test('a use is taken as the value written there would be', () => {
    expect(watOfSource('def big = max(3.0e38:f32, 0.0) * 10.0\nfunc f() -> f32 => big')).toContain('(f32.const inf)')
    expect(watOfSource('def nn = abs(0.0:f32 / 0.0:f32)\nfunc f() -> f32 => nn')).toContain('(f32.const nan)')
    const inexact = (n: number) => [`cannot assign float(${n}) to f32: not exactly representable`]
    expect(errs('def third = abs(1.0) / 3.0\nfunc f() -> f32 => third')).toEqual(inexact(1 / 3))
    expect(errs('def t = max(0.1, 0.0)\nglobal g: f32 = t')).toEqual(inexact(0.1))
    expect(errs('def t = min(0.1, 9.0) + 0.2\ndata d: *[1]f32 = [t]')).toEqual(inexact(0.1 + 0.2))
    expect(errs('def q = abs(-7) / 2\nfunc f() -> u8 => q')).toEqual(errs('func f() -> u8 => abs(-7) / 2'))
    expect(errs('def c = copysign(1.5, -2.0)\nfunc f() -> f32 => c')).toEqual(errs('func f() -> f32 => copysign(1.5, -2.0)'))
    expect(watOfSource('def z = -max(0.0, 0.0)\nfunc f() -> f32 => z')).toContain('(f32.const -0)')
  })

  test('a chain of defs is checked once each', () => {
    const chain = Array.from({ length: 60 }, (_, i) => `def d${i + 1} = d${i} - d${i} + 1`).join('\n')
    expect(errs(`data a = "a"\ndef d0 = abs(1)\n${chain}\nfunc f() -> u8 => d60\nglobal g: f64 = d60 to f64`)).toEqual([])
  })

  test('a view in a length, and data below it sized by a def below that', () => {
    expect(errs('type T = [view(u16, s).len]u8\ndata s: []u8 = "hello!"\nglobal g: *[3]u8 = 8 as *T')).toEqual([])
    expect(errs('type T = [view(Pt, s).len]u8\ntype Pt = (x: u8, y: u8)\ndata s: []u8 = "hello!"')).toEqual(['the size of Pt is not known here: declare it above the type that measures it'])
    expect(errs('type Row = [width]u8\ndata table: *[k]u8 = [1, 2, 3]\ndef width = table[1..].len\ndef k = 3\nglobal g: *[2]u8 = 8 as *Row')).toEqual([])
  })

  test('defs that name each other have no value', () => {
    expect(errs('type T = [p]u8\ndef p = q\ndef q = p')[0]).toContain("unknown identifier 'q'")
  })
})

describe('evaluating lays nothing out', () => {
  test('a literal that is only measured is in no segment', () => {
    expect(placed('def n = "abc".len\ndata a = "x"\ndata b = "y"\nexport func f() -> u32 => n')).toEqual(['8 "x"', '9 "y"'])
    expect(placed('global g = "abc".len\ndata a = ["de".len, (&[7:u32, 8])[1..].len]\ntype T = ["abc".len]u8')).toEqual(['8 "\\02\\00\\00\\00\\01"'])
  })

  test('one whose address is held is laid out in declaration order', () => {
    expect(placed('global g: u32 = "abc" as u32\ndata a = "x"')).toEqual(['8 "abc"', '11 "x"'])
    expect(placed('data a = "x"\nglobal g = "abc"[1..]\ndata b = "y"')).toEqual(['8 "x"', '9 "abc"', '12 "y"'])
  })
})

describe('a length is a number wherever the data is declared', () => {
  test('data below a type that measures it, or a def of it', () => {
    const wat = watOfSource(`
      type T = [n]u8
      type R = [a.len]u8
      type S = [m * 2]u8
      global one = sizeof(T)
      global two = sizeof(R)
      global six = sizeof(S)
      data a: []u8 = "ab"
      data b = "ab"
      def n = b[1..].len
      def m = n + a.len`)
    expect([...wat.matchAll(/\(i32\.const (\d+)\)\)/g)].map(([, n]) => n)).toEqual(['1', '2', '6'])
    expect(placed(`type T = [a.len]u8\ndata first = "z"\ndata a: *[2]T = [[1, 2], [3, 4]]`)).toEqual(['8 "z"', '9 "\\01\\02\\03\\04"'])
  })
})
