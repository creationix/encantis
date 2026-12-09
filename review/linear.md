---
title: "Review: linear marks and regions"
description: Minimal linear types and regions, decided on 2026-12-08; one question reopened: structural or opaque linear types.
---

# Linear marks and regions

**Decided by the owner on 2026-12-08,** recorded in [type-system.md §5.9](../docs/design/type-system.md#59-linear-types-allocator-marks-and-how-far-toward-regions): linear-ops A, linear-open A (replaced by question 7), linear-kind A (2026-12-09: structural), linear-keep C, linear-generic A, marks-order-v2 A. On regions the owner answered "not sure. I either want full regions or the most simple thing possible": this release has poisoning only, and whether full regions come later stays open. ChatGPT's review added the conformance details now in §5.9: no linear payloads in optionals or enums, no linear types at the host boundary, complete destructuring, and loops.

## 7. Reopened: structural or opaque linear types?

*Reopened by the owner on 2026-12-08,* after the [Monkey Fist gaps](gaps.md) found that an opaque `Mark` can't be named outside the module that declares it, since Encantis has no type imports. The owner's observation: we've been conflating two independent concepts.

- **Linearity:** a value can't be copied or discarded.
- **Opacity:** only the defining module can create or inspect a value's representation.

Neither requires the other. We already decided that the compiler doesn't need to understand allocator ordering or what a resource means; it may not need to understand resource identity either.

**A. Structural:** `linear` is a type qualifier, like `mut`.

```ents
type Mark = linear u32            // an alias: another module may declare the same

func mark() -> Mark => linear top // adds the obligation

func reset(m: Mark) {
  let at = consume m              // removes it, and gives the u32
  assert at <= top
  top = at
}
```

Under A, `linear` is a qualifier like `mut`: it changes what the compiler allows, not what is stored, so it is a keyword as `mut` is (`*mut T`). The details:
- **It belongs to the value's type, not the binding,** so the obligation travels through calls, returns and assignments. There is one spelling, `let scope = linear top`; no `let linear scope = top`.
- **No declaration is needed.** `func mark() -> linear u32` works as written; `type Mark = linear u32` is an ordinary alias, optional, for readability.
- **It stands in front of the whole type:** `linear u32`, and `linear *T` for a linear pointer, which stays in registers. `mut` qualifies what a pointer points at and sits inside it; `linear` qualifies the value itself.
- **Refused:** `*linear T` and `[]linear T`, since a linear value never lives in memory; `?linear T`, since no optional holds one; `linear linear T`.
- **`consume m` gives the plain type** (`u32` from a `linear u32`), and is an error on a value that isn't linear.
- **`consume` removes an explicit `linear` qualifier, never linearity inside a struct** (ChatGPT). A `(a: linear u32, b: linear u32)` is linear because its fields are, but `consume pair` is an error: it would discharge both obligations silently. Such a struct is taken apart completely, `let (a, b) = pair`, and each field is consumed on its own. `linear x` is an error on a value that already is.
- Unlike `mut`, which only removes a permission, `linear` adds a duty, which is why it needs the two operations `linear x` and `consume m`.

**B. Opaque, with keywords:** module-private identity, as decided, with keywords instead of a pattern.

```ents
linear type Mark = u32

func mark() -> Mark => seal top   // only in the declaring module

func reset(m: Mark) {
  let at = unseal m               // only in the declaring module
  assert at <= top
  top = at
}
```

**C. Opaque, with a pattern** (decided earlier as `linear-open` A): `Mark(top)` and `let Mark(at) = m`, only in the declaring module.

| Guarantee or cost | A. Structural | B. Opaque, keywords | C. Opaque, pattern |
|---|---|---|---|
| Can't accidentally copy, discard or store in memory | yes | yes | yes |
| Can't manufacture a token from an integer | no: anyone may write `linear x` | outside the defining module | outside the defining module |
| Can't consume without the library | no: anyone may write `consume m` | outside the defining module | outside the defining module |
| Two linear types of one representation (`Mark`, a future `Fd`) are interchangeable | yes | no | no |
| Nominal type identity | not needed | needed | needed |
| Type imports ([gaps question 1](gaps.md)) | not needed | needed | needed |
| Take apart inline | `consume m` is an expression | `unseal m` | a `let` pattern only |

**Recommendation: A.** It's the smallest feature that catches what linearity is for, forgotten and doubled resets, and it's orthogonal: opacity can come later as its own feature, for ordinary types too, and nominal identity is what [brands](brands.md) would provide. These are three independent properties: **linearity** (no copy, no discard), **identity** (a `Mark` is not an `Fd`, which a brand gives) and **opacity** (only one module builds or inspects one). A brand plus `linear` gives a token that can't be mixed up with another kind, but anyone can still make a brand with `as`; restricting construction is opacity, a separate feature. None is designed around another. (Corrected after ChatGPT's review.) What A gives up is deliberate misuse (`linear 5`, `consume m` outside the library), and Encantis already trusts programmers with allocator protocols. The other decisions on this page stand: operators never apply (`consume` is how to reach the representation), no `keep`, not a type argument, newest-first release as the allocator's contract, and the library's `keep(m)` and `rewind(m) -> Mark`.

```poll
id: linear-kind
A: Structural: a linear qualifier, built with linear x and taken apart with consume m, anywhere (recommended)
B: Opaque, with seal and unseal in the declaring module, and type imports
C: Opaque, with Mark(x) and let Mark(x) = m in the declaring module, and type imports (as decided)
```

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

**A lifetime is not an ownership rule.** Encantis can let any number of pointers alias the same allocation, including writable pointers, while still diagnosing access after that allocation has expired. No exclusive borrowing is needed.

Linear tokens catch lost or duplicated obligations. They do not catch a pointer used after the reset that freed it:

```ents
func bad() -> []u32 {
  let scope = take()
  defer release(scope)
  let xs = alloc(u32, 64)
  return xs
}
```

This is an allocator correctness bug; the separate memory-confinement rules still apply.

### Region facts, not region types

The smallest useful addition (E) is an experimental local diagnostic, independent of the type system. The compiler recognizes particular allocator operations and remembers the origin of the pointers and slices they produce. These facts propagate through local copies, slicing, type views, derived addresses and register aggregates.

```ents
let scope = take()
let xs = alloc(u32, 100)
let ys = xs[10..]
release(scope)
consume(ys)                     // diagnostic: known expired allocation
```

It can also report a return of known temporary storage when a deferred release runs before the return reaches its caller. A pointer assigned to an earlier binding is not necessarily an error: the question is whether that value is used or escapes after its allocation expires.

This is a flow fact alongside integer range facts, not a new kind of pointer. It changes neither representation nor ABI. The initial implementation can recognize the standard bump allocator's take, alloc and release operations; arbitrary library implementations are not understood just because their tokens are linear.

The limits matter:

- Facts track a particular allocation and checkpoint, not merely the spelling of a local variable. Copies and token moves preserve identity; loops and control-flow joins must distinguish dynamic instances or conservatively lose precision.
- With manual LIFO (question 6 A), do not assume that releasing one mark leaves newer allocations alive. A rewind invalidates the allocations it actually discards, including inner ones. For a minimal analysis, concentrate on locally evident, well-nested uses; treat unrecognized resets, mark transfers and allocator effects conservatively.
- A call may allocate, reset or retain a pointer. Without an understood effect or contract, its relevant results and side effects are unknown. Pointers recovered from memory and arbitrary integer conversions can also lose their known origin.
- Report only definite local errors as such; possible escapes can be warnings. Lack of a diagnostic is not proof of lifetime safety. Poisoning remains a separate testing aid.

### Lexical regions without a borrow checker

A stronger but still restricted design (F) would use well-nested lexical regions and an explicit non-escape contract at call boundaries. The following syntax is illustrative, not a separate syntax decision:

```ents
func solve(input: []Pt, output: []mut Pt) -> u32 {
  let scope = take()
  defer release(scope)
  let scratch = alloc(Pt, 1024)
  // Read input, use scratch, write results into output.
  // Return the number of results, not a pointer into scratch.
  ...
}
```

A future `region { ... }` block could express the same lifetime and lower to a mark and deferred reset. Neither new block syntax nor a new pointer representation is needed for E.

A scoped parameter could allow temporary storage to cross a function boundary without transferring its lifetime:

```ents
func sort(scoped xs: []mut u32) {
  ...
}
```

The contract is that the callee cannot retain the pointer beyond the call, not that it has exclusive access. For a sound restricted design, it must also apply to derived pointers, aggregates, stores into longer-lived memory, integer casts, and onward calls (including host calls). The callee must not invalidate the caller's allocation while it is using it. Initially one could forbid storing regional pointers in memory or passing them to functions without compatible contracts; this would reject some correct programs.

Cyclone demonstrated that region-based lifetime checking can be independent of unique ownership, but its general system needed region polymorphism, subtyping and effects. Encantis can stop short of that: its confinement guarantees do not depend on lifetime analysis.

This is especially useful for nested game and solver arenas: persistent game data, level geometry, search state, and per-iteration scratch. The typical pattern is to reserve outputs in the caller's arena before opening a temporary region. Capacity-dependent growth of an outer vector inside a temporary region is harder to prove: growing it may move its buffer into storage that will be reset. A local diagnostic can leave such cases unknown rather than require region parameters throughout the program.

### How far should this release go?

| | A. Poisoning only | B. Lexical escape check | C. Inferred caller regions | D. Full regions | E. Local diagnostics | F. Restricted scoped contracts |
|---|---|---|---|---|---|---|
| Mechanism | fill freed arena bytes | reject selected obvious local escapes | track allocation regions through calls | track lifetimes generally | track known allocation origins and expiry in local flow | lexical regions and checked non-escape contracts |
| Direct return of a known temporary allocation | may expose later misuse | rejected | rejected | rejected | diagnosed where origin and reset are known | rejected |
| Local use after reset | may expose misuse | depends on escape rule | checked where inferred | checked | diagnosed when known | checked under the restricted rules |
| Escapes through memory | may expose misuse | not generally caught | not generally caught | checked | not generally caught | restrict or forbid |
| Pointer aliasing | unrestricted | unrestricted | unrestricted | depends on design | unrestricted | unrestricted within lifetime |
| New annotations | none | none | none or inferred effects | region parameters | none | scoped contracts, possibly region declarations |
| Static guarantee | none | limited local rule | partial | depends on full system | no general guarantee | only within the defined restrictions |
| Cost to compiler | low | local flow and origins | interprocedural inference | substantial | bounded local analysis | moderate, plus escape/effect checking |

All choices may use debug poisoning. Poisoning makes some bugs easier to find but is not a reliable detector: poisoned bytes may still be valid and the memory may already have been reused.

**Recommendation: E, experimentally, with A as the minimal baseline.** Keep the linear core tiny. Start with known allocation origins, local aliases, direct returns across deferred resets, and definite uses after rewind. No new syntax, region parameters, borrow checker, or runtime representation changes. If even this diagnostic complicates the first compiler, A is a good release choice. Consider F only when real code demonstrates a need for stronger cross-function guarantees.

**What E needs from the compiler, and when** (Claude, 2026-12-08). E's facts start where memory is allocated, so the compiler must know which calls allocate and which calls rewind:
- **Without new syntax, that knowledge has to come from somewhere.** If the compiler recognizes `lib/stack.ents`'s functions by name, it is the "magic" the design avoids: a library the compiler secretly understands, and a second allocator gets no diagnostics. The principled source is typed allocation, `alloc(T, n)` (§5.12, S2): once allocation is part of the language, its origin is a fact like any other. *Corrected after ChatGPT's review:* a rewind must be part of the language too. A linear type's construction and destructuring don't open or close a region: a module may take a `Mark` apart without rewinding anything.
- **Typed `alloc` is deferred to the Rust compiler** (#394's scope). So E fits that compiler, not this release, unless this release teaches the TypeScript compiler `lib/stack.ents` by name as a stopgap.
- **Calls are the main source of "unknown".** The inferred `allocates` and `writes` effects (§5.11, E1) say whether a callee may allocate or rewind, which keeps E's answers definite more often without annotations.
- **Warnings exist:** the checker already reports non-blocking warnings, so "possible escape" has somewhere to go.

So a vote for E is a vote for the design; for this release, the practical choice is A, with E arriving with typed allocation.

The three layers remain independent:

- Linearity: was the obligation moved or consumed exactly once?
- Regions: is this allocation still alive?
- Confinement: is this access inside linear memory?

```poll
id: regions
A: Poisoning in a checking mode only, as decided in §5.9
B: A lexical escape check, plus poisoning
C: Inferred caller regions, plus poisoning
D: Full regions
E: Experimental local allocation-origin and expiry diagnostics, with no new syntax or general lifetime guarantee, plus poisoning (recommended)
F: Restricted lexical regions and checked non-escaping scoped parameters, without exclusive borrowing, plus poisoning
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
