// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'encantis-compiler-fixes',
  description: 'Fix the Encantis bugs that silently produce wrong code or crash (#37, #38/#138, #40, #43, #257, #61/#255, #39, clash locations), review each adversarially, merge into one branch',
  phases: [
    { title: 'Implement', detail: 'one agent per group of fixes, each on its own branch from origin/main' },
    { title: 'Review', detail: 'adversarial review of each group: variants, regressions, reference text' },
    { title: 'Fix', detail: 'fix what the review found' },
    { title: 'Integrate', detail: 'merge the three branches into claude/compiler-fixes, full CI, PR body' },
  ],
}

const COMMON = `
Context (read carefully; you have no other context):
- Repository creationix/encantis, a language that compiles to WebAssembly (TypeScript compiler, bun workspace). The main checkout is <encantis>: do NOT change its branch or files. Work only in your own git worktree under <worktrees>/, created from origin/main:
  git -C <encantis> fetch origin main
  git -C <encantis> worktree add -b <branch> <worktrees>/<dir> origin/main   (if the worktree or branch already exists from an earlier attempt, reuse it and continue from its PROGRESS.md)
  then run \`bun install\` inside the worktree.
- Keep notes in <worktrees>/fixes-scratch/<dir>/PROGRESS.md (what is done, what is next) so the work can be resumed after a machine restart.
- docs/encantis.md is the source of truth for semantics. Every behaviour change updates it in the same work: state the rule, add or adjust spec examples (blocks between <!-- spec:begin ... --> and <!-- spec:end -->, run by \`bun test spec\`; an \`errors\` block lists the expected messages), remove "known bug" sentences the fix makes untrue, and update the Implementation Status table near the top. docs/grammar.md follows packages/compiler/encantis-grammar.ohm rule for rule; after editing the .ohm, run scripts/bundle-grammar.ts.
- packages/compiler/golden.test.ts pins the wasm of every example (packages/compiler/tests/golden/wasm-sha256.json). The examples must compile to the same bytes unless the fix is meant to change them; if a hash changes, say exactly which example and why, and update the hash only then.
- Heavy runs share a 4-CPU machine with other agents: wrap every full \`bun run ci\` and full \`bun test\` in \`flock <worktrees>/locks/bigjob.lock\` (targeted tests such as \`bun test packages/compiler/checker.test.ts\` or \`bun test spec\` need no lock).
- Commits: small and focused, each message ending with exactly these two lines:
  <co-author line>
  <session line>
  Never write an AI model name anywhere else in files or commit messages. Never write the board-builder project's name in any file, commit or result; call that project "a board-builder port".
- Push only your own branch: \`git push -u origin <branch>\` (retry up to 4 times with backoff on network errors). Never push to main, never rebase or force-push a pushed branch, use merge commits only. Do not open pull requests and do not create or comment on GitHub issues: report everything in your result.
- Owner policy: pre-1.0, breaking changes are fine, but "Encantis should have little magic in the wasm translation". The compiler will later be rewritten in Rust once the language design is stable, so make each rule precise in the reference and pinned by spec examples (they will serve as the conformance suite); do no work on the checker's speed.
- The CLI: \`bun packages/cli/src/cli.ts check|compile|wasm|test <file.ents>\` from the worktree root.
`

const GROUPS = [
  {
    key: 'refusals', branch: 'claude/fix-refusals', dir: 'fix-refusals',
    items: [
      `#37: \`&\` before a value that is already a pointer (a pointer, slice, many-pointer or optional pointer that has no place in memory: a variable, parameter, call result, cast) compiles to the pointer itself, silently. Reference (section 4.6, the paragraph "Write \`&\` only before a literal, an element, or a value that lies in memory ...") calls it a known bug with the rule undecided. Make it a checker error that says the value is already a pointer and to drop the \`&\`. If \`&\` of a pointer-typed field or element that lies in memory gives its address today, keep that. Do NOT change \`&\` before a string, array or tuple literal (#145 and owner question #225 stay open). The board-builder port met it as \`&base[k] as [*]Pt\`, which parses as \`&(base[k] as [*]Pt)\`: that must now be refused.`,
      `#38 and #138: a parameter or a named result that has a def's name. Reference 3.4 says "Neither a parameter nor a named result may have a def's name. The compiler accepts both (known bugs) ...". Make both checker errors at the parameter or result name, in the style of the let message ("'k' is already declared ..."), and remove the known-bug text.`,
      `#40: two modules of one program that each declare memory: check passes and wasm/compile crash with a stack trace. Reference 7.3 says "Two are meant to be an error". Make check report it at the second declaration, naming the module (and line) of the first; compile/wasm then stop with that error, never a stack trace.`,
      `Name clashes (from issue #170: "A name clash does not say where the first declaration is"). By owner decision \`let\` stays function-scoped. Make the "is already declared" messages for a let, a loop variable, a match binding, an if-let binding and a parameter say where the first declaration is (line:col, plus the module file when it is another module). Keep each message's existing beginning so that matching tests and the reference's quoted errors still match, or update every place that quotes one.`,
    ],
  },
  {
    key: 'flow', branch: 'claude/fix-elif-let-signed-count', dir: 'fix-flow',
    items: [
      `#43: \`elif let\` parses but binds nothing (reference 4.7 and 6.4 call it a known bug, and the Implementation Status table lists it). Make an \`elif let name = value\` branch work exactly as an \`if let\` does: the same values (an optional pointer, slice or host reference, an index, a range, an element address), the same checks and messages, the binding seen in that branch only, usable as a value with \`else\`, chaining with further \`elif\`, \`elif let\` and \`else\`. Remove the known-bug text and the status row, and add spec examples, including an error case.`,
      `#257: a count loop over a signed count (\`for i in n\` with \`n: i32\`) tests \`(i32.ge_s i n)\`, so assigning \`i\` 2^31 or more does not end the loop, while reference 5.2 says \`i\` is a u32 compared with the count and a negative count runs no pass. Fix it with the smallest change: for example evaluate a signed count once, clamp a negative one to 0, and compare unsigned. Do NOT rotate loops or otherwise change how unsigned or constant counts are lowered (issue #172's lowerings are undecided). Golden hashes must not change unless an example has a signed variable count; report the release byte change over examples/ and lib/. Add a spec example or test with c_assign_signed: \`for i in n { t += 1; if t == 1 { i = 0x80000000 }; break when t > 10 }\` returns 1 for n = 5.`,
    ],
  },
  {
    key: 'tests-lib', branch: 'claude/fix-test-names-stack', dir: 'fix-tests-lib',
    items: [
      `#61 and #255: test-build name collisions. Two tests with the same name, or with names that become the same after each character outside [a-zA-Z0-9_] is replaced by _, pass check and the test build fails to assemble (#61; the reference's chapter 12 states the naming rule, "In the test build each test is a function exported as test_ followed by its name ..."). And a test whose name maps to test_<name> collides with a module function test_<name> or a module export of that name (#255: \`export func test_xor() ...\` beside \`test "xor"\`). Make check report two tests whose names collide (#61). Make a test's function and export unable to collide with the module's functions and exports (#255), with whatever naming keeps \`encantis test\`, packages/compiler/test-host.ts, examples/examples.test.ts and examples/wide-int/u128test.ents (which exports test_* functions that hosts read) working. Update the reference's description of the test build.`,
      `#39: lib/stack.ents \`alloc\`/\`extend\` wrap past the end for a large n and hand out the stack itself. Fix with a check that cannot wrap (as examples/alloc/static.ents does: compare \`n > space.len - top\`, or the equivalent), keep the code small, and add tests in lib/stack.ents. Report the release byte change of lib/stack.ents and of every example that imports it (golden hashes).`,
    ],
  },
]

const ITEM_RESULT = {
  type: 'object',
  properties: {
    branch: { type: 'string' },
    head: { type: 'string', description: 'commit sha of the pushed head' },
    pushed: { type: 'boolean' },
    items: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          issue: { type: 'string' },
          status: { type: 'string', enum: ['fixed', 'partial', 'not-fixed'] },
          summary: { type: 'string', description: 'the rule now, and what changed' },
          tests: { type: 'array', items: { type: 'string' } },
          referenceEdits: { type: 'string' },
          wasmChange: { type: 'string', description: 'golden hash changes and release byte changes, or none' },
        },
        required: ['issue', 'status', 'summary', 'tests', 'referenceEdits', 'wasmChange'],
      },
    },
    ci: { type: 'string', description: 'result of flock ... bun run ci on the head: pass/fail counts' },
    bugsFound: {
      type: 'array',
      items: {
        type: 'object',
        properties: { title: { type: 'string' }, repro: { type: 'string' }, knownAs: { type: 'string' } },
        required: ['title', 'repro', 'knownAs'],
      },
    },
    notes: { type: 'string' },
  },
  required: ['branch', 'head', 'pushed', 'items', 'ci', 'bugsFound', 'notes'],
}

const REVIEW_RESULT = {
  type: 'object',
  properties: {
    verdict: { type: 'string', enum: ['ok', 'problems'] },
    problems: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          issue: { type: 'string' },
          severity: { type: 'string', enum: ['blocker', 'major', 'minor'] },
          what: { type: 'string' },
          repro: { type: 'string' },
          suggestedFix: { type: 'string' },
        },
        required: ['issue', 'severity', 'what', 'repro', 'suggestedFix'],
      },
    },
    checked: { type: 'array', items: { type: 'string' }, description: 'what you tried, including what held' },
  },
  required: ['verdict', 'problems', 'checked'],
}

const INTEGRATE_RESULT = {
  type: 'object',
  properties: {
    branch: { type: 'string' },
    head: { type: 'string' },
    pushed: { type: 'boolean' },
    merged: { type: 'array', items: { type: 'string' } },
    conflicts: { type: 'string' },
    ci: { type: 'string' },
    goldenChanges: { type: 'string' },
    prTitle: { type: 'string' },
    prBodyPath: { type: 'string' },
    openProblems: { type: 'array', items: { type: 'string' } },
    bugsFound: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, knownAs: { type: 'string' } }, required: ['title', 'repro', 'knownAs'] } },
  },
  required: ['branch', 'head', 'pushed', 'merged', 'conflicts', 'ci', 'goldenChanges', 'prTitle', 'prBodyPath', 'openProblems', 'bugsFound'],
}

const itemList = g => g.items.map((t, i) => `${i + 1}. ${t}`).join('\n\n')

const implementPrompt = g => `${COMMON}
Your task: fix this group of Encantis bugs on branch ${g.branch}, worktree <worktrees>/${g.dir}, scratch <worktrees>/fixes-scratch/${g.dir}/.

${itemList(g)}

For each item:
1. Reproduce it first at origin/main with a probe file (keep probes in the scratch dir) and write the failing test (unit test in packages/compiler/*.test.ts and/or a spec example in docs/encantis.md).
2. Fix it in the compiler (or library), with the reference text updated as described above.
3. Try variants of the bug that the fix might miss (other positions, generics and their instances, imports across modules, tests blocks, method-call form) and cover what you find.
Commit each item separately. At the end run \`flock <worktrees>/locks/bigjob.lock bun run ci\` on the head, make it pass, push the branch, and report.`

const reviewPrompt = (g, impl) => `${COMMON}
Your task: adversarially review the fixes on branch ${g.branch} (pushed head ${impl.head}). Do not trust its author's claims; try to show each fix wrong, incomplete or harmful. Create your own worktree <worktrees>/${g.dir}-review from origin/${g.branch} (detached is fine; do not commit or push), scratch <worktrees>/fixes-scratch/${g.dir}-review/.

The bugs it claims to fix:
${itemList(g)}

The author's report:
${JSON.stringify(impl.items, null, 1)}
Notes: ${impl.notes}

Check, for each item:
- Variants the fix misses (other syntactic positions, nesting, generics and their instances, imports across modules, tests, method-call form, exported functions), each run with the CLI on the branch.
- Programs it now wrongly refuses or miscompiles: build examples/ and lib/ and compare with origin/main (golden hashes; \`bun test packages/compiler/golden.test.ts\`), and run \`bun test spec\`.
- That the reference text states the new rule exactly, that no "known bug" text about it remains, that spec examples pin it, and that error messages say what to do.
- Each commit message ends with the two trailer lines.
Report problems with a concrete repro each; "ok" only if you found nothing worth fixing.`

const fixPrompt = (g, impl, review) => `${COMMON}
Your task: fix the problems a review found on branch ${g.branch} (worktree <worktrees>/${g.dir}, scratch <worktrees>/fixes-scratch/${g.dir}/; the head is ${impl.head}).

The original items:
${itemList(g)}

The review's problems:
${JSON.stringify(review.problems, null, 1)}

Fix each blocker and major problem, and each minor one that is cheap. For any you judge wrong or out of scope, say why in that item's summary. Then run \`flock <worktrees>/locks/bigjob.lock bun run ci\`, make it pass, push, and report the whole group's final state (all items, not only the changed ones).`

phase('Implement')
const results = await pipeline(
  GROUPS,
  g => agent(implementPrompt(g), { label: `implement:${g.key}`, phase: 'Implement', schema: ITEM_RESULT }),
  (impl, g) => impl && agent(reviewPrompt(g, impl), { label: `review:${g.key}`, phase: 'Review', schema: REVIEW_RESULT })
    .then(review => ({ impl, review })),
  (r, g) => {
    if (!r) return null
    const serious = (r.review?.problems ?? []).filter(p => p.severity !== 'minor' || true)
    if (!r.review || r.review.verdict === 'ok' || serious.length === 0) return { group: g.key, final: r.impl, review: r.review, fixed: false }
    return agent(fixPrompt(g, r.impl, r.review), { label: `fix:${g.key}`, phase: 'Fix', schema: ITEM_RESULT })
      .then(fin => ({ group: g.key, final: fin ?? r.impl, review: r.review, fixed: !!fin }))
  },
)

const done = results.filter(Boolean)
log(`groups finished: ${done.map(d => d.group).join(', ')}; missing: ${GROUPS.filter(g => !done.find(d => d.group === g.key)).map(g => g.key).join(', ') || 'none'}`)

phase('Integrate')
const integrate = await agent(`${COMMON}
Your task: merge the fix branches into one branch for one pull request, and prove it.
Create worktree <worktrees>/compiler-fixes on a new branch claude/compiler-fixes from origin/main (scratch <worktrees>/fixes-scratch/integrate/). Merge, with merge commits (\`git merge --no-ff origin/<branch>\`, message ending with the two trailer lines), each of these branches that was pushed:
${done.map(d => `- ${d.final.branch} at ${d.final.head}`).join('\n')}
Resolve conflicts by keeping both fixes (the reference text, tests and golden hashes especially); if two fixes interact, make them work together and say how.
Then run \`flock <worktrees>/locks/bigjob.lock bun run ci\`, make it pass, check that \`bun test spec\` passes, and that golden hashes changed only where a fix meant them to. Push the branch.

Write a pull request body to <worktrees>/fixes-scratch/integrate/PR-BODY.md in plain, exact prose: a Summary; one section per fixed issue (the rule now, the error message or behaviour, before/after with a short repro, the reference sections changed); Checks (CI counts, spec counts, golden changes and byte changes); Notes (anything not fixed, with why). Refer to issues as #N. End the body with exactly:

<pr footer line>

<session link>

The groups' final reports:
${JSON.stringify(done.map(d => ({ group: d.group, items: d.final.items, ci: d.final.ci, notes: d.final.notes, reviewProblems: d.review?.problems ?? [] })), null, 1)}`, { label: 'integrate', phase: 'Integrate', schema: INTEGRATE_RESULT })

return {
  groups: done.map(d => ({ group: d.group, branch: d.final.branch, head: d.final.head, items: d.final.items, ci: d.final.ci, reviewVerdict: d.review?.verdict, reviewProblems: d.review?.problems ?? [], fixed: d.fixed, bugsFound: d.final.bugsFound, notes: d.final.notes })),
  integrate,
}
