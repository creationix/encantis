// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'nested-verify-round9',
  description: 'Round 9: adversarially verify the fixes 44d4d51..61841bd on claude/nested-functions (PR #268), then fix',
  phases: [
    { title: 'Verify', detail: 'three reviewers with distinct lenses on 44d4d51..61841bd' },
    { title: 'Fix', detail: 'fix confirmed regressions, CI, push, update PR body file' },
  ],
}

const COMMON = `Repository: Encantis (TS/bun compiler to wasm). PR #268 is on branch claude/nested-functions, worktree <worktrees>/nested-functions. It adds non-escaping nested functions. The design is <worktrees>/nested-scratch/design/DESIGN.md. The reference is docs/encantis.md (sections Nested Functions, 3.3, 3.4, 7.1, 7.2, 8.4, 8.6, 8.8, 9.0, 12.3, 12.4, 12.5, 12.6). The PR description is <worktrees>/nested-scratch/PR-BODY.md.

History:
- 46a254b merged #263 (compiler-fixes) in. Eight review rounds followed.
- Round 8's fixes, 44d4d51..61841bd, have not been reviewed. Read each commit message with 'git log 44d4d51..61841bd':
  - 5f51c93 (checker):
    - sharedByModule strips only the leading % of an uncallable import's name, instead of cutting it at the first ':';
    - module code below a test that took a name over is told the module's own declaration of it (declaredFirst resolves with seenAs);
    - a grouped import's earlier item that a later item replaced is the test's (seenAs).
  - a924320 (checker, meta, queries):
    - a test's function or import that is refused its name keeps its own type (keepOwn), in encantis hover and in the language server;
    - in the language server, a method call x.f() is the declaration the checker recorded for f(x), at the generic's own offset in a generic's body;
    - where a generic's nested-function instances differ, the generic's signature is printed from its declaration with typeText, not from the source text (replacing 654e87f's writtenType).
  - dd6f15b: the inline flag on keepOwn's symbol.
  - 61841bd: the refused type is kept in a separate refusedOwn map, not in funcSyms. Hover and the language server's listing read it for the type only. A refused declaration is listed where 44d4d51 listed it; one refused a global's name is listed nowhere.
  - 4851d4a (docs, 12.4): a call above a test's function or import of the name calls the test's function. The build does not assemble only where the wasm types differ; where they are the same, it assembles and runs the test's function.
- Diff: 'git diff 44d4d51 61841bd'. Codegen is not changed in this round.
- Earlier probes are under <worktrees>/nested-scratch/ (verify-r3 .. verify-r8 and older). The round-8 fixer's comparison is in verify-r8/fix/cmp/ (explained.txt) and its editor sweeps in verify-r8/fix/sw/.
- Already filed, so do not report these again: #61, #74, #267, #269, #270, #272, #273, #274, #275, #276, #277, #278, #279, #284 (rename and references at a test's refused function go to the module's functions).

Scope: this round is about the round-8 commits only. Report a problem only when:
- one of those commits causes it (a regression from 44d4d51); or
- one of them leaves incomplete the exact case its message claims to fix.
Do not report problems that are on main f57f815 and that these commits neither cause nor claim to fix, unless a round-8 commit made reachable a wrong run result, invalid wasm, a crash or a hang. Do not report wording preferences.

Rules:
- Make your own detached worktree(s) under <worktrees>/nested-scratch/verify-r9/<your-key>/.
- Never modify <worktrees>/nested-functions or another branch's worktree, except in the Fix stage.
- Heavy runs go through 'flock <worktrees>/locks/bigjob.lock ...'.
- No PRs, issues or comments.
- Never write the board-builder project's name in repository text.
- Commit messages end with a blank line and then:
<co-author line>
<session line>

Report only problems you reproduced. For each, give:
- a runnable repro (file path and command);
- what the reference says;
- the commit where it first appears;
- the result at 44d4d51 and at 61841bd;
- whether it is on main f57f815 (worktree <worktrees>/nested-review-regressions-main).`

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
    key: 'checker',
    prompt: `Lens: what 5f51c93, a924320 and 61841bd's checker parts (declaredFirst with seenAs, keepOwn and refusedOwn) accept, refuse and say. Write variants and run them with 'bun packages/cli/src/cli.ts check|test|wasm'.

seenAs and declaredFirst:
- Use a test that takes a name over with a function, a single import or a grouped import of two and three items, of each kind (host and source function, global).
- After it, reuse the name in module code below the test, in a later test, in a group and nested test, and inside the same test. Reuse it as a let, function, import, global, def, data, nested function and match binding.
- Each clash must be told the right first: the module's own declaration for module code, and the test's for the test, per 3.3 and 12.4. Each must be said once, at the right place and with the right kind.
- Compare with 44d4d51. Every difference must be one 5f51c93 intends.

keepOwn and refusedOwn:
- Use refused test functions and imports of every refusal kind: an import's name, a generic's name, a global's name, a name several module functions share, and a second of the test's names.
- No refused declaration may now be taken as declared anywhere it was not at 44d4d51. Check calls of the name in the test, the grouped-import walk, later tests, never-used warnings, and the test build.
- Run each test build. Results and wasm must equal 44d4d51's except where the round-8 messages say.

Uncallable import names in sharedByModule: try names with ':', '%', several ':' and a leading ':'. No suffix, '%' key, instance key or __test name may reach any message.

A valid program refused, an invalid one accepted, a duplicate error, or a wrong place or kind is a problem.`,
  },
  {
    key: 'editor',
    prompt: `Lens: the editor after a924320 and 61841bd. Drive the language server (packages/lsp, as serve.test.ts does) and the CLI queries (hover, definition, references, rename, highlight, symbols, completion, inlay hints, semantic tokens, --json).

Method calls x.f() through generateHintsForCallee's symbolRefs:
- Cover overloads, imports, re-imports, generics (with and without instances, and with a refused second generic), and nested functions of generics and non-generics.
- Cover methods on structs, enums, pointers and slices, chains x.f().g(), method calls in tests, in generic bodies and in instances, and method calls naming a builtin.
- Definition, references, highlight, rename and inlay hints must agree between the CLI and the LSP, and must be as at 44d4d51 except where a924320 says. A rename must leave a program that checks and means the same.

refusedOwn:
- At each refused test function and import (every refusal kind), hover, definition, references, symbols, outline and inlay hints, in the CLI and in the LSP.
- A refused declaration must be listed only where 44d4d51 listed it, now with its own type.
- No module code, module global or other declaration may answer with a refused declaration's symbol.

typeText for a generic's nested function whose instances differ:
- Signatures with tuples, nested tuples, named results, [4:u32]T, ?*T, *mut T, []mut T, [*]T, function-typed and comptime parameters, aliases, and types from other modules.
- The text must be the type as the type printer shows it. hover --json must keep its keys and their order.

Ordinary code: run the CLI query sweep and the LSP sweep over examples/, lib/ and earlier editor probes (verify-r6/r7/r8 editor dirs) at 44d4d51 and at 61841bd. Every difference must be one the round-8 messages name.

Run 'flock <worktrees>/locks/bigjob.lock bun test' in your worktree.`,
  },
  {
    key: 'docs-runtime',
    prompt: `Lens: the 12.4 text of 4851d4a, the PR description, and the run-time results of test builds after a924320 and 61841bd.

12.4 (git diff 44d4d51 61841bd -- docs):
- Each sentence must be true at 61841bd. Write programs for every case it names: a call above a test's function or import of the name, where the wasm types differ (i64 against i32, another number of params or results, f32 against i32) and where they are the same (u32/i32, u8/i32, bool/i32, a pointer against i32).
- Do this for module functions and for imports, host and source, in groups and nested tests.
- Run 'bun packages/cli/src/cli.ts test' and check what assembles, what fails, and what is called, using a host that answers the imports.
- Any case the text gets wrong is a problem. 'bun test spec' must pass.

Test builds: 'encantis test' of every example, lib file and earlier probe under <worktrees>/nested-scratch/ must give the same results and the same wasm at 44d4d51 and at 61841bd, since codegen did not change. Any difference is a problem unless a round-8 message explains it.

'encantis compile' and 'encantis wasm' of all examples and lib files must be byte-identical to 44d4d51, and 'bun test golden --timeout 300000' must pass.

The PR description (PR-BODY.md) must be true at 61841bd: its claims (the 'Also fixed here' paragraphs for rounds 7 and 8 in particular), its numbers (tests, spec, checks) and its decisions list.`,
  },
]

phase('Verify')
const reviews = await parallel(LENSES.map((l) => () => agent(`${COMMON}\n\n${l.prompt}`, { label: `verify:${l.key}`, phase: 'Verify', schema: REVIEW_SCHEMA })))
const problems = reviews.filter(Boolean).flatMap((r, i) => (r.problems || []).map((p) => ({ ...p, from: LENSES[i].key })))
log(`${problems.length} problems from ${reviews.filter(Boolean).length} reviewers`)
if (problems.length === 0) return { reviews, fix: null }

phase('Fix')
const fix = await agent(`${COMMON}

Round-9 reviewers reported:
${JSON.stringify(problems, null, 1)}

In <worktrees>/nested-functions, run 'git pull --ff-only origin claude/nested-functions' first. Then:
- Reproduce each problem.
- Fix each regression from 44d4d51..61841bd, and each case a round-8 commit claims and leaves incomplete.
- If a problem is on main f57f815 and no round-8 commit caused it or made it reachable, do not fix it here. Report it for filing (unfixedBugsToFile), with a repro that runs on main f57f815 (worktree <worktrees>/nested-review-regressions-main). This PR must stop growing with fixes of main's bugs.
- Keep each fix as small as the problem allows, and do not rework code no problem points at. After each fix, rerun the editor sweeps the round-8 fixer used (verify-r8/fix/sw/), so that a fix does not bring a new regression, as a924320 did.
- Add a test or spec example for each fix.
- Keep golden hashes unchanged unless a change is explained.
- Run 'flock <worktrees>/locks/bigjob.lock bun run ci' until it exits 0, and run 'bun test spec'.
- Compare the CLI output of every probe under <worktrees>/nested-scratch/ between 61841bd and your head, and explain each difference.
- Commit with the trailer and push to origin claude/nested-functions, retrying network errors up to 4 times.
- Update <worktrees>/nested-scratch/PR-BODY.md where claims or numbers change, keeping the rest word for word. That includes the CI line's commit and review count.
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