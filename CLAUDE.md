# Encantis

Encantis is a programming language that compiles to WebAssembly.

The site is served by revision (https://revision.studio): see @AGENTS.md before changing what it serves or deploying it.

## Documentation

- **[docs/grammar.md](docs/grammar.md)** - Formal grammar specification (EBNF). Source of truth for syntax.
- **[docs/encantis.md](docs/encantis.md)** - Language reference. Source of truth for semantics, type system, and behavior.

## Project Structure (Bun Monorepo)

This is a bun workspace with four packages:

- **`packages/compiler/`** - Core language implementation (`@encantis/compiler`)
  - `parser.ts` - Parser (ohm-js based, matches grammar spec)
  - `codegen.ts` - WAT code generation
  - `checker.ts` - Type checker and semantic analysis
  - `ast.ts` - AST type definitions
  - `types.ts` - Resolved type system (ResolvedType, type assignability)
  - `meta.ts` - LSP metadata (symbols, hints, hover)
  - `encantis-grammar.ohm` - Ohm grammar (bundle with `scripts/bundle-grammar.ts`)
  - `encantis-actions.ts` - Parser semantic actions (Ohm → AST); puts the value of a def written out in place of its name, and records each name of an imported def as a use of it (`Module.defUses`)
  - `imported-defs.ts` - Puts the values of imported defs in at those uses, before the checker checks a module
  - `data-pack.ts` - Data section serialization
  - Exported as library with named exports: `parser`, `checker`, `codegen`, `ast`

- **`packages/cli/`** - Command-line interface (`@encantis/cli`)
  - `src/cli.ts` - CLI entry point
  - Depends on `@encantis/compiler` and `@encantis/lsp` via workspace

- **`packages/lsp/`** - Language server (`@encantis/lsp`): diagnostics, hover, completion, rename and the other language features
  - `src/serve.ts` - `startServer(connection, options)`, on any transport; how files not open are read and the workspace's files found are the options
  - `src/stdio.ts` - Over stdin and stdout, reading the file system: `encantis lsp`, for editors and agents other than VS Code
  - Depends on `@encantis/compiler` via workspace

- **`packages/extension/`** - VS Code extension (`encantis-vscode-ext`)
  - Dual-mode: Node.js desktop (`src/extension.ts`, `src/server.ts`) + WebWorker browser support (`src/web/`)
  - Runs `@encantis/lsp`'s server, bundled with it; the editor finds the workspace's files for it (`encantis/findFiles`)
  - Depends on `@encantis/compiler`, `@encantis/lsp` and `@encantis/cli` (`src/wasm.ts`, for the WAT preview) via workspace

- **`plugins/encantis/`** - Claude Code plugin: gives Claude Code's LSP tool `encantis lsp` for `.ents` files (`lspServers` in `.claude-plugin/plugin.json`). The repo is its marketplace (`.claude-plugin/marketplace.json`). Check both with `claude plugin validate ./` and `claude plugin validate ./plugins/encantis`.

- **`crates/`** - The compiler in Rust, which grows beside the TypeScript one until it passes the whole spec and replaces it ([docs/design/rust-compiler.md](docs/design/rust-compiler.md)): `core` (the compiler; builds for wasm32), `cli` (the `ents` command), `tools` (the spec runner, the ratchet `passing.txt`, the comparison with the TypeScript compiler). `cargo test --release` runs its tests; `cargo run --release -p encantis-tools --bin spec` says how much of the spec it passes. A language change is made in both compilers, or listed in `crates/tools/differs.txt`.

- **`corpus/`** - The games that use Encantis, pinned, and 677 programs with tests, built and tested with each compiler change (`bun run corpus`, `bun run corpus:programs`, [corpus/README.md](corpus/README.md))
- **`examples/`** - Example programs
- **`docs/`** - Language documentation

## Setup

```bash
bun install              # Install dependencies and link workspace packages
```

## CLI Usage

```bash
# Install global command (symlink to TS source, runs via bun)
sudo ln -s /Users/tim/Code/encantis/packages/cli/src/cli.ts /usr/local/bin/encantis

# Then use it
encantis compile <file.ents>              # Output WAT to stdout
encantis compile <file.ents> -o out.wat   # Output to file
encantis ast <file.ents>                  # Output AST as JSON
encantis check <file.ents>                # Check for errors
encantis lsp                              # Language server on stdin/stdout
encantis lib <file.ents> -o out/ --checks bounds   # C library via wabt's wasm2c (guard|bounds|none|auto)
```

## Build Commands

```bash
bun run build:cli        # Build CLI package
bun run build:ext        # Bundle the extension: desktop (Node.js) and web (WebWorker)
bun run build:ext-web    # Bundle the web extension only
bun run watch:ext        # Watch extension (Node.js)
bun run watch:ext-web    # Watch extension (WebWorker)
bun run reinstall:ext    # Package the .vsix and install it in VS Code
node packages/extension/test/run.mjs desktop|web <file.vsix>   # Run a .vsix in VS Code, as CI does
bun test                 # Run tests
```

## Working Conventions

- **The reference is complete on every branch.** `docs/encantis.md` must be up to date on main and on any branch that adds or changes a language feature: a fresh agent should understand the whole language's semantics by reading that file alone. Pin each rule with spec examples (`bun test spec`).
- **Examples are correct and idiomatic.** The code in `examples/` must be correct and as idiomatic as possible, to show correct use of Encantis features.
- **Record work on GitHub.** File an issue, with a repro, for each bug found along the way, so it doesn't get lost. File design questions for the owner as issues labelled `question for humans`. Issue #173 maps the open work.
- **PR descriptions are concise.** A short summary, the proposed new syntax with examples, and a high-level explanation of the code change, with at most a few open questions and a line on testing. No pages of logs of changes or review rounds.
- **Pre-1.0, breaking changes are fine.** Don't hold back a better design to keep old code compiling; note each breaking change in the release notes.

## Key Design Decisions

**Little magic, zero cost:** Encantis should have little magic in the wasm translation: what a construct compiles to should be plain from the source. New features should be zero-cost where possible.

**A better wat:** Encantis is a better wat, not a different semantic runtime: registers are wasm's registers, narrow types matter only where an operation reads the high bits, and where semantics could go either way, the one that needs less wasm wins.

**Value types are register-flattened:** Structs, tuples, and `[N]T` fixed arrays compile to multiple wasm locals/params — no memory, no pointers. `point.x` → `(local.get $point_x)`. Nested access works: `rect.origin.x` → `(local.get $rect_origin_x)`.

**Fixed arrays in memory are reached through their address:** a `[N]T` that lies in memory (a field of a struct a pointer points to, or a part of one) is, wherever it is indexed at run time, ranged, looped over or given to `&`, the `*[N]T` it is there (`*[N][M]T` for an array of arrays), as mutable as the place. The checker puts such a node in `TypeCheckResult.addressed` with that pointer as its type, sticky across re-inference (`placeAddress`, `reachInPlace`), and codegen emits its address (`memoryPlace`) instead of loading it. Read whole it is its value, whatever index picked it: `p.rows[i]` is a `[M]T`, and `&p.rows[i]` its address (no type is a packed `[NxM]T`: `ArrayRT` has one size). A constant index keeps picking the element where it is. A struct in registers has no address, and neither has any part of it.

**`def` vs `data`:** `def` is pure compile-time substitution (scalars only). `data` embeds literals in the wasm data section and returns a pointer. `data buf = mut [0:u8; 1024]` → `*mut [1024]u8`.

**Const-by-default pointers:** `*T` is read-only, `*mut T` is writable. Same for `[]T`/`[]mut T` and `[*]T`/`[*]mut T`. Writes through const pointers are checker errors. Mutable pointers coerce to const (widening).

**Literal types (§3.3):** Inference proceeds bottom up. A literal type keeps all possible values of one kind and can only meet a concrete type of that kind. The checker lifts operators over the sets with the constant evaluator, checks concrete agreement with `agree`, and applies `defaultType` where nothing concrete decides. A literal takes the concrete type it meets (`emitLiteral`). Destinations only widen. A generic type parameter and every place have a concrete type. Range proofs are independent.

**A constant does not wrap:** an operation on constants alone is computed exactly and has to fit its type, in every place the same (`stepFits`, called where `inferBinaryOf`, `inferUnary` and `abs` have the type), and a constant shift count, typed or not, is at least 0 and below the width (`checkShiftCount`). So a constant has one number (`comptimeValue`), and no second, exact one for lengths, and nothing is masked when it is evaluated. Whether a number is known and whether it may be folded are two questions: the length of a fixed array is known from its type though reaching the array has to run (`p.*.len`, `h().len`), which `knownValue` gives, for a check or a range only. What is refused is marked (`refuseStep`), so that no place says more of it. In the look at a generic's declaration the step is refused only where its least and most (`amountIn`, `amounts.ts`) leave no number of the type, and what it may be, narrowed to the type, is kept for the next step (`stepAmounts`). In an instance the error gives no number, as another instance has another (`wrapping`).

**Generics are substitution:** `func max(comptime T: type, a: T, b: T) -> T` is compiled once per distinct `T`. An instance is a copy of the declaration with its comptime parameters replaced, placed at private source offsets (instance `i` at `i * INSTANCE_STRIDE + original`) and checked and compiled like any function; a call of a generic is recorded as a plain call of the instance (`TypeCheckResult.calls`). The copy shares no AST node with the generic or with another instance: the tables keyed by node (`exprTypes`, `coercions`, `calls`) are per instance for that reason, and the ones still keyed by offset (binding types, literal ids, builtin-call marks) because of the private offsets. An instance must compile to the bytes of the same function written by hand, and an unused generic emits nothing: `generics.test.ts` compares whole `.wasm` files. **A generic is checked once, where it is declared:** a type parameter has one class (`comptime T: int`, AST `TypeType.class`, `ParamRT.class`; `+` between classes is a near miss, `TypeType.joined`, refused by `joinedProblem`; `eq`, `ord`, `int`, `float`, with `int`/`float` including `ord`, `ord` including `eq`: `classClosure`, `including`, `inClass` in types.ts), and in the declaration's check it is a `ParamRT` (`kind: 'param'`), opaque: only what its class gives is accepted (`operatorRequirement`, `paramOperands`, `castProblem`, `builtinOperandType`), a constant must fit every number type of its class (`classNumbers`), and a call site's type argument must be of the declared class (`classProblem`). `checkGenericBody` runs the body as a look (`probe` with `ParamRT`s, undoing what the look said in other modules (`sampledLook`)). Where numbers are among its parameters (a comptime value parameter, a type parameter's size), the look **grants** them: while `granted.level` (types.ts) is above 0, every question about a number is answered yes (two lengths agree, a constant fits, an index is proven), so what is refused all the same is wrong for every number. `reach.ts` says from the syntax what the numbers reach: a statement none reaches is checked with nothing granted, and an expression is granted what its type writes (1) or also what its value is known to be (2). A range is granted where it is made (`rangeBound`: the mask, the comparison, the loop), so a plain type is plain for every number, and a granted answer never chooses a type. A new check that depends on a length, a range or a constant's value has to grant it: ask `sameLength`, `numbersReach(expr)`, `decided(expr)` or `rangeBound`, and never tell such an error by its message. What a number may be, over every number, is an `Amount` (amounts.ts): its least, its most, and, where all it is computed from is known, a sum over the parameters (`Form`), so two are compared by their difference (`leastMore`: `n + 1` is 1 more than `n`). A type with a length or a bound has the amount of it (`amountOf`), and each range computed, declared or narrowed to is made with its own by `rangeType` (or `lookRange`, which it uses), never by `primitive(name, max)`: that drops a range that is all of its type for the numbers of the look, and with it what other numbers give. The sample's numbers are only there so that a type has some: ask the amounts whether one fits (`leastMore`, `boundAmount`, `amountOf`), also how many elements an array has (its `least()` is the number it has for all). A number looked at is one its expression can be (`typeNumber`). What narrows a variable carries its amount too (`Bounds.amounts`), and one without an amount may be any number. An amount may be less than what an instance has (`x < n` gives `n`, also for an `n` of 0, where the range still has one value), never more: that would refuse a right one. So a step on amounts may not grow as they shrink (`mostOf`), and an element that a number picks is any element (`Part.picked`, `anyRanges`), not the one the sample picks. A value held by value that the sample makes too large is looked at with the least lengths (`heldLeast`): a look lays nothing out. A number that another granted look (`GRANTED`) has otherwise is shown as `_`. `generic-numbers.test.ts` finds a missing grant, on its cases, on random bodies and on the functions of the spec, the reference, lib/ and the examples with a number in the place of a constant: none is refused that compiles written by hand, and no error depends on the number (`lookChecks.ofOne`). After a change here run it with `GENERIC_NUMBERS=5000 GENERIC_VARIANTS=5000`. The look is made in declaration order from `skipGenericBody`; its errors are the generic's, and its instances then say only what their own numbers or functions make wrong, in statements the declaration doesn't refuse (`refusedBodies`, `saidByDeclaration`). A question about a number in a type is answered yes there unless no number makes it so: `amounts.ts` keeps, for each length and bound, the least and the most it may be, from the parameters' types, which may name each other (`inTypeOrder`, `resolveParam`), and what memory holds (`amountIn`, `fitsIn`). A bound past 2^1024 is none, and stays none in what is computed from it; one operation on one amount is one amount (`Amount.key`), so an application of a generic type is found again by it. Each number is bounded by itself, so relations between two of them are left to the instances. What the look is (that there is one, a type parameter's size in it) is the module-level `sampling`, not a context's, since the generics and generic types of other modules a body uses are resolved in their own contexts, and its errors are gathered from all of them (`lookErrors`) and reported where each is; `generic-modules.test.ts` splits generics of the repository from their callers and holds both to the errors and bytes of one module. What depends on numbers (a range, a length, comptime arithmetic) is still checked per instance. A generic of the module that nothing instantiates is also looked at for the editor (`probeGenerics`, once every module of the program has asked for its instances): of what it records only names are kept (`onlyNames`: references, field uses and declarations; the keys it added to every other table are taken out, and what it made in any module's context, an application of a generic type, through `probeMade`), so rename finds `f(x).n` in it. A generic it calls is known by its signature, with no instance made; a generic with an `if comptime` keeps no field use from its look, as the stand-ins may pick another struct than an argument would.

**Generic types are aliases with parameters:** `func Vec(comptime T: type) -> type => (...)` is a `typefunc` symbol, and `Vec(u32)` (AST `TypeApply`) resolves to its body with the parameters replaced, wrapped in a `named` type for display only. No new `ResolvedType` kind exists, so an applied type is structurally the struct it names. A parameter `v: *Vec(T)` is matched against an argument by expanding the body (`expandTypeApply`). A type that is called (`Vec(T)(p, 0, cap)`, `T(a, b)` in an instance) is recorded in `TypeCheckResult.calls` as the `TupleExpr` of its arguments in field order. A generic type may also take comptime function parameters, `Set(K, hash, eq)`: its body does not use them, and they make the application nominal (`NamedRT.brand`, compared in `typeEquals` and `assignResult`: two applications given other functions are apart; one with none, or a plain struct, is not). Every rebuild of a `named` type passes the brand on (`named(name, type, brand)`; `optionalOf`, `unwrapOptional`, `plain` keep it). A module function an application names before the functions are collected is collected then (`collectFuncEarly`). In an instance's copy such an argument is the function given (`bindTypes`, `BOUND_FUNC_ARGS`). A generic function's comptime function parameter that a generic type of another parameter is given (`typeGivenFuncs`) is left out of the inferred form and of a method call, and is found in the argument's type (`givenFuncOf`), deciding type parameters as a written one does.

**Method calls are calls:** `x.f(a)` where `x` has no member `f` is recorded in `TypeCheckResult.calls` as the call `f(x, a)`, a `CallExpr` the checker builds with the receiver as the first argument that is not a comptime one, and then checks like any call (for a generic `f` that call is recorded as the call of an instance in turn, and codegen follows both steps). The built call starts at the method's name, not where the receiver does: the calls of a chain `a.f().g()` all start at `a`, and what is still keyed by a call's offset (a builtin's operand type, the call an instance was required from) needs an offset of its own. Members win, so whether `x.f(a)` is a method call depends on the type of `x`.

**A field knows where it is declared:** a `ResolvedField` made from source has `at` (`FieldPlace`: the file of the module that writes it and the offset of its name, a generic body's own offset in an instance), set where a struct's fields are written (`declaredField`: a `type`, a generic type's body, a function's results, a literal that makes its own struct) and kept by every copy of the field: rebuild one as `{ ...f, type }`, never `field(f.name, …)`. Parameters are no fields (`typeToFields(…, declares = false)`). The checker records, per offset, the field each place names (`usedField`: `p.x`, a pattern, `checkFieldArgs`), and gives them as `TypeCheckResult.fieldNames`, which rename lists for a field. Two structs with the same fields are two structs: their fields are apart.

**An import's declaration is optional:** `import "./lib" ("stone" "Vec")` names what another source file exports and nothing more. It parses to an `ImportName`, which the checker, before anything else looks at the module, replaces in a copy (`withImports`) with the import item of the kind the export has, its declaration `null` (`ImportFunc.signature`, `ImportTypeFunc.params`, `ImportGlobal.type`; a def's is `byName`). So there is one path for both forms: where one is `null`, take the export's own. `importedAlone(item)` tells one by its span, also after that. Its place is the name inside the quotes. A host import always has its declaration.

**An exported type is a name:** `export type` and `export enum` give other modules the declaration's symbol under its own name, and an enum's variants under theirs (`exportedNames` in ast.ts). An import by name alone becomes, in the checked module, a `TypeDecl` bound to the exporter's type, or an `ImportVariant` for a variant (`withNamesDeclared`), so an imported type is the exporter's own, its fields' places too, and nothing is emitted for it. A written declaration (`"Point" type Spot = (...)`) is compared with the export (`importType`) and ties its fields to the exporter's (`sameFields`). A pattern on an enum finds its variants in the value's type and needs no import: such a use is `foreignVariantAt`, which references and rename follow to where the enum is declared (`SharedName.patterns` in the LSP's shared.ts).

**One function per name:** a name at the top of a module is one function: there is no overloading, and a second function of a name is `'hash' is already declared` at the second (`declareFunc`). The same function of another source module imported again under its name is that one again. A call names one function, so the checker never chooses among several, and a generic that needs a function per type (a set's `hash` and `eq`) takes it as a comptime function parameter. `TypeCheckResult.funcNames` gives the name of an import that has no local name that is an identifier (`%console.log`); look a function's symbol up through it (`funcNames.get(decl) ?? decl.ident`). In an instance a call of the one function of a name is checked as any call; where its arguments are refused and each of them is something by itself, what was reported is replaced by one error (`no function 'eq' accepts (u32, u32), in index_of(T = u32)`). There is no `if comptime`: `comptime` begins no expression.

**A look at a call is remembered:** what a generic's type arguments are, and what a method call's receiver is, is asked by looking at the arguments and receiver with nothing expected of them (`alone`, `fits`, `peek`), and what a look records is taken back. Looks nest, so `inferCall` keeps, for looks only, the type of a method call that checked (`settled`), the type of a call whose errors are listed (`failed`), and that a call failed where errors were not reported (`refused`). Without them each call of a chain walks every call below it again. The real check of a call is never cut short.

**Comptime function parameters are names:** `comptime before: (T, T) -> bool` is given a module-level function. The function's name is part of the instance's key (`sort<i32|ascending>`); inside the instance the parameter is a `func` symbol with `alias` set, and a call of it is recorded in `calls` as a call of the aliased function.

**Generics across modules belong to their module:** an imported generic or generic type is the exporting module's own symbol, registered under the import's name. An instance is made, checked and emitted in the module that declares the generic, whichever module asks; a call from another module is recorded as a call of the import's name plus the rest of the instance's name, which that module's `externs` (`TypeCheckResult.externs`) map to the owner's instance, and codegen gives it the owner's wasm name. `typecheckProgram` keeps every module's context: after each module it checks the instances asked of other modules where they belong (`drainLate`), to a fixpoint, and finalizes again a module that gained some. A call in an instance body is the owner module's function of the name, whichever module asked; nothing of the asking module is looked up. A function of another module reaches an instance only as a comptime function argument, which is part of the instance's key (`add<<x:i32|y:i32>|hash_cell@main|eq_cell@main>`).
