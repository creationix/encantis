# review-loop

Ten workflow scripts that ran the review loop, kept to show the pattern. Each exports `meta` (name,
description, phases) and a body that starts agents with prompts and JSON schemas, in phases:

| script | pattern |
| --- | --- |
| `enums-verify-round6.js` | a review round: three reviewers with distinct lenses (run-time, checker, editor and docs) on one commit range, each reporting only reproduced problems in a schema; then one fix stage (fix, CI, push, update the PR text) |
| `nested-verify-round9.js` | the same loop on the nested functions branch, ninth round |
| `enums-verify-round2.js` | an early round of the same loop, to compare with round 6 (scope rules and the "already filed" list grew between them) |
| `nested-merge-compiler-fixes.js` | a merge review: merge a base branch in, rerun probes and CI, two independent reviewers of the merge, then fix |
| `encantis-compiler-fixes.js` | implement in parallel groups, an adversarial review per group, fix, integrate into one branch with full CI and a PR text |
| `encantis-enums.js` | design, two critics (soundness; simplicity and fit), revise, implement, two adversarial reviewers, fix |
| `encantis-spec-continue.js` | the reference rewrite's exam loop: cold readers with only the reference predict probe results, graders run them, a fixer edits the text; then final critics and verification |
| `loop-cost-attribution.js` | a research loop: attribute, synthesize, skeptics challenge the claims, final report |
| `concise-pr-descriptions.js` | write, adversarial check against the code, fix: one writer per pull request description |
| `handoff-briefs.js` | write, fact check, fix: a standalone brief for a new agent (the Rust rewrite brief) |

The scripts as run held local paths and the running session's attribution lines; here those are
placeholders. Fill them in before running one:

    COAUTHOR_LINE='...' SESSION_LINE='...' SESSION_LINK='...' PR_FOOTER_LINE='...' \
      ./instantiate.sh enums-verify-round6.js <worktrees> <encantis checkout> <scratch folder> [out folder] > run.js

`<worktrees>` is the folder that held the encantis worktrees and their scratch trees (for example
`<worktrees>/enums` and `<worktrees>/enums-scratch`). The commit ranges, PR numbers and filed issue numbers
in the prompts are those of the original runs (enums: PR #271, rounds over c3ba480..32610d6; nested
functions: PR #268, rounds over 6f49f55..61841bd; compiler fixes: PR #263, base main f57f815).
The tools the prompts name are in this archive: the wabt depth probes in `nesting/wabt-probes`, the nesting
and data models in `nesting/` and `floats/`, the rename sweeps in `editor/`.

Left out: the other 39 scripts of the same period (earlier rounds of the same loops, the generics stages,
and the scripts that only concerned the board-builder port).
