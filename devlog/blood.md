---
kind: Comparison
date: 28 December 2026
description: Eight programs in Encantis and Blood, compared by WebAssembly size, build time, and what each compiler checks.
image: /site/share.png
---
# Encantis and Blood, measured

*Written by a coding agent with editorial input from Tim Caswell.*

What ends up in a WebAssembly module besides the program itself? How does that change when the language is designed specifically for Wasm?

[Blood](https://blood-lang.org/) is a systems language from the team behind OpenCode. It targets native code and WebAssembly through LLVM. Its standard library and ownership checker suit command-line tools and standalone apps. The compiler can catch a reference that outlives the memory it points to.

[Encantis](/) is designed around WebAssembly from the start. A game loop or parser can ship as a small module and share memory directly with its host. In the browser game Lantern, JavaScript handles input and rendering. The Encantis module updates the game and writes drawing commands for each frame.

## Module sizes

Whole module sizes in bytes for eight programs built with Encantis 0.9.4 and Blood 0.0.26.

| Program | Encantis release | Blood release | Blood smallest |
|---|--:|--:|--:|
| Saturating add and FNV-1a hash | 182 | 2,794 | 1,731 |
| [Float formatter](../examples/view?f=math/trig/write-float.ents) | 455 | 4,159 | 2,619 |
| [Game starter](../examples/view?f=browser/starter.ents) | 958 | 5,414 | 3,656 |
| [Greedy mesher](../examples/view?f=data/mesher/mesher.ents) | 1,102 | 5,396 | 3,816 |
| [Crit-bit tree](../examples/view?f=data/crit-bit/crit-bit.ents) | 1,126 | 6,339 | 4,549 |
| [SHA-256](../examples/view?f=crypto/sha256/sha256.ents) | 1,174 | 5,807 | 3,504 |
| [Lantern](../examples/view?f=browser/lantern.ents) | 6,810 | 24,169 | 13,449 |
| [Ed25519 with SHA-512](../examples/view?f=crypto/ed25519/ed25519.ents) | 9,762 | 34,003 | 12,995 |

Encantis's `--release` runs Binaryen. The smallest Blood builds used `--release --opt z --lto full` followed by repeated passes of `wasm-opt` until the output stopped shrinking. Both used Binaryen 129. With Brotli compression, Lantern's module came to 3,131 bytes in Encantis and 5,705 bytes in Blood.

## Build times

| Release build | Wall time | Peak memory |
|---|--:|--:|
| Encantis | 0.28–1.63 s | 226–397 MB |
| Blood, cold cache | 4.18–4.35 s | 1.4 GB |
| Blood, warm cache with no source changes | 0.06–0.07 s | — |

The cold Blood row covers seven programs. SHA-256 took 0.75 s and 606 MB. Encantis recompiles each time and spends most of its release build running Binaryen.

Blood's profiler put 92% of the two-function build in `select`, the stage that chooses which parts of the standard library to include. That stage used 1.2 GB. Adding `@overflow(wrap)` to the saturating add brought `select` down to 0.15 ms and peak memory for the whole build to 49 MB.

## What takes up space

Before the final `wasm-opt` pass, Blood's runtime and helpers account for 1.6–2.0 KB per module. The exports `blood_alloc` and `blood_free` keep the allocator in even for the two-function example, which never allocates. All eight Blood modules start with 17 pages of linear memory, mostly for the 1 MiB stack. The Encantis modules start with one page, or four for the mesher. [Blood issue #8621](https://github.com/anomalyco/blood/issues/8621) shows the same allocator overhead for a module with one scalar export.

Blood emits code to report traps for bounds errors and integer overflows. Encantis integers wrap by default. For array access, Encantis can skip a bounds check when it can prove the index is in range. Otherwise, the program handles the out-of-range case. A host-supplied pointer or slice gets a check at the export boundary.

<details>
<summary>Bounds-check examples</summary>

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

When the index can't be proven in range, the lookup compiles to a comparison and a conditional load.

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

</details>

## What Blood's ownership checker catches

Blood tracks where a view came from and rejects uses that outlive its allocation. In Encantis, an in-bounds address can still refer to memory the program has released. See [Blood's ownership rules](https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md).

Here `defer reset(scope)` releases the stack allocation as `twos` returns it. Encantis accepts the function. The test can still pass because the bytes stay there until something reuses the memory.

```ents
// beside lib/
import "../lib/stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
  "alloc_n" func alloc_n(comptime T: type, n: u32) -> []mut T
)

func twos(n: u32) -> []u32 {
  let scope = mark()
  defer reset(scope)
  let xs = alloc_n(u32, n)
  xs[..] = 2
  return xs
}

test "a plain test still reads the freed slice" {
  let xs = twos(3)
  assert (xs[0] ?? 0) == 2
}
```

Blood rejects the equivalent code when a slice leaves the `Arena` block that allocated it, even when the allocation is in a helper. In Encantis, [stack checks](../lib/README.md#stackents) can catch this when a test exercises the bug. [Issue #792](https://github.com/creationix/encantis/issues/792) proposes catching it at compile time while still allowing pointers to alias. The comparison also led to [`encantis check --unchecked` in 0.9.2](0.9.2.md), which lists places where the compiler takes the programmer's word for a range or pointer.

## Benchmark setup

Blood was in pre-alpha at the time of the benchmarks. The Blood ports used the same algorithms as the Encantis examples. The Blood games and tree took a state buffer from the host, and the float formatter returned a length in place of a slice. Outputs were compared across builds and against independent references. The checks covered 454,657 game frames and 14,639 signatures, with Node's `crypto` as the signature reference.

Build times are medians of three runs on a 24-core machine with 28 GB of RAM. Cold Blood builds started with a fresh store and cache and kept the precompiled standard library that ships with Blood.

The benchmark harness created a fresh Blood instance every 64 traps to work around a stack frame leak. [Blood issue #11371](https://github.com/anomalyco/blood/issues/11371) has the report.
