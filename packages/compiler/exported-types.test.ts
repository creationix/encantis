// Types and enums another source file exports (reference 7.1): what an import
// of one means, that it compiles to what the type declared again does, and
// what is refused

import { describe, expect, test } from 'bun:test'
import { typecheckProgram } from './checker'
import { programToWat } from './codegen'
import { parse } from './parser'
import { gotoDefinition, hover } from './queries'
import { loadFiles, runTestsOfFiles, wasmOfWat } from './test-utils'

const SHAPES = `export type Point = (x: f32, y: f32)
export type Line = (a: Point, b: Point)
export type Count = u32
export type Bytes = []u8
export type Node = (v: u32, next: ?*Node)
export type Header = extern (tag: u8, size: u32)
export type Id = brand u32
export type Ids = [Id]u8
export enum Shape { Dot, Circle(at: Point, r: f32), Path([]Point) }
export enum Dir { North, South }
type Hidden = u32

export func area(s: Shape) -> f32 => if let Circle(r:) = s { 3.0 * r * r } else { 0.0 }
export func flip(d: Dir) -> Dir => if d == North { South } else { North }
export func length(line: Line) -> f32 {
  let (dx, dy) = (line.b.x - line.a.x, line.b.y - line.a.y)
  return sqrt(dx * dx + dy * dy)
}
export func last(n: *Node) -> u32 => if let next = n.next { next.v } else { n.v }
`
const FUNCS = '"area" "flip" "length" "last"'
const USES = `
data header = mut [0:u8; 8]
data tail: *Node = (7, none)
data head: *Node = (3, tail)
global facing: Dir = South
data shapes: []Shape = [Dot, Circle((1.0, 2.0), 3.0)]

export func all(n: Count, b: Bytes) -> f32 {
  let line = Line(Point(0.0, 0.0), (3.0, 4.0))
  let c: Shape = Circle(at: line.b, r: 2.0)
  let h = header as *mut Header
  h.size = n
  facing = facing.flip()
  let points = if let Path(ps) = c { ps.len } elif let Circle(at:) = c { at.x to u32 } else { 0 }
  let far: u32 = if facing == North { 1 } else { 2 }
  return area(c) + area(Dot) + line.length() + (points + head.last() + b.len + h.size + far + shapes.len) to f32
}
test "all" { assert all(1, "ab") == 12.0 + 5.0 + 3.0 + 7.0 + 2.0 + 1.0 + 1.0 + 2.0 }
`
const AGAIN = SHAPES.slice(0, SHAPES.indexOf('type Hidden')).replaceAll('export ', '').replace(/^type Ids?\b.*\n/gm, '')

const program = async (main: string, shapes = SHAPES, includeTests = false) => {
  const { load, path } = await loadFiles({ 'main.ents': main, 'shapes.ents': shapes }, { includeTests })
  return { load, path, checked: typecheckProgram(load.modules, path, { includeTests }) }
}
const wasmOf = async (main: string, shapes = SHAPES) => {
  const { load, path, checked } = await program(main, shapes)
  expect(checked.errors.map((e) => e.message)).toEqual([])
  return wasmOfWat(programToWat(load.modules, checked.results, path))
}
// The errors of each file, with their lines
const errs = async (main: string, shapes = SHAPES): Promise<string[]> => {
  const { checked } = await program(main, shapes, true)
  return [...checked.results].flatMap(([at, { errors }]) => {
    const file = at.replace(/^.*[\\/]/, '')
    return errors.map((e) => `${file === 'main.ents' ? '' : `${file} `}${(file === 'main.ents' ? main : shapes).slice(0, e.offset).split('\n').length}: ${e.message}`)
  })
}

describe('a type another file exports', () => {
  const NAMES = '"Point" "Line" "Count" "Bytes" "Node" "Header" "Shape" "Dot" "Circle" "Dir" "North" "South"'

  test('is the type, and compiles to the bytes of the type declared again', async () => {
    const again = await wasmOf(`import "./shapes" (${FUNCS})\n${AGAIN}${USES}`)
    expect(await wasmOf(`import "./shapes" (${NAMES} ${FUNCS})\n${USES}`)).toEqual(again)
    // (wherever it is imported)
    expect(await wasmOf(`${USES}\nimport "./shapes" (${NAMES} ${FUNCS})\n`)).toEqual(again)
    // An export is a name for other files: the file that has it compiles as it would without
    expect(await wasmOf(`import "./shapes" (${FUNCS})\n${AGAIN}${USES}`, SHAPES.replace(/^export (?=type|enum)/gm, ''))).toEqual(again)
    const { ran, failed } = await runTestsOfFiles({ 'main.ents': `import "./shapes" (${NAMES} ${FUNCS})\n${USES}`, 'shapes.ents': SHAPES }, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['all'], []])
  })

  test('has another name where its declaration is written again', async () => {
    expect(await errs(`import "./shapes" (
  "Point" type Spot = (x: f32, y: f32)
  "Header" type Head = extern (tag: u8, size: u32)
  "Count" type N = u32
  "Id" type Rope = brand u32
  "Line" "length"
)
func f(p: Spot, n: N, h: *Head, id: Rope) -> f32 => length((p, p)) + (n + h.size + id as u32) to f32
`)).toEqual([])
  })

  test('is used where a type it names is not imported', async () => {
    expect(await errs('import "./shapes" ("Line" "Ids")\nfunc f(line: Line) -> f32 => line.a.x\nfunc g(ids: Ids) -> u32 => ids.len\n')).toEqual([])
  })

  test('is found through several files, and passed on under another name', async () => {
    const files = {
      'main.ents': 'import "./mid" ("Pair" "Spot" "make")\ntest "far" {\n  let p: Pair = make()\n  let s: Spot = p.a\n  assert s.x == 1.0 && p.b == 2\n}\n',
      'mid.ents': 'import "./shapes" ("Point" "Count")\nexport type Pair = (a: Spot, b: Count)\nexport type Spot = Point\nexport func make() -> Pair => ((1.0, 0.0), 2)\n',
      'shapes.ents': SHAPES,
    }
    const { ran, failed } = await runTestsOfFiles(files, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['far'], []])
  })

  test('is refused where the import writes another, where nothing exports it, and where it is no type', async () => {
    expect(await errs(`import "./shapes" (
  "Point" type A = (x: f32, z: f32)
  "Point" type B = brand u32
  "Id" type C = u32
  "area" type D = u32
  "Header" type E = (tag: u8, size: u32)
  "Shape" type F = u32
  "Circle" type G = u32
  "Point" func H(comptime T: type) -> type
  "Hidden"
  "Nope" type I = u32
)
import "env" "Size" type Size = (w: u32, h: u32)
`)).toEqual([
      `9: 'Point' in './shapes' is not a generic type`,
      `10: 'Hidden' is not exported from './shapes'`,
      `3: 'Point' in './shapes' is not a brand`,
      `5: 'area' in './shapes' is not a type`,
      `8: 'Circle' in './shapes' is not a type`,
      `11: 'Nope' is not exported from './shapes'`,
      `13: a type is imported from a source module, and 'env' is the host's: declare it here, type Size = (w: u32, h: u32)`,
      `2: import 'Point' of './shapes' writes type A = (x: f32, z: f32), but the module exports (x: f32, y: f32)`,
      `4: import 'Id' of './shapes' writes type C = u32, but the module exports a brand of u32`,
      `6: import 'Header' of './shapes' writes type E = (tag: u8, size: u32), but the module exports extern (tag: u8, size: u32)`,
      `7: import 'Shape' of './shapes' writes type F = u32, but the module exports enum { Dot, Circle(at: Point, r: f32), Path([]Point) }`,
    ])
  })

  test('is compared once every type is declared, with nothing where what is written is wrong', async () => {
    expect(await errs(`import "./shapes" (
  "Point" type A = Local
  "Point" type B = Other
  "Id" type C = brand Num
  "Point" type D = (x: Missing, y: f32)
  "Point" type E = Refused
)
type Local = (x: f32, y: Real)
type Real = f32
type Other = (x: f32)
type Num = u32
type Refused = Missing
func f(a: A, c: C) -> f32 => a.x
`)).toEqual([
      "5: unknown type 'Missing'",
      "12: unknown type 'Missing'",
      "3: import 'Point' of './shapes' writes type B = Other, but the module exports (x: f32, y: f32)",
    ])
  })

  test('that is wrong where it is declared is one error, there', async () => {
    expect(await errs('import "./shapes" ("Bad" "Empty")\nfunc f(b: Bad, e: Empty) -> u32 => 1\n', 'export type Bad = Missing\nexport enum Empty {}\n')).toEqual([
      "shapes.ents 1: unknown type 'Missing'",
      "shapes.ents 2: enum 'Empty' has no variants",
    ])
  })

  test('is one name of the module that imports it, and one export of the one that declares it', async () => {
    expect(await errs('import "./shapes" ("Point")\ntype Point = u32\nenum Circle { North }\nimport "./shapes" ("Circle" "North")\n')).toEqual([
      "2: 'Point' is already declared",
      "4: 'Circle' is already declared",
      "4: 'North' is already declared",
    ].map((e) => expect.stringContaining(e)))
    expect(await errs('export "Point" func f() -> u32 => 1\nexport type Point = u32\nexport enum E { Red }\nexport "Red" func g() -> u32 => 1\n')).toEqual([
      expect.stringContaining("1: export name 'Point' is used twice"),
      expect.stringContaining("4: export name 'Red' is used twice"),
    ])
    expect(parse('export "P" type Point = u32').errors).not.toEqual([])
    expect(await errs('test "t" {\n  import "./shapes" ("Point" "Dot")\n  assert true\n}\n')).toEqual([
      '2: a test imports no type: import Point at the top of the module',
      '2: a test imports no variant: import Dot at the top of the module',
    ])
  })
})

describe('an enum another file exports', () => {
  test('is taken apart by its variants with none imported, and built from those that are', async () => {
    expect(await errs('import "./shapes" ("Shape")\nfunc f(s: Shape) -> u32 => if let Dot = s { 0 } elif let Path(ps) = s { ps.len } else { 1 }\n')).toEqual([])
    expect(await errs('import "./shapes" ("Shape" "Dot")\nfunc f() -> Shape => Dot\nfunc g() -> Shape => Circle((0.0, 0.0), 1.0)\nfunc h(s: Dot) -> u32 => 1\n')).toEqual([
      `4: 'Dot' is a variant of Shape, not a type: write Shape`,
      `3: unknown identifier 'Circle': it is a variant of Shape, and a variant is imported by its name too, as in import "./shapes" ("Circle")`,
    ])
    // (a variant alone, whose enum has no name here)
    expect(await errs('import "./shapes" ("area" "Dot")\nfunc f() -> f32 => area(Dot)\n')).toEqual([])
  })

  test('is used beside another that has a variant of the same name', async () => {
    const files = {
      'main.ents': `import "./token" ("Token" "Word" "token")
import "./json" ("Json" "None" "json")
func of_token(t: Token) -> u32 => if let Word(w) = t { w.len } elif let None = t { 100 } else { 0 }
func of_json(j: Json) -> u32 => if let Number(n) = j { n } elif let None = j { 200 } else { 0 }
test "both" {
  assert of_token(Word("abc")) == 3 && of_token(token()) == 100
  assert of_json(None) == 200 && of_json(json()) == 7
}
`,
      'token.ents': 'export enum Token { Word([]u8), None }\nexport func token() -> Token => None\n',
      'json.ents': 'export enum Json { None, Number(u32) }\nexport func json() -> Json => Number(7)\n',
    }
    const { ran, failed } = await runTestsOfFiles(files, undefined, 'main.ents')
    expect([ran, failed]).toEqual([['both'], []])
  })

  test('is shown as it is declared, and its variants are defined where it is', async () => {
    const main = 'import "./shapes" ("Shape" "Circle")\nfunc f(s: Shape) -> Shape => if let Path(ps) = s { Circle((0.0, 0.0), 1.0) } else { s }\n'
    const { load, path, checked } = await program(main)
    const module = checked.results.get(path)!.module
    const at = (offset: number) => {
      const shown = hover(main, module, checked.results.get(path)!, offset)
      const defined = gotoDefinition(main, module, checked.results.get(path)!, offset)
      return [shown?.kind, shown?.type, defined && [defined.file?.replace(/^.*[\\/]/, ''), defined.location.offset]]
    }
    const shape = 'enum { Dot, Circle(at: Point, r: f32), Path([]Point) }'
    expect(at(main.indexOf('Shape"'))).toEqual(['type', shape, [undefined, main.indexOf('Shape"')]])
    expect(at(main.indexOf('Shape)'))).toEqual(['type', shape, [undefined, main.indexOf('Shape"')]])
    for (const use of ['Circle"', 'Circle(']) expect(at(main.indexOf(use))).toEqual(['variant', '(at: Point, r: f32) -> Shape', [undefined, main.indexOf('Circle"')]])
    expect(at(main.indexOf('Path('))).toEqual(['variant', '([]Point) -> Shape', ['shapes.ents', SHAPES.indexOf('Path(')]])
    expect(load.modules.size).toBe(2)
  })
})
