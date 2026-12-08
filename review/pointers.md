---
title: "Review: pointers and slices"
description: The Encantis pointer model, decided on 2026-12-08, and four open questions about pointers.
---

# Pointers and slices

## The model

*Decided by the owner on 2026-12-08. It is the design the Rust compiler follows, and will open the reference's pointers chapter.*

Encantis is a **register-first systems language with explicit memory and predictable costs**.

Values live in logical registers; addressable data lives in linear memory. Pointers bridge those two worlds. Encantis provides linear-memory confinement in safe code, provided unsafe code and the embedder uphold their contracts, without requiring ownership, borrowing, garbage collection, or lifetime tracking.

### Pointers and slices

The key distinction between pointer types is **where the extent comes from**.

| Type | Meaning | Extent | Size |
|---|---|---|---:|
| `*T` | Single-value pointer | One element | 4 B |
| `*[N]T` | Fixed array pointer | Compile-time constant | 4 B |
| `[]T` | Slice | Accompanying length | 8 B |
| `*[#]T` | Counted array | Stored count | 4 B¹ |
| `*[!]T` | Terminated array | Terminating zero | 4 B |
| `[*]T` | Many-pointer | Unknown | 4 B |

¹ A counted array additionally stores a four-byte count once per array, plus any padding required for element alignment.

These types represent different memory layouts and computational costs, not merely different interfaces to the same data.

A counted array becomes a slice through explicit, validated conversion. A terminated array supports checked iteration and explicit scanning. A many-pointer requires unsafe access or explicit construction of a validated extent.

### Reading the syntax

A leading `*` points to a memory object whose extent is fixed by its type or determined from its stored representation. The bracket forms `[]T` and `[*]T` describe sequences with an accompanying length or no known length, respectively.

The notation forms a small vocabulary:

- `*`: address.
- `[N]`: fixed extent.
- `[]`: dynamic extent.
- `[*]`: unknown extent.
- `#`: stored count.
- `!`: stop at zero.
- `?`: optional.
- `mut`: writable access.

Types compose naturally: `[N]T` is an array value, `*[N]T` points to that array, and `?*[#]T` is an optional pointer to a counted array.

Extent, mutability, and optionality are independent concepts. Read-only does not mean immutable, and absent does not mean empty.

Branded tables use their brand as the index type without changing representation. A plain `u32` brand gives a slice, such as `[RopeId]Rope`; a ranged brand gives a fixed array, such as `[Slot]u32` where `Slot = brand u32#8`.

### The safety model

**Memory is untrusted. Register values are validated. Proofs eliminate redundant checks.**

Encantis validates values crossing from memory into registers, then uses their established invariants to avoid unnecessary runtime checks.

Most programs need only `*T`, `*[N]T`, and `[]T`. The remaining pointer types provide specialized control over storage representation and interoperability.

The guiding principle is simple: **make representation explicit, abstraction inexpensive, and computational costs visible.**

## Decided

Decided by the owner on 2026-12-08, with the model above ([type-system.md §5.16](../docs/design/type-system.md#516-the-pointer-model)):

- **`[*]T` stays** as the one pointer with no known extent: indexed or moved only in `unsafe`, or made into a checked slice with `p[0..n]`.
- **A none `?[]T` is distinct from an empty slice.** Absent isn't empty, and it costs nothing, since no plain pointer is 0.
- **Counted arrays are back, spelled `*[#]T`, as a stored form of a slice.** `.len` reads the count; `for` and `s[..]` read and check it once and work on the slice that gives; there is no `s[i]`. The conversion to a slice is always written, `s[..]`.
- **A host pointer is one of the six types,** as C means it: `*T`, `?*T`, `[]T` for a pointer and a length side by side, `*[!]T` for a C string, `[*]T` for anything else.
- **`&xs[i]` and `xs[a..b]` follow `xs[i]`** (a proof never changes a type): their plain types, and unproven only under `if let` or `??`.
- **`if let` on an index tests the index only,** and binds the element's type, optional or not: `if let k = kids[i]` on a `[]?*Node` gives `k: ?*Node`.

Decided earlier: arrays of arrays are nested, `[N][M]T`; pointers are valid by construction (S2), checked where they're born and when loaded from memory; a plain pointer is never 0; `*T` means "not written through this pointer", not "unchanging"; `*[!]T` is iterated, with explicit `cstr_len` and `cstr` scans ([FFI](ffi.md)).

## 1. A `mut` literal in a function is one static cell

`mut [0:u32]` in a function is one writable cell for its place in the source, kept across calls like C's `static`. It looks like a fresh buffer, and isn't:

```ents
func bump() -> u32 {
  let c = mut [0:u32]     // not zeroed on the second call: bump() is 1, then 2
  c[0] += 1
  return c[0]
}
```

| | A. Keep the static cell | B. Only in `data` | C. Re-initialize each time |
|---|---|---|---|
| `let c = mut [0:u32]` in a function | one shared cell | error: use `data` or `alloc` | the same cell, zeroed each time |
| What you see is what you get | No | Yes | Partly |
| Hidden cost | none | none | a fill per evaluation |

**Recommendation: B.** `data` already names a static cell, and `alloc(T, n)` gives scratch memory. Constant literals, `&[1, 2, 3]` and strings, stay where they are.

```poll
id: ptr-mut-literal
A: Keep mut literals in functions as static cells
B: Only data declares a mut cell; in functions use data or alloc (recommended)
C: Keep them, re-initialized on each evaluation
```

## 2. Which pointers compare, and how?

Today any two pointers compare with all six operators, as addresses: `*u8 < *u32` is accepted.

| | A. All six, any two | B. `==`, `!=` on one type; order on `[*]T` | C. `==`, `!=` only |
|---|---|---|---|
| `a == b`, both `*Node` | yes | yes | yes |
| `p == q`, `*u8` and `*u32` | yes | error: cast one | error |
| `p < end`, many-pointers | yes | yes | `as u32` |

**Recommendation: B.** Identity is common and safe; comparing pointers to different types is almost always a mistake; ordering means something for a many-pointer walk. Two equal literals may or may not share an address.

```poll
id: ptr-compare
A: All six comparisons between any two pointers
B: == and != between pointers of one type; ordering only on [*]T (recommended)
C: == and != only; order through as u32
```

## 3. Are the short range forms worth keeping?

`xs[a..b]`, `xs[a..]`, `xs[..b]`, `xs[..]`. Real code uses `[..]` for whole fills and copies (`state[..] = iv`), and `[..b]` mostly in tests (`digest[..32]`). `s[..]` is also how a counted array becomes a slice.

| | A. Keep all four | B. Drop `[..b]` | C. Drop `[..b]` and `[..]` |
|---|---|---|---|
| `digest[..32]` | as is | `digest[0..32]` | `digest[0..32]` |
| `state[..] = 0` | as is | as is | `state[0..state.len] = 0` |

**Recommendation: A.** Each form is a line of grammar and nothing in the checker, and `[..]` is now needed for counted arrays anyway.

```poll
id: ptr-range-sugar
A: Keep all four range forms (recommended)
B: Drop [..b]: write [0..b]
C: Drop [..b] and [..]
```

## 4. Does moving a many-pointer count bytes or elements?

Today `p + n` on a `[*]T` moves `n` bytes, while `p[n]` is `n` elements on. It's all `unsafe` code, where a unit mistake hurts most.

| | A. Bytes, as today | B. Elements, as C and Zig | C. No arithmetic |
|---|---|---|---|
| `p + 1` on a `[*]u32` | 1 byte on | 4 bytes on | error: `&p[1]` |
| Agrees with `p[i]` | No | Yes | Yes |
| A byte offset | `p + off` | through `[*]u8` | through `as u32` |

Under any option, subtracting pointers isn't an operation, and a many-pointer to a zero-sized type can't be moved.

**Recommendation: B.** One unit for a many-pointer, whether it's indexed or moved.

```poll
id: ptr-arith-unit
A: Keep byte arithmetic on [*]T
B: p + n moves n elements, as p[n] does (recommended)
C: No arithmetic on pointers: use &p[n], or cast through u32
```
