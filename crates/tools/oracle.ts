// Dumps what the TypeScript compiler says about every spec block and every
// source file of the repository, for the Rust port to be compared with.
//
//   bun crates/tools/oracle.ts [--extra <dir>]     (writes target/oracle)
//
// spec.json: every source block of spec/*.md and of the marked regions of
// docs/encantis.md, with its expectation blocks and the compiler's parse
// errors, check errors (offset, message, notes) and, where it checks and
// imports no source file, its WAT and the WAT of its test build.
// files.json: every .ents file of examples/, lib/ and the fixtures, loaded
// as a program: load errors, check errors, WAT, the sha256 of its wasm.
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises'
import { join, relative, resolve, sep } from 'node:path'
import { parse } from '../../packages/compiler/parser'
import { typecheck, typecheckProgram } from '../../packages/compiler/checker'
import { moduleToWat, programToWat, programToWatWithTests } from '../../packages/compiler/codegen'
import { isSourceImport, loadModule } from '../../packages/compiler/loader'
import { wasmOfWat } from '../../packages/compiler/test-utils'

const repo = resolve(import.meta.dir, '../..')
// --extra <dir>: only the .ents files of <dir> (another checkout, say), as
// programs, written to extra.json with their paths as given
const extraAt = process.argv.indexOf('--extra')
const extra = extraAt >= 0 ? resolve(process.argv[extraAt + 1]) : null
const out = resolve(join(repo, 'target/oracle'))
await mkdir(out, { recursive: true })

type Block = { lang: string; meta: string; content: string; line: number; compile: boolean }

// As readSpec of spec/spec.test.ts
function readSpec(md: string, regionsOnly: boolean): Block[] {
  const blocks: Block[] = []
  const lines = md.split('\n')
  let offset = 0
  let open: { lang: string; meta: string; start: number; line: number; compile: boolean } | null = null
  let region: { compile: boolean } | null = null
  lines.forEach((line, i) => {
    const lineEnd = offset + line.length + 1
    const fence = /^```(\S*)\s*(.*)$/.exec(line)
    if (open) {
      if (line.startsWith('```')) {
        const end = Math.max(open.start, offset - 1)
        if (region || !regionsOnly) blocks.push({ lang: open.lang, meta: open.meta, line: open.line, compile: open.compile, content: md.slice(open.start, end) })
        open = null
      }
    } else if (fence) {
      open = { lang: fence[1], meta: fence[2].trim(), start: lineEnd, line: i + 1, compile: region?.compile ?? false }
    } else {
      const marker = /^<!--\s*spec:(begin|end)\s*(compile)?\s*-->$/.exec(line.trim())
      if (marker?.[1] === 'begin') region = { compile: marker[2] === 'compile' }
      else if (marker && !marker[2]) region = null
    }
    offset = lineEnd
  })
  return blocks
}

const errorsOf = (errors: { offset: number; message: string; notes?: unknown }[]) =>
  errors.map(e => ({ offset: e.offset, message: e.message, notes: e.notes }))

function ofSource(content: string, rule: string) {
  const parsed = parse(content, { startRule: rule })
  const r: Record<string, unknown> = { parseErrors: parsed.errors.map(e => ({ message: e.message, span: e.span })) }
  if (parsed.errors.length > 0 || rule !== 'Module' || !parsed.module) return r
  const check = typecheck(parsed.module, { source: content })
  r.errors = errorsOf(check.errors)
  r.sourceImport = parsed.module.decls.some(d => d.kind === 'ImportDecl' && isSourceImport(d.module))
  if (check.errors.length === 0 && !r.sourceImport) {
    // As watOfSource: checked without its tests, as `encantis compile` does
    try {
      const again = parse(content).module!
      const plain = typecheck(again, { includeTests: false })
      if (plain.errors.length > 0) r.watError = plain.errors.map(e => e.message).join('\n')
      else r.wat = moduleToWat(again, plain)
    } catch (e) {
      r.watError = String(e)
    }
  }
  return r
}

const specs: { name: string; regionsOnly: boolean }[] = [
  ...(await readdir(join(repo, 'spec'))).filter(f => f.endsWith('.md') && f !== 'README.md').sort().map(f => ({ name: `spec/${f}`, regionsOnly: false })),
  { name: 'docs/encantis.md', regionsOnly: true },
]
const cases: unknown[] = []
for (const { name, regionsOnly } of extra ? [] : specs) {
  const md = (await readFile(join(repo, name), 'utf8')).replace(/\r\n/g, '\n')
  let current: { expectations: Block[] } | null = null
  for (const block of readSpec(md, regionsOnly)) {
    if (block.lang === 'ents' && block.meta !== 'same-wasm') {
      const rule = block.meta || 'Module'
      current = { expectations: [] }
      cases.push({ file: name, line: block.line, rule, compile: block.compile, content: block.content, expectations: current.expectations, ts: ofSource(block.content, rule) })
    } else if (current) {
      current.expectations.push(block.lang === 'ents' ? ({ ...block, ts: ofSource(block.content, 'Module') } as Block) : block)
    }
  }
}
if (!extra) await writeFile(join(out, 'spec.json'), JSON.stringify(cases, null, 1))

const files: string[] = []
for (const dir of extra ? [extra] : ['examples', 'lib', 'packages/compiler/tests/fixtures']) {
  for (const entry of await readdir(resolve(repo, dir), { withFileTypes: true, recursive: true })) {
    if (entry.name.endsWith('.ents')) files.push(relative(repo, join(entry.parentPath, entry.name)).split(sep).join('/'))
  }
}
const programs: unknown[] = []
for (const file of files.sort()) {
  const abs = join(repo, file)
  const r: Record<string, unknown> = { file }
  programs.push(r)
  for (const includeTests of [false, true]) {
    const key = includeTests ? 'tests' : 'plain'
    const p: Record<string, unknown> = {}
    r[key] = p
    try {
      const load = await loadModule(abs, { includeTests })
      p.loadErrors = load.errors.map(e => e.message.split(repo + '/').join(''))
      if (load.errors.length > 0) continue
      const check = typecheckProgram(load.modules, abs, { includeTests })
      p.errors = check.errors.map(e => ({ ...e, message: e.message.split(repo + '/').join('') }))
      if (check.errors.length > 0) continue
      if (includeTests) {
        const t = programToWatWithTests(load.modules, check.results, abs)
        p.wat = t.wat
        p.testExports = t.testExports
        p.testTitles = t.testTitles
      } else {
        p.wat = programToWat(load.modules, check.results, abs)
        const wasm = await wasmOfWat(p.wat as string)
        p.sha256 = new Bun.CryptoHasher('sha256').update(wasm).digest('hex')
      }
    } catch (e) {
      p.threw = String(e)
    }
  }
}
await writeFile(join(out, extra ? 'extra.json' : 'files.json'), JSON.stringify(programs, null, 1))
console.log(`${cases.length} spec cases, ${programs.length} files -> ${out}`)
