// Dumps what the TypeScript editor modules (meta.ts, queries.ts, formatter.ts)
// say about every source file of the repository, for the Rust port to be
// compared with (`cargo run --release --example query_dump`).
//
//   bun crates/tools/query-oracle.ts [--extra <dir>] [--out <file>] [--brief]   (writes target/oracle/queries.jsonl)
//
// The fixture of `cargo test --test editor` is written with
//   bun crates/tools/query-oracle.ts --extra crates/encantis-compiler/tests/fixtures/editor --out crates/encantis-compiler/tests/fixtures/editor.jsonl --brief
//
// One JSON object a line, grouped by file, each a case the Rust side answers
// again: { file, cmd, at?, source?, out }.
//   meta        the meta.json text, as `encantis meta` writes it
//   hover, definition, references, signature, rename
//               the query's result at offset `at` (hover with its text too):
//               at every place an identifier starts and at every fifth
//               offset inside one
//   symbols     documentSymbols of the file; `workspace` for a directory
//   fmt         the formatted text
// The files are every .ents file of examples/, lib/ and the compiler's
// fixtures, and every ```ents block of spec/*.md and docs/encantis.md that
// parses as a module, each written to target/oracle/blocks; with --extra
// <dir>, the .ents files of that directory instead (queries-extra.jsonl).
// A file is checked as the CLI checks it for a query (checkedInProgram of
// packages/cli/src/cli.ts): in its program where it imports source files.
import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises'
import { basename, join, relative, resolve, sep } from 'node:path'
import { parse } from '../../packages/compiler/parser'
import { typecheck, typecheckProgram, type TypeCheckResult } from '../../packages/compiler/checker'
import { getSourceImports, loadModule } from '../../packages/compiler/loader'
import { buildMeta } from '../../packages/compiler/meta'
import { formatEncantis } from '../../packages/compiler/formatter'
import { bigintReplacer } from '../../packages/compiler/utils'
import { gotoDefinition, hover, hoverText, findReferences, documentSymbols, signatureHelp, workspaceSymbols, rename } from '../../packages/compiler/queries'
import type * as AST from '../../packages/compiler/ast'

const repo = resolve(import.meta.dir, '../..')
const extraAt = process.argv.indexOf('--extra')
const extra = extraAt >= 0 ? resolve(process.argv[extraAt + 1]) : null
const out = resolve(join(repo, 'target/oracle'))
await mkdir(out, { recursive: true })
const outAt = process.argv.indexOf('--out')
const target = outAt >= 0 ? resolve(process.argv[outAt + 1]) : join(out, extra ? 'queries-extra.jsonl' : 'queries.jsonl')
// --brief: only the answers that are one, at the places identifiers start
const brief = process.argv.includes('--brief')
// (a writer does not cut a longer file of an earlier run short)
await rm(target, { force: true })
const sink = Bun.file(target).writer()
const counts: Record<string, number> = {}
const emit = (record: Record<string, unknown>) => {
  if (brief && record.at !== undefined && record.out === null) return
  counts[record.cmd as string] = (counts[record.cmd as string] ?? 0) + 1
  // A path is written from the repository: the same wherever it is checked out
  sink.write(`${JSON.stringify(record, bigintReplacer).split(`${repo}/`).join('')}\n`)
}

// As checkedInProgram of the CLI
async function checkedInProgram(file: string, parsed: AST.Module): Promise<{ module: AST.Module; check: TypeCheckResult; sources?: Map<string, string> }> {
  if (getSourceImports(parsed, true).length > 0) {
    const load = await loadModule(file, { includeTests: true })
    const check = load.errors.length === 0 ? typecheckProgram(load.modules, load.entry.path, { includeTests: true }) : null
    const result = check?.results.get(load.entry.path)
    if (result) return { module: load.entry.module, check: result, sources: new Map([...load.modules].map(([path, loaded]) => [path, loaded.source])) }
  }
  return { module: parsed, check: typecheck(parsed) }
}

// Where the queries are asked: where an identifier starts, and every fifth
// offset inside one
function places(source: string): number[] {
  const found: number[] = []
  for (let i = 0; i < source.length; i++) {
    const inside = /[a-zA-Z0-9_-]/.test(source[i])
    const start = /[a-zA-Z_]/.test(source[i]) && (i === 0 || !/[a-zA-Z0-9_]/.test(source[i - 1]))
    if (start || (inside && i % 5 === 0 && !brief)) found.push(i)
  }
  return found
}

const tried = <T>(run: () => T): T | { threw: string } => {
  try {
    return run()
  } catch (e) {
    return { threw: String(e) }
  }
}

const dirs = extra ? [extra] : ['examples', 'lib', 'packages/compiler/tests/fixtures']
const files: string[] = []
for (const dir of dirs) {
  for (const entry of await readdir(resolve(repo, dir), { withFileTypes: true, recursive: true })) {
    if (entry.name.endsWith('.ents')) files.push(relative(repo, join(entry.parentPath, entry.name)).split(sep).join('/'))
  }
}
files.sort()

// Every ```ents block of the spec and the reference that parses as a module,
// each as a file of target/oracle/blocks, asked what any file is
if (!extra) {
  const blocks = join(out, 'blocks')
  await rm(blocks, { recursive: true, force: true })
  await mkdir(blocks, { recursive: true })
  const docs = [...(await readdir(join(repo, 'spec'))).filter(f => f.endsWith('.md')).sort().map(f => `spec/${f}`), 'docs/encantis.md']
  for (const name of docs) {
    const md = (await readFile(join(repo, name), 'utf8')).replace(/\r\n/g, '\n')
    const lines = md.split('\n')
    let open: number | null = null
    for (const [i, line] of lines.entries()) {
      if (open === null) {
        if (/^```ents\b/.test(line)) open = i + 1
      } else if (line.startsWith('```')) {
        const source = lines.slice(open, i).join('\n')
        const at = join(blocks, `${basename(name, '.md')}-${String(open).padStart(5, '0')}.ents`)
        open = null
        const parsed = tried(() => parse(source))
        if ('threw' in parsed || parsed.errors.length > 0 || !parsed.module) continue
        await writeFile(at, source)
        files.push(relative(repo, at).split(sep).join('/'))
      }
    }
  }
}

for (const file of files) {
  const abs = join(repo, file)
  const source = await readFile(abs, 'utf8')
  emit({ file, cmd: 'fmt', out: tried(() => formatEncantis(source)) })
  const parsed = parse(source, { filePath: abs })
  if (parsed.errors.length > 0 || !parsed.module) {
    emit({ file, cmd: 'parse', out: 'error' })
    continue
  }
  const { module, check, sources } = await checkedInProgram(abs, parsed.module)
  emit({ file, cmd: 'meta', out: tried(() => JSON.stringify(buildMeta(module, source, { srcPath: `file://./${basename(file)}`, checkResult: check, sources }), bigintReplacer, 2)) })
  emit({ file, cmd: 'symbols', out: tried(() => documentSymbols(source, module, check)) })
  for (const at of places(source)) {
    emit({ file, cmd: 'hover', at, out: tried(() => {
      const r = hover(source, module, check, at)
      return r && { json: r, text: hoverText(r) }
    }) })
    emit({ file, cmd: 'definition', at, out: tried(() => gotoDefinition(source, module, check, at)) })
    emit({ file, cmd: 'references', at, out: tried(() => findReferences(source, module, check, at)) })
    emit({ file, cmd: 'signature', at, out: tried(() => signatureHelp(source, module, check, at)) })
    emit({ file, cmd: 'rename', at, out: tried(() => rename(source, module, check, at)) })
  }
}

for (const dir of dirs) {
  const root = resolve(repo, dir)
  for (const query of [undefined, 'e', 'Add']) {
    emit({ file: relative(repo, root).split(sep).join('/') || root, cmd: 'workspace', query: query ?? null, out: await workspaceSymbols(root, query) })
  }
}

await sink.end()
console.log(`${Object.entries(counts).map(([cmd, n]) => `${n} ${cmd}`).join(', ')} -> ${out}`)
