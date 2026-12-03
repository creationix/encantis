// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'encantis-spec-continue',
  description: 'Continue the spec-complete run after a restart: finish exam round 3 fixes, a fourth cold-reader exam round, final critics, fixes and verification',
  phases: [
    { title: 'Exam', detail: 'cold readers with only the file predict probe results; graders run them; fixer' },
    { title: 'Final', detail: 'idiom and completeness critics, final fixes, independent verification' },
    { title: 'Bugs', detail: 'file every bug found as a GitHub issue (backlog when issues are disabled)' },
  ],
}

const ENC = '<encantis>'
const WT = '<worktrees>/spec'
const SCR = '<worktrees>/spec-scratch'
const LOCK = '<worktrees>/stack-scratch/mergeup/bigjob.lock'
const BASE = '06b0c85'
const BRANCH = 'claude/spec-complete'
const CLI = `bun ${WT}/packages/cli/src/cli.ts`
const TRAILER = '<co-author line>\n<session line>'

const restarts = file => `
RESTARTS. This machine is restarted without warning every few hours. That kills you; files on disk survive. Keep the progress file ${file} current (what is done with commit ids and evidence, what you are in the middle of, what is left, what you learned) and commit each finished step. If ${file} exists when you start, a predecessor was killed: read it and continue from it (check its claims cheaply; do not redo the work).
SAFETY: 4 CPUs, 16 GB, no swap; other agents run at the same time as you. Wrap every large job (\`bun run ci\`) in \`flock ${LOCK} <command>\`. \`bun test spec\` is small and needs no lock. Run anything that might not terminate under \`timeout\`, and cap probe processes with \`ulimit -v 6000000\`.
`

const CONTEXT = `
Encantis is a language that compiles to WebAssembly (TypeScript compiler run with bun; GitHub creationix/encantis). The branch ${BRANCH} (worktree ${WT}, created from main at ${BASE}) exists to make docs/encantis.md — the language reference — complete and correct. The owner's goal, in their words: "Make sure the language spec in encantis.md is fully up to date … I need a fresh agent to be able to understand the whole language semantics by reading that file alone", and "make sure the examples are correct code and as idiomatic as possible to show off correct usage of encantis features".
Main at ${BASE} holds everything merged so far: generics (comptime type parameters, generic types, method calls, cross-module generics, comptime function and value parameters), three compiler fix rounds, the owner's language decisions, size limits anchored to the WebAssembly JS-API limits, host references (\`type Canvas = host\` is an externref; a plain host type is never null; \`?Canvas\` is the optional form, written 0 for none and tested with == 0; host references never live in memory; null checks at the boundaries), the 0.3.0 release.
Where to look: compiler sources packages/compiler/ (encantis-grammar.ohm = the parser grammar; encantis-actions.ts = AST building; checker.ts, types.ts, instances.ts = checking; codegen.ts = WAT; data-pack.ts = data layout; type-lib.ts), tests (packages/compiler/*.test.ts, spec/*.md — executable spec cases, see spec/README.md for the format and for how docs/encantis.md regions are tested), examples/ (every program there is built and its tests run by CI), lib/*.ents and lib/README.md (the library), docs/grammar.md (EBNF), docs/memory.md, docs/agent-guide.md, CLAUDE.md. Owner decisions and their reasons: <worktrees>/fix2-scratch/ITEMS.md (sections titled "Owner decisions" and later entries). Known open compiler bugs (do not document their behaviour as the rule): (01 \`&\` of a pointer value, 02 a param named like a def, 03 lib/stack alloc wraps, 04 two memory declarations, 05 hover, 06 fmt of \`[]?[]u8\`, 07 \`elif let\` binds nothing). A design for function values (indirect calls) under discussion, not implemented: <worktrees>/design/indirect-calls/DESIGN.md — the reference must describe what the compiler does today and mark anything unimplemented as such.
Owner policy: before 1.0 breaking changes are fine; "Encantis should have little magic in the wasm translation".
A design review written by another session against this main lists simplification PROPOSALS the owner has not decided on, plus factual observations about current behaviour: ${SCR}/design-review-simplification.md. Never write its proposals into the reference as the language. Do use its factual observations: re-check each one in your area with the CLI, and where the reference disagrees with what the compiler does, fix the reference (or report a compiler bug / owner question by the rules below).
BUGS. Report every compiler, library or tool bug you find in your result's compilerBugs (minimal repro that runs on main, expected, actual). They are filed as GitHub issues for you by a separate step (backlog ${SCR}/BUGS.md) — do not file issues yourself, and do not report a bug already in that backlog.
Running code: \`${CLI} check|compile|wasm|test|ast <file.ents>\` (test runs a file's inline \`test\` blocks). Never edit compiler sources, tests, spec/*.md, examples/ or lib/ in this task: only docs/encantis.md (and docs/grammar.md where a task says so). Do not touch other worktrees under <worktrees>/ or the board-builder port's checkouts except reading.

WRITING RULES for docs/encantis.md:
- Describe the language as it is: present tense, plain and exact. No history or changelog voice ("now", "no longer", "used to", "was changed", "new in", "as of"), no PR or issue numbers, no mention of agents, sessions, ports or other projects, no model names.
- Self-contained: anything a reader needs to understand semantics or write correct programs is in this file. A link elsewhere may add depth (grammar.md for the full EBNF, lib/ sources) but must not be needed.
- Each rule is stated, then shown. State what is accepted, what is an error (with the error's gist), what traps at run time, evaluation order, defaults, scoping, overflow, and how it maps to WebAssembly where the language promises a mapping.
- Implementation status must be unmistakable: anything designed but not implemented is labelled as such where it appears ("Not implemented: …"), and its examples are not presented as working code.
- EXAMPLES: every example is correct code and idiomatic — the way an experienced Encantis programmer would write it, showing the feature in its best use (learn the idioms from the reference's own guidance, examples/ and lib/: e.g. \`when\` guards, \`for\` loops over ranges and slices, slices with .len, const pointers unless writing, defs for constants, method-call syntax where it reads well, inference where it is clearer, \`test\` blocks with \`assert\` to show results). Keep each example small and focused on the rule it illustrates. Every example that the compiler can process sits inside a spec region (spec/README.md): \`<!-- spec:begin compile -->\` for whole modules (compiled, validated and their test blocks run — prefer this and show results with test blocks), \`<!-- spec:begin -->\` with a grammar rule after the fence (\`\`\`ents Expr, \`\`\`ents FuncDecl …) for fragments, and an \`\`\`errors block after an example that must be refused. Only design-only syntax the compiler cannot process may stay outside a region, labelled "Not implemented". \`bun test spec\` must pass.
- When the compiler and the reference disagree: if the compiler's behaviour is deliberate (a test pins it, a commit message or ITEMS.md explains it, it matches neighbouring rules) the reference follows the compiler. If it is accidental (crash, invalid wasm, wrong value, contradicts an owner decision or the rest of the language), it is a compiler bug: the reference keeps the intended rule, its examples avoid the bug, and you report the bug with a minimal repro. If you cannot tell, report an owner question with your recommendation and describe the current behaviour plainly.
Commit messages say what changed and why, and end with exactly:

${TRAILER}
`

const AREAS = [
  { key: 'whole', sections: 'the title and introduction before "## 1. Lexical Structure"; "## 12. Examples"; "## 13. Future Additions"; and any NEW chapter for a topic that has no home in another chapter (likely candidates: test blocks, assert and other testing features if no section covers them; the standard library under lib/ — what each module provides and how to import it; an implementation-status overview near the top saying which features are implemented and which are design only). Put new chapters just before the Examples chapter; do not renumber existing chapters (the integrator renumbers). Also bring docs/grammar.md in line with packages/compiler/encantis-grammar.ohm where they disagree (grammar.md is the syntax reference; only fix clear discrepancies).' },
  { key: 'lex', sections: '"## 1. Lexical Structure" (1.1 Comments through 1.5 Literals: numbers, strings, templates, codepoint literals, every literal form the parser accepts and what type each takes)' },
  { key: 'values', sections: 'the "## 2. Type System" heading and "### 2.1 Unified Value Model" through "### 2.8 Struct Types"' },
  { key: 'types', sections: '"### 2.9 Enum Types (Algebraic Data Types)" through "### 2.13 Host References" (enums are design only; conversions; type names; limits; host references)' },
  { key: 'decls', sections: '"## 3. Declarations" (3.1 def, 3.2 data, 3.3 variables and globals, 3.4 functions — including function types/references and whatever the compiler does with them today — and 3.5 inline functions)' },
  { key: 'exprs', sections: '"## 4. Expressions & Operators" (4.1 through 4.9: operators, precedence, assignment, pointer operations, bounds-checked indexing, ranges and slicing, method-call syntax)' },
  { key: 'control', sections: '"## 5. Statements & Control Flow" and "## 6. Pattern Matching" (conditionals, loops, break/continue, return, defer, when guards, match, patterns, if-let, destructuring)' },
  { key: 'modgen', sections: '"## 7. Modules" (imports, exports, memory declarations) and "## 8. Generics" from its introduction through "### 8.5 Generic Types"' },
  { key: 'comptime', sections: '"### 8.6 Comptime Function Parameters" through "### 8.10 How This Is Compile-Time Evaluation"' },
  { key: 'memory', sections: '"## 9. Memory Model", "## 10. Builtin Functions" (every builtin the compiler knows, with its signature and semantics) and "## 11. WebAssembly Reference"' },
]
const KEYS = AREAS.map(a => a.key)
const AREA_LIST = AREAS.map(a => `- ${a.key}: ${a.sections}`).join('\n')

const BUG = { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, expected: { type: 'string' }, actual: { type: 'string' } }, required: ['title', 'repro', 'expected', 'actual'] }
const FINDINGS = {
  type: 'object',
  properties: {
    findings: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          id: { type: 'string' },
          kind: { type: 'string', enum: ['missing', 'wrong', 'stale-status', 'example-broken', 'example-unidiomatic', 'unclear', 'grammar-md'] },
          topic: { type: 'string' },
          homeArea: { type: 'string', enum: KEYS },
          homeSection: { type: 'string' },
          evidence: { type: 'string', description: 'probe source and actual output, or file:line in compiler/tests/docs' },
          proposal: { type: 'string' },
        },
        required: ['id', 'kind', 'topic', 'homeArea', 'evidence', 'proposal'],
      },
    },
    compilerBugs: { type: 'array', items: BUG },
    notes: { type: 'string' },
  },
  required: ['findings'],
}

const QUESTION = { type: 'object', properties: { question: { type: 'string' }, recommendation: { type: 'string' }, currentBehaviour: { type: 'string' } }, required: ['question', 'recommendation', 'currentBehaviour'] }

const AREA_RESULT = {
  type: 'object',
  properties: {
    key: { type: 'string' },
    branch: { type: 'string' },
    worktree: { type: 'string' },
    head: { type: 'string' },
    summary: { type: 'string', description: 'what changed in the sections, in a few sentences' },
    changes: { type: 'array', items: { type: 'string' } },
    examplesInRegions: { type: 'number' },
    examplesOutsideRegions: { type: 'array', items: { type: 'string' }, description: 'each example left outside a region and why' },
    inventoryFindingsHandled: { type: 'array', items: { type: 'string' }, description: 'finding id: done / rejected (why)' },
    compilerBugs: { type: 'array', items: BUG },
    ownerQuestions: { type: 'array', items: QUESTION },
    handoffs: { type: 'array', items: { type: 'object', properties: { toSection: { type: 'string' }, text: { type: 'string' } }, required: ['toSection', 'text'] } },
    specTestsPass: { type: 'boolean' },
  },
  required: ['key', 'branch', 'worktree', 'head', 'summary', 'changes', 'examplesInRegions', 'compilerBugs', 'ownerQuestions', 'handoffs', 'specTestsPass'],
}

const INTEGRATE_RESULT = {
  type: 'object',
  properties: {
    head: { type: 'string' },
    pushed: { type: 'boolean' },
    merged: { type: 'array', items: { type: 'string' } },
    conflictsResolved: { type: 'array', items: { type: 'string' } },
    handoffsApplied: { type: 'array', items: { type: 'string' } },
    contradictionsFixed: { type: 'array', items: { type: 'string' } },
    ciClean: { type: 'boolean' },
    ciOutput: { type: 'string' },
    examSnapshot: { type: 'string' },
    notes: { type: 'string' },
  },
  required: ['head', 'pushed', 'merged', 'ciClean', 'examSnapshot'],
}

const READER_RESULT = {
  type: 'object',
  properties: {
    probes: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          id: { type: 'string' },
          file: { type: 'string' },
          topic: { type: 'string' },
          prediction: { type: 'string', description: 'checks or not (with the error gist); for test blocks, which pass; any wasm-level claim' },
          docBasis: { type: 'string', description: 'the sections/sentences the prediction rests on' },
          confidence: { type: 'string', enum: ['sure', 'likely', 'guess'] },
        },
        required: ['id', 'file', 'topic', 'prediction', 'docBasis', 'confidence'],
      },
    },
    unanswered: { type: 'array', items: { type: 'object', properties: { question: { type: 'string' }, sectionsRead: { type: 'string' } }, required: ['question', 'sectionsRead'] } },
    confusing: { type: 'array', items: { type: 'object', properties: { section: { type: 'string' }, why: { type: 'string' } }, required: ['section', 'why'] } },
  },
  required: ['probes', 'unanswered', 'confusing'],
}

const GRADE_RESULT = {
  type: 'object',
  properties: {
    probesRun: { type: 'number' },
    matched: { type: 'number' },
    issues: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          kind: { type: 'string', enum: ['doc-wrong', 'doc-missing', 'doc-unclear', 'example-broken', 'example-unidiomatic'] },
          severity: { type: 'string', enum: ['major', 'minor'], description: 'major: the reader would write wrong code or misunderstand a rule; minor: wording, an extra example' },
          section: { type: 'string' },
          problem: { type: 'string' },
          evidence: { type: 'string' },
          proposedText: { type: 'string' },
        },
        required: ['kind', 'severity', 'section', 'problem', 'evidence', 'proposedText'],
      },
    },
    readerErrors: { type: 'array', items: { type: 'string' }, description: 'mismatches where the reference was clear and the reader misread it' },
    compilerBugs: { type: 'array', items: BUG },
    ownerQuestions: { type: 'array', items: QUESTION },
  },
  required: ['probesRun', 'matched', 'issues', 'readerErrors', 'compilerBugs', 'ownerQuestions'],
}

const FIX_RESULT = {
  type: 'object',
  properties: {
    head: { type: 'string' },
    pushed: { type: 'boolean' },
    majorFixed: { type: 'number' },
    minorFixed: { type: 'number' },
    rejected: { type: 'array', items: { type: 'string' } },
    ciClean: { type: 'boolean' },
    nextSnapshot: { type: 'string' },
    summary: { type: 'string' },
  },
  required: ['head', 'pushed', 'majorFixed', 'minorFixed', 'ciClean', 'summary'],
}

const CRITIC_RESULT = {
  type: 'object',
  properties: {
    issues: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          kind: { type: 'string' },
          severity: { type: 'string', enum: ['major', 'minor'] },
          section: { type: 'string' },
          problem: { type: 'string' },
          evidence: { type: 'string' },
          proposedText: { type: 'string' },
        },
        required: ['kind', 'severity', 'section', 'problem', 'evidence', 'proposedText'],
      },
    },
    compilerBugs: { type: 'array', items: BUG },
    ownerQuestions: { type: 'array', items: QUESTION },
    examplesDirNotes: { type: 'array', items: { type: 'string' } },
  },
  required: ['issues', 'compilerBugs', 'ownerQuestions'],
}

const VERIFY_RESULT = {
  type: 'object',
  properties: {
    verdict: { type: 'string', enum: ['ready', 'ready-with-notes', 'not-ready'] },
    head: { type: 'string' },
    checks: { type: 'array', items: { type: 'object', properties: { check: { type: 'string' }, result: { type: 'string' } }, required: ['check', 'result'] } },
    fixesMade: { type: 'array', items: { type: 'string' } },
    prBody: { type: 'string' },
  },
  required: ['verdict', 'head', 'checks', 'prBody'],
}

const FILE_RESULT = {
  type: 'object',
  properties: {
    issuesEnabled: { type: 'boolean' },
    appended: { type: 'array', items: { type: 'string' } },
    rejected: { type: 'array', items: { type: 'string' }, description: 'report title: why it was not added (does not reproduce, not a bug, duplicate of …)' },
    filed: { type: 'array', items: { type: 'object', properties: { number: { type: 'number' }, title: { type: 'string' } }, required: ['number', 'title'] } },
    pending: { type: 'number' },
  },
  required: ['issuesEnabled', 'appended', 'rejected', 'filed', 'pending'],
}
let fileChain = Promise.resolve()
const filings = []
let fileSeq = 0
function fileBugs(bugs, source) {
  if (!bugs || !bugs.length) return null
  const n = ++fileSeq
  const p = fileChain.then(() => agent(`${CONTEXT}
YOUR TASK: FILE BUGS (step ${n}, from ${source}). The backlog is ${SCR}/BUGS.md; read its header for the format and filing rules. New reports:
${JSON.stringify(bugs, null, 1)}

1. For each new report: re-run its repro with the compiler in ${WT} (the compiler there is main's). Drop it if it does not reproduce, if the behaviour is what the reference or an owner decision (ITEMS.md) intends, or if it duplicates an entry of BUGS.md or an open issue — say which in rejected. Otherwise append it to BUGS.md as a \`## [pending] <title>\` draft in the backlog's format (minimal repro, Expected, Actual with the commit). Write it as an issue a maintainer can act on cold; never name other projects (say "a board-builder port").
2. Try to file every \`[pending]\` draft in BUGS.md (the backlog too, not only today's) as an issue on creationix/encantis: load mcp__github__list_issues and mcp__github__issue_write with ToolSearch; list open issues first to avoid duplicates; label \`bug\`; body as the header says, ending with the footer. On success change the draft's header to \`## [#<number>] <title>\`. If GitHub answers that issues are disabled (HTTP 410), stop filing for this step and leave the drafts pending (issuesEnabled false).
Edit nothing but ${SCR}/BUGS.md.`, { label: `file-bugs:${n}`, phase: 'Bugs', schema: FILE_RESULT }))
  fileChain = p.catch(() => null)
  filings.push(p.catch(() => null))
  return p
}


// ---------------- Exam (continued) ----------------
const READERS = [
  { key: 'types', focus: 'types and values: primitives and their ranges, numeric literals and their types, implicit and explicit conversions, pointers (const and mut, single, many, slices, arrays behind pointers), fixed arrays, tuples, structs, optionals, host references, type names and aliases, limits' },
  { key: 'code', focus: 'expressions and statements: operators and precedence, integer overflow and division, comparisons, assignment forms, indexing and bounds checks, ranges and slicing, if/elif/else as statement and value, loops, break/continue, return and when guards, defer, match, patterns, if-let, destructuring, def, data, globals, scoping and shadowing' },
  { key: 'abstraction', focus: 'functions and abstraction: function signatures, named and multiple results, inline functions, method-call syntax, generics (type parameters, requirements, generic types, instances), comptime function and value parameters, modules, imports and exports, memory declarations, builtins, test blocks' },
  { key: 'programs', focus: 'whole programs: write realistic, idiomatic programs that combine many features, each with test blocks asserting results. Choose programs that exercise different parts of the language than earlier rounds did' },
]
const PROGRAMS4 = 'round 4: a UTF-8 decoder over []u8 that yields codepoints and reports malformed input; a binary-heap priority queue generic over its element with a less-than requirement; a module exporting functions that take and return structs by value, with globals, data tables and tests'
const PREV_TOPICS = 'round 1: types, code, abstraction, programs (generic ring buffer, tokenizer with match, fixed-point math with a data table); round 2: the same focuses (arena allocator, geometry with methods, string utilities); round 3: code, abstraction, programs (bit set with comptime N, host references, generic sort)'
const examRounds = []
const examQuestions = []

phase('Exam')
const fix3 = await agent(`${CONTEXT}
YOUR TASK: FIX the reference after cold-reader exam round 3. Work in ${WT} on ${BRANCH} (pull first: \`git -C ${WT} pull --no-rebase origin ${BRANCH}\` if the remote is ahead). The graders' doc issues are in ${SCR}/exam-r3/ISSUES.json (deduplicate them; several readers may hit one gap). A predecessor was killed by a machine restart after verifying many of them: read ${SCR}/exam-r3/FIX-PROGRESS.md and its probes in ${SCR}/exam-r3/fix-probes/ first and build on them.

Verify each issue against the compiler before changing text (graders can be wrong). Fix each in the section where a reader would look for it, following the WRITING RULES: state the rule, show it with a small idiomatic example inside a spec region. Do not let the file grow by repetition: tighten where you add. Report compiler bugs you confirm in compilerBugs (the predecessor's notes list three). \`bun test spec\` passes; \`flock ${LOCK} bun run ci\` clean; commit; push (\`git -C ${WT} push origin ${BRANCH}\`, retry network failures). Then \`mkdir -p ${SCR}/exam-r4 && cp ${WT}/docs/encantis.md ${SCR}/exam-r4/encantis.md\` and return that path as nextSnapshot. Report how many major and minor issues you fixed and which you rejected (why).
${restarts(`${SCR}/exam-r3/FIX-PROGRESS.md`)}`, { label: 'exam3:fix', phase: 'Exam', schema: { ...FIX_RESULT, properties: { ...FIX_RESULT.properties, compilerBugs: { type: 'array', items: BUG } } } })
if (fix3) fileBugs(fix3.compilerBugs, 'exam round 3 fixes')
const snapshot = (fix3 && fix3.nextSnapshot) || `${SCR}/exam-r4/encantis.md`
examRounds.push({ round: 3, fix: fix3 && { major: fix3.majorFixed, minor: fix3.minorFixed } })

const r = 4
const graded = await pipeline(READERS,
  rd => agent(`You are a programmer who has never seen the language Encantis. Your only source is the language reference at ${snapshot}. STRICT RULES: read only that one file. Do not open, list or search anything else on this machine (no repository, no compiler, no tests, no examples, no other docs), do not run any compiler or tool on Encantis code, and do not search the web. Your job is to find out whether that file alone is enough to understand the language and write correct programs.

Read the whole file. Then, for your focus — ${rd.focus}${rd.key === 'programs' ? ` (${PROGRAMS4})` : ''} — write 12 to 20 probe programs into ${SCR}/exam-r${r}/${rd.key}/ (p01.ents, p02.ents, …). Mix programs you believe are correct (with \`test\` blocks whose asserts state the results you expect) and programs you believe the compiler must refuse (say the gist of the error you expect). Aim at the corners: the places where the rules interact, edge values, things the text implies without stating. Write idiomatic code as the reference teaches it. Earlier rounds already probed: ${PREV_TOPICS}. Go elsewhere.

For each probe give your prediction, the sentences it rests on and your confidence. Then list every question you could not answer from the file (unanswered) and every passage that confused you (confusing). Be honest: a guess is a guess.`, { label: `exam${r}:read:${rd.key}`, phase: 'Exam', schema: READER_RESULT }),
  (res, rd) => res && agent(`${CONTEXT}
YOUR TASK: GRADE a cold reader's predictions. A programmer who had only the reference file ${snapshot} (the docs/encantis.md of ${BRANCH} at this point) wrote probe programs under ${SCR}/exam-r${r}/${rd.key}/ with predictions:
${JSON.stringify(res, null, 1)}

Run each probe with the compiler in ${WT}: \`${CLI} check <file>\`, and for programs that check, \`${CLI} test <file>\` (and \`${CLI} wasm <file>\` where the prediction says something about the module). For every probe whose actual result differs from the prediction, decide why: the reference is wrong (doc-wrong), says nothing (doc-missing), is ambiguous or misleading (doc-unclear), the reader misread a clear text (readerErrors — quote the clear sentence), or the compiler is wrong (compilerBugs, by the rules in CONTEXT). Probes that match but rest on a guess may still reveal a doc-missing rule: report those too. Answer every unanswered question and confusing passage from the compiler and the source, and report the ones a newcomer needs as doc issues. Also judge the probes as code: where the reader wrote non-idiomatic code because the reference taught it that way, report example-unidiomatic against the section that taught it. For each issue give the exact text to add or change (proposedText) and the section. Do not edit docs/encantis.md.`, { label: `exam${r}:grade:${rd.key}`, phase: 'Exam', schema: GRADE_RESULT }))
const grades = graded.filter(Boolean)
const issues4 = grades.flatMap(g => g.issues)
fileBugs(grades.flatMap(g => g.compilerBugs), `exam round ${r}`)
examQuestions.push(...grades.flatMap(g => g.ownerQuestions))
const major4 = issues4.filter(i => i.severity === 'major').length
log(`Exam round ${r}: ${grades.reduce((s, g) => s + g.probesRun, 0)} probes, ${grades.reduce((s, g) => s + g.matched, 0)} matched; ${issues4.length} doc issues (${major4} major)`)
const fix4 = issues4.length ? await agent(`${CONTEXT}
YOUR TASK: FIX the reference after cold-reader exam round ${r}. Work in ${WT} on ${BRANCH} (pull first if the remote is ahead). The graders' doc issues (deduplicate them; several readers may hit one gap):
${JSON.stringify(issues4, null, 1)}

Verify each issue against the compiler before changing text (graders can be wrong). Fix each in the section where a reader would look for it, following the WRITING RULES: state the rule, show it with a small idiomatic example inside a spec region. Do not let the file grow by repetition: tighten where you add. \`bun test spec\` passes; \`flock ${LOCK} bun run ci\` clean; commit; push (\`git -C ${WT} push origin ${BRANCH}\`, retry network failures). Report how many major and minor issues you fixed and which you rejected (why).
${restarts(`${SCR}/exam-r${r}/FIX-PROGRESS.md`)}`, { label: `exam${r}:fix`, phase: 'Exam', schema: FIX_RESULT }) : null
examRounds.push({ round: r, probes: grades.reduce((s, g) => s + g.probesRun, 0), matched: grades.reduce((s, g) => s + g.matched, 0), issues: issues4.length, major: major4, fix: fix4 && { major: fix4.majorFixed, minor: fix4.minorFixed } })

// ---------------- Final ----------------
phase('Final')
const critics = await parallel([
  () => agent(`${CONTEXT}
YOUR TASK: IDIOM CRITIC. Read every example in docs/encantis.md of ${BRANCH} (${WT}; pull first). For each, judge: is it correct (it sits in a spec region and \`bun test spec\` passes — run it), is it idiomatic (would an experienced Encantis programmer write it this way? compare with how lib/ and examples/ write the same thing, and with the reference's own advice), does it show the feature in its best use, is it minimal for the rule it illustrates, and does it avoid teaching a habit the language discourages. Report each example that should change, with the replacement code (proposedText) — verify each replacement compiles and its tests pass before proposing it. Separately, note in examplesDirNotes the most non-idiomatic spots in examples/ (do not change them). Do not edit files.`, { label: 'final:idioms', phase: 'Final', schema: CRITIC_RESULT }),
  () => agent(`${CONTEXT}
YOUR TASK: COMPLETENESS CRITIC. Read docs/encantis.md of ${BRANCH} (${WT}; pull first) top to bottom as a newcomer would, then compare it against the compiler: every grammar rule (encantis-grammar.ohm), every checker/codegen error message, every builtin, every library module, every chapter's status labels. Ask: what can a programmer not learn from this file alone? Where is a rule stated without its error case, trap, evaluation order or wasm mapping? Is any implemented feature labelled design-only, or any design-only feature presented as working? Any history voice, stale cross-reference, broken anchor, duplicated or contradictory rule, or table of contents out of date? Probe to confirm each issue. Report issues with the exact proposed text. Do not edit files.`, { label: 'final:completeness', phase: 'Final', schema: CRITIC_RESULT }),
])
const crit = critics.filter(Boolean)
const critIssues = crit.flatMap(c => c.issues)
fileBugs(crit.flatMap(c => c.compilerBugs), 'the final critics')
const finalFix = critIssues.length ? await agent(`${CONTEXT}
YOUR TASK: FINAL FIXES. Work in ${WT} on ${BRANCH} (pull first). Apply the critics' issues after verifying each against the compiler (critics can be wrong):
${JSON.stringify(critIssues, null, 1)}

Follow the WRITING RULES. \`bun test spec\` passes; \`flock ${LOCK} bun run ci\` clean; commit; push (\`git -C ${WT} push origin ${BRANCH}\`, retry network failures). Report majorFixed/minorFixed and rejected issues.
${restarts(`${SCR}/final/FIX-PROGRESS.md`)}`, { label: 'final:fix', phase: 'Final', schema: FIX_RESULT }) : null

const filed = (await Promise.all(filings)).filter(Boolean)
log(`Bugs: ${filed.reduce((s, f) => s + f.appended.length, 0)} added to the backlog, ${filed.reduce((s, f) => s + f.filed.length, 0)} filed as issues, issues ${filed.length && filed[filed.length - 1].issuesEnabled ? 'enabled' : 'disabled'}`)
const allQuestions = [...examQuestions, ...crit.flatMap(c => c.ownerQuestions)]

const verify = await agent(`${CONTEXT}
YOUR TASK: VERIFY the finished branch independently and write the pull request text. Do not trust the earlier agents' reports.
1. \`git -C ${ENC} fetch origin\`; make a fresh worktree of origin/${BRANCH} at ${SCR}/verify (detached), \`bun install\`, \`flock ${LOCK} bun run ci\`. The pushed head must equal ${WT}'s head; ${BASE} must be an ancestor; only docs/encantis.md and docs/grammar.md (if at all) differ from ${BASE} (\`git diff --stat ${BASE}\`); every commit message ends with exactly the trailer in CONTEXT.
2. Count the \`\`\`ents blocks inside and outside spec regions; every one outside a region must be labelled not implemented and be design-only. Grep for history voice ("now ", "no longer", "used to", "was changed", "new in", "#[0-9]", "PR", "board-builder" (and the board-builder project's own name), model names) and fix real hits.
3. Spot-check 25 rules spread across the chapters: probe each with the CLI and confirm the text is right. Check the table of contents and every cross-reference/anchor resolves. Fix what is wrong (commit with the trailer, push to ${BRANCH}) and list your fixes.
4. Write the pull request body (markdown) for ${BRANCH} → main: what the reference now covers and how (one paragraph); what changed per chapter (short bullets); how it was checked (area audits against the compiler, the cold-reader exam rounds with numbers, critics, CI) — exam numbers: rounds 1-3 are in ${SCR}/EXAM-ROUNDS.json (round 3's fix: ${JSON.stringify(examRounds[0].fix)}), round 4: ${JSON.stringify(examRounds[1])}; compiler bugs: read ${SCR}/BUGS.md and list each entry by title — with its issue link (#number) where it was filed, otherwise say the drafts wait in a backlog because issues are disabled on the repository (one line each, no repro needed in the PR); owner questions (deduplicate; each with the recommendation; leave out any the reference now settles) from ${SCR}/QUESTIONS.json and: ${JSON.stringify(allQuestions)}. Do not mention agents, workflows, sessions, other projects or model names. End the body with exactly these lines:

<pr footer line>

<session link>
${restarts(`${SCR}/verify/PROGRESS.md`)}`, { label: 'final:verify', phase: 'Final', schema: VERIFY_RESULT })

return {
  exam: examRounds,
  critics: { issues: critIssues.length, examplesDirNotes: crit.flatMap(c => c.examplesDirNotes || []) },
  finalFix,
  filings: filed,
  questions: allQuestions,
  verify,
}
