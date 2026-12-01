#!/bin/sh
# usage: sh run.sh <worktree>
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
echo "== check main.ents"; bun $W/packages/cli/src/cli.ts check main.ents
echo "== wasm main.ents (the import and the nested function in lib, a module main imports)"; bun $W/packages/cli/src/cli.ts wasm main.ents -o main.wasm 2>&1 | head -4
echo "== compile main.ents | grep console.log"; bun $W/packages/cli/src/cli.ts compile main.ents | grep -n 'console\.log'
echo "== wasm solo.ents (both in the entry)"; bun $W/packages/cli/src/cli.ts wasm solo.ents -o solo.wasm 2>&1 | head -4
