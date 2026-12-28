---
kind: Comparison
date: 27 December 2026
description: How Blood checks ownership without lifetimes, which mistakes each compiler catches, what the modules weigh, and what Encantis could learn.
image: /site/share.png
---
# Blood and Encantis: the details

This is the reference behind [Blood vs. Encantis, judged by Blood](blood.md). It compares Blood 0.0.25 with Encantis 0.9.1, as they were on 27 December 2026. Both change quickly.

<!-- spec:begin compile -->

## What each one catches

This function has a bug. It allocates an array in a scope, frees the scope, and returns the array:

```ents
// beside lib/
import "./lib/stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
  "alloc_n" func alloc_n(comptime T: type, n: u32) -> []mut T
)

func twos(n: u32) -> []u32 {
  let scope = mark()
  defer reset(scope)
  let xs = alloc_n(u32, n)
  xs[..] = 2
  return xs                  // freed by the defer
}
```

Encantis accepts it. A simple test of it even passes, because freed memory keeps its contents until something else is put there.

Blood refuses the same mistake, even with the allocation in a helper:

```blood
fn twos(n: u64) -> [u32] needs { std.mem.Arena } {
    std.slice.new(n, 2)
}

pub fn f(n: u64) -> u64 {
    let xs = provide { std.mem.Arena } { twos(n) }
    xs.len()
}
```

```text
region_escape_return: a slice or view leaves the `Arena` block that supplies it
```

Six small programs, each with one mistake, went through both compilers:

| Mistake | Blood | Encantis |
|---|---|---|
| Return memory from a scope that ends | Refused | Accepted, found by a test with checks on |
| The same, allocated in a helper | Refused | The same |
| Keep it in a struct that outlives the scope | Refused | Not checked |
| Grow a vector while a view of it is in use | Refused | Not checked |
| Change a field while a view of it is in use | Refused | Allowed: pointers may alias |
| Forget to release something on one path | Refused | Accepted, found by a test with checks on |

"Checks on" is two lines at the top of a test, `let start = checks_on()` and `defer all_freed(start)`. They [fill freed memory with junk](../lib/README.md#stackents) and find a scope left open, but only on the paths a test runs. A release build pays nothing for them.

Blood's checker isn't finished either. Its [security policy](https://github.com/anomalyco/blood/blob/v0.0.25/.github/SECURITY.md) says it still accepts some unsafe programs.

## How Blood checks without lifetimes

A plain parameter borrows for reading, a `mut` parameter may change what it's given, and a `move` parameter takes it. The compiler works out the rest:

- **Where a view came from.** Each borrowed place is a local or a path into one, such as `g.name`. The checker [follows a view's possible sources](https://github.com/anomalyco/blood/blob/v0.0.25/compiler/own/flow.blood) through branches and copies.
- **How long it's needed.** A [backward pass](https://github.com/anomalyco/blood/blob/v0.0.25/compiler/own/live/solve.blood) finds the last use of each view. Read a view and then push to its vector, and that's fine. Push first and read the view after, and it's refused.
- **What each function does.** The compiler [records what a function reads and changes](https://github.com/anomalyco/blood/blob/v0.0.25/compiler/ir/facts.blood), and what its result may point into. Functions that call each other are [solved together](https://github.com/anomalyco/blood/blob/v0.0.25/compiler/own/sig/scc.blood) until the answers agree.

That last record is finer than a Rust signature. This is accepted, because `advance` changes only the score:

```blood
pub struct Game { name: str, score: u64 }
pub fn advance(mut g: Game) { g.score += 1 }

pub fn play(mut g: Game) -> u64 {
    let n = g.name       // a view of the name
    advance(mut g)       // changes only the score
    n.len()
}
```

Rust refuses it, since `advance` borrows all of `g`. The price is that a change to the body of `advance` can make `play` fail, with the same signature. If it writes `g.name`, the error is `` cannot mutate or move `g` while view `n` borrows it ``.

Some values are also `linear`, such as an open file, and have to be used up on every path. [The ownership rules](https://github.com/anomalyco/blood/blob/v0.0.25/docs/features/ownership-spec.md) list all sixteen.

## Why Encantis doesn't copy it

**It rules out too much.** Ownership works by limiting who may point at what. A hand-written module points wherever it likes: two writable slices that overlap, a pointer kept into an array while the array changes, one block of memory that's bytes to one function and floats to the next. That's the code Encantis is for.

**It's large.** Blood's ownership checker is about 50,000 lines without its tests. The whole Encantis compiler is about 46,000.

What Encantis checks instead is what it can see in the types and the comparisons. `*T` can't write and `*mut T` can. A pointer that may be missing is a `?*T`. An index is either proven, or you say what a miss gives:

```ents
export func byte_at(s: []u8, i: u32) -> u8 => s[i] ?? 0
```

```wat
(func $byte_at (param $s_ptr i32) (param $s_len i32) (param $i i32) (result i32)
  (if (result i32) (i32.lt_u (local.get $i) (local.get $s_len))
    (then (i32.load8_u (i32.add (local.get $s_ptr) (local.get $i))))
    (else (i32.const 0)))
)
```

After a guard has shown `i < s.len`, `s[i]` is the load alone. There are ways around all of this. A `[*]T` is never checked, and a number can be cast to a pointer. A mistake there can corrupt the module's own memory, though the WebAssembly sandbox still protects the host.

## What the modules weigh

Whole modules in bytes, each compiler building for size:

| Function | Blood | Blood, runtime exports removed | Encantis |
|---|--:|--:|--:|
| `gcd` | 1,880 | 105 | 55 |
| Sum a slice of `u32` | 2,024 | 230 | 134 |
| Count each byte value | 2,240 | 321 | 154 |
| Fill and sum a scratch array | 6,221 | 4,466 | 241 |

Read this with some care:

- A Blood module exports an allocator and a record of the last trap. For functions that need neither, that's [an open bug report](https://github.com/anomalyco/blood/issues/8621). The middle column is an estimate of the module without them, made by removing those exports and running `wasm-opt -Oz`.
- Except in `gcd`, Blood was told to wrap on overflow, as Encantis does. By default it traps.
- Blood checks each index of the byte counter's table. In Encantis the table is a `*mut [256]u32`, which a `u8` can't miss.
- The last row compares two allocators as much as two languages. Blood's arena can grow. The Encantis library stack is a fixed 256 KiB.

The commands were `blood build --target wasm32 --emit cdylib --opt z` and `encantis wasm --release`, and each pair gave the same results when run. Speed wasn't measured.

Two kilobytes is nothing in an application. Blood's own [benchmark](https://github.com/anomalyco/blood/blob/v0.0.25/bench/wasm/README.md#size) of six workloads comes out 25% to 27% smaller than Rust after compression.

## Other differences

| | Blood | Encantis |
|---|---|---|
| Made for | Applications, servers, tools, and WebAssembly | WebAssembly modules, and [C libraries](../docs/encantis.md) made from them |
| Integer overflow | Traps, unless you ask it to wrap | Wraps, as `i32.add` does |
| Allocation | Built in: `Vec`, `str`, `Map` | A library, if you import one |
| Input and output | Services listed in a function's type, which a test can replace | Functions you import from the host |
| Preconditions | `requires`, checked when the program runs | Ranged types such as `u32#16`, checked when it's compiled |
| Tests | Built in, with [generated inputs](https://github.com/anomalyco/blood/blob/v0.0.25/docs/guide/testing.md) | Built in, with written inputs |
| Threads | Yes, but not in WebAssembly | No |
| Building WebAssembly | Needs Clang and `wasm-ld` | One program, with nothing else to install |

## What Encantis could learn

The test for each idea is whether you can still write the module you would have written by hand. Where the compiler can't prove something, there has to be a plain way to write it anyway, as `??` is for an index. Values would stay copies, and pointers could still alias.

### A mark that has to be reset

This one is [already decided](../docs/design/type-system.md#59-linear-types-allocator-marks-and-how-far-toward-regions), and [comes after the rewrite in Rust](https://github.com/creationix/encantis/issues/394). It's a smaller version of Blood's `linear`: a value that can't be copied or dropped, and lives only in registers. With it, the allocator's functions would read something like this:

```text
func mark() -> linear u32
func reset(m: linear u32)
```

Forgetting a reset, or doing it twice, would be a compile error. In the module, the mark is still one `i32`. No other pointer or slice changes.

It proves that the mark was used, and says nothing about the memory. `twos` resets its mark exactly once, and so does the next example. The rest of these ideas are open questions.

### A vector that grows in the wrong scope

Reading Blood's arena rules turned up a sharper version of the `twos` bug. Here nothing is returned:

```ents
// beside lib/
import "./lib/stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
  "alloc_n" func alloc_n(comptime T: type, n: u32) -> []mut T
)
import "./lib/vec" (
  "Vec" func Vec(comptime T: type) -> type
  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)
  "push" func push(comptime T: type, v: *mut Vec(T), x: T)
)

test "a vector outlives its storage" {
  let v = vec(u32, 2)
  v.push(10)
  v.push(11)

  let scope = mark()
  v.push(12)                 // full, so it grows, inside the scope
  reset(scope)

  let other = alloc_n(u32, 8)
  other[..] = 99
  assert v.ptr[2] == 99      // the 12 is gone
}
```

`v` was made before the mark, but its new storage wasn't, so `reset` frees it. Filling freed memory with junk doesn't help once something else has been allocated there. Checking that every mark is reset doesn't either, because this one was.

A small step would be a push that fails when the vector is full, as [`FixedVec`](../lib/fixedvec.ents) already has. A function could then reserve its room before it opens a scope, and be sure that nothing grows inside.

### Returning memory that a scope frees

[Issue 792](https://github.com/creationix/encantis/issues/792) asks whether `twos` could be a compile error. It would take one fact for each pointer in a result, worked out as Blood does, and none of the borrowing rules. It wouldn't catch the vector above.

The rule could be to refuse only what is certainly wrong. In `twos`, the array is allocated after the mark, the mark is reset on the way out, and the array is returned. Where the compiler can't tell, the code would still compile, and tests with checks on would remain the way to find the mistake. Blood aims for the opposite, and refuses what it can't show to be safe.

It would also reopen a decision. When Encantis [last looked at this](../docs/design/type-system.md#59-linear-types-allocator-marks-and-how-far-toward-regions), the choice was junk in freed memory for now, and later either full regions or nothing more.

### A condition the caller proves

Blood's `requires` is checked when the program runs. Encantis already proves `i < xs.len` for an index, so [a function could ask its caller for that proof](https://github.com/creationix/encantis/issues/793) and check nothing itself.

### Tests that take parameters

Blood's tests can generate inputs and shrink the ones that fail. In Encantis a type often says what to try: [a test of a `u32#1000`](https://github.com/creationix/encantis/issues/794) could run all thousand.

<!-- spec:end -->
