# Spec tests

Markdown files that pin down how Encantis behaves, written as prose with examples. `bun test` runs every `*.md` here through `spec.test.ts`. The format doesn't depend on the TypeScript compiler, so another implementation (a Rust port, say) can run the same files.

## Format

Each fenced `ents` block is a test case. The text after the opening fence names the grammar rule to start parsing from (`Expr`, `FuncDecl`, ...); with no rule, the block is a whole module, which is also type-checked.

The blocks after an `ents` block, up to the next one, say what to expect:

- ` ```json ast ` : the AST the source must parse to, without source positions (`span`).
- ` ```errors ` : one line per expected parse or check error, in order. Each line only has to appear somewhere in the error's message.
- ` ```warnings ` : one line per expected warning of the checker, in the order of the source, read as the lines of ` ```errors ` are. An empty block says that there are none, and an example without one says nothing of its warnings, as most have a function that nothing uses.
- ` ```ents same-wasm ` : a second module that the source must compile to the same `.wasm` file as, byte for byte. This is how "costs nothing" is stated: a generic program next to the same program written out by hand.
- ` ```wat same-wasm ` gives the expected WebAssembly module in WAT. The runner assembles it and compares it byte for byte with the compiled source.

- ` ```wat ` : WebAssembly text that the source must compile to: some of the module's top-level forms, folded, as `encantis compile` writes them, unoptimized. A `(func $name ...)` must be the compiled function of that name, whole; any other form (an `export`, a `data`, a `global`) must be one of the module's. Unlike ` ```wat same-wasm `, which is the whole module, it shows only the forms it names. Layout and comments (`;;` and `(; ;)`) don't count, and tokens (strings, names, numbers) are compared exactly, so a page can re-indent the WAT and annotate it. Names must match, but for the source offset in the compiler's own names (`$__for_ptr_169`), which an edit above the example moves: those are compared by the order their offsets first appear in. A block with no form, an instruction outside one, a function shown twice, or tokens with no separator between them is an error, and a known bug's example has no `wat` block. This is this compiler's text: another implementation can skip these blocks, or compare them with its own WAT.

A source can be a file that others under its heading import: its first line names it, `// stats.ents`. An import finds the last source of that name above it, or a file of the repository (`"../lib/vec"`), and the source is then checked, compiled and run as the program it is the entry of: its `errors` are those of all its files, a file's before those of what imports it. A source that itself imports a file that is not there is checked alone.

A source fence may also carry the word `check-host`, after the rule if it has one (` ```ents check-host `): the module is then built as `encantis compile --check-host` builds it, checking every value the host gives where it comes in, and its `wat` blocks and tests are of that build.

An expectation block (`errors`, `warnings`, `json ast`, `ents same-wasm`, `wat same-wasm`, `wat`) belongs to the source before it under the same heading: one with no source there is an error, as a misspelt marker is.

With no `errors` block, the source must parse (and, for a module, check) without errors. Headings group cases; everything else is prose.

````md
A decimal integer literal:

```ents Expr
42
```

```json ast
{ "kind": "LiteralExpr", "value": { "kind": "int", "value": "42", "radix": 10 } }
```
````

## Known bugs

An example can state what is right where the TypeScript compiler is still wrong: its source fence carries the word `known-bug=#N`, with the issue that tracks the bug, after the rule if it has one (` ```ents known-bug=#123 `, ` ```ents Expr known-bug=#123 `). Its expectations are written as for any example: the errors it should give, the `test` blocks that should pass, or nothing when it should check.

`spec.test.ts` turns such a case round: it passes while the example fails, and fails once the example holds, with `known bug #123 is fixed: remove the marker`, so the fix takes the marker away and the example is then an ordinary one. Another implementation runs the example as any other: the Rust compiler has to pass it. The marker works in the reference and in compile regions too, where a module expected to check is also compiled and its tests run.

The issue is closed once its example is written: the example, not the issue, is what remembers the bug. Where the reference says that the compiler does otherwise (`a known bug`), it links the issue.

A bug of this compiler's own tooling, which no example can state (a rename in the editor, the instructions it chooses), is pinned the same way in the package's tests, as a `test.failing('#123: …')` in a `known bugs` group: bun passes it while it fails, and fails it once it passes.

## The language reference

The examples of [`docs/encantis.md`](../docs/encantis.md) that stand between a `<!-- spec:begin -->` line and the next `<!-- spec:end -->` line are run by the same rules, so a chapter written that way is its own test and needs no second copy here. A region opened with `<!-- spec:begin compile -->` asks for more: every module in it that is expected to check, and doesn't import another source file, is also compiled and validated as WebAssembly, and the `test` blocks it has are run. Examples outside a region are not run.

The site's guide (`learn/*.md`) and devlog (`devlog/*.md`) are read the same way: each page that has examples is one `compile` region from its title to its end, so a code block on the site is a program that compiles and whose tests pass.

The regions of the agents' guide ([`docs/agent-guide.md`](../docs/agent-guide.md)) are read the same way.

A spec file here can mark a compile region the same way (`generics.md` is one from top to bottom); its blocks outside a region are run as usual, without compiling.

A marker is a comment, which shows nowhere when it is wrong. So the runner fails on a comment that starts with `spec` and is not one of `<!-- spec:begin -->`, `<!-- spec:begin compile -->` and `<!-- spec:end -->`, and on a begin or an end without its partner.

## Updating

After a change that's meant to alter the AST, regenerate the `json ast` blocks and review the diff:

```sh
UPDATE_SPEC=1 bun test spec
```

## Files

- `syntax.md`: literals and enums, by grammar rule.
- `checks.md`: programs the checker accepts or rejects, among them two functions of one name.
- `enums.md`: enums held by value: variants and their payloads, the tag and the slots, where an enum is held, variant patterns in `if let`, `elif let` and `while let`, chains that name every variant, enums in memory (behind a pointer, as an element, in data, with addresses in their payloads), and the error for everything that is refused.
- `optionals.md`: optionals: `?Name` of what is no pointer, `none` where no optional is wanted or nothing gives it a type, `x == none` and what it resolves, and `??` and `if let` on an optional, on an index and on a range.
- `brands.md`: brands: what is a value of a brand, comparisons and what is never computed, builtins, casts, brands of a `bool`, a float, a struct, an array, an enum, a pointer and a slice, tables (`[RopeId]T`), and the names of number types with their constructors.
- `warnings.md`: what the checker warns of, and what it does not.
- `generics.md`: generic functions, generic types, comptime function parameters, method calls and the calls a generic's body makes: how they parse, what is accepted, and the error for everything that is not.

The format comes from an earlier parser experiment, kept in [`experiments/hand-written-compiler`](../experiments/hand-written-compiler).
