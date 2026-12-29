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
// (null: a name that is something else there, in a test that declares it)
type Defs = Map<string, Def | null>

// Gives the module itself where it imports no def, and a copy otherwise.
// `literal`: what the def an import names was written as, or null for one
// that stays a name.
export function putImportedDefs(given: AST.Module, literal: (decl: AST.ImportDecl, item: AST.ImportItem) => AST.Expr | null): AST.Module {
  if (importedDefNames(given.decls).size === 0) return given
  const module = structuredClone(given)
  const uses: AST.DefUse[] = []
  const change = (node: object, to: object) => {
    for (const key of Object.keys(node)) delete (node as Record<string, unknown>)[key]
    Object.assign(node, to)
  }

  let defs: Defs = new Map()
  let ofModule: Defs = new Map()
  const defOf = (name: string, body: boolean) => {
    const def = defs.get(name)
    return def === undefined && body ? ofModule.get(name) : def
  }

  const declare = (node: AST.ImportDecl | AST.DefDecl) => {
    if (node.kind === 'DefDecl') {
      defs.set(node.ident, literals(node.value) <= MOST ? { value: node.value, decl: node.span.start, own: true } : null)
      return
    }
    for (const item of node.items) {
      const { ident } = item.item
      const value = item.item.kind === 'ImportDef' ? literal(node, item) : null
      if (typeof ident === 'string') defs.set(ident, value && literals(value) <= MOST ? { value, decl: item.item.span.start, own: false } : null)
    }
  }

  // (`typed`: a type is written after it)
  const walk = (tree: unknown, body: boolean, typed = false): void => {
    if (Array.isArray(tree)) {
      for (const e of tree) walk(e, body)
      return
    }
    if (tree === null || typeof tree !== 'object' || tree instanceof Uint8Array) return
    const node = tree as AST.Expr | AST.Declaration | AST.TestItem | AST.Arg
    switch (node.kind) {
      case 'IdentExpr': {
        const def = defOf(node.name, body)
        if (!def) return
        const value = writtenAt(def, node.span)
        if (node.mut) {
          // (mut goes on the literal itself, as the parser puts it)
          const written = value.kind === 'AnnotationExpr' && !typed ? value.expr : value
          if (written.kind !== 'LiteralExpr' && written.kind !== 'TupleExpr') return
          written.mut = true
        }
        uses.push({ decl: def.decl, at: node.span.start })
        change(node, value)
        return
      }
      case 'Arg': {
        // The value of (n:) is the second n in (n: n)
        const def = node.value === null && node.name ? defOf(node.name, body) : undefined
        if (def) {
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
        walk(node.operand, body)
        const { operand } = node
        if (signs && operand.kind === 'LiteralExpr' && (operand.value.kind === 'int' || operand.value.kind === 'float')) {
          change(node, { ...operand, value: negatedLiteral(operand.value), span: { start: node.span.start, end: operand.span.end } })
        }
        return
      }
      case 'AnnotationExpr':
        walk(node.type, body)
        walk(node.expr, body, true)
        return
      case 'AssignmentStmt': {
        // What is assigned to is a place, with the name it is written with
        let place: unknown = node.target
        for (let p = place as AST.Expr; p.kind === 'MemberExpr' || p.kind === 'IndexExpr' || p.kind === 'SliceExpr'; p = p.object) {
          walk(Object.entries(p).flatMap(([key, value]) => (key === 'object' || key === 'span' ? [] : [value])), body)
          place = null
        }
        if (place !== null && (place as AST.Expr).kind !== 'IdentExpr') walk(place, body)
        walk(node.value, body)
        return
      }
      case 'ImportDecl':
        walk(node.items, body)
        declare(node)
        return
      case 'DefDecl':
        walk(node.value, body)
        declare(node)
        return
      case 'TestDecl': {
        // A def of a test is the test's
        const outer = defs
        defs = new Map(outer)
        for (const child of node.children) {
          walk(child, !DECLARATIONS.has(child.kind))
          if ((child.kind === 'DataDecl' || child.kind === 'FuncDecl') && child.ident) defs.set(child.ident, null)
        }
        defs = outer
        return
      }
    }
    // (a type names a def wherever it is declared)
    const all = body || TYPES.has(node.kind)
    for (const [key, value] of Object.entries(node)) if (key !== 'span') walk(value, all || (node.kind === 'FuncDecl' && key === 'body'))
  }

  // The module's defs first, each seeing those above it, for the bodies and
  // types that use one declared below them
  for (const decl of module.decls) if (decl.kind === 'ImportDecl') declare(decl)
  ofModule = defs
  defs = new Map()
  for (const decl of module.decls) {
    const item = decl.kind === 'ExportDecl' ? decl.item : decl
    if (item.kind === 'ImportDecl' || item.kind === 'DefDecl') walk(item, false)
  }
  ofModule = defs
  defs = new Map()
  walk(module.decls, false)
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

// How many literals a def's value is made of, where it is numbers and bools,
// operators, and types of the language's own on them; Infinity where it is
// anything else. One that names something stays a name, whose constant the
// checker knows, and so does one of more than MOST: each def of a chain
// (def b = a + a, def c = b + b) may be twice the one before it.
const MOST = 64
function literals(e: AST.Expr): number {
  switch (e.kind) {
    case 'LiteralExpr': return e.param === undefined && (e.value.kind === 'int' || e.value.kind === 'float' || e.value.kind === 'bool') ? 1 : Infinity
    case 'UnaryExpr': return e.op === '&' ? Infinity : literals(e.operand)
    case 'BinaryExpr': return literals(e.left) + literals(e.right)
    case 'CastExpr':
    case 'AnnotationExpr': return e.type.kind === 'PrimitiveType' ? literals(e.expr) + (e.type.bound ? literals(e.type.bound) : 0) : Infinity
    case 'TupleExpr': return e.elements.length === 1 && !e.elements[0].name && e.elements[0].value !== null ? literals(e.elements[0].value) : Infinity
    default: return Infinity
  }
}

// A copy of a def's value where its name is written. The places of another
// module's are none here: all of it is at the name.
function writtenAt({ value, own }: Def, span: AST.Span): AST.Expr {
  return { ...copyOf(value, own ? null : span), span: { ...span } }
}
function copyOf<T>(tree: T, span: AST.Span | null): T {
  if (Array.isArray(tree)) return tree.map((e) => copyOf(e, span)) as T
  if (tree === null || typeof tree !== 'object') return tree
  return Object.fromEntries(Object.entries(tree).map(([key, value]) => [key, copyOf(span && (key === 'span' || key === 'opSpan') ? span : value, span)])) as T
}
