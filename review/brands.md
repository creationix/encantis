---
title: "Review: branded types"
description: Five open questions about Encantis's branded types, brand u32 and the tables that claim them.
---

# Branded types: the open questions

**Deferred to a later release** (owner, 2026-12-08). Nothing in the first release needs brands, and adding them later breaks nothing. This page and its votes are kept as the starting design ([type-system.md §5.13](../docs/design/type-system.md#513-branded-types)); there's no need to vote here now.

**Decided already** ([type-system.md §5.13 and §5.14](../docs/design/type-system.md#513-branded-types)): `type RopeId = brand u32` is an opaque id. An untyped literal becomes one, and a typed value takes a brand, or leaves it, only through `as`. A brand compares with the same brand or a constant, with the comparisons its base has (all six for a number), and nothing else. A brand is in the classes `eq`, `ord` and `storable` when its base is, never in `int` or `float`, so a generic can't do arithmetic on an id. A range of a claimed table, `ropes[2..5]`, starts again at 0, so it is a plain slice; `ropes[..]` keeps the brand. A table claims the brand that indexes it:

```ents
type RopeId = brand u32
type CellId = brand u32
type Slot = brand u32#8

func f(ropes: [RopeId]Rope, r: RopeId, c: CellId, s: Slot, squares: [Slot]u32) {
  let a = ropes[r]               // ok
  let b = ropes[c]               // error: [RopeId]Rope is indexed by RopeId
  let q = squares[s]             // ok, proven by Slot's range: no check
  for id, rope in ropes { ... }  // id: RopeId
}
```

It costs nothing at run time: a brand is its base type in wasm. Five questions are open.

## 1. What does the host see?

An exported function takes or returns a brand: `export func rope_len(id: RopeId) -> u32`. In wasm it's an `i32` either way. The question is what the C header from `encantis lib`, the editor and the docs say, and whether a value from the host is checked as a brand.

| | A. The base type | B. A named alias | C. Refused at the boundary |
|---|---|---|---|
| C header | `uint32_t id` | `typedef uint32_t RopeId;` then `RopeId id` | n/a |
| Host can pass any integer | Yes | Yes (C typedefs don't check) | n/a |
| What the brand promises | Inside the module only | Inside, and documents intent outside | Nothing crosses unbranded |
| Cost | None | A typedef per brand in the header | Exports need a wrapper taking `u32` |

**Recommendation: B.** The host can't be held to a brand anyway, so nothing is checked, but the name carries the intent into C and TypeScript for free. A brand of a ranged type is still checked against its range at entry, as any ranged parameter is.

```poll
id: brand-boundary
A: The host sees the base type
B: The host sees a named alias of the base type (recommended)
C: Brands can't cross the boundary
```

## 2. Is part of a branded string still branded?

`type Name = brand []u8`. What is `name[0..3]`, and what is `name.len`?

| | A. Plain | B. Keeps the brand | C. Nothing passes through |
|---|---|---|---|
| `name[0..3]` | `[]u8` | `Name` | error: `(name as []u8)[0..3]` |
| `name.len`, `name[i]` | `u32`, `u8` | `u32`, `u8` | errors, through `as` |
| Reasoning | A part of a name isn't a name | A slice of a path is still a path | A brand is opaque, as integer brands are |
| Friction | Low | Low | High for strings |

**Recommendation: A.** Reading a branded string (`.len`, indexing, slicing) is what strings are for, and a part of one is a plain `[]u8`. Making a brand still takes `as`.

```poll
id: brand-slice
A: Reading passes through, and a part is a plain []u8 (recommended)
B: Reading passes through, and a part keeps the brand
C: Nothing passes through: as first, like integer brands
```

## 3. Should a generic type be able to be a brand?

`Set(K, hash, eq)` already can't be mixed with a set of another `hash`/`eq` pair (#376). But a plain struct with the same fields still converts to a `Set`, so `Set(...)` can be forged from parts. A brand of a generic type, `func Set(...) -> type => brand (...)`, would close that.

| | A. Allow `brand` in a generic type's body | B. Generic types stay aliases |
|---|---|---|
| Forging a `Set` from a plain struct | Refused implicitly; a deliberate `as` still works | Allowed |
| Constructing one inside `lib/set.ents` | `(...) as Set(K, hash, eq)` | A plain struct literal |
| New rules | None: a brand is a brand wherever it's written | None |

**Recommendation: A.** It's the same feature, and it stops a plain struct passing for a container by accident. It doesn't protect the container's invariants from a deliberate `as`; that would need construction private to its module, a separate feature (fourth review, [§5.15](../docs/design/type-system.md#515-after-the-fourth-review)).

```poll
id: brand-generic
A: A generic type's body can be a brand (recommended)
B: Generic types stay structural aliases
```

## 4. Which brands can claim a table?

A table claims its index brand: `[RopeId]Rope`. If `B = brand u8`, a `[B]T` can have 300 elements, and the last 44 can't be indexed by any `B`; `for id, x in t` would wrap.

| | A. `brand u32` and `brand u32#N` only | B. Any integer brand, with the length checked |
|---|---|---|
| `[RopeId]Rope`, `RopeId = brand u32` | yes | yes |
| `[Slot]u32`, `Slot = brand u32#8` | yes: 8 elements | yes |
| `[B]T`, `B = brand u8` | error: claim with `brand u32#256` | yes: its length is checked to be at most 256 where the table is made or loaded |
| Storing ids in memory | a `RopeId` is 4 bytes | a `brand u8` id is 1 byte |
| Cost to implement cleanly (Rust) | Low: one rule where `[B]T` is written | Low: one more check at each birth of such a table |

Either way, a branded index says which kind of table it's for, not which table it came from. If B is ever needed it covers unsigned brands only, and a `brand u8` table can hold 256 elements (its length needs a wider type than the brand).

**Recommendation: A.** In registers every id is an i32 anyway, and a ranged brand already gives a small fixed table. B is worth it only if tables of 1-byte ids in memory turn out to matter.

```poll
id: brand-table-base
A: Only brand u32 and ranged brand u32#N can claim a table (recommended)
B: Any integer brand, with the table's length checked against its range
```

## 5. How is a brand made?

*Added on 2026-12-08, from the owner's comment on question 3: "Any time `as` is used, that's an exception and it's a red flag in design if it's used for non-exceptional uses."*

Today a typed value becomes a brand only through `as`, and an untyped literal becomes one wherever one is wanted. So making an id, or a `Set` inside `lib/set.ents`, is written as a cast, and any module can forge either.

A type can already be called to make a struct, `Vec(T)(p, 0, cap)`. A brand could be made the same way:

```ents
// in ropes.ents, which declares it
export type RopeId = brand u32
export func add_rope(r: Rope) -> RopeId {
  ...
  return RopeId(count)           // made by calling the type
}

// in set.ents
export func Set(comptime K: type: eq, comptime hash: (K) -> u32, comptime eq: (K, K) -> bool) -> type =>
  brand (table: []mut ?K, len: u32)
export func set(...) -> Set(K, hash, eq) => Set(K, hash, eq)(table, 0)

// in another module
let r = add_rope(x)              // ok: ids come from ropes.ents
let bad = RopeId(7)              // A: error, RopeId is made only in ropes.ents
let n = r as u32                 // reading a brand as its base: as, in every option
```

| | A. Call the type, in its own module only | B. Call the type, anywhere | C. `as`, as now |
|---|---|---|---|
| Making a brand | `RopeId(n)`, in the declaring module | `RopeId(n)` anywhere | `n as RopeId` anywhere |
| An untyped literal for a brand (`rope(0)`, `let who: Name = "rope"`) | in the declaring module only | anywhere | anywhere |
| Forging an id or a `Set` elsewhere | impossible | possible, and visible | possible, as a cast |
| A container's invariants | protected: only its module makes one | not protected | not protected |
| `as` into a brand | no | no | yes |
| Reading a brand, `r as u32` | `as` | `as` | `as` |
| Tests and data in another module | through the module's functions, or a test in that module | as now | as now |
| Cost to implement cleanly (Rust) | Low: a call of a brand type, checked against the module it is in | Low | None |

**Recommendation: A.** It takes `as` out of ordinary construction, as the owner asked, and gives a brand the one guarantee it lacked: a value of it was made by its own module, so a `Set`'s table and length, or an id's range, can be trusted. Reading a brand as its base stays an `as`, the one place a brand is deliberately left. The cost falls on code that makes ids outside their module, which should be rare: ids come from the table that issues them.

```poll
id: brand-make
A: Make a brand by calling its type, only in the module that declares it; no as into a brand (recommended)
B: Make a brand by calling its type, anywhere; no as into a brand
C: Keep as, and untyped literals, as the ways to make a brand
```
