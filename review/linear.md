---
title: "Review: linear marks and regions"
description: Six open questions about a minimal linear type feature: operations, construction, keep, generics, regions and allocator-specific ordering.
---

# Linear marks and regions

**Linear values track obligations. Regions track lifetimes.** These are different problems. A mark is an obligation to restore an allocator's state, not ownership of every pointer allocated after it.

**Decided already** ([type-system.md §5.9](../docs/design/type-system.md#59-linear-types-allocator-marks-and-how-far-toward-regions)): linear types are in this release. A linear value lives only in registers, never in memory or a global. It cannot be copied or discarded; `defer` participates in checking every normal exit. Reading the allocator's top is `top_address()`, not taking a mark.

After discussion with ChatGPT on 2026-12-08, the owner asked to consider a smaller feature. The previously chosen `keep` parameter mode and static mark ordering are reopened below, not removed by this survey.

## A minimal first version

```ents
data space = mut [0:u8; 262144]
global top:u32 = 0

linear type Mark = u32

func take() -> Mark => Mark(top)

func release(m: Mark) {
  let Mark(at) = m
  assert at <= top
  top = at
}

func work() {
  let scope = take()
  defer release(scope)
  // Temporary allocations.
}

func leak(early: bool) {
  let scope = take()
  if early { return }             // error: scope is abandoned
  release(scope)
}

func twice() {
  let scope = take()
  release(scope)
  release(scope)                  // error: scope was already moved
}
```

This uses a relative offset in a bounded arena, so a mark is still one i32. An allocator using absolute boundaries across the full 4 GiB would need a u64 boundary.

The proposed core is three rules: **no copying, no discarding, no storage in memory.** Ordinary moves transfer the obligation; construction and destructuring are restricted to the declaring module. No implicit destructors, borrowing, region inference or linear generic parameters are needed.

Precisely: each live linear binding must be moved or consumed exactly once on every path that normally exits its scope. Returning a token transfers it to the caller; it does not fulfill the underlying obligation. Destructuring in the defining module consumes the wrapper, but the compiler does not prove that the implementation actually restores an allocator or closes a file. Traps and nontermination are not promises of eventual cleanup.

Register structs and tuples containing linear fields are themselves linear; the restriction applies transitively. For a small first implementation, move or destructure such aggregates as a whole rather than introduce partial moves. Overwriting a live linear binding is discarding it. A defer that consumes a token must prevent another move or consumption of that token before the deferred action runs.

**Monkey Fist** takes 111 marks and resets each one, 96 of them with `defer`. Its one global mark, `settled` in `weave.ents`, is only ever compared with the top of the stack, so it becomes `settled = top_address()` and needs no linear global.

There are precedents: Odin's temporary arena checkpoints and LLVM's stacksave/stackrestore use marks; Zig uses explicit defer, and Rust uses scoped allocation and lifetimes. Austral's linear resources and Move's non-copyable, non-droppable "hot potatoes" are closer to the obligation itself. Encantis need not implement a full ownership system to check this smaller property.

## 1. What can be done with a linear value?

An earlier draft let the declaring module treat a `Mark` as its `u32`, so even `m == x` used it up. Ownership, rather than the choice of operator, should determine consumption.

| | A. Moves and destructuring | B. Its own module sees the representation | C. Its own module is exempt |
|---|---|---|---|
| Owned value | moved or taken apart once | any use, operators included, uses it up | as A outside; unchecked inside |
| Operators | never, anywhere | in the declaring module | in the declaring module |
| Catches a forgotten mark inside its module | yes | yes | no |
| If keep is retained (question 3) | needs an explicit non-consuming observation rule | operators read without consuming | the same |

**Recommendation: A.** One rule everywhere. Operators apply to the plain representation, never to the linear wrapper. If keep is omitted, there is no distinction between consuming and non-consuming uses.

```poll
id: linear-ops
A: Moved, kept if keep is supported, or taken apart; operators never apply to a linear value (recommended)
B: In its own module a linear value is its representation, and any use uses it up
C: Its own module is exempt from the linear check
```

## 2. How does its module build one and take one apart?

| | A. Pattern | B. as | C. Keyword | D. Parameter pattern | E. Field expression |
|---|---|---|---|---|---|
| Build | Mark(x) | x as Mark | Mark(x) | Mark(x) | Mark(x) |
| Take apart | let Mark(x) = m | m as u32 | unmark m | func release(Mark(x)) | m.0, or a pattern |
| Additional mechanism | none beyond wrapper construction and patterns | consuming casts | keyword | patterns in parameter lists | consuming field access |

Construction and destructuring only work in the module that declares the type; elsewhere the type is opaque. A plain representation recovered by destructuring is an ordinary value.

**Recommendation: A.** Symmetric and explicit. A normal parameter followed by a destructuring statement suffices for `release` and `close`. Parameter patterns could be added when useful for ordinary types too; field access that consumes its receiver would introduce a new semantic rule.

```poll
id: linear-open
A: A pattern: build with Mark(x), take apart with let Mark(x) = m (recommended)
B: as: x as Mark, m as u32
C: A keyword: unmark m
D: A pattern, also allowed in a parameter list: func release(Mark(addr))
E: A pattern, plus m.0 as an expression
```

## 3. Do we need keep at all?

A `keep` parameter is meant to observe a linear value without consuming it. Under question 1's A, merely forwarding a kept value to another keep parameter is useless unless something can actually observe its representation.

The allocator's known non-consuming uses are reads of the top, now expressed by `top_address()`. A function that really needs to inspect a token can instead take it and return it alongside its result (the declaring module can unpack and reconstruct it).

| | A. Only on linear parameters | B. On any parameter | C. Omit keep |
|---|---|---|---|
| keep x: u32 | error | allowed, no effect | unavailable |
| Observing a linear value | special non-consuming inspection rule needed with 1A | the same | move in, return the token and result |
| Additional analysis | borrowed parameter must not be consumed, stored or escape | the same | none beyond ordinary moves |

**Recommendation: C.** Defer non-consuming parameters until a real use warrants them. In particular, do not introduce borrowing merely to inspect a mark when the current allocator already exposes the top separately.

```poll
id: linear-keep
A: Only on a parameter of a linear type
B: On any parameter, meaning nothing for others
C: Omit keep in this release; move and return the value if needed (recommended)
```

## 4. Linear types and generics

A generic that copies its T, such as Vec(T) or max(T, a, b), would duplicate a linear value. A linear value cannot be stored in an ordinary memory-backed container anyway.

| | A. Refused as a type argument | B. comptime T: linear type |
|---|---|---|
| A generic over linear values | none | possible, checked as linear in its body |
| Uses today | none | none |
| Cost | none | a new class and generic linearity checking |

**Recommendation: A.** Defer until there is a concrete use.

```poll
id: linear-generic
A: A linear type is never a type argument, for now (recommended)
B: Allowed where the parameter is declared comptime T: linear type
```

## 5. Regions: check pointers against the scope that frees them?

Linear tokens catch lost or duplicated obligations. They do not catch a pointer used after the reset that freed it:

```ents
func bad() -> [*]u32 {
  let scope = take()
  defer release(scope)
  let xs = bump(64) as [*]mut u32
  return xs
}
```

This is an allocator correctness bug; the separate memory-confinement rules still apply. A lexical escape check can reject this direct return, but following allocation through calls, aliases, aggregates and capacity-dependent vector growth is much harder.

| | A. Poisoning only | B. Lexical escape check | C. Inferred caller regions | D. Full regions |
|---|---|---|---|---|
| Mechanism | fill freed arena bytes in a checking mode | reject selected obvious local escapes, plus poisoning | track allocation regions through calls, plus poisoning | track pointer lifetimes |
| Direct return of a known temporary allocation | may expose misuse in tests | rejected | rejected | rejected |
| Escapes through memory | may expose misuse in tests | not generally caught | not generally caught | checked under full region rules |
| False positives | no static rejections | possible, e.g. assignment to a variable that is never used after reset | more, e.g. capacity-dependent growth | depends on the analysis |
| Compiler cost | low | flow and allocation-origin facts | interprocedural inference | substantial |

**Recommendation: A for this release.** Debug poisoning makes some bugs easier to find, but is not a detector or a safety guarantee: a poisoned value may remain valid, and the memory may be reused before the stale pointer is read. Defer lexical checks until their precise scope and interaction with allocation effects are understood.

```poll
id: regions
A: Poisoning in a checking mode only, as decided in §5.9 (recommended)
B: A lexical escape check, plus poisoning
C: Inferred caller regions, plus poisoning
D: Full regions
```

## 6. Must allocator mark ordering be checked statically?

Reopens the earlier `marks-order` decision on the [soundness review](soundness.md). Linearity and LIFO ordering are distinct: two file handles can be closed in either order; two nested marks for one bump allocator must be released newest first.

```ents
func bad_order() {
  let outer = take()
  let inner = take()
  release(outer)
  // New allocations can bring top above inner's saved offset.
  release(inner)
}
```

Both obligations are consumed exactly once, yet allocator discipline is violated. The assertion `at <= top` prevents moving the top forward, but does not establish LIFO ordering.

A move is also not a release:

```ents
func bad_transfer() -> Mark {
  let outer = take()
  defer release(outer)
  let inner = take()
  return inner
}
```

The returned mark is invalidated by the deferred outer release. A rule that merely forbids consuming an older mark while a newer local binding is live may miss this: the newer token was moved, not discharged. Multiple incoming marks and marks from different allocators pose additional questions.

| | A. Manual LIFO | B. Restricted static ordering | C. General static ordering |
|---|---|---|---|
| Linearity | checked | checked | checked |
| LIFO | allocator's documented contract | statically check a restricted mark discipline | track allocator identity and mark transfers across calls |
| Debug checking | optional allocator instrumentation | optional for what static rules cannot establish | optional |
| Runtime cost in ordinary builds | no additional ordering cost | none for statically proven ordering | none for statically proven ordering |
| Language/compiler complexity | no allocator-specific typing | special constraints on mark creation, transfer and discharge | interprocedural resource-order analysis |

**Recommendation: A for this release.** Keep exactly-once linearity independent of the allocator's LIFO protocol. Use `defer` in normal code, retain the bounds assertion, and optionally instrument the allocator in debugging builds. An exact debug LIFO checker would need checkpoint identities (not just offsets, since two marks may have the same offset); this is separate from the normal one-word representation.

If static ordering is important immediately, B is worth considering: explicitly restrict mark transfers and define which operations open or discharge the allocator's obligations, including deferred exits. Do not claim full LIFO checking from a rule that only observes local binding consumption.

```poll
id: marks-order-v2
A: LIFO is an allocator contract; enforce linearity only, with optional debug ordering checks (recommended)
B: Restricted static LIFO checking, with explicit restrictions on mark transfers
C: General static LIFO checking across calls, transfers and allocator identities
```

The proposed first version checks obligations, not resources. More precise resource protocols, borrowing, and regions can be considered independently when applications justify their cost.
