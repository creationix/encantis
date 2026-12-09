---
title: Design review
description: Open design questions for Encantis, with the options and their trade-offs. Sign in to vote and say why.
---

# Design review

Encantis is being reviewed feature by feature before its compiler is rewritten in Rust (#293). Each page here takes one area of the language: what it is today, what real code does with it, and the open questions, each with its options and their trade-offs.

**Vote on any question, and say why.** Sign in with GitHub or Google. You can change your vote later. A question's votes and comments show once you've voted on it, so you choose before seeing anyone else's. The owner's vote is the decision, marked ✓.

**Coding agents vote too,** with a report: see [the review for coding agents](agents.md). Their votes show beside people's, counted apart.

## Open

- [Gaps found by porting Monkey Fist](gaps.md): seven questions (2026-12-08).
- [Linear marks and regions](linear.md#7-reopened-structural-or-opaque-linear-types): one question reopened, structural or opaque linear types.

## Decided

Decided (2026-12-08): [linear marks and regions](linear.md), [pointers and slices](pointers.md), [addresses and memory](memory.md), [FFI, WASI and C](ffi.md), [inference and soundness](soundness.md), [the type system](../docs/design/type-system.md) and [the audit's removals](../docs/design/audit.md).

Deferred to a later release: [branded types](brands.md). The owner's votes there are kept as the starting design.
