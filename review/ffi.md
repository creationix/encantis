---
title: "Review: FFI, WASI and C"
description: How much Encantis cares about calling existing interfaces, WASI and C libraries, and six open questions that follow from the answer.
---

# FFI, WASI and C

Encantis has mostly talked to hosts written for it. Existing interfaces, WASI and C libraries, bring C's struct layout, alignment, zero-terminated strings, out-pointers, callbacks and `void*`. The first question is how far Encantis goes to meet them; the rest follow from it.

## Decided

- **The boundary is checked** (S2, [type-system.md §9](../docs/design/type-system.md#9-what-makes-it-sound)): export parameters and import results are validated recursively, as loads from memory are. A C pointer that may be `NULL` is a `?*T`.
- **A host pointer is one of the [six pointer types](pointers.md#the-model)** (2026-12-08): `*T`, `?*T`, `[]T` for a pointer and a length side by side, `*[!]T` for a C string, `[*]T` for anything else, made into a slice with a checked `p[0..n]`.
- **C strings are `*[!]T`** (2026-12-05): a read-only, one-i32 pointer you iterate to the zero; `cstr_len(s)` and `cstr(s) -> []T` are explicit scans; `c"abc"` is a `*[!]u8`. Under `--checks none` each step checks the next element fits in memory.
- **One memory,** and **no function values at run time:** a function is given at compile time, to a comptime parameter.
- **The native library is a sandbox.** `encantis lib` gives C a module with its own memory; a slice is two offsets into it, never a C pointer. C layout matters only for memory someone else reads in place: a WASI host, JavaScript through a `DataView`, or C compiled to wasm.

**Where it hurts today**, calling WASI: struct padding is written by hand from the C header and nothing checks it; `data` and cells can sit at odd addresses, which a strict WASI host may refuse; every out-pointer is a static cell; every call returns an errno checked by hand.

## 1. How much does Encantis care about existing interfaces?

| | Level 1. Own interfaces | Level 2. C-shaped ABI | Level 3. C peer |
|---|---|---|---|
| For | hosts written for Encantis | WASI; C or JS reading memory in place | mixing C and Encantis in one memory |
| Struct layout | packed, hand padding | C layout where a type asks (Q2) | C layout and calling convention |
| Callbacks, host references | none | none, or exports only (Q5, Q6) | function values, `funcref` tables |
| Linking | none | none | shared memory, stack and `malloc` |
| Cost to implement cleanly (Rust) | None | Low to medium | High |

**Recommendation: level 2.** WASI is the interface most Encantis programs outside a browser will meet, and it is level 2 exactly: C layout, aligned pointers, `(ptr, len)` strings, a few C strings, out-pointers and errnos. Level 3 can come later if a real program needs to share memory with C.

```poll
id: ffi-scope
A: Level 1: own interfaces only; hand padding and hand scans
B: Level 2: a C-shaped ABI for WASI-like interfaces, no callbacks or linking (recommended)
C: Level 3: a C peer, with function values, tables and linking
```

## 2. How does a struct ask for C layout?

WASI's and C's structs pad each field to its alignment. Writing `pad0: u8` by hand is easy to get wrong, silently.

```ents
type Fdstat = extern (filetype: u8, flags: u16, rights_base: u64, rights_inheriting: u64)
// 24 bytes: flags at 2, rights_base at 8, rights_inheriting at 16
```

| | A. A marker | B. An attribute | C. C layout for all | D. Hand padding |
|---|---|---|---|---|
| Spelling | `type T = extern (...)` | `#[layout(c)]` | `packed (...)` opts out | `pad0` fields |
| Existing code | unchanged | unchanged | sizes change | unchanged |
| Checked | yes | yes | yes | no |

The layout is wasm32's (a pointer is 4 bytes), not the native machine's.

**Recommendation: A.** Packed layout suits Encantis's own data; `extern` says "this is C's" where it is.

```poll
id: ffi-layout
A: A marker on the type: type T = extern (...) (recommended)
B: A layout attribute on the type declaration
C: C layout for every struct in memory, with packed as the opt-in
D: No change: pad by hand
```

## 3. Where do things in memory start?

`data` entries and literal cells follow one another with no alignment. A strict WASI host may refuse an out cell or iovec array at an odd address.

| | A. Packed, as today | B. Aligned to the type | C. Only `extern` types aligned |
|---|---|---|---|
| `data`, cells, `alloc(T, n)` start at | the next byte | a multiple of the type's alignment (up to 8) | the next byte, unless `extern` |
| WASI out cells and iovecs | may be misaligned | aligned | may be misaligned |
| Cost | none | up to 7 bytes per entry | rare |

Aligned starts don't align everything: a field of a packed struct can still be at an odd address, so an import that needs alignment checks it where the pointer crosses.

**Recommendation: B.** It fixes every example's WASI calls with no new syntax.

```poll
id: ffi-align
A: Packed, as today
B: Every data entry, literal cell and allocation is aligned to its type (recommended)
C: Only extern types are aligned
```

## 4. Out-pointers and errnos

WASI returns an errno and writes its result through a pointer. A variable has no address, so the pointer is a cell (a `data` cell if [pointers Q1](pointers.md#1-a-mut-literal-in-a-function-is-one-static-cell) moves them there) or an allocation.

```ents
type Errno = u16
data fd_out: *mut i32 = mut 0

func open(dir: i32, path: []u8) -> (fd: i32, err: Errno) {
  err = path_open(dir, 0, path, 0, 2, 0, 0, fd_out)
  fd = fd_out.*
}
```

| | A. Cells, and wrappers with several results | B. `&x` of a variable | C. An `out` parameter on imports |
|---|---|---|---|
| The call | a cell, then a wrapper returning `(value, err)` | `path_open(..., &fd)` | `let (err, fd) = path_open(...)` |
| Variables in registers | always | not when `&` is taken | always |
| Cost to implement cleanly (Rust) | None | High: a shadow stack | Medium |

An errno is a `u16`, not an enum, so a newer host's new code doesn't trap. A static cell is only safe for calls that can't overlap (see [embed-reentry](soundness.md#4-calls-back-into-the-module-from-the-host)).

**Recommendation: A.** Wrap each WASI call once, in a library, as C programs do. C can be added later without breaking anything.

```poll
id: ffi-out
A: Out cells and small wrappers with several results (recommended)
B: Allow &x of a variable, spilled to a stack frame
C: An out parameter mode for imports, returned as an extra result
```

## 5. Callbacks and function values

| | A. None | B. Exports as callbacks | C. Run-time function values |
|---|---|---|---|
| Give C or JS a function | export it; the host calls it by name | `&on_click` is a table index | any function, as a value |
| What's added | nothing | a table of exports | function types, `call_indirect`, tables |
| Cost to implement cleanly (Rust) | None | Medium | High |

**Recommendation: A.** Comptime function parameters cost nothing, and hosts can call an export by name. `void*` user data becomes a `u32` the host hands back.

```poll
id: ffi-callback
A: None: comptime function parameters, and exports the host calls by name (recommended)
B: Exported functions can be passed to the host as table indexes
C: Run-time function values with funcref tables
```

## 6. Host references for JavaScript

The audit removed `type Canvas = host` (externref): no real program used it.

```ents
type Canvas = u32                      // the host keeps the objects; Encantis holds an id
import "dom" "fill" func fill(c: Canvas, x: f32, y: f32, w: f32, h: f32)
```

| | A. Still removed | B. Back, as it was | C. Back, with tables |
|---|---|---|---|
| A JS object | a `u32` id into the host's array | an `externref`, registers only | an `externref`, storable by table index |
| Freeing | the host, by hand | the engine's GC | GC, and table slots by hand |
| Cost to implement cleanly (Rust) | None | Medium | High |

**Recommendation: A.** An id works in memory and costs nothing natively. It doesn't promise the object is still alive; the host can check its table. (Brands, deferred to a later release, would make such ids typed.)

```poll
id: ffi-externref
A: Still removed: use u32 ids into a host table (recommended)
B: Bring host types back as they were
C: Bring them back, redesigned to be storable through tables
```
