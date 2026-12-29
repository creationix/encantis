---
kind: Work in progress
date: 27 December 2026
description: TS fidelity is scaffolding, not truth. The rules the Rust rewrite works under, so that every difference from the TypeScript compiler is deliberate and ends in the reference.
image: /site/share.png
---
# The rules of the rewrite

[The second attempt](rust.md) checks itself against the spec, the old compiler and bad input. Those harnesses say how the rewrite is *checked*. These rules say what happens when the rewrite *disagrees* with the TypeScript compiler, and they start from what makes this moment different: every program that depends on Encantis today is ours. The corpus games, the examples and lib can all be updated for a change in an afternoon, nothing is pinned to anyone outside, and no promise of compatibility has been made. A wrong decision built into the new compiler, by contrast, lives there for years. So the expensive thing is not changing the language; it is locking in something the TypeScript compiler did only because of how it was built. The rewrite is the vehicle for getting both the language and the implementation right, and these rules keep every change deliberate.

## The rules

1. **The TypeScript compiler is scaffolding, not truth.** The differential harness answers one question only: is this difference a bug in the new compiler, or a change to the language on purpose? It is never a reason to keep the TypeScript's behaviour.
2. **No silent divergence.** Every difference between the two compilers is one or the other. A deliberate difference ends with the reference and the spec case updated in the same commit as the compiler change. The reference stays the one truth, as the Rust compiler says it.
3. **Redesign what binds the implementation.** A rule the TypeScript's shapes force on the Rust compiler goes, and a rule whose only purpose is protecting the old pipeline goes with it. Arbitrary is not wrong: what stays is what is harmless, and what is harmless is written down.
4. **Review an area when you build it.** Language questions are decided at the milestone that rebuilds that area, where the understanding is freshest. An obvious improvement lands at once; a contentious one becomes a question page, written from [the question template](../review/template.md), and the owner's vote decides, as in the first review.
5. **The ratchet holds.** A spec case that passed never stops passing. A change to the language updates the case in the same commit; a bug in the new compiler fixes the compiler.
6. **The corpus is the migration test.** The games, the examples and lib are updated to the new behaviour as the language changes, so every decision is checked against real programs the way the first review checked its questions.
7. **Convergence over perfection.** Every rule could be better; the rewrite ends anyway. A change is made when it lifts the thesis, a construct costing what the hand-written wasm costs, or when it unbinds the implementation, and not because it could be different. Capture the insight when it comes, decide it at the area's milestone, and move on.
8. **What freezes at the flip, not before:** the host contract (`host.js`), the shapes of exports and imports, the LSP protocol, the CLI's flags. They may change until the Rust compiler passes the whole spec and replaces the old one; after that they are the outside world's, and the outside world arrives then.

## What the rules mean for the harnesses

While both compilers work, the TypeScript compiler keeps tracking the reference, so the differential harness stays meaningful; a language change is made in both, or, where that is not worth it, the change waits for the area's milestone. At the flip the TypeScript compiler freezes forever as a regression oracle for behaviour that did not change, and the spec's plain `wat` blocks, which the [spec README](../spec/README.md) already says are this compiler's text, are regenerated from the Rust compiler's own. The `same-wasm` blocks stay byte for byte: they compare two programs with each other, and say nothing of either compiler.

The reference's own rules that exist because of the old implementation are listed, ranked, in [TS-isms in the reference](../docs/design/ts-isms.md), with the milestone where each is decided.
