---
title: "Review: gaps found by porting Monkey Fist (decided)"
description: Seven gaps the decided design left open, found by reading all of Monkey Fist against it; decided on 2026-12-09.
---

# Gaps found by porting Monkey Fist

**Decided by the owner on 2026-12-09:** `iflet-index` B, `storable` A, `class-cast` A, `none-literal` B, `mut-opt` A, `slice-default` A, `global-placeholder` A. On the last the owner wrote: "honestly, I kinda like this simple option. I agree it might be a hazard, but I think it's manageable. Can we have some kind of static check that values are written before being read here". He then chose to leave such globals without a value, `global gen: *mut Rng`, checked statically per export to be written before they are read, in place of `0 as *T`. Question 1 was withdrawn for [linear-kind](linear.md#7-reopened-structural-or-opaque-linear-types). Recorded in [type-system.md §5.19](../docs/design/type-system.md#519-gaps-found-by-porting-monkey-fist).

Before implementing the decisions ([#394](https://github.com/creationix/encantis/issues/394)), an agent read all of Monkey Fist against them, with the 0.6 checker's typed results, and mapped every site each change touches (2026-12-08). Most of the migration is mechanical. These are the places where the decided design is silent, or awkward in real code. Each blocks one of the remaining PRs.

**Clarified, no vote needed:**
- "A linear type is never in an exported or imported signature" means **the host boundary**: a function the host calls or provides. Encantis modules importing each other's functions pass `Mark`s freely.
- Kept scopes and rewinds are library functions, not language: `lib/stack.ents` gains `keep(m: Mark)`, which uses a mark up and keeps what was allocated after it (Monkey Fist does this on purpose at `gridgen.ents:463,473` and `mech.ents:766`), and `rewind(m: Mark) -> Mark`, which resets to `m` and hands back a mark at the same place (`hexbuild.ents:865` rewinds to one point many times). Both are `let Mark(at) = m` and `Mark(at)` inside the stack module.

## 1. How does another module name `Mark`? Withdrawn

*Withdrawn on 2026-12-08.* Opaque linear types need type imports, since a module can't otherwise name another's `Mark`. The owner reopened the question underneath it, whether linear types should be opaque at all, as [question 7 on the linear page](linear.md#7-reopened-structural-or-opaque-linear-types). With structural linear types, `type Mark = linear u32` is an alias any module can declare, and no type import is needed. If that vote keeps opaque types, this question returns.

## 2. `if let` on an index whose element is optional

A Monkey Fist position is a `[]?[]Pt`: none means the rope has gone. `if let p = paths[i] { ... }` means "rope `i` is still there", in 8 places. The decided rule is that `if let` on an index tests the index ("a proof never changes a type"). Then `p` is a `?[]Pt`: six sites stop compiling, and two (`assist.ents:73`, `mech.ents:670`) never use `p`, so they compile and **silently** run for ropes that are gone. There's a deeper problem: where `i` *is* proven, `paths[i]` is a plain `?[]Pt`, and `if let` tests the element; where it isn't, it tests the index. A proof would change what the code means.

| | A. Tests the index only | B. Tests the index, then the element | C. An unproven index into optional elements is an error |
|---|---|---|---|
| `if let p = paths[i]`, `p` is | `?[]Pt` | `[]Pt` | `[]Pt` where `i` is proven; else an error |
| Same meaning proven or not | no: proven tests the element | yes | yes, by refusing the unproven case |
| Monkey Fist | 8 rewrites, 2 of them silent | unchanged | unchanged where proven; a check otherwise |
| Out of range vs none | told apart | not told apart: write `i < xs.len` first if it matters | n/a |

**Recommendation: B.** `if let` asks one question, "is there a value here?", and gets the same answer whatever the prover knows. It's one rule: an index's optional is joined with an optional element. **The same holds for `??`** (ChatGPT): `paths[i] ?? fallback` is the element if `i` is in range and the element is present, else `fallback`, and neither its type nor its behaviour depends on whether `i` is proven.

```poll
id: iflet-index
A: if let on an index tests only the index
B: if let on an index tests the index and then an optional element, whether proven or not (recommended)
C: An unproven index into optional elements is an error; prove it or check i < len first
```

## 3. Is `storable` needed?

`T: storable` was required wherever a generic puts a `T` in memory. The only types that aren't storable are linear types, and a linear type can't be a type argument (decided). So `storable` can never fail, yet about 51 of Monkey Fist's generics would have to write it.

**Recommendation: A**, drop it: every type argument is storable. If linear type arguments come later, they're opt-in (`comptime T: linear type`), which is where the restriction belongs.

```poll
id: storable
A: Drop storable: every type argument can be stored (recommended)
B: Keep T: storable, required where a generic stores a T
```

## 4. Casting a type parameter

`keys.ents:37` hashes a key of any integer type with `w as u32`. No class allows `as` on a type parameter.

| | A. `num`, `int` and `float` allow `as` to any number type | B. A comptime conversion function |
|---|---|---|
| `key_hash` | `w as u32` with `W: int` | `KeySet(W, to_u32)` |
| Checked | per instance, as any cast | n/a |
| Several classes at once | also needed: `comptime T: type: int + eq`? | the same |

**Recommendation: A.** A cast between numbers is defined for every member of the class, so allowing it is no new rule. Classes combine with `+`. The reference states which classes include which, so that a redundant pair such as `int + eq` (if `int` already has `==`) is never needed.

```poll
id: class-cast
A: A type parameter of class num, int or float can be cast with as to any number type; classes combine with + (recommended)
B: No casts on type parameters; pass a conversion as a comptime function
```

## 5. Writing and testing none for `?*T`, `!*T` and `?[]T`

Now that 0 is a valid address and `?*T` is tagged, the literal `0` as none reads like address 0. Monkey Fist tests `p == 0` in 22 places and writes `= 0` for none throughout.

| | A. `0` stays none | B. A `none` literal |
|---|---|---|
| None | `0` | `none`, typed by its context |
| Test | `p == 0`, `if let` | `p == none`, `if let` |
| What `0` means | a number, or none where an optional is expected | always a number |
| Address 0 | `0 as *T` | `0 as *T` |
| Special rules | the literal `0` differs from a computed or typed zero | none |
| Cost | none; reads like C | a keyword; every `= 0` and `== 0` on an optional changes (mechanical) |

```ents
let a: ?*Node = none          // absent
let b: ?*Node = 0 as *Node    // present: address 0
let c: !*Node = none          // absent, stored as zero
```

**Recommendation: B** (changed after ChatGPT's review, 2026-12-08). The memory review separated optionality from addresses; writing absence as `0` undoes that in the source. With `none`, `0` is always a number, `0 as *T` is always address 0, and `none` is always absence: one keyword, and the special case for the literal `0` is gone. This release breaks code anyway.

```poll
id: none-literal
A: The literal 0 is none for optionals; == 0 tests it
B: A none literal, typed by context; 0 is always a number (recommended)
```

## 6. Dropping `mut` and adding `?` in one conversion

46 Monkey Fist sites pass a `*mut T` where a `?*T` is wanted. The decided rule allows one coercion at a typed site and no chains.

**Recommendation: A**, stated as one compatibility relation rather than an exception to "no chains" (ChatGPT): a pointer or slice may become less writable, optional, or both, with the same extent and element type. Every arrow below keeps the value, the diagonal included. Converting into `!*T` stays explicit, since it can't hold address 0.

```text
*mut T  --->  *T
   |           |
   v           v
?*mut T --->  ?*T
```

```poll
id: mut-opt
A: *mut T to ?*T (and []mut T to ?[]T) is one conversion (recommended)
B: Two steps, written out
```

## 7. Named results of slice type

"Plain pointers have no default." A named result starts with a default value. Seven Monkey Fist functions have named results of slice type.

**Recommendation: A.** A slice has a natural default, the empty slice; a pointer has none. The empty default is `(0, 0)`, so its identity is fixed:

| Value | Address, length |
|---|---|
| a default `[]T` | `(0, 0)` |
| an absent `?[]T` | `(0xFFFFFFFF, 0xFFFFFFFF)` |
| a present, empty `?[]T` | `(0, 0)` |

```poll
id: slice-default
A: A named result of slice type starts as an empty slice; pointers have no default (recommended)
B: No default for slices either: assign before every return
```

## 8. Pointer globals set before use

51 pointer globals start as `= 0` and are assigned at run time before they're read (`hexbuild` 19, `weave-board` 18, `weave` 13, `weave-rng` 1). Since PR 1, `0` is no pointer.

| | A. `= 0 as *T` | B. `?*T`, resolved at entry | C. Set from the module's start |
|---|---|---|---|
| Rewrite | 51 initializers | 51 declarations; each function that uses them resolves the global once into a local (`let b = board ?? unreachable`, or `if let`), not each of about 460 uses | 51 initializers move into a start function, where a real first value exists |
| What it says | "address 0 until set": valid, but encodes "not yet set" as an address | "absent until set" | the real first value |
| Reading before set | reads address 0, silently | traps or takes the `else` | impossible |
| Fits "optionality is not an address" | no | yes | yes |

**No recommendation between A and B** (2026-12-08). A is the smallest port, and true as far as it goes: every one of these globals is set before it's read, and address 0 is a real address. But it stores "not yet set" as an address, which the memory review stopped doing everywhere else. B says what's meant, and resolving at a function's entry keeps its cost to a line per function; it may also make the order of initialization clearer. ChatGPT prefers C where a real first value can be made at start, and B otherwise.

```poll
id: global-placeholder
A: = 0 as *T
B: Make them ?*T, resolved once where a function starts using them
C: Give each a real first value from a start function, else B
```
