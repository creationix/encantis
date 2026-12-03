#!/bin/bash
# batch-orig.sh from to : nz2's programs (DEEP_CHANCE=0) through run.mjs at $HEAD, tag head
here=$(cd "$(dirname "$0")" && pwd)
for s in $(seq $1 $2); do DEEP_CHANCE=0 timeout 400 nice -n 10 node $here/run.mjs $s "${HEAD:?set HEAD}" head 2>&1 | head -4; echo "rc=$? seed=$s"; rm -f ${OUT:-out}/n$s-*; done
