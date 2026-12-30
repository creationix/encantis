# Slices

Slices, checked indexes, ranges and loops over elements, with the errors they give. The page is one compile region: a module with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## A slice is two registers

A `[]T` is an address and a length, in two wasm values: `.ptr` and `.len` are the two. A pointer to an array is a slice of its length where one is wanted, and so is a string.

```ents
func a(p: *[]u32) -> []u32 => p.*
func b(p: *[]u32) -> u32 => p.len
func c(p: *mut []u32, s: []u32) { p.* = s }
func d(p: *mut []u32, n: u32) { p.len = n }
func e(p: *(a: u8, s: []u32)) -> [*]u32 => p.s.ptr
func f(p: *mut (a: u8, s: []u32), q: *(a: u8, s: []u32)) { p.* = q.* }
func g(p: *mut []u32, q: *[]u32) { p.* = q.* }
func h(p: *[4][]u8) -> []u8 => p[2]
func i(p: *[4][]u8) -> u32 => p[2].len
```

```ents
func a(s: []u32) -> []u32 { s.len = 2
  return s }
func b(s: []u32, p: [*]u32) -> []u32 { s.ptr = p
  return s }
func c(s: []u32) -> u32 { s.len -= 1
  return s.len }
func d(s: []mut u32, t: []mut u32) -> []mut u32 { s = t
  return s }
```

```ents
global g: []u8 = "abc"
global h: []u32
func a() -> u32 => g.len + h.len
func b(s: []u32) { h = s }
```

```errors
a global takes a value: global h: []u32 = &[] (it may leave it out only if no value of its type can be written without an address)
```

```ents
data names: [][]u8 = ["Alice", "Bob", "Charlie"]
data name: []u8 = "encantis"
data view: []u32 = [1, 2, 3]
data counts: []mut u32 = mut [0, 0]
data both = ["ab", "cde"]
func a() -> u32 => names.len + name.len + view.len + counts.len + both.len
func b() -> u32 => (names.ptr as u32) + (name.ptr as u32) + (view.ptr as u32) + (counts.ptr as u32) + (both as u32)
```

```ents
func make(p: [*]u32) -> []u32 => p
func widen(s: []u8) -> []u16 => s
func m(s: []u8) -> []mut u8 => s
func n(s: []u8) -> *[3]u8 => s
func o(s: []u8) -> [*]u8 => s
func q() -> []u8 => "ab" as []u8
func r(s: []u8) -> u32 => s as u32
func t(s: []u8) -> u32 => s.x
func u(s: []u8) -> u32 => s.0
```

```errors
cannot assign [*]u32 to []u32
cannot assign []u8 to []u16
cannot assign []u8 to []mut u8
cannot assign []u8 to *[3]u8
cannot assign []u8 to [*]u8
cannot cast []u8 to u32
no field 'x' on type []u8
invalid tuple index
```

```ents
func a(c: bool) -> []u8 => if c { "large" } else { "small!" }
func b(c: bool) -> u32 { let s: []u8 = if c { "ab" } else { "abc" }
  return s.len }
func d() -> u32 { let both = ["ab", "cde"]
  return both[0].len + both[1].len }
func e(c: bool) -> u32 { let s = if c { "ab" } else { "abc" }
  return s.len }
```

```errors
branches have different types: *[2]u8 and *[3]u8: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
func a(s: []u8) -> u32 => sizeof([]u8) + sizeof(*[]u8) + sizeof([2][]u8)
func b(t: (s: []u8, n: u32)) -> u32 => t.s.len + t.n
func c(s: []u8) -> (s: []u8, n: u32) => (s, 3)
func d(s: [2][]u8) -> u32 => s[1].len
func e(s: []u8) -> [2][]u8 => [s, s]
```

## Slices among other values

In tuples, results and patterns a slice takes its two registers where it stands.

```ents
data bytes: *[3]u8 = [1, 2, 3]
global total: i64 = 0
func counted(n: i32) -> (*[3]u8, (i32, f32)) => (bytes, (n, 0.5))
func take(n: i32) -> f64 {
  let s: []u8 = ""
  let half: f64 = 0.0
  (s, (total, half)) = counted(n)
  return half + (s.len to f64)
}
func two(n: i32) -> u32 {
  let s: []u8 = ""
  let t: []u8 = ""
  let k: i32 = 0
  (k, (s, t)) = (n, (bytes, bytes))
  return s.len + t.len
}
```

```ents
data a: []bool = "abc"
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

```ents
data b: *[4]bool = ["ab"; 2]
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

```ents
func f(s: []bool) -> u32 => s.len
func g() -> u32 => f("ab")
```

```errors
argument 1: cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

## A pattern assignment from branches

Each variable takes its part, widened where it is narrower.

```ents
func pick(p: bool, v: (u8, u8)) -> u32 {
  let a: u16 = 0
  let b: u16 = 0
  let c: i64 = 0
  (a, b) = if p { v } else { (3, 4) }
  (c, (a, b)) = (a, (b, a))
  (c, (a, b)) = if p { (5, v) } else { (6, v) }
  return a:u32 * 10 + b
}
```

## Branches of slices and addresses

The values of an `if` agree on one type. A pointer to an array beside a slice is that slice; literals that would be laid out in memory say so.

```ents
func a(b: bool) -> u32 {
  let v = if b { [1] } else { [] }
  return v.len
}
```

```errors
branches have different types: [0]int() and [1]int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
func a(a: bool, b: bool, xs: []i32, ys: *[2]i32) -> u32 {
  let v = if a { xs } else { if b { ys } else { xs } }
  return v.len
}
```

```ents
func a(a: bool, b: bool, xs: *[3]i32, ys: *[2]i32) -> u32 {
  let v = if a { xs } else { if b { ys } else { xs } }
  return v.len
}
func b(a: bool, b: bool, xs: *[3]i32, ys: *[2]i32) -> u32 {
  let v = if a { xs } else { ys }
  return v.len
}
func c(a: bool, b: bool, xs: *[3]i32, ys: *[2]i32) -> u32 {
  let v = [xs, ys]
  return v[0].len + v[1].len
}
func d(a: bool, b: bool, xs: *[3]i32, ys: *mut [2]i32) -> u32 {
  let v = (xs, ys)
  let w: ([]i32, []i32) = v
  return w.0.len
}
```

```errors
branches have different types: *[2]i32 and *[3]i32: give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: *[2]i32 and *[3]i32: give the value its type, as in let v: T = ..., and each branch is checked against T
cannot convert (*[3]i32, *mut [2]i32) to ([]i32, []i32) implicitly: convert its fields
```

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

```ents
data text = "abc"
type Holder = (s: []u8, n: u32)
func f() -> u32 {
  let h: Holder = (s: text, n: 1:u32)
  let g: Holder = Holder(text, 2)
  let k: [2][]u8 = [text, "de"]
  let m = [text, "de"]
  let n = (text, "de")
  return h.s.len + g.s.len + k[1].len + m[0].len + n.1.len
}
```

```ents
func a(a: bool, xs: []i32) -> u32 {
  let v = if a { xs } else { [] }
  return v.len
}
```

```errors
branches have different types: [0]int() and []i32: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
func a(a: bool, xs: []i32) -> u32 {
  let v: []i32 = if a { xs } else { [] }
  let w: []i32 = []
  return v.len + w.len + (if a { xs } else { &[1, 2] }).len
}
```

## `??` on an index of a slice

The index is compared with the length where the program runs, and the fallback is the value where it is not below it. The fallback is computed first, then the index, then the slice.

```ents
func a(s: []u32, i: u32) -> u32 => s[i] ?? 0
func b(s: []u32) -> u32 => s[0] ?? 7
func c(s: []u8, i: u32) -> u8 => s[i] ?? 255
func d(s: []u64, i: u8) -> u64 => s[i] ?? 0
func e(s: []u32, i: i32) -> u32 => s[i] ?? 0
func f(s: [](u8, u32), i: u32) -> u32 => (s[i] ?? (0, 9)).1
func g(s: [][]u8, i: u32) -> []u8 => s[i] ?? "none"
func h(s: [][]u8, i: u32, j: u32) -> u8 => (s[i] ?? "")[j] ?? 0
func k(s: []u32, i: u32, v: u32) -> u32 => s[i] ?? v
func l(s: []u32, i: u32) -> u32 => s[i + 1] ?? 0
func m(s: []f64, i: u32) -> f64 => s[i] ?? 1.5
func n(s: []bool, i: u32) -> bool => s[i] ?? false
```

```ents
func a(p: *[4]u32, i: u32) -> u32 => p[i] ?? 0
func b(p: *[4]u32) -> u32 => p[2] ?? 0
func c(p: *[4]u8, i: u32#4) -> u8 => p[i] ?? 0
func d(p: *[4]u8, i: u32#5) -> u8 => p[i] ?? 0
func e(p: *[4]u8, i: u8) -> u8 => p[i] ?? 9
func f(p: *(a: u8, xs: [4]u16), i: u32) -> u16 => p.xs[i] ?? 0
func g(p: [*]u32, i: u32) -> u32 => p[i] ?? 0
```

```errors
?? has nothing to check here: [*]u32 has no length, so its index is never checked — index it directly
```

```ents
func a(s: []u32, i: u64) -> u32 => s[i] ?? 0
```

```errors
an index must be an integer of at most 32 bits, not u64
```

```ents
func a(s: []u32, i: f32) -> u32 => s[i] ?? 0
```

```errors
an index must be an integer of at most 32 bits, not f32
```

```ents
func a(s: []u32, i: u32) -> u32 => s[i] ?? 1.5
```

```errors
cannot assign float(1.5) to u32
```

```ents
func a(s: []u8, i: u32) -> u8 => s[i] ?? 300
```

```errors
cannot assign int(300) to u8
```

```ents
func a(x: u32) -> u32 => x ?? 0
```

```errors
?? requires an optional expression or bounds-checked index
```

```ents
func a(s: []u32) -> u32 => s[-1] ?? 0
```

```ents
func a(s: *[2][]u32, i: u32) -> u32 => s[1][i] ?? 0
func b(s: []u32, i: u32) -> u32 => (s[i] ?? 0) + (s[i] ?? 0)
func c(s: []u32, i: u32) -> u32 { let x = s[i] ?? 0
  return x }
```

## `??` on an index of a pointer to an array

The length is the type's. An index that is known to be in range has nothing to check.

```ents
func a(p: *[4]u32, i: u32) -> u32 => p[i] ?? 0
func b(p: *[4]u32) -> u32 => p[2] ?? 0
func c(p: *[4]u8, i: u32#4) -> u8 => p[i] ?? 0
func d(p: *[4]u8, i: u32#5) -> u8 => p[i] ?? 0
func e(p: *[4]u8, i: u8) -> u8 => p[i] ?? 9
func f(p: *(a: u8, xs: [4]u16), i: u32) -> u16 => p.xs[i] ?? 0
func g(p: *[4]u32, q: *[4]u32) -> *[4]u32 => p ?? q
func h(s: []u32, t: []u32) -> []u32 => s ?? t
```

```ents
func next() -> u32 => 1
func get() -> []u32 => &[1, 2]
func a(i: u32) -> u32 => get()[i] ?? 0
func b(s: []u32) -> u32 => s[next()] ?? 0
func c(p: *[]u32, i: u32) -> u32 => p.*[i] ?? 0
func d(p: *[]u32, i: u32) -> u32 => p.*[i + 1] ?? 0
func e(p: *[]u32) -> u32 => p.*[next()] ?? 0
func f(p: *[]u32) -> u32 => get()[next()] ?? next()
global gs: []u32 = &[]
func g(i: u32) -> u32 => gs[i] ?? 0
func h() -> u32 => gs[next()] ?? 0
func k(s: []u32#5, i: u8#200) -> u32#10 => s[i] ?? 9
```

```ents
func a(p: *[4]u32) -> u32 => p[4] ?? 0
```

```errors
index 4 out of bounds for *[4]u32
```

```ents
func a(p: [4]u32, i: u32) -> u32 => p[i] ?? 0
```

```errors
dynamic index on value type [4]u32 — use a pointer or slice for dynamic access
```

```ents
func a(p: *u32) -> u32 => p[0] ?? 0
```

```errors
?? has nothing to check here: *u32 has no length, so its index is never checked — index it directly
```

```ents
func a(s: []u32, i: u32) -> u32 => (s[i]) ?? 0
func b(s: []u32, i: u32) -> u32 => s[i] ?? (s[0] ?? 5)
func c(s: []u32, i: u32) -> u64 => s[i] ?? 5
func d(s: []u32, i: u32) -> u64 => (s[i] ?? 5) + 1:u64
func e(s: []u16, i: u32) -> u32 { let x: u32 = s[i] ?? 5
  return x }
```

## Ranges

`xs[a..b]` is a slice of a part of `xs`, with no copy: the address plus the bytes of the start, and the end minus the start. It is taken of a slice, a pointer to an array and a many-pointer.

```ents
data bytes = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
func head(n: u32#9) -> []u8 => bytes[..n]
func tail(i: u32#17) -> []u8 => bytes[i..]
func span(p: [*]u8, n: u32) -> []u8 => p[0..n]
func mid(p: [*]u32, a: u32, n: u32) -> []u32 => p[a..a + n]
func mid2(p: [*]u32, a: u32, n: u32) -> []u32 => p[a..n + a]
func mid3(p: [*]u32, a: u32, n: u32) -> []u32 => p[a + 1..n]
func a() -> u32 {
  return bytes[2..8].len + bytes[8..].len + bytes[..4].len + bytes[..].len
}
```

```ents
data four = [1, 2, 3, 4]
func before() -> u32 => four[-1..2].len
func tail(p: [*]u8) -> []u8 => p[2..]
func z(p: *[!]u8) -> []u8 => p[1..]
func w(a: [4]u8, n: i64, s: []u8, x: u32) -> u32 {
  let t = a[1..2]
  let u = s[n..]
  let v = four[3..1]
  let y = four[..5]
  let q = x[1..]
  let r = four[..1.5]
  return 1
}
```

```errors
range -1..2 is out of bounds for *[4]i32
a range on a many-pointer needs an end: it has no length
cannot take a range of *[!]u8: make it a slice with cstr(p)
cannot take a range of [4]u8: use a slice or a pointer to an array of N elements, *[N]T
a range bound must be an integer of at most 32 bits, not i64
range 3..1 is out of bounds for *[4]i32
range 0..5 is out of bounds for *[4]i32
cannot take a range of u32: use a slice or a pointer to an array of N elements, *[N]T
a range bound must be an integer of at most 32 bits, not float(1.5)
```

## Ranges where they are used

A bound that is more than a plain read is kept in a local named after the range. An end that is the start plus a count has that count.

```ents
func f(s: []u8) -> u32 => s.len
func g() -> []u8 => "hello"
func a(p: *mut [8]u16, q: [*]mut u16, n: u32) -> u32 {
  let s = p[2..6]
  let t = s[..]
  let u = "hello"[1..3]
  let v = q[n..n * 2]
  let w = g()[..]
  let x = p[..][0..]
  return f("abcdef"[2..]) + s.len + t.len + u.len + v.len + w.len + x.len + (p[1..].ptr as u32) + p[4..].len
}
```

```ents
type R = (a: [4]u16, n: u8)
func a(r: *mut R, s: []R, q: [*]mut u8, i: u32) -> u32 {
  let x = r.a[1..]
  let y = r.a[..]
  q[1..3].ptr[0] = 1
  let z = q[i + 1..i + 3]
  let k = q[i..i]
  let m = q[next()..next()]
  return x.len + y.len + z.len + k.len + m.len
}
global c: u32 = 0
func next() -> u32 { c += 1  return c }
```

## Loops over elements

A loop over a slice, a pointer to an array or an array a zero ends walks a pointer from the first element, and loads the element it is at. With an index it counts the index instead.

```ents
func a(s: []u32) -> (t: u32) {
  t = 0
  for x in s { t += x }
}
func b(p: *[4]u8) -> (t: u32) {
  t = 0
  for x in p { t += x }
}
func c(s: []u16) -> (t: u32) {
  t = 0
  for i, x in s { t += x * i }
}
func d(p: *[4]u64) -> (t: u64) {
  t = 0
  for i, x in p { t += x * i }
}
func e(s: [](u8, u32)) -> (t: u32) {
  t = 0
  for x in s { t += x.1 + x.0 }
}
func f(s: [][]u8) -> (t: u32) {
  t = 0
  for x in s { t += x.len }
}
```

```ents
func a(s: []mut u32) {
  for &x in s { x.* = 1 }
}
func b(p: *mut [4]u8) {
  for &x in p { x.* += 1 }
}
func c(s: []u16) -> (t: u32) {
  t = 0
  for i, &x in s { t += x.* * i }
}
func d(p: *[4](u8, u32)) -> (t: u32) {
  t = 0
  for i, &x in p { t += x.1 + i }
}
```

```ents
func a(z: *[!]u8) -> (t: u32) {
  t = 0
  for x in z { t += x }
}
func b(z: *[!]u16) -> (t: u32) {
  t = 0
  for i, x in z { t += x + i }
}
func c(z: *[!]u8) -> (t: u32) {
  t = 0
  for &x in z { t += x.* }
}
```

```ents
func a() -> (t: u32) {
  t = 0
  for x in "abc" { t += x }
  for x in &[1:u32, 2, 3] { t += x }
}
func b(p: *(n: u32, xs: [3]u16)) -> (t: u32) {
  t = 0
  for x in p.xs { t += x }
  for i, x in p.xs { t += x + i }
}
func c(p: *[2][3]u8) -> (t: u32) {
  t = 0
  for row in p { t += row[1] }
  for &row in p { for x in row { t += x } }
}
```

```ents
func get() -> []u32 => &[1, 2]
func a() -> (t: u32) {
  t = 0
  for x in get() { t += x }
  for i, x in get() { t += x + i }
}
func b(s: []u32) -> (t: u32) {
  t = 0
  for x in s {
    if x == 3 { continue }
    if x == 4 { break }
    t += x
  }
}
func c(s: []u32, u: []u32) -> (t: u32) {
  t = 0
  for x in s { for y in u { t += x * y } }
}
```

## Loops by reference, and over what is found in memory

`for &x` gives the address of each element. An element that is `_` is not loaded.

```ents
type P = (x: i32, y: i64)
func a(s: []mut P) {
  for &p in s { p.x = 1 }
  for i, &p in s { p.y = i }
  for _ in s { }
  for i, _ in s { s.ptr[0].x += i as i32 }
}
```

```ents
func a(p: *mut [4]u16) -> u32 {
  let t: u32 = 0
  for &x in p { x.* += 1 }
  for i, &x in p { x.* = i as u16 }
  for i, x in p { if x == 3 { break } t += i }
  for i, x in p { if x == 3 { continue } t += i }
  for _ in p { t += 1 }
  for i, _ in p { t += i }
  return t
}
```

```ents
global g: []u8 = "abc"
global h: []u8 = "abcd"
data d: *[3]u32 = [1, 2, 3]
func a() -> u32 {
  let t: u32 = 0
  for x in g { t += x }
  for i, x in g { t += x + i }
  for i, x in h { t += x + i }
  for i, x in h { t += x + i  h = g }
  for x in d { t += x }
  for i, x in d { t += x * i }
  return t
}
```

```ents
func a(p: *[0]u32, q: *[3](), s: []()) -> u32 {
  let t: u32 = 0
  for x in p { t += x }
  for i, x in p { t += x + i }
  for _ in q { t += 1 }
  for i, _ in q { t += i }
  for _ in s { t += 1 }
  for i, _ in s { t += i }
  return t
}
```

```errors
*[3]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own
[]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own
```

```ents
type R = (a: [2]u16, n: u8)
func a(p: *R, s: []R, q: *[2][3]u8) -> u32 {
  let t: u32 = 0
  for x in p.a { t += x }
  for r in s { t += r.n + r.a[1] }
  for r in s { for x in r.a { t += x } }
  for &r in s { for x in r.a { t += x } }
  for row in q { for x in row { t += x } }
  for &row in q { for i, x in row { t += x * i } }
  return t
}
```

```errors
cannot iterate over [2]u16: use a count, a slice, or a pointer to a fixed-size array
cannot iterate over [3]u8: row is a copy of the element; for its address, loop with for &row
```

```ents
func get() -> *[3]u8 => "abc"
func a(s: []u8, n: u32) -> u32 {
  let t: u32 = 0
  for x in get() { t += x }
  for i, x in get() { t += x + i }
  let m = s
  for i, x in m { t += x  m = s }
  for i, x in s { let j = i  t += j }
  for x in if n > 1 { s } else { m } { t += x }
  return t
}
```

```ents
func a(s: []u8, p: *[3]u8, z: *[!]u8) -> u32 {
  let t: u32 = 0
  loop outer {
    for x in s {
      for y in p {
        if y == 1 { continue outer }
        if y == 2 { break outer }
        for i, w in z { if w == x { break outer } t += i  if w == 3 { break }  if w == 4 { continue } }
        if y == 5 { break }
        if y == 6 { continue }
      }
      if x == 5 { break }
      if x == 6 { continue }
    }
    break
  }
  return t
}
```

```ents
func a(z: *[!]u32, y: *[!]u64, w: *[!]u8) -> u64 {
  let t: u64 = 0
  for x in z { t += x }
  for x in y { t += x }
  for &x in y { t += x.* }
  for i, &x in w { t += x.* + i }
  for _ in w { t += 1 }
  for i, _ in w { t += i }
  return t
}
```

## What a loop refuses, and copies

A loop variable is read-only, and one that holds a copy of an element says how to have its address. An array held in registers has no elements to walk.

```ents
type R = (a: [2]u16, n: u8)
func f(p: *[2]u16) -> u16 => p[0]
func a(p: *R, s: []R) -> u32 {
  let t: u32 = f(p.a)
  let v = p.*
  t += f(v.a)
  let w = p.a
  t += f(w)
  let u = w
  t += f(u)
  return t
}
```

```errors
argument 1: cannot assign [2]u16 to *[2]u16: write &p.a for its address
argument 1: cannot assign [2]u16 to *[2]u16
argument 1: cannot assign [2]u16 to *[2]u16: w is a copy of p.a; for its address, write let w = &p.a
argument 1: cannot assign [2]u16 to *[2]u16: u is a copy of w; for its address, write let w = &p.a
```

```ents
type R = (a: [2]u16, n: u8)
func a(p: *mut R, s: []mut R, c: []R) {
  for r in s { r.n = 1 }
  for r in c { r.n = 1 }
  for r in s { r = p.* }
  for i, r in s { r.a[0] = 1 }
  for x in p.a { x = 1 }
  for &r in c { r.n = 1 }
}
```

```errors
cannot assign to 'r': a loop variable is a copy of the element: to change it in memory, loop with for &r
cannot assign to 'r': a loop variable is read-only: copy it into a let to change it
cannot assign to 'r': a loop variable is read-only: copy it into a let to change it
cannot assign to 'r': a loop variable is a copy of the element: to change it in memory, loop with for i, &r
cannot assign to 'x': a loop variable is read-only: copy it into a let to change it
cannot write through const pointer — use *mut for mutable access
```

```ents
func a(p: *[2][3]u8, s: [][3]u8, n: u32, r: [3]u8) -> u32 {
  let t: u32 = 0
  for row in s { for x in row { t += x } }
  for i, row in p { for x in row { t += x } }
  for x in r { t += x }
  for &x in r { t += x.* }
  for x in p.* { t += 1 }
  let q = p[1]
  for x in q { t += x }
  for &x in n { t += 1 }
  for i, &x in n { t += 1 }
  for i, x in n { t += 1 }
  for x in 1.5 { t += 1 }
  for x in true { t += 1 }
  for x in (1, 2) { t += 1 }
  for x in [1, 2] { t += x }
  for &x in [1, 2] { t += x.* }
  for i, x in t as u64 { }
  return t
}
```

```errors
cannot iterate over [3]u8: row is a copy of the element; for its address, loop with for &row
cannot iterate over [3]u8: row is a copy of the element; for its address, loop with for i, &row
cannot iterate over [3]u8: use a count, a slice, or a pointer to a fixed-size array
for &x takes the address of each element: [3]u8 is held in registers, which have no addresses
cannot iterate over [3]u8: q is a copy of p[1]; for its address, write let q = &p[1]
a count loop has no elements to take the address of: for x in n counts
a count loop has one variable: for x in n counts, and an index is for an element loop over an array or slice
a count loop has one variable: for x in n counts, and an index is for an element loop over an array or slice
cannot iterate over float(1.5): use a count, a slice, or a pointer to a fixed-size array
a loop count must be an integer of at most 32 bits, not bool
cannot iterate over (int(1), int(2)): use a count, a slice, or a pointer to a fixed-size array
cannot iterate over [2]int(1|2): use a count, a slice, or a pointer to a fixed-size array
for &x takes the address of each element: [2]int(1|2) is held in registers, which have no addresses
a count loop has one variable: for x in n counts, and an index is for an element loop over an array or slice
a loop count must be an integer of at most 32 bits, not u64
```

```ents
func a(p: *[2][3]u8, s: [][3]u8, z: *[!]u8) -> u32 {
  let t: u32 = 0
  for x in p[1] { t += x }
  for x in s[0] ?? p[0] { t += x }
  for &x in z { x.* = 1 }
  for i, x in z { i = 2 }
  for i, x in p { i += 1  t += i }
  for x in "abc" { t += x }
  for &x in "abc" { t += x.* }
  for &x in &[1:u8, 2] { t += x.* }
  return t
}
```

```errors
cannot iterate over [3]u8: write (&s[0]) ?? (&p[0]) for its address
cannot write through const pointer — use *mut for mutable access
cannot assign to 'i': a loop variable is read-only: copy it into a let to change it
cannot assign to 'i': a loop variable is read-only: copy it into a let to change it
```

## Data that is a slice

Data written as a slice has its length where the program is compiled: it is a constant, and an index or a range that a constant or a ranged type keeps below it needs no check.

```ents
data c: []u8 = [1, 2, 3]
func f() -> u8 => c[1]
```

```ents
data c: []u8 = [1, 2, 3]
func f(i: u32#3) -> u8 => c[i]
```

```ents
data c: []u8 = [1, 2, 3]
func f() -> []u8 => c[1..2]
```

```ents
data c: []u8 = [1, 2, 3]
func f() -> u32 {
  let a: [c.len]u8 = [1, 2, 3]
  return a[c.len - 1]
}
```

```ents
data c: []u8 = [1, 2, 3]
func f() -> u8 => c[0] ?? 9
```

```ents
data c: []u8 = [1, 2, 3]
func f() -> u8 => c[5] ?? 9
```

```ents
data c: []u8 = [1, 2, 3]
func f(i: u32) -> u8 => c[i] ?? 9
```

```ents
data c: []u8 = [1, 2, 3]
func f() -> u32 => c.len + 1
```

```ents
data c: []u8 = "abc"
func f() -> (t: u32) {
  t = 0
  for i, x in c { t += x + i }
}
```

```ents
data c: []mut u8 = mut [1, 2, 3]
func f(i: u32#3) {
  c[i] = 7
  c[2] += 1
}
```

```ents
data c: []u8 = [1, 2, 3]
func f(i: u32#3) -> *u8 => &c[i]
```

```ents
data c: []u8 = [1, 2, 3]
func f(i: u32#4) -> []u8 => c[i..]
```

```ents
data c: []u8 = [1, 2, 3]
func a() -> []u8 => c[..]
func b() -> []u8 => c[1..]
func d() -> []u8 => c[..2]
func e(i: u32#3) -> []u8 => c[i..3]
func f(i: u32#3) -> []u8 => c[..i]
func g() -> []u8 => c[3..]
func h() -> u32 => c[1..3].len
```

## What is read once, and constants at the ends

A slice a loop walks is read once, before the first pass, and so is what a range or a checked index is taken of, before its bounds. A constant index of an unsigned type is the number its bits are, so the bytes it is from the address are one constant that wraps at 32 bits, and one too large for an `i32` says how to write it.

```ents
data bytes: *mut [8]u8 = mut [1, 2, 3, 4, 5, 6, 7, 8]
global s: []u8 = bytes
func total() -> (t: u32) {
  t = 0
  for x in s {
    t += x
    s = "ab"
  }
}
func counted() -> (t: u32) {
  t = 0
  for i, x in s {
    t += x + i
    s = "ab"
  }
}
func by_ref() -> (t: u32) {
  t = 0
  for &x in s {
    t += x.*
    s = "ab"
  }
}
```

```ents
func total(p: *[4]u32) -> (t: u32) {
  t = 0
  let q = p
  for x in q {
    t += x
    q = p
  }
}
func slices(s: []u32, z: []u32) -> (t: u32) {
  t = 0
  let q = s
  for i, x in q {
    t += x + i
    q = z
  }
}
```

```ents
global s: []u8 = "abcd"
func flip() -> u32 {
  s = "xy"
  return 1
}
func a() -> u8 => s[flip()] ?? 7
func b() -> u8 => s[0] ?? (flip() to u8)
func c() -> u32 => s.len + flip() + s.len
```

```ents
type S = (s: []u8, n: u32)
func put(p: *mut S, s: []u8) {
  p.* = (s, s.len)
}
func swap(p: *mut ([]u8, []u8)) {
  p.* = (p.1, p.0)
}
func keep(p: *mut []u8, q: *[]u8) {
  p.* = q.*
}
func both(p: *mut []u8) {
  p.* = (p.ptr, p.len)
}
```

```ents
func g() -> (u32, u32) => (1, 2)
func h() -> []u8 => "abc"
func put(p: *mut (u32, u32), q: *mut []u8) {
  p.* = g()
  q.* = h()
}
func chain(p: *mut (u32, u32), c: u32) {
  p.* = if c == 0 { g() } elif c == 1 { (p.1, p.0) } else { (c, c) }
}
func slice(q: *mut []u8, c: u32, s: []u8) {
  q.* = if c == 0 { h() } elif c == 1 { s } else { q.* }
}
```

```ents
func over(c: u32, s: []u8, z: []u8) -> (t: u32) {
  t = 0
  for x in if c == 0 { s } elif c == 1 { z } else { "abc" } { t += x }
}
func ranged(c: u32, s: *[8]u8, z: *[8]u8) -> []u8 => (if c == 0 { s } else { z })[1..3]
func len(c: u32, s: []u8, z: []u8) -> u32 => (if c == 0 { s } elif c == 1 { z } else { "abc" }).len
```

```ents
func nothing(p: *[0]u8) -> (t: u32) {
  t = 0
  for x in p { t += x }
}
func one(p: *[1]u8) -> (t: u32) {
  t = 0
  for i, x in p { t += x + i }
}
func zero() -> (t: u32) {
  t = 0
  for i in 0 { t += i }
}
func empty(p: *[4]u8) -> []u8 => p[4..]
func empty0(p: *[4]u8) -> []u8 => p[0..0]
func all(p: *[4]u8) -> []u8 => p[..]
func last(p: *[4]u8) -> []u8 => p[3..4]
```

```ents
func far(p: *[1073741825]u32) -> u32 => p[1073741824]
func far_ref(p: *[1073741825]u32) -> *u32 => &p[1073741824]
func far_range(p: *[1073741825]u32) -> []u32 => p[1073741824..]
func far_field(p: *(a: [1073741823]u32, b: u32, c: u32)) -> u32 => p.b + p.c
func far_store(p: *mut [1073741825]u32) { p[1073741824] = 1 }
```

```errors
array [1073741825]u32 is too large: 4294967300 bytes, more than the 4294967295 a 32-bit memory addresses
array [1073741825]u32 is too large: 4294967300 bytes, more than the 4294967295 a 32-bit memory addresses
array [1073741825]u32 is too large: 4294967300 bytes, more than the 4294967295 a 32-bit memory addresses
type (a: [1073741823]u32, b: u32, c: u32) is too large: 4294967300 bytes, more than the 4294967295 a 32-bit memory addresses
array [1073741825]u32 is too large: 4294967300 bytes, more than the 4294967295 a 32-bit memory addresses
```

```ents
func wide(p: *[4294967295]u8) -> u8 => p[4294967294:u32]
func wide_range(p: *[4294967295]u8) -> []u8 => p[4294967294:u32..]
func wide_all(p: *[4294967295]u8) -> []u8 => p[..]
func wide_loop(p: *[4294967295]u8) -> (t: u32) {
  t = 0
  for x in p { t += x }
}
func wide_index(p: *[4294967295]u8) -> (t: u32) {
  t = 0
  for i, x in p { t += x + (i to u32) }
}
```

```ents
func stride(p: *[3](u32, u8)) -> (t: u32) {
  t = 0
  for x in p { t += x.0 + x.1 }
}
func big(p: *[65536][65536]u8) -> u8 => p[65535][65535]
func big_loop(p: *[3][65536]u8) -> (t: u32) {
  t = 0
  for &row in p { t += row[65535] }
}
```

```errors
array [65536][65536]u8 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
```

```ents
func a(p: [*]u8) -> u8 => p[4294967295:u32]
func b(p: [*]u32) -> u32 => p[4294967295:u32]
func c(p: [*]u32) -> *u32 => &p[4294967295:u32]
func d(p: [*](u32, u32)) -> u32 => p[4294967295:u32].1
func e(p: [*]u64, i: u32) -> u64 => p[i]
func f(p: [*]u32) -> []u32 => p[4294967295:u32..4294967295:u32]
func g(p: [*]u32) -> []u32 => p[1073741824..1073741825]
```

```ents
func a(s: []u32) -> u32 => s[4294967295:u32] ?? 0
func b(s: []u32) -> u32 => s[-1:i32] ?? 0
func c(p: [*]u32) -> []u32 => p[-1:i32..2:i32]
func d(p: [*]u32) -> []u32 => p[3000000000:u32..3000000001:u32]
func e(p: [*]u16) -> u16 => p[-2:i32]
func f(p: [*]u16) -> u16 => p[-2:i8]
func g(p: [*]u16, i: i8) -> u16 => p[i]
func h(s: []u16, i: i8) -> u16 => s[i] ?? 0
func k(s: []u16) -> u16 => s[200:u8] ?? 0
```

```ents
func a(p: *[4294967295]u8) -> u8 => p[4294967294]
func b(p: *[4294967295]u8) -> []u8 => p[4294967294..]
func c(p: *[4294967295]u8) -> []u8 => p[..4294967294]
func d(p: [*]u8) -> u8 => p[4294967296]
func e(p: [*]u8) -> u8 => p[5000000000]
func f(s: []u8) -> u8 => s[4294967294] ?? 0
```

```errors
4294967294 doesn't fit i32: write 4294967294:u32
4294967294 doesn't fit i32: write 4294967294:u32
4294967294 doesn't fit i32: write 4294967294:u32
4294967296 doesn't fit i32
5000000000 doesn't fit i32
4294967294 doesn't fit i32: write 4294967294:u32
```

## A range given to a variable

A range is a slice: given to a variable, a parameter, a result or a field it is its address and its length. A move of a many-pointer beside it is the add that is written.

```ents
type H = (n: u32, q: *[4]u16)
func f(h: *H, s: []u16) -> u32 {
  s = h.q[1..3]
  return s.len
}
```

```ents
type H = (n: u32, q: *[4]u16)
func f(h: *H, s: []u16) -> u32 {
  let t = h.q[1..3]
  return t.len
}
```

```ents
type H = (n: u32, q: *[4]u16)
func g(s: []u16) -> u32 => s.len
func f(h: *H) -> u32 => g(h.q[1..3])
```

```ents
type H = (n: u32, q: *[4]u16)
func f(h: *H) -> []u16 => h.q[1..3]
```

```ents
type H = (n: u32, q: *[4]u16)
func f(h: *H) -> []u16 {
  return h.q[1..3]
}
```

```ents
func f(m: [*]u8, n: u32) -> u8 => m[0] + (m + 0)[1] + (m + n)[0] + m[1]
```

```ents
func f(m: [*]u32) -> u32 => m[0x40000000] + m[0x3fffffff] + m[1]
```

```ents
func f(m: [*]mut u32, k: i32) { m += 0  m -= 0  m += 1  m -= 1  m += -1  m += k }
```

```ents
func f(m: [*]u16) -> [*]u16 => m + (5:u64)
```

```errors
'+' cannot be applied to [*]u16 and u64
```

```ents
data d = [1:u32, 2, 3]
func f(n: u32) -> u32 => (d as [*]u32 + 0)[n] + (d as [*]u32 + 1)[0]
```

```ents
func f(p: *i16, q: *u8, r: *i32) -> i64 => (p.* to i32) to i64 + (q.* to i32) to i64 + (r.* to i64) + (p.* to u32) to i64
```

```ents
func g() -> []u8 => "abc"
func f() -> u32 {
  let v: u64 = 5
  let n = g().len + g().len
  let w: u64 = 5
  return n + (v to u32) + g().len + (w to u32)
}
```

```ents
type H = (n: u32, q: *[4]u16)
func f(h: *H, s: []u16) -> u32 {
  s = h.q[1..3]
  return s.len
}
```

```ents
func g() -> *[4]u16 => &[1, 2, 3, 4]
func f(s: []u16) -> u32 {
  s = g()[1..3]
  return s.len
}
```

```ents
type H = (n: u32, q: *[4]u16)
func f(h: *H, s: []u16, t: []u16) -> u32 {
  (s, t) = (h.q[1..3], h.q[0..1])
  return s.len
}
```

```ents
type H = (n: u32, q: *[4]u16, r: []u16)
func f(h: *mut H) {
  h.r = h.q[1..3]
}
```

```ents
type H = (n: u32, q: *[4]u16)
func f(h: *H, s: []u16, i: u32) -> u32 {
  s = h.q[..3]
  s = h.q[2..]
  s = h.q[..]
  return s.len
}
```

## A fallback for a range

The fallback of `??` on a range is given for the type of the place the value goes to.

```ents
data buf: []mut u8 = mut [0:u8; 20]
func fill(buf: []mut u8) -> u32 => buf.len
func f() -> u32 => fill(buf[2..] ?? "")
```

```errors
a literal is constant: write `[]` for an empty []mut u8
```

```ents
data buf: []mut u8 = mut [0:u8; 20]
func fill(buf: []mut u8) -> u32 => buf.len
func f() -> u32 => fill(buf[2..] ?? "ab")
```

```errors
a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut "ab"`, and use its name, or allocate the memory (lib/stack.ents)
```

```ents
data buf: []mut u8 = mut [0:u8; 20]
func fill(buf: []mut u8) -> u32 => buf.len
func f() -> u32 {
  let s = buf[2..] ?? "ab"
  let t = buf[2..] ?? ""
  let u = buf[2..] ?? &[1, 2]
  return fill(s) + fill(t) + fill(u)
}
```

```errors
a literal is constant, and a []mut u8 is writable: declare a cell, `data name = mut "ab"`, and use its name, or allocate the memory (lib/stack.ents)
a literal is constant: write `[]` for an empty []mut u8
a literal is constant, and a []mut u8 is writable: declare a cell, `data name: []mut u8 = mut [1, 2]`, and use its name, or allocate the memory (lib/stack.ents)
```

```ents
func fill(buf: []mut u8) -> u32 => buf.len
func f() -> u32 {
  let s: []mut u8 = ""
  let t: *mut [0]u8 = ""
  let u: [*]mut u8 = ""
  return 0
}
data e: []mut u8 = ""
data g: *mut [0]u8 = ""
```

```errors
a literal is constant: write `[]` for an empty []mut u8
a literal is constant: write `mut ""` for a *mut [0]u8
a literal is constant: write `[]` for an empty []mut u8
a literal is constant, and a *mut [0]u8 is writable: declare a cell, `data name = mut ""`, and use its name, or allocate the memory (lib/stack.ents)
a literal is constant, and a [*]mut u8 is writable: declare a cell, `data name = mut ""`, and use its name, or allocate the memory (lib/stack.ents)
```

<!-- spec:end -->
