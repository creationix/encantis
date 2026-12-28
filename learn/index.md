---
image: /site/share.png
---
# Learn Encantis

Encantis is a better wasm: a small language for writing WebAssembly modules, designed from wasm's instructions up. You write functions, types and data. The compiler checks them and turns them into a module that does exactly what the source says and nothing more: no runtime, no garbage collector, no allocation you didn't write. Each construct is the instruction you'd write by hand:

| Encantis | wasm |
|---|---|
| `a + b`, `a / b` on `u32` | `i32.add`, `i32.div_u` (`i32.div_s` on `i32`) |
| `s: []u8` | two `i32` parameters: the address and the length |
| `p.y`, with `p: *Point` and `Point = (x: f32, y: f32)` | `f32.load offset=4` |
| `s[i] ?? 0`, with `s: []u32` | `i32.lt_u` against the length, then an `if` and an `i32.load` |
| `break when c`, with `c: bool` | `br_if $break` |
| `x.f(a)`, `larger(a, b)` of a [generic](comptime.md) `larger` | a plain `call` |
| `max(a, b)` on `i32` | `i32.gt_s` and a `select` |
| `big to u32`, `f within i32`, with `big: u64`, `f: f64` | `i32.wrap_i64`, `i32.trunc_sat_f64_s` |

Each chapter ends with what its constructs compile to, and [Encantis and wasm](wasm.md) has the whole map, both ways.

It's for the code where size and speed matter and where you'd otherwise reach for C, Rust or hand-written WebAssembly text. That includes a game's inner loop, a hash or a cipher, a parser, or the compute core of an app that runs in the browser and natively. A host calls what the module exports, in JavaScript or through WASI. [Encantis and Blood](../devlog/blood.md) compares the two, and says when a wasm module is the thing you are writing.

## How this guide works

Each chapter builds on the last, and each example is a whole program you can paste into a file and run. Most end with a `test` block that says what the code computes. `encantis test` runs it, and the site runs every example in this guide against the compiler, so they stay correct.

1. [A first program](first-program.md): install, write, test, run, and look at what it became.
2. [Values and types](values.md): integers of every width, floats, booleans, and how they convert.
3. [Control flow](control-flow.md): `if` as a value, loops, choosing among values.
4. [Functions](functions.md): parameters, tuples, early returns, nested functions.
5. [Memory, pointers and slices](memory.md): `data`, pointers that are read-only unless they say `mut`, slices, and indexes the compiler proves.
6. [Structs, tuples and enums](structs.md): values made of values, held in registers.
7. [Comptime](comptime.md): functions and types with compile-time parameters, compiled once for each.
8. [Modules and the host](modules.md): programs of several files, imports, exports, WASI and JavaScript.
9. [Testing and tools](testing.md): tests, the formatter, the editor, and building for release.

Appendix: [Encantis and wasm](wasm.md) maps each type, operator and statement to the WebAssembly instructions it compiles to, and each wasm instruction back to how you write it. Read it beside any chapter, or first if you already know wasm.

The guide teaches. [The reference](../docs/encantis.md) is the complete, precise description of the language: every rule, with what's accepted, what's refused and what each construct compiles to. When the guide simplifies, the reference is right.

Encantis is pre-1.0. The language still changes between releases, and the [devlog](../devlog/) says what changed and why.
