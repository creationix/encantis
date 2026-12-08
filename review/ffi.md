---
title: "Review: FFI, WASI and C"
description: How much Encantis cares about calling existing interfaces, WASI and C libraries, decided on 2026-12-08.
---

# FFI, WASI and C

Encantis has mostly talked to hosts written for it. Existing interfaces, WASI and C libraries, bring C's struct layout, alignment, zero-terminated strings, out-pointers, callbacks and `void*`. The owner decided how far Encantis goes, on 2026-12-08.

## The principle

> "Level 2 generally, unless where it conflicts with other Encantis core principles. In general Encantis should enable to do anything you would do with hand-written WAT, but with much better tooling and experience." (the owner, 2026-12-08)

## Decided on 2026-12-08

- **Level 2: a C-shaped ABI** for WASI-like interfaces: C layout where a type asks, aligned pointers, `(ptr, len)` strings, C strings, out-pointers and errnos. No callbacks, no linking, no shared memory with C.
- **C layout is a marker on the type:** `type Fdstat = extern (filetype: u8, flags: u16, rights_base: u64, ...)` is laid out as wasm32's C (24 bytes here). Other structs stay packed.
- **`data`, cells and allocations start aligned to their type,** up to 8. Fields of packed structs stay packed, so an import that needs an aligned pointer checks it where it crosses.
- **Out-pointers are `data` cells or allocations,** and each WASI call is wrapped once, in a library, as a function with several results: `func open(...) -> (fd: i32, err: Errno)`. An errno is a `u16`, so a newer host's new code doesn't trap. An out-value is read only when the call succeeded.
- **No run-time function values** for now: comptime function parameters, and exports the host calls by name. Exports as table indexes, or function values, can come later.
- **No host references** for now: a JavaScript object is a `u32` id into the host's own table. They may come back when a program needs the engine's GC.

## Decided earlier

- **The boundary is checked** (S2, [type-system.md §9](../docs/design/type-system.md#9-what-makes-it-sound)): export parameters and import results are validated recursively, as loads from memory are. A C pointer that may be `NULL` is a `!*T`, a nullable pointer with 0 as none (2026-12-08).
- **A host pointer is one of the [six pointer types](pointers.md#the-model)** (2026-12-08): `*T`, `!*T` where C may pass `NULL`, `[]T` for a pointer and a length side by side, `*[!]T` for a C string, `[*]T` for anything else, made into a slice with a checked `p[0..n]`.
- **C strings are `*[!]T`** (2026-12-05): a read-only, one-i32 pointer you iterate to the zero; `cstr_len(s)` and `cstr(s) -> []T` are explicit scans; `c"abc"` is a `*[!]u8`. Under `--checks none` each step checks the next element fits in memory.
- **One memory,** and **no function values at run time:** a function is given at compile time, to a comptime parameter.
- **The native library is a sandbox.** `encantis lib` gives C a module with its own memory; a slice is two offsets into it, never a C pointer. C layout matters only for memory someone else reads in place: a WASI host, JavaScript through a `DataView`, or C compiled to wasm.
