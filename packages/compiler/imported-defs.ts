// The defs of other modules, put in for their names.
// The parser puts the value of a def of the file in for its name (inlineDef).
// What another file's def is, is known once that module is checked, so the
// parser leaves its name, and the name of a def of the file made of one, and
// records each as a use (Module.defUses): where one stands is the parser's
// to say, by the rules of a def of the file. This puts the values in at those
// uses before the module is checked, with the sign and the `mut` before one
// as the parser reads them before a value.

import type * as AST from './ast'
import { isMutLiteral, negatedLiteral } from './ast'

// (`own`: a def of the module, whose value has its places in it)
interface Def { value: AST.Expr; own: boolean }

// The most nodes of a value that was made by putting others in. Each def of a
// chain (def b = a | a, def c = b | b), through any number of modules, may be
// twice the one before it: past this it stays as it is written, its name a
// name with a constant.
const MOST = 500

// Gives the module itself where it imports no def, and a copy otherwise.
// `written`: what the def an import names was written as, null for one that
// stays a name, undefined for one that is refused. `tests`: whether the
// module's tests are checked.
export function putImportedDefs(given: AST.Module, written: (decl: AST.ImportDecl, item: AST.ImportItem) => AST.Expr | null | undefined, tests: boolean): AST.Module {
  if (!importsDef(given.decls)) return given
  const module = structuredClone(given)
  const useOf = new Map(module.defUses?.map((use) => [use.at, use.decl]))
  // What declares each def, by where it starts
  const declared = new Map<number, AST.DefDecl | (() => AST.Expr | null | undefined)>()
  const declare = (items: readonly (AST.Declaration | AST.TestItem)[]): void => {
    for (const each of items) {
      const item = each.kind === 'ExportDecl' ? each.item : each
      if (item.kind === 'DefDecl') declared.set(item.span.start, item)
      else if (item.kind === 'TestDecl') declare(item.children)
      else if (item.kind === 'ImportDecl') for (const of of item.items) if (of.item.kind === 'ImportDef') declared.set(of.item.span.start, () => written(item, of))
    }
  }
  declare(module.decls)

  const change = (node: object, to: object) => {
    for (const key of Object.keys(node)) delete (node as Record<string, unknown>)[key]
    Object.assign(node, to)
  }

  // How many names a value was put in for, in what is walked
  let puts = 0
  // The def declared at a place, where its value is put in for its name;
  // null for one that stays a name, 'refused' for one nothing is said of
  const defs = new Map<number, Def | 'refused' | null>()
  const defAt = (decl: number): Def | 'refused' | null => {
    let def = defs.get(decl)
    if (def !== undefined) return def
    // (a name stays one in its own value)
    defs.set(decl, null)
    const [by, count] = [declared.get(decl), puts]
    if (typeof by === 'function') {
      const value = by()
      def = value === undefined ? 'refused' : value && madeOfLiterals(value) ? { value, own: false } : null
    } else {
      def = by && put(by) && madeOfLiterals(by.value) ? { value: by.value, own: true } : null
    }
    defs.set(decl, def)
    puts = count
    return def
  }
  const walk = (tree: unknown): void => {
    if (Array.isArray(tree)) {
      for (const e of tree) walk(e)
      return
    }
    if (tree === null || typeof tree !== 'object' || tree instanceof Uint8Array) return
    const node = tree as AST.Expr | AST.Declaration | AST.BoundType
    const named = 'kind' in node && mutBefore(node as AST.Expr)
    if (named) {
      // mut n: mut goes on the literal n is, as the parser puts it on one
      // written there. Before anything else it is left on the name alone,
      // for the checker to refuse, unless nothing is said of the def.
      const { name, span, mut } = named
      const decl = useOf.get(span.start)
      delete named.mut
      walk(node)
      const value = node as AST.Expr
      const literal = isMutLiteral(value) ? value : value.kind === 'AnnotationExpr' && isMutLiteral(value.expr) ? value.expr : null
      if (literal) literal.mut = true
      else if (decl === undefined || defAt(decl) !== 'refused') change(node, { kind: 'IdentExpr', name, span, mut })
      return
    }
    switch (node.kind) {
      case 'BoundType':
        return
      case 'TestDecl':
        if (!tests) return
        break
      case 'DefDecl':
        put(node)
        return
      case 'IdentExpr': {
        const decl = useOf.get(node.span.start)
        const def = decl === undefined ? null : defAt(decl)
        if (!def || def === 'refused') return
        puts++
        // (the places of another module's value are none here: all of it is at the name)
        change(node, def.own ? { ...copyOf(def.value, null), span: { ...node.span } } : copyOf(def.value, node.span))
        return
      }
      case 'UnaryExpr': {
        // (a sign before a number is the number's)
        const before = puts
        walk(node.operand)
        const { operand } = node
        if (puts > before && node.op === '-' && operand.kind === 'LiteralExpr' && (operand.value.kind === 'int' || operand.value.kind === 'float')) {
          change(node, { ...operand, value: negatedLiteral(operand.value), span: { start: node.span.start, end: operand.span.end } })
        }
        return
      }
    }
    for (const [key, value] of Object.entries(node)) if (key !== 'span') walk(value)
  }

  // What a def's value names, put in it, once. Whether it stands for its name
  // then: not where that made it more than MOST, and it is as it was written.
  const done = new Map<AST.DefDecl, boolean>()
  const put = (def: AST.DefDecl): boolean => {
    const was = done.get(def)
    if (was !== undefined) return was
    done.set(def, false)
    const [before, value] = [puts, structuredClone(def.value)]
    walk(value)
    const grown = puts > before
    const stands = !grown || !madeOfLiterals(value) || size(value) <= MOST
    if (grown && stands) def.value = value
    puts = before
    done.set(def, stands)
    return stands
  }

  walk(module.decls)
  return module
}

// Whether a module or one of its tests imports a def
function importsDef(items: readonly (AST.Declaration | AST.TestItem)[]): boolean {
  return items.some((item) => (item.kind === 'TestDecl' ? importsDef(item.children) : item.kind === 'ImportDecl' && item.items.some(({ item: of }) => of.kind === 'ImportDef')))
}

// The name `mut` is written before, in `mut n`, `mut -n` and `mut n:T`, for
// the expression `mut` is written before
function mutBefore(expr: AST.Expr): AST.IdentExpr | null {
  let named = expr.kind === 'AnnotationExpr' ? expr.expr : expr
  while (named.kind === 'UnaryExpr' && named.op === '-') named = named.operand
  return named.kind === 'IdentExpr' && named.mut !== undefined ? named : null
}

// Whether a def's value is numbers and bools, operators, and types written on
// them, which name nothing. Anything else is a name, whose constant the
// checker knows.
function madeOfLiterals(e: AST.Expr): boolean {
  switch (e.kind) {
    case 'LiteralExpr': return e.param === undefined && (e.value.kind === 'int' || e.value.kind === 'float' || e.value.kind === 'bool')
    case 'UnaryExpr': return e.op !== '&' && madeOfLiterals(e.operand)
    case 'BinaryExpr': return madeOfLiterals(e.left) && madeOfLiterals(e.right)
    case 'CastExpr':
    case 'AnnotationExpr': return !holdsName(e.type) && madeOfLiterals(e.expr)
    case 'TupleExpr': return e.elements.length === 1 && !e.elements[0].name && e.elements[0].value !== null && madeOfLiterals(e.elements[0].value)
    default: return false
  }
}

// Whether a type names something (one that is resolved names nothing here)
function holdsName(tree: unknown): boolean {
  if (Array.isArray(tree)) return tree.some(holdsName)
  if (tree === null || typeof tree !== 'object') return false
  const { kind } = tree as AST.Expr | AST.Type
  return kind !== 'BoundType' && (kind === 'IdentExpr' || Object.values(tree).some(holdsName))
}

// How many nodes a value is, the types written in it too
function size(tree: unknown): number {
  if (Array.isArray(tree)) return tree.reduce((n: number, e) => n + size(e), 0)
  if (tree === null || typeof tree !== 'object' || tree instanceof Uint8Array) return 0
  const { kind } = tree as { kind?: string }
  if (kind === 'BoundType') return 1
  return Object.values(tree).reduce((n: number, e) => n + size(e), kind === undefined ? 0 : 1)
}

// A copy of a value made of literals, all of it at `span` if there is one.
// As the parser's copy of a def's value, it is no quote written there ('a').
export function copyOf<T>(tree: T, span: AST.Span | null): T {
  if (Array.isArray(tree)) return tree.map((e) => copyOf(e, span)) as T
  if (tree === null || typeof tree !== 'object') return tree
  // (a type that is resolved is one and the same everywhere)
  if ((tree as { kind?: string }).kind === 'BoundType') return span ? { ...tree, span } : tree
  return Object.fromEntries(Object.entries(tree).flatMap(([key, value]) => (key === 'quoted' ? [] : [[key, copyOf(span && (key === 'span' || key === 'opSpan') ? span : value, span)]]))) as T
}
