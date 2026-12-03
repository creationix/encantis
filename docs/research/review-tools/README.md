# Review tools

The generators, oracles and corpora that the review rounds of #259 (loop lowerings), #263 (compiler fixes),
#268 (nested functions) and #271 (enums) used, with those of the November 2026 reviews they grew from (the
operand/builtin/aggregate/generics stack, comptime values, generic types and modules, the reference rewrite and
the idiomatic examples), and ten of the workflow scripts that ran the review loops. They are kept for two uses:
as regression tests for the compiler, and for checking a rewrite of the compiler against the TypeScript compiler
(run both on the same generated programs and corpora, and compare what they accept, say and compute).
Research tools; not wired into CI.

| folder | what is in it |
| --- | --- |
| [`semantics/`](semantics/README.md) | programs with an oracle of their own: the stack generator, operator and conversion oracles, the enum layout model, result comparison across builds |
| [`nesting/`](nesting/README.md) | the nesting-limit generators (nz, nz2, nz3, nz5, mix), depth measures and the wabt depth probes |
| [`floats/`](floats/README.md) | the float-constant model, the exact f32 rounding sweep and the number-data probes |
| [`differential/`](differential/README.md) | fuzzers that compare two builds, or a build with a JavaScript model |
| [`checker/`](checker/README.md) | probe generators and batch checkers for what the checker accepts and says |
| [`editor/`](editor/README.md) | rename, hover and query sweeps through the CLI and the language server |
| [`examples-oracle/`](examples-oracle/README.md) | known-answer and model oracles for the programs in `examples/` (the differential oracle of #165 is [`../examples-oracle/`](../examples-oracle/README.md)) |
| [`corpus/`](corpus/README.md) | review repros, the cold-reader exam programs and the spec probes written from the reference |
| [`review-loop/`](review-loop/README.md) | ten workflow scripts that show the review loop (lenses, fix stage, merge review, write/review/fix) |

Common conventions:

- A tool never has a checkout path built in. It takes the encantis checkout(s) as an argument or from the
  environment (`HEAD`, `PREV`, `MAIN`, `ENC_HEAD`, `ENC_BASE`, `ROOT_<name>`, ...), as each README says.
  "A checkout" means a clone of encantis at the named commit with `bun install` done.
- TypeScript tools run with `bun`; `.mjs` tools with `node` (or `bun`); `.py` with python 3.
- Every tool here was run with the wabt npm package 1.0.39 (and binaryen 129.0.0 where used) from the
  checkouts' `node_modules`.
- Files marked "recovered" lived only in a temporary folder; they were rebuilt from the commands that
  wrote them, taking the last version of each file.
- Only sources are kept: compiled `.wasm`/`.wat`, logs, run outputs and files over 64 KB are left out.
