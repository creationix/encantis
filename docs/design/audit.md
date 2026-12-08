# Design note: the language audit, phase A

**Status:** decided by the owner, 2026-12-04. This is phase A of the simplification audit (#367): a scan of what real code uses, and a multiple-choice decision on every candidate. Phase B is the feature-by-feature review. The removals are made in the Rust compiler (#293), along with the migration of the examples and Monkey Fist, not in the TypeScript compiler. The type system is decided separately, in [type-system.md](type-system.md).

## How usage was counted

Every file was parsed with the compiler's own `parse()` (origin/main 0151cc54), and the AST was walked. Forms the AST doesn't tell apart were counted with grep. There are three corpora:
- **real:** `examples/` without `examples/types`, plus `lib/`. 59 files.
- **demo:** `examples/types/`. 38 one-feature showcases, which behave like spec examples.
- **MF:** Monkey Fist's `encantis/src`, without its copy of `lib/`.

Counts below are real / MF.

## Decisions

### Removed

| Feature | Use (real / MF) | Notes |
|---|---|---|
| Host types: `type X = host`, `?X` | 0 / 0, 2 demo files | About 416 reference lines and 450 compiler lines, plus the null checks at the boundary (`nonNullSlots`, `$__export_` wrappers, the start function). Redesign them when a program needs `externref` |
| `*[?]T` | 0 / 0, 1 demo | Half-built: its `.len` and indexing are refused. **Returned in a smaller form (2026-12-08, pointers review):** `*[#]T`, a stored form of a slice: `.len`, `for` and an explicit `s[..]`, no indexing of its own ([type-system.md §5.16](type-system.md#516-the-pointer-model)) |
| `*[!]T` as it was | 0 / 0, 8 demo | **Returned in a smaller form (2026-12-05, FFI review):** `*[!]T` is a read-only, one-i32 pointer to elements ending in a zero `T`. `for c in s` and `for i, c in s` walk it to the zero at one compare per element. There's no `.len` and no indexing: `cstr_len(s)` and `cstr(s) -> []T` are explicit scans. `c"abc"` is one. Loading one from memory costs S2's single compare, and under `--checks none` each loop step also checks the end of memory. See [review/ffi.md](../../review/ffi.md), question 4 |
| `[NxM]T` | 1 (blake2b) / 0 | Redundant: `[N][M]T` is packed nested arrays (type-system.md §5.5) |
| `[_]T` | 0 / 0 | |
| `.wid` | 0 / 0 | Equal to `sizeof(T)` |
| Named arguments and `x:` shorthand in calls | 0 / 0 | Only tuple and struct literals, and constructors, take names. §1.5's rule that `clz(b:u32)` is a named argument goes, so `f(b:u32)` is a typed literal again |
| An integer constant as a plain pointer | about 30 `= 0` placeholders in MF | An integer becomes an address only through `as`, and the written `0` is only the none of an optional. This removes two exceptions: a fill's "a number fills no pointers" rule, and `?*T` taking `4 - 4` as none while `?[]T` needs a written `0` |
| Saturating `+\| -\| *\|` and their compound forms | 0 / 0 | |
| `b"…"`, octal `0o`, `\u{}` escapes | 0 / 0 | `x"…"` stays (63 test vectors) and so does `0b` |
| Templates | 3 / 0 | All three are WASI iovecs, which `&["Hi ", name, "!"]` writes exactly |
| `int(N)` / `float(N)` | 0 | Productions that exist only to report an error. Removing them frees the keywords |
| Anonymous `test` | 0 / 0 | A test needs a name |
| `=>` bodies on `if`, `elif`, `else` and loops | 0 / 0, 1 demo | Only functions take an arrow body |
| `def x: T = v` | 0 / 0 | `def x = v:T` has 48 uses |
| `set` and `set x = v` | 4 / 8 (all patterns) | Pattern assignment, `(a, b) = v`, replaces `set` |
| `let a, b =` without parentheses | 0 / 15 | `let (a, b) = v` is the one spelling |
| `let x: T` and `global x: T` with no value | 0 / 0 | Every `let` and `global` takes a value; named results aside, the zero-default rules go |
| `memcpy` | 9 / 4 | A range copy, `dst[0..n] = src[0..n]`, takes run-time lengths and is checked as a span (type-system.md §5.12) |
| `match` | 4 / 7 | `if`/`elif` and `if let` with variant patterns (`if let Rgb(r, g, b) = c`, `elif let`) cover its uses. Its arm exits and unimplemented patterns go with it |
| `i128`, `i256`, `i512` | i128 in `math/builtins.ents` only; the others in tests only | `u128`, `u256` and `u512` stay: crypto uses them |
| `sizeof data` | 0 / 0, 5 demo tests | A builtin such as `heap_base()` can return if needed |
| `memory N M`, with a maximum | 0 / 0 | `memory` and `memory N` stay |

### Restricted

- **`defer` takes a call.** All 128 real `defer`s are calls (110 are `.reset(mark)`), and the reference says so.
- **Nested functions keep what is used.** A nested function captures its function's variables and writes them back: the captures are passed in registers, and the written ones come back as extra results, so it costs nothing. It can call itself, and siblings declared before it.

  These go:
  - mutual recursion between siblings, with the reference's fixpoint rule for captures;
  - nesting inside a nested function;
  - passing a nested function as a comptime argument.

  Monkey Fist's 16 nested functions need none of these.

### Kept

- **Enums:** 0 real / 26 MF (21 unit-only, 5 with payloads). They are reviewed in phase B.

### Recursion under `--checks none`

The decision of type-system.md §5.12 stands: under `--checks none`, unbounded recursion is refused. A correction: Monkey Fist does recurse. `search` and `deepen` (hex.ents, square.ents), `visit` (metrics.ents) and `step` (hexbuild.ents) are recursive depth-first searches, written as nested functions. For a native build with no checks, they become explicit worklists. Other modes accept recursion as today.

## Migration for Monkey Fist

These are the changes this audit asks of Monkey Fist, for the migration step:
- Pointer globals with a `= 0` placeholder (hexbuild.ents:222–249, weave.ents:200–212) become `?*T`, or get a real first value.
- `let a, b =` becomes `let (a, b) =` (15 uses), and `set (a, b) =` becomes `(a, b) =` (8 uses).
- `match` (7 uses) becomes `if`/`elif let`.
- `memcpy` (4 uses) becomes range copies.
- The four recursive searches become worklists, for a native build with `--checks none`.
