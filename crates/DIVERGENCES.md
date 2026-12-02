# Where the Rust port parts from the TypeScript compiler

Each entry: what TypeScript does, what the port does, and why. See `PORTING.md`.

## Checker

- **A copy of a `BoundType` keeps its resolved type.** `cloneAst` (checker.ts:13993) copies every object under a node, so where a node that already holds a `BoundType` is copied again (the body of a generic type written out by `expandTypeApply`, copied for a second application), TypeScript copies the `ResolvedType` in it part by part: the copy is another object, no longer `VOID` or `RECOVERY` by identity, and a type that refers to itself would be copied without end. `ast_any::Cloner` puts the same `Ty` in the copy.
- **A module checked alone cannot use generics of a context that is gone.** `typecheck(module, { moduleExports })` in TypeScript can be handed the exports of modules checked by earlier calls, whose generics still point at their (finished) `CheckContext`. Here a generic's owner is a `CtxId` in the `ContextTable` of the check that made it, and a context is given up when its check ends: `typecheck_program` is the way to check modules that import each other. No caller in the repository does the other.
- **`TypeCheckResult` owns its tables.** TypeScript's result shares the context's maps, and a result handed out early shows what later modules add. `typecheck_program` builds every result when the whole program is checked (`result_of`), from the tables as they are then and from what the module's last `finalize` worked out (`Finalized`), which gives the same results at the end.
