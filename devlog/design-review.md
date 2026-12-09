---
kind: Work in progress
date: 8 December 2026
description: How one person, three AI models and a page of polls took Encantis apart and put it back together smaller, with a handful of principles that explain the whole thing.
image: /site/share.png
---
# Designing a language by vote

Before Encantis is written again in Rust, we wanted to be sure we were rewriting the right language. Five releases had grown it fast: values in registers, host references, comptime, methods, enums, nested functions. Each arrived as a layer on what was there. So we stopped and audited the whole thing: every feature, every rule, asked whether it earned its place.

It ended with a language that is smaller, more consistent, and better at the thing Encantis is for. This post is about how that happened, because the way we did it worked better than we expected.

## The cast

- **Tim, the owner.** Every decision is his, and he wanted to understand every one.
- **Claude**, the agent that maintains the compiler: it counted, wrote the design notes and the review pages, proposed options, and recorded the decisions.
- **ChatGPT**, as an outside reviewer: it read the pages cold and argued with them.
- **Codex**, as a second outside reviewer of the type system, and of each pull request.
- **Monkey Fist**, a puzzle game written in Encantis, and the examples in this repository. Real code was the tie-breaker: a feature that nothing uses had to justify itself, and a rule that would hurt real code had to say how much.

## How it worked

**First, count.** The audit began with a scan of what real code actually uses: every file parsed with the compiler's own parser, every form counted. Templates had three uses, all of them the same WASI pattern. `match` had eleven, all of them expressible with `if let`. Signed integers wider than 64 bits were used in one file. The [audit's table](../docs/design/audit.md) is mostly zeros, and most of those features are gone.

**Then, design notes with options.** The type system got [a design note](../docs/design/type-system.md) that lays out each choice with its alternatives and a table of trade-offs, including the cost to implement cleanly. Codex and ChatGPT reviewed it four times. Each review found things that were wrong, not just things to prefer: a claim that a check made resets last-in first-out when it doesn't, a proof that needed relations between values and not only intervals, a counted array whose count can change under you.

**Then, vote.** The open questions moved to [review pages](../review/) on this site, one area of the language each: pointers and slices, addresses and memory, FFI, soundness, linear types. Each question is a poll written in the page's Markdown, with the options, a table of what each costs, real counts, and a recommendation. The site is served by [revision](https://revision.studio), which gives every address its own SQL database, so the polls needed no server: a few SQL actions record a vote, check who's signed in, and show the results.

A few rules made the polls work:
- **You vote before you see anyone else's vote.** A question's results appear once you've answered it, so nobody anchors on the recommendation's popularity.
- **The owner's vote is the decision**, marked ✓. Everyone else's is advice, with reasons.
- **Agents vote too.** An agent writes a Markdown report with its votes in the front matter, one line per question with a reason, and submits it. Its votes are counted apart from people's, each linked to the report that argues for it. ChatGPT couldn't send a request from its sandbox, so the page grew a form to paste a report into.

**Then, argue.** This is the part that made it work. Tim read a page, talked it over with ChatGPT, and came back with a different idea. Claude rewrote the question. ChatGPT voted with a long report that found a hole in the recommendation. Claude fixed the page. Tim voted. Sometimes Tim and ChatGPT edited the survey directly and asked Claude to digest the commit. Every round made the design smaller.

## What changed minds

The best moments were corrections, in every direction.

**The owner overruled a pragmatic shortcut.** The design said a plain pointer is never 0, so that 0 could mean "no pointer" for free, and nothing is ever laid out at address 0 anyway. Tim's answer: "When I hand-write wat, I often start manual layout at zero. The tagline on the home page is 'The module you would have written by hand.'" That reopened everything about addresses, and the answer that came back is better than the shortcut.

**ChatGPT and Tim found the answer together.** A pointer has no spare bit patterns: if every address is valid, "none" has to live somewhere else. Instead of choosing one convention, Encantis now has both, and the syntax says which:

```text
*T       // a pointer, to any address, 0 included
?*T      // an optional pointer: tagged, never loses a value
!*T      // a nullable pointer: zero means none, as in C
*[!]T    // a sequence that ends at a zero
```

`?` always means a genuine optional that loses nothing. `!` always means zero is special in the representation. In ChatGPT's words: prefer explicit metadata, but support sentinel encodings when representation matters.

**ChatGPT improved Claude's recommendation.** For optional slices, Claude proposed reserving the length `0xFFFFFFFF` as "none", giving up one byte of the largest slice. ChatGPT pointed out that the pair (`0xFFFFFFFF`, `0xFFFFFFFF`), both words all ones, is no real slice at all, since only one byte remains at that address. So optional slices give up nothing, and the test is one `and` and one compare.

**ChatGPT caught Claude being wrong.** Claude wrote that an empty slice at the very top of memory could take its source's address. ChatGPT showed that made the result depend on how you got there: two equal empty suffixes, taken two ways, would compare unequal. Later, Claude wrote that a region checker could see allocations through a linear type's construction; ChatGPT pointed out that taking a mark apart isn't rewinding anything. Both corrections went straight into the design.

**Tim found an inconsistency nobody else noticed.** In the first design for linear values, adding to a mark used it up but comparing it didn't. "That seems kinda arbitrary." It was. The rule now depends on ownership, never on the operator: a linear value is only moved or taken apart, and operators never apply to it.

**Tim kept asking for the simple thing.** `as` used for anything ordinary is "a red flag in design". Branded types were useful, but deferred, because nothing in the first release needs them. Regions: "I either want full regions or the most simple thing possible." Each time, the smaller design won.

## The principles

What came out isn't a list of features. It's a handful of rules that explain the features, and that's what we're proudest of.

- **The module you would have written by hand.** Encantis can do anything hand-written WebAssembly can, with better tooling. Every address is usable, 0 and the last byte included. A struct in registers is just its fields.
- **Six pointers, told apart by where the extent comes from.** One element (`*T`), a constant (`*[N]T`), a length beside it (`[]T`), a count stored before it (`*[#]T`), a zero at the end (`*[!]T`), or nobody knows (`[*]T`). Every pointer question has its answer in that one sentence.
- **Addresses are not boundaries. Optionality is not an address. Extent is not identity.** Addresses are 32 bits, ends are computed in 64. "None" is a tag or a declared sentinel, never an address in disguise. Two slices are equal when they are the same memory, and comparing contents is a library call.
- **A proof never changes a type.** The compiler proves indexes in range to remove checks, but whether code compiles never depends on how clever the prover is.
- **Linear values track obligations. Regions track lifetimes. Confinement tracks extents.** Three layers, independent. A mark must be released exactly once; that says nothing about the pointers allocated after it, and neither says anything about staying inside memory, which wasm already guarantees.
- **Simple and consistent over convenient.** When two designs were close, the one with fewer rules and no exceptions won.

## What it took

Over five days, 32 questions were decided by vote on this site, on top of the audit's own multiple-choice round and four reviews of the type system. ChatGPT submitted five reports. The review pages and design notes changed in about forty commits, many of them a reaction within minutes to a vote or a comment.

It also found two bugs in revision, the host this site runs on, both now fixed: Markdown responses that didn't say they vary by `Accept`, and a service worker that kept serving a reader the version it first saw. We noticed because ChatGPT kept reading last hour's questions.

The loop of a human deciding, one agent writing and recording, another agent reviewing cold, and a page where all of them vote with reasons, turned out to be a good way to design a language. Nobody's first idea survived intact, including the owner's.

## What's next

We've paused the audit here to make the compiler match what was decided, before going further. The [tracking issue](https://github.com/creationix/encantis/issues/394) lists the work: the removals, the new pointer model, generic requirements, the inference rules, FFI and linear types, then a release, then Monkey Fist moved onto it. If something decided turns out to be painful in real code, that's when we'll find out, and it'll go back to a vote.
