# semantics

Programs whose meaning is computed from the reference alone, then compared with what the compiler builds.

## stack/ (gen.ts, fz.ts, vp.ts, cmp.ts)

- `gen.ts`: a generator of small typed programs with an oracle of its own. Every expression carries the
  static type the reference gives it and a JS function that computes its value (integers as BigInt wrapped
  to the type, f32 through `Math.fround`). It avoids traps and anything the reference leaves open.
  `FZ_NOROT=1` leaves out rotations.
- `fz.ts`: runs batches of generated programs through `vp.ts` at each level and sorts the outcomes:
  OK (values must equal the oracle's), REJECT (listed by message shape), INVALID or THROW (violations;
  "as 0.2.1" when release 0.2.1 fails the same way). Failing programs are written under `fz/<class>/`.
- `vp.ts`: the independent verifier probe. Cases in one file, separated by `### name`, go through the CLI's
  own path (loadModule, typecheckProgram, programToWat, wabt validate, run); a line `//> expr` is a JS
  expression over the exports `e` that must hold.
- `cmp.ts`: runs `vp.ts` on one cases file at several levels and prints, per case, which levels agree.

Run (each level's checkout comes from `ROOT_<level>`):

    ROOT_main=<checkout> ROOT_L1=<checkout> ROOT_L2=<checkout> ROOT_W3=<checkout> ROOT_W4=<checkout> \
      bun fz.ts <firstSeed> <batches> <perBatch> [levels...]        # default levels L1 L2 W3 W4
    FZ_STRICT=1 bun fz.ts ...                                       # only programs 0.2.1 accepts too
    bun vp.ts <checkout> <cases.txt> [--json] [-v]
    ROOT_main=... ROOT_L1=... bun cmp.ts <cases.txt> [levels...]    # default main L1 L2 L3 L4

Seeds and sizes: batches of 100 programs; first batches 200-205 (strict), 300-305 (open), 400-404
(no rotations), 500-503, 600-602 and 700-703 (the same three settings, run again later).

Commits: the four stacked levels of 17 November 2026: L1 `claude/operand-types`, L2
`claude/builtin-operands`, L3 `claude/aggregates-in-memory`, L4 `claude/comptime-generics`
(W1..W4 the same branches' worktrees; heads during the review included d29f1a0, 63a953f and 07201b2;
B1..B4 the heads before that round: 493df97, 32b303e, 9072c3a, 39cf896); `main` = release 0.2.1, 2ba1c05.

## operands/ (oracle.ts, convoracle.ts)

- `oracle.ts`: every binary operator on every accepted pair of integer and float operand types, built and
  run, compared with BigInt / Math arithmetic in the common type. The second argument says what `>>>`
  means (default `shr`).
- `convoracle.ts`: every cast and implicit widening between integer and float types against a
  BigInt/Number oracle.

Run from a folder where the `wabt` package resolves (for example inside an encantis checkout):
`bun oracle.ts <checkout> [shr]`, `bun convoracle.ts <checkout>`. Exhaustive over the type pairs, no seed.

Commits: `claude/operand-types` (level 1 above; reviewed at d29f1a0, last head 88020ff). The exact commit
of each run is unknown.

## enum-layout/ (model.mjs, gen.mjs, emit.mjs, run.mjs)

`model.mjs` is an independent model of reference 2.9 (registers and memory), written from the reference
text (2.2, 2.9 Stack/Memory Representation, 9.3, 9.6). `gen.mjs` and `emit.mjs` write a module of random
enums with values in every position; `run.mjs` compiles it (`compile` and `wasm`) and checks every value's
registers and bytes against the model.

    node run.mjs <seed> [enums=6] [checkout=.]      # BIG=<p> changes the share of large payloads

Output goes to `out/<checkout name>-s<seed>.*`. Seeds 10-80, 100-190 and 200-265 were run.

Commits: enums review round 2: head c3ba480, before the round 2cfd15d, the base 0fb5a9f
(`claude/compiler-fixes`) and main f57f815.

## compare-builds/ (callall.mjs, runall, callgrid.mjs, cmp3, w1) - recovered

- `callall.mjs file.wasm`: the result of every exported zero-argument function (`-0` shown as such).
- `runall file.ents [builds...]`: builds the file at each build and prints `callall` side by side.
- `callgrid.mjs file.wasm fn n`: `fn(a, b)` for all a, b < n, each call on a fresh instance.
- `cmp3 file.ents [fn=run] [n=5]`: a hash of that grid at each build, or the compile error.
- `w1 <build> file.ents [cmd=wasm] [timeout=60]`: one CLI command at one build, timed.

A build is `head`, `prev` or `main` (the checkouts in `$HEAD`, `$PREV`, `$MAIN`) or a path to a checkout.
They were used in the enums round-6 run-time review with head 32610d6, prev d199c02 and main f57f815:
`runall` over def-evaluation probes (`def h: f64 = 7 / 2`, `def m: f64 = 1 / 0`, data and globals of them),
`cmp3` over programs whose float sums push a function past the nesting limit.
