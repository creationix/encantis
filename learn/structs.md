---
image: /site/share.png
---
# Structs, tuples and enums

<!-- spec:begin compile -->

## Structs

A struct type is a list of named fields. `type` gives it a name, and the name called like a function builds one.

```ents
type Point = (x: f32, y: f32)

func midpoint(a: Point, b: Point) -> Point =>
  Point((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)

func length2(p: Point) -> f32 => p.x * p.x + p.y * p.y

test "structs" {
  let m = midpoint(Point(0.0, 0.0), Point(4.0, 2.0))
  assert m.x == 2.0 && m.y == 1.0
  assert length2(Point(3.0, 4.0)) == 25.0
}
```

A struct is a value, and like every value it lives in registers. A `Point` is two `f32`s: as a parameter it's two WebAssembly parameters, as a result two results, and as a variable two locals. `midpoint` compiles to a function of four `f32` parameters and two `f32` results, with no memory, no pointer and no copy. `m.x` is just a local.

## Tuples

A tuple is a struct whose fields have no names: `(u32, u32)`, built as `(1, 2)`. Function results are tuples, and `let` takes one apart by position, with the names in parentheses. A struct can be taken apart by field name too.

```ents
type Point = (x: f32, y: f32)

func bounds(xs: []f32) -> (lo: f32, hi: f32) {
  let lo = xs[0] ?? 0.0
  let hi = lo
  for x in xs {
    lo = min(lo, x)
    hi = max(hi, x)
  }
  return (lo, hi)
}

test "taking values apart" {
  let (lo, hi) = bounds(&[2.0, 7.0, -1.0])
  assert lo == -1.0 && hi == 7.0
  let (x:, y: up) = Point(3.0, 5.0)
  assert x == 3.0 && up == 5.0
}
```

`let (x:, y: up) = ...` binds the field `x` as `x` and the field `y` as `up`. Without `let`, the same pattern assigns to variables that already exist: `(lo, hi) = (hi, lo)` swaps them.

## Structs in memory

In memory, a struct is laid out field after field. A table of structs in `data` is laid out when the program is compiled, strings and all, and a pointer to a struct reads one field at a time.

```ents
type Item = (name: []u8, price: u16)

data menu = [
  Item("tea", 300),
  Item("coffee", 350),
  Item("cake", 425),
]

func total(items: *[3]Item) -> u32 {
  let sum: u32 = 0
  for i in 3 {
    sum += items[i].price
  }
  return sum
}

test "a table of structs" {
  assert total(menu) == 1075
  assert menu[1].name.len == 6
  assert (menu[2].name[0] ?? 0) == 'c'
}
```

`items[i].price` is one 16-bit load, from the address of the element plus the offset of `price`. Only the field you read is loaded.

There is no padding between fields: `Item` is 10 bytes, `price` right after the 8 of `name`. When something else reads the memory in place, a WASI host or C compiled to wasm, declare the struct `extern` to lay it out as C does, each field aligned:

```ents
type Fdstat = extern (filetype: u8, flags: u16, rights: u64)

test "C's layout" {
  assert sizeof(Fdstat) == 16    // filetype at 0, flags at 2, rights at 8
}
```

## Enums

An enum is one of several variants, and each variant can carry fields. `if let` and `elif let` take it apart.

```ents
enum Shape {
  Circle(r: f32)
  Rect(w: f32, h: f32)
  Empty
}

func area(s: Shape) -> f32 => if let Circle(r) = s {
  3.14159 * r * r
} elif let Rect(w, h) = s {
  w * h
} elif let Empty = s {
  0.0
}

func is_round(s: Shape) -> bool {
  if let Circle(r) = s { return r > 0.0 }
  return false
}

test "enums" {
  assert area(Rect(2.0, 3.0)) == 6.0
  assert area(Empty) == 0.0
  assert is_round(Circle(1.0))
  assert !is_round(Rect(1.0, 1.0))
}
```

A `Shape` in registers is a tag and room for its largest variant: an `i32` and two `f32`s. Each `if let` tests the tag. A chain of them with no `else` that names every variant of the same value is a value by itself, as in `area`: the compiler knows one branch always runs. Add a variant and every such chain stops compiling until it handles it. With an `else`, or a single `if let`, you take only the variants you care about, as `is_round` does.

## Methods

`x.f(a)` calls `f(x, a)` when `x` has no field named `f`. There are no classes and no method declarations: any function whose first parameter fits can be called this way. It reads well for chains of calls.

```ents
type Vec2 = (x: f32, y: f32)

func add(a: Vec2, b: Vec2) -> Vec2 => Vec2(a.x + b.x, a.y + b.y)
func scale(v: Vec2, k: f32) -> Vec2 => Vec2(v.x * k, v.y * k)
func dot(a: Vec2, b: Vec2) -> f32 => a.x * b.x + a.y * b.y

test "methods are calls" {
  let v = Vec2(1.0, 2.0).add(Vec2(3.0, 4.0)).scale(2.0)
  assert v.x == 8.0 && v.y == 12.0
  assert v.dot(Vec2(1.0, 0.0)) == 8.0
}
```

Next: [comptime](comptime.md).

<!-- spec:end -->
