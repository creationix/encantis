// Archived workflow script (review loop). Paths are placeholders: <worktrees> is the folder holding the
// encantis worktrees and scratch trees, <encantis> a checkout of encantis, <scratchpad> and <tmp> scratch
// folders, <out> an output folder; <co-author line>, <session line> and <session link> stand for the
// attribution lines of the session that runs it. Fill them in with instantiate.sh before running.
export const meta = {
  name: 'loop-cost-attribution',
  description: 'Attribute every extra wasm byte of idiomatic loops to its cause, and decide what codegen can fix and what is inherent',
  phases: [
    { title: 'Attribute', detail: 'one agent per measured case, a synthetic matrix, and the lowering/optimizer study' },
    { title: 'Synthesize', detail: 'root causes, fixes, measured savings, what is inherent' },
    { title: 'Challenge', detail: 'skeptics attack the impossible claims and the proposed fixes' },
    { title: 'Final', detail: 'revise from the challenges and write the report' },
  ],
}

const EX = '<worktrees>/examples'   // branch claude/examples-idiomatic, head 230f6c8. READ ONLY.
const SCR = '<worktrees>/loops-scratch'
const BIN = `${EX}/node_modules/.bin`
const CLI = `bun ${EX}/packages/cli/src/cli.ts`

const CONTEXT = `
Question from the language owner: "Why do idiomatic loops increase wasm byte size? Can we improve the codegen in these cases, or is it fundamentally impossible at that abstraction level?"

Background. Encantis compiles to WebAssembly (TypeScript compiler, bun). The examples were just rewritten to be idiomatic per the language reference. A few idiomatic loop forms were measured to cost release bytes over hand-written loops, so the hand-written forms were kept:
- examples/crypto/gimli/gimli.ents: the rounds as \`for r in rounds { let round = rounds - r ... }\` instead of the hand loop: release 626 -> 637 (+11).
- gimli absorb as \`for b in input.len / rate\` instead of \`while len >= rate\`: 626 -> 644 (+18).
- examples/crypto/xxh32/xxh32.ents and xxh64/xxh64.ents: the stripe loop as \`while ptr <= limit\` instead of the do-while form: 381 -> 386 and 559 -> 564 (+5 each).
- examples/browser/lantern.ents: the digits as \`for k in len\` instead of \`while i > 0 { i -= 1 }\`: +9 (measured when lantern was 7008 bytes).
- lantern update-sparks counting live sparks: \`for s in world.sparks\` (element loop over an in-memory array of structs) instead of \`for i in max-sparks { world.sparks[i].alive }\`: +14 in one form, +61 in another (the reference says an element loop loads every field of a struct element, and the release build keeps those loads).
These numbers were taken at slightly earlier heads; re-measure at 230f6c8.

Owner policy: pre-1.0, breaking changes are fine; "Encantis should have little magic in the wasm translation" - a reader should be able to predict the wasm from the source and the reference (docs/encantis.md chapter 11 documents the translation). So classify every fix as one of:
  L  = a different fixed lowering of a construct (always the same shape; documented in 11.3; no analysis): the least magic;
  P  = a lowering chosen by a fact the compiler already knows locally (the count is a constant > 0, the binding is unused, the body has no continue): predictable, but one more rule to document;
  O  = left to the optimizer (binaryen pass or setting);
  S  = a change to the language's semantics as the reference states them (for example what an element loop reads, or when a trap happens);
  X  = source-level: the idiomatic program simply asks for more work (e.g. computes rounds - r), so no lowering can remove it without changing the program.

Facts and tools:
- Lowering: ${EX}/packages/compiler/codegen.ts forToWat (around line 2878; count loop and element loop) and whileToWat (around 2808), loop/break/continue nearby. The reference: ${EX}/docs/encantis.md §5.2 Loops (line ~6238) states the semantics (count evaluated once; i counts up from 0 while below the count; a negative signed count runs zero times; element loop walks a pointer to the end, loads each element whole, struct fields each into a register; the iterable evaluated once) and §11.3 (line ~9798) the translation table.
- Release pipeline: ${EX}/packages/cli/src/wasm.ts release(): binaryen 129, the smallest of {-Oz repeated to convergence, -O3 then -Oz repeated, the unoptimized module}; settings trapsNeverHappen=false, lowMemoryUnused=false, zeroFilledMemory=false, fastMath=false, closedWorld=false, Stack IR on.
- CLI: ${CLI} compile f.ents (debug WAT, before binaryen), ${CLI} wasm f.ents -o f.wasm (debug), ${CLI} wasm f.ents --release -o r.wasm [--size]. Tools in ${BIN}: wasm-objdump (-x lists each function's body size in the Code section; -d disassembles with byte offsets: use it to attribute bytes), wasm2wat, wat2wasm, wasm-opt, wasm-dis (binaryen 129).
- To measure a hand-written "ideal" lowering through the SAME release pipeline: edit the debug WAT, then run a small bun script that imports { watToWasm, optimizeWasm } from '${EX}/packages/cli/src/wasm.ts' and does optimizeWasm(await watToWasm('x', wat), 'release'). Report bytes of the whole module and of the function concerned.
- Copy what you compile: mkdir -p <your dir>/tree && cp -r ${EX}/examples ${EX}/lib <your dir>/tree/ and edit only the copies (imports are relative). The worktree ${EX} is READ ONLY: never edit, commit, checkout, stash or reset it, never run git commands that write there.
- Work only under ${SCR}/<your-key>/. Keep ${SCR}/<your-key>/PROGRESS.md current: the machine restarts every few hours and a rerun of you must resume from it.
- Heavy runs (bun test, CI) only under: flock <worktrees>/stack-scratch/mergeup/bigjob.lock <cmd>. 4 CPUs: run nothing in parallel.
- Do not file issues or edit GitHub. If you find a compiler bug, return it in "bugs" with a repro.
- Every byte claim must come from a measurement you made (say which files). Attribution must add up: the bytes you attribute for a case must sum to its measured delta; if they don't, say what is unexplained.
`

const ATTR_SCHEMA = {
  type: 'object',
  properties: {
    case: { type: 'string' },
    forms: { type: 'array', items: { type: 'object', properties: { label: { type: 'string' }, source: { type: 'string' }, moduleBytes: { type: 'number' }, functionBytes: { type: 'number' } }, required: ['label', 'source', 'moduleBytes', 'functionBytes'] } },
    delta: { type: 'number' },
    attribution: { type: 'array', items: { type: 'object', properties: {
      bytes: { type: 'number' },
      wasm: { type: 'string', description: 'the instructions, from the release disassembly' },
      cause: { type: 'string', enum: ['lowering-shape', 'extra-register', 'semantic-guarantee', 'optimizer-gap', 'source-difference', 'other'] },
      explanation: { type: 'string' },
    }, required: ['bytes', 'wasm', 'cause', 'explanation'] } },
    unexplainedBytes: { type: 'number' },
    binaryenWhyNot: { type: 'string', description: 'for each removable byte: which binaryen pass would have to do it and why it does not (missing transform, or not legal under its assumptions)' },
    fixes: { type: 'array', items: { type: 'object', properties: {
      kind: { type: 'string', enum: ['L', 'P', 'O', 'S', 'X'] },
      description: { type: 'string' },
      wasmShape: { type: 'string', description: 'the proposed lowering as WAT' },
      bytesSaved: { type: 'number' },
      measured: { type: 'boolean' },
      semantics: { type: 'string', description: 'what the reference commits to that this keeps, and anything it changes' },
    }, required: ['kind', 'description', 'wasmShape', 'bytesSaved', 'measured', 'semantics'] } },
    verdict: { type: 'string' },
    bugs: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, expected: { type: 'string' }, actual: { type: 'string' } }, required: ['title', 'repro', 'expected', 'actual'] } },
    files: { type: 'string', description: 'where your probes and outputs are' },
  },
  required: ['case', 'forms', 'delta', 'attribution', 'unexplainedBytes', 'binaryenWhyNot', 'fixes', 'verdict', 'bugs', 'files'],
}

const CASE_TASK = (what) => `${CONTEXT}
Your case: ${what}
1. Build both forms at 230f6c8 (the file as it is, and your copy with the idiomatic form) in debug and release; check both pass the file's tests (${CLI} test) so the forms are equivalent.
2. Find the function(s) whose size changed (wasm-objdump -x) and diff their release disassembly. Attribute every changed byte to an instruction sequence and a cause; the attributed bytes must sum to the delta.
3. Read the debug WAT the compiler emitted for the loop and explain how it became the release code: which parts binaryen removed, and for each byte it kept, why (which transform it lacks, or why the transform is not legal: e.g. a load can trap and trapsNeverHappen is false; the count is evaluated once; a loop of zero passes).
4. Write by hand the smallest WAT lowering of the idiomatic form that keeps every behaviour the reference commits to, measure it through the release pipeline, and give the bytes saved. Then any further shapes (P, O, S kinds) with their savings, each measured where you can.
5. Verdict: how many of the extra bytes are removable by L, by P, by O, only by S, and how many are X (the program itself asks for them).`

const MATRIX_TASK = `${CONTEXT}
Your case: the general cost model. Write small synthetic modules (each an exported function so binaryen keeps it) for each loop form, and measure release bytes of the function against the smallest hand-written wasm that does the same thing:
- for i in N (constant), for i in n (u32 parameter, i32 parameter, a global, a field, an expression like n / 4), with the body using i, not using i, using N - 1 - i (counting down), using continue, using break, containing a defer;
- while i < n { ... i += 1 }, while i > 0 { i -= 1 ... }, loop { ... break when ... } (do-while shape);
- for x in s (slice of u8, u32, a 3-field struct using 1 field and all fields), for i, x in s, for x in p with p: *[N]T, an index loop for i in s.len { s[i] } over the same;
- nested count loops.
For each: release function bytes of the idiomatic form, of the best hand-written Encantis form, and of the best hand-written WAT through the same release pipeline; and which instruction bytes make the difference. Then propose the L/P lowerings that would close the gaps, write each as WAT, measure it on every form in your matrix (not only where it helps: report where it makes things larger), and say what semantics each keeps or changes.
Also measure how often each form occurs in examples/ and lib/ at 230f6c8 (count the loops by form) so the savings can be weighed.`

const STUDY_TASK = `${CONTEXT}
Your case: the lowering and the optimizer, in general.
1. Read forToWat, whileToWat and the break/continue/defer lowering, and list every instruction the count loop and the element loop emit, and the reference sentence (§5.2/§11.3, or elsewhere) each one implements. Mark the instructions no sentence requires.
2. binaryen: find out experimentally what binaryen 129 can and cannot do to these loops. Take the release-relevant idiomatic forms (build your own probes and the idiomatic variants of gimli/xxh/lantern loops) and run wasm-opt with: the release pipeline's levels; -O4; --converge; extra passes (licm, rereloop/flatten, code-pushing, simplify-locals, optimize-added-constants, merge-locals, local-cse, heap2local, precompute-propagate, etc. - whatever exists in 129: wasm-opt --help); and the settings --traps-never-happen (tnh), --low-memory-unused, --zero-filled-memory. For each removable byte category say whether ANY pass removes it, and whether it needs an assumption the release pipeline does not make (tnh). Name the specific transforms binaryen lacks (e.g. loop rotation / inversion, induction-variable elimination or strength reduction, dead load elimination under trap semantics) and confirm each by experiment, not memory.
3. Compare with what LLVM emits for the same loops in C (if clang with a wasm32 target is available in this container; if not, say so and skip - do not install anything big).
4. Conclude: which bytes are an optimizer gap that an encantis-side lowering can close (and how), which need a semantic change (and which sentence of the reference would change), and which are inherent to the program.`

const SYN_SCHEMA = {
  type: 'object',
  properties: {
    answer: { type: 'string', description: 'markdown answer to the owner, 400-900 words: why, what is fixable how, what is inherent, recommendation' },
    rootCauses: { type: 'array', items: { type: 'object', properties: {
      cause: { type: 'string' }, bytesInMeasuredCases: { type: 'string' }, kind: { type: 'string' },
      fix: { type: 'string' }, savedMeasured: { type: 'string' }, keeps: { type: 'string' }, changes: { type: 'string' },
      referenceEdit: { type: 'string' }, magic: { type: 'string' }, confidence: { type: 'string' },
    }, required: ['cause', 'bytesInMeasuredCases', 'kind', 'fix', 'savedMeasured', 'keeps', 'changes', 'referenceEdit', 'magic', 'confidence'] } },
    inherent: { type: 'array', items: { type: 'object', properties: { what: { type: 'string' }, why: { type: 'string' } }, required: ['what', 'why'] } },
    plan: { type: 'string', description: 'recommended codegen changes in order, each with expected savings over examples/ and lib/ and the tests to add' },
    claimsToChallenge: { type: 'array', items: { type: 'string' } },
    bugs: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, expected: { type: 'string' }, actual: { type: 'string' } }, required: ['title', 'repro', 'expected', 'actual'] } },
  },
  required: ['answer', 'rootCauses', 'inherent', 'plan', 'claimsToChallenge', 'bugs'],
}

const CHALLENGE_SCHEMA = {
  type: 'object',
  properties: {
    verdicts: { type: 'array', items: { type: 'object', properties: {
      claim: { type: 'string' }, upheld: { type: 'boolean' }, evidence: { type: 'string' }, correction: { type: 'string' },
    }, required: ['claim', 'upheld', 'evidence', 'correction'] } },
    newFindings: { type: 'string' },
    bugs: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, expected: { type: 'string' }, actual: { type: 'string' } }, required: ['title', 'repro', 'expected', 'actual'] } },
  },
  required: ['verdicts', 'newFindings', 'bugs'],
}

const CASES = [
  { key: 'gimli-rounds', task: CASE_TASK('examples/crypto/gimli/gimli.ents, the round loop written as `for r in rounds { let round = rounds - r ... }` (or the most natural `for` form of it) against the hand loop the file has.') },
  { key: 'gimli-absorb', task: CASE_TASK('examples/crypto/gimli/gimli.ents, the absorb loop written as `for b in input.len / rate { ... }` (walking the input by block) against the `while len >= rate` loop the file has.') },
  { key: 'xxh-stripes', task: CASE_TASK('examples/crypto/xxh32/xxh32.ents and examples/crypto/xxh64/xxh64.ents, the stripe loop written as `while ptr <= limit { ... }` (and also as a `for` over the stripe count, if natural) against the do-while form the files have. Do both files.') },
  { key: 'lantern-digits', task: CASE_TASK('examples/browser/lantern.ents, the digit loop written as `for k in len { ... }` against the `while i > 0 { i -= 1 ... }` loop the file has.') },
  { key: 'lantern-sparks', task: CASE_TASK('examples/browser/lantern.ents update-sparks, counting the live sparks with an element loop `for s in world.sparks { ... s.alive ... }` (and with `for i, s in world.sparks` if natural) against the index loop `for i in max-sparks { world.sparks[i].alive }` the file has. The reference says an element loop loads every field of a struct element; find the +14 and +61 forms the earlier run measured, or the nearest you can reproduce.') },
  { key: 'matrix', task: MATRIX_TASK },
  { key: 'study', task: STUDY_TASK },
]

phase('Attribute')
const attributed = await parallel(CASES.map((c) => () =>
  agent(`${c.task}\n\nYour key: ${c.key}. Your directory: ${SCR}/${c.key}/`, { label: `attr:${c.key}`, phase: 'Attribute', schema: ATTR_SCHEMA })
    .then((r) => (r ? { key: c.key, ...r } : null))))
const got = attributed.filter(Boolean)
const missing = CASES.map((c) => c.key).filter((k) => !got.some((g) => g.key === k))
if (missing.length) log(`attribution missing for: ${missing.join(', ')}`)

phase('Synthesize')
const syn = await agent(`${CONTEXT}
You synthesize the answer from these attribution results (JSON):
${JSON.stringify(got)}
${missing.length ? `Missing (agent failed): ${missing.join(', ')}. Re-measure what you need from them yourself.` : ''}
Group the bytes by root cause across all cases. For each root cause: bytes in the measured cases, kind (L/P/O/S/X), the fix as a lowering, savings that were MEASURED (say where) vs estimated, what semantics it keeps, what it changes, the edit to docs/encantis.md §5.2/§11.3 it needs, how much "magic" it adds (owner policy), and your confidence. List what is inherent and why (a precise argument, not "it is hard"). Then a plan: codegen changes in order of value per complexity, with expected savings over examples/ and lib/ (use the matrix's counts) and the tests that would pin each lowering. List the claims a skeptic should test (every "impossible" claim and every "fix preserves semantics" claim). Re-run any measurement whose numbers disagree between agents. Work in ${SCR}/synthesis/ (PROGRESS.md there).`, { label: 'synthesize', phase: 'Synthesize', schema: SYN_SCHEMA })

phase('Challenge')
const challenges = syn ? await parallel([
  () => agent(`${CONTEXT}
You are a skeptic. Try to REFUTE every claim below that some extra bytes are inherent, cannot be removed by a lowering, or need a semantic change. For each, try to write a lowering (hand WAT, measured through the release pipeline) that removes them while keeping every behaviour docs/encantis.md commits to. Upheld = you could not; give the evidence either way.
Synthesis (JSON): ${JSON.stringify(syn)}
Work in ${SCR}/challenge-inherent/ (PROGRESS.md there).`, { label: 'challenge:inherent', phase: 'Challenge', schema: CHALLENGE_SCHEMA }),
  () => agent(`${CONTEXT}
You are a skeptic. Try to REFUTE every claim below that a proposed lowering keeps the language's behaviour or saves bytes. For each proposed lowering, write programs where it could differ: zero-pass loops, negative and huge counts (2^31, 2^32 - 1), a count changed in the body, continue/break/defer/return inside, nested loops, the binding assigned in the body, element loops over slices that end at 2^32 or past memory (which access traps first, and when), struct elements with fields of every width, loops whose body traps; and programs where it makes code LARGER. Build the proposed lowering by hand-editing the debug WAT (or a minimal patch in a private copy of the compiler: git -C ${EX} worktree add --detach ${SCR}/challenge-fixes/wt 230f6c8, then use it; never touch ${EX} itself), run both, compare results and traps, and measure sizes on all of examples/ and lib/ if you patched the compiler. Upheld = the claim survived.
Synthesis (JSON): ${JSON.stringify(syn)}
Work in ${SCR}/challenge-fixes/ (PROGRESS.md there).`, { label: 'challenge:fixes', phase: 'Challenge', schema: CHALLENGE_SCHEMA }),
]) : []

phase('Final')
const final = syn ? await agent(`${CONTEXT}
Revise the synthesis with the skeptics' verdicts: drop or correct every claim they refuted, keep what survived, and add their new findings. Then write ${SCR}/REPORT.md: the answer to the owner (why the bytes appear, what codegen can fix and how, what is inherent and why), a table of root causes (bytes, kind, fix, measured savings, semantics kept/changed, reference edit, magic), the recommended plan, and where the evidence is (paths). Return the final answer markdown (500-1000 words, concrete numbers, every number one you or the agents measured) and the bug list (deduplicated, each checked to reproduce at 230f6c8 and checked against <worktrees>/spec-scratch/BUGS.md headers "## [#NN] ..." so known bugs are marked with their number).
Synthesis (JSON): ${JSON.stringify(syn)}
Challenges (JSON): ${JSON.stringify(challenges)}`, { label: 'final', phase: 'Final', schema: {
  type: 'object',
  properties: {
    answer: { type: 'string' },
    plan: { type: 'string' },
    rootCauses: { type: 'array', items: { type: 'object' } },
    bugs: { type: 'array', items: { type: 'object', properties: { title: { type: 'string' }, repro: { type: 'string' }, expected: { type: 'string' }, actual: { type: 'string' }, knownAs: { type: 'string' } }, required: ['title', 'repro', 'expected', 'actual', 'knownAs'] } },
    report: { type: 'string', description: 'path of REPORT.md' },
  },
  required: ['answer', 'plan', 'rootCauses', 'bugs', 'report'],
} }) : null

return { attributed: got, missing, synthesis: syn, challenges, final }
