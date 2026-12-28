---
kind: Comparison
date: 27 December 2026
description: Blood compiles to small WebAssembly too, and it checks ownership. What each language is for, what Blood catches that Encantis doesn't, and when to choose which.
image: /site/share.png
---
# Blood and Encantis

<!-- spec:begin compile -->

[Blood](https://blood-lang.org) is a new language from Anomaly, the makers of OpenCode. Its repository opened on 12 December, and two weeks later there's already a DOOM, an office suite and an AWS SDK written in it. It compiles to native code and to WebAssembly, needs no garbage collector, and checks ownership without making you write a lifetime.

Encantis also makes small WebAssembly modules with no garbage collector. So it's fair to ask why it should still exist.

The short answer: **choose Blood to write a program, and Encantis to write a module.** Blood is a general-purpose language, with WebAssembly as one of its targets. Encantis is a nicer way to write the WebAssembly you would have written by hand, and nothing else.

We read Blood's source and its rules, and compiled the same functions with both, using Blood 0.0.25 and Encantis 0.9.1. Both are young and changing quickly, so expect the details to age.

## The same function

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

```ents
export "f" func gcd(a: u32, b: u32) -> u32 {
  while b != 0 { (a, b) = (b, a % b) }
  return a
}

test "gcd" {
  assert gcd(12, 18) == 6
}
```

The loop that comes out is the same: a test, an `i32.rem_u` and a branch. What differs is what comes with it. These are whole modules in bytes, each compiler building for size:

| Function | Blood | Blood, runtime exports removed | Encantis |
|---|--:|--:|--:|
| `gcd` | 1,880 | 105 | 55 |
| Sum a slice of `u32` | 2,024 | 230 | 134 |
| Count each byte value | 2,240 | 321 | 154 |
| Fill and sum a scratch array | 6,221 | 4,466 | 241 |

A Blood module for JavaScript exports an allocator and a record of the last trap. For functions that need neither, that's [reported as a bug](https://github.com/anomalyco/blood/issues/8621) and still open, so the middle column is our estimate of the module without them: we removed those exports and ran `wasm-opt -Oz`. In every row but the first, Blood's functions were told to wrap on overflow, as Encantis does. The last row compares two allocators as much as two languages. Blood's arena can grow, and Encantis's library stack is a fixed 256 KiB.

Two kilobytes is nothing in an application. Blood's own [benchmark](https://github.com/anomalyco/blood/blob/dev/bench/wasm/README.md#size) of six real workloads comes out 25% to 27% smaller than Rust after compression, and we have no reason to doubt it. It matters when the module *is* the loop, and you want to read all of it.

## What Blood catches

This is where Blood is ahead. The function below has a bug. It allocates an array in a scope, frees the scope, and returns the array:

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

Blood refuses the same mistake, even with the allocation hidden in a helper:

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

### How it works

For each function, Blood's compiler writes a summary: which parts of its arguments it reads, which parts it changes, and what its result may point into, an argument or the caller's arena. Functions that call each other are solved together, repeating until the summaries stop changing. Then every caller is checked against the summary, so an edit to one function's body can make another function fail.

The summary is finer than a Rust signature. This is accepted, because `advance` changes only the score:

```blood
pub struct Game { name: str, score: u64 }
pub fn advance(mut g: Game) { g.score += 1 }

pub fn play(mut g: Game) -> u64 {
    let n = g.name       // a view of the name
    advance(mut g)       // changes only the score
    n.len()
}
```

Call a function that changes `g.name` there instead, and it's refused: `` cannot mutate or move `g` while view `n` borrows it ``. Rust refuses both, since `advance` borrows all of `g`.

The rest of [its sixteen rules](https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md) build on that:

- **A call says what happens to each argument.** A plain argument is only read, `mut` lets the function change it, and `move` gives it away.
- **There's one writer or many readers.** If you hold a view of a vector, you can't push to it until you've used the view for the last time.
- **A `linear` value has to be used up on every path.** An open file is one: forget to close it before an early `return`, and the error points at that `return`.

All of it happens at compile time. Blood says plainly that [the checker has gaps](https://github.com/anomalyco/blood/blob/dev/.github/SECURITY.md) and still accepts some unsafe programs. We gave it six mistakes and it refused all six:

| Mistake | Blood | Encantis |
|---|---|---|
| Return memory from a scope that ends | Refused | Accepted, found by a test with checks on |
| The same, allocated in a helper | Refused | The same |
| Keep it in a struct that outlives the scope | Refused | Not checked |
| Grow a vector while a view of it is in use | Refused | Not checked |
| Change a field while a view of it is in use | Refused | Allowed: pointers may alias |
| Forget to release something on one path | Refused | Accepted, found by a test with checks on |

## Why Encantis doesn't do the same

Partly because of what it costs. Blood's ownership checker is about 50,000 lines without its tests. That's more than the whole Encantis compiler, at 46,000. A small language is one you can hold in your head, and so can the agent that writes it with you.

Mostly, though, because of what it rules out. Ownership works by limiting who may point at what. A hand-written module points wherever it likes: two writable slices that overlap, a pointer kept into an array while the array changes, one block of memory that's bytes to one function and floats to the next. That's the code Encantis is for.

The same goes for two of Blood's other defaults. Trapping on overflow is a good choice for an application, but it adds a test to every `+` that can't be proven safe, and wasm's own `i32.add` wraps. A built-in allocator is convenient, but a module that never allocates shouldn't carry one, and a game may want its own.

So Encantis checks what it can without taking any of that away:

- **A pointer has a type and an extent.** `*T` can't write, `*mut T` can, and one that may be missing is a `?*T` that you have to test.
- **An index has to be proven or handled.** Blood's `xs[i]` is checked when the program runs, unless the compiler can prove it, and a miss traps. In Encantis, `xs[i]` compiles only where the types or a comparison prove it. Otherwise you write what happens instead.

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

- **Freed memory can be made to show itself.** Two lines at the top of a test, `let start = checks_on()` and `defer all_freed(start)`, fill freed memory with junk. With them, the test of `twos` fails, and so does a test of a function that forgets to reset its scope. That only finds what a test runs, so it's weaker than Blood's answer.

There are escape hatches. A `[*]T` is never checked, and a number can be cast to a pointer. A mistake there can corrupt the module's own memory, though the WebAssembly sandbox still protects the host. If that worries you more than size does, that's a good reason to choose Blood.

## Other differences

| | Blood | Encantis |
|---|---|---|
| Made for | Applications, servers, tools, and WebAssembly | WebAssembly modules, and [C libraries](../docs/encantis.md) made from them |
| Integer overflow | Traps, unless you ask it to wrap | Wraps, as `i32.add` does |
| Allocation | Built in: `Vec`, `str`, `Map` | A library, if you import one |
| Structs | Laid out by the compiler and LLVM | One wasm value per field, in registers |
| Input and output | Services listed in a function's type, which a test can replace | Functions you import from the host |
| Preconditions | `requires`, checked when the program runs | Ranged types such as `u32#16`, checked when it's compiled |
| Tests | Built in, with generated inputs | Built in, with written inputs |
| Threads | Yes, but not in WebAssembly | No |
| Building WebAssembly | Needs Clang and `wasm-ld` | One program, with nothing else to install |
| Libraries | UI, SQL, HTTP, TLS and many more | A dozen small files |

## When to choose which

**Choose Blood** for a server, a command-line tool or a desktop app. Choose it when you want threads, strings, JSON and a database without writing them, or when the compiler has to be the one that keeps track of who owns what. For now, note their own warning: it's pre-alpha, and not for production.

**Choose Encantis** when the module is small and has a host: the inside of a game, a codec, a hash, a solver, a parser. Choose it when you share memory with JavaScript and care where each byte is, when the download matters, or when you want to look at a line and know which instructions it becomes. [Monkey Fist](monkey-fist) is a whole game's logic in 32.5 KB, compressed. Encantis is pre-1.0 too, and still changes between releases.

It doesn't have to be one or the other. A web page can load a module of each.

## What we're taking from it

Reading another language's rules is a good way to find the holes in your own. Three questions came out of this, all of them about checks that would add nothing to the module. None is decided.

### Memory that a function's own scope frees

**[Refuse returning it](https://github.com/creationix/encantis/issues/792).** The rule would be one sentence: a function can't return a pointer into memory that it frees. It needs one fact for each pointer in a result, worked out as Blood does, with no lifetimes to write. Any number of pointers could still share the same memory, so none of the borrowing rules come with it.

Two things are open. The compiler has to learn what allocates and what frees, and it shouldn't know our library by name. Either the allocator's own signatures say so, or the language gets a block that opens and closes a scope. And it mustn't refuse code that's right. In Monkey Fist, 65 scopes outside tests are freed with `defer`, and at least 16 of them are in functions that return a pointer or a slice, so that's where we'd try it first, as a warning.

It wouldn't find everything. A pointer stored through another pointer, or used after a reset in the middle of a function, would still need a test.

### What the caller must prove

**[Let a function say it](https://github.com/creationix/encantis/issues/793).** Today a helper checks again what its caller already knows:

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

As a module that's 145 bytes. With no check at all it's 136. The helper could state its condition instead, in a form like this one, which doesn't exist yet:

```text
func get(xs: []u32, i: u32) -> u32 requires i < xs.len => xs[i]
```

Blood has `requires` and checks it when the program runs. Encantis already proves comparisons like this for an index, so it could prove them at the call. You'd get the 136 bytes with every access proven.

### Tests that take parameters

**[Let the types choose the inputs](https://github.com/creationix/encantis/issues/794).** Blood's tests can take generated values and shrink the ones that fail. In Encantis, a `u32#1000` already says what to try: all thousand of them, which is a proof and not a sample. A `u32` would get a sample that always includes both ends of its range.

### What was already decided

Blood's `linear` values are close to something we [designed in December](design-review.md): a value that can't be copied or dropped, for a mark that has to be reset. It's waiting for the [new compiler](rust.md). Seeing it work in Blood makes us more confident in it. Ours is smaller, with no linear values in memory or in generics.

### What we're leaving

Ownership, moves and borrowing, traps on overflow, and allocation in the language. They're good answers for Blood. Each idea here has to pass the test that everything else in Encantis did: would you have written this module by hand?

## How we measured

The sizes are of modules built on Linux on 27 December 2026 with these commands:

```sh
blood build --target wasm32 --emit cdylib --opt z -o gcd.wasm
encantis wasm gcd.ents --release -o gcd.wasm
```

We ran each pair and compared the results. Sum takes a `[u32]` in Blood and a `[]u32` in Encantis. The byte counter's table is a slice in Blood, checked at each index, and a `*mut [256]u32` in Encantis, which a `u8` can't miss, so some of that row is the difference between the two types. The scratch row fills `n` numbers with 2 and adds them up, in an arena in Blood and on the library's stack in Encantis. We didn't measure speed.

The line counts are of source files without tests: `compiler/own` in Blood at commit `2d4fc5b9`, and `packages/compiler` in Encantis. The mistakes were small programs written for this page, not a survey of real ones.

<!-- spec:end -->
