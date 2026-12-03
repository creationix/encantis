#!/usr/bin/env bun
// usage: bun tw.ts [--wat] [--tests] <probe.g.ents>...
// For each probe P.g.ents (generic source):
//   - builds it with the MERGED compiler (moduleToWat and programToWat), validates with wabt;
//   - audits the checker's tables: no AST object shared between the generic and an instance or between two
//     instances; no key of a node table inside a generic's own declaration; every offset key inside an instance's
//     private range belongs to an existing instance;
//   - runs every `//= call(args) = result` line against the generic's wasm;
//   - if P.h.ents exists (hand-written twin, after `//@each` expansion): builds it with the STACK TOP compiler and
//     with the merged one, both assemblers, and requires all six .wasm files to be the same bytes.
//   - `//! text` lines: the check must fail, with exactly these messages (substring each, same count).
// Twin templates: a block
//     //@each T=f64,u64,u8 Z=0.0,0,0
//     func f_$T(a: $T) -> $T => a + $Z
//     //@end
// is repeated once per column, a pure text substitution.
import { resolve, dirname, basename } from 'node:path'
import { readFileSync, existsSync, writeFileSync, mkdirSync } from 'node:fs'
import { createHash } from 'node:crypto'

// TW_HEAD: the merged (generic) encantis checkout; TW_BASE: the base checkout the hand-written twins are built with
const HEAD = process.env.TW_HEAD ?? '.'
const BASE = process.env.TW_BASE ?? ''
const wabt = (await import(`${HEAD}/node_modules/wabt/index.js`)).default
const w = await wabt()
const argv = process.argv.slice(2)
const showWat = argv.includes('--wat')
const withTests = argv.includes('--tests')
const files = argv.filter((a) => !a.startsWith('--'))

function toWasm(wat: string): Uint8Array {
  const m = w.parseWat('x.wat', wat, { simd: true, multi_value: true, bulk_memory: true })
  try {
    m.validate()
    return m.toBinary({}).buffer
  } finally {
    m.destroy()
  }
}

export function expand(text: string): string {
  const out: string[] = []
  const lines = text.split('\n')
  for (let i = 0; i < lines.length; i++) {
    const m = lines[i].match(/^\/\/@each\s+(.*)$/)
    if (!m) {
      out.push(lines[i])
      continue
    }
    const vars = m[1].trim().split(/\s+/).map((v) => {
      const eq = v.indexOf('=')
      return { name: v.slice(0, eq), values: v.slice(eq + 1).split(',').map((x) => x.replaceAll('~', ' ')) }
    })
    const body: string[] = []
    for (i++; i < lines.length && !/^\/\/@end/.test(lines[i]); i++) body.push(lines[i])
    const n = vars[0].values.length
    for (const v of vars) if (v.values.length !== n) throw new Error(`@each columns differ: ${m[1]}`)
    for (let k = 0; k < n; k++) {
      let block = body.join('\n')
      // longest names first so $TT is not read as $T
      for (const v of [...vars].sort((a, b) => b.name.length - a.name.length)) block = block.replaceAll(`$${v.name}`, v.values[k])
      out.push(block)
    }
  }
  return out.join('\n')
}

type Built = { mod?: Uint8Array; prog?: Uint8Array; modWat?: string; progWat?: string; errors?: string[]; check?: any; module?: any; fail?: string }

async function build(root: string, file: string, source: string, tmpTag: string): Promise<Built> {
  const { parse } = await import(`${root}/packages/compiler/parser.ts`)
  const { typecheck, typecheckProgram } = await import(`${root}/packages/compiler/checker.ts`)
  const cg = await import(`${root}/packages/compiler/codegen.ts`)
  const { loadModule } = await import(`${root}/packages/compiler/loader.ts`)
  const parsed = parse(source, { filePath: file })
  if (parsed.errors.length || !parsed.module) return { fail: 'PARSE: ' + parsed.errors.map((e: any) => e.message).join(' | ') }
  const check = typecheck(parsed.module, { includeTests: withTests })
  if (check.errors.length) return { errors: check.errors.map((e: any) => `${e.offset}: ${e.message}`), check, module: parsed.module }
  let modWat: string
  let progWat: string
  try {
    modWat = withTests && cg.moduleToWatWithTests ? cg.moduleToWatWithTests(parsed.module, check).wat : cg.moduleToWat(parsed.module, check)
  } catch (e: any) {
    return { fail: 'CODEGEN THROW (module): ' + String(e.message).split('\n')[0], check, module: parsed.module }
  }
  // the program assembler reads a file: write the expanded source next to the probe
  const dir = `${dirname(file)}/.tw`
  mkdirSync(dir, { recursive: true })
  const tmp = resolve(dir, `${basename(file)}.${tmpTag}.ents`)
  writeFileSync(tmp, source)
  try {
    const load = await loadModule(tmp, { includeTests: withTests })
    const pc = typecheckProgram(load.modules, tmp, { includeTests: withTests })
    if (pc.errors.length) return { fail: 'PROGRAM CHECK differs from module check: ' + pc.errors.map((e: any) => e.message).join(' | ') }
    progWat = withTests ? cg.programToWatWithTests(load.modules, pc.results, tmp).wat : cg.programToWat(load.modules, pc.results, tmp)
  } catch (e: any) {
    return { fail: 'CODEGEN THROW (program): ' + String(e.message).split('\n')[0], check, module: parsed.module, modWat }
  }
  try {
    return { mod: toWasm(modWat), prog: toWasm(progWat), modWat, progWat, check, module: parsed.module }
  } catch (e: any) {
    return { fail: 'INVALID WASM: ' + String(e.message).split('\n').slice(0, 3).join(' / '), modWat, progWat, check, module: parsed.module }
  }
}

// Every object reachable from a node (spans included), for the sharing audit.
function reach(node: unknown, into: Set<object>): Set<object> {
  if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return into
  if (into.has(node as object)) return into
  into.add(node as object)
  if (Array.isArray(node)) for (const n of node) reach(n, into)
  else
    for (const [k, v] of Object.entries(node as Record<string, unknown>)) {
      // the ResolvedType a BoundType holds is a value shared on purpose
      if ((node as any).kind === 'BoundType' && k === 'type') continue
      reach(v, into)
    }
  return into
}

function audit(b: Built, STRIDE: number): string[] {
  const bad: string[] = []
  const check = b.check
  if (!check) return bad
  const insts: { of: any; decl: any }[] = check.instances ?? []
  const generics = new Set(insts.map((i) => i.of))
  const genericObjs = new Map<any, Set<object>>()
  for (const g of generics) genericObjs.set(g, reach(g, new Set()))
  const instObjs = insts.map((i) => reach(i.decl, new Set()))
  // 1. sharing
  insts.forEach((inst, i) => {
    for (const [g, objs] of genericObjs) for (const o of instObjs[i]) if (objs.has(o)) { bad.push(`instance ${inst.decl.ident} shares an object with generic ${g.ident}: ${JSON.stringify(o, (_k, v) => (typeof v === 'bigint' ? `${v}n` : v))?.slice(0, 120)}`); break }
    for (let j = 0; j < i; j++) for (const o of instObjs[i]) if (instObjs[j].has(o)) { bad.push(`instances ${inst.decl.ident} and ${insts[j].decl.ident} share an object: ${JSON.stringify(o, (_k, v) => (typeof v === 'bigint' ? `${v}n` : v))?.slice(0, 120)}`); break }
  })
  // 2. node tables never hold a node of a generic's own declaration
  for (const [name, table] of [['exprTypes', check.exprTypes], ['coercions', check.coercions], ['constants', check.constants], ['calls', check.calls]] as const) {
    for (const key of table.keys()) for (const [g, objs] of genericObjs) if (objs.has(key)) bad.push(`${name} has a node of the generic ${g.ident} itself (kind ${key.kind} at ${key.span?.start})`)
  }
  // also generics that have no instance at all: nothing of them may be typed
  const allGenericDecls = new Set<any>()
  for (const d of b.module?.decls ?? []) {
    const f = d.kind === 'ExportDecl' ? d.item : d
    if (f?.kind === 'FuncDecl' && f.signature?.input?.fields?.some((x: any) => x.comptime)) allGenericDecls.add(f)
  }
  for (const g of allGenericDecls) {
    if (generics.has(g)) continue
    const objs = reach(g, new Set())
    for (const [name, table] of [['exprTypes', check.exprTypes], ['coercions', check.coercions]] as const) for (const key of table.keys()) if (objs.has(key)) bad.push(`${name} has a node of the uninstantiated generic ${g.ident}`)
  }
  // 3. every expression of an instance body that has a type has it under the instance's own node, and its span is
  //    in the instance's range; a lowered call's args are the written call's Arg nodes
  insts.forEach((inst, i) => {
    const base = (i + 1) * STRIDE
    for (const o of instObjs[i]) {
      const s = (o as any).span
      if (s && typeof s.start === 'number' && (o as any).kind && (s.start < base || s.end >= base + STRIDE)) {
        bad.push(`node ${(o as any).kind} of ${inst.decl.ident} at ${s.start} outside its range [${base}, ${base + STRIDE})`)
        break
      }
    }
  })
  // 4. offset keys
  for (const key of check.types.keys()) {
    const off = Number(key.slice(0, key.indexOf(':')))
    if (off >= STRIDE) {
      const idx = Math.floor(off / STRIDE)
      if (idx < 1 || idx > insts.length) bad.push(`types key ${key}: no instance ${idx}`)
    }
  }
  for (const lit of check.literals) {
    if (lit.id >= STRIDE && Math.floor(lit.id / STRIDE) > insts.length) bad.push(`literal id ${lit.id}: no such instance`)
  }
  // 5. what is reported is inside the source
  const len = b.module?.span?.end ?? Infinity
  for (const e of [...check.errors, ...check.warnings]) if (e.offset >= STRIDE || e.offset > len) bad.push(`diagnostic outside the source: ${e.offset} ${e.message}`)
  for (const [d, refs] of check.references) {
    if (d >= STRIDE) bad.push(`references key ${d} outside the source`)
    for (const r of refs) if (r >= STRIDE) bad.push(`reference ${r} outside the source`)
  }
  for (const [u, d] of check.symbolRefs) if (u >= STRIDE || d >= STRIDE) bad.push(`symbolRefs ${u}->${d} outside the source`)
  for (const [n, d] of check.symbolDefOffsets) if (d >= STRIDE) bad.push(`symbolDefOffsets ${n}->${d} outside the source`)
  return bad
}

const sha = (b: Uint8Array) => createHash('sha256').update(b).digest('hex').slice(0, 16)
const { INSTANCE_STRIDE } = await import(`${HEAD}/packages/compiler/checker.ts`)
let failures = 0
if (import.meta.main)
for (const f of files) {
  const gfile = resolve(f)
  const name = basename(gfile).replace(/\.g\.ents$/, '')
  const gsrc = readFileSync(gfile, 'utf8')
  const hfile = gfile.replace(/\.g\.ents$/, '.h.ents')
  const notes: string[] = []
  let ok = true
  const g = await build(HEAD, gfile, gsrc, 'g')
  const wantErrors = gsrc.split('\n').flatMap((l) => (l.startsWith('//! ') ? [l.slice(4).trim()] : []))
  const auditBad = audit(g, INSTANCE_STRIDE)
  if (auditBad.length) { ok = false; notes.push(...auditBad.slice(0, 6).map((s) => 'AUDIT: ' + s)) }
  if (wantErrors.length) {
    const got = g.errors ?? []
    if (g.fail) { ok = false; notes.push(g.fail) }
    const missing = wantErrors.filter((wnt) => !got.some((e) => e.includes(wnt)))
    if (missing.length || got.length !== wantErrors.length) {
      ok = false
      notes.push(`ERRORS expected ${wantErrors.length}, got ${got.length}:`, ...got.map((e) => '    ' + e), ...missing.map((m) => '    missing: ' + m))
    } else notes.push(`${got.length} expected error(s)`)
  } else if (g.fail || g.errors) {
    ok = false
    notes.push(g.fail ?? 'CHECK ERRORS: ' + g.errors!.join(' | '))
    if (showWat && g.modWat) console.log(g.modWat)
  } else {
    if (showWat) console.log(g.modWat)
    if (sha(g.mod!) !== sha(g.prog!)) { ok = false; notes.push('generic: module and program assemblers differ') }
    const bad = ['call_indirect', '(table', '(elem', 'ref.func', 'funcref'].filter((s) => g.modWat!.includes(s) || g.progWat!.includes(s))
    if (bad.length) { ok = false; notes.push('FORBIDDEN in generic WAT: ' + bad.join(' ')) }
    // run
    const runs = gsrc.split('\n').flatMap((l) => { const m = l.match(/^\/\/= (\w+)\((.*)\) = (.*)$/); return m ? [{ fn: m[1], args: m[2], want: m[3].trim() }] : [] })
    if (runs.length) {
      const fmt = (v: unknown): string => (Array.isArray(v) ? `[${v.map(fmt).join(', ')}]` : typeof v === 'bigint' ? `${v}n` : String(v))
      let passed = 0
      // each call on a fresh instance unless the line before it is `//+` (keep state)
      let inst: WebAssembly.Instance | null = null
      const lines = gsrc.split('\n')
      for (const r of runs) {
        const at = lines.findIndex((l) => l.startsWith(`//= ${r.fn}(${r.args}) = `))
        const keep = at > 0 && lines[at - 1].trim() === '//+'
        if (!inst || !keep) inst = new WebAssembly.Instance(new WebAssembly.Module(g.mod!), {})
        let got: string
        try {
          got = fmt((inst.exports[r.fn] as Function)(...(eval(`[${r.args}]`) as unknown[])))
        } catch (e: any) {
          got = 'trap: ' + e.message
        }
        if (got === r.want) passed++
        else { ok = false; notes.push(`RUN ${r.fn}(${r.args}) = ${got}, expected ${r.want}`) }
      }
      notes.push(`ran ${passed}/${runs.length}`)
    }
    if (existsSync(hfile)) {
      const hsrc = expand(readFileSync(hfile, 'utf8'))
      const hb = await build(BASE, hfile, hsrc, 'hb')
      const hh = await build(HEAD, hfile, hsrc, 'hh')
      if (hb.fail || hb.errors) { ok = false; notes.push('twin on STACK TOP: ' + (hb.fail ?? hb.errors!.join(' | '))) }
      else if (hh.fail || hh.errors) { ok = false; notes.push('twin on MERGED: ' + (hh.fail ?? hh.errors!.join(' | '))) }
      else {
        const all = [g.mod!, g.prog!, hb.mod!, hb.prog!, hh.mod!, hh.prog!]
        const set = new Set(all.map(sha))
        if (set.size === 1) notes.push(`IDENTICAL ${g.mod!.length} bytes ${sha(g.mod!)}`)
        else {
          ok = false
          notes.push(`DIFFERENT: generic ${g.mod!.length}/${g.prog!.length} stack-top twin ${hb.mod!.length}/${hb.prog!.length} merged twin ${hh.mod!.length}/${hh.prog!.length}`)
          writeFileSync(gfile.replace(/\.g\.ents$/, '.g.wat'), g.modWat!)
          writeFileSync(gfile.replace(/\.g\.ents$/, '.hb.wat'), hb.modWat!)
          writeFileSync(gfile.replace(/\.g\.ents$/, '.hh.wat'), hh.modWat!)
        }
      }
    } else notes.push('no twin')
    const n = (g.check.instances ?? []).length
    notes.push(`${n} instance(s)`)
  }
  if (!ok) failures++
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}: ${notes.join('; ')}`)
}
if (import.meta.main) process.exit(failures ? 1 : 0)
