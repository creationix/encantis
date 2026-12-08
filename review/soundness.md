---
title: "Review: inference and soundness (decided)"
description: Decisions from the fourth review of the Encantis type system, on variable flow, allocator marks and calls back from the host.
---

# Inference and soundness

*Decided by the owner on 2026-12-08. The questions came from the fourth review (ChatGPT, sent as an [agent report](agents.md)); the rules are in [type-system.md §5.15](../docs/design/type-system.md#515-after-the-fourth-review).*

- **Upper bounds flow back through copies** (`types-flow` A). In `let t = 0; t += x; let r = t; return r` with `-> i32`, `t` is an `i32`: naming an intermediate value doesn't change arithmetic. Bounds never flow back through an operator, and a typed binding is a boundary.
- **Replaced (2026-12-08)** by `marks-order-v2` A on the [linear review](linear.md): newest-first release is the allocator's contract, since a mark returned while an older one is reset by `defer` escapes any rule about one function's marks.
- **Marks are used up in the order they were taken** (`marks-order` A). Resetting, passing or returning a mark while a newer mark of the same function is live is an error. A mark that comes in as a parameter is older than any the body takes. No run-time cost.
- **Re-entry from the host traps under `--checks none`** (`embed-reentry` B), unless the embedder allows it when building the library. A callback re-entering the module mid-call could otherwise overwrite a static out-cell or the allocator's top under the call it interrupted. The flag is per instance and cleared when a trap unwinds.
- **The top of memory and address 0** moved to their own page, [addresses and memory](memory.md): the owner wants every address usable (the old `mem-top` question's vote was "other", for that reason).
