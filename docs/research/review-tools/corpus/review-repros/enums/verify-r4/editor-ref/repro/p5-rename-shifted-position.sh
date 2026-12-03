#!/bin/bash
# A rename that moves the "first declared at L:C" of an error the program
# already has is refused as if it added that error.
# Usage: bash repro/p5-rename-shifted-position.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
echo "== cv1.ents: rename A's Red (1:10) to Rouge"; bun $W/packages/cli/src/cli.ts check p/cv1.ents 2>&1 | grep Green | sed 's|.*/p/||'
bun tools/rename.ts $W p/cv1.ents:1:10=Rouge p/cv1.ents | grep -E "^rename"
echo "== rp4.ents (no enum): rename kz (2:7) to kzz"; bun $W/packages/cli/src/cli.ts check p/rp4.ents 2>&1 | sed 's|.*/p/||'
bun tools/rename.ts $W p/rp4.ents:2:7=kzz p/rp4.ents | grep -E "^rename"
