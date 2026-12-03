#!/bin/bash
# The CLI's symbols put a signature written over several lines on one line
# (e659a17); a // comment inside it then runs on over the parameters after it.
# Usage: bash r3-symbols-line-comment.sh [prev|mid|head|/path]
B=$SCRATCH/enums/verify-r6/lens-editor
W=${1:-head}; case $W in /*) ;; *) W=$B/$W;; esac
export TMPDIR=$TMPDIR
cd $B/p
sed -n 1,4p sg2.ents
bun $W/packages/cli/src/cli.ts symbols sg2.ents | grep ' func u:'
