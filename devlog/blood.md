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

Nothing in `twos` says how long its result lives. For each function, Blood's compiler works out a summary: what it reads, what it changes, and which arguments or arena its result may point into. Then it checks every caller against the summary. The rest of [its sixteen rules](https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md) build on that:

- A value has one owner, and passing it with `move` gives it away.
- There's one writer or many readers. If you hold a view of a vector, you can't push to it until you've used the view for the last time.
- A `linear` value, such as an open file, has to be closed on every path.

All of it happens at compile time, and it's a real improvement on writing `'a` everywhere. Blood says plainly that [the checker has gaps](https://github.com/anomalyco/blood/blob/dev/.github/SECURITY.md) and still accepts some unsafe programs, but it caught all five mistakes we gave it: three memory escapes, a vector grown under a view, and a resource not released on one path.

## Why Encantis doesn't do the same

Partly because of what it costs. Blood's ownership checker is about 50,000 lines without its tests. That's more than the whole Encantis compiler, at 46,000. A small language is one you can hold in your head, and so can the agent that writes it with you.

Mostly, though, because of what it rules out. Ownership works by limiting who may point at what. A hand-written module points wherever it likes: two writable slices that overlap, a pointer kept into an array while the array changes, one block of memory that's bytes to one function and floats to the next. That's the code Encantis is for.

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

- **Freed memory can be made to show itself.** Two lines at the top of a test, `let start = checks_on()` and `defer all_freed(start)`, fill freed memory with junk. With them, the test of `twos` fails. That only finds what a test runs, so it's weaker than Blood's answer.

There are escape hatches. A `[*]T` is never checked, and a number can be cast to a pointer. A mistake there can corrupt the module's own memory, though the WebAssembly sandbox still protects the host. If that worries you more than size does, that's a good reason to choose Blood.

## Other differences

| | Blood | Encantis |
|---|---|---|
| Made for | Applications, servers, tools, and WebAssembly | WebAssembly modules, and [C libraries](../docs/encantis.md) made from them |
| Integer overflow | Traps, unless you ask it to wrap | Wraps, as `i32.add` does |
| Allocation | Built in: `Vec`, `str`, `Map` | A library, if you import one |
| Structs | Laid out by the compiler and LLVM | One wasm value per field, in registers |
| Input and output | Services listed in a function's type | Functions you import from the host |
| Building WebAssembly | Needs Clang and `wasm-ld` | One program, with nothing else to install |
| Libraries | UI, SQL, HTTP, TLS and many more | A dozen small files |

## When to choose which

**Choose Blood** for a server, a command-line tool or a desktop app. Choose it when you want threads, strings, JSON and a database without writing them, or when the compiler has to be the one that keeps track of who owns what. For now, note their own warning: it's pre-alpha, and not for production.

**Choose Encantis** when the module is small and has a host: the inside of a game, a codec, a hash, a solver, a parser. Choose it when you share memory with JavaScript and care where each byte is, when the download matters, or when you want to look at a line and know which instructions it becomes. [Monkey Fist](monkey-fist) is a whole game's logic in 32.5 KB, compressed. Encantis is pre-1.0 too, and still changes between releases.

It doesn't have to be one or the other. A web page can load a module of each.

## What we're taking from it

Reading another language's rules is a good way to find the holes in your own. Three questions came out of this, all of them about checks that would add nothing to the module:

1. **[Refuse returning memory that a function's own scope frees](https://github.com/creationix/encantis/issues/792).** Blood shows that a compiler can find it without being told any lifetimes. Aliasing would stay free.
2. **[Let a function say what its caller must prove](https://github.com/creationix/encantis/issues/793)**, such as `i < xs.len`. Blood checks its `requires` when the program runs. Encantis already proves comparisons like that, so it could check them at the call.
3. **[Let a test take parameters](https://github.com/creationix/encantis/issues/794).** Blood generates inputs and shrinks the ones that fail. In Encantis, a `u32#1000` already says what to try: all thousand of them.

None is decided. Each has to pass the test everything else here did: would you have written this module by hand?

<!-- spec:end -->
