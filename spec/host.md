# The host's edge

What is checked of a value that comes in from the host ([What the host sees](../docs/encantis.md#what-the-host-sees)), written out. An exported function that has something to check is entered through a function of its own, `f%entry`, which checks its arguments and calls it. The program itself calls `f`, and checks nothing. The page is one compile region.

<!-- spec:begin compile -->

## Addresses

A plain address is not 0, and the value or the values that it is the address of lie in memory, their end worked out in 64 bits. The two are one test. Where nothing says how much lies there, the first is all.

```ents
memory 1
export func one(p: *u32) -> u32 => p.*
export func three(n: u32, p: *[3]u16) -> u32 => n
export func text(p: *[!]u8) -> u32 => 1
```

```wat same-wasm
(module
  (memory 1)
  (func $one (param i32) (result i32) (i32.load (local.get 0)))
  (func $one%entry (param i32) (result i32)
    (if (i32.or
          (i32.eqz (local.get 0))
          (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0)) (i64.const 4))
                    (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
      (then (unreachable)))
    (call $one (local.get 0)))
  (func $three (param i32 i32) (result i32) (local.get 0))
  (func $three%entry (param i32 i32) (result i32)
    (if (i32.or
          (i32.eqz (local.get 1))
          (i64.gt_u (i64.add (i64.extend_i32_u (local.get 1)) (i64.const 6))
                    (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
      (then (unreachable)))
    (call $three (local.get 0) (local.get 1)))
  (func $text (param i32) (result i32) (i32.const 1))
  (func $text%entry (param i32) (result i32)
    (if (i32.eqz (local.get 0)) (then (unreachable)))
    (call $text (local.get 0)))
  (export "one" (func $one%entry))
  (export "three" (func $three%entry))
  (export "text" (func $text%entry)))
```

An optional one may be 0, which is none, and is checked where it is not. One that says neither that it is there nor how much is, is not checked, and its function is exported as it is.

```ents
memory 1
export func maybe(p: ?*u32) -> bool => p == none
export func elements(p: ?[*]u8) -> bool => p == none
```

```wat same-wasm
(module
  (memory 1)
  (func $maybe (param i32) (result i32) (i32.eqz (local.get 0)))
  (func $maybe%entry (param i32) (result i32)
    (if (local.get 0)
      (then (if (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0)) (i64.const 4))
                          (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16)))
              (then (unreachable)))))
    (call $maybe (local.get 0)))
  (func $elements (param i32) (result i32) (i32.eqz (local.get 0)))
  (export "maybe" (func $maybe%entry))
  (export "elements" (func $elements)))
```

A name for an address, or a brand of one, is checked as the address is. What lies behind an address that was checked is not followed: a `**u8` is the address of 4 bytes.

```ents
memory 1
type Cell = *u32
type Spot = brand *u32
export func a(p: Cell, q: Spot, r: **u8) -> u32 => 1
```

```ents same-wasm
memory 1
export func a(p: *u32, q: *u32, r: *u32) -> u32 => 1
```

## Slices

The elements that a slice's length counts lie in memory, and a plain one is at address 0 only where it has none: its first element would have the address of none.

```ents
memory 1
export func bytes(s: []u8) -> u32 => s.len
export func maybe(s: ?[]u8) -> bool => s == none
```

```wat same-wasm
(module
  (memory 1)
  (func $bytes (param i32 i32) (result i32) (local.get 1))
  (func $bytes%entry (param i32 i32) (result i32)
    (if (i32.or
          (i32.and (i32.eqz (local.get 0)) (i32.ne (local.get 1) (i32.const 0)))
          (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0)) (i64.extend_i32_u (local.get 1)))
                    (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
      (then (unreachable)))
    (call $bytes (local.get 0) (local.get 1)))
  (func $maybe (param i32 i32) (result i32) (i32.eqz (local.get 0)))
  (func $maybe%entry (param i32 i32) (result i32)
    (if (local.get 0)
      (then (if (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0)) (i64.extend_i32_u (local.get 1)))
                          (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16)))
              (then (unreachable)))))
    (call $maybe (local.get 0) (local.get 1)))
  (export "bytes" (func $bytes%entry))
  (export "maybe" (func $maybe%entry)))
```

That is one test for elements of any size. A slice that is not at address 0 and ends in memory has less than 4 GiB of elements, so nothing asks that apart.

```ents known-bug=#946
memory 1
export func words(s: []u32) -> u32 => s.len
```

```wat same-wasm
(module
  (memory 1)
  (func $words (param i32 i32) (result i32) (local.get 1))
  (func $words%entry (param i32 i32) (result i32)
    (if (i32.or
          (i32.and (i32.eqz (local.get 0)) (i32.ne (local.get 1) (i32.const 0)))
          (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0))
                             (i64.mul (i64.extend_i32_u (local.get 1)) (i64.const 4)))
                    (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
      (then (unreachable)))
    (call $words (local.get 0) (local.get 1)))
  (export "words" (func $words%entry)))
```

## In a struct, an array, an enum

An address is checked wherever it lies in the parameters, each part of a struct or an array as a parameter of its own would be.

```ents
memory 1
type In = (n: u8, p: ?*u8)
export func f(row: (In, *u16), pair: [2]*u32) -> u32 => row.1.* as u32
```

```ents same-wasm
memory 1
export func f(n: u8, p: ?*u8, q: *u16, a: *u32, b: *u32) -> u32 => q.* as u32
```

What a variant of an enum holds is checked under its tag. The tag itself is not checked, and under one that no variant has nothing is, as no payload is read there.

```ents
memory 1
enum E { None, One(p: *u8), Two(n: u32, q: ?*u8) }
export func f(e: E) -> bool => e.is_none()
func is_none(e: E) -> bool => if let None = e { true } else { false }
```

```wat same-wasm
(module
  (memory 1)
  (func $f (param i32 i32 i32) (result i32)
    (call $is_none (local.get 0) (local.get 1) (local.get 2)))
  (func $f%entry (param i32 i32 i32) (result i32)
    (if (i32.eq (local.get 0) (i32.const 1))
      (then (if (i32.or
                  (i32.eqz (local.get 1))
                  (i64.gt_u (i64.add (i64.extend_i32_u (local.get 1)) (i64.const 1))
                            (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
              (then (unreachable)))))
    (if (i32.eq (local.get 0) (i32.const 2))
      (then (if (local.get 2)
              (then (if (i64.gt_u (i64.add (i64.extend_i32_u (local.get 2)) (i64.const 1))
                                  (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16)))
                      (then (unreachable)))))))
    (call $f (local.get 0) (local.get 1) (local.get 2)))
  (func $is_none (param i32 i32 i32) (result i32)
    (if (result i32) (i32.eq (local.get 0) (i32.const 0)) (then (i32.const 1)) (else (i32.const 0))))
  (export "f" (func $f%entry)))
```

So a tag that no variant has comes in, unless the module is built to check it (below), and is stored as its low bits: of a tag of 256 the payload is neither checked nor stored, and what is stored is the first variant, with the bytes that lay there. Whether the host is held to a tag that fits its place is a question for the language ([#957](https://github.com/creationix/encantis/issues/957)); until it is answered this is what the released compiler does.

```ents
memory 1
enum E { A(s: []u8), B(n: u32), C }
data cell = mut [B(70000)]
export func put(e: E) { cell[0] = e }
```

```wat same-wasm
(module
  (memory 1)
  (func $put (param i32 i32 i32)
    (i32.store8 (i32.const 8) (local.get 0))
    (if (i32.eq (local.get 0) (i32.const 0))
      (then
        (i32.store offset=1 (i32.const 8) (local.get 1))
        (i32.store offset=5 (i32.const 8) (local.get 2)))
      (else (if (i32.eq (local.get 0) (i32.const 1))
        (then (i32.store offset=1 (i32.const 8) (local.get 1)))))))
  (func $put%entry (param i32 i32 i32)
    (if (i32.eq (local.get 0) (i32.const 0))
      (then (if (i32.or
                  (i32.and (i32.eqz (local.get 1)) (i32.ne (local.get 2) (i32.const 0)))
                  (i64.gt_u (i64.add (i64.extend_i32_u (local.get 1)) (i64.extend_i32_u (local.get 2)))
                            (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
              (then (unreachable)))))
    (call $put (local.get 0) (local.get 1) (local.get 2)))
  (export "put" (func $put%entry))
  (data (i32.const 8) "\01p\11\01"))
```

The tag of an enum of two is read as a bool ([Variant Patterns](../docs/encantis.md#variant-patterns)), so any but 0 is the second's, and what the second holds is checked under each of them.

```ents
memory 1
enum E { None, Some(p: *u8) }
export func f(e: E) -> u32 => 1
```

```wat same-wasm
(module
  (memory 1)
  (func $f (param i32 i32) (result i32) (i32.const 1))
  (func $f%entry (param i32 i32) (result i32)
    (if (local.get 0)
      (then (if (i32.or
                  (i32.eqz (local.get 1))
                  (i64.gt_u (i64.add (i64.extend_i32_u (local.get 1)) (i64.const 1))
                            (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
              (then (unreachable)))))
    (call $f (local.get 0) (local.get 1)))
  (export "f" (func $f%entry)))
```

What two variants ask alike is asked once, under one test of the tag, and under none where every tag asks it.

```ents
memory 1
enum E { A(p: *u8), B(q: *u8), C(r: *u8), D }
enum F { G(p: *u8), H(q: *u8) }
export func f(e: E, g: F) -> u32 => 1
```

```wat same-wasm
(module
  (memory 1)
  (func $f (param i32 i32 i32 i32) (result i32) (i32.const 1))
  (func $f%entry (param i32 i32 i32 i32) (result i32)
    (if (i32.lt_u (local.get 0) (i32.const 3))
      (then (if (i32.or
                  (i32.eqz (local.get 1))
                  (i64.gt_u (i64.add (i64.extend_i32_u (local.get 1)) (i64.const 1))
                            (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
              (then (unreachable)))))
    (if (i32.or
          (i32.eqz (local.get 3))
          (i64.gt_u (i64.add (i64.extend_i32_u (local.get 3)) (i64.const 1))
                    (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
      (then (unreachable)))
    (call $f (local.get 0) (local.get 1) (local.get 2) (local.get 3)))
  (export "f" (func $f%entry)))
```

An address in a slot of 64 bits is the low half of it, as the function reads it.

```ents
memory 1
enum E { A(p: *[!]u8), B(n: u64), C }
export func f(e: E) -> u32 => 1
```

```wat same-wasm
(module
  (memory 1)
  (func $f (param i32 i64) (result i32) (i32.const 1))
  (func $f%entry (param i32 i64) (result i32)
    (if (i32.eq (local.get 0) (i32.const 0))
      (then (if (i32.eqz (i32.wrap_i64 (local.get 1))) (then (unreachable)))))
    (call $f (local.get 0) (local.get 1)))
  (export "f" (func $f%entry)))
```

A module has a memory for such an address, as it has for a parameter that is one, also where nothing of it is checked but that it is not 0, and where nothing is. An array of no elements has none in it.

```ents
type F = (f: (u32) -> u32, x: u32)
enum E { A, B(p: [*]u8) }
export func held(s: (p: *F, n: u32)) -> u32 => s.n
export func element(s: [2][*]u8) -> u32 => 2
export func variant(e: E) -> u32 => 3
export func none_there(s: (p: ?[*]u8, n: u32)) -> u32 => s.n
```

```ents
func held(s: (p: *u8, n: u32)) -> u32 => s.n
export func empty(s: (p: [0]*u8, n: u32)) -> u32 => s.n
```

## Who enters where

Only the export is of the function that checks. A call from inside is of the function itself, also of an exported one, and also in a test.

```ents
memory 1
export func sum(s: []u8) -> u32 {
  let all: u32 = 0
  for v in s { all += v }
  return all
}
export func twice() -> u32 => sum("ab") * 2
test "a call from inside" { assert twice() == 390 && sum("a") == 97 }
```

```wat
(func $twice (result i32) (i32.mul (call $sum (i32.const 8) (i32.const 2)) (i32.const 2)))
(export "sum" (func $sum%entry))
(export "twice" (func $twice))
```

An inline function that is exported is a function of the module too, and is entered as any other.

```ents
memory 1
export inline func first(p: *u8) -> u8 => p.*
```

```ents same-wasm
memory 1
export func first(p: *u8) -> u8 => p.*
```

A module whose function is given an address has a memory, also where nothing in it reads or writes one.

```ents
enum E { A(p: *u8), B }
export func f(e: E) -> u32 => if let B = e { 1 } else { 0 }
```

```ents same-wasm
memory 1
enum E { A(p: *u8), B }
export func f(e: E) -> u32 => if let B = e { 1 } else { 0 }
```

## What goes out

The address of an `extern` struct that a function of the host is given is a multiple of its alignment, or the call traps. A slice of none has no address to ask that of, and its length is itself the condition, as it is for a slice of numbers that comes in.

```ents
type Part = extern (at: u32, len: u32)
import "w" "write" func write(rows: []Part) -> u32
export memory
export func f(rows: *[2]Part) -> u32 => write(rows)
```

## Every value, where the build asks it

The host is trusted for a number to be one of its type. A module built with `--check-host` checks that as well, in the same place: a number is not above the most its type holds, a signed one is its own sign extension, and a tag is one of a variant.

```ents check-host
export func numbers(a: u8, b: u16, c: bool, d: i8, e: i16) -> u32 => 1
```

```wat same-wasm
(module
  (func $numbers (param i32 i32 i32 i32 i32) (result i32) (i32.const 1))
  (func $numbers%entry (param i32 i32 i32 i32 i32) (result i32)
    (if (i32.gt_u (local.get 0) (i32.const 255)) (then (unreachable)))
    (if (i32.gt_u (local.get 1) (i32.const 65535)) (then (unreachable)))
    (if (i32.gt_u (local.get 2) (i32.const 1)) (then (unreachable)))
    (if (i32.ne (local.get 3) (i32.extend8_s (local.get 3))) (then (unreachable)))
    (if (i32.ne (local.get 4) (i32.extend16_s (local.get 4))) (then (unreachable)))
    (call $numbers (local.get 0) (local.get 1) (local.get 2) (local.get 3) (local.get 4)))
  (export "numbers" (func $numbers%entry)))
```

A ranged number is below its bound. Where 0 is all it may be, the number is the test, and where the bound leaves every number of its register, there is none.

```ents check-host
type Slot = brand u32#8
export func ranges(a: u32#6, b: Slot, c: u32#1, d: u64#10, e: u64#1) -> u32 => 1
export func all(a: u32, b: i32, c: u64, d: i64, e: f32, f: f64) -> u32 => 1
```

```wat same-wasm
(module
  (func $ranges (param i32 i32 i32 i64 i64) (result i32) (i32.const 1))
  (func $ranges%entry (param i32 i32 i32 i64 i64) (result i32)
    (if (i32.gt_u (local.get 0) (i32.const 5)) (then (unreachable)))
    (if (i32.gt_u (local.get 1) (i32.const 7)) (then (unreachable)))
    (if (local.get 2) (then (unreachable)))
    (if (i64.gt_u (local.get 3) (i64.const 9)) (then (unreachable)))
    (if (i64.ne (local.get 4) (i64.const 0)) (then (unreachable)))
    (call $ranges (local.get 0) (local.get 1) (local.get 2) (local.get 3) (local.get 4)))
  (func $all (param i32 i32 i64 i64 f32 f64) (result i32) (i32.const 1))
  (export "ranges" (func $ranges%entry))
  (export "all" (func $all)))
```

Once the tag is known to be one that a variant has, what every variant asks is under no test of it, and so is what the variant of an enum of one asks.

```ents check-host
enum E { A(n: u8), B(n: u8), C(n: u8, b: bool) }
enum One { Only(b: bool) }
export func f(e: E, o: One) -> u32 => 1
```

```wat same-wasm
(module
  (func $f (param i32 i32 i32 i32 i32) (result i32) (i32.const 1))
  (func $f%entry (param i32 i32 i32 i32 i32) (result i32)
    (if (i32.ge_u (local.get 0) (i32.const 3)) (then (unreachable)))
    (if (i32.gt_u (local.get 1) (i32.const 255)) (then (unreachable)))
    (if (i32.eq (local.get 0) (i32.const 2))
      (then (if (i32.gt_u (local.get 2) (i32.const 1)) (then (unreachable)))))
    (if (local.get 3) (then (unreachable)))
    (if (i32.gt_u (local.get 4) (i32.const 1)) (then (unreachable)))
    (call $f (local.get 0) (local.get 1) (local.get 2) (local.get 3) (local.get 4)))
  (export "f" (func $f%entry)))
```

What all variants but one ask is under the test that it is not that one, which for the first is the tag itself.

```ents check-host
enum E { None, A(n: u8), B(n: u8) }
enum F { C(n: u8), Rest, D(n: u8) }
export func f(e: E, g: F) -> u32 => 1
```

```wat same-wasm
(module
  (func $f (param i32 i32 i32 i32) (result i32) (i32.const 1))
  (func $f%entry (param i32 i32 i32 i32) (result i32)
    (if (i32.ge_u (local.get 0) (i32.const 3)) (then (unreachable)))
    (if (local.get 0)
      (then (if (i32.gt_u (local.get 1) (i32.const 255)) (then (unreachable)))))
    (if (i32.ge_u (local.get 2) (i32.const 3)) (then (unreachable)))
    (if (i32.ne (local.get 2) (i32.const 1))
      (then (if (i32.gt_u (local.get 3) (i32.const 255)) (then (unreachable)))))
    (call $f (local.get 0) (local.get 1) (local.get 2) (local.get 3)))
  (export "f" (func $f%entry)))
```

Without the flag none of this is in the module.

```ents
enum E { A(n: u8), B(n: u8), C }
export func f(e: E, a: u32#6, b: bool, c: i8) -> u32 => a
```

```wat same-wasm
(module
  (func $f (param i32 i32 i32 i32 i32) (result i32) (local.get 2))
  (export "f" (func $f)))
```

An address is checked in both builds alike, and what lies behind one in neither.

```ents check-host
memory 1
export func f(p: *(u8, bool), n: u32) -> u32 => n
```

```ents same-wasm
memory 1
export func f(p: *(u8, bool), n: u32) -> u32 => n
```

<!-- spec:end -->
