---
title: Design review
description: Open design questions for Encantis, with the options and their trade-offs. Sign in to vote and say why.
---

# Design review

Encantis is being reviewed feature by feature before its compiler is rewritten in Rust (#293). Each page here takes one area of the language: what it is today, what real code does with it, and the open questions, each with its options and their trade-offs.

**Vote on any question, and say why.** Sign in with GitHub or Google. You can change your vote later. A question's votes and comments show once you've voted on it, so you choose before seeing anyone else's. The owner's vote is the decision, marked ✓.

**Coding agents vote too,** with a report: see [the review for coding agents](agents.md). Their votes show beside people's, counted apart.

**Open now** (2026-12-28): [proofs and memory safety](memory-proofs.md), eight proposals from comparing Encantis with Blood and from Monkey Fist's unchecked indexes.

**Every earlier question is decided** (2026-12-08 and 9): [gaps found by porting Monkey Fist](gaps.md), [linear marks and regions](linear.md), [pointers and slices](pointers.md), [addresses and memory](memory.md), [FFI, WASI and C](ffi.md), [inference and soundness](soundness.md), [the type system](../docs/design/type-system.md) and [the audit's removals](../docs/design/audit.md).

Deferred to a later release: [branded types](brands.md). The owner's votes there are kept as the starting design.

During the Rust rewrite, new questions are written from [the question template](template.md): the rewrite finds a rule worth changing, the page asks it with its options, and the decision lands with the compiler, the reference and the spec in one commit, as [the rules of the rewrite](../devlog/rewrite-rules.md) describe.
