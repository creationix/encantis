# Views

The memory that a pointer or a slice reaches, seen as elements of another type: `p.u32`, `view(T, p)`, and `cstr(z)` over an array that a zero ends, with the errors they give. The page is one compile region: a module with no `errors` block is compiled and its tests are run, and an implementation that is compared with another (`spec --diff`) is held to the same bytes for it.

<!-- spec:begin compile -->

## A view of a pointer

`p.u32` is the address `p`, and memory is read and written through it as `u32`s, with no alignment asked for. Of a `*S` it is a `*[N]T` of as many elements as lie in all of an `S`, of a `[*]S` a `[*]T`, and it writes where `p` does. An array in place is viewed as it lies there. Nothing is computed for one.

```ents
type Row = (cells: [4]u8, n: u32, b: bool)
data buf = mut [1:u8, 2, 3, 4, 5, 6, 7, 8, 9]
data rows = mut [[1:u8, 2, 3, 4], [5, 6, 7, 8]]
data row: *mut Row = mut (cells: [1, 2, 3, 4], n: 5, b: true)
func word(p: *[9]u8) -> u32 => p.u32[1]
func words(p: *[9]u8) -> u32 => p.u32.len
func odd(p: [*]u8) -> u32 => (p + 1).u32[0]
func far(p: [*]u8, i: u32) -> u64 => p.u64[i]
func one(p: *f64) -> u32 => p.u32[1]
func bits(p: *mut [9]u8) -> u32 { p.f32[0] = 1.5  return p.u32[0] }
func low(p: *mut [9]u8, i: u32) { p.i16[i & 3] = -2 }
func add(p: *mut [9]u8) { p.u16[1] += 0x0101 }
func cell(i: u32) -> u16 => rows[i & 1].u16[1]
func field(p: *mut Row) -> u32 { p.cells.u16[1] = 0x0707  return p.cells.u32[0] }
func lit() -> u32 => (&5:u32).u8[0] as u32 + "abcd".u32[0]
test "memory seen as other numbers" {
  assert word(buf) == 0x08070605 && words(buf) == 2 && odd(buf) == 0x05040302
  assert far(buf, 0) == 0x0807060504030201
  assert one(&1.5) == 0x3ff80000
  assert bits(buf) == 0x3fc00000 && buf[3] == 0x3f && buf[2] == 0xc0
  low(buf, 2)
  assert buf[4] == 0xfe && buf[5] == 0xff
  add(buf)
  assert buf[2] == 0xc1 && buf[3] == 0x40
  assert cell(0) == 0x0403 && cell(1) == 0x0807
  assert field(row) == 0x07070201 && row.n == 5
}
```

## A view of a slice

A slice keeps its address, and its length counts the elements of the view that fit in its bytes, rounded down: multiplied where they are smaller, divided where they are larger, and both, in 64 bits, where neither size is a multiple of the other. The slice is computed once. A view of elements of the same size is the slice.

```ents
type Rgb = (r: u8, g: u8, b: u8)
data buf = mut [1:u8, 2, 3, 4, 5, 6, 7, 8, 9]
data sl: []mut u8 = mut [1, 2, 3, 4, 5, 6, 7]
global calls: u32 = 0
func some() -> []u8 { calls += 1  return buf[..5] }
func more(s: []u32) -> []u8 => s.u8
func fewer(s: []u8) -> []u32 => s.u32
func same(s: []u8) -> []i8 => s.i8
func other(s: []u16) -> []Rgb => view(Rgb, s)
func len(s: []u8) -> u32 => s.u32.len
func ptr(s: []u8) -> [*]u32 => s.u32.ptr
func held(s: []u8) -> u32 { let v = s.u16  return v.len + v.len }
func part(i: u32) -> u32 { let t = (buf[i & 7..].u16, 1:u32)  return t.0.len + t.1 }
func made() -> u32 => some().u32.len + view(u16, some()).len
func twice(s: []u8) -> u32 => s.u32.u16.len
func sum(s: []u8) -> (total: u32) { total = 0  for x in s.u16 { total += x } }
func counted(s: []u8) -> (total: u32) { total = 0  for i in s.i8.len { total += s.i8[i] as u32 } }
func indexed(s: []u8) -> (total: u32) { total = 0  for i, x in s.u16 { total += x * i } }
func given(c: bool, s: []u8) -> []u16 => if c { s.u16 } else { s[..0].u16 }
test "lengths of views" {
  assert more(&[1, 2, 3]).len == 12 && fewer(sl).len == 1 && same(sl).len == 7
  assert other(&[1, 2, 3, 4]).len == 2 && len(buf) == 2 && ptr(buf) == buf.u32.ptr
  assert held(sl) == 6 && part(2) == 4 && made() == 3 && calls == 2 && twice(buf) == 4
  assert sum(sl) == 0x0201 + 0x0403 + 0x0605 && counted(sl) == 28
  assert indexed(sl) == 0x0403 + 2 * 0x0605 && given(true, sl).len == 3 && given(false, sl).len == 0
}
```

## Any type whose every bit pattern is a value

`view(T, p)` takes numbers, and structs, tuples and arrays of them, written as a type is anywhere. A struct has no padding, so `(a: u32, b: u16)` lies every 6 bytes. What is assigned starts with a name, so a view is bound before it is written.

```ents
type Pt = (x: i32, y: i32)
data buf = mut [1:u8, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0]
func name() -> i32 => view(Pt, buf)[0].y
func grouped() -> u32 => view(((u32)), buf)[2]
func tuple() -> u32 => view((u32, u16), buf)[0].1 as u32
func field() -> i32 => view((at: Pt), buf)[0].at.y
func struct(p: [*]u8) -> u32 => view((a: u32, b: u16), p)[1].a
func array() -> u16 => view([2]u16, buf)[1][0]
func written(p: *mut [12]u8) -> i32 {
  let v = view(Pt, p)
  v[0].x = 5
  v[0] = (v[0].x + 1, 7)
  return p.i32[0] + p.i32[1]
}
func walked(s: []f32) -> (total: f32) {
  total = 0.0
  for at in view((x: f32, y: f32, z: f32), s) { total += at.y }
}
test "structs and arrays over bytes" {
  assert name() == 2 && grouped() == 3 && tuple() == 2 && field() == 2 && struct(buf) == 0x30000 && array() == 2
  assert written(buf) == 13
  assert walked(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]) == 7.0
}
```

```ents
type Count = u32
type Few = u32#8
type Empty = ()
data buf = mut [0:u8; 12]
func a() -> u32 => view(Few, buf).len
func b() -> u32 => view(u32#4, buf).len
func c() -> u32 => view(bool, buf).len
func d() -> u32 => view((u8, bool), buf).len
func e() -> u32 => view(*[4]u8, buf).len
func f() -> u32 => view([]u8, buf).len
func g() -> u32 => view(Empty, buf).len
func h() -> u32 => view([0]u8, buf).len
func i() -> u32 => view((u8, nope), buf).len
func j() -> u32 => view((a: u8, a: u16), buf).len
func k() -> u32 => view(Nope, buf).len
func l() -> u32 => view(5, buf).len
func m(u: u32) -> u32 => view(u, buf).len
func n() -> u32 => view(buf, u8).len
func o() -> u32 => view(u32).len
func p() -> u32 => view(u32, buf, 3).len
func q() -> u32 => buf.view(u32).len
func r() -> u32 => view(T: u32, buf).len
```

```errors
cannot view memory as Few: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view memory as u32#4: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view memory as bool: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view memory as (u8, bool): only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view memory as *[4]u8: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view memory as []u8: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view memory as Empty: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
cannot view memory as [0]u8: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern
view expects a type first, view(T, bytes)
field 'a' is declared twice
unknown type 'Nope'
view expects a type first, view(T, bytes)
view expects a type first, view(T, bytes)
view expects a type first, view(T, bytes)
'u8' is a type; a type can only be passed for a comptime parameter
view expects 2 arguments, a type and a pointer or slice, got 1
view expects 2 arguments, a type and a pointer or slice, got 3
view expects a type first, view(T, bytes)
'u32' is a type; a type can only be passed for a comptime parameter
view expects a type first, view(T, bytes)
```

## What has no memory to view

A number in a register is converted, and what else is held by value has no address. An array that a zero ends has no length to count: `cstr` makes a slice of it. A `bool` has bit patterns that are no `bool`.

```ents
type Row = (cells: [4]u8, n: u32, b: bool)
data z: *[!]u8 = "ada"
func a(x: u32) -> u8 => x.u8
func b(x: u64) -> u8 => x.u8
func c(x: u64) -> f32 => x.f32
func d(x: f32) -> u32 => x.u32
func e(x: f32) -> f64 => x.f64
func f(x: u32) -> u8 => (x + 1).u8
func g(x: bool) -> u8 => x.u8
func h(x: (u32, u32)) -> u8 => x.u8
func i(x: [4]u8) -> u32 => x.u32
func j() -> u8 => 5.u8
func k(p: *Row) -> u8 => p.n.u8
func l(p: *Row) -> u32 => p.bool.len
func m() -> u32 => z.u32.len
func n() -> u32 => view(u32, z).len
func o(x: u32) -> u32 => view(u8, x).len
func p() -> u32 => view(u8, 5).len
func q(p: []()) -> u32 => p.len
func r() -> u32 => nope.u32.len + view(u32, nope).len
func s(p: *u32) -> u32 => p.u32.len + p.nope.u8.len
```

```errors
[]() is a sequence in memory of (), which has no size: its elements would have no addresses of their own
.u8 views memory through a pointer: 'x' is a u32 held in a register (write x as u8 to convert it)
.u8 views memory through a pointer: 'x' is a u64 held in a register (write x to u8 to convert it)
.f32 views memory through a pointer: 'x' is a u64 held in a register (write x to f32 to convert it)
.u32 views memory through a pointer: 'x' is a f32 held in a register (write x to u32 to convert it)
.f64 views memory through a pointer: 'x' is a f32 held in a register (write x as f64 to convert it)
.u8 views memory through a pointer: 'it' is a u32 held in a register (write it as u8 to convert it)
.u8 views memory through a pointer: 'x' is a bool held in a register
.u8 views memory through a pointer: 'x' is a (u32, u32) held in a register
.u32 views memory through a pointer: 'x' is a [4]u8 held by value
.u8 views memory through a pointer: '5' is a int(5) held in a register
.u8 views memory through a pointer: 'p.n' is a u32 held in a register (write p.n as u8 to convert it)
.bool is no view: a bool has bit patterns that are no bool; read the bytes, .u8, and compare them (b != 0)
cannot view *[!]u8: a terminated array has no length to view; make it a slice first, cstr(z)
cannot view *[!]u8 as u32: a terminated array has no length to view; make it a slice first, cstr(z)
cannot view u32 as u8: view reads memory through a pointer or a slice
cannot view int(5) as u8: view reads memory through a pointer or a slice
unknown identifier 'nope'
unknown identifier 'nope'
no field 'nope' on type *u32
```

A field and a variable that is one register are asked for their address.

```ents
type Row = (cells: [4]u8, n: u32, b: bool)
func a(p: *Row) -> u8 => (&p.n).u8[3]
func b(p: *Row) -> u8 => (&p.b).u8[0]
func c(x: u32) -> u8 { let p = &[x]  return p.u8[1] }
test "through an address" {
  let row: *Row = &(cells: [1, 2, 3, 4], n: 0x05000000, b: true)
  assert a(row) == 5 && b(row) == 1 && c(0x0300) == 3
}
```

A string fills the type it is given for. One that is viewed has the type of the view, as one that is cast has that of the cast, and fills nothing.

```ents
func a() -> u32 { let s: *[2]u16 = "abcd"  return s.len }
func b() -> u32 { let s: *[4]u8 = "abcd".u32  return s.len }
func c() -> u32 { let s: *[4]i8 = "abcd".u8  return s.len }
func d() -> u32 { let s: *[2]u16 = "abcd" as *[4]u8  return s.len }
func e() -> u32 { let s: *[2]u16 = ("abcd": *[4]u8)  return s.len }
func g(x: u32) -> u32 => x + "abcd".u32
```

```errors
cannot assign *[1]u32 to *[4]u8
cannot assign *[4]u8 to *[4]i8
cannot assign *[4]u8 to *[2]u16
cannot assign *[4]u8 to *[2]u16
'+' cannot be applied to u32 and *[1]u32: write the pointer first, p + n
```

## A view writes where all of its source may be written

Any bytes may be written through a view, so one of memory that holds a `bool`, a ranged number or an address only reads.

```ents
type Row = (cells: [4]u8, n: u32, b: bool)
type Pt = (x: i32, y: i32)
func a(p: *mut Row) { p.u32[0] = 1 }
func b(p: *mut Row) { p.cells.u32[0] = 1 }
func c(p: *mut Pt) { p.u32[0] = 1 }
func d(p: *mut *u32) { p.u32[0] = 1 }
func e(p: [*]mut bool) { p.u8[4] = 1 }
func f(p: *mut u32#8) { p.u32[0] = 1 }
func g(p: *[2]u32) { p.u8[0] = 1 }
func h(s: []mut bool) { s.u8[..] = 1 }
func i(s: []mut u32) { s.u8[..] = 1 }
```

```errors
cannot write through const pointer — use *mut for mutable access
cannot write through const pointer — use *mut for mutable access
cannot write through const pointer — use *mut for mutable access
cannot write through const pointer — use *mut for mutable access
cannot write through const pointer — use *mut for mutable access
cannot write through a const range — use *mut or []mut for mutable access
```

## Nothing is stored in a view

`p.u32` loads nothing, so there is no `u32` behind it to assign, and its address and length are worked out.

```ents
data buf = mut [0:u8; 8]
data sl: []mut u8 = mut [1, 2, 3, 4, 5, 6, 7]
global g: u32 = 0
func a() { buf.u32 = 5 }
func b() { sl.u16 += 1 }
func c() { sl.u32.len = 1 }
func d() { sl.u32.ptr = buf.u32.ptr }
func e() { buf.u32.len = 1 }
func f() { g.u8 = 1 }
func h(p: [*]mut u8) { p.u32 = 0 }
```

```errors
cannot assign to .u32: it is the memory seen as *mut [2]u32, not the u32 at its start — write .u32[0] = value to store one
cannot assign to .u16: it is the memory seen as []mut u16, not the u16 at its start — write .u16[0] = value to store one
cannot assign to a part of a type view: it is worked out from its source, not stored — write to its elements, or to the source
cannot assign to a part of a type view: it is worked out from its source, not stored — write to its elements, or to the source
cannot assign to a part of a type view: it is worked out from its source, not stored — write to its elements, or to the source
.u8 views memory through a pointer: 'g' is a u32 held in a register (write g as u8 to convert it)
cannot assign to .u32: it is the memory seen as [*]mut u32, not the u32 at its start — write .u32[0] = value to store one
```

## A fill and a copy through a view

```ents
data buf = mut [9:u8; 12]
data from = [1:u32, 2, 3]
func fill() { buf.u32[1..] = 0x01010101 }
func halves() { buf.u16[..2] = 0x0203 }
func copy() { buf[..4] = from.u8[4..8] }
func words() { buf.u32[..] = from }
func literal() { buf.u32[..2] = &[7, 8] }
func some(s: []mut u8, n: u32) { return when n > s.u32.len  s.u32[..n] = n }
func all(s: []mut u8) { s.u32[..] = 0 }
func many(p: [*]mut u8, n: u32) { p.u16[..n] = 0 }
func lengths(s: []mut u8, t: []u8) { return when s.u32.len != t.u32.len  s.u32[..] = t.u32 }
test "views filled and copied" {
  fill()
  assert buf[3] == 9 && buf[4] == 1 && buf[11] == 1
  halves()
  assert buf[0] == 3 && buf[1] == 2 && buf[3] == 2 && buf[4] == 1
  copy()
  assert buf.u32[0] == 2
  words()
  assert buf.u32[0] == 1 && buf.u32[1] == 2 && buf.u32[2] == 3
  literal()
  assert buf.u32[0] == 7 && buf.u32[1] == 8 && buf.u32[2] == 3
  some(buf[..11], 2)
  assert buf.u32[0] == 2 && buf.u32[1] == 2 && buf.u32[2] == 3
  all(buf[..7])
  assert buf.u32[0] == 0 && buf.u32[1] == 2
  many(buf, 3)
  assert buf.u32[1] == 0 && buf.u32[2] == 3
  lengths(buf[..10], from.u8[4..])
  assert buf.u32[0] == 2 && buf.u32[1] == 3 && buf.u32[2] == 3
}
```

## The length of a view is its own

A comparison with it proves an index of the view, and one with the length of the slice does not, whatever the sizes. The same slice has the same view until it is written. Of a length that is a number it is a number.

```ents
data buf = mut [0:u8; 12]
func a(s: []u8, i: u32) -> u32 { return 0 when i >= s.u32.len  return s.u32[i] + s.i32[i] as u32 + view(u32, s)[i] }
func b(s: []u8, i: u32) -> u32 { let v = s.u32  return 0 when i >= v.len  return v[i] + s.u32[i] }
func c(s: *mut (v: []u8), i: u32) -> u32 { return 0 when i >= s.v.u32.len  return s.v.u32[i] }
func d(s: []u8) -> u32 { return 0 when s.u32.len == 0  return s.u32[s.u32.len - 1] }
func e(s: []u8, n: u32) -> []u32 { assert n <= s.u32.len  return s.u32[n..] }
func f() -> u32 => buf.u32[2]
func g() -> u32 { let v = buf[1..10]  return v.u32[1] }
func h() -> u32 { let n = 9:u32  let v = buf[..n].u32  return v[1] }
func i() -> (n: u32) { n = 0  let v = buf[..9]  for i in v.u32.len { n += v.u32[i] } }
func j(i: u32#3) -> u32 => buf.u32[i]
func k() -> u32 { let z = [0:u8; buf.u32.len]  return z.len }
```

```ents
data buf = mut [0:u8; 12]
func a(s: []u8, i: u32) -> u32 { return 0 when i >= s.len  return s.u32[i] }
func b(s: []u8, i: u32) -> u8 { return 0 when i >= s.len  return s.u8[i] }
func c(s: []u8) -> u32 { return 0 when s.len < 8  return s.u32[1] }
func d(s: []u8, i: u32) -> u32 { return 0 when i >= s.u32.len  s = buf  return s.u32[i] }
func e(s: []u8, i: u32) -> u32 { return 0 when i >= s.u32.len  s.len = 3  return s.u32[i] }
func f(s: *mut (v: []u8), i: u32) -> u32 { return 0 when i >= s.v.u32.len  buf[0] = 1  return s.v.u32[i] }
func g(s: []u8, i: u32) -> u32 { return 0 when i >= s.u16.len  return s.u32[i] }
func h(s: []u8, t: []u8, i: u32) -> u32 { return 0 when s.len != t.len || i >= s.u32.len  return t.u32[i] }
func i() -> u32 { let n = 9:u32  let v = buf[..n].u32  return v[2] }
func j(i: u32#4) -> u32 => buf.u32[i]
func k() -> u32 => buf.u32[3]
```

```errors
runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index 1 on []u32 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.u32.len' were compared, but 's.len' is assigned on line 5: compare them again before this index
runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.u32.len' were compared, but 's.len' is assigned on line 6: compare them again before this index
runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... }). 'i' and 's.v.u32.len' were compared, but what is on line 7 may write what is in memory: compare them again before this index
runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
runtime index on []u32 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
index 2 on []mut u32 requires 'if let' or '??': a slice's length is only known at run time (as in xs[i] ?? v, or if let x = xs[i] { ... })
index type u32#4 may exceed *mut [3]u32 bounds (max index 3 >= 3) — narrow the index range to fit, or use '??'
index 3 out of bounds for *mut [3]u32
```

## A view that is known when the program is compiled

A view of data and of a range of data by constants is an address and a length that are known, so a global and other data hold it.

```ents
data buf = mut [1:u8, 2, 3, 4, 5, 6, 7, 8, 9]
data sl: []mut u8 = mut [1, 2, 3, 4, 5, 6, 7]
global words: []u32 = view(u32, sl)
global halves: []u16 = buf[1..].u16
global count: u32 = sl.u32.len
global bytes: []mut i8 = buf.i8
data views: [][]u16 = [buf.u16, sl.u16, sl[2..4].u16]
data held: *(a: []u32, b: u32) = (buf.u32, sl.u32.len)
test "views held" {
  assert words.len == 1 && halves.len == 4 && count == 1 && bytes.len == 9
  assert views[0].len == 4 && views[1].len == 3 && views[2].len == 1
  assert held.a.len == 2 && held.b == 1
  words = buf.u32
  assert words.len == 2
}
```

## The elements before a zero

`cstr_len(z)` scans an array that a zero ends for the zero, and `cstr(z)` is the slice of the elements before it. The address is computed once, and an element that no register holds in 32 bits is read as 64.

```ents
data word: *[!]u8 = "ada"
data empty: *[!]u8 = ""
data half: *[!]u16 = [256, 2, 3]
data wide: *[!]i64 = [4294967296, -1]
data names: *[!]*[!]u8 = ["ab", "cde"]
global calls: u32 = 0
func some() -> *[!]u8 { calls += 1  return word }
func len(z: *[!]u8) -> u32 => cstr_len(z)
func slice(z: *[!]u8) -> []u8 => cstr(z)
func method(z: *[!]u8) -> u32 => z.cstr().len + z.cstr_len()
func once() -> u32 => cstr(some()).len
func sum(z: *[!]u8) -> (total: u32) { total = 0  for c in cstr(z) { total += c } }
func viewed(z: *[!]u16) -> u32 => cstr(z).u8.len
func at(z: *[!]u8, i: u32) -> u8 { let s = cstr(z)  return 0 when i >= s.len  return s[i] }
test "scans" {
  assert len(word) == 3 && len(empty) == 0 && slice(word)[..].len == 3 && method(word) == 6
  assert once() == 3 && calls == 1 && sum(word) == 97 + 100 + 97
  assert cstr_len(half) == 3 && viewed(half) == 6 && cstr_len(wide) == 2 && cstr_len(names) == 2
  assert at(word, 1) == 100 && at(word, 3) == 0
}
```

```ents
data buf = mut [1:u8, 2, 3]
data z: *[!]u8 = "ada"
func a() -> u32 => cstr_len(buf)
func b() -> u32 => cstr_len("abc")
func c(s: []u8) -> u32 => cstr(s).len
func d(x: u32) -> u32 => cstr(x).len
func e() -> u32 => cstr_len()
func f() -> u32 => cstr(z, 1).len
func g() -> u32 => cstr(z)
func h() -> u32 => cstr_len(z: 1)
func i() -> u32 => cstr_len(nope)
func j() -> u8 => z[0]
func k(i: u32) -> u8 { return 0 when i >= cstr_len(z)  return cstr(z)[i] }
```

```errors
cstr_len takes a terminated array (*[!]T), got *mut [3]u8
cstr_len takes a terminated array (*[!]T), got *[3]u8
cstr takes a terminated array (*[!]T), got []u8
cstr takes a terminated array (*[!]T), got u32
cstr_len expects 1 argument, got 0
cstr expects 1 argument, got 2
cannot assign []u8 to u32
'cstr_len' takes positional arguments
unknown identifier 'nope'
cannot index *[!]u8: loop over it (for x in z), or make it a slice with cstr(z)
runtime index on []u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })
```

## A name of the program hides the function

```ents
func view(a: u32, b: u32) -> u32 => a + b
func cstr(s: []u8) -> u32 => s.len
test "the program's own" {
  assert view(1, 2) == 3 && 1.view(2) == 3 && cstr("abcd") == 4
}
```

<!-- spec:end -->
