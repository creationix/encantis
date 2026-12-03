#!/bin/bash
# A variant whose name an earlier type, enum or generic type has is renamed in
# the declaring module without the importers' check: the importer that takes
# the enum apart no longer checks. With an earlier variant of the name the
# same rename is refused. Usage: bash repro/p1-clash-rename-importer.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref
W=${1:-head}
for k in "" 2 3 4; do
  echo "== lib$k.ents: $(head -1 p/xc/lib$k.ents)"
  bun tools/rename.ts $W p/xc/lib$k.ents:2:32=Txt p/xc/lib$k.ents p/xc/use$k.ents 2>&1 | grep -E "^(rename|edits|check)" | sed 's|$SCRATCH/enums/verify-r4/editor-ref/||g'
done
