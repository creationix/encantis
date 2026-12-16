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
  - `encantis-actions.ts` - Parser semantic actions (Ohm → AST)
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

**Value types are register-flattened:** Structs, tuples, and `[N]T` fixed arrays compile to multiple wasm locals/params — no memory, no pointers. `point.x` → `(local.get $point_x)`. Nested access works: `rect.origin.x` → `(local.get $rect_origin_x)`.

**Fixed arrays in memory are reached through their address:** a `[N]T` that lies in memory (a field of a struct a pointer points to, or a part of one) is, wherever it is indexed at run time, ranged, looped over or given to `&`, the `*[N]T` it is there (`*[NxM]T`, packed, for an array of arrays), as mutable as the place. The checker puts such a node in `TypeCheckResult.addressed` with that pointer as its type, sticky across re-inference (`placeAddress`, `reachInPlace`), and codegen emits its address (`memoryPlace`) instead of loading it. A constant index keeps picking the element where it is. A struct in registers has no address, and neither has any part of it.

**Numbers are registers, solved by one rule (reference 3.3):** an untyped `let` of a number, an operator's value, an operand builtin's, an `if`'s over its branches and a comparison's operands together are each a `FlowNode` (checker.ts): what flows in (`lits`, constants; `lows`, typed values; `from`, other registers) and where it goes (`ups`, typed sites; `cap`, an index or bound). `solveFlow` solves any set of them: registers that flow into each other are one (`cycles`), and each is the narrowest of its uses that holds what flows in, a use being a site or a register it flows into, counted as what that one is apart from it. The types are one lattice (`heldBelow`, `heldJoin`, `heldMeet`), and a register has a kind, found before its width: an integer one where a use needs an integer (`pin`: an operator of integers alone, a cap, an integer site, an integer register it flows into), a float one where a float flows in (`fed`) or, unpinned, a float use asks (`fl`), and else an integer one, so integers join among integers. Into a float register an integer flows as the narrowest float that holds it (`floatOver`, in `joined`), and a use is one of the register's own kind (`usesOf`). The solve is a least one, in stages: a register it flows into is a use of a register only once that one is something apart from it that holds its constants (`waits`), a use found late that narrows restarts the solve with it counted from the start, and registers that wait on each other give the wait up last, so no order of visiting decides a type. The meet of integer uses is the widest type each of them holds (`downOf`, `narrowest`: a `u64` and an `i32` meet at a `u16`), and a cap is one more use, of 32 bits either way. An operator of constants is a register like any other: computed in its solved type, where it wraps; only each literal has to fit (a computed `comptime_int` carries its literals as `steps`, which decide its default and what it is assignable to). Looked at alone, with nothing to type it, it is still a constant, and the place that types it checks it again as a register (`coerce`). A literal with its type written is a value, and an operator over it a register; nothing is folded before it is typed. What depends on a width (a shift's count, a zero divisor) is said only by the check at the solved type, never by a look (`provisional`). `registersOf` finds the registers of one expression tree in one walk; `checkRegister` then checks the tree at their types. While a body's types are being settled (`settleRounds`, a body with an untyped `let`), the same nodes are noted in the body's flow (`flowInto`, `declareInferred`, `flowOut`), solved together, and the body is checked again with each variable of its solved type until they agree, then once more as written. As written, each variable is a value of its type: the body's graph is solved again with each variable a typed slot (`asWritten`), and the last check reads every other register's type from that solve (`bodyTypes`); a tree outside it (a body with no untyped `let`, a look) is its own component, solved whole where it is given (`solvedAlone`, `treeSolved`), and a part of it looked at alone is the register that solve says. A generic call whose result is its type parameter is a register of the arguments given for that parameter, as an operator's value is of its operands (`passedBy`, `operandsOf`): its type parameter is that register's solved type (`inferTypeArgs` reads `treeSolved`, or solves the call alone where it is come to with no tree), so `larger(a_u8, b_u32)` is `larger(u32, ...)` and `twice(a_u8)` used as a `u32` is `twice(u32, a)`. An instance only a look or a provisional reading asked for is retracted when its body's check ends (`settlingTypes`, every body). So a program with its solved types written in is the same program. An argument whose type parameter a written type argument or another argument's type decides (`decidedBeside`) is a typed site and passes nothing through. A named and an anonymous register are the same node, so `let v = e` followed by a use of `v` means what the use of `e` does.

**`def` vs `data`:** `def` is pure compile-time substitution (scalars only). `data` embeds literals in the wasm data section and returns a pointer. `data buf = mut [0:u8; 1024]` → `*mut [1024]u8`.

**Const-by-default pointers:** `*T` is read-only, `*mut T` is writable. Same for `[]T`/`[]mut T` and `[*]T`/`[*]mut T`. Writes through const pointers are checker errors. Mutable pointers coerce to const (widening).

**Generics are substitution:** `func max(comptime T: type, a: T, b: T) -> T` is compiled once per distinct `T`. An instance is a copy of the declaration with its comptime parameters replaced, placed at private source offsets (instance `i` at `i * INSTANCE_STRIDE + original`) and checked and compiled like any function; a call of a generic is recorded as a plain call of the instance (`TypeCheckResult.calls`). The copy shares no AST node with the generic or with another instance: the tables keyed by node (`exprTypes`, `coercions`, `calls`) are per instance for that reason, and the ones still keyed by offset (binding types, literal ids, builtin-call marks) because of the private offsets. An instance must compile to the bytes of the same function written by hand, and an unused generic emits nothing: `generics.test.ts` compares whole `.wasm` files. **A generic is checked once, where it is declared:** a type parameter has one class (`comptime T: int`, AST `TypeType.class`, `ParamRT.class`; `+` between classes is a near miss, `TypeType.joined`, refused by `joinedProblem`; `num`, `int`, `float`, `eq`, `ord`, with `int`/`float` including `num`, `num` including `ord`, `ord` including `eq`: `classClosure`, `including`, `inClass` in types.ts), and in the declaration's check it is a `ParamRT` (`kind: 'param'`), opaque: only what its classes give is accepted (`paramOperands`, `castProblem`, `builtinOperandType`), a constant must fit every number type of its class (`classNumbers`), and a call site's type argument must be of the classes (`classProblem`). `checkGenericBody` runs the body as a look (`probe` with `ParamRT`s, a comptime value parameter, and a type parameter's size, as sample numbers of their own (`SAMPLES`, `sampleOf`), keeping then only errors no number decides (`NO_NUMBERS_ERRORS`) that every sample gives, and undoing what the look said in other modules (`sampledLook`)), in declaration order from `skipGenericBody`; its errors are the generic's, and its instances then say nothing more (`refusedBodies`). What depends on numbers (a range, a length, comptime arithmetic) is still checked per instance. A generic of the module that nothing instantiates is also looked at for the editor (`probeGenerics`, once every module of the program has asked for its instances): of what it records only names are kept (`onlyNames`: references, field uses and declarations; the keys it added to every other table are taken out, and what it made in any module's context, an application of a generic type, through `probeMade`), so rename finds `f(x).n` in it. A generic it calls is known by its signature, with no instance made; a generic with an `if comptime` keeps no field use from its look, as the stand-ins may pick another struct than an argument would.

**Generic types are aliases with parameters:** `func Vec(comptime T: type) -> type => (...)` is a `typefunc` symbol, and `Vec(u32)` (AST `TypeApply`) resolves to its body with the parameters replaced, wrapped in a `named` type for display only. No new `ResolvedType` kind exists, so an applied type is structurally the struct it names. A parameter `v: *Vec(T)` is matched against an argument by expanding the body (`expandTypeApply`). A type that is called (`Vec(T)(p, 0, cap)`, `T(a, b)` in an instance) is recorded in `TypeCheckResult.calls` as the `TupleExpr` of its arguments in field order. A generic type may also take comptime function parameters, `Set(K, hash, eq)`: its body does not use them, and they make the application nominal (`NamedRT.brand`, compared in `typeEquals` and `assignResult`: two applications given other functions are apart; one with none, or a plain struct, is not). Every rebuild of a `named` type passes the brand on (`named(name, type, brand)`; `optionalOf`, `unwrapOptional`, `plain` keep it). A module function an application names before the functions are collected is collected then (`collectFuncEarly`). In an instance's copy such an argument is the function given (`bindTypes`, `BOUND_FUNC_ARGS`). A generic function's comptime function parameter that a generic type of another parameter is given (`typeGivenFuncs`) is left out of the inferred form and of a method call, and is found in the argument's type (`givenFuncOf`), deciding type parameters as a written one does.

**Method calls are calls:** `x.f(a)` where `x` has no member `f` is recorded in `TypeCheckResult.calls` as the call `f(x, a)`, a `CallExpr` the checker builds with the receiver as the first argument that is not a comptime one, and then checks like any call (for a generic `f` that call is recorded as the call of an instance in turn, and codegen follows both steps). The built call starts at the method's name, not where the receiver does: the calls of a chain `a.f().g()` all start at `a`, and what is still keyed by a call's offset (a builtin's operand type, the call an instance was required from) needs an offset of its own. Members win, so whether `x.f(a)` is a method call depends on the type of `x`.

**A field knows where it is declared:** a `ResolvedField` made from source has `at` (`FieldPlace`: the file of the module that writes it and the offset of its name, a generic body's own offset in an instance), set where a struct's fields are written (`declaredField`: a `type`, a generic type's body, a function's results, a literal that makes its own struct) and kept by every copy of the field: rebuild one as `{ ...f, type }`, never `field(f.name, …)`. Parameters are no fields (`typeToFields(…, declares = false)`). The checker records, per offset, the field each place names (`usedField`: `p.x`, a pattern, `checkFieldArgs`), and gives them as `TypeCheckResult.fieldNames`, which rename lists for a field. Two structs with the same fields are two structs: their fields are apart.

**One function per name:** a name at the top of a module is one function: there is no overloading, and a second function of a name is `'hash' is already declared` at the second (`declareFunc`). The same function of another source module imported again under its name is that one again. A call names one function, so the checker never chooses among several, and a generic that needs a function per type (a set's `hash` and `eq`) takes it as a comptime function parameter. `TypeCheckResult.funcNames` gives the name of an import that has no local name that is an identifier (`%console.log`); look a function's symbol up through it (`funcNames.get(decl) ?? decl.ident`). In an instance a call of the one function of a name is checked as any call; where its arguments are refused and each of them is something by itself, what was reported is replaced by one error (`no function 'eq' accepts (u32, u32), in index_of(T = u32)`). There is no `if comptime`: `comptime` begins no expression.

**A look at a call is remembered:** what a generic's type arguments are, and what a method call's receiver is, is asked by looking at the arguments and receiver with nothing expected of them (`alone`, `fits`, `peek`), and what a look records is taken back. Looks nest, so `inferCall` keeps, for looks only, the type of a method call that checked (`settled`), the type of a call whose errors are listed (`failed`), and that a call failed where errors were not reported (`refused`). Without them each call of a chain walks every call below it again. The real check of a call is never cut short.

**Comptime function parameters are names:** `comptime before: (T, T) -> bool` is given a module-level function. The function's name is part of the instance's key (`sort<i32|ascending>`); inside the instance the parameter is a `func` symbol with `alias` set, and a call of it is recorded in `calls` as a call of the aliased function.

**Generics across modules belong to their module:** an imported generic or generic type is the exporting module's own symbol, registered under the import's name. An instance is made, checked and emitted in the module that declares the generic, whichever module asks; a call from another module is recorded as a call of the import's name plus the rest of the instance's name, which that module's `externs` (`TypeCheckResult.externs`) map to the owner's instance, and codegen gives it the owner's wasm name. `typecheckProgram` keeps every module's context: after each module it checks the instances asked of other modules where they belong (`drainLate`), to a fixpoint, and finalizes again a module that gained some. A call in an instance body is the owner module's function of the name, whichever module asked; nothing of the asking module is looked up. A function of another module reaches an instance only as a comptime function argument, which is part of the instance's key (`add<<x:i32|y:i32>|hash_cell@main|eq_cell@main>`).
