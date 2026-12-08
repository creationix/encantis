---
title: "Review: FFI, WASI and C"
description: How much Encantis cares about calling existing interfaces, WASI and C libraries, and eight questions that follow from the answer.
---

# FFI, WASI and C: how much do we care?

Encantis has mostly talked to hosts written for it: a game whose JavaScript reads a command buffer, a C program calling `encantis lib`'s exports. Existing interfaces are another matter. WASI and C libraries bring C's struct layout, zero-terminated strings, out-pointers, callbacks and `void*`. The first question is how far Encantis goes to meet them. The rest follow from it, and each says which level it belongs to.

## Decided already

- **The boundary is checked, S2** ([type-system.md §5.12, §9](../docs/design/type-system.md#9-what-makes-it-sound)). An export's parameters and an import's results are validated recursively, as a load from memory is: pointers and slices for extent, enums for their tag, ranged integers for their bound, `bool`s normalized, a narrow integer refused when too wide. Imported globals are checked once, at start. (The reference still says the host is trusted; the Rust compiler follows §9.)
- **A plain pointer is never 0.** A C pointer that may be `NULL` is a `?*T`. A plain `*T` result of 0 traps at the boundary.
- **`unsafe` holds the escape hatches:** integer-to-pointer casts, `[*]T` to `*T`, and indexing or moving a `[*]T`.
- **One memory** (§9 rule 8). A module can't import a memory. If that is ever added, the imported memory needs the same contract.
- **Removed by the audit** ([audit.md](../docs/design/audit.md)): `*[!]T`, with the note "a library function scans a `[*]u8` for its zero"; host types (`type X = host`, externref), with "redesign them when a program needs `externref`"; templates, since `&["Hi ", name, "!"]` writes a WASI iovec array exactly. This page may ask to revisit the first two.
- **No function values at run time** ([reference](../docs/encantis.md#function-types-and-pointers), [#167](https://github.com/creationix/encantis/issues/167)). A function is given at compile time, to a comptime parameter.

## Today

| What crosses | How | WAT or C |
|---|---|---|
| Import a host function | `import "env" "log" func log(msg: []u8)` | `(import "env" "log" (func (param i32 i32)))` |
| Import a host global | read-only; a struct is one global per field | `size_w`, `size_h` |
| Export a function | `export func f(...)`, or `export "name" func f` | `(export "f" (func $f))` |
| Export a global | mutable to the host, one per part | `order_ptr`, `order_len` |
| Memory | `export memory`; can't be imported | `(memory (export "memory") 1)` |
| Tables, function references | none | |
| A number, `bool`, pointer | one value; `u128` is two `i64`s | `i32`, `i64`, `f32`, `f64` |
| A slice | address and length | `(param $s_ptr i32) (param $s_len i32)` |
| A struct, tuple, `[N]T` | its parts, flattened in order | `(param $to_x f32) (param $to_y f32)` |
| An enum | tag, then its slots | `i32 ...` |
| Several results | wasm multi-value | `(result i32 f32)` |
| A struct in memory | fields packed: no padding, no alignment | `u64` may sit at an odd address |
| A slice in memory | 8 bytes, address then length | exactly WASI's `iovec` |
| `data` and literal cells | laid out one after another from address 8, unaligned | |

**What `encantis lib` gives C.** wasm2c writes `u32 w2c_demo_sum(w2c_demo*, u32, u32);` for `export func sum(xs: []u32) -> u32`. The FFI layer beside it wraps that as `uint32_t demo_sum(demo_ffi* p, uint32_t a0, uint32_t a1);`. A slice is two offsets into the module's own memory (`demo_ffi_memory(p)`), not C pointers: C copies data in and out. An export with more than one result, or a host reference, gets no FFI function. A module that takes any import gets no FFI layer at all, only wasm2c's raw interface, where the embedder writes each import by hand.

So the native C library is a sandbox with its own memory. Encantis never holds a C pointer, even there. C layout matters only for memory someone else reads in place: a WASI host, JavaScript through a `DataView`, or C compiled to wasm sharing the memory.

### One WASI call, written today

`fd_write` with iovecs works well, since a `[]u8` in memory is an iovec. `path_open` and `fd_fdstat_get` show the rest:

```ents
// fdstat is 24 bytes in C: u8 at 0, u16 at 2, u64 at 8 and 16. Packed, it'd be 19.
type Fdstat = (filetype: u8, pad0: u8, flags: u16, pad1: u32,
               rights_base: u64, rights_inheriting: u64)

import "wasi_snapshot_preview1" (
  "fd_fdstat_get" func fd_fdstat_get(fd: i32, out: *mut Fdstat) -> i32
  "path_open" func path_open(dir: i32, dirflags: u32, path: []u8, oflags: u16,
    base: u64, inheriting: u64, fdflags: u16, fd_out: *mut i32) -> i32
  "args_get" func args_get(argv: [*]mut [*]u8, buf: [*]mut u8) -> i32
)
export memory

data st: *mut Fdstat = mut (0, 0, 0, 0, 0, 0)

export func is_tty(fd: i32) -> bool {
  return false when fd_fdstat_get(fd, st) != 0
  return st.filetype == 2
}

export func open(dir: i32, path: []u8) -> (fd: i32, err: i32) {
  let out: *mut i32 = mut 0          // a static cell: &fd is an error
  err = path_open(dir, 0, path, 0, 2, 0, 0, out)
  fd = out.*
}
```

`path: []u8` becomes `(param $path_ptr i32) (param $path_len i32)`, WASI's own pair. Where it hurts:

- **Hand padding.** `pad0` and `pad1` are written by hand from the C header, and nothing checks them. `filestat` needs 7 bytes after its `u8`, `prestat` 3.
- **Alignment.** `fd_write(1, &["Hello\n"], mut 0:u32)` after a 3-byte `data` puts the iovec at 17 and the out cell at 25. Node's WASI accepts it. Wasmtime's WASI checks that a guest pointer is aligned for its type, and can refuse it with an error (not tried here: only Node is installed).
- **Out-pointers.** `&fd` of a variable is an error, since a variable lives in registers. Every out-pointer is a static `mut` cell, or an allocation.
- **Zero-terminated strings.** `args_get` and `environ_get` write C strings. With `*[!]T` gone, the program scans a `[*]u8` by hand, in `unsafe` under S2, and must bound the scan itself.
- **Errors.** Every call returns an errno, checked by hand, as `tee`'s `try` does.

## 1. How much does Encantis care about existing interfaces?

The owner's question: "one use case we've not exercised much is FFI with existing interfaces like wasi or random C libraries. Those may bring back things like zero terminated strings or other stuff. We need to decide how much encantis cares about these use cases."

| | Level 1. Own interfaces | Level 2. C-shaped ABI | Level 3. C peer |
|---|---|---|---|
| Who it's for | hosts written for Encantis | WASI, and C or JS that reads memory in place | mixing C and Encantis code in one program |
| Struct layout | packed; hand padding | packed, or C layout where a type asks (Q2) | C layout, and C's calling convention for structs by value |
| Alignment | none | data and cells aligned (Q3) | C's, everywhere |
| C strings | hand scan in `unsafe` | a checked `cstr(p) -> []u8` (Q4) | a zero-terminated type back |
| Pointers from C | `[*]T`, by hand | typed as C means them, checked at the boundary (Q5) | the same |
| Out-pointers | static cells | the same, or more (Q6) | `&local`, spilled to a shadow stack |
| Callbacks | none | none, or exports only (Q7) | run-time function values, `funcref` tables |
| Host references | none | none, or back for JS (Q8) | back |
| Linking | none | none | import memory, share C's stack and `malloc`, read C headers |
| Language added | nothing | one type marker, a library function, a literal | a type, function values, a linker story |
| Cost to implement cleanly (Rust) | None | Low to medium | High: an ABI, tables, memory import, a header reader |

Level 3 is a lot. Today C compiled to wasm could import an Encantis module's exported memory, but nothing keeps their data, stacks and allocators apart. Sharing a memory safely means a common stack pointer, a common allocator and C's struct-by-pointer calling convention, where Encantis flattens structs into registers. It also stretches S2: C code in the same memory writes pointers Encantis didn't make, so only validate-on-load would protect it.

**Recommendation: level 2.** WASI is the interface most Encantis programs outside a browser will meet, and it is level 2 exactly: C layout, aligned pointers, `(ptr, len)` strings, a few C strings, out-pointers and errnos. No callbacks, no linking. A C library through `encantis lib` is a sandbox with its own memory and needs nothing more. Level 3 can come later if a real program needs to share a memory with C.

```poll
id: ffi-scope
A: Level 1: own interfaces only; hand padding and hand scans
B: Level 2: a C-shaped ABI for WASI-like interfaces, no callbacks or linking (recommended)
C: Level 3: a C peer, with function values, tables and linking
```

## 2. How does a struct ask for C layout? (level 2)

Packed layout is simple, and right for Encantis's own data. WASI's and C's structs pad each field to its alignment and round the size up. Writing `pad0` by hand is easy to get wrong, and wrong silently.

```ents
type Fdstat = extern (filetype: u8, flags: u16, rights_base: u64, rights_inheriting: u64)
// sizeof(Fdstat) == 24; flags at 2, rights_base at 8, rights_inheriting at 16
```

| | A. A marker on the type | B. An attribute | C. C layout for every struct in memory | D. Hand padding |
|---|---|---|---|---|
| Spelling | `type T = extern (...)`, like `brand` | `#[layout(c)] type T = (...)` | nothing; `packed (...)` opts out | `pad0: u8` fields |
| Existing code | unchanged | unchanged | sizes change; packed data must say so | unchanged |
| In registers | unchanged | unchanged | unchanged | unchanged |
| New syntax | one keyword | a whole attribute system | one keyword | none |
| Checked | yes | yes | yes | no |
| Cost to implement cleanly (Rust) | Low: a second layout rule (offset, size, align) used by `sizeof`, loads, stores and views | Medium: attributes are new everywhere | Medium: every size changes, and the examples and Monkey Fist migrate | None |

An `extern` struct's fields are numbers, pointers and other `extern` structs; a packed struct inside one is an error. A field of a pointer type is 4 bytes, as on wasm32.

**Recommendation: A.** It keeps packed layout, which suits Encantis's own data and costs no padding, and says "this is C's" where it is. It reads like `brand`, a word before the type's body.

```poll
id: ffi-layout
A: A marker on the type: type T = extern (...) (recommended)
B: A layout attribute on the type declaration
C: C layout for every struct in memory, with packed as the opt-in
D: No change: pad by hand
```

## 3. Where do things in memory start? (level 2)

Today `data` entries and literal cells follow one another with no alignment. A wasm load takes any address, so the module doesn't care. WASI hosts can: an out cell or an iovec array at an odd address may be refused. A view already checks alignment (§9 rule 10), which suggests alignment means something.

```ents
data hi = "hi!"                                   // 8..10
export "_start" func main() {
  fd_write(1, &["Hello\n"], mut 0:u32)           // iovec at 17, out cell at 25
}
```

| | A. Packed, as today | B. Aligned to the type | C. Only `extern` types aligned |
|---|---|---|---|
| `data`, `&lit`, `mut lit` start at | the next byte | a multiple of the type's widest number (up to 8) | the next byte, unless `extern` |
| `alloc(T, n)` | rounds to 8 (lib/stack) | aligned to `T` | aligned to `T` if `extern` |
| WASI's `*mut u32` out cell and iovecs | may be misaligned | aligned | may be misaligned: they aren't `extern` |
| Cost in bytes | none | up to 7 per entry | rare |
| Cost to implement cleanly (Rust) | None | Low: the layout pass rounds up | Low |

Strings and byte arrays keep sharing bytes: their alignment is 1.

**Recommendation: B.** It fixes the WASI calls of every example as they are written, with no new syntax. Programs never depend on where data lies. Fields of packed structs stay packed: this is where each thing starts, not its layout.

```poll
id: ffi-align
A: Packed, as today
B: Every data entry, literal cell and allocation is aligned to its type (recommended)
C: Only extern types are aligned
```

## 4. Zero-terminated strings (level 2, or a type at level 3)

C strings come in (`args_get`, `environ_get`, C library results) and go out (`fopen`, `getenv`). WASI itself mostly passes `(ptr, len)`, which a `[]u8` already is.

```ents
let p: [*]u8 = argv[i]
let arg: []u8 = cstr(p)          // one scan; traps if no zero before the end of memory
open(c"config.txt")              // laid out as "config.txt" then a zero byte
```

| | A. `cstr(p)`, and `"abc\x00"` by hand | B. `cstr(p)`, and a `c"abc"` literal | C. `*[!]T` as a full pointer kind | D. `*[!]T`, iterated; scans only by call |
|---|---|---|---|---|
| Size | `[*]u8`, one i32 | one i32 | one i32 | one i32 |
| `for c in s`, `for i, c in s` | no: `cstr` first | no | yes | **yes: to the zero, one compare per element, as a slice loop** |
| Length | `cstr(p).len` | the same | `s.len`, a hidden scan | `cstr_len(s)`, a visible scan, as `strlen` |
| `s[i]` | after `cstr` | after `cstr` | a hidden scan to check `i` | after `cstr(s)`, which gives a `[]T` with proven indexes |
| Writing through it | n/a | n/a | a store can erase the zero, so stores need checks | read-only: write a buffer, then end it with a zero |
| Going out | `"abc\x00".ptr`; its `.len` is 4 | `c"abc"` | `"abc"` given for a `*[!]u8` | `c"abc"` is a `*[!]u8`; a C parameter of that type takes nothing without a zero |
| The C contract in signatures | no: `[*]u8` | no | yes | yes |
| `char **argv` (pointers ending in null) | by hand | by hand | `*[!]*[!]u8` | `*[!]*[!]u8`, iterated |
| Loaded from memory (S2) | `[*]` is `unsafe` | the same | a scan to validate | one compare, as any pointer |
| Hidden work | none | none | `.len`, indexing, validation | none: under `--checks none` each loop step also compares the address with the end of memory, so a string with no zero can't run off |
| Cost to implement cleanly (Rust) | Low | Low | Medium: the audit counted its rules as not worth it | Low: a pointer kind with one operation, the loop, and two library functions |

**Does a zero-terminated type help safety?** It helps where its cost stays visible. A loop to the zero costs what a slice loop costs: it compares each element with zero instead of an index with `.len`. A `.len` or an index on it would hide a scan behind syntax that looks constant-time, which isn't Encantis ("little magic, zero cost"), so those are calls you can see. Read-only stops writes through that pointer, but an alias, a reset or the host can still erase the zero; what keeps a loop inside memory is the check at each step under `--checks none` (below), or the memory's own bounds under `guard`.

**Decided by the owner (2026-12-05): D.** Read-only, no indexing and no `.len`, but iteration works. Specified after the fourth review ([§5.15](../docs/design/type-system.md#515-after-the-fourth-review)): read-only doesn't mean unchanging (an alias, a reset or the host can erase the zero), so under `--checks none` each step checks that the whole next element fits in memory before loading it, `p + sizeof(T) ≤ memory size`. The elements are integers or pointers, never zero-sized; in `*[!]*[!]u8` the zero test comes before a pointer element is validated.

**Recommendation: D** (shaped by the owner: "allow the iteration which is zero cost", with length and indexing as runtime scans you write out). A C string is one i32 inside the code as well as at the boundary, it passes through at no cost, and every scan is a call in the source.

```poll
id: ffi-cstr
A: A cstr(p) library function, and write the zero by hand: "abc\x00"
B: cstr(p), and a c"abc" literal with a zero after it
C: *[!]T as a full pointer kind, with .len and indexing that scan
D: *[!]T as a read-only pointer you iterate; cstr_len and cstr are explicit scans (recommended)
```

## 5. What does a pointer from the host become? (level 2)

A C signature says less than an Encantis one: `char*` may be one char, a string or `NULL`. An import has to say which, and S2 checks what it says.

```ents
import "env" (
  "get_config" func get_config() -> ?*Config          // may be NULL
  "read" func read(fd: i32, buf: []mut u8) -> i32    // C's (char*, size_t): one slice
  "name_of" func name_of(id: u32) -> [*]u8            // no length: cstr() it
)
```

| | A. Say what C means | B. A, plus lengths from another parameter | C. Plain addresses |
|---|---|---|---|
| `T*`, never NULL | `*T`, checked for extent | the same | `u32`, cast in `unsafe` |
| `T*` or `NULL` | `?*T` | the same | `u32` |
| Pointer then length | `[]T`: two params already | the same | two `u32`s |
| Length elsewhere | `[*]T`, then `(p, n)` checked | `buf: [*]u8 by n` checked at the call | by hand |
| Cost to implement cleanly (Rust) | None beyond §9 | Medium: a dependent parameter form | None, but every use is `unsafe` |

**Recommendation: A.** It is §9 as decided, with nothing added. A slice already matches C's `(pointer, length)` pair wherever they are adjacent, which they usually are. A length elsewhere is rare enough for `(p, n)`, which is checked where it is made.

```poll
id: ffi-host-ptr
A: Write what C means, *T, ?*T, []T or [*]T, checked as §9 says (recommended)
B: Also let a pointer take its length from another parameter
C: Imports take and give plain u32 addresses
```

## 6. Out-pointers and errnos (level 2)

WASI returns an errno and writes its real result through a pointer. A variable has no address, so today the pointer is a static `mut` cell. If [pointers Q4](pointers.md#4-a-mut-literal-in-a-function-is-one-static-cell) moves `mut` cells to `data`, each out cell needs a `data` declaration or an `alloc`.

```ents
type Errno = brand u16
data fd_out: *mut i32 = mut 0        // or alloc(i32, 1), or mut 0 in the body today

func open(dir: i32, path: []u8) -> (fd: i32, err: Errno) {
  err = path_open(dir, 0, path, 0, 2, 0, 0, fd_out)
  fd = fd_out.*
}
let (fd:, err:) = open(3, "notes.txt")
```

| | A. Cells, and wrappers with several results | B. `&x` of a variable | C. An `out` parameter on imports |
|---|---|---|---|
| Writing the call | a cell, then a wrapper returning `(value, err)` | `path_open(..., &fd)` | `let (err, fd) = path_open(...)` |
| How it compiles | as written | the variable moves to a stack frame in memory | the compiler passes a scratch cell and loads it after |
| Variables in registers | always | not when `&` is taken | always |
| Cost to implement cleanly (Rust) | None | High: a shadow stack and escaping locals | Medium: one rewrite at import calls |

An errno is best a `u16` or a `brand u16`, not an enum. §9 checks an enum's tag at the boundary, so a newer host's new error code would trap.

**Recommendation: A.** Wrapping each WASI call once, in a library, is what C programs do too, and the wrapper's multi-value result is the clean shape. Option C is the tidiest if this turns out to be common; it can be added later without breaking anything.

```poll
id: ffi-out
A: Out cells and small wrappers with several results (recommended)
B: Allow &x of a variable, spilled to a stack frame
C: An out parameter mode for imports, returned as an extra result
```

## 7. Callbacks and function values (level 2 says none; level 3 needs them)

`qsort`'s comparator, an event handler, a `void*` with a callback. Encantis has comptime function parameters: `sort` in `lib/sort.ents` takes its comparison at compile time and costs nothing. There is no run-time function value.

| | A. None | B. Exports as callbacks | C. Run-time function values |
|---|---|---|---|
| Give C or JS a function | export it; the host calls it by name | `&on_click` is the table index of an exported function | any function, as a value |
| Encantis calls one | no | no | `f(x)`, an indirect call |
| What's added | nothing | a table of exported functions | a function type, `call_indirect`, a table, wasm2c's funcref tables |
| Under S2 | nothing new | an index the host can't forge into a call | a value loaded from memory checked as a table index |
| Cost to implement cleanly (Rust) | None | Medium | High |

**Recommendation: A.** Level 2 has no callbacks, and the hosts Encantis meets can call an export by name. `void*` user data becomes a `u32` the host hands back. B is the first step if a real C library needs it.

```poll
id: ffi-callback
A: None: comptime function parameters, and exports the host calls by name (recommended)
B: Exported functions can be passed to the host as table indexes
C: Run-time function values with funcref tables
```

## 8. Host references for JavaScript (level 2 or 3)

The audit removed `type Canvas = host` (externref): no real program used it. The browser games import nothing at all: they write commands into a buffer that JavaScript reads with a `DataView`.

```ents
type Canvas = brand u32                // the host keeps the objects; Encantis holds an id
import "dom" "fill" func fill(c: Canvas, x: f32, y: f32, w: f32, h: f32)
```

| | A. Still removed | B. Back, as it was | C. Back, redesigned with tables |
|---|---|---|---|
| A JS object | an id, `brand u32`, into the host's own array | an `externref`, in registers only | an `externref`, storable through a table index |
| Freeing | the host's array, by hand | the engine's GC | the engine's GC, and table slots by hand |
| wasm2c and `encantis lib` | plain numbers | skipped by the FFI layer | skipped by the FFI layer |
| Cost to implement cleanly (Rust) | None | Medium: about 450 compiler lines and the boundary null checks | High |

**Recommendation: A.** An id with a brand is typed, works in memory, and costs nothing in wasm2c. Revisit when a program needs the engine's GC.

```poll
id: ffi-externref
A: Still removed: use brand u32 ids into a host table (recommended)
B: Bring host types back as they were
C: Bring them back, redesigned to be storable through tables
```

## Considered and not asked

- **64-bit integers in JavaScript.** A `u64` or `i64` crosses as a `BigInt`, and a `u128` as two. That is wasm's rule, not Encantis's.
- **Export names.** An export keeps its name as written, and `export "name"` renames. That already covers C's and JS's conventions.
- **Reading C headers.** Generating imports from a `.h` is a tool, not a language feature, and only pays at level 3.
- **Ownership.** Who frees what C hands over is the program's business. Encantis's memory can't hold C's pointers, and C sees Encantis's as offsets.
