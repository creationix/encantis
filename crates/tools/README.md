# Tools of the Rust port

Each compares a part of the port (`crates/encantis-compiler`) with the TypeScript compiler (`packages/compiler`), which is the oracle. Run them from the repository's root, after `bun install`. What they write goes under `target/`.

## Parser

```bash
bun crates/tools/gen-grammar.ts                      # parser/grammar.rs from encantis-grammar.ohm
bun crates/tools/parser-oracle.ts                    # every source of the repository: the two ASTs, or the two lists of errors
bun crates/tools/parser-oracle-fuzz.ts extra.json    # more cases: corners, and every case cut short or with a token put in
bun crates/tools/parser-oracle.ts target/parser-oracle-fuzz extra.json
bun crates/tools/parser-oracle-diff.ts <case id>     # where the two results of a case first differ
```

## Checker

### The repository, as it is

```bash
bun crates/tools/oracle.ts                           # target/oracle/spec.json, files.json: what TypeScript says
cargo run --release --example oracle_diff -p encantis-compiler -- spec  [-v] [filter]
cargo run --release --example oracle_diff -p encantis-compiler -- files [-v] [filter]

bun crates/tools/oracle.ts --extra <dir>             # the .ents files of another checkout, as programs: extra.json
cargo run --release --example oracle_diff -p encantis-compiler -- extra [-v] [filter]
```

A case is the same when its errors are: offsets, messages and notes, in order.

`bun crates/tools/checker-free-oracle.ts` writes what the free functions of `checker.ts` give (`checker/free.oracle.txt`), which the unit tests of `checker/free.rs` compare against.

### Mutants (`checker-fuzz.ts`, `checker_fuzz`)

`checker-fuzz.ts` writes a file of cases, one JSON object a line, each with what TypeScript says of it; the example `checker_fuzz` reads the file and compares. Both are one long-running process.

```bash
# the corpus as it is, with the tables of every source that checks
bun crates/tools/checker-fuzz.ts target/fuzz/base.jsonl --no-mutants [--extra <dir>]
cargo run --release --example checker_fuzz -p encantis-compiler -- target/fuzz/base.jsonl

# mutants of every source checked as one module (12 a source by default; --per N, --seed N for other ones)
bun crates/tools/checker-fuzz.ts target/fuzz/m.jsonl --stage modules [--per 12] [--seed 1] [--extra <dir>]
cargo run --release --example checker_fuzz -p encantis-compiler -- target/fuzz/m.jsonl

# mutants of the programs: every file that imports source files, one of its files changed
bun crates/tools/checker-fuzz.ts target/fuzz/p.jsonl --stage programs [--per 12] [--extra <dir>]
cargo run --release --example checker_fuzz -p encantis-compiler -- target/fuzz/p.jsonl
```

The corpus of `modules`: the spec blocks (those with expected errors too), the `.ents` files of `examples/`, `lib/` and the fixtures, those of `--extra <dir>`, and the sources written in the compiler's unit tests (`packages/compiler/*.test.ts`: every string or template literal that parses as a module and declares something). A module is checked with `typecheck(module, { source })`; a program with `typecheckProgram`, without and with its tests, from files held in memory.

A case is the same when its errors are and, for a module without errors, when the tables `dump_of` writes are: `types`, `symbols`, `references`, `symbolRefs`, `symbolDefOffsets`, `fieldNames`, `funcNames`, `instances`, `externs`, `varFrames`, `patternEnums`, `unseen`, the warnings, and by node `exprTypes`, `coercions`, `calls`, `fieldOrder`, `unproven`, `addressed`, `fills`, `variants`, `payloads`, `nested`, `nestedCalls`. A panic of the Rust checker is a difference unless TypeScript threw on the case too.

`checker_fuzz` prints the differences grouped by the first message only one side has (names and numbers left out), most frequent first, with one case of each, and writes the cases that differ, with what Rust said, to `<cases>.diff.jsonl`. More:

```bash
checker_fuzz <cases.jsonl> -v --only <part of an id>     # the two results of the cases whose id has the part
checker_fuzz --check <file.ents> [--dump]                # what Rust says of one file, as one module
```

It runs on a thread with a large stack. Where it dies all the same, `<cases>.diff.jsonl.at` names the case it died on. A case on which Rust takes more than ten times as long as TypeScript, and more than half a second, is printed as `SLOW`.

A difference that is fixed gets a test in `crates/encantis-compiler/tests/checker_regress.rs`: the smallest source that shows it and the errors TypeScript gives.
