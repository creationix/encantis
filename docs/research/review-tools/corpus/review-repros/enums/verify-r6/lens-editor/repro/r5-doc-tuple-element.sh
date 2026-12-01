#!/bin/bash
# Reference 3.2 (28c5b19): "`data d: u32 = 1.5`, `data b: u8 = 300:u32` and
# `data t: u32 = (1, 2)` are errors, as they are as elements of an array". A
# tuple as an element of an array of u32 is no error: it is laid out as 0.
# Usage: bash r5-doc-tuple-element.sh [prev|head|main|/path]
B=$SCRATCH/enums/verify-r6/lens-editor
W=${1:-head}; case $W in main) W=$MAIN;; /*) ;; *) W=$B/$W;; esac
export TMPDIR=$TMPDIR
F=$SCRATCH/enums/verify-r6/lens-editor/repro/t32c.ents
cat $F
echo "check: $(bun $W/packages/cli/src/cli.ts check $F 2>&1)"
bun $W/packages/cli/src/cli.ts compile $F 2>&1 | grep '(data'
printf 'data t: u32 = (1, 2)\n' > $TMPDIR/t1.ents
echo "one-number data: $(bun $W/packages/cli/src/cli.ts check $TMPDIR/t1.ents 2>&1 | sed 's|.*/||')"
