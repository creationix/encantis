// Brands (reference 2.13): `type RopeId = brand u32` is a type of its own,
// which only itself, an untyped constant and `as` give a value of. It
// compares as the type it is of, computes with nothing, and indexes only a
// table that claims it, `[RopeId]Rope`. It costs nothing: a program with
// brands is the bytes of the same program with each brand its type.

import { describe, expect, test } from 'bun:test'
import { parse } from './parser'
import { typecheck, typecheckProgram } from './checker'
import { hover, hoverText, type HoverResult } from './queries'
import { loadFiles, runTestsOfSource, wasmOfSource, wasmOfWat } from './test-utils'
import { programToWat } from './codegen'

// What the checker says of a program of these files, `line:col message`, by
// file where there are several
async function said(files: Record<string, string> | string, entry = 'main.ents'): Promise<string[]> {
  const given = typeof files === 'string' ? { 'main.ents': files } : files
  const { load, path } = await loadFiles(given, { includeTests: true }, entry)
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

  test('by its module, whose own it is: another module uses it by importing it', async () => {
    const ropes = `export type RopeId = brand u32
export func new_rope() -> RopeId => 7
export func length(id: RopeId) -> u32 => id as u32
`
    expect(await said({
      'main.ents': `import "./ropes" (
  "RopeId" type RopeId = brand u32
  "new_rope" func new_rope() -> RopeId
  "length" func length(id: RopeId) -> u32
)
export func f() -> u32 => length(new_rope()) + length(2)
`,
      'ropes.ents': ropes,
    })).toEqual([])
    // Under another name it is the same brand
    expect(await said({
      'main.ents': `import "./ropes" "RopeId" type Rope = brand u32
import "./ropes" "new_rope" func new_rope() -> Rope
import "./ropes" "length" func length(id: Rope) -> u32
export func f() -> u32 {
  let r: Rope = new_rope()
  return length(r)
}
`,
      'ropes.ents': ropes,
    })).toEqual([])
    expect(await said({
      'main.ents': `import "./ropes" "length" func length(id: u32) -> u32
export func f() -> u32 => length(2)
`,
      'ropes.ents': ropes,
    })).toEqual(["main.ents:1:18 import 'length' of './ropes' writes func(id: u32) -> u32, but the module exports func(id: RopeId) -> u32"])
  })

  test('so that two modules\' brands of one name and type are apart', async () => {
    // Each of ropes and cells declares a RopeId of its own: main cannot give
    // the one to the other, by declaring a third or by importing one
    const ropes = 'export type RopeId = brand u32\nexport func new_rope() -> RopeId => 7\n'
    const cells = 'export type RopeId = brand u32\nexport func area(id: RopeId) -> u32 => id as u32\n'
    expect(await said({
      'main.ents': `type RopeId = brand u32
import "./ropes" "new_rope" func new_rope() -> RopeId
import "./cells" "area" func area(id: RopeId) -> u32
export func f() -> u32 => area(new_rope())
`,
      'ropes.ents': ropes,
      'cells.ents': cells,
    })).toEqual([
      "main.ents:2:18 import 'new_rope' of './ropes' writes func() -> RopeId, but the module exports func() -> RopeId: the RopeId written here is main.ents's, and the one it exports is ropes.ents's. A brand is its module's own, and another module uses it by importing it, as in \"RopeId\" type RopeId = brand u32",
      "main.ents:3:18 import 'area' of './cells' writes func(id: RopeId) -> u32, but the module exports func(id: RopeId) -> u32: the RopeId written here is main.ents's, and the one it exports is cells.ents's. A brand is its module's own, and another module uses it by importing it, as in \"RopeId\" type RopeId = brand u32",
    ])
    expect(await said({
      'main.ents': `import "./ropes" "RopeId" type RopeId = brand u32
import "./ropes" "new_rope" func new_rope() -> RopeId
import "./cells" "area" func area(id: RopeId) -> u32
export func f() -> u32 => area(new_rope())
`,
      'ropes.ents': ropes,
      'cells.ents': cells,
    })).toEqual([
      "main.ents:3:18 import 'area' of './cells' writes func(id: RopeId) -> u32, but the module exports func(id: RopeId) -> u32: the RopeId written here is ropes.ents's, and the one it exports is cells.ents's. A brand is its module's own, and another module uses it by importing it, as in \"RopeId\" type RopeId = brand u32",
    ])
  })

  test('of two modules, named in a message as the module knows each, and whose each is, where they read alike', async () => {
    const ropes = 'export type RopeId = brand u32\nexport func length(id: RopeId) -> u32 => id as u32\nexport func lengths(ids: *RopeId) -> u32 => 0\n'
    expect(await said({
      'ok.ents': `import "./ropes" (
  "RopeId" type Rope = brand u32
  "length" func length(id: Rope) -> u32
  "lengths" func lengths(ids: *Rope) -> u32
)
type RopeId = brand u32
export func g(x: RopeId) -> u32 => length(x)
export func h(xs: *RopeId) -> u32 => lengths(xs)
export func k(r: Rope) -> RopeId {
  let mine: RopeId = r
  return mine
}
`,
      'ropes.ents': ropes,
    }, 'ok.ents')).toEqual([
      "ok.ents:7:43 argument 1: cannot assign RopeId (ok.ents's) to Rope (ropes.ents's RopeId)",
      "ok.ents:8:46 argument 1: cannot assign *RopeId to *RopeId: the RopeId here is ok.ents's, and the one wanted is Rope (ropes.ents's RopeId)",
      // (these read apart, and are named as they read)
      'ok.ents:10:22 cannot assign Rope to RopeId',
    ])
    expect(await said({
      'ok.ents': 'import "./ropes" "RopeId" type Rope = brand u32\ntype CellId = brand u32\nexport func g(c: CellId) -> Rope => c\n',
      'ropes.ents': ropes,
    }, 'ok.ents')).toEqual(['ok.ents:3:37 cannot assign CellId to Rope'])
  })

  test('the same in its module and every module that imports it, through others', async () => {
    // shelf imports ropes' brand and exports a function of it; main imports
    // both, and each value is the one brand
    expect(await said({
      'ropes.ents': 'export type RopeId = brand u32\nexport func new_rope() -> RopeId => 7\n',
      'shelf.ents': `import "./ropes" "RopeId" type RopeId = brand u32
export func shelve(id: RopeId) -> RopeId => id
export func first() -> RopeId => 0
`,
      'main.ents': `import "./ropes" (
  "RopeId" type Rope = brand u32
  "new_rope" func new_rope() -> Rope
)
import "./shelf" (
  "shelve" func shelve(id: Rope) -> Rope
  "first" func first() -> Rope
)
export func f() -> bool => shelve(new_rope()) == first()
`,
    })).toEqual([])
    // A module exports only the brands it declares: one it imports is
    // imported from its own module
    expect(await said({
      'ropes.ents': 'export type RopeId = brand u32\n',
      'shelf.ents': 'import "./ropes" "RopeId" type RopeId = brand u32\nexport func shelve(id: RopeId) -> RopeId => id\n',
      'main.ents': 'import "./shelf" "RopeId" type RopeId = brand u32\nimport "./shelf" "shelve" func shelve(id: RopeId) -> RopeId\n',
    })).toEqual(["main.ents:1:18 'RopeId' is not exported from './shelf'"])
  })

  test('imported as it is declared: a brand, of the type it is of', async () => {
    const ropes = 'export type RopeId = brand u32\nexport func length(id: RopeId) -> u32 => id as u32\n'
    expect(await said({
      'main.ents': `import "./ropes" (
  "RopeId" type RopeId = brand u64
  "length" func length(id: RopeId) -> u32
)
import "./ropes" "length" type Length = brand u32
import "./ropes" "Nope" type Nope = brand u32
import "./ropes" "RopeId" type Plain = u32
export func f() -> u32 => length(2)
`,
      'ropes.ents': ropes,
    })).toEqual([
      "main.ents:2:3 import 'RopeId' of './ropes' writes type RopeId = brand u64, but the module exports a brand of u32",
      "main.ents:5:18 'length' in './ropes' is not a brand",
      "main.ents:6:18 'Nope' is not exported from './ropes'",
      "main.ents:7:18 an import of a type imports a brand: type Plain = ... is no brand. A type that is not a brand is the type it names, and is written as it is (reference 2.13)",
    ])
    // Its name is one of the module's types, declared once
    expect(await said({
      'main.ents': 'import "./ropes" "RopeId" type RopeId = brand u32\ntype RopeId = u32\nexport func f(r: RopeId) -> u32 => length(r)\nimport "./ropes" "length" func length(id: RopeId) -> u32\n',
      'ropes.ents': ropes,
    })).toEqual(["main.ents:2:6 'RopeId' is already declared (first declared at 1:32)"])
    expect(await said('import "env" "RopeId" type RopeId = brand u32\nexport func f(r: RopeId) -> u32 => r as u32\n')).toEqual([
      "1:14 a brand is imported from a source module, and 'env' is the host's: the host knows no brand",
    ])
  })

  test('exported only where it is a brand, by its name, which no other export has', async () => {
    expect(await said('export type Count = u32\nexport type Point = extern (x: u32, y: u32)\nexport func f(c: Count, p: Point) -> u32 => c + p.x\n')).toEqual([
      '1:1 only a brand is exported: type Count is the type it names, which every module can write as it is, so it needs no export. Write export type Count = brand T for a type of its own',
      '2:1 only a brand is exported: type Point is the type it names, which every module can write as it is, so it needs no export. Write export type Point = brand T for a type of its own',
    ])
    expect(await said('export "RopeId" func f() -> u32 => 1\nexport type RopeId = brand u32\n')).toEqual([
      "1:1 export name 'RopeId' is used twice: give one an explicit name, as in export \"RopeId_2\" func f(...)",
    ])
    // A test imports no brand: the module does, for its tests too
    expect(await said({
      'ropes.ents': 'export type RopeId = brand u32\n',
      'main.ents': 'test "t" {\n  import "./ropes" "RopeId" type RopeId = brand u32\n  assert true\n}\n',
    })).toEqual(['main.ents:2:20 a test imports no type: import RopeId at the top of the module'])
  })

  test('as a generic type, whose applications are its module\'s, also where another module imports it', async () => {
    const ids = `export func Id(comptime T: type) -> type => brand u32
export func id_of(comptime T: type, n: u32) -> Id(T) => n as Id(T)
`
    expect(await said({
      'ids.ents': ids,
      'main.ents': `import "./ids" (
  "Id" func Id(comptime T: type) -> type
  "id_of" func id_of(comptime T: type, n: u32) -> Id(T)
)
export func f() -> bool => id_of(u8, 1) == id_of(u8, 2)
export func g(a: Id(u8)) -> Id(u16) => a
`,
    })).toEqual(['main.ents:6:40 cannot assign Id(u8) to Id(u16)'])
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

  // The same where a module imports another's brand: each module of the
  // program without declares the type itself
  test('of several modules', async () => {
    const wasmOf = async (files: Record<string, string>) => {
      const { load, path } = await loadFiles(files, { includeTests: false })
      const { results, errors } = typecheckProgram(load.modules, path)
      expect(errors).toEqual([])
      return wasmOfWat(programToWat(load.modules, results, path))
    }
    const ropes = 'type RopeId = u32\nexport func new_rope() -> RopeId => 7\nexport func length(xs: [RopeId]u32, id: RopeId) -> u32 => xs[id] ?? 0\n'
    const main = 'type Rope = u32\nimport "./ropes" (\n  "new_rope" func new_rope() -> Rope\n  "length" func length(xs: [Rope]u32, id: Rope) -> u32\n)\nexport func f(xs: [Rope]u32) -> u32 => length(xs, new_rope()) + length(xs, 2)\n'
    const plain = (text: string) => text.replace(/\[(RopeId|Rope)\]/g, '[]')
    expect(await wasmOf({
      'ropes.ents': ropes.replace('type RopeId = u32', 'export type RopeId = brand u32'),
      'main.ents': main.replace('type Rope = u32\nimport "./ropes" (\n', 'import "./ropes" (\n  "RopeId" type Rope = brand u32\n'),
    })).toEqual(await wasmOf({ 'ropes.ents': plain(ropes), 'main.ents': plain(main) }))
  })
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

// The review of #759: each place a brand was lost, or computed with
const KINDS = `type RopeId = brand u32
type CellId = brand u32
type Slot = brand u32#8
type Flag = brand bool
type Pair = brand (a: u32, b: u32)
def four = 4 as RopeId
`

describe('a brand is kept', () => {
  test('by a let with no type, with what it is declared of', async () => {
    expect(await said(`${KINDS}export func f(r: RopeId, t: *[Slot]u8, n: Slot) -> u32 {
  if r < 9 {
    let s = r
    let k = s + 1
  }
  let c = 4 as Slot
  let d = c + 1
  let e = n
  return t[e] as u32
}
`)).toEqual([
      "10:13 '+' cannot be applied to RopeId and int(1): a brand is compared, never computed with; s as u32 reads it as a number, and as RopeId makes one",
      "13:11 '+' cannot be applied to Slot and int(1): a brand is compared, never computed with; c as u32#8 reads it as a number, and as Slot makes one",
    ])
  })

  test('by the address of an element, which follows the index rule', async () => {
    expect(await said(`${KINDS}export func f(t: [RopeId]mut u8, s: *[Slot]u8, plain: []u8, i: u32, c: CellId, r: RopeId) {
  if let p = &t[i] { p.* = 1 }
  if let p = &t[c] { p.* = 1 }
  if let p = &s[i] { }
  if let p = &s[r] { }
  if let p = &plain[r] { }
  if let p = &t[r] { p.* = 1 }
}
`)).toEqual([
      '8:17 [RopeId]mut u8 is indexed by RopeId, not u32: i as RopeId makes one',
      '9:17 [RopeId]mut u8 is indexed by RopeId, not CellId',
      '10:17 [Slot]u8 is indexed by Slot, not u32: i as Slot makes one',
      '11:17 [Slot]u8 is indexed by Slot, not RopeId',
      '12:21 RopeId indexes only a table that claims it, [RopeId]T: r as u32 reads it as a number',
    ])
  })

  test('by a pointer to a table, which is no pointer to its array', async () => {
    expect(await said(`${KINDS}type Other = brand u32#8
data plain: *[8]u8 = [0; 8]
func a(p: *[8]u8) -> *[Slot]u8 => p
func b(p: *[Slot]u8) -> *[8]u8 => p
func c(p: *[Slot]u8) -> *[Other]u8 => p
func d() -> *[Slot]u8 => plain
func e(p: *mut [Slot]u8) -> ?*[Slot]u8 => p
`)).toEqual([
      '9:35 cannot assign *[8]u8 to *[Slot]u8',
      '10:35 cannot assign *[Slot]u8 to *[8]u8',
      '11:39 cannot assign *[Slot]u8 to *[Other]u8',
      '12:26 cannot assign *[8]u8 to *[Slot]u8',
    ])
  })
})

describe('a value of a brand is no number', () => {
  test('whatever its value, also as a constant or a def', async () => {
    expect(await said(`${KINDS}func g(comptime n: u32) -> u32 => n
global h: u32 = four
data d = mut [0:u8; four]
data e: *[four]u8 = [0; 4]
export func f(s: []u8) -> u32 {
  let x: u32 = 4 as RopeId
  let c: CellId = 4 as RopeId
  let y = g(four)
  return x
}
`)).toEqual([
      '8:17 cannot assign RopeId to u32',
      '9:21 repeat count must be a number, not RopeId: four as u32 reads it as one',
      '10:11 array length must be a number, not RopeId: four as u32 reads it as one',
      '12:16 cannot assign RopeId to u32',
      '13:19 cannot assign RopeId to CellId',
      '14:13 argument 1: cannot assign RopeId to u32',
    ])
  })

  test('nor a count, an operand of a compound assignment, or of a builtin but min and max', async () => {
    expect(await said(`${KINDS}type Real = brand f32
export func f(n: u32, r: RopeId, p: [*]u8, x: Real, c: CellId) -> RopeId {
  n <<= r
  n >>= r
  p += r
  let a = clz(r)
  let b = popcnt(r)
  let e = sqrt(x)
  let g = abs(x)
  let k = max(r, c)
  return min(r, 3)
}
`)).toEqual([
      "9:3 '<<=' cannot be applied to u32 and RopeId: a brand is compared, never computed with; r as u32 reads it as a number",
      "10:3 '>>=' cannot be applied to u32 and RopeId: a brand is compared, never computed with; r as u32 reads it as a number",
      "11:3 '+=' cannot be applied to [*]u8 and RopeId: a brand is compared, never computed with; r as u32 reads it as a number",
      '12:15 clz cannot be applied to RopeId: a brand is compared, never computed with; r as u32 reads it as a number',
      '13:18 popcnt cannot be applied to RopeId: a brand is compared, never computed with; r as u32 reads it as a number',
      '14:16 sqrt cannot be applied to Real: a brand is compared, never computed with; x as f32 reads it as a number',
      '15:15 abs cannot be applied to Real: a brand is compared, never computed with; x as f32 reads it as a number',
      '16:11 max cannot be applied to RopeId and CellId: a brand compares with its own brand or a constant',
    ])
  })

  test('nor is a copy of brands one of numbers, or of another brand', async () => {
    expect(await said(`${KINDS}export func f(p: []mut RopeId, q: []u32, c: []CellId, o: []mut u32, r: []RopeId) {
  p[..] = q
  o[..] = r
  p[..] = c
  p[..] = r
}
`)).toEqual([
      '8:11 cannot copy []u32 into a range of RopeId',
      '9:11 cannot copy []RopeId into a range of u32',
      '10:11 cannot copy []CellId into a range of RopeId',
    ])
  })
})

describe('a brand of bool', () => {
  test('is no condition and no operand of && or ||; true and false are values of it', async () => {
    expect(await said(`${KINDS}export func f(g: Flag, h: bool) -> bool {
  let x: Flag = true
  if g { return true }
  while g { }
  assert g
  let y = g && h
  return x == true && g != false
}
`)).toEqual([
      '9:6 condition must be bool, not Flag: a brand is compared, never tested; g == true tests it',
      '10:9 condition must be bool, not Flag: a brand is compared, never tested; g == true tests it',
      '11:10 condition must be bool, not Flag: a brand is compared, never tested; g == true tests it',
      "12:11 operand of '&&' must be bool, not Flag: a brand is compared, never tested; g == true tests it",
    ])
  })
})

describe('a brand is made and read by naming it', () => {
  test('in a view, view(T, s), and not by .u32 of brands', async () => {
    expect(await said(`${KINDS}export func f(bytes: []u8, ids: []RopeId) -> u32 {
  let made = view(RopeId, bytes)
  let read = view(u32, ids)
  return made.len + read.len + ids.u8.len
}
`)).toEqual(['10:32 .u8 of []RopeId is no view: it reads RopeId as numbers, naming neither; view(u8, ids) names them'])
  })

  test('with as, never by a constructor', async () => {
    expect(await said(`${KINDS}func Set(comptime K: type) -> type => brand (items: []K, n: u32)
export func f(a: u32, i: []u32) -> u32 {
  let p = Pair(a, a)
  let s = Set(u32)(i, 0)
  let q = (a, a) as Pair
  return q.b
}
`)).toEqual([
      '9:11 Pair is a brand, which has no constructor: it is made with as, (a, a) as Pair',
      '10:11 Set(u32) is a brand, which has no constructor: it is made with as, (i, 0) as Set(u32)',
    ])
  })
})

describe('what is said of a brand', () => {
  test('makes one where it can be made, and names the brand', async () => {
    expect(await said(`${KINDS}export func f(r: RopeId, n: u64) -> bool {
  let s: Slot = 9
  let a = r == n
  let b = r == 1.5
  return r == -1
}
`)).toEqual([
      '8:17 cannot assign int(9) to Slot',
      "9:11 '==' cannot be applied to RopeId and u64: a brand compares with its own brand or a constant; (n to u32) as RopeId makes one",
      "10:11 '==' cannot be applied to RopeId and float(1.5): 1.5 is no u32, which RopeId is a brand of",
      "11:10 '==' cannot be applied to RopeId and int(-1): -1 is no u32, which RopeId is a brand of",
    ])
  })

  test('of an import, says what each brand is of where both read the same', async () => {
    expect(await said({
      'main.ents': 'type RopeId = brand u64\nimport "./ropes" "length" func length(id: RopeId) -> u32\n',
      'ropes.ents': 'type RopeId = brand u32\nexport func length(id: RopeId) -> u32 => id as u32\n',
    })).toEqual(["main.ents:2:18 import 'length' of './ropes' writes func(id: RopeId) -> u32, but the module exports func(id: RopeId) -> u32: RopeId is a brand of u64 here, and of u32 there"])
  })
})
