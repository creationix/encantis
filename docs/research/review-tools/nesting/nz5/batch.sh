#!/bin/bash
# batch.sh from to [fixed] : run.mjs per seed. Without a third argument the target is the generator's own
# (3000..9000); with one, 6200 + (s*137) % 1600 (the deeper sweep). HEAD, PREV, MAIN as for run.mjs.
here=$(cd "$(dirname "$0")" && pwd)
for s in $(seq $1 $2); do t=; [ -n "$3" ] && t=$(( 6200 + (s * 137) % 1600 )); timeout 400 nice -n 10 node $here/run.mjs $s $t 2>&1 | head -2; rm -f ${OUT:-out}/c$s-*.wasm; done
