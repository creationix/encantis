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

More mutations: `--splice` lets a mutant take a declaration or a statement of another source of the corpus, and `--many` makes three to seven changes at a time where the default is one to three.

The corpus of `modules`: the spec blocks (those with expected errors too), the `.ents` files of `examples/`, `lib/` and the fixtures, those of `--extra <dir>`, and the sources written in the compiler's unit tests (`packages/compiler/*.test.ts`: every string or template literal that parses as a module and declares something, a template's `${NAME}` read from the file's string constants). The corpus of `programs`: every one of those files that imports source files, with the files it loads, and the programs the unit tests write (within one test, each `'name.ents'` followed by a literal or a string constant is a file; each file that imports another is an entry). A program's files are held in memory, under `/v` or `/t`.

What is compared:

- a module: the errors of `typecheck(module, { source })` (offset, message, notes, in order); of the same tree checked a second time (`again`); of a fresh parse checked without tests and without its text, as `encantis compile` does (`plain`); and with `defaultInt: 'i64', defaultFloat: 'f32'`, the errors and the `types` table (`wide`).
- a program: its load errors and the errors of `typecheckProgram`, without and with tests.
- the tables of the result (`dump_of` in `checker_fuzz.rs`, `dumpOf` in `checker-fuzz.ts`), for a module without errors or shorter than 3000 characters (the editor reads the tables of a source with errors too), and for each module of a program without errors and under 40000 characters: `partial`, the warnings, `types`, `symbols`, `references`, `symbolRefs`, `symbolDefOffsets`, `fieldNames`, `funcNames`, `funcSyms`, `refusedOwn`, `instances` (name, label, arguments, who asked, what it asks for), `externs`, `literals`, `applications`, `calledFromInstances`, `instanceHidden`, `takenOver`, `varFrames`, `patternEnums`, `unseen`, and by node (where it is and its kind) `exprTypes`, `coercions`, `constants`, `calls`, `fieldOrder`, `unproven`, `addressed`, `fills`, `variants`, `payloads`, `leftOut`, `nested`, `nestedCalls`. A table is written as a hash of its lines; `--full-dump` writes the lines, to see what differs.

A panic of the Rust checker is a difference unless TypeScript threw on the case too.

`checker_fuzz` prints the differences grouped by the first message only one side has (names and numbers left out) or the first table that differs, most frequent first, with one case of each, and writes the cases that differ, with what Rust said, to `<cases>.diff.jsonl`. To look at one:

```bash
# the two results of the cases whose id has the part
checker_fuzz <cases.jsonl> -v --only <part of an id>
# a source's mutants are the same ones each run: write them again with the lines of their tables
bun crates/tools/checker-fuzz.ts target/fuzz/one.jsonl --stage modules --only <source name> --full-dump [the same --seed, --splice, --many]
checker_fuzz target/fuzz/one.jsonl -v --only <id>
# what Rust says of one file, as one module
checker_fuzz --check <file.ents> [--dump]
```

A run of 40000 module cases takes about 25 minutes to write (most of it parsing mutants that do not parse) and 5 to compare, and its file is about 100 MB.

It runs on a thread with a large stack. Where it dies all the same, `<cases>.diff.jsonl.at` names the case it died on. A case on which Rust takes more than ten times as long as TypeScript, and more than half a second, is printed as `SLOW`.

A difference that is fixed gets a test in `crates/encantis-compiler/tests/checker_regress.rs`: the smallest source that shows it and the errors TypeScript gives.
