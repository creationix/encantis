#!/bin/bash
# maxn.sh pattern text lo hi : the first n in lo..hi at which wabt fails, with its nesting
# (HEAD = an encantis checkout; TO = wabt timeout in seconds, default 20)
here=$(cd "$(dirname "$0")" && pwd); work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
k=$1; t=$2; f=$work/mx-$k.wat
for n in $(seq $3 $4); do bun $here/gen.mjs $k $n "$t" $f; timeout ${TO:-20} bun $here/one.mjs $f > /dev/null 2>&1; rc=$?; if [ $rc -ne 0 ]; then echo "$k '$t' first-fail n=$n rc=$rc nest=$(bun $here/nest.ts $f)"; exit; fi; done; echo "$k '$t' no fail up to $4"
