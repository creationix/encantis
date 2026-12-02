# Porting the Encantis compiler from TypeScript to Rust

Issue #290 is the brief. This file holds the conventions every part of the port follows, so that parts written apart fit together.

## Aim

Correct behaviour, as the spec pins it (`spec/*.md`, the marked regions of `docs/encantis.md`), the same diagnostics (text, order, position) and the same generated code as the TypeScript compiler in `packages/compiler/`. The owner cares more about correct behaviour than about byte-identical wasm: where the two part, take the correct one and list the difference in `crates/DIVERGENCES.md`.

The way there is a faithful port: the same functions, in the same order, with the same names (snake_case), doing the same thing, comments carried over. Do not redesign while porting; a behaviour you think is a bug is ported as it is and noted in `crates/DIVERGENCES.md` unless the reference calls it a known bug.

## Layout

- `crates/encantis-compiler` (lib `encantis_compiler`): one Rust module per TypeScript file of `packages/compiler/`: `ast.rs`, `types.rs`, `utils.rs`, `wide_int.rs`, `parser/` (replaces `encantis-grammar.ohm`, `encantis-actions.ts`, `parser.ts`), `checker/`, `instances.rs`, `data_pack.rs`, `codegen/`, `loader.rs`, `position.rs`, `comments.rs`, `formatter.rs`, `meta.rs`, `queries.rs`.
- `ast_any.rs` has no TypeScript file: it is the node of any kind (`AnyNode`) for the code TypeScript writes over `node: unknown`, and `cloneAst`.
- `checker/` is laid out by line range of `checker.ts`; `checker/mod.rs` says how, how one module's checker reaches another's (`CtxId`, `with_ctx`), and the rules its signatures follow.
- `crates/encantis-cli`: the `encantis` binary.
- `crates/encantis-lsp` (lib `encantis_lsp`): the language server, one module per file of `packages/lsp/src/`. `serve.rs` is the server on no transport: `Server::handle(message)` gives the messages to send, and what the server reads that it is not given is its `Host` (`rpc.rs`, which also says how a handler waits for the client without a runtime). `stdio.rs` (the `stdio` feature) is `encantis lsp`. `text.rs` is a JavaScript string for the code written over `text[i]`.
- The core builds for `wasm32-unknown-unknown`: no `std::fs`, threads, processes or clocks in `encantis-compiler`, nor in `encantis-lsp` without its `stdio` feature; files are read through a trait (`loader.rs`).

## Conventions

- **Names.** `inferExpr` is `infer_expr`; a TS class method is a method of the same struct; a TS top-level function is a top-level `fn` in the module of the same file. Keep the TS parameter order. A field `type` is `ty`, `mut` is `mutable`, `else_` stays.
- **Strings.** `ast::Str` (`Rc<str>`) for names and text that is kept; `&str` for parameters; `String` while building.
- **Numbers.** A TS `bigint` is `num_bigint::BigInt`. A TS `number` that is a source offset is `ast::Offset` (`u64`); a count or index made by the compiler is `usize`; a number read from source digits with `Number()`/`parseInt` (a size, a bound, `memory` pages) is `f64` in the AST, as in JavaScript. Printing a `number` as JavaScript does is `utils::js_number`.
- **AST nodes.** `ast.rs`. Nodes are shared with `Rc` (`P<T>`) and immutable but for `mutable`/`data_id` (`Cell`). Every node has an `id: NodeId`; a table TS keys by node (`Map<AST.Expr, T>`, `WeakMap`) is a `HashMap<NodeId, T>`. Where TS shares one object between two places, share the `Rc`; where TS makes a copy (`{ ...node }`, a clone for an instance), make a new node with `fresh_id()`.
- **Resolved types.** `types::Ty` is `Rc<ResolvedType>`. A table TS keys by a type's identity is keyed by `Rc::as_ptr`; `a === b` on types is `Rc::ptr_eq`. Never rebuild a type where TS passes the same object on: identity is observable (`RECOVERY`, memo tables).
- **`T | undefined` / `T | null`** is `Option<T>`. A TS union of node kinds is an enum.
- **Order.** Output must not depend on hash order. A TS `Map` or `Set` that is ever iterated is an `indexmap::IndexMap` / `IndexSet` (insertion order, as in JS; note that deleting from a JS Map and inserting again moves the key to the end: use `shift_remove`). One that is only looked up may be a `HashMap`. Take all four from `crate::hash`, not from `std` and `indexmap`: the same maps with a fast hash in place of SipHash, made with `default()`. Only the maps other crates build and hand in (the loader's modules, the modules of `typecheck_program`) keep the standard hasher.
- **Errors** carry offsets; line and column are worked out at the edges (`position.rs`): columns count UTF-16 code units, as JavaScript string indices do, and the offsets themselves are **UTF-16 code unit offsets into the source**, exactly as in TS, so that every recorded offset and every `L:C` inside a message matches. The parser converts once; `utils` has the helpers.
- **Floats.** JavaScript semantics: `f64` arithmetic, `Math.fround` is `as f32 as f64`. Number-to-text is `utils::js_number` (JS `String(n)`).
- **Recursion.** TS relies on a deep JS stack and catches `RangeError` in places. Keep recursion; the CLI runs the compiler on a thread with a large stack, and limits (`MAX_NESTING`) are ported as they are.
- **No `unsafe`.** No panics on user input: a TS `throw` that is caught somewhere is a `Result`; one that is an internal invariant is `unreachable!`/`panic!` with the TS message.

## Checking the port

`bun packages/cli/src/cli.ts` is the oracle: `ast`, `check --json`, `compile`, `wasm`. Compare against it, on `examples/`, `lib/`, `packages/compiler/tests/fixtures/` and the spec blocks, rather than trusting a reading of the code.
