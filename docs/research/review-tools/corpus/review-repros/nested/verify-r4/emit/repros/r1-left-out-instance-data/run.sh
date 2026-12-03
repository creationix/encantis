#!/bin/sh
# usage: sh run.sh <worktree>
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
echo "== encantis compile main.ents: the program's data"; bun $W/packages/cli/src/cli.ts compile main.ents | grep "(data"
echo "== encantis test main.ents (lib's test asks for tag<dbl>, given a module function)"; bun $W/packages/cli/src/cli.ts test main.ents
echo "== encantis test maint.ents (lib's test asks for tag<its own function> and declares data)"; bun $W/packages/cli/src/cli.ts test maint.ents
