# A fresh Encantis compiler in Rust: brief for a new agent

Write the Encantis compiler, command and language server again in Rust, **designed from first principles**: for the language as it is specified today, with the data structures, crates and idioms a Rust compiler engineer would choose with nothing to carry over. This is a new design, not a port and not a refactor of the code under `crates/`.

Read this whole brief, then section 2's documents, before you write code. Numbers here were measured on branch `ccr-e13a867b-s1v98v` at `5297123` (2 December 2026); they move, so measure again.

## 1. Why again

Issue #290 asked for a Rust rewrite. The first attempt (`crates/`, 67k lines) took the safest road to parity: a function-for-function translation of the TypeScript, file by file. It works, it is fast enough, and it is verified equal to the TypeScript everywhere we could compare (section 4). The owner's verdict: fine as a result, wrong as a codebase. Two reasons:

1. **It is TypeScript written in Rust.** It keeps the TypeScript's shapes because parity was proved by keeping them: one 60-field context object, `Rc` graphs with cells, thread-local state, tables keyed by a node counter, JavaScript's numbers and strings, a WAT string as the intermediate form. None of that is what one would design in Rust, and it blocks what Rust is good at (threads, incremental queries, exhaustive types, no hidden state).
2. **It keeps the TypeScript's history.** The language changed a great deal while the TypeScript compiler grew (register-flattened values, host references, enums, generics by substitution, method calls, overloads, nested functions with captures, loop lowerings). Each arrived as a layer on what was there. The port copied the layers. A compiler designed today for today's language would have one mechanism where the TypeScript has three.

So: **the language reference is the specification, the existing implementations are oracles and nothing more.** Do not read `checker.ts` or `crates/encantis-compiler/src/checker/` to learn how to structure your checker. Read them when you need to know what a program does and the reference does not say.

The owner has said, and it still holds: **correct behaviour matters more than byte-identical wasm.**

## 2. What defines the language

In order of authority:

1. `docs/encantis.md`: the reference (about 11,000 lines), source of truth for semantics. Its regions between `<!-- spec:begin -->` / `<!-- spec:begin compile -->` and `<!-- spec:end -->` are executable.
2. `docs/grammar.md`: the grammar (EBNF), source of truth for syntax.
3. `spec/*.md` and `spec/README.md`: the executable spec outside the reference. 810 cases in all with the reference's regions; 297 are compiled and validated, 263 inline tests run.
4. `CLAUDE.md`, "Key Design Decisions": the decisions the owner cares about, in the owner's words. These describe what the language does; where they name TypeScript functions, read through to the behaviour.
5. Issue #290 and its addendum: goals, speed targets, the Rust ecosystem the owner wants used, open decisions (its section 7), pitfalls (its section 11). Issue #173 maps open work.

Where the reference says "(a known bug)" (59 places) it describes behaviour it does not endorse. 138 issues are labelled `bug` and 68 `question for humans`. **Do not reproduce a known bug, and do not invent the fix: ask the owner what is intended, and write the answer as a spec block.** A fresh design is the cheapest moment to settle these; collect them early and ask in batches.

## 3. What you must keep, and what you are free to change

Keep (these are contracts with users and with the spec):

- Every spec case passes, by the runner's rules (`spec/README.md`; a Rust runner exists, section 4). An `errors` line is a substring of a message, in order, and the count must match. That pins what is reported and roughly how it reads, not every word.
- `ents same-wasm` twins compile to the same bytes: a generic instance costs nothing over the function written by hand, and an unused generic emits nothing.
- The command: the commands, flags, exit codes, `file:line:col: message` with `required from` notes, and the `--json` fields (`docs/agent-guide.md` shows what agents rely on). Lines are 1-based; columns count UTF-16 units in the command and are 0-based in LSP.
- Determinism: the same sources give the same bytes on every platform and every run.
- The core builds for `wasm32-unknown-unknown`: no file system, thread, process or clock in it. The VS Code extension runs it there (section 6).
- Limits the reference states (register counts, instance depth, nesting where the owner keeps it).
- What the programs do. The monkey-fist level generator must make the same levels (section 4).

Free to change, with the owner's agreement where marked:

- All internal structure. Everything.
- The generated code, where yours is correct and no larger. Golden hashes pin the *TypeScript's* bytes; they stop being a requirement once behaviour is shown another way (section 5). Keep the size budgets (`scripts/size-budgets.json`).
- The wording of a diagnostic beyond what the spec pins (owner: any change to a spec `errors` line).
- Parse errors (owner): today they are Ohm's `Expected a, b, or c` lists, 12 spec lines match that text, and #170 wants better. A hand-written parser cannot and should not reproduce Ohm's lists; agree the new messages and update those spec lines.
- The AST as JSON (`encantis ast`, 44 `json ast` spec blocks) (owner): it is the TypeScript's object layout. Either keep it through an adapter, or agree a new shape and regenerate the blocks.
- WAT text nesting limit (D41, 7000): it exists because wabt read the text. Writing the binary directly removes the reason (owner decides whether the limit stays).
- A name section, behind a flag (#170).

## 4. What exists that you can lean on

All on branch `ccr-e13a867b-s1v98v`. `crates/README.md` says how to build and test; `crates/DIVERGENCES.md` lists where the port parts from the TypeScript.

**Two working implementations to compare against.**

- TypeScript: `bun packages/cli/src/cli.ts <command>`. Still the one that is released.
- The port: `cargo build --release -p encantis-cli` gives `target/release/encantis`. It answers as the TypeScript does and is 20 times faster (`check` of the 27-module monkey-fist core in 0.16 s), so it is the practical oracle for large differential runs. What was shown equal between the two: errors and result tables on about 250,000 mutated sources; WAT on every spec module and repository file; 114 of 114 golden hashes; hover, definition, references, rename and signature at about 142,000 positions; 511,639 of 511,648 language-server messages.

**Tests that do not depend on either implementation's insides.** Keep them and point them at your compiler:

- `crates/encantis-cli/tests/spec.rs`: the spec runner in Rust.
- `tests/golden.rs`, `tests/size.rs`, `tests/examples.rs`, `tests/cli.rs` in the same crate: hashes, budgets, the 75 example programs and their 529 inline tests, the command line's behaviour.
- `crates/encantis-lsp/tests/` and `packages/extension/test/replay.mjs`: recorded sessions of the TypeScript server.

**Differential tools** (`crates/tools/README.md`): oracle dumps, a mutation fuzzer for the checker, session recorders for the server. They drive the TypeScript; adapt them to drive the port's binary, which is faster and needs no bun.

**Pieces that are already idiomatic enough to reuse or copy** (judge each; none is sacred): the command's assembling, optimizing and size measuring (`crates/encantis-cli/src/wasm.rs`, `opt.rs`), the test host and the small WASI (`test_host.rs`, `wasi.rs`), the extension's loading of one wasm module in both modes with a restart after a crash (`packages/extension/src/wasm.ts`), and the idea of the server as a value fed messages (`encantis_lsp::Server::handle`).

**The real program.** The monkey-fist port (`moonbit/encantis/core` on branch `claude/moonbit-port` of creationix/monkey-fist; 27 modules, about 10,000 lines) builds with `ENCANTIS=<binary> ./build.sh` after one rename (`abi.ents` lines 291 and 293: the parameter `room`). The port's `core.wasm` is byte-identical to the TypeScript's. Yours must make the same levels: same bytes, or its tests and `oracle/check-all.sh` passing.

## 5. Showing that a new design is right

You give up the port's proof (same functions, so same answers). Replace it deliberately:

- **Diagnostics:** compare `check --json` with the port on the spec, the repository's files, monkey-fist and fuzzed mutants. Every difference is one of: your bug; a known bug you fixed with the owner's agreement (list it, by issue number); wording the owner agreed to change. Nothing unexplained.
- **Generated code:** where your bytes equal the port's, done. Where they differ, show equal behaviour: validate with `wasmparser`, run the module's inline tests, and run both modules' exports on the same inputs (a differential runner over wasmtime is a day's work and pays for itself). Then check size against the budgets.
- **Never panic on input.** Fuzz for it from the first milestone. A panic in the wasm build kills the editor's server.
- **Editor answers:** replay the recorded sessions; explain every difference the same way.

Keep a divergence list from day one, each entry with its reason and who agreed.

## 6. Design from first principles

What follows is what the first attempt taught about where a real design differs from the port. It is direction, not a blueprint: **you own the design**. Write a design document first (crate layout, the IRs, the query graph, how generics and diagnostics work) and have the owner read it before the bulk of the code exists.

**Things the port does that a fresh design should not**

| In the port | Why it is there | What to do instead |
| --- | --- | --- |
| A port of Ohm's PEG matcher interpreting a generated grammar table, with a second "fast" matcher in front | To get Ohm's exact error text | A hand-written, error-tolerant recursive-descent parser (Pratt for expressions) producing a lossless tree; errors designed for people |
| Parse fails as a whole; the server guesses around the broken part (`recover.ts`) | Ohm | Recovery in the parser: one tree with error nodes, everything after it still analysed |
| Offsets in UTF-16 units throughout | JavaScript strings | Byte offsets inside; convert at the command's and the server's edge |
| Sizes, counts and bounds as `f64` | JavaScript numbers | Integers with checked arithmetic; exact big integers for comptime values only |
| A generic instance is a deep copy of the AST at offsets shifted by `i * 2^28` | Tables were keyed by offset | Check a generic body once per `(GenericId, arguments)` against the same tree, results keyed by `InstanceId`; spans stay the generic's own |
| Tables keyed by `NodeId` from a process-wide counter, by `Rc` address, by strings like `"offset:kind"` | Object identity in JavaScript | Typed indices into arenas; interned types and names (`TypeId`, `Symbol`), equality by id |
| `Rc` everywhere, thread-locals for shared state, nothing `Send` | Translation of shared mutable objects | Owned data and ids; analysis results immutable and `Send + Sync`, so modules can be parsed and checked in parallel natively |
| One `CheckContext` with about 60 fields, 319 methods, in files `c1.rs` to `c5.rs` named after line ranges | It was one TypeScript class | Passes with narrow inputs and outputs: name resolution, type and constant evaluation, body checking, each testable alone |
| The failed-expression type is an `i32` compared by identity, and leaks into messages (#278) | TypeScript hack | An error type in the type system that unifies with anything and is never printed |
| Checking state mutated by "looks" at a call and then taken back (`alone`, `fits`, `peek`, `settled`, `failed`, `refused`) | Overload and method resolution grew late | Design resolution of calls (overloads, methods, generics, constructors, variants) as one algorithm over candidates, without speculative mutation |
| Codegen builds WAT text by nested `format!`, then inspects it with regexes to decide what to emit; wasm comes from assembling that text | It was the TypeScript's backend | Lower the checked program to a small typed IR, emit binary with `wasm-encoder`, validate with `wasmparser`; print WAT from it for `compile`. Iterative, so deep code cannot overflow the compiler's stack |
| Whole program rechecked on every keystroke | Simplicity | An incremental core (salsa or a hand-rolled query layer): per-module results that depend on imports' export signatures, so an edit in a body rechecks one function or one module |
| Recursion as deep as the source; a 1 GiB stack thread natively, 64 MiB in wasm | JavaScript's stack | Bounded recursion or explicit stacks where input controls depth |
| JavaScript's corner behaviours copied (`undefined` printed in text, truthiness of empty strings, `String(n)`) | Faithfulness | Decide each on its merits; most disappear with real types |
| POSIX paths only | Not reached | Paths behind the file abstraction, Windows and symlinks included (#279: one file reached twice is one module) |

**Things to design for from the start, because retrofitting them is what hurt**

- **The value model is the centre.** Structs, tuples and fixed arrays live in registers (several wasm locals); the same types in memory are reached through an address; host references never enter memory; enums are held whole in registers. Model "where a value lives" (registers, memory place, constant) as a type in your IR, not as checks scattered through codegen.
- **Compile time.** `def` substitution, exact integers up to 512 bits, `f32` literals that are the nearest `f32` to their decimal text, `-0`, NaN and infinities kept exact (#280, #283), comptime type and function parameters. One evaluator with one value type.
- **Generics and modules together.** An instance belongs to the module that declares the generic; a call in its body may resolve at the requesting site (reference 8.8). Instance naming is observable (`max<u32>` in WAT, `max(T = u32)` in messages, long keys cut and hashed), and so are the stop rules (depth 64, 1000 instances per chain, at most 4 `required from` notes).
- **Diagnostics as data.** Code, primary span, message parts, notes, and a sort key that gives the order the reference fixes (passes in order, source order within each, instances in creation order). Every clash names the first declaration's place. No follow-on errors after a refused expression (#112, #126).
- **Tests are part of the language.** Test exports, a test's own functions and imports, groups, shared instance, stand-in host objects (reference 12.3 to 12.6).
- **Data layout** (reference 9.0) is specified exactly; build it as its own component with its own tests.
- **The editor is a client of the same queries**, not a second analysis: hover per instance in a generic, references and rename inside a generic with no instance (#282), rename's refusals, cross-file references (#184).

**Crates the owner wants considered** (the #290 addendum): `wasm-encoder`, `wasmparser`, `wasmprinter`; `rowan` or similar for the syntax tree; `salsa` for incremental checking; `lsp-server` or `tower-lsp`; `wasm-opt` (binaryen 133; the pinned 129 does not exist as a crate; against 129, 133 gave the same bytes for 98 of 109 optimized files and smaller ones for the rest, and all 14 budgets hold); `wasmtime` for `test` and `run`; `cranelift` later for `encantis lib` as a native backend; WIT for bindings. Choose by need, pin versions, and check each builds for wasm32 where the core uses it.

### The language server on the web

Rust compiles to WebAssembly itself (`--target wasm32-unknown-unknown`), so the compiler and the language server are one `.wasm` module, and the same module serves every editor: the VS Code extension on desktop (in a Node process), the extension on vscode.dev and github.dev (in a WebWorker), and any page that embeds an editor (Monaco or CodeMirror in `examples/browser`, a playground). The port already does this: `crates/encantis-wasm` with `wasm-bindgen`, 5.7 MB (1.7 MB compressed), `Server.handle(json) -> json[]`, loaded by `packages/extension/src/wasm.ts`. The JavaScript left is a transport. Keep that property; it is the reason for several rules that look arbitrary from a native point of view:

- **The server is a value, not a process.** A message goes in, the messages to send come out. No transport, async runtime or event loop inside it: the host owns those, and they differ (stdio natively, `postMessage` in a worker).
- **It cannot block, and it cannot read a file.** In a browser the workspace's files belong to the editor, so the server asks its client (`encantis/readFile`, `encantis/findFiles`, both server-to-client requests) and goes on when the answer arrives as a later message. An analysis that needs a file it does not have must suspend and resume, or be restartable; design the query layer for inputs that arrive late. On desktop the same core is given a host that reads the disk at once. One trait, two hosts, identical answers (the port's recorded sessions check exactly this, 13 of them in web mode).
- **No threads.** `wasm32-unknown-unknown` has none. An incremental core must be correct and fast single-threaded; parallelism is a native-only speed-up behind `cfg`, never something an algorithm needs. Check that the incremental framework you choose runs without threads and without `std::time`.
- **No clock, no randomness, no environment.** What needs the time takes it from the host.
- **Every dependency of the core must build for `wasm32-unknown-unknown`** (not WASI, not Emscripten): that target has no C library, so a crate that compiles C or C++ in its build script does not build for it. The optimizer is such a crate: `wasm-opt` is not a Rust optimizer but bindings to binaryen, 300,000 lines of C++ that use exceptions and want a libc++ (no optimizer of binaryen's strength is written in Rust). wasmtime is a JIT and cannot run inside wasm at all. So both stay out of the core. That does not keep optimizing out of the browser: binaryen is itself shipped as WebAssembly (the npm package `binaryen` is binaryen built with Emscripten), so the extension can load it as a second module beside the core and pass bytes between them in JavaScript, as its desktop WAT preview does today; it is a few megabytes, so load it only when asked. Decide with the owner whether the web extension gets that, and whether the two binaryen builds (the crate's 133 natively, npm's in the editor) may differ in version. Running tests in the editor would need a wasm engine that is not a JIT: the browser's own, through JavaScript.
- **One worker, one thread of work.** While a check runs, the worker answers nothing: hover waits behind diagnostics. Incremental checking is what keeps this short; also make long work cancellable between queries (`$/cancelRequest`, a newer edit making an older check pointless).
- **Size is paid on every load.** The module is downloaded and compiled when the extension starts in a browser. Watch what dependencies cost (Unicode tables, regex engines, formatting machinery), build it for size, and track the number in CI as the budgets track program sizes.
- **Memory is 32-bit and never shrinks.** `usize` is 32 bits, so source offsets and sizes that can pass 4 GiB in the language (array sizes, data sections) need explicit 64-bit types, not `usize`. Linear memory only grows, and the server lives for hours: no leaks across edits (the port's `Rc` cycles leak), and bound the caches.
- **The stack is small and partly not yours.** The module's own stack is fixed at link time (the port asks for 64 MiB) and the JavaScript engine's stack runs out first. Bound recursion on input.
- **A panic is fatal.** It aborts the instance, and with it every open document's state. The port's extension restarts the module, replays `initialize` and the open documents, and reports the file that stopped it; keep that net, and build a core that never needs it.
- **Loading has rules.** A web extension may only read its own files: the extension reads the `.wasm` through `vscode.workspace.fs` and hands the bytes to the worker before the client starts. The `wasm-bindgen` command must be the version in `Cargo.lock`.
- **Test it where it runs:** the recorded sessions replayed against the bundled desktop and web servers (`packages/extension/test/replay.mjs`), and the extension's smoke test in real VS Code, desktop and web (`packages/extension/test/run.mjs`). vscode.dev itself, Windows and macOS were never tried.

**Practical facts the first attempt paid for**

- Binaryen builds from C++ in 15 to 20 minutes per target directory and its debug info fills a disk (16 GB): keep the optimizer behind a feature, and build dependencies without debug info. `cargo test -p <crate>` resolves features differently from `--workspace` and rebuilds it; use `--workspace --test <name>`.
- After reading a module, binaryen's C++ API needs `clear_type_indices()` to order types as binaryen.js does.
- The `wat` crate keeps an empty `(else)` and writes a name section; wabt did neither. Irrelevant once you emit binary, but explains two notes in the port.
- `wasmtime-wasi` rejects unaligned pointers, which real programs here pass; the port has a small preview1 of its own.
- Matching Bun's gzip and brotli sizes in `--size` took zlib-ng (needs cmake) and the C brotli.
- A source file may start with a byte order mark, have CRLF line ends, a shebang line, and non-ASCII identifiers (#45).
- Hash-map iteration order must never reach output.

## 7. How to work

1. **Ask first** (section 8). Several answers change the design.
2. **Design document, then a walking skeleton**: the smallest program through every stage (parse, check, lower, encode, validate, run its test) in the new architecture, in the new crates, in CI. Grow features through all stages at once, in an order that follows the language (scalars and functions; value types in registers; memory, pointers and data; enums and match; generics; modules; tests; nested functions; the editor). The first attempt split work by line ranges of an existing file, which is only possible for a translation; split yours by language feature, each with its spec chapters as acceptance tests.
3. **The spec runner is the progress bar.** Run it from the first week; report cases passing per chapter.
4. **Differential runs against the port** at every milestone (section 5).
5. **One branch and pull request per milestone. Never merge**: the owner merges, with merge commits. Join CI (`.github/workflows/ci.yml`; its `rust` job has never run on GitHub and is unverified on Windows and macOS).
6. **Where the code lives:** new crates beside the port (ask the owner for names), so both build and can be compared. The port and then the TypeScript are deleted only when the owner says the new one is at parity; until then a language change lands in whatever is released.
7. Keep `docs/`, `CLAUDE.md` and `crates/README.md` true as you go: `CLAUDE.md`'s design decisions name TypeScript functions and will need rewriting for the new design.

## 8. Ask the owner before you design

- Where the new crates live and what they are called; whether the port stays in the tree as oracle until the end.
- Parse errors: the new wording, and the 12 spec lines that match Ohm's text.
- `encantis ast` and the `json ast` blocks: keep the TypeScript's JSON shape, or a new one.
- Byte-identical output: confirm that equal behaviour, valid modules, same-wasm twins and the size budgets replace the golden hashes, and that hashes are re-pinned to the new compiler when it takes over.
- Which known bugs and open questions to settle now: the 59 "(a known bug)" places, the `bug` issues, #290's section 7 (constant arithmetic #115 #193, function values #167, `Option(T)` and `let ... else` #169, memory that survives scopes #170, the simplifications of #171).
- Limits that existed for tools now gone: parser nesting 128, WAT nesting 7000.
- Absolute or relative paths in diagnostics; a name section and its flag.
- The optimizer's version (133 is what Rust has) and whether `--release`'s tries stay as they are.
- Whether `encantis lib` (#291, native libraries through cranelift) is in scope or follows.
- Windows: supported from the start, or after parity.

## 9. Done means

- Every spec case passes; no unexplained difference from the port in diagnostics, generated behaviour or editor answers; the divergence list is agreed entry by entry.
- No panic on any input the fuzzers produce; no `unsafe` without a stated reason; core results `Send + Sync`; the core builds for wasm32.
- Speed at least the port's (`check` of monkey-fist 0.16 s cold, `wasm` without `-O` 0.28 s, diagnostics after an edit about 25 ms on a 1,300-line program), and an edit in a function body of a 10,000-line program rechecks in well under 100 ms, including a source with a syntax error.
- Size budgets hold; monkey-fist builds, passes its tests and makes the same levels.
- The command, the language server over stdio, and the extension on desktop and web all run on the new core, on Linux, macOS and Windows.
- A newcomer can find where a language feature is implemented from the crate and module names alone.
