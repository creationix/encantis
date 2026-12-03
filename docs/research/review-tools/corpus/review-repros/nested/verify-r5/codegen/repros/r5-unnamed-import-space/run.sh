#!/bin/sh
# usage: sh run.sh <worktree>
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
echo "== check main.ents"; bun $W/packages/cli/src/cli.ts check main.ents
echo "== wasm main.ents"; bun $W/packages/cli/src/cli.ts wasm main.ents -o main.wasm 2>&1 | head -4; rm -f main.wasm
