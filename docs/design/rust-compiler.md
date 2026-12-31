# The compiler in Rust

**Status:** work in progress. The compiler under `crates/` grows beside the TypeScript one in `packages/`, which stays the released compiler until the Rust one passes the whole spec ([the second attempt](../../devlog/rust.md), [the rules of the rewrite](../../devlog/rewrite-rules.md), [TS-isms](ts-isms.md)). This page says how it is built and how it is checked, so that a milestone can be picked up from here.

## What it does today

Programs of numbers and booleans go all the way: functions, nested functions with what they capture, inline functions, method calls, named results, `def` and `global`, `let`, assignment, `if`/`elif`/`else` as statements and values, `while`, `loop`, `do`, `for i in n`, `break`/`continue`/`return` with `when`, `defer`, `assert`, inline `test` blocks with their groups and their own declarations, casts (`as`, `to`, `asbits`, `within`, `:`), the float and bit builtins, literal types and exact constants. Everything else is one diagnostic, `X is not supported by the new compiler yet`, and no module: never a wrong answer.

`cargo run --release -p encantis-tools --bin spec` prints how much of the spec passes, file by file.

## The crates

| crate | what it is |
|---|---|
| `crates/core` | The compiler: source text in, diagnostics and a wasm module out. No files, threads or clock, so it builds for `wasm32-unknown-unknown` and the editor can run it. |
| `crates/lsp` | The language server ([The language server](#the-language-server)): a message in, messages out. No files, threads or clock either. |
| `crates/cli` | `ents`, the command line ([Commands](#commands)): `check`, `compile`, `wasm`, `lib`, `run`, `test`, `fmt` and `lsp`, with the test runner and a small WASI on `wasmtime`. The binary is named `encantis` at the flip. |
| `crates/binaryen` | binaryen 129, built from its source and linked in, behind the cargo feature `binaryen` of `crates/cli`: the optimizer of `wasm -O` and `--release`. No part of a default build. |
| `crates/tools` | The spec runner, the ratchet, the comparisons with the TypeScript compiler, its formatter and its language server, the no-panic test. |
| `crates/web` | The language server as one wasm module and the script of its web worker ([The web worker](#the-web-worker)). |

## The passes

Each pass is a function from one value to the next. Nothing is recorded in side tables to be undone, and nothing is asked twice.

1. **Syntax** (`core::syntax`). A hand-written lexer and recursive-descent parser give one tree in arenas, with typed ids (`ExprId`, `StmtId`, `TypeId`) and a span on every node. A syntax error is the sentence the TypeScript parser gives, at the same place (`syntax::advice`). Brackets and prefixes nest at most 128 deep, and no part of the tree is more than 2000 deep, counted through the blocks and types an expression holds, so every later walk may recurse.
2. **Checking** (`core::sema`). Names are resolved, types and constants evaluated, and bodies checked, in the order the reference gives errors in: declarations, then signatures, then `def`s and globals in source order (a constant's value may call a function, and is then no constant; what a signature says is said here, where the function is written), then bodies. The result is a typed tree (`sema::hir`) in which every name is the thing it names, every implicit conversion is a node of its own, and every constant is folded. Lowering reads no type rule.
3. **Lowering** (`core::lower`). The typed tree becomes a tree of wasm instructions (`core::wasm::Instr`), folded as wasm text is. What is decided here is only which instructions say it: where a narrow integer is normalized, which form a loop takes.
4. **Writing** (`core::wasm`). `emit` writes the binary with `wasm-encoder`; `wat` prints the same tree as text in the reference's style. Labels are names in the tree and depths in the binary.

### Types and literal types

A type is an interned id (`TyId`); two types are the same type when their ids are equal. An expression's type is `Ty::Is(type)` or `Ty::Lit(values)`: a literal type keeps every value it can be, of one kind, until it meets a concrete type (reference 3.3). The three rules are three functions: `settle` (a literal takes the type it meets, and every step of it has to fit), `arithmetic`/`agree_set` (operands agree on one of their types by widening, never on a third), and `coerce` (a destination only widens). A constant does not wrap: `fold` computes exactly and refuses what does not fit.

### Narrow integers

An integer narrower than 32 bits lives in an `i32`. A variable holds it as the number it is; inside an expression its high bits may be stale. Lowering returns each instruction with whether its value is normalized, and normalizes only where the high bits are read (reference 9.3): division, comparison, a shift right, widening, a call, a stored value. A conversion between two integers of 32 bits or fewer keeps the number as it stands where every value of the one is a value of the other: a signed one given a signed type that is no narrower, and an unsigned one given an unsigned type that is no narrower or a signed one that is wider. A bool is an unsigned integer of one bit there, so no integer type cuts it (`convert`). A constant bool converted to a float is a constant for the checker, as a constant number is (reference 2.10, Explicit Casts: a numeric cast of a constant is computed when the program is compiled), so what is computed from it alone is one constant too: `-(true to f64)` is `(f64.const -1)`. The TypeScript compiler writes the float's constant only where the conversion is written out, `(f64.neg (f64.const 1))`, and the fuzzer does not compare a bool written as a number. Lowering writes the float's constant too where a bool it converts is written as the constant 0 or 1 and the checker has no constant for it.

### Definite assignment

The checker carries, through each body, which locals are assigned (`state`; `None` where control does not reach). A condition gives two states, one where it is true and one where it is false (`branches`), so that `&&`, `||`, `!`, `when` and `assert` each say what holds after them.

A trap that is known (an integer divided by a constant zero, `assert false`) is a fact of the path too (`Flow::trapped`), set where the trap stands: past it no variable is asked for a value, and a join takes the other path. So it says nothing of code that may not run (an `elif`'s condition, a branch's value, a deferred call), and no place has to remember that. It is no way out of a block as a `return` is: the code there has its types, and a branch that traps gives its value (`completes`).

### Functions in functions

A nested function is a function of the module, named `parent.name` and written right after its parent (`sema::nested`). What it reads of its parent's variables it is passed, after its own parameters, and what it writes it gives back, after its own result, in the order the parent declares them; the caller sets them from the results. So a capture is two wasm values and no memory. Each function being checked has its own context (`FuncCx`), and the functions around it wait in a stack (`outer`), which is where a name that is not the function's own is looked up and marked captured.

A `test` is checked the same way: a test is a function, a group of tests is a context whose statements are never run, and what a group declares is seen by the tests in it. The tests of a module run on one instance, in the order written (reference 12.3).

### Inline functions

A call of an inline function is its body where the call is (`FuncLower::put_in`): the arguments go into locals of the caller, one for each parameter, in order, and the body's variables are locals of the caller too. The body is in a block only where a `return` before its end has to leave it. An inline function is a function of the module only where it is exported.

### The order of a function's locals

Bytes are compared with the TypeScript compiler's, so the order of locals is part of the output and has one rule. Parameters first, with what a nested function captures. Then what the source declares, in the order a walk of the body finds it: a `let`'s variable and then what its value keeps, a loop's count and then its variable, a named result where it is first assigned. The locals of an inlined call go where a `let` written at the call would be declared. Last the compiler's own, in the order made, and a counted loop's body is written before its count. A local nothing uses is not declared, unless the source declares it.

### What is not supported yet

`Diagnostic` has three severities: an error, a warning, and `Unsupported`. A program with an `Unsupported` diagnostic builds no module. A check that a later milestone decides is `Unsupported` where it would otherwise be an error the TypeScript compiler does not give: an integer narrowing that a range proof may accept, for one.

## How it is checked

- **The spec.** `crates/tools` reads the cases the TypeScript spec runner reads (`spec/*.md` and the marked regions of the reference, the tutorial and the devlog) and holds each to its expectation: the errors, in order; valid wasm; `same-wasm` twins byte for byte; every `test` run.
- **The ratchet.** `crates/tools/passing.txt` lists the cases that pass, each by its file and a hash of its source. `cargo test` fails when one of them stops passing. An example that is edited is a new case under a new key, so the test also counts: a file never has fewer passing cases than the list has for it. `spec --update` rewrites the list when more pass, or when a case is taken out on purpose, and the list's diff shows what it loses.
- **The TypeScript compiler.** `spec --cases | bun crates/tools/oracle.ts > oracle.jsonl` asks the TypeScript compiler about every case, and `spec --diff oracle.jsonl` compares: the same errors, at the same places, and for a module that builds, the same bytes. A difference is a bug of the Rust compiler or a decision; a decision is listed in `crates/tools/differs.txt` with why, and anything else fails CI.
- **Bad input.** `no_text_panics` feeds every case cut short and spliced, and programs nested as deep as text allows, through the whole compiler: an error, never a panic.
- **Syntax errors.** `spec --syntax oracle.jsonl` compares what both parsers say of every case: both read it, or both refuse it with the same sentence at the same place. Both comparisons fail on a case the oracle has no answer for, so one that is cut short or that the TypeScript compiler threw on does not pass for the same.
- **Limits.** `crates/tools/tests/limits.rs` holds each limit the compiler sets at its edge, and the programs of issue 864 to an error given at once.
- **The fuzzer.** `fuzz --seed S --count N` (`crates/tools/src/fuzz/`) writes N programs from a seed and gives each to both compilers. Three in four are written by a generator that knows the types: functions, globals, defs and tests of the scalar surface, with every operator, cast, builtin and statement the Rust compiler takes, nested as deep as the seed says, and with one mistake on purpose in a third of them (a literal that does not fit, an operand of another type, a name nothing declares, a variable with no value, and sixteen more). The fourth is a case of the spec with a type, an operator, a number, a name or a word swapped for another, two lines swapped, or a line taken out or written twice. Both compilers have to say the same errors at the same places in the same order; where both build, the modules are the same bytes, every test passes or fails alike, and every export called with the same arguments gives the same result or traps alike. A panic, a module that does not validate and a compiler that does not answer (the Rust one in 20 seconds, the TypeScript one in 40) are findings by themselves. A program the Rust compiler does not support yet is not compared, and neither is one of the differences that are decisions (below), that wait for range proofs, or that are a bug of the TypeScript compiler the fuzzer knows (a variable refused its name is assigned all the same); the run says how many of each there were. Each compiler answers in one process that stays up, so a run is sixty to ninety programs a second on six workers, nearly all of it the TypeScript compiler's time. A difference is made small by taking parts of the program away while both still say the same pair of things, and listed once for that pair, with the seed and the number of a program that shows it (`fuzz --show S I`). `fuzz --probes FILE` compares hand-written programs the same way: `crates/tools/fuzz-probes.txt` holds the programs the findings were made small to, and the few of them that still differ are what is left to decide. It is run by hand on the build machine and is no step of CI yet; what it found is in `spec/scalars.md`, from "Operands that are no bool" on.
- **The formatter.** `spec --format` compares it with the released one, on the repository's programs and on ones made from them ([The formatter](#the-formatter)).
- **The language server.** `spec --lsp` opens and edits the repository's programs in it and in the released one, and compares what they answer, and `crates/web/test.mjs` holds the web worker to the command on the same texts ([The language server](#the-language-server)).
- **The released command.** `crates/cli/tests/parity.rs` runs `ents` and the released command on the same files, command line by command line: the same output, the same status, and for `lib` the same files ([Commands](#commands)). It runs where `ENTS_PARITY` is set, as CI sets it. `spec --release` compares the optimized modules ([The optimizer](#the-optimizer)).

Heavy runs (a full build, the tests, the comparison) are made on a build machine, not on a laptop: the first build compiles `wasmtime`.

## Commands

`ents` is the released `encantis` command for the commands and flags that do not wait for more of the language. What it prints, where it prints it and how it ends are the released command's, and `crates/cli/tests/parity.rs` runs both on the same files to hold them to that. A difference is a bug or it is in the list under the table.

Every command ends with 0 where it did what was asked and with 1 where it did not: an error in the arguments, a file that is not there, a program with errors, a test that fails. `run` ends with the status the program gives `proc_exit`. Two things end with 2: `fmt` where a file is not there, or `-o` is given and not one file; and, once it is here, `run --check-host` for a `.wasm`. An error is one line on standard error, `Error: ...`; a program's errors and warnings are lines `file:line:col: message` there, the file by its whole path. Where the usage is printed for an error (no file, a command there is none of), it goes to standard output.

| Command or flag | What it does, and what goes where | In `ents` |
|---|---|---|
| no argument, `--help` anywhere | The usage, on standard output. Ends with 0. | here: it lists what `ents` has |
| `--version`, `version` | `encantis 0.9.5 (binaryen 129.0.0)` on standard output. | here: `ents 0.0.0 (binaryen 129)`, or `(built without binaryen)` |
| `check <file>` | Checks the program with its tests. `OK: 6 declarations across 1 module` on standard output, or the errors on standard error and 1. Warnings go to standard error where there is no error. | was there; the texts are here |
| `check --json` | The errors as one JSON array on standard output (`file`, `line`, `col`, `message`), or `{"ok":true,"modules":1,"declarations":6,"warnings":[]}`. | here |
| `check --unchecked` | Lists the places where the program is taken at its word. | waits for pointers, slices and ranges (milestone 4) |
| `compile <file> [-o out.wat]` | The module's text, to standard output or the file. | was there |
| `wasm <file> [-o out.wasm]` | Writes the module, without `-o` beside the source (`a.wasm` for `a.ents`). `Wrote 111 bytes to a.wasm` on standard error. | was there, with `-o` only; the rest is here |
| `-O`, `--optimize` | binaryen's `-Oz`. `Optimized: 111 → 92 bytes (-17.1%)` on standard error. Where binaryen cannot, a warning, and the module is written as it was. | here, with the feature `binaryen` |
| `--release` | The smallest of three tries and the module as it came ([The optimizer](#the-optimizer)). `Optimized for release: ...`. Where binaryen cannot, an error, 1, and nothing is written. | here, with the feature |
| `--strict-opt` | `-O` that fails as `--release` does. | here |
| `--size` | With `wasm`: `unoptimized`, `optimized` where it was, `gzip` and `brotli`, a line each on standard output. Without `-o` it only measures and writes no file. With `--json` one object: `file` where one was written, `unoptimized`, `optimized` (or `null`), `gzip`, `brotli`. | here |
| `--functions`, `--compare <old.wasm>`, `--expect <old.wasm>` | With `wasm`: the bytes of each function, and what differs from another build. | waits for source maps: an optimized build's functions are named by the same tracing |
| `--source-map` | With `wasm`: a source map beside the module. | waits (this milestone, after the language) |
| `--check-host` | With `compile`, `wasm`, `lib`, `run` and `test`: a module that checks what the host gives. | waits for the host contract (milestone 7): it is the compiler's |
| `lib <file> [-o dir]` | The release build as a C library through wabt's `wasm2c`: the module's `.c` and `.h`, `wasm2c`'s runtime, the FFI layer and a README, in `a-lib` beside the source or in `dir`. Two lines on standard error: the files written, and what to compile. | here |
| `--checks auto\|guard\|bounds\|none` | With `lib`: how the library checks memory accesses. | here |
| `--name <name>`, `--debug`, `--wasm2c <path>`, `--wasm2c-runtime <dir>` | With `lib`: the C name, the unoptimized module, and where `wasm2c` and its runtime are (`WASM2C` and `WASM2C_RUNTIME` say so too). With `-O`, `lib` translates binaryen's `-Oz` build. | here |
| `run <file> [args...]` | Compiles a WASI program, or takes a `.wasm` as it is, and runs its `_start` with the arguments after the file, the environment and the three standard streams. Ends with the program's status, or with 1 and `Error: a.ents trapped: RuntimeError: Division by zero`. | here; a program in `.ents` waits for imports (milestone 7), a `.wasm` runs |
| `test <file or directory>...` | Runs each file's tests on one instance of its module. `  pass: name` or `  FAIL: name` and why, a line each, then `2 passed, 2 failed`, on standard output; `No tests found` where there is none. Ends with 1 where a test fails or a file does not check. | was there; the report, directories and the test host (reference 12.6) are here |
| `--only <name>` | With `test`: one test, or a group's, by the name the report prints. A name no test has is an error with the names near it. | here |
| `test --json` | A last line: `{"passed":2,"failed":2,"results":[...]}`, each result with `file`, `name`, `pass` and `error`. | here |
| `ast <file> [-o out]`, `-s <rule>` | The TypeScript parser's tree as JSON. | waits: the tree is another here, and whether the command stays is decided with the language server |
| `meta <file> [-o out]` | What the editor is told of a file, as JSON. | waits for the language server (milestone 9) |
| `definition`, `hover`, `references`, `symbols`, `signature`, `rename` | An editor's questions, at `file:line:col`. | wait for the language server (milestone 9) |
| `fmt <file...>` | Formats source files in place ([The formatter](#the-formatter)). `formatted: a.ents` on standard output for each that changes, and nothing for one that is formatted already. | here |
| `fmt --check <file...>`, `fmt <file> -o <out\|->` | `needs formatting: a.ents` for each that would change, and 1 where there is one; and one file's text written to `out` or to standard output. Neither changes a file that is formatted. | here |
| `lsp` | The language server on standard input and output ([The language server](#the-language-server)). Ends with 0 at the client's `exit` after a `shutdown`, and with 1 at one without it or where the client is gone. | here, as far as the syntax and the diagnostics go |

A command or a flag that waits is known and refused: `Error: ast is not supported by the new compiler yet`, and 1. A flag there is none of names the nearest, as in the released command: `Error: there is no flag --chekcs: did you mean --checks?`.

What differs from the released command, on purpose:

- **Its name and its version are its own**: `ents`, and the crate's version, in the usage, in `--version`, in the hint `ents --help lists them` and in the files `lib` writes (`Set up by ents lib --checks auto`). At the flip the name is `encantis` again.
- **Flags are read by `lexopt`.** So `--checks=bounds` and `-oout.wasm` are read too, where the released command refuses them (`there is no flag --checks=bounds: did you mean --checks bounds?`). A flag there is none of in one argument with others, `-Oz`, is named alone: `-z`.
- **A source is never written over.** For a file without `.ents` the released command writes the module to the file itself, over the source (`encantis wasm prog` writes `prog`), and `lib` fails on it. `ents` adds the ending: `prog.wasm`, `prog-lib`.
- **A trap is said in the reference's words**, which were the released command's engine's: `RuntimeError: Division by zero`, `RuntimeError: Out of bounds memory access`. `wasmtime`'s own words for the same traps are others, and people and scripts read these. A test that runs past its fuel says so.
- **`test --json` gives a false `assert` the error `Unreachable code should not be executed`.** The released command adds its engine's `(evaluating 'fn()')` there, which says nothing of the test.
- **A directory's tests run in one order**: its own files by name, then those of its directories. The released command takes the order the system lists them in, and the reference promises none.
- **`run` has the command's own WASI**: the arguments, the environment, the three standard streams, the clocks and random bytes (from `/dev/urandom`), and no file, as the released command opens none. Every other function answers 52, that there is none. What stops a program before it starts is said in this command's words after `did not start:`, where the released command's are its engine's.
- **binaryen is linked in.** Where it ends the process on a module, which it does only for bytes it cannot read, there is no falling back; so the module is validated before it is given. A build without the feature has no optimizer: `-O` warns and writes the module as it is, `--release` and `--strict-opt` fail.
- **The compressed sizes are other encoders'**: `miniz_oxide` for gzip and the `brotli` crate, where the released command has zlib and the brotli library. Over the 1001 modules of the spec that the released compiler builds, each as it comes, at `-O` and at `--release`, brotli is the same number for 2935 of 3003 sizes and at most 24 bytes off, 68 bytes more in all. gzip is the same for 2619 of 3003 and 1805 bytes more in all, 0.8%, most of it one module of 85 KiB that is 950 bytes off; over the programs of `examples/` and `lib/` it is the same for 246 of 306, at most 11 bytes off. zlib writes each block with its own codes or with the fixed ones, whichever is shorter, and miniz does not choose; so the size here is the smaller of its two streams, which is what brings a small module to zlib's number. The released command's zlib is its engine's, and no system's either: zlib 1.3.1 gives its number for 2983 of the 3003. The sizes are repinned at the flip.
- **`compile` breaks its lines as the core's printer does** (`core::wasm::wat`): the same instructions, with the body of a loop indented where the released command leaves it at the margin. The `wat` blocks are repinned at the flip.
- **`lib` lists no ranges and no brands** in its README and FFI header: there are none until ranged types and brands are in the language. All else it writes is the released command's, byte for byte.
- **`ENTS_TESTS`**, set, makes `compile` and `wasm` build the tests, to read what a test compiles to. It is this command's own, for the work on the compiler.
- **What the core does not say yet**: warnings, and the parser generator's list after `Expected` in a syntax error, which `spec --syntax` leaves out too.

- **`fmt` leaves a file that is no UTF-8 as it is**, with an error and 1. The released command writes U+FFFD over each byte it cannot read.

### The optimizer

`-O` is binaryen's default pipeline at `-Oz`, once. `--release` is the released command's plan, call for call (`crates/cli/src/optimize.rs`): `-Oz`; `-O3` then `-Oz`; binaryen's `rse` pass then `-Oz`; each repeated at `-Oz` while the module shrinks, at most 10 times; and the smallest of the three is the build, the first where two are as small, or the module as it came where none is smaller.

The released compiler optimizes with the npm package `binaryen` 129.0.0, which is binaryen's C API compiled to JavaScript, and the editor runs the same file. The plan asked for the `wasm-opt` crate. That crate is 0.133.0 today and wraps binaryen 133; the version before it, 0.116.1, wraps 116; none wraps 129. So four ways were measured, on the build machine with 8 jobs, against the released command's bytes for every module of the spec it builds (1001):

| Way | Builds in | `-O` | `--release` | One pinned version |
|---|---|---|---|---|
| The `wasm-opt` crate, 0.133.0 | 3 min 28 s (24 min of processor) | 997 of 1001 the same | 999 of 1001 | yes, but 133: other bytes than the editor's, until the released compiler moves to 133 too |
| binaryen 129's source, its C API linked in | 3 min 4 s for `ents` whole (21 min of processor, against 8 min without) | 1001 of 1001 | 1001 of 1001 | yes: a tag and its commit |
| `wasm-opt` 129 found on PATH, a process for each step | nothing | 1001 of 1001 | 1001 of 1001 | no: what is installed, checked when it runs |
| binaryen compiled to wasm, run on `wasmtime` | not built | | | yes |

The second is what `crates/binaryen` does. It is the only one that is the editor's binaryen by construction: the same source, and the same calls of the same C API in the same order, where the others are another version, or another program that writes and reads the module between two steps (which gave the same bytes here, on small modules, and promises nothing). Its cost is the build, which is why it is a cargo feature and no part of the default build, and the size of the command: on Linux 45.7 MB against 17.3 MB (32.4 MB against 13.1 MB stripped). The fourth would need no C++ compiler where `ents` is built, and waits until that is wanted.

**The released command always has the optimizer.** A binary that is released is built with the feature, for Linux, macOS and Windows, so `-O` and `--release` work wherever the command is installed, as they do today. The feature is for everyday builds, which leave it out to stay quick.

`crates/binaryen/build.rs` clones the tag `version_129` into the build's directory, checks that it is the commit it is pinned to, and builds the static library with cmake as binaryen's own build does, without its tools and tests. `BINARYEN_SRC` names a directory with the source where there is no network; nothing else of the build asks for one. `BINARYEN_KEEP` names a directory to keep the built library in, with the commit and the target it was built for: a later build that finds it there links it as it is, with no source and no C++ compiler.

It builds and its tests pass on Linux, macOS and Windows. What a release build needs installed besides Rust, and what CI built it with (Rust 1.99.1 on each):

| System | Needs | CI built it with | The command, stripped |
|---|---|---|---|
| Linux | git, cmake 3.16.3 or later, make, and a C++ compiler that knows C++20 (g++ or clang++) | ubuntu-26.04 on x64: git 2.56.1, cmake 4.5.1, make, GCC 15.2.0 | 45.7 MB, 32.4 MB |
| macOS | Xcode's command line tools (git, make, clang) and cmake | macos-26 on arm64: git 2.56.1, cmake 4.5.1, make, Apple clang 21.0.0 | 42.4 MB, 24.6 MB |
| Windows | Git for Windows, cmake, and Visual Studio or its build tools with the C++ workload | windows-2025 on x64: git 2.56.1, cmake 4.5.0, Visual Studio 18 2026 (its own generator), MSVC 19.52 | 22.3 MB (its symbols are a file of their own) |

Two things follow from the system's C++:

- **On Windows the command links the static C runtime.** binaryen's own build does (`/MT`), and a program has one C runtime, so the workspace's `.cargo/config.toml` builds every crate with `crt-static` for Microsoft's compiler, and `build.rs` refuses the other. The command then needs no Visual C++ runtime where it runs.
- **On Linux the command links the system's C++ library** (`libstdc++.so.6`), which a build without the feature does not: where it runs, that library has to be at least as new as the compiler that built it. On macOS it is the system's `libc++`, which is always there.

How it is held: `spec --cases | bun crates/tools/oracle.ts --release > oracle.jsonl` has the released command optimize every module it builds, and `spec --release oracle.jsonl` (tools built with `--features binaryen`) optimizes the same bytes here. Of the 1001 modules, 1001 are the same bytes at `-O` and 1001 at `--release`; 492 of them are modules this compiler builds to the same bytes (the 489 of `spec --diff` and 3 whose test build it does not support yet). `bun crates/tools/programs.ts` gives the same rows for the 102 programs of `examples/` and `lib/` that build, which are larger, run their rounds, and 4 of which are kept as they came: 102 of 102 the same at both. CI's job `rust-optimizer` builds the command with the feature on the three systems, runs its tests there, and on Linux lints the feature's code and runs this comparison. It runs with every change, as the other jobs do: what it holds can break from either side (the pin and how it is built, the plan here, the released command's plan and its binaryen), and a list of paths would have to name them all. What makes that cheap is `BINARYEN_KEEP`: CI caches the kept library by the system and by `build.rs`, which names the commit, so only a change to how binaryen is built builds it again. A run that builds it takes 10 minutes on Linux, 12 on macOS and 21 on Windows; one that links the kept library takes 2, 1 and 2.

## The formatter

`syntax::format::format` gives a source text laid out one way: the same tokens, comments and line breaks, with the indentation and the spaces decided anew. It works on the lexer's tokens and asks for no tree, so a file being typed is formatted by the rules a finished one is. The lexer tells it of each comment as it passes one (`lex_noting`); a compile gives it nothing to tell. Three questions are asked, each in one place:

- **What a token is where it stands** (`Reader::role`), from the token before it and the bracket it is in: a value, a keyword, an operator before one operand or between two, a bracket that goes on with the value before it (a call, an index) or one that starts something. A line break decides nothing here, as it decides nothing in the grammar.
- **Whether a space stands between two neighbours** (`spaced`), from what the two are. Two things keep what is written: the spaces before a `//` comment after code, which line it up with others, and what is one word and several tokens, `u32#16`.
- **How far in a line is** (`Lines::level`): two spaces for each bracket it is inside, where brackets that open on one line and close on one are one; and two more where it goes on with an expression, which is where it starts or the line before it ends with an operator. What a bracket holds that opens on such a line is in as that line is, and an `elif` or `else` is in as its `if` is. A comment of several lines stays at its column, as they are laid out beside each other.

Each asks only what formatting leaves as it is, so what is formatted twice is what is formatted once. No line is more than 100 levels in: a file of open brackets would else give a text that grows with the square of it, as the released one's does.

How it is held to the released one: `spec --format-cases | bun crates/tools/format-oracle.ts > formatted.jsonl` formats every `.ents` file of the repository and every program in its Markdown with the released formatter, and `spec --format formatted.jsonl` compares. `--format-cases --seed S --count N` makes N other programs from those: the lines indented anyhow, spaces added and taken out, lines joined and split, comments put in, wherever that leaves the tokens and the tree as they are. Of each program the run also asks that its tokens, its comments and its tree are kept and that a second time changes nothing. A difference that is none of those below is printed and fails the run, as it fails CI; `--known` prints the others too. `crates/core/tests/format.rs` has the released formatter's own tests.

What differs, on purpose:

- **What follows a block comment on its line is formatted as if it were not there**, and so is what follows a string of several lines. The released one leaves the rest of such a line as it is written, unless there is an `assert` in it. It also makes one of the blank lines inside a comment; here a comment keeps them all.
- **A line that starts or ends with any operator goes on**, `=`, `+=`, `&`, `-`, `<<<` and `->` included, also where a bracket or a comment stands before the operator. The released one has a list of operators, and takes a line that starts with `-`, `*` or `&` for a new statement and writes `-b`, though it is a subtraction from the line before.
- **An `elif` or `else` is in as its `if` is**, where the released one puts it in as the line before it, which may be the condition's second.
- **`assert` is a keyword where a statement starts**, told from the tokens, so also in a block that does not parse yet. The released one asks the grammar, and where the grammar has no answer it leaves the line as it is.
- **A bracket with no other half shifts nothing after the bracket around it.** A closer closes the nearest bracket of its kind and those left open inside that. The released one counts, so all that follows is a level off.
- **What is a value or a name is one everywhere**: `p.* * k`, `p.*[0]`, `true & x`, `[1, 2][0] * 3`, a parameter `int: u32`, the pattern in `let (x, y): Pair`, the elements of `[a:u8, b:u8]`; and `defer !f()` and `brand []u8` have a keyword before a prefix. For each the released one has a case it misses. In `let x: Count (a, b) = (b, a)` and `x as *Count (a, b) = (b, a)` it joins the type and the parenthesis, which makes them `Count(a, b)`.
- **A token stays one**: `1e-10` and `b"ab"`, which are refused, and a name with a letter none may have are written as they stand, where the released one puts spaces in them.

## The language server

`crates/lsp` is the server as a value: `Server::receive` takes a message and gives the messages that go back, and `Server::idle` gives the diagnostics of a document that changed. It has no file, no thread and no clock, so it is one server in a browser's worker and in `ents lsp`, which is that value, two pipes and a disk (`crates/cli/src/lsp.rs`). This is its first part: all that needs only the syntax, the compiler's diagnostics and the formatter.

- **What it needs of the outside it asks for by messages**: the workspace's files (`encantis/findFiles`, which the extension answers today) and the text of a file that is not open (`encantis/readFile`). A request that lacks one is kept, and is answered again from its start when the answers are there, so nothing is half done, a file is read once for each request, and a cancelled request is only dropped. A trait with a function that reads a file is the alternative: it has to answer at once, which an editor's window cannot, and in the command a listing of a large folder would hold up a keystroke. `ents lsp` answers the two from a thread that reads the disk.
- **Every answer is a function of the text as it is now.** An open document is its text; what of it reads is worked out once for each text, when it is first asked for. So an edited document answers as one freshly opened, and no answer is of an older text.
- **Diagnostics are worked out when nothing waits.** A change only marks its document, and whoever runs the server calls `idle` when no message waits: of a queue of keystrokes the last is checked. No timer decides it.
- **A place is a line and a character**, counted in the first of the client's encodings that is known (UTF-8, UTF-16, UTF-32), or in UTF-16. A place past a line's end is the end of the line.
- **A document that is not open is an empty one.** An editor asks for one it has just closed; that is no error to show.
- **A bug in the compiler ends the answer it was met in** and not the server (`guarded`). On wasm a panic ends the module: the call is made again as one that failed, and the server answers it as it answers a panic it caught ([The web worker](#the-web-worker)).

One crate is new to it and was in the workspace: `serde_json`. A message is read as a JSON value and not as one of `lsp-types`' structs: the few fields that are read are named where they are. It makes two URIs, of the file an import names and of a file on disk, which needs no crate either.

### A text that does not parse

While a line is written the text does not parse, and an editor still needs the rest: the outline that does not empty with each keystroke, the links, the names' colours, and from the second part on what the names of the finished lines are. What it needs of the line itself is less, its first words.

So the parser has a second way to read, `syntax::read`, which always gives a tree. Where the text parses it is the tree `parse` gives. Where it doesn't, each declaration is read as it is first, and one that does not read is read again with its blocks taken as far as they go. One rule says where the parser goes on: **what does not read ends before the next line that is indented no deeper than the line it starts on.** A line as deep that starts with a closing bracket, `elif` or `else` still belongs to it. So a statement is lost alone, and a declaration only where what is before its body is wrong; and a block that is not closed ends by the same rule, before a line as far out as the statement that holds it. That line is looked for in the text and not among the tokens, and the text is read afresh from there, so a quote or a `/*` that is not closed ends with its line and does not turn everything below inside out. (A comment that starts its line is left whole: it is a block somebody commented out.) What was lost is a list of places in the tree's block (`Block::broken`), and the outline lists one by the words it starts with, `func area`, so that it stays while its head is written.

The rule is of the layout, since the brackets are what is wrong: counting them, one `(` moves everything below it. A text that parses is never read by it, however it is laid out. The released server's way is another (`recover.ts`): it takes text out, a line, then a declaration, until a parser that knows nothing of it is content, and so loses a whole function for one statement and tries many texts. Error nodes in the tree, or a placeholder for each thing missing, would give the checker and every later pass a case to know; a list beside the statements gives them none.

### What it answers, and what differs

- **Diagnostics** are what `ents check` says: the first syntax error alone, or everything the compiler finds. Where that is something this compiler doesn't have yet, it is all that is said, as information, since an error beside it may only follow from it.
- **The outline** and the search of the workspace's symbols: each declaration with what is inside of it.
- **Semantic tokens** for what the syntax says: the names that are declared, the types that stand where a type does, the variants a pattern asks for. The names an expression uses keep the colour of the editor's grammar until the checker says what they are; a guess would change colour later.
- **Folds**: a pair of brackets, a comment, a run of line comments and a string, each where it goes over lines. The released server has none, and an editor that is given folds uses no others, so these are all there are.
- **Links** from an import to its file, and **formatting**, one edit of the whole text.

The released server is the measure, and `spec --lsp` counts each difference by its reason. On purpose:

- **A diagnostic covers the word it is at**, a syntax error too, where the released server underlines one character. What the parser generator lists after `expected` is not said, as in `ents check`.
- **A type is shown as it is written**: `u32#size`, where the released outline has `u32#8`. The value of a `def`, and the type of a `data` or a `global` that writes none, are not shown until the checker gives them. The type of an exported global is, which the released one leaves out, and an empty enum shows no `i32` (#962).
- **A name that is imported alone** (`import "./lib" ("stone")`) shows no type and is no token: the other file says what it is, and importing waits for milestone 7.
- **A text that does not parse** keeps the signatures, what is nested, the links and the tokens of all that reads, where the released server often has the names alone (#962), and tokens that may be of an older text (#961).
- **A place is the thing's own**: a variant ends before its comma and an exported `def` starts at its `export` (#962), and what is selected for a test or an import is the name in its quotes. `_` is no name, and a declaration that has no name yet is not listed.
- **What the syntax names has a token**, also an exported global, a type inside a type, a parameter in an import and the variables of a generic that nothing calls, and a `#` or a `?` in the path of a link is escaped (#962).
- **Half of a character is U+FFFD**: an edit that ends between the two units of an emoji keeps every place after it right, as the two are as long.
- **A client may count in UTF-8 or UTF-32**, and diagnostics say the version of the text they are of.
- **A file is known by its URI.** The released server follows links to the real path, so a file opened by a link is one with the file it leads to; here the search lists it twice. It matters for imports and is solved with them.
- **The files of the workspace are listed at each search**, where the released server keeps a list for five seconds: there is no clock, and the search takes less than the list is worth.
- **`ents lsp` ends when its input does**, and does not ask whether the client's process still runs.

There are no warnings yet, since the compiler gives none.

### How it is held to the released one

`spec --lsp-cases | bun crates/tools/lsp-oracle.ts > answers.jsonl` opens every program of the repository, the files and the fences of its Markdown, in the released server, and edits each three times: a token or a line taken out, a bracket, a quote or a comment written somewhere, the rest cut off, an edit undone (`--seed`, `--edits`). `spec --lsp answers.jsonl` makes the same edits here and compares the diagnostics, the outline, the tokens, the links and the edit that formats, after each. A difference that is none of the known ones is printed and fails the run, as it fails CI. It asks two things of this server alone: that it says what the compiler says, and that an edited document answers in everything as one opened with that text. Of the 10144 texts of the first seed, 5264 do not parse. CI runs that seed; 136944 texts of six others were compared by hand. `crates/lsp/tests` has the protocol and what the released server doesn't do, `crates/cli/tests/lsp.rs` the pipes and the disk.

### Speed

From the keystroke to its diagnostics over the pipes, on the build machine while it was busy, the median of 100 edits (of 20 for the large program):

| | here | the released server |
|---|---|---|
| `examples/browser/lantern.ents`, 27 KB, the largest program: an edit | 3.7 ms | 249 ms |
| the same, where the text does not parse after it | 2.0 ms | 306 ms |
| its outline after the edit | 1.7 ms | 12 ms |
| 1100 functions of nine lines, 242 KB: an edit | 22 ms | 1690 ms |
| the same, where the text does not parse after it | 12 ms | 3136 ms |
| its outline after the edit | 8 ms | 388 ms |
| `workspace/symbol` over the 171 files of the repository | 45 ms | 3.7 s |

`lantern.ents` is not checked whole yet, as most of its functions use memory; the 1100 functions are, down to the module's bytes. So each edit is checked from the start, with nothing kept from the last check.

### The web worker

`crates/web` is the same server as a wasm module that imports nothing. Its exports are the memory, `buffer`, which makes the one buffer in it so long and says where it is, and `receive` and `idle`, which leave the messages that go back in that buffer as a JSON list. `crates/web/worker.js` is all of the host's part: the first message the worker is sent is the module, and every other, each way, is one of the protocol as an object, which is what `vscode-languageclient/browser` sends a worker. Files are asked for by messages, as everywhere. `wasm-bindgen` would write the same three functions, and a tool and a second file with them. The extension loads the released server until the flip.

**A call that ends the module is taken back.** On wasm no panic can be caught, and a worker's stack is the browser's to set, less than the [limits](#how-it-is-checked) need: in Chrome 247 blocks fit one in another, and a chain of 882 operators, of the 2000 the language allows. So the script copies the module's memory before each call. Where the call ends the module, it starts the module anew with that memory and makes the call once more with `failed` set: the document gets one diagnostic that says so, or the request is refused, and all else is as it was. The copy is 3 MB for the largest program, some 0.3 ms. The alternative, to go on with the memory the call left, keeps what each failure held, at every keystroke, since no destructor ran.

`crates/web/test.mjs` runs the script in a thread of node beside `ents lsp`: every text of the comparison above gets equal answers from both, and neither a hundred calls that fail nor eight hundred edits make the memory longer than the ones before them did. CI runs it.

| | the module and its script | the released `dist/web/server.js` |
|---|---|---|
| raw | 921 KB | 1139 KB |
| gzip | 352 KB | 313 KB |
| brotli | 278 KB | 262 KB |
| in Chrome: started | 13 ms | 49 ms |
| `lantern.ents` opened, to its diagnostics | 14 ms | 248 ms |
| an edit in it, to its diagnostics | 4.5 ms | 166 ms |

Of the module, 838 KB is code and 75 KB data, most of it messages. The compiler's core is some 545 KB of the code with the parts of Rust's library made for it, the parser 90 KB of that and what is advised after a syntax error 62 KB. Big integers are 67 KB, the server 72 KB, JSON 26 KB, and the rest is Rust's own library. No wasm is encoded in it, since nothing asks for the bytes. The module will grow with what the checker still lacks and with what an editor asks of the checker, both of which the released server has. It is built for size (`opt-level = "s"`): for speed (`3`) it is 1258 KB and an edit takes a fifth less, and with `z` 749 KB and nearly twice the time. `wasm-opt` takes one percent off what is sent, so there is no such step.

### The second part: what a name is

This is the design, and not built yet. Hover, definition, references, rename, completion, signature help, inlay hints, the call hierarchy and the colours of the names that are used all ask one thing: what is the name at this place, and where else is that. The typed tree does not say it. It is what lowering reads: a `def` that is used is its number there, a written type is an id, what is refused is an `Error`, and the tree of a generic's declaration is dropped.

**So the checker gives a second value beside the tree, the names of the source:**

```rust
/// A name as it stands in the source, where it is declared too.
pub struct Named { pub at: Span, pub thing: Thing, pub ty: TyId }

pub enum Thing {
    /// By the file and the place its name is declared at
    Declared { module: ModuleId, at: u32 },
    /// A field or a variant: the type it is in, and its number there
    Part(TyId, u32),
    Builtin,
    /// Refused. After a dot, `ty` is the type before the dot
    Unknown,
}

/// A declaration, and from where to where its name is seen.
pub struct Declared { pub at: Span, pub kind: Kind, pub ty: TyId, pub seen: Span }
```

*What is at this offset* is a search in the names, sorted by place. *All uses of this* are the names with its thing. *What may stand here* are the declarations whose `seen` holds the place.

A name is added where the checker looks one up. The checker never reads the list and takes nothing in it back, which sets it apart from a side table: it says something of the source, and that stays true where a look is dropped or an argument is read twice (the last type stands). A mistake in it is a wrong hover, never a wrong program.

- **A file with errors.** The check goes on after an error, so every other name is there. Of a text that does not parse the tree of `read` is checked too, for its names alone, as a lost line makes errors of its own. The names in that line are missing, so a rename is refused until it reads. Completion checks the text with a name put in at the cursor: `p.` is `p.x` then, an `Unknown` with the type of `p`.
- **A generic.** Its names are those of the check of its declaration, where `T` is a type of its own, whether anything calls it or not. An instance adds none: its names stand at the same places and name the same things. What a call makes of it is in the type at the call's name.
- **An import.** A name imported alone is the other file's thing. One with a declaration, `"stone" func rock()`, is a thing of this file, and the name in the quotes is the other's: definition goes on through it, and all uses are those of the exported thing and of each such declaration. The files to look in are those whose imports lead to the declaring one, which the syntax says; each is checked as the root of its program. The ids are of one check, so between two of them a file is compared by its URI and a type by what it is. A check that needs the text of an import waits for it as a request does.
- **A field.** Types are structural and interned, so a field is a number in a type. `Point.x` and `Pair.x` are two things, as a type's name is in its id. But two types of one name and one shape are one type, and so are two structs without a name: they share their fields, and a rename changes them all. This is a difference on purpose from the released server, which keeps them apart by the place each is written at: a value goes from one to the other, so a rename that changes one alone leaves a program that does not compile.

What is refused:

- **Finding the name in the typed tree.** It would need a node for each thing that is folded away, for lowering to see through, and the trees of generics kept.
- **Resolving names again in the server**, from the syntax. A field, a method, a variant and an `x:` need a type, so it ends as a second checker, with the rules in two places.
- **A table of every node's type**, as the released checker has. Its codegen reads it too, so every look has to take its entries back. If the type of an expression that is no name is wanted, it is one more `Named`.

Every check makes the list, if that takes under 3% of its time, which is measured when it is built (for `lantern.ents` the list is some 60 KB). Else the editor asks for it.

## Decisions

- **The binary is written directly.** There is no text stage and no assembler, so the limits that were wabt's are gone ([TS-isms 1](ts-isms.md)). One guard is left: a function's `if`s, `block`s and `loop`s nest at most 10000 deep.
- **A chain of `elif`s is one node.** `Instr::Chain` holds its tests in a row and is written as `if`s in `else`s in a loop, so a chain's length costs the compiler no stack and has one form.
- **The compiler's own locals are named by order**, `$__tmp_0`, `$__tmp_1`, after the locals the source declares ([TS-isms 2](ts-isms.md)).
- **No optimizer of its own.** The plain output is what a hand-writer emits, so `-O` is polish and never needed for correctness. `-O` and `--release` stay binaryen's, the one version the editor's binaryen.js is ([The optimizer](#the-optimizer)).
- **`wasmtime` runs the tests**, on one instance as the reference says, with a fuel bound for each test where the compiler's own checks run them and none in `ents test`, and it runs the programs of `run`, with the command's own small WASI.
- **The compiler is given its stack.** It walks a program as deep as the program nests, 2000 at most, and needs under a tenth of `encantis_core::STACK` (64 MiB) for that built optimized, and under half built without. The core starts no thread, so what runs it gives it a thread of that size (`encantis_cli::with_stack`), or a wasm stack of it: the stack a system starts a program with, as little as 1 MiB, does not matter.
- **An error in a `def`'s value is said once**, where the `def` is. The TypeScript compiler puts the value in at each use and says the error again there.
- **A constant converted to another type is one constant**, however the conversion is written. `(0.1:f32):f64` is `(f64.const 0.10000000149011612)`, as `(0.1:f32) to f64` is in both compilers and as `(5:i32):i64` is `(i64.const 5)`. The TypeScript compiler writes the widening of a float constant that a type annotation asks for as `(f64.promote_f32 (f32.const ...))`.
- **A bool is 0 or 1 wherever it is a number** (reference 2.2): given an integer type it is that number as it stands, also for an operator after it, so `(b to i8) | c` is an `i8` with no extension. The TypeScript compiler writes `b to i8` as the bool and then extends what `&`, `|` and `^` give of it, since it takes a bool for any byte there ([#896](https://github.com/creationix/encantis/issues/896), open). The results are the same.
- **A loop owns its condition and its count**: a `break` there leaves the loop, and a `continue` in a count computes the count again.
- **What is put in has limits** ([#864](https://github.com/creationix/encantis/issues/864), reference 2.12): inline bodies and `def` values go at most 100 deep one inside another, one function takes in at most 10000 of them, counted through what each takes in, and the 2000 levels a program nests are counted through them. The checker notes each call of an inline function and each name of a `def` as it checks a body (`Takes`), and counts them before any body is put in: a `def`'s where its value is checked, since the defs it names are above it, and a function's once every body is checked, in one walk of the calls that also finds the inline functions that call themselves (`Checker::put_in`). A value that would take a body over the limit is not put in at all. The TypeScript compiler has no such limit, so the fuzzer does not compare a program over one.

## Milestones

1. This page, the crates, CI, the spec runner, the comparison, the no-panic test.
2. Scalars, functions, control flow, exact constants, inline tests.
3. Value types in registers: structs, tuples, fixed arrays, operand-driven inference over them.
4. Memory: pointers, slices, data layout, arrays through their address, range proofs.
5. Enums, optionals, brands.
6. Generics and generic types, checked once.
7. Modules, the host contract, `export def`.
8. Command parity: `wasm -O`, `--release`, sizes, source maps, `fmt`, `lib`; the corpus games build and pass. What does not wait for the language is done ([Commands](#commands)): the flags, the optimizer, `--size`, `lib`, `run`, `test` and `fmt`.
9. The language server and the extension, desktop and web, on the wasm core. What the syntax, the diagnostics and the formatter answer is done, and the module for the web worker ([The language server](#the-language-server)); what needs the checker is next.
10. The flip: release from Rust, repin goldens and `wat` blocks, freeze the TypeScript compiler as an oracle.
