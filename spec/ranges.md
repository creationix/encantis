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

A literal beside a ranged value of 64 bits, given a type of 32 bits that the range fits, is one constant of that type (a decision: the TypeScript compiler writes a constant of 64 bits and cuts it where the program runs).

```ents
global g: u32 = 7
export func picked(x: u64#248, c: bool) -> u32 {
  let v: (n: i32, at: [2]u32) = if c { (n: 1, at: [8, 11]) } else { (n: 3, at: [g, x]) }
  return v.at[0] + v.at[1]
}
test "a literal beside a ranged value" {
  assert picked(5, true) == 19
  assert picked(5, false) == 12
}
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

A signed variable has no range of its own, and no comparison of signed numbers gives it one. But a number is the same number in a signed type, so what is known of an unsigned one is known of the signed variable that is given it, and of a cast of it: its range, what the width of its type says, and what a comparison said. A negative number read as a `u32` is above every length, so a comparison of `i as u32` proves `i`.

```ents
type Row = (n: u8)
global g: u8 = 5
func cast(q: *[65536]u8, w: u16) -> u8 => q[w as i32]
func given(q: *[65536]u8, w: u16) -> u8 { let i: i32 = w  return q[i] }
func narrow(q: *[256]u8, w: u8) -> u8 { let i: i16 = w  return q[i] }
func assigned(q: *[256]u8, w: u8) -> u8 { let i = 3:i32  i = w  return q[i] }
func ranged(q: *[200]u8, w: u32#200) -> u8 { let i: i32 = w  return q[i] }
func compared(q: *[200]u8, w: u32) -> u8 { let i = w as i32  return if w < 200 { q[i] } else { 0 } }
func unsigned(q: *[10]u8, i: i32) -> u8 => if i as u32 < 10 { q[i] } else { 0 }
func moved(q: *[10]u8, i: i32) -> u8 => if (i - 5) as u32 < 10 { q[i - 5] } else { 0 }
func below(q: []u8, w: u8) -> u8 { let i: i32 = w  return if w < q.len { q[i] } else { 0 } }
func length(q: []u8, w: u8) -> u8 { let i: i32 = w  return if q.len >= 256 { q[i] } else { 0 } }
func field(q: *[256]u8, p: *Row) -> u8 => q[p.n as i32]
func whole(q: *[256]u8) -> u8 => q[g as i32]
func inside(q: *[256]u8, w: u8) -> u8 { let i: i32 = w  func at() -> u8 { return q[i] }  return at() }
```

```ents same-wasm
type Row = (n: u8)
global g: u8 = 5
func cast(q: *[65536]u8, w: u16) -> u8 => q.ptr[w as i32]
func given(q: *[65536]u8, w: u16) -> u8 { let i: i32 = w  return q.ptr[i] }
func narrow(q: *[256]u8, w: u8) -> u8 { let i: i16 = w  return q.ptr[i] }
func assigned(q: *[256]u8, w: u8) -> u8 { let i = 3:i32  i = w  return q.ptr[i] }
func ranged(q: *[200]u8, w: u32#200) -> u8 { let i: i32 = w  return q.ptr[i] }
func compared(q: *[200]u8, w: u32) -> u8 { let i = w as i32  return if w < 200 { q.ptr[i] } else { 0 } }
func unsigned(q: *[10]u8, i: i32) -> u8 => if i as u32 < 10 { q.ptr[i] } else { 0 }
func moved(q: *[10]u8, i: i32) -> u8 => if (i - 5) as u32 < 10 { q.ptr[i - 5] } else { 0 }
func below(q: []u8, w: u8) -> u8 { let i: i32 = w  return if w < q.len { q.ptr[i] } else { 0 } }
func length(q: []u8, w: u8) -> u8 { let i: i32 = w  return if q.len >= 256 { q.ptr[i] } else { 0 } }
func field(q: *[256]u8, p: *Row) -> u8 => q.ptr[p.n as i32]
func whole(q: *[256]u8) -> u8 => q.ptr[g as i32]
func inside(q: *[256]u8, w: u8) -> u8 { let i: i32 = w  func at() -> u8 { return q.ptr[i] }  return at() }
```

```ents
func from(q: []u8, w: u32) -> []u8 { let i = w as i32  return if w <= q.len { q[i..] } else { q } }
func upto(q: []u8, w: u8) -> []u8 { let i: i32 = w  return if q.len >= 255 { q[..i] } else { q } }
test "a signed bound" {
  let s: []u8 = "abcdef"
  assert from(s, 2).len == 4 && from(s, 7).len == 6 && upto(s, 3).len == 6
}
```

```ents
func less(q: *[199]u8, w: u32#200) -> u8 => q[w as i32]
func more(q: *[256]u8, w: u8) -> u8 { let i: i32 = w  return q[i + 1] }
func after(q: *[10]u8, i: i32) -> u8 {
  let k = i as u32
  return 0 when k >= 10
  i = i + 1
  return q[i]
}
func other(q: *[256]u8, w: u8, v: i32) -> u8 { let i: i32 = w  i = v  return q[i] }
func small(q: *[10]u8, i: i8) -> u8 => if i as u32 < 10 { q[i] } else { 0 }
```

```errors
runtime index on *[199]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[10]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'k' and '10' were compared, but 'i' is assigned on line 6: compare them again before this index
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[10]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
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

A constant with its type written is a value of that type, and one with a range among the elements of an array: the variable holds what the elements agree on.

```ents
func whole() -> bool { let d = [1:u32, 1:u32]  return d }
func element() -> bool { let d = [1:u32, 5:u32]  return d[0] }
```

```errors
cannot assign [2]u32#2 to bool
cannot assign u32#6 to bool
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
    loop { break outer when n == 0  i = 50  break when n == 1 }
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

A difference is at most what it was taken from, and a sum that cannot wrap at least what was added to, so of one comparison both follow at once. What a number was read as counts for that: a `u8` is no more than 255 in a `u32` too.

```ents
data t: *[255]u8 = [7; 255]
func last(n: u8) -> u8 { return 0 when n == 0  return t[n as u32 - 1] }
func half(p: *[65535]u8, n: u16) -> u8 { return 0 when n == 0  return p[n as u32 - 1] }
func around(s: []u8, at: u32) -> []u8 { assert at >= 1 && at <= 1000 && at + 4 <= s.len  return s[at - 1..at + 4] }
func between(s: []u8, a: u32, b: u32) -> []u8 { assert a > 0 && a <= b && b < 99 && b + 1 <= s.len  return s[a - 1..b + 1] }
test "both ends" {
  assert last(255) == 7 && last(1) == 7 && last(0) == 0
  assert around(t[..], 1).len == 5 && between(t[..], 2, 3).len == 3
}
```

So it is where the number taken or added is a comptime parameter: the declaration is right as some number makes it right, and each instance is checked with its own.

```ents
data t: *[255]u8 = [7; 255]
func last(comptime k: u32, n: u8) -> u8 { return 0 when n == 0  return t[n as u32 - k] }
func between(comptime k: u8, s: []u8, a: u32, b: u32) -> []u8 { assert a > 0 && a <= b && b < 99 && b + k <= s.len  return s[a - k..b + k] }
test "both ends with a number given" {
  assert last(1, 255) == 7 && last(1, 1) == 7 && last(1, 0) == 0
  assert between(1, t[..], 2, 3).len == 3
}
```

```ents
data t: *[255]u8 = [7; 255]
func last(comptime k: u32, n: u8) -> u8 { return 0 when n == 0  return t[n as u32 - k] }
func f(n: u8) -> u8 => last(2, n)
```

```errors
runtime index on *[255]u8 requires 'if let' or '??'
```

```ents
func all(p: *[255]u8, n: u8) -> u8 => p[n as u32 - 1]
func short(p: *[254]u8, n: u8) -> u8 { assert n > 0  return p[n as u32 - 1] }
func open(s: []u8, a: u32) -> []u8 { assert a < 99 && a + 1 <= s.len  return s[a - 1..a + 1] }
```

```errors
runtime index on *[255]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[254]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign ?[]u8 to []u8: it may be none — resolve it with 'if let' or '??' first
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

A variable read before it has a value is said once, and is taken to have one from there on: that is no write of the program's, also where the read is in a loop that does not assign it.

```ents
func unassigned() -> u32 {
  let v: i32
  while 11 < v * 32 {
    let w = v
  }
  v = 5
  return 0
}
```

```errors
'v' may be unassigned here: assign it on every path before reading it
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

What is known of the variables where a nested function is declared is known in its body (8.6): how two of them compare, the least and the most that a sum of them is, and that two of them hold one value, which a comparison in the body may then be about.

```ents
data four = [1:u8, 2, 3, 4]
func below(s: []u8, i: u32) -> u8 { if i < s.len { func get() -> u8 => s[i]  return get() }  return 0 }
func next(s: []u8, i: u32) -> u8 { if i + 1 < s.len { func get() -> u8 => s[i + 1]  return get() }  return 0 }
func rest(s: []u8, i: u32) -> u32 { if i <= s.len { func get() -> []u8 => s[i..]  return get().len }  return 9 }
func least(s: []u8, n: u32) -> u8 {
  if s.len < 4 || n > 1 { return 0 }
  func get() -> u8 => s[n + 2]
  return get()
}
func back(n: u32) -> u8 {
  if n < 2 { return 0 }
  func get() -> u8 { return 0 when n > 5  return four[n - 2] }
  return get()
}
func same(x: u32) -> u8 {
  let k = x
  func get() -> u8 { return 0 when k > 3  return four[x] }
  return get()
}
func length(s: []u8, at: u32) -> u8 {
  let n = s.len
  func get(i: u32) -> u8 { if i < n { return s[i] }  return 0 }
  return get(at)
}
test "each is in range" {
  let s = four:[]u8
  assert below(s, 3) == 4 && below(s, 4) == 0 && next(s, 2) == 4 && next(s, 3) == 0
  assert rest(s, 1) == 3 && rest(s, 4) == 0 && least(s, 1) == 4 && back(5) == 4 && back(6) == 0
  assert same(3) == 4 && same(4) == 0 && length(s, 3) == 4 && length(s, 4) == 0
}
```

So it is in a generic, where a number of it makes one of two sums the other.

```ents
func next(comptime n: u32, s: []u8, i: u32) -> u8 { if i + n < s.len { func get() -> u8 => s[i + 1]  return get() }  return 0 }
func from(comptime n: u32, s: []u8, i: u32) -> []u8 { if i <= s.len { func get() -> []u8 => s[i + n..]  return get() }  return s }
test "each is in range" {
  let s: []u8 = &[1, 2, 3, 4]
  assert next(1, s, 2) == 4 && next(1, s, 3) == 0 && from(0, s, 1).len == 3
}
```

Not where a variable is assigned after the declaration, in the function around it or in the body.

```ents
data four = [1:u8, 2, 3, 4]
func after(s: []u8, i: u32) -> u8 { if i < s.len { func get() -> u8 => s[i]  i = 9  return get() }  return 0 }
func inside(s: []u8, i: u32) -> u8 { if i < s.len { func get() -> u8 { i += 1  return s[i] }  return get() }  return 0 }
func other(s: []u8, t: []u8, i: u32) -> u8 { if i < s.len { func get() -> u8 => s[i]  s = t  return get() }  return 0 }
func same(x: u32) -> u8 { let k = x  func get() -> u8 { return 0 when k > 3  return four[x] }  k = 1  return get() }
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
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
func b(i: u32, c: bool) -> u8 {
  func far() { i = 100 }
  assert i < 12
  loop { defer far()  break when c }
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
    continue when i > 3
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

Not so where the variable holds one of several literals, or the literal is in another: the type of one is not the type to write.

```ents
func a(c: bool, p: *[2]u8) -> u8 { let v = if c { &[5:u8] } else { &[1:u8] }  return p[v[0]] }
func b(p: *[2]u8) -> u8 { let v = &[&[1:u8], &[1:u8]]  return p[v[0][0]] }
func d(p: *[2]u8) -> u8 { let v = &[1:u8, 1]  return p[v[0]] }
```

```errors
runtime index on *[2]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[2]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
'v' has the plain type of its value; to keep the range, write its type, v: *[2]u8#2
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

A signed place says so wherever it lies, by the name it was compared by, and offers the `let` where it is sure to fit.

```ents
data buf = mut [0:u8; 12]
type P = (at: i32)
global g: (u32, i32) = (1, 2)
func h() => ()
func field(p: *P) -> u8 {
  assert p.at < 12
  return buf[p.at]
}
func after(p: *P) -> u8 {
  assert p.at < 12
  h()
  return buf[p.at]
}
func written(p: *mut P) -> u8 {
  assert p.at < 12
  p.at = 4
  return buf[p.at]
}
func part(x: (i32, u32)) -> u8 {
  assert (x.0) < 12
  return buf[x.0]
}
func whole() -> u8 {
  assert g.0 < 12 && g.1 < 12
  return buf[g.1] + buf[g.0]
}
func grouped(i: i32) -> u8 {
  assert i < 12
  return buf[(i)]
}
func other(i: i32, j: i32) -> u8 {
  i = j
  assert j < 12
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow p.at, of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let at = p.at as u32), and compare that with a u32
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow p.at, of type i32: only an unsigned number has a range: cast it to a u32 before the comparison, and compare that with a u32
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow x.0, of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let i = x.0 as u32), and compare that with a u32
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow g.1, of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let i = g.1 as u32), and compare that with a u32
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow g.0, part of a global, since a call could change it: copy it to a local before the comparison (let i = g.0), and compare that
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): a comparison doesn't narrow 'i', of type i32: only an unsigned number has a range: cast it to a u32 before the comparison (let at = i as u32), and compare that with a u32
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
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

An index whose cast is refused has no number: it says what is wrong with the cast, and nothing of where the index would lie.

```ents known-bug=#955
data t: *[4]u32 = [1, 2, 3, 4]
func f() -> u32 => t[9 as u32#4]
func g(a: [4]u32) -> u32 => a[9 as u32#4]
```

```errors
cannot cast 9 to u32#4: it is 9, not below 4
cannot cast 9 to u32#4: it is 9, not below 4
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

## What is known is known on its path

A range that a type writes is a fact about the value that a place of the type holds, said where the place is read, on the path that reads it. A variable that is given that value on one path says nothing of it on another: `let m: u32#12 = n` gives `m` the value of `n` where `n` was compared, and the code after the branch has `n` as it was. So for a ranged field, a typed tuple, a sum, and a pointer cast to a struct with a ranged field, which is a promise only where the cast runs.

```ents
data buf = mut [0:u8; 12]
type R = (n: u32#12, m: u32)
type Plain = (n: u32)
type Ranged = (n: u32#12)
func a(n: u32, c: bool) -> u8 {
  if c {
    assert n < 12
    let m: u32#12 = n
    return buf[m]
  }
  return buf[n]
}
func b(n: u32) -> u8 {
  let total: u8 = 0
  if n < 12 {
    let m: u32#12 = n
    total += buf[m]
  }
  return total + buf[n]
}
func c(n: u32, k: bool) -> u8 {
  if k {
    assert n < 12
    let r = R(n, 0)
    return buf[r.n]
  }
  return buf[n]
}
func d(x: u32, y: u32, k: bool) -> u8 {
  if k {
    assert x < 4 && y < 4
    let m: u32#12 = x + y
    return buf[m]
  }
  return buf[x + y]
}
func e(n: u32, k: bool) -> u8 {
  if k {
    assert n < 12
    let t: (u32#12, u32) = (n, 0)
    return buf[t.0]
  }
  return buf[n]
}
func f(n: u32, k: bool) -> u8 {
  if k {
    assert n < 12
    let m: u32#12 = n
    return buf[m]
  }
  let v: u8 = n
  return v
}
func g(p: *mut Plain, k: bool) -> u8 {
  if k {
    let q = p as *mut Ranged
    return buf[q.n]
  }
  return buf[p.n]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u8
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A cast to a range is a promise about the value it is a cast of, under each of its names, on the path where the cast runs: `x as u32#12` gives `x` the range there. On a path that does not run the cast, nothing is promised.

```ents known-bug=#901
data buf = mut [0:u8; 12]
type Cursor = (at: u32)
func a(x: u32) -> u8 {
  let j = x as u32#12
  return buf[x]
}
func b(x: u32) -> u8 {
  let j: u32#12 = x as u32#12
  return buf[j] + buf[x]
}
func c(p: *Cursor) -> u8 {
  let j = p.at as u32#12
  return buf[p.at]
}
```

```ents
data buf = mut [0:u8; 12]
func a(x: u32, c: bool) -> u8 {
  if c {
    let j = x as u32#12
    return buf[j]
  }
  return buf[x]
}
func b(x: u32, c: bool) -> u8 {
  let j: u32 = 0
  if c { j = x as u32#12 }
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## A nested function that calls itself

A nested function's call of itself writes what its body writes, as a call of it from outside does: by a call, a method call, in a condition, and in a loop of its own.

```ents
data buf = mut [0:u8; 12]
func a(x: u32, depth: u32) -> u8 {
  func g(d: u32) -> u8 {
    if d == 0 {
      x = 2000
      return 0
    }
    assert x < 12
    let r = g(d - 1)
    return buf[x] + r
  }
  return g(depth)
}
func b(x: u32, depth: u32) -> u8 {
  func g(d: u32) -> u8 {
    if d == 0 {
      x = 2000
      return 0
    }
    assert x < 12
    let r = (d - 1).g()
    return buf[x] + r
  }
  return g(depth)
}
func c(x: u32, depth: u32) -> u8 {
  func g(d: u32) -> u8 {
    return 0 when x >= 12
    if d > 0 {
      let r = g(d - 1)
      return buf[x] + r
    }
    x = 2000
    return 0
  }
  return g(depth)
}
func d(x: u32, depth: u32) -> u8 {
  func g(dd: u32) -> bool {
    if dd == 0 {
      x = 2000
      return true
    }
    assert x < 12
    return g(dd - 1) && buf[x] == 0
  }
  return if g(depth) { 0 } else { 1 }
}
func e(x: u32, depth: u32) -> u8 {
  func g(d: u32) -> u8 {
    let total: u8 = 0
    return 0 when x >= 12
    for i in 2 {
      total += buf[x]
      if d > 0 { total += g(d - 1) }
    }
    x = 20
    return total
  }
  return g(depth)
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 9: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 21: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 30: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 45: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 53 assigns 'x': compare them again before this index
```

It writes memory as any call does.

```ents
data buf = mut [0:u8; 12]
type Cursor = (at: u32)
func a(q: *mut Cursor, depth: u32) -> u8 {
  func g(d: u32) -> u8 {
    if d == 0 {
      q.at = 2000
      return 0
    }
    assert q.at < 12
    let r = g(d - 1)
    return buf[q.at] + r
  }
  return g(depth)
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but what is on line 10 may write what is in memory: compare them again before this index
```

## A store through an address that a variable holds

An assignment writes memory where its target is reached through an address, wherever the address is held: in a variable, or in a field of a struct, a part of a tuple or an element of an array that is in registers. What a loop, the code after it and a deferred call know of memory ends at such a store as at any other.

```ents
data buf = mut [0:u8; 12]
type Cursor = (at: u32)
type Holder = (p: *mut Cursor, k: u32)
func keep(v: u8) {}
func a(q: *mut Cursor, h: Holder) -> u8 {
  assert q.at < 12
  let total: u8 = 0
  for i in 3 {
    total += buf[q.at]
    h.p.at = 2000
  }
  return total
}
func b(q: *mut Cursor, t: (*mut Cursor, u32)) -> u8 {
  assert q.at < 12
  let total: u8 = 0
  for i in 3 {
    total += buf[q.at]
    t.0.at = 2000
  }
  return total
}
func c(q: *mut Cursor, ps: [2]*mut Cursor) -> u8 {
  assert q.at < 12
  let total: u8 = 0
  for i in 3 {
    total += buf[q.at]
    ps[1].at = 2000
  }
  return total
}
func d(q: *mut [4]u32, h: (s: []mut u32, k: u32)) -> u8 {
  assert q[1] < 12
  return 0 when h.s.len < 2
  let total: u8 = 0
  let i: u32 = 0
  while i < 3 {
    total += buf[q[1]]
    if 1 < h.s.len { h.s[1] = 2000 }
    i += 1
  }
  return total
}
func e(q: *mut Cursor, h: Holder) {
  assert q.at < 12
  defer keep(buf[q.at])
  h.p.at = 2000
}
func f(q: *mut Cursor, h: Holder) -> u8 {
  assert q.at < 12
  let total: u8 = 0
  loop {
    total += buf[q.at]
    h.p.at += 1000
    break when total > 0
  }
  return total
}
func g(q: *mut Cursor, h: Holder) -> u8 {
  assert q.at < 12
  for i in 3 {
    h.p.at = 2000
  }
  return buf[q.at]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but the loop on line 8 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but the loop on line 17 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but the loop on line 26 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q[1]' and '12' were compared, but the loop on line 37 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but the loop on line 52 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but the loop on line 61 may write what is in memory: compare them again before this index
```

A field of a struct in registers that is no address is a register of the variable: a store through `h.p` writes memory and leaves `h` as it was, and an assignment to `h.k` writes `h` and leaves memory.

```ents
export memory
data buf = mut [0:u8; 12]
type Cursor = (at: u32)
type Holder = (p: *mut Cursor, k: u32)
data cur = mut Cursor(3)
func a(q: *mut Cursor, h: Holder) -> u8 {
  assert q.at < 12
  let total: u8 = 0
  for i in 3 {
    total += buf[q.at]
    h.k = 2000 + i
  }
  return total + (h.k - 2002) as u8
}
func b(h: Holder) -> u8 {
  assert h.k < 12
  let total: u8 = 0
  for i in 3 {
    total += buf[h.k]
    h.p.at = 2000
  }
  return total
}
test "a store through a field, and an assignment to one" {
  buf[3] = 5
  assert a(cur, (p: cur, k: 0)) == 15
  assert b((p: cur, k: 3)) == 15 && cur.at == 2000
}
```

## What a let and an assignment give a variable

A variable that a `let` or an assignment gives a sum is that sum, up to the next write of it: a number, another variable and what `+`, `-` and a product with a constant make of them, a place in memory, the length of a slice. What is known of the sum is known of the variable, also what a comparison says after. A variable given a number holds that number, which proves an index and a bound, in a nested function and a deferred call too, and what is compared with the variable is compared with the number. A sum of a variable that a nested function takes is what it was where the function was declared, as the variable is.

```ents
export memory
data buf = mut [0:u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
type Holder = (p: *u32, k: u32)
data seven: *u32 = 7
func constant() -> u8 {
  let k: u32 = 3
  let j = 4:u32
  let b: u8 = 5
  return buf[k] + buf[j] + buf[b]
}
func assigned(x: u32) -> u8 {
  x = 5
  return buf[x] + buf[x + 6] + buf[x - 1]
}
func later() -> u8 {
  let k: u32
  k = 3
  return buf[k]
}
func sum(x: u32, y: u32) -> u8 {
  assert y + 1 < 12
  x = y + 1
  return buf[x]
}
func before(x: u32, y: u32) -> u8 {
  assert y < 12
  x = y
  return buf[x]
}
func after(x: u32, y: u32) -> u8 {
  x = y
  assert y < 12
  return buf[x]
}
func other(x: u32, y: u32) -> u8 {
  x = y
  assert x < 12
  return buf[y]
}
func length(x: u32, s: []u8, i: u32) -> u8 {
  x = s.len
  assert i < x
  return s[i]
}
func slice(s: []u8, t: []u8, i: u32) -> u8 {
  s = t
  assert i < t.len
  return s[i]
}
func compared(i: u32, x: u32) -> u8 {
  x = 5
  assert i < x
  return buf[i]
}
func counted() -> u8 {
  let n: u32 = 8
  let i: u32 = 0
  let total: u8 = 0
  while i < n {
    total += buf[i]
    i += 1
  }
  return total
}
func above(x: u32, s: []u8) -> u8 {
  x = 5
  return 0 when s.len <= x
  return s[x] + s[x - 1]
}
func ranged(x: u32) -> u8 {
  x = 5
  let t = buf[x..x + 2]
  return t[1]
}
func nested(x: u32) -> u8 {
  x = 5
  func read() -> u8 => buf[x]
  return read()
}
func deferred(x: u32) -> u8 {
  x = 5
  defer keep(buf[x])
  return 0
}
global seen: u32 = 0
func keep(v: u8) { seen += v as u32 }
func captured(h: Holder, x: u32) -> u8 {
  h.k = x
  return 0 when h.k + 1 >= 12
  func read() -> u8 => buf[h.k + 1]
  return read()
}

test "what a let and an assignment give" {
  assert constant() == 12 && assigned(40) == 5 + 11 + 4 && later() == 3
  assert sum(0, 6) == 7 && before(0, 6) == 6 && after(0, 6) == 6 && other(0, 6) == 6
  assert length(0, buf[0..4], 3) == 3 && slice(buf[0..1], buf[0..4], 3) == 3
  assert compared(4, 0) == 4 && counted() == 28 && above(0, buf[0..8]) == 9 && ranged(0) == 6
  assert nested(0) == 5 && captured((p: seven, k: 0), 6) == 7
  assert deferred(0) == 0 && seen == 5
}
```

The number a variable was given is no range of its type, and neither is what is compared with it: the variable is of its declared type from the assignment on. An assignment whose value reads its own variable, where the variable holds what a write made, gives it a value of which nothing is known, as a compound assignment does, and so does what is no sum (`y & 7`, whatever its range). Only a whole variable of a number or of a slice is given a sum: no part of one, and no name of a pattern. And two facts meet only in a number that a proof finds, not through a second value.

```ents
data buf = mut [0:u8; 12]
func itself(x: u32) -> u8 {
  assert x < 11
  x = x + 1
  return buf[x]
}
func compound(x: u32) -> u8 {
  x = 5
  x += 1
  return buf[x]
}
func large(x: u32) -> u8 {
  x = 50
  return buf[x]
}
func operator(x: u32, y: u32) -> u8 {
  x = y & 7
  return buf[x]
}
func either(x: u32, c: bool) -> u8 {
  if c { x = 5 } else { x = 6 }
  return buf[x]
}
func looped(x: u32) -> u8 {
  x = 5
  for i in 3 { x = 4 }
  return buf[x]
}
func typed(x: u32) -> u32 {
  x = 5
  let t: u32#6 = x
  return t
}
func bound(i: u32, x: u32) -> u32 {
  x = 5
  assert i < x
  let t: u32#5 = i
  return t
}
func part(t: (u32, u32)) -> u8 {
  t.0 = 3
  return buf[t.0]
}
func whole(t: (u32, u32)) -> u8 {
  t = (3, 4)
  return buf[t.0]
}
func pattern(x: u32, y: u32) -> u8 {
  (x, y) = (3, 4)
  return buf[x]
}
func parts() -> u8 {
  let t = (3:u32, 4:u32)
  return buf[t.1]
}
func chained(x: u32, s: []u8, i: u32) -> u8 {
  x = 5
  assert s.len < x && i < s.len
  return buf[i]
}
func ended(i: u32) -> u8 {
  assert i < 12
  i = 50
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '11' were compared, but 'x' is assigned on line 4: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u32#6
cannot assign u32 to u32#5
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but 'i' is assigned on line 63: compare them again before this index
```

A value that reads its own variable is a sum where the variable was given what it holds: `x = 5` then `x = x + 1` gives 6. A signed variable of 32 bits or fewer that was given a number holds it too, and so does what `+`, `-`, `*` and a conversion make of such: nothing else is known of a signed number. A nested function knows of a sum of the variables it takes what was known where it was declared, where nothing writes one of them between the declaration and a call; and an assignment in it to a variable it takes writes that variable, and nothing in memory.

```ents
export memory
data buf = mut [0:u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
type Cursor = (at: u32)
data cell = mut (at: 3:u32)
func again(x: u32) -> u8 {
  x = 5
  x = x + 1
  x = x
  return buf[x]
}
func chain(x: u32, a: u32) -> u8 {
  return 0 when a + 2 >= 12
  x = a + 1
  x = x + 1
  return buf[x]
}
func back(x: u32, y: u32) -> u8 {
  x = 3
  y = x
  x = 40
  return buf[y]
}
func signed() -> u8 {
  let k = 3
  let j: i16 = 4
  let i = j
  return buf[k] + buf[k + 1] + buf[i]
}
func given(k: i32, s: []u8) -> u8 {
  k = 2
  return 0 when s.len <= 4
  return s[k]
}
func bound(k: i32, i: u32) -> u8 {
  k = 5
  return 0 when i >= k as u32
  return buf[i]
}
func two(x: u32, y: u32) -> u8 {
  return 0 when x + y >= 12
  func read() -> u8 => buf[x + y]
  return read()
}
func more(x: u32) -> u8 {
  return 0 when x >= 12
  let v = x + 1
  return 0 when v + 1 >= 12
  func read() -> u8 => buf[v + 1]
  return read()
}
func part(x: u32) -> u8 {
  let v = x + 1
  return 0 when v - 1 >= 12
  func read() -> u8 => buf[v - 1]
  return read()
}
func looped(s: []u8, q: *mut Cursor, x: u32) -> u8 {
  func read() -> u8 {
    let t: u8 = 0
    return t when q.at >= 12
    for i in 2 {
      t += buf[q.at]
      s.len = x
    }
    return t
  }
  return read()
}
func past(q: *mut Cursor, x: u32) -> u8 {
  x = 12
  return 0 when q.at + x >= x
  return buf[q.at + x]
}
func below(q: *mut Cursor, x: u32, y: u32) -> u8 {
  x = 3
  y = 12
  return 0 when q.at + x >= y
  return buf[q.at + x]
}
func less(i: u32, x: u32) -> u8 {
  x = 4
  return 0 when i - x >= x
  return buf[i - x]
}

test "a value that reads what its variable was given" {
  assert again(0) == 6 && chain(0, 4) == 6 && chain(0, 10) == 0 && back(0, 0) == 3
  assert signed() == 11 && given(0, buf[0..8]) == 2 && bound(0, 4) == 4 && bound(0, 5) == 0
  assert two(2, 3) == 5 && two(6, 6) == 0 && more(4) == 6 && more(10) == 0
  assert looped(buf[0..4], cell, 2) == 6
  assert past(cell, 0) == 0 && below(cell, 0, 0) == 6 && less(6, 0) == 2 && less(3, 0) == 0
  assert part(5) == 5 && part(12) == 0
}
```

A sum is at most what was said of it, and not what its parts are at most: a range of `a` says nothing of `a + 1` that was given. A number that wraps is the number it wraps to. A variable that was given another's value is told from it by the hint, which names the comparison as it was written and the first assignment after it. A signed number below 0 is no index, and a signed variable given what is no number has none.

```ents
data buf = mut [0:u8; 12]
func typed(x: u32, a: u32) -> u8 {
  assert a < 10
  x = a + 1
  return buf[x]
}
func wrapped(x: u32) -> u8 {
  x = 5
  x = x - 6
  return buf[x]
}
func alias(x: u32) -> u8 {
  let y = x
  assert y < 11
  x = y + 1
  return buf[x]
}
func other(x: u32, z: u32) -> u8 {
  assert x < 11
  x = z + 1
  return buf[x]
}
func first(x: u32, z: u32) -> u8 {
  let y = x
  assert y < 11
  x = y
  x = z
  return buf[x]
}
func below() -> u8 {
  let k = -1
  return buf[k]
}
func less(k: i32) -> u8 {
  k = 4
  return buf[k - 5]
}
func signed(k: i32, y: i32) -> u8 {
  k = y
  assert y < 12
  return buf[k]
}
func two(x: u32, y: u32) -> u8 {
  return 0 when x + y >= 12
  func read() -> u8 => buf[x + y]
  x = 40
  return read()
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'y' and '11' were compared, but 'x' is assigned on line 15: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '11' were compared, but 'x' is assigned on line 20: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'y' and '11' were compared, but 'x' is assigned on line 26: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

The length of a slice that a variable is given is a number where the value is a `*[N]T`, data whose address is known, or a range of known bounds.

```ents
export memory
data buf = mut [0:u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
data msg: []u8 = "abc"
func whole() -> u8 {
  let s: []u8 = buf
  return s[11]
}
func named() -> u8 {
  let s = msg
  return s[2]
}
func constants() -> u8 {
  let s: []u8 = &[1, 2]
  return s[1]
}
func pointer(x: u8) -> u8 {
  let p = &[x, 1]
  let s: []u8 = p
  return s[0]
}

test "the length of a slice that is given" {
  assert whole() == 11 && named() == 'c' && constants() == 2 && pointer(7) == 7
}
```

A string, and a literal with a part computed where it runs, given where a slice is wanted, give the variable no number: its length is known where the program runs.

```ents
func text() -> u8 {
  let s: []u8 = "abc"
  return s[0]
}
func computed(x: u8) -> u8 {
  let s: []u8 = &[x, 1]
  return s[0]
}
```

```errors
index 0 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
index 0 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

What ended a range is said with the type that keeps it, where every value that the variable is given is one of that type. What a nested function assigns is counted, and what a pattern does.

```ents
func whole(x: u32, z: u32) -> u32#10 { let t = (x % 10, z)  t = t  return t.0 }
func nested(x: u32, z: u32) -> u32#10 {
  let t = (x % 10, z)
  func put() { t.0 = 50 }
  put()
  return t.0
}
func taken(x: u32, z: u32) -> u32#10 {
  let t = (x % 10, z)
  (t, _) = ((50, 50), 1)
  return t.0
}
func one(x: u32, z: u32) -> u32#10 {
  let t = [[x % 10], [z]]
  t[1 - 1][0] = 50
  return t[0][0]
}
```

```errors
cannot assign u32 to u32#10: assigning 't' ends its initial range: write let t: (u32#10, u32) = ... to keep it
cannot assign u32 to u32#10: assigning 't.0' ends its initial range, u32#10: a let with that range in its type keeps it, and is assigned only values in it
cannot assign u32 to u32#10: assigning 't' ends its initial range, u32#10: a let with that range in its type keeps it, and is assigned only values in it
cannot assign u32 to u32#10: assigning 't[1 - 1][0]' ends its initial range, u32#10: a let with that range in its type keeps it, and is assigned only values in it
```

A `data` and a global that write no type hold their values without a range, as a `let` does, and an element of one says which type to write.

```ents
data ids = mut [0:u32, 0, 0, 0]
data one = [(3:u32, 7:u8); 2]
global g = &[1:u32, 7]
func tenth(i: u32#10) -> u32 => i
func f(i: u32#4) -> u32 => tenth(ids[i])
func h(j: u32#2) -> u32 => tenth(one[j].0)
func k() -> u32 => tenth(g[0])
```

```errors
argument 1: cannot assign u32 to u32#10: 'ids' has the plain type of its value; to keep the range, write its type, ids: *mut [4]u32#1
argument 1: cannot assign u32 to u32#10: 'one' has the plain type of its value; to keep the range, write its type, one: *[2](u32#4, u8#8)
argument 1: cannot assign u32 to u32#10: 'g' has the plain type of its value; to keep the range, write its type, g: *[2]u32#8
```

## What a pattern gives its variables

A variable of a pattern in a `let` is in the range that its part of the value has where the `let` runs: the range of a part of a literal, what a register of a variable is known to be at most, and the range a declared type writes.

```ents
export memory
data buf = mut [0:u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
func literal(x: u32, acc: u64) -> u8 {
  let (i, t) = (x & 3, acc)
  return buf[i]
}
func held(x: u32, acc: u64) -> u8 {
  let pair = (x & 3, acc)
  let (i, t) = pair
  return buf[i]
}
func compared(x: u32) -> u8 {
  return 0 when x >= 12
  let (i, t) = (x, x)
  return buf[i]
}
func declared(x: u32) -> u8 {
  let (i, t): (u32#12, u32) = (x & 3, x)
  return buf[i]
}
func nested(x: u32) -> u8 {
  let (i, (j, k)) = (x & 3, (x & 7, x))
  return buf[i] + buf[j]
}

test "a pattern's variables are in the ranges of their parts" {
  assert literal(7, 0) == 3 && held(6, 0) == 2 && compared(11) == 11 && compared(12) == 0
  assert declared(5) == 1 && nested(15) == 10
}
```

It is given no sum, so what is said of the value after the `let` is not said of it, and an assignment ends what the `let` said. The fields of a constructor's type and of a declared type have the ranges those types write and no others, a number that is written has the type it is written with, and a pattern without `let` gives nothing.

```ents
data buf = mut [0:u8; 12]
type P = (a: u32, b: u32)
func assigned(x: u32) -> u8 {
  let (i, t) = (x & 3, x)
  i = 40
  return buf[i]
}
func made(x: u32) -> u8 {
  let (a: i, b: t) = P(x & 3, x & 7)
  return buf[i] + buf[t]
}
func plain(x: u32) -> u8 {
  let (i, t): (u32, u32) = (x & 3, x)
  return buf[i]
}
func other(x: u32) -> u8 {
  let (i, (j, k)) = (x & 3, (x & 7, x))
  return buf[k]
}
func written(x: u32) -> u8 {
  let (i, t) = (5:u32, x)
  return buf[i]
}
func after(x: u32) -> u8 {
  let (i, t) = (x, x)
  return 0 when x >= 12
  return buf[i]
}
func swapped(x: u32, i: u32, t: u32) -> u8 {
  (i, t) = (x & 3, x)
  return buf[i]
}
func more(x: u32) -> u8 {
  let (i, t) = (x & 3, x)
  loop {
    return buf[i] when x > 3
    i += 1
  }
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## What a block's nested functions store

What the nested functions of a block store counts as stored at the first of them, as what they assign counts as assigned there, called or not: what was known of memory before it ends there, and a deferred call written before it reads memory as it is after it.

```ents
data buf = mut [0:u8; 12]
type Cursor = (at: u32)
func keep(v: u8) {}
func a(q: *mut Cursor, cs: *mut [4]u32) -> u8 {
  return 0 when q.at >= 12
  func g() { cs[1] = 12 }
  return buf[q.at]
}
func b(q: *mut Cursor, cs: *mut [4]u32) {
  return when q.at >= 12
  defer keep(buf[q.at])
  func g() { cs[1] = 12 }
}
func c(q: *mut Cursor, x: u32) {
  return when x >= 12
  defer keep(buf[x])
  func g() { x = 40 }
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but what is on line 6 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A call that only computes stores nothing: the constructor of a type, and a builtin. What a loop knows of memory is kept across one.

```ents
export memory
data buf = mut [0:u8; 12]
type Cursor = (at: u32)
data cur = mut Cursor(3)
type R = (n: u32#12, m: u32)
func a(q: *mut Cursor, x: u32) -> u8 {
  return 0 when q.at >= 12 || x >= 12
  let total: u8 = 0
  for i in 2 {
    let r = R(x, i)
    let least = min(q.at, 11)
    total += buf[q.at] + buf[r.n] + buf[least]
  }
  return total
}
test "t" { cur.at = 3  assert a(cur, 4) == 0 }
```

## A part of a variable is its registers

An assignment to a part of a variable that is held in registers (a field of a struct, a part of a tuple, an element of an array written as a number, the length of a slice) writes the registers of that part. What a loop, a nested function or a deferred call knows of the variable's other parts is kept.

```ents
data buf = mut [0:u8; 12]
func keep(v: u8) {}
func a(t: (u32, u32), x: u32) -> u8 {
  assert t.1 < 12
  let total: u8 = 0
  for i in 2 {
    total += buf[t.1]
    t.0 = x
  }
  return total
}
func b(h: (s: []u8, k: u32), t: []u8) -> u8 {
  assert h.k < 12
  let total: u8 = 0
  for i in 2 {
    total += buf[h.k]
    h.s = t
  }
  return total
}
func c(xs: [2]u32, x: u32) -> u8 {
  assert xs[1] < 12
  let total: u8 = 0
  for i in 2 {
    total += buf[xs[1]]
    xs[0] = x
  }
  return total
}
func d(t: (u32, u32), x: u32) -> u8 {
  assert t.1 < 12
  func read() -> u8 => buf[t.1]
  t.0 = x
  return read()
}
func e(t: (u32, u32), x: u32) -> u8 {
  assert t.1 < 12
  func write() { t.0 = x }
  write()
  return buf[t.1] + t.0 as u8
}
func f(t: (u32, u32), x: u32) {
  assert t.1 < 12
  defer keep(buf[t.1])
  t.0 = x
}
test "a part that is written leaves the others as they were" {
  buf[3] = 5
  assert a((0, 3), 2000) == 10
  assert b((s: buf[0..2], k: 3), buf[0..1]) == 10
  assert c([0, 3], 2000) == 10
  assert d((0, 3), 2000) == 5
  assert e((0, 3), 7) == 12
  f((0, 3), 2000)
}
```

What is known of the part that is written ends, as of a variable that is assigned whole. A nested function that assigns a part gives the others back as it took them.

```ents
data buf = mut [0:u8; 12]
func keep(v: u8) {}
func a(t: (u32, u32), x: u32) -> u8 {
  assert t.0 < 12
  let total: u8 = 0
  for i in 2 {
    total += buf[t.0]
    t.0 = x
  }
  return total
}
func c(xs: [2]u32, x: u32) -> u8 {
  assert xs[0] < 12
  let total: u8 = 0
  for i in 2 {
    total += buf[xs[0]]
    xs[0] = x
  }
  return total
}
func d(t: (u32, u32), x: u32) -> u8 {
  assert t.0 < 12
  func read() -> u8 => buf[t.0]
  t.0 = x
  return read()
}
func e(t: (u32, u32), x: u32) -> u8 {
  assert t.0 < 12
  func write() { t.0 = x }
  write()
  return buf[t.0]
}
func f(t: (u32, u32), x: u32) {
  assert t.0 < 12
  defer keep(buf[t.0])
  t.0 = x
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.0' and '12' were compared, but the loop on line 6 assigns 't.0': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'xs[0]' and '12' were compared, but the loop on line 15 assigns 'xs[0]': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 't.0' and '12' were compared, but 't.0' is assigned on line 29: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## The length of a slice made by its names

The length is what is written as `len`, whichever of the two is written first.

```ents
func a(p: [*]u8, n: u32) -> u8 {
  let s: []u8 = (len: n, ptr: p)
  let i = p as u32
  assert i > 0
  return s[i - 1]
}
func b() -> u8 {
  let s: []u8 = (len: 4, ptr: 100 as [*]u8)
  return s[50]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index 50 on []u8 requires 'if let' or '??': a slice's length is only known at run time
```

## What a part is given by its name

A part of a struct in a variable is at most what its own value is, wherever that is written among the others. A number beside a narrower one is that number.

```ents
type Two = (low: u32, high: u32)
func a(x: u32, p: *[12]u8) -> u8 {
  let w: Two = (high: x & 3, low: 13)
  return p[w.low]
}
func b(x: u32, p: *[12]u8) -> u8 {
  let w: (n: u32, two: Two) = (two: (high: x & 3, low: 13), n: 5)
  return p[w.two.low]
}
func c(x: u32, p: *[12]u8) -> u8 {
  let w: (low: u32, mid: u32, high: u32) = (1, high: x & 3, mid: 13)
  return p[w.mid]
}
```

```errors
runtime index on *[12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type Two = (low: u32, high: u32)
func a(x: u32, p: *[12]u8) -> u8 {
  let w: Two = (high: x & 3, low: 13)
  return p[w.high]
}
test "the part is the part" { assert a(7, &[1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]) == 4 }
```

So it is where a part before it is given something that is held in fewer numbers than the part is: an address for a slice, which is an address and a length. The literal may be a branch of an `if`, be repeated, or be a part of another.

```ents
type Item = (tag: []u8, at: u32, kind: u32)
enum E { Nil, One(n: u32) }
data four: *[4]u8 = [1, 2, 3, 4]
func branch(x: u32, c: bool) -> u8 {
  let w: Item = if c { (four, x, x & 3) } else { ("old", x, x & 1) }
  return four[w.at]
}
func third(x: u32, c: bool) -> u8 {
  let w: Item = if c { (four, x, 1) } elif x > 9 { ("old", x, 2) } else { (kind: 3, at: x, tag: four) }
  return four[w.at]
}
func repeated(x: u32) -> u8 {
  let w: [2]Item = [(four, x, x & 3); 2]
  return four[w[1].at]
}
func inside(x: u32, c: bool) -> u8 {
  let w: (item: Item, n: u32) = (if c { (four, x, x & 3) } else { (four, x, 0) }, x)
  return four[w.item.at]
}
func wide(x: u32, b: u8, c: bool) -> u8 {
  let w: (n: u64, s: ?[]u8, e: E, at: u32, k: u32) = if c { (b, four, Nil, x, x & 3) } else { (b, none, One(x), x, 1) }
  return four[w.at]
}
```

```errors
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type Item = (tag: []u8, at: u32, kind: u32)
def new_kind = 1:u32
def old_kind = 2:u32
data marks = mut [0:u8; 4]
data other = mut [0:u8; 64]
func mark(at: u32, new: bool) -> bool {
  let i: Item = if new { ("new", at, new_kind) } else { ("old", at, old_kind) }
  if let p = &marks[i.at] {
    p.* = 7
    return true
  }
  return false
}
test "a mark past the four is left out" {
  assert !mark(20, true) && mark(3, false) && marks[3] == 7
  for b in other { assert b == 0 }
}
```

## The length of a slice is a register of its variable

An assignment to `s.len` or `s.ptr` writes that register of the variable `s`, and no memory. What a nested function, a deferred call or a loop knows of the slice's length ends at an assignment to `s.len`, and what it has read through the slice at one to `s.ptr`, which leaves the length as it is.

```ents
data buf = mut [0:u8; 12]
func keep(v: u8) {}
func a(s: []u8, i: u32) -> u8 {
  assert s.len <= 12
  func gj(j: u32) -> u8 {
    return 0 when j >= s.len
    return buf[j]
  }
  s.len = 40
  return gj(i)
}
func b(s: []u8, i: u32) {
  assert i < s.len
  defer keep(s[i])
  s.len = 1
}
func c(s: []u8) -> u32 {
  let total: u32 = 0
  for i in s.len {
    total += s[i]
    s.len = 1
  }
  return total
}
func d(s: []u8) -> u32 {
  let total: u32 = 0
  for i, x in s {
    total += s[i]
    s.len = 1
  }
  return total
}
func e(s: []u8, t: []u8) -> u8 {
  assert s.len > 0
  assert s[0] < 12
  let total: u8 = 0
  for i in 2 {
    total += buf[s[0]]
    s.ptr = t.ptr
  }
  return total
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but the loop on line 19 assigns 's.len': compare them again before this index
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but the loop on line 27 assigns 's.len': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 's[0]' and '12' were compared, but the loop on line 37 assigns 's': compare them again before this index
```

## A literal after & with a part that is computed

What stands after `&` and is not literals alone is stored into its cell each time it runs: a write of memory, for all of the literal ([checks.md](checks.md), A literal after & is a write).

```ents
data buf = mut [0:u8; 12]
type Pair = (a: u32, b: u32)
func a(x: u32) -> u8 {
  let q: *(u32, u32) = &(0:u32, 3:u32)
  let total: u8 = 0
  for i in 2 {
    assert q.0 < 12
    let p: *(u32, u32) = &(x, 3:u32)
    total += buf[q.0]
    q = p
    x += 2000
  }
  return total
}
func b(x: u32) -> u8 {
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
func c(q: *[2]u32, x: u32) -> u8 {
  assert q[0] < 12
  let p: *[2]u32 = &[x, buf[q[0]] as u32]
  return 0
}
func d(q: *[2]u32, x: u32) -> u32 {
  assert q[0] < 12
  let p = &[buf[q[0]] as u32 + x; 2]
  return p[0]
}
func e(q: *[2]u32, x: u32) -> u32 => buf[q[0] + (&[x, 3])[0..1].len - q[0]] as u32
func f(q: *[2]u32, x: u32) -> u8 {
  assert q[0] < 12
  if (&[x, 3])[0] > 0 { return buf[q[0]] }
  return 0
}
func g(q: *[2]u32, three: u32) -> u8 {
  assert q[0] < 12
  let p: *[2]u32 = &[1, three]
  return buf[q[0]]
}
func h(q: *[2]u32) -> u8 {
  assert q[0] < 12
  let p = &Pair(1, 2)
  return buf[q[0]]
}
func i(q: *[2]u32, x: u32) -> u8 {
  assert q[0] < 12
  defer keep(buf[q[0]])
  let p = &[x, 3]
  return 0
}
func keep(v: u8) {}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.0' and '12' were compared, but what is on line 8 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q[0]' and '12' were compared, but what is on line 20 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q[0]' and '12' were compared, but what is on line 29 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q[0]' and '12' were compared, but what is on line 34 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q[0]' and '12' were compared, but what is on line 40 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q[0]' and '12' were compared, but what is on line 45 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q[0]' and '12' were compared, but what is on line 50 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A `def` stands for its value as it is written ([encantis.md](../docs/encantis.md), 3.1), so a literal of numbers and of defs is laid out when the program is compiled, and writes nothing.

```ents
export memory
data buf = mut [5:u8; 12]
def three = 3
def less = -2
func kept(q: *[2]u32) -> u8 {
  assert q[0] < 12
  let p: *[2]u32 = &[1, three]
  let s: *(u32, i32) = &(three, less)
  return buf[q[0]] + (p[1] + s.0) as u8
}

test "a literal of defs ends no fact" {
  assert kept(&[2, 0]) == 11
}
```

Two reads of memory are two values where something between them writes: a sum does not cancel them.

```ents
data buf = mut [0:u8; 12]
func g(q: *mut [2]u32) -> u32 {
  q[0] = 100
  return 5
}
func a(q: *mut [2]u32) -> u8 => buf[q[0] + g(q) - q[0]]
func b(q: *mut [2]u32, s: *[8]u8, x: u32) -> u8 {
  return buf[q[0] + (if x > 0 { q[0] = 100
    s } else { s })[0..5].len - q[0]]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## A literal's parts are computed one after another

A `let` gives its variable what each part of a literal held where that part was computed. A part computed after it may assign the variable that an earlier part read, or store to the memory it read: the earlier part is the value from before, and what was known of the variable is known of that value, not of the new one.

```ents
data buf = mut [0:u8; 12]
type Cursor = (at: u32)
func settle(c: *mut Cursor) -> u32 {
  c.at = 3
  return 0
}
func ten(i: u32#12) -> u8 => buf[i]
func a(x: u32, c: bool) -> u8 {
  assert x < 12
  let t = (x, (if c { x = 40
    1:u32 } else { 0:u32 }))
  return buf[x]
}
func b(x: u32) -> u8 {
  func h() -> u32 {
    x = 3
    return 0
  }
  let t = (x, h())
  assert x < 12
  return buf[t.0]
}
func c(p: *mut Cursor) -> u8 {
  let t = (p.at, settle(p))
  assert p.at < 12
  return buf[t.0]
}
func d(s: []u8, u: []u8, i: u32) -> u8 {
  func h() -> u32 {
    s = u
    return 0
  }
  let t = (s, h())
  assert i < s.len
  return t.0[i]
}
func e(x: u32) -> u32#12 {
  func k() -> u32 {
    x = 40
    return 12
  }
  assert x < 12
  let t = (x, k())
  return x
}
func f(x: u32, c: bool) -> u8 {
  assert x < 12
  let t = [x, (if c { x = 40
    1:u32 } else { 0:u32 })]
  return buf[x]
}
func g(s: []u8, u: []u8) -> u8 {
  let t = (s[0..], (if u.len == 12 { s = u
    1:u32 } else { return 0 }))
  assert s.len > 5
  return t.0[5]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 10: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u32#12
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 48: compare them again before this index
index 5 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

The earlier part keeps what was known of it, and a part keeps the range it had before it was given to a field of a plain type, in a literal or in a call of the struct's name.

```ents
export memory
data buf = mut [0:u8; 12]
type P3 = (a: u32, b: u32, c: u32)
func a(x: u32, c: bool) -> u8 {
  assert x < 12
  let t = (x, (if c { x = 40
    1:u32 } else { 0:u32 }))
  return buf[t.0] + (x + t.1) as u8
}
func b(n: u32, x: u32) -> u8 {
  let t: P3 = (n, x & 7, x & 3)
  return buf[t.b] + buf[t.c]
}
func c(n: u32, x: u32) -> u8 {
  let t = P3(n, x & 7, x & 3)
  return buf[t.b] + buf[t.c]
}
func d(n: u32, x: u32) -> u8 {
  let t = P3(c: x & 7, a: n, b: x & 3)
  return buf[t.b] + buf[t.c]
}
func e(n: u32, x: u32) -> u8 {
  let t = (c: x & 7, a: n, b: x & 3)
  return buf[t.b] + buf[t.c]
}
test "each part as it was where it was computed" {
  buf[3] = 5
  buf[7] = 2
  assert a(3, true) == 46 && a(3, false) == 8
  assert b(0, 0xff) == 7 && c(0, 0xff) == 7 && d(0, 0xff) == 7 && e(0, 0xff) == 7
}
```

## An array of no elements computes none

`[v; 0]` computes `v` no times, so nothing that `v` would compare, assign or leave by is so after it. With one element or more it is: `v` has run.

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u8 {
  let r: [0]u8 = [(if x < 12 { 1:u8 } else { return 0 }); 0]
  return buf[x]
}
func b(x: u32) -> u8 {
  let r = [[(if x < 12 { 1:u8 } else { return 0 }); 2]; 0]
  return buf[x]
}
func c(x: u32) -> u8 {
  let r = [(if x < 12 { 1:u8 } else { return 0 }); 0]
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## A name that a variant's pattern binds

A name a pattern binds is a variable of its field's type: a field whose type has a range proves an index with it, and a comparison narrows the name as it does any variable.

```ents
enum Step { Stop, Go(n: u32), Turn(by: u32, slot: u32#12) }
data buf = mut [0:u8; 12]
func field(s: Step) -> u8 => if let Turn(_, slot) = s { buf[slot] } else { 9 }
func compared(s: Step) -> u8 {
  if let Go(n) = s {
    if n < 12 { return buf[n] }
  } elif let Turn(by, slot) = s {
    return 2 when by > slot
    return buf[by]
  }
  return 9
}
test "indexes out of a payload" {
  buf[3] = 5
  assert field(Turn(40, 3)) == 5 && field(Go(3)) == 9
  assert compared(Go(3)) == 5 && compared(Go(12)) == 9
  assert compared(Turn(3, 11)) == 5 && compared(Turn(11, 3)) == 2
}
```

The name holds the field as it was where the pattern bound it. Another value for the enum leaves the name what it is, and an assignment to the name ends what a comparison said of it.

```ents
enum Step { Stop, Go(n: u32) }
data buf = mut [7:u8; 12]
func kept(s: Step) -> u8 {
  if let Go(n) = s {
    if n < 12 {
      s = Go(4000)
      return buf[n]
    }
  }
  return 0
}
test "the name keeps its number" { assert kept(Go(3)) == 7 }
```

```ents
enum Step { Stop, Go(n: u32) }
data buf = mut [0:u8; 12]
func f(s: Step, next: u32) -> u8 {
  if let Go(n) = s {
    return 0 when n >= 12
    n = next
    return buf[n]
  }
  return 0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'n' and '12' were compared, but 'n' is assigned on line 6: compare them again before this index
```

What is said of the name a pass of a `while let` binds is said of that pass, and what the body writes ends what was known before the loop.

```ents
enum Step { Stop, Go(n: u32) }
data buf = mut [7:u8; 12]
func walk(s: Step) -> u32 {
  let total: u32 = 0
  while let Go(n) = s {
    if n < 12 { total += buf[n] }
    s = if n > 2 { Go(n - 3) } else { Stop }
  }
  return total
}
test "a pass for each value" { assert walk(Go(13)) == 28 && walk(Stop) == 0 }
```

```ents
enum Step { Stop, Go(n: u32) }
data buf = mut [0:u8; 12]
func f(s: Step, i: u32) -> u8 {
  return 0 when i >= 12
  while let Go(n) = s {
    keep(buf[i])
    i = n
    s = Stop
  }
  return 0
}
func keep(b: u8) {}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and '12' were compared, but the loop on line 5 assigns 'i': compare them again before this index
```

A value of a variant is made and stored nowhere, as a constructor's is: what is known of memory is kept.

```ents
enum Step { Stop, Go(n: u32) }
data buf = mut [7:u8; 12]
data at = mut 3:u32
func f(p: *u32) -> u32 {
  let total: u32 = 0
  return total when p.* >= 12
  for i in 2 {
    let s = Go(i)
    if let Go(n) = s { total += buf[p.*] + n }
  }
  return total
}
test "a variant stores nothing" { assert f(at) == 15 }
```

## A brand read as a number

A brand has no range of its own but the one its declaration writes. What it is read as is a number like any other, and a comparison of that number is said of the variable: it is one register, whatever type it is read as.

```ents
type Slot = brand u32#12
type Id = brand u32
data buf = mut [7:u8; 12]
func declared(s: Slot) -> u8 => buf[s as u32]
func compared(id: Id) -> u8 {
  if (id as u32) < 12 { return buf[id as u32] }
  return 0
}
func made(n: u32) -> u8 {
  return 0 when n >= 12
  let id = n as Id
  return buf[id as u32]
}
test "an id as an index" {
  assert declared(11 as Slot) == 7
  assert compared(3 as Id) == 7 && compared(12 as Id) == 0
  assert made(3) == 7 && made(12) == 0
}
```

```ents
type Id = brand u32
data buf = mut [0:u8; 12]
func f(id: Id) -> u8 {
  return 0 when id as u32 >= 12
  id = (id as u32 + 1) as Id
  return buf[id as u32]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'id as u32' and '12' were compared, but 'id' is assigned on line 5: compare them again before this index
```

An element that always leaves is computed no times either, so what comes after the array runs, and a loop around it goes on.

```ents
global writes: u32 = 0
func f(x: u32) -> u32 {
  let total: u32 = 0
  for i in 3 {
    total += 1
    let v = [(if x == 0 { return total } else { return total }); 0]
  }
  return 100 + total
}
func g(x: u32) -> u32 {
  let total: u32 = 0
  while total < 5 {
    total += 1
    let v: *[0]u32 = &[(if x == 0 { break } else { writes += 1  return 0 }); 0]
  }
  return 100 + total
}
func h(x: u32) -> u32 {
  let total: u32 = 0
  while total < 5 {
    total += 1
    let v = [(if x == 0 { break } else { writes += 1  return total }); 2]
  }
  return 100 + total
}
test "what follows the array is reached" {
  assert f(1) == 103 && g(1) == 105 && writes == 0
  assert h(0) == 101 && h(1) == 1 && writes == 1
}
```

## What a pass of a loop writes

A write in a branch ends what was known for the next pass unless the branch leaves the loop for good, whichever way it goes: a `break` of a `do` or of a loop inside the branch, or around it, goes on in the loop, and so does a `continue` with a label.

```ents
data buf = mut [0:u8; 12]
func a(x: u32, c: bool) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in 3 {
    total += buf[x]
    do {
      if i == 0 { x = 2000  break when c  return 0 }
    }
  }
  return total
}
func b(x: u32, c: bool) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in 3 {
    total += buf[x]
    for j in 2 {
      if i == 0 { x = 2000  if c { break } else { return 0 } }
    }
  }
  return total
}
func c(x: u32, n: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  loop again {
    total += buf[x]
    n -= 1
    if n > 0 {
      for j in 3 {
        if j == 1 { x = 2000  continue again when n > 1  return 0 }
      }
      return 0
    }
    return total
  }
}
func d(x: u32, n: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in n {
    total += buf[x]
    do out {
      if i == 0 {
        for j in 3 { x = 2000  break out when j == n  return 0 }
        return 0
      }
    }
  }
  return total
}
func e(q: *mut (at: u32), c: bool) -> u8 {
  return 0 when q.at >= 12
  let total: u8 = 0
  for i in 3 {
    total += buf[q.at]
    do {
      if i == 0 { q.at = 2000  break when c  return 0 }
    }
  }
  return total
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 5 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 16 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 27 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 42 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.at' and '12' were compared, but the loop on line 56 may write what is in memory: compare them again before this index
```

A `break` in the count of a `for` leaves that loop alone, and a `continue` there computes the count again.

```ents
data buf = mut [0:u8; 12]
func a(x: u32, c: bool) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in 2 {
    total += buf[x]
    for j in (if c { x = 2000  break } else { 2:u32 }) { total += 1 }
  }
  return total
}
func b(x: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in (if x == 7 { total += buf[x]  x = 2000  continue } else { 2:u32 }) { total += 1 }
  return total
}
func c(x: u32, n: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  while n > 0 && (if n == 2 { x = 2000  n -= 1  continue } else { total += buf[x]  true }) { n -= 1 }
  return total
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 5 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 20 assigns 'x': compare them again before this index
```

What is written only where the loop is left for good ends nothing in it, from however deep.

```ents
data buf = mut [0:u8; 12]
func a(x: u32, n: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  loop out {
    total += buf[x]
    n -= 1
    for j in 3 {
      if j == n { x = 2000  break out }
      if j > n { do { x = 2000  break }  return 0 }
    }
  }
  return total
}
func b(x: u32, n: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in n {
    total += buf[x]
    if i == 2 {
      loop inner { x += 1  continue inner when x < 40  break inner }
      return total
    }
  }
  return total + buf[x]
}
func c(x: u32, n: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in n {
    total += buf[x]
    for j in (if i == 3 { x = 2000  return total } else { 2:u32 }) { total += buf[x] }
  }
  return total
}
```

`unreachable` traps, so what is written before it ends nothing after the branch, unless a variable has the name.

```ents
data buf = mut [0:u8; 12]
func a(x: u32, c: bool) -> u8 {
  assert x < 12
  if c { x = 2000  unreachable }
  return buf[x]
}
func b(x: u32, unreachable: u32) -> u8 {
  assert x < 12
  let total: u8 = 0
  for i in 3 { total += buf[x]  if i == 0 { x = 2000  unreachable } }
  return total
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 10 assigns 'x': compare them again before this index
```

## A value is the one that was computed

A part of a pattern, an operand and the length of a range are what they were where they ran, whatever the rest of the expression writes after it.

```ents
data buf = mut [0:u8; 12]
func a(x: u32, y: u32) -> u8 {
  let k = y & 7
  let (i, j) = (x, (if y > 0 { x = k  1:u32 } else { return 0 }))
  return buf[i]
}
func b(x: u32, c: bool) -> u8 {
  let (i, j) = (x, (if c { x = 3  1:u32 } else { x = 4  0:u32 }))
  return 0 when x >= 12
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
data big = mut [7:u8; 4096]
func a(x: u32, c: bool) -> u8 {
  let n = x - (if c { x = 3  buf } else { x = 4  buf })[..1].len
  return 0 when x >= 12
  return buf[n]
}
func b(x: u32, c: bool) -> u8 {
  return 0 when x >= (if c { x = 2000  buf } else { return 0 })[..12].len
  return buf[x]
}
func c(c: bool) -> u8 {
  let s: []u8 = buf[0..4]
  let t = s[(if c { s = big[..]  buf } else { s = big[..]  buf })[..1].len..]
  return 0 when s.len < 1 || 40 >= s.len - 1
  return t[40]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '(if c { x = 2000  buf } else { return 0 })[..12].len' were compared, but 'x' is assigned on line 9: compare them again before this index
index 40 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data buf = mut [0:u8; 12]
func a(x: u32, c: bool) -> u8 {
  return 0 when x >= (if c { x += 1  buf } else { buf })[..12].len
  return buf[x]
}
func b(x: u32, y: u32) -> u8 {
  let i = x
  return 0 when i >= (if y > 0 { x = 2000  buf } else { buf })[..12].len
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '(if c { x += 1  buf } else { buf })[..12].len' were compared, but 'x' is assigned on line 3: compare them again before this index
```

## A value read whole is what it was

A struct or an array that is read whole is read in each of its parts, as memory was then. What writes the place after it, in the same expression, writes another value.

```ents
data buf = mut [0:u8; 12]
data at = mut (a: 3:u32, b: 3:u32)
func put(v: u32) -> u32 { at.a = v  return 1 }
func a_tuple(y: u32) -> u8 {
  let t = (at.*, put(y))
  return if t.0.a < 12 { buf[at.a] } else { 0 }
}
func an_array(y: u32, c: bool) -> u8 {
  let t = [at.*, if c {
    at.a = y
    (1, 2)
  } else { (3, 4) }]
  return if t[0].a < 12 { buf[at.a] } else { 0 }
}
func the_other_way(y: u32, c: bool) -> u8 {
  at.a = y
  let t = [at.*, if c {
    at.a = 3
    (1, 2)
  } else { (3, 4) }]
  return if at.a < 12 { buf[t[0].a] } else { 0 }
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## A deferred call at each way out

A deferred call has run wherever its block is left, by its end, a `break`, a `continue` or a `return`, and what it writes is written there, a part of a variable as well as all of it.

```ents
data buf = mut [0:u8; 12]
func a(x: u32, y: u32) -> u8 {
  let t = (x, y)
  let held: u32 = 0
  do {
    defer min(1:u32, (if y > 0 { t.0 = 2000  1:u32 } else { 0:u32 }))
    held = t.0
    break
  }
  return 0 when held >= 12
  return buf[t.0]
}
func b(x: u32, y: u32) -> u8 {
  let t = (x, y)
  let held: u32 = 0
  for i in 2 {
    defer min(1:u32, (if y > 0 { t.0 = 2000  1:u32 } else { 0:u32 }))
    held = t.0
    continue
  }
  return 0 when held >= 12
  return buf[t.0]
}
func c(x: u32, y: u32) -> u8 {
  func far() { x = 2000 }
  let held: u32 = 0
  do out {
    defer far()
    held = x
    do { break out when y > 0 }
  }
  return 0 when held >= 12
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## The elements of a literal run in order

What an element of a literal compares is known in the ones after it and not in the ones before it, also in memory and with a type written, where one element is a constant or a call and another is a literal of its own.

```ents
data buf = mut [0:u8; 12]
type P = (a: u32, b: u32)
func both(a: u32, b: u32) -> P => (a, b)
func a(x: u32) -> u32 {
  let l: *[2]u32 = &[buf[x] as u32, (if x < 12 { 1:u32 } else { return 0 })]
  return l[0]
}
func b(x: u32) -> u32 {
  let l: *[2]P = &[(buf[x] as u32, 1), both((if x < 12 { 1:u32 } else { return 0 }), 1)]
  return l[0].a
}
func c(x: u32) -> u32 {
  assert x < 12
  let l: *[2]P = &[both((if x == 3 { x = 2000  1:u32 } else { 2:u32 }), 1), (buf[x] as u32, 1)]
  return l[1].a
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 14: compare them again before this index
```

A repeat runs its element again for each one, so what the element writes ends what was known before it; and one of no elements runs it not at all, so its element says nothing.

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u32 {
  assert x < 12
  let l: *[3]u32 = &[(if buf[x] == 0 { x = 2000  1:u32 } else { 0:u32 }); 3]
  return l[0]
}
func b(x: u32) -> u32 {
  assert x < 12
  let l: []u32 = &[(if buf[x] == 0 { x = 2000  1:u32 } else { 0:u32 }); 3]
  return l.len
}
func c(x: u32) -> u8 {
  let l: *[0]u32 = &[(if x < 12 { 1:u32 } else { return 0 }); 0]
  return buf[x]
}
func d(x: u32) -> u8 {
  let l: []u32 = &[(if x < 12 { 1:u32 } else { return 0 }); 0]
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 4: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 9: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A part of a literal in memory is stored before the next one runs, and a pointer may be to that very cell, so nothing that a part says of memory is known in the next.

```ents
data buf = mut [0:u8; 12]
data first: *[3]u32 = [0, 5, 0]
type T = (a: u32, b: u32, c: u32)
func a(q: *[3]u32, x: u32) -> *[3]u32 {
  return &[(if q[1] < 12 { 1:u32 } else { return q }), x, buf[q[1]] as u32]
}
func b(q: *T, x: u32) -> *T {
  let r: *T = &(a: (if q.b < 12 { 1:u32 } else { return q }), b: x, c: buf[q.b] as u32)
  return r
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

The address of a literal is a number that nothing is known of, whatever is known of its elements.

```ents
data buf = mut [0:u8; 12]
type P = (a: u32, b: u32)
func a(x: u32) -> u8 {
  let l = &[x & 7, x & 3]
  return buf[l as u32]
}
func b(x: u32) -> u8 {
  let l: *P = &(x & 7, x & 3)
  let n = l as u32
  let m: u32#12 = n
  return buf[m]
}
func c(x: u32) -> u8 {
  let l: *[2]u32 = &[1, x & 7]
  let i: u32#12 = l as u32
  return buf[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u32#12
cannot assign u32 to u32#12
```

## Code that control does not reach

It is read as if what is before it had gone on: what was known there is known, and what it says and writes counts for nothing that runs. A loop still lets go of what such code in it writes.

```ents
data buf = mut [0:u8; 16]
func a(k: u32) -> u8 {
  assert k < 12
  return 1
  return buf[k]
}
func b(k: u32) -> u8 {
  return 1
  if k < 12 { return buf[k] }
  while k < 12 { buf[k] = 1  k += 1 }
  for i in 12 { buf[i] = 1 }
  return 2
}
func c(k: u32) -> u8 {
  assert false
  loop { k = (if k == 1 { 3 } else { keep(k) })  break when k > 9 }
  return buf[k & 7]
}
func keep(k: u32) -> u32 => k
func d(x: u32) -> u8 {
  let k: u32 = x & 15
  loop { }
  return buf[k]
}
func e(x: u32, c: bool) -> u8 {
  let k: u32 = x & 15
  if c { k = 40  return 3 } else { return 4 }
  return buf[k]
}
func f(k: u32) -> u8 {
  assert k < 12
  unreachable
  return buf[k]
}
```

```ents
data buf = mut [0:u8; 12]
func a(k: u32) -> u8 {
  assert k < 12
  return 1
  k = 40
  return buf[k]
}
func b(k: u32) -> u8 {
  return 1
  if k < 12 { k += 1  return buf[k] }
  return buf[k]
}
func c(k: u32, c: bool) -> u8 {
  assert k < 12
  loop { return buf[k] when c  return 1  k = 40 }
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'k' and '12' were compared, but 'k' is assigned on line 5: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'k' and '12' were compared, but 'k' is assigned on line 10: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'k' and '12' were compared, but the loop on line 15 assigns 'k': compare them again before this index
```

## A captured variable in a deferred call

It is the variable of the function around, also where the deferred call is the first to read it.

```ents
data buf = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
global seen: u32 = 0
func keep(v: u8) { seen += v as u32 }
func b(x: u32) -> u8 {
  return 0 when x >= 12
  func g() -> u8 {
    defer keep(buf[x])
    keep(buf[x])
    return 1
  }
  return g()
}
test "read where it runs, and before" { assert b(3) == 1 && seen == 8 }
```

## A compound assignment proves what its plain form does

The value on the right has the range that it has by itself, and a variable the one it is known to have. What is in memory is read before the value is computed, so what was compared with it holds.

```ents
type R = (n: u32#10, m: u32)
func scaled(j: u32#2) -> u32#10 {
  let i: u32#10 = 3
  i *= j
  return i
}
func summed(x: u32, y: u32) -> u32 {
  let a: u32#16 = y % 4
  a += x % 4
  return a
}
func after(i: u32#10, j: u32#2) -> u32#10 {
  assert i < 5
  i += j
  return i
}
func drain(p: *mut R) -> u32 {
  let n = 0:u32
  while p.n > 0 {
    p.n -= 1
    n += 1
  }
  return n
}
func less(p: *mut R, k: u32) { if k <= p.n { p.n -= k } }
func each(xs: *mut [4]u32#10, i: u32#4) { if xs[i] > 0 { xs[i] -= 1 } }
data r = mut R(7, 0)
data xs: *mut [4]u32#10 = mut [1, 0, 9, 3]
test "each stays in its range" {
  assert scaled(1) == 3 && summed(7, 6) == 5 && after(4, 1) == 5
  less(r, 9)
  less(r, 3)
  assert r.n == 4 && drain(r) == 4 && r.n == 0
  each(xs, 0)
  each(xs, 0)
  each(xs, 2)
  assert xs[0] == 0 && xs[2] == 8
}
```

What the value itself writes to that place comes after it was read, and what was compared with it before is not known of what is there then.

```ents
type R = (n: u32#10, m: u32)
func more(j: u32#5) {
  let i: u32#10 = 3
  i *= j
}
func twice(p: *mut R) {
  if p.n > 0 {
    p.n -= 1
    p.n -= 1
  }
}
func between(p: *mut R, q: *mut R) {
  if p.n > 0 {
    q.n = 0
    p.n -= 1
  }
}
```

```errors
cannot assign u32#37 to u32#10 (the result of '*=')
cannot assign u32 to u32#10 (the result of '-=')
cannot assign u32 to u32#10 (the result of '-=')
```

## A difference, and a number below zero

A difference is at most what is above it less what it takes away, where what it takes away is known to be the smaller: by a comparison, or by what each side is at least and at most.

```ents
data buf = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
func a(x: u32, y: u32) -> u8 {
  return 0 when x >= 12 || x < 3
  return buf[x - (y & 3)]
}
func b(x: u32, y: u32) -> u8 {
  assert x < 12 && x >= 3
  let i = x - y % 4
  return buf[i]
}
func c(x: u32, y: u32) -> u8 {
  assert x < 12 && x > 2
  let k: u32#4 = y & 3
  return buf[x - k]
}
test "what is taken away is the smaller" { assert a(3, 3) == 1 && a(11, 4) == 12 && b(3, 7) == 1 && c(4, 1) == 4 }
```

```ents
data buf = mut [0:u8; 12]
func a(x: u32, y: u32) -> u8 {
  assert x < 12 && x >= 2
  return buf[x - (y & 3)]
}
func b(x: u32, y: u32) -> u8 {
  assert x < 12
  return buf[x - (y & 3)]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A signed variable that was given a number is that number in a proof, below zero as well.

```ents
data buf = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
func a() -> u8 {
  let k: i32 = -3
  return buf[k + 5]
}
func b() -> u8 {
  let k: i32 = -3
  return buf[8 - k]
}
func c() -> u8 {
  let k: i32 = -3
  return buf[k * -1]
}
test "a number below zero" { assert a() == 3 && b() == 12 && c() == 4 }
```

```ents
data buf = mut [0:u8; 12]
func a() -> u8 {
  let k: i32 = -3
  return buf[k]
}
func b() -> u8 {
  let k: i32 = -3
  return buf[k + 2]
}
func c() -> u8 {
  let k: i32 = -3
  return buf[9 - k]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A constant that is taken away or added is as large as it is written, up to the largest of its type.

```ents
func a(s: []u8) -> u8 {
  assert s.len >= 4294967295:u32
  return s[s.len - (4294967295:u32)]
}
func b(s: []u8, i: u32) -> u8 {
  assert i >= 3000000000 && i <= s.len
  return s[i - 3000000000]
}
func c(s: []u8, i: u32) -> []u8 {
  assert i < 3 && i + 3000000000 <= s.len
  return s[i..i + 3000000000]
}
```

```ents
func a(s: []u8) -> u8 {
  assert s.len >= 4294967294:u32
  return s[s.len - (4294967295:u32)]
}
func b(s: []u8, i: u32) -> u8 {
  assert i >= 2999999999 && i <= s.len
  return s[i - 3000000000]
}
func c(s: []u8, i: u32) -> u8 {
  assert i < 2000000000 && i + 3000000000 <= s.len
  return s[i]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## What two paths know, and what may wrap

After an `if`, a variable is at most what the looser of the paths says, and at least what the looser says.

```ents
data digits = [0:u8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31]
global seen: u32 = 0
func most(x: u32) -> u8 {
  if x < 12 { seen += 1 } elif x < 32 { seen += 2 } else { return 100 }
  return digits[x]
}
func least(x: u32) -> u8 {
  return 100 when x > 31
  if x >= 20 { seen += 1 } elif x >= 3 { seen += 2 } else { return 100 }
  return digits[x - 3]
}
func left(x: u32, c: bool) -> u8 {
  return 100 when x >= 32
  loop {
    if c && x < 12 { break }
    break when x < 20
    return 101 when x > 30
    break
  }
  return digits[x]
}
func or(x: u32, y: u32) -> u8 {
  return 100 when x >= 12 && (y > 3 || x >= 32)
  return digits[x & 31]
}
test "each path is as likely" {
  assert most(30) == 30 && most(3) == 3 && most(40) == 100
  assert least(5) == 2 && least(25) == 22 && least(2) == 100
  assert left(30, true) == 30 && left(3, true) == 3 && left(31, true) == 101
  assert or(30, 0) == 30 && or(30, 4) == 100
}
```

```ents
data buf = mut [0:u8; 12]
data big = mut [0:u8; 40]
func most(x: u32, c: bool) -> u8 {
  if x < 12 { buf[x] = 1 } elif x < 40 { big[x] = 1 } else { return 0 }
  return big[x] + buf[x]
}
func least(x: u32, c: bool) -> u8 {
  return 0 when x > 31
  if x >= 20 { buf[x - 20] = 1 } elif x >= 3 { big[x - 3] = 1 } else { return 0 }
  return big[x - 3] + buf[x - 20]
}
func one(x: u32, c: bool) -> u8 {
  if c && x >= 12 { return 0 }
  return buf[x]
}
```

```errors
index type u32#40 may exceed *mut [12]u8 bounds (max index 39 >= 12) — narrow the index range to fit, or use '??'
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

An operator whose result may wrap says nothing of its result.

```ents
data table = mut [0:u8; 256]
func sum(x: u8) -> u8 => table[(x & 240) + 100]
func twice(x: u8#200) -> u8 => table[x + x]
func both(x: u8, y: u8) -> u8 => table[(x & 240) + (y & 48)]
func product(x: u8, y: u8) -> u8 => table[(x & 15) * (y & 31)]
func scaled(x: u8) -> u8 => table[(x & 64) * 5]
func taken(x: u8#4) -> u8 => table[1 - x]
func less(x: u8#200, y: u8#100) -> u8 => table[x - y]
func shifted(x: u8) -> u8 {
  assert x + 4 < 12
  return table[x]
}
test "what wraps" {
  for i in 256 { table[i] = i }
  assert sum(0) == 100 && sum(240) == 84
  assert twice(199) == 142 && twice(3) == 6
  assert both(208, 0) == 208 && both(240, 48) == 32
  assert product(15, 17) == 255 && product(15, 31) == 209
  assert scaled(64) == 64 && scaled(0) == 0
  assert taken(3) == 254 && taken(1) == 0
  assert less(3, 99) == 160 && less(199, 0) == 199
  assert shifted(255) == 255 && shifted(3) == 3
}
```

```ents
data buf = mut [0:u8; 12]
func a(p: [*]u8, i: u32, n: u32) -> u8 {
  return 0 when i > n
  let s = p[0..n + 4]
  return s[i]
}
func b(p: [*]u8, i: u32, n: u32) -> u8 {
  return 0 when i > n || n > 100
  let s = p[0..n + 4]
  return s[i]
}
func c(x: u32) -> u8 {
  return 0 when x + 4 >= 12
  return buf[x + 4] + buf[x]
}
func d(p: [*]u8, i: u32, n: u32#4294967294) -> u8 {
  return 0 when i > n
  let s = p[0..n + 4]
  return s[i]
}
func e(p: [*]u8, i: u32, n: u32#4294967293) -> u8 {
  return 0 when i > n
  let s = p[0..n + 3]
  return s[i]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A number is below itself and one more only where that sum does not wrap. For a `y` of 0xFFFFFFFF, `y + 1` is 0: the range `s[..y + 1]` is empty, and `r[y]` would read `s[0xFFFFFFFF]`. Where `y` is known to be less, the sum is more than `y`, and the index is proven.

```ents
func f(s: []u8, y: u32) -> u8 {
  return 0 when y + 1 > s.len
  let r = s[..y + 1]
  return r[y]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func f(s: []u8, y: u32) -> u8 {
  return 0 when y >= 1000 || y + 1 > s.len
  let r = s[..y + 1]
  return r[y]
}
func above(y: u32) -> u32 => y + 1

test "a sum above a number that is known" { assert f("abc", 2) == 'c' && f("abc", 3) == 0 && above(0xFFFFFFFF) == 0 }
```

What is computed in a narrow type is no sum of its operands: it wraps where that type ends. For an `a` of 0, `a - 1` is 255 in a `u8`, and one more in a `u32` is 256 and not `a`: the index would read `p[256]` of twelve bytes. So what is known of `a` says nothing of it.

```ents
func g(a: u8, p: *[12]u8) -> u8 {
  return 0 when a >= 12
  return p[((a - 1) as u32) + 1]
}
```

```errors
runtime index on *[12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func wrapped(a: u8) -> u32 {
  let i: u32 = a - 1
  return i + 1
}
func g(a: u32, p: *[12]u8) -> u8 {
  return 0 when a >= 12 || a < 1
  return p[(a - 1) + 1]
}
data abc = "abcdefghijkl"

test "a difference in a narrow type, and one in a u32" { assert wrapped(0) == 256 && wrapped(5) == 5 && g(3, abc) == 'd' && g(0, abc) == 0 }
```

## Which comparison an error names

The one that was made of the value before the write, and is known where the error is; of several, the one that said most.

```ents
data buf = mut [0:u8; 12]
func a(x: u32) -> u8 {
  assert x < 12
  let y = x
  x = 40
  assert y < 11
  return buf[x]
}
func b(x: u32) -> u8 {
  assert x < 12
  if x == 3 { x = 40 }
  return buf[x]
}
func c(x: u32) -> u8 {
  assert x < 9
  assert x < 12
  x += 1
  return buf[x]
}
func d(x: u32) -> u8 {
  let y = 0:u32
  y = x
  x = 40
  assert y < 11
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 5: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 11: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '9' were compared, but 'x' is assigned on line 17: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

It names it too where the index has a range that is too wide without it, and the write is the condition's where a later `elif` makes it, by the line of that condition.

```ents
data xs = mut [0:u32; 10]
type R = (n: u32, size: u32#20)
func k() { }
func f(p: *R) -> u32 {
  return 0 when p.size >= 10
  k()
  return xs[p.size]
}
func g(i: u32, p: ?*u32) -> u32 {
  func bump() -> ?*u32 {
    i = 100
    return p
  }
  if i >= 10 {
    return 0
  } elif let q = bump() {
    return xs[i]
  }
  return 0
}
```

```errors
index type u32#20 may exceed *mut [10]u32 bounds (max index 19 >= 10) — narrow the index range to fit, or use '??'. 'p.size' and '10' were compared, but what is on line 6 may write what is in memory: compare them again before this index
'i' and '10' were compared, but 'i' is assigned on line 16: compare them again before this index
```

## The range a value has where it is converted, joined and given on

A number that is known is its own range: a constant computed of typed constants, an element or a part of a literal of them, and what `min` or `max` gives of them. So nothing is masked where one is converted to a narrower type. The `abs` of an unsigned number is the number, with its range.

```ents
func a() -> u8 {
  let v = 2:u32 % 7
  return v to u8
}
func b() -> u16 => [1:u32, 1:u32][1] to u16
func c() -> u16 => ([1:u32, 1:u32][1] to u16).min(0)
func d(i: u32) -> u8 => abs(i % 100) to u8
func e() -> u8 => [200:u32][0] to u8
test "each is its number" {
  assert a() == 2 && b() == 1 && c() == 0 && d(250) == 50 && e() == 200
}
```

```ents
func a() -> u8 {
  let v = 2:u32 % 7
  return v as u8
}
func b() -> u16 => 1
func d(i: u32) -> u8 => (i % 100) as u8
```

```ents same-wasm
func a() -> u8 {
  let v = 2:u32 % 7
  return v to u8
}
func b() -> u16 => [1:u32, 1:u32][1] to u16
func d(i: u32) -> u8 => abs(i % 100) to u8
```

A `let` of a tuple or an array gives each part of its variable the range that the part has in the value, up to the first assignment: the range of the type, of a copy too, and of a value given to a type with a wider one.

```ents
type S = (k: u32#4, a: [2]u32#4)
data t: *[4]u32 = [10, 20, 30, 40]
func copy(s: (u32#4, u32)) -> u32 {
  let a = s
  let (b, _) = s
  let c = (a, 1)
  return t[a.0] + t[b] + t[c.0.0]
}
func part(s: S) -> u32 {
  let a = s.a
  return t[a[1]]
}
func one(n: u32) -> u32 {
  let v = [n & 3]
  let w = ((k: n & 3), 1:u32)
  let x = [w]
  return t[v[0]] + t[w.0.k] + t[x[0].0.k]
}
func wider(p: (u32#4, u32)) -> u32 {
  let v: (u32#8, u32) = p
  let w: (u32, u32) = p
  return t[v.0] + t[w.0]
}
test "each is an index of the array" {
  assert copy((3, 0)) == 120 && part((0, [0, 3])) == 40 && one(7) == 120 && wider((1, 9)) == 40
}
```

```ents
data t: *[4]u32 = [10, 20, 30, 40]
func past(s: (u32#8, u32)) -> u32 {
  let a = s
  return t[a.0]
}
func written(s: (u32#4, u32)) -> u32 {
  let a = s
  a.0 = 9
  return t[a.0]
}
func whole(s: (u32#4, u32)) -> u32 {
  let a = s
  a = (9, 9)
  return t[a.0]
}
func declared(s: (u32#4, u32)) -> u32 {
  let (a, b): (u32, u32) = s
  return t[a] + b
}
```

```errors
index type u32#8 may exceed *[4]u32 bounds (max index 7 >= 4) — narrow the index range to fit, or use '??'
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'a.0' ends its initial range, u32#4: a let with that range in its type keeps it, and is assigned only values in it
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }): assigning 'a' ends its initial range, u32#4: a let with that range in its type keeps it, and is assigned only values in it
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A variable of several registers has the range that each of them has where it is read: given to a type with ranges, given on, and among the members of a set.

```ents
data buf = mut [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
func take(p: (u32#3, u32)) -> u8 => buf[p.0]
func pair(p: [2]u32#4) -> u8 => buf[p[0]] + buf[p[1]]
func a(x: u32) -> u8 {
  let d = (x % 3, x)
  let e = d
  return take(e) + take(d)
}
func b(x: u32, y: u32) -> u8 {
  let d = [x & 3, y & 1]
  return pair(d)
}
func c(x: u32, y: u32) -> u8 {
  let d = (x, y)
  return 0 when d.0 >= 3
  return take(d)
}
func e(x: u32, y: u32, far: bool) -> u8 {
  let d = ((x % 3, y), 1:u8)
  return take(if far { d.0 } else { (1, y) })
}
test "each part is in its range" {
  assert a(5) == 6 && b(7, 3) == 6 && c(2, 1) == 3 && c(3, 1) == 0
  assert e(4, 9, true) == 2 && e(5, 9, true) == 3 && e(5, 9, false) == 2
}
```

```ents
func take(p: (u32#3, u32)) -> u32 => p.0
func c(x: u32, y: u32) -> u32 {
  let d = (x, y)
  let e = take(d)
  return 0 when d.0 >= 3
  d.0 += 1
  return take(d) + e
}
```

```errors
argument 1: cannot assign (u32, u32) to (u32#3, u32)
argument 1: cannot assign (u32, u32) to (u32#3, u32)
```

A type with a name says what its parts are, and keeps its name where nothing more is known of the value.

```ents
type P = (a: u32#12, b: u32)
type B = u32#12
func a(p: P, q: (a: B, b: u32), z: B, y: B) -> u32 {
  let a: bool = p
  let b: bool = p.a
  let c: bool = q
  let d: bool = q.a
  let f = q
  let g: bool = f
  if z < 5 { let h: bool = z }
  if z < 14 { let h: bool = z }
  z = 3
  let i: bool = z
  z = y
  let j: bool = z
  let k: bool = (if z == y { z } else { 3 })
  return 0
}
```

```errors
cannot assign P to bool
cannot assign u32#12 to bool
cannot assign (a: B, b: u32) to bool
cannot assign B to bool
cannot assign (a: u32#12, b: u32) to bool
cannot assign u32#5 to bool
cannot assign B to bool
cannot assign B to bool
cannot assign B to bool
cannot assign B to bool
```

The elements of an array literal agree on a type before the array is given to a written one. So a variable holds a constant element as what the elements agreed on, and each that is computed with its own range.

```ents
func a(c: u32, w: *[4]u8) -> u8 {
  let t: [3]u32 = [c & 1, 3, 0]
  return w[t[2]]
}
func b(c: u32, w: *[2]u8) -> u8 {
  let t: [2]u32 = [c & 1, 0]
  t[0] = 9
  return w[t[1]]
}
func d(c: u32, w: *[2]u8) -> u8 {
  let t: [2][2]u32 = [[c & 1, 0], [0, 1]]
  return w[t[1][0]]
}
func e(c: u32, w: *[2]u8) -> u8 {
  let t: [2](u32, u32) = [(c & 1, 0), (0, 1)]
  return w[t[1].0]
}
```

```ents
func a(c: u32, w: *[2]u8) -> u8 {
  let t: [3]u32 = [c & 1, 3, 0]
  return w[t[2]]
}
func b(c: u32, w: *[2]u8) -> u8 {
  let t: [2]u32 = [c & 1, 0]
  t[1] = 9
  return w[t[1]]
}
func d(c: u32, w: *[2]u8) -> u8 {
  let t: [2][2]u32 = [[c & 1, 0], [7, 1]]
  return w[t[1][1]]
}
func e(c: u32, w: *[2]u8) -> u8 {
  let t: [2](u32, u32) = [(c & 1, 0), (0, 1)]
  return w[t[1].1]
}
```

```errors
index type u32#4 may exceed *[2]u8 bounds (max index 3 >= 2) — narrow the index range to fit, or use '??'
runtime index on *[2]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#8 may exceed *[2]u8 bounds (max index 7 >= 2) — narrow the index range to fit, or use '??'
runtime index on *[2]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

An index that is picked out of a literal and is a constant is that constant, where nothing of the others is left to run.

```ents
func a(c: u32, w: *[4]u32) -> u32 => w[[c & 1, 2][1]]
func b(c: u32, w: *[4]u32) -> u32 => w[[c & 1, 0][1]]
func d(c: u32, w: [*]u32) -> [*]u32 => w + (c, 2).1
```

```ents same-wasm
func a(c: u32, w: *[4]u32) -> u32 => w[2]
func b(c: u32, w: *[4]u32) -> u32 => w[0]
func d(c: u32, w: [*]u32) -> [*]u32 => w + 2
```

## A member of a set meets the place as what it is

The members of a set agree on a type, and the set is then given to its place. Each member is converted to the place from its own type, whatever it agreed on, so the one that does not fit is the one that is refused.

```ents
global g: [4]u8 = [4:u8, 1, 1, 1:i32]
func a(j: u32, c: u32) -> u32 {
  let v = (0:u16, 0:u32)
  for i in 4 {
    v = if c == 1 { (i, 1) } elif c == 2 { (i, i) } else { (j, 1) }
  }
  return v.0
}
func b(a: u8, b: i32, c: bool) -> u8 {
  let x: (u8, u8) = if c { (a, 1) } else { (1, b) }
  let y: [2]u8 = [a, b]
  return x.0 + y[0]
}
```

```errors
cannot assign i32 to u8
cannot assign u32 to u16
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign i32 to u8
```

A struct, a tuple or an array that is a value is no wider one, by a set or by its place. A range is no width: a part may be of the type there but for its range, which fits, and all of them may be of types that hold the same numbers, as a `u16` and a `u32#65536` do.

```ents
type P = (lo: u16, hi: u16)
func p(w: u16) -> P => (w, w)
func f(c: bool, w: u16) -> u32 {
  let sum = 0:u32
  for i in 4 {
    let v: P = if c { p(w) } else { (lo: i, hi: 1) }
    let k: [2]P = [p(w), (lo: i, hi: 1)]
    sum += v.lo as u32 + k[1].lo as u32
  }
  let d = (lo: w % 3, hi: w)
  let e: P = d
  let l: P = if c { d } else { e }
  return sum + e.lo as u32 + l.lo as u32
}
test "each is given as it is" {
  assert f(true, 5) == 30 && f(false, 5) == 16
}
```

```ents
type P = (lo: u16, hi: u16)
func f(c: bool, w: u16, x: u32) -> u32 {
  for i in 4 {
    let v: (lo: u32, hi: u16) = if c { P(w, w) } else { (lo: i, hi: 1) }
  }
  let u: P = if c { P(w, w) } else { (lo: x, hi: 1) }
  let d = (lo: w % 3, hi: w)
  let e: (lo: u32#4, hi: u16) = d
  return u.lo as u32
}
```

```errors
cannot convert P to (lo: u32, hi: u16) implicitly: convert its fields
cannot convert P to (lo: u32, hi: u16) implicitly: convert its fields
cannot convert (lo: u16#3, hi: u16) to (lo: u32#4, hi: u16) implicitly: convert its fields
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

## Below a variable that was given 0

Nothing is below 0, so nothing runs after `return when i >= n` for an `n` that was given 0, and what is read there is as proven as after `return when i >= 0`.

```ents
data buf = [0:u8; 12]
func constant(i: u32) -> u8 { return 0 when i >= 0  return buf[i] }
func variable(i: u32) -> u8 { let n = 0:u32  return 0 when i >= n  return buf[i] }
func length(i: u32) -> u8 { let s: []u8 = buf[..0]  return 0 when i >= s.len  return buf[i] }
func viewed(i: u32) -> u8 { let s: []u8 = buf[..3]  return 0 when i >= s.u32.len  return buf[i] }
```

## A trap in what may not run

What traps ends the path it is on and no other. The condition of an `elif` runs only where those before it were false, and what is right of a `??`, an `&&` or an `||` only where the left side asks for it: a trap there says nothing of the way past it.

```ents
data buf = mut [0:u8; 12]
func elif_condition(c: bool, d: bool, x: u32) -> u8 {
  if x >= 12 { return 0 }
  if d {
    if c { x = 2000 } elif x / (0:u32) > 1 { x = 1 }
  }
  return buf[x]
}
func of_a_value(c: bool, d: bool, x: u32) -> u8 {
  assert x < 12
  if d {
    let k = if c { x = 2000  1:u32 } elif x / (0:u32) > 1 { 2 } else { 3 }
    x += k
  }
  return buf[x]
}
func fallback(s: []u8, d: bool, i: u32, x: u32) -> u8 {
  assert x < 12
  if d {
    let k = s[i] ?? ((1:u32 / (0:u32)) & 7)
    x = 2000
  }
  return buf[x]
}
func right_side(c: bool, d: bool, x: u32) -> u8 {
  assert x < 12
  if d {
    let z = c && x / (0:u32) > 1
    x = 2000
  }
  return buf[x]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 5: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 12: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 21: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 29: compare them again before this index
```

Nor does it give a variable a value that no path past it has given.

```ents
data buf = mut [0:u8; 12]
func in_an_arrow(c: bool, x: u32) -> u32 => if c {
  do {
    let k: u32 = x * 1000
    buf[k & 7] = 7
  }
  let k: u32#12
  buf[k] as u32
} else {
  0
}
func after(s: []u32, x: u32, d: bool) -> u8 {
  let k: u32#12
  let z = s[0] ?? x / (0:u32)
  if d { return buf[k] }
  return 0
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
'k' may be unassigned here: assign it on every path before reading it
```

## What a join does not know

What holds after an `if` is what holds on each way past it. A number is at least the smaller of what it was at least, and at most the larger of what it was at most.

```ents
data buf = mut [0:u8; 12]
data four = [0:u8, 0, 0, 0]
func least(c: bool, x: u32, y: u32) -> u8 {
  assert x >= 1 && x < 12
  assert y >= 5 && y < 12
  let k: u32 = 6
  if c { k = x } else { k = y }
  return buf[k - 5]
}
func most(c: bool, x: u32, y: u32) -> u8 {
  assert x < 4
  let k: u32 = 0
  if c { k = x } else { k = y }
  return four[k]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

An order is known where every way past knows it, and memory is as it was where none stored to it.

```ents
data buf = mut [0:u8; 12]
data cur = mut (at: 3:u32)
func order(x: u32, s: []u8) -> u8 {
  if x < s.len { } elif x <= s.len { } else { return 0 }
  return s[x]
}
func stored(c: bool) -> u8 {
  assert cur.at < 12
  if c { } else { cur.at = 2000 }
  return buf[cur.at]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'cur.at' and '12' were compared, but what is on line 9 may write what is in memory: compare them again before this index
```

A global is the number it was where no way past wrote it. Here one may have, so whether the two counts are one is tested.

```ents
data dst = mut [0:u8; 12]
data src = mut [7:u8; 3]
global g: u32 = 9
func f(c: bool, s: []u8) {
  dst[..g] = (if c { s } else { g = 3  s })[..g]
}
test "as many as there were" {
  g = 3
  f(false, src)
  assert dst[2] == 7 && dst[3] == 0
}
```

A length counts elements of a size, and so many bytes as fit in an address. A number that is one of two lengths counts elements of the smaller size, so many of the larger size may be more bytes than that, which is tested.

```ents
data few = mut [0:u8; 12]
data words = mut [1:u64, 2, 3, 4]
func f(c: bool, a: []u64, b: []u8, p: [*]mut u64, q: [*]u64) {
  let k = a.len
  if c { k = b.len }
  p[..k] = q[..k]
}
test "two are copied" {
  f(true, words[..1], few[..2], words.ptr, words.ptr + 2)
  assert words[0] == 3 && words[1] == 4
}
```

A sum that may pass its type is no larger number, and a difference that may be below 0 is no smaller one.

```ents
data buf = mut [0:u8; 12]
func past(p: [*]u8, i: u32, n: u32) -> u8 {
  let s = p[..n + 1]
  assert i <= n
  return s[i]
}
func below(i: u32) -> u8 {
  assert i < 12
  return buf[i - 1]
}
func below_the_length(p: []u8, i: u32) -> u8 {
  assert i <= p.len
  return p[i - 1]
}
```

```errors
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## A variable named `unreachable`

`unreachable` is a name, and a variable of that name hides the trap from where it is declared to the end of its block.

```ents
data buf = mut [0:u8; 12]
func in_the_loop(x: u32) -> u32 {
  let t: u32 = 0
  assert x < 12
  for i in 3 {
    let unreachable: u32 = 5
    if i == 0 { x += 2  unreachable }
    t += x
  }
  return t
}
func in_the_block(x: u32) -> u32 {
  let t: u32 = 0
  for i in 3 {
    if i == 0 { let unreachable: u32 = 5  x += 2  unreachable }
    t += x
  }
  return t
}
func as_a_value(c: bool) -> u32 {
  let r = if c { let unreachable: u32 = 5  unreachable } else { 3 }
  return r
}
func a_parameter(unreachable: u32, c: bool) -> u32 {
  if c { unreachable }
  return unreachable + 1
}
test "is a variable" {
  assert in_the_loop(3) == 15 && in_the_block(3) == 15
  assert as_a_value(true) == 5 && as_a_value(false) == 3 && a_parameter(4, true) == 5
}
```

What a pass writes past one is written.

```ents
data buf = mut [0:u8; 12]
func f(x: u32) -> u8 {
  let t: u8 = 0
  assert x < 12
  for i in 3 {
    let unreachable: u32 = 5
    t += buf[x]
    if i == 0 { x = 2000  unreachable }
  }
  return t
}
func g(x: u32) -> u8 => if x < 12 {
  let t: u8 = 0
  for i in 3 {
    let unreachable: u32 = 5
    t += buf[x]
    if i == 0 { x = 2000  unreachable }
  }
  t
} else {
  0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 5 assigns 'x': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 14 assigns 'x': compare them again before this index
```

After the block, and beside it, the name is the trap again.

```ents
func f(c: bool, x: u32) -> u32 {
  if c { let unreachable: u32 = 5  x += unreachable }
  let y: u32 = if x > 100 { unreachable } else { x }
  return y
}
test "past the block" { assert f(true, 3) == 8 && f(false, 3) == 3 }
```

## The names of an arrow function

What an arrow function declares is its own, as what a block does: a nested function in it cannot take a name of it, and what one writes is written.

```ents
func f(x: u32) -> u32 => if x > 1 {
  let d: u32 = x
  func g(d: u32) -> u32 { return d + 1 }
  g(d)
} else {
  0
}
```

```errors
'd' is already declared: a parameter of a nested function cannot reuse the name of a variable in scope (first declared at 2:7)
```

```ents
data buf = mut [0:u8; 12]
func f(x: u32) -> u32 => if x < 12 {
  func far() { x = 2000 }
  far()
  buf[x] as u32
} else {
  0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 3: compare them again before this index
```

## Below a global that was written

A global that a call or an assignment may have written is another number, and to be below it is to be below what its type holds, whatever the global was compared with before.

```ents
data buf = mut [0:u8; 12]
data four = [1:u8, 2, 3, 4]
global g: u32 = 5
func setg() { g = 5000 }
func called(x: u32) -> u8 {
  assert g < 12
  setg()
  assert x < g
  return buf[x]
}
func a_result(x: u32) -> u32#11 {
  assert g < 12
  setg()
  assert x < g
  return x
}
func a_length(s: []u8) -> u8 {
  assert g < 3
  setg()
  let k = s.len
  assert k < g
  return four[k]
}
func a_pattern(x: u32) -> u8 {
  assert g < 12
  (g, _) = (5000, 1)
  if x < g { return buf[x] }
  return 0
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to u32#11
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

What the type says of it holds after any write.

```ents
data buf = mut [0:u8; 12]
global top: u32#12 = 5
func give(v: u32#12) { top = v }
func f(x: u32) -> u8 {
  give(11)
  assert x <= top
  return buf[x]
}
test "below what its type holds" { assert f(11) == 0 }
```

A path in the call that ends in a trap is none that goes on, and what the call writes on it is written there all the same: as far as the block around it goes, the call may write whatever is in it.

```ents
func id(v: u32) -> u32 => v
func a(t: u32, s: u32) -> u32 {
  loop {
    defer id(if s == 12 { 3 } else { t = 12  unreachable })
    return 5 when s == 12
  }
}
func b(t: u32, s: u32) -> u32 {
  for i in 3 {
    defer id(if s == 12 { 3 } else { t = 12  assert false  4 })
    return 5 when s == 12
  }
  return t
}
test "a write before a trap, in a deferred call of a loop" { assert a(1, 12) == 5 && b(1, 12) == 5 }
```

A number above one of an unsigned type is not 0, whatever the smaller one is read from.

```ents
data xs = mut [5:u32; 10]
type R = (n: u32)
global g: u32 = 0
func above(n: u32#11) -> u32 { return 0 when g >= n  return xs[n - 1] }
func field(n: u32#11, p: *R) -> u32 { return 0 when p.n >= n  return xs[n - 1] }
data r = R(4)
test "above a global" { assert above(10) == 5 && above(0) == 0 && field(5, r) == 5 && field(4, r) == 0 }
```

```ents
data xs = mut [5:u32; 10]
global g: u32 = 0
func same(n: u32#11) -> u32 { return 0 when g > n  return xs[n - 1] }
```

```errors
runtime index on *mut [10]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## A way out from inside a value

A value of several registers may be assigned part by part. Where a later part leaves the statement, by a `break`, a `continue` or a `return`, the parts before it may have been assigned or not, so what was known of any of them ends there.

```ents
type P = (a: u32, b: u32)
data buf = mut [0:u8; 12]
func a_struct(c: bool, x: u32) -> u8 {
  let p = P(x, 1)
  assert p.a < 12
  do {
    p = P(2000, if c { break } else { 3 })
    return 9
  }
  return buf[p.a]
}
func a_loop(c: bool, x: u32) -> u8 {
  let p = P(x, 1)
  assert p.a < 12
  for i in 1 {
    p = P(2000, if c { continue } else { 3 })
    return 9
  }
  return buf[p.a]
}
func an_array(c: bool, x: u32) -> u8 {
  let a: [2]u32 = [x, 1]
  assert a[0] < 12
  do {
    a = [2000, if c { break } else { 3 }]
    return 9
  }
  return buf[a[0]]
}
func a_pattern(c: bool, x: u32, y: u32) -> u8 {
  assert x < 12
  do {
    (x, y) = (2000, if c { break } else { 3 })
    return 9
  }
  return buf[x]
}
func a_slice(c: bool, s: []u8, i: u32) -> u8 {
  assert i < s.len
  do {
    s = (buf.ptr, if c { break } else { 3 })
    return 9
  }
  return s[i]
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'p.a' and '12' were compared, but 'p.a' is assigned on line 7: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'p.a' and '12' were compared, but the loop on line 15 assigns 'p.a': compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'a[0]' and '12' were compared, but 'a[0]' is assigned on line 25: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but 'x' is assigned on line 33: compare them again before this index
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.len' were compared, but 's.len' is assigned on line 41: compare them again before this index
```

The same holds of what lies in memory, and of the deferred calls that a `return` runs on its way.

```ents
type P = (a: u32, b: u32)
data buf = mut [0:u8; 12]
data cells = mut [3:u32, 3, 3, 3]
global seen: u32 = 0
func keep(v: u8) { seen += v as u32 }
func a_store(c: bool, q: *mut P) -> u8 {
  if q.a >= 12 { return 9 }
  do {
    q.* = P(2000, if c { break } else { 3 })
    return 9
  }
  return buf[q.a]
}
func a_copy(c: bool) -> u8 {
  if cells[1] >= 12 { return 9 }
  do {
    cells[1..3] = [2000, if c { break } else { 3 }]
    return 9
  }
  return buf[cells[1]]
}
func deferred(c: bool, x: u32) -> u32 {
  let p = P(x, 1)
  assert p.a < 12
  func look() { keep(buf[p.a]) }
  defer look()
  p = P(2000, if c { return 1 } else { 3 })
  return 9
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'q.a' and '12' were compared, but what is on line 9 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'cells[1]' and '12' were compared, but what is on line 17 may write what is in memory: compare them again before this index
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A way out that stays inside the value leaves nothing assigned.

```ents
type P = (a: u32, b: u32)
data buf = mut [0:u8; 12]
func f(c: bool, x: u32) -> u32 {
  let p = P(x, 1)
  assert p.a < 12
  let r: u32 = 0
  p = P(2000, if c {
    do {
      break when x > 1
      r = 5
    }
    r += buf[p.a] as u32 + 7
    7
  } else {
    3
  })
  return r
}
test "read before it is assigned" { assert f(true, 3) == 7 && f(true, 1) == 12 && f(false, 3) == 0 }
```

What runs inside the value finds the target as it was before the statement: a call of a nested function, a deferred call of a block in it, and a read through the same address.

```ents
type P = (a: u32, b: u32)
data place = mut P(3, 1)
global seen: u32 = 0
func keep(v: u32) { seen += v }
func registers(x: u32) -> u32 {
  let p = P(x, 1)
  func get() -> u32 { return p.a }
  p = P(2000, get())
  return p.b
}
func stored(x: u32, q: *mut P) -> u32 {
  func get() -> u32 { return q.a }
  q.a = x
  q.* = P(2000, get())
  return q.b
}
func read(x: u32, q: *mut P) -> u32 {
  q.a = x
  q.* = (a: 2000, b: q.a)
  return q.b
}
func deferred(c: bool, x: u32) -> u32 {
  x = if c { defer keep(x)  2000 } else { 3 }
  return x
}
test "what it was before" {
  assert registers(5) == 5 && stored(6, place) == 6 && read(7, place) == 7
  assert deferred(true, 8) == 2000 && seen == 8
}
```

A `continue` in the value goes back with the pattern set in part, so a loop knows nothing of its variables, and a loop that comes to no index is as good as any.

```ents
data buf = mut [0:u8; 12]
func f(x: u32, c: bool) -> u32 {
  let (z, r) = (0:u32, 0:u32)
  assert x < 12
  for i in 3 {
    r += buf[x]
    (x, z) = (2000, if c { continue } else { 5 })
    return z + r
  }
  return r
}
```

```errors
runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'x' and '12' were compared, but the loop on line 5 assigns 'x': compare them again before this index
```

```ents
func f(x: u32, c: bool) -> u32 {
  let z: u32 = 0
  for i in 3 {
    (x, z) = (2000, if c { continue } else { 5 })
    return z
  }
  return 7
}
func g(x: u32, c: bool) -> u32 {
  let z: u32 = 0
  for i in 3 {
    loop {
      (x, z) = (2000, if c { break } else { 5 })
      return z
    }
  }
  return 7
}
test "a pattern set in part" { assert f(1, false) == 5 && f(1, true) == 7 && g(1, false) == 5 && g(1, true) == 7 }
```

The elements of a literal given to a range are several values too: where one leaves, those before it may have been written or not.

```ents
data cells = mut [3:u32, 3, 3, 3]
func f(x: u32#4, c: bool) -> u32 {
  cells[1..3] = [x + 2000, if c { return 1 } else { x }]
  return 0
}
test "nothing is written past the way out" {
  assert f(1, true) == 1 && cells[0] == 3 && cells[2] == 3 && cells[3] == 3
  assert f(2, false) == 0 && cells[1] == 2002 && cells[2] == 2 && cells[3] == 3
}
```

## A number that comes of floats

A cast of float arithmetic on constants is computed where the program runs, as float arithmetic is, and is a constant all the same: what it is decides an index, a range, a count, a loop and a comparison as the number written out does.

```ents
func index(p: *[4]u8, k: u32) -> u8 => p[((2.5:f64 + 0.5:f64) to u32)] + p[k % ((3.5:f64 + 0.5:f64) to u32)]
func range(p: *[4]u8) -> u8 {
  let r = p[((0.5:f64 + 0.5:f64) to u32)..((2.5:f64 + 0.5:f64) to u32)]
  return r[1]
}
func of_a_pointer(p: [*]u8) -> u8 {
  let r = p[..((2.5:f64 + 0.5:f64) to u32)]
  return r[2]
}
func loops(p: *[4]u8) -> u32 {
  let t = 0:u32
  for i in ((3.5:f64 + 0.5:f64) to u32) { t += p[i] as u32 }
  let k = 0:u32
  while k < ((3.5:f64 + 0.5:f64) to u32) {
    t += p[k] as u32
    k += 1
  }
  return t
}
func compared(p: *[4]u8, s: []u8, x: u32) -> u8 {
  return 0 when x >= ((3.5:f64 + 0.5:f64) to u32) || s.len < ((2.5:f64 + 0.5:f64) to u32)
  return p[x] + s[2]
}
func filled(p: *mut [4]u8, q: [*]u8) {
  p[((0.5:f64 + 0.5:f64) to u32)..3] = q[..((1.5:f64 + 0.5:f64) to u32)]
  p[((2.5:f64 + 0.5:f64) to u32)] = 7
}
func given(p: *[4]u8, x: u32) -> u8 {
  x = ((2.5:f64 + 0.5:f64) to u32)
  return p[x]
}
data some = mut [1:u8, 2, 3, 4]
data more: *[((1.5:f64 + 0.5:f64) to u32)]u32 = [8, 1]
test "what they are" {
  assert index(some, 5) == 6 && range(some) == 3 && of_a_pointer(some.ptr) == 3 && loops(some) == 20
  assert compared(some, some, 3) == 7 && compared(some, some, 4) == 0 && given(some, 9) == 4 && more[0] == 8
  filled(some, some.ptr)
  assert some[1] == 1 && some[2] == 2 && some[3] == 7
}
```

And it is refused where that one is.

```ents
func f(p: *[4]u8, a: [4]u8, s: []u8, q: [*]mut u8, m: *mut [4]u8, x: u32) -> u32 {
  let v = p[((3.5:f64 + 0.5:f64) to u32)] + a[((3.5:f64 + 0.5:f64) to u32)] + s[((3.5:f64 + 0.5:f64) to u32)]
  let r = p[1..((4.5:f64 + 0.5:f64) to u32)]
  m[((2.5:f64 + 0.5:f64) to u32)..1] = 1
  m[..((2.5:f64 + 0.5:f64) to u32)] = [1, 2]
  q[..((2.5:f64 + 0.5:f64) to u32)] = s.ptr[..((1.5:f64 + 0.5:f64) to u32)]
  for i in ((4.5:f64 + 0.5:f64) to u32) { v += p[i] }
  return v as u32 when x < ((4.5:f64 + 0.5:f64) to u32)
  let k: u32#4 = ((3.5:f64 + 0.5:f64) to u32)
  return p[x & ((3.5:f64 + 0.5:f64) to u32)] as u32
}
func g() -> *u32 => ((1.5:f64 - 1.5:f64) to u32) as *u32
```

```errors
index 4 out of bounds for *[4]u8
index 4 out of bounds for [4]u8
index 4 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
range 1..5 is out of bounds for *[4]u8
range 3..1 is out of bounds for *mut [4]u8
cannot copy 2 elements into a range of 3
cannot copy 2 elements into a range of 3
index type u32#5 may exceed *[4]u8 bounds (max index 4 >= 4) — narrow the index range to fit, or use '??'
cannot assign u32 to u32#4: 4 does not fit
index type u32#5 may exceed *[4]u8 bounds (max index 4 >= 4) — narrow the index range to fit, or use '??'
cannot cast ((1.5:f64 - 1.5:f64) to u32) to *u32: a plain pointer is never 0: use ?*u32 with none, or a real address such as a data cell
```

## What is compared in memory gives no range

A comparison of a field in memory gives it no range, so a plain number stands where a range is wanted, whatever is called in between. The error says what to write.

```ents
type Q = (at: u32, n: u32)
data buf = [0:u8; 12]
func ten(i: u32#12) -> u8 => buf[i]
func give(i: u8) -> u32 => i as u32
func f(q: *mut Q) -> u8 {
  return 0 when q.at >= 12
  let k = give(1)
  return ten(q.at)
}
func g(q: *mut Q) -> u8 {
  return 0 when q.at >= 12
  if q.n > 3 { give(1) }
  let k: u32#12 = q.at
  return ten(k)
}
// (a store ends it: nothing that was compared is there)
func h(q: *mut Q) -> u8 {
  return 0 when q.at >= 12
  q.at = 5000
  return ten(q.at)
}
```

```errors
argument 1: cannot assign u32 to u32#12: a comparison doesn't narrow q.at, a field in memory, since a call or a write through a pointer could change it: copy it to a local before the comparison, and compare that
cannot assign u32 to u32#12: a comparison doesn't narrow q.at, a field in memory, since a call or a write through a pointer could change it: copy it to a local before the comparison, and compare that
argument 1: cannot assign u32 to u32#12
```

## A place in memory that is computed with

`p op= e` computes with what `p = p op e` reads, with the address of `p` worked out once: what is known of the value that the place holds is known of this read of it. So a ranged field or element in memory less a value that a comparison says is at most it stays in its range (**Two values**), in one statement as in two.

```ents
type Buf3 = (len: u32#4, items: [3]u32)
func pop(b: *mut Buf3) { if b.len > 0 { b.len -= 1 } }
func same(b: *mut Buf3) { if b.len > 0 { b.len = b.len - 1 } }
func less(b: *mut Buf3, k: u32) { if k <= b.len { b.len -= k } }
func el(xs: *mut [4]u32#4, k: u32#4) { if xs[k] > 0 { xs[k] -= 1 } }
func one(xs: *mut [4]u32#4) { return when xs[1] == 0  xs[1] -= 1 }
func Buf(comptime n: u32, comptime T: type) -> type => (len: u32#(n + 1), items: [n]T)
func drop_last(comptime n: u32, comptime T: type, b: *mut Buf(n, T)) {
  return when b.len == 0
  b.len -= 1
}
data held = mut [2:u32, 7, 8, 9]
data four = mut [3:u32, 0, 2, 1]
test "a length that is at least 1 is one less" {
  let b = held as *mut Buf3
  pop(b)  same(b)  pop(b)
  assert b.len == 0
  held[0] = 3
  drop_last(3, u32, held as *mut Buf(3, u32))
  less(b, 3)  less(b, 1)
  assert b.len == 1
  let xs = four as *mut [4]u32#4
  el(xs, 0)  el(xs, 1)  one(xs)  one(xs)
  assert four[0] == 2 && four[1] == 0 && four[2] == 2
}
// (the address is worked out once)
data cell = mut [5:u32, 0]
func bump() -> u32#2 { cell[1] += 1  return 0 }
test "the place is reached once" {
  cell[bump()] += 2
  cell[0] += cell[0]
  assert cell[0] == 14 && cell[1] == 1
}
```

What is not known of the place where it is read and then written is not known here: a comparison gives what is in memory no range of its own, a store between the comparison and the statement may have written the place, another address is another place, and so is another element.

```ents
type Buf3 = (len: u32#4, items: [3]u32)
func a(b: *mut Buf3, x: u32) { return when b.len >= 3  b.items[b.len] = x  b.len += 1 }
func a2(b: *mut Buf3, x: u32) { return when b.len >= 3  b.items[b.len] = x  b.len = b.len + 1 }
func c(b: *mut Buf3, c: *mut Buf3) { if b.len > 0 { c.len -= 1 } }
func c2(b: *mut Buf3, c: *mut Buf3) { if b.len > 0 { c.len = c.len - 1 } }
func d(b: *mut Buf3) { b.len -= 1 }
func d2(b: *mut Buf3) { b.len = b.len - 1 }
func e(b: *mut Buf3, f: *mut u32) { if b.len > 0 { f.* = 0  b.len -= 1 } }
func e2(b: *mut Buf3, f: *mut u32) { if b.len > 0 { f.* = 0  b.len = b.len - 1 } }
func g(b: *mut Buf3) { if b.len > 0 { b.len -= 2 } }
func g2(b: *mut Buf3) { if b.len > 0 { b.len = b.len - 2 } }
func h(xs: *mut [4]u32#4, k: u32#4, j: u32#4) { if xs[k] > 0 { xs[j] -= 1 } }
func h2(xs: *mut [4]u32#4, k: u32#4, j: u32#4) { if xs[k] > 0 { xs[j] = xs[j] - 1 } }
```

```errors
cannot assign u32#5 to u32#4 (the result of '+=')
cannot assign u32#5 to u32#4
cannot assign u32 to u32#4 (the result of '-=')
cannot assign u32 to u32#4
cannot assign u32 to u32#4 (the result of '-=')
cannot assign u32 to u32#4
cannot assign u32 to u32#4 (the result of '-=')
cannot assign u32 to u32#4
cannot assign u32 to u32#4 (the result of '-=')
cannot assign u32 to u32#4
cannot assign u32 to u32#4 (the result of '-=')
cannot assign u32 to u32#4
```

## What `??` knows of its two sides

The value of `xs[i] ?? y` is an element or `y`, so it has the larger range of the two, and none where one of them has none. What `y` compares is known only on the path where `y` runs.

```ents
data xs = [1:u32, 2, 3, 4]
data far = [0:u32; 200]
data ks: *[2]u32#4 = [1, 2]
func larger(i: u32) -> u32 => xs[ks[i] ?? 100]
func either(i: u32, y: u32) -> u32 => xs[ks[i] ?? y]
func compared(i: u32, x: u32) -> u32 {
  let v = xs[i] ?? (if x < 4 { 5 } else { return 0 })
  return xs[x] + v
}
```

```errors
index type u32#101 may exceed *[4]u32 bounds (max index 100 >= 4) — narrow the index range to fit, or use '??'
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
data xs = [1:u32, 2, 3, 4]
data ks: *[2]u32#4 = [1, 2]
func smaller(i: u32) -> u32 => xs[ks[i] ?? 0]
func ranged(i: u32, y: u32#3) -> u32 => xs[ks[i] ?? y]
func before(i: u32, x: u32) -> u32 {
  return 0 when x >= 4
  return xs[x] + (xs[i] ?? 5)
}
test "each index is one of the array" {
  assert smaller(1) == 3 && smaller(9) == 1 && ranged(0, 2) == 2 && ranged(9, 2) == 3
  assert before(9, 1) == 7 && before(0, 100) == 0
}
```

Of a struct each part has the larger range of its two, also where a slice in the one on the right is written as an address and a length, in either order.

```ents
type Q = (k: u32#2, s: []u8, d: u32#4)
data four: *[4]u8 = [1, 2, 3, 4]
func placed(qs: []Q, i: u32, x: u32) -> u32 => (qs[i] ?? (x & 1, (four, 2), x & 15)).d
func named(qs: []Q, i: u32, x: u32) -> u32 {
  let q = qs[i] ?? (d: x & 15, s: (len: 3, ptr: four), k: x & 1)
  return q.d + q.s.len
}
test "the part that is wider" { assert placed(&[], 0, 31) == 15 && named(&[(1, "ab", 3)], 0, 31) == 5 && named(&[], 0, 31) == 18 }
```

```ents
type Q = (k: u32#2, s: []u8, d: u32#4)
data four: *[4]u8 = [1, 2, 3, 4]
func placed(qs: []Q, i: u32, x: u32) -> u8 => four[(qs[i] ?? (x & 1, (four, 2), x & 15)).d]
```

```errors
index type u32#16 may exceed *[4]u8 bounds (max index 15 >= 4) — narrow the index range to fit, or use '??'
```

An array of no elements beside them is held in no number, and takes none from the parts after it.

```ents
data rows: *[1]([0]u32, u32#16, u32#2) = [([], 15, 1)]
data two: *[2]u8 = [1, 2]
func wide(i: u32, z: [0]u32, p: u64#2) -> u32 => if let v = two[(rows[i] ?? (z, p, 0)).1] { v as u32 } else { 0 }
func narrow(i: u32, z: [0]u32, p: u64#2) -> u8 => two[(rows[i] ?? (z, p, 0)).2]
test "15 is past the two" { assert wide(0, [], 1) == 0 && wide(5, [], 1) == 2 && narrow(0, [], 1) == 2 && narrow(5, [], 1) == 1 }
```

```ents
data two: *[2]u8 = [1, 2]
func wide(rows: []([0]u32, u32#16, u32#2), i: u32, z: [0]u32, p: u64#2) -> u8 => two[(rows[i] ?? (z, p, 0)).1]
func deep(rows: [](z: [2][0](u32, u32), at: u32#16, low: u32#2), i: u32, p: u64#2) -> u8 => two[(rows[i] ?? (low: p, z: [[], []], at: p)).at]
```

```errors
index type u32#16 may exceed *[2]u8 bounds (max index 15 >= 2) — narrow the index range to fit, or use '??'
index type u32#16 may exceed *[2]u8 bounds (max index 15 >= 2) — narrow the index range to fit, or use '??'
```

The two sides of a `??` agree part by part, as the branches of an `if` do: each field of a tuple and the elements of an array have the larger of the two bounds. So a fallback with any number gives any number, and one in the range leaves the range.

```ents
data t: *[4]u32 = [10, 20, 30, 40]
data ps: *mut [2](u32#4, u32) = mut [(1, 2), (3, 4)]
data qs: *mut [2][2]u32#4 = mut [[0, 1], [2, 3]]
func pair(i: u32, n: u32) -> u32 {
  let (k, v) = ps[i] ?? (n, 0)
  return t[k] + v
}
func row(i: u32, n: u32) -> u32 {
  let a = qs[i] ?? [n, n]
  return t[a[0]]
}
func known(i: u32) -> u32 => t[(qs[i] ?? [1, 9])[1]]
func kept(i: u32, n: u32) { ps[0] = ps[i] ?? (n, 0) }
func given(i: u32, n: u32) -> [2]u32#4 => qs[i] ?? [n; 2]
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#10 may exceed *[4]u32 bounds (max index 9 >= 4) — narrow the index range to fit, or use '??'
cannot assign (u32, u32) to (u32#4, u32)
cannot assign [2]u32 to [2]u32#4
```

```ents
data t: *[4]u32 = [10, 20, 30, 40]
data ps: *mut [2](u32#4, u32) = mut [(1, 2), (3, 4)]
data qs: *mut [2][2]u32#4 = mut [[0, 1], [2, 3]]
func pair(i: u32, n: u32) -> u32 {
  let (k, v) = ps[i] ?? (n & 3, n)
  let a = ps[i + 1] ?? (2, n)
  return t[k] + t[a.0] + v
}
func row(i: u32, n: u32) -> u32 {
  let near = [n & 3, 1]
  let a = qs[i] ?? near
  return t[a[0]] + t[(qs[i] ?? [1, 3])[1]]
}
func kept(i: u32, n: u32) { ps[0] = ps[i] ?? (n & 1, n) }
test "each index is one of the array" {
  assert pair(0, 6) == 20 + 40 + 2 && pair(9, 6) == 30 + 30 + 6
  assert row(1, 0) == 30 + 40 && row(9, 7) == 40 + 40
  kept(9, 7)
  assert ps[0].0 == 1 && ps[0].1 == 7
}
```

A named struct has the ranges of its fields. With a fallback that is past them, the value is the struct that it names; with any other it is one of the type.

```ents
type R = (a: u32#16, n: u8)
type Q = (a: u32, n: u8)
data rs: []R = [(1, 2)]
func any(y: u32, x: u32) -> u32 {
  let v = rs[y] ?? (a: x, n: 1)
  return v.a
}
func other(y: u32, q: Q) -> Q => rs[y] ?? q
func still(y: u32, x: u32) -> R => rs[y] ?? (a: x & 7, n: 1)
test "a fallback past the range" {
  assert any(5, 100) == 100 && any(0, 7) == 1
  assert other(5, (200, 3)).a == 200 && other(0, (200, 3)).a == 1
  assert still(5, 100).a == 4 && still(0, 100).a == 1
}
```

```ents
type R = (a: u32#16, n: u8)
func past(rs: []R, y: u32, x: u32) -> R => rs[y] ?? (a: x, n: 1)
func more(rs: []R, y: u32, x: u32) -> u32 => (rs[y] ?? (a: x, n: x)).a
func fewer(rs: []R, y: u32) -> u32 => (rs[y] ?? (1, 2, 3)).a
```

```errors
cannot assign (a: u32, n: u8) to R
cannot assign u32 to u8
cannot assign (int(1), int(2), int(3)) to R
```

What the fallback writes is written on its path, so what was known before is not known after.

```ents
data t: *[4]u32 = [10, 20, 30, 40]
data xs = [1:u32, 2]
func f(i: u32, n: u32, c: bool) -> u32 {
  return 0 when n >= 4
  let k = xs[i] ?? (if c { n = 1000000  1 } else { 2 })
  return t[n] + k
}
```

```errors
runtime index on *[4]u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'n' and '4' were compared, but 'n' is assigned on line 5: compare them again before this index
```

A literal of constants in memory that is assigned gives a slice its length, a parameter too, so an index below it is not checked where the program runs.

```ents
func param(p: []u16) -> u16 { p = &[5, 7]  return p[1] ?? 9 }
func again(p: []u16) -> u16 { p = &[5; 3]  return p[2] ?? 9 }
func on(p: []u16, r: []u16) -> u16 { p = &[5, 7]  r = p  return r[1] ?? 9 }
func past(p: []u16) -> u16 { p = &[5, 7]  return p[2] ?? 9 }
```

```ents same-wasm
func param(p: []u16) -> u16 { p = &[5, 7]  return p.ptr[1] }
func again(p: []u16) -> u16 { p = &[5; 3]  return p.ptr[2] }
func on(p: []u16, r: []u16) -> u16 { p = &[5, 7]  r = p  return r.ptr[1] }
func past(p: []u16) -> u16 { p = &[5, 7]  return if 2 < p.len { p.ptr[2] } else { 9 } }
```

<!-- spec:end -->

A fallback of another integer type whose range the element's type holds is one of the element's type, in each part of it, and the value has the larger range of the two in that type.

```ents
data t: *[9]u32 = [0, 10, 20, 30, 40, 50, 60, 70, 80]
type R = (a: u32#9, n: u8)
data ks: []u32#9 = [1, 2]
data rs: []R = [(1, 2)]
data rows: [][2]u32#9 = [[1, 2]]
func one(i: u32, p: u64#9) -> u32 => t[ks[i] ?? p]
func least(i: u32, p: u64#9, x: u32) -> u32 => t[ks[i] ?? min(p, x)]
func small(i: u32, p: u8#5) -> u32 => t[ks[i] ?? p]
func same(i: u32, p: u64#5) -> R => rs[i] ?? (p, 3)
func part(i: u32, p: u64#5) -> u32 {
  let row = rows[i] ?? [p, p]
  return t[row[0]] + t[row[1]]
}
test "each index is one of the table" {
  assert one(1, 8) == 20 && one(7, 8) == 80 && least(7, 8, 3) == 30 && small(7, 4) == 40
  assert same(0, 4).a == 1 && same(3, 4).a == 4 && part(0, 4) == 30 && part(2, 4) == 80
}
```

```ents
data t: *[9]u32 = [0, 10, 20, 30, 40, 50, 60, 70, 80]
type R = (a: u32#9, n: u8)
data ks: []u32#9 = [1, 2]
data rs: []R = [(1, 2)]
func one(i: u32, p: u64#10) -> u32 => t[ks[i] ?? p]
func past(i: u32, p: u64#10) -> R => rs[i] ?? (p, 3)
func field(i: u32, p: u64#10) -> u32 {
  let r = rs[i] ?? (p, 3)
  return t[r.a]
}
```

```errors
index type u32#10 may exceed *[9]u32 bounds (max index 9 >= 9) — narrow the index range to fit, or use '??'
cannot assign (a: u32#10, n: u8) to R
index type u32#10 may exceed *[9]u32 bounds (max index 9 >= 9) — narrow the index range to fit, or use '??'
```
