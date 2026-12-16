# Design note: the type system and its inference

**Status:** decided by the owner on 2026-12-04, after three outside reviews. A fourth review (2026-12-08) found statements that were wrong and rules left unspecified: [§5.15](#515-after-the-fourth-review) corrects the first and states the second, and the choices it raised are open on the [design review](../../review/soundness.md). This is the design the Rust compiler starts from (#293). The language audit ([audit.md](audit.md), #367) follows from it, and its removals are reflected here. Each section keeps the options, their pros and cons and the recommendation, as the record of why; the decision is stated where it differs from the recommendation. The decisions:

| Question | Decision |
|---|---|
| Core (§4) | **B:** bidirectional checking with local type variables, solved per function |
| Widening (§5.2, §5.14) | **W2, narrowed:** bounds solved for numbers only; everything else unifies exactly or takes one coercion at a typed site. **A variable takes the widest type its typed uses accept,** and **an operator's operands meet at one of their own types,** never a third |
| Struct widening (§5.2) | **A field declared with a concrete type never widens.** Abstract types stay through generic types (`Pair(T)`, inferred from uses) and through literals with no declared type, whose fields are decided by their uses (L2) |
| Literals (§5.1) | **L2:** a literal is typed by its uses |
| Overloading (§5.3) | **O2:** none. Operations reach a generic as comptime function parameters, and a generic type can take them, `Set(K, hash, eq)`, so its operations find them through the type (done in #376) |
| Generics (§5.5) | **R2:** checked once. The only requirements are built-in classes (`num`, `int`, `float`, `eq`, `ord`, combined with `+`; `storable` was dropped, §5.19); a literal in a generic must fit every type of its class |
| `if comptime` (§5.6) | **C3:** removed |
| Ranges (§5.8) | **N2:** an interval analysis after inference. **A proof never changes a type:** an unproven index is an error outside `if let` and `??` |
| Spatial safety (§5.12) | **S2:** pointers valid by construction, with `unsafe` hatches. Full Rust semantics ruled out |
| Linear types (§5.9) | **Minimal linear types** (2026-12-08): no copying, no discarding, no storage in memory; operators never apply; a structural `linear T` qualifier, with `linear x` and `consume m` (2026-12-09); no `keep`, no linear type arguments; newest-first release is the allocator's contract. **Regions:** poisoning only for now; full regions or nothing more, later. `reset` asserts `at <= top` |
| Fields of a type parameter (§5.10) | **P1:** none. A type parameter is opaque, and field requirements (P2) stay open for later |
| Recursion under `--checks none` (§5.12) | **Refused** unless bounded. Monkey Fist's four recursive searches become worklists for that build (audit.md) |
| Soundness (§9) | **Registers trusted, memory checked when read:** validate pointer-bearing values on load; check or prove every register birth; plain pointers have no default; ranged casts checked or `unsafe`. Allocator memory is ordinary (the write-only rule was dropped once loads validate) |
| After Codex's review (§5.1, §5.2, §5.5, §5.9) | **W2 narrowed** to numbers, with exact unification and single coercions elsewhere. **Integer constants stay integers** (`7 / 2` is 3). ~~`T: storable` for memory~~ (dropped, §5.19), **uniform indexing** (`xs[i]` is the element, `&xs[i]` a row pointer), and the classes `num`, `int`, `float`, `eq`, `ord`. Marks only in registers, `top_address()` split from `mark()`, and `reset` asserts `at <= top` |
| After the second review (§5.5, §5.12, §9) | **`[N][M]T` is always nested arrays,** and a table of row pointers is written `[N]*[M]T`. **A plain pointer is never 0.** **Host-writable globals are validated when read,** imported ones once at start, and boundary values recursively. **Pointer casts can't enlarge an extent.** **Bulk operations check their spans.** **`--checks none` refuses unbounded recursion** |
| Branded types (§5.13, §5.14) | **Deferred to a later release** (2026-12-08). The design below is kept as the starting point: `type RopeId = brand u32`, an opaque id, and tables that claim their brand, `[RopeId]Rope` |
| After the third review (§5.14) | **A variable takes the widest type its uses accept** (the greatest lower bound of its typed uses, else the least of what flows in). **Operands meet at one of their own types,** never a third. **A proof never changes a type:** an unproven index is an error outside `if let` and `??`. **A literal in a generic must fit every type of its class.** Linear marks guarantee resets on normal exits only |
| From the language audit ([audit.md](audit.md)) | Removed, and so out of the type system: **host types** (`type X = host`, `?X`), **integer constants as plain pointers** (only `as` makes an address), `[NxM]T`, `[_]T`, `.wid`, `i128`, `i256`, `i512`, `match`, `memcpy`, and declarations with no value. Nested functions keep capture, write-back and self-recursion only (`*[!]T` and `*[?]T` came back in smaller forms, `*[!]T` and `*[#]T`: §5.16) |
| After the fourth review (§5.15) | **Corrected:** range proofs need relations between values, not only intervals; `at <= top` doesn't make resets last-in first-out; a brand has its base's comparisons, not all six; a counted array's count can change in memory; the guarantee is confinement to linear memory, not object safety. **Specified:** variable-to-variable flow, range copies, `?[]T` at a boundary, C string loops under `--checks none`, the embedder's obligations. **Open:** [soundness questions](../../review/soundness.md), and new questions on the [pointers](../../review/pointers.md) and [brands](../../review/brands.md) pages |
| Pointers (§5.16) | **Six pointer types, by where the extent comes from,** and type views that keep their source's extent. Only `data` declares a `mut` cell; pointers compare by identity within one type, and only `[*]T` is ordered; `p + n` moves elements; all four range forms stay. **The types:** `*T`, `*[N]T`, `[]T`, `*[#]T` (counted, a stored form of a slice, no indexing of its own), `*[!]T` (terminated, iterated), `[*]T` (unchecked). `?[]T` is distinct from empty; host pointers are one of the six; `&xs[i]`, `xs[a..b]` and `if let` on an index follow "a proof never changes a type" (2026-12-08) **Optional pointers:** every address is a valid `*T`; `?*T` is tagged and lossless, `!*T` uses 0 for none, for C, hosts and compact storage |
| FFI (§5.17) | **Level 2,** a C-shaped ABI, and the principle that Encantis can do anything hand-written WAT can: `type T = extern (...)` for C layout; `data`, cells and allocations aligned to their type; out-pointers as `data` cells, wrapped once with several results; no run-time function values and no host references for now (2026-12-08) |
| After the fourth review, decided (§5.15) | **Upper bounds flow back through copies;** newest-first release of marks is the allocator's contract, not checked statically (`marks-order-v2`, [linear review](../../review/linear.md)); **re-entry from the host traps under `--checks none`** unless the embedder allows it (2026-12-08). **Reopened:** address 0 and the top of memory, since the owner wants every address usable ([addresses and memory](../../review/memory.md)) |
| Addresses and memory (§5.18) | **Every address is usable,** 0 to the last byte; addresses `u32`, boundaries 64-bit; one object at most 4 GiB − 1 bytes. `?*T` is 5 bytes in memory; `?[]T` is none when both words are all ones; host may pass 0; `data x @ addr`; compiler data starts above 0; counted arrays point at their elements; slices compare by address and length (2026-12-08) |
| Gaps from Monkey Fist (§5.19) | `if let` and `??` on an index test the index, then an optional element; no `storable`; casts on number-class type parameters; a `none` literal, so `0` is always a number; less writable and optional in one conversion; empty slice default `(0, 0)`; a `let` or `global` without a value is written before it's read: per function, or per export for globals (2026-12-09) |
| Effects (§5.11) | ~~**E1:** inferred effects with no syntax~~ Removed (§5.20) until a rule needs them |
| Simplification pass (§5.20) | **Address 0 is null:** `?*T` is 4 bytes with 0 for none, and `!*T`, `nullable` and the tagged `?*T` are gone. **No counted arrays** (`*[#]T`). **An unproven index traps** unless proven (still an error under `--checks none`). **Globals always take a value.** **Linear types deferred** past the Rust rewrite. **No effects** (2026-12-10) |

**Why it comes first:** three of the eight patterns in #367 that made the TypeScript compiler fragile are type-inference problems:
- speculative checks that write and then undo;
- one rule enforced at many sites;
- generic bodies checked only through their instances.

The Rust compiler (#293) should start from an inference algorithm chosen on purpose. Several later audit questions follow from the choice: overloading, generics, literals and ranges.

**How to read it:**
- [Section 1](#1-what-encantis-asks-of-a-type-system) is what the language needs.
- [Section 2](#2-how-encantis-is-used-today) is how real code uses it.
- [Section 3](#3-the-algorithm-today) is the algorithm today.
- [Section 4](#4-the-core-algorithm-options) compares core algorithms, including Hindley–Milner.
- [Section 5](#5-decisions-for-each-encantis-feature) takes each Encantis feature in turn.
- [Section 6](#6-the-chosen-design-worked-through) works the chosen design through an example.
- [Section 7](#7-what-the-decisions-change) lists what it changes in the language.
- [Section 9](#9-what-makes-it-sound) is the soundness argument and its rules.
- [§5.14](#514-after-the-third-review) and [§5.15](#515-after-the-fourth-review) record the third and fourth reviews' corrections, which override earlier sections where they differ.

---

## 1. What Encantis asks of a type system

These hold today and are not up for change here. They are the constraints any design must meet.

1. **Every function signature is written.** Exports become wasm signatures, so a function's parameter and result types are part of its ABI, and today every function declares them. Inference is needed *inside* function bodies.
2. **Zero cost, little magic** (CLAUDE.md). A type exists only at compile time. Generics are monomorphized: each instance is the function written by hand, byte for byte. No type information exists at run time, and there are no vtables or boxing.
3. **Widening without casts.** A `u8` is used as a `u32`, an `i32` as an `f64`, a `*mut T` as a `*T`, a `*T` as a `?*T`, and a `*[4]u8` as a `[]u8`. Anything that loses information needs `as`.
4. **Untyped constants are exact.** `255` is a `u8` and `256` is not. `16777217` is not an `f32`. Each literal has to fit its type; an operator of constants is computed in its register's type and wraps there as any arithmetic does (decided 2026-12-15: no exception for constants; a lint for a constant expression that wraps is #535).
5. **Compile-time parameters**, `comptime T: type`, `comptime n: u32` and `comptime f: (T, T) -> bool`, put values into types: `[n]T`, `u32#n`, `*[a + b]u8`.
6. **Ranged integers**, such as `u32#8`, prove indexes in bounds with no run-time check.
7. **Flow facts:** `if let` resolves an optional, `x < 12` narrows a range, and an assignment ends narrowing.

## 2. How Encantis is used today

These are counts over the examples and `lib/` (97 files, 11,712 lines), and over Monkey Fist (27 files, 11,028 lines), taken from main on 2026-12-04, before #376 removed overloading and `if comptime`. They come from the parser's AST, or from a grep where marked with an asterisk.

| Feature | examples + lib | Monkey Fist | What it suggests |
|---|---:|---:|---|
| `let` with no type, `let x = e` | 712 | 1571 | Local inference carries most code already |
| `let` with a type | 180 | 76 | |
| …of which only type a number: `let x: u32 = 0`* | 87 | 59 | Today's untyped `let x = 0` is an `i32` at once. These would be inferred |
| Typed literals, `5:u8` | 453 | 110 | Many are there to steer inference |
| `as` casts* | 412 | 863 | |
| Method-form calls, `x.f(a)` | 181 | 888 | The receiver's type must be known where the call stands |
| Generic functions | 77 | 54 | |
| `comptime T: type` parameters* | 127 | 213 | |
| Generic types, `-> type`* | 20 | 30 | |
| Comptime function parameters, `comptime f: (T, T) -> bool`* | 8 | 24 | Already an explicit way to pass an operation |
| Comptime value parameters, `comptime n: u32`* | 44 | 16 | |
| `if comptime`* | **0** | **0** | Used only in the reference and tests |
| Names shared by several functions (overloads) | 2 names: `hash`, `eq` | 2 names: `hash`, `eq` | Both only in `set.ents`, as the key operations a generic set calls |
| Ranged types written, `u32#N`* | 84 | 12 | |
| `if let` / `??`* | 53 / 71 | 125 / 47 | |
| Optional types, `?T`* | 21 | 248 | |

Three of these findings shape the options below:
- **Overloading has one real use:** giving a generic set `hash` and `eq` for each key type. A user type's `hash` and `eq` live in its own module, such as Monkey Fist's `mech.ents` and `codes.ents`, and the set's generic body finds them at the *call site* (`callAtSite`, `usedSite` in CLAUDE.md). That is a type class in all but name, resolved by the most complex lookup in the checker.
- **`if comptime` is unused in real code,** yet it's the feature that keeps a generic body from being checked once, by itself (§5.6).
- **Generics are almost all containers or take their operation as a parameter:** `Vec(T)`, `Map(K, V)` and `Set(K)` treat `T` as opaque, and `sort` takes `comptime before`. The exceptions need `==` (`find` and `contains` in the examples) and `hash`/`eq` (sets and maps).

## 3. The algorithm today

The TypeScript checker is **bidirectional in spirit, without type variables**:
- Each expression is inferred with an optional *expected type* passed down.
- A literal takes the expected type if it has one, or else a default the moment it's seen: `let total = 0` is an `i32` there and then.
- A generic call decides `T` from "the first argument that can decide it" (reference §8.2) and never from the expected result type.

Where the answer depends on something not yet known, the checker *tries*. A "look" (`alone`, `fits`, `peek`, `attempt`) checks an expression speculatively, then rolls back what checking wrote. It does this for:
- overloads;
- method calls;
- branches that must agree;
- generic bodies nothing instantiates (`probeGenerics`).

A generic body is never checked as itself, only as each instance with its parameters replaced.

Consequences, from the burn-down (#367):
- Speculation needs rollback, and every new table is a new leak.
- Rules about conversion must be repeated in every construct a value passes through.
- Facts about generics exist only per instance.
- The first use of an untyped `let` can't inform its type:

```ents
func sum(xs: []u32) -> u32 {
  let total = 0             // an i32, decided here
  for x in xs { total += x }  // today: cannot assign u32 to i32
  return total              // today: cannot assign i32 to u32
}
```

That function is wrong today and needs `let total: u32 = 0`, or `0:u32`. 146 lets in our code are written that way.

## 4. The core algorithm: options

### What Hindley–Milner gives, and where Encantis departs from it

Classic HM (Damas–Milner, Algorithm W):
1. Give every unknown type a **type variable**.
2. Walk the program and **generate equality constraints**.
3. **Solve them by unification.**
4. **Generalize** what's left over at each `let`, making it polymorphic.

It needs no annotations at all and finds the most general (principal) type.

| HM ingredient | Fit for Encantis |
|---|---|
| Type variables and unification | **Yes.** This is the missing piece in §3: `total`'s type becomes a variable that its uses decide. |
| Constraints gathered, then solved | **Yes.** It ends speculation. Nothing is tried and undone; constraints are collected, and the solver answers once. |
| Let-generalization, implicit polymorphism | **No.** Polymorphism in Encantis is explicit (`comptime T: type`) and monomorphized, and signatures are written for the ABI. A local `let` never needs to be polymorphic. |
| Whole-program inference of signatures | **No.** Exports need concrete types, and errors would surface far from their cause. |
| Equality only, no subtyping | **This is the real tension.** Widening (§1.3) is a subtype relation, and HM with subtyping loses principal types unless it's restricted (§5.2). |

So the question is not "HM or not". It's **how much of HM's machinery to put inside function bodies, and how to fit widening into it.**

### The candidates

- **A. Today's design, formalized.** Expected types are passed down, and literals default at once. Speculation is kept, but each look becomes a pure function returning its result, so nothing needs rollback.
- **B. Bidirectional checking with local inference variables.** Bidirectional checking *with* local type variables inside each body. Constraints are solved per function. Widening is handled by *bounds on variables over the number lattice* (§5.2). Each signature is a fixed type. This is close to Rust, Swift and C#, plus Encantis's widening. It's Pierce and Turner's "local type inference" (2000), with HM's unification inside a body.
- **C. Full HM with algebraic subtyping (MLsub, Dolan 2017).** Principal types *with* subtyping, which could infer signatures. Sound and elegant, but types are shown as unions and intersections of bounds, so error messages are hard.
- **D. Plain HM, equality only.** Unification with no widening inside inference: every widening becomes an `as`, or a coercion only where both types are already known.

| | A. Today, formalized | **B. Local variables, bounded (recommended)** | C. MLsub | D. Plain HM |
|---|---|---|---|---|
| `let total = 0; total += x` | Refused, as today | Infers `u32` | Infers `u32` | Infers `u32` |
| Widening (`u8` passed as `u32`, joined branches) | As today | As today: variables have lower and upper bounds | Yes, fully general | Lost inside inference: more `as` |
| Order of statements matters | Yes: the first use decides a literal | No: bounds are solved together (§5.2) | No | No, but more is refused |
| Error messages | Local, as today | Local: "`total` gets a `u32` here and must be an `i32` there" | Hard: inferred types are bounds | Local |
| Annotations needed | More than now | Fewer than now | Fewest | Fewer, but more casts |
| Speculation and rollback | Kept, as pure looks | **None** | None | None |
| Fit with `comptime` types and monomorphization | As today | Good: parameters are fixed types inside a body (§5.5) | Poor: it wants polymorphic, not monomorphized, generics | Good |
| Research risk | None | Low: a well-trodden design | High | Low |
| **Cost to implement cleanly** (#367) | Patterns 1 and 3 stay; pure looks are still many checks | Low: one constraint generator and one solver per body, and one coercion point | High: a novel solver and a novel error presentation | Lowest, but it gives up a §1 requirement |

**Recommendation: B.** It keeps every §1 requirement, removes speculation entirely, and needs fewer annotations than today. What it asks of the language is in §5 and §7.

## 5. Decisions for each Encantis feature

Each subsection shows the feature today, the options and a recommendation. The choices are mostly independent, but §5.3 and §5.5 go together.

### 5.1 Untyped literals and constants

**Today:** a constant with no type is exact until it meets a type, and then it must fit that type exactly. Where nothing gives it a type, it defaults at once: `i32`, `i64` if it doesn't fit, or `f64`. A constant expression takes the type it meets "all the way down to its literals" (`7 / 2` is 3.5 where an `f64` is wanted).

**Options:**
- **L1, today's rule:** the default is applied at the literal.
- **L2, a literal is a type variable with a class**, `{int}` or `{float}`, as in Rust and Haskell. Its value is exact, and it's checked against its type when the type is solved. It defaults (`i32`/`i64`, `f64`) only if the end of the function leaves it unsolved.

| | L1 | **L2 (recommended)** |
|---|---|---|
| `let total = 0` then a `u32` use | Error | `u32` |
| `let n = 5; let m: u64 = n` | Error today (`cannot assign i32 to u64`) | `u64` |
| Exactness (`256` no `u8`) | Kept | Kept: checked when solved |
| `7 / 2` | 3.5 where an `f64` is wanted, as today | 3 everywhere: integer constants stay integers (decided, below) |
| Defaults that surprise | At the literal, often | Only for values nothing constrains |
| Cost to implement cleanly | Many sites decide early (pattern 3) | One rule in the solver |

**Recommendation: L2.** It also shrinks the 146 lets typed only to type a number, and many of the 563 typed literals.

**Integer constants stay integers (decided after Codex's review).** Today a constant expression takes the type it's used as "down to its literals", so `7 / 2` is 3.5 where an `f64` is wanted and 3 where an `i32` is. Under L2 that would change the meaning of existing code:

```ents
func half() -> f64 {
  let x = 7 / 2      // today an i32, 3; under L2 the return would make it 3.5
  return x
}
```

So the rule is dropped. Arithmetic on integer constants is integer arithmetic, done exactly, and its result is an `{int}` that then meets its type: `7 / 2` is 3 everywhere, and the `f64` gets 3.0. A float literal anywhere in a constant expression makes the expression a float one, as today. This is a small breaking change for code that relies on `7 / 2` being 3.5, and it's simpler to explain.

### 5.2 Widening: subtyping, coercion sites or bounds

Widening is a partial order: `u8 ≤ u16 ≤ u32 ≤ u64`, `u32 ≤ i64`, `i32 ≤ f64`, `*mut T ≤ *T`, `*T ≤ ?*T`, and so on (reference §2.10, "Every Implicit Conversion"). Inference has to say what an unknown type is when values of several types flow into it.

**Options:**
- **W1, coercion only at sites where both types are known.** An unknown target is *unified* with the first type that reaches it (Rust). Simple, but order-dependent: `let v = a_u8; v = b_u16` is refused, while the reverse order is accepted.
- **W2, bounds on variables, solved over the lattice.** Each variable collects *lower bounds* (types flowing in: an initializer, assignments, branch results) and *upper bounds* (where it flows: arguments, returns, typed lets). When the body is done:
  - the variable is the greatest lower bound of its upper bounds, the widest type every typed use accepts, if that satisfies its lower bounds (decided in §5.14; the first draft took the least upper bound of the lower bounds, which made an accumulator as narrow as what is added to it);
  - with no upper bounds, it's the least upper bound of its lower bounds;
  - with neither, a literal default applies;
  - the solution must satisfy every bound.

  The lattice is small and fixed: numbers, `mut` to const, plain to optional and array to slice. Structured types (tuples, structs, pointers' targets) take part as their parts do, as today, or are unified exactly (see the open question).
- **W3, general subtyping** (MLsub, option C above).

| | W1 | **W2 (recommended)** | W3 |
|---|---|---|---|
| `if c { a_u8 } else { b_u16 }` | Error, or the first branch's type | `u16`, as today | `u16` |
| `let v = 0; f_u8(v); g_u64(v)` | Depends on order | `u8`, the greatest lower bound of the uses | `u8` |
| `let t = 0; t += x_u8; return t` with `-> i32` | `i32` if the literal defaults first | `i32`, the widest its uses accept (§5.14) | `i32` |
| `let v = a_u8; v = b_u16` | Error | `u16` | `u16` |
| Errors | "expected u8, found u16" | "`v` takes a `u16` at line 3, but goes to a `u8` at line 5" | Hard to state |
| Order-independent | No | Yes | Yes |
| One place enforces conversion rules (pattern 3) | Coercion function | Solver plus coercion function, one lattice | Solver |
| Cost to implement cleanly | Lowest | Low: one lattice, which already exists as a table | High |

**Recommendation: W2.** It's what Encantis already promises (branches join to the widest type, values widen where they flow), stated once as a solver. The lattice table in the reference becomes the solver's definition, which helps the reference too.

**Narrowed after Codex's review (decided).** The conversion table is not a lattice:
- It isn't transitive: `*[1]u32` converts to `[*]u32`, and `[*]u32` to `*u32`, but `*[1]u32` doesn't convert to `*u32`.
- Joins aren't unique: `i32` and `u32` both reach `i64` and `f64`, and neither of those is below the other.

So W2 is narrowed to what it's needed for:
- **Numbers only, in the solver.** A variable's bounds are solved over the integer chains and `f32 ≤ f64`. A join exists only when it is unique, and joining a signed and an unsigned type of one width, or an integer and a float, is an error asking for a cast, as mixed `i32`/`u32` arithmetic is today. A result context never chooses an operand type: an operator works in the type its operands meet at.
- **Operands meet at one of their own types (§5.14).** The other operand converts to it in one exact step (`u8` to `u32`, `u32` or `i32` to `f64`), so `total as f64 / xs.len` is an `f64` division. The solver never invents a third type: `u32 + i32` is an error, since it would need an `i64`. Integer-to-float conversion happens only there and as a single coercion at a typed site, never as a join of a variable's bounds.
- **Upper bounds come only from typed sites:** arguments, returns, typed `let`s and stores into a typed place. An operator's result doesn't flow back into its operands.
- **Everything else unifies exactly:** structures, pointers and their targets, slices, optionals and function types.
- **The other conversions** (mutable to const, plain to optional, array to slice, pointer and length to slice) are **single coercions at typed sites**: where a value of a known type meets a known type (an argument, a return, a typed `let`, an assignment, a field), one step of the table applies, never a chain.
- ~~**Method receivers are fixed where the call stands**~~ (§5.4; withdrawn on 2026-12-15, §5.19: a method call is the call it is, and a receiver is a register as any argument is).

**Struct values (decided).** Today a struct value widens field by field when no wasm value changes (`(x: i8, y: i8)` to `(x: i32, y: i32)`). The owner decided: **a field declared with a concrete type never widens,** so struct, tuple and array values unify exactly. Two things stay abstract until their uses decide them: a generic type's fields (`Pair(T)`, with `T` inferred from uses), and a literal with no declared type, whose fields are each typed by their uses (L2), element by element.

### 5.3 Overloading (functions that share a name)

**Today:** any functions may share a name if their parameter types differ. A call picks one by argument types, with literals adapting, and refuses ambiguity. Generic bodies also find functions at the instance's *call site*. That's how `Set(K)` finds `hash(k: Cell)` in Monkey Fist's `mech.ents`.

**Why it matters for inference:** picking an overload needs the argument types, while the arguments' types (literals, `let`s still unsolved) may depend on which overload is picked. That cycle is why today's checker speculates. Under B, an overloaded call is a *deferred constraint*: it's resolved when its argument types are solved, or it reports "type annotations needed". That's workable (Swift does it, with a known cost: exponential solver time on some expressions), but it's the one part of B that isn't straightforward.

**Options:**
- **O1, keep overloading as it is,** resolved as a deferred constraint.
- **O2, no overloading.** Each name is one function. Sets and maps take `hash` and `eq` as comptime function parameters, which already exist: `Set(K, hash_cell, eq_cell)`, or `hashset(K, bits, hash_cell, eq_cell)`.
- **O3, no free overloading, but named requirements** (traits-lite, §5.5 R2). The set says `comptime K: type where hash(K) -> u32, eq(K, K) -> bool`, and the operations are resolved once `K` is known, by the type's declared operations. Overloading becomes "one function per name *per type in a requirement*", and nowhere else.

| | O1 | O2 | **O3 (recommended, with R2)** |
|---|---|---|---|
| Real uses kept | All (2 names) | Sets and maps pass two functions | All, written as requirements |
| How `Set(K)` finds `hash(k: Cell)` | Site lookup (`callAtSite`), today's most complex rule | It is passed in | Declared on the type, found by `K` |
| Effect on inference | Deferred constraints, and a solver that can blow up | None | Resolved after `K` is solved: one lookup, no search |
| Errors | "ambiguous for (u8)" | Ordinary | "Cell has no `hash`, required by Set(K)" |
| Breaking change | None | `set.ents`'s callers, and Monkey Fist's three key types | `set.ents`, and how a key type gives its `hash` |
| Cost to implement cleanly | High (patterns 1 and 3) | Lowest | Low |

**Recommendation: O3 if R2 is chosen in §5.5, else O2.** O1 makes B considerably harder for a feature used for two names.

**Decided: O2,** with no named requirements: R2's requirements are only the built-in classes, and an operation a generic needs is a comptime function parameter. #376 implemented it, with one addition from #377: **a generic type can take comptime function parameters,** `Set(comptime K: type, comptime hash: (K) -> u32, comptime eq: (K, K) -> bool) -> type`. The functions are part of the type, so `Set(Cell, h1, e)` and `Set(Cell, h2, e)` are different types, and a set can't be used with a pair other than the one it was built with. A function whose parameter's type gives a generic type one of its own comptime function parameters, such as `add(comptime K, comptime hash, comptime eq, s: *mut Set(K, hash, eq), k: K)`, finds them through the argument's type, so the call is `seen.add(c)`, and the pair is named once, where the set is made: `hashset(Cell, bits, hash_cell, eq_cell)`. Still open: a plain struct with the same fields still converts to such a type (see the open questions of §5.13).

### 5.4 Method-form calls, `x.f(a)`

**Today:** if `x`'s type has no member `f`, `x.f(a)` is the call `f(x, a)`. It's used 888 times in Monkey Fist.

Under B, the receiver's type must be known *where the call stands*, because it decides between a field and a function. The rule is Rust's: at a `.`, solve the receiver's variable with the bounds so far, and if it's still unknown, report "the type of `x` must be known here". In practice receivers are parameters, struct-typed `let`s and calls, all known. This isn't a language change, only a stated rule, and it's the one place where order matters, as an error and never as a different meaning.

**Recommendation:** keep the feature, and state the rule in the reference. (A later feature review can ask whether `f` should be found only among functions whose first parameter is `x`'s type. With O2 there's one `f` anyway.) **Decided:** kept. Under O2, a method call can also leave out comptime function parameters that the receiver's type gives (`seen.add(c)`, §5.3). **Decided on 2026-12-15 (§5.19):** `x.f(a)` means exactly `f(x, a)`. Whether it is a method call depends on the type of `x`, since members win, but nothing more is fixed there: uses flow into a receiver as into an argument, and an untyped receiver has its whole-function type.

### 5.5 Generics: checked once, or per instance

**Today:** generic bodies are templates. They state no requirements (reference §8.3), and each instance is checked with its arguments substituted. An error shows "in larger(T = Pt)". The editor knows nothing inside an uninstantiated body except what #366's probe recovers.

**Options:**
- **R1, templates, as today.** Check per instance, and make the editor's view a best-effort symbolic check that may say nothing.
- **R2, checked once against stated requirements.** A type parameter is a *rigid* type variable inside the body, opaque except for what its declaration says:
  - built-in classes, for the few operator uses: `T: eq` (`==`, `!=`), `T: ord` (`<` and the rest), `T: num`, `T: int`, `T: float` (`T: storable` for memory, below, was dropped in §5.19);
  - (proposed, not taken) user requirements that name functions, as in §5.3 O3. Under O2 a generic takes such functions as comptime function parameters instead.

  The body is checked once. An instance only substitutes, and can't fail except through range proofs (§5.8). Still monomorphized, still zero cost.
- **R3, hybrid:** check once with rigid variables, and let an operation the declaration doesn't cover fall back to per-instance checking, as C++ concepts are optional.

| | R1 | **R2 (recommended)** | R3 |
|---|---|---|---|
| Errors | At the call, "in sort(T = Pt)" | At the generic's declaration, or at the call, "Pt is not ord" | Both kinds |
| Editor facts in unused generics | Probe (pattern 4: the #366 bugs) | Complete, from the one check | Partial |
| What a generic needs is visible | Only by reading the body | In its signature | Partly |
| Code to change | None | Generics that use `==`, `<` or arithmetic on `T` gain a class. `hash`/`eq` are passed as functions (O2). Containers (`Vec`, `Map`'s storage) need no class (`storable` was dropped, §5.19) | Few |
| `if comptime` on a type parameter | Works | Needs §5.6 | Works, unchecked |
| Cost to implement cleanly | High: per-instance facts, probes, site lookup | Low: one check, and instances substitute | Highest: both paths |

**Recommendation: R2.** The usage data says almost every generic is a container, or already takes its operation as a comptime function, so the requirement lists would be short and few. Monkey Fist's 54 generic functions would mostly need none. **Decided: R2,** with built-in classes only.

**Comptime values in types.** Inside a body checked once, `[a + b]u8` and `[b + a]u8` must be recognised as the same type without numbers. The recommendation is to **normalize lengths as linear expressions over the comptime parameters** (sums of a constant times a parameter, plus a constant). Equal normal forms are the same type; anything else isn't, and needs a cast or a different signature. That covers every length in our code (`a + b`, `n * 2`, `n - 1`), and is decidable and simple. Non-linear lengths (`a * b`) compare only as written.

**Refined after Codex's review (decided):**
- **Memory needs a class** (superseded: dropped in §5.19, since linear types are never type arguments). Linear values can't be in memory, so a body that puts a `T` in memory (`*T`, `[]T`, `sizeof(T)`, `alloc(T, n)`) requires `T: storable`: every type except one that holds, at any depth, a linear value. (Host references were the other kind; the audit removed host types, and they'd join this rule if they return.)
- **Indexing is uniform, and `[N][M]T` is always nested arrays (decided after the second review).** Today `*[N][M]T` is a *table*, N row pointers four bytes apart, and `xs[i]` on it gives a row pointer, so in a generic `xs[i]` would change type when `T` is an array. From now on `[N][M]T` in memory is N rows of M elements laid out one after another, what `[NxM]T` is today, and `xs[i]` is always the element's value, a whole row; `&xs[i]` is a pointer to it. A table of row pointers is written as what it is, `[N]*[M]T`. One layout, no special case, and `[NxM]T`, now redundant, is removed (audit.md).
- **Finer operator classes.** One `num` class would promise operations some numbers don't have, like `%` on floats or `<<` on anything but integers. The classes:
  - `num`: `+ - * /`, unary `-`, and comparisons;
  - `int`: `num`, plus `%` and the bitwise operators;
  - `float`: `num`, plus what the reference gives floats;
  - `eq` and `ord`: just their comparisons, also for pointers and `bool` where the reference allows them.

  Each class promises exactly what the reference defines for every type in it. Every integer type is to have every integer operator, so that the classes need no exceptions: division and remainder for `u128`, `u256` and `u512`, missing today, are to be implemented (§5.14). A literal in a generic must fit every type of its class, so it never makes an instance fail (§5.14).
- **What an instance can still refuse.** Checking once covers types, not every number. An instance still checks:
  - range proofs (§5.8);
  - that lengths are legal (at most 4294967295 elements, and a byte size that fits a `u32`);
  - comptime arithmetic that has no value, such as division by zero.

  These are the only errors an instance can give, and each names the instance.

### 5.6 `if comptime`

**Today:** only the branch taken exists in the instance, so the branches may have different types, and the other branch may call what doesn't exist for that instance. That's how `pow(e - 1, x)` stops at `e == 0`. It has no uses outside the reference and tests.

**Options:**
- **C1, keep it as it is.** Then R2 can't check a body containing one without choosing a branch, which brings pattern 4 back for those bodies.
- **C2, both branches are checked**, and must agree in type with each other and with the rest of the body. Only the chosen branch is *emitted*, and instances are only requested on the taken path, so recursion still ends at `e == 0`.
- **C3, remove it.** Recursion on values is written with a run-time `if`, or not at all.

| | C1 | **C2 (recommended)** | C3 |
|---|---|---|---|
| `pow(comptime e, x)` | Works | Works: both branches have type `u64` | Not expressible as a zero-cost chain |
| A branch that wouldn't type-check for some instance | Allowed | Refused | n/a |
| Fit with R2 | Breaks it | Fits | Fits |
| Real uses | 0 | 0 | 0 |
| Cost to implement cleanly | High | Low | Lowest |

**Recommendation: C2,** keeping the zero-cost recursion that's its reason to exist. **Decided: C3,** removed. The owner chose removal, since nothing uses it.

### 5.7 Optionals and flow facts

`if let`, `??`, and "narrowing ends at the first assignment" are **flow typing**. They depend on where in the body a value is, not just on its type.

**Recommendation:** keep flow facts **outside the solver**. Inference solves `?*T` and `*T` as types. A separate pass over the typed body knows, at each point, which optionals are resolved and which ranges are narrowed (TypeScript's control-flow analysis, run after the types are known instead of mixed into them). This doesn't change the language. It fixes where the rule lives, so the 'one rule at many sites' pattern can't recur. **Decided**, and sharpened by §5.14: a flow fact or a proof never changes a type. Inference finishes first, and these passes only accept, refuse or remove a check.

### 5.8 Ranged integers

A range, `u32#8`, is a refinement of `u32`: the same type, with a proof attached. Options:
- **N1, ranges are types inside inference,** as today: `x & 7` has type `u32#8`, and every operator has a range rule in the type checker.
- **N2, ranges are erased for inference and proven by an analysis.** Inference sees `u32`. An abstract-interpretation pass over the typed, monomorphized body computes each value's interval, using today's rules (`x & K`, `x % K`, `x >> K`, `x + K`, the loop counter, comparisons). It checks every index and every place a `u32#N` is required. A written `u32#N` in a signature is a requirement the pass checks at call sites, and an assumption inside the body.
- **N3, refinement types with a solver** (Liquid types): general, needs an SMT solver. Out of proportion.

| | N1 | **N2 (recommended)** | N3 |
|---|---|---|---|
| What can be proven | Today's rules | Today's rules, plus narrowing that's easier to state | Much more |
| Interaction with inference | Ranges in every bound and join | None: inference stays on plain types | Heavy |
| Errors | "index type u32#9 may exceed *[8]u32 bounds" | The same, from the analysis, which can show why: "`i + 1` is at most 8" | Solver output |
| Generics checked once (R2) | Needs symbolic ranges in the body | The analysis runs on each instance, with numbers | Symbolic |
| Cost to implement cleanly | High (pattern 3: every operator) | Low: one interval domain, one pass | High |

**Recommendation: N2.** It also means range errors in generics are found per instance, which is the one place R2 keeps instance errors. They're bounds errors, not type errors.

**Decided: N2, and a proof never changes a type (§5.14).** Today an unproven index on a slice of slices or of optionals gives an optional element, so the proof would decide a type after inference. Instead `xs[i]` always has the element type, and the pass reports an index it can't prove; `if let` and `??` ask for the checked form. A branded table's index is proven by its brand's range (`[Slot]u32` with `Slot = brand u32#8`, §5.14).

**Corrected after the fourth review (§5.15): intervals alone aren't enough.** `if i < xs.len { xs[i] }`, with neither value bounded by a constant, is the commonest proof in real code, and an interval domain can't make it. The pass also keeps facts relating two register values (`i < xs.len`, `j <= i`), dropped when either is assigned again. It's still one pass with no solver.

### 5.9 Linear types: allocator marks, and how far toward regions

The owner asked for this to be designed now, to see how hard it is (2026-12-04). The goal is **correctness**, not native safety: §5.12 S2 already keeps every access inside linear memory.

#### What real code does

Monkey Fist allocates almost entirely from the bump stack (`lib/stack.ents`):

| | Monkey Fist |
|---|---:|
| Marks taken, `let m = mark()` | 111 |
| `reset(...)` | 111 |
| Other reads of `mark()`, such as `assert mark() == settled` | 11 |
| `defer reset(...)` | 96 |
| `alloc(...)` | 196 |
| `free` of an allocation | 0 |
| A mark kept in a global across calls (`settled` in `weave.ents`) | 1 global, 4 assignments |

The discipline is: take a mark, `defer reset(scope)`, and allocate anything that must outlive the scope *before* taking the mark. The examples' `lib/` follows the same discipline.

There are four bug classes, from cheapest to catch to dearest:
1. **A mark never reset:** a leak until an outer reset.
2. **A mark reset twice.**
3. **Marks reset out of order:** resetting an outer mark, then an inner one, moves the top *up* into freed space.
4. **A pointer used after the reset that freed it.**

#### Layer 1: linear tokens (catches 1 and 2)

A type can be declared **linear**: each value of it must be used *exactly once* on every path through a body.

```ents
linear type Mark = u32               // in lib/stack.ents

export func mark() -> Mark => ...
export func reset(m: Mark) { ... }   // takes it: m is used up

func knotted(g: *mut Geo, paths: []?[]Pt) -> bool {
  let scope = mark()
  defer reset(scope)                 // uses scope on every way out
  ...
}
```

**Rules:**
- Passing a linear value by value, returning it, or storing it in a struct field *uses it up*.
- A `defer` that uses it counts on every exit.
- Using it again, or reaching the end of its scope unused on any path, is an error:
  - "`scope` is never reset on the path through `return` at line 40";
  - "`scope` was used up at line 12".
- A struct or tuple with a linear field is linear.
- **A linear value lives only in registers:** in locals, parameters, results and register structs, never behind a pointer or in memory. Two aliases of one pointer could otherwise each use the same mark up (found by Codex's review).
- **Reading the top isn't taking a mark.** `lib/vec.ents` calls `mark()` to ask where the top is, to grow the last allocation in place. That becomes `top_address() -> u32`, a plain address, and `mark()` is only for taking a token.
- **Inside the module that declares it, the type is its representation:** `lib/stack.ents` does arithmetic on a `Mark` as a `u32`. Outside, it's opaque.
- Reading a linear value without using it up, like `assert mark() == settled`, needs a non-consuming parameter. Two choices:
  - a parameter mode, `func same(keep a: Mark, b: Mark) -> bool`;
  - or no special mode, and the function hands the value back, `func at(m: Mark) -> (Mark, u32)`.

  The mode is simpler to use.
- **Globals can't hold a linear value,** since no path analysis covers them. `weave.ents`'s `settled` would keep a plain address: one explicit `unmark(m) -> u32`, and one marked `unsafe` way back.
- **Generics:** a type parameter can't be a linear type unless it's declared `comptime T: linear type`. A container that copies its `T` is otherwise unsound.

**How it's checked:** a flow pass over the typed body, the same kind as §5.7 (flow facts) and §5.8 (intervals). It tracks, at each point, which linear values are live. Loops must leave the set as it was, and `break`, `continue`, `return` and `when` are paths like any other. It's one more fact in the existing flow pass, not a new kind of analysis.

**Cost:** about one pass plus `defer`'s exits, which codegen already enumerates. It doesn't touch inference. It's moderate work, and none of #367's patterns: it's one rule in one pass.

**What it costs code:**
- `let scope = mark()` with `defer reset(scope)` is unchanged.
- Two marks in Monkey Fist are never reset by name, both in tests. Both are read as addresses: `weave.ents`'s `before` is compared with a later `mark()`, and `lib/stack.ents`'s `start` is the base of the array `extend` builds. They'd need `keep` reads or `unmark`; every other mark is reset already.
- The global mark needs `unmark` and `unsafe`.

**Not caught by the type:** out-of-order resets (class 3), since two live marks are each used exactly once. An earlier draft said the `assert` in `reset` catches them; it doesn't, since it only checks that the address is inside the stack. `reset` gains one comparison, `assert at <= top`, so a reset can never move the top *up* into freed space. That catches the harmful case, resetting an inner mark after an outer one, unless both marks have the same address (nothing was allocated between them), when the reset is harmless anyway. **Corrected after the fourth review (§5.15):** it doesn't make resets last-in first-out. After `reset(outer)`, new allocations can carry the top past a stale inner mark, and `reset(inner)` then passes the assert and frees memory that belongs to the outer scope's later allocations. That stays inside memory, so it's a logic bug, not a safety one. A static ordering rule in the flow pass would catch it ([marks-order](../../review/soundness.md)). One-shot use also needs exact rules for field projections, destructuring, overwriting a variable that holds a live mark, and passing a `keep` value on: these are details of the flow pass.

#### Layer 2: regions (catches 3 and 4)

Every pointer from `alloc` would carry the mark, or region, it was allocated under. A reset of that region would end every pointer into it, and an inner region would have to be reset before an outer one.

```ents
export func guide(g: *mut Geo, paths: []?[]Pt, budget: i32, prefer: []i32) -> Solved {
  let moves = vec(i32, prefer.len)   // in the caller's region
  let scope = mark()                 // region r opens
  ...
  moves.push(i)                      // push may grow moves: in which region?
  ...
  reset(scope)                       // r closes
  return Solved(Yes, moves.items(), 0) when done
}
```

This is where it gets hard, and Monkey Fist shows why:
1. **Every allocating function needs a region in its signature.** `vec`, `push`, `alloc`, `zeroed` and each function that returns memory, 196 allocations' worth of call chains, would say which region they allocate in. `fn push<'r>(v: &'r mut Vec<T>)` in Rust terms.
2. **The bump stack always allocates at the top, the innermost region.** So `moves.push(i)` inside `scope` is a real use-after-reset bug *if* `push` grows the vector: the new buffer is freed by `reset(scope)`. `guide` is correct only because `vec(i32, prefer.len)` reserved enough room. A region checker can't see capacity, so it would refuse this correct code unless `push` is split into a growing and a non-growing form, the second trapping if it's full.
3. **A global mark** (`settled`) has no region a body can see.

**Cost:** region variables in signatures, region inference inside bodies, and an outlives check. That's Rust's lifetime system for one allocator, and it would refuse correct code that depends on capacity. This is the line the owner drew: "full rust semantics are overkill".

#### Recommendation

**Decided by the owner on 2026-12-08** ([linear review](../../review/linear.md), with ChatGPT's review). Linear types in their minimal form are in the next release; this replaces the `keep` mode and the static ordering of marks below:
- **Three rules: no copying, no discarding, no storage in memory.** Each live linear binding is moved or taken apart exactly once on every path that exits its scope normally. A move transfers the obligation and fulfils nothing. Overwriting a live binding is discarding it. A `defer` that consumes a token reserves it until it runs. A register struct or tuple holding a linear value is linear, moves only as a whole, and is taken apart only completely. A loop body can't leave a token taken in it live across the back edge.
- **Operators never apply to a linear value** (`linear-ops` A). It is only moved or taken apart.
- **Linear is a structural qualifier, like `mut`** (`linear-kind` A, 2026-12-09, replacing `linear-open` A's opaque `Mark(x)` and `let Mark(x) = m`). `linear T` is a type: the obligation belongs to the value, so it travels through calls, returns and assignments. `linear x` adds the obligation and `consume m` removes it, giving the plain type; both work in any module. No declaration is needed (`type Mark = linear u32` is an ordinary, optional alias), there is no binding form (`let scope = linear top`), and no type imports. `linear` stands in front of the whole type (`linear u32`, `linear *T`); `*linear T`, `[]linear T`, `?linear T` and `linear linear T` are refused. `consume` is an error on a value that isn't linear, and removes an explicit `linear` qualifier only: a struct of linear fields is taken apart completely, and each field consumed. Linearity, identity (a brand, later) and opacity (later) are three independent properties.
- **No `keep`** (`linear-keep` C). Reading the stack's top is `top_address()`; anything else moves the token in and returns it.
- **A linear type is never a type argument** (`linear-generic` A), nor an optional's or enum's payload, nor in an exported or imported signature, in this release.
- **Newest-first release is the allocator's contract** (`marks-order-v2` A), not a rule of linear types: `reset` keeps `assert at <= top`, and a debug mode may check ordering.
- **Regions: poisoning only in this release.** The owner: "I either want full regions or the most simple thing possible." Local diagnostics (E) are not chosen; whether full regions come later stays open, and would need allocation and rewind as operations the compiler knows (ChatGPT's correction).

- **Layer 1, linear marks: yes** (decided, with the `keep` parameter mode). It's a small, explicit feature that catches leaks and double resets with no run-time cost, and it fits `defer` exactly. Host resources can use the same `linear type` when they appear.
- **Layer 2, regions: no.** `reset` asserts `at <= top` against out-of-order resets. A cheap debugging aid could be a `--checks` mode that poisons freed stack memory, so a use after reset fails loudly in tests at no cost in release.
- **Affine, without linear,** catches only double resets, which `defer` already makes rare. Linear is the useful one here.

### 5.10 Row polymorphism: generics over "any struct with these fields"

**Today:** because generic bodies are templates (R1), a generic can read `v.len` or `p.x` on a `T`, and any struct with that field works. That's duck typing, checked per instance. Under R2 a rigid `T` is opaque, so such a body would be refused unless its requirement says what fields `T` has.

**Options:**
- **P1, no field access on a type parameter.** Generics reach fields only through generic types they define themselves, such as `Vec(T)`'s `.len`, which is a concrete struct with `T` inside.
- **P2, field requirements (row polymorphism, restricted):** `comptime T: type where T has (x: f32, y: f32)`. Inside the body, `p.x` is known to be an `f32`. Each instance still compiles to the concrete field offset or register, so it stays zero cost and needs no vtable.
- **P3, full row polymorphism** with row variables in inferred types. It would only pay off with inferred signatures, which §1.1 rules out.

| | P1 | **P2 (recommended, if any code needs it)** | P3 |
|---|---|---|---|
| Generic over structs that share fields | Not expressible | Yes, stated in the signature | Yes, inferred |
| Fit with R2 | Fits | Fits: a requirement like any other | Needs inferred row types |
| Cost to implement cleanly | Lowest | Low: one more kind of requirement | High |

**Count:** no generic body in the examples, `lib/` or Monkey Fist reads a field of a value whose type is a type parameter. The 42 places that look like one are method-form calls on such a value:
- in Monkey Fist, `s.put(x)` in `abi.ents` and `codes.ents` calls the comptime function parameter `put: (S, i32) -> S`;
- in the examples, `k.hash()` in `generics/set.ents` called the `hash` overload; since #376 it calls the set's comptime `hash` parameter.

Both resolve under R2: a method on a type parameter's value finds a comptime function parameter or a requirement (§5.4).

**Recommendation: P1,** leaving room for P2 if code ever needs it. **Decided: P1.**

### 5.11 Effects

The owner asked for this to be designed now too. An effect is something a function does besides return a value. Encantis has six that matter:

| Effect | Comes from |
|---|---|
| `writes` | stores to memory, assignments to globals; `alloc` and `reset` write the stack top |
| `reads` | loads from memory, reads of mutable globals |
| `host` | calls of imported functions |
| `traps` | `assert`, `unreachable`, division by zero, an integer cast that traps, memory checks in `--checks bounds`, and the checks of validate-on-load and of pointer births (§5.12), which remain in every mode |
| `allocates` | a write to an allocator, a subset of `writes` worth naming |
| `loops` | possible non-termination (a `loop`/`while` with no bound, recursion) |

**What they'd be used for:**
- **Comptime evaluation** needs functions with no `host` and no `writes` outside their own locals. Today comptime evaluates constants and conditions only, and `if comptime` is gone (C3), so this matters only if comptime grows to call functions.
- **`encantis lib` and FFI:** the C header could say which exports may trap, so a caller knows which need `wasm_rt_impl_try()`. That's useful under S2, where loads can't go out of bounds, so "doesn't trap" becomes a real property.
- **Documentation and the editor:** hover shows "reads memory, may trap".
- **Optimisation:** binaryen already infers what it needs, so this adds nothing here.

#### Options

- **E1, inferred effects, no syntax.** The compiler computes each function's effects from its body and its callees, over the call graph's strongly connected components, so recursion works. Instances of generics and comptime function parameters are *monomorphized*, so each instance's effects are concrete: `sort(i32, xs, ascending)` is pure in `ascending`'s effects with no effect variables at all. Effects show in hover and in the C header, and are required only where a rule needs them, such as comptime evaluation.
- **E2, declared effects, checked.** A signature states them, `func f(x: u32) -> u32 !traps`, and the body is checked against them. A comptime function parameter then needs an effect *variable*, so that `sort` traps only if `before` does: effect polymorphism, Koka-style.
- **E3, algebraic effects and handlers** (Koka, OCaml 5). Functions *perform* effects and callers *handle* them: exceptions, generators and async as one feature. Compiling them needs stack switching, which wasm 1.0 doesn't have, or a CPS transform. That costs at run time and isn't "little magic".

| | **E1 (recommended)** | E2 | E3 |
|---|---|---|---|
| New syntax | None | An effect list on signatures | Effects, `perform`, handlers |
| Effect polymorphism needed | No: instances are concrete | Yes, for comptime function parameters | Yes |
| What it gives | Facts in hover, the C header, comptime | Guarantees stated in signatures, as an API contract | New control flow |
| Breaks code | No | Only where annotations are written | No, but it's a large feature |
| Zero cost | Yes | Yes | No: stack switching or CPS |
| Cost to implement cleanly | Low: a call-graph pass after checking | Moderate: effect variables in the checker | High |

**How hard is E1?** One pass after type checking:
1. Collect each body's direct effects.
2. Propagate them over the call graph to a fixpoint.

Function values are only comptime and monomorphized, so there are no indirect calls to be imprecise about. Host imports are `host`, and may be declared with fewer effects if the host promises it. It's about the size of today's unused-function warning, which already walks the call graph.

**How hard is E2?** It's E1 plus a check against the declared set, plus effect variables for comptime function parameters. The variables are the hard part: a signature like `sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool ! e) ! e + writes` is where effect systems become hard to read.

**Recommendation and decision: E1.** It's nearly free given monomorphization, it answers the practical questions (which exports trap, what comptime may call), and it leaves room for E2 later. A function could then *declare* what E1 infers, as a checked promise, without effect variables, by refusing declared effects on generics with function parameters.

### 5.12 Spatial safety for native code with no checks

**Why it matters:** `encantis lib --checks none` compiles to C with no check on any load or store. There, an address outside linear memory reads or writes the *host program's* memory, so the wasm sandbox argument doesn't apply. (`guard` gives the same zero per-access cost on 64-bit hosts through guard pages, so `none` matters most for 32-bit and embedded targets.)

**The owner's direction (2026-12-04):** full Rust semantics (ownership, borrows, lifetimes) are ruled out: "at that point people would just use rust". Encantis aims for spatial safety that costs nothing per access, with temporal bugs left to the programmer, as in C and Zig.

**What has to be proven:** every access must land in `[0, memory size)`. An earlier draft said that wasm memory never shrinks, so a use after free or after a reset stays inside linear memory and is only a logic bug in the module. Codex's review showed that is wrong once memory holds pointers:

```ents
func stale() -> u8 {
  let m = mark()
  let old = alloc(*[1]u8, 1)     // a slot holding a pointer
  old[..] = byte
  reset(m)
  let n = mark()
  defer reset(n)
  let words = alloc(u32, 1)      // the same slot, reused
  words[..] = 0xfffffff0
  return old[0][0]               // loads the overwritten "pointer", then reads through it
}
```

The load of `old[0]` is in bounds, but it reads an invalid pointer, and the next load goes outside memory. A byte copy over stored pointers and a host that passes a valid `**u32` pointing at an invalid pointer do the same. So a pointer *value* read from memory has to be validated too: see **Validate on load** below.

**Today:**
- Indexes are proven: ranges, `if let` and `??` on `*[N]T` and slices.
- Optionals are resolved before use, and const pointers aren't written.
- But a pointer itself is trusted to cover what it points to, and it's made in ways nothing checks:

| Source of an unproven address | examples + lib | Monkey Fist |
|---|---:|---:|
| `[*]T` (many-pointer) in a parameter or field | 23 | 93 |
| Casts to a many-pointer (`as [*]T`) | 57 | 179 |
| Casts to any pointer (`as *T`, `as [*]T`) | 93 | 235 |
| Frames, `*[!]T`, scanned to a terminator | 9 | 0 |
| Pointers and slices an export is given by the host | every export that takes one | every export that takes one |

**What the casts are for, in Monkey Fist:**
- Most are an allocation typed by hand, then sliced: `let out = alloc(total * 4) as [*]mut i32`, then `out[0..total]`. 97 of its many-pointer types are `[*]mut i32`.
- The rest reinterpret a host buffer of `i32`s as structs: `((&base[k]) as [*]Pt)[0..n]`.

`metrics.ents` (30), `hexbuild.ents` (28), `gridgen.ents` (15) and `square.ents` (12) have most of them.

**Options:**
- **S1, trust pointers, as today.** `none` is safe only if the program is correct.
- **S2, pointers valid by construction, checked once where they're born.** A `*T`, `*[N]T` or `[]T` always covers memory inside linear memory (`addr + size ≤ memory size`), so loads and stores through it need no check. A pointer is born:
  - from `data`, proven at compile time;
  - from a typed allocator, `alloc(T, n) -> []mut T`, with one comparison or `memory.grow` per allocation (its memory may be stale, which validate-on-load makes safe);
  - from an export's parameters, checked at entry;
  - from a reinterpreting view, `view(T, bytes)` checked once for size, in place of `as [*]T`, for a type with a known byte representation (§5.16).

  Integer-to-pointer casts, many-pointer indexing and arithmetic, and frame scans become the explicit escape hatches, marked `unsafe`. (The audit since removed frames, `*[!]T`: a library function scans a `[*]u8` for its zero, as many-pointer indexing.)
- **S3, as S2, but the hatches get checked forms instead of `unsafe`:** a many-pointer must become a slice, with a length, before it's indexed. That leaves no unchecked hatch at all, except casting an integer to a pointer.

| | S1 | **S2 (recommended)** | S3 |
|---|---|---|---|
| `--checks none` is safe | Only for correct programs | Outside `unsafe`, yes | Yes, except integer-to-pointer casts |
| Cost per access | None | None | None |
| Cost elsewhere | None | One check per allocation, per export entry and per view | The same, plus a length carried where code has a many-pointer today |
| Code to change | None | Hand-typed allocations become `alloc(T, n)`, host buffers become views, and the rest is marked `unsafe` | As S2, and every many-pointer that's indexed carries a length |
| Fit with "little magic" | — | Good: the checks are at visible places, and `unsafe` shows the rest | Good |
| Cost to implement cleanly | — | Low: validity is checked at the coercion sites and pointer births | Low |

**Recommendation and decision: S2.**
- It keeps C-level control: many-pointers and casts stay, just marked.
- It makes `none` safe for all code outside `unsafe` blocks.
- Most of Monkey Fist's casts go away with a typed allocator and a view, so the `unsafe` that remains is small.

**Decided after Codex's review: validate on load.** Values in registers are trusted, since every way one is made is checked or proven. A value loaded from memory is checked once, where it's loaded, when its type has invalid bit patterns:
- a pointer or slice: its extent is inside memory (one comparison, two for a slice: `ptr + len × sizeof(T) ≤ memory size`, without wrapping);
- an enum: its tag names a variant;
- a `bool`: normalized to 0 or 1;
- a ranged integer: below its bound.

A failed check traps. Plain numbers and structs of them load as today. **The cost, stated per value brought into registers (corrected after the second review):**
- a pointer: one comparison of its widened end, `addr + sizeof(T) ≤ memory size`;
- a slice: its header, address and length together, `addr + len × sizeof(T) ≤ memory size`, in 64-bit arithmetic;
- a whole struct, tuple or array read into registers: each pointer-bearing field or element it brings in, so a loaded `[N]*T` is N checks;
- an enum: its tag, then the payload that tag selects;
- a slice of pointers: the header once, then each pointer as it's loaded.

Never per access: a pointer loaded once and used in a loop is checked once, and what it points to isn't scanned. `lib/text.ents`, which works on `[]u8`, pays nothing per byte. `Ring.push`, `Map`'s probes, the linked list's `next` and `sort` on pointer-bearing types pay one check per such load. This closes stale pointers after a reset, byte copies over pointers, and host data with pointers inside it, and makes reading uninitialized or stale memory harmless for safety: it's a logic bug, like use after reset.

**Every way a value is born in a register (decided):**
- **A constant address** (`64 as *u32`: since the audit, an integer becomes an address only through `as`) is checked at compile time against the module's initial memory size (0 included, §5.16). Any other integer-to-pointer cast is `unsafe`.
- **A slice from a pointer and a length,** `(ptr, len)`, is checked where it's made.
- **`[*]T` to `*T`** is `unsafe`: a many-pointer has no length to check against.
- **An export's parameters** are checked at entry: pointers and slices for extent, ranged integers against their bound, enums for their tag, and narrow integers and `bool`s for their range.
- **An imported function's results** are checked the same way.
- **Plain pointers have no default.** Today `let p: *u32` is null, and address 0 is real memory in wasm. Since the audit every `let` and `global` takes a value anyway; a named result, a struct field or an array element that would be a plain pointer with no value is an error, and `?*T` is the type that may be none.

**Call depth (decided after the second review): `--checks none` refuses unbounded recursion.** `none` doesn't count call depth, so recursion with no bound (a walk of a tree that could be cyclic) can exhaust the host's native stack while every access is valid. `encantis lib --checks none` refuses a module whose call graph has a cycle, unless the compiler can bound its depth (such as recursion on a comptime value, which instances unroll). Recursive code uses `guard` or `bounds`, or is rewritten with an explicit worklist. Non-recursive code pays nothing. **Monkey Fist does recurse** (an earlier count looked only at top-level functions): `search` and `deepen` in hex.ents and square.ents, `visit` in metrics.ents and `step` in hexbuild.ents are recursive nested functions. The owner kept the rule; those four become worklists for a `--checks none` build.

### 5.13 Branded types

**Deferred to a later release (owner, 2026-12-08).** Nothing in the first release needs brands: no example or Monkey Fist code declares an id type, and branded tables reach into indexing, loops and range proofs. Adding them later breaks nothing. This section, §5.14's rules for brands, §5.15 point 5 and the [brands review](../../review/brands.md) are kept as the starting design. The owner's votes there (the host sees a named alias; a part of a branded string keeps the brand; a generic type's body can be a brand; only `brand u32` and `brand u32#N` claim a table) and the open question of how a brand is made (calling its type, in its own module only, rather than `as`) carry over. `Set(K, hash, eq)` keeps telling sets apart by their functions (#376), which is not this feature.

**Requested by the owner (2026-12-04):** branded numbers and strings, so that an index into one table can't be used for another, and a plain integer can't stand in for either.

**Today:** `type Name = T` is only an alias. `type Meters = u32` and `type Feet = u32` are both `u32`, and either passes where the other is wanted (reference §2.11). The checker has an undocumented `@Name` prefix for "unique" types; brands replace it.

**Decided:**

```ents
type RopeId = brand u32
type CellId = brand u32
type Name = brand []u8

func rope(id: RopeId) -> *Rope => ...

let r: RopeId = 3          // an untyped literal becomes a brand, as it becomes any type
let c = 5 as CellId        // a typed value takes a brand only through as
rope(c)                    // error: cannot assign CellId to RopeId
rope(n)                    // with n: u32, error: cannot assign u32 to RopeId
let k = r as u32           // out of a brand only through as, too
let same = r == 3          // bool: a brand compares with the same brand or a constant
let next = r + 1           // error: a brand has no arithmetic (§5.14); write (r as u32 + 1) as RopeId
let who: Name = "rope"     // a string literal takes a string brand
```

The rules (rule 4 as decided in §5.14):
1. **Syntax: `brand T` in the type position,** for any `T`: `brand u32`, `brand u32#64`, `brand []u8`, `brand *Node`. `type A = B` stays an alias, so a brand is always visible where it's declared.
2. **Untyped literals adapt** to a brand as to any type: `rope(0)`, `let r: RopeId = 3`, and a string literal for a brand of `[]u8`. A *typed* value, such as a `u32` variable, a value of another brand or a call's result, takes a brand only through `as`.
3. **No implicit unwrap.** A brand is never used as its base type implicitly: `r as u32` reads it as a number. A brand isn't in the solver's widening chains (§5.2): it unifies only with itself.
4. **Brands are opaque ids (§5.14).** A brand compares against the same brand or an untyped constant with the comparisons its base has (corrected in §5.15: all six for a number, `==` and `!=` for a pointer, none for a slice), giving a `bool`, and nothing else applies to it. It indexes only a table that claims it, `[RopeId]Rope`; a plain array needs `as`. (The first draft let operators keep the brand and let a brand index any array; the third review showed both were too broad.)

**What it costs:**
- Nothing at run time: a brand exists only in the checker, and its wasm is its base type's.
- A new kind of `ResolvedType`, compared by its declaration.
- One rule in the coercion function: a brand meets only itself and untyped constants.
- Comparisons on a brand, and an index type on array and slice types (`[B]T`, §5.14).

The current alias rules stay as they are.

**Open, for the feature review:**
- **Brands at an export's boundary.** Probably the host sees the base type, and an exported parameter of a brand is checked like its base.
- **Slicing a brand of a slice.** `name[0..3]` could keep the brand or give a plain `[]u8`; the likely answer is plain, since a part of a name isn't a name.
- **Generic types.** A brand of an applied generic type, `brand Vec(u32)`, would also close the gap #376 leaves, where a plain struct still converts to a `Set(K, hash, eq)`, if `Set` is declared as a brand.
- **Brands of strings and pointers** have no operators beyond comparison either; whether `.len` and indexing pass through a brand of `[]u8` is for the feature review.

### 5.14 After the third review

A third review (ChatGPT, 2026-12-04) confirmed the architecture and found five places where the design said something wrong or left something open. The owner decided each one.

**1. A variable takes the widest type its uses accept.** The bounds rule in §5.2 picked the least type, so this function silently changed meaning:

```ents
export func twice(x: u8) -> i32 {
  let total = 0
  total += x
  total += x
  return total
}
```

Its only lower bound is `u8`, so under "least upper bound of the lower bounds" `total` is a `u8`, and `twice(200)` wraps to 144. Today it returns 400. The width of a value added in says little about the width the accumulator needs. **Decided:** a variable is the greatest lower bound of its upper bounds (where it flows), if that satisfies its lower bounds. With no upper bounds, it is the least upper bound of its lower bounds, as before.
- `twice`: the return gives `i32`, so it returns 400.
- `let v = 0; f_u8(v); g_u64(v)` is still `u8`, and `sum([]u32) -> u32` is still `u32`.
- **Upper bounds come only from typed sites:** arguments, returns, typed `let`s, and stores into a typed place. An operator's result doesn't flow back into its operands. So in `mean` (§6) `total` stays `u32`, and the division is an integer division.
- **What this rule leaves open:** a variable that flows into no typed site still takes the least type, so bytes summed and only compared with other `u8`s stay a `u8` and can wrap silently. The owner chose this rule knowing it. Where such a variable meets a constant that doesn't fit, as in `total > 1000`, that's an error, which catches the common case.

**2. Operands meet at one of their own types, never a third.** §5.2 refuses to join an integer and a float, yet §6 suggests writing `total as f64 / xs.len`, which has an `f64` and a `u32` operand. **The rule:** an operator's operands meet at the type of one of them, where the other converts to it in one exact step: `u32` to `f64`, `u8` to `u32`, `i32` to `f64`. The solver never invents a common type. `u32 + i32` is an error, since it would need an `i64`. `total as f64 / xs.len` is an `f64` division, and so is the widening example's `r * n` for `r: f64` and `n: i32`.

**3. A proof never changes a type.** Today a proven `names[i]` is a `[]u8` and an unproven one is a `?[]u8` (reference §4.7), so the range analysis would decide a type after inference had finished, and hover couldn't say what `p` is. **Decided:** `xs[i]` always has the element type. An index that isn't proven is an error, unless it is the operand of `if let` or `??`, which ask for the checked form. Inference finishes first, and the range pass (N2) only reports indexes it can't prove.

```ents
func size(i: u32) -> u32 {
  return names[i].len            // error unless i is proven in range
}
func size_or_zero(i: u32) -> u32 => (names[i] ?? "").len   // checked
```

Breaking: an optional element bound for later, `let e = names[i]`, becomes `if let e = names[i] { ... }` or `?? default`.

**4. A literal in a generic must fit every type of its class.** A generic is checked once (R2), so in `func f(comptime T: type: num, x: T) -> T => x + 300`, `300` must be a valid value of every type in `num`. It isn't one for `u8`, so the definition is refused, where it's written. `0`, `1` and `2` fit every `num`; `-1` fits no unsigned type. The author takes the constant as a `T` parameter, or narrows the class.
- **Class membership needs a table.** `/` and `%` are unimplemented for `u128`, `u256` and `u512` today (the audit removed the signed wide types), so as written those would leave `num` and `int`. Every integer type should have every integer operator, so that the classes stay as they are: implement wide division and remainder, rather than add a class.

**5. Brands are opaque ids** (deferred with brands, §5.13). This replaces rule 4 of §5.13. A brand compares with `==`, `!=`, `<`, `<=`, `>` and `>=` against the same brand or an untyped constant, and the result is a `bool`. Nothing else applies to it: arithmetic and indexing need `as` to its base (`ropes[r as u32]`, `(r as u32 + 1) as RopeId`). This is the simplest rule, and the strongest guarantee. It also settles two problems with the old rule:
- `s + 1` for a `Slot = brand u32#8` could be 8, which is no `Slot`;
- `ropes[cell_id]` passed whenever a brand indexed like its base.

**Tables claim their brand (decided after the owner asked whether opaque brands are useful without it).** Opaque brands on their own would push `as` to every place a table is indexed, `ropes[c as u32]`, and that cast erases the brand at exactly the site the brand was meant to protect. So an array or slice type can name its index type:

```ents
type RopeId = brand u32
type CellId = brand u32
type Slot = brand u32#8

data squares: [Slot]u32 = [0, 1, 4, 9, 16, 25, 36, 49]   // 8 elements: Slot's range gives the length

func f(ropes: [RopeId]Rope, r: RopeId, c: CellId, s: Slot) {
  let a = ropes[r]               // ok: a RopeId indexes it (checked against .len as usual)
  let b = ropes[c]               // error: [RopeId]Rope is indexed by RopeId, not CellId
  let q = squares[s]             // ok, and proven by Slot's range: no check
  for id, rope in ropes { ... }  // id: RopeId
}
```

- **`[B]T` for a brand `B`.** A brand of a ranged integer, `brand u32#N`, gives the length: `[Slot]u32` is a fixed array of `N` elements, and its indexes are proven by their type. A brand of an unranged integer gives a slice indexed by `B`, with its length checked as for `[]T`. `*[B]T`, `[B]mut T` and the other pointer forms follow.
- The index of a claimed array is its brand, or an untyped constant. A plain integer needs `as B`, which is the one deliberate place an id is made.
- **Its loop index has the brand:** `for id, x in ropes` gives `id: B`, so iteration needs no arithmetic on ids.
- **Unchanged:** a plain `[N]T` or `[]T` is still indexed by plain integers. A brand doesn't index one without `as`.
- **The syntax is unambiguous,** because a type name starts with a capital letter and a constant length doesn't (§1.3).
- **Layout and code** are the base array's. `[RopeId]Rope` is a `[]Rope` in registers and in memory, and converts to and from one with `as`.

**Corrected: linear marks after a trap.** §9 said a trap that skips a reset is harmless because "the module has stopped". It hasn't: the host may call the same instance again after a trap, and no deferred expression runs for the trapped call (reference §11). The bump stack is then left above the trapped call's mark. That's a leak, not unsafety: every pointer stays inside memory. **The guarantee is for normal exits:** on every path that returns, each mark is reset. A host that keeps an instance after a trap could call an exported `reset_all()` that sets the stack top back to its base (a proposal, for the feature review).

### 5.15 After the fourth review

A fourth review (ChatGPT, sent as an [agent report](../../review/agents.md) on 2026-12-08) agreed with the decisions, and found statements that were wrong and rules left unspecified. Below, **corrected** marks a statement that was false, **specified** a rule that was missing but follows from decisions already made, and **open** a choice, which is asked on the [design review](../../review/) with a recommendation, not decided.

**1. Variables flow into variables (specified; one choice open).** §5.2 and §5.14 solve one variable from its own bounds. A body is a graph: `let b = a`, `b = a` and a branch's result are edges between variables, which are different from widening at a typed site. The rule:
- **Lower bounds flow forward** along an edge: `b` gets `a`'s solution as a lower bound.
- **Upper bounds flow backward** along the same edges, never through an operator (decided 2026-12-08, `types-flow`). Without this, a copy hides the return from the accumulator: in `let t = 0; t += x; let r = t; return r` with `-> i32` and `x: u8`, `t` would be a `u8` and wrap, which is the bug §5.14 fixed for `twice`.
- **Solve to a fixpoint** over the finite chains, with a worklist (each bound only narrows or widens one way, so it terminates), then apply §5.14's rule to each variable. Every edge must then hold, `a ≤ b`, else an error naming both. The result can't depend on the order the body is walked in, and a test checks that.
- **A typed binding is a boundary:** in `let a = x; let b: u8 = a; g_u64(b)`, `a` gets the upper bound `u8` from `b`'s declared type, and nothing from `b`'s uses past it. `let a: u8 = …; let b = a` never widens `a`.
- **Literal fit, flow edges and operator operands are separate constraints,** not one unification of every numeric variable.

So `let a = 0; let b = a; f_u8(a); g_u64(b)` gives `a: u8` (the greatest lower bound of `u8` and, through `b`, `u64`) and `b: u64`.
- **A typed use changes a width (stated).** Under the widest-type rule, adding a use, such as returning a value as an `i32`, can widen a variable and so the arithmetic on it, before that line. Hover shows each solved type. Code whose meaning depends on an exact width, such as hashing and cryptography, writes the width down.

**2. Ranges need relations (corrected).** See §5.8: the pass keeps `a < b`-style facts between register values as well as intervals. A slice's `.len` in a register never changes, so `i < s.len` survives a call; a length read from memory doesn't (point 7). Specified after the review's second round: facts attach to versions of values (SSA, or the like), the pass is a worklist over the control-flow graph that joins at merges and iterates loops (not one forward scan), and arithmetic that can wrap is never treated as monotone unless overflow is excluded.

**3. `if let` on an element that is itself optional (decided 2026-12-08, §5.16).** For `xs: []?*Node`, `if let e = xs[i]` tests the index only and binds `e: ?*Node`; a nested `if let` tests the element. `??` likewise gives the element type.

**4. Linear marks don't order resets (corrected; the static rule decided 2026-12-08, `marks-order`).** See §5.9. The fix is static: the flow pass already knows which marks are live, in the order they were taken, so it can refuse using up a mark (resetting it, passing it, returning it) while a newer mark of the same function is live. A mark that comes in as a parameter is older than any the body takes. No run-time cost. Asked as [marks-order](../../review/soundness.md). If decided, it needs these rules too:
- **Several marks as parameters:** they're taken to be in parameter order, oldest first, and a caller must pass them that way; or, simpler at first, a function takes at most one mark it uses up.
- **Passing a mark on:** a caller can't give away an older mark while it keeps a newer one live, including as a `keep` argument.
- **Returned marks and joins:** where paths meet, each must have the same live marks in the same order; a loop must leave them as it found them.
- It's a discipline within the module's code; it says nothing about stale data pointers or what a re-entering host does. `keep` must not let a second token be used up, and linear values never cross the host boundary (§5.9 already).

**5. Brands (corrected; brands are deferred, §5.13).**
- **Comparisons are the base's:** a brand of a number has all six, a brand of a pointer `==` and `!=`, a brand of a slice none (rule 4 of §5.13, corrected).
- **Classes:** a brand is in `eq` and `ord` exactly when its base is, and never in `num`, `int` or `float`, so a generic can't do arithmetic on an id.
- **What a brand guarantees:** it stops accidental mixing and implicit structural conversion. A branded index says which kind of table it is for, not which table it came from. It doesn't stop a deliberate `as`, so it doesn't protect a container's invariants by itself; that would need construction private to a module, a separate feature.
- **Identity of a generic brand:** its declaration plus its canonical comptime arguments, interned once, so two `Set(u32, hash, eq)` written apart are one type, and two with different functions are two.
- **A range of a claimed table** (`ropes[2..5]`) starts again at 0, so it is a plain slice: keeping the brand would give old ids new meanings. The whole table, `ropes[..]`, keeps it.
- **Which bases can claim a table (open):** a `[B]T` with `B = brand u8` and 300 elements has elements no `B` can index, and `for id, x in t` would wrap. Asked as [brand-table-base](../../review/brands.md).

**6. C strings under `--checks none` (specified).** Read-only stops writes through that one pointer only: an alias, a reset or the host can still erase the zero. What keeps the loop inside memory is the check at each step, not read-only. Each loop step checks that the whole next element fits, `p + sizeof(T) ≤ memory size`, before loading it: a compare with the end as well as with zero, so the loop isn't free there (it is under `guard`). The element type is an integer (`u8`, `u16`, `u32`) or a pointer, never zero-sized. In `*[!]*[!]u8` the zero test comes before a pointer element is validated, since a zero element is the end, not an invalid pointer. `cstr(s)` gives a slice whose extent was checked when it was made; it doesn't promise the zero is still there afterwards.

**7. Counted arrays: the count can change (corrected).** The question as first written said nothing writes a `*[?]T`'s count. In memory something can: an aliasing write, a reset that lets the header's bytes be reused, or the host. A sound counted array loads the count, validates `p + 4 + count × size ≤ memory size` in 64 bits, and uses that copy only: a proof made from one read of the count doesn't cover an index that reads it again. Re-asked, and decided on 2026-12-08 as a stored form of a slice spelled `*[#]T` (§5.16), with these rules:
- **`.len`** first checks that the 4-byte header lies in memory, then gives the count as a plain number. It claims nothing about the elements: only `s[..]` and `for`, which check the whole span with the same copy of the count, do.
- **Layout:** the elements start at an offset aligned for their type, so a `u64` element follows the header after 4 bytes of padding, or the elements start at offset 0 and the header sits just before them. Aligned allocation alone doesn't align the elements.
- **What it saves:** with one reference, pointer and header are 8 bytes, as a slice is. It saves `4 × (k − 1)` bytes for `k` references to one array, and keeps tables of descriptors smaller. That should be measured before it's built.
- **Zero-sized elements** aren't allowed in one.

**8. Edge cases (specified, one open).**
- **Range copies** check both spans and that their lengths are equal before writing anything, and overlap as `memory.copy` does (as `memmove`). A zero length writes nothing. Both sides are evaluated before the check.
- **A `?[]T` at a boundary or a load:** address 0 with length 0 is none; address 0 with any other length is refused.
- **Pointer difference** isn't an operation, and a many-pointer to a zero-sized type can't be moved.
- **Whether two equal literals share an address** is unspecified, so `==` on their addresses is too.
- **The end of a full 4 GiB memory:** decided in §5.18: every address is usable, boundaries are 64-bit, and an empty slice at the top has the address `0xFFFFFFFF`.

**The invariant to enforce mechanically (from the review's close):** *untrusted memory becomes a validated register value in exactly one place.* The Rust compiler's typed IR should make that a property of its types, not a convention: a value loaded from memory, or from the host, is a raw value of a distinct kind in the IR, and the only way to a value of the language's type is one validating operation (a checked load, a boundary check, a checked view, `s[..]` on a counted array) or an `unsafe` conversion. Extent arithmetic, layout and validation each live in one place, so two lowering paths can't disagree. A generic aggregate or a representation-changing cast can't skip it, and a byte copy may copy invalid values, which the next typed load then checks.

**9. What the guarantee is (corrected).** §9's claim is confinement: every access lands inside linear memory, through extents that were checked. It isn't safety per object: a stale but valid extent can overlap another object's memory after a reset, and that is a logic bug, as use after reset is. `unsafe` code that hands a value to safe code must leave it valid: a lexical `unsafe` block can't make a forged pointer trustworthy after the fact.

**10. What the embedder owes (specified, one open).** Refusing recursion (§5.12) bounds the module's own call depth, not the native stack. Native code also needs:
- a stack deep enough for the module's deepest call chain: the generated header states that depth in calls, an input to the embedder's budget, not a size, since frame sizes and spills depend on the C compiler;
- calls back into the module from a host import (a callback re-enters an export) trap under `--checks none` unless the embedder allows re-entry when building the library (decided 2026-12-08, `embed-reentry` B): the flag is per instance, and cleared when a trap unwinds;
- one thread at a time on an instance;
- addresses taken through the current memory base after it grows.

**11. Testing the Rust compiler.** The review recommends, and this note adopts as the plan:
- differential tests against the TypeScript compiler for behaviour meant to stay the same;
- property tests for the numeric solver and for layouts;
- adversarial tests of the safety claim, under `--checks none` natively: corrupted stored pointers and headers, stale allocations, C strings with no zero, overlapping copies, and arithmetic at zero and at the largest sizes.
- conformance tests at the edges of memory (from the memory review): the last byte, empty slices at the top, allocator exhaustion, C string scans that reach the end, views and bulk operations at the largest sizes, and address 0.
- from the memory review (ChatGPT's list): a pointer to address 0 and to the last byte of a full memory, internally and at the boundary; an allocator whose top reaches 2³² without wrapping; the largest objects and views near the limit; empty suffixes at the top by different paths, compared; a `?*T` holding address 0 against none, and bad flags; `?[]T` with both words all ones against one; zeroed optional slices; zero elements in `*[!]*T`; counted headers below address 4, misaligned payloads and counts changed after a slice is taken; data placed at the last byte without a large segment, and overlapping placements.

### 5.16 The pointer model

**Decided by the owner on 2026-12-08,** after the [pointers review](../../review/pointers.md#the-model), which states it in full. Six pointer types, told apart by **where the extent comes from**:

| Type | Meaning | Extent | Size |
|---|---|---|---:|
| `*T` | single-value pointer | one element | 4 B |
| `*[N]T` | fixed array pointer | a compile-time constant | 4 B |
| `[]T` | slice | an accompanying length | 8 B |
| `*[#]T` | counted array | a stored count | 4 B, plus a 4-byte count once per array and padding for the elements' alignment |
| `*[!]T` | terminated array | a terminating zero | 4 B |
| `[*]T` | many-pointer | unknown | 4 B |

The notation is a small vocabulary: `*` address, `[N]` fixed extent, `[]` dynamic extent, `[*]` unknown extent, `#` stored count, `!` zero is special (the end of `*[!]T`, none for `!*T`), `?` optional, `mut` writable. Extent, mutability and optionality are independent.

Decided with it:
- **`[*]T` stays** as the one unchecked pointer: indexed or moved only in `unsafe`, or made into a slice with a checked `p[0..n]`.
- **`?[]T` stays distinct from an empty slice.**
- **`*[#]T` is a stored form of a slice** (§5.15 point 7). `.len` checks the header lies in memory and gives the count as a number; `for` and `s[..]` read the count once, check the whole span with that copy, and work on the slice. There is no `s[i]`, and the conversion to `[]T` is always written, `s[..]`. Its elements start at an offset aligned for their type, and zero-sized elements aren't allowed. Made by a `data` literal, `alloc_counted(T, n)` or a checked export parameter. `#` was chosen over `?` so that `?` only means optional.
- **A host pointer is one of the six,** as C means it; no seventh form takes its length from another parameter.
- **`&xs[i]` and `xs[a..b]` follow `xs[i]`** (§5.14): plain types, unproven only under `if let` or `??`.
- **`if let` on an index tests the index only,** and binds the element type, optional or not.

Decided with the rest of the pointers review (2026-12-08):
- **Only `data` declares a `mut` cell.** A `mut` literal in a function is an error: use `data` for a static cell or `alloc` for scratch. Constant literals stay where they are.
- **Pointers compare** with `==` and `!=` against the same pointer type; only `[*]T` is ordered. Other comparisons go through `as u32`. Whether two equal literals share an address is unspecified.
- **All four range forms stay:** `xs[a..b]`, `xs[a..]`, `xs[..b]`, `xs[..]`.
- **Moving a many-pointer counts elements:** `p + n` moves `n` elements, as `p[n]` indexes; a byte offset goes through `[*]u8`. There is no pointer difference, and a many-pointer to a zero-sized type can't be moved.
- **Type views keep their source's extent** (2026-12-08). `p.T` reads the same memory as `T`s, counted in `T`'s elements: on a `[]u8` of length `n`, `.u32` is a `[]u32` of `n / 4`; on a `*[N]U` it is a `*[N × sizeof(U) / sizeof(T)]T`; on a `*U` a `*[sizeof(U) / sizeof(T)]T`; on a `[*]U` a `[*]T`, unchecked and `unsafe` as before. So `ptr.u32[i]` is proven or checked like any index and needs no `unsafe` or `as`, and moving a view moves by its elements. Specified with it (the owner, and ChatGPT's third round):
  - **Only types with a known byte representation can be viewed** (the owner): types whose every bit pattern is a valid value, laid out the same everywhere. These are the fixed-width integers and `f32` and `f64`, and structs, tuples and arrays made only of them. Not `bool`, ranged integers, enums, pointers, slices or optionals, which have invalid bit patterns or a representation of their own. `p.T` is the shorthand for number types; `view(T, bytes)` (§5.12) is the same rule for a struct, tuple or array. Since every bit pattern is valid, a view's loads are never validated.
  - **A view is as mutable as its source:** `.u32` on a `[]mut u8` is a `[]mut u32`.
  - **Counts round down:** `.u32` on a `[]u8` of length 7 has one element; the last 3 bytes aren't part of it.
  - **Unaligned access is allowed,** as in wasm and in packed structs: a view needn't start at a multiple of its element's size. Native code reads it with loads that allow it. Alignment is checked only where an import requires it (§5.17).
**Optional pointers: `?*T` is tagged, `!*T` is a zero sentinel** (the owner, with ChatGPT, 2026-12-08). Every address is a valid `*T`, 0 included. Two optional pointers, told apart as `[]T` and `*[!]T` are:

| Type | Meaning | None is | Size |
|---|---|---|---:|
| `*T` | a pointer, to any address | n/a | 4 B |
| `?*T` | an optional pointer | a flag beside the address | two values in registers; in memory see [opt-ptr-layout](../../review/memory.md) |
| `!*T` | a nullable pointer: zero means none | address 0 | 4 B |

- `!` means **zero is special in the representation**, in both places it appears: `*[!]T` ends at a zero, and `!*T` is none at zero. `?` means a genuine optional that loses no value.
- **`*T` to `?*T`** and **`!*T` to `?*T`** are implicit and lossless.
- **Into `!*T`** (from a `*T`, or a present `?*T`) a pointer at address 0 can't be held, so the conversion is written out, traps on 0, and costs nothing where the range pass proves the address isn't 0: nothing implicit traps, and proofs remove checks without deciding what compiles. Its spelling is for the reference.
- **Use `!*T`** for C and JavaScript (a nullable C pointer, a nullable pointer an export returns to a host, a pointer field of an `extern` struct) and for compact storage. **Use `?*T`** otherwise.
- **`?[]T` is a genuine optional** too; whether it is 8 bytes by using the one impossible length is [addr-none-slice](../../review/memory.md). No `![]T` is needed.

This replaces "a plain pointer is never 0" (§9 rule 5).
- **Mutable forms:** `*mut T`, `*mut [N]T`, `[]mut T`, `*mut [#]T` (elements only, never the count) and `[*]mut T`. `*[!]T` is the one read-only exception: it has no `mut` form, so writing a C string means writing a buffer, then ending it with a zero.

### 5.17 FFI

**Decided by the owner on 2026-12-08** ([FFI review](../../review/ffi.md)), with a principle that reaches beyond FFI: *Encantis should let you do anything you would do in hand-written WAT, with much better tooling.* Level 2, a C-shaped ABI for WASI-like interfaces, where that doesn't conflict with the core principles:
- **C layout is a marker on the type,** `type T = extern (...)`, wasm32's C layout (a pointer is 4 bytes): size, alignment, offsets and tail padding computed in the one layout pass. Other structs stay packed.
- **`data` entries, literal cells and allocations start aligned to their type,** up to 8 bytes. Fields of a packed struct stay packed, so an import that needs an aligned pointer checks it where it crosses.
- **Out-pointers are `data` cells or allocations,** read only after a call succeeds; each WASI call is wrapped once, returning several results. An errno is a `u16`, not an enum, so an unknown code doesn't trap.
- **No run-time function values** and **no host references** for now. Both may come later, when a program needs them.
- Decided earlier: C strings are `*[!]T` (§5.16), host pointers are one of the six pointer types, and the boundary is checked (§9).

### 5.18 Addresses and memory

**Decided by the owner on 2026-12-08** ([memory review](../../review/memory.md)), from the principle that Encantis imposes no artificial restriction on wasm memory, and refined by ChatGPT's reviews:
- **Every address is usable,** 0 to the last byte of a 65,536-page memory. **Addresses and element counts are `u32`;** memory size, end boundaries, the allocator's top and extent checks are 64-bit, as wasm computes a 33-bit effective address. **One object is at most 4 GiB − 1 bytes,** in bytes, whatever its element type, so every view stays total; checked wherever a slice is made or loaded. Compiled code never forms an end address: slices are (address, length) and loops count.
- **An empty slice whose address would be 2³²** (the empty suffix of a slice ending at the last byte) has the address `0xFFFFFFFF`, whatever it was taken from, so equal empty suffixes compare equal however they were made. Other empty slices keep their address.
- **Optional pointers** are `?*T` and `!*T` (§5.16). **A `?*T` in memory is 5 bytes,** the address then a `u8` flag, packed like any field. A load checks the flag is 0 or 1 and ignores the address when it is 0; a stored none writes address 0.
- **A `?[]T` is none when both words are `0xFFFFFFFF`,** a pair no real slice can be (at most one byte remains at that address). So `[]T` to `?[]T` is free and keeps every slice. `if let` tests `(ptr & len) == 0xFFFFFFFF`, and a load tests for none before validating a present extent. Zeroed memory holds a present, empty slice at address 0, not none.
- **Zero-sized element types are not allowed in sequences in memory** (slices, arrays in memory, counted and terminated arrays), which removes their special cases from optionals and validation.
- **A host may pass 0 for a plain `*T`:** it is an address like any other, checked for extent. A pointer that may be `NULL` is a `!*T`. Native wrappers keep wasm offsets and native C pointers apart.
- **`data name @ address` places an entry exactly,** checked at compile time for overlap and alignment in 64-bit arithmetic, its count included for a counted array, whose `@` names the element address. The highest placed byte sets the minimum memory. An all-zero entry emits no data segment, since the module's own memory starts zeroed (an imported memory, if ever added, would need it written).
- **Compiler-placed data starts above 0,** so converting a pointer to it into a `!*T` costs nothing and never traps. A layout default, not a safety rule: address 0 stays usable by placement. The owner, voting for it: "I don't like it, but this seems a reasonable tradeoff to skip all the trouble with traps and conversions in the common case where people don't look at generated code anyway."
- **A counted array points at its first element,** with its `u32` count in the 4 bytes before it, and any padding before the count. A load checks the pointer is at least 4, reads the count once, and validates the whole span with that copy; an empty one can't sit where its element address would be 2³².
- **Slices compare by identity:** `==` and `!=` on slices of one type compare address and length. Comparing contents is a library function.
- **In `*[!]*T` a zero element is the end,** tested before an element is validated, so such an array can't hold a pointer to address 0.

### 5.19 Gaps found by porting Monkey Fist

**Decided by the owner on 2026-12-09** ([gaps review](../../review/gaps.md), with ChatGPT's review), after reading all of Monkey Fist against the decisions:
- **`if let` and `??` on an index with optional elements test the index and then the element** (`iflet-index` B), whether the index is proven or not: `if let p = paths[i]` binds a `[]Pt` from a `[]?[]Pt`, and `paths[i] ?? d` is the element if `i` is in range and it is present. Neither changes meaning with what the prover knows.
- **No `storable` class** (`storable` A): every type argument can be stored, since linear types are never type arguments.
- **A type parameter of class `num`, `int` or `float` can be cast with `as` to any number type** (`class-cast` A), checked per instance as any cast. The reference says which classes include which.
- **A type parameter names one class; there is no `+`** (2026-12-09, the owner, after PR #424). The classes nest (`int` and `float` inside `num`, `num` inside `ord`, `ord` inside `eq`), so `int + ord` only ever meant `int`. `+` comes back if a class that doesn't nest is added.
- ~~**A variable that holds only constants takes the type of a typed operand it meets**~~ (2026-12-09, the owner, on PR #437; withdrawn on 2026-12-10 by "types are solved as if written", below, which keeps the operand bound as operands meeting at one type). In `let i = 0; while i < n { i += 1 }` with `n: u32`, `i` is a `u32`, so a loop counter needs no annotation. This is a bound on the variable from an operand, not a flow back from an operator's result, which still never happens.
- ~~**A variable that holds only constants takes an operand's type only if its values fit it**~~ (withdrawn on 2026-12-10 by "types are solved as if written", below: an inferred type means what the written one would, so no values-fit check) (2026-12-09, the owner, refining the entry above after Fable's review of PR #437). Every constant that flows into it, and every operation on it, must fit the operand's type: negation rules out unsigned types, and `c = c + 1` up to 300 rules out `u8`. Otherwise it takes the default `i32`, and an operand it can't meet is an error that asks for its type. So `let v = 1; v = -v; v < n_u64` and a counter to 300 compared with a `u8` are errors, not silent wraps.
- ~~**Which operations on a variable of constants count**~~ (withdrawn on 2026-12-10 with the entry above, by "types are solved as if written", below, with its A/B refinements) (2026-12-09, the owner, narrowing the entry above after Fable's review of PR #437). A `+`, `-`, `*` or `<<` the variable is computed with counts only where the variable is reassigned after its `let`, or where the operator's other operand is untyped too (a constant, or another variable of constants): `let pad = 4; n - pad` with `n: u32` makes `pad` a `u32`, `let k = 3; x * k` with `x: u8` makes `k` a `u8`, while `let v = 1; 0 - v < n_u64` is still refused and `c = c + n` in a loop still counts. A unary `-` always counts, and so does `~`, which rules out unsigned types as `-` does: `let v = 0; v = ~v; v < n_u32` makes `v` an `i32`, and the comparison asks for its type.
- **Tim decided: types are solved as if written** (2026-12-10, the owner, on PR #437, replacing the three entries above). Every variable and expression has exactly one type, solved from the constraints the program puts on it. Types flow both ways: from where a value goes, and from what flows into it. An integer constant only asks that its value fit. An integer nothing else decides is `i32`, or `i64` if a constant needs it. The program then means exactly what it would mean with those types written out. So integer constants stay integers; operands meet at one of their own types; a variable takes the greatest lower bound of its typed uses, else the least upper bound of what flows in; a constant must fit the solved type, and a constant that fits no candidate forces the wider choice or is an error; a generic argument has its variable's whole-function type; a method receiver is fixed where the call stands, because the method is looked up by the receiver's type; struct values don't widen (a tuple value's names are its fields' types); plain pointers have no default. An inferred `u8` counter wraps exactly as `let c: u8 = 0` would. `let i = 0; while i < n { i += 1 }` with `n: u32` makes `i` a `u32`; `let m = a; if p { m = b }` with `a: u8`, `b: u16` makes `m` a `u16`; `let lim = 200; x < lim` with `x: u8` makes `lim` a `u8`, and `let lim = 300` an `i32` that `x` widens to; `let best = 0; for x in xs { best = max(best, x) }` with `xs: []u32` makes `best` a `u32`. A variable that holds only constants takes the join of the typed operands it meets (constants have no type of their own); with no unique join, it asks for its type. A variable's type is the least type that holds everything flowing into it (i8 and u8 give i16); u64 with a signed type, or an integer with a float, is an error. This replaces §5.2's same-width error for variables; operators still meet at one of their own types. (As solved: an operator's value is the join of its integer operands, or, with a float among them, the least float that holds them, so `u16 + f32` is an `f32` through a variable as written; a variable a float flows into is a float from the start; and each fault is said once, a cycle's at its first variable by name.) The editor's inlay hints show each solved type, and the tests write them into every example and compare the wasm.
- **A shift has its value's type** (decided by the owner on 2026-12-13, [#465](https://github.com/creationix/encantis/issues/465), on PR #437). The count only has to be an integer, as in C, Rust and Zig: `let m = v1 << h` with `v1: u16` and `h: u64` makes `m` a `u16`, and `w = w << b` is `w <<= b`. A constant shifted by a count that has a type is a constant, of the type it is used as or solved to (`1 << n`), never the count's. This replaces the reference's rule that a wider count widens the shift (§4.2).
- **Tim decided: a use bounds whatever flows into the value used** (2026-12-14, the owner, on [#487](https://github.com/creationix/encantis/issues/487); closes #480, #481 and #487). An upper bound (a typed site) on a value is an upper bound on everything that flows into it: a copy, a tuple element (`(a, 0).0`), a generic's result for the parameter of its type (`id(a)`), and the operands of an operator, since an operator's value is the join of its operands, at or below a type exactly when each operand is. Not a shift's count. Meeting a typed operand is a use too, for every operator whose operands meet (arithmetic, bitwise, comparison): in `n < b` with `b: u64`, `b`'s type bounds `n` from above, so `let n = 1; narrow(n); return n < b` makes `n` a `u8`. So `let c = 1; let x = c + 1; x = big` with `big: u64` makes `c` a `u64`, `let bit = 1 << a; let mask = bit - 1; return x & mask` with `x: u32` makes `bit` and `mask` `u32`s, and `i < n && i < m` with `n: u64`, `m: i32` makes `i` a `u16`, their meet, where it was an error. This replaces "an operator's value never flows back" and the copy-only case of the entries above. As built, the uses that come through an operator (a typed operand met, a typed site of a value computed from a variable, and an operator's value used) bound only a variable that holds only constants, and only where its constants fit them: one that holds a typed value is of that type, and the operator widens it where it stands (with the full rule, blake2b's `remaining: u32` became a `u64` through `count + remaining` and no longer bounded a range). An integer with a float still has no meet: `let n = 1; let k: u8 = n; return n + y` with `y: f64` asks for `n`'s type.
- **Tim decided: every sub-expression is an anonymous register, solved as an untyped variable is** (2026-12-14, the owner, on the PR above). An untyped register, named or anonymous, fits its use: its type is the narrowest of its uses (the meet of its upper bounds) where that holds what flows in; with no typed use, the least type that holds every typed input (the join); with only constants, their default at the end; where nothing fits, an error. Typed slots (parameters, typed `let`s, globals, fields, `e:T`) never change, and values are widened in place where an expression needs them wider. An operator's operands flow into its register, and its value is that register: this replaces "operands meet at one of their own types". So `func g(a: u32, b: u32) -> u64 => a * b` is an `i64.mul` of both extended (it was an `i32.mul`, then widened), `let r: u32 = a_u8 + b_u8` a `u32` add, `let r: u64 = (a * b) + c` of `u32`s all 64-bit, `a_u32 + b_i32` with no typed use an `i64` add, `a_i8 + b_u8` an `i16` one, `a_u64 + b_i64` an error, and `let r: i32 = a_i64 + b_i32` an error. A comparison's operands meet in one register (`a_u8 < b_u32` at `u32`, `(a_u32 * b_u32) < c_u64` multiplies at `u64`), a shift's register is its value side, and a count never part of it. Any expression can be given its type: `(e):T` sets it, a typed use that flows back into the registers under it (`(a_u32 * b_u32):u64` is an `i64.mul`; `(a_i64 + b):i32` is an error, since an annotation only widens), and `e as T` converts it, a boundary (`(a_u32 * b_u32) as u64` is an `i32.mul`, then a conversion). As built: an integer register is converted to a float where it stands (int + float keeps today's rule: the float where it holds the integer, else an error); a constant expression is worked out in the type it has (`~0:u8` is 255 wherever it goes); a rotation is a register as a shift is, its count never part of it; an `if` used as a value is a register, each branch flowing in by itself and its uses flowing back into each ([#485](https://github.com/creationix/encantis/issues/485)); and a use reaches an integer register only from an integer type, a float one only from a float. (At first a named variable holding a typed value was not widened through an operator, which kept blake2b's `remaining: u32` a `u32` where it bounds a range; the entry below replaces that exception.)
- **Tim decided: an index or a range bound is a use** (2026-12-14, the owner, on [#498](https://github.com/creationix/encantis/issues/498)). It caps the register at 32 bits of its own signedness (`u32`, or `i32` if signed), like any typed use, so blake2b's `remaining` stays a `u32` and is widened in place in `count + remaining`. The exception for named registers holding a typed value goes: named and anonymous registers follow one rule, so `let a = x_u8; let s = a + 1` returned as an `i32` makes `a` an `i32`, and `r += t` into a typed `r: i32` is a use of `t` as an `i32`. As built: a loop's count is such a bound too; a bound caps but widens nothing by itself, so a `u8` used only as an index stays a `u8` (`digits[b >> 4]` is still proven in range); meeting a typed operand stays a use of a variable of constants only: the use it should give is the register's type, the join of the other operand and what the variable is solved to, which the solver's uses, fixed before its fixpoint, cannot say (taken as the other operand's type alone, a typed `u64` meeting an inferred one's first guess, an `i32`, met at a `u16` and carried it on); a register's width is decided once for its tree, before anything is checked at it (`x_u8 << 12` returned as a `u32` is a 32-bit shift), and the walk stops at each value it is computed from (an if, whose branches are each checked at the width, a cast, an annotation, a constant, and an integer among float operands, converted where it stands); and where an operator's operands meet only above 32 bits, `w[out_i32 + j_u32]`, the error says nothing fits (`'out + j' needs i64 to hold i32 and u32, but an index is at most 32 bits: cast one of them`). After Fable's review: a pointer's offset is such a bound too; a variable is a float by what flows in or by a site, what it flows into is one too, and of the uses that reach a variable it takes those of its own kind (an integer computed and given to a float is converted there, at any step), while one that is a float by its sites alone takes the integers flowing in as converted; a use through an operator whose typed operands are of the other kind reaches none of its variables; an `if` whose branches are values alone is a register of its branches in the walk (one of constants alone stays a constant, a constant branch beside typed ones has to fit the use, and with none takes its default type where the typed branches' type does not hold it, as in an `if` alone, `if p { -2 } else { m_u8 }` an `i32`: whether it is held by its value instead is #522), and by itself a branch that is computed is checked at the join; codegen reads a comparison's operand type through parentheses and a number's annotation.
- **Tim decided: a register is a float only where a float is needed, and constants are registers like any other** (2026-12-15, the owner, in chat, on the second reviews of PR #497). "We shouldn't use floats unless there is an explicit float need": integers join among integers (an `i16` and a `u16` are an `i32`), and a register is a float one only where a float flows in or a float use asks for one; a register with a use that needs an integer stays an integer, converted where it is given to a float. And "no exception" for constants: each literal has to fit its type, and an operator over constants is computed at its solved type and wraps as any arithmetic does (`200 + 100` as a `u8` is 44, `128:u8 << 1` is 0, `~0 + 1` as a `u32` is 0), so named and inline forms agree. A shift count past the width and a zero divisor are errors still. The protection moves to a lint, "this constant expression wraps" (#535).
- **One graph per body, solved once for the variables and once as written** (2026-12-15, PR #497, third round; as built). The registers of a body, named and anonymous, are one graph (`Flow`), solved by `solveFlow`:
  - **A least solve, in stages.** A register it flows into counts as a use only once that register is something apart from it that holds its constants; until then it waits. Uses that are found only narrow a register, and a narrowing restarts the solve with the use counted from the start, so the result does not depend on the order registers are visited in (the order-dependence of [#536](https://github.com/creationix/encantis/issues/536) came from uses that appeared late). Where registers wait on each other and nothing more is found, the wait is given up: first for a use the constants do not fit and no other use holds (the constant is then refused there), then for the rest.
  - **The meet of uses is the widest type each of them holds**, over the integers as pairs (unsigned width, signed width): a `u64` and an `i32` meet at a `u16`. A cap is one more use, of 32 bits either way; where the meet is of both signs, the signedness of what flows in picks. `let w = 256; let v = 100; w = s_i8; g_u64 -= v; w = w - v; return v` is accepted, `v` a `u16`, in any order of its statements.
  - **As written.** With the variables solved, the same graph is solved again with each variable a typed slot (`asWritten`): its type is a use of what flows into it and a typed value where it flows on. The last check of the body reads every anonymous register's type from that solve (`bodyTypes`), so the program with its types written in is the same program. The two solves are needed because of the default rule (a constant its register does not hold, with no use, makes the register its default type): `let i = 200; let c = i < h_u64; return (i + 65535) > a_u8` solves `i` with the comparison's register beside it, and the comparison's own type depends on whether `i` is still a register or a `u16`. **Open question for the owner:** with "held by its value" or an error in place of that default, one solve would do.
  - **A generic call that returns its type parameter is a register of the arguments given for it**, as an operator's value is of its operands: `larger(a_u8, b_u32)` is `larger(u32, ...)`, `twice(a_u8)` used as a `u32` is `twice(u32, a)`, and `larger(1, 2)` is of its use's type or the default. This replaces "the first argument decides, and numbers are not widened to agree" for such calls only: that rule made `let v = b; two(a, v)` and `two(a, b)` differ, and `pick(a + a, b)` depend on whether the body had an untyped `let`. Calls whose result is no type parameter keep the first-argument rule. **Breaking:** `twice(a_u8)` used as a `u32` no longer wraps at a `u8`; write `twice(u8, a)`.
  - **Every name of a tuple literal taken apart is a variable**, at any depth; a tuple value's names stay their fields' types.
  - **An instance only a look asked for is retracted** in every body, with or without an untyped `let`.
- **Tim decided: one lattice, no exceptions for floats, constants or a lone `if`** (2026-12-15, the owner, on PR #497, after the entry below). Four rules of the entry below are replaced:
  - **Int to float is an ordinary widening**, and uses flow back across it: a float is above the integers it holds, so `a + b` with `u8`s used as an `f64` is an `f64` addition, and `a / b` a float division (3.5 for 7 and 2, unlike C). An integer use beside the float is narrower and wins. The operators of integers alone stay integer registers. The solver has no kinds: "a float that flows in makes a float register" is the join.
  - **A constant expression is a register like any other**: `7 / 2` given to an `f64` is 3.5, as `let n = 7; n / 2` is. This replaces "integer constants stay integers" (§5.1, decision 7 of the summary). A literal with its type written is a value of that type, as a typed variable is, and an operator over it is a register: `~(0:u8)` used as a `u32` is 0xFFFFFFFF. Nothing is folded before it is typed: folding computes a register's value once its type is known, and decides neither the type nor what is accepted. What the compiler works out of integer constants in an integer register it still checks, value and steps.
  - **A lone `if` is a register over its branches** everywhere (#515): `let v = if p { a_u8 } else { s_i8 }` is an `i16`.
  - **The builtins of floats alone convert an integer operand** as `+` does: `sqrt(n)` with `n: i32` is an `f64` root.
  - `name: T` among arguments is read by what `T` is in scope: a parameter named `u32` is a value.
- **Tim decided: named and anonymous registers are one thing** (2026-12-15, the owner, on PR #497; replaces the "as built" exceptions of the two entries above). The solver has one kind of node, a register: an untyped variable, an operator's value, a builtin's whose value is of its operands' type, an `if`'s over its branches, a comparison's operands together, and what a generic call or a tuple literal's element passes through. Registers that flow into each other are one. Each has what flows in (typed values, constants, other registers) and where it goes (typed sites, and each register it flows into, counted as what that one is apart from it), and is the narrowest of its uses that holds what flows in, else the join of both, and with no use the join of what flows in. So `let v = e` followed by a use of `v` means what the use of `e` does, by construction. What follows from it:
  - **A method call is a call:** `v.abs()` is `abs(v)`, and uses reach a receiver. "A receiver is fixed where the call stands" is withdrawn.
  - **One rule for an integer and a float:** a float that flows into a register (a value or a constant) makes it a float register; an integer that flows in is converted there and has to fit, and the register is of its use's float type where that holds them, else an `f64`. `a_u8 + 0.5` used as an `f32` is an `f32` addition, `min(a, 0.5)` is a float, `x_f32 * a_u32` an `f64` product (it was an error inline), and a float variable takes an integer copy (`let v = x_f64; v = b_u32`). A use never crosses the other way: a register of integers given to a float is computed as integers and converted, a variable too (`let s = a_u8; s += b_u8` returned as an `f64` is a `u8`; it was an `f64`).
  - **Meeting a typed operand is a use of every register**, a variable of a typed value too ([#504](https://github.com/creationix/encantis/issues/504)): `let a = x_u8; a < b_u64` makes `a` a `u64`, and `let g = g1_u64 * 19; f_u128 * g` makes `g` a `u128` (write `let g: u64` to keep the product in 64 bits).
  - **A register of constants is of the width it is used at:** `let v = 1 << a; v + b` with a `u32` use shifts in 32 bits, as `(1 << a) + b` does, and `~1` likewise. An expression of constants the compiler works out stays a constant (`7 / 2` is `3`).
  - **A constant a register's type does not hold** is an error where the register has a use, and with none the register takes the constant's default type where that holds what flows in, for every register as for an `if` (#522 stays open on whether it is held by its value instead): `x_u8 < 300` compares as `i32`s (it was an error), and `let v = 300; v = x_u8` is an `i32` (it was a `u16`).
  - **A cap's signedness comes from what flows in**, of constants alone from its other uses, and a cap reaches what the capped value is computed from.
  - Kept as they were: the operators of integers alone refuse a float and the builtins of floats alone refuse an integer value; an `if` by itself still asks its typed branches to have one type (#515); a ranged `let` is no register (#531).
- **Tim decided: `name: T` in an argument or a tuple or struct element is an annotation of `name` when `T` is a type** (2026-12-14, the owner); otherwise it names a field. A field's value is never a type, so nothing that worked changes meaning. A number type or a type-only form (`[]u8`, `*T`, `u32#8`) is decided by the parser (`Arg -- annotated`); a capitalised name by the checker, by what it names: `(c: Index)` with `type Index = u32` is `c` given the type, `(c: Red)` of a variant a field. So `f(b:u32)` is `f` called with `b` as a `u32`, `(b:u32, 1)` a tuple whose first element is `b` as a `u32`, `(a:u16 + b)` the widened sum, and `Point(x: 1.0, y: 2.0)` is unchanged. The names given types, `(at: u8, n: u32)`, are read as a struct type where a type is wanted. Not breaking for valid code: only programs that were errors change.
- **A variable given to a generic as an argument has its whole-function type** (2026-12-09, the owner, [#443](https://github.com/creationix/encantis/issues/443)): `let v = a_u8; size(v); v = b_u16` instantiates `size` for `u16`, since a variable's type doesn't depend on the order of the body. A method call's receiver is the same (2026-12-15, below).
- **A `*[#]T` from the host is not checked for alignment** (2026-12-09, the owner): its count and span are checked where it comes in, but wasm loads and stores need no alignment, so a misaligned address is only slower. Whether `alloc_counted` aligns to its element type is still open ([#425](https://github.com/creationix/encantis/issues/425)).
- **A `none` literal, typed by its context** (`none-literal` B), is the none of `?*T`, `!*T`, `?[]T` and every optional; `== none` and `!= none` test it. `0` is always a number, and `0 as *T` is always address 0.
- **A loop gives each element by value; `for &x in xs` gives each element's address** (2026-12-09, the owner, on PR #414). `for row in m` over `*[N][M]T` binds each row as a `[M]T` value, as `for x in p` over `*[N]u32` binds a `u32`. `for &x in xs` binds a `*T` (`*mut T` where `xs` is writable) to each element of a sequence in memory, whatever its type: `for &row in m { for x in row { … } }`, `for &p in particles { p.x += p.vx }`. It is the loop form of `&xs[i]`, compiles to the index loop written by hand, and is an error over a sequence held in registers, which has no addresses.
  The details (2026-12-09, after Codex's review, approved by the owner):
  - **With an index:** `for i, &p in particles { p.x += p.vx }`. `&` goes only on the element name, never on a count loop (`for i in 10`).
  - **The binding's type follows the element's place:** `[]mut T` gives `*mut T`, `*[!]T` always gives `*T`, and `[]?*T` gives `*?*T` (the slot exists; the pointer in it may be none). An optional sequence is resolved before the loop. Linear values are never in memory, so no borrowing rule is needed. Both names are read-only bindings; destructuring stays in the body (`let (a, b) = p.*`).
  - **Ranges:** `for &x in xs[a..b]` where the range is proven; otherwise `if let s = xs[a..b] { for &x in s { … } }`.
  - **Evaluated once:** the sequence is evaluated once, and a `*[#]T`'s count is read once and checks the span with that same count. Writes through other pointers to elements not yet reached are seen by the walk.
  - **Every loop over a counted array or a slice counts down the elements left** rather than comparing with an end address, so a walk can reach the last byte of memory without wrapping (half of #418, at no cost). A `*[!]T` walk tests each element for zero before yielding it, with no scan ahead, so an early `break` reads nothing further.
- **The conversion into `!*T` is the builtin `nullable(p)`** (2026-12-09, the owner, on PR #406): it traps where the address is 0 and costs nothing where it is known not to be, as for `data`. It is not `as`.
- **A pointer or slice may become less writable, optional, or both, in one conversion** (`mut-opt` A): `*mut T` to `?*T`, `[]mut T` to `?[]T`, with the same extent and element type. Converting into `!*T` stays explicit.
- **A named result of slice type starts as the empty slice `(0, 0)`** (`slice-default` A); a pointer has no default.
- **A global may be declared without a value, and is then written before it's read** (2026-12-09, the owner, replacing `global-placeholder` A's `0 as *T`). `global gen: *mut Rng` has no value yet: reading it before it is written is an error. It is checked statically per export, through the functions each export calls: every path that reads it must have written it first in the same call. An export that reads it without writing it first is an error, even if another export sets it earlier, which the compiler can't see; such a global takes a real value instead. It works for every type. This is not the removed zero default: the wasm global holds 0 only because wasm needs an initial value, and no code can observe it. Monkey Fist's builder state (`hexbuild.ents:220`, "set up again by every call") is written at the start of `hex_build` and read by the helpers it calls, so its 51 globals drop their `= 0`.
- **A `let` without a value follows the same rule** (2026-12-09, the owner): `let x: T` must be written before it's read on every path, checked inside its function (definite assignment, as in Rust, Java and C#). A declaration without a value means the same thing everywhere: no value yet. It is not a zero default: a read before a write is an error, so a forgotten branch is caught instead of reading 0. Together these replace the removal of "declarations with no value" (audit.md) and PR 2's "every `let` and `global` takes a value". Named results keep their defaults, zero or the empty slice.
- **The details of "no value yet"** (2026-12-09, after ChatGPT's review):
  - **An exported global takes a real value,** since the host could otherwise read it before any export has run.
  - **A named result of pointer type starts with no value** and must be assigned before every return, as a `let` would; named results of numbers and slices keep their defaults (zero, the empty slice `(0, 0)`).
  - **The global check is compositional:** each function has two inferred facts, the globals it *requires* already written and the globals it definitely *initializes* when it returns normally. An export is valid when every requirement of its body and calls is initialized before it, on every path. No annotations.
  - **A struct is written whole** in this release: assigning its fields one by one doesn't count as writing it.
  - **`defer` is checked in the order things run,** at each exit.
  - **An unused `let` without a value is fine:** nothing is owed until it is read.
  - **One analysis:** whether a binding holds a value is what definite assignment and linear consumption both track, so they share one flow pass.

**The principle** (ChatGPT): the compiler tracks whether a variable has a value whenever it can do so statically, rather than make the programmer encode it at run time. These are independent properties of a value or binding:

| Feature | Expresses | Costs at run time |
|---|---|---|
| `?T` | the value may be absent | a tag, or a spare bit pattern |
| no value in a declaration | the value isn't available yet | nothing |
| `linear T` | an available value must be consumed | nothing |
| `mut` | memory may be written through this pointer | nothing |

### 5.20 Simplification pass

**Decided by the owner on 2026-12-10.** He asked for a pass over these decisions, preferring the smaller and simpler design wherever a rule costs more logic than it earns. Where an entry below conflicts with an earlier section, this one wins.

- **Address 0 is null.** A plain pointer is never address 0: the compiler places no data there, and a host passing 0 for a `*T` is refused at the boundary. `?*T` is 4 bytes with 0 for none, in registers and in memory, as in C and JavaScript, and `?[]T` is none when its address is 0. This replaces "every address is usable" (§5.18) and rule 5 of §9. `!*T`, `nullable(p)`, the 5-byte tagged `?*T` and the `0xFFFFFFFF` none-slice are removed. `data x @ 0` is refused.
- **No counted arrays.** `*[#]T`, `alloc_counted` and the header layout are removed (§5.15 point 7, §5.16). A stored sequence is a `[]T`, 8 bytes. [#425](https://github.com/creationix/encantis/issues/425) no longer applies.
- **An unproven index traps.** `xs[i]` checks its index at run time unless the range pass proves it, so the prover only removes checks and never decides which programs compile. `if let` and `??` still give the checked, optional form. Under `--checks none` an unproven index stays an error. This replaces "an unproven index is an error outside `if let` and `??`" (§5.8, §5.14 point 3); "a proof never changes a type" still holds.
- **Globals always take a value.** The per-export "written before it's read" analysis for globals (§5.19) is dropped. A global with no natural value is a `?*T` or another optional. A `let` without a value keeps definite assignment, checked within its function.
- **Linear types are deferred** past the Rust rewrite, as brands are (§5.9, §5.13). The flow pass shared with definite assignment tracks only whether a `let` holds a value.
- **Effects are removed** (§5.11) until a rule needs one.

## 6. The chosen design, worked through

B (bidirectional, local variables), L2 (literal classes), W2 narrowed (bounds over the number chains, widest-type rule, §5.14), O2 (no overloading), R2 (generics checked once against built-in classes), N2 and flow facts, including linear marks, in their own pass. A function body is checked in four steps:

1. **Resolve names** to declarations, which fixes pattern 2 by itself.
2. **Generate constraints** bidirectionally:
   - *Checking* an expression against a known type pushes the type in: literals, `[]`, `0` as none, string and array literals laid out in memory, tuples given for structs.
   - *Synthesizing* gives a type, or a fresh variable, for everything else.
   - Where a synthesized type meets a known one, the result is a bound, never a conversion done on the spot.
3. **Solve** each numeric variable over the integer chains and `f32 ≤ f64` (§5.2, narrowed): the widest type its typed uses accept, else the least of what flows into it (§5.14); everything else is solved by unification. Defaults apply only where nothing constrained a variable. Then **elaborate**: every place a bound was satisfied by widening, and every single coercion at a typed site, becomes an explicit conversion node. This is the single place conversions are decided (pattern 3).
4. **Analyse** the typed body: flow facts (§5.7), intervals (§5.8), linear marks (§5.9) and effects (§5.11). None of them changes a type. For a generic, intervals are analysed per instance.

Example:

```ents
func mean(xs: []u32) -> f64 {
  let total = 0                    // total: α, lower bound {int}(0)
  for x in xs { total += x }       // x: u32; u32 ≤ α
  return total / xs.len            // α and u32 meet at '/': the result β ≥ α, u32; β ≤ f64
}
```

- `total` flows into no typed site (the `/` is an operator, whose result doesn't flow back), so it has no upper bound, and solving gives α = lub({int}(0), u32) = **`u32`**: a literal adds no type to the join, it only has to fit the solution.
- The division is a `u32` division, so β = `u32`. Then `u32 ≤ f64` holds, and elaboration inserts one `f64.convert_i32_u` at the `return`.
- The program means what today's reference says an operator means ("an operator works in the type its own operands meet at"), and needs no annotation.
- Today it is three errors.

If the author meant a float mean, they write `total as f64 / xs.len`: the operands meet at `f64`, one of their own types (§5.14). Inference doesn't guess that.

By contrast, `twice` in §5.14 returns its accumulator, so the return is an upper bound, and `total` is the `i32` the return accepts.

With no overloading (O2), every call names one function, so there is no search.

## 7. What the decisions change

**Breaking changes:**
1. **Overloading is removed (O2), done in #376.** `hash` and `eq` are comptime function parameters of `Set(K, hash, eq)` and `Map(K, V, hash, eq)`, named once where the container is made, and the call-site lookup (`callAtSite`) is gone.
2. **Generic requirements (R2).** Generics that use `==`, `<` or arithmetic on a type parameter say so in the signature (`T: eq`, `T: ord`, `T: num`, `T: int`, `T: float`). (`T: storable` for memory was dropped, §5.19.) Reference §8.3, "a generic states no requirements", is replaced. A type parameter is opaque: no fields (P1).
3. **`if comptime` is removed (C3).** No code uses it.
4. **Struct values don't widen.** A field declared with a concrete type never widens. Literals with no declared type, and generic types, stay abstract until their uses decide them.
5. **Pointers are valid by construction (S2).** Allocation is typed (`alloc(T, n)`), host buffers are read through checked views, and integer-to-pointer casts (other than proven constants) and many-pointer indexing and arithmetic are `unsafe`.
6. **Linear marks (§5.9).** `lib/stack.ents`'s `Mark` is linear, a `keep` parameter mode reads one without using it up, and a global keeps a plain address through `unmark` and `unsafe`.
7. ~~**Integer constants stay integers.** `7 / 2` is 3 everywhere, also where an `f64` is wanted.~~ Replaced 2026-12-15: a constant expression is a register (§5.19).
8. **Indexing is uniform, and `[N][M]T` is nested arrays.** `xs[i]` is always the element's value, `&xs[i]` a pointer to it, and a table of row pointers is written `[N]*[M]T`.
9. **Plain pointers have no default,** and pointer-bearing values loaded from memory are checked (§5.12, §9).
10. **Struct, pointer and slice types unify exactly.** Only numbers widen through the solver; the other conversions are single steps at typed sites (§5.2).
11. **A proof never changes a type.** An index that isn't proven is an error outside `if let` and `??`, so `let e = names[i]`, binding an optional element for later, becomes `if let` or `??` (§5.14).
12. **Operands meet at one of their own types.** `u32 + i32` stays an error, and `u32 / f64` works without a cast (§5.14).
13. **A literal in a generic must fit every type of its class** (§5.14).
14. **Removed by the audit** ([audit.md](audit.md)), as far as types go: host types; integer constants as plain pointers (only `as` makes an address); `[NxM]T`, `[_]T` and `.wid`; `i128`, `i256` and `i512`; declarations with no value. `*[!]T` and `*[#]T` came back in smaller forms (§5.16).

**Not breaking, but it changes what's accepted:**
- Untyped `let`s are inferred from their uses (L2, W2), and some code refused today compiles. **This can change meaning:** under §5.14's widest-type rule a variable's width comes from its typed uses, so where today's compiler picked a different width for an unannotated variable, its arithmetic wraps at a different place (§5.15 point 1). The Rust compiler is tested against today's for this, and a lint reports where an inferred width differs. Code that depends on an exact width writes it down.
- Range proofs come from an analysis (N2), with the same rules as today, and its errors can explain themselves.
- Effects are inferred (E1), and show in hover and in `encantis lib`'s header.

**Unchanged:**
- Every signature is written.
- Monomorphization and zero cost.
- Most implicit conversions of a single value in the reference's table: number widening through the solver, and the pointer, slice and optional conversions as single steps at typed sites. Changed: no conversion chains, no join of a signed and an unsigned type of one width or of an integer and a float without a cast, and an optional made from a plain pointer always keeps its value, since a plain pointer is never 0.
- Exact constants, casts, optionals and method-form calls.

## 8. Decisions

Every question is decided; see the table at the top. The options not taken, and their pros and cons, stay in §4 and §5 as the record of why.

## 9. What makes it sound

**The claim.** Outside `unsafe`, a well-typed program:
- never accesses memory outside linear memory: every access is through an extent that was checked (confinement, not safety per object: a stale extent may overlap another object, §5.15);
- never uses a value that isn't a valid value of its type: a value it loads from memory is checked where it's loaded, and traps if invalid.

That's what makes `encantis lib --checks none` safe natively, given what the embedder owes (§5.15 point 10). `unsafe` code must leave every value it hands to safe code valid. It doesn't promise freedom from use after a reset, or from reading stale memory. Both are logic bugs that stay inside linear memory, by the owner's choice (§5.9, §5.12).

**The model: registers are trusted; memory and the host are checked when read.** Every way a value enters a register is either proven at compile time or checked once (§5.12): constants, slices from a pointer and a length, export parameters, import results, casts to a range, and loads from memory. Inside a register, a value never changes except by assignment of another valid value, so nothing about it has to be checked again.

**Why each part holds:**
- **Inference (B, narrowed W2, L2).** The solver works only on numbers, whose chains are finite, so it terminates. A join that isn't unique, or doesn't exist, is an error, never a guess, and an operator never invents a type its operands don't have. Everything else unifies exactly or takes one step of the conversion table at a typed site, and elaboration makes each conversion explicit. Every implicit conversion keeps the value.
- **Generics (R2).** A type parameter is opaque (P1), nothing is overloaded (O2), and indexing is uniform (memory needs no class: linear types are never type arguments, §5.19). So nothing in a body depends on the type argument except what an instance still checks: range proofs, legal lengths, and comptime arithmetic that has no value (§5.5). A literal fits every type of its class, so it never fails an instance. Lengths compare by linear normal form, which can refuse but never wrongly accept.
- **Stores.** A store through a validated pointer, `p.* = v` or `xs[i] = v` with a proven index, writes only within the extent that was validated: the lowering uses the same base, index, stride and extent, and a value read whole is validated field by field, so no emitted store can fall outside its span.
- **Linear marks.** They live only in registers, there are no linear globals, no linear type argument unless declared, and a `keep` value is neither used up nor stored. A trap that skips a reset leaks the stack above the mark, since the host may call the instance again (§5.14); every pointer still stays inside memory.
- **Effects (E1).** They over-approximate, and an import has every effect unless it declares fewer.
- **Ranges (N2).** The analysis keeps intervals and relations between register values (§5.8, corrected), models wrapping arithmetic exactly, and never changes a type: it only accepts or refuses an index. It keeps facts only about values in registers, and a fact about a value in memory, such as `p.* < 4`, doesn't let a later load of `p.*` index without a check, since a call or an alias may have written it.

**The rules it needs, decided by the owner on 2026-12-04:**
1. **Validate on load.** Loading a pointer, slice, enum, `bool` or ranged integer from memory checks it once (§5.12).
2. **Every register birth is checked or proven:**
   - constant addresses against the initial memory size, at compile time;
   - `(ptr, len)` slices where they're made, and `p[0..n]` on a `[*]T`, which makes the same slice;
   - export parameters and import results at the boundary, validated recursively, as a load is: pointers and slices for extent, ranged integers for their bound, enums for their tag and payload. A `bool` is normalized and a narrow integer (a `u8` given as 256) is refused;
   - imported globals once, at start;
   - a global the host can write (an exported `mut` global) whenever it's read, as memory is;
   - `x as u32#N` checked, or `unsafe`;
   - **a pointer cast that changes the target type** (`p as *mut u32` from a `*mut u8`) only when the new extent fits in the old one, or through a checked view, or in `unsafe`. Otherwise one valid byte could become four bytes past the end of memory.
3. **The escape hatches are `unsafe`:** integer-to-pointer casts other than proven constants, `[*]T` to `*T`, and many-pointer indexing and arithmetic (which is how a library scans for a terminator, now that frames are removed).
4. **Plain pointers have no default, at any depth:** not as a named result, a field of a struct with no value, an array element or an enum's first payload (every `let` and `global` takes a value since the audit). `?*T` is the type that may be none.
5. **Every address is a valid pointer, 0 included** (2026-12-08, replacing "a plain pointer is never 0" from the second review). `?*T` is a tagged optional, so making one from a `*T` keeps the value; `!*T` uses 0 for none, and a conversion into it is written out and traps on 0 (§5.16). The owner wants every address usable, so that Encantis can lay memory out as hand-written WAT does ([addresses and memory](../../review/memory.md)).
6. **Bulk operations are checked as spans.** Fills and range copies (which replace `memcpy`, removed by the audit) with a run-time length check both byte spans once, before the copy. A constant length is proven at compile time. A copy's lengths must be equal, both spans are checked before anything is written, and overlapping spans copy as `memory.copy` does (§5.15).
7. **Address arithmetic is widened.** Every extent check computes in 64 bits, so `addr + len × size` can't wrap, also at the 4 GiB boundary. An empty slice may start at the end of memory, and a zero-size element type has no extent to check. At a full 4 GiB the end of memory isn't an i32 ([mem-top](../../review/soundness.md), open). (§5.18: an empty slice at the very top has the address `0xFFFFFFFF`.)
8. **One memory.** The guarantee is for the module's own memory, which only grows: a captured, valid address and length stay valid across growth, provided native code addresses through the current base. Imported memory, if it's ever added, needs the same contract. Writes by another native thread are outside the guarantee: validation can't make a data race safe.
9. **Native stack:** `--checks none` refuses recursion it can't bound (§5.12). The native stack, re-entry from host imports, one thread per instance and the current memory base are the embedder's (§5.15).
10. **Views check size, and view only types with a known byte representation** (§5.16): fixed-width integers, `f32`, `f64`, and structs, tuples and arrays made only of them. A view keeps its source's extent in its own elements, so it is checked like any slice or array pointer, and since every bit pattern of such a type is valid, its loads need no validation. Unaligned views are allowed, as in wasm. (An earlier version of this rule allowed views of any storable type, relying on validate-on-load; the narrower rule replaces it.)
11. **Allocator memory is ordinary memory.** The earlier write-only rule is dropped: validate-on-load makes stale reads safe, and `Vec`, `Set` and merge sort, which initialize in pieces, need no `unsafe`.
12. **`*T` means "not written through this pointer", not "unchanging".** The memory may change through an aliasing `*mut`. The reference says so, and no rule relies on a const pointer for immutability.

## References

- Damas and Milner, *Principal type-schemes for functional programs* (1982): Hindley–Milner and Algorithm W.
- Pierce and Turner, *Local Type Inference* (2000): bidirectional checking with local inference variables, option B's basis.
- Dunfield and Krishnaswami, *Bidirectional Typing* (survey, 2021).
- Dolan, *Algebraic Subtyping* (2017): MLsub, option C.
- Rondon, Kawaguchi and Jhala, *Liquid Types* (2008): refinement types, option N3.
- Rust's type inference (`rustc_infer`), integer and float inference variables: L2 and W1's model.
- Swift's constraint solver and its exponential cases with overloads: §5.3's warning.
- #367: the code patterns this design is meant to avoid. #293: the Rust compiler.
