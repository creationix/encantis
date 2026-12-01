#!/bin/bash
# rng.sh pattern text from to [step] : per n, nestingOf of the function and what wabt makes of it
# (HEAD = an encantis checkout; TO = wabt timeout in seconds, default 30)
here=$(cd "$(dirname "$0")" && pwd); work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
k=$1; t=$2; f=$work/rng-$k.wat; o=$work/rng-$k.out
for n in $(seq $3 ${5:-1} $4); do bun $here/gen.mjs $k $n "$t" $f; d=$(bun $here/nest.ts $f); timeout ${TO:-30} bun $here/one.mjs $f > $o 2>&1; rc=$?; echo "$k '$t' n=$n nest=$d rc=$rc $(grep -v '^Aborted()$' $o | head -1 | cut -c1-100)"; done
