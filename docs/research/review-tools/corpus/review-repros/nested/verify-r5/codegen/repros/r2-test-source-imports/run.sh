#!/bin/sh
# usage: sh run.sh <worktree>
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
for d in only-tests both imported; do
  echo "######## $d"
  echo "== compile main.ents (no tests): the program's data"
  (cd $d && bun $W/packages/cli/src/cli.ts compile main.ents | grep '(data')
  echo "== test main.ents (asserts the addresses of the build without tests)"
  (cd $d && bun $W/packages/cli/src/cli.ts test main.ents)
done
