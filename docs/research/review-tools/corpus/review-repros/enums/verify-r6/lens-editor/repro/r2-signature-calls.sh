#!/bin/bash
# Written signatures at calls (e659a17): CLI signature/hover, LSP hover and
# signature help at calls of functions whose parameter types did not resolve:
# a method call (sg2 18:14), a generic call (sg2 20:12), overloads (sg3 10:12,
# 11:12) and a test's own function sharing a module function's name (sg4).
# Usage: bash r2-signature-calls.sh [prev|mid|head|/path]
B=$SCRATCH/enums/verify-r6/lens-editor
W=${1:-head}; case $W in /*) ;; *) W=$B/$W;; esac
export TMPDIR=$TMPDIR
echo "== sg2.ents (method call 18:14, generic call 20:12)"
bash $B/tools/sigprobe.sh $W $B/p/sg2.ents "18:14 20:12" "18:16 20:16"
echo "== sg3.ents (overloads: calls of the 2nd and 3rd w at 10:12, 11:12)"
bash $B/tools/sigprobe.sh $W $B/p/sg3.ents "10:12 11:12" "10:14 11:14"
echo "== sg4.ents (module u at 1:6 called at 2:27; the test's own u at 4:8 called at 5:10)"
bash $B/tools/sigprobe.sh $W $B/p/sg4.ents "2:27 5:10" "2:29 5:12"
