#!/bin/bash
# Refused globals and defs, and functions with a parameter or result of a type
# that did not resolve: hover and completion show no type or the written
# signature, but the LSP outline, the CLI symbols and signature help show i32.
# Usage: bash repro/p4-refused-i32-outline-sig.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
bun tools/lsp.ts $W p/rf1.ents --only 2:8,4:5,22:6 | grep -v diag | sed 's/| def.*//'
OUTLINE=1 bun tools/lsp.ts $W p/rf1.ents --nowords | grep -E "outline (gg|gt|dd|de|f|g|u) "
bun $W/packages/cli/src/cli.ts symbols p/rf1.ents | grep -E " (gg|gt|dd|de|f|g|u):"
bun tools/sig.ts $W p/rf1.ents 23:29
echo "== rf3.ents (no enum, also runs at 0fb5a9f and main)"
bun tools/lsp.ts $W p/rf3.ents --only 1:8,2:5,4:6 | grep -v "diag\|===" | sed 's/| def.*//'
OUTLINE=1 bun tools/lsp.ts $W p/rf3.ents --nowords | grep -E "^outline"
bun $W/packages/cli/src/cli.ts symbols p/rf3.ents
bun tools/sig.ts $W p/rf3.ents 5:29
