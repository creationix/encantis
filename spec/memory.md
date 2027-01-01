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

A tuple is no array: it is refused for the address the data is, and one written `mut` for the array in the cell.

```ents
type A = [2]u8
data a: *[2]u8 = (1, 2)
data b: *A = (1:u8, 2:u8)
data c: *mut A = mut (1, 2)
data d: *[2]A = [(1, 2), [3, 4]]
```

```errors
cannot assign (int(1), int(2)) to *[2]u8
cannot assign (u8, u8) to *A
cannot assign (int(1), int(2)) to A
cannot assign (int(1), int(2)) to A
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

```ents known-bug=#884
func f(p: *[4]u8) -> u32 {
  let a: [p.*.len]u8 = [1, 2, 3, 4]
  return a[0]
}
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
func f(xs: [][1000000000]u8, i: u32, x: u8) -> u8 => (xs[i] ?? [x; 1000000000])[3]
```

```errors
a ?? that gives [1000000000]u8 gives 1000000000 registers, more than the 1000 a wasm block gives back — let it give a pointer to the value instead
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

A field that is given by its name alone is that variable, as one that is given a value is: a constant by that name is data, and nothing else is.

```ents
func a(q: *[20000]u8) -> u8 {
  let a: [20000]u8 = q.*
  let p = &[(a:), (a:)]
  return p[1].a[0]
}
```

```errors
function 'a' needs more than 50000 registers, the most a wasm function has (here [20000]u8 is 20000) — keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)
```

```ents
type P = (a: u8, b: u8)
def a = 1:u8
export func f(b: u8) -> u8 {
  let p = &[(a:, b:); 30000]
  let q = &[P(a:, b:); 15000]
  return p[1].b + q[2].b
}
```

```ents same-wasm
type P = (a: u8, b: u8)
def a = 1:u8
export func f(b: u8) -> u8 {
  let p = &[(a: a, b: b); 30000]
  let q = &[P(a: a, b: b); 15000]
  return p[1].b + q[2].b
}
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

## What is written out again

An element that is repeated is written out for each place it goes to, and a deferred call for each way out of its block. It is one expression, so the locals that it keeps its operands in are the same each time.

```ents
type P = (n: u32, m: u64)
data cells = mut [3:u32, 3, 3, 3]
func own(p: *[4]u32) -> *[4]u32 => p
func smaller(x: u32, y: u32) -> u32 {
  let l = &[(x + 1).min(y * 2); 3]
  return l[2]
}
func both(x: u32#3, y: u64) -> u64 {
  let l: *[3]P = &[(n: own(cells)[x..].len, m: (y + 1).min(y * 2)); 3]
  return l[2].m * 10 + l[1].n as u64
}
func rows(x: u32, y: u32) -> u32 {
  let l = &[[(x + 1).min(y * 2); 2]; 3]
  return l[2][1]
}
inline func placed(x: u32, y: u32) -> u32 {
  let l = &[(x + 1).min(y * 2); 3]
  return l[1]
}
func twice(x: u32, y: u32) -> u32 => placed(x + 1, y) * 10 + placed(x, y)
func filled(x: u32#4) -> u32 {
  let l = &[(if x > 0 { cells[..x] = x + 1
    x } else { 7 }); 3]
  return l[2]
}
test "a repeated element" {
  assert smaller(1, 2) == 2 && smaller(5, 1) == 2
  assert both(1, 5) == 63 && both(2, 0) == 2
  assert rows(1, 2) == 2 && twice(1, 2) == 32
  assert filled(2) == 2 && cells[1] == 3 && cells[2] == 3
}
```

```ents
data cells = mut [3:u32, 3, 3, 3]
global seen: u64 = 0
func own(p: *[4]u32) -> *[4]u32 => p
func add(n: u32, m: u64) { seen += n as u64 * 100 + m }
func f(x: u32#3, y: u64, c: bool) -> u32 {
  defer add(own(cells)[x..].len, (y + 1).min(y * 2))
  return 1 when c
  return 2
}
inline func placed(x: u32, y: u64, c: bool) -> u32 {
  defer add((x + 1).max(x * 3), (y + 1).min(y * 2))
  if c { return 1 }
  return 2
}
func twice(x: u32, y: u64, c: bool) -> u32 => placed(x, y, c) + placed(x + 1, y, c)
test "a deferred call at each way out" {
  assert f(1, 5, true) == 1 && seen == 306
  assert f(1, 0, false) == 2 && seen == 606
  seen = 0
  assert twice(1, 5, true) == 2 && seen == 912
  assert twice(1, 0, false) == 4 && seen == 1812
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

## A cell that holds one value

Data whose type points to an address or to a slice is a cell that holds that one value: the address of what the literal lays out beside it, with its length where it is a slice. What a literal is for is read from the declared type all the way down, so a string or an array stands where an address of bytes or of elements is wanted, and what is no literal is refused where it stands.

```ents
data cell: *[]u8 = "hello"
test "t" { assert cell.len == 5 && cell.ptr[1] == 'e' }
```

```ents
data inner = "hello"
data cell: *[]u8 = inner
test "t" { assert cell.len == 5 }
```

```ents
data cell: **[!]u8 = "hello"
test "t" { assert (cell.* as u32) != 0x6c6c6568 }
```

```ents
data row: *[]u8 = [1, 2, 3]
test "a cell holds one value" { assert row.*.len == 3 && (row.*[2] ?? 0) == 3 }
```

```ents
func a(x: u8) -> *(u8, []u8) => &(x, [1, 2, 3])
data d: *(u8, []u8) = (1, [1; 3])
test "t" { assert a(5).1.len == 3 && a(6).0 == 6 && d.1.len == 3 }
```

```ents
data row: *[]u8 = [1, 2, 3]
data name: *[]u8 = "Oslo"
data part: *[]u8 = "Oslo"[1..]
data deep: **[]u8 = &"Rome"
func f() -> u32 => row as u32 + name as u32 + part as u32 + deep as u32
```

```ents
data inner = [1:u8, 2, 3]
data a: *[]u8 = inner
data b: **[3]u8 = inner
data c: *[*]u8 = inner
data d: *[]u8 = inner[1..]
data e: **u8 = &inner[2]
func f() -> u32 => a as u32 + b as u32 + c as u32 + d as u32 + e as u32
```

```ents
data a: *mut []u8 = mut [1, 2, 3]
data b: *[][]u8 = [[1], [2, 3]]
data c: **[!]u8 = "abc"
data d: *mut []mut u8 = mut [1, 2, 3]
func f() -> u32 => a as u32 + b as u32 + c as u32 + d as u32
```

```ents
data a: *mut []mut u8 = mut [1, 2, 3]
func f() -> u32 => a as u32
```

```ents
data a: *[]mut u8 = mut [1, 2, 3]
func f() -> u32 => a as u32
```

```ents
data a: *[]mut u8 = [1, 2, 3]
func f() -> u32 => a as u32
```

```errors
a literal is constant: write `mut [1, 2, 3]` for a []mut u8
```

```ents
data a: *mut []u8 = [1, 2, 3]
func f() -> u32 => a as u32
```

```errors
a literal is constant: write `mut [1, 2, 3]` for a *mut []u8
```

```ents
data t = [1:u32, 2]
data tp: *mut *mut [2]u32 = mut t
func f() -> u32 => tp as u32
```

```errors
mut goes before a literal (an array, a string or a tuple), not before t
```

```ents
data t = mut [1:u32, 2]
data tp: *mut *mut [2]u32 = mut t
data tq: **mut [2]u32 = t
data tr: *mut *[2]u32 = mut t
func f() -> u32 => tp as u32 + tq as u32 + tr as u32
```

```errors
mut goes before a literal (an array, a string or a tuple), not before t
```

```ents
data c: *u8 = 'a'
```

```errors
cannot assign 'a' to *u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("a")
```

```ents
data c: *u32 = 'a'
data d: *[2]u8 = 'ab'
func f() -> u32 => c as u32
```

```errors
'ab' holds 2 characters: a single-quoted literal is one codepoint; write a string in double quotes, or one codepoint each
```

```ents
data a: **u32 = 5
```

```errors
cannot assign int(5) to *u32: an address needs an explicit cast (5 as *u32)
```

```ents
data a: **u32 = &5
data b: *(u8, *u32) = (1, &5)
data c: *(u8, []u8) = (1, "ab")
data d: *(u8, []u8) = (1, [1; 3])
data e: *(u8, *[2]u8) = (1, [1, 2])
data g: *(u8, *[2]u8) = (1, "ab")
data h: *(u8, *[!]u8) = (1, "ab")
data i: *(u8, [*]u8) = (1, "ab")
data j: *(u8, [*]u8) = (1, [1, 2])
func f() -> u32 => a as u32 + b as u32 + c as u32 + d as u32 + e as u32 + g as u32 + h as u32 + i as u32 + j as u32
```

```ents
data a: *(u8, *u32) = (1, 5)
```

```errors
cannot assign int(5) to *u32: an address needs an explicit cast (5 as *u32)
```

```ents
data a: *(u8, *(u8, u8)) = (1, (1, 2))
```

```errors
cannot assign (int(1), int(2)) to *(u8, u8): write `&(1, 2)` to lay it out in memory
```

```ents
data a: *[1]*(u8, u8) = [(1, 2)]
```

```errors
cannot assign (int(1), int(2)) to *(u8, u8): write `&(1, 2)` to lay it out in memory
```

```ents
data a: *[1]*(u8, u8) = [&(1, 2)]
data b: *[1]*u8 = [&1]
data c: *[2][]i8 = ["ab", "c"]
data d: []i8 = "abc"
data e: *[3]i8 = "abc"
data g: *[!]i8 = "abc"
data h: [*]i8 = "abc"
func f() -> u32 => a as u32 + b as u32 + c as u32 + d.ptr as u32 + e as u32 + g as u32 + h as u32
```

```ents
data a: [*]u32 = [1, 2]
data b: [*]mut u32 = mut [1, 2]
data c: *[!]u32 = [1, 2]
data d: []u32 = [1, 2]
func f() -> u32 => a as u32 + b as u32 + c as u32 + d.ptr as u32
```

```ents
data a: **[2]u32 = [1, 7]
data b: *[]u32 = [1; 3]
data c: *[*]u32 = [1, 7]
data d: **[!]u32 = [1, 7]
func f() -> u32 => a as u32 + b as u32 + c as u32 + d as u32
```

```ents
type T = (u8, u8)
data t: *mut T = mut (1, 2)
data tp: *mut *mut T = mut t
test "t" { assert tp.*.0 == 1 }
```

```errors
mut goes before a literal (an array, a string or a tuple), not before t
```

```ents
type T = (u8, u8)
data t: *mut T = mut (1, 2)
data tp: *mut *mut T = t
test "t" { assert tp.*.0 == 1 }
```

```errors
data value must be a literal (array, string, tuple, or scalar)
```

```ents
type T = (u8, u8)
data t: *mut T = mut (1, 2)
data tp: **mut T = t
data tq: **T = t
data tr: *mut *T = mut (t)
data ts: *mut *mut T = mut (t)
test "t" { assert tp.*.0 == 1 }
```

```errors
data value must be a literal (array, string, tuple, or scalar)
data value must be a literal (array, string, tuple, or scalar)
```

```ents
data a = [1:u32, 2]
data n: *mut u32 = mut (a as u32)
data m: *mut u32 = a as u32
```

```errors
data value must be a literal (array, string, tuple, or scalar)
data value must be a literal (array, string, tuple, or scalar)
```

```ents
data a = [1:u32, 2]
data n: *mut u32 = mut 5
data m: *mut u32 = 5
```

```errors
a literal is constant: write `mut 5` for a *mut u32
```

```ents
data a = [1:u32, 2]
data n: *mut [2]*u32 = mut [a, a]
data m: *mut [2]*u32 = [a, a]
```

```errors
cannot assign *[2]u32 to *u32
cannot assign *[2]u32 to *u32
cannot assign *[2]u32 to *u32
cannot assign *[2]u32 to *u32
```

```ents
data a = [1:u32, 2]
data n: *mut (*u32, u8) = mut (a, 1)
data m: *mut (*u32, u8) = (a, 1)
```

```errors
cannot assign *[2]u32 to *u32
cannot assign *[2]u32 to *u32
```

```ents
data a: *mut []u8 = mut [1, 2, 3]
data b: *[3]u8 = [1, 2, 3]
func f() -> u32 => a as u32 + b as u32
```

```ents
data a: *mut [2][]u8 = mut [[1, 2, 3], [4, 5]]
data b: *[3]u8 = [1, 2, 3]
func f() -> u32 => a as u32 + b as u32
```

```ents
data a: *mut (s: []u8, n: u32) = mut (s: [1, 2, 3], n: 1)
data b: *[3]u8 = [1, 2, 3]
func f() -> u32 => a as u32 + b as u32
```

```ents
data x = [9:u8]
data a: [*]u32 = [1, 2]
data b: [*]u32 = [3, 4]
data c: []u32 = [5, 6]
data d: *[2]u32 = [7, 8]
data e: [*]mut u32 = mut [9, 10]
func f() -> u32 => a as u32 + b as u32 + c.ptr as u32 + d as u32 + e as u32 + x as u32
```

```ents
data a: [*]u32 = [1, 2]
func g(p: *[2]u8) -> u32 => p as u32
func f() -> u32 => a as u32 + g(&[5, 6])
```

```ents
data a: *[2]*[!]u8 = ["ab", "cd"]
data b: *(*[!]u8, u8) = ("ef", 1)
data c: **[!]u8 = "gh"
data d: *[!]u8 = "ij"
data e: *[1](*[!]u8, u8) = [("kl", 1)]
func f() -> u32 => a as u32 + b as u32 + c as u32 + d as u32 + e as u32
```

```ents
data a: *mut []u8 = mut "abc"
data b: *[3]u8 = "abc"
func f() -> u32 => a as u32 + b as u32
```

```ents
data a: [*]u32 = [1, 2]
data z = [8:u8]
func g(p: *[2]u8) -> u32 => p as u32
func h(p: []u8) -> u32 => p.len
func f() -> u32 {
  let s = "open"
  return a as u32 + g(&[5, 6]) + h("typed") + s.len + z as u32
}
test "t" {
  assert g(&[7, 7]) != 0
}
```

```ents
data a: [*]u32 = [1, 2]
data b: *[1][*]u32 = [a]
data c: *[1][*]u8 = [[3, 4]]
data d: [*]u8 = "str"
data e: *[2]u8 = "st"
func f() -> u32 => a as u32 + b as u32 + c as u32 + d as u32 + e as u32
```

```ents
data a: [*]u32 = [1, 2]
data b: [*]u32 = [1, 2]
data c: *[2]u32 = [1, 2]
func f() -> u32 => a as u32 + b as u32 + c as u32
```

```ents
data a: [*]mut u32 = mut [1, 2]
data b: [*]mut u32 = mut [1, 2]
data c: *mut [2]u32 = mut [1, 2]
data d @ 64: [*]u32 = [5, 6]
func f() -> u32 => a as u32 + b as u32 + c as u32 + d as u32
```

```errors
cannot assign int(64) to [*]u32: an address needs an explicit cast (64 as [*]u32)
```

## Literals for the slices and pointers of a literal

A part of a literal that is a slice or a pointer takes an array or a string, which is laid out as a cell of its own, and the part holds its address. A literal after `&` walks its type the same way.

```ents
func a(x: u8) -> *(u8, []u8) => &(x, [x, 2, 3])
```

```ents
type S = (n: u8, s: []u8)
func a(x: u8) -> *[2]S => &[(x, [1, 2]), (2, [3])]
```

```ents
func a(x: u8) -> u32 {
  let s: []i8 = "abc"
  return s.len
}
```

```ents
data b: *[3]i8 = "abc"
data c: *[!]i8 = "abc"
data d: [*]i8 = "abc"
data e: [*]u8 = [1, 2]
data f: *[2][]i8 = ["ab", "cd"]
```

```ents
data q: *[1][]mut u8 = [[1, 2]]
```

```errors
a literal is constant: write `mut [1, 2]` for a []mut u8
```

```ents
data q: *mut [1][]u8 = mut [[1, 2]]
data r: *[1][]u8 = [[1, 2]]
func f() -> u32 => q[0].ptr as u32 + r[0].ptr as u32
```

```ents
data q: *[2][]mut u8 = [mut "ab", mut "cd"]
data p: *[1]*mut [2]u8 = [mut "ab"]
data r: *[1]*mut [2]u8 = [mut [1, 2]]
func f() -> u32 => q[0].ptr as u32 + p[0] as u32 + r[0] as u32
```

```ents
data t: *mut [2]*mut [3]i32 = mut [[0; 3]; 2]
data u: *mut [2]*mut [3]i32 = mut [mut [0; 3], [1; 3]]
func f() -> u32 => t[0] as u32 + u[0] as u32 + u[1] as u32
```

```ents
data t: *[2]*mut [3]i32 = [[0; 3]; 2]
```

```errors
a literal is constant: write `mut [0; 3]` for a *mut [3]i32
```

```ents
data m: *mut (a: []mut u8, b: *mut u32) = mut (b: mut 5, a: mut [1, 2])
func f() -> u32 => m.a.ptr as u32 + m.b as u32
```

```ents
data a: [*]u32 = [1, 2]
data b: *u32 = [1]
data c: **u32 = 5
data d: **u32 = &5
data e: *[]u8 = &[1, 2]
data g: *[*]u8 = [1, 2]
data h: *[*]u8 = "ab"
data i: **[!]u8 = [1, 2]
```

```errors
cannot assign [1]int(1) to u32
cannot assign int(5) to *u32: an address needs an explicit cast (5 as *u32)
```

```ents
func a(x: u8) -> **[2]u8 => &[1, 1]
func b(x: u8) -> *[]u8 => &[x, 1]
func c(x: u8) -> *[]u8 => &[1, 1]
func d(x: u8) -> *[*]u8 => &[1, 1]
func e(x: u8) -> **u8 => &5
func g(x: u8) -> **u8 => &&5
func h(x: u8) -> *[]u8 => &"ab"
func i(x: u8) -> *[]u8 => &&[1, 2]
```

```errors
an element of *[]u8 is laid out at compile time: its values must be constants
cannot assign int(5) to *u8: an address needs an explicit cast (5 as *u8)
'&5' is already a pointer (*int(5)): drop the &
'&[1, 2]' is already a pointer (*[2]int(1|2)): drop the &
```

```ents
func a(x: u8) -> *(u8, []u8) => &(x, [x, 2, 3])
```

```ents
type S = (n: u8, s: []u8)
func a(x: u8) -> *[2]S => &[(x, [1, 2]), (2, [3])]
```

```ents
type S = (a: []mut u8, n: u32)
data m: *mut S = mut S([1, 2], 5)
func f() -> u32 => m.a.ptr as u32
```

```ents
type S = (a: []mut u8, n: u32)
data m: *mut [1]S = mut [([1, 2], 5)]
func f() -> u32 => m[0].a.ptr as u32
```

```ents
data q: *mut [1][]u8 = mut [[1, 2]]
data r: *[1][]u8 = [[1, 2]]
func f() -> u32 => q[0].ptr as u32 + r[0].ptr as u32
```

```ents
data q: *[2][]mut u8 = [mut "ab", mut "cd"]
data p: *[1]*mut [2]u8 = [mut "ab"]
data r: *[1]*mut [2]u8 = [mut [1, 2]]
func f() -> u32 => q[0].ptr as u32 + p[0] as u32 + r[0] as u32
```

```ents
data t: *mut [2]*mut [3]i32 = mut [[0; 3]; 2]
data u: *mut [2]*mut [3]i32 = mut [mut [0; 3], [1; 3]]
func f() -> u32 => t[0] as u32 + u[0] as u32 + u[1] as u32
```

```ents
data m: *mut (a: []mut u8, b: *mut u32) = mut (b: mut 5, a: mut [1, 2])
func f() -> u32 => m.a.ptr as u32 + m.b as u32
```

```ents
data a: [*]u32 = [1, 2]
data d: **u32 = &5
data e: *[]u8 = &[1, 2]
data g: *[*]u8 = [1, 2]
data h: *[*]u8 = "ab"
data i: **[!]u8 = [1, 2]
func f() -> u32 => a as u32 + d as u32 + e as u32 + g as u32 + h as u32 + i as u32
```

```ents
func a(x: u8) -> **[2]u8 => &[1, 1]
func c(x: u8) -> *[]u8 => &[1, 1]
func d(x: u8) -> *[*]u8 => &[1, 1]
func h(x: u8) -> *[]u8 => &"ab"
```

```ents
func a(x: u8) -> *(u8, *[2]u8) => &(x, [x, 2])
func b(x: u8) -> *(u8, [*]u8) => &(x, [x, 2])
func c(x: u8) -> *(u8, (u8, []u8)) => &(x, (x, [x, 2]))
func d(x: u8) -> *[1](u8, []u8) => &[(x, [x, 2])]
```

```ents
type S = (a: []mut u8, n: u32)
data m = mut S([1, 2], 5)
func f() -> u32 => m.a.ptr as u32
```

```ents
type S = (a: []mut u8, n: u32)
data m: *S = (mut [1, 2], 5)
func f() -> u32 => m.a.ptr as u32
```

```ents
type S = (a: *mut u8, n: u32)
data m: *mut S = mut S(mut 1, 5)
data k: *mut [1]*mut u8 = mut [mut 1]
func f() -> u32 => m.a as u32
```

```ents
data k: *mut [1]*mut u8 = mut [1]
```

```errors
cannot assign int(1) to *mut u8: an address needs an explicit cast (1 as *mut u8)
```

```ents
data k: *mut [1]*mut (u8, u8) = mut [(1, 2)]
```

```errors
cannot assign (int(1), int(2)) to *mut (u8, u8): write `mut (1, 2)` to lay it out in memory
```

```ents
data k: *mut [1]*mut [1]*mut [1]u8 = mut [[[1]]]
data j: *mut [1](a: []mut u8, b: (u8, []mut u8)) = mut [([1], (1, [2]))]
func f() -> u32 => k as u32 + j as u32
```

```ents
data a: **[2]u32 = [1, 7]
test "t" { assert a.*[0] == 1 && a.*[1] == 7 }
```

```ents
data t: *mut [2]*mut [3]i32 = mut [[0; 3]; 2]
test "t" { t[0][0] = 1  assert t[1][0] == 0 && t[0] as u32 != t[1] as u32 }
```

```ents
data q: [][]mut u8 = [mut [1, 2], mut [1, 2]]
test "t" { assert q.len == 2 && q[0].ptr as u32 != q[1].ptr as u32 }
```

```ents
data b: []i8 = "abc"
test "t" { assert b.len == 3 && b[0] == 97 }
```

## Strings for places of other types

A string is bytes. It fills an array of integers that is as many bytes as it has, and it is a slice, a many-pointer or an array a zero ends of elements of one byte. A slice of wider elements, a struct and a single number take no string, and the error says what a string is.

```ents
data a: *(a: u16, b: u16) = "abcd"
func f() -> u32 => a.a as u32
```

```errors
cannot assign *[4]u8 to (a: u16, b: u16)
```

```ents
data a: *[2]u16 = "abcd"
func f() -> u32 => a[0] as u32
```

```ents
data a: []u16 = "abcd"
```

```errors
cannot assign a string literal to []u16 — a string is bytes ([]u8); write the u16 elements as an array literal ([1, 2, 3])
```

```ents
data a: *[4]u8#200 = "abcd"
data b: []u8#200 = "abcd"
data c: *[4]i8 = "abcd"
func f(p: *[3]i8, q: []i8, r: *[!]i8, s: [*]i8) -> u32 => a[0] as u32
func g() -> u32 => f("abc", "abc", "abc", "abc")
```

```ents
func f(p: *[3]u8#200) -> u32 => p[0] as u32
func g() -> u32 => f("abc")
```

```ents
func f(p: *[2]u16) -> u32 => p[0] as u32
func g() -> u32 => f("abcd")
```

```ents
func f(p: *(u8, u8)) -> u32 => p.0 as u32
func g() -> u32 => f("ab")
```

```errors
argument 1: cannot assign *[2]u8 to *(u8, u8)
```

```ents
func f(p: *u16) -> u32 => p.* as u32
func g() -> u32 => f("ab")
```

```errors
argument 1: cannot assign *[2]u8 to *u16
```

```ents
func f(p: *[1][]i8) -> u32 => p[0].len
func g() -> u32 => f(&["ab"])
```

```ents
data a: *[2][2]i8 = ["ab", "cd"]
data b: *[4]i8 = ["ab", "cd"]
data c: []i8 = ["ab", "cd", 1]
data d: *[2]*[2]i8 = ["ab", "cd"]
data e: *[2][*]i8 = ["ab", "cd"]
data g: *[2]*[!]i8 = ["ab", "cd"]
func f() -> u32 => a as u32 + b as u32 + c.len + d as u32 + e as u32 + g as u32
```

```ents
data x: *[2][]mut u8 = [mut [1], [1]]
```

```errors
a literal is constant: write `mut [1]` for a []mut u8
```

```ents
data z: *([]mut u8, *mut u8) = ([1], mut 1)
```

```errors
a literal is constant: write `mut [1]` for a []mut u8
```

```ents
data z: *(a: []u8, b: u8) = (a: mut [1], b: 2)
func f() -> u32 => z as u32
```

```ents
data a = "xyz"
func f(p: *[!]u8) -> u32 => p as u32
func g() -> u32 => f("abc") + a as u32
```

```ents
data a = "xyz"
data g: *[2]*[!]u8 = ["ab", "cd"]
data h: *[!]u8 = "ef"
data i: *[1]*[!]u8 = [[1, 2]]
data j: *[!]u32 = [7, 8]
func f() -> u32 => g as u32 + a as u32 + h as u32 + i as u32 + j as u32
```

```ents
data a = "xyz"
data g: *(*[!]u8, u8) = ("ab", 1)
func f() -> u32 => g as u32 + a as u32
```

```ents
data a = "xyz"
func f(p: *(*[!]u8, u8)) -> u32 => p as u32
func g() -> u32 => f(&("abc", 1)) + a as u32
```

```ents
data z: *(a: []u8, b: []u8, c: []u8) = (a: mut [1], b: [1], c: mut [1])
data y: *(a: []u8, b: []u8) = (a: [1], b: [1])
func f() -> u32 => z as u32 + y as u32
```

```ents
data y: *mut [2][]u8 = mut [[1], [1]]
data x: *mut [2][]mut u8 = mut [[1], [1]]
data w: *[2][]u8 = [mut [1], mut [1]]
func f() -> u32 => y as u32 + x as u32 + w as u32
```

```ents
data a: *[4]u8#200 = "ab\xf0d"
func f() -> u32 => a as u32
```

```errors
byte 2 value 0xf0 exceeds u8#200 range
```

```ents
data a: []u8#200 = "ab\xf0d"
func f() -> u32 => a.ptr as u32
```

```errors
byte 2 value 0xf0 exceeds u8#200 range
```

```ents
data a: *[4]i8 = "ab\xf0d"
data b: []i8 = "abc"
data c: [*]i8 = "abc"
data d: *[!]i8 = "abc"
data e: *[2]u16 = "abcd"
data g: *[2]i16 = "abcd"
func f() -> u32 => a as u32 + b.ptr as u32 + c as u32 + d as u32 + e as u32 + g as u32
```

```ents
data a: *[3]u16 = "abcd"
```

```errors
cannot assign a string of 4 bytes to *[3]u16
```

```ents
data a: *[2]f32 = "abcdefgh"
```

```errors
cannot use a string literal as f32 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
```

```ents
data a: *[4]bool = "abcd"
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

```ents
data a: *mut [4]u8 = "abcd"
```

```errors
a literal is constant: write `mut "abcd"` for a *mut [4]u8
```

```ents
data a: *mut [4]i8 = mut "abcd"
data b: []mut i8 = mut "abcd"
func f() -> u32 => a as u32 + b.ptr as u32
```

```ents
func f() -> u32 {
  let a: *[4]i8 = "abcd"
  let b: []i8 = "abc"
  let c: [*]i8 = "abc"
  let d: *[!]i8 = "abc"
  let e: *[2]u16 = "abcd"
  return a as u32 + b.ptr as u32 + c as u32 + d as u32 + e as u32
}
```

```ents
func f() -> u32 {
  let e: *[3]u16 = "abcd"
  let g: []u16 = "abcd"
  let h: [*]u16 = "abcd"
  let i: *[!]u16 = "abcd"
  let j: *[5]u8 = "abcd"
  let k: *[5]i8 = "abcd"
  let l: *(u8, u8) = "ab"
  let m: *u16 = "ab"
  return 0
}
```

```errors
cannot assign a string of 4 bytes to *[3]u16
cannot assign a string literal to []u16 — a string is bytes ([]u8); write the u16 elements as an array literal ([1, 2, 3])
cannot assign a string of 4 bytes to *[5]u8
cannot assign a string of 4 bytes to *[5]i8
cannot assign *[2]u8 to *(u8, u8)
cannot assign *[2]u8 to *u16
```

```ents
data c: *u8 = 'a'
```

```errors
cannot assign 'a' to *u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("a")
```

```ents
data c: **[]u8 = &"Rome"
data d: *[*]u8 = "Rome"
data e: **[4]u8 = "Rome"
data g: **[!]u8 = "Rome"
func f() -> u32 => c as u32 + d as u32 + e as u32 + g as u32
```

## The length of an array behind a pointer

`.len` of a `*[N]T` asks its type alone. The place the array lies in is not read for it, and of what it is taken of only what has an effect runs: a call, an index that may trap.

```ents
func n(p: **[4]u8) -> u32 => p.*.len
test "the place is not read" {
  let bad = (0xfffffff0:u32) as **[4]u8
  assert n(bad) == 4
}
```

```ents
func g() -> []u8 => "abc"
func f() -> u32 {
  let n = g().len
  let v: u64 = 5
  return n + (v to u32)
}
```

```ents
data xs = [1:u32, 2, 3, 4]
func f(p: *u32, m: [*]u32, s: []u32, n: u32) -> u32 {
  xs[1]
  p.*
  m[2]
  m[n]
  s[1] ?? 5
  xs[n] ?? 5
  return 1
}
```

```ents
data xs = [1:u32, 2, 3, 4]
data t: *(a: u32, b: (u8, u8)) = (1, (2, 3))
func f(n: u32) -> u32 {
  xs.*
  t.a
  t.b
  t.b.1
  xs[1] + xs[2]
  t.*
  xs.len
  xs[1..3]
  return 1
}
```

```ents
data xs = [1:u32, 2, 3, 4]
global g: *u32 = xs as *u32
func f(q: **u32) -> u32 {
  g.*
  q.*.*
  (xs as [*]u32)[1]
  (xs as [*]u32 + 1)[0]
  return 1
}
```

```ents
data xs = [1:u32, 2, 3, 4]
func f() -> u32 {
  let a = xs[1]
  let _ = xs[2]
  return 1
}
```

## One relation between the types of addresses

Whether a value of one type may be given where another is wanted is one relation, asked the same way of an argument, a result, a branch and a cast. Two types written alike are one type, also where they name themselves. A `*mut` reads as a `*` where nothing could be written through the difference, and a many-pointer keeps the type it points to. `as` and `to` alone make an address of a number, and a constant 0 of any width is no plain pointer.

```ents
func a(x: f32) -> *u8 => x within *u8
func b(x: f32) -> *u8 => x asbits *u8
```

```errors
x within *u8 on an f32 is invalid: within takes a float to i32, u32, i64 or u64
cannot cast f32 to *u8 with asbits: asbits needs a float and an integer of the same width
```

```ents
func a() -> *u8 => (0:u8) as *u8
func b() -> *u8 => (0:i64) to *u8
func c() -> *u8 => (0x100000000:u64) to *u8
```

```errors
cannot cast (0:u8) to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
cannot cast (0:i64) to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
cannot cast (0x100000000:u64) to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
```

```ents
func a(p: [*]*mut u8) -> [*]*u8 => p
func b(p: [*]u32#4) -> [*]u32 => p
```

```errors
cannot assign [*]*mut u8 to [*]*u8
cannot assign [*]u32#4 to [*]u32
```

```ents
func peek(p: *u8) -> u8 => p.*
data bytes = mut [1:u8, 2, 3, 4]
test "t" {
  let many: [*]mut u8 = bytes
  assert peek(many) == 1
  let w: *mut u8 = many + 3
  w.* = 9
  assert bytes[3] == 9
}
```

```ents
func f(p: *[2]*mut u8) -> []*u8 => p
func g(p: *(a: *mut u8, b: u8)) -> *(a: *u8, b: u8) => p
func c(p: *[4]u32#4) -> []u32 => p
test "t" {}
```

```ents
type Node = (next: *Node, v: u32)
type Other = (next: *Other, v: u32)
func h(o: *Other) -> u32 => o.next.v
func f(n: *Node) -> u32 => h(n) + h(n.next)
data c: *Node = (next: 8 as *Node, v: 3)
data b: *Node = (next: c, v: 2)
data a: *Node = (next: b, v: 1)
test "t" { assert f(a) == 5 }
```

```ents
func f(p: *[!]u8) -> [*]u8 => p.ptr
func g(p: [*]u8) -> [*]u8 => p.ptr
data name: *[!]u8 = "ada"
test "t" { assert f(name)[1] == 'd' && g(name)[2] == 'a' }
```

```ents
type A = (next: *A, v: u32)
type B = (next: *(next: *B, v: u32), v: u32)
func h(o: *B) -> u32 => o.next.v
func f(n: *A) -> u32 => h(n)
```

```ents
type A = (n: *B, v: u32)
type B = (n: *A, v: u32)
func h(o: *B) -> u32 => o.n.v
func f(n: *A) -> u32 => h(n)
```

```ents
type A = (next: *A, v: u32)
type C = (next: *C, v: u64)
func h(o: *C) -> u64 => o.next.v
func f(n: *A) -> u64 => h(n)
```

```errors
argument 1: cannot assign *A to *C
```

```ents
type Tree = (kids: []Tree, v: u32)
type Wood = (kids: []Wood, v: u32)
func h(o: Wood) -> u32 => o.kids.len
func f(n: Tree) -> u32 => h(n)
```

```ents
type A = (next: *A, v: u32)
type B = (next: *B, w: u32)
func h(o: *B) -> u32 => o.next.w
func f(n: *A) -> u32 => h(n)
```

```errors
argument 1: cannot assign *A to *B
```

```ents
type A = (next: *A, v: u32)
type B = (next: *mut B, v: u32)
func h(o: *B) -> u32 => o.next.v
func f(n: *A) -> u32 => h(n)
```

```errors
argument 1: cannot assign *A to *B
```

```ents
type A = (next: *mut A, v: u32)
type B = (next: *B, v: u32)
func h(o: *B) -> u32 => o.next.v
func f(n: *A) -> u32 => h(n)
```

```ents
type A = (next: *A, v: u32)
type B = (next: *B, v: u32)
func h(o: B) -> u32 => o.next.v
func f(n: A) -> u32 => h(n)
func g(n: A) -> B => n
func k(n: [2]A) -> [2]B => n
func m(n: *mut A) -> *mut B => n
func s(n: []mut A) -> []mut B => n
```

```ents
type A = (next: *A, v: u32)
type B = (next: *B, v: u32)
type C = (a: *A, b: *B)
type D = (a: *B, b: *A)
func h(o: *D) -> u32 => o.a.v
func f(n: *C) -> u32 => h(n)
```

```ents
type A = (next: *A, v: u32)
type B = (next: *B, v: u32)
func f(c: bool, a: *A, b: *B) -> u32 {
  let p = if c { a } else { b }
  return p.v
}
```

```ents
type A = (next: *A, v: u32)
type B = (next: *A, v: u32)
func h(o: *B) -> u32 => o.next.v
func f(n: *A) -> u32 => h(n)
```

```ents
type A = (l: *A, r: *A)
type B = (l: *B, r: *B)
type C = (l: *C, r: *B)
func h(o: *B) -> *B => o.l
func f(n: *A) -> *B => h(n)
func g(n: *C) -> *A => n
```

```ents
func a(p: *[4]u32#4) -> [*]u32 => p
```

```ents
func a(p: []*[4]u8) -> [][*]u8 => p
```

```ents
func a(p: [][2]u32#4) -> [][2]u32 => p
```

```ents
func a(p: *(a: *mut u8, b: u8)) -> *(c: *u8, d: u8) => p
```

```errors
cannot assign *(a: *mut u8, b: u8) to *(c: *u8, d: u8)
```

```ents
func a(p: *(a: *mut u8, b: u8)) -> *(*u8, u8) => p
```

```errors
cannot assign *(a: *mut u8, b: u8) to *(*u8, u8)
```

```ents
func a(p: [](u32#4, u8)) -> [](u32, u8) => p
```

```ents
func a(p: *u32#4) -> *u32#8 => p
```

```ents
func a(p: *u8) -> *u32#256 => p
```

```errors
cannot assign *u8 to *u32#256
```

```ents
func a(p: *u32#256) -> *u8 => p
```

```errors
cannot assign *u32#256 to *u8
```

```ents
func a(p: []*mut [2]u8) -> [][]u8 => p
```

```errors
cannot assign []*mut [2]u8 to [][]u8
```

```ents
func a(p: [*]mut u8) -> *mut u8 => p
func b(p: [*]mut u8) -> *u8 => p
func c(p: [*]u8) -> *u8 => p
```

```ents
func a(p: [*]u32#4) -> *u32 => p
```

```errors
cannot assign [*]u32#4 to *u32
```

```ents
func a(p: [*][2]u8) -> *[2]u8 => p
func b(p: [*][2]u8) -> []u8 => p
func c(p: [*][2]u8) -> [*]u8 => p
```

```errors
cannot assign [*][2]u8 to []u8
cannot assign [*][2]u8 to [*]u8
```

```ents
func a(p: *[!]u8) -> *u8 => p
```

```errors
cannot assign *[!]u8 to *u8
```

```ents
func a(p: *[!]u32#4) -> [*]u32 => p
```

```ents
func a(p: *mut [2]*mut u8) -> []*u8 => p
func b(p: *mut [2]*mut u8) -> []mut *u8 => p
```

```errors
cannot assign *mut [2]*mut u8 to []mut *u8
```

```ents
func a(p: [*]*mut u8) -> **u8 => p
```

```errors
cannot assign [*]*mut u8 to **u8
```

```ents
func a(p: **[2]u8) -> *[]u8 => p
```

```errors
cannot assign **[2]u8 to *[]u8
```

```ents
func a(p: **mut [2]u8) -> **[2]u8 => p
func b(p: *[]mut u8) -> *[]u8 => p
func c(p: *[*]mut u8) -> *[*]u8 => p
func d(p: [*][*]mut u8) -> [*][*]u8 => p
```

```errors
cannot assign *[]mut u8 to *[]u8
cannot assign [*][*]mut u8 to [*][*]u8
```

```ents
func a(p: *[2]u32#4, n: u32) -> []u32 => (p, n)
func b(p: [*]u32#4, n: u32) -> []u32 => (p, n)
func c(p: *mut [2]u32, n: u32) -> []mut u32 => (p, n)
func d(p: *[2]u32, n: u32) -> []mut u32 => (p, n)
```

```errors
slice pointer: cannot assign [*]u32#4 to [*]u32
slice pointer: cannot assign *[2]u32 to [*]mut u32
```

An addressed literal in a pair takes the elements of the slice, as it does where a `[*]T` is wanted.

```ents known-bug=#1055
func whole() -> []u32 => (&[95, 96], 2)
func named() -> []i64 => (len: 1, ptr: &[-7, 96])
func last(s: []f32) -> f32 => s[s.len - 1] ?? 0.0

test "a pair of a literal's address and a length" {
  assert (whole()[1] ?? 0) == 96
  assert named().len == 1 && (named()[0] ?? 0) == -7
  assert last((&[0.5, 2.5], 2)) == 2.5
}
```

A pair with names gives a slice both of its fields, each once.

```ents
func a(p: [*]u8) -> []u8 => (len: 3, ptr: p)
func b(s: []u8) -> []u8 => (len: 3)
func c(p: [*]u8) -> u32 => b((ptr: p)).len
func d(p: [*]u8) -> []u8 => (p, ptr: p)
func e(p: [*]u8) -> []u8 => (len: 3, p)
```

```errors
[]u8 expects 2 fields, got 1: no value for ptr
argument 1: []u8 expects 2 fields, got 1: no value for len
[]u8: field 'ptr' is given twice
[]u8: field 'len' is given twice
```

```ents
func f(p: *[!]u8) -> [*]u8 => p.ptr
func g(p: [*]u8) -> [*]u8 => p.ptr
func h(p: [*]mut u8) -> [*]mut u8 => p.ptr
func i(p: *u8) -> [*]u8 => p.ptr
func j(p: *[2]u8) -> [*]u8 => p.ptr
func k(p: *mut [2]u8) -> [*]mut u8 => p.ptr
func l(p: []mut u8) -> [*]mut u8 => p.ptr
```

```errors
no field 'ptr' on type *u8
```

```ents
func a(c: bool, p: [*]u8, q: *u8) -> u8 {
  let r = if c { p } else { q }
  return r.*
}
```

```ents
func a(p: *(*mut u8, [2]*mut u8, []mut u8)) -> *(*u8, [2]*u8, []u8) => p
```

```ents
func a(p: *((u32#4, u8), u8)) -> *((u32, u8), u8) => p
```

```ents
func a(p: *bool) -> *u8 => p
func b(p: *u8#2) -> *bool => p
```

```errors
cannot assign *bool to *u8
cannot assign *u8#2 to *bool
```

```ents
type P = (x: u32#4, y: u8)
type Q = (x: u32, y: u8)
func a(p: *P) -> *Q => p
func b(p: []P) -> []Q => p
func c(p: *[2]P) -> []Q => p
```

## Addresses that are known where the program is compiled

The address of data is a number where the program is compiled, and so are the address of an element or a field of it, a move from it, a range of it and the number it is cast to. Each may be the value of a global or a part of other data.

```ents
data a = mut [0:i32; 64]
data link: *(p: *mut i32, at: u32) = (&a[3], (a as u32) + 12)
data more: *(p: [*]mut i32, s: []mut i32) = ((a as [*]mut i32) + 2, a[1..3])
test "t" { assert (link.p as u32) == link.at && more.s.len == 2 }
```

```ents
data a = mut [0:i32; 64]
global second: *mut i32 = &a[1]
global rest = (a as [*]mut i32) + 32
global head = a[..4]
global page: u32 = (a as u32) + 128
test "t" { assert (second as u32) == 12 && (rest as u32) == 136 && head.len == 4 && page == 136 }
```

```ents
data a = [1:u32, 2]
data c: *[2]*u32 = [&a[1], &a[0]]
test "t" { assert c[0].* == 2 && c[1].* == 1 }
```

```ents
data a = [1:u32, 2]
data n: *u32 = a as u32
data m: *[*]u32 = (a as [*]u32) + 1
test "t" { assert n.* == a as u32 && m.*[0] == 2 }
```

```ents
data s: []u32 = [1, 2]
data p: *[1]*u8 = [s.ptr as *u8]
test "t" { assert p[0] as u32 == s.ptr as u32 }
```

```ents
data a = [1:u32, 2]
global g: *u32 = &a[1]
test "t" { assert g.* == 2 }
```

A string that is cast to an address of its bytes is that address from there on, which moves as any other. A string itself is no number.

```ents
global rest = ("abcdef" as [*]u8) + 2
func from(n: u32) -> [*]u8 => ("0123456789" as [*]u8) + n
func back(n: u32) -> [*]u8 => ("0123456789" as [*]u8) + 9 - n
func first() -> u8 => ("abc" as [*]u8)[0]
func past(s: [*]u8, n: u32) -> u8 => (s + n)[0]
test "moved" {
  assert rest[0] == 'c' && from(3)[0] == '3' && back(3)[0] == '6'
  assert first() == 'a' && past("abc" as [*]u8, 1) == 'b' && past(("abc" as [*]u8) + 1, 1) == 'c'
}
```

```ents
func f(n: u32) -> u32 => "0123456789" + n
func g(n: u32) -> *u8 => ("0123456789" as *u8) + n
```

```errors
'+' cannot be applied to a string and u32 — a string is bytes in memory, not a character
'+' cannot be applied to *u8 and u32: only a many-pointer moves (cast it, as [*]u8)
```

## A memory of no pages

Address 0 is null and lies in the first page, so a module that holds a pointer or a slice, in a function's types or in a value, needs a memory of at least one page. One that only names a pointer type, or asks its size, does not.

```ents
memory 0
func f(p: *u8) -> u8 => p.*
func g() -> u8 => f(8 as *u8)
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
memory 0
type T = *u8
func f() -> u32 => 1
```

```ents
memory 0
func f() -> u32 => sizeof(*u8)
```

```ents
memory 0
func f(p: *u8) -> u32 => 1
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
memory 0
global g: u32 = "abc".len
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
memory 0
func f() -> u32 {
  let s: []u8 = []
  return 1
}
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
memory 0
type T = (a: u32, p: [2]*u8)
global g: T
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
memory 0
data d = [1:u8]
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
export memory 0
func f(x: u32) -> u32 => x
```

```ents
memory 0
func f(p: *u8) -> u8 => p.*
func g() -> u8 => f(8 as *u8)
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
func a() -> *u8 => 0.5 to *u8
func b() -> *u8 => 1.5 to *u8
func c() -> *u8 => (0:u8) asbits *u8
func d() -> *u8 => (aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa - 64) as *u8
def aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa = 64
global bytes: []u8 = (0 as [*]u8, 0)
global p: *u8 = 0 as *u8
```

```errors
cannot cast 0 to [*]u8: a plain pointer is never 0: use ?[*]u8 with none, or a real address such as a data cell (an empty slice is &[])
cannot cast 0 to *u8: a plain pointer is never 0: declare the global with no value, global p: *u8, and set it before it is read
cannot cast 0.5 to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
cannot cast f64 to *u8: an address is no float — cast through u32, (1.5 to u32) as *u8
cannot cast u8 to *u8 with asbits: asbits needs a float and an integer of the same width
cannot cast i32 to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
```

```ents
func a(x: bool) -> *u8 => x as *u8
func b(x: bool) -> *u8 => x to *u8
func c(x: u8) -> *u8 => x as *u8
func d(x: i8) -> *u8 => x as *u8
func e(x: u64) -> *u8 => x to *u8
func f(x: i64) -> [*]u8 => x to [*]u8
func g(p: *u8) -> u64 => p as u64
func h(p: *u8) -> i64 => p to i64
func i(p: *u8) -> u8 => p as u8
func j(p: *u8) -> i16 => p to i16
```

## The order of cells

Each literal laid out in memory is a cell, and cells lie in the order they are made. One given its type where it stands has its turn there. One that waits for its place (a member of a set of addresses, a part of an array literal that is laid out, a part of a tuple that took nothing from its place) is laid out by the cell that holds it, in the order of that cell's bytes, or where the function ends. A cell that is written through is one of its own in each copy of a repeat.

```ents
func a(c: bool, x: u8) -> []u8 => if c { &[x] } else { &[x] }
```

```ents
type T = (a: *[1]u32, b: *[1]u32)
func make(x: u32) -> *T => &(b: &[x], a: &[x])
```

```ents
func make(x: u32) -> *(*[1]u32, *u32) => &(&[x], &7)
```

```ents
func make(x: u32) -> *([]u8, *[1]u32, []u8) => &("str", &[x], "abc")
```

```ents
type T2 = (lo: [1](*u32, i64), z: *i8)
func k(v: i64) -> i64 => v
func make2(x: u32) -> *T2 => &(lo: [(&4294967295, k(5))], z: &17)
```

```ents
func k(v: i64) -> i64 => v
func make0(x: u32) -> *(*bool, []i64) => &(&false, &[k(0), k(78)])
```

```ents
data t: *mut [2]*mut [2]*mut u8 = mut [[mut 1; 2]; 2]
func f() -> u32 => t as u32
```

```ents
data t: *mut [2](a: *mut [1]u8, b: *[2]u8) = mut [(mut [7], [1, 2]); 2]
func f() -> u32 => t as u32
```

```ents
data t: *mut [2](b: *[2]u8, a: *mut [1]u8) = mut [([1, 2], mut [7]); 2]
func f() -> u32 => t as u32
```

```ents
data t: *mut [2](a: *mut [1]u8, b: *mut [1]u8) = mut [(mut [7], mut [8]); 2]
func f() -> u32 => t as u32
```

```ents
data cells: *[100][100][100][100]*mut u8 = [[[[mut 1; 100]; 100]; 100]; 100]
func f() -> u32 => cells as u32
```

```errors
the data is at least 100000001 data segments, more than the 100000 a wasm module can have
```

```ents
data cells: *[3000][3000]*mut u8 = [[mut 7; 3000]; 3000]
func f() -> u32 => cells as u32
```

```errors
the data is at least 9000001 data segments, more than the 100000 a wasm module can have
```

```ents
data c1: *[400][400]*mut u32 = [[mut 7; 400]; 400]
func f() -> u32 => c1 as u32
```

```errors
the data is at least 160001 data segments, more than the 100000 a wasm module can have
```

```ents
data z: *(a: []u8, b: []u8, c: []u8) = (a: mut [1], b: [1], c: mut [1])
func f() -> u32 => z as u32
```

```ents
data t: *[3]*mut [2]u8 = [mut [7, 7]; 3]
data u: *[3](*mut [2]u8, u8) = [(mut [7, 7], 1); 3]
data v: *[2][2]*mut [2]u8 = [[mut [7, 7]; 2]; 2]
func f() -> u32 => t as u32 + u as u32 + v as u32
```

```ents
data t: *[70000]*mut u8 = [mut 7; 70000]
func f() -> u32 => t as u32
```

```ents
data t: *[100001]*mut u8 = [mut 7; 100001]
func f() -> u32 => t as u32
```

```errors
the data is at least 100002 data segments, more than the 100000 a wasm module can have
```

```ents
data t: *[99999]*mut u8 = [mut 0; 99999]
data u = mut 5
data v = mut 6
func f() -> u32 => t as u32 + u as u32 + v as u32
```

```ents
func m(x: u32) -> *(*bool, *u32) => &(&false, &7)
```

```ents
func m(x: u32) -> *(*bool, *u32) => &(&true, &7)
```

```ents
func k(v: i64) -> i64 => v
func m(x: u32) -> *(*bool, []i64) => &(&true, &[k(0), k(78)])
```

```ents
func m(x: u32) -> *(*bool, []i64) => &(&false, &[1, 2])
```

```ents
func m(x: u32) -> *(*u32, *u32) => &(&0, &7)
```

```ents
data d: *(*u32, *u32) = (&0, &7)
func m(x: u32) -> u32 => d as u32
```

```ents
func k(v: i64) -> i64 => v
func m(x: u32) -> *(*bool, *[2]i64) => &(&true, &[k(0), k(78)])
```

```ents
func k(v: i64) -> i64 => v
func m(x: u32) -> *(*bool, []i64, *u8) => &(&true, &[k(0), 5], &9)
```

```ents
func m(x: u32) -> *(*[1]u32, []u32, *[1]u32) => &(&[x], &[x, 1], &[x])
```

```ents
func m(x: u32) -> *(*[1]u32, []u32, *[1]u32) => &(&[5], &[6, 1], &[7])
```

```ents
func m(x: u32) -> *(a: *[1]u32, b: []u32, c: *[1]u32) => &(c: &[5], b: &[6, 1], a: &[7])
```

```ents
func m(x: u32) -> *(a: *u32, b: *u32, c: *u32) => &(c: &5, b: &6, a: &7)
```

```ents
func m(x: u32) -> *(a: *(u32, u32), b: *u32) => &(a: &(x, 1), b: &6)
```

```ents
func m(x: u32) -> *[2]*[1]u32 => &[&[x], &[x]]
```

```ents
func m(x: u32) -> *(a: *[1]u32, b: *[1]u32) => &(b: [x], a: [x])
```

```ents
func m(x: u32) -> u32 {
  let p: *(*[1]u32, *u32) = &(&[x], &7)
  let q: *u32 = &9
  return p as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let p: *(*bool, *u32) = &(&true, &7)
  let q: *u32 = &9
  return p as u32 + q as u32
}
```

```ents
data d: *(*bool, *u32) = (&true, &7)
data e: *u32 = 9
func m(x: u32) -> u32 => d as u32 + e as u32
```

```ents
func m(x: u32) -> u32 {
  let p: *(*(*[1]u32, *u32), *u32) = &(&(&[x], &7), &8)
  let q: *u32 = &9
  return p as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let p: *(*bool, *bool, *u32) = &(&true, &false, &7)
  return p as u32
}
```

```ents
func m(x: u32) -> u32 {
  let p: *bool = &true
  let q: *u32 = &9
  return p as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let p: *[2]*bool = &[&true, &false]
  let q: *u32 = &9
  return p as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let p: *(*[1]u32, *[1]u32, *u32) = &(&[x], &[x], &7)
  let r: *[1]u32 = &[x]
  let q: *u32 = &9
  return p as u32 + q as u32 + r as u32
}
```

```ents
func g(p: *(*[1]u32, *u32)) -> u32 => p as u32
func m(x: u32) -> u32 => g(&(&[x], &7)) + g(&(&[x], &8))
```

```ents
func m(x: u32) -> *(*[2]bool, *u32) => &(&[true, false], &7)
```

```ents
func m(x: u32) -> *(*(bool, u8), *u32) => &(&(true, 1), &7)
```

```ents
func m(x: u32) -> *([]bool, *u32) => &(&[true, false], &7)
```

```ents
func m(x: u32) -> *(*[1]u32, *u32) => &([x], &7)
```

```ents
func m(x: u32) -> *(*[1]u32, *u32) => &([5], &7)
```

```ents
func m(x: u32) -> *(*f32, *u32) => &(&1.5, &7)
```

```ents
func m(x: u32) -> *(*u8, *u32) => &(&'a', &7)
```

```ents
func m(x: u32) -> *(*[1]bool, *u32) => &([true], &7)
```

```ents
func m(x: u32) -> *(*[1](u32, u32), *u32) => &(&[(x, 1)], &7)
```

```ents
type P = (a: u32, b: u32)
func m(x: u32) -> *(*P, *u32) => &(&P(x, 1), &7)
```

```ents
func m(x: u32) -> *[2]*[1]u32 => &[&[x], &[5]]
```

```ents
func m(x: u32) -> *(*u32, *u32) => &(&(5 + 1), &7)
```

```ents
func m(x: u32) -> *(a: (u32, *u32), b: *u32) => &(a: (1, &5), b: &6)
```

```ents
func m(x: u32) -> *(a: *[1]u32, b: *[1]u32, c: *[1]u32) => &(c: &[x], a: &[x], b: &[x])
```

```ents
func m(x: u32) -> *(a: [1](*u32, u32), b: *u32) => &(a: [(&5, 1)], b: &6)
```

```ents
func m(x: u32) -> *(a: (u32, *u32), b: *u32) => &(a: (x, &5), b: &6)
```

```ents
func m(x: u32) -> *(a: [1]*u32, b: *u32) => &(a: [&5], b: &6)
```

```ents
func m(x: u32) -> *[2](a: (u32, *u32), b: *u32) => &[(a: (1, &5), b: &6), (a: (1, &7), b: &8)]
```

```ents
func m(c: bool, x: u8) -> *[1]u8 => if c { &[x] } else { &[x] }
```

```ents
func m(c: bool) -> u32 {
  let p: *bool = if c { &true } else { &true }
  let q: *u32 = &9
  return p as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let a: [2]*[1]u32 = [&[x], &[x]]
  let q: *u32 = &9
  return a[0] as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let a: *[2]*[1]u32 = &[&[x], &[x]]
  let q: *u32 = &9
  return a as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let a: *[3]*u32 = &[&5, &6, &7]
  let q: *u32 = &9
  return a as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let a: *[2](*[1]u32, *u32) = &[(&[x], &6), (&[x], &7)]
  let q: *u32 = &9
  return a as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let a: *(*u32, [2]*u32, *u32) = &(&5, [&6, &7], &8)
  let q: *u32 = &9
  return a as u32 + q as u32
}
```

```ents
func g(p: *bool, q: *u32, r: *bool) -> u32 => p as u32 + q as u32
func m(x: u32) -> u32 => g(&true, &7, &false)
```

```ents
func m(x: u32) -> u32 {
  let a: *[2]*[1]u32 = &[&[x], &[5]]
  let q: *u32 = &9
  return a as u32 + q as u32
}
```

```ents
data d: *(*bool, *u32) = (&true, &7)
data e: *[2]*u32 = [&5, &6]
data f: *u32 = 9
func m(x: u32) -> u32 => d as u32 + e as u32 + f as u32
```

```ents
type P = (a: *bool, b: *u32)
func m(x: u32) -> u32 {
  let t = P(a: &true, b: &6)
  let q: *u32 = &9
  return t.b as u32 + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let t: [2][]u32 = [&[x], &[x, x]]
  let q: *u32 = &9
  return t[1].len + q as u32
}
```

```ents
func m(x: u32) -> u32 {
  let t: (*u32, *u32) = (&x:u32, &6)
  return t.1 as u32
}
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func m(c: bool, x: u8) -> u32 {
  let p: []u8 = if c { &[x] } else { &[x] }
  let q: *u8 = &9
  return p.len + q as u32
}
```

```ents
func a(x: u8) -> [2][]u8 => [&[x], &[x, x]]
func m(x: u8) -> u32 => a(x)[0].len
```

```ents
func a(x: u8) -> [2][]u8 {
  let q: *u8 = &9
  return [&[x], &[x, x]]
}
func m(x: u8) -> u32 => a(x)[0].len
```

```ents
func a(c: bool, x: u8) -> []u8 {
  let q: *u8 = &9
  return if c { &[x] } else { &[x] }
}
func m(x: u8) -> u32 => a(true, x).len
```

```ents
func g(s: []u8) -> u32 => s.len
func m(c: bool, x: u8) -> u32 {
  let n = g(if c { &[x] } else { &[x] })
  let q: *u8 = &9
  return n + q as u32
}
```

```ents
func g(s: [2][]u8) -> u32 => s[0].len
func m(c: bool, x: u8) -> u32 {
  let n = g([&[x], &[x, x]])
  let q: *u8 = &9
  return n + q as u32
}
```

```ents
func a(c: bool, x: u8) -> []u8 {
  let q: *u8 = &9
  if c { return &[x] }
  return &[x, x]
}
func m(x: u8) -> u32 => a(true, x).len
```

```ents
func a(x: u8) -> [2][]u8 {
  let q: *u8 = &9
  return [&[x], &[x]]
}
func m(x: u8) -> u32 => a(x)[0].len
```

```ents
func m(x: u8) -> u32 {
  let t: [2][]u8 = [&[x], &[x]]
  let q: *u8 = &9
  return t[0].len + q as u32
}
```

```ents
func m(x: u8) -> u32 {
  let t: [2][]u8 = [&[x]; 2]
  let q: *u8 = &9
  return t[0].len + q as u32
}
```

```ents
data t: *mut [2](a: *mut [1]u8, b: *[2]u8) = mut [(mut [7], [1, 2]); 2]
func f() -> u32 => t as u32
```

```ents
data t: *[3]*mut u8 = [mut 7; 3]
data u: *u8 = 9
func f() -> u32 => t as u32 + u as u32
```

```ents
data t: *[2](*mut u8, *u8) = [(mut 7, &9); 2]
func f() -> u32 => t as u32
```

```ents
data t: *[2][2]*mut u8 = [[mut 7; 2]; 2]
func f() -> u32 => t as u32
```

```ents
data t: *[2](*u8, *mut u8) = [(&9, mut 7); 2]
func f() -> u32 => t as u32
```

```ents
data t: *[2]*mut (*mut u8, u8) = [mut (mut 5, 3); 2]
func f() -> u32 => t as u32
```

```ents
data t: *[2](*mut u8, *mut u16) = [(mut 7, mut 8); 2]
func f() -> u32 => t as u32
```

```ents
data t: *[2](*mut u8, *u8, *mut u16) = [(mut 7, &9, mut 8); 2]
func f() -> u32 => t as u32
```

```ents
data t: *(*[2]*mut u8, *u8) = (&[mut 7; 2], &9)
func f() -> u32 => t as u32
```

```ents
data t: *[2]([2]*mut u8, *u8) = [([mut 7; 2], &9); 2]
func f() -> u32 => t as u32
```

```ents
func m(x: u32) -> *[1](a: [1]*u32, b: *u32) => &[(a: [&5], b: &6)]
```

```ents
func m(x: u32) -> *[1](a: *[1]u32, b: *u32) => &[(a: &[x], b: &6)]
```

```ents
func m(x: u32) -> *[1]*(a: *[1]u32, b: *u32) => &[&(a: &[x], b: &6)]
```

```ents
data d: *[2](a: [1]*u32, b: *u32) = [(a: [&5], b: &6), (a: [&7], b: &8)]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *[2]*[2]u8 = [[1, 2], [3, 4]]
data e: *[2][]u8 = [[5, 6], "ab"]
func m(x: u32) -> u32 => d as u32 + e as u32
```

```ents
func m(x: u8) -> *(a: [1]*[2]u8, b: *u32) => &(a: [[x, 2]], b: &6)
```

```ents
func m(x: u8) -> *(a: [2]*[2]u8, b: *u32) => &(a: [[1, 2], [3, 4]], b: &6)
```

```ents
func m(x: u8) -> *(a: [2][]u8, b: *u32) => &(a: [[1, 2], "abc"], b: &6)
```

```ents
data d: *[2](a: *mut [2]*u8, b: *u8) = [(mut [&1, &2], &3); 2]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *[2][2]*mut u8 = [[mut 1, mut 2]; 2]
data e: *[2]*mut [2]*mut u8 = [mut [mut 1, mut 2]; 2]
func m(x: u32) -> u32 => d as u32 + e as u32
```

```ents
data d: *[1](a: *u8, b: *u8) = [(b: &1, a: &2)]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *[1](a: [2]*mut u8, b: *u8) = [(b: &9, a: [mut 7; 2])]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *(a: [2]*mut u8, b: *u8) = (b: &9, a: [mut 7; 2])
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *(a: [2]*mut u8, b: *u8) = (a: [mut 7; 2], b: &9)
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *(*u8, [2]*mut u8, *u8) = (&5, [mut 7; 2], &9)
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *[1](*u8, [2]*mut u8, *u8) = [(&5, [mut 7; 2], &9)]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *[2](a: *mut u8, b: *mut u8) = [(b: mut 1, a: mut 2); 2]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *[2](a: *mut u8, b: *u8, c: *mut u8) = [(c: mut 1, b: &5, a: mut 2); 2]
func m(x: u32) -> u32 => d as u32
```

```ents
func m(x: u8) -> *(*u8, [2]*mut u8, *u8) => &(&5, [mut x; 2], &9)
```

```errors
mut goes before a literal (an array, a string or a tuple), not before x
```

```ents
data d: *[2][2](*mut u8, *u8) = [[(mut 1, &5); 2]; 2]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *[2](p: *mut [2]*mut u8, q: *u8) = [(q: &9, p: mut [mut 7; 2]); 2]
func m(x: u32) -> u32 => d as u32
```

```ents
data d: *(a: [2]*mut u8, b: *u8) = (b: &9, a: [mut 7; 2])
```

```ents
data d: *(a: *u8, b: *u8) = (b: &1, a: &2)
```

```ents
data d: *(a: *mut u8, b: *mut u8) = (b: mut 1, a: mut 2)
```

```ents
data d: *(a: *[1]u8, b: *[1]u8) = (b: [1], a: [2])
```

```ents
data d: *(a: *mut [1]u8, b: *mut [1]u8) = (b: mut [1], a: mut [2])
```

```ents
data d: *(a: *[1]u8, b: *u8, c: *mut u8, e: *mut [1]u8, f: []u8) = (f: [6], e: mut [5], c: mut 4, b: &3, a: [2])
```

```ents
data d: *[1](a: *[1]u8, b: *u8, c: *mut u8, e: *mut [1]u8, f: []u8) = [(f: [6], e: mut [5], c: mut 4, b: &3, a: [2])]
```

```ents
data d: *[1](a: *[1]u8, b: *[1]u8) = [(b: [1], a: [2])]
```

```ents
data d: *[1](a: *mut u8, b: *mut u8) = [(b: mut 1, a: mut 2)]
```

```ents
data d: *(a: *[1]u8, b: *[1]u8) = (b: &[1], a: &[2])
```

```ents
data d: *[1](a: *[1]u8, b: *[1]u8) = [(b: &[1], a: &[2])]
```

```ents
data d: *(a: []u8, b: []u8) = (b: "x", a: "y")
```

```ents
data d: *[1](a: []u8, b: []u8) = [(b: "x", a: "y")]
```

```ents
data d: *(a: *(u8, u8), b: *(u8, u8)) = (b: &(1, 1), a: &(2, 2))
```

```ents
data d: *[1](a: *(u8, u8), b: *(u8, u8)) = [(b: &(1, 1), a: &(2, 2))]
```

```ents
type S = (x: u8, y: u8)
data d: *[1](a: *mut (u8, u8), b: *mut S, c: *mut u8) = [(c: mut 3, b: mut S(2, 2), a: mut (1, 1))]
```

```ents
data d: *[2][]u8 = ["x", "y"]
data e: *[2][]u8 = ["y", "x"]
func m() -> u32 => d as u32 + e as u32
```

```ents
func m(x: u32) -> *[1](a: []u8, b: []u8) => &[(b: "x", a: "y")]
```

```ents
func m(x: u32) -> [2][]u8 => ["x", "y"]
```

```ents
func g(a: [1](a: []u8, b: []u8)) -> u32 => a[0].a.len
func m(x: u32) -> u32 => g([(b: "x", a: "y")])
```

```ents
data d: *[1](a: *[1]*u8, b: *u8) = [(b: &1, a: [&2])]
```

```ents
data d: *[1](a: *[1](p: *u8, q: *u8), b: *u8) = [(b: &1, a: [(q: &3, p: &2)])]
```

```ents
data d: *(a: [2]*mut u8, b: *u8) = (a: [mut 7, mut 8], b: &9)
```

```ents
data d: *(a: [2]*u8, b: *u8) = (a: [&7; 2], b: &9)
```

```ents
data d: *(a: [2]*u8, b: *u8) = (a: [&7, &8], b: &9)
```

```ents
data d: *(a: [2][]u8, b: []u8) = (a: ["x"; 2], b: "y")
```

```ents
data d: *(a: [2][]u8, b: []u8) = (a: ["x", "z"], b: "y")
```

```ents
data d: *(a: [2]*mut (u8, u8), b: *u8) = (a: [mut (7, 7); 2], b: &9)
```

```ents
data d: *(a: [1](*mut u8, *mut u8), b: *u8) = (a: [(mut 7, mut 8); 1], b: &9)
```

```ents
data d: *(a: [1](*mut u8, *mut u8), b: *u8) = (a: [(mut 7, mut 8)], b: &9)
```

```ents
data d: *(a: [2](*mut u8, *mut u8), b: *u8) = (a: [(mut 7, mut 8); 2], b: &9)
```

```ents
data d: *(a: (*mut u8, *mut u8), b: *u8) = (a: (mut 7, mut 8), b: &9)
```

```ents
data d: *(a: [2]*mut [1]u8, b: *u8) = (a: [mut [7]; 2], b: &9)
```

```ents
data d: *(a: [2][]mut u8, b: *u8) = (a: [mut [7]; 2], b: &9)
```

```ents
data d: *(a: [2]*[1]u8, b: *u8) = (a: [&[7]; 2], b: &9)
```

```ents
data d: *(a: [2]*[1]u8, b: *u8) = (a: [[7]; 2], b: &9)
```

```ents
data d: *(a: [2]*[1]u8, b: *u8) = (a: [[7], [8]], b: &9)
```

```ents
data d: *(a: [2]*[1]u8, b: *u8) = (a: [&[7], &[8]], b: &9)
```

```ents
data d: *(a: [2]*bool, b: *u8) = (a: [&true, &false], b: &9)
```

```ents
data d: *(a: (*bool, *bool), b: *u8) = (a: (&true, &false), b: &9)
```

```ents
data d: *(a: [2]*[1]bool, b: *u8) = (a: [&[true], &[false]], b: &9)
```

```ents
data d: *(a: [2][]bool, b: *u8) = (a: [&[true], &[false]], b: &9)
```

```ents
data d: *(a: [2][]u8, b: *u8) = (a: [&[1], &[2]], b: &9)
```

```ents
data d: *(a: *[2][]u8, b: *u8) = (a: [&[1], &[2]], b: &9)
```

```ents
data d: *(a: *[2]*u8, b: *u8) = (a: [&1, &2], b: &9)
```

```ents
data d: *(a: *[2]*u8, b: *u8) = (a: &[&1, &2], b: &9)
```

```ents
data d: *(a: *[1](q: *u8, p: *u8), b: *u8) = (a: [(p: &1, q: &2)], b: &9)
```

```ents
data d: *(a: [1](q: *u8, p: *u8), b: *u8) = (a: [(p: &1, q: &2)], b: &9)
```

```ents
data d: *(a: [1](q: *mut u8, p: *mut u8), b: *u8) = (a: [(p: mut 1, q: mut 2)], b: &9)
```

```ents
data d: *(a: [1](q: []u8, p: []u8), b: *u8) = (a: [(p: "x", q: "y")], b: &9)
```

```ents
data d: *[1](a: [1](q: []u8, p: []u8), b: *u8) = [(b: &9, a: [(p: "x", q: "y")])]
```

```ents
data d: *[1]*(q: []u8, p: *u8) = [&(p: &1, q: "y")]
```

```ents
data d: *[1]*mut (q: []u8, p: *u8) = [mut (p: &1, q: "y")]
```

```ents
data d: *[1]*mut [1](q: []u8, p: *u8) = [mut [(p: &1, q: "y")]]
```

```ents
data d: *(a: []u8, b: *u8) = (a: "x", b: &9)
```

```ents
data d: *(a: []u8, b: *u8, c: []u8) = (a: "x", b: &9, c: "z")
```

```ents
data d: *(a: (p: []u8, q: *u8), b: *u8, c: []u8) = (a: (p: "x", q: &8), b: &9, c: "z")
```

```ents
func m(x: u32) -> *(a: []u8, b: *u8, c: []u8) => &(a: "x", b: &9, c: "z")
```

```ents
data d: *(a: [1][]u8, b: *u8, c: []u8) = (a: ["x"], b: &9, c: "z")
```

```ents
type City = (name: []u8, pop: u32)
data d: *(a: (p: []u8, q: City), b: City) = (a: (p: "x", q: City("Q", 1)), b: City("B", 1))
```

```ents
type City = (name: []u8, pop: u32)
data d: *(a: *u8, b: City, c: *u8) = (a: &1, b: City("B", 1), c: &2)
```

```ents
type P = (a: *u8, b: *u8)
data d: *(a: *u8, b: P, c: *u8) = (a: &1, b: P(&3, &4), c: &2)
```

```ents
type P = (a: *u8, b: *u8)
data d: *[2]P = [(&1, &2), P(&3, &4)]
```

```ents
type P = (a: *[1]u8, b: *[1]u8)
data d: *[2]P = [([1], [2]), P([3], [4])]
```

```ents
type P = (a: *[1]u8, b: *[1]u8)
data d: *(x: P, y: P) = (x: ([1], [2]), y: P([3], [4]))
```

```ents
type P = (a: *[1]u8, b: *[1]u8)
func m(x: u32) -> *(x: P, y: P) => &(x: ([1], [2]), y: P([3], [4]))
```

```ents
type P = (a: *u8, b: *u8)
func m(x: u32) -> *(x: P, y: P) => &(x: (&1, &2), y: P(&3, &4))
```

```ents
type City = (name: []u8, pop: u32)
func g(c: City) -> u32 => c.pop
func m(x: u32) -> u32 {
  let t: (a: []u8, b: u32, c: City) = (a: "x", b: g(City("G", 1)), c: City("C", 2))
  return t.a.len
}
```

```ents
type City = (name: []u8, pop: u32)
func g(c: City) -> City => c
func m(x: u32) -> u32 {
  let t: [3]City = [("x", 1), g(City("G", 1)), ("C", 2)]
  return t[0].name.len
}
```

A literal after `&` that is given no type where it stands is laid out where its function ends, after the ones that were given theirs. One that is of no type yet, a number written with no type being among its parts or in a literal it holds the address of, takes the type it has by default where it stands, and has its turn there.

```ents
export memory
func typed() -> u32 {
  let s: []u8 = &[3; 3]
  let t = &7:u32
  let v: *u8 = &98
  return s.len + t.* + v.* as u32
}
func untyped(x: u32) -> u32 {
  let s: []u8 = &[4; 3]
  let a = &5
  let b = &(3, -3)
  let c = &[&1, &2]
  let d = &(6:u32, 4)
  let e = &[x, 9]
  let v: *u8 = &99
  return s.len + (a.* + b.0 + c[0].* + e[1] as i32) as u32 + d.0 + v.* as u32
}

test "the turns of literals given no type" {
  assert typed() == 3 + 7 + 98
  assert untyped(1) == 3 + 5 + 3 + 1 + 9 + 6 + 99
}
```

Of the literals that one holds the address of, those that take their type from it lie before it, in the order written, and one that has the type by itself has nothing to take: it waits for the end of the function, though the one that holds it brings it along. An array is laid out before what its elements hold the address of, so that lies in the order written, whatever takes its type.

```ents
export func one(x: u32) -> *(a: *(u32, u32), b: *u32) => &(a: &(5:u32, 7:u32), b: &6)
export func two(x: u32) -> *[1]*(a: *(u32, u32), b: *u32) => &[&(a: &(5:u32, 7:u32), b: &6)]
export func three(x: u32) -> *[2]*(a: *[1]u32, b: *u32) => &[&(a: &[x], b: &6), &(a: &[x], b: &8)]
```

```ents
func one(x: u32) -> u32 { let v = [&(a: &(7:i16), b: &6), &(a: &5, b: &(8:u8))]  let w = &3  return 1 }
func two(x: u32, c: bool) -> u32 { let v = if c { &(a: &(7:i16), b: &6) } else { &(a: &5, b: &(8:u8)) }  let w = &3  return 1 }
func three(x: u32) -> u32 { let v: *[2]*(a: *i16, b: *u8) = &[&(a: &(7:i16), b: &6), &(a: &5, b: &8)]  let w = &3  return 1 }
```

A number with a type has the range of its value, and an array keeps it (`&[7:u32]` is a `*[1]u32#8`), so where the elements of a place are plain ones the array takes its type from it.

```ents
func one(x: u32) -> u32 { let v: (*[1]u32, *u32) = (&[7:u32], &6)  return 1 }
func two(x: u32) -> u32 { let v: (*u32, *u32) = (&(7:u32), &6)  return 1 }
func three(x: u32) -> u32 { let v = (&[7:u32], &6)  let w = &3  return 1 }
func four(x: u32) -> u32 { let v: (*[1]i32, *u32) = (&[7:i32], &6)  return 1 }
```

A `data` with no type written is given the type it has by default as one that is declared is. What an array of it holds the address of lies in the order written. In a tuple with a number of no type in it each part takes its type in turn, a string as a slice too, and what takes none lies with the tuple. With no such number nothing in a tuple takes a type.

```ents
data one = [("a", &1), ("b", &2)]
data two = [(&1, "c"), (&2, "de")]
data three = [["f", "gh"], ["i", "j"]]
data four = ("k", ["l", "mn"])
data five = ("o", ["p", "qr"], 7)
data six = (["s", "tu"], &3, 7)
data seven = (&3, [&(1:u8), &2], "v", ["w", "xy"])
data eight = (&(3:i32), [&(1:u8), &(2:u8)], "z", ["A", "BC"])
data nine = ("D", [("E", 1:u8), ("FG", 2:u8)])
data ten = ("H", &(["I", "JK"], "L"), ["M", "NO"], 1)

func first(s: []u8) -> u8 => s[0] ?? 0
export func at(i: u32) -> u8 {
  return one[i & 1].0[0] + first(two[i & 1].1) + first(three[i & 1][0]) + first(four.1[i & 1]) + first(five.1[i & 1])
    + first(six.0[i & 1]) + first(seven.3[i & 1]) + first(eight.3[i & 1]) + first(nine.1[i & 1].0) + first(ten.1.0[i & 1])
}
```

A variable that writes no type gives a literal the type it has by default. One that has a type already takes nothing, and lies where the function ends.

```ents
func one() -> i32 { let b = &2  let c = &(3:i32)  let d: []i32 = &[4]  return b.* + c.* + d[0] }
func two() -> i32 { let b = &[&2, &(3:i32)]  let d: []i32 = &[4]  return b[0].* + d[0] }
func three(c: bool) -> i32 { let b = if c { &2 } else { &3 }  let d: []i32 = &[4]  return b.* + d[0] }

test "each is what it is" { assert one() == 9 && two() == 6 && three(false) == 7 }
```

A `def` stands for its value as it is written, after `&` too: `&three` is `&3`, and a literal of defs is a literal of their values.

```ents
export memory
def three = 3
def less = -three
def letter = 'a'
data cell: *mut [2]u32 = mut [three, three]
func a() -> u32 {
  let r: *u32 = &three
  let s: []u8 = &[three; three]
  let t = &(three, less)
  let u: *i32 = &(less)
  let v: *u8 = &letter
  return r.* + s.len + (t.0 - t.1) as u32 + (u.* + 3) as u32 + v.* as u32
}

test "a def after &" {
  assert a() == 3 + 3 + 6 + 0 + 97
  assert cell[1] == 3
}
```

```ents
def three = 3
def big = 5000000000
def less = -three
func a() -> u32 {
  let r: *u8 = &big
  return 0
}
func b() -> u32 {
  let r = & &three
  return 0
}
func c() -> u32 {
  let r: *mut u32 = &three
  let s: *mut [2]u32 = &[1, three]
  let t: *mut i32 = &(less)
  let u: *mut [2]u32 = &[1, three + 1]
  return 0
}
```

```errors
cannot assign int(5000000000) to u8
'&three' is already a pointer (*int(3)): drop the &
a literal is constant, and a *mut u32 is writable: declare a cell, `data name: *mut u32 = mut 3`, and use its name, or allocate the memory (lib/stack.ents)
a literal is constant, and a *mut [2]u32 is writable: declare a cell, `data name: *mut [2]u32 = mut [1, 3]`, and use its name, or allocate the memory (lib/stack.ents)
a literal is constant, and a *mut i32 is writable: declare a cell, `data name = mut -3`, and use its name, or allocate the memory (lib/stack.ents)
a literal is constant, and a *mut [2]u32 is writable: declare a `data` cell, store the values into it and use its name, or allocate the memory (lib/stack.ents)
```

A branch, or what is taken of a literal, among the elements of an array is an element as any other: its addresses wait with the rest, and its strings meet the type of the array in the order written. Branches that are of two types, or one of which is a value that exists, met their type before.

```ents
func f(c: bool) -> [2]*u32 => [&5, if c { &7 } else { &1 }]
func g(c: bool) -> [2]*u32 => [&9, if c { if c { &5 } else { &4 } } else { &3 }]
func h(c: bool) -> [2]*u32 => [&5, (if c { (&7, 1) } else { (&1, 2) }).0]
func k(c: bool) -> [2]*u32 => [[&5, &3][0], &7]
func m(c: bool) -> [2][2]*u32 => [[&1, &2], if c { [&3, &4] } else { [&5, &6] }]
test "each is where it was picked" { assert f(true)[1].* == 7 && f(false)[1].* == 1 && g(true)[1].* == 5 && h(false)[1].* == 1 && k(true)[0].* == 5 && m(false)[1][0].* == 5 }
```

```ents
func f(c: bool, p: *u32) -> [4]*u32 => [&9, &5, if c { &4 } else { &8 }, p]
func g(c: bool, p: *u32) -> [2]*u32 => [if c { &4 } else { &8 }, p]
func h(c: bool, p: *u32) -> [3]*u32 => [&9, if c { &5 } else { p }, &6]
```

```ents
func f(c: bool) -> [2][]u8 => ["ab", if c { "cd" } else { "ef" }]
func g(c: bool) -> [2][]u8 => ["gh", if c { "ij" } else { "klm" }]
func h(c: bool, s: []u8) -> [3][]u8 => ["no", if c { "pq" } else { s }, "rs"]
func k(c: bool) -> [2]?[]u8 => ["tu", if c { "vw" } else { none }]
```

```ents
type P = (x: *u32, y: u8)
type S = (x: []u8, y: u8)
func f(c: bool, p: P) -> [3]P => [(&1, 2), if c { (&3, 4) } else { (&5, 6) }, p]
func g(c: bool, p: P) -> [3]P => [(&1, 2), if c { (&3, 4) } else { p }, (&5, 6)]
func h(c: bool, p: S) -> [3]S => [("ab", 2), if c { ("cd", 4) } else { p }, ("ef", 6)]
```

The parts of a tuple meet their types one after the other, a string in its turn as any other literal:

```ents
func f() -> (*[2]u8, []u8) => (&[1, 2], "ab")
func g(c: bool) -> (*[2]u8, [2][]u8) => (&[1, 2], ["cd", if c { "ef" } else { "gh" }])
func h() -> (*(u8, []u8), ([]u8, u8), *u8) => (&(1, "ij"), ("kl", 1), &8)
test "each part is its own" { assert f().0[1] == 2 && (f().1[0] ?? 0) == 'a' && (g(false).1[1][0] ?? 0) == 'g' && (h().0.1[1] ?? 0) == 'j' && (h().1.0[0] ?? 0) == 'k' && h().2.* == 8 }
```

## What is written is what is emitted

The code follows the source. A move of a many-pointer is the add that is written, by 0 and by a negative count too. A load has the width of its type and is then converted. Of a statement that is an expression alone, a read by itself is dropped and what is computed stays.

```ents
func f(p: *u16) -> u64 => (p.* to u32) to u64
```

```ents
func a(m: [*]u8) -> u8 => (m + 0)[0]
func b(m: [*]u32) -> u32 => m[0x40000000]
func c(m: [*]mut u32) { m += 0 }
func d(m: [*]u16) -> [*]u16 => m + -1
func e(m: [*]u16) -> [*]u16 => m - -1
```

```ents
type H = (a: u32, b: u32)
data g: *mut H = mut (1, 2)
func sl() -> []u32 => &[1, 2]
func f(x: u32) { g.* = (x, sl()[x] ?? 86) }
```

```ents
data xs = [1:u32, 2, 3, 4]
func f() -> u32 {
  xs[1]
  return 1
}
```

```ents
data xs = [1:u32, 2, 3, 4]
func g() -> u32 => 1
func f(p: *u32, a: u32, b: u32, s: []u32, m: [*]u32) -> u32 {
  xs[1]
  p.*
  a / b
  a + b
  s[a] ?? 7
  m[a]
  m[g()]
  (p.*, g())
  [a / b, 1]
  a < b
  s.len
  s.ptr
  return 1
}
```

```ents
type T = (n: u32, items: [4]u8, q: *[5]u8)
func next() -> u32#3 => 1
func g() -> *T => 8 as *T
func f(p: **[4]u8, t: *T, table: *[3]T, pp: *[2]*[4]u8, h: *(*[4]u8, u8), i: u32#2, m: [*]*[4]u8, k: u32) -> u32 {
  let a = p.*.len
  let b = t.items.len
  let c = t.q.len
  let d = table[next()].items.len
  let e = table[next()].q.len
  let f2 = pp[i].len
  let g2 = h.0.len
  let h2 = g().items.len
  let i2 = g().q.len
  let j = m[k].len
  let l = m[next()].len
  let n = (m + k)[0].len
  return a + b + c + d + e + f2 + g2 + h2 + i2 + j + l + n
}
```

```ents
func g() -> []u8 => "abc"
func h() -> *[3]u8 => "abc"
func k() -> [2]u8 => [1, 2]
func f(c: bool, s: []u8, t: []u8, p: *[3]u8) -> u32 {
  let a = g().len
  let b = h().len
  let d = k().len
  let e = (if c { s } else { t }).len
  let f2 = (if c { p } else { h() }).len
  let g2 = [g().len, 2].len
  let v: u64 = 5
  return a + b + d + e + f2 + g2 + (v to u32)
}
```

```ents
func g() -> u32 => 1
func f(a: u32, b: u32, x: f32) -> u32 {
  a % b
  x to i32
  x within i32
  a as *u8
  (a / b) + g()
  1 / a
  a / 2
  (a as i32) / -1
  a << b
  g() == 2 && a / b == 1
  if a < b { a / b } else { 3 }
  return 1
}
```

```ents
type H = (a: u32, b: u32)
data g: *mut H = mut (1, 2)
func sl() -> []u32 => &[1, 2]
func f(x: u32) { g.* = (x, sl()[x] ?? 86) }
```

```ents
type H = (a: u32, b: u32)
func sl() -> []u32 => &[1, 2]
func f(x: u32) -> u32 {
  let p: H = (1, 2)
  p = (x, sl()[x] ?? 86)
  return p.a + p.b
}
```

```ents
type H = (a: u32, b: u32)
func sl() -> []u32 => &[1, 2]
func f(x: u32) -> H => (sl()[x] ?? 86, x)
```

```ents
type H = (a: u32, b: u32)
func sl() -> []u32 => &[1, 2]
func h(p: H) -> u32 => p.a
func f(x: u32) -> u32 => h((sl()[x] ?? 86, x))
```

```ents
type H = (a: u32, b: u32)
data g: *mut H = mut (1, 2)
func sl() -> []u32 => &[1, 2]
func f(x: u32) { g.* = (sl()[x] ?? 86, x) }
```

```ents
type H = (a: u32, b: u32)
data g: *mut H = mut (1, 2)
func f(x: u32, s: []u32) { g.* = (x, s[x] ?? 86) }
```

```ents
type H = (a: u32, b: u32)
func f(x: u32, s: []u32) -> u32 {
  let p: H = (1, 2)
  p = (x, s[x] ?? 86)
  let (a, b) = (s[x] ?? 86, x)
  return p.a + p.b + a + b
}
```

A body put in at a call sets its parameters and then is one expression: a part like any other, which a register or a place takes as it stands.

```ents
export memory 1
inline func wide(a: i32, b: u8) -> i64 => 1:i64 << 8
inline func two(a: u32, b: u32) -> u32 {
  let c = a + b
  return c * c
}
global g: i32 = 9
type H = (a: i32, b: i64, c: u8)
data h: *mut H = mut (1, 2, 3)
export func stored() {
  h.* = (max(2, 64), wide(g, 1:u8), 1:u8)
}
export func made() -> u32 {
  let p: *H = &(g, wide(g, 1:u8), 1:u8)
  return p.c
}
export func held(x: u32) -> u32 {
  let v: (u32, u32, u8) = (x, two(x, 3), 1:u8)
  let w: (i32, i64, [1]u8) = (max(2, 64), wide(g, 1:u8), [1:u8])
  h.* = (g, wide(g, 2), 2:u8)
  v = (two(x, 1), x, w.2[0])
  return v.1 + v.0
}
test "a body put in is a part" {
  stored()
  assert h.a == 64 && h.b == 256 && h.c == 1
  assert made() == 1
  assert held(2) == 11
  assert h.a == 9 && h.c == 2
}
```

## What the errors say

The sentences for what memory refuses: a literal where an address is wanted, a count that does not fit its array, an operator on a pointer, a typed 0 for a pointer, `mut` and `&` where they do nothing, and a loop over what has no elements.

```ents
def base = 0x40
global bytes: []u8 = (0 as [*]u8, 0)
func a() -> *u8 => (base - 64) as *u8
func b() -> [*]u8 => 0 as [*]u8
```

```errors
cannot cast 0 to [*]u8: a plain pointer is never 0: use ?[*]u8 with none, or a real address such as a data cell (an empty slice is &[])
cannot cast (base - 64) to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
cannot cast 0 to [*]u8: a plain pointer is never 0: use ?[*]u8 with none, or a real address such as a data cell (an empty slice is &[])
```

```ents
func a(p: *[!]u8) -> u32 => p.len
func b(p: [*]u8) -> u32 => p.len
func c(p: *[!]u8) -> u8 => p[0]
```

```errors
*[!]u8 has no .len: its length is found by a scan for its zero, cstr_len(p)
cannot get .len on unbounded array [*]u8 - length is unknown
cannot index *[!]u8: loop over it (for x in p), or make it a slice with cstr(p)
```

```ents
func w(p: *mut (u32, u32)) { p.0 = 1 }
func v(p: *mut [3]u8) { }
func f(x: u32) { w(&(x, 2))
  v("abc") }
data d: *[2]*mut u32 = [&5, &6]
```

```errors
a literal is constant: write `mut 5` for a *mut u32
a literal is constant: write `mut 6` for a *mut u32
argument 1: a literal is constant, and a *mut (u32, u32) is writable: declare a `data` cell, store the values into it and use its name, or allocate the memory (lib/stack.ents)
argument 1: a literal is constant, and a *mut [3]u8 is writable: declare a cell, `data name = mut "abc"`, and use its name, or allocate the memory (lib/stack.ents)
```

```ents
data a @ 20 = 1.5
```

```errors
cannot place a at 20: a f64 is aligned to 8 bytes
```

```ents
func f() -> **u32 => &&5
```

```errors
'&5' is already a pointer (*int(5)): drop the &
```

```ents
func a(p: [3]u32) -> [3]u32 => p.*
```

```errors
cannot use .* on [3]u32: p is the array's value already, so drop the .*
```

```ents
data a: *[2]u8 = [300]
```

```errors
cannot assign int(300) to u8
```

```ents
func a(x: u8) -> u8 {
  let p: *[2]u8 = [x, 1]
  return p[0]
}
```

```errors
a literal is laid out in memory only where written so: write `&[x, 1]` for a *[2]u8
```

```ents
type Ref = (p: *[3]i32, n: u32)
data refs: *[1]Ref = [([1, 2], 3)]
```

```errors
cannot assign 2 elements to *[3]i32
```

```ents
func a(x: u8) -> **[2]u8 => &[x, 1]
```

```errors
an element of **[2]u8 is laid out at compile time: its values must be constants
```

```ents
func a() -> *mut [2]u8 {
  let p: *mut [2]u8 = &[12]
  return p
}
```

```errors
a literal is constant, and a *mut [2]u8 is writable: declare a cell, `data name: *mut [2]u8 = mut [12]`, and use its name, or allocate the memory (lib/stack.ents)
cannot assign 1 element to *mut [2]u8
```

```ents
func a() -> i32 => -&1
func b(x: u8) -> *[2]u8 => & &[2, 3]
```

```errors
'-' needs a number, not *int(1)
'&[2, 3]' is already a pointer (*[2]int(2|3)): drop the &
```

```ents
func a() -> *u8 => 0:u8
```

```errors
cannot assign u8 to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
```

```ents
func a(p: *mut *u8, x: u8) { p.* = (x) }
```

```errors
cannot assign u8 to *u8
```

```ents
func a(p: *[2]u8, q: [2]u8) -> u32 => p & q
```

```errors
'&' cannot be applied to *[2]u8 and [2]u8: a pointer moves by + and - alone
```

```ents
func a(p: *mut [4] [0]f64) {}
```

```errors
*mut [4][0]f64 is a sequence in memory of [0]f64, which has no size: its elements would have no addresses of their own
```

```ents
data d: *mut [3]u8 = [1, 2, 3]
data d: *mut [3]u8 = [1, 2, 3]
```

```errors
a literal is constant: write `mut [1, 2, 3]` for a *mut [3]u8
'd' is already declared
```

```ents
func a(m: [*]u8) -> u32 {
  let acc: u32 = 0
  for j, x in (m, 0) { acc += j }
  return acc
}
```

```errors
cannot iterate over ([*]u8, int(0)): use a count, a slice, or a pointer to a fixed-size array
```

```ents
func a() -> *i64 => & &(1 << 40)
```

```errors
'&(1 << 40)' is already a pointer (*int(1099511627776)): drop the &
cannot assign int(1099511627776) to i32: write a type
```

```ents
func f(x: u32) -> u32 => x
data x = mut f(1)
```

```errors
data value must be a literal (array, string, tuple, or scalar)
mut goes before a literal (an array, a string, a tuple or a constructor), not before f(1)
```

```ents
func f() -> u32 { let t: u32 = 0  for x in [] { t += 1 }  return t }
```

```errors
cannot iterate over [0]int(): use a count, a slice, or a pointer to a fixed-size array
```

```ents
func f(a: *[5]u64, rk: u32#5) -> u32 => &a[rk] as u32
```

```errors
a[rk] as u32 on a u64 drops its high 32 bits: write a[rk] to u32 (a cast binds tighter than &: for the address of a[rk], write (&a[rk]) as u32)
```

```ents
func a() -> *u8 => 'a'
```

```errors
cannot assign 'a' to *u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("a")
```

```ents
func f(s: []u8) -> u32 => s.len
func g() -> *(u32, u32) => &(f([1, 2]), 5)
```

```ents
func g(x: u8) { let p: *mut [2]u8 = &[300, 1] }
```

```errors
a literal is constant, and a *mut [2]u8 is writable: declare a cell, `data name: *mut [2]u8 = mut [300, 1]`, and use its name, or allocate the memory (lib/stack.ents)
cannot assign int(300) to u8
```

```ents
func g(x: u8) { let p: *mut [2]u8 = &[12] }
```

```errors
a literal is constant, and a *mut [2]u8 is writable: declare a cell, `data name: *mut [2]u8 = mut [12]`, and use its name, or allocate the memory (lib/stack.ents)
cannot assign 1 element to *mut [2]u8
```

```ents
func g(x: u8) { let p: *mut [2]u8 = &[x, 1] }
```

```errors
a literal is constant, and a *mut [2]u8 is writable: declare a `data` cell, store the values into it and use its name, or allocate the memory (lib/stack.ents)
```

```ents
data a: *[2]u8 = [300]
```

```errors
cannot assign int(300) to u8
```

```ents
data a: *[2]u8 = [1; 3]
```

```errors
cannot assign 3 elements to *[2]u8
```

```ents
data a: *[2]u8 = [300; 3]
```

```errors
cannot assign int(300) to u8
cannot assign 3 elements to *[2]u8
```

```ents
func g(x: u8) -> *[1](u8, []u8) => &[(x, &[x, 2])]
```

```ents
type Ref = (p: *[3]i32, n: u32)
data refs: *[1]Ref = [([1, 2], 3)]
```

```errors
cannot assign 2 elements to *[3]i32
```

```ents
type S = (a: []u8, n: u32)
func h(x: u8) -> S => S([x], 5)
```

```errors
field a: a literal is laid out in memory only where written so: write `&[x]` for a []u8
```

```ents
type S = (a: *[2]u8, n: u32)
func h(x: u8) -> S => S([x], 5)
```

```errors
field a: cannot assign 1 element to *[2]u8
```

```ents
func h(x: u8) { let p: *[2]u8 = [1] }
```

```errors
cannot assign 1 element to *[2]u8
```

```ents
func h(x: u8) { let p: *[2]u8 = [1; 3] }
```

```errors
cannot assign 3 elements to *[2]u8
```

```ents
func h(x: u8) { let p: [*]u8 = [1, x]
  let q: *[!]u8 = [1, x] }
```

```errors
a literal is laid out in memory only where written so: write `&[1, x]` for a [*]u8
a literal is laid out in memory only where written so: write `&[1, x]` for a *[!]u8
```

```ents
func h(x: u8) { let p: [*]mut u8 = [1, x] }
```

```errors
a literal is constant, and a [*]mut u8 is writable: declare a `data` cell, store the values into it and use its name, or allocate the memory (lib/stack.ents)
```

```ents
func h(x: u8) { let p: *[2]u8 = (([1, x])) }
```

```errors
a literal is laid out in memory only where written so: write `&[1, x]` for a *[2]u8
```

```ents
func h(x: u8) { let p: *(u8, *[2]u8) = &(1, ([x, 2])) }
```

```ents
type S = (a: *[2]u8, n: u32)
func h(x: u8) -> *[2]*[2]u8 => &[if x > 1 { [1, 2] } else { [3, 4] }, [1, 1]]
```

```ents
func h(x: u8) -> *[2]*[2]u8 => &[[x, 2], [1, 1]]
```

```errors
an element of *[2]*[2]u8 is laid out at compile time: its values must be constants
```

```ents
func h(x: u8) -> *[2]*u8 => &[&x, &1]
```

```errors
'x' has no address: a variable is held in registers
```

```ents
func h(x: u8) -> *[2]*(u8, u8) => &[&(x, 1), &(1, 1)]
```

```ents
func a(x: f32) -> u32 => ((x))
```

```errors
cannot assign f32 to u32
```

```ents
func g(p: *u8) -> u32 => 1
func a(x: u8) -> u32 => g((x))
```

```errors
argument 1: cannot assign u8 to *u8
```

```ents
func a(x: (u8, u8)) -> u32 => (x)
```

```errors
cannot assign (u8, u8) to u32
```

```ents
func a(x: []u8) -> *u8 => (x)
```

```errors
cannot assign []u8 to *u8
```

```ents
func a(x: u8) -> *u8 => (x + 1)
```

```errors
cannot assign u8 to *u8
```

```ents
func a() -> *i64 => & &(1 << 40)
```

```errors
'&(1 << 40)' is already a pointer (*int(1099511627776)): drop the &
cannot assign int(1099511627776) to i32: write a type
```

```ents
func a() -> *i64 => &(1 << 40)
```

```ents
func a() -> **i64 => & &(1 << 40)
```

```errors
'&(1 << 40)' is already a pointer (*int(1099511627776)): drop the &
cannot assign int(1099511627776) to i32: write a type
```

```ents
func a() -> **i32 => & &(1 << 40)
```

```errors
'&(1 << 40)' is already a pointer (*int(1099511627776)): drop the &
cannot assign int(1099511627776) to i32: write a type
```

```ents
func a() -> u32 => & &5
```

```errors
'&5' is already a pointer (*int(5)): drop the &
```

```ents
data s: []u32 = [1, 2]
data p: *[1]*u8 = [s.ptr as *u8]
data q: *[2]u32 = [s.len, s.ptr as u32]
global g: [*]u32 = s.ptr
func f() -> u32 => p as u32 + q as u32 + g as u32
```

```ents
func f(m: [*]u16) -> [*]u16 => m + (5:u64)
```

```errors
'+' cannot be applied to [*]u16 and u64
```

```ents
func f(m: [*]u16) -> [*]u16 => m + 1.5
```

```errors
'+' cannot be applied to [*]u16 and float(1.5)
```

```ents
func f(m: [*]u16) -> [*]u16 => m - true
```

```errors
'-' cannot be applied to [*]u16 and bool
```

```ents
func f(m: [*]u16, k: i64) -> [*]u16 => m - k
```

```errors
'-' cannot be applied to [*]u16 and i64
```

```ents
func f(m: [*]u16, k: (u32, u32)) -> [*]u16 => m + k
```

```errors
'+' cannot be applied to [*]u16 and (u32, u32)
```

```ents
func f(m: [*]mut u16, k: f32) { m += k }
```

```errors
'+=' cannot be applied to [*]mut u16 and f32
```

```ents
func f(m: [*]u16, s: []u8) -> [*]u16 => m + s
```

```errors
'+' cannot be applied to [*]u16 and []u8
```

```ents
func f(m: [*]u16, k: u8, j: i16) -> [*]u16 => m + k - j
```

```ents
func f(s: []u8) -> []u8 => s + 1
```

```errors
'+' cannot be applied to []u8 and int(1)
```

```ents
func f(s: []u8, t: []u8) -> u32 => s - t
```

```errors
'-' cannot be applied to []u8 and []u8
```

```ents
func f(s: []u8, p: *u8) -> u32 => p * s
```

```errors
'*' cannot be applied to *u8 and []u8: a pointer moves by + and - alone
```

```ents
func f(s: []u8) -> u32 => 4 & s
```

```errors
'&' cannot be applied to int(4) and []u8
```

```ents
func f(s: []mut u8) { s += 1 }
```

```errors
'+=' cannot be applied to []mut u8 and int(1)
```

```ents
func f(s: []u8, k: u32) -> u32 => k << s
```

```errors
'<<' cannot be applied to u32 and []u8
```

```ents
func f(s: []u8) -> []u8 => -s
```

```errors
'-' needs a number, not []u8
```

```ents
func f(p: [*]u8) -> u32 => p << 1
```

```errors
'<<' cannot be applied to [*]u8 and int(1): a pointer moves by + and - alone
```

```ents
func f(p: [*]u8, k: u32) -> u32 => k >> p
```

```errors
'>>' cannot be applied to u32 and [*]u8: a pointer moves by + and - alone
```

```ents
func f(p: *u8, k: u32) -> u32 => p <<< k
```

```errors
'<<<' cannot be applied to *u8 and u32: a pointer moves by + and - alone
```

```ents
func f(p: [*]mut u8) { p <<= 1 }
```

```errors
'<<=' cannot be applied to [*]mut u8 and int(1): a pointer moves by + and - alone
```

```ents
func f(p: [*]u8, q: [*]u8) -> u32 => p << q
```

```errors
'<<' cannot be applied to [*]u8 and [*]u8: a pointer moves by a number of elements
```

## What a test build checks

A test build checks what the program is otherwise trusted with: a number cast to a plain pointer is not 0, and a global of a pointer type that is declared with no value is set before it is read. These tests pass with the checks in place. What a failing one says is in the reference (12.5), and no example here can state it.

```ents
global gen: *mut u32
global heap: (len: u32, items: [*]mut u32)
data cell: *mut u32 = mut 5
data cells: *mut [2]u32 = mut [5, 6]
func draw() -> u32 => gen.*
test "a part that is no pointer is read before any is set" { assert heap.len == 0 }
test "a global is set before it is read" {
  gen = cell
  heap.items = cells as [*]mut u32
  assert draw() == 5 && heap.items[1] == 6
}
test "what a test sets stays set" { assert draw() == 5 }
```

```ents
func at(x: u32) -> *u8 => x as *u8
func wide(x: u64) -> [*]u8 => x to [*]u8
data d = "abc"
test "a number that is an address" {
  assert at(d as u32 + 1).* == 'b'
  assert wide(0x100000000 + (d as u64))[2] == 'c'
}
test "a constant" { assert ((16 as *u8) as u32) == 16 }
```

```ents
func must(x: u32) -> u32 {
  assert x > 1
  return x
}
inline func first(x: u32) -> u32 {
  assert x > 1
  return x
}
test "asserts of functions that hold" { assert must(2) == 2 && first(3) == 3 }
```

## A many-pointer as a pointer

A `[*]T` is a `*T` where one is wanted, the pointer to the element it points at, as writable as it was or less. `mut` never comes back by a conversion: a read-only many-pointer is no `*mut T`, in a result, a variable or an argument, since that would be a write through read-only data.

```ents
memory 1
data ro = [1:u8, 2]
func c(p: [*]u8) -> *mut u8 => p
func d(p: [*]u8) {
  let w: *mut u8 = p
  w.* = 9
}
func take(w: *mut u8) { w.* = 9 }
func e(p: [*]u8) { take(p) }
```

```errors
cannot assign [*]u8 to *mut u8
cannot assign [*]u8 to *mut u8
argument 1: cannot assign [*]u8 to *mut u8
```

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

## The length and the address of a fixed array are no places

The `.len` of a fixed array is a constant of its type, and its `.ptr` is where it lies. Nothing stores either, so nothing is assigned to one: of an array held by value, of a part of one, and of one that lies in memory. The error names the type of what the length is read of. The value that was to be assigned is checked all the same.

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

```ents
memory 1
data d = mut [1:u8, 2, 3]
global g: [3]u8 = [1, 2, 3]
func f(q: [*]mut u8) {
  let a = [1:u8, 2]
  d.len = 2
  d.ptr = q
  g.len = 1
  a.len += 1
  q.ptr = q
}
```

```errors
cannot assign to .len: the length of *mut [3]u8 is a constant of its type
cannot assign to .ptr: the address of *mut [3]u8 is where it lies, and is not stored
cannot assign to .len: the length of [3]u8 is a constant of its type
cannot assign to .len: the length of [2]u8 is a constant of its type
cannot assign to .ptr: the address of [*]mut u8 is where it lies, and is not stored
```

```ents
memory 1
data d = mut [1:u8, 2, 3]
func f(p: *mut [3]u8) {
  d.len = nope
  p.len += other
}
```

```errors
cannot assign to .len: the length of *mut [3]u8 is a constant of its type
unknown identifier 'nope'
cannot assign to .len: the length of *mut [3]u8 is a constant of its type
unknown identifier 'other'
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
data cells = mut [1:u8, 2, 3]
data held = mut (ptr: 8 as [*]mut u8, len: 0:u32)
test "they are set" {
  assert parts(cells, cells.ptr, (ptr: cells.ptr, len: 9), held) == 3
  assert held.len == 3
}
```

## The length of a place is a constant

Only the type is asked for the length of an array, so the length of a field reached through a pointer, and of a global, is a constant as that of a variable is (reference 2.4). An index computed from it is a constant index, and it sizes a type.

```ents
memory 1
type P = (items: [4]u8, n: u8)
func last(p: *P) -> u8 => p.items[p.items.len - 1]
func sized(p: *P) -> u8 {
  let a: [p.items.len]u8 = [1, 2, 3, 4]
  return a[p.items.len - 1]
}
data d: *P = (items: [5, 6, 7, 8], n: 0)
test "the last element" { assert last(d) == 8 && sized(d) == 4 }
```

```ents known-bug=#884
global g: [4]u8 = [1, 2, 3, 4]
func last() -> u8 => g[g.len - 1]
test "the last element" { assert last() == 4 }
```

## A fill that is only measured

The receiver of `.len` runs, and what it computes counts toward the registers of its function. A fill of a constant number has nothing to run: it is not written, its length is one constant, which folds with what is around it and is a constant index, and it counts for nothing, however long it is.

```ents
def k = 4:u8
export func constants() -> u32 => [0:u8; 100000].len
export func more() -> u32 => [1:u8; 100000].len + [0.5; 70000].len + [true; 60000].len
export func defs() -> u32 => [k; 100000].len
export func sums() -> u32 => [1:u8 + 2; 100000].len
export func casts() -> u32 => [3 as u8; 100000].len
export func sizes() -> u32 => [sizeof(u32); 100000].len
export func folds() -> u32 => [0:u8; 4].len + 1
export func index() -> u8 => [5:u8, 6, 7][[0:u8; 2].len]
test "each is its count" {
  assert constants() == 100000 && more() == 230000 && defs() == 100000
  assert sums() == 100000 && casts() == 100000 && sizes() == 100000
  assert folds() == 5 && index() == 7
}
```

Any other literal that is measured is computed first, and its length is the number its type gives.

```ents
func next() -> u8 => 1
export func calls() -> u32 => [next(), 2].len
export func reads(x: u8) -> u32 => [x; 3].len
export func each() -> u32 => [next(); 3].len
export func nested() -> u32 => [[0:u8, 1]; 3].len
export func tuples() -> u32 => [(0:u8, 1:u8); 3].len
export func typed() -> u32 => ([0; 4]:[4]u8).len + 1
export func listed() -> u32 => [1:u8, 2, 3].len + 1
test "each is its count" {
  assert calls() == 2 && reads(9) == 3 && each() == 3 && nested() == 3
  assert tuples() == 3 && typed() == 5 && listed() == 4
}
```

So such a literal counts as often as it is written out: a call, a read, a literal or a tuple in a fill, and a fill with a type written on it.

```ents
func next() -> u8 => 1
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

```ents
export func typed() -> u32 => ([0; 100000]:[100000]u8).len
```

```errors
function 'typed' needs more than 50000 registers
```

```ents
export func tuples() -> u32 => [(0:u8, 1:u8); 100000].len
```

```errors
function 'tuples' needs more than 50000 registers
```

## A part that is not there, behind a pointer that does not write

An assignment to a part of what a pointer points to is written through the pointer, whether the part is there or not: a field the struct has not, the length of a many-pointer, an index past the end. Where the pointer does not write, that is said too, after what is wrong with the part. The pointer is the nearest one on the way from the part: the one a field is read through, the one or the slice that is indexed, the one that is followed.

```ents
type S = (a: u32, b: u32)
func f(p: *S, s: []i64, m: []mut i64) {
  p.nope = 1
}
```

```errors
no field 'nope' on type *S
cannot write through const pointer — use *mut for mutable access
```

```ents
func f(p: [*]i64) {
  p.len = 3
}
```

```errors
cannot get .len on unbounded array [*]i64 - length is unknown
cannot write through const pointer — use *mut for mutable access
```

```ents
func f(p: [*]i64) {
  p.nope = 3
}
```

```errors
no field 'nope' on type [*]i64
cannot write through const pointer — use *mut for mutable access
```

```ents
func f(p: *[4]i64) {
  p.nope = 3
}
```

```errors
no field 'nope' on type *[4]i64
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: [*]u8)
func f(p: *mut S) {
  p.b.len = 1
}
```

```errors
cannot get .len on unbounded array [*]u8 - length is unknown
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: u32)
func f(p: *S, q: *mut S) {
  p.0 = 1
  p.7 = 1
  q.7 = 1
}
```

```errors
cannot write through const pointer — use *mut for mutable access
invalid tuple index
cannot write through const pointer — use *mut for mutable access
invalid tuple index
```

```ents
type S = (a: u32, b: u32)
func f(p: **S, q: *mut *S) {
  p.*.nope = 1
  q.*.nope = 1
  nope.x = 1
}
```

```errors
no field 'nope' on type *S
cannot write through const pointer — use *mut for mutable access
no field 'nope' on type *S
cannot write through const pointer — use *mut for mutable access
unknown identifier 'nope'
```

```ents
type S = (a: u32, b: [2]u32)
func f(p: *S, q: *mut S) {
  p.b.nope = 1
  p.nope.b = 1
  p.nope[1] = 1
  p.b[7] = 1
}
```

```errors
no field 'nope' on type [2]u32
cannot write through const pointer — use *mut for mutable access
no field 'nope' on type *S
cannot write through const pointer — use *mut for mutable access
no field 'nope' on type *S
index 7 out of bounds for [2]u32
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: [2]u32)
func f(p: *S, q: *mut S) {
  p.nope.b = 1
}
```

```errors
no field 'nope' on type *S
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: [2]u32)
func f(s: []S, m: []mut S) {
  s[0].nope = 1
  m[0].nope = 1
  s.ptr.nope = 1
}
```

```errors
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)
no field 'nope' on type S
cannot write through const slice — use []mut for mutable access
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)
no field 'nope' on type S
no field 'nope' on type [*]S
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: *S)
func f(p: *mut S, t: (u32, *S)) {
  p.b.nope = 1
  t.1.nope = 1
  t.nope = 1
}
```

```errors
no field 'nope' on type *S
cannot write through const pointer — use *mut for mutable access
no field 'nope' on type *S
cannot write through const pointer — use *mut for mutable access
no field 'nope' on type (u32, *S)
```

```ents
func f(p: *[4]i64) {
  p[9] = 1
}
```

```errors
index 9 out of bounds for *[4]i64
cannot write through const pointer — use *mut for mutable access
```

```ents
func f(s: []i64) {
  s[0].nope = 1
}
```

```errors
writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)
no field 'nope' on type i64
cannot write through const slice — use []mut for mutable access
```

```ents
type S = (a: u32, b: [2]u32)
func f(p: *S) {
  p.*.nope = 1
}
```

```errors
no field 'nope' on type S
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: [2]u32)
func f(p: *S) {
  p.b[1].nope = 1
}
```

```errors
no field 'nope' on type u32
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: [2]u32)
func f(p: *S) {
  p.b[7] = 1
}
```

```errors
index 7 out of bounds for [2]u32
cannot write through const pointer — use *mut for mutable access
```

```ents
type S = (a: u32, b: [2]u32)
func f(s: []S, i: u32) {
  if i < s.len { s[i].nope = 1 }
}
```

```errors
no field 'nope' on type S
cannot write through const slice — use []mut for mutable access
```

```ents
type S = (a: u32, b: [2]u32)
func f(s: *[4]S, i: u32) {
  s[1].nope = 1
  s[i & 3].b.nope = 1
  s[9].a = 1
}
```

```errors
no field 'nope' on type S
cannot write through const pointer — use *mut for mutable access
no field 'nope' on type [2]u32
cannot write through const pointer — use *mut for mutable access
index 9 out of bounds for *[4]S
cannot write through const pointer — use *mut for mutable access
```

## A value given to a place that does not write

The value is still checked against what the place holds.

```ents
type S = (a: u32, b: [2]u32)
func f(s: *S) {
  s.* = 1
  s.*.a.b = 1
}
```

```errors
cannot write through const pointer — use *mut for mutable access
cannot assign int(1) to S
no field 'b' on type u32
cannot write through const pointer — use *mut for mutable access
```

## A cast that is refused has its type

A cast that is refused is of the type it casts to all the same, so what it is given to says what is wrong there too. After `&` it says nothing more: the cast binds tighter than the `&`.

```ents
func a(x: (u32, u32)) -> *u8 => x as *i64
```

```errors
cannot cast (u32, u32) to *i64
cannot assign *i64 to *u8
```

```ents
func a(x: bool) -> u8 => x as f64
```

```errors
x as f64 on a bool changes the kind of number: write x to f64
cannot assign f64 to u8
```

```ents
func f(p: *u8) -> u32 => p as f64
```

```errors
cannot cast *u8 to f64: an address is no float — cast through u32, (p as u32) to f64
cannot assign f64 to u32
```

```ents
func f(p: f32) -> *u8 => p as *u32
```

```errors
cannot cast f32 to *u32: an address is no float — cast through u32, (p to u32) as *u32
cannot assign *u32 to *u8
```

```ents
func f(x: bool) -> bool => x as f64
```

```errors
x as f64 on a bool changes the kind of number: write x to f64
cannot assign f64 to bool
```

```ents
func f(x: bool) -> u8 { let y: u8 = (x as f64) + 1
  return y }
```

```errors
x as f64 on a bool changes the kind of number: write x to f64
integer literal at f64: write 1.0
cannot assign f64 to u8
```

```ents
func f(x: f64) -> bool => x as bool
```

```errors
cannot cast f64 to bool: compare it instead (x != 0.0)
```

```ents
func f(x: f64) -> bool => (x as i32) as *u8
```

```errors
x as i32 on an f64 changes the kind of number: write x to i32
cannot assign *u8 to bool
```

```ents
func f(x: u64) -> bool => x as *u8
```

```errors
x as *u8 on a u64 drops its high 32 bits: write x to *u8
cannot assign *u8 to bool
```

```ents
func f(x: (u8, u8)) -> bool => x as u16
```

```errors
cannot cast (u8, u8) to u16
cannot assign u16 to bool
```

```ents
func f(x: *u8) -> bool => x as (u8, u8)
```

```errors
cannot cast *u8 to (u8, u8)
cannot assign (u8, u8) to bool
```

```ents
func f(x: i64) -> bool => x asbits f32
```

```errors
cannot cast i64 to f32 with asbits: asbits needs a float and an integer of the same width
cannot assign f32 to bool
```

## Data with a part that is computed

The value of data is constants: the first part that is computed says so, and a part that is refused has said what is wrong with it.

```ents
func g() -> u8 => 1
data d = [g(), 1.5:u8]
```

```errors
cannot assign float(1.5) to u8
data 'd' is laid out at compile time: its values must be constants
```

```ents
func g() -> u8 => 1
data d = [1.5:u8, g()]
```

```errors
cannot assign float(1.5) to u8
data 'd' is laid out at compile time: its values must be constants
```

```ents
func g() -> u8 => 1
data d = [g(), 2]
```

```errors
data 'd' is laid out at compile time: its values must be constants
```

```ents
func g() -> u8 => 1
data d: *(u8, bool) = (g(), 2)
```

```errors
cannot assign int(2) to bool
```

```ents
data a = [1.5:u32, 2]
data n: *mut (*u32, u8) = mut (a, 1)
```

```errors
cannot assign float(1.5) to u32
cannot assign *[2]u32 to *u32
```

```ents
type P = (x: *u8, y: *u8)
data d: *(a: *u8, b: P, c: *u8) = (a: &1, b: P(&3, &1.5), c: &2)
```

```errors
field y: cannot assign float(1.5) to u8
```

```ents
memory 1
data d = [4294967296:u8]
```

```errors
cannot assign int(4294967296) to u8
```

A slice whose elements are refused has as many as are written, so what asks for their number says nothing more.

```ents
data c: []u8 = [1, true, 3]
data d: []u8 = [true; 3]
func f() -> u8 {
  let a: [c.len]u8 = [1, 2, 3]
  let b: [d.len]u8 = [1, 2, 3]
  return c[2] + d[2] + a[2] + b[2]
}
```

```errors
cannot assign bool to u8
cannot assign bool to u8
```

## A string of another size that is no elements

A string given to a pointer to an array of floats or of bools is refused for what its bytes would be, and for how many there are where that is not the array's size. Given to a many-pointer of floats it is also refused where it is no whole number of them.

```ents
data a: *[128]bool = "abcd"
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
cannot assign a string of 4 bytes to *[128]bool
```

```ents
data a: *[2]f64 = "abcdefgh"
```

```errors
cannot use a string literal as f64 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
cannot assign a string of 8 bytes to *[2]f64
```

```ents
func f() -> *[2]f64 => "abcdefgh"
```

```errors
cannot use a string literal as f64 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
cannot assign a string of 8 bytes to *[2]f64
```

```ents
func f() { let a: *[4]bool = "abcd" }
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

```ents
data a: *[2]f64 = "abcdefghabcdefgh"
```

```errors
cannot use a string literal as f64 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
```

```ents
func f(p: *[3]f32) {}
func g() { f("abc") }
```

```errors
argument 1: cannot use a string literal as f32 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
argument 1: cannot assign a string of 3 bytes to *[3]f32
```

```ents
func f(p: *[3]bool) {}
func g() { f("ab") }
```

```errors
argument 1: cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
argument 1: cannot assign a string of 2 bytes to *[3]bool
```

```ents
data a: *[2][2]bool = "abc"
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
cannot assign a string of 3 bytes to *[2][2]bool
```

```ents
data a: [*]f64 = "abc"
```

```errors
cannot use a string literal as f64 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
cannot assign a string of 3 bytes to [*]f64: it is no whole number of f64 elements
```

```ents
data a: []f64 = "abc"
```

```errors
cannot assign a string literal to []f64 — a string is bytes ([]u8); write the f64 elements as an array literal ([1, 2, 3])
```

```ents
data a: *[2](bool, u8) = "abc"
```

```errors
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
cannot assign a string of 3 bytes to *[2](bool, u8)
```

## A narrow sum is cut where it is read

A sum, a difference, a product or a shift of narrow integers is computed in the register, whatever range its type has, and is cut to its width where its value is read whole: widened, stored in a variable, returned. A cast of a ranged value to a type that holds its range is in range as it is, and so are a bool cast to a wider type or to `u8`, and an unsigned `&` with one operand in range. A cast between two types of one width takes its operand as it is.

```ents
export func a(c: bool, x: u8) -> i32 {
  let v: i32 = 9:u8 + (x & 3)
  return v
}
```

```ents
export func a(c: bool, x: u8) -> i32 {
  let v: i32 = 9:u8 + if c { 7:u8 } else { 10:u8 }
  return v
}
```

```ents
export func a(c: bool, x: u8) -> i32 {
  let v: i32 = 1:u8 + if c { x & 3 } else { x & 7 }
  return v
}
```

```ents
export func a(c: bool, x: u8) -> i32 {
  let v: i32 = if c { 7:u8 } else { 10:u8 } + 1:u8
  return v
}
```

```ents
export func a(c: bool, x: u8) -> i32 {
  let v: i32 = if c { 7:u8 } else { 10:u8 } * 2:u8
  return v
}
```

```ents
export func a(c: bool, x: u8) -> i32 {
  let v: i32 = max(7:u8, x & 3) + 1:u8
  return v
}
```

```ents
export func a(c: bool, x: u8) -> i32 {
  let s = 9:u8 + (x & 3)
  let v: i32 = s
  return v
}
```

```ents
export func a(c: bool, x: u8) -> u32 {
  return 9:u8 + (x & 3)
}
```

```ents
export func a(c: bool, x: u8) -> u32 {
  return (x & 3) * 2
}
```

```ents
export func a(c: bool, x: u16) -> u32 {
  return 9:u16 + (x % 100)
}
```

```ents
export func a(x: u32, y: i8) -> i8 {
  return (x to u8) as i8 | 127:i8
}
```

```ents
export func a(x: i8, y: i8) -> i16 {
  return (x == y) as i16
}
```

```ents
export func a(x: i8, y: i8) -> i8 {
  return (x == y) as i8
}
```

```ents
export func a(x: u8, y: i8) -> i32 {
  return (x + 1) as i8
}
```

```ents
export func a(x: u8, y: i8) -> u32 {
  return (y + 1) as u8
}
```

```ents
export func a(x: u16, y: i8) -> u32 {
  return (x & 15) as u8
}
```

```ents
export func a(x: u32, y: i8) -> u32 {
  return (x & 15) as u8
}
```

```ents
export func a(x: u64, y: i8) -> u32 {
  return (x % 100) as u8
}
```

```ents
export func a(x: u8, y: i8) -> i32 {
  return ((x & 15) as i8) + y
}
```

```ents
export func a(x: u8, y: i16) -> i32 {
  return (y as i8) as i16
}
```

```ents
export func a(x: u32#200, y: i16) -> u32 {
  return (x as u8) + 1
}
```

```ents
export func a(x: u32#200, y: i16) -> i32 {
  return x as i8
}
```

```ents
export func a(x: u32#100, y: i16) -> i32 {
  return x as i8
}
```

```ents
export func a(x: u8, y: u8) -> u32 {
  return (x + 1) & y
}
```

```ents
export func a(x: i8, y: i8) -> i32 {
  return (x + 1) & y
}
```

```ents
export func a(x: u8, y: u8) -> u32 {
  return y & (x + 1)
}
```

```ents
export func a(x: u8, y: u8) -> u32 {
  return (x + 1) | y
}
```

```ents
export func a(x: u16, y: u16) -> u32 {
  return ((x * 3) & y) + 1
}
```

```ents
export func a(x: u8, y: u8) -> u32 {
  let v = max(x, x) - 10 & y
  return v
}
```

## A loop over a range that has a start

A range that has a start is walked by the index of its elements in what it is a range of: from the start, one element a pass, until the index is the end, and not at all where the two are the same. Each element is at the address of the whole plus the index times its size, so no pointer is stepped. An index the loop names counts from 0: it is the walk's index less the start, which is kept where the body changes the variable it is written with. An address or a start that is more than a variable or a constant is computed once, before the loop.

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for v in p[2..5] { acc += v as u32 }
  return acc
}
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, v in p[2..5] { acc += v as u32 + i }
  return acc
}
```

```ents
func a(p: *[8]u32, n: u32) -> u32 {
  let acc: u32 = 0
  for v in p[2..5] { acc += v }
  return acc
}
```

```ents
func a(p: *[8]u32, n: u32#4) -> u32 {
  let acc: u32 = 0
  for v in p[n..5] { acc += v }
  return acc
}
```

```ents
func a(p: *[8]u32) -> u32 {
  let acc: u32 = 0
  for &v in p[2..5] { acc += v.* }
  return acc
}
```

```ents
data d = [1:u16, 2, 3, 4]
func a() -> u32 {
  let acc: u32 = 0
  for v in d[1..3] { acc += v as u32 }
  return acc
}
```

```ents
func a(p: *[8]u32) -> u32 {
  let acc: u32 = 0
  for v in p[2..] { acc += v }
  return acc
}
```

```ents
func a(p: *[8]u32) -> u32 {
  let acc: u32 = 0
  for v in p[3..3] { acc += v }
  return acc
}
```

```ents
type S = (a: u32, b: [4]u16)
func a(p: *S) -> u32 {
  let acc: u32 = 0
  for v in p.b[1..3] { acc += v as u32 }
  return acc
}
```

```ents
func a(p: *[8]u32) -> u32 {
  let acc: u32 = 0
  for v in p[2..5] { if v == 3 { break }
    acc += v }
  return acc
}
```

```ents
func a(p: *[8]u32, n: u32#4) -> u32 {
  let acc: u32 = 0
  for v in p[n..5] { acc += v
    n = 1 }
  return acc
}
```

```ents
func g() -> *[8]u32 => g()
func a() -> u32 {
  let acc: u32 = 0
  for v in g()[1..3] { acc += v }
  return acc
}
```

```ents
func a(s: []u32, n: u32) -> u32 {
  let acc: u32 = 0
  if n < s.len { for v in s[n..] { acc += v } }
  return acc
}
```

```ents
func a(p: *[8]u32, n: u32#4) -> u32 {
  let acc: u32 = 0
  for _ in p[n..5] { acc += 1 }
  return acc
}
```

```ents
global gp: *[8]u32
func a(n: u32#4) -> u32 {
  let acc: u32 = 0
  for v in gp[n..6] { acc += v }
  return acc
}
```

```ents
func g() -> u32#4 => 2
func a(p: *[8]u32) -> u32 {
  let acc: u32 = 0
  for v in p[g()..6] { acc += v }
  return acc
}
```

```ents
func a(p: *[8]u32, q: *[8]u32) -> u32 {
  let acc: u32 = 0
  for v in p[1..3] { for w in q[2..4] { acc += v * w } }
  return acc
}
```

```ents
data d = [1:u32, 2, 3, 4, 5, 6, 7, 8]
func a(p: *[8]u32, n: u32#4) -> u32 {
  let acc: u32 = 0
  for i, v in p[n..5] { acc += v + i
    n = 1 }
  return acc
}
func b(p: *[8]u32) -> u32 {
  let acc: u32 = 0
  for &v in p[2..5] { acc += v.* }
  for v in p[3..3] { acc += 100 }
  for v in p[7..] { acc += v * 10 }
  return acc
}
func c(s: []u32, n: u32) -> u32 {
  let acc: u32 = 0
  if n < s.len { for i, v in s[n..] { acc += v * (i + 1) } }
  return acc
}
func e(p: *mut [8]u32) {
  for &v in p[1..4] { v.* += 1 }
}
data w = mut [1:u32, 2, 3, 4, 5, 6, 7, 8]
test "ranges are walked" {
  assert a(d, 3) == 4 + 5 + 0 + 1
  assert a(d, 0) == 15 + 10
  assert b(d) == 3 + 4 + 5 + 80
  assert c(d, 6) == 7 + 16
  assert c(d, 8) == 0
  e(w)
  assert w[0] == 1 && w[1] == 3 && w[3] == 5 && w[4] == 5
}
```

```ents
type S = (a: u8, b: [6]u16)
data d: *S = (a: 1, b: [10, 20, 30, 40, 50, 60])
func a(p: *S, n: u32#3) -> u32 {
  let acc: u32 = 0
  for v in p.b[n..4] { acc += v as u32
    if v == 30 { continue }
    acc += 1 }
  for i, v in p.b[2..] { if i == 3 { break }
    acc += v as u32 }
  return acc
}
test "a range of an array in a struct" {
  assert a(d, 1) == 20 + 1 + 30 + 40 + 1 + 30 + 40 + 50
}
```

A range from the start of the whole, and one whose end is written as its start plus a count, is its first address and that count, walked as a slice is.

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for v in p[..5] { acc += v as u32 }
  return acc
}
```

```ents
func a(s: []u8) -> u32 {
  let acc: u32 = 0
  for v in s[0..] { acc += v as u32 }
  return acc
}
```

```ents
func a(p: *[8]u32, n: u32#4) -> u32 {
  let acc: u32 = 0
  for v in p[n..n + 2] { acc += v }
  return acc
}
```

## The variables of a loop that is refused

A loop that is refused still declares its variables, so that its body says what is wrong in it and nothing more. An index, where one is written, is a `u32`, whatever the loop is over. A range whose bounds are refused is still a range of its elements: the variable is one of them, or the address of one. What is refused another way counts, as far as its variables go: it has one variable, a `u32`, and no elements to take the address of.

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, v in p[32..5] { acc += nope + i }
  return acc
}
```

```errors
range 32..5 is out of bounds for *[8]u8
unknown identifier 'nope'
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, v in nope { acc += zip + i + v }
  return acc
}
```

```errors
unknown identifier 'nope'
a count loop has one variable: for v in n counts, and an index is for an element loop over an array or slice
unknown identifier 'zip' — did you mean 'i'?
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for acc in 3 { acc += zip }
  for i, v in 3 { acc += zip + i + v }
  return acc
}
```

```errors
'acc' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)
cannot assign to 'acc': a loop variable is read-only: copy it into a let to change it
unknown identifier 'zip' — did you mean 'p'?
a count loop has one variable: for v in n counts, and an index is for an element loop over an array or slice
unknown identifier 'zip' — did you mean 'i'?
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, v in p[32..5] { let k: u8 = i
    v = 1 }
  return acc
}
```

```errors
range 32..5 is out of bounds for *[8]u8
cannot assign u32 to u8
cannot assign to 'v': a loop variable is read-only: copy it into a let to change it
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, acc in p[32..5] { acc += v as u32 + i }
  return acc
}
```

```errors
range 32..5 is out of bounds for *[8]u8
'acc' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)
cannot assign to 'acc': a loop variable is read-only: copy it into a let to change it
unknown identifier 'v' — did you mean 'i'?
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, v in 3 { let k: u8 = i
    let m: bool = v }
  return acc
}
```

```errors
a count loop has one variable: for v in n counts, and an index is for an element loop over an array or slice
cannot assign u32 to u8
cannot assign u32#3 to bool
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, v in nope { let k: u8 = i
    let m: bool = v }
  for i, v in 1.5 { let k: u8 = i
    let m: bool = v }
  for i, v in p[32..5] { let m: bool = v }
  return acc
}
```

```errors
unknown identifier 'nope'
a count loop has one variable: for v in n counts, and an index is for an element loop over an array or slice
cannot assign u32 to u8
cannot assign u32 to bool
cannot iterate over float(1.5): use a count, a slice, or a pointer to a fixed-size array
cannot assign u32 to u8
range 32..5 is out of bounds for *[8]u8
cannot assign u8 to bool
```

```ents
func a(p: *[8]u8) -> u32 {
  let acc: u32 = 0
  for i, acc in p[32..5] { acc += 1 }
  for i, acc in p[32..5] { acc += zip }
  for i, acc in p[32..5] { acc = zip }
  for i, acc in p { acc += zip }
  return acc
}
```

```errors
range 32..5 is out of bounds for *[8]u8
'acc' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)
cannot assign to 'acc': a loop variable is read-only: copy it into a let to change it
range 32..5 is out of bounds for *[8]u8
'acc' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)
cannot assign to 'acc': a loop variable is read-only: copy it into a let to change it
unknown identifier 'zip' — did you mean 'i'?
range 32..5 is out of bounds for *[8]u8
'acc' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)
cannot assign to 'acc': a loop variable is read-only: copy it into a let to change it
unknown identifier 'zip' — did you mean 'i'?
'acc' is already declared: a loop variable cannot reuse the name of a variable in scope (first declared at 2:7)
cannot assign to 'acc': a loop variable is read-only: copy it into a let to change it
unknown identifier 'zip' — did you mean 'i'?
```

```ents
func a(p: *[8]u8, q: (u8, u8)) -> u32 {
  let acc: u32 = 0
  for i, v in q { let k: u8 = i
    let m: bool = v }
  for i, v in true { let k: u8 = i
    let m: bool = v }
  return acc
}
```

```errors
cannot iterate over (u8, u8): use a count, a slice, or a pointer to a fixed-size array
cannot assign u32 to u8
a count loop has one variable: for v in n counts, and an index is for an element loop over an array or slice
a loop count must be an integer of at most 32 bits, not bool
cannot assign u32 to u8
cannot assign u32 to bool
```

```ents
func a(p: *[8]u8, q: *mut [8]u16) -> u32 {
  let acc: u32 = 0
  for &v in nope { let m: bool = v }
  for i, &v in nope { let m: bool = v }
  for &v in p[32..5] { let m: bool = v }
  for i, &v in q[32..5] { let m: bool = v
    let k: bool = i }
  for v in q[..nope] { let m: bool = v }
  for v in q[1.5..2] { let m: bool = v }
  return acc
}
```

```errors
unknown identifier 'nope'
a count loop has no elements to take the address of: for v in n counts
cannot assign u32 to bool
unknown identifier 'nope'
a count loop has one variable: for v in n counts, and an index is for an element loop over an array or slice
cannot assign u32 to bool
range 32..5 is out of bounds for *[8]u8
cannot assign *u8 to bool
range 32..5 is out of bounds for *mut [8]u16
cannot assign *mut u16 to bool
cannot assign u32 to bool
unknown identifier 'nope'
cannot assign u32 to bool
a range bound must be an integer of at most 32 bits, not float(1.5)
cannot assign u32 to bool
```

## A literal in a literal says what it is given to

A message of a literal that is an argument or a field begins with which it is (`argument 1: `, `field a: `). A literal among its elements, an array or a string, begins what it says the same way, as it is a part of what was given. An element that is no literal is refused as itself, with no such beginning.

```ents
func f(p: *[1][]i16) -> u32 => p[0].len
func g() -> u32 => f(&["ab"])
```

```errors
argument 1: cannot assign a string literal to []i16 — a string is bytes ([]u8); write the i16 elements as an array literal ([1, 2, 3])
```

```ents
func f(p: *[2][]i16) -> u32 => p[0].len
func g() -> u32 => f(&["ab", "cd"])
```

```errors
argument 1: cannot assign a string literal to []i16 — a string is bytes ([]u8); write the i16 elements as an array literal ([1, 2, 3])
argument 1: cannot assign a string literal to []i16 — a string is bytes ([]u8); write the i16 elements as an array literal ([1, 2, 3])
```

```ents
func f(p: [][]i16) -> u32 => p.len
func g() -> u32 => f(&["ab", "cd"])
```

```errors
argument 1: cannot assign a string literal to []i16 — a string is bytes ([]u8); write the i16 elements as an array literal ([1, 2, 3])
argument 1: cannot assign a string literal to []i16 — a string is bytes ([]u8); write the i16 elements as an array literal ([1, 2, 3])
```

```ents
func f(p: *[1][1][]i16) -> u32 => 1
func g() -> u32 => f(&[["ab"]])
```

```errors
argument 1: cannot assign a string literal to []i16 — a string is bytes ([]u8); write the i16 elements as an array literal ([1, 2, 3])
```

```ents
func f(p: *[1][]bool) -> u32 => 1
func g() -> u32 => f(&["ab"])
```

```errors
argument 1: cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

```ents
type S = (a: *[1][]i16, n: u32)
func g() -> u32 { let s: S = S(a: &["ab"], n: 1)
  return s.n }
```

```errors
field a: cannot assign a string literal to []i16 — a string is bytes ([]u8); write the i16 elements as an array literal ([1, 2, 3])
```

```ents
func f(n: u32, p: *[1]*[2]i16) -> u32 => n
func g() -> u32 => f(1, &["ab"])
```

```errors
argument 2: cannot assign a string of 2 bytes to *[2]i16
```

```ents
func f(p: *[1][]f32) -> u32 => p[0].len
func g() -> u32 => f(&["ab"])
```

```errors
argument 1: cannot assign a string literal to []f32 — a string is bytes ([]u8); write the f32 elements as an array literal ([1, 2, 3])
```

```ents
func f(p: *[1][3]u8) -> u32 => 1
func g() -> u32 => f(&[[1, 2]])
```

```errors
argument 1: cannot assign 2 elements to [3]u8
```

```ents
func f(p: *[1]*[4]u8) -> u32 => 1
func g() -> u32 => f(&["ab"])
```

```errors
argument 1: cannot assign a string of 2 bytes to *[4]u8
```

```ents
func f(p: *[2]u16) -> u32 => 1
func g() -> u32 => f(&["ab"])
```

```errors
argument 1: cannot use a string literal among u16 elements — a string is bytes ([]u8); write the u16 elements as an array literal ([1, 2, 3])
```

```ents
type P = (x: u8, y: u8)
func f(p: *[1]P) -> u32 => 1
func g() -> u32 => f(&[(1, 2, 3)])
```

```errors
cannot assign (int(1), int(2), int(3)) to P
```

```ents
func f(p: *[1][]u8) -> u32 => 1
func g() -> u32 => f(&[[]])
```

```ents
func f(p: *[1][2]bool) -> u32 => 1
func g() -> u32 => f(&["ab"])
```

```errors
argument 1: cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
```

## The address of what is refused

What is refused inside the operand of `&` is said there, and the `&` says nothing more of a value it never saw. Three kinds of operand have their type whatever they are of, a cast, a comparison and a `sizeof`, so `&` refuses them as the values they would have been: none has an address. One cast is taken as meant: `&p[1] as u32` is `&(p[1] as u32)`, a cast of a place, and where anything in it is refused the `&` says nothing more, as the cast or the place has said what is wrong.

```ents
func a(a: u8) -> *u8 => &(v as u8)
```

```errors
unknown identifier 'v' — did you mean 'a'?
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: u8) -> *u8 => &v as u8
```

```errors
unknown identifier 'v' — did you mean 'a'?
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: f32) -> *u8 => &(a as u8)
```

```errors
a as u8 on an f32 changes the kind of number: write a to u8
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: u8) -> *u8 => &(nope(a) as u8)
```

```errors
unknown identifier 'nope'
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: u8) -> u32 => &(v to u32) as u32
```

```errors
unknown identifier 'v' — did you mean 'a'?
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: (u8, u8)) -> *u8 => &(a as u8)
```

```errors
cannot cast (u8, u8) to u8
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(p: *u8) -> u32 { let q: *u16 = &(p.* as u16)
  let r = &(zip as u16)
  return 1 }
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
unknown identifier 'zip' — did you mean 'p'?
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: u8) -> *u8 => &a as bool
```

```errors
cannot cast u8 to bool: compare it instead (a != 0)
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(p: *[4]f32) -> u32 => &p[1] as u32
```

```errors
p[1] as u32 on an f32 changes the kind of number: write p[1] to u32 (a cast binds tighter than &: for the address of p[1], write (&p[1]) as u32)
```

```ents
func a(p: *[4]u8) -> bool => &p[1] as bool
```

```errors
cannot cast u8 to bool: compare it instead ((p[1]) != 0) (a cast binds tighter than &: for the address of p[1], write (&p[1]) as bool)
```

```ents
func a(p: *[4]u64, q: *[4]u8) -> u32 { let x: u32 = &p[1] as u32
  let y = &q[9] as u32
  let z = &(p[1] as u32) as u32
  return x }
```

```errors
p[1] as u32 on a u64 drops its high 32 bits: write p[1] to u32 (a cast binds tighter than &: for the address of p[1], write (&p[1]) as u32)
index 9 out of bounds for *[4]u8
p[1] as u32 on a u64 drops its high 32 bits: write p[1] to u32
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(p: *[4]u64) -> u32 => &p[1] as u32 + 1
```

```errors
p[1] as u32 on a u64 drops its high 32 bits: write p[1] to u32 (a cast binds tighter than &: for the address of p[1], write (&p[1]) as u32)
```

```ents
type S = (a: u8, b: u32)
func a(p: *S, s: []u8, t: (u8, u8)) -> u32 { let x = &p.zip as u32
  let y = &s[1] as u32
  let z = &t.5 as u32
  let w = &p.b as u8
  return 1 }
```

```errors
no field 'zip' on type *S
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
index 1 on []u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
invalid tuple index
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
& requires a literal, a value in memory, or an element of an array, slice or many-pointer (a cast binds tighter than &: for the address of p.b, write (&p.b) as u8)
```

```ents
func a(a: u8) -> *u8 => &(nope + 1)
```

```errors
unknown identifier 'nope'
```

```ents
func a(a: u8) -> *u8 => &sizeof(Nope)
```

```errors
unknown type 'Nope'
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: u8) -> *u8 => &(nope == 1)
```

```errors
unknown identifier 'nope'
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

```ents
func a(a: u8) -> *u8 => &abs(nope)
```

```errors
unknown identifier 'nope'
```

```ents
func a(a: u8) -> *u8 => &(a as bool)
```

```errors
cannot cast u8 to bool: compare it instead (a != 0)
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

An index that was refused leaves a place that is somewhere, so its address has its type, and so has that of a part of it. It writes where the pointer that the place is reached through does.

```ents
type T = (a: [4]u8, n: u32, t: (u8, u16), q: *mut [2]u32, m: [2][3]u8)
type L = (len: u32, ptr: u32)
func whole(p: *[2]T) -> u32 {
  let x = &p[63].a
  return x.len + (&p[63].t).1
}
func part(p: *[2]T) -> *u8 => &p[63].n
func deeper(p: *mut [2]T) -> *mut u8 => &p[63].t.1
func reads(p: *[2]T) -> *mut u32 => &p[63].n
func through(p: *[2]T) -> *u8 => &p[63].q[1]
func an_address(p: *[2]T) -> *u8 => &p[63].q
func a_field(p: *[2]L) -> *u8 => &p[63].len
func ranged(p: *[2]T) -> []u8 => p[0].m[9][0..2]
func too_far(p: *[2]T) -> []u8 => p[0].m[9][0..9]
```

```errors
index 63 out of bounds for *[2]T
index 63 out of bounds for *[2]T
index 63 out of bounds for *[2]T
cannot assign *u32 to *u8
index 63 out of bounds for *mut [2]T
cannot assign *mut u16 to *mut u8
index 63 out of bounds for *[2]T
cannot assign *u32 to *mut u32
index 63 out of bounds for *[2]T
cannot assign *mut u32 to *u8
index 63 out of bounds for *[2]T
cannot assign **mut [2]u32 to *u8
index 63 out of bounds for *[2]L
cannot assign *u32 to *u8
index 9 out of bounds for [2][3]u8
index 9 out of bounds for [2][3]u8
range 0..9 is out of bounds for *[3]u8
```

An array in memory whose element is given to `&` is the pointer to it that it is there, also where the index is refused.

```ents
type T = (a: [4]u8, m: [2][3]u8)
func f(p: *T, q: *mut T) {
  let a = &p.a[9]
  let b = &q.m[1][9]
  let c = p.a[9]
}
```

```errors
index 9 out of bounds for *[4]u8
index 9 out of bounds for *mut [3]u8
index 9 out of bounds for [4]u8
```

## The length and the address in a slice have no address

They are parts of one value, wherever the slice lies. A field of a struct that has one of these names is a field.

```ents
type T = (n: u32, s: []mut u8)
type L = (len: u32, ptr: u32)
func f(w: *mut [2]T, p: *[]u8, o: *[2]*[3]u8, l: *mut L) {
  let a = &w[1].s.len
  let b = &w[1].s.ptr
  let c = &p.*.len
  let d = &p.*.ptr
  let e = &o[0].len
  let g = &o[0].ptr
  let h = &l.len
  h.* = l.ptr
}
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
'w[1].s.ptr' is already a pointer ([*]mut u8): drop the &
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
'p.*.ptr' is already a pointer ([*]u8): drop the &
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
'o[0].ptr' is already a pointer ([*]u8): drop the &
```

## What a pointer compares with

A pointer compares with a pointer of its own type alone, by its address: `==` and `!=` for any, and the order of the addresses for two many-pointers. One that writes compares with one that does not. Two of other types, and a pointer with a number, compare as numbers, which the message shows how to write. Only a many-pointer is ordered: `<` on two plain pointers, two pointers to arrays or two terminated arrays is refused, even of one type. A slice compares with `==` and `!=` only, with a slice of its type, and a pointer is no slice.

```ents
func f(p: *u8, q: *u16) -> bool => p < q
```

```errors
'<' cannot be applied to *u8 and *u16: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)
```

```ents
func f(p: *u8, q: *u8) -> bool => p < q
```

```errors
'<' cannot be applied to *u8 and *u8: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)
```

```ents
func f(p: [*]u8, q: [*]u16) -> bool => p < q
```

```errors
'<' cannot be applied to [*]u8 and [*]u16: pointers of two types compare as numbers, (p as u32) < (q as u32)
```

```ents
func f(p: [*]u8, q: [*]u16) -> bool => p == q
```

```errors
'==' cannot be applied to [*]u8 and [*]u16: pointers of two types compare as numbers, (p as u32) == (q as u32)
```

```ents
func f(p: *u8, q: *u16) -> bool => p != q
```

```errors
'!=' cannot be applied to *u8 and *u16: pointers of two types compare as numbers, (p as u32) != (q as u32)
```

```ents
func f(p: *u8, q: [*]u8) -> bool => p >= q
```

```errors
'>=' cannot be applied to *u8 and [*]u8: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) >= (q as u32)
```

```ents
func f(p: *[4]u8, q: *[4]u8) -> bool => p <= q
```

```errors
'<=' cannot be applied to *[4]u8 and *[4]u8: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) <= (q as u32)
```

```ents
func f(p: []u8, q: []u8) -> bool => p < q
```

```errors
'<' cannot be applied to []u8 and []u8: a slice compares with == and != only
```

```ents
func f(p: *u8, q: u32) -> bool => p == q
```

```errors
'==' cannot be applied to *u8 and u32: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n
```

```ents
func f(p: *u8) -> bool => p == 0
```

```errors
'==' cannot be applied to *u8 and int(0): a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n
```

```ents
func f(p: [*]u8, q: u32) -> bool => p > q
```

```errors
'>' cannot be applied to [*]u8 and u32: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) > n
```

```ents
func f(p: *[!]u8, q: *[!]u8) -> bool => p < q || p == q
```

```errors
'<' cannot be applied to *[!]u8 and *[!]u8: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)
```

```ents
func f(p: *mut u8, q: *u8) -> bool => p == q
```

```ents
func f(p: [*]mut u8, q: [*]u8) -> bool => p > q
```

```ents
func f(p: []u8, q: *[2]u8) -> bool => p == q
```

```errors
'==' cannot be applied to []u8 and *[2]u8: a pointer is no slice: compare p[..] == s
```

```ents
func f(a: *u8, b: *u16, c: [*]u8, n: u32) -> bool => a < b || a == n || c > n || a <= a
```

```errors
'<' cannot be applied to *u8 and *u16: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) < (q as u32)
'==' cannot be applied to *u8 and u32: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n
'>' cannot be applied to [*]u8 and u32: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) > n
'<=' cannot be applied to *u8 and *u8: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) <= (q as u32)
```

```ents
func f(s: []u8, t: []u16, n: u32) -> bool => s == t || s == n || s == 0 || s < n
```

```errors
'==' cannot be applied to []u8 and []u16
'==' cannot be applied to []u8 and u32
'==' cannot be applied to []u8 and int(0)
'<' cannot be applied to []u8 and u32: a slice compares with == and != only
```

```ents
func f(p: *u8, x: f32) -> bool => p == x || p == true || p < 1.5 || 0 == p
```

```errors
'==' cannot be applied to *u8 and f32: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n
'==' cannot be applied to *u8 and bool: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n
'<' cannot be applied to *u8 and float(1.5): a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) < n
'==' cannot be applied to int(0) and *u8: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) == n
```

```ents
func f(p: [*]u8, q: [*]mut u8, r: *[!]u8) -> bool => p < q && q >= p && p != q && r == r
```

```ents
func f(p: *(u8, u8), q: *(u8, u8)) -> bool => p == q && p.0 == q.0
```

## A string next to a number

A string is bytes in memory, never a character: next to a number its value would be its address. An operator with a string literal on one side and what is no address on the other is refused as that, and so is a string of one character, or of one byte, given to a place of an integer type: the message shows the character in single quotes, or the byte as a number. A single-quoted literal is a codepoint, never a string: compared with an address it is refused the same way round. An element of a literal is not told so.

```ents
func f(c: u8, d: u32) -> bool => c == "a" || "ab" == d || c < "\n" || d != "é"
```

```errors
'==' cannot be applied to u8 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('a')
'==' cannot be applied to a string and u32 — a string is bytes in memory, not a character
'<' cannot be applied to u8 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('\n')
'!=' cannot be applied to u32 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('é')
```

```ents
func f(c: u8, x: f32) -> u32 => c + "a" + 1
```

```errors
'+' cannot be applied to u8 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('a')
```

```ents
func f(c: bool) -> bool => c == "a" || "a" == "b"
```

```errors
'==' cannot be applied to bool and a string — a string is bytes in memory, not a character: a character is written in single quotes ('a')
```

```ents
func f(c: u8) -> u8 { let d: u8 = c
  d += "a"
  return d << "a" }
```

```errors
cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('a')
'<<' cannot be applied to u8 and a string — a string is bytes in memory, not a character: a character is written in single quotes ('a')
```

```ents
func g(c: u8, d: i64) -> u8 => c
func f(c: u8) -> u8 { let d: u8 = "a"
  let e: u32 = "ab"
  let h: u16 = "é"
  let i: i8 = x"ff"
  let j: f32 = "a"
  let k: bool = "a"
  global_c = "\n"
  return g("a", "'") + g(1, "ab") }
global global_c: u8 = "z"
```

```errors
cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('z')
cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('a')
cannot assign *[2]u8 to u32
cannot assign *[2]u8 to u16 — a string is bytes in memory, not a character: a character is written in single quotes ('é')
cannot assign *[1]u8 to i8 — a string is bytes in memory, not a character; write its byte as a number (255)
cannot assign *[1]u8 to f32
cannot assign *[1]u8 to bool
cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('\n')
argument 1: cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('a')
argument 2: cannot assign *[1]u8 to i64 — a string is bytes in memory, not a character: a character is written in single quotes ('\'')
argument 2: cannot assign *[2]u8 to i64
```

```ents
type S = (a: u8, b: u32)
func f() -> S => S("a", b: "b")
func g() -> [2]u8 => ["a", "b"]
func h() -> (u8, u8) => ("a", 2)
```

```errors
field a: cannot assign *[1]u8 to u8 — a string is bytes in memory, not a character: a character is written in single quotes ('a')
field b: cannot assign *[1]u8 to u32 — a string is bytes in memory, not a character: a character is written in single quotes ('b')
cannot assign *[1]u8 to u8
cannot assign *[1]u8 to u8
```

```ents
func f(p: *[1]u8, s: []u8, q: [*]u8) -> bool => p == 'a' || 'b' != s || q < ('c') || p == '\n' || s == '"'
```

```errors
'==' cannot be applied to *[1]u8 and 'a' — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("a")
'!=' cannot be applied to 'b' and []u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("b")
'<' cannot be applied to [*]u8 and 'c' — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("c")
'==' cannot be applied to *[1]u8 and '\n' — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("\n")
'==' cannot be applied to []u8 and '"' — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("\"")
```

```ents
func f(p: *[1]u8, c: u8) -> bool => c == 'a' || p.* == ['a']
```

```errors
'==' cannot be applied to [1]u8 and [1]int(97)
```

## A memory size that is refused

A memory of no pages holds no pointer and no slice, and a program that has either is told to write `memory 1`. A size that is refused, negative or more than 65536 pages, is no size of 0: nothing more is said of it.

```ents
func f(p: *u8) -> u8 => p.*
export memory 70000
```

```errors
memory size 70000 is more than 65536 pages, the 4 GiB a 32-bit memory addresses
```

```ents
func f(p: *u8) -> u8 => p.*
memory -1
```

```errors
memory size -1 is negative: a size is a number of pages
```

```ents
func f(p: *u8) -> u8 => p.*
memory 0
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
func f(p: *u8) -> u8 => p.*
memory 0
memory 2
```

```errors
memory is already declared: a program has one memory declaration at most (first declared at 2:1)
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

```ents
data d = [1:u8, 2]
memory 65537
```

```errors
memory size 65537 is more than 65536 pages, the 4 GiB a 32-bit memory addresses
```

```ents
func f(s: []u8) -> u32 => s.len
memory -0
```

```errors
pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`
```

## A global that holds an address as a number

The address of data is known when the program is compiled, so a global holds it as a constant: as the pointer, as its 32 bits, and as a number of 64 bits that the 32 are widened to, with their sign where they are an `i32`.

```ents
data table = [1:u8, 2]
global start: i64 = table as u32
export func f() -> i64 => start
```

```ents
data table = [1:u8, 2]
global start: u32 = table as u32
export func f() -> u32 => start
```

```ents
data table = [1:u8, 2]
global start: u64 = (table as u32) to u64
global next: u32 = (table as u32) + 1
export func f() -> u64 => start + next as u64
```

```ents
data table = [1:u8, 2]
global p: *u8 = &table[1]
global q: [*]u8 = table
global s: []u8 = table[..1]
export func f() -> u32 => (p as u32) + (q as u32) + s.len
```

```ents
data table = [1:u8, 2]
global a: i64 = (table as u32) as i32
global b: i64 = ((table as u32) + 3) to i64
global c: u64 = (&table[1]) as u32
global d: (u64, u32) = (table as u32, table as u32)
export func f() -> u64 => (a as u64) + (b as u64) + c + d.0
test "addresses as wide numbers" {
  assert a == 8 && b == 11 && c == 9 && d.0 == 8 && d.1 == 8
}
```

## What moves a pointer

Only a many-pointer moves, by `+` and `-` of a number of at most 32 bits written after it. Every other operator with a pointer is refused, and says why, in one order: two pointers have no difference and no sum; a number before the pointer is written after it; a pointer takes `+` and `-` alone; and a plain pointer, a pointer to an array or a terminated array is cast to a many-pointer first. The messages name `p`, `q` and `n`, whatever the operands are called. A slice takes no arithmetic.

```ents
func f(s: []u8, p: *u8) -> u32 => p + s
```

```errors
'+' cannot be applied to *u8 and []u8: only a many-pointer moves (cast it, as [*]u8)
```

```ents
func f(a: *u8, b: *u8, m: [*]u8, n: [*]u8) -> u32 => (a - b) + (m - n) + (a + b) + (m * n)
```

```errors
'-' cannot be applied to *u8 and *u8: there is no pointer difference: subtract their addresses, (q as u32) - (p as u32)
'-' cannot be applied to [*]u8 and [*]u8: there is no pointer difference: subtract their addresses, (q as u32) - (p as u32)
'+' cannot be applied to *u8 and *u8: a pointer moves by a number of elements
'*' cannot be applied to [*]u8 and [*]u8: a pointer moves by a number of elements
```

```ents
func f(a: *u8, m: [*]u8, x: u32) -> u32 => (x + a) + (x + m) + (x - m) + (x * a) + (1 + m)
```

```errors
'+' cannot be applied to u32 and *u8: write the pointer first, p + n
'+' cannot be applied to u32 and [*]u8: write the pointer first, p + n
'-' cannot be applied to u32 and [*]u8: a pointer moves by + and - alone
'*' cannot be applied to u32 and *u8: a pointer moves by + and - alone
'+' cannot be applied to int(1) and [*]u8: write the pointer first, p + n
```

```ents
func f(a: *u8, m: [*]u8, x: u32) -> u32 => (a * x) + (m / 2) + (a & 1) + (m << 1) + (a >> x)
```

```errors
'*' cannot be applied to *u8 and u32: a pointer moves by + and - alone
'/' cannot be applied to [*]u8 and int(2): a pointer moves by + and - alone
'&' cannot be applied to *u8 and int(1): a pointer moves by + and - alone
'<<' cannot be applied to [*]u8 and int(1): a pointer moves by + and - alone
'>>' cannot be applied to *u8 and u32: a pointer moves by + and - alone
```

```ents
func f(a: *mut u8, b: *[4]u16, c: *mut [2][3]i32, x: u32) -> u32 => (a + x) + (b - 1) + (c + 1) + (a + 1.5)
```

```errors
'+' cannot be applied to *mut u8 and u32: only a many-pointer moves (cast it, as [*]u8)
'-' cannot be applied to *[4]u16 and int(1): only a many-pointer moves (cast it, as [*]u16)
'+' cannot be applied to *mut [2][3]i32 and int(1): only a many-pointer moves (cast it, as [*][3]i32)
'+' cannot be applied to *mut u8 and float(1.5): only a many-pointer moves (cast it, as [*]u8)
```

```ents
func f(s: []u8, t: []u8, x: u32) -> u32 => (s + 1) + (s - t) + (x + s) + (s * 2) + (s << 1)
```

```errors
'+' cannot be applied to []u8 and int(1)
'-' cannot be applied to []u8 and []u8
'+' cannot be applied to u32 and []u8
'*' cannot be applied to []u8 and int(2)
'<<' cannot be applied to []u8 and int(1)
```

```ents
func f(m: [*]u8, x: u64, y: f32, b: bool) -> u32 => ((m + x) as u32) + ((m - y) as u32) + ((m + b) as u32) + ((m + 1.5) as u32)
```

```errors
'+' cannot be applied to [*]u8 and u64
'-' cannot be applied to [*]u8 and f32
'+' cannot be applied to [*]u8 and bool
'+' cannot be applied to [*]u8 and float(1.5)
```

```ents
func f(m: [*]mut u8, a: *mut u8, x: u32) { m += x
  m -= 1
  a += 1
  m *= 2
  m += m
  a -= a }
```

```errors
'+=' cannot be applied to *mut u8 and int(1): only a many-pointer moves (cast it, as [*]u8)
'*=' cannot be applied to [*]mut u8 and int(2): a pointer moves by + and - alone
'+=' cannot be applied to [*]mut u8 and [*]mut u8: a pointer moves by a number of elements
'-=' cannot be applied to *mut u8 and *mut u8: there is no pointer difference: subtract their addresses, (q as u32) - (p as u32)
```

```ents
data grid = [1:u8, 2]
func f(s: []u8) -> u32 { let t: u32 = 0
  for grid in s { t += 1 }
  for i, &grid in s { t += i }
  let grid = 2
  return t }
```

```errors
'grid' is already declared: a loop variable cannot reuse the name of a data block (first declared at 1:6)
'grid' is already declared: a loop variable cannot reuse the name of a data block (first declared at 1:6)
'grid' is already declared in this scope (first declared at 1:6)
```

```ents
func f(r: *[!]u8, x: u32) -> u32 => ((r + x) as u32) + ((r - r) as u32) + ((x + r) as u32)
```

```errors
'+' cannot be applied to *[!]u8 and u32: only a many-pointer moves (cast it, as [*]u8)
'-' cannot be applied to *[!]u8 and *[!]u8: there is no pointer difference: subtract their addresses, (q as u32) - (p as u32)
'+' cannot be applied to u32 and *[!]u8: write the pointer first, p + n
```

## The width of a narrow value is a range where it is read

A `u8` or a `u16` is bounded by its width where it is read as an index or a bound, also through a cast to 32 bits. A wider variable that is given it is below as many: the TypeScript compiler says so of a signed variable alone (#964). The variable of a loop that counts to it is plain, and a comparison with a cast of it says nothing of the other side alone.

```ents known-bug=#964
func f(p: *[256]u8, b: u8) -> u8 { let i: u32 = b
  return p[i] }
```

```ents
func f(p: *[256]u8, b: u8) -> u8 { let i = b
  return p[i] }
```

```ents known-bug=#964
func f(p: *[256]u8, b: u8) -> u8 { let i: u32 = b as u32
  return p[i] }
```

```ents
func f(p: *[256]u8, q: *[65536]u8, b: u8, w: u16) -> u8 => p[b] + p[b as u32] + q[w] + q[w as u32] + q[b as u32]
```

```ents
func f(p: *[256]u8, w: u16, s: i8, x: u32) -> u8 => p[w as u32] + p[s as u32] + p[x as u8]
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func n(q: u8#4, b: u8, c: u32) -> u16 {
  let v: u32 = q
  let w: u32 = q + 1
  let z: bool = v
  let y: bool = w
  let m: u32 = c & 15
  let x: bool = m
  let k = c & 15
  let u: bool = k
  if c < 10 { let o: u32 = c
    let t: bool = o }
  return 1
}
```

```errors
cannot assign u32#4 to bool
cannot assign u32#5 to bool
cannot assign u32#16 to bool
cannot assign u32#16 to bool
cannot assign u32#10 to bool
```

```ents known-bug=#964
func n(b: u8) -> u16 {
  let h: u32 = b as u32
  let g: bool = h
  let e = b as u32
  let d: bool = e
  let r: u32 = b
  let s: bool = r
  return 1
}
```

```errors
cannot assign u32#256 to bool
cannot assign u32#256 to bool
cannot assign u32#256 to bool
```

```ents known-bug=#964
func top(n: u32#256) -> u32 => n
func f(b: u8, w: u16) -> u32 {
  let i: u32 = b
  let j: u16 = b
  let k = i + 1
  let m: u32#257 = k
  let n: u8 = j
  let t: (u32, u64) = (b, w)
  let u: u32#65536 = t.1
  return top(i) + top(t.0) + m + n + u
}
```

```ents
export func n(b: u8) -> u16 {
  let v: u32 = b * b + b * b
  return 12:u8 ^ v as u8
}
```

```ents
export func n(b: u8, c: u8#4) -> u16 {
  let v: u32 = b
  let w: u32 = c
  return (12:u8 ^ v as u8) + (12:u8 ^ w as u8)
}
```

```ents
func f(p: *[256]u8, n: u8) -> u32 { let t: u32 = 0
  for i in n { t += p[i] as u32 }
  return t }
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func f(p: *[256]u8, n: u8) -> u32 { let t: u32 = 0
  for i in n { let z: bool = i
    t += 1 }
  return t }
```

```errors
cannot assign u32 to bool
```

```ents
func f(p: *[256]u8, n: u32#200, m: u16) -> u32 { let t: u32 = 0
  for i in n { t += p[i] as u32 }
  for i in m & 255 { t += p[i] as u32 }
  for i in m as u32 { t += p[i] as u32 }
  return t }
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func f(p: *[256]u8, n: u8, i: u32) -> u32 { if i < n { return p[i] }
  return 0 }
```

```ents
func f(p: *[256]u8, n: u8, i: u32) -> u32 { if i < n as u32 { return p[i] }
  return 0 }
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
func f(p: *[256]u8, n: u8, i: u32) -> u32 { if i <= n { return p[i] }
  return 0 }
```

```ents known-bug=#964
type S = (a: u8, n: u32#8)
func f(p: *[256]u8, q: *[8]u8, s: *S) -> u8 { let i: u32 = s.a
  let j: u32 = s.n
  let k = s.a
  return q[j] + p[k] + p[s.a] + p[i] }
```

```ents
type S = (a: u8, w: u16, n: u32#8)
func f(p: *[256]u8, q: *[65536]u8, s: *S, t: S, xs: *[4]u8) -> u8 => p[s.a as u32] + q[s.w as u32] + p[t.a as u32] + p[xs[1] as u32] + p[s.w as u32]
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
type S = (a: u8, n: u32#8)
func f(p: *[256]u8, s: *S, i: u32) -> u32 { if i < s.a { return p[i] }
  for j in s.a { return p[j] }
  return 0 }
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents known-bug=#964
func f(p: *[256]u8, b: u8, c: u32) -> u8 {
  func g() -> u8 { let i: u32 = b
    return p[i] }
  func h() -> u8 => p[b] + p[b as u32]
  return g() + h() }
```

```ents known-bug=#964
func f(p: *[256]u8, b: u8, w: u16) -> u8 { let i: u32 = b
  let j: u32 = w & 255
  let k: u16 = b
  i = b
  return p[j] + p[k] + p[b] }
```

```ents
func f(p: *[256]u8, b: u8, c: u8) -> u8 { let i: u32 = b
  if i < 256 { return p[i] }
  let j: u32 = c
  assert j <= 255
  return p[j] }
```

```ents
func f(p: *[256]u8, b: u8) -> u8 { let r = p[..b as u32]
  let t = p[b as u32..]
  return r.len as u8 + t.len as u8 }
```

```ents known-bug=#964
func f(p: *[256]u8, b: (u8, u16), xs: [2]u8) -> u8 { let k: u32 = xs[1]
  return p[b.0] + p[xs[1]] + p[b.0 as u32] + p[xs[0] as u32] + p[k] }
```

```ents known-bug=#964
global g: u8 = 3
func f(p: *[256]u8) -> u8 { let i: u32 = g
  return p[g] + p[g as u32] + p[i] }
```

```ents known-bug=#964
func f(p: *[256]u8, b: u8) -> u8 { let i: u32 = 0
  i = b
  let j: u32 = 0
  j += b
  return p[i] + p[j] }
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents known-bug=#964
global g: (u8, u16) = (3, 4)
func f(p: *[256]u8, q: *[65536]u8) -> u8 { let i: u32 = g.0
  return p[g.0] + p[g.0 as u32] + q[g.1 as u32] + p[g.1 as u32] + p[i] }
```

```errors
runtime index on *[256]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents known-bug=#964
func f(p: *[256]u8, b: u8, c: u16) -> u8 { let i: u32 = b
  let j: u32 = c & 7
  let k = i + j
  return p[i & 255] + p[j] + p[k] }
```

```errors
index type u32#263 may exceed *[256]u8 bounds (max index 262 >= 256)
```

What is known so is no check where the program runs, and no mask.

```ents known-bug=#964
func f(q: *mut [255]u8, w: u8) -> u8 { let n: u32 = w
  q[..n] = 3
  return n as u8 }
```

```ents same-wasm
func f(q: *mut [255]u8, w: u8) -> u8 { let n: u32#256 = w
  q[..n] = 3
  return n }
```

It is a rule of values, not of places: what a call gives, or an operator, is as narrow.

```ents known-bug=#964
func h() -> u8 => 200
func f(q: *[256]u8, a: u8, b: u8, x: u32) -> u8 {
  let i: i32 = h()
  let j: u32 = a + b
  let t: (i32, u32) = (a, b)
  return q[i] + q[j] + q[t.0] + q[t.1] + q[(a + b) as u32] + q[(x as u8) as u32]
}
```

## A length that is computed is no number in a proof

The length of a field of what a pointer points to is a constant where nothing runs for the pointer: a variable, a global, a part of one in its registers, and an address of data that is a constant. A receiver that is loaded, indexed where the program runs or called is computed for what it does: its length is a `u32` of which a proof knows nothing, so it is no constant index, no bound and no side of a comparison, though it still fits a narrower type and counts a loop. What is computed with it has the range its operands give. The last three cases are forms the TypeScript compiler still takes for computed (#884). Then a cast between values held by value (#868), and a literal with its first fields by position that is laid out in memory (#872).

```ents
memory 1
type T = (a: [4]u8, n: u32)
type U = (q: *T)
type W = (t: T, q: *T)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
global calls: u32 = 0
func pick() -> *T { calls += 1
  return &table[1] }
func a5(p: *T) -> u8 => p.a[p.a.len - 1]
func a6(p: *W) -> u8 => p.t.a[p.t.a.len - 1]
export func a7() -> u8 => table[1].a[table[1].a.len - 1]
func b1(p: *[4]u8) -> u8 => p[p.len - 1]
func b6(p: *T) -> u8 { let q = p
  return q.a[q.a.len - 1] }
func b7(p: *T) -> u32 => sizeof([p.a.len]u8)
func b9(p: *T) -> u8 { let xs: [p.a.len]u8 = [1, 2, 3, 4]
  return xs[0] }
func c1(u: *U) -> u32 => u.q.a.len + 1
export func c2() -> u32 => pick().a.len + 1
export func c3(i: u32#2) -> u32 => table[i].a.len + (&table[1].a).len + (&table[i].a).len
func c4(p: *[8]u8, u: *U) -> u8 => p[min(u.q.a.len, 3)] + p[u.q.a.len & 3] + p[u.q.a.len % 4] + p[u.q.a.len / 2] + p[(&table[1].a).len] + p[p[1..3].len]
func c5(p: *[8]u8, u: *U) -> u32 { let t: u32 = 0
  for i in u.q.a.len { t += p[i] }
  let b: u8 = u.q.a.len
  let c: u8#5 = pick().a.len
  return t + b + c }
test "lengths" {
  assert a5(&table[0]) == 4 && a7() == 8 && b1(&table[1].a) == 8 && b6(&table[1]) == 8 && b7(&table[0]) == 4 && b9(&table[0]) == 1
  assert c2() == 5 && calls == 1 && c3(1) == 12
}
```

```ents
memory 1
type T = (a: [4]u8, n: u32)
type U = (q: *T)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
func pick() -> *T => &table[0]
func h() -> [4]u8 => [1, 2, 3, 4]
func a1(u: *U) -> u8 { let a: bool = u.q.a.len & 3
  let b: bool = u.q.a.len % 4
  let c: bool = u.q.a.len + 1
  let d: bool = u.q.a.len - 1
  let e: bool = min(u.q.a.len, 3)
  let f: bool = u.q.a.len
  let g: bool = u.q.a.len * 2
  let i: bool = u.q.a.len >> 1
  let j: bool = h().len & 3
  let k: bool = 7 - u.q.a.len
  let l: bool = max(u.q.a.len, 9)
  let m: bool = u.q.a.len / 2
  return 0 }
```

```errors
cannot assign u32#4 to bool
cannot assign u32#4 to bool
cannot assign u32 to bool
cannot assign u32 to bool
cannot assign u32#4 to bool
cannot assign u32 to bool
cannot assign u32 to bool
cannot assign u32#2147483648 to bool
cannot assign u32#4 to bool
cannot assign u32 to bool
cannot assign u32#10 to bool
cannot assign u32#5 to bool
```

```ents
memory 1
type T = (a: [4]u8, n: u32)
type U = (q: *T)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
func pick() -> *T => &table[0]
func h() -> [4]u8 => [1, 2, 3, 4]
func a1(p: *[4]u8) -> u8 => p[h().len - 1]
func a2(p: *[4]u8) -> u8 => p[pick().a.len - 1]
func a7(p: *[4]u8, u: *U) -> u8 { let i = u.q.a.len - 1
  return p[i] }
func a8(p: *[4]u8, u: *U, i: u32) -> u8 { if i < u.q.a.len { return p[i] }
  return 0 }
func b3(p: *[5]u8, u: *U) -> u8 => p[u.q.a.len]
func a2b(p: *[8]u8, u: *U) -> u8 => p[u.q.a.len + 1] + p[u.q.a.len * 2 - 1] + p[u.q.a.len >> 1] + p[7 - u.q.a.len] + p[u.q.a.len / 2]
func a4(p: *[8]u8, u: *U) -> u8 { let n = u.q.a.len
  let m: u32 = u.q.a.len + 1
  let x: bool = n
  let y: bool = m
  return p[n] + p[m] }
func b3b(p: *[2]T) -> u8 => p[1].a[p[1].a.len - 1]
func b4(p: *[2]T, i: u32#2) -> u8 => p[i].a[p[i].a.len - 1]
```

```errors
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[5]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#2147483648 may exceed *[8]u8 bounds (max index 2147483647 >= 8) — narrow the index range to fit, or use '??'
runtime index on *[8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to bool
cannot assign u32 to bool
runtime index on *[8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[8]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents
memory 1
type T = (a: [4]u8, n: u32)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
global n: u32 = table[0].a.len
def width = table[0].a.len
global k: u32 = table.len + (&table[1].a).len
export func f() -> u32 => n + width + k + sizeof([table[1].a.len]u8)
test "t" { assert f() == 18 }
```

```ents
type A = (x: u8, y: u8)
type B = (x: u16, y: u16)
func f(s: []mut u8, a: A, v: [2]u8, m: (*mut u8, u32)) -> u32 { let t = s as []u8
  let u = m as (*u8, u32)
  let w = a as (u16, u16)
  let z = v as [2]u16
  let k = a as (u8, u8)
  return t.len }
```

```errors
cannot cast (*mut u8, u32) to (*u8, u32)
cannot cast A to (u16, u16)
cannot cast [2]u8 to [2]u16
```

```ents
memory 1
type P = (x: i32, y: i32, w: f32)
data ps: [2]P = [(1, 2, w: 1.5), (3, 4, w: 2.5)]
export func f(c: bool, a: i32) -> i32 { let p: *P = &(a, 2, w: 0.5)
  let q = &[(1:i32, 2:i32, w: 1.5:f32), (a, 4, w: 2.5)]
  let r: *[2]P = &[(a, 2, w: 1.5), (3, 4, w: 2.5)]
  return p.x + r[1].y + ps[1].x }
test "t" { assert f(true, 5) == 12 }
```

```errors
the type written on data is the name's, a pointer to what is laid out: write `*[2]P`
```

```ents known-bug=#884
memory 1
type T = (a: [4]u8, n: u32)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
global gp: *T = &table[1]
func last() -> u8 => gp.a[gp.a.len - 1]
test "the last element" { assert last() == 8 }
```

```ents known-bug=#884
memory 1
type T = (a: [4]u8, n: u32)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
func last(p: *T) -> u8 => p.a[p.*.a.len - 1]
test "the last element" { assert last(&table[1]) == 8 }
```

```ents known-bug=#884
memory 1
type T = (a: [4]u8, n: u32)
type W = (k: u32, q: *T)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
func last(w: W) -> u8 => w.q.a[w.q.a.len - 1]
test "the last element" { assert last((1, &table[1])) == 8 }
```

## A loop that counts to 0 says nothing of its variable

No number is below 0, so the variable of a loop whose count is 0, or of a type that holds 0 alone, is a plain `u32`, and so is the index of a loop over no elements.

```ents
func f(n: u32) -> u32 { for i in 0 { let z: bool = i }
  for i in 5 % 5 { let z: bool = i }
  for i in min(0:u8, 4) { let z: bool = i }
  for i in 1 { let z: bool = i }
  for i in n & 0 { let z: bool = i }
  return 0 }
```

```errors
cannot assign u32 to bool
cannot assign u32 to bool
cannot assign u32 to bool
cannot assign u32#1 to bool
cannot assign u32 to bool
```

```ents
func f(n: u32#1, m: u8#1, p: *[4]u8) -> u32 { for i in n { let z: bool = i
    let y = p[i] }
  for i in m { let z: bool = i }
  let k: u32#1 = 0
  for i in k { let z: bool = i }
  return 0 }
```

```errors
cannot assign u32 to bool
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to bool
cannot assign u32 to bool
```

```ents
func g(a: u16) -> u32 => a
func f(n: u32, p: *[4]u8) -> u32 { let t: u32 = 0
  for i in 5 % 5 { t += g(i * i) + p[i] }
  for i in 0:u32 { let v: i32 = i
    let w: u8 = i }
  return t }
```

```errors
argument 1: cannot assign u32 to u16
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to i32
cannot assign u32 to u8
```

```ents
func f(n: u32, p: *[4]u8) -> u32 { let t: u32 = 0
  if n < 1 { for i in n { let z: bool = i
      t += p[i] } }
  if n == 0 { for i in n { let z: bool = i } }
  for i in n { if i < 0 { t += p[i] } }
  return t }
```

```errors
cannot assign u32 to bool
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to bool
```

```ents
func f(s: []u8, p: *[4]u8) -> u32 { let t: u32 = 0
  for i, x in s[..0] { let z: bool = i
    t += p[i] }
  for i, x in p[1..1] { let z: bool = i }
  return t }
```

```errors
cannot assign u32 to bool
runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
cannot assign u32 to bool
```

## A number that is written out has the range of its operands

What is computed with a size or with a length is written out as it stands, and its type has the range that the operator gives its operands, of which the size is a constant with no range of its own: `sizeof(u32) % 300` is a `u32#5`, which a cast to `u16` does not cut, and `sizeof(u64) + 1` is a plain `u32`, which a cast to `u8` cuts.

```ents
global g: [4]u8 = [1, 2, 3, 4]
export func a() -> u16 => (sizeof(u32) % 300) as u16
export func b() -> u8 => (sizeof(u32) * 100) as u8
export func c() -> u8 => (sizeof(u64) + 1) as u8
export func d() -> i8 => (sizeof(u64) + 1) as i8
export func e() -> i8 => (sizeof(u64) * 16) as i8
export func h() -> u16 => (sizeof(u64) * 16) as u8
export func i() -> u32 => ((sizeof(u64) * 16) as u8) + 1
export func j() -> u64 => (sizeof(u64) * 40) as u8
export func k() -> u64 => (sizeof(u64) * 4) as u8
test "t" { assert a() == 4 && b() == 144 && c() == 9 && d() == 9 && e() == -128 && h() == 128 && i() == 129 && j() == 64 && k() == 32 }
```

```ents
memory 1
type T = (a: [4]u8, n: u32)
type U = (q: *T)
data table = [(a: [1:u8, 2, 3, 4], n: 0:u32), (a: [5:u8, 6, 7, 8], n: 0:u32)]
data u: *U = (q: &table[1])
global g: [300]u8 = [1; 300]
func pick() -> *T => &table[0]
export func a() -> u8 => (pick().a.len + 1) as u8
export func b() -> u8 => (u.q.a.len * 2) as u8
export func c() -> u8 => (g.len - 1) as u8
export func d() -> u16 => (g.len - 1) as u16
export func e() -> u8 => (u.q.a.len * 100) as u8
export func h() -> u16 => (pick().a.len) as u8
test "t" { assert a() == 5 && b() == 8 && c() == 43 && d() == 299 && e() == 144 && h() == 4 }
```

```ents
func a(p: *[16]u8) -> u8 => p[sizeof(u64) & 12] + p[sizeof(u64) / 3] + p[sizeof(u32) % 300]
export func b() -> u8 => (sizeof(u64) & 12) as u8
export func c() -> i8 => (sizeof(u64) / 3) as i8
export func e() -> u64 => (sizeof(u64) >> 1) as u8
export func h(x: u32) -> u8 => (x % sizeof(u64)) as u8
export func i() -> u8 => (sizeof(u32) % 300) as u16
export func j() -> u8 => (sizeof(u64) + 1) as u8
test "t" { assert b() == 8 && c() == 2 && e() == 4 && h(13) == 5 && i() == 4 && j() == 9 }
```

```ents
func a(p: *[16]u8) -> u8 => p[max(sizeof(u64) + 1, 3)]
```

```ents
export func d() -> u16 => max(sizeof(u64) + 1, 3) as u8
```

## A cell that holds an address is given an address

A cell of data whose type is a pointer to a pointer, `*mut *mut [1]u8`, holds an address, and what it is given is the value of that address: `mut [5]` there is an array of one number given to a `*mut [1]u8`'s cell, which no address is. So a literal that is laid out apart is no value of a cell that holds an address, whatever lies between the two `mut`s, in a field, in an element and in a fill alike. What is behind `&`, and a cell of a struct that holds the address beside something else, is laid out and its address stored.

No data holds its own address: each cell is another, and names only cells laid out for its value.

```ents
data d: *(e: *mut *mut [1]u8) = (e: mut [5])
```

```errors
cannot assign [1]int(5) to *mut *mut [1]u8
```

```ents
data d: *(e: *mut *mut [1]u8, f: []u8) = (f: [6], e: mut [5])
```

```errors
cannot assign [1]int(5) to *mut *mut [1]u8
```

```ents
data v: *(e: *mut *[1]u8) = (e: mut [5])
```

```errors
cannot assign [1]int(5) to *mut *[1]u8
```

```ents
data u: *[1]*mut *mut [1]u8 = [mut [5]]
```

```errors
cannot assign [1]int(5) to *mut *mut [1]u8
```

```ents
data q: *(e: **mut [1]u8) = (e: mut [5])
```

```errors
cannot assign [1]int(5) to **mut [1]u8
```

```ents
data o: *(e: *mut []u8) = (e: mut [5])
```

```errors
cannot assign [1]int(5) to *mut []u8
```

```ents
data m: *(e: *mut *mut *mut [1]u8) = (e: mut [5])
```

```errors
cannot assign [1]int(5) to *mut *mut *mut [1]u8
```

```ents
data a: *(e: *mut *mut [2]u8) = (e: mut [5; 2])
```

```errors
cannot assign [2]int(5) to *mut *mut [2]u8
```

```ents
data a: *(e: *mut *(u8, u8)) = (e: mut (1, 2))
```

```errors
cannot assign (int(1), int(2)) to *(u8, u8)
```

```ents
data a: *(e: *mut []u8) = (e: mut "ab")
```

```errors
cannot assign *mut [2]u8 to *mut []u8
```

```ents
data a: *(e: *mut *[2]u8) = (e: mut "ab")
```

```errors
cannot assign *mut [2]u8 to *mut *[2]u8
```

```ents
data a: *(e: *mut [*]u8) = (e: mut [1, 2])
```

```errors
cannot assign [2]int(1|2) to *mut [*]u8
```

```ents
data a: *(e: *mut *[!]u8) = (e: mut [1, 2])
```

```errors
cannot assign [2]int(1|2) to *mut *[!]u8
```

```ents
data d: *mut *mut [1]u8 = mut [5]
export func f() -> u8 => d.*[0]
```

```ents
data z: *(e: **[1]u8) = (e: &[5])
export func f() -> u8 => z.e.*[0]
```

```ents
data d: *(a: *[1]u8, b: *u8, c: *mut u8, e: *mut *mut [1]u8, f: []u8) = (f: [6], e: mut [5], c: mut 4, b: &3, a: [2])
```

```errors
cannot assign [1]int(5) to *mut *mut [1]u8
```

```ents
data a: *[2]*mut *mut [1]u8 = [mut [5]; 2]
```

```errors
cannot assign [1]int(5) to *mut *mut [1]u8
```

```ents
data a: *(e: *mut (p: *[1]u8, n: u8)) = (e: mut ([5], 1))
export func f() -> u8 => a.e.p[0] + a.e.n
```

```ents
data a: *mut []u8 = mut [1, 2]
data b: *mut *[2]u8 = [1, 2]
data c: *mut *mut [2]u8 = mut [1, 2]
export func f() -> u32 => a.len + b.*[1] + c.*[0]
```

```errors
a literal is constant: write `mut [1, 2]` for a *mut *[2]u8
```

## `&` of a value that is read

A cast, a type written on a place, a `??` and an `if` give a value, read out of memory. A value has no address, whatever it was read from.

```ents
type P = (x: u32, y: u32)
func f(p: *P, xs: []u32, i: u32) -> u32 {
  let a = &(p.x as u32)
  let b = &(p.x: u32)
  let c = &(xs[i] ?? p.x)
  let d = &(p.* as P).x
  let e = &(p.x)
  return e.*
}
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
```

## A type written on the value of data

A type written on the value is the one the name has, as if it were written on the name, and `mut` before the literal makes it writable. Where both are written the value's has to be one the name's takes.

```ents
data a = [1, 2]: [2]u16
data b = [1, 2]: []u8
data c = mut [1, 2]: [2]u8
data d = "ab": []u8
data e: []u8 = [1, 2]: *[2]u8
test "each is laid out as it is typed" {
  c[0] = 5
  assert a[1] == 2 && b.len == 2 && c[0] == 5 && d.len == 2 && e.len == 2
}
```

```ents
data a: []u16 = [1, 2]: *[2]u8
data b = [1, 2]: ?*[2]u8
```

```errors
cannot assign *[2]u8 to []u16
data is never none: write `*[2]u8`
```

The elements are those of the type on the value: each has to be one of it, also where the name's would take more.

```ents
data a: []u32 = [1, 9]: []u32#4
data b: []u8 = [1, 2]: *[2]u16
```

```errors
cannot assign int(9) to u32#4
cannot assign *[2]u16 to []u8
```

A literal with its type written on it is a value of that type also where it says `mut`, and where it is a part of the value: it is not laid out as another type.

```ents
data a: *mut []u32 = mut [1, 2]: *[2]u8
data b: *([]mut u8, u8) = (mut [1, 2]: *[2]u8, 3)
data c: *[2][]u32 = [mut [1, 2]: *[2]u8, [3]]
data d: *mut *[2]u8 = mut "ab": []u8
data e: *mut (s: []u32) = mut (s: [1, 2]: *[2]u8)
global f: []mut u32 = mut [1, 2]: *[2]u8
```

```errors
cannot assign *[2]u8 to *mut []u32
cannot assign *[2]u8 to []mut u8
cannot assign *[2]u8 to []u32
cannot assign []u8 to *mut *[2]u8
cannot assign *[2]u8 to []u32
cannot assign *[2]u8 to []mut u32
```

```ents
data a: *([]mut u8, u8) = (mut [1, 2]: *mut [2]u8, 3)
data b: *([]mut u8, u8) = (mut [1, 2]: []mut u8, 3)
test "a cell in a part, with its type written on it" {
  let (first, second) = (a.0, b.0)
  assert first.len == 2 && second.len == 2
  first[0] = 5
  second[1] = 6
  assert first[0] == 5 && first[1] == 2 && second[0] == 1 && second[1] == 6
}
```

A slice is laid out by nobody: a pair of an address and a length is one already.

```ents
data a = (&[1:u8, 2], 2): []u8
data b: []u8 = (&[1:u8, 2], 2): []u8
```

```errors
data value must be a literal to lay out: a (ptr, len) pair is a slice already
data value must be a literal to lay out: a (ptr, len) pair is a slice already
```

Outside data such a cell is what `data` would declare.

```ents
func f(s: []mut u32) { }
func g() { f(mut [1, 2]: *mut [2]u32) }
```

```errors
`mut [1, 2]: *mut [2]u32` would be a writable cell, which only `data` declares
```

```ents
func f(s: []mut u32) { }
func g() { f(mut [1, 2]: *[2]u8) }
```

```errors
cannot assign *[2]u8 to []mut u32
```

A type that does not write is the name's all the same where the literal says `mut`: nothing is written through it.

```ents known-bug=#966
data r: *[2]u8 = mut [9:u8, 1]
func a() { r[0] = 3 }
```

```errors
cannot write through const pointer — use *mut for mutable access
```

```ents known-bug=#966
data r: []u8 = mut [9:u8, 1]
func a() { r[0] = 3 }
```

```errors
cannot write through const slice — use []mut for mutable access
```

```ents known-bug=#966
data r: *[2]u8 = mut [9:u8, 1]
data m: [*]u8 = mut [9:u8, 1]
func a() -> *mut [2]u8 { let x: *mut [2]u8 = r
  m[0] = 3
  return r }
```

```errors
cannot assign *[2]u8 to *mut [2]u8
cannot write through const pointer — use *mut for mutable access
cannot assign *[2]u8 to *mut [2]u8
```

```ents
data r: *[2]u8 = mut [9:u8, 1]
data s: *mut [2]u8 = mut [9:u8, 1]
func a() -> u8 { s[0] = 3
  return r[0] + s[1] }
```

## Data of a slice is given its elements

Data whose type is a slice lays out the elements that are written: an address of others is no literal, and neither is a pair of an address and a length.

```ents
data cells = [1:u8, 2]
data a: []u8 = cells
data b: []u8 = &[1, 2]
data c: []u8 = (cells.ptr, 2)
data d: []u8 = 5
```

```errors
data value must be a literal (array, string, tuple, or scalar)
data value must be a literal (array, string, tuple, or scalar)
data value must be a literal to lay out: a (ptr, len) pair is a slice already
cannot assign int(5) to []u8
```

## A slice whose length is written first

A slice is made of its address and its length, in either order by their names, and lies in memory as its address and then its length: as what a pointer points to, and as a field, a part or an element.

```ents
type Part = (at: u32, of: []u8)
enum Text { Of(at: u32, of: []u8), Nothing }
data bytes = [5:u8, 6, 7, 8]
data one: *[]u8 = (len: 3, ptr: 1000 as [*]u8)
data two: *(u32, []u8) = (1, (len: 2, ptr: bytes))
data three: *Part = (of: (len: 3, ptr: bytes), at: 1)
data four: *[3][]u8 = [(len: 1, ptr: bytes), (ptr: bytes, len: 2), (bytes, 3)]
data five: *[2][]u8 = [(len: 4, ptr: bytes); 2]
data six: *Text = Of(of: (len: 2, ptr: bytes), at: 1)
data seven = (1:u32, (len: 3, ptr: 1000 as [*]u8): []u8)
global eight: []u8 = (len: 2, ptr: bytes)
func sum(s: []u8) -> u32 {
  let total = 0:u32
  for b in s { total += b }
  return total
}
test "the address is the address" {
  assert one.len == 3 && one.ptr as u32 == 1000
  assert sum(two.1) == 11 && sum(three.of) == 18 && three.at == 1
  assert sum(four[0]) == 5 && sum(four[1]) == 11 && sum(four[2]) == 18
  assert sum(five[0]) == 26 && sum(five[1]) == 26
  if let Of(at, of) = six.* { assert at == 1 && sum(of) == 11 } else { assert false }
  assert seven.1.len == 3 && seven.1.ptr as u32 == 1000
  assert sum(eight) == 11
}
```

```ents same-wasm
type Part = (at: u32, of: []u8)
enum Text { Of(at: u32, of: []u8), Nothing }
data bytes = [5:u8, 6, 7, 8]
data one: *[]u8 = (1000 as [*]u8, 3)
data two: *(u32, []u8) = (1, (bytes, 2))
data three: *Part = (1, (bytes, 3))
data four: *[3][]u8 = [(bytes, 1), (bytes, 2), (bytes, 3)]
data five: *[2][]u8 = [(bytes, 4); 2]
data six: *Text = Of(1, (bytes, 2))
data seven = (1:u32, (1000 as [*]u8, 3): []u8)
global eight: []u8 = (bytes, 2)
func sum(s: []u8) -> u32 {
  let total = 0:u32
  for b in s { total += b }
  return total
}
test "the address is the address" {
  assert one.len == 3 && one.ptr as u32 == 1000
  assert sum(two.1) == 11 && sum(three.of) == 18 && three.at == 1
  assert sum(four[0]) == 5 && sum(four[1]) == 11 && sum(four[2]) == 18
  assert sum(five[0]) == 26 && sum(five[1]) == 26
  if let Of(at, of) = six.* { assert at == 1 && sum(of) == 11 } else { assert false }
  assert seven.1.len == 3 && seven.1.ptr as u32 == 1000
  assert sum(eight) == 11
}
```

So does one with a part that is computed.

```ents
type Part = (at: u32, of: []u8)
data bytes = [5:u8, 6, 7, 8]
func sum(s: []u8) -> u32 {
  let total = 0:u32
  for b in s { total += b }
  return total
}
func one(n: u32) -> *[]u8 => &(len: n, ptr: bytes)
func two(p: [*]u8) -> *(u32, []u8) => &(1, (len: 2, ptr: p))
func three(n: u32) -> *Part => &(of: (len: n, ptr: bytes), at: n)
func four(n: u32) -> *[2][]u8 => &[(len: n, ptr: bytes), (len: 2, ptr: bytes)]
func five(x: u8) -> *[1][]u8 => &[(len: 2, ptr: &[x, 1])]
test "the length is the length" {
  assert sum(one(2).*) == 11 && sum(two(bytes).1) == 11
  let p = three(3)
  assert sum(p.of) == 18 && p.at == 3
  let q = four(1)
  assert sum(q[0]) == 5 && sum(q[1]) == 11 && sum(five(9)[0]) == 10
}
```

The length runs, in its place, also where the address alone is taken:

```ents
global n: u32 = 0
func tick() -> u32 { n += 1  return 2 }
data bytes = [7:u8, 8]
test "once each" {
  let p = &[((len: tick(), ptr: bytes): []u8).ptr]
  assert n == 1 && p[0][1] == 8
  let q = &[((ptr: bytes, len: tick()): []u8).ptr]
  assert n == 2 && q[0][1] == 8
}
```

A struct with an address and a number is no slice, whichever is written first. Its number has the size of its field:

```ents
type Named = (at: *[1]u8, kind: u8)
type Sized = (at: *[1]u8, size: u64)
type Open = (at: *[1]u8, open: bool)
func named(x: u8) -> *(Named, u8) => &(Named(at: &[x], kind: 3), 9)
func sized(x: u8) -> *(Sized, u8) => &(Sized(size: 3, at: &[x]), 9)
func open(x: u8) -> *Open => &Open(at: &[x], open: true)
func opened(x: u8) -> *Open => &Open(open: true, at: &[x])
test "the number is the field's" {
  let a = named(5)
  assert a.0.at[0] == 5 && a.0.kind == 3 && a.1 == 9
  let b = sized(5)
  assert b.0.at[0] == 5 && b.0.size == 3 && b.1 == 9
  assert open(5).at[0] == 5 && open(5).open && opened(6).at[0] == 6 && opened(6).open
}
```

## A def that a signature names

A signature may name a def that is written after it. The data below the def names it as well.

```ents
func bump(i: u32#slots) -> u32 {
  cells[i] += 1
  return cells[i]
}
def slots = 4
data cells = mut [0:u32; slots]
test "each cell is one" {
  assert bump(3) == 1 && bump(3) == 2 && cells.len == slots
}
```

## 0 is no address

A plain pointer is never 0, wherever the 0 is written, and the error says how to write that there is none.

```ents
func a(c: bool, q: *u8) -> *u8 => if c { 0 } else { q }
func b() -> [*]mut i32 {
  let p: [*]mut i32 = 0
  return p
}
func d(p: *u8) -> u32 => 1
func e() -> u32 => d(0)
global w: *u8 = 0
```

```errors
cannot assign int(0) to *u8: a plain pointer is never 0: declare the global with no value, global w: *u8, and set it before it is read
branches have different types: *u8 and int(0) (cast one explicitly)
cannot assign int(0) to [*]mut i32: a plain pointer is never 0: use ?[*]mut i32 with none, or a real address such as a data cell (an empty slice is &[])
argument 1: cannot assign int(0) to *u8: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
```

## A slice given to a global is its parts

A global that holds a slice is two wasm globals. A part of it given to it is computed whole before the first of the two is set.

```ents
data nums = mut [1:u32, 2, 3, 4]
global rest: []u32 = nums
global pair: (rest: []u32, n: u32) = (nums, 1)
global maybe: ?[]u32 = none
func skip(n: u32) { rest = rest[n..] ?? rest }
func keep(n: u32) { if let r = rest[..n] { rest = r } }
func sum(xs: []u32) -> (n: u32) {
  n = 0
  for x in xs { n += x }
}
test "parts of a global" {
  skip(1)
  assert rest.len == 3 && sum(rest) == 9
  rest = rest[..]
  keep(2)
  assert rest.len == 2 && sum(rest) == 5
  pair.rest = nums[..rest.len & 1]
  assert pair.rest.len == 0 && pair.n == 1
  pair = (rest[1..] ?? rest, 2)
  assert sum(pair.rest) == 3 && pair.n == 2
  maybe = nums[2..rest.len + 2]
  assert maybe != none && sum(maybe ?? &[]) == 7
}
```

## A loop over a part of structs

```ents
type Point = (x: u32, y: f32)
data points: *[4]Point = [(1, 2.0), (3, 4.0), (5, 6.0), (7, 8.0)]
func sum(n: u32) -> f32 {
  let s: f32 = 0.0
  for p in points[1..] { s += p.y }
  for i, p in points[1..3] { s += p.y * (i to f32) }
  if let some = points[n..] { for p in some { s += p.x to f32 } }
  return s
}
test "each pass reads a whole struct" { assert sum(2) == 36.0 && sum(4) == 24.0 && sum(5) == 24.0 }
```

An element that is an array or a struct is one value where it is tested.

```ents
data rows: *[3][2]u16 = [[1, 2], [3, 4], [5, 6]]
func f(n: u32) -> u32 {
  let s: u32 = 0
  if let r = rows[n] { s += r[0] * 10 + r[1] }
  let row = rows[n + 1] ?? [7, 8]
  return s * 100 + row[0] * 10 + row[1]
}
test "elements that are arrays" { assert f(0) == 1234 && f(2) == 5678 && f(3) == 78 }
```

## What cannot be written says what holds it

```ents
data nums: []u32 = [1, 2, 3]
type Row = (v: [4]u8, n: u32)
data rows = [Row([1, 2, 3, 4], 1), Row([5, 6, 7, 8], 2)]
func f(i: u32#2, j: u32#4) {
  nums[0] = 1
  rows[i].v[j] = 1
  rows[1].v[2] = 1
}
```

```errors
cannot write through const slice — use []mut for mutable access
cannot write through const pointer — use *mut for mutable access
cannot write through const pointer — use *mut for mutable access
```

A copy has no address, and what it was copied from does.

```ents
type Row = (xs: [4]u8, n: u32)
data rows = mut [Row([1, 2, 3, 4], 1), Row([5, 6, 7, 8], 2)]
func f(p: *Row, i: u32) -> u8 {
  let r = p.xs
  let whole = rows[0]
  return (r[i] ?? 0) + (whole.xs[i] ?? 0)
}
func g(i: u32) -> u8 {
  let r = &rows[1].xs
  return r[i] ?? 0
}
```

```errors
dynamic index on value type [4]u8: r is a copy of p.xs; for its address, write let r = &p.xs
dynamic index on value type [4]u8 — use a pointer or slice for dynamic access
```

## Types that name themselves

A type refers to itself through an address, at any depth and through any type between.

```ents
type Node = (n: u32, next: ?*Node)
type Pair = (left: ?*Pair, right: []Leaf)
type Leaf = (up: ?*Pair, n: u32)
data last: *Node = (3, none)
data list: *Node = (1, &(2, last))
data pair: *Pair = (none, [(none, 4), (none, 5)])
func sum(from: ?*Node) -> (s: u32) {
  s = 0
  while let node = from {
    s += node.n
    from = node.next
  }
}
test "a list and a tree" {
  assert sum(list) == 6 && sum(last.next) == 0
  assert pair.right.len == 2 && if let leaf = pair.right[1] { leaf.n == 5 && leaf.up == none } else { false }
}
```

```ents
type Row = [Id]Row
type Id = brand u32
type Grid = [Few][2]Cell
type Few = brand u32#2
type Cell = (up: ?*Grid, v: u32)
data grid: *mut Grid = mut [[(none, 1), (none, 2)], [(none, 3), (none, 4)]]
func at(g: *Grid, f: Few, i: u32#2) -> u32 => g[f][i].v
test "tables of themselves" {
  grid[1][0] = (grid, 9)
  assert at(grid, 1, 0) == 9 && at(grid, 1, 1) == 4
  assert if let up = grid[1][0].up { at(up, 0, 1) == 2 } else { false }
}
```

```ents
type A = (n: u32, a: A)
type B = (n: u32, c: [2]C)
type C = (b: B)
type D = [3]D
type E = ?E
```

```errors
type 'A' contains itself: a type can only refer to itself through a pointer or a slice
type 'C' contains itself: a type can only refer to itself through a pointer or a slice
type 'D' contains itself: a type can only refer to itself through a pointer or a slice
cannot make E optional: only a pointer or a slice has a none
```

## The elements of a literal in memory agree first

The elements of an array literal agree on one type before each goes to its place, in memory as in registers: a constant meets the type of the elements that have one, and not that of the place.

```ents
data a: *[2]u16 = [4:u8, 300]
data b: *[2](u16, u8) = [(4:u8, 1), (300, 2)]
data c: *[2][2]u16 = [[4:u8, 1], [300, 2]]
data d: *[2]i64 = [4:u16, 3:i16]
data e: *[2](n: []u8, v: u16) = [("a", 4:u8), ("b", 300)]
func f(a: u8, b: i16, c: u16) {
  let e1: *[2]u16 = &[300, a]
  let e2: *[2]i64 = &[c, b]
  let e3: []u16 = &[a, 300]
}
```

```errors
array elements must agree (widen 4:u8 or give this element a type): cannot assign int(300) to u8
cannot assign int(300) to u8
cannot assign int(300) to u8
elements have different types: i16 and u16 (write a cast, as in x as T)
cannot assign int(300) to u8
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
elements have different types: i16 and u16 (write a cast, as in x as T)
array elements must agree (widen a or give this element a type): cannot assign int(300) to u8
```

```ents
data a: *[2]u16 = [4:u8, 200]
data b: *[2](u16, u8) = [(4:u16, 1), (300, 2:u8)]
data c: *[2][2]u16 = [[4:u8; 2], [200, 2]]
data d: *[2]i64 = [4:u8, 3:i16]
data e: *[2](n: []u8, v: u32) = [(n: "a", v: 3:u16), (v: 60000, n: "bc")]
data f: *[2]u8#4 = [3:u16, 2:u16]
func g(x: u8, y: i16) -> i64 {
  let p: *[2]i64 = &[x, y]
  return p[0] + p[1]
}
test "each goes to its place from there" {
  assert a[1] == 200 && b[1].0 == 300 && c[0][1] == 4 && c[1][0] == 200 && d[1] == 3
  assert e[0].v == 3 && e[1].v == 60000 && e[1].n.len == 2 && f[0] == 3
  assert g(255, -1) == 254
}
```

A type that they agree on and that does not fit the place is said once, where the literal starts, and in a row of another literal at each element that does not fit. Where every element fits by its own type or by its value, the type they agree on says nothing.

```ents
data a: *[3]u8 = [4:u8, 1, 1:i32]
data b: []u8 = [1:i32, 4, 2:i32]
func f(b: i32) {
  let p: *[2]u8 = &[1, b]
  let q: *[2][2]u8 = &[[1:u8, 2:u8], [b, b]]
  let r: *[2]u8 = &[4:u8, 1:u16]
}
```

```errors
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign i32 to u8
```

## A literal in memory of what has no size

The elements of a sequence in memory each have an address, so what has no size is refused where a literal lays it out, as in a type. One value under `&` is a sequence of one.

```ents
type Z = (a: [0]u8, b: [0]u8)
data d = [[1:u8; 0]; 2]
data e: *Z = ([], [])
func nothing() {}
func a(z: [0]u8) -> u32 {
  let v = &[z, z]
  return v.len
}
func b(z: [0]u8) { let v = &(z, z) }
func c() { let v = &[nothing(); 2] }
func f() -> u32 {
  let v = &[1:u8; 0]
  return v.len
}
```

```errors
[2][0]u8 is a sequence in memory of [0]u8, which has no size: its elements would have no addresses of their own
[1]Z is a sequence in memory of Z, which has no size: its elements would have no addresses of their own
[2][0]u8 is a sequence in memory of [0]u8, which has no size: its elements would have no addresses of their own
[1]([0]u8, [0]u8) is a sequence in memory of ([0]u8, [0]u8), which has no size: its elements would have no addresses of their own
[2]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own
```

## A float literal beside a typed one, at any depth

The elements of an array agree on a type before each is given to its place, and those of an array of arrays, or of structs, agree part by part. A float literal that agrees with an `f32` is one, so its number is the nearest `f32`, also where the place then holds an `f64`. That is so in data and after `&` as it is by value.

```ents
type P = (x: f64, y: f64)
data rows: *[2][2]f64 = [[0.1, 1.5], [1.5:f32, 0.1]]
data repeated: *[2][2]f64 = [[0.1; 2], [1.5:f32, 0.1]]
data pairs: *[2](f64, u32) = [(1.5:f32, 1), (0.1, 2)]
data named: *[2](a: f64, b: f64) = [(a: 1.5:f32, b: 0.1), (b: 0.1, a: 0.1)]
data deep: *[2]([2]f64, f64) = [([0.1, 1.5:f32], 0.1), ([0.1, 0.5], 0.1)]
data points: *[2]P = [(0.1, 0.1:f32), (0.1, 0.1)]
data made: *[2]P = [P(0.1, 0.1:f32), (0.1, 0.1)]
data single: *[2]f64 = [1.5:f32, 0.1]
func at_run_time(k: f64, c: bool) -> *[2][2]f64 => &[[k, 1.5:f32], [0.1, 0.2]]
func alone() -> *[2](f64, f64) => &[(0.1:f32, 0.1), (0.1, 0.1)]
func value() -> [2][2]f64 => [[0.1, 1.5], [1.5:f32, 0.1]]
test "rounded where it agrees with an f32" {
  assert rows[0][0] == 0.1:f32 && rows[1][1] == 0.1:f32 && repeated[0][1] == 0.1:f32
  assert pairs[1].0 == 0.1:f32 && named[1].a == 0.1:f32 && single[1] == 0.1:f32
  assert deep[0].0[0] == 0.1:f32 && deep[1].0[0] == 0.1:f32
  assert points[1].y == 0.1:f32 && value()[0][0] == 0.1:f32
  let l = alone()
  assert l[1].0 == 0.1:f32
}
test "and as it is written where it does not" {
  assert named[0].b == 0.1 && named[1].b == 0.1 && deep[0].1 == 0.1 && points[1].x == 0.1
  assert made[1].y == 0.1 && made[0].x == 0.1
  let k = at_run_time(3.0, true)
  assert k[1][0] == 0.1
  let l = alone()
  assert l[1].1 == 0.1
}
```

What the two are given to does not matter, nor how they are written: by name in any order, beside a repeat, in the branches of an `if`.

```ents
type P = (x: f32, y: f64)
data rows: *[1][2]P = [[(0.1, 0.3:f32), (y: 0.1, x: 0.3)]]
data named: *[2][1]P = [[(y: 0.1:f32, x: 0.3)], [(0.3, 0.1)]]
func made(c: bool) -> *[2](f64, u32) => &[(1.5:f32, 1), (if c { 0.1 } else { 0.3 }, 2)]
func either(c: bool) -> *[2]P => &[(0.1, 0.1:f32), if c { (y: 0.1, x: 0.3) } else { (0.3, 0.3) }]
test "each is the f32's number" {
  assert rows[0][1].y == 0.1:f32 && rows[0][0].x == 0.1 && named[1][0].y == 0.1:f32
  assert made(true)[1].0 == 0.1:f32 && made(false)[1].0 == 0.3:f32
  assert either(true)[1].y == 0.1:f32 && either(false)[1].y == 0.3:f32
}
```

One that has its type keeps its number.

```ents
data d: *[3]f64 = [0.1:f32, 0.1:f64, 0.1]
data rows: *[2](f64, f64) = [(0.1:f64, 0.1), (0.1:f32, 0.1)]
test "typed" { assert d[1] == 0.1 && d[2] == 0.1 && rows[0].0 == 0.1 && rows[1].0 == 0.1:f32 }
```

A literal whose parts have the type of its place already is one of the elements all the same: a number written with its type, `0.7:f64`, is the one that is written, whatever is beside it.

```ents
data pairs: *[2](x: f64, y: u8) = [(x: 0.7:f32, y: 1), (x: 0.7:f64, y: 1:u8)]
data rows: *[2][2](f64, f32) = [[(0.7:f32, -2.5), (0.7, 2.0)], [(0.3, 0.3), (0.1:f64, 0.7:f32)]]
test "a typed number is itself" {
  assert pairs[0].x == 0.7:f32 && pairs[1].x == 0.7
  assert rows[0][1].0 == 0.7:f32 && rows[1][0].0 == 0.3 && rows[1][1].0 == 0.1
}
```

## What stands inside a literal and is no part of it

An argument of a call, an index, a condition and a statement inside a literal are values of their own: what they lay out lies in the data where it is written, before the literal around it.

```ents
func first(p: *[2]u32) -> u32 => p[0]
data words = [1:u32, 2, 3, 4]
func argument() -> *[2]u32 => &[7, first(&[1, 2])]
func index() -> *[2]u32 => &[7, words[first(&[1, 2]) & 3]]
func condition() -> *[2]u32 => &[7, if first(&[1, 2]) > 0 { 5 } else { 6 }]
func statement(c: bool) -> *[2]u32 => &[7, if c { return &[8, 9] } else { 6 }]
func row() -> *[2][1]u32 => &[[7], [first(&[1, 2])]]
test "each has its own" {
  let (a, b, c) = (argument(), index(), condition())
  assert a[0] == 7 && a[1] == 1 && b[1] == 2 && c[1] == 5 && row()[1][0] == 1
  assert statement(true)[1] == 9 && statement(false)[1] == 6
}
```

## The parts of a literal that names its fields

Its parts agree with those of the elements beside it by the names of the fields, in whatever order they are written.

```ents
func f(n: u32) -> *[3][2](x: i32, y: u32, z: u64) =>
  &[[(0, 1, n), (0, 1, 3)], [(x: 3, y: 1, z: 1), (z: 1, x: 7, y: n)], [(z: 0, x: 1, y: 0), (z: 1, y: 300, x: 200)]]
test "each is in its field" {
  let v = f(9)
  assert v[1][1].x == 7 && v[1][1].y == 9 && v[1][1].z == 1
  assert v[2][1].x == 200 && v[2][1].y == 300 && v[2][1].z == 1
}
```

## An element in an inner array after `&` that is widened

It is widened as it is anywhere, also where it stands in parentheses.

```ents known-bug=#927
func f(s: u8, k: f64, c: bool) -> f64 {
  let v: *[1][2]u64 = &[[2:u64, (s)]]
  let w: *[2][1]f64 = &[[k], [(if c { 1.5:f32 } else { -0.5 })]]
  return (v[0][1] to f64) + w[1][0]
}
test "the number that it is" { assert f(7, 0.5, true) == 8.5 }
```

So is what is computed in them:

```ents known-bug=#983
func f(s: u32, b: u64) -> u64 { let v = &[[b], [(s + 1)]]  return v[1][0] }
func g(s: u32, b: u64) -> u64 { let v = &[[b], [(s)]]  return v[1][0] }
test "the sum" { assert f(4, 9) == 5 && f(0xffffffff, 9) == 0 && g(4, 9) == 4 }
```

```ents known-bug=#983
func f(s: f32, b: f64) -> f64 { let v = &[[b, 1.0], [(s + 0.5), 2.0]]  return v[1][0] }
test "the sum" { assert f(4.0, 9.0) == 4.5 }
```

```ents
func f(s: u32, b: u64) -> u64 { let v = &[[b], [s + 1]]  return v[1][0] }
func g(s: f32, b: f64) -> f64 { let v = [[b], [(s + 0.5)]]  return v[1][0] }
test "the sum" { assert f(4, 9) == 5 && g(4.0, 9.0) == 4.5 }
```

## An address is the one that was computed

A store computes its address first and its value after. What the value changes of the variables, the globals and the memory that the address was computed from changes nothing of the address.

```ents
type P = (a: u32, b: u32, c: u32)
data xs = mut [0:u32; 4]
data ys = mut [0:u32; 4]
data ps = mut [P(0, 0, 0), P(0, 0, 0)]
func fills(c: bool) {
  let p: *mut [4]u32 = xs
  let q: *mut [4]u32 = ys
  p[..] = if c {
    p = q
    5
  } else { 6 }
}
func parts(c: bool) {
  let p = &ps[0]
  p.* = P(1, if c {
    p = &ps[1]
    2
  } else { 3 }, 4)
}
test "a fill whose value sets the variable" {
  fills(true)
  assert xs[0] == 5 && xs[3] == 5 && ys[0] == 0
}
test "a struct whose part sets the variable" {
  parts(true)
  assert ps[0].a == 1 && ps[0].b == 2 && ps[0].c == 4 && ps[1].b == 0 && ps[1].c == 0
}
```

The parts of a value are all computed before the first is stored, so what a part writes is written over.

```ents
type P = (a: u32, b: u32)
data d = mut P(0, 0)
func f(c: bool) {
  d.* = P(1, if c {
    d.a = 9
    2
  } else { 3 })
}
test "a part that writes the place" {
  f(true)
  assert d.a == 1 && d.b == 2
}
```

Nothing is stored in a place of no bytes, or read from it, and nothing is walked of an array of none. What picks the place, or gives the address, runs all the same.

```ents
type E = (z: [0]u8, n: u32)
data t: *mut [3]E = mut [([], 1), ([], 2), ([], 3)]
data nothing: *[0]u32 = []
global n: u32 = 0
func pick() -> u32#3 {
  n += 1
  return 1
}
func empty() -> *[0]u32 {
  n += 10
  return nothing
}
func f() { t[pick()].z = [] }
func g() -> u32 {
  let sum: u32 = 0
  for x in empty() { sum += x }
  return sum
}
test "each runs once" {
  f()
  assert n == 1
  assert g() == 0 && n == 11
}
```

## What a store cuts off

A store of 8 or 16 bits takes the low ones of a register, so a value that is masked or extended for its type alone is stored as it is. A mask that keeps fewer bits than the store, and an extension from fewer, are part of the value.

```ents
type P = (a: u8, b: u8)
type Q = (a: i16, b: u8)
data p = mut P(0, 0)
data q = mut Q(0, 0)
func masked(y: u64) { p.* = P((y to u8) & 0x7f, 1) }
func extended(y: i64) { q.* = Q((y to i8) to i16, 1) }
func cut(y: u64) { p.* = P(y to u8, y to u8) }
test "the value that was computed" {
  masked(200)
  assert p.a == 72 && p.b == 1
  extended(200)
  assert q.a == -56 && q.b == 1
  cut(0x1ff)
  assert p.a == 255 && p.b == 255
}
```

## What is taken of a slice in memory

A slice that lies in memory is an address and a length beside it, and each is loaded where it is used. An index that is proven reads the address alone.

```ents
type Row = (id: u32, cells: []mut u32)
data row: *mut Row = mut (id: 1, cells: mut [10, 20, 30])
data rows: *mut [2][]mut u32 = mut [mut [1, 2], mut [3, 4, 5]]
func get(r: *Row, i: u32) -> u32 {
  if i < r.cells.len { return r.cells[i] }
  return 0
}
func put(r: *Row, i: u32, n: u32) {
  if i < r.cells.len { r.cells[i] = n }
}
func add(r: *Row, i: u32, n: u32) {
  if i < r.cells.len { r.cells[i] += n }
}
func of_row(i: u32) -> u32 {
  if i < rows[1].len { return rows[1][i] }
  return 0
}
func of_rows(all: *[2][]mut u32, k: u32#2, i: u32) -> *u32 {
  assert i < all[k].len
  return &all[k][i]
}
test "an element of a slice in memory" {
  assert get(row, 2) == 30 && get(row, 3) == 0
  put(row, 1, 7)
  put(row, 3, 9)
  add(row, 1, 2)
  assert get(row, 1) == 9 && row.id == 1 && row.cells.len == 3
  assert of_row(2) == 5 && of_row(3) == 0 && of_rows(rows, 0, 1).* == 2
}
```

```ents known-bug=#952
type Row = (cells: []u32, id: u32)
func get(r: *Row, i: u32) -> u32 {
  if i < r.cells.len { return r.cells[i] }
  return 0
}
func seen(r: *(bytes: []u8), i: u32) -> u32 {
  if i < r.bytes.u32.len { return r.bytes.u32[i] }
  return 0
}
```

```wat same-wasm
(module
  (memory 1)
  (func $get (param $r i32) (param $i i32) (result i32)
    (if (i32.lt_u (local.get $i) (i32.load offset=4 (local.get $r)))
      (then (return (i32.load (i32.add (i32.load (local.get $r)) (i32.mul (local.get $i) (i32.const 4)))))))
    (i32.const 0))
  (func $seen (param $r i32) (param $i i32) (result i32)
    (if (i32.lt_u (local.get $i) (i32.div_u (i32.load offset=4 (local.get $r)) (i32.const 4)))
      (then (return (i32.load (i32.add (i32.load (local.get $r)) (i32.mul (local.get $i) (i32.const 4)))))))
    (i32.const 0)))
```

## Where data lies

Equal bytes that no program writes may lie once, and then where the type that reads them needs them. Each `mut` literal has bytes of its own, also beside an equal one.

```ents
data z = [9:u8]
data bytes = [1:u8, 0, 0, 0]
data word = [1:u32]
data same = [1:u32, 2]
data one = mut [1:u32, 2]
data other = mut [1:u32, 2]
test "a word is aligned" { assert bytes[0] == 1 && word[0] == 1 && (word.ptr as u32) % 4 == 0 && z[0] == 9 }
test "what is written is one's own" {
  one[0] = 7
  assert one[0] == 7 && other[0] == 1 && same[0] == 1 && (one as u32) != (other as u32)
}
```

The data and the globals of a module lie in the order they are written (9.0), whatever address each of them is: also a many-pointer, of rows or of numbers.

```ents
data a: [*][2]i32 = [[10, 11], [12, 13]]
data b: *[2]i32 = [1, 2]
test "rows" { assert (a as u32) < (b as u32) && a[1][0] == 12 && b[1] == 2 }
```

```ents known-bug=#943
data a: [*]i32 = [10, 11, 12, 13]
data b: *[2]i32 = [1, 2]
global c: [*]u8 = "abc"
data d: [*]mut u16 = mut [5, 6]
global e: *[2]u8 = "de"
data f: [*]u8 = "fgh"
data g = [7:i32]
test "numbers and strings" {
  assert (a as u32) < (b as u32) && (b as u32) < (c as u32) && (c as u32) < (d as u32)
  assert (d as u32) < (e as u32) && (e as u32) < (f as u32) && (f as u32) < (g as u32)
  assert a[3] == 13 && c[1] == 'b' && d[1] == 6 && f[2] == 'h'
}
```

An address in data is moved both ways, and a struct's fields lie in the order of its type, however the literal gives them.

```ents
type P = (a: u32, b: u8, c: u16)
data d = [1:u8, 2, 3, 4]
data moved: *[3]*u8 = [d.ptr + 2 - 1, d.ptr + 3, d.ptr + 1 + 1]
data ps: *[2]P = [(c: 3, a: 1, b: 2), (4, 5, 6)]
func made(x: u16) -> *P => &(c: x, a: 1, b: 2)
test "each is what is written" {
  assert moved[0].* == 2 && moved[1].* == 4 && moved[2].* == 3
  assert ps[0].a == 1 && ps[0].b == 2 && ps[0].c == 3 && ps[1].c == 6
  let p = made(3)
  assert p.a == 1 && p.b == 2 && p.c == 3
}
```

The address of a literal with a part that is computed is of one cell, written once for a repeat of it.

```ents
func f(x: u32) -> *[3]*[2]u32 => &[&[x, 1]; 3]
test "one cell" {
  let p = f(5)
  assert p[0][0] == 5 && p[1][0] == 5 && p[2][1] == 1 && p[0] == p[2]
}
```

## The length of a view, past 2^32 bytes

The bytes that a slice's length says are counted with 64 bits, so the length of a view is right where the memory could never hold them.

```ents
type P = (a: u32, b: u32, c: u32)
func f(s: []u32) -> u32 => s.u64.len
func h(s: []P) -> u32 => s.u64.len
func g(s: []u64) -> u32 => s.u32.len
test "counted whole" {
  assert f((8 as [*]u32, 0x40000002)) == 0x20000001
  assert f((8 as [*]u32, 0xffffffff)) == 0x7fffffff
  assert g((8 as [*]u64, 0x7fffffff)) == 0xfffffffe
  assert h((8 as [*]P, 0x20000001)) == 0x30000001
}
```

## What a `mut` literal lays out apart is written with it

`mut` before the literal of a `data` makes writable and its own what the literal lays out apart too, at every depth: an array for a pointer or a slice, a string, and what is written after `&`.

```ents
data a = [1:u8, 2]
data rows: *mut [3]*mut [2]u8 = mut [[1, 2], &[1, 2], "ab"]
data again: *mut [2][]mut u8 = mut ["ab"; 2]
data pairs: *mut [2]*mut (u8, u8) = mut [&(1, 2); 2]
data deep: *mut [1]*mut [2]*mut [2]u8 = mut [[[1, 2], &[1, 2]]]
data many: *mut [2][*]mut u8 = mut ["ab", [1, 2]]
data named: *mut [2](p: *mut [2]u8, n: u8) = mut [(n: 1, p: [1, 2]), (&"ab", 2)]
data s = "ab"
test "each is its own" {
  rows[0][0] = 9
  rows[1][1] = 8
  rows[2][0] = 7
  assert a[0] == 1 && a[1] == 2 && s[0] == 'a'
  assert rows[0][1] == 2 && rows[1][0] == 1 && rows[2][1] == 'b'
  again[0].ptr[0] = 5
  assert again[1][0] == 'a' && again[0][0] == 5
  pairs[0].0 = 6
  assert pairs[1].0 == 1 && pairs[0].1 == 2
  deep[0][0][0] = 5
  assert deep[0][1][0] == 1 && a[0] == 1
  many[0][0] = 5
  many[1][0] = 5
  assert s[0] == 'a' && a[0] == 1
  named[0].p[1] = 5
  named[1].p[1] = 5
  assert a[1] == 2 && s[1] == 'b' && named[0].p[0] == 1
}
```

```errors
index 0 on []mut u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
index 0 on []mut u8 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

```ents known-bug=#932
data k = [1:u8]
data ones: *mut [2]*mut u8 = mut [&1; 2]
data two: *mut [2]*mut u8 = mut [&1, &2]
test "a number too" {
  ones[0].* = 7
  two[0].* = 8
  assert ones[1].* == 1 && k[0] == 1 && two[1].* == 2
}
```

```ents known-bug=#933
data a: *mut (*mut [2]u8, u8) = mut ([1, 2], 3)
data b: *mut (s: []mut u8, p: *mut u8) = mut (p: &1, s: "ab")
data s = "ab"
test "in a struct" {
  a.0[0] = 5
  assert a.0[0] == 5 && a.0[1] == 2 && a.1 == 3
  b.s.ptr[0] = 'x'
  b.p.* = 4
  assert b.s.ptr[1] == 'b' && s[0] == 'a' && b.p.* == 4
}
```

Without the `mut` each is constant, and a pointer that writes is refused.

```ents
data a: *[2]*mut [2]u8 = [[1, 2], &[1, 2]]
data b: *[1][]mut u8 = ["ab"]
data c: *(*mut u8, u8) = (&1, 2)
```

```errors
a literal is constant: write `mut [1, 2]` for a *mut [2]u8
a literal is constant: write `mut [1, 2]` for a *mut [2]u8
a literal is constant: write `mut "ab"` for a []mut u8
a literal is constant: write `mut 1` for a *mut u8
```

## `mut` before a part that is held by value

An array, a tuple or a struct that a struct holds by value lies in it, so `mut` before its literal lays nothing out. It is given the type of its place, and what is written `mut` in it is a cell.

```ents
type Pair = (p: *mut u8, n: u8)
enum Slot { Empty, Full(p: *mut u8) }
data array: *(a: [1]*mut u8) = (a: mut [mut 7])
data repeat: *(a: [2]*mut u8) = (a: mut [mut 7; 2])
data tuple: *(a: (*mut u8, u8)) = (a: mut (mut 7, 1))
data struct_: *(a: Pair) = (a: mut (n: 1, p: mut 7))
data deep: *(a: [1](b: [1]*mut u8)) = (a: mut [mut (b: mut [mut 7])])
data grouped: *(a: [1]*mut u8) = (a: (mut [mut 7]))
data maybe: *(a: [2]?*mut u8) = (a: mut [mut 7, none])
data slots: *(a: [2]Slot) = (a: mut [Full(mut 7), Empty])
data numbers: *(a: [2]u8) = (a: mut [1, 2])
test "each is a cell" {
  array.a[0].* += 1
  repeat.a[0].* += 2
  tuple.a.0.* += 3
  struct_.a.p.* += 4
  deep.a[0].b[0].* += 5
  grouped.a[0].* += 6
  assert array.a[0].* == 8 && repeat.a[0].* == 9 && repeat.a[1].* == 7 && tuple.a.0.* == 10
  assert struct_.a.p.* == 11 && deep.a[0].b[0].* == 12 && grouped.a[0].* == 13
  assert numbers.a[1] == 2
  if let p = maybe.a[0] { p.* += 7 }
  assert if let p = maybe.a[0] { p.* == 14 } else { false }
  assert if let Full(p) = slots.a[0] { p.* == 7 } else { false }
}
```

It is laid out as without that `mut`.

```ents
data array: *(a: [1]*mut u8) = (a: mut [mut 7])
data tuple: *(a: (*mut u8, u8)) = (a: mut (mut 7, 1))
func f() -> u8 => array.a[0].* + tuple.a.0.*
```

```ents same-wasm
data array: *(a: [1]*mut u8) = (a: [mut 7])
data tuple: *(a: (*mut u8, u8)) = (a: (mut 7, 1))
func f() -> u8 => array.a[0].* + tuple.a.0.*
```

What is wrong in it is wrong all the same: the `mut` writes no part of it.

```ents
data a: *(a: [1]*mut u8) = (a: mut [7])
data b: *(a: [2]u8) = (a: mut [1, 2, 3])
```

```errors
cannot assign int(7) to *mut u8: an address needs an explicit cast (7 as *mut u8)
cannot assign [3]int(1|2|3) to [2]u8
```

## A def as the value of `data`

A def stands for the literal that it is, so `data` lays it out, and `mut` before it is a cell of its own.

```ents
def seven = 7
def half = 0.5
def letter = 'a'
data a = seven
data b: *mut u16 = mut seven
data c = mut half
data d: *u8 = letter
data e: *mut i16 = mut -seven
data f = seven as u64
test "laid out" {
  b.* += 1
  assert a.* == 7 && b.* == 8 && c.* == 0.5 && d.* == 'a' && e.* == -7 && f.* == 7
}
```

So is a def of any one value with its type: a bool, a number cast and typed again, or the same under a sign.

```ents
def yes = true:bool
def low = (300 as u8):u16
def few = 3:u8
data a = yes
data b = low
data c = mut low
data d: *u16 = few
data e = -(3:i8):i16
test "each is its value" { c.* = 7  assert a.* && b.* == 44 && c.* == 7 && d.* == 3 && e.* == -3 }
```

## Where an array that a zero ends lies

It lies before the other data wherever it is written (reference 9.0): as the value of a `data`, as an element, or in a struct.

```ents known-bug=#934
data a = [1:u8, 2, 3]
data list: *[2]*[!]u8 = ["ab", "cd"]
data one: **[!]u8 = [5, 6]
data pair: *(*[!]u8, u8) = ("ef", 1)
test "first" {
  let first = a as u32
  assert first == 8 + 3 * 4
  assert (list[0] as u32) < first && (list[1] as u32) < first && (one.* as u32) < first && (pair.0 as u32) < first
}
```

One written `mut` is a cell of its own, with its zero.

```ents
data v: *mut [3]*[!]u8 = mut [mut "ab", "cd", mut [1, 2]]
data w: *[!]u8 = "ab"
test "ends in its zero" {
  assert cstr_len(v[0]) == 2 && cstr_len(v[1]) == 2 && cstr_len(v[2]) == 2
  assert (v[0] as u32) != (w as u32)
}
```

## A repeat of none lays nothing out

`[&x; 0]` is an array of no elements, so nothing holds the address of `x`.

```ents
data empty: *[0]*u8 = [&5; 0]
data after = [1:u8]
test "no bytes" { assert empty.len == 0 && after[0] == 1 }
```

## The address of a literal beside another address

A literal after `&` that is given no type takes it from what it stands beside: another element of the array, another branch of the `if`, the other side of a comparison. It is laid out as a `let` with that type lays it out.

```ents
data big = [100:u64, 200]
func sum(c: bool) -> u64 {
  let rows = [&[1, 2], big]
  let one = if c { big } else { &[3, 4] }
  return rows[0][1] * 10 + rows[1][0] + one[0]
}
func cell(p: *u16, c: bool) -> u32 {
  let q = if c { p } else { &7 }
  let both = [&(300), p]
  return q.* as u32 + both[0].*
}
test "of the type of the other" { assert sum(true) == 220 && sum(false) == 123 && cell(&5, false) == 307 }
```

Rows of different lengths are slices of the type that all their elements agree on, and so is a row beside a slice.

```ents
func lengths(s: []u16) -> u32 {
  let r: u32 = 0
  for row in &[&[1, 2, 3], s, &[4], &[]] {
    r = r * 10 + row.len
    for x in row { r += x }
  }
  return r
}
func alone(c: bool) -> u32 {
  let rows = [&[1, 2:u8], &[300:u16, 4, 5]]
  let r: u32 = 0
  for x in if c { rows[0] } else { rows[1] } { r = r * 1000 + x }
  return r
}
test "rows" { assert lengths(&[10, 20]) == 12250 && alone(true) == 1002 && alone(false) == 300004005 }
```

A slice in a literal that is laid out is stored there where it is computed, its address and its length, and an `if` is the slice of each of its branches.

```ents
func rows(p: *[3]u32, q: *[3]u32, s: []u32, c: bool) -> u32 {
  let rows = &[s, p, if c { p } else { q }, &[s.len, 7]]
  let one = &(s, 5:u32)
  let r: u32 = 0
  for row in rows {
    r = r * 10 + row.len
    for x in row { r += x }
  }
  return r * 10 + one.0.len
}
data low = [1:u32, 2, 3]
data high = [4:u32, 5, 6]
test "computed rows" { assert rows(low, high, &[9, 9], true) == 210012 && rows(low, high, &[9, 9], false) == 210912 }
```

Strings alone in such a literal are slices, and beside bytes they are their bytes.

```ents
func bytes(p: *[3]u8, c: bool) -> u32 {
  let rows = [p, &["ab", "c"]]
  let names = [&["ab", "c"], &["de", "f"]]
  let s: []u8 = "xyz"
  let one = if c { s } else { &["ab"; 2] }
  let r = names[1].len * 10 + one.len
  for x in rows[1] { r = r * 10 + (x - 'a') }
  return r
}
test "strings" { assert bytes(&[1, 2, 3], true) == 23012 && bytes(&[1, 2, 3], false) == 24012 }
```

A string that is an element of a literal given no type is laid out with the literal, after what has a type.

```ents
func order(t: []u8) -> u32 {
  let names = &["ab", "c"]
  let more = [&["de", "f"], &["g", "hi"]]
  let mixed = &[t, "jk"]
  let one: []u8 = "xyz"
  return (one.ptr as u32) * 1000 + (names[0].ptr as u32) + more[1].len + mixed.len
}
test "after" { assert order("q") > 0 }
```

What cannot be laid out as the type of the other says so.

```ents
func a(p: *[2]u8) -> u32 { let s = [p, &[1, 300]]  return 0 }
func b(p: []u8, c: bool) -> u32 { let s = if c { p } else { &[1.5] }  return 0 }
func c(p: *[3]u8, x: u16) -> bool => p == &["ab", x]
func d(p: *[3]u8, c: bool) -> bool => p == &[if c { "ab" } else { "cd" }, "q"]
func e(p: *[2]bool) -> bool => p == &["ab"]
```

```errors
cannot assign int(300) to u8
cannot assign float(1.5) to u8
elements have different types: *[2]u8 and u16 (cast one explicitly)
cannot assign []u8 to u8
cannot use a string literal as bools
```

In a comparison the literal lies where no other value does, so the two are never equal. An element or a branch that has a type keeps it.

```ents
func a(p: *[2]i64) -> bool => p == &[1, 2] || &[1, 2] == p
func b(p: *u16) -> bool => p != &1
def first = 0
func c(s: []bool) -> bool => s == [&[true], &[false, true]][first]
func d(p: *[2]i64, c: bool) -> bool => p == (if c { &[1, 2] } else { &[3, 4] })
func e(p: *(u8, u16)) -> bool => p == &(1, 2)
data near = mut [1:i64, 2]
data other: *mut (u8, u16) = mut (1, 2)
data flags = mut [true]
test "apart" { assert !a(near) && !c(flags) && !d(near, true) && !d(near, false) && !e(other) && b(near as *u16) }
```

```ents
func d(p: [*]u8) -> bool => p == &[1, 2]
func e(s: []u8) -> bool => s == &[1, 2]
```

```errors
'==' cannot be applied to [*]u8 and *[2]u8: pointers of two types compare as numbers, (p as u32) == (q as u32)
'==' cannot be applied to []u8 and *[2]u8: a pointer is no slice: compare p[..] == s
```

```ents
func b(p: *u8) -> bool => p == &300
func c(p: *[2]u8) -> bool => p == &[1, 2, 3]
```

```errors
cannot assign int(300) to u8
cannot assign 3 elements to *[2]u8
```

Beside an address that may be none it is laid out as beside the address, and so may be none too. Beside a brand its elements are those that the brand is of, and it is of the brand.

```ents
type Ids = brand []u8
enum Color { Red, Green, Blue }
data colors: []Color = [Red, Blue]
data near = mut [1:u8, 2]
func cells(p: ?*[2]u8, s: ?[]u16, x: u32) -> u32 {
  let q = if x > 1 { p } else { &[1, 2] }
  let r = if x > 1 { &[1, 2, 3] } elif x == 1 { s } else { none }
  let rows = [s, &[4, 5], none]
  return (if let v = q { v[1] as u32 } else { 9 }) * 100 + (if let v = r { v.len } else { 9 }) * 10 + (if let v = rows[1] { v[1] ?? 0 } else { 9 })
}
func apart(p: ?*[2]u8, o: ?*u16) -> bool => p == &[1, 2] || o == &5
func ids(n: Ids, c: bool) -> u32 {
  let all = if c { n } else { &[7, 8, 9] }
  let maybe: ?Ids = &[1, 2]
  return (all[0] ?? 0) as u32 * 10 + (maybe ?? n).len
}
func named(s: []Color, c: bool) -> u32 {
  let rows = [s, &[Red], &[Red, Green, Blue]]
  return (if c { rows[2] } else { rows[0] }).len
}
test "of what may be none, brands and enums" {
  assert cells(none, none, 0) == 295 && cells(none, none, 1) == 295 && cells(&[3, 4], none, 2) == 435
  assert !apart(near, none)
  assert ids(&[3], true) == 32 && ids(&[3], false) == 72
  assert named(colors, true) == 3 && named(colors, false) == 2
}
```

```ents
type Ids = brand []u8
enum E { A, B }
func a(p: ?*[2]u8, c: bool) { let q = if c { p } else { &[300, 2] } }
func b(p: ?[]u8) -> bool => p == &[1, 2]
func c(p: ?*[2]u8) -> bool => p == &[1, 2, 3]
func d(n: Ids, c: bool) { let q = if c { n } else { "abc" } }
func e(p: *[2]E) { let q = [p, &["ab"]] }
func f() -> *[1][2]E => ["ab"]
func g() -> *[2]E => &["ab"]
```

```errors
cannot assign int(300) to u8
'==' cannot be applied to ?[]u8 and *[2]u8: a pointer is no slice: compare p[..] == s
cannot assign 3 elements to *[2]u8
branches have different types: *[3]u8 and Ids: give the value its type, as in let v: T = ..., and each branch is checked against T
cannot use a string literal as E values
cannot use a string literal as E values
cannot use a string literal as E values
cannot assign 1 element to *[2]E
```

In the value of a `data`, an array written `mut` beside an address is a cell of its own, which is written; a string written `mut` is one wherever it stands.

```ents
data first = mut [1:u8, 2]
data rows = mut [first, mut [3, 4], mut [5, 6]]
data texts = [mut "ab", mut "ab"]
data parts = [(first, 1), (mut [7, 8], 2)]
test "each is a cell of its own" {
  rows[1][0] = 9
  texts[0][0] = 'z'
  parts[1].0[1] = 3
  assert rows[1][0] == 9 && rows[2][0] == 5 && first[0] == 1
  assert texts[0][0] == 'z' && texts[1][0] == 'a' && parts[1].0[1] == 3 && rows[1][1] == 4
}
```

```ents
data first = mut [1:u8, 2]
data a = [first, mut [3, 400]]
data b = [first, mut [3, 4, 5]]
data c = [first, [3, 4]]
```

```errors
cannot assign int(400) to u8
cannot assign 3 elements to *mut [2]u8
elements have different types: *mut [2]u8 and [2]int(3|4) (cast one explicitly)
```

An element of an array that is held in registers has no address, whatever the array is a copy of.

```ents
type Bag = (id: u8, items: [3]u8)
func a() -> u32 { let s: [2]u8 = [1, 2]  let p = &s[0]  return 1 }
func b(bag: *Bag) -> u32 { let items = bag.items  let p = &items[1]  return 1 }
```

```errors
& requires a literal, a value in memory, or an element of an array, slice or many-pointer
& requires a literal, a value in memory, or an element of an array, slice or many-pointer: items is a copy of bag.items; for its address, write let items = &bag.items
```

Rows of different lengths are slices, each as long as it is written, also where what they hold is an address, and where the address of the rows is itself an element, which meets its type after the rows have agreed.

```ents
func held(s: []*f64, i: u32) -> f64 { if let p = s[i] { return p.* }  return 9.0 }
func pair(s: []*[2]u32, i: u32) -> u32 { if let p = s[i] { return p[0] * 1000 + p[1] }  return 9 }
func numbers() -> f64 {
  let p: [1]*[2][]*f64 = [&[&[&0.5, &0.25], &[&(0.25:f32), &(0.25:f32), &(0.125:f32)]]]
  return held(p[0][0], 1) + held(p[0][1], 2) + held(p[0][0], 2)
}
func part(v: *f64) -> f64 {
  let p: (n: u32, rows: *[3][]*f64) = (1, &[&[&0.5], &[v, &0.25, &0.125], &[&(2.0:f32), v]])
  return held(p.rows[1], 0) + held(p.rows[2], 0)
}
func arrays(b: u8) -> u32 {
  let p: [2]*[2][]*[2]u32 = [&[&[&[7, (255:u8)], &[b, 0]], &[&[0, 0]]], &[&[&[1, 1]], &[&[1, 1]]]]
  return pair(p[0][0], 1) + pair(p[0][0], 0) + pair(p[1][1], 0)
}
test "each row has what was written in it" {
  assert numbers() == 9.375 && part(&1.5) == 3.5 && arrays(3) == 11256
}
```

```ents
func f(v: *f32) {
  let p: [1]*[2][]*f64 = [&[&[v, &0.25], &[&0.5, &0.5, &0.5]]]
}
```

```errors
cannot assign *f32 to *f64
```

An element that holds an array of no elements holds nothing there to agree on, whatever the numbers beside it are of.

```ents
type Row = (a: u32, empty: [0]u32, n: u64)
data table: *[2]Row = [(7:u8, [], 1:u8), (n: 2, a: 200, empty: [])]
func at(rows: []Row, i: u32) -> u64 => if let row = rows[i] { (row.a to u64) * 10 + row.n } else { 0 }
func given(b: u8, w: u32, i: u32) -> u64 => at(&[(b, [], 1), (w, [], b), (empty: [], a: 1, n: 3)], i)
test "each number in its place" {
  assert at(table, 0) == 71 && at(table, 1) == 2002
  assert given(5, 700, 0) == 51 && given(5, 700, 1) == 7005 && given(5, 700, 2) == 13 && given(5, 700, 3) == 0
}
```

## A literal is laid out as the type it meets last

A literal behind an address that is written with no type is laid out for what it is read as. It may agree with other literals first, where a narrower number among them decides what they are, and meet the type of its place after: as the receiver of a method, as an element that is picked, in a set of sets. It is laid out as that type, however deep it stands, also where the type it would have by itself is the one that is wanted.

```ents
func last(r: [2]*(*i32, u8)) -> i32 => r[0].0.*
test "elements that are a receiver" {
  assert [&(&9, 1), &(&(7:i8), 1)].last() == 9
}
```

```ents
func one(r: *(*i32, u8)) -> i32 => r.0.*
func pick(c: bool) -> i32 => (if c { &(&9, 1) } else { &(&(7:i8), 1) }).one()
test "branches that are a receiver" {
  assert pick(true) == 9 && pick(false) == 7
}
```

```ents
func rows(q: *(*[2]i32, u8), a: i8) -> i32 {
  let v = [[q, q], [&(&[3, 9], 1), &(&[a, 7], 1)]]
  return v[1][0].0[1] * 10 + v[1][1].0[0]
}
data d: *(*[2]i32, u8) = (&[1, 2], 1)
test "a set of sets" {
  assert rows(d, 5) == 95
}
```

```ents
func first(p: *(*i32, u8)) -> i32 => p.0.*
func other(p: *[1]*(*i32, u8), i: u32) -> i32 => (p[i] ?? [&(&9, 1), &(&(7:i8), 1)][0]).first()
data d: *[1]*(*i32, u8) = [&(&5, 1)]
test "an element that is picked" {
  assert other(d, 0) == 5 && other(d, 1) == 9
}
```

An array written out for a cell that holds the address of its elements has their type from there too.

```ents
func wide() -> *(*[]*[2]i16, u8) => &(&[&[7:i8, 1], &[7:u8, 2]], 1)
func numbers() -> [1]*[]*i16 => [&[&(7:i8), &(8:u8)]]
data rows: *[1]*[]*[2]i16 = [&[&[7:i8, 1], &[7:u8, 2]]]
func second(p: *[]*[2]i16) -> i16 { if let row = p.*[1] { return row[1] }  return 0 }
func last(p: *[]*i16) -> i16 { if let n = p.*[1] { return n.* }  return 0 }
test "they are of one type" { assert second(wide().0) == 2 && last(numbers()[0]) == 8 && second(rows[0]) == 2 }
```

A cell of the narrower type is no place for what the program stores there: the bytes after it are other data's.

```ents
func sum(p: [2]*(*(i32, i32, i64), u8)) -> i64 => p[0].0.0 as i64 * 1000 + p[0].0.1 as i64 * 100 + p[0].0.2 * 10 + p[1].1 as i64
func made(x: i64) -> i64 => [&(&(1, 2, x), 1), &(&((7:i8), (8:i8), x), 4)].sum()
test "what is stored stays in its cell" {
  assert made(3) == 1234
}
```

Three deep, with the narrower number in another literal than the one that is read, and a part known where it runs in another still.

```ents
func deep(r: *(*(*u32, i64), u16)) -> i64 => r.0.0.* as i64 * 10000 + r.0.1 * 100 + r.1 as i64
func f(c: u32, a: i8) -> i64 => (if c == 0 { &(&(&7, 5), 3) } elif c == 1 { &(&(&(8:u8), a), 4) } else { &(&(&9, 6), 5) }).deep()
test "three deep" {
  assert f(0, 1) == 70503 && f(1, -2) == 79804 && f(2, 1) == 90605
}
```

A literal is open until it has met its place, however often a set has laid it out for its members.

```ents
func m(p: *[1]*(u64, u8)) -> u64 => p[0].0
func g(c: bool, w: u32) -> u64 => (if c { &[&(w, 3)] } else { &[&(6, 7)] }).m()
test "an address in a branch" {
  assert g(true, 9) == 9 && g(false, 9) == 6
}
```

```ents
func m(p: *[1]*i64) -> i64 => p[0].*
func g(c: bool) -> i64 => (if c { &[&2] } else { &[&(5:u32)] }).m()
test "an address of a number in a branch" {
  assert g(true) == 2 && g(false) == 5
}
```

What is cast, or viewed, stays laid out as it is by itself.

```ents
func g(p: *(u32, u8)) -> u32 => p.0
func f() -> u32 => g((&(1, 2)) as *(u32, u8))
func b() -> u8 => (&(258, 2)).0 as u8 + (&[257:u16, 5]).u8[2]
test "the type of the cast" {
  assert f() == 1 && b() == 7
}
```

## A number behind an address takes its type where it meets one

A literal type keeps every value it may be, and takes a default only where nothing concrete decides (reference 3.3). So does a number inside a literal that is written after `&`, however deep it is: a set of such literals agrees on what is written, and no number is an `i32` before the set has met its place.

```ents
func first(p: [2]*i64) -> i64 => p[0].*
test "a number past i32 beside a narrower one" {
  assert first([&5000000000, &(7:i8)]) == 5000000000
  assert [&5000000000, &(7:i8)].first() == 5000000000
  assert [&(7:i8), &5000000000].first() == 7
  assert [&5000000000, &6].first() == 5000000000
}
```

```ents
func first(p: [2]*(*i64, u8)) -> i64 => p[0].0.*
func one(p: *(*i64, u8)) -> i64 => p.0.*
func three(p: *(*(*i64, i8), u8)) -> i64 => p.0.0.* + p.0.1 as i64
test "behind two addresses, and three" {
  let q: [2]*(*i64, u8) = [&(&5000000000, 1), &(&(7:i8), 1)]
  assert first(q) == 5000000000
  assert first([&(&5000000000, 1), &(&(7:i8), 1)]) == 5000000000
  assert [&(&5000000000, 1), &(&(7:i8), 1)].first() == 5000000000
  assert [&(&5000000000, 1), &(&6, 1)].first() == 5000000000
  assert (&(&5000000000, 1)).one() == 5000000000
  assert (&(&(&5000000000, 1), 2)).three() == 5000000001
}
```

```ents
func one(p: *i64) -> i64 => p.*
func pick(c: u32) -> i64 => one(if c == 1 { &5000000000 } else { &(7:i8) })
func deep(p: *(*i64, u8)) -> i64 => p.0.* + p.1 as i64
func either(c: u32) -> i64 => (if c == 1 { &(&5000000000, 1) } elif c == 2 { &(&(7:i8), 2) } else { &(&-5000000000, 3) }).deep()
test "in the branches of an if" {
  assert pick(1) == 5000000000 && pick(0) == 7
  assert (&5000000000).one() == 5000000000
  assert either(1) == 5000000001 && either(2) == 9 && either(3) == -4999999997
}
```

```ents
func first(p: [2]*u64) -> u64 => p[0].*
func small(p: [2]*u32) -> u32 => p[0].*
func exact(p: [2]*(*f64, u8)) -> f64 => p[0].0.*
func rows(p: *[2]*[2]i64) -> i64 => p[1][0] + p[0][1]
test "past i64, past i32, and a float that an f32 rounds" {
  assert [&0xffffffffffffffff, &7].first() == 0xffffffffffffffff
  assert [&4000000000, &(7:u8)].small() == 4000000000
  assert [&(&0.1, 1), &(&(0.5:f32), 1)].exact() == 0.1
  assert (&[&[1:i8, 2], &[5000000000, 3]]).rows() == 5000000002
}
```

The parts of a literal that are known where it runs are of one type, and what is written beside them still of none.

```ents
func sum(p: [2]*(*i64, i64)) -> i64 => p[0].0.* + p[0].1 + p[1].1
func made(x: i64, y: i32) -> i64 => [&(&5000000000, x), &(&(7:i8), y)].sum()
test "beside a value from a register" {
  assert made(3, 4) == 5000000007
}
```

What a number does not fit is said against the type it meets, where the number is written.

```ents
func first(p: [2]*u8) -> u8 => p[0].*
func f() -> u8 => [&300, &7].first()
func g() -> u8 => first([&7, &300])
```

```errors
cannot assign int(300) to u8
cannot assign int(300) to u8
```

```ents
func one(p: *u8) -> u8 => p.*
func f(c: bool) -> u8 => one(if c { &300 } else { &400 })
```

```errors
cannot assign int(300) to u8
cannot assign int(400) to u8
```

Where a narrower number stands beside it and no place says more, the set has that number's type, and the other has to fit it.

```ents
func f() -> i8 { let v = [&300, &(7:i8)]  return v[0].* }
```

```errors
cannot assign int(300) to i8
```

The default is taken where the literal is closed, as nothing more can come: a `let` with no type, an operator, a part of it that is read.

```ents
func f() -> i32 { let v = [&5000000000, &6]  return v[1].* }
func g() -> i32 => (&5000000000).* + 1
func h() -> u32 => (&[5000000000, 1]).len
```

```errors
5000000000 doesn't fit i32
5000000000 doesn't fit i32
5000000000 doesn't fit i32
```

And so its data is laid out once. A literal that takes its default, or has a type by itself, lies where it is read; one that takes its type from the others of its set after those.

```ents
export func f() -> i32 { let v = [&(&5, &(6:u8)), &(&(7:i16), &8)]  let w = &9  return w.* + v[0].1.* as i32 }
```

```ents
export func f() -> i32 { let v = [&[2, 3], &[4:u8], &[5, 6, 7]]  let w = &9  return w.* + v[2].len as i32 }
```

```ents
func m(v: [2]*(*i64, *u8)) -> i32 => v[0].1.*
export func f() -> i32 { let v = [&(&5, &6), &(&(7:i8), &8)].m()  let w = &9  return w.* + v }
```

A receiver whose literals are of one type meets its parameter as an argument does, and the literals lie in the order written; where the parameter decides what they are, they wait as any set does. The strings in a literal go with it.

```ents
func m(p: [2]*(*i64, u8)) -> i64 => p[0].0.*
export func f() -> i64 { let r = [&(&(5:u32), 1:u8), &(&(6:u32), 2:u8)].m()  let w = &3  return r + w.* as i64 }
export func g() -> i64 { let r = [&(&(5:u32), 1:u8), &(&(6:i32), 2:u8)].m()  let w = &3  return r + w.* as i64 }
```

```ents
func m(v: [2]*([]u8, i64)) -> u32 => v[0].0.len
export func f() -> u32 { let v = [&("a", 3), &("bc", 4:u8)]  let w = &5  return v[0].0.len + w.* as u32 }
export func g() -> u32 => [&("ab", 3:u8), &("c", 4:u8)].m()
export func h() -> u32 => m([&("d", 3), &("ef", 4)])
export func k(c: bool) -> u32 { let v = if c { &(("a", 1:u8), 3:u8) } else { &(("b", 2:u8), 4) }  return v.0.0.len }
```

The address of a string, beside literals whose place gives them their type.

```ents
func rows(c: bool) -> []*[]u8 => if c { &[&[1]] } else { &[&"ef", &[3, 4]] }
func typed(c: bool) -> []*[]u8 => if c { &[&"ef", &[3, 1:u8]] } else { &[&[1:u8]] }
test "each row has its own length" {
  let (a, b) = (rows(true), rows(false))
  assert a.len == 1 && b.len == 2
  if let row = b[0] { assert (row.*[1] ?? 0) == 'f' }
  if let row = typed(true)[1] { assert (row.*[1] ?? 0) == 1 && row.*.len == 2 }
}
```

```ents
func total(rows: []*[]u8) -> u32 { let n = 0:u32  for row in rows { for byte in row.* { n += byte as u32 } }  return n }
func both(p: [2]*[]*[]u8) -> u32 => total(p[0].*) * 1000 + total(p[1].*)
func pairs(p: [2]*[2]*[2]u8) -> u32 => p[0][0][1] as u32 * 1000 + p[0][1][0] as u32
func branches(c: bool, d: bool) -> u32 => total(if c { if d { &[&"ab"] } else { &[&"q"] } } else { &[&"c", &[1]] })
func picked(b: u8) -> u32 => both(([&[&[9], &[b], &"d"], &[&[9, 7], &""]], [&[&[127], &"v"], &[&[1, 255]]]).1)
func fixed(c: bool, b: u8) -> u32 => pairs(if c { [&[&[0, 255], &[9, 9]], &[&[b, 7], &[9, 1]]] } else { [&[&[b, 1], &"ld"], &[&[b, 255], &[1, 7]]] })
test "a string among rows of numbers" {
  assert branches(true, true) == 195 && branches(true, false) == 113 && branches(false, true) == 100
  assert picked(5) == 245256 && fixed(true, 5) == 255009 && fixed(false, 5) == 1108
}
```

```ents
func len(x: u32) -> u32 => x
func a() -> u32 => [&"ab", &"cde"][0].len()
func b(c: bool) -> u32 => (if c { &"ab" } else { &"cde" }).len()
```

```errors
cannot call non-function type: u32 ('len' is a field here, and a field wins over the function 'len': write len(...))
branches have different types: *[2]u8 and *[3]u8
```

A string after `&` is given to what the pointer points to, as any literal there is, and what is wrong is said of the string.

```ents
func a() { let p: *u32 = &"ab" }
func b(c: bool) { let p: *(a: u32) = if c { &"ab" } else { &"cd" } }
func d() { let p: *u8 = &"a" }
func e() { let p: ?*u32 = &"ab" }
func f() { let p: *mut u32 = &"ab" }
func g() { let p: *[2]bool = &"ab" }
func h() { let p: *[!]u16 = &"abc" }
```

```errors
cannot assign *[2]u8 to u32
cannot assign *[2]u8 to (a: u32)
cannot assign *[2]u8 to (a: u32)
cannot assign *[1]u8 to u8
cannot assign *[2]u8 to u32
a literal is constant, and a *mut u32 is writable: declare a cell, `data name: *mut u32 = mut "ab"`, and use its name
cannot assign *[2]u8 to u32
cannot use a string literal as bools
cannot assign a string of 3 bytes to *[!]u16: it is no whole number of u16 elements
```

```ents
func a() { let p: *[3]u8 = &"ab" }
func b(p: *[3]u8) {}
func d() { b(&"ab") }
func g() { (&"ab").b() }
func e() { let p: []u32 = &"ab" }
func f() { let p: *mut [2]u8 = &"ab" }
```

```errors
cannot assign a string of 2 bytes to *[3]u8
argument 1: cannot assign a string of 2 bytes to *[3]u8
receiver: cannot assign a string of 2 bytes to *[3]u8
cannot assign a string literal to []u32
a literal is constant, and a *mut [2]u8 is writable: declare a cell, `data name = mut "ab"`, and use its name
```

## Literals that agree only on the type of their place

The elements of an array written out agree by themselves, and where they do not, on the type that their place gives them (reference 3.3: a written struct type fixes the order of the fields). So it is for the literal after an `&` that is a method's receiver, and for an array of which an element is taken: the place says what the element is.

```ents
func second(p: *[2]*(x: i32, y: i32)) -> i32 => p[1].x
func of(p: *(x: i32, y: i32)) -> i32 => p.x
func deep(p: *(*(x: i64, y: i32), u8)) -> i64 => p.0.x
func f() -> i32 => (&[&(x: 1, y: 2), &(y: 3, x: 4)]).second()
func g() -> i32 => [&(x: 1, y: 2), &(y: 3, x: 4)][1].of() + of([&(x: 1, y: 2), &(y: 3, x: 4)][0])
func h(x: i8) -> i64 => [&(&(x: 1, y: 2), 1), &(&(y: 3, x:), 2)][1].deep()
func k() -> i32 { let v: (x: i32, y: i32) = [(x: 1, y: 2), (y: 3, x: 4)][1]  return v.x * 10 + v.y }
test "each is laid out as its place says" {
  assert f() == 4 && g() == 5 && h(7) == 7 && k() == 43
}
```

A string beside a row, or beside numbers, is no element of theirs by itself, as it is an address. In a literal after `&` the place says what the elements are, and there it is its bytes.

```ents
func numbers(p: []u8) -> u32 { let n = 0:u32  for x in p { n = n * 3 + x as u32 }  return n }
func rows(p: *[2][2]u8) -> u32 => numbers(&p[0]) * 1000 + numbers(&p[1])
func branches(t: bool) -> *[2][2]u8 => if t { &[[7, 9], "gl"] } else { &[[9, 9], "sc"] }
func stored(t: bool, b: u8) -> *[2][2]u8 => if t { &[[b, 9], "gl"] } else { &["ab", [b, 1]] }
func elements() -> [2]*[2][2]u8 => [&[[7, 9], "gl"], &["ab", "cd"]]
func deeper(t: bool) -> *[2][2][2]u8 => if t { &[[[7, 9], "gl"], ["ab", "cd"]] } else { &[["ab", "cd"], [[7, 9], "gl"]] }
func bytes(t: bool) -> []u8 => if t { &[1, "ab"] } else { &["abc", 5, 6] }
func parted() -> (*[2][2]u8, u8) => (&[[7, 9], "gl"], 3)
test "each is what the place says" {
  let gl = 30417:u32
  assert rows(branches(true)) == gl && rows(branches(false)) == 36444 && (&[[7, 9], "gl"]).rows() == gl
  assert rows(stored(true, 7)) == gl && rows(stored(false, 2)) == 389007
  assert rows(elements()[0]) == gl && rows(elements()[1]) == 389397 && rows(parted().0) == gl
  assert rows(&deeper(true)[0]) == gl && rows(&deeper(false)[1]) == gl && rows(&deeper(true)[1]) == 389397
  assert numbers(bytes(true)) == 398 && numbers(bytes(false)) == 11415 && (&[1, "ab"]).numbers() == 398
}
```

```ents
func a(t: bool) { let v = if t { &[[7, 9], "gl"] } else { &[[9, 9], "sc"] } }
func b(t: bool) -> *[2][2]u8 => if t { &[[7, 9], [7, 300]] } else { &["gl", [1, 2]] }
func e(t: bool) -> *[2][2]u8 => if t { &[[7, 9], [7, 3]] } else { &["gla", [1, 2]] }
func d(t: bool) -> bool => &[[7, 9], "gl"] == &["ab", "cd"]
```

```errors
elements have different types: *[2]u8 and [2]int(7|9) (cast one explicitly)
elements have different types: *[2]u8 and [2]int(9) (cast one explicitly)
cannot assign int(300) to u8
cannot assign a string of 3 bytes to [2]u8
elements have different types: *[2]u8 and [2]int(7|9) (cast one explicitly)
```

So does the one that is repeated.

```ents
func sum(r: [2]*[2]*(x: u16, y: i64)) -> i64 => r[1][0].y + r[1][1].x as i64
test "a repeat that is a receiver" {
  assert [&[&(x: 1, y: 2), &(y: 85:u8, x: 3)]; 2].sum() == 5
}
```

The type reaches the literal through whatever gives it: the branches of an `if`, nested or after a statement, a fallback, an element, a part, an assignment.

```ents
type R = (a: u64, b: u32)
type S = (rows: []R, n: u8)
func len(p: []R) -> u32 => p.len
func branch(c: bool, w: u64, k: u32) -> u32 => len(if c { &[(a: w, b: k)] } else { &[(a: w, b: k), (b: k, a: w)] })
func typed(c: bool, w: u64, k: u32) -> u32 { let v: []R = if c { &[(a: w, b: k)] } else { &[(a: w, b: k), (b: k, a: w)] }  return v.len }
func nested(c: bool, d: bool, w: u64, k: u32) -> u32 =>
  len(if c { &[(a: w, b: k)] } else { if d { &[(a: w, b: k), (b: k, a: w)] } else { &[(b: k, a: w), (a: w, b: k), (a: w, b: k)] } })
func last(c: bool, w: u64, k: u32) -> u32 => len(if c { while k == 0 { k = 1 }  &[(a: w, b: k), (b: k, a: w)] } else { &[(b: k, a: w)] })
func fallback(q: *[1][]R, i: u32, w: u64, k: u32) -> u32 => len(q[i] ?? &[(a: w, b: k), (b: k, a: w)])
func element(w: u64, k: u32) -> u32 { let v: [2][]R = [&[(a: w, b: k), (b: k, a: w)], &[(b: k, a: w)]]  return v[0].len * 10 + v[1].len }
func part(c: bool, w: u64, k: u32) -> u32 {
  let s = S(if c { &[(a: w, b: k), (b: k, a: w)] } else { &[(b: k, a: w)] }, 1)
  s = (n: 1, rows: if s.rows.len == 2 { &[(a: w, b: k), (b: k, a: w), (a: w, b: k)] } else { s.rows })
  return s.rows.len
}
func result(c: bool, w: u64, k: u32) -> []R { return if c { &[(a: w, b: k), (b: k, a: w)] } else { &[(b: k, a: w)] } }
data one: *[1][]R = [&[(a: 1, b: 2)]]
test "the type reaches each" {
  assert branch(true, 1, 2) == 1 && branch(false, 1, 2) == 2 && typed(true, 1, 2) == 1 && typed(false, 1, 2) == 2
  assert nested(true, true, 1, 2) == 1 && nested(false, true, 1, 2) == 2 && nested(false, false, 1, 2) == 3
  assert last(true, 1, 2) == 2 && last(false, 1, 2) == 1 && fallback(one, 0, 1, 2) == 1 && fallback(one, 1, 1, 2) == 2
  assert element(1, 2) == 21 && part(true, 1, 2) == 3 && part(false, 1, 2) == 1 && result(true, 1, 2).len == 2
}
```

A number that fits only the wider type is given to it where the literals are apart. The elements of one array still agree first.

```ents
func second(p: *[2]*u16) -> u16 => p[1].*
func f(c: bool) -> u16 => second(if c { &[&(1:u8), &300] } else { &[&(1:u8), &(2:u16)] })
test "300 is a u16" { assert f(true) == 300 && f(false) == 2 }
```

```ents
func second(p: []u16) -> u16 => p[1] ?? 0
func f(c: bool, x: u8) -> u16 => second(if c { &[x, 300] } else { &[1, 2] })
```

```errors
array elements must agree (widen x or give this element a type): cannot assign int(300) to u8
```

A branch with no value gives none for the place of an address.

```ents known-bug=#969
func len(s: []u32) -> u32 => s.len
func f(c: bool, w: u32) -> u32 => len(if c { } else { &[w, 2, 3] })
```

```errors
argument 1: cannot assign () to []u32
```

Numbers that no type of theirs holds together are given each to the number of the place.

```ents
func sum(p: *[2]*(i32, i64)) -> i64 => p[0].0 as i64 * 10 + p[1].0 as i64
func f(a: i8, b: u8) -> i64 => (&[&(a, 1), &(b, 2)]).sum()
func g(a: i8, b: u8) -> i64 => [&[&(a, 1), &(b, 2)]][0].sum()
test "an i8 and a u8 for an i32" {
  assert f(-1, 200) == 190 && g(1, 2) == 12
}
```

What the literals are by themselves comes first: a field of theirs wins over the function, and a function named as a field of its parameter is one that literals by position do not have.

```ents
func x(p: *(x: i32, y: i32)) -> i32 => p.x
func f() -> i32 => [&(1, 2), &(3, 4)][1].x()
test "the names are the parameter's" { assert f() == 3 }
```

```ents
type P = (x: i32, y: i32)
func x(p: *P) -> i32 => p.x
func f() -> i32 => [&(x: 1, y: 2), &(x: 3, y: 4)][1].x()
func g(q: *P) -> i32 => [q, &(1, 2)][0].x()
```

```errors
cannot call non-function type: i32 ('x' is a field here, and a field wins over the function 'x': write x(...))
cannot call non-function type: i32 ('x' is a field here, and a field wins over the function 'x': write x(...))
```

The rows of a literal that is laid out are laid out with it, with no `&` of their own, also where the literal is a receiver and meets its type after it was read.

```ents
func pick(p: *[2]*[2]i32) -> i32 => p[0][1] * 10 + p[1][0]
func at(p: *[2][]i32) -> u32 => p[0].len * 10 + p[1].len
func f() -> i32 => (&[[1, 2], [3, 4]]).pick()
func g(c: bool) -> i32 => (if c { &[[1, 2], [3, 4]] } else { &[[1, 2], [5, 6]] }).pick()
func h(q: *[2]i32) -> i32 => (&[q, [3, 4]]).pick()
func k() -> u32 => (&[[1, 2], [3, 4, 5]]).at()
data d: *[2]i32 = [7, 8]
test "rows" {
  assert f() == 23 && g(true) == 23 && g(false) == 25 && h(d) == 83 && k() == 23
}
```

```ents
func pick(p: *[2]*[2]i32) -> i32 => p[0][1]
func f(x: i32) -> i32 => (&[[1, x], [3, 4]]).pick()
```

```errors
an element of *[2]*[2]i32 is laid out at compile time: its values must be constants
```

An address that is refused is said inside its parentheses, and of each branch of an `if`, as of an argument.

```ents
func m(p: *(i32, i32)) -> i32 => p.0
func f(n: u32, xs: *[2]*(i32, u8), d: *(i32, u8)) -> i32 => (xs[n] ?? d).m()
func g(n: u32, xs: *[2]*(i32, u8), d: *(i32, u8)) -> i32 => (if n == 1 { xs[0] } else { d }).m()
```

```errors
receiver: cannot assign *(i32, u8) to *(i32, i32)
receiver: cannot assign *(i32, u8) to *(i32, i32)
receiver: cannot assign *(i32, u8) to *(i32, i32)
```

A message shows a literal inside another with the numbers that it is written with.

```ents
func f(n: u32) -> i32 { let v = [&(&(x: 1, y: 2), 1), &(&(y: 3, x: 4), 2)]  return 0 }
func g(a: i8) -> i32 { let v = [&[a; 1], &[21:u8]]  return 0 }
```

```errors
elements have different types: *(*(x: int(1), y: int(2)), int(1)) and *(*(y: int(3), x: int(4)), int(2)) (cast one explicitly)
elements have different types: i8 and u8 (write a cast, as in x as T)
```

## A part that is taken of a literal

What is taken of a tuple or an array written out is given the type that the place wants, as the literal is where it stands alone (reference 3.3: the compiler follows the value through tuple fields and array indices, and an addressed literal takes its layout from what it meets, "even inside a composite or through a projection"). It shows where the elements do not agree by themselves, a signed number beside an unsigned one. The other parts are given none.

```ents
func sum(v: *[2]*i32) -> i32 => v[0].* + v[1].*
test "a part of a tuple" {
  let v: *[2]*i32 = (1, &[&(3:i16), &(4:u16)]).1
  let w: *[2]*i32 = (x: 1, y: &[&(3:i16), &(5:u16)]).y
  let x: *[2]*i32 = (1, (2, &[&(3:i16), &(6:u16)])).1.1
  assert sum(v) == 7 && sum(w) == 8 && sum(x) == 9
  assert sum((&[&3, &4], &[&(3:u8), &(7:i8)]).1) == 10
  assert (&[&3, &4], &[&(3:u8), &(7:i8)]).1.sum() == 10
}
```

```ents
func both(v: [2]*[2]*i32) -> i32 => v[0][0].* + v[1][1].*
test "of rows, one of which is taken" {
  assert ([&[&2147483647, &1], &[&0, &-2147483648]], [&[&1, &(32767:i16)], &[&1073741823, &(65535:u16)]]).1.both() == 65536
}
```

Through branches, an element, and what is taken in turn of that:

```ents
func f(c: bool) -> i32 { let v: *[2]*i32 = (if c { (1, &[&(3:i16), &(4:u16)]) } else { (2, &[&(3:i16), &(5:i16)]) }).1  return v[1].* }
func g() -> i32 { let v: *[2]*i32 = (1, [&[&(3:i16), &(4:u16)], &[&1, &2]]).1[0]  return v[1].* }
func h() -> i32 { let v: *[2]*i32 = [(1, &[&(3:i16), &(4:u16)]), (2, &[&1, &2])][0].1  return v[1].* }
func k() -> i64 { let v: *i64 = ((1, [(2, &5000000000), (2, &6)]).1)[0].1  return v.* }
test "whichever way it is taken" {
  assert f(true) == 4 && f(false) == 5 && g() == 4 && h() == 4 && k() == 5000000000
}
```

And through the address of an array, whose elements are addresses: the array is laid out as one of what is wanted, also where the index is worked out as the program runs.

```ents
func deref(p: *i64) -> i64 => p.*
func f(i: u32#2) -> i64 { let v: *i64 = (&[&5000000000, &6])[i]  return v.* }
func g(i: u32#2) -> i64 => deref((1, &[&(3:i8), &5000000000]).1[i])
func h(i: u32#2, c: bool) -> i64 { let v: *i64 = (if c { &[&5000000000, &6] } else { &[&1, &(3:i8)] })[i]  return v.* }
func k(i: u32#2) -> i32 { let v: ?*i32 = (&[none, &6])[i]  return if let x = v { x.* } else { 0 } }
test "an element that is an address" {
  assert f(0) == 5000000000 && f(1) == 6 && g(0) == 3 && g(1) == 5000000000
  assert h(0, true) == 5000000000 && h(1, false) == 3 && k(0) == 0 && k(1) == 6
}
```

Numbers in registers meet their type where the array does, which is not through what is taken of it:

```ents
func f(a: i8, b: u8) -> i32 { let v: [2]i32 = (1, [a, b]).1  return v[0] }
func g() -> i64 { let v: i64 = (&(1, 5000000000)).1  return v }
```

```errors
elements have different types: i8 and u8 (write a cast, as in x as T)
5000000000 doesn't fit i32
```

A string that is taken for the type it has by itself is laid out with the others, and one that is taken for another before them.

```ents
export func f() -> u32 { let v: []u8 = ("ab", "cde").1  let w = &9  return v.len + w.* as u32 }
export func g() -> u32 { let v: *[3]u8 = ("ab", "cde").1  let w = &9  return v.len + w.* as u32 }
export func h(c: bool) -> u32 { let v: *[2]u8 = (if c { ("ab", "cd") } else { ("xy", "zw") }).1  return v[1] as u32 }
```

What is dropped is read with no type given: it agrees by itself, or not.

```ents
func sum(v: *[2]*i32) -> i32 => v[0].* + v[1].*
func f() -> i32 => sum((&[&(3:i16), &(4:u16)], &[&(3:u8), &(7:i8)]).1)
```

```errors
elements have different types: i16 and u16 (write a cast, as in x as T)
```

It meets no type any more either, so a `none` in it has none, wherever the part is taken from:

```ents
func f() -> i32 => (none, 3).1
func g() -> i32 => ((3, none), 1:u32).0.0
func h(c: bool) -> i32 => (if c { (none, 1) } else { (none, 2) }).1
func k() -> i32 { let v = [(none, &1), (none, &2)][0].1  return v.* }
func m() -> i32 { let x: *i32 = (none, &2).1  return x.* }
func sum(p: [2]*(u8, u32)) -> u32 => p[1].1
func n() -> u32 => ([&(none, 255), &(none, 9)], [&(1, 1), &(2, 7)]).1.sum()
```

```errors
none takes its type from where it is used
none takes its type from where it is used
none takes its type from where it is used
none takes its type from where it is used
none takes its type from where it is used
none takes its type from where it is used
none takes its type from where it is used
none takes its type from where it is used
none takes its type from where it is used
```

So does an empty array, whose elements are of no type wherever nothing gives them one (reference 2.3: "it needs one given"):

```ents known-bug=#968
func a() -> i32 => ([], 1).1
func b(x: u32) -> u32 => (x: [], y: x).y
func c() -> u32 => [].len
func d() -> u32 => [[], []][0].len
func e() { [] }
func f(t: bool) -> i32 => (if t { ([], 1) } else { ([], 2) }).1
```

```errors
cannot infer element type of empty array literal
cannot infer element type of empty array literal
cannot infer element type of empty array literal
cannot infer element type of empty array literal
cannot infer element type of empty array literal
cannot infer element type of empty array literal
cannot infer element type of empty array literal
```

An element beside the one that is picked is computed and dropped, in the order written. A variable takes the value as a result does, with no block around it:

```ents
type P = (x: f64, y: f32)
func f(c: bool) -> P => [if c { P(1.0, 2.0) } else { (3.0, 4.0) }, P(5.0, 6.0)][1]
func g(c: bool) -> f64 { let v = [if c { P(1.0, 2.0) } else { (3.0, 4.0) }, P(5.0, 6.0)][1]  return v.x }
test "the last" { assert f(true).x == 5.0 && f(false).y == 6.0 && g(true) == 5.0 }
```

Where such a string is beside other literals, and where branches are, the data lie in the order in which each meets its type.

```ents
func rows(c: bool) -> *[1]*[]u8 => &[[&"f", if c { if c { [&"a", &[7, 3, 2]][1] } else { &[1] } } else { &"bffe" }][0]]
test "the f of what a branch lays out before it" {
  let one = rows(true)[0].*
  let before = (one.ptr as u32 - 1) as [*]u8
  assert one.len == 1 && before[0] == 'b' && before[3] == 'e'
}

func two() -> [2]*[]u8 => [&"xy", &"zw"]
test "the cell of the first before the bytes of the second" {
  let both = two()
  assert (both[0] as u32) < (both[1].*.ptr as u32) && both[1].len == 2
}
```

```ents
func part() -> *[]u8 => (1, &"cd").1
func element() -> *[]u8 => [&"ab", &"cde"][1]
func deep() -> *[]u8 => ((1, &"cd").1, 2).0
func among() -> *[]u8 => [&"ab", (&"cde", 1).0][1]
func sliced() -> []u8 => (1, "cd").1
func numbers() -> *[2]i8 => ((1, "ef").1, 2).0
func beside(c: bool) -> [2]*[]u8 => [if c { (&"ab", 1).0 } else { &"cde" }, (&"fg", 1).0]
test "through a part" {
  assert (part().*[1] ?? 0) == 'd' && element().*.len == 3
  assert deep().*.len == 2 && among().*.len == 3 && sliced().len == 2 && numbers()[1] == 102
  assert beside(true)[0].*.len == 2 && beside(false)[0].*.len == 3 && (beside(true)[1].*[1] ?? 0) == 'g'
}
```

A part that is not taken is a literal all the same, and has its type by default.

```ents
export func first(c: i16) -> *[1]*[1]i16 => [&[(&[c], 1).0], &[&[1]]][1]
export func second(c: i16) -> *[1]*[1]i16 => [&[(&[c], [1, 2]).0], &[&[1]]][1]
export func third(c: i16) -> *[1]*[1]i16 => [&[(&[c], "ab").0], &[&[1]]][1]
export func fourth(c: i16) -> *[1]i16 => [((&[c], 1.5).0, 5).0, &[1]][1]
test "the one that is taken" { assert first(9).*[0].*[0] == 1 && fourth(9).*[0] == 1 }
```

The rows of a repeat in an array are spread as the rows beside them are.

```ents
func rows() -> *[2][2][2]u8 => &[["ab"; 2], [[4, 1], [2, 3]]]
func g(p: [][2][2]u8) -> u32 => p.len
test "rows" {
  let r = rows()
  assert r[0][1][1] == 'b' && r[1][0][1] == 1 && (&[["ab"; 2], [[4, 1], [2, 3]]]).g() == 2
}
```

## The numbers of a set inside a set

The members of a set may be sets themselves, and a number in one of those keeps every value it may be until the whole has its type, though the set that it is in has agreed (reference 3.3: an addressed literal "that has agreed with the others of its set can still meet, with them, the type the whole set does"). So `300` is no `u8` in these, whose rows agree on `u32`.

```ents known-bug=#980
func f(u: u8, n: u32) -> u32 {
  let v = [&[&[300, 1], &[u, 1]], &[&[n, 1], &[1, 2]]]
  return v[0][0][0] + v[0][1][0] + v[1][0][0]
}
test "behind two addresses" { assert f(5, 70000) == 70305 }
```

```ents known-bug=#980
func f(u: u8, n: u32) -> u32 {
  let v = [[&[300, 1], &[u, 1]], [&[n, 1], &[1, 2]]]
  return v[0][0][0] + v[0][1][0] + v[1][0][0]
}
test "behind one" { assert f(5, 70000) == 70305 }
```

```ents known-bug=#980
func f(c: bool, d: bool, u: u8, n: u32) -> u32 {
  let v = if c { [&[300, 1], &[u, 1]] } else { [&[n, 1], &[1, 2]] }
  return if d { v[0][0] } else { v[1][0] }
}
test "in branches" { assert f(true, true, 5, 70000) == 300 && f(true, false, 5, 70000) == 5 && f(false, true, 5, 70000) == 70000 }
```

So where an address is no member of a set in its place, beside a row that is there, in a comparison, and in what a generic is given:

```ents known-bug=#980
func f() -> i64 {
  let v = [[&300, &(7:i8)], [&1, &(9:i64)]]
  return v[0][0].* + v[0][1].* * 1000 + v[1][1].* * 1000000
}
test "a number by itself" { assert f() == 9007300 }
```

```ents known-bug=#980
func f(q: *[2]*i64) -> i64 {
  let v = [&[&5000000000, &(7:i8)], q]
  return v[0][0].* + v[0][1].* + v[1][1].*
}
data t: *[2]*i64 = [&1, &20]
test "beside one that is there" { assert f(t) == 5000000027 }
```

```ents known-bug=#980
func f(q: *[2]*i64) -> bool => q == &[&5000000000, &(7:i8)]
data t: *[2]*i64 = [&1, &20]
test "compared" { assert !f(t) }
```

```ents known-bug=#980
func sum(comptime T: int, p: *[2]*T, x: T) -> T => p[0].* + p[1].* + x
func f(x: i64) -> i64 => sum(&[&5000000000, &(7:i8)], x)
test "given to a generic" { assert f(1) == 5000000008 }
```

```ents known-bug=#980
func f() -> i64 => (&[[&5000000000, &(7:i8)], [&1, &(9:i64)]])[0][0].*
test "one that is taken" { assert f() == 5000000000 }
```

As tuples, and where a type is written, no such number was held to its row:

```ents
func f(u: u8, n: u32) -> u32 {
  let v = [&[&(300, 1), &(u, 1)], &[&(n, 1), &(1, 2)]]
  let w: [2]*[2]*[2]u32 = [&[&[300, 1], &[u, 1]], &[&[n, 1], &[1, 2]]]
  return v[0][0].0 + w[0][0][0]
}
test "a row of tuples" { assert f(5, 70000) == 600 }
```

## The place of elements that differ inside

A part of an element that is no literal has no place of its own, so a part that differs is said at that element.

```ents known-bug=#967
func mk() -> (u16, i32) => (1, 2)
func g(x: i64, y: u32) -> [2](i64, i64) => [mk(), (x, y)]
```

```errors
elements have different types: i32 and u32 (write a cast, as in x as T)
```

```ents known-bug=#967
func h(p: (i32, i32), y: u32) -> [2](i32, i32) => [p, (1, y)]
```

```errors
elements have different types: i32 and u32 (write a cast, as in x as T)
```

```ents known-bug=#967
func h(p: [2]i32, y: u32) -> [2][2]i32 => [p, [1, y]]
```

```errors
elements have different types: i32 and u32 (write a cast, as in x as T)
```

A part that is written there, behind an address too, is said where it stands, inside the parentheses around it. The elements themselves are said with theirs.

```ents
func f(a: i8, u: u8) { let v = [(a), (u)] }
func g(a: i8, u: u8) { let v = [&[(a)], &[(u)]] }
func h(a: i8, u: u8) { let v = [&[1, (a)], &[(u), 1]] }
func k(a: i8, u: u8) { let v = &[(&[(1:i8), 1]), &[u]] }
func m() { let v = [&(75:u32), &(5:i8)] }
```

```errors
elements have different types: i8 and u8 (write a cast, as in x as T)
elements have different types: i8 and u8 (write a cast, as in x as T)
elements have different types: i8 and u8 (write a cast, as in x as T)
elements have different types: i8 and u8 (write a cast, as in x as T)
elements have different types: i8 and u32 (write a cast, as in x as T)
```

A value that meets a type is said inside its parentheses, and a number with them, since they are part of how a number with its type is written:

```ents
func f(p: *[2]f32, q: (u8, f32)) { }
func g(s: f64) { f(&[1.5, (s)], (1, (s)))  f(&[(1.5), ((9.5:f64))], (1, ((s)))) }
```

```errors
argument 1: cannot assign f64 to f32
argument 2: cannot assign f64 to f32
argument 1: cannot assign f64 to f32
argument 2: cannot assign f64 to f32
```

A number that is an element of an array held by value is of its own type where it does not fit, whatever type the elements agree on. In a branch, in an array that is laid out, and where an element is picked, it is of the type agreed on.

```ents
func f(a: u16, b: u32#1, c: u8) -> [3]u8 => [c, b, a]
func g(a: i16, b: i32) -> [2]i8 => [a, b]
func h(a: u16, b: u32) -> u8 => [a, b][0]
func k(a: u16, b: u32#1) -> [2](u8, u8) => [(b, 1), (a, 2)]
func m(a: u16, b: u32#1, c: bool) -> u8 => if c { b } else { a }
func n(a: u16, b: u32#1) -> *[2]u8 => &[b, a]
```

```errors
cannot assign u16 to u8
cannot assign i16 to i8
cannot assign u32 to u8
cannot assign u16 to u8
cannot assign u32#65536 to u8
cannot assign u32#65536 to u8
```

A struct that is taken of a literal has its fields where they are written there, so one beside it that is written by position still has those of the place:

```ents
type T = (y: (x: f64, z: f32), z: [2]u16)
func f() -> [2]T => [(z: [3, 2], y: (0.5, 2.0)), ((y: (z: 0.25, x: 1.5:f64), z: [3, 0]), 1).0]
test "by position, and by name" { assert f()[0].y.x == 0.5 && f()[0].y.z == 2.0 && f()[1].y.x == 1.5 && f()[1].y.z == 0.25 }
```

An index that picks no element of an array that is written out is one mistake: a struct there has no type yet that could be another than the place's.

```ents
func f(k: f64, n: u32) -> (f64, f64) => [(k, 0.3:f32), (k, 0.3)][n]
func g(k: f64) -> (f64, f64) => [(k, 0.3:f32), (k, 0.3)][2]
```

```errors
dynamic index on value type [2](f64, f32) — use a pointer or slice for dynamic access
index 2 out of bounds for [2](f64, f32)
```

## A type too large behind its addresses

What a type counts written out in full (reference 2.12) goes on behind an address, so a type that names another twice behind pointers or slices doubles too.

```ents
type D0 = u8
type D1 = (a: *D0, b: *D0)
type D2 = (a: *D1, b: *D1)
type D3 = (a: *D2, b: *D2)
type D4 = (a: *D3, b: *D3)
type D5 = (a: *D4, b: *D4)
type D6 = (a: *D5, b: *D5)
type D7 = (a: *D6, b: *D6)
type D8 = (a: *D7, b: *D7)
type D9 = (a: *D8, b: *D8)
type D10 = (a: *D9, b: *D9)
type D11 = (a: *D10, b: *D10)
type D12 = (a: *D11, b: *D11)
type D13 = (a: *D12, b: *D12)
type D14 = (a: *D13, b: *D13)
type D15 = (a: *D14, b: *D14)
type D16 = (a: *D15, b: *D15)
func f(p: *D13) -> *D13 => p
func g(p: *D16) -> *D16 => p
```

```errors
type 'D15' is too large: written out in full it has more than 65536 parts
```

One that is written in place is counted as a whole, also in a cast, a `sizeof` and a result.

```ents
type D0 = u8
type D1 = (a: *D0, b: *D0)
type D2 = (a: *D1, b: *D1)
type D3 = (a: *D2, b: *D2)
type D4 = (a: *D3, b: *D3)
type D5 = (a: *D4, b: *D4)
type D6 = (a: *D5, b: *D5)
type D7 = (a: *D6, b: *D6)
type D8 = (a: *D7, b: *D7)
type D9 = (a: *D8, b: *D8)
type D10 = (a: *D9, b: *D9)
type D11 = (a: *D10, b: *D10)
type D12 = (a: *D11, b: *D11)
type D13 = (a: *D12, b: *D12)
func f(p: *(a: *D13, b: *D13, c: *D13)) -> u32 => 1
func g(p: *D13) -> u32 { let q = p as *(a: *D13, b: *D13, c: *D13)  return 1 }
func h() -> u32 => sizeof((a: *D13, b: *D13, c: *D13))
func i(p: *D13) -> (u8, (*D13, *D13, *D13)) => (1, (p, p, p))
```

```errors
type '*(a: *D13, b: *D13, c: *D13)' is too large: written out in full it has more than 65536 parts
type '(*D13, *D13, *D13)' is too large: written out in full it has more than 65536 parts
type '*(a: *D13, b: *D13, c: *D13)' is too large: written out in full it has more than 65536 parts
type '(a: *D13, b: *D13, c: *D13)' is too large: written out in full it has more than 65536 parts
```

## A struct that lies as C lays it out

`type E = extern (...)` puts each field at a multiple of its alignment, and an array of them and a struct in them the same (9.6). In registers it is its fields, so a value goes between it and a packed struct of the same fields in every place that takes one.

```ents
type Inner = extern (a: u8, b: u16)
type Outer = extern (t: u8, one: Inner, rows: [2][2]Inner, d: f64, z: bool)
type Row = (t: u8, one: (a: u8, b: u16), rows: [2][2](a: u8, b: u16), d: f64, z: bool)
type Named = (t: u8, inner: Inner, n: u32)
data odd = 1:u8
data outs: *mut [2]Outer = mut [(1, (2, 3), [[(4, 5); 2]; 2], 1.5, true); 2]
data odd2 = 1:u8
data named: *Named = (1, (2, 3), 4)
func field(p: *[2]Outer, i: u32#2, j: u32#2, k: u32#2) -> u32 => p[i].rows[j][k].b + p[i].one.b
func at(p: *[2]Outer, i: u32#2) -> *f64 => &p[i].d
test "places" {
  assert sizeof(Inner) == 4 && sizeof(Outer) == 40 && sizeof(Row) == 25 && sizeof([3]Inner) == 12
  assert sizeof(Named) == 9
  assert (outs as u32) % 8 == 0
  assert (&outs[0].one) as u32 - outs as u32 == 2
  assert (&outs[0].rows[1][1].b) as u32 - outs as u32 == 20
  assert at(outs, 1) as u32 - outs as u32 == 64
  assert field(outs, 1, 1, 1) == 8
  assert named.inner.b == 3 && named.n == 4 && (&named.inner.b) as u32 - named as u32 == 3
}
test "the padding of a literal is zero" {
  for i, b in outs.u8 {
    if i % 40 == 1 || i % 40 == 3 || i % 40 == 22 || i % 40 == 23 || i % 40 > 32 { assert b == 0 }
  }
}
```

```ents
type E = extern (a: u8, b: u32, c: u16)
type P = (a: u8, b: u32, c: u16)
data es: *mut [2]E = mut [(1, 2, 3), (4, 5, 6)]
data ps: *mut [2]P = mut [(1, 2, 3), (4, 5, 6)]
data mixed: *[2](n: u8, p: P) = [(1, E(2, 3, 4)), (n: 5, p: (6, 7, 8))]
func packed(e: E) -> P => e
func both(e: E, c: bool, p: P) -> P => if c { e } else { p }
func sum(p: P) -> u32 => p.a + p.b + p.c
test "a value of one is a value of the other" {
  let x = es[1] as P
  let y: E = ps[0]
  assert sum(x) == 15 && sum(y) == 6 && sum(packed(es[0])) == 6 && sum(both(es[1], true, ps[0])) == 15
  assert mixed[0].p.c == 4 && mixed[1].p.c == 8 && (es[1]:P).b == 5 && sum(E(1, 1, 1)) == 3
}
test "a copy goes part by part" {
  ps[0] = es[1]
  es[0] = ps[0]
  assert es[0].b == 5 && ps[0].c == 6
  ps.* = es.*
  assert ps[1].a == 4 && ps[1].b == 5 && ps[1].c == 6
  es[1].b = 9
  ps[1] = es[1]
  es.* = ps.*
  assert es[1].b == 9 && es[1].c == 6
  let list: *[3]P = &[es[1], (7, 8, 9), ps[0]]
  assert list[0].b == 9 && list[1].b == 8 && list[2].c == 6
  let same: *[2]P = &[es[1]; 2]
  assert same[1].b == 9
}
```

```ents known-bug=#941
type E = extern (a: u8, b: u32, c: u16)
type P = (a: u8, b: u32, c: u16)
data packed: *mut [4]P = mut [(1, 2, 3); 4]
data after = mut [99:u8; 24]
data aligned: *mut [4]E = mut [(4, 5, 6); 4]
data from: *[4]P = [(7, 8, 9); 4]
func pack(p: *mut [4]P, q: *[4]E) { p[..] = q.* }
func align(p: *mut [4]E, q: *[4]P) { p[..] = q.* }
func held(p: *mut [2]E, q: [2]P) { p[..] = q }
test "a range is written where its own elements lie" {
  pack(packed, aligned)
  assert after[0] == 99 && after[16] == 99
  assert packed[1].b == 5 && packed[3].c == 6
  align(aligned, from)
  assert aligned[1].b == 8 && aligned[3].c == 9
  held(aligned.ptr as *mut [2]E, [(1, 2, 3), (4, 5, 6)])
  assert aligned[1].b == 5 && aligned[1].c == 6 && aligned[2].b == 8
}
```

In memory they are two types, and an address of one is none of the other, also where the struct is a literal laid out for it.

```ents
type E = extern (a: u8, b: u16)
type P = (a: u8, b: u16)
type S = (p: *P, n: u32)
func f(p: *P) { }
func give(q: *E) -> *P => q
func g(x: u16, e: *E, q: *P) {
  f(e)
  f(&E(1, 2))
  f(&E(1, x))
  assert q == &E(a: 1, b: 2)
}
func either(c: bool, q: *P) {
  let r: *P = if c { q } else { &E(1, 2) }
}
data d: *P = E(1, 2)
data w: *mut P = mut E(1, 2)
data s: *S = (&E(1, 2), 3)
data ok: *[2]P = [E(1, 2), E(3, 4)]
```

```errors
cannot convert *E to *P: they point to structs laid out apart in memory
cannot convert *E to *mut P: they point to structs laid out apart in memory
cannot convert *E to *P: they point to structs laid out apart in memory
cannot assign *E to *P
argument 1: cannot assign *E to *P
argument 1: cannot convert *E to *P: they point to structs laid out apart in memory
argument 1: cannot convert *E to *P: they point to structs laid out apart in memory
cannot convert *E to *P: they point to structs laid out apart in memory
cannot convert *E to *P: they point to structs laid out apart in memory
```

A struct of a generic type is one as any other.

```ents
type E = extern (a: u8, b: u32)
func Pair(comptime T: type) -> type => (a: u8, b: T)
func take(p: *E) -> u32 => 7
func f() -> u32 => take(&Pair(u32)(1, 42))
func g() -> u8 {
  let p: *E = &Pair(u32)(1, 42)
  return p.a
}
data cell: *mut E = mut Pair(u32)(1, 2)
data both: *[2]*E = [&Pair(u32)(1, 2), &(1, 2)]
```

```errors
cannot convert *Pair(u32) to *mut E: they point to structs laid out apart in memory
cannot convert *Pair(u32) to *E: they point to structs laid out apart in memory
argument 1: cannot convert *Pair(u32) to *E: they point to structs laid out apart in memory
cannot convert *Pair(u32) to *E: they point to structs laid out apart in memory
```

A literal that names no struct is one of its place.

```ents
type E = extern (a: u8, b: u32)
func take(p: *E) -> u32 => p.b
func f() -> u32 => take(&(1, 42)) + take(&(b: 42, a: 1)) + take(&E(1, 42))
test "each is an E" { assert f() == 126 }
```

What a field may be is a number up to 64 bits, a bool, an address, a slice, or an extern struct or a fixed array of these.

```ents
type P = (a: u8, b: u16)
type E = extern (a: u8, b: u16)
type Good = extern (a: [2]E, s: []P, m: [*]P, p: *P, z: *[!]u8, n: u32#5, f: f32, b: [2][2]bool, o: Word)
type Word = extern (u8, i64)
type Bad = extern (
  p: P,
  rows: [2]P,
  (u8, u8),
  unit: ()
)
```

```errors
field p: P has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them
field rows: [2]P has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them
field 2: (u8, u8) has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them
field unit: () has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them
```

## Data of elements is given elements

Where the type written is an address of elements, an array, a slice or a many-pointer, one number or one struct is no value for it (9.0).

```ents
type P = (a: u8, b: u8)
data a: *[2]u8 = (1, 2)
data b: *[2]u8 = 5
data c: *[2]u8 = P(1, 2)
data d: *[1]P = P(1, 2)
data e: []u8 = (1, 2)
data f: []u8 = (1, 2, 3)
data g: []u8 = 5
data h: []u8 = P(1, 2)
data i: [*]u8 = (1, 2)
data j: [*]u8 = -5
data k: [*]u8 = P(1, 2)
data l: *[!]u8 = 5
data m: *[!]u8 = (1, 2)
data n: []u8 = 'h'
data o: [*]u8 = 'h'
data p: *[2]u8 = 'h'
data q: *[!]u8 = 'h'
```

```errors
cannot assign (int(1), int(2)) to *[2]u8
cannot assign int(5) to [2]u8
cannot convert *P to *[2]u8: they point to structs laid out apart in memory
cannot convert *P to *[1]P: they point to structs laid out apart in memory
data value must be a literal to lay out: a (ptr, len) pair is a slice already
cannot assign (int(1), int(2), int(3)) to []u8
cannot assign int(5) to []u8
cannot assign P to []u8
cannot assign (int(1), int(2)) to [*]u8
cannot assign int(-5) to [*]u8
cannot convert *P to [*]u8: they point to structs laid out apart in memory
cannot assign int(5) to [!]u8
cannot assign (int(1), int(2)) to *[!]u8
cannot assign 'h' to []u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
cannot assign 'h' to [*]u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
cannot assign 'h' to *[2]u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
cannot assign 'h' to *[!]u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
```

## A string that is an array of structs

A string fills structs of numbers with its bytes, in the order of the fields (9.0).

```ents
data d: *[2](n: u8, k: u16) = "abcdef"
data e: *[1](a: f32, b: i8, c: [2]u16) = "\x00\x00\xc0\x3f\xffabcd"
data m: [*](n: u8, k: u16) = "abcdef"
data rows: *[2][1](u8, u8) = ["ab", "cd"]
func sum(p: *[2](n: u8, k: u16)) -> u32 => p[0].n + p[1].k
test "read as the fields" {
  assert d[1].n == 'd' && d[1].k == 0x6665
  assert e[0].a == 1.5 && e[0].b == -1 && e[0].c[1] == 0x6463
  assert m[1].k == 0x6665 && rows[1][0].1 == 'd'
  assert sum("abcdef") == 97 + 0x6665
}
```

It starts at a multiple of what its bytes are, in `data` and where a function gives it, and shares its bytes with other data only where they lie so (9.0). A string that is bytes starts anywhere.

```ents
data one = 1:u8
data text = "xabcd"
data words: *[2]u32 = "abcdefgh"
data byte = "q"
data pairs: *[1](u8, u16) = "rst"
data rows: *[2]*[1]u64 = ["ABCDEFGH", &"IJKLMNOP"]
data ended: *[!]u32 = "wxyz"
data cell: *mut [1]u32 = mut "cell"
global many: [*]u16 = "globally"
func first(p: *[1]u32) -> u32 => p[0]
func here() -> u32 { let y: *[2]u16 = "1234"  return y as u32 }
test "each is aligned" {
  assert (words as u32) % 4 == 0 && (pairs as u32) % 2 == 0 && (cell as u32) % 4 == 0 && (ended as u32) % 4 == 0
  assert (rows[0] as u32) % 8 == 0 && (rows[1] as u32) % 8 == 0
  assert (many as u32) % 2 == 0 && here() % 2 == 0
  assert first("abcd") == 0x64636261 && text[1] == 'a' && byte[0] == 'q' && one.* == 1
}
```

```ents
type E = extern (a: u8, b: u16)
data a: *[1](u8, u16) = "abcd"
data b: [*](u8, u16) = "abcde"
data c: *[1]E = "abcd"
data d: *[1](u8, *u32) = "abcde"
data e: *(u8, u16) = "abc"
data f: [](u8, u16) = "abc"
data g: *[1](u8, bool) = "ab"
data h: *[2][2]u8#4 = ["\x01\x01", "\x01\x09"]
```

```errors
cannot assign a string of 4 bytes to *[1](u8, u16)
cannot assign a string of 5 bytes to [*](u8, u16): it is no whole number of (u8, u16) elements
cannot use a string literal as E — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
cannot use a string literal as *u32 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
cannot assign *[3]u8 to (u8, u16)
cannot assign a string literal to [](u8, u16) — a string is bytes ([]u8); write the (u8, u16) elements as an array literal
cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])
byte 1 value 0x9 exceeds u8#4 range
```

## Data in a test

A test declares `data` of its own, seen from there to the end of the test, before the module's of the name (12.4). It is in a test build alone.

```ents
data word = "module"
test "its own" {
  data word = "test"
  data cell: *mut [2]u16 = mut [1, 2]
  test "here" {
    cell[1] += 5
    let x: [word.len]u8 = [7; 4]
    assert word[0] == 't' && cell[1] == 7 && x[3] == 7
  }
  test "inside it" {
    assert word[1] == 'e'
    data word = [3:u32, 4]
    assert word[1] == 4 && word.len == 2
  }
}
test "the module's again" { assert word.len == 6 }
```

## Data that is measured above it

A type sees the data of the module wherever it is declared: its length is known before its turn (3).

```ents
type Row = [table.len]u8
type Part = [half]u16
func first(x: [name.len]u8) -> u8 => x[0]
func size() -> u32 => sizeof(Row) + sizeof(Part)
global zeros: [name.len]u8 = [0; 3]
data table = [10:u8, 20, 30, 40]
def half = table[..2].len
data name: []u8 = "abc"
data rows: *[2]Row = [[1, 2, 3, 4], [5, 6, 7, 8]]
test "it has its length" {
  assert size() == 8 && first([9, 8, 7]) == 9 && rows[1][2] == 7 && zeros[0] == 0
}
```

What is wrong with it is said once, where it stands.

```ents
type A = [a.len]u8
type B = [a.len]u16
data a = [1:u8, nope]
func f(x: [b.len]u8) -> u8 => x[0]
data b: *[2]u8 = [1, 2, 3]
type C = [c]u8
type D = [d[0]]u8
data c = "ab"
data d = "ab"
```

```errors
array length must be a compile-time constant
array length must be a compile-time constant
unknown identifier 'nope'
cannot assign 3 elements to *[2]u8
```

The value of a def, of a global and of other data sees only the data above it.

```ents
def width = table.len
global size: u32 = table.len
data first = [table.len:u8, 2]
data table = "abc"
```

```errors
unknown identifier 'table'
unknown identifier 'table'
unknown identifier 'table'
```

A type whose length asks for data of that type has none.

```ents
type R = [table.len]u8
data table: *R = [1; 3]
```

```errors
array length must be a compile-time constant
```

But the length of an array of them is written on the data, in its type or as the elements of its literal, and asks for no element.

```ents
type T = [a.len]u8
type U = [b.len * 2]u16
type Rows = [2]V
type V = [c.*.len]u8
type W = [e.len]u8
data a: *[2]T = [[1, 2], [3, 4]]
data b: *[2]*U = [&[1, 2, 3, 4], &[5, 6, 7, 8]]
data c: *Rows = [[1, 2], [3, 4]]
data d: *[2][d.len]u8 = [[1, 2], [3, 4]]
data e = mut [[1, 2]:W, [3, 4]]
func sizes() -> u32 => sizeof(T) + sizeof(U) * 10 + sizeof(V) * 100 + sizeof(W) * 1000
test "each has it" {
  e[1][1] = 9
  assert sizes() == 2282
  assert a[1][0] == 3 && b[1][3] == 8 && c[1][1] == 4 && d[1][1] == 4 && e[1][1] == 9
}
```

```ents
type T = [a.len]u8
data first = 7:u8
data a: *[2]*T = [&[1, 2], &[3, 4]]
func f() -> u8 => a[1][1] + first.*
```

```ents same-wasm
data first = 7:u8
data a: *[2]*[2]u8 = [&[1, 2], &[3, 4]]
func f() -> u8 => a[1][1] + first.*
```

So it is where the type on the data is a generic one that is given the array or what is in it.

```ents
func Rows(comptime T: type) -> type => [2]T
func Same(comptime T: type) -> type => T
type A = [a.len]u8
type B = [b.len]u8
data a: *Rows(A) = [[1, 2], [3, 4]]
data b: *Same([2]B) = [[1, 2], [3, 4]]
test "each has it" { assert sizeof(A) + sizeof(B) * 10 == 22 && a[1][0] + b[1][1] == 7 }
```

## Each part of a data that is computed is told

```ents
global g: i32 = 3
func h() -> i32 => 4
type P = (x: i32, y: i32)
data a = [g, h(), 1]
data b: *P = (g + 1, 2)
data c: *[2]P = [(1, h()), P(g, 2)]
data d: *mut [2]i32 = mut [1, g]
data e = [g; 3]
data f: [][]i32 = [[1, 2], [3, g]]
```

```errors
data 'a' is laid out at compile time: its values must be constants
data 'a' is laid out at compile time: its values must be constants
data 'b' is laid out at compile time: its values must be constants
data 'c' is laid out at compile time: its values must be constants
data 'c' is laid out at compile time: its values must be constants
data 'd' is laid out at compile time: its values must be constants
data 'e' is laid out at compile time: its values must be constants
an element of [][]i32 is laid out at compile time: its values must be constants
```

What is worked out from the address of data above it is a constant.

```ents
data t = [1:u8, 2, 3]
data parts: []*u8 = [&t[1], t[2..].ptr, t.ptr as *u8]
test "addresses" { assert parts[0].* == 2 && parts[1].* == 3 && parts[2].* == 1 }
```

A number that is cast to an address is one that the compiler knows, and so is what is worked out from it.

```ents
type Pt = (x: u8, y: u32)
global next = (8 as [*]u32) + 1
global back = (32 as [*]u8) - 4
global third = &(8 as [*]u32)[2]
global field = &(8 as *Pt).y
global some = (8 as [*]u16)[1..3]
global seen = (8 as [*]u16)[2..6].u32
global fixed = (8 as *[4]u8)[1..3]
global number: u64 = ((8 as [*]u32) + 1) as u32
data all: *(p: [*]u8, s: []u8, n: u32) = ((8 as [*]u8) + 1, (16 as [*]u8)[1..3], ((8 as [*]u8) + 1) as u32)
test "each is that number" {
  assert (next as u32) == 12 && (back as u32) == 28 && (third as u32) == 16 && (field as u32) == 9
  assert (some.ptr as u32) == 10 && some.len == 2
  assert (seen.ptr as u32) == 12 && seen.len == 2
  assert (fixed.ptr as u32) == 9 && fixed.len == 2 && number == 12
  assert (all.p as u32) == 9 && (all.s.ptr as u32) == 17 && all.s.len == 2 && all.n == 9
}
```

A range of a many-pointer is as long as it is written and is not tested, so one that ends before it starts has the length that it has where the program runs.

```ents
global less = (8 as [*]u16)[1..0]
func same() -> []u16 => (8 as [*]u16)[1..0]
test "as it is computed" {
  assert less.len == 0xffffffff && same().len == less.len && less.ptr == same().ptr
}
```

So has a view of one, which counts the bytes in 64 bits where neither size is a multiple of the other.

```ents
type P3 = (a: u8, b: u16)
type P5 = (x: u8, y: u32)
global thirds = view(P3, (4096 as [*]u16)[5..0])
global fifths = view(P5, (4096 as [*]u16)[5..0])
global halves = view(u32, (4096 as [*]u16)[5..0])
global long = view(P5, (4096 as [*]P3)[0..0x7fffffff])
func third(s: []u16) -> []P3 => view(P3, s)
func fifth(s: []u16) -> []P5 => view(P5, s)
func half(s: []u16) -> []u32 => view(u32, s)
func whole(s: []P3) -> []P5 => view(P5, s)
test "as where it runs" {
  let all = (4096 as [*]u16)[5..0]
  assert thirds.len == third(all).len && thirds.len == 2863311527
  assert fifths.len == fifth(all).len && fifths.len == 1717986916
  assert halves.len == half(all).len && halves.len == 2147483645
  assert long.len == whole((4096 as [*]P3)[0..0x7fffffff]).len
}
```

A length is a constant where nothing has to run for what it is the length of: a part of data at a constant place, a range of one, and literals of constants.

```ents
type Pt = (x: u8, y: u32)
type Board = (count: u32, seats: [4]u16, rows: [2][3]u16)
data board: *mut Board = mut (3, [1, 2, 3, 4], [[0; 3], [0; 3]])
data points: []Pt = [(1, 2), (3, 4), (5, 6)]
def two = board.seats[2..].len
def none_of = points[..0].len
def many = (8 as [*]u32)[1..3].len to u8
def pairs = [(1, 2), (3, 4)].len
type Row = [points[1..].len + 2]u8
data counts = [board.seats[..3].len, (8 as *[4]u8).len]
global sum = (board.seats[1..].len * 10) as i64
test "each is its number" {
  assert two == 2 && none_of == 0 && many == 2 && pairs == 2 && sizeof(Row) == 4
  assert counts[0] == 3 && counts[1] == 4 && sum == 30
}
```

A part of a tuple written out is what it is by itself, where nothing has to run for the others.

```ents
data table = [1:u8, 2]
global first = (table, 5).0
global at: u32 = (table, 5).0 as u32
global second = ((table, 5), 6).1
test "each is the part" { assert first == table && at == (table as u32) && second == 6 }
```

So is a slice, in a global, in a data and in a cell.

```ents
data table = [1:u8, 2]
global whole: []u8 = (table, 5).0
global some: []u8 = (table[..1], 5).0
global made: []u8 = (&[3, 4, 5], 6).0
data held: *[][]u32 = &[(&[9], 1).0, (&[7:u32, 8], 2).0]
func cells() -> *[][]u8 => &[(&[6], 1).0, (table[..], 1).0]
func first(comptime T: int, s: []T) -> T => s[0] ?? 0
test "each is the slice" {
  assert whole.len == 2 && some.len == 1 && some.ptr == table.ptr && first(made) == 3
  assert first(held.*[0] ?? &[]) == 9 && first(held.*[1] ?? &[]) == 7
  assert first(cells().*[0] ?? &[]) == 6 && first(cells().*[1] ?? &[]) == 1
}
```

Something has to run for what may trap, whatever it is of: a float `to` an integer that holds no such number (2.10). One that is a number the integer holds is that number.

```ents
data table = [1:u8, 2]
global first = (1:i32, (1.0e9:f64) to i32).0
global second = (1:i32, (1.0e100:f64) within i32).1
global third = (1:i32, ((table as u32) to f32) to f64).0
test "each is the part" { assert first == 1 && second == 0x7fffffff && third == 1 }
```

```ents
data table = [1:u8, 2]
global first = (1:i32, (1.0e100:f64) to i32).0
global second: []u8 = (table, (1.0e10:f64) to i32).0
global third = (1:i32, ((table as u32) to f32) to u8).0
data fourth = [(1:i32, (1.0e100:f64) to i32).0]
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
data 'fourth' is laid out at compile time: its values must be constants
```

Nothing has to run for a number worked out from an address with the operators a `def` takes, where it cannot trap. So the address of a slice made with such a length is a constant, whichever of the two is written first.

```ents known-bug=#1030
data table = [1:u8, 2, 3]
global first: [*]u8 = ((ptr: table, len: (table as u32) & 1): []u8).ptr
global second: [*]u8 = ((len: ~((table as u32) >> 1) / 3 - 5, ptr: table): []u8).ptr
global third = (1:i32, max((table as u32) % 7, 2), abs(-(table as i32))).1
data fourth: *[*]u8 = ((len: (table as u32) / 4, ptr: table): []u8).ptr
test "each is the part" { assert first[1] == 2 && second[2] == 3 && third >= 2 && fourth.*[0] == 1 }
```

```ents
data table = [1:u8, 2, 3]
func some() -> u32 => 2
global first: [*]u8 = ((ptr: table, len: some()): []u8).ptr
global second: [*]u8 = ((len: some(), ptr: table): []u8).ptr
global third = (1:i32, (table as i32) / -1).0
global fourth = (1:i32, 7 / (table as u32)).0
data fifth: *[*]u8 = ((len: some(), ptr: table): []u8).ptr
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
data 'fifth' is laid out at compile time: its values must be constants
```

The address of data, and a count on from it, is not 0, so a cast of it to a plain pointer leaves it a constant in a test build too.

```ents known-bug=#1030
data table = [1:u8, 2, 3]
global first: [*]u8 = ((ptr: table, len: ((table as u32) as *u8) as u32): []u8).ptr
global second = (((table as u32) + 4) as *u8, 2:u8).1
data third: *[1][*]u8 = [((len: ((4 + (table as u32)) as *u8) as u32, ptr: table): []u8).ptr]
test "each is the part" { assert first[1] == 2 && second == 2 && third[0][2] == 3 }
```

In a function it runs, and traps.

```ents
export func first() -> i32 => (1:i32, (1.0e10:f64) to i32).0
```

```wat
(func $first (result i32)
  (block (result i32) (i32.const 1) (i32.trunc_f64_s (f64.const 10000000000)) (drop)))
```

What reads memory is no constant, and neither is what a call gives.

```ents
type Pt = (x: u8, y: u32)
data points: []Pt = [(1, 2), (3, 4), (5, 6)]
func give() -> []Pt => points
global a = (8 as *Pt).x
global b = (points, give()).0
def c = give().len
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
def value must be a compile-time constant
```

## What is worked out from an address, with the operators a def takes

An address of data is a number that the compiler knows, and so is what is worked out from it with no load (3.3).

```ents
data t = [1:u32, 2, 3]
global doubled: u32 = (t as u32) * 2
global page: u32 = (t as u32) >> 2
global before: i32 = -(t as i32)
global mixed: u32 = (~(t as u32) & 0xff | 1) ^ 5
global parts: u32 = (t as u32) / 3 + (t as u32) % 3
global least: u32 = min(t as u32, 5)
global low: u8 = ((t as u32) as u8) * 200
global long: u64 = ((t as u32) as u64) * 0x100000000
global real: f32 = (t as u32) to f32
global both: (u32, [2]u32) = ((t as u32) - 1, [(t as u32) + 1; 2])
global place: *u32 = (((t as u32) + 8) & ~3:u32) as *u32
def three = 3
data held = [(t as u32) * three, ("abc" as u32) - (t as u32)]
data few: *(a: u8, b: *u8, c: u32) = ((t as u32) as u8, &7, (t as u32) << 3)
data same = [(t as u32) ^ 1; 3]
func at() -> u32 => t as u32
test "as it is where it runs" {
  let a = at()
  assert doubled == a * 2 && page == a >> 2 && before == -(a as i32)
  assert mixed == (~a & 0xff | 1) ^ 5 && parts == a / 3 + a % 3 && least == min(a, 5)
  assert low == (a as u8) * 200 && long == (a as u64) << 32 && real == a to f32
  assert both.0 == a - 1 && both.1[1] == a + 1 && place.* == 3
  assert held[0] == a * 3 && held[1] == ("abc" as u32) - a
  assert few.a == a as u8 && few.b.* == 7 && few.c == a << 3 && same[2] == a ^ 1
}
```

An operation that could have no result, a comparison and a rotation are no constants.

```ents
data t = [1:u32, 2, 3]
global a: u32 = 5 / (t as u32)
global b: i32 = (t as i32) / -1
global c: u32 = (1:u32) << (t as u32)
global d: bool = (t as u32) > 5
global e: u32 = (t as u32) <<< 3
global f: u32 = (((t as u32) to f64) / 3.0) to u32
data g = [5 / (t as u32), 1]
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
data 'g' is laid out at compile time: its values must be constants
```

## An array that a zero ends is behind a pointer

```ents
type T = [!]u8
func f(x: [!]u8) -> u32 => 1
func g(x: [][!]u8) -> u32 => 1
func h(p: *[!]u16) { let y: [!]u16 = p }
```

```errors
[!]u8 is a terminated array, held as its pointer: write *[!]u8
[!]u8 is a terminated array, held as its pointer: write *[!]u8
[!]u8 is a terminated array, held as its pointer: write *[!]u8
[!]u16 is a terminated array, held as its pointer: write *[!]u16
```

## A writable cell stands in `data` alone

A `mut` literal is a writable cell, which only `data` declares (9.0). Anywhere else the error shows the declaration, with the type where the literal alone would have another.

```ents
type P = (a: u8, b: u16)
func a() -> u32 { let p: *mut u32 = mut 0  return p.* }
func b() -> u8 { let p = mut [1:u8, 2]  return p[0] }
func c() -> u8 { let p = mut "ab"  p[0] = 3  return p[0] }
func d(x: u8) { let p: *mut P = mut (1, 2)  let q: *mut P = mut (x, 2)  let r: *mut P = mut P(1, 2) }
func e(x: u8) { let p: []mut u8 = mut [1, 3]  let q: *mut [2]u8 = mut [x, 2]  let r: [*]mut u16 = mut [1, 3] }
func f(x: u8) -> *mut u8 { return if x > 1 { mut 1 } else { mut 2 } }
func g(p: *mut u8, q: []mut u8) { }
func h() { g(mut 1, mut [1, 2]) }
func i() { let x: [2]*mut u8 = [mut 1, mut 2] }
global j: *mut u32 = mut 5
global k = mut [1:u8, 2]
test "in a test too" { let q: *mut [2]u8 = mut [1, 2]  assert q[0] == 1 }
```

```errors
`mut 0` would be a writable cell, which only `data` declares: declare `data name: *mut u32 = mut 0` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1:u8, 2]` would be a writable cell, which only `data` declares: declare `data name = mut [1:u8, 2]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut "ab"` would be a writable cell, which only `data` declares: declare `data name = mut "ab"` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut (1, 2)` would be a writable cell, which only `data` declares: declare `data name: *mut P = mut (1, 2)` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut (x, 2)` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut P(1, 2)` would be a writable cell, which only `data` declares: declare `data name = mut P(1, 2)` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1, 3]` would be a writable cell, which only `data` declares: declare `data name: []mut u8 = mut [1, 3]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [x, 2]` would be a writable cell, which only `data` declares: declare a `data` cell, store the values into it and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1, 3]` would be a writable cell, which only `data` declares: declare `data name: [*]mut u16 = mut [1, 3]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 1` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut 1` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 2` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut 2` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 1` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut 1` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1, 2]` would be a writable cell, which only `data` declares: declare `data name: []mut u8 = mut [1, 2]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 1` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut 1` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 2` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut 2` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut 5` would be a writable cell, which only `data` declares: declare `data name: *mut u32 = mut 5` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1:u8, 2]` would be a writable cell, which only `data` declares: declare `data name = mut [1:u8, 2]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1, 2]` would be a writable cell, which only `data` declares: declare `data name: *mut [2]u8 = mut [1, 2]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
```

What is wrong with the literal itself is said in its place.

```ents
func a() { let p: *mut [2]u8 = mut [1, 2, 3] }
func b() { let p: *mut [2]u8 = mut [1, 300] }
func c() { let p: *mut u8 = mut 1.5 }
func d() { let p: []mut u8 = mut [nope, 1] }
```

```errors
cannot assign 3 elements to *mut [2]u8
cannot assign int(300) to u8
cannot assign float(1.5) to u8
unknown identifier 'nope'
```

A second `mut` stands before no literal, but before a cell.

```ents known-bug=#879
data h: *mut *mut u8 = mut mut 5
```

```errors
mut goes before a literal (an array, a string or a tuple), not before mut 5
```

```ents known-bug=#879
data s = mut (mut "abc")
```

```errors
mut goes before a literal (an array, a string or a tuple), not before (mut "abc")
```

`mut` lays the cell out, so no `&` stands before it. In `data` the error is for the `&`, and anywhere else the cell is what is wrong, and all that is said.

```ents
data a: *[1]*mut [3]u8 = [&mut "abc"]
data b: *[1]*mut u8 = [&mut 7:u8]
func d() { let p: []mut u8 = &mut [1, 2]  let q: *mut u8 = &(mut 7)  let r = &mut "abc" }
```

```errors
`mut "abc"` is a writable cell of its own already: drop the &
`mut 7:u8` is a writable cell of its own where a *mut u8 is wanted: drop the & and give the value that type
`mut [1, 2]` would be a writable cell, which only `data` declares: declare `data name: []mut u8 = mut [1, 2]`
`mut 7` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut 7`
`mut "abc"` would be a writable cell, which only `data` declares: declare `data name = mut "abc"`
```

The cell that is declared for an optional address is always there: data is never none. A call that makes no struct is no literal, in a function too, and a global's cell of a value that runs is told once, that it is no constant.

```ents
func k(x: u32) -> u32 => x
func a() -> ?*mut [2]u32 => [1, 2]
func b() { let p = mut k(1) }
global g = mut [k(1), 1]
```

```errors
global initializer must be a compile-time constant
a literal is constant, and a ?*mut [2]u32 is writable: declare a cell, `data name: *mut [2]u32 = mut [1, 2]`, and use its name
mut goes before a literal (an array, a string, a tuple or a constructor), not before k(1)
```

A `&` before one makes nothing else of it: `mut` before a literal is its cell already (1.5). Said once, of the cell where only `data` declares it, and of the `&` in a `data`:

```ents
def three = 3
func g(a: *mut u32) {}
func f() {
  let a = &mut 3
  let b: *u8 = &mut three
  let c: []mut u8 = &mut [1, 2]
  g(&(mut three))
}
```

```errors
`mut 3` would be a writable cell, which only `data` declares: declare `data name = mut 3` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut three` would be a writable cell, which only `data` declares: declare `data name: *mut u8 = mut three` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut [1, 2]` would be a writable cell, which only `data` declares: declare `data name: []mut u8 = mut [1, 2]` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
`mut three` would be a writable cell, which only `data` declares: declare `data name: *mut u32 = mut three` and use its name, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it
```

```ents
data a = &mut 3
data b: []mut u8 = &mut [1, 2]
data c = (&mut 3, 1)
```

```errors
`mut 3` is a writable cell of its own where a *mut i32 is wanted: drop the & and give the value that type
`mut [1, 2]` is a writable cell of its own already: drop the &
`mut 3` is a writable cell of its own where a *mut i32 is wanted: drop the & and give the value that type
```

A string too, and nothing else is wrong with the `data`:

```ents known-bug=#991
data text = &mut "ab"
```

```errors
`mut "ab"` is a writable cell of its own already: drop the &
```

## A struct or an array where its address is wanted

A struct written out where a pointer to one is wanted is told how to lay it out: `&` for one that is read, a cell for one that is written.

```ents
type P = (a: u8, b: u16)
func read(p: *P) { }
func write(p: *mut P) { }
func a(x: u8) { read((1, 2))  read(P(1, 2))  read((a: x, b: 2)) }
func b(x: u8) { write((1, 2))  write(P(1, 2))  write(P(x, 2)) }
func c(x: u8) { let p: *P = P(1, 2)  let q: *mut P = P(x, 2) }
```

```errors
argument 1: cannot assign (int(1), int(2)) to *P: write `&(1, 2)` to lay it out in memory
argument 1: cannot assign P to *P: write `&P(1, 2)` to lay it out in memory
argument 1: cannot assign (a: u8, b: int(2)) to *P: write `&(a: x, b: 2)` to lay it out in memory
argument 1: cannot assign (int(1), int(2)) to *mut P: a writable cell is declared, `data name: *mut P = mut (1, 2)`, and used by its name
argument 1: cannot assign P to *mut P: a writable cell is declared, `data name = mut P(1, 2)`, and used by its name
argument 1: cannot assign P to *mut P: a writable cell is a `data` cell the values are stored into, used by its name
cannot assign P to *P: write `&P(1, 2)` to lay it out in memory
cannot assign P to *mut P: a writable cell is a `data` cell the values are stored into, used by its name
```

A receiver is held in registers unless it lies in memory.

```ents
type P = (a: u8, b: u16)
func read(p: *P) { }
func write(p: *mut P) { }
func bytes(s: []u8) { }
func byte(s: *u8) { }
func f(x: u8) {
  let v = P(1, 2)
  v.read()
  v.write()
  (v).read()
  x.byte()
  v.a.byte()
  "ab".bytes()
  (&P(1, 2)).read()
}
```

```errors
read takes *P first; the receiver is a P, which is held in registers and has no address
write takes *mut P first; the receiver is a P, which is held in registers and has no address
read takes *P first; the receiver is a P, which is held in registers and has no address
byte takes *u8 first; the receiver is a u8, which is held in registers and has no address
byte takes *u8 first; the receiver is a u8, which is held in registers and has no address
```

An array literal given with no `&` is told so unless an element is of another type, which is the mistake then.

```ents
func a() { let x: []u8 = [1, 2] }
func b(p: *u8) { let x: []*u8 = [p, p] }
func c() { let x: []u8 = [1, true] }
func d() { let x: []u8 = [1, 300] }
func e(s: []u8) { }
func f() { e([1, 2])  e([1, true]) }
```

```errors
a literal is laid out in memory only where written so: write `&[1, 2]` for a []u8
a literal is laid out in memory only where written so: write `&[p, p]` for a []*u8
cannot assign bool to u8
cannot assign int(300) to u8
argument 1: a literal is laid out in memory only where written so: write `&[1, 2]` for a []u8
cannot assign bool to u8
```

## The one value behind a slice

`p.*` of a slice is its first element, and is no number of another type.

```ents
type P = (x: u8, y: u8)
func a(p: []u8) -> bool => p.*
func b(x: u32) -> u32 => x.*
func c(x: u32) { x.* = 5 }
func d(p: []u8) -> *u8 => &p.*
func e(p: []P) -> u8 => p.*.x
func f(p: []mut u8) { p.* = true }
func g(p: *[!]u8) -> bool => p.*
```

```errors
cannot use .* on []u8 - use [0] to access the first element
cannot assign u8 to bool
cannot dereference non-pointer type u32
cannot dereference non-pointer type u32
cannot use .* on []u8 - use [0] to access the first element
cannot use .* on []P - use [0] to access the first element
cannot use .* on []mut u8 - use [0] to access the first element
cannot assign bool to u8
cannot use .* on *[!]u8 - use [0] to access the first element
```

## A literal with its type written on it

`&` lays an array out also where its type is written on the whole, and a string among bytes is its bytes also with a slice's type written on it (2.5).

```ents known-bug=#939
func pair() -> *[2]u8 => &([1, 2]:[2]u8)
func same(p: *[2]u8) -> bool => p == &([1, 2]:[2]u8)
test "laid out" { assert pair()[1] == 2 && same(pair()) }
```

```ents known-bug=#940
func whole() -> []u8 => &["ab":[]u8, "q"]
test "its bytes" {
  let s = whole()
  assert s.len == 3 && s[2] == 'q'
}
```

## A string with a byte that is no number of the field

A string fills the fields of a struct as it fills an array: each number has to be one of the field's type (9.0).

```ents known-bug=#942
data a: *[2](n: u8#4, m: u8) = "\x01z\x09b"
```

```errors
byte 2 value 0x9 exceeds u8#4 range
```

```ents known-bug=#942
data a: *[1](n: u16#4, m: u16) = "zzzz"
```

```errors
byte 0 value 0x7a exceeds u16#4 range
```

```ents known-bug=#942
data a: *[2]u16#4 = "\x01\x01\x01\x00"
```

```errors
byte 0 value 0x1 exceeds u16#4 range
```

The constant bytes of a way through nested arrays are added up into the offset of what is read or written there. The address of an element, which nothing reads, is computed where it is taken.

```ents
type P = (n: u32, rows: [4][8]u8, grid: [2][3][]u8, cube: [2][3][4]u8)
func read(p: *P, j: u32#2) -> u8 => p.cube[1][j][2]
func store(p: *mut P, j: u32#2) { p.cube[1][j] = [1; 4] }
func slice(p: *P, j: u32#2) -> []u8 => p.grid[1][j]
func row(m: *[4][8]u8, j: u32#8) -> u8 => m[1][j]
func range(p: *P, a: u32) -> []u8 { assert a < 8  return p.rows[1][a..] }
func address(p: *mut P, j: u32#2) -> *mut [4]u8 => &p.cube[1][j]
data one: *mut P = mut (0, [[0; 8]; 4], [[&[]; 3]; 2], [[[0; 4]; 3]; 2])
test "where each lies" {
  store(one, 1)
  assert read(one, 1) == 1 && read(one, 0) == 0 && range(one, 3).len == 5
  let at = address(one, 0)
  at[2] = 9
  assert read(one, 0) == 9
}
```

## A number is no pointer in a cell that holds one

```ents known-bug=#944
type P = (a: u8, b: u8)
data h: *mut *u8 = mut 5
data e: *mut *P = mut (5, 2)
```

```errors
cannot assign int(5) to *u8: an address needs an explicit cast (5 as *u8)
cannot assign (int(5), int(2)) to *P
```

A 0 that is computed is a 0, and so is one with its type: what the error offers is what it offers for a 0 written.

```ents
global g: *u8 = (0:u32)
func f(t: []mut *u8) { t[..] = 2 - 2 }
```

```errors
cannot assign u32 to *u8: a plain pointer is never 0: declare the global with no value, global g: *u8, and set it before it is read
a fill of pointers takes a pointer, not a number: a plain pointer is never 0: use ?*u8 with none, or a real address such as a data cell
```

## Parentheses around the literal of a cell

Parentheses change nothing, as after `&` (3.2).

```ents known-bug=#945
data d: *mut u8 = mut (1:u8)
data e: *mut [2]u8 = mut ([1, 2])
test "a cell that is written" {
  d.* += 1
  e[1] += 1
  assert d.* == 2 && e[1] == 3
}
```

## The address of an array that is a copy

A variable that holds an array has no address. Where it is a copy of one in memory, the error says how to have the address instead, whatever asked for it.

```ents
type T = (rows: [4][7]u8)
func f(p: *T, i: u32#4) {
  let r = p.rows[i]
  let a = r.ptr
  let b = r.*
  for x in p.rows { let c = x.ptr }
}
```

```errors
cannot take .ptr of [7]u8: a fixed array held by value has no address: r is a copy of p.rows[i]; for its address, write let r = &p.rows[i]
cannot use .* on [7]u8: r is a copy of p.rows[i]; for its address, write let r = &p.rows[i]
cannot take .ptr of [7]u8: a fixed array held by value has no address: x is a copy of the element; for its address, loop with for &x
```

## The size of a type that is written below

The order of two declarations says nothing of what they are.

```ents known-bug=#921
type R = [sizeof(E)]u8
type E = [t.len]u8
data t = [1:u8, 2]
test "two bytes" { assert sizeof(R) == 2 }
```

A part in parentheses is pointed at inside them, and a number with its type written, cast, is a literal still.

```ents
global g: i32 = 3
data a = [((g))]
data b: *i32 = (g + 1)
data c = [(g + 1) * (g + 2)]
```

```errors
data 'a' is laid out at compile time: its values must be constants
data 'b' is laid out at compile time: its values must be constants
data 'c' is laid out at compile time: its values must be constants
```

```ents
data a = (1:u16) as u32
data b = -(300:i32) as i64
test "cast" { assert a.* == 1 && b.* == -300 }
```

## A string where the elements are no bytes

A string gives bytes, or the numbers of a slice's or a many-pointer's elements. An address is none, and a row of a slice is an element, and none either: a row is written as a string of its own (2.5). Behind a pointer to an array of rows a string is the bytes of all of it (9.0).

```ents
type P = (a: u8, b: *u8)
func a(s: []*u8) -> u32 => s.len
func b(s: [][]u8) -> u32 => s.len
func c(s: [][2]u8) -> u32 => s.len
func d(s: [*][2]u8) -> u32 => 1
func e(s: *[2]*u8) -> u32 => 1
func f(s: *[!]*u8) -> u32 => 1
func g(s: []P) -> u32 => s.len
func h(s: *[1][2]*u8) -> u32 => 1
func i(s: ?[]?*u8) -> u32 => 1
data j: []mut *u8 = mut "ab"
data k: *mut [2]*u8 = mut "ab"
func l() -> u32 => a("ab") + b("ab") + c("ab") + d("ab") + e("ab") + f("ab") + g("ab") + h("ab") + i("ab")
```

```errors
cannot assign a string literal to []mut *u8 — a string is bytes ([]u8); write the *u8 elements as an array literal
cannot assign a string literal to *mut [2]*u8 — a string is bytes ([]u8); write the *u8 elements as an array literal
argument 1: cannot assign a string literal to []*u8 — a string is bytes ([]u8); write the *u8 elements as an array literal
argument 1: cannot assign a string literal to [][]u8 — a string is bytes ([]u8); write the []u8 elements as an array literal
argument 1: cannot assign a string literal to [][2]u8 — a string is bytes ([]u8); write the [2]u8 elements as an array literal
argument 1: cannot assign a string literal to [*][2]u8 — a string is bytes ([]u8); write the [2]u8 elements as an array literal
argument 1: cannot assign a string literal to *[2]*u8 — a string is bytes ([]u8); write the *u8 elements as an array literal
argument 1: cannot assign a string literal to *[!]*u8 — a string is bytes ([]u8); write the *u8 elements as an array literal
argument 1: cannot assign a string literal to []P — a string is bytes ([]u8); write the P elements as an array literal
argument 1: cannot use a string literal as *u8 — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal
argument 1: cannot assign a string of 2 bytes to *[1][2]*u8
argument 1: cannot assign a string literal to ?[]?*u8 — a string is bytes ([]u8); write the ?*u8 elements as an array literal
```

```ents
data rows: [][2]u8 = ["ab", "cd"]
data all: *[2][2]u8 = "abcd"
test "rows" { assert rows.len == 2 && rows[1][0] == 'c' && all[1][1] == 'd' }
```

Where an element of an array that is laid out is an address, the string is none of what lies there, and the error says what to write.

```ents
type Named = (name: []u8, n: u32)
type Padded = extern (a: u8, n: u32)
enum Kind { Plain, Of(u8) }
data slices: []*[]u8 = ["ab"]
data addresses: *[2]**u8 = ["ab"; 2]
data named: []*Named = ["ab"]
data padded: []*Padded = ["ab"]
data floats: []*f32 = ["ab"]
data kinds: []*Kind = ["ab"]
data flags: [][*]bool = ["ab"]
func cells() -> []?*[]u8 => &["ab", none]
```

```errors
cannot assign a string literal to *[]u8: write & before it, for a cell that holds its slice
cannot assign a string literal to **u8: write & before it, for a cell that holds its address
cannot use a string literal as []u8 — a string's bytes fill integers
cannot use a string literal as Padded — a string's bytes fill integers
cannot use a string literal as f32 — a string's bytes fill integers
cannot use a string literal as Kind values
cannot use a string literal as bools
cannot assign a string literal to ?*[]u8: write & before it, for a cell that holds its slice
```

Bytes are no bools and no variants wherever the string stands.

```ents
enum Kind { Plain, Of(u8) }
func flags() -> [*]bool => "ab"
func kinds() -> [*]Kind => "ab"
func element() -> [1][]bool => ["ab"]
func part() -> ([]Kind, u8) => ("ab", 1)
func branch(c: bool) -> []bool => if c { "ab" } else { &[true] }
```

```errors
cannot use a string literal as bools
cannot use a string literal as Kind values
cannot use a string literal as bools
cannot use a string literal as Kind values
cannot use a string literal as bools
```

An array literal is refused as `&` before it would be: a string in it says why it is no such element, and an argument that it is one.

```ents
func cells(list: []*[]u8, n: u32) -> u32 => n
func f() -> u32 => cells(["ab"], 1)
func g() -> []*bool => ["ab"; 2]
func h() -> [](*[]u8, u8) => [(&"ab", 1)]
global g1: []**u8 = ["ab", ("cd")]
```

```errors
cannot assign a string literal to **u8: write & before it, for a cell that holds its address
cannot assign a string literal to **u8: write & before it, for a cell that holds its address
argument 1: cannot assign a string literal to *[]u8: write & before it, for a cell that holds its slice
cannot use a string literal as bools
a literal is laid out in memory only where written so
```

`&"ab"` for a cell that holds the address of something else is a string where the cell holds that.

```ents
func cell() -> **u8 => &"ab"
func typed() -> *u32 => &"ab":*[2]u8
```

```errors
cannot assign *[2]u8 to *u8
cannot assign *[2]u8 to u32
```

## A cast to a range of a number the compiler knows

A wrong promise about a constant is an error in every build (2.2, Ranged Integers). What is worked out from an address of data is such a constant: it is known once the data is laid out. So is a number that a cast alone makes something else.

```ents
data buf = mut [0:u8; 4]
global g: u32#9 = (buf as u32) as u32#9
data d: *[2]u32#13 = [1, ((buf as u32) + 4) as u32#13]
func f() -> *[2]u32 => &[((buf as u32) * 2) as u32#17, (8 as *u8) as u32#9]
test "each is in its range" {
  let at = buf as u32
  assert g == at && d[1] == at + 4 && f()[0] == at * 2 && f()[1] == 8
}
```

```ents known-bug=#947
data buf = mut [0:u8; 4]
global g: u32#4 = (buf as u32) as u32#4
data d: *[2]u32#9 = [1, ((buf as u32) + 1) as u32#9]
func f() -> *[2]u32 => &[1, ((buf as u32) as u32#4) as u32#2]
func h() -> u32 {
  let i = (buf as u32) as u32#8
  return i
}
```

```errors
cannot cast (buf as u32) to u32#4: it is 8, not below 4
cannot cast ((buf as u32) + 1) to u32#9: it is 9, not below 9
cannot cast (buf as u32) to u32#4: it is 8, not below 4
cannot cast (buf as u32) to u32#8: it is 8, not below 8
```

```ents known-bug=#947
global g: u32#4 = (8 as *u8) as u32#4
```

```errors
cannot cast (8 as *u8) to u32#4: it is 8, not below 4
```

What is said of a string's address is looked at wherever it is written, also in a part that the value does not come to.

```ents known-bug=#947
data table = [1:u8, 2, 3]
global g: [*]u8 = ((len: ("ab" as u32) as u32#8, ptr: table): []u8).ptr
func f() -> *[1][*]u8 => &[((len: ("abc" as u32) as u32#4, ptr: table): []u8).ptr]
```

```errors
cannot cast ("ab" as u32) to u32#8: it is 11, not below 8
cannot cast ("abc" as u32) to u32#4: it is 20, not below 4
```

So is what is said in a value of which a number alone is kept: a def, the length of a type, the count of a repeat, what a comptime parameter is given, an index, the address of a data.

```ents known-bug=#947
def one = [("a" as u32) as u32#8].len
type Row = [[("b" as u32) as u32#8].len]u8
func count() -> u32 { let a = [0:u8; [("c" as u32) as u32#8].len]  return a[0] as u32 }
func given(comptime n: u32, x: u32) -> u32 => n + x
func gives(x: u32) -> u32 => given([("d" as u32) as u32#8].len, x)
func picks(x: [3]u32) -> u32 => x[[("e" as u32) as u32#8].len]
data at @ ([("f" as u32) as u32#8].len * 64) = [1:u8]
```

```errors
cannot cast ("a" as u32) to u32#8: it is 9, not below 8
cannot cast ("b" as u32) to u32#8: it is 8, not below 8
cannot cast ("c" as u32) to u32#8: it is 11, not below 8
cannot cast ("d" as u32) to u32#8: it is 12, not below 8
cannot cast ("e" as u32) to u32#8: it is 13, not below 8
cannot cast ("f" as u32) to u32#8: it is 10, not below 8
```

Nor does it matter how the value comes to that number: as a field of a tuple, also where the cast is in another field, as the least of two, as the length of an array that holds it, or of one in memory that is only measured.

```ents known-bug=#947
def field = ([("a" as u32) as u32#8].len, 0:u32).0
def beside = (0:u32, [("b" as u32) as u32#8].len).0
def least = min([("c" as u32) as u32#8].len, 5)
def holder = [[("d" as u32) as u32#8].len, 4].len
def cell = (&[[("e" as u32) as u32#8].len]).len
func f(x: u32) -> u32 => x + ([("f" as u32) as u32#8].len, x).0 + abs([("g" as u32) as u32#8].len as i32) as u32
```

```errors
cannot cast ("a" as u32) to u32#8: it is 8, not below 8
cannot cast ("b" as u32) to u32#8: it is 9, not below 8
cannot cast ("c" as u32) to u32#8: it is 10, not below 8
cannot cast ("d" as u32) to u32#8: it is 11, not below 8
cannot cast ("e" as u32) to u32#8: it is 12, not below 8
cannot cast ("f" as u32) to u32#8: it is 13, not below 8
cannot cast ("g" as u32) to u32#8: it is 14, not below 8
```

What a generic says of an address is looked at in its instances, as no data is laid out for its declaration.

```ents
func g(comptime n: u32) -> u32 => [("abc" as u32) as u32#9].len + n
func h(comptime n: u32) -> u32 => (("abc" as u32) as u32#9) + n
data t = [7:u8; 100]
func f() -> *[3]u8 => "xyz"

test "the data of others" { assert f()[1] == 'y' && t[3] == 7 }
```

```ents known-bug=#947
func h(comptime n: u32) -> u32 => (("abc" as u32) as u32#9) + n
data t = [7:u8; 100]
func f() -> u32 => h(3)
```

```errors
cannot cast ("abc" as u32) to u32#9: it is 108, not below 9
```

## An address worked out from data that comes to 0

A plain pointer is never 0 (2.5), and a cast of a constant to one sees to it. What is worked out from an address of data is a constant too, and wraps in 32 bits.

```ents
data t = [1:u8, 2]
data cells: *[2]*u8 = [((t as u32) + 256) as *u8, ((t as u32) * 2) as *u8]
func f() -> *u8 => ((t as u32) - 4) as *u8

test "bytes on from it, and back" {
  assert cells[0] as u32 == (t as u32) + 256 && cells[1] as u32 == (t as u32) * 2 && f() as u32 == (t as u32) - 4
}
```

```ents known-bug=#947
memory 65536
data high @ 0xFFFFFF00 = [1:u8]
data half @ 0x80000000 = [1:u8]
data cell: *[1]*u8 = [((high as u32) + 256) as *u8]
global g: [*]u8 = ((half as u32) * 2) as [*]u8
func f() -> *u8 => ((high as u32) + 256) as *u8
```

```errors
cannot cast ((high as u32) + 256) to *u8: a plain pointer is never 0
cannot cast ((half as u32) * 2) to [*]u8: a plain pointer is never 0
cannot cast ((high as u32) + 256) to *u8: a plain pointer is never 0
```

```ents known-bug=#947
func f() -> *u8 => ((8 as *u8) as u32 - 8) as *u8
```

```errors
cannot cast ((8 as *u8) as u32 - 8) to *u8: a plain pointer is never 0
```

## A none in a literal in memory

A `none` takes its type from the place the literal is given to, also where `&` lays the literal out for a part of a struct, a tuple or an array, at any depth and in each branch of an `if`.

```ents
type Node = (a: u8, next: ?*Node)
type Two = (l: ?*Node, r: ?*Node, s: []u8)
type Many = (n: []Node, m: [2]?*Node, o: *[2]?*u8)
func a() -> Many => (n: &[(a: 1, next: none), (a: 2, next: &(a: 3, next: none))], m: [&(a: 4, next: none), &(a: 5, next: &(a: 6, next: none))], o: &[none, none])
func b(x: u8) -> Many => (n: &[(a: 1, next: none), (a: 2, next: &(a: 3, next: none))], m: [&(a: 4, next: none), &(a: x, next: &(a: x, next: none))], o: &[none, none])
func c(x: u8, k: bool) -> Many => (n: &[(a: 1, next: none); 2], m: [if k { &(a: x, next: none) } else { none }; 2], o: &[none; 2])
func d(x: u8) -> [2]Two => [(l: none, r: &(a: 1, next: none), s: &[]), (l: &(a: x, next: &(a: 9, next: none)), r: none, s: &[x])]
func f(x: u8, k: bool) -> ?*Node {
  let t: (?*Node, u32) = if k { (&(a: 1, next: &(a: x, next: none)), 1) } else { (none, 2) }
  t = (&(a: 1, next: &(a: x, next: none)), 1)
  t.0 = &(a: 1, next: &(a: x, next: none))
  let (p, n): (?*Node, u32) = (&(a: 1, next: &(a: x, next: none)), 1)
  return if n > 1 { p } else { t.0 }
}
func g(comptime T: type, n: *T) -> u32 => sizeof(T)
func Box(comptime T: type) -> type => (a: T, next: ?*Box(T))
func h(comptime T: type, n: Box(T)) -> u32 => sizeof(T)
func i() -> u32 => g(Node, &(a: 1, next: none)) + h(u8, (a: 1, next: &(a: 1, next: none))) + h((a: 1:u16, next: &(a: 1, next: none)))
func j(x: u8, k: bool) -> Many => if k { (n: &[(a: 1, next: none), (a: 2, next: &(a: 3, next: none))], m: [&(a: 4, next: none), &(a: 5, next: &(a: 6, next: none))], o: &[none, none]) } else { (n: &[], m: [none, none], o: &[none; 2]) }
func l(x: u8, k: bool) -> [2]?*Node => if k { [&(a: 4, next: none), &(a: 5, next: &(a: 6, next: none))] } else { [&(a: x, next: &(a: 5, next: none)), none] }
```

```ents
type Node = (a: u8, next: ?*Node)

func list(x: u8) -> Node => (a: 1, next: &(a: x, next: &(a: 3, next: none)))
func pick(x: u8, k: bool) -> Node => (a: 1, next: if k { &(a: x, next: none) } else { none })
func sum(n: Node) -> u32 {
  let total = n.a as u32
  let at = n.next
  for _ in 9 {
    if let node = at {
      total += node.a
      at = node.next
    }
  }
  return total
}

test "each node is where the one before it says" {
  assert sum(list(20)) == 24
  assert sum(pick(5, true)) == 6
  assert sum(pick(5, false)) == 1
}
```

So it does in the receiver of a method call, which is the call's first argument.

```ents
type Node = (a: u8, next: ?*Node)
func first(n: *Node) -> u8 => n.a
func count(n: Node) -> u32 => if n.next == none { 1 } else { 2 }
func a(x: u8) -> u8 => (&(a: x, next: none)).first()
func b(x: u8) -> u8 => (&(a: x, next: &(a: 1, next: none))).first()
func c(x: u8) -> u32 => (a: x, next: &(a: 1, next: none)).count()
test "each is a list" { assert a(3) == 3 && b(4) == 4 && c(5) == 2 }
```

Where the place says nothing of it, the none has no type, whatever else the literal says.

```ents
type Leaf = (a: u8, p: *u8)
func a() -> u32 { let p = &(a: 1, next: none)  return 1 }
func b() -> (x: u32, y: u32) => (x: 1, y: [&none].len)
func c() -> *?*u8 => &none
```

```errors
none takes its type from where it is used: give it one, as in let p: ?*u8 = none
none has no address: & takes a literal laid out in memory, a value in memory or an element
none has no address: & takes a literal laid out in memory, a value in memory or an element
```

Slices of one length in the branches of an `if`, each in a struct beside other parts: what a branch lays out waits for the end of the function, the last written first.

```ents
type Two = (r: ?*u8, s: []u8)
func a(q: ?*u8, k: bool) -> Two => if k { (r: q, s: &[1, 5]) } else { (r: q, s: &[1, 2]) }
func b(q: ?*u8, k: bool) -> Two => if k { (r: none, s: &[1, 5]) } else { (r: &9, s: &[1, 2]) }
func c(q: u32, k: bool) -> (r: u32, s: *[2]u8) => if k { (r: q, s: &[1, 5]) } else { (r: q, s: &[1, 2]) }
```

## A row of slices that is a value

An element that is an array of slices by itself, a variable or what a call gives back, is stored whole: the address and the length of each slice.

```ents
func rows() -> [2][]u32 => [&[1], &[2, 3]]
func f(p0: [2][]u32) -> *[1][2][]u32 => &[p0]
func g(p0: [2][]u32) -> *[2][2][]u32 => &[rows(), p0]
func h(p0: [2][]u32, c: bool) -> *[1][2][]u32 => &[if c { p0 } else { rows() }]
func i(p0: [1][]u32) -> *[1][1][]u32 => &[p0]
func j(p0: [][2][]u32) -> *[1][2][]u32 => &[p0[0] ?? rows()]

test "each slice is there" {
  let r = rows()
  assert (f(r)[0][1][1] ?? 0) == 3 && f(r)[0][0].len == 1
  assert (g(r)[1][1][0] ?? 0) == 2 && (g(r)[0][0][0] ?? 0) == 1
  assert (h(r, true)[0][1][1] ?? 0) == 3 && (h(r, false)[0][1][0] ?? 0) == 2
  assert (i([r[1]])[0][0][1] ?? 0) == 3 && (j(f(r))[0][1][1] ?? 0) == 3
}
```

<!-- spec:end -->

## Elements that are none of their place

Elements that are numbers of another type are told once, where the literal is, or the one element of a repeat, and numbers of two types that they don't agree. Of any other elements each is told by itself, also in a branch that is read before it meets its place.

```ents
enum C { Red, Blue }
func a(c: bool, x: u32) -> []u8 => if c { &[x, x] } else { &[1] }
func b(c: bool, x: u32) -> []u8 => if c { &[x; 2] } else { &[1] }
func d(c: bool) -> []u8 => if c { &[c, c] } else { &[1] }
func e(c: bool, x: C) -> []C => if c { &[x, 1] } else { &[Red] }
func f(c: bool, x: *u8) -> []u8 => if c { &[x, x] } else { &[1] }
func g(c: bool, x: u32) -> *[1]bool => if c { &[x] } else { &[c] }
func h(c: bool, x: u32, y: i16) -> []u8 => if c { &[x, y] } else { &[1] }
```

```errors
cannot assign u32 to u8
cannot assign u32 to u8
cannot assign bool to u8
cannot assign bool to u8
cannot assign int(1) to C
cannot assign *u8 to u8
cannot assign *u8 to u8
cannot assign u32 to bool
elements have different types: i16 and u32 (write a cast, as in x as T)
```

The type of a `data` says what each element is, a row of any length or a cell of its own. So where it is refused the elements don't have to agree, and each is checked by itself:

```ents
data a: *[1.0][]u8 = [[1, 2], [3]]
data b: Nope = (1, [1, true], [nope])
data c: *[2]Nope = [mut [1], mut [2, 3]]
```

```errors
array length must be an integer: it is float(1)
unknown type 'Nope'
unknown identifier 'nope'
unknown type 'Nope'
```

## An array among other parts that does not fit

An array after `&` that is a part of a literal, or written as one for a place that points to it, is one part: where its elements agree on a type that the place does not take, that is one mistake, said once at the array. So is one that lies in a struct in place, at the element that does not fit.

```ents
func a(x: i32) -> *(*[2]u8, u8) => &(&[x, 1], 2)
func b(x: i32) -> (*[2]u8, u8) => (&[x, 1], 2)
func c(x: i32) -> *(u8, *[2]u8) => &(1, [x, 1])
func d(x: i32) -> *(u8, [2]u8) => &(1, [1, x])
func e(x: u64) -> *[2]*[1]u32 => &[&[x], &[1]]
```

```errors
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign i32 to u8
cannot assign u64 to u32
```

## Addresses in the branches of an if, for what is no address

The branches agree first, on an address with the numbers of both, and that is what is refused, once, at the `if`.

```ents
func a(c: bool) -> u8 { let v: u8 = if c { &2 } else { &3 }  return v }
func b(c: bool) -> u8 { let v: u8 = (if c { &2 } else { &(3:u8) })  return v }
func d(x: u8, c: bool) -> u8 { let v: (u8, u8) = (if c { &(2, 3) } else { &(x, 4) }, 1)  return v.0 }
```

```errors
cannot assign *int(2|3) to u8
cannot assign *u8 to u8
cannot assign *(u8, int(3|4)) to u8
```

## Addresses of several types for a place of one

Where a place asks for an address, and the addresses in an array or in the branches of an `if` agree on none that it takes, each is given to the place, and the error is of the one that does not fit.

```ents
type Box = (id: u8, rows: [4][7]u8)
func list(p: *u32, q: *u8) -> [2]*u8 => [q, p]
func row(p: *u32, q: *u8) -> [2][1]*u8 => [[q], [p]]
func part(p: *u32, q: *u8) -> [2](*u8, u8) => [(q, 1), (p, 2)]
func maybe(p: *u32, q: *u8) -> [3]?*u8 => [q, none, p]
func longer(p: *[2]u8, q: *[3]u8) -> [2]*[2]u8 => [p, q]
func slices(p: []u32, q: []u8) -> [2][]u8 => [q, p]
func branch(c: bool, p: *u32, q: *u8) -> *u8 => if c { q } else { p }
func copied(c: bool, p: *Box, i: u32#4) -> []u8 => if c { &p.rows[1] } else { p.rows[i] }
func neither(p: *[2]u8, q: *[3]u8) -> [2]*u32 => [p, q]
```

```errors
cannot assign *u32 to *u8
cannot assign *u32 to *u8
cannot assign *u32 to *u8
cannot assign *u32 to ?*u8
cannot assign *[3]u8 to *[2]u8
cannot assign []u32 to []u8
cannot assign *u32 to *u8
cannot assign [7]u8 to []u8: write &p.rows[i] for its address
cannot assign *[2]u8 to *u32
cannot assign *[3]u8 to *u32
```

With no such place they have to agree by themselves.

```ents
func f(p: *u32, q: *u8) { let a = [q, p] }
```

```errors
elements have different types: *u32 and *u8 (cast one explicitly)
```

## The address of a string among others

`&"ab"` is the string where its bytes are wanted, and a cell that holds it where a pointer to a slice or to an address is, in an `if`, an array and a tuple as by itself.

```ents
func total(p: *[]u8) -> u32 => p.*.len
func both(p: [2]*[]u8) -> u32 => p[0].*.len * 10 + p[1].*.len
func pick(c: bool) -> u32 => total(if c { &"ab" } else { &"cde" })
func part(c: bool) -> (*[]u8, u8) => if c { (&"abcd", 1) } else { (&"abcde", 2) }
func held(c: bool) -> **[2]u8 => if c { &"ab" } else { &"cd" }
func maybe(c: bool) -> u32 { if let p = (if c { &"ab" } else { none }):?*[]u8 { return p.*.len }  return 0 }
test "cells" {
  assert pick(true) == 2 && pick(false) == 3 && both([&"ab", &"cde"]) == 23
  assert part(true).0.*.len == 4 && part(false).0.*.len == 5
  assert held(false).*[1] == 'd' && maybe(true) == 2 && maybe(false) == 0
}
```

The array that a literal is for a pointer to a slice lies right before the cell that holds the slice, in the order written.

```ents
func rows(p: []*[]u8) -> u32 => p.len
func named(p: [](*[]u8, u8)) -> u32 => p.len
func deep(p: []*[][]u8) -> u32 => p.len
func total(p: *[]u8) -> u32 => p.*.len
export func a() -> u32 => rows(&[&"ef", &[3, 1], &"gh", &[4, 5]]) + deep(&[&[&[3, 1]], &[&[4, 5], &[6]]])
export func b(c: bool) -> u32 => rows(if c { &[&[3, 1], &[4, 5]] } else { &[&[6], &[7, 8]] }) + total(if c { &[1, 2] } else { &[3] })
export func d() -> u32 => named(&[(&[3, 1], 1), (&[4, 5], 2)])
```

```ents
func f(p: *[]u16) -> u32 => p.*.len
func g(p: *[]mut u8) -> u32 => p.*.len
func h(p: *[]u8) -> u32 => p.*.len
func k(p: **[2]u8) -> u32 => p.*[0]
func a(c: bool) -> u32 => f(if c { &"ab" } else { &[1, 2] })
func b(c: bool) -> u32 => g(if c { &"ab" } else { &"cd" })
func d(c: bool) -> u32 => h(if c { "ab" } else { &"cd" })
func e(c: bool) -> u32 => k(if c { &"ab" } else { &"cde" })
```

```errors
cannot assign a string literal to []u16
a literal is constant, and a []mut u8 is writable
a literal is constant, and a []mut u8 is writable
cannot assign *[2]u8 to *[]u8
cannot assign a string of 3 bytes to *[2]u8
```

A string that has its type written on it is of that type: no place makes other elements of its bytes.

```ents
export func first() -> *[2]i8 => (&"ab"):*[2]u8
export func second() -> []i8 => "ab":*[2]u8
export func third(c: bool) -> *[2]i8 => if c { (&"ab"):*[2]u8 } else { &"cd" }
export func fourth() -> *[2]i8 => (if true { &"ab" } else { &"cd" }):*[2]u8
```

```errors
cannot assign *[2]u8 to *[2]i8
cannot assign *[2]u8 to []i8
cannot assign *[2]u8 to *[2]i8
cannot assign *[2]u8 to *[2]i8
```

## A number wanted where parentheses stand

What is wrong with a value that is given to a number is said where it begins, its parentheses with it, and of an address or a struct inside them.

```ents
func a(x: u8) -> u8 { let v: u8 = (&[x, 1])  return v }
func b(p: *u8) -> u8 { let v: u8 = (p)  return v }
func c() -> u8 { let v: u8 = ("ab")  return v }
func d(p: *u16) -> *u8 => (p)
```

```errors
cannot assign *[2]u8 to u8
cannot assign *u8 to u8
cannot assign *[2]u8 to u8
cannot assign *u16 to *u8
```

What is wrong with a literal by itself is said inside them too: that it is too large for the `i32` it gets by default, that it is no value of every type a parameter may be, that a float has no exact value in an `f32`. So is a struct that is not converted, and a codepoint where a string goes. A float that is past every `f32` is a number given to a number.

```ents
func a(c: bool) { let v = (5000000000)  let w = if c { ((5000000000)) } else { 1 }  let x = (4294967295) + 1 }
func b(comptime T: int, c: bool) -> T => if c { (300) } else { ((70000)) }
func c() { let v: f32 = ((0.1 * 0.1))  let w: f32 = ((1.0e200 * 2.0)) }
func d(p: (u32, u32)) -> (u64, u64) => (p)
func e() { let s: []u8 = ('h') }
```

```errors
5000000000 doesn't fit i32: write the type it is used as, 5000000000:i64 or 5000000000:u64
5000000000 doesn't fit i32: write the type it is used as, 5000000000:i64 or 5000000000:u64
4294967295 doesn't fit i32: write a type on the literals it is computed from
300|70000 is not a value of every type T: int may be, such as i8
cannot assign float(0.010000000000000002) to f32: not exactly representable
cannot assign float(2e+200) to f32
cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields
cannot assign 'h' to []u8 — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ("h")
```

A part of a literal and an operand are said with their parentheses, as the number they are there; a string among elements that are no bytes is said inside them.

```ents
func a(comptime T: int, x: T) -> [1]T => [(300)]
func b(comptime T: int, x: T) -> T => x + ((300))
func c(p: (u32, u32)) -> [1](u64, u64) => [(p)]
data d: *[1]u32 = [("ab")]
data e: *[1][2]u8 = [("abc")]
data f: *u8 = (300)
```

```errors
cannot use a string literal among u32 elements — a string is bytes ([]u8); write the u32 elements as an array literal ([1, 2, 3])
cannot assign a string of 3 bytes to [2]u8
cannot assign int(300) to u8
300 is not a value of every type T: int may be, such as i8
300 is not a value of every type T: int may be, such as i8
cannot convert (u32, u32) to (u64, u64) implicitly: convert its fields
```

## What an address in a def and an element in a global are

A def is one number or a bool, so an address is no value of one, also an address that a number is.

```ents
data table = [1:u8, 2]
def pointer = 8 as [*]u8
def cell = table
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
```

Nor is one that is picked out of a tuple.

```ents known-bug=#1016
data table = [1:u8, 2]
def pointer = (8 as [*]u8, 1).0
def cell = (1, table).1
```

```errors
def value must be a compile-time constant
def value must be a compile-time constant
```

A part of a tuple written out is a constant of a global, and an element of an array written out is none, as an element of any other.

```ents
data a = [1:u8, 2]
global second: u32 = ((7, 8), 1).0.1
global address = (1, a).1
global first: u32 = [7, 8][0]
global float: f64 = [true][0] to f64
global one = [a, a][0]
```

```errors
global initializer must be a compile-time constant
global initializer must be a compile-time constant
global initializer must be a compile-time constant
```

## Where the error of a branch in parentheses is

What is wrong with a branch or a part of a literal is said where it is written, parentheses and all, but of an address inside them.

```ents
type Pair = (a: u32, b: u32)
func struct(c: bool, p: (a: u8, b: u32)) -> Pair => if c { (1, 2) } else { (p) }
func first(c: bool, p: (a: u8, b: u32)) -> Pair => if c { (p) } else { (1, 2) }
func array(c: bool, p: [2]u32) -> [2]u8 => if c { (p) } else { [1, 2] }
func address(c: bool, p: *u32, q: *u8) -> *u8 => if c { q } else { (p) }
func slice(c: bool, p: []u32) -> []u8 => if c { (p) } else { &[1, 2] }
func maybe(c: bool, p: ?*u8, q: *u8) -> *u8 => if c { (p) } else { q }
func part(p: *u32) -> (u8, *u8) => (1, (p))
func element(p: *u32) -> [1]*u8 => [(p)]
```

```errors
cannot convert (a: u8, b: u32) to Pair implicitly: convert its fields
cannot convert (a: u8, b: u32) to Pair implicitly: convert its fields
cannot assign [2]u32 to [2]u8
cannot assign *u32 to *u8
cannot assign []u32 to []u8
cannot assign ?*u8 to *u8: it may be none
cannot assign *u32 to *u8
cannot assign *u32 to *u8
```

## When a module has a memory

A module that declares no memory and has no data has one where a parameter, a local or a global is an address, also where nothing reads through it. A name that an `if let` gives to what an optional holds is such a local.

```ents
type S = (a: u32, b: ?*u8)
func area(s: S) -> u32 => if let b = s.b { 1 } else { s.a }
export func f(n: u32) -> u32 => n
```

```ents same-wasm
memory 1
type S = (a: u32, b: ?*u8)
func area(s: S) -> u32 => if let b = s.b { 1 } else { s.a }
export func f(n: u32) -> u32 => n
```

A field makes none by itself, whoever reads it.

```ents
type S = (a: u32, b: *u8, c: []u8)
func area(s: S) -> u32 => s.b as u32 + s.c.len
export func f(n: u32) -> u32 => n
```

```wat same-wasm
(module
  (func $area (param $s_a i32) (param $s_b i32) (param $s_c_ptr i32) (param $s_c_len i32) (result i32)
    (i32.add (local.get $s_b) (local.get $s_c_len)))
  (func (export "f") (param $n i32) (result i32)
    (local.get $n)))
```

A name that a variant's pattern gives is a local too.

```ents known-bug=#989
enum Shape { Dot, One(*u8) }
func area(s: Shape) -> u32 {
  if let One(p) = s { return p as u32 }
  return 0
}
export func f() -> u32 => area(Dot)
```

```ents same-wasm
memory 1
enum Shape { Dot, One(*u8) }
func area(s: Shape) -> u32 {
  if let One(p) = s { return p as u32 }
  return 0
}
export func f() -> u32 => area(Dot)
```

An inline function that is called nowhere is not in the module, and nor are its variables.

```ents
inline func at(p: *u8) -> u32 => p as u32
export func f(n: u32) -> u32 => n
```

```wat same-wasm
(module
  (func (export "f") (param $n i32) (result i32)
    (local.get $n)))
```
