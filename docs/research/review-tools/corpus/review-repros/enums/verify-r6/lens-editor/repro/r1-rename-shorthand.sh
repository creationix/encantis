#!/bin/bash
# A rename at a shorthand (`P(x:, y:)`) whose program has an error at that
# shorthand is refused, though the renamed program rechecks to the same error:
# e659a17 compares an error's place with the rename's edits taken back, and a
# shorthand written out (`x: z`, `w: x`) moves the value inside the edit.
# Usage: bash r1-rename-shorthand.sh [prev|mid|head|/path/to/worktree]
B=$SCRATCH/enums/verify-r6/lens-editor
W=${1:-head}; case $W in /*) ;; *) W=$B/$W;; esac
export TMPDIR=$TMPDIR
cd $B/p
cat -n sh1.ents
echo "-- check: $(bun $W/packages/cli/src/cli.ts check sh1.ents 2>&1 | sed 's|.*/p/||')"
for a in 2:15=z 1:11=w; do
  echo "-- rename sh1.ents:$a"
  bun $B/tools/rename.ts $W sh1.ents:$a sh1.ents | grep -E '^(rename|check sh1.ents after)' | sed 's|written to .*|written|'
done
