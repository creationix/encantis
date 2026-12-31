// What the released formatter makes of each program, for the Rust one to be
// compared with: the programs come on standard input, a JSON object a line
// with its `id` and its `source`, and go out the same way with `formatted`.
//
//   spec --format-cases | bun crates/tools/format-oracle.ts > formatted.jsonl
//   spec --format formatted.jsonl

import { formatEncantis } from '@encantis/compiler/formatter'

const rows = (await Bun.stdin.text()).split('\n').filter(Boolean)
for (const row of rows) {
  const { id, source } = JSON.parse(row) as { id: string; source: string }
  console.log(JSON.stringify({ id, source, formatted: formatEncantis(source) }))
}
