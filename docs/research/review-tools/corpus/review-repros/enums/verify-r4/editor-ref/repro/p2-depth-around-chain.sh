#!/bin/bash
# 11.3 (d0d6213): "arms that nested would put code more than 100 ifs, blocks and
# loops deep ... are flat instead". The depth is measured inside the chain only:
# a 60-arm match in the last else of a 95-branch elif chain, or inside 95 nested
# ifs, is nested, ~155 deep, and the CLI cannot assemble it. Each part alone
# assembles. Usage: bash repro/p2-depth-around-chain.sh [worktree]
cd $SCRATCH/enums/verify-r4/editor-ref/p/ref
W=${1:-head}; case $W in /*) C=$W/packages/cli/src/cli.ts;; *) C=../../$W/packages/cli/src/cli.ts;; esac
O=$TMPDIR
for f in elif95-only elif50-match elif95-match deep-if-match elif95-intmatch; do
  bun $C wasm $f.ents -o $O/$f.wasm > $O/$f.out 2>&1; echo "$f: exit $? $(head -c 100 $O/$f.out)"
  bun $C compile $f.ents 2>/dev/null | grep -c '(block \$__tests' | sed 's/^/  flat chains: /'
done
