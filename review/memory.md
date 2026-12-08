---
title: "Review: addresses and memory"
description: Can Encantis use every address, 0 and the top of a 4 GiB memory included? And two details of how pointers sit in memory. Seven open questions.
---

# Addresses and memory: can Encantis use all of it?

*Opened on 2026-12-08 from the owner's answer to the old `mem-top` question: "I want encantis to be able to use all of the memory address space", and "when I hand-write wat, I often start manual layout at zero. The tagline on the home page is 'The module you would have written by hand.'" And from FFI: "encantis should enable to do anything you would do with hand-written wat".*

Today two addresses are off limits. **Address 0** is never a plain pointer (§9 rule 5), so that `?*T` can use 0 for none at no cost. **The top of a 4 GiB memory** was going to be cut off a page early, because the address one past it, 2³², doesn't fit in an i32 and wraps to 0. These questions ask what it takes to give both back.

**Why it can't all be free.** An i32 has 2³² values, and memory has 2³² addresses. "No pointer" is one more state. If every address can be pointed at, an optional pointer has to give something up: an address it can't hold, a check where one is made, or a second word.

## 1. How much of the address space can a module use?

```ents
data header: *mut Header = ...   // where hand-written WAT puts it: address 0
```

| | A. All of it | B. Stop one page short | C. All but address 0, as today | D. Neither 0 nor the top page |
|---|---|---|---|---|
| A pointer to address 0 | yes | yes | no | no |
| The last byte of a 4 GiB memory | yes | no | yes | no |
| Largest single object | 4 GiB − 1 byte (its length must fit a `u32`) | 4 GiB − 64 KiB | 4 GiB − 1 byte | 4 GiB − 64 KiB − 8 |
| The address one past an object at the top | never formed: slices are (address, length), compiled loops count, extent checks are 64-bit | can't happen | never formed | can't happen |
| What it costs elsewhere | question 2's answer, at one conversion | nothing | nothing | nothing |
| "The module you would have written by hand" | yes | almost | no: hand-written WAT starts at 0 | no |

**Recommendation: A.** The top is cheaper to give back than it looked: Encantis never needs the address one past an object, since a slice stores its length, not its end, and a compiled loop counts. Only `unsafe` code walking a `[*]T` to an end pointer could wrap, and that code owns its arithmetic. The real cost is address 0, and that is question 2.

```poll
id: addr-space
A: All of it: every address from 0 to the top byte; one object is at most 4 GiB - 1 byte (recommended)
B: Stop one page short of 4 GiB
C: All but address 0, as today
D: Neither address 0 nor the top page
```

## 2. If 0 is a real address, what is none?

`?*T` and `?[]T` need a value that means "no pointer". Every choice either gives up an address for optionals, checks where an optional is made, or uses more space.

```ents
func find(key: u32) -> ?*Entry {
  let e: *Entry = lookup(key)
  return e                       // a *Entry becomes a ?*Entry here
}
```

| | A. 0, checked where an optional is made | B. 0, made only where proven | C. The top address | D. A second word |
|---|---|---|---|---|
| `?*T` none is | 0, as in C and WASI | 0 | `0xFFFFFFFF` | a flag beside the address |
| `return e` above | one compare: traps if `e` is 0; none where `e` is proven non-zero | an error unless `e` is proven non-zero, for example inside `if e as u32 != 0` | free | free |
| A pointer that can't be optional | one to address 0 | one to address 0 | one to the last byte | none |
| Size of `?*T`, `?[]T` | 4 B, 8 B | 4 B, 8 B | 4 B, 8 B | 8 B, 12 B |
| A host's `NULL` for a `?*T` | is none | is none | must be converted at every boundary | must be converted |
| `?*T` in an `extern` struct a host reads | works | works | breaks: the host sees `0xFFFFFFFF` | breaks C layout |
| Cost to implement cleanly (Rust) | Low: one check, skipped where the range pass proves non-zero | Medium: an error where proofs fail, and a way to write it out | Medium: boundary conversions | Medium: a new layout |

**How often it happens** (measured with today's checker, 2026-12-08): Monkey Fist converts a plain pointer or slice to an optional at **368 places in 10,253 lines**, about one in 28 lines; the examples and `lib/` at 8 places. Most are at the edge of a function: returning a found or freshly allocated value (`return par`, where `par` came from `alloc`), or passing a range of a slice where a `?[]T` is wanted (`ps[0..l]`, 103 of them). They're rarely inside an inner loop. Each check is about three instructions and no memory access, next to a range that already checks its bounds and a call or allocation that costs far more.

**What the compiler could prove:** a pointer to `data` it placed above 0 (question 5), and an offset from a pointer already known non-zero that can't wrap. Not, by itself, a parameter, a field, or `alloc`'s result, unless a function's result can say it is never 0. So in Monkey Fist today most of these places would keep their check.

**Recommendation: A.** It keeps C's and WASI's `NULL`, stays one word, and costs one compare only where the compiler can't see the address isn't 0. B makes that compare visible but turns it into an error in ordinary code; C and D break the C-shaped boundary FFI level 2 promises.

```poll
id: addr-none
A: None is 0; making an optional checks the address isn't 0, unless proven (recommended)
B: None is 0; an optional can only be made where the address is proven non-zero
C: None is the top address, 0xFFFFFFFF
D: An optional pointer carries a flag in a second word
```

## 3. A host gives a plain `*T` the address 0

Today the boundary refuses 0 for a `*T`: in C, `NULL` passed where a pointer is required is a bug. If 0 is a real address, it could be a real pointer from the host, to data the module itself put there.

| | A. Accepted: 0 is an address | B. Refused, as C's convention |
|---|---|---|
| The host passes back a pointer the module gave it, to address 0 | works | traps |
| A C caller passes `NULL` by mistake for a required pointer | reads address 0: inside memory, a logic bug | caught |
| An import that may return `NULL` | declared `?*T`, as decided | the same |
| Consistent with question 1 | yes | only if nothing is ever placed at 0 |

**Recommendation: A.** Address 0 is memory like any other, and the boundary's job is confinement, which 0 doesn't break. A parameter that may be `NULL` says so with `?*T`.

```poll
id: addr-host-zero
A: Accepted: a plain *T may be 0 at the boundary, as any address (recommended)
B: Refused: 0 for a plain *T traps, as C's NULL convention
```

## 4. Can code choose where data goes?

Hand-written WAT places things: a header at 0, a stack at 1024, a heap after. Encantis lays `data` out itself, one entry after another, aligned to its type (FFI, decided).

```ents
data header @ 0: *mut Header = mut (...)     // exactly at address 0
data stack @ 1024: *mut [4096]u8 = mut [0; 4096]
data names = ["rope", "cell"]                // placed by the compiler, around them
```

| | A. `@ address`, checked | B. The compiler places everything |
|---|---|---|
| A layout fixed by a protocol or a host | written as it is | not possible: the host reads exported pointers instead |
| Overlap and alignment | checked at compile time: two entries can't overlap, and the address must suit the type | n/a |
| Memory size | the highest placed byte fixes the minimum | as now |
| Cost to implement cleanly (Rust) | Low: fixed entries first, then the rest packed around them | None |

**Recommendation: A.** It's the most direct thing hand-written WAT does that Encantis can't, and it's checked: an overlap or a misaligned address is a compile error.

```poll
id: addr-place
A: data name @ address places an entry exactly there, checked for overlap and alignment (recommended)
B: No: the compiler places all data
```

## 5. Where does the compiler start placing data?

Today the compiler's own layout starts at address 8, so nothing it places is at 0. That's what lets the range pass prove most pointers non-zero (question 2, A), and so skip the check.

| | A. Above 0, as today; 0 by placement only | B. From 0 |
|---|---|---|
| The first `data` entry's address | 8, or its alignment | 0 |
| Making it optional (`?*T`) | free: proven non-zero | traps, under question 2 A |
| Using address 0 | `data x @ 0` (question 4) | automatically |
| Bytes left unused | up to 8, unless placed | none |

**Recommendation: A.** The compiler's own data never lands on the one address an optional can't hold, and code that wants address 0 says so with `@ 0`, which is what a hand-written layout does.

```poll
id: addr-start
A: Compiler-placed data starts above 0; address 0 is used by explicit placement (recommended)
B: Compiler-placed data starts at 0
```

## 6. Where does a counted array's pointer point?

*From ChatGPT's third round: "finalize whether the pointer addresses the header or the first element."* A `*[#]T` is one i32, with a `u32` count stored once per array. The pointer can point at the count or at the first element.

```ents
data names: *[#]u8 = "rope"     // memory: [4, 0, 0, 0, 'r', 'o', 'p', 'e']
```

| | A. At the first element; the count just before it | B. At the count; the elements after it |
|---|---|---|
| `s[..]`, the slice | `(p, load(p - 4))`: the address is `p` itself | `(p + offset, load(p))`, where the offset is 4, or 8 for `u64` elements |
| Passing the elements to C or WASI | `p` as it is | `p + offset` |
| Elements aligned to their type | yes: the count goes in the 4 bytes before, and padding, if any, before the count | needs padding between count and elements, which depends on `T` |
| The lowest address an array can have | 4 (its count is below it) | 0 |
| Like | Pascal strings with the length before, BSTR on Windows | Pascal's length byte, Go's and Rust's headers |

**Recommendation: A.** The pointer is the elements, so the slice and C see the same address with no offset, and the elements are aligned without the offset depending on `T`.

```poll
id: counted-layout
A: The pointer points at the first element, and the count is the 4 bytes before it (recommended)
B: The pointer points at the count, and the elements follow it
```

## 7. Do slices compare?

Decided for pointers: `==` and `!=` between pointers of one type compare addresses. Slices were left not comparable. *ChatGPT's third round suggested comparing both address and length.*

| | A. Address and length | B. Not comparable, as now | C. Element by element |
|---|---|---|---|
| `a == b`, both `[]u8` | the same memory, the same length | error: compare `a.ptr`, `a.len` | the same contents |
| Cost | two compares | n/a | a loop, hidden behind `==` |
| Consistent with pointers | yes: identity | partly | no: pointers compare identity |
| Comparing contents | a library function, `eq(a, b)` | the same | `==` |

**Recommendation: A.** It is the identity comparison pointers have, for the type whose identity is two words. Comparing contents is a loop, so it's a function you can see, not an operator.

```poll
id: slice-eq
A: == and != on slices of one type compare address and length (recommended)
B: Slices don't compare: compare .ptr and .len
C: == on slices compares their contents
```
