---
title: "Review: inference and soundness"
description: Four open questions from the fourth review of the Encantis type system, on variable flow, allocator marks, the top of memory and calls back from the host.
---

# Inference and soundness: the open questions

A fourth review (ChatGPT, sent as an [agent report](agents.md) on 2026-12-08) agreed with the type-system decisions and found where the design note was wrong or silent. The corrections are in [type-system.md §5.15](../docs/design/type-system.md#515-after-the-fourth-review). These are the choices it raised.

## 1. Do upper bounds flow back through copies?

A variable takes the widest type its typed uses accept (§5.14), so that an accumulator returned as an `i32` is an `i32`:

```ents
export func twice(x: u8) -> i32 {
  let total = 0
  total += x
  total += x
  let result = total      // a copy: an edge from total to result
  return result           // a typed use of result, not of total
}
```

With a copy in between, `total` has no typed use of its own. Unless upper bounds flow backward along `let result = total`, `total` is solved alone as a `u8`, and `twice(200)` wraps to 144, which is the bug §5.14 fixed.

| | A. Upper bounds flow back through copies | B. Each variable from its own uses |
|---|---|---|
| `twice` above | `total: i32`, returns 400 | `total: u8`, returns 144 |
| `let a = 0; let b = a; f_u8(a); g_u64(b)` | `a: u8`, `b: u64` | the same |
| Through an operator (`let r = total * 2`) | doesn't flow back: an operator works in its operands' type | the same |
| Inserting a copy changes the meaning | No | Yes |
| Cost to implement cleanly (Rust) | Low: propagate along edges to a fixpoint over a finite set of types | Lowest |

**Recommendation: A.** Naming an intermediate value shouldn't change arithmetic. It's the same rule as §5.14, applied to the graph a body actually is.

```poll
id: types-flow
A: Upper bounds flow backward through copies and assignments, never through operators (recommended)
B: Each variable is solved from its own typed uses only
```

## 2. Must marks be reset in the order they were taken?

Linear marks catch a mark never reset and one reset twice (§5.9). `reset` asserts `at <= top`, so a reset never moves the top up. But that doesn't make resets last-in first-out:

```ents
let outer = mark()
let tmp = alloc(u32, 16)  // 64 bytes
let inner = mark()        // 64 bytes above outer
reset(outer)              // frees tmp
let keep = alloc(u32, 64) // 256 bytes from outer: the top passes inner's address again
reset(inner)              // passes the assert, and frees all of keep but its first 16 elements
```

That stays inside memory, so it's a logic bug, not a safety one. Most code never writes it: 96 of Monkey Fist's 111 resets are `defer reset(...)`, which run in reverse order by construction.

| | A. The flow pass refuses it | B. Document it |
|---|---|---|
| The example | error: "`outer` is reset while `inner`, taken after it, is still live" | runs, and `keep` is half freed |
| A mark given to a call while a newer one is live | error: giving it away can reset it | allowed |
| A mark that comes in as a parameter | older than any the body takes | n/a |
| Run-time cost | none | none |
| Cost to implement cleanly (Rust) | Low: the pass already tracks live marks in order | None |

**Recommendation: A.** The flow pass already knows which marks are live, and in what order. One more rule makes the bump stack's discipline a checked one, at no run-time cost. It needs rules for a function that takes several marks (in parameter order, or at most one used up at first), for returned marks, and for joins and loops, which must keep the same marks live in the same order ([§5.15](../docs/design/type-system.md#515-after-the-fourth-review)).

```poll
id: marks-order
A: Using up a mark while a newer mark of the same function is live is an error (recommended)
B: Document that marks should be reset in order, and don't check it
```

## 3. What about the very top of a 4 GiB memory?

Wasm32 memory can grow to 65536 pages, 4 GiB. Then the address just past the end is 2³², which no i32 holds: it wraps to 0, which is none (§9 rule 5). An empty slice at the end of memory, or a loop's end pointer, can't be written.

| | A. Memory stops one page short | B. Refuse an empty slice at the very end | C. Leave it to the extent checks |
|---|---|---|---|
| Largest memory | 65535 pages, 64 KiB under 4 GiB | 4 GiB | 4 GiB |
| Every end address is a non-zero i32 | Yes | Only for slices; end pointers in loops still wrap | No |
| Where it's enforced | the module's maximum memory, once | each slice birth | nowhere special |
| Cost to implement cleanly (Rust) | Lowest: one number in the memory declaration | Low | Hidden bugs at the edge |

**Recommendation: A.** One page is nothing against 4 GiB, and it removes the edge case everywhere at once.

```poll
id: mem-top
A: A module's memory stops one page short of 4 GiB (recommended)
B: Allow 4 GiB, and refuse an empty slice that would start at the very end
C: Leave it to the 64-bit extent checks
```

## 4. Calls back into the module from the host

`--checks none` refuses recursion in the module's own call graph (§5.12). But a host import can call an export while it runs, which is how callbacks work at FFI level 2, and that makes a cycle the compiler can't see. Natively, unbounded re-entry exhausts the native stack.

| | A. The embedder's to bound | B. Refuse re-entry under `--checks none` |
|---|---|---|
| Callbacks (an import calls an export) | work | trap, unless the embedder allows re-entry when building the library |
| Cost | none | a flag set and cleared on every export call |
| What the header says | the module's deepest call chain, and that re-entry is the host's to bound | the same, and which exports may be re-entered |
| Static cells (out-pointer cells, `mut` literals) and the allocator mid-call | a callback can overwrite them | safe: nothing re-enters unless allowed |
| Linear marks' analysis | assumes no re-entry it can't see | holds |
| Cost to implement cleanly (Rust) | Low: one number in the header | Low |

**Recommendation: B** (changed from A on 2026-12-08, after the review's second round). The case for A was that callbacks are the reason to re-enter. But a re-entering callback can also overwrite a static out-pointer cell, a `mut` literal or the allocator's top in the middle of the call it re-entered, and the linear-marks analysis assumes that can't happen. B makes the safe behaviour the default at the cost of a flag per export call, and lets the embedder allow re-entry when it builds the library (an option of `encantis lib`, not language syntax). The flag is per instance, and cleared when a trap unwinds. The header's call depth is an input to the embedder's stack budget, not a size: frame sizes depend on the C compiler. The other obligations are the same either way: one thread at a time on an instance, and addresses taken through the current memory base after it grows ([§5.15](../docs/design/type-system.md#515-after-the-fourth-review)).

```poll
id: embed-reentry
A: Re-entry from the host is the embedder's to bound; the header states the module's deepest call chain
B: Trap on re-entry under --checks none by default; the embedder can allow it when building the library (recommended)
```
