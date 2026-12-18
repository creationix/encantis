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

A number starts with a literal type. Integers and floats are separate. Use `2.0` to multiply a float by two, as in `x * 2.0`. `let b: u8 = 250` makes `250` a `u8`, and so does passing it where a `u8` is wanted. The compiler checks that the type holds it: `let b: u8 = 300` is an error, not a silent wrap. To give a literal a type where nothing else does, write it after a colon: `250:u8`.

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

`def` names a constant. It's pasted in at each use, so it costs nothing, and an unannotated literal keeps its kind and value at each use. Hexadecimal and binary literals start with `0x` and `0b`. There are no digit separators: `1_000` is a syntax error.

A character in single quotes is its number: `'a'` is 97, and `'\n'` is 10. A string in double quotes is bytes in memory, which the [memory chapter](memory.md) covers.

## Widening

A narrower integer widens to a wider one of the same sign, or to a wider signed one: `u8` to `u32`, `u32` to `i64`, `i16` to `i64`. An `f32` widens to `f64`. To go from an integer to a float or back, write `to` for a numeric conversion.

```ents
func average(a: u8, b: u8) -> f32 => (a to f32 + b to f32) / 2.0

func total(small: u16, big: u64) -> u64 => small + big

test "widening" {
  assert average(3, 4) == 3.5
  assert average(200, 100) == 150.0
  assert total(1, 2) == 3
}
```

In `total`, `small` widens to `u64`. In `average`, both operands are cast before the addition so the sum is computed in `f32`. With `(a + b) to f32`, the `u8` sum of 200 and 100 would wrap to 44 before the cast.

Within one kind, one operand’s type must hold the other. With `a: u8`, `a + 1` is a `u8` sum. For a larger value, write `a as u16 + 300`. A choice like `if p { 1 } else { 2 }` keeps both possibilities until it meets a type, so you can add it to `a` directly. With no other type to meet, integers default to `i32` and floats to `f64`. Write `5000000000:i64` for an integer too large for the default.

```ents
func mix(a: i32, b: u64) -> u64 => a + b
```

```errors
mismatched operands for '+': i32 and u64 (write a cast, as in x as T)
```

## Casts

Use `as` for widening or viewing the same register, including a change of sign or keeping the low byte of a `u32`. `to` works for every numeric conversion, even one that needs no instruction. Use it to wrap a `u64` to a `u32`, round an `f64` to an `f32`, or convert between integers and floats.

```ents
func low_byte(x: u32) -> u8 => x as u8

func to_signed(x: u32) -> i32 => x as i32

func truncate(x: f64) -> i32 => x to i32

test "casts" {
  assert low_byte(0x1234) == 0x34
  assert to_signed(0xffffffff) == -1
  assert truncate(2.9) == 2
  assert truncate(-2.9) == -2
}
```

For a float, `x to i32` traps if the result is out of range. Use `x within i32` to stop at the nearest limit instead, with NaN giving zero. To examine the bits of an `f64`, write `x asbits u64`. The result is the bit pattern, including the sign of zero.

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

`let` declares a variable in a function. It has a type, and it can be changed. The type is written, `let total: u32 = 0`, or it is the type of the value: `let half = n / 2` is a `u32` where `n` is one, and a constant alone has its default, so `let k = 0` is an `i32`. Nothing later changes it. Your editor shows each type it works out after the name, as if you had written it.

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

You can choose a type now and supply the value later. Every path to a read has to give the variable a value first. Here the loop can end only after assigning `digit`. Moving the `break` before that assignment would leave `digit` unassigned. The compiler catches that mistake before the program runs.

```ents
func leading_digit(n: u32) -> u32 {
  let digit: u32
  loop {
    if n < 10 {
      digit = n
      break
    }
    n /= 10
  }
  return digit
}

test "a value on the way out" {
  assert leading_digit(507) == 5
}
```

A variable lives in a WebAssembly local, never in memory. `global` declares one of the module, in a WebAssembly global.

## What it compiles to

Each number type is a wasm value: every integer up to 32 bits and `bool` an `i32`, `u64` and `i64` an `i64`, the floats `f32` and `f64`. A variable is a wasm local (`local.get`, `local.set`), and its operands' types pick each instruction: `small + big`, a `u16` and a `u64`, widens `small` with `i64.extend_i32_u` and adds with `i64.add`, and `to f32` of a `u8` is `f32.convert_i32_u`. Two `u16`s add as `u16`s, in an `i32`, even where a `u64` is wanted: `65535 + 1` is 0. Widen an operand first, `a as u64 + b`, to get 65536. A `let` with no value is a local with no store: wasm locals start at 0, and the compiler has already proven that `digit` is assigned before it's read.

```ents
export func average(a: u8, b: u8) -> f32 => (a to f32 + b to f32) / 2.0
export func total(small: u16, big: u64) -> u64 => small + big
export func casts(x: u32, f: f64) -> (u8, i32, i32, i32, u64) => (x as u8, x as i32, f to i32, f within i32, f asbits u64)

export func leading_digit(n: u32) -> u32 {
  let digit: u32
  loop {
    if n < 10 {
      digit = n
      break
    }
    n /= 10
  }
  return digit
}
```

```wat
(func $average (param $a i32) (param $b i32) (result f32)
  (f32.div (f32.add (f32.convert_i32_u (local.get $a)) (f32.convert_i32_u (local.get $b))) (f32.const 2)))
(func $total (param $small i32) (param $big i64) (result i64)
  (i64.add (i64.extend_i32_u (local.get $small)) (local.get $big)))
(func $casts (param $x i32) (param $f f64) (result i32 i32 i32 i32 i64)
  (i32.and (local.get $x) (i32.const 255))   ;; x as u8: the low byte, masked where it's read
  (local.get $x)                             ;; x as i32: the same bits
  (i32.trunc_f64_s (local.get $f))           ;; f to i32: traps on NaN or out of range
  (i32.trunc_sat_f64_s (local.get $f))       ;; f within i32: saturates
  (i64.reinterpret_f64 (local.get $f)))      ;; f asbits u64
(func $leading_digit (param $n i32) (result i32)
  (local $digit i32)
  (block $break
    (loop $continue
      (if (i32.lt_u (local.get $n) (i32.const 10))
        (then (local.set $digit (local.get $n)) (br $break)))
      (local.set $n (i32.div_u (local.get $n) (i32.const 10)))
      (br $continue)))
  (local.get $digit) (return)
  (unreachable))
```

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `let total: u32 = 0` | a `(local $total i32)` and a `local.set` | one |
| `let digit: u32`, assigned on every path before it's read | the local, with no store | free |
| `a + b` on two `u8`s | `i32.add`, then `i32.and 255` where the sum is read ([more](wasm.md#narrow-integers-are-normalized-where-theyre-read)) | several |
| `a / b` on `i32`, on `u32` | `i32.div_s`, `i32.div_u`: the type picks the sign ([more](wasm.md#operators-pick-the-instruction)) | one |
| `small + big`, a `u16` widened to `u64` | `i64.extend_i32_u`, then `i64.add` | one |
| `x as i32` on a `u32` | nothing: the same bits ([more](wasm.md#conversions)) | free |
| `x as u8` on a `u32` | the low byte: `i32.and 255` where it's read | several |
| `n to f32`, `big to u32`, `d to f32` | `f32.convert_i32_u`, `i32.wrap_i64`, `f32.demote_f64` | one |
| `f to i32` | `i32.trunc_f64_s`, which traps on NaN or out of range | check |
| `f within i32`, `f asbits u64` | `i32.trunc_sat_f64_s`, `i64.reinterpret_f64` | one |
| `a && b`, `a \|\| b` | `(if (result i32) ...)`, so the right side runs only when needed | several |
| `global g: u32 = 0` | `(global $g (mut i32) (i32.const 0))` | free |

Next: [control flow](control-flow.md).

<!-- spec:end -->
