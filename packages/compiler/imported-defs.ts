// The defs of other modules, put in for their names as literals.
// The parser does it for the defs of the file it reads (inlineDef); what
// another file's def is, is known once that module is checked, so this runs
// before each module is checked, and by the parser's rules: a name is the
// value after the import, and anywhere in a body or a type. So is a def of the
// module that is made of one.

import type * as AST from './ast'
import { negatedLiteral } from './ast'

// (`own`: a def of the module, whose value has its places in it)
interface Def { value: AST.Expr; decl: number; own: boolean }
// (null: a name that stays one, or that is something else in a test that
// declares it; 'refused': one that nothing is known of, nor said)
type Defs = Map<string, Def | null | 'refused'>
type Below = 'none' | 'types' | 'all'

// Gives the module itself where it imports no def, and a copy otherwise.
// `written`: what the def an import names was written as, null for one that
// stays a name, undefined for one that is refused. `refuse`: `mut` before a name
// that is no literal. `tests`: whether the module's tests are checked.
export function putImportedDefs(given: AST.Module, written: (decl: AST.ImportDecl, item: AST.ImportItem) => AST.Expr | null | undefined, refuse: (name: AST.IdentExpr) => void, tests: boolean): AST.Module {
  if (importedDefNames(given.decls).size === 0) return given
  const module = structuredClone(given)
  const uses: AST.DefUse[] = []
  const change = (node: object, to: object) => {
    for (const key of Object.keys(node)) delete (node as Record<string, unknown>)[key]
    Object.assign(node, to)
  }

  let defs: Defs = new Map()
  let ofModule: Defs = new Map()
  // The def a name is. `below`: whether one declared below it is known: 'all'
  // are in a body, and those imported are in a type.
  const defOf = (name: string, below: Below) => {
    const def = defs.get(name)
    if (def !== undefined || below === 'none') return def
    const later = ofModule.get(name)
    return below === 'types' && later && later !== 'refused' && later.own ? undefined : later
  }

  const declare = (node: AST.ImportDecl | AST.DefDecl) => {
    if (node.kind === 'DefDecl') {
      defs.set(node.ident, literals(node.value) < Infinity ? { value: node.value, decl: node.span.start, own: true } : null)
      return
    }
    for (const item of node.items) {
      const { ident } = item.item
      const value = item.item.kind === 'ImportDef' ? written(node, item) : null
      if (typeof ident !== 'string') continue
      defs.set(ident, value === undefined ? 'refused' : value && literals(value) < Infinity ? { value, decl: item.item.span.start, own: false } : null)
    }
  }

  // (`typed`: a type is written after it)
  let judging = false
  const walk = (tree: unknown, below: Below, typed = false): void => {
    if (Array.isArray(tree)) {
      for (const e of tree) walk(e, below)
      return
    }
    if (tree === null || typeof tree !== 'object' || tree instanceof Uint8Array) return
    const node = tree as AST.Expr | AST.Declaration | AST.TestItem | AST.Arg | AST.BoundType
    switch (node.kind) {
      case 'BoundType':
        return
      case 'IdentExpr': {
        const def = defOf(node.name, below)
        if (!def || def === 'refused') {
          if (node.mut && judging && !def) refuse(node)
          return
        }
        const value = writtenAt(def, node.span)
        if (node.mut) {
          // (mut goes on the literal itself, as the parser puts it)
          const literal = value.kind === 'AnnotationExpr' && !typed ? value.expr : value
          if (literal.kind !== 'LiteralExpr' && literal.kind !== 'TupleExpr') {
            if (judging) refuse(node)
            return
          }
          literal.mut = true
        }
        uses.push({ decl: def.decl, at: node.span.start })
        change(node, value)
        return
      }
      case 'Arg': {
        // The value of (n:) is the second n in (n: n)
        const def = node.value === null && node.name ? defOf(node.name, below) : undefined
        if (def && def !== 'refused') {
          uses.push({ decl: def.decl, at: node.span.start })
          const { start } = node.span
          change(node, { ...node, value: writtenAt(def, { start, end: start + (node.name as string).length }) })
          return
        }
        break
      }
      case 'UnaryExpr': {
        // (a sign before a number is the number's)
        const signs = node.op === '-' && node.operand.kind !== 'LiteralExpr'
        walk(node.operand, below)
        const { operand } = node
        if (signs && operand.kind === 'LiteralExpr' && (operand.value.kind === 'int' || operand.value.kind === 'float')) {
          change(node, { ...operand, value: negatedLiteral(operand.value), span: { start: node.span.start, end: operand.span.end } })
        }
        return
      }
      case 'AnnotationExpr':
        walk(node.type, below)
        walk(node.expr, below, true)
        return
      case 'AssignmentStmt': {
        // What is assigned to is a place, with the name it is written with
        let place: unknown = node.target
        for (let p = place as AST.Expr; p.kind === 'MemberExpr' || p.kind === 'IndexExpr' || p.kind === 'SliceExpr'; p = p.object) {
          walk(Object.entries(p).flatMap(([key, value]) => (key === 'object' || key === 'span' ? [] : [value])), below)
          place = null
        }
        if (place !== null && (place as AST.Expr).kind !== 'IdentExpr') walk(place, below)
        walk(node.value, below)
        return
      }
      case 'ImportDecl':
        walk(node.items, below)
        declare(node)
        return
      case 'DefDecl':
        put(node, below)
        declare(node)
        return
      case 'TestDecl': {
        if (!tests) return
        // A def of a test is the test's
        const outer = defs
        defs = new Map(outer)
        for (const child of node.children) {
          walk(child, DECLARATIONS.has(child.kind) ? 'none' : 'all')
          if ((child.kind === 'DataDecl' || child.kind === 'FuncDecl') && child.ident) defs.set(child.ident, null)
        }
        defs = outer
        return
      }
    }
    const inside = below === 'none' && TYPES.has(node.kind) ? 'types' : below
    for (const [key, value] of Object.entries(node)) if (key !== 'span') walk(value, node.kind === 'FuncDecl' && key === 'body' ? 'all' : inside)
  }

  // What a def's value names, put in it, unless that makes it more than MOST:
  // each def of a chain (def b = a + a, def c = b + b), through any number of
  // modules, may be twice the one before it. It stays as it is then, and its
  // name a name.
  const put = (def: AST.DefDecl, below: Below) => {
    const [value, count] = [copyOf(def.value, null), uses.length]
    walk(def.value, below)
    if (uses.length === count || literals(def.value) <= MOST) return
    def.value = value
    uses.length = count
  }

  // The module's defs first, each seeing those above it, for the bodies and
  // types that use one declared below them
  for (const decl of module.decls) if (decl.kind === 'ImportDecl') declare(decl)
  ofModule = defs
  defs = new Map()
  for (const decl of module.decls) {
    const item = decl.kind === 'ExportDecl' ? decl.item : decl
    if (item.kind === 'ImportDecl' || item.kind === 'DefDecl') walk(item, 'none')
  }
  ofModule = defs
  defs = new Map()
  judging = true
  walk(module.decls, 'none')
  const known = new Set(module.defUses?.map((use) => use.at))
  const all = [...(module.defUses ?? []), ...uses.filter((use) => !known.has(use.at))]
  if (all.length > 0) module.defUses = all
  return module
}

// What a test holds besides statements, which are code as a body is
const DECLARATIONS: ReadonlySet<string> = new Set(['ImportDecl', 'DefDecl', 'DataDecl', 'GlobalDecl', 'TypeDecl', 'TypeFuncDecl', 'FuncDecl', 'TestDecl'])

const TYPES: ReadonlySet<string> = new Set(['PrimitiveType', 'PointerType', 'IndexedType', 'CompositeType', 'TypeApply', 'OptionalType', 'BoundType', 'FuncType'])

// The names a module and its tests import defs under
export function importedDefNames(items: readonly (AST.Declaration | AST.TestItem)[], names = new Set<string>()): Set<string> {
  for (const item of items) {
    if (item.kind === 'TestDecl') importedDefNames(item.children, names)
    else if (item.kind === 'ImportDecl') for (const { item: def } of item.items) if (def.kind === 'ImportDef') names.add(def.ident)
  }
  return names
}

const MOST = 64

// How many literals a def's value is made of, where it is numbers and bools,
// operators, and types written on them; Infinity where it is anything else.
// One that names something stays a name, whose constant the checker knows.
function literals(e: AST.Expr): number {
  switch (e.kind) {
    case 'LiteralExpr': return e.param === undefined && (e.value.kind === 'int' || e.value.kind === 'float' || e.value.kind === 'bool') ? 1 : Infinity
    case 'UnaryExpr': return e.op === '&' ? Infinity : literals(e.operand)
    case 'BinaryExpr': return literals(e.left) + literals(e.right)
    case 'CastExpr':
    case 'AnnotationExpr': return holdsName(e.type) ? Infinity : literals(e.expr)
    case 'TupleExpr': return e.elements.length === 1 && !e.elements[0].name && e.elements[0].value !== null ? literals(e.elements[0].value) : Infinity
    default: return Infinity
  }
}

// Whether a type names a def that was not put in
function holdsName(tree: unknown): boolean {
  if (Array.isArray(tree)) return tree.some(holdsName)
  if (tree === null || typeof tree !== 'object') return false
  const { kind } = tree as AST.Expr | AST.Type
  return kind !== 'BoundType' && (kind === 'IdentExpr' || Object.values(tree).some(holdsName))
}

// A copy of a def's value where its name is written. The places of another
// module's are none here: all of it is at the name.
function writtenAt({ value, own }: Def, span: AST.Span): AST.Expr {
  return { ...copyOf(value, own ? null : span), span: { ...span } }
}

// A copy of a part of the tree, all of it at `span` if there is one
export function copyOf<T>(tree: T, span: AST.Span | null): T {
  if (Array.isArray(tree)) return tree.map((e) => copyOf(e, span)) as T
  if (tree === null || typeof tree !== 'object') return tree
  // (a type that is resolved is one and the same everywhere)
  if ((tree as { kind?: string }).kind === 'BoundType') return span ? { ...tree, span } : tree
  return Object.fromEntries(Object.entries(tree).map(([key, value]) => [key, copyOf(span && (key === 'span' || key === 'opSpan') ? span : value, span)])) as T
}
