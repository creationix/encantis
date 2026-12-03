#!/bin/bash
# def dv: u32 = Red is refused (each use is refused): the LSP hovers its use as
# "def dv:i32 = 0" (the refused value printed as i32) and its declaration as
# "def dv:u32 = 0", where a def of a refused value hovers as "def dd".
# Usage: bash repro/p3-refused-def-variant-hover.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
bun tools/lsp.ts $W p/rf1.ents --only 4:5,6:5,12:11,14:7,14:11 | grep -v diag | sed 's/| def.*//'
bun $W/packages/cli/src/cli.ts hover p/rf1.ents:14:11
