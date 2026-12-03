#!/bin/bash
# batch.sh from to : per seed, the check at $HEAD, then the raw wrong values at $HEAD and at $PREV, and which
# are new at HEAD and which HEAD fixed (30 items per module; output files in ./out)
here=$(cd "$(dirname "$0")" && pwd)
H=${HEAD:?set HEAD}; P=${PREV:?set PREV}
for s in $(seq $1 $2); do
  timeout 300 node $here/run.mjs $s $H 30 head
  RAW=1 timeout 300 node $here/run.mjs $s $H 30 rh > /dev/null 2>&1
  RAW=1 timeout 300 node $here/run.mjs $s $P 30 rp > /dev/null 2>&1
  h=${OUT:-out}/s$s-rh.raw; p=${OUT:-out}/s$s-rp.raw
  [ -f $h ] && [ -f $p ] || { echo "seed $s: missing raw (compile failed?)"; continue; }
  echo "seed $s: raw wrong prev $(grep -c . $p) head $(grep -c . $h) newly-wrong $(comm -13 <(sort $p) <(sort $h) | wc -l) fixed $(comm -23 <(sort $p) <(sort $h) | wc -l)"
  comm -13 <(sort $p) <(sort $h) | head -3 | sed 's/^/   NEW: /'
done
