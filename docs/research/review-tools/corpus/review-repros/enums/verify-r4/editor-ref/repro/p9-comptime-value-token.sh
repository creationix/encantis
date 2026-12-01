#!/bin/bash
# A comptime value parameter (comptime n: u32) gets the 'function' semantic
# token (type 1) at its declaration and its uses, shorthand uses included.
# Usage: bash repro/p9-comptime-value-token.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
TOKENS=1 bun tools/lsp.ts $W p/ct1.ents --nowords | grep -E "^token"
TOKENS=1 bun tools/lsp.ts $W p/sh1.ents --nowords | grep -E "^token (7|8):(19|45) "
