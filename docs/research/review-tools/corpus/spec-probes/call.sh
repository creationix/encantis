#!/bin/bash
# call.sh file.ents "fn(args)" ... : build the probe with $ENCANTIS's CLI and print each call's result
# (imports are stubbed to return 0).
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
cli="${ENCANTIS:?set ENCANTIS to an encantis checkout}/packages/cli/src/cli.ts"
f=$1; shift
ulimit -v 6000000
timeout 60 bun "$cli" wasm "$f" -o "$work/call.wasm" >/dev/null 2>&1 || { echo "wasm failed"; timeout 60 bun "$cli" wasm "$f" -o "$work/call.wasm" 2>&1 | head -5; exit 1; }
cat > "$work/call.mjs" <<JS
const bytes = await Bun.file('$work/call.wasm').arrayBuffer()
const { instance } = await WebAssembly.instantiate(bytes, new Proxy({}, { get: () => new Proxy({}, { get: () => () => 0 }) }))
const e = instance.exports
for (const c of process.argv.slice(2)) {
  try { console.log(c, '=', eval('e.' + c)) } catch (err) { console.log(c, 'threw', err.message) }
}
JS
bun "$work/call.mjs" "$@"
