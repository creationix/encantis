# Enums

Enums (reference 2.9), held by value and in memory, and the patterns that take them apart (reference 6.3), with the errors they give. The page is one compile region: a module with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## An enum is one of its variants

An enum declares a type and its variants. A unit variant is a value by its name alone.

```ents
enum Dir { North, East, South, West }
func home() -> Dir => North
func other() -> Dir {
  let d: Dir = West
  return d
}
test "a variant is a value" {
  assert home() == North
  assert other() == West
  assert home() != other()
}
```

The commas between variants are optional, and a variant stands on a line of its own as well.

```ents
enum Dir {
  North
  East
  South,
  West,
}
func f() -> Dir => South
test "variants on lines" { assert f() == South && f() != North }
```

A variant with a payload is made as a struct is: its name and a value for each field.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func sum(c: Color) -> u32 {
  if let Rgb(r, g, b) = c { return r as u32 + g as u32 + b as u32 }
  if let Grey(level) = c { return level as u32 }
  return 0
}
test "a payload" {
  assert sum(Rgb(1, 2, 3)) == 6
  assert sum(Grey(9)) == 9
  assert sum(Red) == 0
}
```

The values are given by position, or by the fields' names in any order.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func red(c: Color) -> u8 {
  if let Rgb(r, _, _) = c { return r }
  return 0
}
func blue(c: Color) -> u8 {
  if let Rgb(_, _, b) = c { return b }
  return 0
}
test "values by name" {
  assert red(Rgb(r: 1, g: 2, b: 3)) == 1
  assert red(Rgb(b: 3, g: 2, r: 1)) == 1
  assert blue(Rgb(b: 3, r: 1, g: 2)) == 3
  assert blue(Rgb(g: 2, b: 7, r: 1)) == 7
}
```

A name alone gives the variable of that name (`r:` is `r: r`).

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func mk(r: u8, g: u8, b: u8) -> Color => Rgb(b:, r:, g:)
func green(c: Color) -> u8 {
  if let Rgb(_, g, _) = c { return g }
  return 0
}
test "punned" { assert green(mk(1, 2, 3)) == 2 }
```

A payload's fields need no names. Its values are then given by position.

```ents
enum Json { Null, Bool(bool), Number(f64), Pair(u32, u32) }
func num(j: Json) -> f64 {
  if let Number(x) = j { return x }
  if let Pair(a, b) = j { return (a + b) to f64 }
  if let Bool(t) = j { return if t { 1.0 } else { 0.0 } }
  return -1.0
}
test "fields with no names" {
  assert num(Number(2.5)) == 2.5
  assert num(Pair(3, 4)) == 7.0
  assert num(Bool(true)) == 1.0
  assert num(Null) == -1.0
}
```

A unit variant takes no parentheses.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Red()
```

```errors
Red is a unit variant: write Red, without parentheses
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Red(1)
```

```errors
Red is a unit variant: write Red, without parentheses
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color {
  let c = Red(1, 2)
  return c
}
```

```errors
Red is a unit variant: write Red, without parentheses
```

A variant with a payload is not a value by its name alone.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb
```

```errors
Rgb carries a payload: write Rgb(r, g, b)
```

```ents
enum Json { Null, Number(f64) }
func f() -> Json => Number
```

```errors
Number carries a payload: write Number(f64)
```

```ents
enum Json { Null, Pair(u32, at: u32) }
func f() -> Json {
  let j = Pair
  return j
}
```

```errors
Pair carries a payload: write Pair(u32, at)
```

Each field is given once, and each needs a value.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(1)
```

```errors
Rgb expects 3 fields, got 1: no value for g and b
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(1, 2)
```

```errors
Rgb expects 3 fields, got 2: no value for b
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(1, 2, 3, 4)
```

```errors
Rgb expects 3 fields, got 4
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(r: 1, g: 2)
```

```errors
Rgb expects 3 fields, got 2: no value for b
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(r: 1, r: 2, b: 3)
```

```errors
Rgb: field 'r' is given twice
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(x: 1, g: 2, b: 3)
```

```errors
field 'x' not found in Rgb, whose fields are r, g and b
```

```ents
enum Color { Red, Grey(level: u8) }
func f() -> Color => Grey(x: 1)
```

```errors
field 'x' not found in Grey, whose only field is level
```

```ents
enum Color { Red, Grey2(u8) }
func f() -> Color => Grey2(level: 1)
```

```errors
field 'level' not found in Grey2, whose fields have no names: give the values by position
```

Values by position and by name may stand in one list: one with no name is the field at its place.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(1, g: 2, b: 3)
func g() -> Color => Rgb(1, b: 3, g: 2)
func sum(c: Color) -> u32 => if let Rgb(r, g, b) = c { r as u32 * 100 + g as u32 * 10 + b as u32 } else { 0 }
test "by position and by name" { assert sum(f()) == 123 && sum(g()) == 123 }
```

A value has to be of its field's type.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(n: i32) -> Color => Rgb(n, 2, 3)
```

```errors
field r: cannot assign i32 to u8
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(n: f32) -> Color => Rgb(r: 1, g: 2, b: n)
```

```errors
field b: cannot assign f32 to u8
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(n: bool) -> Color => Rgb(n, 2, 3)
```

```errors
field r: cannot assign bool to u8
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(n: i8) -> Color => Rgb(1, n, 3)
```

```errors
field g: cannot assign i8 to u8
```

```ents
type Point = (x: i32, y: i32)
enum Shape { Dot, At(p: Point) }
func f() -> Shape => At((1, 2, 3))
```

```errors
field p: cannot assign (int(1), int(2), int(3)) to Point
```

```ents
type Point = (x: i32, y: i32)
enum Shape { Dot, At(p: Point) }
func f() -> Shape => At(1)
```

```errors
field p: cannot assign int(1) to Point
```

```ents
enum Dir { North, South }
enum Step { Stay, Go(d: Dir) }
func f() -> Step => Go(Stay)
```

```errors
field d: cannot assign Step to Dir
```

```ents
enum Dir { North, South }
enum Step { Stay, Go(d: Dir) }
func f() -> Step => Go(1)
```

```errors
field d: cannot assign int(1) to Dir
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Rgb(1, 2, 300)
```

```errors
field b: cannot assign int(300) to u8
```

```ents
enum Json { Null, Number(f64) }
func f() -> Json => Number(true)
```

```errors
field 0: cannot assign bool to f64
```

```ents
enum Json { Null, Number(f64) }
func f(n: u32) -> Json => Number(n)
```

```errors
field 0: an integer never becomes a float implicitly: write n to f64
```

A number with no type takes the type of its field, and a value widens to it as to a variable.

```ents
enum Json { Null, Number(f64), Wide(u64), Small(i8) }
func num(j: Json) -> f64 {
  if let Number(x) = j { return x }
  if let Wide(w) = j { return w to f64 }
  if let Small(s) = j { return s to f64 }
  return 0.0
}
func widened(n: u32) -> Json => Wide(n)
test "numbers take the field's type" {
  assert num(Number(1.0)) == 1.0
  assert num(Wide(1 << 40)) == 1099511627776.0
  assert num(widened(7)) == 7.0
  assert num(Small(-3)) == -3.0
}
```

The enum's name is a type, and no value: a value of it is one of its variants.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func f() -> Color => Color
```

```errors
'Color' is an enum: a value of it is one of its variants (Red, Rgb or Grey)
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func f() -> Color => Color(1, 2, 3)
```

```errors
'Color' is an enum: a value of it is one of its variants (Red, Rgb or Grey)
```

```ents
enum Dir { North, South }
func f() -> Dir => Dir()
```

```errors
'Dir' is an enum: a value of it is one of its variants (North or South)
```

```ents
enum One { Only }
func f() -> One {
  let o = One
  return o
}
```

```errors
'One' is an enum: a value of it is one of its variants (Only)
```

```ents
enum Dir { North, South }
func f() -> Dir => Dir.North
```

```errors
Line 2, col 24
```

A name no variant has is an unknown name.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Purple
```

```errors
unknown identifier 'Purple'
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Color => Purple(1)
```

```errors
unknown identifier 'Purple'
```

An enum has no fields: a variant is taken apart with `if let`.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 => c.r
```

```errors
no field 'r' on type Color: take a variant apart with if let
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u32 => c.tag
```

```errors
no field 'tag' on type Color: take a variant apart with if let
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 => c.0
```

```errors
invalid tuple index
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  let (r, g, b) = c
  return r
}
```

```errors
cannot destructure non-tuple type: Color
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 => c[0]
```

```errors
cannot index type Color — indexing requires an array, slice, or pointer type
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u32 => c.len
```

```errors
no field 'len' on type Color: take a variant apart with if let
```

A variant is no place: nothing is assigned to it.

```ents
enum Dir { North, South }
func f() {
  North = South
}
```

```errors
'North' is a value, not a place: a place is a variable, or a field, element or .* reached from one
```

```ents
enum Dir { North, South }
func f() {
  Dir = South
}
```

```errors
'Dir' is a value, not a place: a place is a variable, or a field, element or .* reached from one
```

A value of one enum is no value of another, though their variants are written alike.

```ents
enum A { X, Y }
enum B { P, Q }
func f() -> A => P
```

```errors
cannot assign B to A
```

```ents
enum A { X(u32), Y }
enum B { P(u32), Q }
func f(b: B) -> A => b
```

```errors
cannot assign B to A
```

```ents
enum A { X, Y }
func f() -> u32 => X
```

```errors
cannot assign A to u32
```

```ents
enum A { X, Y }
func f() -> A => 0
```

```errors
cannot assign int(0) to A
```

```ents
enum A { X, Y }
func f() -> A => true
```

```errors
cannot assign bool to A
```

```ents
enum A { X, Y }
func f() -> bool => Y
```

```errors
cannot assign A to bool
```

```ents
enum A { X(u32), Y }
func f() -> (u32, u32) => X(1)
```

```errors
cannot assign A to (u32, u32)
```

```ents
enum A { X(u32), Y }
func f() -> A => (1, 1)
```

```errors
cannot assign (int(1), int(1)) to A
```

## Names

The names of types, enums and variants are one set of names. A second declaration of one is an error where its name is written, and the first stands.

```ents
enum Color { Red, Green }
enum Light { Red, Amber }
```

```errors
'Red' is already declared (first declared at 1:14)
```

```ents
enum Color { Red, Green }
type Red = u32
```

```errors
'Red' is already declared (first declared at 1:14)
```

```ents
type Red = u32
enum Color { Red, Green }
```

```errors
'Red' is already declared (first declared at 1:6)
```

```ents
enum Color { Red, Green }
enum Color { Blue }
```

```errors
'Color' is already declared (first declared at 1:6)
```

```ents
type Color = u32
enum Color { Blue }
```

```errors
'Color' is already declared (first declared at 1:6)
```

```ents
enum Color { Blue }
type Color = u32
```

```errors
'Color' is already declared (first declared at 1:6)
```

```ents
enum Color { Red, Red }
```

```errors
'Red' is already declared (first declared at 1:14)
```

```ents
enum Color { Color }
```

```errors
'Color' is already declared (first declared at 1:6)
```

```ents
enum Color { Red, Green, Red, Green }
```

```errors
'Red' is already declared (first declared at 1:14)
'Green' is already declared (first declared at 1:19)
```

The first declaration is the one a name names.

```ents
enum Color { Red, Green }
enum Light { Red, Amber }
func f() -> Color => Red
func g() -> Light => Amber
```

```errors
'Red' is already declared (first declared at 1:14)
```

```ents
enum Color { Red, Green }
enum Light { Red, Amber }
func g() -> Light => Red
```

```errors
'Red' is already declared (first declared at 1:14)
cannot assign Color to Light
```

An enum declared second is left out, and declares no variants.

```ents
enum Q { A }
enum Q { B, C }
enum R { B }
func f() -> R => B
```

```errors
'Q' is already declared (first declared at 1:6)
```

```ents
enum Q { A }
enum Q { B, C }
func f() -> Q => B
```

```errors
'Q' is already declared (first declared at 1:6)
```

```ents
enum Q { A }
enum Q { B, C }
func f() -> Q => C
func g(q: Q) -> u32 {
  if let B = q { return 1 }
  return 0
}
```

```errors
'Q' is already declared (first declared at 1:6)
```

```ents
type Q = u32
enum Q { B(u32), C }
func f() -> Q => B(1)
```

```errors
'Q' is already declared (first declared at 1:6)
```

A variant's name is declared after its enum's, in the order they are written.

```ents
enum A { B }
enum B { A }
```

```errors
'B' is already declared (first declared at 1:10)
```

```ents
enum A { B, C }
type C = A
```

```errors
'C' is already declared (first declared at 1:13)
```

A function has a lower-case name, so it is never a variant's.

```ents
enum Dir { North, South }
func north() -> Dir => North
func south() -> Dir => South
test "names apart" { assert north() != south() }
```

A variable, a parameter or a def does not take a variant's name either: theirs are lower-case.

```ents
enum Dir { North, South }
func f(dir: Dir) -> Dir {
  let north = North
  return if dir == north { South } else { north }
}
test "lower-case names" { assert f(North) == South && f(South) == North }
```

## What an enum is refused for

A variant is no type.

```ents
enum Color { Red, Green }
func f(c: Red) -> u32 => 0
```

```errors
'Red' is a variant of Color, not a type: write Color
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> Rgb => Rgb(1, 2, 3)
```

```errors
'Rgb' is a variant of Color, not a type: write Color
```

```ents
enum Color { Red, Green }
func f() {
  let c: Green = Green
}
```

```errors
'Green' is a variant of Color, not a type: write Color
```

```ents
enum Color { Red, Green }
type Pair = (a: Red, b: Color)
```

```errors
'Red' is a variant of Color, not a type: write Color
```

```ents
enum Color { Red, Green }
global g: Red = Red
```

```errors
'Red' is a variant of Color, not a type: write Color
```

```ents
enum Color { Red, Green }
enum Box { Full(Red), Empty }
```

```errors
'Red' is a variant of Color, not a type: write Color
```

An enum has at least one variant.

```ents
enum Never {}
```

```errors
enum 'Never' has no variants
```

```ents
enum Never {}
func f(n: Never) -> u32 => 0
```

```errors
enum 'Never' has no variants
```

An enum of one variant is one.

```ents
enum One { Only }
func f() -> One => Only
func g(o: One) -> u32 => if let Only = o { 1 }
test "one variant" { assert g(f()) == 1 && f() == Only }
```

```ents
enum Box { Full(n: u32) }
func f(n: u32) -> Box => Full(n)
func g(b: Box) -> u32 => if let Full(n) = b { n }
test "one variant with a payload" { assert g(f(41)) == 41 }
```

A payload's fields have names of their own.

```ents
enum Color { Rgb(r: u8, r: u8) }
```

```errors
Rgb: field 'r' is declared twice
```

```ents
enum Color { Rgb(r: u8, g: u8, r: u8, g: u8) }
```

```errors
Rgb: field 'r' is declared twice
Rgb: field 'g' is declared twice
```

```ents
enum Color { Red, Rgb(r: u8, g: u8), Hsl(h: u8, h: u16) }
```

```errors
Hsl: field 'h' is declared twice
```

Two variants may name their fields alike.

```ents
enum Shape { Circle(r: f32), Ring(r: f32, w: f32) }
func radius(s: Shape) -> f32 => if let Circle(r) = s { r } elif let Ring(r, _) = s { r }
test "the same field name in two variants" {
  assert radius(Circle(1.5)) == 1.5
  assert radius(Ring(2.5, 0.5)) == 2.5
}
```

A def is a number or a bool, and a variant is neither: a global holds one.

```ents
enum Color { Red, Green }
def c = Red
```

```errors
def value must be a number or a bool: Red is a value of the enum Color; use a global
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
def c = Rgb(1, 2, 3)
```

```errors
def value must be a number or a bool: Rgb(1, 2, 3) is a value of the enum Color; use a global
```

```ents
enum Color { Red, Green }
def c = (Green)
```

```errors
def value must be a number or a bool: (Green) is a value of the enum Color; use a global
```

```ents
enum Color { Red, Green }
def c = Red:Color
```

```errors
def value must be a number or a bool: Red is a value of the enum Color; use a global
```

An enum does not hold itself: its size would have no end.

```ents
enum List { Nil, Cons(head: u32, tail: List) }
```

```errors
type 'List' contains itself: a type can only refer to itself through a pointer or a slice
```

```ents
enum A { None, Some(b: B) }
enum B { Leaf, Node(a: A) }
```

```errors
type 'B' contains itself: a type can only refer to itself through a pointer or a slice
```

```ents
enum Tree { Leaf, Node(kids: [2]Tree) }
```

```errors
type 'Tree' contains itself: a type can only refer to itself through a pointer or a slice
```

```ents
type Pair = (a: Tree, b: Tree)
enum Tree { Leaf, Node(kids: Pair) }
```

```errors
type 'Tree' contains itself: a type can only refer to itself through a pointer or a slice
```

A payload holds no function.

```ents
enum Fn { Call(f: (u32) -> u32), Stop }
```

```errors
an enum payload cannot hold a function yet: (u32) -> u32, in Call
```

```ents
enum Fn { Stop, Call((u32) -> u32, u32) }
```

```errors
an enum payload cannot hold a function yet: (u32) -> u32, in Call
```

A payload names types that are declared.

```ents
enum Box { Full(n: Missing), Empty }
```

```errors
unknown type 'Missing'
```

The variants of the enum itself are no names there yet: not in a length, nor in a range.

```ents
enum Shape { Dot, Line(points: *[Line]u8) }
```

```errors
unknown identifier 'Line'
```

```ents
enum Shape { Dot, Line(points: *[Dot as u32]u8) }
```

```errors
unknown identifier 'Dot'
```

```ents
enum Shape { Dot, Line(points: *[Line(1)]u8) }
```

```errors
unknown identifier 'Line'
```

```ents
enum Shape { Dot, Line(points: u32#(Dot)) }
```

```errors
unknown identifier 'Dot'
```

## Operators

An enum whose variants are all unit variants is compared with `==` and `!=`: two values are equal where they are the same variant.

```ents
enum Dir { North, East, South, West }
func same(a: Dir, b: Dir) -> bool => a == b
func differ(a: Dir, b: Dir) -> bool => a != b
test "equal by variant" {
  assert same(North, North) && same(West, West)
  assert !same(North, East) && !same(West, South)
  assert differ(North, South) && !differ(East, East)
  assert North == North
  assert North != West
}
```

```ents
enum Dir { North, East, South, West }
func turn(d: Dir) -> Dir => if d == North { East } elif d == East { South } elif d == South { West } else { North }
func back(d: Dir) -> Dir => turn(turn(d))
test "a turn" {
  assert turn(North) == East && turn(West) == North
  assert back(North) == South && back(back(East)) == East
}
```

```ents
enum Dir { North, East, South, West }
func count(d: Dir) -> u32 {
  let n: u32 = 0
  let at = North
  while at != d {
    n += 1
    at = if at == North { East } elif at == East { South } else { West }
  }
  return n
}
test "compared in a loop" { assert count(North) == 0 && count(South) == 2 && count(West) == 3 }
```

An enum with a payload is not compared: which parts count depends on the variant, and `if let` says it.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(a: Color, b: Color) -> bool => a == b
```

```errors
'==' cannot be applied to Color and Color: an enum with a payload is compared with if let
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(a: Color) -> bool => a != Red
```

```errors
'!=' cannot be applied to Color and Color: an enum with a payload is compared with if let
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(a: Color) -> bool => Red == a
```

```errors
'==' cannot be applied to Color and Color: an enum with a payload is compared with if let
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> bool => Red == Red
```

```errors
'==' cannot be applied to Color and Color: an enum with a payload is compared with if let
```

```ents
enum Unit { A(()), B }
func f(a: Unit, b: Unit) -> bool => a == b
```

```errors
'==' cannot be applied to Unit and Unit: an enum with a payload is compared with if let
```

Two enums are not compared with each other, nor an enum with a number.

```ents
enum A { X, Y }
enum B { P, Q }
func f(a: A, b: B) -> bool => a == b
```

```errors
'==' cannot be applied to A and B
```

```ents
enum A { X, Y }
func f(a: A) -> bool => a == 0
```

```errors
'==' cannot be applied to A and int(0)
```

```ents
enum A { X, Y }
func f(a: A, n: u32) -> bool => n != a
```

```errors
'!=' cannot be applied to u32 and A
```

```ents
enum A { X, Y }
func f(a: A) -> bool => a == true
```

```errors
'==' cannot be applied to A and bool
```

An enum has no order.

```ents
enum Dir { North, East, South, West }
func f(a: Dir, b: Dir) -> bool => a < b
```

```errors
'<' cannot be applied to Dir and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir, b: Dir) -> u32 => a < b
```

```errors
'<' cannot be applied to Dir and Dir
cannot assign bool to u32
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> bool => a >= North
```

```errors
'>=' cannot be applied to Dir and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> bool => a <= 2
```

```errors
'<=' cannot be applied to Dir and int(2)
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> bool => a > a
```

```errors
'>' cannot be applied to Dir and Dir
```

An enum is no number: it has no arithmetic.

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => a + 1
```

```errors
'+' cannot be applied to Dir and int(1)
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => a - a
```

```errors
'-' cannot be applied to Dir and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> u32 => 2 * a
```

```errors
'*' cannot be applied to int(2) and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir, n: u32) -> u32 => n / a
```

```errors
'/' cannot be applied to u32 and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => a % 4
```

```errors
'%' cannot be applied to Dir and int(4)
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => a & 1
```

```errors
'&' cannot be applied to Dir and int(1)
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => a | a
```

```errors
'|' cannot be applied to Dir and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => a ^ North
```

```errors
'^' cannot be applied to Dir and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => a << 1
```

```errors
'<<' cannot be applied to Dir and int(1)
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir, n: u32) -> u32 => n >> a
```

```errors
'>>' cannot be applied to u32 and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => -a
```

```errors
'-' needs a number, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => ~a
```

```errors
'~' needs an integer, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> bool => !a
```

```errors
operand of '!' must be bool, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) {
  a += 1
}
```

```errors
'+=' cannot be applied to Dir and int(1)
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) {
  a += East
}
```

```errors
'+=' cannot be applied to Dir and Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) {
  a &= 1
}
```

```errors
'&=' cannot be applied to Dir and int(1)
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) {
  a <<= 1
}
```

```errors
'<<=' cannot be applied to Dir and int(1)
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(a: Color) {
  a -= Red
}
```

```errors
'-=' cannot be applied to Color and Color
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir, n: u32) -> u32 {
  n += a
  return n
}
```

```errors
cannot assign Dir to u32
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir, b: Dir) -> Dir => min(a, b)
```

```errors
min requires a numeric type, got Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => max(a, North)
```

```errors
max requires a numeric type, got Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> Dir => abs(a)
```

```errors
abs requires a numeric type, got Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> u32 => clz(a)
```

```errors
clz requires an integer type, got Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> f64 => sqrt(a)
```

```errors
sqrt requires a float type, got Dir
```

An enum is no bool: it is no condition, and `&&` and `||` do not take it.

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> u32 {
  if a { return 1 }
  return 0
}
```

```errors
condition must be bool, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> u32 {
  while a { return 1 }
  return 0
}
```

```errors
condition must be bool, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> u32 {
  return 1 when a
  return 0
}
```

```errors
condition must be bool, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) {
  assert a
}
```

```errors
condition must be bool, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir, b: bool) -> bool => a && b
```

```errors
operand of '&&' must be bool, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir, b: bool) -> bool => b || a
```

```errors
operand of '||' must be bool, not Dir
```

```ents
enum Dir { North, East, South, West }
func f(a: Dir) -> u32 => if a { 1 } else { 2 }
```

```errors
condition must be bool, not Dir
```

An enum is no count, and nothing is looped over in it.

```ents
enum Dir { North, East, South, West }
func f(a: Dir) {
  for i in a {}
}
```

```errors
cannot iterate over Dir: use a count, a slice, or a pointer to a fixed-size array
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(a: Color) {
  for i in a {}
}
```

```errors
cannot iterate over Color: use a count, a slice, or a pointer to a fixed-size array
```

```ents
enum Dir { North, East, South, West }
func f() {
  for i in North {}
}
```

```errors
cannot iterate over Dir: use a count, a slice, or a pointer to a fixed-size array
```

An enum is cast to no number, and no number to an enum.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u32 => c as u32
```

```errors
cannot cast Color to u32: an enum is no number; take it apart with if let
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u32 => d as u32
```

```errors
cannot cast Dir to u32: an enum is no number; take it apart with if let
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u8 => d as u8
```

```errors
cannot cast Dir to u8: an enum is no number; take it apart with if let
```

```ents
enum Dir { North, East, South, West }
func f(n: i32) -> Dir => n as Dir
```

```errors
cannot cast i32 to Dir: an enum value is made by naming its variant
```

```ents
enum Dir { North, East, South, West }
func f() -> Dir => 2 as Dir
```

```errors
cannot cast i32 to Dir: an enum value is made by naming its variant
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> f64 => d as f64
```

```errors
cannot cast Dir to f64: an enum is no number; take it apart with if let
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> bool => d as bool
```

```errors
cannot cast Dir to bool: an enum is no number; take it apart with if let
```

```ents
enum Dir { North, East, South, West }
enum Way { Up, Down, Left, Right }
func f(d: Dir) -> Way => d as Way
```

```errors
cannot cast Dir to Way: an enum is no number; take it apart with if let
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u32 => d to u32
```

```errors
cannot cast Dir to u32: an enum is no number; take it apart with if let
```

```ents
enum Dir { North, East, South, West }
func f(n: u32) -> Dir => n to Dir
```

```errors
the target of 'to' must be a number or pointer type, got Dir
```

```ents
enum Dir { North, East, South, West }
func f(b: bool) -> Dir => b as Dir
```

```errors
cannot cast bool to Dir: an enum value is made by naming its variant
```

A cast of an enum to its own type is the value.

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> Dir => d as Dir
test "a cast to its own type" { assert f(South) == South }
```

An annotation says the type a variant has already.

```ents
enum Dir { North, East, South, West }
func f() -> Dir => West:Dir
func g(d: Dir) -> bool => d:Dir == f()
test "an annotation" { assert g(West) && !g(East) }
```

```ents
enum Dir { North, East, South, West }
func f() -> u32 => West:u32
```

```errors
cannot assign Dir to u32
```

```ents
enum Dir { North, East, South, West }
enum Way { Up, Down }
func f() -> Dir => West:Way
```

```errors
cannot assign Dir to Way
cannot assign Way to Dir
```

## Sizes and the zero value

`sizeof` an enum is the bytes of its tag and of its largest payload: a tag is 1 byte up to 256 variants.

```ents
enum Dir { North, East, South, West }
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
enum Json { Null, Bool(bool), Number(f64), Pair(u32, u32) }
enum One { Only }
enum Wide { A(u64, u64, u8), B(f32) }
test "sizes" {
  assert sizeof(Dir) == 1
  assert sizeof(Color) == 4
  assert sizeof(Json) == 9
  assert sizeof(One) == 1
  assert sizeof(Wide) == 18
}
```

```ents
type Point = (x: i32, y: i32)
enum Shape { Dot, At(p: Point), Line(a: Point, b: Point), Poly(pts: [4]Point) }
enum Outer { None, Some(s: Shape, n: u16) }
test "sizes of payloads that hold values" {
  assert sizeof(Shape) == 33
  assert sizeof(Outer) == 36
  assert sizeof([3]Shape) == 99
  assert sizeof((Shape, u8)) == 34
}
```

A variable with no value yet has none: an enum is assigned before it is read.

```ents
enum Dir { North, East, South, West }
func f() -> Dir {
  let d: Dir
  return d
}
```

```errors
'd' may be unassigned here: assign it on every path before reading it
```

```ents
enum Dir { North, East, South, West }
func f(c: bool) -> Dir {
  let d: Dir
  if c { d = East } else { d = West }
  return d
}
test "assigned on every path" { assert f(true) == East && f(false) == West }
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: bool) -> Color {
  let d: Color
  if c { d = Red }
  return d
}
```

```errors
'd' may be unassigned here: assign it on every path before reading it
```

## A value is its tag and its slots

An enum held by value is its tag, an `i32`, and a slot for each register of its longest payload. An enum with no payload is its tag alone.

```ents
enum Dir { North, East, South, West }
func pass(d: Dir) -> Dir => d
func pick(c: bool, a: Dir, b: Dir) -> Dir => if c { a } else { b }
func both(a: Dir, b: Dir) -> (Dir, Dir) => (b, a)
test "a tag alone" {
  assert pass(East) == East
  assert pick(true, North, West) == North && pick(false, North, West) == West
  let (x, y) = both(South, East)
  assert x == East && y == South
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func pass(c: Color) -> Color => c
func pick(c: bool, a: Color, b: Color) -> Color => if c { a } else { b }
func code(c: Color) -> u32 => if let Red = c { 1 } elif let Rgb(r, g, b) = c { r as u32 << 16 | g as u32 << 8 | b as u32 } elif let Grey(l) = c { 1000 + l as u32 }
test "a tag and slots" {
  assert code(pass(Red)) == 1
  assert code(pass(Rgb(1, 2, 3))) == 0x010203
  assert code(pass(Grey(5))) == 1005
  assert code(pick(true, Grey(1), Red)) == 1001
  assert code(pick(false, Grey(1), Rgb(255, 255, 255))) == 0xffffff
}
```

A slot has the one type the values in it have. An `f32` and an `f32` share an `f32`, and an `f64` and an `f64` an `f64`.

```ents
enum Shape { Dot, Circle(r: f32), Rect(w: f32, h: f32) }
func area(s: Shape) -> f32 => if let Dot = s { 0.0 } elif let Circle(r) = s { 3.0 * r * r } elif let Rect(w, h) = s { w * h }
test "slots of f32" {
  assert area(Dot) == 0.0
  assert area(Circle(2.0)) == 12.0
  assert area(Rect(2.5, 4.0)) == 10.0
}
```

```ents
enum Shape { Dot, Circle(r: f64), Rect(w: f64, h: f64) }
func area(s: Shape) -> f64 => if let Dot = s { 0.0 } elif let Circle(r) = s { 3.0 * r * r } elif let Rect(w, h) = s { w * h }
test "slots of f64" {
  assert area(Circle(2.0)) == 12.0
  assert area(Rect(2.5, 4.0)) == 10.0
}
```

```ents
enum Big { None, One(a: u64), Two(a: i64, b: u64) }
func sum(s: Big) -> u64 => if let None = s { 0 } elif let One(a) = s { a } elif let Two(a, b) = s { a as u64 + b }
test "slots of i64" {
  assert sum(One(0xffffffffffffffff)) == 0xffffffffffffffff
  assert sum(Two(-1, 2)) == 1
}
```

Values of other types share a slot of an integer type that holds each: an `i32` slot for an `i32` and an `f32`, where the float lies as its bits.

```ents
enum Num { Int(i: i32), Float(f: f32) }
func int(n: Num) -> i32 => if let Int(i) = n { i } else { -1 }
func float(n: Num) -> f32 => if let Float(f) = n { f } else { -1.0 }
func pass(n: Num) -> Num => n
test "an i32 and an f32 in one slot" {
  assert int(Int(7)) == 7 && int(Int(-7)) == -7
  assert float(Float(1.5)) == 1.5 && float(Float(-0.25)) == -0.25
  assert int(Float(1.5)) == -1 && float(Int(3)) == -1.0
  assert float(pass(Float(1.0e30))) == 1.0e30
  assert int(pass(Int(-2147483648))) == -2147483648
}
```

An `i64` slot holds an `i32`, extended with zeros, an `i64`, and an `f64` or an `f32` as its bits.

```ents
enum Num { Small(i: i32), Wide(w: i64) }
func small(n: Num) -> i32 => if let Small(i) = n { i } else { 0 }
func wide(n: Num) -> i64 => if let Wide(w) = n { w } else { 0 }
func mk(i: i32) -> Num => Small(i)
test "an i32 in an i64 slot" {
  assert small(Small(-1)) == -1
  assert small(mk(-2147483648)) == -2147483648
  assert small(mk(2147483647)) == 2147483647
  assert wide(Wide(-1)) == -1
  assert wide(Wide(0x7fffffffffffffff)) == 0x7fffffffffffffff
}
```

```ents
enum Num { Int(i: i64), Real(x: f64) }
func int(n: Num) -> i64 => if let Int(i) = n { i } else { 0 }
func real(n: Num) -> f64 => if let Real(x) = n { x } else { 0.0 }
func mk(x: f64) -> Num => Real(x)
test "an f64 in an i64 slot" {
  assert real(Real(1.5)) == 1.5
  assert real(mk(-0.0)) == 0.0
  assert real(mk(1.0e300)) == 1.0e300
  assert int(Int(-9)) == -9
}
```

```ents
enum Num { Half(f: f32), Real(x: f64) }
func half(n: Num) -> f32 => if let Half(f) = n { f } else { 0.0 }
func real(n: Num) -> f64 => if let Real(x) = n { x } else { 0.0 }
func mk(f: f32) -> Num => Half(f)
test "an f32 in an i64 slot" {
  assert half(Half(1.5)) == 1.5
  assert half(mk(-2.5)) == -2.5
  assert real(Real(2.25)) == 2.25
}
```

```ents
enum Num { Small(i: u32), Real(x: f64) }
func small(n: Num) -> u32 => if let Small(i) = n { i } else { 0 }
func real(n: Num) -> f64 => if let Real(x) = n { x } else { 0.0 }
func mk(i: u32) -> Num => Small(i)
test "an i32 and an f64" {
  assert small(mk(0xffffffff)) == 0xffffffff
  assert real(Real(0.5)) == 0.5
}
```

```ents
enum M { A(i32), B(f64), C(f32, i64), D }
func mk(n: i32) -> M => if n == 0 { A(n - 5) } elif n == 1 { B(1.5) } elif n == 2 { C(2.5, 7) } else { D }
func num(m: M) -> f64 => if let A(i) = m { i to f64 } elif let B(x) = m { x } elif let C(f, w) = m { f to f64 + w to f64 } elif let D = m { 100.0 }
test "four variants over two slots" {
  assert num(mk(0)) == -5.0
  assert num(mk(1)) == 1.5
  assert num(mk(2)) == 9.5
  assert num(mk(3)) == 100.0
}
```

Each slot is shared by the values at its place, whatever the other slots hold.

```ents
enum M { A(f32, i64, f64), B(i64, f32, i32), C(u8, u8, u8, u8) }
func a(m: M) -> f64 => if let A(x, y, z) = m { x to f64 + y to f64 + z } else { 0.0 }
func b(m: M) -> f64 => if let B(x, y, z) = m { x to f64 + y to f64 + z to f64 } else { 0.0 }
func c(m: M) -> u32 => if let C(w, x, y, z) = m { w as u32 + x as u32 + y as u32 + z as u32 } else { 0 }
func pass(m: M) -> M => m
test "each slot by itself" {
  assert a(pass(A(0.5, -2, 4.25))) == 2.75
  assert b(pass(B(-8, 0.5, -1))) == -8.5
  assert c(pass(C(1, 2, 3, 250))) == 256
  assert a(B(1, 1.0, 1)) == 0.0 && c(A(1.0, 1, 1.0)) == 0
}
```

A `bool`, a `u8`, an `i16` and a `u32` are each an `i32`, and share an `i32` slot as they are.

```ents
enum V { Flag(b: bool), Byte(n: u8), Short(s: i16), Word(w: u32) }
func show(v: V) -> i64 => if let Flag(b) = v { if b { 1 } else { 0 } } elif let Byte(n) = v { n as i64 } elif let Short(s) = v { s as i64 } elif let Word(w) = v { w as i64 }
test "small integers in one slot" {
  assert show(Flag(true)) == 1 && show(Flag(false)) == 0
  assert show(Byte(255)) == 255
  assert show(Short(-32768)) == -32768
  assert show(Word(0xffffffff)) == 0xffffffff
}
```

A `u128` is two registers, and takes two slots.

```ents
enum V { None, Huge(n: u128), Pair(a: u32, b: u32) }
func low(v: V) -> u64 => if let Huge(n) = v { (n & 0xffff) to u64 } elif let Pair(a, b) = v { a as u64 + b as u64 } else { 0 }
func high(v: V) -> u64 => if let Huge(n) = v { (n >> 64) to u64 } else { 0 }
test "an integer of two registers" {
  let h = Huge((7:u128 << 64) | 9)
  assert low(h) == 9 && high(h) == 7
  assert low(Pair(0xffffffff, 1)) == 0x100000000
}
```

A payload that is `()` has no register.

```ents
enum Unit { A(()), B, C(x: ()) }
func which(u: Unit) -> u32 => if let A(_) = u { 1 } elif let B = u { 2 } elif let C(x) = u { 3 }
func b() -> Unit => B
test "a payload with no register, never made" { assert which(b()) == 2 }
```

```ents
enum Unit { A(()), B, C(x: ()) }
func which(u: Unit) -> u32 => if let A(_) = u { 1 } elif let B = u { 2 } elif let C(x) = u { 3 }
test "a payload with no register" {
  assert which(A(())) == 1 && which(B) == 2 && which(C(())) == 3
}
```

A field that is narrower than its slot is extended with zeros, whatever its sign: a host reads the same number there as the program wrote.

```ents
enum E { N, A(u32), B(i64), C(f32), D(i32) }
export func number(x: u32) -> E => A(x)
export func signed(x: i32) -> E => D(x)
export func float(x: f32) -> E => C(x)
test "the field is what was given" {
  if let A(x) = number(0x80000000) { assert x == 0x80000000 } else { assert false }
  if let D(x) = signed(-1) { assert x == -1 } else { assert false }
  if let C(x) = float(-0.5) { assert x == -0.5 } else { assert false }
}
```

```ents
enum E { N, A(u32), B(i64), C(f32), D(i32) }
func number(x: u32) -> E => A(x)
func signed(x: i32) -> E => D(x)
func float(x: f32) -> E => C(x)
```

```wat same-wasm
(module
  (func $number (param $x i32) (result i32 i64) (i32.const 1) (i64.extend_i32_u (local.get $x)))
  (func $signed (param $x i32) (result i32 i64) (i32.const 4) (i64.extend_i32_u (local.get $x)))
  (func $float (param $x f32) (result i32 i64) (i32.const 3) (i64.extend_i32_u (i32.reinterpret_f32 (local.get $x)))))
```

## Payloads that hold values

A payload holds a struct, a tuple and a fixed array, each as its registers.

```ents
type Point = (x: i32, y: i32)
enum Shape { Dot, At(p: Point), Line(a: Point, b: Point) }
func len2(s: Shape) -> i32 {
  if let At(p) = s { return p.x * p.x + p.y * p.y }
  if let Line(a, b) = s {
    let (dx, dy) = (b.x - a.x, b.y - a.y)
    return dx * dx + dy * dy
  }
  return 0
}
test "a struct in a payload" {
  assert len2(At(Point(3, 4))) == 25
  assert len2(At((x: 3, y: 4))) == 25
  assert len2(Line(Point(1, 1), Point(4, 5))) == 25
  assert len2(Line(b: Point(4, 5), a: Point(1, 1))) == 25
  assert len2(Dot) == 0
}
```

```ents
enum Msg { Quit, Move(by: (i32, i32)), Write(text: [4]u8) }
func code(m: Msg) -> i32 {
  if let Move(by) = m { return by.0 - by.1 }
  if let Write(text) = m { return text[0] as i32 + text[3] as i32 }
  return -1
}
test "a tuple and an array in a payload" {
  assert code(Move((10, 3))) == 7
  assert code(Write([1, 2, 3, 4])) == 5
  assert code(Write([9; 4])) == 18
  assert code(Quit) == -1
}
```

```ents
type Pair = (a: f32, b: i64)
enum E { P(p: Pair), Q(n: i32, x: f64), R([2]f64) }
func sum(e: E) -> f64 => if let P(p) = e { p.a to f64 + p.b to f64 } elif let Q(n, x) = e { n to f64 + x } elif let R(r) = e { r[0] + r[1] }
func mk(p: Pair) -> E => P(p)
func arr(r: [2]f64) -> E => R(r)
test "parts of values in shared slots" {
  assert sum(mk(Pair(1.5, 2))) == 3.5
  assert sum(Q(-3, 0.5)) == -2.5
  assert sum(arr([1.25, 2.5])) == 3.75
}
```

A payload holds an enum, with its own tag and slots.

```ents
enum Dir { North, East, South, West }
enum Step { Stay, Go(d: Dir), Jump(d: Dir, n: u32) }
func far(s: Step) -> u32 {
  if let Go(d) = s { return if d == North { 1 } else { 2 } }
  if let Jump(d, n) = s { return if d == West { n } else { n * 2 } }
  return 0
}
test "an enum in a payload" {
  assert far(Go(North)) == 1 && far(Go(East)) == 2
  assert far(Jump(West, 5)) == 5 && far(Jump(South, 5)) == 10
  assert far(Stay) == 0
}
```

```ents
enum Leaf { Int(i: i32), Real(x: f64) }
enum Node { Empty, One(a: Leaf), Two(a: Leaf, b: Leaf) }
func val(l: Leaf) -> f64 => if let Int(i) = l { i to f64 } elif let Real(x) = l { x }
func sum(n: Node) -> f64 => if let Empty = n { 0.0 } elif let One(a) = n { val(a) } elif let Two(a, b) = n { val(a) + val(b) }
test "enums with payloads in a payload" {
  assert sum(One(Int(3))) == 3.0
  assert sum(One(Real(0.5))) == 0.5
  assert sum(Two(Int(-1), Real(0.25))) == -0.75
  assert sum(Two(b: Real(2.0), a: Int(1))) == 3.0
  assert sum(Empty) == 0.0
}
```

```ents
enum A { A0, A1(n: u8) }
enum B { B0(a: A), B1(x: f32) }
enum C { C0(b: B), C1(w: i64), C2 }
func deep(c: C) -> i64 {
  if let C0(b) = c {
    if let B0(a) = b {
      if let A1(n) = a { return n as i64 }
      return -1
    }
    if let B1(x) = b { return x to i64 }
  }
  if let C1(w) = c { return w }
  return -2
}
test "three enums deep" {
  assert deep(C0(B0(A1(200)))) == 200
  assert deep(C0(B0(A0))) == -1
  assert deep(C0(B1(7.0))) == 7
  assert deep(C1(-40)) == -40
  assert deep(C2) == -2
}
```

## Where an enum is held

A variable holds an enum, and is assigned one whole.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
test "a variable" {
  let c = Grey(3)
  assert level(c) == 3
  c = Rgb(9, 8, 7)
  assert level(c) == 9
  c = Red
  assert level(c) == 0
  let d = c
  c = Grey(1)
  assert level(d) == 0 && level(c) == 1
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
func swap(a: Color, b: Color) -> u32 {
  (a, b) = (b, a)
  return level(a) * 10 + level(b)
}
test "two variables swapped" { assert swap(Grey(1), Grey(2)) == 21 && swap(Red, Rgb(5, 0, 0)) == 50 }
```

A parameter is a variable, and is assigned as one.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } else { 0 }
func dim(c: Color) -> u32 {
  if let Grey(l) = c { c = Grey(l / 2) }
  return level(c)
}
test "a parameter assigned" { assert dim(Grey(9)) == 4 && dim(Red) == 0 }
```

A global holds an enum, and its first value is a variant of constants.

```ents
enum Dir { North, East, South, West }
global facing = West
global start: Dir = North
func turn() {
  facing = if facing == West { North } elif facing == North { East } elif facing == East { South } else { West }
}
test "a global of a tag" {
  assert facing == West && start == North
  turn()
  assert facing == North
  turn()
  turn()
  assert facing == South
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
global ink = Rgb(1, 2, 3)
global paper: Color = Grey(250)
global blank: Color = Red
func code(c: Color) -> u32 => if let Red = c { 1 } elif let Rgb(r, g, b) = c { r as u32 << 16 | g as u32 << 8 | b as u32 } elif let Grey(l) = c { 1000 + l as u32 }
test "a global with a payload" {
  assert code(ink) == 0x010203 && code(paper) == 1250 && code(blank) == 1
  ink = paper
  paper = Rgb(b: 9, g: 8, r: 7)
  assert code(ink) == 1250 && code(paper) == 0x070809
  if let Grey(l) = ink { assert l == 250 } else { assert false }
}
```

A global's slots hold the bits of its first value: a negative `i32` in an `i64` slot is extended with zeros, and a float is its bits.

```ents
enum M { A(i32), B(f64), C(f32, i64), D }
global ga: M = A(-1)
global gb: M = B(-2.5)
global gc: M = C(1.5, -3)
global gd: M = D
func num(m: M) -> f64 => if let A(i) = m { i to f64 } elif let B(x) = m { x } elif let C(f, w) = m { f to f64 + w to f64 } elif let D = m { 100.0 }
test "a global's slots" {
  assert num(ga) == -1.0
  assert num(gb) == -2.5
  assert num(gc) == -1.5
  assert num(gd) == 100.0
  ga = gc
  assert num(ga) == -1.5
}
```

```ents
type Point = (x: i32, y: i32)
enum Dir { North, East }
enum Shape { Dot, At(p: Point, d: Dir), Line(a: Point, b: Point) }
global s = At(Point(3, 4), East)
global t: Shape = Line(a: (1, 2), b: (x: 5, y: 6))
func code(s: Shape) -> i32 {
  if let At(p, d) = s { return p.x * 10 + p.y + if d == East { 100 } else { 0 } }
  if let Line(a, b) = s { return a.x * 1000 + a.y * 100 + b.x * 10 + b.y }
  return 0
}
test "a global of values in a payload" { assert code(s) == 134 && code(t) == 1256 }
```

A global's first value is a constant: a variant of constants, and no call.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func mk() -> Color => Red
global g = mk()
```

```errors
global initializer must be a compile-time constant
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
global n: u8 = 4
global g = Grey(n)
```

```errors
global initializer must be a compile-time constant
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
def n = 4
global g = Grey(n * 2 + 1)
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } else { 0 }
test "a global's variant of a def" { assert level(g) == 9 }
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
global a = Grey(1)
global b = a
```

```errors
global initializer must be a compile-time constant
```

A struct and a tuple hold an enum as a field, named after the field.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
type Pixel = (x: i32, y: i32, c: Color)
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
func mk(x: i32, c: Color) -> Pixel => Pixel(x, x + 1, c)
func shade(p: Pixel) -> u32 => level(p.c) + p.x as u32
test "an enum in a struct" {
  let p = mk(10, Grey(5))
  assert shade(p) == 15
  p.c = Rgb(1, 2, 3)
  assert shade(p) == 11
  p.x = 0
  assert shade(p) == 1
  if let Rgb(r, g, b) = p.c { assert r == 1 && g == 2 && b == 3 } else { assert false }
  let q = Pixel(c: Red, x: 1, y: 2)
  assert shade(q) == 1
}
```

```ents
enum Dir { North, East, South, West }
func mk(d: Dir) -> (Dir, u32, Dir) => (d, 7, West)
test "an enum in a tuple" {
  let t = mk(East)
  assert t.0 == East && t.1 == 7 && t.2 == West
  t.0 = t.2
  assert t.0 == West
  let (a, n, b) = mk(South)
  assert a == South && n == 7 && b == West
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
type Pixel = (at: (i32, i32), c: Color)
global origin = Pixel((0, 0), Grey(200))
global corner: Pixel = (at: (9, 9), c: Rgb(1, 2, 3))
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
test "a global struct that holds an enum" {
  assert level(origin.c) == 200 && level(corner.c) == 1
  origin.c = corner.c
  assert level(origin.c) == 1
  corner.c = Red
  assert level(corner.c) == 0 && corner.at.0 == 9
}
```

A fixed array holds enums, each element its tag and slots.

```ents
enum Dir { North, East, South, West }
func path() -> [3]Dir => [North, East, East]
func easts(p: [3]Dir) -> u32 {
  let n: u32 = 0
  if p[0] == East { n += 1 }
  if p[1] == East { n += 1 }
  if p[2] == East { n += 1 }
  return n
}
test "an array of tags" {
  assert easts(path()) == 2
  let p = path()
  p[0] = East
  assert easts(p) == 3
  assert easts([West; 3]) == 0
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
func total(p: [3]Color) -> u32 => level(p[0]) + level(p[1]) + level(p[2])
test "an array of enums with payloads" {
  let p = [Grey(1), Rgb(20, 0, 0), Red]
  assert total(p) == 21
  p[2] = Grey(100)
  assert total(p) == 121
  assert total([Grey(2); 3]) == 6
  if let Rgb(r, _, _) = p[1] { assert r == 20 } else { assert false }
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
global palette = [Grey(1), Rgb(20, 0, 0), Red]
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
test "a global array of enums" {
  assert level(palette[0]) + level(palette[1]) + level(palette[2]) == 21
  palette[2] = palette[1]
  assert level(palette[2]) == 20
}
```

A result holds an enum, alone and among others.

```ents
enum Found { Missing, At(i: u32) }
func find(a: [4]u8, x: u8) -> Found {
  if a[0] == x { return At(0) }
  if a[1] == x { return At(1) }
  if a[2] == x { return At(2) }
  if a[3] == x { return At(3) }
  return Missing
}
func both(a: [4]u8) -> (Found, Found) => (find(a, 1), find(a, 9))
func named(a: [4]u8) -> (first: Found, n: u32) {
  first = find(a, 1)
  n = 4
}
test "an enum as a result" {
  let a: [4]u8 = [5, 9, 1, 9]
  if let At(i) = find(a, 1) { assert i == 2 } else { assert false }
  if let At(i) = find(a, 7) { assert false }
  let (x, y) = both(a)
  if let At(i) = x { assert i == 2 } else { assert false }
  if let At(i) = y { assert i == 1 } else { assert false }
  let r = named(a)
  if let At(i) = r.first { assert i == 2 && r.n == 4 } else { assert false }
}
```

An exported function takes and gives an enum as its registers.

```ents
enum Found { Missing, At(i: u32) }
export func found(i: u32) -> Found => if i < 10 { At(i) } else { Missing }
export func index(f: Found) -> u32 => if let At(i) = f { i } else { 99 }
test "exported functions" { assert index(found(3)) == 3 && index(found(30)) == 99 }
```

```ents
enum Dir { North, East, South, West }
export global facing = East
export func face(d: Dir) { facing = d }
test "an exported global" {
  face(South)
  assert facing == South
}
```

The values of a variant are computed in the order they are written, whatever order the fields have.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
global calls: u32 = 0
func tick() -> u8 {
  calls = calls * 10 + 1
  return calls as u8
}
func tock() -> u8 {
  calls = calls * 10 + 2
  return 0
}
func code(c: Color) -> u32 => if let Rgb(r, g, b) = c { r as u32 << 16 | g as u32 << 8 | b as u32 } else { 0 }
test "the order of the values" {
  let c = Rgb(b: tick(), r: tock(), g: tick())
  assert calls == 121
  assert code(c) == 0x007901
  calls = 0
  let d = Rgb(tock(), tick(), tick())
  assert calls == 211
  assert code(d) == 0x0015d3
}
```

```ents
enum M { A(f: f32, w: i64, i: i32), B(x: f64) }
global calls: u32 = 0
func f() -> f32 {
  calls = calls * 10 + 1
  return 1.5
}
func w() -> i64 {
  calls = calls * 10 + 2
  return -2
}
func i() -> i32 {
  calls = calls * 10 + 3
  return -3
}
func sum(m: M) -> f64 => if let A(f, w, i) = m { f to f64 + w to f64 + i to f64 } else { 0.0 }
test "the order with slots of other types" {
  assert sum(A(i: i(), f: f(), w: w())) == -3.5
  assert calls == 312
  calls = 0
  assert sum(A(w: w(), i: i(), f: f())) == -3.5
  assert calls == 231
  calls = 0
  assert sum(A(f(), w(), i())) == -3.5
  assert calls == 123
}
```

A value computed whole (a call, an `if`) is put in the slots part by part.

```ents
type Pair = (a: f32, b: i64)
enum E { P(p: Pair), Q(n: i32, x: f64), R(n: i64) }
func pair(n: i32) -> Pair => Pair(n to f32 / 2.0, n as i64)
func mk(n: i32) -> E => P(pair(n))
func pick(c: bool) -> E => P(if c { pair(1) } else { Pair(8.0, 9) })
func both(n: i32) -> E => Q(x: n to f64 * 0.5, n: n + 1)
func sum(e: E) -> f64 => if let P(p) = e { p.a to f64 + p.b to f64 } elif let Q(n, x) = e { n to f64 + x } elif let R(n) = e { n to f64 }
test "a payload computed whole" {
  assert sum(mk(3)) == 4.5
  assert sum(pick(true)) == 1.5
  assert sum(pick(false)) == 17.0
  assert sum(both(4)) == 7.0
}
```

```ents
enum E { A(n: i32), B(w: i64), C(f: f32), D(x: f64) }
func one() -> i32 => -1
func half() -> f32 => 0.5
func a() -> E => A(one())
func c() -> E => C(half())
func ifs(t: bool) -> E => A(if t { one() } else { 5 })
func sum(e: E) -> f64 => if let A(n) = e { n to f64 } elif let B(w) = e { w to f64 } elif let C(f) = e { f to f64 } elif let D(x) = e { x }
test "one register computed whole" {
  assert sum(a()) == -1.0
  assert sum(c()) == 0.5
  assert sum(ifs(true)) == -1.0 && sum(ifs(false)) == 5.0
  assert sum(B(1 << 40)) == 1099511627776.0
  assert sum(D(-0.125)) == -0.125
}
```

An `if` gives an enum as its tag and slots, and so does a `do` that a `break` leaves.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
func pick(n: u32) -> Color {
  let c = if n == 0 { Red } elif n == 1 { Grey(11) } else { Rgb(n as u8, 0, 0) }
  return c
}
func again(n: u32) -> Color {
  let c: Color
  c = if n == 0 { Red } else { Grey(n as u8) }
  return c
}
test "an if that gives an enum" {
  assert level(pick(0)) == 0 && level(pick(1)) == 11 && level(pick(7)) == 7
  assert level(again(0)) == 0 && level(again(8)) == 8
}
```

An enum is passed to a function nested in another, and to one put in where it is called.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
inline func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
inline func grey(n: u8) -> Color => Grey(n)
inline func brighter(c: Color) -> Color {
  if let Grey(l) = c { return Grey(l + 1) }
  return c
}
test "inline functions" {
  assert level(grey(4)) == 4
  assert level(brighter(grey(4))) == 5
  assert level(brighter(Rgb(3, 0, 0))) == 3
  let c = brighter(brighter(Grey(0)))
  assert level(c) == 2
}
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func outer(n: u8) -> u32 {
  func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
  func mk(k: u8) -> Color => if k == 0 { Red } else { Grey(k) }
  return level(mk(n)) + level(Rgb(1, 1, 1))
}
test "nested functions" { assert outer(0) == 1 && outer(9) == 10 }
```

A nested function reads and writes an enum variable of the function around it.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func outer(n: u8) -> u32 {
  let c = Grey(n)
  func level() -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
  func paint() { c = Rgb(77, 0, 0) }
  let before = level()
  paint()
  return before * 100 + level()
}
test "a variable of the function around" { assert outer(5) == 577 }
```

A deferred call takes an enum.

```ents
enum Dir { North, East, South, West }
global last = North
func note(d: Dir) { last = d }
func go(d: Dir) -> Dir {
  defer note(d)
  return if d == North { South } else { North }
}
test "a deferred call" {
  assert go(East) == North
  assert last == East
}
```

## Variant patterns

`if let Variant(parts) = value` runs its branch where the value is that variant, with a name for each part of its payload. A part is a name or `_`, which names nothing.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8) }
func shade(color: Color) -> u8 {
  if let Rgb(r, g, b) = color {
    return max(r, max(g, b))
  } elif let Hsl(_, _, l) = color {
    return l
  } elif let Red = color {
    return 255
  }
  return 0
}
test "parts by position" {
  assert shade(Rgb(1, 9, 3)) == 9 && shade(Hsl(0, 0, 70)) == 70 && shade(Red) == 255 && shade(Grey(5)) == 0
}
```

The parts are given by position, each of them, or by the fields' names, any of them in any order: `l:` names the field `l` as `l`, and `l: lum` as `lum`.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8) }
func light(c: Color) -> u8 => if let Hsl(l:) = c { l } elif let Rgb(g:) = c { g } else { 0 }
func named(c: Color) -> u32 => if let Hsl(l: lum, h: hue) = c { hue as u32 * 1000 + lum as u32 } else { 0 }
func all(c: Color) -> u32 => if let Rgb(b:, r:, g:) = c { r as u32 * 100 + g as u32 * 10 + b as u32 } else { 0 }
func skip(c: Color) -> u8 => if let Hsl(h: _, s: sat, l: _) = c { sat } else { 0 }
test "parts by name" {
  assert light(Hsl(1, 2, 3)) == 3 && light(Rgb(4, 5, 6)) == 5 && light(Red) == 0
  assert named(Hsl(7, 8, 9)) == 7009
  assert all(Rgb(1, 2, 3)) == 123
  assert skip(Hsl(1, 2, 3)) == 2
}
```

A pattern with no parentheses tests the variant and names nothing, with or without a payload.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(b: u8) }
func kind(c: Color) -> u32 {
  if let Rgb = c { return 3 }
  if let Grey = c { return 2 }
  if let Red = c { return 1 }
  return 0
}
test "a variant alone" { assert kind(Rgb(1, 2, 3)) == 3 && kind(Grey(1)) == 2 && kind(Red) == 1 }
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(b: u8) }
func is_rgb(c: Color) -> bool => if let Rgb(_, _, _) = c { true } else { false }
func is_grey(c: Color) -> bool => if let Grey(_) = c { true } else { false }
test "every part skipped" { assert is_rgb(Rgb(1, 2, 3)) && !is_rgb(Red) && is_grey(Grey(0)) && !is_grey(Red) }
```

A name has the type of its field, and is seen in its branch only.

```ents
type Point = (x: i32, y: i32)
enum Shape { Dot, At(p: Point), Poly(pts: [3]Point, closed: bool), Scaled(k: f64, n: u64) }
func code(s: Shape) -> f64 {
  if let At(p) = s { return (p.x + p.y) to f64 }
  if let Poly(pts, closed) = s { return (pts[0].x + pts[1].x + pts[2].y) to f64 + if closed { 0.5 } else { 0.0 } }
  if let Scaled(k, n) = s { return k * n to f64 }
  return 0.0
}
test "the types of the names" {
  assert code(At(Point(1, 2))) == 3.0
  assert code(Poly([Point(1, 0), Point(2, 0), Point(0, 3)], true)) == 6.5
  assert code(Scaled(0.5, 8)) == 4.0
}
```

```ents
enum Found { Missing, At(i: u32) }
func f(x: Found) -> u32 {
  if let At(i) = x { return i }
  return i
}
```

```errors
unknown identifier 'i' — did you mean 'x'?
```

```ents
enum Found { Missing, At(i: u32) }
func f(x: Found) -> u32 {
  if let At(i) = x { return i } else { return i }
}
```

```errors
unknown identifier 'i' — did you mean 'x'?
```

```ents
enum Found { Missing, At(i: u32), Near(j: u32) }
func f(x: Found) -> u32 {
  if let At(i) = x { return i } elif let Near(j) = x { return i }
  return 0
}
```

```errors
unknown identifier 'i' — did you mean 'j'?
```

```ents
enum Found { Missing, At(i: u32) }
func f(x: Found) -> u32 => if let At(i) = x { i } else { 0 } + i
```

```errors
unknown identifier 'i' — did you mean 'x'?
```

A name is a variable: it is assigned, and the value taken apart stays as it was.

```ents
enum Found { Missing, At(i: u32) }
func f(x: Found) -> u32 {
  if let At(i) = x {
    i += 10
    i *= 2
    if let At(j) = x { return i + j }
  }
  return 0
}
test "a name assigned" { assert f(At(1)) == 23 && f(Missing) == 0 }
```

Two branches may give their names alike, and a name is free again after its branch.

```ents
enum E { A(n: u32), B(n: u32), C }
func f(e: E) -> u32 {
  if let A(n) = e { return n }
  elif let B(n) = e { return n * 2 }
  let n: u32 = 7
  return n
}
func g(e: E) -> u32 {
  if let A(n) = e { return n }
  if let B(n) = e { return n * 2 }
  return 0
}
test "the same name in two branches" {
  assert f(A(1)) == 1 && f(B(1)) == 2 && f(C) == 7
  assert g(A(3)) == 3 && g(B(3)) == 6 && g(C) == 0
}
```

The value taken apart is any value of an enum: a variable, a global, a field, an element, a call, a variant, an `if`.

```ents
enum Found { Missing, At(i: u32) }
type Held = (f: Found, n: u32)
global g = At(5)
global h = Held(At(6), 0)
func mk(i: u32) -> Found => if i == 0 { Missing } else { At(i) }
func local() -> u32 {
  let x = At(1)
  if let At(i) = x { return i }
  return 0
}
func of_global() -> u32 {
  if let At(i) = g { return i }
  return 0
}
func of_field(p: Held) -> u32 {
  if let At(i) = p.f { return i + p.n }
  return 0
}
func of_global_field() -> u32 {
  if let At(i) = h.f { return i }
  return 0
}
func of_element(a: [2]Found) -> u32 {
  if let At(i) = a[1] { return i }
  return 0
}
func of_tuple(t: (u32, Found)) -> u32 {
  if let At(i) = t.1 { return i + t.0 }
  return 0
}
func of_call(n: u32) -> u32 {
  if let At(i) = mk(n) { return i }
  return 0
}
func of_variant(n: u32) -> u32 {
  if let At(i) = At(n + 1) { return i }
  return 0
}
func of_if(c: bool) -> u32 {
  if let At(i) = if c { At(8) } else { Missing } { return i }
  return 0
}
func of_parens(x: Found) -> u32 {
  if let At(i) = (x) { return i }
  return 0
}
func of_typed(x: Found) -> u32 {
  if let At(i) = x:Found { return i }
  return 0
}
test "what is taken apart" {
  assert local() == 1 && of_global() == 5 && of_field(Held(At(2), 40)) == 42 && of_global_field() == 6
  assert of_element([Missing, At(3)]) == 3 && of_element([At(3), Missing]) == 0
  assert of_tuple((10, At(4))) == 14
  assert of_call(9) == 9 && of_call(0) == 0
  assert of_variant(9) == 10
  assert of_if(true) == 8 && of_if(false) == 0
  assert of_parens(At(11)) == 11 && of_typed(At(12)) == 12
}
```

A value that is no variable is computed once, before its tag is tested.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8) }
global tried: u32 = 0
func next() -> Color {
  tried += 1
  return Hsl(1, 2, 3)
}
func lazy(c: Color) -> u8 => if let Grey(b) = c { b } elif let Hsl(h:) = next() { h } else { 0 }
func twice() -> u32 {
  if let Hsl(h, s, l) = next() { return h as u32 + s as u32 + l as u32 }
  return 0
}
test "computed once" {
  assert lazy(Grey(4)) == 4 && tried == 0
  assert lazy(Red) == 1 && tried == 1
  assert twice() == 6 && tried == 2
}
```

```ents
enum M { A(i32), B(f64), C(f32, i64), D }
func mk(n: i32) -> M => if n == 0 { A(n - 5) } elif n == 1 { B(1.5) } elif n == 2 { C(2.5, 7) } else { D }
func num(n: i32) -> f64 {
  if let A(i) = mk(n) { return i to f64 }
  elif let B(x) = mk(n) { return x }
  elif let C(f, w) = mk(n) { return f to f64 + w to f64 }
  elif let D = mk(n) { return 100.0 }
  return -1.0
}
test "each branch computes its own value" {
  assert num(0) == -5.0 && num(1) == 1.5 && num(2) == 9.5 && num(3) == 100.0
}
```

```ents
enum Dir { North, East, South, West }
global turns: u32 = 0
func turn(d: Dir) -> Dir {
  turns += 1
  return if d == North { East } elif d == East { South } elif d == South { West } else { North }
}
func f(d: Dir) -> u32 {
  if let South = turn(turn(d)) { return 1 }
  return 0
}
test "a tag computed once" {
  assert f(North) == 1 && turns == 2
  assert f(East) == 0 && turns == 4
}
```

An `if let` has an `else` as any `if`, and `elif` branches of both kinds.

```ents
enum Found { Missing, At(i: u32) }
func f(c: bool, x: Found, y: Found) -> u32 {
  if c { return 1 }
  elif let At(i) = x { return i }
  elif let Missing = y { return 3 }
  elif x == y { return 4 }
  else { return 5 }
}
```

```errors
'==' cannot be applied to Found and Found: an enum with a payload is compared with if let
```

```ents
enum Found { Missing, At(i: u32) }
func f(c: bool, x: Found, y: Found) -> u32 {
  if c { return 1 }
  elif let At(i) = x { return i }
  elif let Missing = y { return 3 }
  elif !c { return 4 }
  else { return 5 }
}
func g(c: bool, x: Found) -> u32 => if let At(i) = x { i } elif c { 1 } else { 0 }
test "branches of both kinds" {
  assert f(true, At(9), Missing) == 1
  assert f(false, At(9), Missing) == 9
  assert f(false, Missing, Missing) == 3
  assert f(false, Missing, At(1)) == 4
  assert g(false, At(7)) == 7 && g(true, Missing) == 1 && g(false, Missing) == 0
}
```

An `if let` is a value where it has an `else`, and its branches agree as an `if`'s do.

```ents
enum Found { Missing, At(i: u32) }
func a(x: Found) -> u32 => if let At(i) = x { i } else { 0 }
func b(x: Found) -> u64 => if let At(i) = x { i as u64 } else { 1 << 40 }
func c(x: Found) -> f64 => if let At(i) = x { 0.5 } else { 2.0 }
func d(x: Found) -> Found => if let At(i) = x { At(i + 1) } else { x }
func e(x: Found) -> (u32, bool) => if let At(i) = x { (i, true) } else { (0, false) }
test "an if let as a value" {
  assert a(At(4)) == 4 && a(Missing) == 0
  assert b(At(4)) == 4 && b(Missing) == 1099511627776
  assert c(At(4)) == 0.5 && c(Missing) == 2.0
  assert a(d(At(4))) == 5 && a(d(Missing)) == 0
  assert e(At(4)).0 == 4 && e(At(4)).1 && !e(Missing).1
}
```

```ents
enum Found { Missing, At(i: u32) }
func a(x: Found) -> u32 => if let At(i) = x { i } else { true }
```

```errors
branches have different types: bool and u32 (cast one explicitly)
```

```ents
enum Found { Missing, At(i: u32) }
func a(x: Found) -> u8 => if let At(i) = x { i } else { 0 }
```

```errors
cannot assign u32 to u8
```

```ents
enum Found { Missing, At(i: f32) }
func a(x: Found) -> f64 => if let At(i) = x { i } else { 0.0 }
test "a name widens as a variable" { assert a(At(1.5)) == 1.5 }
```

## What a pattern is refused for

Each error of a pattern is reported where its branch starts, at the `if` or the `elif`.

A pattern names a variant of the value's enum.

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Grey(b: u8) }
func f(c: Color) -> u8 {
  if let North = c { return 1 }
  return 0
}
```

```errors
Color has no variant 'North': its variants are Red, Blue, Green, Rgb and Grey
```

```ents
enum Color { Red, Blue }
func f(c: Color) -> u8 {
  if let Purple(x) = c { return x }
  return 0
}
```

```errors
Color has no variant 'Purple': its variants are Red and Blue
```

```ents
enum One { Only }
func f(c: One) -> u8 {
  if let Other = c { return 1 }
  return 0
}
```

```errors
One has no variant 'Other': its variants are Only
```

```ents
enum Color { Red, Blue }
enum Dir { North, South }
func f(c: Color) -> u8 {
  if let North = c { return 1 }
  return 0
}
```

```errors
Color has no variant 'North': its variants are Red and Blue
```

```ents
enum Color { Red, Blue }
func f(c: Color) -> u8 {
  if let Color = c { return 1 }
  return 0
}
```

```errors
Color has no variant 'Color': its variants are Red and Blue
```

```ents
enum Color { Red, Blue }
type Point = (x: i32, y: i32)
func f(c: Color) -> u8 {
  if let Point(x, y) = c { return 1 }
  return 0
}
```

```errors
Color has no variant 'Point': its variants are Red and Blue
```

```ents
enum Color { Red, Blue }
func f(c: Color) -> u8 {
  if c == Red { return 2 }
  elif let Green = c { return 1 }
  return 0
}
```

```errors
Color has no variant 'Green': its variants are Red and Blue
```

The parts are all by position or all by name.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r, g:) = c { return r }
  return 0
}
```

```errors
a variant pattern takes its parts all by position or all by name
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r:, g, b) = c { return r }
  return 0
}
```

```errors
a variant pattern takes its parts all by position or all by name
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(_, g: x, _) = c { return x }
  return 0
}
```

```errors
a variant pattern takes its parts all by position or all by name
```

By position, each field has a part.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r, g) = c { return r }
  return 0
}
```

```errors
Rgb has 3 fields, but the pattern has 2: give each a name or _
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r) = c { return r }
  return 0
}
```

```errors
Rgb has 3 fields, but the pattern has 1: give each a name or _
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r, g, b, a) = c { return r }
  return 0
}
```

```errors
Rgb has 3 fields, but the pattern has 4: give each a name or _
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Grey(a, b) = c { return a }
  return 0
}
```

```errors
Grey has 1 field, but the pattern has 2: give each a name or _
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Grey(_, _, _) = c { return 1 }
  return 0
}
```

```errors
Grey has 1 field, but the pattern has 3: give each a name or _
```

A unit variant's pattern has no parentheses.

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Red(x) = c { return x }
  return 0
}
```

```errors
Red is a unit variant: its pattern is Red, without parentheses
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Red(_) = c { return 1 }
  return 0
}
```

```errors
Red is a unit variant: its pattern is Red, without parentheses
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Red(x: y) = c { return y }
  return 0
}
```

```errors
Red is a unit variant: its pattern is Red, without parentheses
```

By name, each part names a field of the variant, once.

```ents
enum Color { Red, Hsl(h: u8, s: u8, l: u8) }
func f(c: Color) -> u8 {
  if let Hsl(x: q) = c { return q }
  return 0
}
```

```errors
field 'x' not found in Hsl, whose fields are h, s and l
```

```ents
enum Color { Red, Hsl(h: u8, s: u8, l: u8) }
func f(c: Color) -> u8 {
  if let Hsl(x:) = c { return x }
  return 0
}
```

```errors
field 'x' not found in Hsl, whose fields are h, s and l
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Grey(level: x) = c { return x }
  return 0
}
```

```errors
field 'level' not found in Grey, whose only field is b
```

```ents
enum Color2 { Rgb2(r: u8, g: u8, b: u8), Grey2(u8) }
func f(c: Color2) -> u8 => if let Grey2(level: x) = c { x } else { 0 }
```

```errors
field 'level' not found in Grey2, whose fields have no names: give the parts by position
```

```ents
enum Json { Null, Pair(u32, at: u32) }
func f(j: Json) -> u32 => if let Pair(at:) = j { at } else { 0 }
test "a named field among fields with no names" { assert f(Pair(1, 2)) == 2 }
```

```ents
enum Json { Null, Pair(u32, at: u32) }
func f(j: Json) -> u32 => if let Pair(first: x) = j { x } else { 0 }
```

```errors
field 'first' not found in Pair, whose fields are _ and at
```

```ents
enum Color { Red, Hsl(h: u8, s: u8, l: u8) }
func f(c: Color) -> u8 {
  if let Hsl(h:, h:) = c { return h }
  return 0
}
```

```errors
Hsl: field 'h' is given twice
```

```ents
enum Color { Red, Hsl(h: u8, s: u8, l: u8) }
func f(c: Color) -> u8 {
  if let Hsl(h: a, s: b, h: d) = c { return a }
  return 0
}
```

```errors
Hsl: field 'h' is given twice
```

```ents
enum Color { Red, Hsl(h: u8, s: u8, l: u8) }
func f(c: Color) -> u8 {
  if let Hsl(h: _, h: _) = c { return 1 }
  return 0
}
```

```errors
Hsl: field 'h' is given twice
```

A pattern gives each name once.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r, r, _) = c { return r }
  return 0
}
```

```errors
'r' is already declared: an if let binding cannot reuse the name of another in its pattern (first declared at 3:14)
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(x, x, x) = c { return x }
  return 0
}
```

```errors
'x' is already declared: an if let binding cannot reuse the name of another in its pattern (first declared at 3:14)
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r: x, g: x) = c { return x }
  return 0
}
```

```errors
'x' is already declared: an if let binding cannot reuse the name of another in its pattern (first declared at 3:17)
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u8 {
  if let Rgb(r: g, g:) = c { return g }
  return 0
}
```

```errors
'g' is already declared: an if let binding cannot reuse the name of another in its pattern (first declared at 3:17)
```

A name of a pattern is not the name of a variable seen there: a parameter, a variable, a loop's variable, a name of an `if let` around it, a global, a def or a nested function.

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color, b: u8) -> u8 {
  if let Grey(b) = c { return b }
  return 0
}
```

```errors
'b' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 2:18)
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Grey(c) = c { return c }
  return 0
}
```

```errors
'c' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 2:8)
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  let t: u8 = 4
  if let Grey(t) = c { return t }
  return t
}
```

```errors
't' is already declared: an if let binding cannot reuse the name of a variable in scope (first declared at 3:7)
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u32 {
  for i in 3 {
    if let Grey(i) = c { return 1 }
  }
  return 0
}
```

```errors
'i' is already declared: an if let binding cannot reuse the name of a loop variable in scope (first declared at 3:7)
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color, d: Color) -> u8 {
  if let Grey(b) = c {
    if let Grey(b) = d { return b }
  }
  return 0
}
```

```errors
'b' is already declared: an if let binding cannot reuse the name of an if let binding in scope (first declared at 3:15)
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color, d: Color) -> u8 {
  while let Grey(b) = c {
    if let Grey(b) = d { return b }
    c = Red
  }
  return 0
}
```

```errors
'b' is already declared: an if let binding cannot reuse the name of a while let binding in scope (first declared at 3:18)
```

```ents
enum Color { Red, Grey(b: u8) }
global level: u8 = 0
func f(c: Color) -> u8 {
  if let Grey(level) = c { return level }
  return 0
}
```

```errors
'level' is already declared: an if let binding cannot reuse the name of a global (first declared at 2:8)
```

```ents
enum Color { Red, Grey(b: u8) }
def level = 3
func f(c: Color) -> u8 {
  if let Grey(level) = c { return level }
  return 0
}
```

```errors
'level' is already declared: an if let binding cannot reuse the name of a def (first declared at 2:5)
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  func level() -> u8 => 1
  if let Grey(level) = c { return level }
  return level()
}
```

```errors
'level' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 3:8)
```

A function of the module is no variable, and a name of a pattern may be its name.

```ents
enum Color { Red, Grey(b: u8) }
func level() -> u8 => 1
func f(c: Color) -> u8 {
  if let Grey(level) = c { return level }
  return level()
}
func g(c: Color) -> u8 {
  if let Grey(g) = c { return g }
  return 0
}
test "the name of a function" { assert f(Grey(7)) == 7 && f(Red) == 1 && g(Grey(8)) == 8 }
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color, r: u8, g: u8) -> u8 {
  if let Rgb(r, g, b) = c { return b }
  return 0
}
```

```errors
'r' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 2:18)
'g' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 2:25)
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color, r: u8) -> u8 {
  if let Rgb(r:, g: r) = c { return r }
  return 0
}
```

```errors
'r' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 2:18)
```

A variable declared after the branch may take the name, and so may one of a block that has ended.

```ents
enum Dir { North, South }
enum Color { Red, Grey(b: u8) }
func f(c: Color, d: Dir) -> u8 {
  if d == North { let t: u8 = 1 }
  if let Grey(t) = c { return t }
  let t: u8 = 9
  return t
}
test "a name free again" { assert f(Grey(3), North) == 3 && f(Red, South) == 9 }
```

A variable of the branch does not take the name of one of the pattern's.

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let Grey(b) = c {
    let b: u8 = 1
    return b
  }
  return 0
}
```

```errors
'b' is already declared in this scope (first declared at 3:15)
```

Only an enum is taken apart with a variant pattern.

```ents
func f(x: u32) -> i32 => if let Foo = x { 1 } else { 2 }
```

```errors
cannot take u32 apart with the variant pattern Foo: only an enum has variants
```

```ents
func f(x: u32) -> i32 => if let Foo(a, b) = x { 1 } else { 2 }
```

```errors
cannot take u32 apart with the variant pattern Foo: only an enum has variants
```

```ents
enum Color { Red, Grey(b: u8) }
func f(x: bool) -> i32 => if let Red = x { 1 } else { 2 }
```

```errors
cannot take bool apart with the variant pattern Red: only an enum has variants
```

```ents
enum Color { Red, Grey(b: u8) }
type Held = (c: Color)
func f(x: Held) -> i32 => if let Grey(b) = x { 1 } else { 2 }
```

```errors
cannot take Held apart with the variant pattern Grey: only an enum has variants
```

```ents
enum Color { Red, Grey(b: u8) }
func f(x: [2]Color) -> i32 => if let Grey(b) = x { 1 } else { 2 }
```

```errors
cannot take [2]Color apart with the variant pattern Grey: only an enum has variants
```

```ents
enum Color { Red, Grey(b: u8) }
func f() -> i32 => if let Grey(b) = 5 { 1 } else { 2 }
```

```errors
cannot take int(5) apart with the variant pattern Grey: only an enum has variants
```

```ents
enum Color { Red, Grey(b: u8) }
func f(x: f64) -> i32 {
  if let Grey(b) = x { return b as i32 }
  return 0
}
```

```errors
cannot take f64 apart with the variant pattern Grey: only an enum has variants
```

A struct is not taken apart by an `if let`, which would compare nothing: a `let` does it.

```ents
type Point = (x: i32, y: i32)
func f(p: Point) -> i32 {
  if let Point(x, y) = p { return x }
  return 0
}
```

```errors
if let cannot compare a struct pattern yet: take it apart with let (x, y) = p
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point) -> i32 {
  if let Point(x: a, y: _) = p { return a }
  return 0
}
```

```errors
if let cannot compare a struct pattern yet: take it apart with let (x:, y:) = p
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point) -> i32 {
  if let Point(_, y) = p { return y }
  return 0
}
```

```errors
if let cannot compare a struct pattern yet: take it apart with let (_0, y) = p
```

```ents
type Point = (x: i32, y: i32)
func mk() -> Point => Point(1, 2)
func f() -> i32 {
  if let Point(x, y) = mk() { return x }
  return 0
}
```

```errors
if let cannot compare a struct pattern yet: take it apart with let (x, y) = mk()
```

```ents
type Point = (x: i32, y: i32)
type Line = (a: Point, b: Point)
func f(l: Line) -> i32 {
  while let Point(x, y) = l.a { return x }
  return 0
}
```

```errors
if let cannot compare a struct pattern yet: take it apart with let (x, y) = l.a
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point) -> i32 {
  if let Point = p { return 1 }
  return 0
}
```

```errors
cannot take Point apart with the variant pattern Point: only an enum has variants
```

```ents
type Point = (x: i32, y: i32)
func f(n: u32) -> i32 {
  if let Point(x, y) = n { return x }
  return 0
}
```

```errors
if let cannot compare a struct pattern yet: take it apart with let (x, y) = n
```

A name alone takes no enum apart: the pattern is a variant's.

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let x = c { return 1 }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c
```

```ents
enum Color { Red, Grey(b: u8) }
func mk() -> Color => Red
func f() -> u8 {
  if let x = mk() { return 1 }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = ...
```

```ents
enum Color { Rgb(r: u8, g: u8, b: u8), Grey(b: u8) }
type Held = (c: Color)
func f(h: Held) -> u8 {
  if let x = h.c { return 1 }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Rgb = ...
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color) -> u8 {
  if let _ = c { return 1 }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c
```

```ents
enum Color { Red, Grey(b: u8) }
func f(c: Color, d: bool) -> u8 {
  if d { return 2 }
  elif let x = c { return 1 }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c
```

```ents
func f(n: u32) -> u32 {
  if let m = n { return m }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index
```

```ents
func f(n: u32, c: bool) -> u32 => if c { 1 } elif let m = n { m } else { 0 }
```

```errors
if let requires an optional expression or bounds-checked index
```

A refused pattern still declares its names, so nothing more is said of them.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u32 {
  if let Rgb(r, g) = c { return r as u32 + g as u32 }
  return 0
}
```

```errors
Rgb has 3 fields, but the pattern has 2: give each a name or _
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u32 {
  if let Purple(p, q) = c { return p + q }
  return 0
}
```

```errors
Color has no variant 'Purple': its variants are Red and Rgb
```

```ents
func f(c: u32) -> u32 {
  if let Purple(p, q) = c { return p + q }
  return 0
}
```

```errors
cannot take u32 apart with the variant pattern Purple: only an enum has variants
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f(c: Color) -> u32 {
  if let x = c { return x + 1 }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c
'+' cannot be applied to Color and int(1)
```

A value that is refused says its own error, and the pattern nothing more.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> u32 {
  if let Rgb(r, g, b) = missing { return r as u32 }
  return 0
}
```

```errors
unknown identifier 'missing'
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> u32 {
  if let Rgb(r, g, b) = Rgb(1, 2) { return r as u32 }
  return 0
}
```

```errors
Rgb expects 3 fields, got 2: no value for b
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8) }
func f() -> u32 {
  if let Rgb(r, g, b) = Red + 1 { return r as u32 }
  return 0
}
```

```errors
'+' cannot be applied to Color and int(1)
```

## Positions, then names, in a set

A variant's arguments, and a struct it holds, may give their first fields by position and the rest by name. As an element of an array or a branch of an `if` they meet their fields the same way as in a `let`.

```ents
type Pair = (x: u32, y: u32)
enum Shape { Dot, Boxed(Pair), Sized(x: u32, y: u32) }

export func pick(c: bool, n: u32) -> u32 {
  let pairs: [2]Pair = [(n, y: 2), (x: 1, y: n)]
  let shapes: [2]Shape = [Boxed((n, y: 2)), Sized(n, y: 2)]
  let e = if c { Boxed((n, y: 7)) } else { Sized(n, y: 9) }
  let w = if let Boxed(p) = e { p.y } elif let Sized(x, y) = e { y } else { 0 }
  let first = if let Boxed(p) = shapes[0] { p.x } else { 0 }
  return w + pairs[0].y + first
}

test "positions then names" {
  assert pick(true, 1) == 10 && pick(false, 1) == 12
}
```

A part by position is the field at its place, so a name written before it for that field is given twice, in a set too.

```ents
type Pair = (x: u32, y: u32)
enum Shape { Dot, Boxed(Pair), Sized(x: u32, y: u32) }
func f(c: bool, n: u32) -> Shape {
  let a = [Sized(y: 1, n), Dot]
  return if c { Boxed((y: 1, n)) } else { Dot }
}
```

```errors
Sized: field 'y' is given twice
Pair: field 'y' is given twice
```

## Chains that name every variant

A chain of `if let` and `elif let` branches over one variable, with no `else`, that names every variant of its enum runs one of its branches. It is a value as an `if` with an `else` is.

```ents
enum Dir { North, East, South, West }
func code(d: Dir) -> u32 => if let North = d { 1 } elif let East = d { 2 } elif let South = d { 3 } elif let West = d { 4 }
test "every variant named" { assert code(North) == 1 && code(East) == 2 && code(South) == 3 && code(West) == 4 }
```

```ents
enum Color { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8) }
func level(c: Color) -> u8 => if let Grey(b) = c { b } elif let Rgb(r:) = c { r } elif let Red = c { 255 } elif let Blue = c { 0 } elif let Green = c { 0 } elif let Hsl(l:) = c { l }
func light(c: Color) -> u8 {
  if let Rgb(r:, g:, b:) = c { return max(r, max(g, b)) }
  elif let Hsl(l:) = c { return l }
  elif let Grey(b) = c { return b }
  elif let Red = c { return 128 }
  elif let Blue = c { return 128 }
  elif let Green = c { return 128 }
}
test "in any order" {
  assert level(Hsl(0, 0, 9)) == 9 && level(Red) == 255 && level(Grey(4)) == 4 && level(Rgb(3, 2, 1)) == 3
  assert light(Blue) == 128 && light(Rgb(10, 200, 30)) == 200 && light(Hsl(0, 0, 77)) == 77 && light(Grey(1)) == 1
}
```

A function that ends with such a chain returns in each branch, or gives each branch's value.

```ents
enum Dir { North, East, South, West }
func turn(d: Dir) -> Dir {
  if let North = d { return East }
  elif let East = d { return South }
  elif let South = d { return West }
  elif let West = d { return North }
}
func name(d: Dir) -> u8 {
  let n: u8
  if let North = d { n = 'N' }
  elif let East = d { n = 'E' }
  elif let South = d { n = 'S' }
  elif let West = d { n = 'W' }
  return n
}
test "returns and assignments in each branch" {
  assert turn(North) == East && turn(West) == North
  assert name(North) == 'N' && name(South) == 'S'
}
```

```ents
enum Dir { North, East, South, West }
func name(d: Dir) -> u8 {
  let n: u8
  if let North = d { n = 'N' }
  elif let East = d { n = 'E' }
  elif let South = d { n = 'S' }
  return n
}
```

```errors
'n' may be unassigned here: assign it on every path before reading it
```

```ents
enum Dir { North, East, South, West }
func name(d: Dir) -> u8 {
  let n: u8
  if let North = d { n = 'N' }
  elif let East = d { n = 'E' }
  elif let South = d { }
  elif let West = d { n = 'W' }
  return n
}
```

```errors
'n' may be unassigned here: assign it on every path before reading it
```

The chain is a value wherever a value stands.

```ents
enum Dir { North, East, South, West }
func add(a: u32, b: u32) -> u32 => a + b
func f(d: Dir) -> u32 {
  let n: u32 = if let North = d { 1 } elif let East = d { 2 } elif let South = d { 3 } elif let West = d { 4 }
  let m: u64 = if let North = d { 10 } elif let East = d { 20 } elif let South = d { 30 } elif let West = d { 40 }
  n += add(if let North = d { 100 } elif let East = d { 200 } elif let South = d { 300 } elif let West = d { 400 }, 0)
  return n + m to u32
}
test "a chain as a value" { assert f(North) == 111 && f(West) == 444 }
```

```ents
enum Dir { North, East, South, West }
func back(d: Dir) -> Dir => if let North = d { South } elif let East = d { West } elif let South = d { North } elif let West = d { East }
func pair(d: Dir) -> (Dir, u32) => if let North = d { (d, 1) } elif let East = d { (d, 2) } elif let South = d { (d, 3) } elif let West = d { (d, 4) }
test "a chain that gives an enum and a tuple" {
  assert back(back(East)) == East && back(North) == South
  assert pair(South).0 == South && pair(South).1 == 3
}
```

A chain over a variable in parentheses is a chain over the variable.

```ents
enum Dir { North, South }
func f(d: Dir) -> u32 => if let North = (d) { 1 } elif let South = ((d)) { 2 }
test "parentheses" { assert f(North) == 1 && f(South) == 2 }
```

A chain over a global is one too.

```ents
enum Dir { North, East, South }
global facing = East
func f() -> u32 => if let North = facing { 1 } elif let East = facing { 2 } elif let South = facing { 3 }
test "a chain over a global" { assert f() == 2 }
```

An enum of two variants is tested once: the last branch is the other variant.

```ents
enum Found { Missing, At(i: u32) }
func a(f: Found) -> u32 => if let At(i) = f { i } elif let Missing = f { 99 }
func b(f: Found) -> u32 => if let Missing = f { 99 } elif let At(i) = f { i }
func c(f: Found) -> u32 => if let At(i) = f { i } else { 99 }
func d(f: Found) -> u32 => if let Missing = f { 99 } else { 0 }
test "two variants" {
  assert a(At(3)) == 3 && a(Missing) == 99
  assert b(At(3)) == 3 && b(Missing) == 99
  assert c(At(3)) == 3 && c(Missing) == 99
  assert d(At(3)) == 0 && d(Missing) == 99
}
```

```ents
enum Bit { Off, On }
func flip(b: Bit) -> Bit => if let Off = b { On } elif let On = b { Off }
func num(b: Bit) -> u32 {
  if let On = b { return 1 } elif let Off = b { return 0 }
}
test "two unit variants" { assert flip(Off) == On && flip(On) == Off && num(On) == 1 && num(flip(On)) == 0 }
```

An enum of one variant is named by one branch.

```ents
enum Box { Full(n: u32) }
func open(b: Box) -> u32 => if let Full(n) = b { n }
func open2(b: Box) -> u32 {
  if let Full(n) = b { return n }
}
test "one variant" { assert open(Full(5)) == 5 && open2(Full(6)) == 6 }
```

A branch that names a variant an earlier branch took never runs; the chain still names every variant.

```ents
enum Dir { North, East, South }
func f(d: Dir) -> u32 => if let North = d { 1 } elif let North = d { 9 } elif let East = d { 2 } elif let South = d { 3 }
func g(d: Dir) -> u32 => if let North = d { 1 } elif let East = d { 2 } elif let South = d { 3 } elif let East = d { 9 }
test "a variant named again" { assert f(North) == 1 && f(South) == 3 && g(East) == 2 && g(South) == 3 }
```

```ents
enum Bit { Off, On }
func f(b: Bit) -> u32 => if let Off = b { 1 } elif let Off = b { 2 } elif let On = b { 3 }
func g(b: Bit) -> u32 => if let Off = b { 1 } elif let On = b { 2 } elif let On = b { 3 }
func h(b: Bit) -> u32 => if let Off = b { 1 } elif let On = b { 2 } elif let Off = b { 3 }
test "two variants, one named again" {
  assert f(Off) == 1 && f(On) == 3
  assert g(Off) == 1 && g(On) == 2
  assert h(Off) == 1 && h(On) == 2
}
```

A chain that leaves a variant out has no value where none of its branches runs.

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8, b: u8) }
func missing(c: Color) -> i32 => if let Red = c { 1 } elif let Blue = c { 2 }
```

```errors
this if has a value only where one of its branches runs, and it takes no 'Rgb': add an elif let for it, or an else
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u32 => if let North = d { 1 } elif let South = d { 3 }
```

```errors
this if has a value only where one of its branches runs, and it takes no 'East', 'West': add an elif let for each, or an else
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u32 => if let West = d { 1 }
```

```errors
this if has a value only where one of its branches runs, and it takes no 'North', 'East', 'South': add an elif let for each, or an else
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> i32 {
  let n = if let North = d { 1 } elif let South = d { 3 } elif let West = d { 4 }
  return n
}
```

```errors
this if has a value only where one of its branches runs, and it takes no 'East': add an elif let for it, or an else
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u32 {
  let n: u32 = if let North = d { 1 } elif let North = d { 3 } elif let West = d { 4 }
  return n
}
```

```errors
this if has a value only where one of its branches runs, and it takes no 'East', 'South': add an elif let for each, or an else
```

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> bool => if let North = d { true } elif let South = d { 3 }
```

```errors
this if has a value only where one of its branches runs, and it takes no 'East', 'West': add an elif let for each, or an else
branches have different types: bool and int(3) (cast one explicitly)
```

As a statement it goes on after its branches.

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u32 {
  let n: u32 = 0
  if let North = d { n = 1 } elif let South = d { n = 3 }
  return n
}
test "a chain that leaves variants out" { assert f(North) == 1 && f(East) == 0 && f(South) == 3 }
```

A function does not end with it.

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8, b: u8) }
func ends(c: Color) -> u8 {
  if let Red = c { return 1 } elif let Blue = c { return 2 }
}
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

Branches over a field, an element or a call are no chain: each tests its own value, and with no `else` they give none.

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8, b: u8) }
type Held = (c: Color)
func field(h: Held) -> u8 => if let Red = h.c { 1 } elif let Blue = h.c { 2 } elif let Rgb = h.c { 3 }
```

```errors
cannot assign () to u8
```

```ents
enum Bit { Off, On }
func f(b: [2]Bit) -> u8 => if let Off = b[0] { 1 } elif let On = b[0] { 2 }
```

```errors
cannot assign () to u8
```

```ents
enum Bit { Off, On }
func mk() -> Bit => On
func f() -> u8 => if let Off = mk() { 1 } elif let On = mk() { 2 }
```

```errors
cannot assign () to u8
```

```ents
enum Bit { Off, On }
func f(a: Bit, b: Bit) -> u8 => if let Off = a { 1 } elif let On = b { 2 }
```

```errors
cannot assign () to u8
```

```ents
enum Bit { Off, On }
func f(a: Bit, c: bool) -> u8 => if let Off = a { 1 } elif c { 3 } elif let On = a { 2 }
```

```errors
cannot assign () to u8
```

```ents
enum Bit { Off, On }
func f(a: Bit) -> u8 {
  if let Off = a { return 1 }
  if let On = a { return 2 }
}
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8, b: u8) }
type Held = (c: Color)
func field(h: Held) -> u8 {
  let c = h.c
  return if let Red = c { 1 } elif let Blue = c { 2 } elif let Rgb = c { 3 }
}
test "a field copied to a variable" { assert field(Held(Blue)) == 2 && field(Held(Rgb(0, 0, 0))) == 3 }
```

With an `else` every value is taken, whatever the branches name.

```ents
enum Dir { North, East, South, West }
func f(d: Dir) -> u32 => if let North = d { 1 } elif let East = d { 2 } else { 0 }
func g(d: Dir) -> u32 => if let North = d { 1 } elif let East = d { 2 } elif let South = d { 3 } elif let West = d { 4 } else { 5 }
test "an else" {
  assert f(North) == 1 && f(East) == 2 && f(South) == 0 && f(West) == 0
  assert g(North) == 1 && g(West) == 4
}
```

A chain at the end of a branch joins the branches around it: its branches are theirs.

```ents
enum Dir { North, South }
enum Bit { Off, On }
func f(d: Dir, b: Bit) -> u32 =>
  if let North = d {
    if let Off = b { 1 } elif let On = b { 2 }
  } elif let South = d {
    if let Off = b { 3 } elif let On = b { 4 }
  }
func g(c: bool, b: Bit) -> u32 => if c { if let Off = b { 1 } elif let On = b { 2 } } else { 0 }
test "chains in branches" {
  assert f(North, Off) == 1 && f(North, On) == 2 && f(South, Off) == 3 && f(South, On) == 4
  assert g(true, On) == 2 && g(false, On) == 0
}
```

```ents
enum Dir { North, South }
enum Bit { Off, On }
func f(d: Dir, b: Bit) -> u32 {
  if let North = d {
    if let Off = b { return 1 } elif let On = b { return 2 }
  } elif let South = d {
    if let Off = b { return 3 } elif let On = b { return 4 }
  }
}
test "chains of returns in branches" { assert f(North, On) == 2 && f(South, Off) == 3 }
```

```ents
enum Dir { North, South }
enum Bit { Off, On }
func f(d: Dir, b: Bit) -> u32 =>
  if let North = d {
    if let Off = b { 1 }
  } elif let South = d { 3 }
```

```errors
this if has a value only where one of its branches runs, and it takes no 'On': add an elif let for it, or an else
```

Assigning the variable in a branch changes nothing of the chain: the tag was tested before.

```ents
enum Dir { North, South }
func f(d: Dir) -> u32 {
  let n: u32
  if let North = d {
    d = South
    n = 1
  } elif let South = d {
    d = North
    n = 2
  }
  return n + if let North = d { 10 } elif let South = d { 20 }
}
test "the variable assigned in a branch" { assert f(North) == 21 && f(South) == 12 }
```

A chain in a loop leaves the loop and goes on as any `if`.

```ents
enum Op { Push(n: u32), Add, Halt }
func run(code: [5]Op) -> u32 {
  let (a, b): (u32, u32) = (0, 0)
  for i in 5 {
    let op = if i == 0 { code[0] } elif i == 1 { code[1] } elif i == 2 { code[2] } elif i == 3 { code[3] } else { code[4] }
    if let Push(n) = op {
      a = b
      b = n
    } elif let Add = op {
      b = a + b
    } elif let Halt = op {
      break
    }
  }
  return b
}
test "a small machine" {
  assert run([Push(2), Push(3), Add, Halt, Push(100)]) == 5
  assert run([Push(2), Halt, Add, Halt, Halt]) == 2
}
```

## while let

`while let` runs its body as long as the value is the variant, with the names of its parts, and computes the value again before each pass.

```ents
enum Step { Go(n: u32), Stop }
func count(from: u32) -> u32 {
  let s = Go(from)
  let total: u32 = 0
  while let Go(n) = s {
    total += n
    s = if n == 0 { Stop } else { Go(n - 1) }
  }
  return total
}
test "a loop over a variant" { assert count(4) == 10 && count(0) == 0 }
```

```ents
enum Step { Go(n: u32), Stop }
global left: u32 = 3
func next() -> Step {
  if left == 0 { return Stop }
  left -= 1
  return Go(left)
}
func drain() -> u32 {
  let sum: u32 = 100
  while let Go(n) = next() { sum += n }
  return sum
}
test "a value computed each pass" { assert drain() == 103 && left == 0 }
```

```ents
enum Bit { Off, On }
func f(n: u32) -> u32 {
  let b = On
  let k: u32 = 0
  while let On = b {
    k += 1
    if k == n { b = Off }
  }
  return k
}
test "a unit variant" { assert f(3) == 3 }
```

A `break` and a `continue` in its body are the loop's.

```ents
enum Step { Go(n: u32), Stop }
func f(from: u32) -> u32 {
  let s = Go(from)
  let total: u32 = 0
  while let Go(n) = s {
    s = if n == 0 { Stop } else { Go(n - 1) }
    continue when n % 2 == 1
    break when n == 2
    total += n
  }
  return total
}
test "break and continue" { assert f(7) == 10 && f(1) == 0 }
```

Its errors are an `if let`'s, said of a `while let` and reported at its `let`.

```ents
enum Step { Go(n: u32), Stop }
func f(s: Step) {
  while let Run(n) = s { }
}
```

```errors
Step has no variant 'Run': its variants are Go and Stop
```

```ents
enum Step { Go(n: u32), Stop }
func f(s: Step) {
  while let Go(n, m) = s { }
}
```

```errors
Go has 1 field, but the pattern has 2: give each a name or _
```

```ents
enum Step { Go(n: u32), Stop }
func f(s: Step) {
  while let Stop(n) = s { }
}
```

```errors
Stop is a unit variant: its pattern is Stop, without parentheses
```

```ents
enum Step { Go(n: u32), Stop }
func f(s: Step) {
  while let Go(s) = s { }
}
```

```errors
's' is already declared: a while let binding cannot reuse the name of a parameter (first declared at 2:8)
```

```ents
enum Step { Go(n: u32), Stop }
func f(s: Step) {
  while let x = s { }
}
```

```errors
while let requires an optional expression or bounds-checked index: Step is an enum, taken apart with a variant pattern, while let Go = s
```

```ents
func f(s: u32) {
  while let Go(n) = s { }
}
```

```errors
cannot take u32 apart with the variant pattern Go: only an enum has variants
```

```ents
func f(s: u32) {
  while let x = s { }
}
```

```errors
while let requires an optional expression or bounds-checked index
```

```ents
enum Step { Go(n: u32, m: u32), Stop }
func f(s: Step) {
  while let Go(n, n) = s { }
}
```

```errors
'n' is already declared: a while let binding cannot reuse the name of another in its pattern (first declared at 3:16)
```

```ents
enum Step { Go(n: u32), Stop }
func f(s: Step) -> u32 {
  while let Go(n) = s { s = Stop }
  return n
}
```

```errors
unknown identifier 'n' — did you mean 's'?
```

## More places an enum stands

A function is called as a method of an enum, as of any value.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
func dim(c: Color, by: u8) -> Color => if let Grey(l) = c { Grey(l / by) } else { c }
test "method calls" {
  let c = Grey(8)
  assert c.level() == 8
  assert c.dim(2).level() == 4
  assert Grey(9).dim(3).level() == 3
  assert Rgb(7, 0, 0).level() == 7
}
```

A function calls itself with an enum.

```ents
enum Step { Go(n: u32, acc: u32), Stop(acc: u32) }
func run(s: Step) -> u32 => if let Go(n, acc) = s { run(if n == 0 { Stop(acc) } else { Go(n - 1, acc + n) }) } elif let Stop(acc) = s { acc }
test "recursion" { assert run(Go(4, 0)) == 10 && run(Stop(3)) == 3 }
```

A `let` pattern takes a tuple of enums apart, and an assignment gives several at once.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
func two() -> (Color, Color) => (Grey(1), Rgb(2, 0, 0))
test "patterns of a let" {
  let (a, b) = two()
  assert level(a) == 1 && level(b) == 2
  let (c, n) = (Grey(5), 6:u32)
  assert level(c) + n == 11
  (a, b) = (Red, a)
  assert level(a) == 0 && level(b) == 1
  let (_, d) = two()
  assert level(d) == 2
}
```

A field that is an enum of unit variants is compared where it lies.

```ents
enum Dir { North, East, South, West }
type Ship = (at: (i32, i32), facing: Dir)
global home = Ship((0, 0), North)
func ahead(s: Ship) -> (i32, i32) {
  if s.facing == North { return (s.at.0, s.at.1 - 1) }
  if s.facing == South { return (s.at.0, s.at.1 + 1) }
  return if s.facing == East { (s.at.0 + 1, s.at.1) } else { (s.at.0 - 1, s.at.1) }
}
test "a field compared" {
  assert ahead(Ship((5, 5), North)).1 == 4
  assert ahead(Ship((5, 5), West)).0 == 4
  assert home.facing == North && home.facing != East
  home.facing = East
  assert ahead(home).0 == 1
}
```

An element of an array of enums is picked by a constant.

```ents
enum Dir { North, East, South, West }
func f(a: [3]Dir, i: u32) -> Dir => a[i]
```

```errors
dynamic index on value type [3]Dir — use a pointer or slice for dynamic access
```

```ents
enum Dir { North, East, South, West }
func f(a: [3]Dir) -> Dir => a[3]
```

```errors
index 3 out of bounds for [3]Dir
```

An enum of enums in an array in an enum is still its registers.

```ents
enum Dir { North, East, South, West }
enum Path { Empty, Two(steps: [2]Dir), Three(steps: [3]Dir, back: bool) }
func last(p: Path) -> Dir => if let Two(s) = p { s[1] } elif let Three(s, back) = p { if back { s[0] } else { s[2] } } elif let Empty = p { North }
test "an array of enums in a payload" {
  assert last(Two([East, South])) == South
  assert last(Three([East, South, West], false)) == West
  assert last(Three([East, South, West], true)) == East
  assert last(Empty) == North
}
```

A value taken apart that is itself made out of order is computed whole first.

```ents
enum M { A(f: f32, w: i64, i: i32), B(x: f64) }
func f(n: i32) -> f64 {
  if let A(f, w, i) = A(i: n, f: 1.5, w: 2) { return f to f64 + w to f64 + i to f64 }
  return 0.0
}
func g(x: f64) -> f64 {
  if let B(y) = B(x * 2.0) { return y }
  return 0.0
}
func h(c: bool, x: f64) -> f64 {
  if let B(y) = if c { B(x) } else { A(1.0, 2, 3) } { return y }
  elif let A(f, w, i) = if c { B(x) } else { A(i: 3, w: 2, f: 1.0) } { return f to f64 + w to f64 + i to f64 }
  return 0.0
}
test "a made value taken apart" {
  assert f(3) == 6.5
  assert g(0.25) == 0.5
  assert h(true, 9.0) == 9.0 && h(false, 9.0) == 6.0
}
```

A function put in where it is called takes a value apart in its body, and keeps what it computes in locals of its own.

```ents
enum Found { Missing, At(i: u32) }
func find(n: u32) -> Found => if n > 10 { Missing } else { At(n * 2) }
inline func twice(n: u32) -> u32 {
  if let At(i) = find(n) { return i }
  return 0
}
inline func either(a: Found, b: Found) -> u32 => if let At(i) = a { i } elif let At(j) = b { j } else { 99 }
test "an if let in a body put in" {
  assert twice(3) == 6 && twice(11) == 0
  assert twice(1) + twice(2) == 6
  assert either(find(1), find(2)) == 2
  assert either(find(20), find(2)) == 4
  assert either(Missing, find(30)) == 99
}
```

```ents
enum Dir { North, East, South, West }
inline func turn(d: Dir) -> Dir => if let North = d { East } elif let East = d { South } elif let South = d { West } elif let West = d { North }
func spin(d: Dir, n: u32) -> Dir {
  for i in n { d = turn(d) }
  return d
}
test "a chain in a body put in" { assert spin(North, 2) == South && spin(West, 5) == North && turn(turn(East)) == West }
```

A nested function takes apart a variable of the function around it.

```ents
enum Found { Missing, At(i: u32) }
func outer(n: u32) -> u32 {
  let f = if n == 0 { Missing } else { At(n) }
  func index() -> u32 => if let At(i) = f { i } elif let Missing = f { 0 }
  func bump() {
    if let At(i) = f { f = At(i + 1) }
  }
  bump()
  bump()
  return index()
}
test "a variable of the function around, taken apart" { assert outer(5) == 7 && outer(0) == 0 }
```

A loop takes apart what it changes.

```ents
enum Dir { North, East, South, West }
global facing = North
func spin(n: u32) -> u32 {
  let quarter: u32 = 0
  for i in n {
    if let North = facing { facing = East }
    elif let East = facing { facing = South }
    elif let South = facing { facing = West }
    elif let West = facing {
      facing = North
      quarter += 1
    }
  }
  return quarter
}
test "a global in a chain in a loop" { assert spin(9) == 2 && facing == East }
```

```ents
enum Step { Go(n: u32), Stop }
global left: u32 = 5
func next() -> Step {
  if left == 0 { return Stop }
  left -= 1
  return Go(left)
}
func f() -> u32 {
  let total: u32 = 0
  while let Go(n) = next() {
    continue when n == 3
    if let Go(m) = next() { total += m * 10 } else { break }
    total += n
  }
  return total
}
test "a while let with an if let in it" { assert f() == 46 }
```

A deferred call runs after a chain's branch returns.

```ents
enum Dir { North, South }
global log: u32 = 0
func note(n: u32) { log = log * 10 + n }
func f(d: Dir) -> u32 {
  defer note(9)
  if let North = d {
    defer note(1)
    return 1
  } elif let South = d {
    defer note(2)
    return 2
  }
}
test "deferred calls" {
  assert f(North) == 1 && log == 19
  assert f(South) == 2 && log == 1929
}
```

A constant is a number or a bool: a comparison of variants is computed where it runs.

```ents
enum Dir { North, South }
global same: bool = North == North
```

```errors
global initializer must be a compile-time constant
```

```ents
enum Dir { North, South }
def same = North == South
```

```errors
def value must be a compile-time constant
```

```ents
enum Dir { North, South }
func f() -> u32 => if North == South { 1 } else { 2 }
test "variants compared" { assert f() == 2 }
```

A global takes a value.

```ents
enum Dir { North, South }
global facing: Dir
```

```errors
a global takes a value: global facing: Dir = North (it may leave it out only if no value of its type can be written without an address)
```

A chain is written as `if`s in `else`s, however many branches it has.

```ents
enum E { V0(n: u32), V1(n: u32), V2(n: u32), V3(n: u32), V4(n: u32), V5(n: u32), V6(n: u32), V7(n: u32), V8(n: u32), V9(n: u32), V10(n: u32), V11(n: u32), V12(n: u32), V13(n: u32), V14(n: u32), V15(n: u32), V16(n: u32), V17(n: u32), V18(n: u32), V19(n: u32), V20(n: u32), V21(n: u32), V22(n: u32), V23(n: u32), V24(n: u32), V25(n: u32), V26(n: u32), V27(n: u32), V28(n: u32), V29(n: u32), V30(n: u32), V31(n: u32), V32(n: u32), V33(n: u32), V34(n: u32), V35(n: u32), V36(n: u32), V37(n: u32), V38(n: u32), V39(n: u32), V40(n: u32), V41(n: u32), V42(n: u32), V43(n: u32), V44(n: u32), V45(n: u32), V46(n: u32), V47(n: u32), V48(n: u32), V49(n: u32), V50(n: u32), V51(n: u32), V52(n: u32), V53(n: u32), V54(n: u32), V55(n: u32), V56(n: u32), V57(n: u32), V58(n: u32), V59(n: u32), V60(n: u32), V61(n: u32), V62(n: u32), V63(n: u32), V64(n: u32), V65(n: u32), V66(n: u32), V67(n: u32), V68(n: u32), V69(n: u32) }
func f(e: E) -> u32 =>
  if let V0(n) = e { n + 0 }
  elif let V1(n) = e { n + 1 }
  elif let V2(n) = e { n + 2 }
  elif let V3(n) = e { n + 3 }
  elif let V4(n) = e { n + 4 }
  elif let V5(n) = e { n + 5 }
  elif let V6(n) = e { n + 6 }
  elif let V7(n) = e { n + 7 }
  elif let V8(n) = e { n + 8 }
  elif let V9(n) = e { n + 9 }
  elif let V10(n) = e { n + 10 }
  elif let V11(n) = e { n + 11 }
  elif let V12(n) = e { n + 12 }
  elif let V13(n) = e { n + 13 }
  elif let V14(n) = e { n + 14 }
  elif let V15(n) = e { n + 15 }
  elif let V16(n) = e { n + 16 }
  elif let V17(n) = e { n + 17 }
  elif let V18(n) = e { n + 18 }
  elif let V19(n) = e { n + 19 }
  elif let V20(n) = e { n + 20 }
  elif let V21(n) = e { n + 21 }
  elif let V22(n) = e { n + 22 }
  elif let V23(n) = e { n + 23 }
  elif let V24(n) = e { n + 24 }
  elif let V25(n) = e { n + 25 }
  elif let V26(n) = e { n + 26 }
  elif let V27(n) = e { n + 27 }
  elif let V28(n) = e { n + 28 }
  elif let V29(n) = e { n + 29 }
  elif let V30(n) = e { n + 30 }
  elif let V31(n) = e { n + 31 }
  elif let V32(n) = e { n + 32 }
  elif let V33(n) = e { n + 33 }
  elif let V34(n) = e { n + 34 }
  elif let V35(n) = e { n + 35 }
  elif let V36(n) = e { n + 36 }
  elif let V37(n) = e { n + 37 }
  elif let V38(n) = e { n + 38 }
  elif let V39(n) = e { n + 39 }
  elif let V40(n) = e { n + 40 }
  elif let V41(n) = e { n + 41 }
  elif let V42(n) = e { n + 42 }
  elif let V43(n) = e { n + 43 }
  elif let V44(n) = e { n + 44 }
  elif let V45(n) = e { n + 45 }
  elif let V46(n) = e { n + 46 }
  elif let V47(n) = e { n + 47 }
  elif let V48(n) = e { n + 48 }
  elif let V49(n) = e { n + 49 }
  elif let V50(n) = e { n + 50 }
  elif let V51(n) = e { n + 51 }
  elif let V52(n) = e { n + 52 }
  elif let V53(n) = e { n + 53 }
  elif let V54(n) = e { n + 54 }
  elif let V55(n) = e { n + 55 }
  elif let V56(n) = e { n + 56 }
  elif let V57(n) = e { n + 57 }
  elif let V58(n) = e { n + 58 }
  elif let V59(n) = e { n + 59 }
  elif let V60(n) = e { n + 60 }
  elif let V61(n) = e { n + 61 }
  elif let V62(n) = e { n + 62 }
  elif let V63(n) = e { n + 63 }
  elif let V64(n) = e { n + 64 }
  elif let V65(n) = e { n + 65 }
  elif let V66(n) = e { n + 66 }
  elif let V67(n) = e { n + 67 }
  elif let V68(n) = e { n + 68 }
  elif let V69(n) = e { n + 69 }
test "seventy variants" { assert f(V0(1)) == 1 && f(V69(1)) == 70 && f(V33(0)) == 33 }
```

## unreachable

The statement `unreachable` traps. No path goes on after it, so a variable needs no value there and a function needs no result.

```ents
func f(n: u32) -> u32 {
  let x: u32
  if n == 0 { unreachable } else { x = n }
  return x
}
func g(n: u32) -> u32 {
  if n > 0 { return n }
  unreachable
}
test "a path that traps" { assert f(3) == 3 && g(4) == 4 }
```

It is the last statement of a branch that gives no value.

```ents
enum Bit { Off, On }
func f(b: Bit, c: bool) -> u32 => if c { 7 } elif let On = b { 1 } else { unreachable }
test "a branch that traps" { assert f(Off, true) == 7 && f(On, false) == 1 }
```

A deferred call is still written after it.

```ents
global calls: u32 = 0
func bump() { calls += 1 }
func a(n: u32) -> u32 {
  defer bump()
  if n == 0 {
    defer bump()
    unreachable
  }
  return n
}
func b(n: u32) -> u32 {
  defer bump()
  unreachable
}
test "deferred calls around a trap" { assert a(2) == 2 && calls == 1 }
```

```ents
enum E { A, B, C }
global calls: u32 = 0
func bump() { calls += 1 }
func c(e: E) -> u32 {
  defer bump()
  if let A = e { return 1 } elif let B = e { return 2 } elif let C = e { return 3 }
}
func d(e: E) -> u32 {
  let x: u32
  do {
    defer bump()
    if let A = e { x = 1 } elif let B = e { x = 2 } elif let C = e { x = 3 }
  }
  return x
}
test "deferred calls around a chain" { assert c(B) == 2 && d(C) == 3 && calls == 2 }
```

A declaration of the name takes it: it is then a variable, and ends no path.

```ents
func f(n: u32) -> u32 {
  let unreachable = 5
  let x: u32
  if n == 0 { unreachable } else { x = 1 }
  return x
}
```

```errors
'x' may be unassigned here: assign it on every path before reading it
```

```ents
func f(unreachable: u32) -> u32 {
  unreachable
  return unreachable
}
test "a parameter of the name" { assert f(3) == 3 }
```

It is a statement, and no value.

```ents
func f() -> u32 => unreachable
```

```errors
unknown identifier 'unreachable'
```

```ents
func f() -> u32 {
  let x: u32 = unreachable
  return x
}
```

```errors
unknown identifier 'unreachable'
```

```ents
func f() -> u32 {
  return unreachable
}
```

```errors
unknown identifier 'unreachable'
```

## Other names for an enum, and where it is declared

A `type` gives an enum another name: both name one type.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
type Hue = Color
func pass(h: Hue) -> Color => h
func back(c: Color) -> Hue => c
func level(c: Hue) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } elif let Red = c { 0 }
test "another name" {
  let h: Hue = Grey(3)
  assert level(pass(h)) == 3 && level(back(Rgb(4, 0, 0))) == 4
  assert sizeof(Hue) == sizeof(Color)
}
```

```ents
enum Color { Red, Grey(level: u8) }
type Hue = Color
func f() -> Hue => Hue
```

```errors
'Hue' is an enum: a value of it is one of its variants (Red or Grey)
```

```ents
enum Color { Red, Grey(level: u8) }
type Hue = Color
func f(h: Hue) -> u32 => h
```

```errors
cannot assign Hue to u32
```

An enum is declared anywhere in its module: above what uses it or below.

```ents
func home() -> Dir => North
type Ship = (facing: Dir, speed: u32)
global start = Ship(South, 0)
enum Step { Stay, Go(d: Dir) }
enum Dir { North, East, South, West }
test "declared below its uses" {
  assert home() == North && start.facing == South
  if let Go(d) = Go(West) { assert d == West } else { assert false }
}
```

An enum is declared in a module, and not in a function or a test.

```ents
func f() -> u32 {
  enum Dir { North, South }
  return 0
}
```

```errors
Line 2, col 3
```

```ents
test "group" {
  enum Dir { North, South }
  test "inner" { assert true }
}
```

```errors
Line 2, col 3
```

A variant's name starts with a capital, as a type's does.

```ents
enum Dir { north, south }
```

```errors
Line 1, col 12
```

```ents
enum dir { North, South }
```

```errors
Line 1, col 6
```

A payload's list is not empty.

```ents
enum Dir { North(), South }
```

```errors
Line 1, col 18
```

## More of what is compared, given and dropped

Variants are compared wherever two values of the enum stand.

```ents
enum Dir { North, East, South, West }
type Ship = (facing: Dir, speed: u32)
global start = Ship(South, 0)
func turn(d: Dir) -> Dir => if d == North { East } elif d == East { South } elif d == South { West } else { North }
test "comparisons" {
  let d = East
  assert (d) == East && East == d && d != (West)
  assert turn(d) == turn(East) && turn(d) != d
  assert !(d == North) && (d == East || d == West)
  assert start.facing == South && [North, South][1] == start.facing
  let pair = (d, turn(d))
  assert pair.0 != pair.1 && pair.1 == South
  let same = d == turn(turn(turn(turn(d))))
  assert same
}
```

A tag is 1 byte up to 256 variants, and 2 from there.

```ents
enum E { V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11, V12, V13, V14, V15, V16, V17, V18, V19, V20, V21, V22, V23, V24, V25, V26, V27, V28, V29, V30, V31, V32, V33, V34, V35, V36, V37, V38, V39, V40, V41, V42, V43, V44, V45, V46, V47, V48, V49, V50, V51, V52, V53, V54, V55, V56, V57, V58, V59, V60, V61, V62, V63, V64, V65, V66, V67, V68, V69, V70, V71, V72, V73, V74, V75, V76, V77, V78, V79, V80, V81, V82, V83, V84, V85, V86, V87, V88, V89, V90, V91, V92, V93, V94, V95, V96, V97, V98, V99, V100, V101, V102, V103, V104, V105, V106, V107, V108, V109, V110, V111, V112, V113, V114, V115, V116, V117, V118, V119, V120, V121, V122, V123, V124, V125, V126, V127, V128, V129, V130, V131, V132, V133, V134, V135, V136, V137, V138, V139, V140, V141, V142, V143, V144, V145, V146, V147, V148, V149, V150, V151, V152, V153, V154, V155, V156, V157, V158, V159, V160, V161, V162, V163, V164, V165, V166, V167, V168, V169, V170, V171, V172, V173, V174, V175, V176, V177, V178, V179, V180, V181, V182, V183, V184, V185, V186, V187, V188, V189, V190, V191, V192, V193, V194, V195, V196, V197, V198, V199, V200, V201, V202, V203, V204, V205, V206, V207, V208, V209, V210, V211, V212, V213, V214, V215, V216, V217, V218, V219, V220, V221, V222, V223, V224, V225, V226, V227, V228, V229, V230, V231, V232, V233, V234, V235, V236, V237, V238, V239, V240, V241, V242, V243, V244, V245, V246, V247, V248, V249, V250, V251, V252, V253, V254, V255 }
func f(e: E) -> bool => e == V255
test "256 variants" { assert sizeof(E) == 1 && f(V255) && !f(V0) }
```

```ents
enum E { V0, V1, V2, V3, V4, V5, V6, V7, V8, V9, V10, V11, V12, V13, V14, V15, V16, V17, V18, V19, V20, V21, V22, V23, V24, V25, V26, V27, V28, V29, V30, V31, V32, V33, V34, V35, V36, V37, V38, V39, V40, V41, V42, V43, V44, V45, V46, V47, V48, V49, V50, V51, V52, V53, V54, V55, V56, V57, V58, V59, V60, V61, V62, V63, V64, V65, V66, V67, V68, V69, V70, V71, V72, V73, V74, V75, V76, V77, V78, V79, V80, V81, V82, V83, V84, V85, V86, V87, V88, V89, V90, V91, V92, V93, V94, V95, V96, V97, V98, V99, V100, V101, V102, V103, V104, V105, V106, V107, V108, V109, V110, V111, V112, V113, V114, V115, V116, V117, V118, V119, V120, V121, V122, V123, V124, V125, V126, V127, V128, V129, V130, V131, V132, V133, V134, V135, V136, V137, V138, V139, V140, V141, V142, V143, V144, V145, V146, V147, V148, V149, V150, V151, V152, V153, V154, V155, V156, V157, V158, V159, V160, V161, V162, V163, V164, V165, V166, V167, V168, V169, V170, V171, V172, V173, V174, V175, V176, V177, V178, V179, V180, V181, V182, V183, V184, V185, V186, V187, V188, V189, V190, V191, V192, V193, V194, V195, V196, V197, V198, V199, V200, V201, V202, V203, V204, V205, V206, V207, V208, V209, V210, V211, V212, V213, V214, V215, V216, V217, V218, V219, V220, V221, V222, V223, V224, V225, V226, V227, V228, V229, V230, V231, V232, V233, V234, V235, V236, V237, V238, V239, V240, V241, V242, V243, V244, V245, V246, V247, V248, V249, V250, V251, V252, V253, V254, V255, V256 }
func f(e: E) -> bool => e == V256
test "257 variants" { assert sizeof(E) == 2 && f(V256) && !f(V255) }
```

An argument has to be of the parameter's enum.

```ents
enum Dir { North, South }
enum Bit { Off, On }
func f(d: Dir) -> u32 => 0
func g() -> u32 => f(Off)
```

```errors
argument 1: cannot assign Bit to Dir
```

```ents
enum Dir { North, South }
func f(d: Dir) -> u32 => 0
func g() -> u32 => f(1)
```

```errors
argument 1: cannot assign int(1) to Dir
```

```ents
enum Dir { North, South }
func f(d: Dir) -> u32 => 0
func g() -> u32 => f()
```

```errors
'f' expected 1 argument, got 0
```

```ents
enum Dir { North, South }
func f(d: Dir, e: Dir) -> u32 => 0
func g() -> u32 => f(North)
```

```errors
'f' expected 2 arguments, got 1
```

A named result that is an enum is assigned as a variable is.

```ents
enum Dir { North, East, South, West }
func f(n: u32) -> (d: Dir, steps: u32) {
  d = if n > 5 { South } else { East }
  steps = n
}
test "a named result" {
  let r = f(9)
  assert r.d == South && r.steps == 9
  assert f(1).d == East
}
```

A variant is given with an annotation of its enum.

```ents
enum Color { Red, Grey(level: u8) }
func f() -> Color => Grey(1):Color
func g() -> Color => (Red):Color
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } else { 0 }
test "annotated" { assert level(f()) == 1 && level(g()) == 0 }
```

A variant that is a statement is computed and dropped.

```ents
enum Color { Red, Grey(level: u8) }
global calls: u32 = 0
func tick() -> u8 {
  calls += 1
  return 1
}
test "a variant dropped" {
  Red
  Grey(tick())
  assert calls == 1
}
```

A `return` gives an enum, with a `when` or without.

```ents
enum Found { Missing, At(i: u32) }
func f(n: u32) -> Found {
  return Missing when n == 0
  return At(n - 1) when n < 10
  return At(9)
}
func index(f: Found) -> u32 => if let At(i) = f { i } else { 99 }
test "returns" { assert index(f(0)) == 99 && index(f(4)) == 3 && index(f(40)) == 9 }
```

A `do` gives a variable its enum on each way out.

```ents
enum Found { Missing, At(i: u32) }
func f(n: u32) -> Found {
  let r: Found
  do {
    r = Missing
    break when n == 0
    r = At(n)
  }
  return r
}
func index(f: Found) -> u32 => if let At(i) = f { i } else { 99 }
test "a do" { assert index(f(0)) == 99 && index(f(4)) == 4 }
```

A variable is read before the branch that assigns it runs.

```ents
enum Found { Missing, At(i: u32) }
global g = At(7)
type Held = (f: Found)
func of_global() -> u32 {
  if let At(i) = g {
    g = Missing
    return i
  }
  return 0
}
func of_field(h: Held) -> u32 {
  if let At(i) = h.f {
    h.f = At(i + 1)
    if let At(j) = h.f { return i * 10 + j }
  }
  return 0
}
test "assigned in its own branch" {
  assert of_global() == 7 && of_global() == 0
  assert of_field(Held(At(1))) == 12
}
```

An enum with no value yet is not taken apart.

```ents
enum Found { Missing, At(i: u32) }
func f() -> u32 {
  let x: Found
  if let At(i) = x { return i }
  return 0
}
```

```errors
'x' may be unassigned here: assign it on every path before reading it
```

```ents
enum Found { Missing, At(i: u32) }
func f() -> u32 {
  let x: Found
  while let At(i) = x { return i }
  return 0
}
```

```errors
'x' may be unassigned here: assign it on every path before reading it
```

```ents
enum Dir { North, South }
func f() -> bool {
  let x: Dir
  return x == North
}
```

```errors
'x' may be unassigned here: assign it on every path before reading it
```

A name of a pattern is assigned where its branch starts: it has a value.

```ents
enum Found { Missing, At(i: u32) }
func f(x: Found) -> u32 {
  let total: u32
  if let At(i) = x { total = i } else { total = 0 }
  return total
}
test "a name has its value" { assert f(At(3)) == 3 && f(Missing) == 0 }
```

A test takes an enum apart as a function does.

```ents
enum Found { Missing, At(i: u32) }
test "group" {
  func note(f: Found) -> u32 => if let At(i) = f { i } elif let Missing = f { 0 }
  test "inner" {
    let f = At(4)
    if let At(i) = f { assert i == 4 } else { assert false }
    while let At(i) = f { f = if i == 0 { Missing } else { At(i - 1) } }
    assert note(f) == 0 && note(At(2)) == 2
  }
}
```

## Chains where branches leave, give nothing, or are refused

What follows a chain that names every variant and leaves in each branch is never reached. It is still checked.

```ents
enum Dir { North, South }
func f(d: Dir) -> u32 {
  if let North = d { return 1 } elif let South = d { return 2 }
  return 3
}
test "after a chain that leaves" { assert f(North) == 1 && f(South) == 2 }
```

```ents
enum Dir { North, South }
func f(d: Dir) -> u32 {
  if let North = d { return 1 } elif let South = d { return 2 }
  return missing
}
```

```errors
unknown identifier 'missing'
```

A chain whose branches give nothing is a statement, in a body that is one expression too.

```ents
enum Dir { North, South }
global last: u32 = 0
func note(n: u32) { last = n }
func f(d: Dir) => if let North = d { note(1) } elif let South = d { note(2) }
func g(d: Dir) {
  let u = if let North = d { note(3) } elif let South = d { note(4) }
  return u
}
test "branches that give nothing" {
  f(South)
  assert last == 2
  g(North)
  assert last == 3
}
```

A branch of a chain that leaves gives the chain no value: the others do.

```ents
enum Dir { North, East, South }
func f(d: Dir) -> u32 {
  let x: u32 = if let North = d { return 100 } elif let East = d { 5 } elif let South = d { 7 }
  return x + 1
}
func g(c: bool, d: Dir) -> u32 {
  let x: u32 = if c { if let North = d { return 100 } elif let East = d { 5 } elif let South = d { 6 } } else { 7 }
  return x + 1
}
test "a branch that leaves" {
  assert f(North) == 100 && f(East) == 6 && f(South) == 8
  assert g(true, North) == 100 && g(true, South) == 7 && g(false, North) == 8
}
```

A chain at the end of a branch whose `if` gives nothing is a statement there.

```ents
enum Dir { North, South }
global last: u32 = 0
func f(c: bool, d: Dir) {
  if c { if let North = d { last = 1 } elif let South = d { last = 2 } } else { }
}
func g(c: bool, d: Dir) -> u32 {
  let u = if c { if let North = d { 1 } elif let South = d { 2 } } else { }
  return 0
}
test "a chain dropped" {
  f(true, South)
  assert last == 2
  f(false, South)
  assert last == 2
}
```

The value a branch takes apart may leave the function.

```ents
enum Found { Missing, At(i: u32) }
func f(c: bool) -> u32 {
  if let At(i) = if c { return 1 } else { At(2) } { return i }
  return 0
}
test "a value that leaves" { assert f(true) == 1 && f(false) == 2 }
```

A variant declared twice is one variant of the enum's type under one name: a chain names it once.

```ents
enum E { A, A, B }
func f(e: E) -> u32 => if let A = e { 1 } elif let B = e { 2 }
```

```errors
'A' is already declared (first declared at 1:10)
this if has a value only where one of its branches runs, and it takes no 'A': add an elif let for it, or an else
```

```ents
enum E { A(n: u32), A, B }
func f(e: E) -> u32 {
  if let A(n) = e { return n }
  return 0
}
func g() -> E => A(1)
func h() -> E => A
```

```errors
'A' is already declared (first declared at 1:10)
A carries a payload: write A(n)
```

The name of an enum that is refused is an enum's still, where a value is written.

```ents
enum Box { Full(n: Missing), Empty }
global start: Box = Box
func f() -> u32 => Box
```

```errors
unknown type 'Missing'
'Box' is an enum: a value of it is one of its variants (Full or Empty)
'Box' is an enum: a value of it is one of its variants (Full or Empty)
```

What an enum that is refused is used for says nothing more.

```ents
enum Never {}
func g(n: Never) -> bool => n == n
global start: Never = Never
```

```errors
enum 'Never' has no variants
'Never' is a type; a type can only be passed for a comptime parameter
```

```ents
enum Color { Rgb(r: u8, r: u8), Red }
func f(c: Color) -> u8 => if let Rgb(r, g) = c { r } elif let Red = c { 0 }
func g() -> Color => Rgb(1, 2)
func h() -> Color => Red
```

```errors
Rgb: field 'r' is declared twice
```

```ents
enum List { Nil, Cons(head: u32, tail: List) }
func g() -> List => Cons(1, Nil)
global start: List = Nil
```

```errors
type 'List' contains itself: a type can only refer to itself through a pointer or a slice
```

```ents
type D0 = (a: u8, b: u8)
type D1 = (a: D0, b: D0)
type D2 = (a: D1, b: D1)
type D3 = (a: D2, b: D2)
type D4 = (a: D3, b: D3)
type D5 = (a: D4, b: D4)
type D6 = (a: D5, b: D5)
type D7 = (a: D6, b: D6)
type D8 = (a: D7, b: D7)
type D9 = (a: D8, b: D8)
type D10 = (a: D9, b: D9)
type D11 = (a: D10, b: D10)
type D12 = (a: D11, b: D11)
type D13 = (a: D12, b: D12)
enum I { A(D13, D13), B }
func g() -> I => B
global start: I = B
```

```errors
type 'I' is too large: written out in full it has more than 65536 parts
```

```ents
enum Box { Full(n: Missing), Empty }
func f(b: Box) -> u32 => if let Full(n) = b { n } elif let Empty = b { 0 }
func g() -> Box => Empty
func h() -> Box => Full(1)
global start: Box = Empty
```

```errors
unknown type 'Missing'
```

## What follows a mistake

A branch whose value is refused has no pattern to check: the `if` has no value, as one with no `else`.

```ents
enum Bit { Off, On }
func flip(b: Bit) -> Bit => if let Off = b { On } elif let On = missing { Off }
```

```errors
unknown identifier 'missing'
cannot assign () to Bit
```

```ents
func f(d: Dir) -> u32 => if let West = d { 1 }
```

```errors
unknown type 'Dir'
cannot assign () to u32
```

```ents
enum Bit { Off, On }
func f(a: Bit) -> u8 => if let Off = a { 1 } elif let On = Bit { 2 }
```

```errors
'Bit' is an enum: a value of it is one of its variants (Off or On)
cannot assign () to u8
```

```ents
func f() -> u32 => if let x = missing { 1 }
```

```errors
unknown identifier 'missing'
cannot assign () to u32
```

A name that a pattern binds and a variable has is refused once. In the branch it is the binding, and the variable is not asked for a value after it.

```ents
enum Found { Missing, At(i: u32) }
func f(x: Found) -> u32 {
  let total: u32
  if let At(total) = x { total = 1 } else { total = 0 }
  return total
}
```

```errors
'total' is already declared: an if let binding cannot reuse the name of a variable in scope (first declared at 3:7)
```

```ents
enum Found { Missing, At(i: u32) }
func f(x: Found) -> u32 {
  let total: f64 = 0.5
  if let At(total) = x { total = 1.5 }
  return 0
}
```

```errors
'total' is already declared: an if let binding cannot reuse the name of a variable in scope (first declared at 3:7)
cannot assign float(1.5) to u32
```

A variant that is refused in a global's value is the one error.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
global i: Colour = Rgb(1, 2)
global j: u32 = Rgb(1, 2)
global k: Colour = Grey(1)
```

```errors
unknown type 'Colour' — did you mean 'Color'?
Rgb expects 3 fields, got 2: no value for b
Rgb expects 3 fields, got 2: no value for b
cannot assign Color to u32
unknown type 'Colour' — did you mean 'Color'?
```

An enum's name that is called says so once, whatever types its arguments name.

```ents
enum Color { Red, Grey(level: u8) }
enum Dir { North, South }
type T = [2]u8
func f() -> u32 => Color(missing)
func g() -> u32 => Color(Dir)
global n = Color(T)
```

```errors
'Color' is an enum: a value of it is one of its variants (Red or Grey)
'Color' is an enum: a value of it is one of its variants (Red or Grey)
unknown identifier 'missing'
'Color' is an enum: a value of it is one of its variants (Red or Grey)
```

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
global g = Grey(Rgb)
global h = Grey(missing)
global i: Color = Rgb(1, 2)
```

```errors
Rgb carries a payload: write Rgb(r, g, b)
unknown identifier 'missing'
Rgb expects 3 fields, got 2: no value for b
```

The value a message shows is the name that is written, or `...`.

```ents
enum Bit { Off, On }
func mk() -> Bit => On
func f(b: Bit) -> u8 {
  if let x = On { return 2 }
  if let y = mk() { return 2 }
  if let z = b { return 2 }
  return 0
}
```

```errors
if let requires an optional expression or bounds-checked index: Bit is an enum, taken apart with a variant pattern, if let Off = On
if let requires an optional expression or bounds-checked index: Bit is an enum, taken apart with a variant pattern, if let Off = ...
if let requires an optional expression or bounds-checked index: Bit is an enum, taken apart with a variant pattern, if let Off = b
```

An `if let` on an enum that is left out, its name being a type's, says nothing more.

```ents
type E = (a: f32, b: i64)
enum E { P(n: u32), Q }
func sum(e: E) -> f64 => if let P(p) = e { 1.0 } else { 2.0 }
```

```errors
'E' is already declared (first declared at 1:6)
```

A chain that leaves variants out and gives values says so where it ends a branch, also where the `if` around it has no value.

```ents
enum Bit { Off, On }
func g(c: bool, b: Bit) -> u32 {
  let u = if c { if let Off = b { 1 } }
  return 0
}
```

```errors
this if has a value only where one of its branches runs, and it takes no 'On': add an elif let for it, or an else
```

```ents
enum Dir { North, South }
enum Bit { Off, On }
func f(d: Dir, b: Bit) -> u32 =>
  if let Off = d {
    if let Off = b { 1 }
  } elif let South = d { 3 }
```

```errors
Dir has no variant 'Off': its variants are North and South
this if has a value only where one of its branches runs, and it takes no 'On': add an elif let for it, or an else
cannot assign () to u32
```

```ents
enum Bit { Off, On }
global last: u32 = 0
func note(n: u32) { last = n }
func f(c: bool, b: Bit) -> u32 {
  let u = if c { if let Off = b { note(1) } }
  if c { if let On = b { 1 } }
  return last
}
test "branches that give nothing" { assert f(true, Off) == 1 && f(false, Off) == 1 && f(true, On) == 1 }
```

A chain is on one variable: a parameter, a local or a global. A unit variant's name is a value written out, so a chain on it is an `if` with no `else`, which has no value (#894). As a statement it runs the branch whose variant the value is.

```ents
enum One { Only }
enum Dir { North, South }
enum Three { A, B, C }
func one() -> u32 => if let Only = Only { 1 }
func two() -> u32 => if let North = North { 1 } elif let South = North { 2 }
func other() -> u32 => if let North = South { 1 } elif let South = South { 2 }
func three() -> u32 => if let A = B { 1 } elif let B = B { 2 } elif let C = B { 3 }
```

```errors
cannot assign () to u32
cannot assign () to u32
cannot assign () to u32
cannot assign () to u32
```

```ents
enum Dir { North, South }
global last: u32 = 0
global way: Dir = South
func on_a_name() -> u32 {
  if let North = North { last = 1 } elif let South = North { last = 2 }
  if let South = South { return last + 10 } elif let North = South { return 4 }
  return last
}
func on_a_global() -> u32 => if let North = way { 1 } elif let South = way { 2 }
func on_a_local() -> u32 {
  let d = North
  return if let North = d { 1 } elif let South = d { 2 }
}
test "a chain on a variable, and none on a variant's name" {
  assert on_a_name() == 11 && on_a_global() == 2 && on_a_local() == 1
}
```

```ents
enum Dir { North, South }
func f() -> u32 {
  if let North = North { return 1 } elif let South = North { return 2 }
}
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
enum Dir { North, South }
func two() -> u32 => if let North = South { 1 } elif let South = North { 2 }
```

```errors
cannot assign () to u32
```

## Limits

An enum counts as one part, each of its variants as one, and each field of a payload as its own parts. A type has at most 65536.

```ents
type D0 = (a: u8, b: u8)
type D1 = (a: D0, b: D0)
type D2 = (a: D1, b: D1)
type D3 = (a: D2, b: D2)
type D4 = (a: D3, b: D3)
type D5 = (a: D4, b: D4)
type D6 = (a: D5, b: D5)
type D7 = (a: D6, b: D6)
type D8 = (a: D7, b: D7)
type D9 = (a: D8, b: D8)
type D10 = (a: D9, b: D9)
type D11 = (a: D10, b: D10)
type D12 = (a: D11, b: D11)
type D13 = (a: D12, b: D12)
enum H { A(D13, D13) }
```

```ents
type D0 = (a: u8, b: u8)
type D1 = (a: D0, b: D0)
type D2 = (a: D1, b: D1)
type D3 = (a: D2, b: D2)
type D4 = (a: D3, b: D3)
type D5 = (a: D4, b: D4)
type D6 = (a: D5, b: D5)
type D7 = (a: D6, b: D6)
type D8 = (a: D7, b: D7)
type D9 = (a: D8, b: D8)
type D10 = (a: D9, b: D9)
type D11 = (a: D10, b: D10)
type D12 = (a: D11, b: D11)
type D13 = (a: D12, b: D12)
enum I { A(D13, D13), B }
```

```errors
type 'I' is too large: written out in full it has more than 65536 parts
```

```ents
type D0 = (a: u8, b: u8)
type D1 = (a: D0, b: D0)
type D2 = (a: D1, b: D1)
type D3 = (a: D2, b: D2)
type D4 = (a: D3, b: D3)
type D5 = (a: D4, b: D4)
type D6 = (a: D5, b: D5)
type D7 = (a: D6, b: D6)
type D8 = (a: D7, b: D7)
type D9 = (a: D8, b: D8)
type D10 = (a: D9, b: D9)
type D11 = (a: D10, b: D10)
type D12 = (a: D11, b: D11)
type D13 = (a: D12, b: D12)
enum I { B, A(x: D13, y: D13) }
```

```errors
type 'I' is too large: written out in full it has more than 65536 parts
```

A function takes at most 1000 registers and gives back at most 1000: an enum is its tag and its slots.

```ents
enum Blob { Small(u32), Big(bytes: [999]u8) }
func small(b: Blob) -> bool => if let Small(_) = b { true } else { false }
func mk() -> Blob => Small(1)
test "an enum of 1000 registers" { assert small(mk()) }
```

```ents
enum Blob { Small(u32), Big(bytes: [1000]u8) }
func small(b: Blob) -> bool => if let Small(_) = b { true } else { false }
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
```

```ents
enum Blob { Small(u32), Big(bytes: [1000]u8) }
func mk() -> Blob => Small(1)
```

```errors
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

```ents
enum Blob { Small(u32), Big(bytes: [500]u8) }
func both(a: Blob, b: Blob) -> bool => true
```

```errors
the parameters are 1002 registers, more than the 1000 a wasm function takes — pass a large value by pointer
```

```ents
enum Blob { Small(u32), Big(bytes: [500]u8) }
func both() -> (Blob, Blob) => (Small(1), Small(2))
```

```errors
the results are 1002 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

An `if` gives at most 1000 registers.

```ents
enum Blob { Small(u32), Big(bytes: [1000]u8) }
func f(c: bool) -> bool {
  let b = if c { Small(1) } else { Small(2) }
  return if let Small(_) = b { true } else { false }
}
```

```errors
an if that gives Blob gives 1001 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
enum Bit { Off, On }
func f(b: Bit) -> i32 {
  let a = if let Off = b { [0:i32; 1001] } else { [1:i32; 1001] }
  return a[0]
}
```

```errors
an if let that gives [1001]i32 gives 1001 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
enum Bit { Off, On }
func f(b: Bit) -> i32 {
  let a = if let Off = b { [0:i32; 1001] } elif let On = b { [1:i32; 1001] }
  return a[0]
}
```

```errors
an if let that gives [1001]i32 gives 1001 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
enum Bit { Off, On }
func f(b: Bit, c: bool) -> i32 {
  let a = if c { [0:i32; 1001] } elif let On = b { [1:i32; 1001] } else { [2:i32; 1001] }
  return a[0]
}
```

```errors
an if that gives [1001]i32 gives 1001 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

A function holds at most 50000 registers. An enum is held whole in registers wherever its value is used: a variable, a variant, a value an `if let` takes apart.

```ents
enum Blob { Small(u32), Big(bytes: [60000]u8) }
func f() -> bool {
  let b: Blob = Small(1)
  return if let Small(_) = b { true } else { false }
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here b: Blob is 60001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [60000]u8) }
func f() -> bool {
  let b = Small(1)
  return true
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here b: Blob is 60001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [60000]u8) }
func f() -> bool => if let Small(_) = Small(1) { true } else { false }
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here Blob is 60001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [60000]u8) }
type Held = (b: Blob, n: u32)
func f() -> u32 {
  let h: Held = (Small(1), 2)
  return h.n
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here h: Held is 60002) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [24990]u8) }
func f() -> bool {
  let a: Blob = Small(1)
  let b: Blob = Small(2)
  return true
}
test "two enums of 24991 registers" { assert f() }
```

```ents
enum Blob { Small(u32), Big(bytes: [24990]u8) }
func f() -> bool {
  let a: Blob = Small(1)
  let b: Blob = Small(2)
  let c: Blob = Small(3)
  return true
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here c: Blob is 24991) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

The value an `if let` takes apart is counted as any value, a variable too.

```ents
enum Blob { Small(u32), Big(bytes: [24990]u8) }
func f() -> bool {
  let a: Blob = Small(1)
  return if let Small(_) = a { true } else { false }
}
test "a variable and its value" { assert f() }
```

```ents
enum Blob { Small(u32), Big(bytes: [24990]u8) }
func f() -> bool {
  let a: Blob = Small(1)
  if let Small(n) = a { return true }
  if let Small(n) = a { return true }
  return false
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here Blob is 24991) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [24990]u8) }
func f() -> bool {
  let a: Blob = Small(1)
  if let Small(n) = Small(2) { return true }
  if let Small(n) = Small(3) { return true }
  return false
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here Blob is 24991) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [24990]u8) }
func f(c: bool) -> bool {
  let a: Blob = Small(1)
  a = Small(2)
  a = if c { a } else { Small(3) }
  return true
}
```

```errors
an if that gives Blob gives 24991 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
enum Blob { Small(u32), Big(bytes: [20000]u8) }
func f(c: bool) -> bool {
  let a: Blob = Small(1)
  a = Small(2)
  a = Small(3)
  return true
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here Blob is 20001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [20000]u8), Mid(a: u64, b: u64) }
func f(c: bool) -> bool {
  let a = Mid(1, 2)
  a = Mid(b: 3, a: 4)
  a = Small(5)
  return true
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here Blob is 20001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

A unit variant is counted as the registers of its enum.

```ents
enum Blob { None, Big(bytes: [20000]u8) }
func f(c: bool) -> bool {
  let a = None
  a = None
  a = None
  return true
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here Blob is 20001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [30000]u8) }
global g: Blob = Small(1)
func f() -> bool {
  if let Small(n) = g { return true }
  return false
}
test "a global taken apart is read where it is" { assert f() }
```

```ents
enum Blob { Small(u32), Big(bytes: [30000]u8) }
global g: Blob = Small(1)
func f() -> bool {
  let a = g
  let b = g
  return true
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here b: Blob is 30001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Blob { Small(u32), Big(bytes: [30000]u8) }
func f() -> u32 {
  let t: u32 = 0
  if let Big(bytes) = Small(1) { t += 1 }
  return t
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here Blob is 30001) — an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)
```

```ents
enum Bit { Off, On }
func f(b: Bit) -> u32 {
  let t: u32 = 0
  if let Off = b {
    let a: [30000]u8 = [0; 30000]
    t += a[0] as u32
  } elif let On = b {
    let a: [30000]u8 = [1; 30000]
    t += a[0] as u32
  }
  return t
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here a: [30000]u8 is 30000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

## An if let that holds its value, among other values

An `if let` of a value that is no variable holds the value first, and then tests it. Where it is a part of a tuple, the tuple's parts are computed in the order written, the value held among them.

```ents
enum Shape { Box(w: (u32, u32), h: i32), Dot }
func make(a: i32) -> Shape => if a > 0 { Box((2, 5), a) } else { Dot }

export func part(a: i32) -> u32 {
  let v: (u32, u32, (u16, i16)) = (0, 4, (0, 0))
  v = (0, 1 * 4, (if let Box(x, y) = make(a) { 9 } else { 31 }, 32767))
  return v.0 + v.1 + v.2.0
}

test "an if let of a call is a part of a tuple" {
  assert part(1) == 13
  assert part(0) == 35
}
```

It is a part of a variant's payload the same way, and of the payload of the value another `if let` holds.

```ents
enum Cell { Empty(y: bool), Full(u32) }
enum Item { One(y: u32), Two(((f64, u32), [2]i32), u32) }
func cell(k: u32) -> Cell => if k == 0 { Empty(true) } else { Full(k) }

export func inside(k: u32) -> u32 {
  let v = Full(if let Full(n) = cell(k) { n + 1 } else { 2:u32 })
  return if let Full(n) = v { n } else { 0 }
}
export func nested(k: u32, a: f64) -> u32 {
  return if let Two(p, n) = (Two(((if let Full(m) = cell(k) { 0.5 } else { a }, 1), [1, 2]), if let Empty(_) = cell(k) { 7 } else { 9 })) { n + p.0.1 } else { 0 }
}

test "an if let of a call is a part of a payload" {
  assert inside(0) == 2
  assert inside(4) == 5
  assert nested(0, 1.0) == 8
  assert nested(3, 1.0) == 10
}
```

It is an operand as any value is. As a statement the operator is computed and its value dropped.

```ents
enum Way { Left, Up(w: i64), Right }
global count: u32 = 0
func way(k: i32) -> Way {
  count += 1
  return if k == 0 { Left } elif k == 1 { Up(3) } else { Right }
}

export func dropped(k: i32, a: f64) -> i32 {
  1 ^ if let Up(w) = way(k) { 0 } else { 1 }
  if let Left = way(k) { 9:i64 } else { 3 } << 1
  min(if let Right = way(k) { 1.0 } else { 2.0 }, a)
  defer sqrt(if let Right = way(k) { a } else { a })
  return 6
}

test "an if let of a call is an operand of a statement" {
  assert dropped(1, 2.0) == 6
  assert count == 4
}
```

It is the test of another `if`, of an `elif` too, whatever that `if` gives.

```ents
type Pair = (lo: bool, hi: (lo: u32))
enum Span { Run(lo: i32, hi: i32), Gap }
enum Count { None, Some(w: u32) }
global base = 2:u32
func span(k: i32) -> Span => if k > 0 { Run(1, k) } else { Gap }

export func two(k: i32) -> u32 {
  let v: Pair = if if let Run(_, h) = span(k) { h > 1 } else { true } { (false, (lo: 1)) } else { (hi: (lo: base), lo: true) }
  return v.hi.lo
}
export func chain(k: i32) -> u32 {
  let v: Count
  v = if if let Gap = span(k) { true } else { false } { Some(7) } elif if let Run(_, h) = span(k) { h > 2 } else { false } { Some(1) } else { None }
  return if let Some(w) = v { w } else { 0 }
}

test "an if let of a call is the test of an if" {
  assert two(5) == 1
  assert two(1) == 2
  assert two(0) == 1
  assert chain(0) == 7
  assert chain(5) == 1
  assert chain(1) == 0
}
```

The names a pattern binds are declared where the statement they are in is, the value of a block among them: a call put in at a test between two patterns has its locals between theirs.

```ents
enum Shape { Box(w: [3]u32, h: f64) }
inline func tall(n: u32, s: Shape) -> bool {
  return if let Box(w, _) = s { if let Box(v, h) = s { h > 1.0 && w[0] + v[1] > n } }
}

export func pick(s: Shape) -> u32 {
  let first: u8 = if let Box(w, h) = s { 0:u8 } else { 255:u8 }
  if if first > 0 { if let Box(w, _) = s { true } != true } elif tall(1, s) { if let Box(w, h) = s { h > 2.0 } } else { true } {
    let last: i16 = if let Box(w, h) = s { -32768:i16 } else { 6 }
    return 1
  }
  return 0
}

test "a call put in at a test between two patterns" {
  assert pick(Box([1, 2, 3], 3.0)) == 1
  assert pick(Box([1, 2, 3], 1.5)) == 0
  assert pick(Box([0, 0, 0], 3.0)) == 1
}
```

A cast of it that cuts it to a width is an operator on it, and as a statement it is kept with it.

```ents
enum Way { Left, Up(w: i64), Right }
func way(k: i32) -> Way => if k == 0 { Left } elif k == 1 { Up(3) } else { Right }

export func cut(k: i32, n: u8) -> u16 {
  if let Right = way(k) { 0 } else { 3 } to u8
  if let Right = (Left) { 0:u8 } else { n } + n
  (if let Right = (Right) { 300 } else { 3 }) as u8
  return 1
}

test "an if let of a call is cast and dropped" {
  assert cut(1, 2) == 1
}
```

A call put in after the patterns of its statement has its locals after theirs, whichever part of the statement is checked first.

```ents
enum Box { Full(lo: i8) }
global scale = 5:u8
global boxes: [2]Box = [Full(9:i8), Full(12:i8)]
inline func first(n: u32) -> Box {
  let unit: f32 = 1.0
  return boxes[0]
}

func pick() -> u16 {
  return (if let Full(a) = boxes[1] { 1 } else { if let Full(b) = boxes[0] { scale } else { scale } } + 3 | 1) when 1 < if let Full(c) = (first(0)) { 2 } else { 1 }
  let last: i16 = 1
  return scale
}

test "a call put in at the when of a return" {
  assert pick() == 5
}
```

A variant that is refused in a global's value has its error, and the global says nothing more of it. What else is in the value is still asked to be a constant.

```ents
enum Size { Small(u32), Big(u64) }
global a: u32 = 1
global g: (u32, Size) = (2, Big(12, 1))
global h: [2]Size = [Small(1, 2), Small(3)]
global k: (u32, Size) = (a, Big(12, 1))
```

```errors
Big expects 1 field, got 2
Small expects 1 field, got 2
Big expects 1 field, got 2
global initializer must be a compile-time constant
```

So has a part that is refused inside a variant, or inside a struct a variant holds.

```ents
type Pair = (y: u32, w: u32)
enum Inner { Leaf(u32) }
enum Outer { One(u32), Deep(Inner), Held(bool, Pair) }
global a = ((1.5:f64, Deep(Leaf(missing))), 9:i32)
global b = (Held(false, Pair(y: 8, w: absent)), 9:i32)
global c = (Pair(y: 8, w: gone), 9:i32)
```

```errors
unknown identifier 'missing'
unknown identifier 'absent'
unknown identifier 'gone'
```

The names of a pattern with a type have the type's parts where the value is refused, so a chain on one of them still names every variant, and what else is wrong with them is said.

```ents
enum Size { Small, Big(u32) }
func f(c: bool, t: (bool, u32)) -> i64 {
  let (a, (b, k), _): (hi: u32, x: (h: u32, lo: Size), y: f64) = if c { (1, (2, Small), 1.0, 4) } else { (hi: 8, x: (1:u32, Big(1)), y: 1.5:f64) }
  let z: i64 = if let Small = k { 7:i64 } elif let Big(q) = k { 4 }
  let y = t.0[a]
  let w: bool = b
  return z
}
```

```errors
branches have different types
cannot index type bool
cannot assign u32 to bool
```

A cast to an enum that is refused is a value of the enum all the same: what follows goes on with the enum, and a global asks nothing more of it.

```ents
enum Size { Small(u32), Big(y: u32), None }
type Mark = brand Size
global g = 1 as Size
global h: Mark = 1 as Mark
global k = (1 as Size, 2:u32)
func f(n: u32) -> u32 {
  let v = n as Size
  let m = 1 as Mark
  let a: u32 = if let Small(x) = v { x } elif let Big(y) = v { y } elif let None = v { 5 }
  let b: u32 = if let Small(x) = m { x } elif let Big(y) = m { y } elif let None = m { 5 }
  let w: u32 = v
  let x = v == None
  let y = (n as Mark) as u32
  return a + b
}
```

```errors
cannot cast i32 to Size: an enum value is made by naming its variant
cannot cast i32 to Mark: an enum value is made by naming its variant
cannot cast i32 to Size: an enum value is made by naming its variant
cannot cast u32 to Size: an enum value is made by naming its variant
cannot cast i32 to Mark: an enum value is made by naming its variant
cannot assign Size to u32
'==' cannot be applied to Size and Size: an enum with a payload is compared with if let
cannot cast u32 to Mark: an enum value is made by naming its variant
cannot cast Mark to u32: an enum is no number; take it apart with if let
```

Another name of an enum is the enum: a variant cast to it with `as` is the variant, computed where the program runs, so it is no value of a global.

```ents
enum Color { Red, Green }
type Name = Color
global c = Red as Name
```

```errors
global initializer must be a compile-time constant
```

An operand of a builtin that is widened to the type the builtin computes in is written once, and what it holds is held once.

```ents
enum Slot { Empty, Full(lo: u32, hi: u32) }
func made(c: bool) -> Slot => if c { Full(3, 4) } else { Empty }
export func least() -> i64 {
  let v = min(63:i64, if if let Full(a, b) = Empty { false } else { true } { 0:u8 } else { 255:u8 })
  return v
}
export func most(c: bool) -> i64 => max(-1:i64, if let Full(a, b) = made(c) { (a + b) as u8 } else { 9:u8 })
test "an operand that holds a value is written once" {
  assert least() == 0 && most(true) == 7 && most(false) == 9
}
```

## Behind a pointer

An enum in memory is read as any value is, by the pointer's `.*`, and is written as one.

```ents
enum Color { Red, Rgb(r: u8, g: u8, b: u8), Grey(level: u8) }
data colors = mut [Grey(7)]
func level(c: Color) -> u32 => if let Grey(l) = c { l as u32 } elif let Rgb(r, _, _) = c { r as u32 } else { 0 }
func of(p: *Color) -> u32 => level(p.*)
test "read and written" {
  let spot = &colors[0]
  assert of(spot) == 7
  spot.* = Rgb(9, 8, 7)
  assert of(spot) == 9
  spot.* = Red
  assert of(spot) == 0
  let c = Grey(3)
  spot.* = c
  c = spot.*
  assert level(c) == 3
}
```

A variant that is stored is stored as the struct of its tag and its fields. Any other value has the tag it has, and stores the fields of that variant.

```ents
enum Shape { Dot, Circle(r: f32), Rect(w: f32, h: f32) }
type Cell = (shape: Shape, id: u16)
data cell: *mut Cell = mut (Dot, 1)
func bigger(s: Shape) -> Shape => if let Circle(r) = s { Circle(r * 2.0) } elif let Rect(w, h) = s { Rect(w: w * 2.0, h: h * 2.0) } else { Dot }
func area(s: Shape) -> f32 => if let Circle(r) = s { 3.0 * r * r } elif let Rect(w, h) = s { w * h } else { 0.0 }
test "a field that is an enum" {
  cell.shape = Rect(h: 2.0, w: 1.5)
  assert area(cell.shape) == 3.0 && cell.id == 1
  cell.shape = bigger(cell.shape)
  assert area(cell.shape) == 12.0 && cell.id == 1
  cell.* = Cell(Circle(1.0), 2)
  assert area(cell.shape) == 3.0 && cell.id == 2
  let copy = cell.*
  cell.* = (Dot, 3)
  assert area(copy.shape) == 3.0 && area(cell.shape) == 0.0
}
```

The bytes past a variant's fields stay as they were where one is stored, and a copy from one place to another moves all of them.

```ents
enum Small { Nothing, Byte(b: u8), Word(w: u32) }
data smalls = mut [Word(0x04030201), Nothing]
func byte(p: *Small, i: u32) -> u8 => (p as [*]u8)[i]
test "the padding" {
  let (a, b) = (&smalls[0], &smalls[1])
  a.* = Byte(9)
  assert byte(a, 0) == 1 && byte(a, 1) == 9 && byte(a, 2) == 2 && byte(a, 4) == 4
  b.* = a.*
  assert byte(b, 4) == 4
  let held = a.*
  b.* = Word(0)
  b.* = held
  assert byte(b, 1) == 9 && byte(b, 4) == 0
}
```

What picks the place is computed once, and before the value.

```ents
enum Step { Stay, Go(n: u32), Turn(a: u32, b: u32) }
data steps = mut [Stay, Stay, Stay]
global calls: u32 = 0
func next() -> u32#3 {
  calls += 1
  return calls % 3
}
func made(n: u32) -> Step => if n > 1 { Turn(n, calls) } else { Go(calls) }
test "in the order written" {
  steps[next()] = Go(calls * 10)
  assert if let Go(n) = steps[1] { n == 10 } else { false }
  steps[next()] = Turn(b: next(), a: calls)
  assert if let Turn(a, b) = steps[2] { a == 3 && b == 0 } else { false }
  steps[next()] = made(5)
  assert if let Turn(a, b) = steps[1] { a == 5 && b == 4 } else { false }
}
```

An enum in memory has an address, and a pointer to one is given to a function that changes it.

```ents
enum State { Idle, Running(ticks: u32), Done(code: u8) }
data states = mut [Idle, Running(3)]
func tick(s: *mut State) {
  if let Running(ticks) = s.* { s.* = if ticks > 3 { Done(1) } else { Running(ticks + 1) } }
}
test "through its address" {
  let s = &states[1]
  tick(s)
  assert if let Running(ticks) = s.* { ticks == 4 } else { false }
  tick(s)
  tick(&states[0])
  assert if let Done(code) = states[1] { code == 1 } else { false }
  assert if let Idle = states[0] { true } else { false }
}
```

An optional pointer to one, a many-pointer and a cast are what they are for any type.

```ents
enum Color { Red, Grey(level: u8) }
data colors = [Red, Grey(4), Grey(5)]
func level(c: Color) -> u8 => if let Grey(l) = c { l } else { 0 }
func maybe(p: ?*Color) -> u8 => if let c = p { level(c.*) } else { 9 }
func second(p: [*]Color) -> u8 => level(p[1])
test "pointers to enums" {
  assert maybe(none) == 9 && maybe(&colors[2]) == 5
  assert second(colors.ptr) == 4 && second(colors.ptr + 1) == 5
  assert level((colors as *Color).*) == 0
  assert (colors.ptr + 1) as u32 - colors as u32 == sizeof(Color)
}
```

## Elements

An element that is an enum is read by a constant index, by one that is proven, and by one that is tested.

```ents
enum Op { Push(n: i32), Add, Mul }
data program = [Push(2), Push(3), Add, Push(4), Mul]
data stack = mut [0:i32; 8]
func run(ops: []Op) -> i32 {
  let top: u32 = 0
  for op in ops {
    if let Push(n) = op {
      if let cell = &stack[top] { cell.* = n }
      top += 1
    } else {
      let (a, b) = (stack[top - 2] ?? 0, stack[top - 1] ?? 0)
      top -= 1
      if let cell = &stack[top - 1] { cell.* = if let Add = op { a + b } else { a * b } }
    }
  }
  return stack[0]
}
test "a walk of a program" { assert run(program) == 20 && run(program[..3]) == 5 }
```

```ents
enum Item { Empty, Coin(n: u32), Key }
data items = mut [Empty, Coin(5), Key, Coin(7)]
func coins(xs: []Item, from: u32) -> u32 {
  let sum: u32 = 0
  while from < xs.len {
    if let Coin(n) = xs[from] { sum += n }
    from += 1
  }
  return sum
}
func at(xs: []Item, i: u32) -> u32 {
  if let item = xs[i] {
    if let Coin(n) = item { return n }
    return 0
  }
  return 99
}
func or_key(xs: []Item, i: u32) -> bool => if let Key = xs[i] ?? Key { true } else { false }
test "an index" {
  assert coins(items, 0) == 12 && coins(items, 2) == 7
  assert at(items, 1) == 5 && at(items, 2) == 0 && at(items, 4) == 99
  assert or_key(items, 2) && or_key(items, 9) && !or_key(items, 0)
}
```

A loop with an index, one over a part, and one that writes each element through its address.

```ents
enum Item { Empty, Coin(n: u32), Key }
data items = mut [Empty, Coin(5), Key, Coin(7)]
test "loops" {
  let sum: u32 = 0
  for i, item in items { if let Coin(n) = item { sum += n * i } }
  assert sum == 26
  for item in items[2..] { if let Coin(n) = item { sum += n } }
  assert sum == 33
  for i in items.len {
    let item = &items[i]
    if let Coin(n) = item.* { item.* = if n > 5 { Key } else { Coin(n + 1) } }
  }
  assert if let Coin(n) = items[1] { n == 6 } else { false }
  assert if let Key = items[3] { true } else { false }
}
```

A fixed array of enums is copied whole, into registers and back.

```ents
enum Cell { Free, Taken(by: u8) }
type Board = (rows: [2][2]Cell, turn: u8)
data board: *mut Board = mut ([[Free, Free], [Free, Taken(1)]], 2)
func by(c: Cell) -> u8 => if let Taken(p) = c { p } else { 0 }
test "arrays of enums" {
  board.rows[0][1] = Taken(board.turn)
  let row = board.rows[0]
  board.rows[0] = [Taken(7), Free]
  assert by(row[0]) == 0 && by(row[1]) == 2
  assert by(board.rows[0][0]) == 7 && by(board.rows[0][1]) == 0
  board.rows[1] = row
  assert by(board.rows[1][1]) == 2 && board.turn == 2
  let whole = board.*
  whole.rows[1][0] = Taken(3)
  board.* = whole
  assert by(board.rows[1][0]) == 3 && by(board.rows[0][0]) == 7
}
```

## In data, and after `&`

A literal in memory lays each variant out as its tag, its fields and zeros.

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8, b: u8) }
data palette: *[3]Color = [Blue, Rgb(10, 20, 30), Red]
data one: *Color = Rgb(b: 3, r: 1, g: 2)
test "the bytes" {
  let b = palette as [*]u8
  assert b[0] == 1 && b[1] == 0 && b[4] == 2 && b[5] == 10 && b[7] == 30 && b[8] == 0
  let c = one as [*]u8
  assert c[0] == 2 && c[1] == 1 && c[3] == 3
}
```

```ents
enum Shape { Dot, Circle(r: f32), Named(name: []u8, at: *(x: i32, y: i32)) }
type Part = (shape: Shape, z: i32)
data parts: *[3]Part = [(Dot, 1), (Named("box", &(3, 4)), 2), (Circle(1.5), 3)]
test "strings and addresses in a payload" {
  assert if let Named(name, at) = parts[1].shape { name.len == 3 && (name[0] ?? 0) == 'b' && at.y == 4 } else { false }
  assert if let Circle(r) = parts[2].shape { r == 1.5 } else { false }
  assert parts[2].z == 3
  assert if let Dot = parts[0].shape { true } else { false }
}
```

A part that is computed is stored each time it runs, and the variant's tag with it.

```ents
enum Shape { Dot, Circle(r: u32), Rect(w: u32, h: u32) }
func area(shapes: []Shape) -> u32 {
  let sum: u32 = 0
  for shape in shapes {
    if let Circle(r) = shape { sum += 3 * r * r }
    if let Rect(w, h) = shape { sum += w * h }
  }
  return sum
}
func of(n: u32) -> u32 => area(&[Circle(n), Rect(2, n), if n > 2 { Dot } else { Circle(1) }])
test "a list for a call" { assert of(2) == 19 && of(10) == 320 }
```

A variant is no literal by itself: it is written with its type, or as an element.

```ents
enum Color { Red, Grey(b: u8) }
data a = Red
data b = Grey(3)
data c = mut Grey(3)
func f() -> u32 {
  let p = &Grey(7)
  return 0
}
```

```errors
data value must be a literal (array, string, tuple, or scalar)
data value must be a literal (array, string, tuple, or scalar)
data value must be a literal (array, string, tuple, or scalar)
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
mut goes before a literal (an array, a string, a tuple or a constructor), not before Grey(3)
```

```ents
enum Color { Red, Grey(b: u8) }
data a: *Color = Grey(3)
data spots = mut [Red]
func level(c: Color) -> u8 => if let Grey(b) = c { b } else { 0 }
test "with its type" {
  assert level(a.*) == 3 && level(spots[0]) == 0
  spots[0] = a.*
  assert level(spots[0]) == 3
}
```

A global holds the address of one, or one with addresses in it.

```ents
enum Text { Nothing, Is(s: []u8) }
data texts = mut [Is("one"), Nothing]
global current: *mut Text = &texts[0]
global last: Text = Is("last")
func len(t: Text) -> u32 => if let Is(s) = t { s.len } else { 0 }
test "globals" {
  assert len(current.*) == 3 && len(last) == 4
  last = current.*
  current = &texts[1]
  current.* = Is("a longer one")
  assert len(last) == 3 && len(texts[1]) == 12
}
```

An array that a zero ends lies before the other data (reference 9.0) also where an enum or an optional holds its address.

```ents known-bug=#934
enum Token { End, Word(text: *[!]u8, at: u32) }
data a = [1:u8, 2, 3]
data tokens: *[2]Token = [Word("ab", 1), Word("cd", 2)]
data names: *[2]?*[!]u8 = ["ef", none]
func text(i: u32#2) -> u32 => if let Word(t, _) = tokens[i] { t as u32 } else { 0 }
test "first" {
  let first = a as u32
  assert first == 8 + 3 * 3
  assert text(0) == 8 && text(1) < first
  let name = names[0]
  assert name != none && (name as u32) < first
}
```

## Payloads that hold addresses

A slice that only a pattern's variable holds is one that the program has, so it has a memory (7.3):

```ents known-bug=#989
enum Shape { Dot, Path([]u32) }
func points(s: Shape) -> u32 => if let Path(ps) = s { ps.len } else { 1 }
```

```wat same-wasm
(module
  (memory 1)
  (func $points (param $s_tag i32) (param $s_0 i32) (param $s_1 i32) (result i32)
    (local $ps_ptr i32) (local $ps_len i32)
    (if (result i32) (local.get $s_tag)
      (then
        (local.set $ps_ptr (local.get $s_0))
        (local.set $ps_len (local.get $s_1))
        (local.get $ps_len))
      (else (i32.const 1)))))
```

A pointer, a slice and an optional in a payload are each their registers.

```ents
enum Ref { Nil, One(p: *mut u32), Many(s: []u32), Maybe(o: ?*mut u32) }
data xs = mut [1:u32, 2, 3]
func sum(r: Ref) -> u32 {
  if let One(p) = r { return p.* }
  if let Many(s) = r {
    let sum: u32 = 0
    for x in s { sum += x }
    return sum
  }
  if let Maybe(o) = r { return if let p = o { p.* } else { 100 } }
  return 0
}
test "addresses held" {
  assert sum(One(&xs[1])) == 2 && sum(Many(xs)) == 6 && sum(Many(xs[1..])) == 5
  assert sum(Maybe(none)) == 100 && sum(Maybe(&xs[2])) == 3
  if let One(p) = One(&xs[0]) { p.* = 40 }
  assert xs[0] == 40 && sum(Nil) == 0
}
```

```ents
enum Text { Empty, Is(s: ?[]u8) }
data texts = mut [Is("abc"), Is(none), Empty]
func len(t: *Text) -> u32 {
  if let Is(s) = t.* {
    return 9 when s == none
    return s.len
  }
  return 0
}
test "an optional slice" {
  assert len(&texts[0]) == 3 && len(&texts[1]) == 9 && len(&texts[2]) == 0
  texts[1] = Is("zz")
  assert len(&texts[1]) == 2
}
```

A payload that holds the address of its own enum is a list or a tree.

```ents
enum List { End, Node(n: u32, next: *List) }
data end: *List = End
data three: *List = Node(3, end)
data two: *List = Node(2, three)
data list: *List = Node(1, two)
func sum(l: *List) -> u32 {
  let sum: u32 = 0
  while let Node(n, next) = l.* {
    sum += n
    l = next
  }
  return sum
}
test "a list" { assert sum(list) == 6 }
```

```ents
enum Json { Null, Number(f64), Text([]u8), List([]Json), Fields([](name: []u8, value: Json)) }
data doc: *Json = Fields(&[("a", Number(1.5)), ("b", List(&[Null, Text("xyz"), Number(2.0)]))])
func total(j: Json) -> f64 {
  if let Number(x) = j { return x }
  if let Text(s) = j { return s.len to f64 }
  let sum: f64 = 0.0
  if let List(js) = j { for each in js { sum += total(each) } }
  if let Fields(fs) = j { for f in fs { sum += total(f.value) } }
  return sum
}
test "a tree" { assert total(doc.*) == 6.5 }
```

Two enums name each other, and so do an enum and a struct.

```ents
enum Expr { Num(n: i32), Apply(c: *Call) }
type Call = (op: Op, args: []Expr)
enum Op { Add, Neg, Same(e: *Expr) }
data nine: *Expr = Num(9)
data call: *Expr = Apply(&(Add, &[Num(1), Apply(&(Neg, &[Num(5)])), Apply(&(Same(nine), &[]))]))
func value(e: *Expr) -> i32 {
  if let Num(n) = e.* { return n }
  if let Apply(c) = e.* {
    if let Same(other) = c.op { return value(other) }
    let sum: i32 = 0
    for i in c.args.len {
      if let arg = &c.args[i] { sum += value(arg) }
    }
    return if let Neg = c.op { -sum } else { sum }
  }
  return 0
}
test "a tree of two types" { assert value(nine) == 9 && value(call) == 5 }
```

A literal behind an address in a payload is laid out as the payload's field, in data, in a global and where the program runs, whatever lies in the same bytes for another variant.

```ents
enum E { A(*(i32, u8), []u8), B(u64, ?*i32), C }
data three: *[3]E = [A(&(1, 2), "abc"), B(5, &7), C]
global g: E = B(6, &8)
global h: E = A(&(3, 4), "de")
func value(e: E) -> i32 {
  if let A(q, s) = e { return q.0 * 10 + s.len as i32 }
  if let B(n, r) = e { return (n to i32) * 10 + if let p = r { p.* } else { 0 } }
  return 100
}
func made(x: i8, n: u64) -> i32 {
  let p = &[A(&(x, 1), "xyz"), B(n, &7), B(n, none), C]
  return value(p[0]) + value(p[1]) * 10 + value(p[2]) * 100 + value(p[3])
}
test "each variant has its own" {
  assert value(three[0]) == 13 && value(three[1]) == 57 && value(three[2]) == 100 && value(g) == 68 && value(h) == 32
  assert made(5, 2) == 53 + 270 + 2000 + 100
}
```

What such a literal stores is stored when its field is computed, and the fields are computed in the order they are written.

```ents
enum E { A(p: *(i32, u8), q: *(i32, u8)), B(u64) }
enum F { G(n: u32, p: *(i32, u8)), H(u32) }
func both(a: i32) -> i32 { let v = A(&(a, 1), &(a + 1, 2))  if let A(p, q) = v { return p.0 * 10 + q.0 }  return 0 }
func by_name(a: i32) -> i32 { let v = A(q: &(a, 1), p: &(a + 1, 2))  if let A(p, q) = v { return p.0 * 10 + q.0 }  return 0 }
func beside(a: i32) -> i32 { let v = G(p: &(a, 1), n: a as u32)  if let G(n, p) = v { return n as i32 * 10 + p.0 }  return 0 }
func repeated(a: i32) -> i32 { let v = [G(1, &(a, 1)); 2]  if let G(n, p) = v[1] { return p.0 }  return 0 }
test "stored in a payload" { assert both(3) == 34 && by_name(3) == 43 && beside(3) == 33 && repeated(3) == 3 }
```

A number in a literal that a payload holds the address of is of the type that the variant's field says.

```ents
enum E { A(*(i64, u8)), B(?*u64), D(*(*i64, u8)), F([2]*u64), C }
func f(e: E) -> i64 {
  if let A(p) = e { return p.0 + p.1 as i64 }
  if let B(q) = e { return if let r = q { r.* as i64 } else { -1 } }
  if let D(p) = e { return p.0.* + p.1 as i64 }
  if let F(p) = e { return p[0].* as i64 }
  return -2
}
func pick(c: u32) -> i64 => f(if c == 0 { D(&(&5000000000, 1)) } elif c == 1 { F([&5000000000, &(3:u8)]) } else { C })
test "a number past i32 in a payload" {
  assert f(A(&(5000000000, 1))) == 5000000001 && A(&(5000000000, 1)).f() == 5000000001
  assert f(B(&5000000000)) == 5000000000 && f(B(none)) == -1
  assert pick(0) == 5000000001 && pick(1) == 5000000000 && pick(2) == -2
}
```

## Taken apart in place

A pattern on a place in memory reads the enum once: its names are copies, and a write to the place changes none of them.

```ents
enum Slot { Free, Used(id: u32, left: u32) }
data slots = mut [Used(5, 2)]
func use(s: *mut Slot) -> u32 {
  if let Used(id, left) = s.* {
    s.* = if left > 1 { Used(id, left - 1) } else { Free }
    left += 10
    return id * 100 + left
  }
  return 0
}
test "names are copies" {
  let slot = &slots[0]
  assert use(slot) == 512 && use(slot) == 511 && use(slot) == 0
}
```

```ents
enum Token { End, Num(n: u32), Word(s: []u8) }
type Lexer = (now: Token, count: u32)
data lexer: *mut Lexer = mut (Num(3), 0)
func advance(l: *mut Lexer) {
  l.now = if let Num(n) = l.now { if n == 0 { Word("end") } else { Num(n - 1) } } else { End }
  l.count += 1
}
test "while let on a field" {
  let sum: u32 = 0
  while let Num(n) = lexer.now {
    sum += n
    advance(lexer)
  }
  assert sum == 6 && lexer.count == 4
  assert if let Word(s) = lexer.now { s.len == 3 } else { false }
}
```

A chain that names every variant is complete for a value that stays the same: a variable. A place in memory may be written between two of its tests, so a chain over one is not.

```ents
enum Bit { Off, On(n: u32) }
func held(b: Bit) -> u32 {
  if let Off = b { return 0 } elif let On(n) = b { return n }
}
func loaded(p: *Bit) -> u32 {
  let b = p.*
  if let Off = b { return 0 } elif let On(n) = b { return n }
}
data bit: *Bit = On(4)
test "a copy that is taken apart" { assert held(Off) == 0 && loaded(bit) == 4 }
```

```ents
enum Bit { Off, On(n: u32) }
func f(p: *Bit) -> u32 {
  if let Off = p.* { return 0 } elif let On(n) = p.* { return n }
}
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

## A variant whose parts read and write

The parts of a variant are computed one after another, in the order they are written, and the enum is stored after the last. So a part reads the enum that was there, what a part writes is written before the store, and the address is the one that the statement began with.

```ents
enum E { N, A(u32, u32), B(u32, u32) }
data es = mut [B(1, 2); 2]
func reads() {
  let p = &es[0]
  p.* = A(5, if let B(_, y) = p.* { y } else { 9 })
}
func writes(c: bool) {
  es[1] = A(5, if c {
    es[1] = N
    3
  } else { 4 })
}
test "the second part reads the enum that was there" {
  reads()
  if let A(x, y) = es[0] { assert x == 5 && y == 2 } else { assert false }
}
test "the second part writes the element" {
  writes(true)
  if let A(x, y) = es[1] { assert x == 5 && y == 3 } else { assert false }
}
```

```ents
enum E { N, A(u32, u32), B(u32, u32) }
type S = (k: u32, e: E, j: u32)
data es = mut [N; 2]
data ss: *mut [2]S = mut [(0, N, 0), (0, N, 0)]
func branch(c: bool) {
  let p = &es[0]
  p.* = if c {
    p = &es[1]
    A(5, 3)
  } else { N }
}
test "the value moves the pointer" {
  branch(true)
  if let A(x, y) = es[0] { assert x == 5 && y == 3 } else { assert false }
  if let A(_, _) = es[1] { assert false }
}
test "a part of a struct moves it" {
  let p = &ss[0]
  func moved() -> u32 {
    p = &ss[1]
    return 3
  }
  p.* = (moved(), A(5, moved()), 4)
  assert ss[0].k == 3 && ss[0].j == 4 && ss[1].k == 0 && ss[1].j == 0
  if let A(x, y) = ss[0].e { assert x == 5 && y == 3 } else { assert false }
}
```

A fill computes its value once, as an assignment does, and then stores it into each element.

```ents
enum E { N, A(u32, u32) }
data es = mut [N; 3]
global made: u32 = 0
func next() -> u32 {
  made += 1
  return made
}
test "a part that is computed is computed once" {
  es[..] = A(next(), 7)
  if let A(x, y) = es[2] { assert x == 1 && y == 7 } else { assert false }
  assert made == 1
}
```

A part that is a variable is computed in its turn too: what a later part writes to the variable is not in it.

```ents known-bug=#949
enum E { N, A(u32, u32) }
data es = mut [N; 4]
test "the part written first keeps its value" {
  let x: u32 = 5
  func next() -> u32 {
    x += 1
    return x
  }
  es[..] = A(x, next())
  if let A(a, b) = es[0] { assert a == 5 && b == 6 } else { assert false }
}
```

```ents known-bug=#949
enum E { N, A(u32, u32) }
type S = (k: u32, e: E, j: u32)
data ss: *mut [3]S = mut [(0, N, 0); 3]
test "in a struct that holds the variant" {
  let x: u32 = 5
  func next() -> u32 {
    x += 1
    return x
  }
  ss[..] = (x, A(x, next()), x)
  assert ss[2].k == 5 && ss[2].j == 6
  if let A(a, b) = ss[2].e { assert a == 5 && b == 6 } else { assert false }
}
```

```ents known-bug=#949
enum E { N, K(u32#4, u32) }
data es = mut [N; 4]
data t: *[4]u32 = [10, 20, 30, 40]
func sum(n: u32, c: bool) -> u32 {
  let x = n
  if x < 4 {
    es[..] = K(x, if c {
      x = 1000000
      9
    } else { 8 })
  }
  let r: u32 = 0
  for e in es { if let K(a, _) = e { r += t[a] } }
  return r
}
test "a part with a range has it" { assert sum(1, true) == 80 && sum(3, false) == 160 }
```

## Assigned whole, or not at all

An enum is one of its variants, wherever it is held. So where a field of the variant leaves the statement, by a `break`, a `continue` or a `return` in it, the enum is what it was, with its own tag and its own fields: the tag of one variant beside the fields of another would be no value of the type. What a type says of a field (a `u32#4` that indexes an array of 4, a pointer that is not null) holds in every branch that a pattern takes.

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
data primes = [2:u32, 3, 5, 7]
func picked(c: bool) -> u32 {
  let e = Rect(500, 600)
  loop {
    e = Pick(if c { break } else { 1 }, 2)
    break
  }
  return if let Pick(i, n) = e { primes[i] + n } else { 0 }
}
test "a field that indexes with no test" { assert picked(true) == 0 && picked(false) == 5 }
```

```ents known-bug=#925
enum Shape { Dot, At(p: *u32), Rect(w: u32, h: u32) }
data primes = [2:u32, 3, 5, 7]
func pointed(c: bool) -> u32 {
  let e = Rect(0, 600)
  loop {
    e = At(if c { break } else { &primes[1] })
    break
  }
  return if let At(p) = e { p.* } else { 7 }
}
test "a field that is a pointer" { assert pointed(true) == 7 && pointed(false) == 3 }
```

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32), Text(s: []u8) }
func long(c: bool) -> u32 {
  let e = Rect(500, 600)
  loop {
    e = Text(("abc", if c { break } else { 2 }))
    break
  }
  return if let Text(s) = e { s.len } else { 0 }
}
test "a field that is a slice" { assert long(true) == 0 && long(false) == 2 }
```

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32) }
func last(n: u32) -> u32 {
  let e: Shape = Dot
  for i in n {
    e = Rect(i + 1, if i == 2 { break } else { i * 2 })
  }
  return if let Rect(w, h) = e { w * 10 + h } else { 0 }
}
test "the fields before the one that leaves" { assert last(5) == 22 && last(1) == 10 && last(0) == 0 }
```

```ents
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
func even(n: u32) -> u32 {
  let e = Rect(500, 600)
  let sum: u32 = 0
  for i in n {
    e = if i % 2 == 0 { Pick(2, i) } else { Pick(if i > 2 { continue } else { 3 }, 0) }
    sum += if let Pick(j, k) = e { j * 10 + k } else { 1000 }
  }
  return sum + if let Pick(j, k) = e { j * 100 + k } else { 1000 }
}
test "a continue in a branch" { assert even(1) == 220 && even(2) == 350 && even(4) == 274 }
```

```ents
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
func kept(c: bool) -> u32 {
  let e = Rect(5, 6)
  loop {
    e = if c { break } else { Pick(1, 2) }
    break
  }
  return if let Pick(i, n) = e { i + n } elif let Rect(w, h) = e { w * h } else { 0 }
}
test "a branch that leaves in place of the value" { assert kept(true) == 30 && kept(false) == 3 }
```

It is so in a global and in memory.

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
global shape: Shape = Rect(500, 600)
func pick(c: bool) {
  loop {
    shape = Pick(if c { break } else { 1 }, 2)
    break
  }
}
test "a global" {
  pick(true)
  assert if let Rect(w, h) = shape { w + h == 1100 } else { false }
  pick(false)
  assert if let Pick(i, n) = shape { i + n == 3 } else { false }
}
```

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
data shapes = mut [Dot, Rect(500, 600)]
func pick(p: *mut Shape, c: bool) {
  p.* = Pick(if c { return } else { 1 }, 2)
}
test "in memory" {
  pick(&shapes[1], true)
  assert if let Rect(w, h) = shapes[1] { w + h == 1100 } else { false }
  pick(&shapes[1], false)
  assert if let Pick(i, n) = shapes[1] { i + n == 3 } else { false }
}
```

An enum in a struct or a tuple is assigned whole where one of its own fields leaves. Of the parts beside it no more is said than of any struct's: those before the one that leaves may be assigned or not.

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
type Cell = (shape: Shape, at: u32)
data cells: *mut [2]Cell = mut [(Rect(500, 600), 1), (Dot, 2)]
func local(c: bool) -> u32 {
  let cell = Cell(Rect(500, 600), 1)
  loop {
    cell = (Pick(if c { break } else { 1 }, 2), 3)
    break
  }
  return cell.at + if let Pick(i, n) = cell.shape { i * 10 + n * 100 } else { 0 }
}
func field(c: bool) -> u32 {
  let cell = Cell(Rect(500, 600), 1)
  loop {
    cell.shape = Pick(if c { break } else { 1 }, 2)
    break
  }
  return cell.at + if let Pick(i, n) = cell.shape { i * 10 + n * 100 } else { 0 }
}
func stored(c: bool) -> u32 {
  loop {
    cells[0] = (Pick(if c { break } else { 1 }, 2), 3)
    break
  }
  return cells[0].at + if let Pick(i, n) = cells[0].shape { i * 10 + n * 100 } else { 0 }
}
test "in a struct" {
  assert local(true) == 1 && local(false) == 213
  assert field(true) == 1 && field(false) == 211
  assert stored(true) == 1 && stored(false) == 213
}
```

So is one in an array, one that is a field of another enum, and a function's result.

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
enum Layer { Empty, Filled(shape: Shape, at: u32), Range(low: u32, high: u32, step: u32) }
func area(e: Shape) -> u32 => if let Rect(w, h) = e { w * h } elif let Pick(i, n) = e { i * 10 + n } else { 0 }
func second(c: bool) -> u32 {
  let pair: [2]Shape = [Rect(5, 6), Rect(7, 8)]
  loop {
    pair = [Pick(1, 1), Pick(if c { break } else { 1 }, 2)]
    break
  }
  return area(pair[1])
}
func first(a: bool, b: bool) -> u32 {
  let pair = (Rect(5, 6), Rect(7, 8))
  loop {
    pair = (Pick(if a { break } else { 1 }, 2), Pick(if b { break } else { 1 }, 3))
    break
  }
  return area(pair.0) * 100 + area(pair.1)
}
func layer(c: bool) -> u32 {
  let l = Range(5, 600, 7)
  loop {
    l = Filled(Pick(if c { break } else { 1 }, 2), 3)
    break
  }
  return if let Filled(shape, at) = l { area(shape) + at } elif let Range(low, high, step) = l { low + high + step } else { 0 }
}
func given(c: bool) -> (shape: Shape) {
  shape = Rect(5, 6)
  loop {
    shape = Pick(if c { break } else { 1 }, 2)
    break
  }
}
test "one among others" {
  assert second(true) == 56 && second(false) == 12
  assert first(true, true) == 3056 && first(false, true) % 100 == 56 && first(false, false) == 1213
  assert layer(true) == 612 && layer(false) == 15
  assert area(given(true)) == 30 && area(given(false)) == 12
}
```

```ents known-bug=#925
enum Found { Nothing, At(i: u32) }
func f(c: bool, d: bool) -> u32 {
  let found: Found = Nothing
  loop {
    found = if c { At(if d { break } else { 5 }) } else { Nothing }
    break
  }
  return if let At(i) = found { 10 + i } else { 1 }
}
test "in a branch that is set by itself" { assert f(true, true) == 1 && f(true, false) == 15 && f(false, true) == 1 }
```

The fields are all computed, on the stack, before the first is set.

```ents known-bug=#925
enum Shape { Dot, Rect(w: u32, h: u32) }
func f(n: u32) -> u32 {
  let e: Shape = Dot
  loop { e = Rect(n, if n > 3 { break } else { 4 }) }
  return if let Rect(w, _) = e { w } else { 0 }
}
```

```wat same-wasm
(module (func $f (param $n i32) (result i32)
  (local $e_tag i32) (local $e_0 i32) (local $e_1 i32) (local $w i32)
  (local.set $e_tag (i32.const 0))
  (local.set $e_0 (i32.const 0))
  (local.set $e_1 (i32.const 0))
  (block $break
    (loop $continue
      (i32.const 1)
      (local.get $n)
      (if (result i32) (i32.gt_u (local.get $n) (i32.const 3))
        (then (br $break) (unreachable))
        (else (i32.const 4)))
      (local.set $e_1)
      (local.set $e_0)
      (local.set $e_tag)
      (br $continue)))
  (if (result i32) (local.get $e_tag)
    (then (local.set $w (local.get $e_0)) (local.get $w))
    (else (i32.const 0)))))
```

So nothing is written where a part leaves, and what is known of the fields beside the enum still holds there.

```ents known-bug=#955
enum E { N, A(u32, u32) }
type S = (k: u32, e: E)
func f(p: *mut S, t: *[4]u32, c: bool) -> u32 {
  if p.k < 4 {
    do {
      p.e = A(1, if c { break } else { 2 })
      return 0
    }
    return t[p.k]
  }
  return 1
}
data held: *mut S = mut (2, N)
test "an index that was proven before" {
  assert f(held, &[10, 20, 30, 40], true) == 30
  if let A(_, _) = held.e { assert false }
  assert f(held, &[10, 20, 30, 40], false) == 0
  if let A(x, y) = held.e { assert x == 1 && y == 2 } else { assert false }
}
```

## What a pattern bound is the branch's own

The names are given their values where the pattern is tested. What the branch does to the enum after that, itself, in a function it calls or in one it defers, does not reach them, and neither does it take from what their types say.

```ents
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
data primes = [2:u32, 3, 5, 7]
func assigned(e: Shape) -> u32 {
  if let Pick(i, n) = e {
    e = Rect(500, 600)
    return primes[i] + n
  }
  return 0
}
func nested(e: Shape) -> u32 {
  func widen() { e = Rect(500, 600) }
  if let Pick(i, n) = e {
    widen()
    let sum = primes[i] + n
    return sum + if let Rect(w, _) = e { w } else { 1 }
  }
  return 0
}
test "the enum is written in the branch" { assert assigned(Pick(1, 2)) == 5 && nested(Pick(1, 2)) == 505 }
```

```ents
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
data primes = [2:u32, 3, 5, 7]
data out = mut [0:u32; 4]
global shape: Shape = Pick(2, 5)
func deferred(e: Shape) -> u32 {
  func widen() { e = Rect(700, 1) }
  if let Pick(i, n) = e {
    defer widen()
    out[i] = primes[i] + n
  }
  return if let Rect(w, _) = e { w + out[1] } else { 0 }
}
func held() -> u32 {
  func widen() { shape = Rect(500, 600) }
  if let Pick(i, n) = shape {
    widen()
    return primes[i] + n
  }
  return 0
}
test "in a deferred call, and a global" { assert deferred(Pick(1, 2)) == 705 && held() == 10 && held() == 0 }
```

```ents
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
data primes = [2:u32, 3, 5, 7]
func down(e: Shape) -> u32 {
  let sum: u32 = 0
  while let Pick(i, n) = e {
    sum += primes[i]
    e = if n > 0 { Pick(3, n - 1) } else { Dot }
    sum += i * 100
  }
  return sum
}
func turned(e: Shape) -> u32 {
  if let Rect(w, h) = e {
    e = Rect(h, w)
    if let Rect(a, b) = e {
      e = Dot
      return w * 1000 + h * 100 + a * 10 + b
    }
  }
  return 0
}
test "in a loop, and one in another" { assert down(Pick(1, 1)) == 410 && turned(Rect(1, 2)) == 1221 }
```

A comparison of a name is of the name: the enum it came from says nothing of it any more. And a name can be written as any variable.

```ents
enum Shape { Dot, Rect(w: u32, h: u32), Pick(i: u32#4, n: u32) }
data primes = [2:u32, 3, 5, 7]
func compared(e: Shape) -> u32 {
  if let Rect(w, h) = e {
    return 1 when w >= 4
    e = Rect(100, h)
    return primes[w]
  }
  return 0
}
func written(e: Shape) -> u32 {
  if let Pick(i, n) = e {
    n = 7
    i = 3
    return primes[i] + n + if let Pick(j, m) = e { j + m } else { 0 }
  }
  return 0
}
test "the names" { assert compared(Rect(2, 7)) == 5 && compared(Rect(4, 0)) == 1 && written(Pick(1, 1)) == 16 }
```

```ents
enum Shape { Dot, Rect(w: u32, h: u32), Text(s: []u8) }
func f(e: Shape) -> u32 {
  func swap() -> bool {
    e = Text("abc")
    return false
  }
  return if let Dot = e { 1 } elif swap() { 2 } elif let Text(s) = e { s.len } elif let Rect(w, _) = e { w } else { 4 }
}
test "a chain reads the enum at each of its tests" { assert f(Rect(9, 2)) == 3 && f(Dot) == 1 }
```

## Where every branch leaves

An `if` whose branches all leave gives no value, so it stands where an enum goes, or a field of one, as it does for a value of any type.

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8) }
func made(c: bool) -> Color {
  let e: Color = if c { return Red } else { return Rgb(1, 2) }
  return e
}
func inside(c: bool) -> Color => Rgb(1, if c { return Red } else { return Blue })
func given(c: bool) -> u32 {
  let e: Color = Rgb(if c { return 1 } else { return 2 }, 3)
  return if let Rgb(r, _) = e { r } else { 9 }
}
func none_is_set(n: u32) -> u32 {
  let e: Color = Red
  let passes: u32 = 0
  for i in n {
    e = if i == 1 { break } else {
      passes += 1
      continue
    }
  }
  return if let Red = e { passes } else { 9 }
}
func trapped(c: bool) -> Color => if c { unreachable } else { unreachable }
test "each leaves" {
  assert if let Red = made(true) { true } else { false }
  assert if let Rgb(r, g) = made(false) { r == 1 && g == 2 } else { false }
  assert if let Blue = inside(false) { true } else { false }
  assert given(true) == 1 && given(false) == 2 && none_is_set(5) == 1
}
```

```ents
enum Color { Red, Blue, Rgb(r: u8, g: u8) }
func f(e: Color) -> u32 {
  let n: u32 = if let Red = e { return 1 } elif let Blue = e { return 2 } elif let Rgb(r, _) = e { return r }
  return n
}
test "a chain that names every variant" { assert f(Red) == 1 && f(Blue) == 2 && f(Rgb(9, 1)) == 9 }
```

## What is refused of one in memory

```ents
enum Color { Red, Grey(b: u8) }
func f(p: *Color, q: *mut Color, many: [*]Color, s: []Color) {
  p.* = Red
  q.* = 3
  q.*.b = 4
  many.* = Red
  s[0] = Red
  let w: *[!]Color = p
  let n = p.* as u32
}
```

```errors
cannot write through const pointer — use *mut for mutable access
cannot assign int(3) to Color
no field 'b' on type Color: take a variant apart with if let
cannot use .* on [*]Color - use [0] to access the first element
cannot write through const pointer — use *mut for mutable access
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)
cannot write through const slice — use []mut for mutable access
*[!]Color: the elements of a terminated array are integers or pointers, which end it where they are zero
cannot assign *Color to *[!]Color
cannot cast Color to u32: an enum is no number; take it apart with if let
```

```ents
enum Color { Red, Grey(b: u8) }
func f(p: *Color) -> u8 {
  let c = p.*
  let q = &c
  if let Grey(b) = p { return b }
  if let Blue(b) = p.* { return b }
  return p.b
}
```

```errors
'c' has no address: a variable is held in registers
cannot take *Color apart with the variant pattern Grey: take apart what it points to, p.*
Color has no variant 'Blue': its variants are Red and Grey
no field 'b' on type *Color
```

An enum holds none of itself but behind an address.

```ents
enum List { End, Node(n: u32, next: List) }
enum Tree { Leaf, Fork([2]Tree) }
enum Fine { One, Two(*[2]Fine) }
```

```errors
type 'List' contains itself: a type can only refer to itself through a pointer or a slice
type 'Tree' contains itself: a type can only refer to itself through a pointer or a slice
```

## What waits

What a host sees of an enum waits for the milestone that brings modules.

```ents
export enum Shape { Dot, Circle(r: f32) }
```

An enum is no address, so none is made optional.

```ents
enum Color { Red, Grey(b: u8) }
func f(c: ?Color) -> u8 => 0
```

```errors
cannot make Color optional: only a pointer or a slice has a none
```

<!-- spec:end -->
