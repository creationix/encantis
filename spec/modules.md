# Modules

Programs of several source files, with the errors they give (reference 7.1, Source modules). A source whose first line names it, `// tally.ents`, is a file that those below it under its heading import. The page is one compile region: a program with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## What a file gives

A function, a global and a def of another file are its own, by a name alone or with the declaration written. The functions and globals of the two files make one module, the entry's first, and an export of the imported file is none of the program's: only the entry's are.

```ents
// tally.ents
export def large = 5
def base = 3
export def scaled = large * 2 + base
export global count: u32 = 4
export global size: (w: i32, h: i32) = (3, 4)
data table: *[4]u32 = [1, 2, 3, 4]

export func bump(by: u32) -> u32 {
  count += by
  return count
}
export func pick(i: u32) -> u32 => if i < table.len { table[i] } else { 0 }
export inline func twice(n: u32) -> u32 => n * 2
func helper(n: u32) -> u32 => n * 3
export func tripled(n: u32) -> u32 => helper(n) + base
```

```ents
import "./tally" ("bump" "pick" "twice" "tripled")
export func go(i: u32) -> u32 => bump(i) + pick(i) + twice(i)
test "calls" {
  assert go(1) == 9
  assert tripled(2) == 9
}
```

```ents
import "./tally" (
  "large" def side
  "scaled"
  "count"
  "size" global dims: (w: i32, h: i32)
  "bump" func add(n: u32) -> u32
)
data cells = [0:u8; side]
global mine = scaled
export func area() -> i32 => dims.w * dims.h
export func reset(n: u32) { count = n }
test "values" {
  assert side + scaled == 18 && cells.len == 5 && mine == 13
  assert area() == 12
  reset(7)
  assert count == 7 && add(2) == 9
  dims.w = 5
  assert area() == 20
}
```

A name of the importing file and one of the imported file's own are two, and neither sees the other:

```ents
import "./tally" ("tripled")
def base = 100
func helper(n: u32) -> u32 => n + base
test "each its own" { assert helper(1) == 101 && tripled(1) == 6 }
```

```ents
import "./tally" ("pick")
func f() -> u32 => helper(2) + base + table[0] + pick(1)
```

```errors
unknown identifier 'helper'
unknown identifier 'base'
unknown identifier 'table'
```

Two files may have one name, in two folders, and each function of one name is its own file's:

```ents
// left/side.ents
export func next(x: u32) -> u32 => x + 1
```

```ents
// right/side.ents
export func next(x: u32) -> u32 => x + 2
```

```ents
import "./left/side" ("next")
import "./right/side" ("next" func other(x: u32) -> u32)
func twice(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(f(x))
export func e(x: u32) -> u32 => twice(u32, other, x) * 10 + twice(u32, next, x)
test "each its own" { assert other(1) == 3 && next(1) == 2 && e(1) == 53 }
```

A def of a file is read as where it is declared, by what its value names there, whatever has that name where the def is used:

```ents
// rows.ents
export def rows = 3
```

```ents
// screen.ents
import "./rows" ("rows")
def base = 1
export def tall = rows
export def wide = base
```

```ents
import "./screen" ("tall" "wide")
global first: *u8 = tall
global second: *u8 = wide
func fill(t: []mut *u8, rows: u32, base: u32) {
  t[..] = tall
  t[..] = wide
}
func told(comptime rows: (u32) -> u32, comptime base: (u32) -> u32, t: []mut *u8) {
  t[..] = tall
  t[..] = wide
}
func twice(x: u32) -> u32 => x * 2
func f(t: []mut *u8) { told(twice, twice, t) }
```

```errors
cannot assign int(3) to *u8: an address needs an explicit cast (tall as *u8)
cannot assign int(1) to *u8: an address needs an explicit cast (wide as *u8)
a fill of pointers takes a pointer, not a number: for an address, write 3 as *u8
a fill of pointers takes a pointer, not a number: for an address, write 1 as *u8
a fill of pointers takes a pointer, not a number: for an address, write 3 as *u8
a fill of pointers takes a pointer, not a number: for an address, write 1 as *u8
```

## One module, whoever imports it

Two files import a third, which is in the program once: its global is one variable, whichever name it has where. It comes before those that import it.

```ents
// clock.ents
export global now: u32 = 0
export func tick() { now += 1 }
data label = "clock"
export func name() -> []u8 => label
```

```ents
// lamp.ents
import "./clock" ("tick" "now" global time: u32)
export func wait(n: u32) { for i in n { tick() } }
export func is_lit() -> bool => time % 2 == 1
```

```ents
import "./lamp" ("wait" "is_lit")
import "./clock.ents" ("now" "name")
test "one clock" {
  wait(3)
  assert now == 3 && is_lit()
  now = 4
  assert !is_lit()
  assert name().len == 5
}
```

A global is exported under any name, and is one variable under each:

```ents
// dial.ents
export "the level" global level: (at: u32, top: u32) = (2, 9)
export func raise() { level.at += 1 }
```

```ents known-bug=#988
import "./dial" ("the level" global shown: (at: u32, top: u32) "raise")
test "one variable" {
  raise()
  assert shown.at == 3 && shown.top == 9
  shown.at = 7
  raise()
  assert shown.at == 8
}
```

What a file imports is not what it exports:

```ents
import "./lamp" ("tick")
func f() { tick() }
```

```errors
'tick' is not exported from './lamp'
```

## Data

The data of each file lies before that of the files that import it. In a file what it declares comes first, its `data` and its globals in the order written, and then the literals of its code.

```ents
// words.ents
data names = ["ab", "cde"]
export func name(i: u32) -> []u8 => if i < 2 { names[i] } else { "none" }
```

```ents
data early = "early"
import "./words" ("name")
data z: *[!]u8 = "ends"
export func g() -> []u8 => early
export func h() -> *[!]u8 => z
export func j() -> []u8 => "literal"
test "each is where it is said to be" {
  assert name(1).len == 3 && name(5).len == 4
  for i, c in g() { assert c == (early[i] ?? 0) }
  for i, c in name(1) { assert c == 'c' + i as u8 }
}
```

A test that imports a file before the program does changes nothing of that order:

```ents
// left.ents
data one = [1:u32, 2]
export func left() -> u32 => one as u32
```

```ents
// right.ents
data two = [3:u32, 4]
export func right() -> u32 => two as u32
```

```ents
test "a file that the program imports after another" {
  import "./right" ("right")
  assert right() > 0
}
import "./left" ("left")
import "./right" ("right" func other() -> u32)
data own = [5:u8]
export func places() -> (a: u32, b: u32, c: u32) => (left(), other(), own as u32)
test "lies after it" { let p = places()  assert p.a < p.b && p.b < p.c }
```

The order of one file and another, each with all that it can lay out:

```ents
// laid.ents
data d = [1:u8, 2, 3]
global g = &[31:u8, 32, 33]
export func literal() -> u32 => (&[7:u8, 8, 9]) as u32
export func declared() -> u32 => d as u32
export func of_global() -> u32 => g as u32
export func text() -> u32 => "term" as u32
```

```ents
import "./laid" ("literal" "declared" "of_global" "text")
data mine = [21:u8, 22, 23]
global held = &[41:u8, 42, 43]
func own() -> u32 => (&[11:u8, 12, 13]) as u32
test "file by file" {
  assert declared() == 8 && of_global() == 11 && literal() == 14 && text() == 17
  assert (mine as u32) == 21 && (held as u32) == 24 && own() == 27
}
```

A block with a place keeps it, and no two files put theirs in one:

```ents
// placed.ents
data low @ 0x100 = [1:u8, 2, 3]
export func first() -> u8 => low[0]
```

```ents
import "./placed" ("first")
data high @ 0x103 = [4:u8]
test "side by side" { assert first() + high[0] == 5 }
```

```ents
import "./placed" ("first")
data there @ 0x101 = [1:u8]
export func f() -> u8 => first() + there[0]
```

```errors
cannot place there at 257: it overlaps low, at 256 to 259, in placed.ents
```

An inline function that a file has, and that nothing in the program calls, leaves none of its literals there:

```ents
// names.ents
export inline func filled() -> []u8 => &[7; 70000]
export inline func named(k: u32) -> []u8 => if k == 0 { "none" } else { "some" }
export func one() -> u32 => 1
data own = [5:u8]
export func last() -> u32 => own as u32
```

```ents
import "./names" ("one" "last")
memory 1
export func f() -> u32 => one()
test "the data of the file is the first" { assert last() == 8 }
```

```ents
import "./names" ("last" "named")
test "what only a test calls is a test's" {
  assert last() == 8
  assert (named(0).ptr as u32) == 9
}
```

## The memory

A program has one memory, whichever file declares it, and it is as that file says: its pages, and whether it is exported.

```ents
// pages.ents
memory 3
data m = "in it"
export func first() -> u8 => m[0]
```

```ents
import "./pages" ("first")
export func go() -> u8 => first()
test "a byte" { assert go() == 'i' }
```

```ents
import "./pages" ("first")
memory 2
export func go() -> u8 => first()
```

```errors
memory is already declared: a program has one memory declaration at most (first declared at pages.ents:2:1)
```

The first of several is the program's, and what is said is said of those after it:

```ents
// one_page.ents
export "a" memory 1
data d = [1:u8]
export func first() -> u8 => d[0]
```

```ents
// two_pages.ents
export "b" memory 2
export func second() -> u8 => 1
```

```ents
import "./one_page" ("first")
import "./two_pages" ("second")
export "c" memory 3
export "a" func e() -> u8 => first()
export "b" func e2() -> u8 => second()
```

```errors
memory is already declared: a program has one memory declaration at most (first declared at one_page.ents:2:1)
memory is already declared: a program has one memory declaration at most (first declared at one_page.ents:2:1)
```

A file is named by its path where another has its name:

```ents
// up/page.ents
memory 1
export func f() -> u32 => 1
```

```ents
// down/page.ents
memory 1
export func f() -> u32 => 1
```

```ents
import "./up/page" ("f")
import "./down/page" ("f" func g() -> u32)
export func e() -> u32 => f() + g()
```

```errors
memory is already declared: a program has one memory declaration at most (first declared at up/page.ents:2:1)
```

An exported one is beside what the entry exports to the host, and its name is taken there. (A def is exported to files alone.)

```ents
// shown.ents
export "bytes" memory
data m = "in it"
export func first() -> u8 => m[0]
```

```ents
import "./shown" ("first")
export "bytes" def many = 5
export func go() -> u8 => first()
```

```ents known-bug=#1000
import "./shown" ("first")
export "bytes" func go() -> u8 => first()
export "bytes" global all: u32 = 5
```

```errors
export name 'bytes' is used twice: give one an explicit name, as in export "bytes_2" func go(...)
export name 'bytes' is used twice: give one an explicit name, as in export "bytes_2" global all
```

## The host

What a file imports of the host is its own, and two files may give one name to two things of the host:

```ents
// reads_other.ents
import "other" (
  "f" func f(x: u32) -> u32
  "g" global g: u32
)
export func a() -> u32 => f(2) + g
```

```ents
import "env" (
  "f" func f(x: u32) -> u32
  "g" global g: u32
)
import "./reads_other" ("a")
export func e() -> u32 => a() + f(1) + g
```

A wasm module has at most 100000 imports and as many exports. What the host is given is the entry's alone, and not its defs; what it gives is what all files import of it.

```ents
// wide.ents
export global a: [65535]u8 = [0; 65535]
export global b: [34466]u8 = [0; 34466]
export func first() -> u8 => a[0]
```

```errors
the program exports more than 100000 wasm functions, globals and memories, the most a wasm module has (here b: [34466]u8 is 34466) — share a large value through memory, behind a pointer
```

```ents
import "./wide" ("first")
export func e() -> u8 => first()
```

```ents
export global a: [65535]u8 = [0; 65535]
export global b: [34464]u8 = [0; 34464]
export func first() -> u8 => a[0]
export def many = 5
```

```ents
// own_memory.ents
export "bytes" memory 1
export func one() -> u8 => 1
```

```ents known-bug=#1000
import "./own_memory" ("one")
export global a: [65535]u8 = [0; 65535]
export global b: [34464]u8 = [0; 34464]
export func first() -> u8 => one()
```

```errors
the program exports more than 100000 wasm functions, globals and memories, the most a wasm module has — share a large value through memory, behind a pointer
```

```ents
// takes_many.ents
import "m" "a" global a: [65535]u8
export func first() -> u8 => a[0]
```

```ents
import "./takes_many" ("first")
import "m" "b" global b: [65535]u8
export func e() -> u8 => first() + b[0]
```

```errors
the program imports more than 100000 wasm functions and globals, the most a wasm module has (here b: [65535]u8 is 65535) — share a large value through memory, behind a pointer
```

## Types

An imported type is the exporter's, by its name alone or as the import writes it. What a type names needs no import.

```ents
// shapes.ents
export type Point = (x: f32, y: f32)
type Hidden = (a: u32, b: u32)
export type Pair = (l: Hidden, r: Hidden)
export enum Shape { Dot, Circle(r: f32), Box(w: f32, h: f32) }
export func pair(a: u32) -> Pair => ((a, a + 1), (a + 2, a * 3))
export func area(s: Shape) -> f32 =>
  if let Circle(r) = s { r * r * 3.0 } elif let Box(w, h) = s { w * h } else { 0.0 }
export func origin() -> Point => (0.0, 1.0)
```

```ents
import "./shapes" ("Point" "Pair" "Shape" "Dot" "Circle" "Box" "area" "origin" "pair")
func sum(p: Point) -> f32 => p.x + p.y
func ends(n: u32) -> u32 {
  let v = pair(n)
  return v.l.a + v.r.b
}
func or_one(s: Shape) -> f32 => area(s) + if let Dot = s { 1.0 } else { 0.0 }
test "types" {
  assert ends(2) == 8
  assert area(Circle(2.0)) + area(Dot) + area(Box(w: 2.0, h: 3.0)) == 18.0
  assert sum(origin()) + sum((1.0, 2.0)) == 4.0
  assert or_one(Dot) == 1.0
}
```

```ents
import "./shapes" ("Point" type Spot = (x: f32, y: f32)  "origin" func start() -> Spot)
func across(s: Spot) -> f32 => s.x + s.y
test "under another name" {
  let (x:, y:) = start()
  assert across(Spot(x: x, y: y)) == 1.0 && across((1.0, 2.0)) == 3.0
}
```

A pattern finds the variants in the value's enum, and a value is made of one that is imported:

```ents
import "./shapes" ("Shape" "Circle" "area")
func radius(s: Shape) -> f32 => if let Circle(r) = s { r } elif let Dot = s { 0.0 } else { 1.0 }
func dot() -> Shape => Dot
test "a circle" { assert radius(Circle(2.0)) == area(Circle(1.0)) - 1.0 }
```

```errors
unknown identifier 'Dot': it is a variant of Shape, and a variant is imported by its name too, as in import "./shapes" ("Dot")
```

A type and a variant are seen above their import too, in a constant as anywhere else. What is no type or variant is not, as none is that the file declares there:

```ents
// colors.ents
export enum Color { Red, Blue, Mix(u32) }
export type Size = (w: u32, h: u32)
export def side = 7
```

```ents
global color: Color = Red
data row = [Red, Blue, Mix(2)]
def bytes = sizeof(Size)
import "./colors" ("Color" "Red" "Blue" "Mix" "Size")
test "above the import" {
  assert if let Red = color { true } else { false }
  assert if let Mix(n) = row[2] { n == 2 } else { false }
  assert bytes == 8
}
```

```ents
global wide: u32 = side
global green: u32 = Green
import "./colors" ("side" "Green")
```

```errors
'Green' is not exported from './colors'
unknown identifier 'side'
```

An enum that its file exports as a type alone has no variants there to import. Another file that is imported from may have them:

```ents
// hues.ents
export enum Hue { Warm, Cold }
```

```ents
// tints.ents
import "./hues" ("Hue")
enum Shade { Light, Dark }
export type Tint = Hue
export type Tone = Shade
```

```ents known-bug=#991
import "./tints" ("Tint" "Tone")
func a() -> Tint => Warm
func b() -> Tone => Dark
```

```errors
unknown identifier 'Warm': it is a variant of Hue, which './tints' does not export
unknown identifier 'Dark': it is a variant of Shade, which './tints' does not export
```

```ents known-bug=#991
import "./tints" ("Tint")
import "./hues" ("Hue")
func a() -> Tint => Warm
```

```errors
unknown identifier 'Warm': it is a variant of Hue, and a variant is imported by its name too, as in import "./hues" ("Warm")
```

A variant that is left out of its own file is unknown in the others, as any name that they don't import:

```ents
// left_out.ents
type Mode = u32
export enum Mode { Slow, Quick }
export func one() -> u32 => 1
```

```errors
'Mode' is already declared (first declared at 2:6)
```

```ents
import "./left_out" ("one")
export func e() -> u32 => Quick
```

```errors
'Mode' is already declared (first declared at 2:6)
unknown identifier 'Quick'
```

Two types of one name are told apart, and a fix is given for the name alone:

```ents
// pairs.ents
export type Pair = (y: u32, x: u32)
export func first(p: Pair) -> u32 => p.y
```

```ents
import "./pairs" ("first")
type Pair = (x: u32, y: u32)
func f(p: Pair) -> u32 => first(p)
```

```errors
argument 1: cannot assign Pair ((x: u32, y: u32)) to Pair ((y: u32, x: u32)): its fields have the names of Pair's in another order, and only a literal gives fields by name; give the value the type Pair where it is made
```

## Brands

A brand is the exporter's, also where an import writes it, and wherever the import that writes it stands: a type that names it, written above it, has the exporter's too.

```ents
// ropes.ents
export type RopeId = brand u32
export type Rope = (id: RopeId, length: u32)
export func longer(a: Rope, b: Rope) -> RopeId => if a.length > b.length { a.id } else { b.id }
```

```ents
import "./ropes" (
  "Rope" type Rope = (id: RopeId, length: u32)
  "RopeId" type RopeId = brand u32
  "longer"
)
test "the brand of the file" {
  let a = Rope(7, 10)
  assert longer(a, Rope(id: 8 as RopeId, length: 20)) == 8
}
```

```ents
import "./ropes" ("RopeId" type Id = brand u32  "longer" "Rope")
func id_of(r: Rope) -> Id => r.id
test "under another name" { assert id_of(Rope(7, 10)) as u32 == 7 }
```

Another name of a brand is the brand, and an import writes it as it is declared or as what it is:

```ents
// nodes.ents
export type Node = brand u32
export type Leaf = Node
export type Count = u32
export func number(n: Node) -> u32 => n as u32
```

```ents
import "./nodes" ("Node" "Leaf" type Root = Node  "number")
test "one brand" { assert number(3 as Root) == 3 && number(4 as Node) == 4 }
```

```ents
import "./nodes" ("Leaf" type Root = Node  "Node" type Own = brand u32  "Node" "Leaf" type Last = brand u32)
func f(a: Root, b: Own) -> bool => a == b
func g(a: Last) -> Node => a
```

```ents
import "./nodes" ("Node"  "Leaf" type A = u32  "Count" type B = Node  "Leaf" type C = brand u8)
```

```errors
import 'Leaf' of './nodes' writes type A = u32, but the module exports a brand of u32
import 'Count' of './nodes' writes type B = Node, but the module exports u32
import 'Leaf' of './nodes' writes type C = brand u8, but the module exports a brand of u32
```

A brand of the same number declared here is another:

```ents
type RopeId = brand u32
import "./ropes" ("Rope" type Rope = (id: RopeId, length: u32))
func f(r: Rope) -> u32 => r.length
```

```errors
import 'Rope' of './ropes' writes type Rope = (id: RopeId, length: u32), but the module exports (id: RopeId, length: u32)
```

```ents
import "./ropes" ("RopeId" type Id = u32  "Rope" type Own = brand (id: u32, length: u32)  "longer" type L = u32)
func f(i: Id) -> u32 => 0
```

```errors
'Rope' in './ropes' is not a brand
'longer' in './ropes' is not a type
import 'RopeId' of './ropes' writes type Id = u32, but the module exports a brand of u32
```

What an import writes of a function says whose brand each is, where the two read alike, or what each is of:

```ents
// ids.ents
export type UserId = brand u32
export type Pair = (a: u32, b: u32)
type Hidden = u32
export func first() -> UserId => 1 as UserId
export func number(id: UserId) -> u32 => id as u32
export func at(id: *UserId) -> u32 => id.* as u32
export func sum(p: Pair) -> u32 => p.a + p.b
export func hidden(x: Hidden) -> Hidden => x
```

```ents
import "./ids" ("first" func () -> UserId  "number")
type UserId = brand u32
```

```errors
import 'first' of './ids' writes func() -> UserId, but the module exports func() -> UserId: the UserId written here is example.ents's, and the one it exports is ids.ents's. A brand is its module's own, and another module uses it by importing it, as in "UserId" type UserId = brand u32
```

```ents
import "./ids" ("first" func () -> UserId  "number")
type UserId = brand u64
```

```errors
import 'first' of './ids' writes func() -> UserId, but the module exports func() -> UserId: UserId is a brand of u64 here, and of u32 there
```

So does a value of the one that is given where the other is wanted, each under the name that this file has for it, and a brand in a type after the types. Two types that are no brands are shown with what each is.

```ents
import "./ids" ("UserId" type Id = brand u32  "number" "at" "sum")
type UserId = brand u32
type Pair = (a: u8, b: u8, c: u8)
func one(id: UserId) -> u32 => number(id)
func two(id: *UserId) -> u32 => at(id)
func three(id: UserId) -> Id => id
func four(p: Pair) -> u32 => sum(p)
```

```errors
argument 1: cannot assign UserId (example.ents's) to Id (ids.ents's UserId)
argument 1: cannot assign *UserId to *UserId: the UserId here is example.ents's, and the one wanted is Id (ids.ents's UserId)
cannot assign UserId to Id
argument 1: cannot assign Pair ((a: u8, b: u8, c: u8)) to Pair ((a: u32, b: u32))
```

A type that the import can't have is said once, and what it writes with it is not compared.

```ents
import "./ids" ("Hidden" type H = u32  "hidden" func shown(x: H) -> H)
func f() -> u32 => 1
```

```errors
'Hidden' is not exported from './ids'
```

A table that a brand indexes is written with the brand, by the name it has here.

```ents
// tables.ents
export type Row = brand u32#2
export type Grid = [Row][2]u32
export func at(g: *Grid, r: Row, i: u32#2) -> u32 => g[r][i]
```

```ents
import "./tables" ("Row" type R = brand u32#2  "Grid" type Grid = [R][2]u32  "at")
data grid: *Grid = [[1, 2], [3, 4]]
test "by its brand" { assert at(grid, 1 as R, 0) == 3 }
```

```ents
import "./tables" ("Row"  "Grid" type A = [2][2]u32  "Grid" type B = [Own][2]u32  "Grid" type C = brand [2][2]u32)
type Own = brand u32#2
```

```errors
'Grid' in './tables' is not a brand
import 'Grid' of './tables' writes type A = [2][2]u32, but the module exports [2][2]u32
import 'Grid' of './tables' writes type B = [Own][2]u32, but the module exports [2][2]u32
```

## Generics

A generic function and a generic type are their file's own, which may use them in what it gives others. Those of one name in two files are two.

```ents
// picks.ents
func pick(comptime T: type, a: T, b: T, c: bool) -> T => if c { a } else { b }
func Two(comptime T: type) -> type => (l: T, r: T)
func sum(t: Two(u32)) -> u32 => t.l + t.r
func least(comptime T: ord, s: []T, most: T) -> (found: T) {
  found = most
  for x in s { if x < found { found = x } }
}
data words = [9:u32, 4, 7]
export func either(c: bool) -> u32 => pick(3:u32, 4, c) + (pick(1:u8, 2, c) as u32)
export func both(a: u32) -> u32 => sum(pick(Two(u32)(a, 1), (2, 3), a > 5))
export func smallest() -> u32 => least(words, 10)
export inline func first(a: u32, b: u32) -> u32 => pick(a, b, true)
```

```ents
import "./picks" ("either" "both" "smallest" "first")
data marks = [8:u8, 5, 6]
func pick(comptime T: type, a: T, b: T, c: bool) -> T => if c { b } else { a }
func Two(comptime T: type) -> type => (r: T, l: T)
func swap(comptime T: type, t: Two(T)) -> Two(T) => (r: t.l, l: t.r)
export func go(c: bool) -> u32 => pick(either(c), both(9), c) + swap((r: 1:u32, l: 2)).r
test "each file its own" {
  assert either(true) == 4 && either(false) == 6
  assert both(9) == 10 && both(1) == 5 && smallest() == 4 && first(1, 2) == 1
  assert pick(marks[0], marks[1], true) == 5
  assert go(true) == 12 && go(false) == 8
}
```

A generic is given a type or a function of another file as it is given one of its own, and makes one instance for it, whatever name an import gives it.

```ents
// orders.ents
export func up(a: u32, b: u32) -> bool => a < b
export func down(a: u32, b: u32) -> bool => a > b
export func hash(k: u32) -> u32 => k * 31
export type Point = (x: u32, y: u32)
export enum Maybe { No, Yes(u32) }
export func same(a: Point, b: Point) -> bool => a.x == b.x && a.y == b.y
export func flat(k: Point) -> u32 => k.x * 100 + k.y
```

```ents
import "./orders" ("up" "down" "hash" "Point" "Maybe" "No" "Yes" "same" "flat" "up" func rising(a: u32, b: u32) -> bool)
func above(a: u32, b: u32) -> bool => a > b
func first(comptime T: type, comptime before: (T, T) -> bool, a: T, b: T) -> T => if before(a, b) { a } else { b }
func pick(comptime T: type, a: T, b: T, c: bool) -> T => if c { a } else { b }
func Cell(comptime K: type, comptime h: (K) -> u32) -> type => (key: K, n: u32)
func fill(comptime K: type, comptime h: (K) -> u32, c: *mut Cell(K, h), k: K) {
  c.key = k
  c.n = h(k)
}
func index(comptime K: type, comptime eq: (K, K) -> bool, s: []K, k: K) -> u32 {
  for i in s.len { if eq(s[i], k) { return i } }
  return s.len
}
data points = [Point(1, 2), (3, 4), (5, 6)]
data held: *mut Cell(Point, flat) = mut ((0, 0), 0)
export func go(a: u32, b: u32) -> u32 =>
  first(u32, up, a, b) * 1000 + first(u32, down, a, b) * 100 + first(u32, above, a, b) * 10 + first(u32, rising, a, b)
export func fills(c: *mut Cell(u32, hash), k: u32) { c.fill(k) }
export func number(m: Maybe) -> u32 => if let Yes(n) = pick(m, No, true) { n } else { 0 }
export func at(x: u32, y: u32) -> u32 => index(Point, same, points, (x, y))
test "given another file's" {
  assert go(1, 2) == 1221
  assert held.*.n == 0
  fill(Point, flat, held, (3, 4))
  assert held.*.n == 304 && held.*.key.y == 4
  assert number(Yes(4)) == 4 && number(No) == 0
  assert at(3, 4) == 1 && at(4, 3) == 3
}
```

An instance that is given a function of another file is the function written by hand with it, also in what is known of that function: it writes no memory here, so the address stays where it is while it runs.

```ents
import "./orders" ("hash")
type Cell = (key: u32, n: u32)
func fill(comptime h: (u32) -> u32, c: *mut Cell, k: u32) { c.* = (k, h(k)) }
export func go(c: *mut Cell, k: u32) { fill(hash, c, k) }
export func by_hand(c: *mut Cell, k: u32) { c.* = (k, hash(k)) }
```

A type that a generic type makes is exported as what it is. An import may write it out, or as a brand where it is one, and tells what it is there where it is another.

```ents
// makes.ents
func Two(comptime T: type) -> type => (l: T, r: T)
func Handle(comptime T: type) -> type => brand T
func Tally(comptime K: type, comptime h: (K) -> u32) -> type => (k: K, n: u32)
export func hash(k: u32) -> u32 => k * 31
export type Pair = Two(u32)
export type Id = Handle(u8)
export type Held = Tally(u32, hash)
export def size = sizeof(Two(u32))
export func swapped(p: Pair) -> Pair => (l: p.r, r: p.l)
export func held(k: u32) -> Held => (k, hash(k))
```

```ents
import "./makes" ("Pair" type Both = (l: u32, r: u32)  "Id" type Id = brand u8  "Held"  "size"  "swapped"  "held"  "hash")
func Two(comptime T: type) -> type => (l: T, r: T, both: T)
func Tally(comptime K: type, comptime h: (K) -> u32) -> type => (k: K, n: u32)
func doubled(comptime K: type, comptime h: (K) -> u32, t: Tally(K, h)) -> u32 => t.n * 2
func same(comptime T: eq, a: T, b: T) -> bool => a == b
test "what each is" {
  let (l:, r:) = swapped((1, 2))
  assert l == 2 && r == 1 && Both(l: 3, r: 4).r == 4
  assert same(3 as Id, 3 as Id) && doubled(held(2)) == 124
  assert size == 8 && sizeof(Two(u32)) == 12
}
```

```ents
import "./makes" ("Pair" type A = u8  "Id" type B = u8  "Id" type C = brand u32  "Held" type D = Tally(u32, hash)  "Pair" type E = brand (l: u32, r: u32))
func hash(k: u32) -> u32 => k * 31
func Tally(comptime K: type, comptime h: (K) -> u32) -> type => (k: K, n: u32)
```

```errors
'Pair' in './makes' is not a brand
import 'Pair' of './makes' writes type A = u8, but the module exports (l: u32, r: u32)
import 'Id' of './makes' writes type B = u8, but the module exports a brand of u8
import 'Id' of './makes' writes type C = brand u32, but the module exports a brand of u8
import 'Held' of './makes' writes type D = Tally(u32, hash), but the module exports (k: u32, n: u32)
```

Two brands of one name, or two functions, are apart by their files, and so are the types that a generic type makes of them.

```ents
// ones.ents
export type Id = brand u32
export func small(n: u8) -> bool => n < 3
```

```ents
// twos.ents
export type Id = brand u32
export func small(n: u8) -> bool => n < 4
```

```ents
import "./ones" ("Id" type One = brand u32  "small" func small1(n: u8) -> bool)
import "./twos" ("Id" type Two = brand u32  "small" func small2(n: u8) -> bool)
type Id = brand u32
func small(n: u8) -> bool => n < 5
func is(comptime f: (u8) -> bool, n: u8) -> bool => f(n)
func size(comptime T: type, s: []T) -> u32 => s.len * sizeof(T)
func Handle(comptime T: type) -> type => brand u32
func Bag(comptime T: type, comptime f: (T) -> bool) -> type => (k: T)
func fits(comptime T: type, comptime f: (T) -> bool, b: *Bag(T, f)) -> bool => f(b.k)
export func counts(n: u8) -> u32 {
  let c: u32 = 0
  if is(small1, n) { c += 1 }
  if is(small2, n) { c += 1 }
  if is(small, n) { c += 1 }
  return c
}
func sizes(a: []One, b: []Two, c: []Id) -> u32 => size(a) + size(b) * 10 + size(c) * 100
func handles(a: []Handle(One), b: []Handle(Two), c: []Handle(Id)) -> u32 => size(a) + size(b) * 10 + size(c) * 100
func bags(a: *Bag(u8, small1), b: *Bag(u8, small2), c: *Bag(u8, small)) -> bool => a.fits() || b.fits() || c.fits()
test "three of each" {
  assert counts(2) == 3 && counts(3) == 2 && counts(4) == 1
  assert sizes(&[1 as One], &[2 as Two, 3 as Two], &[]) == 84
  assert handles(&[], &[], &[1 as Handle(Id)]) == 400
  assert !bags(&(k: 4), &(k: 4), &(k: 5)) && bags(&(k: 4), &(k: 3), &(k: 5))
}
```

```ents
import "./ones" ("Id" type One = brand u32  "small")
import "./twos" ("Id" type Two = brand u32  "small" func small2(n: u8) -> bool)
func Handle(comptime T: type) -> type => brand u32
func Bag(comptime T: type, comptime f: (T) -> bool) -> type => (k: T)
func is(comptime K: type, comptime f: (K) -> bool, n: K) -> bool => f(n) && small(n)
func a(p: *One) -> *Two => p
func b(p: Handle(One)) -> Handle(Two) => p
func c(p: *Bag(u8, small)) -> *Bag(u8, small2) => p
func d(n: u32) -> bool => is(u8, small2, 3)
func e(comptime T: type, comptime f: (u8) -> bool, n: T) -> u32 { let s: u8 = sizeof(T) * 100  return s }
func g(p: [4]u32) -> u32 => e([4]u32, small, p) + e([4]u32, small2, p)
```

```errors
no function 'small' accepts (K)
cannot assign *One to *Two
cannot assign Handle(One) to Handle(Two)
cannot assign *Bag(u8, small) to *Bag(u8, small)
cannot assign u32 to u8: 1600 does not fit, in e(T = [4]u32, f = small (ones.ents))
cannot assign u32 to u8: 1600 does not fit, in e(T = [4]u32, f = small (twos.ents))
```

Data that a signature measures is laid out once, in each file.

```ents
// measured.ents
data row = mut [0:u8; 12]
export func at(i: u32#(row.len)) -> *mut u8 => &row[i]
```

```ents
import "./measured" ("at")
data cells = mut [0:u16; 5]
func cell(i: u32#(cells.len)) -> *mut u16 => &cells[i]
export func put(i: u32#5) -> u32 {
  let (own, other) = (cell(i), at(i))
  own.* = 7
  other.* = 8
  return at(i) as u32
}
test "in each file" { assert put(2) == at(0) as u32 + 2 && cells[2] == 7 }
```

What a def of another file names is that file's, also where a type parameter has the name.

```ents
// sized.ents
type T = (a: u32, b: u32)
export def size = sizeof(T)
export def large = 300 as u32
```

```ents
import "./sized" ("size" "large")
func of(comptime T: type, x: T) -> u32 => sizeof(T) + size * 10 + large
test "the type there" { assert of(1:u8) == 381 && of(1:u64) == 388 }
```

An error in an instance is said where it is written, with the call that asked for it, in the file of both.

```ents
// asks.ents
func many(comptime T: type, x: T) -> T => [x; 40000][1]
func twice(comptime T: type, x: T) -> T => many(x)
export func ask(p: (u32, u32)) -> u32 => twice(p).0
export func fine(x: u32) -> u32 => twice(x)
```

```errors
function 'many' needs more than 50000 registers, the most a wasm function has (here (u32, u32), written out 40000 times, is 80000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0), in many(T = (u32, u32))
```

```ents
import "./asks" ("ask" "fine")
export func go() -> u32 => ask((1, 2)) + fine(1)
```

```errors
function 'many' needs more than 50000 registers, the most a wasm function has (here (u32, u32), written out 40000 times, is 80000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0), in many(T = (u32, u32))
```

What a type is made of is read the same in every file: a number is found in a type that another file declares, in what its generic type was applied to, and a generic of one file is given what another's generic made. Nothing is computed back from a length that is computed.

```ents
// kinds.ents
func R(comptime k: u32) -> type => (p: *[k]u8)
func Q(comptime k: u32) -> type => (r: R(k), x: u8)
func Skip(comptime n: u32) -> type => u32
func f(comptime n: u32, a: Q(n)) -> u32 => n
func h(comptime n: u32, a: (*[n + 0]u8, *[n]u8)) -> u32 => n
func plain(comptime n: u32, a: Skip(n), q: *[n]u8) -> u32 => a / 1000000000 + n
export type Three = Q(3)
export type Row = (p: *[4]u8)
data three = [0:u8; 3]
export func calls(q: Three, p: *[2]u8) -> u32 => f(q) * 100 + h((p, p)) * 10 + plain(4000000000, three)
```

```ents
import "./kinds" ("Three" "Row" "calls")
func R(comptime k: u32) -> type => (p: *[k]u8)
func own(comptime n: u32, a: R(n)) -> u32 => n
func theirs(comptime n: u32, a: (r: R(n), x: u8)) -> u32 => n
func both(q: Three, row: Row) -> u32 => theirs(q) * 10 + own(row)
export memory 1

test "what a type of another file is made of" {
  assert calls((r: (p: &[1, 2, 3]), x: 1), &[1, 2]) == 327
  assert both((r: (p: &[1, 2, 3]), x: 1), (p: &[1, 2, 3, 4])) == 34
}
```

```ents
import "./kinds" ("Three")
func R(comptime k: u32) -> type => (p: *[k]u8)
func own(comptime n: u32, a: R(n + 0)) -> u32 => n
func calls(q: Three) -> u32 => own(q.r)
```

```errors
cannot infer n for 'own': 'R(n + 0)' has no length that is n alone; write the value argument
```

A signature that needs itself is refused where it is written, in the file it is in, and a file that imports it is checked to its end: nothing is asked for again without end, also where a signature needs a function of another file beside itself.

```ents known-bug=#1013
// loops.ents
func c(comptime n: u32) -> u32#(c(n + 1)) => 0
func s(comptime n: u32, p: *[s(n, p)]u8) -> u32 => n
func d(comptime n: u32) -> u32#(e(n)) => 0
func e(comptime n: u32) -> u32#((n).d()) => 0
export func go(p: *[2]u8) -> u32 => c(3) + d(2) + s(2, p)
export func one() -> u32 => 1
```

```errors
range bound must be a compile-time constant
array length must be a compile-time constant
range bound must be a compile-time constant
range bound must be a compile-time constant
```

```ents known-bug=#1013
import "./loops" ("go" "one")
func own(comptime n: u32) -> u32#(one() + own(n)) => 0
export func g(p: *[2]u8) -> u32 => go(p) + own(1)
```

```errors
range bound must be a compile-time constant
array length must be a compile-time constant
range bound must be a compile-time constant
range bound must be a compile-time constant
range bound must be a compile-time constant
```

A generic may be named in its own signature where it does not need itself, with a type and a function of another file in it.

```ents
// links.ents
export type Link = (value: u32, next: ?*Link)
export func hash_link(s: *Link, k: u32) -> u32 => k + s.value
```

```ents
import "./links" ("Link" "hash_link")
func Node(comptime T: type) -> type => (value: T, next: ?*Node(T))
func Bag(comptime K: type, comptime hash: (*Link, K) -> u32) -> type => (n: u32, first: ?*Link)
func size(comptime K: type, comptime hash: (*Link, K) -> u32, s: *Bag(K, hash), k: K) -> u32 {
  if let first = s.first { return hash(first, k) }
  return 0
}
func len(comptime T: type, p: *Node(T)) -> (n: u32) {
  n = 1
  if let next = p.next { n += len(next) }
}
func all(p: *Link, s: *Bag(u32, hash_link)) -> u32 => len(p) * 10 + size(s, 7)
export memory 1

test "named in its own signature, with another file's" {
  assert all(&(value: 1, next: &(value: 2, next: none)), &(n: 1, first: &(value: 2, next: none))) == 29
}
```

A generic is imported as a function is, and a generic type as a type. Each is made in its own file, once for all that give it the same.

```ents
// shared.ents
export func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
export func Pair(comptime T: type) -> type => (l: T, r: T)
export func three() -> u32 => larger(2:u32, 3)
```

```ents
import "./shared" ("larger" "Pair" "three")
func sum(p: Pair(u32)) -> u32 => p.l + p.r
test "of another file" { assert larger(1:u32, 2) == 2 && larger(1.0:f32, 0.5) == 1.0 && sum((1, 2)) == three() }
```

What is imported is the other file's own, with the functions, the data and the names that it has there, whatever has those names here. A function of this file goes to it as an argument, and an import's own name for it makes no second instance.

```ents
// kit.ents
data name = "kit"
func next(comptime T: int, n: T) -> T => n + 1
export func Tally(comptime T: type) -> type => (item: T, n: u32)
export func tick(comptime T: type, t: *mut Tally(T), item: T) {
  t.item = item
  t.n = next(t.n)
}
export func each(comptime T: type, comptime f: (T) -> T, xs: []mut T) {
  for i in xs.len { xs[i] = f(xs[i]) }
}
export func Keyed(comptime K: type, comptime hash: (K) -> u32) -> type => (key: K)
export func hashed(comptime K: type, comptime hash: (K) -> u32, k: Keyed(K, hash)) -> u32 => hash(k.key) + name.len
export func half(x: u32) -> u32 => x / 2
export func fives(t: *mut Tally(u32)) { tick(t, 5) }
```

```ents
import "./kit" (
  "Tally" "tick" "each" "hashed" "half" "fives"
  "Keyed" func Key(comptime T: type, comptime f: (T) -> u32) -> type
  "tick" func count(comptime T: type, t: *mut Tally(T), item: T)
)
data name = "main"
func next(x: u32) -> u32 => x + 10
func hash(x: u8) -> u32 => x as u32 + name.len
type Words = Tally([]u8)
data three = mut [2:u32, 4, 6]
export func go(t: *mut Tally(u32), xs: *mut [3]u32) -> u32 {
  t.tick(4)
  fives(t)
  each(next, xs)
  each(half, xs)
  return t.n * 1000 + t.item * 100 + xs[0]
}
export func keys(x: u8, y: u32) -> u32 {
  let k: Key(u32, half) = (key: y)
  return hashed(Key(u8, hash)(x)) * 100 + k.hashed()
}
test "of another file" {
  data tally = mut Tally(u32)(0, 0)
  data words = mut Words("", 0)
  assert go(tally, three) == 2506
  assert keys(3, 8) == 1007
  count(words, "last")
  assert words.item.len == 4 && words.n == 1
}
```

A length may come from the size of an imported generic type.

```ents
// pairs.ents
export func Two(comptime T: type) -> type => [2]T
```

```ents
import "./pairs" ("Two")
def size = sizeof(Two(u8))
def most = size * 2
func Ring(comptime T: type) -> type => (at: u32#most, v: [most]T)
func push(comptime T: type, r: *mut Ring(T), x: T) { r.v[r.at] = x }
data ring: *mut Ring(u8) = mut (0, [0; most])
test "a ring" { ring.push(4)  assert ring.v[0] == 4 }
```

A declaration that an import writes is held to the export in the classes of the type parameters of a generic function. Nothing else of it is compared, and no name in it has to be one here.

```ents
// classes.ents
export func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
export func Pair(comptime T: type) -> type => (a: T, b: T)
export func swap(comptime T: type, p: Pair(T)) -> Pair(T) => Pair(T)(p.b, p.a)
export func apply(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(x)
```

```ents
import "./classes" (
  "larger" func max(comptime T: type, a: T, b: T) -> T
  "larger" func of_words(a: u32, b: u32) -> u32
  "swap" func turn(comptime T: type, comptime U: type, p: Unknown) -> Nope
  "apply" func run(comptime f: (u32) -> u32, x: u32) -> u32
  "larger" func most(comptime U: ord, x: U) -> bool
  "Pair" func Two(comptime T: int) -> type
)
func f(p: Two(u32)) -> u32 => max(p.a, p.b) + most(p.a, 2) + turn(p).b
```

```errors
import 'larger' of './classes' writes comptime T: type, but the module declares comptime T: ord
import 'larger' of './classes' writes no comptime parameters, but the module's 'larger' is generic
import 'apply' of './classes' writes no comptime T: type, which the module declares
```

The name of a generic is its own here too, and a generic type's is a type's.

```ents
import "./classes" ("larger" "Pair" "swap" "swap" "Pair" func Two(comptime T: type) -> type "Nope" func Nope(comptime T: type) -> type)
func larger(a: u32) -> u32 => a
func swap(comptime T: type, x: T) -> T => x
type Pair = u32
func f(a: u32, t: Two(u32)) -> u32 => larger(a, 2)
func g(t: Two(u32)) -> Two(u64) => t
func h(a: u32) -> Two(u32, u8) => a
```

```errors
'Pair' is already declared (first declared at 1:31)
'Nope' is not exported from './classes'
'swap' is already declared: a generic function's name is unique in its module
'larger' is already declared: a generic function's name is unique in its module
'swap' is already declared: a generic function's name is unique in its module
Two expects 1 type argument, got 2
cannot convert Two(u32) to Two(u64) implicitly: convert its fields
```

A generic is checked where it is declared, and what is wrong there is said there once. A call in another file is told that it is, and where. What only the arguments make wrong is said in the generic with the calls that led to it, and the file that asked is told at its call.

```ents
// checked.ents
export func byte(comptime T: int, x: T) -> u8 => abs(200:T + 100) as u8
export func sum(comptime T: int, x: T) -> u8 => byte(x) + inner(x)
func inner(comptime T: int, x: T) -> u8 {
  let a = abs(3:T - 5)
  return 1
}
export func plus(comptime T: type, a: T, b: T) -> bool => a + b
export func last(comptime f: (u32) -> (x: u32, y: u32), n: u32) -> u32 => f(n).y
export func bytes(x: u8) -> u8 => byte(x)
```

```errors
200 is not a value of every type T: int may be, such as i8
cannot cast T to u8 where T is i64: write abs(200:T + 100) to u8
'+' needs T to be int or float: declare comptime T: int or comptime T: float
```

```ents
import "./checked" ("byte" "sum" "plus" "last")
func twice(comptime T: int, x: T) -> u8 => byte(x) + byte(x)
func pair(n: u32) -> (u32, u32) => (n, n)
func one(n: u32) -> u32 => n
export func a(x: u16) -> u8 => byte(x)
export func b(x: u8) -> u8 => byte(x)
export func c(x: u32) -> u8 => sum(x)
export func d(x: u8) -> u8 => twice(x)
export func e(x: u32) -> bool => plus(x, 1)
export func f(x: u32) -> u32 => last(pair, x)
export func g(x: u32) -> u32 => last(one, x)
```

```errors
200 is not a value of every type T: int may be, such as i8
cannot cast T to u8 where T is i64: write abs(200:T + 100) to u8
'+' needs T to be int or float: declare comptime T: int or comptime T: float
no field 'y' on type (u32, u32), in last(f = pair (example.ents))
-2 does not fit u32: a constant does not wrap, in inner(T = u32)
byte is refused where it is declared (checked.ents:2:54): 200 is not a value of every type T: int may be, such as i8
byte is refused where it is declared (checked.ents:2:54): 200 is not a value of every type T: int may be, such as i8
byte is refused where it is declared (checked.ents:2:54): 200 is not a value of every type T: int may be, such as i8
byte is refused where it is declared (checked.ents:2:54): 200 is not a value of every type T: int may be, such as i8
plus is refused where it is declared (checked.ents:8:59): '+' needs T to be int or float: declare comptime T: int or comptime T: float
'one' is (u32) -> u32, but 'last' needs f: (u32) -> (x: u32, y: u32)
sum(T = u32) cannot be instantiated: -2 does not fit u32: a constant does not wrap, in inner(T = u32) (checked.ents:5:15)
last(f = pair (example.ents)) cannot be instantiated: no field 'y' on type (u32, u32) (checked.ents:9:75)
```

So it is with a generic type: an application that is refused is said in the body of the type, and the file that wrote it is told at the first of its own.

```ents
// rings.ents
export func Ring(comptime T: type) -> type => (items: [sizeof(T) - 2]u8, at: u32)
export func Two(comptime T: type) -> type => (a: Ring(T), b: Ring(T))
export func Lost(comptime T: type) -> type => (a: Nope, b: T)
export func Self(comptime T: type) -> type => (a: T, b: Self(T))
```

```ents
import "./rings" ("Ring" "Two" "Lost" "Self")
func a(r: *Ring(u32)) -> u32 => r.at
func b(r: *Ring(u8)) -> u32 => r.at
func c(r: *Ring(u8)) -> u32 => r.at
func d(r: *Two(bool)) -> u32 => 1
func e(r: *Lost(u8)) -> u32 => 1
func f(r: *Self(u8)) -> u32 => 1
```

```errors
-1 does not fit u32: a constant does not wrap, in Ring(u8)
-1 does not fit u32: a constant does not wrap, in Ring(bool)
unknown type 'Nope'
generic type 'Self' contains itself: a type can only refer to itself through a pointer or a slice
Ring(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56)
Two(bool) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56)
```

It is refused wherever it is used, by the file that declares it or by another: a type that has it in it, and a generic that uses it.

```ents
// sizes.ents
func Huge(comptime T: type) -> type => [1073741824]T
export func Row(comptime T: type) -> type => (at: *Huge(T), n: u32)
export func size(comptime T: type, x: T) -> u32 => sizeof(Huge(T))
export func twice(comptime T: type, x: T) -> u32 => size(x) * 2
export func fixed(comptime T: type, x: T) -> u32 => sizeof(Huge(u32))
func own(r: *Huge(u32)) -> u32 => 1
```

```errors
array [1073741824]u32 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses, in Huge(u32)
```

```ents known-bug=#991
import "./sizes" ("Row" "size" "twice" "fixed")
func a(r: *Row(u32)) -> u32 => 1
func b() -> u32 => size(1:u32)
func c() -> u32 => twice(1:u32) + size(1:u8)
func d() -> u32 => fixed(1:u32)
```

```errors
array [1073741824]u32 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses, in Huge(u32)
Row(u32) cannot be applied: array [1073741824]u32 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses (sizes.ents:2:40)
fixed is refused where it is declared (sizes.ents:2:40): array [1073741824]u32 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses, in Huge(u32)
size(T = u32) cannot be instantiated: array [1073741824]u32 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses, in Huge(u32) (sizes.ents:2:40)
twice(T = u32) cannot be instantiated: array [1073741824]u32 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses, in Huge(u32), in size(T = u32) (sizes.ents:2:40)
```

A file between the two is told of the other, and the next one of it.

```ents
// hands.ents
import "./checked" ("plus")
import "./rings" ("Ring")
export func hand(comptime T: type, x: T) -> bool => plus(x, x)
export func Rings(comptime T: type) -> type => (first: *Ring(T))
```

```errors
200 is not a value of every type T: int may be, such as i8
cannot cast T to u8 where T is i64: write abs(200:T + 100) to u8
'+' needs T to be int or float: declare comptime T: int or comptime T: float
plus is refused where it is declared (checked.ents:8:59): '+' needs T to be int or float: declare comptime T: int or comptime T: float
```

```ents
import "./hands" ("hand" "Rings")
import "./checked" ("plus" func add(comptime T: type, a: T, b: T) -> bool)
func a(x: u32) -> bool => hand(x) && add(x, 1)
func b(r: *Rings(u32)) -> u32 => r.first.at
func c(r: *Rings(u8)) -> u32 => 1
```

```errors
200 is not a value of every type T: int may be, such as i8
cannot cast T to u8 where T is i64: write abs(200:T + 100) to u8
'+' needs T to be int or float: declare comptime T: int or comptime T: float
-1 does not fit u32: a constant does not wrap, in Ring(u8)
plus is refused where it is declared (checked.ents:8:59): '+' needs T to be int or float: declare comptime T: int or comptime T: float
Ring(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56), in Rings(u8)
Rings(u8) cannot be applied: Ring(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56) (hands.ents:5:57)
hand is refused where it is declared (hands.ents:4:53): plus is refused where it is declared (checked.ents:8:59): '+' needs T to be int or float: declare comptime T: int or comptime T: float
plus is refused where it is declared (checked.ents:8:59): '+' needs T to be int or float: declare comptime T: int or comptime T: float
```

An import's name for a generic type is what a message here calls it.

```ents known-bug=#991
import "./classes" ("Pair" func Two(comptime T: type) -> type)
func f(t: Two) -> u32 => 1
```

```errors
'Two' is a generic type: write Two(T)
```

Each file that writes a refused application is told, also where another was told before, and each that calls a generic with a mistake in its signature.

```ents
// bytes.ents
import "./rings" ("Ring")
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)
export func at(r: *Ring(u8)) -> u32 => r.at
export func last(comptime T: type, x: T, v: *Vec(T, T)) -> T => x
```

```errors
-1 does not fit u32: a constant does not wrap, in Ring(u8)
Ring(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56)
Vec expects 1 type argument, got 2
```

```ents known-bug=#991
import "./rings" ("Ring")
import "./bytes" ("at" "last")
func f(r: *Ring(u8)) -> u32 => at(r)
func g(x: u32, p: *u32) -> u32 => last(x, p)
```

```errors
-1 does not fit u32: a constant does not wrap, in Ring(u8)
Ring(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56)
Vec expects 1 type argument, got 2
Ring(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56)
last is refused where it is declared (bytes.ents:5:46): Vec expects 1 type argument, got 2
```

A length names a constant of the file that writes it, and no global of it, whoever applies the type.

```ents
// rows.ents
global rows = [1:u32, 2]
export func Row(comptime T: type) -> type => [rows.len]T
```

```ents
import "./rows" ("Row")
type R = Row(u8)
func f(p: *Row(u16)) -> u32 => 1
func g() -> u32 => sizeof(Row(u32))
```

```errors
array length must be a compile-time constant, in Row(u8)
array length must be a compile-time constant, in Row(u16)
array length must be a compile-time constant, in Row(u32)
Row(u8) cannot be applied: array length must be a compile-time constant (rows.ents:3:47)
Row(u16) cannot be applied: array length must be a compile-time constant (rows.ents:3:47)
Row(u32) cannot be applied: array length must be a compile-time constant (rows.ents:3:47)
```

What can be told only once every type is known, such as the type of a function that a type is made with, is told to whoever applied the type before.

```ents
// boxes.ents
func hash(x: u32) -> u32 => x
func Box(comptime K: type, comptime h: (K) -> u32) -> type => (key: K)
export func Keyed(comptime K: type) -> type => (box: Box(K, hash), n: u32)
export func End(comptime T: type) -> type => (at: *[!]T)
```

```ents
import "./boxes" ("Keyed" "End")
type Good = Keyed(u32)
type Bad = Keyed(u64)
func f(p: *Bad) -> u32 => p.n
func g(p: *End(Later)) -> u32 => 1
type Later = (x: u32)
```

```errors
'hash' is (u32) -> u32, but 'Box' needs h: (u64) -> u32, in Keyed(u64)
*[!]Later: the elements of a terminated array are integers or pointers, which end it where they are zero, in End(Later)
Keyed(u64) cannot be applied: 'hash' is (u32) -> u32, but 'Box' needs h: (u64) -> u32 (boxes.ents:4:61)
End(Later) cannot be applied: *[!]Later: the elements of a terminated array are integers or pointers, which end it where they are zero (boxes.ents:5:51)
```

It is told once of each application, whichever of its types came to it first.

```ents
import "./rings" ("Ring")
func Rope(comptime T: type) -> type => (ring: Ring(T), n: u32)
func f(r: *Rope(u8)) -> u32 => r.n
func g(r: *Ring(u8)) -> u32 => 1
```

```errors
-1 does not fit u32: a constant does not wrap, in Ring(u8)
Ring(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (rings.ents:2:56), in Rope(u8)
```

So is whoever applied one of two types that name each other, where the other is refused.

```ents
// knots.ents
export func Ring(comptime K: type) -> type => (items: [sizeof(K) - 2]u8, next: ?*Link(K))
export func Link(comptime K: type) -> type => (ring: *Ring(K))
export func first(r: *Ring(u8)) -> u32 => 1
```

```errors
-1 does not fit u32: a constant does not wrap, in Ring(u8)
```

```ents known-bug=#991
import "./knots" ("Link" "first")
func f(l: *Link(u8)) -> u32 => 1
```

```errors
-1 does not fit u32: a constant does not wrap, in Ring(u8)
Link(u8) cannot be applied: -1 does not fit u32: a constant does not wrap (knots.ents:2:56)
```

A place that a message names is one of its file, which another file is told.

```ents
// names.ents
global n: u32 = 3
export func kept(comptime T: type, x: T) -> T {
  let n = x
  return n
}
```

```errors
'n' is already declared in this scope (first declared at 2:8)
```

```ents
import "./names" ("kept")
func f(x: u8) -> u8 => kept(x)
```

```errors
'n' is already declared in this scope (first declared at 2:8)
kept is refused where it is declared (names.ents:4:7): 'n' is already declared in this scope (first declared at names.ents:2:8)
```

What is wrong with the parameters of a generic is told like what is wrong in its body, and so is a literal that would be a writable cell.

```ents
// params.ents
def n = 3
export func one(comptime T: type, n: T) -> T => n
export func two(comptime T: type, x: T) -> *mut [2]T => mut [x, x]
export func three(comptime t: type, x: u8) -> u8 => x
```

```errors
'n' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
a type parameter's name starts with an upper-case letter: write 'comptime T: type'
`mut [x, x]` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
```

```ents known-bug=#991
import "./params" ("one" "two" "three")
func f(x: u8) -> u8 => one(x)
func g(x: u8) -> *mut [2]u8 => two(x)
func h(x: u8) -> u8 => three(x)
```

```errors
'n' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
a type parameter's name starts with an upper-case letter: write 'comptime T: type'
`mut [x, x]` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
one is refused where it is declared (params.ents:3:35): 'n' is already declared: a parameter cannot reuse the name of a def (first declared at params.ents:2:5)
two is refused where it is declared (params.ents:4:61): `mut [x, x]` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
three is refused where it is declared (params.ents:5:19): a type parameter's name starts with an upper-case letter: write 'comptime T: type'
```

What is wrong with a generic is told at every call of it, also where the types of the call are not found, or its arguments are wrong beside that. An inline generic that calls itself is refused like any other, and so is one on the way back to it.

```ents
// calls.ents
export func lost(comptime T: type, x: Missing(T)) -> u32 => 0
export func plus(comptime T: type, x: T) -> u32 => y
export inline func round(comptime T: type, x: T) -> T => round(T, x)
export inline func there(comptime T: type, x: T) -> T => back(x)
inline func back(comptime T: type, x: T) -> T => there(x)
```

```errors
unknown generic type 'Missing'
unknown identifier 'y' — did you mean 'x'?
inline 'round' calls itself: its body would be put in at its own calls without end; declare it without inline
inline 'there' calls itself through 'back': its body would be put in at its own calls without end; declare it without inline
```

```ents known-bug=#991
import "./calls" ("lost" "plus" "round" "there")
func a() -> u32 => lost(1:u32)
func b(x: u32) -> u32 => x.plus() + plus(u8, 300) + plus(1, 2, 3)
func c(x: u32) -> u32 => round(x) + there(x)
```

```errors
unknown generic type 'Missing'
unknown identifier 'y' — did you mean 'x'?
inline 'round' calls itself: its body would be put in at its own calls without end; declare it without inline
inline 'there' calls itself through 'back': its body would be put in at its own calls without end; declare it without inline
lost is refused where it is declared (calls.ents:2:39): unknown generic type 'Missing'
plus is refused where it is declared (calls.ents:3:52): unknown identifier 'y' — did you mean 'x'?
plus is refused where it is declared (calls.ents:3:52): unknown identifier 'y' — did you mean 'x'?
argument 2: cannot assign int(300) to u8
plus is refused where it is declared (calls.ents:3:52): unknown identifier 'y' — did you mean 'x'?
'plus' expects 1 argument, or 2 with its type argument written; got 3
round is refused where it is declared (calls.ents:4:58): inline 'round' calls itself: its body would be put in at its own calls without end; declare it without inline
there is refused where it is declared (calls.ents:5:58): inline 'there' calls itself through 'back': its body would be put in at its own calls without end; declare it without inline
```

A type that is imported under two names is one type, and a message has the name that is written there.

```ents
// cells.ents
export func Cell(comptime T: type) -> type => (v: T)
```

```ents
import "./cells" ("Cell" "Cell" func Case(comptime T: type) -> type)
func f(p: *Cell(u32), q: *Case(u32)) -> *Cell(u32) => if p.v == 0 { p } else { q }
func g(p: *Cell(u32)) -> u8 => p
func h(q: *Case(u32)) -> u8 => q
```

```errors
cannot assign *Cell(u32) to u8
cannot assign *Case(u32) to u8
```

A function that a type is made with has its own name in a message, also where another file reads the type.

```ents
// tallies.ents
func Tally(comptime K: type, comptime hash: (K) -> u32) -> type => (mask: u32)
func first(k: u32) -> u32 => k
export type Counted = Tally(u32, first)
export func wide(comptime hash: (u64) -> u32, t: Tally(u32, hash)) -> u32 => t.mask
```

```errors
'hash' is (u64) -> u32, but 'Tally' needs hash: (u32) -> u32
```

```ents known-bug=#991
import "./tallies" ("Counted" "wide")
func f(t: Counted) -> u32 => t.wide()
```

```errors
'hash' is (u64) -> u32, but 'Tally' needs hash: (u32) -> u32
wide is refused where it is declared (tallies.ents:5:61): 'hash' is (u64) -> u32, but 'Tally' needs hash: (u32) -> u32
'first' is (u32) -> u32, but 'wide' needs hash: (u64) -> u32
```

The types that an import writes may name each other in any order, as types do, also in what a generic type is given.

```ents
// nodes.ents
export func Id(comptime T: type) -> type => brand u32
export type Node = (next: ?*Node, v: u32)
export type NodeId = Id(Node)
```

```ents known-bug=#1028
import "./nodes" ("NodeId" type At = Id(Node)  "Id"  "Node" type Node = (next: ?*Node, v: u32))
func same(a: At, b: Id(Node)) -> bool => a == b
test "one brand" { assert same(3 as At, 3 as Id(Node)) }
```

### Numbers

A number parameter is the other file's as a type parameter is: what its type names is found there, whatever has that name here, and the number that is given is computed here. It is written, or the length of an argument decides it.

```ents
// nums.ents
type Small = u8
def size = 4
data table = [10:u32, 20, 30]
func twice(x: u32) -> u32 => x * 2
export func sum(comptime n: u32, xs: *[n]u32) -> u32 {
  let total: u32 = n * 100
  for x in xs { total += x }
  return total
}
export func at(comptime n: u32, comptime i: u32#n, xs: *[n]u32) -> u32 => xs[i]
export func fill(comptime n: u32, p: *mut [n]u8, v: u8) -> u32 {
  for i in n { p[i] = v }
  return p[n - 1] as u32
}
export func repeated(comptime n: u32, v: u32) -> u32 {
  let xs = [v; n]
  return xs[n - 1] + n
}
export func small(comptime k: Small, x: u8) -> u8 => x + k
export func sized(comptime i: u32#size) -> u32 => table[0] + i
export func picked(comptime i: u32#(table.len)) -> u32 => twice(table[i])
export func bytes(comptime T: type, comptime n: u32) -> u32 => sizeof([n]T) + sizeof(T) * n
```

```ents
import "./nums" (
  "sum" "at" "fill" "small" "sized" "picked" "bytes"
  "repeated" func again(comptime times: u32, v: u32) -> u32
)
type Small = u32
type Two = (a: u32, b: u8)
def size = 2
data table = mut [1:u8, 2, 3]
func twice(x: u32) -> u32 => x * 3
// A number of this file's own goes on to the other
func all(comptime n: u32, xs: *[n]u32) -> u32 => xs.sum() + sum(n, xs) + at(n, n - 1, xs) + again(n * size, 1)
test "numbers of another file" {
  data xs = [5:u32, 6, 7]
  assert sum(xs) == 318 && sum(3, xs) == 318 && xs.sum() == 318 && sum(&[1, 2]) == 203
  assert at(3, size, xs) == 7 && at(size + 1, 0, xs) == 5
  assert fill(table, 9) == 9 && table[0] == 9 && fill(3, table, 4) == 4
  assert again(4, 1) == 5 && again(size, 3) == 5
  assert small(200, 5) == 205 && sized(size + 1) == 13 && picked(size) == 60
  assert bytes(Two, 3) == 30 && bytes(u8, 5) == 10
  assert all(xs) == 318 + 318 + 7 + 7
  let s: Small = 300
  assert twice(s) == 900
}
```

A generic type that is given a number is one type, whichever file applies it, and through whichever it comes.

```ents
// rows.ents
export func Row(comptime T: type, comptime n: u32) -> type => (v: [n]T, at: u32#n)
export func next(comptime T: type, comptime n: u32, r: *Row(T, n)) -> T => r.v[r.at]
export func Slot(comptime n: u32, comptime i: u32#n) -> type => (v: [n]u8, w: [i + 1]u8)
export func Key(comptime n: u32) -> type => brand u32#n
```

```ents
// grids.ents
import "./rows" ("Row" "next" "Key" "Slot")
def i = 4
export type Four = Row(u8, i)
export type K = Key(8)
export func Pair(comptime n: u32) -> type => (a: Row(u32, n), b: Row(u32, n + 1))
export func both(comptime n: u32, p: *Pair(n)) -> u32 => next(&p.a) + p.b.v[p.b.at]
export func four(p: *Four) -> u8 => next(p)
export func last(comptime n: u32, s: *Slot(n, n - 1)) -> u32 => s.v[n - 1] as u32 + sizeof(Slot(n, n - 1))
```

```ents
import "./rows" ("Row" "next" "Slot" "Key")
import "./grids" ("Pair" "both" "four" "last" "K")
def n = 2
func of(k: K, same: Key(8), t: *[K]u32) -> u32 => t[k] + t[same]
test "one type" {
  data p = mut Pair(n)((v: [1, 2], at: 1), (v: [3, 4, 5], at: 2))
  data r = mut Row(u8, 4)([1, 2, 3, 4], 3)
  data s = mut Slot(3, 2)([1, 2, 3], [4, 5, 6])
  data t: *[K]u32 = [1, 2, 3, 4, 5, 6, 7, 8]
  assert both(p) == 7 && next(&p.a) == 2 && next(u32, 3, &p.b) == 5
  assert four(r) == 4 && r.next() == 4 && last(3, s) == 9
  assert of(2 as K, 3 as K, t) == 7
}
```

What a number makes wrong is an error of the other file, in the body or in the type of another parameter, and this one is told at its call, once. What is wrong with the number itself is said here.

```ents
// firsts.ents
export func first(comptime n: u32, xs: *[n]u32) -> u32 => xs[0]
export func pick(comptime n: u32, comptime i: u32#n, xs: *[n]u32) -> u32 => xs[i]
export func Row(comptime n: u32) -> type => (v: [n]u8, at: u32#n)
export func Slot(comptime n: u32, comptime i: u32#n) -> type => (v: [n]u8, w: [i + 1]u8)
export func small(comptime k: u8) -> u32 => k as u32
```

```ents
import "./firsts" ("first" "pick" "Row" "Slot" "small")
func a(xs: *[0]u32) -> u32 => first(xs) + first(0, xs)
func b(xs: *[0]u32) -> u32 => pick(0, 0, xs)
func c(r: *Row(0), q: *Row(0)) -> u32 => 1
func d(s: *Slot(0, 0)) -> u32 => 1
func e(xs: *[3]u32, s: *Slot(3, 3)) -> u32 => pick(3, 3, xs)
func f(x: u8) -> u32 => small(300) + small(x)
func g(xs: []u32) -> u32 => first(xs)
func through(comptime n: u32, xs: *[n]u32) -> u32 => first(xs)
func h(xs: *[0]u32) -> u32 => through(xs)
```

```errors
range bound must be at least 1: u32#0 has no values, in Row(0)
range bound must be at least 1: u32#0 has no values, in Slot(n = 0)
range bound must be at least 1: u32#0 has no values, in pick(n = 0)
index 0 out of bounds for *[0]u32, in first(n = 0)
Row(0) cannot be applied: range bound must be at least 1: u32#0 has no values (firsts.ents:4:64)
Slot(n = 0) cannot be applied: range bound must be at least 1: u32#0 has no values (firsts.ents:5:51)
argument 2 of 'Slot': cannot assign int(3) to u32#3
pick(n = 0) cannot be instantiated: range bound must be at least 1: u32#0 has no values (firsts.ents:3:51)
argument 2: cannot assign int(3) to u32#3
argument 1: cannot assign int(300) to u8
argument 1 of 'small' must be a compile-time constant: k is a comptime value parameter
cannot infer n for 'first': a []u32 has no length in its type; write the value argument, as in first(8, ...)
first(n = 0) cannot be instantiated: index 0 out of bounds for *[0]u32 (firsts.ents:2:62)
through(n = 0) cannot be instantiated: index 0 out of bounds for *[0]u32, in first(n = 0) (firsts.ents:2:62)
```

What an import writes of a number parameter is not compared with the export, as nothing of a generic is but the classes of its type parameters: the calls go by what the other file declares, also where a type parameter is written in the number's place.

```ents
import "./nums" (
  "sum" func sum(comptime m: u8, xs: *[m]u32) -> u32
  "at" func at(comptime n: u32, comptime i: u32, xs: *[n]u32) -> u32
  "small" func small(comptime k: u32, x: u8) -> u8
)
import "./rows" (
  "Row" func R(comptime E: type, comptime m: i8) -> type
  "next" func next(comptime E: type, comptime m: u8, r: *R(E, m)) -> E
)
test "the other file's types" {
  data xs = mut [1:u32; 300]
  data r = mut R(u8, 200)([4:u8; 200], 199)
  assert sum(xs) == 30300 && sum(300, xs) == 30300 && at(300, 299, xs) == 1
  assert r.next() == 4 && next(u8, 200, r) == 4
}
```

```ents
import "./nums" (
  "sum" func sum(comptime M: type, xs: *M) -> u32
  "small" func small(comptime k: u32, x: u8) -> u8
  "at" func at(comptime n: u32, comptime i: u32#(n + 1), xs: *[n]u32) -> u32
  "bytes" func bytes(comptime n: u32) -> u32
  "fill" func fill(p: *mut [3]u8, v: u8) -> u32
)
func a(xs: *[3]u32) -> u32 => sum(u32, xs)
func b() -> u8 => small(300, 1)
func c(xs: *[3]u32) -> u32 => at(3, 3, xs)
```

```errors
import 'bytes' of './nums' writes no comptime T: type, which the module declares
import 'fill' of './nums' writes no comptime parameters, but the module's 'fill' is generic
argument 1 of 'sum' must be a compile-time constant: n is a comptime value parameter
argument 1: cannot assign int(300) to Small
argument 2: cannot assign int(3) to u32#3
```

## What an import gets wrong

What a function of another file has in its body is known in none that imports it.

```ents
// bodies.ents
export func scaled(size: u32, by: u32) -> u32 { let total = size * by  return total }
export func kept(size: u32) -> u32 => keep(size)
func keep(comptime T: type, inner: T) -> T { let more = inner  return more }
```

```ents
import "./bodies" ("scaled" "kept")
type Row = [size]u8
def all = total
data cells = [by, 1]
global first = inner
global last = more
export func go() -> u32 => scaled(1, 2) + kept(3)
```

```errors
unknown identifier 'size'
unknown identifier 'total'
unknown identifier 'by'
unknown identifier 'inner'
unknown identifier 'more'
```

```ents
// util.ents
export func add(a: u32, b: u32) -> u32 => a + b
export global counter: u32 = 0
export def limit = 9
func own() -> u32 => 1
```

```ents
import "./util" ("own" "sub")
func f() -> u32 => own() + sub(1)
```

```errors
'own' is not exported from './util'
'sub' is not exported from './util'
```

```ents
import "./util" (
  "add" func plus(a: u32) -> u32
  "counter" global seen: u64
)
func f() -> u32 => plus(1)
```

```errors
import 'add' of './util' writes func(a: u32) -> u32, but the module exports func(a: u32, b: u32) -> u32
import 'counter' of './util' writes u64, but the module exports u32
```

The names of several results are a part of what the function gives, and so is their order. The names of parameters are not, nor is that of a result that is one:

```ents
// results.ents
export func two() -> (x: u32, y: u32) => (1, 2)
export func one() -> (x: u32) { x = 1 }
export func sum(a: u32, b: u32) -> u32 => a + b
```

```ents known-bug=#1015
import "./results" ("two" func two() -> (y: u32, x: u32))
```

```errors
import 'two' of './results' writes func() -> (y: u32, x: u32), but the module exports func() -> (x: u32, y: u32)
```

```ents known-bug=#1015
import "./results" ("two" func two() -> (u32, u32))
```

```errors
import 'two' of './results' writes func() -> (u32, u32), but the module exports func() -> (x: u32, y: u32)
```

```ents
import "./results" ("two" func two() -> (x: u32, y: u32)  "one" func one() -> u32  "sum" func plus(l: u32, r: u32) -> (all: u32))
test "as they are" { assert two().y == 2 && one() == 1 && plus(1, 2) == 3 }
```

What is imported again under its name is that one again, and its name means what the first import writes of it:

```ents
import "./util" ("add")
import "./util" ("add" func add(a: u32, b: u32) -> u32)
test "one function" { assert add(1, 2) == 3 }
```

```ents
import "./util" ("add" "add" func add(a: u32) -> u32)
func f() -> u32 => add(1, 2)
func g() -> u32 => add(1)
```

```errors
import 'add' of './util' writes func(a: u32) -> u32, but the module exports func(a: u32, b: u32) -> u32
'add' expected 2 arguments, got 1
```

Each parameter that an import writes has a name of its own, as where it is declared:

```ents known-bug=#979
import "./util" "add" func add(a: u32, a: u32) -> u32
```

```errors
parameter 'a' is declared twice
```

```ents
import "./util" (
  "counter" func tick() -> u32
  "add" global sum: u32
  "counter" def most
  "limit" type Limit = u32
  "limit" type Id = brand u32
  "add" func Add(comptime T: type) -> type
  "limit" func of(comptime T: type, x: T) -> u32
)
```

```errors
'add' in './util' is not a generic type
'limit' in './util' is not a type
'limit' in './util' is not a brand
'counter' in './util' is not a function
'add' in './util' is not a global
'counter' in './util' is not a def
'limit' in './util' is not a function
```

Nor is what is generic anything else, or what is not a generic:

```ents
// generic.ents
export func Cell(comptime T: type) -> type => (x: T)
export func same(comptime T: type, x: T) -> T => x
export func plain(x: u32) -> u32 => x
```

```ents
import "./generic" (
  "Cell" type Cell = (x: u32)
  "Cell" def cell
  "same" global same: u32
  "same" func Same(comptime T: type) -> type
  "Cell" func make(x: u32) -> u32
)
```

```errors
'same' in './generic' is not a generic type
'Cell' in './generic' is not a type
'Cell' in './generic' is not a def
'same' in './generic' is not a global
'Cell' in './generic' is not a function
```

What is not there is not imported, and its uses are of a name that nothing declares:

```ents
import "./util" ("gone" func gone() -> u32  "lost" global lost: u32  "late" def late)
export func e() -> u32 => gone() + gone() + lost
```

```errors
'gone' is not exported from './util'
'lost' is not exported from './util'
'late' is not exported from './util'
unknown identifier 'gone'
unknown identifier 'gone'
unknown identifier 'lost'
```

A name alone is of the case that its kind asks for:

```ents
// cased.ents
export "Up" func up() -> u32 => 1
```

```ents
import "./cased" ("Up")
export func e() -> u32 => 1
```

```errors
'Up' in './cased' is a function, whose name starts with a lower case letter: give it one here, with its declaration after "Up"
```

A constant sees no name that is imported below it:

```ents
data cells = [0:u8; limit]
global g: u32 = limit
import "./util" ("limit")
export func e() -> u32 => cells.len + g
```

```errors
unknown identifier 'limit'
unknown identifier 'limit'
```

A file gives each name once, whatever it is that has it:

```ents
// twice.ents
export def f = 1
export "f" func g() { }
export "side" global s: u32 = 1
export "side" def t = 2
export "Left" func h() { }
export enum Way { Left, Right }
export "Way" def u = 3
export global size: (w: u32, h: u32) = (1, 2)
export "size_w" def v = 4
export type Id = u32
export "Id" def w = 5
```

```errors
export name 'f' is used twice: give one an explicit name, as in export "f_2" func g(...)
export name 'side' is used twice: give one an explicit name, as in export "side_2" def t = ...
export name 'Left' is used twice: give one an explicit name, as in export "Left_2" func h(...)
export name 'Way' is used twice: give one an explicit name, as in export "Way_2" def u = ...
export name 'size_w' is used twice: give one an explicit name, as in export "size_w_2" def v = ...
export name 'Id' is used twice: give one an explicit name, as in export "Id_2" def w = ...
```

The first has it, also for those that import the file:

```ents
// two_kinds.ents
export "x" func a() -> u32 => 1
export "x" global b: u32 = 2
```

```errors
export name 'x' is used twice: give one an explicit name, as in export "x_2" global b
```

```ents
import "./two_kinds" ("x")
export func e() -> u32 => x()
```

```errors
export name 'x' is used twice: give one an explicit name, as in export "x_2" global b
```

What a file is refused is not exported by what has its name there. Of a type the importer is told that it is not there, and of anything else nothing more:

```ents
// taken.ents
type Row = u32
export enum Row { Id, Last }
func count() -> u32 => 1
export func count() -> u32 => 2
def most = 1
export global most: u32 = 2
```

```errors
'Row' is already declared (first declared at 2:6)
'count' is already declared (first declared at 4:6)
'most' is already declared
```

```ents
import "./taken" ("Row" "Id" "count" "most")
func f(r: Row) -> u32 => if let Id = r { count() } else { most }
```

```errors
'Row' is already declared (first declared at 2:6)
'count' is already declared (first declared at 4:6)
'most' is already declared
'Row' is not exported from './taken'
'Id' is not exported from './taken'
```

Of what is refused in its own file, and of what an import could not have, nothing more is said where it is named:

```ents
// refused.ents
export func x(p: Nope) -> u32 => 1
export def d = 2
```

```errors
unknown type 'Nope'
```

```ents known-bug=#991
import "./refused" ("x" func x(p: u32) -> u32)
export func e() -> u32 => x(1)
```

```errors
unknown type 'Nope'
```

```ents known-bug=#991
import "./util" ("Id" type Id = brand u32)
func f(x: Id) -> u32 => x
func g(x: Id) -> u32 => x + 1
```

```errors
'Id' is not exported from './util'
```

A function takes no primitive type's name from an import, as it takes none where it is declared:

```ents
import "./util" ("add" func u32(a: u32, b: u32) -> u32)
```

```errors
'u32' is a primitive type's name: a function cannot take it
```

A def is a number that has to do where it is named. One that does not is wrong there, and nothing is wrong with the file that declares it:

```ents
// parts.ents
export def part = -2 / 8
export def small = part * 2
```

```ents
import "./parts" ("part" "small")
func f(n: u64) -> u64 => n + part
func g() -> u64 { return 1 + small }
```

```errors
cannot assign int(-2) to u64
cannot assign int(-2) to u64
```

It is written out as one of the file is, to the same wasm:

```ents
// sizes.ents
export def wide = sizeof(i64) * 1
```

```ents known-bug=#990
import "./sizes" ("wide")
export func fits(n: u32) -> bool => n == wide
```

```ents same-wasm
def wide = sizeof(i64) * 1
export func fits(n: u32) -> bool => n == wide
```

A name that is imported is the module's, and nothing else has it:

```ents
import "./util" ("add" "limit")
func add(a: u32) -> u32 => a
def limit = 3
```

```errors
'add' is already declared (first declared at 1:19)
'limit' is already declared
```

```ents
// other_add.ents
export func add() -> u32 => 1
export type Sum = u32
```

```ents
// third.ents
export type Sum = u16
```

```ents
type Sum = u8
def limit = 1
import "./other_add" ("Sum")
import "./third" ("Sum")
import "./util" ("limit" def limit  "counter" global limit: u32)
```

```errors
'Sum' is already declared (first declared at 1:6)
'Sum' is already declared (first declared at 1:6)
'limit' is already declared
'limit' is already declared
```

What is wrong with a file is wrong with the program, and the files that import it are checked all the same:

```ents
// wrong.ents
export func f() -> u32 => 1.5
export global g: u8 = 300
```

```errors
cannot assign int(300) to u8
cannot assign float(1.5) to u32
```

```ents
import "./wrong" ("f" "g")
func h() -> bool => f()
func k() -> bool => g
```

```errors
cannot assign int(300) to u8
cannot assign float(1.5) to u32
cannot assign u32 to bool
cannot assign u8 to bool
```

What is said at the end of a module's check, of its data and of its functions, is said with the rest of that file:

```ents
// crowded.ents
inline func again() -> u32 => again()
data m @ 0x100 = [1:u8]
func bad() -> u32 => nope
export func g() -> u32 => 1
```

```errors
unknown identifier 'nope'
inline 'again' calls itself: its body would be put in at its own calls without end; declare it without inline
```

```ents
import "./crowded" ("g")
func f() -> u32 => g() + nope
data n @ 0x100 = [1:u8]
```

```errors
unknown identifier 'nope'
inline 'again' calls itself: its body would be put in at its own calls without end; declare it without inline
unknown identifier 'nope'
cannot place n at 256: it overlaps m, at 256 to 257, in crowded.ents
```

## Tests

A test imports a file for itself, and what the program has without its tests has nothing of it.

```ents
// only.ents
export func one() -> u32 => 1
data own = [1:u8, 2, 3]
export func two() -> u32 => own[1] as u32
export def three = 3
export global g: u32 = 7
```

```ents
test "its own import" {
  import "./only" ("one" "three" "g" "two" func dos() -> u32)
  assert one() == 1 && three == 3 && dos() == 2
  g = 4
  assert g == 4
}
test "and another's, of the same module" {
  import "./only" ("one" "g")
  assert one() == 1 && g == 4
}
data after = "after"
export func f() -> []u8 => after
```

The files that the program has are found as if it had no tests, and those that only tests import after them. So what is wrong with the program's is said first, wherever the test stands:

```ents
// wrong_there.ents
export func one() -> u32 => nowhere
```

```errors
unknown identifier 'nowhere'
```

```ents
// wrong_here.ents
export func two() -> u32 => nothing
```

```errors
unknown identifier 'nothing'
```

```ents known-bug=#1025
test "above the program's import" {
  import "./wrong_there" ("one")
  assert one() == 1
}
import "./wrong_here" ("two")
export func f() -> u32 => two()
```

```errors
unknown identifier 'nothing'
unknown identifier 'nowhere'
```

A global of a file is one wherever it is imported: a part of what it points to is written, the variants of its enum are all there are, and it has no address. So is a function, which is no value.

```ents
// held.ents
export enum Flag { On, Off }
export global flag: Flag = Off
export global cell: *mut (a: u32, b: u8) = 64 as *mut (a: u32, b: u8)
export func twice(n: u32) -> u32 => n * 2
```

```ents
export memory 1
import "./held" ("On" "Off")
test "a global that a test imports" {
  import "./held" ("flag" "cell")
  cell.a = 5
  cell.b += 3
  assert cell.a == 5 && cell.b == 3
  let v: u32 = if let On = flag { 1 } elif let Off = flag { 2 }
  assert v == 2
}
```

```ents
import "./held" ("On")
test "a global that a test imports" {
  import "./held" ("flag" "cell" "twice")
  let v: u32 = if let On = flag { 1 }
  let p = &flag
  cell.c = 1
  let n = twice + 1
}
```

```errors
this if has a value only where one of its branches runs, and it takes no 'Off': add an elif let for it, or an else
'flag' has no address: a variable is held in registers
no field 'c' on type *mut (a: u32, b: u8)
'+' cannot be applied to func(n: u32) -> u32 and int(1): 'twice' is a function, which has no run-time value yet
```

A test may import a function again that its module imports by that name. Each call is held to the signature that its own import writes:

```ents known-bug=#1011
import "./held" "twice" func twice(n: u32) -> u32
func f() -> u32 => twice(1)
test "with another signature" {
  import "./held" "twice" func twice(n: u32, m: u32) -> u32
  assert twice(1, 2) == f()
}
test "without an import of its own" { assert twice(1, 2) == 2 }
```

```errors
import 'twice' of './held' writes func(n: u32, m: u32) -> u32, but the module exports func(n: u32) -> u32
'twice' expected 1 argument, got 2
```

```ents known-bug=#1011
import "./held" "twice" func twice(n: u32, m: u32) -> u32
test "as the file exports it" {
  import "./held" ("twice")
  assert twice(1) == 2
}
```

```errors
import 'twice' of './held' writes func(n: u32, m: u32) -> u32, but the module exports func(n: u32) -> u32
```

What the tests lay out moves nothing of the program, and what they place with `@` is not put on it:

```ents
// scratch.ents
data scratch @ 8 = mut [0:u8; 4]
export func touch() -> u8 { scratch[0] = 1  return scratch[0] }
```

```ents known-bug=#1011
data buf = mut [0:u8; 4]
export func at() -> u32 => buf as u32
test "in another file" {
  import "./scratch" ("touch")
  assert at() == 8 && touch() == 1
}
```

```errors
cannot place scratch at 8: it overlaps buf, at 8 to 12, in example.ents, and the program's data keeps its addresses
```

```ents known-bug=#1011
export func at() -> u32 => "a name that is long" as u32
test "in the test" {
  data here @ 26 = [1:u8, 2]
  assert at() == 8 && here[0] == 1
}
```

```errors
cannot place here at 26: it overlaps a literal, at 8 to 27, and the program's data keeps its addresses
```

```ents
data buf = mut [0:u8; 4]
data last @ 20 = mut [0:u8; 4]
export func at() -> u32 => buf as u32
test "beside what the program has" {
  data here @ 12 = mut [0:u8; 4]
  data more = mut [0:u32; 2]
  here[0] = 1
  last[0] = 1
  more[0] = 1
  assert at() == 8 && (more as u32) == 24
}
```

What a file has that only a test imports lies after all that the program has, and so does what only such a file takes in of one that the program has:

```ents
// phrases.ents
export func one() -> u32 => 1
export inline func phrase() -> []u8 => "only a test"
```

```ents
// late.ents
import "./phrases" ("phrase")
data d: *[!]u8 = "first"
export global g: *[!]u8 = "global"
func pick(comptime T: type, x: T, c: bool) -> []u8 => if c { "yes" } else { "no" }
export func at() -> u32 => d as u32
export func of_code() -> u32 => pick(1:u8, true).ptr as u32
export func taken() -> u32 => phrase().ptr as u32
```

```ents
import "./phrases" ("one")
data z: *[!]u8 = "ends"
data mine = [5:u8, 6]
export func literal() -> u32 => "lit" as u32
export func places() -> (a: u32, b: u32) => (z as u32, mine as u32)
test "after" {
  import "./late" ("at" "of_code" "taken" "g")
  let p = places()
  assert one() == 1 && p.a == 8 && p.b == 13 && literal() == 15
  assert at() == 18 && (g as u32) > 18 && of_code() > 18 && taken() > 18
}
```

The name that a test gives an import is new there: nothing in scope has it, neither of the module nor a variable of the test.

```ents
import "./only" ("g")
func one() -> u32 => 7
test "a function of the module" {
  import "./only" ("one")
  assert one() == 7
}
test "a variable" {
  let two = 1
  import "./only" ("two")
  assert two == 1
}
test "after the import" {
  import "./only" ("one" func once() -> u32)
  func once() -> u32 => 2
  func g() -> u32 => 3
  assert once() == 1
}
```

```errors
'one' is already declared: an import in a test cannot reuse the name of a function of the module (first declared at 2:6)
'two' is already declared: an import in a test cannot reuse the name of a variable in scope (first declared at 8:7)
'once' is already declared: a function declared in a test cannot reuse the name of an import (first declared at 13:31)
'g' is already declared: a function declared in a test cannot reuse the name of an import (first declared at 1:19)
```

```ents known-bug=#1010
test "a primitive type's name" {
  import "./only" ("one" func u32() -> u32)
  assert u32() == 1
}
```

```errors
'u32' is a primitive type's name: a function cannot take it
```

A test imports no type and no variant:

```ents
// kinds.ents
export type Id = brand u32
export enum Kind { A, B }
export func at(k: Kind) -> u32 => if k == A { 1 } else { 2 }
```

```ents
test "types" {
  import "./kinds" ("Id" "A" "at")
  assert at(A) == 1
}
```

```errors
a test imports no type: import Id at the top of the module
a test imports no variant: import A at the top of the module
unknown identifier 'A'
```

What is in a test sees all of the module, and so an import that is written below it:

```ents
// seven.ents
export def seven = 7
```

```ents
test "a def of the test's own" {
  def twice = seven * 2
  data row = [1:u8; seven]
  test "and one in it" {
    def more = twice + seven
    assert more == 21 && row.len == 7
  }
}
import "./seven" ("seven")
```

A test that a module has is none of a program that imports the module: what it says is wrong is said of the module's own file.

```ents
// checked.ents
export func half(n: u32) -> u32 => n / 2
test "half" { assert half(4) == two }
```

```errors
unknown identifier 'two'
```

```ents known-bug=#984
import "./checked" ("half")
test "the program's own" { assert half(6) == 3 }
```

Nor is a file read that only such a test imports:

```ents
// reads.ents
export func half(n: u32) -> u32 => n / 2
test "half" {
  import "./not_there" ("two")
  assert half(4) == two()
}
```

```ents known-bug=#984
import "./reads" ("half")
test "the program's own" { assert half(6) == 3 }
```

A generic and a generic type that only tests use are imported by them too, and are names of that test alone.

```ents
// pairs.ents
export func Pair(comptime T: type) -> type => (a: T, b: T)
export func swap(comptime T: type, p: Pair(T)) -> Pair(T) => Pair(T)(p.b, p.a)
export func each(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(x)
export func Box(comptime T: type, comptime f: (T) -> T) -> type => (v: T)
export func open(comptime T: type, comptime f: (T) -> T, b: Box(T, f)) -> T => f(b.v)
export func two(x: u32) -> u32 => x * 2
export func Node(comptime T: type) -> type => (v: T, next: ?*Node(T))
export func count(comptime T: type, n: ?*Node(T)) -> u32 => if let p = n { 1 + count(p.next) } else { 0 }
```

```ents
func own(x: u32) -> u32 => x + 1
test "types" {
  import "./pairs" ("Pair" "swap" "each" "two" "Box" "open")
  let p: Pair(u32) = (1, 2)
  let q = swap(p)
  assert q.a == 2
  assert Pair(u8)(1, 2).b == 2
  assert each(own, 2) == 3
  assert each(two, 2) == 4
  assert sizeof(Pair(u64)) == 16
  let b: Box(u32, two) = Box(u32, two)(4)
  assert open(b) == 8
  let r = [1:u8; sizeof(Pair(u8))]
  assert r.len == 2
}
test "group" {
  import "./pairs" ("Pair" "swap" "Node" "count")
  data last = mut Node(u32)(7, none)
  test "inner" {
    let p: Pair(u16) = (1, 2)
    assert p.swap().a == 2
  }
  test "list" {
    data first = mut Node(u32)(6, none)
    first.next = last
    assert count(first) == 2
    assert count(last) == 1
  }
}
test "other" {
  import "./pairs" ("Pair" func Two(comptime T: type) -> type  "swap" func swap(comptime T: type, p: u32) -> u32)
  let p: Two(u32) = (1, 2)
  assert p.a == 1
}
```

Such a name is taken where the module has it, or another import of the test, and the next test has none of it.

```ents
import "./pairs" ("two")
func twice(comptime T: type, x: T) -> T => x
func Held(comptime T: type) -> type => (x: T)
test "taken" {
  import "./pairs" ("Node" func List(comptime T: type) -> type  "count" func size(comptime T: type, n: ?*List(T)) -> u32)
  import "./pairs" ("Pair" func Held(comptime T: type) -> type)
  import "./pairs" ("swap" func twice(comptime T: type, x: T) -> T)
  import "./pairs" ("swap" func two(comptime T: type, x: T) -> T)
  data one = mut List(u32)(1, none)
  assert size(one) == 1
}
test "a function of its own" { func twice(x: u32) -> u32 => x * 2 }
test "not here" {
  let n: ?*List(u32) = none
  assert size(n) == 0
}
```

```errors
'Held' is already declared: an import in a test cannot reuse the name of a name in scope (first declared at 3:6)
'twice' is already declared: an import in a test cannot reuse the name of a generic function (first declared at 2:6)
'two' is already declared: an import in a test cannot reuse the name of an import (first declared at 1:20)
'twice' is already declared: a function declared in a test cannot reuse the name of a generic function (first declared at 2:6)
unknown generic type 'List'
unknown identifier 'size'
```

The place of the first is that of the module's import, whatever else a test imports it as.

```ents known-bug=#991
import "./pairs" ("Pair" "swap")
test "again" {
  import "./pairs" ("Pair" func Two(comptime T: type) -> type  "swap" func turn(comptime T: type, p: Two(T)) -> Two(T))
  import "./pairs" ("Pair")
  import "./pairs" ("swap" func u8(comptime T: type, p: Pair(T)) -> Pair(T))
  func swap(x: u32) -> u32 => x
}
```

```errors
'Pair' is already declared: an import in a test cannot reuse the name of a name in scope (first declared at 1:20)
'u8' is a primitive type's name: a function cannot take it
'swap' is already declared: a function declared in a test cannot reuse the name of a generic function (first declared at 1:27)
```

<!-- spec:end -->
