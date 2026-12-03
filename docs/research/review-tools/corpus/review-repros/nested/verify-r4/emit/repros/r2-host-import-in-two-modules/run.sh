#!/bin/sh
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
bun $W/packages/cli/src/cli.ts check main.ents && echo "check ok"
bun $W/packages/cli/src/cli.ts wasm main.ents -o out.wasm
bun $W/packages/cli/src/cli.ts compile main.ents | grep import
