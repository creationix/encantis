---
kind: Comparison
date: 27 December 2026
description: Blood and Encantis both compile to WebAssembly, and neither has a garbage collector. What each language is for, how Blood checks ownership without lifetimes, where Encantis's memory safety stands, what it can learn, and when to choose which.
image: /site/share.png
---
# Encantis and Blood

[Blood](https://blood-lang.org/) is a systems language from Anomaly, the company behind OpenCode. Kit Langton opened its repository on the 12th of December 2026 and published it on the 22nd. The compiler is written in Blood, compiles through LLVM, and targets native code and WebAssembly. It has no garbage collector, and it checks ownership without asking for a lifetime. Its standard library is written in Blood too, and the repository is about 3.6 million lines. The current release, as of the 27th of December, is 0.0.25.

Blood is MIT licensed, early pre-alpha, and says so. Its ownership checker still accepts some unsafe programs, and its cryptography and TLS are unaudited.

Encantis also compiles to WebAssembly, also has no garbage collector, and also keeps a function declared inside another from escaping it. Those shared facts are why the two get compared. They are different languages, and one does not replace the other.

The short answer: choose Blood to write a program, and Encantis to write a module. Blood is a general-purpose language, with WebAssembly as one of its targets. Encantis is a better wasm: the module you would have written by hand, with types, slices and proofs the compiler can see.

We read Blood's rules and built the same functions with both compilers, using Blood 0.0.25 and Encantis 0.9.1. Both are young and changing quickly, so expect the details to age.

## One goal, two answers

A wasm module is a small machine. It has functions, a few kinds of number, one linear memory, and imports and exports that connect it to a host. Encantis is built from that machine up. Each type is a few wasm values. Each operator is the instruction its types pick. A struct in a variable is its fields, in registers. A slice is an address and a length. What a line costs is plain from the line, and `encantis compile` prints the WebAssembly text.

Blood asks a different question: how do you write a whole program, with strings, vectors, files and tasks, and have the compiler refuse a use after free? Its answer is ownership, in Rust's sense, without `'a`. A value has one owner. A view borrows. A call says whether it reads, writes or takes the value. The checker works out where each borrow came from.

| | Encantis | Blood |
|---|---|---|
| Aim | The wasm module you would write by hand | A fast language for building anything |
| Output | WebAssembly, as WebAssembly text or a binary, and a C library made from the module | Native code and WebAssembly, through LLVM |
| Toolchain | One self-contained `encantis` binary, with binaryen built in | Clang, and `wasm-ld` for a WebAssembly build |
| Runtime | None. No allocator, no collector, no start-up code the source did not ask for | Allocation and frees from the language, and on WebAssembly an exported `blood_alloc` and `blood_free` |
| Values | Copies in registers. A struct is its fields | Owners, borrows and moves. A `str` or a `Vec` is freed by its owner |
| A string | A slice: an address and a length, 8 bytes, over bytes in memory | 24 bytes: a pointer, a length and a capacity, with up to 23 bytes held inside |
| Types | Structural, with compile-time parameters and no traits | Nominal, in packages, with traits and `@derive` |
| Memory | The program puts bytes in linear memory: `data`, or a library allocator | A heap the language manages, and arenas |
| Safety the compiler adds | Read-only pointers, proven or handled indexes, ranges, brands, host checks | Ownership, loans, linear resources, and `unsafe` kept out of downloaded packages |
| Integer overflow | Wraps, as wasm's `i32.add` does | Traps, unless the function asks to wrap |
| Preconditions | Ranged types such as `u32#16`, checked when the program is compiled | `requires` and `ensures`, checked while the program runs |
| Effects | None. A module's world is what it imports | A function lists the services it needs and the errors it raises |
| Concurrency | None in the language. A module runs on one thread | Structured tasks. A WebAssembly build runs on one thread |
| Tests | Inline `test` blocks, with written inputs, and junk in freed memory during a test | Inline tests, generated inputs that shrink, and a model checker |
| Checking speed | One binary checks, tests and builds, and a release build is the same bytes on every machine | Incremental: a one-line change in its own compiler checks in about 0.2 seconds, and a test that can't have changed is skipped |
| Libraries | Small, in the repository: text, a bump stack, containers | Batteries: UI, HTTP, SQL, TLS and many more |
| Status | Pre-1.0, Encantis 0.9.1 | Early pre-alpha, Blood 0.0.25 |

The memory row is the divide. Blood's answer to "who frees this?" is an owner. Encantis's answer is that the language frees nothing: a program reserves memory with `data`, or takes it from a stack that a function marks and returns to. That is a weaker promise than Blood's, and a much cheaper one.

People are already writing applications in Blood. [BLOOM](https://github.com/R44VC0RP/bloom) is Doom's shareware episode rewritten in one Blood file, as a WebAssembly engine of about 34 KB that plays inside a post on X. Those programs want a language with a heap, a library and a checker that tracks owners. A wasm core wants something else.

## The same function, written in both

Here is the greatest common divisor in Blood:

```blood
@export("f")
pub fn f(a: u32, b: u32) -> u32 {
    let x = a
    let y = b
    while y != 0 {
        let t = x % y
        x = y
        y = t
    }
    x
}
```

And in Encantis:

<!-- spec:begin compile -->

```ents
export "f" func gcd(a: u32, b: u32) -> u32 {
  while b != 0 { (a, b) = (b, a % b) }
  return a
}

test "gcd" {
  assert gcd(12, 18) == 6
  assert gcd(7, 0) == 7
}
```

<!-- spec:end -->

The loop that comes out is the same shape: a test, a remainder and a branch. What differs is what comes with the module.

| | Encantis, `--release` | Blood, `--opt z` |
|---|--:|--:|
| Module size | 55 bytes | 2,143 bytes |
| Imports | none | none |
| Exports | `f` | `memory`, `f`, `__wasm_call_ctors`, `blood_alloc`, `blood_free`, `__blood_last_trap_ptr` |

The Encantis module is the function. The Blood module is a program's foundation with the function in it: memory, a constructor call, an allocator and a place to record a trap. (Our Blood module also contains a second function we had written beside `gcd`, since a Blood package builds as one module, which is why both of its builds here are the same file.) Blood's [issue 8621](https://github.com/anomalyco/blood/issues/8621) reports that a module with one scalar export still keeps the allocator and the trap record: 1,855 bytes, and 86 without them.

Two kilobytes is nothing in an application. Blood's own [benchmark](https://github.com/anomalyco/blood/blob/dev/bench/wasm/README.md#size) of six real workloads comes out 25% to 27% smaller than the matching Rust build after gzip, and we have no reason to doubt it. That compares Blood with Rust, on those six programs. Size matters when the module *is* the loop and you want to read all of it. [Lantern](../examples/browser/), a complete game, is a release module of 6,810 bytes, 3.3 KB gzipped. The [SHA-256](../examples/crypto/sha256/) example is 1,174 bytes, 921 gzipped. [Monkey Fist](monkey-fist)'s level generator is 32.5 KB compressed, one module for every browser.

## What a line becomes

A missed index in Encantis is written in the source, and the wasm is the compare you would have written:

<!-- spec:begin compile -->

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

<!-- spec:end -->

The host sees two `i32` parameters for the slice, the address and the length, and one `i32` for the index. An export also checks that the slice lies in memory before the body runs. [Encantis and wasm](../learn/wasm.md) maps every construct that way. A proven index, `s[i]` after `i < s.len`, or a `u32#4` into a table of four, is the load alone.

<!-- spec:begin compile -->

```ents
// A u8 is below 256, so no check is needed.
func count(bytes: []u8, seen: *mut [256]u32) {
  for b in bytes { seen[b] += 1 }
}

// Nothing is known of i, so say what a miss gives.
func get(xs: []u32, i: u32) -> u32 => xs[i] ?? 0

test "get" {
  assert get(&[4, 5], 1) == 5
  assert get(&[4, 5], 9) == 0
}
```

<!-- spec:end -->

A `Point` is the same idea for a struct. Two `f32`s stay two `f32`s: passed as two parameters, returned as two results, never written to memory unless the program takes an address.

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

export func midpoint(a: Point, b: Point) -> Point =>
  Point((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
```

<!-- spec:end -->

In Encantis the function's type says whether a call may write, and the call has nothing to add. In Blood the call site says it:

```blood
fn bump(mut n: u64) { n += 1 }

bump(mut count)
```

<!-- spec:begin compile -->

```ents
func bump(p: *mut u32) { p.* += 1 }

// A function may also lend what it was given, as Blood's view str does.
func longer(x: []u8, y: []u8) -> []u8 => if x.len >= y.len { x } else { y }

data count = mut [0:u32]

test "the type says what a call may change" {
  bump(&count[0])
  assert count[0] == 1
  assert longer("sun", "orbit").len == 5
}
```

<!-- spec:end -->

Blood writes the longer-slice function as a borrow of text somebody owns:

```blood
fn longer(x: str, y: str) -> view str {
    if x.len() >= y.len() { x } else { y }
}
```

That function is talking about owned text, a borrow of that text, and a result that must not outlive its source. Encantis has no owned text. A string is bytes in memory, and a `[]u8` is their address and length. How long those bytes live is whatever the program, or its allocator, decided.

What Encantis does not have are Blood's other rules. A value read before a call keeps no claim on the bytes it was read from, so a second `*mut u32` to the same bytes may still write. And nothing is moved: an Encantis value is a copy of a few wasm values, and there is no owner for it to leave.

## The same function, for the host

Blood shows `longer` on its home page, so we let Blood judge the contest: `longer("Blood", "Encantis")` returns a view of the longer string, and Encantis wins by three bytes. Encantis can export the function as it is, for a page or any other host to call:

<!-- spec:begin compile -->

```ents
export memory

export func longer(a: []u8, b: []u8) -> []u8 =>
  if a.len >= b.len { a } else { b }
```

<!-- spec:end -->

A slice is two numbers, an address and a length, and WebAssembly can return two numbers. So the host gets the pair, and the module in a release build is 134 bytes, checks that both slices lie in memory included. With `Blood` at byte 16 and `Encantis` at byte 21 of the module's memory, the whole exchange with JavaScript is:

```js
const { memory, longer } = instance.exports
const [ptr, len] = longer(16, 5, 21, 8)        // [21, 8]
const winner = new Uint8Array(memory.buffer, ptr, len)
```

Blood keeps one calling convention for every target it has, native and WebAssembly, and that convention is C's. In version 0.0.25 an exported Blood function can take a slice, but it can't return one. Its [FFI guide](https://github.com/anomalyco/blood/blob/v0.0.25/docs/guide/ffi.md) says to return a pointer with a place to write the length, or to pack both numbers into a `u64`. Encantis gives the wasm call its own shape: four `i32` parameters in, two `i32` results out.

The returned pair is the address of the second argument's own bytes, not a copy, and that is where the host gets the same freedom to go wrong. Writing through `winner` changes what the argument holds, with no further call to `longer`:

```js
winner.set(new TextEncoder().encode("COBOL-85"))
new TextDecoder().decode(winner)              // "COBOL-85"
```

COBOL has just won a contest it didn't enter. Neither language stops this. Blood's rule is that the caller can't change `a` or `b` while it uses the result, but no compiler controls what a host writes into memory the module has exported. The same aliasing is there inside Encantis too: a returned slice is an address and a length, and a later write changes what it shows.

If a language targets both native code and wasm, the second number of a slice has to go somewhere: the C convention everywhere, or a wasm call that returns both.

## How Blood borrows without lifetimes

Rust makes you name a lifetime when a reference has to outlive the function that borrowed it: `fn longest<'a>(x: &'a str, y: &'a str) -> &'a str`. Blood never writes one. Its [ownership rules](https://github.com/anomalyco/blood/blob/v0.0.25/docs/features/ownership-spec.md) are sixteen, and the mechanism under them is this.

**Each function gets a summary.** For each function, the checker works out which places its result can point into, and which places it can change. Callers are checked against that summary, so an edit to a body can make a caller fail. Functions that call each other are solved together, repeating until the summaries stop changing. No lifetime is written, because none needs a name.

**The call says what it does to a value.** A plain argument is lent for reading, `f(mut x)` lends it for writing, and `f(move x)` hands it over, after which `x` is gone until it is assigned again. There is no hidden reference count on an ordinary buffer. A copy is written `.clone()`.

**Every view remembers where it came from.** Blood calls a read-only borrow a *view*, and a slice of a string or a vector is one. A view's *origins* are the places it may point into: a local, or a path into one, such as `g.name`. The checker infers them, and a signature can also name them, `-> view str from { a, b }`. A loan lasts until the last line that uses the view.

**A live view locks its place, not the places beside it.** While a view is live, the place it came from can't be written through, while a sibling field still can be (the error is `live_view`). That is finer than Rust, which borrows a whole value. This is accepted, because `advance` changes only the score:

```blood
pub struct Game { name: str, score: u64 }
pub fn advance(mut g: Game) { g.score += 1 }

pub fn play(mut g: Game) -> u64 {
    let n = g.name       // a view of the name
    advance(mut g)       // changes only the score
    n.len()
}
```

Call a function that writes `g.name` there instead, and Blood refuses it: `live_view: cannot mutate or move g while view n borrows it`. Rust refuses both.

**A returned view stays tied to its source.** A function can return a slice of a string it was given, and its result says so in its type. The view carries its sources' origins back to the caller, which must keep the lender alive while the result is used. A slice such as `s[0..1]` still locks `s` in the caller, and a function that wants to return text the caller may keep writes `s[0..1].clone()`. A view of a *local* can't be returned at all (`view_escapes`), and a slice allocated inside an arena block is confined to that block (`region_escape_return`).

**Views can be held, within limits.** A local, a `view T` field or a `Vec<view T>` can hold a view, and each keeps the lender alive for as long as it does. A capturing closure can be passed straight to a call. Keeping one is still unfinished.

So Blood has no lifetime syntax because it never needs to *name* a lifetime. Within a function, origins are tracked as an analysis over places, not written as types. Across a call, one rule stands in for a lifetime parameter: a view that comes back comes from an argument, and belongs to the caller's own value. What Rust would let you express with a named lifetime, such as a struct that holds a borrow for longer than the function that made it, Blood either confines to a scope or refuses. The price is two words, `mut` and `move`, at call sites.

Alongside borrowing, Blood has **linear types** for things that must be released exactly once: a file descriptor, a task, a shared handle. A `defer` that releases one counts on every structured way out, including a failure. A trap skips it.

```blood
fn write_line(path: str, line: str) -> () needs { std.sys.Fs } fails { std.sys.IoError } {
    let fd: std.os.Fd = std.sys.Fs.open(path, std.sys.OpenHow.Truncate)?
    defer std.sys.Fs.close_quiet(move fd)
    std.sys.Fs.write_all(fd, line)?
}
```

Encantis leaves its unsafe holes in the open, as described below. Blood instead says which *code* may be unsafe: low-level operations need `std.Unsafe`, which only the standard library, the compiler and a local package that declares `ffi` can use. A package you download can't, so it can't make or follow a raw pointer.

Blood's heap also has no hidden sharing. Its guide calls the design *zero-RC*: a `Vec` is one buffer that its owner frees, and `.clone()` copies it. The things that are shared between tasks, such as `Shared`, `Channel` and `Sink`, use atomics, and a recursive value owns its cells alone and is copied in full by `.clone()`.

The checker is a large piece of the compiler: places, loans, liveness, origin flow and a summary for every function. Blood's security policy says it still accepts some unsafe programs. Open [issue 977](https://github.com/anomalyco/blood/issues/977) reports a returned view refused even when its signature names its origins. The idea is clear. The implementation is not a finished proof.

## What else Blood has

Three more of Blood's features aren't about memory, and each is built into the compiler.

**A function names what it needs.** Beside its parameters, a function lists the services it uses, such as files or the clock, and the errors it can raise. A test supplies its own services, so this one writes to a file that exists only in memory:

```blood
fn save_note(path: str, body: [u8]) -> u64
    needs { std.sys.Fs, std.sys.Clock } fails { std.sys.IoError } {
    let ts = std.sys.Clock.now()
    std.sys.Fs.write_atomic(path, body)?
    ts
}

test "save a note" {
    provide { std.sys.MemFs, std.sys.Clock.Fixed } {
        assert save_note("/a.txt", b"hi")? == 0
    }
}
```

The `?` passes a failure up to the caller, and the compiler resolves each service call to the layer the test provided.

**A type can carry a condition.** `type Month = u8 where self >= 1 && self <= 12` is a number from 1 to 12. A literal outside the range does not compile. Over an unsigned base, the checker proves the condition for a value that an `if` has already guarded, and `Month.check(n)` validates a value while the program runs, giving a value or none. Blood also has `requires` and `ensures` on functions. They are checked while the program runs, and are not proofs.

**A test can search for its own worst case.** A test can take a seed and a generator, and when an input fails, Blood shrinks it to the smallest input that still fails and gives a token to replay it. A separate package, `verify`, checks every reachable state of a finite model, and when a condition fails it prints the shortest sequence of actions that breaks it.

## Where Encantis stands

Encantis makes a different set of promises, and it's worth stating both lists plainly.

**What a module already refuses, or checks, in any build:**

- A read or a write past the end of linear memory traps. That is the floor under everything else.
- Address 0 is null. No plain pointer the compiler places is 0, and a pointer that may be absent is a `?*T`, which has to be tested before it is followed.
- An index the compiler can prove is a plain load. One it cannot prove is a compile error unless the program says what happens then: `s[i] ?? 0` gives a fallback and `if let p = &s[i]` branches. There is no form that silently checks at run time, and a write always needs a proof or a checked address. The proofs are ordinary comparisons: `for k in s.len`, `assert i < s.len`, or a ranged type such as `u32#4` for one of four. Blood's `xs[i]` is checked when the program runs unless the compiler can prove it, and a miss traps.
- A pointer or slice from the host is checked where it comes in. With `--check-host`, so is every other value.
- A pointer is read-only unless it says `mut`. A `*T` cannot be written through, and a `*mut T` is accepted wherever a `*T` is wanted.
- A variable has no address. `&x` of a local is an error, so nothing can write into a function's own registers.

**What a module can still get wrong:**

- Read memory that a scope has freed. This is the gap Blood's checker closes. Freed memory keeps its contents until something else is put there, so the mistake often passes a test.
- Write through two names for the same memory. A `*mut T` can be aliased. Blood would refuse a second writer.
- Step outside the checks on purpose. A many-pointer `[*]T` checks no index, and an integer becomes an address with `as`. Hand-written WAT can do both, and a language that can't isn't a better wasm.
- Reach an address no rule checked: a cast of an integer that is 0 when it runs, many-pointer arithmetic that walks back to 0, the `.ptr` of an empty slice, a global pointer read before anything has set it, or a pointer in a global imported from the host, which is trusted rather than checked.

<!-- spec:begin compile -->

Here is the first gap, with a bump stack small enough to read in full:

```ents
data space = mut [0:u8; 4096]
global top: u32 = 0

func alloc(n: u32) -> [*]mut u8 {
  let p = (space as [*]mut u8) + top
  top += (n + 7) & ~7:u32    // rounded up to 8
  return p
}

func release(mark: u32) { top = mark }

// A slice of memory the deferred release has already freed.
func doubled(xs: []u32) -> []u32 {
  let mark = top
  defer release(mark)
  let out = alloc(xs.len * 4) as [*]mut u32
  for i in xs.len { out[i] = xs[i] * 2 }
  return (out, xs.len)
}

test "freed memory still holds its values" {
  data nums = [1:u32, 2, 3]
  let d = doubled(nums)
  assert top == 0                      // the stack gave it all back
  assert (d[0] ?? 0) == 2              // and the slice still reads
}
```

<!-- spec:end -->

The test passes, and this site runs it on every change. It passes, which is the problem. Nothing has used the freed bytes yet, so they still hold what was written to them. A later allocation overwrites them, in a test or in a browser, far from the function that made the mistake.

The same function on the library stack shows what a test can and can't do. `encantis check` accepts this:

```ents
// beside lib/
import "../lib/stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
  "alloc_n" func alloc_n(comptime T: type, n: u32) -> []mut T
  "checks_on" func checks_on() -> u32
  "all_freed" func all_freed(start: u32)
)

func twos(n: u32) -> []u32 {
  let scope = mark()
  defer reset(scope)
  let xs = alloc_n(u32, n)
  xs[..] = 2
  return xs                  // freed by the defer
}
```

A plain test of `twos(3)` passes. The same test with `let start = checks_on()` at its top fails, because `checks_on()` makes freed and unwritten memory read as junk, so the `assert` notices. `checks_on()` and `all_freed(start)` catch a great deal, and they cost a release build nothing, since only tests turn them on. What they can't catch is a path no test runs. A later allocation reuses the bytes and overwrites the junk, and the stale slice then reads the new allocation's data.

A vector shows the hole from the other side. Grown while a later mark is open, it can move, or extend, into memory that `reset` then frees. A check that only asked whether the mark was given back would miss it.

Blood refuses the same return, even when the allocation is in a helper:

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

Nothing in `twos` says how long its result lives. The compiler works that out.

We then gave Blood's checker six small mistakes, and it refused each one:

| Mistake | Blood | Encantis |
|---|---|---|
| Return memory from a scope that ends | Refused, `region_escape_return` | Accepted. A test with checks on finds it |
| The same, allocated in a helper | Refused | The same |
| Return a view of a local | Refused, `view_escapes` | No such thing: a local has no address to return |
| Grow a vector while a view of its text is in use | Refused, `live_view` | Not checked |
| Change a field while a view of another field of the same value is in use | Refused, `live_view`; writing the sibling field is allowed | Allowed: pointers may alias |
| Forget to release a linear value on one path | Refused, `linear_not_consumed` | A forgotten `reset` is found by `all_freed` in a test |

A static answer was designed for Encantis in December: a *linear* value for a mark, which must be given back exactly once on every path, so a forgotten `reset` is a compile error. It's decided and deferred to the compiler now being written in Rust, and it would catch a mark left open, but not the slice `twos` returns, whose mark was released exactly once.

The design notes have already weighed how far to go past that, from the cheapest to the dearest: poisoning freed memory in tests only; a local report of a use after a reset; a region in every allocating function's signature; or the full region system, which is Rust's lifetimes for one allocator. The owner drew the line at the last of these as overkill. Monkey Fist, the largest program written in Encantis, takes 111 marks and releases every one of them, 96 of them with a `defer`, and its rule is to reserve what must outlive a scope before taking its mark. What the notes leave open is the local report.

## Why Encantis doesn't do the same

Ownership works by limiting who may point at what. A hand-written module points where the program says: two writable slices that overlap, a pointer kept into an array while the array changes, one block of memory that is bytes to one function and words to the next. That is the code Encantis is for.

The same goes for two of Blood's other defaults. Trapping on overflow is a good choice for an application, and it puts a test after every `+` that can't be proven safe. Wasm's own `i32.add` wraps. [Issue 468](https://github.com/creationix/encantis/issues/468) asks whether a checked Encantis build should trap; the release build wraps. A built-in allocator is convenient, and a module that never allocates shouldn't carry one. A game may want its own.

So Encantis checks what it can without taking any of that away, and asks the program to place memory itself, to say `mut` when it writes, and to handle a missed index with `??` or `if let`. That is the same work WAT asks, with types and proofs on top.

There are escape hatches. A `[*]T` is never checked, and a number can be cast to a pointer. A mistake there can corrupt the module's own memory, though the WebAssembly sandbox still protects the host. If that worries you more than size does, that is a reason to choose Blood.

## What Encantis can learn

The test for an idea from Blood is Encantis's own: it costs a release build nothing, it needs no new syntax or a kind the language already has, and it is a proof that removes a check rather than a check that's added. Three questions came out of the comparison. None is decided. Each is filed.

**1. Refuse returning memory that the function's own scope frees.** [Issue 792](https://github.com/creationix/encantis/issues/792). This is the part of Blood's design that isn't about ownership at all: origins can be followed through a function body as a fact about places, with no lifetime in any signature. Encantis already has a pass that proves an index by remembering facts such as `i < s.len` until one of the two is assigned again. The same pass can remember a second kind of fact: a pointer or slice made after a `mark()` was born in that scope. With that, two mistakes become certain instead of lucky. A `return` of storage from a scope that the function's own `defer reset(scope)` frees is refused every time, as in `doubled` above. So is a use after a `reset`. Neither changes a byte of the output, and neither asks a signature to change.

Two things are open. The compiler has to learn what allocates and what frees, and it should not know the library by name: either the allocator's signatures say so, or allocation becomes a builtin of the language, which is already the plan for the Rust compiler. And it must not refuse code that is right. A pointer stored through another pointer, or used after a `reset` in the middle of a function, would still need a test. Any number of pointers could still share the same memory, so none of Blood's borrowing rules would come with this.

Encantis already writes the same scope in two lines, `let scope = mark()` and `defer reset(scope)`, where Blood writes an arena as a block, `provide { std.mem.Arena } { ... }`, and confines what's allocated inside it to the block. Those two lines can become a region the compiler understands, with nothing new to write, once the compiler knows which calls allocate and which free. A block of its own can wait until real code asks for it.

This matters most in a real program. Monkey Fist, a puzzle game, runs a solver when a player asks for a hint. The solver takes many wrong turns before it finds an answer, so it writes the answer into a buffer set aside for it and gives back all its scratch memory in one reset. A function that handed back a slice of that scratch would do exactly what `doubled` does, and its test would pass until something else allocated there. A count of Monkey Fist found 65 scopes outside its tests freed with a `defer`, at least 16 of them in functions that return a pointer or a slice, which is where such a rule would be tried first, as a warning. The browser runs that program's WebAssembly, and its native apps run C translated from the same module, so one module has to be right for both.

**2. Let a function say what the caller must prove.** [Issue 793](https://github.com/creationix/encantis/issues/793). Today a helper checks again what its caller already knows:

<!-- spec:begin compile -->

```ents
func get_checked(xs: []u32, i: u32) -> u32 {
  assert i < xs.len           // the loop below has proven it
  return xs[i]
}

func total(xs: []u32) -> (sum: u32) {
  sum = 0
  for i in xs.len { sum += get_checked(xs, i) }
}

test "total" {
  assert total(&[4, 5, 6]) == 15
}
```

<!-- spec:end -->

In an exported release module that sums a slice through that helper, the module is 234 bytes, and the `assert` is part of it. Blood has `requires` and checks it while the program runs. The loop that calls the helper has already proven `i < xs.len`, so Encantis could prove the same condition at the call, and the helper could write `xs[i]` with nothing left to check. A syntax like `requires i < xs.len` does not exist yet.

**3. Let a test take parameters.** [Issue 794](https://github.com/creationix/encantis/issues/794). Blood's tests can take generated values and shrink the ones that fail. Encantis's types already say which values a parameter can have. A `u32#1000` could be tried whole, which is a thousand values and a proof, not a sample. A `u32` could get a sample that always includes both ends of its range. The test build is the only place this would run, so no module would change by a byte.

Three smaller ideas don't need a question filed.

**Linear marks.** Blood's linear file descriptors, released by a `defer` on every exit, are the same shape as the marks Encantis designed in December, and seeing them work in Blood makes us more confident in that design. Encantis's version is the smaller one: `linear` is a qualifier on any type, as `mut` is, and needs no nominal type, no privacy rules and no package to belong to. Blood's linear types are sealed to the package that declares them, with rules about which realms may construct them, and that complexity is what nominal linearity costs.

**A checked way into a range.** Encantis's `u32#12` is proven, and nothing tests it while the program runs, which goes further than Blood's condition where it reaches. What it lacks is Blood's other half: a value from outside that may be wrong, made safe by one check at the door. The cast into a ranged type, `x as u32#N`, is not checked, and a proof has to be built from comparisons by hand. A checked way in, which gives a ranged value or none, is a question worth reopening.

**A count of the places a module doesn't check.** Blood keeps `unsafe` out of downloaded packages and warns on each `dbg` left in a release build. Encantis keeps the many-pointer and the cast from an integer, because hand-written WAT has them. It could report them: one line per unchecked index and integer-to-pointer cast, in the way `--functions` already reports the bytes of each function. A module with none is a fact worth knowing, and one that gained a place in a change is worth a second look.

## Why Encantis still exists

Blood makes the safe choice the easy one for a program with a heap. Encantis exists for the program that never wanted a heap. Its reasons are three.

**Its unit of cost is the instruction.** An Encantis type is a few wasm values and an operator is the instruction its types pick, so a line can be read as the instructions it becomes. `s: []u8` is two `i32` parameters, `p.y` is a load at an offset, and `break when c` is a `br_if`. A language with owners, drops and borrow rules can't promise that, because what a line costs then depends on what it owns. The same goes for a call: an exported function gives a host a slice as the two numbers it is, where a language with one calling convention for every target has to choose between a packed number and an extra place to write to.

**Nothing is in a module that it didn't ask for.** A module that uses no memory has none, and a module with no allocator in it never allocates: there is no runtime and no start-up code. The games in its examples are a few kilobytes, compressed, and the same source gives the same bytes on every machine, which a build can check with `--expect`.

**It is small enough to know whole.** Its reference states every rule and every construct's cost, its grammar is a document of its own, and a reader who knows WebAssembly can predict what the compiler will emit. Encantis aims to replace the WebAssembly text you would otherwise write by hand, and a language that hides the machine behind an ownership model wouldn't be that.

A host that calls an export sees the wasm types the source named: a slice as two `i32`s, a `Point` as two `f32`s. `encantis lib` translates the same module to C for a native app.

The two languages can sit in one product. A page can load a module of each. A host in JavaScript, Dart or native code can call an Encantis module. The boundary is the wasm boundary either language already has.

## What Encantis keeps, on purpose

Exclusive borrows would refuse the aliasing that a game's state is made of. Moves and `.clone()` would make every value's copy a decision, where an Encantis value is plain wasm values that copy because nothing else can happen to them. Owners that free would need a heap and a drop, where a bump stack and a `defer` are two lines. Checked arithmetic would add an instruction to every sum that wasm wraps for free. Effects in signatures are the right answer to a question a wasm module doesn't have, since its host is its environment and a test is a host of its own.

Each of these is a good answer for Blood. Encantis leaves them because its test is the one everything in it passed: would you have written this module by hand?

## When to choose which

**Choose Blood** for a program that would otherwise be Rust: a server, a command-line tool, a native app or a library with a user interface. Choose it when you want strings, JSON, HTTP or a database without writing them, when a test should swap the clock or the file system, or when the compiler has to keep track of who owns what. Choose it, too, to watch where systems languages are going: its combination of ownership without lifetimes, effects and built-in verification is the most complete attempt at it so far. For now, take its own warning: it is pre-alpha, and not for production.

**Choose Encantis** when the thing you care about is the WebAssembly module, or the C library made from it:

- A game's inner loop, a hash, a cipher, a parser or a compressor: code where every load and every branch should be accountable.
- A module that a browser, a WASI host or a native app will call, with a small download and no runtime to initialize.
- Work you would otherwise do in WAT, or in C compiled to wasm, and then inspect.
- A program whose types should say what the wasm is: `[]u16` rather than an address and a count you keep in step by hand.
- Shared memory with JavaScript, where you care where each byte is.
- A codebase you want to read as wasm. `encantis compile` is the text, and a source map lets Chrome step through the `.ents` source.

Encantis is pre-1.0 too, and still changes between releases.

A short way to put it: if you would otherwise write Rust and wish the ownership were quieter, look at Blood. If you would otherwise write WebAssembly text, or C aimed at the browser, Encantis is for that code. Both are young, both are changing, and neither is a reason to give up the other.

## How we measured

The modules were built on the 27th of December 2026 with Encantis 0.9.1 (`encantis wasm <file> --release`) and Blood 0.0.25 (`blood build --target wasm32 --emit cdylib --opt z`). Encantis's were built on macOS and Blood's on Linux. We read each module's exports with `wasm-objdump`, and ran the exported `longer` in JavaScript's engine to confirm it returns `[21, 8]`. The six mistakes were small programs written for this page and given to `blood check`, not a survey of real ones. We didn't measure speed.

## Where to go next

- [Learn Encantis](../learn/): the language, chapter by chapter, each construct with the wasm it becomes.
- [The reference](../docs/encantis.md): every rule, including [the memory model](../docs/encantis.md#9-memory-model).
- [Blood](https://blood-lang.org/): the language site, and [its ownership rules](https://github.com/anomalyco/blood/blob/v0.0.25/docs/features/ownership-spec.md).
- The questions this comparison filed: [returning freed memory](https://github.com/creationix/encantis/issues/792), [a precondition the caller proves](https://github.com/creationix/encantis/issues/793) and [tests with parameters](https://github.com/creationix/encantis/issues/794).
