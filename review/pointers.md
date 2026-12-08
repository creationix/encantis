---
title: "Review: pointers and slices"
description: Nine open questions about Encantis's pointers, slices and many-pointers, after the type system and the audit.
---

# Pointers and slices: the open questions

## Decided already

Two design notes settle most of this area. Nothing here reopens them.

- **One layout for arrays of arrays** ([type-system.md §5.5](../docs/design/type-system.md#55-generics-checked-once-or-per-instance)). `[N][M]T` in memory is N rows packed one after another. `xs[i]` is always the element's value, here a whole row, and `&xs[i]` is a pointer to it. A table of row pointers is written as what it is, `[N]*[M]T`.
- **Pointers are valid by construction, S2** ([§5.12](../docs/design/type-system.md#512-spatial-safety-for-native-code-with-no-checks), [§9](../docs/design/type-system.md#9-what-makes-it-sound)). A `*T`, `*[N]T` or `[]T` always covers memory inside linear memory, so an access through it needs no check. A pointer is born from `data`, from `alloc(T, n) -> []mut T`, from an export's checked parameters, or from a checked `view(T, bytes)`.
  - A pointer or slice loaded from memory is checked once, where it is loaded.
  - A plain pointer is never 0 and has no default. `?*T` is the type that may be none.
  - A cast that changes the target type must fit in the old extent, or go through a view.
  - Fills and range copies are checked once as spans, run-time lengths included.
  - The escape hatches are `unsafe`: integer-to-pointer casts (other than proven constants), `[*]T` to `*T`, and indexing or moving a many-pointer.
  - `*T` means "not written through this pointer", not "unchanging".
- **A proof never changes a type** ([§5.14](../docs/design/type-system.md#514-after-the-third-review)). `xs[i]` always has the element type. An unproven index is an error unless it is the operand of `if let` or `??`. A table can claim a brand: `[RopeId]Rope`.
- **Removed by the audit** ([audit.md](../docs/design/audit.md)): `*[!]T`, `*[?]T`, `[NxM]T`, `[_]T`, `.wid`, `memcpy`, and integer constants as plain pointers. The written `0` is only the none of an optional.

## Today

Pointers are one wasm `i32`. A slice is two, `$s_ptr` and `$s_len`. A fixed array in registers is one local per element. Counts are real code (examples and lib) / Monkey Fist.

| Form | Meaning | WAT (one line) | Use |
|---|---|---|---|
| `*T`, `*mut T` | one `T`; `p.*` is it | `(i32.load (local.get $p))` | 95/155, 144/321 |
| `p.f` | a field, through one pointer | `(i32.load offset=4 (local.get $p))` | |
| `*[N]T` | N elements; `p[i]` proven | `(i32.load (i32.add $p (i32.mul $i (i32.const 4))))` | |
| `[]T`, `[]mut T` | pointer and length | `(param $s_ptr i32) (param $s_len i32)` | 133/628, 31/12 |
| `[*]T`, `[*]mut T` | elements, count unknown; `p[i]` unchecked | the same load, no check | 11/17, 35/295 |
| `?*T`, `?*mut T` | a pointer or none (0) | `if let`: `(if (local.get $p) ...)` | 0/54, 4/9 |
| `?[]T` | a slice or none (pointer 0) | `if let`: `(if (local.get $s_ptr) ...)` | 0/177 |
| `[N]T` | a value, in registers | `(local $a_0 i32) ... (local $a_3 i32)` | 87/31 |
| `[expr]T` | a comptime length | as `[N]T` | 51/0 |
| tables | `[N]*[M]T` since §5.5 | row pointer loaded, then indexed | 3/0 |
| `p.*` | load or store the whole | `*[4]u32`: four `i32.load`s, `offset=0..12` | 37/73 |
| `.len` | element count | `(local.get $s_len)`, or a constant | 223/379 |
| `.ptr` | the address, as `[*]T` | `(local.get $s_ptr)` | 66/118 |
| `xs[a..b]` | a slice of part | checks `a <= b <= len`, gives `(ptr + a*4, b - a)` or none | 36/191 |
| `xs[a..]`, `xs[..b]`, `xs[..]` | to the end, the first `b`, all | `p[..4]` on `*[8]u32`: `(local.get $p) (i32.const 4)` | 10/4, 22/0, 50/0 |
| `&xs[i]` | element address | `(if (i32.lt_u $i $s_len) (then ptr + i*4) (else 0))`, a `?*T` | 12/10 |
| `&p.f` | field address | `(i32.add (local.get $p) (i32.const 4))` | 17/1 |
| fill, copy | `buf[..] = 0`, `buf[0..4] = src` | `memory.fill`; a store loop for non-zero; `memory.copy` | 59/20 |
| `as` to a pointer | reinterpret an address | nothing: `(local.get $n)` | 93/235 |
| `sizeof(T)` | bytes of a `T` | `(i32.const 8)` | 56/101 |
| `&lit`, `mut lit` | a literal laid out in memory | a constant address in the data section | see Q4 |

What real code shows:

- **Monkey Fist's 295 `[*]mut T` are hand-typed allocations.** `let ropes = alloc(n * 4) as [*]mut i32`, then `ropes[k]` with a separate `len`. Under S2 each becomes `let ropes = alloc(i32, n)`, a `[]mut i32`.
- **Its 235 pointer casts** are those allocations, plus host buffers read as structs: `((&base[k]) as [*]Pt)[0..n]`. Views replace the second kind.
- **`?[]T` matters to it.** A position is a `[]?[]Pt`: each rope has a path, or none.
- **`[..]` is the fill idiom.** Nearly all of the 50 real uses are `state[..] = 0` or `h[..] = iv`.

## 1. What is left for the many-pointer, `[*]T`?

Under S2, `alloc(T, n)` returns a slice, views replace reinterpreting casts, and indexing or moving a `[*]T` is `unsafe`. Most of today's uses go away. What remains:

- `.ptr` of a slice or an array pointer (66/118);
- a struct field that keeps storage apart from its length, such as `Heap.items: [*]mut u32`;
- a library scan for a zero terminator, now that `*[!]T` is gone;
- the type views, `p.u32[i]`, which are many-pointer indexing.

```ents
func cstr_len(p: [*]u8) -> u32 {      // a scan: unsafe under S2
  let n: u32 = 0
  unsafe { while p[n] != 0 { n += 1 } }
  return n
}
```

| | A. Keep `[*]T` as the unchecked pointer | B. Fold it into `*T` | C. Remove it |
|---|---|---|---|
| What unsafe code holds | a `[*]T` | a `*T`, indexed and moved in `unsafe` | a `u32` address, made into a slice in `unsafe` |
| `.ptr` | a `[*]T` | a `*T`, but an empty slice's isn't valid, so `.ptr` is `unsafe` | a `u32` |
| A signature says "no length here" | Yes | No: `*T` means one checked `T` outside `unsafe` and many unchecked inside | Only by a `u32` |
| `Heap.items` | 4 bytes | 4 bytes | a slice, 8 bytes |
| Pointer kinds | `*T`, `*[N]T`, `[]T`, `[*]T` | three | three |
| Cost to implement cleanly (Rust) | Low: as §5.12 describes | Medium: two meanings of `*T`, checked per site | Low, plus rewriting lib's scanners on integers |

**Recommendation: A.** §5.12 already keeps many-pointers, marked. A distinct type makes the unchecked thing visible in a signature, where B hides it inside `*T` and C loses the element type. After migration it should be rare, so its cost is small. The type views follow it: `p.u32[i]` is `unsafe` too.

```poll
id: ptr-many
A: Keep [*]T as the one unchecked pointer, used only in unsafe (recommended)
B: Fold it into *T, with unsafe indexing and arithmetic
C: Remove it: unsafe code uses u32 addresses and makes slices
```

## 2. Do element addresses and ranges follow "a proof never changes a type"?

§5.14 settled `xs[i]`. Two forms still change type with a proof:

```ents
data bytes = [1:u8, 2, 3, 4, 5, 6, 7, 8]

func f(s: []mut u8, i: u32, j: u32#9) {
  let a = &s[i]          // today ?*mut u8: i isn't proven
  let b = bytes[..j]     // today []u8: j <= 8 is proven by its type
  let c = bytes[1..j]    // today ?[]u8: j may be below 1
}
```

| | A. Same rule as `xs[i]` | B. Keep today's optionals | C. Always optional |
|---|---|---|---|
| `&s[i]`, unproven | error, unless under `if let` or `??` | `?*T` | `?*T` |
| `&s[2]` on a `*[8]T` | `*T` | `*T` | `?*T` |
| `bytes[..j]`, proven | `[]u8` | `[]u8` | `?[]u8`, needs `??` |
| `bytes[1..j]`, unproven | error, unless under `if let` or `??` | `?[]u8` | `?[]u8` |
| Writing at a run-time index | `if let p = &s[i] { p.* = v }`, as today | the same | the same |
| Hover knows the type before range analysis | Yes | No | Yes |
| Cost to implement cleanly (Rust) | Low: one rule shared with indexing | Medium: range facts feed back into types, what §5.14 removed | Low, but noisy code |

**Recommendation: A.** It is §5.14's rule applied to the two forms it didn't name. The code people write today, `if let p = &s[i]` and `s[i..] ?? ""`, reads the same. A fill or copy into a range keeps §9 rule 6: it is checked once as a span.

```poll
id: ptr-proof
A: &xs[i] and xs[a..b] follow xs[i]: plain types, unproven only under if let or ?? (recommended)
B: Keep them optional when unproven
C: Make them always optional, proven or not
```

## 3. Is a none `?[]T` different from an empty slice?

Today `?[]T` is none when its pointer is 0. An empty slice of real memory, `""` or `s[0..0]`, is not none. Monkey Fist uses `?[]Pt` 177 times, for "this rope has no path".

```ents
func find(key: u32) -> ?[]u8 { ... }      // none: not found; "": found, empty
func size(s: ?[]u8) -> u32 => if let x = s { x.len } else { 99 }
```

| | A. Distinct, as today | B. No `?[]T`: empty means nothing |
|---|---|---|
| "Not found" against "found, empty" | Two values | One: needs a flag or a `?*` |
| `if let` and `??` | On pointers and slices | On pointers only |
| Optional kinds to learn | Two | One |
| Monkey Fist | Unchanged | 177 uses rethought |
| Cost at run time | None: no plain pointer is 0 (§9 rule 5) | None |
| Cost to implement cleanly (Rust) | Low | Low |

**Recommendation: A.** The distinction is real in the code that uses it most, and S2 makes it free: the pointer 0 is never a real slice's.

```poll
id: ptr-opt-slice
A: Keep ?[]T: none is distinct from an empty slice (recommended)
B: Remove ?[]T: an empty slice stands for nothing
```

## 4. A `mut` literal in a function is one static cell

`mut [0:u8; 4]` lays a literal out in a writable cell. The cell is one for its place in the source, kept from one call to the next, like C's `static`. It looks like a fresh buffer, and isn't:

```ents
func bump() -> u32 {
  let c = mut [0:u32]     // not zeroed on the second call
  c[0] += 1
  return c[0]
}
test "the cell is shared" {
  assert bump() == 1
  assert bump() == 2      // passes today
}
```

A recursive or reentrant function shares the cell too, and one that returns its address returns the same one each call. Real code writes `mut` literals in 102 lines outside `data`, mostly tests and spec examples. Monkey Fist writes none. A constant `&lit` has no such problem: nobody can tell it is shared.

| | A. Keep the static cell | B. `mut` literals only in `data` | C. Re-initialize on each evaluation |
|---|---|---|---|
| `let c = mut [0:u32]` in a function | one shared cell | error: "declare `data c = mut [0:u32]`, or use `alloc(u32, 1)`" | the same cell, zeroed each time |
| Recursion and returned addresses | share the cell | `data` says it's shared | still share the cell |
| Hidden cost | None | None | a fill or copy per evaluation |
| What you see is what you get | No | Yes | Partly |
| Cost to implement cleanly (Rust) | None | Low: one check | Low |

**Recommendation: B.** `data` already names a static cell, and `alloc(T, n)` gives scratch memory. Tests move their cells up to `data`. Constant literals, `&[1, 2, 3]` and strings, stay where they are.

```poll
id: ptr-mut-literal
A: Keep mut literals in functions as static cells
B: Only data declares a mut cell; in functions use data or alloc (recommended)
C: Keep them, re-initialized on each evaluation
```

## 5. Which pointers compare, and how?

Today every pointer compares with every other with all six operators, as unsigned addresses: `*u8 < *u32` is accepted. Ordering is used to walk a many-pointer to its end. The audit already removed comparing with an integer constant other than an optional's `0`.

```ents
func sum(p: [*]u32, end: [*]u32) -> (t: u32) {
  unsafe { while p < end { t += p[0]; p += 4 } }   // 4 bytes today; see question 7
}
func same(a: *Node, b: *Node) -> bool => a == b
```

| | A. All six, any two pointers | B. `==`, `!=` on one type; order on `[*]T` | C. `==`, `!=` only |
|---|---|---|---|
| `a == b`, both `*Node` | Yes | Yes | Yes |
| `p == q`, `*u8` and `*u32` | Yes | Error: cast one | Error |
| `p < end`, many-pointers | Yes | Yes | `(p as u32) < (end as u32)` |
| `a < b`, both `*Node` | Yes | `as u32` | `as u32` |
| Slices | not comparable | not comparable | not comparable |
| Cost to implement cleanly (Rust) | Low | Low | Low |

**Recommendation: B.** Identity is common and safe. Comparing pointers to different types is almost always a mistake. Ordering means something for a walk, which is many-pointer code, and `as u32` remains for the rest.

```poll
id: ptr-compare
A: All six comparisons between any two pointers
B: == and != between pointers of one type; ordering only on [*]T (recommended)
C: == and != only; order through as u32
```

## 6. Are the short range forms worth keeping?

Four forms make a range: `xs[a..b]`, `xs[a..]`, `xs[..b]`, `xs[..]`. Monkey Fist writes only the first two. Real code uses `[..]` for whole fills and copies (`state[..] = iv`), and `[..b]` mostly in tests (`digest[..32]`).

| | A. Keep all four | B. Drop `[..b]` | C. Drop `[..b]` and `[..]` |
|---|---|---|---|
| `digest[..32]` | as is | `digest[0..32]` | `digest[0..32]` |
| `state[..] = 0` | as is | as is | `state[0..state.len] = 0` |
| Familiar from Rust, Python | Yes | Mostly | Less |
| Grammar | 4 forms | 3 | 2 |
| Cost to implement cleanly (Rust) | Low: one production each | Low | Low |

**Recommendation: A.** Each form costs a line of grammar and nothing in the checker. `[..]` is the idiom for a whole fill, and dropping `[..b]` alone breaks the symmetry with `[a..]` to save one character.

```poll
id: ptr-range-sugar
A: Keep all four range forms (recommended)
B: Drop [..b]: write [0..b]
C: Drop [..b] and [..]
```

## 7. Does moving a many-pointer count bytes or elements?

Today `p + n` on a `[*]T` moves `n` **bytes**, while `p[n]` is `n` **elements** on (reference §4.6). So `p += 4` steps one `u32`, and `p + i` lands inside an element for any `T` wider than a byte. The old way to step by elements, `p + i * p.wid`, went with `.wid` in the audit. Under S2 this is all `unsafe` code, which is where a unit mistake hurts most.

```ents
func sum(p: [*]u32, n: u32) -> (t: u32) {
  unsafe {
    for i in n { t += p[i] }          // elements
    let q = p + n * 4                 // today: bytes, so * sizeof(u32)
  }
}
```

| | A. Bytes, as today | B. Elements, as C and Zig | C. No arithmetic: index, or cast through `u32` |
|---|---|---|---|
| `p + 1` on a `[*]u32` | 1 byte on | 4 bytes on | error: `&p[1]` |
| Agrees with `p[i]` | No | Yes | Yes (only `p[i]` and `&p[i]` move) |
| A byte offset | `p + off` | `(p as [*]u8 + off) as [*]u32`, or `as u32` | through `as u32` |
| Familiar | Assembly | C, Zig, Rust's `add` | Go |
| Cost to implement cleanly (Rust) | Low | Low | Lowest: one fewer operator on pointers |

**Recommendation: B.** One unit for a many-pointer, the element, whether it's indexed or moved. A byte offset is still one cast away through `[*]u8`, and it says so.

```poll
id: ptr-arith-unit
A: Keep byte arithmetic on [*]T
B: p + n moves n elements, as p[n] does (recommended)
C: No arithmetic on pointers: use &p[n], or cast through u32
```

## 8. A counted array, `*[?]T`: one i32 with its length in memory?

A slice is two i32s: in registers that's free, but in memory it's 8 bytes per stored slice, in a table of names, a struct's fields or a `[]?[]Pt`. A counted array keeps its length in a `u32` header in front of its elements, so the pointer is one i32. The audit removed the old `*[?]T` because it was half-built and used once, not because the design was wrong. This is it pared down:

```ents
data names: [3]*[?]u8 = ["rope", "cell", "knot"]   // a literal laid out where *[?]u8 is wanted gets its count in front

func total(xs: *[?]u32) -> (t: u32) {
  for x in xs { t += x }               // one load of the count, then a slice loop
}
func get(xs: *[?]mut u32, i: u32) {
  if i < xs.len { xs[i] += 1 }         // .len is one load; the index is proven by it
}
```

| Operation | Cost | Notes |
|---|---|---|
| `s.len` | one `i32.load` | the count of elements; nothing can write it |
| `for x in s`, `for i, x in s` | one load before the loop | then exactly a slice loop, indexes proven |
| `s[i]` | O(1) | proven by `i < s.len`, or checked by `if let` and `??`, as slices (§5.14) |
| `*[?]mut T` | writes elements | never the length: it can't be resized |
| `s[..]`, `s[a..b]` | one load | gives a plain `[]T`: a part has no header |
| Passing or storing it | 4 bytes | the reason it exists |
| Loaded from memory (S2) | one load and one compare | `p + 4 + len × size ≤ memory size`, once; that length is what the code uses |
| Made by | a `data` literal, `alloc_counted(T, n)`, a checked export parameter | never from a slice without a copy: a slice has no room for a header |

Cut, to keep it simple: no resizing and no way to write the count (only `unsafe` code could reach it, and a length already read still lands inside memory, which is S2's guarantee); no arithmetic; no value form in registers, where a slice is the better shape; one header shape, a `u32` count of elements.

| | A. `*[?]T` back, as above | B. Slices only |
|---|---|---|
| A stored string or list | 4 bytes | 8 bytes |
| `.len`, indexing | one load, then as a slice | free, in registers |
| Kinds of pointer to many | `*[N]T`, `[]T`, `[*]T`, `*[!]T`, `*[?]T` | one fewer |
| Cost to implement cleanly (Rust) | Low: a header in the layout pass, one load for `.len`, the S2 check | None |

**Recommendation: A, if stored strings and lists matter.** It's the one-word array that keeps O(1) length and indexing, and it has no hidden cost but a load you can see as `.len`. With `*[!]T` decided ([FFI question 4](ffi.md#4-zero-terminated-strings-level-2-or-a-type-at-level-3)), C strings and counted arrays are both one i32: the C string iterates only, the counted array also has `.len` and indexing.

```poll
id: ptr-counted
A: Bring back *[?]T as a counted array: .len one load, O(1) indexing, writable elements, fixed length (recommended)
B: Slices only
```

## 9. Is converting a counted array to a slice explicit?

Where a `[]T` is wanted, a `*[?]T` could convert by itself, as a `*[N]T` does. But a `*[N]T` converts for free, and a `*[?]T` costs a load of its count.

| | A. Explicit: `s[..]` | B. Implicit at a typed site |
|---|---|---|
| `sum(xs)` with `sum(v: []u32)` | `sum(xs[..])` | `sum(xs)` |
| Hidden work | none | one load, at a typed site |
| Consistent with | "a load you can see" (C strings' explicit scans) | `*[N]T` to `[]T` |
| Cost to implement cleanly (Rust) | None | Low: one more single coercion |

**Recommendation: A.** The load is small, but it's work at a place where nothing in the source shows it, and `s[..]` is three characters.

```poll
id: ptr-counted-slice
A: Explicit: write s[..] to get a slice (recommended)
B: Implicit where a slice is wanted, as *[N]T converts
```

## Considered and not asked

- **Automatic dereference.** A field goes through one pointer (`p.x`), and `.*` loads a whole value or a receiver (`p.*.norm2()`). It's explicit where a load copies, and implicit where it doesn't. It works.
- **`*[N]T` and `[]T` as one type.** A known length is a constant, 4 bytes and free proofs. An unknown one is 8 bytes and checks. They already convert implicitly.
- **Where `mut` goes.** `*mut T`, `[]mut T`, `[*]mut T`: `mut` belongs to one pointer, and an array is as writable as its place. Const by default is a key decision.
- **Fill against copy.** The right side decides: a value for one element fills, and an array or slice copies. Checked once (R2), a generic can't confuse them.
