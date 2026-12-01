#!/bin/bash
# Editor answers at a clashing variant's declaration and at a left-out
# declaration's name. Usage: bash repro/p7-clash-leftout-names.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
echo "== cv2.ents: B's Red (2:23) clashes with A's Red: hover works, no token, no outline detail"
bun tools/lsp.ts $W p/cv2.ents --only 2:23,2:10 | grep -v diag | sed 's/| refs.*//'
TOKENS=1 OUTLINE=1 bun tools/lsp.ts $W p/cv2.ents --nowords | grep -E "^(token 2:|  outline)"
echo "== lo1.ents: left-out enum Q (4:6) and type Q (6:6)"
bun tools/lsp.ts $W p/lo1.ents --only 4:6,6:6 | grep -v diag
for q in 4:6 6:6; do echo "CLI $q: $(bun $W/packages/cli/src/cli.ts definition p/lo1.ents:$q | tr '\n' ' ') | $(bun $W/packages/cli/src/cli.ts references p/lo1.ents:$q | tr '\n' ' ')"; done
OUTLINE=1 bun tools/lsp.ts $W p/lo1.ents --nowords | grep -E "^outline Q"
