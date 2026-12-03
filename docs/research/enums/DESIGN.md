# Enums: the design for the first build

Issue #169, option 2: enums as reference 2.9 designs them. Base: `origin/claude/compiler-fixes` at 0fb5a9f (PR #263). Probes were run in a detached checkout of encantis at 0fb5a9f; the probe sources are in `probes/`.

This is the first revision: it takes in the two critiques of the first draft (soundness and simplicity), and the "Critique responses" section at the end says what became of each problem; the probes of this revision are in `probes/probes2/`.

This document is written for the implementer (branch `claude/enums`) and for the reviewers. Every `wat` block below was assembled and validated with wabt (multi-value on), and its functions were run against the rules they illustrate (`bun probes/checkwat.mjs DESIGN.md` and `bun probes/probes2/runwat2.mjs DESIGN.md`, which take wabt from the checkout's `node_modules`; this revision: 15 of 15 blocks valid, 50 run checks pass, among them the padding a store, a fill and an aggregate store leave, and a host tag of 259 stored truncated); the `same-wasm` twins were compiled by today's compiler (`probes/twins.ents`), which gives the instructions shown for the enum programs. Each rule is stated the way the reference should state it, with an Encantis example and the WAT it is meant to compile to. The WAT is written in the compiler's style (`bun packages/cli/src/cli.ts compile`); the names of scratch locals are the compiler's choice and are not part of the design, the instructions and their order are. Section 11 lists every choice the owner may want made otherwise.

Owner policy that decides the open questions: little magic in the wasm translation; every rule stated exactly in the reference and pinned by a spec example; the simplest sound rule where reference 2.9 leaves a choice open; no work on checker speed; generic enums, `Option(T)` and `let ... else` are not built, but nothing here closes the door on them.

## 0. Summary

- `enum Name { Variant, Variant(fields), ... }` at module level declares a type. A payload is a struct's field list, by position or with names. The tag of a variant is its place in the declaration, from 0.
- A variant is named bare, `Red`, `Rgb(1, 2, 3)`: its name is a module-level name in the one namespace of capitalised names (types, enums, variants, host types, generic types). Each of these names is declared once in its module, checked by one rule with one message, two `type`s of one name included (which fixes the known bug of 2.11). Two enums of one module cannot share a variant name; a variant cannot share a type's name; so a module cannot restate two enums that share a variant name (1.3 says what that costs). In a pattern, the name is looked up in the subject's enum.
- An enum type is structural, as a struct is: two enum types are one type when they have the same variants, with the same names, in the same order, with the same payloads. Its name is for messages. So a module that shares an enum with another declares it again, as it does a struct.
- In registers an enum is an `i32` tag and then its slots: slot `j` holds the `j`-th wasm value of every variant's payload; its type is the one type those values have, else `i64` if one of them is 64 bits, else `i32`. Values go in and out bit for bit (`i64.extend_i32_u` / `i32.wrap_i64`, `reinterpret`). A slot the variant does not fill holds 0.
- In memory an enum is its tag (`u8` up to 256 variants, `u16` up to 65536, else `u32`), then the variant's payload packed as a struct's fields are, then padding to the largest payload. No alignment. A load reads the tag and then the fields of that variant; a store writes the tag and that variant's fields, never the padding (a range fill of enums too: it is never one `memory.fill`). A struct, tuple or fixed array that holds an enum is loaded and stored part by part, in field order (4.4).
- Zero is the first variant with every payload part zero: in registers its tag 0 and every slot 0. Zeroed memory (data, `memset` with 0) loads as it. A `global` without a value holds it, and a `let` without a value holds it when its function is entered. Storing it writes tag 0 and the first variant's fields, and leaves the other bytes as they were.
- `match` on an enum takes variant patterns (`Red`, `Rgb(r, g, b)`, `Hsl(l:)`, `Grey(_)`) and must handle every variant or have a `_` arm. `if let` and `elif let` take a variant pattern. A part of a variant pattern is a name or `_`; nothing nests yet. A subject in memory is loaded (4.2) and then matched as any value.
- `==` and `!=` compare enums whose every variant is a unit variant (by tag), and no other operator or builtin takes an enum; no enum is cast to or from anything, while a pointer to one casts as any pointer does.
- An enum is allowed wherever a value type is, the host boundary included (as its registers), except: no `?Enum`, no `def` of one, no null-terminated array (`[!]`) whose element holds an enum at any depth, and no host reference or function in a payload yet. A variant is no literal on its own: one enum in `data` is the one-element array `data spot = mut [Red]`.
- #51 is fixed: a variant pattern on a subject that is not an enum is an error, a struct constructor pattern is refused as a tuple pattern is, and a lower-case name as the whole pattern (a binding pattern, which binds nothing and never matches today) is refused on every subject.

The running examples, used all through:

```ents
enum Dir { North, East, South, West }

enum Color {
  Red,
  Blue,
  Green,
  Rgb(r: u8, g: u8, b: u8),
  Hsl(h: u8, s: u8, l: u8),
  Grey(b: u8),
  Darker(c: *Color)
}

enum Json {
  Null,
  Boolean(bool),
  Number(f64),
  String([]u8),
  Array([]Json),
  Object([]([]u8, Json))
}

type Point = (x: f32, y: f32)
enum Shape { Dot(Point), Circle(at: Point, r: f32), Path([]Point) }
```

| Enum | Tags | Registers | Bytes in memory |
|---|---|---|---|
| `Dir` | North 0, East 1, South 2, West 3 | `i32` | 1 |
| `Color` | Red 0, Blue 1, Green 2, Rgb 3, Hsl 4, Grey 5, Darker 6 | `i32 i32 i32 i32` | 5 |
| `Json` | Null 0, Boolean 1, Number 2, String 3, Array 4, Object 5 | `i32 i64 i32` | 9 |
| `Shape` | Dot 0, Circle 1, Path 2 | `i32 i32 i32 f32` | 13 |

## 1. Syntax

### 1.1 Declarations

The grammar is already there and does not change: `EnumDecl = enum typeIdent "{" EnumVariant* "}"`, `EnumVariant = typeIdent ("(" FieldList ")")? ","?`. So:

- An `enum` stands at module level only. In a `test` block or a function body it is a syntax error, as a `type` is; `export enum` is a syntax error, as `export type` is (a type is not exported, 7.2).
- The enum's name and each variant's name are type identifiers (capital first letter, 1.3). The commas between variants are optional.
- A unit variant is a name alone. A payload variant is a name and a field list in parentheses, exactly the field list of a struct type (2.8): each field `name: Type`, or a type alone for a field by position. `Rgb()` is a syntax error (a field list is not empty: a variant without a payload has no parentheses). A `comptime` field is a syntax error (the parser test `enum E { A(comptime T: type) }` stays).
- The tag of a variant is its index in the declaration, from 0.

```ents
enum Dir { North, East, South, West }            // unit variants, tags 0 to 3
enum Color2 { Rgb(r: u8, g: u8, b: u8), Grey(u8) } // a payload with names, one by position
enum Tree { Leaf(value: i32), Node(left: *Tree, right: *Tree) }
```

### 1.2 Values

**A unit variant** is its name, written as an expression: `Red`. Today `let c = Red` is a syntax error (`Expected "("`): the grammar gets a primary expression for a bare type identifier (1.4). It is a value of its enum. With parentheses, `Red()` or `Red(1)`, it is an error: `Red is a unit variant: write Red, without parentheses`.

**A payload variant** is constructed as a struct is (2.8 Struct Constructors), with the same rules and messages: a value for every field, by position in declaration order or by name in any order, mixed (`Rgb(1, b: 3, g: 2)`), `name:` for `name: name`; each field given once; the values computed in the order written, each then going to its field. Its name without arguments is an error: `Rgb carries a payload: write Rgb(r, g, b)`.

```ents
func paint(level: u8, r: u8) -> [3]Color => [Red, Grey(level), Rgb(r, b: 0, g: 0)]
```

A value's type is its enum; nothing about the context chooses the variant or the enum. The messages of 2.8 apply with the variant's name where a struct's would be: `Rgb expects 3 fields, got 1: no value for g and b`, `field 'x' not found in Rgb, whose fields are r, g and b`, `Rgb: field 'r' is given twice`, `field r: cannot assign i32 to u8`, `field 'level' not found in Grey, whose only field is b` (and, for `Color2`'s `Grey(u8)`, whose field has no name, `field 'level' not found in Grey, whose fields have no names: give the values by position`).

The enum's own name is no value: `Color`, or `Color(1)`, is `'Color' is an enum: a value of it is one of its variants (Red, Blue, Green, Rgb, Hsl, Grey or Darker)`.

### 1.3 How variants are named

**Rule.** A variant's name is a name of its module, in the namespace of capitalised names: the module's `type`s (host types, `type Canvas = host`, among them), enums, variants and generic types, declared or imported (an imported generic type, `import "./lib" "Vec" func Vec(...)`). Each name of this namespace is declared once in its module. **One check** makes it so, for every pair of kinds alike: it goes through the module's declarations of these names in source order (an enum's name, then its variants in order; an imported generic type at its import) and reports each one whose name an earlier one has, `'Red' is already declared (first declared at 2:3)`, at the second. It runs in the pre-pass that collects these names (`preRegisterTypes`), so it is the first thing pass 1 reports (7). This replaces today's two other behaviours: `'Vec' is already declared: a generic type's name is unique in its module` (a generic type and a `type`, or two generic types) is now this message, and two `type`s of one name, accepted today with the second replacing the first (the known bug of 2.11), are now this error. After it, the name means its first declaration everywhere: a `type`, enum or generic type declared second under a taken name is left out (not checked further, so its body adds no errors); an enum one of whose variants takes a taken name is kept whole, that variant included, as its type's structure (2.1), so a pattern on a value of it still finds the variant (5.1), while the bare name in an expression is the first declaration's. So:

- two enums of one module cannot both have a variant `Red`;
- a variant cannot have the name of a type, a struct, an enum (its own included: `enum Json { Json }` is refused), a host type or a generic type;
- a variant never meets a function, a global, a `def` or a `data` block: their names start with a lower-case letter. (A generic type is the one function with a capital letter, and it is in the namespace.)
- a comptime type parameter cannot take a variant's name, as it cannot take a type's: `type parameter 'Red' has the name of a variant declared in this module`.

**In an expression**, a capitalised name is the module's: a variant, or a type (a struct's constructor). There is one meaning per module, so nothing is inferred from context.

**In a pattern**, the name is looked up among the variants of the subject's enum, not in the module (5.1). So a `match` reads the same whatever else the module declares, and a module can take apart an enum value whose type another module declared.

**Why bare only.** The reference's examples write variants bare, in patterns and in values. Bare names with one namespace need no new syntax and no inference, and every name has one meaning per module, which is easy to state and to implement in a second compiler. A qualified form `Color.Red` can be added later without changing anything here (today `Color.Red` is a syntax error: `.Red` is no member name, so the form is free); it is listed for the owner (11, D1).

**What it costs, said outright in the reference (1.3 and 7.1).** Two enums of one module cannot share a variant name, and an enum cannot have a variant named as one of the module's types. Since a type is never imported (7.1), a module that uses another module's enum declares it again with all its variants (2.1, 6.5), and so takes all its variant names. Together these are a wall, not an inconvenience: a module cannot declare two enums that have a variant name in common, nor an enum whose variant is named as one of its own types. With `enum Token { None, Word([]u8) }` in one library and `enum Json { None, Number(f64) }` in another, a module that uses both can declare only one of them (`'None' is already declared` at the second), and so can write only that one's type (`func f(t: Token, j: Json)` cannot be written) and build only that one's values. It can still take the other's values apart, since a pattern looks its names up in the subject's enum (5.1), when it gets them from an import whose result type is left out (7.1 takes it from the export). The same will hold for `Option(T)` later (8): a module that declares an `Option` with `None` and `Some` has given those names away. The qualified form is the way out, for the owner to choose (11, D1, D2).

```ents
enum Light { Red, Amber, Green }
enum Color { Red, Blue }          // 'Red' is already declared (first declared at 1:14)
type Amber = u32                  // 'Amber' is already declared (first declared at 1:19)
type P = (x: i32, y: i32)
type P = (a: u8)                  // 'P' is already declared (first declared at 4:6): the first P stands
func Vec(comptime T: type) -> type => (p: *T)
type Vec = u32                    // 'Vec' is already declared (first declared at 6:6)
```

```errors
'Red' is already declared (first declared at 1:14)
'Amber' is already declared (first declared at 1:19)
'P' is already declared (first declared at 4:6)
'Vec' is already declared (first declared at 6:6)
```

(The first declared position is where the name is written: after `enum`, after `type`, after `func`, or at the variant. The implementer checks each position against the compiler; the spec example pins them.)

### 1.4 Grammar and AST changes

1. **A bare type identifier is a primary expression.** After `PrimaryExpr_constructor`, add `| typeIdent -- variant` (PEG order: the constructor is tried first, so `Rgb(1, 2, 3)` stays a constructor). Its AST is an `IdentExpr` whose name starts with a capital letter, as the callee of a constructor already is. A line that starts with `(` after a line that ends in a unit variant continues it as a call, by the rule of 1.6 that holds for every expression (`let c = Red` then `(a)` on the next line is `Red(a)`), which is then the unit-variant error.

2. **Arguments.** Today a bare type identifier in an argument is parsed as a type (`TypeLit`, through `bareTypeIdent` in `typeOnlyStart`), so `f(Red)` and `(Red, 1)` would be a `TypeExpr` (probe p2: `'Red' is a type; a type can only be passed for a comptime parameter`). Take `bareTypeIdent` out of `typeOnlyStart`: a bare capitalised name in an argument is then an expression, an `IdentExpr`, as `u32` is, and the checker reads it as a type where a type is asked for. This follows the rule grammar.md already states for `Arg` ("an argument that is both an expression and a type stays an expression, which the checker reads as a type where the parameter is one"), and gives a unit variant one AST shape everywhere: argument, tuple element, array element, arm value.

   **The rule for reading an argument as a type.** `typeOfArg` (through `typeApplied`, the one way the checker asks "is this argument a type?") reads a capitalised `IdentExpr` as a `TypeRef` **unless its name, looked up where the argument is written, is a variant**. So it is a type when the name is a `type`, an enum, a host type, a generic type, a type parameter, or nothing at all (a name that names nothing is then `unknown type 'Nope'` where it is resolved as a type, as today). The same test applies wherever `typeOfArg` reads a capitalised name: the callee of a call read as a type application (`Solid(Red)` is never `TypeApply(Solid, [Red])`, since `Solid` is a variant, and `Point(u32)` stays what it is today) and the elements of a tuple (`(Red, Blue)` is no type, `(Point, u32)` is). `typeOfArg` is a free function and purely syntactic today, so it takes, beside `apply`, a second callback `isVariant(name)`, which `typeApplied` gives from `this.lookup`. Every caller of `typeApplied` then sees a variant as a value: the recovery inference of arguments (checker.ts 5835, 5901, 6016, 6237, 6460), `inferGenericCall`'s values (9281), `shownArg`'s messages (6068), the call-of-a-call constructor check (5779), `applicationOf` and `evalComptimeArg`. (A variant given for a comptime type parameter is then `argument 1 of 'id' must be a type: T is a type parameter`, today's message for a value there.) The places that skip a `TypeExpr` argument by its kind (the register count of `checkSize`, checker.ts 4756; the instance substitution in `cloneAst`, which already turns a substituted `IdentExpr` into a `TypeExpr`) skip an `IdentExpr` that `typeApplied` reads as a type, the same way. Golden pins that no program changes; checker tests pin that `show(Solid(Red), 1)` and `show((Red, Blue), 1)`, calls that fail (too many arguments), still record references to `Solid`, `Red` and `Blue` (so rename finds them) and print them as values in their messages.

   **Probed**: the three-line prototype in `probes/grammar-prototype.diff` (the `variant` primary, `bareTypeIdent` out of `typeOnlyStart`, `typeOfArg` reading every capitalised `IdentExpr` as a `TypeRef`; the variant test above is the one change the real build adds, and it changes nothing for a program without enums) keeps all 114 golden examples byte for byte; it changes only tests that pin the old AST shape (four in parser.test.ts, two AST blocks of spec/generics.md, at lines 112 and 1531, and the two enum blocks of spec/syntax.md) and one message, `takes(Pt)` for a non-type parameter, which becomes `cannot assign (q: i32, r: i32) to f64` until `inferIdent` says `'Pt' is a type; a type can only be passed for a comptime parameter` for a type's name that is not a callee (generics.test.ts "a type is not a value" and spec/generics.md line 953 pin it). `f(x: T)` then parses, and is refused by the checker instead of the parser. (Fallback if this disturbs generics: keep the grammar, and read a `TypeExpr` that is a bare `TypeRef` naming a variant as that variant, in the checker, codegen and data-pack alike. Worse, since one value then has two AST shapes.)

   A bare type name can now also be the receiver of a method call: `Point.size()` parses, and is `size(Point)` (6.2).

3. **No other grammar change**, and no change to the `mut` action or the `data` check (a variant is no literal on its own, 4.5). `MatchPattern` already has `constructor` (`Rgb(...)`), `variant` (`Red`), `binding`, `literal`, `tuple`, `wildcard`, and `MatchPatternElem` has `named`, `namedShort` and `positional`; `IfExpr_ifLet` and `ElifBranch_elifLet` already take a `MatchPattern`.

4. **AST spans for the editor.** `EnumDecl` gets `identSpan` (where its name is written, after `enum`). `MatchPattern` `constructor` and `variant` get `span` (where the variant's name is written), and `MatchPatternElement` `named` and `namedShort` get `span` (where the field's name is written). `EnumVariant.span.start` is already where its name is.

5. **Bundle and docs.** Run `scripts/bundle-grammar.ts` after editing the `.ohm`; docs/grammar.md follows rule for rule (`PrimaryExpr`, `typeOnlyStart`, and the comment on `Arg`). `spec/syntax.md`'s enum section has three `errors` blocks that say `Expected "("` for bare variants: they become AST blocks (`UPDATE_SPEC=1 bun test spec`, then review the diff).

## 2. Types and checks

### 2.1 What an enum type is

A new resolved type kind, `enum`, holds the variants in order, each with its name and its payload (a field list, as a struct's `ResolvedField[]`, or none for a unit variant) and where its name is written (`at`, as a field has). `enum Color { ... }` declares the name `Color` for that type, exactly as `type Point = (...)` does for a struct: the type cache holds `named('Color', enumType)`, so aliases, forward references, recursion through pointers and messages work as they do for types (`type Hue = Color` is another name for it).

**Identity is structural.** Two enum types are one type when they have the same number of variants and, variant by variant in order, the same name, both unit or both with a payload, and the same payload fields (names and types, as two struct types are compared). The enum's name is not part of it, as a struct's is not (2.8: "whatever they are called"). Within one module two such enums cannot exist (their variant names would clash), so this only matters across modules and for instances of generics (8.4: "types compare structurally"). A type that refers to itself through a pointer is compared as the others are, coming round to a pair already being compared holds (types.ts `followRefs`).

**Why structural.** It is the rule every type but a host type follows, and it makes enums work across source modules with nothing new: a type is not imported (2.11, 7.1), so a module that shares `Color` with another declares it again, with the same variants in the same order, and has the same type. A nominal enum would need type imports, or the host-type rule (one name, program-wide) plus a check that every module declares it alike. Listed for the owner (11, D2).

```ents
// lib.ents
enum Shape { Dot, Circle(r: f32) }
export func area(s: Shape) -> f32 => match s {
  Dot => 0.0
  Circle(r) => 3.0 * r * r
}

// main.ents: its own Shape is lib's
enum Shape { Dot, Circle(r: f32) }
import "./lib" "area" func area(s: Shape) -> f32
export func disk(r: f32) -> f32 => area(Circle(r))
```

A `Shape` declared with its variants in another order, or a payload of another type, is another type: `argument 1: cannot assign Shape to Shape`, which `shownApart` already words as `Shape (enum { Circle(r: f32), Dot })` against the other.

**Shown.** In messages and hovers an enum type is its name. Written out (hover on the declaration, `shownApart`), it is `enum { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), ... }`. Its instance key (canonicalKey) spells the structure, `enum(Red,Blue,...,Rgb(r:u8,g:u8,b:u8),...)`, which `watSafe` turns into `enum<Red|...|Rgb<r:u8|g:u8|b:u8>|...>` (braces are not WAT identifier characters, which is why it is not `enum{...}`); the spelling is not part of the language (8.4).

### 2.2 Where an enum type may appear

Wherever a value type may: a parameter, a result (named or not), a `let`, a `global` (also exported or imported), a field of a struct or tuple, an element of a fixed array, what a pointer, a many-pointer, a slice or a `*[N]T` points to, `data`, a parameter or result of a function type, a payload field of another enum, a type argument of a generic function or generic type, a `type` alias. Not allowed:

| Not allowed | Error |
|---|---|
| `?Color` | `cannot make Color optional: only a pointer, a slice or a host reference has a none` (today's message) |
| `def c = Red`, `def g = Grey(3)` | `def value must be a number or a bool: Red is a value of the enum Color; use a global` (a def is one scalar, 3; a unit variant is a constant, so today's `def value must be a compile-time constant` would say something false) |
| a null-terminated array whose element holds an enum by value at any depth: `*[!]Color`, `[!]Color`, `*[!]Cell` with `type Cell = (e: E, n: u16)`, the rows of a `*[2][!]Color` | `a null-terminated array of an enum is not supported yet: Color`, and `...: Cell holds E` where the enum is inside the element (4.6) |
| a variant's name as a type, `c: Red` | `'Red' is a variant of Color, not a type: write Color` |
| `export enum`, `enum` in a test or a function body | a syntax error |

A length-prefixed array of enums, `*[?]Color`, is allowed: it is laid out as one of any element type is (4.5), and is not read, as no `*[?]T` is read yet (4.6).

### 2.3 Declaration checks

An enum's declaration is checked with the module's `type` declarations, in source order among them (pass 2 of "About This Reference", Examples), except its names, which the one check of 1.3 has already checked in pass 1. Each is one error, at the declaration or at what is wrong in it:

| Mistake | Error |
|---|---|
| a name of the capitalised namespace declared twice (enum, variant, type, host type, generic type, two `type`s too) | `'Color' is already declared (first declared at 1:6)`, at the one declared second (pass 1, 1.3) |
| no variants, `enum Never {}` | `enum 'Never' has no variants` |
| an unknown type in a payload | `unknown type 'Nope'` (today's message), at the type |
| a payload field name twice, `Rgb(r: u8, r: u8)` | `Rgb: field 'r' is declared twice` |
| the enum held in itself, not through a pointer or a slice: `enum List { Nil, Cons(i32, List) }`, also through a struct, `type Pair = (l: List2, n: u32)` with `enum List2 { Nil, More(Pair) }` | `type 'List' contains itself: a type can only refer to itself through a pointer or a slice` (today's message, from `containsByValue`) |
| a host reference in a payload, also inside a struct or array there | `an enum payload cannot hold a host reference yet: Canvas, in Pen` |
| a function type in a payload | `an enum payload cannot hold a function yet: (u32) -> u32, in Call` |
| more than the type-part limit (2.12) | `type 'Big' is too large: written out in full it has more than 65536 parts` (today's message) |

An empty enum is refused because zero (2.4) would be no value of it, and a `match` on it could not be exhaustive with arms. A host reference is refused in a payload because a slot holds numbers or references, not both (3.1), because a plain host reference has no zero (2.4) and because an enum would then not be in memory; a function is refused because a function value is not compiled at all yet (Implementation Status). Both are listed for later (8).

Note: a struct type with two fields of one name is accepted today (probe p4, `type P = (x: i32, x: u8)`, a bug outside this work). The payload check is new; the implementer may make the struct check the same (11, D17).

### 2.4 Zero

**The zero of an enum is its first variant, every part of its payload zero.** In registers it is tag 0 and every slot 0 (the zero every register of a wasm local or global starts as). Every enum has a zero, since an empty enum and a host reference in a payload are refused. Where it is held:

- **Variables.** A variable is zero when its function is entered (3.3): a `let` of an enum without a value holds the zero then, and a `let` without a value sets nothing where it stands, so in a loop it holds what the last pass left (3.3), as a `let x: u32` does. A named result of an enum type starts as the zero. A `global` without a value is the zero. So `let s: Shape` holds `Dot((0.0, 0.0))` when its function is entered, and `global j: Json` is `Null`.
- **Memory.** Bytes that are all zero load as the zero (4.2 reads tag 0, then the first variant's fields, all 0): `data` that a value does not set, `memset(p, 0, n)`, a fresh page. `data cells = mut [Red; 8]` is forty zero bytes, as `mut [0:u8; 40]` would be.
- **Storing the zero is not zeroing the bytes.** A store of the zero writes tag 0 and the first variant's fields as 0, and nothing else (4.3): the other bytes, which another variant's payload may have used, keep what they held. So the bytes of a place are all zero only if nothing but zeros was ever stored there whole; a store of `Red` over `Rgb(1, 2, 3)` leaves the bytes `00 01 02 03 00`.

```ents
data cell = mut [Rgb(1, 2, 3)]     // a *mut [1]Color

test "storing the zero leaves the other bytes" {
  cell[0] = Red
  let bytes = cell as [*]u8
  assert bytes[0] == 0 && bytes[1] == 1 && bytes[2] == 2 && bytes[3] == 3
  assert if let Red = cell[0] { true } else { false }
}

test "a let without a value holds the zero when the function is entered" {
  let seen: u32 = 0
  for i in 3 {
    let c: Color
    if let Red = c { seen += 1 }
    c = Grey(1)
  }
  assert seen == 1                 // passes 1 and 2 see the Grey(1) the pass before left
}
```

```ents
func last-grey(cs: []Color) -> (c: Color) {   // c starts as Red
  for x in cs {
    if let Grey(_) = x { c = x }
  }
}
```

A program that wants no default variant puts a unit variant first (`enum Slot { Empty, Full(u32) }`). Listed for the owner (11, D6, D7).

### 2.5 sizeof

`sizeof(E)` is the size of 4.1: the tag's bytes plus the largest payload's bytes. `sizeof(Dir) == 1`, `sizeof(Color) == 5`, `sizeof(Json) == 9`, `sizeof(Shape) == 13`. It is a `u32` constant like any `sizeof`. It is also the stride of `[*]E`, `*[N]E` and `[]E`, and the size of an `E` field of a struct in memory.

### 2.6 Conversions and casts

An enum converts implicitly to no other type: only to itself (under any of its names, and to a structurally equal enum, which is the same type). No structural coercion either: `enum A { X(i8) }` is no `enum B { X(i32) }`, even where the slots would be alike (9.2's coercion of structs is not extended).

No cast takes or gives an enum value, other than a cast to its own type (`c as Color`). `c as u32` is `cannot cast Color to u32: an enum is no number; match on it`, and `3 as Dir` is `cannot cast int(3) to Dir: an enum value is made by naming its variant`. A cast from a number would make a tag no variant has; a cast to its tag is easy to add later for unit-only enums (11, D5).

**Pointers to enums cast as any pointer does** (2.10): a `*Color`, `*mut Color`, `[*]Color`, `*[N]Color` or `[]Color` is a pointer like any other, so `p as *u8`, `p as [*]u8` and `p as *mut u32` are casts of the address, and so is `a as *Color` from an address `a: u32`. The cast changes what the address is read as, not the bytes.

```ents
func tag-of(p: *Color) -> u8 => (p as *u8).*
func at(a: u32) -> *Color => a as *Color
```

Such a cast, `memcpy`, `memset` and a host that writes the module's memory are the ways bytes the compiler did not lay out come to be read as an enum, a tag no variant has among them (4.3, 5.4).

### 2.7 Equality

`==` and `!=` compare two values of one enum type **whose every variant is a unit variant**, by their tags: `d == North` is `(i32.eq (local.get $d) (i32.const 0))`. On an enum with a payload variant, `==` is `'==' cannot be applied to Color and Color: an enum with a payload is compared with match or if let`, as a struct is refused (2.1, 4.3): comparing the payload would be comparing a struct, a slice or a float part by part, which `==` does nowhere else. `if let Red = c { ... }` and `match` ask which variant a value is (11, D4).

```ents
enum Dir { North, East, South, West }

export func is-north(d: Dir) -> bool => d == North
```

```wat
(func $is-north (param $d i32) (result i32)
  (i32.eq (local.get $d) (i32.const 0))
)
```

**No other operator takes an enum, and no builtin does.** The checker classifies an operand by its type, never by its wasm type, so a unit-only enum, one `i32` in wasm, is no integer to it. Refused, each with the message it gives today for a struct (probe probes/probes2/o1.ents), the enum named as written:

| Use | Error |
|---|---|
| arithmetic, bitwise and shift operators, `d + 1`, `d & 1`, `d << 1` | `'+' cannot be applied to Dir and int(1)` |
| `<`, `<=`, `>`, `>=`, also between two values of one enum | `'<' cannot be applied to Dir and Dir` |
| unary `-`, `!`, `~` | `'-' needs a number, not Dir`, `operand of '!' must be bool, not Dir`, `'~' needs an integer, not Dir` |
| compound assignment, `d += 1` | `'+=' cannot be applied to Dir and int(1)` |
| a builtin, `min(d, d)`, `max`, `abs`, ... | `min requires a numeric type, got Dir` |
| an index, `xs[d]` | `an index must be an integer of at most 32 bits, not Dir` |
| a loop count or what a `for` walks, `for i in d` | `cannot iterate over Dir: use a count, a slice, or a pointer to a fixed-size array` |
| a condition, `if d`, `while d`, `when d` | `condition must be bool, not Dir` |
| a `${d}` in a template whose elements are `[]u8`, `` `at ${d}` `` | `cannot assign Dir to u8` (a template is the array literal of its fragments, 1.5: `${d}` is an element, of the element type) |

(After the builtin's error, today's recovery types the call as an `i32`, and a second `cannot assign i32 to Dir` follows where a `Dir` is wanted, as for a struct; that is today's known behaviour of builtins, not this work's.)

### 2.8 Limits

2.12 counts an enum as a type of parts like any other: **an enum counts 1, each variant 1, and each payload field what its type counts** (as a struct's field does, by value where the enum is held by value; the payload adds no part of its own). So `Dir` is 5 parts, and `Color` is 17: 1, 7 for its variants, 3 and 3 for the fields of `Rgb` and `Hsl`, 1 for `Grey`'s, and 2 for `Darker`'s `*Color` (the pointer, and `Color` cut where it comes round, as 2.12 counts a type that refers to itself). So an enum has at most 65535 unit variants (65536 parts is reached, not passed), and its tag in memory is a `u8` or a `u16`: the `u32` tag of 4.1 cannot arise while the limit is 65536.

**Registers.** An enum value held in registers is 1 + its slots registers (the tag and the slots), and they count toward the 1000 registers of parameters, results and a block's value, the 50000 of a function and the globals, imports and exports of a module (2.12), as a struct's fields do. Which values are held in registers, exactly:

- held whole, and counted as 1 + slots: a parameter, a result, a variable, a global, a binding of that enum type, the value of an expression of that type (a call's result, a constructor used as a value, an `if` or `match` that gives one), and a value loaded from memory (4.2), which a `match` subject or an `if let` value in memory is, since it is loaded first (5.5); and the scratch locals a store (4.3) or a fill (4.4) of a value that is not a variant written there keeps it in;
- not held whole: a variant written into memory (4.3's first form, `p.* = Small(0)`, also inside an aggregate literal stored there) counts only its tag and its fields' values, as a struct literal stored in place counts its fields; a load that is only stored again whole (`p.* = q.*`) is held whole (the second form), so it counts.

```ents
enum Blob { Small(u32), Big(bytes: [60000]u8) }    // 60001 registers held by value; 60001 bytes in memory

func reset(p: *mut Blob) { p.* = Small(0) }       // accepted: a tag and one u32
func size(p: *Blob) -> u32 => match p.* {         // refused: the subject is loaded, 60001 registers
  Small(n) => n
  Big(_) => 60000
}
```

```errors
function 'size' needs more than 50000 registers, the most a wasm function has
```

A payload that large belongs behind a pointer, `Big(bytes: *[60000]u8)`, as the message's advice says.

## 3. Registers (the stack representation)

### 3.1 Slots

An enum held by value (a parameter, a result, a variable, a global, a field or element of one held by value, the value of an expression) is wasm values: **an `i32` tag, then its slots.** The slots are computed from the declaration alone:

1. Each variant's payload is laid out in registers as the struct of its fields would be (9.3), giving that variant's list of wasm values in order: a number or bool or pointer is one value, a slice two (`ptr`, then `len`), a `u128` two `i64`s (low first), a struct or tuple its fields in turn, a fixed array its elements in turn, a nested enum its own tag and slots. A unit variant's list is empty. Call the `j`-th value of a variant's list its value at position `j`.
2. The enum has as many slots as the longest list.
3. Slot `j` holds, for each variant whose list reaches `j`, that variant's value at position `j`. Its wasm type is:
   - the one type those values have, where they all have one (all `i32`, all `i64`, all `f32` or all `f64`);
   - otherwise `i64`, where one of them is an `i64` or an `f64`;
   - otherwise `i32` (they are `i32`s and `f32`s).

So the tag is always one `i32`, and an enum of unit variants only is that `i32` alone.

| Enum | Lists by variant | Slots | Registers |
|---|---|---|---|
| `Dir` | all empty | none | `i32` |
| `Color` | Rgb, Hsl `[i32 i32 i32]`; Grey `[i32]`; Darker `[i32]` | `i32 i32 i32` | `i32 i32 i32 i32` |
| `Json` | Boolean `[i32]`; Number `[f64]`; String, Array, Object `[i32 i32]` | `i64 i32` | `i32 i64 i32` |
| `Shape` | Dot `[f32 f32]`; Circle `[f32 f32 f32]`; Path `[i32 i32]` | `i32 i32 f32` | `i32 i32 i32 f32` |
| `enum Num { Int(i64), Float(f64), Small(f32), Pair(u8, f32) }` | `[i64]`, `[f64]`, `[f32]`, `[i32 f32]` | `i64 f32` | `i32 i64 f32` |
| `enum Big { Small(u32), Large(u128) }` | `[i32]`, `[i64 i64]` | `i64 i64` | `i32 i64 i64` |
| `enum Paint { None, Solid(Color), Mix(Color, Color) }` | Solid `[i32 ×4]`; Mix `[i32 ×8]` | eight `i32` | nine `i32` |

**Why this rule.** It is the reference's ("for each position across all variants, the smallest wasm type that holds every type at that position"; a slot that holds an integer and a float is an `i64`), made exact for the two cases it leaves open. A mix of `f32` and `f64` is an `i64`, not an `f64`: `f64.promote_f32` and `f32.demote_f64` may change a NaN's bits (the wasm spec makes them nondeterministic there), and a payload must come back bit for bit. A mix of `i32` and `f32` is an `i32`, the smallest type that holds both bit for bit. Positions are strict: a value is never moved to an earlier slot that another variant leaves free, so the slot of a field is known from its variant alone.

### 3.2 In and out of a slot

A value of wasm type `w` goes into a slot of type `s`, and comes back out, so:

| `w` → slot `s` | In | Out |
|---|---|---|
| same type | nothing | nothing |
| `i32` → `i64` | `i64.extend_i32_u` | `i32.wrap_i64` |
| `f64` → `i64` | `i64.reinterpret_f64` | `f64.reinterpret_i64` |
| `f32` → `i32` | `i32.reinterpret_f32` | `f32.reinterpret_i32` |
| `f32` → `i64` | `i32.reinterpret_f32`, then `i64.extend_i32_u` | `i32.wrap_i64`, then `f32.reinterpret_i32` |

Each round trip gives back the bits that went in. An integer narrower than 32 bits is held in its `i32` as everywhere (9.3: a `u8` zero-extended, an `i8` sign-extended, a `bool` 0 or 1); `i64.extend_i32_u` keeps those 32 bits, and `i32.wrap_i64` gives them back, so no masking is needed coming out. **A slot the variant's list does not reach holds 0** (`i32.const 0`, `i64.const 0`, `f32.const 0`, `f64.const 0`) in every value the compiler makes: a construction, a load, a zero. Nothing depends on it; it makes every value the compiler builds one definite set of bits.

### 3.3 Parameters, results, locals and globals

An enum is that many parameters, results, locals or wasm globals, in order, as a struct is (9.2): an exported or imported function of an enum is the function with those wasm parameters and results, and an exported global of an enum is one wasm global per register. In the WAT the registers are named after the variable: `c_tag` for the tag, then `c_0`, `c_1`, ... for the slots; an enum of unit variants only, one `i32`, is named as the variable is, `d`. Within a struct the names nest as fields' do (`px_c_tag`, `px_c_0`, ...). The export names of a global's registers follow the same rule (7.2's `name_part`): `export global last: Json` is the wasm globals `last_tag`, `last_0` and `last_1`. These names are not checked against the module's other export names, as no part's name is today (7.2's known bug, which this extends: `export global c: Color` beside `export global c_tag: u32` gives two exports named `"c_tag"` and a module that does not validate). 7.2's known-bug sentence and Implementation Status name the enum case too; fixing it, for every global of several registers at once, is a separate change (11, D33).

```ents
export func is-red(c: Color) -> bool => match c {
  Red => true
  _ => false
}
```

```wat
(func $is-red (param $c_tag i32) (param $c_0 i32) (param $c_1 i32) (param $c_2 i32) (result i32)
  (if (result i32) (i32.eq (local.get $c_tag) (i32.const 0)) (then (i32.const 1)) (else (i32.const 0)))
)
```

A global's initializer is a compile-time constant (3.3): a unit variant, or a constructor whose arguments are constants. Each register's initial value is computed when the program is compiled (a wasm global's initializer is a constant instruction, and `reinterpret` and `extend` are none), and **it is exactly the bits 3.2's "in" gives for the value at run time**: the value as its wasm type holds it (an `i8` or `i16` sign-extended into its `i32`, a `u8` or `u16` zero-extended, a `bool` 0 or 1), then the slot's conversion applied to those bits. So a float in an integer slot is its bits, and an `i32` in an `i64` slot is its 32 bits zero-extended: with `enum M { A(i32), B(f64) }`, `A(-1)` is `(i64.const 4294967295)` in slot 0, never `(i64.const -1)`, because `A(x)` built at run time from an `x` of -1 is `(i64.extend_i32_u (local.get $x))`, 4294967295, and a host must read one value one way. `A(-1:i8)` of an `enum N { A(i8), B(f64) }` is the same 4294967295: the `i8` -1 is the `i32` 0xFFFFFFFF. Codegen folding a constructor of constants (a `return A(-1)`) gives the same bits.

```ents
global last: Json = Number(1.5)
global start: Shape = Dot((1.0, 2.0))
global none: Json
enum M { A(i32), B(f64) }        // slot 0 is an i64
global minus: M = A(-1)
```

```wat
(global $last_tag (mut i32) (i32.const 2))
(global $last_0 (mut i64) (i64.const 4609434218613702656))
(global $last_1 (mut i32) (i32.const 0))
(global $start_tag (mut i32) (i32.const 0))
(global $start_0 (mut i32) (i32.const 1065353216))
(global $start_1 (mut i32) (i32.const 1073741824))
(global $start_2 (mut f32) (f32.const 0))
(global $none_tag (mut i32) (i32.const 0))
(global $none_0 (mut i64) (i64.const 0))
(global $none_1 (mut i32) (i32.const 0))
(global $minus_tag (mut i32) (i32.const 0))
(global $minus_0 (mut i64) (i64.const 4294967295))
```

The spec example pins it with `same-wasm` (the module has the export names and the constants, not the globals' names):

```ents
enum M { A(i32), B(f64) }
export global g: M = A(-1)
```

```ents same-wasm
export global g_tag: u32 = 0
export global g_0: u64 = 4294967295
```

and a codegen test pins that the host reads the same `BigInt`, 4294967295n, from the exported global `g_0` and from slot 0 of `export func h(x: i32) -> M => A(x)` called with -1. (Storing both to memory and comparing the bytes would not tell the two apart: the store of 4.3 takes the slot out with `i32.wrap_i64`, which drops the high bits either way.)

### 3.4 Building a variant

A unit variant is its tag, then a 0 for each slot. A payload variant is its tag, then its payload's values (computed in the order written, as a struct constructor's, then each in its place), each put in its slot (3.2), then a 0 for each slot its list does not reach. That is the whole cost of a variant in registers: the instructions its payload needs, and constants.

```ents
export func grey(level: u8) -> Color => Grey(level)
export func red() -> Color => Red
export func number(x: f64) -> Json => Number(x)
export func flag(b: bool) -> Json => Boolean(b)
export func text(s: []u8) -> Json => String(s)
export func disk(p: Point, r: f32) -> Shape => Circle(p, r)
```

```wat
(func $grey (param $level i32) (result i32 i32 i32 i32)
  (i32.const 5) (local.get $level) (i32.const 0) (i32.const 0)
)
(func $red (result i32 i32 i32 i32)
  (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)
)
(func $number (param $x f64) (result i32 i64 i32)
  (i32.const 2) (i64.reinterpret_f64 (local.get $x)) (i32.const 0)
)
(func $flag (param $b i32) (result i32 i64 i32)
  (i32.const 1) (i64.extend_i32_u (local.get $b)) (i32.const 0)
)
(func $text (param $s_ptr i32) (param $s_len i32) (result i32 i64 i32)
  (i32.const 3) (i64.extend_i32_u (local.get $s_ptr)) (local.get $s_len)
)
(func $disk (param $p_x f32) (param $p_y f32) (param $r f32) (result i32 i32 i32 f32)
  (i32.const 1) (i32.reinterpret_f32 (local.get $p_x)) (i32.reinterpret_f32 (local.get $p_y)) (local.get $r)
)
```

**The order, exactly.** The tag constant is pushed first. Then each payload value, in the order written, is put in its slots by one of two forms:

- **Part by part**, where the value is written so that its parts are separate expressions: a read of a variable (a local, a parameter, a global, or a field of one held by value), a tuple literal, a struct constructor, a variant constructor, and these nested. Each part is pushed, with its conversion of 3.2 around it where its slot needs one (`(i32.reinterpret_f32 (local.get $p_x))` above).
- **Whole**, for any other value of several wasm values, which leaves them all on the stack at once (a call, an `if`, a `match`, a block, a load from memory). Where none of its values needs a conversion, it stays on the stack as it is. Where one does, all its values go into scratch locals, one per value, last value first (`local.set` off the stack), and are then pushed from them in order, each with its conversion. A value of one wasm value is never put in a scratch local: its conversion wraps it.

Then a 0 for each slot the variant's list does not reach. So, with `func make-color() -> Color` and `func make-point() -> Point`:

```ents
export func solid() -> Paint => Solid(make-color())   // Paint's slots are all i32: no conversion
export func dot() -> Shape => Dot(make-point())        // Dot's two f32s go into i32 slots
```

```wat
(func $make-color (result i32 i32 i32 i32)
  (i32.const 5) (i32.const 3) (i32.const 0) (i32.const 0)
)
(func $make-point (result f32 f32)
  (f32.const 1) (f32.const 2)
)
(func $solid (result i32 i32 i32 i32 i32 i32 i32 i32 i32)
  (i32.const 1) (call $make-color) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)
)
(func $dot (result i32 i32 i32 f32)
  (local $__tmp_0 f32)
  (local $__tmp_1 f32)
  (i32.const 0)
  (call $make-point)
  (local.set $__tmp_1)
  (local.set $__tmp_0)
  (i32.reinterpret_f32 (local.get $__tmp_0)) (i32.reinterpret_f32 (local.get $__tmp_1)) (f32.const 0)
)
```

That an enum costs nothing beyond this is shown with `same-wasm`: `grey` above is the same module as

```ents
export func grey(level: u8) -> (u32, u32, u32, u32) => (5, level, 0, 0)
```

Assigning a variable of an enum sets all its registers (`c = Grey(7)` sets `c_tag`, `c_0`, `c_1`, `c_2`). A value is read only through `match`, `if let` and `elif let` (5); an enum has no members (`c.r` is `no field 'r' on type Color: take a variant apart with match or if let`), and `let` and `set` do not take it apart (`cannot destructure non-tuple type: Color`).

## 4. Memory (the memory representation)

### 4.1 Layout

An enum in memory is, with no padding and no alignment between them (9.6):

1. **The tag**, the smallest unsigned integer that counts the variants: a `u8` for up to 256 variants, a `u16` for up to 65536, else a `u32` (which 2.8's limit keeps from arising now). Little-endian, as every number in memory.
2. **The payload** of the variant the tag names, right after the tag: its fields one after another as a struct's are (9.6), each laid out as its type is in memory, a nested struct, fixed array or enum in place. A unit variant has none.
3. **Padding** after a shorter payload, up to the largest payload: the enum's size is the tag's bytes plus the largest payload's bytes, whichever variant it holds.

| Variant of `Color` (5 bytes) | Bytes |
|---|---|
| `Red`, `Blue`, `Green` | tag 0, 1, 2; then 4 bytes of padding |
| `Rgb(r, g, b)`, `Hsl(h, s, l)` | tag 3, 4; `r`/`h` at 1, `g`/`s` at 2, `b`/`l` at 3; 1 byte of padding |
| `Grey(b)` | tag 5; `b` at 1; 3 bytes of padding |
| `Darker(c)` | tag 6; the address `c` at 1 to 4 |

| Variant of `Json` (9 bytes) | Bytes |
|---|---|
| `Null` | tag 0; 8 of padding |
| `Boolean(b)` | tag 1; `b` at 1; 7 of padding |
| `Number(x)` | tag 2; the `f64` at 1 to 8 |
| `String(s)`, `Array(a)`, `Object(o)` | tag 3, 4, 5; the address at 1, the length at 5 |

`Shape` is 13 bytes: `Dot` has `x` at 1 and `y` at 5, `Circle` `at.x` at 1, `at.y` at 5 and `r` at 9, `Path` the address at 1 and the length at 5.

**Padding is never written by a store and never read by a load**: not by an assignment (4.3), not by a range fill (4.4), not by the store of an aggregate that holds the enum (4.4). In `data` it is zero, as every byte the data does not set. Only what moves bytes as bytes writes it: `memcpy`, `memset` and a range copy (4.4). So two places that hold the same value can differ in their padding bytes, and a program that compares or hashes an enum's bytes in memory sees that; the zero stored over a longer variant is one such case (2.4). (Writing zeros there would cost a store for every shorter variant, on every store; 11, D7.)

### 4.2 Loading

An enum is loaded from an address by reading its tag, and then the fields of the variant the tag names, each as its own type, each put in its slot (3.2); the slots that variant does not reach are 0. In wasm this is the tag's load, then one `if` for each payload variant in declaration order, nested in the `else` of the one before it, whose result is the slots; the innermost `else`, for a unit variant or a tag no variant has, gives zeros. The address is evaluated once, into a scratch local unless it is a local's read or a constant, as for a struct (9.6). A tag no variant has is not checked here: the value keeps it, and a `match` on it traps (5.4). An enum of unit variants only is its tag's load.

```ents
export func load(p: *Color) -> Color => p.*
export func load-dir(p: *Dir) -> Dir => p.*
```

```wat
(func $load (param $p i32) (result i32 i32 i32 i32)
  (local $__tag i32)
  (local.tee $__tag (i32.load8_u (local.get $p)))
  (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 3))
    (then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))
    (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 4))
      (then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))
      (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 5))
        (then (i32.load8_u offset=1 (local.get $p)) (i32.const 0) (i32.const 0))
        (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 6))
          (then (i32.load offset=1 (local.get $p)) (i32.const 0) (i32.const 0))
          (else (i32.const 0) (i32.const 0) (i32.const 0)))))))))
)
(func $load-dir (param $p i32) (result i32)
  (i32.load8_u (local.get $p))
)
```

A `Json` field goes into its slot as it does in registers: `Number`'s branch is `(i64.reinterpret_f64 (f64.load offset=1 (local.get $p))) (i32.const 0)`, `Boolean`'s `(i64.extend_i32_u (i32.load8_u offset=1 (local.get $p))) (i32.const 0)`, `String`'s `(i64.extend_i32_u (i32.load offset=1 (local.get $p))) (i32.load offset=5 (local.get $p))`. A `u16` tag is `i32.load16_u`, a `u32` tag `i32.load`.

So a load costs the tag's load, a compare for each payload variant up to the one it holds, and that variant's loads. Every read of an enum in memory as a value is this load: `let c = p.*`, `for c in xs`, an argument `f(p.*)`, and a `match` or `if let` on a place in memory (5.5).

### 4.3 Storing

An assignment to a place in memory computes the address first, then the whole value, and then stores (9.6's rule: a value is read whole before any of it is written). What it stores:

- **A variant written there** (a unit variant's name, or a constructor): it is stored as the struct `(tag: uN, fields...)` of that variant is stored by 9.6, `uN` the tag's type of 4.1: the tag constant at the address, then that variant's fields, each at its offset. So 9.6's rules hold for it unchanged, its order among them: where a field after the first reads or writes memory (`p.* = Grey(b[0])`, with `b` an alias of `p`), all its parts go on the stack, each above its address, before the stores run. `list[k] = Rgb(r, g, b)` is four stores; `p.* = Red` is one.
- **Any other value** (a variable, a call, a load, an `if`): the value's registers are computed whole, into scratch locals, one per register, last register first (a read of a variable is not copied: its registers are its own). Then the tag is stored, and then one `if` for each payload variant in declaration order, nested in the `else` of the one before, stores that variant's fields from its slots (3.2, out). A unit variant stores its tag alone.

The padding is never written.

**A tag is stored in its width.** `i32.store8` or `i32.store16` keeps the low 8 or 16 bits of the tag register. The compiler makes no tag a variant does not have; one comes only from a host that passes it (6.4), which is trusted not to (7.2: the host is trusted to pass values of the declared types), or from bytes written as bytes (2.6). Such a tag in registers is stored truncated: where its low bits are a tag a variant has (259 for a `Color` stores 3, `Rgb`), the place then holds that variant, with whatever bytes its fields' places held before (the `if`s matched no variant and stored no field), and a later load or match reads it as that variant without a trap; where they are not (9 stores 9), it stays a tag no variant has, and a match on it traps (5.4). So a tag no variant has is detected by a match while it is in registers, and once stored only if its low bits are none either.

```ents
export func put(p: *mut Color, k: u8) { p.* = Grey(k) }
export func copy(p: *mut Color, c: Color) { p.* = c }
```

```wat
(func $put (param $p i32) (param $k i32)
  (i32.store8 (local.get $p) (i32.const 5))
  (i32.store8 offset=1 (local.get $p) (local.get $k))
)
(func $copy (param $p i32) (param $c_tag i32) (param $c_0 i32) (param $c_1 i32) (param $c_2 i32)
  (i32.store8 (local.get $p) (local.get $c_tag))
  (if (i32.eq (local.get $c_tag) (i32.const 3))
    (then (i32.store8 offset=1 (local.get $p) (local.get $c_0)) (i32.store8 offset=2 (local.get $p) (local.get $c_1)) (i32.store8 offset=3 (local.get $p) (local.get $c_2)))
    (else (if (i32.eq (local.get $c_tag) (i32.const 4))
      (then (i32.store8 offset=1 (local.get $p) (local.get $c_0)) (i32.store8 offset=2 (local.get $p) (local.get $c_1)) (i32.store8 offset=3 (local.get $p) (local.get $c_2)))
      (else (if (i32.eq (local.get $c_tag) (i32.const 5))
        (then (i32.store8 offset=1 (local.get $p) (local.get $c_0)))
        (else (if (i32.eq (local.get $c_tag) (i32.const 6))
          (then (i32.store offset=1 (local.get $p) (local.get $c_0))))))))))
)
```

A `u8` field stored from an `i32` slot is `i32.store8`, which keeps the low byte; a field in an `i64` slot is taken out first (`(i32.store8 offset=1 (local.get $p) (i32.wrap_i64 (local.get $j_0)))` for `Boolean`, `(f64.store offset=1 (local.get $p) (f64.reinterpret_i64 (local.get $j_0)))` for `Number`).

### 4.4 Through pointers, in arrays and in structs

What holds for structs in memory holds for enums (9.6), with 4.2 and 4.3 for the value itself:

- `p.*` with `p: *Color` loads; `p.* = v` needs a `*mut Color` (`cannot write through const pointer`).
- `[*]Color`, `*[N]Color` and `[]Color` have the stride `sizeof(Color)`, 5: `xs[i]` is the enum at `xs + i * 5`, with the index rules of 4.7 (a constant or ranged index into a `*[N]Color` needs no check, any other needs `if let` or `??`). `for c in xs` loads each in turn, by 4.2, the whole value. `&xs[i]` is a `?*Color`.
- A field of an enum type in a struct lies in place: `type Pixel = (c: Color, a: u8)` is 6 bytes, `c` at 0 and `a` at 5, and `q.c` through a `*Pixel` is a place, loaded or stored there by 4.2 and 4.3.
- `[4]Color` held by value is 16 registers; a struct `(c: Color, a: u8)` held by value is 5 (`c_tag`, `c_0`, `c_1`, `c_2`, `a`).
- `memcpy`, `memset` and range copies move an enum's bytes as any bytes, padding included.

**A struct, tuple or fixed array that holds an enum**, as a whole value in memory (`q.*` for `q: *Pixel`, an element of a `[]Pixel`, `b.*` for a `type Board = (cells: [4]Color, turn: u8)`), at any depth. Today's loads and stores of aggregates are built on `memoryParts`, one flat list of scalars at fixed offsets in the order of the wasm values; an enum has no such list (its bytes depend on its variant), so `memoryParts` of an enum is null, and an aggregate that holds one is loaded and stored by these rules instead (`aggregateParts` must not throw for it):

- **Load**: part by part, in field order (a fixed array's elements in order, nested as deep as they go): a scalar, slice or wide-integer part as today, an enum part by 4.2 at its offset. The address is computed once, into a scratch local unless it is a local's read or a constant, as for a struct (9.6). The registers come out in the aggregate's order (3.3).
- **Store of a literal whose every enum part is a variant written there** (`q.* = Pixel(Grey(k), 9)`, `q.* = (Red, 0)`, at any depth): each variant is the struct `(tag: uN, fields...)` of that variant (4.3), so the whole value is a struct of fixed parts, the tag constants among them, and it is stored as such a struct is by 9.6, its order for parts that read or write memory included. The padding of each enum part is not among the parts.
- **Store of any other value** (a variable, a call, a load, a literal with an enum part that is not a variant written there): the address is computed first (into a scratch local unless it is a local's read or a constant), then the value's registers, whole, into scratch locals, one per register, last register first (a read of a variable is not copied); then the parts are stored in field order: a scalar part by its store, an enum part by 4.3's second form (its tag, then the `if`s) from its registers.

```ents
type Pixel = (c: Color, a: u8)

export func load-px(q: *Pixel) -> Pixel => q.*
export func store-px(q: *mut Pixel, px: Pixel) { q.* = px }
export func put-px(q: *mut Pixel, k: u8) { q.* = Pixel(Grey(k), 9) }
func make-px() -> Pixel => Pixel(Rgb(1, 2, 3), 4)
export func call-px(q: *mut Pixel) { q.* = make-px() }
```

```wat
(func $load-px (param $q i32) (result i32 i32 i32 i32 i32)
  (local $__tag i32)
  (local.tee $__tag (i32.load8_u (local.get $q)))
  (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 3))
    (then (i32.load8_u offset=1 (local.get $q)) (i32.load8_u offset=2 (local.get $q)) (i32.load8_u offset=3 (local.get $q)))
    (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 4))
      (then (i32.load8_u offset=1 (local.get $q)) (i32.load8_u offset=2 (local.get $q)) (i32.load8_u offset=3 (local.get $q)))
      (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 5))
        (then (i32.load8_u offset=1 (local.get $q)) (i32.const 0) (i32.const 0))
        (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 6))
          (then (i32.load offset=1 (local.get $q)) (i32.const 0) (i32.const 0))
          (else (i32.const 0) (i32.const 0) (i32.const 0)))))))))
  (i32.load8_u offset=5 (local.get $q))
)
(func $store-px (param $q i32) (param $px_c_tag i32) (param $px_c_0 i32) (param $px_c_1 i32) (param $px_c_2 i32) (param $px_a i32)
  (i32.store8 (local.get $q) (local.get $px_c_tag))
  (if (i32.eq (local.get $px_c_tag) (i32.const 3))
    (then (i32.store8 offset=1 (local.get $q) (local.get $px_c_0)) (i32.store8 offset=2 (local.get $q) (local.get $px_c_1)) (i32.store8 offset=3 (local.get $q) (local.get $px_c_2)))
    (else (if (i32.eq (local.get $px_c_tag) (i32.const 4))
      (then (i32.store8 offset=1 (local.get $q) (local.get $px_c_0)) (i32.store8 offset=2 (local.get $q) (local.get $px_c_1)) (i32.store8 offset=3 (local.get $q) (local.get $px_c_2)))
      (else (if (i32.eq (local.get $px_c_tag) (i32.const 5))
        (then (i32.store8 offset=1 (local.get $q) (local.get $px_c_0)))
        (else (if (i32.eq (local.get $px_c_tag) (i32.const 6))
          (then (i32.store offset=1 (local.get $q) (local.get $px_c_0))))))))))
  (i32.store8 offset=5 (local.get $q) (local.get $px_a))
)
(func $put-px (param $q i32) (param $k i32)
  (i32.store8 (local.get $q) (i32.const 5))
  (i32.store8 offset=1 (local.get $q) (local.get $k))
  (i32.store8 offset=5 (local.get $q) (i32.const 9))
)
(func $make-px (result i32 i32 i32 i32 i32)
  (i32.const 3) (i32.const 1) (i32.const 2) (i32.const 3) (i32.const 4)
)
(func $call-px (param $q i32)
  (local $__tmp_0 i32)
  (local $__tmp_1 i32)
  (local $__tmp_2 i32)
  (local $__tmp_3 i32)
  (local $__tmp_4 i32)
  (call $make-px)
  (local.set $__tmp_4)
  (local.set $__tmp_3)
  (local.set $__tmp_2)
  (local.set $__tmp_1)
  (local.set $__tmp_0)
  (i32.store8 (local.get $q) (local.get $__tmp_0))
  (if (i32.eq (local.get $__tmp_0) (i32.const 3))
    (then (i32.store8 offset=1 (local.get $q) (local.get $__tmp_1)) (i32.store8 offset=2 (local.get $q) (local.get $__tmp_2)) (i32.store8 offset=3 (local.get $q) (local.get $__tmp_3)))
    (else (if (i32.eq (local.get $__tmp_0) (i32.const 4))
      (then (i32.store8 offset=1 (local.get $q) (local.get $__tmp_1)) (i32.store8 offset=2 (local.get $q) (local.get $__tmp_2)) (i32.store8 offset=3 (local.get $q) (local.get $__tmp_3)))
      (else (if (i32.eq (local.get $__tmp_0) (i32.const 5))
        (then (i32.store8 offset=1 (local.get $q) (local.get $__tmp_1)))
        (else (if (i32.eq (local.get $__tmp_0) (i32.const 6))
          (then (i32.store offset=1 (local.get $q) (local.get $__tmp_1))))))))))
  (i32.store8 offset=5 (local.get $q) (local.get $__tmp_4))
)
```

(`put-px` is today's store of a struct of the parts `(u8 at 0, u8 at 1, u8 at 5)`, so `memoryParts` is reused per variant: the parts of a variant written there are `memoryParts` of its struct `(tag: uN, fields...)`, and 4.2's branch for a variant loads exactly those parts after the tag. `call-px` differs from today's struct store, which keeps the first register on the stack under its address: an enum part needs its tag twice, for its store and for the tests.)

**Range fills and copies** (4.8 of the reference). A fill of a range whose element type holds an enum at any depth is **never one `memory.fill`**, whatever the value: an enum element is never "zeros" for 4.8's rule, since a `memory.fill` would write the padding that a store leaves (4.1). It is 4.8's loop: the fill computes once what one store of the value computes, into scratch locals, last first (the fields' values of a variant written there, as `greys` shows, or all the registers of any other value), and then each pass stores one element from them as 4.3 and the rules above say (for a variant written there, its tag constant and fields; for any other value, the tag store and the `if`s, run in each pass). A range copy is a `memory.copy` of the bytes, as for any element type, and moves the padding with them.

```ents
export func clear(xs: *mut [4]Color) { xs[..] = Red }
export func greys(xs: *mut [4]Color, k: u8) { xs[..] = Grey(k) }
```

```wat
(func $clear (param $xs i32)
  (local $__bulk_p i32)
  (local $__bulk_n i32)
  (local.get $xs) (i32.const 4)
  (local.set $__bulk_n)
  (local.set $__bulk_p)
  (block $__fill
  (loop $__fill_next
  (br_if $__fill (i32.eqz (local.get $__bulk_n)))
  (i32.store8 (local.get $__bulk_p) (i32.const 0))
  (local.set $__bulk_p (i32.add (local.get $__bulk_p) (i32.const 5)))
  (local.set $__bulk_n (i32.sub (local.get $__bulk_n) (i32.const 1)))
  (br $__fill_next)))
)
(func $greys (param $xs i32) (param $k i32)
  (local $__bulk_p i32)
  (local $__bulk_n i32)
  (local $__tmp_0 i32)
  (local.get $xs) (i32.const 4)
  (local.set $__bulk_n)
  (local.set $__bulk_p)
  (local.get $k)
  (local.set $__tmp_0)
  (block $__fill
  (loop $__fill_next
  (br_if $__fill (i32.eqz (local.get $__bulk_n)))
  (i32.store8 (local.get $__bulk_p) (i32.const 5))
  (i32.store8 offset=1 (local.get $__bulk_p) (local.get $__tmp_0))
  (local.set $__bulk_p (i32.add (local.get $__bulk_p) (i32.const 5)))
  (local.set $__bulk_n (i32.sub (local.get $__bulk_n) (i32.const 1)))
  (br $__fill_next)))
)
```

(These follow today's fill loop of a struct value, the simplicity critique's probe `t3.ents` (not kept here), function `k`, which also puts a variable's registers in scratch locals once before the loop.) The spec example: fill a `*mut [4]Color` with `0xff` bytes through `memset`, `xs[0..1] = Red`, and read bytes 1 to 4 back: still `0xff`, as after `xs[0] = Red`.

### 4.5 data, and literals laid out in memory

A variant that is a part of a literal laid out in memory (an element of an array literal or a repeat literal, a field of a tuple literal or a struct constructor that is itself laid out, in `data`, where a pointer or a slice is wanted, or after `&`) is its tag, its payload fields and zeros for the padding, the fields serialized as a struct's are: a field that is a slice or an array pointer given as a literal points at that literal, laid out apart (as for a struct, 9.0). `data cs = [Red, Grey(7)]` is a `*[2]Color`, `data cells = mut [Red; 8]` a `*mut [8]Color`, and `data spot: Pixel = mut (Grey(3), 5)` a `*mut Pixel`, as `data two = mut [Point(1.0, 2.0)]` and `data spot: (Point, u8) = mut (Point(1.0, 2.0), 5)` are accepted today (probes/probes2/dt.ents).

**A variant is no literal on its own**, as a struct's constructor is none: where a literal is required by itself, a variant is refused with today's message for a constructor there (the simplicity critique's probes `t2`, `t5`, `t6`, not kept here). So one enum in `data` is the one-element array `data spot = mut [Red]`, a `*mut [1]Color` (read as `spot[0]`), and:

| Written | Error (today's, as for `Point(5.0, 5.0)`) |
|---|---|
| `data spot: Color = Red` | `data value must be a literal (array, string, tuple, or scalar)` |
| `data spot: Color = mut Red` | `mut goes before a literal (an array, a string or a tuple), not before Red` (from the parser's `mut` action) |
| `let p = &Grey(7)` | `& requires a literal, a value in memory, or an element of an array, slice or many-pointer` |
| `let q: *Color = Red` | `cannot assign Color to *Color` |

(The other way, making a variant count as a literal for `data`, `mut` and `&`, would change the parser's `mut` action and the data check and add rows to the errors; it is left for the owner, 11, D35.)

```ents
data palette: *[3]Color = [Red, Rgb(10, 20, 30), Grey(7)]
data doc: *[2]Json = [String("hi"), Number(1.5)]
```

```wat
(data (i32.const 8) "\00\00\00\00\00\03\0a\14\1e\00\05\07")  ;; palette: *[3]Color
(data (i32.const 23) "hi")
(data (i32.const 25) "\03\17\00\00\00\02\00\00\00\02\00\00\00\00\00\00\f8\3f")  ;; doc: *[2]Json
```

(The order of the entries is the compiler's, 9.0: the addresses are those the same declarations with structs of the same sizes get today, probes/m5.ents, where `palette` takes 8 to 22 and the string inside `doc` is laid out before `doc`. The bytes of each entry are the design: `String("hi")` is the tag 3, the string's address, its length 2; `Number(1.5)` the tag 2 and the eight bytes of 1.5. A data segment stops at its last byte that is not zero, so `palette`'s last three zero bytes cost nothing.)

A literal with a part known only at run time is laid out once with its constant parts, and the run-time parts are stored each time it runs (9.0): in `sum([Grey(x), Red])` the tag 5 is data and `x` is stored at offset 1 of the first element; in `sum([c, Red])` with `c` a variable, the first element is stored whole, as 4.3 stores any other value.

### 4.6 Null-terminated and length-prefixed arrays

**A null-terminated array whose element type holds an enum by value, at any depth, is refused**: `*[!]Color`, `[!]Color`, the rows of a table `*[2][!]Color`, and `*[!]Cell` for `type Cell = (e: E, n: u16)` with `enum E { A, B(u8) }`, or for an element that is a fixed array of enums or a tuple holding a struct that holds one. The message names the enum, and the element where it is inside one: `a null-terminated array of an enum is not supported yet: Color`, `a null-terminated array of an enum is not supported yet: Cell holds E`. It is checked where the type is written, as `?Color` is (E12).

Why: a `[!]` array ends at its first element whose bytes are all zero, and a value that holds an enum can be the zero without its bytes being zero (2.4): writing `(A, 0)` over a `(B(9), 4)` leaves `B`'s byte, so `.len` still counts the element, while the same value written into zeroed memory ends the array (the soundness critique's probe `f1.ents`, not kept here, shows today's scan of a struct's bytes doing exactly that). The length would depend on what was stored before, not on the values. A slice or a `*[N]E` has none of this. Two notes: `.len` already refuses elements not 1, 2, 4 or 8 bytes wide (`Color` is 5, `Json` 9), so without this rule only elements of those widths would be scanned wrongly, but the type is refused whatever its width, which is the simpler rule; and a unit-only enum has no padding, so `*[!]Dir` would be sound (it ends at its first `North`), and could be allowed later (8).

**A length-prefixed array of enums is allowed**: `*[?]Color` is laid out as `*[?]T` is for any element type (a LEB128 length, then the elements of 4.5), and, as for every `*[?]T`, is not read yet (`indexing *[?]Color is not supported yet: its length prefix is not read`). Nothing in it is compared with zero.

## 5. match, if let and elif let

### 5.1 Patterns on an enum

A `match` whose subject is an enum value takes these patterns, and only these:

| Pattern | Matches |
|---|---|
| `_` | any value |
| `Red`, `Rgb` | that variant, whatever its payload (a payload variant's name alone binds nothing) |
| `Rgb(r, g, b)`, `Rgb(r, _, _)` | that variant, its fields by position: exactly one part for each field, each a name (bound to that field) or `_` |
| `Rgb(r:, b: blue)`, `Hsl(l:)` | that variant, its fields by name: `f:` binds the field `f` to a variable `f`, `f: name` binds it to `name`, `f: _` binds nothing; any of the fields, each once, in any order |

- **The names are the subject's.** A pattern's variant name is looked up among the variants of the subject's enum (1.3), whatever the module declares: `Color has no variant 'North': its variants are Red, Blue, Green, Rgb, Hsl, Grey and Darker`.
- **A part is a name or `_`**, nothing else: `Grey(0)`, `Darker(Grey(b))`, `Rgb((r, g), b)` are `a part of a variant pattern is a name or _: compare the value in the arm, Grey(b) => if b == 0 ...`. So a variant pattern never fails once its variant matches, and covering is a matter of variant names (5.3).
- **By position or by name, not both**: `Rgb(r, b:)` is `a variant pattern takes its parts all by position or all by name`. By position, the count is the field count: `Rgb(r, g)` is `Rgb has 3 fields, but the pattern has 2: give each a name or _`. By name, an unknown field is `field 'x' not found in Rgb, whose fields are r, g and b` (and for a payload whose fields have no names, such as `Color2`'s `Grey(u8)` in 1.1, `field 'level' not found in Grey, whose fields have no names: give the parts by position`), and a field taken twice is `Rgb: field 'r' is given twice`.
- **A unit variant has nothing to take apart**: `Red(x)` is `Red is a unit variant: its pattern is Red, without parentheses`.
- **An arm of several patterns** (`Red, Blue, Green =>`) matches where any of them does, and none of them binds a name: `Rgb(r, g, b), Hsl(r, g, b) =>` is `an arm of several patterns binds no names: give Rgb(r, g, b) an arm of its own`. A `_` part is fine there. An arm that lists `_` among its patterns (`Red, _ =>`) is a `_` arm (5.3): it matches every value; its other patterns are still checked (an unknown variant there is E26, a binding in one is E37).
- **Other patterns on an enum subject are errors**: a literal is `cannot match Color against int(0)` (today's message), and a tuple pattern today's `match cannot compare a tuple pattern yet: compare one field at a time`.
- **A lower-case name as the whole pattern is refused on every subject**, an enum or any other: `a name as the whole pattern is not implemented: write _ and use the subject`. Today such a binding pattern (6.3 of the reference, not implemented) binds nothing and never matches (probes/probes2/bp.ents: its uses are `unknown identifier`), a known bug that would also break 5.3 on an enum. One rule for every subject replaces it. The clash check of match bindings (E38) is made first, as today: where the name clashes (`n => n + 1` with a parameter `n`), that is the one error, which keeps today's spec examples (docs/encantis.md 7359, spec/checks.md 755, spec/generics.md 3658) as they are; otherwise it is this error, and the name is declared in its arm as a refused value (5.8), so its uses say nothing more. No example program has such an arm (probed: every match pattern in examples/ is a literal or `_`).

Why parts are names and `_` only: it is all a first build needs to take a variant apart, it keeps exhaustiveness a check of names, and nested patterns, literals in parts and guards (not parsed today) can all come later without changing what is accepted now (8). Why no mixing of position and name: the rule a `let` pattern has for a mix (6.1) has a known bug; a variant pattern does without it. Why a payload variant's bare name matches any payload: `Rgb => "a mix"` is the common case, and a pattern that must name every field to say "this variant" adds nothing. These are owner choices (11, D8 to D11).

### 5.2 Bindings

A name in a variant pattern is a variable of its arm, seen in the arm's body only, of the type of the field it binds (a `u8` for `Rgb(r, g, b)`, a `*Color` for `Darker(c)`, a `Point` for `Dot(p)`). It is checked as a match binding is today (6.3): it cannot have the name of a variable seen where the `match` is (a parameter, a named result, a `let`, the variable of a loop, an `if let` or a match arm it is in), nor of a global, `def` or `data` block (`'c' is already declared: a match binding cannot reuse the name of a parameter (first declared at 1:15)`); a name bound twice in one pattern is refused the same way. It is a copy: assigning it changes nothing else. It is set at the start of its arm, from its slots (3.2, out); a subject in memory has been loaded into registers first (5.5), so there is one way a binding is set.

### 5.3 Exhaustiveness

A `match` on an enum, used as a value or as a statement, handles every variant: each variant is named by a pattern of some arm, or there is a `_` arm. Otherwise it is one error, at the `match`, listing what is missing in declaration order: `match on Color does not handle Rgb, Hsl and Darker: add an arm for each, or a _ arm`.

**A `_` arm** is an arm that lists `_` among its patterns: `_ =>`, or `Red, _ =>`. It matches every value and binds nothing. It runs for every value that no arm before it matched, **a tag no variant has among them**, wherever it stands, also after arms that handle every variant: `match d { North => 1, East => 2, South => 3, West => 4, _ => 5 }` gives 5 for a `Dir` whose tag is 9, and does not trap (5.4). Arms after the first `_` arm are checked as any arm is, and never tried. Arms are not checked against each other otherwise, as today (5.4): an arm after every variant is handled is never tried for a tag a variant has, and a variant named in two arms runs the first; neither is an error. A `match` on any other type keeps today's rules (no coverage check; no arm matching traps), and there too an arm that lists `_` is a `_` arm (today's compiler already compiles `1, _ =>` as `_`, the soundness critique's probe `q5.ents`, not kept here).

### 5.4 How it compiles

The subject is evaluated once, before the first test. A read of a variable, a global, or a field of one held by value is read where it is; any other value goes into scratch locals, its tag and each slot (one `local.set` each, last register first, off the stack). A subject in memory is such a value: it is loaded (4.2) and then goes into scratch locals (5.5).

Then, as today (5.4 of the reference), the arms are nested `if`s, the first arm outermost: an arm's test is `(i32.eq tag (i32.const k))` for its pattern's variant `k`, or-ed (`i32.or`, left to right) for several patterns; its `then` starts with the `local.set` of each of its bindings and then is its body. The first `_` arm is the `else` of the arm before it (the whole match, if it is the first arm), and the arms after it are not compiled; with no `_` arm, the innermost `else` is `(unreachable)`. **Every variant an arm names is tested, the last one too**: a tag no variant has (one a host gave, or bytes written as bytes, 2.6) traps there, and does not run an arm, unless a `_` arm takes it (5.3). The match has the result type of its value, as any `if` does.

```ents
export func red-part(c: Color) -> u8 => match c {
  Red => 255
  Rgb(r, _, _) => r
  Grey(b) => b
  _ => 0
}
```

```wat
(func $red-part (param $c_tag i32) (param $c_0 i32) (param $c_1 i32) (param $c_2 i32) (result i32)
  (local $r i32)
  (local $b i32)
  (if (result i32) (i32.eq (local.get $c_tag) (i32.const 0))
    (then (i32.const 255))
    (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 3))
      (then (local.set $r (local.get $c_0)) (local.get $r))
      (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 5))
        (then (local.set $b (local.get $c_0)) (local.get $b))
        (else (i32.const 0)))))))
)
```

Out of an `i64` slot, and with a subject that is a call:

```ents
func pick() -> Json => Number(2.5)

export func as-number(j: Json) -> f64 => match j {
  Number(x) => x
  Boolean(b) => if b { 1.0 } else { 0.0 }
  _ => 0.0
}

export func picked() -> f64 => match pick() {
  Number(x) => x
  _ => 0.0
}
```

```wat
(func $as-number (param $j_tag i32) (param $j_0 i64) (param $j_1 i32) (result f64)
  (local $x f64)
  (local $b i32)
  (if (result f64) (i32.eq (local.get $j_tag) (i32.const 2))
    (then (local.set $x (f64.reinterpret_i64 (local.get $j_0))) (local.get $x))
    (else (if (result f64) (i32.eq (local.get $j_tag) (i32.const 1))
      (then (local.set $b (i32.wrap_i64 (local.get $j_0))) (if (result f64) (local.get $b) (then (f64.const 1)) (else (f64.const 0))))
      (else (f64.const 0)))))
)
(func $picked (result f64)
  (local $__match_tag i32)
  (local $__match_0 i64)
  (local $__match_1 i32)
  (local $x f64)
  (call $pick)
  (local.set $__match_1)
  (local.set $__match_0)
  (local.set $__match_tag)
  (if (result f64) (i32.eq (local.get $__match_tag) (i32.const 2))
    (then (local.set $x (f64.reinterpret_i64 (local.get $__match_0))) (local.get $x))
    (else (f64.const 0)))
)
```

An exhaustive match with no `_`, an arm of several patterns, bindings by name, and a recursion through the pointer `Darker` holds:

```ents
func light(c: Color) -> u8 => match c {
  Red, Blue, Green => 128
  Rgb(r:, g:, b:) => max(r, max(g, b))
  Hsl(l:) => l
  Grey(b) => b
  Darker(c: inner) => light(inner.*) / 2
}
```

Its first test is `(i32.or (i32.or (i32.eq (local.get $c_tag) (i32.const 0)) (i32.eq (local.get $c_tag) (i32.const 1))) (i32.eq (local.get $c_tag) (i32.const 2)))`, its last `else` is `(unreachable)` (after the test for 6), and `light(inner.*)` loads the `Color` at `inner` (4.2). `Darker(c: inner)` binds the field `c` as `inner`: `Darker(c)` would be `'c' is already declared: a match binding cannot reuse the name of a parameter (first declared at 1:12)`.

An enum costs nothing in a match: an enum of unit variants is its tag, and

```ents
enum Dir { North, East, South, West }

export func turn(d: Dir) -> Dir => match d {
  North => East
  East => South
  South => West
  West => North
}
```

```ents same-wasm
export func turn(d: u32) -> u32 => match d {
  0 => 1
  1 => 2
  2 => 3
  3 => 0
}
```

```wat
(func $turn (param $d i32) (result i32)
  (if (result i32) (i32.eq (local.get $d) (i32.const 0))
    (then (i32.const 1))
    (else (if (result i32) (i32.eq (local.get $d) (i32.const 1))
      (then (i32.const 2))
      (else (if (result i32) (i32.eq (local.get $d) (i32.const 2))
        (then (i32.const 3))
        (else (if (result i32) (i32.eq (local.get $d) (i32.const 3))
          (then (i32.const 0))
          (else (unreachable)))))))))
)
```

### 5.5 A subject in memory

**A subject in memory is loaded, and then matched as any value.** `match p.* { ... }`, `match xs[k] { ... }` (an index that needs no check, 4.7), `match q.c { ... }` through a pointer, and the value of an `if let` or `elif let` that is in memory, are loads of 4.2: the whole value is read (the tag, then the fields of its variant, by the nested `if`s), its registers go into scratch locals, last first, as any subject that is not a variable's read does (5.4), and the arms test the tag in the scratch local. This holds whatever the arms are, also where the first arm is `_` (the subject is still evaluated once, as today's compiler evaluates and keeps a subject that only `_` takes, probes/probes2/wild.ents). So there is one way a match reads its subject and one way a binding is set (5.2). A subject that is a pointer itself is no enum: `match p { ... }` with `p: *Color` is `cannot match *Color against the variant pattern Grey: match what it points to, p.*`.

```ents
export func level(p: *Color) -> u8 => match p.* {
  Grey(b) => b
  _ => 0
}
```

```wat
(func $level (param $p i32) (result i32)
  (local $__tag i32)
  (local $__match_tag i32)
  (local $__match_0 i32)
  (local $__match_1 i32)
  (local $__match_2 i32)
  (local $b i32)
  (local.tee $__tag (i32.load8_u (local.get $p)))
  (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 3))
    (then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))
    (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 4))
      (then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))
      (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 5))
        (then (i32.load8_u offset=1 (local.get $p)) (i32.const 0) (i32.const 0))
        (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 6))
          (then (i32.load offset=1 (local.get $p)) (i32.const 0) (i32.const 0))
          (else (i32.const 0) (i32.const 0) (i32.const 0)))))))))
  (local.set $__match_2)
  (local.set $__match_1)
  (local.set $__match_0)
  (local.set $__match_tag)
  (if (result i32) (i32.eq (local.get $__match_tag) (i32.const 5))
    (then (local.set $b (local.get $__match_0)) (local.get $b))
    (else (i32.const 0)))
)
```

**What it costs, said in the reference.** The tag is tested twice, once by the load's `if`s and once by the arms, and every field of the variant held is read, bound or not. That is the price of every read of an enum in memory as a value, `let c = p.*` and `for c in xs` (4.2) as much as `match p.*`; a match on an element costs no less than a load of it. A codegen test pins `level` instruction for instruction, and a spec example asserts that `match p.*`, `match xs[k]` and `match q.c` give what the same match gives on the value first loaded into a variable. (No `same-wasm` twin with `let c = p.*` is claimed: the two compile to the same instructions, but the order in which scratch locals and the variable's locals are declared is the compiler's choice, not part of the design, and it changes the bytes.)

Matching in place, reading the tag and then only the bound fields, is left for later (8; 11, D12): it would be a second definition of "an enum in memory" and a second way to set a binding, for a saving that the common walks (`for c in xs`, a slice element that needs `if let`) would not get.

### 5.6 As a value, and returning

A `match` on an enum is an expression as any `match` is (5.4 of the reference): used as a value, each arm needs one unless it always exits, and the arms widen to one type. Since every variant is handled, **a `match` on an enum whose every arm returns counts as returning** (3.4), with or without a `_` arm, as a `match` with a `_` arm does today.

```ents
func code(d: Dir) -> u32 {
  match d {
    North => { return 1 }
    East => { return 2 }
    South, West => { return 3 }
  }
}
```

### 5.7 if let and elif let

`if let P = value { ... }` and `elif let P = value { ... }` take, besides today's name, a variant pattern of 5.1 other than `_`: `Red`, `Rgb`, `Rgb(r, g, b)`, `Rgb(r, _, _)`, `Hsl(l:)`. The value must be an enum, and the pattern's variant one of its variants. The branch runs where the value is that variant, with the names bound to its fields; otherwise the `elif` and `else` branches go on as for any `if let` (6.4). What holds for an `if let` binding today holds for these: seen in its branch only, as is a `let` in it; cannot take the name of a variable seen there, nor of a global, `def` or `data` block (`'b' is already declared: an if let binding cannot reuse the name of a parameter (first declared at ...)`); hides a function of its name in its branch; free again after the branch. With an `else`, it gives a value as any `if` does. It narrows nothing.

- The value is evaluated once, when its branch is tried, as 5.4's subject is: read where it is if it is a variable, into scratch locals, last register first, if it is any other value; a value in memory is loaded whole first (4.2, 5.5).
- A value that needs a bounds check is not resolved by a variant pattern: one `if let` tests one thing. With `xs: []Color` and an unchecked `i`, `if let Grey(b) = xs[i]` is today's `runtime index on []Color requires 'if let' or '??'`: write `if let c = xs[i] { if let Grey(b) = c { ... } }`, or `xs[i] ?? Red`.
- A variant pattern on a value that is not an enum is the error of 5.8; a name on an enum value is today's `if let requires an optional expression or bounds-checked index`, with the hint `: Color is an enum, taken apart with a variant pattern, if let Red = c`. Any other pattern (`_`, a literal, a tuple) is `if let takes a name, or a variant pattern of an enum` (which replaces today's `if let only supports simple bindings`).

It compiles to the test of 5.4, `(if (i32.eq tag (i32.const k)) (then bindings branch) (else ...))`, the `elif let` in the `else` of the branch before it:

```ents
export func grey-of(c: Color) -> u8 => if let Grey(b) = c { b } elif let Rgb(g:) = c { g } else { 0 }

export func is-red-at(p: *Color) -> bool => if let Red = p.* { true } else { false }
```

```wat
(func $grey-of (param $c_tag i32) (param $c_0 i32) (param $c_1 i32) (param $c_2 i32) (result i32)
  (local $b i32)
  (local $g i32)
  (if (result i32) (i32.eq (local.get $c_tag) (i32.const 5))
    (then (local.set $b (local.get $c_0)) (local.get $b))
    (else (if (result i32) (i32.eq (local.get $c_tag) (i32.const 3))
      (then (local.set $g (local.get $c_1)) (local.get $g))
      (else (i32.const 0)))))
)
(func $is-red-at (param $p i32) (result i32)
  (local $__tag i32)
  (local $__iflet_tag i32)
  (local $__iflet_0 i32)
  (local $__iflet_1 i32)
  (local $__iflet_2 i32)
  (local.tee $__tag (i32.load8_u (local.get $p)))
  (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 3))
    (then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))
    (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 4))
      (then (i32.load8_u offset=1 (local.get $p)) (i32.load8_u offset=2 (local.get $p)) (i32.load8_u offset=3 (local.get $p)))
      (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 5))
        (then (i32.load8_u offset=1 (local.get $p)) (i32.const 0) (i32.const 0))
        (else (if (result i32 i32 i32) (i32.eq (local.get $__tag) (i32.const 6))
          (then (i32.load offset=1 (local.get $p)) (i32.const 0) (i32.const 0))
          (else (i32.const 0) (i32.const 0) (i32.const 0)))))))))
  (local.set $__iflet_2)
  (local.set $__iflet_1)
  (local.set $__iflet_0)
  (local.set $__iflet_tag)
  (if (result i32) (i32.eq (local.get $__iflet_tag) (i32.const 0)) (then (i32.const 1)) (else (i32.const 0)))
)
```

(`is-red-at` is the whole load of 4.2 and then the test, as `level` is in 5.5. For an enum of unit variants only the load is the tag's: `if let North = q.*` with `q: *Dir` is `(local.set $__iflet_tag (i32.load8_u (local.get $q)))` and then the test.)

### 5.8 What #51 becomes

Today a variant or constructor pattern on a number or a struct is accepted and compiles to `(i32.const 0)`, an arm that never runs (probe p1). With enums:

- **On an enum subject**, a variant pattern is 5.1's.
- **On any other subject**, a variant pattern is an error at its arm: `cannot match u32 against the variant pattern Foo: only an enum has variants` (for `Foo`, `Foo(_)` and `Bar(y)` alike), and the same in an `if let`. Its names are still declared (below), so `Bar(y) => y` reports only this, not `unknown identifier 'y'` as well, which today's compiler gives (probes/probes2/bind.ents).
- **A constructor pattern that names a struct type, on a struct or tuple subject** (`P(0, 0)` on a `P`), is refused as a tuple pattern is: `match cannot compare a struct pattern yet: compare one field at a time`; in an `if let`, `if let P(x, y) = p` is `if let cannot compare a struct pattern yet: take it apart with let (x, y) = p`.
- **A lower-case name as the whole pattern** is refused on every subject (5.1, E31).

**The names of a refused pattern are declared.** A pattern that is refused (E26, E27, E28, E29, E31, and E32 to E37) still declares, in its arm (or its `if let` branch), every name it would bind, at any depth (`b` in `Darker(Grey(b))` too), each as a refused value: it takes a type that fits wherever it is used, as a refused expression does (About This Reference, Examples), so its uses add no error of their own. (Today's `RECOVERY` sentinel, an `i32`, is accepted by some uses only, as the misleading second errors the reference lists show; a use of such a name must be treated as the use of a refused expression, so the implementer checks each kind of use against a test, an arithmetic operand, an argument, a returned value and an assigned one.) So a refused pattern is one error, and its arm's body is checked as usual, its other errors reported. A name that clashes (E38) is that error and is not declared again, as today. Where a pattern is accepted, each name has its field's type (5.2).

```ents
type P = (x: i32, y: i32)

func f(p: P) -> i32 => match p {
  P(0, 0) => 1
  _ => 0
}

func g(x: u32) -> u32 => match x {
  Foo => 1
  Bar(y) => y
  _ => 2
}
```

```errors
match cannot compare a struct pattern yet: compare one field at a time
cannot match u32 against the variant pattern Foo: only an enum has variants
cannot match u32 against the variant pattern Bar: only an enum has variants
```

The issue's example (`test "t" { assert f(P(0, 0)) == 1 }`) is then refused where it was wrong, instead of failing at run time.

## 6. Interactions

### 6.1 Generics

An enum is a type argument as any type is, written or inferred: with `func first-or(comptime T: type, xs: []T, d: T) -> T => xs[0] ?? d`, `first-or(cs, Red)` for `cs: []Color` is the instance for `Color`. Instances compare enum arguments structurally (2.1), so a module's `Color` and another module's equal one share an instance. Inside a generic, what a body does with a value of a type parameter is checked in each instance (8.3), and so are variant patterns: `match x { Red => 1, _ => 0 }` with `x: T` is checked against `T`'s variants in each instance, and in an instance for `u32` it is 5.8's error, told for that instance (`cannot match u32 against the variant pattern Red: only an enum has variants, in pick(T = u32)`). A variant name written in a generic's body is a name of the generic's module, as every module-level name there is (8.8). `T(a, b)` where `T` is an enum is `'Color' is an enum: ...` (1.2). A generic type may hold enums in its fields. Not in this build: a generic enum, and a comptime parameter of an enum type (today's rule: a comptime parameter is a type, an integer or a function, 8.9).

```ents
func first-or(comptime T: type, xs: []T, d: T) -> T => xs[0] ?? d
func pick(comptime T: type, x: T) -> u32 => match x {
  Red => 1
  _ => 0
}

test "an enum is a type argument" {
  let cs: []Color = [Grey(3), Red]
  assert pick(first-or(cs, Blue)) == 0
  assert pick(Red) == 1
}
```

### 6.2 Method calls

An enum has no members, so `c.f(a)` is always the call `f(c, a)` (4.9): `c.light()` is `light(c)`, and `Red.light()` is `light(Red)`.

The receiver is the call's first argument, read as any argument is (1.4). Now that a bare type name is an expression, a type's name can be a receiver: with `func size(comptime T: type) -> u32 => sizeof(T)`, `Point.size()` is `size(Point)`, 8 for a `type Point = (x: i32, y: i32)`, as `u32.size()` is `size(u32)` today (probes/probes2/mc.ents: accepted, 4). This is not a new rule but 4.9's applied to a name that is now an expression; `Color.size()` is 5. Where the first parameter is a value, a type's name there is the error it is as any argument: `Color.light()` with `light(c: Color)` is E17, `'Color' is an enum: a value of it is one of its variants (...)`, and `Point.length()` with `length(p: Point)` is `'Point' is a type; a type can only be passed for a comptime parameter`. A spec example pins all four. (The other way, refusing a type as a receiver, would also refuse `u32.size()`, accepted today; 11, D34.)

### 6.3 Functions that share a name

Functions that share a name (3.4) are told apart by their parameter types, an enum type among them: `show(c: Color)` and `show(d: Dir)` are two functions, and `show(Red)` calls the first, since `Red` is a `Color`. Two enums that are one type (2.1) do not tell functions apart.

### 6.4 The host boundary

An enum is allowed in an exported or imported function's parameters and results, and as an exported or imported global, as its registers (3.1, 3.3): what the host sees of `export func classify(j: Json) -> u32` is `(param i32 i64 i32) (result i32)`. The host passes the tag and the slots, each in the representation of 3.2 (a `Number`'s `f64` as its bits in the `i64`; a `Boolean`'s 0 or 1 extended), and nothing is checked where they come in, as for every other type but a plain host reference (7.2: the host is trusted to pass values of the declared types). A tag no variant has is kept in registers, and traps in a `match` that tests it (5.4) unless a `_` arm takes it (5.3); stored to memory, it keeps only the low 8 or 16 bits the tag's width holds (4.3), and where those are a variant's tag it is then that variant, its fields whatever bytes were there. The reference says this in 6.4's place in 7.2 and in 4.3's in 9.6. That `classify` is the function with those wasm parameters:

```ents
export func classify(j: Json) -> u32 => match j {
  Null => 0
  Number(_) => 1
  _ => 2
}
```

```ents same-wasm
export func classify(tag: u32, a: u64, b: u32) -> u32 => match tag {
  0 => 0
  2 => 1
  _ => 2
}
```

7.2's list of what the host sees gains a line: an enum is an `i32` tag, then its slots. A JavaScript host passes and receives an `i64` slot as a `BigInt`. (A float slot crosses the JavaScript boundary as a `Number`, which may not keep a NaN's payload bits; that is the host's, not the module's, and an `i64` slot that holds a float's bits keeps them.)

Why allowed: the representation is stated exactly, so it is an ABI the host can follow, and refusing enums at the boundary would make every exported function that takes one need a hand-written twin. Checking the tag where it comes in would be the first check of a number at the boundary (a `u8` given 300 is not checked either). Listed for the owner (11, D14).

### 6.5 Source modules

An enum is not imported or exported, as a `type` is not (7.1, 7.2): a module that shares an enum with another declares it again, with the same variants in the same order and the same payloads, and then has the same type (2.1). Its variant names are its own names (1.3), and so are subject to the wall 1.3 states: a module cannot declare two enums that share a variant name, so it can name the type of only one of them. 7.1 says this outright, with the two-library example of 1.3. Since a pattern's names are looked up in the subject's enum, a `match` needs no declaration of the enum in its module: a value that another module's function gives (an import whose written result type is left out, which 7.1 then takes from the export) is taken apart by the names of its own variants. When a module is checked without the modules it imports (the editor's web worker, a reference example that imports), what its imports write is all there is (7.1), and the enums named there are its own declarations.

### 6.6 Tests

An enum is declared at module level only, so a `test` block uses the module's enums (an `enum` in a test is a syntax error, as a `type` is). `assert d == North` works for an enum of unit variants; with payloads a test writes `if let` or `match` (`assert if let Grey(b) = c { b == 7 } else { false }`). The test host gives an imported global of an enum its zero (2.4), as it gives a number 0.

### 6.7 The editor

In `packages/compiler/queries.ts` and `meta.ts`, and through them `packages/lsp` and the CLI's `hover`, `definition`, `references`, `rename`, `symbols` and `meta`:

| At | hover | definition | references and rename |
|---|---|---|---|
| an enum's name (declaration or a type that names it) | `type Color: enum { Red, Blue, Green, Rgb(r: u8, g: u8, b: u8), Hsl(h: u8, s: u8, l: u8), Grey(b: u8), Darker(c: *Color) }` | its declaration's name | its declaration and every type that names it, as for a `type` today (probe r1: a struct type renames at 4 places, its constructor among them) |
| a variant's name: its declaration, a value, a constructor, a pattern of a `match`, `if let` or `elif let` | `variant Rgb: (r: u8, g: u8, b: u8) -> Color = 3`; `variant Red: Color = 0` (the payload as the constructor's parameters, the tag as the value) | the variant in this module's declaration; none where the module declares no such variant (a pattern on another module's enum, as another module's struct field is not followed) | its declaration and every place the module names it, generic bodies included (once per place, as recordReference does for instances) |
| a binding of a variant pattern | `local r: u8` | where it is bound | its uses in the arm or branch |
| a payload field's name (its declaration, a named argument, a part by name) | `field l: u8` | its declaration | as a struct's field (renameField): a shorthand `Hsl(l:)` is written out where only one side is renamed, `Hsl(light: l)` |

A rename to a name that is not a type identifier is refused as for a type (`refusedName`). A rename that makes two names clash is the checker's error after it, as for any clash. `symbols` (the outline) lists an enum with its variants as members (packages/lsp/src/outline.ts already does). Completion offers variant names where it offers the module's names, with the kind `EnumMember` (`MetaSymbol` gets the kind `variant`). No warning is given for an enum or a variant that nothing uses, as none is for a type (3).

## 7. Errors and messages

The pass is the checker's (About This Reference, Examples): 1 is generic types, which E1 now opens (the reference's pass list gains it: "1. the module's capitalised names, one declared twice (1.3); then generic types: ..."), 2 is type declarations, 3 other declarations, 6 bodies, 7 instances. Each message is said once, at the place given; where a value is refused, it takes a type that fits where it is used, so its uses add nothing.

| # | Mistake | Message | Where | Pass |
|---|---|---|---|---|
| E1 | a name of the capitalised namespace declared twice, whatever the kinds of the two (a `type`, a host type, an enum, a variant, a generic type, an imported generic type), two `type`s included | `'Red' is already declared (first declared at L:C)`, replacing `... a generic type's name is unique in its module` | the one declared second in source order | 1, first |
| E2 | an empty enum | `enum 'Never' has no variants` | the declaration | 2 |
| E3 | an unknown payload type | `unknown type 'Nope'` | the type | 2 |
| E4 | a payload field name twice | `Rgb: field 'r' is declared twice` | the second field | 2 |
| E5 | an enum held in itself | `type 'List' contains itself: a type can only refer to itself through a pointer or a slice` | the declaration | 2 |
| E6 | a host reference in a payload | `an enum payload cannot hold a host reference yet: Canvas, in Pen` | the field | 2 |
| E7 | a function in a payload | `an enum payload cannot hold a function yet: (u32) -> u32, in Call` | the field | 2 |
| E8 | too many parts | `type 'Big' is too large: written out in full it has more than 65536 parts` | the declaration | 2 |
| E9 | a type parameter with a variant's name | `type parameter 'Red' has the name of a variant declared in this module` | the parameter | 1/3 |
| E10 | a variant's name as a type | `'Red' is a variant of Color, not a type: write Color` | the type | where the type is |
| E11 | `?Color` | `cannot make Color optional: only a pointer, a slice or a host reference has a none` | the type | where the type is |
| E12 | a null-terminated array whose element holds an enum by value at any depth | `a null-terminated array of an enum is not supported yet: Color`; `...: Cell holds E` | the type | where the type is |
| E13 | `def` of a variant | `def value must be a number or a bool: Red is a value of the enum Color; use a global` | the def | 3 |
| E14 | a unit variant with parentheses | `Red is a unit variant: write Red, without parentheses` | the call | 6 |
| E15 | a payload variant without arguments | `Rgb carries a payload: write Rgb(r, g, b)` | the name | 6 |
| E16 | constructor arguments | 2.8's: `Rgb expects 3 fields, got 1: no value for g and b`, `field 'x' not found in Rgb, whose fields are r, g and b`, `Rgb: field 'r' is given twice`, `field r: cannot assign i32 to u8` | as for a struct | 6 |
| E17 | the enum's name as a value or called | `'Color' is an enum: a value of it is one of its variants (Red, Blue, Green, Rgb, Hsl, Grey or Darker)` | the name | 6 |
| E18 | an unknown capitalised name in an expression | `unknown identifier 'Purple'` (today's; without the second `cannot call non-function type: i32` it gives today, probe e1) | the name | 6 |
| E19 | `==` on an enum with a payload | `'==' cannot be applied to Color and Color: an enum with a payload is compared with match or if let` | the operator's expression | 6 |
| E20 | any operator but `==` and `!=`, any builtin, an index, a loop count, a condition, a template element (2.7) | today's, as for a struct: `'<' cannot be applied to Dir and Dir`, `'+' cannot be applied to Dir and int(1)`, `'-' needs a number, not Dir`, `operand of '!' must be bool, not Dir`, `'~' needs an integer, not Dir`, `'+=' cannot be applied to Dir and int(1)`, `min requires a numeric type, got Dir`, `an index must be an integer of at most 32 bits, not Dir`, `cannot iterate over Dir: use a count, a slice, or a pointer to a fixed-size array`, `condition must be bool, not Dir`, `cannot assign Dir to u8` | the operator's expression, the argument, the index, the count, the condition | 6 |
| E21 | a cast from an enum | `cannot cast Color to u32: an enum is no number; match on it` | the cast | 6 |
| E22 | a cast to an enum | `cannot cast int(3) to Dir: an enum value is made by naming its variant` | the cast | 6 |
| E23 | a member of an enum | `no field 'r' on type Color: take a variant apart with match or if let` | the member | 6 |
| E24 | `let` taking an enum apart | `cannot destructure non-tuple type: Color` (today's) | the let | 6 |
| E25 | a match that misses variants | `match on Color does not handle Rgb, Hsl and Darker: add an arm for each, or a _ arm` | the `match` | 6 |
| E26 | a pattern naming no variant of the subject's enum | `Color has no variant 'North': its variants are Red, Blue, Green, Rgb, Hsl, Grey and Darker` | the arm | 6 |
| E27 | a variant pattern on a subject that is not an enum (#51) | `cannot match u32 against the variant pattern Foo: only an enum has variants` | the arm | 6 |
| E28 | a struct constructor pattern (#51) | `match cannot compare a struct pattern yet: compare one field at a time`; in an `if let`, `if let cannot compare a struct pattern yet: take it apart with let (x, y) = p` | the arm / the `if` | 6 |
| E29 | a pointer subject | `cannot match *Color against the variant pattern Grey: match what it points to, p.*` | the arm | 6 |
| E30 | a literal or tuple pattern on an enum | `cannot match Color against int(0)`, `match cannot compare a tuple pattern yet: compare one field at a time` (today's) | the arm | 6 |
| E31 | a lower-case name as the whole pattern, on any subject (after E38's clash check, which is said instead where the name clashes) | `a name as the whole pattern is not implemented: write _ and use the subject` | the arm | 6 |
| E32 | a part that is not a name or `_` | `a part of a variant pattern is a name or _: compare the value in the arm` | the arm | 6 |
| E33 | parts by position and by name | `a variant pattern takes its parts all by position or all by name` | the arm | 6 |
| E34 | the wrong number of parts | `Rgb has 3 fields, but the pattern has 2: give each a name or _` | the arm | 6 |
| E35 | parts on a unit variant | `Red is a unit variant: its pattern is Red, without parentheses` | the arm | 6 |
| E36 | an unknown or repeated field by name | `field 'x' not found in Rgb, whose fields are r, g and b`; `field 'level' not found in Grey, whose fields have no names: give the parts by position`; `Rgb: field 'r' is given twice` | the arm | 6 |
| E37 | an arm of several patterns that binds | `an arm of several patterns binds no names: give Rgb(r, g, b) an arm of its own` | the arm | 6 |
| E38 | a binding with a name already seen | today's: `'c' is already declared: a match binding cannot reuse the name of a parameter (first declared at L:C)`, and `... an if let binding cannot reuse ...` | the arm / the `if` | 6 |
| E39 | `if let x = c` on an enum | `if let requires an optional expression or bounds-checked index: Color is an enum, taken apart with a variant pattern, if let Red = c` | the `if` | 6 |
| E40 | any other `if let` pattern | `if let takes a name, or a variant pattern of an enum` (replaces `if let only supports simple bindings`) | the `if` | 6 |

| E41 | a variant alone where a literal is required (4.5) | today's, as for a struct's constructor: `data value must be a literal (array, string, tuple, or scalar)`, `mut goes before a literal (an array, a string or a tuple), not before Red`, `& requires a literal, a value in memory, or an element of an array, slice or many-pointer` | the data / the `mut` / the `&` | 3 (data), parse (`mut`), 6 (`&`) |
| E42 | a type's name as a value receiver (6.2) | `'Point' is a type; a type can only be passed for a comptime parameter`; for an enum's name, E17 | the receiver | 6 |
| E43 | a function, a match subject or an `if let` value over the register limits (2.8) | today's: `function 'size' needs more than 50000 registers, the most a wasm function has (here ...)` | where it goes over | 3 / 6 |

E39's hint uses the name of the value where it is a plain name (`c`), else `...`. E25 and E26 are said in an instance with its label, as 6.1 shows. A refused pattern (E26 to E37) declares its names as refused values (5.8), so its arm adds no error for them.

## 8. Room for later

Nothing in this build is in the way of:

- **Generic enums and `Option(T)`.** The resolved enum type holds its payloads as field lists, as a struct does, so a generic type's body can be an enum as it is a struct: either `enum Option(comptime T: type) { None, Some(T) }`, or an enum type expression, `func Option(comptime T: type) -> type => enum { None, Some(T) }`, applied by today's generic-type machinery (8.5, its cache by arguments). Each application is a resolved enum with its own slots and layout (3.1, 4.1 are computed per resolved type). The variants of a generic enum are names of its module as any variant's are, and stand for every application; a pattern finds its payload's type from the subject (5.1), so `Some(x)` on an `Option(u32)` binds a `u32` with nothing new. What is new then is a constructor's type: `Some(5)` needs `T` inferred from its arguments or from the type it is given (the second is 8.9's "inference from the type the call's result is given", not implemented), and `None` alone needs the second. Whether `Option(*T)` is `?*T` (one `i32`, 0 for none, not an enum) is the owner's to decide then.
- **Imported generic enums.** A generic type can be imported from a source module today (`import "./lib" "Vec" func Vec(comptime T: type) -> type`, checker.ts `importTypeFunc`), unlike a plain type. If `Option(T)` becomes a generic type whose body is an enum, an importer that gets `Option` must also get `None` and `Some`, or it could take an `Option(u32)` apart (patterns use the subject's enum, 5.1) but never build one. The rule then: importing a generic enum brings its variant names into the importer's namespace of capitalised names, as if declared at the import, and they clash by E1 as any other name there (so a module that imports `Option` cannot also declare a `None` of its own). The other way, an importer restating the generic enum, would make the same type by structural identity (2.1, 8.4), but a generic type is declared once in its module (E1) and imports by name today, so the import is the plan. Nothing in this build is in the way: E1 already covers imported generic types, and variant names are looked up as module names.
- **`let ... else`.** `let Some(x) = opt else { return 0 }`: today a `let` takes a binding pattern, and a capitalised name after `let` is a syntax error, so the form is free. It is 5.7's test, with the bindings declared in the enclosing scope and the `else` block required to exit.
- **Nested patterns, literals in parts, guards** (`Darker(Grey(b))`, `Grey(0)`, `Rgb(r, g, b) if r == g`): refused or not parsed today, so free. Exhaustiveness then has to look into payloads.
- **Qualified variant names**, `Color.Red`: a syntax error today, so free; they would let two enums of a module share a variant name, and so take down the wall of 1.3. Their rule then: a bare variant name in an expression is the module's only where one enum of the module has it, and `Color.Red` names it in any case; a pattern needs neither, since it looks in the subject's enum.
- **Matching in place** (5.5): a match on an enum in memory that reads the tag and then only the bound fields of the arm taken, a second definition of "an enum in memory" and a second way to set a binding, stated as a rule of its own if adopted.
- **`*[!]E` of a unit-only enum** (4.6): it has no padding, so it would be sound, ending at its first variant.
- **Host references and functions in payloads**: needs a rule for a slot that holds a reference (its own `externref` slot, counted by position among the references, say) and for zero; refused today.
- **`as` from a unit-only enum to its tag**, `==` on payload enums, a `match` compiled to `br_table` (it would be stated as a rule if adopted: today's rule is nested `if`s), a part limit that lets the `u32` tag arise.

## 9. The reference, and the test plan

### 9.1 docs/encantis.md

- **Implementation Status**: remove the enum row. The row for `match` patterns says that variant patterns are implemented on enums; that on any other subject a variant pattern is now an error (#51) and a struct constructor pattern refused like a tuple pattern; and that a lower-case name as a whole pattern is refused on every subject (it bound nothing and never matched before). The 2.11 known bug of two `type`s of one name goes (it is now E1), as does generic types' own message (docs 9229, spec/generics.md 2063, generics.test.ts 3029 and 3034, loader.test.ts 602 move to `'Vec' is already declared (first declared at L:C)`). 7.2's known bug of export part names gains the enum case (`c_tag`). The row for constructor patterns in `if let` and `let` says that `if let` takes variant patterns, and that `let Point(x, y) = p` is still a syntax error.
- **2.9** becomes implemented: drop the Not implemented notes, the paragraph on what the compiler does today and its `unknown type 'Color'` example. State, each with a spec example: the declaration and tags (1.1); values and constructors (1.2); the names (1.3); identity (2.1); where an enum may appear (2.2); the checks (2.3); zero (2.4); sizeof (2.5); conversions and casts (2.6); equality (2.7); limits (2.8). Under **Enum Representations**: the slot rule (3.1, with its table, the reference's Json and Color tables kept and checked against it), in and out of a slot (3.2), names and globals (3.3), building (3.4); the memory layout (4.1, the reference's byte diagrams kept), loads (4.2), stores (4.3), pointers, arrays and fields (4.4), data (4.5), null-terminated and length-prefixed arrays (4.6). The design's `Color`, `Json`, `Tree` and `List` examples become working code.
- **About This Reference**, the pass list: pass 1 opens with E1. **1.3** type identifiers also name variants; **3** (Names): the namespace of capitalised names, one check for them all, and the wall it makes with restated enums (1.3 here); **3.3** Zero at the start: an enum's zero; **2.10** What a cast refuses: an enum; **2.11**: a name for an enum is that enum, and its variants are named as they are; **2.12**: an enum's parts; **2.13**: a host reference is in no enum payload yet; **4.1 to 4.4**: no operator but `==` and `!=` takes an enum, and those only on unit-only enums (2.7 here); **4.6**: pointers to enums cast as any pointer; **4.8** Filling and Copying: a fill of elements that hold an enum is never one `memory.fill` (4.4 here); **4.9**: an enum has no members, and a type's name as a receiver (6.2 here); **3.3** (`def`): a def is a number or a bool, E13.
- **5.4 Match Expressions**: the pattern table gains the variant rows; "the compiler does not check that the arms cover every value" gets its exception (an enum, 5.3); the lowering paragraph gains the tag test, the bindings, the `_` arm (5.3) and the load of a subject in memory (5.5); the returning rule gains 5.6; an arm that lists `_` is a `_` arm, for every subject.
- **6** intro and **6.1**: the match-pattern table's statuses (variant patterns implemented on enums; struct constructor patterns refused); **6.3 Pattern Matching on Enums**: implemented, the `describe` example working (it is `ents FuncDecl` today, and misses `Hsl`, which 5.3 now refuses: it gains an `Hsl(h, s, l)` arm, and the module the `Color` declaration); **6.4**: variant patterns in `if let` and `elif let`, the design example (`ents Expr` today) becoming a whole module; the new `if let` message (E40) in the spec examples that pin the old one (two blocks in 6.4).
- **7.1** Source modules: an enum is declared again, as a struct is, and the wall that makes, with the two-library example; **7.2** What the host sees: the enum line, the export names of an enum global (and their clash in the known-bug sentence), and that a tag no variant has is truncated to its width once stored; **8.4** Identity: enums compare structurally; **9.1** table: `let c: Color`; **9.3**: the enum row; **9.6**: the enum row and a paragraph on loads and stores, of an enum and of an aggregate that holds one (4.2 to 4.4 here), the tag stored in its width; **10.4**: `sizeof` of an enum.

docs/grammar.md: `PrimaryExpr` gains `typeIdent -- variant`, `typeOnlyStart` loses `bareTypeIdent` and the `Arg` comment says why; nothing else (the enum and pattern rules are there). spec/syntax.md: the enum section's three `Expected "("` blocks become AST blocks. packages/compiler/parser.test.ts: its enum declaration tests stay; add bare variants in every expression position.

### 9.2 Spec examples (the conformance suite)

One example or more for each rule, in the reference where the rule is stated, and in a new `spec/enums.md` (run by `bun test spec` as the other spec files are) for those too long for the reference:

1. Declarations: unit, by position, with names, commas left out; tags seen through `match` (`match c { Red => 0, Blue => 1, ... }` equals the table).
2. E1 in each pairing: two enums' variant, a variant and a `type`, an enum and a `type`, an enum and a generic type, a variant and its own enum, two `type`s (the first stands: a use of the second's field is an error), a `type` and a generic type, an imported generic type and a local one; a type parameter (E9).
3. E2 to E7 in one `errors` block, in pass order. (E8 and its limit, a generated enum of 65536 unit variants refused and 65535 accepted, are checker tests, 9.3: written out they would be two blocks of about half a megabyte each in the conformance suite. The rule itself is stated in the reference with the 17-part count of `Color`.)
4. Values: positional, named, mixed and shorthand constructors; evaluation order as written (the `tick` example of 2.8 with a variant); E14 to E18.
5. Identity: an alias (`type Hue = Color`); two source modules (checked, not compiled, by the suite); the two-module mismatch message.
6. Zero: a `let` at function entry, and in a loop keeping the last pass's value (2.4); a named result, a `global`, `data cells = mut [Red; 8]` read back as bytes (all zero), `let s: Shape` holding `Dot((0.0, 0.0))` at entry; the store of `Red` over `Rgb(1, 2, 3)` leaving bytes 1 to 3 (2.4).
7. `sizeof` of `Dir`, `Color`, `Json`, `Shape`, `Paint`, `Big`, and of a 257-variant enum of unit variants (2: a `u16` tag), with the two bytes of its tag 256 read back, in spec/enums.md.
8. Equality on `Dir`; E19; E20 in one `errors` block, one line per row of 2.7's table (`d + 1`, `d < e`, `-d`, `!d`, `~d`, `d += 1`, `min(d, d)`, `xs[d]`, `for i in d`, `if d`, a template); casts E21, E22, and pointer casts accepted (`tag-of`, `at` of 2.6, reading a tag through `p as *u8`); E23, E24.
9. Registers: `same-wasm` for `grey` (3.4), `turn` (5.4), `classify` (6.4) and the constant registers of `export global g: M = A(-1)` (3.3); a round trip of every slot kind (`Num`, `Big`, `Shape`, `Paint`) through a parameter, a result, a global and a struct field; a NaN with a payload (made through memory, `(p as *f32).*` of a `u32` written there) that comes back with its bits, through registers and memory.
10. Memory: the bytes of `palette` and `doc` read back through `as [*]u8` (as 9.6's `mixed` example does); a store that leaves padding as it was (fill with 0xff, store `Red`, read bytes 1 to 4: still 0xff); a `u16` tag's two bytes; load after store gives the value; `*[N]Color` with a ranged index, `[]Color` with `if let` and `??`, `for c in xs`, `&xs[i]`; a `Pixel` struct field in memory, and a whole `Pixel` loaded, stored from a variable, from a constructor and from a call (4.4), `type Board = (cells: [4]Color, turn: u8)` stored and loaded whole; run-time parts of a literal; a range fill `xs[0..1] = Red` over `0xff` bytes leaving bytes 1 to 4 (4.4), `xs[..] = c` and `xs[..] = Grey(k)` read back; `data spot = mut [Red]` (4.5) and E41; `*[?]Color` laid out (`data xs: *[?]Dir = [North, East]` accepted).
11. Match: every pattern form of 5.1; E25 to E37 in `errors` blocks, each with an arm body that uses the refused pattern's names (no second error, 5.8); `Red, _ =>` as a `_` arm (exhaustive, no E25); arms after `_` never tried; a variant in two arms runs the first; returning (5.6); as a value with arms widening; E31 on a `u32` and on an enum subject, and E38 instead where the name clashes.
12. A subject in memory: a `match` on `p.*`, `xs[k]` and `q.c` gives what a match on the value first loaded into a variable gives (the test asserts both); the `Blob` example of 2.8, `reset` accepted and `size` refused (E43).
13. `if let` and `elif let`: each pattern form, the binding rules (E38), E39, E40, the evaluation of an `elif let`'s value only when it is tried (the `bump` example of 6.4 with an enum).
14. #51: the issue's two functions (5.8), and `if let` of a struct pattern.
15. Generics (6.1), method calls (6.2: `Red.light()`, `Point.size()` and `Color.size()` accepted, `Color.light()` E17, `Point.length()` E42), functions that share a name (6.3), a test (6.6).
16. E10 to E13, E12 with `*[!]Cell` whose `Cell` holds an enum.

A trap cannot be asserted by a spec example; the trap on a tag no variant has (5.4) is pinned by a unit test, and so are the `_` arm taking such a tag (5.3: `match d { North => 1, ..., West => 4, _ => 5 }` gives 5 for a tag of 9) and the store of a host's tag 259 for a `Color` (4.3: byte 0 becomes 3, bytes 1 to 3 keep what they held).

### 9.3 Unit tests, golden, and differential probes

- **types.test.ts**: the slot rule (every row of 3.1's table) and the layout (every table of 4.1), from a new pair of helpers that are the only place these rules are computed (`enumSlots`, `enumLayout`); `typeEquals`, `canonicalKey`, `typeParts` and `typeRegisters` on enums, recursive ones included.
- **parser.test.ts / encantis-actions.test.ts**: a bare variant as a primary expression in every position (argument, tuple, array, arm value, `return`, a line that starts with `(` after it), and that `f(Point, x)` still reads `Point` as a type argument; `Point.size()` parses as a method call on `Point`.
- **checker.test.ts**: E1 to E43, each with its offset; E8 with a generated enum of 65536 unit variants (refused) and of 65535 (accepted), built by the test; `typeOfArg` and a variant (1.4): on the failing calls `show(Solid(Red), 1)` and `show((Red, Blue), 1)` the references to `Solid`, `Red` and `Blue` are recorded and the messages print them as values; `id(Red, 1)` for a `comptime T: type` is `must be a type`; the names of a refused pattern (5.8) add no error in their arm, for each kind of use.
- **codegen.test.ts**: the WAT of every example of sections 2 to 5 (the functions above, instruction for instruction), the trap on a bad tag (a tag of 9 written through `p as *mut u8`, then a `match`), the `_` arm taking it instead where there is one, the store of a host's tag 259 (4.3), the multi-value `if`s validating, the Pixel functions and the fills of 4.4, `solid` and `dot` of 3.4, `level` and `is-red-at` of 5.5 and 5.7; and, through a JavaScript host, that the exported global `g_0` of `export global g: M = A(-1)` and slot 0 of `h(-1)` for `export func h(x: i32) -> M => A(x)` are both `4294967295n` (3.3).
- **data-pack.test.ts**: the bytes of 4.5, with run-time parts.
- **queries.test.ts, meta.test.ts, packages/lsp tests**: the table of 6.7, each cell; rename of an enum, a variant (with uses in a generic body) and a payload field (with a shorthand).
- **golden**: no example's bytes change (`bun test golden`). Add one example program that uses enums (examples/ has none: say a tokenizer whose tokens are an enum, or the shapes of 0) and pin it with `UPDATE_GOLDEN=1 bun test golden --timeout 300000` for that file alone.
- **Differential probes** (for the reviewers): (a) a generator of random enum declarations (payload fields drawn from `u8 i8 u16 i32 u32 i64 u64 f32 f64 bool u128 *u8 []u8 Point [2]u16` and a nested enum) and of a value of each variant, compiled into a module whose test builds each value and checks every field with a `match` after a round trip through a parameter, a result, a global, a store and a load, a store and load of a struct that holds it, and a match on it in memory; (b) a JavaScript model of 3.1 and 4.1 written from this document alone, compared with the compiled module's export signatures (`WebAssembly.Module.exports` and the function types) and with the bytes a store leaves in memory; (c) a host-side test that calls exported functions with tags and slots built by that model; (d) mutants: for each rule (a slot type, a tag width, an offset, a padding byte, the last test of a match, a fill done as `memory.fill`, a constant register written signed), a change to the compiler that some spec example or unit test must catch.

## 10. Where it goes in the compiler

- **encantis-grammar.ohm** (and the bundle), **encantis-actions.ts**: 1.4 (the `variant` primary, `typeOnlyStart`, the spans).
- **ast.ts**: the spans of 1.4.
- **types.ts**: the `enum` kind (`variants: { name, fields: ResolvedField[] | null, at? }[]`); `enumSlots` (3.1) and `enumLayout` (4.1: tag bytes, size, each variant's field offsets); and the enum case of `typeEquals`, `typeAssignResult`, `typeToString`, `canonicalKey`, `byteSize`, `memoryParts` (null: an enum's parts depend on its variant, so the struct paths never take it), a helper `variantMemoryParts(enum, k)` (the `memoryParts` of the struct `(tag: uN, fields...)` of variant `k`, used by 4.2's branches, 4.3's first form and 4.4's literal stores), a test `holdsEnum(type)` (an enum by value at any depth, for 4.4's aggregate paths, 4.6 and fills), `typeParts`/`partsOf` (2.8), `typeRegisters`, `hostRegisters`, `heldIn`.
- **checker.ts**: enum names with the type names in `preRegisterTypes`, and there the one namespace check of 1.3 (E1) over types, enums, variants and generic types, declared and imported, which replaces the generic-type checks at checker.ts 1704, 1979 and 8885 and makes the type pass keep the first of two `type`s; the declaration collected in the type pass with 2.3's checks; the binding-pattern refusal (E31) for every subject, after the clash check; the names of refused patterns declared as refused values (5.8); the `def` message (E13); the null-terminated array check (E12, `holdsEnum`); a `variant` symbol kind (`type`, the named enum; `index`, its tag); `resolveType`, `resolveForwardRefsOnce`, `containsByValue`, `concretize`, `isConcreteType` for the new kind; values (`inferIdent`, the constructor branch of `inferCallInner` through `checkFieldArgs` with the payload as a tuple, `typeOfArg` and `typeApplied` for 1.4: the `isVariant` callback, and the callee and tuple cases); `==`, casts, members, `let` destructuring; constant initializers of globals and data (`isConstantInitializer`, `checkDataLiteralParts`); `checkMatchSubject` and `inferMatch` (5.1 to 5.3, bindings typed by their fields), `ifLetArm` (5.7), the returning analysis (5.6); register counting (`checkSize`) for enum values and bindings by 2.8's list (a variant written into memory counts its fields only; a subject in memory is loaded, so it counts whole); definitions and references for enums, variants and payload fields (`recordDefinition`, `recordReference`, `usedField`).
- **codegen.ts**: `typeToWasm`, `flattenType` (3.3), zeros; variant values (3.4); `matchToWat` and `ifLetArmToWat` (5.4, 5.5, 5.7: a subject in memory goes through `loadFromMemory` like any other value; the first `_` arm, or an arm listing `_`, is the `else`); `loadFromMemory` and `storeToMemory` (4.2, 4.3, and 4.4's aggregate rules: `aggregateParts` must not throw for an aggregate that holds an enum, which takes 4.4's part-by-part paths); the range fill (`bulk` fill in codegen: never `memory.fill` where `holdsEnum` of the element, 4.4); variant payloads by 3.4's two forms; global initializers (`constantToWat`, with the exact bits of 3.3: float bits, and an `i32` in an `i64` slot zero-extended); `==` on unit enums; the binding locals (`collectLocals`, `ifLetLocals`).
- **data-pack.ts**: `buildElementBytes` for a variant (4.5); `structFieldValues` must not take a variant's constructor for a struct (it takes any capitalised callee today); run-time parts (`runtimeStores`, `isRuntimeExpr` in codegen).
- **instances.ts, queries.ts, meta.ts**, **packages/lsp** (`complete.ts`'s kinds): 6.7.
- **formatter.ts**: nothing (it works on text), a test that an enum declaration and patterns keep their form.
- **codegen.ts `usesMemory`**: an enum value is no pointer: a module whose only use of memory would be an enum's payload type (`Darker(c: *Color)` declared, never loaded) declares no memory, or the `same-wasm` twins of 3.4 and 5.4 would differ by a `(memory 1)`.

A suggested order: the two helpers of types.ts with their tests; the grammar; declarations and values in the checker; registers in codegen; memory and data; match and `if let` with exhaustiveness and #51; the editor; the reference and the spec examples; golden, `bun run ci` (under the shared CI lock) and the probes.

## 11. Decisions for the owner

Each is decided above as the simplest sound rule; each could go another way.

- **D1 Variant names** are bare and unique among a module's capitalised names, so two enums of a module cannot share one (1.3). With D2 and D25 (a module restates the enums it uses) this is a wall: a module cannot declare two enums that share a variant name (two libraries' `None`), so it can name the type of only one of them, and a restated `Option` later takes `None` and `Some` from every enum of that module. Other way: also allow `Color.Red` in this build, and let variant names repeat across enums, a bare name then being the module's only where one enum has it (8).
- **D2 Identity** is structural: variants, their names, order and payloads; the enum's name is not part of it (2.1). It is what lets a restated enum be the same type, and so it is half of D1's wall. Other ways: nominal per declaration (then enums cannot cross source modules until types can be imported), or one name program-wide as host types are; or import types, which would take the wall down without qualified names.
- **D3 A variant cannot have its own enum's name** (`enum Json { Json }`), since both are names of the one namespace (1.3).
- **D4 Equality** only on enums of unit variants, by tag (2.7). Other ways: none at all; or on every enum, payload compared part by part.
- **D5 No casts** to or from an enum (2.6). Other way: `d as u32` gives the tag of a unit-only enum.
- **D6 Zero** is the first variant with a zero payload (2.4): tag 0 and every slot 0 in registers, and zeroed memory loads as it; storing it writes only tag 0 and the first variant's fields. Other way: an enum has no default, and every variable of one gets a value where it is declared (as a plain host reference does).
- **D7 Padding** is never written by a store, a fill or an aggregate's store, and is zero in data (4.1); so a stored zero over a longer variant leaves its bytes (2.4). Other way: a store zeroes the padding of a shorter variant, which would make a stored zero all zero bytes, allow `memory.fill` for fills of the zero and `*[!]` of enums.
- **D8 Pattern parts** are names or `_` only: no nested patterns, no literals (5.1).
- **D9 Parts are all by position (exactly one per field) or all by name**, not mixed (5.1). Other way: `let`'s rules, mixing allowed and fewer parts by position.
- **D10 A payload variant's name alone** (`Rgb =>`) matches any payload (5.1). Other way: require `Rgb(_, _, _)`.
- **D11 An arm of several patterns binds nothing** (5.1). Other way: or-patterns that bind the same names with the same types.
- **D12 A match or `if let` on an enum in memory loads it whole first** (4.2), then tests the tag in registers (5.5): one way to read a subject and to set a binding, at the cost of a second tag test and every field of the variant read. Other way: match in place, reading the tag and then only the bound fields of the arm taken (the first draft's rule), a second definition of an enum in memory and a second binding path, which the common walks (`for c in xs`, slices) would not use.
- **D13 An exhaustive match still tests its last variant** and traps on a tag no variant has (5.4), unless it has a `_` arm, which then takes that tag wherever it stands (5.3). Other way: the last arm is the `else`, one compare less, and a bad tag runs it.
- **D14 Enums cross the host boundary** as their registers, unchecked (6.4). Other ways: refuse them in exported and imported signatures and globals; or check the tag where a value comes in.
- **D15 The slot rule's open cases**: `f32` with `f64` is an `i64` (bit for bit, not `promote`), `i32` with `f32` an `i32`; a slot a variant does not use holds 0 (3.1, 3.2).
- **D16 The tag width** is `u8`, `u16`, else `u32`, as designed; under the 65536-part limit (2.8, which counts each variant) an enum has at most 65535 variants, so the `u32` tag cannot arise. Other ways: drop the `u32` case from the rule; or count variants apart from the part limit.
- **D17 A payload field name twice is an error** (2.3); a struct type accepts it today (probe p4). Fix structs the same way?
- **D18 No host reference and no function in a payload** in this build (2.3).
- **D19 No null-terminated array whose element holds an enum by value at any depth** (`*[!]Color`, `*[!]Cell` with an enum in `Cell`), whatever its width (4.6); a length-prefixed `*[?]Color` is allowed, laid out and not read as every `*[?]T`. Other ways: allow `*[!]E` of a unit-only enum (no padding); or refuse only what scans.
- **D20 No `def` of a variant** (2.2): a def is a number or a bool, with the message `def value must be a number or a bool: Red is a value of the enum Color; use a global`. Other way: allow a def of a unit variant of a unit-only enum, the one enum value that is one scalar.
- **D21 A lower-case name as a whole pattern is refused on every subject** (5.1, E31), after the clash check; today it binds nothing and never matches. Other way: implement binding patterns now, for every subject (a `_` arm that also binds a copy of the subject).
- **D22 The message `if let only supports simple bindings` becomes `if let takes a name, or a variant pattern of an enum`** (E40), changing two spec blocks of 6.4.
- **D23 A bare capitalised name in an argument is an expression** (1.4: `bareTypeIdent` leaves `typeOnlyStart`), read as a type where a type is wanted. Probed: golden unchanged; the AST of `f(Pt, x)` changes from a `TypeExpr` to an `IdentExpr` in the tests that pin it, and `f(x: T)` moves from a syntax error to a checker error.
- **D24 Duplicate and unreachable arms** are neither errors nor warnings, as for other matches (5.3). Other way: warn.
- **D25 Enums are not exported or imported**; a module restates one, as it does a struct (6.5).
- **D26 No coercion between different enum types** whose payloads would be held alike (2.6), unlike 9.2's structs.
- **D27 An `if let` with a variant pattern does not also check an index** (5.7): `if let Grey(b) = xs[i]` needs `i` proven.
- **D28 One check for every capitalised name declared twice** (1.3, E1), two `type`s included (fixing 2.11's known bug: the first stands) and generic types included (their message becomes the one message). Changes pinned messages in generics.test.ts, loader.test.ts, spec/generics.md and docs. Other way: check only the pairs that hold an enum or a variant, and keep today's two other behaviours.
- **D29 The editor's definition of a variant in a pattern on another module's enum is none** (6.7), as for another module's struct fields. Other way: follow it into the other file.
- **D30 A range fill of elements that hold an enum is never one `memory.fill`** (4.4): it is the loop, each element stored as 4.3 stores, so padding stays unwritten. Other way: a fill with the zero variant is `memory.fill` and writes padding, as `memcpy` does, with "padding is never written" softened to assignments.
- **D31 An aggregate that holds an enum is stored part by part, in field order**; a value not given as a literal of variants goes whole into scratch locals first, every register, the first included (4.4). Other way: today's order for struct stores (the first register stays on the stack), which the tag's second use does not allow.
- **D32 A tag no variant has is stored truncated to its width** (4.3), trusting the host (7.2): its low bits may then read as a variant, with stale fields. Other way: check the tag at the store, a store whose tag matches no variant going to `unreachable`, as a match does.
- **D33 Export names of an enum global's parts are not checked against other exports**, as no part's is (7.2's known bug, extended to `c_tag`, `c_0`, ...). Other way: fix the check now for every global of several registers, a separate change.
- **D34 A type's name can be a method-call receiver** (6.2): `Point.size()` is `size(Point)`, as `u32.size()` is `size(u32)` today. Other way: a receiver is a value, and a type's name there is E42 (which would also refuse `u32.size()`).
- **D35 A variant is no literal on its own** (4.5): `data x: Color = Red`, `mut Red` and `&Red` keep today's refusals of a constructor there, and one enum in `data` is `data spot = mut [Red]`, a `*mut [1]Color`. Other way: a variant counts as a literal for `data`, `mut` and `&` (a change to the parser's `mut` action and the data check).
- **D36 A multi-value payload goes through scratch locals only where one of its values needs a conversion** (3.4), and only when it is computed whole (a call, an `if`, a load ...); parts given one by one are converted in place. Other way: always through scratch locals, or never (impossible where a conversion is needed).
- **D37 An arm that lists `_` among its patterns is a `_` arm** (5.3), on every subject, as today's compiler already treats `1, _ =>`.
- **D38 The constant registers of a global are the bits 3.2 gives at run time** (3.3): `A(-1)` in an `i64` slot is 4294967295, not -1. Other way: sign-extend a signed narrow value into an `i64` slot, at run time too (`i64.extend_i32_s` for signed fields), which would change 3.2.

## Critique responses

The first draft had two critiques, one on soundness (S) and one on simplicity (P). Each problem is listed in the critique's order with what became of it. Every one is accepted; where a critique offered two ways, the one taken is named, and where part of a suggestion was not taken, a "Rejected: why" note says so.

### Soundness

- **S1 (major) 2.4's "a zero in registers stored to memory is zeros" was false under 4.3.** Accepted. 2.4 now says: the zero in registers is tag 0 and every slot 0; zeroed memory loads as the zero; storing the zero writes tag 0 and the first variant's fields and leaves the other bytes. The summary (0) says the same, and a spec example stores `Red` over `Rgb(1, 2, 3)` and reads bytes 1 to 3 back (2.4; 9.2 item 6).
- **S2 (major) a null-terminated array of a struct, tuple or array that holds an enum was accepted.** Accepted. 4.6 and E12 refuse a null-terminated array whose element holds an enum by value at any depth (`a null-terminated array of an enum is not supported yet: Cell holds E`), whatever its width; the note that `.len` refuses 5- and 9-byte elements anyway, and that `*[!]E` of a unit-only enum would be sound, is in 4.6, and the second is in 8 and D19.
- **S3 (minor) `*[?]E` was refused for the `[!]` reason.** Accepted, the first way: `*[?]E` is allowed, laid out as any `*[?]T` and not read (2.2, 4.6).
- **S4 (minor) 1.4 read every capitalised name as a type in `typeOfArg`.** Accepted. 1.4 states the rule: a capitalised `IdentExpr` (and a capitalised callee, and a tuple's elements) is read as a type unless its name is a variant, through an `isVariant` callback that `typeApplied` gives from the checker's lookup; the callers are listed, and checker tests pin `show(Solid(Red), 1)` and `show((Red, Blue), 1)` on failing calls (9.3). A name that names nothing stays a type, so `unknown type 'Nope'` is kept where it is today.
- **S5 (minor) the bits of a constant register were stated only for floats.** Accepted. 3.3: every constant register is exactly what 3.2's "in" gives at run time, `A(-1)` is `(i64.const 4294967295)`, `A(-1:i8)` too, and codegen folding gives the same; pinned by a `same-wasm` twin with two plain exported globals and a host-side codegen test comparing `g_0` with slot 0 of `h(-1)`. Rejected: the store-both-to-memory comparison, because 4.3 takes an `i32` field out of an `i64` slot with `i32.wrap_i64`, so the bytes are the same whichever way the global was written, and the test would pass on the wrong compiler.
- **S6 (minor) a tag no variant has "is kept, and traps" held only in registers.** Accepted, the first way (trusted host, as 7.2): 4.3 says a tag is stored in its width, a truncated tag that is a variant's is then that variant with stale fields, and one that is not still traps; 6.4 repeats it; a unit test stores a host's 259 (probes/probes2/runwat2.mjs runs it on the WAT of 4.3: byte 0 becomes 3, the fields keep their bytes). The check at the store is D32's other way.
- **S7 (minor) a `_` arm after full coverage, and `Red, _ =>`, were underspecified.** Accepted. 5.3: an arm that lists `_` is a `_` arm, matches everything and binds nothing, runs for every value no arm before it matched, a tag no variant has included, wherever it stands; 5.1 adds that its other patterns are still checked; 5.4 says the first `_` arm is the `else` of the arm before it. D37.
- **S8 (minor) only comparisons were listed as refused on enums.** Accepted. 2.7 has one rule (no operator but `==`/`!=` on unit-only enums, no builtin, no index, loop count, condition or template element) with today's messages, probed on a struct (probes/probes2/o1.ents); E20 lists them, and 9.2 item 8 puts one line per use in an `errors` block. E20's message for `<` is corrected to today's `'<' cannot be applied to Dir and Dir`.
- **S9 (minor) "no cast takes or gives an enum" refused pointer casts.** Accepted. 2.6: pointers, many-pointers, array pointers and slices of enums cast as any pointer does, with `tag-of` and `at` as examples, and such casts, `memcpy`, `memset` and a host's writes are named as the ways a tag no variant has gets into memory.
- **S10 (minor) 5.8 said no binding of a refused pattern is declared, which makes its uses unknown identifiers.** Accepted. 5.8: a refused pattern (E26 to E37, E28, E31) declares every name it would bind, at any depth, as a refused value, so its uses add no error; today's compiler does give the second error (probes/probes2/bind.ents), so this is new behaviour, pinned per kind of use in checker tests.
- **S11 (minor) the register limits were ambiguous for values never held whole.** Accepted, with a difference that follows from P5: 2.8 lists which values are held whole. A variant written into memory counts only its fields, so `reset` is accepted; a subject in memory is now loaded whole (5.5), so `size` is refused, and both are pinned (2.8, E43). Rejected: "a subject matched in place counts only its bound fields", since this revision has no matching in place.
- **S12 (minor) an enum global's part names are a new source of duplicate export names.** Accepted, the second way: 3.3 extends 7.2's known-bug sentence to the enum case and Implementation Status says so (D33). Rejected: checking the part names now, because the bug is today's for every global of several registers (the soundness critique's probe `q2.ents`, not kept here, a struct), and a check for enums alone would be a second rule beside the bug; the fix for all globals is one separate change, listed for the owner.
- **S13 (minor) E13's message called a unit variant no constant.** Accepted, the first way: `def value must be a number or a bool: Red is a value of the enum Color; use a global` (2.2, E13). Allowing a def of a unit variant is D20's other way.
- **S14 (minor) "`let c: Color` is `Red`" held only at function entry.** Accepted. 2.4 says a `let` without a value holds the zero when its function is entered, and in a loop keeps the last pass's value, with a spec example of exactly that.
- **S15 (minor) D1 with D2 is a wall.** Accepted, the second way: 1.3 states the wall outright (with the two-library `None` example and what the module can and cannot still do), 6.5 and the reference's 7.1 repeat it, and D1 and D2 record it for the owner. Rejected: adding `Color.Red` in this build, because it is more than syntax: a bare name's meaning would then depend on how many enums of the module have it (a new lookup rule, a new ambiguity error), and patterns, the editor's rename and E1 would all gain a qualified case; the form is free today, so the owner can choose it later without breaking anything this build accepts (8).

### Simplicity

- **P1 (major) 4.5 used `data spot: Color = mut Red`, `&Grey(7)` and the like, which today's rules refuse.** Accepted, the simplest way: no rule change. A variant is no literal on its own; it is laid out as a part of an array, repeat or tuple literal; one enum in `data` is `data spot = mut [Red]`. 4.5 lists the four refusals with today's messages (E41; the simplicity critique's probes `t2`, `t5`, `t6`, not kept here), and D35 holds the other way. 1.4 now says the `mut` action and the data check do not change.
- **P2 (major) range fills were not covered, and 4.8's zero fill contradicted 4.1.** Accepted, the first way: an element that holds an enum is never "zeros", so every such fill is 4.8's loop, the value computed once into scratch locals and each element stored by 4.3 in each pass (the tests run per element), with WAT for `clear` and `greys` (validated and run) and the spec example of `xs[0..1] = Red` over `0xff` (4.4, D30). 4.1's padding sentence now names fills and aggregate stores, and says only `memcpy`, `memset` and range copies move padding.
- **P3 (major) aggregates in memory that hold an enum had no load or store rule.** Accepted. 4.4: load part by part in field order, an enum part by 4.2; a literal whose enum parts are all variants written there is a struct of fixed parts stored by 9.6 (its order for parts that read memory unchanged); any other value goes whole into scratch locals, every register, then parts in field order, an enum part by 4.3's second form. WAT for `load-px`, `store-px`, `put-px` and `call-px`, validated and run (padding kept, a call's value stored). `variantMemoryParts` reuses `memoryParts` per variant (10). D31.
- **P4 (major) the namespace check kept three special cases.** Accepted. 1.3 has one check, in the pre-pass, over every capitalised declaration in source order, one message, two `type`s included (2.11's known bug fixed: the first stands) and generic types' message replaced; the pinned places to update are listed (9.1: generics.test.ts 3029 and 3034, loader.test.ts 602, spec/generics.md 2063, docs/encantis.md 9229), and the pass note of section 7 is now "pass 1, first". D28 is reversed accordingly.
- **P5 (minor) matching in place was an optimisation with its own path that the common walks do not use.** Accepted, the first way: 5.5 is dropped; a subject or `if let` value in memory is loaded by 4.2 and matched by 5.4, with one binding path; the reference states the cost (two tag tests, every field read); `level` and `is-red-at` have new WAT (validated and run); matching in place moves to 8 and D12's other way. Rejected: the `same-wasm` twin, because `match p.*` and `let c = p.*` then `match c` compile to the same instructions but declare their locals in an order this design leaves to the compiler (the scratch locals are allocated during codegen, after the collected locals), so the bytes differ; a codegen test pins `level` instruction for instruction and a spec example pins the values instead.
- **P6 (minor) E31 depended on the subject's type.** Accepted, the first way: a binding pattern is refused on every subject (`a name as the whole pattern is not implemented: write _ and use the subject`), after today's clash check, which keeps the three spec examples that pin the clash unchanged; no example program has such an arm (probed). D21.
- **P7 (minor) `*[?]Color` had the wrong reason.** Accepted: allowed (as S3).
- **P8 (minor) `Point.size()` became possible with no rule.** Accepted: 6.2 states it with a spec example. The way chosen is to allow it, since it is 4.9 applied to a name that is now an expression and `u32.size()` is accepted today (probes/probes2/mc.ents); `Color.light()` is E17 and `Point.length()` is E42 where the parameter is a value. D34 holds the refusal.
- **P9 (minor) 3.4 was not exact about scratch locals and the tag.** Accepted. 3.4: the tag constant is pushed first; a payload value is put part by part when it is written as separate parts (a variable's read, a tuple literal, a constructor), and whole otherwise, through scratch locals only where one of its values needs a conversion; WAT for `solid` (no scratch) and `dot` (scratch), validated and run. D36. The 2.4 wording is S1's.
- **P10 (minor) E8's generated enums would put about a megabyte in the conformance suite.** Accepted: both are checker tests (9.2 item 3, 9.3); the 257-variant `u16`-tag example stays in spec/enums.md.
- **P11 (minor) section 8 did not say how an imported generic enum brings its variant names.** Accepted: section 8 says importing a generic enum brings its variant names into the importer's namespace, where E1 applies, and why that, not restating, is the plan.
