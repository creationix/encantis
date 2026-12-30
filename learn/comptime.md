---
image: /site/share.png
---
# Comptime

<!-- spec:begin compile -->

A parameter marked `comptime` is given when the program is compiled, not when it runs. The function is compiled once for each distinct value it's given: each copy is a plain function with that value written in, exactly as if you had written it by hand. That one idea gives Encantis generic functions, generic types, sizes known in advance, and callbacks with no indirect calls.

## Types as parameters

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

test "one function, three copies" {
  assert larger(3:u32, 9) == 9
  assert larger(-4:i64, -9) == -4
  assert larger(2.5:f64, 1.5) == 2.5
}
```

`T` is found from the arguments, so the calls don't name it, though `larger(u32, 3, 9)` works too. An argument with no type of its own, like `2.5`, can't say what `T` is, so one of them is given a type. Each type gets its own copy of `larger`, with its own comparison: `i32.gt_u` for `u32`, `i64.gt_s` for `i64`, `f64.gt` for `f64`. A copy is only made when something calls it, so a generic nobody uses costs nothing.

`T: ord` says what `larger` needs of its type: values that can be put in order. The body is checked once, where it's written, against that: with `comptime T: type` the `>` would be an error there, `'>' needs T to be ord`. Use `eq` for equality, `ord` for ordering too, and `int` or `float` for arithmetic. Both arithmetic classes include `ord`, which includes `eq`. Only `int` gives you `%` and the bitwise operators. Only `float` gives you `sqrt`. A call with a type outside the class is an error at the call: `larger` of two `Point` structs is `'larger' needs T: ord, and Point is not ord`.

## Generic types

A function that takes types and returns a `type` is a generic type. `Pair(f32, u8)` is the struct its body describes.

```ents
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)

func swapped(comptime A: type, comptime B: type, p: Pair(A, B)) -> Pair(B, A) =>
  Pair(B, A)(p.second, p.first)

test "generic types" {
  let p = Pair(f32, u8)(1.5, 7)
  let q = swapped(p)
  assert q.first == 7 && q.second == 1.5
}
```

A `Pair(f32, u8)` is an `f32` and a `u8` in registers, like any struct of those fields. The library's `Vec(T)` is written this way, and so are `Set(K, hash, eq)` and `Map(K, V, hash, eq)`, which also take the key's hash and equality as functions (below): a set is made with them, `hashset(u32, 4, hash_u32, eq_u32)`, and its operations find them in its type.

## Numbers as parameters

A `comptime` parameter can be a number. That's how a function takes an array of any fixed size and still has every index proven.

```ents
// i counts below n, so it indexes a *[n]f32 with no check.
func dot(comptime n: u32, a: *[n]f32, b: *[n]f32) -> (sum: f32) {
  sum = 0.0
  for i in n {
    sum += a[i] * b[i]
  }
}

data x = [1.0:f32, 2.0, 3.0]
data y = [4.0:f32, 5.0, 6.0]
data u = [1.0:f32, 0.0, 0.0, 1.0]

test "sizes known in advance" {
  assert dot(x, y) == 32.0
  assert dot(u, u) == 2.0
}
```

`n` is found from the array types: `dot(x, y)` is the copy for 3, and `dot(u, u)` the copy for 4. In each copy `n` is a constant of its type, `3:u32` in the copy for 3, just as if you had written that there: so the loop's count and the bounds of the arrays agree and nothing needs checking, and `n` does what a `u32` constant does: its arithmetic wraps, and its range is its value, so `3:u32` fits a `u8` and `300:u32` doesn't.

## Functions as parameters

A `comptime` parameter can be a function. The copy calls it directly: no function pointer, no table, no `call_indirect`. It's a function declared at module level, since a nested one can only be called.

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  for i, x in xs {
    let hole = &xs[i]
    let ahead = xs[..i]                  // sorted by now
    while ahead.len > 0 && before(x, ahead[ahead.len - 1]) {
      let last = &ahead[ahead.len - 1]
      hole.* = last.*                    // up one, into the hole
      hole = last
      ahead = ahead[..ahead.len - 1]
    }
    hole.* = x
  }
}

func ascending(a: i32, b: i32) -> bool => a < b

func descending(a: i32, b: i32) -> bool => a > b

test "functions as parameters" {
  data a = mut [3:i32, -1, 2]
  sort(a, ascending)
  assert a[0] == -1 && a[2] == 3
  sort(a, descending)
  assert a[0] == 3 && a[2] == -1
}
```

`sort(a, ascending)` is a copy of `sort` with `ascending` written in where `before` is called. `sort(a, descending)` is a second copy, with `descending` written in.

## Why it's called comptime

Other languages call these generics or templates. Encantis calls them comptime because the parameters are values the compiler knows: types, numbers and functions, all handled the same way, by substitution. There's no runtime type information, boxing or dictionary of methods. What a generic function compiles to is the function you'd have written for that one case.

## What it compiles to

Each copy is a wasm function of its own, named after the values it was given: `$larger<u32>`, `$larger<f64>`, `$first<3>`, `$apply<i32|inc>`. Its instructions are those of its types, a comptime number is an `i32.const` in it, and a comptime function is a plain `call`. The call of a generic is a `call` of its copy. Nothing is looked up when the program runs, and a generic nothing calls isn't in the module.

```ents
func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

export func big_u32(a: u32, b: u32) -> u32 => larger(a, b)
export func big_f64(a: f64, b: f64) -> f64 => larger(a, b)

func first(comptime n: u32, a: *[n]f32) -> f32 => a[n - 1]
data x = [1.0:f32, 2.0, 3.0]
export func last() -> f32 => first(x)

func apply(comptime T: type, a: T, comptime f: (T) -> T) -> T => f(a)
func inc(a: i32) -> i32 => a + 1
export func two(a: i32) -> i32 => apply(a, inc)
```

```wat
(func $larger<f64> (param $a f64) (param $b f64) (result f64)
  (if (result f64) (f64.gt (local.get $a) (local.get $b)) (then (local.get $a)) (else (local.get $b))))
(func $larger<u32> (param $a i32) (param $b i32) (result i32)
  (if (result i32) (i32.gt_u (local.get $a) (local.get $b)) (then (local.get $a)) (else (local.get $b))))
(func $big_u32 (param $a i32) (param $b i32) (result i32)
  (call $larger<u32> (local.get $a) (local.get $b)))
(func $first<3> (param $a i32) (result f32)
  (f32.load (i32.add (local.get $a) (i32.const 8))))
(func $last (result f32)
  (call $first<3> (i32.const 8)))
(func $apply<i32|inc> (param $a i32) (result i32)
  (call $inc (local.get $a)))
```

`a[n - 1]` in `$first<3>` is an index of 2, known to be in the array: no check, and its 8 bytes are one constant.

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `func larger(comptime T: ord, ...)`, called with `u32` and `f64` | `$larger<u32>` and `$larger<f64>`, each with its own `gt` ([more](wasm.md#generics-are-one-function-per-instance)) | free |
| `larger(a, b)` | `call $larger<u32>` | free |
| a generic nothing calls | nothing in the module | free |
| `comptime n: u32`, `a: *[n]f32` | `n` as an `i32.const`, and indexes below `n` with no check | free |
| `comptime f: (T) -> T`, `f(a)` | `call $inc`: no table, no `call_indirect` ([more](wasm.md#functions-given-at-compile-time-are-direct-calls)) | free |
| `Pair(f32, u8)`, `Vec(T)` | the struct's fields, as any struct of those types | free |
| `x to T` in a generic, with `T: int` or `T: float` | the conversion each copy's type needs, or nothing | one |

Next: [modules and the host](modules.md).

<!-- spec:end -->
