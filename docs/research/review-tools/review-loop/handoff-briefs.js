// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'handoff-briefs',
  description: 'Write a standalone brief for a new agent: rewriting Encantis in Rust',
  phases: [
    { title: 'Write', detail: 'one writer per brief, facts checked in the repos' },
    { title: 'Review', detail: 'adversarial fact check and completeness check' },
    { title: 'Fix', detail: 'apply the review' },
  ],
}

const OUT = '<out>'
const COMMON = `
You are writing a brief that the repository owner will paste into a NEW agent session that has none of this conversation's context and may run on a different machine. So the brief must stand alone: say what to do and why, name files by repository-relative path, give commands that work from a fresh clone, and never rely on local paths such as home or temporary folders (say "a checkout of X" instead). Facts in it must be checked against the repositories, not taken on trust from this prompt.

Repositories available read-only on this machine (do NOT commit, push, or change files in them; do not change anything on GitHub):
- encantis (creationix/encantis): a checkout of main's tree (0fb5a9f, which equals origin/main 1746a5f) at <worktrees>/compiler-fixes. Open PRs: #259 (loop lowerings), #268 (nested functions), #271 (enums), checkouts at <worktrees>/loop-lowering, <worktrees>/nested-functions, <worktrees>/enums.
- Use gh only for reads (\`gh api repos/creationix/<repo>/...\`).

Style: plain, direct English for an expert reader; short sentences; headings and numbered steps; code blocks for commands. No filler, no history of how the facts were found beyond what the agent needs. No model names. Write it as instructions to the agent ("you").
`

const BRIEFS = [
  {
    key: 'rust',
    file: `${OUT}/encantis-rust-rewrite.md`,
    limit: 18000,
    prompt: `Write the brief: "Rewrite the Encantis compiler in Rust as a native program". The owner plans this once the language design is stable; the brief gives a new agent the hints and tips that the TypeScript implementation and a long stretch of review work have taught. Where a board-builder port matters, call it "a 37.6k-token board-builder port".

Research first, in the encantis checkout (main tree, <worktrees>/compiler-fixes), and check every number you quote:
- The pipeline and its parts: packages/compiler (encantis-grammar.ohm and its bundle, encantis-actions.ts, parser.ts, ast.ts, checker.ts, types.ts, instances.ts, codegen.ts, data-pack.ts, meta.ts, queries.ts, and others), packages/cli (the commands: compile, ast, check, test, wasm, and any others), packages/lsp, packages/extension (Node and WebWorker modes). Give line counts of the big files. Find how wasm is produced (WAT text, then wabt? which version?) and how --release optimises (binaryen; the release() function in packages/cli/src/wasm.ts on the #259 branch adds an rse try), and how tests run wasm (node?).
- The conformance material a rewrite can reuse as its oracle: docs/encantis.md (the reference; its spec blocks are run by \`bun test spec\`: find the runner and the block kinds, such as tested modules, error blocks with exact messages, same-wasm twins), docs/grammar.md, spec/*.md, examples/ and lib/ with the golden hashes (packages/compiler/tests/golden/wasm-sha256.json), scripts/size-budgets.json, and the unit tests. Note that sentences in the reference marked "(a known bug)" describe TS bugs that a rewrite should not copy: count them.
- Design points a rewrite must get right, found in the code and reference: register-flattened value types (structs, tuples, fixed arrays as several locals; the per-function limits on parameters, results and locals), const-by-default pointers, def vs data, comptime generics by substitution (instances; how the TS keeps per-instance tables, including the private source offsets per instance, INSTANCE_STRIDE, and why that is a hack a rewrite should replace with IDs), comptime integer arithmetic (BigInt), float constants (an f32 literal must be the f32 nearest its decimal text, not rounded through f64; -0; NaN), the RECOVERY type that keeps one error from causing more, the order and exact text of diagnostics (spec blocks compare them), test blocks and the test build, the module system (source and host imports; one file reached by two paths is two modules today, issue #279), the data section layout, and the nesting depth problem (wabt's parser recursion; PR #271's D41 limit). Read the TypeCheckResult interface to see what codegen and the editor need from the checker.
- The editor features the language server provides today (hover, per-instance hover, definition, references, rename across modules, document highlight, outline, semantic tokens, signature help, completion, diagnostics) and the VS Code extension's WebWorker mode: a native Rust compiler must also build to wasm32 for the browser extension, so keep file access and threads out of the core.
- Speed today: \`encantis check\` takes about 3.8 s on a 37.6k-token program (vs 0.15 to 0.2 s for MoonBit's moon); the owner chose not to optimise the TS checker. Measure one example yourself (for example \`bun packages/cli/src/cli.ts check examples/crypto/ed25519/ed25519.ents\` timed) and quote it.
- Open design questions to settle before (or while) rewriting: the "question for humans" issues (list with \`gh api -X GET search/issues -f q='repo:creationix/encantis is:issue is:open label:"question for humans"' --jq '.items[]|[.number,.title]|@tsv'\`; summarise by theme, do not list all of them), #167 (run-time function values), #169 stage 2 (generic Option(T), let ... else), #170 (memory that survives scopes, type imports and re-export), #171, #172's remaining parts, and D41 in PR #271's description. Also the open bug list (label bug) as a source of regression tests: summarise its themes and say how to use the repros.

Then write tips: a suggested crate layout (for example: syntax with a lossless tree for the LSP and formatter; name resolution; a query-based, incremental checker in the style of rust-analyzer/salsa; comptime evaluation and instantiation keyed by IDs; lowering to a wasm IR; binary encoding with wasm-encoder, validation with wasmparser, an optional WAT printer; optional binaryen for release; an embedded runtime such as wasmtime or wasmi for \`encantis test\`; an LSP crate; the core also built to wasm32 for the web extension). Make clear these are suggestions. A migration strategy: run the TS compiler as the oracle and compare diagnostics (message and position) and wasm bytes (or same-wasm behaviour) on examples/, lib/, every spec block and every issue repro; port the spec runner first; keep the CLI's commands and output format; retire TS only at parity. Pitfalls: things that took many review rounds in TS (find a few concrete ones in the code or the closed issues, such as clash messages that name the first declaration, test-name WAT names, instance naming, error recovery after refused values, rename across modules). Performance targets for check and for LSP latency.`,
  },
]

const W_SCHEMA = { type: 'object', properties: { path: { type: 'string' }, chars: { type: 'number' }, verified: { type: 'array', items: { type: 'string' } }, uncertain: { type: 'array', items: { type: 'string' } } }, required: ['path', 'chars', 'verified'] }
const R_SCHEMA = { type: 'object', properties: { problems: { type: 'array', items: { type: 'object', properties: { severity: { type: 'string', enum: ['wrong', 'missing', 'unclear', 'too-long', 'not-standalone'] }, where: { type: 'string' }, what: { type: 'string' }, evidence: { type: 'string' }, fix: { type: 'string' } }, required: ['severity', 'where', 'what', 'fix'] } }, checked: { type: 'array', items: { type: 'string' } } }, required: ['problems', 'checked'] }
const F_SCHEMA = { type: 'object', properties: { path: { type: 'string' }, chars: { type: 'number' }, applied: { type: 'array', items: { type: 'string' } }, rejected: { type: 'array', items: { type: 'string' } } }, required: ['path', 'chars', 'applied', 'rejected'] }

return await pipeline(
  BRIEFS,
  (b) => agent(`${COMMON}\n${b.prompt}\n\nKeep it under ${b.limit} characters. Write it to ${b.file} (create ${OUT} if needed). Return the path, its length, what you verified, and anything you could not verify.`,
    { label: `write:${b.key}`, phase: 'Write', schema: W_SCHEMA }),
  (w, b) => agent(`${COMMON}\nReview a brief adversarially before it is handed to a new agent. Assume it is wrong until checked. The brief is ${w.path}. Its writer's task was:\n---\n${b.prompt}\n---\nReport, with evidence:\n- wrong: any fact, path, command, number or export name the repositories do not bear out (check each one; run the commands that are safe and read-only, such as git show, ls-tree, node listing wasm exports, timing a check).\n- missing: anything the new agent needs to do the job that the brief leaves out, or a decision it would have to make blind.\n- not-standalone: anything that only works on this machine or relies on context the new agent lacks.\n- unclear / too-long (limit ${b.limit} characters).\nDo not edit the brief.`,
    { label: `review:${b.key}`, phase: 'Review', schema: R_SCHEMA }).then(r => ({ w, r })),
  ({ w, r }, b) => agent(`${COMMON}\nApply a review to the brief ${w.path}. Its task was:\n---\n${b.prompt}\n---\nThe review's problems (JSON):\n${JSON.stringify(r.problems, null, 1)}\n\nCheck each problem yourself; fix it if right, reject it with the reason if not. Stay under ${b.limit} characters: when you add, cut something less important. Write the final version back to ${w.path}.`,
    { label: `fix:${b.key}`, phase: 'Fix', schema: F_SCHEMA }).then(f => ({ key: b.key, write: w, review: r, fix: f })),
)