# Where the Rust port parts from the TypeScript compiler

Each entry: what TypeScript does, what the port does, and why. See `PORTING.md`.

## Parser

- **Defs do not leak from one parse into the next.** TypeScript keeps the defs it puts in for their names (`currentDefs` in `encantis-actions.ts`) in a variable of the module, and empties it only when it builds a `Module`. A parse from another start rule (`Expr`, `FuncDecl`, ...) therefore puts in the defs of whatever module the process parsed last, and adds its own to them. The port starts every parse without defs. `crates/tools/parser-oracle.ts` parses an empty module before each case so that the TypeScript side starts without them too.
- **What another start rule gives is in `ParseResult::node`.** TypeScript returns whatever the rule's action gives (a node, a name, a list) in `module`; the port has `module: Option<Module>` for the default rule and `node: Option<parser::Node>` for any other. `ast_json::node_to_json` writes it as `JSON.stringify` would the TypeScript value.
- **A start rule the grammar does not have is an error in the result**, with Ohm's message (`Rule X is not declared in grammar Encantis`), where TypeScript's `parse` throws.
- **`nested too deeply to parse` is never reported.** It is TypeScript's answer to a JavaScript stack that ran out (`RangeError`) in a source that `MAX_NESTING` let through. The port cannot catch a stack overflow; the parser needs about 2 MB of stack for a source that nests `MAX_NESTING` deep, and whoever calls it gives it that (the CLI's thread).
- **`letter` is the Unicode of the `unicode-general-category` crate** (`Ll`, `Lu`, `Lt`, `Lm`, `Lo`), where Ohm asks the JavaScript engine's `\p{..}`. The two differ only for characters one of them is too old to know.
- **The order of `mut` and `dataId` in the JSON** of a literal that has both is worked out from the module's `def_uses` (`ast_json.rs`, `data_id_first`), since the AST does not keep the order properties were written in. It is TypeScript's for a module; for a parse from another start rule, which has no `def_uses`, `mut` is always first. Only the order of the two keys is concerned.
