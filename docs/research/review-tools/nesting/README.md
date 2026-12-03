# nesting

wabt's text reader recurses once per nesting level and runs out of stack on deep code. The compiler
measures each function (`nestingOf` in `packages/compiler/codegen.ts`), refuses or rewrites code past
`MAX_NESTING` (7000 weighted units), and reference 2.12 states the weights. These tools generate deep
programs, run them against an interpreter, and measure where wabt really fails.

The checkouts come from the environment: `HEAD`, `PREV`, `MAIN` (encantis checkouts). Generated programs
go to `$OUT` (default `./out`).

## nz/ and nz2/ (generators with an interpreter)

- `nz/gen.mjs` (round 4): chains of every kind (if/elif, match, if let) nested in one another's arms, last
  else and loop bodies; `run(prog, a, b, c)` interprets the program.
- `nz2/gen.mjs` (round 5): the same plus loops, defers, values, break/continue/return to outer levels,
  enum payloads of several slot shapes through memory, helper functions with arrow bodies and named results.
- `run.mjs <seed> <checkout> <tag> [target] [helperWeight]`: generate, `wasm`, run 12 or 16 inputs against
  the interpreter, then `test` the program's own test block. `nz2/batch.sh from to log <checkout> [tag]`.

Seeds: nz 1-400 at round-4 head f8993dd (prev 603feb5); nz2 1-420 at round-5 head d199c02 (prev f8993dd).

## nz3/ - recovered

nz2's generator with two patches: "deep" leaves (a sum `x + 1 + 1 + ...` or a float sum `0.5 + 0.5 + ...`
of up to `deepMax` terms at any depth, chance `deepChance`, default 0.35) and `noEnum` (no enums, no
helpers). `run.mjs` is nz2's runner (`DEEP_CHANCE=0` gives nz2's programs); `run3.mjs <seed> [target]
[deepMax]` builds at HEAD, PREV and MAIN, runs 16 inputs against the interpreter at each, tests at HEAD,
and says whether HEAD and PREV wrote the same WAT.

    HEAD=<checkout> PREV=<checkout> MAIN=<checkout> node run3.mjs 7 70 90
    NOENUM=1 node run3.mjs ...           # without enums
    ./batch.sh from to [noenum]          # target 40 + (s*37) % 100, deepMax 50 + (s*53) % 120
    ./batchq.sh from to [noenum]         # deeper: target 55 + (s*37) % 60, deepMax 90 + (s*53) % 80
    ./batch-orig.sh from to              # nz2's programs at HEAD

Seeds: 1000-1299 (no enums) and 2000-2149 (enums) with `batch.sh`; 3000-3059 (no enums) and 4000-4029
(enums) with `batchq.sh`; 5000-5040 with `batch-orig.sh`. Commits: enums round 6, HEAD 32610d6,
PREV d199c02, MAIN f57f815.

## nz5/ - recovered

Conditions of every shape nested in one another: `||` and `&&` chains (interpreted with `&&` binding
tighter), `!`, match and if as bool values, if/elif, while with such conditions, for loops and matches.
Integer and float comparisons; targets of 3000 to 9000 weighted units.

    HEAD=... PREV=... MAIN=... node run.mjs <seed> [target]     # TAGS=head,prev to skip a build
    ./batch.sh from to [fixed]          # with a third argument: target 6200 + (s*137) % 1600

Seeds: 10-160 (own targets) and 500-640 (fixed targets) at HEAD 32610d6, PREV d199c02, MAIN f57f815;
the fixer reran 10-69 and 600-640 at the fixed enums branch against 32610d6.

## mix/ - recovered

`gen.mjs <seed> <out.wat>`: one function made of a random repeating unit of nesting steps (add, eqz, if in
condition/then/else, block, labelled block with br_if, loop, call, select, tee, store, br_if) around a leaf
(including decimal float constants), as deep as HEAD's `nestingOf` allows (at most 7000; `CAP` limits the
steps). `run.sh from to` writes each and reads it with `../wabt-probes/r6/one.mjs`; a failing `.wat` is
kept. Seeds 6-400 at HEAD 32610d6.

## depth/

- `deepest.ts file.wat` (recovered): per function, the weighted nesting by the round-6 rules (block or loop
  50, if 46, 28 or 30 in a condition, decimal float constant 1200, other instructions 30) and the path of
  words to the deepest point. `MIN` (default 6000) hides shallow functions.
- `refnest.ts file.wat` (recovered): the nesting of `$f` as reference 2.12 states it (a block or loop 50
  wherever it is, an if 46 or 28 in another if's condition, a decimal float 1200, others 30). It showed a
  244-test `||` chain with a 70-arm match as a condition counted 6986 by the compiler and 7006 by the text.
- `callgrid.mjs`, `cmp3`: as in `semantics/compare-builds`; used to check that functions rewritten flat
  compute what they did before.

## wabt-probes/

- `r5/` (enums round 5, head d199c02): `pats.mjs` (nesting patterns: add chains, ifs, blocks, loops,
  float constants, calls ...), `wabtprobe.mjs` (HEAD's wabt; a binary search of the deepest each pattern
  wabt reads, next to `nestingOf`), `slots.py` (payload slot shapes and their model) and
  `deeptest.py N out.ents` (a deeply nested match program).
- `r6/` - recovered (round 6, HEAD 32610d6): `pats.mjs` (more patterns: conditions that are blocks, loops
  or ifs, float leaves, `tcbLeaf` with any leaf), `gen.mjs pattern n text out.wat`, `one.mjs file.wat`
  (exit 0: wabt reads and validates it and binaryen agrees, by function bodies or else by results on sample
  inputs; 1 wabt error; 4 they differ; 5 binaryen failed), `nest.ts file.wat`, `rng.sh pattern text from
  to [step]` and `maxn.sh pattern text lo hi` (first n at which wabt fails). They measured reference
  2.12's counts (151 ifs, 139 blocks or loops, 233 other instructions, 248 tests of an `||` chain).

wabt 1.0.39 and binaryen 129.0.0 (from the checkout's `node_modules`).
