// The places where a program is taken at its word: what each says of an
// address, a length or a range is checked by nothing, in any build (`encantis
// check --unchecked`, reference 9.4).

import * as AST from './ast'
import { INSTANCE_STRIDE, isGenericDecl, type TypeCheckResult } from './checker'
import { isBool, type ResolvedType, typeAssignable, unwrap } from './types'

export interface UncheckedPlace {
  path: string
  offset: number
  what: string
}

export const UNCHECKED = {
  index: 'index of a many-pointer',
  length: 'length of a slice',
  address: 'pointer from a number',
  pointee: 'pointer to another type',
  range: 'cast to a range',
} as const

function isManyPointer(type: ResolvedType | undefined): boolean {
  const u = type && unwrap(type)
  if (u?.kind !== 'pointer') return false
  const to = unwrap(u.pointee)
  return to.kind === 'array' && to.sizes === null
}
const isSlice = (type: ResolvedType | undefined) => !!type && unwrap(type).kind === 'slice'
// A slice, or a pointer to one, whose .len is the slice's
function reachesSlice(type: ResolvedType | undefined): boolean {
  const u = type && unwrap(type)
  return isSlice(u?.kind === 'pointer' ? u.pointee : u)
}

// Each place in the code of a program, checked without its tests, once,
// however many instances of a generic have it: the entry module's first, then
// each other's, in the order they are written.
export function uncheckedPlaces(modules: Iterable<readonly [string, AST.Module]>, results: ReadonlyMap<string, TypeCheckResult>): UncheckedPlace[] {
  return [...modules].flatMap(([path, module]) => {
    const result = results.get(path)
    if (!result) return []
    const found = new Map<string, UncheckedPlace>()
    const note = (at: number, what: string) => {
      const offset = at % INSTANCE_STRIDE
      found.set(`${offset} ${what}`, { path, offset, what })
    }
    const typeOf = (expr: AST.Expr) => result.exprTypes.get(expr)
    const visitor: AST.ASTVisitor = {
      // (a generic is its instances, which are walked below)
      visitFuncDecl: (decl) => (isGenericDecl(decl) ? false : undefined),
      visitIndexExpr(expr) {
        if (isManyPointer(typeOf(expr.object))) note(expr.index.span.start, UNCHECKED.index)
      },
      visitSliceExpr(expr) {
        if (isManyPointer(typeOf(expr.object))) note((expr.end ?? expr).span.start, UNCHECKED.length)
      },
      visitTupleExpr(expr) {
        if (isSlice(result.coercions.get(expr) ?? typeOf(expr)) && expr.elements.length === 2) note(expr.span.start, UNCHECKED.length)
      },
      visitAssignmentStmt({ target }) {
        if (target.kind === 'MemberExpr' && target.member.kind === 'field' && (target.member.name === 'len' || target.member.name === 'ptr') && reachesSlice(typeOf(target.object))) note(target.span.start, UNCHECKED.length)
        // (the walk leaves the target out)
        if (target.kind === 'MemberExpr' || target.kind === 'IndexExpr' || target.kind === 'SliceExpr') AST.walkExpr(target, visitor)
      },
      visitCastExpr(expr) {
        const [from, to] = [typeOf(expr.expr), typeOf(expr)]
        if (!from || !to) return
        const [a, b] = [unwrap(from), unwrap(to)]
        if (b.kind === 'pointer') {
          if (a.kind === 'primitive' || a.kind === 'func') note(expr.opSpan.start, UNCHECKED.address)
          else if (a.kind === 'pointer' && !typeAssignable(to, from)) note(expr.opSpan.start, UNCHECKED.pointee)
        } else if (b.kind === 'primitive' && b.max !== undefined && !(isBool(a) ? b.max >= 2n : typeAssignable(b, a)) && !result.castsInRange.has(expr)) {
          note(expr.opSpan.start, UNCHECKED.range)
        }
      },
    }
    AST.walkModule(module, visitor)
    for (const { decl } of result.instances) AST.walkFuncBody(decl.body, visitor)
    return [...found.values()].sort((a, b) => a.offset - b.offset)
  })
}
