#!/bin/sh
# The test WAT: imports and instances
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
bun $W/packages/cli/src/cli.ts check main.ents
bun -e "
const C='$W/packages/compiler';
const { typecheckProgram } = await import(C+'/checker.ts');
const { programToWatWithTests } = await import(C+'/codegen.ts');
const { loadModule } = await import(C+'/loader.ts');
const p = require('path').resolve('main.ents');
const load = await loadModule(p, { includeTests: true });
const check = typecheckProgram(load.modules, p, { includeTests: true });
if (check.errors.length) { console.log(check.errors.map(e => e.message).join('\n')); process.exit(0) }
const { wat } = programToWatWithTests(load.modules, check.results, p);
console.log(wat.split('\n').filter(l => /import|\(func /.test(l)).join('\n'));
"
bun $W/packages/cli/src/cli.ts test main.ents
