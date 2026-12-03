#!/bin/bash
# data dk = -true: the data block is not declared, its use is a second error
# (unknown identifier 'dk'), the editor answers nothing at its declaration, and
# its use hovers as "dk:i32" (LSP) / "local dk: i32" (CLI), the variable it is
# given typed i32. Usage: bash repro/p8-refused-data.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
bun $W/packages/cli/src/cli.ts check p/rd1.ents 2>&1 | sed 's|.*/p/||'
bun tools/lsp.ts $W p/rd1.ents --only 1:6,4:7,4:11 | grep -v "^diag\|==="
echo "CLI hover 4:11: $(bun $W/packages/cli/src/cli.ts hover p/rd1.ents:4:11)"
