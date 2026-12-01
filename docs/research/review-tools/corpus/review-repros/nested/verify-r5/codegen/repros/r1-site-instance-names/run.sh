#!/bin/sh
# usage: sh run.sh <worktree>
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
echo "== wasm main.ents (no tests): where_z() and where_a()"
bun $W/packages/cli/src/cli.ts wasm main.ents -o main.wasm >/dev/null 2>&1
node -e "const i=new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync('main.wasm')),{}).exports; console.log('where_z', i.where_z(), 'where_a', i.where_a())"
echo "== compile main.ents: the instances' names and cells"
bun $W/packages/cli/src/cli.ts compile main.ents | grep -A2 'func \$gen' | grep -v local
echo "== test main.ents (asserts the addresses of the build without tests)"
bun $W/packages/cli/src/cli.ts test main.ents
rm -f main.wasm
