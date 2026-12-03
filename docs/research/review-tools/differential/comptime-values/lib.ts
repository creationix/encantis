// Shared helpers: build a file with the compiler at a root, both assemblers.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
// ENC_HEAD and ENC_BASE in the environment: the head and base encantis checkouts
export const HEAD = process.env.ENC_HEAD ?? '.'
export const BASE = process.env.ENC_BASE ?? ''
const cache = new Map<string, any>()
export async function compiler(root: string) {
  if (cache.has(root)) return cache.get(root)
  const c = {
    ...(await import(`${root}/packages/compiler/loader.ts`)),
    ...(await import(`${root}/packages/compiler/checker.ts`)),
    ...(await import(`${root}/packages/compiler/codegen.ts`)),
    ...(await import(`${root}/packages/compiler/parser.ts`)),
    w: await (await import(`${root}/node_modules/wabt/index.js`)).default(),
  }
  cache.set(root, c)
  return c
}
export const sha = (s: string | Uint8Array) => createHash('sha256').update(s).digest('hex').slice(0, 16)
export function toWasm(c: any, wat: string): { bytes?: Uint8Array; err?: string } {
  try {
    const m = c.w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true })
    try { m.validate() } catch (e: any) { m.destroy(); return { err: 'INVALID ' + String(e.message).slice(0, 400) } }
    const { buffer } = m.toBinary({}); m.destroy(); return { bytes: buffer }
  } catch (e: any) { return { err: 'NOPARSE ' + String(e.message).slice(0, 400) } }
}
export type Out = { mode: string; errors: string[]; warnings: string[]; wat?: string; bytes?: Uint8Array; err?: string }
export async function buildProgram(root: string, entry: string, tests = false, readFile?: any): Promise<Out> {
  const c = await compiler(root)
  const mode = tests ? 'program+tests' : 'program'
  const load = await c.loadModule(entry, { includeTests: tests, ...(readFile ? { readFile } : {}) })
  if (load.errors.length) return { mode, errors: load.errors.map((e: any) => 'LOAD ' + e.message), warnings: [] }
  const check = c.typecheckProgram(load.modules, entry, { includeTests: tests })
  const errors: string[] = []
  const warnings: string[] = []
  for (const [p, r] of check.results) {
    const f = p.replace(/^.*\//, '')
    for (const e of r.errors) errors.push(`${f}@${e.offset}: ${e.message}${(e.notes ?? []).map((n: any) => ` [${n.path ? n.path.replace(/^.*\//, '') : ''}@${n.offset} ${n.message}]`).join('')}`)
    for (const wn of r.warnings) warnings.push(`${f}@${wn.offset}: ${wn.message}`)
  }
  if (check.errors.length) return { mode, errors, warnings }
  try {
    const wat = tests ? c.programToWatWithTests(load.modules, check.results, entry).wat : c.programToWat(load.modules, check.results, entry)
    return { mode, errors, warnings, wat, ...toWasm(c, wat) }
  } catch (e: any) { return { mode, errors, warnings, err: 'THROW ' + String(e.message ?? e).slice(0, 300) } }
}
export async function buildModule(root: string, file: string, tests = false, source?: string): Promise<Out> {
  const c = await compiler(root)
  const mode = tests ? 'module+tests' : 'module'
  const src = source ?? readFileSync(file, 'utf8')
  const p = c.parse(src, { filePath: file })
  if (p.errors.length || !p.module) return { mode, errors: p.errors.map((e: any) => 'PARSE ' + String(e.message).split('\n')[0]), warnings: [] }
  const r = c.typecheck(p.module, { includeTests: tests, filePath: file, source: src })
  const errors = r.errors.map((e: any) => `@${e.offset}: ${e.message}`)
  const warnings = r.warnings.map((wn: any) => `@${wn.offset}: ${wn.message}`)
  if (errors.length) return { mode, errors, warnings }
  try {
    const wat = c.moduleToWat(p.module, r)
    return { mode, errors, warnings, wat, ...toWasm(c, wat) }
  } catch (e: any) { return { mode, errors, warnings, err: 'THROW ' + String(e.message ?? e).slice(0, 300) } }
}
export function summary(o: Out): string {
  return `${o.mode}: ${o.bytes ? `wasm ${sha(o.bytes)} ${o.bytes.length}B` : o.err ?? 'no wasm'}` +
    (o.errors.length ? `\n  errors:\n    ${o.errors.join('\n    ')}` : '') + (o.warnings.length ? `\n  warnings:\n    ${o.warnings.join('\n    ')}` : '')
}
// Function bodies with names stripped, for comparing a generic's instances with hand twins.
export function funcs(wat: string): string[] {
  const out: string[] = []
  const lines = wat.split('\n')
  for (let i = 0; i < lines.length; i++) {
    if (!/^  \(func /.test(lines[i])) continue
    const body: string[] = [lines[i]]
    let depth = 0
    for (const ch of lines[i]) depth += ch === '(' ? 1 : ch === ')' ? -1 : 0
    while (depth > 0 && ++i < lines.length) { body.push(lines[i]); for (const ch of lines[i]) depth += ch === '(' ? 1 : ch === ')' ? -1 : 0 }
    out.push(body.join('\n'))
  }
  return out
}
export function strip(s: string): string {
  return s.replace(/\$[^\s()]+/g, '$_').replace(/;;[^\n]*/g, '')
}
