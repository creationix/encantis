import * as ohm from 'ohm-js'
import type * as AST from './ast'
import { isMutLiteral, negatedLiteral } from './ast'
import type { Span } from './ast'
import { isSourceImport } from './loader'
import { decimalF32, hexToBytes } from './utils'

// A def seen so far: its value, and where its declaration starts. One a
// module imports has no value here (null): what it is, is known once the
// module that declares it is checked. `later`: that one, and a def of the
// file whose value names one. Their names stay names, recorded as uses, and
// the checker puts the values in (imported-defs.ts).
interface Def { value: AST.Expr | null; decl: number; later: boolean }
// Per-parse defs map used to inline def values during parsing: null for a
// name that data of a test has taken, which is no def in the rest of the test
let currentDefs: Map<string, Def | null> = new Map()
// Where each def was inlined: the uses of the defs (Module.defUses)
let currentDefUses: AST.DefUse[] = []
// Every def of the module, for the code of a body: a body sees the defs
// declared below it too (3), while a value worked out when the program is
// compiled sees only those above it.
let moduleDefs: typeof currentDefs = new Map()
// How many bodies (a function's, a test's items) the parse is inside
let bodyDepth = 0
// The names left for the checker as uses of a def known later, and how many
let laterNames = new WeakSet<AST.Expr>()
let laterUses = 0

export function resetDefs(): void {
  currentDefs = new Map()
  moduleDefs = new Map()
  currentDefUses = []
  bodyDepth = 0
  laterNames = new WeakSet()
  laterUses = 0
}

// Runs `parse` as the code of a body
function inBody<T>(parse: () => T): T {
  bodyDepth++
  try {
    return parse()
  } finally {
    bodyDepth--
  }
}


// Types for access suffixes parsed from grammar
type AccessSuffix =
  | { kind: 'field'; name: string }
  | { kind: 'tupleIndex'; value: number }
  | { kind: 'deref' }
  | { kind: 'typePun'; type: AST.Type }
  | { kind: 'index'; expr: AST.Expr }
  | { kind: 'slice'; start: AST.Expr | null; end: AST.Expr | null }

// Types for postfix operations (AccessSuffix + call)
type PostfixOp = AccessSuffix | { kind: 'call'; args: AST.Arg[] }

// Helper to create span from Ohm source interval
function span(node: ohm.Node): Span {
  return {
    start: node.source.startIdx,
    end: node.source.endIdx,
  }
}

// A name read as a value: a def declared before it is its value, put in at
// the name's place, where that is numbers alone; anything else is the name,
// for the checker.
function identOrDef(name: string, at: Span): AST.Expr {
  return inlineDef(name, at) ?? { kind: 'IdentExpr', name, span: at }
}

function inlineDef(name: string, at: Span): AST.Expr | null {
  const def = currentDefs.has(name) ? currentDefs.get(name) : bodyDepth > 0 ? moduleDefs.get(name) : undefined
  if (!def) return null
  // Inline the def value, retargeting the span to the identifier's span, and
  // record the place as a use of the def (Module.defUses). What a name in the
  // value means is said where the def is, not here: such a def stays its name.
  currentDefUses.push({ decl: def.decl, at: at.start })
  if (def.value !== null && !holdsName(def.value)) return cloneExprWithSpan(def.value, at)
  const ident: AST.IdentExpr = { kind: 'IdentExpr', name, span: at }
  if (def.later) {
    laterUses++
    laterNames.add(ident)
  }
  return ident
}

// Whether a def's value names something, or lays out a literal (to measure it)
function holdsName(tree: unknown): boolean {
  if (Array.isArray(tree)) return tree.some(holdsName)
  if (tree === null || typeof tree !== 'object') return false
  const e = tree as AST.Expr
  if (e.kind === 'IdentExpr' || e.kind === 'ArrayExpr' || e.kind === 'RepeatExpr' || (e.kind === 'LiteralExpr' && e.value.kind === 'string')) return true
  return Object.entries(e).some(([key, value]) => key !== 'span' && holdsName(value))
}

// A type written as a call argument
function typeArg(type: ohm.Node): AST.Arg {
  const value: AST.TypeExpr = { kind: 'TypeExpr', type: type.toAST(), span: span(type) }
  return { kind: 'Arg', name: null, value, span: span(type) }
}

function funcSignature(input: ohm.Node, outputOpt: ohm.IterationNode, at: Span): AST.FuncSignature {
  const inputAST = input.toAST()
  // If return is omitted, default to void (empty composite type)
  const outputAST = first<AST.Type>(outputOpt) ?? ({ kind: 'CompositeType', fields: [], span: at } as AST.CompositeType)
  return {
    kind: 'FuncSignature',
    input: inputAST,
    output: outputAST,
    span: at,
  } as AST.FuncSignature
}

// comptime T: type, comptime T: int
function comptimeTypeParam(name: ohm.Node, classes: ohm.Node, at: Span): AST.Field {
  return {
    kind: 'Field',
    comptime: true,
    ident: name.sourceString,
    identSpan: span(name),
    type: classes.toAST() as AST.TypeType,
    span: at,
  }
}

// Deep-clone a def's value, overriding the top-level span
function cloneExprWithSpan(expr: AST.Expr, newSpan: Span): AST.Expr {
  switch (expr.kind) {
    case 'LiteralExpr': {
      // (a def's name is the number, and no quote written where it stands)
      const { quoted: _, ...literal } = expr
      return { ...literal, span: newSpan }
    }
    case 'IdentExpr':
      return { ...expr, span: newSpan }
    case 'BinaryExpr':
      return {
        ...expr,
        left: cloneExprWithSpan(expr.left, expr.left.span),
        right: cloneExprWithSpan(expr.right, expr.right.span),
        span: newSpan,
      }
    case 'UnaryExpr':
      return {
        ...expr,
        operand: cloneExprWithSpan(expr.operand, expr.operand.span),
        span: newSpan,
      }
    case 'CallExpr':
      return {
        ...expr,
        callee: cloneExprWithSpan(expr.callee, expr.callee.span),
        args: expr.args.map((a) => ({
          ...a,
          value: a.value ? cloneExprWithSpan(a.value, a.value.span) : null,
        })),
        span: newSpan,
      }
    case 'MemberExpr':
      return {
        ...expr,
        object: cloneExprWithSpan(expr.object, expr.object.span),
        span: newSpan,
      }
    case 'IndexExpr':
      return {
        ...expr,
        object: cloneExprWithSpan(expr.object, expr.object.span),
        index: cloneExprWithSpan(expr.index, expr.index.span),
        span: newSpan,
      }
    case 'SliceExpr':
      return {
        ...expr,
        object: cloneExprWithSpan(expr.object, expr.object.span),
        start: expr.start && cloneExprWithSpan(expr.start, expr.start.span),
        end: expr.end && cloneExprWithSpan(expr.end, expr.end.span),
        span: newSpan,
      }
    case 'IfExpr':
      return {
        ...expr,
        condition: cloneExprWithSpan(expr.condition, expr.condition.span),
        thenBranch: cloneBlockWithSpan(expr.thenBranch),
        elifs: expr.elifs.map((e) => ({
          ...e,
          condition: cloneExprWithSpan(e.condition, e.condition.span),
          thenBranch: cloneBlockWithSpan(e.thenBranch),
        })),
        else_: expr.else_ ? cloneBlockWithSpan(expr.else_) : null,
        span: newSpan,
      }
    case 'TupleExpr':
      return {
        ...expr,
        elements: expr.elements.map((el) => ({
          ...el,
          value: el.value ? cloneExprWithSpan(el.value, el.value.span) : null,
        })),
        span: newSpan,
      }
    case 'GroupExpr':
      return { ...expr, expr: cloneExprWithSpan(expr.expr, expr.expr.span), span: newSpan }
    case 'CastExpr':
      return { ...expr, expr: cloneExprWithSpan(expr.expr, expr.expr.span), span: newSpan }
    case 'AnnotationExpr':
      return { ...expr, expr: cloneExprWithSpan(expr.expr, expr.expr.span), span: newSpan }
    case 'ArrayExpr':
      return { ...expr, elements: expr.elements.map((e) => cloneExprWithSpan(e, e.span)), span: newSpan }
    case 'RepeatExpr':
      return {
        ...expr,
        value: cloneExprWithSpan(expr.value, expr.value.span),
        count: cloneExprWithSpan(expr.count, expr.count.span),
        span: newSpan,
      }
    default:
      return { ...expr, span: newSpan }
  }
}

function cloneBlockWithSpan(body: AST.Block): AST.Block {
  return { ...body, stmts: body.stmts.map((s) => cloneStmtWithSpan(s)) }
}

function cloneStmtWithSpan(stmt: AST.Statement): AST.Statement {
  switch (stmt.kind) {
    case 'LetStmt':
      return { ...stmt, value: stmt.value && cloneExprWithSpan(stmt.value, stmt.value.span) }
    case 'PatternAssign':
      return { ...stmt, value: cloneExprWithSpan(stmt.value, stmt.value.span) }
    case 'AssignmentStmt':
      return {
        ...stmt,
        target: cloneExprWithSpan(stmt.target as unknown as AST.Expr, stmt.target.span) as unknown as AST.LValue,
        value: cloneExprWithSpan(stmt.value, stmt.value.span),
      }
    case 'ReturnStmt':
      return { ...stmt, value: stmt.value ? cloneExprWithSpan(stmt.value, stmt.value.span) : null }
    case 'WhileStmt':
      return { ...stmt, condition: cloneExprWithSpan(stmt.condition, stmt.condition.span), body: cloneBlockWithSpan(stmt.body) }
    default:
      return { ...stmt }
  }
}

// What a part of a variant pattern binds: its name, or nothing for _
function partPattern(name: ohm.Node): AST.PartPattern {
  return name.sourceString === '_' ? { kind: 'wildcard' } : { kind: 'binding', name: name.sourceString, span: span(name) }
}

// The label an optional name gives, or null
function labelOf(name: ohm.IterationNode): AST.Label | null {
  const node = name.children[0]
  if (!node) return null
  // A break's or continue's label: the name after the spaces before it
  const ident = node.ctorName === 'branchLabel' ? node.children[1] : node
  return { name: ident.sourceString, span: span(ident) }
}

// Helper to get first child if present
function first<T>(iter: ohm.IterationNode): T | null {
  return iter.children[0]?.toAST() ?? null
}

// A character of a quoted literal: text, or the byte a \xHH escape names.
type Piece = string | { byte: number }

// The bytes of a string: its text in UTF-8, and each \xHH escape as that byte.
function piecesToBytes(pieces: Piece[]): Uint8Array {
  const encoder = new TextEncoder()
  const out: number[] = []
  let text = ''
  const flush = () => {
    if (text) for (const b of encoder.encode(text)) out.push(b)
    text = ''
  }
  for (const piece of pieces) {
    if (typeof piece === 'string') text += piece
    else {
      flush()
      out.push(piece.byte)
    }
  }
  flush()
  return new Uint8Array(out)
}

// A literal the grammar accepts but the language does not: '' or an escape
// that names no character. parse() reports it where it is written.
// The text of a string an import or an export names something by: the
// module holds such names as UTF-8 text (7.1, 7.2), and a byte that is no
// part of a character ("a\x80") is in none.
function nameText(literal: AST.LiteralExpr, what: string): string {
  const bytes = (literal.value as { bytes: Uint8Array }).bytes
  const decoder = new TextDecoder('utf-8', { fatal: true })
  try {
    return decoder.decode(bytes)
  } catch {
    // The first byte that starts no character: each character, its length
    // read off its first byte, is decoded on its own
    let bad = 0
    for (let i = 0; i < bytes.length; bad = i) {
      const first = bytes[i]
      const length = first < 0x80 ? 1 : first >= 0xf0 ? 4 : first >= 0xe0 ? 3 : 2
      try {
        decoder.decode(bytes.subarray(i, i + length))
      } catch {
        break
      }
      i += length
    }
    const hex = bytes[bad].toString(16).padStart(2, '0')
    throw new LiteralError(`${what} is UTF-8 text: \\x${hex} is no character of it`, literal.span)
  }
}

export class LiteralError extends Error {
  constructor(
    message: string,
    readonly span: Span,
  ) {
    super(message)
  }
}

// `[3]mut u8`: an array is as writable as the place it is in, so `mut`
// belongs to the pointer, slice or many-pointer before it.
function refusedArrayMut(node: ohm.Node, lb: ohm.Node, mut: ohm.Node): never {
  const array = node.sourceString.slice(0, mut.source.startIdx - lb.source.startIdx).trimEnd()
  const element = node.sourceString.slice(mut.source.endIdx - lb.source.startIdx).trim()
  throw new LiteralError(
    `${node.sourceString} is no type: mut is written after *, [] or [*], as in *mut ${array}${element}`,
    span(node),
  )
}

// The defs an import declares, and the names that may be one: each has its
// value where it is exported
function importDefs(items: AST.ImportItem[]): void {
  for (const { item } of items) if (item.kind === 'ImportDef' || item.kind === 'ImportName') currentDefs.set(item.ident, { value: null, decl: item.span.start, later: true })
}

// The data a test declares takes its name from a def of the module, in the
// rest of the test (12.4)
function dataNamed(decl: AST.DataDecl): AST.DataDecl {
  if (bodyDepth > 0) currentDefs.set(decl.ident, null)
  return decl
}

// One codepoint of a single-quoted literal: exactly the int literal of that
// value, as if it were written there as a number.
function codepoint(value: number, at: Span): AST.LiteralExpr {
  return { kind: 'LiteralExpr', value: { kind: 'int', value: BigInt(value), radix: 10 }, quoted: true, span: at }
}

// Type for semantics operations - each rule handler receives Ohm nodes and returns AST nodes
type OhmNode = ohm.Node
type SemanticAction = (this: OhmNode, ...args: OhmNode[]) => unknown
type PatternWithType = {
  kind: 'PatternWithType'
  pattern: AST.Pattern
  type: AST.Type | null
  span: Span
}

// The digits of an integer: 12, 0x1F, 0b101
function intOf(text: string, at: Span): AST.LiteralExpr {
  const radix = text.startsWith('0x') ? 16 : text.startsWith('0b') ? 2 : 10
  return { kind: 'LiteralExpr', value: { kind: 'int', value: BigInt(text), radix }, span: at }
}

function floatOf(text: string, at: Span): AST.LiteralExpr {
  const value = parseFloat(text)
  // Past the largest finite f64 a literal is no value of any type
  if (!Number.isFinite(value)) {
    throw new LiteralError(`${text} is no number: it is beyond the largest finite f64, about 1.8e308`, at)
  }
  // Its f32, where rounding the f64 it is read as would land on another
  // (decimalF32)
  const f32 = decimalF32(text)
  return { kind: 'LiteralExpr', value: f32 === undefined ? { kind: 'float', value } : { kind: 'float', value, f32 }, span: at }
}

// The numbers of a table, as the grammar's elementNumbers and argNumbers read
// them: each is what numberLiteral gives, and a sign before it negates that.
function plainNumbers(node: ohm.Node): AST.LiteralExpr[] {
  const from = node.source.startIdx
  const numbers: AST.LiteralExpr[] = []
  for (const { 0: written, index } of node.sourceString.matchAll(/[^\s,]+/g)) {
    const signed = written.startsWith('-')
    const text = signed ? written.slice(1) : written
    const at = { start: from + index, end: from + index + written.length }
    const number = text.includes('.') ? floatOf(text, signed ? { start: at.start + 1, end: at.end } : at) : intOf(text, at)
    numbers.push(signed ? { ...number, value: negatedLiteral(number.value), span: at } : number)
  }
  return numbers
}

// -operand, for a sign at s
function negated(operand: ohm.Node, s: Span): AST.Expr {
  const inner = operand.toAST()
  // Only a written number takes the sign before a cast or annotation.
  // An inlined def can also look like a literal here, but -name negates
  // the result, just as -(expr) does.
  const wrapped = inner.kind === 'AnnotationExpr' || inner.kind === 'CastExpr'
  const lit = wrapped && /^[0-9]/.test(operand.sourceString) ? inner.expr : inner
  if (lit.kind === 'LiteralExpr' && (lit.value.kind === 'int' || lit.value.kind === 'float')) {
    lit.value = negatedLiteral(lit.value)
    lit.span = { start: s.start, end: lit.span.end }
    inner.span = s
    return inner
  }
  return {
    kind: 'UnaryExpr',
    op: '-',
    operand: inner,
    span: s,
  } as AST.UnaryExpr
}

// Semantics operations object with typed handlers
// Each method corresponds to a grammar rule and transforms Ohm nodes to AST nodes
export const semanticsActions: Record<string, SemanticAction> = {
  // ============================================================================
  // Module
  // ============================================================================

  // Module(decls: Iteration<Declaration>) -> Module
  Module(decls): AST.Module {
    resetDefs()
    // The module's defs first, and those it imports, each seeing those above
    // it, for the bodies and tests that use one declared below them
    for (const d of decls.children) {
      const def = d.children[0]?.ctorName === 'ExportDecl' ? d.children[0].children[0]?.children.at(-1)?.children[0] : d.children[0]
      if (def?.ctorName === 'DefDecl' || def?.ctorName === 'ImportDecl') def.toAST()
    }
    moduleDefs = currentDefs
    currentDefs = new Map()
    currentDefUses = []
    const module: AST.Module = {
      kind: 'Module',
      decls: decls.children.map((d: OhmNode) => d.toAST()),
      span: span(this),
    }
    if (currentDefUses.length > 0) module.defUses = currentDefUses
    return module
  },

  // Declaration(decl: Type | Func | Global | ...) -> any (union of all declaration types)
  Declaration(decl): AST.Declaration {
    return decl.toAST()
  },

  // ImportDecl_group(...) -> ImportDecl
  ImportDecl_group(_import, module, _lp, items, _rp): AST.ImportDecl {
    const moduleName = nameText(module.toAST(), 'a module an import names')
    const decl: AST.ImportDecl = { kind: 'ImportDecl', module: moduleName, items: items.children.map((i: ohm.Node) => i.toAST()), span: span(this) }
    const alone = isSourceImport(moduleName) ? undefined : decl.items.find(({ item }) => item.kind === 'ImportName')
    if (alone) throw new LiteralError(`"${alone.name}" of the host needs its declaration, as in "log" func log(x: i32): only the host knows what it is`, alone.span)
    importDefs(decl.items)
    return decl
  },

  ImportDecl_single(_import, module, item): AST.ImportDecl {
    const moduleName = nameText(module.toAST(), 'a module an import names')
    const decl: AST.ImportDecl = { kind: 'ImportDecl', module: moduleName, items: [item.toAST()], span: span(this) }
    importDefs(decl.items)
    return decl
  },

  ImportGroupItem(name, item): AST.ImportItem {
    const itemName = nameText(name.toAST(), 'the name an import gives')
    return {
      kind: 'ImportItem',
      name: itemName,
      item: item.toAST(),
      span: span(this),
    } as AST.ImportItem
  },

  ImportName_name(name): AST.ImportItem {
    const at = span(this)
    const ident = name.sourceString.slice(1, -1)
    return { kind: 'ImportItem', name: ident, item: { kind: 'ImportName', ident, span: { start: at.start + 1, end: at.end - 1 } }, span: at }
  },

  ImportName_noName(name): never {
    const text = name.sourceString
    throw new LiteralError(`${text} can't be a name here: give it one in its declaration, as in ${text} def its_name`, span(this))
  },

  ImportItem_typeFunc(_func, name, params, _arrow, _type): AST.ImportTypeFunc {
    return {
      kind: 'ImportTypeFunc',
      ident: name.sourceString,
      params: (params.toAST() as AST.CompositeType).fields,
      span: span(this),
    } as AST.ImportTypeFunc
  },

  ImportItem_func(_func, identOpt, sig): AST.ImportFunc {
    return {
      kind: 'ImportFunc',
      ident: first(identOpt),
      signature: sig.toAST(),
      span: span(this),
    } as AST.ImportFunc
  },

  // "RopeId" type Rope = brand u32: a type of the module imported from
  ImportItem_type(decl): AST.TypeDecl {
    return decl.toAST() as AST.TypeDecl
  },

  ImportItem_global(_global, ident, typeAnnotation): AST.ImportGlobal {
    return {
      kind: 'ImportGlobal',
      ident: ident.toAST(),
      type: typeAnnotation.toAST(),
      span: span(this),
    } as AST.ImportGlobal
  },

  ImportItem_def(_def, ident): AST.ImportDef {
    return { kind: 'ImportDef', ident: ident.toAST(), span: span(this) }
  },

  // export type RopeId = brand u32: the module's declaration, exported
  ExportDecl_type(_export, decl): AST.TypeDecl {
    return { ...(decl.toAST() as AST.TypeDecl), exported: true, span: span(this) }
  },

  // export enum Shape { ... }: the same, with its variants
  ExportDecl_enum(_export, decl): AST.EnumDecl {
    return { ...(decl.toAST() as AST.EnumDecl), exported: true, span: span(this) }
  },

  ExportDecl_named(_export, name, item): AST.ExportDecl {
    const exportName = nameText(name.toAST(), 'an export\'s name')
    return {
      kind: 'ExportDecl',
      name: exportName,
      item: item.toAST(),
      span: span(this),
    } as AST.ExportDecl
  },

  ExportDecl_unnamed(_export, item): AST.ExportDecl {
    const decl = item.toAST() as AST.ExportDecl['item']
    let exportName: string
    if (decl.kind === 'TypeFuncDecl' || decl.kind === 'DefDecl') {
      exportName = decl.ident
    } else if (decl.kind === 'FuncDecl') {
      // A function without a name has none to export: the checker says so
      exportName = decl.ident ?? ''
    } else if (decl.kind === 'GlobalDecl') {
      // A destructured global is refused by the checker
      exportName = decl.pattern.kind === 'IdentPattern' ? decl.pattern.name : ''
    } else {
      exportName = 'memory'
    }
    return {
      kind: 'ExportDecl',
      name: exportName,
      item: decl,
      span: span(this),
    } as AST.ExportDecl
  },

  Exportable(item): AST.Declaration {
    return item.toAST()
  },

  // func Set(...) -> type => brand (...): each application a brand
  FuncDecl_typeFuncBrand(_func, name, params, _arrow, _type, _fatArrow, _brand, body): AST.TypeFuncDecl {
    return {
      kind: 'TypeFuncDecl',
      ident: name.sourceString,
      params: (params.toAST() as AST.CompositeType).fields,
      body: body.toAST(),
      brand: true,
      span: span(this),
    } as AST.TypeFuncDecl
  },

  FuncDecl_typeFunc(_func, name, params, _arrow, _type, _fatArrow, body): AST.TypeFuncDecl {
    return {
      kind: 'TypeFuncDecl',
      ident: name.sourceString,
      params: (params.toAST() as AST.CompositeType).fields,
      body: body.toAST(),
      span: span(this),
    } as AST.TypeFuncDecl
  },

  // func Area(w: u32) -> u32: a function named as a type is, for the checker
  // to refuse its name
  FuncDecl_upperName(_func, name, params, _arrowOpt, outputOpt, body): AST.FuncDecl {
    return {
      kind: 'FuncDecl',
      ident: name.sourceString,
      identSpan: span(name),
      signature: funcSignature(params, outputOpt, { start: params.source.startIdx, end: (outputOpt.children[0] ?? params).source.endIdx }),
      body: inBody(() => body.toAST()),
      span: span(this),
    } as AST.FuncDecl
  },

  FuncDecl_func(inlineOpt, _func, identOpt, sig, body): AST.FuncDecl {
    return {
      kind: 'FuncDecl',
      // Written only where it is one (`inline func`), as `identSpan` is
      ...(inlineOpt.sourceString !== '' ? { inline: true as const } : {}),
      ident: first(identOpt),
      ...(identOpt.children[0] ? { identSpan: span(identOpt.children[0]) } : {}),
      signature: sig.toAST(),
      body: inBody(() => body.toAST()),
      span: span(this),
    } as AST.FuncDecl
  },

  // FuncSignature = ParamList ("->" Type)? | BaseType ("->" Type)?
  // Only the input declares parameters. The output is an ordinary type.
  // Ohm passes optional elements separately: input, _arrow (optional iter), Type (optional iter)
  FuncSignature_params(input, _arrowOpt, outputOpt): AST.FuncSignature {
    return funcSignature(input, outputOpt, span(this))
  },

  FuncSignature_plain(input, _arrowOpt, outputOpt): AST.FuncSignature {
    return funcSignature(input, outputOpt, span(this))
  },

  // The node BaseType_composite produces for the same text, so a parameter
  // list reads as the input type it always was.
  ParamList(_lp, list, _rp) {
    return {
      kind: 'CompositeType',
      fields: list.asIteration().children.map((p: ohm.Node) => p.toAST()),
      span: span(this),
    } as AST.CompositeType
  },

  Param_comptimeType(_comptime, name, _colon, typeKw) {
    return comptimeTypeParam(name, typeKw, span(this))
  },

  Param_comptimeTypeLower(_comptime, name, _colon, typeKw) {
    return comptimeTypeParam(name, typeKw, span(this))
  },

  Param_comptimeValue(_comptime, ident, typeAnnotation) {
    return {
      kind: 'Field',
      comptime: true,
      ident: ident.toAST(),
      identSpan: span(ident),
      type: typeAnnotation.toAST(),
      span: span(this),
    } as AST.Field
  },

  // comptime N: u32: parsed so that the checker can say to write n
  Param_comptimeValueUpper(_comptime, name, typeAnnotation) {
    return {
      kind: 'Field',
      comptime: true,
      ident: name.sourceString,
      identSpan: span(name),
      type: typeAnnotation.toAST(),
      span: span(this),
    } as AST.Field
  },

  Param_typeNoComptime(name, _colon, classes) {
    return {
      kind: 'Field',
      ident: name.sourceString,
      type: classes.toAST(),
      span: span(this),
    } as AST.Field
  },

  TypeClasses_any(_type) {
    return { kind: 'TypeType', span: span(this) } as AST.TypeType
  },

  TypeClasses_classes(list) {
    // One class; several joined by + are a near miss the checker refuses
    const classes = list.asIteration().children.map((c: ohm.Node) => c.sourceString.trim() as AST.TypeClass)
    if (classes.length > 1) return { kind: 'TypeType', joined: classes, span: span(this) } as AST.TypeType
    return { kind: 'TypeType', class: classes[0], span: span(this) } as AST.TypeType
  },

  Param_plain(field) {
    return field.toAST()
  },

  FieldList(list) {
    return list.asIteration().children.map((f: ohm.Node) => f.toAST())
  },

  Field_named(ident, typeAnnotation) {
    return {
      kind: 'Field',
      ident: ident.toAST(),
      type: typeAnnotation.toAST(),
      span: span(this),
    } as AST.Field
  },

  Field_anonymous(type) {
    return {
      kind: 'Field',
      ident: null,
      type: type.toAST(),
      span: span(this),
    } as AST.Field
  },

  TypeAnnotation(_colon, type) {
    return type.toAST()
  },

  Assign(_eq, expr) {
    return expr.toAST()
  },

  PatternWithType(pattern, typeOpt) {
    return {
      kind: 'PatternWithType',
      pattern: pattern.toAST(),
      type: first(typeOpt),
      span: span(this),
    } satisfies PatternWithType
  },

  Body_block(block) {
    return block.toAST()
  },

  Body_arrow(_arrow, expr) {
    return {
      kind: 'ArrowBody',
      expr: expr.toAST(),
      span: span(this),
    } as AST.ArrowBody
  },

  Block(_lb, stmts, _rb) {
    return {
      kind: 'Block',
      stmts: stmts.children.map((s: ohm.Node) => s.toAST()),
      span: span(this),
    } as AST.Block
  },

  // type RopeId = brand u32
  TypeDecl_brand(_type, ident, _eq, _brand, type) {
    return {
      kind: 'TypeDecl',
      ident: ident.toAST(),
      type: type.toAST(),
      brand: true,
      span: span(this),
    } as AST.TypeDecl
  },

  TypeDecl_plain(_type, ident, _eq, type) {
    return {
      kind: 'TypeDecl',
      ident: ident.toAST(),
      type: type.toAST(),
      span: span(this),
    } as AST.TypeDecl
  },

  // type T = extern (...): a struct with C's layout. Its type starts at the
  // parenthesis, as any struct's does.
  TypeDecl_extern(_type, ident, _eq, _extern, lp, fieldList, rp) {
    return {
      kind: 'TypeDecl',
      ident: ident.toAST(),
      type: {
        kind: 'CompositeType',
        fields: fieldList.toAST(),
        extern: true,
        span: { start: lp.source.startIdx, end: rp.source.endIdx },
      } as AST.CompositeType,
      span: span(this),
    } as AST.TypeDecl
  },

  EnumDecl(_enum, ident, _lb, variants, _rb) {
    return {
      kind: 'EnumDecl',
      ident: ident.sourceString,
      identSpan: span(ident),
      variants: variants.children.map((v: ohm.Node) => v.toAST()),
      span: span(this),
    } as AST.EnumDecl
  },

  // EnumVariant = typeIdent ("(" FieldList ")")? ","?
  // Ohm passes optional group elements separately: typeIdent, "("?, FieldList?, ")"?, ","?
  EnumVariant(name, _lpOpt, fieldsOpt, _rpOpt, _commaOpt) {
    const fields = first<AST.Field[]>(fieldsOpt)
    return {
      kind: 'EnumVariant',
      name: name.sourceString,
      fields: fields ?? null,
      span: span(this),
    } as AST.EnumVariant
  },

  DefDecl(_def, ident, assign) {
    const uses = laterUses
    const value = assign.toAST() as AST.Expr
    currentDefs.set(ident.toAST() as string, { value, decl: this.source.startIdx, later: laterUses > uses })
    return {
      kind: 'DefDecl',
      ident: ident.toAST(),
      value,
      span: span(this),
    } as AST.DefDecl
  },


  DataDecl_typed(_data, ident, _colon, type, place, assign) {
    const value = assign.toAST() as AST.Expr
    const typeAnnotation = type.toAST() as AST.Type
    const decl: AST.DataDecl = {
      kind: 'DataDecl',
      ident: ident.toAST(),
      type: typeAnnotation,
      value,
      span: span(this),
    }
    if (place.numChildren > 0) decl.at = place.children[0].toAST()
    return dataNamed(decl)
  },

  DataDecl_bare(_data, ident, place, assign) {
    const value = assign.toAST() as AST.Expr
    const decl: AST.DataDecl = {
      kind: 'DataDecl',
      ident: ident.toAST(),
      type: undefined,
      value,
      span: span(this),
    }
    if (place.numChildren > 0) decl.at = place.children[0].toAST()
    return dataNamed(decl)
  },

  DataPlace(_at, expr) {
    return expr.toAST()
  },

  GlobalDecl(_global, patternWithType, assign) {
    const pwt = patternWithType.toAST() as PatternWithType
    return {
      kind: 'GlobalDecl',
      pattern: pwt.pattern,
      type: pwt.type,
      value: first<AST.Expr>(assign),
      span: span(this),
    } as AST.GlobalDecl
  },

  MemoryDecl_sized(_memory, min) {
    // A size is decoded as any integer literal is: -0x1 is -1, not NaN.
    return {
      kind: 'MemoryDecl',
      min: Number(((min.toAST() as AST.LiteralExpr).value as { value: bigint }).value),
      span: span(this),
    } as AST.MemoryDecl
  },

  MemoryDecl_bare(_memory) {
    return {
      kind: 'MemoryDecl',
      min: null,
      span: span(this),
    } as AST.MemoryDecl
  },

  TestDecl(_testKw, name, block): AST.TestDecl {
    const nameLit = name.toAST() as AST.LiteralExpr
    const testName = new TextDecoder().decode((nameLit.value as { bytes: Uint8Array }).bytes)
    return {
      kind: 'TestDecl',
      name: testName,
      children: block.toAST() as AST.TestItem[],
      span: span(this),
    } as AST.TestDecl
  },

  TestBlock(_open, items, _close) {
    // A def inside a test is the test's (the checker declares it in the
    // test's scope): put in for its name there, and nowhere after the test.
    // A test sees every def of the module, as a body does.
    const outer = currentDefs
    currentDefs = new Map(outer)
    try {
      return inBody(() => items.children.map((i: any) => i.toAST()))
    } finally {
      currentDefs = outer
    }
  },

  TestItem(item) {
    return item.toAST()
  },

  AssertStmt(_assert, expr): AST.AssertStmt {
    return {
      kind: 'AssertStmt',
      expr: expr.toAST() as AST.Expr,
      span: span(this),
    } as AST.AssertStmt
  },

  // ============================================================================
  // Types
  // ============================================================================

  // Type = BaseType "->" Type   -- func
  //      | BaseType             -- base
  Type_func(inputType, _arrow, outputType): AST.FuncType {
    return {
      kind: 'FuncType',
      input: inputType.toAST(),
      output: outputType.toAST(),
      span: span(this),
    } as AST.FuncType
  },

  Type_base(baseType): AST.Type {
    return baseType.toAST()
  },

  // []mut T - mutable slice
  BaseType_optManyPointerMut(_q, _brackets, _mut, element) {
    const result: AST.IndexedType = {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      mutable: true,
      optional: true,
      span: span(this),
    }
    result.manyPointer = true
    return result
  },

  BaseType_optManyPointer(_q, _brackets, element) {
    const result: AST.IndexedType = {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      optional: true,
      span: span(this),
    }
    result.manyPointer = true
    return result
  },

  BaseType_optSliceMut(_q, _brackets, _mut, element) {
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      mutable: true,
      optional: true,
      span: span(this),
    } as AST.IndexedType
  },

  BaseType_optSlice(_q, _brackets, element) {
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      optional: true,
      span: span(this),
    } as AST.IndexedType
  },

  BaseType_optPointerMut(_q, _star, _mut, type) {
    return {
      kind: 'PointerType',
      pointee: type.toAST(),
      mutable: true,
      optional: true,
      span: span(this),
    } as AST.PointerType
  },

  // ?Box(u32): an applied generic type that names a pointer or a slice,
  // made optional as a name of one is
  BaseType_optApply(_q, head, args, _rp) {
    return {
      kind: 'OptionalType',
      type: {
        kind: 'TypeApply',
        name: head.toAST(),
        args: args.asIteration().children.map((a: ohm.Node) => a.toAST()),
        span: { start: head.source.startIdx, end: this.source.endIdx },
      },
      span: span(this),
    } as AST.OptionalType
  },

  // ?Buf: a name of a pointer or a slice, made optional
  BaseType_optNamed(_q, typeIdent) {
    return {
      kind: 'OptionalType',
      type: typeIdent.toAST(),
      span: span(this),
    } as AST.OptionalType
  },

  BaseType_optPointer(_q, _star, type) {
    return {
      kind: 'PointerType',
      pointee: type.toAST(),
      optional: true,
      span: span(this),
    } as AST.PointerType
  },

  BaseType_sliceMut(_brackets, _mut, element) {
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      mutable: true,
      span: span(this),
    } as AST.IndexedType
  },

  // []T - slice (fat pointer with ptr+len)
  BaseType_slice(_brackets, element) {
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      span: span(this),
    } as AST.IndexedType
  },

  // [*]mut T - mutable many-pointer
  BaseType_manyPointerMut(_brackets, _mut, element) {
    const result: AST.IndexedType = {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      mutable: true,
      span: span(this),
    }
    result.manyPointer = true
    return result
  },

  // [*]T - many-pointer (thin, just ptr)
  BaseType_manyPointer(_brackets, element) {
    const result: AST.IndexedType = {
      kind: 'IndexedType',
      element: element.toAST(),
      size: null,
      specifiers: [],
      span: span(this),
    }
    result.manyPointer = true
    return result
  },

  // [5]mut T, [!]mut T: refused
  BaseType_arrayMut(lb, _framing, _rb, mut, _element) {
    return refusedArrayMut(this, lb, mut)
  },


  // [5]T, [!]T, [?]T: a length written in digits, or a framing
  BaseType_array(_lb, framing, _rb, element) {
    const item = framing.toAST() as number | AST.IndexSpecifier
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: typeof item === 'number' ? item : null,
      specifiers: typeof item === 'number' ? [] : [item],
      span: span(this),
    } as AST.IndexedType
  },

  // [n]mut T, [k * 2]mut T: a length that is a constant expression
  BaseType_lengthMut(lb, length, rb, mut, element) {
    // [RopeId]mut Rope: a table, as BaseType_lengthUpperMut
    if (/^[A-Z][A-Za-z0-9_]*$/.test(length.sourceString)) return semanticsActions.BaseType_lengthUpperMut.call(this, lb, length, rb, mut, element)
    return refusedArrayMut(this, lb, mut)
  },


  // [n]T, [k + 1]T, [0x10]T
  BaseType_length(_lb, length, _rb, element) {
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: 'expr',
      length: length.toAST(),
      specifiers: [],
      span: span(this),
    } as AST.IndexedType
  },

  // [N]T: a near miss of [n]T, read as the name
  // [RopeId]mut Rope: a table of a brand of u32, which is a slice; the
  // checker refuses it for any other name, as [n]mut T is refused here
  BaseType_lengthUpperMut(_lb, name, _rb, _mut, element) {
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: 'expr',
      length: { kind: 'IdentExpr', name: name.sourceString, span: span(name) },
      specifiers: [],
      mutable: true,
      span: span(this),
    } as AST.IndexedType
  },


  BaseType_lengthUpper(_lb, name, _rb, element) {
    return {
      kind: 'IndexedType',
      element: element.toAST(),
      size: 'expr',
      length: { kind: 'IdentExpr', name: name.sourceString, span: span(name) },
      specifiers: [],
      span: span(this),
    } as AST.IndexedType
  },

  // Framing: decimal digits (explicit length)
  arrayFraming_explicit(digits) {
    return Number(digits.sourceString)
  },

  // Framing: ! (null-terminated)
  arrayFraming_nullTerminated(_bang) {
    return { kind: 'null' } as AST.IndexSpecifier
  },

  BaseType_pointerMut(_star, _mut, type) {
    return {
      kind: 'PointerType',
      pointee: type.toAST(),
      mutable: true,
      span: span(this),
    } as AST.PointerType
  },

  BaseType_pointer(_star, type) {
    return {
      kind: 'PointerType',
      pointee: type.toAST(),
      span: span(this),
    } as AST.PointerType
  },

  BaseType_composite(_lp, fieldListOpt, _rp) {
    return {
      kind: 'CompositeType',
      fields: first(fieldListOpt) ?? [],
      span: span(this),
    } as AST.CompositeType
  },

  BaseType_rangedPrimitive(ranged) {
    return ranged.toAST()
  },

  // u32#16, or u32#n with a name for the bound: a def the parser knows is
  // put in as it is in an expression, anything else is left for the checker.
  rangedUnsigned(unsignedType, _hash, bound) {
    const name = unsignedType.sourceString as AST.PrimitiveType['name']
    if (/^[0-9]/.test(bound.sourceString)) {
      return { kind: 'PrimitiveType', name, max: BigInt(bound.sourceString), span: span(this) } as AST.PrimitiveType
    }
    return { kind: 'PrimitiveType', name, bound: identOrDef(bound.sourceString, span(bound)), span: span(this) } as AST.PrimitiveType
  },

  // u32#(n + 1)
  BaseType_rangedComputed(head, bound, _rp) {
    return {
      kind: 'PrimitiveType',
      name: head.toAST(),
      bound: bound.toAST(),
      span: span(this),
    } as AST.PrimitiveType
  },

  rangedHead(name, _hashParen) {
    return name.sourceString
  },

  BaseType_primitive(prim) {
    return prim.toAST()
  },

  BaseType_named(typeIdent) {
    return typeIdent.toAST()
  },

  BaseType_apply(head, args, _rp) {
    return {
      kind: 'TypeApply',
      name: head.toAST(),
      args: args.asIteration().children.map((a: ohm.Node) => a.toAST()),
      span: span(this),
    } as AST.TypeApply
  },

  typeApplyHead(name, _lp) {
    return name.sourceString
  },

  TypeArg_type(type, _lookahead) {
    return type.toAST()
  },

  // The 8 of Ring(8, u32)
  TypeArg_value(value) {
    return { kind: 'ValueArg', value: value.toAST(), span: span(this) } as AST.ValueArg
  },

  PrimitiveType(name) {
    return {
      kind: 'PrimitiveType',
      name: name.sourceString as AST.PrimitiveType['name'],
      span: span(this),
    } as AST.PrimitiveType
  },

  // typeIdent = upperStart identChar*
  typeIdent(_first, _rest) {
    return {
      kind: 'TypeRef',
      name: this.sourceString,
      span: span(this),
    } as AST.TypeRef
  },

  // ============================================================================
  // Statements
  // ============================================================================

  Statement(stmt): AST.Statement {
    return stmt.toAST()
  },

  LetStmt(_let, patternWithType, assign): AST.LetStmt {
    const pwt = patternWithType.toAST() as PatternWithType
    return {
      kind: 'LetStmt',
      pattern: pwt.pattern,
      type: pwt.type,
      value: first<AST.Expr>(assign),
      span: span(this),
    }
  },

  PatternAssignStmt(_lp, list, _rp, _eq, value): AST.PatternAssign {
    return {
      kind: 'PatternAssign',
      pattern: { kind: 'TuplePattern', elements: list.toAST(), span: { start: _lp.source.startIdx, end: _rp.source.endIdx } },
      value: value.toAST() as AST.Expr,
      span: span(this),
    } as AST.PatternAssign
  },

  // Its body is one if let, whose else leaves the loop
  WhileStmt_whileLet(_while, _let, pattern, _eq, condition, body): AST.LoopStmt {
    const block = body.toAST() as AST.Block
    const here = { start: _let.source.startIdx, end: block.span.end }
    const end = { start: block.span.end, end: block.span.end }
    const leave: AST.BreakStmt = { kind: 'BreakStmt', label: null, when: null, implied: true, span: end }
    const test: AST.IfExpr = {
      kind: 'IfExpr',
      whileLet: true,
      pattern: pattern.toAST(),
      condition: condition.toAST(),
      thenBranch: block,
      elifs: [],
      else_: { kind: 'Block', stmts: [leave], span: end } as AST.Block,
      span: here,
    }
    return {
      kind: 'LoopStmt',
      whileLet: true,
      label: null,
      body: { kind: 'Block', stmts: [{ kind: 'ExpressionStmt', expr: test, span: here }], span: here } as AST.Block,
      span: span(this),
    }
  },

  WhileStmt_while(_while, condition, body): AST.WhileStmt {
    return {
      kind: 'WhileStmt',
      condition: condition.toAST(),
      body: body.toAST(),
      span: span(this),
    } as AST.WhileStmt
  },

  ForStmt(_for, binding, _in, iterable, body): AST.ForStmt {
    return {
      kind: 'ForStmt',
      binding: binding.toAST(),
      iterable: iterable.toAST(),
      body: body.toAST(),
      span: span(this),
    } as AST.ForStmt
  },

  // for i, value in items: the index comes first.
  // for &x in xs, for i, &x in xs: the element's address
  ForBinding_withIndex(index, _comma, amp, value) {
    return {
      kind: 'ForBinding',
      value: value.toAST(),
      index: index.toAST(),
      address: amp.numChildren > 0,
      span: span(this),
    } as AST.ForBinding
  },

  ForBinding_valueOnly(amp, value) {
    return {
      kind: 'ForBinding',
      value: value.toAST(),
      index: null,
      address: amp.numChildren > 0,
      span: span(this),
    } as AST.ForBinding
  },

  LoopStmt(_loop, name, body) {
    return {
      kind: 'LoopStmt',
      label: labelOf(name),
      body: body.toAST(),
      span: span(this),
    } as AST.LoopStmt
  },

  DoStmt(_do, name, body) {
    return {
      kind: 'DoStmt',
      label: labelOf(name),
      body: body.toAST(),
      span: span(this),
    } as AST.DoStmt
  },

  ReturnStmt(_return, exprOpt, whenOpt) {
    return {
      kind: 'ReturnStmt',
      value: first(exprOpt),
      when: first(whenOpt),
      span: span(this),
    } as AST.ReturnStmt
  },

  DeferStmt(_defer, expr) {
    return {
      kind: 'DeferStmt',
      expr: expr.toAST(),
      span: span(this),
    } as AST.DeferStmt
  },

  BreakStmt(_break, name, whenOpt) {
    return {
      kind: 'BreakStmt',
      label: labelOf(name),
      when: first(whenOpt),
      span: span(this),
    } as AST.BreakStmt
  },

  ContinueStmt(_continue, name, whenOpt) {
    return {
      kind: 'ContinueStmt',
      label: labelOf(name),
      when: first(whenOpt),
      span: span(this),
    } as AST.ContinueStmt
  },

  WhenClause(_when, expr) {
    return expr.toAST()
  },

  AssignmentStmt(target, op, value) {
    return {
      kind: 'AssignmentStmt',
      target: target.toAST(),
      op: op.sourceString as AST.AssignOp,
      value: value.toAST(),
      span: span(this),
    } as AST.AssignmentStmt
  },

  ExpressionStmt(expr) {
    return {
      kind: 'ExpressionStmt',
      expr: expr.toAST(),
      span: span(this),
    } as AST.ExpressionStmt
  },

  // ============================================================================
  // L-Values: ident AccessSuffix*
  // ============================================================================

  LValue(ident, suffixes) {
    let result: AST.Expr = {
      kind: 'IdentExpr',
      name: ident.toAST(),
      span: span(ident),
    }

    for (const suffix of suffixes.children) {
      result = applySuffix(result, suffix.toAST(), span(suffix))
    }

    return result
  },

  // ============================================================================
  // Access Suffixes (shared by LValue and PostfixExpr)
  // ============================================================================

  AccessSuffix_field(_dot, field) {
    return { kind: 'field', name: field.sourceString }
  },

  AccessSuffix_tupleIndex(_dot, digits) {
    return { kind: 'tupleIndex', value: Number(digits.sourceString) }
  },

  AccessSuffix_deref(_dot, _star) {
    return { kind: 'deref' }
  },

  AccessSuffix_typePun(_dot, type) {
    return { kind: 'typePun', type: type.toAST() }
  },

  AccessSuffix_index(_lb, expr, _rb) {
    return { kind: 'index', expr: expr.toAST() }
  },

  AccessSuffix_slice(_lb, start, _dots, end, _rb) {
    return {
      kind: 'slice',
      start: start.children.length > 0 ? start.children[0].toAST() : null,
      end: end.children.length > 0 ? end.children[0].toAST() : null,
    }
  },

  // ============================================================================
  // Patterns
  // ============================================================================

  Pattern_tuple(_lp, list, _rp) {
    return {
      kind: 'TuplePattern',
      elements: list.toAST(),
      span: span(this),
    } as AST.TuplePattern
  },

  Pattern_ident(ident) {
    return {
      kind: 'IdentPattern',
      name: ident.toAST(),
      span: span(this),
    } as AST.IdentPattern
  },

  // _ binds nothing: a pattern named _, which no variable can be
  Pattern_discard(_underscore) {
    return {
      kind: 'IdentPattern',
      name: '_',
      span: span(this),
    } as AST.IdentPattern
  },

  bindingName(name) {
    return name.sourceString
  },

  PatternList(list) {
    return list.asIteration().children.map((e: ohm.Node) => e.toAST())
  },

  PatternElem_namedExplicit(field, _colon, binding) {
    return {
      kind: 'named',
      field: field.sourceString,
      binding: binding.sourceString,
      span: span(this),
    } as AST.PatternElement
  },

  PatternElem_namedShort(field, _colon) {
    return {
      kind: 'named',
      field: field.sourceString,
      binding: null,
      span: span(this),
    } as AST.PatternElement
  },

  PatternElem_positional(pattern) {
    return {
      kind: 'positional',
      pattern: pattern.toAST(),
    } as AST.PatternElement
  },

  // ============================================================================
  // Expressions
  // ============================================================================

  CoalesceExpr_coalesce(left, _op, right): AST.CoalesceExpr {
    return {
      kind: 'CoalesceExpr',
      expr: left.toAST(),
      fallback: right.toAST(),
      span: span(this),
    } as AST.CoalesceExpr
  },

  CoalesceExpr(expr) {
    return expr.toAST()
  },

  OrExpr_or(left, _op, right): AST.BinaryExpr {
    return {
      kind: 'BinaryExpr',
      op: '||',
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  OrExpr(expr) {
    return expr.toAST()
  },

  AndExpr_and(left, _op, right) {
    return {
      kind: 'BinaryExpr',
      op: '&&',
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  AndExpr(expr) {
    return expr.toAST()
  },

  NotExpr_not(_op, operand) {
    return {
      kind: 'UnaryExpr',
      op: '!',
      operand: operand.toAST(),
      span: span(this),
    } as AST.UnaryExpr
  },

  NotExpr(expr) {
    return expr.toAST()
  },

  CompareExpr_compare(left, op, right) {
    return {
      kind: 'BinaryExpr',
      op: op.sourceString as AST.BinaryOp,
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  CompareExpr(expr) {
    return expr.toAST()
  },

  BitOrExpr_or(left, _op, right) {
    return {
      kind: 'BinaryExpr',
      op: '|',
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  BitOrExpr(expr) {
    return expr.toAST()
  },

  BitXorExpr_xor(left, _op, right) {
    return {
      kind: 'BinaryExpr',
      op: '^',
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  BitXorExpr(expr) {
    return expr.toAST()
  },

  BitAndExpr_and(left, _op, right) {
    return {
      kind: 'BinaryExpr',
      op: '&',
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  BitAndExpr(expr) {
    return expr.toAST()
  },

  ShiftExpr_shift(left, op, right) {
    return {
      kind: 'BinaryExpr',
      op: op.sourceString as AST.BinaryOp,
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  ShiftExpr(expr) {
    return expr.toAST()
  },

  AddExpr_add(left, op, right) {
    return {
      kind: 'BinaryExpr',
      op: op.sourceString as AST.BinaryOp,
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  AddExpr(expr) {
    return expr.toAST()
  },

  MulExpr_mul(left, op, right) {
    return {
      kind: 'BinaryExpr',
      op: op.sourceString as AST.BinaryOp,
      left: left.toAST(),
      right: right.toAST(),
      span: span(this),
    } as AST.BinaryExpr
  },

  MulExpr(expr) {
    return expr.toAST()
  },

  UnaryExpr_neg(_op, operand) {
    return negated(operand, span(this))
  },

  SignedLiteral_neg(_op, operand) {
    return negated(operand, span(this))
  },

  Element_numbers(_start, numbers) {
    return plainNumbers(numbers)
  },

  Element_atom(atom, _ahead) {
    return atom.toAST()
  },

  ArgValue_number(_start, number) {
    return plainNumbers(number)[0]
  },

  ArgValue_atom(atom, _ahead) {
    return atom.toAST()
  },

  Arg_numbers(_start, numbers) {
    return plainNumbers(numbers).map((value): AST.Arg => ({ kind: 'Arg', name: null, value, span: value.span }))
  },

  Arg_atom(atom, _ahead) {
    return { kind: 'Arg', name: null, value: atom.toAST(), span: span(atom) } as AST.Arg
  },

  UnaryExpr_complement(_op, operand) {
    return {
      kind: 'UnaryExpr',
      op: '~',
      operand: operand.toAST(),
      span: span(this),
    } as AST.UnaryExpr
  },

  UnaryExpr_ref(_op, operand) {
    return {
      kind: 'UnaryExpr',
      op: '&',
      operand: operand.toAST(),
      span: span(this),
    } as AST.UnaryExpr
  },

  UnaryExpr_mut(_mut, operand) {
    const expr = operand.toAST() as AST.Expr
    // Set mut flag on the literal (or on the inner literal if wrapped in AnnotationExpr)
    if (expr.kind === 'LiteralExpr' || expr.kind === 'ArrayExpr' ||
        expr.kind === 'RepeatExpr' || expr.kind === 'TupleExpr') {
      expr.mut = true
      return expr
    }
    if (expr.kind === 'AnnotationExpr') {
      const inner = expr.expr
      if (inner.kind === 'LiteralExpr' || inner.kind === 'ArrayExpr' ||
          inner.kind === 'RepeatExpr' || inner.kind === 'TupleExpr') {
        inner.mut = true
        return expr
      }
    }
    // A constructor, mut Point(1, 2), is a tuple literal: the checker
    // refuses mut before a call that is no constructor.
    if (expr.kind === 'CallExpr' && (expr.callee.kind === 'IdentExpr' || expr.callee.kind === 'CallExpr')) {
      expr.mut = true
      return expr
    }
    // With its type written, mut Point(1, 2):Point, as a tuple is.
    if (expr.kind === 'AnnotationExpr' && expr.expr.kind === 'CallExpr' && (expr.expr.callee.kind === 'IdentExpr' || expr.expr.callee.kind === 'CallExpr')) {
      expr.expr.mut = true
      return expr
    }
    // mut n, where n is a def known later, which may be a literal: the name
    // keeps what `mut` is written before, for the checker
    let named = expr.kind === 'AnnotationExpr' ? expr.expr : expr
    while (named.kind === 'UnaryExpr' && named.op === '-') named = named.operand
    if (named.kind === 'IdentExpr' && laterNames.has(named)) {
      named.mut = operand.sourceString
      return expr
    }
    // mut "ab".fill() is mut of the call: the literal it is meant for is
    // written in parentheses with it.
    let receiver: AST.Expr = expr
    while (receiver.kind === 'CallExpr' || receiver.kind === 'MemberExpr' || receiver.kind === 'IndexExpr' || receiver.kind === 'SliceExpr') {
      receiver = receiver.kind === 'CallExpr' ? receiver.callee : receiver.object
    }
    const text = operand.sourceString
    const at = span(operand).start
    if (receiver !== expr && isMutLiteral(receiver)) {
      const literal = text.slice(receiver.span.start - at, receiver.span.end - at)
      throw new LiteralError(`mut goes on the literal itself: write (mut ${literal})${text.slice(receiver.span.end - at)}`, span(this))
    }
    throw new LiteralError(`mut goes before a literal (an array, a string or a tuple), not before ${text}`, span(this))
  },

  UnaryExpr(expr) {
    return expr.toAST()
  },

  CastExpr_cast(expr, op, type) {
    return {
      kind: 'CastExpr',
      op: op.sourceString,
      opSpan: span(op),
      expr: expr.toAST(),
      type: type.toAST(),
      span: span(this),
    } as AST.CastExpr
  },

  CastExpr_annotation(expr, typeAnnotation) {
    return {
      kind: 'AnnotationExpr',
      expr: expr.toAST(),
      type: typeAnnotation.toAST(),
      span: span(this),
    } as AST.AnnotationExpr
  },

  CastExpr(expr) {
    return expr.toAST()
  },

  // ============================================================================
  // Postfix: PrimaryExpr PostfixOp*
  // ============================================================================

  PostfixExpr(primary, ops) {
    let result = primary.toAST()

    for (const op of ops.children) {
      result = applyPostfixOp(result, op.toAST(), span(op))
    }

    return result
  },

  PostfixOp(suffix) {
    return suffix.toAST()
  },

  PostfixOp_call(_lp, argsOpt, _rp) {
    return { kind: 'call', args: first(argsOpt) ?? [] }
  },

  // ============================================================================
  // Primary Expressions
  // ============================================================================

  PrimaryExpr(expr) {
    // Handle ident specially - it returns a string but needs to be IdentExpr here
    if (expr.ctorName === 'ident') return identOrDef(expr.toAST() as string, span(expr))
    return expr.toAST()
  },

  TupleLiteral(_lp, args, _rp) {
    return {
      kind: 'TupleExpr',
      elements: args.toAST(),
      span: span(this),
    } as AST.TupleExpr
  },

  PrimaryExpr_group(_lp, expr, _rp) {
    return {
      kind: 'GroupExpr',
      expr: expr.toAST(),
      span: span(this),
    } as AST.GroupExpr
  },

  PrimaryExpr_unit(_lp, _rp) {
    return {
      kind: 'TupleExpr',
      elements: [],
      span: span(this),
    } as AST.TupleExpr
  },

  PrimaryExpr_sizeof(_sizeof, _lp, typeNode, _rp) {
    return {
      kind: 'SizeofExpr',
      type: typeNode.toAST(),
      span: span(this),
    } as AST.SizeofExpr
  },

  // Red, a unit variant: a name, as the callee of a constructor is
  PrimaryExpr_variant(typeName) {
    return { kind: 'IdentExpr', name: typeName.sourceString, span: span(typeName) } as AST.IdentExpr
  },

  PrimaryExpr_constructor(typeName, _lp, argsOpt, _rp) {
    return {
      kind: 'CallExpr',
      callee: {
        kind: 'IdentExpr',
        name: typeName.sourceString,
        span: span(typeName),
      } as AST.IdentExpr,
      args: first(argsOpt) ?? [],
      span: span(this),
    } as AST.CallExpr
  },

  // ============================================================================
  // If Expression
  // ============================================================================

  IfExpr_ifLet(_if, _let, pattern, _eq, condition, then, elifs, elseOpt) {
    return {
      kind: 'IfExpr',
      pattern: pattern.toAST(),
      condition: condition.toAST(),
      thenBranch: then.toAST(),
      elifs: elifs.children.map((e: ohm.Node) => e.toAST()),
      else_: first(elseOpt),
      span: span(this),
    } as AST.IfExpr
  },

  IfExpr_if(_if, condition, then, elifs, elseOpt) {
    return {
      kind: 'IfExpr',
      pattern: null,
      condition: condition.toAST(),
      thenBranch: then.toAST(),
      elifs: elifs.children.map((e: ohm.Node) => e.toAST()),
      else_: first(elseOpt),
      span: span(this),
    } as AST.IfExpr
  },

  ElifBranch_elifLet(_elif, _let, pattern, _eq, condition, then) {
    return {
      kind: 'ElifBranch',
      pattern: pattern.toAST(),
      condition: condition.toAST(),
      thenBranch: then.toAST(),
      span: span(this),
    } as AST.ElifBranch
  },

  ElifBranch_elif(_elif, condition, then) {
    return {
      kind: 'ElifBranch',
      pattern: null,
      condition: condition.toAST(),
      thenBranch: then.toAST(),
      span: span(this),
    } as AST.ElifBranch
  },

  ElseBranch(_else, body) {
    return body.toAST()
  },

  LetPattern_constructor(typeIdent, _lp, elements, _rp) {
    return {
      kind: 'constructor',
      type: typeIdent.sourceString,
      elements: elements.toAST(),
      span: span(typeIdent),
    } as AST.LetPattern
  },

  LetPattern_variant(typeIdent) {
    return {
      kind: 'variant',
      type: typeIdent.sourceString,
      span: span(typeIdent),
    } as AST.LetPattern
  },

  LetPattern_binding(name) {
    return {
      kind: 'binding',
      name: name.sourceString,
      span: span(this),
    } as AST.LetPattern
  },

  LetPatternList(list) {
    return list.asIteration().children.map((e: ohm.Node) => e.toAST())
  },

  LetPatternElem_named(ident, _colon, name) {
    return {
      kind: 'named',
      field: ident.sourceString,
      span: span(ident),
      pattern: partPattern(name),
    } as AST.LetPatternElement
  },

  LetPatternElem_namedShort(ident, _colon) {
    return {
      kind: 'namedShort',
      field: ident.sourceString,
      span: span(ident),
    } as AST.LetPatternElement
  },

  LetPatternElem_positional(name) {
    return {
      kind: 'positional',
      pattern: partPattern(name),
    } as AST.LetPatternElement
  },

  // ============================================================================
  // Arguments
  // ============================================================================

  ArgList(list) {
    // (an Arg may be several numbers)
    return list.asIteration().children.flatMap((a: ohm.Node) => a.toAST())
  },

  Arg_named(name, _colon, expr) {
    return {
      kind: 'Arg',
      name: name.sourceString,
      value: expr.toAST(),
      span: span(this),
    } as AST.Arg
  },

  Arg_shorthand(name, _colon) {
    return {
      kind: 'Arg',
      name: name.sourceString,
      // The value of (n:) is read exactly as the second n in (n: n).
      value: inlineDef(name.sourceString, span(name)),
      span: span(this),
    } as AST.Arg
  },

  Arg_type(type, _lookahead) {
    return typeArg(type)
  },

  Arg_otherType(type, _lookahead) {
    return typeArg(type)
  },

  TypeLit(_lookahead, type) {
    return type.toAST()
  },

  Arg_positional(expr, _lookahead) {
    return { kind: 'Arg', name: null, value: expr.toAST(), span: span(expr) } as AST.Arg
  },

  Arg_unfinished(expr) {
    return { kind: 'Arg', name: null, value: expr.toAST(), span: span(expr) } as AST.Arg
  },

  // ============================================================================
  // Literals
  // ============================================================================

  literal(lit) {
    return lit.toAST()
  },

  ArrayLiteral_repeat(_lb, value, _semi, count, _rb) {
    return {
      kind: 'RepeatExpr',
      value: value.toAST(),
      count: count.toAST(),
      span: span(this),
    } as AST.RepeatExpr
  },

  ArrayLiteral_list(_lb, elements, _trailing, _rb) {
    return {
      kind: 'ArrayExpr',
      // (an Element may be several numbers)
      elements: elements.asIteration().children.flatMap((e: ohm.Node) => e.toAST()),
      span: span(this),
    } as AST.ArrayExpr
  },

  numberLiteral_float(num) {
    return num.toAST()
  },

  numberLiteral_int(num) {
    return num.toAST()
  },

  malformedNumber(_neg, _int, _dot, _frac, _e, _sign, _exp, _tail) {
    const text = this.sourceString
    const digits = text.replace(/^-/, '')
    const why = digits.startsWith('0d')
      ? 'dozenal literals (0d) were removed: write the number in decimal or hex'
      : digits.startsWith('0x')
        ? 'a hex literal is 0x and digits 0 to 9 and a to f'
        : digits.startsWith('0b')
          ? 'a binary literal is 0b and digits 0 and 1'
          : digits.startsWith('0o')
            ? 'octal literals (0o) were removed: write the number in decimal or hex'
            : /^[0-9]+[eE][-+]?[0-9]+$/.test(digits)
              ? `a float has digits on both sides of its point: write ${text.replace(/[eE]/, '.0e')}`
              : /^[0-9]+x[0-9]+$/.test(digits) && this.source.sourceString[this.source.startIdx - 1] === '['
                ? `packed arrays ([NxM]T) were removed: write nested arrays, [${digits.replace('x', '][')}]T`
                : 'a number is digits, and a name cannot start with one'
    throw new LiteralError(`${text} is no number: ${why}`, span(this))
  },

  intLiteral(negOpt, num) {
    const isNeg = negOpt.sourceString === '-'
    const ast = num.toAST()
    if (isNeg && ast.value.kind === 'int') {
      ast.value.value = -ast.value.value
    }
    return ast
  },

  decimalLiteral(_digits) {
    return intOf(this.sourceString, span(this))
  },

  hexLiteral(_prefix, _digits) {
    return intOf(this.sourceString, span(this))
  },

  binaryLiteral(_prefix, _digits) {
    return intOf(this.sourceString, span(this))
  },

  floatLiteral(_neg, _int, _dot, _frac, _exp) {
    return floatOf(this.sourceString, span(this))
  },

  stringLiteral(str) {
    return str.toAST()
  },

  utf8String(_lq, chars, _rq) {
    const bytes = piecesToBytes(chars.children.map((c: ohm.Node) => c.toAST() as Piece))
    return {
      kind: 'LiteralExpr',
      value: { kind: 'string', bytes },
      span: span(this),
    } as AST.LiteralExpr
  },

  // 'a' is the int 97: one codepoint, a character or an escape, never a byte
  // of its UTF-8 encoding. It is the value itself, as a parenthesised value
  // is. None or several are an error: a string is written in double quotes.
  codepointLiteral(_lq, chars, _rq) {
    const parts = chars.children.map((c: ohm.Node) => {
      const piece = c.toAST() as Piece
      return codepoint(typeof piece === 'string' ? piece.codePointAt(0)! : piece.byte, span(c))
    })
    if (parts.length === 0) {
      throw new LiteralError(`'' holds no character: write one between single quotes, or "" for an empty string`, span(this))
    }
    if (parts.length > 1) {
      throw new LiteralError(`${this.sourceString} holds ${parts.length} characters: a single-quoted literal is one codepoint; write a string in double quotes, or one codepoint each`, span(this))
    }
    return { ...parts[0], span: span(this) }
  },

  hexString(_prefix, hexChars, _rq) {
    const hex = hexChars.sourceString.replace(/\s+/g, '')
    const bytes = hexToBytes(hex)
    return {
      kind: 'LiteralExpr',
      value: { kind: 'string', bytes },
      span: span(this),
    } as AST.LiteralExpr
  },

  malformedString(prefix, _lq, _chars, _rq) {
    if (prefix.sourceString === 'b') {
      throw new LiteralError(`${this.sourceString}: base64 strings (b"…") were removed: write the bytes as a hex string, x"…"`, span(this))
    }
    throw new LiteralError(`${this.sourceString} is no hex string: x"…" holds hex digits, two to a byte, and whitespace between bytes`, span(this))
  },

  dqChar(char) {
    return char.toAST()
  },

  sqChar(char) {
    return char.toAST()
  },

  // \xHH is the byte HH in a string, and the codepoint HH in single quotes.
  escapeSeq_hex(_backslash, _x, d1, d2) {
    return { byte: parseInt(d1.sourceString + d2.sourceString, 16) }
  },

  escapeSeq_simple(_backslash, char) {
    const c = char.sourceString
    switch (c) {
      case 'n':
        return '\n'
      case 't':
        return '\t'
      case 'r':
        return '\r'
      case '\\':
        return '\\'
      case '"':
        return '"'
      case "'":
        return "'"
      default:
        return c
    }
  },

  noneLiteral(_none) {
    return { kind: 'LiteralExpr', value: { kind: 'none' }, span: span(this) } as AST.LiteralExpr
  },

  boolLiteral(bool) {
    return {
      kind: 'LiteralExpr',
      value: { kind: 'bool', value: bool.sourceString === 'true' },
      span: span(this),
    } as AST.LiteralExpr
  },

  // ============================================================================
  // Identifiers
  // ============================================================================

  ident(_first, _rest) {
    return this.sourceString
  },

  // ============================================================================
  // Fallbacks
  // ============================================================================

  _terminal() {
    return this.sourceString
  },

  _iter(...children) {
    return children.map((c: ohm.Node) => c.toAST())
  },
}

// Create semantics instance and add operations (consumer provides grammar)
export function createSemantics(grammar: ohm.Grammar): ohm.Semantics {
  return grammar.createSemantics().addOperation<unknown>('toAST', semanticsActions)
}

// ============================================================================
// Helper: Apply suffix to build AST node
// ============================================================================

function applySuffix(base: AST.Expr, suffix: AccessSuffix, suffixSpan: Span): AST.Expr {
  switch (suffix.kind) {
    case 'field':
      return {
        kind: 'MemberExpr',
        object: base,
        member: { kind: 'field', name: suffix.name },
        span: { start: base.span.start, end: suffixSpan.end },
      } as AST.MemberExpr

    case 'tupleIndex':
      return {
        kind: 'MemberExpr',
        object: base,
        member: { kind: 'index', value: suffix.value },
        span: { start: base.span.start, end: suffixSpan.end },
      } as AST.MemberExpr

    case 'deref':
      return {
        kind: 'MemberExpr',
        object: base,
        member: { kind: 'deref' },
        span: { start: base.span.start, end: suffixSpan.end },
      } as AST.MemberExpr

    case 'typePun':
      return {
        kind: 'MemberExpr',
        object: base,
        member: { kind: 'type', type: suffix.type },
        span: { start: base.span.start, end: suffixSpan.end },
      } as AST.MemberExpr

    case 'index':
      return {
        kind: 'IndexExpr',
        object: base,
        index: suffix.expr,
        span: { start: base.span.start, end: suffixSpan.end },
      } as AST.IndexExpr

    case 'slice':
      return {
        kind: 'SliceExpr',
        object: base,
        start: suffix.start,
        end: suffix.end,
        span: { start: base.span.start, end: suffixSpan.end },
      } as AST.SliceExpr
  }
}

function applyPostfixOp(base: AST.Expr, op: PostfixOp, opSpan: Span): AST.Expr {
  if (op.kind === 'call') {
    return {
      kind: 'CallExpr',
      callee: base,
      args: op.args,
      span: { start: base.span.start, end: opSpan.end },
    } as AST.CallExpr
  }

  // Otherwise it's an AccessSuffix
  return applySuffix(base, op, opSpan)
}
