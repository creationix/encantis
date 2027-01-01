#!/bin/sh
# Writes down the texts that the TypeScript compiler's tests give its parser
# (test-texts.ts), from the repository's root:
#
#   sh crates/tools/test-texts.sh DIR [PART PARTS]
#
# PART of PARTS takes every so many of the test files, the long ones spread
# over the parts. The files run four at a time (JOBS), each in a process of
# its own. What the tests themselves say is not asked here: a job of its own
# runs them.
#
# What the tests make of the repository's own programs is not taken, as it
# changes with each case that the spec gets, and `spec --diff` and
# `spec --made-generic` hold those: two tests of nothing else are left out,
# and two others make none of their variants (for which generic-modules says
# that it does not pass).
set -eu
dir=$1 part=${2:-0} parts=${3:-1}
export TEXTS="$dir" GENERIC_VARIANTS=0 GENERIC_SPLITS=0
find packages -name '*.test.ts' -not -path '*/node_modules/*' -not -name 'sourcemap*' -not -name 'rounds*' | xargs ls -S |
  awk -v p="$part" -v n="$parts" 'NR % n == p % n' |
  xargs -P "${JOBS:-4}" -n 1 sh -c 'timeout 600 bun test --preload ./crates/tools/test-texts.ts "./$1" >/dev/null 2>&1 || echo "$1 does not pass here"' sh
