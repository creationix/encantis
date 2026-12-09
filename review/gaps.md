---
title: "Review: gaps found by porting Monkey Fist"
description: Eight questions the decided design left open, found by reading all of Monkey Fist against it before implementing.
---

# Gaps found by porting Monkey Fist

Before implementing the decisions ([#394](https://github.com/creationix/encantis/issues/394)), an agent read all of Monkey Fist against them, with the 0.6 checker's typed results, and mapped every site each change touches (2026-12-08). Most of the migration is mechanical. These are the places where the decided design is silent, or awkward in real code. Each blocks one of the remaining PRs.

**Clarified, no vote needed:**
- "A linear type is never in an exported or imported signature" means **the host boundary**: a function the host calls or provides. Encantis modules importing each other's functions pass `Mark`s freely.
- Kept scopes and rewinds are library functions, not language: `lib/stack.ents` gains `keep(m: Mark)`, which uses a mark up and keeps what was allocated after it (Monkey Fist does this on purpose at `gridgen.ents:463,473` and `mech.ents:766`), and `rewind(m: Mark) -> Mark`, which resets to `m` and hands back a mark at the same place (`hexbuild.ents:865` rewinds to one point many times). Both are `let Mark(at) = m` and `Mark(at)` inside the stack module.

## 1. How does another module name `Mark`?

Encantis has no type imports: a module writes the signatures it imports, `import "./lib/stack" ("mark" func mark() -> u32, ...)`, and declares its own types. So the 13 Monkey Fist modules that take and reset marks can't write `Mark`. If each declared `linear type Mark = u32` itself, each could build one with `Mark(x)`, and the guarantee is gone.

| | A. Import the type, opaque | B. Equal by name, declared in each module |
|---|---|---|
| Written | `import "./lib/stack" ("Mark" type Mark, "mark" func mark() -> Mark, ...)` | `linear type Mark = u32` in each module |
| Who can build and take apart | only `lib/stack.ents` | every module that declares it |
| New syntax | a `type` entry in an import list | none |
| Also useful for | any opaque type a library exports (a handle, a brand later) | n/a |

**Recommendation: A.** An imported type is opaque: the importer can name it, pass it and hold it, nothing else.

```poll
id: type-import
A: Import the type by name, opaque to the importer (recommended)
B: Linear types are equal by name, and every module declares its own
```

## 2. `if let` on an index whose element is optional

A Monkey Fist position is a `[]?[]Pt`: none means the rope has gone. `if let p = paths[i] { ... }` means "rope `i` is still there", in 8 places. The decided rule is that `if let` on an index tests the index ("a proof never changes a type"). Then `p` is a `?[]Pt`: six sites stop compiling, and two (`assist.ents:73`, `mech.ents:670`) never use `p`, so they compile and **silently** run for ropes that are gone. There's a deeper problem: where `i` *is* proven, `paths[i]` is a plain `?[]Pt`, and `if let` tests the element; where it isn't, it tests the index. A proof would change what the code means.

| | A. Tests the index only | B. Tests the index, then the element | C. An unproven index into optional elements is an error |
|---|---|---|---|
| `if let p = paths[i]`, `p` is | `?[]Pt` | `[]Pt` | `[]Pt` where `i` is proven; else an error |
| Same meaning proven or not | no: proven tests the element | yes | yes, by refusing the unproven case |
| Monkey Fist | 8 rewrites, 2 of them silent | unchanged | unchanged where proven; a check otherwise |
| Out of range vs none | told apart | not told apart: write `i < xs.len` first if it matters | n/a |

**Recommendation: B.** `if let` asks one question, "is there a value here?", and gets the same answer whatever the prover knows. It's one rule: an index's optional is joined with an optional element, as `??` would join them.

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

**Recommendation: A.** A cast between numbers is defined for every member of the class, so allowing it is no new rule. Classes combine with `+`.

```poll
id: class-cast
A: A type parameter of class num, int or float can be cast with as to any number type; classes combine with + (recommended)
B: No casts on type parameters; pass a conversion as a comptime function
```

## 5. Writing and testing none for `?*T` and `?[]T`

Now that 0 is a valid address and `?*T` is tagged, the literal `0` as none reads like address 0. Monkey Fist tests `p == 0` in 22 places and writes `= 0` for none throughout.

| | A. `0` stays none | B. A `none` literal |
|---|---|---|
| None | `0` | `none` |
| Test | `p == 0`, `if let` | `p == none`, `if let` |
| Address 0 | only `0 as *T`: an integer is an address only through `as`, so `0` can't be one | the same |
| Cost | none; reads like C | a keyword, and every `= 0` and `== 0` on an optional changes |

**Recommendation: A**, narrowly: the rule "only `as` makes an address" already keeps `0` from being address 0.

```poll
id: none-literal
A: The literal 0 is none for optionals; == 0 tests it (recommended)
B: A none literal, and 0 is never an optional's none
```

## 6. Dropping `mut` and adding `?` in one conversion

46 Monkey Fist sites pass a `*mut T` where a `?*T` is wanted. The decided rule allows one coercion at a typed site and no chains.

**Recommendation: A.** Both steps only widen and lose nothing, so they are one conversion: "a pointer may become less mutable and optional". Chains stay refused where a step can lose information.

```poll
id: mut-opt
A: *mut T to ?*T (and []mut T to ?[]T) is one conversion (recommended)
B: Two steps, written out
```

## 7. Named results of slice type

"Plain pointers have no default." A named result starts with a default value. Seven Monkey Fist functions have named results of slice type.

**Recommendation: A.** A slice has a natural default, the empty slice; a pointer has none.

```poll
id: slice-default
A: A named result of slice type starts as an empty slice; pointers have no default (recommended)
B: No default for slices either: assign before every return
```

## 8. Pointer globals set before use

51 pointer globals start as `= 0` and are assigned at run time before they're read (`hexbuild` 19, `weave-board` 18, `weave` 13, `weave-rng` 1). Since PR 1, `0` is no pointer.

| | A. `= 0 as *T` | B. `?*T` | C. Set from the module's start |
|---|---|---|---|
| Rewrite | 51 initializers | 51 declarations and about 460 uses | 51 initializers move into a start function |
| What it says | "address 0 until set", true and harmless | "may be absent" | the real first value |
| Reading before set | reads address 0, as today | a check or `if let` | impossible |

**Recommendation: A** for the port, since every global is set before use. It's honest now that 0 is an address.

```poll
id: global-placeholder
A: = 0 as *T (recommended)
B: Make them ?*T
C: Give each a real first value from a start function
```
