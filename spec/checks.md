# Checks

Programs the checker accepts or rejects. An `ents` block with no rule is a whole module. With no `errors` block after it, it must check cleanly. With one, each line is part of an error message the checker must report, in order.

## Returns

A block body with a result has to return on every path.

```ents
func sign(x: i32) -> i32 {
  return 1 when x > 0
}
```

```errors
a block body returns with 'return x'; for a single expression write '=> x'
```

An `if` whose every branch returns, or a loop with no `break`, counts as returning.

```ents
func sign(x: i32) -> i32 {
  if x > 0 { return 1 } elif x < 0 { return -1 } else { return 0 }
}

func first_over(limit: i32) -> i32 {
  let n: i32 = 0
  loop {
    n += 1
    return n when n * n > limit
  }
}
```

The names in a tuple result are fields.

```ents
func divmod(a: u32, b: u32) -> (q: u32, r: u32) => (a / b, a % b)
```

Only a function without a result can use a bare `return`.

```ents
func sign(x: i32) -> i32 {
  if x < 0 {
    return
  }
  return 1
}
```

```errors
return needs a value: the function returns i32
```

```ents
func clamp(x: i32) -> i32 {
  return x when x >= 0
  return 0
}

func log(x: i32) {
  return when x < 0
}
```

A returned value supplies the fields in order, whatever its own fields are called, and so does an expression body. Each has to fit the result it fills: a literal's elements widen, but the fields of a value that already exists do not.

```ents
func pair(n: u32) -> (u32, u32) => (n, n + 1)

func a(n: u32) -> (lo: u32, hi: u32) { return pair(n) }
func b(n: u16) -> (lo: u64, hi: f64) { return (n, n to f64) }
func c(n: u16) -> (lo: u64, hi: f64) => (n, n to f64)
func d(n: i32) -> i64 => n
func e(n: u32) -> (lo: u32, hi: u32) => pair(n)
func f(n: u32) -> (hi: u32, lo: u32) => e(n)
func g(n: u32, c: bool) -> (lo: u32, hi: u32) => if c { pair(n) } else { (0, 0) }
```

```ents
func pair(n: u32) -> (u32, u32) => (n, n + 1)

func a(n: u32) -> (lo: u64, hi: u64) { return pair(n) }
func b(n: u32) -> (lo: u32, hi: u32) { return n }
func c(x: f64) -> i64 => x
func d(n: u32) -> (lo: u64, hi: u64) => pair(n)
func e(n: u32) -> (lo: u32, hi: u32, top: u32) => pair(n)
```

```errors
cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields
cannot assign u32 to (lo: u32, hi: u32)
cannot assign f64 to i64
cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields
cannot assign (u32, u32) to (lo: u32, hi: u32, top: u32)
```

## Operands

One concrete operand type must accept the other by implicit widening. A literal type takes the concrete type it meets. Every value must fit.

```ents
func a(r: f64, n: i32) -> f64 => r * n to f64
func b(n: i32, r: f64) -> bool => n to f64 < r
func c(x: u8, y: i16, z: i64) -> i64 => x + y + z
func d(x: f32, y: f64) -> f64 => x / y
func e(x: u32, y: i64) -> bool => x == y
func f(x: f32, n: u16) -> f32 => x - n to f32
```

When neither operand widens to the other, write a cast.

```ents
func a(x: u8, y: i8) -> i16 => x as i16 + y
func b(x: u32, y: i32) -> i64 => x as i64 * y
func c(x: u32, y: i32) -> bool => x as i64 < y
func d(x: i32, y: f32) -> f64 => x to f64 + y
func e(x: u8, y: i8) -> i16 => x as i16 & y
func f(x: u8, y: i8) -> i16 => max(x as i16, y)
```

```ents
func a(x: u8, y: i8) -> u8 => x + y
func b(x: u32, y: i32) -> u32 => x * y
func d(x: i32, y: f32) -> f32 => x + y
func f(x: u8, y: i8) -> i8 => min(x, y)
```

```errors
mismatched operands for '+': i8 and u8
mismatched operands for '*': i32 and u32
an integer never becomes a float implicitly: write x to f32
min: mismatched operands: i8 and u8
```

Where a value goes says nothing of how it is computed: a destination only widens. A sum of two `u8`s is a `u8` sum also where a `u32` is returned, a cast converts what its operand is, and a shift is of its left operand's type.

```ents
func sum(a: u8, b: u8) -> u32 => a + b
func wide(a: u8, b: u8) -> u32 => a:u32 + b
func ratio(a: u8, b: u8) -> f64 => (a / b) to f64
func high(a: u8) -> u16 => a << 4

test "an operator is computed in its operands' type" {
  assert sum(200, 100) == 44
  assert wide(200, 100) == 300
  assert ratio(7, 2) == 3.0
  assert high(0xff) == 0xf0
}
```

A variable with no type written has the type of its value, a constant's being its default, fixed where it is declared: no later use or assignment changes it.

```ents
func narrow(x: u8) -> u8 => x

func a(n: u32) -> u32 {
  let i = 0
  while i < n { i += 1 }
  return i
}

func b(big: u64) -> u64 {
  let v = 1
  v = big
  return 0
}

func c() -> u8 {
  let n = 1
  return narrow(n)
}

func d(x: u8, y: u16) -> u8 {
  let v = x
  v = y
  return v
}
```

```errors
mismatched operands for '<': i32 and u32
cannot assign i32 to u32
cannot assign u64 to i32
argument 1: cannot assign i32 to u8
cannot assign u16 to u8
```

```ents
def one = 1

func narrow(x: u8) -> u8 => x

func a(n: u32) -> u32 {
  let i: u32 = 0
  while i < n { i += one }
  return i
}

func c() -> u8 => narrow(one)
```

A constant shifted by a count known only at run time is a shift in the constant's default type, an `i32` for `1 << n`.

```ents
func a(n: u32) -> u32 => 1 << n
func b(n: u32) -> u64 {
  let w: u64 = 1 << n
  return w
}
func c(x: u64, n: u32) -> u64 => x | 1 << n
```

```errors
cannot assign i32 to u32
cannot assign i32 to u64
mismatched operands for '|': i32 and u64
```

```ents
func a(n: u32) -> u32 => 1:u32 << n
func c(x: u64, n: u32) -> u64 => x | 1:u64 << n
func d(n: u8) -> i32 => 1 << n
```

Operands that disagree need a cast.

```ents
func a(x: i32, y: u64) -> bool => x < y
func b(x: i64, y: f32) -> bool => x == y
func c(x: i64, y: f64) -> f64 => x * y
```

```errors
mismatched operands for '<': i32 and u64
an integer never becomes a float implicitly: write x to f32
an integer never becomes a float implicitly: write x to f64
```

A literal meets a concrete operand of the same kind in either order. Write a float literal for a float operand.

```ents
func a(x: f64) -> bool => x > 0.0
func b(n: i32) -> f64 => n to f64 * 0.5
func c() -> f32 {
  let x: f32 = 1.0:f32 + 16777216.0
  return x
}
```

```ents
func c() -> f32 {
  let x: f32 = 16777217
  return x
}
```

```errors
integer literal at f32: write 16777217.0
```

Write the type on an operand to change the computation.

```ents
func scaled(m: u8) -> u16 => m as u16 * 256
func below(x: u8) -> bool => x as u16 < 300
func minus(x: u8) -> i16 => x as i16 + -1
func signed(i: i32) -> i64 => i as i64 + 5000000000
func or_minus(x: u8, p: bool) -> i16 {
  let v = if p { x as i16 } else { -1 }
  return v
}
func lowest(y: u16) -> i32 => min(y as i32, -100)
func pair(x: u8) -> u16 {
  let xs = [x as u16, 300]
  return xs[1]
}
func same(x: u8) -> u8 => x + 1
func seven() -> i16 => (127 * 7) / 127

test "a cast selects the wider operand type" {
  assert scaled(255) == 65280
  assert below(255)
  assert minus(0) == -1
  assert signed(-1) == 4999999999
  assert or_minus(7, false) == -1
  assert lowest(5) == -100
  assert pair(1) == 300
  assert same(255) == 0
  assert seven() == 7
}
```

```ents
func a(m: u8) -> u8 => m * 256
func b(x: u8) -> u8 {
  let v: u8 = 300
  return v
}
func c(x: u8) -> u8 {
  x += 300
  return x
}
func e(w: u64) -> u64 => w + -1
```

```errors
cannot assign int(256) to u8
cannot assign int(300) to u8
cannot assign int(300) to u8
cannot assign int(-1) to u64
```

An untyped complement is exact. For an unsigned mask, give its operand an unsigned type first. A rotation uses a width and defaults a literal left operand to `i32`.

```ents
func align(n: u32) -> u32 => (n + 7) & ~7:u32
func minus_one() -> i8 {
  let m: i8 = ~0
  return m
}
func all(x: u8) -> u8 => x | ~0:u8
func turned() -> i32 => 1 <<< 1

test "a mask is typed" {
  assert align(9) == 16
  assert minus_one() == -1
  assert all(3) == 255
  assert turned() == 2
}
```

```ents
func a(x: u32) -> u32 => x & -8
func b(x: u32) -> u32 => x & ~7
func c(x: u64) -> u64 => x & ~0xff
func d() -> u8 {
  let m: u8 = ~300
  return m
}
func e() -> u64 {
  let m: u64 = ~0
  return m
}
func f() -> u8 => 1 <<< 1
```

```errors
cannot assign int(-8) to u32
cannot assign int(-8) to u32
cannot assign int(-256) to u64
cannot assign int(-301) to u8
cannot assign int(-1) to u64
cannot assign i32 to u8
```

A literal type can reach an operand or destination. A variable and a generic call have a concrete type. A literal shift with a concrete count defaults its left operand first.

<!-- spec:begin compile -->

```ents
def k1 = (7).abs()
def k2 = min(3, 7)

func id(comptime T: type, x: T) -> T => x

func wraps(a: u8) -> u32 => a as u16 * 300             // a u16 product: 255 * 300 wraps to 10964
func again(a: u8) -> u32 => a as u16 * 300
func less(d: u32) -> u32 => d - 1               // a u32: 1 adds nothing
func one() -> u8 { return abs(1) }              // a constant: 1 fits a u8
func big() -> i64 {
  let k: i64 = 1 << 40                               // the exact constant 2^40, an i64
  return k
}
func masked() -> i32 {
  let k = 40
  return 1 << k                                 // an i32 shift by 40, taken modulo 32
}
func pick(p: bool) -> u32 => if p { 1 } else { 0 }   // a constant, 1 or 0
func clear(x: u32) -> u32 => x & ~7:u32

test "operands decide" {
  assert wraps(255) == 10964
  assert again(255) == 10964
  assert less(5) == 4
  assert one() == 1
  assert big() == 1099511627776
  assert masked() == 256
  assert k1 == 7 && k2 == 3
  assert pick(true) == 1 && pick(false) == 0
  assert clear(15) == 8
}
```

<!-- spec:end -->

```ents
func id(comptime T: type, x: T) -> T => x

func held(a: u8) -> u32 {
  let n = 300                                   // an i32
  return a * n
}
func minus(d: u32) -> u32 => d + (-1)           // -1 does not fit u32
func generic() -> u8 { return id(1) }           // a call: an i32
func pick(p: bool) -> u32 => if p { 1 } else { -1 }   // -1 is no u32
func clear(x: u32) -> u32 => x & ~7             // -8 does not fit u32
```

```errors
cannot assign i32 to u32
cannot assign int(-1) to u32
cannot assign i32 to u8
cannot assign int(1|-1) to u32
cannot assign int(-8) to u32
```

`%`, the bitwise operators and the shifts are for integers. A bool isn't a number, and a number isn't a bool: conditions and the operands of `&&`, `||` and `!` are bools.

```ents
func a(x: f64) -> f64 => x % 2.0
func b(flag: bool, n: i32) -> i32 => flag + n
func c(n: i32) -> bool => !n
func d(n: i32) -> i32 {
  if n { return 1 }
  return 0
}
```

```errors
'%' needs integer operands, not f64
'+' cannot be applied to bool
operand of '!' must be bool, not i32
condition must be bool, not i32
```

A bool casts to a number (0 or 1), but a number doesn't cast to a bool: say which test is meant.

```ents
func a(flag: bool) -> i32 => flag as i32
func b(n: i32) -> bool => n != 0
func c(x: f64) -> bool => x != 0.0
```

```ents
func a(n: i32) -> bool => n as bool
func b(x: f64) -> bool => x as bool
```

```errors
cannot cast i32 to bool: compare it instead
cannot cast f64 to bool: compare it instead (x != 0.0)
```

A function type occupies one 32-bit word. Casting through it cannot hide a wrap.

```ents
type F = (u32) -> u32
func wrap(x: u64) -> u32 => (x as F) as u32
func explicit(x: u64) -> u32 => ((x to u32) as F) as u32
```

```errors
x as F on a u64 drops its high 32 bits: write (x to u32) as F
```

A float literal must fit after truncation, even where the same value in a variable would trap.

```ents
func byte() -> u8 => (-1.0) to u8
func negative() -> u8 => -1.5 to u8
global l = -1.5 to u8
data d = -1.5 to u8
```

```errors
-1.5 is out of the range of u8
global initializer must be a compile-time constant
-1.5 is out of the range of u8
data 'd' is laid out at compile time
-1 is out of the range of u8
-1.5 is out of the range of u8
```

The sign operations change only the sign bit, including on a signalling NaN.

<!-- spec:begin compile -->

```ents
def a = (0xff800001:u32) asbits f32
def b = (0xfff0000000000042:u64) asbits f64
global magnitude = abs(a) asbits u32
global flipped = (-b) asbits u64
global positive = copysign(b, 0.0) asbits u64
global negative = copysign(abs(a), a) asbits u32

test "constant signs and payloads" {
  assert magnitude == 0x7f800001
  assert flipped == 0x7ff0000000000042
  assert positive == flipped
  assert negative == 0xff800001
  assert abs(b) asbits u64 == flipped
  assert (-a) asbits u32 == magnitude
  assert copysign(0.0, a) asbits u32 == 0x80000000
}
```

<!-- spec:end -->

A primitive type has no constructor. Write the conversion after its operand.

```ents
func a(x: i64) -> u32 => u32(x)
func b(x: u8) -> f64 => f64(x)
```

```errors
u32 is a primitive type, which has no constructor: to convert a value write x to u32
f64 is a primitive type, which has no constructor: to convert a value write x to f64
```

The cast it names is the one that takes the argument, as the type the argument has by itself: `to` only where `as` does not.

```ents
type M = u32
func a(x: u32, f: f32, b: bool, p: *u8) {
  let c0 = u8(300)
  let c1 = u8(1.5)
  let c2 = f32(1)
  let c3 = f32(x)
  let c4 = u8(true)
  let c5 = u64(x)
  let c6 = u8(f)
  let c7 = u32(p)
  let c8 = u32(x, x)
  let c9 = M(f)
  let d0 = M(b)
  let d1 = u8(nope)
}
```

```errors
u8 is a primitive type, which has no constructor: to convert a value write x as u8
u8 is a primitive type, which has no constructor: to convert a value write x to u8
f32 is a primitive type, which has no constructor: to convert a value write x to f32
f32 is a primitive type, which has no constructor: to convert a value write x to f32
u8 is a primitive type, which has no constructor: to convert a value write x as u8
u64 is a primitive type, which has no constructor: to convert a value write x as u64
u8 is a primitive type, which has no constructor: to convert a value write x to u8
u32 is a primitive type, which has no constructor: to convert a value write x as u32
u32 is a primitive type, which has no constructor: to convert a value write x as u32
M is u32, which has no constructor: to convert a number write x to M
M is u32, which has no constructor: to convert a number write x as M
unknown identifier 'nope'
u8 is a primitive type, which has no constructor: to convert a value write x as u8
```

Nor is a function named after a primitive type, which `u32(x)` would seem to call (#92).

```ents
func u32(x: u64) -> u32 => 7
func f() {
  func bool() {}
}
```

```errors
'u32' is a primitive type's name: a function cannot take it
'bool' is a primitive type's name: a function cannot take it
```

A shift's count is any integer type; the result has the value's type and sign.

```ents
func a(x: i64, n: u8) -> i64 => x >> n
func b(x: i32, n: u32) -> i32 => x << n
```

## Literal types

A literal type has one kind. Changing kinds takes a cast (§2.10).

```ents
func scale(x: f64, n: i32) -> f64 => x * n to f64
func product(p: bool, q: bool) -> u8 => (if p { 1 } else { 2 }) * (if q { 1 } else { 10 })
func fraction(p: bool) -> f32 => (if p { 0.25 } else { 0.5 }) + 0.5
```

Every combination contributes a result. At run time even an intermediate value must fit exactly.

```ents
func scale(x: f64) -> f64 => x * 2
func mixed(p: bool) -> f64 => if p { 1 } else { 1.5 }
func root() -> f64 => sqrt(2)
func divisor(p: bool) -> i32 => 1 / (if p { 1 } else { 0 })
func byte(p: bool) -> u8 => (if p { 200 } else { 201 }) + 100 - 100
func fraction(p: bool) -> f32 => (if p { 0.1 } else { 0.2 }) + 0.0
```

```errors
integer literal at f64: write 2.0
integer and float literals do not mix: write 1.0
sqrt: integer literal at f64: write 2.0
divisor of '/' may be zero
cannot assign int(300|301) to u8
cannot assign float(0.1|0.2) to f32: not exactly representable
```

A literal shifted by a run-time count defaults to `i32`. Type the literal to shift a `u32`.

```ents
func table(n: u32) {}
func size(bits: u32) {
  table(1 << bits)
  table((1:u32) << bits)
}
```

```errors
argument 1: cannot assign i32 to u32: type the literal, (1:u32) << bits
```

A literal of one value is a constant only where nothing runs for it. The branches of an `if` that all give the same number are no length, no bound, no count and no constant index.

```ents
func a(b: bool) -> u32 {
  let xs: [if b { 1 } else { 1 }]u8 = [7]
  return xs[0] as u32
}
func d(b: bool, x: u32#(if b { 4 } else { 4 })) -> u32 => x
func e(b: bool) -> u32 {
  let xs = [7:u8; if b { 2 } else { 2 }]
  let ys = [7:u8, 8]
  return (xs[0] as u32) + (ys[if b { 1 } else { 1 }] as u32)
}
```

```errors
range bound must be a compile-time constant
array length must be a compile-time constant
repeat count must be a compile-time integer
dynamic index on value type [2]u8 — use a pointer or slice for dynamic access
```

What is computed from literals alone is one.

```ents
func g() -> u32 {
  let ys = [7:u8, 8, 9]
  return (ys[(0, 2).1] as u32) + (ys[-(-1)] as u32) + (ys[min(1, 2)] as u32) + (ys[1 << 1] as u32) + (ys[~0 & 1] as u32)
}

test "a constant index" { assert g() == 42 }
```

## Widening

A number widens wherever it meets a declared type of the same kind that holds all its values, including at a `let` with a type, an assignment, an argument, a constructor field, a result.

```ents
type Sample = (count: i64, mean: f64)

func take(x: i64, y: f64) -> f64 => y

func f(n: i32, x: f32) -> f64 {
  let a: i64 = n
  let b: f64 = x
  a = n
  b += x
  (a, b) = (n, x)
  let s = Sample(n, x)
  let t: (i64, f64) = (n, x)
  return take(n, x)
}
```

Narrowing and changing between integers and floats need a cast.

```ents
func a(x: i64) -> i32 => x
func b(x: i32) -> f32 => x
func c(x: i64) {
  let y: f64 = x
}
```

```errors
cannot assign i64 to i32
an integer never becomes a float implicitly: write x to f32
an integer never becomes a float implicitly: write x to f64
```

The completing branches of an `if` agree before the result meets a destination.

```ents
func a(c: bool, n: i32, x: f64) -> f64 => if c { n to f64 } else { x }

func b(c: bool, n: i32, big: i64) -> i64 {
  let v = if c { n } elif n > 0 { big } else { return 0 }
  return v
}

func c(k: i32, n: i32, big: i64) -> i64 => if k == 0 { n } else { big }
```

```ents
func a(c: bool, x: i32, y: u64) -> i64 {
  let v = if c { x } else { y }
  return v
}

func b(c: bool, x: i32) -> i32 => if c { x } else { x = 2 }
```

```errors
branches have different types: i32 and u64
cannot assign () to i32
```

A choice of literals keeps their union. Integer literals alone default to `i32`.

```ents
func a(c: bool) -> i64 {
  let v: i64 = if c { -2147483648 } else { 2147483648 }
  return v
}

func b(c: bool) -> i32 {
  let v = if c { -2147483648 } else { 2147483648 }
  return v
}

func c(k: i32, n: u32) -> u32 => n + if k == 0 { 5 } else { -1 }

func d(c: bool) -> f64 {
  let v = if c { 1.5 } else { 9007199254740993 }
  return v
}

func e(c: bool) -> i64 {
  let v = if c { -1 } else { 18446744073709551615 }
  return v
}
```

```errors
2147483648 doesn't fit i32: write 2147483648:i64
cannot assign int(5|-1) to u32
integer and float literals do not mix: write 9007199254740993.0
cannot assign int(-1|18446744073709551615) to i32
```

Tuples agree field by field. Each literal field defaults independently.

```ents
func a(d: i32) -> i32 {
  let (dx, dy) = if d == 0 { (1, 0) } elif d == 1 { (0, 1) } else { (-1, -1) }
  return dx + dy
}

func b(c: bool, x: i64) -> i64 {
  let t = if c { (1, 2) } else { (x, 4) }
  return t.0
}

func c(c: bool) -> i32 {
  let t: (i64, i32) = if c { (-2147483648, 1) } else { (2147483648, 2) }
  return t.0
}

func d(c: bool) -> i32 {
  let t = if c { (1, 2) } else { (3, 4, 5) }
  return t.0
}
```

```errors
cannot assign i64 to i32
branches have different types: (int(1), int(2)) and (int(3), int(4), int(5))
```

An `if let` is a value too, and goes on to `elif` and `else` branches like any `if`.

```ents
data scores = [95, 87, 42]:*[3]i32

func a(i: u32) -> i32 {
  let s = if let score = scores[i] { score } else { -1 }
  return s
}

func b(s: []u8, i: u32, wide: i64) -> i64 => if let x = s[i] { x } elif i == 0 { 0 } else { wide }
```

An `if let` needs the same agreement among its branches.

```ents
func a(p: ?*u8, n: i32, u: u32) -> i64 => if let q = p { n } else { u }

func b(p: ?*u8, n: i32, u: u64) -> i64 {
  let v = if let q = p { n } else { u }
  return v
}

func c(p: ?*u8, u: u32) -> i64 => if let q = p { 1 } else { q.* }
```

```errors
branches have different types: i32 and u32
branches have different types: i32 and u64
unknown identifier 'q'
```

Array elements agree with each other before reaching the declared element type.

```ents
func a(m: u8, n: i32, big: i64, x: f32) -> i64 {
  let ints = [m, n, big]
  let halves = [n to f64, 0.5]
  let small: [2]i16 = [300, m as i16]
  let floats: [2]f32 = [0.5, x]
  return ints[0]
}
```

```ents
func a(n: i32, u: u64) -> i32 {
  let r = [n, u]
  return r[0]
}

func b(n: i32) -> i16 {
  let r: [2]i16 = [300, n]
  return r[0]
}
```

```errors
elements have different types: i32 and u64
cannot assign i32 to i16
```

Tuples agree field by field. A declared type or a concrete struct member supplies the field order for named literals. Otherwise the names must appear in the same order.

```ents
type Pt = (x: i32, y: i32)

func a(n: i64) -> i64 {
  let wide = [(x: 1:u8, y: 2), (x: 300:u16, y: 4)]
  let mixed = [(1, n), (2, 3)]
  let turned = [(y: 1, x: 2), Pt(3, 4)]
  let typed: [2]Pt = [(y: 1, x: 2), (x: 3, y: 4)]
  return mixed[1].1 + wide[1].x + turned[1].x + typed[1].x
}
```

```ents
type Pt = (x: i32, y: i32)

func a() -> i32 {
  let r = [(1, 2), (3, 4, 5)]
  return r[0].0
}

func b() -> i32 {
  let r = [(y: 1, x: 2), (a: 3, b: 4)]
  return r[1].x
}

func c(p: Pt) -> i32 {
  let r = [(y: 1, x: 2), p]
  return r[1].x
}
```

```errors
elements have different types: (int(1), int(2)) and (int(3), int(4), int(5))
elements have different types: (a: int(3), b: int(4)) and (y: int(1), x: int(2))
```

An `if` used as a statement has no value, so its branches can end in anything.

```ents
func one() -> i32 => 1
func two() -> u32 => 2

func f(c: bool, n: i32) {
  if c { one() } else { two() }
  if c { one() } else { n = 2 }
}
```

An array literal in a branch has no type of its own: next to a branch that is a slice or a pointer, it is laid out as one, as it is where a `let` gives the type. The `if` is then of the typed branch's type, and compiles as it does with the type written.

<!-- spec:begin compile -->

```ents
data three = [4:i32, 5, 6]
data pair = [1:i32, 2]

func empty(c: bool, xs: []i32) -> u32 {
  let ys = if c { xs } else { &[] }
  return ys.len
}
func listed(c: bool, xs: []i32) -> i32 {
  let ys = if c { &[7, 8] } else { xs }
  return (ys[1] ?? 0) + ys.len as i32 * 100
}
func arms(k: u32, xs: []i32) -> u32 {
  let ys = if k == 0 { xs } elif k == 1 { &[9] } else { &[0; 4] }
  return ys.len
}
func ptr(c: bool) -> i32 {
  let p = if c { pair } else { &[7, 8] }
  return p[1]
}
func found(i: u32, xss: [][]i32) -> u32 {
  let ys = if let x = xss[i] { x } else { &[3, 3] }
  return ys.len
}

test "a literal branch is of the typed branch's type" {
  assert empty(true, three) == 3
  assert empty(false, three) == 0
  assert listed(true, three) == 208
  assert listed(false, three) == 305
  assert arms(0, three) + arms(1, three) + arms(2, three) == 8
  assert ptr(true) * 10 + ptr(false) == 28
  assert found(0, &[three]) + found(1, &[three]) == 5
}
```

```ents same-wasm
data three = [4:i32, 5, 6]
data pair = [1:i32, 2]

func empty(c: bool, xs: []i32) -> u32 {
  let ys: []i32 = if c { xs } else { &[] }
  return ys.len
}
func listed(c: bool, xs: []i32) -> i32 {
  let ys: []i32 = if c { &[7, 8] } else { xs }
  return (ys[1] ?? 0) + ys.len as i32 * 100
}
func arms(k: u32, xs: []i32) -> u32 {
  let ys: []i32 = if k == 0 { xs } elif k == 1 { &[9] } else { &[0; 4] }
  return ys.len
}
func ptr(c: bool) -> i32 {
  let p: *[2]i32 = if c { pair } else { &[7, 8] }
  return p[1]
}
func found(i: u32, xss: [][]i32) -> u32 {
  let ys: []i32 = if let x = xss[i] { x } else { &[3, 3] }
  return ys.len
}
```

<!-- spec:end -->

An array literal with no type written, of elements of more than one kind, is of the one type they all widen to, and a constant among them meets that type: `[none, p]` is a `[2]?*u8` for `p: ?*u8`, still to be resolved before it is used. Elements with no one such type are an error, not an array of the first one's type:

```ents
func a(p: ?*u8) -> ?*u8 {
  let ps = [none, p]
  return ps[1]
}
func d(s: ?[]u8) -> ?[]u8 {
  let ss = [s, none]
  return ss[1]
}
func b(s: []u8) -> u32 {
  let ss = [0, s]
  return 1
}
func c(n: i32, p: *u8) -> u32 {
  let xs = [p, n]
  return 1
}
data names: []?[]u8 = [none, "ab", "cde"]
data rows: []?[]i32 = [[1, 2], none, [3]]
```

```errors
elements have different types: []u8 and int(0)
elements have different types: *u8 and i32
```

A constant with its type, widened, is one constant of the wider type, whether it is widened by a type written after it, by a `to`, or where it meets a wider type (#881, #890). Widening an `f32` constant is exact, so nothing is left to run. Arithmetic on floats that have their type is not folded: it runs, and its result is widened.

```ents
export func a() -> f64 => (0.1:f32):f64
export func b() -> f64 => (0.1:f32) to f64
export func c() -> i64 => (5:i32):i64
export func d(x: f32) -> f64 => (x):f64
export func met() -> f64 => (1.0 + 1.0):f32
export func stored() -> f64 {
  let x: f64 = (-(0.5 + 0.25)):f32
  return x
}
export func runs() -> f64 => ((0.1:f32) + (0.2:f32)):f32
```

```wat
(func $a (result f64)
  (f64.const 0.10000000149011612)
)
(func $met (result f64)
  (f64.const 2)
)
(func $stored (result f64)
  (local $x f64)
  (local.set $x (f64.const -0.75))
  (local.get $x)
)
(func $runs (result f64)
  (f64.promote_f32 (f32.add (f32.const 0.10000000149011612) (f32.const 0.20000000298023224)))
)
(func $b (result f64)
  (f64.const 0.10000000149011612)
)
(func $c (result i64)
  (i64.const 5)
)
(func $d (param $x f32) (result f64)
  (f64.promote_f32 (local.get $x))
)
```

## Destructuring

A named part of a pattern names a field of the value, in an assignment through a pattern as in a `let`. A part that names no field would leave its variable as it was.

```ents
type Spot = (c: i32, di: i32, room: i32)

func f(s: Spot) -> i32 {
  let q: i32 = 0
  let room: i32 = 0
  (room:, di: q) = s
  (room:, q:) = s
  (nope: q, room: room) = s
  return q + room
}
```

```errors
field 'q' not found in Spot
field 'nope' not found in Spot
```

An assignment to a place starts with a name. Bind a computed pointer before writing through it.

```ents
func zero(p: u32, n: u32) {
  (p as [*]mut u8)[..n] = 0
}
```

```errors
a place being assigned starts with a name: bind what it is reached through first, 'let v = p as [*]mut u8', then 'v[..n] = 0'
```

```ents
func zero(p: u32, n: u32) {
  let bytes = p as [*]mut u8
  bytes[..n] = 0
}
```

A tuple pattern takes only a plain assignment.

```ents
func f(a: u32, b: u32) { (a, b) += (1, 2) }
```

```errors
a tuple pattern takes only '=': apply '+=' to each variable separately
```

## Globals

A plain pointer is never zero. A global that is set before it is read is declared with no value, and one that may have no address is an optional pointer.

```ents
global w: [*]mut i32 = 0
global p: *mut u8 = 1 - 1
global v: *u8 = 0 as *u8
global pending: ?[*]mut i32 = none
global later: [*]mut i32
```

```errors
a plain pointer is never 0: declare the global with no value, global w: [*]mut i32, and set it before it is read
a plain pointer is never 0: declare the global with no value, global p: *mut u8, and set it before it is read
a plain pointer is never 0: declare the global with no value, global v: *u8, and set it before it is read
```

A global starts as a constant: a literal, a constant expression, or the address of data. An integer literal can start an integer global. Write a float literal or a cast for a float global.

```ents
def page = 64 * 1024
data table = [1:u8, 2, 3]

global size: u32 = 4 * page
global ratio: f64 = 3.0 / 2.0
global count: i64 = table.len
global mask: u8 = 0xF << 4
global base: [*]u8 = table
```

Integer division gives an integer. An explicit cast converts the result to a float. A sum of typed bytes is computed as a byte before it reaches its destination, and has to be one. A cast wraps.

<!-- spec:begin compile -->

```ents
global halves: f64 = (7 / 2) to f64
global pairs: i32 = 7 / 2
global bytes: i32 = 200:u8 + 55:u8
global wrapped: i32 = 300 as u8

test "typed operands keep their type" {
  assert halves == 3.0 && pairs == 3 && bytes == 255
  assert wrapped == 44
}
```

<!-- spec:end -->

```ents
global over: u8 = 200 + 100
global typed: i32 = 200:u8 + 100:u8
global zero: u8 = 255:u8 + 1
```

```errors
cannot assign int(300) to u8
300 does not fit u8: a constant does not wrap. To wrap, write 44:u8
256 does not fit u8: a constant does not wrap. To wrap, write 0:u8
```

A numeric cast of a constant gives the value the cast gives at run time. A global can also start with an address held as another pointer type or as a 32-bit integer.

```ents
def page = 64 * 1024
data table = [1:u8, 2, 3]

global bits: u32 = -1 as u32
global byte: u8 = 300 as u8
global whole: i32 = 2.9 to i32
global wide: i64 = page as i64
global words: [*]u16 = table as [*]u16
global start: u32 = table as u32
```

A global can be a slice, a struct, an array or a wide integer. Each of its parts starts as a constant.

```ents
type Size = (w: i32, h: f64)

data table = [1:i32, 2, 3]

global order: []i32 = &[]
global view: []i32 = (table as [*]i32, 2:u32)
global size: Size = Size(3, 2.0 + 2.0)
global row: [2]i64 = [1 << 40, 5:i64]
global total: u128 = 1:u128 << 100

func f(s: []i32) -> u32 {
  order = s
  size.h += 1.0
  total += 1
  return order.len
}
```

A value that only exists at run time can't start one: assign it in a function. A float literal type must fit the integer it is cast to after truncation.

```ents
func one() -> i32 => 1

global a: i32 = one()
global b: i32 = a
global c: u8 = 200 + 100
global d: i64 = one() as i64
global e: u32 = (-1.5) to u32
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
cannot assign int(300) to u8
global initializer must be a compile-time constant
-1.5 is out of the range of u32
global initializer must be a compile-time constant
```

## Defer

A deferred expression is a call, run when its block exits. Anything else is refused, such as an `if` or a sum. An assignment is no expression, so `defer n = 1` doesn't parse.

```ents
func done(n: u32) { }

func f(n: u32) {
  defer done(n)
  defer if n > 0 { done(n) }
  defer n + 1
}
```

```errors
defer takes a call: defer f(x)
defer takes a call: defer f(x)
```

## Variables of a loop and an if let

A variable that a `for` or an `if let` binds is seen in its body only, and never has the name of a variable seen where it is written: it neither hides a variable nor changes one. That is a parameter, a `let` before it in its block or a block around it, a variable of a loop or `if let` around it, a global, or a `def` or `data` block, whose name stands for a value wherever it is written.

```ents
global g: u32 = 1
def k = 30
data xs = [1:u32, 2, 3]

func after() -> u32 {
  let c: u32 = 5
  for c in 3 { }
  return c
}

func count(n: u32) -> u32 {
  let t: u32 = 0
  for n in n { t += 1 }
  return t
}

func filled() -> (n: u32) {
  n = 0
}

func nested() {
  for i in 3 {
    for i in 4 { }
  }
}

func wide(c: bool) -> i64 {
  let i: i64 = 5000000000
  if c {
    for i in 3 { }
  }
  return i
}

func indexed() -> u32 {
  let v: u32 = 100
  for i, v in xs { }
  return v
}

func names() {
  for g in 3 { }
  for k in 3 { }
  for xs in 3 { }
}

func get(p: ?*u32) -> u32 {
  if let p = p {
    return p.*
  }
  return 0
}

func other(p: ?*u32) -> f64 {
  let q: f64 = 0.5
  if let q = p {
    return q.* to f64
  }
  return q
}

```

```errors
'c' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 6:7)
'n' is already declared: a loop variable cannot reuse the name of a parameter (first declared at 11:12)
'i' is already declared: a loop variable cannot reuse the name of a loop variable in scope (first declared at 22:7)
'i' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 28:7)
'v' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 36:7)
'g' is already declared: a loop variable cannot reuse the name of a global (first declared at 1:8)
'k' is already declared: a loop variable cannot reuse the name of a def (first declared at 2:5)
'xs' is already declared: a loop variable cannot reuse the name of a data block (first declared at 3:6)
'p' is already declared: an if let binding cannot reuse the name of a parameter (first declared at 47:10)
'q' is already declared: an if let binding cannot reuse the name of a variable in scope (first declared at 55:7)
```

After the body the names are free again: two loops one after the other can both use `i`, a `let` after a `for c` declares a variable of its own, and `if let`s in turn can bind one name to values of different types. A `let` in a loop's body is seen to the end of the body, as a `let` in any block is. A function has no value, and a binding of its name hides it in the body.

```ents
data bytes = [1:u8, 2, 3]
data wides = [1.5, 2.5]
data cells = [7:u32, 8, 9]

func scale() -> f64 => 2.0

func total(p: ?*f64) -> f64 {
  let s: f64 = 0.0
  for i in 3 { s += i to f64 }
  for i in 4 { s += i to f64 }
  for v in bytes {
    let last = v
    s += last to f64
  }
  for v in wides { s += v }
  if let q = cells[1] { s += q to f64 }
  if let q = p { s += q.* }
  for scale in 2 { s += scale to f64 }
  let last: u8 = 3
  s += last to f64
  let i: i64 = 5000000000
  let v: f64 = 0.5
  return s * scale() + v
}
```

## Structs in memory

A struct, tuple or slice can be an element or a pointee, and is read and written whole or field by field. A field of the struct a pointer points to is written `p.x`.

```ents
type Spot = (c: i32, di: i32, room: i32)
type Lane = (cells: []i32, free: i32)
type Option = (d: i32, lane: Lane)

func third(list: [*]mut Spot, opts: [*]mut Option, p: *mut Spot) -> i32 {
  list[2] = Spot(20, 1, 2)
  let s = list[2]
  p.* = s
  p.c += 1
  opts[1].lane.free = p.c
  opts[1].lane.cells = opts[0].lane.cells
  let t = opts[1].lane.free
  for x in opts[1].lane.cells { t += x }
  let all: []Spot = (list, 3:u32)
  for spot in all { t += spot.room }
  return t
}
```

A write to a field goes through whatever holds the outermost struct, so that has to be mutable: the pointer `p` in `p.x = v`, the array in `rows[i].at.x = v`. A struct in a variable is written without one.

```ents
type Spot = (c: i32, di: i32)
type Row = (tag: u8, v: [3]i32, at: Spot)

func a(p: *Spot) { p.c = 5 }
func b(rows: [*]Row) { rows[1].at.c = 5 }
func c(r: *Row) { r.v[0] = 1 }
func d(rows: []Row) { rows[0] = Row(1, [1, 2, 3], Spot(4, 5)) }
func e(r: Row, m: *mut Row) {
  r.at.c = 5
  m.at.c = 5
  m.v[2] = r.v[0]
}
```

```errors
cannot write through const pointer
cannot write through const pointer
cannot write through const pointer
writing to an element of a slice needs its index checked: use if let on its address (&s[i])
cannot write through const slice
```

A type view (`p.u32`) is the same memory seen as `u32` values, as far as its source reaches: a `[]u8` of n bytes is a `[]u32` of n / 4, rounded down, a `*[18]u8` is a `*[4]u32`, and a `[*]u8`, whose end nobody knows, is a `[*]u32`, unchecked. It is as mutable as its source. It loads nothing, so there is no place behind it to assign to. Its element is the place, indexed as any element of its type is.

```ents
data buf = mut [0:u8; 16]

func a(p: [*]mut u8) -> u32 {
  p.u32[0] = 0x01020304
  buf.u16[1] = 7
  return p.u32[0]
}
func b(i: u32) -> u32 => buf.u32[i] ?? 0
func c(s: []u8) -> u32 => s.u32.len
```

```ents
data buf = mut [0:u8; 18]

func a(p: [*]mut u8) { p.u32 = 0x01020304 }
func b(s: []mut u8) { s.f64 += 1.5 }
func c() { buf.u16 = 7 }
func d() -> u32 => buf.u32[4]
func e(i: u32) -> u32 => buf.u32[i]
```

```errors
cannot assign to .u32: it is the memory seen as [*]mut u32, not the u32 at its start — write .u32[0] = value to store one
cannot assign to .f64: it is the memory seen as []mut f64
cannot assign to .u16: it is the memory seen as *mut [9]u16
index 4 out of bounds for *mut [4]u32
runtime index on *mut [4]u32 requires 'if let' or '??'
```

A `bool` is 0 or 1, and memory can hold any byte, so `.bool` is no view. A pointer that carries its end in its memory (`*[!]T`) is viewed as the slice it is (`cstr(p)`).

```ents
func a(s: []u8) -> bool => s.bool[0]
func b(p: *[!]u8) -> u32 => p.u32[0]
func c(p: *[!]u8) -> u32 => cstr(p).u32[0] ?? 0
```

```errors
.bool is no view: a bool has bit patterns that are no bool; read the bytes, .u8, and compare them (b != 0)
cannot view *[!]u8: a terminated array has no length to view; make it a slice first, cstr(z)
```

`view(T, p)` is the same for a struct, a tuple or an array of numbers: a `*[20]u8` seen as `Pt`s of 8 bytes is a `*[2]Pt`. A type with bit patterns that are no value of it is not viewed.

<!-- spec:begin compile -->

```ents
type Pt = (x: i32, y: i32)
data buf = mut [0:u8; 20]

func b(s: []u8) -> u32 => view(Pt, s).len

test "a view of structs keeps its source's extent" {
  let p = view(Pt, buf)
  p[1].y = 7
  assert buf[12] == 7
  assert b(buf) == 2
}
```

<!-- spec:end -->

```ents
data buf = [0:u8; 20]

func c() -> u32 => view(bool, buf).len
```

```errors
cannot view memory as bool: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
```

A fixed array held by value has no `.ptr`, in registers or read out of memory; one that lies in memory has the address of its place:

```ents
type Row = (cells: [2]i32, n: i32)

func a(x: i32, y: i32) -> u32 {
  let v = [x, y]
  return v.ptr as u32
}
func b(p: *Row) -> u32 => p.cells.ptr as u32
func c(p: *Row) -> u32 => (&p.cells).ptr as u32
func d(p: *Row) -> [*]i32 => p.cells as [*]i32
func e(p: *Row) -> [*]i32 => (&p.cells) as [*]i32
```

```errors
cannot take .ptr of [2]i32: a fixed array held by value has no address
cannot take .ptr of [2]i32: a fixed array held by value has no address (where it lies in memory, (&p.cells).ptr is its address)
cannot cast [2]i32 to [*]i32: take the array's address first, (&p.cells) as [*]i32
```

Its address is also what a number is made of, and where it is read through a pointer, that is the address:

```ents
type Row = (cells: [2]i32, n: i32)

func a(p: *Row) -> u32 => p.cells as u32
func b(p: *[2]u8) -> u32 => p.* as u32
func c(p: *[2]u8) -> *u8 => p.* as *u8
func d(p: *Row) -> f32 => p.cells as f32
func e(x: i32) -> u32 => [x, 2] as u32
```

```errors
cannot cast [2]i32 to u32: take the array's address first, (&p.cells) as u32
cannot cast [2]u8 to u32: take the array's address first, (p) as u32
cannot cast [2]u8 to *u8: take the array's address first, (p) as *u8
cannot cast [2]i32 to f32
cannot cast [2]i32 to u32
```

An array literal indexed where it is written is its elements, held in registers: a constant index picks one, and any other is an error, as for a fixed array in a variable:

```ents
func a(x: u32, y: u32) -> u32 => [x, y][1]
func b(x: u32, y: u32, i: u32) -> u32 => [x, y][i]
func c(i: u32) -> i32 => [10, 20, 30][i] ?? 7
func e(x: u32) -> u32 => [x, x][2]
```

```errors
dynamic index on value type [2]u32
dynamic index on value type [3]int(10|20|30)
index 2 out of bounds for [2]u32
```

An index of literals is an `i32`, of an array in registers as of one behind an address: each literal it is computed from has to fit one, whatever the index comes to. So has each that a `let` with no type is computed from, and the message says where to write the type. A shift's count is an `i32` whatever is shifted, and a literal that meets a type is of that type: no type written there would help.

```ents
func a(x: u32) -> u32 { let vs: [3]u32 = [x, x, x]  return vs[4294967290 % 3] }
func b(x: u32) -> u32 { let vs: [3]u32 = [x, x, x]  vs[4294967290 % 3] = 1  return vs[0] }
func c(p: *[3]u32) -> u32 { return p[4294967290 % 3] }
func d(x: u32) -> u32 { let vs: [3]u32 = [x, x, x]  return vs[4294967290:u32 % 3] + vs[(4294967290 % 3):u32] }
func e() -> i32 { let x = 4294967290 % 3  return x }
func f() -> i32 { let x = 1 << (4294967290 % 3)  return x }
func g(x: i32) -> i32 => x + (4294967290 % 3)
```

```errors
4294967290 doesn't fit i32: write a type on the literals it is computed from
4294967290 doesn't fit i32: write a type on the literals it is computed from
4294967290 doesn't fit i32: write a type on the literals it is computed from
4294967290 doesn't fit i32: write a type on the literals it is computed from
4294967290 doesn't fit i32
4294967290 doesn't fit i32
```

The number of a `def` is computed there too. Where each literal fits, the index is the number that they come to, and picks that element.

```ents
def third = 5000000000 % 3
func f(vs: [3]u32) -> u32 => vs[third]
```

```errors
5000000000 doesn't fit i32: write a type on the literals it is computed from
```

```ents
func held(a: u32, b: u32, c: u32) -> u32 { let vs = [a, b, c]  return vs[5 % 3] * 100 + vs[(7 - 6) << 1] * 10 + vs[8 / 2 - 4] }
func parts(t: (u8, u8), x: u8) -> u8 { let vs = [t.0, t.1, x]  return vs[-3 + 4] }
test "the element at that index" { assert held(1, 2, 3) == 331 && parts((4, 5), 6) == 5 }
```

A constant index is any the compiler works out, not only a literal: `(1)`, `0 + 1`, `1 - 1` or a `def`. The elements are the type the literal settles on, as they are in a `let`: strings of different lengths are slices. Laid out in memory with `&`, a literal with no type written is that type too, and is indexed at run time:

<!-- spec:begin compile -->

```ents
def one = 1

func a(x: i32, y: i32) -> i32 => [x, y][(1)]
func b(x: i32, y: i32) -> i32 => [x, y][0 + 1]
func c(x: i32, y: i32) -> i32 => [x, y][1 - 1]
func d(x: i32, y: i32) -> i32 => [x, y][one]
func e() -> u32 => ["ab", "cde"][0 + 1].len
func g(x: i32, y: i32, i: u32#2) -> i32 {
  let p = &[x, y]
  return p[i]
}
func h(i: u32#3) -> i32 {
  let p = &[10, 20, 30]
  return p[i]
}
func k(i: u32#2) -> u32 => (&["ab", "cde"])[i].len

test "a constant index picks an element, and a literal laid out with & is indexed at run time" {
  assert a(7, 9) == 9
  assert b(7, 9) == 9
  assert c(7, 9) == 7
  assert d(7, 9) == 9
  assert e() == 3
  assert g(7, 9, 0) == 7
  assert g(7, 9, 1) == 9
  assert h(2) == 30
  assert k(1) == 3
}
```

<!-- spec:end -->

## Structs in array literals

An element of an array literal can be a struct, written as a tuple or with its constructor. It is checked field by field, so a literal field takes its field's type. A slice field can be a string.

```ents
type Mixed = (a: u64, b: u8, name: []u8)

data table: *[2]Mixed = [(1, 2, "x"), Mixed(name: "yz", a: 3, b: 4)]

func f(n: u8) -> u64 {
  let local: *[2]Mixed = &[(1, n, "x"), (5, 6, "y")]
  return local[0].a + table[1].a
}
```

```ents
type Mixed = (a: u64, b: u8, name: []u8)

data table: *[2]Mixed = [(1.5, 2, "x"), (1.0, 300, "y")]
```

```errors
cannot assign float(1.5) to u64
cannot assign float(1) to u64
cannot assign int(300) to u8
```

A literal may give its first fields by position and the rest by name. It meets its struct as an element of an array and as the value of a branch, as it does in a `let` (#872): an element without a name is the field at its place.

<!-- spec:begin compile -->

```ents
type T = (x: u32, w: u32)

func element(a: u32) -> u32 {
  let v: [2]T = [(a, w: a + 1), (w: 4, x: 3)]
  return v[0].x * 1000 + v[0].w * 100 + v[1].x * 10 + v[1].w
}
func branch(c: bool, a: u32) -> u32 {
  let v: T = if c { (a, w: a + 1) } else { (a + 2, w: a) }
  return v.x * 10 + v.w
}
func result(c: bool, a: u32) -> T => if c { (a, w: a + 1) } else { (w: 1, x: 2) }
func beside(c: bool, t: T) -> T => if c { (9, w: 8) } else { t }

test "a literal of positions and names, as an element and a branch" {
  assert element(1) == 1234
  assert branch(true, 1) == 12 && branch(false, 1) == 31
  assert result(true, 5).w == 6 && result(false, 5).x == 2
  assert beside(true, (x: 1, w: 2)).x == 9 && beside(false, (x: 1, w: 2)).w == 2
}
```

<!-- spec:end -->

```ents
type T = (x: u32, w: u32)

func twice(a: u32) -> T {
  let v: T = (a, x: a)
  return v
}
```

```errors
T: field 'x' is given twice
```

So is an element that is an array, in an array held in registers (`[2][3]u16`): a literal row is checked element by element against the row's element type, wherever the array meets its type, a `let`, an argument or a field.

<!-- spec:begin compile -->

```ents
type S = (n: u8, m: [2][2]u8)

func pick(w: [2][3]u16) -> u16 => w[1][2]
func rows(k: u8) -> u8 {
  let x: [2][2]u8 = [[k, 2], [3; 2]]
  let s = S(1, [[5, 6], [7, 8]])
  return x[0][0] + x[1][1] + s.m[1][0]
}

test "a row literal of an array held in registers takes the row's element type" {
  assert pick([[1, 2, 3], [4, 5, 300]]) == 300
  assert rows(9) == 19
}
```

<!-- spec:end -->

```ents
func f() -> u8 {
  let x: [2][2]u8 = [[1, 2], [3, 300]]
  return x[0][0]
}
```

```errors
cannot assign int(300) to u8
```

## Literals for mutable pointers and slices

A literal is constant unless it is written with `mut`, and only a `data` declaration's value can write it: a writable cell is declared once, at the top of a module or a `test`, and used by its name. `mut` makes all of a literal writable and its own: the rows of a table, the elements of a slice of slices and the slice fields of its structs too. Inside a data value, `mut` can also mark one element (`[mut "ab", "cd"]`).

```ents
type Buf = (bytes: []mut u8, n: u32)

data s: []mut i32 = mut [20, 8]
data t: *mut [2][2]i32 = mut [[1, 2], [1, 2]]
data q: *[2][]mut u8 = [mut "ab", mut "cd"]
data r: [][]mut u8 = mut [[1, 2], [3, 4]]
data bufs: *mut [1]Buf = mut [([0:u8; 4], 0)]
data buf: []mut u8 = mut [0:u8; 20]
data hello = mut "hello"
data cell = mut 0:u32
data ab = mut "ab"

func fill(buf: []mut u8) -> u32 => buf.len

func count(s: []u8) -> u32 => s.len

func f() -> u32 {
  return fill(hello) + fill(buf) + fill(bufs[0].bytes) + cell.* + ab.fill() + count(buf[2..] ?? "") + fill(buf[2..] ?? [])
}
```

Where a mutable pointer or slice is wanted, a literal without the keyword is an error. In a data value the error shows the literal written with it; in a function, it says to declare the cell or to allocate the memory. The empty literal `[]` has no element to write, so it is a `[]mut T` as it is; for an empty string the error says to write `[]`.

```ents
type Buf = (bytes: []mut u8, n: u32)

data s: []mut i32 = [20, 8]
data t: *mut [2][2]i32 = [[1, 2], [1, 2]]
data q: *[2][]mut u8 = [mut "ab", "cd"]
data r: [][]mut u8 = [[0:u8; 2]; 3]
data e: []mut u8 = ""
data empty: []mut u8 = []

func fill(buf: []mut u8) -> u32 => buf.len

func f(x: i32) -> u32 {
  let buf: []mut u8 = [0:u8; 20]
  let b: Buf = ([0:u8; 4], 0)
  let p: *mut [2]i32 = [x, 8]
  return fill("hello") + fill(buf) + "ab".fill() + fill(buf[2..] ?? [])
}

func g(x: []u8) -> u32 {
  let parts: []mut []u8 = ["a", x, "b"]
  return parts.len
}
```

```errors
a literal is constant: write `mut [20, 8]` for a []mut i32
a literal is constant: write `mut [[1, 2], [1, 2]]` for a *mut [2][2]i32
a literal is constant: write `mut "cd"` for a []mut u8
a literal is constant: write `mut [0:u8; 2]` for a []mut u8
a literal is constant: write `[]` for an empty []mut u8
a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut [0:u8; 20]`, and use its name, or allocate the memory (lib/stack.ents)
a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut [0:u8; 4]`
a literal is constant, and a *mut [2]i32 is writable: declare a `data` cell, store the values into it
argument 1: a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut "hello"`
receiver: a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut "ab"`
a literal is constant, and a []mut []u8 is writable: declare a `data` cell, store the values into it
```

That holds of an `[]` wherever it is written: an element of an array, in data and in a function, and where the slice is an optional one.

```ents
data texts: *[3][]mut u8 = [mut "ab", [], mut "c"]
data rows: [][]mut u32 = [[]]
data maybe: *[3]?[]mut u8 = [[], none, mut "abc"]
func rows_of() -> u32 {
  let s: [][]mut u8 = &[[], []]
  let held: [2][]mut u8 = [[], texts[0]]
  return s.len * 10 + held[0].len + held[1].len
}
test "no element, so nothing to write" {
  assert texts[1].len == 0 && texts[2].len == 1 && rows.len == 1 && rows_of() == 22
  assert maybe[0] != none && maybe[1] == none
}
```

```ents
data texts: *[3][]mut u8 = [mut "ab", [], "c"]
data rows: [][]mut u32 = [[], [1]]
```

```errors
a literal is constant: write `mut "c"` for a []mut u8
a literal is constant: write `mut [1]` for a []mut u32
```

Outside a data value, `mut` before a literal is an error wherever it stands, in a `test` too: a function writes to a cell declared with `data`, or to memory it allocates.

```ents
type Pt = (x: i32, y: i32)

func fill(buf: []mut u8) -> u32 => buf.len

func f(x: i32) -> u32 {
  let buf: []mut u8 = mut [0:u8; 20]
  let cell: *mut u32 = mut 0
  let p = mut Pt(x, 2)
  return fill(mut "hello") + buf.len + cell.*
}

test "a test declares its cells as data" {
  data cell = mut 0:u32
  cell.* = 4
  assert cell.* == 4
  let local = mut [1:u8, 2]
}
```

```errors
`mut [0:u8; 20]` would be a writable cell, which only `data` declares: declare `data name = mut [0:u8; 20]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 0` would be a writable cell, which only `data` declares
`mut Pt(x, 2)` would be a writable cell, which only `data` declares
`mut "hello"` would be a writable cell, which only `data` declares
`mut [1:u8, 2]` would be a writable cell, which only `data` declares
```

`mut` goes on the literal itself, so before a method call it is a syntax error that shows the parentheses (written so, it is then refused as a cell outside data):

```ents
func fill(buf: []mut u8) -> u32 => buf.len
func f() -> u32 => mut "ab".fill()
```

```errors
mut goes on the literal itself: write (mut "ab").fill()
```

## Values in a literal in memory

The value of a repeat literal, and each element of an array literal inside another, meets the element type as an element of the outer literal does: it widens to it, or it is an error.

```ents
data zeros: *mut [4]u8 = mut [0; 4]
data rows: [][]u32 = [[1, 2], [3, 4]]

func f(n: i32) -> i64 {
  let wide: *[3]i64 = &[n; 3]
  return wide[2]
}
```

```ents
data flags: []u32 = [true; 3]
data rows: [][]u8 = [[300, 1], [2, 3]]

func f(n: i32) -> u8 {
  let bytes: *[3]u8 = &[n; 3]
  return bytes[0]
}
```

```errors
cannot assign bool to u32
cannot assign int(300) to u8
cannot assign i32 to u8
```

Data is laid out when the program is compiled, and nothing fills it in later: each value in it is a literal, a constant expression, or the name of data declared before it. In a function, a literal's values known only at run time are stored into it when it is evaluated, except in a literal laid out apart from it: an element of a slice of slices. The rows of an array of arrays lie in it, and are stored into as its elements are.

```ents
def k = 4
type Ref = (p: *[3]i32, n: u32)

data ones: *[3]i32 = [1, 1, 1]
data xs: *[4]u32 = [1 + 1, k * 2, sizeof(u64), 0xFFFFFFFF]
data refs: *[2]Ref = [(ones, 3), Ref(ones, k)]
data names: [][]i32 = [ones, [k, 1]]

func f(x: i32) -> i32 {
  let a: *[2]i32 = &[x, 2]
  let p: *[2][2]i32 = &[[x, 1], [2, 3]]
  let s: [][]i32 = &[ones, [x, 1]]
  return a[0] + p[0][0]
}
```

```errors
an element of [][]i32 is laid out at compile time: its values must be constants
```

```ents
global g: i32 = 3
func one() -> i32 => 1
type Ref = (p: *[3]i32, n: u32)

data ones: *[3]i32 = [1, 1, 1]
data a: *[2]i32 = [g, 1]
data b: *[2]i32 = [one(), 1]
data c: *[1]Ref = [(ones, g as u32)]
data d: [][]i32 = [[g, 1], [2]]
data e: *[2][2]i32 = [[g, 1], [2, 3]]
data f = (g, 1)
```

```errors
data 'a' is laid out at compile time: its values must be constants
data 'b' is laid out at compile time: its values must be constants
data 'c' is laid out at compile time: its values must be constants
an element of [][]i32 is laid out at compile time: its values must be constants
data 'e' is laid out at compile time: its values must be constants
data 'f' is laid out at compile time: its values must be constants
```

An array literal for a `*[N]T` has N elements, and each row of a `*[N][M]T` has M. Behind a pointer a string is the bytes of all the elements, rows and all: `"abcd"` is a `*[2][2]u8`, and so is `["ab", "cd"]`.

```ents
data a: *[3]i32 = [1, 2, 3]
data b: *[2]u16 = "abcd"
data c: *[2][2]u8 = ["ab", "cd"]
data d: *[2][2]i32 = [[1, 2], [3, 4]]
data e: *[4]u8 = [7; 4]
data f: *[!]u8 = "abc"
data g: [*]u32 = "abcd"
```

```ents
data a: *[3]i32 = [1, 2]
data b: *[2]i32 = [1, 2, 3]
data c: *[3]i32 = [1; 2]
data d: *[2][2]i32 = [[1, 2], [3]]
data e: [][2]i32 = [[1, 2], [3, 4, 5]]
data f: *[8]u8 = "abcd"
data g: *[4]u32 = "abcd"
data h: *[2][2]u8 = "abc"
data row: *mut [4][]u8 = mut "abcd"
```

```errors
cannot assign 2 elements to *[3]i32
cannot assign 3 elements to *[2]i32
cannot assign 2 elements to *[3]i32
cannot assign 1 element to [2]i32
cannot assign 3 elements to [2]i32
cannot assign a string of 4 bytes to *[8]u8
cannot assign a string of 4 bytes to *[4]u32
cannot assign a string of 3 bytes to *[2][2]u8
cannot assign a string literal to *mut [4][]u8 — a string is bytes ([]u8); write the []u8 elements as an array literal
```

So does a type given by its name: a name for the pointer, for the array it points to, or for an element of a literal laid out apart is the type it names.

```ents
type Three = [3]i32
type Triple = *[3]i32
type Row = []i32
type Pair = *[2]i32

data a: *Three = [1, 2]
data b: Triple = [1, 2, 3, 4]
data c: *Three = "ab"

func first(p: *Three) -> i32 => p[0]
func short() -> i32 => first(&[1, 2])

func rows(x: i32) -> i32 {
  let s: []Row = &[[x, 2], [3]]
  let t: *[2]Pair = &[[x, 2], [3, 4]]
  return 0
}
```

```errors
cannot assign 2 elements to *Three
cannot assign 4 elements to Triple
cannot assign a string of 2 bytes to *Three
argument 1: cannot assign 2 elements to *Three
an element of []Row is laid out at compile time: its values must be constants
an element of *[2]Pair is laid out at compile time: its values must be constants
```

An element of an array of pointers given a literal is the address of that literal, laid out apart: it has the count its pointer says, its values are constants, and a tuple is not a pointer to a struct.

```ents
type Pt = (x: i32, y: i32)
data ones: *[2]i32 = [1, 1]
data a: *[2]*[2]i32 = [[1, 2], ones]
data b: *[2][*]u8 = ["ab", "cde"]
data c: *[2]*[2]i32 = [[1, 2, 3], [4, 5]]
data d: *[2]*[2]u8 = ["abc", "de"]
data e: *[1]*Pt = [(1, 2)]

func f(x: i32) -> i32 {
  let p: *[2]*[2]i32 = &[[x, 2], ones]
  return p[0][0]
}
```

```errors
cannot assign 3 elements to *[2]i32
cannot assign a string of 3 bytes to *[2]u8
cannot assign (int(1), int(2)) to *Pt
an element of *[2]*[2]i32 is laid out at compile time: its values must be constants
```

A cell repeated for mutable pointers, alone or in a struct or a row, is laid out again for each copy, at compile time: each copy is a cell of its own. A pointer that is no cell is copied as it is.

<!-- spec:begin compile -->

```ents
type Pt = (x: i32, y: i32)
type Box = (p: *mut Pt)
data a: *[2]*mut Pt = [mut (1, 2); 2]
data boxes: *[2]Box = [(p: mut (1, 2)); 2]

func h(q: *mut Pt) -> *[2]Box => &[(p: q); 2]

test "each copy of a repeated cell is a cell of its own" {
  a[0].x = 5
  assert a[1].x == 1
  boxes[1].p.y = 7
  assert boxes[0].p.y == 2
  let two = h(a[0])
  two[1].p.y = 9
  assert a[0].y == 9
}
```

<!-- spec:end -->

Its values are constants, as everything in data is, and so are the other values of a struct that holds one:

```ents
global g: i32 = 3
type Pt = (x: i32, y: i32)
type Box = (p: *mut Pt, n: i32)
data a: *[2]*mut Pt = [mut (g, 2); 2]
data b: *[2]Box = [(mut (1, 2), g); 2]
```

```errors
an element of *[2]*mut Pt is laid out at compile time: its values must be constants
an element of *[2]Box is laid out at compile time: its values must be constants
```

A range copy writes its destination, as a write through an index does: it is a `*mut` pointer.

```ents
data src = [1:u8, 2, 3, 4]
data dst = [0:u8; 4]
data out = mut [0:u8; 4]

func a() { dst[..] = src }
func d(p: *[4]u8) { p[..] = src }
func e() { out[..] = src }
```

```errors
cannot write through a const range — use *mut or []mut for mutable access
cannot write through a const range — use *mut or []mut for mutable access
```

`memcpy`, `memset` and `memzero` are gone: a range copy (`dst[a..b] = src[c..d]`) is one `memory.copy`, and a range fill (`dst[..] = 0`, `dst[a..b] = 7`) one `memory.fill`.

```ents
data dst = mut [0:u8; 4]

func a() { memcpy(dst, dst, 4) }
func b() { memset(dst, 7, 4) }
func c() { memzero(dst) }
```

```errors
unknown identifier 'memcpy'
unknown identifier 'memset'
unknown identifier 'memzero'
```

## Slices from a pointer and a length

A pair `(ptr, len)` where a slice is expected is that slice, whatever its elements are.

```ents
type Spot = (c: i32, di: i32)
type Lane = (cells: []i32, at: Spot)

global lanes: []Lane = &[]
global rows: [][]i32 = &[]

func f(p: [*]Lane, q: [*][]i32, n: u32) -> u32 {
  lanes = (p, n)
  let all: [][]i32 = (q, n)
  rows = all
  return lanes.len + rows.len
}
```

Its two parts are checked like any value that meets a type: a pointer to the slice's elements, as writable as the slice, and a length that an i32 holds.

```ents
func f(p: [*]i32, n: u64) {
  let a: []mut i32 = (p, 2)
  let b: []u8 = (p, 2)
  let c: []i32 = (p, n)
}
```

```errors
slice pointer: cannot assign [*]i32 to [*]mut i32
slice pointer: cannot assign [*]i32 to [*]u8
slice length: cannot assign u64 to u32
```

No other tuple is a slice. One value in parentheses is that value, so it has to be a slice itself.

```ents
global word: []u8 = ("abc")

func f(s: []u8) -> u32 {
  let t: []u8 = (s)
  return t.len + word.len
}
```

```ents
global a: []mut i32 = (0)
global b: []i32 = (1, 2, 3)

func f() {
  let c: []i32 = ()
}
```

```errors
cannot assign int(0) to []mut i32
cannot assign (int(1), int(2), int(3)) to []i32
cannot assign () to []i32
```

So is an element of a literal of slices: a value in parentheses is that value, and a many-pointer has no length to be one.

```ents
data room = mut [0:u8; 64]

func f() -> u32 {
  let xs: [][]u8 = &[(room as [*]u8)]
  let ys: [][]mut u8 = &[((room as [*]mut u8)), room]
  return xs.len + ys.len
}
```

```errors
cannot assign [*]u8 to []u8
cannot assign [*]mut u8 to []mut u8
```

<!-- spec:begin compile -->

```ents
data text = "abc"
data more = "hello"

func total(xs: [][]u8) -> u32 {
  let n: u32 = 0
  for x in xs { n += x.len }
  return n
}

test "values in parentheses among slices" {
  let s: []u8 = more
  let xs: [][]u8 = &[(text), ("ab"), (s), ((text as [*]u8, 2))]
  assert total(xs) == 3 + 2 + 5 + 2
}
```

<!-- spec:end -->

## Slices from a pointer to an array

A `*[N]T` is a `[]T` of length `N` wherever it meets one: an argument, an initializer, an assignment, a returned value, an expression body, a branch, a field of a struct or tuple literal, and under a name for the slice type.

<!-- spec:begin compile -->

```ents
data text = "abc"
data more = "hello"
type S = []u8
type Holder = (s: []u8, n: u32)

global g: []u8 = text

func ret() -> []u8 { return text }
func arrow() -> []u8 => text
func pick(c: bool) -> []u8 => if c { text } else { more }
func arm(k: u32) -> []u8 => if k == 0 { text } else { more }
func built() -> Holder => Holder(text, 1)
func literal() -> Holder => (s: more, n: 2)
func pair() -> ([]u8, u32) => (text, 3)
func named() -> u32 {
  let s: S = "abcd"
  s = more
  return s.len
}
func fields() -> u32 {
  let t = (s: text, n: 1:u32)
  let h = Holder(t.s, t.n)
  return h.s.len
}

test "each has the length of its array" {
  assert g.len == 3
  assert ret().len == 3
  assert arrow().len == 3
  assert pick(false).len == 5
  assert arm(0).len == 3
  assert built().s.len == 3
  assert literal().s.len == 5
  let (p, n) = pair()
  assert p.len == 3
  assert named() == 5
  assert fields() == 3
}
```

<!-- spec:end -->

A struct or tuple that is already a value holds a pointer, one wasm value where the slice is two: it is not converted as a whole. Built from its fields, as a literal is, each field converts (`fields` above).

```ents
data text = "abc"
type Holder = (s: []u8, n: u32)

func f() -> u32 {
  let t = (s: text, n: 1:u32)
  let h: Holder = t
  return h.s.len
}
```

```errors
cannot convert (s: *[3]u8, n: u32) to Holder implicitly: convert its fields
```

A table converts the same way, to a slice of rows (`[][2]u16`), in a constructor as in a literal, and in a generic type's constructor. Pointers to arrays of different lengths in one literal are slices of their own lengths, with no type written for it (`[three, four]` is a `[2][]i32`), in a tuple, in rows, in the branches of an `if` and in a global too.

<!-- spec:begin compile -->

```ents
type Rows = (rows: [][2]u16, base: u32)
type Outer = (inner: Rows, k: u32)
func Of(comptime R: type) -> type => (rows: []R, base: u32)

data table: *[2][2]u16 = [[100, 200], [300, 400]]
data three: *[3]i32 = [1, 2, 3]
data four: *[4]i32 = [4, 5, 6, 7]

func count(r: Rows) -> u32 => r.rows.len
func cell(r: Rows) -> u16 => if let row = r.rows[1] { row[1] } else { 0 }
func any(comptime R: type, r: Of(R)) -> u32 => r.rows.len

test "a table is a slice of its rows" {
  assert count(Rows(table, 0)) == 2
  assert count(Rows(rows: table, base: 0)) == 2
  assert count((table, 0)) == 2
  assert cell(Rows(table, 0)) == 400
  let o = Outer(Rows(table, 0), 1)
  assert o.inner.rows.len == 2
  let p: Outer = ((table, 0), 1)
  assert p.inner.rows.len == 2
  assert any(Of([2]u16)(table, 0)) == 2
  assert any(Of(i32)(four, 0)) == 4
}

test "pointers to arrays of different lengths in one literal" {
  let both = [three, four]
  assert both[0].len == 3
  assert both[1].len == 4
  let words = ["ab", "cde"]
  assert words[1].len == 3
  let some: []i32 = four
  let mixed = [some, three]
  assert mixed[1].len == 3
  let t = ([three, four], 9)
  assert t.0[1].len == 4
  let nested = [[three, four], [four, three]]
  assert nested[1][0].len == 4
  assert nested[1][1].len == 3
}

global names = ["ab", "cde"]
global pair = ([three, four], 9:u32)

test "in the branches of an if, in rows, and in a global" {
  let x = if three[0] == 1 { [three, four] } else { [four, three] }
  assert x[1].len == 4
  let w = if four[0] == 4 { ["ab", "cde"] } else { ["x", "yz"] }
  assert w[0].len == 2
  assert w[1].len == 3
  let m = if three[0] == 1 { [four, three] } else { [three, four] }
  assert m[0].len == 4
  let rows = [[three, three], [four, four]]
  assert rows[0][1].len == 3
  assert rows[1][0].len == 4
  let pairs = [(three, 1), (four, 2)]
  assert pairs[1].0.len == 4
  assert pairs[1].1 == 2
  assert names[1].len == 3
  assert pair.0[1].len == 4
  assert pair.1 == 9
}
```

<!-- spec:end -->

Rows of different lengths have no type together in registers: data lays them out as slices of their own lengths (`data rows: *[2][]i32 = [[1, 2], [3, 4, 5]]`).

```ents
data three: *[3]i32 = [1, 2, 3]
data four: *[4]i32 = [4, 5, 6, 7]

func f() -> u32 {
  let rows = [[three], [four, three]]
  let cells = [[1, 2], [3, 4, 5]]
  return rows[1][0].len
}
```

```errors
rows of different lengths: this one has 2 elements and the first 1; give the rows one length, or lay them out as slices with data
rows of different lengths: this one has 3 elements and the first 2; give the rows one length, or lay them out as slices, data rows: *[2][]i32 = ...
```

## A many-pointer as a pointer

A `[*]T` is a `*T`, the pointer to the element it points at, as writable as it was or less. `mut` never comes back by a conversion: a read-only many-pointer is no `*mut T`, which would be a write through read-only data (#878).

```ents
memory 1
data ro = [1:u8, 2]
func c(p: [*]u8) -> *mut u8 => p
func o(p: [*]u8) -> ?*mut u8 => p
test "a write through read-only data" {
  let w = c(ro)
  w.* = 9
  assert ro[0] == 9
}
```

```errors
cannot assign [*]u8 to *mut u8
cannot assign [*]u8 to ?*mut u8
```

<!-- spec:begin compile -->

```ents
memory 1
data cells = mut [1:u8, 2]
data ro = [3:u8, 4]
func first(p: [*]u8) -> *u8 => p
func cell(p: [*]mut u8) -> *mut u8 => p
func seen(p: [*]mut u8) -> *u8 => p
test "as writable as it was, or less" {
  let w = cell(cells)
  w.* = 9
  assert cells[0] == 9
  assert seen(cells).* == 9
  assert first(ro).* == 3
}
```

<!-- spec:end -->

## Bounds

An index into a `*[N]T` needs no check when its type proves it's below `N`. Ranges come from `for i in N`, from `&` and `%` with a constant, from `>>` on a fixed-width value, and from the width of `u8` and `u16`.

```ents
data buf = mut [0:u8; 16]
data grid = mut [0:u8; 256]

func f(x: u32, b: u8) {
  for i in 16 { buf[i] = 0 }
  buf[x & 15] = 1
  buf[x % 16] = 2
  buf[x >> 28] = 3
  grid[b] = 4
}
```

The constant has to have a value of its own. An `if` of constants is no constant, so it bounds nothing; a typed mask has all its high bits set, `~15:u32` is 4294967280, so it bounds the result to that.

```ents
data buf = mut [0:u8; 16]

func a(x: u32, wide: bool) { buf[x >> (if wide { 1 } else { 28 })] = 1 }
func b(x: u32) { buf[x & ~15:u32] = 2 }
```

```errors
writing to an element needs an index known to be in range
index type u32#4294967281 may exceed *mut [16]u8 bounds
```

A constant shift count, typed or not, must be nonnegative and below the width of the shifted value when there is one. The shifts `65535 >> 32` and `16 >> 32` on literal types are exactly zero. A count known only at run time uses the low bits, and bounds nothing.

```ents
data buf = mut [0:u8; 16]

func a(x: u32) { buf[x >> 60] = 1 }
func b(x: u32) { buf[x >> 32] = 2 }
func c(x: u32) { buf[x >> (16 + 16)] = 3 }
func d(x: u32) { buf[x & (65535 >> 32)] = 4 }
func e() { buf[16 >> 32] = 5 }
func f(b: u8) { buf[b >> 36] = 6 }
func g(x: u32, n: u32) { buf[x >> n] = 7 }
func h(x: u32) { buf[x >> 28] = 8 }
func i(x: u32) { buf[x >> (60:u32)] = 9 }
```

```errors
shift count 60 is not below the width of u32, 32 bits
shift count 32 is not below the width of u32, 32 bits
shift count 32 is not below the width of u32, 32 bits
shift count 36 is not below the width of u8, 8 bits
writing to an element needs an index known to be in range
shift count 60 is not below the width of u32, 32 bits
```

A literal index defaults to `i32`, which holds the intermediate -1 in `(0 - 1) / 268435455`. In a mask for a `u32`, that same -1 is out of range.

```ents
data buf = mut [0:u8; 16]

func a() { buf[(0 - 1) / 268435455] = 1 }
func b(x: u32) { buf[x & ((0 - 1) / 268435455)] = 2 }
func c() { buf[(1 - 2) % 20 + 1] = 3 }
func e() { buf[(0 - 1) % 16] = 5 }
```

```errors
cannot assign int(-1) to u32
index -1 out of bounds for *mut [16]u8
```

A comparison with a constant narrows the variable where it holds: inside the branch, in later branches of the same `if`, and after an exit that the comparison guards.

```ents
data buf = mut [0:u8; 12]

func f(x: u32) -> u8 {
  if x < 12 { buf[x] = 1 }
  return 0 when x >= 12
  return buf[x]
}

func g(x: u32) -> u8 {
  if x >= 12 { return 0 }
  return buf[x]
}
```

An assignment to a variable declared before a loop ends its initial narrowing at the start of the loop. A range written on the variable must hold on every pass.

```ents
func step(d: u32#6) -> u32#6 => (d + 1) % 6
func walk(start: u32#6) {
  let d = start
  let e: u32#6 = start
  loop {
    d = step(d)
    e = step(e)
    d = (d + 1) % 6
  }
}
```

```errors
argument 1: cannot assign u32 to u32#6: assigning 'd' ends its initial range: write let d: u32#6 = ... to keep it
```

A bound that's too loose, a variable assigned in the narrowed region, a signed index, or an `||` that doesn't guarantee the bound, all leave the index unproven.

```ents
data buf = mut [0:u8; 12]

func a(x: u32) { if x < 13 { buf[x] = 1 } }
func b(x: u32) {
  if x < 12 {
    x += 1
    buf[x] = 1
  }
}
func c(x: i32) { if x < 12 { buf[x] = 1 } }
func d(x: u32) { if x < 12 || x == 50 { buf[x] = 1 } }
```

```errors
index type u32#13 may exceed *mut [12]u8 bounds
writing to an element needs an index known to be in range
writing to an element needs an index known to be in range
writing to an element needs an index known to be in range
```

For an index that can't be proven, `&items[i]` is an optional pointer, so the check is written out.

```ents
data buf = mut [0:u8; 12]

func put(s: []mut u8, i: u32, v: u8) -> bool {
  if let p = &s[i] {
    p.* = v
    return true
  }
  return false
}

func put_buf(i: u32, v: u8) {
  if let p = &buf[i] { p.* = v }
}
```

## The length of a fixed array

The `.len` of a fixed array is a constant of its type, and no place: nothing stores it, so nothing is assigned to it (#865). That holds for an array held by value, a part of one, and one that lies in memory.

```ents
memory 1
type S = (a: [3]u8, n: u32)
func by_value(a: [3]u8) -> u32 {
  a.len = 7
  return a.len
}
func in_memory(p: *mut [3]u8) { p.len = 7 }
func a_field(s: S, p: *mut S) {
  s.a.len = 7
  p.a.len += 1
}
func an_address(p: *mut [3]u8, q: [*]mut u8) { p.ptr = q }
```

```errors
cannot assign to .len: the length of [3]u8 is a constant of its type
cannot assign to .len: the length of *mut [3]u8 is a constant of its type
cannot assign to .len: the length of [3]u8 is a constant of its type
cannot assign to .len: the length of [3]u8 is a constant of its type
cannot assign to .ptr: the address of *mut [3]u8 is where it lies, and is not stored
```

The two parts of a slice are places, and so is a field a struct calls `len`.

```ents
memory 1
type V = (ptr: [*]mut u8, len: u32)
func parts(s: []mut u8, q: [*]mut u8, v: V, p: *mut V) -> u32 {
  s.ptr = q
  s.len = 1
  v.len = 2
  p.len = 3
  return s.len + v.len
}
```

An index computed from the length is a constant index, for a variable and for a part of one that lies in its registers (#875).

<!-- spec:begin compile -->

```ents
type T = (a: [4]u8, n: u32)
type U = (t: T, rows: [2][3]u8)

export func f(a: [4]u8) -> u8 => a[a.len - 1]
export func g(t: T) -> u8 => t.a[t.a.len - 1]
func h(u: U) -> u8 => u.t.a[u.t.a.len - 1] + u.rows[u.rows.len - 1][u.rows[1].len - 1]
func k(t: (T, u8)) -> u8 => t.0.a[t.0.a.len - 1]
func grouped(t: T) -> u8 => t.a[((t).a).len - 1]

test "the last element of a field" {
  let t: T = (a: [5, 6, 7, 8], n: 0)
  assert f(t.a) == 8 && g(t) == 8 && grouped(t) == 8
  assert h((t: t, rows: [[1, 2, 3], [4, 5, 6]])) == 8 + 6
  assert k((t, 1)) == 8
}
```

```wat
(func $g (param $t_a_0 i32) (param $t_a_1 i32) (param $t_a_2 i32) (param $t_a_3 i32) (param $t_n i32) (result i32)
  (local.get $t_a_3)
)
```

<!-- spec:end -->

A place is not read for its length, as only its type is asked for. So the length is a constant index for more than a variable and its parts in registers (#884): for a field of what a local pointer points to, which lies there and is not loaded. A global's length is still none (the rest of #884).

<!-- spec:begin compile -->

```ents
memory 1
type T = (a: [4]u8, n: u32)
type U = (t: T, rows: [2][3]u8)

data t = (a: [9:u8, 8, 7, 6], n: 0:u32)
data u = (t: (a: [9:u8, 8, 7, 6], n: 0:u32), rows: [[1:u8, 2, 3], [4, 5, 6]])

func array(p: *[4]u8) -> u8 => p[p.len - 1]
func field(p: *T) -> u8 => p.a[p.a.len - 1]
func nested(p: *U) -> u8 => p.t.a[(p).t.a.len - 1]
func in_registers(v: [2][3]u8) -> u8 => v[1][v[0:u32].len - 1]
func a_local(p: *U) -> u8 {
  let q = &p.t
  return q.a[q.a.len - 1]
}

test "the last element, through a pointer" {
  assert array(&t.a) == 6 && field(t) == 6 && nested(u) == 6 && a_local(u) == 6
  assert in_registers([[1, 2, 3], [4, 5, 6]]) == 6
}
```

<!-- spec:end -->

Any other receiver is computed for what it does, and its length is no constant index. One that holds a call is computed for the call, once. A step through a pointer that lies in memory loads that pointer, which traps where it is not in memory, so the load stays, also where the length is an operand.

```ents
memory 1
type T = (a: [4]u8, n: u32)
type U = (q: *T)
export func loaded(p: *U) -> u32 => p.q.a.len + 1
export func fields(p: *T) -> u32 => p.a.len + 1
```

```wat
(func $loaded (param $p i32) (result i32)
  (i32.add (block (result i32) (i32.load (local.get $p))
  (drop) (i32.const 4)) (i32.const 1))
)
(func $fields (param $p i32) (result i32)
  (i32.add (i32.const 4) (i32.const 1))
)
```

<!-- spec:begin compile -->

```ents
memory 1
type T = (a: [4]u8, n: u32)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
global calls: u32 = 0
func pick() -> *T {
  calls += 1
  return &table[0]
}
func measured() -> u32 => pick().a.len

test "the call of a receiver runs once" {
  assert measured() == 4 && calls == 1
}
```

<!-- spec:end -->

```ents
memory 1
type T = (a: [4]u8, n: u32)
type U = (q: *T)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
func pick() -> *T => &table[0]
func last() -> u8 => pick().a[pick().a.len - 1]
func through(p: *U) -> u8 => p.q.a[p.q.a.len - 1]
func picked(i: u32#2) -> u8 => table[i].a[table[i].a.len - 1]
func sized(s: [][2]u8) -> u32 => sizeof([s[0].len]u8)
```

```errors
runtime index on *[4]u8 requires 'if let' or '??'
runtime index on *[4]u8 requires 'if let' or '??'
runtime index on *[4]u8 requires 'if let' or '??'
array length must be a compile-time constant
```

No constant of the module names a global, its length either.

```ents
memory 1
type T = (a: [4]u8, n: u32)
global x: [3]u8 = [1, 2, 3]
global n: u32 = x.len
def width = x.len
```

```errors
global initializer must be a compile-time constant
def value must be a compile-time constant
```

The receiver of `.len` runs, and what it computes counts toward the 50000 registers of its function. A fill of a constant number has nothing to run: it is not written, its length is one constant, and it counts for nothing (#869). Any other literal is computed, and counts as often as it is written out.

```ents
import "env" "next" func next() -> u8
export func constants() -> u32 => [0:u8; 100000].len
export func calls() -> u32 => [next(), 2].len
```

```wat
(func $constants (result i32)
  (i32.const 100000)
)
(func $calls (result i32)
  (block (result i32) (call $next)
  (drop) (i32.const 2))
)
```

```ents
import "env" "next" func next() -> u8
export func calls() -> u32 => [next(); 100000].len
```

```errors
function 'calls' needs more than 50000 registers
```

```ents
export func reads(x: u8) -> u32 => [x; 100000].len
```

```errors
function 'reads' needs more than 50000 registers
```

```ents
export func nested() -> u32 => [[0:u8, 1]; 100000].len
```

```errors
function 'nested' needs more than 50000 registers
```

## Nested arrays

An array of arrays is nested wherever it is (reference 2.5, Nesting): `*[N][M]T`, `[][M]T` and `[*][M]T` point at rows of M elements laid out one after another. `m[i]` is row `i`, a `[M]T` value, and `m[i][j]` reads one element of it in memory, through the row's address. Each index is checked on its own.

```ents
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
data board = mut [[0:i32; 3]; 2]

func sum(r: *[3]i32) -> i32 => r[0] + r[1] + r[2]

func cell(i: u32#2, j: u32#3) -> i32 => grid[i][j]

func put(i: u32#2, j: u32#3, v: i32) {
  board[i][j] = v
}

func rows(i: u32#2) -> i32 {
  let r = grid[i]                  // a [3]i32 value
  return r[0] + sum(&board[i])
}
```

A row index that isn't known to be in range is resolved where the row is taken: its address with `if let` or `??`, or the row value of a slice. `??` and `if let` resolve only the index they are given, so the row in `m[i][j] ?? 0` still has to be in range.

```ents
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
data rows: [][2]i32 = [[7, 1], [3, 4]]

func a(i: u32, j: u32#3) -> i32 => grid[i][j]
func b(i: u32, j: u32#2) -> i32 => rows[i][j] ?? 0
func c(i: u32#3, j: u32#3) -> i32 => grid[i][j]
```

```errors
runtime index on *[2][3]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on [][2]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#3 may exceed *[2][3]i32 bounds (max index 2 >= 2)
```

```ents
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
data rows: [][2]i32 = [[7, 1], [3, 4]]

func a(i: u32, j: u32#3) -> i32 => if let r = &grid[i] { r[j] } else { 0 }
func b(i: u32, j: u32#2) -> i32 => if let r = &rows[i] { r[j] } else { 0 }
```

A write needs a mutable pointer. `m[i] = r` copies a row value into row `i`.

```ents
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
data board = mut [[0:i32; 3]; 2]
data spare: *[3]i32 = [1, 2, 3]

func f() {
  grid[0][0] = 1
  board[1] = spare
}
```

```errors
cannot write through const pointer
cannot assign *[3]i32 to [3]i32
```

A row is zeroed, or copied, as the array it is, and a whole nested array is copied as its elements.

<!-- spec:begin compile -->

```ents
data board = mut [[1:i32, 2, 3], [4, 5, 6]]
data grid: *[2][3]i32 = [[7, 1, 2], [3, 4, 5]]
data after: *[2]i32 = [77, 88]
data cube = mut [[[1:i32, 2], [3, 4]], [[5, 6], [7, 8]]]

func clear() {
  for i in board.len { board[i][..] = 0 }
  for i in cube.len {
    for j in cube[i].len { cube[i][j][..] = 0 }
  }
}
func fill(i: u32#2) {
  board[i][..] = &grid[i]
}

test "rows are zeroed and copied one by one" {
  clear()
  assert board[1][2] == 0
  assert cube[1][1][1] == 0
  assert cube[0][1][0] == 0
  fill(1)
  assert board[1][0] == 3
  assert board[0][0] == 0
  assert after[0] == 77
  board[..] = grid[..]
  assert board[0][0] == 7 && board[1][2] == 5
  board[0] = [9, 9, 9]
  assert board[0][1] == 9 && board[1][0] == 3
}
```

<!-- spec:end -->

A name for the array is the array (reference 2.11): with `type Grid = [2][3]i32`, a `*Grid` is a `*[2][3]i32`, and a `*Row` is a `*[3]i32`. They compile to the module written without the names.

<!-- spec:begin compile -->

```ents
type Row = [3]i32
type Grid = [2]Row

data grid: *Grid = [[1, 2, 3], [4, 5, 6]]
data spare = mut [0:i32, 0, 0]

func at(g: *Grid, i: u32, j: u32) -> i32 => if let r = &g[i] { r[j] ?? -1 } else { -2 }
func total(g: *Grid) -> i32 {
  let n: i32 = 0
  for row in g {
    n += row[0] + row[1] + row[2]
  }
  return n
}
func second(g: *Grid) -> i32 => (&g[1]).*[0]
func last(r: *Row) -> i32 => r[r.len - 1]
func count(comptime T: type, s: []T) -> u32 => s.len
func copy(r: *Row) -> i32 {
  spare[..] = r
  return spare[2]
}

test "a pointer to a name for an array is a pointer to the array" {
  assert at(grid, 1, 2) == 6
  assert at(grid, 2, 0) == -2
  assert total(grid) == 21
  assert second(grid) == 4
  assert last(&grid[1]) == 6
  assert count(grid) == 2
  assert count(&grid[0]) == 3
  assert copy(&grid[1]) == 6
}
```

```ents same-wasm
data grid: *[2][3]i32 = [[1, 2, 3], [4, 5, 6]]
data spare = mut [0:i32, 0, 0]

func at(g: *[2][3]i32, i: u32, j: u32) -> i32 => if let r = &g[i] { r[j] ?? -1 } else { -2 }
func total(g: *[2][3]i32) -> i32 {
  let n: i32 = 0
  for row in g {
    n += row[0] + row[1] + row[2]
  }
  return n
}
func second(g: *[2][3]i32) -> i32 => (&g[1]).*[0]
func last(r: *[3]i32) -> i32 => r[r.len - 1]
func count(comptime T: type, s: []T) -> u32 => s.len
func copy(r: *[3]i32) -> i32 {
  spare[..] = r
  return spare[2]
}
```

<!-- spec:end -->

So it is at every depth, and through names of names: with `type Cube = [2][3][4]u8`, `c[1][2][3]` of a `*Cube` reads one byte, at `((1 × 3) + 2) × 4 + 3`, as in the `*[2][3][4]u8` it stands for. A slice or many-pointer of a name for rows, and a generic's array of a comptime length that one is given for, read the same way.

<!-- spec:begin compile -->

```ents
type Cube = [2][3][4]u8
type Box = Cube
type Plane = [3][4]u8
type Hyper = [2]Box

data cube: *Box = [[[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]], [[13, 14, 15, 16], [17, 18, 19, 20], [21, 22, 23, 24]]]
data planes: []Plane = [[[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]], [[13, 14, 15, 16], [17, 18, 19, 20], [21, 22, 23, 24]]]
data hyper: *Hyper = [[[[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]], [[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]]], [[[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]], [[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 9]]]]

func at(c: *Box) -> u8 => c[1][2][3]
func plane(s: []Plane, i: u32) -> u8 => if let p = s[i] { p[2][3] } else { 0 }
func many(m: [*]Plane) -> u8 => m[1][2][3]
func deep(h: *Hyper) -> u8 => h[1][1][2][3]
func whole(comptime n: u32, p: *[n][3][4]u8) -> u8 => p[1][2][3]
func viaWhole(c: *Box) -> u8 => whole(c)
func lens(c: *Cube) -> u32 => c.len * 100 + c[0].len * 10 + c[0][0].len

test "a name for an array of arrays is the nested array it stands for" {
  assert at(cube) == 24
  assert plane(planes, 1) == 24
  assert plane(planes, 2) == 0
  assert many(cube as [*]Plane) == 24
  assert deep(hyper) == 9
  assert viaWhole(cube) == 24
  assert lens(cube) == 234
  assert sizeof(Cube) == 24
}
```

```ents same-wasm
data cube: *[2][3][4]u8 = [[[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]], [[13, 14, 15, 16], [17, 18, 19, 20], [21, 22, 23, 24]]]
data planes: [][3][4]u8 = [[[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]], [[13, 14, 15, 16], [17, 18, 19, 20], [21, 22, 23, 24]]]
data hyper: *[2][2][3][4]u8 = [[[[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]], [[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]]], [[[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]], [[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 9]]]]

func at(c: *[2][3][4]u8) -> u8 => c[1][2][3]
func plane(s: [][3][4]u8, i: u32) -> u8 => if let p = s[i] { p[2][3] } else { 0 }
func many(m: [*][3][4]u8) -> u8 => m[1][2][3]
func deep(h: *[2][2][3][4]u8) -> u8 => h[1][1][2][3]
func whole(comptime n: u32, p: *[n][3][4]u8) -> u8 => p[1][2][3]
func viaWhole(c: *[2][3][4]u8) -> u8 => whole(c)
func lens(c: *[2][3][4]u8) -> u32 => c.len * 100 + c[0].len * 10 + c[0][0].len
```

<!-- spec:end -->

## Ranges

`items[a..b]` is a slice of the elements from `a` up to (not including) `b`. Either bound can be left out. On a `*[N]T`, constant bounds are checked at compile time, and so are ranged ones whose types prove the range fits.

```ents
data text = "hello, world"

func parts(i: u32#8) -> u32 {
  let hello = text[0..5]
  let world = text[7..]
  let all = text[..]
  let head = text[..i]
  return hello.len + world.len + all.len + head.len
}
```

```ents
data text = "hello, world"

func f() -> u32 {
  return text[5..20].len
}
```

```errors
range 5..20 is out of bounds for *[12]u8
```

A range that can't be proven is an optional slice: none unless the start is at most the end and the end at most the length. On a slice, the whole slice is known to fit, and a range whose bounds were compared with each other and with its length.

```ents
func rest(s: []u8, i: u32) -> []u8 {
  return s[i..] ?? ""
}
```

```ents
func rest(s: []u8, i: u32) -> []u8 {
  return s[i..]
}
```

```errors
cannot assign ?[]u8 to []u8
```

A bound is an integer as an index is: of at most 32 bits, signed or not. A negative one is out of range, as a negative index is: read as an unsigned number it is past any length. On a many-pointer nothing is checked, and a negative bound is before the element it points to, as a negative index is. A bit pattern is the `u32` it stands for, in an index as in a bound: `~4294967293` is 2.

<!-- spec:begin compile -->

```ents
data xs = [1:i32, 2, 3, 4]

func at(i: i32) -> i32 => xs[i] ?? -1
func part(a: i32, b: i32) -> u32 => if let s = xs[a..b] { s.len } else { 99 }
func rest(s: []i32, a: i8) -> u32 => if let r = s[a..] { r.len } else { 99 }
func before(a: i32, b: i32) -> i32 {
  let p = xs as [*]i32 + 2
  let s = p[a..b]
  return (s[0] ?? 0) * 100 + s.len as i32
}

test "a negative bound is out of range, as a negative index is" {
  assert at(-1) == -1
  assert part(1, 3) == 2
  assert part(-1, 2) == 99
  assert part(0, -1) == 99
  assert part(-1, -1) == 99
  assert rest(xs, 1) == 3
  assert rest(xs, -1) == 99
  assert before(-2, 0) == 102
}
```

<!-- spec:end -->

```ents
data xs = [1:i32, 2, 3, 4]

func a(i: u64) -> u32 => (xs[i..] ?? xs).len
func b() -> u32 => xs[-1..2].len
func c(f: f32) -> u32 => (xs[..f] ?? xs).len
```

```errors
a range bound must be an integer of at most 32 bits, not u64
range -1..2 is out of bounds for *[4]i32
a range bound must be an integer of at most 32 bits, not f32
```

A many-pointer has no length, so its ranges are unchecked and need an end.

```ents
func view(p: [*]u8, n: u32) -> []u8 {
  return p[0..n]
}

func tail(p: [*]u8) -> u32 {
  return p[1..].len
}
```

```errors
a range on a many-pointer needs an end
```

For the same reason it isn't a slice as it stands: only a pointer to a fixed-size array, which knows its length, becomes one by itself.

```ents
data text = "hello"

func length(s: []u8) -> u32 => s.len

func a() -> u32 => length(text)
func b(p: [*]u8, n: u32) -> u32 => length(p[0..n])
```

```ents
func length(s: []u8) -> u32 => s.len

func a(p: [*]u8) -> u32 => length(p)
func b(p: [*]u8) -> []u8 => p
```

```errors
argument 1: cannot assign [*]u8 to []u8
cannot assign [*]u8 to []u8
```

A slice or a pointer is a view of memory, so widening doesn't reach through it: a `u8` is a `u16`, but three bytes aren't three `u16`s. The elements have to be laid out the same; a narrower range or less mutability is fine.

```ents
func total(s: []u16) -> u32 => s.len
func bytes(s: []u8) -> u32 => s.len

func a(s: []mut u8) -> u32 => bytes(s)
func b(n: u8) -> u32 => total(&[n, 2, 3])
```

```ents
data raw = [1:u8, 2, 3]

func total(s: []u16) -> u32 => s.len

func a(s: []u8) -> u32 => total(s)
func b() -> u32 => total(raw)
```

```errors
argument 1: cannot assign []u8 to []u16
argument 1: cannot assign *[3]u8 to []u16
```

A string literal is bytes, so the same holds for one written where the slice is wanted: it is a slice of one-byte elements, and no other. Inside an array literal a string stands for its bytes or, where the elements are slices, for one of them.

```ents
data names: [][]u8 = ["ab", "c"]
data joined: []u8 = ["ab", "c"]

func bytes(s: []u8) -> u32 => s.len

func a() -> u32 => bytes("str")
func b() -> u32 {
  let signed: []i8 = "str"
  return signed.len
}
```

```ents
data words: []u32 = [1, "ab"]
data lists: [][]u16 = ["ab", [1, 2]]

func total(s: []u32) -> u32 => s.len

func a() -> u32 => total("str")
func b() -> []u16 => "abcd"
```

```errors
cannot use a string literal among u32 elements
cannot assign a string literal to []u16
argument 1: cannot assign a string literal to []u32 — a string is bytes ([]u8); write the u32 elements as an array literal ([1, 2, 3])
cannot assign a string literal to []u16
```

A literal in single quotes is one codepoint, not a string: `'a'` is the integer 97, exactly as if `97` were written there. A character is one codepoint, whatever its UTF-8 bytes: `'é'` is 233, which a `u8` holds. So with `c: u8` a codepoint compares, computes, assigns and passes as its number does. A string next to a pointer is the address of its bytes.

```ents
def newline = '\n'

func is_a(c: u8) -> bool => c == 'a'
func is_b(c: u8) -> bool => ('b') != c
func offset(c: u8) -> u8 => c - 'a'
func next() -> bool => 'a' + 1 == 98
func put() -> u8 {
  let c: u8 = 'a'
  return c
}
func take(c: u8) -> u8 => c
func give() -> u8 => take('a')
func vowel(c: u8) -> bool => c == 'a' || c == 'e' || c == 'i' || c == 'o' || c == 'u'
func is_e(c: u8) -> bool => c == 'é' || c == '\xE9'
func at_end(c: u8) -> bool => c == newline || c == '\''
func lower(c: u8) -> bool => c >= 'a' && c <= 'z'
func same(p: *[2]u8) -> bool => p == "ab"
```

A codepoint that does not fit is refused as its number is. A string is never a character, and a single-quoted literal is never a string, nor an address.

```ents
func latin() -> u8 {
  let c: u8 = 'ā'
  return c
}
func is_a(c: u8) -> bool => c == "a"
func before(c: u32) -> bool => c < "ab"
func put() { let c: u8 = "a" }
func greet(s: []u8) -> u32 => s.len
func hello() -> u32 => greet('h')
func same(p: *[1]u8) -> bool => p == 'a'
func first(p: *u8) -> u8 => p.*
func a() -> u8 => first('a')
```

```errors
cannot assign int(257) to u8
'==' cannot be applied to u8 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('a')
'<' cannot be applied to u32 and a string — a string is bytes in memory, not a character
cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('a')
argument 1: cannot assign 'h' to []u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
'==' cannot be applied to *[1]u8 and 'a' — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("a")
argument 1: cannot assign 'a' to *u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("a")
```

Nor is one a slice in data:

```ents
data greeting: []u8 = 'h'
```

```errors
cannot assign 'h' to []u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
```

Single quotes hold exactly one character or one escape. Several characters are an error, not a tuple of codepoints: write a string, or the codepoints one by one, `('o', 'k')`.

```ents
func f() -> u8 => ''
```

```errors
'' holds no character: write one between single quotes, or "" for an empty string
```

```ents
func f() -> u32 => 'ok'
```

```errors
'ok' holds 2 characters: a single-quoted literal is one codepoint; write a string in double quotes, or one codepoint each
```

Assigning to a range fills it (`buf[a..b] = 0`) or copies into it (`buf[a..b] = src`), as `memory.fill` and `memory.copy`. Its bounds can be known only at run time: a range that does not fit traps before anything is written, as does a copy whose lengths differ. Where both lengths are known, a difference is an error.

```ents
data buf = mut [0:u8; 16]
data src = [1:u8, 2, 3, 4]

func f(n: u32#17, i: u32, s: []u8) {
  buf[..] = 0
  buf[..n] = 1
  buf[i..] = 0
  buf[4..8] = src
  buf[0..2] = src[2..4]
  buf[0..4] = s
  buf[i..i + s.len] = s
}
```

```ents
data buf = mut [0:u8; 16]
data src = [1:u8, 2, 3, 4]

func b() { buf[0..8] = src }
func c() { buf[0..20] = 0 }
```

```errors
cannot copy 4 elements into a range of 8
range 0..20 is out of bounds for *mut [16]u8
```

A value that can be assigned to one element fills the range, whatever the element is: a struct, a slice, a string where the elements are slices, a wide integer, a row of an array of arrays. Anything else is copied in: an array literal is laid out as the range's elements are, and an array held in registers is stored element by element. A generic fills with a value of its type parameter for any type.

<!-- spec:begin compile -->

```ents
type Pt = (x: i32, y: i32)

data cells = mut [0:u8; 64]
data grid: *mut [3][2]i32 = mut [[1, 2], [3, 4], [5, 6]]
data spare: *mut [2]i32 = mut [9, 8]
data wide = mut [0:u128; 4]
data ints = mut [0:i32; 4]

func points(v: Pt) {
  let p = cells as [*]mut Pt
  p[0..3] = v
}
func lists(xs: []i32) {
  let p = cells as [*]mut []i32
  p[0..3] = xs
}
func names() {
  let p = cells as [*]mut []u8
  p[1..3] = "abc"
}
func rows() { grid[0..2] = spare.* }
func copied() { grid[1..3] = [[7, 7], [8, 8]] }
func big() { wide[1..3] = 5 }
func literal(x: i32) { ints[1..4] = [x, 7, 8] }
func held() {
  let a: [2]i32 = [5, 6]
  ints[0..2] = a
}
func table(comptime T: type, n: u32, v: T) -> [*]mut T {
  let p = cells as [*]mut T
  p[0..n] = v
  return p
}

test "a range is filled with a struct, a slice, a row, a wide integer" {
  points((x: 3, y: -4))
  assert (cells as [*]Pt)[2].y == -4
  assert (cells as [*]i32)[6] == 0
  lists(&[1, 2, 3, 4])
  assert (cells as [*][]i32)[2].len == 4
  assert ((cells as [*][]i32)[2].ptr)[3] == 4
  names()
  assert (cells as [*][]u8)[2].len == 3
  assert (cells as [*][]u8)[0].len == 4
  rows()
  grid[0][0] = 1
  assert grid[1][0] == 9               // each row a copy
  assert grid[2][0] == 5
  copied()
  assert grid[2][1] == 8 && grid[0][0] == 1
  big()
  assert wide[0] == 0
  assert wide[2] == 5
  assert wide[3] == 0
}

test "an array literal or an array in registers is copied in" {
  literal(9)
  held()
  assert ints[0] == 5
  assert ints[1] == 6
  assert ints[2] == 7
  assert ints[3] == 8
}

test "a generic fills with a value of its type parameter" {
  assert table(i32, 4, -2)[3] == -2
  assert table([]u8, 4, "xy")[3].len == 2
  assert table(Pt, 4, (x: 1, y: 2))[3].x == 1
}
```

<!-- spec:end -->

A fill value that is no element, or a copy whose elements are not the range's, is refused for what it is.

```ents
type Pt = (x: i32, y: i32)

data cells = mut [0:u8; 64]

func a() {
  let p = cells as [*]mut Pt
  p[0..3] = 0
}
func b(xs: []u8) {
  let p = cells as [*]mut []i32
  p[0..3] = xs
}
```

```errors
fill value: cannot assign int(0) to Pt: a fill takes a Pt, such as (0, 0)
cannot copy []u8 into a range of []i32
```

## Builtins

A literal must fit the concrete operand. With only literals, `abs`, `min` and `max` give literal types, and float builtins take `f64`.

```ents
func at_least_one(x: f64) -> f64 => max(1.0, x)
func at_most_one(x: f32) -> f32 => min(x, 1.0)
func not_negative(n: i64) -> i64 => max(0, n)
func sign_of(x: f32) -> f32 => copysign(1.0, x)
func constants() -> f64 => sqrt(2.0) + nearest(2.5) + min(3.0, 5.0) + copysign(5.0, -1.0)
func whole() -> i32 => abs(-5) + max(1, 2)
func small() -> i8 => abs(-2) + min(3, 7)
func wider(x: u8) -> u16 => max(300, x as u16)
func lower(y: u16) -> i32 => min(y as i32, -100)
```

```ents
func f(x: u8) -> u8 => max(300, x)
func g(x: i32) -> i32 => min(x, 1.5)
```

```errors
max: cannot assign int(300) to u8
float literal 1.5 meets i32: write x to f64
```

`abs`, `min` and `max` of constants alone are constants, as operators on constants are: a `def` takes one, and it fits a type by its value. Any other call is no constant.

```ents
def top = max(3, 7)
def low = abs(-2)

func sum() -> i8 => top + low + min(1, 2)

test "abs, min and max of constants are constants" {
  assert sum() == 10
}
```

```ents
func id(comptime T: type, x: T) -> T => x

func f() -> u8 => id(1)
```

```errors
cannot assign i32 to u8
```

One concrete type must accept all the operands.

```ents
func widest(a: i32, b: i64) -> i64 => max(a, b)
func least(a: u64, b: u8) -> u64 => min(a, b)
func with_sign(x: f32, y: f64) -> f64 => copysign(x, y)
```

```ents
func f(a: u64, b: i32) -> u64 => max(a, b)
func g(a: f32, b: i64) -> f32 => min(a, b)
```

```errors
max: mismatched operands: i32 and u64
an integer never becomes a float implicitly: write b to f32
```

`sqrt`, `ceil`, `floor`, `trunc`, `nearest` and `copysign` take floats; `min`, `max` and `abs` take any numeric type.

```ents
func f(n: i64) -> f64 => sqrt(n)
func g(b: bool) -> bool => max(b, b)
```

```errors
sqrt requires a float type, got i64
max requires a numeric type, got bool
```

`clz`, `ctz` and `popcnt` take an integer of up to 64 bits, signed or not, and return a `u8`, which widens to any integer type. A `u8`, `u16`, `i8` or `i16` is counted in 32 bits, extended as arithmetic extends it.

```ents
func leading(x: u32) -> u8 => clz(x)
func ones(x: u64) -> u32 => popcnt(x)
func strip(x: u64) -> u64 => x >> ctz(x)
func byte(x: u8) -> u8 => clz(x) - 24
func signed(x: i16) -> u8 => popcnt(x)
```

```ents
func g(x: u128) -> u8 => popcnt(x)
func h(x: f64) -> u8 => ctz(x)
```

```errors
popcnt requires an integer of at most 64 bits, got u128
ctz requires an integer type, got f64
```

A count of a 64-bit value that goes to 64 bits stays in its register, also through `abs`, which leaves an unsigned number as it is.

```ents
export func leading(x: u64) -> u64 => abs(clz(x))
export func shifted(x: u64) -> u64 => x << abs(ctz(x))
```

```ents same-wasm
export func leading(x: u64) -> u64 => clz(x)
export func shifted(x: u64) -> u64 => x << ctz(x)
```

`min` and `max` return one of their operands, so the result is in a range when every operand is, a constant's being its value plus one.

```ents
data table = [10:u8, 20, 30, 40]

func clamped(i: u32#4) -> u8 => table[min(i, 2)]
func either(i: u32#4, j: u32#2) -> u8 => table[max(i, j)]
```

```ents
data table = [10:u8, 20, 30, 40]

func f(i: u32#4) -> u8 => table[max(i, 9)]
```

```errors
index type u32#10 may exceed *[4]u8 bounds (max index 9 >= 4)
```

A literal type's range is that of its largest value, of each possible result of an `if`.

```ents
data table = [10:u8, 20, 30, 40]
def last = 3

func capped(i: u32#4) -> u8 => table[min(i, last)]
```

```ents
data table = [10:u8, 20, 30, 40]

func f(i: u32#4, far: bool) -> u8 => table[max(i, if far { 100 } else { 1 })]
func g(i: u32#4, far: bool) -> u8 => table[max(if far { 1 } else { 100 }, i)]
func h(i: u32#4, j: u32#4, far: bool) -> u8 => table[max(i, if far { j } else { 9 })]
```

```errors
index type u32#101 may exceed *[4]u8 bounds (max index 100 >= 4)
index type u32#101 may exceed *[4]u8 bounds (max index 100 >= 4)
index type u32#10 may exceed *[4]u8 bounds (max index 9 >= 4)
```

An `if` operand meets the other operand as a whole.

```ents
func mirror(x: i64, flip: bool) -> i64 => max(x, if flip { 0 - x } else { x })
func stepped(x: i64, k: i32) -> i64 => max(x, if k == 0 { x + 1 } else { 5 })
func widened(x: i64, a: i32, small: bool) -> i64 => max(x, if small { a } else { 5 })
```

A branch can have statements before its value, and a `let` among them is declared once.

```ents
func floored(x: i64, strict: bool) -> i64 => max(x, if strict {
  let margin = 3
  5
} else { 2 })
```

```ents
func f(x: f32, c: bool) -> f32 => max(x, if c { x } else { 1.5:f64 })
```

```errors
cannot assign f64 to f32
```

`mul_hi` multiplies two `u64`s: a narrower unsigned operand widens, a signed one doesn't.

```ents
func high(a: u32, b: u64) -> u64 => mul_hi(a, b)
func scaled(a: u64) -> u64 => mul_hi(a, 0x8000000000000000)
```

```ents
func f(a: i64, b: u64) -> u64 => mul_hi(a, b)
func g(a: u64) -> u64 => mul_hi(a, -1)
```

```errors
mul_hi: cannot assign i64 to u64
mul_hi: cannot assign int(-1) to u64
```

A function the program declares takes the builtin's name. A variable in scope hides that function, and the name is the builtin's again.

```ents
func max(a: i32, b: i32, c: i32) -> i32 => a + b + c

func all() -> i32 => max(1, 2, 3)
func either(max: i32, other: i32) -> i32 => max(max, other)
```

```ents
func max(a: i32, b: i32, c: i32) -> i32 => a + b + c

func f() -> i32 => max(1, 2)
```

```errors
'max' expected 3 arguments, got 2
```

## One function per name

A name at the top of a module is one thing: two functions with one name are an error, whatever their parameters, and so are an import and a function. Functions for different types take names of their own.

```ents
func hash(k: u32) -> u32 => k
func hash(k: u64) -> u32 => 1
import "env" "log" func log(x: u32)
func log(s: []u8) { }
func use() -> bool => hash(1)
```

```errors
'hash' is already declared (first declared at 1:6)
'log' is already declared (first declared at 3:25)
cannot assign u32 to bool
```

```ents
func hash_u32(k: u32) -> u32 => k
func hash_u64(k: u64) -> u32 => 1

func f(a: u32, b: u64) -> u32 => hash_u32(a) + b.hash_u64()
```

The same host function imported twice under one name is one function; two imports of one name are two.

```ents
import "env" (
  "a" func log(x: u32)
  "b" func log(y: u32)
)
```

```errors
'log' is already declared
```

Only a function does: a global or data with the name of a builtin is read by it, and the name that is called is still the builtin.

```ents
global min = 7:u32
data abs = [3:u32, 4]
func least(x: u32) -> u32 => min(x, min)
func size(x: i32) -> u32 => (abs(x) as u32) + abs[1]
global few = min(4:u32, 5)
test "both are there" { assert least(9) == 7 && least(2) == 2 && size(-2) == 6 && few == 4 }
```

A function the program declares with the name of a builtin takes the builtin's place.

```ents
type Pt = (q: i32, r: i32)

func max(a: Pt, b: Pt) -> Pt => if a.q > b.q { a } else { b }

func f(p: Pt) -> i32 => max(p, p).q
func g(a: i64) -> i64 => max(a, a)
```

```errors
argument 1: cannot assign i64 to Pt
argument 2: cannot assign i64 to Pt
cannot assign Pt to i64
```

Each export needs a name of its own, whatever is exported.

```ents
export func hash(k: u32) -> u32 => k
export "hash_bytes" func hash_bytes(k: []u8) -> u32 => k.len
```

```ents
export func hash(k: u32) -> u32 => k
export "hash" global seed: u32 = 1
```

```errors
export name 'hash' is used twice: give one an explicit name, as in export "hash_2" global seed
```

A function declared in a `test` block does not take a name of the module: it is a nested function of the test (12.4).

```ents
func hash(k: u32) -> u32 => k

test "its own hash" {
  func hash(k: f64) -> u32 => 2
  assert hash(1.5) == 2
}
```

```errors
'hash' is already declared: a function declared in a test cannot reuse the name of a function of the module (first declared at 1:6)
```

## Calling a function value

A function is called by its name. One held in a parameter, a local, a global or a field has no run-time form yet, and calling it is one error.

```ents
type Handler = (run: (u32) -> u32, arg: u32)

func apply(f: (u32) -> u32, x: u32) -> u32 => f(x)
func stored(f: (u32) -> u32, x: u32) -> u32 {
  let g = f
  return g(x)
}
func field(h: Handler) -> u32 => h.run(h.arg)
func pointed(h: *Handler) -> u32 => h.run(1)
```

```errors
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called
```

Its arguments are still checked.

```ents
func apply(f: (u32) -> u32, x: f64) -> u32 => f(x)
```

```errors
calling a function value is not supported yet
argument 1: cannot assign f64 to u32
```

It is the same whatever names the type. The released compiler says of a type with a name that it is no function type (#948).

```ents known-bug=#948
type F = (u32) -> u32
type Handler = (run: F, n: u32)
func named(f: F, x: u32) -> u32 => f(x)
func grouped(f: F, x: u32) -> u32 => (f)(x)
func field(h: Handler, x: u32) -> u32 => h.run(x)
```

```errors
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called
calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called
```

No memory holds a function either, and so none holds a struct with one in it: what would lie there has no size, as `sizeof` says. Whatever reads it, writes it, picks an element of it or takes its address is refused, and so is a literal of it that is laid out. The address itself is a value as any other, and a struct with a function in it that is held in registers stays one. The released compiler reads `t.a` with no load at all, as the address (#1005).

```ents known-bug=#1005
type Two = (a: u8, f: (u8) -> u8)
func read(t: *Two) -> u8 => t.a
func write(t: *mut Two) { t.a = 1 }
func part(t: *Two) -> *u8 => &t.a
func whole(t: *Two) -> Two => t.*
func element(t: *[3]Two, n: u32) -> u8 { if let x = t[n] { return x.a }  return 0 }
func range(t: []Two) -> ?[]Two => t[1..2]
func each(t: []Two) -> u32 { let n: u32 = 0  for x in t { n += 1 }  return n }
func moved(t: [*]Two) -> [*]Two => t + 1
func literal(x: Two) { let p = &(1, x) }
func element_called(fs: *[2](u32) -> u32, x: u32) -> u32 => (fs[0])(x)
```

```errors
Two has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
Two has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
Two has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
Two has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
Two has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
Two has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
Two has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
'+' cannot be applied to [*]Two and int(1): a many-pointer to Two, which has no size, can't be moved
(i32, Two) has no place in memory: it holds a func(u8) -> u8, and a function has no run-time value yet
func(u32) -> u32 has no place in memory: a function has no run-time value yet
```

```ents
type Two = (a: u8, f: (u8) -> u8)
func same(t: *Two) -> *Two => t
func many(t: []Two) -> u32 => t.len
func held(x: Two) -> u8 => x.a
func row(x: Two) -> [1]Two => [x]
```

An address of one that the host gives is checked to be one, and no more. Of a slice that is that one of some elements is not at address 0, as of any slice (7.2), which needs no size. The released compiler checks the address of a slice of them not at all.

```ents
type Two = (a: u8, f: (u8) -> u8)
export memory
export func one(t: *Two) -> bool => t as u32 > 8
export func maybe(t: ?*Two) -> bool => t == none
export func few(t: ?[]Two) -> bool => t == none
```

```ents known-bug=#1005
type Two = (a: u8, f: (u8) -> u8)
export memory 1
export func some(t: []Two) -> u32 => t.len
```

```wat same-wasm
(module
  (memory 1)
  (func $some (param i32 i32) (result i32) (local.get 1))
  (func $some%entry (param i32 i32) (result i32)
    (if (i32.and (i32.eqz (local.get 0)) (i32.ne (local.get 1) (i32.const 0))) (then (unreachable)))
    (call $some (local.get 0) (local.get 1)))
  (export "memory" (memory 0))
  (export "some" (func $some%entry)))
```

No operator takes a value of a function type: it is no number, and nothing compares two of them. The released compiler takes them as numbers (#948). A cast says what number one is.

```ents known-bug=#948
type F = (u32) -> u32
func same(f: F, g: F) -> bool => f == g
func before(f: F, g: F) -> bool => f < g
func nothing(f: F) -> bool => f == 0
func next(f: F) -> u32 => f + 1
```

```errors
'==' cannot be applied to F and F
'<' cannot be applied to F and F
'==' cannot be applied to F and int(0)
'+' cannot be applied to F and int(1)
```

## Types in parentheses

One type without a name in parentheses is that type, wherever it is written: there is no tuple of one element.

```ents
type W = (u32)
type Q = (x: i32, y: i32)

func id(comptime T: type, a: T) -> T => a
func twice(a: (u32)) -> ((u32)) => a * 2
func f(a: W, b: u32) -> u32 {
  let c: (u32) = twice(a) + id((u32), b)
  return c as (u32)
}
func g(a: i32, b: i32) -> i32 => (Q)(a, b).y
```

A name makes a struct of one field, which is not the type of its field.

```ents
func h(a: f64) -> f64 {
  let s: (v: f64) = a
  return s
}
```

```errors
cannot assign f64 to (v: f64)
cannot assign (v: f64) to f64
```

## Struct types by their names

A field name is written once in a struct type, as in a literal: nothing would name the second field (#866).

```ents
type P = (x: i32, x: i64)
export func f(p: P) -> i64 => p.x
```

```errors
field 'x' is declared twice
```

```ents
func f(p: *(x: i32, y: i32, x: i32)) -> i32 => p.y
func g() -> i32 => (x: 1, x: 2).x
```

```errors
field 'x' is declared twice
field 'x' is given twice
```

Two struct types are one type when they have the same field names and types in the same order, and a value of one is never taken for another. Names drop only toward the unnamed tuple. One result that is a struct is held to that, as a variable or a parameter of the type is (#871); several results are filled by position, whatever the value's fields are called.

```ents
type A = (x: u8, y: u8)

func take(b: (p: u8, q: u8)) -> u8 => b.p
func a(v: (x: u8, y: u8)) -> ((p: u8, q: u8)) => v
func b(v: A) -> ((p: u8, q: u8)) { return v }
func c(v: A) -> u8 {
  let w: (p: u8, q: u8) = v
  return take(v)
}
```

```errors
cannot assign (x: u8, y: u8) to (p: u8, q: u8)
cannot assign A to (p: u8, q: u8)
cannot assign A to (p: u8, q: u8)
argument 1: cannot assign A to (p: u8, q: u8)
```

<!-- spec:begin compile -->

```ents
type A = (x: u8, y: u8)

func results(v: A) -> (p: u8, q: u8) => v           // several results, by position
func literal() -> ((p: u8, q: u8)) => (1, 2)        // a literal, by position
func named() -> ((p: u8, q: u8)) => (q: 2, p: 1)    // a literal, by name
func same(v: (p: u8, q: u8)) -> ((p: u8, q: u8)) => v
func unnamed(v: A) -> ((u8, u8)) => v               // names drop

test "one struct result and several results" {
  let v: A = (x: 1, y: 2)
  assert results(v).q == 2
  assert literal().p == 1 && named().q == 2
  assert same((p: 3, q: 4)).q == 4
  assert unnamed(v).1 == 2
}
```

<!-- spec:end -->

## Casts of values held by value

A struct, a tuple and a fixed array held by value are cast only to a type they convert to implicitly and are held the same way as. Their parts stay as they are, as where the value is assigned: a part is not widened by `as` (#868).

```ents
memory 1
func a(p: (u8, u8)) -> u16 => (p as (u16, u16)).0
func b(v: [2]u8) -> u16 => (v as [2]u16)[0]
func c(p: ([2]u8, u8)) -> u16 => (p as ([2]u16, u8)).0[0]
func d(p: (x: i8, y: i8)) -> i32 => (p as (i32, i32)).0
func e(p: (*mut u8, u32)) -> u32 => (p as (*u8, u32)).1
```

```errors
cannot cast (u8, u8) to (u16, u16)
cannot cast [2]u8 to [2]u16
cannot cast ([2]u8, u8) to ([2]u16, u8)
cannot cast (x: i8, y: i8) to (i32, i32)
cannot cast (*mut u8, u32) to (*u8, u32)
```

Names drop, in the elements of an array too, a range is nothing in a register, and a struct is a struct of the same fields under another name.

<!-- spec:begin compile -->

```ents
type P = (x: i32, y: i32)
type Q = (x: i32, y: i32)

func names(p: (dx: i32, dy: i32)) -> i32 => (p as (i32, i32)).0
func same(p: P) -> i32 => (p as Q).y
func ranged(p: (u32#4, u8)) -> u32 => (p as (u32, u8)).0
func elements(v: [2]u8#4) -> u8 => (v as [2]u8)[1]
func points(v: [2]P) -> i32 => (v as [2](i32, i32))[1].0
func assigned(v: [2][2]P) -> i32 {
  let w: [2][2](i32, i32) = v
  return w[1][0].1
}

test "casts that keep every part" {
  assert names((dx: 3, dy: 4)) == 3
  assert same((x: 1, y: 2)) == 2
  assert ranged((3, 9)) == 3
  assert elements([1, 2]) == 2
  assert points([(1, 2), (3, 4)]) == 3
  assert assigned([[(1, 2), (3, 4)], [(5, 6), (7, 8)]]) == 6
}
```

<!-- spec:end -->

## A literal after & is a write

A literal after `&` that has a computed part is stored into its one cell each time it runs. That is a write to memory, and a fact about what lies in memory ends at it, for all of the literal: no part of it reads through a fact made before it (#900, #903). Here the second turn of the loop would read past `buf`: `q` is then the literal's cell, and the literal stores 2003 into it after the assert.

```ents
export memory
data buf = mut [0:u8; 12]

func c(x: u32) -> u8 {
  let q: *[2]u32 = &[0:u32, 3]
  let total: u8 = 0
  for i in 2 {
    assert q[0] < 12
    let p: *[2]u32 = &[x, 3]
    total += buf[q[0]]
    q = p
    x += 2000
  }
  return total
}
func tuple(x: u32) -> u8 {
  let q = &(0:u32, 3:u32)
  assert q.0 < 12
  let p = &(x, 3:u32)
  return buf[q.0]
}
func inside(q: *[2]u32, x: u32) -> u8 {
  assert q[0] < 12
  let p: *[2]u32 = &[x, buf[q[0]] as u32]   // x is stored before the second part is read
  return 0
}
func repeated(q: *[2]u32, x: u32) -> u32 {
  assert q[0] < 12
  let p = &[buf[q[0]] as u32 + x; 2]
  return p[0]
}
func cancelled(q: *[2]u32, x: u32) -> u32 => buf[q[0] + (&[x, 3])[0..1].len - q[0]] as u32
func condition(q: *[2]u32, x: u32) -> u8 {
  assert q[0] < 12
  if (&[x, 3])[0] > 0 { return buf[q[0]] }
  return 0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??'
runtime index on *mut [12]u8 requires 'if let' or '??'
runtime index on *mut [12]u8 requires 'if let' or '??'
runtime index on *mut [12]u8 requires 'if let' or '??'
runtime index on *mut [12]u8 requires 'if let' or '??'
runtime index on *mut [12]u8 requires 'if let' or '??'
```

A literal of numbers written out is laid out when the program is compiled, and writes nothing when it runs.

<!-- spec:begin compile -->

```ents
export memory
data buf = mut [5:u8; 12]
def three = 3
func kept() -> u8 {
  let q: *[2]u32 = &[0:u32, 3]
  assert q[0] < 12
  let p: *[2]u32 = &[1:u32, three]
  let s = &(2:u32, -3:i32)
  return buf[q[0]] + (p[0] + s.0) as u8
}

test "a literal of constants ends no fact" {
  assert kept() == 8
}
```

<!-- spec:end -->

## A receiver with no type of its own

A method call's receiver is the first argument of the call it stands for, and is refused as that argument is (#899).

```ents
func twice(n: u32) -> u32 => n * 2
export func h() -> u32 => none.twice()
export func k() -> u32 => twice(none)
```

```errors
argument 1: cannot assign none to u32: only an optional (?*T, ?[]T) has a none
argument 1: cannot assign none to u32: only an optional (?*T, ?[]T) has a none
```

## Brands: min and max, and literals inside literals

`min` and `max` compare, so they take two values of one brand of a number, or one and an untyped constant, and give the brand (#897).

<!-- spec:begin compile -->

```ents
type RopeId = brand u32
type Small = brand u8#8
type Level = brand i16
type Wide = brand u64
type Temp = brand f32

func a(r: RopeId, s: RopeId) -> RopeId => max(r, s)
func b(r: Small, s: Small) -> Small => min(r, s)
func c(r: Level) -> Level => max(r, -3)
func d(r: Wide, s: Wide) -> Wide => r.min(s)
func e(r: Temp, s: Temp) -> Temp => max(r, s)

test "min and max of brands" {
  assert a(3 as RopeId, 9 as RopeId) == 9
  assert b(3 as Small, 5 as Small) == 3
  assert c(-7 as Level) == -3 && c(4 as Level) == 4
  assert d((5000000000:u64) as Wide, 7 as Wide) == 7
  assert e((1.5:f32) as Temp, (-2.0:f32) as Temp) == 1.5
}
```

<!-- spec:end -->

```ents
memory 1
type Flag = brand bool
type Pair = brand (a: u32, b: u32)
type Ptr = brand *u8
enum E { A, B }
type Kind = brand E
type RopeId = brand u32
type Other = brand u32
func a(r: Flag, s: Flag) -> Flag => max(r, s)
func b(r: Pair, s: Pair) -> Pair => max(r, s)
func c(r: Ptr, s: Ptr) -> Ptr => min(r, s)
func d(r: Kind, s: Kind) -> Kind => min(r, s)
func e(r: RopeId, s: Other) -> RopeId => min(r, s)
func f(r: RopeId, s: u32) -> RopeId => min(r, s)
```

```errors
max cannot be applied to Flag: it is a brand of bool, which is no number
max cannot be applied to Pair: it is a brand of (a: u32, b: u32), which is no number
min cannot be applied to Ptr: it is a brand of *u8, which is no number
min cannot be applied to Kind: it is a brand of E, which is no number
min cannot be applied to RopeId and Other: a brand compares with its own brand or a constant
min cannot be applied to RopeId and u32: a brand compares with its own brand or a constant
```

A literal meets a brand inside a larger literal as it does alone (#898): `true` and `false` are values of a brand of `bool`, and a tuple or an array written out is a value of a brand only where each part is an untyped constant.

<!-- spec:begin compile -->

```ents
type Flag = brand bool
type Id = brand u32
type Pair = brand (a: u32, b: u32)
type Holds = (p: Pair, n: u32)
type Row = (on: Flag, id: Id)

func f() -> u32 {
  let q: (Flag, u32) = (true, 1)
  let r: Row = (on: false, id: 7)
  let v: [2]Flag = [true, false]
  let h: Holds = ((1, 2), 3)
  let t: [2]Row = [(true, 1), (on: false, id: 2)]
  return (if q.0 == true { 1 } else { 0 }) + (if r.on == false { 10 } else { 0 }) + (if v[1] == false { 100 } else { 0 }) + (h.p as (a: u32, b: u32)).b * 1000 + (if t[0].on == true { 10000 } else { 0 })
}

test "brands in larger literals" {
  assert f() == 12111
}
```

<!-- spec:end -->

```ents
type Pair = brand (a: u32, b: u32)
type Holds = (p: Pair, n: u32)
func f(a: u32) -> u32 {
  let j: Holds = ((a, 2), 3)
  return j.n
}
func g(a: u32) -> u32 {
  let k: [1]Pair = [(a, 2)]
  return 1
}
```

```errors
cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair
cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair
```

## An if let chain is on a variable

A chain of `if let`s that names every variant is on one variable. A unit variant's name is a value written out, so a chain on it is an `if` with no `else`, which has no value (#894).

```ents
enum One { Only }
export func g() -> u32 => if let Only = Only { 1 }

enum Two { A, B }
export func h() -> u32 => if let A = A { 1 } elif let B = A { 2 }
```

```errors
cannot assign () to u32
cannot assign () to u32
```

<!-- spec:begin compile -->

```ents
enum Two { A, B }
global g: Two = A
func of(t: Two) -> u32 => if let A = t { 1 } elif let B = t { 2 }
func of_global() -> u32 => if let A = g { 1 } elif let B = g { 2 }

test "a chain on a variable names every variant" {
  assert of(B) == 2 && of_global() == 1
}
```

<!-- spec:end -->

## No more wasm than the value needs

A memory is exported under the empty name as under any other (#892).

```ents
export "" memory 1
export func f() {}
```

```wat
(memory (export "") 1)
```

A constant shift count of 64 bits is one constant of the operand's width (#893). A bool is 0 or 1, so it is that number in an `i8` as it stands, and a constant bool converted to a float is a constant (#896).

```ents
export func rotated(a: u32) -> u32 => a >>> 7:u64
export func shifted(a: u32) -> u32 => a << 3:u64
export func b8(b: bool) -> i8 => b to i8
export func b16(b: bool) -> i16 => b to i16
export func yes() -> f64 => true to f64
export func no() -> f32 => false to f32
```

```wat
(func $rotated (param $a i32) (result i32)
  (i32.rotr (local.get $a) (i32.const 7))
)
(func $shifted (param $a i32) (result i32)
  (i32.shl (local.get $a) (i32.const 3))
)
(func $b8 (param $b i32) (result i32)
  (local.get $b)
)
(func $b16 (param $b i32) (result i32)
  (local.get $b)
)
(func $yes (result f64)
  (f64.const 1)
)
(func $no (result f32)
  (f32.const 0)
)
```

## One error per mistake

An expression that is refused takes a type that fits wherever it is used, so what it is used for says nothing more: a member or a tuple index the value has not, a call of what is no function, a builtin given the wrong operands, and a name nothing declares.

```ents
type Count = u32
func a(t: (u32, u8)) -> u32 => t.2
func b(p: *u64) -> u32 => p.len
func c(x: u64) -> Count => Count(x)
func d(x: u32) -> u32 => abs(x, x)
func e() -> i32 => memory_size()
func f() -> u32 => nope(1)
func g(p: ?*u8) -> u64 => if let q = p { 1 } else { r.* }
```

```errors
invalid tuple index
no field 'len' on type *u64
Count is u32, which has no constructor: to convert a number write x to Count
abs expects 1 argument, got 2
unknown identifier 'memory_size'
unknown identifier 'nope'
unknown identifier 'r'
```

An index or a range bound that is no integer is not also called unproven, and a range of what has none is not also no optional for `??`.

```ents
type P = (a: u32, b: u32)
data xs = [1:u32, 2]
data w = mut [0:u32; 2]
data word: *[!]u8 = "hey"
func a(p: P) -> u32 => xs[p]
func b() -> u32 => xs[true]
func c(v: [2]u32) -> u32 => v[true]
func d() { w[true] = 1 }
func e() -> u32 => (word[1..] ?? []).len
func f() -> u32 => xs[true..].len
```

```errors
an index must be an integer of at most 32 bits, not P
an index must be an integer of at most 32 bits, not bool
an index must be an integer of at most 32 bits, not bool
an index must be an integer of at most 32 bits, not bool
cannot take a range of *[!]u8: make it a slice with cstr(word)
a range bound must be an integer of at most 32 bits, not bool
```

A pattern that does not fit its value declares its names all the same, so their uses say nothing more; an assignment through a pattern whose value is refused, or that names no variable, checks no field against the variables.

```ents
type Point = (x: f64, y: f64)
func a(s: []u8) -> u32 {
  let (p, n) = s
  return n
}
func b(p: Point) -> f64 {
  let (z:) = p
  return z
}
func c() -> u32 {
  let (x, y, z, w) = (1:u32, 2:u32)
  return z + w
}
func d() {
  let i: u32 = 0
  let j: u32 = 0
  let k: u32 = 0
  let r: f32 = 0.0
  (i, j, k) = (1, 2)
  (sum, r) = (1, 2.0)
}
```

```errors
cannot destructure non-tuple type: []u8
field 'z' not found in Point
tuple has 2 fields, but pattern has 4
tuple has 2 fields, but pattern has 3
cannot assign to 'sum': not defined
```

Branches that disagree refuse the whole `if`: its uses, and the literals in it, say nothing more.

```ents
func a(a: bool, b: bool, xs: []i32) -> u32 {
  let v = if a { xs } else { if b { [1] } else { [] } }
  return v.len
}
func b(a: bool, b: bool, xs: []i32) -> u32 {
  let v = if a { xs } else { if b { [1, 2] } else { [3, 4] } }
  return v.len
}
```

```errors
branches have different types: [0]int(), [1]int(1) and []i32: give the value its type
branches have different types: [2]int(1|2), [2]int(3|4) and []i32: give the value its type
```

A tuple with a primitive type's name among its parts is refused with it: `(x:i64)` was likely meant as the annotation `x:i64`, and what the tuple is given to says nothing more.

```ents
func h(x: i32) -> i64 {
  let y = (x:i64)
  return y
}
func k() -> i64 {
  let z = (u8, 1)
  return z
}
```

```errors
'i64' is a type
'u8' is a type
```

A generic type given the wrong number of arguments has that one error: which parameter each was meant for is not known.

```ents
func Stack(comptime n: u32, comptime T: type) -> type => (len: u32, items: [n]T)
func Ring(comptime T: type, comptime n: u32) -> type => (len: u32, items: [n]T)
func e(s: *Stack(u32)) -> u32 => 0
func f(s: *Ring(4)) -> u32 => 0
```

```errors
Stack expects 2 arguments, got 1
Ring expects 2 arguments, got 1
```

A `data` whose value is no literal is declared all the same, so its uses are checked against what it is.

```ents
type Point = (x: i32, y: i32)
func origin() -> Point => (0, 0)
data a = origin()
data b: *Point = origin()
func ax() -> i32 => a.x + b.x
```

```errors
data value must be a literal
data 'b' is laid out at compile time: its values must be constants
```

A length read at run time is that one error: the index in it is not also told it needs an `if let`.

```ents
func f(xs: []u8, i: u32) { let a: [xs[i]]u8 = [0; 4] }
```

```errors
array length must be a compile-time constant
```

The length of an array literal is a constant only where nothing in it calls a function: a call is never skipped, and a constructor is no call.

```ents
type P = (a: u32, b: u32)
func one() -> u32 => 1
func a() -> u32 => [one(), 2].len
func b() -> u32 => [one(); 3].len
def c = [one()].len
func e() -> u32 => [P(1, 2), P(3, 4)].len
func f(x: u32) -> u32 => [x, x + 1].len
```

```errors
def value must be a compile-time constant
```

A comptime value argument or a length that names nothing, or that calls a builtin wrongly, gets the error it would get in any code.

```ents
func idf(comptime n: u32) -> u32 => n
func Buf(comptime n: u32) -> type => (items: [n]u8)
func f1() -> u32 => idf(Nope)
func f2() -> u32 => idf(min(true, 1))
func f3(b: Buf(Nope)) -> u32 => 0
global g: [min(true, 1)]u8 = [0]
```

```errors
unknown identifier 'Nope'
min requires a numeric type, got bool
unknown identifier 'Nope'
min requires a numeric type, got bool
```

A type that holds a part that did not resolve is shown as it is written, and a pointer's `mut` is part of it.

```ents
func f(p: *[4]Nope, q: []Nope, r: *mut [4]u32, s: []mut u32) {
  p[..] = r
  let d = q as u32
  let e = r[4]
  let g = s[0]
}
```

```errors
unknown type 'Nope'
unknown type 'Nope'
cannot write through a const range — use *mut or []mut for mutable access
cannot cast []Nope to u32
index 4 out of bounds for *mut [4]u32
index 0 on []mut u32
```

The name an unknown one may have meant is one that could stand there: a type's for a type (never the function `f` or the parameter `n`), and for a value a name of its own case (never the type `B`).

```ents
type Pair = (a: u32, b: u32)
type B = u32
func f(n: u32) -> u32 {
  let x: K = 0
  let p: Pare = (1, 2)
  return y
}
```

```errors
unknown type 'K' — did you mean 'B'?
did you mean 'Pair'?
unknown identifier 'y' — did you mean 'x'?
```

## Long chains of branches

Examples of rules the reference states, too long for it.

A chain of `elif`s takes any number of branches ([11.3](../docs/encantis.md#113-control-flow-instructions)): one of 200, of `elif let`s too, and one that gives a value, compiles and runs as a short one does.

<!-- spec:begin compile -->

```ents
export func code(d: u32) -> u32 {
  if d == 0 { return 0 }
  elif d == 1 { return 1 }
  elif d == 2 { return 2 }
  elif d == 3 { return 3 }
  elif d == 4 { return 4 }
  elif d == 5 { return 5 }
  elif d == 6 { return 6 }
  elif d == 7 { return 7 }
  elif d == 8 { return 8 }
  elif d == 9 { return 9 }
  elif d == 10 { return 10 }
  elif d == 11 { return 11 }
  elif d == 12 { return 12 }
  elif d == 13 { return 13 }
  elif d == 14 { return 14 }
  elif d == 15 { return 15 }
  elif d == 16 { return 16 }
  elif d == 17 { return 17 }
  elif d == 18 { return 18 }
  elif d == 19 { return 19 }
  elif d == 20 { return 20 }
  elif d == 21 { return 21 }
  elif d == 22 { return 22 }
  elif d == 23 { return 23 }
  elif d == 24 { return 24 }
  elif d == 25 { return 25 }
  elif d == 26 { return 26 }
  elif d == 27 { return 27 }
  elif d == 28 { return 28 }
  elif d == 29 { return 29 }
  elif d == 30 { return 30 }
  elif d == 31 { return 31 }
  elif d == 32 { return 32 }
  elif d == 33 { return 33 }
  elif d == 34 { return 34 }
  elif d == 35 { return 35 }
  elif d == 36 { return 36 }
  elif d == 37 { return 37 }
  elif d == 38 { return 38 }
  elif d == 39 { return 39 }
  elif d == 40 { return 40 }
  elif d == 41 { return 41 }
  elif d == 42 { return 42 }
  elif d == 43 { return 43 }
  elif d == 44 { return 44 }
  elif d == 45 { return 45 }
  elif d == 46 { return 46 }
  elif d == 47 { return 47 }
  elif d == 48 { return 48 }
  elif d == 49 { return 49 }
  elif d == 50 { return 50 }
  elif d == 51 { return 51 }
  elif d == 52 { return 52 }
  elif d == 53 { return 53 }
  elif d == 54 { return 54 }
  elif d == 55 { return 55 }
  elif d == 56 { return 56 }
  elif d == 57 { return 57 }
  elif d == 58 { return 58 }
  elif d == 59 { return 59 }
  elif d == 60 { return 60 }
  elif d == 61 { return 61 }
  elif d == 62 { return 62 }
  elif d == 63 { return 63 }
  elif d == 64 { return 64 }
  elif d == 65 { return 65 }
  elif d == 66 { return 66 }
  elif d == 67 { return 67 }
  elif d == 68 { return 68 }
  elif d == 69 { return 69 }
  elif d == 70 { return 70 }
  elif d == 71 { return 71 }
  elif d == 72 { return 72 }
  elif d == 73 { return 73 }
  elif d == 74 { return 74 }
  elif d == 75 { return 75 }
  elif d == 76 { return 76 }
  elif d == 77 { return 77 }
  elif d == 78 { return 78 }
  elif d == 79 { return 79 }
  elif d == 80 { return 80 }
  elif d == 81 { return 81 }
  elif d == 82 { return 82 }
  elif d == 83 { return 83 }
  elif d == 84 { return 84 }
  elif d == 85 { return 85 }
  elif d == 86 { return 86 }
  elif d == 87 { return 87 }
  elif d == 88 { return 88 }
  elif d == 89 { return 89 }
  elif d == 90 { return 90 }
  elif d == 91 { return 91 }
  elif d == 92 { return 92 }
  elif d == 93 { return 93 }
  elif d == 94 { return 94 }
  elif d == 95 { return 95 }
  elif d == 96 { return 96 }
  elif d == 97 { return 97 }
  elif d == 98 { return 98 }
  elif d == 99 { return 99 }
  elif d == 100 { return 100 }
  elif d == 101 { return 101 }
  elif d == 102 { return 102 }
  elif d == 103 { return 103 }
  elif d == 104 { return 104 }
  elif d == 105 { return 105 }
  elif d == 106 { return 106 }
  elif d == 107 { return 107 }
  elif d == 108 { return 108 }
  elif d == 109 { return 109 }
  elif d == 110 { return 110 }
  elif d == 111 { return 111 }
  elif d == 112 { return 112 }
  elif d == 113 { return 113 }
  elif d == 114 { return 114 }
  elif d == 115 { return 115 }
  elif d == 116 { return 116 }
  elif d == 117 { return 117 }
  elif d == 118 { return 118 }
  elif d == 119 { return 119 }
  elif d == 120 { return 120 }
  elif d == 121 { return 121 }
  elif d == 122 { return 122 }
  elif d == 123 { return 123 }
  elif d == 124 { return 124 }
  elif d == 125 { return 125 }
  elif d == 126 { return 126 }
  elif d == 127 { return 127 }
  elif d == 128 { return 128 }
  elif d == 129 { return 129 }
  elif d == 130 { return 130 }
  elif d == 131 { return 131 }
  elif d == 132 { return 132 }
  elif d == 133 { return 133 }
  elif d == 134 { return 134 }
  elif d == 135 { return 135 }
  elif d == 136 { return 136 }
  elif d == 137 { return 137 }
  elif d == 138 { return 138 }
  elif d == 139 { return 139 }
  elif d == 140 { return 140 }
  elif d == 141 { return 141 }
  elif d == 142 { return 142 }
  elif d == 143 { return 143 }
  elif d == 144 { return 144 }
  elif d == 145 { return 145 }
  elif d == 146 { return 146 }
  elif d == 147 { return 147 }
  elif d == 148 { return 148 }
  elif d == 149 { return 149 }
  elif d == 150 { return 150 }
  elif d == 151 { return 151 }
  elif d == 152 { return 152 }
  elif d == 153 { return 153 }
  elif d == 154 { return 154 }
  elif d == 155 { return 155 }
  elif d == 156 { return 156 }
  elif d == 157 { return 157 }
  elif d == 158 { return 158 }
  elif d == 159 { return 159 }
  elif d == 160 { return 160 }
  elif d == 161 { return 161 }
  elif d == 162 { return 162 }
  elif d == 163 { return 163 }
  elif d == 164 { return 164 }
  elif d == 165 { return 165 }
  elif d == 166 { return 166 }
  elif d == 167 { return 167 }
  elif d == 168 { return 168 }
  elif d == 169 { return 169 }
  elif d == 170 { return 170 }
  elif d == 171 { return 171 }
  elif d == 172 { return 172 }
  elif d == 173 { return 173 }
  elif d == 174 { return 174 }
  elif d == 175 { return 175 }
  elif d == 176 { return 176 }
  elif d == 177 { return 177 }
  elif d == 178 { return 178 }
  elif d == 179 { return 179 }
  elif d == 180 { return 180 }
  elif d == 181 { return 181 }
  elif d == 182 { return 182 }
  elif d == 183 { return 183 }
  elif d == 184 { return 184 }
  elif d == 185 { return 185 }
  elif d == 186 { return 186 }
  elif d == 187 { return 187 }
  elif d == 188 { return 188 }
  elif d == 189 { return 189 }
  elif d == 190 { return 190 }
  elif d == 191 { return 191 }
  elif d == 192 { return 192 }
  elif d == 193 { return 193 }
  elif d == 194 { return 194 }
  elif d == 195 { return 195 }
  elif d == 196 { return 196 }
  elif d == 197 { return 197 }
  elif d == 198 { return 198 }
  elif d == 199 { return 199 }
  return 9999
}

test "a chain of 200 branches" {
  assert code(7) == 7
  assert code(199) == 199
  assert code(200) == 9999
}
```

<!-- spec:end -->

<!-- spec:begin compile -->

```ents
data table = [5:u32, 6, 7]

func pick(t: []u32) -> u32 => if let v = t[0] { v }
  elif let v = t[1] { v + 1 }
  elif let v = t[2] { v + 2 }
  elif let v = t[3] { v + 3 }
  elif let v = t[4] { v + 4 }
  elif let v = t[5] { v + 5 }
  elif let v = t[6] { v + 6 }
  elif let v = t[7] { v + 7 }
  elif let v = t[8] { v + 8 }
  elif let v = t[9] { v + 9 }
  elif let v = t[10] { v + 10 }
  elif let v = t[11] { v + 11 }
  elif let v = t[12] { v + 12 }
  elif let v = t[13] { v + 13 }
  elif let v = t[14] { v + 14 }
  elif let v = t[15] { v + 15 }
  elif let v = t[16] { v + 16 }
  elif let v = t[17] { v + 17 }
  elif let v = t[18] { v + 18 }
  elif let v = t[19] { v + 19 }
  elif let v = t[20] { v + 20 }
  elif let v = t[21] { v + 21 }
  elif let v = t[22] { v + 22 }
  elif let v = t[23] { v + 23 }
  elif let v = t[24] { v + 24 }
  elif let v = t[25] { v + 25 }
  elif let v = t[26] { v + 26 }
  elif let v = t[27] { v + 27 }
  elif let v = t[28] { v + 28 }
  elif let v = t[29] { v + 29 }
  elif let v = t[30] { v + 30 }
  elif let v = t[31] { v + 31 }
  elif let v = t[32] { v + 32 }
  elif let v = t[33] { v + 33 }
  elif let v = t[34] { v + 34 }
  elif let v = t[35] { v + 35 }
  elif let v = t[36] { v + 36 }
  elif let v = t[37] { v + 37 }
  elif let v = t[38] { v + 38 }
  elif let v = t[39] { v + 39 }
  elif let v = t[40] { v + 40 }
  elif let v = t[41] { v + 41 }
  elif let v = t[42] { v + 42 }
  elif let v = t[43] { v + 43 }
  elif let v = t[44] { v + 44 }
  elif let v = t[45] { v + 45 }
  elif let v = t[46] { v + 46 }
  elif let v = t[47] { v + 47 }
  elif let v = t[48] { v + 48 }
  elif let v = t[49] { v + 49 }
  elif let v = t[50] { v + 50 }
  elif let v = t[51] { v + 51 }
  elif let v = t[52] { v + 52 }
  elif let v = t[53] { v + 53 }
  elif let v = t[54] { v + 54 }
  elif let v = t[55] { v + 55 }
  elif let v = t[56] { v + 56 }
  elif let v = t[57] { v + 57 }
  elif let v = t[58] { v + 58 }
  elif let v = t[59] { v + 59 }
  elif let v = t[60] { v + 60 }
  elif let v = t[61] { v + 61 }
  elif let v = t[62] { v + 62 }
  elif let v = t[63] { v + 63 }
  elif let v = t[64] { v + 64 }
  elif let v = t[65] { v + 65 }
  elif let v = t[66] { v + 66 }
  elif let v = t[67] { v + 67 }
  elif let v = t[68] { v + 68 }
  elif let v = t[69] { v + 69 }
  elif let v = t[70] { v + 70 }
  elif let v = t[71] { v + 71 }
  elif let v = t[72] { v + 72 }
  elif let v = t[73] { v + 73 }
  elif let v = t[74] { v + 74 }
  elif let v = t[75] { v + 75 }
  elif let v = t[76] { v + 76 }
  elif let v = t[77] { v + 77 }
  elif let v = t[78] { v + 78 }
  elif let v = t[79] { v + 79 }
  elif let v = t[80] { v + 80 }
  elif let v = t[81] { v + 81 }
  elif let v = t[82] { v + 82 }
  elif let v = t[83] { v + 83 }
  elif let v = t[84] { v + 84 }
  elif let v = t[85] { v + 85 }
  elif let v = t[86] { v + 86 }
  elif let v = t[87] { v + 87 }
  elif let v = t[88] { v + 88 }
  elif let v = t[89] { v + 89 }
  elif let v = t[90] { v + 90 }
  elif let v = t[91] { v + 91 }
  elif let v = t[92] { v + 92 }
  elif let v = t[93] { v + 93 }
  elif let v = t[94] { v + 94 }
  elif let v = t[95] { v + 95 }
  elif let v = t[96] { v + 96 }
  elif let v = t[97] { v + 97 }
  elif let v = t[98] { v + 98 }
  elif let v = t[99] { v + 99 }
  elif let v = t[100] { v + 100 }
  elif let v = t[101] { v + 101 }
  elif let v = t[102] { v + 102 }
  elif let v = t[103] { v + 103 }
  elif let v = t[104] { v + 104 }
  elif let v = t[105] { v + 105 }
  elif let v = t[106] { v + 106 }
  elif let v = t[107] { v + 107 }
  elif let v = t[108] { v + 108 }
  elif let v = t[109] { v + 109 }
  elif let v = t[110] { v + 110 }
  elif let v = t[111] { v + 111 }
  elif let v = t[112] { v + 112 }
  elif let v = t[113] { v + 113 }
  elif let v = t[114] { v + 114 }
  elif let v = t[115] { v + 115 }
  elif let v = t[116] { v + 116 }
  elif let v = t[117] { v + 117 }
  elif let v = t[118] { v + 118 }
  elif let v = t[119] { v + 119 }
  elif let v = t[120] { v + 120 }
  elif let v = t[121] { v + 121 }
  elif let v = t[122] { v + 122 }
  elif let v = t[123] { v + 123 }
  elif let v = t[124] { v + 124 }
  elif let v = t[125] { v + 125 }
  elif let v = t[126] { v + 126 }
  elif let v = t[127] { v + 127 }
  elif let v = t[128] { v + 128 }
  elif let v = t[129] { v + 129 }
  elif let v = t[130] { v + 130 }
  elif let v = t[131] { v + 131 }
  elif let v = t[132] { v + 132 }
  elif let v = t[133] { v + 133 }
  elif let v = t[134] { v + 134 }
  elif let v = t[135] { v + 135 }
  elif let v = t[136] { v + 136 }
  elif let v = t[137] { v + 137 }
  elif let v = t[138] { v + 138 }
  elif let v = t[139] { v + 139 }
  elif let v = t[140] { v + 140 }
  elif let v = t[141] { v + 141 }
  elif let v = t[142] { v + 142 }
  elif let v = t[143] { v + 143 }
  elif let v = t[144] { v + 144 }
  elif let v = t[145] { v + 145 }
  elif let v = t[146] { v + 146 }
  elif let v = t[147] { v + 147 }
  elif let v = t[148] { v + 148 }
  elif let v = t[149] { v + 149 }
  elif let v = t[150] { v + 150 }
  elif let v = t[151] { v + 151 }
  elif let v = t[152] { v + 152 }
  elif let v = t[153] { v + 153 }
  elif let v = t[154] { v + 154 }
  elif let v = t[155] { v + 155 }
  elif let v = t[156] { v + 156 }
  elif let v = t[157] { v + 157 }
  elif let v = t[158] { v + 158 }
  elif let v = t[159] { v + 159 }
  elif let v = t[160] { v + 160 }
  elif let v = t[161] { v + 161 }
  elif let v = t[162] { v + 162 }
  elif let v = t[163] { v + 163 }
  elif let v = t[164] { v + 164 }
  elif let v = t[165] { v + 165 }
  elif let v = t[166] { v + 166 }
  elif let v = t[167] { v + 167 }
  elif let v = t[168] { v + 168 }
  elif let v = t[169] { v + 169 }
  elif let v = t[170] { v + 170 }
  elif let v = t[171] { v + 171 }
  elif let v = t[172] { v + 172 }
  elif let v = t[173] { v + 173 }
  elif let v = t[174] { v + 174 }
  elif let v = t[175] { v + 175 }
  elif let v = t[176] { v + 176 }
  elif let v = t[177] { v + 177 }
  elif let v = t[178] { v + 178 }
  elif let v = t[179] { v + 179 }
  elif let v = t[180] { v + 180 }
  elif let v = t[181] { v + 181 }
  elif let v = t[182] { v + 182 }
  elif let v = t[183] { v + 183 }
  elif let v = t[184] { v + 184 }
  elif let v = t[185] { v + 185 }
  elif let v = t[186] { v + 186 }
  elif let v = t[187] { v + 187 }
  elif let v = t[188] { v + 188 }
  elif let v = t[189] { v + 189 }
  elif let v = t[190] { v + 190 }
  elif let v = t[191] { v + 191 }
  elif let v = t[192] { v + 192 }
  elif let v = t[193] { v + 193 }
  elif let v = t[194] { v + 194 }
  elif let v = t[195] { v + 195 }
  elif let v = t[196] { v + 196 }
  elif let v = t[197] { v + 197 }
  elif let v = t[198] { v + 198 }
  elif let v = t[199] { v + 199 }
  else { 9999 }

func twice(d: u32) -> u32 => if d == 0 { 0 }
  elif d == 1 { 2 }
  elif d == 2 { 4 }
  elif d == 3 { 6 }
  elif d == 4 { 8 }
  elif d == 5 { 10 }
  elif d == 6 { 12 }
  elif d == 7 { 14 }
  elif d == 8 { 16 }
  elif d == 9 { 18 }
  elif d == 10 { 20 }
  elif d == 11 { 22 }
  elif d == 12 { 24 }
  elif d == 13 { 26 }
  elif d == 14 { 28 }
  elif d == 15 { 30 }
  elif d == 16 { 32 }
  elif d == 17 { 34 }
  elif d == 18 { 36 }
  elif d == 19 { 38 }
  elif d == 20 { 40 }
  elif d == 21 { 42 }
  elif d == 22 { 44 }
  elif d == 23 { 46 }
  elif d == 24 { 48 }
  elif d == 25 { 50 }
  elif d == 26 { 52 }
  elif d == 27 { 54 }
  elif d == 28 { 56 }
  elif d == 29 { 58 }
  elif d == 30 { 60 }
  elif d == 31 { 62 }
  elif d == 32 { 64 }
  elif d == 33 { 66 }
  elif d == 34 { 68 }
  elif d == 35 { 70 }
  elif d == 36 { 72 }
  elif d == 37 { 74 }
  elif d == 38 { 76 }
  elif d == 39 { 78 }
  elif d == 40 { 80 }
  elif d == 41 { 82 }
  elif d == 42 { 84 }
  elif d == 43 { 86 }
  elif d == 44 { 88 }
  elif d == 45 { 90 }
  elif d == 46 { 92 }
  elif d == 47 { 94 }
  elif d == 48 { 96 }
  elif d == 49 { 98 }
  elif d == 50 { 100 }
  elif d == 51 { 102 }
  elif d == 52 { 104 }
  elif d == 53 { 106 }
  elif d == 54 { 108 }
  elif d == 55 { 110 }
  elif d == 56 { 112 }
  elif d == 57 { 114 }
  elif d == 58 { 116 }
  elif d == 59 { 118 }
  elif d == 60 { 120 }
  elif d == 61 { 122 }
  elif d == 62 { 124 }
  elif d == 63 { 126 }
  elif d == 64 { 128 }
  elif d == 65 { 130 }
  elif d == 66 { 132 }
  elif d == 67 { 134 }
  elif d == 68 { 136 }
  elif d == 69 { 138 }
  elif d == 70 { 140 }
  elif d == 71 { 142 }
  elif d == 72 { 144 }
  elif d == 73 { 146 }
  elif d == 74 { 148 }
  elif d == 75 { 150 }
  elif d == 76 { 152 }
  elif d == 77 { 154 }
  elif d == 78 { 156 }
  elif d == 79 { 158 }
  elif d == 80 { 160 }
  elif d == 81 { 162 }
  elif d == 82 { 164 }
  elif d == 83 { 166 }
  elif d == 84 { 168 }
  elif d == 85 { 170 }
  elif d == 86 { 172 }
  elif d == 87 { 174 }
  elif d == 88 { 176 }
  elif d == 89 { 178 }
  elif d == 90 { 180 }
  elif d == 91 { 182 }
  elif d == 92 { 184 }
  elif d == 93 { 186 }
  elif d == 94 { 188 }
  elif d == 95 { 190 }
  elif d == 96 { 192 }
  elif d == 97 { 194 }
  elif d == 98 { 196 }
  elif d == 99 { 198 }
  elif d == 100 { 200 }
  elif d == 101 { 202 }
  elif d == 102 { 204 }
  elif d == 103 { 206 }
  elif d == 104 { 208 }
  elif d == 105 { 210 }
  elif d == 106 { 212 }
  elif d == 107 { 214 }
  elif d == 108 { 216 }
  elif d == 109 { 218 }
  elif d == 110 { 220 }
  elif d == 111 { 222 }
  elif d == 112 { 224 }
  elif d == 113 { 226 }
  elif d == 114 { 228 }
  elif d == 115 { 230 }
  elif d == 116 { 232 }
  elif d == 117 { 234 }
  elif d == 118 { 236 }
  elif d == 119 { 238 }
  elif d == 120 { 240 }
  elif d == 121 { 242 }
  elif d == 122 { 244 }
  elif d == 123 { 246 }
  elif d == 124 { 248 }
  elif d == 125 { 250 }
  elif d == 126 { 252 }
  elif d == 127 { 254 }
  elif d == 128 { 256 }
  elif d == 129 { 258 }
  elif d == 130 { 260 }
  elif d == 131 { 262 }
  elif d == 132 { 264 }
  elif d == 133 { 266 }
  elif d == 134 { 268 }
  elif d == 135 { 270 }
  elif d == 136 { 272 }
  elif d == 137 { 274 }
  elif d == 138 { 276 }
  elif d == 139 { 278 }
  elif d == 140 { 280 }
  elif d == 141 { 282 }
  elif d == 142 { 284 }
  elif d == 143 { 286 }
  elif d == 144 { 288 }
  elif d == 145 { 290 }
  elif d == 146 { 292 }
  elif d == 147 { 294 }
  elif d == 148 { 296 }
  elif d == 149 { 298 }
  elif d == 150 { 300 }
  elif d == 151 { 302 }
  elif d == 152 { 304 }
  elif d == 153 { 306 }
  elif d == 154 { 308 }
  elif d == 155 { 310 }
  elif d == 156 { 312 }
  elif d == 157 { 314 }
  elif d == 158 { 316 }
  elif d == 159 { 318 }
  elif d == 160 { 320 }
  elif d == 161 { 322 }
  elif d == 162 { 324 }
  elif d == 163 { 326 }
  elif d == 164 { 328 }
  elif d == 165 { 330 }
  elif d == 166 { 332 }
  elif d == 167 { 334 }
  elif d == 168 { 336 }
  elif d == 169 { 338 }
  elif d == 170 { 340 }
  elif d == 171 { 342 }
  elif d == 172 { 344 }
  elif d == 173 { 346 }
  elif d == 174 { 348 }
  elif d == 175 { 350 }
  elif d == 176 { 352 }
  elif d == 177 { 354 }
  elif d == 178 { 356 }
  elif d == 179 { 358 }
  elif d == 180 { 360 }
  elif d == 181 { 362 }
  elif d == 182 { 364 }
  elif d == 183 { 366 }
  elif d == 184 { 368 }
  elif d == 185 { 370 }
  elif d == 186 { 372 }
  elif d == 187 { 374 }
  elif d == 188 { 376 }
  elif d == 189 { 378 }
  elif d == 190 { 380 }
  elif d == 191 { 382 }
  elif d == 192 { 384 }
  elif d == 193 { 386 }
  elif d == 194 { 388 }
  elif d == 195 { 390 }
  elif d == 196 { 392 }
  elif d == 197 { 394 }
  elif d == 198 { 396 }
  elif d == 199 { 398 }
  else { 9999 }

test "a chain of 200 elif lets, and one that gives a value" {
  assert pick(table) == 5
  assert pick(table[..0]) == 9999
  assert twice(7) == 14
  assert twice(199) == 398
  assert twice(200) == 9999
}
```

<!-- spec:end -->

## Definite assignment in expressions

<!-- spec:begin compile -->

A loop owns its condition or iterable. A break there can skip the assignment in the other branch.

```ents
func condition(c: bool) -> (x: u32) {
  loop {
    while if c { break } else { x = 1 false } {}
    return
  }
  return 2
}

func iterable(c: bool) -> u32 {
  let y: u32
  loop {
    for i in 1 + if c { break } else { y = 1 0 } {}
    return y
  }
  return 2
}
```

```errors
'x' may be unassigned here: assign it on every path before returning
'y' may be unassigned here: assign it on every path before reading it
```

A continue in a header retries it. Only the deferred calls inside that loop run on either exit.

```ents
global log: u32 = 0
func note(n: u32) { log = log * 10 + n }

test "the outer defer waits for the outer break" {
  let n: u32 = 0
  loop {
    defer note(5)
    while if n == 0 { n += 1 defer note(1) continue }
          elif n == 1 { defer note(2) break }
          else { false } {}
    for i in if n == 1 { n += 1 defer note(3) continue }
             elif n == 2 { break }
             else { 1 } { assert false }
    note(4)
    break
  }
  assert log == 12345
}

func count(xs: []u8, skip: bool) -> (n: u32) {
  n = 0
  for x in if skip { break } else { xs } { n += 1 }
}

test "an iterable can give several registers" {
  assert count("hi", true) == 0
  assert count("hi", false) == 2
}
```

The same split applies inside a longer condition, through negation and at a conditional exit.

```ents
func nested(c: bool, d: bool) -> u32 {
  let x: u32
  if !(c && (if d { x = 1 true } else { x = 2 true }) && x > 0) { return 0 }
  return x
}

func guarded(c: bool, d: bool) -> u32 {
  let x: u32
  return 0 when c || if d { x = 3 false } else { x = 4 false }
  return x
}

func after(c: bool, d: bool) -> u32 {
  let x: u32
  while c || if d { x = 5 false } else { x = 6 false } { return 0 }
  return x
}

test "the right side ran on every path reaching the read" {
  assert nested(true, false) == 2
  assert guarded(false, true) == 3
  assert after(false, false) == 6
}
```

An empty value still evaluates its operands in order.

```ents
type Cell = (n: u32, empty: [0]u32)
enum Event { Empty(a: [0]u32), Other }
global seen: u32 = 0
func value() -> [0]u32 { seen = seen * 10 + 2 return [] }

func load(c: bool) -> (x: u32) {
  (if c { x = 1 16 as *[0]u32 } else { return 2 }).*
}

test "zero registers still have effects" {
  assert load(true) == 1 && load(false) == 2
  let p = 16 as [*]mut Cell
  p[if seen == 0 { seen = 1 0 } else { 1 }].empty = value()
  assert seen == 12
  let e = Empty(value())
  assert seen == 122
  let a = (if seen == 122 { seen = 3 16 as *[0]Event } else { 32 as *[0]Event }).*
  assert seen == 3 && a.len == 0
}
```

A single named result has its value's type even when a function is given as a comptime argument.

```ents
type Box = (x: u32)
func scalar() -> (x: u32) { return 42 }
func box() -> Box => Box(42)
func take_box(comptime make: () -> Box) { make() }
func take_number(comptime make: () -> (x: u32)) { make() }
func f() {
  take_box(scalar)
  take_number(box)
}
```

```errors
'scalar' is () -> u32, but 'take_box' needs make: () -> Box
'box' is () -> Box, but 'take_number' needs make: () -> u32
```

```ents
type Pair = (x: u32, y: u32)
func scalar() -> (x: u32) { x = 42 }
func pair() -> (x: u32, y: u32) { return (1, 2) }
func number(comptime make: () -> u32) -> u32 => make()
func sum(comptime make: () -> Pair) -> u32 => make().x + make().y
test "one result gives its value and several give a struct" {
  assert number(scalar) == 42
  assert sum(pair) == 3
}
```

A repeat evaluates its value only for the elements it has.

```ents
func length(comptime n: u32) -> u32 {
  let x: u32
  return [x; n].len
}
func computed(comptime n: u32) -> u32 {
  let x: u32
  return [x; n / 2].len
}
test "a zero count reads nothing" {
  assert length(0) == 0
  assert computed(1) == 0
}
```

```ents
func length(comptime n: u32) -> u32 {
  let x: u32
  return [x; n].len
}
func assign(comptime n: u32, c: bool) -> u32 {
  let y: u32
  let a = [if c { y = 1 true } else { y = 2 false }; n]
  return y
}
func use() {
  length(0)
  length(1)
  assign(1, false)
  assign(0, true)
}
```

```errors
'x' may be unassigned here: assign it on every path before reading it, in length(n = 1)
'y' may be unassigned here: assign it on every path before reading it, in assign(n = 0)
```

<!-- spec:end -->
