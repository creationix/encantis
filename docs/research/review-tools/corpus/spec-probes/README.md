# spec-probes

Probes the reference's area agents wrote while auditing each chapter against the compiler (the
`claude/spec-complete` work of 19 November 2026, base 06b0c85): one folder per area (`comptime`, `control`,
`decls`, `exprs`, `lex`, `memory`, `modgen`, `types`, `values`, `whole`), with `p/` or `probes/` (one program
per sentence or rule checked), `bugs/` (compiler bugs found), and `ex/`, `g/`, `gm/`, `s/`, `libprobe/`
(examples and generic or module probes). `types/probes/*.list` and `hb.mjs` drive the import probes.

    ENCANTIS=<checkout> ./run.sh check|test|wasm|compile <file.ents>
    ENCANTIS=<checkout> ./call.sh <file.ents> "f(1, 2)" ...     # build, then call exports

Area checkouts were at: comptime 297c05e, control 215aebc, decls 04420c2, exprs ed4dd6b, lex 959de43,
memory 52d0afc, modgen 9b52689, types 9844358, values 872a793, whole 9e9c141.

Left out: the chapter drafts (`.md`), edit scripts, and compiled `.wasm`/`.wat` files.
