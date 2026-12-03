#!/bin/bash
# Rename a variant in the module that declares the enum: the LSP gives one edit and
# no refusal, and the importer that matches on that enum no longer checks.
# Usage: bash repro/variant-rename.sh <worktree>
cd $SCRATCH/enums/verify-r3/editor-lens
W=${1:-wt}
bun tools/lsp.ts $W p/xm/json.ents p/xm/m1.ents --nowords --rename p/xm/json.ents=1:32=Txt | grep -E 'rename|Txt'
d=$(mktemp -d); sed 's/Text(s:/Txt(s:/' p/xm/json.ents > $d/json.ents; cp p/xm/m1.ents $d/
bun $W/packages/cli/src/cli.ts check $d/m1.ents
# for comparison, a field rename in the same module is refused:
bun tools/lsp.ts $W p/xm/json.ents p/xm/m1.ents --nowords --rename p/xm/json.ents=1:37=str | grep rename
