#!/bin/bash
# batchq.sh from to [noenum] : as batch.sh with deeper programs: target 55 + (s*37) % 60, deepMax 90 + (s*53) % 80,
# files named q<seed>-<target>.
here=$(cd "$(dirname "$0")" && pwd)
for s in $(seq $1 $2); do t=$(( 55 + (s * 37) % 60 )); d=$(( 90 + (s * 53) % 80 )); PREFIX=q NOENUM=$3 timeout 400 nice -n 10 node $here/run3.mjs $s $t $d 2>&1 | head -2; rm -f ${OUT:-out}/q$s-*.wasm; done
