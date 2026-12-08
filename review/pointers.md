---
title: "Review: pointers and slices"
description: The Encantis pointer model and its rules, all decided on 2026-12-08.
---

# Pointers and slices

*Every question on this page is decided. The owner's votes and comments stay with each decision's record in [type-system.md §5.16](../docs/design/type-system.md#516-the-pointer-model).*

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

¹ A counted array additionally stores a four-byte count once per array, just before its first element, plus any padding required for element alignment.

Optional forms (decided 2026-12-08, [addresses and memory](memory.md)):

| Type | Meaning | None is | Size in memory |
|---|---|---|---:|
| `?*T` | Tagged optional pointer | a flag beside the address | 5 B |
| `!*T` | Nullable pointer | address zero | 4 B |
| `?[]T` | Optional slice | both words all ones, a pair no slice can be | 8 B |

Every address, zero included, is a valid `*T`.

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
- `!`: zero is special: the end of a terminated array, or none for a nullable pointer.
- `?`: optional.
- `mut`: writable access.

Types compose naturally: `[N]T` is an array value, `*[N]T` points to that array, and `?*[#]T` is an optional pointer to a counted array.

Extent, mutability, and optionality are independent concepts. Read-only does not mean immutable, and absent does not mean empty.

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
- **A host pointer is one of the six types,** as C means it: `*T`, `!*T` where C may pass `NULL`, `[]T` for a pointer and a length side by side, `*[!]T` for a C string, `[*]T` for anything else.
- **`&xs[i]` and `xs[a..b]` follow `xs[i]`** (a proof never changes a type): their plain types, and unproven only under `if let` or `??`.
- **`if let` on an index tests the index only,** and binds the element's type, optional or not: `if let k = kids[i]` on a `[]?*Node` gives `k: ?*Node`.

Decided with the last four questions (2026-12-08):

- **Only `data` declares a `mut` cell.** A `mut` literal in a function is an error: use `data` for a static cell, `alloc` for scratch.
- **Pointers compare by identity within one type,** `==` and `!=`; only `[*]T` is ordered. Anything else goes through `as u32`.
- **All four range forms stay:** `xs[a..b]`, `xs[a..]`, `xs[..b]`, `xs[..]`.
- **Moving a many-pointer counts elements:** `p + n` moves `n` elements, as `p[n]` indexes.
- **Type views keep their source's extent.** `s.u32` on a `[]u8` of length `n` is a `[]u32` of `n / 4` (rounded down); on a `*u64` it is a `*[2]u32`; on a `[*]u8` it is a `[*]u32`, unchecked. So `ptr.u32[i]` in a hash function is proven or checked like any index, with no `unsafe` and no `as`. A view is as mutable as its source, may be unaligned, and only views a type with a known byte representation: fixed-width integers, `f32`, `f64`, and structs, tuples and arrays of them. Not `bool`, ranged integers, enums, pointers or optionals.
- **Optional pointers** (2026-12-08): `?*T` is a tagged optional, and making one from any `*T` keeps the value; `!*T` is a nullable pointer, one word, with 0 as none, as in C and hand-written WAT. `!` means zero is special, as in `*[!]T`. Converting into `!*T` is written out and traps on address 0. Use `!*T` for C, hosts and compact storage, `?*T` otherwise.
- **Mutable forms:** `*mut T`, `*mut [N]T`, `[]mut T`, `*mut [#]T` (its elements, never its count) and `[*]mut T`. `*[!]T` is the one read-only exception.

Decided earlier: arrays of arrays are nested, `[N][M]T`; pointers are valid by construction (S2), checked where they're born and when loaded from memory; every address, 0 included, is a valid pointer (2026-12-08, replacing "never 0"; [addresses and memory](memory.md)); `*T` means "not written through this pointer", not "unchanging"; `*[!]T` is iterated, with explicit `cstr_len` and `cstr` scans ([FFI](ffi.md)).
