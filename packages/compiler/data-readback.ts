// Reads a `data` or a `global` back through its type and compares it with the
// value its source says, worked out here from the syntax alone: nothing of the
// checker's types or of the layout is asked. For tests (data-cells.test.ts).
import type * as AST from './ast'
import { typecheck, type TypeCheckResult } from './checker'
import { moduleToWat } from './codegen'
import { buildDataSection } from './data-pack'
import { buildMeta } from './meta'
import { parse } from './parser'
import { wasmOfWat } from './test-utils'

type Shape =
  | { kind: 'int'; size: 1 | 4 | 8 | 16; signed?: boolean } | { kind: 'float'; size: 8 } | { kind: 'bool'; size: 1 }
  | { kind: 'struct'; fields: { name: string | null; type: Shape }[]; extern?: boolean }
  | { kind: 'enum'; variants: { name: string; fields: Shape[] }[] }
  | { kind: 'array'; of: Shape; n: number }
  // A pointer to one value, to N, or to as many as there are (`many`); a slice
  | { kind: 'pointer'; of: Shape; optional?: boolean } | { kind: 'many'; of: Shape; optional?: boolean } | { kind: 'slice'; of: Shape; optional?: boolean }

const u8: Shape = { kind: 'int', size: 1 }
const u32: Shape = { kind: 'int', size: 4 }
const bytes: Shape = { kind: 'slice', of: u8 }
const NAMED: Record<string, Shape> = {
  u8, u32, i64: { kind: 'int', size: 8, signed: true }, u128: { kind: 'int', size: 16 }, f64: { kind: 'float', size: 8 }, bool: { kind: 'bool', size: 1 },
  Pt: { kind: 'struct', fields: [{ name: 'x', type: u8 }, { name: 'y', type: u32 }] },
  S: { kind: 'struct', fields: [{ name: 's', type: bytes }, { name: 'n', type: u32 }] },
  Xt: { kind: 'struct', extern: true, fields: [{ name: 'a', type: u8 }, { name: 'p', type: { kind: 'pointer', of: u32 } }] },
  E: { kind: 'enum', variants: [{ name: 'A', fields: [] }, { name: 'B', fields: [bytes] }, { name: 'C', fields: [u32] }] },
  // Names for a number, a slice, a pointer to a named one, an array and a pointer to one
  Num: u32, Sl: bytes, Q: { kind: 'pointer', of: bytes }, Ar: { kind: 'array', of: u8, n: 2 }, Pa: { kind: 'pointer', of: { kind: 'array', of: u8, n: 2 } },
}

// The declarations every program here starts with, and what its names hold
export const READBACK_PRELUDE = `type Pt = (x: u8, y: u32)
type S = (s: []u8, n: u32)
type Xt = extern (a: u8, p: *u32)
enum E { A, B(v: []u8), C(n: u32) }
type Num = u32
type Sl = []u8
type Q = *Sl
type Ar = [2]u8
type Pa = *Ar
func Box(comptime T: type) -> type => (v: T, s: []T)
data d8 = [1:u8, 2, 3, 4]
data d32 = [1:u32, 2]
data ds: []u8 = "hey"
data dn = 5:u32
def k = 3
`
const ARRAYS: Record<string, number[]> = { d8: [1, 2, 3, 4], d32: [1, 2], ds: [...Buffer.from('hey')] }

function shapeOf(text: string): Shape {
  let at = 0
  const eat = (s: string) => { if (!text.startsWith(s, at)) return false; at += s.length; return true }
  const type = (optional = false): Shape => {
    if (eat('?')) return type(true)
    const mut = () => { eat('mut ') }
    if (eat('[]')) { mut(); return { kind: 'slice', of: type(), optional } }
    if (eat('[*]')) { mut(); return { kind: 'many', of: type(), optional } }
    if (eat('*')) {
      mut()
      if (eat('[!]')) return { kind: 'many', of: type(), optional }
      return { kind: 'pointer', of: type(), optional }
    }
    if (eat('[')) { const n = Number(/^\d+/.exec(text.slice(at))![0]); at = text.indexOf(']', at) + 1; return { kind: 'array', of: type(), n } }
    if (eat('(')) {
      const fields: { name: string | null; type: Shape }[] = []
      do { while (eat(' ')) {} fields.push({ name: null, type: type() }) } while (eat(','))
      eat(')')
      return { kind: 'struct', fields }
    }
    const name = /^\w+/.exec(text.slice(at))![0]
    at += name.length
    if (name === 'Box') {
      eat('(')
      const of = type()
      eat(')')
      return { kind: 'struct', fields: [{ name: 'v', type: of }, { name: 's', type: { kind: 'slice', of } }] }
    }
    const named = NAMED[name]
    return optional ? { ...named, optional } as Shape : named
  }
  return type()
}

function sizeOf(t: Shape): number {
  switch (t.kind) {
    case 'struct': return t.extern ? align(offsets(t).end, Math.max(...t.fields.map((f) => alignOf(f.type)))) : offsets(t).end
    case 'enum': return 1 + Math.max(...t.variants.map((v) => v.fields.reduce((n, f) => n + sizeOf(f), 0)))
    case 'array': return t.n * sizeOf(t.of)
    case 'slice': return 8
    case 'pointer': case 'many': return 4
    default: return t.size
  }
}
const align = (n: number, to: number) => Math.ceil(n / to) * to
const alignOf = (t: Shape): number => t.kind === 'slice' ? 4 : t.kind === 'array' ? alignOf(t.of) : sizeOf(t)
function offsets(t: Shape & { kind: 'struct' }): { at: number[]; end: number } {
  let end = 0
  const at = t.fields.map((f) => { if (t.extern) end = align(end, alignOf(f.type)); const start = end; end += sizeOf(f.type); return start })
  return { at, end }
}

class Wrong extends Error {}
// A form this reader has no rule for
export class Unknown extends Error {}

const bare = (e: AST.Expr): AST.Expr => e.kind === 'GroupExpr' || e.kind === 'AnnotationExpr' ? bare(e.expr)
  : e.kind === 'TupleExpr' && e.elements.length === 1 && !e.elements[0].name && e.elements[0].value ? bare(e.elements[0].value) : e
const isNone = (e: AST.Expr) => { let x = bare(e); while (x.kind === 'CastExpr') x = bare(x.expr); return (x.kind === 'LiteralExpr' && x.value.kind === 'none') || (x.kind === 'LiteralExpr' && x.value.kind === 'int' && x.value.value === 0n && bare(e).kind === 'CastExpr') }

// The number, float or bool an expression is, if it is one
function scalar(expr: AST.Expr): bigint | number | boolean | null {
  const e = bare(expr)
  switch (e.kind) {
    case 'LiteralExpr': return e.value.kind === 'int' || e.value.kind === 'float' || e.value.kind === 'bool' ? e.value.value : null
    case 'IdentExpr': return e.name === 'k' ? 3n : null
    case 'UnaryExpr': {
      const v = scalar(e.operand)
      if (v === null) return null
      if (e.op === '-') return typeof v === 'boolean' ? null : -v
      if (e.op === '~') return typeof v === 'bigint' ? ~v : null
      return e.op === '!' ? !v : null
    }
    case 'BinaryExpr': {
      const [a, b] = [scalar(e.left), scalar(e.right)]
      return e.op === '+' && typeof a === 'bigint' && typeof b === 'bigint' ? a + b : null
    }
    case 'CastExpr': return e.type.kind === 'PrimitiveType' ? scalar(e.expr) : null
    case 'IndexExpr': {
      const item = contents(e.object)?.[Number(scalar(e.index))]
      return item === undefined ? null : BigInt(item)
    }
    case 'SizeofExpr': return e.type.kind === 'PrimitiveType' && e.type.name === 'u64' ? 8n : null
    case 'MemberExpr': {
      if (e.member.kind !== 'field' || e.member.name !== 'len') return null
      const items = contents(e.object)
      return items ? BigInt(items.length) : null
    }
    default: return null
  }
}

// The bytes or numbers a string, or data by its name, holds
function contents(expr: AST.Expr): number[] | null {
  let e = bare(expr)
  if (e.kind === 'UnaryExpr' && e.op === '&') e = bare(e.operand)
  if (e.kind === 'LiteralExpr') return e.value.kind === 'string' ? [...e.value.bytes] : null
  if (e.kind === 'IdentExpr') return ARRAYS[e.name] ?? null
  if (e.kind === 'CastExpr') return contents(e.expr)
  if (e.kind === 'MemberExpr') return e.member.kind === 'type' || (e.member.kind === 'field' && e.member.name === 'ptr') ? contents(e.object) : null
  if (e.kind === 'SliceExpr') {
    const items = contents(e.object)
    return items && items.slice(e.start ? Number(scalar(e.start)) : 0, e.end ? Number(scalar(e.end)) : undefined)
  }
  return null
}

const times = (e: AST.RepeatExpr): AST.Expr[] => Array.from({ length: Number(scalar(e.count)) }, () => e.value)
const elementsOf = (e: AST.Expr): AST.Expr[] | null => e.kind === 'ArrayExpr' ? e.elements : e.kind === 'RepeatExpr' ? times(e) : null

function readBack(memory: ArrayBuffer, type: Shape, at: number, value: AST.Expr, top: 'data' | 'value'): void {
  const view = new DataView(memory)
  const wrong = (what: string): never => { throw new Wrong(what) }

  const number = (t: Shape & { kind: 'int' | 'float' | 'bool' }, at: number): bigint | number | boolean => {
    if (t.kind === 'bool') return view.getUint8(at) !== 0
    if (t.kind === 'float') return view.getFloat64(at, true)
    let v = 0n
    for (let i = t.size - 1; i >= 0; i--) v = (v << 8n) | BigInt(view.getUint8(at + i))
    return t.signed ? BigInt.asIntN(t.size * 8, v) : v
  }

  // One value of type `t` at `at`
  const one = (t: Shape, at: number, expr: AST.Expr): void => {
    const e = bare(expr)
    switch (t.kind) {
      case 'int': case 'float': case 'bool': {
        const v = scalar(e)
        if (v === null) { if (elementsOf(e) || contents(e) || e.kind === 'TupleExpr' || e.kind === 'UnaryExpr') wrong('no number'); throw new Unknown(`a number from ${e.kind}`) }
        if ((t.kind === 'bool') !== (typeof v === 'boolean')) wrong(`${v} for a ${t.kind}`)
        const got = number(t, at)
        const want = t.kind === 'float' ? Number(v) : t.kind === 'int' && !t.signed && typeof v === 'bigint' && v < 0n && e.kind === 'UnaryExpr' && e.op === '~' ? BigInt.asUintN(t.size * 8, v) : v
        if (got !== want) wrong(`${got} and not ${want}`)
        return
      }
      case 'struct': {
        const args = e.kind === 'TupleExpr' ? e.elements : e.kind === 'CallExpr' ? e.args : wrong(`a struct from ${e.kind}`)
        if (args.length !== t.fields.length) wrong('another number of fields')
        const { at: starts } = offsets(t)
        for (const [i, arg] of args.entries()) {
          const named = arg.name ? t.fields.findIndex((f) => f.name === arg.name) : -1
          const field = named >= 0 ? named : i
          one(t.fields[field].type, at + starts[field], arg.value!)
        }
        return
      }
      case 'enum': {
        const name = e.kind === 'IdentExpr' ? e.name : e.kind === 'CallExpr' && e.callee.kind === 'IdentExpr' ? e.callee.name : wrong(`a variant from ${e.kind}`)
        const tag = t.variants.findIndex((v) => v.name === name)
        if (tag < 0 || view.getUint8(at) !== tag) wrong(`tag ${view.getUint8(at)} for ${name}`)
        let from = at + 1
        for (const [i, f] of t.variants[tag].fields.entries()) { one(f, from, (e as AST.CallExpr).args[i].value!); from += sizeOf(f) }
        return
      }
      case 'array': { const n = run(t.of, at, e); if (n !== t.n) wrong(`${n} elements for ${t.n}`); return }
      default: address(t, view.getUint32(at, true), t.kind === 'slice' ? view.getUint32(at + 4, true) : 0, e)
    }
  }

  // The elements of type `t` from `at` on that `expr` is, and how many: each
  // one written, and a string's bytes among one-byte numbers
  const run = (t: Shape, at: number, expr: AST.Expr): number => {
    const e = bare(expr)
    if (e.kind === 'UnaryExpr' && e.op === '&') return run(t, at, e.operand)
    const items = elementsOf(e)
    if (!items) {
      const held = contents(e)
      if (!held) throw new Unknown(`elements from ${e.kind}`)
      const string = bytesOnly(e)
      const flat = flatSize(t)
      if (string ? !flat : t.kind !== 'int' || ![1, 4].includes(t.size)) wrong('elements of another type')
      const name = ident(e)
      const size = string ? 1 : t.kind === 'int' ? t.size : 1
      if (name === 'd32' ? size !== 4 : !string && size !== 1) wrong('elements of another size')
      for (const [i, v] of held.entries()) {
        const got = size === 4 ? view.getUint32(at + i * 4, true) : view.getUint8(at + i)
        if (got !== v) wrong(`${got} and not ${v}`)
      }
      const count = string ? held.length / sizeOf(t) : held.length
      if (!Number.isInteger(count)) wrong('a part of an element')
      return count
    }
    let n = 0
    for (const item of items) {
      const inner = bare(item)
      if (t.kind === 'int' && t.size === 1 && bytesOnly(inner)) n += run(t, at + n * sizeOf(t), inner)
      else { one(t, at + n * sizeOf(t), item); n++ }
    }
    return n
  }
  const flatSize = (t: Shape): boolean => t.kind === 'int' || (t.kind === 'array' && flatSize(t.of)) || (t.kind === 'struct' && !t.extern && t.fields.every((f) => flatSize(f.type)))
  const bytesOnly = (e: AST.Expr): boolean => { const x = bare(e); return x.kind === 'LiteralExpr' && x.value.kind === 'string' }
  const ident = (expr: AST.Expr): string | null => {
    const e = bare(expr)
    return e.kind === 'IdentExpr' ? e.name : e.kind === 'SliceExpr' || e.kind === 'MemberExpr' ? ident(e.object) : e.kind === 'CastExpr' ? ident(e.expr) : null
  }

  // An address, of one value or of many, and a slice's length
  const address = (t: Shape & { kind: 'pointer' | 'many' | 'slice' }, ptr: number, len: number, expr: AST.Expr): void => {
    const e = bare(expr)
    // (`mut` where an address goes is a cell of its own: one that holds none)
    const cell = !!(e as { mut?: boolean }).mut && !elementsOf(e)
    if (isNone(e) && (t.optional || !cell)) { if (!t.optional || ptr !== 0) wrong('not none'); return }
    if (t.optional && ptr === 0) wrong('none')
    if (e.kind === 'CastExpr') {
      const number = scalar(e.expr)
      if (number !== null) { if (BigInt(ptr) !== number) wrong(`address ${ptr}`); return }
    }
    if (t.kind === 'slice') {
      if (e.kind === 'TupleExpr' && e.elements.length === 2) {
        address({ kind: 'many', of: t.of }, ptr, 0, e.elements[0].value!)
        if (BigInt(len) !== scalar(e.elements[1].value!)) wrong(`length ${len}`)
        return
      }
      const n = run(t.of, ptr, e)
      if (n !== len) wrong(`length ${len} and not ${n}`)
      return
    }
    if (t.kind === 'many') { run(t.of, ptr, e); return }
    if (t.of.kind === 'array') { const n = run(t.of.of, ptr, e); if (n !== t.of.n) wrong(`${n} elements for ${t.of.n}`); return }
    const target = e.kind === 'UnaryExpr' && e.op === '&' ? bare(e.operand) : null
    if (target?.kind === 'IndexExpr') {
      const held = contents(target.object)
      if (!held) throw new Unknown('an element')
      if (number(t.of as Shape & { kind: 'int' }, ptr) !== BigInt(held[Number(scalar(target.index))])) wrong('another element')
      return
    }
    if (target) { one(t.of, ptr, target); return }
    if (e.kind === 'IdentExpr' && e.name === 'dn') { if (t.of !== u32 || view.getUint32(ptr, true) !== 5) wrong('not dn'); return }
    if (cell) { one(t.of, ptr, e); return }
    // A [*]T is a *T, to the first
    if (e.kind === 'MemberExpr' && contents(e)) { if (run(t.of, ptr, e) < 1) wrong('nothing there'); return }
    wrong(`a pointer from ${e.kind}`)
  }

  // A `data` with a pointer to one value written holds that value there
  if (top === 'data' && type.kind === 'pointer' && type.of.kind !== 'array') one(type.of, view.getUint32(at, true), value)
  else one(type, at, value)
}

// A program with `declaration`, `data a: T = value`, `global a: T = value` or
// `let a: T = value` (in a function). Its `f` writes over the data beside it,
// and then `a` where it is read.
const AT = 60000
export function readBackProgram(declaration: string): { source: string; type: string; kind: 'data' | 'global' | 'let' } | null {
  const [, kind, type] = /^(data|global|let) a: (.*?)(?: @ \d+)? = /.exec(declaration) ?? []
  if (!kind) return null
  const write = `  beside[..] = 255\n  let out = ${AT} as *mut ${type}\n  out.* = a\n}\nexport memory\n`
  const beside = 'data beside = mut [7:u8; 9]\n'
  const source = kind === 'let' ? `${READBACK_PRELUDE}${beside}export func f() {\n  ${declaration}\n${write}` : `${READBACK_PRELUDE}${declaration}\n${beside}export func f() {\n${write}`
  return { source, type, kind: kind as 'data' | 'global' | 'let' }
}

// Checks a declaration, and compiles and runs the program of one that the
// checker takes; throws where what is read is not its value, where two entries
// overlap, or where it is checked and not compiled, or has no metadata.
// `null` where it does not parse, the errors where it is refused.
export async function readsBack(declaration: string): Promise<string[] | Uint8Array | null> {
  const program = readBackProgram(declaration)
  const source = program?.source ?? `${READBACK_PRELUDE}${declaration}\nfunc g() { let q = a }\nexport func f() { g() }\n`
  const { module, errors } = parse(source)
  if (!module || errors.length > 0) return null
  const check = typecheck(module, { includeTests: false })
  if (check.errors.length > 0) return check.errors.map((e) => e.message)
  buildMeta(module, source, { checkResult: check })
  const entries = entriesOf(check)
  for (const [i, e] of entries.entries()) if (i > 0 && e.offset < entries[i - 1].end) throw new Wrong(`data at ${e.offset} overlaps data at ${entries[i - 1].offset} to ${entries[i - 1].end}`)
  const wasm = await wasmOfWat(moduleToWat(module, check))
  if (!program) return wasm
  const { instance } = await WebAssembly.instantiate(wasm as unknown as ArrayBuffer) as unknown as WebAssembly.WebAssemblyInstantiatedSource
  ;(instance.exports.f as () => void)()
  const value = program.kind === 'let'
    ? module.decls.flatMap((d) => d.kind === 'ExportDecl' && d.item.kind === 'FuncDecl' && d.item.body.kind === 'Block' ? d.item.body.stmts : []).flatMap((s) => s.kind === 'LetStmt' && s.value ? [s.value] : [])[0]
    : module.decls.flatMap((d) => (d.kind === 'DataDecl' && d.ident === 'a') || d.kind === 'GlobalDecl' ? d.value ?? [] : [])[0]
  readBack((instance.exports.memory as WebAssembly.Memory).buffer, shapeOf(program.type), AT, value, program.kind === 'data' ? 'data' : 'value')
  return wasm
}

// Where the data of a checked module lies, by address, without the empty
export function entriesOf(check: TypeCheckResult): { offset: number; end: number }[] {
  const { dataBuilder } = buildDataSection(check.literals, check.types, { calls: check.calls, constants: check.constants, fieldOrder: check.fieldOrder, variants: check.variants, payloads: check.payloads, cells: check.cells, writable: check.writable })
  return dataBuilder.result().entries.filter((e) => e.length > 0).map((e) => ({ offset: e.offset, end: e.offset + e.length }))
}
