#!/bin/bash
# batch.sh from to log root [tag=head] : run.mjs per seed at one encantis checkout; per-seed exit codes go to <log>.rc
here=$(cd "$(dirname "$0")" && pwd)
root=$4; tag=${5:-head}
for s in $(seq $1 $2); do timeout 400 node $here/run.mjs $s $root $tag; echo "rc=$? seed=$s" >&2; done > $3 2>$3.rc
