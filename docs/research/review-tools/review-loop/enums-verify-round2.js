// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'enums-verify-round2',
  description: 'Round 2: adversarially verify the enums branch after its review fixes (2cfd15d..c3ba480), then fix',
  phases: [
    { title: 'Verify', detail: 'three reviewers with distinct lenses' },
    { title: 'Fix', detail: 'fix confirmed problems, CI, push, update PR body file' },
  ],
}

const COMMON = `Repository: Encantis (TS/bun compiler to wasm). Branch claude/enums (worktree <worktrees>/enums, head c3ba480) implements enums per reference 2.9 (#169, owner decision: the reference's design). It is built on origin/claude/compiler-fixes (0fb5a9f, PR #263), which is built on main f57f815.
- Design: <worktrees>/enums-scratch/design/DESIGN.md.
- Reference: docs/encantis.md, sections 1.3, 1.4, 2.9, 2.12, 3.x, 5.x (match, if let) and the Implementation Status table.
- PR description draft: <worktrees>/enums-scratch/PR-BODY.md.
- Stages 1 to 6 and the reference are 2cfd15d. A first review's fixes are 827c1b9, 4253edf, 1a2cfc2 and c3ba480, and these have not been reviewed. They change:
  - the folding of a global's payload constants;
  - editor definition, references and highlight at enum declarations, variants, constructors and payload fields;
  - typing a refused binary or unary operator, or a builtin given the wrong kind of operand, as RECOVERY, for every type (structs, bools and pointers too), which removes second errors;
  - an unknown type resolving to RECOVERY instead of the i32 sentinel;
  - a contested capitalised name adding nothing after its clash;
  - a type's name used as a value being one error (namesType);
  - the spec examples for the tag boundaries and the part counts;
  - examples/types/enums.ents and its golden entry;
  - ast.partBinding and types.variantSignature.
- Review the fixes with 'git diff 2cfd15d c3ba480' and the whole branch with 'git diff origin/claude/compiler-fixes c3ba480'.
- Earlier review probes are in <worktrees>/enums-scratch/reviewer-semantics and reviewer-regressions.

Rules:
- make your own detached worktree(s) under <worktrees>/enums-scratch/verify-r2/<your-key>/;
- never modify <worktrees>/enums or another branch's worktree (except in the Fix stage);
- heavy runs go through 'flock <worktrees>/locks/bigjob.lock ...';
- no PRs, issues or comments;
- never write the board-builder project's name in repository text;
- commit messages end with a blank line and then:
<co-author line>
<session line>
Report only problems you reproduced, each with a runnable repro (file path and command), what the reference says, and whether it also happens at 2cfd15d, at 0fb5a9f or on main f57f815.`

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
          commit: { type: 'string' },
          what: { type: 'string' },
          repro: { type: 'string' },
          suggestedFix: { type: 'string' },
          preExisting: { type: 'string' },
        },
        required: ['severity', 'what', 'repro', 'preExisting'],
      },
    },
    checked: { type: 'array', items: { type: 'string' } },
  },
  required: ['verdict', 'problems', 'checked'],
}

const LENSES = [
  {
    key: 'semantics',
    prompt: `Lens: run-time correctness of enums against reference 2.9. Write programs and run them with 'bun packages/cli/src/cli.ts test|wasm', checking results in node.
Cover:
- every slot rule: i32/i64/f32/f64 sharing, u8 and u16 tags, wide integers, nested enums, structs and arrays in payloads;
- registers and memory, loads and stores through *T, *mut T, []T and *[N]T;
- range fills and copies;
- globals with folded constant payloads, including negative, wide, float, sizeof and nested ones (827c1b9 changed this);
- match and if let / elif let on values and on memory, exhaustive and with _;
- unknown tags from the host;
- enums as parameters, results, named results, tuple parts, generic arguments (comptime T: type) and generic type parameters;
- equality on unit-only enums.
Build an independent model of the layout and the slot assignment from the reference text alone (not from the code), and compare it with the compiler over many generated enums (random variant lists and payload types) for sizeof, bytes in memory and round trips through memory and the host boundary. Report any wrong value, invalid wasm or crash.`,
  },
  {
    key: 'diagnostics',
    prompt: `Lens: the checker changes that reach beyond enums (4253edf and 1a2cfc2): refused operators, unary operators and builtins typed RECOVERY for every type; an unknown type as RECOVERY; a contested name; a type's name used as a value.
- Hunt for errors that are now missed. A RECOVERY value must never let an invalid program pass check. Try a refused operator whose result flows into an index, a return, a call argument, a store, a comptime argument, a generic instance, a condition, a defer, a global initializer and a data initializer. In each case the program must still fail check, and codegen must never run on it.
- Hunt for regressions in messages. Run every errors block of docs/encantis.md and spec/*.md (bun test spec), every example and lib file, and every probe under <worktrees>/enums-scratch, with 'check' at 0fb5a9f and at c3ba480, and list each difference in errors. Every difference must be the removal of a misleading follow-on or an intended enum change.
- Check the LSP diagnostics and the --json output for the same files.
- Run 'flock <worktrees>/locks/bigjob.lock bun test'.`,
  },
  {
    key: 'editor-and-docs',
    prompt: `Lens: the editor and the reference after 827c1b9 and c3ba480.
- Hover, definition, references, rename, document highlight, completion, document symbols, semantic tokens and inlay hints at enum names, variants, constructors, payload fields (named and unnamed), pattern parts and refused pattern bindings. Use the CLI query commands and packages/lsp (see packages/lsp/src/*.test.ts for how to drive it).
- Cross-module: an enum restated in two modules.
- Rename a variant and an enum and check that the result still checks.
- Check that examples/types/enums.ents is idiomatic per docs/agent-guide.md and the reference, and that its golden entry is the only new one.
- Read reference 2.9 and every other section the branch changed. Each sentence must be true at c3ba480: write a probe for each claim that has no spec example. The Implementation Status table must match.
- Check the PR description draft's claims and numbers.`,
  },
]

phase('Verify')
const reviews = await parallel(LENSES.map((l) => () => agent(`${COMMON}\n\n${l.prompt}`, { label: `verify:${l.key}`, phase: 'Verify', schema: REVIEW_SCHEMA })))
const problems = reviews.filter(Boolean).flatMap((r, i) => (r.problems || []).map((p) => ({ ...p, from: LENSES[i].key })))
log(`${problems.length} problems from ${reviews.filter(Boolean).length} reviewers`)
if (problems.length === 0) return { reviews, fix: null }

phase('Fix')
const fix = await agent(`${COMMON}

Round-2 reviewers reported:
${JSON.stringify(problems, null, 1)}

In <worktrees>/enums (branch claude/enums), run 'git pull --ff-only origin claude/enums' first. Then:
- reproduce each problem;
- fix each one that comes from this branch;
- for one that is pre-existing on main or only from compiler-fixes, fix it here only if the fix is small and clearly right, and otherwise report it for filing, with a repro that runs on main f57f815 (worktree <worktrees>/nested-review-regressions-main);
- add a test or spec example for each fix;
- keep existing golden hashes unchanged unless a change is explained;
- run 'flock <worktrees>/locks/bigjob.lock bun run ci' to exit 0, and 'bun test spec';
- compare the CLI output of every probe under <worktrees>/enums-scratch/ between c3ba480 and your head, and explain each difference;
- commit with the trailer and push to origin claude/enums, retrying network errors up to 4 times;
- update <worktrees>/enums-scratch/PR-BODY.md where claims or numbers change, keeping the rest word for word. It must start by saying the PR is stacked on #263.
Return, for each problem, whether it is fixed (with the commit) or not, and why.`, {
  label: 'fix', phase: 'Fix',
  schema: {
    type: 'object',
    properties: {
      head: { type: 'string' },
      pushed: { type: 'boolean' },
      outcomes: { type: 'array', items: { type: 'object', properties: { what: { type: 'string' }, fixed: { type: 'boolean' }, commit: { type: 'string' }, note: { type: 'string' } }, required: ['what', 'fixed', 'note'] } },
      ci: { type: 'string' },
      prBodyChanged: { type: 'boolean' },
      unfixedBugsToFile: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, preExistingOn: { type: 'string' } }, required: ['title', 'repro', 'preExistingOn'] } },
    },
    required: ['head', 'pushed', 'outcomes', 'ci', 'prBodyChanged'],
  },
})
return { reviews, fix }
