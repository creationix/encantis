# The Rust port

The Encantis compiler, command and language server in Rust: a port of `packages/compiler`, `packages/cli` and `packages/lsp`, function for function, held to the same spec and the same generated code as the TypeScript implementation. Issue #290 is the brief; [PORTING.md](PORTING.md) has the conventions of the port and [DIVERGENCES.md](DIVERGENCES.md) every place where it parts from TypeScript, and why.

The TypeScript implementation is still the one that is released. It is retired when the port is at parity, by the owner.

## The crates

- **`encantis-compiler`** (lib `encantis_compiler`): parser, checker, code generation to WAT, the loader of a program's files, and the editor modules (meta, queries, formatter). One module per TypeScript file. It reads no file itself (a program's files come through `loader::ReadFile`), has no thread and no clock, and builds for `wasm32-unknown-unknown`.
- **`encantis-cli`** (bin `encantis`, lib `encantis_cli`): the command. It assembles the compiler's WAT (the `wat` crate, validated as WebAssembly 2.0 by `wasmparser`), optimizes with binaryen, runs a module's inline tests on its test host and a program with WASI, both on wasmtime.
- **`encantis-lsp`** (lib `encantis_lsp`): the language server as a value (`Server::handle(message)` gives the messages to send) that is given what it needs of the world (`Host`), so it builds for `wasm32-unknown-unknown` too. With the `stdio` feature, `serve_stdio` is the server on stdin and stdout, reading the disk.
- **`encantis-wasm`** (cdylib `encantis_wasm`, `wasm-bindgen`): the server and the compiler as one WebAssembly module, which the VS Code extension runs on desktop and on the web: `Server` (`new Server(readFile?)`, `handle(json) -> json[]`) with the host of either extension, and `compileToWat` for the WAT preview. Its stack is 64 MiB (`build.rs`). `packages/extension/scripts/wasm.ts` builds it and writes its JavaScript glue.
- **[`tools/`](tools/README.md)**: the differential tools, which ask the TypeScript implementation and compare.

The `ents-*` crates beside these are not the port: they are the compiler written again from the reference (issue #293), which the port is the oracle of. See [ents-README.md](ents-README.md).

## Building

```sh
cargo build --workspace              # debug
cargo build --release -p encantis-cli   # target/release/encantis
```

The command's features, all on by default:

| feature | gives | needs |
| --- | --- | --- |
| `opt` | `wasm -O` and `--release`: binaryen 133, built from its C++ source by the `wasm-opt` crate | a C++ compiler; 15 minutes or more, once per target directory |
| `run` | `test` and `run`: the wasmtime engine | |
| `zlib-ng` | the gzip sizes of `wasm --size` as Bun measures them, byte for byte | cmake |

`cargo build -p encantis-cli --no-default-features` builds in a minute or two: `check`, `ast`, `compile` and `wasm` without `-O`. Add back what is needed with `--features run` and so on.

Release builds set the version with `ENCANTIS_VERSION=<version>` in the environment of the build; without it `encantis --version` says `dev`.

The core for the web, and the module the VS Code extension runs:

```sh
cargo check -p encantis-compiler -p encantis-lsp -p encantis-wasm --no-default-features --target wasm32-unknown-unknown

rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked --version <the version of wasm-bindgen in Cargo.lock>
bun run build:wasm       # packages/extension/wasm/: the module and its JavaScript glue
bun run build:ext        # the same, then the extension's bundles with dist/encantis.wasm
```

`wasm-bindgen` the command and `wasm-bindgen` the crate have to be the same version: the crate is pinned (`crates/encantis-wasm/Cargo.toml`), and the script says so where the command is another.

## Tests

```sh
cargo test --workspace
```

About 15 seconds on 4 cores once it is built; the first build takes some 20 minutes, nearly all of it binaryen. `[profile.dev]` is `opt-level = 1`, since the tests run the compiler on the whole spec. CI (`.github/workflows/ci.yml`, the `rust` job) runs it on Linux and macOS, and on Windows the part that does not load a program by a Windows path.

Keep `--workspace` when running one test (`cargo test --workspace --test spec`): with `-p encantis-cli` cargo resolves the features of the build dependencies anew, and builds binaryen a second time.

What holds the port to the language, in `encantis-cli/tests/`:

- **`spec.rs`**: the executable spec, `spec/*.md` and the marked regions of `docs/encantis.md`, by the rules of [`spec/README.md`](../spec/README.md). The port of `spec/spec.test.ts`, with the runner's own tests. Every failing case is listed by `file:line` in one run; `cargo test --workspace --test spec -- --nocapture` prints the counts per file (810 cases; with the runner's own tests and one test per file for its markers, the 820 tests of `bun test spec`).
- **`golden.rs`**: the sha256 of the unoptimized `.wasm` of every `.ents` file of `examples/`, `lib/` and `packages/compiler/tests/fixtures/`, against `packages/compiler/tests/golden/wasm-sha256.json`, the list the TypeScript compiler is held to (`golden.test.ts`). The two compilers write the same bytes.
- **`size.rs`** (the `opt` feature): the release build of each program of `scripts/size-budgets.json` is within its budget (`size.test.ts`).
- **`examples.rs`**: every entry file of `examples/` compiles to a valid module (`scripts/examples.ts`); every inline test of `examples/` and `lib/` passes, and generics compile to direct calls only (`examples/examples.test.ts`).
- `cli.rs`: the cases of `packages/cli/src/cli.test.ts`, run on the built binary. `test_host.rs`: the test host on modules written by hand. `oracle.rs`: the command's own pieces on the TypeScript compiler's WAT, where `bun crates/tools/oracle.ts` has written it (skipped without).

In `encantis-compiler/tests/`: `spec_parse.rs` (the parser's half of the spec, without the checker), `parser.rs`, `fixtures.rs` (types, utils and wide integers against what TypeScript gives) and `editor.rs` (hover, definition, references, rename, symbols, meta and the formatter against recorded TypeScript answers, the formatter on every `.ents` file of the repository too: `tools/fmt-oracle.ts`). In `encantis-lsp/tests/`: the TypeScript server's own tests replayed (`replay.rs`), the server as a state machine (`server.rs`), `recover.rs`, and the server over stdio (`stdio.rs`).

The extension's own tests are the TypeScript ones (`bun test packages/extension`, with the module built): the server on no transport and what happens where the compiler stops (`src/wasm.test.ts`), and the WAT preview. `node packages/extension/test/replay.mjs` gives the two bundled servers, started as the editor starts them, the sessions `crates/tools/lsp-oracle.ts` recorded of the TypeScript server and compares; `node packages/extension/test/run.mjs desktop|web <file.vsix>` runs the packaged extension in VS Code.

The unit tests of the TypeScript packages test TypeScript APIs and are not ported one for one; the spec, the golden hashes and the differential tools stand in for them.

## Comparing with TypeScript

`bun packages/cli/src/cli.ts` is the oracle. The tools in [`tools/`](tools/README.md) dump what the TypeScript compiler, editor modules and language server say of every source file of the repository and every spec block, and Rust examples (`oracle_diff`, `query_dump`, `lsp_replay`) answer the same questions and compare. To compare the two commands by hand, `ENCANTIS=target/release/encantis` is the convention of the scripts that take a binary (`examples/browser/build.ts`).

## State

Ported, and the same as TypeScript on everything the tests above cover: the parser, the checker, code generation (all 114 golden hashes), the loader, the editor modules, the language server, and of the command `check`, `ast`, `compile`, `wasm` (with `-O`, `--release`, `--size`), `test` and `run`.

**The VS Code extension runs the Rust server and compiler**, on desktop and on the web, from one WebAssembly module (`encantis-wasm`, 5.7 MB, 1.7 MB in the `.vsix`): its language servers are transports around it, and its WAT preview compiles with it (wabt and binaryen, in JavaScript, still assemble, print and optimize). The bundled servers send what the TypeScript server sent in the 127 sessions of `lsp-oracle.ts` (510917 of 510925 messages; the 8 are hovers on the word `constructor`, see DIVERGENCES.md), and diagnostics after an edit of `examples/crypto/ed25519/ed25519.ents` take about 25 ms where the TypeScript server took about 600 (`node packages/extension/test/time.mjs`). What differs for a user is in DIVERGENCES.md, "VS Code extension".

Not there yet:

- **The command's editor commands.** `meta`, `definition`, `hover`, `references`, `signature`, `rename`, `symbols`, `fmt` and `lsp` are in the libraries but not all wired into `encantis` yet: one that is not says `not ported to Rust yet` and exits 2.
- **`encantis lib`**, a program as a C library through wabt's `wasm2c` with its FFI layer (`packages/cli/src/lib.ts`, `lib.test.ts`, the `lib-native` CI job): the port's command says `Unknown command: lib`. It is a tool around the compiled module, not the language.
- **The extension on Windows is not verified.** The paths of a Windows disk reach the Rust loader and server as the paths of their URIs (`/c:/dir/a.ents`), which was not run there; see the next entry.
- **Windows paths.** The loader and the language server read POSIX paths only (no drive, backslash or UNC host), so on Windows the command does not load a file by its path. The tests that name a file by its path from the repository's root (the spec, golden hashes, size budgets, examples) do not depend on it.
- **Releases.** `release.yml` and `pages.yml` build and ship the TypeScript command.
- **binaryen is 133**, not the 129.0.0 of the TypeScript command: optimized builds are the same size or smaller, not the same bytes (see DIVERGENCES.md). Unoptimized builds are the same bytes.
