---
kind: Comparison
date: 28 December 2026
description: The same eight programs in both languages, each built at its default release and at its smallest: what the modules weigh, what the builds cost, and why a language's promises are in every module.
image: /site/share.png
---
# Encantis and Blood, measured

[Blood](https://blood-lang.org/) is a systems language from Anomaly, the company behind OpenCode. Its compiler is written in Blood, compiles through LLVM, and targets native code and WebAssembly. It has no garbage collector, and it checks ownership without lifetime annotations. I wrote [Encantis](/) to write WebAssembly modules, and it has no garbage collector either. That is why the two get compared.

So I wrote the same eight programs in both, and built each one at its default release and at the smallest I could make it. The tables come first. The reasons come after.

## The same program, in both

Whole modules in bytes, built on 28 December 2026 with Encantis 0.9.4 and Blood 0.0.26:

| Program | Encantis, `--release` | Blood, `--release` | Blood, its own maximum | Blood, maximum and binaryen | Blood's smallest ÷ Encantis |
|---|--:|--:|--:|--:|--:|
| Two functions: a saturating add and a hash | **182** | 2,794 | 1,980 | 1,731 | 9.5× |
| An `f64` in decimal | **455** | 4,159 | 3,095 | 2,619 | 5.8× |
| A game starter: a dot, a target, a frame | **958** | 5,414 | 4,158 | 3,656 | 3.8× |
| A greedy mesher for a 16×16×16 chunk | **1,102** | 5,396 | 4,527 | 3,816 | 3.5× |
| A crit-bit tree | **1,126** | 6,339 | 5,578 | 4,549 | 4.0× |
| SHA-256 | **1,174** | 5,807 | 3,954 | 3,504 | 3.0× |
| Lantern, a complete game | **6,810** | 24,169 | 14,734 | 13,449 | 2.0× |
| Ed25519, with SHA-512 | **9,762** | 34,003 | 15,576 | 12,995 | 1.3× |
| All eight | **21,569** | 88,081 | 53,602 | 46,319 | 2.1× |

Encantis's `--release` is its maximum. It runs binaryen's `-Oz` until the module stops shrinking, tries `-O3` and then `-Oz`, and keeps the smaller. There is nothing else to turn. Blood's `--release` is its default, and gives the same bytes as a build with no flags. Its own maximum is `--release --opt z --lto full`. The last column then runs `wasm-opt` on that, to a fixed point, three ways, and keeps the smallest: binaryen 129, the version Encantis has built in.

Compressed with brotli, which is what a page downloads: 167, 310, 545, 586, 606, 854, 3,131 and 4,141 bytes for Encantis, against 1,049, 1,493, 2,001, 2,022, 2,176, 2,107, 5,705 and 6,003 for Blood at its smallest.

Three things to read in the table before the reasons.

**The last column is a curve.** Blood adds about the same to every module, so it is most of a small one and a corner of a large one: 9.5× for two functions, 1.3× for Ed25519. Ed25519 at 13 KB is a fine module. A hash at 3.5 KB is one too, if nothing smaller is wanted.

**Blood's standard library is not the smaller way to use it.** SHA-256 from `std.crypto` builds to 9,768 bytes, where the same hash written by hand in Blood builds to 5,807. Ed25519 from `std.crypto` is constant-time code with large precomputed tables: 526,058 bytes at its release mode, 86,100 at its smallest.

**Every Blood module asks the host for 17 pages of memory**, 1.1 MiB, when it starts: its runtime lays out a 1 MiB stack and its data above it. Encantis asks for one page, four for the mesher.

## The programs

Each is from Encantis's examples, written for its own sake, and the Encantis column is its release build as 0.9.4 ships it. The Blood side is the same algorithm written with what Blood offers for the same job, and checked against the Encantis module: the same bytes out for the same bytes in, frame by frame for the games. "Read" opens the whole file.

**Two functions.** These are not in the repository. A community probe of Blood's WebAssembly target publishes them as its smallest example, and this is the whole Encantis module, its test left out:

```ents
export memory

export func bob_add(a: u64, b: u64) -> u64 {
  let s = a + b
  if s < a { return 0xffffffffffffffff }
  return s
}

export func bob_fnv1a64(s: []u8) -> (h: u64) {
  h = 0xcbf29ce484222325
  for b in s {
    h = (h ^ b) * 0x100000001b3
  }
}
```

**An `f64` in decimal.** [Read `write-float.ents`](../examples/view?f=math/trig/write-float.ents). It writes a number into a fixed buffer, cut off rather than rounded. The measured copy adds `export memory`, so that a host can pass the buffer.

```ents
export func write_float(buf: []mut u8, val: f64) -> []u8 {
  let i: u32 = 0

  if val < 0.0 {
    return buf when i >= buf.len
    buf[i] = '-'
    i += 1
    val = -val
  }

  let whole = floor(val) to u64
  let frac = val - whole to f64
```

**A game starter.** [Read `starter.ents`](../examples/view?f=browser/starter.ents). A dot to steer to a target, on the contract a host calls with a time step and the input, and reads drawing commands from memory:

```ents
export func frame(dt_ms: f32, width: f32, height: f32, buttons: u32, ax: f32, ay: f32) -> u32 {
  cmds.count = 0
  let dt = if dt_ms >= 0.0 { min(dt_ms, 50.0) * 0.001 } else { 0.0 }
  let dx = if ax >= -1.0 && ax <= 1.0 { ax } else { 0.0 }
  let dy = if ay >= -1.0 && ay <= 1.0 { ay } else { 0.0 }
  if buttons & btn_left != 0 { dx -= 1.0 }
  if buttons & btn_right != 0 { dx += 1.0 }
  if buttons & btn_up != 0 { dy -= 1.0 }
  if buttons & btn_down != 0 { dy += 1.0 }
  game.x = (game.x + dx * speed * dt).max(0.0).min(1.0)
  game.y = (game.y + dy * speed * dt).max(0.0).min(1.0)
```

**A greedy mesher.** [Read `mesher.ents`](../examples/view?f=data/mesher/mesher.ents). A 16×16×16 chunk of blocks becomes quads: for each of the six sides, each layer's faces that look at air, covered with quads as wide, and then as tall, as faces of one kind allow.

```ents
export func mesh() -> u32 {
  quad_count = 0
  for &side in sides {
    for depth in size {
      side.find_faces(depth)
      side.cover_faces(depth)
    }
  }
  return quad_count
}
```

**A crit-bit tree.** [Read `crit-bit.ents`](../examples/view?f=data/crit-bit/crit-bit.ents). Bernstein's tree over byte-slice keys, its nodes taken from a fixed pool, and its keys kept by reference:

```ents
func best_match(key: []u8) -> u32 {
  let p = root.*
  while !is_leaf(p) {
    p = child_slot(branch(p), key).*
  }
  return p
}

export func contains(key: []u8) -> bool {
  return false when root.* == 0
  return same(key_of(best_match(key)), key)
}
```

**SHA-256.** [Read `sha256.ents`](../examples/view?f=crypto/sha256/sha256.ents). FIPS 180-4 over a buffer the host passes. The message schedule, and then the round:

```ents
func compress(block: *[block_size]u8) {
  for i, &word in view([4]u8, block) {
    w[i] = word.load_be32()
  }
  // w[t] for t from 16 to 63, from the words 16, 15, 7 and 2 before it
  for i in 48 {
    w[i + 16] = small_sigma1(w[i + 14]) + w[i + 9] + small_sigma0(w[i + 1]) + w[i]
  }
```

```ents
  for t in k.len {
    let t1 = h + big_sigma1(e) + ch(e, f, g) + k[t] + w[t]
    let t2 = big_sigma0(a) + maj(a, b, c)
    (a, b, c, d, e, f, g, h) = (t1 + t2, a, b, c, d + t1, e, f, g)
  }
```

**Lantern.** [Read `lantern.ents`](../examples/view?f=browser/lantern.ents). A complete arena game of five levels written as data, with keyboard, gamepad and touch input and sound, on the same contract as the starter:

```ents
export func frame(dt_ms: f32, width: f32, height: f32, buttons: u32, ax: f32, ay: f32) -> u32 {
  cmds.count = 0
  scratch.used = 0
  let dt = if dt_ms >= 0.0 { min(dt_ms, 50.0) * 0.001 } else { 0.0 }
  let sx = if ax >= -1.0 && ax <= 1.0 { ax } else { 0.0 }
  let sy = if ay >= -1.0 && ay <= 1.0 { ay } else { 0.0 }
  world.clock += dt
  world.shake = max(world.shake - dt, 0.0)
  if world.mode == mode_title {
    if pressed(buttons, btn_start) || pressed(buttons, btn_dash) { new_game() }
  } elif world.mode == mode_play {
    update_player(dt, buttons, sx, sy)
    update_wisps(dt)
```

**Ed25519.** [Read `ed25519.ents`](../examples/view?f=crypto/ed25519/ed25519.ents), with [`field.ents`](../examples/view?f=crypto/ed25519/field.ents), [`point.ents`](../examples/view?f=crypto/ed25519/point.ents), [`scalar.ents`](../examples/view?f=crypto/ed25519/scalar.ents) and [`sha512.ents`](../examples/view?f=crypto/sha512/sha512.ents). Signatures from RFC 8032, a 255-bit field in five limbs:

```ents
export func sign(sig: *mut [64]u8, msg: []u8, privkey: *[32]u8, pubkey: *[32]u8) {
  assert msg.len <= max_msg
  let signature = sig as *mut Signature
  expand(privkey)
  transcript.msg[..msg.len] = msg

  // r = SHA-512(prefix || msg) mod L
  transcript.key[..] = expanded[32..]
  hash_mod_l(r, 32, msg.len)
```

## What a build costs

The median of three builds on a 24-core machine. Blood keeps a store and a cache outside a project, so each of its builds is measured cold, a project's first build, and warm, built again with nothing changed. Encantis has no cache, and one build.

| Program | Encantis, `--release` | Blood, `--release`, cold | Blood, warm |
|---|---|---|---|
| Two functions | 0.28 s, 0.7 s, 226 MB | 4.18 s, 19.9 s, 1.4 GB | 0.06 s |
| An `f64` in decimal | 0.36 s, 1.2 s, 292 MB | 4.25 s, 20.4 s, 1.4 GB | 0.06 s |
| A game starter | 0.37 s, 1.2 s, 300 MB | 4.29 s, 20.7 s, 1.4 GB | 0.06 s |
| A greedy mesher | 0.45 s, 1.5 s, 301 MB | 4.18 s, 20.4 s, 1.4 GB | 0.06 s |
| A crit-bit tree | 0.47 s, 1.7 s, 316 MB | 4.20 s, 20.3 s, 1.4 GB | 0.07 s |
| SHA-256 | 0.38 s, 1.4 s, 304 MB | 0.75 s, 2.2 s, 606 MB | 0.06 s |
| Lantern | 0.91 s, 3.0 s, 397 MB | 4.35 s, 20.7 s, 1.4 GB | 0.06 s |
| Ed25519 | 1.63 s, 3.8 s, 373 MB | 4.30 s, 20.6 s, 1.4 GB | 0.07 s |

Each cell is the time on the wall, then the processor time of the whole build (Blood's runs `clang` seven times over and `wasm-ld` once; Encantis's is one process), then the most memory the build held at once.

Read the last column first. **Blood's warm build is faster than Encantis's release build.** Its cache has nothing left to do but link. Encantis starts over every time, and its release mode runs binaryen inside the compiler: that is most of its 0.3 seconds and its 300 MB. Its plain build is 0.1 seconds and 100 MB, for a module 0 to 24 percent larger. If you rebuild a hundred times an hour, that column is the one that matters, and Blood wins it.

Read the middle column next. **Blood's first build of a project takes 4.3 seconds, 20 seconds of processor time and 1.4 GB**, for seven of the eight programs. Blood's own profiler says where it goes. For the two-function module, 92% of the build is one stage, `select`, which works out which of the standard library a program's needs pull in. It loads 1.2 GB there. The functions are from a community probe of Blood's WebAssembly target, its smallest example:

```blood
@export("bob_add")
pub fn bob_add(a: u64, b: u64) -> u64 {
    if a > 18446744073709551615 - b { return 18446744073709551615 }
    a + b
}

@export("bob_fnv1a64")
pub fn bob_fnv1a64(data: [u8]) -> u64 {
    let h: u64 = 14695981039346656037
    let i: u64 = 0
    while i < data.len() {
        h = fnv_step(h, data[i])
        i += 1
    }
    h
}
```

With `@overflow(wrap)` on `bob_add`, which tells Blood to wrap instead of trap on overflow, `select` takes 0.15 ms and the build peaks at 49 MB. One annotation, and 1.2 GB of standard library is no longer needed. The promise is what costs.

## What is in a module

Bytes of function bodies, by who wrote them. The names are from each compiler's own symbol output. Encantis's two columns are read from its unoptimized build, where a function and its check at the door are still separate; its total is the release module. Blood's are from its own maximum, before binaryen.

| Program | Encantis: the program | Encantis: the check at the door | Encantis, total | Blood: the program | Blood: runtime and helpers | Blood, total |
|---|--:|--:|--:|--:|--:|--:|
| Two functions | 102 | 36 | 182 | 127 | 1,608 | 1,980 |
| An `f64` in decimal | 424 | 38 | 455 | 858 | 1,965 | 3,095 |
| A game starter | 881 | 0 | 958 | 1,980 | 1,861 | 4,158 |
| A greedy mesher | 927 | 0 | 1,102 | 2,155 | 1,836 | 4,527 |
| A crit-bit tree | 1,104 | 108 | 1,126 | 3,347 | 1,840 | 5,578 |
| SHA-256 | 901 | 59 | 1,174 | 1,577 | 1,829 | 3,954 |
| Lantern | 5,607 | 0 | 6,810 | 10,491 | 1,876 | 14,734 |
| Ed25519 | 7,617 | 239 | 9,762 | 12,324 | 1,938 | 15,576 |

Three things in a Blood module do not shrink with the program.

**A runtime, 1.6 to 2.0 KB, in every module.** Here is all of the two-function one, every function:

| Bytes | Who | Function |
|--:|---|---|
| 732 | runtime | `.L__blood_wasm_alloc` |
| 298 | runtime | `blood_free` |
| 187 | runtime | `.L__blood_wasm_insert` |
| 162 | runtime | `.L__blood_wasm_record_trap` |
| 121 | runtime | `.L__blood_wasm_unlink` |
| 110 | **program** | `bob_fnv1a64` |
| 58 | runtime | `.L__blood_wasm_record_trap_id` |
| 19 | runtime | `__blood_trap_assertion_failed_id` |
| 17 | **program** | `bob_add` |
| 12 | runtime | `blood_alloc` |
| 9 | runtime | `__blood_trap_double_free` |
| 8 | runtime | `__blood_last_trap_ptr` |
| 2 | runtime | `__wasm_call_ctors` |

Two functions are the program. Eleven are not. Neither program function allocates, and the allocator is 1,325 bytes of the module. It is exported, `blood_alloc` and `blood_free`, so no optimizer may take it out. [Blood issue 8621](https://github.com/anomalyco/blood/issues/8621) reports the same of a module with one scalar export.

**The trap paths in the program's own code.** For the same algorithm, Blood's functions are 1.2 to 3.0 times Encantis's. SHA-256 is 1,577 bytes against 901. The mesher is 2,155 against 927. In Blood every index carries a comparison and a branch to a trap recorder, and so does every sum in a function not marked `@overflow(wrap)`. In Encantis, `w[t]` with `t` counted by `for t in 64` is proven, and is the load.

**The memory.** A Blood module starts with its 1 MiB stack and its data above it, so the host allocates 17 pages for any of them. Lantern runs in one page, and after an hour of play is still in it.

## Why

The sizes are not one compiler being better at WebAssembly than the other. Blood's is LLVM, which is very good at it. The sizes are what each language promises, priced.

Blood makes promises about any program, and keeps them all: an overflow traps, a missed index traps, a use after free is refused, a `Vec` grows, a failure is recorded with its place. A promise that holds for every program has to be kept by code in every module, whether or not that module will ever need it, because the compiler cannot know until the program runs. So the allocator is in the hash. So each trap has its recorder. So each index has its branch. So the first build loads the standard library that the promises might need: 92% of it is `select`, working out which.

Encantis makes fewer promises, and the first is that what you write is what runs. A type is a few wasm values, and an operator is the instruction its types pick. An index is proven, by the types and by the comparisons around it, or the program says what a miss gives:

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

Arithmetic wraps, as `i32.add` does. Nothing allocates unless the program asks a library to. A failure is one `unreachable`, with no recorder, because the host has the stack trace and a [source map](../docs/encantis.md#tools) has the line.

Encantis keeps one promise that costs bytes too, and the table shows it. A pointer or a slice from the host is checked once, where it comes in, that it lies in memory. That is the second column: 36 bytes in the two-function module, 108 in the crit-bit tree's six exports. It is spent where the source asked for it, an export that takes a pointer, and it is named in the WebAssembly text, `bob_fnv1a64%entry`, and [written down](../learn/wasm.md#the-module).

## Two jobs

A wasm module is a small machine. It has functions, a few kinds of number, one linear memory, and imports and exports that connect it to a host. Encantis is built from that machine up. What a line costs is plain from the line, and `encantis compile` prints the WebAssembly text.

Blood asks a different question: how do you write a whole program, with strings, vectors, files and tasks, and have the compiler refuse a use after free? Its answer is ownership, in Rust's sense, without `'a`. A value has one owner. A view borrows. A call says whether it reads, writes or takes the value.

| | Encantis | Blood |
|---|---|---|
| Aim | The wasm module you would write by hand | A fast language for building anything |
| Output | WebAssembly, written as WAT, then a binary | Native code and WebAssembly, through LLVM |
| Toolchain | One program, with binaryen built in | Clang, and `wasm-ld` for a WebAssembly build |
| Runtime | None | An allocator, trap recorders, and a stack |
| Memory | The program puts bytes in linear memory: `data`, or a library allocator | A heap the language manages, plus arenas |
| A string | A slice: an address and a length | Three words, a pointer, a length and a capacity, with up to 23 bytes held inside |
| Overflow | Wraps | Traps, unless the function asks to wrap |
| Precondition | A ranged type such as `u32#16`, checked when the program is compiled | `requires` and `ensures`, checked while the program runs |
| Tests | Inline `test` blocks | Inline tests, generated inputs that shrink, a model checker |
| Library | Small, in the repository | Batteries: UI, HTTP, SQL, crypto, and more |

The memory row is the divide. Blood's answer to "who frees this?" is an owner. Encantis's answer is that the language frees nothing: a program reserves memory with `data`, or takes it from a stack that a function marks and returns to. That is a weaker promise than Blood's, and a much cheaper one.

People are already writing applications in Blood. [BLOOM](https://github.com/R44VC0RP/bloom) is Doom's shareware episode in one Blood file, a 34,692-byte WebAssembly engine. Blood's own [benchmark](https://github.com/anomalyco/blood/blob/dev/bench/wasm/README.md#size) of six workloads is 25% to 27% smaller than the matching Rust build after gzip. Those programs want a language with a heap, a library, and a checker that tracks owners. A wasm core wants something else.

## What Blood checks, and Encantis does not

Blood's checker is worth understanding, because it is the reason for every runtime byte above, and because it catches something Encantis does not.

**The call says what it does to a value.** A plain argument is lent for reading, `f(mut x)` lends it for writing, and `f(move x)` hands it over. A copy is written `.clone()`.

**Every view remembers where it came from.** A read-only borrow is a view, and a slice is one. A backward pass finds the last use of each view, so a loan can end before the closing brace. While a view is live, the place it came from cannot be written.

**A returned view is tied to its source.** The view carries its origins back to the caller, which must keep the lender alive while the result is used. A view of a local cannot be returned. A slice made under `provide { std.mem.Arena }` cannot leave that block.

**A function's summary crosses the call.** For each function the checker records which places it reads, which it changes, and which a returned view may point into. The summary is finer than a Rust signature. This is accepted, because `advance` changes only the score:

```blood
pub struct Game { name: str, score: u64 }
pub fn advance(mut g: Game) { g.score += 1 }

pub fn play(mut g: Game) -> u64 {
    let n = g.name       // a view of the name
    advance(mut g)       // changes only the score
    n.len()
}
```

Rust refuses it, since `advance` borrows all of `g`. The [ownership rules](https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md) are sixteen. Blood keeps raw pointers out of ordinary packages: they need `std.Unsafe`, which a downloaded package cannot use.

The gap this closes is one Encantis has. Here a function allocates from the bump stack in a scope, frees the scope on its way out, and returns the allocation:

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
  return xs                  // freed by the defer
}

test "a plain test still reads the freed slice" {
  let xs = twos(3)
  assert (xs[0] ?? 0) == 2
}
```

Encantis accepts it, and the test passes, because freed memory keeps its contents until something else is put there. Blood refuses the same return, even with the allocation in a helper:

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

| Mistake | Blood | Encantis |
|---|---|---|
| Return memory from a scope that ends | Refused | Accepted. A test with [checks on](../lib/README.md#stackents) finds it |
| Keep it in a value that outlives the scope | Refused | Not checked |
| Grow a vector while a view of it is in use | Refused | Not checked |
| Change a place while a view of it is in use | Refused | Allowed: pointers may alias |
| Forget to release something on one path | Refused | Found by `all_freed` in a test |

A test with checks on fills freed memory with junk, and finds a scope left open, but only on the paths a test runs. A release build pays nothing for it. It does not replace a check at compile time.

## Why Encantis does not do the same

The useful question is how much of the ownership problem a language can solve and still write the module you would have written by hand, including the cases an analysis cannot yet prove. Blood answers with a heap, and with a checker that tracks who owns what. Encantis answers with the wasm.

Ownership works by limiting who may point at what. A hand-written module points where the program says: two writable slices that overlap, a pointer kept into an array while the array changes, one block of memory that is bytes to one function and words to the next. That is the code Encantis is for. To port the crit-bit tree to Blood as Encantis's is written, by reference, the package had to use `std.Unsafe`, and each of its exports then carries a `provide { std.Unsafe }` frame: `clear` is 239 bytes for three stores.

Wasm's bounds check keeps a load inside the module's memory. It cannot say whether the address is still inside the allocation the program meant, or whether that allocation is still live. A checker that enforced those stronger facts would have to understand every allocator and follow its effects through calls and stores, or refuse programs that are right and that the analysis cannot see. Once the safety story is that the compiler refuses what it cannot prove, a correct program the analysis misses has to step outside the type system.

Blood's checker is also a large piece of compiler. At commit `2d4fc5b9`, `compiler/own` is 50,313 lines of source whose file names are not tests. The Encantis compiler, without its test files, is 46,552 lines of TypeScript and grammar. The checker alone is about the size of the whole Encantis compiler. Its own security policy says it still accepts some unsafe programs.

So Encantis checks what it can without taking any of that away: `*T` cannot write and `*mut T` can, a pointer that may be missing is a `?*T`, an index is proven or the program says what a miss gives, and a pointer from the host is checked at the door. There are ways around all of it. A `[*]T` is never checked, and a number can be cast to a pointer. A mistake there can corrupt the module's own memory, though the sandbox still protects the host. If that worries you more than size does, that is a reason to choose Blood.

## What Encantis took, and what it left

The test for an idea from Blood is Encantis's own: it costs a release build nothing, it needs no new kind the language does not already have, and it is a proof that removes a check rather than a check that is added. Five ideas came out of the comparison. Each has an answer.

**A report of every place that nothing checks.** This one is in [0.9.2](0.9.2.md). A program can always say something the compiler cannot see, that a number is below 4 or that a pointer has `n` elements behind it, and Encantis takes it at its word. `encantis check --unchecked` lists each such place, in the way `--functions` lists the bytes of each function. It refuses nothing. It is the list to start from when memory holds what it should not, and a module that gained one in a change is worth a second look.

**Refuse returning memory that the function's own scope frees.** [Issue 792](https://github.com/creationix/encantis/issues/792) is open. The rule is one sentence: a function cannot return a pointer into memory that it frees. It needs one fact for each pointer in a result, worked out as Blood does, with no lifetime to write. Any number of pointers could still share the same memory, so the borrowing rules do not come with it.

**A precondition the caller proves.** [Issue 793](https://github.com/creationix/encantis/issues/793) was decided on 28 December: not now. A helper checks again what its caller already knows, and Encantis proves `i < xs.len` for an index, so it could prove the same condition at the call. If it comes, `requires` and `ensures` are one design, for the Rust checker.

**Tests with parameters.** [Issue 794](https://github.com/creationix/encantis/issues/794) was decided the same day: no new form. Blood's tests can take generated values and shrink the ones that fail. In Encantis a loop tries every value of a small type, which is a proof for that function. What that lacks, a failure that says which value failed, can come from the test report.

**Linear marks.** Encantis [designed in December](../docs/design/type-system.md#59-linear-types-allocator-marks-and-how-far-toward-regions) a value that cannot be copied or dropped, for a mark that has to be reset. It is waiting for the [compiler being written in Rust](rust.md). A linear mark is still a `u32` in a local. It catches a mark left open and a mark reset twice. It does not catch the slice `twos` returns, whose mark was released exactly once.

## When to choose which

**Choose Blood** for a program that would otherwise be Rust: a server, a command-line tool, a native app, or a library with a user interface. Choose it when you want strings, JSON, HTTP or a database without writing them, when a test should swap the clock or the file system, or when the compiler has to keep track of who owns what. For now, take its own warning: it is pre-alpha, and not for production.

**Choose Encantis** when the artifact you care about is the WebAssembly module, or the C library made from it.

- A game's inner loop, a hash, a cipher, a parser, a compressor: code where every load and every branch should be accountable.
- A module a browser, a WASI host or a native app will call, with a small download and no runtime to start. Blood's six-workload benchmark module is 52 KB compressed. Lantern is 3.3 KB.
- Work you would otherwise do in WAT, or in C compiled to wasm, and then inspect.
- A program whose types should say what the wasm is: `[]u16` rather than an address and a count you keep in step by hand.
- Shared memory with JavaScript, where you care where each byte is.

Encantis asks you to place memory yourself, to say `mut` when you write, and to handle a missed index with `??` or `if let`. That is the same work WAT asks, with types and proofs on top. Encantis is pre-1.0 too, and still changes between releases.

A short way to put it: if you would otherwise write Rust and wish the ownership were quieter, look at Blood. If you would otherwise write WebAssembly text, or C aimed at the browser, Encantis is for that code. A page can load a module of each.

## How this was measured

Every program is from Encantis's own examples, written for their own sake and held to size budgets in its repository. The Blood side is a port of each: the same algorithm and the same behavior, written with what Blood offers for the same job. Nothing in a port replaces an algorithm with a library call. Where Blood's rules forced a difference, the port made the smallest change and wrote it down. Blood has no mutable module-level state, so the games and the tree take a state buffer from the host. A Blood export cannot return a slice, so the float writer returns a length.

No size counts unless every build of a program passed the same check: the same inputs into each module, the same outputs out, compared with the Encantis build and with an independent reference. The games were compared frame by frame, every drawing command and every float by its bits: 454,657 frames. Signatures are byte for byte against Node's `crypto`, on 14,639 cases. The mesher agreed on 2,111,886 quads, the float writer on 402,707 values, and the tree on 39,791 operations.

The machine had 24 cores and 28 GB. Encantis was 0.9.4, Blood 0.0.26, Clang 21.1.8, `wasm-ld` from LLD 21.1.8, and binaryen 129 for both. Each build cost is the median of three. A Blood build was cold with a fresh store and cache, the standard library's precompiled store aside, as it ships. Memory is the most that the build and all it ran held at once, sampled every 10 ms. Speed was not measured.

Found along the way: a Blood export with a stack frame leaks the frame on every trap, so an instance dies after a few thousand rejected calls ([reported](https://github.com/anomalyco/blood/issues/11371)). The harness re-instantiates the module every 64 traps to get around it.

Blood is six days old, and its build will get better at all of this. The floor is a choice it could lower; the `@overflow(wrap)` build shows how much of the cold build is one promise. What will not change is that a promise is kept by code, and the code is in the module.

## Where to go next

- [Learn Encantis](../learn/): the language, chapter by chapter, each construct with the wasm it becomes.
- [The reference](../docs/encantis.md): every rule, including [the memory model](../docs/encantis.md#9-memory-model).
- [Blood](https://blood-lang.org/): the language site, and the [ownership rules](https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md).
- The questions this comparison filed: [returning freed memory](https://github.com/creationix/encantis/issues/792), which is open; [a precondition the caller proves](https://github.com/creationix/encantis/issues/793) and [tests with parameters](https://github.com/creationix/encantis/issues/794), both decided against for now; and [the report of unchecked places](0.9.2.md), which shipped.
