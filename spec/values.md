# Values in registers

Structs, tuples and fixed arrays held by value, with the errors they give. The page is one compile region: a module with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## A value is its registers

A struct, a tuple and a fixed array held by value are a wasm value for each number in them, in the order the type writes them: a parameter for each, a result for each, a local for each, named after the variable and the part (`p_x`, `a_0`). A field or a constant index is the local of that part, and no memory is used.

```ents
func third(c: bool) -> u32 {
  if c {
    let t: u32 = 1
    return t
  } else {
    let t: u32 = 2
    return t
  }
}
```

```ents
func third(c: bool) -> u64 {
  if c {
    let t: u32 = 1
    return t
  } else {
    let t: u64 = 2
    return t
  }
}
```

```ents
type Point = (x: i32, y: i32)
func mk(a: i32) -> Point => Point(a, a + 1)
func f() -> i32 => mk(1).y
func g() -> i32 => mk(1).x
func h() -> i32 => (mk(1), mk(2)).1.x
```

```ents
type Point = (x: i32, y: i32)
global calls: i32 = 0
func tick() -> i32 {
  calls += 1
  return calls
}
func a() -> i32 => (1, tick()).0
func b() -> i32 => (tick(), 2, tick()).1
func c() -> i64 => ((1, tick()), tick()).0.0
func d() -> i32 => Point(y: tick(), x: tick()).x
func e(n: i32) -> Point => Point(y: n + 1, x: n)
func e2(n: i32) -> Point => Point(y: n / 2, x: n)
func e3(n: i32) -> Point => Point(y: tick(), x: n)
func e4(n: i32) -> Point => (y: calls, x: tick())
```

```ents
type Point = (x: i32, y: i32)
func f(c: bool, p: Point, q: Point) -> i32 => (if c { p } else { q }).y
func g(c: bool, p: Point) -> Point => if c { p } else { (1, 2) }
func h(c: bool, p: Point) -> Point {
  let r = if c { p } elif p.x == 0 { Point(3, 4) } else { (1, 2) }
  return r
}
```

```ents
type Point = (x: i32, y: i32)
global origin: Point = Point(1, 2)
global pair = (1, 2.5)
export global size: (w: u8, h: u8) = (3, 4)
func f() -> i32 {
  origin.x = 5
  origin = Point(origin.y, origin.x)
  pair.0 += 1
  return origin.y + pair.0
}
```

```ents
func f(v: [3]u8) -> u8 {
  let w = [v[0], 2, 3]
  let z = [0:u16; 4]
  z[1] = w[2]
  w = [w[2], w[1], w[0]]
  return w[0] + z[3] as u8
}
func g() -> [2][2]u8 => [[1, 2], [3, 4]]
func h() -> u8 => g()[1][0]
```

```ents
type Point = (x: i32, y: i32)
func swap(p: Point) -> Point {
  p = Point(p.y, p.x)
  return p
}
func sw2(a: i32, b: i32) -> i32 {
  (a, b) = (b, a)
  return a - b
}
func three() -> (u32, u32, u32) => (1, 2, 3)
func pat() -> u32 {
  let (a, _, c) = three()
  let (_, b, _) = three()
  let x: u32 = 0
  (x, _, _) = three()
  return a + b + c + x
}
```

```ents
type Point = (x: i32, y: i32)
func divmod(a: u32, b: u32) -> (q: u32, r: u32) {
  q = a / b
  r = a % b
}
func named(a: u32) -> (p: Point, n: u32) {
  p = Point(1, 2)
  n = a
  p.x = 3
}
func early(a: u32) -> (q: u32, r: u32) {
  return (1, 2) when a == 0
  q = a
  r = a
}
```

```ents
type Point = (x: i32, y: i32)
func len(p: Point) -> i32 => p.x + p.y
func f(p: Point) -> i32 => p.len() + Point(1, 2).len() + (3, 4).len()
func nest() -> i32 {
  let p = Point(1, 2)
  func bump() { p.x += 1 }
  func read() -> i32 => p.y
  bump()
  return read() + p.x
}
inline func add(p: Point, q: Point) -> Point => Point(p.x + q.x, p.y + q.y)
func use(p: Point) -> i32 => add(p, Point(1, 2)).x
```

## Structs, results, arrays, globals and patterns

Each module is run: a constructor by position and by name, a literal that takes its type from the place it meets, a method call on a struct, assignment to a part, several results by position and by name, an array with constant indexes and `.len`, a global of several registers, an `if` that gives several, variables a nested function captures, patterns, widening part by part, sizes, and type aliases.

```ents
type Point = (x: i32, y: i32)
func add(a: Point, b: Point) -> Point => Point(a.x + b.x, a.y + b.y)
func scale(p: Point, k: i32) -> Point => (x: p.x * k, y: p.y * k)
test "points" {
  let p = add(Point(1, 2), Point(x: 10, y: 20))
  assert p.x == 11 && p.y == 22
  let q = p.scale(3)
  assert q.x == 33 && q.y == 66
  let r: Point = (y: 5, x: 4)
  assert r.x == 4 && r.y == 5
}
```

```ents
type Point = (x: i32, y: i32)
type Rect = (origin: Point, size: Point)
func area(r: Rect) -> i32 => r.size.x * r.size.y
func moved(r: Rect, dx: i32) -> Rect {
  let out = r
  out.origin.x += dx
  out.origin = Point(out.origin.x, out.origin.y + 1)
  return out
}
test "rects" {
  let r = Rect(Point(1, 2), Point(3, 4))
  assert area(r) == 12
  let m = moved(r, 10)
  assert m.origin.x == 11 && m.origin.y == 3 && m.size.x == 3
  let s = m
  s.size = (x: 7, y: 8)
  assert s.area() == 56
}
```

```ents
func divmod(a: u32, b: u32) -> (q: u32, r: u32) {
  q = a / b
  r = a % b
}
func swap(a: i32, b: i64) -> (i64, i32) => (b, a)
test "results" {
  let (q, r) = divmod(17, 5)
  assert q == 3 && r == 2
  let d = divmod(9, 4)
  assert d.q == 2 && d.r == 1
  let (x, y) = swap(1, 2)
  assert x == 2 && y == 1
  let t = swap(3, 4)
  assert t.0 == 4 && t.1 == 3
  let (q: quot, r: rem) = divmod(20, 6)
  assert quot == 3 && rem == 2
}
```

```ents
func sum(a: [4]u8) -> u32 => a[0] + a[1] + a[2] + a[3]
func make(k: u8) -> [4]u8 => [k, k + 1, k + 2, k + 3]
test "arrays" {
  let a: [4]u8 = [1, 2, 3, 4]
  assert sum(a) == 10
  let b = make(10)
  assert b[3] == 13 && b.len == 4
  b[1] = 100
  assert sum(b) == 10 + 100 + 12 + 13
  let z = [7:u8; 4]
  assert sum(z) == 28
  let m: [2][2]i32 = [[1, 2], [3, 4]]
  assert m[1][0] == 3 && m.len == 2 && m[0].len == 2
}
```

```ents
type Pair = (a: i32, b: i32)
global g: Pair = (a: 1, b: 2)
global h: [3]i64 = [10, 20, 30]
global k = (1.5, 2:u8)
func bump() {
  g.a += 1
  g = Pair(g.b, g.a)
  h[1] = h[0] + h[2]
}
test "globals" {
  bump()
  assert g.a == 2 && g.b == 2
  assert h[1] == 40
  assert k.0 == 1.5 && k.1 == 2
}
```

```ents
type V = (x: f32, y: f32)
func pick(c: bool, a: V, b: V) -> V => if c { a } else { b }
func choose(n: i32) -> (i32, i32) {
  let r = if n == 0 { (1, 2) } elif n == 1 { (3, 4) } else { (5, 6) }
  return r
}
test "ifs" {
  let v = pick(true, V(1.0, 2.0), V(3.0, 4.0))
  assert v.x == 1.0
  let w = pick(false, V(1.0, 2.0), V(3.0, 4.0))
  assert w.y == 4.0
  let (a, b) = choose(1)
  assert a == 3 && b == 4
  let (c, d) = choose(7)
  assert c == 5 && d == 6
}
```

```ents
type P = (x: i32, y: i32)
func f(n: i32) -> i32 {
  let p = P(n, n + 1)
  func step() {
    p.x += p.y
    p = P(p.x, p.y * 2)
  }
  func read() -> i32 => p.x + p.y
  step()
  step()
  return read()
}
inline func twice(p: P) -> P => P(p.x * 2, p.y * 2)
test "nested" {
  assert f(1) == 1 + 2 + 4 + 8
  let t = twice(P(3, 4))
  assert t.x == 6 && t.y == 8
}
```

```ents
func f() -> i32 {
  let a = 1
  let b = 2
  (a, b) = (b, a)
  let t = (a, b)
  t = (t.1, t.0)
  let (x, _) = t
  let ((p, q), r) = ((1, 2), 3)
  return a * 1000 + b * 100 + x * 10 + p + q + r
}
test "patterns" {
  assert f() == 2000 + 100 + 10 + 6
}
```

```ents
type P = (x: u8, y: i64)
func f(a: u8, b: i64) -> i64 {
  let p: P = (a + 200, b)
  let q = (p.x:u32, p.y)
  let w: (x: u32, y: i64) = (p.x, p.y)
  return (q.0 + w.x) to i64 + w.y + (sizeof(P) + sizeof([3]P) + sizeof((u8, u8))) to i64
}
test "widening and sizes" {
  assert f(100, 5) == 44 + 44 + 5 + 9 + 27 + 2
}
```

```ents
type Count = u32
type Grid = [2][3]u8
type Id = (u32)
func f(n: Count) -> Count => n + 1
func g(m: Grid) -> u32 => m[1][2] + m.len + m[0].len
test "aliases" {
  assert f(1) == 2
  let m: Grid = [[1, 2, 3], [4, 5, 6]]
  assert g(m) == 6 + 2 + 3
}
```

## Parts of values that are no variable

A part of a call's result or of a literal is taken where the value is computed, and the parts not taken are still computed for what they do. Fields are computed in the order they are written, whatever order the type has them in. Two variables of one name in two blocks are one local.

```ents
type P = (x: i32, y: i32)
func mk(n: i32) -> P => P(n, n * 2)
func f(n: i32) -> i32 {
  let a = mk(n).y
  let b = (n, n + 1).1
  let c = [n, n + 1, n + 2][2]
  let d = P(n, 9).x + (x: 1, y: n).y
  return a + b + c + d
}
test "parts of values" {
  assert f(1) == 2 + 2 + 3 + 1 + 1
}
```

```ents
type P = (x: i32, y: i32)
func f(n: i32) -> i32 {
  let p = P(n, n)
  do {
    let q = P(1, 2)
    p.x += q.y
  }
  do {
    let q = P(3, 4)
    p.y += q.x
  }
  for i in 3 {
    let q = (i as i32, 1)
    p.x += q.0
  }
  return p.x * 100 + p.y
}
test "blocks" {
  assert f(1) == (1 + 2 + 3) * 100 + 4
}
```

```ents
type P = (x: i32, y: i32)
func count(p: P) -> (n: i32, sum: i32) {
  n = 0
  sum = 0
  while n < p.x {
    sum += p.y
    n += 1
  }
}
func early(p: P) -> (a: i32, b: i32) {
  a = p.x
  b = p.y
  return when a > 0
  b = -1
}
func both(c: bool) -> (i32, f64) {
  return (1, 2.0) when c
  return (3, 4.0)
}
test "named results" {
  let r = count(P(3, 5))
  assert r.n == 3 && r.sum == 15
  assert early(P(1, 7)).b == 7
  assert early(P(0, 7)).b == -1
  assert both(true).1 == 2.0 && both(false).0 == 3
}
```

```ents
type C = (r: u8, g: u8, b: u8)
func mix(a: C, b: C) -> C => C((a.r + b.r) / 2, (a.g + b.g) / 2, (a.b + b.b) / 2)
func eq(a: C, b: C) -> bool => a.r == b.r && a.g == b.g && a.b == b.b
test "narrow fields" {
  let m = mix(C(255, 255, 255), C(255, 1, 3))
  assert m.r == 127 && m.g == 0 && m.b == 1
  let w = C(200, 100, 50)
  w.r += 100
  assert w.r == 44
  assert eq(w, C(44, 100, 50))
}
```

```ents
type T = (a: i64, b: f32, c: bool, d: u16)
global t: T = (a: -1, b: 1.5, c: true, d: 65535)
func get() -> T => t
func put(v: T) { t = v }
test "mixed registers" {
  let v = get()
  assert v.a == -1 && v.b == 1.5 && v.c && v.d == 65535
  put(T(2, 2.5, false, 7))
  assert t.a == 2 && t.b == 2.5 && !t.c && t.d == 7
  t.d += 65530
  assert t.d == 1
}
```

```ents
func f(c: bool, n: u8) -> i64 {
  let a: (i64, [2]u16) = (n, [n:u16, 300])
  let b: [2](i64, f64) = [(1, 2.0), (n, 0.5)]
  let k: (i64, i64) = if c { (1, n) } else { (n, 2) }
  return a.0 + a.1[1]:i64 + b[1].0 + k.0 * 1000
}
test "literals take their place" {
  assert f(true, 5) == 5 + 300 + 5 + 1000
  assert f(false, 5) == 5 + 300 + 5 + 5000
}
```

```ents
type P = (x: i32, y: i32)
func f(n: i32) -> i32 {
  let p = P(n, 1)
  func g(q: P) -> P {
    p.y += q.x
    return P(p.x, q.y)
  }
  func h() -> (i32, i32) => (p.x, p.y)
  let r = g(P(5, 6))
  let (a, b) = h()
  return r.x + r.y + a * 10 + b * 100
}
test "captures" {
  assert f(2) == 2 + 6 + 20 + 600
}
```

```ents
type P = (x: i32, y: i32)
inline func swap(p: P) -> P => P(p.y, p.x)
inline func sum(p: P) -> i32 {
  let t = p.x
  return t + p.y
}
func f(a: i32, b: i32) -> i32 {
  let s = swap(P(a, b))
  return sum(s) * 100 + s.x * 10 + swap(swap(s)).y
}
test "inline" {
  assert f(1, 2) == 300 + 20 + 1
}
```

```ents
func f(n: i32) -> i32 {
  let a = [n; 3]
  let b = [[n, 1]; 2]
  let c: [3]i64 = [n:i64; 3]
  let d = [(n, 2.0); 2]
  return a[2] + b[1][0] + b[0][1] + (c[2] to i32) + d[1].0 + (a.len + d.len) to i32
}
test "repeats" {
  assert f(4) == 4 + 4 + 1 + 4 + 4 + 3 + 2
}
```

```ents
type P = (x: i32, y: i32)
func side() -> i32 { return 3 }
func f() -> i32 {
  let (a, _) = (side(), side())
  let _ = P(side(), 1)
  let p = P(1, 2)
  defer g(p)
  let (x:, y:) = p
  let (x: m, y: _) = P(7, 8)
  return a + x + y + m
}
func g(p: P) {}
test "takers" {
  assert f() == 3 + 1 + 2 + 7
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let p: P = if c { return 1 } else { (2, 3) }
  let q = if c { P(1, 2) } else { return 5 }
  return p.x + q.y
}
test "a branch that leaves" {
  assert f(true) == 1
  assert f(false) == 5
}
```

```ents
type P = (x: i32, y: i32)
global count: i32 = 0
func next() -> i32 {
  count += 1
  return count
}
func f() -> i32 {
  let p = (y: next(), x: next())
  let q: P = (y: next(), x: next())
  let r = P(y: next(), x: next())
  return p.x * 100000 + p.y * 10000 + q.x * 1000 + q.y * 100 + r.x * 10 + r.y
}
test "fields are computed in the order written" {
  assert f() == 214365
}
```

```ents
func side(n: i32) -> i32 => n
func f() -> u32 {
  let a = [side(1), side(2)].len
  let b = (side(3), 4).1
  let c = [side(5); 3][2]
  return a + (b + c) to u32
}
test "what is not taken is still computed" {
  assert f() == 2 + 4 + 5
}
```

```ents
type P = (x: i32, y: i32)
func f(p: P) -> i32 {
  let (a, b) = p
  let s = a + b
  p.x = s
  (a, b) = (b, a)
  let (x: c, y: d) = p
  return a * 1000 + b * 100 + c * 10 + d
}
test "a parameter is a variable" {
  assert f(P(1, 2)) == 2000 + 100 + 30 + 2
}
```

```ents
type Inner = (a: u8, b: u16)
type Outer = (i: Inner, k: [2]Inner, f: f32)
global o: Outer = (i: (a: 1, b: 2), k: [(3, 4), (5, 6)], f: 1.5)
func get() -> Outer => o
func f() -> u32 {
  let v = get()
  let w = v.k
  let x = w[1]
  o.k[0].b = 700
  o.i = x
  return v.i.a + v.k[1].b + x.a + o.k[0].b + o.i.b + sizeof(Outer)
}
test "nested" {
  assert f() == 1 + 6 + 5 + 700 + 6 + 13
}
```

```ents
func f(n: i32) -> (i32, i32) {
  let t = (n, n + 1)
  for i in 3 {
    t = (t.1, t.0 + t.1)
  }
  while t.0 > 100 {
    t.0 -= 100
  }
  return t
}
test "a value that reads what it sets" {
  let (a, b) = f(1)
  assert a == 5 && b == 8
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, p: P) -> i32 {
  let n = (if c { p } else { P(7, 8) }).x
  let m = (if c { (1, 2) } else { (3, 4) }).1
  let k: P = if c { (1, 2) } elif p.x > 0 { (3, 4) } else { p }
  return n * 100 + m * 10 + k.y
}
test "an if of several registers" {
  assert f(true, P(5, 6)) == 500 + 20 + 2
  assert f(false, P(5, 6)) == 700 + 40 + 4
  assert f(false, P(0, 6)) == 700 + 40 + 6
}
```

```ents
type P = (x: i32, y: i32)
test "values in a test" {
  let p = P(1, 2)
  func add(q: P) -> P => P(p.x + q.x, p.y + q.y)
  func bump() { p.x += 10 }
  bump()
  let r = add(P(100, 200))
  assert r.x == 111 && r.y == 202
  let a = [r, p]
  assert a[1].x == 11 && a.len == 2
}
```

```ents
type P = (x: i32, y: i64)
func mk(n: i32) -> P => P(n, n to i64 * 2)
func use(p: P, q: P) -> i64 => p.y + q.x to i64
func f(c: bool, n: i32) -> i64 {
  let a = use(if c { mk(n) } else { P(1, 2) }, mk(n + 1))
  let b = mk(n).y + mk(n + 2).x to i64
  let (_, k) = mk(9)
  let (j, _) = mk(8)
  return a + b + k + j to i64
}
test "calls and ifs as arguments" {
  assert f(true, 3) == 6 + 4 + 6 + 5 + 18 + 8
  assert f(false, 3) == 2 + 4 + 6 + 5 + 18 + 8
}
```

```ents
type T = (a: u8, b: f64, c: i64)
func three() -> T => T(1, 2.5, 3)
func f(n: i32) -> f64 {
  let b = three().b
  let c = three().c
  let t = if n == 0 { three() } elif n == 1 { T(4, 5.5, 6) } elif n == 2 { (7, 8.5, 9) } else { three() }
  return b + c to f64 + t.b + t.a to f64
}
test "a chain of several registers" {
  assert f(0) == 2.5 + 3.0 + 2.5 + 1.0
  assert f(1) == 2.5 + 3.0 + 5.5 + 4.0
  assert f(2) == 2.5 + 3.0 + 8.5 + 7.0
}
```

```ents
type P = (x: i32, y: i32)
global g: P = (1, 2)
global h: [2]P = [(1, 2), (3, 4)]
func mk(n: i32) -> P => P(n, n + 1)
func f(n: i32) -> i32 {
  g = mk(n)
  h[1] = g
  h[0] = (h[1].y, h[1].x)
  g = (g.y, g.x)
  let t = g.x
  g.x = n
  n = t
  return g.x * 1000 + g.y * 100 + h[0].x * 10 + n
}
test "globals of several registers" {
  assert f(3) == 3000 + 300 + 40 + 4
}
```

```ents
type P = (x: i32, y: i32)
func f(n: i32) -> i32 {
  let p = P(0, 1)
  let i = 0
  loop {
    break when i == n
    p = P(p.y, p.x + p.y)
    i += 1
  }
  let q: (x: i64, y: i64) = (p.x, p.y)
  let (a, b): (i64, i64) = (p.x, p.y)
  let w: i64 = 0
  let v: i64 = 0
  (w, v) = (p.x, p.y)
  return p.x + (q.y + a + b + w + v) to i32
}
test "loops and widening patterns" {
  assert f(5) == 5 + 8 + 5 + 8 + 5 + 8
}
```

```ents
type P = (x: i32, y: i32)
func f(n: i32) -> i32 {
  let p = P(n, 1)
  let a = [n, n, n]
  func rot() -> P {
    a = [a[1], a[2], a[0] + 1]
    p = P(p.y, p.x)
    return p
  }
  func sum() -> i32 => a[0] + a[1] + a[2] + p.x
  let r = rot()
  let s = rot().x
  return sum() * 100 + r.x * 10 + s
}
test "captured values that are written" {
  assert f(2) == (2 + 3 + 3 + 2) * 100 + 10 + 2
}
```

```ents
type P = (x: i32, y: i32)
global log: i32 = 0
func note(p: P) { log = log * 10 + p.x + p.y }
func f(c: bool) -> i32 {
  let p = P(1, 2)
  defer note(p)
  defer note(P(3, 4))
  if c {
    p.x = 5
    return 1
  }
  p = P(0, 0)
  return 2
}
test "deferred calls with structs" {
  assert f(true) == 1 && log == 77
  log = 0
  assert f(false) == 2 && log == 70
}
```

```ents
func minmax(a: [4]i32) -> (lo: i32, hi: i32) {
  lo = a[0]
  hi = a[0]
  if a[1] < lo { lo = a[1] }
  if a[1] > hi { hi = a[1] }
  if a[2] < lo { lo = a[2] }
  if a[2] > hi { hi = a[2] }
  if a[3] < lo { lo = a[3] }
  if a[3] > hi { hi = a[3] }
}
func span(a: [4]i32) -> i32 {
  let (lo:, hi:) = minmax(a)
  return hi - lo
}
inline func rev(a: [4]i32) -> [4]i32 => [a[3], a[2], a[1], a[0]]
test "arrays as values" {
  assert span([3, 9, 1, 4]) == 8
  let r = rev([1, 2, 3, 4])
  assert r[0] == 4 && r[3] == 1
  assert minmax(rev(r)).lo == 1
  assert rev(rev(r))[1] == 3
}
```

```ents
type P = (x: u8, y: i8)
func f(a: u8, b: i8) -> i32 {
  let p = P(a + 250, b - 100)
  let q = (p.x + 10, p.y - 100)
  let r: (u32, i32) = (p.x, p.y)
  let m = if a > 0 { P(p.x * 2, p.y) } else { p }
  return q.0 to i32 + q.1 to i32 + r.0 to i32 + r.1 + m.x to i32
}
test "narrow parts are the numbers they are" {
  assert f(10, -100) == 14 + -44 + 4 + 56 + 8
}
```

## Results and literals

A function's results are filled by position by a value that names none, and by name by a literal that names them. A literal takes the type of the place it meets, part by part; given a type, it is a value of that type.

```ents
func pair(n: u32) -> (u32, u32) => (n, n + 1)
func a(n: u32) -> (lo: u32, hi: u32) { return pair(n) }
export "a" func a2(n: u32) -> u32 { let p = a(n) return p.lo + p.hi }
```

```ents
func b(n: u16) -> (lo: u64, hi: f64) { return (n, n to f64) }
func c(n: u16) -> (lo: u64, hi: f64) => (n, n to f64)
export "a" func a2(n: u16) -> u64 { let p = b(n) let q = c(n) return p.lo + q.lo }
```

```ents
func pair(n: u32) -> (u32, u32) => (n, n + 1)
func e(n: u32) -> (lo: u32, hi: u32) => pair(n)
func f(n: u32) -> (hi: u32, lo: u32) => e(n)
func g(n: u32, c: bool) -> (lo: u32, hi: u32) => if c { pair(n) } else { (0, 0) }
export "a" func a2(n: u32) -> u32 { let p = f(n) let q = g(n, n > 3) return p.lo + q.lo }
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

```ents
type Pt = (x: i32, y: i32)

export "a" func a(n: i64) -> i64 {
  let wide = [(x: 1:u8, y: 2), (x: 300:u16, y: 4)]
  let mixed = [(1, n), (2, 3)]
  let turned = [(y: 1, x: 2), Pt(3, 4)]
  let typed: [2]Pt = [(y: 1, x: 2), (x: 3, y: 4)]
  return mixed[1].1 + wide[1].x + turned[1].x + typed[1].x
}
```

```ents
type Box = (size: u32, n: u32)
func size(b: Box) -> u32 => 99

func f(b: Box) -> u32 => b.size()
func g(b: Box) -> u32 => b.n()
```

```errors
cannot call non-function type: u32 ('size' is a field here, and a field wins over the function 'size': write size(...))
cannot call non-function type: u32
```

```ents
func pick(a: u32, a: u32) -> (r: u32, r: u32) => (a, a)
func half() -> (a: u32, u32) => (1, 2)
```

```errors
parameter 'a' is declared twice
result 'r' is declared twice
name every result or none: this result has no name, and another has one
```

```ents
type Step = (dx: i32, dy: i32)
export "f" func f() -> i32 {
  let s = (dx: 1, dy: 2) as Step
  return s.dx
}
```

```ents
export "f" func f(c: bool) -> u32 {
  if c { let t: u32 = 1 return t } else { let t: u32 = 2 return t }
}
```

```ents
func pair(n: u32) -> (u32, u32) => (n, n + 1)
export "g" func g(n: u32, c: bool) -> u32 { let v: (lo: u32, hi: u32) = if c { pair(n) } else { (0, 0) } return v.lo }
```

```errors
cannot assign (u32, u32) to (lo: u32, hi: u32)
```

```ents
type Pt = (x: i32, y: i32)
export "a" func a() -> i32 {
  let typed: [2]Pt = [(y: 1, x: 2), (x: 3, y: 4)]
  return typed[1].x
}
```

```ents
type Pt = (x: i32, y: i32)
export "a" func a() -> i32 {
  let turned = [(y: 1, x: 2), Pt(3, 4)]
  return turned[1].x + turned[0].x
}
```

```ents
export "a" func a(n: i64) -> i64 {
  let wide = [(x: 1:u8, y: 2), (x: 300:u16, y: 4)]
  let mixed = [(1, n), (2, 3)]
  return mixed[1].1 + wide[1].x
}
```

```ents
export "f" func f(a: [3]u8) -> u32 => a.len()
```

```errors
cannot call non-function type: u32
```

```ents
func len(a: [3]u8) -> u32 => 7
export "f" func f(a: [3]u8) -> u32 => a.len()
```

```errors
cannot call non-function type: u32 ('len' is a field here, and a field wins over the function 'len': write len(...))
```

```ents
type P = (x: i32, y: i32)
export "f" func f(c: bool) -> i32 {
  let p: P = (y: 1, x: 2)
  let q: (i32, i32) = p
  let r: P = if c { (y: 1, x: 2) } else { (3, 4) }
  return p.x + q.0 + r.y
}
```

## What a struct, a tuple and an array are refused for

A value of several registers is assigned whole where its parts agree with the destination's and its names are the destination's, or the destination has none. A constructor takes a value for each field, by position or by name.

```ents
type Point = (x: i32, y: i32)
func f(p: Point, a: u8) -> u8 {
  let c: u8 = (1, 2)
  let d: u8 = (1, a)
  let e: u8 = p
  let g: u8 = [1, 2, 300]
  let h: u8 = (x: 1, y: 2.5)
  let i: u8 = [a; 3]
  let j: u8 = (p, 1)
  return 0
}
```

```errors
cannot assign (int(1), int(2)) to u8
cannot assign (int(1), u8) to u8
cannot assign Point to u8
cannot assign [3]int(1|2|300) to u8
cannot assign (x: int(1), y: float(2.5)) to u8
cannot assign [3]u8 to u8
cannot assign (Point, int(1)) to u8
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point, a: i32, c: bool) -> i64 {
  let u: (i64, i64) = (a, 2)
  let v: (i64, i64) = if c { (a, 2) } else { (3, a) }
  let w: (i64, i64) = p
  let x: (i64, i64) = (a, a)
  let y: (i32, i32) = p
  let z: Point = y
  let q: (x: i64, y: i64) = p
  return u.0
}
```

```errors
cannot assign Point to (i64, i64)
cannot assign (i32, i32) to Point
cannot convert Point to (x: i64, y: i64) implicitly: convert its fields
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point, a: i32, c: bool) -> i32 {
  let t = (1, 2)
  let u: (u8, u8) = t
  let v: (u8, u8) = (1, 300)
  let w: Point = (1, 2, 3)
  let x: Point = (y: 1, x: 2.5)
  let y: Point = 5
  let z: (a: i32, b: i32) = p
  return 0
}
```

```errors
cannot assign (i32, i32) to (u8, u8)
cannot assign int(300) to u8
cannot assign (int(1), int(2), int(3)) to Point
cannot assign float(2.5) to i32
cannot assign int(5) to Point
cannot assign Point to (a: i32, b: i32)
```

```ents
func f(a: u8) -> u8 {
  let x: u8 = (1, 2).0
  let y: u8 = (1, a).1
  let z: u8 = (300, a).0
  let w: u8 = [1, 2, 3][1]
  let v = (1, 2.5)
  let u: u8 = v
  let t = [1, 2, 300]
  let s: u8 = t
  return (1, 2).0 + x
}
```

```errors
cannot assign int(300) to u8
cannot assign (i32, f64) to u8
cannot assign [3]i32 to u8
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point) -> i32 {
  let a = p.z
  let b = p.2
  let c = p.0
  let d = (1, 2).5
  let e = p.x.y
  let g = 5.x
  let t = (1, 2)
  let h = t.x
  return 0
}
```

```errors
no field 'z' on type Point
invalid tuple index
invalid tuple index
no field 'y' on type i32
no field 'x' on type int(5)
no field 'x' on type (i32, i32)
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point) -> i32 {
  let q = p
  q.z = 1
  q.x = 2.5
  p.x = 1
  q.2 = 3
  q = (1, 2)
  q = (1, 2, 3)
  q.x += 1
  q.x.y = 2
  return 0
}
```

```errors
no field 'z' on type Point
cannot assign float(2.5) to i32
invalid tuple index
cannot assign (int(1), int(2), int(3)) to Point
no field 'y' on type i32
```

```ents
type P = (x: i32, y: i32)
type P = (a: i32)
type Q = R
type Node = (v: i32, next: Node)
type A = [4]u8
type B = [2]A
func f(a: A, b: B) -> u32 {
  let i = 2
  let x = a[4]
  let y = a[i]
  let z = a[i + 1]
  let w = b[1][5]
  let v = a.ptr
  let n = a.len + b.len + b[0].len
  let u = a[-1]
  let k: u32 = 1
  let t = a[k]
  return n
}
```

```errors
'P' is already declared (first declared at 1:6)
unknown type 'R' — did you mean 'P'?
type 'Node' contains itself: a type can only refer to itself through a pointer or a slice
index 4 out of bounds for [4]u8
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
index 5 out of bounds for [4]u8
cannot take .ptr of A: a fixed array held by value has no address
index -1 out of bounds for [4]u8
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
```

```ents
type Meters = u32
type Feet = u32
func f(a: Meters, b: u32, c: u64, d: Feet) -> bool {
  let x: bool = a + b
  let y: bool = b + a
  let z: bool = a + c
  let w: bool = a + d
  let v: bool = d + a
  let u: bool = a * 2 + b
  let t: bool = -a
  let s: bool = a as u32
  let r: bool = if b > 0 { a } else { b }
  let q: bool = if b > 0 { b } else { a }
  let p: bool = min(a, b)
  return a == b
}
```

```errors
cannot assign Meters to bool
cannot assign u32 to bool
cannot assign u64 to bool
cannot assign Meters to bool
cannot assign Feet to bool
cannot assign Meters to bool
cannot assign Meters to bool
cannot assign u32 to bool
cannot assign Meters to bool
cannot assign u32 to bool
cannot assign Meters to bool
```

```ents
type Big = [70000]u8
type Big2 = [300][300]u8
type Ok = [65536]u8
func f(a: [1001]i32) -> i32 => 0
func g() -> [1001]i32 => [0; 1001]
func h(c: bool) -> i32 {
  let x = if c { [0; 1001] } else { [1; 1001] }
  return x[0]
}
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
an if that gives [1001]i32 gives 1001 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
type Size = (w: i32, h: i32)
export "size" global size: Size = (640, 480)
global origin = (1, 2.5)
global arr: [2]u8 = [1, 2]
global (a, b) = (1, 2)
global bad: Size = (1, 2, 3)
func f() -> i32 {
  size.w = 5
  size = (1, 2)
  origin.0 += 1
  return size.w + size.h + arr[1] as i32
}
```

```errors
global destructuring is not supported yet
cannot assign (int(1), int(2), int(3)) to Size
```

```ents
type Point = (x: i32, y: i32)
func f(p: Point, q: Point) -> bool {
  let a = p == q
  let b = p + q
  let c = -p
  let d = p < q
  let e = !p
  let g = p as i32
  let h = 5 as Point
  let i = p as (i64, i64)
  let j = p to Point
  return a
}
```

```errors
'==' cannot be applied to Point and Point
'+' cannot be applied to Point and Point
'-' needs a number, not Point
'<' cannot be applied to Point and Point
operand of '!' must be bool, not Point
cannot cast Point to i32
cannot cast i32 to Point
cannot cast Point to (i64, i64)
the target of 'to' must be a number or pointer type, got Point
```

```ents
func f(c: bool, a: i8, b: u8) -> i32 {
  let x: i32 = if c { a } else { b }
  return x
}
```

```errors
branches have different types: i8 and u8 (write a cast, as in x as T)
```

```ents
type Point = (x: i32, y: i32)
type Other = (a: i32, b: i32)
func f(c: bool, p: Point, q: Other) -> i32 {
  let v: (i32, i32) = if c { p } else { q }
  return v.0
}
```

```errors
branches have different types: Other and Point: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type Point = (x: i32, y: i32)
func f(c: bool, p: Point, a: i8, b: u8) -> i32 {
  let v: (i32, i32) = if c { (a, 1) } else { (b, 2) }
  let w = if c { (a, 1) } else { (b, 2) }
  return v.0
}
```

```errors
branches have different types: (i8, int(1)) and (u8, int(2)): give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: (i8, int(1)) and (u8, int(2)): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type Point = (x: i32, y: i32)
func f(c: bool, p: Point, a: i8, b: u8) -> i32 {
  let w: Point = if c { p } else { (y: 1, x: 2) }
  let u = if c { p } else { (y: 1, x: 2) }
  let t = if c { (y: 1, x: 2) } else { p }
  let s = if c { (y: 1, x: 2) } else { (x: 3, y: 4) }
  let r: bool = u
  let q: bool = t
  return w.x
}
```

```errors
branches have different types: (x: int(3), y: int(4)) and (y: int(1), x: int(2)): give the value its type, as in let v: T = ..., and each branch is checked against T
cannot assign (x: i32, y: i32) to bool
cannot assign (x: i32, y: i32) to bool
```

```ents
type Point = (x: i32, y: i32)
func g() -> Point => (1, 2)
func f(c: bool, p: Point, a: i64) -> i64 {
  let w: (x: i64, y: i64) = Point(1, 2)
  let v: (x: i64, y: i64) = (1, 2):(i32, i32)
  let u: (x: i64, y: i64) = g()
  let t: (i64, i64) = ((1, 2))
  let s: (i64, (i64, i64)) = (1, (2, 3))
  let r: [2]i64 = [1, 2]
  let q: [2]i64 = [p.x, 2]
  let o: [2][2]i64 = [[1, 2], [p.x, p.y]]
  let n: [3]i64 = [p.x; 3]
  let m: [2]i64 = if c { [p.x, 1] } else { [2, p.y] }
  let k = [p.x, a]
  let j: bool = k
  return w.x
}
```

```errors
cannot convert Point to (x: i64, y: i64) implicitly: convert its fields
cannot assign (i32, i32) to (x: i64, y: i64)
cannot convert Point to (x: i64, y: i64) implicitly: convert its fields
cannot assign [2]i64 to bool
```

## A literal met by a type

Each part of a literal is checked against the part of the type it is for, and the error is at the part.

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: P = (a, b)
  return p.x
}
```

```errors
cannot assign f64 to i32
cannot assign f64 to i32
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: P = (x: a, y: b)
  return p.x
}
```

```errors
cannot assign f64 to i32
cannot assign f64 to i32
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: P = (y: a, x: b)
  return p.x
}
```

```errors
cannot assign f64 to i32
cannot assign f64 to i32
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: [2]P = [(a, b), (b, a)]
  return p[0].x
}
```

```errors
cannot assign f64 to i32
cannot assign f64 to i32
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: (P, P) = ((a, 1), (b, 2))
  return p.0.x
}
```

```errors
cannot assign f64 to i32
cannot assign f64 to i32
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: P = (1.5, 2.5)
  let q: P = (x: 1.5, y: 2.5)
  return p.x
}
```

```errors
cannot assign float(1.5) to i32
cannot assign float(2.5) to i32
cannot assign float(1.5) to i32
cannot assign float(2.5) to i32
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64, c: bool) -> i32 {
  let p: P = if c { (a, b) } else { (b, a) }
  return p.x
}
```

```errors
cannot assign f64 to i32
cannot assign f64 to i32
cannot assign f64 to i32
cannot assign f64 to i32
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: P = P(a, b)
  let q = P(x: a, y: b)
  return p.x
}
```

```errors
field x: cannot assign f64 to i32
field y: cannot assign f64 to i32
field x: cannot assign f64 to i32
field y: cannot assign f64 to i32
```

## Patterns, type declarations, parts and operators

A pattern has a part for each field, by position or by name. A type holds itself only through a pointer. A field is one the type has, an index is a constant inside the array, and a struct, a tuple and an array have no operators.

```ents
type P = (x: i32, y: i32)
func f(p: P, n: i32) {
  let (a, b) = n
  let (c, d, e) = p
  let (g) = p
  let (z:) = p
  let (x:, x: q) = p
  let (h, i) = (1, 2, 3)
  let (j, (k, l)) = (1, 2)
}
```

```errors
cannot destructure non-tuple type: i32
tuple has 2 fields, but pattern has 3
tuple has 2 fields, but pattern has 1: a pattern by position has a part for each field, _ for one it skips
field 'z' not found in P
field 'x' of P is taken by two parts of the pattern
tuple has 3 fields, but pattern has 2: a pattern by position has a part for each field, _ for one it skips
cannot destructure non-tuple type: i32
```

```ents
type P = (x: i32, y: i32)
func f(p: P, n: i32) {
  let a = 1
  let b = 2.5
  (a, b) = p
  (a, a) = (1, 2)
  (a, zz) = (1, 2)
  (x: a, y: b) = p
  (x: a, w: a) = p
  (a, b) = n
  (a, b) = (1, 2, 3)
}
```

```errors
cannot assign to 'b' (f64) from a field of type i32
'a' is assigned by two parts of the pattern
cannot assign to 'zz': not defined (use 'let' to create a new binding)
cannot assign to 'b' (f64) from a field of type i32
'a' is assigned by two parts of the pattern
field 'w' not found in P
cannot take apart a value of a type that is no tuple or struct: i32
integer literal at f64: write 2.0
```

```ents
type P = (x: i32, y: i32)
type Q = (x: i32, y: Q)
type A = [2]A
type B = (C, i32)
type C = (B, i32)
type P = (z: i32)
type D = [0]i32
type E = [-1]i32
type F = [2.5]i32
type G = Nope
func f() {}
```

```errors
'P' is already declared (first declared at 1:6)
type 'Q' contains itself: a type can only refer to itself through a pointer or a slice
type 'A' contains itself: a type can only refer to itself through a pointer or a slice
type 'C' contains itself: a type can only refer to itself through a pointer or a slice
array length cannot be negative: it is -1
array length must be an integer: it is float(2.5)
unknown type 'Nope'
```

```ents
type P = (x: i32, y: i32)
type Count = u32
func f(p: P, n: i32, a: [3]u8) {
  let b = Foo(1)
  let d = p.z
  let e = p.0
  let g = (1, 2).5
  let h = a[5]
  let i = a[n]
  let j = n.x
  let k = p[0]
  let l = n[0]
  let m = a.ptr
  let o = a.x
  let q = a[1.5]
  let r = a[-1]
}
```

```errors
unknown identifier 'Foo'
no field 'z' on type P
invalid tuple index
index 5 out of bounds for [3]u8
dynamic index on value type [3]u8 — use a pointer or slice for dynamic access
no field 'x' on type i32
cannot index type P — indexing requires an array, slice, or pointer type
cannot index type i32 — indexing requires an array, slice, or pointer type
cannot take .ptr of [3]u8: a fixed array held by value has no address
no field 'x' on type [3]u8
an index must be an integer of at most 32 bits, not float(1.5)
index -1 out of bounds for [3]u8
```

```ents
type P = (x: i32, y: i32)
func f(p: P, q: P, n: i32, a: [3]u8) {
  let b = p + q
  let c = p == q
  let d = !p
  let e = -p
  let g = p < q
  let h = a + a
  let i = a == a
  if p { }
  while a { }
  let j = p && q
  let k = p + 1
  let l = n + p
}
```

```errors
'+' cannot be applied to P and P
'==' cannot be applied to P and P
operand of '!' must be bool, not P
'-' needs a number, not P
'<' cannot be applied to P and P
'+' cannot be applied to [3]u8 and [3]u8
'==' cannot be applied to [3]u8 and [3]u8
condition must be bool, not P
condition must be bool, not [3]u8
operand of '&&' must be bool, not P
operand of '&&' must be bool, not P
'+' cannot be applied to P and int(1)
'+' cannot be applied to i32 and P
```

```ents
type P = (x: i32, y: i32)
func f(p: P, n: i32, a: [3]u8) {
  p.x = 1.5
  p.z = 1
  a[5] = 1
  a[n] = 1
  p.x.y = 1
  n.x = 1
  p = 1
  p = (1, 2, 3)
  a = [1, 2]
  a[0] = 300
  p.x += 1.5
  p += p
}
```

```errors
cannot assign float(1.5) to i32
no field 'z' on type P
index 5 out of bounds for [3]u8
dynamic index on value type [3]u8 — use a pointer or slice for dynamic access
no field 'y' on type i32
no field 'x' on type i32
cannot assign int(1) to P
cannot assign (int(1), int(2), int(3)) to P
cannot assign [2]int(1|2) to [3]u8
cannot assign int(300) to u8
cannot assign float(1.5) to i32
'+=' cannot be applied to P and P
```

```ents
type P = (x: i32, y: i32)
func g(p: P) -> P => p
func f(n: i32, a: [3]u8) -> P {
  let b: [3]u8 = [1, 2]
  let c: [2]u8 = [1, 2, 3]
  let d = [1; -1]
  let e = [1; 2.5]
  let h = [1; n]
  let i = []
  let k: P = (1, 2, 3)
  let l = g(n)
  let m = g((1, 2, 3))
  let o = g(a)
  return a
}
```

```errors
cannot assign [2]int(1|2) to [3]u8
cannot assign [3]int(1|2|3) to [2]u8
repeat count cannot be negative
repeat count must be a compile-time integer
repeat count must be a compile-time integer
cannot infer element type of empty array literal
cannot assign (int(1), int(2), int(3)) to P
argument 1: cannot assign i32 to P
argument 1: cannot assign (int(1), int(2), int(3)) to P
argument 1: cannot assign [3]u8 to P
cannot assign [3]u8 to P
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, p: P, a: [3]u8) -> i32 {
  let b = if c { p } else { a }
  let d = if c { p } else { 1 }
  let e = if c { (1, 2) } else { (1.5, 2) }
  let g = if c { [1, 2] } else { [1, 2, 3] }
  let h = (y: 1, 2)
  let i = (x: 1, x: 2)
  let j = [1, 2.5]
  let k = [p, a]
  let l = [1, true]
  return 0
}
```

```errors
branches have different types: P and [3]u8: give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: P and int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
integer and float literals do not mix: write 1.0
branches have different types: [2]int(1|2) and [3]int(1|2|3): give the value its type, as in let v: T = ..., and each branch is checked against T
(x: i32, x: i32): field 'x' is given twice
integer and float literals do not mix: write 1.0
elements have different types: P and [3]u8 (cast one explicitly)
elements have different types: bool and int(1) (cast one explicitly)
```

```ents
type P = (x: i32, y: i32)
func two() -> (i32, i32) => (1, 2)
func named() -> (a: i32, b: i32) {
  a = 1
}
func h() -> (a: i32, b: i32) {
  return (1, 2, 3)
}
func i() -> (a: i32, b: i32) {
  return (b: 1, c: 2)
}
func j() -> (i32, i32) {
  return 1
}
func k() -> P {
  return (1.5, 2)
}
func l() -> (i32, i32) {
  let x: i32 = two()
  return two().2
}
```

```errors
'b' may be unassigned here: assign it on every path before returning
cannot assign (int(1), int(2), int(3)) to (a: i32, b: i32)
field 'c' not found in (a: i32, b: i32), whose fields are a and b
cannot assign int(1) to (i32, i32)
cannot assign float(1.5) to i32
cannot assign (i32, i32) to i32
invalid tuple index
```

```ents
type P = (x: i32, y: i32)
global g: P = (1, 2, 3)
global h: P = (x: 1)
global i: [2]u8 = [1, 300]
global k: P
func f() -> i32 => 1
def d = (1, 2)
def e = P(1, 2)
```

```errors
cannot assign (int(1), int(2), int(3)) to P
P expects 2 fields, got 1: no value for y
cannot assign int(300) to u8
a global takes a value: global k: P = (0, 0) (it may leave it out only if no value of its type can be written without an address)
def cannot hold a tuple: a def is one number or bool — write a def for each part
def value must be a compile-time constant
```

## Names, exports and what a module holds

A function's name starts with a lower-case letter. The parts of an exported global are exported by the names of its registers, which are no other export's. A function takes and gives back at most 1000 registers, with what a nested function captures and writes, and a program's globals and exports are bounded too.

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
'i64' is a type; a type can only be passed for a comptime parameter
'u8' is a type; a type can only be passed for a comptime parameter
```

```ents
func pass(x: [1000]u8, n: u32) -> u8 => x[0]
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
```

```ents
func f(n: u32) -> u32 {
  let big: [1000]u32 = [0; 1000]
  func g() -> u32 => big[0] + n                  // 1001 parameters
  func h() {                                     // 1001 parameters, 1001 results
    big[1] = n
    n = 1
  }
  h()
  return g()
}
```

```errors
the parameters are 1001 registers with the variables 'g' captures, more than the 1000 a wasm function takes — pass a large value by pointer
the parameters are 1001 registers with the variables 'h' captures, more than the 1000 a wasm function takes — pass a large value by pointer
the results are 1001 registers with the variables 'h' writes, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

```ents
func mixed(p: bool) {
  let d = [1, 2.0]
}
```

```errors
integer and float literals do not mix: write 1.0
```

```ents
func divide(p: bool) -> f64 => (if p { 7 } else { 9 }) / 2
```

```errors
integer literal at f64: write the literals it is made of as floats, whose '/' keeps the fraction
```

```ents
func Area(w: u32) -> u32 => w * w
```

```errors
a function's name starts with a lower-case letter: 'Area' is a type's name (a generic type is declared as func Area(comptime T: type) -> type => ...)
```

```ents
func flush() { }

type Pt = (x: i32, y: i32)

func f(n: u32, dirty: bool) {
  defer if dirty { flush() }
  defer n + 1
  defer Pt(1, 2)
}
```

```errors
defer takes a call: defer f(x)
defer takes a call: defer f(x)
defer takes a call of a function: Pt(...) makes a value, which nothing would take
```

```ents
export global size: (w: i32, h: i32) = (1, 2)
export func size_w() -> i32 => 1
```

```errors
export name 'size_w' is used twice: give one an explicit name, as in export "size_w_2" func size_w(...)
```

```ents
export global g: (a_b: u32, a: (b: u32, c: u32)) = (1, (2, 3))
```

```errors
export name 'g_a_b' is given to two parts of global 'g': rename one of the fields whose names make it
```

```ents
type Step = (dx: i32, dy: i32)
func step(k: u32) -> Step => if k == 0 { Step(1, 0) } else { Step(0, 1) }
export "f" func f() -> i32 => (step(0) as (i32, i32)).0
```

```ents
func h(p: (x: i8, y: i8)) -> (i32, i32) => p as (i32, i32)
```

```errors
cannot cast (x: i8, y: i8) to (i32, i32)
```

```ents
type Step = (dx: i32, dy: i32)
type Edge = (a: i32, b: i32)

func f(t: (i32, i32)) -> Step => t
func g(e: Edge) -> Step => e
```

```errors
cannot assign (i32, i32) to Step
cannot assign Edge to Step
```

```ents
global big: [70000]u8 = [0; 70000]
func fill(c: bool) -> u8 { let v = big return v[0] }
```

```errors
type '[70000]u8' is too large: written out in full it has more than 65536 parts
```

```ents
func a(x: [600]u8) -> u8 => x[0]
func fill(x: [600]u8) -> u8 { return a(x) + a(x) + a(x) }
```

```ents
func f(x: u32) -> u32 => x / 2
export "g" func g(a: u32) -> u32 {
  let _ = f(a)
  let _ = a + 1
  let _: u64 = a / a
  let _ = (f(a), a, a / a)
  return a
}
```

```ents
export global a: [65535]u8 = [0; 65535]
export global b: [65535]u8 = [0; 65535]
```

```errors
the program exports more than 100000 wasm functions, globals and memories, the most a wasm module has (here b: [65535]u8 is 65535) — share a large value through memory, behind a pointer
```

```ents
export "f" func f(c: bool) -> u32 {
  if c { let t: u32 = 1 return t } else { let t: u32 = 2 return t }
}
```

```ents
export "f" func f(c: bool) -> u32 {
  if c { let t: u32 = 1 return t } else { let t: u64 = 2 return t to u32 }
}
```

```ents
type P = (x: u32, y: u32)
export "f" func f(c: bool) -> u32 {
  let p = P(1, 2)
  if c { let p_x: u32 = 1 return p_x } else { let q: P = (y: p.x, x: p.y) return q.x }
}
```

```ents
type P = (x: u32, y: u32)
global g: P = (1, 2)
global h = [1, 2, 3]
export global size: (w: i32, h: i32) = (640, 480)
export "f" func f(c: bool) -> u32 {
  g.x = 5
  g = (y: g.x, x: g.y)
  h[1] = 7
  size.w += 1
  return g.x + g.y
}
```

## Arms, loops and globals that keep their registers

An `elif` chain that assigns a struct keeps each of its arms. Two loops with `_` for their variable, one in the other, each count by themselves. `min` and `max` read a global before a call that sets it. An exported global of one register that is a struct or an array is exported by its own name.

```ents
func f(c: bool, d: bool) -> i32 {
  let p: (i32, i32, i32) = (1, 2, 3)
  p = if c { (7, 8, 9) } elif d { (p.1 + 10, p.0 + 10, 5) } else { (3, 4, 5) }
  return p.0 * 100 + p.1
}
test "t" { assert f(false, true) == 1211 }
```

```ents
func f(c: bool, d: bool) -> i64 {
  let p: (i64, f32) = (1, 2.0)
  p = if c { (7, 8.0) } elif d { (p.0 + 10, p.1 + 10.0) } else { (3, 4.0) }
  return p.0
}
test "t" { assert f(false, true) == 11 }
```

```ents
global seen: i32 = 0
func tick(c: bool) -> bool { seen += 1  return c }
func f(c: bool, d: bool) -> i32 {
  let p: (i32, i32) = if tick(c) { (7, 8) } elif tick(d) { (seen, 10) } else { (3, 4) }
  return p.0 * 100 + p.1
}
test "t" { assert f(false, true) == 210 && seen == 2 }
```

```ents
func g(c: bool, d: bool) -> (i32, i32) => if c { (7, 8) } elif d { (9 + (c as i32), 10) } else { (3, 4) }
func f(c: bool, d: bool) -> i32 {
  let p = g(c, d)
  return p.0 * 100 + p.1
}
test "t" { assert f(false, true) == 910 }
```

```ents
func f(c: bool, d: bool) -> i32 {
  let a = 0
  let b = 0
  (a, b) = if c { (7, 8) } elif d { (9 + (c as i32), 10) } else { (3, 4) }
  let (x, y) = if c { (7, 8) } elif d { (9 + (c as i32), 10) } else { (3, 4) }
  return a * 100 + b + x * 1000000 + y * 10000
}
test "t" { assert f(false, true) == 9100910 }
```

```ents
type P = (x: i32, y: i32)
global g: P = (0, 0)
func f(c: bool, d: bool) -> i32 {
  let q: (a: P, b: i32) = ((0, 0), 0)
  q.a = if c { (7, 8) } elif d { (9 + (c as i32), 10) } else { (3, 4) }
  g = if c { (7, 8) } elif d { (q.a.x + 1, 10) } else { (3, 4) }
  return q.a.x * 100 + q.a.y + g.x * 1000000 + g.y * 10000
}
test "t" { assert f(false, true) == 10100910 }
```

```ents
func f(c: bool, d: bool, e: bool) -> i32 {
  let p: (i32, i32) = (1, 2)
  p = if c { (7, 8) } elif d { (p.1 + 1, 10) } elif e { (5, 6) } else { (3, 4) }
  return p.0 * 100 + p.1
}
test "t" { assert f(false, true, false) == 310 && f(false, false, true) == 506 && f(false, false, false) == 304 }
```

```ents
export global g: (x: i32) = (x: 5)
export func g_x() -> i32 => g.x
```

```ents
export global h: [1]u8 = [7]
export global h_0: u8 = 1
export func f() -> u8 => h[0] + h_0
```

```ents
export "pos" global p: (a: (b: f32)) = (a: (b: 1.5))
export func pos_a_b() -> f32 => p.a.b
```

```ents
export global g: (x: i32) = (x: 5)
export global h: [1]u8 = [7]
export global i: (a: (b: f32)) = (a: (b: 1.5))
export func f() -> i32 { g.x += 1  return g.x }
```

```ents
func f() -> i32 {
  let r = 0
  for _ in 3 { for _ in 2 { r += 1 } }
  return r
}
test "t" { assert f() == 6 }
```

```ents
func f() -> i32 {
  let r = 0
  for _ in 3 {
    let _ = (r, 2)
    let (_, b) = (r, 2)
    for _ in 2 { r += b }
  }
  return r
}
test "t" { assert f() == 12 }
```

```ents
func f() -> i32 {
  let r = 0
  for _ in 3 { for _ in 1 { r += 1 } }
  return r
}
test "t" { assert f() == 3 }
```

```ents
global seen: i32 = 0
func tick(v: i32) -> i32 { seen += v  return v }
func f(n: i32) -> i32 {
  let t = 0
  for _ in 2 {
    let _ = [tick(1), tick(2)]
    for _ in 2 { t += n }
  }
  return t
}
test "t" { assert f(5) == 20 && seen == 6 }
```

```ents
type P = (x: i32, y: i32)
global gp: P = (3, 0)
func f(c: bool) -> i32 => max(gp.x, if c { gp = (gp.y, gp.x)  1 } else { 2 })
test "max" {
  assert f(true) == 3
}
```

```ents
global a: i32 = 3
global b: i32 = 0
func f(c: bool) -> i32 => max(a, if c { (a, b) = (b, a)  1 } else { 2 })
test "max" {
  assert f(true) == 3
}
```

```ents
func f(c: bool) -> i32 {
  let a = 3
  let b = 0
  return max(a, if c { (a, b) = (b, a)  1 } else { 2 })
}
test "max" {
  assert f(true) == 3
}
```

```ents
type P = (x: i32, y: i32)
global gp: P = (3, 7)
func f(c: bool) -> i32 => max(gp.x, if c { gp = (gp.y, gp.x)  1 } else { 2 })
test "max" {
  assert f(true) == 3
}
```

```ents
global a: i32 = 3
global b: i32 = 7
func f(c: bool) -> i32 => max(a, if c { (a, b) = (b, a)  1 } else { 2 })
test "max" {
  assert f(true) == 3
}
```

## Literals inside literals

An empty array literal is a part or a branch like any other. The element of a repeat meets the element type of the place, also where it names the fields in another order. A nested pattern assigned from a literal whose part is an existing value widens field by field.

```ents
func f(c: bool) -> u32 {
  let v: [2][0]u8 = [[], []]
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let v: [0]u8 = if c { [] } else { [] }
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let v: (u8, [0]u8) = (1, [])
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let v: (u8, [0]u8) = if c { (1, []) } else { (2, []) }
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let v: [0][2]u8 = []
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let v: [1][0]u8 = [[]]
  return 1
}
```

```ents
func g(a: [1][0]u8) -> u32 => 1
func f(c: bool) -> u32 => g([[]])
```

```ents
func f(c: bool) -> [1][0]u8 => [[]]
```

```ents
func f(c: bool) -> u32 {
  let v: [0]u8 = []
  v = if c { [] } else { v }
  return 1
}
```

```ents
func f(c: bool) -> u32 {
  let v = [[], []]
  let w = (1, [])
  let x = []
  return 1
}
```

```errors
cannot infer element type of empty array literal
cannot infer element type of empty array literal
cannot infer element type of empty array literal
```

```ents
func f(c: bool) -> u32 {
  let v: [2][0][0]u8 = [[]; 2]
  let w: [2]([0]u8, u8) = [([], 1); 2]
  return 1
}
```

```ents
func pick(p: bool, v: (u8, u8)) -> u32 {
  let a: u16 = 0
  let b: u16 = 0
  let c: i64 = 0
  (c, (a, b)) = if p { (5, v) } else { (6, v) }
  return a:u32 * 10 + b
}
test "t" { assert pick(true, (1, 2)) == 12 && pick(false, (1, 2)) == 12 }
```

```ents
func pick(p: bool, v: (u8, u8)) -> u32 {
  let a: u16 = 0
  let b: u16 = 0
  let c: i64 = 0
  (c, (a, b)) = (5, v)
  return a:u32 * 10 + b
}
test "t" { assert pick(true, (1, 2)) == 12 && pick(false, (1, 2)) == 12 }
```

```ents
func pick(p: bool, v: (u8, u8)) -> u32 {
  let a: u16 = 0
  let b: u16 = 0
  let c: i64 = 0
  (c, (a, b)) = (a, (b, a))
  (c, (a, b)) = if p { (a, v) } else { (b, (b as u8, a as u8)) }
  return a:u32 * 10 + b + (c as u32) * 100
}
test "t" { assert pick(true, (1, 2)) == 12 && pick(false, (1, 2)) == 0 }
```

```errors
c as u32 on an i64 drops its high 32 bits: write c to u32
```

```ents
func pick(p: bool, v: (u8, (u8, i8))) -> i64 {
  let a: u16 = 0
  let b: i64 = 0
  let c: i64 = 0
  (c, (a, b)) = if p { (5, v.1) } else { (6, (v.0, v.1.1)) }
  (a, (c, b)) = if p { v } else { v }
  (a, (c, b)) = if p { v } else { (1, (2, 3)) }
  return a:i64 * 10 + b + c * 100
}
test "t" { assert pick(true, (1, (2, -3))) == 207 && pick(false, (1, (2, -3))) == 213 }
```

```ents
type P = (lo: f32, z: u8)
func f(c: bool) -> f32 {
  let v: [2]P = [if c { (z: 1, lo: 2.0) } else { (2.5, 3) }; 2]
  return v[0].lo
}
test "t" { assert f(true) == 2.0 && f(false) == 2.5 }
```

```ents
func f(c: bool) -> f32 {
  let v: [2]f32 = [if c { 1 } else { 2.5 }; 2]
  return v[1]
}
test "t" { assert f(false) == 2.5 }
```

```errors
integer and float literals do not mix: write 1.0
```

```ents
type P = (lo: f32, z: u8)
func g(v: [1][2]P) -> f32 => v[0][1].lo
func f() -> f32 => g([[(z: 1, lo: 2.0), (2.5, 3)]; 1])
test "t" { assert f() == 2.5 }
```

```ents
type P = (lo: f32, z: u8)
func f() -> f32 {
  let v: [2](P, P) = [((z: 1, lo: 2.0), (2.5, 3)); 2]
  return v[1].1.lo
}
test "t" { assert f() == 2.5 }
```

```ents
type P = (lo: f32, z: u8)
func f() -> f32 {
  let v: [1][2]P = [[(z: 1, lo: 2.0), (2.5, 3)]]
  return v[0][1].lo
}
test "t" { assert f() == 2.5 }
```

```ents
func f(a: u8) -> u16 {
  let v: [2][2]u16 = [[a, 300]; 2]
  return v[1][1]
}
test "t" { assert f(1) == 300 }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
func f(a: u8, c: bool) -> u16 {
  let v: [2]u16 = [if c { a } else { 300 }; 2]
  return v[1]
}
test "t" { assert f(1, false) == 300 }
```

```errors
cannot assign int(300) to u8
```

```ents
type P = (lo: f32, z: u8)
func f() -> f32 {
  let v: [1][2]P = [[(z: 1, lo: 2.0), (2.5, 3)]; 1]
  return v[0][0].lo
}
test "t" { assert f() == 2.0 }
```

```ents
type P = (lo: f32, z: u8)
func f() -> f32 {
  let v: [2]P = [(z: 1, lo: 2.0); 2]
  let w: [2][1]P = [[(z: 1, lo: 2.0)]; 2]
  let x: [1][2]P = [[(z: 1, lo: 2.0), (lo: 2.5, z: 3)]; 1]
  return v[0].lo + w[1][0].lo + x[0][1].lo
}
test "t" { assert f() == 6.5 }
```

## Numbers that are known

`sizeof(T)` and the `.len` of an array are numbers the compiler knows, and so is what is computed from them and from constants. Such a number is a length, a repeat count or a constant index. It is computed exactly and has to fit its type, it widens to one constant, and it is a loop's count with no local to hold it. A loop's count that is a part of a variable is read where it lies unless the body changes that part. A length that asks for the size of its own type is refused where the length is.

```ents
type Pt = (x: i32, y: i32)
def n = sizeof(u32) * 2
def m = sizeof(Pt)
func f() -> u32 {
  let a: [sizeof(u32) * 2]u8 = [0; 8]
  let b: [sizeof(u32)]u8 = [0; sizeof(u32)]
  let c = [0:u8; sizeof(u32) + 1]
  let d: [n]u8 = [1; n]
  let e: [m]u8 = [1; 8]
  let g: [sizeof(Pt) * 4]u8 = [1; 32]
  let h: [(sizeof(u32) as i32) - 9 + 10]u8 = [1; 5]
  return a.len + b.len + c.len + d.len + e.len + g.len + h.len
}
test "t" { assert f() == 8 + 4 + 5 + 8 + 8 + 32 + 5 }
```

```ents
func f() -> u32 => sizeof([sizeof(u32) * 2]u8) + sizeof([(200:u16) + 100]u8) + sizeof([300 as u8]u8) + sizeof([4 - 9 + 10]u8) + sizeof([0x10]u8) + sizeof([~0:u8]u8)
test "t" { assert f() == 8 + 300 + 44 + 5 + 16 + 255 }
```

```ents
func f() -> u32 {
  let a: [300:u8]u8 = [0; 2]
  let b: [1 << (4 - 5)]u8 = [0; 2]
  let c: [sizeof(u32) - 9]u8 = [0; 2]
  let d: [64 / 0]u8 = [0; 2]
  let e: [4294967296]u8 = [0; 2]
  let g = [0:u8; 64 / 0]
  let h = [0:u8; sizeof(u32) - 9]
  let i = [0:u8; 300:u8]
  let j = [0:u8; 2][64 / 0]
  let k = [0:u8; 2][sizeof(u32) - 9]
  return 0
}
```

```errors
cannot assign int(300) to u8
shift count -1 is negative
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
array length divides by zero
array length 4294967296 is too large: an array has at most 4294967295 elements
integer '/' by zero: it always traps
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
cannot assign int(300) to u8
integer '/' by zero: it always traps
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f(n: u32) -> i32 {
  let a = [1; n]
  let b: [n]u8 = [0; 2]
  let c: [2 - 3]u8 = [0; 2]
  let d: [1.5]u8 = [0; 2]
  let e: [4294967296]u8 = [0; 2]
  let g: [64 / 0]u8 = [0; 2]
  let h: [(200:u8) + 100]u8 = [0; 2]
  let i: [sizeof(u32) - 9]u8 = [0; 2]
  return 0
}
```

```errors
repeat count must be a compile-time integer
array length must be a compile-time constant: 'n' is a parameter; to give it at compile time, write comptime n: u32
array length cannot be negative: it is -1
array length must be an integer: it is float(1.5)
array length 4294967296 is too large: an array has at most 4294967295 elements
array length divides by zero
300 does not fit u8: a constant does not wrap. To wrap, write 44:u8
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

A divisor with a type divides by zero too, wherever a number is asked for: the zero is a def's, and so is what divides by it.

```ents
def z = 0:u32
type T = [4 / z]u8
func a(p: *[10 / z]u8) {}
func b(p: *[10 % z + 1]u8) {}
func c(x: u32#(10 / z)) {}
func d() { let v = [1:u8; 10 / z] }
```

```errors
array length divides by zero
array length divides by zero
array length divides by zero
range bound divides by zero
repeat count divides by zero
```

```ents
func f() -> i64 {
  let a: i64 = sizeof(u8)
  return a
}
```

```ents
func k(v: u64) -> u64 => v
func f() -> u64 => k(sizeof((u8, u16)))
```

```ents
func f(v: [4]u8) -> u32 {
  let r: u32 = 0
  for i in v.len { r += 1 }
  return r
}
test "t" { assert f([1, 2, 3, 4]) == 4 }
```

```ents
func f(v: [4]u8) -> u32 {
  let r: u32 = 0
  for i in sizeof(u32) { r += 1 }
  for i in sizeof(u32) + 1 { r += 1 }
  for i in v.len - 1 { r += 1 }
  for i in (1, 5).1 { r += 1 }
  return r
}
test "t" { assert f([1, 2, 3, 4]) == 4 + 5 + 3 + 5 }
```

```ents
func f() -> u32 {
  let r: u32 = 0
  let p: [2]u32 = [3, 0]
  for i in p[0] { p = [p[1], p[0]]  r += 1 }
  for i in [4:u32, 5][1] { r += 10 }
  for i in p.len { r += 100 }
  return r
}
test "t" { assert f() == 253 }
```

```ents
func f() -> u32 {
  let x = sizeof(u32) - 9
  return x
}
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f() -> u32 => sizeof(u32) - 9 + 10
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f() -> u32 => sizeof(u32) * 1073741824
```

```errors
4294967296 does not fit u32: a constant does not wrap. To wrap, write 0:u32
```

```ents
func f() -> u32 => sizeof(u32) / 0
```

```errors
integer '/' by zero: it always traps
```

```ents
func f() -> u32 => sizeof(u32) << 40
```

```errors
shift count 40 is not below the width of u32, 32 bits
```

```ents
func f() -> u8 => sizeof(u32) as u8 + 255
```

```errors
259 does not fit u8: a constant does not wrap. To wrap, write 3:u8
```

```ents
func f() -> u8 => (sizeof(u32) + 300) as u8
```

```ents
func f() -> i32 => -(sizeof(u32) as i32) - 2147483647
```

```errors
-2147483651 does not fit i32: a constant does not wrap. To wrap, write 2147483645:i32
```

```ents
func f() -> u32 => min(sizeof(u32), 2) - 3
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, write 4294967295:u32
```

```ents
func f() -> u32 => (if true { sizeof(u32) } else { 1 }) - 9
```

```ents
global g: u32 = sizeof(u32) - 9
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
def d = sizeof(u32) - 9
func f() -> u32 => d
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f(a: [4]u8) -> u8 => a[sizeof(u32) - 9]
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f(a: [4]u8) -> u8 => a[sizeof(u32) + 9]
```

```errors
index 13 out of bounds for [4]u8
```

```ents
func f() -> u32 => sizeof(u32) + 4294967295
```

```errors
4294967299 does not fit u32: a constant does not wrap. To wrap, write 3:u32
```

```ents
func f() -> u32 => sizeof(u32) + 1 + 2 + 3
```

```ents
func f() -> u64 => sizeof(u32) + 1
```

```ents
func f() -> u32 => ~sizeof(u32) + 5
```

```errors
4294967296 does not fit u32: a constant does not wrap. To wrap, write 0:u32
```

```ents
func f() -> u32 => (sizeof(u32) >> 1) - 3
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, write 4294967295:u32
```

```ents
func f() -> bool => sizeof(u32) - 9 > 2
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f() -> u32 => sizeof(u32) % 0
```

```errors
integer '%' by zero: it always traps
```

```ents
func f() -> u32 => 2 - sizeof(u32)
```

```errors
-2 does not fit u32: a constant does not wrap. To wrap, write 4294967294:u32
```

```ents
func f() -> u8 => sizeof(u32) as u8 + 1
```

```ents
func f() -> i32 => sizeof(u32) as i32
```

```ents
func f() -> f64 => sizeof(u32) to f64
```

```ents
func f() -> u64 => (sizeof(u32) + 1) as u64 + 1
```

```ents
func f() -> i32 => -(sizeof(u32) as i32)
```

```ents
func f() -> u32 => min(sizeof(u32), 2)
```

```ents
func f() -> i32 => abs(sizeof(u32) as i32)
```

```ents
func f() -> u32 => (sizeof(u32) << 1) + (sizeof(u32) >> 1) + (sizeof(u32) <<< 1)
```

```ents
func f(x: u32) -> u32 => x + sizeof(u32) * 2
```

```ents
func f() -> bool => sizeof(u32) > 2
```

```ents
func f() -> f32 => sizeof(u32) to f32 * 2.0
```

```ents
func f(v: [4]u8) -> u32 => v.len - 5
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, write 4294967295:u32
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f() -> u32 => h().len - 5
```

```errors
-1 does not fit u32: a constant does not wrap
```

```ents
func f(v: [4]u8) -> u64 => v.len
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f() -> u64 => h().len
```

```ents
func f(v: [4]u8) -> u8 => v[v.len - 1]
```

```ents
func f(v: [4]u8) -> [v.len]u8 => v
```

```errors
array length must be a compile-time constant
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f(v: [4]u8) -> [h().len]u8 => v
```

```errors
array length must be a compile-time constant
```

```ents
func f(v: [4]u8) -> u32 {
  let a = [0:u8; v.len + 1]
  return a.len
}
```

```ents
func f(v: [4]u8) -> u8 => v.len as u8 + 255
```

```errors
259 does not fit u8: a constant does not wrap. To wrap, write 3:u8
```

```ents
func f() -> u32 => ~sizeof(u32)
```

```ents
func f() -> u64 => sizeof(u32) as u64 << 33
```

```ents
func f() -> i64 => sizeof(u32) as i64 - 9
```

```ents
func f() -> u32 => (1, sizeof(u32)).1 - 9
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f() -> u32 => [sizeof(u32), 2][0] + 1
```

```ents
func f() -> u64 => [sizeof(u32), 2][0]
```

```ents
def d = sizeof(u32) + 1
func f() -> u64 => d
func g() -> u32 => d - 9
```

```errors
-4 does not fit u32: a constant does not wrap. To wrap, write 4294967292:u32
```

```ents
def d = sizeof(u32)
func f() -> u64 => d
func g() -> u32 => d - 9
func h() -> u32 => d + 1
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
global g: u32 = sizeof(u32) + 1
global h: u64 = sizeof(u32)
global i: u64 = sizeof(u32) + 1
func f() -> u64 => g + h + i
```

```ents
func f() -> u32 => 7:u32 + 1
```

```ents
def m = 7:u32
func f() -> u32 => m + 1
```

```ents
func f() -> u64 => (7:u32 + 1) as u64
```

```ents
func f() -> u32 => min(7:u32 + 1, 2)
```

```ents
func tick() -> u32 => 1
func f() -> u64 => [sizeof(u32), tick()][0]
```

```ents
func tick() -> u32 => 1
func f() -> u32 {
  let r: u32 = 0
  for i in [5:u32, tick()][0] { r += 1 }
  for i in (sizeof(u32), 2).0 { r += 1 }
  return r
}
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f() -> u32 {
  let r: u32 = 0
  for i in h().len { r += 1 }
  return r
}
```

```ents
global g: [3]u8 = [1, 2, 3]
func f(t: (a: [2]u8, b: u8)) -> u32 {
  let r: u32 = 0
  for i in g.len { r += 1 }
  for i in t.a.len { r += 1 }
  for i in (t, 3:u32).1 { r += 1 }
  for i in (t.a.len, 3).0 { r += 1 }
  for i in min(sizeof(u32), 9) { r += 1 }
  for i in sizeof(u8) as u32 { r += 1 }
  for i in sizeof(u8) as u8 { r += 1 }
  return r
}
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f() -> u32 => min(h().len, 2)
```

```ents
func f() -> i32 => abs(-(sizeof(u32) as i32))
```

```ents
func f() -> f64 => abs(sizeof(u32) to f64) + min(sizeof(u32) to f64, 2.0)
```

```ents
func f() -> f64 => abs(-2.5:f64) + min(1.0:f64, 2.0)
```

```ents
func f(v: [4]u8) -> u8 => v[sizeof(u8)] + v[v.len - 1] + v[(1, 2).0] + v[min(sizeof(u8), 3)]
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f(v: [4]u8) -> u8 => v[h().len - 1]
```

```errors
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
```

```ents
func f() -> u32 => sizeof(u32) - (9 - 5)
```

```ents
func f() -> i64 => sizeof(u32) - 9
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f(v: [4]u8) -> u32 => (v.len + 1) * 2 - 11
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, write 4294967295:u32
```

```ents
func f(v: [4]u8) -> u16 => v.len as u16
```

```ents
func f(v: [4]u8) -> u32 => min(v.len, 2)
```

```ents
func tick() -> u32 => 1
func f() -> u32 => (tick(), sizeof(u32)).1 - 9
```

```ents
func tick() -> u32 => 1
func f() -> u64 => (tick(), sizeof(u32)).1
```

```ents
func f(c: bool) -> u32 => (if c { sizeof(u32) } else { sizeof(u32) }) - 9
```

```ents
func f(x: u32) -> u32 => (x, sizeof(u32)).1 - 9
```

```ents
func f(x: u32) -> u32 => (x, 4:u32).1 - 9
```

```ents
func f(x: u32) -> u32 => (1, 4:u32).1 - 9
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f(x: u32) -> u32 => [1:u32, 4][1] - 9
```

```ents
func f(x: u32) -> u32 => ((1, 4:u32), 2).0.1 - 9
```

```errors
-5 does not fit u32: a constant does not wrap. To wrap, write 4294967291:u32
```

```ents
func f(x: u32) -> u32 => [1, 2].len - 5
```

```errors
-3 does not fit u32: a constant does not wrap. To wrap, write 4294967293:u32
```

```ents
func f(x: u32) -> u32 => [x, 2].len - 5
```

```errors
-3 does not fit u32: a constant does not wrap
```

```ents
def d = sizeof(u32) + 1
func f() -> u64 => d
func g() -> u32 => d + 1
func h(v: [8]u8) -> u8 => v[d]
```

```ents
func f(v: [0]u8) -> u32 {
  let r: u32 = 0
  for i in v.len { r += 1 }
  for i in sizeof(()) { r += 2 }
  return r
}
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f() -> u32 {
  let a = [0:u8; h().len]
  let b: [h().len]u8 = [0; 4]
  return a.len
}
```

```errors
repeat count must be a compile-time integer
array length must be a compile-time constant
```

```ents
func h() -> [4]u8 => [1, 2, 3, 4]
func f() -> u32 => (h().len - 3) - 5
```

```errors
-4 does not fit u32: a constant does not wrap
```

```ents
func f(v: [4]u8) -> u32 {
  let t = (v, 1)
  return t.0.len + (v, 2).0.len + [v, v].len + [v, v][1].len
}
```

```ents
func f(v: [4]u8) -> u32 => -v.len
```

```errors
-4 does not fit u32: a constant does not wrap. To wrap, write 4294967292:u32
```

```ents
func f(v: [4]u8) -> i32 => -(v.len as i32) + (v.len as i32) * -1
```

```ents
func f(x: u32) -> u32 => x % sizeof(u32) + x / (sizeof(u32) - 4)
```

```ents
func f(x: u32) -> u32 => x << sizeof(u64) * 8
```

```errors
shift count 64 is not below the width of u32, 32 bits
```

```ents
func f(x: u32) -> u32 => x << (sizeof(u64) * 8 - 40)
```

```ents
func f() -> f32 => sizeof(u32) to f32 + 16777216.0
```

```ents
func f() -> bool => sizeof(u32) == 4 && sizeof(u8) < sizeof(u16)
```

```ents
global g: bool = sizeof(u32) == 4
def e = sizeof(u32) == 4
```

```errors
global initializer must be a compile-time constant
def value must be a compile-time constant
```

```ents
global g: u32 = min(sizeof(u32), 2) + abs(-3) 
def e = max(sizeof(u32), 9)
func f() -> u32 => e + g
```

```errors
cannot assign int(-3) to u32
```

```ents
func f(v: [4]u8) -> u32 => v.len + 4294967295
```

```errors
4294967299 does not fit u32: a constant does not wrap. To wrap, write 3:u32
```

```ents
global n: u32 = 4
func f(v: [4]u8) -> u8 => v[0 * n] 
```

```errors
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
```

```ents
global g: (n: u32, m: u32) = (3, 4)
func tick() {}
func f(t: (n: u32, m: u32)) -> u32 {
  let s: u32 = 0
  for i in t.n { s += i }
  for i in t.m { s += i  t.n = 2 }
  for i in t.m { s += i  t.m = 2 }
  for i in g.n { s += i }
  for i in g.n { s += i  tick() }
  for i in g.m { s += i  g = (1, 2) }
  for i in (t.n, 5:u32).1 { s += i }
  for i in (5:u32, 6:u32).1 { s += i }
  return s
}
test "t" { assert f((3, 4)) > 0 }
```

```ents
type A = (a: u8, b: [sizeof(A)]u8)
func f() -> u32 => sizeof(A)
```

```errors
sizeof: cannot compute size of dynamically sized type
```

```ents
type A = (a: u8, b: B)
type B = [sizeof(A) + 1]u8
func f() -> u32 => sizeof(A)
```

```errors
sizeof: cannot compute size of dynamically sized type
```

```ents
type A = [2]u8
type B = [sizeof(A) + 1]u8
func f(b: B) -> u32 => sizeof(B) + b.len
test "t" { assert f([1, 2, 3]) == 6 }
```

```ents
func f(b: [sizeof(B)]u8) -> u32 => 1
type B = [sizeof(B)]u8
```

```errors
sizeof: cannot compute size of dynamically sized type
```

```ents
type A = (a: A)
type B = [2]B
type C = (a: [sizeof(u8)]C)
```

```errors
type 'A' contains itself: a type can only refer to itself through a pointer or a slice
type 'B' contains itself: a type can only refer to itself through a pointer or a slice
type 'C' contains itself: a type can only refer to itself through a pointer or a slice
```

```ents
type A = [sizeof(A)]u8
type B = [sizeof(C)]u8
type C = [sizeof(B)]u8
func f() -> u32 => sizeof(A) + sizeof(B)
```

```errors
sizeof: cannot compute size of dynamically sized type
sizeof: cannot compute size of dynamically sized type
```

```ents
def n = sizeof(T)
type T = [n]u8
func f() -> u32 => n
```

```errors
sizeof: cannot compute size of dynamically sized type
```

## Values taken, assigned and named again

A call whose value `let _` takes is a value: what it writes back is in the block that gives the value. `x op= v` checks `v` against the type of `x`, and a shift's count for being an integer. An index is refused on what is no array. The branches of an `if` among the branches of another are each named in the error. A name declared again is the new variable from there on, and the error names what had the name first.

```ents
type P = (x: i32, y: i32)
func f(n: i32) -> i32 {
  let p: P = (1, 2)
  let total = 0
  func step(k: i32) -> P {
    p = (p.y, p.x + k)
    total += 1
    return (p.x, total)
  }
  step(1)
  let (a, b) = step(2)
  let c = step(3).y
  let d = (step(4), step(5)).1.x
  (p, total) = (step(6), step(7).x)
  let _ = step(8)
  return a + b * 10 + c * 100 + d * 1000 + p.x * 10000 + p.y * 100000 + total * 1000000
}
test "t" { assert f(0) == 16868322 }
```

```ents
func f() -> i32 {
  let t = 0
  func s(k: i32) -> i32 { t += k  return t }
  s(1)
  let _ = s(2)
  return t
}
test "t" { assert f() == 3 }
```

```ents
func f() -> i32 {
  let t = 0
  func s(k: i32) -> (i32, i32) { t += k  return (t, k) }
  s(1)
  let _ = s(2)
  let (_, _) = s(3)
  let _: (i32, i32) = s(4)
  return t
}
test "t" { assert f() == 10 }
```

```ents
func f() -> i32 {
  let t = 0
  func s(k: i32) -> i32 { t += k  return t }
  let _: i64 = s(2)
  let _ = (s(3), s(4))
  let _ = s(5) + 1
  return t
}
test "t" { assert f() == 14 }
```

```ents
func f(x: i64) -> i64 {
  x += [1, 2]
  return x
}
```

```errors
cannot assign [2]int(1|2) to i64
```

```ents
func f(x: i64, p: (u8, u8), a: [2]u8, b: bool, y: f32) -> i64 {
  x += [1, 2]
  x += p
  x += a
  x <<= p
  x <<= [1, 2]
  x += (1, 2)
  p += 1
  p += p
  p += [1, 2]
  a += 1
  p <<= 1
  b += p
  b &= p
  b &= (true, false)
  y += p
  y /= (1, 2)
  x /= [0, 0]
  x += (x, x)
  x -= (a: 1, b: 2)
  return x
}
```

```errors
cannot assign [2]int(1|2) to i64
cannot assign (u8, u8) to i64
cannot assign [2]u8 to i64
'<<=' needs an integer count, not (u8, u8)
'<<=' needs an integer count, not [2]int(1|2)
cannot assign (int(1), int(2)) to i64
'+=' cannot be applied to (u8, u8) and int(1)
'+=' cannot be applied to (u8, u8) and (u8, u8)
'+=' cannot be applied to (u8, u8) and [2]int(1|2)
'+=' cannot be applied to [2]u8 and int(1)
'<<=' cannot be applied to (u8, u8) and int(1)
'+' cannot be applied to bool: cast it to an integer first
cannot assign (u8, u8) to bool
cannot assign (bool, bool) to bool
cannot assign (u8, u8) to f32
cannot assign (int(1), int(2)) to f32
cannot assign [2]int(0) to i64
cannot assign (i64, i64) to i64
cannot assign (a: int(1), b: int(2)) to i64
```

```ents
func f(x: i64, p: (u8, u8), b: bool, y: f32) -> i64 {
  x <<= true
  x <<= 1.5
  x <<= y
  b += 1
  b += b
  b &= 1
  b &= x
  b &= b
  y <<= 1
  y <<= p
  b <<= p
  x &= b
  x += b
  return x
}
```

```errors
'<<=' needs an integer count, not bool
'<<=' needs an integer count, not float(1.5)
'<<=' needs an integer count, not f32
'+' cannot be applied to bool: cast it to an integer first
'+' cannot be applied to bool: cast it to an integer first
cannot assign int(1) to bool
cannot assign i64 to bool
'<<' needs integer operands, not f32
'<<' needs integer operands, not f32
'<<' cannot be applied to bool: cast it to an integer first
cannot assign bool to i64
cannot assign bool to i64
```

```ents
func f(x: i64, p: (u8, u8), b: bool, y: f32) -> i64 {
  let a = b << 1
  let c = 1 << b
  let d = x << b
  let e = y << 1
  let g = x << y
  let h = b << p
  let i = x << p
  let j = p << x
  let k = x << 1.5
  let l = b << b
  return x
}
```

```errors
'<<' cannot be applied to bool: cast it to an integer first
'<<' cannot be applied to bool: cast it to an integer first
'<<' cannot be applied to bool: cast it to an integer first
'<<' needs integer operands, not f32
'<<' needs integer operands, not f32
'<<' cannot be applied to bool and (u8, u8)
'<<' cannot be applied to i64 and (u8, u8)
'<<' cannot be applied to (u8, u8) and i64
'<<' needs integer operands, not float(1.5)
'<<' cannot be applied to bool: cast it to an integer first
```

```ents
type P = (x: i32, y: i32)
func f(p: P) -> i32 {
  p.z = 1
  p.2 = 1
  p.x.y = 1
  p = 1
  p = (1, 2, 3)
  p = (1.5, 2)
  p.x = (1, 2)
  p[0] = 1
  let q: (i8, i8) = p
  let r: (x: i64, y: i64) = p
  let s: (i32, i32) = p
  let t: (y: i32, x: i32) = p
  let u: P = s
  let v: [2]i32 = p
  let w: (i32, i32) = [1, 2]
  return 0
}
```

```errors
no field 'z' on type P
invalid tuple index
no field 'y' on type i32
cannot assign int(1) to P
cannot assign (int(1), int(2), int(3)) to P
cannot assign float(1.5) to i32
cannot assign (int(1), int(2)) to i32
cannot index type P — indexing requires an array, slice, or pointer type
cannot assign P to (i8, i8)
cannot convert P to (x: i64, y: i64) implicitly: convert its fields
cannot assign P to (y: i32, x: i32): its fields have the names of (y: i32, x: i32)'s in another order, and only a literal gives fields by name; give the value the type (y: i32, x: i32) where it is made
cannot assign (i32, i32) to P
cannot assign P to [2]i32
cannot assign [2]int(1|2) to (i32, i32)
```

```ents
type P = (x: i32, y: i32)
func f(p: P) -> i32 {
  p[0] = 1
  return p[0]
}
```

```errors
cannot index type P — indexing requires an array, slice, or pointer type
cannot index type P — indexing requires an array, slice, or pointer type
```

```ents
type P = (x: i32, y: i32)
func f(p: P, n: i32, b: bool, t: (i32, [2]i32)) -> i32 {
  p[0] = 1
  n[0] = 1
  b[n] = true
  p.x[1] = 2
  t.0[0] = 1
  t[1][0] = 1
  p[q] = 1
  p[0] += 1
  p[0].x = 1
  return p[0]
}
```

```errors
cannot index type P — indexing requires an array, slice, or pointer type
cannot index type i32 — indexing requires an array, slice, or pointer type
cannot index type bool — indexing requires an array, slice, or pointer type
cannot index type i32 — indexing requires an array, slice, or pointer type
cannot index type i32 — indexing requires an array, slice, or pointer type
cannot index type (i32, [2]i32) — indexing requires an array, slice, or pointer type
unknown identifier 'q' — did you mean 'p'?
cannot index type P — indexing requires an array, slice, or pointer type
cannot index type P — indexing requires an array, slice, or pointer type
cannot index type P — indexing requires an array, slice, or pointer type
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, d: bool, a: u32) -> u32 {
  let v: T = if c { if d { T(w: a, x: a) } else { (x: a + 2, w: a) } } else { (95, w: a + 1) }
  return v.x
}
test "t" { assert f(false, false, 1) == 95 }
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, d: bool, a: u32) -> u32 {
  let v: T = if c { if d { T(w: a, x: a) } else { (x: a + 2, w: a) } } else { (95, w: a + 1) }
  return v.x
}
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, d: bool, a: u32, p: T, q: T) -> u32 {
  let v = if c { if d { p } else { q } } else { (1, 2, 3) }
  return v.x
}
```

```errors
branches have different types: (int(1), int(2), int(3)) and T: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, d: bool, a: u32, p: T) -> u32 {
  let v = if c { if d { (a, a, a) } else { (a, a, 1) } } else { if d { (1, 2) } else { (3, 4) } }
  return v.0
}
```

```errors
branches have different types: (int(1), int(2)), (int(3), int(4)), (u32, u32, int(1)) and (u32, u32, u32): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
func f(c: bool, d: bool, a: u32) -> u32 {
  let v = if c { if d { [a, a] } else { [a, 1] } } else { if d { (1, 2) } else { (3, 4) } }
  return v.0
}
```

```errors
branches have different types: (int(1), int(2)), (int(3), int(4)) and [2]u32: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, d: bool, a: u32, p: T) -> u32 {
  let v = if c { do { let k = a  if d { p } else { (k, k, k) } } } else { (a, w: 1) }
  return v.x
}
```

```errors
no field 'x' on type ()
```

```ents
func f() -> i32 {
  let p = (1, 2)
  let p = (p.1, p.0, 7)
  return p.2
}
```

```errors
'p' is already declared in this scope (first declared at 2:7)
```

```ents
func f() -> i32 {
  let p = (1, 2)
  let q = p
  let p = (p.1 + q.0, p.0)
  let p = (p.1, p.0, 7)
  return p.0 * 100 + p.1 * 10 + p.2
}
test "t" { assert f() == 137 }
```

```errors
'p' is already declared in this scope (first declared at 2:7)
'p' is already declared in this scope (first declared at 2:7)
```

```ents
func f() -> i32 {
  let p = (1, 2)
  let p = 5
  return p.0
}
```

```errors
'p' is already declared in this scope (first declared at 2:7)
invalid tuple index
```

```ents
func f() -> i32 {
  let p = 5
  let p = (1, 2)
  return p + 1
}
```

```errors
'p' is already declared in this scope (first declared at 2:7)
'+' cannot be applied to (i32, i32) and int(1)
```

```ents
func f() -> i32 {
  let p = 5
  let p = (1, 2)
  return p.0
}
```

```errors
'p' is already declared in this scope (first declared at 2:7)
```

```ents
func f() -> i32 {
  let p = (1, 2)
  let p = (p.1, p.0, 7)
  let q: bool = p
  return p.2
}
```

```errors
'p' is already declared in this scope (first declared at 2:7)
cannot assign (i32, i32, i32) to bool
```

```ents
func f(p: i32) -> i32 {
  let p = (1, 2)
  let (p, q) = (true, false)
  for p in 3 { let k: bool = p }
  return p.0
}
```

```errors
'p' is already declared in this scope (first declared at 1:8)
'p' is already declared in this scope (first declared at 1:8)
'p' is already declared: a loop variable cannot reuse the name of a parameter (first declared at 1:8)
cannot assign u32#3 to bool
invalid tuple index
```

```ents
func f() -> i32 {
  let p = 5
  let p = true
  let q: i32 = p
  return p + 1
}
```

```errors
'p' is already declared in this scope (first declared at 2:7)
cannot assign bool to i32
'+' cannot be applied to bool: cast it to an integer first
```

```ents
func f() -> i32 {
  let p: i64 = 5
  let p: i32 = 6
  return p
}
```

```errors
'p' is already declared in this scope (first declared at 2:7)
```

```ents
global g: i32 = 1
def d = 5
func h() -> i32 => 1
func f() -> i32 {
  let g = (1, 2)
  let d = true
  let h = 2.5
  let a: bool = g
  let b: i64 = d
  let c: bool = h
  return 1
}
```

```errors
'g' is already declared in this scope (first declared at 1:8)
'd' is already declared in this scope (first declared at 2:5)
cannot assign (i32, i32) to bool
cannot assign f64 to bool
```

```ents
func f(x: i32) -> (r: i32) {
  let r = true
  let k: i64 = r
  r = 5
  return 1
}
```

```errors
'r' is already declared in this scope (first declared at 1:20): 'r' is a named result; assign it, r = …
cannot assign bool to i64
cannot assign int(5) to bool
```

```ents
func f(x: i32) -> i32 {
  func n() -> i32 => 1
  let n = true
  let k: i64 = n
  let m = 5
  func m() -> bool => true
  let j: i64 = m
  return n()
}
```

```errors
'n' is already declared in 'f': a nested function's name is its own in the whole function that declares it (first declared at 2:8)
'n' is a nested function: it can only be called
'm' is already declared: a nested function cannot reuse the name of a variable in scope (first declared at 5:7)
```

```ents
func f(x: i32) -> i32 {
  let a = 1
  if x > 0 {
    let a = true
    let k: i64 = a
  }
  let k: bool = a
  for a in 3 { let j: bool = a }
  let (a, b) = (1.5, 2)
  let m: bool = a
  return 1
}
```

```errors
'a' is already declared in this scope (first declared at 2:7)
cannot assign bool to i64
cannot assign i32 to bool
'a' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)
cannot assign u32#3 to bool
'a' is already declared in this scope (first declared at 2:7)
cannot assign f64 to bool
```

```ents
func f(x: i32) -> i32 {
  let x = (1, 2)
  func n(x: bool) -> i32 { let k: i64 = x  return 1 }
  func m() -> i32 { let x = true  let k: i64 = x  return 1 }
  return x.0
}
```

```errors
'x' is already declared in this scope (first declared at 1:8)
'x' is already declared: a parameter of a nested function cannot reuse the name of a parameter (first declared at 1:8)
cannot assign bool to i64
'x' is already declared in this scope (first declared at 1:8)
cannot assign bool to i64
```

## What is counted as written

A constant operation on typed numbers counts as an operation with its operands, though one constant is written for it; a number with no type counts once, with nothing in it. A part of a literal counts the literal, unless the literal is numbers alone.

```ents
func f() -> u32 => ([0:u8; 4000000000], 1).1
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 4000000000 times, is 4000000000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func f() -> u32 => ([0:u8; 100000], 1).1
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 100000 times, is 100000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func f() -> u8 {
  let a = [0:u8; 20000]
  let b = [1 + 1:u8; 20000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func f() -> u32 => ([0:u8; 100000], 1).1
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 100000 times, is 100000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func f() -> u8 {
  let a = [0:u8; 20000]
  let b = [1 + 1:u8; 20000]
  let c = [0:u8; 20000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
func f(n: u8) -> u8 {
  let a = [0:u8; 20000]
  let b = [z + 1; 20000]
  let c = [0:u8; 20000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
func f(n: u8) -> u8 {
  let a = [0:u8; 20000]
  let b = [z; 20000]
  let c = [0:u8; 20000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here c: [20000]u8 is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
func f(n: u8) -> u8 {
  let a = [0:u8; 20000]
  a = [z; 20000]
  a = [z; 20000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 5
func f(n: u8) -> u8 {
  let a = [0:u8; 20000]
  a = [z; 20000]
  a = [z; 20000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 5 + 1
func f(n: u8) -> u8 {
  let a = [0:u8; 20000]
  a = [z; 20000]
  a = [z; 20000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def k = [0:u8; 30000][0]
def z = 0:u8
func f() -> u8 {
  let a = [z; 20000]
  let b = [z + 1; 20000]
  let c = [z; 20000]
  return 0
}
func g() -> u8 {
  let a = [z; 20000]
  a = [z; 20000]
  a = [z; 20000]
  return 0
}
```

```errors
def value must be a compile-time constant
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
function 'g' needs more than 50000 registers, the most a wasm function has (here u8, written out 20000 times, is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [1 + 1 + 1:u8; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 25000]
  let b = [1 + 1 + 1:u8; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 5000]
  let b = [0:u8; 10000]
  b = [1 + 1 + 1:u8; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [0:u8; 10000]
  b = [1 + 1 + 1:u8; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [z + 1; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 25000]
  let b = [z + 1; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 5000]
  let b = [0:u8; 10000]
  b = [z + 1; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [0:u8; 10000]
  b = [z + 1; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [1:u8 + 1; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 25000]
  let b = [1:u8 + 1; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 5000]
  let b = [0:u8; 10000]
  b = [1:u8 + 1; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [0:u8; 10000]
  b = [1:u8 + 1; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 35000]
  let b = [300 as u8; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 25000]
  let b = [0:u8; 10000]
  b = [300 as u8; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 35000]
  let b = [0:u8; 10000]
  b = [300 as u8; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 35000]
  let b = [-1 as u8; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 25000]
  let b = [0:u8; 10000]
  b = [-1 as u8; 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 35000]
  let b = [0:u8; 10000]
  b = [-1 as u8; 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [min(1, 2); 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 25000]
  let b = [min(1, 2); 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here i32, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 5000]
  let b = [0:u8; 10000]
  b = [min(1, 2); 10000]
  return 0
}
```

```ents
def z = 0:u8
def w = 5
def y = 5 + 1
func g(k: u8) -> u8 => k
func f(n: u8, c: bool, v: [4]u8) -> u8 {
  let a = [0:u8; 15000]
  let b = [0:u8; 10000]
  b = [min(1, 2); 10000]
  return 0
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 10000 times, is 10000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

## A let holds its value

The type a `let` infers is held by value like one that is written: more than 65536 parts are refused where the pattern is.

```ents
func f(x: u8) -> u8 {
  let v = [x; 70000]
  return v[0]
}
```

```errors
type '[70000]u8' is too large: written out in full it has more than 65536 parts
```

```ents
func f(x: u8) -> u8 {
  let (a, b) = ([x; 70000], x)
  return b
}
```

```errors
type '([70000]u8, u8)' is too large: written out in full it has more than 65536 parts
```

```ents
func f(x: u8) -> u8 {
  let _ = [x; 70000]
  return x
}
```

```errors
type '[70000]u8' is too large: written out in full it has more than 65536 parts
```

```ents
func f(x: u8) -> u8 {
  let v = [[x; 300]; 300]
  return v[0][0]
}
```

```errors
type '[300][300]u8' is too large: written out in full it has more than 65536 parts
```

```ents
func f(x: u8) -> u8 {
  let v = ([x; 40000], [x; 40000])
  return v.0[0]
}
```

```errors
type '([40000]u8, [40000]u8)' is too large: written out in full it has more than 65536 parts
```

```ents
func f(x: u8) -> u8 {
  let v = [x; 65535]
  return v[0]
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here v: [65535]u8 is 65535) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func f(x: u8) -> u8 {
  let _ = [x; 60000]
  return x
}
test "t" { assert f(3) == 3 }
```

```ents
func f(x: u8) -> u8 {
  [x; 60000]
  return x
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 60000 times, is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

## A name that a def or a parameter has

A variable declared with a def's name is refused where it is declared, whatever declares it. The def's value stands for its name wherever the name is read, so there the name stays the def; where the name is assigned it is the variable, with the variable's type. A named result that has a parameter's name is the result from there on, and is not asked for a value. A pattern without a value is refused, and its names are variables all the same.

```ents
def k = 1
func f() -> i32 {
  let k: f32 = 2.5
  k = 3.5
  k += 1.0
  let y: f32 = k
  return 0
}
```

```errors
'k' is already declared in this scope (first declared at 1:5)
integer literal at f32: write 1.0
```

```ents
def k = 1
func g() -> i32 {
  let k: u32
  let z = k
  return k
}
```

```errors
'k' is already declared in this scope (first declared at 1:5)
```

```ents
def k = 1
func h() {
  for k in 3 { k = 1 }
}
```

```errors
'k' is already declared: a loop variable cannot reuse the name of a def (first declared at 1:5)
cannot assign to 'k': a loop variable is read-only: copy it into a let to change it
```

```ents
def k = 1
func p(k: i32) { k = 2 }
func q() -> (k: i32) { k = 2 }
```

```errors
'k' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
'k' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
```

```ents
def k = 1
func r() {
  let (k, m) = (1.5, 2)
  k = 2.5
  m = k
}
```

```errors
'k' is already declared in this scope (first declared at 1:5)
```

```ents
def k = 1
func t() {
  let k = true
  (k, k) = (false, true)
  k.x = 1
}
```

```errors
'k' is already declared in this scope (first declared at 1:5)
'k' is assigned by two parts of the pattern
no field 'x' on type bool
```

```ents
def k = 1
func p(k: f32) -> f32 => k
func q(k: (a: i32, b: i32)) -> i32 { k.a = 2 return k }
func r() -> (k: (i32, i32)) { k.0 = 1 }
```

```errors
'k' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
'k' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
'k' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
integer literal at f32: write 1.0
'k' may be unassigned here: assign the whole variable before writing a part
```

```ents
func f(a: i32) -> (a: f32) { a = 2.5 }
func g(a: i32) -> (a: f32) { }
func h(a: i32) -> (a: f32, b: i32) { b = 1 }
func i(a: i32) -> (a: f32, b: i32) { b = a }
```

```errors
result 'a' is already a parameter
result 'a' is already a parameter
result 'a' is already a parameter
result 'a' is already a parameter
cannot assign f32 to i32
```

```ents
func k(a: i32) -> (a: f32) { return a }
func l(a: i32) -> (a: f32) { let a = 1.5:f64 return 2.5 }
func m(a: i32) -> (a: f32) { for a in 3 { } }
```

```errors
result 'a' is already a parameter
result 'a' is already a parameter
result 'a' is already a parameter
'a' is already declared in this scope (first declared at 2:20): 'a' is a named result; assign it, a = …
'a' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 3:20)
```

```ents
func pair() {
  let (q, q): (u8, u32)
  q = 300
}
func pair2() -> u8 {
  let (q, r): (u8, u32)
  r = 5
  return q
}
func pair3() -> u32 {
  let (q, q) = (1:u8, 2:u32)
  q = 300
  return q
}
```

```errors
a declaration without a value needs one variable name
'q' is already declared in this scope (first declared at 2:8)
a declaration without a value needs one variable name
'q' is already declared in this scope (first declared at 11:8)
```

## The rules of numbers, over several registers

A global's value is constants in each of its parts. The errors of a module come in the order of its declarations, a type declared twice first. A function named as an operand is shown with its results. An index that is a refused constant says no more of the index. A part written before its variable is assigned is said in the order of the statements, once for a variable. A division by zero, a float that is not the `f32` exactly and an operand that is no bool are said at the part they are in. The branches of an `if` that do not agree are listed sorted. A chain of `elif`, a deferred call and an inline method call keep their order and their locals where the value is several registers.

```ents
type Size = (w: i32, h: i32)
func one() -> i32 => 1
global a: Size = (1, one(), 3)
global b: Size = (1:i32, 2:i32 + one())
global d: Size = (1, 2.5)
```

```errors
cannot assign (int(1), i32, int(3)) to Size
global initializer must be a compile-time constant
global initializer must be a compile-time constant
cannot assign float(2.5) to i32
```

```ents
type Size = (w: i32, h: i32)
func one() -> i32 => 1
global f: (i32, i32) = (w: 1, h: one())
global g: u8 = (1:i32, 2:i32)
global h: Size = 7:i64 + 1
```

```errors
field 'w' not found in (i32, i32), whose fields have no names: give the values by position
field 'h' not found in (i32, i32), whose fields have no names: give the values by position
global initializer must be a compile-time constant
cannot assign (i32, i32) to u8
cannot assign i64 to Size
```

```ents
def k = 1 + true
type A = (x: Nope)
func g(a: Nope2) -> i32 => 1
global q: u8 = 300
type A = (y: i32)
def k = 2
type B = Nope3
func g() => 1
global q = 1
```

```errors
'A' is already declared (first declared at 2:6)
unknown type 'Nope'
unknown type 'Nope3'
'+' cannot be applied to bool: cast it to an integer first
unknown type 'Nope2'
cannot assign int(300) to u8
'k' is already declared
'g' is already declared (first declared at 3:6)
'q' is already declared
cannot assign int(1) to ()
```

```ents
type P = (x: i32, y: i32)
func two(a: u8) -> (x: i32, y: i32) => (1, 2)
func pt(a: u8) -> P => (1, 2)
func tup(a: u8, b: P) -> (i32, f32) => (1, 2.5)
func arr() -> [2]u8 => [1, 2]
func f(x: i16) -> i16 {
  let a = x + two
  let b = pt * x
  let c = x - tup
  let d = arr + arr
  return a
}
```

```errors
'+' cannot be applied to i16 and func(a: u8) -> (x: i32, y: i32): 'two' is a function, which has no run-time value yet
'*' cannot be applied to func(a: u8) -> P and i16: 'pt' is a function, which has no run-time value yet
'-' cannot be applied to i16 and func(a: u8, b: P) -> (i32, f32): 'tup' is a function, which has no run-time value yet
'+' cannot be applied to func() -> [2]u8 and func() -> [2]u8: 'arr' is a function, which has no run-time value yet
```

```ents
func f(a: [4]u8, c: bool) -> u8 {
  let x = a[300:u8]
  let y = a[(1:u8 + c)]
  let z = a[1:u8 << 9]
  let w = a[-(c)]
  let (p, q) = (1, 300:u8)
  let s = (1, 300:u8).1
  let t = (a: 1, b: 300:u8).b + 1
  return x
}
```

```errors
cannot assign int(300) to u8
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
'+' cannot be applied to bool: cast it to an integer first
shift count 9 is not below the width of u8, 8 bits
'-' needs a number, not bool
cannot assign int(300) to u8
cannot assign int(300) to u8
cannot assign int(300) to u8
```

```ents
type P = (x: i32, y: i32)
func f() -> i32 {
  let count: u32
  let p: P
  let q: P
  p.x = 1
  count += 1
  q.y = 2
  p.y = 3
  return p.x + q.x
}
```

```errors
'p' may be unassigned here: assign the whole variable before writing a part
'count' may be unassigned here: assign it on every path before reading it
'q' may be unassigned here: assign the whole variable before writing a part
```

```ents
def k = 1
func q() -> (k: i32, m: i32) {
  k = 2
  m = k
}
func r(m: i32) -> (k: i32, m: f32) {
  k = 2
  m = 1.5
}
```

```errors
'k' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
'k' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
result 'm' is already a parameter
```

```ents
func f() -> i32 {
  let p = (1 / 0, 2)
  return p.1
}
func g(c: bool) -> i32 {
  let p: (i32, i32)
  if c { p = (1, 2 % 0) } else { p = (3, 4) }
  return p.0
}
func h() -> (i32, i32) {
  return (1 / 0, 2)
}
```

```errors
integer '/' by zero: it always traps
integer '%' by zero: it always traps
integer '/' by zero: it always traps
```

```ents
func f(a: i32, b: i32) -> i32 {
  (a, b) = (1 / 0, 2)
  return a
}
func g(x: f64) -> i32 {
  let p = (1.0e40 to i32, 2)
  return p.1
}
func h() -> i32 {
  let q: [2]i32 = [1 / 0, 2]
  let r = q[0]
  return r
}
```

```errors
integer '/' by zero: it always traps
1e+40 is out of the range of i32
integer '/' by zero: it always traps
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) -> i32 {
  let v = if c { (1, 2) } elif d { (1.5, 2) } else { p }
  let w = if c { if d { p } else { (1, 2, 3) } } else { [1, 2] }
  let u = if c { p } else { if d { 1 } else { 2.5 } }
  return 0
}
```

```errors
cannot assign float(1.5) to i32
branches have different types: (int(1), int(2), int(3)), P and [2]int(1|2): give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: P, float(2.5) and int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
inline func mk(a: i32) -> (i32, i32) {
  let t = a * 2
  return (t, a)
}
export func f(c: i32) -> i32 {
  let p: (i32, i32) = if c == 0 { mk(1) } elif c == 1 { mk(2) } elif c == 2 { mk(3) } else { mk(4) }
  return p.0 + p.1
}
test "chain" {
  assert f(0) == 3
  assert f(1) == 6
  assert f(2) == 9
  assert f(3) == 12
}
```

```ents
type P = (x: i32, y: i32)
global seen: i32 = 0
inline func note(p: P) {
  let s = p.x + p.y
  seen += s
}
export func f(c: bool) -> i32 {
  let p: P = (1, 2)
  defer note(p)
  defer note((3, 4))
  if c { return seen }
  p.x = 10
  return seen + 1
}
test "defers" {
  assert f(true) == 0
  assert seen == 10
  assert f(false) == 11
  assert seen == 29
}
```

```ents
type P = (x: i32, y: i32)
inline func sum(p: P) -> i32 {
  let s = p.x + p.y
  return s
}
inline func twice(p: P) -> P {
  let d = p.x * 2
  return (d, p.y * 2)
}
export func f(a: i32) -> i32 {
  let p: P = (a, 2)
  let q = p.twice().twice()
  return q.sum() + p.sum() + p.twice().sum()
}
test "methods" {
  assert f(1) == 4 + 8 + 3 + 6
}
```

```ents
func f() -> f32 {
  let p: (f32, f64) = (0.1 + 0.2, 0.1 + 0.2)
  let a: [2]f32 = [16777217.0, 0.1]
  let q: (x: f32, y: f32) = (y: 1.0e40, x: 0.5 + 0.25)
  return p.0
}
global g: (f32, f32) = (0.1 + 0.2, 1.0)
```

```errors
cannot assign float(0.30000000000000004) to f32: not exactly representable
cannot assign float(0.30000000000000004) to f32: not exactly representable
cannot assign float(1e+40) to f32
```

```ents
type P = (x: i32, y: i32)
func f(p: P, a: [2]u8, c: bool) -> bool {
  let v = p && c
  let w = c || a
  let u = !p
  let t = if p { 1 } else { 2 }
  while a { }
  return v
}
```

```errors
operand of '&&' must be bool, not P
operand of '||' must be bool, not [2]u8
operand of '!' must be bool, not P
condition must be bool, not P
condition must be bool, not [2]u8
```

```ents
global g: (i32, i32) = (h, 1)
global h = 2
global i: (i32, i32) = (k(), 1)
func k() -> i32 => 1
global j: [2]i32 = [l, l]
def l = 3
```

```errors
unknown identifier 'h'
unknown identifier 'k' — did you mean 'g'?
unknown identifier 'l' — did you mean 'g'?
unknown identifier 'l' — did you mean 'g'?
```

```ents
global g: (u8, u8) = (300, 1)
global i: (x: u8, y: f32) = (y: 1, x: -1)
def d = (300:u8, 1).0
```

```errors
cannot assign int(300) to u8
integer literal at f32: write 1.0
cannot assign int(-1) to u8
cannot assign int(300) to u8
```

```ents
func f(a: i32) -> f32 {
  let p: (f32, f32) = (1 % 2.5, 1.0)
  let q: (f32, i32) = (a << 1.5, 2 | 1.5)
  let r = (1.5 & 2, 3)
  return p.0
}
```

```errors
'%' needs integer operands, not float(2.5)
'<<' needs integer operands, not float(1.5)
'|' needs integer operands, not float(1.5)
'&' needs integer operands, not float(1.5)
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  (if c { 1 } else { 2 })
  (if c { (1, 2) } else { (3, 4) })
  if c { (1, 2) } else { (3, 4) }
  return 0
}
```

```ents
type P = (x: u8, y: u8)
func f(p: P) -> u8 {
  let a = p.x as u8
  let b = (p.x, p.y) as P
  let c: i8 = -128
  let d = (c / -1, c)
  return d.0 as u8 + a
}
test "narrow" {
  assert f((1, 2)) == 129
}
```

```errors
cannot cast (u8, u8) to P
```

```ents
type P = (x: i32, y: i32)
export func f(n: i32) -> i32 {
  let p: P = (0, 0)
  for i in 10 {
    p.x += 1
    break when p.x > n
    p.y += p.x
  }
  loop {
    p.y -= 1
    break when p.y < 0
  }
  return p.x + p.y
}
test "break" {
  assert f(3) == 4 - 1
}
```

## Branches of branches

An `if` that is the value of a branch of another, in parentheses or not, is no set of its own: its branches are branches of the outer one, all of them are held to one type, and what does not agree is said once, at the first, with every branch listed. An `if` that is a value anywhere else is held to a type by itself.

```ents
func f(c: bool, d: bool) { let u = if c { true } else { if d { 1 } else { 2.5 } } }
```

```errors
branches have different types: bool, float(2.5) and int(1) (cast one explicitly)
```

```ents
func f(c: bool, d: bool) { let u = if c { 3 } else { if d { 1 } else { 2.5 } } }
```

```errors
integer and float literals do not mix: write 3.0
```

```ents
func f(c: bool, d: bool) { let u = if c { 3.5 } else { if d { 1 } else { 2.5 } } }
```

```errors
integer and float literals do not mix: write 1.0
```

```ents
func f(c: bool, d: bool, x: u8) { let u = if c { x } else { if d { 1 } else { 2.5 } } }
```

```errors
float literal 2.5 meets u8: write x to f64
```

```ents
func f(c: bool, d: bool, x: u8) { let u = if c { if d { 1 } else { true } } else { x } }
```

```errors
branches have different types: bool, int(1) and u8 (cast one explicitly)
```

```ents
func f(c: bool, d: bool, x: u8) { let u = if c { if d { 1 } else { true } } else { false } }
```

```errors
branches have different types: bool and int(1) (cast one explicitly)
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { p } else { if d { 1 } else { 2.5 } } }
```

```errors
branches have different types: P, float(2.5) and int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { if d { 1 } else { 2.5 } } else { p } }
```

```errors
branches have different types: P, float(2.5) and int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { if d { p } else { (1, 2, 3) } } else { p } }
```

```errors
branches have different types: (int(1), int(2), int(3)) and P: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { if d { p } else { (1, 2, 3) } } else { 1 } }
```

```errors
branches have different types: (int(1), int(2), int(3)), P and int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if d { p } else { (1, 2, 3) } }
```

```errors
branches have different types: (int(1), int(2), int(3)) and P: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u: P = if c { if d { p } else { (1, 2, 3) } } else { p } }
```

```errors
branches have different types: (int(1), int(2), int(3)) and P: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { if d { (1, 2) } else { (1.5, 2) } } else { p } }
```

```errors
cannot assign float(1.5) to i32
```

```ents
func f(c: bool, d: bool) { let u = if c { if d { 1 } else { 2.5 } } else { if d { true } else { 3 } } }
```

```errors
branches have different types: bool, float(2.5), int(1) and int(3) (cast one explicitly)
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = (if c { if d { p } else { (1, 2, 3) } } else { p }, 1) }
```

```errors
branches have different types: (int(1), int(2), int(3)) and P: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) -> P { return if c { if d { p } else { (1, 2, 3) } } else { [1] } }
```

```errors
branches have different types: (int(1), int(2), int(3)), P and [1]int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { let z = if d { p } else { (1, 2, 3) }
 z } else { p } }
```

```errors
branches have different types: (int(1), int(2), int(3)) and P: give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { (if d { p } else { (1, 2, 3) }) } else { [1] } }
```

```errors
branches have different types: (int(1), int(2), int(3)), P and [1]int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, d: bool, p: P) { let u = if c { (if d { p } else { (1, 2, 3) }).x } else { 1 } }
```

```errors
branches have different types: (int(1), int(2), int(3)) and P: give the value its type, as in let v: T = ..., and each branch is checked against T
```

## A length is a constant

The length of an array type is a number known where the program is compiled. A global, a function and a call are none, and the type says so once, whatever else is wrong with what is called; a type of the module between the brackets is no brand to index a table by. In a type declaration and in a signature, a name that nothing declares is said with no other name offered. A parameter list is counted once every type of the signature is resolved, and each named result is held by itself.

```ents
global n = sizeof(T)
type T = [n]u8
func f() -> u32 => n
```

```errors
array length must be a compile-time constant
```

```ents
global n = sizeof(T)
type T = [n]u8
```

```errors
array length must be a compile-time constant
```

```ents
global n: u32 = 2
type T = [n]u8
func f() -> u32 => n
```

```errors
array length must be a compile-time constant
```

```ents
def n = sizeof(T)
type T = [n]u8
func f() -> u32 => n
```

```errors
sizeof: cannot compute size of dynamically sized type
```

```ents
func h(a: [1001]u8, b: bool) -> u8 => b
```

```errors
the parameters are 1002 registers, more than the 1000 a wasm function takes — pass a large value by pointer
cannot assign bool to u8
```

```ents
func h(a: [1001]u8) -> [1.0e-60]u8 => a
```

```errors
array length must be an integer: it is float(1e-60)
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
```

```ents
type A = (a: f32, b: [a()]u8)
func f() -> u32 => 1
```

```errors
unknown identifier 'a'
```

```ents
type B = [sizeof(A)]u8
```

```errors
unknown type 'A'
```

```ents
func f(n: u32) -> u32 {
  let x: [nn]u8 = 1
  return 1
}
```

```errors
unknown identifier 'nn' — did you mean 'n'?
```

```ents
func f(n: u32) -> u32 {
  let x: [sizeof(A)]u8 = 1
  return 1
}
```

```errors
unknown type 'A'
```

```ents
global g: [gg]u8 = [1]
```

```errors
unknown identifier 'gg'
```

```ents
func f(n: u32) -> [nn]u8 => 1
```

```errors
unknown identifier 'nn'
```

```ents
type B = [sizeof(A)]u8
type Aa = u8
```

```errors
unknown type 'A'
```

```ents
func f() -> (x: [4294967295]u8, y: [1]u8) => a
```

```errors
type '[4294967295]u8' is too large: written out in full it has more than 65536 parts
unknown identifier 'a' — did you mean 'f'?
```

```ents
type T = (x: [70000]u8, y: [1]u8)
```

```ents
type T = (x: [40000]u8, y: [40000]u8)
```

```ents
type T = [2][70000]u8
```

```ents
type T = [70000][2]u8
```

```ents
def k = 300:u8
type T = [k]u8
```

```errors
cannot assign int(300) to u8
```

```ents
def k = nope
type T = [k]u8
```

```errors
unknown identifier 'nope'
```

```ents
global g: Nope = 1
type T = [g]u8
```

```errors
array length must be a compile-time constant
unknown type 'Nope'
```

```ents
func f(a: Nope) -> u32 => 1
type T = [f(1)]u8
```

```errors
array length must be a compile-time constant
unknown type 'Nope'
```

```ents
type T = [f()]u8
func f() -> u32 => 1
```

```errors
array length must be a compile-time constant
```

```ents
type T = [f]u8
func f() -> u32 => 1
```

```errors
array length must be a compile-time constant
```

```ents
type T = [T]u8
```

```errors
[T]u8 is no type: T is no brand: a table is indexed by one, type T = brand u32
```

```ents
type T = [u8]u8
```

```errors
'u8' is a type; a type can only be passed for a comptime parameter
```

```ents
type T = [1 + nope]u8
```

```errors
unknown identifier 'nope'
```

```ents
type T = [min(1, 2)]u8
```

```ents
type T = [f() + 1]u8
func f() -> u32 => 1
```

```errors
array length must be a compile-time constant
```

```ents
func f() -> u32 => 1
func g() -> u32 {
  let x: [f()]u8 = [1]
  let y = [1; f()]
  return 1
}
```

```errors
array length must be a compile-time constant
repeat count must be a compile-time integer
```

```ents
global g = 2
func h() -> u32 {
  let y = [1; g]
  let z = [1; h()]
  return 1
}
```

```errors
repeat count must be a compile-time integer
repeat count must be a compile-time integer
```

```ents
type T = [k]u8
def k = true
```

```errors
array length must be an integer: it is bool
```

```ents
type T = [1 == 1]u8
```

```errors
array length must be a compile-time constant
```

```ents
global n = 2
type T = [n + 1]u8
func f(t: T) -> u32 => 1
```

```errors
array length must be a compile-time constant
```

```ents
type T = [if true { 1 } else { 2 }]u8
```

```errors
array length must be a compile-time constant
```

```ents
func h() -> u8 => 1
func f() -> u32 {
  let h = [1; h()]
  let b: [h()]u8 = 1
  return 1
}
```

```errors
repeat count must be a compile-time integer
array length must be a compile-time constant
```

```ents
func f() -> u32 {
  let h = [1; 2]
  let b: [h()]u8 = 1
  let c: [h]u8 = 1
  let d: [h.len]u8 = 1
  return 1
}
```

```errors
cannot call non-function type: [2]i32
array length must be a compile-time constant
cannot assign int(1) to [2]u8
```

## Names that are refused, and what follows

A function with a type's name is refused at its name and leaves the name to the type; a call of a nested one says nothing more. A pattern by name says a name it may not have where the pattern starts. A function that has a global's name still exports its name twice. A part of a function is no place to assign to, and says so as where a function is read. A nested function assigns a variable of the function around it that was refused a def's name. Nothing is asked of the arguments of a function that is unknown. A def whose value names something (a builtin it calls, a def that does) is not written out where it is named, so a variable that was refused its name is what the name reads; a named result is asked for a value by its name, which a variable declared with the name gives where it is assigned.

```ents
type P = (x: u32)
func P() -> u32 => 1
```

```errors
a function's name starts with a lower-case letter: 'P' is a type's name (a generic type is declared as func P(comptime T: type) -> type => ...)
```

```ents
type P = (x: u32)
func P(a: u32) -> Count => 1
```

```errors
a function's name starts with a lower-case letter: 'P' is a type's name (a generic type is declared as func P(comptime T: type) -> type => ...)
unknown type 'Count'
```

```ents
func P(a: u32) -> u32 => 1
```

```errors
a function's name starts with a lower-case letter: 'P' is a type's name (a generic type is declared as func P(comptime T: type) -> type => ...)
```

```ents
func P() -> u32 => 1
type P = (x: u32)
```

```errors
a function's name starts with a lower-case letter: 'P' is a type's name (a generic type is declared as func P(comptime T: type) -> type => ...)
```

```ents
func f() -> u32 {
  func P() -> u32 => 1
  return P()
}
```

```errors
a function's name starts with a lower-case letter: 'P' is a type's name (a generic type is declared as func P(comptime T: type) -> type => ...)
```

```ents
def z = 2.5
global z = 1
func f() -> u8 => z
```

```errors
'z' is already declared
cannot assign float(2.5) to u8
```

```ents
func f(p: (x: u8, y: u8)) -> u8 {
  let y = 1
  let (x:, y:) = p
  return 1
}
```

```errors
'y' is already declared in this scope (first declared at 2:7)
```

```ents
func f(p: (x: u8, y: u8)) -> u8 {
  let y = 1
  let (x: a, y: y) = p
  return 1
}
```

```errors
'y' is already declared in this scope (first declared at 2:7)
```

```ents
func f(p: (x: u8, y: u8), x: u8) -> u8 {
  let (x:, y:) = p
  return 1
}
```

```errors
'x' is already declared in this scope (first declared at 1:27)
```

```ents
func f(p: (x: u8, y: u8)) -> u8 {
  let y = 1
  let (x, y) = p
  return 1
}
```

```errors
'y' is already declared in this scope (first declared at 2:7)
```

```ents
export global g: i32 = 1
export func g() -> i32 => 1
```

```errors
'g' is already declared
export name 'g' is used twice: give one an explicit name, as in export "g_2" func g(...)
```

```ents
export func g() -> i32 => 1
export global g: i32 = 1
```

```errors
'g' is already declared
export name 'g' is used twice: give one an explicit name, as in export "g_2" global g
```

```ents
export global g: i32 = 1
export global g: i32 = 1
```

```errors
'g' is already declared
export name 'g' is used twice: give one an explicit name, as in export "g_2" global g
```

```ents
export func g() -> i32 => 1
export func g() -> i32 => 1
```

```errors
'g' is already declared (first declared at 1:13)
```

```ents
func f() -> i32 {
  f.y += 1
  return 1
}
```

```errors
'f' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func f() -> i32 {
  f.y = 1
  return 1
}
```

```errors
'f' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func f() -> i32 {
  f[0] = 1
  return 1
}
```

```errors
'f' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func f() -> i32 {
  f += 1
  return 1
}
```

```errors
cannot assign to 'f': it is not a variable
```

```ents
def y = 5
func a() -> u32 {
  let y = 2
  func g() -> u32 {
    y = 3
    return y
  }
  return g()
}
```

```errors
'y' is already declared in this scope (first declared at 1:5)
```

```ents
def y = 5
func a() -> u32 {
  let y = 2
  func g() -> u32 {
    y += 3
    return 1
  }
  return g()
}
```

```errors
'y' is already declared in this scope (first declared at 1:5)
```

```ents
def d = g(u32)
func g() -> u32 => 1
```

```errors
unknown identifier 'g'
```

```ents
func f() -> u32 => nope(u32, zz)
```

```errors
unknown identifier 'nope'
```

```ents
func f() -> u32 => nope(zz, 1 + true)
```

```errors
unknown identifier 'nope'
```

```ents
func f() -> u32 {
  func P() -> u32 => 1
  let x = P()
  return x
}
```

```errors
a function's name starts with a lower-case letter: 'P' is a type's name (a generic type is declared as func P(comptime T: type) -> type => ...)
```

```ents
func f() -> u32 {
  let x = P()
  return x
}
```

```errors
unknown identifier 'P'
```

```ents
func f() -> u32 {
  if true { func P() -> u32 => 1 }
  let x = P()
  return x
}
```

```errors
a function's name starts with a lower-case letter: 'P' is a type's name (a generic type is declared as func P(comptime T: type) -> type => ...)
'P' is seen only in the block it is declared in
```

```ents
func f(c: bool) -> (total: u32) {
  if c { let total = 1 }
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
'total' may be unassigned here: assign it on every path before returning
```

```ents
func f(c: bool) -> (total: u32) {
  let total: u32
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
'total' may be unassigned here: assign it on every path before returning
```

```ents
func f(c: bool) -> (total: u32) {
  let total: f32 = 1.5
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32) {
  let total: u32
  if c { total = 1 }
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
'total' may be unassigned here: assign it on every path before returning
```

```ents
func f(c: bool) -> (total: u32, n: u8) {
  let (total, m) = (1.5, 2)
  n = 1
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32) {
  for total in 3 { total = 1 }
  total = 2
}
```

```errors
'total' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 1:21)
cannot assign to 'total': a loop variable is read-only: copy it into a let to change it
```

```ents
func f(c: bool) -> (total: u32) {
  if c { let total = 1.5
    total = 2.5 }
  total = 2
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32) {
  func total() -> u32 => 1
}
```

```errors
'total' is already declared: a nested function cannot reuse the name of a variable in scope (first declared at 1:21)
'total' may be unassigned here: assign it on every path before returning
```

```ents
def k = 1
func f(a: u8, k: f32) -> f32 => k + 1.5
func g(a: u8, j: f32) -> f32 => j + 1.5
def j = 1
func h(a: u8) -> f32 { let j: f32 = 2.5
  let k: f32 = 2.5
  return j + k }
```

```errors
'k' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
'j' is already declared: a parameter cannot reuse the name of a def (first declared at 4:5)
integer and float literals do not mix: write 1.0
integer and float literals do not mix: write 1.0
'j' is already declared in this scope (first declared at 4:5)
'k' is already declared in this scope (first declared at 1:5)
integer literal at f32: write the literals it is made of as floats
```

```ents
func h(a: u8) -> f32 { for j in 3 { let x: u8 = j }
  return 1.5 }
def j = 1.5
```

```errors
'j' is already declared: a loop variable cannot reuse the name of a def (first declared at 3:5)
cannot assign float(1.5) to u8
```

```ents
func h(a: u8) -> (j: f32) { j = 2.5
  let x: f64 = j }
def j = 1
```

```errors
'j' is already declared: a named result cannot reuse the name of a def (first declared at 3:5)
integer literal at f64: write 1.0
```

```ents
def z = 0
func f(z: u32) -> (r: u32) {
  let x = a
}
```

```errors
'z' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
unknown identifier 'a' — did you mean 'z'?
'r' may be unassigned here: assign it on every path before returning
```

```ents
func f(z: u32) -> (r: u32) {
  let x = a
}
def z = 0
```

```errors
'z' is already declared: a parameter cannot reuse the name of a def (first declared at 4:5)
unknown identifier 'a' — did you mean 'z'?
'r' may be unassigned here: assign it on every path before returning
```

```ents
def zz = 0
func f() -> (r: u32) {
  let zz = 1
  let (rr, zy) = (1, 2)
  for zx in 3 { let x = zw }
  r = 1
}
```

```errors
'zz' is already declared in this scope (first declared at 1:5)
unknown identifier 'zw' — did you mean 'zx'?
```

```ents
func f() -> (total: u32) {
  total = 1
  for total in 3 { }
}
```

```errors
'total' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 1:14)
```

```ents
func f() -> (total: u32) {
  do { let total = 1 }
}
```

```errors
'total' is already declared in this scope (first declared at 1:14): 'total' is a named result; assign it, total = …
```

```ents
func f() -> (total: u32) {
  let total: u32
  total = 1
}
```

```errors
'total' is already declared in this scope (first declared at 1:14): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32) {
  if c { let total = 1 } else { let total = 2 }
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32) {
  let total: u32
  let total = 2
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32) {
  total = 1
  do { let total: u32 }
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32, n: u8) {
  n = 1
  let total: f32 = 1.5
  return when c
  total = 2.5
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
```

```ents
func f(c: bool) -> (total: u32) {
  let total: u32
  return when c
  total = 2
}
```

```errors
'total' is already declared in this scope (first declared at 1:21): 'total' is a named result; assign it, total = …
'total' may be unassigned here: assign it on every path before returning
```

```ents
func f(c: bool) -> (total: u32) {
  for total in 3 { return }
  total = 2
}
```

```errors
'total' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 1:21)
'total' may be unassigned here: assign it on every path before returning
```

```ents
func f(c: bool) -> (total: u32) {
  func total() -> u32 => 1
  total = 2
}
```

```errors
'total' is already declared: a nested function cannot reuse the name of a variable in scope (first declared at 1:21)
```

```ents
func f(total: u8) -> (total: u32) {
  let total: f32
}
```

```errors
result 'total' is already a parameter
'total' is already declared in this scope (first declared at 1:23): 'total' is a named result; assign it, total = …
```

```ents
func f(a: u8, b: f32) -> u64 => b + a
def b = abs(-2)
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = abs(-2)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
func f(a: u8, b: f32) -> u64 => b + a
def b = 1 + 2
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
```

```ents
def b = 1 + 2
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
func f(a: u8, b: f32) -> u64 => b + a
def b = 2
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
```

```ents
def b = 2
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
func f(a: u8, b: f32) -> u64 => b + a
def b = 2:u8
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
```

```ents
func f(a: u8, b: f32) -> u64 => b + a
def b = -2
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
cannot assign int(-2) to u8
```

```ents
func f(a: u8) -> u64 { let b: f32 = 1.5
  return b + a }
def b = abs(-2)
```

```errors
'b' is already declared in this scope (first declared at 3:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = abs(-2)
func f(a: u8) -> u64 { let b: f32 = 1.5
  return b + a }
```

```errors
'b' is already declared in this scope (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = min(1, 2)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def c = 2
def b = c
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
```

```ents
def b = (2)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
def b = true
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
'+' cannot be applied to bool: cast it to an integer first
```

```ents
def b = sizeof(u8)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
def b = 2 as u8
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
def b = (abs(-2))
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = 1 + abs(-2)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = -abs(2)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = max(1, 2):u8
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = 'a'
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
def b = sqrt(4.0)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
def value must be a compile-time constant
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = abs(-2:i32)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = floor(2.5)
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
def value must be a compile-time constant
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
def c = abs(-2)
def b = c
func f(a: u8, b: f32) -> u64 => b + a
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
an integer never becomes a float implicitly: write a to f32
```

```ents
func f(a: u8, b: f32) -> f32 => b + a
```

```errors
an integer never becomes a float implicitly: write a to f32
```

```ents
def b = abs(-2)
func f(a: u8, b: f32) -> f32 { b = 1.5
  b += 1
  let c: u8 = b
  return b }
```

```errors
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
integer literal at f32: write 1.0
cannot assign f32 to u8
```

```ents
def b = abs(-2)
func f(a: u8) -> u32 { for b in 3 { let c: f32 = b }
  return b }
```

```errors
'b' is already declared: a loop variable cannot reuse the name of a def (first declared at 1:5)
an integer never becomes a float implicitly: write b to f32
cannot assign int(-2) to u32
```

```ents
def b = abs(-2)
func f(a: u8) -> (b: f32) { b = 1.5
  let c: u8 = b }
```

```errors
'b' is already declared: a named result cannot reuse the name of a def (first declared at 1:5)
cannot assign f32 to u8
```

```ents
def b = abs(-2)
func f(a: u8) -> f32 { let (b, c) = (1.5, 2)
  let d: u8 = b
  return 1.5 }
```

```errors
'b' is already declared in this scope (first declared at 1:5)
cannot assign f64 to u8
```

## Operands, indexes and literals in a message

A method call on a receiver that is refused says nothing more. A cast that is refused writes its operand as an operand: a name, a number and what is in parentheses as they are, anything else in parentheses; a def's name is written as its value is. A literal in an array says how the element it meets is written. An index of what has no elements is looked at first, and where it is no index at all, nothing else is said. A literal that a struct type takes by position has the type's field names, and a field given twice is said with the type that has the field. A global's value that is refused literals alone is not asked to be a constant too.

```ents
inline func twice(a: u32) -> u32 => a
func f() -> u32 => h(n).twice()
func h() -> [3]u8 => [1, 2, 3]
```

```errors
'h' expected 0 arguments, got 1
```

```ents
func twice(a: u32) -> u32 => a
func f() -> u32 => twice(h(1))
func h() -> [3]u8 => [1, 2, 3]
```

```errors
'h' expected 0 arguments, got 1
argument 1: cannot assign [3]u8 to u32
```

```ents
func twice(a: u32) -> u32 => a
func f() -> u32 => h(1).twice()
func h() -> [3]u8 => [1, 2, 3]
```

```errors
'h' expected 0 arguments, got 1
```

```ents
type Vec2 = (x: i8, y: f32)
func scale(v: Vec2, k: f32) -> Vec2 => v
func f() -> bool {
  let v = Vec2().scale(2.0)
  return v.x == 8.0
}
```

```errors
Vec2 expects 2 fields, got 0: no value for x and y
```

```ents
type Vec2 = (x: i8, y: f32)
func scale(v: Vec2, k: f32) -> Vec2 => v
func f() -> bool {
  let v = scale(Vec2(), 2.0)
  return v.x == 8.0
}
```

```errors
Vec2 expects 2 fields, got 0: no value for x and y
float literal 8.0 meets i8: write v.x to f64
```

```ents
type Vec2 = (x: i8, y: f32)
func scale(v: Vec2, k: f32) -> Vec2 => v
func f() -> bool {
  let v = Vec2()
  return v.x == 8.0
}
```

```errors
Vec2 expects 2 fields, got 0: no value for x and y
float literal 8.0 meets i8: write v.x to f64
```

```ents
func twice(a: u32) -> u32 => a
func f() -> bool => (1:u8 + 2.5).twice()
```

```errors
float literal 2.5 meets u8: write (1:u8) to f64
```

```ents
func twice(a: u32) -> u32 => a
func f() -> bool => twice(1:u8 + 2.5)
```

```errors
float literal 2.5 meets u8: write (1:u8) to f64
cannot assign u32 to bool
```

```ents
func twice(a: u32) -> u32 => a
func g(a: u32) -> u64 => a
func f() -> bool => g().twice()
```

```errors
'g' expected 1 argument, got 0
```

```ents
func a(a: (u32, u32)) -> u8 => a.5
```

```errors
invalid tuple index
```

```ents
func a(a: (x: u32, y: u32)) -> u8 => a.z
```

```errors
no field 'z' on type (x: u32, y: u32)
```

```ents
func f4() -> u32 {
  if 1 { } to f32
}
```

```errors
condition must be bool, not int(1)
cannot cast () to f32
a block body returns with 'return x'; for a single expression write '=> x'
```

```ents
func f() -> bool => 1 as bool
```

```errors
cannot cast i32 to bool: compare it instead (1 != 0)
```

```ents
func f(a: (x: u8)) -> bool => a.x as bool
```

```errors
cannot cast u8 to bool: compare it instead (a.x != 0)
```

```ents
func f(a: [2]u8) -> bool => a[1] as bool
```

```errors
cannot cast u8 to bool: compare it instead ((a[1]) != 0)
```

```ents
func g() -> u8 => 1
func f() -> bool => g() as bool
```

```errors
cannot cast u8 to bool: compare it instead ((g()) != 0)
```

```ents
def z = 2
func f() -> bool => z as bool
```

```errors
cannot cast i32 to bool: compare it instead (z != 0)
```

```ents
func f() -> bool => 1.5 as bool
```

```errors
cannot cast f64 to bool: compare it instead (1.5 != 0.0)
```

```ents
func f(a: u8) -> bool => !a as bool
```

```errors
cannot cast u8 to bool: compare it instead (a != 0)
```

```ents
func f(a: [3]u8) -> bool => a.len as bool
```

```errors
cannot cast u32 to bool: compare it instead (a.len != 0)
```

```ents
func f(a: u8) -> bool => (a to u16) as bool
```

```errors
cannot cast u16 to bool: compare it instead ((a to u16) != 0)
```

```ents
func f(a: u8) -> bool => abs(1) as bool
```

```errors
cannot cast i32 to bool: compare it instead ((abs(1)) != 0)
```

```ents
func f() -> f64 => sizeof(u32) + 1.5
```

```errors
float literal 1.5 meets u32: write sizeof(u32) to f64
```

```ents
def z = 0:u8
func f() -> f64 => z + 1.5
```

```errors
float literal 1.5 meets u8: write (z) to f64
```

```ents
func f(a: [3]u8) -> f64 => a.len + 1.5
```

```errors
float literal 1.5 meets u32: write a.len to f64
```

```ents
func g() -> u8 => 1
func f() -> f64 => g() + 1.5
```

```errors
float literal 1.5 meets u8: write g() to f64
```

```ents
func f() -> f64 => 1:u8 + 1.5
```

```errors
float literal 1.5 meets u8: write (1:u8) to f64
```

```ents
func f() -> f64 => abs(1:i8) + 1.5
```

```errors
float literal 1.5 meets i8: write abs(1:i8) to f64
```

```ents
func f(a: u8) -> f64 => (a) + 1.5
```

```errors
float literal 1.5 meets u8: write (a) to f64
```

```ents
func f(a: u8) -> f64 => -a + 1.5
```

```errors
float literal 1.5 meets u8: write (-a) to f64
```

```ents
func f() -> u32 => [1:u32, 0.0][1]
```

```errors
float literal 0.0 meets u32: write (1:u32) to f64
```

```ents
func f(a: u8) { let v = [a, 0.0] }
```

```errors
float literal 0.0 meets u8: write a to f64
```

```ents
func f(a: u32) { let v = [a, 1.0e-60, -0.0, 2.50] }
```

```errors
float literal 1.0e-60 meets u32: write a to f64
```

```ents
func f(a: u32) { let v = if true { a } else { 1.0e-60 } }
```

```errors
float literal 1.0e-60 meets u32: write a to f64
```

```ents
func f(a: (x: u8)) { let v = [a.x, 0.5] }
```

```errors
float literal 0.5 meets u8: write a.x to f64
```

```ents
func f(a: u8) { let v = [0.5, a + 1] }
```

```errors
float literal 0.5 meets u8: write (a + 1) to f64
```

```ents
func f(a: u8, b: f32) { let v = [b, a + 1, sizeof(u32)] }
```

```errors
an integer never becomes a float implicitly: write (a + 1) to f32
```

```ents
func f(a: u8) { let v = (a, 0.0) }
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: [1]P = [(a, b), (b, a)]
  return 1
}
```

```errors
cannot assign [2](x: f64, y: f64) to [1]P
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: P = (a, b, a)
  return 1
}
```

```errors
cannot assign (f64, f64, f64) to P
```

```ents
type P = (x: i32, y: i32)
func f(a: f64, b: f64) -> i32 {
  let p: [2]P = [(a, b)]
  let q: [2](P, P) = [((a, b), (a, b))]
  let r: [2](x: i32, y: i32) = [(1, 2)]
  let s: [2](x: i32, y: i32) = [(y: 1, x: 2)]
  let t: [2][1]P = [[(1, 2)]]
  return 1
}
```

```errors
cannot assign [1](x: f64, y: f64) to [2]P
cannot assign [1]((x: f64, y: f64), (x: f64, y: f64)) to [2](P, P)
cannot assign [1](x: int(1), y: int(2)) to [2](x: i32, y: i32)
cannot assign [1](x: int(2), y: int(1)) to [2](x: i32, y: i32)
cannot assign [1][1](x: int(1), y: int(2)) to [2][1]P
```

```ents
type P = (x: i32, y: i32)
func f(p: P) -> i32 {
  return p[0.0]
}
```

```errors
an index must be an integer of at most 32 bits, not float(0)
```

```ents
func f(n: u64, b: bool) -> i32 {
  b[n] = 1
  return 1
}
```

```errors
an index must be an integer of at most 32 bits, not u64
```

```ents
func f(n: i32) -> i32 {
  n[2147483648] = 1
  return 1
}
```

```errors
2147483648 doesn't fit i32: write 2147483648:u32
cannot index type i32 — indexing requires an array, slice, or pointer type
```

```ents
func f(n: i32) -> i32 {
  return n[nope]
}
```

```errors
unknown identifier 'nope'
```

```ents
func f(n: i32) -> i32 {
  return n[true]
}
```

```errors
an index must be an integer of at most 32 bits, not bool
```

```ents
func f(n: i32, m: i64) -> i32 {
  return n[m]
}
```

```errors
an index must be an integer of at most 32 bits, not i64
```

```ents
func f(n: [2]i32, m: i64) -> i32 {
  return n[m]
}
```

```errors
an index must be an integer of at most 32 bits, not i64
```

```ents
func f(n: [2]i32, m: i64) -> i32 {
  return n[1.5] + n[true] + n[1:u64]
}
```

```errors
an index must be an integer of at most 32 bits, not float(1.5)
an index must be an integer of at most 32 bits, not bool
an index must be an integer of at most 32 bits, not u64
```

```ents
func f(v: [4]u8) -> u8 => v[v.len - 5]
```

```errors
-1 does not fit u32: a constant does not wrap. To wrap, write 4294967295:u32
```

```ents
func f(v: [4]u8) -> u8 => v[v.len]
```

```errors
index 4 out of bounds for [4]u8
```

```ents
type Point = (x: i32, y: bool)
global origin: Point = Point()
```

```errors
Point expects 2 fields, got 0: no value for x and y
```

```ents
type Point = (x: i32, y: bool)
global origin: Point = Point(1)
```

```errors
Point expects 2 fields, got 1: no value for y
```

```ents
type Point = (x: i32, y: bool)
global origin: Point = Point(1, 2)
```

```errors
field y: cannot assign int(2) to bool
```

```ents
global g: (i32, i32) = (1, nope)
```

```errors
unknown identifier 'nope'
```

```ents
func f() -> i32 {
  let i = (x: 1, x: 2)
  return 0
}
```

```errors
(x: i32, x: i32): field 'x' is given twice
```

```ents
func g(p: (x: i32, y: i32)) -> i32 => 1
func f() -> i32 => g((x: 1, x: 2))
```

```errors
argument 1: (x: i32, y: i32): field 'x' is given twice
```

```ents
func f() -> (x: i32, y: i32) => (x: 1, x: 2)
```

```errors
(x: i32, y: i32): field 'x' is given twice
```

```ents
func f() -> i32 {
  let i = (x: 1, x: 2).x
  return i
}
```

```errors
(x: i32, x: i32): field 'x' is given twice
```

```ents
type P = (x: i32, y: i32)
func g(p: P) -> i32 => p.x
func f(a: f64) -> i32 => g((a, 1)) + g((1, 2, 3)) + g((1, 2).0)
```

```errors
argument 1: cannot assign f64 to i32
argument 1: cannot assign (int(1), int(2), int(3)) to P
argument 1: cannot assign int(1) to P
```

```ents
type P = (x: i32, y: i32)
func f(c: bool, a: P) -> P => if c { (1, 2) } else { a }
func h(c: bool, a: P) -> P {
  let v = if c { (1, 2) } else { a }
  let w: P = if c { (y: 1, x: 2) } else { (3, 4) }
  return if c { v } else { w }
}
```

```ents
type P = (x: i32, y: i32)
type Q = (y: i32, x: i32)
func f(q: Q) -> P {
  let p: P = (q.y, q.x)
  let z: Q = (1, 2)
  let s: P = z
  return p
}
```

```errors
cannot assign Q to P: its fields have the names of P's in another order, and only a literal gives fields by name; give the value the type P where it is made
```

```ents
type P = (x: i32, y: i32)
func f() -> i32 {
  let p: P = (1, 2)
  let (a, b) = p
  let t: (i32, i32) = p
  let u: (a: i32, b: i32) = p
  return a + b
}
```

```errors
cannot assign P to (a: i32, b: i32)
```

```ents
type P = (x: i32, y: i64)
func f(c: bool) -> i64 {
  let a: [2]P = [(1, 2), (3, 4)]
  let b: [2]P = if c { [(1, 2), (3, 4)] } else { a }
  let d = [(1, 2:i64), (3, 4)]
  let e: [2]P = d
  return a[0].y + b[1].y
}
```

```errors
cannot assign [2](i32, i64) to [2]P
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let a: P = (1, 2)
  a = (3, 4)
  a = (y: 3, x: 4)
  let b: (P, i32) = ((1, 2), 3)
  b = (a, 1)
  b.0 = (5, 6)
  return a.x + b.0.y
}
export func run() -> i32 => f(true)
```

## Lengths, parts and members, as the fuzzer found them

The length of an array is a constant, as `sizeof` is, where the array is a place that nothing runs for. Of a variable or a part of one it is a constant wherever one is asked for. Of a global or a part of one it is a constant wherever a function's body asks for one (an index, the count of a fill, the length of a variable's type); the released compiler refuses it there (#884), so those cases carry the marker. No constant of the module names a global, its length either: a global's value, a global's type, a def and a type of the module refuse it. Of anything that has to run (a call's result) it is known and no constant. Where no constant is asked for, what is computed with the length of a global or a part is written out. A part picked of a tuple literal of constants is the number it comes to. Where a type lays out an array literal or the branches of an `if`, each member is converted to that type from its own, not through the type the members agree on. Members that do not agree are listed as each is by itself: a literal by position has no field names there. Members of one type that are literals still agree part by part: a literal that gives its first fields by position and the rest by name is a member of a set that a struct lays out, a part without a name being the field at its place (#872). A function declared in a body that always traps does not end the body that declares it.

```ents known-bug=#884
global g = [1:u32, 2]
export func f() -> u32 => g[g.len - 1]
test "the last of a global" { assert f() == 2 }
```

```ents
func f() -> u32 {
  let v = [1:u32, 2]
  return v[v.len - 1]
}
```

```ents known-bug=#884
global g = [1:u32, 2]
func f() -> u32 => g[g.len]
```

```errors
index 2 out of bounds for [2]u32
```

```ents
global g = [1:u32, 2]
export func f() -> u32 {
  let n = g.len
  return n
}
```

```ents known-bug=#884
global g = (1:u32, [1:u32, 2])
export func f() -> u32 => g.1[g.1.len - 1]
test "the last of a part of a global" { assert f() == 2 }
```

```ents
global g = [1:u32, 2]
export func f() -> u32 => [g.len, 2][0]
```

```ents
inline func f6(a7: u8, a8: i16) -> u32 {
  let v10 = (1, max(1, g2.w.len), 1)
  return 1
}
global g2: P1 = P1(1, [1; 1])
type P1 = (y: u32, w: [1]i32)
export func e13() -> u32 => f6(1, 1)
```

```ents
global g3 = [1]
export func e16() -> i32 {
  return 1 when max(g3.len, 7) > 1
  return 1
}
```

```ents
global g3: (x: f32, y: [4]i64, w: i32) = (0.5, y: [5, 1, 7, 1], w: 1)
export func e18() -> u32 => max(1 + g3.y.len, 3)
```

```ents
global g4: (y: [4:u32]f64, w: i32) = ([1.0, 100.0, 0.25, 3.0:f64], 1)
export func f6() -> i16 {
    let v22: u32
    v22 = abs(~g4.y.len)
  return 1
}
```

```ents
type P3 = (w: i32)
export func f17(a18: ([3]u64, (w: i32, h: f32))) -> P3 {
  let v26: u64 = min(8:u64 << a18.0.len, 0)
  return P3(6)
}
```

```ents
global g = [1:u32, 2]
type T = [g.len]u8
```

```errors
array length must be a compile-time constant
```

```ents
global g = [1:u32, 2]
def n = g.len
export func f() -> u32 => n
```

```errors
def value must be a compile-time constant
```

```ents
global g = [1:u32, 2]
global h: u32 = g.len
global j = g.len - 1
export func f() -> u32 => h + j
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
```

```ents
export func f(p: (x: [2]u8, y: u8)) -> u32 {
  let a = [0:u8; p.x.len]
  return a.len + p.x.len
}
test "a fill as long as a part" { assert f(([1, 2], 3)) == 4 }
```

```ents
export func f(p: (x: [2]u8, y: u8)) -> u8 => p.x[p.x.len - 1]
test "the last of a part" { assert f(([1, 2], 3)) == 2 }
```

```ents
export func f(p: [2][3]u8) -> u8 => p[1][p[0].len - 1]
test "the last of a row" { assert f([[1, 2, 3], [4, 5, 6]]) == 6 }
```

```ents
export func f(p: [2][3]u8) -> u32 {
  for i in p[0].len { return i }
  return p[1].len * 2
}
```

```ents
global g = [1:u32, 2]
export func f() -> u32 {
  let s: u32 = 0
  for i in g.len { s += i }
  return s + sizeof(u8) + g.len / 2 + (g.len to u64) as u32
}
```

```errors
(g.len to u64) as u32 on a u64 drops its high 32 bits: write (g.len to u64) to u32
```

```ents
export func f(v: [2]u32) -> u32 {
  let s: u32 = 0
  for i in v.len { s += i }
  return s + v.len / 2 + (v.len to u64) as u32
}
```

```errors
(v.len to u64) as u32 on a u64 drops its high 32 bits: write (v.len to u64) to u32
```

```ents
def k1 = 1.0:f64 * 3.0
export func f18() -> [3]f64 {
  return [(k1, 1).0, k1, k1]
}
```

```ents
export func f10() -> i8 {
  return 1 when (1, sizeof(i64)).1 * 1:i64 < 5
  return 1
}
```

```ents
export func f9() -> i64 {
  let v14 = ((2, sizeof(u32)).1 + 6, 1, 1)
  return 5
}
```

```ents
def k1 = 0.25:f32 - 1024.0
export func f8() -> (r15: f32) {
  r15 = (k1, 1).0
}
```

```ents
def k1 = 0.25:f64 + 1.5
export func f28() {
  let v34 = (w: (k1, 1).0)
}
```

```ents
def k2 = 2.0 * 0.125:f32
export func e15() -> f64 {
  return (k2, 1).0 / 1.0
}
```

```ents
def k1 = -10.0:f32 * 10000000000.0
export func f10() -> i16 {
  let v18 = ((k1, 1).0, 1, 7)
  return 1
}
```

```ents
export func f() -> u32 => (sizeof(u32), 1).0
```

```ents
export func f() -> u32 => (sizeof(u32) + 1, 1).0 + 2
```

```ents
export func f() -> u32 => ((sizeof(u32), 2), 1).0.0 * 3
```

```ents
export func f(a: u32) -> u32 => (4:u32 + 1, 1).0 + a
```

```ents
export func f(v: [3]u8) -> u32 => (v.len, 1:u8).0 + 2
```

```ents
export func f() -> u32 => [sizeof(u32), 1][0] + 2
```

```ents
export func f() -> f32 => [0.5:f32 + 0.25, 1.0][0]
```

```ents
export func f() -> u32 => (x: sizeof(u32), y: 1).x + 2
```

```ents
def k = (1.5:f32 * 2.0)
export func f() -> f64 => ((k, 1).0) to f64
```

```ents
export func f() -> i64 => (1 + 2, 3:i64).0 + (1:i8 + 2:i8, 0).0
```

```ents
export func f(a: u8) -> [2]i64 => [a, 100:i16]
```

```ents
export func f(a: u8, b: i16) -> [2](i16, i64) => [(1:i16, a), (b, 100:i16)]
```

```ents
export func f(a: u8, b: i16, c: bool) -> (i16, i64) => if c { (1:i16, a) } else { (b, 100:i16) }
```

```ents
export func f(a: u8, b: i16, c: bool) -> i64 => if c { a } else { b }
```

```ents
export func f(a: u8, b: i16) -> [2]i64 {
  let v = [a, b]
  return v
}
```

```errors
cannot convert [2]i16 to [2]i64 implicitly: convert its fields
```

```ents
def k1 = 1.0:f64 * 3.0
export func f(a: u8) -> f64 => (k1, a).0
```

```ents
def k1 = 1.0:f64 * 3.0
export func f(a: u8) -> f64 => (a, k1).1
```

```ents
def k1 = 1.0:f64 * 3.0
global n: u32 = 0
func g() -> u32 { n += 1  return n }
export func f() -> f64 => (k1, g()).0
```

```ents
def k1 = 1.0:f64 * 3.0
export func f() -> f64 => ((k1, 2), 1).0.0 + (x: k1, y: 2).x
```

```ents
def k1 = 1.0:f64 * 3.0
export func f() -> f64 => [k1, 2.0][0]
```

```ents
def k1 = 1.0:f64 * 3.0
export func f() -> f64 {
  let (a, b) = (k1, 1)
  return a
}
```

```ents
export func f() -> f32 => (1.5:f32 * 2.0, 1).0 + (0.5:f32, 2.0:f32 / 3.0).1
```

```ents
export func f(a: u8) -> [2]i64 => [a, 300]
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
export func f(a: u8) -> [2]i64 {
  let v: [2]i64 = [a, 300]
  return v
}
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
export func f(a: u8, c: bool) -> (i64, i64) => if c { (a, 1) } else { (300, a) }
```

```errors
cannot assign int(300) to u8
```

```ents
export func f(a: u8, b: i16) -> [2]i64 => [a, b]
```

```ents
export func f(a: u8, b: i8) -> [2]i64 => [a, b]
```

```errors
elements have different types: i8 and u8 (write a cast, as in x as T)
```

```ents
export func f(a: u8, b: i8, c: bool) -> (i64, i64) => if c { (a, a) } else { (b, b) }
```

```errors
branches have different types: (i8, i8) and (u8, u8): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
export func f(a: u8, b: u16) -> [2]u64 => [a, b]
```

```ents
export func f(a: u8, b: u16, c: bool) -> [2]u64 => if c { [a, a] } else { [b, b] }
```

```ents
export func f(a: u8, b: i16, c: bool) -> (x: i64, y: i64) => if c { (x: a, y: a) } else { (y: b, x: b) }
```

```ents
export func f(a: u8, b: i16) -> [2][1]i64 => [[a], [b]]
```

```ents
export func f(a: u8, b: i16) -> [2]i64 => [a; 2]
```

```ents
export func f(a: u8, b: i16) -> i64 {
  let v: [2](i64, i16) = [(a, 1), (b, b)]
  return v[1].0
}
```

```ents
export func f(a: u8, b: i16) -> i64 {
  let v: [2]i64
  v = [a, b]
  return v[0] + v[1]
}
```

```ents
export func f(a: u8, b: i16) -> (i64, [2]i64) => (a, [a, b])
```

```ents
type P = (x: i64, y: [2]i64)
export func f(a: u8, b: i16) -> P => P(a, [a, b])
```

```ents
func g(v: [2]i64) -> i64 => v[0]
export func f(a: u8, b: i16) -> i64 => g([a, b])
```

```ents
global g: [2]i64 = [1, 2]
export func f(a: u8, b: i16) -> i64 {
  g = [a, b]
  return g[0]
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: P = if c { (p: 1, x: 2) } else { (3, 4) }
  return r.x
}
```

```errors
branches have different types: (int(3), int(4)) and (p: int(1), x: int(2)): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: (P, P) = if c { ((p: 1, x: 2), (1, 2)) } else { ((3, 4), (5, 6)) }
  return r.0.x
}
```

```errors
branches have different types: ((int(3), int(4)), (int(5), int(6))) and ((p: int(1), x: int(2)), (int(1), int(2))): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: [1]P = if c { [(3, 4)] } else { [(3, 4); 1] }
  return r[0].x
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: [1]P = [(1:u8, y: 2); 1]
  return r[0].x
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: [1]P = [(1, y: 2)]
  return r[0].x
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: P = (1, y: 2)
  return r.x
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: [2]P = [(1, y: 2), (1, 2)]
  return r[0].x
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: P = if c { (1, y: 2) } else { (3, 4) }
  return r.x
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: [1]P = if c { [(x: 1, y: 2)] } else { [(1:u32, y: 3); 1] }
  return r[0].x
}
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> i32 {
  let r: [1]P = [(1:u32, y: 3); 1]
  return r[0].x
}
```

```ents known-bug=#884
global g: (a: [2]u8, b: [3]u8) = ([1, 2], [3, 4, 5])
export func f() -> u8 => g.b[g.a.len]
test "a part's length as an index of another" { assert f() == 5 }
```

```ents known-bug=#884
global g: [3]u8 = [1, 2, 3]
export func f() -> u32 {
  let a = [7:u32; g.len]
  return a[2] + a.len
}
test "a fill as long as a global" { assert f() == 10 }
```

```ents
func f(m: [2][3]u8) -> u8 {
  let v = m
  return v[v.len - 1][v[0].len - 1]
}
test "the last of the last row" { assert f([[1, 2, 3], [4, 5, 6]]) == 6 }
```

```ents known-bug=#884
global g = [1:u32, 2]
export func f() -> u8 {
  let b: [g.len]u8 = [4, 5]
  return b[g.len - 1]
}
test "a type as long as a global" { assert f() == 5 }
```

```ents
export func f(p: (x: [2]u8, y: u8)) -> u8 {
  let b: [p.x.len]u8 = [4, 5]
  return b[p.x.len - 1]
}
test "a type as long as a part" { assert f(([1, 2], 3)) == 5 }
```

```ents
global g = [1:u32, 2]
global k: [2]u8 = [1; g.len]
export func f() -> u8 => k[1]
```

```errors
repeat count must be a compile-time integer
```

```ents
func f(p: (x: [3]u8, y: u8)) -> u8 => p.x[p.x.len]
```

```errors
index 3 out of bounds for [3]u8
```

```ents
func h() -> [3]u8 => [1, 2, 3]
func f(v: [3]u8) -> u8 => v[h().len - 1]
```

```errors
dynamic index on value type [3]u8 — use a pointer or slice for dynamic access
```

```ents
global g: [3]u8 = [1, 2, 3]
export func f(p: (x: [3]u8, y: u8)) -> u32 {
  let n = g.len - 1
  let (a, b) = (p.x.len, p.x.len - 1)
  return n + a + b + g.len + p.x.len * 2 + sizeof(u32)
}
test "written out where no constant is asked for" { assert f(([1, 2, 3], 4)) == 20 }
```

```ents
export func f(c: bool, d: bool) -> ([1]u32, f64) => if c { ([11], 1.5) } else { if d { ([0:u16], 1.0) } else { ([4294967295], 2.0) } }
```

```errors
cannot assign int(4294967295) to u16
```

```ents
export func f(c: bool, d: bool) -> ([1]u32, f64) => if d { ([0:u16], 1.0) } else { ([4294967295], 2.0) }
```

```errors
cannot assign int(4294967295) to u16
```

```ents
export func f(c: bool, d: bool) -> [1]u32 => if d { [0:u16] } else { [4294967295] }
```

```errors
cannot assign int(4294967295) to u16
```

```ents
export func f(c: bool, d: bool) -> (u32, f64) => if d { (0:u16, 1.0) } else { (4294967295, 2.0) }
```

```errors
cannot assign int(4294967295) to u16
```

```ents
export func f(c: bool, d: bool) -> [2]u32 => [0:u16, 4294967295]
```

```errors
array elements must agree (widen 0:u16 or give this element a type): cannot assign int(4294967295) to u16
```

```ents
export func f(c: bool, d: bool) -> [2](u32, u8) => [(0:u16, 1), (4294967295, 2)]
```

```errors
cannot assign int(4294967295) to u16
```

```ents
def k8 = 12:u32
export func f() -> u32 {
  let v9: [4](h: i32, lo: u32) = [(-8:i32, lo: k8); 4:u8]
  return v9[0].lo
}
```

```ents
export func f() -> u32 {
  let v9: [4](h: i32, lo: u32) = [(-8:i32, lo: 12:u32); 4]
  return v9[0].lo
}
```

```ents
export func f() -> u32 {
  let v9: [1](h: i32, lo: u32) = [(-8:i32, lo: 12:u32)]
  return v9[0].lo
}
```

```ents
export func f() -> u32 {
  let v9: [1](h: i32, lo: u32) = [(-8, lo: 12:u32)]
  return v9[0].lo
}
```

```ents
export func f(c: bool) -> u32 {
  let v9: (h: i32, lo: u32) = if c { (-8:i32, lo: 12:u32) } else { (-9:i32, lo: 13:u32) }
  return v9.lo
}
```

```ents
export func f(c: bool) -> u32 {
  let v9: (h: i32, lo: u32) = if c { (-8:i32, lo: 12:u32) } else { (h: -9:i32, lo: 13:u32) }
  return v9.lo
}
```

```ents
export func f(c: bool, a: i32, b: u32) -> u32 {
  let v9: (h: i32, lo: u32) = if c { (a, lo: b) } else { (a, lo: b) }
  return v9.lo
}
```

```ents
export func f(c: bool, a: i32, b: u32) -> u32 {
  let v9: [2](h: i32, lo: u32) = [(a, lo: b), (h: a, lo: b)]
  return v9[0].lo
}
```

```ents
export func f(c: bool, a: i32, b: u32) -> (h: i32, lo: u32) => if c { (a, lo: b) } else { (a, lo: b) }
```

```ents
export func f(c: bool, a: i32, b: u32) -> (h: i32, lo: u32) => if c { (a, lo: b) } else { (a, b) }
```

```ents
export func f(c: bool, a: i32, b: u32) -> u32 {
  let v = if c { (a, lo: b) } else { (a, lo: b) }
  return v.lo
}
```

```ents
export func f(c: bool, a: i32, b: u32) -> u32 {
  let v = [(a, lo: b), (a, lo: b)]
  return v[1].lo
}
```

```ents
export func f(d: bool) -> u32 {
  let v: [1]u32 = if d { [0:u16] } else { [4294967295] }
  return v[0]
}
```

```errors
cannot assign int(4294967295) to u16
```

```ents
export func f(d: bool) -> u32 {
  let v = if d { [0:u16] } else { [4294967295] }
  return v[0]
}
```

```errors
cannot assign int(4294967295) to u16
```

```ents
export func f(d: bool, a: u16) -> [1]u32 => if d { [a] } else { [4294967295] }
```

```errors
cannot assign int(4294967295) to u16
```

```ents
export func f(d: bool, a: u16) -> [1]u32 => if d { [a] } else { [70000] }
```

```errors
cannot assign int(70000) to u16
```

```ents
export func f(d: bool, a: u16) -> [1]u32 {
  let v = if d { [a] } else { [70000] }
  return v
}
```

```errors
cannot assign int(70000) to u16
```

```ents
export func f(d: bool, a: u16) -> ([1]u32, u8) => if d { ([a], 1) } else { ([70000], 2) }
```

```errors
cannot assign int(70000) to u16
```

```ents
export func f(d: bool, a: u16) -> [2][1]u32 => [[a], [70000]]
```

```errors
cannot assign int(70000) to u16
```

```ents
export func f(d: bool, a: u16) -> [1](u32, u8) => if d { [(a, 1)] } else { [(70000, 1)] }
```

```errors
cannot assign int(70000) to u16
```

```ents
def k1 = -1 to f32
export func e9() -> (r10: f64) {
  r10 = 1.0
  func n12() -> u8 => k1 to u8
}
test "t" { assert e9() == 1.0 }
```

```ents
export func e9() -> f64 {
  func n12() -> u8 => (-1.0:f32) to u8
  let x = 2.5
  return x
}
test "t" { assert e9() == 2.5 }
```

```ents
export func e9(c: bool) -> u32 {
  let v: (u32, u32)
  if c {
    func n12() -> u8 => (-1.0:f32) to u8
    v = (1, 2)
  } else {
    v = (3, 4)
  }
  return v.0 + v.1
}
test "t" { assert e9(true) == 3 }
```

```ents
test "t" {
  func n12() -> u8 => (-1.0:f32) to u8
  let v = (1, 2)
  assert v.0 == 1
}
```

## Receivers, hints and places, as the fuzzer found them

The receiver of a method call that is written as a set (an array written out, an `if`) is first what it is by itself, as a member wins; where its members do not agree by themselves it is what the function's first parameter makes of it, and what is wrong with it by itself is said only where that parameter does not take it either. Each element that is a constant and does not fit the type the others agree on says so, with the element that decided the type, a def written as its value. Each branch that does not fit says so. A number for a struct or an array is said inside the parentheses around it. A literal with more fields than its type has says that before a field given twice. Of the literals in the branches of an `if` that are too large for an `i32`, the first written is named.

```ents
type P4 = (x: i32, y: u16, w: u8)
func f9(c: bool, i: u32) -> i16 {
  let (v24, v25, v26) = if c { P4() } else { (x: 1, y: 4, w: i) }
  return 7
}
```

```errors
P4 expects 3 fields, got 0: no value for x, y and w
cannot convert P4 to (x: i32, y: u16, w: u32) implicitly: convert its fields
```

```ents
type P2 = ((u8, f64), bool)
func f4(c: bool, i: u32) -> u32 {
  let v = if c { P2() } else { ((i, 1.0), true) }
  return 1
}
```

```errors
P2 expects 2 fields, got 0
cannot convert P2 to ((u32, f64), bool) implicitly: convert its fields
```

```ents
type Vec2 = (x: i8, scale: f32)
func f() -> bool {
  let v = Vec2().scale()
  return v
}
```

```errors
Vec2 expects 2 fields, got 0: no value for x and scale
```

```ents
type P1 = (f64, u16, i8)
func f4(c: bool, i: u32) -> P1 => if c { P1(1.0) } elif i > 2 { (1.0, 2, 3) } else { (2.0, 3, 4) }
```

```errors
P1 expects 3 fields, got 1
```

```ents
def k1 = 0xC:u16
func f9() -> u32 {
  let v41 = [4294967295, k1]
  return 1
}
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(4294967295) to u16
```

```ents
def k2 = sizeof(u32)
func f() -> u32 {
  let v36 = [9223372036854775807, 1, k2]
  return 1
}
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(9223372036854775807) to u32
```

```ents
def k = 12:u16
func f() -> u32 {
  let v = [70000, k]
  return 1
}
```

```errors
array elements must agree (widen 12:u16 or give this element a type): cannot assign int(70000) to u16
```

```ents
def a = 3:u16
def b = a
func f() -> u32 {
  let v = [70000, b]
  return 1
}
```

```errors
array elements must agree (widen 3:u16 or give this element a type): cannot assign int(70000) to u16
```

```ents
def a = 3:u16
def b = a + 1
func f() -> u32 {
  let v = [70000, b]
  return 1
}
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(70000) to u16
```

```ents
func f(a3: i16) -> i16 {
  let g1 = [4, -2147483648 & 1, a3]
  return g1[0]
}
```

```errors
array elements must agree (widen a3 or give this element a type): cannot assign int(-2147483648) to i16
```

```ents
func f(a: i8) -> i8 {
  let v20 = [1 + a, 1 & 1000]
  return v20[1]
}
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(1000) to i8
```

```ents
func f7(n: u32) -> u32 {
  let v15 = [-2147483648, n]
  return v15[0]
}
```

```errors
array elements must agree (widen n or give this element a type): cannot assign int(-2147483648) to u32
```

```ents
func f(r14: u8) -> i32 {
  let v15: [3]i32 = [2147483647, 2147483647, r14]
  return v15[0]
}
```

```errors
array elements must agree (widen r14 or give this element a type): cannot assign int(2147483647) to u8
array elements must agree (widen r14 or give this element a type): cannot assign int(2147483647) to u8
```

```ents
func f(r14: u8) -> i32 {
  let v15 = [300, r14, 301, 1 + 400, -(500)]
  return v15[0]
}
```

```errors
array elements must agree (widen r14 or give this element a type): cannot assign int(300) to u8
array elements must agree (widen r14 or give this element a type): cannot assign int(301) to u8
array elements must agree (widen r14 or give this element a type): cannot assign int(401) to u8
array elements must agree (widen r14 or give this element a type): cannot assign int(-500) to u8
```

```ents
func f(r14: u8) -> u8 {
  let v15 = if r14 > 1 { r14 } elif r14 > 0 { 300 } else { 301 }
  return v15
}
```

```errors
cannot assign int(300) to u8
cannot assign int(301) to u8
```

```ents
func f(r: u8, c: bool) -> u8 {
  let v = [(r, 300), (r, r), (301, 302)]
  return v[0].0
}
```

```errors
cannot assign int(300) to u8
cannot assign int(301) to u8
cannot assign int(302) to u8
```

```ents
def k = (2:u16)
func f() -> u32 {
  let v = [70000, k]
  return 1
}
```

```errors
array elements must agree (widen (2:u16) or give this element a type): cannot assign int(70000) to u16
```

```ents
def k = 2:u16
func f() -> u32 {
  let k = 3:u16
  let v = [70000, k]
  return 1
}
```

```errors
'k' is already declared in this scope (first declared at 1:5)
array elements must agree (widen 2:u16 or give this element a type): cannot assign int(70000) to u16
```

```ents
func f(p: (x: u16, y: u8)) -> u32 {
  let v = [70000, p.x, 70001]
  let w = [300, p.y, 1 << 9]
  return 1
}
```

```errors
array elements must agree (widen p.x or give this element a type): cannot assign int(70000) to u16
array elements must agree (widen p.x or give this element a type): cannot assign int(70001) to u16
array elements must agree (widen p.y or give this element a type): cannot assign int(300) to u8
array elements must agree (widen p.y or give this element a type): cannot assign int(512) to u8
```

```ents
global g: [2]u8 = [1, 2]
def i = 1
func f() -> u32 {
  let w = [300, g[i]]
  return 1
}
```

```errors
array elements must agree (widen g[1] or give this element a type): cannot assign int(300) to u8
```

```ents
func f7(a8: (hi: u32, x: i8, y: u16), a9: (f64, u32)) -> u32 => a8.hi
func e10(c: bool) -> u32 {
  return if c { (1:u32, 1, 1) } else { (x: 9:i8, y: 0:u16, hi: 1:u32) }.f7((1.0, 8))
}
test "t" { assert e10(true) == 1 }
```

```ents
type P3 = [2](h: bool, lo: i8, hi: f32)
func f25(a26: P3, a27: (u8, u8)) -> i8 => a26[0].lo + a26[1].lo
export func e29() -> i8 {
  return ([(false, -11, -3.0), (lo: 1:i8, hi: 1.0:f32, h: false)]).f25((0, 5:u8))
}
test "t" { assert e29() == -10 }
```

```ents
type P1 = (lo: i32, hi: i32, x: i32)
func f10(a11: P1, a12: u32) -> i32 => a11.lo + a11.x
func f13(v15: i32, c: bool, d: bool) -> i32 {
  return (if c { (hi: v15, x: v15, lo: v15) } elif d { (lo: 6, hi: 2147483647, x: 8) } else { (lo: v15, hi: v15, x: 0xFF:u8) }).f10(2)
}
test "t" { assert f13(1, false, true) == 14  assert f13(1, false, false) == 256 }
```

```ents
type Vec2 = (x: i8, scale: f32)
func scale(v: Vec2) -> f32 => v.scale
func f(c: bool) -> f32 => (if c { (1, 2.0) } else { (3, 4.0) }).scale()
test "t" { assert f(true) == 2.0 }
```

```ents
type Vec2 = (x: i8, scale: f32)
func scale(v: Vec2) -> f32 => v.scale
func f(c: bool) -> f32 => (if c { (x: 1, scale: 2.0) } else { (x: 3, scale: 4.0) }).scale()
```

```errors
cannot call non-function type: float(2|4) ('scale' is a field here, and a field wins over the function 'scale': write scale(...))
```

```ents
type Vec2 = (x: i8, scale: f32)
func scale(v: Vec2) -> f32 => v.scale
func f(c: bool) -> f32 => (if c { (x: 1, scale: 2.0) } else { (scale: 4.0, x: 3) }).scale()
test "t" { assert f(false) == 4.0 }
```

```ents
func wide(a: u16) -> u16 => a
func f(c: bool, r: u8) -> u16 => (if c { r } else { 300 }).wide()
test "t" { assert f(false, 1) == 300 }
```

```errors
cannot assign int(300) to u8
```

```ents
func sum(a: [2]u16) -> u16 => a[0] + a[1]
func f(r: u8) -> u16 => [r, 300].sum()
test "t" { assert f(1) == 301 }
```

```errors
array elements must agree (widen r or give this element a type): cannot assign int(300) to u8
```

```ents
type P = (x: u8, y: u8)
func sum(a: [2]P) -> u8 => a[0].x + a[1].y
func f(r: u8) -> u8 => [(r, 300), (y: r, x: r)].sum()
```

```errors
cannot assign int(300) to u8
```

```ents
type P = (x: u8, y: u8)
func sum(a: [2]P) -> u8 => a[0].x + a[1].y
func f(r: u8) -> u8 => [(r, r), (y: r, x: r), 5].sum()
```

```errors
elements have different types: (u8, u8), (y: u8, x: u8) and int(5) (cast one explicitly)
```

```ents
type P = (x: u8, y: u8)
func sum(a: [2]P) -> u8 => a[0].x + a[1].y
func f(r: u8, c: bool) -> u8 => [(r, r), if c { (y: r, x: r) } else { (r, 1) }].sum()
test "t" { assert f(2, false) == 3 }
```

```ents
type P = (x: u8, y: u8)
func sum(a: [2]P, b: u8) -> u8 => a[0].x + a[1].y + b
func f(r: u8, c: bool) -> u8 => [(r, r), (y: r, x: r)].sum([(r, r), (y: 1, x: 2)].sum(1))
test "t" { assert f(2, false) == 8 }
```

```ents
type P = (x: u8, y: u8)
func len(a: [2]P) -> u8 => a[0].x
func f(r: u8) -> u32 => [(r, r), (y: r, x: r)].len()
```

```errors
cannot call non-function type: u32 ('len' is a field here, and a field wins over the function 'len': write len(...))
```

```ents
type P = (x: u8, y: u8)
func len(a: [2]P) -> u8 => a[0].x
func f(r: u8) -> u32 => [(r, r), (r, r)].len()
```

```errors
cannot call non-function type: u32 ('len' is a field here, and a field wins over the function 'len': write len(...))
```

```ents
func sum(a: [2]u16) -> u16 => a[0] + a[1]
func f(r: u8, q: i8) -> u16 => [r, q].sum()
```

```errors
elements have different types: i8 and u8 (write a cast, as in x as T)
```

```ents
global g7: (x: i32) = (x: 6, x: 6)
```

```errors
(x: i32) expects 1 field, got 2
```

```ents
type P2 = ((lo: u32, hi: u32), i8)
func f8() {
  let (v12, v13): P2 = ((lo: 1, hi: 1, lo: 1), 1)
}
```

```errors
(lo: u32, hi: u32) expects 2 fields, got 3
```

```ents
global g7: (x: i32, y: i32) = (x: 6, x: 6)
```

```errors
(x: i32, y: i32): field 'x' is given twice
```

```ents
global g7: (x: i32, y: i32) = (x: 6, y: 1, x: 6)
```

```errors
(x: i32, y: i32) expects 2 fields, got 3
```

```ents
func f(p: (x: i32)) -> i32 => p.x
func g() -> i32 => f((x: 1, x: 2))
```

```errors
argument 1: (x: i32) expects 1 field, got 2
```

```ents
type P = (x: i32)
func g() -> i32 => P(x: 1, x: 2).x
```

```errors
P expects 1 field, got 2
```

```ents
type P = (x: i32, y: i32)
func h(c: bool) -> P {
  let w: P = if c { (y: 1, x: 4294967295) } else { (3, 4) }
  return w
}
```

```errors
4294967295 doesn't fit i32
```

```ents
func h(c: bool) -> i32 {
  let (a, _) = if c { (1, 12) } else { (-7, 4294967295) }
  return a
}
```

```errors
4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64
```

```ents
func h(c: bool) -> i32 {
  let (a, b) = if c { (1, 12) } else { (-7, 4294967295) }
  return a
}
```

```errors
4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64
```

```ents
func h(c: bool) -> i32 {
  let b = if c { 12 } else { 4294967295 }
  return 1
}
```

```errors
4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64
```

```ents
func h(c: bool) -> i32 {
  let b = (1, 4294967295)
  let d = [1, 4294967295]
  return 1
}
```

```errors
4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64
4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64
```

```ents
global g4: u32 = 3
func f9() {
  let v16: (u32, u64) = (1 as u8)
}
```

```errors
cannot assign u8 to (u32, u64)
```

```ents
global g4: u32 = 3
func f9() {
  let v14: (u32, i16) = (g4)
}
```

```errors
cannot assign u32 to (u32, i16)
```

```ents
global g4: u32 = 3
func f9() {
  let v15: (u32, i16) = ((g4))
}
```

```errors
cannot assign u32 to (u32, i16)
```

```ents
global g4: u32 = 3
func f9() {
  let v17: [2]u32 = (g4)
}
```

```errors
cannot assign u32 to [2]u32
```

```ents
global g4: u32 = 3
func f9() {
  let v19: (u32, i16) = g4
  let v20: (u32, i16) = (g4 + 1)
  let v21: (u32, i16) = (1)
  let v22: (u32, i16) = (1.5)
}
```

```errors
cannot assign u32 to (u32, i16)
cannot assign u32 to (u32, i16)
cannot assign int(1) to (u32, i16)
cannot assign float(1.5) to (u32, i16)
```

```ents
func h(c: bool) -> (u8, u8) {
  let w: (u8, u8) = if c { (1, 300) } else { (3, 4) }
  return w
}
```

```errors
cannot assign int(300|4) to u8
```

```ents
func h(c: bool) -> i64 {
  let w: (i64, i32) = if c { (1, 4294967295) } else { (3, 9223372036854775808) }
  return w.0
}
```

```errors
cannot assign int(4294967295|9223372036854775808) to i32: write a type
```

```ents
func h(c: bool) -> i32 {
  let w: [2]i32 = if c { [1, 4294967295] } else { [3, 4294967296] }
  return w[0]
}
```

```errors
4294967295 doesn't fit i32
```

A part of a tuple written out that nothing takes is a number all the same, also where a constant is asked for.

```ents
def n = (1, 2147483648).0
data d = [2; (1, 2147483649).0]
func f(p: *[(1, 2147483650).0]u8) -> i32 => [2; (1, 2147483651).0][0]
```

```errors
2147483648 doesn't fit i32
2147483649 doesn't fit i32
2147483650 doesn't fit i32
2147483651 doesn't fit i32
```

```ents
type P = (x: i32, y: i32)
func k(p: P) -> i32 => p.x
func h(c: bool) -> i32 => k(if c { (y: 1, x: 4294967295) } else { (3, 4) })
```

```errors
argument 1: 4294967295 doesn't fit i32
```

```ents
type P = (x: i32, y: i32)
func k(p: P) -> i32 => p.x
func h(c: bool) -> i32 => k((y: 1, x: 4294967295))
```

```errors
4294967295 doesn't fit i32
```

```ents
type P = (x: i32, y: i32)
func k(p: P) -> i32 => p.x
func h(c: bool) -> i32 => k((y: 1, x: 2.5))
```

```errors
cannot assign float(2.5) to i32
```

```ents
type P = (x: i32, y: u8)
func k(p: P) -> i32 => p.x
func h(c: u64) -> i32 => k((y: 300, x: 1))
```

```errors
cannot assign int(300) to u8
```

```ents
type P = (x: i32, y: u8)
func k(p: P) -> i32 => p.x
func h(c: bool) -> i32 => k(if c { (y: 300, x: 1) } else { (1, 2) })
```

```errors
argument 1: cannot assign int(300|2) to u8
```

```ents
type P = (x: i32, y: u8)
func k(p: P) -> i32 => p.x
func h(c: bool, d: u64) -> i32 => k(if c { (4294967295, 2) } else { (1, 2) })
```

```errors
argument 1: 4294967295 doesn't fit i32
```

```ents
func h(c: bool) -> i32 {
  let w: (i32, i32) = if c { (1, 4294967295) } else { (4294967296, 3) }
  return w.0
}
```

```errors
4294967295 doesn't fit i32
```

```ents
func h(c: bool) -> i32 {
  let w: [2]i32 = [4294967295, 4294967296]
  let v: (i32, i32) = (4294967295, 4294967296)
  return w[0]
}
```

```errors
4294967295 doesn't fit i32
4294967295 doesn't fit i32
4294967296 doesn't fit i32
```

```ents
func h(c: bool) -> i32 {
  let w: i32 = if c { 4294967295 } else { 4294967296 }
  return w
}
```

```errors
4294967295 doesn't fit i32
```

```ents
type P = (x: u8, y: u8)
func pick(a: P, c: bool) -> u8 => a.x
func f(r: u8, c: bool) -> u8 {
  return (if c { (r, 1) } else { (y: r, x: r) }).pick(c)
}
```

```ents
type P = (x: u8, y: u8)
func f(r: u8, c: bool) -> u8 {
  if c { let t: [2]P = [(r, r), (y: r, x: r)] }
  return 1
}
```

```ents
type P = (x: u8, y: u8)
func f(r: u8, c: bool) -> u8 {
  let t: [2]P = [(r, r), (y: r, x: r)]
  return t[0].x
}
```

A repeat count that names a def whose value is refused says nothing more: the def has its error.

```ents
def count = missing / 8
func f() -> [1]f64 {
  let a: [1]f64 = [2.5; count]
  return a
}
```

```errors
unknown identifier 'missing'
```

A def sees the defs above it, also where a signature is the first to ask for its value.

```ents
def one = 1
def count = one + one
func total(a: [count]i16) -> i16 => a[0] + a[1]
func rows(a: [2][count]i16) -> i16 => a[1][1]

test "a def of a def is a length" {
  assert total([3, 4]) == 7
  assert rows([[1, 2], [3, 4]]) == 4
}
```

## Parts not picked, members shown, initializers refused

A part picked of a tuple literal is its number only where the other parts have nothing to say with their default types: a literal too large for an `i32` beside it is still refused. A literal that a type does not take is shown as it is by itself: an array of literals with its own numbers, a tuple by position with no field names. A global whose value is a struct or an array that is refused says nothing more, unless the value calls a function. The hint for an element names an element with a range as any other. A struct type that takes a literal says that a field is given twice after what it says of each field.

```ents
type P2 = (w: (y: u64, w: u32, h: bool), h: [1]bool, lo: (lo: i32, hi: i8))
global g4 = P2((y: 1, w: f, h: true))
```

```errors
P2 expects 3 fields, got 1: no value for h and lo
unknown identifier 'f'
```

```ents
type P4 = (i64, i32, u32)
global g6: P4 = P4(256:i64, k1, 10:u16)
def k1 = 12:i32
```

```errors
unknown identifier 'k1'
```

```ents
type P4 = (i64, i32, u32)
func h() -> i32 => 1
global g6: P4 = P4(256:i64, h(), 10:u16)
```

```errors
global initializer must be a compile-time constant
```

```ents
type P4 = (i64, i32, u32)
func h() -> i32 => 1
global g6: P4 = P4(256:i64, (h(), 2).0, 10.5)
```

```errors
field 2: cannot assign float(10.5) to u32
global initializer must be a compile-time constant
```

```ents
type P4 = (i64, i32, u32)
func h() -> i32 => 1
global g6: P4 = (256:i64, h(), 10.5)
global g7 = [h(), 2.5]
global g8: P4 = P4(1, 2)
global g9: P4 = P4(1, 2.5, 3)
```

```errors
cannot assign float(10.5) to u32
global initializer must be a compile-time constant
float literal 2.5 meets i32: write h() to f64
global initializer must be a compile-time constant
P4 expects 3 fields, got 2
field 1: cannot assign float(2.5) to i32
```

```ents
func f() -> u32 => (1, 4294967295).0
```

```errors
4294967295 doesn't fit i32
```

```ents
func f() -> u32 => (1, 2.5, 7).0
test "t" { assert f() == 1 }
```

```ents
func f() -> u32 => ((1, 4294967295), 2).1
```

```errors
4294967295 doesn't fit i32
```

```ents
func f() -> u32 => (1, 4294967295:u32).0
test "t" { assert f() == 1 }
```

```ents
global g: u32 = (3, 9223372036854775808).0
```

```errors
cannot assign int(9223372036854775808) to i32: write a type
```

```ents
func f() -> u8 {
  let x: [2][1]u8 = [[1, 2], [3, 0]]
  return 1
}
```

```errors
cannot assign [2]int(1|2) to [1]u8
```

```ents
global g6: (i64, (h: i8, lo: i32), u64) = (1:i32, (1, 5:i32))
```

```errors
cannot assign (i32, (int(1), i32)) to (i64, (h: i8, lo: i32), u64)
```

```ents
func f4() {
  for i13 in 1 {
    let v17 = [1, i13, -2147483648, 0]
  }
}
```

```errors
array elements must agree (widen i13 or give this element a type): cannot assign int(-2147483648) to u32
```

```ents
func f4(n: u32) {
  for i13 in n {
    let v17 = [1, i13, -2147483648, 0]
  }
}
```

```errors
array elements must agree (widen i13 or give this element a type): cannot assign int(-2147483648) to u32
```

```ents
func f4(n: u32) {
  for i13 in 1 {
    let v17 = [i13, 70000, 5000000000]
  }
}
```

```errors
array elements must agree (widen i13 or give this element a type): cannot assign int(5000000000) to u32
```

```ents
func f() -> (x: bool, y: i32) => (x: 1, x: 2)
```

```errors
cannot assign int(1) to bool
cannot assign int(2) to bool
```

```ents
type P2 = (f32, u32, (x: u64, y: i32))
func f4(c: bool) {
  let v10: P2 = if c { (1.0, 1:u16, (x: 4, y: 1, x: 4)) } else { (1.0:f32, 1, (x: 1:u32, y: 1:i32)) }
}
```

```errors
branches have different types: (f32, int(1), (x: u32, y: i32)) and (float(1), u16, (x: int(4), y: int(1), x: int(4))): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func f(c: bool) -> P => if c { (x: 1, x: 2) } else { (x: 3, y: 4) }
```

```errors
branches have different types: (x: int(1), x: int(2)) and (x: int(3), y: int(4)): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type P = (x: i32, y: i32)
func k(p: P) -> i32 => p.x
func f(c: bool) -> i32 => k((x: 1, x: 2.5))
```

```errors
cannot assign float(2.5) to i32
```

## Names in a receiver, parts in parentheses, the hint among constants

A part of a literal that is itself written there as a tuple or an array is still that literal: the type it is given to names its fields and widens them.

```ents
type Head = (at: u32, kind: u8)
func first(p: u32) -> Head => ((p, 1:u8), 1).0
func second(p: u32) -> Head => (1, (p, 1:u8)).1
func listed(p: u32) -> [2]Head => [((p, 1:u8), 1).0, (1, 2)]
func wide(p: u32) -> (u32, (u64, u64)) => (1, ((p, 1:u8), 1).0)
func row(p: u8) -> [2]u32 => ([p, 1:u8], 1).0
func deep(p: u32) -> Head => (((p, 1:u8), 1), 2).0.0
func chosen(p: u32, c: bool) -> Head => ((if c { (p, 1:u8) } else { (2:u32, 3:u8) }), 1).0
test "a part that is written as a literal is one" {
  assert first(5).at == 5 && second(5).kind == 1 && listed(5)[0].at == 5 && deep(6).at == 6
  assert wide(7).1.0 == 7 && row(9)[0] == 9 && chosen(4, false).kind == 3
}
```

```ents
type Head = (at: u32, kind: u8)
func count(p: u32) -> Head => ((p, 1:u8, 2), 1).0
func kind(p: u32) -> Head => ((p, 1:u16), 1).0
func held(p: u32) -> Head { let t = ((p, 1:u8), 1)  return t.0 }
func given(h: (u32, u8)) -> Head => (h, 1).0
```

```errors
cannot assign (u32, u8, int(2)) to Head
cannot assign (u32, u8) to Head
cannot assign (u32, u8) to Head
```

A literal by position in a receiver has the field names of the first parameter as it has those of any type that lays it out, and a literal that gives its first fields by position and the rest by name is taken there too; whether a member wins is asked of the names written. A part of a literal that is in parentheses says what is wrong where the parentheses start. A variable that was refused where it was declared takes any part of a pattern. The hint on a constant element that does not fit is left out where the elements' type is unsigned and every element is a constant at least 0, the largest below the type's most.

```ents
func f9(a10: (hi: (x: u32, y: f32), x: u32)) -> u32 => a10.x
func t(v19: u32, c: bool) -> u32 {
  return (if c { ((v19, y: 1.0:f32), v19) } else { (hi: (v19, 1.0:f32), x: v19) }).f9()
}
```

```ents
func f9(a10: (hi: (x: u32, y: f32), x: u32)) -> u32 => a10.x
func t(v19: u32, c: bool) -> u32 {
  return f9(if c { ((v19, y: 1.0:f32), v19) } else { (hi: (v19, 1.0:f32), x: v19) })
}
```

```ents
func f9(a10: (x: u32, y: f32)) -> u32 => a10.x
func t(v19: u32, c: bool) -> u32 {
  return (if c { (v19, y: 1.0:f32) } else { (y: 1.0:f32, x: v19) }).f9()
}
```

```ents
func f9(a10: [2](x: u32, y: f32)) -> u32 => a10[0].x
func t(v19: u32, c: bool) -> u32 {
  return [(v19, y: 1.0:f32), (y: 1.0:f32, x: v19)].f9()
}
```

```ents
func f9(a10: [2](x: u32, y: f32)) -> u32 => a10[0].x
func t(v19: u32, c: bool) -> u32 {
  return [(v19, 1.0:f32), (y: 1.0:f32, x: v19)].f9()
}
test "t" { assert t(3, true) == 3 }
```

```ents
global g4 = nope
func f6(g2: i32) {
  let v27: i32
  (g4, v27, _) = (9223372036854775807, g2, 4294967295:u32)
}
```

```errors
unknown identifier 'nope'
```

```ents
global g4 = nope
func f6(g2: i32) {
  g4 = 9223372036854775807
  let (a, b): (i32, T) = (1, 9223372036854775807)
}
```

```errors
unknown identifier 'nope'
unknown type 'T'
```

```ents
func f6(g2: i32) {
  let v27: i32
  (g4, v27) = (9223372036854775807, g2)
}
```

```errors
9223372036854775807 doesn't fit i32
cannot assign to 'g4': not defined (use 'let' to create a new binding)
```

```ents
func f18(a: u16) -> [2]u16 => [a, 0 * -2147483648]
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(-2147483648) to u16
```

```ents
func f18(a: u8) -> [4]u8 => [1 % 0x7fffffff, 1, 1 + a, 4]
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(2147483647) to u8
```

```ents
func f18(a: u8) -> [6]u8 => [a, (1 & 1000), -(1 & 1001), 1 + (1 & 1002), (1 * 1003) & 1, 1000 >> 9]
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(1000) to u8
array elements must agree (widen a or give this element a type): cannot assign int(-1) to u8
array elements must agree (widen a or give this element a type): cannot assign int(1002) to u8
array elements must agree (widen a or give this element a type): cannot assign int(1003) to u8
array elements must agree (widen a or give this element a type): cannot assign int(1000) to u8
```

```ents
func f18(a: u8) -> [3]u8 => [a, ~1000 & 1, 1 & ~1001]
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(-1001) to u8
array elements must agree (widen a or give this element a type): cannot assign int(-1002) to u8
```

```ents
global g4: (x: bool, y: (i32, u8)) = (x: true, y: (1))
```

```errors
cannot assign int(1) to (i32, u8)
```

```ents
func f(c: bool, a: u32) -> (x: bool, y: (i32, u8)) {
  let p: (bool, (i32, u8)) = (true, (1))
  let q: [1](i32, u8) = [(1)]
  let r: (bool, (i32, u8)) = (true, (a))
  let s: [1](i32, u8) = [(a)]
  return (x: true, y: (a))
}
```

```errors
cannot assign int(1) to (i32, u8)
cannot assign int(1) to (i32, u8)
cannot assign u32 to (i32, u8)
cannot assign u32 to (i32, u8)
cannot assign u32 to (i32, u8)
```

```ents
func f18() -> [2]u16 => [6:u16, 0 * -2147483648]
```

```errors
cannot assign int(-2147483648) to u16
```

```ents
func f() -> u8 {
  let v14 = [1 % 0x7fffffff, 1, 1 + 5:u8, 4]
  return v14[0]
}
```

```errors
cannot assign int(2147483647) to u8
```

```ents
func f() -> u8 {
  let v14 = [70000, 6:u16]
  return 1
}
```

```errors
array elements must agree (widen 6:u16 or give this element a type): cannot assign int(70000) to u16
```

```ents
func f() -> u8 {
  let v14 = [1 + 70000, 6:u16]
  return 1
}
```

```errors
array elements must agree (widen 6:u16 or give this element a type): cannot assign int(70001) to u16
```

```ents
func f() -> u8 {
  let v14 = [0 * 70000, 6:u16]
  return 1
}
```

```errors
cannot assign int(70000) to u16
```

```ents
func f() -> u8 {
  let v14 = [0 & 70000, 6:u16]
  return 1
}
```

```errors
cannot assign int(70000) to u16
```

```ents
func f(a: u16) -> u8 {
  let v14 = [0 & 70000, a, 0 * 70001, 6:u16]
  return 1
}
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(70000) to u16
array elements must agree (widen a or give this element a type): cannot assign int(70001) to u16
```

```ents
func f(a: u16) -> u8 {
  let v14 = [0 * 70001, 6:u16, 0 & 70000, a]
  return 1
}
```

```errors
array elements must agree (widen 6:u16 or give this element a type): cannot assign int(70001) to u16
array elements must agree (widen 6:u16 or give this element a type): cannot assign int(70000) to u16
```

## What stands beside a mistake

A branch or an element that is refused has said why, and has no say in what the others are. The `if` or the array is one of the others' type all the same, which its place may refuse too.

```ents
func branch(b: u64, c: bool) -> i64 => if c { b } else { nope }
func first(b: u64, c: bool) -> i64 => if c { nope } else { b }
func fits(b: u64, c: bool) -> u64 => if c { nope } else { b }
func among(b: u64, x: u32) -> i64 => if x == 1 { nope } elif x == 2 { b } else { 1 }
func element(b: u64) -> i64 => [b, nope][0]
func whole(b: u64) -> u32 => [b, nope]
```

```errors
unknown identifier 'nope'
cannot assign u64 to i64
unknown identifier 'nope'
cannot assign u64 to i64
unknown identifier 'nope'
unknown identifier 'nope'
cannot assign u64 to i64
unknown identifier 'nope'
cannot assign u64 to i64
unknown identifier 'nope'
cannot assign [2]u64 to u32
```

Where the others don't agree, that is a mistake of its own.

```ents
func f(b: u64, x: u32) { let v = if x == 1 { nope } elif x == 2 { b } else { 1.5 } }
func g(b: u64) { let v = [b, nope, 1.5] }
```

```errors
unknown identifier 'nope'
float literal 1.5 meets u64: write b to f64
unknown identifier 'nope'
float literal 1.5 meets u64: write b to f64
```

Constants alone are of no type yet, and a none is of none, which is said at the none.

```ents
func constants(c: bool) -> i64 => if c { 1.5 } else { nope }
func nothing(c: bool) -> i64 => if c { none } else { nope }
```

```errors
unknown identifier 'nope'
unknown identifier 'nope'
none takes its type from where it is used
```

A struct's literal in parentheses is what has too few values, and not the parentheses.

```ents
type P = (a: u32, b: u32)
func f() -> P => ((c: 9))
func g() -> P => (( (c: 9) ))
```

```errors
P expects 2 fields, got 1: no value for a and b
field 'c' not found in P, whose fields are a and b
P expects 2 fields, got 1: no value for a and b
field 'c' not found in P, whose fields are a and b
```

A function with no result gives nothing, which has no parts to take. A `()` is a tuple of none.

```ents
func nothing() {}
func a() { let (x, y) = nothing() }
func b() { let (lo:, hi:) = nothing() }
func c(u: ()) { let (x, y) = u }
func d() {
  let x: u32 = 0
  let y: u32 = 0
  (x, y) = nothing()
}
func e() { let v = [nothing(), (1, 2)] }
func f(u: ()) { let v = [u, (1, 2)] }
```

```errors
cannot destructure non-tuple type: ()
cannot destructure non-tuple type: ()
tuple has 0 fields, but pattern has 2
cannot take apart a value of a type that is no tuple or struct: ()
elements have different types: () and (int(1), int(2)) (cast one explicitly)
elements have different types: () and (int(1), int(2)) (give the array its type)
```

A literal with a refused part in it, beside values that have their type, says nothing more: the part is of no type, and what is beside it doesn't fit it or not.

```ents
func f(c: bool, x: [2]i32) -> i32 { let v = if c { x } else { [nope, 5] }  return v[0] }
func g(c: bool, x: [2]i32) -> i32 { let v = [x, [5, nope]]  return v[0][0] }
func h(c: bool, x: (i32, u8)) -> i32 { let v = if c { (nope, 5) } else { x }  return v.0 }
```

```errors
unknown identifier 'nope'
unknown identifier 'nope'
unknown identifier 'nope'
```

What is refused with one of its parts is not held to the fields of its place: a literal among the others is converted field by field, once the mistake is mended.

```ents
func f(c: bool, a: u8, b: u32) { let v: [2]i64 = if c { nope } else { [a, b] } }
func g(c: bool, a: u8, b: u32) { let v: [2]i64 = if c { [nope, 1] } else { [a, b] } }
```

```errors
unknown identifier 'nope'
unknown identifier 'nope'
```

## Two mistakes in one statement

A statement that is refused still checks the parts of it that are something by themselves. The value assigned to a target that is refused is checked, against the target's type where it has one all the same (an element at an index that is refused, a part of it), and where it has none for what holds of every type: the count of a shift is an integer, and a constant count is not negative. What a defer holds that is no call is checked for its own errors, a name alone excepted. The arguments of a call that is refused for naming them are each checked. A break or continue says where it goes before what its condition is, and a cast what is wrong in its operand before what is wrong in its type. A literal with a part that is refused is refused whole, and each other part is still held to the field or element it is for where a type lays the literal out; a pattern by position is held to the number of parts written. A float literal, a bool and `()` are no loop counts.

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  nope <<= -6
  return 1
}
```

```errors
unknown identifier 'nope'
shift count -6 is negative
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  nope <<<= -6
  return 1
}
```

```errors
unknown identifier 'nope'
shift count -6 is negative
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  nope >>= 1.5
  return 1
}
```

```errors
unknown identifier 'nope'
'>>=' needs an integer count, not float(1.5)
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  defer late() == 1
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  defer 1 + late()
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  nope[late()] = other()
  return 1
}
```

```errors
unknown identifier 'nope'
unknown identifier 'late'
unknown identifier 'other'
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  break when late()
  return 1
}
```

```errors
cannot break outside a loop or do
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  continue when late()
  return 1
}
```

```errors
cannot continue outside a loop
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  let x = late() as Nope
  return 1
}
```

```errors
unknown identifier 'late'
unknown type 'Nope'
```

```ents
func f(a: u32, b: (u32, u32)) -> u32 {
  nope.0 <<= -1
  return 1
}
```

```errors
unknown identifier 'nope'
shift count -1 is negative
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  nope <<= true
  return 1
}
```

```errors
unknown identifier 'nope'
'<<=' needs an integer count, not bool
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  b.q <<= -1
  return 1
}
```

```errors
no field 'q' on type (u32, u32)
shift count -1 is negative
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  b.5 <<= -1
  return 1
}
```

```errors
invalid tuple index
shift count -1 is negative
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  c[9] <<= -1
  return 1
}
```

```errors
index 9 out of bounds for [2]u32
shift count -1 is negative
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  c[9] /= 0
  return 1
}
```

```errors
index 9 out of bounds for [2]u32
integer '/=' by zero: it always traps
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  c[a] <<= -1
  return 1
}
```

```errors
dynamic index on value type [2]u32 — use a pointer or slice for dynamic access
shift count -1 is negative
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  nope >>>= 1.5
  return 1
}
```

```errors
unknown identifier 'nope'
'>>>=' needs an integer count, not float(1.5)
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  nope <<= 2 - 8
  return 1
}
```

```errors
unknown identifier 'nope'
shift count -6 is negative
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer 1 + 1.5
  return 1
}
```

```errors
defer takes a call: defer f(x)
integer and float literals do not mix: write 1.0
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer 99999999999
  return 1
}
```

```errors
defer takes a call: defer f(x)
99999999999 doesn't fit i32
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer (a, late())
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer if a > 1 { late() }
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer -late()
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer (nope)
  return 1
}
```

```errors
defer takes a call: defer f(x)
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer late().x
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer [late(); 2][0]
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  defer a as Nope
  return 1
}
```

```errors
defer takes a call: defer f(x)
unknown type 'Nope'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  let x = late() to Nope
  return 1
}
```

```errors
unknown identifier 'late'
unknown type 'Nope'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  break late when nope
  return 1
}
```

```errors
'late' names no do block or loop around this break
unknown identifier 'nope'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32) -> u32 {
  continue late when nope
  return 1
}
```

```errors
'late' names no do block or loop around this continue
unknown identifier 'nope'
```

```ents
func f(c: [2]u32) { c[9] = 1.5 }
```

```errors
index 9 out of bounds for [2]u32
cannot assign float(1.5) to u32
```

```ents
func f(c: [2]u32, a: u32) { c[a] = 1.5 }
```

```errors
dynamic index on value type [2]u32 — use a pointer or slice for dynamic access
cannot assign float(1.5) to u32
```

```ents
func f(c: [2](u32, [2]f32), a: u32) { c[a].1[0] /= 0
  c[a].1[1] %= 2
  c[a].0 /= 0
  c[a].7 <<= -1 }
```

```errors
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
integer literal at f32: write 0.0
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
'%' needs integer operands, not f32
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
integer '/=' by zero: it always traps
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
invalid tuple index
shift count -1 is negative
```

```ents
type P = (x: u32)
func f() { defer (P(1)) }
```

```errors
defer takes a call of a function: P(...) makes a value, which nothing would take
```

```ents
func f(m: [2][2]u8, a: u32) { m[a] += 1 }
```

```errors
dynamic index on value type [2][2]u8 — use a pointer or slice for dynamic access
'+=' cannot be applied to [2]u8 and int(1)
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  c[a].7 <<= -1
  return 1
}
```

```errors
dynamic index on value type [2]u32 — use a pointer or slice for dynamic access
invalid tuple index
shift count -1 is negative
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  d[a].1[0] /= 0
  return 1
}
```

```errors
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
integer literal at f32: write 0.0
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  d[a].1[5] = late()
  return 1
}
```

```errors
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
index 5 out of bounds for [2]f32
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  d[a].q = late()
  return 1
}
```

```errors
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
no field 'q' on type (u32, [2]f32)
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  d[9].0 = 1.5
  return 1
}
```

```errors
index 9 out of bounds for [2](u32, [2]f32)
cannot assign float(1.5) to u32
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  d[a].1[late()] = other()
  return 1
}
```

```errors
dynamic index on value type [2](u32, [2]f32) — use a pointer or slice for dynamic access
unknown identifier 'late'
unknown identifier 'other'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  b.5.x = late()
  return 1
}
```

```errors
invalid tuple index
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  (nope, b.5) = (late(), other())
  return 1
}
```

```errors
Line 2, col 3:
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let (x, y, z) = (late(), nope)
  return 1
}
```

```errors
unknown identifier 'late'
unknown identifier 'nope'
tuple has 2 fields, but pattern has 3
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  for i in 1.5 { late() }
  return 1
}
```

```errors
cannot iterate over float(1.5): use a count, a slice, or a pointer to a fixed-size array
unknown identifier 'late'
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (u8, u8) = (late(), 300)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign int(300) to u8
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: [2]u8 = [late(), 300]
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign int(300) to u8
```

```ents
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x = f(a: late(), b: 1.5, c: nope)
  return 1
}
```

```errors
'f' takes positional arguments
unknown identifier 'late'
unknown identifier 'nope'
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (u8, u8) = (late(), 1.5)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign float(1.5) to u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (p: u8, q: u8) = (q: late(), p: 300)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign int(300) to u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: ((u8, u8), u8) = ((late(), 300), 300)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign int(300) to u8
cannot assign int(300) to u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x = g((late(), 300))
  return 1
}
```

```errors
unknown identifier 'late'
argument 1: cannot assign int(300) to u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (u8, f32) = (late(), a)
  return 1
}
```

```errors
unknown identifier 'late'
an integer never becomes a float implicitly: write a to f32
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (u8, [2]u8) = (late(), 1)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign int(1) to [2]u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  b = (late(), 1.5)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign float(1.5) to u32
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  b = (1.5, late())
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign float(1.5) to u32
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  return (late(), 300).1
  return 1
}
```

```errors
unknown identifier 'late'
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let (x, y) = (late(), 1, 2)
  return 1
}
```

```errors
unknown identifier 'late'
tuple has 3 fields, but pattern has 2: a pattern by position has a part for each field, _ for one it skips
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let (x, y): (u8, u8) = (late(), 300)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign int(300) to u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (u8, u8) = (late(), -1)
  return 1
}
```

```errors
unknown identifier 'late'
cannot assign int(-1) to u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (u8, u8) = (nope, 1.5 + true)
  return 1
}
```

```errors
unknown identifier 'nope'
'+' cannot be applied to bool: cast it to an integer first
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  let x: (u8, (u8, u8)) = (late(), (300, nope))
  return 1
}
```

```errors
unknown identifier 'late'
unknown identifier 'nope'
cannot assign int(300) to u8
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  for i in 1.5:f64 { }
  return 1
}
```

```errors
a loop count must be an integer of at most 32 bits, not f64
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  for i in 5000000000 { }
  return 1
}
```

```errors
5000000000 doesn't fit i32
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  min(a: late(), b: nope)
  return 1
}
```

```errors
'min' takes positional arguments
unknown identifier 'late'
unknown identifier 'nope'
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  a.min(b: late())
  return 1
}
```

```errors
'min' takes positional arguments
unknown identifier 'late'
```

```ents
func g(p: (u8, u8)) -> u8 => p.0
func h(a: u32, b: u32) -> u32 => a
func f(a: u32, b: (u32, u32), c: [2]u32, d: [2](u32, [2]f32)) -> u32 {
  a.h(b: late())
  return 1
}
```

```errors
'h' takes positional arguments
unknown identifier 'late'
```

```ents
func g(p: ((u8, u8), u8)) -> u8 => p.1
func f() -> u8 => g(((late(), 300), 1))
```

```errors
unknown identifier 'late'
argument 1: cannot assign int(300) to u8
```

```ents
func g(a: u8, p: [2]u8) -> u8 => a
func f() -> u8 => g(1, [late(), 300])
```

```errors
unknown identifier 'late'
argument 2: cannot assign int(300) to u8
```

```ents
type P = (x: u8, y: u8)
func f() -> u8 => P(late(), 300).x + P(x: late(), y: 300).y
```

```errors
unknown identifier 'late'
field y: cannot assign int(300) to u8
unknown identifier 'late'
field y: cannot assign int(300) to u8
```

```ents
func f() -> (u8, u8) => (late(), 300)
```

```errors
unknown identifier 'late'
cannot assign int(300) to u8
```

```ents
global g: (u8, u8) = (late(), 300)
```

```errors
unknown identifier 'late'
cannot assign int(300) to u8
```

```ents
func f(b: bool) {
  for i in true { }
  for i in b { }
  for i in () { }
}
```

```errors
a loop count must be an integer of at most 32 bits, not bool
a loop count must be an integer of at most 32 bits, not bool
cannot iterate over (): use a count, a slice, or a pointer to a fixed-size array
```

## What a message says of a number

A float where an integer has to stand is shown by its number, and a literal as what it is before it has a type. A float cast to a range names the integer it comes to, where the range is what it misses.

```ents
func a(p: *[0.5]u8) {}
func b(p: u32#(1.0)) {}
func c() -> u8 => popcnt(1.5)
func d() -> u32#4 => 7.9 to u32#4
func e() -> u32#4 => 5000000000.5 to u32#4
func g() -> u32#4 => -1.5 to u32#4
```

```errors
array length must be an integer: it is float(0.5)
range bound must be an integer: it is float(1)
popcnt requires an integer type, got float(1.5)
cannot cast 7.9 to u32#4: it is 7, not below 4
5000000000.5 is out of the range of u32#4
-1.5 is out of the range of u32#4
```

A number in the type of a declaration is read before the functions and the constants have their names, so an unknown name in it is likened to none of them. An import that has no name of its own is likened as the import writes it.

```ents
import "env" "console.log" func(msg: []u8)
func f(x: u32#n, p: *[m]u8) {}
func g() { consolelog("hi") }
```

```errors
unknown identifier 'n'
unknown identifier 'm'
unknown identifier 'consolelog' — did you mean 'console.log'?
```

## `()` is a value

`()` is the one value of its type, the empty tuple, and takes no register: a variable, a parameter, a field, an element or a result can be one.

```ents
func nothing() { }
func same(u: ()) -> () { return u }
func count(u: (), n: u32) -> u32 => n + 1
func pair() -> ((), u32) => ((), 3)
func f(c: bool) -> u32 {
  let u = ()
  let v: () = nothing()
  let w = if c { u } else { () }
  let (x, n) = (same(w), count(v, 4))
  x = ()
  return n + count(x, 1) + pair().1
}
func early(c: bool) {
  return () when c
  return nothing()
}
test "it goes where a value goes" { assert f(true) == 10 && f(false) == 10 }
```

```ents
type Cell = (u: (), n: u32)
enum Step { Stay, Go(u: (), n: u32) }
global cell: Cell = ((), 4)
data cells: *mut [2]Cell = mut [((), 1), ((), 2)]
func go(s: Step) -> u32 => if let Go(_, n) = s { n } else { 0 }
test "it takes no room" {
  cells[1] = ((), 9)
  assert cells[1].n + cell.n == 13 && go(Go((), 5)) == 5
  assert sizeof(()) == 0 && sizeof(Cell) == 4
}
```

It has no operators, no fields and no elements. A branch that gives it is one of a set, which a branch that gives a number doesn't agree with, where a call of a function with no result gives nothing at all.

```ents
func nothing() { }
func f(c: bool, u: ()) -> u32 {
  let a = () == ()
  let b = u + 1
  let d = ().len
  let g = if c { () } else { 5:u32 }
  let h = if c { nothing() } else { 5:u32 }
  return ()
}
def k = ()
```

```errors
def cannot hold a tuple: a def is one number or bool — write a def for each part
'==' cannot be applied to () and ()
'+' cannot be applied to () and int(1)
no field 'len' on type ()
branches have different types: () and u32: give the value its type
cannot assign () to u32
```

```ents
func f() { let p = &() }
```

```errors
[1]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own
```

## Where a value in parentheses says it does not fit

What does not fit a type that is no number (a bool, `()`, a struct, a tuple, an array) says so inside the parentheses around it; a tuple written out starts at its own. For a number type it is said where the parentheses start.

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = (300)
  return 1
}
```

```errors
cannot assign int(300) to bool
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = (300)
  return 1
}
```

```errors
cannot assign int(300) to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = (300)
  return 1
}
```

```errors
cannot assign int(300) to (u8, u8)
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = (a)
  return 1
}
```

```errors
cannot assign i32 to bool
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = (a)
  return 1
}
```

```errors
cannot assign i32 to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = (a)
  return 1
}
```

```errors
cannot assign i32 to (u8, u8)
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = (true)
  return 1
}
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = (true)
  return 1
}
```

```errors
cannot assign bool to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = (true)
  return 1
}
```

```errors
cannot assign bool to (u8, u8)
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = ((1, 2))
  return 1
}
```

```errors
cannot assign (int(1), int(2)) to bool
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = ((1, 2))
  return 1
}
```

```errors
cannot assign (int(1), int(2)) to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = ((1, 2))
  return 1
}
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = (t)
  return 1
}
```

```errors
cannot assign (i32, i32) to bool
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = (t)
  return 1
}
```

```errors
cannot assign (i32, i32) to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = (t)
  return 1
}
```

```errors
cannot assign (i32, i32) to (u8, u8)
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = ([1, 2])
  return 1
}
```

```errors
cannot assign [2]int(1|2) to bool
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = ([1, 2])
  return 1
}
```

```errors
cannot assign [2]int(1|2) to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = ([1, 2])
  return 1
}
```

```errors
cannot assign [2]int(1|2) to (u8, u8)
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = (if b { 1 } else { 2 })
  return 1
}
```

```errors
cannot assign int(1|2) to bool
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = (if b { 1 } else { 2 })
  return 1
}
```

```errors
cannot assign int(1|2) to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = (if b { 1 } else { 2 })
  return 1
}
```

```errors
cannot assign int(1|2) to (u8, u8)
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: bool = (f(a, b, t))
  return 1
}
```

```errors
cannot assign i32 to bool
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: () = (f(a, b, t))
  return 1
}
```

```errors
cannot assign i32 to ()
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: (u8, u8) = (f(a, b, t))
  return 1
}
```

```errors
cannot assign i32 to (u8, u8)
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: u8 = ((1, 2))
  return 1
}
```

```errors
cannot assign (int(1), int(2)) to u8
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: f32 = ((1, 2))
  return 1
}
```

```errors
cannot assign (int(1), int(2)) to f32
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: u8 = (t)
  return 1
}
```

```errors
cannot assign (i32, i32) to u8
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: f32 = (t)
  return 1
}
```

```errors
cannot assign (i32, i32) to f32
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: u8 = ([1, 2])
  return 1
}
```

```errors
cannot assign [2]int(1|2) to u8
```

```ents
func f(a: i32, b: bool, t: (i32, i32)) -> i32 {
  let x: f32 = ([1, 2])
  return 1
}
```

```errors
cannot assign [2]int(1|2) to f32
```

```ents
func f(a: i32) => (1)
```

```errors
cannot assign int(1) to ()
```

```ents
func f(a: i32) => ((if a > 1 { 1 } else { 2 }))
```

```errors
cannot assign int(1|2) to ()
```

```ents
func f(a: i32) => (a)
```

```errors
cannot assign i32 to ()
```

```ents
func f(a: i32) => (a + 1)
```

```errors
cannot assign i32 to ()
```

```ents
func f(a: i32) { let x: bool = (if a > 1 { 1 } else { 2 }) }
```

```errors
cannot assign int(1|2) to bool
```

```ents
func f(a: i32) { let x: () = (if a > 1 { 1 } else { 2 }) }
```

```errors
cannot assign int(1|2) to ()
```

```ents
func f(a: i32) -> bool => (if a > 1 { 1 } else { 2 })
```

```errors
cannot assign int(1|2) to bool
```

```ents
func f(a: i32) -> bool => (if a > 1 { a } else { 2 })
```

```errors
cannot assign i32 to bool
```

```ents
func f(a: i32) => (if a > 1 { a } else { 2 })
```

```errors
cannot assign i32 to ()
```

```ents
func f(a: i32) => if a > 1 { 1 } else { 2 }
```

```errors
cannot assign int(1|2) to ()
```

```ents
func f(a: i32) { return (if a > 1 { 1 } else { 2 }) }
```

```errors
cannot assign int(1|2) to ()
```

```ents
func f(a: i32) => (if a > 1 { 1.5 } else { 2.5 })
```

```errors
cannot assign float(1.5|2.5) to ()
```

```ents
func f(a: i32) -> (u8, u8) => (if a > 1 { 1 } else { 2 })
```

```errors
cannot assign int(1|2) to (u8, u8)
```

```ents
func f(a: i32) => (1 + 2)
```

```errors
cannot assign int(3) to ()
```

```ents
func f(a: i32) => ((1))
```

```errors
cannot assign int(1) to ()
```

```ents
func f(a: i32) -> () => (if a > 1 { 1 } else { 2 })
```

```errors
cannot assign int(1|2) to ()
```

## A function at the top of a group, and deferred calls put in

A function declared at the top of a group says its uses of the group's variables first, variable by variable, before what else is wrong with it. The locals of an inline function's body put in at a call are numbered in the order the calls are written out, a deferred call's where a way out first runs it.

```ents
test "g" {
  let v = 1
  test "leaf" {
  }
  func v() { v = 2 }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 2:7)
```

```ents
test "g" {
  let v = 1
  func v() { v = 2 }
}
```

```errors
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 2:7)
```

```ents
func f() {
  let v = 1
  func v() { v = 2 }
}
```

```errors
'v' is already declared: a nested function cannot reuse the name of a variable in scope (first declared at 2:7)
```

```ents
test "g" {
  let v = 1
  test "leaf" {
  }
  func v() { nope() }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 2:7)
unknown identifier 'nope'
```

```ents
test "g" {
  let v = 1
  test "leaf" {
  }
  func w() { v = 2 }
  func v() { late() }
  func w() { nope() }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 2:7)
unknown identifier 'late'
'w' is already declared: a function declared in a test cannot reuse the name of a nested function in scope (first declared at 5:8)
unknown identifier 'nope'
```

```ents
test "g" {
  let v = 1
  func v() { nope() }
}
```

```errors
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 2:7)
unknown identifier 'nope'
```

```ents
func f() {
  let v = 1
  func v() { nope() }
}
```

```errors
'v' is already declared: a nested function cannot reuse the name of a variable in scope (first declared at 2:7)
unknown identifier 'nope'
```

```ents
test "g" {
  test "leaf" {
  }
  let v = 1
  func v() { v = 2 }
  let w = late()
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 4:7)
unknown identifier 'late'
```

```ents
test "g" {
  let v = 1
  let u = 2
  test "leaf" {
  }
  func w(a: u8) -> u8 { nope()
    v = 2
    late()
    u = 3
    v = u
    return 300 }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
'u' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
'u' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
unknown identifier 'nope'
unknown identifier 'late'
cannot assign int(300) to u8
```

```ents
test "g" {
  let v = 1
  test "leaf" {
    v = 2
  }
  func v() { v = 2 }
  func x() { v = 3 }
}
```

```errors
a test that holds tests runs only them: move this statement into a test of its own
'v' is a variable of the group "g", whose statements are never run (12.3): a test nested in it cannot use it
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
'v' is already declared: a function declared in a test cannot reuse the name of a variable in scope (first declared at 2:7)
'v' is a variable of the group "g", whose statements are never run (12.3): a function declared at its top cannot use it
```

```ents
global g: u32 = 0
inline func f(a: u32) { let t = a * 2
  g += t }
inline func h(a: u64) -> u32 { let t = a + 1
  return t as u32 }
export func e(c: bool) -> u32 {
  defer f(1)
  let x = h(2)
  defer f(h(3))
  return 7 when c
  let y: f32 = 1.5
  f(4)
  return x + h(5)
}
test "t" { assert e(true) == 7
  assert e(false) == 9 }
```

```errors
t as u32 on a u64 drops its high 32 bits: write t to u32
```

```ents
global g: u32 = 0
inline func f(a: u32) { let t = a * 2
  g += t }
export func e(c: bool) -> u32 {
  f(1)
  do {
    defer f(2)
    let q: u64 = 5
    break when c
    f(3)
  }
  defer f(4)
  for i in 3 {
    defer f(5)
    continue when c
    f(6)
  }
  return g
}
```

```ents
global g: u32 = 0
inline func f(a: u32) { let t = a * 2
  g += t }
func k(a: u32) { g += a }
inline func h(a: u64) -> u32 { let t = a + 1
  defer f(8)
  defer k(9)
  return t as u32 }
export func e(c: bool) -> u32 {
  defer k(h(1) + h(2))
  let z = h(3)
  return 7 when c
  return z
}
```

```errors
t as u32 on a u64 drops its high 32 bits: write t to u32
```

## A length that is measured, a field named once, one struct result

A fill of a constant number that is only measured is not written: its length is a plain constant, which what is computed with it folds, and it counts for nothing toward the registers of its function. Any other literal that is measured is computed and counts. The length of an array is no place: nothing is assigned to it. A struct type names a field once. One result that is a struct is that struct, its names its own, and takes no struct of other names; several results are filled by position, and a literal fills one struct result by position or by name.

```ents
export func f() -> u32 => [0:u8; 100000].len
```

```ents
export func f() -> u32 => [[0:u8, 1]; 100000].len
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 100000 times, is 100000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
export func f(x: u8) -> u32 => [x; 100000].len
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u8, written out 100000 times, is 100000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
export func f() -> u32 => [1.5; 100000].len + [0:u8; 60000].len
```

```ents
export func f() -> u32 => [0:u8; 100000].len - 1
```

```ents
export func f() -> u32 => [1 + 2; 100000].len
```

```ents
def k = 7:u8
export func f() -> u32 => [k; 100000].len
```

```ents
export func f() -> u32 => ([0:u8; 100000]).len
```

```ents
export func f() -> u32 => [sizeof(u32); 100000].len
```

```ents
export func f() -> u32 => [true; 100000].len
```

```ents
type P = (x: u8, x: u8)
```

```errors
field 'x' is declared twice
```

```ents
func f(p: (a: u8, a: u16)) -> u8 => 1
```

```errors
field 'a' is declared twice
```

```ents
func g() -> (x: u8, y: u8) => (x: 1, y: 2)
func f() -> (p: u8, q: u8) => g()
```

```ents
func g() -> (x: u8, y: u8) => (x: 1, y: 2)
func f() -> (p: u8, q: u8) { return g() }
```

```ents
func g() -> (x: u8, y: u8) => (x: 1, y: 2)
func f() -> (p: u8, q: u8) { let v = g()
  return v }
```

```ents
func f() -> (p: u8, q: u8) => (1, 2)
```

```ents
func f() -> (p: u8, q: u8) => (q: 1, p: 2)
```

```ents
type T = (p: u8, q: u8)
func g() -> (x: u8, y: u8) => (x: 1, y: 2)
func f() -> T => g()
```

```errors
cannot assign (x: u8, y: u8) to T
```

```ents
func f(v: [3]u8) { v.len = 3 }
```

```errors
cannot assign to .len: the length of [3]u8 is a constant of its type
```

```ents
global g: [3]u8 = [1, 2, 3]
func f(p: (x: [3]u8, y: u8)) { g.len += 1
  p.x.len = 2 }
```

```errors
cannot assign to .len: the length of [3]u8 is a constant of its type
cannot assign to .len: the length of [3]u8 is a constant of its type
```

```ents
export func f() -> u32 => [0:u8; 3].len + [1.5; 2].len + [true; 4].len
```

```ents
export func g(x: u8) -> u32 => [x; 3].len
```

```ents
export func h() -> u32 => [[0:u8, 1]; 3].len
```

```ents
func k() -> u8 => 1
export func h() -> u32 => [k(); 3].len
```

```ents
export func h() -> u32 => [1 + 2; 3].len + [sizeof(u32); 2].len
```

```ents
export func f() -> u32 => [0:u8; 3].len + 1
```

```ents
export func f() -> u32 => [0:u8; 3].len << 1
```

```ents
export func f() -> f64 => [0:u8; 3].len to f64
```

```ents
global g = [0:u8; 3].len + 1
export func f() -> u32 => g
```

```ents
type P = (x: i32, x: i64)
export func f(p: P) -> i64 => p.x
```

```errors
field 'x' is declared twice
```

```ents
func f(p: (x: i32, y: Nope, x: i32, x: u8)) -> i32 => p.y
```

```errors
unknown type 'Nope'
field 'x' is declared twice
field 'x' is declared twice
```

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

```ents
type A = (x: u8, y: u8)
func results(v: A) -> (p: u8, q: u8) => v
func literal() -> ((p: u8, q: u8)) => (1, 2)
func named() -> ((p: u8, q: u8)) => (q: 2, p: 1)
func same(v: (p: u8, q: u8)) -> ((p: u8, q: u8)) => v
func unnamed(v: A) -> ((u8, u8)) => v
test "one struct result and several results" {
  let v: A = (x: 1, y: 2)
  assert results(v).q == 2
  assert literal().p == 1 && named().q == 2
  assert same((p: 3, q: 4)).q == 4
  assert unnamed(v).1 == 2
}
```

```ents
type S = (a: [3]u8, n: u32)
func by_value(a: [3]u8) -> u32 {
  a.len = 7
  return a.len
}
func a_field(s: S) {
  s.a.len = late()
  s.a.len += 1
}
```

```errors
cannot assign to .len: the length of [3]u8 is a constant of its type
cannot assign to .len: the length of [3]u8 is a constant of its type
unknown identifier 'late'
cannot assign to .len: the length of [3]u8 is a constant of its type
```

```ents
type V = (ptr: u32, len: u32)
export func parts(v: V) -> u32 {
  v.len = 2
  return v.len
}
test "a field a struct calls len" { assert parts((1, 5)) == 2 }
```

```ents
func next() -> u8 => 1
export func calls() -> u32 => [next(), 2].len
```

```ents
func next() -> u8 => 1
export func calls() -> u32 => [next(); 100000].len
```

```errors
function 'calls' needs more than 50000 registers, the most a wasm function has (here u8, written out 100000 times, is 100000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

## The hint among constants

The hint names the element that decided the type. It is left out where the type is unsigned and every element is a constant at least 0 with the largest below the type's most: a signed type, a constant that is the type's most, a negative constant and an element that is no constant each bring it back.

```ents
func f(a: u8) { let v = [0 * 70000, 6:i16] }
```

```errors
array elements must agree (widen 6:i16 or give this element a type): cannot assign int(70000) to i16
```

```ents
func f(a: u8) { let v = [0 * 70000, -6:i16] }
```

```errors
array elements must agree (widen -6:i16 or give this element a type): cannot assign int(70000) to i16
```

```ents
func f(a: u8) { let v = [0 * 40000, 32767:i16] }
```

```errors
array elements must agree (widen 32767:i16 or give this element a type): cannot assign int(40000) to i16
```

```ents
func f(a: u8) { let v = [0 * 70000, 65535:u16] }
```

```errors
array elements must agree (widen 65535:u16 or give this element a type): cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [0 * 70000, 65534:u16] }
```

```errors
cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [9 * 70000 / 70000, 6:u16] }
```

```errors
cannot assign int(630000) to u16
cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [0 * 70000, 6:u16, 65535] }
```

```errors
array elements must agree (widen 6:u16 or give this element a type): cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [0 * 70000, 6:u16, 7] }
```

```errors
cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [0 * 70000, 1:u16 + 5] }
```

```errors
cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [0 * 5000000000, 6:u32] }
```

```errors
cannot assign int(5000000000) to u32
```

```ents
func f(a: u8) { let v = [0 * 5000000000, 4294967295:u32] }
```

```errors
array elements must agree (widen 4294967295:u32 or give this element a type): cannot assign int(5000000000) to u32
```

```ents
func f(a: u8) { let v = [0 * 5000000000, 6:i32] }
```

```errors
array elements must agree (widen 6:i32 or give this element a type): 5000000000 doesn't fit i32
```

```ents
func f(a: u8) { let v = [0 * 5000000000, 6:u64] }
```

```ents
func f(a: u8) { let v = [0 * 500, 0:u8] }
```

```errors
cannot assign int(500) to u8
```

```ents
func f(a: u8) { let v = [1 & -128, 6:u8] }
```

```errors
cannot assign int(-128) to u8
```

```ents
func f(a: u8) { let v = [0 * 500, 6:u8, a] }
```

```errors
array elements must agree (widen 6:u8 or give this element a type): cannot assign int(500) to u8
```

```ents
func f(a: u8) { let v = [0 * 500, 6:u8 + a] }
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(500) to u8
```

```ents
func f(a: u8) { let v = [0 * 500, 3:u8, 9:u8] }
```

```errors
cannot assign int(500) to u8
```

```ents
func f(a: u8) { let v = [0 * 500, if true { 3:u8 } else { 9:u8 }] }
```

```errors
cannot assign int(500) to u8
```

```ents
func f(a: u8) { let v = [3 / 2147483647, 255:u8] }
```

```errors
array elements must agree (widen 255:u8 or give this element a type): cannot assign int(2147483647) to u8
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([3 / 2147483647, 255:u8]) }
```

```errors
array elements must agree (widen 255:u8 or give this element a type): cannot assign int(2147483647) to u8
```

```ents
func f(a: u8) { let v = [0 * 70000, 6:u16] }
```

```errors
cannot assign int(70000) to u16
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([0 * 70000, 6:u16]) }
```

```errors
cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [0 & 70000, 6:u16] }
```

```errors
cannot assign int(70000) to u16
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([0 & 70000, 6:u16]) }
```

```errors
cannot assign int(70000) to u16
```

```ents
func f(a: u8) { let v = [6:u16, 0 * -2147483648] }
```

```errors
cannot assign int(-2147483648) to u16
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([6:u16, 0 * -2147483648]) }
```

```errors
cannot assign int(-2147483648) to u16
```

```ents
func f(a: u8) { let v = [1 % 0x7fffffff, 1, 1 + 5:u8, 4] }
```

```errors
cannot assign int(2147483647) to u8
```

```ents
func g(p: [4]u8) { }
func f(a: u8) { g([1 % 0x7fffffff, 1, 1 + 5:u8, 4]) }
```

```errors
cannot assign int(2147483647) to u8
```

```ents
func f(a: u8) { let v = [1 & -128, -2147483648, 0x0:u8] }
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(-128) to u8
array elements must agree (widen the other element or give this element a type): cannot assign int(-2147483648) to u8
```

```ents
func g(p: [3]u8) { }
func f(a: u8) { g([1 & -128, -2147483648, 0x0:u8]) }
```

```errors
array elements must agree (widen the other element or give this element a type): cannot assign int(-128) to u8
array elements must agree (widen the other element or give this element a type): cannot assign int(-2147483648) to u8
```

```ents
func f(a: u8) { let v = [300, 1:u8] }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(300) to u8
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([300, 1:u8]) }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(300) to u8
```

```ents
func f(a: u8) { let v = [1:u8, 300] }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(300) to u8
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([1:u8, 300]) }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(300) to u8
```

```ents
func f(a: u8) { let v = [a, 300] }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([a, 300]) }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
func f(a: u8) { let v = [300, a] }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([300, a]) }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
func f(a: u8) { let v = [70000 * 0, a] }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(70000) to u8
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([70000 * 0, a]) }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(70000) to u8
```

```ents
func f(a: u8) { let v = [a, 1 - 2] }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(-1) to u8
```

```ents
func g(p: [2]u8) { }
func f(a: u8) { g([a, 1 - 2]) }
```

```errors
array elements must agree (widen a or give this element a type): cannot assign int(-1) to u8
```

```ents
func f(a: u8) { let v = [1:u8, -1, 300] }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(-1) to u8
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(300) to u8
```

```ents
func g(p: [3]u8) { }
func f(a: u8) { g([1:u8, -1, 300]) }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(-1) to u8
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(300) to u8
```

```ents
func f(a: u8) { let v = [256 - 1, 1:u8, 256] }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(256) to u8
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(256) to u8
```

```ents
func g(p: [3]u8) { }
func f(a: u8) { g([256 - 1, 1:u8, 256]) }
```

```errors
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(256) to u8
array elements must agree (widen 1:u8 or give this element a type): cannot assign int(256) to u8
```

A literal too large for the `i32` it is by default says which type to write: one that holds the elements beside it too. Of a number that is computed it is the literals that get one, also where the result fits.

```ents
def all = 0xffffffff
func f() { let v = [all, -1] }
func g() { let v = ([1, -5], [all]) }
func h() { let v = [5000000000, -1][0] }
func i() -> i32 { let a = 5000000000 - 5000000000  return a }
func j() -> i32 { let a = (5000000000 - 5000000000, 1).0  return a }
func k() -> i32 { let a: i32 = 5000000000 - 5000000000  return a }
func l(comptime T: int) -> T => 4294967295 as T
```

```errors
4294967295 doesn't fit i32: write 4294967295:i64
4294967295 doesn't fit i32: write 4294967295:i64
5000000000 doesn't fit i32: write a type on the literals it is computed from
5000000000 doesn't fit i32: write a type on the literals it is computed from
5000000000 doesn't fit i32: write a type on the literals it is computed from
5000000000 doesn't fit i32: write a type on the literals it is computed from
5000000000 doesn't fit i32: write a type on the literals it is computed from
5000000000 doesn't fit i32
5000000000 doesn't fit i32
4294967295 doesn't fit i32: write (4294967295:u32) as T
```

An integer that no number of a float type is near is no float of it, however it is written.

```ents
func f() -> f32 => 340282366920938463463374607431768211456
func g(c: bool) -> f32 => if c { 1 } else { 1 << 128 }
func h(comptime T: float) -> T => 1 << 128
func i(comptime T: float) -> T => 3
```

```errors
integer literal at f32: the type holds no number that large
integer literal at f32: the type holds no number that large
340282366920938463463374607431768211456 is not a value of every type T: float may be, such as f32
integer literal at the type parameter T: write 3.0
```

## Numbers: what follows a refusal, and what is written once

These are rules of numbers, found with values: a float literal that meets an integer proposes the float the value is given to; a refused meeting of a float and an integer is held to the float for the next operand only, and what is computed from it, stored, cast or called on is refused with it; a cast of what is refused is of its type, unless a constant in it is refused; past a condition that always traps no variable is read unassigned; a def whose value is refused is refused where it is named, and no variable of its name is read; a literal that does not fit i32 is named where it stands in a builtin's arguments, and a shift's left operand says which types would do. In the module, a cast that is written is kept once where a builtin uses it twice, a deferred call keeps its operands in the same locals each time it is written out, a body put in keeps its block where it returns from a loop that never runs, and a global with no type written has no range.

```ents
func id(v: f32) -> f32 => v
func f(x: f32) -> f32 => 1:i8 * 2.0
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) { let y: f32 = 1:i8 * 2.0 }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) { let y: f32 = 0.0
 y = 1:i8 * 2.0 }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) { let y: f32 = 0.0
 y += 1:i8 * 2.0 }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) { id(1:i8 * 2.0) }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
global g: f32 = 1:i8 * 2.0
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) { let p: (a: f32, b: u8) = (1:i8 * 2.0, 1) }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) { let p: [1]f32 = [1:i8 * 2.0] }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) -> f32 => abs(1:i8 * 2.0)
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) -> f32 => if x > 1.0 { 1:i8 * 2.0 } else { 1.0 }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f32
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) -> f32 => (1:i8 * 2.0) to f32
```

```errors
float literal 2.0 meets i8: write (1:i8) to f64
```

```ents
func id(v: f32) -> f32 => v
func f(x: f32) -> f32 => if 1:i8 * 2.0 > 1.0 { x } else { x }
```

```errors
float literal 2.0 meets i8: write (1:i8) to f64
```

```ents
func f() -> u64 => nope to f32
```

```errors
unknown identifier 'nope'
cannot assign f32 to u64
```

```ents
func f() -> u64 => (1.5 / 0.5:u16) to f32
```

```errors
cannot assign float(0.5) to u16
float literal 1.5 meets u16: write (0.5:u16) to f64
```

```ents
func f() -> u64 => (1:f64 + 1:i64) to f32
```

```errors
integer literal at f64: write 1.0
an integer never becomes a float implicitly: write (1:i64) to f64
```

```ents
func f() -> u64 => (1.5 + 1:u16) to f32
```

```errors
float literal 1.5 meets u16: write (1:u16) to f64
cannot assign f32 to u64
```

```ents
func f(a: f32) -> f32 => (1:f64 + 1:i64) * a
```

```errors
integer literal at f64: write 1.0
an integer never becomes a float implicitly: write (1:i64) to f64
```

```ents
func f(a: f32, b: f64, c: i64) -> f32 => (b + c) * a
```

```errors
an integer never becomes a float implicitly: write c to f64
```

```ents
func f(a: f32, b: f64, c: i64) -> f32 => (b + c) + (c + a)
```

```errors
an integer never becomes a float implicitly: write c to f64
an integer never becomes a float implicitly: write c to f32
```

```ents
func f(a: u8, b: f64, c: i64) -> u32 { let x = b + c
 return x }
```

```errors
an integer never becomes a float implicitly: write c to f64
```

```ents
func f(a: u8, b: f64, c: i64) -> u32 => -(b + c)
```

```errors
an integer never becomes a float implicitly: write c to f64
```

```ents
func twice(a: u32) -> u32 => a
func f() -> u32 => (1:f64 + 2.5).twice()
```

```errors
integer literal at f64: write 1.0
```

```ents
func twice(a: u32) -> u32 => a
func f(b: f64, c: i64) -> u32 => (b + c).twice()
```

```errors
an integer never becomes a float implicitly: write c to f64
```

```ents
func twice(a: u32) -> u32 => a
func f() -> u32 => (1:f64).twice()
```

```errors
integer literal at f64: write 1.0
```

```ents
func f() -> u32 => (1:f64 + 2.5) to f32
```

```errors
integer literal at f64: write 1.0
cannot assign f32 to u32
```

```ents
func f(a: u32) -> (r: u32) {
  if a / 0:u32 { r ^= 1 }
}
```

```errors
condition must be bool, not u32
```

```ents
func f(a: u32) -> (r: u32) {
  if a / 0:u32 > 1 { r ^= 1 }
}
```

```ents
func f(a: u32) -> (r: u32) {
  if a / 0:u32 > 1 { r = 1 }
  r += 1
}
```

```ents
func f(a: u32) -> (r: u32) {
  if a / 0:u32 { r = 2 } else { r ^= 1 }
  r += 1
}
```

```errors
condition must be bool, not u32
```

```ents
global g4: i16 = (k1 as i8):i16
```

```errors
unknown identifier 'k1'
```

```ents
global g4: i16 = (k1 as i8) as i16
```

```errors
unknown identifier 'k1'
global initializer must be a compile-time constant
```

```ents
global g4: i16 = (1.5 % 2) to i16
```

```errors
'%' needs integer operands, not float(1.5)
global initializer must be a compile-time constant
```

```ents
global g4: i16 = ((1.5 % 2) to i8):i16
```

```errors
'%' needs integer operands, not float(1.5)
```

```ents
def b = c
func f(a: u8, b: f32) -> u64 => b
```

```errors
unknown identifier 'c'
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
global c: u8 = 1
def b = c
func f(a: u8, b: f32) -> u64 => b
```

```errors
def value must be a compile-time constant
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
cannot assign f32 to u64
```

```ents
def b = abs()
func f(a: u8, b: f32) -> u64 => b
```

```errors
abs expects 1 argument, got 0
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)
```

```ents
def b = c
func f(a: u8) -> u64 { let b: f32 = 1.0
 return b }
```

```errors
unknown identifier 'c'
'b' is already declared in this scope (first declared at 1:5)
```

```ents
func c() {}
def b = c
func f(a: u8, b: f32) -> u64 => b
```

```errors
'c' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
'b' is already declared: a parameter cannot reuse the name of a def (first declared at 2:5)
```

```ents
func f() -> i32 => max(1, 9223372036854775807)
```

```errors
9223372036854775807 doesn't fit i32
```

```ents
func f() { let x = max(1, 9223372036854775807) }
```

```errors
9223372036854775807 doesn't fit i32: write a type on the literals it is computed from
```

```ents
func f(a: i32) -> i32 => a + max(1, 4294967296)
```

```errors
4294967296 doesn't fit i32
```

```ents
func f() {
  defer abs(4294967296)
}
```

```errors
4294967296 doesn't fit i32
```

```ents
func f() {
  abs(4294967296)
}
```

```errors
4294967296 doesn't fit i32
```

```ents
func f(a: u32) -> i64 => 4294967296 << a
```

```errors
4294967296 doesn't fit i32: write the type it is used as, 4294967296:i64 or 4294967296:u64
```

```ents
func f(a: u32) { let x = 4294967295 >>> a }
```

```errors
4294967295 doesn't fit i32: write the type it is used as, 4294967295:u32 or 4294967295:i64
```

```ents
func f(a: u32) { let x = (4294967295 + 1) >> a }
```

```errors
4294967295 doesn't fit i32: write a type on the literals it is computed from
```

An index of an array held by value is computed as any other is, though it picks the element where the program is compiled.

```ents
def third = 5000000000 % 3
func read(vs: [3]u32) -> u32 => vs[4294967290 - 4294967289]
func picked(c: bool, vs: [3]u32) -> u32 { vs[4294967290 % 3] = 1  return vs[third] }
func right(vs: [3]u32) -> u32 => vs[(4294967290:u32) % 3] + vs[7 % 3]
```

```errors
4294967290 doesn't fit i32: write a type on the literals it is computed from
4294967289 doesn't fit i32: write a type on the literals it is computed from
4294967290 doesn't fit i32: write a type on the literals it is computed from
5000000000 doesn't fit i32: write a type on the literals it is computed from
```

Where each literal fits, the index is the number that they come to, and picks that element.

```ents
func held(a: u32, b: u32, c: u32) -> u32 { let vs = [a, b, c]  return vs[5 % 3] * 100 + vs[(7 - 6) << 1] * 10 + vs[8 / 2 - 4] }
func parts(t: (u8, u8), x: u8) -> u8 { let vs = [t.0, t.1, x]  return vs[-3 + 4] }
test "the element at that index" { assert held(1, 2, 3) == 331 && parts((4, 5), 6) == 5 }
```

```ents
global g2: i64 = 0
global g3: i64 = 5
export func f(v13: i32) { g2 = max(g3, v13 to i64) }
```

```ents
export func f(v: (x: [2]i32, y: u8)) -> i64 => min(v.x[0] as i64, 1)
```

```ents
func f() -> f64 {
  defer max(7, if true { 1 } else { 1 })
  return 1.0
  let v14 = 1
}
```

```ents
func f(a: i32) -> f64 {
  defer max(7, a + 1)
  if a > 1 { return 1.0 }
  let v14 = 1
  return 2.0
}
```

```ents
func f(a: i32) -> f64 {
  defer max(7, a + 1)
  return 1.0
  return 2.0
}
```

```ents
func f(a: i32) {
  defer max(7, a + 1)
  return
  let v14 = 1
}
```

```ents
global g2: i32 = 0
inline func f3() -> bool { for i4 in 0 { return true }
  return true }
export func f() { g2 += if f3() { abs(4) } else { 0b100 } }
```

```ents
global g2: i32 = 0
inline func f3() { for i4 in 0 { return }
  g2 = 1 }
export func f() { f3() }
```

```ents
global g2: i32 = 0
inline func f3() -> i32 { for i4 in 0 { if g2 > 1 { return 2 } }
  return 1 }
export func f() { g2 = f3() }
```

```ents
global g2: i32 = 0
inline func f3() -> i32 { for i4 in 0 { g2 = if g2 > 1 { return 2 } else { 3 } }
  return 1 }
export func f() { g2 = f3() }
```

```ents
global g6 = min(1, 1:u32)
export func put() { g6 = 70000 }
export func f() -> u16 => g6 as u16
```

```ents
global g6 = min(1, 1:u32)
export func f() -> u32 { g6 += 70000
 return (g6 as u8) + 1 }
```

```ents
def k1 = -0.5 - abs(1.0:f32)
export func f() -> f32 => k1
```

```ents
def k1 = abs(1.0) * -10.0:f32
export func f() -> f32 => k1
```

```ents
def k1 = 1.5:f32 + 0.5
export func f() -> f32 => k1
```

```ents
type Step = (dx: i32, dy: i32)
export "f" func f() -> i32 {
  let s = (dx: 4294967295, dy: 2) as Step
  return s.dx
}
```

```errors
4294967295 doesn't fit i32
```

```ents
func f() -> i32 {
  let s = [4294967296, 2] as [2]i32
  return s[0]
}
```

```errors
4294967296 doesn't fit i32
```

## Positions and names in a set, casts held by value, a global's length at the two levels

A literal that gives its first fields by position and the rest by name meets its struct as an element and as a branch, under a written type or beside a struct value; one the struct does not take (a name given twice, a name it has not, too many parts) is refused in the set. A struct, a tuple or a fixed array held by value is cast only to the type it is already: names drop, in the elements of an array too, a struct is a struct of the same fields under another name, and no part is widened (#868). The length of a global is a constant in a function's body, also in a literal that is settled after the body, and none in a constant of the module. A constant computed from literals that a wider float then meets is one constant of the wider type; arithmetic on floats that have their type runs, and is widened after (#890). A bool is 0 or 1 in its register: given a signed type of 8 or of 16 bits it is the number as it stands, and one that a literal of constants gives is the float's constant where it is converted to a float (#896).

```ents
type T = (x: u32, w: u32)
func f(a: u32) -> u32 { let v: [2]T = [(a, w: a + 1), (w: 4, x: 3)]
 return v[0].w }
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, a: u32) -> T => if c { (a, x: a) } else { (1, 2) }
```

```errors
branches have different types: (int(1), int(2)) and (u32, x: u32): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, t: T) { let v = if c { (9, w: 8) } else { t } }
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, t: T) { let v = [(9, w: 8), t] }
```

```ents
func f(c: bool) { let v = if c { (9, w: 8) } else { (1, w: 2) } }
```

```ents
func f(c: bool) { let v = [(9, w: 8), (1, w: 2)] }
```

```ents
func f(c: bool) { let v = [(9, w: 8), (x: 1, w: 2)] }
```

```errors
elements have different types: (int(9), w: int(8)) and (x: int(1), w: int(2)) (give the array its type)
```

A literal with names gives the fields of a set their order only where each of its parts has a concrete type. The address of a literal that has no type yet is no such part.

```ents
func f() { let v = [(a: 1, b: 2), (3, 4)] }
```

```errors
elements have different types: (a: int(1), b: int(2)) and (int(3), int(4)) (give the array its type)
```

```ents
func f() { let v = [(a: 1:i64, b: 2), (3, 4)] }
```

```errors
elements have different types: (a: i64, b: int(2)) and (int(3), int(4)) (give the array its type)
```

```ents
func f(c: bool) { let v = if c { (3, 4) } else { (a: 1:i64, b: 2) } }
```

```errors
branches have different types: (a: i64, b: int(2)) and (int(3), int(4)): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
func f() { let v = [(a: 1:i64, b: &2), (3, &4)] }
```

```errors
elements have different types: (a: i64, b: *int(2)) and (int(3), *int(4)) (give the array its type)
```

```ents
func f() { let v = [(a: 1:i64, b: &2), (3:i64, &(4:u32))] }
```

```errors
elements have different types: (a: i64, b: *int(2)) and (i64, *u32) (give the array its type)
```

```ents
func f(c: bool) { let v = if c { (a: 1:i64, b: &2) } else { (3, &4) } }
```

```errors
branches have different types: (a: i64, b: *int(2)) and (int(3), *int(4)): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
func numbers() -> i64 {
  let v = [(a: 1:i64, b: 2:u32), (3, 4)]
  return v[1].a
}
func bytes() -> i64 {
  let v = [(3, &4), (a: 1:i64, b: &(2:u8))]
  return v[0].a + v[0].b.*
}

test "a literal whose every part has a type orders the fields" {
  assert numbers() == 3
  assert bytes() == 7
}
```

```ents
func f(c: bool) { let v: [2](x: u8, w: u8) = [(9, w: 8), (1, 2)] }
```

```ents
type T = (x: u32, w: u32, z: u8)
func f(c: bool) -> u32 { let v: [2]T = [(9, z: 1, w: 8), (1, 2, z: 3)]
 return v[0].x }
```

```ents
type T = (x: u32, w: u32)
func take(t: T) -> u32 => t.w
func f(c: bool, a: u32) -> u32 => (if c { (a, w: 1) } else { (w: 2, x: a) }).take()
```

```ents
type T = (x: u32, w: u32)
func take(t: T) -> u32 => t.w
func f(c: bool, a: u32) -> u32 => (a, w: 1).take()
```

```ents
type T = (x: u32, w: u32)
func take(t: T) -> u32 => t.w
func f(c: bool, a: u32) -> u32 => (a, w: 1).w
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, a: u32) -> u32 { let v: (T, u8) = if c { ((a, w: 1), 2) } else { ((w: 2, x: a), 3) }
 return v.0.w }
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, a: u32) -> u32 { let v: T = if c { (a, x: a) } else { (1, 2) }
 return v.w }
```

```errors
branches have different types: (int(1), int(2)) and (u32, x: u32): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, a: u32) -> u32 { let v: [1]T = [if c { (a, x: a) } else { (1, 2) }]
 return v[0].w }
```

```errors
branches have different types: (int(1), int(2)) and (u32, x: u32): give the value its type, as in let v: T = ..., and each branch is checked against T
```

```ents
type T = (x: u32, w: u32)
func f(c: bool, a: u32, t: T) -> u32 { let v = [(a, x: a), t]
 return v[0].w }
```

```errors
elements have different types: (u32, x: u32) and T (give the array its type)
```

```ents
func a(p: (u8, u8)) -> u16 => (p as (u16, u16)).0
```

```errors
cannot cast (u8, u8) to (u16, u16)
```

```ents
func b(v: [2]u8) -> u16 => (v as [2]u16)[0]
```

```errors
cannot cast [2]u8 to [2]u16
```

```ents
func c(p: ([2]u8, u8)) -> u16 => (p as ([2]u16, u8)).0[0]
```

```errors
cannot cast ([2]u8, u8) to ([2]u16, u8)
```

```ents
func d(p: (x: i8, y: i8)) -> i32 => (p as (i32, i32)).0
```

```errors
cannot cast (x: i8, y: i8) to (i32, i32)
```

```ents
type P = (x: i32, y: i32)
type Q = (x: i32, y: i32)
export func names(p: (dx: i32, dy: i32)) -> i32 => (p as (i32, i32)).0
export func same(p: P) -> i32 => (p as Q).y
export func points(v: [2]P) -> i32 => (v as [2](i32, i32))[1].0
export func assigned(v: [2][2]P) -> i32 {
  let w: [2][2](i32, i32) = v
  return w[1][0].1
}
```

```ents
type P = (x: i32, y: i32)
func f(p: (i32, i32)) -> i32 => (p as P).y
```

```errors
cannot cast (i32, i32) to P
```

```ents
type P = (x: i32, y: i32)
func f(p: (dx: i32, dy: i32)) -> i32 => (p as P).y
```

```errors
cannot cast (dx: i32, dy: i32) to P
```

```ents
type P = (x: i32, y: i32)
func f(v: [2](i32, i32)) -> i32 => (v as [2]P)[0].y
```

```errors
cannot cast [2](i32, i32) to [2]P
```

```ents
type P = (x: i32, y: i32)
func f(v: [2](i32, i32)) -> i32 { let w: [2]P = v
 return w[0].y }
```

```errors
cannot assign [2](i32, i32) to [2]P
```

```ents
type P = (x: i32, y: i32)
func f(v: [2]P) -> i32 { let w: [2](a: i32, b: i32) = v
 return w[0].a }
```

```errors
cannot assign [2]P to [2](a: i32, b: i32)
```

```ents
func f(v: [2]u8) -> u8 => (v as [3]u8)[0]
```

```errors
cannot cast [2]u8 to [3]u8
```

```ents
func f(v: (u8, u8)) -> u8 => (v as [2]u8)[0]
```

```errors
cannot cast (u8, u8) to [2]u8
```

```ents
func f(v: (u8, bool)) -> u8 => (v as (u8, u8)).1
```

```errors
cannot cast (u8, bool) to (u8, u8)
```

```ents
type P = (x: i32, y: i32)
func g(v: [2](i32, i32)) -> i32 => v[1].0
func f(v: [2]P) -> i32 => g(v)
```

```ents
type P = (x: i32, y: i32)
func f(v: [2]P, c: bool, w: [2](i32, i32)) -> i32 { let z = if c { v } else { w }
 return z[0].0 }
```

```ents
func f(p: (i32, i32)) -> i32 => (p as (x: i32, y: i32)).y
```

```errors
cannot cast (i32, i32) to (x: i32, y: i32)
```

```ents
global x: [3]u8 = [1, 2, 3]
global n: u32 = x.len
def width = x.len
```

```errors
global initializer must be a compile-time constant
def value must be a compile-time constant
```

```ents
global g = [1:u32, 2]
global k: [2]u8 = [1; g.len]
export func f() -> u8 => k[1]
```

```errors
repeat count must be a compile-time integer
```

```ents
global g = [1:u32, 2]
global k: [g.len]u8 = [1, 2]
```

```errors
array length must be a compile-time constant
```

```ents
global g = [1:u32, 2]
type T = [g.len]u8
```

```errors
array length must be a compile-time constant
```

```ents
global g = [1:u32, 2]
func h(a: [g.len]u8) {}
```

```errors
array length must be a compile-time constant
```

```ents
global g: [3]u32 = [1, 2, 3]
export func f() -> u32 {
  let v = [[g.len]]
  return v[0][0]
}
```

```ents
global g: [3]u32 = [1, 2, 3]
export func f() -> u32 {
  let v: (a: [1]u32, b: u8) = ([g.len], 2)
  return v.a[0]
}
```

```ents
global g: [3]u32 = [1, 2, 3]
export func f(c: bool) -> u32 {
  let v = if c { [g.len, 1] } else { [5, g.len] }
  return v[0] + v[1]
}
```

```ents
global g: [3]u32 = [1, 2, 3]
export func f() -> u32 => g.len
```

```ents
global g: [3]u32 = [1, 2, 3]
export func f() -> u32 => min(g.len, 2) + max(g.len - 1, 7)
```

```ents
global g = (1:u32, [1:u32, 2])
def d = g.1.len + 1
global z: [2]u8 = [g.1.len as u8, 1]
```

```errors
def value must be a compile-time constant
global initializer must be a compile-time constant
```

```ents
global g = [1:u32, 2]
def n = sizeof([2]u32) + g.len
func f() -> u32 { let x: [n]u8
 return x.len }
```

```errors
def value must be a compile-time constant
'x' may be unassigned here: assign it on every path before reading it
```

```ents
global g = [1:u32, 2]
global t: (u32, u8) = (g.len, 1)
```

```errors
global initializer must be a compile-time constant
```

```ents
export func f() -> f64 => (1.0 + 1.0):f32
```

```ents
export func f() -> f64 => ((0.1:f32) + (0.2:f32)):f32
```

```ents
export func f() -> f64 => (0.1 + 0.2):f32
```

```errors
cannot assign float(0.30000000000000004) to f32: not exactly representable
```

```ents
export func f() -> f64 { let x: f64 = (1.5 * 2.0):f32
 return x }
```

```ents
export func f(a: f64) -> f64 => a + (1.0 + 1.0):f32
```

```ents
export func f(v: bool) -> i16 => max(7:i16, v as i16)
```

```ents
export func f(v: bool, w: i16) -> bool => (v to i16) < w
```

```ents
export func f(v: bool, w: i8) -> bool => (v to i8) < w
```

```ents
export func f(v: bool) -> i16 => abs(v to i16)
```

```ents
export func f(v: bool) -> i64 => (v to i16) to i64
```

```ents
export func f() -> f64 => [true, false][1] to f64
```

```ents
export func f() -> f32 => [true; 3][2] to f32
```

```ents
export func f() -> f64 => ([true], 2:u8).0[0] to f64 + 1.0
```

```ents
export func f() -> f64 => abs([(true, 2:u8)][0].0 to f64)
```

```ents
export func f() -> f64 => -((true, 1:i16).0 to f64)
```

## An element too large to hold

What a loop or an `if let` binds is held by value, as what a `let` binds is: its type has at most 65536 parts, each element of an array one.

```ents
type S = (a: [70000]u8, b: u8)
func f(p: *[2]S) { for s in p { } }
func g(p: *[2]S) { for i, s in p { } }
func h(q: []S, i: u32) { if let s = q[i] { } }
func k(p: *[2]S) { for &s in p { } }
```

```errors
type 'S' is too large: written out in full it has more than 65536 parts
type 'S' is too large: written out in full it has more than 65536 parts
type 'S' is too large: written out in full it has more than 65536 parts
```

## The registers of a signature

The parameters of a function are at most 1000 registers, and so are its results, said at the parameter or the result that goes over; an inline function's too.

```ents
func f(a0: i32, a1: i32, a2: i32, a3: i32, a4: i32, a5: i32, a6: i32, a7: i32, a8: i32, a9: i32, a10: i32, a11: i32, a12: i32, a13: i32, a14: i32, a15: i32, a16: i32, a17: i32, a18: i32, a19: i32, a20: i32, a21: i32, a22: i32, a23: i32, a24: i32, a25: i32, a26: i32, a27: i32, a28: i32, a29: i32, a30: i32, a31: i32, a32: i32, a33: i32, a34: i32, a35: i32, a36: i32, a37: i32, a38: i32, a39: i32, a40: i32, a41: i32, a42: i32, a43: i32, a44: i32, a45: i32, a46: i32, a47: i32, a48: i32, a49: i32, a50: i32, a51: i32, a52: i32, a53: i32, a54: i32, a55: i32, a56: i32, a57: i32, a58: i32, a59: i32, a60: i32, a61: i32, a62: i32, a63: i32, a64: i32, a65: i32, a66: i32, a67: i32, a68: i32, a69: i32, a70: i32, a71: i32, a72: i32, a73: i32, a74: i32, a75: i32, a76: i32, a77: i32, a78: i32, a79: i32, a80: i32, a81: i32, a82: i32, a83: i32, a84: i32, a85: i32, a86: i32, a87: i32, a88: i32, a89: i32, a90: i32, a91: i32, a92: i32, a93: i32, a94: i32, a95: i32, a96: i32, a97: i32, a98: i32, a99: i32, a100: i32, a101: i32, a102: i32, a103: i32, a104: i32, a105: i32, a106: i32, a107: i32, a108: i32, a109: i32, a110: i32, a111: i32, a112: i32, a113: i32, a114: i32, a115: i32, a116: i32, a117: i32, a118: i32, a119: i32, a120: i32, a121: i32, a122: i32, a123: i32, a124: i32, a125: i32, a126: i32, a127: i32, a128: i32, a129: i32, a130: i32, a131: i32, a132: i32, a133: i32, a134: i32, a135: i32, a136: i32, a137: i32, a138: i32, a139: i32, a140: i32, a141: i32, a142: i32, a143: i32, a144: i32, a145: i32, a146: i32, a147: i32, a148: i32, a149: i32, a150: i32, a151: i32, a152: i32, a153: i32, a154: i32, a155: i32, a156: i32, a157: i32, a158: i32, a159: i32, a160: i32, a161: i32, a162: i32, a163: i32, a164: i32, a165: i32, a166: i32, a167: i32, a168: i32, a169: i32, a170: i32, a171: i32, a172: i32, a173: i32, a174: i32, a175: i32, a176: i32, a177: i32, a178: i32, a179: i32, a180: i32, a181: i32, a182: i32, a183: i32, a184: i32, a185: i32, a186: i32, a187: i32, a188: i32, a189: i32, a190: i32, a191: i32, a192: i32, a193: i32, a194: i32, a195: i32, a196: i32, a197: i32, a198: i32, a199: i32, a200: i32, a201: i32, a202: i32, a203: i32, a204: i32, a205: i32, a206: i32, a207: i32, a208: i32, a209: i32, a210: i32, a211: i32, a212: i32, a213: i32, a214: i32, a215: i32, a216: i32, a217: i32, a218: i32, a219: i32, a220: i32, a221: i32, a222: i32, a223: i32, a224: i32, a225: i32, a226: i32, a227: i32, a228: i32, a229: i32, a230: i32, a231: i32, a232: i32, a233: i32, a234: i32, a235: i32, a236: i32, a237: i32, a238: i32, a239: i32, a240: i32, a241: i32, a242: i32, a243: i32, a244: i32, a245: i32, a246: i32, a247: i32, a248: i32, a249: i32, a250: i32, a251: i32, a252: i32, a253: i32, a254: i32, a255: i32, a256: i32, a257: i32, a258: i32, a259: i32, a260: i32, a261: i32, a262: i32, a263: i32, a264: i32, a265: i32, a266: i32, a267: i32, a268: i32, a269: i32, a270: i32, a271: i32, a272: i32, a273: i32, a274: i32, a275: i32, a276: i32, a277: i32, a278: i32, a279: i32, a280: i32, a281: i32, a282: i32, a283: i32, a284: i32, a285: i32, a286: i32, a287: i32, a288: i32, a289: i32, a290: i32, a291: i32, a292: i32, a293: i32, a294: i32, a295: i32, a296: i32, a297: i32, a298: i32, a299: i32, a300: i32, a301: i32, a302: i32, a303: i32, a304: i32, a305: i32, a306: i32, a307: i32, a308: i32, a309: i32, a310: i32, a311: i32, a312: i32, a313: i32, a314: i32, a315: i32, a316: i32, a317: i32, a318: i32, a319: i32, a320: i32, a321: i32, a322: i32, a323: i32, a324: i32, a325: i32, a326: i32, a327: i32, a328: i32, a329: i32, a330: i32, a331: i32, a332: i32, a333: i32, a334: i32, a335: i32, a336: i32, a337: i32, a338: i32, a339: i32, a340: i32, a341: i32, a342: i32, a343: i32, a344: i32, a345: i32, a346: i32, a347: i32, a348: i32, a349: i32, a350: i32, a351: i32, a352: i32, a353: i32, a354: i32, a355: i32, a356: i32, a357: i32, a358: i32, a359: i32, a360: i32, a361: i32, a362: i32, a363: i32, a364: i32, a365: i32, a366: i32, a367: i32, a368: i32, a369: i32, a370: i32, a371: i32, a372: i32, a373: i32, a374: i32, a375: i32, a376: i32, a377: i32, a378: i32, a379: i32, a380: i32, a381: i32, a382: i32, a383: i32, a384: i32, a385: i32, a386: i32, a387: i32, a388: i32, a389: i32, a390: i32, a391: i32, a392: i32, a393: i32, a394: i32, a395: i32, a396: i32, a397: i32, a398: i32, a399: i32, a400: i32, a401: i32, a402: i32, a403: i32, a404: i32, a405: i32, a406: i32, a407: i32, a408: i32, a409: i32, a410: i32, a411: i32, a412: i32, a413: i32, a414: i32, a415: i32, a416: i32, a417: i32, a418: i32, a419: i32, a420: i32, a421: i32, a422: i32, a423: i32, a424: i32, a425: i32, a426: i32, a427: i32, a428: i32, a429: i32, a430: i32, a431: i32, a432: i32, a433: i32, a434: i32, a435: i32, a436: i32, a437: i32, a438: i32, a439: i32, a440: i32, a441: i32, a442: i32, a443: i32, a444: i32, a445: i32, a446: i32, a447: i32, a448: i32, a449: i32, a450: i32, a451: i32, a452: i32, a453: i32, a454: i32, a455: i32, a456: i32, a457: i32, a458: i32, a459: i32, a460: i32, a461: i32, a462: i32, a463: i32, a464: i32, a465: i32, a466: i32, a467: i32, a468: i32, a469: i32, a470: i32, a471: i32, a472: i32, a473: i32, a474: i32, a475: i32, a476: i32, a477: i32, a478: i32, a479: i32, a480: i32, a481: i32, a482: i32, a483: i32, a484: i32, a485: i32, a486: i32, a487: i32, a488: i32, a489: i32, a490: i32, a491: i32, a492: i32, a493: i32, a494: i32, a495: i32, a496: i32, a497: i32, a498: i32, a499: i32, a500: i32, a501: i32, a502: i32, a503: i32, a504: i32, a505: i32, a506: i32, a507: i32, a508: i32, a509: i32, a510: i32, a511: i32, a512: i32, a513: i32, a514: i32, a515: i32, a516: i32, a517: i32, a518: i32, a519: i32, a520: i32, a521: i32, a522: i32, a523: i32, a524: i32, a525: i32, a526: i32, a527: i32, a528: i32, a529: i32, a530: i32, a531: i32, a532: i32, a533: i32, a534: i32, a535: i32, a536: i32, a537: i32, a538: i32, a539: i32, a540: i32, a541: i32, a542: i32, a543: i32, a544: i32, a545: i32, a546: i32, a547: i32, a548: i32, a549: i32, a550: i32, a551: i32, a552: i32, a553: i32, a554: i32, a555: i32, a556: i32, a557: i32, a558: i32, a559: i32, a560: i32, a561: i32, a562: i32, a563: i32, a564: i32, a565: i32, a566: i32, a567: i32, a568: i32, a569: i32, a570: i32, a571: i32, a572: i32, a573: i32, a574: i32, a575: i32, a576: i32, a577: i32, a578: i32, a579: i32, a580: i32, a581: i32, a582: i32, a583: i32, a584: i32, a585: i32, a586: i32, a587: i32, a588: i32, a589: i32, a590: i32, a591: i32, a592: i32, a593: i32, a594: i32, a595: i32, a596: i32, a597: i32, a598: i32, a599: i32, a600: i32, a601: i32, a602: i32, a603: i32, a604: i32, a605: i32, a606: i32, a607: i32, a608: i32, a609: i32, a610: i32, a611: i32, a612: i32, a613: i32, a614: i32, a615: i32, a616: i32, a617: i32, a618: i32, a619: i32, a620: i32, a621: i32, a622: i32, a623: i32, a624: i32, a625: i32, a626: i32, a627: i32, a628: i32, a629: i32, a630: i32, a631: i32, a632: i32, a633: i32, a634: i32, a635: i32, a636: i32, a637: i32, a638: i32, a639: i32, a640: i32, a641: i32, a642: i32, a643: i32, a644: i32, a645: i32, a646: i32, a647: i32, a648: i32, a649: i32, a650: i32, a651: i32, a652: i32, a653: i32, a654: i32, a655: i32, a656: i32, a657: i32, a658: i32, a659: i32, a660: i32, a661: i32, a662: i32, a663: i32, a664: i32, a665: i32, a666: i32, a667: i32, a668: i32, a669: i32, a670: i32, a671: i32, a672: i32, a673: i32, a674: i32, a675: i32, a676: i32, a677: i32, a678: i32, a679: i32, a680: i32, a681: i32, a682: i32, a683: i32, a684: i32, a685: i32, a686: i32, a687: i32, a688: i32, a689: i32, a690: i32, a691: i32, a692: i32, a693: i32, a694: i32, a695: i32, a696: i32, a697: i32, a698: i32, a699: i32, a700: i32, a701: i32, a702: i32, a703: i32, a704: i32, a705: i32, a706: i32, a707: i32, a708: i32, a709: i32, a710: i32, a711: i32, a712: i32, a713: i32, a714: i32, a715: i32, a716: i32, a717: i32, a718: i32, a719: i32, a720: i32, a721: i32, a722: i32, a723: i32, a724: i32, a725: i32, a726: i32, a727: i32, a728: i32, a729: i32, a730: i32, a731: i32, a732: i32, a733: i32, a734: i32, a735: i32, a736: i32, a737: i32, a738: i32, a739: i32, a740: i32, a741: i32, a742: i32, a743: i32, a744: i32, a745: i32, a746: i32, a747: i32, a748: i32, a749: i32, a750: i32, a751: i32, a752: i32, a753: i32, a754: i32, a755: i32, a756: i32, a757: i32, a758: i32, a759: i32, a760: i32, a761: i32, a762: i32, a763: i32, a764: i32, a765: i32, a766: i32, a767: i32, a768: i32, a769: i32, a770: i32, a771: i32, a772: i32, a773: i32, a774: i32, a775: i32, a776: i32, a777: i32, a778: i32, a779: i32, a780: i32, a781: i32, a782: i32, a783: i32, a784: i32, a785: i32, a786: i32, a787: i32, a788: i32, a789: i32, a790: i32, a791: i32, a792: i32, a793: i32, a794: i32, a795: i32, a796: i32, a797: i32, a798: i32, a799: i32, a800: i32, a801: i32, a802: i32, a803: i32, a804: i32, a805: i32, a806: i32, a807: i32, a808: i32, a809: i32, a810: i32, a811: i32, a812: i32, a813: i32, a814: i32, a815: i32, a816: i32, a817: i32, a818: i32, a819: i32, a820: i32, a821: i32, a822: i32, a823: i32, a824: i32, a825: i32, a826: i32, a827: i32, a828: i32, a829: i32, a830: i32, a831: i32, a832: i32, a833: i32, a834: i32, a835: i32, a836: i32, a837: i32, a838: i32, a839: i32, a840: i32, a841: i32, a842: i32, a843: i32, a844: i32, a845: i32, a846: i32, a847: i32, a848: i32, a849: i32, a850: i32, a851: i32, a852: i32, a853: i32, a854: i32, a855: i32, a856: i32, a857: i32, a858: i32, a859: i32, a860: i32, a861: i32, a862: i32, a863: i32, a864: i32, a865: i32, a866: i32, a867: i32, a868: i32, a869: i32, a870: i32, a871: i32, a872: i32, a873: i32, a874: i32, a875: i32, a876: i32, a877: i32, a878: i32, a879: i32, a880: i32, a881: i32, a882: i32, a883: i32, a884: i32, a885: i32, a886: i32, a887: i32, a888: i32, a889: i32, a890: i32, a891: i32, a892: i32, a893: i32, a894: i32, a895: i32, a896: i32, a897: i32, a898: i32, a899: i32, a900: i32, a901: i32, a902: i32, a903: i32, a904: i32, a905: i32, a906: i32, a907: i32, a908: i32, a909: i32, a910: i32, a911: i32, a912: i32, a913: i32, a914: i32, a915: i32, a916: i32, a917: i32, a918: i32, a919: i32, a920: i32, a921: i32, a922: i32, a923: i32, a924: i32, a925: i32, a926: i32, a927: i32, a928: i32, a929: i32, a930: i32, a931: i32, a932: i32, a933: i32, a934: i32, a935: i32, a936: i32, a937: i32, a938: i32, a939: i32, a940: i32, a941: i32, a942: i32, a943: i32, a944: i32, a945: i32, a946: i32, a947: i32, a948: i32, a949: i32, a950: i32, a951: i32, a952: i32, a953: i32, a954: i32, a955: i32, a956: i32, a957: i32, a958: i32, a959: i32, a960: i32, a961: i32, a962: i32, a963: i32, a964: i32, a965: i32, a966: i32, a967: i32, a968: i32, a969: i32, a970: i32, a971: i32, a972: i32, a973: i32, a974: i32, a975: i32, a976: i32, a977: i32, a978: i32, a979: i32, a980: i32, a981: i32, a982: i32, a983: i32, a984: i32, a985: i32, a986: i32, a987: i32, a988: i32, a989: i32, a990: i32, a991: i32, a992: i32, a993: i32, a994: i32, a995: i32, a996: i32, a997: i32, a998: i32, a999: i32, a1000: i32) -> i32 => a0
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
```

```ents
func f(a0: i32, a1: i32, a2: i32, a3: i32, a4: i32, a5: i32, a6: i32, a7: i32, a8: i32, a9: i32, a10: i32, a11: i32, a12: i32, a13: i32, a14: i32, a15: i32, a16: i32, a17: i32, a18: i32, a19: i32, a20: i32, a21: i32, a22: i32, a23: i32, a24: i32, a25: i32, a26: i32, a27: i32, a28: i32, a29: i32, a30: i32, a31: i32, a32: i32, a33: i32, a34: i32, a35: i32, a36: i32, a37: i32, a38: i32, a39: i32, a40: i32, a41: i32, a42: i32, a43: i32, a44: i32, a45: i32, a46: i32, a47: i32, a48: i32, a49: i32, a50: i32, a51: i32, a52: i32, a53: i32, a54: i32, a55: i32, a56: i32, a57: i32, a58: i32, a59: i32, a60: i32, a61: i32, a62: i32, a63: i32, a64: i32, a65: i32, a66: i32, a67: i32, a68: i32, a69: i32, a70: i32, a71: i32, a72: i32, a73: i32, a74: i32, a75: i32, a76: i32, a77: i32, a78: i32, a79: i32, a80: i32, a81: i32, a82: i32, a83: i32, a84: i32, a85: i32, a86: i32, a87: i32, a88: i32, a89: i32, a90: i32, a91: i32, a92: i32, a93: i32, a94: i32, a95: i32, a96: i32, a97: i32, a98: i32, a99: i32, a100: i32, a101: i32, a102: i32, a103: i32, a104: i32, a105: i32, a106: i32, a107: i32, a108: i32, a109: i32, a110: i32, a111: i32, a112: i32, a113: i32, a114: i32, a115: i32, a116: i32, a117: i32, a118: i32, a119: i32, a120: i32, a121: i32, a122: i32, a123: i32, a124: i32, a125: i32, a126: i32, a127: i32, a128: i32, a129: i32, a130: i32, a131: i32, a132: i32, a133: i32, a134: i32, a135: i32, a136: i32, a137: i32, a138: i32, a139: i32, a140: i32, a141: i32, a142: i32, a143: i32, a144: i32, a145: i32, a146: i32, a147: i32, a148: i32, a149: i32, a150: i32, a151: i32, a152: i32, a153: i32, a154: i32, a155: i32, a156: i32, a157: i32, a158: i32, a159: i32, a160: i32, a161: i32, a162: i32, a163: i32, a164: i32, a165: i32, a166: i32, a167: i32, a168: i32, a169: i32, a170: i32, a171: i32, a172: i32, a173: i32, a174: i32, a175: i32, a176: i32, a177: i32, a178: i32, a179: i32, a180: i32, a181: i32, a182: i32, a183: i32, a184: i32, a185: i32, a186: i32, a187: i32, a188: i32, a189: i32, a190: i32, a191: i32, a192: i32, a193: i32, a194: i32, a195: i32, a196: i32, a197: i32, a198: i32, a199: i32, a200: i32, a201: i32, a202: i32, a203: i32, a204: i32, a205: i32, a206: i32, a207: i32, a208: i32, a209: i32, a210: i32, a211: i32, a212: i32, a213: i32, a214: i32, a215: i32, a216: i32, a217: i32, a218: i32, a219: i32, a220: i32, a221: i32, a222: i32, a223: i32, a224: i32, a225: i32, a226: i32, a227: i32, a228: i32, a229: i32, a230: i32, a231: i32, a232: i32, a233: i32, a234: i32, a235: i32, a236: i32, a237: i32, a238: i32, a239: i32, a240: i32, a241: i32, a242: i32, a243: i32, a244: i32, a245: i32, a246: i32, a247: i32, a248: i32, a249: i32, a250: i32, a251: i32, a252: i32, a253: i32, a254: i32, a255: i32, a256: i32, a257: i32, a258: i32, a259: i32, a260: i32, a261: i32, a262: i32, a263: i32, a264: i32, a265: i32, a266: i32, a267: i32, a268: i32, a269: i32, a270: i32, a271: i32, a272: i32, a273: i32, a274: i32, a275: i32, a276: i32, a277: i32, a278: i32, a279: i32, a280: i32, a281: i32, a282: i32, a283: i32, a284: i32, a285: i32, a286: i32, a287: i32, a288: i32, a289: i32, a290: i32, a291: i32, a292: i32, a293: i32, a294: i32, a295: i32, a296: i32, a297: i32, a298: i32, a299: i32, a300: i32, a301: i32, a302: i32, a303: i32, a304: i32, a305: i32, a306: i32, a307: i32, a308: i32, a309: i32, a310: i32, a311: i32, a312: i32, a313: i32, a314: i32, a315: i32, a316: i32, a317: i32, a318: i32, a319: i32, a320: i32, a321: i32, a322: i32, a323: i32, a324: i32, a325: i32, a326: i32, a327: i32, a328: i32, a329: i32, a330: i32, a331: i32, a332: i32, a333: i32, a334: i32, a335: i32, a336: i32, a337: i32, a338: i32, a339: i32, a340: i32, a341: i32, a342: i32, a343: i32, a344: i32, a345: i32, a346: i32, a347: i32, a348: i32, a349: i32, a350: i32, a351: i32, a352: i32, a353: i32, a354: i32, a355: i32, a356: i32, a357: i32, a358: i32, a359: i32, a360: i32, a361: i32, a362: i32, a363: i32, a364: i32, a365: i32, a366: i32, a367: i32, a368: i32, a369: i32, a370: i32, a371: i32, a372: i32, a373: i32, a374: i32, a375: i32, a376: i32, a377: i32, a378: i32, a379: i32, a380: i32, a381: i32, a382: i32, a383: i32, a384: i32, a385: i32, a386: i32, a387: i32, a388: i32, a389: i32, a390: i32, a391: i32, a392: i32, a393: i32, a394: i32, a395: i32, a396: i32, a397: i32, a398: i32, a399: i32, a400: i32, a401: i32, a402: i32, a403: i32, a404: i32, a405: i32, a406: i32, a407: i32, a408: i32, a409: i32, a410: i32, a411: i32, a412: i32, a413: i32, a414: i32, a415: i32, a416: i32, a417: i32, a418: i32, a419: i32, a420: i32, a421: i32, a422: i32, a423: i32, a424: i32, a425: i32, a426: i32, a427: i32, a428: i32, a429: i32, a430: i32, a431: i32, a432: i32, a433: i32, a434: i32, a435: i32, a436: i32, a437: i32, a438: i32, a439: i32, a440: i32, a441: i32, a442: i32, a443: i32, a444: i32, a445: i32, a446: i32, a447: i32, a448: i32, a449: i32, a450: i32, a451: i32, a452: i32, a453: i32, a454: i32, a455: i32, a456: i32, a457: i32, a458: i32, a459: i32, a460: i32, a461: i32, a462: i32, a463: i32, a464: i32, a465: i32, a466: i32, a467: i32, a468: i32, a469: i32, a470: i32, a471: i32, a472: i32, a473: i32, a474: i32, a475: i32, a476: i32, a477: i32, a478: i32, a479: i32, a480: i32, a481: i32, a482: i32, a483: i32, a484: i32, a485: i32, a486: i32, a487: i32, a488: i32, a489: i32, a490: i32, a491: i32, a492: i32, a493: i32, a494: i32, a495: i32, a496: i32, a497: i32, a498: i32, a499: i32, a500: i32, a501: i32, a502: i32, a503: i32, a504: i32, a505: i32, a506: i32, a507: i32, a508: i32, a509: i32, a510: i32, a511: i32, a512: i32, a513: i32, a514: i32, a515: i32, a516: i32, a517: i32, a518: i32, a519: i32, a520: i32, a521: i32, a522: i32, a523: i32, a524: i32, a525: i32, a526: i32, a527: i32, a528: i32, a529: i32, a530: i32, a531: i32, a532: i32, a533: i32, a534: i32, a535: i32, a536: i32, a537: i32, a538: i32, a539: i32, a540: i32, a541: i32, a542: i32, a543: i32, a544: i32, a545: i32, a546: i32, a547: i32, a548: i32, a549: i32, a550: i32, a551: i32, a552: i32, a553: i32, a554: i32, a555: i32, a556: i32, a557: i32, a558: i32, a559: i32, a560: i32, a561: i32, a562: i32, a563: i32, a564: i32, a565: i32, a566: i32, a567: i32, a568: i32, a569: i32, a570: i32, a571: i32, a572: i32, a573: i32, a574: i32, a575: i32, a576: i32, a577: i32, a578: i32, a579: i32, a580: i32, a581: i32, a582: i32, a583: i32, a584: i32, a585: i32, a586: i32, a587: i32, a588: i32, a589: i32, a590: i32, a591: i32, a592: i32, a593: i32, a594: i32, a595: i32, a596: i32, a597: i32, a598: i32, a599: i32, a600: i32, a601: i32, a602: i32, a603: i32, a604: i32, a605: i32, a606: i32, a607: i32, a608: i32, a609: i32, a610: i32, a611: i32, a612: i32, a613: i32, a614: i32, a615: i32, a616: i32, a617: i32, a618: i32, a619: i32, a620: i32, a621: i32, a622: i32, a623: i32, a624: i32, a625: i32, a626: i32, a627: i32, a628: i32, a629: i32, a630: i32, a631: i32, a632: i32, a633: i32, a634: i32, a635: i32, a636: i32, a637: i32, a638: i32, a639: i32, a640: i32, a641: i32, a642: i32, a643: i32, a644: i32, a645: i32, a646: i32, a647: i32, a648: i32, a649: i32, a650: i32, a651: i32, a652: i32, a653: i32, a654: i32, a655: i32, a656: i32, a657: i32, a658: i32, a659: i32, a660: i32, a661: i32, a662: i32, a663: i32, a664: i32, a665: i32, a666: i32, a667: i32, a668: i32, a669: i32, a670: i32, a671: i32, a672: i32, a673: i32, a674: i32, a675: i32, a676: i32, a677: i32, a678: i32, a679: i32, a680: i32, a681: i32, a682: i32, a683: i32, a684: i32, a685: i32, a686: i32, a687: i32, a688: i32, a689: i32, a690: i32, a691: i32, a692: i32, a693: i32, a694: i32, a695: i32, a696: i32, a697: i32, a698: i32, a699: i32, a700: i32, a701: i32, a702: i32, a703: i32, a704: i32, a705: i32, a706: i32, a707: i32, a708: i32, a709: i32, a710: i32, a711: i32, a712: i32, a713: i32, a714: i32, a715: i32, a716: i32, a717: i32, a718: i32, a719: i32, a720: i32, a721: i32, a722: i32, a723: i32, a724: i32, a725: i32, a726: i32, a727: i32, a728: i32, a729: i32, a730: i32, a731: i32, a732: i32, a733: i32, a734: i32, a735: i32, a736: i32, a737: i32, a738: i32, a739: i32, a740: i32, a741: i32, a742: i32, a743: i32, a744: i32, a745: i32, a746: i32, a747: i32, a748: i32, a749: i32, a750: i32, a751: i32, a752: i32, a753: i32, a754: i32, a755: i32, a756: i32, a757: i32, a758: i32, a759: i32, a760: i32, a761: i32, a762: i32, a763: i32, a764: i32, a765: i32, a766: i32, a767: i32, a768: i32, a769: i32, a770: i32, a771: i32, a772: i32, a773: i32, a774: i32, a775: i32, a776: i32, a777: i32, a778: i32, a779: i32, a780: i32, a781: i32, a782: i32, a783: i32, a784: i32, a785: i32, a786: i32, a787: i32, a788: i32, a789: i32, a790: i32, a791: i32, a792: i32, a793: i32, a794: i32, a795: i32, a796: i32, a797: i32, a798: i32, a799: i32, a800: i32, a801: i32, a802: i32, a803: i32, a804: i32, a805: i32, a806: i32, a807: i32, a808: i32, a809: i32, a810: i32, a811: i32, a812: i32, a813: i32, a814: i32, a815: i32, a816: i32, a817: i32, a818: i32, a819: i32, a820: i32, a821: i32, a822: i32, a823: i32, a824: i32, a825: i32, a826: i32, a827: i32, a828: i32, a829: i32, a830: i32, a831: i32, a832: i32, a833: i32, a834: i32, a835: i32, a836: i32, a837: i32, a838: i32, a839: i32, a840: i32, a841: i32, a842: i32, a843: i32, a844: i32, a845: i32, a846: i32, a847: i32, a848: i32, a849: i32, a850: i32, a851: i32, a852: i32, a853: i32, a854: i32, a855: i32, a856: i32, a857: i32, a858: i32, a859: i32, a860: i32, a861: i32, a862: i32, a863: i32, a864: i32, a865: i32, a866: i32, a867: i32, a868: i32, a869: i32, a870: i32, a871: i32, a872: i32, a873: i32, a874: i32, a875: i32, a876: i32, a877: i32, a878: i32, a879: i32, a880: i32, a881: i32, a882: i32, a883: i32, a884: i32, a885: i32, a886: i32, a887: i32, a888: i32, a889: i32, a890: i32, a891: i32, a892: i32, a893: i32, a894: i32, a895: i32, a896: i32, a897: i32, a898: i32, a899: i32, a900: i32, a901: i32, a902: i32, a903: i32, a904: i32, a905: i32, a906: i32, a907: i32, a908: i32, a909: i32, a910: i32, a911: i32, a912: i32, a913: i32, a914: i32, a915: i32, a916: i32, a917: i32, a918: i32, a919: i32, a920: i32, a921: i32, a922: i32, a923: i32, a924: i32, a925: i32, a926: i32, a927: i32, a928: i32, a929: i32, a930: i32, a931: i32, a932: i32, a933: i32, a934: i32, a935: i32, a936: i32, a937: i32, a938: i32, a939: i32, a940: i32, a941: i32, a942: i32, a943: i32, a944: i32, a945: i32, a946: i32, a947: i32, a948: i32, a949: i32, a950: i32, a951: i32, a952: i32, a953: i32, a954: i32, a955: i32, a956: i32, a957: i32, a958: i32, a959: i32, a960: i32, a961: i32, a962: i32, a963: i32, a964: i32, a965: i32, a966: i32, a967: i32, a968: i32, a969: i32, a970: i32, a971: i32, a972: i32, a973: i32, a974: i32, a975: i32, a976: i32, a977: i32, a978: i32, a979: i32, a980: i32, a981: i32, a982: i32, a983: i32, a984: i32, a985: i32, a986: i32, a987: i32, a988: i32, a989: i32, a990: i32, a991: i32, a992: i32, a993: i32, a994: i32, a995: i32, a996: i32, a997: i32, a998: i32, a999: i32) -> i32 => a0
```

```ents
func f() -> (i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32) => f()
```

```errors
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

```ents
func f() -> (r0: i32, r1: i32, r2: i32, r3: i32, r4: i32, r5: i32, r6: i32, r7: i32, r8: i32, r9: i32, r10: i32, r11: i32, r12: i32, r13: i32, r14: i32, r15: i32, r16: i32, r17: i32, r18: i32, r19: i32, r20: i32, r21: i32, r22: i32, r23: i32, r24: i32, r25: i32, r26: i32, r27: i32, r28: i32, r29: i32, r30: i32, r31: i32, r32: i32, r33: i32, r34: i32, r35: i32, r36: i32, r37: i32, r38: i32, r39: i32, r40: i32, r41: i32, r42: i32, r43: i32, r44: i32, r45: i32, r46: i32, r47: i32, r48: i32, r49: i32, r50: i32, r51: i32, r52: i32, r53: i32, r54: i32, r55: i32, r56: i32, r57: i32, r58: i32, r59: i32, r60: i32, r61: i32, r62: i32, r63: i32, r64: i32, r65: i32, r66: i32, r67: i32, r68: i32, r69: i32, r70: i32, r71: i32, r72: i32, r73: i32, r74: i32, r75: i32, r76: i32, r77: i32, r78: i32, r79: i32, r80: i32, r81: i32, r82: i32, r83: i32, r84: i32, r85: i32, r86: i32, r87: i32, r88: i32, r89: i32, r90: i32, r91: i32, r92: i32, r93: i32, r94: i32, r95: i32, r96: i32, r97: i32, r98: i32, r99: i32, r100: i32, r101: i32, r102: i32, r103: i32, r104: i32, r105: i32, r106: i32, r107: i32, r108: i32, r109: i32, r110: i32, r111: i32, r112: i32, r113: i32, r114: i32, r115: i32, r116: i32, r117: i32, r118: i32, r119: i32, r120: i32, r121: i32, r122: i32, r123: i32, r124: i32, r125: i32, r126: i32, r127: i32, r128: i32, r129: i32, r130: i32, r131: i32, r132: i32, r133: i32, r134: i32, r135: i32, r136: i32, r137: i32, r138: i32, r139: i32, r140: i32, r141: i32, r142: i32, r143: i32, r144: i32, r145: i32, r146: i32, r147: i32, r148: i32, r149: i32, r150: i32, r151: i32, r152: i32, r153: i32, r154: i32, r155: i32, r156: i32, r157: i32, r158: i32, r159: i32, r160: i32, r161: i32, r162: i32, r163: i32, r164: i32, r165: i32, r166: i32, r167: i32, r168: i32, r169: i32, r170: i32, r171: i32, r172: i32, r173: i32, r174: i32, r175: i32, r176: i32, r177: i32, r178: i32, r179: i32, r180: i32, r181: i32, r182: i32, r183: i32, r184: i32, r185: i32, r186: i32, r187: i32, r188: i32, r189: i32, r190: i32, r191: i32, r192: i32, r193: i32, r194: i32, r195: i32, r196: i32, r197: i32, r198: i32, r199: i32, r200: i32, r201: i32, r202: i32, r203: i32, r204: i32, r205: i32, r206: i32, r207: i32, r208: i32, r209: i32, r210: i32, r211: i32, r212: i32, r213: i32, r214: i32, r215: i32, r216: i32, r217: i32, r218: i32, r219: i32, r220: i32, r221: i32, r222: i32, r223: i32, r224: i32, r225: i32, r226: i32, r227: i32, r228: i32, r229: i32, r230: i32, r231: i32, r232: i32, r233: i32, r234: i32, r235: i32, r236: i32, r237: i32, r238: i32, r239: i32, r240: i32, r241: i32, r242: i32, r243: i32, r244: i32, r245: i32, r246: i32, r247: i32, r248: i32, r249: i32, r250: i32, r251: i32, r252: i32, r253: i32, r254: i32, r255: i32, r256: i32, r257: i32, r258: i32, r259: i32, r260: i32, r261: i32, r262: i32, r263: i32, r264: i32, r265: i32, r266: i32, r267: i32, r268: i32, r269: i32, r270: i32, r271: i32, r272: i32, r273: i32, r274: i32, r275: i32, r276: i32, r277: i32, r278: i32, r279: i32, r280: i32, r281: i32, r282: i32, r283: i32, r284: i32, r285: i32, r286: i32, r287: i32, r288: i32, r289: i32, r290: i32, r291: i32, r292: i32, r293: i32, r294: i32, r295: i32, r296: i32, r297: i32, r298: i32, r299: i32, r300: i32, r301: i32, r302: i32, r303: i32, r304: i32, r305: i32, r306: i32, r307: i32, r308: i32, r309: i32, r310: i32, r311: i32, r312: i32, r313: i32, r314: i32, r315: i32, r316: i32, r317: i32, r318: i32, r319: i32, r320: i32, r321: i32, r322: i32, r323: i32, r324: i32, r325: i32, r326: i32, r327: i32, r328: i32, r329: i32, r330: i32, r331: i32, r332: i32, r333: i32, r334: i32, r335: i32, r336: i32, r337: i32, r338: i32, r339: i32, r340: i32, r341: i32, r342: i32, r343: i32, r344: i32, r345: i32, r346: i32, r347: i32, r348: i32, r349: i32, r350: i32, r351: i32, r352: i32, r353: i32, r354: i32, r355: i32, r356: i32, r357: i32, r358: i32, r359: i32, r360: i32, r361: i32, r362: i32, r363: i32, r364: i32, r365: i32, r366: i32, r367: i32, r368: i32, r369: i32, r370: i32, r371: i32, r372: i32, r373: i32, r374: i32, r375: i32, r376: i32, r377: i32, r378: i32, r379: i32, r380: i32, r381: i32, r382: i32, r383: i32, r384: i32, r385: i32, r386: i32, r387: i32, r388: i32, r389: i32, r390: i32, r391: i32, r392: i32, r393: i32, r394: i32, r395: i32, r396: i32, r397: i32, r398: i32, r399: i32, r400: i32, r401: i32, r402: i32, r403: i32, r404: i32, r405: i32, r406: i32, r407: i32, r408: i32, r409: i32, r410: i32, r411: i32, r412: i32, r413: i32, r414: i32, r415: i32, r416: i32, r417: i32, r418: i32, r419: i32, r420: i32, r421: i32, r422: i32, r423: i32, r424: i32, r425: i32, r426: i32, r427: i32, r428: i32, r429: i32, r430: i32, r431: i32, r432: i32, r433: i32, r434: i32, r435: i32, r436: i32, r437: i32, r438: i32, r439: i32, r440: i32, r441: i32, r442: i32, r443: i32, r444: i32, r445: i32, r446: i32, r447: i32, r448: i32, r449: i32, r450: i32, r451: i32, r452: i32, r453: i32, r454: i32, r455: i32, r456: i32, r457: i32, r458: i32, r459: i32, r460: i32, r461: i32, r462: i32, r463: i32, r464: i32, r465: i32, r466: i32, r467: i32, r468: i32, r469: i32, r470: i32, r471: i32, r472: i32, r473: i32, r474: i32, r475: i32, r476: i32, r477: i32, r478: i32, r479: i32, r480: i32, r481: i32, r482: i32, r483: i32, r484: i32, r485: i32, r486: i32, r487: i32, r488: i32, r489: i32, r490: i32, r491: i32, r492: i32, r493: i32, r494: i32, r495: i32, r496: i32, r497: i32, r498: i32, r499: i32, r500: i32, r501: i32, r502: i32, r503: i32, r504: i32, r505: i32, r506: i32, r507: i32, r508: i32, r509: i32, r510: i32, r511: i32, r512: i32, r513: i32, r514: i32, r515: i32, r516: i32, r517: i32, r518: i32, r519: i32, r520: i32, r521: i32, r522: i32, r523: i32, r524: i32, r525: i32, r526: i32, r527: i32, r528: i32, r529: i32, r530: i32, r531: i32, r532: i32, r533: i32, r534: i32, r535: i32, r536: i32, r537: i32, r538: i32, r539: i32, r540: i32, r541: i32, r542: i32, r543: i32, r544: i32, r545: i32, r546: i32, r547: i32, r548: i32, r549: i32, r550: i32, r551: i32, r552: i32, r553: i32, r554: i32, r555: i32, r556: i32, r557: i32, r558: i32, r559: i32, r560: i32, r561: i32, r562: i32, r563: i32, r564: i32, r565: i32, r566: i32, r567: i32, r568: i32, r569: i32, r570: i32, r571: i32, r572: i32, r573: i32, r574: i32, r575: i32, r576: i32, r577: i32, r578: i32, r579: i32, r580: i32, r581: i32, r582: i32, r583: i32, r584: i32, r585: i32, r586: i32, r587: i32, r588: i32, r589: i32, r590: i32, r591: i32, r592: i32, r593: i32, r594: i32, r595: i32, r596: i32, r597: i32, r598: i32, r599: i32, r600: i32, r601: i32, r602: i32, r603: i32, r604: i32, r605: i32, r606: i32, r607: i32, r608: i32, r609: i32, r610: i32, r611: i32, r612: i32, r613: i32, r614: i32, r615: i32, r616: i32, r617: i32, r618: i32, r619: i32, r620: i32, r621: i32, r622: i32, r623: i32, r624: i32, r625: i32, r626: i32, r627: i32, r628: i32, r629: i32, r630: i32, r631: i32, r632: i32, r633: i32, r634: i32, r635: i32, r636: i32, r637: i32, r638: i32, r639: i32, r640: i32, r641: i32, r642: i32, r643: i32, r644: i32, r645: i32, r646: i32, r647: i32, r648: i32, r649: i32, r650: i32, r651: i32, r652: i32, r653: i32, r654: i32, r655: i32, r656: i32, r657: i32, r658: i32, r659: i32, r660: i32, r661: i32, r662: i32, r663: i32, r664: i32, r665: i32, r666: i32, r667: i32, r668: i32, r669: i32, r670: i32, r671: i32, r672: i32, r673: i32, r674: i32, r675: i32, r676: i32, r677: i32, r678: i32, r679: i32, r680: i32, r681: i32, r682: i32, r683: i32, r684: i32, r685: i32, r686: i32, r687: i32, r688: i32, r689: i32, r690: i32, r691: i32, r692: i32, r693: i32, r694: i32, r695: i32, r696: i32, r697: i32, r698: i32, r699: i32, r700: i32, r701: i32, r702: i32, r703: i32, r704: i32, r705: i32, r706: i32, r707: i32, r708: i32, r709: i32, r710: i32, r711: i32, r712: i32, r713: i32, r714: i32, r715: i32, r716: i32, r717: i32, r718: i32, r719: i32, r720: i32, r721: i32, r722: i32, r723: i32, r724: i32, r725: i32, r726: i32, r727: i32, r728: i32, r729: i32, r730: i32, r731: i32, r732: i32, r733: i32, r734: i32, r735: i32, r736: i32, r737: i32, r738: i32, r739: i32, r740: i32, r741: i32, r742: i32, r743: i32, r744: i32, r745: i32, r746: i32, r747: i32, r748: i32, r749: i32, r750: i32, r751: i32, r752: i32, r753: i32, r754: i32, r755: i32, r756: i32, r757: i32, r758: i32, r759: i32, r760: i32, r761: i32, r762: i32, r763: i32, r764: i32, r765: i32, r766: i32, r767: i32, r768: i32, r769: i32, r770: i32, r771: i32, r772: i32, r773: i32, r774: i32, r775: i32, r776: i32, r777: i32, r778: i32, r779: i32, r780: i32, r781: i32, r782: i32, r783: i32, r784: i32, r785: i32, r786: i32, r787: i32, r788: i32, r789: i32, r790: i32, r791: i32, r792: i32, r793: i32, r794: i32, r795: i32, r796: i32, r797: i32, r798: i32, r799: i32, r800: i32, r801: i32, r802: i32, r803: i32, r804: i32, r805: i32, r806: i32, r807: i32, r808: i32, r809: i32, r810: i32, r811: i32, r812: i32, r813: i32, r814: i32, r815: i32, r816: i32, r817: i32, r818: i32, r819: i32, r820: i32, r821: i32, r822: i32, r823: i32, r824: i32, r825: i32, r826: i32, r827: i32, r828: i32, r829: i32, r830: i32, r831: i32, r832: i32, r833: i32, r834: i32, r835: i32, r836: i32, r837: i32, r838: i32, r839: i32, r840: i32, r841: i32, r842: i32, r843: i32, r844: i32, r845: i32, r846: i32, r847: i32, r848: i32, r849: i32, r850: i32, r851: i32, r852: i32, r853: i32, r854: i32, r855: i32, r856: i32, r857: i32, r858: i32, r859: i32, r860: i32, r861: i32, r862: i32, r863: i32, r864: i32, r865: i32, r866: i32, r867: i32, r868: i32, r869: i32, r870: i32, r871: i32, r872: i32, r873: i32, r874: i32, r875: i32, r876: i32, r877: i32, r878: i32, r879: i32, r880: i32, r881: i32, r882: i32, r883: i32, r884: i32, r885: i32, r886: i32, r887: i32, r888: i32, r889: i32, r890: i32, r891: i32, r892: i32, r893: i32, r894: i32, r895: i32, r896: i32, r897: i32, r898: i32, r899: i32, r900: i32, r901: i32, r902: i32, r903: i32, r904: i32, r905: i32, r906: i32, r907: i32, r908: i32, r909: i32, r910: i32, r911: i32, r912: i32, r913: i32, r914: i32, r915: i32, r916: i32, r917: i32, r918: i32, r919: i32, r920: i32, r921: i32, r922: i32, r923: i32, r924: i32, r925: i32, r926: i32, r927: i32, r928: i32, r929: i32, r930: i32, r931: i32, r932: i32, r933: i32, r934: i32, r935: i32, r936: i32, r937: i32, r938: i32, r939: i32, r940: i32, r941: i32, r942: i32, r943: i32, r944: i32, r945: i32, r946: i32, r947: i32, r948: i32, r949: i32, r950: i32, r951: i32, r952: i32, r953: i32, r954: i32, r955: i32, r956: i32, r957: i32, r958: i32, r959: i32, r960: i32, r961: i32, r962: i32, r963: i32, r964: i32, r965: i32, r966: i32, r967: i32, r968: i32, r969: i32, r970: i32, r971: i32, r972: i32, r973: i32, r974: i32, r975: i32, r976: i32, r977: i32, r978: i32, r979: i32, r980: i32, r981: i32, r982: i32, r983: i32, r984: i32, r985: i32, r986: i32, r987: i32, r988: i32, r989: i32, r990: i32, r991: i32, r992: i32, r993: i32, r994: i32, r995: i32, r996: i32, r997: i32, r998: i32, r999: i32, r1000: i32) {
}
```

```errors
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
'r0' may be unassigned here: assign it on every path before returning
'r1' may be unassigned here: assign it on every path before returning
'r2' may be unassigned here: assign it on every path before returning
'r3' may be unassigned here: assign it on every path before returning
'r4' may be unassigned here: assign it on every path before returning
'r5' may be unassigned here: assign it on every path before returning
'r6' may be unassigned here: assign it on every path before returning
'r7' may be unassigned here: assign it on every path before returning
'r8' may be unassigned here: assign it on every path before returning
'r9' may be unassigned here: assign it on every path before returning
'r10' may be unassigned here: assign it on every path before returning
'r11' may be unassigned here: assign it on every path before returning
'r12' may be unassigned here: assign it on every path before returning
'r13' may be unassigned here: assign it on every path before returning
'r14' may be unassigned here: assign it on every path before returning
'r15' may be unassigned here: assign it on every path before returning
'r16' may be unassigned here: assign it on every path before returning
'r17' may be unassigned here: assign it on every path before returning
'r18' may be unassigned here: assign it on every path before returning
'r19' may be unassigned here: assign it on every path before returning
'r20' may be unassigned here: assign it on every path before returning
'r21' may be unassigned here: assign it on every path before returning
'r22' may be unassigned here: assign it on every path before returning
'r23' may be unassigned here: assign it on every path before returning
'r24' may be unassigned here: assign it on every path before returning
'r25' may be unassigned here: assign it on every path before returning
'r26' may be unassigned here: assign it on every path before returning
'r27' may be unassigned here: assign it on every path before returning
'r28' may be unassigned here: assign it on every path before returning
'r29' may be unassigned here: assign it on every path before returning
'r30' may be unassigned here: assign it on every path before returning
'r31' may be unassigned here: assign it on every path before returning
'r32' may be unassigned here: assign it on every path before returning
'r33' may be unassigned here: assign it on every path before returning
'r34' may be unassigned here: assign it on every path before returning
'r35' may be unassigned here: assign it on every path before returning
'r36' may be unassigned here: assign it on every path before returning
'r37' may be unassigned here: assign it on every path before returning
'r38' may be unassigned here: assign it on every path before returning
'r39' may be unassigned here: assign it on every path before returning
'r40' may be unassigned here: assign it on every path before returning
'r41' may be unassigned here: assign it on every path before returning
'r42' may be unassigned here: assign it on every path before returning
'r43' may be unassigned here: assign it on every path before returning
'r44' may be unassigned here: assign it on every path before returning
'r45' may be unassigned here: assign it on every path before returning
'r46' may be unassigned here: assign it on every path before returning
'r47' may be unassigned here: assign it on every path before returning
'r48' may be unassigned here: assign it on every path before returning
'r49' may be unassigned here: assign it on every path before returning
'r50' may be unassigned here: assign it on every path before returning
'r51' may be unassigned here: assign it on every path before returning
'r52' may be unassigned here: assign it on every path before returning
'r53' may be unassigned here: assign it on every path before returning
'r54' may be unassigned here: assign it on every path before returning
'r55' may be unassigned here: assign it on every path before returning
'r56' may be unassigned here: assign it on every path before returning
'r57' may be unassigned here: assign it on every path before returning
'r58' may be unassigned here: assign it on every path before returning
'r59' may be unassigned here: assign it on every path before returning
'r60' may be unassigned here: assign it on every path before returning
'r61' may be unassigned here: assign it on every path before returning
'r62' may be unassigned here: assign it on every path before returning
'r63' may be unassigned here: assign it on every path before returning
'r64' may be unassigned here: assign it on every path before returning
'r65' may be unassigned here: assign it on every path before returning
'r66' may be unassigned here: assign it on every path before returning
'r67' may be unassigned here: assign it on every path before returning
'r68' may be unassigned here: assign it on every path before returning
'r69' may be unassigned here: assign it on every path before returning
'r70' may be unassigned here: assign it on every path before returning
'r71' may be unassigned here: assign it on every path before returning
'r72' may be unassigned here: assign it on every path before returning
'r73' may be unassigned here: assign it on every path before returning
'r74' may be unassigned here: assign it on every path before returning
'r75' may be unassigned here: assign it on every path before returning
'r76' may be unassigned here: assign it on every path before returning
'r77' may be unassigned here: assign it on every path before returning
'r78' may be unassigned here: assign it on every path before returning
'r79' may be unassigned here: assign it on every path before returning
'r80' may be unassigned here: assign it on every path before returning
'r81' may be unassigned here: assign it on every path before returning
'r82' may be unassigned here: assign it on every path before returning
'r83' may be unassigned here: assign it on every path before returning
'r84' may be unassigned here: assign it on every path before returning
'r85' may be unassigned here: assign it on every path before returning
'r86' may be unassigned here: assign it on every path before returning
'r87' may be unassigned here: assign it on every path before returning
'r88' may be unassigned here: assign it on every path before returning
'r89' may be unassigned here: assign it on every path before returning
'r90' may be unassigned here: assign it on every path before returning
'r91' may be unassigned here: assign it on every path before returning
'r92' may be unassigned here: assign it on every path before returning
'r93' may be unassigned here: assign it on every path before returning
'r94' may be unassigned here: assign it on every path before returning
'r95' may be unassigned here: assign it on every path before returning
'r96' may be unassigned here: assign it on every path before returning
'r97' may be unassigned here: assign it on every path before returning
'r98' may be unassigned here: assign it on every path before returning
'r99' may be unassigned here: assign it on every path before returning
'r100' may be unassigned here: assign it on every path before returning
'r101' may be unassigned here: assign it on every path before returning
'r102' may be unassigned here: assign it on every path before returning
'r103' may be unassigned here: assign it on every path before returning
'r104' may be unassigned here: assign it on every path before returning
'r105' may be unassigned here: assign it on every path before returning
'r106' may be unassigned here: assign it on every path before returning
'r107' may be unassigned here: assign it on every path before returning
'r108' may be unassigned here: assign it on every path before returning
'r109' may be unassigned here: assign it on every path before returning
'r110' may be unassigned here: assign it on every path before returning
'r111' may be unassigned here: assign it on every path before returning
'r112' may be unassigned here: assign it on every path before returning
'r113' may be unassigned here: assign it on every path before returning
'r114' may be unassigned here: assign it on every path before returning
'r115' may be unassigned here: assign it on every path before returning
'r116' may be unassigned here: assign it on every path before returning
'r117' may be unassigned here: assign it on every path before returning
'r118' may be unassigned here: assign it on every path before returning
'r119' may be unassigned here: assign it on every path before returning
'r120' may be unassigned here: assign it on every path before returning
'r121' may be unassigned here: assign it on every path before returning
'r122' may be unassigned here: assign it on every path before returning
'r123' may be unassigned here: assign it on every path before returning
'r124' may be unassigned here: assign it on every path before returning
'r125' may be unassigned here: assign it on every path before returning
'r126' may be unassigned here: assign it on every path before returning
'r127' may be unassigned here: assign it on every path before returning
'r128' may be unassigned here: assign it on every path before returning
'r129' may be unassigned here: assign it on every path before returning
'r130' may be unassigned here: assign it on every path before returning
'r131' may be unassigned here: assign it on every path before returning
'r132' may be unassigned here: assign it on every path before returning
'r133' may be unassigned here: assign it on every path before returning
'r134' may be unassigned here: assign it on every path before returning
'r135' may be unassigned here: assign it on every path before returning
'r136' may be unassigned here: assign it on every path before returning
'r137' may be unassigned here: assign it on every path before returning
'r138' may be unassigned here: assign it on every path before returning
'r139' may be unassigned here: assign it on every path before returning
'r140' may be unassigned here: assign it on every path before returning
'r141' may be unassigned here: assign it on every path before returning
'r142' may be unassigned here: assign it on every path before returning
'r143' may be unassigned here: assign it on every path before returning
'r144' may be unassigned here: assign it on every path before returning
'r145' may be unassigned here: assign it on every path before returning
'r146' may be unassigned here: assign it on every path before returning
'r147' may be unassigned here: assign it on every path before returning
'r148' may be unassigned here: assign it on every path before returning
'r149' may be unassigned here: assign it on every path before returning
'r150' may be unassigned here: assign it on every path before returning
'r151' may be unassigned here: assign it on every path before returning
'r152' may be unassigned here: assign it on every path before returning
'r153' may be unassigned here: assign it on every path before returning
'r154' may be unassigned here: assign it on every path before returning
'r155' may be unassigned here: assign it on every path before returning
'r156' may be unassigned here: assign it on every path before returning
'r157' may be unassigned here: assign it on every path before returning
'r158' may be unassigned here: assign it on every path before returning
'r159' may be unassigned here: assign it on every path before returning
'r160' may be unassigned here: assign it on every path before returning
'r161' may be unassigned here: assign it on every path before returning
'r162' may be unassigned here: assign it on every path before returning
'r163' may be unassigned here: assign it on every path before returning
'r164' may be unassigned here: assign it on every path before returning
'r165' may be unassigned here: assign it on every path before returning
'r166' may be unassigned here: assign it on every path before returning
'r167' may be unassigned here: assign it on every path before returning
'r168' may be unassigned here: assign it on every path before returning
'r169' may be unassigned here: assign it on every path before returning
'r170' may be unassigned here: assign it on every path before returning
'r171' may be unassigned here: assign it on every path before returning
'r172' may be unassigned here: assign it on every path before returning
'r173' may be unassigned here: assign it on every path before returning
'r174' may be unassigned here: assign it on every path before returning
'r175' may be unassigned here: assign it on every path before returning
'r176' may be unassigned here: assign it on every path before returning
'r177' may be unassigned here: assign it on every path before returning
'r178' may be unassigned here: assign it on every path before returning
'r179' may be unassigned here: assign it on every path before returning
'r180' may be unassigned here: assign it on every path before returning
'r181' may be unassigned here: assign it on every path before returning
'r182' may be unassigned here: assign it on every path before returning
'r183' may be unassigned here: assign it on every path before returning
'r184' may be unassigned here: assign it on every path before returning
'r185' may be unassigned here: assign it on every path before returning
'r186' may be unassigned here: assign it on every path before returning
'r187' may be unassigned here: assign it on every path before returning
'r188' may be unassigned here: assign it on every path before returning
'r189' may be unassigned here: assign it on every path before returning
'r190' may be unassigned here: assign it on every path before returning
'r191' may be unassigned here: assign it on every path before returning
'r192' may be unassigned here: assign it on every path before returning
'r193' may be unassigned here: assign it on every path before returning
'r194' may be unassigned here: assign it on every path before returning
'r195' may be unassigned here: assign it on every path before returning
'r196' may be unassigned here: assign it on every path before returning
'r197' may be unassigned here: assign it on every path before returning
'r198' may be unassigned here: assign it on every path before returning
'r199' may be unassigned here: assign it on every path before returning
'r200' may be unassigned here: assign it on every path before returning
'r201' may be unassigned here: assign it on every path before returning
'r202' may be unassigned here: assign it on every path before returning
'r203' may be unassigned here: assign it on every path before returning
'r204' may be unassigned here: assign it on every path before returning
'r205' may be unassigned here: assign it on every path before returning
'r206' may be unassigned here: assign it on every path before returning
'r207' may be unassigned here: assign it on every path before returning
'r208' may be unassigned here: assign it on every path before returning
'r209' may be unassigned here: assign it on every path before returning
'r210' may be unassigned here: assign it on every path before returning
'r211' may be unassigned here: assign it on every path before returning
'r212' may be unassigned here: assign it on every path before returning
'r213' may be unassigned here: assign it on every path before returning
'r214' may be unassigned here: assign it on every path before returning
'r215' may be unassigned here: assign it on every path before returning
'r216' may be unassigned here: assign it on every path before returning
'r217' may be unassigned here: assign it on every path before returning
'r218' may be unassigned here: assign it on every path before returning
'r219' may be unassigned here: assign it on every path before returning
'r220' may be unassigned here: assign it on every path before returning
'r221' may be unassigned here: assign it on every path before returning
'r222' may be unassigned here: assign it on every path before returning
'r223' may be unassigned here: assign it on every path before returning
'r224' may be unassigned here: assign it on every path before returning
'r225' may be unassigned here: assign it on every path before returning
'r226' may be unassigned here: assign it on every path before returning
'r227' may be unassigned here: assign it on every path before returning
'r228' may be unassigned here: assign it on every path before returning
'r229' may be unassigned here: assign it on every path before returning
'r230' may be unassigned here: assign it on every path before returning
'r231' may be unassigned here: assign it on every path before returning
'r232' may be unassigned here: assign it on every path before returning
'r233' may be unassigned here: assign it on every path before returning
'r234' may be unassigned here: assign it on every path before returning
'r235' may be unassigned here: assign it on every path before returning
'r236' may be unassigned here: assign it on every path before returning
'r237' may be unassigned here: assign it on every path before returning
'r238' may be unassigned here: assign it on every path before returning
'r239' may be unassigned here: assign it on every path before returning
'r240' may be unassigned here: assign it on every path before returning
'r241' may be unassigned here: assign it on every path before returning
'r242' may be unassigned here: assign it on every path before returning
'r243' may be unassigned here: assign it on every path before returning
'r244' may be unassigned here: assign it on every path before returning
'r245' may be unassigned here: assign it on every path before returning
'r246' may be unassigned here: assign it on every path before returning
'r247' may be unassigned here: assign it on every path before returning
'r248' may be unassigned here: assign it on every path before returning
'r249' may be unassigned here: assign it on every path before returning
'r250' may be unassigned here: assign it on every path before returning
'r251' may be unassigned here: assign it on every path before returning
'r252' may be unassigned here: assign it on every path before returning
'r253' may be unassigned here: assign it on every path before returning
'r254' may be unassigned here: assign it on every path before returning
'r255' may be unassigned here: assign it on every path before returning
'r256' may be unassigned here: assign it on every path before returning
'r257' may be unassigned here: assign it on every path before returning
'r258' may be unassigned here: assign it on every path before returning
'r259' may be unassigned here: assign it on every path before returning
'r260' may be unassigned here: assign it on every path before returning
'r261' may be unassigned here: assign it on every path before returning
'r262' may be unassigned here: assign it on every path before returning
'r263' may be unassigned here: assign it on every path before returning
'r264' may be unassigned here: assign it on every path before returning
'r265' may be unassigned here: assign it on every path before returning
'r266' may be unassigned here: assign it on every path before returning
'r267' may be unassigned here: assign it on every path before returning
'r268' may be unassigned here: assign it on every path before returning
'r269' may be unassigned here: assign it on every path before returning
'r270' may be unassigned here: assign it on every path before returning
'r271' may be unassigned here: assign it on every path before returning
'r272' may be unassigned here: assign it on every path before returning
'r273' may be unassigned here: assign it on every path before returning
'r274' may be unassigned here: assign it on every path before returning
'r275' may be unassigned here: assign it on every path before returning
'r276' may be unassigned here: assign it on every path before returning
'r277' may be unassigned here: assign it on every path before returning
'r278' may be unassigned here: assign it on every path before returning
'r279' may be unassigned here: assign it on every path before returning
'r280' may be unassigned here: assign it on every path before returning
'r281' may be unassigned here: assign it on every path before returning
'r282' may be unassigned here: assign it on every path before returning
'r283' may be unassigned here: assign it on every path before returning
'r284' may be unassigned here: assign it on every path before returning
'r285' may be unassigned here: assign it on every path before returning
'r286' may be unassigned here: assign it on every path before returning
'r287' may be unassigned here: assign it on every path before returning
'r288' may be unassigned here: assign it on every path before returning
'r289' may be unassigned here: assign it on every path before returning
'r290' may be unassigned here: assign it on every path before returning
'r291' may be unassigned here: assign it on every path before returning
'r292' may be unassigned here: assign it on every path before returning
'r293' may be unassigned here: assign it on every path before returning
'r294' may be unassigned here: assign it on every path before returning
'r295' may be unassigned here: assign it on every path before returning
'r296' may be unassigned here: assign it on every path before returning
'r297' may be unassigned here: assign it on every path before returning
'r298' may be unassigned here: assign it on every path before returning
'r299' may be unassigned here: assign it on every path before returning
'r300' may be unassigned here: assign it on every path before returning
'r301' may be unassigned here: assign it on every path before returning
'r302' may be unassigned here: assign it on every path before returning
'r303' may be unassigned here: assign it on every path before returning
'r304' may be unassigned here: assign it on every path before returning
'r305' may be unassigned here: assign it on every path before returning
'r306' may be unassigned here: assign it on every path before returning
'r307' may be unassigned here: assign it on every path before returning
'r308' may be unassigned here: assign it on every path before returning
'r309' may be unassigned here: assign it on every path before returning
'r310' may be unassigned here: assign it on every path before returning
'r311' may be unassigned here: assign it on every path before returning
'r312' may be unassigned here: assign it on every path before returning
'r313' may be unassigned here: assign it on every path before returning
'r314' may be unassigned here: assign it on every path before returning
'r315' may be unassigned here: assign it on every path before returning
'r316' may be unassigned here: assign it on every path before returning
'r317' may be unassigned here: assign it on every path before returning
'r318' may be unassigned here: assign it on every path before returning
'r319' may be unassigned here: assign it on every path before returning
'r320' may be unassigned here: assign it on every path before returning
'r321' may be unassigned here: assign it on every path before returning
'r322' may be unassigned here: assign it on every path before returning
'r323' may be unassigned here: assign it on every path before returning
'r324' may be unassigned here: assign it on every path before returning
'r325' may be unassigned here: assign it on every path before returning
'r326' may be unassigned here: assign it on every path before returning
'r327' may be unassigned here: assign it on every path before returning
'r328' may be unassigned here: assign it on every path before returning
'r329' may be unassigned here: assign it on every path before returning
'r330' may be unassigned here: assign it on every path before returning
'r331' may be unassigned here: assign it on every path before returning
'r332' may be unassigned here: assign it on every path before returning
'r333' may be unassigned here: assign it on every path before returning
'r334' may be unassigned here: assign it on every path before returning
'r335' may be unassigned here: assign it on every path before returning
'r336' may be unassigned here: assign it on every path before returning
'r337' may be unassigned here: assign it on every path before returning
'r338' may be unassigned here: assign it on every path before returning
'r339' may be unassigned here: assign it on every path before returning
'r340' may be unassigned here: assign it on every path before returning
'r341' may be unassigned here: assign it on every path before returning
'r342' may be unassigned here: assign it on every path before returning
'r343' may be unassigned here: assign it on every path before returning
'r344' may be unassigned here: assign it on every path before returning
'r345' may be unassigned here: assign it on every path before returning
'r346' may be unassigned here: assign it on every path before returning
'r347' may be unassigned here: assign it on every path before returning
'r348' may be unassigned here: assign it on every path before returning
'r349' may be unassigned here: assign it on every path before returning
'r350' may be unassigned here: assign it on every path before returning
'r351' may be unassigned here: assign it on every path before returning
'r352' may be unassigned here: assign it on every path before returning
'r353' may be unassigned here: assign it on every path before returning
'r354' may be unassigned here: assign it on every path before returning
'r355' may be unassigned here: assign it on every path before returning
'r356' may be unassigned here: assign it on every path before returning
'r357' may be unassigned here: assign it on every path before returning
'r358' may be unassigned here: assign it on every path before returning
'r359' may be unassigned here: assign it on every path before returning
'r360' may be unassigned here: assign it on every path before returning
'r361' may be unassigned here: assign it on every path before returning
'r362' may be unassigned here: assign it on every path before returning
'r363' may be unassigned here: assign it on every path before returning
'r364' may be unassigned here: assign it on every path before returning
'r365' may be unassigned here: assign it on every path before returning
'r366' may be unassigned here: assign it on every path before returning
'r367' may be unassigned here: assign it on every path before returning
'r368' may be unassigned here: assign it on every path before returning
'r369' may be unassigned here: assign it on every path before returning
'r370' may be unassigned here: assign it on every path before returning
'r371' may be unassigned here: assign it on every path before returning
'r372' may be unassigned here: assign it on every path before returning
'r373' may be unassigned here: assign it on every path before returning
'r374' may be unassigned here: assign it on every path before returning
'r375' may be unassigned here: assign it on every path before returning
'r376' may be unassigned here: assign it on every path before returning
'r377' may be unassigned here: assign it on every path before returning
'r378' may be unassigned here: assign it on every path before returning
'r379' may be unassigned here: assign it on every path before returning
'r380' may be unassigned here: assign it on every path before returning
'r381' may be unassigned here: assign it on every path before returning
'r382' may be unassigned here: assign it on every path before returning
'r383' may be unassigned here: assign it on every path before returning
'r384' may be unassigned here: assign it on every path before returning
'r385' may be unassigned here: assign it on every path before returning
'r386' may be unassigned here: assign it on every path before returning
'r387' may be unassigned here: assign it on every path before returning
'r388' may be unassigned here: assign it on every path before returning
'r389' may be unassigned here: assign it on every path before returning
'r390' may be unassigned here: assign it on every path before returning
'r391' may be unassigned here: assign it on every path before returning
'r392' may be unassigned here: assign it on every path before returning
'r393' may be unassigned here: assign it on every path before returning
'r394' may be unassigned here: assign it on every path before returning
'r395' may be unassigned here: assign it on every path before returning
'r396' may be unassigned here: assign it on every path before returning
'r397' may be unassigned here: assign it on every path before returning
'r398' may be unassigned here: assign it on every path before returning
'r399' may be unassigned here: assign it on every path before returning
'r400' may be unassigned here: assign it on every path before returning
'r401' may be unassigned here: assign it on every path before returning
'r402' may be unassigned here: assign it on every path before returning
'r403' may be unassigned here: assign it on every path before returning
'r404' may be unassigned here: assign it on every path before returning
'r405' may be unassigned here: assign it on every path before returning
'r406' may be unassigned here: assign it on every path before returning
'r407' may be unassigned here: assign it on every path before returning
'r408' may be unassigned here: assign it on every path before returning
'r409' may be unassigned here: assign it on every path before returning
'r410' may be unassigned here: assign it on every path before returning
'r411' may be unassigned here: assign it on every path before returning
'r412' may be unassigned here: assign it on every path before returning
'r413' may be unassigned here: assign it on every path before returning
'r414' may be unassigned here: assign it on every path before returning
'r415' may be unassigned here: assign it on every path before returning
'r416' may be unassigned here: assign it on every path before returning
'r417' may be unassigned here: assign it on every path before returning
'r418' may be unassigned here: assign it on every path before returning
'r419' may be unassigned here: assign it on every path before returning
'r420' may be unassigned here: assign it on every path before returning
'r421' may be unassigned here: assign it on every path before returning
'r422' may be unassigned here: assign it on every path before returning
'r423' may be unassigned here: assign it on every path before returning
'r424' may be unassigned here: assign it on every path before returning
'r425' may be unassigned here: assign it on every path before returning
'r426' may be unassigned here: assign it on every path before returning
'r427' may be unassigned here: assign it on every path before returning
'r428' may be unassigned here: assign it on every path before returning
'r429' may be unassigned here: assign it on every path before returning
'r430' may be unassigned here: assign it on every path before returning
'r431' may be unassigned here: assign it on every path before returning
'r432' may be unassigned here: assign it on every path before returning
'r433' may be unassigned here: assign it on every path before returning
'r434' may be unassigned here: assign it on every path before returning
'r435' may be unassigned here: assign it on every path before returning
'r436' may be unassigned here: assign it on every path before returning
'r437' may be unassigned here: assign it on every path before returning
'r438' may be unassigned here: assign it on every path before returning
'r439' may be unassigned here: assign it on every path before returning
'r440' may be unassigned here: assign it on every path before returning
'r441' may be unassigned here: assign it on every path before returning
'r442' may be unassigned here: assign it on every path before returning
'r443' may be unassigned here: assign it on every path before returning
'r444' may be unassigned here: assign it on every path before returning
'r445' may be unassigned here: assign it on every path before returning
'r446' may be unassigned here: assign it on every path before returning
'r447' may be unassigned here: assign it on every path before returning
'r448' may be unassigned here: assign it on every path before returning
'r449' may be unassigned here: assign it on every path before returning
'r450' may be unassigned here: assign it on every path before returning
'r451' may be unassigned here: assign it on every path before returning
'r452' may be unassigned here: assign it on every path before returning
'r453' may be unassigned here: assign it on every path before returning
'r454' may be unassigned here: assign it on every path before returning
'r455' may be unassigned here: assign it on every path before returning
'r456' may be unassigned here: assign it on every path before returning
'r457' may be unassigned here: assign it on every path before returning
'r458' may be unassigned here: assign it on every path before returning
'r459' may be unassigned here: assign it on every path before returning
'r460' may be unassigned here: assign it on every path before returning
'r461' may be unassigned here: assign it on every path before returning
'r462' may be unassigned here: assign it on every path before returning
'r463' may be unassigned here: assign it on every path before returning
'r464' may be unassigned here: assign it on every path before returning
'r465' may be unassigned here: assign it on every path before returning
'r466' may be unassigned here: assign it on every path before returning
'r467' may be unassigned here: assign it on every path before returning
'r468' may be unassigned here: assign it on every path before returning
'r469' may be unassigned here: assign it on every path before returning
'r470' may be unassigned here: assign it on every path before returning
'r471' may be unassigned here: assign it on every path before returning
'r472' may be unassigned here: assign it on every path before returning
'r473' may be unassigned here: assign it on every path before returning
'r474' may be unassigned here: assign it on every path before returning
'r475' may be unassigned here: assign it on every path before returning
'r476' may be unassigned here: assign it on every path before returning
'r477' may be unassigned here: assign it on every path before returning
'r478' may be unassigned here: assign it on every path before returning
'r479' may be unassigned here: assign it on every path before returning
'r480' may be unassigned here: assign it on every path before returning
'r481' may be unassigned here: assign it on every path before returning
'r482' may be unassigned here: assign it on every path before returning
'r483' may be unassigned here: assign it on every path before returning
'r484' may be unassigned here: assign it on every path before returning
'r485' may be unassigned here: assign it on every path before returning
'r486' may be unassigned here: assign it on every path before returning
'r487' may be unassigned here: assign it on every path before returning
'r488' may be unassigned here: assign it on every path before returning
'r489' may be unassigned here: assign it on every path before returning
'r490' may be unassigned here: assign it on every path before returning
'r491' may be unassigned here: assign it on every path before returning
'r492' may be unassigned here: assign it on every path before returning
'r493' may be unassigned here: assign it on every path before returning
'r494' may be unassigned here: assign it on every path before returning
'r495' may be unassigned here: assign it on every path before returning
'r496' may be unassigned here: assign it on every path before returning
'r497' may be unassigned here: assign it on every path before returning
'r498' may be unassigned here: assign it on every path before returning
'r499' may be unassigned here: assign it on every path before returning
'r500' may be unassigned here: assign it on every path before returning
'r501' may be unassigned here: assign it on every path before returning
'r502' may be unassigned here: assign it on every path before returning
'r503' may be unassigned here: assign it on every path before returning
'r504' may be unassigned here: assign it on every path before returning
'r505' may be unassigned here: assign it on every path before returning
'r506' may be unassigned here: assign it on every path before returning
'r507' may be unassigned here: assign it on every path before returning
'r508' may be unassigned here: assign it on every path before returning
'r509' may be unassigned here: assign it on every path before returning
'r510' may be unassigned here: assign it on every path before returning
'r511' may be unassigned here: assign it on every path before returning
'r512' may be unassigned here: assign it on every path before returning
'r513' may be unassigned here: assign it on every path before returning
'r514' may be unassigned here: assign it on every path before returning
'r515' may be unassigned here: assign it on every path before returning
'r516' may be unassigned here: assign it on every path before returning
'r517' may be unassigned here: assign it on every path before returning
'r518' may be unassigned here: assign it on every path before returning
'r519' may be unassigned here: assign it on every path before returning
'r520' may be unassigned here: assign it on every path before returning
'r521' may be unassigned here: assign it on every path before returning
'r522' may be unassigned here: assign it on every path before returning
'r523' may be unassigned here: assign it on every path before returning
'r524' may be unassigned here: assign it on every path before returning
'r525' may be unassigned here: assign it on every path before returning
'r526' may be unassigned here: assign it on every path before returning
'r527' may be unassigned here: assign it on every path before returning
'r528' may be unassigned here: assign it on every path before returning
'r529' may be unassigned here: assign it on every path before returning
'r530' may be unassigned here: assign it on every path before returning
'r531' may be unassigned here: assign it on every path before returning
'r532' may be unassigned here: assign it on every path before returning
'r533' may be unassigned here: assign it on every path before returning
'r534' may be unassigned here: assign it on every path before returning
'r535' may be unassigned here: assign it on every path before returning
'r536' may be unassigned here: assign it on every path before returning
'r537' may be unassigned here: assign it on every path before returning
'r538' may be unassigned here: assign it on every path before returning
'r539' may be unassigned here: assign it on every path before returning
'r540' may be unassigned here: assign it on every path before returning
'r541' may be unassigned here: assign it on every path before returning
'r542' may be unassigned here: assign it on every path before returning
'r543' may be unassigned here: assign it on every path before returning
'r544' may be unassigned here: assign it on every path before returning
'r545' may be unassigned here: assign it on every path before returning
'r546' may be unassigned here: assign it on every path before returning
'r547' may be unassigned here: assign it on every path before returning
'r548' may be unassigned here: assign it on every path before returning
'r549' may be unassigned here: assign it on every path before returning
'r550' may be unassigned here: assign it on every path before returning
'r551' may be unassigned here: assign it on every path before returning
'r552' may be unassigned here: assign it on every path before returning
'r553' may be unassigned here: assign it on every path before returning
'r554' may be unassigned here: assign it on every path before returning
'r555' may be unassigned here: assign it on every path before returning
'r556' may be unassigned here: assign it on every path before returning
'r557' may be unassigned here: assign it on every path before returning
'r558' may be unassigned here: assign it on every path before returning
'r559' may be unassigned here: assign it on every path before returning
'r560' may be unassigned here: assign it on every path before returning
'r561' may be unassigned here: assign it on every path before returning
'r562' may be unassigned here: assign it on every path before returning
'r563' may be unassigned here: assign it on every path before returning
'r564' may be unassigned here: assign it on every path before returning
'r565' may be unassigned here: assign it on every path before returning
'r566' may be unassigned here: assign it on every path before returning
'r567' may be unassigned here: assign it on every path before returning
'r568' may be unassigned here: assign it on every path before returning
'r569' may be unassigned here: assign it on every path before returning
'r570' may be unassigned here: assign it on every path before returning
'r571' may be unassigned here: assign it on every path before returning
'r572' may be unassigned here: assign it on every path before returning
'r573' may be unassigned here: assign it on every path before returning
'r574' may be unassigned here: assign it on every path before returning
'r575' may be unassigned here: assign it on every path before returning
'r576' may be unassigned here: assign it on every path before returning
'r577' may be unassigned here: assign it on every path before returning
'r578' may be unassigned here: assign it on every path before returning
'r579' may be unassigned here: assign it on every path before returning
'r580' may be unassigned here: assign it on every path before returning
'r581' may be unassigned here: assign it on every path before returning
'r582' may be unassigned here: assign it on every path before returning
'r583' may be unassigned here: assign it on every path before returning
'r584' may be unassigned here: assign it on every path before returning
'r585' may be unassigned here: assign it on every path before returning
'r586' may be unassigned here: assign it on every path before returning
'r587' may be unassigned here: assign it on every path before returning
'r588' may be unassigned here: assign it on every path before returning
'r589' may be unassigned here: assign it on every path before returning
'r590' may be unassigned here: assign it on every path before returning
'r591' may be unassigned here: assign it on every path before returning
'r592' may be unassigned here: assign it on every path before returning
'r593' may be unassigned here: assign it on every path before returning
'r594' may be unassigned here: assign it on every path before returning
'r595' may be unassigned here: assign it on every path before returning
'r596' may be unassigned here: assign it on every path before returning
'r597' may be unassigned here: assign it on every path before returning
'r598' may be unassigned here: assign it on every path before returning
'r599' may be unassigned here: assign it on every path before returning
'r600' may be unassigned here: assign it on every path before returning
'r601' may be unassigned here: assign it on every path before returning
'r602' may be unassigned here: assign it on every path before returning
'r603' may be unassigned here: assign it on every path before returning
'r604' may be unassigned here: assign it on every path before returning
'r605' may be unassigned here: assign it on every path before returning
'r606' may be unassigned here: assign it on every path before returning
'r607' may be unassigned here: assign it on every path before returning
'r608' may be unassigned here: assign it on every path before returning
'r609' may be unassigned here: assign it on every path before returning
'r610' may be unassigned here: assign it on every path before returning
'r611' may be unassigned here: assign it on every path before returning
'r612' may be unassigned here: assign it on every path before returning
'r613' may be unassigned here: assign it on every path before returning
'r614' may be unassigned here: assign it on every path before returning
'r615' may be unassigned here: assign it on every path before returning
'r616' may be unassigned here: assign it on every path before returning
'r617' may be unassigned here: assign it on every path before returning
'r618' may be unassigned here: assign it on every path before returning
'r619' may be unassigned here: assign it on every path before returning
'r620' may be unassigned here: assign it on every path before returning
'r621' may be unassigned here: assign it on every path before returning
'r622' may be unassigned here: assign it on every path before returning
'r623' may be unassigned here: assign it on every path before returning
'r624' may be unassigned here: assign it on every path before returning
'r625' may be unassigned here: assign it on every path before returning
'r626' may be unassigned here: assign it on every path before returning
'r627' may be unassigned here: assign it on every path before returning
'r628' may be unassigned here: assign it on every path before returning
'r629' may be unassigned here: assign it on every path before returning
'r630' may be unassigned here: assign it on every path before returning
'r631' may be unassigned here: assign it on every path before returning
'r632' may be unassigned here: assign it on every path before returning
'r633' may be unassigned here: assign it on every path before returning
'r634' may be unassigned here: assign it on every path before returning
'r635' may be unassigned here: assign it on every path before returning
'r636' may be unassigned here: assign it on every path before returning
'r637' may be unassigned here: assign it on every path before returning
'r638' may be unassigned here: assign it on every path before returning
'r639' may be unassigned here: assign it on every path before returning
'r640' may be unassigned here: assign it on every path before returning
'r641' may be unassigned here: assign it on every path before returning
'r642' may be unassigned here: assign it on every path before returning
'r643' may be unassigned here: assign it on every path before returning
'r644' may be unassigned here: assign it on every path before returning
'r645' may be unassigned here: assign it on every path before returning
'r646' may be unassigned here: assign it on every path before returning
'r647' may be unassigned here: assign it on every path before returning
'r648' may be unassigned here: assign it on every path before returning
'r649' may be unassigned here: assign it on every path before returning
'r650' may be unassigned here: assign it on every path before returning
'r651' may be unassigned here: assign it on every path before returning
'r652' may be unassigned here: assign it on every path before returning
'r653' may be unassigned here: assign it on every path before returning
'r654' may be unassigned here: assign it on every path before returning
'r655' may be unassigned here: assign it on every path before returning
'r656' may be unassigned here: assign it on every path before returning
'r657' may be unassigned here: assign it on every path before returning
'r658' may be unassigned here: assign it on every path before returning
'r659' may be unassigned here: assign it on every path before returning
'r660' may be unassigned here: assign it on every path before returning
'r661' may be unassigned here: assign it on every path before returning
'r662' may be unassigned here: assign it on every path before returning
'r663' may be unassigned here: assign it on every path before returning
'r664' may be unassigned here: assign it on every path before returning
'r665' may be unassigned here: assign it on every path before returning
'r666' may be unassigned here: assign it on every path before returning
'r667' may be unassigned here: assign it on every path before returning
'r668' may be unassigned here: assign it on every path before returning
'r669' may be unassigned here: assign it on every path before returning
'r670' may be unassigned here: assign it on every path before returning
'r671' may be unassigned here: assign it on every path before returning
'r672' may be unassigned here: assign it on every path before returning
'r673' may be unassigned here: assign it on every path before returning
'r674' may be unassigned here: assign it on every path before returning
'r675' may be unassigned here: assign it on every path before returning
'r676' may be unassigned here: assign it on every path before returning
'r677' may be unassigned here: assign it on every path before returning
'r678' may be unassigned here: assign it on every path before returning
'r679' may be unassigned here: assign it on every path before returning
'r680' may be unassigned here: assign it on every path before returning
'r681' may be unassigned here: assign it on every path before returning
'r682' may be unassigned here: assign it on every path before returning
'r683' may be unassigned here: assign it on every path before returning
'r684' may be unassigned here: assign it on every path before returning
'r685' may be unassigned here: assign it on every path before returning
'r686' may be unassigned here: assign it on every path before returning
'r687' may be unassigned here: assign it on every path before returning
'r688' may be unassigned here: assign it on every path before returning
'r689' may be unassigned here: assign it on every path before returning
'r690' may be unassigned here: assign it on every path before returning
'r691' may be unassigned here: assign it on every path before returning
'r692' may be unassigned here: assign it on every path before returning
'r693' may be unassigned here: assign it on every path before returning
'r694' may be unassigned here: assign it on every path before returning
'r695' may be unassigned here: assign it on every path before returning
'r696' may be unassigned here: assign it on every path before returning
'r697' may be unassigned here: assign it on every path before returning
'r698' may be unassigned here: assign it on every path before returning
'r699' may be unassigned here: assign it on every path before returning
'r700' may be unassigned here: assign it on every path before returning
'r701' may be unassigned here: assign it on every path before returning
'r702' may be unassigned here: assign it on every path before returning
'r703' may be unassigned here: assign it on every path before returning
'r704' may be unassigned here: assign it on every path before returning
'r705' may be unassigned here: assign it on every path before returning
'r706' may be unassigned here: assign it on every path before returning
'r707' may be unassigned here: assign it on every path before returning
'r708' may be unassigned here: assign it on every path before returning
'r709' may be unassigned here: assign it on every path before returning
'r710' may be unassigned here: assign it on every path before returning
'r711' may be unassigned here: assign it on every path before returning
'r712' may be unassigned here: assign it on every path before returning
'r713' may be unassigned here: assign it on every path before returning
'r714' may be unassigned here: assign it on every path before returning
'r715' may be unassigned here: assign it on every path before returning
'r716' may be unassigned here: assign it on every path before returning
'r717' may be unassigned here: assign it on every path before returning
'r718' may be unassigned here: assign it on every path before returning
'r719' may be unassigned here: assign it on every path before returning
'r720' may be unassigned here: assign it on every path before returning
'r721' may be unassigned here: assign it on every path before returning
'r722' may be unassigned here: assign it on every path before returning
'r723' may be unassigned here: assign it on every path before returning
'r724' may be unassigned here: assign it on every path before returning
'r725' may be unassigned here: assign it on every path before returning
'r726' may be unassigned here: assign it on every path before returning
'r727' may be unassigned here: assign it on every path before returning
'r728' may be unassigned here: assign it on every path before returning
'r729' may be unassigned here: assign it on every path before returning
'r730' may be unassigned here: assign it on every path before returning
'r731' may be unassigned here: assign it on every path before returning
'r732' may be unassigned here: assign it on every path before returning
'r733' may be unassigned here: assign it on every path before returning
'r734' may be unassigned here: assign it on every path before returning
'r735' may be unassigned here: assign it on every path before returning
'r736' may be unassigned here: assign it on every path before returning
'r737' may be unassigned here: assign it on every path before returning
'r738' may be unassigned here: assign it on every path before returning
'r739' may be unassigned here: assign it on every path before returning
'r740' may be unassigned here: assign it on every path before returning
'r741' may be unassigned here: assign it on every path before returning
'r742' may be unassigned here: assign it on every path before returning
'r743' may be unassigned here: assign it on every path before returning
'r744' may be unassigned here: assign it on every path before returning
'r745' may be unassigned here: assign it on every path before returning
'r746' may be unassigned here: assign it on every path before returning
'r747' may be unassigned here: assign it on every path before returning
'r748' may be unassigned here: assign it on every path before returning
'r749' may be unassigned here: assign it on every path before returning
'r750' may be unassigned here: assign it on every path before returning
'r751' may be unassigned here: assign it on every path before returning
'r752' may be unassigned here: assign it on every path before returning
'r753' may be unassigned here: assign it on every path before returning
'r754' may be unassigned here: assign it on every path before returning
'r755' may be unassigned here: assign it on every path before returning
'r756' may be unassigned here: assign it on every path before returning
'r757' may be unassigned here: assign it on every path before returning
'r758' may be unassigned here: assign it on every path before returning
'r759' may be unassigned here: assign it on every path before returning
'r760' may be unassigned here: assign it on every path before returning
'r761' may be unassigned here: assign it on every path before returning
'r762' may be unassigned here: assign it on every path before returning
'r763' may be unassigned here: assign it on every path before returning
'r764' may be unassigned here: assign it on every path before returning
'r765' may be unassigned here: assign it on every path before returning
'r766' may be unassigned here: assign it on every path before returning
'r767' may be unassigned here: assign it on every path before returning
'r768' may be unassigned here: assign it on every path before returning
'r769' may be unassigned here: assign it on every path before returning
'r770' may be unassigned here: assign it on every path before returning
'r771' may be unassigned here: assign it on every path before returning
'r772' may be unassigned here: assign it on every path before returning
'r773' may be unassigned here: assign it on every path before returning
'r774' may be unassigned here: assign it on every path before returning
'r775' may be unassigned here: assign it on every path before returning
'r776' may be unassigned here: assign it on every path before returning
'r777' may be unassigned here: assign it on every path before returning
'r778' may be unassigned here: assign it on every path before returning
'r779' may be unassigned here: assign it on every path before returning
'r780' may be unassigned here: assign it on every path before returning
'r781' may be unassigned here: assign it on every path before returning
'r782' may be unassigned here: assign it on every path before returning
'r783' may be unassigned here: assign it on every path before returning
'r784' may be unassigned here: assign it on every path before returning
'r785' may be unassigned here: assign it on every path before returning
'r786' may be unassigned here: assign it on every path before returning
'r787' may be unassigned here: assign it on every path before returning
'r788' may be unassigned here: assign it on every path before returning
'r789' may be unassigned here: assign it on every path before returning
'r790' may be unassigned here: assign it on every path before returning
'r791' may be unassigned here: assign it on every path before returning
'r792' may be unassigned here: assign it on every path before returning
'r793' may be unassigned here: assign it on every path before returning
'r794' may be unassigned here: assign it on every path before returning
'r795' may be unassigned here: assign it on every path before returning
'r796' may be unassigned here: assign it on every path before returning
'r797' may be unassigned here: assign it on every path before returning
'r798' may be unassigned here: assign it on every path before returning
'r799' may be unassigned here: assign it on every path before returning
'r800' may be unassigned here: assign it on every path before returning
'r801' may be unassigned here: assign it on every path before returning
'r802' may be unassigned here: assign it on every path before returning
'r803' may be unassigned here: assign it on every path before returning
'r804' may be unassigned here: assign it on every path before returning
'r805' may be unassigned here: assign it on every path before returning
'r806' may be unassigned here: assign it on every path before returning
'r807' may be unassigned here: assign it on every path before returning
'r808' may be unassigned here: assign it on every path before returning
'r809' may be unassigned here: assign it on every path before returning
'r810' may be unassigned here: assign it on every path before returning
'r811' may be unassigned here: assign it on every path before returning
'r812' may be unassigned here: assign it on every path before returning
'r813' may be unassigned here: assign it on every path before returning
'r814' may be unassigned here: assign it on every path before returning
'r815' may be unassigned here: assign it on every path before returning
'r816' may be unassigned here: assign it on every path before returning
'r817' may be unassigned here: assign it on every path before returning
'r818' may be unassigned here: assign it on every path before returning
'r819' may be unassigned here: assign it on every path before returning
'r820' may be unassigned here: assign it on every path before returning
'r821' may be unassigned here: assign it on every path before returning
'r822' may be unassigned here: assign it on every path before returning
'r823' may be unassigned here: assign it on every path before returning
'r824' may be unassigned here: assign it on every path before returning
'r825' may be unassigned here: assign it on every path before returning
'r826' may be unassigned here: assign it on every path before returning
'r827' may be unassigned here: assign it on every path before returning
'r828' may be unassigned here: assign it on every path before returning
'r829' may be unassigned here: assign it on every path before returning
'r830' may be unassigned here: assign it on every path before returning
'r831' may be unassigned here: assign it on every path before returning
'r832' may be unassigned here: assign it on every path before returning
'r833' may be unassigned here: assign it on every path before returning
'r834' may be unassigned here: assign it on every path before returning
'r835' may be unassigned here: assign it on every path before returning
'r836' may be unassigned here: assign it on every path before returning
'r837' may be unassigned here: assign it on every path before returning
'r838' may be unassigned here: assign it on every path before returning
'r839' may be unassigned here: assign it on every path before returning
'r840' may be unassigned here: assign it on every path before returning
'r841' may be unassigned here: assign it on every path before returning
'r842' may be unassigned here: assign it on every path before returning
'r843' may be unassigned here: assign it on every path before returning
'r844' may be unassigned here: assign it on every path before returning
'r845' may be unassigned here: assign it on every path before returning
'r846' may be unassigned here: assign it on every path before returning
'r847' may be unassigned here: assign it on every path before returning
'r848' may be unassigned here: assign it on every path before returning
'r849' may be unassigned here: assign it on every path before returning
'r850' may be unassigned here: assign it on every path before returning
'r851' may be unassigned here: assign it on every path before returning
'r852' may be unassigned here: assign it on every path before returning
'r853' may be unassigned here: assign it on every path before returning
'r854' may be unassigned here: assign it on every path before returning
'r855' may be unassigned here: assign it on every path before returning
'r856' may be unassigned here: assign it on every path before returning
'r857' may be unassigned here: assign it on every path before returning
'r858' may be unassigned here: assign it on every path before returning
'r859' may be unassigned here: assign it on every path before returning
'r860' may be unassigned here: assign it on every path before returning
'r861' may be unassigned here: assign it on every path before returning
'r862' may be unassigned here: assign it on every path before returning
'r863' may be unassigned here: assign it on every path before returning
'r864' may be unassigned here: assign it on every path before returning
'r865' may be unassigned here: assign it on every path before returning
'r866' may be unassigned here: assign it on every path before returning
'r867' may be unassigned here: assign it on every path before returning
'r868' may be unassigned here: assign it on every path before returning
'r869' may be unassigned here: assign it on every path before returning
'r870' may be unassigned here: assign it on every path before returning
'r871' may be unassigned here: assign it on every path before returning
'r872' may be unassigned here: assign it on every path before returning
'r873' may be unassigned here: assign it on every path before returning
'r874' may be unassigned here: assign it on every path before returning
'r875' may be unassigned here: assign it on every path before returning
'r876' may be unassigned here: assign it on every path before returning
'r877' may be unassigned here: assign it on every path before returning
'r878' may be unassigned here: assign it on every path before returning
'r879' may be unassigned here: assign it on every path before returning
'r880' may be unassigned here: assign it on every path before returning
'r881' may be unassigned here: assign it on every path before returning
'r882' may be unassigned here: assign it on every path before returning
'r883' may be unassigned here: assign it on every path before returning
'r884' may be unassigned here: assign it on every path before returning
'r885' may be unassigned here: assign it on every path before returning
'r886' may be unassigned here: assign it on every path before returning
'r887' may be unassigned here: assign it on every path before returning
'r888' may be unassigned here: assign it on every path before returning
'r889' may be unassigned here: assign it on every path before returning
'r890' may be unassigned here: assign it on every path before returning
'r891' may be unassigned here: assign it on every path before returning
'r892' may be unassigned here: assign it on every path before returning
'r893' may be unassigned here: assign it on every path before returning
'r894' may be unassigned here: assign it on every path before returning
'r895' may be unassigned here: assign it on every path before returning
'r896' may be unassigned here: assign it on every path before returning
'r897' may be unassigned here: assign it on every path before returning
'r898' may be unassigned here: assign it on every path before returning
'r899' may be unassigned here: assign it on every path before returning
'r900' may be unassigned here: assign it on every path before returning
'r901' may be unassigned here: assign it on every path before returning
'r902' may be unassigned here: assign it on every path before returning
'r903' may be unassigned here: assign it on every path before returning
'r904' may be unassigned here: assign it on every path before returning
'r905' may be unassigned here: assign it on every path before returning
'r906' may be unassigned here: assign it on every path before returning
'r907' may be unassigned here: assign it on every path before returning
'r908' may be unassigned here: assign it on every path before returning
'r909' may be unassigned here: assign it on every path before returning
'r910' may be unassigned here: assign it on every path before returning
'r911' may be unassigned here: assign it on every path before returning
'r912' may be unassigned here: assign it on every path before returning
'r913' may be unassigned here: assign it on every path before returning
'r914' may be unassigned here: assign it on every path before returning
'r915' may be unassigned here: assign it on every path before returning
'r916' may be unassigned here: assign it on every path before returning
'r917' may be unassigned here: assign it on every path before returning
'r918' may be unassigned here: assign it on every path before returning
'r919' may be unassigned here: assign it on every path before returning
'r920' may be unassigned here: assign it on every path before returning
'r921' may be unassigned here: assign it on every path before returning
'r922' may be unassigned here: assign it on every path before returning
'r923' may be unassigned here: assign it on every path before returning
'r924' may be unassigned here: assign it on every path before returning
'r925' may be unassigned here: assign it on every path before returning
'r926' may be unassigned here: assign it on every path before returning
'r927' may be unassigned here: assign it on every path before returning
'r928' may be unassigned here: assign it on every path before returning
'r929' may be unassigned here: assign it on every path before returning
'r930' may be unassigned here: assign it on every path before returning
'r931' may be unassigned here: assign it on every path before returning
'r932' may be unassigned here: assign it on every path before returning
'r933' may be unassigned here: assign it on every path before returning
'r934' may be unassigned here: assign it on every path before returning
'r935' may be unassigned here: assign it on every path before returning
'r936' may be unassigned here: assign it on every path before returning
'r937' may be unassigned here: assign it on every path before returning
'r938' may be unassigned here: assign it on every path before returning
'r939' may be unassigned here: assign it on every path before returning
'r940' may be unassigned here: assign it on every path before returning
'r941' may be unassigned here: assign it on every path before returning
'r942' may be unassigned here: assign it on every path before returning
'r943' may be unassigned here: assign it on every path before returning
'r944' may be unassigned here: assign it on every path before returning
'r945' may be unassigned here: assign it on every path before returning
'r946' may be unassigned here: assign it on every path before returning
'r947' may be unassigned here: assign it on every path before returning
'r948' may be unassigned here: assign it on every path before returning
'r949' may be unassigned here: assign it on every path before returning
'r950' may be unassigned here: assign it on every path before returning
'r951' may be unassigned here: assign it on every path before returning
'r952' may be unassigned here: assign it on every path before returning
'r953' may be unassigned here: assign it on every path before returning
'r954' may be unassigned here: assign it on every path before returning
'r955' may be unassigned here: assign it on every path before returning
'r956' may be unassigned here: assign it on every path before returning
'r957' may be unassigned here: assign it on every path before returning
'r958' may be unassigned here: assign it on every path before returning
'r959' may be unassigned here: assign it on every path before returning
'r960' may be unassigned here: assign it on every path before returning
'r961' may be unassigned here: assign it on every path before returning
'r962' may be unassigned here: assign it on every path before returning
'r963' may be unassigned here: assign it on every path before returning
'r964' may be unassigned here: assign it on every path before returning
'r965' may be unassigned here: assign it on every path before returning
'r966' may be unassigned here: assign it on every path before returning
'r967' may be unassigned here: assign it on every path before returning
'r968' may be unassigned here: assign it on every path before returning
'r969' may be unassigned here: assign it on every path before returning
'r970' may be unassigned here: assign it on every path before returning
'r971' may be unassigned here: assign it on every path before returning
'r972' may be unassigned here: assign it on every path before returning
'r973' may be unassigned here: assign it on every path before returning
'r974' may be unassigned here: assign it on every path before returning
'r975' may be unassigned here: assign it on every path before returning
'r976' may be unassigned here: assign it on every path before returning
'r977' may be unassigned here: assign it on every path before returning
'r978' may be unassigned here: assign it on every path before returning
'r979' may be unassigned here: assign it on every path before returning
'r980' may be unassigned here: assign it on every path before returning
'r981' may be unassigned here: assign it on every path before returning
'r982' may be unassigned here: assign it on every path before returning
'r983' may be unassigned here: assign it on every path before returning
'r984' may be unassigned here: assign it on every path before returning
'r985' may be unassigned here: assign it on every path before returning
'r986' may be unassigned here: assign it on every path before returning
'r987' may be unassigned here: assign it on every path before returning
'r988' may be unassigned here: assign it on every path before returning
'r989' may be unassigned here: assign it on every path before returning
'r990' may be unassigned here: assign it on every path before returning
'r991' may be unassigned here: assign it on every path before returning
'r992' may be unassigned here: assign it on every path before returning
'r993' may be unassigned here: assign it on every path before returning
'r994' may be unassigned here: assign it on every path before returning
'r995' may be unassigned here: assign it on every path before returning
'r996' may be unassigned here: assign it on every path before returning
'r997' may be unassigned here: assign it on every path before returning
'r998' may be unassigned here: assign it on every path before returning
'r999' may be unassigned here: assign it on every path before returning
'r1000' may be unassigned here: assign it on every path before returning
```

```ents
func f(a: [600]u8, b: [401]u8, c: i32) -> i32 => c
```

```errors
the parameters are 1002 registers, more than the 1000 a wasm function takes — pass a large value by pointer
```

```ents
func f(a: [600]u8) -> (x: [600]u8, y: [401]u8) => f(a)
```

```errors
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

```ents
type T = ([500]i64, [501]f32)
func f(a: T) -> T => a
func g() { let x = f }
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
'f' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter
```

```ents
func f(n: u32) -> u32 {
  let a: [600]u32 = [0; 600]
  let b: [400]u32 = [0; 400]
  func g(x: u32) -> u32 => a[0] + b[0] + x
  func h(x: [999]u8) { a[0] = 1 b[0] = 1 n = 2 }
  return g(1)
}
```

```errors
the parameters are 1001 registers with the variables 'g' captures, more than the 1000 a wasm function takes — pass a large value by pointer
the parameters are 2000 registers with the variables 'h' captures, more than the 1000 a wasm function takes — pass a large value by pointer
the results are 1001 registers with the variables 'h' writes, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

```ents
inline func f(a: [1001]u8) -> u8 => a[0]
export "g" inline func g(a: [1001]u8) -> u8 => a[0]
test "t" {
  func h(a: [1001]u8) -> [1001]u8 => a
}
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

## What a function holds

A function needs at most 50000 registers: those of its parameters and variables, and those of each value its code computes, counted as often as it is written out. The error is at the first use that goes over, in the order written. Each case is the smallest that is refused, and for some the largest that is taken.

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x: u32 = 1
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x: u32 = 1
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = a + 1
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = a + 1
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  a + 1
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  a + 1
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  a = a + 1
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  a = a + 1
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  a += 2
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  a += 2
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = g(a, 2)
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = g(a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  g(a, 2)
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  g(a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = a.g(2)
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = a.g(2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let p = P(a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  P(a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let p = P(y: a, x: 2)
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let p = P(y: a, x: 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here p: P is 2) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  P(y: a, x: 2)
  return a
}
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  P(y: a, x: 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let t = (a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here t: (u32, i32) is 2) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  (a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = q.x
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  q.x
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  q.x = a
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = (a, 2).1
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = arr[1]
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  arr[1] = 3
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  arr[1 + 1] = 3
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = arr.len
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  arr.len
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = h().len
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  if a > 1 { a = 2 }
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = if a > 1 { 2 } else { a }
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = if a > 1 { (a, 2) } else { (3, a) }
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = a to u64
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = 5 as u64
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = -(a to i32)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = -5
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = kk + a
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  kk
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = (a: u32) + (1: u32)
  return a
}
```

```errors
'u32' is a type; a type can only be passed for a comptime parameter
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  return when a > 3
  return a
}
```

```errors
return needs a value: the function returns u32
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  assert a > 3
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  while a > 3 { a -= 1 }
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  for i in a { a += i }
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  loop { break when a > 3 }
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  defer g(a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u32, written out 2 times, is 2) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  defer g(a, 2)
  return when a > 5
  if a > 7 { return }
  return a
}
```

```errors
return needs a value: the function returns u32
return needs a value: the function returns u32
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let (m, n) = (a, 2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  (a, b) = (b, a)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let r = [a; 3]
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here r: [3]u32 is 3) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  q = P(a, a)
  arr = [a + 1; 4]
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here u32, written out 4 times, is 4) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let r = [a, 2, 3]
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has (here r: [3]u32 is 3) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x: u32 = 1
  let y: u32 = 2
  q = (x:, y:)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = sizeof(P)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = 1 < 2
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = a > 1 && b > 2
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = !(a > 1)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = min(a, b)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  func inner(k: u32) -> u32 => k + a
  let x = inner(2)
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49990]u8 = [0; 49990]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = 2:u8 + 3
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
def kk = 7
type P = (x: u32, y: u32)
func g(x: u32, y: u32) -> u32 => x + y
func h() -> [3]u8 => [1, 2, 3]
func f(a: u32, b: u32) -> u32 {
  let fill: [49986]u8 = [0; 49986]
  let q = P(1, 2)
  let arr: [4]u32 = [1, 2, 3, 4]
  let x = h()[0]
  return a
}
```

```errors
function 'f' needs more than 50000 registers, the most a wasm function has — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

## A type sees the defs below it

A type sees the defs declared below it as well as those above, also where a constant writes the type: the type of a global, a `sizeof` in a global's value or in a def's. The value of a global or of a def sees the defs above it alone.

```ents
global rows: [count]u32 = [1; 4]
global pair: ([count]u8, (on: bool)) = ([2; 3 + 1], (on: true))
global bytes: u32 = sizeof([count]u8)
def wide = sizeof([half * 2]u16)
def count = 4
def half = 3
export func f() -> u32 => rows[3] + pair.0[3] + bytes + wide
test "a type in a constant sees the defs below it" {
  assert f() == 1 + 2 + 4 + 12
}
```

```ents
global g: u32 = k
global h = [1:u32; k]
def j = k
def k = 4
```

```errors
unknown identifier 'k'
unknown identifier 'k'
unknown identifier 'k'
```

The def a type names sees the defs above it in turn, and no def sees itself through a type in its value.

```ents
global g: [k]u32 = [1; 4]
def k = j
def j = 4
```

```errors
unknown identifier 'j'
```

```ents
def k = sizeof([k]u8)
def a = sizeof([b]u8)
def b = sizeof([a]u8)
```

```errors
unknown identifier 'k'
unknown identifier 'a'
```

A global or a function declared below is seen there too, and is no constant.

```ents
global g: [n]u32 = [1; 4]
global n: u32 = 4
global h: u32 = sizeof([f()]u8)
func f() -> u32 => 1
```

```errors
array length must be a compile-time constant
array length must be a compile-time constant
```

The bound of a range is a number that a type is written with, as a length is, and all of this holds for it too.

```ents
global g: u32#count = 3
def most = 2:u32#(count - 1)
data cells: *[2]u8#count = [1, 3]
type Slot = u32#count
def count = 4
export func f(s: Slot) -> u32 => g + most + cells[1] + s
test "a bound sees the defs below it" { assert f(1) == 3 + 2 + 3 + 1 }
```

```ents
type A = u32#(f())
type B = u32#f
type C = u32#(4 / 0)
type D = (a: u32#(sizeof(D)))
global g: u32#n = 1
def m = 1:u32#(n + 1)
def k = 1:u32#k
global n: u32 = 4
func f() -> u32 => 1
func h(p: u32, q: u32#p) -> u32 => q
```

```errors
range bound must be a compile-time constant
range bound must be a compile-time constant
range bound divides by zero
sizeof: cannot compute size of dynamically sized type
range bound must be a compile-time constant
range bound must be a compile-time constant
unknown identifier 'k'
range bound must be a compile-time constant: 'p' is a parameter; to give it at compile time, write comptime p: u32
```

Where a part of the number is refused nothing more is said of it, as of any other value.

```ents
def tenth = 0.1
type Row = [(1.0:f32 * (tenth * 1.0) + 4.0:f32) to u32]u8
type Slot = u32#((1.0:f32 * (tenth * 1.0) + 4.0:f32) to u32)
```

```errors
cannot assign float(0.1) to f32: not exactly representable
cannot assign float(0.1) to f32: not exactly representable
```

What a def is refused for is said where it is declared, however it is named: `(n:, m: 1)` names it as `(n: n, m: 1)` does.

```ents
def n = !true
export func f() -> u8 {
  let p = (n:, m: 1:u8)
  let q = (n: n, m: 1:u8)
  return p.m + q.m
}
```

```errors
def value must be a compile-time constant
```

## The length of a global in a tuple of constants

The length of a global is a constant in a function, so a part picked of a tuple written out with one is a number, and what is computed with it is too: it is folded, and does not wrap. The released compiler computes it where the program runs (#884).

```ents known-bug=#884
global g = (1, (2, [1:u8, 2]))
export func f() -> u32 {
  let v = [10:u32, 20, 30, 40]
  return v[(g.1.1.len, 6).0 | 1]
}
test "element 3" { assert f() == 40 }
```

```ents known-bug=#884
global g = [1:u8, 2]
func f() -> u8 => (g.len, 8:u8).1 * 255
```

```errors
2040 does not fit u8: a constant does not wrap. To wrap, write 248:u8
```

## A choice whose branches all leave

An `if` whose branches all leave gives no value and never ends, so it stands wherever a value of any type is wanted. One that can end with no value is a `()`, which no place takes.

```ents
type P = (a: u32, b: u64)
global writes: u32 = 0
func one(x: u32) -> u32 {
  let v: u32 = (if x == 0 { return 1 } else { return 2 })
  return v
}
func two(x: u32) -> u32 {
  let v: P = (a: (if x == 0 { return 1 } else { if x == 1 { return 2 } else { unreachable } }), b: 2)
  return v.a
}
func three(x: u32) -> u32 {
  let total: u32 = 0
  while total < 3 {
    total += 1
    let v: f64 = (if x == total { break } else { continue })
    writes += 1
  }
  return total
}
test "nothing follows it" {
  assert one(0) == 1 && one(5) == 2
  assert two(0) == 1 && two(1) == 2
  assert three(2) == 2 && three(9) == 3 && writes == 0
}
```

```ents
func nothing() {}
func a(x: u32) -> u32 {
  let v: f64 = (if x == 0 { return 1 })
  return 1
}
func b(x: u32) -> u32 {
  let v: f64 = (if x == 0 { return 1 } else { nothing() })
  return 1
}
func c(x: u32) -> u32 => -(if x == 0 { return 1 } else { return 2 })
func d(x: u32) { for i in (if x == 0 { return } else { return }) {} }
```

```errors
cannot assign () to f64
cannot assign () to f64
'-' needs a number, not ()
cannot iterate over (): use a count, a slice, or a pointer to a fixed-size array
```

The place may be in memory, and what is written to it is then never written. A value whose type is asked for (an index, the bound of a range, an element, what `&` takes) has none here.

```ents
type P = (a: u32, b: u32)
data buf = mut [1:u8, 2, 3, 4]
data pts = mut [P(1, 2), P(3, 4)]
global s: []u8 = buf[..]
func a(x: u32) -> u32 { let v: []u8 = if x > 1 { return 1 } else { return 2 }  return v.len }
func b(x: u32) -> u32 { let v: *P = if x > 1 { return 1 } else { return 2 }  return v.a }
func c(x: u32) -> u32 { let v: [*]mut u8 = if x > 1 { return 1 } else { unreachable }  return v[0] }
func d(x: u32) -> u32 { pts[1] = if x > 1 { return 1 } else { return 2 }  return 3 }
func e(x: u32) -> u32 { pts[1].b = if x > 1 { return 1 } else { return 2 }  return 3 }
func f(x: u32) -> u32 { buf[1..3] = if x > 1 { return 1 } else { return 2 }  return 3 }
func g(x: u32) -> u32 { buf[1..3] = [if x > 1 { return 1 } else { return 2 }; 2]  return 3 }
func h(x: u32) -> u32 { s = if x > 1 { return 1 } else { return 2 }  return 3 }
func i(x: u32) -> u32 { let v: [4]u8 = if x > 1 { return 1 } else { return 2 }  return v[0] }
func j(x: u32) -> u32 { buf[1] += if x > 1 { return 1 } else { return 2 }  return 3 }
test "nothing is written" {
  assert a(0) == 2 && a(5) == 1 && b(0) == 2 && b(5) == 1 && c(5) == 1
  assert d(0) == 2 && e(5) == 1 && f(0) == 2 && g(5) == 1 && h(0) == 2 && i(5) == 1 && j(0) == 2
  assert pts[1].a == 3 && pts[1].b == 4 && buf[1] == 2 && buf[2] == 3 && s.len == 4
}
```

```ents
data buf = mut [1:u8, 2, 3, 4]
func j(x: u32) -> u32 { return buf[if x > 1 { return 1 } else { return 2 }] }
func k(x: u32) -> u32 { return buf[..if x > 1 { return 1 } else { return 2 }].len }
func l(x: u32) -> u32 { let v = &[if x > 1 { return 1 } else { return 2 }, 3:u8]  return 3 }
func m(x: u32) -> u32 { let v = &(if x > 1 { return 1 } else { return 2 }:u8)  return 3 }
```

```errors
an index must be an integer of at most 32 bits, not ()
a range bound must be an integer of at most 32 bits, not ()
elements have different types: () and u8 (cast one explicitly)
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

The statement `unreachable` leaves its branch as a `return` does. Another trap does not: the branch goes on to its end, which gives a value or a `()`. Where that end is itself an `if` that nothing comes out of, the trap stands in for the value of the branch it is in.

```ents
func a(c: bool) -> u32 { let y: u32 = if c { unreachable } else { return 5 }  return y }
func b(c: bool) -> u32 { let y: u32 = if c { unreachable } else { unreachable }  return y }
func d(c: bool) -> u32 { let y: u32 = if c { return 1 } else { if c { return 2 } else { unreachable } }  return y }
func e(c: bool) -> u32 { let y: u32 = if c { if c { unreachable } else { return 1 } } else { 5 }  return y }
func f(c: bool) -> u32 { let y: u32 = if c { if c { assert false } else { return 1 } } else { 5 }  return y }
func g(c: bool) -> u32 { let y: u32 = if c { assert false  if c { return 3 } else { return 5 } } else { 5 }  return y }
func h(c: bool) -> u32 => if c { 1 } else { unreachable }
test "the other branch" { assert e(false) == 5 && f(false) == 5 && g(false) == 5 && h(true) == 1 }
```

```ents
func u(x: u32) {}
func a(c: bool) -> u32 { let y: u32 = if c { assert false } else { assert false }  return y }
func b(c: bool) -> u32 { let y: u32 = if c { return 1 } else { if c { return 2 } else { assert false } }  return y }
func d(c: bool, x: u32) -> u32 { let y: u32 = if c { u(x / (0:u32)) } else { 5 }  return y }
func e(c: bool, x: u32) -> u32 { let y: u32 = if c { if c { u(x) assert false } } else { 5 }  return y }
func f(c: bool, x: u32) -> u32 { let y: u32 = if c { unreachable  u(x) } else { 5 }  return y }
func g(c: bool) -> u32 { let y: u32 = if c { do { assert false } } else { return 5 }  return y }
```

```errors
cannot assign () to u32
cannot assign () to u32
cannot assign () to u32
cannot assign () to u32
cannot assign () to u32
```

## A returned choice of literals

A choice of literals has one set of values for each part, and a function's results take it as a variable does: what does not fit is said of the choice.

```ents
func a(c: bool) -> (u32, f64) => if c { (1, 2) } else { (3, 4) }
func b(c: bool) -> (a: u32, b: f64) => if c { (b: 2, a: 1) } else { (a: 3, b: 4) }
func d(c: bool) -> (a: u32, b: u8) => if c { (1, 256) } else { (a: 3, b: 4) }
func e(c: bool) -> (a: u32, b: u8) => if c { (1, 256) } elif c { (1, 300) } else { (1, 4) }
func f(c: bool) -> (a: i32, b: (i32, f64)) { return if c { (1, (256, 1)) } elif c { (1, (256, 1)) } else { (1, (4, 4)) } }
func g(c: bool, d: bool) -> (u32, f64) => if c { if d { (3, 4) } else { return (1, 2.0) } } else { (3, 5) }
```

```errors
integer literal at f64: write the literals it is made of as floats
integer literal at f64: write the literals it is made of as floats
cannot assign int(256|4) to u8
cannot assign int(256|300|4) to u8
integer literal at f64: write the literals it is made of as floats
integer literal at f64: write the literals it is made of as floats
```

```ents
func a(c: bool) -> (a: u32, b: f64) => if c { (b: 2.5, a: 1) } else { (a: 3, b: 4.5) }
func b(c: bool) -> (a: u32, b: f64) => if c { (1, 2.5) } else { (a: 3, b: 4.5) }
test "by name, or in order" { assert a(true).a == 1 && a(false).b == 4.5 && b(true).b == 2.5 && b(false).a == 3 }
```

## A member wins, through a pointer too

A field of the struct a pointer points to is a field of the pointer, and so are the address and the length of what has elements: a call of one is a call of what it holds, which is no function, also where a function of the name would take the receiver. A call of any other value says what it calls.

```ents
type P = (a: u32, b: u32)
data z: *[!]u8 = "abc"
func a(p: *P, x: u32) -> u32 => p.b + x
func len(s: []u8) -> u32 => s.len
func ptr(s: []u8) -> u32 => s.len
func c(p: *P) -> u32 => p.a(1)
func d(q: *(p: *P)) -> u32 => q.p.a(1)
func e(s: []u8) -> u32 => s.len()
func f(s: [*]u8) -> u32 => s.ptr(1)
func g() -> u32 => z.ptr(1)
func h(p: *[4]u8) -> u32 => p.len()
func i(p: *[]u8) -> u32 => p.ptr()
func j(x: u32) -> u32 => a(&(1, 2), x)(x)
func k(p: *[4]u8, x: u32) -> u32 => p[0](x) + p.u8(nope)
func l(x: u32) -> u32 => 5(x) + (x)(x)
func m(x: (u32, u32)) -> u32 => x.0(1) + (1, 2)(3)
func n(x: u32) -> u32 => (nope)(x)
```

```errors
cannot call non-function type: u32 ('a' is a field here, and a field wins over the function 'a': write a(...))
cannot call non-function type: u32 ('a' is a field here, and a field wins over the function 'a': write a(...))
cannot call non-function type: u32 ('len' is a field here, and a field wins over the function 'len': write len(...))
cannot call non-function type: [*]u8 ('ptr' is a field here, and a field wins over the function 'ptr': write ptr(...))
cannot call non-function type: [*]u8 ('ptr' is a field here, and a field wins over the function 'ptr': write ptr(...))
cannot call non-function type: u32 ('len' is a field here, and a field wins over the function 'len': write len(...))
cannot call non-function type: [*]u8 ('ptr' is a field here, and a field wins over the function 'ptr': write ptr(...))
cannot call non-function type: u32
cannot call non-function type: u8
cannot call non-function type: *[4]u8
cannot call non-function type: int(5)
cannot call non-function type: u32
cannot call non-function type: u32
cannot call non-function type: (int(1), int(2))
unknown identifier 'nope'
```

## `()` is a value

`()` written as an expression is the one value of its type, the empty tuple, and takes no register (2.1).

```ents
global nil: () = ()
global again = ()
type P = (a: (), b: u32)
func nothing() => ()
func early(c: bool) { if c { return () } }
func takes(x: (), y: u32) -> u32 => y
func part() -> u32 { let x = ((), 1:u32)  let y = ()  let z = y  return x.1 }
func field(c: bool) -> u32 { let p: P = ((), 2)  let q = if c { () } else { () }  return p.b + P((), 3).b }
func many() { let a = [(), ()]  let b = [(); 3] }
test "it takes nothing" {
  nothing()
  early(true)
  assert takes((), 2) == 2 && part() == 1 && field(true) == 5 && sizeof(()) == 0
}
```

No operator takes it, it converts to nothing, and it is no value of another type.

```ents
func a(x: u32) -> u32 => x + ()
func b() -> bool => () == ()
func c(x: u32) -> bool => x == ()
func d() -> u32 => ()
func e() -> (u32, u32) => ()
func f(x: u32) { x = () }
func g() { let x = () as u32 }
func h() { let x = !() }
func i() { let x = ().len }
func j() { let x = ()[0] }
func k() { let (a, b) = () }
func l() { for i in () { } }
func m() { defer () }
func n(xs: *mut [3]u8) { xs[()] = 1 }
```

```errors
'+' cannot be applied to u32 and ()
'==' cannot be applied to () and ()
'==' cannot be applied to u32 and ()
cannot assign () to u32
cannot assign () to (u32, u32)
cannot assign () to u32
cannot cast () to u32
operand of '!' must be bool, not ()
no field 'len' on type ()
cannot index type () — indexing requires an array, slice, or pointer type
tuple has 0 fields, but pattern has 2
cannot iterate over (): use a count, a slice, or a pointer to a fixed-size array
defer takes a call: defer f(x)
an index must be an integer of at most 32 bits, not ()
```

The branches of an `if` agree with it as with any value.

```ents
func a(c: bool) -> u32 => if c { 1 } else { () }
func b(c: bool) { let x = if c { 1 } else { () } }
func c(c: bool, x: u32) -> u32 => if c { x } else { () }
```

```errors
branches have different types: () and int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: () and int(1): give the value its type, as in let v: T = ..., and each branch is checked against T
branches have different types: () and u32: give the value its type, as in let v: T = ..., and each branch is checked against T
```

It has no size, so it lies nowhere (9.6).

```ents
data d = [(), ()]
```

```errors
[2]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own
```

```ents
func f() { let x = &() }
```

```errors
[1]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own
```

## A def whose value is no number

A `def` is one number or bool (3.1). What is a tuple, an array, a string or an address has its own error, and a use of the name says nothing more.

```ents
type P = (x: u8, y: u8)
data t = "ab"
def a = (1, 2)
def b = ()
def c = [1, 2]
def d = "abc"
def e = [1:u8; 3]
def f = ("abc")
def g = &5
def h = t
def i = t as u32
def j = t[..]
def k = t[1]
def l = P(1, 2)
def m = c
func use() -> u32 => c
```

```errors
def cannot hold a tuple: a def is one number or bool — write a def for each part
def cannot hold a tuple: a def is one number or bool — write a def for each part
def cannot contain array/string literals — use 'data c = ...' instead
def cannot contain array/string literals — use 'data d = ...' instead
def cannot contain array/string literals — use 'data e = ...' instead
def cannot contain array/string literals — use 'data f = ...' instead
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
def value must be a compile-time constant
```

A wrong name in such a value is said first.

```ents
def a = (nope, 1)
def b = [1, nope]
```

```errors
unknown identifier 'nope'
def cannot hold a tuple: a def is one number or bool — write a def for each part
unknown identifier 'nope'
def cannot contain array/string literals — use 'data b = ...' instead
```

The value a type measures is found before its turn, and seen by what stands below the def all the same (3).

```ents
type R = [w]u8
def w = 2
def v = w + 1
data t = [w:u8, v]
global g: u32 = w
func f(p: *R) -> u8 => p[1]
test "seen below" { assert f(t) == 3 && g == 2 }
```

## What a loop is over leaves the loop

What a `for` is over is written inside the loop: `break` and `continue` in it leave the loop and go on with it (5.2).

```ents
data bytes = [1:u8, 2, 3, 4]
func slice(xs: []u8, skip: bool) -> (n: u32) { n = 0  for x in if skip { break } else { xs } { n += x } }
func array(xs: *[4]u8, skip: bool) -> (n: u32) { n = 0  for i, x in if skip { break } else { xs } { n += x * i } }
func ended(xs: *[!]u8, skip: bool) -> (n: u32) { n = 0  for x in if skip { break } else { xs } { n += x } }
func again(xs: []u8, k: u32) -> (n: u32) { n = 0  for x in if n < k { n += 1  continue } else { xs } { n += 1 } }
func both(xs: *[4]u8, k: u32) -> (n: u32) {
  n = 0
  for i, x in if n < k { n += 1  continue } elif k == 7 { break } else { xs } { n += x + i }
}
func inner(xs: *[4]u8, k: u32) -> (n: u32) {
  n = 0
  for x in if k > 3 { break } else { xs } { if x == 3 { continue }  n += x }
}
test "it leaves, or starts again" {
  assert slice(bytes, true) == 0 && slice(bytes, false) == 10
  assert array(bytes, true) == 0 && array(bytes, false) == 20
  assert ended("abc", true) == 0 && ended("\x01\x02", false) == 3
  assert again(bytes, 3) == 7 && again(bytes, 0) == 4
  assert both(bytes, 7) == 7 && both(bytes, 2) == 18
  assert inner(bytes, 4) == 0 && inner(bytes, 3) == 7
}
```

What is compared on the way out that breaks says nothing after the loop.

```ents
func after(xs: *[4]u8, k: u32) -> (n: u32) {
  n = 0
  let i = 2:u32
  for x in if k < 3 { i = 9  break } else { xs } { n += x }
  n += xs[i]
}
func inside(xs: *[4]u8, k: u32) -> (n: u32) {
  n = 0
  let i = 2:u32
  for x in if n < 3 { i = 9  n += 1  continue } else { xs } { n += xs[i] }
}
```

```errors
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

A constant in an array is said to be of the type it is written with, whatever number it is.

```ents
def twelve = 12:u32
func a() -> u32 { let v: [1](u32, bool) = [(1, 12:u32)]  return 1 }
func b() -> u32 { let v: [1](u32, bool) = [(1, twelve + 1)]  return 1 }
func c(comptime T: int) -> u32 { let v: [4](h: i32, lo: T) = [(-8:i32, lo: twelve); 4]  return 1 }
func d(x: u32#20) -> u32 { let v: [1](u32, bool) = [(1, x)]  return 1 }
func e() -> u32 { let v: [2](u32, bool) = [(1, 12:u32), (3, 14:u32)]  return 1 }
func f() -> u32 { let v: [1](u32, bool) = [(1, 3:u32 & 1)]  return 1 }
```

```errors
cannot assign u32 to bool
cannot assign u32 to bool
cannot assign u32 to T
cannot assign u32#20 to bool
cannot assign u32 to bool
cannot assign u32#2 to bool
```

<!-- spec:end -->

## A value of several registers that never arrives, and one after a trap

An `if` whose branches all leave stands where a struct, a tuple or an array of values goes too, whole or as a part. A member of an array literal is one of a set, so there it is refused, as it has no type. A trap ends the path it is on for each register of a variable.

```ents
type P = (a: u32, b: u32)
func f(x: u32) -> P {
  let p: P = if x > 1 { return P(1, 2) } else { return P(3, 4) }
  return p
}
```

```ents
type P = (a: u32, b: u32)
func f(x: u32) -> P {
  return if x > 1 { return P(1, 2) } else { return P(3, 4) }
}
```

```ents
func f(x: u32) -> (u32, u64) {
  return if x > 1 { return (1, 2) } else { return (3, 4) }
}
```

```ents
func f(x: u32) -> (q: u32, r: u64) {
  return if x > 1 { return (1, 2) } else { return (3, 4) }
}
```

```ents
type P = (a: u32, b: u32)
func f(x: u32) -> P {
  return P(1, if x > 1 { return P(1, 2) } else { return P(3, 4) })
}
```

```ents
func f(x: u32) -> [3]u32 {
  return [1, if x > 1 { return [1, 2, 3] } else { return [3, 4, 5] }, 2]
}
```

```errors
elements have different types: (), int(1) and int(2) (cast one explicitly)
```

```ents
func f(x: u32) -> u32 {
  let (a, b): (u32, u64) = if x > 1 { return 1 } else { return 2 }
  return a
}
```

```ents
type P = (a: u32, b: u32)
func f(x: u32) -> u32 {
  let p = P(1, 2)
  p.a = if x > 1 { return 1 } else { return 2 }
  p = if x > 1 { return 1 } else { return 2 }
  return p.a
}
```

```ents
func f(x: u32) -> u32 {
  let a: [2]u32 = [(if x > 1 { return 1 } else { return 2 }); 2]
  return a[0]
}
```

```ents
type P = (a: u32, b: u32)
func f(c: bool, x: u32) -> u32 {
  let p: P
  if c { p = P(1, 2) } elif x / (0:u32) > 1 { p.a = 1 }
  return p.a
}
```

```ents
type P = (a: u32, b: u32)
func f(c: bool, x: u32) -> u32 {
  let p = if c { P(1, x / (0:u32)) } else { P(2, 3) }
  return p.a
}
```

```ents
func f(c: bool, x: u32) -> (q: u32, r: u32) {
  q = 1
  if c { r = 2 } elif x % (0:u32) > 1 { q = 1 } else { return (1, 2) }
}
```

```ents
type P = (a: u32, b: u32)
func g(p: P) -> u32 => p.a
func f(x: u32) -> u32 {
  return g(if x > 1 { return 1 } else { return 2 })
}
```

```ents
inline func h(a: u32, b: u32) -> u32 { return a + b }
func f(x: u32) -> u32 {
  return h(x, if x > 1 { return 1 } else { return 2 })
}
```

```ents
type P = (a: u32, b: u32)
func f(x: u32) -> P {
  let p: P = if x > 1 { if x > 3 { return P(1, 2) } else { return P(5, 2) } } else { return P(3, 4) }
  return p
}
```

## A length that runs, beside a number computed from floats

The length of an array that a call gives is known, though the call runs. A step on it has to fit its type, and a shift count has to be below the width, also where the other number is computed from floats. It is no constant: a division by such a length of 0 does not count as a trap.

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => x << h().len
```

```errors
shift count 40 is not below the width of u32, 32 bits
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => x << (h().len - 9)
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => x << (h().len + ((1.0:f64 - 1.0:f64) to u32))
```

```errors
shift count 40 is not below the width of u32, 32 bits
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(c: bool, x: u32) -> u32 {
  let k: u32
  if c { k = 1 } elif x / z().len > 1 { k = 2 }
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(c: bool, x: u32) -> u32 {
  let k: u32
  if c { k = 1 } elif x / (z().len + ((1.0:f64 - 1.0:f64) to u32)) > 1 { k = 2 }
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(c: bool, x: u32) -> u32 {
  let k: u32
  if c { k = 1 } elif x / (h().len - 40) > 1 { k = 2 }
  return k
}
```

```errors
'k' may be unassigned here: assign it on every path before reading it
```

```ents
type P = (n: u32, m: u32)
func f(x: u32) -> P {
  let p = P(x, 1)
  p.n <<= ((30.0:f32 + 9.0:f32) to u32)
  return p
}
```

```errors
shift count 39 is not below the width of u32, 32 bits
```

```ents
func f(x: u32) -> u32 {
  let a = [1:u32, 2]
  return x << (a.len + 31)
}
```

```errors
shift count 33 is not below the width of u32, 32 bits
```

```ents
func f(x: i32) -> i32 => x << ((sizeof(u64) as i32) * 4)
```

```errors
shift count 32 is not below the width of i32, 32 bits
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => ((4294967295.0:f64 - 9.0:f64) to u32) + h().len
```

```errors
4294967326 does not fit u32: a constant does not wrap
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => h().len - ((50.0:f64 - 9.0:f64) to u32)
```

```errors
-1 does not fit u32: a constant does not wrap
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => h().len * ((50.0:f64 - 9.0:f64) to u32)
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => min(h().len, ((50.0:f64 - 9.0:f64) to u32))
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => h().len / ((1.0:f64 - 1.0:f64) to u32)
```

```ents
func h() -> [40]u32 { return [1; 40] }
func z() -> [0]u32 { return [1; 0] }
func f(x: u32) -> u32 => ((50.0:f64 - 9.0:f64) to u32) / z().len
```

## A mistake beside one

A literal one of whose parts is refused is held to its struct all the same, as a constructor is: how many parts it has, the name of each, and what each is given.

```ents
type P = (keep: u32, b: u32)
type Q = (at: *u8, all: []u8, b: u32)
func a(q: *mut P) { q.* = (a: 1, b: nope) }
func b() -> P => (keep: nope)
func c() -> P => (keep: nope, keep: 1)
func d() -> P => (keep: true, c: nope)
func e() -> (P, u32) => ((a: 1, b: nope), true)
func f(p: *u16) -> Q => (p, &[300], nope)
func g(p: P) {}
func h() { g((a: 1, b: nope)) }
func i() -> P => P(a: 1, b: nope)
```

```errors
unknown identifier 'nope'
field 'a' not found in P, whose fields are keep and b
unknown identifier 'nope'
P expects 2 fields, got 1: no value for b
unknown identifier 'nope'
P: field 'keep' is given twice
unknown identifier 'nope'
cannot assign bool to u32
field 'c' not found in P, whose fields are keep and b
unknown identifier 'nope'
field 'a' not found in P, whose fields are keep and b
cannot assign bool to u32
unknown identifier 'nope'
cannot assign *u16 to *u8
cannot assign int(300) to u8
unknown identifier 'nope'
argument 1: field 'a' not found in P, whose fields are keep and b
field 'a' not found in P, whose fields are keep and b
unknown identifier 'nope'
```

What is no index is none of anything, so it is said also where what is indexed is unknown:

```ents
func a(n: bool) -> u32 => nope[n]
func b(n: f32) { nope[n] = 1 }
func c(n: bool) { nope[n] += 1 }
func d(n: bool) -> u32 => nope[1..n].len
```

```errors
unknown identifier 'nope'
an index must be an integer of at most 32 bits, not bool
unknown identifier 'nope'
an index must be an integer of at most 32 bits, not f32
unknown identifier 'nope'
an index must be an integer of at most 32 bits, not bool
unknown identifier 'nope'
a range bound must be an integer of at most 32 bits, not bool
```
