# floats

## fz/ (model.mjs, gen.mjs, run.mjs, batch.sh)

`model.mjs` is an independent model of float constants from reference 2.10 and 3.1: each expression's
type at its use, its value computed step by step in that type (each step rounded to it), then widened to
the slot. `gen.mjs` writes one module of float constants in every place (code, globals, defs, data,
arguments ...); `run.mjs` builds it and compares every value with the model.

    node run.mjs <seed> <checkout> [items=40] [tag]      # RAW=1 writes the raw list of wrong values
    HEAD=<checkout> PREV=<checkout> ./batch.sh from to    # wrong values new at HEAD, and fixed by it

Seeds 5001-6039 (47 seeds, 30 items each) at enums round-5 head d199c02 against prev f8993dd.

## f32/ (gen.py, check.mjs, run.sh) - recovered

`gen.py seed count` writes `m<seed>.ents` and `m<seed>.json`: decimal literals (random; exactly halfway
between two f32s; a little either side of halfway with 20-60 digits; subnormals; the largest and smallest
f32s; negated) and the correctly rounded f32 of each, computed exactly with Python fractions (ties to
even). Each literal is written in about thirty places: return values, parentheses, negation, `:f32`,
widening to f64, f64 code, globals, defs, untyped defs, lets, data, data of a def, f64 data, repeats,
match patterns, enum payloads in globals and data, struct fields in globals, lets and data, arrays and
table rows. `check.mjs m.wasm m.json` compares every place with the exact bits.

    HEAD=<checkout> PREV=<checkout> ./run.sh <seed> <count> [head|prev|main|<checkout>...]

Seeds: 1 (40 literals), 2 (150), 10-49 (200 each), 100 (60), 101-115 (200 each), 102 (200, at PREV), at
HEAD 32610d6 and PREV d199c02 (enums round 6); then 1-24 (40 each) on the fixer's tree of `claude/enums`
(the fix commits after 32610d6; the branch's last head is e0f6625).

## data-numbers/ (h.ts, datanum.ts, f32c.ts)

- `h.ts`: a shared harness. It checks a one-module source at a root and compiles it when it checks; roots
  by name come from `ROOT_OLD`, `ROOT_NEW` and `ROOT_MAIN`.
- `datanum.ts out.txt`: number data of every integer and float type given edge integer and float literals,
  constant expressions (`7 / 2`, `1 / 0`, `-(0:f32)` ...) and defs, at `old` and `new`: accepted or refused,
  and the stored value.
- `f32c.ts`: decimal edge values (`1e-45`, the largest f32, the smallest normal, halfway cases) through
  casts and data, against `Math.fround`, at `old` and `new`.

Commits: enums round 5, old f8993dd, new d199c02, main f57f815.

wabt 1.0.39 throughout.
