#!/bin/bash
# A rename to a name that another declaration already has goes through when the
# program already has an "already declared" error for the old name: the new
# error, with the new name put back to the old one, matches the old error
# (renameProblem's name substitution, e77362b). At f8993dd and on main each is
# refused. Usage: bash repro/f1-rename-new-clash.sh [worktree]   (prev | head | path)
E=$SCRATCH/enums/verify-r5/editor
cd $E
W=${1:-head}
for a in "a3.ents:1:8=total" "a1.ents:1:5=y" "a2.ents:2:7=y" "a4.ents:1:6=C"; do
  f=${a%%:*}
  echo "== q/rn/$a   ($(bun $W/packages/cli/src/cli.ts check q/rn/$f 2>&1 | sed 's|.*/rn/||' | tr '\n' ' '))"
  bun tools/rename.ts $W q/rn/$a q/rn/$f 2>&1 | grep -E "^(rename|check $f after)" | sed 's|written to .*|written|'
done
