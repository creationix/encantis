#!/bin/bash
# Renaming a field does not edit the body of a generic function that has no
# instance: the body then names a field that no longer exists.
# Usage: bash repro/p6-field-rename-generic-no-instance.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
bun tools/rename.ts $W p/sf1.ents:1:11=count p/sf1.ents | grep -E "^(rename|edits)"
cat $(ls -td out/rn-* | head -1)/sf1.ents
[ -f p/sh1.ents ] && bun tools/rename.ts $W p/sh1.ents:1:30=green p/sh1.ents | grep -E "^(rename|edits)"
d=$(ls -td out/rn-* | head -1); grep -n "col[012]" $d/sh1.ents
printf 'type P = (count: u32, x: u32)\nfunc mk0(comptime T: type, x: u32) -> P => P(n: 1, x: x)\nexport func c(x: u32) -> u32 => mk0(u8, x).count\n' > out/sf1-used.ents
bun $W/packages/cli/src/cli.ts check out/sf1-used.ents 2>&1 | sed 's|.*/out/||'
