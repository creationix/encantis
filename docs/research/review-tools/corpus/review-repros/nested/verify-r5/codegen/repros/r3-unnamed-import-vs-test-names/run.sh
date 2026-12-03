#!/bin/sh
# usage: sh run.sh <worktree>
W=${1:?give a checkout of encantis (claude/nested-functions)}
cd "$(dirname "$0")"
echo "== check main.ents"; bun $W/packages/cli/src/cli.ts check main.ents
echo "== test main.ents (imports named __test1 and __test2.helper, the names this branch gives a test and its function)"; bun $W/packages/cli/src/cli.ts test main.ents 2>&1 | head -6
echo "== test main-main-names.ents (imports named test_one and test_two.helper, the names main gives them)"; bun $W/packages/cli/src/cli.ts test main-main-names.ents 2>&1 | head -6
