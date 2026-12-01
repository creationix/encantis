#!/usr/bin/env bun
// usage: bun snap.ts <compiler-root> <out.json>
// SOURCES in the environment: the encantis checkout whose sources are compiled (default: <compiler-root>).
// Compiles every .ents of that checkout (examples, lib, compiler tests and fixtures, spec), and every
// ```ents block of docs/*.md and spec/*.md of <compiler-root>, with
// the compiler at <compiler-root>: program with and without tests (programToWat / programToWatWithTests, with
// errors and warnings), and the file alone (typecheck + moduleToWat). Blocks: typecheck errors and warnings,
// and moduleToWat when they check. Writes { key: { output: text } }.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { createHash } from 'node:crypto'
const [root, out] = process.argv.slice(2)
const HEAD = process.env.SOURCES ?? root
const { loadModule } = await import(`${root}/packages/compiler/loader.ts`)
const { typecheckProgram, typecheck } = await import(`${root}/packages/compiler/checker.ts`)
const { programToWat, programToWatWithTests, moduleToWat } = await import(`${root}/packages/compiler/codegen.ts`)
const { parse } = await import(`${root}/packages/compiler/parser.ts`)
const first = (e: any) => String(e?.message ?? e).split('\n')[0]
const notes = (e: any) => (e.notes ?? []).map((n: any) => `[${n.path ?? ''}@${n.offset}:${n.message}]`).join('')
async function program(abs: string): Promise<Record<string, string>> {
  const o: Record<string, string> = {}
  for (const tests of [false, true]) {
    const key = tests ? 'program+tests' : 'program'
    try {
      const load = await loadModule(abs, { includeTests: tests })
      if (load.errors.length) { o[key] = `LOAD ERROR ${load.errors.map((e: any) => e.message).join('|')}`; continue }
      const check = typecheckProgram(load.modules, abs, { includeTests: tests })
      const msgs: string[] = []
      const warns: string[] = []
      for (const [p, r] of check.results) {
        const rel = relative(HEAD, p)
        for (const e of r.errors) msgs.push(`${rel}@${e.offset}:${e.message}${notes(e)}`)
        for (const w of r.warnings) warns.push(`${rel}@${w.offset}:${w.message}`)
      }
      o[key + ':warnings'] = warns.join('|')
      if (check.errors.length) { o[key] = `CHECK ERROR ${msgs.join('|')}`; continue }
      o[key] = tests ? programToWatWithTests(load.modules, check.results, abs).wat : programToWat(load.modules, check.results, abs)
    } catch (e: any) { o[key] = `THROW ${first(e)}` }
  }
  return o
}
function single(source: string, filePath?: string, tests = false): Record<string, string> {
  const o: Record<string, string> = {}
  try {
    const p = parse(source, { filePath })
    if (p.errors.length || !p.module) { o.module = 'PARSE ERROR ' + p.errors.map((e: any) => `${e.span?.start}:${first(e)}`).join('|'); return o }
    const c = typecheck(p.module, { includeTests: tests, filePath, source })
    o['module:warnings'] = c.warnings.map((w: any) => `${w.offset}:${w.message}`).join('|')
    o.module = c.errors.length ? 'CHECK ERROR ' + c.errors.map((e: any) => `${e.offset}:${e.message}${notes(e)}`).join('|') : moduleToWat(p.module, c)
  } catch (e: any) { o.module = `THROW ${first(e)}` }
  return o
}
function list(dir: string, filter: (n: string) => boolean): string[] {
  let entries: any[] = []
  try { entries = readdirSync(dir, { withFileTypes: true, recursive: true }) } catch {}
  return entries.filter((e) => filter(e.name) && !e.parentPath.includes('node_modules')).map((e) => join(e.parentPath, e.name)).sort()
}
const files = [
  ...['examples', 'lib', 'packages/compiler/tests', 'packages/compiler/__fixtures__', 'packages/compiler/example-tests', 'spec'].flatMap((d) => list(join(HEAD, d), (n) => n.endsWith('.ents'))),
]
const result: Record<string, Record<string, string>> = {}
for (const abs of files) {
  const key = relative(HEAD, abs)
  result[key] = { ...(await program(abs)), ...single(readFileSync(abs, 'utf8'), abs) }
}
for (const md of [...list(join(root, 'docs'), (n) => n.endsWith('.md')), ...list(join(root, 'spec'), (n) => n.endsWith('.md')), join(root, 'README.md'), join(root, 'lib/README.md')]) {
  let text = ''
  try { text = readFileSync(md, 'utf8') } catch { continue }
  const re = /^```ents( same-wasm)?\s*\n([\s\S]*?)^```/gm
  for (const m of text.matchAll(re)) {
    const content = m[2].replace(/\n$/, '')
    const key = 'md:' + createHash('sha256').update(content).digest('hex').slice(0, 16)
    result[key] = { ...single(content), where: relative(root, md) }
  }
}
writeFileSync(out, JSON.stringify(result))
console.log(`${Object.keys(result).length} entries -> ${out}`)
