# The compiler in Rust

**Status:** work in progress. The compiler under `crates/` grows beside the TypeScript one in `packages/`, which stays the released compiler until the Rust one passes the whole spec ([the second attempt](../../devlog/rust.md), [the rules of the rewrite](../../devlog/rewrite-rules.md), [TS-isms](ts-isms.md)). This page says how it is built and how it is checked, so that a milestone can be picked up from here.

## What it does today

Programs of numbers and booleans go all the way: functions, `def` and `global`, `let`, assignment, `if`/`elif`/`else` as statements and values, `while`, `loop`, `do`, `for i in n`, `break`/`continue`/`return` with `when`, `assert`, inline `test` blocks, casts (`as`, `to`, `asbits`, `within`, `:`), the float and bit builtins, literal types and exact constants. Everything else is one diagnostic, `X is not supported by the new compiler yet`, and no module: never a wrong answer.

`cargo run --release -p encantis-tools --bin spec` prints how much of the spec passes, file by file.

## The crates

| crate | what it is |
|---|---|
| `crates/core` | The compiler: source text in, diagnostics and a wasm module out. No files, threads or clock, so it builds for `wasm32-unknown-unknown` and the editor can run it. |
| `crates/cli` | `ents`, the command line (`check`, `compile`, `wasm`, `test`), and the test runner on `wasmtime`. The binary is named `encantis` at the flip. |
| `crates/tools` | The spec runner, the ratchet, the comparison with the TypeScript compiler, the no-panic test. |

Still to come: `crates/lsp` (the language server as a value: a message in, messages out) and `crates/web` (the wasm shell for the editor).

## The passes

Each pass is a function from one value to the next. Nothing is recorded in side tables to be undone, and nothing is asked twice.

1. **Syntax** (`core::syntax`). A hand-written lexer and recursive-descent parser give one tree in arenas, with typed ids (`ExprId`, `StmtId`, `TypeId`) and a span on every node. Brackets and prefixes nest at most 128 deep and an expression's tree at most 2000, so every later walk may recurse.
2. **Checking** (`core::sema`). Names are resolved, types and constants evaluated, and bodies checked, in the order the reference gives errors in: declarations, then `def`s and globals in source order, then signatures, then bodies. The result is a typed tree (`sema::hir`) in which every name is the thing it names, every implicit conversion is a node of its own, and every constant is folded. Lowering reads no type rule.
3. **Lowering** (`core::lower`). The typed tree becomes a tree of wasm instructions (`core::wasm::Instr`), folded as wasm text is. What is decided here is only which instructions say it: where a narrow integer is normalized, which form a loop takes.
4. **Writing** (`core::wasm`). `emit` writes the binary with `wasm-encoder`; `wat` prints the same tree as text in the reference's style. Labels are names in the tree and depths in the binary.

### Types and literal types

A type is an interned id (`TyId`); two types are the same type when their ids are equal. An expression's type is `Ty::Is(type)` or `Ty::Lit(values)`: a literal type keeps every value it can be, of one kind, until it meets a concrete type (reference 3.3). The three rules are three functions: `settle` (a literal takes the type it meets, and every step of it has to fit), `arithmetic`/`agree_set` (operands agree on one of their types by widening, never on a third), and `coerce` (a destination only widens). A constant does not wrap: `fold` computes exactly and refuses what does not fit.

### Narrow integers

An integer narrower than 32 bits lives in an `i32`. A variable holds it as the number it is; inside an expression its high bits may be stale. Lowering returns each instruction with whether its value is normalized, and normalizes only where the high bits are read (reference 9.3): division, comparison, a shift right, widening, a call, a stored value.

### Definite assignment

The checker carries, through each body, which locals are assigned (`state`; `None` where control does not reach). A condition gives two states, one where it is true and one where it is false (`branches`), so that `&&`, `||`, `!`, `when` and `assert` each say what holds after them.

### What is not supported yet

`Diagnostic` has three severities: an error, a warning, and `Unsupported`. A program with an `Unsupported` diagnostic builds no module. A check that a later milestone decides is `Unsupported` where it would otherwise be an error the TypeScript compiler does not give: an integer narrowing that a range proof may accept, for one.

## How it is checked

- **The spec.** `crates/tools` reads the cases the TypeScript spec runner reads (`spec/*.md` and the marked regions of the reference, the tutorial and the devlog) and holds each to its expectation: the errors, in order; valid wasm; `same-wasm` twins byte for byte; every `test` run.
- **The ratchet.** `crates/tools/passing.txt` lists the cases that pass, each by its file and a hash of its source. `cargo test` fails when one of them stops passing. `spec --update` rewrites the list when more pass.
- **The TypeScript compiler.** `spec --cases | bun crates/tools/oracle.ts > oracle.jsonl` asks the TypeScript compiler about every case, and `spec --diff oracle.jsonl` compares: the same errors, at the same places, and for a module that builds, the same bytes. A difference is a bug of the Rust compiler or a decision; a decision is listed in `crates/tools/differs.txt` with why, and anything else fails CI.
- **Bad input.** `no_text_panics` feeds every case cut short and spliced, and programs nested as deep as text allows, through the whole compiler: an error, never a panic.
- **Limits.** `crates/tools/tests/limits.rs` holds each limit the compiler sets at its edge.

Heavy runs (a full build, the tests, the comparison) are made on a build machine, not on a laptop: the first build compiles `wasmtime`.

## Decisions

- **The binary is written directly.** There is no text stage and no assembler, so the limits that were wabt's are gone ([TS-isms 1](ts-isms.md)). One guard is left: a function's `if`s, `block`s and `loop`s nest at most 10000 deep.
- **A chain of `elif`s is one node.** `Instr::Chain` holds its tests in a row and is written as `if`s in `else`s in a loop, so a chain's length costs the compiler no stack and has one form.
- **The compiler's own locals are named by order**, `$__tmp_0`, `$__tmp_1`, after the locals the source declares ([TS-isms 2](ts-isms.md)).
- **No optimizer of its own.** The plain output is what a hand-writer emits. `-O` and `--release` stay binaryen's, added with the command parity milestone.
- **`wasmtime` runs the tests**, with a fresh instance and a fuel bound for each test.

## Milestones

1. This page, the crates, CI, the spec runner, the comparison, the no-panic test.
2. Scalars, functions, control flow, exact constants, inline tests.
3. Value types in registers: structs, tuples, fixed arrays, operand-driven inference over them.
4. Memory: pointers, slices, data layout, arrays through their address, range proofs.
5. Enums, optionals, brands.
6. Generics and generic types, checked once.
7. Modules, the host contract, `export def`.
8. Command parity: `wasm -O`, `--release`, sizes, source maps, `fmt`, `lib`; the corpus games build and pass.
9. The language server and the extension, desktop and web, on the wasm core.
10. The flip: release from Rust, repin goldens and `wat` blocks, freeze the TypeScript compiler as an oracle.
