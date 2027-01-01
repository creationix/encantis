# Integers wider than 64 bits

`u128`, `u256` and `u512` (reference 2.2 and 11.5): what their limbs are, their arithmetic where a carry or a count crosses a limb, and what is in place and what is a call. The page is one compile region: a module with no `errors` block is compiled and its tests are run, and a module with one is refused with those errors.

<!-- spec:begin compile -->

## A number is its limbs, the lowest first

In registers and in memory, where the bytes of each are little-endian too.

```ents
data cell = mut [0:u128; 2]

func limbs(x: u256) -> (u64, u64, u64, u64) => (x to u64, (x >> 64) to u64, (x >> 128) to u64, (x >> 192) to u64)

test "the limbs of a number, from the lowest" {
  let (a, b, c, d) = limbs(0x1111111111111111222222222222222233333333333333334444444444444444)
  assert a == 0x4444444444444444 && b == 0x3333333333333333
  assert c == 0x2222222222222222 && d == 0x1111111111111111
}

test "its bytes, from the lowest" {
  cell[1] = 0x0F0E0D0C0B0A09080706050403020100
  for i in 16:u32 { assert (cell.u8[16 + i] ?? 99) == i as u8 }
  assert cell.u64[3] == 0x0F0E0D0C0B0A0908 && cell[0] == 0
  cell.u64[2] = 7
  assert cell[1] == (0x0F0E0D0C0B0A0908:u128 << 64) + 7
}
```

## A carry and a borrow go through every limb

```ents
func add(a: u512, b: u512) -> u512 => a + b
func sub(a: u512, b: u512) -> u512 => a - b
func neg(a: u256) -> u256 => -a

test "a carry goes up to where a limb takes it" {
  let most = ~(0:u512)
  assert add(most, 1) == 0 && sub(0, 1) == most
  assert add(most >> 1, 1) == 1:u512 << 511
  assert add(0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF, 1) == 1:u512 << 128
  assert sub(1:u512 << 448, 1) == most >> 64
  // (a limb of all ones that a carry comes into)
  assert add(0xFFFFFFFFFFFFFFFF0000000000000001, 0xFFFFFFFFFFFFFFFF) == 1:u512 << 128
  assert sub(add(most, most), most) == most
}

test "what is negated is taken from 0" {
  assert neg(0) == 0 && neg(1) == ~(0:u256)
  assert neg(1:u256 << 64) == ~((1:u256 << 64) - 1)
}
```

## A product keeps its low half

```ents
func mul(a: u256, b: u256) -> u256 => a * b
func square(a: u128) -> u128 => a * a

test "the carries of the partial products" {
  let most = ~(0:u256)
  assert mul(most, most) == 1
  assert mul(most, 2) == most - 1
  assert mul(0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF, 0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF) == 0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFE00000000000000000000000000000001
  assert square(0xFFFFFFFFFFFFFFFF) == 0xFFFFFFFFFFFFFFFE0000000000000001
  assert square(1:u128 << 64) == 0
}
```

## The count of a shift

It is taken by the width of the value, as on any integer: a shift by it is a shift by 0. Between two limbs the bits cross.

```ents
func shl(x: u128, n: u32) -> u128 => x << n
func shr(x: u128, n: u32) -> u128 => x >> n
func rotl(x: u128, n: u32) -> u128 => x <<< n
func rotr(x: u128, n: u32) -> u128 => x >>> n
func by_wide(x: u256, n: u256) -> u256 => x << n
func by_signed(x: u128, n: i32) -> u128 => x >> n

test "at a limb's edge, and beside it" {
  let x: u128 = 0x80000000000000018000000000000001
  assert shl(x, 0) == x && shr(x, 0) == x && rotl(x, 0) == x && rotr(x, 0) == x
  assert shl(x, 63) == 0xC0000000000000008000000000000000
  assert shl(x, 64) == 0x80000000000000010000000000000000
  assert shl(x, 65) == 0x00000000000000020000000000000000
  assert shr(x, 63) == 0x00000000000000010000000000000003
  assert shr(x, 64) == 0x8000000000000001
  assert shr(x, 65) == 0x4000000000000000
  assert shl(x, 127) == 1:u128 << 127 && shr(x, 127) == 1
  assert rotl(x, 64) == x && rotr(x, 64) == x
  assert rotl(x, 1) == 3:u128 << 64 | 3 && rotr(x, 1) == 0xC0000000000000004000000000000000 | 0x8000000000000000
}

test "a count of the width and above" {
  assert shl(5, 128) == 5 && shr(5, 129) == 2 && rotl(5, 256) == 5
  assert by_wide(5, 257) == 10 && by_wide(5, 1:u256 << 200) == 5
  assert by_signed(1:u128 << 127, -1) == 1
}
```

A constant count is below the width.

```ents
func f(x: u128) -> u128 => x << 128
```

```errors
shift count 128 is not below the width of u128, 128 bits
```

## A comparison goes from the highest limb

```ents
func less(a: u256, b: u256) -> bool => a < b
func most(a: u256, b: u256) -> bool => a <= b

test "the highest limb that differs decides" {
  let high = 1:u256 << 192
  assert less(~(0:u256) >> 64, high) && !less(high, ~(0:u256) >> 64)
  assert less(high, high + 1) && !less(high, high) && most(high, high)
  assert less(high + 1, high + (1:u256 << 64)) && !most(high + (1:u256 << 64), high + 1)
  assert min(high, 7) == 7 && max(high, 7) == high
}
```

## Casts

Widened, a number has zeros above it, or its sign. Narrowed, it keeps its low bits.

```ents
func of_i8(x: i8) -> u256 => x as u256
func of_i32(x: i32) -> u128 => x to u128
func of_u8(x: u8) -> u512 => x
func to_i16(x: u128) -> i16 => x to i16
func to_u128(x: u256) -> u128 => x to u128
func is(b: bool) -> u128 => b as u128

test "up and down" {
  assert of_i8(-1) == ~(0:u256) && of_i8(127) == 127 && of_i8(-128) == ~(127:u256)
  assert of_i32(-2147483648) == ~(0x7FFFFFFF:u128)
  assert of_u8(255) == 255
  assert to_i16(0xFFFF0000000000008000) == -32768 && to_i16(0x17FFF) == 32767
  assert to_u128((7:u256 << 128) + 9) == 9
  assert is(true) == 1 && is(false) == 0
}
```

A signed number is no wide one by itself, and neither is a float.

```ents
func f(x: i64) -> u128 => x
func g(x: f64) -> u128 => x to u128
func h(x: u128) -> f64 => x * 1.5
func k(x: u128) -> u64 => x
```

```errors
cannot assign i64 to u128
cannot cast f64 to u128: not supported yet
float literal 1.5 meets u128: cast through u64 if the value fits
cannot assign u128 to u64
```

## Constants

What a literal is may have any size. An operation on constants is computed exactly and does not wrap, and the result is one constant.

```ents
def prime = (1:u256 << 255) - 19
global mask: u128 = ~(0:u128) >> 1

func reduced(x: u256) -> bool => x < prime
func odd() -> u256 => prime * 2 + 1

test "what a constant comes to" {
  assert reduced(0x7FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEC)
  assert !reduced(0x7FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFED)
  assert odd() == ~(0:u256) - 36
  assert mask == 0x7FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF
}
```

```ents
func f() -> u128 => ~(0:u128) + 1
func g() -> u256 => -1
func h() -> u128 => 1 << 128
```

```errors
340282366920938463463374607431768211456 does not fit u128: a constant does not wrap
cannot assign int(-1) to u256
cannot assign int(340282366920938463463374607431768211456) to u128
```

A division of literals is a literal (reference 3.3), which a wide integer takes as it takes any: there is none left to run.

```ents known-bug=#1037
def half = 7 / 2

func f() -> u128 => half
func g() -> u256 => 7 % 4
func h(x: u128) -> u128 => x + 9 / 2

test "each is a literal" {
  assert f() == 3 && g() == 3 && h(1) == 5
}
```

Of a typed constant it is an operation on a wide integer, and there is none yet. Neither is there where one of two literals is divided where the program runs.

```ents
func f() -> u128 => 7:u128 / 2
func g(p: bool) -> u256 => (if p { 7 } else { 9 }) % 2
func h(x: u512) -> u512 {
  x /= 2
  return x
}
```

```errors
operator '/' on u128 is not supported yet
operator '%' on u256 is not supported yet
operator '/' on u512 is not supported yet
```

## What is in place, and what is a call

The bitwise operators and `==` and `!=` are one instruction for each limb.

```ents
export func mix(a: u128, b: u128) -> u128 => a & ~b | 1
export func same(a: u128, b: u128) -> bool => a == b
```

```wat
(func $mix (param $a_0 i64) (param $a_1 i64) (param $b_0 i64) (param $b_1 i64) (result i64 i64)
  (i64.or (i64.and (local.get $a_0) (i64.xor (local.get $b_0) (i64.const -1))) (i64.const 1))
  (i64.or (i64.and (local.get $a_1) (i64.xor (local.get $b_1) (i64.const -1))) (i64.const 0)))
(func $same (param $a_0 i64) (param $a_1 i64) (param $b_0 i64) (param $b_1 i64) (result i32)
  (i32.and
    (i64.eq (local.get $a_0) (local.get $b_0))
    (i64.eq (local.get $a_1) (local.get $b_1))))
```

A compound assignment is the assignment written out.

```ents
export func clear(x: u128, y: u128) -> u128 {
  x = x & y
  x = x ^ 5
  return x
}
```

```wat
(func $clear (param $x_0 i64) (param $x_1 i64) (param $y_0 i64) (param $y_1 i64) (result i64 i64)
  (local.set $x_0 (i64.and (local.get $x_0) (local.get $y_0)))
  (local.set $x_1 (i64.and (local.get $x_1) (local.get $y_1)))
  (local.set $x_0 (i64.xor (local.get $x_0) (i64.const 5)))
  (local.set $x_1 (i64.xor (local.get $x_1) (i64.const 0)))
  (local.get $x_0) (local.get $x_1))
```

```ents known-bug=#1038
export func clear(x: u128, y: u128) -> u128 {
  x &= y
  x ^= 5
  return x
}
```

```ents same-wasm
export func clear(x: u128, y: u128) -> u128 {
  x = x & y
  x = x ^ 5
  return x
}
```

The left operand is read whole before the right one is computed, also where that writes what the left one reads, as of a number of one register.

```ents known-bug=#1059
global g: u128 = 0
data cell = mut [0:u128; 2]
def high = 1:u128 << 64

func one() -> u32 {
  g = 0
  cell[1] = 0
  return 1
}
func clear() -> u128 {
  g = 0
  return 2
}
func captured(x: u256) -> u256 {
  func two() -> u64 {
    x = 0
    return 2
  }
  return x & (two() to u256)
}
func branch(x: u128, c: bool) -> u128 => x ^ (if c { x = 0  1:u32 } else { 2 } to u128)

test "a global" {
  g = high
  assert (g | (one() to u128)) == high + 1 && g == 0
  g = high + 1
  assert !(g == (one() to u128))
  g = high + 1
  assert g != (one() to u128)
  g = high
  assert (g | clear()) == high + 2
}
test "a place in memory, and one that is assigned" {
  cell[1] = high
  assert (cell[1] ^ (one() to u128)) == high + 1 && cell[1] == 0
  cell[1] = high
  cell[1] |= one() to u128
  assert cell[1] == high + 1
  g = high
  g ^= one() to u128
  assert g == high + 1
}
test "a variable that a nested function or a branch writes" {
  assert captured((1:u256 << 192) + 3) == 2
  assert branch(high, true) == high + 1 && branch(high, false) == high + 2
}
```

Where the right operand writes nothing that the left one reads, they are in place, in whatever they are.

```ents
memory 1
func kept(p: *u128, q: *u128, n: u32) -> u128 => p.* | (q.* & (n to u128))
```

```wat same-wasm
(module
  (memory 1)
  (func $kept (param $p i32) (param $q i32) (param $n i32) (result i64 i64)
    (i64.or
      (i64.load (local.get $p))
      (i64.and (i64.load (local.get $q)) (i64.extend_i32_u (local.get $n))))
    (i64.or
      (i64.load offset=8 (local.get $p))
      (i64.and (i64.load offset=8 (local.get $q)) (i64.const 0)))))
```

A cast to fewer limbs is the lowest of them. The others are left out, as the fields of a struct are that nothing takes, and of a number in memory they are not loaded. After a call they are dropped.

```ents known-bug=#1040
memory 1
func low(x: u256) -> u64 => x to u64
func half(p: *u256) -> u128 => p.* to u128
```

```wat same-wasm
(module
  (memory 1)
  (func $low (param $x_0 i64) (param $x_1 i64) (param $x_2 i64) (param $x_3 i64) (result i64)
    (local.get $x_0))
  (func $half (param $p i32) (result i64 i64)
    (i64.load (local.get $p))
    (i64.load offset=8 (local.get $p))))
```

A limb that is left out is computed all the same where that may trap: `&` of a limb in memory reads it.

```ents
memory 1
func low(p: *u128, x: u128) -> u64 => (p.* & x) to u64
```

```wat same-wasm
(module
  (memory 1)
  (func $low (param $p i32) (param $x_0 i64) (param $x_1 i64) (result i64)
    (i64.and (i64.load (local.get $p)) (local.get $x_0))
    (drop (i64.and (i64.load offset=8 (local.get $p)) (local.get $x_1)))))
```

A sum is a function that the compiler adds once, however often the program adds.

```ents
export func sum(a: u128, b: u128, c: u128) -> u128 => a + b + c
```

```wat
(func $sum (param $a_0 i64) (param $a_1 i64) (param $b_0 i64) (param $b_1 i64) (param $c_0 i64) (param $c_1 i64) (result i64 i64)
  (call $__w2_add
    (call $__w2_add (local.get $a_0) (local.get $a_1) (local.get $b_0) (local.get $b_1))
    (local.get $c_0) (local.get $c_1)))
```

## As a part of something

In a struct, an array, an enum and a brand a wide integer is the registers it is by itself.

```ents
type Money = brand u256
type Account = (owner: u32, held: Money, limits: [2]u128)
enum Step { Put(Money), Close, Cap(u32, u128) }

data accounts = mut [(1, 100, [7, 8]):Account, (2, 200, [9, 10])]
data steps = [Put(1), Cap(1, 1:u128 << 100), Close]

func total() -> u256 {
  let sum: u256 = 0
  for a in accounts { sum += a.held as u256 }
  return sum
}

func apply(a: *mut Account, s: Step) {
  if let Put(m) = s {
    a.held = ((a.held as u256) + (m as u256)) as Money
  } elif let Cap(i, most) = s {
    if i < 2 { a.limits[i] = most }
  } else {
    a.held = 0
  }
}

test "what is held is what was stored" {
  assert total() == 300 && accounts[1].limits[1] == 10
  for s in steps[..2] { apply(&accounts[0], s) }
  assert total() == 301 && accounts[0].limits[1] == 1:u128 << 100 && accounts[0].limits[0] == 7
  apply(&accounts[1], steps[2])
  assert total() == 101 && accounts[1].owner == 2 && accounts[1].limits[0] == 9
  assert sizeof(Account) == 4 + 32 + 32 && sizeof(Step) == 1 + 32
}
```

A number copied over a place that it overlaps is read whole first.

```ents
data room = mut [1:u64, 2, 3]

func at(i: u32) -> *mut u128 => ((&room[0]) as u32 + i * 8) as *mut u128

test "a place that overlaps the one it is read from" {
  let (low, high) = (at(0), at(1))
  high.* = low.*
  assert room[0] == 1 && room[1] == 1 && room[2] == 2
  low.* = high.*
  assert room[0] == 1 && room[1] == 2 && room[2] == 2
}
```

## In generics

A wide integer is of the classes `ord` and `eq`, and of no class that has arithmetic, since it has no division.

```ents
func largest(comptime T: ord, xs: []T, least: T) -> T {
  let most = least
  for x in xs { if most < x { most = x } }
  return most
}

test "a type parameter is a wide integer" {
  assert largest(u256, &[3, 1:u256 << 255, 9], 0) == 1:u256 << 255
  assert largest(&[3:u128, 7, 5], 1) == 7
}
```

```ents
func twice(comptime T: int, x: T) -> T => x + x
func f(x: u128) -> u128 => twice(x)
```

```errors
'twice' needs T: int, and u128 is not int
```

A number that a generic is given may be wide: as a value, a length, a bound, a shift count, and where a length of an argument gives it. What is known of it at the declaration is known as of a narrow one.

```ents
def order = (1:u256 << 255) - 19

func clamp(comptime n: u128, x: u128) -> u128#n {
  return 0 when x >= n
  return x
}
func rest(comptime n: u256, x: u256#n) -> u256 => n - 1 - x
func masked(comptime n: u128, x: u128) -> u128#(n + 1) => x & n
func shifted(comptime n: u128, x: u256) -> u256 => x << n
func sum(comptime n: u128, p: *[n]u8) -> u32 {
  let s: u32 = 0
  for x in p { s += x }
  return s
}
func at(comptime n: u128, p: *[n]u8, x: u32) -> u8 => if x < n { p[x] } else { 99 }

func Limbs(comptime n: u128) -> type => (v: [n]u64, top: u128#(n + 1))
func Mod(comptime m: u256) -> type => brand u256#m
func last(comptime m: u256, x: u256) -> Mod(m) => min(x, m - 1) as Mod(m)
func top(comptime n: u128, p: *Limbs(n)) -> u128#(n + 1) => p.top

test "a value and a bound" {
  let a: u64 = clamp(0x10000000000000000, 0xFFFFFFFFFFFFFFFF)
  assert a == 0xFFFFFFFFFFFFFFFF && clamp(0x10000000000000000, 0x10000000000000000) == 0
  let b: u8 = masked(255, 0x1FF)
  assert b == 255 && masked(1:u128 << 64, 0x1FFFFFFFFFFFFFFFF) == 1:u128 << 64
  assert shifted(200, 3) >> 200 == 3
}
test "a length, which an argument has" {
  assert rest(order, 7) == order - 8
  assert sum(&[1, 2, 3]) == 6 && sum(4, &[1, 2, 3, 4]) == 10
  assert at(&[5, 6], 1) == 6 && at(&[5, 6], 2) == 99
}
test "in a generic type" {
  let n: Mod(order) = last(order, 1:u256 << 255)
  assert n as u256 == order - 1
  let p: *Limbs(2) = &(v: [7, 8], top: 2)
  assert top(p) == 2 && p.v[1] == 8 && sizeof(Limbs(2)) == 32
}
```

```ents
func first(comptime n: u128) -> u32 {
  let p = 64 as *[n]u8
  return p.len
}
func low(comptime n: u256, x: u256) -> u256#(n + 1) => x & n
func above(comptime n: u256, x: u256) -> u256#n => x & n
func upto(comptime n: u128, x: u128) -> u128#n {
  return 0 when x > n
  return x
}
func next(comptime n: u128) -> u128 => n + 1
func shifted(comptime n: u128, x: u256) -> u256 => x << n
func past(comptime n: u128, x: u256) -> u256 => x << (n + 256)

func f(x: u256) -> u32 {
  first(0x10000000000000000)
  next(0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF)
  next(0x100000000000000000000000000000000)
  shifted(256, x)
  return low(0x100000001, x)
}
```

```errors
cannot assign u256#(n + 1) to u256#n
cannot assign u128#(n + 1) to u128#n
shift count is at least 256 for every number it can be given, which is not below the width of u256, 256 bits
argument 1: cannot assign int(340282366920938463463374607431768211456) to u128
cannot assign u256#4294967298 to u32
array length 18446744073709551616 is too large: an array has at most 4294967295 elements, in first(n = 18446744073709551616)
340282366920938463463374607431768211456 does not fit u128: a constant does not wrap, in next(n = 340282366920938463463374607431768211455)
shift count 256 is not below the width of u256, 256 bits, in shifted(n = 256)
```

## Ranged

A bound of any size is a type's, and a cast to one is tested in a test build over every limb.

```ents
def order = 0xFFFFFFFF00000001000000000000000000000000FFFFFFFFFFFFFFFFFFFFFFFF
type Scalar = u256#order

func low(x: Scalar) -> u64 => x to u64
func wrapped(x: u256) -> Scalar => if x < order { x } else { 0 }

test "a number below the bound" {
  assert low(wrapped(5)) == 5 && low(wrapped(order)) == 0
  assert low(wrapped(order - 1)) == 0xFFFFFFFFFFFFFFFE
}
```

A number whose range a narrower type holds is given to that type as it is, in a pattern too.

```ents
type Small = u256#1000
enum Found { Nothing, At(u16, u64) }
type Row = (a: u32, b: u64, c: Small)
data rows = [Row(5, 7, 999)]
global last: u16 = 0

func parts(x: Small) -> (Small, u8, Small) => (x, 3, x)
func swap(x: Small) -> (u16, u128) {
  let a: u16 = 0
  let b: u128 = 0
  (a, _, b) = parts(x)
  return (a, b)
}
func of_row() -> u32 {
  let small: u16 = 0
  (_, last, small) = (1:u8, rows[0].c, rows[0].c)
  return small + last
}
func kept(x: Small, xs: []u32#1000) -> u32#1000 => xs[3] ?? x

test "the lowest limbs are taken" {
  let (a, b) = swap(999)
  assert a == 999 && b == 999
  assert of_row() == 1998 && last == 999
  assert kept(7, &[1, 2]) == 7 && kept(7, &[1, 2, 3, 4]) == 4
  if let At(n, _) = At(rows[0].c, 1) { assert n == 999 } else { assert false }
}
```

And a wide variable that was given a narrower number has its range, as a `u64` has.

```ents known-bug=#964
func pick(xs: *[256]u8, b: u8) -> u8 {
  let wide: u128 = b
  let copy = wide
  let t = (copy, 1:u32)
  let i: u16 = copy
  let j: u32 = t.0
  return xs[i] + xs[j]
}
```

```ents
func f(x: u256) -> u256#100 => x
func g() -> u128#100 => 100
```

```errors
cannot assign u256 to u256#100
cannot assign int(100) to u128#100
```

## From and to the host

An `i64` for each limb. Built with `--check-host`, a ranged one is compared over all of them where it comes in.

```ents check-host
export func half(x: u128#340282366920938463463374607431768211455) -> u128 => x >> 1
```

```wat
(export "half" (func $half%entry))
```

<!-- spec:end -->
