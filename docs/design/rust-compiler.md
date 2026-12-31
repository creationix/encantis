# The compiler in Rust

**Status:** work in progress. The compiler under `crates/` grows beside the TypeScript one in `packages/`, which stays the released compiler until the Rust one passes the whole spec ([the second attempt](../../devlog/rust.md), [the rules of the rewrite](../../devlog/rewrite-rules.md), [TS-isms](ts-isms.md)). This page says how it is built and how it is checked, so that a milestone can be picked up from here.

## What it does today

Programs of numbers and booleans go all the way: functions, nested functions with what they capture, inline functions, method calls, named results, `def` and `global`, `let`, assignment, `if`/`elif`/`else` as statements and values, `while`, `loop`, `do`, `for i in n`, `break`/`continue`/`return` with `when`, `defer`, `assert`, inline `test` blocks with their groups and their own declarations, casts (`as`, `to`, `asbits`, `within`, `:`), the float and bit builtins, literal types and exact constants. Everything else is one diagnostic, `X is not supported by the new compiler yet`, and no module: never a wrong answer.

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

Heavy runs (a full build, the tests, the comparison) are made on a build machine, not on a laptop: the first build compiles `wasmtime`.

## Decisions

- **The binary is written directly.** There is no text stage and no assembler, so the limits that were wabt's are gone ([TS-isms 1](ts-isms.md)). One guard is left: a function's `if`s, `block`s and `loop`s nest at most 10000 deep.
- **A chain of `elif`s is one node.** `Instr::Chain` holds its tests in a row and is written as `if`s in `else`s in a loop, so a chain's length costs the compiler no stack and has one form.
- **The compiler's own locals are named by order**, `$__tmp_0`, `$__tmp_1`, after the locals the source declares ([TS-isms 2](ts-isms.md)).
- **No optimizer of its own.** The plain output is what a hand-writer emits. `-O` and `--release` stay binaryen's, added with the command parity milestone.
- **`wasmtime` runs the tests**, on one instance as the reference says, with a fuel bound for each test.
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
8. Command parity: `wasm -O`, `--release`, sizes, source maps, `fmt`, `lib`; the corpus games build and pass.
9. The language server and the extension, desktop and web, on the wasm core.
10. The flip: release from Rust, repin goldens and `wat` blocks, freeze the TypeScript compiler as an oracle.
