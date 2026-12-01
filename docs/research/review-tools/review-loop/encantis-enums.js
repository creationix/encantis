// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'encantis-enums',
  description: 'Design, critique, implement and adversarially review enums per reference 2.9 (#169, owner decision: option 2), stacked on the compiler fixes',
  phases: [
    { title: 'Design', detail: 'a written design from reference 2.9: declarations, values, both representations, match, if let' },
    { title: 'Critique', detail: 'two critics: soundness and representation; simplicity and fit' },
    { title: 'Revise', detail: 'revise the design from the critiques' },
    { title: 'Implement', detail: 'grammar, checker, codegen, editor features, reference, tests' },
    { title: 'Review', detail: 'two adversarial reviewers: semantics by probes, and regressions / reference' },
    { title: 'Fix', detail: 'fix findings, final CI, PR body' },
  ],
}

const COMMON = `
Context (read carefully; you have no other context):
- Repository creationix/encantis, a language that compiles to WebAssembly (TypeScript compiler, bun workspace with packages compiler, cli, lsp and extension; read CLAUDE.md, docs/encantis.md and docs/grammar.md). The main checkout is <encantis>: do NOT change its branch or files. Work in git worktrees under <worktrees>/:
  git -C <encantis> fetch origin
  git -C <encantis> worktree add -b claude/enums <worktrees>/enums origin/claude/compiler-fixes   (the implementer; others use detached worktrees of origin/claude/enums or origin/claude/compiler-fixes; reuse a worktree that exists, continuing from PROGRESS.md)
  then \`bun install\` inside it. Scratch in <worktrees>/enums-scratch/<role>/ with a PROGRESS.md for resuming after a machine restart.
- The base is claude/compiler-fixes (PR #263, not merged yet): main plus fixes for #37, #38, #40, #43 (elif let now binds), #257, #61, #255, #39. If origin/main or origin/claude/compiler-fixes moves while you work, merge it in (merge commits only).
- docs/encantis.md is the source of truth; spec examples (<!-- spec:begin ... --> ... <!-- spec:end -->) run with \`bun test spec\`. docs/grammar.md follows packages/compiler/encantis-grammar.ohm rule for rule; after editing the .ohm run scripts/bundle-grammar.ts. packages/compiler/golden.test.ts pins every example's wasm (update with \`UPDATE_GOLDEN=1 bun test golden --timeout 300000\` only when a change is meant): examples must compile to the same bytes.
- Heavy runs share a 4-CPU machine with other agents: wrap every full \`bun run ci\` and full \`bun test\` in \`flock <worktrees>/locks/bigjob.lock\`.
- Commits end with exactly:
  <co-author line>
  <session line>
  No AI model names anywhere else. Never write the board-builder project's name; call it "a board-builder port".
- Push only claude/enums (retry 4 times on network errors). Never push main, never rebase or force-push, merge commits only. Do not open pull requests and do not create or comment on GitHub issues: report in your result.
- Another workflow is building non-escaping nested functions on claude/nested-functions at the same time: do not do that work.

The owner's decision (issue #169, option 2): ENUMS AS REFERENCE 2.9 DESIGNS THEM. Read reference 2.9 "Enum Types (Algebraic Data Types)", 6.x "Pattern Matching on Enums", 6.4 "If-Let Bindings" and 5.4 "match" first. In short:
- \`enum Name { Variant, Variant(fields), ... }\` at module level; a payload is a field list as a struct's, positional or named (\`Rgb(r: u8, g: u8, b: u8)\` or \`Rgb(u8, u8, u8)\`). Recursion only through a pointer or slice.
- In registers (the "stack representation"): an i32 tag plus payload slots; for each position across all variants, the smallest wasm type that holds every type at that position. A slot that holds both an integer and a float is an i64, with i64.reinterpret_f64 / f64.reinterpret_i64, i64.extend_i32_u and i32.wrap_i64. Multi-part payload values (slices, structs) take several positions, as the Json example shows.
- In memory: byte-packed with no alignment (as everything in memory is, 9.6): the tag is the smallest unsigned integer that counts the variants (u8 up to 256 variants, u16 up to 65536, else u32), then the payload left-aligned, padded at the end to the largest variant's size.
- A match on an enum is exhaustive: every variant handled, or a \`_\` arm. Variant patterns in match and in if let / elif let take a value apart (\`Rgb(r, g, b) => ...\`, \`if let Rgb(r, g, b) = color { ... } elif let Hsl(h, s, l) = color { ... }\`).
- This first build covers: enum declarations and their checks, enum types wherever a type goes (parameters, results, locals, globals, fields, arrays, pointers, slices, data), constructors for unit and payload variants, both representations (registers and memory, loads and stores through pointers, data literals), match with variant patterns and exhaustiveness, if let / elif let with variant patterns, and the editor features (hover, definition, references, rename of enums and variants, in packages/lsp and packages/compiler/queries.ts / meta.ts). A generic Option(T), generic enums and \`let ... else\` come later: design so they can be added, but do not build them.
- Today an enum declaration is parsed and ignored, and variant patterns are accepted on numbers and structs and never match (#51): fix #51 as part of this (a variant pattern on a non-enum is an error). Owner question #198 (refuse enum declarations until implemented) becomes moot.
- Owner policy: "Encantis should have little magic in the wasm translation". The compiler will be rewritten in Rust once the design is stable, so the reference must state every rule exactly, pinned by spec examples (the conformance suite). No work on checker speed. Where reference 2.9 leaves a choice open (how variants are named and whether they can clash between enums, equality on enums, enums across the host boundary in exports and imports, enums in data literals, sizeof, the default value of an enum variable, casts), choose the simplest sound rule and list it in decisionsForOwner.
`

const DESIGN_RESULT = {
  type: 'object',
  properties: {
    path: { type: 'string' },
    summary: { type: 'string' },
    decisionsForOwner: { type: 'array', items: { type: 'string' } },
    risks: { type: 'array', items: { type: 'string' } },
  },
  required: ['path', 'summary', 'decisionsForOwner', 'risks'],
}
const CRITIQUE_RESULT = {
  type: 'object',
  properties: {
    verdict: { type: 'string', enum: ['sound', 'needs-changes'] },
    problems: { type: 'array', items: { type: 'object', properties: { severity: { type: 'string', enum: ['blocker', 'major', 'minor'] }, what: { type: 'string' }, example: { type: 'string' }, suggestion: { type: 'string' } }, required: ['severity', 'what', 'example', 'suggestion'] } },
  },
  required: ['verdict', 'problems'],
}
const IMPL_RESULT = {
  type: 'object',
  properties: {
    branch: { type: 'string' }, head: { type: 'string' }, pushed: { type: 'boolean' },
    done: { type: 'array', items: { type: 'string' } },
    notDone: { type: 'array', items: { type: 'string' } },
    tests: { type: 'array', items: { type: 'string' } },
    referenceEdits: { type: 'string' },
    wasm: { type: 'string', description: 'what enums compile to, measured, and golden hash status' },
    ci: { type: 'string' },
    bugsFound: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, knownAs: { type: 'string' } }, required: ['title', 'repro', 'knownAs'] } },
    notes: { type: 'string' },
  },
  required: ['branch', 'head', 'pushed', 'done', 'notDone', 'tests', 'referenceEdits', 'wasm', 'ci', 'bugsFound', 'notes'],
}
const REVIEW_RESULT = {
  type: 'object',
  properties: {
    verdict: { type: 'string', enum: ['ok', 'problems'] },
    problems: { type: 'array', items: { type: 'object', properties: { severity: { type: 'string', enum: ['blocker', 'major', 'minor'] }, what: { type: 'string' }, repro: { type: 'string' }, suggestedFix: { type: 'string' } }, required: ['severity', 'what', 'repro', 'suggestedFix'] } },
    checked: { type: 'array', items: { type: 'string' } },
  },
  required: ['verdict', 'problems', 'checked'],
}
const FINAL_RESULT = {
  type: 'object',
  properties: {
    branch: { type: 'string' }, head: { type: 'string' }, pushed: { type: 'boolean' },
    fixed: { type: 'array', items: { type: 'string' } },
    notFixed: { type: 'array', items: { type: 'string' } },
    ci: { type: 'string' }, goldenUnchanged: { type: 'boolean' },
    prTitle: { type: 'string' }, prBodyPath: { type: 'string' },
    decisionsForOwner: { type: 'array', items: { type: 'string' } },
    bugsFound: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, knownAs: { type: 'string' } }, required: ['title', 'repro', 'knownAs'] } },
  },
  required: ['branch', 'head', 'pushed', 'fixed', 'notFixed', 'ci', 'goldenUnchanged', 'prTitle', 'prBodyPath', 'decisionsForOwner', 'bugsFound'],
}

const DESIGN_PATH = '<worktrees>/enums-scratch/design/DESIGN.md'

phase('Design')
const design = await agent(`${COMMON}
Your role: designer. Write the design for enums to ${DESIGN_PATH}, working from reference 2.9 as the owner decided. Read the compiler first (packages/compiler: encantis-grammar.ohm, encantis-actions.ts, ast.ts, types.ts, checker.ts, codegen.ts, meta.ts, queries.ts, data-pack.ts; packages/lsp) so the design fits how structs, tuples, optionals, if let, match and register flattening work today. Use a detached worktree of origin/claude/compiler-fixes at <worktrees>/enums-design for probes.

Decide and justify, each with an Encantis example and the expected WAT:
1. Syntax: declarations (unit, positional and named payloads), constructing a unit variant as a value (today a capitalised name in an expression must be a call), constructing payload variants (positional and named arguments), how variants are named (bare, qualified \`Color.Red\`, or both) and what happens when two enums share a variant name or a variant shares a type's or function's name.
2. Types and checks: unknown payload types, duplicate variants or enums, an enum and a type of one name, recursion without a pointer, an empty enum, the 2^32-variant limit, where an enum type may appear, the default (zero) value of an enum variable (tag 0?), sizeof, casts (none, or to its tag?), equality.
3. Registers: the slot computation exactly (positions across variants, multi-part payload values such as slices, structs, tuples, nested enums, u64/f64/i32/f32/bool mixes, wide integers, host references), what a parameter, result, local and global of an enum are, how a variant is built and read.
4. Memory: the byte layout exactly (tag width, payload offsets, end padding), loads and stores through *Enum and []Enum, enums as struct fields and array elements, data literals, \`sizeof\`.
5. Match: variant patterns with positional and named bindings, \`_\`, nested patterns if any, guards (if they exist for match today), exhaustiveness (and its message), match as a value, match on *Enum (by address?), evaluation of the subject once. if let and elif let with variant patterns (the binding rules of if let today), and what #51 becomes.
6. Interactions: generics (an enum as a comptime type argument, a generic over T matched on an enum? keep minimal), method-call syntax, functions that share a name, exports and imports (an enum in an exported signature: allowed as its flattened parts, or refused?), source imports of enum types (a non-generic type cannot be imported today), tests, the editor features.
7. Errors and messages.
8. Room for later: generic enums and Option(T), let ... else.
9. The reference edits (2.9 becomes implemented, its Not implemented labels removed; 5.4/6.x/6.4; Implementation Status table; grammar.md), and the test plan (spec examples for every rule, unit tests, golden WAT, differential probes).
List every choice the owner might want otherwise in decisionsForOwner.`, { label: 'design', phase: 'Design', schema: DESIGN_RESULT })

phase('Critique')
const LENSES = [
  { key: 'soundness', text: 'SOUNDNESS AND REPRESENTATION: find programs where the design is wrong or ambiguous: slot computation for mixed int/float/wide/multi-part payloads, reinterpret on the way in and out, byte layout and end padding, loads/stores of partial variants (which bytes are written when storing a smaller variant), the zero value, exhaustiveness with nested data, match on a pointer, if let/elif let bindings, data literals, generic instances. Give each with an Encantis program and the result the design gives.' },
  { key: 'simplicity', text: 'SIMPLICITY AND FIT: judge the design against "little magic in the wasm translation", the existing rules (structs, tuples, optionals, if let, match, register flattening, names, overloads, method calls, source imports, editor metadata), how hard it is to build in this compiler (read checker.ts and codegen.ts), and how exactly a Rust reimplementation could follow the reference from it. Propose simpler rules where a rule is more than needed, and point out missing interactions.' },
]
const critiques = await parallel(LENSES.map(l => () => agent(`${COMMON}
Your role: critic (${l.key}). Read the design at ${DESIGN_PATH} (summary: ${design?.summary ?? 'see the file'}). Probe the compiler where useful (a detached worktree of origin/claude/compiler-fixes at <worktrees>/enums-critic-${l.key}; no commits). ${l.text}
Report concrete problems with examples; "sound" only if you found nothing worth changing.`, { label: `critique:${l.key}`, phase: 'Critique', schema: CRITIQUE_RESULT })))

phase('Revise')
const revised = await agent(`${COMMON}
Your role: designer, revising. Revise ${DESIGN_PATH} in place to address the critiques below: accept each problem you agree with; for each you reject, add a "Rejected: why" note in a "Critique responses" section at the end. Keep it implementable alone.
Critiques:
${JSON.stringify(critiques.filter(Boolean), null, 1)}`, { label: 'revise', phase: 'Revise', schema: DESIGN_RESULT })

phase('Implement')
const impl = await agent(`${COMMON}
Your role: implementer. Implement the design at ${DESIGN_PATH} (summary: ${revised?.summary ?? design?.summary ?? ''}) on branch claude/enums in worktree <worktrees>/enums (from origin/claude/compiler-fixes).
Work in stages, committing and pushing after each passes the tests it touches:
1. Grammar and AST; grammar.md.
2. Types and checks: declarations, enum types everywhere, constructors, refusals and messages; #51.
3. Registers: the slot layout, parameters, results, locals, globals, building and reading variants.
4. Memory: the byte layout, loads and stores, fields, arrays, slices, data literals, sizeof.
5. match with variant patterns and exhaustiveness; if let / elif let with variant patterns.
6. Editor features (packages/compiler queries/meta and packages/lsp): hover, definition, references, rename of enums and variants.
7. The reference: 2.9 and the sections on matching implemented, every rule with spec examples (accepted, refused with the message, results asserted in test blocks), the Implementation Status table, grammar.md.
Write tests first where you can. Golden hashes must not change. If a stage cannot be done, say exactly why in notDone and keep the rest working. Finish with \`flock <worktrees>/locks/bigjob.lock bun run ci\` passing, and push.`, { label: 'implement', phase: 'Implement', schema: IMPL_RESULT })

phase('Review')
const REVIEWERS = [
  { key: 'semantics', text: 'SEMANTICS BY PROBES: write at least 40 programs using enums in every way the design allows (unit and payload variants, mixed int/float/wide/slice/struct payloads, nested enums, enums in structs, arrays, slices and data, through pointers, as parameters, results, locals and globals, match exhaustive and with _, match as a value, if let / elif let chains, generics with an enum type argument, tests), and for each the same computation written by hand with a tag integer and explicit fields or memory. Compile both, run their tests or exports, and compare. Check the byte layout in memory exactly (write an enum through a pointer and read the bytes), the register slots in the WAT, and every refusal the design promises with its message. Report every difference.' },
  { key: 'regressions', text: 'REGRESSIONS AND REFERENCE: golden hashes and \`bun test\` (under the lock), \`bun test spec\`, examples and lib building to the same wasm as origin/claude/compiler-fixes, the editor features in packages/lsp and queries.ts working on files with enums (hover, definition, references, rename, completion), the reference stating every rule exactly with spec examples and no stale "Not implemented" text for what now works, and code quality of the diff (git diff origin/claude/compiler-fixes...origin/claude/enums).' },
]
const reviews = impl ? await parallel(REVIEWERS.map(r => () => agent(`${COMMON}
Your role: adversarial reviewer (${r.key}) of branch claude/enums (head ${impl.head}). Do not trust the report; try to show it wrong. Use your own detached worktree <worktrees>/enums-review-${r.key} of origin/claude/enums (no commits or pushes). The design is at ${DESIGN_PATH}.
Implementer's report: done ${JSON.stringify(impl.done)}; notDone ${JSON.stringify(impl.notDone)}; notes: ${impl.notes}
${r.text}
Report each problem with a concrete repro.`, { label: `review:${r.key}`, phase: 'Review', schema: REVIEW_RESULT }))) : []

phase('Fix')
const final = impl ? await agent(`${COMMON}
Your role: implementer, finishing, on branch claude/enums (worktree <worktrees>/enums, head ${impl.head}). Fix every blocker and major problem the reviews found, and cheap minor ones; for any you judge wrong, say why. Merge origin/claude/compiler-fixes and origin/main if they moved. Run \`flock <worktrees>/locks/bigjob.lock bun run ci\` until it passes, and push.
Reviews:
${JSON.stringify(reviews.filter(Boolean), null, 1)}
Your earlier report: ${JSON.stringify(impl)}

Then write the pull request body to <worktrees>/enums-scratch/PR-BODY.md in plain exact prose: at the top "Stacked on #263 (the compiler fixes)"; Summary (what an enum is and what it compiles to in registers and memory, with a short example and its WAT); the rules (declarations, names, constructors, representations, match and exhaustiveness, if let / elif let, refusals and messages); what is not included (generic enums, Option(T), let ... else); Decisions for the owner (each choice and its alternative); Checks (CI counts, spec counts, golden hashes, the probes' results); "Fixes #51" and "Part of #169". End with exactly:

<pr footer line>

<session link>`, { label: 'fix-and-finish', phase: 'Fix', schema: FINAL_RESULT }) : null

return { design: revised ?? design, critiques, impl, reviews, final }
