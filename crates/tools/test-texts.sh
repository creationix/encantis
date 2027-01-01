#!/bin/sh
# Writes down the texts that the TypeScript compiler's tests give its parser
# (test-texts.ts), from the repository's root:
#
#   sh crates/tools/test-texts.sh DIR [PART PARTS]
#
# PART of PARTS takes every so many of the test files, the long ones spread
# over the parts. The files run four at a time (JOBS), each in a process of
# its own. What the tests themselves say is not asked here, as a job of its
# own runs them: a file that ran to its end has made its programs, though a
# test of it failed. One that ended otherwise, in a time limit or killed, has
# made some of them, and fails this script.
#
# What the tests make of the repository's own programs is not taken, as it
# changes with each case that the spec gets, and `spec --diff` and
# `spec --made-generic` hold those. So what tests nothing else is left out:
# two files, and by its name (`-t`) a part of generic-modules and of
# generic-numbers, which reads and checks the whole spec before it makes any.
set -eu
dir=$1 part=${2:-0} parts=${3:-1}
export TEXTS="$dir"
find packages -name '*.test.ts' -not -path '*/node_modules/*' -not -name 'sourcemap*' -not -name 'rounds*' | xargs ls -S |
  awk -v p="$part" -v n="$parts" 'NR % n == p % n' |
  xargs -P "${JOBS:-4}" -n 1 sh -c '
    said=$(timeout 600 bun test --preload ./crates/tools/test-texts.ts -t "^(?!a (function|generic) of the repository )" "./$1" 2>&1)
    ended=$?
    has() { printf "%s\n" "$said" | grep -qE "$1"; }
    # (1 is a test that fails, and an error outside of one as well)
    if [ $ended -le 1 ] && has "^Ran [0-9]+ tests? across 1 file" && ! has "^ *[0-9]+ errors?$|this test timed out"; then
      [ $ended = 0 ] || echo "$1 does not pass here"
      exit 0
    fi
    echo "$1 did not run to its end (exit $ended):"
    printf "%s\n" "$said" | tail -n 20
    exit 1' sh
