---
title: "Review: linear marks and regions"
description: Five open questions about linear types (how a linear value is read, built and taken apart, and generics) and whether Encantis should check pointers against the scopes that free them.
---

# Linear marks and regions

**Decided already** ([type-system.md §5.9](../docs/design/type-system.md#59-linear-types-allocator-marks-and-how-far-toward-regions)): a type can be declared `linear`, and each value of it must be used exactly once on every path. The bump stack's `Mark` is one. It lives only in registers, never in memory or a global; `defer` counts on every exit; marks are used up in the order taken, checked at compile time; a `keep` parameter reads one without using it up; reading the top of the stack is `top_address() -> u32`, not a mark. It costs nothing at run time: a `Mark` is an `i32` in wasm, and all of the checking is at compile time. In this release by the owner's choice (2026-12-08).

Here it is with the allocator inline, no library, using the recommended answers below:

```ents
data space = mut [0:u8; 262144]
global top:u32 = 0

linear type Mark = u32

func take() -> Mark => Mark((space as u32) + top)   // build one (question 2)

func release(m: Mark) {
  let Mark(addr) = m              // take it apart: uses m up (question 2)
  let at = addr - (space as u32)
  assert at <= top
  top = at
}

func sum_squares(n: u32) -> u32 {
  let scope = take()
  defer release(scope)            // uses scope on every way out
  let xs = bump(n * 4) as [*]mut u32
  for i in 0..n { xs[i] = i * i }
  ...
}

func leak(early: bool) {
  let scope = take()
  if early { return }             // error: `scope` is never used on the path through `return`
  release(scope)
}

func twice() {
  let scope = take()
  release(scope)
  release(scope)                  // error: `scope` was used up at line 3
}
```

**Monkey Fist** takes 111 marks and resets each one, 96 of them with `defer`. Its one global mark, `settled` in `weave.ents`, is only ever compared with the top of the stack, so it becomes `settled = top_address()` and needs no linear global.

## 1. What can be done with a linear value?

An earlier draft let the declaring module treat a `Mark` as its `u32`, so `m - base` used `m` up. Then `m == x` would too, while inside a `keep` function `m == x` wouldn't: the owner found that arbitrary. The rule should depend on ownership, not on the operation.

| | A. Moved, kept or taken apart: no operators | B. Its own module sees the representation | C. Its own module is exempt |
|---|---|---|---|
| Owned value (`let`, parameter, result) | moved (passed, returned, stored in a register struct) or taken apart once | any use, operators included, uses it up | as A outside; unchecked inside |
| `keep` parameter | passed on to another `keep` parameter; never used up | read with any operator; never used up | the same |
| Operators | never, anywhere | in the declaring module | in the declaring module |
| Catches a forgotten mark in the declaring module | yes | yes | no |
| `lib/stack.ents` | `let Mark(addr) = m` once in `release` | unchanged arithmetic | unchanged |

**Recommendation: A.** One rule everywhere: a linear value is only ever moved, kept, or taken apart by its own module, which turns it into its plain representation. Operators apply to the representation, never to the linear value, so there's nothing to remember about which ones use it up.

```poll
id: linear-ops
A: Moved, kept or taken apart; operators never apply to a linear value (recommended)
B: In its own module a linear value is its representation, and any use uses it up
C: Its own module is exempt from the linear check
```

## 2. How does its module build one and take one apart?

| | A. Pattern | B. `as` | C. A keyword |
|---|---|---|---|
| Build | `Mark(x)` | `x as Mark` | `Mark(x)` |
| Take apart | `let Mark(x) = m` | `m as u32` | `unmark m` |
| New syntax | none: the same as an enum payload, `if let Rgb(r, g, b) = c` | none | a keyword |
| Fits other linear types | yes, `File(fd)` | yes | the name fits marks only |
| Reads as | the language | a cast, which the owner calls a red flag for ordinary use | the language |
| Also answers | the open `brand-make` question, when brands return: `RopeId(7)`, `let RopeId(n) = id` | | |

Both only work in the module that declares the type; elsewhere the type is opaque.

**Recommendation: A, or D.** It is symmetric, needs nothing new, and is how a wrapped value already comes out of an enum.

**An inline form.** Building is already an expression, `Mark(x)`. Taking apart is a statement, `let Mark(x) = m`. The owner leans to the pattern, and asked for an expression form of taking apart (noting it would be `as` by another name). Two candidates:
- **A pattern in the parameter list,** `func release(Mark(addr)) { ... }`. The pattern names the type, so the parameter's type is written by it. Where a linear value is taken apart is almost always the one function that ends it (`release`, `close`), so this covers the real use with no new expression. It's still a pattern, not a cast.
- **Field access, `m.0`,** treating `Mark` as a one-field tuple. It's an expression anywhere, but it is `as` in disguise, and a field read that uses up its value is new: `p.x` never consumes anything today.

```ents
func release(Mark(addr)) {        // D: takes the Mark apart where it arrives
  let at = addr - (space as u32)
  assert at <= top
  top = at
}
```

```poll
id: linear-open
A: A pattern: build with Mark(x), take apart with let Mark(x) = m
B: as: x as Mark, m as u32
C: A keyword: unmark m
D: A pattern, also allowed in a parameter list: func release(Mark(addr)) (recommended)
E: A pattern, plus m.0 as an expression
```

## 3. Where can `keep` be written?

`func same(keep a: Mark, b: Mark) -> bool` reads `a` without using it up. On a parameter of any other type, `keep` would change nothing: ordinary values are copied.

| | A. Only on a linear type | B. On any parameter |
|---|---|---|
| `keep x: u32` | error: nothing to keep | allowed, means nothing |
| In a generic, `keep x: T` | only with `comptime T: linear type` (question 4) | allowed |
| Simple to explain | one meaning | a word that sometimes does nothing |

**Recommendation: A.**

```poll
id: linear-keep
A: Only on a parameter of a linear type (recommended)
B: On any parameter, meaning nothing for others
```

## 4. Linear types and generics

A generic that copies its `T`, such as `Vec(T)` or `max(T, a, b)`, would duplicate a linear value. Since a linear value never lives in memory, no container could hold one anyway.

| | A. Refused as a type argument | B. `comptime T: linear type` |
|---|---|---|
| `max(Mark, a, b)` | error | error unless `max` declares `T: linear type` |
| A generic over linear values | none | possible, checked as linear in its body |
| Uses today | none | none |
| Cost | none | a class, and the linear check on generic bodies |

**Recommendation: A** for this release. Nothing needs a generic over linear values, and B can be added later without breaking anything.

```poll
id: linear-generic
A: A linear type is never a type argument, for now (recommended)
B: Allowed where the parameter is declared comptime T: linear type
```

## 5. Regions: check pointers against the scope that frees them?

Linear marks catch a mark leaked, reset twice, or reset out of order. They don't catch **a pointer used after the reset that freed it**:

```ents
func bad() -> [*]u32 {
  let scope = take()
  defer release(scope)
  let xs = bump(64) as [*]mut u32
  return xs                       // accepted: scope is used once, but xs is freed on the way out
}
```

Wasm keeps this inside linear memory, so it's a correctness bug, not a security hole. Monkey Fist has 970 functions; 192 take a mark, and 46 of those return a pointer or a slice, which must be allocated *before* the mark (as `guide`'s `moves` is). Full regions were ruled out in §5.9 ("full rust semantics are overkill"); these are the levels below them.

| | A. Poisoning only | B. Lexical escape check | C. Inferred caller regions | D. Full regions |
|---|---|---|---|---|
| What it is | a `--checks` mode that fills freed stack memory, so a use after reset fails in tests | a value allocated after a mark the function resets can't be returned, or assigned to a variable declared before the mark | B, plus each allocating function's results are inferred to live in its caller's innermost region | each pointer carries a region, in signatures and fields, Rust-style |
| Catches `return xs` above | in tests, if the path runs | yes, at compile time | yes | yes |
| Catches a pointer written into memory that outlives the scope | in tests | no | no | yes |
| Annotations | none | none | none | regions in signatures |
| Refuses correct code | never | rarely: only a pointer from after the mark kept past the reset, which is always the bug | `push` that may grow inside a scope, like `guide`'s, unless split into a growing and a never-growing form | the same, and more |
| Compiler cost | small | one more flow fact in the linear pass | inference across calls | Rust's lifetime system |
| Strength | testing aid | a sound check for locals, not for memory | more, still not memory | sound |

**Recommendation: B, with A.** It needs no annotations, uses the flow pass linear marks add, and catches the common mistake at compile time. What it misses, pointers written into memory, the poisoning mode catches in tests. C and D refuse Monkey Fist's correct capacity-based pushes. B could come after this release, since it breaks no correct code.

```poll
id: regions
A: Poisoning in a checking mode only, as decided in §5.9
B: A lexical escape check, plus poisoning (recommended)
C: Inferred caller regions, plus poisoning
D: Full regions
```
