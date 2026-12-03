# review-repros

The repros reviewers wrote for the problems they reported, one folder per review (the paths of the review
scratch trees, with `-scratch` dropped). Most are `.ents` programs, often with a `run.sh` or `.sh` script and
the output it gave (`.txt`). Run a program with an encantis checkout:

    bun <checkout>/packages/cli/src/cli.ts check|test|wasm|compile <file.ents>

The scripts name their inputs with variables: `$ENCANTIS` (or the first argument) is the checkout under
review, `$MAIN` a checkout of main at f57f815, `$TMPDIR` and `$WORK` scratch folders, and `$SCRATCH` the root
of the review scratch trees. Those trees (their tools and generated probes) are not archived, so a script
that reads from `$SCRATCH` documents how the problem was shown rather than running as it is; its program
and recorded output are here.

| folder | review | commits |
| --- | --- | --- |
| `enums/verify-r3` .. `verify-r6` | enums (PR #271) review rounds 3 to 6 | c3ba480..603feb5, 603feb5..f8993dd, f8993dd..d199c02, d199c02..32610d6; main f57f815 |
| `nested/review-semantics` | nested functions (PR #268), first semantics review | the first implementation of `claude/nested-functions` (based on main f57f815) |
| `nested/verify-r3` .. `verify-r9` | nested functions review rounds 3 to 9 | 6f49f55..1072583, 1072583..54c29d1, 54c29d1..2baa803, 2baa803..44a4c39, 44a4c39..7bd74c0, 7bd74c0..44d4d51, 44d4d51..61841bd |
| `fixes/integrate` | compiler fixes (PR #263), integration | `claude/compiler-fixes`, base main f57f815 |
| `fix2/*`, `fix3/*` | the second and third rounds of compiler fixes and owner decisions (bounds, decls, literals, scoping, tooling, types, generics, hover, late types, named, quotes, arrays, editor, size) | branches `claude/fix2-*` and `claude/fix3-*` (last heads: bounds ba84e09, decls 445731f, literals b21070d, scoping 60537e8, tooling 3b26e38, types 3eea1c5, arrays 6ced9d0, editor ab02f0c, size 1452f4b); the commit of each repro run is unknown |
| `gtypes/review-semantics` | generic types | `claude/generic-types` d409d92, base 39cf896 |
| `cvalues/review-semantics` | comptime values | `claude/comptime-values` f46aa1b, base 03225bc |
| `methods/review-semantics` | method calls | `claude/method-calls` (last head 5fca5c9); the commit of each repro run is unknown |
| `stack/mergeup/v28` | merging fixes up the stacked levels | see `semantics/README.md` |

Left out: two generated programs too large to keep, `enums/verify-r4/runtime-values/repro/n2-hang-else120.ents`
(91,920 bytes) and `n3-else100.ents` (74,780 bytes), deep else-chains that hung wabt; `nesting/nz` regenerates
programs of that kind. Also every `.wasm`, `.wat` and `.log` output, and the 34 MB of generated register-limit
programs of `fix3/size` (`stk50000.wat` .. `stk1000000.wat` and their `.wasm`).
