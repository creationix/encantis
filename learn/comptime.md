---
image: /site/share.png
---
# Comptime

<!-- spec:begin compile -->

A parameter marked `comptime` is given when the program is compiled, not when it runs. The function is compiled once for each distinct value it's given: each copy is a plain function with that value written in, exactly as if you had written it by hand. That one idea gives Encantis generic functions, generic types, sizes known in advance, callbacks with no indirect calls, and code chosen while compiling.

## Types as parameters

```ents
func larger(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }

test "one function, three copies" {
  assert larger(3:u32, 9) == 9
  assert larger(-4:i64, -9) == -4
  assert larger(2.5:f64, 1.5) == 2.5
}
```

`T` is found from the arguments, so the calls don't name it, though `larger(u32, 3, 9)` works too. An argument with no type of its own, like `2.5`, can't say what `T` is, so one of them is given a type. Each type gets its own copy of `larger`, with its own comparison: `i32.gt_u` for `u32`, `i64.gt_s` for `i64`, `f64.gt` for `f64`. A copy is only made when something calls it, so a generic nobody uses costs nothing.

The body is checked for each type it's used with. `larger` of two `Point` structs is an error that names the operator, the copy and the call it came from: `'>' cannot be applied to Point and Point, in larger(T = Point)`, then `required from` the line of the call.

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

A `Pair(f32, u8)` is an `f32` and a `u8` in registers, like any struct of those fields. The library's `Vec(T)`, `Set(K)` and `Map(K, V)` are written this way.

## Numbers as parameters

A `comptime` parameter can be a number. That's how a function takes an array of any fixed size and still has every index proven.

```ents
// i counts below n, so it indexes a *[n]f32 with no check.
func dot(comptime n: u32, a: *[n]f32, b: *[n]f32) -> (sum: f32) {
  for i in n {
    sum += a[i] * b[i]
  }
}

data x = [1:f32, 2, 3]
data y = [4:f32, 5, 6]
data u = [1:f32, 0, 0, 1]

test "sizes known in advance" {
  assert dot(x, y) == 32
  assert dot(u, u) == 2
}
```

`n` is found from the array types: `dot(x, y)` is the copy for 3, and `dot(u, u)` the copy for 4. In each copy `n` is a constant, so the loop's count and the bounds of the arrays agree and nothing needs checking.

## Functions as parameters

A `comptime` parameter can be a function. The copy calls it directly: no function pointer, no table, no `call_indirect`. A nested function can be given too.

```ents
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  let p = xs.ptr
  for i in xs.len {
    let x = p[i]
    let j = i
    while j > 0 && before(x, p[j - 1]) {
      p[j] = p[j - 1]
      j -= 1
    }
    p[j] = x
  }
}

func ascending(a: i32, b: i32) -> bool => a < b

func by_distance(xs: []mut i32, center: i32) {
  func closer(a: i32, b: i32) -> bool => abs(a - center) < abs(b - center)
  sort(xs, closer)
}

test "functions as parameters" {
  let a = &mut [3:i32, -1, 2]
  sort(a, ascending)
  assert a[0] == -1 && a[2] == 3
  by_distance(a, 2)
  assert a[0] == 2 && a[1] == 3
}
```

`sort(a, ascending)` is a copy of `sort` with `ascending` written in where `before` is called. `by_distance` gives a nested function that reads its `center`, and that copy passes `center` along to it.

## Decided at compile time

`if comptime` is an `if` the compiler decides. Its condition is a compile-time constant, usually built from a comptime parameter, and only the branch it takes is compiled: the others aren't checked or emitted. In a generic it's decided separately in each copy.

```ents
func pow(comptime e: u32, x: u64) -> u64 {
  if comptime e == 0 {
    return 1
  } else {
    return x * pow(e - 1, x)
  }
}

// One switch for the whole program: true checks every index.
def checked = true

func at(xs: []u32, i: u32) -> u32 {
  if comptime checked {
    return xs[i] ?? 0
  } else {
    return xs.ptr[i]
  }
}

test "decided at compile time" {
  assert pow(3, 2) == 8
  assert pow(0, 7) == 1
  assert at(&[3, 9, 2], 1) == 9
  assert at(&[3, 9, 2], 5) == 0
}
```

`pow(3, x)` is four copies: `pow<3>` calls `pow<2>`, and so on down to `pow<0>`, which is just `return 1`. With an ordinary `if`, `pow<0>` would still contain the call `pow(e - 1, x)`, so it would ask for `pow<-1>`, and the chain would never end. With `if comptime`, the copy for 0 has no such call.

`at` is compiled with one branch or the other, never both: with `checked` set to `false`, it's a plain unchecked load, with no test left behind.

`comptime` goes in front of the whole condition, so `if comptime n > 0 && m < 4` is decided as one. It can follow an `elif` too, and a chain can mix compile-time and run-time conditions. For now, an `if` or `elif` condition is the only place `comptime` can be written. Tables computed at compile time will use the same prefix.

## Why it's called comptime

Other languages call these generics or templates. Encantis calls them comptime because the parameters are values the compiler knows: types, numbers and functions, all handled the same way, by substitution, and decided on with `if comptime`. There's no runtime type information, boxing or dictionary of methods. What a generic function compiles to is the function you'd have written for that one case.

Next: [modules and the host](modules.md).

<!-- spec:end -->
