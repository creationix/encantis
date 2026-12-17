---
image: /site/share.png
---
# Values and types

<!-- spec:begin compile -->

## Numbers

Encantis has the number types WebAssembly has, and wider ones:

| Type | What it holds |
|---|---|
| `u8` `u16` `u32` `u64` | unsigned integers of 8 to 64 bits |
| `i8` `i16` `i32` `i64` | signed integers of 8 to 64 bits |
| `u128` `u256` `u512` | wide unsigned integers, made of 64-bit parts |
| `f32` `f64` | floating-point numbers |
| `bool` | `true` or `false` |

A `u8` or a `u16` is held in an `i32` but behaves like its own type: arithmetic on it wraps at its own width, and loading or storing it in memory moves one or two bytes.

```ents
func bytes() -> u8 {
  let b: u8 = 250
  b += 10                // wraps at 8 bits
  return b
}

test "a u8 wraps at 256" {
  assert bytes() == 4
}
```

Integer arithmetic wraps at the width of its type, as it does in WebAssembly. Dividing an integer by zero traps.

## Literals

A number written in the source has no type of its own until it meets one. `let b: u8 = 250` makes `250` a `u8`, and so does passing it where a `u8` is wanted. The compiler checks that the type holds it: `let b: u8 = 300` is an error, not a silent wrap. To give a literal a type where nothing else does, write it after a colon: `250:u8`.

```ents
def kib = 1024
def mask = 0xff
def flags = 0b10100000
def big = 1000000

func pages(bytes: u32) -> u32 => (bytes + 64 * kib - 1) / (64 * kib)

test "literals" {
  assert pages(1) == 1
  assert pages(65536) == 1
  assert pages(65537) == 2
  assert 0x1234 & mask == 0x34
  assert flags >> 5 == 5
  assert big / 1000 == 1000
}
```

`def` names a constant. It's pasted in at each use, so it costs nothing, and it has no type of its own: at each use it takes the type of what it meets there. Hexadecimal and binary literals start with `0x` and `0b`. There are no digit separators: `1_000` is a syntax error.

A character in single quotes is its number: `'a'` is 97, and `'\n'` is 10. A string in double quotes is bytes in memory, which the [memory chapter](memory.md) covers.

## Widening

A value converts by itself wherever nothing can be lost. A narrower integer widens to a wider one of the same sign, or to a wider signed one: `u8` to `u32`, `u32` to `i64`, `i16` to `i64`. Small integers widen to floats that hold all their values: anything up to 16 bits to `f32`, and anything up to 32 bits to `f64`. And `f32` widens to `f64`.

```ents
func average(a: u8, b: u8) -> f32 => (a + b) / 2.0:f32

func total(small: u16, big: u64) -> u64 => small + big

test "widening" {
  assert average(3, 4) == 3.5
  assert total(1, 2) == 3
}
```

In `total`, `small` meets `big` and widens to `u64`. In `average`, `a + b` is a `u8` (so it wraps at 256: keep that in mind when adding bytes), and it widens to `f32` to meet `2.0:f32`. A float literal that meets nothing else is an `f64`, so `(a + b) / 2.0` would be an `f64`, and returning it as an `f32` is an error: narrowing a float is a cast.

Two operands meet at the narrowest type that holds both: a `u8` and an `i8` add as `i16`s, an `i32` and a `u32` as `i64`s. That is the type of the result, whatever it is then given to: where a value goes only widens it, and never changes how it was computed. A constant takes the type of the operand beside it when it fits (`a + 1` is a `u8` sum), and widens the operation when it doesn't (`a + 300` is a `u16` sum). An `i32` and a `u64` don't mix, because no type holds all the values of both, and the error says so:

```ents
func mix(a: i32, b: u64) -> u64 => a + b
```

```errors
mismatched operands for '+': i32 and u64 (no type holds both: write a type, as in x as T)
```

## Casts

Everything that can lose a value or reinterpret it is a cast, `x as T`: narrowing, changing sign, float to integer and back.

```ents
func low_byte(x: u32) -> u8 => x as u8

func to_signed(x: u32) -> i32 => x as i32

func truncate(x: f64) -> i32 => x as i32

test "casts" {
  assert low_byte(0x1234) == 0x34
  assert to_signed(0xffffffff) == -1
  assert truncate(2.9) == 2
  assert truncate(-2.9) == -2
}
```

A cast is always visible in the source. When you read a line of Encantis with no `as` in it, no value in it was cut short.

## Booleans

Comparisons give a `bool`, and `&&`, `||` and `!` combine them, evaluating the right side only when they need to. A `bool` is not a number: `if n` with `n: u32` is an error, so write `if n != 0`.

```ents
func between(x: i32, lo: i32, hi: i32) -> bool => x >= lo && x < hi

test "between" {
  assert between(5, 0, 10)
  assert !between(10, 0, 10)
}
```

## Variables

`let` declares a variable in a function. It has a type, and it can be changed. It always takes a value where it's declared. The type is written, `let total: u32 = 0`, or it is the type of the value: `let half = n / 2` is a `u32` where `n` is one, and a constant alone has its default, so `let k = 0` is an `i32`. Nothing later changes it. Your editor shows each type it works out after the name, as if you had written it.

```ents
func sum_to(n: u32) -> u32 {
  let total: u32 = 0
  let i: u32 = 0
  while i <= n {
    total += i
    i += 1
  }
  return total
}

test "sum_to" {
  assert sum_to(100) == 5050
}
```

A variable lives in a WebAssembly local, never in memory. `global` declares one of the module, in a WebAssembly global. Next: [control flow](control-flow.md).

<!-- spec:end -->
