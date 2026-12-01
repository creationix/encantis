#!/bin/bash
# A generic type declared second is left out (2.9) as a `type` or an enum is,
# but the editor still answers at its name as the first declaration's (hover,
# definition, references, highlight, rename), where it answers nothing for a
# left-out enum or type (e77362b). Renaming at its name renames the first G
# and its use, not the name under the cursor; at d199c02 that goes through,
# at f8993dd it was refused (it moves a "first declared at"). The CLI's
# symbols list a left-out enum with the first declaration's type.
# Usage: bash repro/f4-left-out-generic-type.sh [worktree]
E=$SCRATCH/enums/verify-r5/editor
cd $E
W=${1:-head}
bun $W/packages/cli/src/cli.ts check q/lo/lg1.ents 2>&1 | sed 's|.*/lo/||'
echo "-- LSP at the second G (2:6), the left-out enum Q (5:6)"
bun tools/lsp.ts $W q/lo/lg1.ents --only 2:6,5:6 | grep -v "diag\|==="
echo "-- CLI: hover, definition, references at 2:6"
for c in hover definition references; do echo "$c: $(bun $W/packages/cli/src/cli.ts $c q/lo/lg1.ents:2:6 2>&1 | sed 's|.*/lo/||' | tr '\n' ' ')"; done
echo "-- rename at 2:6 to Gx"
bun tools/rename.ts $W q/lo/lg1.ents:2:6=Gx q/lo/lg1.ents | grep -E "^(rename|edits|check lg1.ents after)" | sed 's|written to .*|written|'
echo "-- CLI symbols"
bun $W/packages/cli/src/cli.ts symbols q/lo/lg1.ents | sed 's|.*/lo/||'
