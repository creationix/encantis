#!/bin/bash
# instantiate.sh script.js worktrees encantis scratchpad [out] > ready.js
# Fills in the path placeholders of an archived workflow script:
#   <worktrees>  the folder holding the encantis worktrees and their scratch trees
#   <encantis>   a checkout of encantis
#   <scratchpad> a scratch folder of the running session; <tmp> a temporary folder (mktemp -d)
#   <out>        an output folder (default: <scratchpad>/out)
# and the attribution placeholders from the environment: COAUTHOR_LINE, SESSION_LINE, SESSION_LINK and
# PR_FOOTER_LINE (the lines the running session is told to end commits and pull requests with).
set -e
s=$1; wt=$2; enc=$3; sp=$4; out=${5:-$4/out}; tmp=$(mktemp -d)
esc() { printf '%s' "$1" | sed 's/[&|\\]/\\&/g'; }
sed -e "s|<worktrees>|$(esc "$wt")|g" -e "s|<encantis>|$(esc "$enc")|g" -e "s|<scratchpad>|$(esc "$sp")|g" \
    -e "s|<tmp>|$(esc "$tmp")|g" -e "s|<out>|$(esc "$out")|g" \
    -e "s|<co-author line>|$(esc "${COAUTHOR_LINE:?set COAUTHOR_LINE}")|g" \
    -e "s|<session line>|$(esc "${SESSION_LINE:?set SESSION_LINE}")|g" \
    -e "s|<session link>|$(esc "${SESSION_LINK:?set SESSION_LINK}")|g" \
    -e "s|<pr footer line>|$(esc "${PR_FOOTER_LINE:?set PR_FOOTER_LINE}")|g" "$s"
