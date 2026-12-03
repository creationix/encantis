// What the TypeScript formatter (packages/compiler/formatter.ts) makes of every
// .ents file git tracks, for the port's formatter to be held to: the
// `formatter_is_the_typescript_one_on_the_repository` test of
// crates/encantis-compiler/tests/editor.rs.
//
//   bun crates/tools/fmt-oracle.ts [--out <file>]   (writes crates/encantis-compiler/tests/fixtures/fmt.jsonl)
//
// One JSON object a line, a file each, in the order of `git ls-files`:
// { file, sha256, out, text? }. `sha256` is the hash of the file's text (the
// test answers again only a file that is still that text), `out` the hash of
// the formatted text, or { threw } where the formatter threw, and `text` the
// formatted text where it is not the file's own, so that a difference shows.
import { createHash } from 'node:crypto'
import { readFile, writeFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { formatEncantis } from '../../packages/compiler/formatter'

const repo = resolve(import.meta.dir, '../..')
const outAt = process.argv.indexOf('--out')
const target = outAt >= 0 ? resolve(process.argv[outAt + 1]) : join(repo, 'crates/encantis-compiler/tests/fixtures/fmt.jsonl')

const sha256 = (text: string) => createHash('sha256').update(text, 'utf8').digest('hex')

const listed = Bun.spawnSync(['git', 'ls-files', '-z', '--', '*.ents'], { cwd: repo })
if (listed.exitCode !== 0) throw new Error(`git ls-files: ${listed.stderr.toString()}`)
const files = listed.stdout.toString().split('\0').filter(f => f !== '')

const lines: string[] = []
let changed = 0
for (const file of files) {
  const source = await readFile(join(repo, file), 'utf8')
  const record: Record<string, unknown> = { file, sha256: sha256(source) }
  try {
    const formatted = formatEncantis(source)
    record.out = sha256(formatted)
    if (formatted !== source) {
      record.text = formatted
      changed++
    }
  } catch (e) {
    record.out = { threw: String(e) }
  }
  lines.push(JSON.stringify(record))
}
await writeFile(target, `${lines.join('\n')}\n`)
console.log(`${files.length} files, ${changed} changed by the formatter: ${target}`)
