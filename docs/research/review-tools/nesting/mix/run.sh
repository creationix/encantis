#!/bin/bash
# run.sh from to : for each seed, gen.mjs writes m<seed>.wat in the current folder (HEAD = the encantis checkout
# whose nestingOf is the model) and wabt-probes/r6/one.mjs reads it. Prints the unit, leaf, n, nesting and the
# result code (0 = wabt reads it and binaryen agrees). A failing m<seed>.wat is kept.
here=$(cd "$(dirname "$0")" && pwd)
for s in $(seq $1 $2); do info=$(bun $here/gen.mjs $s m$s.wat); timeout 30 bun $here/../wabt-probes/r6/one.mjs m$s.wat > m$s.out 2>&1; rc=$?; echo "$info rc=$rc $(grep -v '^Aborted()$' m$s.out | head -1 | cut -c1-80)"; [ $rc -eq 0 ] && rm -f m$s.wat; rm -f m$s.out; done
