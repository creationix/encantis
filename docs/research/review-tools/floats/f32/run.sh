#!/bin/bash
# run.sh seed count [builds...] : write m<seed>.ents and m<seed>.json (count literals) in the current folder,
# compile at each build (head, prev, main = $HEAD, $PREV, $MAIN, or a path; default head) and check every place.
# SHOWN=n shows n lines of check.mjs's report (default 14).
root_of() { case $1 in head) echo "${HEAD:?set HEAD to an encantis checkout}";; prev) echo "${PREV:?set PREV to an encantis checkout}";; main) echo "${MAIN:?set MAIN to an encantis checkout}";; *) (cd "$1" && pwd);; esac; }
here=$(cd "$(dirname "$0")" && pwd)
s=$1; c=$2; shift 2
python3 $here/gen.py $s $c
for w in ${@:-head}; do r=$(root_of $w); n=$(basename $w)
  (cd $r && timeout 300 bun packages/cli/src/cli.ts wasm $OLDPWD/m$s.ents -o $OLDPWD/m$s-$n.wasm > $OLDPWD/m$s-$n.log 2>&1) || { echo "s$s $w: COMPILE FAILED $(head -c 300 m$s-$n.log)"; continue; }
  echo "s$s $w: $(node $here/check.mjs m$s-$n.wasm m$s.json 2>&1 | head -${SHOWN:-14})"
  rm -f m$s-$n.wasm m$s-$n.log
done
