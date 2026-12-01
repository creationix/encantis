# checker

Probe generators and batch checkers for what the checker accepts, refuses and says.

## enums-r6/ (genlo.py, genrt.py, batch.ts, cmp.py, cmplo.py)

- `genlo.py <out> <oracle>`: left-out enum variants in every position (array lengths, repeat counts,
  comptime arguments, def initializers, data sizes) combined with other errors; the oracle copies use the
  variants' numbers instead.
- `genrt.py <out> <oracle>`: run-time values given for a comptime value parameter, positions times
  expressions; the oracle puts the same expression in a plain let.
- `batch.ts <out.jsonl> <checkout|main> <file>...`: checks each file at a checkout (with tests) and
  compiles it when it checks; one JSON line per file (`main` means `$MAIN`).
- `cmp.py a.jsonl b.jsonl [--all]`: files whose results differ; `cmplo.py old new oracle`: each case at
  old and new against the oracle.

Commits: enums round 6, d199c02 against 32610d6, main f57f815.

## nested-r9/ (gen.py, genref.py, cmp.ts, diag.ts)

- `gen.py [outdir=gen]`: probes in which a test takes the name `f` over and `f` is then used somewhere.
- `genref.py [outdir=ref]`: refused test functions and imports, and uses of the name.
- `cmp.ts <checkout> <file.ents>...`: per file, errors and warnings (tests included), the test run, and a
  hash of the test build's and the plain build's WAT.
- `diag.ts <checkout> <file.ents>...`: errors and warnings only.

Commits: nested functions round 9, 44d4d51 against 61841bd, main f57f815.

## robustness/ (sweep.ts, edit-fuzz.ts)

- `sweep.ts <checkout> <rounds> <seed> <outDir> <file.ents>...`: ill-typed (and still well-typed) variants
  of real sources made by random small edits; whatever still parses must check without throwing, and
  buildMeta and every query (hover, definition, references, rename, signature, symbols) must not throw.
  Used on the stacked levels 3 and 4 (see `semantics/README.md`).
- `edit-fuzz.ts <rounds> <file.ents>...` (`ENC_HEAD`): random edits of generic sources (swap identifiers,
  drop an argument, change a type name, delete a line, duplicate a call); what checks must compile and
  validate, buildMeta and hover must not throw. Used on `claude/generic-types` d409d92.

Seeds and round counts of individual runs unknown. wabt 1.0.39.
