# The new compiler: design

A design for the Encantis compiler, command and language server written again in Rust from first principles, as issue #293 (`docs/rust-rewrite.md`) asks. It is a proposal for the owner to read before the bulk of the code exists. The parts marked **Decision needed** wait on an answer; each has a proposed answer, which is what the code does until the owner says otherwise. Section 11 lists the questions together.

The code lives in `crates/ents-*`, beside the port (`crates/encantis-*`), in the same Cargo workspace. `crates/ents-README.md` says how to build and test it and how far it has got.

## 1. What the design starts from

- **The reference is the specification.** `docs/encantis.md` and `docs/grammar.md` define the language; the spec blocks (`spec/*.md` and the marked regions of the reference) are the acceptance tests. The TypeScript compiler and the port are oracles: they answer "what does this program do", never "how should this be built".
- **The value model is the centre.** A struct, tuple or fixed array is several wasm locals; the same type in memory is reached through an address; a host reference is never in memory; an enum is a tag and slots in registers. Where a value lives is a type in the IR (section 6), not a check repeated through code generation.
- **One mechanism per concern.** One evaluator for everything computed at compile time, one call resolver for every kind of callee, one table of implicit conversions, one place that knows data layout, one walker that asks "does this type hold a host reference".
- **The core is pure.** Parsing, checking and code generation read no file, start no thread, look at no clock, and never panic on input. They build for `wasm32-unknown-unknown`, where the editor runs them.

## 2. Crates

| Crate | What it is | Depends on |
| --- | --- | --- |
| `ents-syntax` | Lexer, parser, lossless syntax tree (rowan), typed views of the tree, line index, syntax errors | `rowan` |
| `ents-sema` | Everything that gives a program meaning: items, names, types, constants, layout, checking of bodies, generics, diagnostics | `ents-syntax`, `num-bigint` |
| `ents-codegen` | The lowered IR, lowering of checked bodies to it, data sections, emission of the binary (`wasm-encoder`), validation (`wasmparser`), WAT (`wasmprinter`) | `ents-sema`, `wasm-encoder`, `wasmparser`, `wasmprinter` |
| `ents-driver` | The program: files through a `Host`, the module graph, the memo tables (section 7), the builds (plain and test), diagnostics with positions | the three above |
| `ents-cli` | The command `ents` (renamed `encantis` when it takes over): `check`, `compile`, `wasm`, `test`, `run`; the test host and the small WASI on wasmtime; the optimizer behind a feature | `ents-driver`, `wasmtime` (feature `run`), `wasm-opt` (feature `opt`) |
| `ents-spec` | The spec runner as a library, its test, and `ents-spec`, a command that prints cases passing per chapter | `ents-driver`, `ents-cli` (for running tests) |
| `ents-ide` (later) | Editor queries: hover, definition, references, rename, signature, symbols, completion, the formatter | `ents-driver` |
| `ents-lsp` (later) | The language server as a value: `Server::handle(message) -> Vec<message>` | `ents-ide`, `lsp-types` |
| `ents-web` (later) | The server and the compiler as one WebAssembly module (`wasm-bindgen`) | `ents-lsp` |

`ents-syntax`, `ents-sema`, `ents-codegen`, `ents-driver`, `ents-ide` and `ents-lsp` are the core: each builds for `wasm32-unknown-unknown`, and CI checks that it does. Nothing in them uses `std::fs`, `std::thread`, `std::time`, `std::env` or randomness.

Inside a crate, modules are named after what the language has, so a feature is found by its name: `ents_sema::check::call` is call resolution, `ents_sema::check::convert` the implicit conversions, `ents_sema::generic` instances, `ents_sema::layout` data layout, `ents_codegen::lower::enums` how an enum is held, `ents_codegen::emit` the binary.

**Decision needed:** the names. Proposed: the prefix `ents-` (the files' extension), the command `ents` while both exist, and a rename of crates and command to `encantis-*` / `encantis` in the change that deletes the port.

## 3. Positions and files

- **Byte offsets inside, UTF-16 at the edges.** Every span is a `TextRange` of byte offsets (`u32`) in one file. `LineIndex` (in `ents-syntax`) turns an offset into a 1-based line and a column: 1-based UTF-16 units for the command, 0-based UTF-16 units for LSP. Nothing else knows about UTF-16.
- **A file's text is what was read.** A byte order mark is a trivia token at offset 0, CRLF is whitespace, a `#!` line at offset 0 is a comment token. **Decision needed:** non-ASCII letters in names. The reference says names are ASCII and calls accepting `let größe` a known bug; #290 and #293 say identifiers may hold non-ASCII letters (#45). Proposed: allowed (Unicode letters after the first ASCII letter, as `XID_Continue`), and the emitted names in a name section are escaped, since nothing else of a name reaches the binary.
- **Files are reached through a `Host`.** `trait Host { fn read(&self, path: &VPath) -> Read; fn canonical(&self, path: &VPath) -> Option<VPath>; }` where `Read` is `Text(Arc<str>) | Missing | Pending`. `VPath` is a normalized path with `/` separators and an optional root (a drive on Windows); the host maps it to the platform. One file reached twice (a symlink, `./a` and `../x/a`) is one module because modules are keyed by the canonical path the host gives (#279). The command's host reads the disk at once; the language server's host answers `Pending` and asks the client (`encantis/readFile`), and the analysis that needed it is computed again when the answer arrives (section 7).
- **Paths in diagnostics.** **Decision needed**, proposed: as the command was given them (relative stays relative), which is what the TypeScript does today for the entry file.

## 4. Syntax

### 4.1 Lexer

A hand-written lexer over bytes gives tokens with their kind and length, trivia included (whitespace, comments, a shebang). It never fails: what it cannot read is an `ERROR` token, and the parser reports it once. Keywords are recognized as whole words (`letter` is a name), a name is letters, digits and `_` (no hyphen: `n-1` is `n - 1`, 4.4), and `test`, `assert` and `host` are names that the parser treats as keywords only where the grammar says. Number literals keep their text; their value is computed by `ents_sema::konst` (exactly, see 5.4).

### 4.2 Parser

Recursive descent for declarations, statements, types and patterns; Pratt parsing (binding powers from the precedence table of grammar.md) for expressions. It writes events (`Start(kind)`, `Token`, `Finish`, `Error`) that build a rowan green tree, so the tree is **lossless**: every byte of the file is in exactly one token, and printing the tree gives the file back.

- **Recovery.** A syntax error is a node of kind `ERROR` holding what was skipped; parsing goes on at the next token that can start a declaration (at module level) or a statement (in a block), or at the closing bracket of the construct it is in. So everything after a syntax error is still a tree, and the editor analyses it.
- **Nesting.** Brackets and prefixes nest at most 128 deep (reference 2.12); deeper source is `nested more than 128 deep` at the first place it goes deeper, and the parser skips to the matching close. This bounds the recursion of the parser and of every later pass that follows nesting.
- **Chains do not recurse.** A chain of binary operators (`a + b + ... + z`, 10000 long), of suffixes (`a.f().g()...`), of `elif`s or of `match` arms is built by a loop, and every later pass walks it with a loop: no recursion's depth depends on the length of a chain, only on nesting. (A left-associative chain is a tree whose left spine is the chain; passes walk the spine with an explicit stack.)
- **Start rules.** The spec parses some blocks from a rule other than `Module` (`Expr`, `Type`, `FuncDecl`, `EnumDecl`): `parse_as(text, Rule)` does the same.
- **Messages for people.** A syntax error says what was found and what the construct needed, in the construct's words: `expected '}' to close the block opened at line 1`, `a float needs digits after its point: write 1.0`. The near misses grammar.md lists (a lambda, `fn`, `func` in an expression, `export` in a body, `comptime t: type`, `T: type`, `comptime N: u32`, `[N]T` with a capital) are parsed as what they are and reported with what to write instead.

**Decision needed:** the command's report of a syntax error. Today it is `file: Line L, col C:` with the source line, a caret and Ohm's `Expected a, b or c`, the first error only, and nothing of the program is checked. Proposed: keep the header `Line L, col C:` and the source line with the caret (so the 12 spec lines that match a position keep matching), replace Ohm's list by the sentence above (the spec lines that match `Expected "}"` are rewritten to the new text), keep "the first syntax error of a file only, and nothing checked" for the command, and let the editor show every syntax error and analyse the rest.

### 4.3 Typed views

`ents_syntax::ast` has one type per node kind (`FuncDecl`, `IfExpr`, `ParamList`, ...) with accessors (`func.name()`, `func.params()`, `func.body()`), generated by a small macro from a table of kinds. Later passes read the tree only through them.

**Decision needed:** `encantis ast` and the 44 `json ast` spec blocks. The blocks hold the TypeScript's AST layout. Proposed: drop the JSON AST as an interface (it is the old compiler's insides), have `ents ast` print the syntax tree (kinds, ranges and tokens, as text or JSON), and rewrite the 44 blocks to the new form, or to `errors`-free parse cases where the shape is not the point. The alternative is an adapter that writes the TypeScript's shape from the typed views: possible, a few hundred lines, and it keeps two shapes alive.

### 4.4 Grammar changes proposed

The grammar is close to LL(1) and a hand-written parser takes it as it is; the points where a parser looks ahead (a call's argument that is a type, `(` that opens a group, a tuple or a struct, a `-` that is part of a number) are local and cheap. These changes are proposed for the language's sake, not the parser's: each removes a way for a program to mean something its reader does not see. The owner decides each; none is in the code until then.

1. **A line that starts with `(` or `[` starts a statement.** Today `f()` with `(x as T).g()` on the next line is the call `f()(x as T).g()`, and an index likewise (grammar.md, "Whitespace and Comments"). Proposed: a `(` or `[` at the start of a line never continues a call or an index of the line before; a line that starts with a binary operator (`+ b`, `- 1`, `&& c`) still continues the expression above, which is how long expressions are written. A call's arguments still go on over lines once the `(` is open.
2. **`^T` is a syntax error.** It parses and stops the compiler with an internal error; it is not a type of the language.
3. **`mut` after the brackets of a fixed array (`[N]mut T`, `[!]mut T`) is a syntax error** that says to write `*mut [N]T`: today it is dropped without a word, so a reader believes the array writable through a pointer that is not.
4. **A test without a name (`test { ... }`) and statements beside nested tests are errors**, since they parse and never run (reference 12.3); a check that is written and never runs reads as a check that passes.

Decided by the owner, and the language since 0.5.0: **names take no hyphen.** `n-1` is `n - 1`, as in most languages, and a `-` is always an operator or the sign of a literal. In the new compiler this is one character of the lexer and one hint fewer; 0.5.0 took out what went with it elsewhere: the reference's rules for a hyphen in a name, a member (`p.u32-1`), a length (`[n-1]T`) and a bound, the checker's hints that guess a subtraction was meant, and the editor's matching of names with hyphens and runs of them (`x--n`), in the TypeScript implementation and the port alike.

The type and the expression grammars meet in a call's arguments (`max(u32, a, b)`, `head([]u8, xs)`). The parser parses an argument as an expression whose grammar also takes the type-only forms (`*T`, `[]T`, `?T`, `[N]T`, `u8#n`, `A -> B`), and the checker reads it as a type where the parameter is a type parameter and refuses it elsewhere (`a type is not a value`). That is no change to the language: it is how the parser avoids backtracking.

## 5. Meaning: `ents-sema`

### 5.1 Items and bodies

Analysis does not work on the syntax tree. Each module is lowered once into:

- an **item tree**: its declarations (functions, generic functions, generic types, types, enums, defs, data, globals, imports, exports, memory, tests and what tests declare), each with an `ItemId` (a typed index into the module's item list) and its name;
- one **body** per function, test, `def`, `data`, global initializer and generic type: an arena of expressions, statements and patterns (`ExprId`, `StmtId`, `PatId`, all `u32` indices), with each name use already split into "a local of this body" (a `LocalId`) or "a name to look up in the module" (a `Name`).

A body holds no source position. Its **source map**, kept beside it, maps each id to its range relative to the start of the item. So a body is equal (and hashes equal) before and after an edit elsewhere in the file, which is what makes its check reusable (section 7); positions become absolute only when a diagnostic or an editor answer is made.

Identities are positional only within an item. A struct type written in place (`-> (q: i32, r: i32)`, a literal that makes its own struct) is identified by its item and its ordinal there, not by a byte offset, so "two structs with the same fields are two structs" holds without making every edit above a declaration change the types below it.

### 5.2 Names

Name resolution is a pass of its own, before types: for every name use it gives the declaration it means, or the error. Scopes are the module (with what it imports), a test and the tests nested in it (reference 12.4: a test's declarations are seen from the declaration on, and in the tests nested after it), a body's blocks, and a nested function with its captures. Capitalised names (types, enums, variants, generic types) share one namespace per module and are resolved first (reference, "Examples", pass 1).

Functions that share a name are one name with several candidates; which one a call means is decided by call resolution (5.6), not here. The first function of a name keeps the name and each later one is named by its parameter types (`hash:''u8`), as today.

### 5.3 Types

Types are interned: `TypeId` is a `u32` into the program's type table, and two types are equal when their ids are. A `TypeData` is one of:

- the scalars: integers by width and signedness (8 to 512 bits), a ranged integer (`u32#N`, its bound a `BigUint`), `f32`, `f64`, `bool`;
- the untyped constants `int(v)` and `float(v)` (section 5.4);
- the address types: pointer `*T` / `*mut T`, many-pointer `[*]T`, slice `[]T`, each with its mutability and optional flag, and the framed arrays behind a pointer (`*[N]T`, `*[!]T`, `*[?]T`, `*[NxM]T`);
- the value types: a fixed array `[N]T`, a tuple, a struct (fields with names and their declaring place), an enum (its declaration);
- a host type (its declaring module and name: equal by name across modules, as today) and its optional form;
- a function type (parameters and results, names not part of the identity);
- `()`, and **`Error`**: the type of an expression that was refused. `Error` is assignable to and from everything, every operation on it gives `Error`, and a diagnostic whose message would print it is never made. This is the whole mechanism against follow-on errors (#112, #126, #278): a refused expression reports once, and its uses say nothing.

Type names (`type Point = ...`) are aliases kept for display only: `Named(alias, TypeId)` wraps the type in what is shown and is looked through by every comparison. A generic type applied, `Vec(u32)`, is the same: its body with the arguments in place, named `Vec(u32)` for display.

`ents_sema::ty::convert` holds the one table of implicit conversions (reference 2.10, "Every Implicit Conversion"): `fn convert(from, to) -> Option<Conversion>`, where `Conversion` says what code it takes (nothing, a sign or zero extension, an integer-to-float conversion, a slice from an array pointer, ...). Checking calls it wherever a value meets a type; lowering emits what it returned. Nothing else decides whether one type is another.

`ents_sema::ty::host` has the one walker that asks whether a type holds a host reference by value, and where.

### 5.4 Compile-time values

One evaluator, `ents_sema::konst`, with one value type:

```rust
enum Const {
    Int(BigInt),          // exact; a typed one is within its type's range
    Float(FloatConst),    // its value as f64, its value as f32, and its decimal text
    Bool(bool),
    Type(TypeId),
    Func(FuncRef),        // a function given for a comptime function parameter
}
```

- **Integers are exact.** Literals are read into a `BigInt`; arithmetic on untyped constants is exact, and a constant that meets a type is computed again in that type, step by step, wrapping as values do (reference 2.10, "Comptime Literal Promotion"). The number that has to fit the type (the one furthest from zero among the literals, the `def`s and the exact value of each step) is computed with it, so `cannot assign int(300) to u8` names the right number. Wide types (`u128` to `u512`) are within reach because nothing is an `f64`.
- **Floats come from their text.** A float literal keeps its decimal text; meeting `f32` it is parsed as an `f32` directly (the nearest `f32` to the text, not to the nearest `f64`: #280), meeting `f64` as an `f64`. `-0.0`, NaN and the infinities are kept bit for bit (#283).
- **An untyped constant expression is kept, not folded early.** Its type is `int(v)` or `float(v)` with `v` its exact value, and the check records the expression so that, where it meets a type, it is evaluated in that type.
- `def` values, array lengths, ranged bounds, value parameters, `sizeof` and `.len` of fixed arrays all go through it. So does instance identity: two instances are one when their arguments are equal `Const`s.

### 5.5 Checking a body

Bidirectional: `check_expr(expr, expected: Option<TypeId>) -> TypeId`. What a body's check produces is a value, `BodyTypes`:

- the type of every expression (`ExprId -> TypeId`) and of every local;
- what every call calls (`Callee::Func | Instance | Builtin | Constructor | Variant | Method(...)`, with the order of its arguments);
- the conversion applied to every expression that meets a type (`ExprId -> Conversion`), and the type each untyped constant was computed in;
- the place of every expression that denotes storage (`Place::Register(LocalId, path) | Memory(addr_expr, layout) | Const`), see section 6;
- the instances it asks for, in the order it asks;
- its diagnostics.

Nothing is written anywhere else during the check, and the check reads only its inputs (the body and the module's resolved signatures).

### 5.6 Calls

`f(a, b)`, `x.f(a)`, `Point(1, 2)`, `Circle(1.5)`, `Vec(u32)(p, 0, 16)`, `u32(x)` and a builtin call are one problem: find the candidates for the callee, and choose. `ents_sema::check::call` does it in one algorithm:

1. **Candidates.** From name resolution: the functions of the name (several where they share it), the generic, the comptime function parameter, the type (a constructor), the variant, the builtin. For `x.f(a)`: a member `f` of `x` if it has one (members win), otherwise the functions named `f` called with `x` first.
2. **Arguments alone.** Each argument is typed with nothing expected, once; the result is a pure value (`ArgShape`: its type, or "an untyped constant of value v", or "a literal that fits any of these"), cached by `ExprId` for this check. Nothing is mutated, so no look has to be taken back.
3. **Fit.** Each candidate is matched against the shapes: arity, names, which parameters are comptime (their arguments are evaluated as `Const`s, types included), inference of type parameters by unification, and whether each argument converts. The result is a list of fitting candidates with the conversions each needs.
4. **Choice.** Exactly one fits: it is the callee. None: one error, which names the candidates where there are several (`no function 'eq' accepts (u32, u32)`). Several: the reference's rule for functions that share a name decides, or it is an ambiguity error.
5. **Check.** The arguments are checked again with the chosen parameter types expected; this is the only check whose results are kept. For a generic, the instance key is formed and recorded.

The chain `a.f().g()` is a left spine: it is resolved receiver first, by a loop.

### 5.7 Generics

An instance is a generic checked with its comptime arguments fixed: `InstanceKey { generic: GenericId, args: Box<[Const]>, site: Option<ModuleId> }`.

- **The same tree.** The instance's check runs on the generic's own body, with the comptime parameters bound to the arguments. It produces a `BodyTypes` of its own; spans in it are the generic's spans. There is no copy of the syntax and no shifted offsets.
- **Who owns it.** An instance belongs to the module that declares the generic, whichever module asks (reference 8.8). A call in its body that the owner has no accepting function for is looked up at the site (the module whose ordinary code started the chain); a check that did so reports it, and the instance's key then keeps its site (`key@site`), otherwise the site is dropped from the key, so instances that do not need it are shared.
- **Which instances exist** is not a side effect of checking. Each body's check lists the instance keys it asks for, in order. The program's instances are the closure of those lists from the bodies of ordinary code, taken breadth first in source order (modules in import order): a deterministic list, which is also the order of their diagnostics (pass 7) and of their creation. Stop rules (depth 64, 1000 per chain, growth) are checked while taking the closure, where the chain is known.
- **Names.** `max<u32>` in WAT and `max(T = u32)` in messages, spelled from the arguments (`ents_sema::generic::name`), long keys cut and hashed as today.
- **Generic types** are aliases with parameters: `Vec(u32)` resolves to its body with the arguments in place, checked where applied (8.5), memoized by `(GenericTypeId, args)`.
- **In the editor**, a generic with no instance is checked once more with its type parameters as opaque types, diagnostics discarded, so that references and rename work in its body (#282).

### 5.8 Diagnostics

```rust
struct Diagnostic {
    code: Code,                  // an enum: one variant per kind of error or warning
    severity: Severity,
    file: FileId,
    range: TextRange,
    message: String,             // made from typed parts; types are printed by one printer
    notes: Vec<Note>,            // "required from", "first declared here", ...
    order: SortKey,              // (pass, module order, position, instance number)
}
```

The order is the reference's: passes in order (capitalised names; types and enums; other declarations; export names; test names; bodies; instances in creation order), source order within a pass. A diagnostic is sorted by its key when the program's diagnostics are gathered, so modules and bodies can be checked in any order (and in parallel natively) and still report in the order the reference fixes. Every clash names the first declaration's place. At most four `required from` notes, as today.

## 6. Code: `ents-codegen`

### 6.1 Where a value lives

Lowering gives every Encantis type a **representation**:

```rust
enum Repr {
    Regs(Box<[ValType]>),   // held in registers: i32, i64, f32, f64, externref; several for a struct
    Nothing,                // ()
}
```

and every expression that denotes storage a **place**:

```rust
enum Place {
    Regs(Box<[LocalIdx]>),            // a variable, a parameter, a register struct or a part of one
    Memory { addr: Value, ty: Layout }, // an element behind a pointer, a field of a struct in memory
    Global(Box<[GlobalIdx]>),
}
```

A struct in registers is several locals and `p.x` is the local of `x`; a `[N]T` in memory is reached through its address, and indexing it at run time, ranging over it, looping over it or taking `&` of it uses that address (CLAUDE.md, "Fixed arrays in memory are reached through their address"); a constant index picks the element where it is. Reading a place gives values; writing one takes them; taking `&` of a `Memory` place gives its address; a register place has no address. These rules are written once, in `ents_codegen::lower::place`, and every construct (assignment, compound assignment, `set`, patterns, loops, `&`, method receivers) goes through them.

`ents_sema::layout` computes the layout in memory of every type (reference 9.0): sizes, alignments, field offsets, framings, enum tags and slots. It is tested on its own against the reference's tables.

### 6.2 The lowered IR

Per function, a structured IR close to wasm:

- locals with wasm types (an Encantis local is the run of wasm locals its representation needs);
- a tree of instructions: constants, `local.get/set`, `global.get/set`, loads and stores with alignment and offset, numeric operations, calls, `block`/`loop`/`if` with their result types, `br`/`br_if`/`br_table`, `return`, `unreachable`, `select`, `ref.null`/`ref.is_null`;
- each node typed by the values it leaves.

Lowering turns a checked body into it: control flow (`if`, `match`, loops, `defer` at every exit, `when`), places, conversions (from the check's `Conversion`s), the wide integers (calls of helper functions written in the IR, added to the module once when used), enums (tag and slots), host-reference checks at the boundary, and `assert` (with `test.__assert_fail` in the test build).

Emission walks each function's tree with an explicit stack and writes wasm instructions with `wasm-encoder`: no recursion, so a function nested 7000 deep is no deeper for the compiler than a flat one. The module is validated with `wasmparser` before it leaves the compiler. `compile` prints WAT with `wasmprinter` from the binary, so WAT and `.wasm` can never disagree.

**Decision needed:** the WAT nesting limit of 7000 (reference 2.12) existed because wabt read the text; writing the binary removes the reason. Proposed: drop it, keep the JS API limits (registers, locals, body size), which still hold.

**Decision needed:** a name section. Proposed: function, local and global names in a `name` section behind `--names` (#170); without it the module has none, as today.

### 6.3 Same bytes

`ents same-wasm` pairs compare whole modules, so lowering must be deterministic and must not depend on how a function came to exist: an instance is lowered exactly as a hand-written function with its types, and its name is not in the binary. Functions are emitted in a fixed order (imports, then functions in declaration order with each generic's instances in its place, ordered by name, as reference 8.4 says), data segments in the order their literals are laid out. No hash map's iteration order reaches the output.

## 7. Incremental analysis

**Memoized pure functions keyed by what they read.** Each stage is a function whose only input is a value it is given, and whose output is an immutable value (`Arc<T>`, `Send + Sync`). A memo table maps a 128-bit fingerprint of the input to the output:

| Stage | Input (its key) | Output |
| --- | --- | --- |
| parse | the file's text | green tree, syntax errors |
| items | the green tree | item tree, bodies, source maps |
| signatures | the item tree, and the export signatures of the modules it imports | `ModuleEnv`: every declaration's resolved type, constant and name |
| check body | the body, and the `ModuleEnv` | `BodyTypes` |
| check instance | the generic's body, the owner's `ModuleEnv`, the arguments (and the site's `ModuleEnv` where it is needed) | `BodyTypes` |
| lower | the `BodyTypes`, the body and the `ModuleEnv` | IR function |

Because a stage can read nothing but its input, there is no dependency to forget: if the input is the same, the output is the same. The cut-off is natural: an edit in a function body changes that body's fingerprint and nothing else (bodies hold no positions, 5.1), so one body is checked again; an edit that changes no export signature leaves every importing module's key the same. The program's diagnostics, its instance list and its module are gathered from the stages' outputs, which is cheap.

**Why not salsa.** Salsa was considered (#290's addendum names it). It solves the general problem (dynamic dependencies recorded while a query runs); this program's dependencies are few and known in advance (the table above), and with them stated as inputs the whole mechanism is a hash map per stage. That keeps the core free of a runtime with locks, cancellation by unwinding (which `wasm32-unknown-unknown` does not have) and lifetimes on every value, and it keeps results plain `Send + Sync` data. If finer dependencies are needed later (a body depending on a few signatures rather than the module's), the key gets smaller; the design does not change.

**Inputs that arrive late.** A file the host answers `Pending` for makes the stages that needed it give a `Pending` result, which is not memoized. When the file arrives, the program is analysed again; everything that did not depend on it is found in the tables.

**Memory.** Each entry records the last generation (analysis) that used it; after each analysis, entries not used in the last few generations are dropped. Interned types live in a table per program that is rebuilt (with every memo table) when it grows past a bound, which costs one cold check (about 0.1 s for monkey-fist). Nothing is a cycle of `Rc`s.

**Parallelism.** Natively, the bodies of a module and the modules of a level of the import graph are checked in parallel (`rayon`, behind `cfg(not(target_arch = "wasm32"))`). Nothing requires it: in the browser the same code runs on one thread. The order of results never depends on it (5.8).

**Cancellation.** The language server checks between stages whether a newer edit has arrived, and drops the stale analysis.

## 8. The editor

The editor is a client of the same results. A position in a file maps to a token, the token to a body and an expression through the source map, and the expression to its `BodyTypes`, one per instance in a generic. Hover per instance, definition, references (across files: the program's modules are all analysed), rename (with its refusals), signature help and completion read those. The language server is `ents-lsp`, a value fed messages; files it does not have it asks the client for (`encantis/readFile`, `encantis/findFiles`), and it never blocks. The extension's loading of the wasm module, its restart after a crash and the recorded sessions are kept from the port.

## 9. The command

`ents-cli` keeps the commands, flags, exit codes, `file:line:col: message` with `required from` notes and the `--json` fields of `docs/agent-guide.md`. It takes from the port, where they are already right, the test host, the WASI subset and the optimizer's glue (`opt.rs`, `test_host.rs`, `wasi.rs`), and runs tests and programs on wasmtime.

**Decision needed:** the optimizer. Proposed: binaryen 133 (the `wasm-opt` crate) natively behind the `opt` feature, `--release` keeping its tries, and the size budgets re-checked against it; the web extension gets no optimizer for now.

**Decision needed:** `encantis lib` (#291). Proposed: it follows, after parity, as a pass over the same wasm (wasm2c today, cranelift later).

## 10. How it is shown right

- **The spec runner is the progress bar.** `cargo run -p ents-spec` prints, per chapter of the reference and per spec file, how many cases pass; `cargo test -p ents-spec` fails on a case that passed before (the list of passing cases is checked in, `crates/ents-spec/passing.txt`, and only grows).
- **Differential runs against the port** (`target/release/encantis`): `check --json` on the spec, the repository's `.ents` files, monkey-fist and mutated sources; every difference is explained in `crates/ents-DIVERGENCES.md` as a bug of ours, a known bug fixed with the owner's agreement, or agreed wording. The first of them is `ents-spec --diff`: every module of the spec that the new compiler takes whole, accepted or refused by both, and each of its tests passing or failing in both.
- **Behaviour, not bytes.** Where our module's bytes differ from the port's, the module is validated, its inline tests are run, and the exports of both are called on the same inputs. Size budgets (`scripts/size-budgets.json`) still hold.
- **No panic on input.** A test feeds the compiler mutated sources (every spec block cut short, and with pieces put in and taken out, and chains and nesting past the limits) and fails on any panic; it runs in CI from the first milestone (`crates/ents-driver/tests/no_panic.rs`).

## 11. Questions for the owner

Each has the proposed answer the code follows until told otherwise.

1. **Where and what.** New crates `crates/ents-*`, command `ents`, renamed to `encantis-*` when the port is deleted; the port stays as the oracle until then. *Proposed: yes.*
2. **Syntax errors.** New wording (4.2), keeping `Line L, col C` and the caret, with the token expected quoted as Ohm quotes it (`Expected "=>"`) and the reference's own messages where it words one (3.4), so the spec's lines hold as they are. The command reports the first syntax error of a file and checks nothing of the program; the editor shows them all and analyses the rest. *Proposed: yes.*
3. **`encantis ast` and the `json ast` blocks.** Print the new syntax tree and rewrite the blocks, rather than an adapter to the TypeScript's shape. *Proposed: the new tree.*
4. **Byte-identical output.** Equal behaviour, validity, same-wasm twins and size budgets replace the golden hashes; hashes are pinned again to the new compiler when it takes over. *Proposed: yes.*
5. **Known bugs.** Collected in `crates/ents-QUESTIONS.md` with the reference's 59 places, the `bug` and `question for humans` issues and #290's open decisions, to be answered in batches; meanwhile the new compiler does what the reference describes as intended and nothing else, and where the reference does not say, it stops with an error that names the question.
6. **Limits of tools that are gone.** Keep the source nesting limit of 128 (it bounds the compiler's recursion, 4.2); drop the WAT nesting limit of 7000 (6.2). *Proposed: so.*
7. **Paths in diagnostics.** As given on the command line (3). *Proposed: so.*
8. **Name section.** Behind `--names` (6.2). *Proposed: so.*
9. **Optimizer.** binaryen 133 natively, none in the web extension for now (9).
10. **`encantis lib`.** After parity (9).
11. **Windows.** Supported from the start: paths are `VPath`s behind the host (3), CI runs the new crates' tests on Windows, macOS and Linux.
12. **Non-ASCII names.** The reference and #290 disagree (3). *Proposed: allowed after an ASCII first letter.*
13. **The grammar changes of section 4.4.** *Proposed: each, as a spec block, in the milestone that reaches it.*
14. **What is accepted and then ignored or miscompiled** (saturating operators compiled as wrapping, `inline` ignored, `[N]mut T`, a test without a name, statements beside nested tests, `^T`). *Proposed: each an error until it is implemented, so that no program means something other than what it says.*

## 12. Milestones

Each is a branch and a pull request, grown through every stage at once, with its chapters as acceptance tests:

1. **Walking skeleton** (this one): the crates; the whole grammar parsed into the lossless tree; scalars, functions, locals, control flow, `def`, globals, `assert` and tests, through check, lowering, emission, validation and the test host; the spec runner with counts per chapter; the panic test; CI.
2. **Constants and conversions**: the exact evaluator, every implicit conversion, casts, ranged integers, wide integers (chapters 1.5, 2.2, 2.10, 4.1 to 4.5).
3. **Value types in registers**: tuples, structs, fixed arrays, patterns, `let`/`set` destructuring (2.4, 2.7, 2.8, 6.5, 9.1, 9.2).
4. **Memory**: pointers, slices, data, strings and literals in memory, layout, indexing and bounds, `??`, `if let`, loops over elements, builtins (2.5, 2.6, 3.2, 4.6 to 4.8, 5.2, 9, 10).
5. **Enums and match** (2.9, 5.4, 6).
6. **Calls**: functions that share a name, method calls, constructors, one resolver (3.4, 4.9).
7. **Generics** (8), with same-wasm twins.
8. **Modules** (7), the host type (2.13), exports and the boundary.
9. **Tests in full** (12) and nested functions (3.4).
10. **The editor**: `ents-ide`, `ents-lsp`, `ents-web`, recorded sessions.
11. **Parity**: differential runs at zero unexplained difference, monkey-fist, speed targets, the extension on the new core.
