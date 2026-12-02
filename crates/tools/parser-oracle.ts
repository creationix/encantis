// Compares the Rust parser with the TypeScript one, which is the oracle.
//
//   bun crates/tools/parser-oracle.ts [out-dir] [extra-cases.json]
//
// The cases are every .ents file under examples/, lib/,
// packages/compiler/tests/fixtures/ and packages/compiler/__fixtures__/, and
// every ```ents block of spec/*.md and docs/encantis.md (all of them, those
// expected to fail too), parsed from the rule its fence names. Each is parsed
// by packages/compiler/parser.ts in this process and by the Rust example
// `ast_dump --batch`; the two results must be the same JSON: the AST with its
// spans in the order TypeScript writes its properties, or the errors
// (message, short message, span, expected).
//
// extra-cases.json adds cases of its own: [{ "name", "rule"?, "source" }].

import { mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { parse } from '../../packages/compiler/parser'
import { bigintReplacer } from '../../packages/compiler/utils'

const root = join(import.meta.dir, '../..')
const out = process.argv[2] ?? join(root, 'target/parser-oracle')

type Case = { id: string; name: string; rule: string | null; source: string }
const cases: Case[] = []
const add = (name: string, rule: string | null, source: string) => cases.push({ id: String(cases.length).padStart(5, '0'), name, rule, source })

function walk(dir: string) {
  let entries: string[]
  try {
    entries = readdirSync(dir).sort()
  } catch {
    return
  }
  for (const entry of entries) {
    const path = join(dir, entry)
    if (statSync(path).isDirectory()) walk(path)
    else if (entry.endsWith('.ents')) add(relative(root, path), null, readFileSync(path, 'utf8'))
  }
}
for (const dir of ['examples', 'lib', 'packages/compiler/tests/fixtures', 'packages/compiler/__fixtures__']) walk(join(root, dir))

const specs = readdirSync(join(root, 'spec'))
  .filter((f) => f.endsWith('.md'))
  .sort()
  .map((f) => `spec/${f}`)
for (const file of [...specs, 'docs/encantis.md']) {
  const lines = readFileSync(join(root, file), 'utf8').replace(/\r\n/g, '\n').split('\n')
  // A block of another language is opened only to find where it closes.
  let open: { ents: boolean; meta: string; line: number; text: string[] } | null = null
  lines.forEach((line, i) => {
    if (open) {
      if (line.startsWith('```')) {
        const rule = open.meta === '' || open.meta === 'same-wasm' ? null : open.meta
        if (open.ents) add(`${file}:${open.line}`, rule, open.text.join('\n'))
        open = null
      } else open.text.push(line)
    } else {
      const fence = /^```(\S*)\s*(.*)$/.exec(line)
      if (fence) open = { ents: fence[1] === 'ents', meta: fence[2].trim(), line: i + 1, text: [] }
    }
  })
}
if (process.argv[3]) {
  for (const extra of JSON.parse(readFileSync(process.argv[3], 'utf8'))) add(`extra: ${extra.name}`, extra.rule ?? null, extra.source)
}

rmSync(out, { recursive: true, force: true })
for (const sub of ['cases', 'ts', 'rs']) mkdirSync(join(out, sub), { recursive: true })
writeFileSync(join(out, 'manifest.json'), JSON.stringify(cases.map(({ id, name, rule }) => ({ id, name, rule }))))

const tsResults = new Map<string, string>()
for (const c of cases) {
  writeFileSync(join(out, 'cases', `${c.id}.ents`), c.source)
  // The defs the actions know are kept from one parse to the next, and only
  // a parse of a module starts without them: start every case without.
  parse('')
  let text: string
  try {
    const result = parse(c.source, c.rule ? { startRule: c.rule } : {})
    text = JSON.stringify({ ast: result.module ?? null, errors: result.errors }, bigintReplacer)
  } catch (e) {
    text = JSON.stringify({ ast: null, errors: [], threw: String(e) })
  }
  tsResults.set(c.id, text)
  writeFileSync(join(out, 'ts', `${c.id}.json`), text)
}

const build = Bun.spawnSync(['cargo', 'run', '--release', '-q', '-p', 'encantis-compiler', '--example', 'ast_dump', '--', '--batch', out], {
  cwd: root,
  stdio: ['ignore', 'inherit', 'inherit'],
})
if (build.exitCode !== 0) process.exit(build.exitCode ?? 1)

// The same value with its properties in one order, to tell a difference in
// order from a difference in what is there
const sorted = (v: any): any =>
  Array.isArray(v)
    ? v.map(sorted)
    : v && typeof v === 'object'
      ? Object.fromEntries(
          Object.keys(v)
            .sort()
            .map((k) => [k, sorted(v[k])]),
        )
      : v

const count = { cases: 0, parsed: 0, sameAst: 0, sameAstButOrder: 0, differentAst: 0, failed: 0, sameError: 0, samePlace: 0, differentError: 0, classified: 0 }
const report: string[] = []
for (const c of cases) {
  count.cases++
  const ts = JSON.parse(tsResults.get(c.id) as string)
  let rs: any
  try {
    rs = JSON.parse(readFileSync(join(out, 'rs', `${c.id}.json`), 'utf8'))
  } catch {
    rs = { ast: null, errors: [], missing: true }
  }
  const label = `${c.id} ${c.name}${c.rule ? ` (${c.rule})` : ''}`
  const tsFailed = ts.errors.length > 0 || !!ts.threw
  const rsFailed = rs.errors.length > 0 || !!rs.missing
  if (tsFailed !== rsFailed) {
    count.classified++
    report.push(
      `CLASSIFIED DIFFERENTLY ${label}: ts ${tsFailed ? `fails: ${ts.errors[0]?.shortMessage ?? ts.threw}` : 'parses'}, rust ${rsFailed ? `fails: ${rs.errors[0]?.shortMessage}` : 'parses'}`,
    )
  } else if (!tsFailed) {
    count.parsed++
    if (JSON.stringify(ts.ast) === JSON.stringify(rs.ast)) count.sameAst++
    else if (JSON.stringify(sorted(ts.ast)) === JSON.stringify(sorted(rs.ast))) {
      count.sameAstButOrder++
      report.push(`AST IN ANOTHER ORDER ${label}`)
    } else {
      count.differentAst++
      report.push(`DIFFERENT AST ${label}`)
    }
  } else {
    count.failed++
    if (JSON.stringify(ts.errors) === JSON.stringify(rs.errors)) count.sameError++
    else if (ts.errors.length === rs.errors.length && ts.errors.every((e: any, i: number) => JSON.stringify(e.span) === JSON.stringify(rs.errors[i].span))) {
      count.samePlace++
      report.push(`SAME PLACE, DIFFERENT MESSAGE ${label}\n  ts:   ${ts.errors[0].shortMessage}\n  rust: ${rs.errors[0].shortMessage}`)
    } else {
      count.differentError++
      report.push(
        `DIFFERENT ERROR ${label}\n  ts:   ${JSON.stringify(ts.errors[0]?.span)} ${ts.errors[0]?.shortMessage ?? ts.threw}\n  rust: ${JSON.stringify(rs.errors[0]?.span)} ${rs.errors[0]?.shortMessage}`,
      )
    }
  }
}
for (const line of report) console.log(line)
console.log(
  [
    `${count.cases} cases`,
    `${count.parsed} parse in TypeScript: ${count.sameAst} identical ASTs, ${count.sameAstButOrder} identical but for the order of properties, ${count.differentAst} different`,
    `${count.failed} fail in TypeScript: ${count.sameError} identical errors, ${count.samePlace} at the same place with another message, ${count.differentError} different`,
    `${count.classified} parse in one and fail in the other`,
  ].join('\n'),
)
const ok = count.sameAst === count.parsed && count.sameError === count.failed && count.classified === 0
process.exit(ok ? 0 : 1)
