#!/bin/bash
# `encantis symbols`: a function with a parameter of a type that did not
# resolve, whose signature is written over several lines, is printed over
# several lines (its signature as written, e77362b); `symbols <dir>` also
# prints a refused global as "global gg: " with nothing after the colon.
# Usage: bash repro/f3-symbols-multiline.sh [worktree]
E=$SCRATCH/enums/verify-r5/editor
cd $E/q/sym
W=${1:-head}; case $W in /*) ;; *) W=$E/$W;; esac
echo "-- symbols sym1.ents"; bun $W/packages/cli/src/cli.ts symbols sym1.ents | cat -A | sed 's/\$$//'
echo "-- symbols dir"; bun $W/packages/cli/src/cli.ts symbols dir | sed 's|.*/dir/||' | cat -A | sed 's/\$$//'
