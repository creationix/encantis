// What a literal written to memory is written as, where it is one byte over
// and over (reference 11.4). The checker asks when it counts a function's
// registers and the code generator when it writes the code, so that a
// literal the one counts nothing for is one the other never holds.

import type * as AST from './ast'
import { argValue } from './ast'
import type { StoredValue } from './checker'
import { type ResolvedType, byteSize, isValueArray, sameInMemory, unwrap } from './types'

// The most parts of a value that loads and stores move from one place in
// memory to another, or store as zeros: from six on, one memory.copy or
// memory.fill is smaller and not slower (measured in V8, #690).
export const MOST_MOVED = 5

export interface LiteralTables {
  constants: ReadonlyMap<AST.Expr, StoredValue>
  // What [x; N] repeats, and the values a call that makes a struct is given
  repeats: (expr: AST.RepeatExpr) => number
  fieldsOf: (call: AST.CallExpr) => readonly AST.Arg[] | null
}

// The byte a literal is made of, where it is constants whose bytes are all
// the same one (zeros, [true; 8], 0xffff); null for any other value
export function literalByte(expr: AST.Expr, type: ResolvedType, tables: LiteralTables): number | null {
  if (!sameInMemory(type, type)) return null
  const u = unwrap(type)
  const each = (parts: Iterable<[AST.Expr | null, ResolvedType]>): number | null => {
    let byte: number | null = null
    for (const [part, of] of parts) {
      const b = part && literalByte(part, of, tables)
      if (b === null || (byte !== null && b !== byte)) return null
      byte = b
    }
    return byte
  }
  let value = expr
  let constant = tables.constants.get(value)
  while (!constant && (value.kind === 'AnnotationExpr' || (value.kind === 'TupleExpr' && value.elements.length === 1 && !value.elements[0].name))) {
    const inner = value.kind === 'AnnotationExpr' ? value.expr : argValue(value.elements[0])
    // ((x) is x, but for a struct of one field, which is what it is given)
    if (!inner || (value.kind === 'TupleExpr' && u.kind === 'tuple' && u.fields.length === 1)) break
    value = inner
    constant = tables.constants.get(value)
  }
  if (u.kind === 'array' && isValueArray(u)) {
    if (value.kind === 'RepeatExpr') return tables.repeats(value) > 0 ? literalByte(value.value, u.element, tables) : null
    return value.kind === 'ArrayExpr' ? each(value.elements.map((e) => [e, u.element])) : null
  }
  if (u.kind === 'tuple') {
    const given = value.kind === 'TupleExpr' ? value.elements : value.kind === 'CallExpr' ? tables.fieldsOf(value) : null
    if (!given || given.length !== u.fields.length) return null
    return each(given.map((arg, i) => {
      const field = arg.name ? u.fields.find((f) => f.name === arg.name) : u.fields[i]
      return field ? [argValue(arg), field.type] : [null, type]
    }))
  }
  const size = byteSize(u)
  const given = constant ?? (value.kind === 'LiteralExpr' ? value.value : null)
  if (u.kind !== 'primitive' || !given || !size) return null
  if (given.kind === 'bool') return Number(given.value)
  if (given.kind === 'float') return Object.is(given.value, 0) ? 0 : null
  if (given.kind !== 'int') return null
  if (u.name.startsWith('f')) return given.value === 0n ? 0 : null
  const bits = BigInt.asUintN(size * 8, given.value)
  const byte = bits & 0xffn
  return bits === byte * ((1n << BigInt(size * 8)) - 1n) / 255n ? Number(byte) : null
}
