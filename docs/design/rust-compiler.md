# The compiler in Rust

**Status:** work in progress. The compiler under `crates/` grows beside the TypeScript one in `packages/`, which stays the released compiler until the Rust one passes the whole spec ([the second attempt](../../devlog/rust.md), [the rules of the rewrite](../../devlog/rewrite-rules.md), [TS-isms](ts-isms.md)). This page says how it is built and how it is checked, so that a milestone can be picked up from here.

## What it does today

Programs of numbers and booleans, and of structs, tuples and fixed arrays of them held by value, go all the way: functions, nested functions with what they capture, inline functions, method calls, named results, `def` and `global`, `let`, assignment, `if`/`elif`/`else` as statements and values, `while`, `loop`, `do`, `for i in n`, `break`/`continue`/`return` with `when`, `defer`, `assert`, inline `test` blocks with their groups and their own declarations, casts (`as`, `to`, `asbits`, `within`, `:`), the float and bit builtins, literal types and exact constants. Of the value types: `type` declarations, struct and tuple literals and constructors, fields and constant indexes, assignment to a part, patterns in `let` and in assignment, several results, globals of several registers, `.len` and `sizeof`. Everything else is one diagnostic, `X is not supported by the new compiler yet`, and no module: never a wrong answer.

Of memory: `memory` and `data` declarations with every literal form, pointers (`*T`, `*mut T`, `[*]T`, `*[!]T`) and slices, loads and stores of every type through them, fixed arrays reached where they lie, `&`, the casts of addresses, `.ptr` and `.len`, indexes that a constant or a ranged type proves, `??` on an index, ranges that are proven, and loops over elements. Not yet: range proofs from comparisons, a range that is tested where it runs, a range assigned to (a fill or a copy), views, `cstr`, data declared in a body, and an exported function that takes an address.

`cargo run --release -p encantis-tools --bin spec` prints how much of the spec passes, file by file.

## The crates

| crate | what it is |
|---|---|
| `crates/core` | The compiler: source text in, diagnostics and a wasm module out. No files, threads or clock, so it builds for `wasm32-unknown-unknown` and the editor can run it. |
| `crates/cli` | `ents`, the command line (`check`, `compile`, `wasm`, `test`), and the test runner on `wasmtime`. The binary is named `encantis` at the flip. |
| `crates/tools` | The spec runner, the ratchet, the comparison with the TypeScript compiler, the no-panic test. |

Still to come: `crates/lsp` (the language server as a value: a message in, messages out) and `crates/web` (the wasm shell for the editor).

## The passes

Each pass is a function from one value to the next. Nothing is recorded in side tables to be undone, and nothing is asked twice.

1. **Syntax** (`core::syntax`). A hand-written lexer and recursive-descent parser give one tree in arenas, with typed ids (`ExprId`, `StmtId`, `TypeId`) and a span on every node. A syntax error is the sentence the TypeScript parser gives, at the same place (`syntax::advice`). Brackets and prefixes nest at most 128 deep, and no part of the tree is more than 2000 deep, counted through the blocks and types an expression holds, so every later walk may recurse.
2. **Checking** (`core::sema`). Names are resolved, types and constants evaluated, and bodies checked, in the order the reference gives errors in: declarations, then signatures, then `def`s and globals in source order (a constant's value may call a function, and is then no constant; what a signature says is said here, where the function is written), then bodies. The result is a typed tree (`sema::hir`) in which every name is the thing it names, every implicit conversion is a node of its own, and every constant is folded. Lowering reads no type rule.
3. **Lowering** (`core::lower`). The typed tree becomes a tree of wasm instructions (`core::wasm::Instr`), folded as wasm text is. What is decided here is only which instructions say it: where a narrow integer is normalized, which form a loop takes.
4. **Writing** (`core::wasm`). `emit` writes the binary with `wasm-encoder`; `wat` prints the same tree as text in the reference's style. Labels are names in the tree and depths in the binary.

### Types and literal types

A type is an interned id (`TyId`); two types are the same type when their ids are equal. An expression's type is `Ty::Is(type)` or `Ty::Lit(values)`: a literal type keeps every value it can be, of one kind, until it meets a concrete type (reference 3.3). The three rules are three functions: `settle` (a literal takes the type it meets, and every step of it has to fit), `arithmetic`/`agree_set` (operands agree on one of their types by widening, never on a third), and `coerce` (a destination only widens). A constant does not wrap: `fold` computes exactly and refuses what does not fit.

### Narrow integers

An integer narrower than 32 bits lives in an `i32`. A variable holds it as the number it is; inside an expression its high bits may be stale. Lowering returns each instruction with whether its value is normalized, and normalizes only where the high bits are read (reference 9.3): division, comparison, a shift right, widening, a call, a stored value.

### Definite assignment

The checker carries, through each body, which locals are assigned (`state`; `None` where control does not reach). A condition gives two states, one where it is true and one where it is false (`branches`), so that `&&`, `||`, `!`, `when` and `assert` each say what holds after them.

### Functions in functions

A nested function is a function of the module, named `parent.name` and written right after its parent (`sema::nested`). What it reads of its parent's variables it is passed, after its own parameters, and what it writes it gives back, after its own result, in the order the parent declares them; the caller sets them from the results. So a capture is two wasm values and no memory. Each function being checked has its own context (`FuncCx`), and the functions around it wait in a stack (`outer`), which is where a name that is not the function's own is looked up and marked captured.

A `test` is checked the same way: a test is a function, a group of tests is a context whose statements are never run, and what a group declares is seen by the tests in it. The tests of a module run on one instance, in the order written (reference 12.3).

### Inline functions

A call of an inline function is its body where the call is (`FuncLower::put_in`): the arguments go into locals of the caller, one for each parameter, in order, and the body's variables are locals of the caller too. The body is in a block only where a `return` before its end has to leave it. An inline function is a function of the module only where it is exported.

### The order of a function's locals

Bytes are compared with the TypeScript compiler's, so the order of locals is part of the output and has one rule. Parameters first, with what a nested function captures. Then what the source declares, in the order a walk of the body finds it: a `let`'s variable and then what its value keeps, a loop's count and then its variable, a named result where it is first assigned. The locals of an inlined call go where a `let` written at the call would be declared. Last the compiler's own, in the order made, and a counted loop's body is written before its count. A local nothing uses is not declared, unless the source declares it.

### Values in registers

A struct, a tuple and a fixed array held by value are no object: each is its registers, one wasm value for each number in it, in the order its type writes them. There is no memory and no pointer in any of it, and the passes share one picture of it.

**The type.** `TyKind` has three kinds with parts: `Tuple` (fields, each with an optional name), `Array` (a length and an element) and `Named` (a declared name over another type). All are interned, so two types are one type when their ids are equal, and what is asked of a type often is computed once, when it is interned (`Facts`): how many registers it has, its size in memory, the type without its names (`plain`), whether it can be held at all. A `type` declaration that names itself by value is refused where it is declared, so a walk of a type ends. A named type is the type it names for every question but its name: `kind()` sees through it. `val_types(ty)` gives the wasm types of the registers, in order, and is the one place that order is decided.

**Literal types inside.** A literal that is not yet a type (`1`, `2.5`) inside a struct or array literal stays one: `(1, 2.5)` has the type `(int(1), float(2.5))`, whose leaves are `TyKind::Lit`. Such a type is `literal`, and a value of it is open. An open value takes the type of the place it meets, part by part (`Checker::follow`): each leaf is settled against the type at its place, with the error at the leaf. Only what is written out is open (a literal, a repeat, an `if` with an open branch, a part of an open value); a value given a type, by `v: T` or by `as`, is closed (`Convert` over it), and from there on it is assigned whole, as any variable is. Where nothing gives a type, each leaf takes its default.

**The typed tree.** Five forms carry all of it:

- `Tuple { parts, order, literal }` makes a value from its parts. `parts` are in the order written, which is the order they run in; `order` says which part is which field where a literal names its fields in another order than the type; `literal` keeps the names a literal was written with, which a constructor's value has none of.
- `Repeat(element, n)` is `[v; n]`: the element once, as often as the length.
- `Part { of, index }` is a field or an element at a constant index. It holds the index, not registers: lowering asks the type where the part's registers are.
- `Stmt::Set(Target, value)` assigns to a place, and a place is a variable or a global with a run of its registers (`Target { root, first, count }`), so `r.origin.x = 1` is one `local.set`.
- `Stmt::Unpack(takers, value)` is a pattern: the value once, and for each run of its registers a taker, which drops them or sets a place, widening on the way where the place is wider.

A function's result of several registers is a tuple like any other, and a function has one result type. Named results are locals that are read at each `return`. A `return` gives them by position, with the names the value itself writes: `return (hi: a, lo: b)` is checked by name and `return pair()` by position.

**Lowering.** A variable of the typed tree is a run of wasm locals, one for each register, named `name_field` as the reference names them (`point_x`, `rect_origin_x`, `a_0`). An expression gives a list of instructions, one for each register (`FuncLower::values`), and where it gives its registers in one instruction (a call, an `if`) that instruction leaves them all, which `Instr::Seq(n, ..)` and the result types of `Block`, `If` and `Chain` say. A place is set part by part where each part can be computed alone, and all at once from the stack, last register first, where it cannot: a call's results, or a value whose later part reads what an earlier part sets (`(a, b) = (b, a)`). A global of several registers is a wasm global for each, exported as `name_field`. A block that gives several values needs a function type of its own, which the writer adds after the type of the function it is in.

**Locals of the same name.** Two variables of one name and one wasm type that never live at once (two `let`s in two blocks) are one wasm local, as the TypeScript compiler has it: the local is claimed by its generated name and what owns it (`Claims`). A variable a nested function captures, and one whose registers would meet another variable's by name alone (`a_b` and `a.b`), keeps its own. `let _ = v` declares nothing, and a loop's `_` is a variable of its own (`Local.alone`): no name keeps two of them apart.

Sharing is sound by what the checker refuses, not by the programs tried. Two variables share a local only if they have one name in one wasm function, and the checker refuses a name declared where it is still in scope: in a block inside, as a loop's variable, in a pattern, as a nested function's parameter or variable, or as a named result. So the scopes of two variables of one name do not overlap, and a scope is a block: when the second is declared the first can no longer be read. Nothing reads a variable before it is assigned on that path (definite assignment), so the second never reads what the first left, also in a loop that comes round again. What is in flight between them is on the wasm stack or in a local of the compiler's own, which has a name no variable has. A deferred call runs where its block is left, when the variables declared after it in the block are still that block's own. A nested function is a wasm function of its own: what it captures comes as parameters and goes back as results, and a captured variable shares with none. An inline body that is put in gets locals of its own for each call (`put_in`), claimed under the call and not under the names the body uses.

**What a function may hold.** Wasm bounds what one function has, so the checker counts (`sema::size`): the registers of each variable where it is declared, and of each value as often as the source writes it out, in source order, and the first one past 50000 is where the error is. A block gives back at most 1000, and so does a function, with what a nested function captures counted in. The module has its own bounds on globals and exports. It is one count, in one place, of a function that has no other error. It walks the syntax, because the reference counts code as it is written: a `def`'s value at each use, a deferred call at each way out after it, an operation on typed constants with its operands though one constant is written for it. Two things the syntax does not say are looked up. What the checker saw of an expression where it inferred it (`Checker::seen`) says how many registers it is and whether it was a number with no type yet. What the typed tree has where the expression stands (`Finals`, made in one walk of the tree for a function) says the type it has in the end and whether it is one constant there. The count takes an expression for one number, with nothing in it to count, only where both say so: it had no type of its own and the tree has a constant in its place, or nothing. So what the count leaves out is what lowering writes one constant for, and no belief of the count's own decides it: a part of a literal that computes the literal is counted with it (`([0:u8; 100000], 1).1`), and a part of a literal of numbers alone is its number in the tree too. A value a `let` holds is counted as its variable, which the type's own limit of 65536 parts bounds, inferred or written. What a signature takes and gives back is counted where the signature is resolved, with the type that knows its registers, so 1001 parameters are refused whether they are 1001 names or one `[1001]u8`.

**Numbers that are known.** `sizeof(T)` and the `.len` of a fixed array are known when the program is compiled, and so is what is computed from them and from constants. The TypeScript compiler writes such an operation out (`sizeof(T) + 1` is an addition in the module) but knows its number: it is a length, a repeat count and a constant index, and it has to fit its type like any constant. So the typed tree keeps both. `sizeof(T)` and the `.len` of a variable or of a part of one are `Size(n)`. An operation whose operands are all known, and not all plain constants, is `Known { number, idle, of }`: the number, and the operation as written, which is what lowering emits. Plain constants fold to one `Const` as before, and so do `min`, `max` and `abs` of numbers nothing runs for. `Expr::known()` gives the number of any of these, and `number()` only where nothing runs for it; `h().len` is `After(h(), n)`, known but not idle, so it is checked for fitting and is no length. The `.len` of a part of a variable is known as the variable's own is, as the reference has it, where the TypeScript compiler knows only the variable's: `t.a[t.a.len - 1]` is an element here and a dynamic index there. Lowering has one rule for what the TypeScript compiler folds on the way: a 32-bit constant extended to 64 bits is the 64-bit constant, and a loop's count whose code is one constant above 0 needs no local and no guard.

**One name for a global's registers.** `Types::global_names` gives the names of a global's wasm globals and of its exports: the name itself for one register, whatever the type, and `name_field` for more. The check for export names and lowering both ask it.

**A name declared again.** The second declaration is refused and is the variable from there on, so what follows is checked against the type the programmer last wrote; the error names what had the name first (`Binding.first`). A `def`'s name stays its value.

**What is refused whole.** An expression with a part that is refused is refused whole, and says nothing more. The TypeScript compiler goes on with a type of its own for the part and may say a second error from it (`let o: u8 = [1, 2.5]` says that the literals do not mix, and then that `[2]i32` is no `u8`). The Rust compiler says the first alone.

### Memory

A pointer is a number, and what it points to lies in the wasm memory. Nothing of that is an object in the compiler either: a pointer type is a type like the others, a place in memory is a node of the typed tree, and the data section is laid out by a pass of its own.

**The types.** `TyKind` has four kinds for addresses: `Pointer { mutable, to }` (`*T`, `*mut T`), `Many { mutable, to }` (`[*]T`), `Terminated { elem }` (`*[!]T`, read-only) and `Slice { mutable, of }` (`[]T`). The first three are one `i32` register and 4 bytes in memory. A slice is two registers, its address and its length, and 8 bytes in memory: its first part has the type of its many-pointer, which is interned with it, so `.ptr` and `.len` are parts 0 and 1 of the value, as a field of a tuple is. The facts of a type say which it is (`is_address` for one register, `is_pointer` with the slices), what it points to, and the length a `*[N]T` has. A declared type that names itself through a pointer (`type Node = (next: *Node, v: u32)`) is resolved once: while it is, its name behind a pointer is a stand-in (`TyKind::Rec`), which the declaration replaces when it is done, so no walk of a type follows a pointer back into itself. A type that holds the stand-in by value is `open`: nothing is known of its size, and what asks for it waits (the checks of a sequence's elements) or says that it is not supported.

**A place in memory.** `At { address, offset, element }` is the place `offset` bytes on from an address, of the type the node has. Read, it is its value; given to `&`, it is its address; on the left of an assignment, it is what `Stmt::Store(place, value)` writes. A field of a place is the place of the field, at its offset in the layout, and an element at a constant index is the same, so `p.rows[2].x` is one `At` with one offset and no arithmetic. An index that runs moves the address (`Move { base, index, size }`), and `&p.x` is `Offset { base, offset }`, which wraps as an addition does where a load's offset would trap. A fixed array that lies in memory is never loaded to be indexed, ranged or looped over: it is the `*[N]T` it is there (`Checker::address_of`, `Checker::sequence`). In a compound assignment the value the place holds is `Stored`, so the address is computed once.

**Loads and stores are one rule.** A type's registers are in the order the type writes them, and its layout gives each an offset. A load of a value is a load for each register at its offset (`FuncLower::load`), and a store is a store for each, in the same order, so a struct, a tuple, an array and a slice need no rule of their own. An address that is more than a plain read is kept in a local, once, before the value is computed, and a value of several registers that arrives in one piece (a call) is kept in locals for the stores.

**Data.** The checker gives each literal that lies in memory a `Datum`: its bytes as a small tree (`Lay`: bytes, zeros, a sequence, a repeat, the address of another datum), its alignment, and its turn among the data (`order`). A `data` declaration is one, a string is one, and so is a literal after `&`, which is `Data(id)` in the typed tree where its parts are constants and `Cell { data, stores }` where some are computed: the cell is laid out with zeros there, and the stores run where the `&` does. `core::data` is the pass from the checked program to the segments: it gives every datum that is used an address, from 8 up (address 0 is no place), each at the next address its alignment allows, in the order of the turns, with what a datum names laid out before it; data placed with `@` keeps its address and the rest goes around it; zeros at the end of a segment are left out. A repeat is never written out to be measured, so a block of 4000000 zeros costs nothing. Lowering reads addresses from the layout and nothing else. The limits of the data (reference 2.12) are said there too, each at the literal it is of: first every literal that alone is more than a module's data can be, and where none is, the one that takes all of the data over, counted from address 8.

**The order of data** is the TypeScript compiler's, which lays a literal out when it meets the type of its place. A datum takes its turn where it is made, a string takes a new turn when it meets a type (`string_met`), and what was given no type takes its turn where its function, its test or its declaration ends (`settle_data`): the addresses of literals first, an outer one before those written in it, then the strings.

**Slices.** A slice value is a variable of two registers, a place, a call, or `Tuple { parts: [address, length] }` of a slice type: there is no node for making one. A pointer to an array given where a slice is wanted is that tuple with the length of its type (`Checker::sliced`), and a string is the address of its bytes with their count. An array literal is laid out in memory only where the source says so with `&`, or inside a literal that is laid out.

**Lengths.** The `.len` of a `*[N]T` is the number its type gives, as an array's is (Numbers that are known): `Size(N)` of a variable or a part of one, and `After(address, Size(N))` of any other address, which is known and no constant, since the address has to be computed. The address of data is known as it stands, so the length of a `data` or of a string is a constant, and so is the length of a range of it with constant bounds (`table[1..3].len`). A `def` that reads such a length is the number alone: the literal is looked at for it and is not laid out, where the same expression in a function lays it out, as the TypeScript compiler does. The length of a slice is its second register, which is a constant where the slice is `data` written as one: an index or a range that a constant or a ranged type keeps below it is in range, as on a `*[N]T`.

**Indexes, and where a check is asked for.** `Checker::indexed` gives the element at an index, or says that nothing proves the index (`Indexed::Unproven`). Whether an index is in range is asked in one place, `index_proven`, which today knows a number that nothing runs for (`Expr::number`) and the most a ranged type holds, and a range's bounds in one place beside it, `range_proven`. An index that is not proven is an error where it is read or written alone, and `xs[i] ?? v` makes it `Checked { of, index, len, size, fallback }`: the node that compares the index with the length where the program runs. A proven range is `Range { of, start, end, len, size }`, the slice from the address plus the bytes of the start, with the end minus the start as its length. A constant index or start of an unsigned type is the number its bits are, so the bytes it is on from the address are one constant that wraps at 32 bits; a negative constant of a signed type is multiplied where the program runs, as the TypeScript compiler writes it. The range proofs of the next stage change what those two functions answer, and nothing else.

**Loops over elements.** `Stmt::Each` is a pass for each element of a slice, a `*[N]T` or a `*[!]T`. Lowering picks the form: a pointer that walks to an end address, a count of elements left, a test of each element for the zero that ends the array, or, where the source asks for an index, the count loop over it. The loop's own locals are named after where the statement starts, as the TypeScript compiler names them.

**Copies.** A variable that a `let` or a loop gives a struct or an array out of memory holds a copy, and the checker remembers what of (`Copied`). An error that refuses the copy where an address was meant says how to write the address: `q is a copy of p[1]; for its address, write let q = &p[1]`.

### What is not supported yet

`Diagnostic` has three severities: an error, a warning, and `Unsupported`. A program with an `Unsupported` diagnostic builds no module. A check that a later milestone decides is `Unsupported` where it would otherwise be an error the TypeScript compiler does not give: an integer narrowing that a range proof may accept, for one.

## How it is checked

- **The spec.** `crates/tools` reads the cases the TypeScript spec runner reads (`spec/*.md` and the marked regions of the reference, the tutorial and the devlog) and holds each to its expectation: the errors, in order; valid wasm; `same-wasm` twins byte for byte; every `test` run.
- **The ratchet.** `crates/tools/passing.txt` lists the cases that pass, each by its file and a hash of its source. `cargo test` fails when one of them stops passing. An example that is edited is a new case under a new key, so the test also counts: a file never has fewer passing cases than the list has for it. `spec --update` rewrites the list when more pass, or when a case is taken out on purpose, and the list's diff shows what it loses.
- **The TypeScript compiler.** `spec --cases | bun crates/tools/oracle.ts > oracle.jsonl` asks the TypeScript compiler about every case, and `spec --diff oracle.jsonl` compares: the same errors, at the same places, and for a module that builds, the same bytes. A difference is a bug of the Rust compiler or a decision; a decision is listed in `crates/tools/differs.txt` with why, and anything else fails CI.
- **Bad input.** `no_text_panics` feeds every case cut short and spliced, and programs nested as deep as text allows, through the whole compiler: an error, never a panic.
- **Syntax errors.** `spec --syntax oracle.jsonl` compares what both parsers say of every case: both read it, or both refuse it with the same sentence at the same place. Both comparisons fail on a case the oracle has no answer for, so one that is cut short or that the TypeScript compiler threw on does not pass for the same.
- **Limits.** `crates/tools/tests/limits.rs` holds each limit the compiler sets at its edge.

Heavy runs (a full build, the tests, the comparison) are made on a build machine, not on a laptop: the first build compiles `wasmtime`.

## Decisions

- **The binary is written directly.** There is no text stage and no assembler, so the limits that were wabt's are gone ([TS-isms 1](ts-isms.md)). One guard is left: a function's `if`s, `block`s and `loop`s nest at most 10000 deep.
- **A chain of `elif`s is one node.** `Instr::Chain` holds its tests in a row and is written as `if`s in `else`s in a loop, so a chain's length costs the compiler no stack and has one form.
- **The compiler's own locals are named by order**, `$__tmp_0`, `$__tmp_1`, after the locals the source declares ([TS-isms 2](ts-isms.md)).
- **No optimizer of its own.** The plain output is what a hand-writer emits. `-O` and `--release` stay binaryen's, added with the command parity milestone.
- **`wasmtime` runs the tests**, on one instance as the reference says, with a fuel bound for each test.
- **The compiler is given its stack.** It walks a program as deep as the program nests, 2000 at most, and needs under a tenth of `encantis_core::STACK` (64 MiB) for that built optimized, and under half built without. The core starts no thread, so what runs it gives it a thread of that size (`encantis_cli::with_stack`), or a wasm stack of it: the stack a system starts a program with, as little as 1 MiB, does not matter.
- **An error in a `def`'s value is said once**, where the `def` is. The TypeScript compiler puts the value in at each use and says the error again there.
- **A constant converted to another type is one constant**, however the conversion is written. `(0.1:f32):f64` is `(f64.const 0.10000000149011612)`, as `(0.1:f32) to f64` is in both compilers and as `(5:i32):i64` is `(i64.const 5)`. The TypeScript compiler writes the widening of a float constant that a type annotation asks for as `(f64.promote_f32 (f32.const ...))`.
- **A loop owns its condition and its count**: a `break` there leaves the loop, and a `continue` in a count computes the count again.

## Milestones

1. This page, the crates, CI, the spec runner, the comparison, the no-panic test.
2. Scalars, functions, control flow, exact constants, inline tests.
3. Value types in registers: structs, tuples, fixed arrays, operand-driven inference over them.
4. Memory: pointers, slices, data layout, arrays through their address, range proofs.
5. Enums, optionals, brands.
6. Generics and generic types, checked once.
7. Modules, the host contract, `export def`.
8. Command parity: `wasm -O`, `--release`, sizes, source maps, `fmt`, `lib`; the corpus games build and pass.
9. The language server and the extension, desktop and web, on the wasm core.
10. The flip: release from Rust, repin goldens and `wat` blocks, freeze the TypeScript compiler as an oracle.
