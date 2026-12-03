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

## Editor modules and language server

What these write is under `target/oracle`.

- `query-oracle.ts` — `bun crates/tools/query-oracle.ts [--extra <dir>] [--out <file>] [--brief]`: what the TypeScript editor modules say (meta.ts: the meta.json; queries.ts: hover, definition, references, signature and rename at every place an identifier starts and every fifth offset inside one, document and workspace symbols; formatter.ts: the formatted text) of every `.ents` file of `examples/`, `lib/` and `packages/compiler/tests/fixtures/` and of every ```` ```ents ```` block of `spec/*.md` and `docs/encantis.md` that parses as a module, one case a line in `target/oracle/queries.jsonl`. `cargo run --release --example query_dump` answers every case again in Rust and compares. `--extra <dir>`: the `.ents` files of another directory instead (`queries-extra.jsonl`, compared with `query_dump --file target/oracle/queries-extra.jsonl`). `--out` and `--brief` write the fixture of `cargo test -p encantis-compiler --test editor` (the command is in the tool's header).
- `fmt-oracle.ts` — `bun crates/tools/fmt-oracle.ts [--out <file>]`: what the TypeScript formatter makes of every `.ents` file git tracks, one file a line in `crates/encantis-compiler/tests/fixtures/fmt.jsonl` (the hash of its text, the hash of the formatted text, and the formatted text where it is not the file's own). The fixture of `formatter_is_the_typescript_one_on_the_repository` in `cargo test -p encantis-compiler --test editor`, which formats each file that is still the text recorded and lists the others, to be recorded again.
- `query-sources.ts` — `bun test --preload ./crates/tools/query-sources.ts packages/compiler/queries.test.ts packages/compiler/meta.test.ts ...`: keeps every module source the TypeScript tests parse in `target/oracle/sources`, and every program a test loads from files of its own in `target/oracle/programs`, for `query-oracle.ts --extra` to ask its questions of them too (delete the generated sources of several hundred kilobytes first: `find target/oracle/sources -size +20k -delete`).
- `lsp-oracle.ts` — `bun crates/tools/lsp-oracle.ts [--only <part of a path>] [--places <n>]`: drives the TypeScript language server (packages/lsp) in this process, on a real connection, through a session for every `.ents` file of `examples/`, `lib/` and the compiler's fixtures (opened; every feature asked at the places identifiers start and of the whole document; edited — a line deleted, a syntax error written and taken out, a name renamed by an edit — and asked again; what it imports opened and edited beside it; the modular examples once more as a web editor's files, which the server asks the client for), and keeps every message in and out, one session a file of `target/oracle/lsp/driver` (gzipped JSON lines). `cargo run --release -p encantis-lsp --example lsp_replay` gives the Rust server the same messages and compares, counting by feature.
- `lsp-record.ts` — `bun test --preload ./crates/tools/lsp-record.ts packages/lsp/src/serve.test.ts packages/lsp/src/editing.test.ts`: keeps what the TypeScript server's own tests ask of each server they start and what it answers, as sessions of `target/oracle/lsp/tests`, which `lsp_replay` replays too. Their concatenation is the fixture of `cargo test -p encantis-lsp --test replay` (the command is in that test's header).
- `lsp-stdio.ts` — `bun crates/tools/lsp-stdio.ts [--rust "<command>"] [--most <n>] [session ...]`: the server end to end. Spawns the Rust command (default `target/release/examples/lsp_stdio`, built with `cargo build --release -p encantis-lsp --example lsp_stdio`; give `--rust "encantis lsp"` once the CLI has it) and `bun packages/cli/src/cli.ts lsp`, writes both the framed messages of the sessions `lsp-oracle.ts` wrote for files on disk, and compares the framed messages each writes, and that each exits with 0.
- The VS Code extension's bundled servers (`packages/extension/dist`, the Rust server as a WebAssembly module) are given the sessions of `lsp-oracle.ts` by `node packages/extension/test/replay.mjs [desktop] [web] [--sample <n>]`, after `bun run build:ext`: the desktop server as a process on stdin and stdout, reading the disk, on the sessions of files on disk; the web server as the worker's script, on the sessions of a web editor's files. Its header says what is compared.

## Timing

`cargo run --release --example bench -p encantis-compiler -- [-n N] [--wat] [--tests] [--modules] [--edit] <entry.ents>` reads, parses, checks and (with `--wat`) compiles a program N times in one process and prints the time of each phase (the first pass, which is a cold process's, then the best and the mean of the others) and the allocations of a pass. `--modules` lists the check of each module; `--tests --edit` times what the language server does after an edit: the entry file parsed again, the whole program checked again. It is the CLI's `check` and `wasm` without the process start and without assembling. The compiler has no clock (it builds for wasm32-unknown-unknown): the phases are marked through `prof.rs`, which the example listens to.

Wall time on a busy machine says little. `valgrind --tool=callgrind target/release/examples/bench -n 1 ...` counts instructions, the same each run, and `callgrind_annotate --inclusive=yes` says where they go; `valgrind --tool=dhat` says where the allocations are made.
