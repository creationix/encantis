# differential

Fuzzers that compare two builds, or a build with a JavaScript model of the same program.

## constants/ (gfuzz.ts, fuzzconst2.ts)

- `gfuzz.ts <checkout> <count> [seed]`: random constant expressions; a global started with one must hold
  what the same expression gives in a function (`V=1` prints each case).
- `fuzzconst2.ts <checkout> [count=500] [seed=1]`: random constant expressions used as an index, a mask, a
  modulus, a shift count, a bound and a memset length on a 16-byte buffer. Whatever the checker accepts is
  run over edge inputs and must not write outside the buffer.

Commits: the stacked levels (see `semantics/README.md`), mainly level 1 `claude/operand-types` and the
merged levels above it; seeds of the individual runs unknown.

## nested-closures/fuzz2.ts

Random programs with nested functions, built by the compiler under test and also evaluated as JavaScript
closures (captures by reference). Any difference in `run(p0, p1)` is written to `$OUT` (default
`fuzz-fails/`) with the program and its JS.

    WT=<checkout> SEED=1 N=200 bun fuzz2.ts       # NARROW=1, DEFER=1, CLASH=1, GEN=1, MASK=..., DUMP=1 vary the programs

Commits: the merge review of `claude/compiler-fixes` (0fb5a9f) into `claude/nested-functions` (bd999c5),
main f57f815. Its last runs (elif-let chains, signed counts, NARROW=1) found no failures.

## nested-instances/ (gen.ts, cmp.ts)

- `gen.ts <seed> <outdir>`: a random program of several modules sharing site-dependent generic instances.
- `cmp.ts <checkout> <entry.ents> [--wat]`: builds the program without and with tests, assembles both, and
  compares every `addr_*` export and the memory up to `size()` between the two builds (`KEEP=1` keeps files).

Commits: nested functions round 7, 44a4c39 against 7bd74c0, main f57f815, and checkouts of several earlier
commits of the branch.

## loops/ (fuzz.ts, cmp.ts, probe.ts)

- `fuzz.ts <seed> [count=20]`: random loop nests (count loops, array and slice walks) written to `$OUT`
  (default `fuzz/`), each compared by `cmp.ts`.
- `cmp.ts <file.ents>`: runs `probe.ts` at `$MAIN` and `$BRANCH` and prints each call whose result differs
  between them, or between the debug, `-O` and `--release` builds of one of them (`ALL=1` prints every call).
- `probe.ts <checkout> <file.ents>`: builds the file three ways and calls each export named in its
  `// call: f(1, 2)` lines on a fresh instance; prints JSON.

Seeds 1-6 (90 files of 24 calls in three modes for seeds 2-4). Commits: `claude/loop-lowering` 1f63563
against main a8d09d4.

## generic-twins/ (tw.ts, fuzzdiff.ts)

- `tw.ts [--wat] [--tests] <probe.g.ents>...`: each generic source is built by the merged compiler
  (`TW_HEAD`), its hand-written twin `probe.h.ents` by the base compiler (`TW_BASE`); the wasm must be
  byte-identical, with both assemblers.
- `fuzzdiff.ts <rounds> <twin.h.ents>...`: random small edits of hand-written sources; the base
  (`ENC_BASE`) and merged (`ENC_HEAD`) compilers must agree on everything: parse result, errors with their
  offsets, warnings, WAT, or the exception text.

Commits: `claude/generic-types` d409d92 against `claude/comptime-generics` 39cf896.

## comptime-values/ (twins.ts, vfuzz.ts, lib.ts)

- `twins.ts <dir> [pattern]`: each `<name>.generic.ents` built by the head compiler (`ENC_HEAD`) and its
  `<name>.twin.ents` by the base compiler (`ENC_BASE`), each through both assemblers; all four wasm must
  be equal.
- `vfuzz.ts <seed> [count=50] [paren]`: random generic functions with value parameters and their twins
  made by writing each value parameter's number in place of its name; the programs must build to the same
  wasm. `lib.ts` holds the shared build helpers.

Commits: `claude/comptime-values` f46aa1b against main 03225bc.

## snapshots/snap.ts

`bun snap.ts <compiler-root> <out.json>`: compiles every `.ents` of a checkout (`SOURCES`, default the
compiler root: examples, lib, compiler tests and fixtures, spec) as a program with and without tests and
as a lone module, and every `ents` block of the docs, and writes one JSON of outputs. Two snapshots (base
and head) are then compared key by key.

Commits: `claude/generics-modules` b4da810 against `claude/language-decisions` b98d864.

wabt 1.0.39 throughout.
