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

  test('the empty range at the end of memory starts at its last byte', () => {
    expect(globals(`
      data a @ 0xFFFFFFF8 = [1:u8, 2, 3, 4, 5, 6, 7, 8]
      global end = a[8..]
      global next: i64 = (a as i32) + 1
    `)).toEqual(['end_ptr i32 4294967295', 'end_len i32 0', 'next i64 -7'])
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
