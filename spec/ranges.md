# Ranges

Ranged integers and what proves an index, a range and a narrower type, with the errors they give (reference 2.2). The page is one compile region: a module with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## A range from an operator

A value of an unsigned type that an operator keeps below a bound has the bound in its type: a mask, a remainder, a shift to the right, a division, a sum or a product of ranged values that cannot wrap, and a constant minus a value. A range fits every integer type that holds all of it, and no mask is written for it.

```ents
func a(x: u32) -> u8 => x & 255
func b(x: u32) -> u8 => x & 256
func c(x: u64) -> u8 => x & 15
func d(x: u32, y: u32#16) -> u8#16 => x & y
```

```errors
cannot assign u32#257 to u8
cannot assign u32 to u8#16
```

```ents
func a(x: u32) -> u8 => x % 256
func b(x: u32) -> u8 => x % 257
func c(x: u32, n: u32#13) -> u8#12 => x % n
func d(x: i32) -> u8 => x % 12
```

```errors
cannot assign u32#257 to u8
cannot assign i32 to u8
```

```ents
func a(x: u32) -> u8 => x >> 24
func b(x: u32) -> u8 => x >> 23
func c(x: u32) -> u16 => x / 65536
func d(x: u32) -> u16 => x / 65535
func e(x: u64) -> u32 => x >> 32
func f(x: u32#100) -> u8#50 => x / 2
func g(x: u32#100) -> u8#50 => x >> 1
```

```errors
cannot assign u32#512 to u8
cannot assign u32#65538 to u16
```

```ents
func a(x: u32#10, y: u32#10) -> u8#19 => x + y
func b(x: u32#10, y: u32#10) -> u8#18 => x + y
func c(x: u32#10, y: u32#10) -> u8#82 => x * y
func d(x: u32#10, y: u32#10) -> u8#81 => x * y
func e(x: u8#200, y: u8#200) -> u8 => x + y
func f(x: u32#65536, y: u32#65537) -> u64 => x * y
```

```errors
cannot assign u32#19 to u8#18
cannot assign u32#82 to u8#81
```

```ents
func a(x: u32#10) -> u8#16 => 15 - x
func b(x: u32) -> u8 => 15 - x
func c(x: u32#10) -> u8#10 => 9 - x
func d(x: u32#10) -> u8#9 => 9 - x
```

```errors
cannot assign u32 to u8
cannot assign u32#10 to u8#9
```

## A cast to a range

`x as u32#N` is the cast to `u32`, with the promise that the value is below `N`. A constant outside the range is an error, and what the cast to the plain type refuses is refused with the type as it is written.

```ents
func a(x: u32) -> u32#16 => x as u32#16
func b(x: u32) -> u8 => x as u32#256
func c() -> u32#16 => 16 as u32#16
func d() -> u32#16 => 15 as u32#16
func e(x: u64) -> u8#4 => (x as u32#4)
```

```errors
cannot cast 16 to u32#16: it is 16, not below 16
x as u32#4 on a u64 drops its high 32 bits: write x to u32#4
```

```ents
func a(x: u64) -> u8#4 => (x as u32#4)
func b(x: f32) -> u32#4 => x as u32#4
func c(x: f64) -> u32#4 => x to u32#4
func d(x: i64) -> u32#4 => x to u32#4
func e(x: u32) -> u8#4 => x as u8#4
func f(x: bool) -> u8#2 => x as u8#2
func g(p: *u8) -> u32#9 => p as u32#9
func h(x: f32) -> u32#9 => x asbits u32#9
func i(x: (u8, u8)) -> u32#9 => x as u32#9
func j(x: u32) -> u8#9 => x to u8#9
```

```errors
x as u32#4 on a u64 drops its high 32 bits: write x to u32#4
x as u32#4 on an f32 changes the kind of number: write x to u32#4
cannot cast (u8, u8) to u32#9
```

```ents
func a(x: (u8, u8)) -> u32#9 => x to u32#9
func b(x: [2]u8) -> u32#9 => x as u32#9
func c(x: []u8) -> u32#9 => x as u32#9
func d(x: (u8, u8)) -> u32#9 => x asbits u32#9
func e(x: (u8, u8)) -> u32#9 => x within u32#9
func f(x: u32) -> u32#9 => x within u32#9
func g(x: f32) -> u8#9 => x within u8#9
```

```errors
cannot cast (u8, u8) to u32#9
cannot cast [2]u8 to u32#9
cannot cast []u8 to u32#9
cannot cast (u8, u8) to u32#9 with asbits: asbits needs a float and an integer of the same width
x within u32#9 on a (u8, u8) is invalid: within takes a float to i32, u32, i64 or u64
x within u32#9 on a u32 is invalid: within takes a float to i32, u32, i64 or u64
x within u8#9 on an f32 has no wasm instruction: saturate to u32, then to u8#9's range, min(x within u32, 8) as u8#9
```

```ents
func a(x: (u8, u8)) -> u32 => x to u32
func b(x: u32) -> (u8, u8) => x to (u8, u8)
func c(x: (u8, u8)) -> *u8 => x to *u8
func d(x: []u8) -> u32 => x to u32
func e(x: [2]u8) -> [2]u8 => x to [2]u8
func f(x: (u8, u8)) -> (u8, u8) => x to (u8, u8)
```

```errors
cannot cast (u8, u8) to u32
the target of 'to' must be a number or pointer type, got (u8, u8)
cannot cast (u8, u8) to *u8
cannot cast []u8 to u32
the target of 'to' must be a number or pointer type, got [2]u8
the target of 'to' must be a number or pointer type, got (u8, u8)
```

## Values that join, and constants

The branches of an `if`, the elements of an array and the operands of `max` keep the largest of their bounds, and `min` the smallest. Each element keeps its own, so the one that does not fit is the one refused. A constant of an unsigned type is its number.

```ents
func a(c: bool, x: u32#10, y: u32#20) -> u8#20 => if c { x } else { y }
func b(c: bool, x: u32#10, y: u32#20) -> u8#19 => if c { x } else { y }
func c(x: u32#10, y: u32#20) -> u8#20 => max(x, y)
func d(x: u32#10, y: u32#20) -> u8#10 => min(x, y)
func e(x: u32, y: u32#20) -> u8#20 => min(x, y)
```

```errors
cannot assign u32#20 to u8#19
```

```ents
func a() -> u8 => 255:u32
func b() -> u8 => 256:u32
func c() -> i8 => 127:u32
func d() -> i8 => 128:u32
func e() -> u32#4 => 3
func f() -> u32#4 => 4
```

```errors
cannot assign u32 to u8: 256 does not fit
cannot assign u32 to i8: 128 does not fit
cannot assign int(4) to u32#4
```

```ents
data squares = [0:u32, 1, 4, 9, 16, 25, 36, 49]
data steps: []u32#4 = [3, 1]

func pair(x: u32, b: u8) -> [2]u8 => [x & 15, b]            // a u32#16 and a u8: u32#256
func top(x: u32) -> [2]u8 => [x & 15, 255]                  // so are these
func both(w: u64#9, j: u32) -> [2]u32 => [w, j]             // u64#4294967296
func digit(x: u32, c: bool) -> u8 => if c { x & 15 } else { 255 }
func least(x: u32) -> u8 => max(x & 15, 10)                 // a u32#16
func step(i: u32) -> u8 => steps[i] ?? 9                    // a u32#10
func table(x: u32, c: bool) -> u32 => squares[if c { x & 3 } else { 7 }]
func fields(c: bool, x: u32) -> (u8, u32) => if c { (x & 15, x) } else { (200, 1) }

test "values that join keep the larger of their bounds" {
  assert pair(0x1F, 200)[0] == 15 && pair(0, 200)[1] == 200
  assert top(0x25)[0] == 5 && top(0)[1] == 255
  assert both(8, 4294967295)[0] == 8 && both(8, 4294967295)[1] == 4294967295
  assert digit(0x1F, true) == 15 && digit(0, false) == 255
  assert least(3) == 10 && least(12) == 12
  assert step(0) == 3 && step(5) == 9
  assert table(6, true) == 4 && table(0, false) == 49
  assert fields(true, 0x1F).0 == 15 && fields(false, 0).0 == 200
}
```

```ents
test "a variable of a join is plain once it is assigned" {
  let x: u32 = 1000
  let k = if x > 5 { x & 15 } else { 255 }
  let byte: u8 = k
  assert byte == 8
  k = x
  assert k == 1000
}
```

```ents
func both(w: u64#9, j: u32) -> [2]u32 => [w, j]
```

```ents
func bytes(a: u8, b: u32#9) -> [2]u8 => [a, b]
```

```ents
func pair(a: u8, b: u32#9) -> (u8, u8) => (a, b)
```

```ents
func pick(c: bool, a: u8, b: u32#9) -> u8 => if c { a } else { b }
```

```ents
func three(a: u16, b: u32#300, c: u8) -> [3]u16 => [a, b, c]
```

```ents
func wide(w: u64#9, p: u64) -> [2]u32 => [w, p]
```

```errors
cannot assign u64 to u32
```

```ents
func neither(x: u32) -> [2]u8 => [x & 15, x]
```

```errors
cannot assign u32 to u8
```

```ents
func three(a: u16, b: u32#300, c: u8) -> [3]u8 => [c, b, a]
```

```errors
cannot assign u32#300 to u8
```

## Where a range is kept

A struct keeps the ranges its fields are declared with. A variable whose `let` writes no type has the plain type, and holds the range of its value up to its first assignment. A narrow unsigned type is the range of its values, and a signed value has none.

```ents
type Cell = (row: u32#8, col: u32#8)
data board = mut [0:u8; 64]
func at(c: Cell) -> u8 => board[c.row * 8 + c.col]
func bad(c: Cell) -> u8 => board[c.row * 9 + c.col]
func of(x: u32, y: u32) -> Cell => (x & 7, y & 7)
func not(x: u32, y: u32) -> Cell => (x & 7, y)
```

```errors
index type u32#71 may exceed *mut [64]u8 bounds (max index 70 >= 64) — narrow the index range to fit, or use '??'
cannot assign u32 to u32#8
```

```ents
func a(x: u32) -> u8 {
  let m = x & 15
  return m
}
func b(x: u32) -> u8 {
  let m = x & 15
  m += 1
  return m
}
func c(x: u32) -> u8 {
  let m: u32#16 = x & 15
  m = x & 7
  return m
}
func d(x: u32) -> u8 {
  let m: u32#16 = x & 15
  m = x & 31
  return m
}
```

```errors
cannot assign u32 to u8
cannot assign u32#32 to u32#16
```

```ents
data t = mut [0:u8; 256]
data s = mut [0:u8; 255]
func a(i: u8) -> u8 => t[i]
func b(i: u8) -> u8 => s[i]
func c(i: u16) -> u8 => t[i >> 8]
func d(i: i8) -> u8 => t[i]
```

```errors
runtime index on *mut [255]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data t = mut [0:u8; 16]
func a(i: i32) -> u8 => t[i & 15]
func b(i: i32) -> u8 {
  assert i >= 0 && i < 16
  return t[i]
}
func c(i: i32) -> u8 {
  let k = i as u32
  assert k < 16
  return t[k]
}
```

```errors
runtime index on *mut [16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow 'i', of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let at = i as u32), and compare that with a u32
```

## A comparison narrows a variable

Where a comparison of an unsigned variable with a number holds, the variable is below what the comparison says: in the branch of an `if`, after an `assert`, after a branch that leaves. The comparison may be written either way round.

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u8 { if x < 12 { return buf[x] } return 0 }
func b(x: u32) -> u8 { if x <= 11 { return buf[x] } return 0 }
func c(x: u32) -> u8 { if 12 > x { return buf[x] } return 0 }
func d(x: u32) -> u8 { if 11 >= x { return buf[x] } return 0 }
func e(x: u32) -> u8 { if x == 3 { return buf[x] } return 0 }
func f(x: u32) -> u8 { if x >= 12 { return 0 } return buf[x] }
func g(x: u32) -> u8 { if x > 11 { return 0 } return buf[x] }
func h(x: u32) -> u8 { if x != 3 { return 0 } return buf[x] }
func i(x: u32) -> u8 { if 3 == x { return buf[x] } return 0 }
func j(x: u32) -> u8 { if 12 <= x { return 0 } return buf[x] }
test "t" { assert a(1) + b(2) + c(3) + d(4) + e(3) + f(5) + g(6) + h(3) + i(3) + j(7) == 0 }
```

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u8 { if x < 13 { return buf[x] } return 0 }
```

```errors
index type u32#13 may exceed *mut [12]u8 bounds (max index 12 >= 12) — narrow the index range to fit, or use '??'
```

```ents
data buf = mut [0:u8; 12]
func b(x: u32) -> u8 { if x <= 12 { return buf[x] } return 0 }
```

```errors
index type u32#13 may exceed *mut [12]u8 bounds (max index 12 >= 12) — narrow the index range to fit, or use '??'
```

```ents
data buf = mut [0:u8; 12]
func c(x: u32) -> u8 { if x >= 12 { return buf[x] } return 0 }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func d(x: u32) -> u8 { if x != 3 { return buf[x] } return 0 }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func e(x: u32) -> u8 { if x < 12 { return 0 } return buf[x] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func f(x: u32) -> u8 { if x == 3 { return 0 } return buf[x] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a(i: u32) -> u8 {
  if i >= 12 { return 0 }
  return buf[i]
}
func b(i: u32) -> u8 {
  return 0 when i >= 12
  return buf[i]
}
func c(i: u32) -> u8 {
  if i >= 12 { i = 0 }
  return buf[i]
}
func d(i: u32) -> u8 {
  if i >= 12 { i = 12 }
  return buf[i]
}
func e(i: u32) -> u8 {
  loop {
    break when i < 12
    i -= 12
  }
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a(i: u64) -> u8 {
  assert i < 12
  return buf[i]
}
func b(i: u64) -> u8 => buf[i]
func c(i: u16) -> u8 {
  assert i < 12
  return buf[i]
}
func d(i: u64) -> u32 {
  assert i < 4294967296
  return i
}
func e(i: u64) -> u32 {
  assert i <= 4294967296
  return i
}
```

```errors
an index must be an integer of at most 32 bits, not u64#12
an index must be an integer of at most 32 bits, not u64
cannot assign u64#4294967297 to u32
```

## What a `let` holds

A variable holds the range of the value its `let` gave it, up to its first assignment. Two variables of one value are one value: what is said of one is known of the other, until one of them is assigned.

```ents
data buf = mut [0:u8; 16]
func a(x: u32) -> u8 {
  let k = x & 15
  let r = buf[k]
  k = x
  return r + buf[k]
}
```

```errors
runtime index on *mut [16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'k' ends its initial range, u32#16: a let with that range in its type keeps it, and is assigned only values in it
```

```ents
data buf = mut [0:u8; 16]
func b(x: u32) -> u8 {
  let k = x & 15
  k &= 7
  return buf[k]
}
```

```errors
runtime index on *mut [16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'k' ends its initial range, u32#16: a let with that range in its type keeps it, and is assigned only values in it
```

```ents
data buf = mut [0:u8; 16]
func c(x: u32) -> u8 {
  let k: u32 = x & 15
  return buf[k]
}
```

```ents
data buf = mut [0:u8; 16]
func d(x: u32) -> u8 {
  let k: u32#16 = x & 15
  k = x
  return buf[k]
}
```

```errors
cannot assign u32 to u32#16
```

```ents
data buf = mut [0:u8; 16]
func e(x: u32) -> u8 {
  let k: u32#16 = x & 15
  k += 1
  k &= 7
  k >>= 1
  k %= 4
  return buf[k]
}
```

```errors
cannot assign u32#17 to u32#16 (the result of '+=')
```

```ents
data buf = mut [0:u8; 12]
func a(n: u32) -> u8 {
  let m = n
  assert m < 12
  return buf[n]
}
func b(n: u32) -> u8 {
  let m = n
  assert m < 12
  n += 1
  return buf[m]
}
func c(n: u32) -> u8 {
  let m = n
  assert m < 12
  m += 1
  return buf[m]
}
func d(n: u32) -> u8 {
  let m = n + 1
  assert m < 12
  return buf[n]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'm' and '12' were compared, but 'm' is assigned on line 16: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## After an `if`

After an `if`, what every branch that ends knows is known: the wider of their ranges. What was said inside a block ends with the block.

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u8 {
  if x < 12 { buf[x] += 1 } else { return 0 }
  return buf[x]
}
```

```ents
data buf = mut [0:u8; 12]
func b(x: u32) -> u8 {
  if x < 4 { buf[x] += 1 } elif x < 8 { buf[x] += 2 } else { return 0 }
  let k: u32#8 = x
  return buf[x]
}
```

```ents
data buf = mut [0:u8; 12]
func c(x: u32) -> u8 {
  if x < 4 { buf[x] += 1 } elif x < 8 { buf[x] += 2 }
  return buf[x]
}
func d(x: u32, c: bool) -> u8 {
  assert x < 12
  if c { x += 20 } else { return buf[x] }
  return buf[x]
}
func e(x: u32, c: bool) -> u8 {
  assert x < 12
  if c { x += 100 return 0 }
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 8: compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func a(i: u32, c: bool) -> u8 { if c { assert i < 12 } else { assert i < 13 }  return buf[i] }
func b(i: u32, c: bool) -> u8 { if c { return 0 when i >= 12 }  return buf[i] }
func c(i: u32, j: u32, c: bool) -> u8 { let k = if c { i & 7 } else { j }  return buf[k] }
func d(i: u32, j: u32, c: bool) -> u8 { let k = i & 7  if c { k = j }  return buf[k] }
func e(i: u32, c: bool) -> u8 { let k = i & 7  if c { k = i & 3 } else { k = i & 15 }  return buf[k] }
func f(i: u32, c: bool) -> u8 { let k: u32 = 0  if c { k = i & 3 } else { k = i & 7 }  return buf[k] }
func g(i: u32, c: bool) -> u8 { if i < 4 { } elif i < 8 { } else { return 0 }  return buf[i] }
func h(i: u32, c: bool) -> u8 { if i < 4 { } elif i < 80 { } else { return 0 }  return buf[i] }
func k(s: []u8, t: []u8, i: u32, c: bool) -> u8 { assert i < s.len && i < t.len  let u = if c { s } else { t }  return u[i] }
func m(s: []u8, t: []u8, i: u32, c: bool) -> u8 { assert i < s.len && i < t.len  if c { s = t }  return s[i] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'k' ends its initial range, u32#8: a let with that range in its type keeps it, and is assigned only values in it
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'k' ends its initial range, u32#8: a let with that range in its type keeps it, and is assigned only values in it
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#80 may exceed *mut [12]u8 bounds (max index 79 >= 12) — narrow the index range to fit, or use '??'
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but 's.len' is assigned on line 11: compare them again before this index
```

## `&&`, `||` and `!`

`a && b` says both where it holds, and `a || b` says neither holds where it does not. The other side of each says nothing.

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> bool => x < 12 && buf[x] == 0
```

```ents
data buf = mut [0:u8; 12]
func b(x: u32) -> bool => x >= 12 || buf[x] == 0
```

```ents
data buf = mut [0:u8; 12]
func c(x: u32, y: u32) -> u8 {
  if !(x >= 12 || y >= 12) { return buf[x] + buf[y] }
  return 0
}
```

```ents
data buf = mut [0:u8; 12]
func d(x: u32, y: u32) -> u8 {
  if !(x < 12 && y < 12) { return 0 }
  return buf[x] + buf[y]
}
```

```ents
data buf = mut [0:u8; 12]
func e(x: u32, y: u32) -> u8 {
  if x < 4 || y < 4 { return buf[x] }
  return 0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func f(x: u32) -> bool => x < 12 || buf[x] == 0
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func g(x: u32) -> bool => x >= 12 && buf[x] == 0
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func h(n: u32, x: u32) -> u8 {
  return 0 when n > 10 || x >= n
  let k: u32#10 = x
  let m: u32#11 = n
  return buf[x]
}
```

```ents
data buf = mut [0:u8; 12]
func i(n: u32, x: u32) -> u8 {
  if x < n && n <= 10 { return buf[x] }
  return 0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u8 { if x < 12 || x == 5 { return buf[x] }  return 0 }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func b(x: u32) -> u8 { if x < 12 || x < 12 { return buf[x] }  return 0 }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func c(x: u32, y: u32) -> u8 { if !(x < 12 && y < 12) { return 0 }  return buf[x] + buf[y] }
func e(x: u32, c: bool) -> u8 {
  if c { return 0 when x >= 4 } else { return 0 when x >= 8 }
  let k: u32#8 = x
  return buf[x]
}
func f(x: u32, c: bool) -> u8 {
  if c { x = buf[0] as u32  assert x < 4 } else { x = buf[1] as u32  assert x < 8 }
  let k: u32#8 = x
  return buf[x]
}
func g(x: u32, c: bool) -> u8 {
  let y = x
  if c { y = buf[0] as u32  assert y < 4 } else { assert y < 8 }
  return buf[y]
}
```

```errors
cannot assign u32 to u32#8
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u32#8
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func d(x: u32, y: u32) -> u8 { if !(x >= 12 && y >= 12) { return buf[x] }  return 0 }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## Loops

A `for i in n` knows `i < n` in its body, with `n` as it was where the loop started. A `while` knows its condition in its body. A variable that the body of a loop assigns is not known in the loop by what was said before it.

```ents
data buf = mut [0:u8; 12]
func a(x: u32) {
  return when x >= 12
  loop { buf[x] = 1  x += 1 }
}
```

```errors
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i]). 'x' and '12' were compared, but the loop on line 4 assigns 'x': compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func b(m: u32, k: u32) {
  loop { m += k  break when m >= 12  buf[m] = 1 }
}
func c(i: u32) {
  loop { break when i >= buf.len  buf[i] = 1  i += 1 }
}
func d(i: u32) {
  while i < 12 { buf[i] = 0  i += 1 }
}
func e(i: u32) {
  while i < 12 { i += 1  buf[i] = 0 }
}
func f(x: u32, c: bool) -> u8 {
  assert x < 12
  loop { if c { x += 100  return 0 }  break when buf[x] == 0 }
  return buf[x]
}
func g(x: u32, c: bool) -> u8 {
  assert x < 12
  loop { if c { x += 100  continue }  break when buf[x] == 0 }
  return buf[x]
}
func h(x: u32, c: bool) -> u8 {
  assert x < 12
  loop { if c { x += 100  break }  buf[x] = 0 }
  return buf[x]
}
func i(x: u32) -> u8 {
  assert x < 12
  for k in 4 { buf[x] = 0 }
  for k in 4 { buf[x] = 0  x = k }
  return 0
}
func j(i: u32) -> u8 {
  while i < 12 { break when buf[i] == 3  i += 1 }
  return buf[i]
}
func k(i: u32) -> u8 {
  while i >= 12 { i -= 1 }
  return buf[i]
}
```

```errors
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i]). 'i' and '12' were compared, but 'i' is assigned on line 12: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 21 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 21 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 26: compare them again before this index
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i]). 'x' and '12' were compared, but the loop on line 32 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a(i: u32) -> u8 {
  assert i < 12
  loop { break when buf[i] == 0  i += 1 }
  return 0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 4 assigns 'i': compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func b(i: u32) -> u8 {
  assert i < 12
  let total: u8 = 0
  for k in 3 { total += buf[i]  continue when k == 1  i = 50 }
  return total
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 5 assigns 'i': compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func c(i: u32, n: u32) -> u8 {
  assert i < 12
  do outer {
    loop { break outer when n == 0  i = 50  break }
    return buf[i]
  }
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 5 assigns 'i': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 5 assigns 'i': compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func d(i: u32, n: u32) -> u8 {
  assert i < 12
  while n > 0 { n -= 1  if n == 3 { i = 40  continue }  return buf[i] }
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 4 assigns 'i': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 4 assigns 'i': compare them again before this index
```

```ents
func e(s: []u8) -> u32 {
  let i: u32 = 0
  let total: u32 = 0
  while i < s.len { total += s[i]  i += 2  total += s[i] }
  return total
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but 'i' is assigned on line 4: compare them again before this index
```

```ents
func f(s: []u8) -> u32 {
  let total: u32 = 0
  for i in s.len { total += s[i + 1] + s[i - 1] }
  return total
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func g(s: []u8) -> u32 {
  let total: u32 = 0
  for i in s.len { let j = i + 1  return 0 when j >= s.len  total += s[j] }
  return total
}
```

```ents
data buf = mut [0:u8; 12]
func h(n: u32#13) -> u8 {
  let total: u8 = 0
  for i in n { total += buf[i] }
  for i in n { total += buf[n] }
  return total
}
```

```errors
index type u32#13 may exceed *mut [12]u8 bounds (max index 12 >= 12) — narrow the index range to fit, or use '??'
```

```ents
data buf = mut [0:u8; 12]
func a() -> u32 {
  let total = 0:u32
  for i in 12 { total += buf[i] }
  return total
}
func b(n: u32) -> u32 {
  assert n <= 12
  let total = 0:u32
  for i in n { total += buf[i] }
  return total
}
func c(s: []u8) -> u32 {
  let total = 0:u32
  for i in s.len { total += s[i] }
  return total
}
func d(s: []u8) -> u32 {
  let total = 0:u32
  for i in s.len - 1 { total += s[i + 1] }
  return total
}
func e(s: []u8) -> u32 {
  let total = 0:u32
  assert s.len > 0
  for i in s.len - 1 { total += s[i + 1] }
  return total
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a() -> u32 {
  let i = 0:u32
  let total = 0:u32
  while i < 12 {
    total += buf[i]
    i += 1
  }
  return total
}
func b() -> u32 {
  let i = 0:u32
  let total = 0:u32
  while i < 12 {
    i += 1
    total += buf[i]
  }
  return total
}
func c(s: []u8) -> u32 {
  let i = 0:u32
  while i < s.len && s[i] != 0 { i += 1 }
  return i
}
func d(s: []u8) -> u32 {
  let i = 0:u32
  while s[i] != 0 && i < s.len { i += 1 }
  return i
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but 'i' is assigned on line 15: compare them again before this index
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## Two values

A comparison of two values says which is below which: an index below the length of a slice, the bounds of a range in order and within the length.

```ents
func a(s: []u8, i: u32) -> u8 { assert i < s.len  return s[i] }
func b(s: []u8, i: u32) -> u8 { assert i <= s.len  return s[i] }
func c(s: []u8, i: u32) -> u8 { return 0 when i >= s.len  return s[i] }
func d(s: []u8, t: []u8, i: u32) -> u8 { assert i < s.len && s.len == t.len  return t[i] }
func e(s: []u8, t: []u8, i: u32) -> u8 { assert i < s.len && s.len == t.len  return t[..s.len][i] }
func i(s: []u8, a: u32, b: u32, c: u32) -> u8 { assert a <= b && b <= c && c < s.len  return s[a] }
func j(s: []u8, a: u32) -> u8 { assert a <= 8 && 8 < s.len  return s[a] }
func q(s: []u8, i: u32) -> u8 { assert i <= 1000 && i + 1 < s.len  return s[i] }
func r(s: []u8, i: u32) -> u8 { assert i != 0 && i <= s.len  return s[i - 1] }
func t(s: []u8, i: u32) -> u8 { assert i >= 1 && i <= s.len  return s[i - 1] }
func u(s: []u8, i: u32, j: u32) -> u8 { assert j < i && i <= s.len  return s[i - 1] }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func f(s: []u8, from: u32, end: u32) -> []u8 { assert from <= end && end <= s.len  return s[from..end] }
```

```ents
func k(s: []u8) -> u8 { assert s.len > 0  return s[s.len - 1] }
```

```ents
func l(s: []u8, n: u32) -> u8 { assert n > 0 && n <= s.len  return s[n - 1] }
func m(s: []u8, n: u32) -> u8 { assert n > 0 && n <= s.len  return s[n - 2] }
func n(s: []u8, at: u32) -> []u8 { assert at <= 1000 && at + 4 <= s.len  return s[at..at + 4] }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func p(s: []u8, at: u32) -> []u8 { assert at <= at + 4 && at + 4 <= s.len  return s[at..at + 4] }
```

```ents
func a(s: []u8, i: u32) -> u8 {
  assert i < s.len
  return s[i]
}
func b(s: []u8, i: u32) -> u8 {
  assert i <= s.len
  return s[i]
}
func c(s: []u8) -> u8 {
  assert s.len > 0
  return s[s.len - 1]
}
func d(s: []u8) -> u8 => s[s.len - 1]
func e(s: []u8, t: []u8, i: u32) -> u8 {
  assert i < s.len
  return t[i]
}
func f(s: []u8, t: []u8, i: u32) -> u8 {
  assert i < s.len && s.len <= t.len
  return t[i]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## Sums and differences

A sum is known where it cannot wrap: each part and the whole stay below the values of the type, by what is known of the parts. A difference is known where its right side is known to be at most its left.

```ents
data buf = [0:u8; 16]
func a(i: u32#16, j: u32) -> u8 { assert j <= i  return buf[i - j] }
```

```ents
data buf = [0:u8; 16]
func b(i: u32#16, j: u32) -> u8 { return buf[i - j] }
```

```errors
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = [0:u8; 16]
func c(i: u32#16) -> u8 { return buf[i - 1] }
```

```errors
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = [0:u8; 16]
func d(i: u32#16) -> u8 { assert i > 0  return buf[i - 1] }
```

```ents
data buf = [0:u8; 16]
func e(i: u32#16) -> u8 { assert i >= 2  return buf[i - 2] }
```

```ents
data buf = [0:u8; 16]
func f(i: u32) -> u8 { assert i > 0 && i <= 16  return buf[i - 1] }
```

```ents
data buf = [0:u8; 16]
func g(len: u32#17) -> u8 { assert len > 0  return buf[len - 1] }
```

```ents
data buf = [0:u8; 16]
func h(at: u32#13) -> []u8 { return buf[at..at + 4] }
```

```ents
func letter(u: u32) -> u8 { let x = u % 36  return 0x41 + x - 10 }
```

```errors
cannot assign u32 to u8: a range bounds a value from above only, so '-' drops it; write the constant part first, 0x37 + x
```

```ents
func m(u: u32) -> u8 { let x = u % 36  return 0x37 + x }
```

```ents
data buf = mut [0:u8; 12]
func a(i: u32) -> u8 {
  assert i + 1 < 12
  return buf[i]
}
func b(i: u32) -> u8 {
  assert i < 11
  return buf[i + 1]
}
func c(i: u32) -> u8 {
  assert i + 1 < 12
  return buf[i + 1]
}
func d(i: u32, j: u32) -> u8 {
  assert i + j < 12
  return buf[i]
}
func e(i: u32, j: u32) -> u8 {
  assert i < 6 && j < 6
  return buf[i + j]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a(i: u32) -> u8 {
  assert i < 12
  return buf[i - 1]
}
func b(i: u32) -> u8 {
  assert i > 0 && i < 12
  return buf[i - 1]
}
func c(i: u32, j: u32) -> u8 {
  assert j <= i && i < 12
  return buf[i - j]
}
func d(i: u32, j: u32) -> u8 {
  assert i < 12
  return buf[i - j]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func a(s: []u8, i: u32) -> u8 { assert i + 1 < s.len  return s[i + 1] }
```

```ents
func b(s: []u8, i: u32) -> u8 { assert i + 1 < s.len  return s[1 + i] }
```

```ents
func c(s: []u8, i: u32) -> u8 { assert i + 1 < s.len  return s[i] }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func d(s: []u8, i: u32, j: u32) -> u8 { assert i + j < s.len  return s[j + i] }
```

```ents
func e(s: []u8, i: u32) -> u8 { assert i * 2 < s.len  return s[i + i] }
```

```ents
func f(s: []u8, i: u32) -> u8 { assert i * 2 < s.len  return s[i * 2] + s[i << 1] }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func g(s: []u8, i: u32) -> u8 { let n = s.len  assert i < n  return s[i] }
func h(s: []u8, i: u32) -> u8 { let n = s.len - 1  assert i < n  return s[i] }
func k(s: []u8, i: u32) -> u8 { let n = s.len - 1  assert i <= n  return s[i] }
func n(s: []u8, i: u8) -> u8 { assert i + 1 < s.len  return s[i + 1] }
func u(i: u32) -> u8 { let k = i  assert k < 12  return buf[i] }
func v(i: u32) -> u8 { let k = i  assert i < 12  return buf[k] }
func w(i: u32) -> u8 { let k = i + 1  assert k < 12  return buf[i + 1] + buf[k] }
func x(i: u32) -> u8 { let k = i + 1  assert k < 12  return buf[i] }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func m(s: []u8, i: u8) -> u8 { assert i < s.len  return s[i] }
```

```ents
data buf = mut [0:u8; 12]
func o(s: []u8, i: u64) -> u8 { assert i < 12  return buf[i as u32] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func p(s: []u8, i: u32) -> u8 { assert i - 1 < s.len  return s[i - 1] }
```

```ents
func q(s: []u8, i: u32) -> u8 { assert i > 0 && i - 1 < s.len  return s[i - 1] }
```

```ents
func r(s: []u8, i: u32) -> u8 { assert 0 - i < s.len  return s[0 - i] }
```

```ents
data buf = mut [0:u8; 12]
func t(i: u32#4, j: u32#4) -> u8 { return buf[i * 3 + j] + buf[i + j * 2] }
```

```errors
index type u32#13 may exceed *mut [12]u8 bounds (max index 12 >= 12) — narrow the index range to fit, or use '??'
```

## What ends what is known

An assignment gives a variable a new value, of which nothing is known. A place in memory is known up to the next store or call, and a global is never known: a `let` copies either to a variable that is.

```ents
func a(s: []u8, i: u32) -> u8 { assert i < s.len  i += 1  return s[i] }
func b(s: []u8, t: []u8, i: u32) -> u8 { assert i < s.len  s = t  return s[i] }
func c(s: []u8, i: u32) -> u8 { assert i < s.len  let n = s.len  s = s[1..]  return s[i] }
type T = (n: u32, cells: [*]mut u32)
func put(p: *mut u32) { p.* = 9 }
func d(t: *mut T, i: u32) -> u32 { assert i < t.n  return t.cells[..t.n][i] }
func e(t: *mut T, i: u32) -> u32 { assert i < t.n  t.n = 9  return t.cells[..t.n][i] }
func f(t: *mut T, i: u32, q: *mut u32) -> u32 { assert i < t.n  put(q)  return t.cells[..t.n][i] }
func g(t: *mut T, i: u32, q: *mut u32) -> u32 { let n = t.n  assert i < n  put(q)  let cells = t.cells[0..n]  put(q)  return cells[i] }
func h(t: *mut T, v: u32) { let n = t.n  let cells = t.cells[0..n]  for i in n { cells[i] = v } }
func i(t: *mut T, v: u32) { for i in t.n { t.cells[..t.n][i] = v } }
func j(s: []u8) -> u32 { let total: u32 = 0  let i: u32 = 0  while i < s.len { total += s[i]  i += 1 }  return total }
func k(s: []mut u8) { let i: u32 = 0  while i < s.len { i += 1  s[i] = 0 } }
func l(s: []u8) -> u32 { let total: u32 = 0  for i in s.len { total += s[i] }  return total }
func m(s: []u8, t: []u8) -> u32 { let total: u32 = 0  for i, c in s { s = t  total += s[i] }  return total }
func n(s: []u8, t: []u8) -> u32 { let total: u32 = 0  for i, c in s { total += s[i]  s = t }  return total }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but 'i' is assigned on line 1: compare them again before this index
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but 's.len' is assigned on line 2: compare them again before this index
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but 's.len' is assigned on line 3: compare them again before this index
runtime index on []mut u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 't.n' were compared, but what is on line 7 may write what is in memory: compare them again before this index
runtime index on []mut u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 't.n' were compared, but what is on line 8 may write what is in memory: compare them again before this index
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len). 'i' and 't.n' were compared, but the loop on line 11 may write what is in memory: compare them again before this index
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len). 'i' and 's.len' were compared, but 'i' is assigned on line 13: compare them again before this index
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but the loop on line 15 assigns 's.len': compare them again before this index
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but the loop on line 16 assigns 's.len': compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u8 { return buf[x] when x < 12  return 0 }
```

```ents
data buf = mut [0:u8; 12]
func b(x: u32) -> u8 { assert x < 12  return buf[x] }
```

```ents
data buf = mut [0:u8; 12]
func c(s: i32) -> u8 { assert s < 12  return buf[s] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow 's', of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let i = s as u32), and compare that with a u32
```

```ents
data buf = mut [0:u8; 12]
global total: u32 = 0
func d() -> u8 { assert total < 12  return buf[total] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow 'total', a global, since a call could change it: copy it to a local before the comparison (let i = total), and compare that
```

```ents
data buf = mut [0:u8; 12]
type R = (n: u32)
data row = mut R(0)
func e() -> u8 { assert row.n < 12  return buf[row.n] }
```

```ents
func f(k: u32) -> u32#6 { if k >= 6 { assert false }  return k }
```

```ents
data buf = mut [0:u8; 12]
func h(x: u64) -> u8 { assert x < 12  return buf[x] }
```

```errors
an index must be an integer of at most 32 bits, not u64#12
```

```ents
data buf = mut [0:u8; 12]
func i(x: u8) -> u8 { assert x < 12  return buf[x] }
```

```ents
data buf = mut [0:u8; 12]
func j(x: u16) -> u8 { return buf[x] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
type T = (n: u32, m: u32, cells: [*]mut u8)
func a(t: *mut T) -> u8 { assert t.n < 12  return buf[t.n] }
func b(t: *mut T) -> u8 { assert t.n < 12  buf[0] = 1  return buf[t.n] }
func c(t: *mut T) -> u8 { assert t.n < 12  t.m = 1  return buf[t.n] }
func d(t: *mut T, u: *mut T) -> u8 { assert t.n < 12  return buf[u.n] }
func f(t: *mut T) -> u8 { let n = t.n  assert n < 12  buf[0] = 1  return buf[n] + buf[t.n] }
func g(t: *mut T) -> u8 { assert t.n < 12  return buf[t.m] }
func h(t: *mut T, u: *mut T) -> u8 { assert t.n < 12  t = u  return buf[t.n] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.n' and '12' were compared, but what is on line 4 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.n' and '12' were compared, but what is on line 5 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'n' and '12' were compared, but what is on line 7 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.n' and '12' were compared, but 't' is assigned on line 9: compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
type T = (n: u32, m: u32, cells: [*]mut u8)
func k(ts: [*]T, i: u32) -> u8 { assert ts[i].n < 12  return buf[ts[i].n] }
func m(ts: [*]T, i: u32, j: u32) -> u8 { assert ts[i].n < 12  return buf[ts[j].n] }
func n(ts: [*]T, i: u32) -> u8 { assert ts[i].n < 12  i += 1  return buf[ts[i].n] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'ts[i].n' and '12' were compared, but 'i' is assigned on line 5: compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
type T = (n: u32, m: u32, cells: [*]mut u8)
func o(t: *T) -> u8 { return 0 when t.n >= t.m  return t.cells[..t.m][t.n] }
func p(t: *T) -> u8 { return 0 when t.n >= t.m  buf[0] = 1  return t.cells[..t.m][t.n] }
```

```errors
runtime index on []mut u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.n' and 't.m' were compared, but what is on line 4 may write what is in memory: compare them again before this index
```

## Nested functions

A nested function that assigns a variable of the function around it assigns it wherever it is called, so the variable is not known after a call of it, nor after a call inside the index or the bounds themselves.

```ents
data buf = [1:u32, 2, 3, 4]
func a(i: u32) -> u32 {
  func far() { i = 100 }
  if i < 4 {
    far()
    return buf[i]
  }
  return 0
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '4' were compared, but 'i' is assigned on line 5: compare them again before this index
```

```ents
data buf = [1:u32, 2, 3, 4]
func b(i: u32) -> u32 {
  func far() -> bool { i = 100000  return true }
  if i < 4 && far() { return buf[i] }
  return 0
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '4' were compared, but 'i' is assigned on line 4: compare them again before this index
```

```ents
data buf = [1:u32, 2, 3, 4]
func c(i: u32) -> u32 {
  func far() -> bool { i = 100000  return false }
  if i >= 4 || far() { return 0 }
  return buf[i]
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '4' were compared, but 'i' is assigned on line 4: compare them again before this index
```

```ents
data buf = [1:u32, 2, 3, 4]
func d(i: u32) -> u32 {
  if i < 4 {
    func get() -> u32 => buf[i]
    return get()
  }
  return 0
}
```

```ents
data buf = [1:u32, 2, 3, 4]
func e(i: u32) -> u32 {
  if i >= 4 { return 0 }
  func get() -> u32 => buf[i]
  return get()
}
```

```ents
data buf = [1:u32, 2, 3, 4]
func f(i: u32) -> u32 {
  if i < 4 {
    func get() -> u32 => buf[i]
    func far() { i = 100 }
    far()
    return get()
  }
  return 0
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = [1:u32, 2, 3, 4]
func g(i: u32) -> u32 {
  if i >= 4 { return 0 }
  func get() -> u32 => buf[i]
  i = 100000
  return get()
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = [1:u32, 2, 3, 4]
func h(i: u32) -> u32 {
  if i >= 4 { return 0 }
  func far() { i = 100 }
  return buf[i]
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '4' were compared, but 'i' is assigned on line 4: compare them again before this index
```

```ents
data buf = [1:u32, 2, 3, 4]
func k(i: u32) -> u32 {
  func far() { i = 100 }
  if i >= 4 { return 0 }
  func get() -> u32 => buf[i]
  let r = buf[i]
  far()
  return get() + r
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = [1:u32, 2, 3, 4]
func l(i: u32) -> u32 {
  func far() { i = 100 }
  if i >= 4 { return 0 }
  func get() -> u32 => buf[i]
  return get() + buf[i]
}
```

```ents
func a(s: []u8, t: []u8, i: u32) -> u8 { assert i < s.len  return s[(if true { s = t
  i } else { i })] }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func b(i: u32) -> u8 { assert i < 12  return buf[(if true { i = 100
  i } else { i })] }
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func c(s: []u8, t: []u8, i: u32) -> u8 {
  func swap() -> u32 { s = t  return 0 }
  assert i < s.len
  return s[i + swap()]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func d(s: []u8, t: []u8, i: u32) -> u8 {
  func swap() -> u32 { s = t  return 0 }
  assert i < s.len
  let k = swap()
  return s[i]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but 's.len' is assigned on line 4: compare them again before this index
```

## Deferred calls

A deferred call runs where its block is left. What it assigns is not known from the `defer` on.

```ents
data buf = mut [0:u32; 4]
func put(v: u32) { buf[0] = v }
func a(i: u32) {
  return when i >= 4
  defer put(buf[i])
}
func b(i: u32) {
  return when i >= 4
  defer put(buf[i])
  i = 100
}
func c(i: u32) {
  return when i >= 4
  defer put(if i < 4 { buf[i] } else { 0 })
  i = 100
}
func d(i: u32) {
  return when i >= 4
  defer put(buf[i])
  if i == 2 { return }
  put(i)
}
```

```errors
runtime index on *mut [4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a(i: u32) -> u8 {
  func far() { i = 100 }
  assert i < 12
  do { defer far() }
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but 'i' is assigned on line 5: compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func b(i: u32) -> u8 {
  func far() { i = 100 }
  assert i < 12
  loop { defer far()  break }
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 5 assigns 'i': compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
func c(i: u32) -> u8 {
  func far() { i = 100 }
  assert i < 12
  defer far()
  return buf[i]
}
func d(i: u32, c: bool) -> u8 {
  func far() { i = 100 }
  assert i < 12
  loop {
    defer far()
    break when c
    return 0
  }
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but 'i' is assigned on line 5: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 11 assigns 'i': compare them again before this index
```

```ents
data buf = mut [0:u8; 12]
type T = (n: u32)
func clear(t: *mut T) { t.n = 100 }
func e(t: *mut T) -> u8 {
  assert t.n < 12
  do { defer clear(t) }
  return buf[t.n]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.n' and '12' were compared, but what is on line 6 may write what is in memory: compare them again before this index
```

## Parts of a variable, and ranged values beside a comparison

A field of a struct in registers is a variable of its own. A comparison with a ranged value says its bound.

```ents
data buf = mut [0:u8; 8]
func a(x: u32, n: u32) -> u8 {
  let t = (x & 7, n)
  let r = buf[t.0]
  t.1 = 100
  let s = buf[t.0]
  t.0 = n
  return buf[t.0] + r + s
}
```

```errors
runtime index on *mut [8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 't.0' ends its initial range, u32#8: a let with that range in its type keeps it, and is assigned only values in it
```

```ents
data buf = mut [0:u8; 8]
func b(t: (u32, u32)) -> u8 {
  return 0 when t.0 >= 8
  let r = buf[t.0]
  t = (9, 9)
  return buf[t.0]
}
```

```errors
runtime index on *mut [8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.0' and '8' were compared, but 't.0' is assigned on line 5: compare them again before this index
```

```ents
data buf = mut [0:u8; 8]
func c(v: [3]u32) -> u8 {
  return 0 when v[1] >= 8
  return buf[v[1]] + buf[v[0]]
}
type P = (at: u32, n: u32)
func e(c: P) -> u8 {
  if c.at < 8 { return buf[c.at] + buf[c.0] }
  return buf[c.n]
}
```

```errors
runtime index on *mut [8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 8]
func d(s: []u8) -> u8 {
  return 0 when s.len >= 8
  return buf[s.len]
}
```

```ents
data scores = mut [0:u32; 10]
global players: u32#11 = 2
func add(i: u32, points: u32) {
  assert i < players
  players = 0
  scores[i] += points
}
```

```ents
data scores = mut [0:u32; 10]
type Row = (n: u32#11)
data row = mut Row(0)
func last(i: u32) -> bool => i < row.n && scores[i] == 7
```

```ents
data scores = mut [0:u32; 10]
func up_to(i: u32#10, j: u32) -> u32 {
  assert i >= j
  return scores[j]
}
```

```ents
func narrow(x: u32, n: u8) -> u32 {
  if x < n { let k: u32#255 = x  return k }
  if x <= n { let k: u32#256 = x  return k }
  if x <= n { let k: u32#255 = x  return k }
  return 0
}
```

```errors
cannot assign u32#256 to u32#255
```

```ents
func zero(x: u32, n: u32#1) -> u32 {
  if x < n { let k: u32#1 = x  return k }
  return 0
}
```

```ents
func plain(x: u32, n: u32) -> u32 {
  if x < n { let k: u32#4294967295 = x  return k }
  return 0
}
```

```errors
cannot assign u32 to u32#4294967295
```

## What an unproven index says

An index nothing proves is an error that says what would prove it: the comparison that was made and what ended it, why a comparison of a signed variable, a global or a place in memory says nothing, or which assignment ended the range a `let` gave.

```ents
type Row = (tag: u8, v: [3]i32)
func a(rows: []Row) { rows[0] = Row(1, [1, 2, 3]) }
```

```errors
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)
cannot write through const slice — use []mut for mutable access
```

```ents
type Row = (tag: u8, v: [3]i32)
func b(rows: []Row, i: u32) { rows[i].tag = 1 }
```

```errors
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)
cannot write through const slice — use []mut for mutable access
```

```ents
type Row = (tag: u8, v: [3]i32)
func c(rows: *[4]Row, i: u32) { rows[i].tag = 1 }
```

```errors
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])
cannot write through const pointer — use *mut for mutable access
```

```ents
type Row = (tag: u8, v: [3]i32)
func d(rows: *[4]Row, i: u32) { rows[i] = Row(1, [1, 2, 3]) }
```

```errors
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])
cannot write through const pointer — use *mut for mutable access
```

```ents
type Row = (tag: u8, v: [3]i32)
func e(rows: []Row, i: u32) { if i < rows.len { rows[i].tag = 1 } }
```

```errors
cannot write through const slice — use []mut for mutable access
```

```ents
type Row = (tag: u8, v: [3]i32)
func f(rows: []mut Row, i: u32) { rows[i].v[1] = 1 }
```

```errors
runtime index on []mut Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type Row = (tag: u8, v: [3]i32)
func g(rows: []mut Row, i: u32, j: u32) { if i < rows.len { rows[i].v[j] = 1 } }
```

```errors
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])
```

```ents
type Row = (tag: u8, v: [3]i32)
func h(rows: *mut [4]Row, i: u32, j: u32) { rows[i].v[j] = 1 }
```

```errors
runtime index on *mut [4]Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])
```

```ents
data table = [0:u8; 16]
func f(x: u32) -> u8 {
  let p = &[x & 15, 3]
  return table[p[0]]
}
```

```errors
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): 'p' has the plain type of its value; to keep the range, write its type, p: *[2]u32#16
```

```ents
func letter(u: u32) -> u8 { let x = u % 36  return 0x41 + x - 10 }
```

```errors
cannot assign u32 to u8: a range bounds a value from above only, so '-' drops it; write the constant part first, 0x37 + x
```

```ents
func m(u: u32) -> u8 { let x = u % 36  return 0x37 + x }
```

```ents
func sh(bits: u32) -> u32 => 1 << bits
```

```errors
cannot assign i32 to u32: type the literal, (1:u32) << bits
```

```ents
func fl(x: u32) -> f32 => x & 255
```

```errors
an integer never becomes a float implicitly: write (x & 255) to f32
```

```ents
func fl2(x: u32, y: f32) -> f32 => y + (x & 255) + x
```

```errors
an integer never becomes a float implicitly: write (x & 255) to f32
an integer never becomes a float implicitly: write x to f32
```

```ents
type Row = (tag: u8, v: [3]i32)
func h(rows: *mut [4]Row, i: u32, j: u32) -> i32 { return rows[i].v[j] }
```

```errors
runtime index on *mut [4]Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [3]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type Row = (tag: u8, v: [3]i32)
func k(rows: []Row, i: u32, j: u32) -> i32 { return rows[i].v[j] + rows[i].tag }
```

```errors
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[3]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type Row = (tag: u8, v: [3]i32)
func w(rows: *mut [4]Row, i: u32, j: u32) { rows[i].v[j] = 1 }
```

```errors
runtime index on *mut [4]Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])
```

```ents
type Row = (tag: u8, v: [3]i32)
func x(rows: []Row, i: u32, j: u32) { rows[i].v[j] = 1 }
```

```errors
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])
cannot write through const pointer — use *mut for mutable access
```

```ents
type Row = (tag: u8, v: [3]i32)
func y(rows: [*]Row, i: u32, j: u32) { rows[i].v[j] = 1 }
```

```errors
writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])
cannot write through const pointer — use *mut for mutable access
```

```ents
data a = [1:u8, 2, 3]
func f(xs: []u8, i: u32) { let a: [xs[i]]u8 = [0; 4] }
```

```errors
array length must be a compile-time constant
'a' is already declared in this scope (first declared at 1:6)
```

```ents
data table = [0:u8; 16]
func g(x: u32) -> u8 {
  let a = [x & 15, 3]
  let t = (x & 7, x)
  a[0] = x
  t.0 = x
  return table[a[0]] + table[t.0] + table[a[1]]
}
```

```errors
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'a[0]' ends its initial range, u32#16: a let with that range in its type keeps it, and is assigned only values in it
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 't.0' ends its initial range, u32#8: a let with that range in its type keeps it, and is assigned only values in it
```

```ents
data table = [0:u8; 16]
func h(x: u32) -> u8 {
  let k = x & 15
  if x > 4 { k = x & 3 }
  k += 1
  return table[k]
}
```

```errors
runtime index on *[16]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'k' ends its initial range, u32#16: a let with that range in its type keeps it, and is assigned only values in it
```

```ents
func step(d: u32#6) -> u32#6 => (d + 1) % 6
func walk(start: u32#6) {
  let d = start
  loop {
    d = step(d)
    d = (d + 1) % 6
  }
}
func walk2(start: u32#6, n: u32) {
  let d = start
  loop {
    d = step(d)
    d = n
  }
}
```

```errors
argument 1: cannot assign u32 to u32#6: assigning 'd' ends its initial range: write let d: u32#6 = ... to keep it
argument 1: cannot assign u32 to u32#6: assigning 'd' ends its initial range, u32#6: a let with that range in its type keeps it, and is assigned only values in it
```

```ents
func f(n: u32) -> u32 {
  let i = 0
  while i < n { i += 1 }
  return 1
}
```

```errors
mismatched operands for '<': i32 and u32 ('i' is an i32, as its let writes no type: write let i: u32 = 0)
```

```ents
func g(n: u8) -> u32 {
  let k = 300
  if n == k { return 1 }
  return 0
}
```

## Two errors on one expression

An index nothing proves is reported, and the expression keeps its type, so that what else is wrong with it is said too. The value of a `??` is a value in registers: its array has no element that is picked where the program runs.

```ents
type Row = (tag: u8, v: [3]i32)
func m(rows: []Row, i: u32, j: u32) -> i32 { return (rows[i] ?? rows[j]).v[j] }
```

```errors
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
dynamic index on value type [3]i32 — use a pointer or slice for dynamic access
```

```ents
type Row = (tag: u8, v: [3]i32)
func m(rows: []Row, i: u32, j: u32) -> Row { return rows[i] ?? rows[j] }
```

```errors
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type Row = (tag: u8, v: [3]i32)
func m(rows: []Row, i: u32, j: u32) -> i32 { return (rows[i] ?? rows[0]).v[j] }
```

```errors
index 0 on []Row requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
dynamic index on value type [3]i32 — use a pointer or slice for dynamic access
```

```ents
type Row = (tag: u8, v: [3]i32)
func m(rows: []Row, i: u32, j: u32) -> i32 { return rows[i].v[j] }
```

```errors
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[3]i32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type Row = (tag: u8, v: [3]i32)
func m(rows: []Row, i: u32, j: u32) -> u32 { return (rows[i] ?? rows[j]).tag }
func k(rows: []Row, i: u32, j: u32) -> u32 { return (rows[i] ?? rows[j]).nope }
func l(rows: []Row, i: u32, j: u32) -> bool { return (rows[i] ?? rows[j]).tag }
```

```errors
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
no field 'nope' on type Row
runtime index on []Row requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u8 to bool
```

```ents
type Row = (tag: u8, v: [3]i32)
func a(rows: *[4]Row, i: u32, j: u32) -> i32 { return (rows[i] ?? rows[0]).v[j] }
func b(rows: *[4]Row, i: u32, j: u32) -> i32 { return (rows[i] ?? rows[0]).v[j] ?? 7 }
func c(rows: *[4]Row, i: u32) -> i32 { return (rows[i] ?? rows[0]).v[2] }
```

```errors
dynamic index on value type [3]i32 — use a pointer or slice for dynamic access
dynamic index on value type [3]i32 — use a pointer or slice for dynamic access
```

```ents
type Row = (tag: u8, v: [3]i32)
func c(rows: *[4]Row, i: u32) -> i32 { return (rows[i] ?? rows[0]).v[2] }
func d(rows: *[4]Row, i: u32) -> u8 { return (rows[i] ?? rows[0]).tag }
func e(rows: *[4]Row, i: u32) -> [3]i32 { return (rows[i] ?? rows[0]).v }
func f(rows: *[4]Row, i: u32) -> u32 { return (rows[i] ?? rows[0]).v.len }
```

## A range given to a variable, and its elements

A slice variable that a `let` gives a range is set from what the range keeps, part by part, where nothing after reads the variable whole.

```ents
global top: u32 = 0
data room = mut [0:u32; 256]
type Batch = (n: u32)

func many(n: u32) -> [*]mut u32 {
  assert n <= 256 - top         // the room that is left
  let at = top
  top += n
  return room.ptr + at
}

func zeros(b: *Batch) -> []mut u32 {
  let n = b.n
  let xs = many(n)[..n]
  for i in n { xs[i] = 0 }
  return xs
}
```

```ents
data room = mut [0:u32; 256]
type Batch = (n: u32)
func many(n: u32) -> [*]mut u32 => room.ptr + n
func a(b: *Batch) -> u32 {
  let n = b.n
  let xs = many(n)[..n]
  return xs.len
}
func c(b: *Batch) -> []mut u32 {
  let n = b.n
  let xs = many(n)[..n]
  return xs
}
func d(n: u32) -> u32 {
  let xs = many(n)[..n]
  let t = (xs:)
  return t.xs.len
}
func e(n: u32) -> []mut u32 {
  let xs = many(n)[..n]
  for i in n { xs[i] = 0 }
  return xs
}
func f(n: u32) -> u32 {
  let xs = many(n)[..n]
  let total = 0:u32
  for x in xs { total += x }
  return total
}
func g(n: u32) -> u32 {
  let xs = many(n)[..n]
  return xs.ptr[0]
}
func h(n: u32) -> u32 {
  let xs = many(n)[..n]
  func inner() -> u32 => xs.len
  return inner()
}
func i(n: u32) -> u32 {
  let xs = (many(n)[..n])
  let ys = xs
  return ys.len
}
```

## Proven indexes, run

The same rules as tests that run.

```ents
data d = [1:u8, 2, 3, 4]
func a(s: []u8) -> u32 { let acc: u32 = 0  for x in s { acc += s[0] ?? 7 }  return acc }
func b(s: []u8, n: u32) -> u8 { if n < s.len { return s[n] ?? 7 }  return 0 }
func c(n: u32) -> u8 => d[n % 4] ?? 9
func e(n: u32) -> u8 { let k = n & 3  return d[k] ?? 9 }
func f(a: *[8]u8) -> u8 => a[3..][1] ?? 18
test "they are what they are" {
  assert a("abc") == 291 && b("abc", 1) == 98 && b("abc", 3) == 0
  assert c(5) == 2 && e(6) == 3 && f("abcdefgh") == 101
}
```

```ents
data buf = mut [0:u8; 12]
func put(i: u32, v: u8) {
  assert i < 12
  buf[i] = v
}
func sum(n: u32) -> u32 {
  assert n <= 12
  let total = 0:u32
  for i in n { total += buf[i] }
  return total
}
test "indexes that are proven" {
  put(0, 3)
  put(11, 4)
  assert sum(12) == 7
  assert sum(11) == 3
  assert sum(0) == 0
}
```

<!-- spec:end -->
