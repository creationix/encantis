// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'nested-merge-compiler-fixes',
  description: 'Merge the compiler-fixes branch into claude/nested-functions, adversarially review the merge, fix and push',
  phases: [
    { title: 'Merge', detail: 'merge origin/claude/compiler-fixes, resolve conflicts, rerun probes, CI, push' },
    { title: 'Review', detail: 'two independent reviewers of the merge' },
    { title: 'Fix', detail: 'fix confirmed problems, CI, push' },
  ],
}

const COMMON = `Repository: Encantis (TS/bun compiler to wasm). The branch claude/nested-functions (worktree <worktrees>/nested-functions, HEAD bd999c5, based on main f57f815) implements non-escaping nested functions (design <worktrees>/nested-scratch/design/DESIGN.md; implementer notes <worktrees>/nested-scratch/implementer/PROGRESS.md and <worktrees>/nested-scratch/implementer-finish/). The branch origin/claude/compiler-fixes (0fb5a9f, PR #263, worktree <worktrees>/compiler-fixes, do not modify that worktree) holds compiler fixes, also based on main f57f815:
- '&' of a pointer value is an error (#37);
- a parameter or named result with a def's name is an error (#38);
- one memory per program (#40);
- 'already declared' messages end with '(first declared at L:C)' (#170; declaredAt, clashedWith, firstOf, declaredFirst);
- 'elif let' binds, via a new checkIfChain that replaces the old if/elif code in both the expected-type path and inferIf;
- a signed for-count is compared unsigned after a one-time negative test;
- #61, test naming: tests are exported as 'test:<name>', a test's function is '$__test<n>' (watId), a test's helper functions are '<watId>.<ident>', a test's imports get WAT names of their test, and two functions or imports of one name in one test are refused ('already declared in this test');
- lib/stack 'extend' asserts n <= space.len - top.
Its PR body is <worktrees>/fixes-scratch/integrate/PR-BODY.md.
Rules:
- merge commits only; never rebase or force-push;
- run heavy jobs as 'flock <worktrees>/locks/bigjob.lock bun run ci' (another workflow shares the machine);
- regenerate golden hashes only with 'UPDATE_GOLDEN=1 bun test golden --timeout 300000', and audit every changed entry;
- commit messages end with exactly these two lines after a blank line:
<co-author line>
<session line>
- never name any model in repository files or commits other than in that trailer;
- never name the board-builder project in repository text: say 'a board-builder port';
- do not open PRs, issues or comments;
- do not modify <encantis> or other branches' worktrees.`

const MERGE_SCHEMA = {
  type: 'object',
  properties: {
    head: { type: 'string' },
    pushed: { type: 'boolean' },
    resolutions: { type: 'array', items: { type: 'string' } },
    probeDiffs: { type: 'array', items: { type: 'string' } },
    goldenChanges: { type: 'string' },
    ci: { type: 'string' },
    prBodyUpdated: { type: 'boolean' },
    openQuestions: { type: 'array', items: { type: 'string' } },
  },
  required: ['head', 'pushed', 'resolutions', 'probeDiffs', 'ci', 'prBodyUpdated'],
}

const REVIEW_SCHEMA = {
  type: 'object',
  properties: {
    verdict: { type: 'string', enum: ['clean', 'problems'] },
    problems: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          severity: { type: 'string', enum: ['blocker', 'major', 'minor'] },
          what: { type: 'string' },
          repro: { type: 'string' },
          suggestedFix: { type: 'string' },
          preExisting: { type: 'string', description: 'whether it also happens on main f57f815, on compiler-fixes 0fb5a9f, on nested bd999c5, or only after the merge' },
        },
        required: ['severity', 'what', 'repro', 'preExisting'],
      },
    },
    checked: { type: 'array', items: { type: 'string' } },
  },
  required: ['verdict', 'problems', 'checked'],
}

phase('Merge')
const merge = await agent(`${COMMON}

Task: in <worktrees>/nested-functions, run 'git fetch origin claude/compiler-fixes main' and then 'git merge --no-ff origin/claude/compiler-fixes'. Resolve the conflicts so that both branches' semantics are kept in full. Known conflicts: docs/encantis.md (4 hunks), packages/compiler/checker.ts (7 hunks) and packages/compiler/codegen.ts (2 hunks).

Points that need care:
1. checkIfChain (compiler-fixes) replaces the if/elif code in which the nested branch added the N18 condition regions. These are withNarrowing(bounds, [condition, then]...), the 'seen' list of earlier conditions, boundsAfterAllFalse(seen), checkElifCondition, and the region passed for else. Port these regions into checkIfChain for both plain and 'let' heads, including the new elif-let binding. Make sure an elif let's pattern, its condition and the earlier conditions are all in the region, so that a nested call or an assignment in any of them invalidates narrowing as N18 says. Check inferIfLet too.
2. Test naming. The nested branch's checker gives test frames the paths 'test_<prefix>' and '__test_anon_<offset>', and the codegen names 12.4 test functions '__test_<prefix>_<ident>'; instance keys of comptime parameters depend on these (N36, N37). compiler-fixes names a test's function '$__test<n>' and its helpers '<watId>.<ident>'. One naming scheme must hold everywhere: the checker's frame path, the instance key, nestedToWat's names for a test's nested functions, the hover text, and the WAT names. Prefer compiler-fixes' scheme (it fixes #61) and adapt the nested branch to it. The nested-review t15/t16/t17 probes (<worktrees>/nested-scratch/review-semantics/refuse/t15-same-path.ents and others) should then be fixed or refused as #61 intends; say which.
3. 'already declared' messages. Keep the nested branch's ownNameError / nestedNamedBefore checks, and add compiler-fixes' declaredFirst suffix where the message is an 'already declared' one. Use firstOf(existing) for takenName. Spec examples on both sides may need their expected messages updated.
4. Keep compiler-fixes' 'already declared in this test' rule alongside nested functions in tests. A capturing test-top function that is a nested function (N36) must still count as a name of the test.
5. forToWat: keep both changes, the nested branch's steadyRead(stmt, iterWat, ctx) and compiler-fixes' signed-count lowering.
6. hostGlobalChecks signature, emitTestDecl's import handling and the codegen import line: take compiler-fixes' forms and keep the nested additions (CapturedVar, NestedCall, nestedToWat calls).
7. Auto-merged files (generics.test.ts, spec/generics.md, meta.ts, editing.test.ts, grammar.md) must still be right. N37 turned some refusals into accepted examples, and compiler-fixes touched test naming in the same files.

After resolving:
- 'bunx tsc --noEmit -p packages/compiler' (or the repo's typecheck script) is clean, and so is biome lint.
- 'bun test spec' passes, and bun test packages/compiler/nested.test.ts, parser.test.ts and generics.test.ts pass.
- Re-run every probe and repro under <worktrees>/nested-scratch/review-semantics/ (repro/, refuse/, probes/) and <worktrees>/nested-scratch/review-regressions/probes/ with the merged compiler (bun packages/cli/src/cli.ts check|test|wasm ...). Compare against bd999c5's output: worktree <worktrees>/nested-review-semantics is at 33035a9, so create a detached worktree at bd999c5 under <worktrees>/nested-scratch/merge/ for the baseline. Explain every difference; only differences that come from compiler-fixes' intended changes are acceptable.
- Golden: golden hashes should be compiler-fixes' (the nested branch changed none). If golden.test.ts fails, find out why before regenerating anything.
- Then run 'flock <worktrees>/locks/bigjob.lock bun run ci' (exit 0 needed) and record the counts.
- Commit the merge with a message saying what was merged and how the conflicts were resolved, plus the trailer. Push with 'git push origin claude/nested-functions' (retry network errors up to 4 times).
- Update <worktrees>/nested-scratch/PR-BODY.md: say at the top that the PR is stacked on #263 (the branch merges claude/compiler-fixes, so #263 should be merged first). Update the CI numbers and the t15/#61 note. Keep the rest.
Return what you resolved and how, the probe differences, the golden status, the CI result and the new head.`, { label: 'merge', phase: 'Merge', schema: MERGE_SCHEMA })

if (!merge || !merge.pushed) {
  return { merge, note: 'merge did not complete; no review run' }
}

phase('Review')
const REVIEWERS = [
  {
    key: 'merge-loss',
    prompt: `Review the merge commit ${merge.head} on claude/nested-functions for lost or broken hunks. Make your own detached worktree at ${merge.head} under <worktrees>/nested-scratch/merge-review-loss/.
- Use 'git show --remerge-diff ${merge.head}' (or compare the merge against both parents, bd999c5 and 0fb5a9f, file by file) to see every resolution.
- For each hunk of either parent in checker.ts, codegen.ts, docs/encantis.md, meta.ts, queries.ts, generics.test.ts and spec/generics.md, confirm the merged result keeps its effect.
- Pay special attention to the N18 narrowing regions now living in checkIfChain, the test naming scheme across checker, codegen, hover and instance keys, and the 'already declared' messages.
- Write probes for anything that looks dropped and run them against the merge and both parents. Each parent has a worktree: <worktrees>/compiler-fixes at 0fb5a9f (read-only for you, run the CLI only) and a bd999c5 worktree under <worktrees>/nested-scratch/merge/, or make your own.
Report only problems you reproduced.`,
  },
  {
    key: 'interactions',
    prompt: `Attack the interactions between the two merged features at ${merge.head} on claude/nested-functions. Make your own detached worktree under <worktrees>/nested-scratch/merge-review-interact/.
Write and run new programs (bun packages/cli/src/cli.ts check|test|wasm|compile), and compare their run results with what the reference (docs/encantis.md) says:
- elif let and if let chains whose conditions, patterns or branches call nested functions that write narrowed or bound variables (N18 must refuse unchecked reads; elif let bindings must be right);
- nested functions and capturing test-top functions in tests under the new test naming ('test:<name>' exports, '$__test<n>'), including tests with the same name or punctuation-only differences (#61), groups, anonymous tests, and test functions given to comptime parameters (N37), one generic given functions from two tests;
- the 'first declared at' messages for every name clash nested functions add (a nested function vs a param, a let, a sibling, a later let, a loop variable), and their spec examples;
- for loops with signed counts inside nested functions that write the count or the loop's bounds;
- & of a nested function or a captured pointer (#37), and a nested function's parameter named like a def (#38);
- lib/stack extend used from a nested function.
Each result must match the reference; a wasm validation failure or crash is always a problem. Say for each problem whether it is pre-existing on a parent or new in the merge.`,
  },
]
const reviews = await parallel(REVIEWERS.map((r) => () => agent(`${COMMON}\n\n${r.prompt}`, { label: `review:${r.key}`, phase: 'Review', schema: REVIEW_SCHEMA })))

const problems = reviews.filter(Boolean).flatMap((r, i) => (r.problems || []).map((p) => ({ ...p, from: REVIEWERS[i].key })))
log(`${problems.length} problems from ${reviews.filter(Boolean).length} reviews`)
if (problems.length === 0) {
  return { merge, reviews, fix: null }
}

phase('Fix')
const fix = await agent(`${COMMON}

The merge of claude/compiler-fixes into claude/nested-functions is at ${merge.head} (pushed). Two reviewers reported these problems:
${JSON.stringify(problems, null, 1)}

In <worktrees>/nested-functions:
- reproduce each problem;
- fix each one that is new in the merge or comes from the nested-functions branch;
- for a problem that is pre-existing on main or comes only from compiler-fixes, fix it on this branch only if the fix is small and clearly right, and otherwise leave it and say so (it will be filed as an issue);
- add a test or spec example for each fix;
- keep golden hashes unchanged unless a change is explained;
- run 'flock <worktrees>/locks/bigjob.lock bun run ci' to exit 0;
- commit with the trailer and push to origin claude/nested-functions;
- update <worktrees>/nested-scratch/PR-BODY.md if anything it says changed (CI numbers, notes).
Return, for each problem: fixed (commit) or not, and why.`, {
  label: 'fix', phase: 'Fix',
  schema: {
    type: 'object',
    properties: {
      head: { type: 'string' },
      pushed: { type: 'boolean' },
      outcomes: { type: 'array', items: { type: 'object', properties: { what: { type: 'string' }, fixed: { type: 'boolean' }, commit: { type: 'string' }, note: { type: 'string' } }, required: ['what', 'fixed', 'note'] } },
      ci: { type: 'string' },
      unfixedBugsToFile: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, preExistingOn: { type: 'string' } }, required: ['title', 'repro', 'preExistingOn'] } },
    },
    required: ['head', 'pushed', 'outcomes', 'ci'],
  },
})
return { merge, reviews, fix }
