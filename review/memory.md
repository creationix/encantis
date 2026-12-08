---
title: "Review: addresses and memory"
description: Can Encantis use every address, 0 and the top of a 4 GiB memory included? Eight open questions, with how none works for pointers and for slices.
---

# Addresses and memory: can Encantis use all of it?

*Opened on 2026-12-08 from the owner's answer to the old `mem-top` question: "I want encantis to be able to use all of the memory address space", and "when I hand-write wat, I often start manual layout at zero. The tagline on the home page is 'The module you would have written by hand.'" And from FFI: "encantis should enable to do anything you would do with hand-written wat".*

Today two addresses are off limits. **Address 0** is never a plain pointer (§9 rule 5), so that `?*T` can use 0 for none at no cost. **The top of a 4 GiB memory** was going to be cut off a page early, because the address one past it, 2³², doesn't fit in an i32 and wraps to 0. These questions ask what it takes to give both back.

**Three goals, not one** (from ChatGPT's review of this page, 2026-12-08):
1. **Every byte of memory is accessible.** Essential.
2. **Every address can be held in a pointer.** Essential.
3. **Every span of memory can be held in one slice.** Worth having only if it doesn't cost the ordinary 8-byte slice.

**Addresses and boundaries are different numbers.** An address names a byte, 0 to 2³² − 1, and fits a `u32`. A boundary is a position *between* bytes, 0 to 2³², and needs 33 bits: the end of a slice, the size of memory, an allocator's top. Wasm itself works this way, computing a 33-bit effective address before its bounds check. So in Encantis: **addresses and element counts are `u32`; memory size, end boundaries and the allocator's top are `u64`**, and extent checks already compute in 64 bits (§9 rule 7). Pointers stay one i32.

**Why optionals can't all be free.** An i32 has 2³² values, and memory has 2³² addresses. "No pointer" is one more state, so an optional that can hold every address needs 33 bits. Question 2 is where that bit comes from.

## 1. How much of the address space can a module use?

```ents
data header: *mut Header = ...   // where hand-written WAT puts it: address 0
```

| | A. All of it | B. Stop one page short | C. All but address 0, as today | D. Neither 0 nor the top page |
|---|---|---|---|---|
| A pointer to address 0 | yes | yes | no | no |
| The last byte of a 4 GiB memory | yes | no | yes | no |
| Largest single object | 4 GiB − 1 **byte**, whatever its element type | 4 GiB − 64 KiB | 4 GiB − 1 byte | 4 GiB − 64 KiB − 8 |
| The address one past an object at the top | never formed: slices are (address, length), compiled loops count, extent checks are 64-bit | can't happen | never formed | can't happen |
| What it costs elsewhere | questions 2 and 3: what none is | nothing | nothing | nothing |
| "The module you would have written by hand" | yes | almost | no: hand-written WAT starts at 0 | no |

**Why the limit is in bytes.** A `[]u32` could count all 4 GiB in a `u32` (2³⁰ elements), but its view `.u8` couldn't: 2³² doesn't fit. Limiting every object to 4 GiB − 1 bytes keeps every view total. Every byte stays usable; one slice just can't cover all of them at once.

**The top edge, specified with A** (ChatGPT asked for both to be explicit):
- **An empty slice at the top.** `xs[xs.len..]` of a slice ending at the last byte would start at 2³², which no pointer holds. An empty slice covers no bytes, so it needn't keep its exact position: it takes its source's start address instead. Comparing two empty slices (question 8) compares that address.
- **A counted array at the top.** With question 7's A, a `*[#]T` points at its first element, 4 bytes after its count. A count in the last 4 bytes of memory would put that pointer at 2³², so no counted array can be made there: `alloc_counted` and `data` don't place one there, and one loaded from memory or the host that would be there fails validation.

**Recommendation: A.** The top is cheaper to give back than it looked: Encantis never needs the address one past an object, since a slice stores its length, not its end, and a compiled loop counts. Only `unsafe` code walking a `[*]T` to an end pointer could wrap, and that code owns its arithmetic. The real cost is address 0, and that is questions 2 and 3.

```poll
id: addr-space
A: All of it: every address from 0 to the top byte; one object is at most 4 GiB - 1 byte (recommended)
B: Stop one page short of 4 GiB
C: All but address 0, as today
D: Neither address 0 nor the top page
```

## 2. If 0 is a real address, what is none for a pointer?

`?*T` needs a value that means "no pointer". A pointer has no spare bit patterns: with every address usable, "none" has to come from an address optionals give up, a check where an optional is made, or a second word. (Slices are different: question 3.)

```ents
func find(key: u32) -> ?*Entry {
  let e: *Entry = lookup(key)
  return e                       // a *Entry becomes a ?*Entry here
}
```

**How often it happens** (measured with today's checker, 2026-12-08): Monkey Fist makes an optional pointer from a plain one at **229 places** in 10,253 lines (and an optional slice at 139, question 3); the examples and `lib/` at 8. Most are at the edge of a function, returning a found or new value. The compiler can prove a pointer non-zero when it points to `data` placed above 0 (question 6), or is an offset from one known non-zero, but not, by itself, a parameter, a field or `alloc`'s result.

| | A. 0; checked implicitly | B. 0; converted explicitly | C. 0; unchecked | D. A second word |
|---|---|---|---|---|
| `return e` above | compiles to a compare that traps if `e` is 0 | an error: write the conversion, which traps on 0, and costs nothing where `e` is proven non-zero | free: if `e` is 0, the result is none | free |
| Implicit widening keeps the value | no: it can trap | yes: there is no implicit widening to `?*T` | no: a pointer to 0 becomes none | yes |
| Whether a program compiles depends on the optimizer | no | no: proofs only remove the check | no | no |
| The one pointer that can't be optional | one to address 0: it traps | one to address 0: the conversion traps | one to address 0: it reads as none | none |
| Edits to Monkey Fist | none | a conversion at about 229 places | none | none |
| Size of `?*T` | 4 B | 4 B | 4 B | 8 B in memory; two values in registers |
| C's `NULL` and `extern` structs | as C | as C | as C | converted at the boundary; a nullable C pointer in an `extern` struct needs its own type |
| Like hand-written WAT | close | further | **exactly:** 0 is null, and you don't make a pointer to 0 optional | no |
| Memory safety | kept | kept | kept: none is never dereferenced, so losing a pointer to 0 is a logic bug, not an escape | kept |
| Cost to implement cleanly (Rust) | Low | Low: one conversion, whose check the range pass removes where it can | Lowest, plus a warning where the compiler sees address 0 reach an optional | Medium: a new layout |

**B, refined by ChatGPT:** the conversion is always written, needs no proof to compile, traps on 0, and is free where the range pass proves the pointer non-zero. "Proofs should eliminate checks, not determine language validity": a better optimizer never changes which programs compile, the same principle as "a proof never changes a type" (§5.14). Its spelling is to be settled; ChatGPT writes it `p as ?*T`, and the owner has said `as` should be for exceptions, which this isn't, so something like `some(p)` may be better.

**Recommendation: C, with a warning.** It is what hand-written WAT does, it costs nothing, and it stays memory-safe: the only pointer it can mistake for none is one to address 0, which, with question 6's A, only code that places data at 0 or a host can make, and the compiler warns where it can see that. **B is the principled alternative,** and ChatGPT's preference: nothing implicit traps or loses a pointer, and the cost is visible, at the price of a conversion at about 229 places in Monkey Fist. A makes an implicit conversion trap. D is the cleanest semantics, at 4 more bytes per stored optional and a converted C boundary.

```poll
id: addr-none
A: None is 0; making an optional checks the address isn't 0, implicitly, and traps
B: None is 0; there is no implicit widening to ?*T: an explicit conversion traps on 0, and is free where proven non-zero
C: None is 0; making an optional is free and unchecked, so a pointer to address 0 reads as none; the compiler warns where it can see it (recommended)
D: An optional pointer carries a flag in a second word
```

## 3. What is none for a slice?

*From ChatGPT's review: "Optional slices don't have the same problem as optional pointers."* A slice is two values, and most pairs of them are no real slice: no slice of `u8`s has a length of `0xFFFFFFFF` except one that starts at 0 or 1 and covers all of memory but a byte. So `?[]T` can mean none without giving up an address or adding a word.

| | A. As pointers: address 0 | B. Length `0xFFFFFFFF` |
|---|---|---|
| `?[]T` none is | address 0 (its length ignored) | the length `0xFFFFFFFF` (its address ignored) |
| A slice at address 0, made optional | follows question 2: traps, converts, reads as none, or a flag | always kept |
| `[]T` to `?[]T` | as question 2 | free, and keeps the value |
| `if let s = opt` | one compare of the address | one compare of the length |
| What it costs | as question 2 | the largest `[]u8` is 4 GiB − 2 bytes, one byte smaller, so that no real slice has that length |
| Zero-sized elements | n/a | a `?[]T` of a zero-sized `T` isn't allowed |
| WASI and C | a C null pointer with its length | slices are Encantis's own pair: a C `NULL` buffer arrives as a `?*T` or `[*]T` and a length, not as a `?[]T` |
| Monkey Fist's 139 slice places, and its 177 `?[]Pt`s | as question 2 | unchanged, and never lossy |

**Recommendation: B.** It makes optional slices exact and free, whatever question 2 decides: the 139 places in Monkey Fist need no change and lose nothing, and only one length in 4 billion is given up. Pointers and slices then mean none differently, but each in the one way its own representation allows.

```poll
id: addr-none-slice
A: As pointers: a ?[]T is none when its address is 0
B: A ?[]T is none when its length is 0xFFFFFFFF; every address stays usable, and the largest []u8 is one byte smaller (recommended)
```

## 4. A host gives a plain `*T` the address 0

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

## 5. Can code choose where data goes?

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

Placed data costs only its own bytes: memory starts zeroed, so `data last @ 0xFFFFFFFF = 0:u8` emits no 4 GiB segment, and an all-zero entry may emit none.

**Recommendation: A.** It's the most direct thing hand-written WAT does that Encantis can't, and it's checked: an overlap or a misaligned address is a compile error. ChatGPT: it makes Encantis practical for custom layouts, binary formats and shared-memory protocols.

```poll
id: addr-place
A: data name @ address places an entry exactly there, checked for overlap and alignment (recommended)
B: No: the compiler places all data
```

## 6. Where does the compiler start placing data?

Today the compiler's own layout starts at address 8, so nothing it places is at 0. That's what lets the range pass prove most pointers non-zero (question 2, A), and so skip the check.

| | A. Above 0, as today; 0 by placement only | B. From 0 |
|---|---|---|
| The first `data` entry's address | 8, or its alignment | 0 |
| Making it optional (`?*T`) | always right | reads as none under question 2 C, traps under A or B |
| Using address 0 | `data x @ 0` (question 5) | automatically |
| Bytes left unused | up to 8, unless placed | none |

**Recommendation: A.** The compiler's own data never lands on the one address an optional can't hold (whichever answer question 2 gets), and code that wants address 0 says so with `@ 0`, which is what a hand-written layout does.

```poll
id: addr-start
A: Compiler-placed data starts above 0; address 0 is used by explicit placement (recommended)
B: Compiler-placed data starts at 0
```

## 7. Where does a counted array's pointer point?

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

## 8. Do slices compare?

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
