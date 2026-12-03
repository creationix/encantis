#!/bin/bash
# Reference 2.12 (b9b733a): "That is 140 blocks or loops, 152 ifs or 233 other
# instructions one inside another". 233 instructions one inside another
# compile (add232: x + x + ... 233 deep with its local.get), but 152 ifs one
# inside another, each testing a local and with nothing in its branches, are
# over the limit (7022): an if holds at least its condition; 151 compile.
# Likewise 140 blocks and loops (46 fors in a while, empty body) are 7040:
# the innermost loop holds its br_if; 139 (45 fors in 2 whiles) compile.
# Usage: bash repro/f5-doc-152-ifs.sh [worktree]
E=$SCRATCH/enums/verify-r5/editor
cd $E/q/doc
W=${1:-head}; case $W in /*) ;; *) W=$E/$W;; esac
for f in elifc151 elifc152 bl139 bl140 add232 add233; do
  echo "$f ($(grep -c '' $f.ents) lines): $(bun $W/packages/cli/src/cli.ts compile $f.ents 2>&1 >/dev/null | sed 's|.*/doc/||' | cut -c1-120)"
done
