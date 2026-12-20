// A name's type is its value's, as if written (reference 3.3): a program
// means what it would with every inferred type spelled out. The editor's inlay hints are
// the types it shows for the names bound with none written, so the program
// with each hint written in as text has to compile to the same bytes. A hint
// that is missing, or that says another type than the one the program was
// compiled with, fails it; hover has to say the type its hint does.

import { describe, expect, test } from 'bun:test'
import { mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import type * as AST from '@encantis/compiler/ast'
import { partBinding } from '@encantis/compiler/ast'
import { isGenericDecl, namedPartAt, typecheckProgram } from '@encantis/compiler/checker'
import { programToWatWithTests } from '@encantis/compiler/codegen'
import { loadModule } from '@encantis/compiler/loader'
import { parse } from '@encantis/compiler/parser'
import { codeAfter, nameAfter } from '@encantis/compiler/scan'
import { wasmOfWat } from '@encantis/compiler/test-utils'
import { type Connection, type InlayHint, InlayHintKind } from 'vscode-languageserver/lib/common/api'
import { uriOf } from './paths'
import { startServer } from './serve'

type Handler = (params: unknown) => unknown

function server() {
  const handlers = new Map<string, Handler>()
  const sent = new Map<string, unknown>()
  const connection = new Proxy({}, {
    get(_target, name: string) {
      if (name === 'client') return { register: async () => {} }
      if (name === 'languages') return { semanticTokens: { on: () => {} }, inlayHint: { on: (h: Handler) => handlers.set('onInlayHint', h) }, callHierarchy: { onPrepare: (h: Handler) => handlers.set('prepare', h), onIncomingCalls: (h: Handler) => handlers.set('incoming', h), onOutgoingCalls: (h: Handler) => handlers.set('outgoing', h) } }
      if (name === 'listen') return () => {}
      if (name === 'sendDiagnostics') return (p: { uri: string; diagnostics: unknown }) => sent.set(p.uri, p.diagnostics)
      return (handler: Handler) => {
        handlers.set(name, handler)
        return { dispose() {} }
      }
    },
  }) as Connection
  startServer(connection, { readFile: (path) => readFile(path, 'utf8').catch(() => null) })
  return {
    async open(uri: string, text: string) {
      handlers.get('onDidOpenTextDocument')?.({ textDocument: { uri, languageId: 'encantis', version: 1, text } })
      for (let i = 0; i < 400 && !sent.has(uri); i++) await Bun.sleep(5)
    },
    ask<T>(name: string, params: unknown): T {
      return handlers.get(name)?.(params) as T
    },
  }
}

const position = (text: string, offset: number) => {
  const before = text.slice(0, offset)
  return { line: before.split('\n').length - 1, character: offset - before.lastIndexOf('\n') - 1 }
}

// A name bound with no type written: where it is, where its hint stands, and
// what hover says it is
type Site = { name: string; at: number; hintAt: number }

// The names a module binds with no type written, and the places a type can
// be written for them: after a `let`'s or a `global`'s pattern and a
// `data`'s name. A name of a `for` or an `if let`, or one a pattern takes
// from a tuple value (its field's type, nothing inferred), has its hint
// checked, with no place to write it.
function sitesOf(text: string, module: AST.Module) {
  const sites: Site[] = []
  const writes: { at: number; type: (hint: (site: Site) => string) => string | null }[] = []
  const name = (n: string, at: number, short = false): Site => {
    const site = { name: n, at, hintAt: short ? codeAfter(text, at + n.length) + 1 : at + n.length }
    // (`_` binds nothing)
    if (n !== '_') sites.push(site)
    return site
  }
  // The type a pattern's names are written as, `(a: T, (U, V))`, or null
  // where a part binds nothing (no hint says its type)
  const patternType = (pattern: AST.Pattern): ((hint: (site: Site) => string) => string | null) => {
    if (pattern.kind === 'IdentPattern') {
      if (pattern.name === '_') return () => null
      const site = name(pattern.name, pattern.span.start)
      return (hint) => hint(site)
    }
    const parts = pattern.elements.map((e) => {
      if (e.kind === 'positional') return patternType(e.pattern)
      const site = name(e.binding ?? e.field, namedPartAt(e), e.binding === null)
      return (hint: (site: Site) => string) => `${e.field}: ${hint(site)}`
    })
    return (hint) => {
      const types = parts.map((p) => p(hint))
      return types.includes(null) ? null : `(${types.join(', ')})`
    }
  }
  const letPattern = (pattern: AST.LetPattern | null) => {
    if (pattern?.kind === 'binding') name(pattern.name, pattern.span.start)
    else if (pattern?.kind === 'constructor') {
      for (const part of pattern.elements) {
        const b = partBinding(part)
        if (b) name(b.name, b.at, part.kind === 'namedShort')
      }
    }
  }
  // (in a generic's body a name's type is its instances', one in each:
  // no one type is written for it there)
  let generic = 0
  const visit = (node: unknown): void => {
    if (!node || typeof node !== 'object') return
    if (Array.isArray(node)) {
      node.forEach(visit)
      return
    }
    const n = node as { kind?: string }
    if (n.kind === 'FuncDecl' && isGenericDecl(node as AST.FuncDecl)) {
      generic++
      for (const [key, value] of Object.entries(node)) if (key !== 'span') visit(value)
      generic--
      return
    }
    if ((n.kind === 'LetStmt' || n.kind === 'GlobalDecl') && (node as AST.LetStmt).type === null) {
      const stmt = node as AST.LetStmt
      const type = patternType(stmt.pattern)
      // (a tuple value's names are its fields' types: nothing is inferred,
      // and nothing written. A tuple literal's type is written where the
      // pattern takes each of its elements in its order, all by position or
      // all by field, as a written type has to)
      let value = stmt.value
      if (!value) return
      while (value.kind === 'GroupExpr') value = value.expr
      if (generic === 0 && (stmt.pattern.kind === 'IdentPattern' || (value.kind === 'TupleExpr' && takesInOrder(stmt.pattern, value)))) writes.push({ at: stmt.pattern.span.end, type })
    } else if (n.kind === 'DataDecl' && !(node as AST.DataDecl).type) {
      const data = node as AST.DataDecl
      const site = name(data.ident, nameAfter(text, data.ident, data.span.start + 'data'.length))
      writes.push({ at: site.at + data.ident.length, type: (hint) => hint(site) })
    } else if (n.kind === 'ForBinding') {
      const binding = node as AST.ForBinding
      let from = binding.span.start
      for (const each of [binding.index, binding.value]) {
        if (!each) continue
        const at = nameAfter(text, each, from)
        name(each, at)
        from = at + each.length
      }
    } else if (n.kind === 'IfExpr' || n.kind === 'ElifBranch') {
      letPattern((node as AST.IfExpr).pattern)
    }
    for (const [key, value] of Object.entries(node)) if (key !== 'span') visit(value)
  }
  visit(module.decls)
  return { sites, writes }
}

// Whether a pattern takes each element of a tuple literal, in its order:
// all by position from elements with no names, or all by field from
// elements named so, at every depth
function takesInOrder(pattern: AST.Pattern, value: AST.Expr): boolean {
  while (value.kind === 'GroupExpr') value = value.expr
  if (pattern.kind === 'IdentPattern') return true
  if (value.kind !== 'TupleExpr' || value.elements.length !== pattern.elements.length) return false
  return pattern.elements.every((e, i) => {
    const arg = value.elements[i]
    if (e.kind === 'positional') return arg.name === null && arg.value !== null && takesInOrder(e.pattern, arg.value)
    return arg.name === e.field
  })
}

// The WAT of a program, its tests included, with the entry's text given
async function watOf(path: string, text: string): Promise<string> {
  const load = await loadModule(path, { includeTests: true, readFile: async (p) => (p === path ? text : readFile(p, 'utf8').catch(() => null)) })
  if (load.errors.length > 0) throw new Error(load.errors.map((e) => e.message).join('\n'))
  const check = typecheckProgram(load.modules, path, { includeTests: true })
  if (check.errors.length > 0) throw new Error(check.errors.map((e) => e.message).join('\n'))
  return programToWatWithTests(load.modules, check.results, path).wat
}

// The program with every hint written in, and what is wrong with the hints
async function asWritten(path: string, text: string) {
  const parsed = parse(text)
  if (!parsed.module) throw new Error(parsed.errors.map((e) => e.message).join('\n'))
  const { sites, writes } = sitesOf(text, parsed.module)
  const s = server()
  const uri = uriOf(path)
  await s.open(uri, text)
  const lines = text.split('\n').length
  const hints = s.ask<InlayHint[]>('onInlayHint', { textDocument: { uri }, range: { start: { line: 0, character: 0 }, end: { line: lines, character: 0 } } })
  const byPlace = new Map(hints.filter((h) => h.kind === InlayHintKind.Type).map((h) => [`${h.position.line}:${h.position.character}`, String(h.tooltip ?? h.label).replace(/^:?\s*/, '')]))
  const wrong: string[] = []
  const hintOf = (site: Site): string => {
    const p = position(text, site.hintAt)
    const hint = byPlace.get(`${p.line}:${p.character}`)
    if (hint === undefined) wrong.push(`no hint for '${site.name}' at ${p.line + 1}:${p.character + 1}`)
    return hint ?? '?'
  }
  for (const site of sites) {
    const hint = hintOf(site)
    const hover = s.ask<{ contents: { value: string } } | null>('onHover', { textDocument: { uri }, position: position(text, site.at) })
    const shown = hover?.contents.value.split('\n')[1] ?? ''
    const type = shown.match(new RegExp(`^\\w+ ${site.name}: (.*?)(?: = .*)?$`))?.[1]
    if (type !== hint) wrong.push(`'${site.name}' at ${position(text, site.at).line + 1}: hint ${hint}, hover ${shown}`)
  }
  // (and the program as it is, with as many spaces in their places: the
  // same program, whose offsets, which an assert's message is found by, are
  // the written one's)
  let written = text
  let spaced = text
  for (const w of [...writes].sort((a, b) => b.at - a.at)) {
    const type = w.type(hintOf)
    if (!type) continue
    written = `${written.slice(0, w.at)}: ${type}${written.slice(w.at)}`
    spaced = `${spaced.slice(0, w.at)}${' '.repeat(type.length + 2)}${spaced.slice(w.at)}`
  }
  return { written, spaced, wrong, count: sites.length }
}

async function expectAsWritten(path: string, text: string) {
  const { written, spaced, wrong, count } = await asWritten(path, text)
  const inferred = await watOf(path, spaced)
  let spelled: string
  try {
    spelled = await watOf(path, written)
  } catch (e) {
    const lines = text.split('\n')
    const changed = written.split('\n').flatMap((line, i) => (line === lines[i] ? [] : [`${i + 1}: ${line.trim()}`]))
    throw new Error(`${path} with its hints written in:\n${(e as Error).message}\n${changed.join('\n')}`)
  }
  const same = Buffer.from(await wasmOfWat(spelled)).equals(Buffer.from(await wasmOfWat(inferred)))
  // (where they differ, the first lines of the WAT that do)
  const a = inferred.split('\n')
  const b = spelled.split('\n')
  const first = a.findIndex((line, i) => line !== b[i])
  const differ = same ? [] : [...a.slice(first, first + 3), '---', ...b.slice(first, first + 3)]
  expect({ path, wrong, differ }).toEqual({ path, wrong: [], differ: [] })
  return count
}

const ROOT = resolve(import.meta.dir, '../../..')

describe('types are solved as if written: each program, with its inlay hints written in, compiles to the same wasm', () => {
  const programs: Record<string, string> = {
    counter: 'export func count(n: u32) -> u32 {\n  let i = 0:u32\n  while i < n { i += 1 }\n  return i\n}\n',
    joined: 'export func pick(a: u8, b: u16, s: i8, p: bool) -> bool {\n  let m = if p { a } else { b }\n  let v = a as i16 + s\n  m = a\n  return m > 0 && v > 0\n}\n',
    limit: 'export func below(x: u8) -> bool {\n  let lim = 200\n  return x < lim\n}\nexport func over(x: u8) -> bool {\n  let lim = 300\n  return x < lim\n}\n',
    unused: 'export func five() -> bool {\n  let n = 5\n  let big = 1:i64 << 40\n  let huge = 18446744073709551615:u64\n  let half = 0.5\n  return n > 0 && big > 0 && huge > 0 && half > 0.0\n}\n',
    best: "export func biggest(xs: []u32) -> u32 {\n  let best = xs.len * 0\n  for x in xs { best = max(best, x) }\n  return best\n}\n",
    wraps: 'export func wraps(x: u8) -> bool {\n  let c = x - x\n  for i in 300 { c += 1 }\n  return c > x\n}\ntest "wraps" { assert !wraps(50) }\n',
    search: 'export func search(n: u32) -> u32 {\n  let lo = 0:u32\n  let hi = n\n  while lo < hi {\n    let mid = lo + (hi - lo) / 2\n    if mid < 5 { lo = mid + 1 } else { hi = mid }\n  }\n  return lo\n}\n',
    operands: 'func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }\nexport func mixed(a: u8, s: i8, c: u32, i: i32, x: f32) -> f64 {\n  let j = a as i16 + s\n  let w = c as i64 + i\n  let f = a to f32 + x\n  let g = i to f64 + x\n  let r = sqrt(a to f64)\n  let m = min(a, c)\n  let l = larger(a, c)\n  let k = larger(1, 2)\n  let e = [a, c]\n  let sh = 1 << c\n  return (j + w) to f64 + f + g + r + (m + l + e[0]) to f64 + (k + sh) to f64\n}\n',
    order: readFileSync(join(import.meta.dir, '__fixtures__/as-written/order.ents'), 'utf8'),
    patterns: readFileSync(join(import.meta.dir, '__fixtures__/as-written/patterns.ents'), 'utf8'),
    review: readFileSync(join(import.meta.dir, '__fixtures__/as-written/review.ents'), 'utf8'),
    brands: readFileSync(join(import.meta.dir, '__fixtures__/as-written/brands.ents'), 'utf8'),
  }
  for (const [name, text] of Object.entries(programs)) {
    test(name, async () => {
      expect(await expectAsWritten(join(ROOT, `${name}.ents`), text)).toBeGreaterThan(0)
    })
  }

  // A type its binding's scope has no name for has no hint: written out,
  // it would be another type (a parameter hides `hash`)
  test('hidden', async () => {
    const text = 'func Box(comptime K: type, comptime h: (K) -> u32) -> type => (x: K)\nfunc hash(v: u32) -> u32 => v\nfunc unbox(comptime K: type, comptime h: (K) -> u32, b: Box(K, h)) -> u32 => h(b.x)\nexport func use(p: Box(u32, hash), hash: u32) -> u32 {\n  let a = p\n  return unbox(a) + hash\n}\n'
    const path = join(ROOT, 'hidden.ents')
    const { wrong } = await asWritten(path, text)
    // (hover still says what the type is called in the module)
    expect([...new Set(wrong)]).toEqual(["no hint for 'a' at 5:8", "'a' at 5: hint ?, hover let a: Box(u32, hash)"])
    expect(await watOf(path, text)).toContain('func')
  })

  // A type that refers to itself, from a module that calls it something else
  // (#472): the module's own name for it is the one it can write
  test('recursive', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'as-written-'))
    try {
      writeFileSync(join(dir, 'lib.ents'), 'type Secret = (next: ?*Secret, n: u32)\nexport func get(v: *Secret) -> *Secret => v\n')
      const path = join(dir, 'main.ents')
      const text = 'type Local = (next: ?*Local, n: u32)\ntype Secret = i32\nimport "./lib.ents" "get" func get(v: *Local) -> *Local\nexport func f(x: *Local) -> u32 {\n  let v = get(x)\n  let w = [v, x]\n  let s = v.*\n  return w[0].n + s.n\n}\n'
      writeFileSync(path, text)
      const { written } = await asWritten(path, text)
      expect(written.split('\n').slice(4, 7)).toEqual(['  let v: *Local = get(x)', '  let w: [2]*Local = [v, x]', '  let s: Local = v.*'])
      await expectAsWritten(path, text)
    } finally {
      rmSync(dir, { recursive: true })
    }
  })

  // Every program of lib/ and examples/
  const files = (dir: string): string[] =>
    readdirSync(dir).flatMap((f) => {
      const path = join(dir, f)
      return statSync(path).isDirectory() ? files(path) : f.endsWith('.ents') ? [path] : []
    })
  for (const path of [...files(join(ROOT, 'lib')), ...files(join(ROOT, 'examples'))]) {
    // (a large program, such as ed25519, takes over a second on ryze and
    // more than the default 5 s on a slow runner, #607)
    test(path.slice(ROOT.length + 1), async () => {
      await expectAsWritten(path, readFileSync(path, 'utf8'))
    }, 30_000)
  }
})
