# Modules

Programs of several source files, with the errors they give (reference 7.1, Source modules). A source whose first line names it, `// tally.ents`, is a file that those below it under its heading import. The page is one compile region: a program with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## What a file gives

A function, a global and a def of another file are its own, by a name alone or with the declaration written. The functions and globals of the two files make one module, the imported file's first, and an export of the imported file is none of the program's: only the entry's are.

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

The literals of the code come first, a file's before those of the files that import it, and then what each file declares.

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

## The memory

A program has one memory, whichever file declares it, and the file that is the entry says whether it is exported.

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

## What an import gets wrong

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

```ents
import "./util" (
  "counter" func tick() -> u32
  "add" global sum: u32
  "counter" def most
)
```

```errors
'counter' in './util' is not a function
'add' in './util' is not a global
'counter' in './util' is not a def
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

<!-- spec:end -->
