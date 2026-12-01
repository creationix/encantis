#!/bin/bash
# A function with a parameter or result of a type that did not resolve: the
# CLI's `signature` at a call of it still shows i32 for that type (e77362b
# fixed it only at the function's own name, where no call is recorded); the
# LSP hover at the call shows i32 too. LSP signature help at the call is right.
# Usage: bash repro/f2-signature-at-call.sh [worktree]
E=$SCRATCH/enums/verify-r5/editor
cd $E
W=${1:-head}
C=$W/packages/cli/src/cli.ts
for q in 1:6 4:12 2:6 5:12; do echo "CLI signature q/sg/sg1.ents:$q: $(bun $C signature q/sg/sg1.ents:$q)"; done
for q in 4:12 5:12; do echo "CLI hover q/sg/sg1.ents:$q: $(bun $C hover q/sg/sg1.ents:$q)"; done
echo "LSP signature help inside the calls:"; bun tools/sig.ts $W q/sg/sg1.ents 4:14 5:14
echo "LSP hover at the calls:"; bun tools/lsp.ts $W q/sg/sg1.ents --only 4:12,5:12,1:6 | grep -v diag | sed 's/| def.*//'
