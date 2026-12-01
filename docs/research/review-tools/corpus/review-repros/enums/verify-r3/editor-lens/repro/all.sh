#!/bin/bash
# Runs each problem's repro at a worktree: bash repro/all.sh wt|wt-c3|wt-base
cd $SCRATCH/enums/verify-r3/editor-lens
W=${1:-wt}; C="bun $W/packages/cli/src/cli.ts"
echo "== P1 left-out enum's payload field: crash / wrong field"
$C hover p/l1.ents:2:15 2>&1 | grep -m1 TypeError || $C hover p/l1.ents:2:15
bun tools/lsp.ts $W p/l1.ents --only 2:15 | grep -v diag
$C hover p/l3.ents:2:12
echo "== P2 variant rename in the declaring module breaks the importer"
bash repro/variant-rename.sh $W
echo "== P3 6.3: a part named like a def is not the part in its arm"
$C check p/d1.ents 2>&1 | sed 's|.*/p/||' | grep -E '^d1.ents:(7|19):'
echo "== P4 rename messages at own clashing pattern / foreign field"
bun tools/lsp.ts $W p/c1.ents --nowords --rename p/c1.ents=6:3=Rouge --rename p/c1.ents=2:16=Rouge | grep -E 'rename|Rouge'
bun tools/lsp.ts $W p/xm/json.ents p/xm/m1.ents --nowords --rename p/xm/m1.ents=9:15=q | grep rename
echo "== P5 a left-out enum's variant declaration answers for another declaration"
bun tools/lsp.ts $W p/l1.ents --only 2:10 --rename p/l1.ents=2:10=Bee | grep -E '^2:10|rename|Bee'
for q in 2:10 2:13; do echo "l2 $q: $($C hover p/l2.ents:$q) | $($C definition p/l2.ents:$q)"; done
echo "== P6 LSP definition of a twice-declared name goes to the left-out declaration"
bun tools/lsp.ts $W p/l2.ents --only 1:6,14:18 | grep -v diag
$C definition p/l2.ents:14:18
echo "== P7 semantic tokens of another module's variants"
TOKENS=1 bun tools/lsp.ts $W p/xm/json.ents p/xm/m1.ents --nowords | grep -E '^token (4|5|6|9|11|18|19|20):[0-9]+ [A-Z]'
echo "== P8 generics: shorthand and foreign pattern"
bun tools/lsp.ts $W p/s2.ents --only 9:44,9:48,15:63,9:18 --rename p/s2.ents=9:18=nn | grep -v diag | grep -E '^[0-9]|rename'
$C hover p/s2.ents:15:63
bun tools/lsp.ts $W p/xm/json.ents p/xm/m5.ents --only 4:3 | grep '^4:3'
$C hover p/xm/m5.ents:4:3
echo "== P9 refused values shown as i32 outside a local's hover"
bun tools/lsp.ts $W p/r2.ents --only 2:8,3:5,7:11,7:7 | grep -v diag | sed 's/| def.*//'
ALL=1 bun tools/lsp.ts $W p/cp.ents --nowords --complete p/cp.ents=4:3 | grep -E '^  (q|x|y|f) '
echo "== P10 11.3 'more than 64 comparisons'"
$C compile p/m40x2.ents | grep -c '(block'; $C compile p/m40x2.ents | grep -o 'i32.eq' | wc -l
echo "== P11 1.3 refused def as array length in a data type"
$C check p/t4.ents 2>&1 | sed 's|.*/p/||'
echo "== P12 highlight: annotations written, set targets read"
bun tools/lsp.ts $W p/h1.ents --only 8:10,12:7,13:7 | grep -v diag | sed 's/| hover.*| hl:/| hl:/'
bun tools/lsp.ts $W p/a1.ents --only 8:8 | grep '^8:8'
echo "== P13 LSP misses type names in data types, sizeof and alias right sides"
bun tools/lsp.ts $W $W/examples/types/enums.ents --only 27:19,65:17,78:17 | grep -v diag | sed 's/| hl.*//'
$C definition $W/examples/types/enums.ents:27:19
echo "== P14 CLI at a pattern's field label named like a def"
$C hover p/f1.ents:6:8; $C definition p/f1.ents:6:8; $C rename p/f1.ents:6:8
