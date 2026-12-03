#!/bin/bash
# run.sh cmd file.ents : the encantis CLI of $ENCANTIS (an encantis checkout) on one probe,
# with a 6 GB memory cap and a two-minute timeout, as the area agents ran it.
ulimit -v 6000000
timeout 120 bun "${ENCANTIS:?set ENCANTIS to an encantis checkout}/packages/cli/src/cli.ts" "$@" 2>&1
