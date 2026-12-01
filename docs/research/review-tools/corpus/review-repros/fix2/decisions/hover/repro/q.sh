#!/bin/bash
# usage: q.sh <tree> <file> <cmd:line:text[#n]>...  runs CLI queries of one tree;
# text#n is the n-th occurrence of text on the line (1-based), given to the CLI as a column
T=$1; F=$2; shift 2
for q in "$@"; do
  c=${q%%:*}; p=${q#*:}; line=${p%%:*}; text=${p#*:}
  n=1; if [[ "$text" == *"#"* ]]; then n=${text##*#}; text=${text%#*}; fi
  col=$(LINE="$line" TEXT="$text" N="$n" python3 -I -c '
import os,sys
l=open(sys.argv[1]).read().split("\n")[int(os.environ["LINE"])-1]
t=os.environ["TEXT"]; i=-1
for _ in range(int(os.environ["N"])): i=l.find(t,i+1)
print(i+1 if i>=0 else 0)' "$F")
  echo "== $c $line:$text#$n (col $col)"
  timeout 60 bun $T/packages/cli/src/cli.ts $c $F:$line:$col 2>&1
done
