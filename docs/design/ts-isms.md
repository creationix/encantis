# TS-isms in the reference

**Status:** work in progress, 27 December 2026. A list of rules the reference states because of how the TypeScript compiler is built, ranked by [the rules of the rewrite](../../devlog/rewrite-rules.md): what binds the Rust implementation first, what costs the thesis next, what is harmless and stays. Each item names the milestone where it is decided, and its decision is recorded here as it lands, with the commit that carries the reference, the spec case and the Rust compiler together.

The test for every item is the decision procedure of rule 3: does it constrain the Rust architecture, does it violate the thesis (a construct costing more than the wasm a hand-writer would emit), or is it merely arbitrary? Arbitrary is not wrong.

## 1. The nesting limits are wabt's stack — redesign, decide at module emission

Section 2.12 limits a function's nesting in wasm by weights measured on another program's internals: a `block` or a `loop` counts 50 and an `if` 46, "a float constant written in decimals 1200 (wabt reads one with the C library's `strtod`, whose stack frame is 8 KiB)", 7000 in all, with worked examples (139 blocks, 70 `while` loops over the limit, 60 under it, 248 `==` tests in a chain). The wasm reference (11.3) adds that the compiler writes an `if` chain too deep "in the form that nests less" to fit, and the error says what the accident is: "more than the 7000 that wasm text tools read". Section 2.12 also counts the text pipeline itself as a limit: a 2147483647-character string, wabt's 2 GiB, about 200 MB of escaped bytes.

None of this describes the language. All of it describes the TypeScript compiler's choice to write the module as WAT text and let wabt assemble it. A Rust compiler that emits wasm bytes directly has no text to overflow, no stack to spare, and no reason to rewrite deep `if` chains; the weights, the 7000, the rewrites, the text-size limits and the wording all go. What replaces them is one generous recursion guard on the writer, a constant hit by no real program, documented in one sentence.

Spec work at the same commit: the `wat` cases near the limits keep only what stays true, and the worked numbers (139 blocks, 70 loops, 248 tests) go.

## 2. Compiler names carry their place in the source — redesign, decide at codegen

An inlined body's locals are named `$__clamp_x_175`, "with the call's place in the source" (4.9), so that two calls never share one; a loop's pointer is `$__for_ptr_169`. The spec README already works around this: the offsets in the compiler's own names "an edit above the example moves", so they are compared by the order they first appear in, not by value.

That workaround is the evidence. A name built from a character offset makes the module's bytes depend on where the code sits in its file: an edit above moves them, `--expect old.wasm` fails on an unrelated change, and golden hashes break without a behaviour change. A hand-writer names by structure: the second call is `$clamp_x_2`, not `$clamp_x_175`. The Rust compiler names from a structural ordinal (the call site's index within its function), names stay unique and stable under edits above, and the spec runner's offset special case goes.

This changes many `wat` expectations at once, so it lands in one commit at the codegen milestone, together with a check that `--functions` and `--compare` still name functions as the reference says.

## 3. Limits that are the wasm engine's — keep, already principled

The function limits (1000 parameters, 1000 results, 50000 locals, 7654321 body bytes) and the module limits (1000000 globals, 100000 imports, 100000 exports) are the WebAssembly JS API's, and 2.12 says so. They stay, worded as they are.

## 4. Limits the compiler chose — keep the numbers, make them one thing each

These are arbitrary and harmless, so they stay (rule 3), but each should be one constant in the Rust compiler with one test, and a test that pins the reference's prose to the constant, so the two cannot drift:

- a type has at most 65536 parts written out in full (2.11)
- an enum has at most 65535 unit variants, its tag a `u8` or a `u16` (2.9)
- a literal-type operand has at most 256 distinct values, a result at most 256 (4.x)
- brackets and prefixes nest at most 128 deep in source (2.12)
- an array is at most 4294967295 elements and bytes (2.4)

## 5. Data layout starts at 8 — keep

Address 0 is null, and the first block is the first multiple of the greatest alignment, 8 (2.5, 9.0, 9.6). Already principled; listed only so the rewrite knows it was looked at.

## 6. The spec's honesty about this compiler — keep

The spec README says a plain `wat` block is "this compiler's text: another implementation can skip these blocks, or compare them with its own WAT", and an `errors` line "only has to appear somewhere in the error's message". Both loosenesses are what let the Rust compiler differ where differing is right; they stay. The `same-wasm` blocks compare two programs with each other, byte for byte, and say nothing of either compiler; they stay too.

## 7. Wording that names the pipeline — goes with 1

Error messages that say "the 7000 that wasm text tools read" name the accident itself. When 1 lands, the wording says what is left: the guard, if there is one, and nothing more.

## 8. An instance is a copy at offsets of its own — goes, decided at generics

Section 8.4 gives a module fewer than 2^24 (16777216) instances, and has a generic declared within the first 2^28 bytes (256 MiB) of its file. Both are the arithmetic of the TypeScript compiler, which copies the declaration for each instance and places copy `i` at `i * 2^28` in a source that is not there. The Rust compiler copies nothing, so neither number means anything in it.

What stays is the language's: 64 levels of instances, 1000 from one call, and type arguments that grow without end, each an error that shows the chain. What replaces the two numbers is the engine's limit of 1000000 functions in a module, which belongs with those of item 3. The reference describes the released compiler, so its sentence changes when the compiler does.

## Decided

Decisions are appended here as they land, one line each: the item, the decision, the commit.

- **1 and 7, the nesting limits and their wording.** The Rust compiler writes the binary itself, so the weights, the 7000, the flat form of a long `if` chain and the function written again to nest less are gone from it. An `elif` is always an `if` in the `else`; the chain is one node of the compiler's own tree, written in a loop, so its length costs no stack. What is left is one guard: a function's `if`s, `block`s and `loop`s nest at most 10000 deep (wabt's own binary reader, which `lib` goes through, stops between 10000 and 20000). Measured on a chain of `elif`s: 2000 nested arms pass `wasm-validate`, `wasm2c`, gcc and clang; 10000 pass all but clang. The reference (2.12, 11.3) states the new rule and keeps the released command line's beside it until the flip. Landed with the Rust compiler's first lowering, in the pull request of milestones 1 and 2.
- **8, the limits of instances.** The Rust compiler has neither. A module has at most 1000000 functions, declared, nested and instances together, and the call that asks for one more is refused. The reference's sentence stays until the released compiler is the Rust one.
