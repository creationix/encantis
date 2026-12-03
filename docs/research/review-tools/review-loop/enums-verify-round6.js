// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'enums-verify-round6',
  description: 'Round 6: adversarially verify the enums branch fixes d199c02..32610d6 (PR #271), then fix',
  phases: [
    { title: 'Verify', detail: 'three reviewers with distinct lenses on d199c02..32610d6' },
    { title: 'Fix', detail: 'fix confirmed regressions, CI, push, update PR body file' },
  ],
}

const COMMON = `Repository: Encantis (TS/bun compiler to wasm). Branch claude/enums (worktree <worktrees>/enums, head 32610d6, PR #271) implements enums per reference 2.9 (#169). It is built on origin/claude/compiler-fixes (0fb5a9f, PR #263), which is built on main f57f815.
- Design: <worktrees>/enums-scratch/design/DESIGN.md.
- Reference: docs/encantis.md, sections 1.3, 1.4, 2.9, 2.10, 2.12, 3.1, 3.2, 3.x, 5.x (match, if let), 6.3, 9.x and 11.3, and the Implementation Status table.
- PR description: <worktrees>/enums-scratch/PR-BODY.md. Its decisions D39 and D41 cover the chain forms and the nesting limit.

Five review rounds have been fixed. Round 5's fixes, d199c02..32610d6, have not been reviewed. Read each commit message ('git log d199c02..32610d6').

3cdc52d and 32610d6 (codegen, nesting limit):
- An if, block or loop that is the condition of another if counts as an operand. For an if that is 28 (32610d6), and for a block or loop 30.
- A decimal float constant counts 1200, because wabt reads it with strtod and its 8 KiB frame. nan, inf and hex floats count 30.
- A function or test is written again in the form that nests less also where its weighted nesting is past MAX_NESTING, not only where it is more than 100 ifs, blocks and loops deep.
- 2.12 gives the counts: 151 ifs, 139 blocks or loops, 233 other instructions, and 248 tests of an || chain.

28c5b19 and 964a8ed (checker and data):
- -z for def z: f32 = 0 is -0, also for a def typed with a type's name (type F = f32), and one-number data of it is accepted.
- An f32 literal is the f32 nearest its decimals (decimalF32), in code, globals, defs and data.
- A def of a float type is evaluated in that type: def m: f64 = 1 / 0 is infinity, and def h: f64 = 7 / 2 is 3.5.
- A run-time value for a comptime value parameter keeps its own code's errors. Only the if-let/?? advice is held back.
- A read of an element whose type did not resolve, at an index not known to be in range, says nothing. Writes are still checked.
- constantBesidesLeftOut: around a left-out variant in a length or comptime argument, other errors are said.
- Data of a written type given a refused value is of that type.
- A tuple for data of a number, bool or enum is checked. One for a pointer is not, which is 3.2's known bug (964a8ed).

e659a17 and cb4e941 (editor):
- A rename's error counts as the program's own only if it is at the same place once the edits are taken back, and in the same words with the names swapped either way.
- Written signatures are shown at calls (CLI signature help and LSP hover), and on one line in the CLI's symbols.
- No empty type is printed in symbols.
- A generic type declared second answers nothing.

Diffs: review this round with 'git diff d199c02 32610d6', and the whole branch with 'git diff origin/claude/compiler-fixes 32610d6'.

Earlier review probes are under <worktrees>/enums-scratch (reviewer-*, verify-r2 .. verify-r5):
- the round-5 reviewers' tools are in verify-r5/rt (wabt depth probes in p/, nesting and data models) and verify-r5/editor (rename sweep tools);
- the round-5 fixer's comparison is in verify-r5/fixer/resume/ (diff.txt, fin/, rs.fix2.jsonl).

Already filed, so do not report these again:
- #112;
- #272, #274, #277, #278, #280, #281, #282, #283;
- #130 (a constructor call as one-value data is refused);
- #285 (one-number data negated in parentheses, -(1.5), is refused).

Scope: this round is about the round-5 commits only. Report a problem only when:
- one of those commits causes it (a regression from d199c02); or
- one of them leaves incomplete the exact case its message claims to fix.
Do not report problems that are on main f57f815 and that these commits neither cause nor claim to fix. The exception is a wrong run result, invalid wasm, a crash or a hang that a round-5 commit made reachable. Do not report wording preferences.

Rules:
- Make your own detached worktree(s) under <worktrees>/enums-scratch/verify-r6/<your-key>/.
- Never modify <worktrees>/enums or another branch's worktree, except in the Fix stage.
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
- the result at d199c02 and at 32610d6;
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
    key: 'runtime',
    prompt: `Lens: run-time correctness and output after 3cdc52d, 32610d6 and 28c5b19's numbers. Run programs with 'bun packages/cli/src/cli.ts test|wasm|compile' and check results in node. Use timeouts on every wabt run.

The new weights (cond-if 28, cond block or loop 30, decimal float constant 1200):
- Find programs that main f57f815 assembles and runs correctly and that 32610d6 refuses, especially code like real code. Try:
  - float-heavy math: polynomials, Horner forms, matrix and vector code, unrolled loops with f32/f64 constants at depth, and constants inside nested calls and if-expressions;
  - long && and || chains mixed with arithmetic, nested in loops, matches and if-expressions;
  - conditions that are blocks (if let, match as a condition);
  - generic instances and tests.
- Each such program is a problem, unless D41's stated margin covers it (say how far it is from wabt's measured limit).
- Find programs the limit still hands to wabt that hang or abort: float constants of other spellings (exponents, underscores, many digits, f32 suffixes, negated), other expensive instructions, and mixes. Use the wabt depth probes in verify-r5/rt/p and measure.
- Check that the regeneration on weight (not only depth) gives the same results as main for every function it now rewrites. Re-run the nesting model on new seeds.
- 2.12's counts (151 ifs, 139 blocks or loops, 233 other instructions, 248 || tests) must each be exact at 32610d6.

decimalF32:
- Run a large sweep of decimal literals: random, halfway and near-halfway, subnormal, max and min, with exponents, and negated.
- Compare the f32 the compiler writes, in code, globals, defs, one-number data, arrays, repeats and table rows, with the correctly rounded f32 of the decimal text. Compute that exactly, for example with Python's fractions or decimal module and round-half-even on the f32 grid.
- f64 must be unchanged. Code and data must agree.

Float defs in their type (def h: f64 = 7 / 2 is 3.5, def m: f64 = 1 / 0 is inf):
- Integer defs, untyped defs, mixed int and float, f32 defs, and defs used in integer contexts must keep their values.
- Check every use (code, data, globals, lengths, comptime arguments) and compare with main and with the reference.

-0 through named float types and one-number data: every width and alias chain.

Also check that 'encantis compile' and 'encantis wasm' of all examples and lib files are byte-identical to d199c02, or differ only by an explained exact-f32 change. Use 'bun test golden --timeout 300000' and a direct comparison.

A wrong run result, invalid wasm, a crash or a hang is always a problem.`,
  },
  {
    key: 'checker',
    prompt: `Lens: what 28c5b19 and 964a8ed accept, refuse and say.

Valid programs now refused:
- Compare 'check' at d199c02 and at 32610d6 over every example, lib file, spec block (bun test spec) and probe under <worktrees>/enums-scratch, and list each difference.
- Every new error must be on an invalid program. Every removed error must be a follow-on.
- Pay attention to tuples given for data, which are now checked against number, bool and enum types: data of struct, tuple, array, pointer, slice, alias and enum types, with mut and without, nested tuples, and named fields.

Invalid programs now accepted:
- The silent refused-element read at an unknown index: try reads, address-of, method calls, passing as an argument, comparison, and use in a condition, of elements of *[N]Nope, []Nope, [*]Nope and nested arrays.
- Exactly one error must remain (the unresolved type's), and codegen must never run.
- Writes must still be checked.

constantBesidesLeftOut:
- Left-out variants in array lengths, repeat counts, comptime arguments, def initializers and data sizes, combined with unknown names, run-time values, calls, and other left-out variants.
- Every independent error must be said once, and no valid program may be refused.

A run-time value for a comptime value parameter: every kind of expression. Its own errors must be said once, with no if-let/?? advice.

Data of a written type given a refused value is of that type: uses of it must be checked as that type, with no duplicate errors.

Float def evaluation in its type: a def of a float type whose integer value overflowed before, or whose division by zero was refused, or that is used where an integer is needed. The messages must be right.

Check that the remaining errors are each at the right place and said once.

Run 'flock <worktrees>/locks/bigjob.lock bun test'.`,
  },
  {
    key: 'editor-docs',
    prompt: `Lens: the editor and the docs after e659a17 and cb4e941.

Rename (renameProblem, comparing with the names swapped either way):
- Run a rename sweep over every name in every example, lib file and probe with errors and without, to names that clash and that do not, using the round-5 sweep tools in verify-r5/editor.
- A rename that adds an error, or loses one, must be refused.
- A rename that leaves the program's errors as they were, renamed, must go through.
- Try names that appear in messages for other reasons: a parameter's name, a field name, a variant name, a builtin's name, a type's name, and a name that is a prefix or suffix of another.
- Every rename result must recheck to the same errors, renamed.
- The LSP and the CLI must agree.

Written signatures:
- CLI signature help, LSP hover and signature help, at calls, method calls, generic calls, imports and nested calls of functions whose parameters or results did not resolve.
- Signatures written over several lines, with comments, with named results, and with default-looking spacing.
- On one line, as written. Ordinary functions must be shown as at d199c02.

The CLI's symbols with no empty type; and the outline.

A generic type declared second: hover, definition, references, rename, highlight, symbols and outline, at its name, at its uses and at its instances' uses.

Reference sections the round-5 commits changed (2.12, 3.1, 3.2, 11.3 and any other; see 'git diff d199c02 32610d6 -- docs'):
- Each sentence must be true at 32610d6. Write a probe for each claim that has no spec example.
- 'bun test spec' must pass.

The PR description (PR-BODY.md) must be true at 32610d6:
- its claims;
- its numbers (tests, checks, probe counts);
- D39 and D41 (with the new weights);
- the 'Also fixed here' list.`,
  },
]

phase('Verify')
const reviews = await parallel(LENSES.map((l) => () => agent(`${COMMON}\n\n${l.prompt}`, { label: `verify:${l.key}`, phase: 'Verify', schema: REVIEW_SCHEMA })))
const problems = reviews.filter(Boolean).flatMap((r, i) => (r.problems || []).map((p) => ({ ...p, from: LENSES[i].key })))
log(`${problems.length} problems from ${reviews.filter(Boolean).length} reviewers`)
if (problems.length === 0) return { reviews, fix: null }

phase('Fix')
const fix = await agent(`${COMMON}

Round-6 reviewers reported:
${JSON.stringify(problems, null, 1)}

In <worktrees>/enums (branch claude/enums), run 'git pull --ff-only origin claude/enums' first. Then:
- Reproduce each problem.
- Fix each regression from d199c02..32610d6, and each case a round-5 commit claims and leaves incomplete.
- If a problem is on main f57f815 and no round-5 commit caused it or made it reachable, do not fix it here. Report it for filing (unfixedBugsToFile), with a repro that runs on main f57f815 (worktree <worktrees>/nested-review-regressions-main). This PR must stop growing with fixes of main's bugs.
- Keep each fix as small as the problem allows, and do not rework code no problem points at. After each fix, rerun the relevant sweep (nesting model, f32 sweep, rename sweep), so that a fix does not bring a new regression.
- Add a test or spec example for each fix.
- Keep golden hashes unchanged unless a change is explained.
- Run 'flock <worktrees>/locks/bigjob.lock bun run ci' until it exits 0, and run 'bun test spec'.
- Compare the CLI output of every probe under <worktrees>/enums-scratch/ between 32610d6 and your head, and explain each difference.
- Commit with the trailer and push to origin claude/enums, retrying network errors up to 4 times.
- Update <worktrees>/enums-scratch/PR-BODY.md where claims or numbers change, keeping the rest word for word. That includes the CI/Checks lines' commit and review count. It must start by saying the PR is stacked on #263.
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