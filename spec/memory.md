# Memory

Pointers, data and places in memory, with the errors they give. The page is one compile region: a module with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## Data

A `data` declaration lays a literal out in the data section, and its name is the address: a pointer to what is laid out. Data starts at address 8, each declaration at the next address its alignment allows, and bytes that are zero at the end of one are left out.

```ents
data a = [1:u8, 2, 3]
data b = [7:u32, 8]
data c = "hello"
data d = (1.5, 2:u8)
data e = 5
data f = mut [0:u8; 16]
data g = mut 9:u64
func ra() -> u8 => a[1]
func rb() -> u32 => b[1]
func rc() -> u8 => c[4]
func rd() -> f64 => d.0
func rd1() -> u8 => d.1
func re() -> i32 => e.*
func rf() -> u8 => f[15]
func rg() -> u64 => g.*
```

```ents
func ld(p: *i8, q: *u8, r: *i16, s: *u16, t: *i32, u: *u32, v: *i64, w: *u64, x: *f32, y: *f64, z: *bool) -> i32 {
  let a = p.*
  let b = q.*
  let c = r.*
  let d = s.*
  let e = t.*
  let f = u.*
  let g = v.*
  let h = w.*
  let i = x.*
  let j = y.*
  let k = z.*
  return a + c + e
}
```

```ents
func st(p: *mut i8, q: *mut u8, r: *mut i16, s: *mut u16, t: *mut i32, u: *mut u32, v: *mut i64, w: *mut u64, x: *mut f32, y: *mut f64, z: *mut bool, n: i32) {
  p.* = 1
  q.* = 2
  r.* = 3
  s.* = 4
  t.* = n
  u.* = 6
  v.* = 7
  w.* = 8
  x.* = 1.5
  y.* = 2.5
  z.* = true
}
```

```ents
func f(p: *u32) -> u32 => p as u32
func g(n: u32) -> *u32 => n as *u32
func h(p: *u32) -> *u8 => p as *u8
func i(p: *mut u32) -> *u32 => p
func j(n: i32) -> [*]u8 => n as [*]u8
```

```ents
func f(p: *[4]u32) -> u32 => p[2]
func g(p: *[4]u32) -> [4]u32 => p.*
func h(p: *mut [4]u32, v: u32) { p[3] = v }
func i(p: [*]u32, k: u32) -> u32 => p[k]
func j(p: [*]mut u64, k: u32, v: u64) { p[k] = v }
func l(p: *[4]u32) -> u32 => p.len
```

```ents
global p: *u32 = 16 as *u32
func f() -> u32 => p.*
func g(q: *u32) { p = q }
```

```ents
memory 2
func f() -> u32 => 1
```

```ents
func f(p: *u8) -> u8 => p.*
```

```ents
export memory
data a = "ab"
func f() -> *[2]u8 => a
```

## Data of a type

The type written on data is the name's: a pointer, a slice, or an array a zero ends. A string is its bytes, and a slice's length is known where the program is compiled.

```ents
data a: []u8 = "xyz"
data b = "pq"
data c: *[!]u8 = "tt"
data d: []u32 = [1, 2]
data e = [5:u16]
func f() -> []u8 => "in f"
func g() -> *[4]u8 => "in g"
func h() -> *[!]u8 => "in h"
func i() -> []u16 => &[1, 2]
func j() -> *[2]u16 => &[3, 4]
func x() -> u32 => (a.ptr as u32) + (b as u32) + (c as u32) + (d.len) + (e as u32)
```

```ents
type P = (x: u8, y: u32)
data a = [P(1, 2), P(3, 4)]
data b: *[2]P = [(1, 2), (3, 4)]
data c = mut P(5, 6)
data d = (7:u8, 8:u16, 9:u32, 10:u64, 1.5:f32, 2.5, true)
data e = [[1:u8, 2], [3, 4]]
data f = [true, false]
data g = -1:i16
data h = [-1:i8, -2]
data i = x"00ff10"
data j = 'a'
data k = ["ab", "cd"]
data l: *[2][]u8 = ["ab", "cde"]
data m = [a, b]
data n = (a, 5:u8)
func x() -> u32 => 1
```

```ents
data a = [1:u8, 2, 3]
func f(p: *[3]u8) -> u8 => p[0]
func g() -> u8 => f(a) + f(&[1, 2, 3]) + f("\x01\x02\x03")
func h(x: u8) -> u8 => f(&[x, 2, 3]) + f(&[x, 2, 3])
func k(x: u8) -> u8 {
  let t: u8 = 0
  for i in 3 { t += f(&[x, i as u8, 3]) }
  return t
}
func x() -> u32 => 1
```

## What data refuses

The value of data is a literal of constants, each of which fits its place.

```ents
data c: *u8 = mut 5
func f() -> u8 => c.*
```

```ents
func origin() -> u32 => 1
data a = origin()
func f() -> u32 => a.*
```

```errors
data value must be a literal (array, string, tuple, or scalar)
```

```ents
data a = [b]
data b = [1:u8]
```

```errors
unknown identifier 'b'
```

```ents
data s = mut "abc"
func f() { s[0] = 1 }
test "t" { f()
  assert s[0] == 1 }
```

```ents
data c = [mut 7, mut 7]
func f() -> i32 => c[0]
```

```ents
data e = []
```

```errors
cannot infer element type of empty array literal
```

```ents
data d = 5
data d = 6
```

```errors
'd' is already declared
```

```ents
data d = 5
func d() {}
```

```errors
'd' is already declared
```

```ents
data a @ 3 = [1:u32]
data b @ 0x200 = [1:u32, 2]
data c @ 0x204 = [5:u8]
data d @ 0xFFFFFFFE = [1:u32]
data z @ 0 = 7:u32
func g() -> u32 => a[0] + b[0] + c[0] + d[0] + z.*
```

```errors
cannot place a at 3: a u32 is aligned to 4 bytes
cannot place c at 516: it overlaps b, at 512 to 520
cannot place d at 4294967294: its 4 bytes do not fit in a 4 GiB memory
cannot place z at 0: address 0 is null, the none of a ?*T, and holds no data
```

```ents
data screen @ 0x10000 = mut [0:u8; 64]
data low: *mut u32 @ 4 = mut 7:u32
data words @ 0x200 = [1:u32, 2]
data other = [1:u32, 2]
data more = [9:u64; 3]
func f() -> u32 => (screen as u32) + (low as u32) + (words as u32) + (other as u32) + (more as u32)
```

```ents
func f(x: u32) -> u32 => x
data a @ f(1) = [1:u8]
```

```errors
data address must be a compile-time constant
```

```ents
def k = 16
data a @ k * 2 = (1:u8, 2:u32)
data b @ 33 = (1:u8, 2:u32)
data c @ -4 = [1:u8]
data e @ 1.5 = [1:u8]
```

```errors
data address must be an integer: it is float(1.5)
cannot place b at 33: a (u8, u32) is aligned to 4 bytes
cannot place c at -4: its 1 bytes do not fit in a 4 GiB memory
```

```ents
data a @ 8 = [1:u8, 2, 3, 4, 5, 6, 7, 8]
data b = [1:u8, 2, 3]
data c = [9:u8]
func f() -> u32 => (a as u32) + (b as u32) + (c as u32)
```

```ents
data a: *[2]u8 = [1, 2, 3]
```

```errors
cannot assign 3 elements to *[2]u8
```

```ents
data a: *[!]u8 = "hi"
data b: *[!]u8 = [1, 2]
data c: *mut [!]u8 = mut "hi"
func f() -> u32 => (a as u32) + (b as u32) + (c as u32)
```

```errors
*mut [!]u8 is no type: a terminated array is read-only, *[!]u8 (write a buffer, then end it with a zero)
```

```ents
data a = 5:u8
data b = (1:u8, 2.5, true)
data c = [(1:u8, 2:u16); 3]
data d = [[1:u8, 2], [3, 4]]
data e = -1
data f2 = 1.5
data g = 'a'
data h = true
func f() -> u32 => (a as u32) + (b as u32) + (c as u32) + (d as u32) + (e as u32) + (f2 as u32) + (g as u32) + (h as u32)
```

```ents
data a = [1:u8, 2]
data b = [a, a]
data c = (a, 5:u8)
data d = &a[1]
func f() -> u32 => (b as u32) + (c as u32) + (d as u32)
```

```errors
data value must be a literal (array, string, tuple, or scalar)
```

```ents
data a = [1:u8, 2]
data b = a
func f() -> u32 => (b as u32)
```

```errors
data value must be a literal (array, string, tuple, or scalar)
```

```ents
data a = mut [1:u8, 2]
data b: *[2]u8 = a
func f() -> u32 => (b as u32)
```

```errors
data value must be a literal (array, string, tuple, or scalar)
```

## The order of data

A literal is laid out when it meets the type of its place. One given no type is laid out where its function ends, after those that were, and the strings that met no type after it.

```ents
func f(s: []u8) -> u32 => s.len
func a() -> u32 {
  let s = "abc"
  let t: []u8 = "xyz"
  let u = f("mn")
  return s.len + t.len + "q".len + u
}
```

```ents
func a() -> (t: u32) {
  t = 0
  for x in "abc" { t += x }
  for x in "de" { t += x }
  let p = &[7:u8, 8]
  let q = "fg"
  let r: *[2]u8 = "hi"
  t += p[0] + q[0] + r[0] + "jk"[1]
}
```

```ents
func g(p: *[2]u8) -> u8 => p[0]
func a() -> u32 {
  let p = &[7:u8, 8]
  let q: *[2]u8 = &[1, 2]
  let r = &(3:u16, 4:u16)
  let s = "zz"
  let t: *[2]u8 = &[5, 6]
  return p[0] + q[0] + r.0 + s[0] + t[0] + g(&[9, 9]) + g("yy")
}
```

```ents
data d = "one"
data e: [2]u16 = [1, 2]
func a() -> u32 {
  let s = "two"
  let p = &[3:u32]
  return s[0] + d[0] + e[0] + p[0]
}
test "t" {
  let s = "six"
  let p = &[4:u32]
  let q: *[1]u8 = &[5]
  assert s[0] + p[0] + q[0] > 0
}
```

```errors
the type written on data is the name's, a pointer to what is laid out: write `*[2]u16`
```

## Loads

A value read through a pointer is a load for each of its registers, at the offset of the part in the type's layout. A narrow integer is loaded with its sign.

```ents
type Point = (x: i32, y: f64, z: u8)
func get(p: *Point) -> Point => p.*
func gx(p: *Point) -> i32 => p.x
func gy(p: *Point) -> f64 => p.y
func gz(p: *Point) -> u8 => p.z
func put(p: *mut Point, v: Point) { p.* = v }
func sx(p: *mut Point, v: i32) { p.x = v }
func sz(p: *mut Point, v: u8) { p.z = v }
func sy(p: *mut Point) { p.y += 1.0 }
func lit(p: *mut Point, a: i32) { p.* = (a, 2.0, 3) }
func cp(p: *mut Point, q: *Point) { p.* = q.* }
func f() -> i32 => 1
```

```ents
func f() -> u32 => (&5:u32).*
func g() -> *[3]u8 => "abc"
func h() -> *[3]u8 => "abc"
func i(x: i32) -> i32 => (&(x, 2)).1
func j() -> *[2]u8 => "bc"
func k() -> *i32 => &7
func l() -> *i32 => &7
func m(x: i32) -> *[2]i32 => &[x, 9]
func z() -> i32 => 1
```

```ents
data a = "abc"
data b = "bc"
data c = [1:u32, 2]
data d = mut [1:u32, 2]
data e = [2:u32]
data z: *[!]u8 = "zz"
data f = [0:u8; 100]
data g = [0:u16; 3]
data h = (1:u8, 2:u64)
data i = [0:u8; 3]
func x() -> u32 => (a as u32) + (b as u32) + (c as u32) + (d as u32) + (e as u32) + (z as u32) + (f as u32) + (g as u32) + (h as u32)+ (i as u32)
```

```ents
data a = mut [0:u8; 70000]
data b = [1:u8]
func x() -> u32 => (a as u32) + (b as u32)
```

```ents
type N = (v: u32, next: *N)
data a: *mut N = mut (1, 64 as *N)
func f(n: *N) -> u32 => n.next.v
func g(n: *N) -> *N => n.next
func x() -> u32 => 1
```

```ents
global s: *[3]u8 = "abc"
global t = &[1:u32, 2]
data q = "abc"
func f() -> *[2]u8 => "ab"
func x() -> u32 => (s as u32) + (t as u32) + (q as u32)
```

```ents
func f(p: *[3]u16) -> u32 => p[0] + p[1]
func g(p: *[3]i8) -> i64 => p[2]
func h(p: *i16) -> i64 => p.*
func i(p: *u32) -> u64 => p.*
func j(p: *mut u8, v: u64) { p.* = v as u8 }
func k(p: *mut u8, v: u32) { p.* = v as u8 }
func l(p: *mut i16, v: i8) { p.* = v }
func m(p: *mut u64, v: u8) { p.* = v }
func n(p: *mut i64, v: i8) { p.* = v }
func x() -> u32 => 1
```

```errors
v as u8 on a u64 drops its high 32 bits: write v to u8
```

## Stores

A value written through a pointer is a store for each register. An address that is more than a plain read is kept in a local, and so is a value of several registers that arrives in one piece.

```ents
type P = (x: i32, y: i32)
type R = (a: u8, p: P, items: [4]u16, q: [2]P)
func a(r: *R) -> u16 => r.items[2]
func b(r: *R, i: u32#4) -> u16 => r.items[i]
func c(r: *R) -> i32 => r.q[1].y
func d(r: *R, i: u32#2) -> i32 => r.q[i].y
func e(r: *R) -> [4]u16 => r.items
func f(r: *R) -> P => r.p
func g(r: *mut R, i: u32#4) { r.items[i] = 7 }
func h(r: *mut R) { r.items[3] = 7 }
func i(r: *mut R) -> *mut [4]u16 => &r.items
func j(r: *mut R) -> *mut i32 => &r.p.y
func k(r: *mut R, i: u32#2) -> *mut P => &r.q[i]
func l(r: *R) -> u32 => r.items.len
func m(r: *R) -> *P => &r.q[1]
func n(r: *mut R) { r.p = (1, 2) }
func o(r: *mut R, s: *R) { r.items = s.items }
func p(r: *mut R, s: *R) { r.q = s.q }
func z() -> i32 => 1
```

```ents
func a(p: [*]u32, n: u32) -> [*]u32 => p + n
func b(p: [*]u32) -> [*]u32 => p + 1
func c(p: [*]u64, n: i32) -> [*]u64 => p - n
func d(p: [*]u8, n: u32) -> [*]u8 => p + n
func e(p: [*]u32, q: [*]u32) -> bool => p < q
func f(p: *u32, q: *u32) -> bool => p == q
func g(p: [*]u16, n: u8) -> [*]u16 => p + n
func h(p: [*]u16, n: i8) -> u16 => p[n]
func i(p: [*]u16) -> u16 => p[-1]
func j(p: [*]u16, n: u16) -> u16 => p[n + 1]
func k(p: *[4]u16, n: u16#4) -> u16 => p[n]
func l(p: [*]u32) { p += 2 }
func m(p: [*]u8, n: u32) -> u8 => p[n]
func n(p: [*](u8, u16), n: u32) -> u16 => p[n].1
func z() -> i32 => 1
```

```ents
type P = (x: i32, y: i32)
func a(p: *mut [3]u8) { p.* = [1, 2, 3] }
func b(p: *mut [3]u8, v: [3]u8) { p.* = v }
func c(p: *mut [8]u8) { p.* = [0; 8] }
func d(p: *mut [20]u8) { p.* = [7; 20] }
func e(p: *mut [6]u32, q: *[6]u32) { p.* = q.* }
func f(p: *mut [2]u64, q: *[2]u64) { p.* = q.* }
func g(p: *mut P, q: *P) { p.* = q.* }
func h(p: *mut u64, q: *u64) { p.* = q.* }
func i(p: *mut (u8, u8, u8), q: *(u8, u8, u8)) { p.* = q.* }
func j(p: *mut P) { p.* = (0, 0) }
func k(p: *mut [3]P) { p.* = [(0, 0); 3] }
func l(p: *mut (u8, u16, u8)) { p.* = (1, 1, 1) }
func m(p: *mut [5]u8, q: *[5]u8) { p.* = q.* }
func n(p: *mut [7]u8, q: *[7]u8) { p.* = q.* }
func o(p: *mut [8]u8, q: *[8]u8) { p.* = q.* }
func q(p: *mut [2]f32, q: *[2]f32) { p.* = q.* }
func z() -> i32 => 1
```

## Stores of several registers

The address is computed once, before the value, and the stores follow in the order of the type.

```ents
type P = (x: i32, y: i32)
func mk() -> P => (1, 2)
func n() -> u32 => 3
func a(p: *mut P) { p.* = mk() }
func d(q: [*]mut P) { q[n()].y += 1 }
func e(q: [*]mut P) { q[n()] = (5, 6) }
func f(q: [*]mut P, v: P) { q[n()] = v }
func g(q: [*]mut P) { q[n()] = mk() }
func h(q: [*]mut P, i: u32) { q[i] = q[i + 1] }
func i(q: [*]mut P, i: u32) -> P => q[i]
func j(q: [*]mut P, i: u32) -> i32 => q[i].y
func k(q: [*]mut P) -> i32 => q[n()].x + q[2].y + q[0].y
func l(p: *mut P) { p.* = (p.y, p.x) }
func m(q: [*]mut P) -> P => q[n()]
func o(q: [*]mut u8) { q[n()] += 1 }
func p(q: [*]mut u8, i: u32) { q[i] += 1 }
func r(q: [*]mut u8, i: u32) { q[i + 1] += 1 }
func s(q: [*]mut P, i: u32) { q[i + 1] = (1, 2) }
func t(q: [*]mut P, i: u32, v: P) { q[i + 1] = v }
func u(q: [*]mut P, i: u32) { q[i + 1] = mk() }
func v(q: [*]mut [3]P, i: u32) { q[i + 1] = q[i] }
func w(q: [*]mut i64, i: u32, x: i32) { q[i + 1] = x }
func z() -> i32 => 1
```

```ents
global g: *mut (a: u32, b: u8) = 64 as *mut (a: u32, b: u8)
data d = mut [0:u32; 4]
data e = mut (1:u8, 2:u32)
func a() -> u32 => g.a + g.b
func b() { g.b = 1 }
func c() { d[1] = 5 }
func f() { e.1 = 5 }
func h() -> u32 => e.1 + d[3]
func i() { d[2] += 1 }
func j(k: u32#4) { d[k] += 1 }
func l() { e.* = (3, 4) }
func m() -> (u8, u32) => e.*
func o() -> *mut u32 => &e.1
func p() -> *mut u32 => &d[2]
func q() -> u32 => d.len
func r() -> [*]mut u32 => d
func s() -> *[4]u32 => d
func t(x: u32) -> u32 => (&x:u32).*
func z() -> i32 => 1
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

## Globals and data that are written

A global may hold an address. Data whose value follows `mut` is written through its name.

```ents
global g: *mut (a: u32, b: u8) = 64 as *mut (a: u32, b: u8)
data d = mut [0:u32; 4]
data e = mut (1:u8, 2:u32)
func a() -> u32 => g.a + g.b
func b() { g.b = 1 }
func c() { d[1] = 5 }
func f() { e.1 = 5 }
func h() -> u32 => e.1 + d[3]
func i() { d[2] += 1 }
func j(k: u32#4) { d[k] += 1 }
func l() { e.* = (3, 4) }
func m() -> (u8, u32) => e.*
func o() -> *mut u32 => &e.1
func p() -> *mut u32 => &d[2]
func q() -> u32 => d.len
func r() -> [*]mut u32 => d
func s() -> *[4]u32 => d
func z() -> i32 => 1
```

```ents
func c() -> *i64 => &5
func d() -> *f32 => &1.5
func e() -> *(u8, f64) => &(1, 2.5)
func f() -> *[2]u16 => &[1, 2]
func g(x: u16) -> *[2]u16 => &[x, 2]
func h(x: u16) -> *(a: u16, b: u8) => &(b: 2, a: x)
func i() -> *[3]u8 => &"abc"
func j() -> *bool => &true
func k() -> i32 => (&5).* + 1
func l() -> *i32 => &(1 + 2)
func z() -> i32 => 1
```

## Arrays in place

A fixed array that lies in memory is reached where it is: an element or a field of one is an offset from the address, and `&` gives that address.

```ents
type Q = (a: u8, q: [4]u16, z: (x: u8, y: u32))
type R = (h: [17]u8, q: [4]Q)
func f(r: *R) -> u16 => r.q[1].q[2]
func g(r: *R) -> *u16 => &r.q[1].q[2]
func h(r: *R) -> *u32 => &r.q[1].z.y
func i(r: *R) -> u32 => r.q[1].z.y
func j(r: *R, n: u32) -> *u32 => &(&r.q[1]).z.y
func k(r: *R) -> u32 => (&r.q[1].z).y
func l(r: *R) -> u32 => (&r.q[1].z).*.y
func m(r: *R) -> *Q => &r.q[0]
func n(r: *R) -> *u8 => &r.h[0]
func o(r: *R) -> *u8 => &r.q[0].a
func p(r: *R) -> *R => &r.*
func q(r: *Q) -> *u8 => &r.a
func s(r: *R) -> u32 => (&r.q)[1].z.y
func t(r: *R) -> u32 => r.*.q[1].z.y
```

## Elements written in place

An element of an array in a struct behind a pointer is stored where it lies. An index a constant or a ranged type proves needs no check.

```ents
func a(p: *u8) -> u32 => p as u32
func b(n: u32) -> *u8 => n as *u8
func c(p: *u8) -> *u32 => p as *u32
func d(p: [*]u8, n: u32) -> [*]u8 => p + n
func e(p: [*]u32, n: u32) -> [*]u32 => p - n
func f(p: [*]u32, q: [*]u32) -> bool => p < q
func g(p: *u32, q: *u32) -> bool => p == q
func h(p: *[4]u8) -> u32 => p.len
func i(p: [*]u32, n: u8) -> [*]u32 => p + n
func j(p: [*]u32) -> [*]u32 => p + 2
func k(p: [*]u32) -> [*]u32 => 2 + p
func l(p: *mut u8) -> *u8 => p
func m(p: *[4]u8) -> [*]u8 => p
func n(p: [*]u8) -> *u8 => p as *u8
func o(p: *u8) -> bool => p != 0 as *u8
```

```errors
'+' cannot be applied to int(2) and [*]u32: write the pointer first, p + n
cannot cast 0 to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
```

```ents
func f(p: *u8) -> *u8 { let q = &p
 return q.* }
```

```errors
'p' is already a pointer (*u8): drop the &
```

```ents
func f(p: *u8) { p.* = 1 }
```

```errors
cannot write through const pointer — use *mut for mutable access
```

```ents
func f(p: [*]u8) { p[1] = 1 }
```

```errors
cannot write through const pointer — use *mut for mutable access
```

```ents
func f(p: *[4]u8) -> u8 => p[4]
```

```errors
index 4 out of bounds for *[4]u8
```

```ents
func f(p: *(x: u8)) -> u8 => p.y
```

```errors
no field 'y' on type *(x: u8)
```

```ents
func f(p: u32) -> u8 => p.*
```

```errors
cannot dereference non-pointer type u32
```

```ents
func f(p: [*]u8) -> u8 => p.*
```

```errors
cannot use .* on [*]u8 - use [0] to access the first element
```

```ents
func f() -> *mut u8 => &5
```

```errors
a literal is constant, and a *mut u8 is writable: declare a cell, `data name: *mut u8 = mut 5`, and use its name, or allocate the memory (lib/stack.ents)
```

```ents
func f(p: *u8) -> *mut u8 => p
```

```errors
cannot assign *u8 to *mut u8
```

```ents
func f(p: *u8) -> *u16 => p
```

```errors
cannot assign *u8 to *u16
```

```ents
func f(p: *u8) -> u32 => p
```

```errors
cannot assign *u8 to u32
```

```ents
func f(p: *u8, q: *u16) -> bool => p == q
```

```errors
'==' cannot be applied to *u8 and *u16: pointers of two types compare as numbers, (p as u32) == (q as u32)
```

```ents
func f(p: *u8) -> *u8 => p + 1
```

```errors
'+' cannot be applied to *u8 and int(1): only a many-pointer moves (cast it, as [*]u8)
```

```ents
func f(p: *u8) -> u8 => p.*
```

```ents
func f() -> *u8 => &5
```

## Elements written in place, together

The same stores side by side in one module, with the locals each keeps.

```ents
type Q = (a: u8, q: [4]u16)
func f(r: *mut Q, v: u16) { r.q[2] = v }
func g(r: *mut Q, v: u16) { r.q[2] += v }
func h(r: [*]mut Q, i: u32, v: u16) { r[i].q[2] += v }
func mk() -> *mut Q => 16 as *mut Q
func nx() -> u32 => 1
func i(r: [*]mut Q, v: u16) { r[nx()].q[2] += v }
func j(r: [*]mut Q, v: u16) { r[nx()].q[2] = v }
func k(r: [*]mut Q, v: Q) { r[nx()] = v }
func l(r: *mut Q, s: *Q) { r.* = s.* }
func m(r: *mut Q, s: *Q) { r.q = s.q }
func n(r: *mut Q) { r.q = [1, 2, 3, 4] }
func o(r: *mut Q) { r.* = (1, [0; 4]) }
func p(r: [*]mut Q, s: *Q) { r[nx()] = s.* }
func q(r: [*]mut Q, s: [*]Q) { r[nx()].q = s[nx()].q }
func s(r: [*]mut Q, s: [*]Q) -> Q => s[nx()]
func t(r: [*]mut Q, s: [*]Q) -> u16 { let (a, q) = s[nx()]
 return q[1] }
func u(r: *mut u8) { r.* += 1 }
func v(r: *mut [4]u8) { r[1] += 1
 r.*[2] = 5
 r.* = [1; 4] }
func w(r: *mut [8]u8) { r.* = [0; 8] }
func x(r: *mut [9]u8) { r.* = [0; 9] }
func y(r: *mut [9]u8, s: *[9]u8) { r.* = s.* }
```

```ents
func a(p: *u8) -> u32 => p as u32
func b(n: u32) -> *u8 => n as *u8
func c(p: *u8) -> *u32 => p as *u32
func d(p: [*]u8, n: u32) -> [*]u8 => p + n
func e(p: [*]u32, n: u32) -> [*]u32 => p - n
func f(p: [*]u32, q: [*]u32) -> bool => p < q
func g(p: *u32, q: *u32) -> bool => p == q
func h(p: *[4]u8) -> u32 => p.len
func i(p: [*]u32, n: u8) -> [*]u32 => p + n
func j(p: [*]u32) -> [*]u32 => p + 2
func l(p: *mut u8) -> *u8 => p
func m(p: *[4]u8) -> [*]u8 => p
func n(p: [*]u8) -> *u8 => p as *u8
func o(p: *u8) -> bool => p != 8 as *u8
```

```ents
data a = [1:u8, 2, 3]
data b = mut 5:u32
global g = a
global h: *mut u32 = b
global s = "hi"
func f() -> u8 => g[1]
func k() -> *[2]u8 => s
func l() -> *i32 => &7
func m(x: i32) -> *(i32, i32) => &(x, 7)
func n(x: i32) -> *[3]i32 => &[x, 7, x]
data c = [mut 7, mut 7]
data d = [a, a]
data e: *[2][]u8 = ["ab", "abc"]
data t: *[!]u8 = "hey"
```

## A struct that holds an address

Data may hold the address of other data, laid out before it.

```ents
type Heap = (len: u32, items: [*]mut u32)

data cells = mut [0:u32; 4]
data heap: *mut Heap = mut (0, cells)

func clear_top(h: *Heap) { h.items[3] = 0 }    // h is read-only; h.items is not

test "mut belongs to one pointer" {
  cells[3] = 9
  clear_top(heap)
  assert cells[3] == 0
}
```

## Writing needs `*mut`

A write through a pointer that is not `mut` is refused, however the place is reached.

```ents
type Heap = (len: u32, items: [*]mut u32)
func a(h: *Heap) { h.items[3] = 0 }
```

```ents
type Heap = (len: u32, items: [*]mut u32)
func b(h: *mut Heap) { h.len = 0 }
```

```ents
func c(h: [*]mut u32) { h[3] = 0 }
```

```ents
type Heap = (len: u32, items: [*]mut u32)
func d(h: *Heap) { 
  let p = h.items
  p[3] = 0 }
```

```ents
type Heap = (len: u32, items: [*]mut u32)
func e(h: *Heap) -> u32 => h.items[3]
```

```ents
type Heap = (len: u32, items: [*]mut u32)
func e(h: *Heap) -> [*]mut u32 => h.items
```

```ents
type Heap = (len: u32, items: *mut u32)
func e(h: *Heap) -> u32 => h.items.*
```

## `&`

`&` of a place in memory is its address. A value in registers has none, and a literal after `&` is laid out in memory, as constant data where its parts are constants and stored where the `&` runs where they are not.

```ents
func a(x: [4]u8) -> *u8 => &x[1]
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(x: (a: u8, b: [2]u8)) -> *u8 => &x.a
```

```errors
'x.a' has no address: it is part of 'x', a variable held in registers
```

```ents
func a(x: (u8, u8)) -> *u8 => &x.1
```

```errors
'x.1' has no address: it is part of 'x', a variable held in registers
```

```ents
func f() -> u8 => 1
func a() -> *u8 => &f()
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(x: u8) -> *u8 => &(x + 1)
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(p: *[4]u8) -> *u8 => &p[1] as *u8
```

```errors
'p[1] as *u8' is already a pointer (*u8): drop the & (a cast binds tighter than &: for the address of p[1], write (&p[1]) as *u8)
```

```ents
func a(p: *u8) -> *u8 => &p
```

```errors
'p' is already a pointer (*u8): drop the &
```

```ents
func a(p: *[4]u8) -> **[4]u8 => &(p)
```

```errors
'(p)' is already a pointer (*[4]u8): drop the &
```

```ents
func f() -> *u8 => 16 as *u8
func a() -> **u8 => &f()
```

```errors
'f()' is already a pointer (*u8): drop the &
```

```ents
func a() -> *u32 => &(4096 as *u32)
```

```errors
'(4096 as *u32)' is already a pointer (*u32): drop the &
```

```ents
func a(p: *(a: u8, q: *u8)) -> **u8 => &p.q
```

```ents
func a(x: u8) -> *u8 => &x:u8
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
global g: u32 = 1
func a() -> *u32 => &g
```

```errors
'g' has no address: a variable is held in registers
```

```ents
func a(p: *[4]u8) { let c = p.*
  let q = &c }
```

```errors
'c' has no address: a variable is held in registers
```

```ents
func a() -> u8 => (&"abc")[1]
```

```ents
func a() -> *bool => &true
```

```ents
func a() -> *u8 => &'a'
```

```ents
type P = (x: u8, y: u8)
func a(v: u8) -> *P => &P(v, 2)
```

```ents
func a(v: u8) -> *u8 => &(v as u8)
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(v: bool) -> *u8 => &if v { 1 } else { 2 }
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
data d = [1:u8, 2]
func a() -> **[2]u8 => &d
```

```errors
'd' is already a pointer (*[2]u8): drop the &
```

```ents
data d = [1:u8, 2]
func a() { d = d }
```

```errors
cannot assign to 'd': it is not a variable
```

```ents
func a(p: *[4]u8) -> *[4]u8 => &p.*
```

```ents
func a(p: *(a: u8, b: (c: u16, d: u8))) -> *u8 => &p.b.d
```

```ents
func a() -> *i64 => &(1 << 40)
```

```ents
func a() -> *u8 => &-1
```

```errors
cannot assign int(-1) to u8
```

```ents
func a() -> u32 => &5 as u32
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

## A literal in memory with computed parts

The cell is laid out once, with zeros where a part is computed, and each such part is stored when the `&` runs.

```ents
type P = (a: u32, b: u32)
func a(n: u32) -> *[2]P => &[(1, n), (5, 6)]
func b(n: u32) -> *(P, u32) => &((1, n), 5)
func c(n: u32) -> *(a: [2]P, b: u32) => &(a: [(1, n), (2, 3)], b: 1)
func d(n: u32) -> *[2][2]u32 => &[[n, 1], [2, 3]]
func e(n: u32) -> *[2]P => &[P(1, n), P(5, 6)]
func f(n: u32) -> *[2](u32, P) => &[(7, (1, n)), (8, (5, 6))]
func g(n: u32) -> *[2](u8, u32) => &[(1, n), (5, 6)]
```

```ents
type City = (name: []u8, pop: u32)
data cities: *[3]City = [("Oslo", 3), City(pop: 2, name: "Rome"), ("Bern", 1)]
data more: *[2]City = [City("Lima", 1), ("Kiev", 2)]
data t: *(City, []u8, City) = (City("A1", 1), "B2", City("C3", 1))
func f() -> u32 {
  let xs: [2]City = [("Pisa", 3), City(pop: 2, name: "Nice")]
  return xs[0].name.len
}
```

## Literals given to a place in memory

A literal after `&` takes the type of the place it is given to, part by part.

```ents
func f(p: *[2]u32) -> u32 => p[0]
func g() -> u32 => f(&[(1, 2), 7])
```

```errors
cannot assign (int(1), int(2)) to u32
```

```ents
data a: *[2]u32 = [(1, 2), 7]
```

```errors
cannot assign (int(1), int(2)) to u32
```

```ents
data a: *[2]u8 = [300, 7]
```

```errors
cannot assign int(300) to u8
```

```ents
data a: *[3]u8 = [0; 2]
```

```errors
cannot assign 2 elements to *[3]u8
```

```ents
data a: *[3]u8 = "ab"
```

```errors
cannot assign a string of 2 bytes to *[3]u8
```

```ents
data a: *(u8, u8) = (1, 2, 3)
```

```errors
cannot assign (int(1), int(2), int(3)) to (u8, u8)
```

```ents
data a: *u8 = [1]
```

```errors
cannot assign [1]int(1) to u8
```

```ents
data a: *[2]u8 = 5
```

```errors
cannot assign int(5) to [2]u8
```

```ents
data a: *[2][2]u8 = [[1, 2], [3]]
```

```errors
cannot assign 1 element to [2]u8
```

## Casts of addresses

`as` makes a pointer of an integer of 32 bits and an integer of a pointer, and makes one pointer type of another. Nothing else is cast to or from an address.

```ents
func a(x: u8) -> *u8 => x as *u8
```

```ents
func a(x: u64) -> *u8 => x as *u8
```

```errors
x as *u8 on a u64 drops its high 32 bits: write x to *u8
```

```ents
func a(x: i32) -> *u8 => x as *u8
```

```ents
func a(x: *u8) -> u64 => x as u64
```

```ents
func a(x: *u8) -> u8 => x as u8
```

```ents
func a(x: *u8) -> i32 => x as i32
```

```ents
func a(x: *u8) -> u32 => x to u32
```

```ents
func a(x: *u8) -> f32 => x as f32
```

```errors
cannot cast *u8 to f32: an address is no float — cast through u32, (x as u32) to f32
```

```ents
func a(x: f32) -> *u8 => x as *u8
```

```errors
cannot cast f32 to *u8: an address is no float — cast through u32, (x to u32) as *u8
```

```ents
func a(x: *u8) -> bool => x as bool
```

```errors
cannot cast *u8 to bool: compare its address instead ((x as u32) != 0)
```

```ents
func a(x: bool) -> *u8 => x as *u8
```

```ents
func a(x: *u8) -> *u32 => x as *u32
```

```ents
func a(x: *u8) -> *mut u8 => x as *mut u8
```

```ents
func a(x: *u8) -> [*]u8 => x as [*]u8
```

```ents
func a(x: [*]u8) -> *[4]u8 => x as *[4]u8
```

```ents
func a(x: *[4]u8) -> *u8 => x as *u8
```

```ents
func a(x: u32#100) -> *u8 => x as *u8
```

```ents
func a(x: u32) -> *u8 => x to *u8
```

```ents
func a(x: *(a: u8, b: u8)) -> (a: u8, b: u8) => x as (a: u8, b: u8)
```

```errors
cannot cast *(a: u8, b: u8) to (a: u8, b: u8)
```

```ents
func a(x: (u32, u32)) -> *u8 => x as *u8
```

```errors
cannot cast (u32, u32) to *u8
```

```ents
func a() -> *u8 => 0 as *u8
```

```errors
cannot cast 0 to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
```

```ents
func a() -> *u8 => -1 as *u8
```

```ents
func a() -> *u8 => 5000000000 as *u8
```

```errors
5000000000 doesn't fit i32
```

```ents
func a() -> *u8 => 1.5 as *u8
```

```errors
cannot cast f64 to *u8: an address is no float — cast through u32, (1.5 to u32) as *u8
```

```ents
def base = 4096
func a() -> *u8 => base as *u8
```

```ents
func a(p: *u8) -> u32 => p as u32 + 1
```

```ents
func a(p: *[4]u8, i: u32) -> u8 => (p as [*]u8)[i]
```

```ents
func a(x: *u8) -> i64 => x as i64
```

```ents
func a(x: i64) -> *u8 => x as *u8
```

```errors
x as *u8 on an i64 drops its high 32 bits: write x to *u8
```

```ents
func a(x: u16) -> *u8 => x as *u8
```

```ents
func a(x: *u8) -> u16 => x as u16
```

```ents
func a(x: i8) -> *u8 => x as *u8
```

## An address as a number

A pointer cast to an integer is the number it is, zero-extended to 64 bits.

```ents
func address() -> u64 => max((1 as [*]u8) as u64, 0)
```

```ents
func a() -> u64 => (1 as [*]u8) as u64
func b() -> u8 => (1 as *u8) as u8
func c() -> bool => (8 as *u8) == (8 as *u8)
func d() -> u32 => (8 as *u8) as u32 + 1
func e() -> i64 => (8 as *u8) as i64
func f(x: u8) -> *u8 => x as *u8
func g(x: i8) -> *u8 => x as *u8
func h(x: bool) -> *u8 => x as *u8
func i(x: *u8) -> u8 => x as u8
func j(x: *u8) -> i8 => x as i8
func k(x: *u8) -> i64 => x as i64
func l(x: *u8) -> u16 => x to u16
func m(x: u64) -> *u8 => x to *u8
func n(x: i64) -> *u8 => x to *u8
func o(x: i16) -> *u8 => x to *u8
```

## Stores that read their place

The place is found before the value is computed, and the value is computed whole before any of it is stored: a struct stored from its own fields takes them as they were, and an array copied onto a place that overlaps it is the array as it was.

```ents
type P = (a: u32, b: u32)
data cell: *mut P = mut (1, 2)
func swap() { cell.* = (cell.b, cell.a) }
func sums() { cell.* = (cell.a + cell.b, cell.a - 1) }
test "a struct stored from its own fields, swapped" {
  cell.* = (cell.b, cell.a)
  assert cell.a == 2
  assert cell.b == 1
}
test "a struct stored from sums of its own fields" {
  cell.* = (10, 20)
  cell.* = (cell.a + cell.b, cell.a - 1)
  assert cell.a == 30
  assert cell.b == 9
}
```

```ents
data xs: *mut [4]u32 = mut [1, 2, 3, 4]
func up(p: *mut [2]u32, q: *[2]u32) { p.* = q.* }
func up3(p: *mut [3]u32, q: *[3]u32) { p.* = q.* }
test "an array copied onto an overlapping place" {
  let p: *mut [2]u32 = &xs[1]
  let q: *[2]u32 = &xs[0]
  p.* = q.*
  assert xs[0] == 1
  assert xs[1] == 1
  assert xs[2] == 2
  assert xs[3] == 4
}
```

```errors
cannot assign *mut u32 to *mut [2]u32
cannot assign *mut u32 to *[2]u32
```

```ents
data xs: *mut [4]u32 = mut [1, 2, 3, 4]
test "an array copied down onto an overlapping place" {
  let p: *mut [3]u32 = &xs[0]
  let q: *[3]u32 = &xs[1]
  p.* = q.*
  assert xs[0] == 2
  assert xs[1] == 3
  assert xs[2] == 4
  assert xs[3] == 4
}
```

```errors
cannot assign *mut u32 to *mut [3]u32
cannot assign *mut u32 to *[3]u32
```

```ents
type P = (a: u32, b: u32)
data cells: *mut [2]P = mut [(1, 2), (3, 4)]
global at: u32 = 0
func next() -> u32 {
  at += 1
  return at
}
func store() { cells[0] = (next(), next()) }
test "a store whose value calls what moves the index" {
  cells[1].a = 100
  cells[0] = (next(), next())
  assert cells[0].a == 1
  assert cells[0].b == 2
}
```

```ents
type P = (a: u32, b: u32)
data one: *mut P = mut (1, 2)
data two: *mut P = mut (3, 4)
global g: *mut P = one
func flip() -> u32 {
  g = two
  return 9
}
test "a store through a pointer in a global that the value changes" {
  g.* = (flip(), 7)
  assert one.a == 9 || two.a == 9
  assert one.a + one.b + two.a + two.b == 1 + 2 + 3 + 4 - 1 - 2 + 9 + 7 || one.a + one.b + two.a + two.b == 1 + 2 + 9 + 7
}
```

```ents
type P = (a: u32, b: u32)
data one: *mut P = mut (1, 2)
data two: *mut P = mut (3, 4)
global g: *mut P = one
func flip() -> u32 {
  g = two
  return 9
}
func where() -> u32 {
  g.* = (flip(), 7)
  return one.a * 1000 + one.b * 100 + two.a * 10 + two.b
}
test "which place a store through a global writes" {
  assert where() == 9734 || where() == 1297
}
```

```ents
type P = (a: u32, b: u32)
data one: *mut P = mut (1, 2)
data two: *mut P = mut (3, 4)
global g: *mut P = one
func flip() -> u32 {
  g = two
  return 9
}
func sum() -> u32 => g.a + flip() + g.a
func pair() -> (u32, u32) => (g.b, flip() + g.b)
test "a load before and after a call that moves the pointer" {
  assert sum() == 1 + 9 + 3
  g = one
  let (x, y) = pair()
  assert x == 2
  assert y == 13
}
```

```ents
data xs: *mut [4]u32 = mut [1, 2, 3, 4]
func pick(c: u32) -> (u32, u32) => if c == 0 { (xs[0], xs[1]) } elif c == 1 { (xs[2], xs[3]) } else { (xs[3], xs[0]) }
test "an if chain of several registers read of memory" {
  let (a, b) = pick(0)
  assert a == 1 && b == 2
  let (c, d) = pick(1)
  assert c == 3 && d == 4
  let (e, f) = pick(2)
  assert e == 4 && f == 1
}
```

```ents
type P = (a: u32, b: u32)
data cell: *mut P = mut (1, 2)
func put(c: u32) {
  cell.* = if c == 0 { (cell.b, cell.a) } elif c == 1 { (cell.a + 1, cell.b + 1) } else { (0, 0) }
}
test "an if chain stored onto the place it reads" {
  put(0)
  assert cell.a == 2 && cell.b == 1
  put(1)
  assert cell.a == 3 && cell.b == 2
  put(2)
  assert cell.a == 0 && cell.b == 0
}
```

```ents
data bytes: *mut [8]u8 = mut [1, 2, 3, 4, 5, 6, 7, 8]
func span(c: u32) -> []u8 => if c == 0 { bytes[0..2] } elif c == 1 { bytes[2..5] } else { bytes[5..] }
test "an if chain of slices" {
  assert span(0).len == 2 && (span(0)[0] ?? 0) == 1
  assert span(1).len == 3 && (span(1)[0] ?? 0) == 3
  assert span(2).len == 3 && (span(2)[2] ?? 0) == 8
}
```

```ents
data xs: *mut [4]u32 = mut [1, 2, 3, 4]
func add(p: *mut u32) { p.* += bump(p) }
func add_global() { xs[0] += bump(&xs[0]) }
test "a compound assignment whose value writes the place" {
  let p: *mut u32 = &xs[0]
  p.* += bump(p)
  assert xs[0] == 1 + 5 || xs[0] == 10 + 5
}
func bump(p: *mut u32) -> u32 {
  p.* = 10
  return 5
}
```

```ents
data xs: *mut [4]u32 = mut [1, 2, 3, 4]
global i: u32#4 = 0
func step() -> u32 {
  i = 2
  return 7
}
test "a store to an element whose index the value changes" {
  xs[i] = step()
  assert xs[0] == 7 || xs[2] == 7
  assert xs[0] + xs[2] == 7 + 3 || xs[0] + xs[2] == 1 + 7
}
func which() -> u32 {
  i = 0
  xs[0] = 1
  xs[2] = 3
  xs[i] = step()
  return xs[0] * 10 + xs[2]
}
test "which element" {
  assert which() == 73 || which() == 17
}
```

## Stores that read their place, run

The same rules as tests that run.

```ents
type P = (a: u32, b: u32)
data cell: *mut P = mut (1, 2)
test "a struct stored from its own fields" {
  cell.* = (cell.b, cell.a)
  assert cell.a == 2
  assert cell.b == 1
  cell.* = (cell.a + cell.b, cell.a - 1)
  assert cell.a == 3
  assert cell.b == 1
}
```

```ents
data xs: *mut [4]u32 = mut [1, 2, 3, 4]
test "arrays copied onto overlapping places" {
  let p = (&xs[1]) as *mut [2]u32
  let q = (&xs[0]) as *[2]u32
  p.* = q.*
  assert xs[0] == 1 && xs[1] == 1 && xs[2] == 2 && xs[3] == 4
  let r = (&xs[0]) as *mut [3]u32
  let s = (&xs[1]) as *[3]u32
  r.* = s.*
  assert xs[0] == 1 && xs[1] == 2 && xs[2] == 4 && xs[3] == 4
}
```

```ents
type P = (a: u32, b: u32)
data one: *mut P = mut (1, 2)
data two: *mut P = mut (3, 4)
global g: *mut P = one
func flip() -> u32 {
  g = two
  return 9
}
test "a store through a global the value moves" {
  g.* = (flip(), 7)
  assert one.a == 9 && one.b == 7 && two.a == 3 && two.b == 4
}
test "loads around a call that moves the pointer" {
  g = one
  one.* = (1, 2)
  let t = g.a + flip() + g.a
  assert t == 1 + 9 + 3
  g = one
  let (x, y) = (g.b, flip() + g.b)
  assert x == 2 && y == 13
}
```

```ents
data xs: *mut [4]u32 = mut [1, 2, 3, 4]
global i: u32#4 = 0
func step() -> u32 {
  i = 2
  return 7
}
func bump(p: *mut u32) -> u32 {
  p.* = 10
  return 5
}
test "the place is found before the value is computed" {
  xs[i] = step()
  assert xs[0] == 7 && xs[2] == 3
  let p: *mut u32 = &xs[1]
  p.* += bump(p)
  assert xs[1] == 7
  xs[3] += bump(&xs[3])
  assert xs[3] == 9
}
```

```ents
type P = (a: u32, b: u32)
data cell: *mut P = mut (1, 2)
func put(c: u32) {
  cell.* = if c == 0 { (cell.b, cell.a) } elif c == 1 { (cell.a + 1, cell.b + 1) } else { (0, 0) }
}
data bytes: *mut [8]u8 = mut [1, 2, 3, 4, 5, 6, 7, 8]
func span(c: u32) -> []u8 => if c == 0 { bytes[0..2] } elif c == 1 { bytes[2..5] } else { bytes[5..] }
test "if chains of several registers, stored and returned" {
  put(0)
  assert cell.a == 2 && cell.b == 1
  put(1)
  assert cell.a == 3 && cell.b == 2
  put(2)
  assert cell.a == 0 && cell.b == 0
  assert span(0).len == 2 && (span(0)[0] ?? 0) == 1
  assert span(1).len == 3 && (span(1)[0] ?? 0) == 3
  assert span(2).len == 3 && (span(2)[2] ?? 0) == 8
  let s = span(1)
  let t = 0:u32
  for x in s { t += x }
  assert t == 12
}
```

```ents
data bytes: *mut [8]u8 = mut [1, 2, 3, 4, 5, 6, 7, 8]
global s: []u8 = bytes
test "a loop over a global slice the body replaces" {
  let t = 0:u32
  for x in s {
    t += x
    s = "ab"
  }
  assert t == 36
  assert s.len == 2
  s = bytes
  let u = 0:u32
  for i, x in s {
    u += x + i
    s = "ab"
  }
  assert u == 36 + 28
  s = bytes
  let v = 0:u32
  for &x in s {
    v += x.*
    s = "ab"
  }
  assert v == 36
}
```

```ents
func sum3(p: *[3]u32) -> u32 => p[0] + p[1] + p[2]
func twice(x: u32) -> u32 {
  let cell = &[x, x * 2, x * 3]
  let inner = &[cell[2], cell[1], cell[0]]
  return sum3(cell) * 100 + inner[0]
}
test "a literal in memory with computed parts, called twice" {
  assert twice(1) == 603
  assert twice(5) == 3015
  assert twice(1) == 603
}
```

```ents
type N = (v: u32, next: *N)
data nodes: *mut [3]N = mut [(1, 64 as *N), (2, 64 as *N), (3, 64 as *N)]
func walk(n: *N, steps: u32) -> (t: u32) {
  t = 0
  let at = n
  for _ in steps {
    t = t * 10 + at.v
    at = at.next
  }
}
test "a list in memory" {
  nodes[0].next = &nodes[1]
  nodes[1].next = &nodes[2]
  nodes[2].next = &nodes[2]
  assert walk(&nodes[0], 4) == 1233
}
```

```ents
data xs: *mut [6]u16 = mut [1, 2, 3, 4, 5, 6]
test "loops with break, continue and a nested loop over memory" {
  let t = 0:u32
  for i, x in xs {
    continue when x == 2
    break when i == 4
    let rest: []mut u16 = xs[i..]
    for y in rest {
      t += y
      break when y == 5
    }
  }
  assert t == (1 + 2 + 3 + 4 + 5) + (3 + 4 + 5) + (4 + 5)
  for &x in xs { x.* *= 2 }
  assert xs[5] == 12 && xs[0] == 2
}
```

```ents
type V = (x: f32, y: f64, n: i8, wide: u64)
data vs: *mut [3]V = mut [(1.5, 2.5, -1, 1), (0.0, 0.0, 0, 0), (0.0, 0.0, 0, 0)]
test "every scalar type through a copy between places" {
  vs[1] = vs[0]
  vs[2] = (vs[1].x * 2.0, vs[1].y - 0.5, vs[1].n - 100, vs[1].wide << 40)
  assert vs[2].x == 3.0 && vs[2].y == 2.0 && vs[2].n == -101 && vs[2].wide == 1099511627776
  let copy = vs[2]
  vs[2].n = 5
  assert copy.n == -101 && vs[2].n == 5
}
```

## Lengths

The `.len` of a `*[N]T` is the number its type gives, a `u32` constant where nothing has to run for it: of a variable, of `data`, of a string. It sizes a type and bounds an index. A `def` that reads the length of a literal is the number, and the literal is not laid out for it.

```ents
def n = "abc".len
func f() -> u32 {
  let a: [n]u8 = [1, 2, 3]
  return a[0] + n
}
```

```ents
data t = [1:u8, 2, 3]
func f() -> u32 {
  let a: [t.len]u8 = [1, 2, 3]
  return a[2] + t.len
}
```

```ents
func f(p: *[4]u8) -> u8 => p[p.len - 1]
```

```ents
func f(p: *[4]u8) -> u8 => p[p.len]
```

```errors
index 4 out of bounds for *[4]u8
```

```ents
func f(p: *[4]u8) -> []u8 => p[1..p.len - 1]
```

```ents
func f(p: *[4]u8) -> u32 => p.len * 2 + 1
```

```ents
func f(p: *[4]u8) -> u32 {
  let a: [p.len]u8 = [1, 2, 3, 4]
  return a[3]
}
```

```ents
data t = [1:u8, 2, 3]
func f() -> u8 => t[t.len - 1]
```

```ents
global g: u32 = "abcd".len * 2
func f() -> u32 => g
```

```ents
data t = [1:u8, 2, 3]
func f() -> u32 {
  let a = [7:u8; t.len]
  return a.len
}
```

```ents
func f() -> f64 => 1.5:f32
global g: f64 = 2.5:f32
func h() -> f64 => g
```

```ents
func f() -> u32 => "abc".len
```

```ents
data t = [1:u8, 2, 3]
func f() -> u32 => t.len
```

```ents
func f() -> u32 => (&[1:u8, 2]).len
```

```ents
func g() -> *[4]u8 => "abcd"
func f() -> u32 => g().len + 1
```

```ents
func f(p: *[4]u8) -> u32 => p.*.len + 1
```

```ents
type P = (xs: [4]u8, n: u8)
func f(p: *P) -> u32 {
  let a: [p.xs.len]u8 = [1, 2, 3, 4]
  return a[0]
}
```

```errors
array length must be a compile-time constant
```

```ents
func f(p: *[4]u8) -> u32 {
  let a: [p.*.len]u8 = [1, 2, 3, 4]
  return a[0]
}
```

```errors
array length must be a compile-time constant
```

```ents
func f(s: []u8) -> u32 => "abc".ptr[0] + s.len
```

```ents
data t = [1:u8, 2, 3]
def n = t.len
global g: u32 = n + 1
func f() -> u32 => g
```

```ents
func f(x: u32) -> u32 => x + "abc".len
```

```ents
func f() -> u32 {
  let n = "abc".len
  return n
}
```

```ents
func f() -> u32 => "abc".len + 1
```

```ents
func f(x: u32) -> u32 => x + (&[1:u8, 2]).len
```

```ents
def n = "abc".len
func f() -> u32 => n
```

```ents
def n = "abc".len + 1
func f(x: u32) -> u32 => x * n
```

```ents
func f(x: u32) -> u32 => x * ("abc".len + 1)
```

```ents
func f(x: u32) -> u32 => min(x, "abc".len)
```

```ents
func g(x: u32) -> u32 => x
func f() -> u32 => g("abc".len)
```

```ents
func f(x: u32) -> bool => x < "abc".len
```

```ents
global g: u32 = "abc".len
func f() -> u32 => g
```

## Data past the limits

A literal that alone is more than a program's data can be says so where it is written, each one that is. All of the data together is measured where it is laid out, from address 8, and the literal that takes it over says so.

```ents
data ones = [1:u8; 4000000000]
data rows: *[60000][70000]u8 = [[1; 70000]; 60000]
data zeros = mut [0:u8; 4000000000]     // no bytes in the module
```

```errors
the module would hold at least 4000000000 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
the module would hold at least 4200000000 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
```

```ents
data a = [1:u8; 1073741825]
func f() -> u8 => a[0]
```

```errors
the module would hold at least 1073741825 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
```

```ents
func f() -> *[1073741825]u8 => &[1:u8; 1073741825]
```

```errors
the module would hold at least 1073741825 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
```

```ents
data big: *(a: [4000000000]u8, b: u8) = ([1; 4000000000], 2)
data big2: *mut (a: [4000000000]u8, b: u8) = mut ([0; 4000000000], 0)
```

```errors
the module would hold at least 4000000001 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
```

```ents
data a: []u8 = [1; 1073741825]
data b: *[!]u8 = "abc"
data c: []u16 = mut [0; 2147483648]
```

```errors
the module would hold at least 1073741825 bytes of data, more than the 1073741824 (1 GiB) a wasm module can be
```

```ents
data c: *mut [2147483648]u16 = mut [0; 2147483648]
```

```errors
array [2147483648]u16 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
```

```ents
data c = mut [0:u16; 2147483648]
```

```errors
array [2147483648]u16 is too large: 4294967296 bytes, more than the 4294967295 a 32-bit memory addresses
```

## Copies and fills, by size

A value copied from one place in memory to another is loads and stores up to five parts, and one `memory.copy` from six on. A literal that is one byte over and over is stores of that byte, or one `memory.fill`.

```ents
func c1(p: *mut [1]u8, q: *[1]u8) { p.* = q.* }
func c2(p: *mut [2]u8, q: *[2]u8) { p.* = q.* }
func c3(p: *mut [3]u8, q: *[3]u8) { p.* = q.* }
func c4(p: *mut [4]u8, q: *[4]u8) { p.* = q.* }
func c5(p: *mut [5]u8, q: *[5]u8) { p.* = q.* }
func c7(p: *mut [7]u8, q: *[7]u8) { p.* = q.* }
func c8(p: *mut [8]u8, q: *[8]u8) { p.* = q.* }
func c9(p: *mut [9]u8, q: *[9]u8) { p.* = q.* }
func c15(p: *mut [15]u8, q: *[15]u8) { p.* = q.* }
func c16(p: *mut [16]u8, q: *[16]u8) { p.* = q.* }
func c17(p: *mut [17]u8, q: *[17]u8) { p.* = q.* }
func c31(p: *mut [31]u8, q: *[31]u8) { p.* = q.* }
func c32(p: *mut [32]u8, q: *[32]u8) { p.* = q.* }
func c33(p: *mut [33]u8, q: *[33]u8) { p.* = q.* }
func c64(p: *mut [64]u8, q: *[64]u8) { p.* = q.* }
func c65(p: *mut [65]u8, q: *[65]u8) { p.* = q.* }
```

```ents
func c1(p: *mut [1]u16, q: *[1]u16) { p.* = q.* }
func c2(p: *mut [2]u16, q: *[2]u16) { p.* = q.* }
func c3(p: *mut [3]u16, q: *[3]u16) { p.* = q.* }
func c4(p: *mut [4]u16, q: *[4]u16) { p.* = q.* }
func c5(p: *mut [5]u16, q: *[5]u16) { p.* = q.* }
func c7(p: *mut [7]u16, q: *[7]u16) { p.* = q.* }
func c8(p: *mut [8]u16, q: *[8]u16) { p.* = q.* }
func c9(p: *mut [9]u16, q: *[9]u16) { p.* = q.* }
func c15(p: *mut [15]u16, q: *[15]u16) { p.* = q.* }
func c16(p: *mut [16]u16, q: *[16]u16) { p.* = q.* }
func c17(p: *mut [17]u16, q: *[17]u16) { p.* = q.* }
func c31(p: *mut [31]u16, q: *[31]u16) { p.* = q.* }
func c32(p: *mut [32]u16, q: *[32]u16) { p.* = q.* }
func c33(p: *mut [33]u16, q: *[33]u16) { p.* = q.* }
func c64(p: *mut [64]u16, q: *[64]u16) { p.* = q.* }
func c65(p: *mut [65]u16, q: *[65]u16) { p.* = q.* }
```

```ents
func c1(p: *mut [1]u32, q: *[1]u32) { p.* = q.* }
func c2(p: *mut [2]u32, q: *[2]u32) { p.* = q.* }
func c3(p: *mut [3]u32, q: *[3]u32) { p.* = q.* }
func c4(p: *mut [4]u32, q: *[4]u32) { p.* = q.* }
func c5(p: *mut [5]u32, q: *[5]u32) { p.* = q.* }
func c7(p: *mut [7]u32, q: *[7]u32) { p.* = q.* }
func c8(p: *mut [8]u32, q: *[8]u32) { p.* = q.* }
func c9(p: *mut [9]u32, q: *[9]u32) { p.* = q.* }
func c15(p: *mut [15]u32, q: *[15]u32) { p.* = q.* }
func c16(p: *mut [16]u32, q: *[16]u32) { p.* = q.* }
func c17(p: *mut [17]u32, q: *[17]u32) { p.* = q.* }
func c31(p: *mut [31]u32, q: *[31]u32) { p.* = q.* }
func c32(p: *mut [32]u32, q: *[32]u32) { p.* = q.* }
func c33(p: *mut [33]u32, q: *[33]u32) { p.* = q.* }
func c64(p: *mut [64]u32, q: *[64]u32) { p.* = q.* }
func c65(p: *mut [65]u32, q: *[65]u32) { p.* = q.* }
```

```ents
func c1(p: *mut [1]u64, q: *[1]u64) { p.* = q.* }
func c2(p: *mut [2]u64, q: *[2]u64) { p.* = q.* }
func c3(p: *mut [3]u64, q: *[3]u64) { p.* = q.* }
func c4(p: *mut [4]u64, q: *[4]u64) { p.* = q.* }
func c5(p: *mut [5]u64, q: *[5]u64) { p.* = q.* }
func c7(p: *mut [7]u64, q: *[7]u64) { p.* = q.* }
func c8(p: *mut [8]u64, q: *[8]u64) { p.* = q.* }
func c9(p: *mut [9]u64, q: *[9]u64) { p.* = q.* }
func c15(p: *mut [15]u64, q: *[15]u64) { p.* = q.* }
func c16(p: *mut [16]u64, q: *[16]u64) { p.* = q.* }
func c17(p: *mut [17]u64, q: *[17]u64) { p.* = q.* }
func c31(p: *mut [31]u64, q: *[31]u64) { p.* = q.* }
func c32(p: *mut [32]u64, q: *[32]u64) { p.* = q.* }
func c33(p: *mut [33]u64, q: *[33]u64) { p.* = q.* }
func c64(p: *mut [64]u64, q: *[64]u64) { p.* = q.* }
func c65(p: *mut [65]u64, q: *[65]u64) { p.* = q.* }
```

```ents
func c1(p: *mut [1]f32, q: *[1]f32) { p.* = q.* }
func c2(p: *mut [2]f32, q: *[2]f32) { p.* = q.* }
func c3(p: *mut [3]f32, q: *[3]f32) { p.* = q.* }
func c4(p: *mut [4]f32, q: *[4]f32) { p.* = q.* }
func c5(p: *mut [5]f32, q: *[5]f32) { p.* = q.* }
func c7(p: *mut [7]f32, q: *[7]f32) { p.* = q.* }
func c8(p: *mut [8]f32, q: *[8]f32) { p.* = q.* }
func c9(p: *mut [9]f32, q: *[9]f32) { p.* = q.* }
func c15(p: *mut [15]f32, q: *[15]f32) { p.* = q.* }
func c16(p: *mut [16]f32, q: *[16]f32) { p.* = q.* }
func c17(p: *mut [17]f32, q: *[17]f32) { p.* = q.* }
func c31(p: *mut [31]f32, q: *[31]f32) { p.* = q.* }
func c32(p: *mut [32]f32, q: *[32]f32) { p.* = q.* }
func c33(p: *mut [33]f32, q: *[33]f32) { p.* = q.* }
func c64(p: *mut [64]f32, q: *[64]f32) { p.* = q.* }
func c65(p: *mut [65]f32, q: *[65]f32) { p.* = q.* }
```

```ents
func z1(p: *mut [1]u8) { p.* = [0; 1] }
func o1(p: *mut [1]u8) { p.* = [1; 1] }
func z2(p: *mut [2]u8) { p.* = [0; 2] }
func o2(p: *mut [2]u8) { p.* = [1; 2] }
func z3(p: *mut [3]u8) { p.* = [0; 3] }
func o3(p: *mut [3]u8) { p.* = [1; 3] }
func z4(p: *mut [4]u8) { p.* = [0; 4] }
func o4(p: *mut [4]u8) { p.* = [1; 4] }
func z8(p: *mut [8]u8) { p.* = [0; 8] }
func o8(p: *mut [8]u8) { p.* = [1; 8] }
func z9(p: *mut [9]u8) { p.* = [0; 9] }
func o9(p: *mut [9]u8) { p.* = [1; 9] }
func z16(p: *mut [16]u8) { p.* = [0; 16] }
func o16(p: *mut [16]u8) { p.* = [1; 16] }
func z17(p: *mut [17]u8) { p.* = [0; 17] }
func o17(p: *mut [17]u8) { p.* = [1; 17] }
func z33(p: *mut [33]u8) { p.* = [0; 33] }
func o33(p: *mut [33]u8) { p.* = [1; 33] }
func z65(p: *mut [65]u8) { p.* = [0; 65] }
func o65(p: *mut [65]u8) { p.* = [1; 65] }
```

```ents
func z1(p: *mut [1]u32) { p.* = [0; 1] }
func o1(p: *mut [1]u32) { p.* = [1; 1] }
func z2(p: *mut [2]u32) { p.* = [0; 2] }
func o2(p: *mut [2]u32) { p.* = [1; 2] }
func z3(p: *mut [3]u32) { p.* = [0; 3] }
func o3(p: *mut [3]u32) { p.* = [1; 3] }
func z4(p: *mut [4]u32) { p.* = [0; 4] }
func o4(p: *mut [4]u32) { p.* = [1; 4] }
func z8(p: *mut [8]u32) { p.* = [0; 8] }
func o8(p: *mut [8]u32) { p.* = [1; 8] }
func z9(p: *mut [9]u32) { p.* = [0; 9] }
func o9(p: *mut [9]u32) { p.* = [1; 9] }
func z16(p: *mut [16]u32) { p.* = [0; 16] }
func o16(p: *mut [16]u32) { p.* = [1; 16] }
func z17(p: *mut [17]u32) { p.* = [0; 17] }
func o17(p: *mut [17]u32) { p.* = [1; 17] }
func z33(p: *mut [33]u32) { p.* = [0; 33] }
func o33(p: *mut [33]u32) { p.* = [1; 33] }
func z65(p: *mut [65]u32) { p.* = [0; 65] }
func o65(p: *mut [65]u32) { p.* = [1; 65] }
```

```ents
func z1(p: *mut [1]u64) { p.* = [0; 1] }
func o1(p: *mut [1]u64) { p.* = [1; 1] }
func z2(p: *mut [2]u64) { p.* = [0; 2] }
func o2(p: *mut [2]u64) { p.* = [1; 2] }
func z3(p: *mut [3]u64) { p.* = [0; 3] }
func o3(p: *mut [3]u64) { p.* = [1; 3] }
func z4(p: *mut [4]u64) { p.* = [0; 4] }
func o4(p: *mut [4]u64) { p.* = [1; 4] }
func z8(p: *mut [8]u64) { p.* = [0; 8] }
func o8(p: *mut [8]u64) { p.* = [1; 8] }
func z9(p: *mut [9]u64) { p.* = [0; 9] }
func o9(p: *mut [9]u64) { p.* = [1; 9] }
func z16(p: *mut [16]u64) { p.* = [0; 16] }
func o16(p: *mut [16]u64) { p.* = [1; 16] }
func z17(p: *mut [17]u64) { p.* = [0; 17] }
func o17(p: *mut [17]u64) { p.* = [1; 17] }
func z33(p: *mut [33]u64) { p.* = [0; 33] }
func o33(p: *mut [33]u64) { p.* = [1; 33] }
func z65(p: *mut [65]u64) { p.* = [0; 65] }
func o65(p: *mut [65]u64) { p.* = [1; 65] }
```

```ents
func z1(p: *mut [1]f64) { p.* = [0.0; 1] }
func o1(p: *mut [1]f64) { p.* = [1.5; 1] }
func z2(p: *mut [2]f64) { p.* = [0.0; 2] }
func o2(p: *mut [2]f64) { p.* = [1.5; 2] }
func z3(p: *mut [3]f64) { p.* = [0.0; 3] }
func o3(p: *mut [3]f64) { p.* = [1.5; 3] }
func z4(p: *mut [4]f64) { p.* = [0.0; 4] }
func o4(p: *mut [4]f64) { p.* = [1.5; 4] }
func z8(p: *mut [8]f64) { p.* = [0.0; 8] }
func o8(p: *mut [8]f64) { p.* = [1.5; 8] }
func z9(p: *mut [9]f64) { p.* = [0.0; 9] }
func o9(p: *mut [9]f64) { p.* = [1.5; 9] }
func z16(p: *mut [16]f64) { p.* = [0.0; 16] }
func o16(p: *mut [16]f64) { p.* = [1.5; 16] }
func z17(p: *mut [17]f64) { p.* = [0.0; 17] }
func o17(p: *mut [17]f64) { p.* = [1.5; 17] }
func z33(p: *mut [33]f64) { p.* = [0.0; 33] }
func o33(p: *mut [33]f64) { p.* = [1.5; 33] }
func z65(p: *mut [65]f64) { p.* = [0.0; 65] }
func o65(p: *mut [65]f64) { p.* = [1.5; 65] }
```

```ents
type S = (a: u8, b: u32, c: u16, d: u64, e: f32)
func c(p: *mut S, q: *S) { p.* = q.* }
func d(p: *mut [3]S, q: *[3]S) { p.* = q.* }
func e(p: *mut [9]S, q: *[9]S) { p[2] = q[8] }
func z(p: *mut S) { p.* = (0, 0, 0, 0, 0.0) }
```

```ents
func a(x: u8) -> *[50000]u8 => &[x; 50000]
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 50000 times, is 50000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(x: u8) -> *[50001]u8 => &[x; 50001]
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 50001 times, is 50001) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(p: *[50000]u8) -> u8 {
  let a = p.*
  return a[49999]
}
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here a: [50000]u8 is 50000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(p: *[25001]u8) -> u8 {
  let a = p.*
  return a[25000]
}
```

```ents
func a(c: bool, p: *[1000]u8, q: *[1000]u8) -> u8 {
  let a = if c { p.* } else { q.* }
  return a[999]
}
```

```ents
func a(c: bool, p: *[1001]u8, q: *[1001]u8) -> u8 {
  let a = if c { p.* } else { q.* }
  return a[999]
}
```

```errors
an if that gives [1001]u8 gives 1001 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
func a(p: *[1001]u8) -> [1001]u8 => p.*
```

```errors
the results are 1001 registers, more than the 1000 a wasm function gives back — give a large value back through a pointer
```

```ents
func a(p: *mut [1001]u8, q: [1000]u8) { p[0] = q[0] }
func b(p: *mut [1001]u8, q: [1001]u8) { p.* = q }
```

```errors
the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer
the parameters are 1002 registers, more than the 1000 a wasm function takes — pass a large value by pointer
```

```ents
func a(p: *mut [60000]u8, q: *[60000]u8) { p.* = q.* }
func b(p: *mut [60000]u8) { p.* = [0; 60000] }
func c(p: *mut [60000]u8) { p.* = [1; 60000] }
func d(p: *mut [60000]u32, x: u32) { p.* = [x; 60000] }
```

```errors
function 'd' needs more than 50000 registers, the most a wasm function has (here u32, written out 60000 times, is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(s: []u8) -> u32 {
  let t = 0:u32
  for i in 4294967295 { t += s[i] ?? 0 }
  return t
}
func b(p: *[4294967295]u8) -> u32 {
  let t = 0:u32
  for i, x in p { t += x }
  return t
}
```

```errors
4294967295 doesn't fit i32: write 4294967295:u32
```

## What a function holds of memory

What is copied in memory as bytes is never held in registers, and neither is what is read in part where it lies: a function copies and fills more than it has registers for. A literal laid out in memory counts what it computes, and its constants are data. A `??` gives its value as a wasm block does, at most 1000 registers.

```ents
type S = (xs: [60000]u8, n: u8)
func g() -> *S => 8 as *S
func f() -> u8 => g().xs[2]
```

```ents
type S = (xs: [60000]u8, n: u8)
func h(p: *S) -> u8 => p.xs[2]
func k(p: **S) -> u8 => p.*.xs[2]
func m(p: *[4]S, i: u32#4) -> u8 => p[i].xs[70]
func n(p: *S) -> u32 => p.xs.len
```

```ents
type S = (xs: [60000]u8, n: u8)
func a(p: *mut S, q: *S) { p.* = q.* }
func b(p: *mut S, q: *S) { p.xs = q.xs }
func c(p: *mut [2]S, q: *[2]S) { p[1] = q[0] }
```

```ents
type S = (xs: [60000]u8, n: u8)
func a(p: *S) -> u8 {
  let v = p.*
  return v.n
}
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here v: S is 60001) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
type S = (xs: [60000]u8, n: u8)
func a(p: *S) -> u8 => p.*.n
func b(p: *S) -> u8 => (p.*).xs[3]
func c(p: *S) -> *[60000]u8 => &p.xs
func d(p: *S) -> *u8 => &p.xs[59999]
```

```ents
type S = (xs: [60000]u8, n: u8)
func a(p: *mut S) { p.* = ([0; 60000], 0) }
func b(p: *mut S) { p.xs = [0; 60000] }
func c(p: *mut S) { p.xs = [255; 60000] }
```

```ents
type S = (xs: [60000]u8, n: u8)
func a(p: *mut S) { p.xs = [1; 60000] }
func b(p: *mut S) { p.* = ([1; 60000], 1) }
```

```ents
type S = (xs: [60000]u8, n: u8)
func a(p: *mut S) { p.* = ([1; 60000], 2) }
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 60000 times, is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
type S = (xs: [60000]u8, n: u8)
func a(p: *mut S, x: u8) { p.xs = [x; 60000] }
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 60000 times, is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(p: *mut [60000]u16) { p.* = [257; 60000] }
func b(p: *mut [60000]u16) { p.* = [0x0101; 60000] }
func c(p: *mut [60000]u32) { p.* = [0xffffffff; 60000] }
func d(p: *mut [60000]bool) { p.* = [true; 60000] }
func e(p: *mut [60000]f64) { p.* = [0.0; 60000] }
```

```ents
func a(p: *mut [60000]u16) { p.* = [1; 60000] }
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u16, written out 60000 times, is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(p: *mut [60000]f64) { p.* = [-0.0; 60000] }
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here f64, written out 60000 times, is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(p: *mut [60000]f32) { p.* = [1.0; 60000] }
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here f32, written out 60000 times, is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(p: *mut [5]u32) { p.* = [0; 5] }
func b(p: *mut [6]u32) { p.* = [0; 6] }
func c(p: *mut [6]u32) { p.* = [1; 6] }
func d(p: *mut [6]u32, x: u32) { p.* = [x; 6] }
```

```ents
func a(c: bool, p: *mut [60000]u8, q: *[60000]u8, r: *[60000]u8) { p.* = (if c { q } else { r }).* }
```

```ents
func a(c: bool, p: *mut [60000]u8, q: *[60000]u8, r: *[60000]u8) { p.* = if c { q.* } else { r.* } }
```

```errors
an if that gives [60000]u8 gives 60000 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
func a(c: bool, p: *mut [1000]u8, q: *[1000]u8, r: *[1000]u8) { p.* = if c { q.* } else { r.* } }
```

```ents
func a(s: []u8, q: *[1001]u8) -> u8 {
  let big = s[0] ?? q[0]
  return big
}
```

```ents
func a(s: [][1001]u8, q: *[1001]u8) -> u8 {
  let big = s[0] ?? q.*
  return big[1000]
}
```

```errors
a ?? that gives [1001]u8 gives 1001 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
```

```ents
func a(s: [][1000]u8, q: *[1000]u8) -> u8 {
  let big = s[0] ?? q.*
  return big[999]
}
```

```ents
func a(x: u8) -> *[49998]u8 => &[x; 49998]
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 49998 times, is 49998) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(x: u8) -> *[49999]u8 => &[x; 49999]
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 49999 times, is 49999) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(x: u8) -> *(u8, [49990]u8) => &(x, [1; 49990])
```

```ents
func a(x: u8) -> *(u8, [50000]u8) => &(x, [1; 50000])
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 50000 times, is 50000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func a(x: u8) -> *[25000][2]u8 => &[[x, 1]; 25000]
```

```ents
func g(a: u8, b: u8) -> u8 => a + b
func a(x: u8) -> *[30000]u8 => &[g(x, 1); 30000]
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here u8, written out 30000 times, is 30000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
func g(a: u8, b: u8) -> u8 => a + b
func a(x: u8) -> *[10000]u8 => &[g(x, 1); 10000]
```

```ents
data d = mut [0:u8; 60000]
func a() { d.* = [0; 60000] }
func b(q: *[60000]u8) { d.* = q.* }
func c() -> u8 {
  let v = d.*
  return v[0]
}
```

```errors
function 'c' needs more than 50000 registers, the most a wasm function has (here v: [60000]u8 is 60000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

## Literals in literals

A literal after `&` inside a literal that is laid out is a cell of its own, laid out before the one it is in, which holds its address. Its computed parts are stored where it is written, and an element that has any is stored again.

```ents
func a(x: u8) -> *[2]*[2]u8 => &[&[x, 1], &[2, 3]]
```

```ents
func a(x: u8) -> [](p: *[2]u8, n: u8) => &[(&[x, 1], 1), (&[2, 3], 2)]
```

```ents
func a(x: u8) -> *(s: []u8, n: u8) => &(&[x, 1], 2)
```

```ents
func a(x: u8) -> *(s: *[2]u8, n: u8) => &(&[x, 1], 2)
```

## Literals in literals, run

The same as tests that run. A repeated literal that is not written through is one cell.

```ents
func a() -> [][]u8 {
  let s: [][]u8 = [[1, 2], [2, 3]]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[1, 2]` for a []u8
a literal is laid out in memory only where written so: write `&[2, 3]` for a []u8
a literal is laid out in memory only where written so: write `&[[1, 2], [2, 3]]` for a [][]u8
```

```ents
func a() -> []u8 {
  let s: []u8 = [1, 2]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[1, 2]` for a []u8
```

```ents
func a(x: u8) -> [][]u8 {
  let s: [][]u8 = &[[x, 1], [2, 3]]
  return s
}
```

```errors
an element of [][]u8 is laid out at compile time: its values must be constants
```

```ents
func a(x: u8) -> [][]u8 {
  let s: [][]u8 = [&[x, 1], &[2, 3]]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[..., ...]` for a [][]u8
```

```ents
func a(x: u8) -> *[3]*[2]u8 => &[&[x, 1]; 3]
test "t" {
  let p = a(7)
  assert p[0][0] == 7
  assert p[1][0] == 7
  assert p[2][0] == 7
  assert p[2][1] == 1
  assert (p[0] as u32) == (p[1] as u32)
}
```

```ents
func a(x: u8) -> *[2]*[2]u8 => &[&[x, 1], &[2, x]]
test "t" {
  let p = a(7)
  assert p[0][0] == 7
  assert p[0][1] == 1
  assert p[1][0] == 2
  assert p[1][1] == 7
  let q = a(9)
  assert p[1][1] == 9
}
```

```ents
func a(x: u8) -> *(s: []u8, n: u8, t: *[2]u8) => &(&[x, 1], x, &[x; 2])
test "t" {
  let p = a(7)
  assert p.s.len == 2
  assert (p.s[0] ?? 0) == 7
  assert p.n == 7
  assert p.t[1] == 7
}
```

```ents
func a(x: u8) -> *[2](p: *[2]u8, n: u8) => &[(&[x, 1], x), (&[2, 3], 2)]
test "t" {
  let p = a(7)
  assert p[0].p[0] == 7
  assert p[0].n == 7
  assert p[1].p[1] == 3
  assert p[1].n == 2
}
```

```ents
func a(x: u8) -> *[2]*[2]*[1]u8 => &[&[&[x], &[1]], &[&[2], &[x]]]
test "t" {
  let p = a(7)
  assert p[0][0][0] == 7
  assert p[0][1][0] == 1
  assert p[1][1][0] == 7
}
```

```ents
func a(x: u8) -> *[3]*[2]u8 => &[&[x; 2]; 3]
test "t" {
  let p = a(7)
  assert p[2][1] == 7
}
```

```ents
func a(x: u8) -> *[2][2]*[1]u8 => &[[&[x], &[1]], [&[2], &[x]]]
test "t" {
  let p = a(7)
  assert p[0][0][0] == 7
  assert p[1][1][0] == 7
}
```

## A literal with computed parts among several values

Its stores run before its address is a value, so a value of several registers that holds one is computed whole on the stack.

```ents
func a(x: u8) -> u8 {
  let t: (p: *[2]u8, n: u8) = (&[x, 1], 5)
  return t.p[0] + t.n
}
```

```ents
func a(x: u8) -> u8 {
  let s: []u8 = &[x, 1]
  return (s[0] ?? 0) + (s.len as u8)
}
```

```ents
func g(p: *[2]u8, n: u8) -> u8 => p[0] + n
func a(x: u8) -> u8 => g(&[x, 1], 5)
```

```ents
func a(p: *mut (p: *[2]u8, n: u8), x: u8) { p.* = (&[x, 1], x) }
```

```ents
func a(p: *mut (n: u8, p: *[2]u8), x: u8) { p.* = (x, &[x, 1]) }
```

```ents
func a(p: *mut [2]*[2]u8, x: u8) { p.* = [&[x, 1], &[x, 2]] }
```

```ents
func a(x: u8) -> (p: *[2]u8, n: u8) => (&[x, 1], x)
```

```ents
func a(p: *mut []u8, x: u8) { p.* = &[x, 1] }
```

```ents
func a(x: u8) -> []u8 => &[x, 1]
```

```ents
func a(c: bool, x: u8) -> []u8 => if c { &[x, 1] } else { &[x] }
```

```ents
func a(x: u8) -> u8 {
  let t = (&[x, 1:u8], 5:u8)
  let (p, n) = t
  return p[0] + n
}
```

## A literal that is not laid out

An array literal given where a slice or a pointer is wanted is laid out only where the source says so. The error writes the literal out again with the `&` or the `mut`, in full where it is short.

```ents
func a() -> []u32 {
  let s: []u32 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[...]` for a []u32
```

```ents
func a() -> []u32 {
  let s: []u32 = [0x1F,   0b101, 1000, 'a', '\n']
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[0x1f, 5, 1000, 'a', '\n']` for a []u32
```

```ents
func a() -> []f32 {
  let s: []f32 = [1.50, 2.0, 1.0e3,-0.5]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[1.5, 2, 1000, -0.5]` for a []f32
```

```ents
func a() -> [][]u8 {
  let s: [][]u8 = ["ab", "c\"d\n", x"00ff"]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&["ab", "c\"d\n", x"00ff"]` for a [][]u8
```

```ents
func a() -> [](x: u8, y: u8) {
  let s: [](x: u8, y: u8) = [(x: 1, y: 2), (3, 4)]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[(x: 1, y: 2), (3, 4)]` for a [](x: u8, y: u8)
```

```ents
func a() -> []u8 {
  let s: []u8 = [7; 3]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[7; 3]` for a []u8
```

```ents
func a(x: u8) -> []u8 {
  let s: []u8 = [x, x + 1, (x), 2:u8]
  return s
}
```

```errors
a literal is laid out in memory only where written so: write `&[x, ..., (x), 2:u8]` for a []u8
```

```ents
func a() -> *(x: u32, y: u32) {
  let p: *(x: u32, y: u32) = (x: 1,   y: 2)
  return p
}
```

```errors
cannot assign (x: int(1), y: int(2)) to *(x: u32, y: u32): write `&(x: 1, y: 2)` to lay it out in memory
```

```ents
func a() -> *(x: u32, y: u32, z: [4]u32) {
  let p: *(x: u32, y: u32, z: [4]u32) = (x: 1000000, y: 2000000, z: [1, 2, 3, 4])
  return p
}
```

```errors
cannot assign (x: int(1000000), y: int(2000000), z: [4]int(1|2|3|4)) to *(x: u32, y: u32, z: [4]u32): write `&(...)` to lay it out in memory
```

```ents
func f(s: []u8) -> u32 => s.len
func a() -> u32 => f([1, 2, 3])
```

```errors
argument 1: a literal is laid out in memory only where written so: write `&[1, 2, 3]` for a []u8
```

```ents
func a() -> []mut u8 {
  let s: []mut u8 = [1, 2, 3]
  return s
}
```

```errors
a literal is constant, and a []mut u8 is writable: declare a cell, `data name: []mut u8 = mut [1, 2, 3]`, and use its name, or allocate the memory (lib/stack.ents)
```

```ents
data d: []mut u8 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17]
```

```errors
a literal is constant: write `mut [...]` for a []mut u8
```

```ents
data d: *mut [3]u8 = [1, 0x2, 3]
```

```errors
a literal is constant: write `mut [1, 0x2, 3]` for a *mut [3]u8
```

```ents
func a() -> *mut [2]u8 {
  let p: *mut [2]u8 = &[1,2]
  return p
}
```

```errors
a literal is constant, and a *mut [2]u8 is writable: declare a cell, `data name: *mut [2]u8 = mut [1, 2]`, and use its name, or allocate the memory (lib/stack.ents)
```

## Elements with no size

A sequence in memory is of elements that have a size, so that each has an address of its own, and an array a zero ends is of integers or pointers.

```ents
type A = (p: *[2]B, s: []B, n: u8)
type B = ()
type C = (p: []D)
type D = (x: [0]u8)
func a(p: *A, c: *C) -> u32 => 1 + true
global g: []B = 0
```

```errors
*[2]B is a sequence in memory of B, which has no size: its elements would have no addresses of their own
[]B is a sequence in memory of B, which has no size: its elements would have no addresses of their own
[]D is a sequence in memory of D, which has no size: its elements would have no addresses of their own
[]B is a sequence in memory of B, which has no size: its elements would have no addresses of their own
cannot assign int(0) to []B
'+' cannot be applied to bool: cast it to an integer first
```

<!-- spec:end -->
