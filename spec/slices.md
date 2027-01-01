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

The slice may be computed, and is computed once.

```ents
data buf = mut [0:u8; 12]
data big = mut [7:u8; 12]
global calls: u32 = 0
func g() -> *mut [12]u8 { calls += 1  return buf }
func picked(k: u32, c: bool) -> u32 {
  let v = k & 7
  return (if c { big } else { buf })[..v].len
}
func rest(k: u32, c: bool) -> u32 {
  let v = k & 7
  return (if c { return 3 } else { buf })[v..12].len
}
func called(k: u32) -> u32 {
  let v = k & 7
  return g()[..v].len + g()[v..].len
}
test "the length of a range of what is computed" {
  assert picked(13, true) == 5 && rest(9, false) == 11 && rest(9, true) == 3
  assert called(3) == 12 && calls == 2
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

A captured variable is a copy of what it is a copy of outside, and a variable of a nested function is its own.

```ents
type R = (a: [2]u16, n: u8)
func f(p: *[2]u16) -> u16 => p[0]
func captured(p: *R) -> u16 {
  let w = p.a
  func g() -> u16 => f(w)
  return g()
}
func inside(p: *R) -> u16 {
  let w = p.a
  func g(n: u32, v: [2]u16) -> u16 => f(v)
  return g(1, w)
}
func around(p: *R, v: [2]u16) -> u16 {
  func g() -> u16 {
    let w = p.a
    return w[0]
  }
  return f(v) + g()
}
```

```errors
argument 1: cannot assign [2]u16 to *[2]u16: w is a copy of p.a; for its address, write let w = &p.a
argument 1: cannot assign [2]u16 to *[2]u16
argument 1: cannot assign [2]u16 to *[2]u16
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

## A range that is filled

`range = value` gives every element the value, which is computed once, after the range. Bytes, and zeros or ones of any element, are one `memory.fill`; any other value is stored into each element in a loop. A length of 0 writes nothing.

```ents
type Pt = (x: i32, y: i32)
type Cell = (tag: u8, n: u32, k: u16)
data bytes = mut [9:u8; 16]
data words = mut [9:u32; 8]
data shorts = mut [9:i16; 4]
data wides = mut [9:u64; 4]
data halves = mut [9.5:f32, 8.5, 7.5]
data flags = mut [true, false, true]
data pts = mut [Pt(1, 2), Pt(3, 4), Pt(5, 6)]
data cells = mut [Cell(1, 2, 3), Cell(4, 5, 6)]
data names = mut ["a":[]u8, "bc", "def"]
data rows = mut [[1:i32, 2, 3], [4, 5, 6]]
data held = mut (n: 7:u32, items: [1:u8, 2, 3, 4], used: 9:u32)
global made: u32 = 0

func next() -> u32 {
  made += 1
  return made
}

test "bytes" {
  bytes[..] = 1
  assert bytes[0] == 1 && bytes[15] == 1
  bytes[4..8] = 0
  assert bytes[3] == 1 && bytes[4] == 0 && bytes[7] == 0 && bytes[8] == 1
  bytes[14..] = 'z'
  assert bytes[13] == 1 && bytes[14] == 'z' && bytes[15] == 'z'
  bytes[3..3] = 5
  bytes[0..0] = 5
  assert bytes[3] == 1 && bytes[0] == 1
}

test "wider elements" {
  words[..] = 7
  assert words[0] == 7 && words[7] == 7
  words[2..5] = 0
  assert words[1] == 7 && words[2] == 0 && words[4] == 0 && words[5] == 7
  words[..2] = 0xffffffff
  assert words[1] == 0xffffffff && words[2] == 0
  shorts[1..3] = -1
  assert shorts[0] == 9 && shorts[1] == -1 && shorts[2] == -1 && shorts[3] == 9
  shorts[..] = 300
  assert shorts[3] == 300
  wides[..] = 0x123456789
  assert wides[0] == 0x123456789 && wides[3] == 0x123456789
  halves[..] = -0.0
  assert 1.0:f32 / halves[2] < 0.0
  halves[1..] = 1.5
  assert halves[1] == 1.5 && halves[2] == 1.5
  flags[..] = true
  assert flags[1]
}

test "the value is computed once" {
  words[..] = next()
  assert words[0] == 1 && words[7] == 1 && made == 1
  words[..0] = next()
  assert words[0] == 1 && made == 2
}

test "elements of several registers" {
  pts[1..] = (7, 8)
  assert pts[0].x == 1 && pts[1].y == 8 && pts[2].x == 7
  pts[..] = pts[0]
  assert pts[2].x == 1 && pts[2].y == 2
  pts[..] = (0, 0)
  assert pts[0].y == 0 && pts[2].x == 0
  cells[..] = (tag: 1, n: 0x01010101, k: next() as u16)
  assert cells[1].tag == 1 && cells[1].n == 0x01010101 && cells[1].k == cells[0].k
  names[..2] = "?"
  assert names[0].len == 1 && names[1].len == 1 && names[2].len == 3
  rows[..] = [7, 8, 9]
  assert rows[0][0] == 7 && rows[1][2] == 9
  rows[..1] = rows[1]
  assert rows[0][2] == 9
}

test "an array in a struct is filled where it lies" {
  held.items[..] = 5
  assert held.n == 7 && held.items[0] == 5 && held.items[3] == 5 && held.used == 9
  held.items[1..3] = 0
  assert held.items[0] == 5 && held.items[1] == 0 && held.items[2] == 0 && held.items[3] == 5
}
```

A literal after `&` that is a value of one element is a fill of its address; one that is not is the elements to copy.

```ents
data sizes: *mut [3][]u32 = mut [[1], [2, 3], [4]]
data bytes = mut [0:u8; 4]
test "one or many" {
  sizes[1..] = &[7:u32, 8]
  assert sizes[0].len == 1 && sizes[1].ptr == sizes[2].ptr && sizes[2].len == 2
  bytes[1..3] = &[5, 6]
  assert bytes[0] == 0 && bytes[1] == 5 && bytes[2] == 6 && bytes[3] == 0
}
```

## A range that is copied into

A slice, a pointer to an array or a range of one is copied by one `memory.copy`, also where the two overlap. An array that is part of a value in memory is copied from where it lies, and one held in registers is stored element by element.

```ents
type Row = (n: u32, items: [4]u8, more: [6]u32)
data digits = "0123456789"
data out = mut [0:u8; 8]
data nums = [1:u32, 2, 3, 4, 5, 6]
data into = mut [0:u32; 6]
data row = mut Row(1, [1, 2, 3, 4], [1, 2, 3, 4, 5, 6])
data grid = mut [[1:i32, 2], [3, 4], [5, 6]]
data names = mut ["a":[]u8, "bc", "def"]

func part(from: []u8, at: u32) { out[0..4] = from[at..at + 4] }
func pair(a: u8, b: u8) -> [2]u8 => [a, b]

test "a slice, a pointer to an array and a range" {
  out[..] = digits[1..9]
  assert out[0] == '1' && out[7] == '8'
  out[2..5] = "xyz"
  assert out[1] == '2' && out[2] == 'x' && out[4] == 'z' && out[5] == '6'
  part(digits, 6)
  assert out[0] == '6' && out[3] == '9' && out[4] == 'z'
  into[..] = nums
  assert into[5] == 6
  into[1..4] = nums.ptr[3..6]
  assert into[0] == 1 && into[1] == 4 && into[3] == 6 && into[4] == 5
}

test "the two may overlap" {
  out[..] = digits[0..8]
  out[2..8] = out[0..6]
  assert out[1] == '1' && out[2] == '0' && out[7] == '5'
  out[0..6] = out[2..8]
  assert out[0] == '0' && out[5] == '5'
  names[..2] = names[1..]
  assert names[0].len == 2 && names[1].len == 3 && names[2].len == 3
}

test "an array" {
  out[..] = [0; 8]
  out[1..4] = [1, 2, 3]
  assert out[0] == 0 && out[1] == 1 && out[3] == 3 && out[4] == 0
  out[6..] = pair(8, 9)
  assert out[6] == 8 && out[7] == 9
  row.items[..] = [5, 6, 7, 8]
  out[4..] = row.items
  assert out[4] == 5 && out[7] == 8
  into[..] = row.more
  row.more[2..] = into[..4]
  assert row.more[1] == 2 && row.more[2] == 1 && row.more[5] == 4
  grid[..2] = [[7, 8], grid[2]]
  assert grid[0][1] == 8 && grid[1][0] == 5
}

test "nothing" {
  out[..] = digits[0..8]
  out[3..3] = ""
  out[..0] = digits[4..4]
  assert out[3] == '3' && out[0] == '0'
}
```

Elements of another type are copied where their bytes are the same.

```ents
data buf = mut [0:u8; 4]
data low: []u8#4 = [1, 2, 3, 1]
data at: *mut [2]*u8 = mut [&1:u8, &2:u8]
func borrow(ps: []*mut u8) { at[..ps.len] = ps }
test "a value passes with the bytes it has" {
  buf[..] = low
  assert buf[2] == 3
  borrow(&[&buf[1], &buf[2]])
  assert at[0].* == 2 && at[1].* == 3
}
```

## What is tested where a range is written

Bounds that nothing proves are tested where the assignment runs, `start <= end <= len`, and so are the two lengths of a copy that are no one sum. The tests come after both sides are computed and before anything is written. These pin which tests are made, by the bytes.

```ents
data buf = mut [0:u8; 32]
data words = mut [0:u32; 16]
func proven(d: []mut u8, m: [*]mut u8, a: u32, n: u32, k: u32#33) {
  d[..] = 0
  m[..n] = 0
  m[a..n] = 0
  buf[..k] = 0
  buf[k..] = 0
  buf[k..k] = 0
  if n <= d.len { d[..n] = 0 }
  if a <= n && n <= 32 { buf[a..n] = 0 }
}
func tested(d: []mut u8, a: u32, n: u32) {
  d[..n] = 0
  d[a..] = 0
  d[a..n] = 0
  buf[..n] = 0
  buf[a..a + n] = 0
  d[a..n + a] = 0
  words[..n] = 7
  words[2..n] = 7
}
func sources(d: []mut u8, s: []u8, q: [*]u8, a: u32, n: u32) {
  buf[0..4] = s[a..a + 4]
  buf[0..4] = q[a..a + 4]
  d[..n] = s[..n]
  d[a..n] = s[..n]
  buf[..n] = "abcd"
  buf[a..a + 4] = "abcd"
}
test "a range that fits" {
  tested(buf, 1, 2)
  sources(buf, "0123456789", buf[8..].ptr, 0, 4)
}
```

What the source holds is compared with the range where the two lengths are not one sum: of the lengths of slices, variables, their parts and constants, and of what lies in memory up to the first write or call.

```ents
type T = (at: u32, used: u32, items: [4]u8)
global count: u32 = 2
data t = mut T(1, 2, [1, 2, 3, 4])
data buf = mut [0:u8; 64]
func call() -> u32 => count
func same(d: [*]mut u8, q: [*]u8, s: []u8, p: *mut T, a: u32, b: u32, c: u32, i: i32) {
  d[a..a + s.len] = s
  d[a..a + b] = q[..b]
  d[a..b + a] = q[c..c + b]
  d[a..b - 1] = q[a + 1..b]
  d[a * 2..a * 3] = q[..a]
  d[..i as u32] = q[a..(a as i32 + i) as u32]
  d[p.used..p.used + s.len] = s
  d[..p.items.len] = p.items
  d[count..count + s.len] = s
  d[..count] = q[a..a + count]
  let end = a + s.len
  d[a..end] = s
  let r = q[a..b]
  d[c..c + b - a] = r
}
func other(d: [*]mut u8, q: [*]u8, s: []u8, p: *mut T, a: u32, b: u32, v: u8, w: u8) {
  d[..a] = q[..b]
  d[a..b] = q[a + 1..b]
  d[..a * b] = q[..b * a]
  d[..a / 2] = q[..a / 2]
  d[w..w + v] = q[..v]
  d[..s.len + 1] = s
  d[..call()] = q[..call()]
}
func written(d: [*]mut u8, q: [*]u8, s: []u8, p: *mut T, a: u32, b: u32) {
  let end = a + s.len
  a += 1
  d[a..end] = s
  let last = p.used + s.len
  p.at = 3
  d[p.used..last] = s
  let past = count + s.len
  d[count..past] = s
  d[..count] = (if b == 1 { count = 2
    q } else { q })[..count]
  let e = b + s.len
  s.len = 1
  d[b..e] = s
}
```

Only what a pointer, a slice or a call gives by its value is tested as well: what the source computes, it computes before any test.

```ents
data buf = mut [0:u8; 8]
data log = mut [0:u32; 4]
global at: u32 = 0
func note(n: u32) -> u32 {
  let i = at
  if i < 4 { log[i] = n }
  at += 1
  return n
}
func bytes(n: u32) -> []u8 {
  note(n)
  return "abcd"
}
func through(p: *mut [8]u8, n: u32) -> *mut [8]u8 {
  note(n)
  return p
}
test "the range, its bounds, then the value" {
  let p = through(buf, 1)
  p[note(2)..note(6)] = bytes(3)
  assert at == 4 && log[0] == 1 && log[1] == 2 && log[2] == 6 && log[3] == 3
  assert buf[1] == 0 && buf[2] == 'a' && buf[5] == 'd' && buf[6] == 0
}
```

A value that writes what the range was computed from leaves the range as it was.

```ents
data buf = mut [0:u8; 8]
data other = mut [0:u8; 8]
data ends = mut [2:u8, 6]
global into: []mut u8 = buf
func moved(d: []mut u8, a: u32, n: u32) {
  d[a..n] = if a == 2 { d = other
    a = 0
    n = 8
    5 } else { 6 }
}
func turn() -> u8 {
  into = other
  ends[..] = 0
  return 9
}
test "computed first" {
  moved(buf, 2, 4)
  assert buf[1] == 0 && buf[2] == 5 && buf[3] == 5 && buf[4] == 0
  assert other[0] == 0 && other[7] == 0
  into[ends[0] as u32..ends[1] as u32] = turn()
  assert buf[1] == 0 && buf[2] == 9 && buf[5] == 9 && buf[6] == 0 && other[2] == 0
}
```

So its length is the sum it was where it was computed: of `d[a..a + 2]` it is 2, whatever the value then gives `a`, and nothing is compared.

```ents
data buf = mut [0:u8; 8]
data other = mut [0:u8; 8]
func moved(d: [*]mut u8, q: [*]u8, a: u32) {
  d[a..a + 2] = (if a == 1 { a = 4
    d = other
    q } else { q })[..2]
}
test "computed first" {
  moved(buf, "xy".ptr, 1)
  assert buf[1] == 'x' && buf[2] == 'y' && buf[4] == 0 && other[4] == 0
}
```

## A count that is known to be few

The bytes of a fill or a copy are a number of 32 bits, so a count of wider elements is tested where it could be more. It is not where it is the length of what lies in memory, where its range or a comparison bounds it, or where a fill or a copy of so many ran.

```ents
func untested(w: [*]mut u32, wq: [*]u32, d: []mut u32, r: []u32, n: u32, k: u32#9, h: u16) {
  d[..] = 0
  d[..n] = 0
  w[..r.len] = 0
  w[n..n + r.len] = r
  w[..n] = r
  w[..k] = 0
  w[..h] = 0
  let m = r.len
  w[..m] = 0
  let x = wq[..n]
  w[..x.len] = 0
}
func tested(w: [*]mut u32, q: [*]mut u64, wq: [*]u32, r: []u32, a: u32, n: u32) {
  w[..n] = 0
  w[a..n] = 7
  w[..a] = wq[..a]
  q[..r.len] = 0
  w[..r.len + 1] = 0
  w[..r.len - n] = 0
}
func compared(w: [*]mut u32, a: u32, b: u32, n: u32) {
  assert n <= 100
  w[..n] = 7
  w[a..a + n] = 0
  w[a..n] = 0
  if a <= n { w[a..n] = 0 }
  assert b <= 1073741824
  w[..b] = 0
}
func ran(w: [*]mut u32, d: [*]mut u64, a: u32, n: u32) {
  w[..n] = 0
  w[a..a + n] = 1
  d[..n] = 0
  w[..n] = 2
  n += 1
  w[..n] = 3
  if a == 1 { w[..a] = 0 }
  w[..a] = 1
}
```

What a fill or a copy says of its count proves an index as a comparison does, until the count is written.

```ents
func f(d: *[1073741824]u8, w: [*]mut u32, n: u32) -> u8 {
  w[..n] = 0
  return d[n]
}
```

```ents
func f(d: *[1073741824]u8, w: [*]mut u32, n: u32) -> u8 {
  w[..n] = 0
  n += 1
  return d[n]
}
func g(d: *[1073741823]u8, w: [*]mut u32, n: u32) -> u8 {
  w[..n] = 0
  return d[n]
}
func h(d: *[1073741824]u8, w: [*]mut u32, n: u32) -> u8 {
  if n > 3 { w[..n] = 0 }
  return d[n]
}
func i(w: [*]mut u32, n: u32) {
  w[..n] = 0
  let few: u32#1073741824 = n
}
```

```errors
The fill or copy of 'w[..n]' limited its count, but 'n' is assigned on line 3: compare the index before this index
runtime index on *[1073741823]u8 requires 'if let' or '??'
runtime index on *[1073741824]u8 requires 'if let' or '??'
cannot assign u32 to u32#1073741824
```

## A row whose parts are known to fit

A value that can be assigned to one element is a fill, and what is known of the parts of a variable says that of a row too.

```ents
data m: *mut [3][2]u32#8 = mut [[0, 0]; 3]
func rows(x: u32) {
  let v = [x & 7, 1]
  m[1] = v
  m[1..] = v
}
func both(x: u32) {
  let v = [[x & 7, 1], [2, 3]]
  m[1..] = v
}
test "two rows" {
  rows(13)
  assert m[0][0] == 0 && m[1][0] == 5 && m[2][0] == 5 && m[2][1] == 1
  both(12)
  assert m[0][0] == 0 && m[1][0] == 4 && m[1][1] == 1 && m[2][0] == 2 && m[2][1] == 3
}
```

```ents
data m: *mut [3][2]u32#8 = mut [[0, 0]; 3]
func rows(x: u32) {
  let v = [x, 1]
  m[1..] = v
}
func typed(v: [2]u32) { m[1..] = v }
```

```errors
cannot assign [2]u32 to [2][2]u32#8
cannot assign [2]u32 to [2][2]u32#8
```

## What a fill or a copy ends

A fill and a copy write memory, as any store does: what a comparison said of a place in memory is said no more.

```ents
type Cursor = (at: u32)
data buf = mut [0:u8; 8]
func fill(q: *mut Cursor, all: [*]mut u32) -> u8 {
  return 0 when q.at >= 8
  all[..1] = 40
  return buf[q.at]
}
func copy(cs: *mut [2]u32, from: *[2]u32) -> u8 {
  return 0 when cs[1] >= 8
  cs[..] = from
  return buf[cs[1]]
}
func later(cs: *mut [2]u32) -> u8 {
  return 0 when cs[1] >= 8
  let sum: u8 = 0
  for i in 2 {
    sum += buf[cs[1]]
    cs[..] = 40
  }
  return sum
}
func called(cs: *mut [2]u32) -> u8 {
  func wipe() { cs[..] = 40 }
  return 0 when cs[1] >= 8
  wipe()
  return buf[cs[1]]
}
func kept(cs: *mut [2]u32) -> u8 {
  let i = cs[1]
  return 0 when i >= 8
  cs[..] = 40
  return buf[i]
}
```

```errors
runtime index on *mut [8]u8 requires 'if let' or '??'
runtime index on *mut [8]u8 requires 'if let' or '??'
runtime index on *mut [8]u8 requires 'if let' or '??'
runtime index on *mut [8]u8 requires 'if let' or '??'
```

## What an assignment to a range refuses

```ents
data buf = mut [0:u8; 8]
data text = "abcd"
func a() { buf[..] += 1 }
func b() { text[..] = 0 }
func c(s: []u8) { s[1..] = "a" }
func d(n: u32) { n[..] = 1 }
func e(p: [*]mut u8) { p[..] = 0 }
func f() { buf[4..2] = 0 }
func g() { buf[..9] = 0 }
func h() { nope[..] = nor }
```

```errors
a range can only be assigned with =
cannot write through a const range — use *mut or []mut for mutable access
cannot write through a const range — use *mut or []mut for mutable access
cannot take a range of u32: use a slice or a pointer to an array of N elements, *[N]T
a range on a many-pointer needs an end: it has no length
range 4..2 is out of bounds for *mut [8]u8
range 0..9 is out of bounds for *mut [8]u8
unknown identifier 'nope'
```

```ents
type Edge = (a: i32, b: f32)
type Row = (at: *mut Edge, n: u32)
data buf = mut [0:u8; 8]
data edges = mut [Edge(1, 2.0)]
data rows = mut [[1:i32, 2], [3, 4]]
data wide = mut [1:u32, 2]
data ptrs: *mut [2]*[4]u8 = mut ["abcd", "efgh"]
func a(n: u32) { buf[..] = n }
func b() { buf[..] = 256 }
func c() { buf[..] = 1.5 }
func d(t: *Row) { t.at[..] = 0 }
func e() { edges[..] = 0 }
func f(es: [*]mut Row) { es[..1] = 0 }
func g() { edges[..] = (1, 2.0, 3) }
func h() { rows[..] = 0 }
func i() { rows[0..1] = 7 }
func j() { ptrs[..] = 'a' }
func k() { ptrs[..] = 0 }
func l(w: []u32) { buf[..] = w }
func m() { wide[..] = "abcdefgh" }
```

```errors
fill value: cannot assign u32 to u8
fill value: cannot assign int(256) to u8
fill value: cannot assign float(1.5) to u8
cannot take a range of *mut Edge: use a slice or a pointer to an array of N elements, *[N]T
fill value: cannot assign int(0) to Edge: a fill takes an Edge, such as (0, 0.0)
fill value: cannot assign int(0) to Row
fill value: cannot assign (int(1), float(2), int(3)) to Edge
a fill of rows's rows takes a row, [2]i32, not a number: to fill each row, write for i in rows.len { rows[i][..] = 0 }
a fill of rows's rows takes a row, [2]i32, not a number: to fill each row, write for i in rows.len { rows[i][..] = 7 }
a fill of pointers takes a pointer, not a number: for an address, write 97 as *[4]u8
a fill of pointers takes a pointer, not a number: a plain pointer is never 0
cannot copy []u32 into a range of u8
cannot copy *[8]u8 into a range of u32
```

```ents
data buf = mut [0:u8; 8]
data wide = mut [0:u32; 4]
func a() { buf[0..4] = "abc" }
func b() { buf[0..2] = [1, 2, 3] }
func c() { buf[0..2] = [1, 300] }
func d() { buf[0..2] = &[300, 1] }
func e(n: u32) { buf[0..2] = &[n, 1] }
func f(q: [*]u8) { buf[..] = q }
func g(q: [*]u8) { buf[..] = (q) }
func h(m: [*]mut u32) { m[..1073741824] = 0 }
func i(m: [*]mut u32, q: [*]u32, n: u32) { m[..n] = q[..1073741824] }
func j(m: [*]mut u32) { m[..1073741823] = 0 }
func k(held: [2]u32) { buf[0..2] = held }
```

```errors
cannot copy 3 elements into a range of 4
cannot copy 3 elements into a range of 2
cannot assign int(300) to u8
cannot assign int(300) to u8
cannot assign u32 to u8
[*]u8 has no length to copy: copy a range of it, q[..n]
[*]u8 has no length to copy: copy a range of it, (q)[..n]
a range of 1073741824 u32 is 4294967296 bytes, more than memory holds
a range of 1073741824 u32 is 4294967296 bytes, more than memory holds
cannot assign [2]u32 to [2]u8
```

## A range is computed once, and its loop may write what it was computed from

The range a loop walks is computed before the first pass. What a pass writes to a variable that the range was read from changes no later pass: neither where the range ends, nor where it starts, nor the slice it is a range of.

```ents
data buf = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
data far = [100:u8; 64]
func the_end(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  for v in p[i..j] { r += v as u32  j = 40 }
  return r
}
func the_address(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  for v in p[i..j] { r += v as u32  p = far.ptr }
  return r
}
func the_start(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  for v, k in p[i..j] { r += v as u32 * k  i = 40 }
  return r
}
func a_count(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  for v in p[i..i + j] { r += v as u32  i = 9  j = 40 }
  return r
}
func from_0(p: [*]u8, j: u32) -> u32 {
  let r: u32 = 0
  for v, k in p[0..j] { r += v as u32 * k  j = 40  p = far.ptr }
  return r
}
func by_address(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  for &v in p[i..j] { r += v.* as u32  j = 40  p = far.ptr }
  return r
}
func a_slice(s: []u8) -> u32 {
  let r: u32 = 0
  for v in s { r += v as u32  s = far[..1] }
  return r
}
test "as it was before the first pass" {
  assert the_end(buf.ptr, 2, 5) == 12 && the_address(buf.ptr, 2, 5) == 12 && the_start(buf.ptr, 2, 5) == 14
  assert a_count(buf.ptr, 2, 3) == 12 && from_0(buf.ptr, 3) == 8 && by_address(buf.ptr, 2, 5) == 12
  assert a_slice(buf[..3]) == 6
}
```

Whoever writes it: a loop inside, a nested function, a deferred call, or a write of a part of a tuple or of a global.

```ents
data buf = [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
global first: u32 = 2
global past: u32 = 5
func loops(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  for v in p[i..j] {
    r += v as u32
    for w in p[i..j] { r += w as u32  j = 2  i = 1 }
  }
  return r
}
func nested(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  func write() { j = 40  i = 7 }
  for v in p[i..j] { r += v as u32  write() }
  return r
}
func deferred(p: [*]u8, i: u32, j: u32) -> u32 {
  let r: u32 = 0
  func write(x: u32) { j = x }
  for v in p[i..j] { defer write(50)  r += v as u32 }
  return r
}
func a_part(p: [*]u8, t: (a: u32, b: u32)) -> u32 {
  let r: u32 = 0
  for v in p[t.a..t.b] { r += v as u32  t.b = 40 }
  return r
}
func a_tuple(p: [*]u8, t: (a: u32, b: u32)) -> u32 {
  let r: u32 = 0
  for v in p[t.a..t.b] { r += v as u32  t = (3, 9) }
  return r
}
func of_globals(p: [*]u8) -> u32 {
  let r: u32 = 0
  for v in p[first..past] { r += v as u32  past = 40 }
  return r
}
func a_number(n: u32) -> u32 {
  let r: u32 = 0
  for i in n { r += i  n = 40 }
  return r
}
test "as it was before the first pass" {
  assert loops(buf.ptr, 2, 5) == 28 && nested(buf.ptr, 2, 5) == 12 && deferred(buf.ptr, 2, 5) == 12
  assert a_part(buf.ptr, (2, 5)) == 12 && a_tuple(buf.ptr, (2, 5)) == 12 && of_globals(buf.ptr) == 12
  assert a_number(5) == 10
}
```

A range that is filled is where it was before its value is computed, and as long.

```ents
data buf = mut [0:u8; 12]
data far = mut [7:u8; 64]
data wide = mut [0:u32; 12]
func the_end(i: u32, j: u32) -> u32 {
  buf[i..j] = if i > 0 { j = 100  5 } else { 6 }
  return j
}
func the_slice(s: []mut u8, i: u32, j: u32) -> u32 {
  s[i..j] = if i > 0 { s = far[..]  j = 1  5 } else { 6 }
  return j
}
func of_words(i: u32, j: u32) -> u32 {
  wide[i..j] = if i > 0 { i = 0  j = 2  5 } else { 6 }
  return j
}
test "filled where it was" {
  assert the_end(1, 4) == 100 && buf[0] == 0 && buf[1] == 5 && buf[3] == 5 && buf[4] == 0
  buf[..] = 0
  assert the_slice(buf, 1, 4) == 1 && buf[1] == 5 && buf[3] == 5 && buf[4] == 0 && far[1] == 7
  assert of_words(1, 4) == 2 && wide[0] == 0 && wide[1] == 5 && wide[3] == 5 && wide[4] == 0
}
```

## A pattern that writes a global

An assignment by a pattern writes the globals it names, as any assignment does. So the two counts below are not one number, and whether they are is tested before a byte is copied.

```ents
data dst = mut [0:u8; 12]
data src = mut [7:u8; 3]
global g: u32 = 9
global h: u32 = 0
func f(c: bool, s: []u8) {
  dst[..g] = (if c { (g, h) = (3, 1)  s } else { s })[..g]
}
test "as many as there were" {
  g = 3
  f(false, src)
  assert dst[2] == 7 && dst[3] == 0
}
```

## A range that a variable holds for a loop

Where only loops read the variable that a `let` gives a range, each loop walks the range itself, from its start to its end, as they were at the `let`. The index and the start, summed, are the place of the walk.

```ents
data row = [3:u8, 5, 7, 11, 13, 17, 19, 23]
func sum(m: []u8, a: u32, b: u32) -> u32 {
  return 0 when a > b || b > m.len
  let r: u32 = 0
  let s = m[a..b]
  a = 0
  b = 1
  m = ""
  for v in s { r += v as u32 }
  for i, v in s { r += v as u32 * i }
  return r
}
func constant() -> u32 {
  let r: u32 = 0
  let s = row[2..6]
  for v in s { for &w in s { r += v as u32 * w.* as u32 } }
  return r
}
func placed(m: []u8, a: u32, b: u32) -> u32 {
  return 0 when a > b || b > m.len
  let r: u32 = 0
  for i, v in m[a..b] { r += (a + i) * v as u32 + (i + a) }
  return r
}
func changed(m: []u8, a: u32) -> u32 {
  return 0 when a > m.len
  let r: u32 = 0
  let s = m[a..]
  for i, v in s { r += v as u32 + i  a += 1  m = "x" }
  return r + a
}
func inside(m: []u8, a: u32, b: u32) -> u32 {
  return 0 when a > b || b > m.len
  let r: u32 = 0
  let s = m[a..b]
  func add() { for v in s { r += v as u32 } }
  add()
  for v in s { r += v as u32 }
  return r
}
inline func total(m: []u8, a: u32) -> u32 {
  return 0 when a > m.len
  let r: u32 = 0
  let s = m[a..]
  for v in s { r += v as u32 }
  return r
}
func twice(a: u32) -> u32 => total(row, a) * 1000 + total(row, a + 1)
// what does more than loop over it reads the slice
func more(m: []u8, a: u32) -> u32 {
  return 0 when a > m.len
  let r: u32 = 0
  let s = m[a..]
  for v in s { r += v as u32 }
  return r + s.len
}
test "each walks the range as it was" {
  assert sum(row, 2, 5) == 7 + 11 + 13 + 11 + 26 && constant() == 48 * 48
  assert placed(row, 2, 4) == 2 * 7 + 3 * 11 + 5 && changed(row, 6) == 19 + 23 + 1 + 8
  assert inside(row, 0, 3) == 30 && twice(6) == 42023 && more(row, 6) == 44
}
```

## An array given to every element of a slice of slices

`names[..] = v` fills where `v` is an element, so an array whose address is a `[]u8` fills a slice of those.

```ents known-bug=#928
data names = mut ["a":[]u8, "bc", "def"]
data two = [1:u8, 2]
test "each element is the array" {
  names[..] = &[1, 2]
  assert names[0].len == 2 && names[2].len == 2 && names[2][1] == 2
  names[..2] = "xyz"
  assert names[1].len == 3 && names[1][2] == 'z' && names[2].len == 2
  names[1..] = two
  assert names[0].len == 3 && names[1].len == 2 && names[1][0] == 1
}
```

## A range's address and bounds are the ones that were computed

What comes after them, an end after a start and a value after both, may write what they were computed from.

```ents
data six = [1:u8, 2, 3, 4, 5, 6]
data eight = [0:u8, 1, 2, 3, 4, 5, 6, 7]
data into = mut [0:u8; 6]
func by_value(c: bool, a: u32, b: u32) {
  let x: []u8 = six
  let y: []mut u8 = into
  y[a..b] = if c {
    a = 9
    x[..2]
  } else { x[2..4] }
}
func by_end(c: bool, a: u32) -> u32 {
  let s: [*]u8 = eight
  let r = s[a..if c {
    a = 5
    6
  } else { 7 }]
  return r.len * 10 + a
}
test "a start that the value sets" {
  by_value(true, 3, 5)
  assert into[3] == 1 && into[4] == 2 && into[5] == 0
}
test "a start that the end sets" { assert by_end(true, 2) == 45 && by_end(false, 2) == 52 }
```

A slice in memory that an index is taken of is read before the index is computed, and so is one whose range is tested before a value that writes it.

```ents
type H = (s: []mut u8, n: u32)
data long = mut [1:u8, 2, 3, 4]
data short = mut [9:u8]
data h: *mut H = mut (long, 0)
func swaps() -> u32 {
  h.s = short
  return 2
}
func reads() -> u8 => h.s[swaps()] ?? 0
func fills(a: u32, b: u32) {
  h.s = long
  h.s[a..b] = if a < b {
    h.s = short
    7
  } else { 8 }
}
test "the slice that was there" {
  assert reads() == 3 && h.s.len == 1
  fills(1, 3)
  assert long[0] == 1 && long[1] == 7 && long[2] == 7 && long[3] == 4 && short[0] == 9
}
```

A range that does not fit is found so after the value is computed, so a value that returns never comes to it.

```ents
data xs = mut [1:u8, 2, 3, 4]
data ys = [5:u8, 6]
func fill(s: []mut u8, a: u32, c: bool) -> u32 {
  s[a..a + 2] = if c { return 1 } else { a as u8 }
  return 2
}
func copy(s: []mut u8, a: u32, c: bool) -> u32 {
  s[a..a + 2] = if c { return 1 } else { ys }
  return 2
}
test "returned from inside the value" {
  assert fill(xs, 100, true) == 1 && copy(xs, 100, true) == 1
  assert fill(xs, 1, false) == 2 && xs[1] == 1 && xs[2] == 1 && xs[3] == 4
  assert copy(xs, 2, false) == 2 && xs[2] == 5 && xs[3] == 6
}
```

So are those of the range that a copy goes to, whose value may assign the slice it is of or a bound of it.

```ents
data mem = mut [0:u8; 16]
func ini() { for i in 16 { mem[i] = (i % 10) as u8 } }
func shown() -> u32 {
  let r: u32 = 0
  for v in mem[0..6] { r = r * 10 + v }
  return r
}
func a_slice(b: u32, c: bool) -> u32 {
  let xs: []mut u8 = mem[0..6]
  let n = xs.len - b
  xs[b..] = (if c { xs = mem[12..13]  mem } else { mem })[10..10 + n]
  return shown()
}
func a_bound(b: u32, c: bool) -> u32 {
  let e: u32 = 6
  let xs: []mut u8 = mem
  xs[b..e] = (if c { e = 1  mem } else { mem })[10..14]
  return shown()
}
test "a copy goes to the range that was computed" {
  ini()
  assert a_slice(2, true) == 10123
  ini()
  assert a_bound(2, true) == 10123
}
```

## Two slices compared

Two slices are equal where their addresses and their lengths are, whatever lies there. Each side is computed once, the left one first, and what the right one writes is not seen in the left.

```ents
data text = mut [1:u8, 2, 1, 2]
global held: []u8 = "abcd"
global runs: u32 = 0
func next(s: []u8) -> []u8 {
  runs = runs * 10 + s.len
  return s
}
func swap() -> []u8 {
  held = "x"
  return held
}
func fresh() -> []u8 {
  held = "abcd"
  return held
}
test "by where they lie" {
  let (a, b): ([]u8, []u8) = (text[0..2], text[2..4])
  assert a != b && a == a && a == text[..2] && a != text[..3] && !(a == b)
  let whole: []u8 = text
  assert whole == text[..] && whole[..0] != whole[..1] && whole[..1] == whole[..1]
}
test "each side once, in order" {
  assert next(text[..1]) != next(text[..2]) && runs == 12
}
test "the left one is read first" {
  assert held != swap()
  assert held.len == 1 && fresh() == held
  let s: []u8 = text[..2]
  assert !(s == (if runs > 0 { s = text[1..]  s } else { s }))
}
```

```ents
func f(s: []u8, t: []mut u8, n: u32#4) -> bool => s == t && s.len >= 4 && s[..n] == s[1..4]
```

```ents
type Lane = (id: u8, cells: []u8)
data four = [1:u8, 2, 3, 4]
data lane: *Lane = (1, four)
func f(p: *Lane, x: Lane) -> bool => p.cells == x.cells && x.cells != four[1..]
test "a field" { assert f(lane, (2, four)) && !f(lane, (2, four[1..])) && !f(lane, (2, four[..3])) }
```

```ents
func a(s: []u8, t: []u8) -> bool => s >= t
func b(s: []u8, t: []u16) -> bool => s == t
func c(s: []u8, p: *[4]u8) -> bool => s == p
func d(s: []u8, p: *[4]u8) -> bool => s != p[..]
func e(s: []u8, n: u32) -> bool => s == n
```

```errors
'>=' cannot be applied to []u8 and []u8: a slice compares with == and != only
'==' cannot be applied to []u8 and []u16
'==' cannot be applied to []u8 and *[4]u8: a pointer is no slice: compare p[..] == s
'==' cannot be applied to []u8 and u32
```

<!-- spec:end -->
