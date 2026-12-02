// What the free functions of packages/compiler/checker.ts (the ones after the
// class, ported in crates/encantis-compiler/src/checker/free.rs) give for
// hand-built values, for free.oracle.ents and for the examples: the oracle
// the unit tests of free.rs compare against.
//
//   bun crates/tools/checker-free-oracle.ts [dump-dir]
//
// Most of those functions are not exported, so this imports a copy of
// checker.ts that exports them all. It writes
// crates/encantis-compiler/src/checker/free.oracle.txt: one line for each
// section, with the number of lines the section has and a hash of them. With
// a dump-dir the lines themselves are written there, one file a section; the
// Rust tests write theirs to $ENCANTIS_FREE_DUMP, to compare the two.
//
// The tests in free.rs build the same lines, in the same order: change both
// together, and run this again when the examples change.

import { mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type * as AST from '../../packages/compiler/ast'
import { parse } from '../../packages/compiler/parser'
import * as T from '../../packages/compiler/types'
import type { ResolvedType } from '../../packages/compiler/types'

const root = join(import.meta.dir, '../..')
const compiler = join(root, 'packages/compiler')
const checkerDir = join(root, 'crates/encantis-compiler/src/checker')

// checker.ts with everything from BUILTIN_NAMES on exported
const source = readFileSync(join(compiler, 'checker.ts'), 'utf8')
const from = source.indexOf('export const BUILTIN_NAMES')
const names = [...source.slice(from).matchAll(/^(?:function|const) (\w+)/gm)].map((m) => m[1])
const copyDir = mkdtempSync(join(tmpdir(), 'checker-free-'))
writeFileSync(join(copyDir, 'checker.ts'), `${source.replace(/from '\.\//g, `from '${compiler}/`)}\nexport { RECOVERY, ${names.join(', ')} }\n`)
// biome-ignore lint/suspicious/noExplicitAny: the copy's exports are not typed
const X: any = await import(join(copyDir, 'checker.ts'))

const sections = new Map<string, string[]>()
let current: string[] = []
const section = (name: string) => {
  current = []
  sections.set(name, current)
}
const out = (...parts: unknown[]) => current.push(parts.map(str).join('\t'))
function str(v: unknown): string {
  if (v === null || v === undefined) return 'null'
  if (Array.isArray(v)) return `[${v.map(str).join(',')}]`
  return String(v)
}
const ty = (t: ResolvedType | null | undefined) => (t ? T.typeToString(t) : 'null')
const hex = (bytes: Uint8Array | null) => (bytes ? [...bytes].map((b) => b.toString(16).padStart(2, '0')).join('') : 'null')

// === strings ===

section('strings')
for (const [t, v] of [[1, 0], [2, 0], [0, 1], [0, 3], [2, 1]]) out('comptimeArgsText', X.comptimeArgsText(t, v, 'the'))
for (const s of ['Pt', 'x', '', 'Éa']) out('lowerFirst', X.lowerFirst(s))
for (const [s, n] of [['abc', 10], ['hello world foo', 8], ['a\\u{1F600}bcdefgh', 8], ['ab\\n\\x41\\"cdefgh', 9], ['😀😀😀😀😀', 7], ['abcdef', 3], ['abcdef', 2], ['\\u{zz}\\x4\\', 6]] as const) {
  out('shortened', X.shortened(s, n))
}
const longKey = `(${'x:i32,'.repeat(40)}é😀)`
out('instanceName', X.instanceName('max', 'u32', null, () => false))
out('instanceName', X.instanceName('max', 'u32', 'main', () => false))
out('instanceName', X.instanceName('max', longKey, null, () => false))
out('instanceName', X.instanceName('max', longKey, 'lib~2', (name: string) => !name.includes('~3>')))
out('keyedName', X.keyedName('hash:', "''u8", '', () => false))
for (const s of ["hash:''u8", '%env-log', 'f', '%a:b', '']) out('declaredName', X.declaredName(s))
for (const s of ['./lib', 'lib', './sub/../lib.ents', '../x', '/abs/y.ents', './a/', './', '..', 'a/../..', '', '/', '//a//b/./c/..']) out('spelledAlike', X.spelledAlike(s))
for (const s of ['log', 'env-log', 'Log', 'a_b9', '9a', 'aé', 'a.b', '', 'a b', 'aǅ', 'a١', 'aʰ']) out('isCallableName', X.isCallableName(s))
for (const [a, b] of [['kitten', 'sitting'], ['', 'abc'], ['abc', ''], ['flaw', 'lawn'], ['a', 'a'], ['😀a', 'a']]) out('editDistance', X.editDistance(a, b))
for (const n of [-1n, 0n, 4294967295n, 4294967296n]) out('lengthProblem', X.lengthProblem(n))
for (const [name, n] of [['u8', 0n], ['u8', 256n], ['u8', 257n], ['u32', 1n], ['u64', (1n << 64n) + 1n]] as const) out('boundProblem', X.boundProblem(name, n))
for (const s of ["unknown 'x' — did you mean 'k'?", 'no hint', "a — did you mean 'k' b — did you mean 'z'? c", " — did you mean ''?"]) out('withoutHint', X.withoutHint(s))
for (const s of ['Element', 'Canvas', 'apple', 'Umbrella', '']) out('article', X.article(s))
for (const s of ['plain', 'a"b\\c', "tab\there\nnl\r'", '\u0001\u007f\u009f é😀']) out('spellString', X.spellString(s))
out('spellCodepoints', X.spellCodepoints([39, 97, 34, 92, 10], "'"))
out('notAString', X.notAString([111, 107, 34]))
const byteLists = [[0x61], [0xc3, 0xa9], [0xff], [0x61, 0x62], [0xef, 0xbb, 0xbf, 0x61], [], [0xf0, 0x9f, 0x98, 0x80], [0x27]]
for (const bytes of byteLists) out('notACharacter', X.notACharacter(new Uint8Array(bytes)), X.oneCharacter(new Uint8Array(bytes)))
const bigs = [0n, 1n, -1n, 16777217n, (1n << 53n) + 1n, (1n << 60n) + (1n << 36n), (1n << 60n) + (1n << 36n) + 1n, (1n << 24n) + 1n, (1n << 25n) + 3n, -((1n << 70n) + 12345n), (1n << 200n) - 1n]
for (const n of bigs) out('nearestF32', X.nearestF32(n))
for (const list of [[], ['x'], ['x', 'y'], ['x', 'y', 'z']]) out('spoken', X.spoken(list), X.spoken(list, 'or'))
out('tooLarge', X.tooLarge('Big'))
out('arrayTooLarge', X.arrayTooLarge(T.array(T.primitive('u8'), [5]), 2 ** 33))
out('isUnsignedName', X.isUnsignedName('u8'), X.isUnsignedName('i8'))

// === types ===

const p = (name: string, max?: number) => T.primitive(name as T.PrimitiveName, max)
const [u8, i8, i32, u32, i64, u64, u128, f32, f64, bool] = ['u8', 'i8', 'i32', 'u32', 'i64', 'u64', 'u128', 'f32', 'f64', 'bool'].map((n) => p(n))
const f = T.field
const pt = T.tuple([f('x', i32), f('y', f64)])
const Pt = T.named('Pt', pt)
const ci5 = T.comptimeInt(5n)
const cf15 = T.comptimeFloat(1.5)
const pu8 = T.pointer(u8)
const en: ResolvedType = { kind: 'enum', variants: [{ name: 'Red' }, { name: 'Rgb', fields: [f('r', u8), f('g', u8), f('b', u8)] }, { name: 'Num', fields: [f(null, f64)] }], name: 'Color' } as ResolvedType
const fwd = T.forwardRef('Later')
const Canvas = T.hostRef('Canvas')
const REC: ResolvedType = X.RECOVERY
const acc = T.named('Acc', T.tuple([f('sum', f64), f('n', u32)]))
const fns = [
  T.func([f('a', i32), f('b', i32)], [f(null, bool)]),
  T.func([f(null, f64)], [f('sum', f64), f('n', u32)]),
  T.func([f(null, f64)], [f(null, acc)]),
  T.func([f('p', Pt), f(null, T.slice(u8))], []),
  T.func([f(null, i32), f(null, i32)], [f('ok', bool)]),
]
const TYPES: ResolvedType[] = [
  u8, i8, i32, u32, i64, u64, u128, f32, f64, bool,
  p('u32', 12),
  pt, Pt, T.named('Idx', u32),
  T.tuple([f(null, u8), f(null, bool)]),
  ci5, T.comptimeInt(-3n), T.comptimeInt(0n), T.comptimeInt(-2147483648n), T.comptimeInt(2147483648n), cf15,
  T.tuple([f('y', ci5), f('x', u8)]),
  T.tuple([f(null, ci5), f(null, cf15)]),
  T.tuple([f('y', f64), f('x', i32)]),
  pu8, T.pointer(Pt, false, true), T.pointer(Pt, false, false, true), T.pointer(pt), T.pointer(u8, true),
  T.slice(u8), T.slice(u8, true), T.slice(u8, false, true), T.slice(Pt),
  T.array(u8, [4]), T.array(f32, [3, 4]), T.array(u8, ['!']), T.array(u8, [4, '?']), T.manyPointer(u8), T.ptrArray(u8, 4), T.pointer(T.array(u8, [5]), false, true),
  T.array(T.slice(u8), [2]),
  T.comptimeArrayLiteral(ci5, 3), T.comptimeList([ci5, cf15]), T.comptimeArrayLiteral(u8, 3),
  Canvas, T.hostRef('Canvas', true), T.hostRef('Element'), T.tuple([f('c', Canvas), f('n', u32)]),
  en, T.named('Color', en),
  fwd,
  fns[0], fns[1],
  REC, T.pointer(REC), T.slice(REC), T.tuple([f(null, REC), f(null, ci5)]), T.named('P8', pu8), T.named('Bad', REC), T.array(REC, [2]), T.pointer(T.array(REC, [2])),
  T.pointer(T.array(T.array(T.array(i32, [2]), [2]), [2])), T.pointer(T.array(T.array(u8, [4]), [3]), false, true), T.slice(T.array(u8, [4])),
  T.VOID, T.tuple([]),
  T.tuple([f('name', T.ptrArray(u8, 3)), f('n', u32)]), T.tuple([f('name', T.ptrArray(u8, 5)), f('n', u32)]), T.tuple([f('n', u32), f('name', T.pointer(T.array(u8, [7]), false, true))]),
  T.tuple([f('a', T.tuple([f(null, p('u32', 12)), f(null, Pt)])), f('b', T.named('Idx', p('u8', 16)))]),
]
const OPS = ['+', '%', '&', '<<', '+|', '==', '/', '<']

section('types')
TYPES.forEach((t, i) => {
  out(i, ty(t), t.kind)
  out(i, 'hasNoLength', X.hasNoLength(t))
  out(i, 'hasMember', ['x', 'ptr', 'len', 'wid', 'n'].map((n) => X.hasMember(t, n)))
  out(i, 'unresolved', X.unresolved(t), X.unresolvedKind(t), X.holdsRefused(t), X.pointsToRefused(t))
  out(i, 'constants', X.onlyConstants(t), X.hasOwnType(t), X.isUnit(t), X.isComptimeNumber(t), X.isScalar(t), X.holdsConstant(t))
  out(i, 'plain', ty(X.plain(t)), X.plain(t) === t)
  out(i, 'withoutRanges', ty(X.withoutRanges(t)), X.withoutRanges(t) === t)
  out(i, 'stripMax', ty(X.stripMax(t)), X.stripMax(t) === t)
  out(i, 'typeNamesIn', X.typeNamesIn(t))
  out(i, 'unresolvedName', X.unresolvedName(t), X.unresolvedName(t, ['Later']))
  out(i, 'containsByValue', X.containsByValue(t, [fwd, pt, u8]))
  out(i, 'isF32', X.isF32(t), X.isF32(undefined))
  out(i, 'arrayBytes', t.kind === 'array' ? X.arrayBytes(t) : 'none')
  out(i, 'nullQuestion', X.nullQuestion(t))
  out(i, 'noDefault', X.noDefault(t))
  out(i, 'noConstant', X.noConstant(t))
  out(i, 'operandProblem', OPS.map((op) => X.operandProblem(op, t)))
  out(i, 'shiftWidth', X.shiftWidth(t), X.shiftWidth(undefined), X.holdsAddress(t), X.holdsAddress(undefined))
  out(i, 'countedElement', ty(X.countedElement(t)))
  out(i, 'unsignedLimit', X.unsignedLimit(t))
  out(i, 'holdsSlice', X.holdsSlice(t), X.wantsAddress(t))
  out(i, 'magnitude', X.magnitude(t))
  out(i, 'hasBitsFor', [-129n, 255n, 256n, 1n << 31n, 1n << 32n, -(1n << 31n) - 1n, 1n << 127n, 1n << 128n].map((v) => X.hasBitsFor(t, v)))
  out(i, 'rowsAdvice', X.rowsAdvice(t))
  out(i, 'zeroRows', X.zeroRows(t, 'row'), X.zeroRows(t, 't'), X.zeroRows(t, 'cells'), X.zeroRows(t, 'row2'))
  if (t.kind === 'primitive') out(i, 'representation', X.representation(t))
  if (t.kind === 'comptime_int') out(i, 'addressType', ty(X.addressType(t)))
  if (t.kind === 'host') out(i, 'host', X.noneIsWritten(t), X.neverNull(t))
  if (t.kind === 'enum') out(i, 'enum', X.enumAsValue('Color', t), t.variants.map((v) => X.variantForm(v)))
  out(i, 'settles', X.settles({ kind: 'IdentExpr', name: 'x', span: { start: 0, end: 1 } }, t))
})

section('pairs')
TYPES.forEach((a, i) => {
  TYPES.forEach((b, j) => {
    out(i, j, 'byFieldNames', ty(X.byFieldNames(a, b)))
    out(i, j, 'literalsAs', ty(X.literalsAs(a, b)))
    out(i, j, 'fillRefused', ty(X.fillRefused(a, b)))
    out(i, j, 'noOperator', X.noOperator('==', a, b), X.noOperator('+', a, b))
    out(i, j, 'unresolvedOptional', X.unresolvedOptional(a, b))
    out(i, j, 'castProblem', X.castProblem(a, b))
    out(i, j, 'sameRepresentation', X.sameRepresentation(a, b), X.constOf(a, b), X.standsInFor(a, b))
    out(i, j, 'reordered', X.reordered(a, b, 'Pt'))
  })
})

section('lists')
fns.forEach((a, i) => {
  out(i, 'signatureText', X.signatureText(a), X.paramsKey(a), X.paramsText(a))
  fns.forEach((b, j) => {
    out(i, j, 'sameSignature', X.sameSignature(a, b))
  })
})
const at = (...indices: number[]) => indices.map((i) => TYPES[i])
const LISTS = [at(15, 16), at(15, 20), at(22, 22), at(21, 22), at(41, 41), at(41, 43), at(15, 2), at(16, 17, 18, 19), at(19, 18), at(20, 15), at(64, 65), at(64, 66), at(64, 65, 66), at(64, 11), at(11, 12), at(64, 64)]
LISTS.forEach((list, i) => {
  out(i, 'refusedShape', ty(X.refusedShape(list)), X.refusedShape(list) === REC)
  out(i, 'standIn', ty(X.standIn(list)))
  out(i, 'arraysOfOtherLengthsAsSlices', X.arraysOfOtherLengthsAsSlices(list).map(ty))
})

// === constants ===

type Value = { kind: string; value?: unknown; f32?: number; id?: number }
const value = (v: Value | null) => (v === null ? 'null' : `${v.kind}:${str(v.value ?? v.id)}:${str(v.f32)}`)
const VALUES: Value[] = [
  ...[0n, 5n, -3n, 300n, -129n, 1n << 40n, (1n << 70n) + 7n, -(1n << 63n) - 1n, 16777217n].map((n) => ({ kind: 'int', value: n })),
  ...[1.5, -2.7, 3e10, 1e30, -0.5, 255.9, -129.2, 4294967296, Number.NaN, 0.1].map((n) => ({ kind: 'float', value: n })),
  { kind: 'float', value: 0.1, f32: 0.10000000149011612 },
  { kind: 'bool', value: true }, { kind: 'bool', value: false },
  { kind: 'data_ptr', id: 12 },
]
section('constants')
VALUES.forEach((v, i) => {
  for (const j of [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 24, 44]) {
    out(i, j, value(X.constantIn(v, TYPES[j])), value(X.castConstant(v, TYPES[j])))
  }
})

// === symbols ===

section('symbols')
const SYMBOLS = [
  { kind: 'param', type: u8 }, { kind: 'return', type: u8 }, { kind: 'global', type: u8 }, { kind: 'local', type: u8 },
  { kind: 'local', type: u8, binding: 'loop' }, { kind: 'local', type: u8, binding: 'if let' }, { kind: 'local', type: u8, binding: 'match' },
  { kind: 'def', type: u8, value: { kind: 'int', value: 1n } }, { kind: 'def', type: u8, value: { kind: 'int', value: 1n }, valueParam: true },
  { kind: 'def', type: pu8, value: { kind: 'data_ptr', id: 3 } },
  { kind: 'func', type: fns[0], inline: false }, { kind: 'func', type: fns[0], inline: false, alias: 'lt' }, { kind: 'type', type: u8 },
  { kind: 'variant', type: en, index: 1 },
]
for (const sym of SYMBOLS) out(sym.kind, X.takenName(sym), X.notAVariable(sym), X.isVariable(sym), ty(X.typeOfSymbol(sym)))
out(ty(X.typeOfSymbol(undefined)))
const captured = ['a', 'b', 'c'].map((name, i) => ({ id: i + 1, name, type: u8 }))
const hidden = X.hiddenCaptures([
  { kind: 'type', type: u8 },
  { kind: 'func', name: 'f', type: fns[0], inline: false, sets: { captures: [captured[0], captured[1]], writes: [captured[1]] } },
  { kind: 'func', name: 'g', type: fns[0], inline: false },
  { kind: 'func', name: 'h', type: fns[0], inline: false, sets: { captures: [captured[2], captured[0]], writes: [captured[0], captured[2]] } },
])
out('hiddenCaptures', hidden.captures.map((v: { name: string }) => v.name), hidden.writes.map((v: { name: string }) => v.name))
const five = X.valueLiteral('n', 5n)
out('valueLiteral', five.kind, five.value.value, five.value.radix, five.param, five.span.start, five.span.end)

// === sources ===

const EXPR_KINDS = new Set([
  'BinaryExpr', 'UnaryExpr', 'CastExpr', 'AnnotationExpr', 'CallExpr', 'MemberExpr', 'IndexExpr', 'SliceExpr', 'CoalesceExpr', 'IdentExpr', 'TypeExpr',
  'LiteralExpr', 'ArrayExpr', 'RepeatExpr', 'IfExpr', 'MatchExpr', 'TupleExpr', 'GroupExpr', 'SizeofExpr', 'SizeofDataExpr',
])
const TYPE_KINDS = new Set([
  'PrimitiveType', 'PointerType', 'IndexedType', 'CompositeType', 'ComptimeIntType', 'ComptimeFloatType', 'TypeRef', 'TypeApply', 'TypeType', 'BoundType',
  'FuncType', 'HostType', 'OptionalType',
])
const MATCH_KINDS = new Set(['constructor', 'tuple', 'variant', 'binding', 'literal', 'wildcard'])
type Node = { kind: string; span?: AST.Span } & Record<string, unknown>

// Every node under one, parents first, in the order of its properties
function walk(node: unknown, visit: (n: Node) => void): void {
  if (Array.isArray(node)) {
    for (const n of node) walk(n, visit)
  } else if (node !== null && typeof node === 'object' && !(node instanceof Uint8Array)) {
    if (typeof (node as Node).kind === 'string') visit(node as Node)
    for (const [key, v] of Object.entries(node)) if (key !== 'span') walk(v, visit)
  }
}
const kindOf = (n: { kind: string } | null | undefined) => (n ? n.kind : 'null')
const nameAt = (d: AST.FuncDecl) => d.identSpan?.start ?? d.span.start
const NONE = { has: () => false }
const typeTextOf = (t: AST.Type | null | undefined) => (t ? X.typeText(t) : 'null')
const ROOTS = [pt, Pt, T.slice(u8), T.array(u8, [4]), pu8, T.tuple([f('s', T.slice(u8)), f('a', T.array(Pt, [2]))])]

function fromSource(name: string, text: string, every: number) {
  const module = parse(text).module as AST.Module
  if (!module) throw new Error(`${name} does not parse`)

  section(`${name}#types`)
  walk(module.decls, (n) => {
    if (TYPE_KINDS.has(n.kind)) out(n.kind, X.typeText(n), X.shownTypeText(n))
  })

  section(`${name}#exprs`)
  walk(module.decls, (n) => {
    if (!EXPR_KINDS.has(n.kind)) return
    const e = n as unknown as AST.Expr
    const count = X.literalCount(e, (c: AST.Expr) => (c.kind === 'LiteralExpr' && c.value.kind === 'int' ? { kind: 'int', value: c.value.value } : null))
    out(
      e.kind, e.span.start, X.exprText(e), X.castText(e), X.lengthText(e), X.literalText(e), X.isNumberLiteral(e), X.namedLiteral(e), X.givesNamedLiteral(e),
      X.isArrayLiteral(e), X.writtenLiteral(e, () => undefined), X.writtenLiteral(e, () => u8), typeTextOf(X.typeOfArg(e)),
      typeTextOf(X.typeOfArg(e, undefined, (v: string) => v === 'Rgb' || v === 'Red')), X.writesRows(e), X.quotedCodepoints(e), hex(X.stringBytes(e)),
      kindOf(X.ungrouped(e)), kindOf(X.addressedLiteral(e)), kindOf(X.groupedExpr(e)), count, kindOf(X.castOperand(e)), X.exprTerminates(e, NONE),
      X.writtenMut(e), X.laidOutLiteral(e, T.comptimeList([ci5]), pu8), X.unknownNames(e).map((i: AST.IdentExpr) => i.name),
      X.unknownNames(e, [], (s: Node) => s.kind === 'CallExpr').map((i: AST.IdentExpr) => i.name), X.annotationsIn(e).length,
      X.holdsNode(e, (s: Node) => s.kind === 'CallExpr'),
    )
    const parts = new Set<AST.Expr>()
    X.literalParts(e, parts)
    out('parts', [...parts].map((part) => `${part.kind}@${part.span.start}`))
  })

  // Last of the expressions: it marks them
  walk(module.decls, (n) => {
    if (!EXPR_KINDS.has(n.kind)) return
    X.markMut(n)
    out('markMut', !!n.mut, X.writtenMut(n))
  })

  section(`${name}#decls`)
  walk(module.decls, (n) => {
    if (n.kind === 'FuncDecl') {
      const d = n as unknown as AST.FuncDecl
      out('func', d.ident, X.isGenericDecl(d), X.isGenericSignature(d.signature), X.genericParams(d).length, [0, 1, 2, 3, 4, 5, 6].map((k) => X.receiverSlot(d, k)))
      out('localNames', [...X.localNames(d)])
      const { names, locals } = X.namesIn(d)
      out('namesIn', names.map((u: { name: string; offset: number; called: boolean }) => `${u.name}@${u.offset}${u.called ? '!' : ''}`), [...locals])
      out('freeNamesOf', [...X.freeNamesOf(d)].map(([k, v]) => `${k}=${str(v)}`))
      const own = X.ownNamesOf(d.signature, d.body, d.span, nameAt) as Map<string, { at: number; func: AST.FuncDecl | null; block: AST.Span }[]>
      out('ownNamesOf', [...own].map(([k, v]) => `${k}=${v.map((o) => `${o.at}/${o.func ? o.func.ident : '-'}/${o.block.start}-${o.block.end}`).join('+')}`))
      for (const [k, v] of own) out('firstOwnBefore', k, [0, v[0].at, v[0].at + 1, 1e9].map((a) => X.firstOwnBefore(v, a)?.at))
      const body = X.namesInBody(d.body)
      out('namesInBody', [...body.values].map(([k, v]) => `${k}=${str(v)}`), [...body.methods])
      out('targets', body.targets.map((t: { root: string; target: AST.LValue | null }) => `${t.root}/${kindOf(t.target)}`))
      out('nestedDeclsIn', X.nestedDeclsIn(d.body).map((x: AST.FuncDecl) => x.ident), X.nestedDeclsIn(module.decls).length)
      out('exitsIn', X.exitsIn(d, new WeakMap()), X.exitsIn(d.body, new WeakMap()))
      out('ends', d.body.kind === 'Block' ? X.blockTerminates(d.body.stmts, NONE) : 'arrow', X.bodyTerminates(d.body, NONE), X.bodyExits(d.body, NONE), X.breaksOut(d.body),
        X.alwaysExits(d.body), X.bodyGivesNamedLiteral(d.body), kindOf(X.bodyValue(d.body)))
      out('signatureLengths', X.signatureLengths(d.signature).map((e: AST.Expr) => X.lengthText(e)))
      out('typeUses', X.typeUses(d).map((t: AST.TypeRef) => `${t.kind}:${t.name}`), X.typeApplications(d).length, X.applicationsOutside(d, new Set()).length)
      out('fieldNames', [...X.fieldNames(d)])
      out('literalMarks', X.literalMarks(d.body, () => false).map((m: { node: { kind: string }; marks: { mut?: boolean; dataId?: number } }) => `${m.node.kind}:${!!m.marks.mut}:${str(m.marks.dataId)}`))
      out('literalMarks', X.literalMarks(d.body, (c: AST.CallExpr) => c.callee.kind === 'IdentExpr').length)
      const fields = X.genericParams(d) as AST.Field[]
      if (X.isGenericDecl(d) && fields.every((x) => !x.comptime || x.type.kind !== 'FuncType')) {
        // An instance: u8 for each type parameter, 3 for each value parameter
        const comptime = fields.filter((x) => x.comptime)
        const values = comptime.map((x) => (x.type.kind === 'TypeType' ? { kind: 'type', type: u8 } : { kind: 'int', value: 3n }))
        for (const part of [undefined, 'signature']) {
          const copy = X.bindTypes(d, comptime, values, 1000, part) as AST.FuncDecl
          out('bindTypes', X.typeText(copy.signature.input), X.typeText(copy.signature.output), copy.signature.span.start, copy.body.span.start)
          const copies = X.instanceNodes(d, copy) as Map<object, { kind: string }>
          const pairs: string[] = []
          walk(d, (o) => {
            if (EXPR_KINDS.has(o.kind) || TYPE_KINDS.has(o.kind) || o.kind === 'Field') pairs.push(`${o.kind}>${kindOf(copies.get(o))}`)
          })
          out('instanceNodes', pairs)
        }
      }
      const typeParams = fields.filter((x) => x.comptime).map((x) => x.ident as string)
      const typeFunc = (applied: AST.TypeApply) => {
        const found = module.decls.find((x) => x.kind === 'TypeFuncDecl' && x.ident === applied.name) as AST.TypeFuncDecl | undefined
        return found ? found.body : null
      }
      for (const field of fields) {
        if (field.comptime) continue
        for (const expand of [undefined, typeFunc]) {
          out('mentionsUnbound', field.ident, X.mentionsUnbound(field.type, typeParams, new Map(), expand), X.mentionsUnbound(field.type, typeParams, new Map([['T', u8], ['n', ci5]]), expand))
          out('lengthUses', X.lengthUses(field.type, 'n', expand).map((u: { alone: boolean; length: AST.Expr | null; applied: AST.TypeApply | null }) =>
            `${u.alone}/${u.length ? X.lengthText(u.length) : 'null'}/${typeTextOf(u.applied)}`))
          TYPES.forEach((t, i) => {
            for (const byValue of [true, false]) {
              const bound = new Map<string, ResolvedType>()
              X.matchType(field.type, t, typeParams, bound, byValue, expand)
              if (bound.size > 0) out('matchType', field.ident, i, byValue, [...bound].map(([k, v]) => `${k}=${ty(v)}`))
            }
          })
        }
      }
    }
    if (n.kind === 'TypeFuncDecl') out('typeFuncForm', X.typeFuncForm(n))
    if (n.kind === 'TestDecl') {
      const d = n as unknown as AST.TestDecl
      const own = X.ownNamesOf(null, d.children, d.span, nameAt) as Map<string, { at: number; func: AST.FuncDecl | null; block: AST.Span }[]>
      out('test', d.name, [...own].map(([k, v]) => `${k}=${v.map((o) => `${o.at}/${o.func ? o.func.ident : '-'}/${o.block.start}-${o.block.end}`).join('+')}`))
    }
    if (n.kind === 'AssignmentStmt') {
      const st = n as unknown as AST.AssignmentStmt
      out('assign', X.targetRoot(st.target)?.name, ROOTS.map((r) => X.assignsItsRoot(st.target, r)))
    }
    if (n.kind === 'LetStmt' || n.kind === 'SetStmt' || n.kind === 'GlobalDecl') {
      out('setPatternNames', X.setPatternNames(n.pattern).map((x: { name: string; at: number }) => `${x.name}@${x.at}`))
    }
    if (n.kind === 'Block' || n.kind === 'ArrowBody') out('codeEntries', X.codeEntries(n).flat().map(kindOf))
  })

  section(`${name}#patterns`)
  walk(module.decls, (n) => {
    if (MATCH_KINDS.has(n.kind)) {
      const pattern = n as unknown as AST.MatchPattern
      const said: string[] = []
      const twice = X.boundTwice(pattern, n.kind === 'tuple' ? 'if let' : 'match', new Set(['b']), (m: string) => said.push(m), (a: number) => ` (at ${a})`)
      const bindings = X.patternBindings(pattern, 7).map((b: { name: string; at: number }) => ({ ...b, type: u8 }))
      out(
        n.kind, X.patternText(pattern), X.patternBindings(pattern, 7).map((b: { name: string; at: number }) => `${b.name}@${b.at}`),
        n.kind === 'constructor' ? X.structPatternHint(pattern) : '-', twice, said,
        X.onceEach(bindings, twice).map((b: { name: string; type: ResolvedType }) => `${b.name}:${b.type === REC ? 'refused' : ty(b.type)}`),
      )
    }
    if (n.kind === 'ForBinding') out('forNames', X.forNames(n).map((x: { name: string; offset: number; index: boolean }) => `${x.name}@${x.offset}/${x.index}`))
    if (n.kind === 'TuplePattern') {
      for (const e of (n as unknown as AST.TuplePattern).elements) if (e.kind === 'named') out('namedPartAt', X.namedPartAt(e))
    }
  })

  section(`${name}#module`)
  out('testsToRun', X.testsToRun(module.decls).map((t: { exportName: string; title: string }) => `${t.exportName}|${t.title}|${X.shortened(X.spellString(t.title), 12)}`))
  out('testIds', [...X.testIds(module.decls)].map(([d, id]) => `${id}=${str((d as AST.TestDecl).name)}`))
  walk(module.decls, (n) => {
    if (n.kind === 'ImportItem') out('callableName', X.callableName(n))
  })
  const named: number[] = []
  for (let offset = 0; offset <= text.length; offset += every) if (X.fieldNamedAt(module, offset)) named.push(offset)
  out('fieldNamedAt', named)
  for (let offset = 0; offset <= text.length; offset += 13) {
    const around = X.genericAround(module, offset) as AST.FuncDecl | null
    const declaring = ['T', 'x', 'n', 'a', 'first'].map((id) => {
      const d = X.genericDeclaring(module, offset, id) as AST.FuncDecl | AST.TypeFuncDecl | null
      return d ? `${d.kind}:${d.ident}` : 'null'
    })
    if (around || declaring.some((d) => d !== 'null')) out('generic', offset, around ? around.ident : 'null', declaring)
  }
}

fromSource('free.oracle.ents', readFileSync(join(checkerDir, 'free.oracle.ents'), 'utf8'), 1)
for (const dir of ['examples/types', 'examples/generics']) {
  for (const file of readdirSync(join(root, dir)).sort()) {
    if (file.endsWith('.ents')) fromSource(`${dir}/${file}`, readFileSync(join(root, dir, file), 'utf8'), 7)
  }
}

// === the fixture ===

function hash(text: string): string {
  let h = 0x811c9dc5
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193)
  return (h >>> 0).toString(16).padStart(8, '0')
}
const lines = [...sections].map(([name, list]) => `${name}\t${list.length}\t${hash(list.join('\n'))}`)
writeFileSync(join(checkerDir, 'free.oracle.txt'), `${lines.join('\n')}\n`)
const dump = process.argv[2]
if (dump) {
  mkdirSync(dump, { recursive: true })
  for (const [name, list] of sections) writeFileSync(join(dump, `${name.replace(/[/#]/g, '_')}.txt`), `${list.join('\n')}\n`)
}
console.log(`${sections.size} sections, ${[...sections.values()].reduce((n, l) => n + l.length, 0)} lines`)
