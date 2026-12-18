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

One named result is just one value. The caller of `sum` gets a `u32`. The assignment to `total` matters because `+=` reads the old value.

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
func count_over(xs: []u32, limit: u32) -> u32 {
  let n: u32 = 0
  func note(x: u32) {
    if x > limit { n += 1 }
  }
  for x in xs { note(x) }
  return n
}

test "a nested function" {
  assert count_over(&[3, 9, 12, 1], 5) == 2
}
```

A nested function is seen from its declaration to the end of its block: it can call itself and the nested functions declared before it, but it can't declare a function of its own. It can only be called: it can't be stored, returned or given to a compile-time parameter, so it never outlives the call it's in. That's why it costs nothing: it compiles to a plain WebAssembly function, with no closure object, table or indirect call. The variables it uses are passed to it as parameters, and the ones it changes come back as results: `note(x)` above is `(call $count_over.note (local.get $x) (local.get $limit) (local.get $n)) (local.set $n)`.

Next: [memory, pointers and slices](memory.md).

<!-- spec:end -->
