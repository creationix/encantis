#!/bin/bash
# Reference 2.12 (32610d6): "`x == 0 || x == 1 || ...` is within it up to 248
# tests". As a value it is; as the condition of an `if` 248 tests are over the
# limit, and as the condition of a `while` 244 are; main assembles and runs both.
# Usage: bash r4-doc-chain-in-condition.sh [prev|head|main|/path]
B=$SCRATCH/enums/verify-r6/lens-editor
W=${1:-head}; case $W in main) W=$MAIN;; /*) ;; *) W=$B/$W;; esac
export TMPDIR=$TMPDIR
cd $B/d
for f in ret248 ret249 if247 if248 while242 while244 while248; do
  echo "$f: $(timeout 300 bun $W/packages/cli/src/cli.ts test $f.ents 2>&1 | tail -2 | tr '\n' ' ' | sed 's|.*/d/||' | cut -c1-110)"
done
