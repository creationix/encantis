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
  lo = xs[0] ?? 0.0
  hi = lo
  for x in xs {
    lo = min(lo, x)
    hi = max(hi, x)
  }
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

So a function that finds a record in memory returns a pointer to it, not the struct. `-> Land` would load all three fields at each call, even where the caller reads one; `-> *mut Land` is the address, and `danger` loads `incoming` alone, one `i32.load offset=5`:

```ents
type Land = (owner: u8, troops: u32, incoming: u32)

data lands = mut [Land(1, 10, 0), Land(2, 5, 3)]

func land(i: u32#2) -> *mut Land => &lands[i]

export func danger(i: u32#2) -> u32 => land(i).incoming

test "a pointer to a record in memory" {
  let first = land(0)
  first.incoming = 4
  assert danger(0) == 4 && danger(1) == 3
}
```

A struct in registers is for values you compute, such as a point's math; a pointer is for a record that lives in memory.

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

## What it compiles to

A struct, a tuple and an enum in registers have no wasm form of their own: they are their fields, one wasm value each, named `$p_x`, `$p_y`. A struct parameter is a parameter per wasm value of its fields, a struct result a result per value, and building one puts them on the stack: an `Item`, a slice and a `u16`, is three `i32`s, `$item_name_ptr`, `$item_name_len` and `$item_price`. Through a pointer, a field is one load at its offset. An enum is an `i32` tag, the number of its variant in the order they're declared (`Circle` 0, `Rect` 1, `Empty` 2), and a slot for each value of its largest variant: a `Shape` is the three parameters `$s_tag`, `$s_0` and `$s_1`. `if let` is an `i32.eq` on the tag. A method call is a `call` with the receiver's fields first.

```ents
type Point = (x: f32, y: f32)
type Item = (name: []u8, price: u16)

enum Shape {
  Circle(r: f32)
  Rect(w: f32, h: f32)
  Empty
}

export func midpoint(a: Point, b: Point) -> Point =>
  Point((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)

export func price(item: *Item) -> u16 => item.price

export func area(s: Shape) -> f32 => if let Circle(r) = s {
  3.14159 * r * r
} elif let Rect(w, h) = s {
  w * h
} elif let Empty = s {
  0.0
}

export func twice(p: Point) -> Point => p.add(p)
func add(a: Point, b: Point) -> Point => Point(a.x + b.x, a.y + b.y)
```

```wat
(func $midpoint (param $a_x f32) (param $a_y f32) (param $b_x f32) (param $b_y f32) (result f32 f32)
  (f32.div (f32.add (local.get $a_x) (local.get $b_x)) (f32.const 2))
  (f32.div (f32.add (local.get $a_y) (local.get $b_y)) (f32.const 2)))
(func $price (param $item i32) (result i32)
  (i32.load16_u offset=8 (local.get $item)))
(func $area (param $s_tag i32) (param $s_0 f32) (param $s_1 f32) (result f32)
  (local $r f32)
  (local $w f32)
  (local $h f32)
  (if (result f32) (i32.eq (local.get $s_tag) (i32.const 0))
    (then (local.set $r (local.get $s_0)) (f32.mul (f32.mul (f32.const 3.141590118408203) (local.get $r)) (local.get $r)))
    (else (if (result f32) (i32.eq (local.get $s_tag) (i32.const 1))
      (then (local.set $w (local.get $s_0)) (local.set $h (local.get $s_1)) (f32.mul (local.get $w) (local.get $h)))
      (else (if (result f32) (i32.eq (local.get $s_tag) (i32.const 2))
        (then (f32.const 0))
        (else (unreachable))))))))
(func $twice (param $p_x f32) (param $p_y f32) (result f32 f32)
  (call $add (local.get $p_x) (local.get $p_y) (local.get $p_x) (local.get $p_y)))
```

The last `else` of `area` can't run: the chain names every variant. It's there because wasm wants every `if` that gives a value to have an `else`. It can be reached from outside, though: the host passes `area` the tag as a plain `i32`, unchecked, and a tag of 3 or more traps there.

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `p: Point` as a parameter, a result, a `let` | a wasm value per field: `$p_x`, `$p_y` ([more](wasm.md#structs-tuples-and-fixed-arrays)) | free |
| `p.x` on a value | `local.get $p_x` | free |
| `Point(a, b)`, `(lo, hi)` | the fields on the stack | free |
| `let (lo, hi) = f()`, `(a, b) = (b, a)` | `local.set`s from the stack | free |
| `item.price` through a `*Item` | `i32.load16_u offset=8`: one load of the field only | one |
| `-> *Land` returning `&lands[i]` | the address: each caller loads only the fields it reads, where `-> Land` loads them all | free |
| `pos[i] = Face(place(a), place(b), place(c))`, a `Face` of three `P`s from `-> P` calls | eight of the nine results set to locals, then nine stores: a store takes its address first. `put(&pos[k], place(a))`, with `func put(at: *mut P, p: P)`, passes them straight on | several |
| `type T = extern (...)` | the same loads, at C's aligned offsets | free |
| an enum value | an `i32` tag and a slot per value of the largest variant ([more](wasm.md#enums)) | several |
| `if let Circle(r) = s` | `i32.eq` on the tag, an `if`, and `local.set`s for the fields | several |
| an `if let` chain naming every variant, as a value | the same, ending in `(else (unreachable))` | check |
| `a.add(b).scale(2.0)` | two calls, `call $add`, then `call $scale` on its results: no struct in memory ([more](wasm.md#functions)) | free |

Next: [comptime](comptime.md).

<!-- spec:end -->
