// Brands (reference 2.13): `type RopeId = brand u32` is a type of its own,
// which only itself, an untyped constant and `as` give a value of. It
// compares as the type it is of, computes with nothing, and indexes only a
// table that claims it, `[RopeId]Rope`. It costs nothing: a program with
// brands is the bytes of the same program with each brand its type.

import { describe, expect, test } from 'bun:test'
import { parse } from './parser'
import { typecheck, typecheckProgram } from './checker'
import { hover, hoverText, type HoverResult } from './queries'
import { loadFiles, runTestsOfSource, wasmOfSource } from './test-utils'

// What the checker says of a program of these files, `line:col message`, by
// file where there are several
async function said(files: Record<string, string> | string): Promise<string[]> {
  const given = typeof files === 'string' ? { 'main.ents': files } : files
  const { load, path } = await loadFiles(given, { includeTests: true })
  const { results } = typecheckProgram(load.modules, path, { includeTests: true })
  const several = Object.keys(given).length > 1
  return [...results].flatMap(([at, result]) => result.errors.map((e) => {
    const file = at.replace(/^.*[\\/]/, '')
    const source = given[file] ?? ''
    const before = source.slice(0, e.offset).split('\n')
    return `${several ? `${file}:` : ''}${before.length}:${before[before.length - 1].length + 1} ${e.message}`
  }))
}

const IDS = `type RopeId = brand u32
type CellId = brand u32
type Slot = brand u32#8
type Name = brand []u8
def first = 1

func rope(id: RopeId) -> u32 => id as u32
`

describe('a value of a brand', () => {
  test('is given by the brand, an untyped constant, or as', async () => {
    expect(await said(`${IDS}
export func f(n: u32, c: CellId, r: RopeId) -> u32 {
  let a: RopeId = 3                  // a literal
  let b: RopeId = first              // a def
  let d: RopeId = 2 * first + 1      // a constant expression
  let who: Name = "rope"             // a string, for a brand of []u8
  return rope(r) + rope(0) + rope(a) + rope(b) + rope(d) + rope(n as RopeId) + rope(c as RopeId) + who.len
}
`)).toEqual([])
  })

  test('is no value of its type, of another brand, or of a typed value without as', async () => {
    expect(await said(`${IDS}
export func f(n: u32, c: CellId, r: RopeId, k: u8) -> u32 {
  let a = rope(c)
  let b = rope(n)
  let d = rope(k)
  let e: u32 = r
  let bytes: []u8 = "x"
  let g: Name = bytes
  return 0
}
`)).toEqual([
      '10:16 argument 1: cannot assign CellId to RopeId',
      '11:16 argument 1: cannot assign u32 to RopeId',
      '12:16 argument 1: cannot assign u8 to RopeId',
      '13:16 cannot assign RopeId to u32',
      '15:17 cannot assign []u8 to Name',
    ])
  })

  test('compares with its own brand or a constant, as its type does', async () => {
    expect(await said(`${IDS}
type Node = brand *u32
export func f(r: RopeId, s: RopeId, p: Node, q: Node) -> bool => r == 3 && r < s && 2 >= r && r != s && p == q
`)).toEqual([])
    expect(await said(`${IDS}
type Node = brand *u32
export func f(r: RopeId, c: CellId, n: u32, p: Node, q: Node) -> bool {
  let a = r == c
  let b = r < n
  let d = n == r
  let e = p < q
  return false
}
`)).toEqual([
      "11:11 '==' cannot be applied to RopeId and CellId: a brand compares with its own brand or a constant",
      "12:11 '<' cannot be applied to RopeId and u32: a brand compares with its own brand or a constant; n as RopeId makes one",
      "13:11 '==' cannot be applied to u32 and RopeId: a brand compares with its own brand or a constant; n as RopeId makes one",
      // (as what it is of: a pointer is equal or not, and no order)
      "14:11 '<' cannot be applied to *u32 and *u32: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)",
    ])
  })

  test('computes with nothing: what is computed is made one with as', async () => {
    expect(await said(`${IDS}
export func f(r: RopeId) -> RopeId {
  let a = r + 1
  let b = r << 2
  let d = -r
  let e = r
  e += 1
  return (r as u32 + 1) as RopeId
}
`)).toEqual([
      "10:11 '+' cannot be applied to RopeId and int(1): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one",
      "11:11 '<<' cannot be applied to RopeId and int(2): a brand is compared, never computed with; r as u32 reads it as a number, and as RopeId makes one",
      "12:11 '-' cannot be applied to RopeId: a brand is compared, never computed with",
      "14:3 '+=' cannot be applied to RopeId and int(1): a brand is compared, never computed with; write e = (e as u32 + …) as RopeId",
    ])
  })

  test('is in the classes eq and ord where its type is, and in no class of arithmetic', async () => {
    expect(await said(`${IDS}
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func twice(comptime T: int, a: T) -> T => a + a
export func f(r: RopeId, s: RopeId) -> RopeId => larger(r, s)
export func g(r: RopeId) -> RopeId => twice(r)
`)).toEqual(["12:39 'twice' needs T: int, and RopeId is not int"])
  })
})

describe('a table claims its brand', () => {
  test('is indexed by it or a constant, and loops with it', async () => {
    const program = `${IDS}
data squares: *[Slot]u32 = [0, 1, 4, 9, 16, 25, 36, 49]
data cells = mut [10:u32, 20, 30]

func square(s: Slot) -> u32 => squares[s]          // proven by Slot's range: no check
func at(xs: [RopeId]u32, r: RopeId) -> u32 => xs[r] ?? 0
func total(xs: [RopeId]u32) -> u32 {
  let sum = 0:u32
  for id, x in xs { sum += x * rope(id) }          // id: RopeId
  return sum
}
func store(xs: [RopeId]mut u32, r: RopeId) {
  if let p = &xs[r] { p.* = 7 }
}

test "tables" {
  assert square(3) == 9
  assert squares[7] == 49
  let xs = cells as [RopeId]mut u32                // a table is made with as
  assert at(xs, 1) == 20
  assert at(xs, 5) == 0
  assert total(xs) == 0 + 20 + 60
  store(xs, 2)
  assert (xs[2] ?? 0) == 7
  let plain = xs as []u32                          // a table converts with as
  assert plain.len == 3
}
`
    expect(await said(program)).toEqual([])
    const { ran, failed } = await runTestsOfSource(program)
    expect([ran, failed]).toEqual([['tables'], []])
  })

  test('is indexed by nothing else, and a brand indexes nothing else', async () => {
    expect(await said(`${IDS}
export func f(xs: [RopeId]u32, plain: []u32, c: CellId, r: RopeId, n: u32, s: Slot) -> u32 {
  let a = xs[c] ?? 0
  let b = xs[n] ?? 0
  let d = plain[r] ?? 0
  let e = xs[n + 1] ?? 0
  let g = plain[s..] ?? plain
  for i in r {}
  return 0
}
`)).toEqual([
      '10:14 [RopeId]u32 is indexed by RopeId, not CellId',
      '11:14 [RopeId]u32 is indexed by RopeId, not u32: n as RopeId makes one',
      '12:17 RopeId indexes only a table that claims it, [RopeId]T: r as u32 reads it as a number',
      '13:14 [RopeId]u32 is indexed by RopeId, not u32: (n + 1) as RopeId makes one',
      '14:17 Slot indexes only a table that claims it, [Slot]T: s as u32#8 reads it as a number',
      '15:12 cannot iterate over RopeId: a brand is an id, not a count; r as u32 reads it as a number',
    ])
  })

  test('is claimed only by a brand of u32 or u32#N', async () => {
    expect(await said(`type Small = brand u8
type Meters = u32
type Slot = brand u32#8
export func f(a: [Small]u32, b: [Meters]u32, d: [Slot]mut u32) -> u32 => 0
`)).toEqual([
      '4:18 [Small]u32 is no type: Small is a brand of u8: only a brand of u32 or u32#N indexes a table',
      '4:33 [Meters]u32 is no type: Meters is no brand: a table is indexed by one, type Meters = brand u32',
      '4:49 [Slot]mut u32 is no type: [Slot]u32 is an array of 8 elements, and mut is written after *, [] or [*], as in *mut [Slot]u32',
    ])
  })

  test('a part of it starts again at 0, and is a plain slice; the whole of it is the table', async () => {
    expect(await said(`${IDS}
func first_of(xs: [RopeId]u32) -> u32 => xs[0] ?? 0
export func f(xs: [RopeId]u32) -> u32 {
  let all: [RopeId]u32 = xs[..]
  let n = 0:u32
  if let part = xs[1..2] {
    let plain: []u32 = part
    n = plain.len
  }
  if let rest = xs[1..] {
    let wrong: [RopeId]u32 = rest
  }
  return first_of(all) + n
}
`)).toEqual(['18:30 cannot assign []u32 to [RopeId]u32'])
  })
})

describe('a brand of a slice', () => {
  test('is read as the slice, and a part of it keeps the brand', async () => {
    const program = `type Name = brand []u8
func greet(n: Name) -> u32 => n.len
test "names" {
  let who: Name = "rope walker"
  let short: Name = who[0..4] ?? who
  assert greet(short) == 4
  assert (who[1] ?? 0) == 'o'
  let count = 0:u32
  for b in who { if b == ' ' { count += 1 } }
  assert count == 1
}
`
    expect(await said(program)).toEqual([])
    expect((await runTestsOfSource(program)).failed).toEqual([])
    expect(await said(`type Name = brand []u8
func greet(n: Name) -> u32 => n.len
export func f(bytes: []u8) -> u32 => greet(bytes)
`)).toEqual(['3:44 argument 1: cannot assign []u8 to Name'])
  })
})

describe('a brand is declared', () => {
  test('as a type, or as a generic type whose applications are each a brand', async () => {
    const program = `func Set(comptime K: type) -> type => brand (items: []K, n: u32)
func empty(comptime K: type, items: []K) -> Set(K) => (items, 0) as Set(K)
func size(comptime K: type, s: Set(K)) -> u32 => s.n
test "sets" {
  let s = empty(u32, &[1, 2])
  assert size(u32, s) == 0
  assert s.items.len == 2
}
`
    expect(await said(program)).toEqual([])
    expect((await runTestsOfSource(program)).failed).toEqual([])
    expect(await said(`func Set(comptime K: type) -> type => brand (items: []K, n: u32)
func size(comptime K: type, s: Set(K)) -> u32 => s.n
export func f(items: []u32) -> u32 => size(u32, (items, 0))
`)).toEqual(['3:49 argument 2: cannot assign ([]u32, int(0)) to Set(u32): a brand is made from typed values with as, (…) as Set(u32)'])
  })

  test('again by each module that uses it, with its name and its type', async () => {
    expect(await said({
      'main.ents': `type RopeId = brand u32
import "./ropes" "length" func length(id: RopeId) -> u32
export func f() -> u32 => length(2)
`,
      'ropes.ents': `type RopeId = brand u32
export func length(id: RopeId) -> u32 => id as u32
`,
    })).toEqual([])
    expect(await said({
      'main.ents': `import "./ropes" "length" func length(id: u32) -> u32
export func f() -> u32 => length(2)
`,
      'ropes.ents': `type RopeId = brand u32
export func length(id: RopeId) -> u32 => id as u32
`,
    })).toEqual(["main.ents:1:18 import 'length' of './ropes' writes func(id: u32) -> u32, but the module exports func(id: RopeId) -> u32"])
  })
})

// A brand costs nothing: each program here is the bytes of the program with
// each brand the type it is of, and each table its slice or array
describe('a program with brands is the bytes of the same program without', () => {
  const unbranded = (source: string) => source.replace(/= brand /g, '= ').replace(/\[(RopeId|CellId)\]/g, '[]').replace(/\[Slot\]/g, '[8]')
  const programs: Record<string, string> = {
    ids: `${IDS}
export func f(n: u32, r: RopeId) -> u32 => rope(r) + rope(n as RopeId) + (if r == 3 { 1 } else { 0 })
`,
    tables: `${IDS}
data squares: *[Slot]u32 = [0, 1, 4, 9, 16, 25, 36, 49]
export func square(s: Slot) -> u32 => squares[s]
export func total(xs: [RopeId]u32) -> u32 {
  let sum = 0:u32
  for id, x in xs { sum += x + rope(id) }
  return sum
}
export func at(xs: [RopeId]u32, r: RopeId) -> u32 => xs[r] ?? 0
`,
    names: `type Name = brand []u8
export func f(n: Name) -> u32 => n.len + ((n[0..1] ?? n).len)
`,
    generic: `type RopeId = brand u32
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
export func f(a: RopeId, b: RopeId) -> RopeId => larger(a, b)
`,
  }
  for (const [name, source] of Object.entries(programs)) {
    test(name, async () => {
      expect(await said(source)).toEqual([])
      expect(await wasmOfSource(source)).toEqual(await wasmOfSource(unbranded(source)))
    })
  }
})

describe('the editor', () => {
  test('shows a brand as it is declared, and a value of it by its name', () => {
    const source = `type RopeId = brand u32
func rope(id: RopeId) -> u32 => id as u32
`
    const { module } = parse(source)
    const result = typecheck(module!, { source })
    const at = (text: string) => hoverText(hover(source, module!, result, source.indexOf(text)) as HoverResult)
    expect(at('RopeId =')).toContain('type RopeId: brand u32')
    expect(at('id: RopeId')).toContain('id: RopeId')
  })
})

describe('a table of a brand declared further down', () => {
  test('is the table, as where the brand is declared first', async () => {
    expect(await said(`type Ropes = [RopeId]u32
type Slots = *[Slot]u8
type RopeId = brand u32
type Slot = brand u32#4
export func f(t: Ropes, r: RopeId, s: Slots, k: Slot) -> u32 => (t[r] ?? 0) + s[k] as u32
`)).toEqual([])
  })

  test('is refused where the brand is a table of itself', async () => {
    expect(await said(`type Self = brand *[Self]u32
`)).toEqual(['1:20 [Self]u32 is no type: Self is no brand: a table is indexed by one, type Self = brand u32'])
  })
})

describe('a generic brand of brands', () => {
  test('is one brand for each brand it is given', async () => {
    expect(await said(`type RopeId = brand u32
type CellId = brand u32
func Ids(comptime T: type) -> type => brand []T
func first(ropes: Ids(RopeId)) -> RopeId => ropes[0] ?? 0
export func f(cells: Ids(CellId)) -> u32 => first(cells) as u32
`)).toEqual(['5:51 argument 1: cannot assign Ids(CellId) to Ids(RopeId)'])
  })
})
