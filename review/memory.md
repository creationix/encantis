---
title: "Review: addresses and memory"
description: Can Encantis use every address, 0 and the top of a 4 GiB memory included? Optional pointers are decided (?*T and !*T); eight open questions remain.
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
| What it costs elsewhere | `!*T` can't point at 0 (question 2) | nothing | nothing | nothing |
| "The module you would have written by hand" | yes | almost | no: hand-written WAT starts at 0 | no |

**Why the limit is in bytes.** A `[]u32` could count all 4 GiB in a `u32` (2³⁰ elements), but its view `.u8` couldn't: 2³² doesn't fit. Limiting every object to 4 GiB − 1 bytes keeps every view total. Every byte stays usable; one slice just can't cover all of them at once.

**The top edge, specified with A** (ChatGPT asked for both to be explicit):
- **An empty slice at the top.** `xs[xs.len..]` of a slice ending at the last byte would start at 2³², which no pointer holds. An empty slice covers no bytes, so it needn't keep its exact position: it takes its source's start address instead. Comparing two empty slices (question 8) compares that address.
- **A counted array at the top.** With question 7's A, a `*[#]T` points at its first element, 4 bytes after its count. A count in the last 4 bytes of memory would put that pointer at 2³², so no counted array can be made there: `alloc_counted` and `data` don't place one there, and one loaded from memory or the host that would be there fails validation.

**Recommendation: A.** The top is cheaper to give back than it looked: Encantis never needs the address one past an object, since a slice stores its length, not its end, and a compiled loop counts. Only `unsafe` code walking a `[*]T` to an end pointer could wrap, and that code owns its arithmetic. The cost of address 0 was what none means; question 2 settles it.

```poll
id: addr-space
A: All of it: every address from 0 to the top byte; one object is at most 4 GiB - 1 byte (recommended)
B: Stop one page short of 4 GiB
C: All but address 0, as today
D: Neither address 0 nor the top page
```

## 2. What is none for a pointer? Decided: `?*T` and `!*T`

*Decided by the owner on 2026-12-08, after discussing this page with ChatGPT.* A pointer has no spare bit patterns, so instead of choosing one convention, Encantis has both, told apart as `[]T` and `*[!]T` are:

```ents
*T       // a pointer, to any address, 0 included
?*T      // a tagged optional pointer: never loses a value
!*T      // a nullable pointer: zero means none, as in C and hand-written WAT

[]T      // a slice
*[!]T    // a zero-terminated sequence
```

`!` consistently means **zero is special in the representation.** Making a `?*T` from a `*T` or a `!*T` is implicit and lossless. Converting into a `!*T` can't hold a pointer to address 0, so it is written out, traps on 0, and is free where the compiler proves the address isn't 0. `!*T` is for C, hosts and compact storage; `?*T` for everything else. The philosophy: **prefer explicit metadata, but support sentinel encodings when representation matters.** (Options A to D, and the vote, are replaced by this. Monkey Fist writes `?*` 68 times, mostly as results; its exports read by JavaScript become `!*T`.)

### 2a. How is a `?*T` laid out in memory?

In registers a `?*T` is two values, a flag and the address. In memory it needs the flag beside the address.

| | A. Address, then a `u8` flag | B. Address, then a `u32` flag |
|---|---|---|
| Size | 5 bytes | 8 bytes |
| In a packed struct (the default) | packed, like any field | packed |
| An array of them | 5 bytes apart: the addresses fall unaligned, which wasm allows | 8 bytes apart, aligned |
| Validated on load | the flag is 0 or 1, then the address if present | the same |
| Like | a packed `(addr: u32, present: bool)` | an `Option<u32>` in C layout |

**Recommendation: A.** Encantis's structs are packed, and a `?*T` is what `(u32, bool)` would be. Code that wants it aligned or one word wide stores a `!*T`.

```poll
id: opt-ptr-layout
A: Address, then a u8 flag: 5 bytes, packed like other fields (recommended)
B: Address, then a u32 flag: 8 bytes, aligned
```

## 3. What is none for a slice?

*From ChatGPT's review: "Optional slices don't have the same problem as optional pointers."* A slice is two values, and most pairs of them are no real slice. So `?[]T` can mean none without giving up an address or adding a word: optionality is a property of the type, and the compiler uses a bit pattern no real value has.

| | A. As `!*T`: address 0 | B. Length `0xFFFFFFFF` | C. Both words `0xFFFFFFFF` |
|---|---|---|---|
| `?[]T` none is | address 0, length ignored | length `0xFFFFFFFF`, address ignored | address `0xFFFFFFFF` and length `0xFFFFFFFF` |
| Why no real slice is none | n/a: a real slice at 0 is | only a `[]u8` covering all memory but one byte has that length, so the largest `[]u8` shrinks by a byte | a slice starting at the last byte has room for one element at most |
| A slice at address 0, made optional | can't be held | kept | kept |
| `[]T` to `?[]T` | checked | free, and keeps the value | free, and keeps the value |
| Largest `[]u8` | 4 GiB − 1 byte | 4 GiB − 2 bytes, one less than question 1 allows | 4 GiB − 1 byte, as question 1 |
| `if let s = opt` | `ptr == 0` | `len == 0xFFFFFFFF` | `(ptr & len) == 0xFFFFFFFF`: one more instruction |
| Zero-sized elements | n/a | a `?[]T` of one isn't allowed | the same |
| Zeroed memory reads as | none | a present, empty slice at address 0 | a present, empty slice at address 0 |
| Monkey Fist's 139 places, and its 177 `?[]Pt`s | a check at each | unchanged, never lossy | unchanged, never lossy |

**Zeroed memory.** Under B and C, memory that was never written holds a present empty slice, not none, unlike `?*T` (flag 0) and `!*T` (address 0). Encantis doesn't rely on zeroed memory meaning none: every value is written before it's read, and one loaded from memory is validated. C code that zeroes a struct to mean "nothing here" uses `!*T`-style pointers, not Encantis slices.

**Recommendation: C** (ChatGPT's, 2026-12-08). It gives up no real slice, so question 1's 4 GiB − 1 bytes holds for every slice, and its test costs one more instruction than B's. A is how `!*T` works; a slice doesn't need it, since C's nullable buffers arrive as a `!*T` and a length.

```poll
id: addr-none-slice
A: As !*T: a ?[]T is none when its address is 0
B: A ?[]T is none when its length is 0xFFFFFFFF; the largest []u8 is one byte smaller
C: A ?[]T is none when both words are 0xFFFFFFFF; no real slice is given up (recommended)
```

## 4. A host gives a plain `*T` the address 0

Today the boundary refuses 0 for a `*T`: in C, `NULL` passed where a pointer is required is a bug. If 0 is a real address, it could be a real pointer from the host, to data the module itself put there.

| | A. Accepted: 0 is an address | B. Refused, as C's convention |
|---|---|---|
| The host passes back a pointer the module gave it, to address 0 | works | traps |
| A C caller passes `NULL` by mistake for a required pointer | reads address 0: inside memory, a logic bug | caught |
| An import that may return `NULL` | declared `!*T` (question 2) | the same |
| Consistent with question 1 | yes | only if nothing is ever placed at 0 |

**Recommendation: A.** Address 0 is memory like any other, and the boundary's job is confinement, which 0 doesn't break. A parameter that may be `NULL` says so with `!*T`.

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

Today the compiler's own layout starts at address 8, so nothing it places is at 0. That lets the range pass prove pointers to it non-zero, so converting one into a `!*T` (question 2) costs nothing.

| | A. Above 0, as today; 0 by placement only | B. From 0 |
|---|---|---|
| The first `data` entry's address | 8, or its alignment | 0 |
| Making it a `!*T` | proven non-zero: free | traps |
| Using address 0 | `data x @ 0` (question 5) | automatically |
| Bytes left unused | up to 8, unless placed | none |

**Recommendation: A.** The compiler's own data never lands on the one address a `!*T` can't hold, and code that wants address 0 says so with `@ 0`, which is what a hand-written layout does.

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
