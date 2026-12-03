# The new compiler

The Encantis compiler written again in Rust from the language's definition (issue #293), beside the port (`encantis-*`, issue #290). The reference ([`docs/encantis.md`](../docs/encantis.md)), the grammar ([`docs/grammar.md`](../docs/grammar.md)) and the spec blocks are what it is built to; the TypeScript implementation and the port are oracles it is compared with, not code it follows. [`docs/compiler-design.md`](../docs/compiler-design.md) is the design, with the questions for the owner (section 11) and the milestones (section 12). [`ents-QUESTIONS.md`](ents-QUESTIONS.md) gathers the reference's known bugs and the open issues to decide; [`ents-DIVERGENCES.md`](ents-DIVERGENCES.md) lists where the new compiler parts from the port, and why.

The port stays the one that is released, and the oracle, until the new compiler is at parity.

## Where it is

Milestone 1, the walking skeleton: the whole grammar is parsed into a lossless tree; integers, floats and bools, functions with one or several results, locals, `if`, `while`, `loop`, `break`, `continue`, `return`, `def`, globals, `memory`, exports, `assert` and tests go through checking, lowering, emission, validation and the test host. What the skeleton does not have yet (types, pointers, data, generics, imports, builtins, functions that share a name, ...) is an error that says so: `... is not supported by the new compiler yet`. No input is ever compiled into something other than what it says.

`cargo run -p ents-spec` shows how far it is, per spec file and per chapter of the reference.

## The crates

| crate | what it is |
| --- | --- |
| `ents-syntax` | Lexer, recursive-descent parser, lossless syntax tree (rowan), typed views of it, line index, syntax errors |
| `ents-sema` | The items and bodies of a module (`hir`, lowered from the tree by `lower`), names (`env`), types (`ty`), exact constants (`konst`, `eval`), the checker (`check`), diagnostics (`diag`) |
| `ents-codegen` | Checked bodies lowered to WebAssembly instructions (`lower`), the module written with `wasm-encoder`, validated with `wasmparser` before it leaves, printed as WAT with `wasmprinter` |
| `ents-driver` | Text in, problems with their lines and columns out; the plain and the test build |
| `ents-cli` | The command `ents`: `check`, `compile` (WAT), `wasm`, `test`; the test host on wasmtime (feature `run`, on by default) |
| `ents-spec` | The spec runner as a library, the ratchet test, and the `ents-spec` command |

`ents-syntax`, `ents-sema`, `ents-codegen` and `ents-driver` are the core: no file system, thread, clock, environment or randomness, and they build for `wasm32-unknown-unknown`.

No recursion in the compiler goes deeper than the source's nesting, which the parser bounds (128 brackets and blocks). Chains that nest without brackets, `a + b + c + ...` above all, are walked by loops: in the parser, in lowering, in the checker, in the evaluator and in code generation. A large syntax tree is freed parent first (`Drop for Parse`), since rowan frees a tree by recursion.

## Building and running

```sh
cargo build -p ents-cli                      # target/debug/ents
target/debug/ents check file.ents            # file:line:col: message, exit 1 on an error
target/debug/ents compile file.ents          # WAT on stdout, or -o out.wat
target/debug/ents wasm file.ents -o out.wasm
target/debug/ents test file.ents             # pass: / FAIL: per test, as `encantis test`

cargo check -p ents-syntax -p ents-sema -p ents-codegen -p ents-driver --target wasm32-unknown-unknown
```

## How it is held to the language

```sh
cargo run -p ents-spec                        # cases passing per spec file and chapter
cargo run -p ents-spec -- --failures "3. "    # why each case fails, by name, message or chapter
cargo run -p ents-spec -- --diff              # against the port's command (target/debug/encantis)
cargo test -p ents-syntax -p ents-sema -p ents-codegen -p ents-driver -p ents-cli -p ents-spec
```

- **The spec** (`ents-spec`): the blocks of `spec/*.md` and the marked regions of `docs/encantis.md`, read by the rules of [`spec/README.md`](../spec/README.md): the errors expected, in order, each found in the message; a module of a compile region built, validated and its tests run, on one instance in order as `encantis test` runs them; a `same-wasm` twin compiled to the same bytes. `json ast` blocks are not compared (the new tree is not the TypeScript's: design, question 3).
- **The ratchet** (`crates/ents-spec/tests/passing.rs`): every case listed in `crates/ents-spec/passing.txt` passes, and a case that passed and fails now fails the test. A case that passes and is not listed is said, not refused, so a change to the spec made for the TypeScript implementation does not fail here. Record progress with `UPDATE_PASSING=1 cargo test -p ents-spec --test passing`.
- **The differential run** (`ents-spec --diff [path/to/encantis]`): each module of the spec that the new compiler takes whole (nothing in it refused as not supported) is given to the port's command too. Both must accept it or both refuse it, and where both accept it each of its tests must pass in both or fail in both. Build the port's command first (`cargo build -p encantis-cli`).
- **No panic** (`crates/ents-driver/tests/no_panic.rs`): every `ents` block of the spec, whole, cut short at seven places and with pieces put in and taken out, through parsing (as a module, an expression and a statement), checking, both builds and WAT; and chains and nesting far past the limits. A panic fails the test. A stack overflow aborts the process instead of panicking: run it with `NO_PANIC_TRACE=<file>` and the input that aborted is left in the file.

CI (`.github/workflows/ci.yml`, the `rust` job) runs these tests with the workspace's, checks the wasm32 build of the core, and prints the progress table.
