// What the numbers of a generic reach in its body: its comptime value
// parameters, and the sizes of its type parameters. Where the body is checked
// for no number in particular (the checker's checkGenericBody), only what a
// number reaches can be granted to it; the rest is checked as any code is.
//
// This reads the syntax alone, and errs on the side of reaching: a variable is
// reached where its type names a number, where it is given a value one
// reaches, and where it is compared with one (which gives it a range).

import type * as AST from './ast'

// 0: no number. 1: the type written for it names one (p: *[n]u8, and so p[i]),
// which is all a number decides of it. 2: a number may also decide what is
// known of its value: that it is a constant, or the range it has.
export type Reach = 0 | 1 | 2

const COMPARISONS: ReadonlySet<string> = new Set(['<', '<=', '>', '>=', '==', '!='])

// `decl` is the copy of a generic the check is made of, and `comptime` its
// comptime parameters, which the copy is without: `values` are the names of
// those that are numbers. `sized`: whether a call of the module's function of
// this name may be of a type that has the size of a type argument in it.
export function numberReach(decl: AST.FuncDecl, comptime: readonly AST.Field[], values: readonly string[], sized: (name: string) => boolean): (node: unknown) => Reach {
  const names = new Map<string, Reach>(values.map((name) => [name, 2]))
  let known = new WeakMap<object, Reach>()
  let changed = true
  const raise = (name: string | null, to: Reach) => {
    if (name === null || (names.get(name) ?? 0) >= to) return
    names.set(name, to)
    changed = true
  }
  // The names whose type may have a type parameter in it: a view of such
  // memory, or as such a type, has as many elements as the size of one gives
  const typed = new Set<string>()
  const ofParam = (node: unknown): boolean => {
    if (Array.isArray(node)) return node.some(ofParam)
    if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return false
    const n = node as { kind?: string; name?: unknown }
    if (n.kind === 'BoundType') return true
    if ((n.kind === 'IdentExpr' || n.kind === 'Arg') && typed.has(n.name as string)) return true
    return Object.entries(n).some(([key, value]) => key !== 'span' && ofParam(value))
  }
  const typeNames = (found: readonly (string | null)[], from: unknown) => {
    if (found.every((name) => name === null || typed.has(name)) || !ofParam(from)) return
    for (const name of found) if (name !== null) typed.add(name)
    changed = true
  }
  const raiseAll = (node: unknown) => {
    for (const name of namesIn(node)) raise(name, 2)
  }

  const visit = (node: unknown): Reach => {
    if (Array.isArray(node)) return node.reduce<Reach>((most, n) => Math.max(most, visit(n)) as Reach, 0)
    if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return 0
    const found = reached(node as AST.Expr)
    known.set(node, found)
    return found
  }
  // Every part is visited, for what it says of the names in it
  const parts = (node: object): Reach => {
    let any = false
    for (const [key, value] of Object.entries(node)) if (key !== 'span' && visit(value) > 0) any = true
    return any ? 2 : 0
  }
  type Node = AST.Expr | AST.Statement | AST.Type | AST.Field | AST.Arg | AST.ElifBranch | AST.IdentPattern
  const reached = (node: Node): Reach => {
    switch (node.kind) {
      // A type parameter, resolved
      case 'BoundType':
        return 0
      case 'LiteralExpr':
        return node.param === undefined ? 0 : 2
      case 'IdentExpr':
      case 'IdentPattern':
        return names.get(node.name) ?? 0
      case 'SizeofExpr':
        return 2
      // (the body of a generic type may have the size of a parameter in it)
      case 'TypeApply':
        return parts(node) > 0 || holdsType(node.args) ? 2 : 0
      case 'Arg':
        return node.value === null ? names.get(node.name ?? '') ?? 0 : visit(node.value)
      case 'GroupExpr':
        return visit(node.expr)
      case 'TupleExpr':
        return node.elements.length === 1 && !node.elements[0].name ? visit(node.elements[0]) : parts(node)
      case 'MemberExpr': {
        const object = visit(node.object)
        const { member } = node
        if (member.kind === 'type') return object > 0 || visit(member.type) > 0 || ofParam(node) ? 2 : 0
        // (the length of a *[n]T is n)
        return object === 1 && member.kind === 'field' && member.name === 'len' ? 2 : object
      }
      case 'IndexExpr': {
        const [object, index] = [visit(node.object), visit(node.index)]
        return object > 0 ? object : index > 0 ? 2 : 0
      }
      case 'CallExpr': {
        const { callee } = node
        const name = callee.kind === 'IdentExpr' ? callee.name : callee.kind === 'MemberExpr' && callee.member.kind === 'field' ? callee.member.name : null
        return parts(node) > 0 || (name !== null && sized(name)) || (name === 'view' && ofParam(node)) ? 2 : 0
      }
      case 'Field':
        typeNames([node.ident], node.type)
        if (visit(node.type) === 0) return 0
        raise(node.ident, 1)
        return 2
      case 'BinaryExpr': {
        const found = parts(node)
        if (found > 0 && COMPARISONS.has(node.op)) raiseAll([node.left, node.right])
        return found
      }
      case 'LetStmt':
      case 'PatternAssign': {
        const given = Math.max(visit(node.value), node.kind === 'LetStmt' ? visit(node.type) : 0)
        if (given > 0) for (const name of setNames(node.pattern)) raise(name, 2)
        if (node.kind === 'LetStmt') typeNames(setNames(node.pattern), [node.type, node.value])
        return parts(node)
      }
      case 'AssignmentStmt': {
        // (which element is written, too, is a number's to say)
        const target = node.target
        const given = visit(node.value) > 0 || placeIndexes(target).some((i) => visit(i) > 0)
        if (given) for (const name of target.kind === 'IdentPattern' || target.kind === 'TuplePattern' ? setNames(target) : rootOf(target)) raise(name, 2)
        return parts(node)
      }
      case 'ForStmt':
        typeNames([node.binding.value, node.binding.index], node.iterable)
        if (visit(node.iterable) > 0) {
          raise(node.binding.value, 2)
          raise(node.binding.index, 2)
        }
        return parts(node)
      case 'IfExpr':
      case 'ElifBranch':
        // if let x = p[i] checks i, and gives x what p holds
        if (node.pattern) typeNames(boundBy(node.pattern), node.condition)
        if (node.pattern && visit(node.condition) > 0) {
          raiseAll(node.condition)
          for (const name of boundBy(node.pattern)) raise(name, 2)
        }
        return parts(node)
      case 'FuncDecl': {
        const found = parts(node)
        if (found > 0) raise(node.ident, 2)
        return found
      }
      default:
        return parts(node)
    }
  }
  while (changed) {
    changed = false
    known = new WeakMap()
    visit(comptime)
    visit(decl)
  }
  return (node) => (node !== null && typeof node === 'object' ? known.get(node) : undefined) ?? visit(node)
}

// The variables read anywhere in an expression
function namesIn(node: unknown, found: string[] = []): string[] {
  if (Array.isArray(node)) for (const n of node) namesIn(n, found)
  else if (node !== null && typeof node === 'object' && !(node instanceof Uint8Array)) {
    const n = node as AST.Expr | AST.Arg | AST.BoundType
    if (n.kind === 'BoundType') return found
    if (n.kind === 'IdentExpr' || (n.kind === 'Arg' && n.value === null && n.name)) found.push(n.name as string)
    for (const [key, value] of Object.entries(n)) if (key !== 'span') namesIn(value, found)
  }
  return found
}

// Whether a type that may be a type parameter is written in a type
function holdsType(node: unknown): boolean {
  if (Array.isArray(node)) return node.some(holdsType)
  if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return false
  const { kind } = node as { kind?: string }
  if (kind === 'BoundType') return true
  return kind === 'TypeRef' || Object.entries(node).some(([key, value]) => key !== 'span' && holdsType(value))
}

// The names a pattern sets or binds
function setNames(pattern: AST.Pattern): string[] {
  if (pattern.kind === 'IdentPattern') return [pattern.name]
  return pattern.elements.flatMap((e) => (e.kind === 'positional' ? setNames(e.pattern) : [e.binding ?? e.field]))
}

// The indexes and ranges on the way to a place that is written
function placeIndexes(target: AST.Expr | AST.LValue): AST.Expr[] {
  if (target.kind === 'IndexExpr') return [target.index, ...placeIndexes(target.object)]
  if (target.kind === 'SliceExpr') return [...(target.start ? [target.start] : []), ...(target.end ? [target.end] : []), ...placeIndexes(target.object)]
  return target.kind === 'MemberExpr' ? placeIndexes(target.object) : target.kind === 'GroupExpr' ? placeIndexes(target.expr) : []
}

// The variable a place that is written is part of
function rootOf(target: AST.Expr): string[] {
  if (target.kind === 'IdentExpr') return [target.name]
  if (target.kind === 'IndexExpr' || target.kind === 'SliceExpr' || target.kind === 'MemberExpr') return rootOf(target.object)
  return namesIn(target)
}

// The names the pattern of an if let binds
function boundBy(pattern: AST.LetPattern): string[] {
  if (pattern.kind === 'binding') return [pattern.name]
  if (pattern.kind === 'variant') return []
  return pattern.elements.flatMap((part) => (part.kind === 'namedShort' ? [part.field] : part.pattern.kind === 'binding' ? [part.pattern.name] : []))
}
