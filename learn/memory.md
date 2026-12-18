---
image: /site/share.png
---
# Memory, pointers and slices

<!-- spec:begin compile -->

Variables live in registers. WebAssembly locals and globals hold numbers and nothing else, so anything bigger, like a string, a table or a buffer, lives in the module's linear memory, and the code reaches it through an address. Encantis gives those addresses types.

## Data

`data` lays out values in the module's data section when the program is compiled, and names the address they're at.

```ents
data primes = [2:u32, 3, 5, 7, 11, 13]
data greeting = "hello"
data scratch = mut [0:u8; 256]

test "data" {
  assert primes[4] == 11
  assert primes.len == 6
  assert greeting[0] == 'h'
  scratch[0] = 42
  assert scratch[0] == 42
}
```

`primes` is a `*[6]u32`, a pointer to six `u32`s, and `greeting` is a `*[5]u8`. Data is read-only unless it says `mut`. `[0:u8; 256]` is 256 zero bytes, and `mut` lets the program write to them. Only `data` says `mut` on a literal: memory a function writes is declared like this, at the top of the file or a test, or allocated (see `defer` below).

The compiler places everything for you: data starts at address 8, each value aligned for its type. Address 0 is null: nothing is ever there, and no pointer is 0. A string written anywhere in a program, as an argument for example, is laid out the same way.

## Pointers

A pointer type says what it points to and whether it may be written through.

| Type | What it is |
|---|---|
| `*T` | the address of one `T`, read-only |
| `*mut T` | the address of one `T`, writable |
| `*[N]T` | the address of `N` `T`s in a row |
| `[*]T` | the address of a run of `T`s of unknown length |
| `[]T` | a slice: an address and a length |
| `?*T`, `?[]T` | a pointer or a slice that may be `none` |

Pointers are read-only unless they say `mut`. Writing through a `*T` is an error, so a function that takes one promises not to change what it points to. A `*mut T` is accepted wherever a `*T` is wanted.

```ents
func reset(counts: *[4]u32) {
  counts[0] = 0
}
```

```errors
cannot write through const pointer — use *mut for mutable access
```

`p.*` is the value a pointer points to, and `&p[i]` is an element's address.

```ents
data counter = mut [0:u32]

func bump(p: *mut u32) {
  p.* += 1
}

test "through a pointer" {
  bump(&counter[0])
  bump(&counter[0])
  assert counter[0] == 2
}
```

## Slices

A slice, `[]T`, is a pointer and a length, held in two registers. `.len` is its length, and a pointer to an array is accepted wherever a slice is wanted. A slice is how a function takes "some bytes" or "some numbers" without caring where they came from.

```ents
func sum(xs: []u32) -> u32 {
  let total: u32 = 0
  for x in xs { total += x }
  return total
}

data weights = [3:u32, 1, 4, 1, 5]

test "slices" {
  assert sum(weights) == 14
  assert sum(weights[1..3]) == 5
  assert sum(weights[3..]) == 6
  assert sum(&[]) == 0
}
```

`xs[a..b]` is the slice of the elements from `a` up to `b`, sharing the same memory. Leave out either end to go to the start or the end. A range can be assigned too: `buf[a..b] = v` fills the range with `v`, and `buf[a..b] = src` copies `src` into it, each with one bulk memory instruction.

```ents
data buf = mut [0:u8; 8]

func clear(b: []mut u8) {
  b[..] = 0
}

test "fill and copy" {
  buf[0..4] = 7
  assert buf[3] == 7 && buf[4] == 0
  buf[4..8] = "abcd"
  assert buf[5] == 'b'
  clear(buf)
  assert buf[5] == 0
}
```

## Indexes the compiler proves

Reading past the end of an array is a bug. Most languages either check every index when the program runs, or check none. Encantis checks an index when the program is compiled if it can, and makes you say what should happen when it can't.

An array's length is part of its type, `*[4]u32`, and an integer can carry a range too: a `u32#4` is a `u32` known to be below 4. The compiler works these ranges out for you. `i % 4` is a `u32#4`, a `u8` is below 256, a `for i in 4` counts with a `u32#4`, and after `if i < 4` the `i` inside is known to be below 4. An index with such a range needs no check, and gets none.

```ents
data palette = [0x1d1b18:u32, 0x4a37a6, 0x9c6f12, 0xfbfaf6]

// i % 4 is below 4: no check
func color(i: u32) -> u32 => palette[i % 4]

// After the comparison, i is below 4: no check
func shade(i: u32) -> u32 => if i < 4 { palette[i] } else { 0 }

// A byte can't miss a table of 256: no check
func histogram(bytes: []u8, counts: *mut [256]u32) {
  for b in bytes { counts[b] += 1 }
}

test "proven indexes" {
  assert color(5) == 0x4a37a6
  assert shade(9) == 0
  data counts = mut [0:u32; 256]
  histogram("abca", counts)
  assert counts['a'] == 2
}
```

When the compiler can't prove an index is in range, like any index into a slice, whose length is only known at run time, the code says what happens when it misses. `??` gives the value to use then, and `if let` runs code only when it hits.

```ents
func at(xs: []u32, i: u32) -> u32 => xs[i] ?? 0

func first_or(xs: []u32, fallback: u32) -> u32 {
  if let x = xs[0] { return x }
  return fallback
}

test "checked indexes" {
  assert at(&[1, 2, 3], 1) == 2
  assert at(&[1, 2, 3], 7) == 0
  assert first_or(&[], 9) == 9
}
```

Leaving it out is an error, not a hidden check:

```ents
func at(xs: []u32, i: u32) -> u32 => xs[i]
```

```errors
runtime index on []u32 requires 'if let' or '??' (no optional type for u32)
```

So every index into an array or a slice is one of two kinds: proven, and free, or checked, with the fallback written where you can see it. The one exception is in the type: a many-pointer, `[*]T`, has no length, so indexing it checks nothing, like a pointer in C.

## None

A pointer that may point at nothing is an optional, `?*T`, and nothing is written `none`. Since no pointer is 0, a `?*T` is one `i32`, 0 for none, as in C, but it can't be used as a pointer until it's checked. A `*T` is accepted wherever a `?*T` is wanted, and `if let` and `??` take one apart, as they do a checked index.

```ents
type Item = (name: []u8, price: u16)

data menu = [Item("tea", 300), Item("cake", 425)]

func find(price: u16) -> ?*Item {
  for &item in menu {
    if item.price == price { return item }
  }
  return none
}

func name_of(price: u16) -> []u8 {
  if let item = find(price) { return item.name }
  return "?"
}

test "none" {
  assert find(999) == none
  assert name_of(425).len == 4
  assert (find(1) ?? &menu[0]).price == 300
}
```

`for &item in menu` gives each element's address, a `*Item`, rather than a copy of it. Reading through a `?*T` without checking it is an error, so a null pointer is never followed by accident.

## defer

`defer` runs an expression when the block it's in ends, however it ends: at its last line, by `return`, or by `break`. With several, the newest runs first. It's how Encantis gives back memory: take a mark, defer going back to it, and every way out of the function frees what it used. What's deferred is a call: `defer top = mark` is a syntax error, which is why `release` is a function.

```ents
data space = mut [0:u8; 4096]
global top: u32 = 0

func alloc(n: u32) -> [*]mut u8 {
  let p = (space as [*]mut u8) + top
  top += (n + 7) & ~7:u32    // round up to 8: ~7:u32 is the u32 mask 0xfffffff8
  return p
}

func release(mark: u32) {
  top = mark
}

func sum_to(n: u32) -> u32 {
  let mark = top
  defer release(mark)
  let a = alloc(n * 4) as [*]mut u32
  for i in n { a[i] = i }
  let s: u32 = 0
  for i in n { s += a[i] }
  return s
}

test "defer gives the memory back" {
  assert sum_to(10) == 45
  assert top == 0
}
```

That's a complete allocator: a bump of a pointer to allocate, and a `defer` to free. (It doesn't check that `space` has room, to stay short.) The library has it ready made as `stack`, along with an arena and a heap. Encantis never allocates by itself, so the only allocator in your program is the one you chose.

## What it compiles to

A pointer is an `i32` address, and a slice two `i32`s, `_ptr` and `_len`. Reading through one is a wasm `load` and writing a `store`, with the element's size and the field's offset in the instruction. An index is the address plus the index times the size. A proven index is just that; a checked one is an `i32.lt_u` against the length and an `if`, whose `else` is what `??` gives. A range assigned is one `memory.copy`, after a check, between slices, that the lengths are equal, or one `memory.fill` where every byte of the value is the same (0 on any type, `0xffffffff` on `u32`s). Any other fill, such as 1 on a `[]mut u32`, is a loop of stores the compiler writes. `data` is a data segment at its address.

```ents
data palette = [0x1d1b18:u32, 0x4a37a6, 0x9c6f12, 0xfbfaf6]

export func color(i: u32) -> u32 => palette[i % 4]

export func at(xs: []u32, i: u32) -> u32 => xs[i] ?? 0

export func bump(p: *mut u32) {
  p.* += 1
}

export func clear(b: []mut u8) {
  b[..] = 0
}

export func copy(d: []mut u8, s: []u8) {
  d[..] = s
}
```

```wat
(func $color (param $i i32) (result i32)
  (i32.load (i32.add (i32.const 8) (i32.mul (i32.rem_u (local.get $i) (i32.const 4)) (i32.const 4)))))
(func $at (param $xs_ptr i32) (param $xs_len i32) (param $i i32) (result i32)
  (local $__coal_idx_157 i32)
  (local $__coal_ptr_157 i32)
  (local $__coal_len_157 i32)
  (local.set $__coal_idx_157 (local.get $i))
  (local.get $xs_ptr) (local.get $xs_len)
  (local.set $__coal_len_157)
  (local.set $__coal_ptr_157)
  (if (result i32) (i32.lt_u (local.get $__coal_idx_157) (local.get $__coal_len_157))
    (then (i32.load (i32.add (local.get $__coal_ptr_157) (i32.mul (local.get $__coal_idx_157) (i32.const 4)))))
    (else (i32.const 0))))
(func $bump (param $p i32)
  (i32.store (local.get $p) (i32.add (i32.load (local.get $p)) (i32.const 1))))
(func $clear (param $b_ptr i32) (param $b_len i32)
  (local $__bulk_p_250 i32)
  (local $__bulk_n_250 i32)
  (local.set $__bulk_p_250 (local.get $b_ptr))
  (local.set $__bulk_n_250 (local.get $b_len))
  (memory.fill (local.get $__bulk_p_250) (i32.const 0) (local.get $__bulk_n_250)))
(func $copy (param $d_ptr i32) (param $d_len i32) (param $s_ptr i32) (param $s_len i32)
  (local $__bulk_p_306 i32)
  (local $__bulk_n_306 i32)
  (local $__tmp_0 i32)
  (local $__tmp_1 i32)
  (local.set $__bulk_p_306 (local.get $d_ptr))
  (local.set $__bulk_n_306 (local.get $d_len))
  (local.set $__tmp_0 (local.get $s_ptr)) (local.set $__tmp_1 (local.get $s_len))
  (if (i32.eqz (i32.eq (local.get $__bulk_n_306) (local.get $__tmp_1))) (then (unreachable)))
  (memory.copy (local.get $__bulk_p_306) (local.get $__tmp_0) (local.get $__bulk_n_306)))
(data (i32.const 8) "\18\1b\1d\00\a67J\00\12o\9c\00\f6\fa\fb")
```

The data segment leaves out the last byte, a zero, as fresh memory is zero already. Because `bump`, `at`, `clear` and `copy` are exported and take pointers, each also gets an `%entry` function that checks, once, that what the host gave is in memory ([more](wasm.md#the-module)).

Each row's cost is one of four kinds: **free**, nothing beyond what the same thing written by hand in wasm needs; **one**, one instruction; **several**, a short fixed sequence; **check**, a test at run time that gives none or traps. [Wasm in two minutes](wasm.md#wasm-in-two-minutes) is enough to read the WAT.

| Write | It compiles to | Cost |
|---|---|---|
| `data primes = [2:u32, 3, 5]` | `(data (i32.const 8) "...")`, and `primes` is the constant 8 | free |
| `p.*`, `p.* = v` | `i32.load`, `i32.store` (`load8_u`, `f64.load`, ... by type) ([more](wasm.md#loads-and-stores)) | one |
| `p.y` through a `*Point` | a load with `offset=4`: the field's offset is in the instruction | one |
| `palette[i % 4]`, `counts[b]` with `b: u8` | the address arithmetic and a load: the range proves the index ([more](wasm.md#indexes-proven-or-checked)) | one |
| `xs[i] ?? 0`, `if let x = xs[i]` | an `i32.lt_u` against the length and an `if` | check |
| `xs[a..b]` | the pointer plus `a`, and `b - a`, after checking `a <= b <= len` ([more](wasm.md#ranges)) | check |
| `xs[..]`, and `p[..n]` of a `*[N]T` with `n: u32#(N+1)` | the address and the length as they are, no check | free |
| `xs[..n]` on a slice | a `?[]T`, checked: even after `if n <= xs.len` | check |
| `b[..] = 0` | `memory.fill` ([more](wasm.md#copying-and-filling)) | one |
| `w[..] = 1` on a `[]mut u32` | a store loop: the bytes of 1 aren't all the same | several |
| `d[..] = s` | a check that the lengths are equal, then `memory.copy` | check |
| `for &item in menu` | a pointer that steps by the element's size, no copy | several |
| `?*T` | the same `i32`, 0 for none: `if let` is an `if` on it | free |
| `defer release(mark)` | the call copied before each way out of the block ([more](wasm.md#defer)) | free |

Next: [structs, tuples and enums](structs.md).

<!-- spec:end -->
