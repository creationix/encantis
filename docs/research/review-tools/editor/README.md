# editor

Sweeps of the editor features: CLI queries and the language server, at every word or offset of real files.

## enums-r6/ (rensweep2.ts, clisweep.ts, would.ts)

- `rensweep2.ts <checkout> <out.jsonl> <file>...`: for each rename target and candidate new name, asks the
  checkout's language server (`packages/lsp`) to rename; where it goes through, checks the result and
  compares its errors with the original's renamed; where the server refuses, applies the plan anyway and
  says whether the rename would have given the same, fewer or different errors. `EXTRA` adds names.
- `clisweep.ts <checkout> <file>...`: the CLI's queries at every word, in process (hover, definition,
  references, signature, rename, symbols); reports throws and out-of-range places.
- `would.ts <checkout> <list.json> <out.jsonl>`: for listed renames `[file, "line:col", newName, oldName]`
  (files relative to `$PROBES`), applies the plan and compares errors as `rensweep2.ts` does.

Commits: enums round 6, d199c02 (prev) against 32610d6 (head), main f57f815.

## nested-r9/ (lsweep.ts, qsweep.ts)

- `lsweep.ts <checkout> <out> <files...>`: through the language server, per identifier: hover, definition,
  references, highlight (and rename edits with `RENAME=1`); completion after each `.`; per file:
  diagnostics, symbols, inlay hints and semantic tokens.
- `qsweep.ts <checkout> <out.txt> <files...>`: the CLI queries per identifier start (hover, definition,
  references, rename) and per file (errors, symbols, meta symbols and hints).

Run at two commits and diff the outputs. Commits: nested functions round 9, 44d4d51 against 61841bd.

## nested-r8/renamecheck.ts

`renamecheck.ts <checkout> <file.ents> <needle[#n]> <newName>`: renames the n-th occurrence of `needle`
through the queries, writes `<file>.ren.ents`, and checks and tests both. Round 8, 7bd74c0 against 44d4d51.

## sweeps/ (tooling.ts, robust.ts)

- `tooling.ts <file.ents>...` (`ENC_HEAD`): every offset through the editor queries; nothing may throw and
  no returned place may lie outside the source. Used on `claude/generic-types` d409d92.
- `robust.ts <file.ents>...` (`ENC_HEAD`): every offset through hover, definition, references, rename and
  signature help, and buildMeta once. Used on `claude/comptime-values` f46aa1b.

wabt is not used here.
