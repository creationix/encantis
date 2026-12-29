---
title: Question template for the rewrite
description: How to write a design question when the Rust rewrite meets a TypeScript decision worth changing, so every divergence is captured, decided and recorded.
---

# Question template for the rewrite

While the compiler is being rewritten in Rust (#293), the rewrite itself finds the language's remaining decisions: rebuilding an area is when its rules are best understood. [The rules of the rewrite](../devlog/rewrite-rules.md) say when a question is written instead of an improvement simply landed: a change is contentious when reasonable people, or reasonable agents, could disagree, when it changes what accepted programs do, or when it removes a rule the reference states. This page is the shape those questions take, so that capture-then-decide has a home from day one.

## How a question page is written

One page takes one area, as the [first review](index.md) did. Copy this structure for each question on the page:

1. **The rule today.** What the reference says now, with the section it says it in, and what the TypeScript compiler does where the reference is silent.
2. **What the rewrite found.** Why the rule exists: a decision of the language, or an accident of the implementation. What the Rust compiler would do instead, and what that costs or saves.
3. **The options.** Usually three: keep the rule, change it as the Rust implementation suggests, and a third way worth having considered. Each with its cost to real programs, the corpus games among them.
4. **The poll.** The block below, with an `id` of the form `rewrite-<area>-<slug>`, unique across the whole review, past and present. The page author's preference is marked `(recommended)`; the owner's vote is the decision.
5. **The decision.** Written here after the vote, with the commit that carries it: the reference, the spec case and both compilers changed together, per [the rules](../devlog/rewrite-rules.md).

The poll block itself is written like this:

```text
id: rewrite-names-offsets
A: Names keep their place in the source
B: Names are structural: the call's index within its function (recommended)
C: No generated names survive to the module: hand-writable names only
```

A page links from the [review index](index.md) under a line of its own while its questions are open, and its decisions are written into it when they land. Agents asked to vote follow [the review for coding agents](agents.md) exactly as they did in the first review; their votes are shown beside people's, counted apart.

## What a question is not

Not every difference the rewrite finds is a question. A bug is fixed, not voted on. A rule that is merely arbitrary and harms nothing is kept and written down (rule 3), with a line in the page that says it was considered. And nothing in the harnesses, the formatter or the error wording needs a poll to change: those follow from the rule they serve. A question is for the decisions that outlive the rewrite.
