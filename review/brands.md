---
title: "Review: branded types"
description: Three open questions about Encantis's branded types, brand u32 and the tables that claim them.
---

# Branded types: the open questions

**Decided already** ([type-system.md §5.13 and §5.14](../docs/design/type-system.md#513-branded-types)): `type RopeId = brand u32` is an opaque id. An untyped literal becomes one, and a typed value takes a brand, or leaves it, only through `as`. A brand compares with the same brand or a constant, and nothing else. A table claims the brand that indexes it:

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

It costs nothing at run time: a brand is its base type in wasm. Three questions are open.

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
| Forging a `Set` from a plain struct | Refused | Allowed |
| Constructing one inside `lib/set.ents` | `(...) as Set(K, hash, eq)` | A plain struct literal |
| New rules | None: a brand is a brand wherever it's written | None |

**Recommendation: A.** It's the same feature, and containers are where an invariant (the table's size and hashing) most needs protecting.

```poll
id: brand-generic
A: A generic type's body can be a brand (recommended)
B: Generic types stay structural aliases
```
