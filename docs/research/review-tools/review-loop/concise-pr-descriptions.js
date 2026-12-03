// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'concise-pr-descriptions',
  description: 'Rewrite the descriptions of #259, #268 and #271 to be concise: new syntax and a high-level account of the code change',
  phases: [
    { title: 'Write', detail: 'one writer per PR, examples checked with the branch compiler' },
    { title: 'Review', detail: 'adversarial check of each draft against the code' },
    { title: 'Fix', detail: 'apply the review, final file' },
  ],
}

const SP = '<scratchpad>/prdesc'
const FOOTER = '<pr footer line>\n\n<session link>'

const PRS = [
  { n: 259, branch: 'claude/loop-lowering', wt: '<worktrees>/loop-lowering', head: 'fa393c8',
    old: '<scratchpad>/bodies263/pr259.md',
    topic: 'loop lowerings (#172): bottom-tested count loops, element walks that never wrap, and a release-build try of an extra optimisation pass. It adds no new syntax: say so, and show instead what a loop now compiles to (a short before/after WAT sketch is welcome).',
    conflicts: 'It conflicts with #268 (nested functions) in packages/compiler/codegen.ts and docs/encantis.md, and with #271 (enums) in packages/compiler/tests/golden/wasm-sha256.json only. Whichever is merged after another needs a merge of it first.' },
  { n: 268, branch: 'claude/nested-functions', wt: '<worktrees>/nested-functions', head: '769df29',
    old: '<scratchpad>/bodies263/pr268.md',
    topic: 'non-escaping nested functions, option 1 of #168: a function declared inside a function (or a test) that can read and write the variables it can see, and can only be called, never used as a value.',
    conflicts: 'It conflicts with #271 (enums) in the checker, codegen, the grammar, the editor queries and the reference, and with #259 (loop lowerings) in packages/compiler/codegen.ts and docs/encantis.md. Whichever is merged after another needs a merge of it first.' },
  { n: 271, branch: 'claude/enums', wt: '<worktrees>/enums', head: 'e0f6625',
    old: '<scratchpad>/bodies263/pr271.md',
    topic: "enums, stage 1 of #169, following the reference's section 2.9 design: enum declarations with payload variants, how an enum value is held in registers and laid out in memory, match and if let over enums, and editor support.",
    conflicts: 'It conflicts with #268 (nested functions) in the checker, codegen, the grammar, the editor queries and the reference, and with #259 (loop lowerings) in packages/compiler/tests/golden/wasm-sha256.json only. Whichever is merged after another needs a merge of it first.' },
]

const STYLE = `
What the owner asked for, in their words: "rewrite the pr descriptions to be concise and explain the proposed new syntax and a high level explanation of the code change. Don't include pages of logs of changes."

Shape of the description (GitHub markdown):
1. One short opening paragraph: what the PR adds and why, with the issue it implements.
2. "## New syntax" (for #259: "## What changes", since it has no new syntax): each new form in a small code block with one or two sentences on what it means. Cover the rules a user needs to write correct code (what is allowed, what is refused), not every corner case. Every example must be real Encantis that you have run through the branch's compiler (see below).
3. "## How it works": a high-level account of the code change, a few bullets per area (parser and grammar, checker, codegen, editor/LSP, reference docs), at the level of "the checker does X so that Y", "codegen lowers Z to a wasm function named ... and passes ... as extra parameters". Name the main files and, where it helps a code reviewer, the main functions. No internal helper trivia.
4. "## Open questions" (only if there are real ones): at most 5 one-line bullets, only the ones that would change the syntax or the semantics. Then one sentence: "The earlier, longer description (every decision, the review history and the test numbers) is in this description's edit history."
5. "## Testing": two to four lines at most: CI is green at the head commit (give the short sha), and what kinds of tests were added (unit tests, spec examples in docs/encantis.md, golden hashes). No pass counts per round, no probe counts, no sweeps.
6. A "Merging" line with the conflict note given below.
7. The closing-keyword line(s), exactly as GitHub needs them to auto-close: keep every "Fixes #N" / "Part of #N" the current description has (find them in it), unless the issue is already closed (check with \`gh api repos/creationix/encantis/issues/N --jq .state\`).
8. Then a blank line and this footer, exactly:
${FOOTER}

Length: aim for 3,000 to 5,000 characters; never more than 6,500.

Do not include: review rounds, lists of fixes per round, probe/sweep/fuzz counts, local paths (home, temporary or shared-memory folders), lock files, workflow or agent words (lens, round, fixer, reviewer, sweep), byte-by-byte size tables, commit-by-commit logs. Do not write the board-builder project's name anywhere (say "a board-builder port" if it must come up). No model names or identifiers.

Writing: plain, direct English; short sentences; explain each term the first time; prefer an example to a paragraph. Write for the repository owner, who designed the language and will review the code.
`

const HOW_TO_RUN = (p) => `
Facts you can rely on, and how to check things:
- The PR is creationix/encantis #${p.n}, branch ${p.branch}, head ${p.head}. Its checkout is ${p.wt} (already at the head). Do NOT modify, commit in, or push from that checkout; only read it and run its CLI.
- main is origin/main (1746a5f); the PR's own change is \`git -C ${p.wt} diff origin/main...HEAD\` (use --stat first; read the source and docs/encantis.md sections it changes).
- The current long description is in ${p.old}. Mine it for the syntax, the rules, the decisions for the owner and the Fixes lines, but do not copy its logs.
- Run an example: put it in a file under ${SP}/${p.n}/ex/ and run \`bun ${p.wt}/packages/cli/src/cli.ts check FILE\` (or \`test FILE\` for a file with test blocks, or \`compile FILE\` to see WAT). The disk is nearly full: keep files small and delete any WAT dumps you make.
- Use gh only for reads (gh api ...). Do not change anything on GitHub.
`

const WRITE_SCHEMA = {
  type: 'object',
  properties: {
    path: { type: 'string' },
    chars: { type: 'number' },
    examples: { type: 'array', items: { type: 'object', properties: { file: { type: 'string' }, command: { type: 'string' }, result: { type: 'string' } }, required: ['file', 'command', 'result'] } },
    notes: { type: 'string' },
  },
  required: ['path', 'chars', 'examples'],
}

const REVIEW_SCHEMA = {
  type: 'object',
  properties: {
    problems: { type: 'array', items: { type: 'object', properties: {
      severity: { type: 'string', enum: ['wrong', 'missing', 'too-long', 'unclear', 'rule'] },
      where: { type: 'string' }, what: { type: 'string' }, evidence: { type: 'string' }, fix: { type: 'string' } },
      required: ['severity', 'where', 'what', 'fix'] } },
    checked: { type: 'array', items: { type: 'string' } },
  },
  required: ['problems', 'checked'],
}

const FIX_SCHEMA = {
  type: 'object',
  properties: { path: { type: 'string' }, chars: { type: 'number' }, applied: { type: 'array', items: { type: 'string' } }, rejected: { type: 'array', items: { type: 'string' } } },
  required: ['path', 'chars', 'applied', 'rejected'],
}

const results = await pipeline(
  PRS,
  (p) => agent(`Write a new, concise description for pull request #${p.n} on creationix/encantis: ${p.topic}

${STYLE}
Merging line to use (you may shorten it): ${p.conflicts}
${HOW_TO_RUN(p)}
Write the description to ${SP}/${p.n}/body.md (create the directory). Check each claim about the code against the diff, and run every code example through the branch's CLI: an example shown as valid must check clean (and pass, if it has tests); one shown as refused must give the error you quote. Return the path, its character count, and the examples you ran with their results.`,
    { label: `write:#${p.n}`, phase: 'Write', schema: WRITE_SCHEMA }),
  (w, p) => agent(`Review a draft pull request description adversarially. Assume it is wrong until you have checked it.

The draft is ${w.path}, for creationix/encantis #${p.n} (${p.topic})
${STYLE}
${HOW_TO_RUN(p)}
Check, and report each problem with evidence:
- wrong: any claim about the syntax, the rules or the code that the branch does not bear out. Run every example yourself with the branch's CLI, and try one or two near variants of each rule the draft states (for instance, the refused form it names). Read the diff for each "How it works" bullet.
- missing: something the owner needs to review this PR that the draft leaves out: a new syntax form or keyword the grammar adds (compare the diff of packages/compiler/encantis-grammar.ohm), a user-visible rule, an important limitation, a "Fixes #N" or "Part of #N" line the current description has for an issue that is still open, the merge conflicts.
- too-long / rule: anything over the limits or against the do-not-include list, and the exact footer.
- unclear: a sentence the owner would have to read twice, or a term used before it is explained.
Do not edit the draft. List what you checked.`,
    { label: `review:#${p.n}`, phase: 'Review', schema: REVIEW_SCHEMA }).then(r => ({ w, r })),
  ({ w, r }, p) => agent(`Apply a review to a draft pull request description, then leave the final version in place.

The draft is ${w.path}, for creationix/encantis #${p.n} (${p.topic})
${STYLE}
${HOW_TO_RUN(p)}
The review's problems (JSON):
${JSON.stringify(r.problems, null, 1)}

For each problem: check it yourself (run the example, read the diff). Fix it in the draft if it is right; reject it, with the reason, if it is not. Keep the description within the limits: when you add something, cut something less important. Re-run every example still in the draft once more at the end. Write the final version back to ${w.path}. Do not change anything on GitHub.`,
    { label: `fix:#${p.n}`, phase: 'Fix', schema: FIX_SCHEMA }).then(f => ({ n: p.n, write: w, review: r, fix: f })),
)
return results