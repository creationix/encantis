#!/bin/bash
# batch.sh from to [noenum] : run3.mjs per seed with target 40 + (s*37) % 100 and deepMax 50 + (s*53) % 120.
# A third argument (any text) leaves enums out (NOENUM). HEAD, PREV, MAIN as for run3.mjs.
here=$(cd "$(dirname "$0")" && pwd)
for s in $(seq $1 $2); do t=$(( 40 + (s * 37) % 100 )); d=$(( 50 + (s * 53) % 120 )); NOENUM=$3 timeout 400 node $here/run3.mjs $s $t $d 2>&1 | head -3; rm -f ${OUT:-out}/s$s-*.wasm; done
