---
image: /site/share.png
---
# Functions

<!-- spec:begin compile -->

## Parameters and results

A function names its parameters with their types, and gives its result type after `->`. A body is a block, or `=>` and one expression.

```ents
func area(w: f32, h: f32) -> f32 {
  return w * h
}

func perimeter(w: f32, h: f32) -> f32 => 2.0 * (w + h)

func fact(n: u64) -> u64 => if n <= 1 { 1 } else { n * fact(n - 1) }

test "functions" {
  assert area(3.0, 4.0) == 12.0
  assert perimeter(3.0, 4.0) == 14.0
  assert fact(10) == 3628800
}
```

Each becomes one WebAssembly function with the same parameters and result, and a call is a direct `call`.

## Several results

WebAssembly functions can return several values, and so can Encantis functions. The results are a tuple, and `let (q, r) = ...` takes them apart by position.

```ents
func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)

func minmax(xs: []i32) -> (lo: i32, hi: i32) {
  lo = xs[0] ?? 0
  hi = lo
  for x in xs {
    lo = min(lo, x)
    hi = max(hi, x)
  }
}

test "several results" {
  let (q, r) = divmod(17, 5)
  assert q == 3 && r == 2
  let (lo, hi) = minmax(&[4, -2, 9])
  assert lo == -2 && hi == 9
}
```

No memory is involved. `divmod` returns two `i32`s on the WebAssembly stack, and the caller pops them into two locals.

A caller can use `divmod(17, 5).q`. Inside a block the names in the signature also declare local variables. In `minmax` we give both a value before the loop, so even an empty slice has an answer. Reaching the closing brace or writing a bare `return` returns them in order. A `return value` gives the answer directly. In every case the answer is saved before deferred calls run.

One named result is just one value. The caller of `sum` gets a `u32`. Name the result whenever a function builds it in a variable: the name takes the place of a `let` at the start and a `return total` at the end. The assignment to `total` matters because `+=` reads the old value.

```ents
func sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs { total += x }
}

test "one named result" {
  assert sum(&[3, 5]) == 8
}
```

## Early returns

In a block, use `return` wherever the answer is ready. A final expression on its own would be discarded. Here the loop returns the index as soon as it finds a zero byte.

```ents
func strlen(s: []u8) -> u32 {
  for i, b in s {
    return i when b == 0
  }
  return s.len
}

test "early returns" {
  assert strlen("abc") == 3
  assert strlen(&[104, 105, 0, 33]) == 2
}
```

## Exports

A function is private to its module unless it's exported. `export func` makes it callable from the host under its own name, and `export "name" func` gives it another name. A function the host never calls doesn't need to be exported, and `-O` or `--release` removes one that nothing calls.

```ents
export func add(a: i32, b: i32) -> i32 => a + b

export "_start" func main() {
  add(1, 2)
}
```

## One function per name

A name is one function. Two functions for two types take two names, and a call says which one it means:

```ents
func describe_u32(x: u32) -> u8 => 'u'
func describe_f64(x: f64) -> u8 => 'f'

test "each name is one function" {
  assert describe_u32(3) == 'u'
  assert describe_f64(2.5) == 'f'
}
```

A generic that works on several types and needs a function for each, such as a hash for its keys, takes it as a compile-time parameter (see [comptime](comptime.md)).

## Nested functions

A function declared inside another can read and change the variables of the function around it that are declared before it.

```ents
func count_over(xs: []u32, limit: u32) -> (n: u32) {
  n = 0
  func note(x: u32) {
    if x > limit { n += 1 }
  }
  for x in xs { note(x) }
}

test "a nested function" {
  assert count_over(&[3, 9, 12, 1], 5) == 2
}
```

A nested function is seen from its declaration to the end of its block: it can call itself and the nested functions declared before it, but it can't declare a function of its own. It can only be called: it can't be stored, returned or given to a compile-time parameter, so it never outlives the call it's in. That's why it costs nothing: it compiles to a plain WebAssembly function, with no closure object, table or indirect call. The variables it uses are passed to it as parameters, and the ones it changes come back as results: `note(x)` above is `(call $count_over.note (local.get $x) (local.get $limit) (local.get $n)) (local.set $n)`.

## Inline functions

`inline func` makes each call of a function its body, put in where the call is, with no call at all. The function is still checked once, as any function is, and each argument is still evaluated once, into its parameter. Use it for a small function on a hot path, such as a step of an inner loop, where you would otherwise copy its body in by hand: its bytes are then at every call, where an ordinary function has them once.

```ents
inline func clamp(x: i32, lo: i32, hi: i32) -> i32 {
  return lo when x < lo
  return hi when x > hi
  return x
}

func level(raw: i32) -> i32 => clamp(raw / 4, 0, 255)

test "an inline function" {
  assert level(-8) == 0
  assert level(2000) == 255
  assert level(400) == 100
}
```

An inline function can be generic, a method (`raw.clamp(0, 255)`), or given for a compile-time parameter, and each of those calls is put in too. It can't call itself, directly or through other inline functions, since that would never end; it can call ordinary functions. One that nothing calls compiles to nothing.

## What it compiles to

A function is a wasm `func`, a parameter is a wasm `param` (a struct one per field, a slice two), and the results are its wasm results, several at once where there are several. A call by name, a method call `p.dist2(q)` and a nested function are each a plain `call`. A nested function takes the variables it uses as extra parameters, and gives back the ones it changes as extra results. A call of an inline function is no call: its arguments go into locals of the caller, and its body follows, in a `block` only where a `return` before its last statement leaves it.

```ents
type Point = (x: f32, y: f32)

export func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)

export func dist2(a: Point, b: Point) -> f32 {
  let d = Point(a.x - b.x, a.y - b.y)
  return d.x * d.x + d.y * d.y
}
export func near(p: Point) -> bool => p.dist2(Point(0.0, 0.0)) < 1.0

export func count_over(xs: []u32, limit: u32) -> (n: u32) {
  n = 0
  func note(x: u32) {
    if x > limit { n += 1 }
  }
  for x in xs { note(x) }
}
```

```wat
(func $divmod (param $a i32) (param $b i32) (result i32 i32)
  (i32.div_u (local.get $a) (local.get $b))
  (i32.rem_u (local.get $a) (local.get $b)))
(func $dist2 (param $a_x f32) (param $a_y f32) (param $b_x f32) (param $b_y f32) (result f32)
  (local $d_x f32)
  (local $d_y f32)
  (local.set $d_x (f32.sub (local.get $a_x) (local.get $b_x)))
  (local.set $d_y (f32.sub (local.get $a_y) (local.get $b_y)))
  (f32.add (f32.mul (local.get $d_x) (local.get $d_x)) (f32.mul (local.get $d_y) (local.get $d_y))))
(func $near (param $p_x f32) (param $p_y f32) (result i32)
  (f32.lt (call $dist2 (local.get $p_x) (local.get $p_y) (f32.const 0) (f32.const 0)) (f32.const 1)))
(func $count_over.note (param $x i32) (param $limit i32) (param $n i32) (result i32)
  (if (i32.gt_u (local.get $x) (local.get $limit))
    (then (local.set $n (i32.add (local.get $n) (i32.const 1)))))
  (local.get $n))
```

A `return` that ends a body is no `return` instruction: its value is left where the function ends, which is what a wasm function gives back. A named result is a local, and the end of the body leaves it there the same way, so `sum` above is the same function as one with a `let` and a `return`, to the byte:

```ents
export func sum(xs: []u32) -> (total: u32) {
  total = 0
  for x in xs { total += x }
}
```

```ents same-wasm
export func sum(xs: []u32) -> u32 {
  let total: u32 = 0
  for x in xs { total += x }
  return total
}
```

A call of an inline function is its body written out, with a `let` for each parameter, to the byte:

```ents
inline func dist2(x: i32, y: i32) -> i32 => x * x + y * y

export func near(x0: i32, y0: i32) -> bool {
  return dist2(x0 - 3, y0) < 25
}
```

```ents same-wasm
export func near(x0: i32, y0: i32) -> bool {
  let x = x0 - 3
  let y = y0
  return x * x + y * y < 25
}
```

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `func f(p: Point, s: []u8)` | `(param $p_x f32) (param $p_y f32) (param $s_ptr i32) (param $s_len i32)` ([more](wasm.md#types-are-wasm-values)) | free |
| `-> (q: u32, r: u32)` | `(result i32 i32)`: two values on the stack, no memory | free |
| `-> (total: u32)`, assigned, then the end of the body | a local and a `local.get` at the end, as `return total` | free |
| `f(x)`, `x.f()` | `call $f`, as written by hand ([more](wasm.md#functions)) | free |
| a nested function that changes `n` | `call` with `n` as a parameter, then `local.set $n` from its result | several |
| `return x when c` | `(if c (then x (return)))` | one |
| `export func f` | `(export "f" (func $f))` | free |
| an export that takes a pointer or a slice | an `%entry` function that checks it once, then calls `f`; none for a `?[*]T` or `?*[!]T`, which has nothing to check ([more](wasm.md#the-module)) | check |
| a function nothing calls | still in the module, until `-O` or `--release` removes it | free |

Next: [memory, pointers and slices](memory.md).

<!-- spec:end -->
