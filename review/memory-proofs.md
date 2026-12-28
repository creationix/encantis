---
title: "Review: proofs and memory safety (decided)"
description: Eight proposals to change the language, decided on 2026-12-28, from comparing Encantis with Blood and from Monkey Fist's unchecked indexes, each with what it costs and what works today.
---

# Proofs and memory safety

**Decided by the owner on 2026-12-28:** `proofs-combine` B, `tests-check-casts` B, `pointer-bound` A, `facts-across-calls` A, `range-checked-cast` A, `tests-parameters` A, `return-freed-memory` A, `linear-when` A, changed later that day to not scheduled (question 8). On returning freed memory the owner wrote: "Yes, later let's see what we can do here". Recorded in [type-system.md §5.22](../docs/design/type-system.md#522-proofs-and-memory-safety). The second is in the compiler; the first is made in the Rust one.

**What the votes don't show.** Four coding agents voted too, and when the owner decided, all five voters had chosen the recommendation on every question. The page marked its own preference and argued for it, so that agreement says little. The agents' reports say more. They found what the page had wrong or left out, and those points are added below, each marked *After the vote*. The owner confirmed question 1 after seeing them. One agent has since changed its vote on question 8, as that question says.

On 27 and 28 December 2026 several agents compared Encantis with [Blood](https://github.com/anomalyco/blood), counted the indexes [Monkey Fist](https://monkey-fist.creationix.com/web/) leaves unchecked, and filed what they'd change. Together they make eight proposals to change the language. This page asks about each one.

**The recommendation is to take two of the eight:** facts that combine (question 1) and casts checked in tests (question 2). Most of the others ask for a new form where one that exists already compiles to the same bytes or fewer.

Sizes are whole release modules with 0.9.1, unless a line says otherwise. Counts are of Monkey Fist's source outside its tests, at `3ca9232`.

| | Proposal | New syntax | Real uses | Recommended |
|---|---|---|---|---|
| 1 | Two facts combine | none | 3 sites, `lib/text.ents`, `lib/set.ents` | **yes** |
| 2 | Tests check `as u32#N` | none | 3 casts, 1 of them in Monkey Fist | **yes** |
| 3 | A bound on a raw pointer | `bound by` | 64 fields, 21 vectors | no: a slice does it |
| 4 | Facts across a call | `requires`, `ensures` | 7 sites | no |
| 5 | A checked way into a range | a cast that can fail | none named | no: a comparison does it |
| 6 | Tests with parameters | a parameter list | none named | no: a loop does it |
| 7 | Refuse returning freed memory | words on the allocator, or a block | 16 of 65 scopes to try it on | not now |
| 8 | Linear marks | `linear`, `consume` | 65 scopes | later, as decided (*after the vote:* not scheduled) |

## 1. Do two facts combine?

*Issues [#790](https://github.com/creationix/encantis/issues/790), [#818](https://github.com/creationix/encantis/issues/818) and [#789](https://github.com/creationix/encantis/issues/789).*

**Today** the reference says no: "Nor are two facts put together, but through a number." So these are refused, though each index is in range:

```ents
return false when a.len != b.len
for i, c in a { return false when c != b[i] }     // i < a.len, and a.len == b.len

for k in min(count, xs.len) { total += xs[k] }    // min is at most xs.len
```

What code writes instead either pays for a check that can't fail, or checks nothing:

| | Refused form, written another way | Unchecked, with `.ptr` |
|---|---|---|
| Comparing two slices | `b[i] ?? 0`, 183 bytes | 166 bytes |
| The loop over `min` | `xs[..min(count, xs.len)] ?? &[]`, 155 bytes | 147 bytes |

**The rule would be one sentence:** from `a <= b` and `b <= c`, `a <= c`, and `min(a, b)` is at most each of them. It replaces the sentence that rules it out. With a draft of each half, both examples compile to the same WAT as the unchecked column.

An insertion sort is another rule. Its index starts in range and only goes down, so the checker has to know that a loop's `j -= 1`, after `j > 0`, keeps what `j` was below. The sort is 212 bytes with `.ptr` and 228 with checks.

| | A. Keep it | B. Facts combine | C. B, and an index that only goes down |
|---|---|---|---|
| Accepts | nothing new | #790, #818 | #789 too |
| Rules in the reference | one that says no | one that says yes | two |
| Cost to implement | none | small: unfinished drafts of each half add 38 and 28 lines to the checker | more: a fact has to survive a write in a loop; the draft doesn't work yet |
| Monkey Fist | 4 sites stay unchecked | 3 become proven | 4 |

*After the vote:* the table above overstated what A costs. The comparison of two slices has a form that is proven today and compiles to the unchecked module, 166 bytes, byte for byte (Claude Code Fable 5.2):

```ents
return false when a.len != b.len
let bb = b[..a.len]                               // proven by the line above
for i, c in a { return false when c != bb[i] }
```

The same agent found one for a walk from the end of a slice, at 136 bytes, the size with `xs.ptr[i]`:

```ents
let rest = xs
while rest.len > 0 {
  t = t * 3 + rest[rest.len - 1]
  rest = rest[..rest.len - 1]
}
```

The loop over `min` has one nearer than the table's, proven today as it has no index to check: 151 bytes, against 155 for the checked range and 147 unchecked (GLM-5.4 opencode):

```ents
for k, x in xs {
  break when k >= count
  t += x
}
```

This note first said that the loop over `min` and the insertion sort have no proven form at the unchecked size. ChatGPT said that every example has one, and both do (Claude Code Fable 5.2). A `while` with both bounds is 143 bytes, 4 fewer than unchecked. It compares twice on each pass, where the `min` is worked out once:

```ents
let k = 0:u32
while k < count && k < xs.len {
  t += xs[k]
  k += 1
}
```

The sort is proven with a slice that shrinks and a pointer to the hole, in 206 bytes against 212 with `.ptr`:

```ents
for i in xs.len {
  let x = xs[i]
  let hole = &xs[i]
  let w = xs[..i]
  while w.len > 0 && w[w.len - 1] > x {
    hole.* = w[w.len - 1]
    hole = &w[w.len - 1]
    w = w[..w.len - 1]
  }
  hole.* = x
}
```

So every example here has a proven form today, at the unchecked size or smaller, and by these forms none of Monkey Fist's 4 sites has to stay unchecked for bytes, though they weren't tried there. The rule is for code that reads as you'd write it, and not for bytes. An index that only goes down (C) has no example left that needs it.

Codex found that the rule also changes a result. A range that becomes proven is the plain pair, so an empty one at address 0, given as a `?[]T`, is none where a checked one was present. That is the corner reference [4.8](../docs/encantis.md#48-slicerange-syntax) already has for every proven range, accepted in [#764](https://github.com/creationix/encantis/issues/764).

*Later the same day* the owner decided that it is made in the Rust compiler alone. The drafts for the TypeScript one add 66 lines or more to a checker that is being replaced, and what they save is mostly one line at three sites.

**Recommendation: B.** It's a simpler rule than today's, and gives the module you'd write by hand with the index proven. C can wait for the Rust checker, for one site and `lib/sort.ents`.

```poll
id: proofs-combine
A: Keep it: two facts are never put together
B: Facts combine, and min is at most each of its operands (recommended)
C: B, and an index that only goes down keeps its bound
```

## 2. Do tests check a cast to a range?

*Issue [#800](https://github.com/creationix/encantis/issues/800).*

**Today** `x as u32#4` is a promise that nothing checks. A wrong one takes the check off an index, and this test passes, having read past the table:

```ents
data table = [10:u32, 20, 30, 40]
func pick(x: u32) -> u32 => table[x as u32#4]

test "out of range" {
  let n = 9:u32
  assert pick(n) != 12345
}
```

**The change:** `encantis test` compiles the cast as `assert x < 4` and then the cast, so a wrong promise fails the test at its line. No other build changes by a byte.

| | A. Unchecked everywhere | B. Checked in every test | C. Checked when a test asks |
|---|---|---|---|
| A wrong promise is found | never | when a test reaches it | when the test remembered to ask |
| Release build | the same | the same | the same |
| A test build traps where the module doesn't | no | yes, at a broken promise | on request |
| Cost to implement | none | small: one `assert` in test builds | small, and an option |

**Recommendation: B.** A cast is the one hole in ranges that nothing can find today. The cast from an integer to a plain pointer has the same promise, that it isn't 0, and would be checked the same way.

```poll
id: tests-check-casts
A: A cast to a range is unchecked everywhere, as today
B: encantis test checks every one (recommended)
C: A test asks for the check
```

## 3. Does a raw pointer need a bound?

*Issue [#816](https://github.com/creationix/encantis/issues/816), and the design note on the [pointer-facts branch](https://encantis---pointer-facts.revision.site/docs/design/pointer-facts).*

Monkey Fist's boards hold tables as `[*]mut i32` fields, with one count for all of them in the field `n`. 64 indexes into those are unchecked. The proposal states the bound as a fact that stores nothing:

```ents
let offsets = b.offsets bound by b.n as u32        // proposed
```

**A slice in a local already does this.** The compiler keeps no length that nothing reads:

```ents
let n = b.n as u32
let offsets = b.offsets[0..n]                      // today
for i in n { if offsets[i] >= 0 { offsets[i] += lens[i] } }
```

| Release module | Raw pointer | Slice in a local |
|---|---|---|
| Fill one table | 115 bytes | 115 bytes |
| Fill two tables | 137 bytes | 137 bytes |
| The loop above | 147 bytes, or 142 reading the fields again on each pass | 147 bytes |
| `slide_to` from `hex.ents`, on its own | 238 bytes as written, 227 with its two comparisons made one | 227 bytes |

The loops that store were refused until [#821](https://github.com/creationix/encantis/issues/821), a bug found while measuring this; its fix is [#822](https://github.com/creationix/encantis/pull/822), and the slice column is measured with it. In both forms the count is the program's word and nothing checks it.

What the slice doesn't cover well is a vector that grows while a loop reads it (some of the 21 `queue.ptr[q]` sites). There the slice has to be made again on each pass, for 9 bytes in the loop I tried (185 against 176).

| | A. Nothing new | B. `bound by` on a `let` | C. `bound by` on a struct's field |
|---|---|---|---|
| The 64 field indexes | provable with a slice in a local | provable | provable, stated once per struct |
| Vectors that grow | 9 bytes, or unchecked | the fact ends at each push, so stated again | the same |
| New syntax | none | one word | one word, and a relation inside a type |
| Cost to implement | none | moderate | high: constructors must prove it, and any write of `n` ends it |

**Recommendation: A,** and show the slice form in the guide.

```poll
id: pointer-bound
A: Nothing new: take a slice in a local (recommended)
B: A bound on a let
C: A bound on a struct's field
```

## 4. Do facts cross a call?

*Issues [#793](https://github.com/creationix/encantis/issues/793) and [#817](https://github.com/creationix/encantis/issues/817).*

A helper can't rely on what its caller proved, and a caller can't rely on what a function's result is known to be:

```ents
func get(xs: []u32, i: u32) -> u32 requires i < xs.len => xs[i]
func below(r: *mut Rng, n: u32) -> (k: u32) ensures k < n { ... }
```

**Today** the check is written again. In a loop that calls `get`, the `assert` makes the module 145 bytes against 136 unchecked. For an element at random it's 129 bytes with an `assert`, 131 with `??`, and 118 unchecked.

Monkey Fist has 5 sites for `requires` and 2 for `ensures`.

| | A. Neither | B. `requires` only | C. Both |
|---|---|---|---|
| Saves | nothing | 9 bytes in the example | 9 and 11 bytes in the examples |
| Sites | 7 stay unchecked, or pay for a check | 5, if their callers can prove it | 7 |
| New syntax | none | one keyword | two |
| New questions | none | exports, function values, comptime function parameters | the same, and every `return` has to prove it |
| Cost to implement | none | moderate | higher |

**Recommendation: A.** It's two keywords, and rules for every place a function's type is written, for 7 sites. If more programs need it, both belong in one design for the Rust checker, on top of question 1.

```poll
id: facts-across-calls
A: Neither (recommended)
B: requires only
C: requires and ensures, designed together for the Rust checker
```

## 5. Does a range need a checked way in?

*Issue [#805](https://github.com/creationix/encantis/issues/805).*

The proposal is a cast that gives a ranged value or none, for a number from outside:

```ents
let m = input within u32#12        // proposed: ?u32#12
```

**Today** a comparison does it. Inside the `if`, `x` is a `u32#12` and the index is a plain load:

```ents
if x < 12 { return table[x] }
return 0
```

The proposal also needs something the language doesn't have. A number has no none, since every bit pattern is a value, so `?u32#12` isn't a type.

*After the vote:* the reason given is wrong for a ranged number (ChatGPT). Every bit pattern of a `u32` is a value, but a `u32#12` uses 12 of them and has the others to spare. What stands is that only a pointer and a slice can be optional, with address 0 as none. An optional number would be a new kind of optional: a none to choose for each range, and none to be had for a number that fills its register.

| | A. Nothing new | B. A cast that gives a value or none | C. A cast that traps |
|---|---|---|---|
| Expected bad input | `if x < 12 { ... }` | `if let m = ...` | not covered |
| New in the language | nothing | a form, and optional numbers | a form equal to `assert x < 12` |
| Cost to implement | none | high: optional numbers touch every optional rule | small |

**Recommendation: A.**

```poll
id: range-checked-cast
A: Nothing new: compare it (recommended)
B: A cast that gives a value or none
C: A cast that traps
```

## 6. Do tests take parameters?

*Issue [#794](https://github.com/creationix/encantis/issues/794).*

```ents
test "every row fits on the pages" (rows: u32#1000) {        // proposed
  assert page_count(rows) * 25 >= rows
}

test "every row fits on the pages" {                         // today
  for rows in 1000 { assert page_count(rows) * 25 >= rows }
}
```

A loop already tries every value of a small type. What it lacks is a sample of a large type, and a failure that names the smallest bad input.

| | A. Nothing new | B. Every value of a small type | C. B, and samples of large ones, shrunk |
|---|---|---|---|
| Small types | a loop | a parameter | a parameter |
| Large types | a loop over a random generator | refused | sampled from a fixed seed |
| A failure names the input | no | yes | yes, the smallest found |
| Cost to implement | none | moderate, in the test host | high: generators and shrinking |

*After the vote:* part of what the loop lacks can be had with no new form. A test build already calls the host at a failing `assert` (`test.__assert_fail`, given the place), so it could be given the two values the `assert` compared as well. That names the input where the input is one of them, as `rows` is here; a counter the `assert` doesn't compare can't be had that way. Today it gives the line only.

**Recommendation: A.** B adds a form for what a loop does. C is the useful half and is a project of its own.

```poll
id: tests-parameters
A: Nothing new: write the loop (recommended)
B: A parameter tries every value of a small type
C: B, and large types are sampled and shrunk
```

## 7. Is returning freed memory an error?

*Issues [#792](https://github.com/creationix/encantis/issues/792) and [#806](https://github.com/creationix/encantis/issues/806).*

```ents
func twos(n: u32) -> []u32 {
  let scope = mark()
  defer reset(scope)
  let xs = alloc_n(u32, n)
  xs[..] = 2
  return xs                 // freed by the defer
}
```

**Today** this compiles, and `checks_on()` finds it when a test runs it. Blood refuses it where it's written. The owner decided against a partial check in December: "I either want full regions or the most simple thing possible" ([linear marks and regions](linear.md)).

#806 offers a rule for any such check: *refuse only what is certainly wrong, never what can't be proven.* It needs no way out for correct code, since it refuses none.

| | A. Leave it to `checks_on()` | B. The allocator's signatures say it | C. A block for a scope |
|---|---|---|---|
| Finds `twos` | when a test runs it, unless the memory was used again | when it compiles | when it compiles |
| Finds a container that grew in the scope ([#796](https://github.com/creationix/encantis/issues/796)) | the same | no | no |
| New syntax | none | one or two words, in the allocator only | a block, with one allocator built in |
| Refuses right code | never | never, if it keeps to #806's rule | could |
| Cost to implement | none | high: a fact per pointer in each result, through every call | high |

*After the vote:* "when a test runs it" says more than `checks_on()` does (ChatGPT). Under `checks_on()` a test that calls `twos(3)` and asserts its length passes, and so does one that adds up what it returned and asserts the sum isn't 0. A test fails only where it compares what it reads with what should be there, as `assert (xs[0] ?? 0) == 2` does.

Read as a rule for every later check, #806 would also rule out full regions, which the owner had kept open. So it is adopted as the bar a partial check has to pass, and says nothing of full regions.

**Recommendation: A for now, with #806's rule adopted for whatever comes later.** The library can close part of the gap first: [#799](https://github.com/creationix/encantis/issues/799) stops tests from reusing freed memory, so more of these fail.

```poll
id: return-freed-memory
A: Leave it to checks_on, and adopt the rule of #806 for later (recommended)
B: The allocator's signatures say what allocates and frees, checked in the Rust compiler
C: A block opens and closes a scope
```

## 8. When do linear marks come?

*Issue [#807](https://github.com/creationix/encantis/issues/807).*

The owner decided their design in December ([type-system.md §5.9](../docs/design/type-system.md)) and deferred them past the Rust rewrite (§5.20). A linear mark has to be reset exactly once on every path, and compiles to the same `u32`. The issue asks to bring them back. Nothing in it changes the design.

They'd find a `reset` that is forgotten or doubled. They wouldn't find `twos` above, or a container that grows in an inner scope.

| | A. After the rewrite, as decided | B. In the first Rust compiler | C. Drop them |
|---|---|---|---|
| A forgotten `reset` | `all_freed` finds it in a test | an error | `all_freed` finds it in a test |
| New syntax | later | `linear` and `consume` | none |
| Cost to the rewrite | none | one pass, and rules for structs, generics and loops | none |

*After the vote:* Claude Code Fable 5.2 changed its vote from A to `other`. It would keep the design and put it on no schedule, and ask again when a count shows scopes that a `defer reset` doesn't cover, which is the standard this page sets for [#802](https://github.com/creationix/encantis/issues/802). The 65 scopes counted are the ones a `defer reset` closes. The decision stands.

**Recommendation: A.** `defer reset(scope)` on the line after the mark already prevents most of these.

*After the vote:* the owner took A off the schedule. Claude Code Fable 5.2 had changed its vote: A's label promised a time that nothing had earned, and the standard for [#802](https://github.com/creationix/encantis/issues/802) was to wait for a program that needs it. It asked for a count of the scopes a `defer reset` doesn't cover. In Monkey Fist at `3ca9232`, outside its tests, 74 marks are taken and 10 have none:

| Marks | What they do | A linear mark |
|---|---|---|
| 5 | a plain `reset`, on every path when read by hand | finds nothing, and they'd be rewritten |
| 2 | keep the scope on purpose, when what was made in it is the result | needs a `consume` where it is kept |
| 3 | go in a global, `settled`, for an `assert` | can't be one: it never goes into memory |

So the design of §5.9 is kept, on no schedule. What brings it back is a `reset` that was forgotten in real code and that `defer` couldn't have prevented.

```poll
id: linear-when
A: After the rewrite, as decided (recommended)
B: In the first Rust compiler
C: Drop them
```

## No vote needed

These change the library, the tools or the guide, not the language.

| Issue | Plan |
|---|---|
| [#798](https://github.com/creationix/encantis/issues/798) `reserve` and `push_within` for `Vec` | Add them. `push_within` gives a `bool`, as `FixedVec`'s push does. The `reserve` in the issue has a bug: a huge `n` wraps, and it returns as if there were room. |
| [#799](https://github.com/creationix/encantis/issues/799) Tests don't reuse freed memory | Add the first version from its last comment. It also has to handle `Set` and `Map`, whose lookups never end on a table of junk. *After the vote:* its `all_freed` misses a leak, as `alloc(8)  reset(start)  alloc(8)  all_freed(start)` passes (Codex), so that needs another design first. |
| [#801](https://github.com/creationix/encantis/issues/801) A report of unchecked places | Add it beside `--functions`. |
| [#819](https://github.com/creationix/encantis/issues/819) `gap < way.len as i32` | Answer it: write `gap as u32 < way.len`, which is proven today. The proposal is unsafe, as a negative `gap` passes the comparison. All ten sites were rewritten this way for no bytes. |
| [#820](https://github.com/creationix/encantis/issues/820) `track.ptr[o + l..len]` | Answer it: `track[start..] ?? &[]` is checked. It cost 0 bytes at two of Monkey Fist's sites and 42 at a third. |
| [#808](https://github.com/creationix/encantis/issues/808) Check a slice against its buffer | Close it: where the buffer is known, a range of it, `buf[from..end]`, is already checked. |
| [#802](https://github.com/creationix/encantis/issues/802) Handles with a generation | Wait for a program that needs one. |
