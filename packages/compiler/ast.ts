// AST types for Encantis language
// All nodes include span for sourcemap support

import type { Amount } from './amounts'
import type { ResolvedType, TypeClass } from './types'

export interface Span {
  start: number // byte offset
  end: number // byte offset
}

// Base for all AST nodes
interface BaseNode {
  span: Span
}

// ============================================================================
// Module (top-level)
// ============================================================================

export interface Module extends BaseNode {
  kind: 'Module'
  decls: Declaration[]
  // Where a def's name is written in an expression after the def: the
  // parser puts a copy of the def's value there, and each is a use of the
  // def. Where the value names something, or is another module's, the name
  // stays, a use as well. Present only where there is one.
  defUses?: DefUse[]
}

// The def declared at `decl` (where its declaration starts) is used at `at`
// (where its name is written).
export interface DefUse {
  decl: number
  at: number
}

// ============================================================================
// Declarations
// ============================================================================

export type Declaration =
  | ImportDecl
  | ExportDecl
  | FuncDecl
  | TypeFuncDecl
  | TypeDecl
  | EnumDecl
  | DataDecl
  | DefDecl
  | GlobalDecl
  | MemoryDecl
  | TestDecl

// import "module" "name" func ...
// import "module" ( "name" func ... )
export interface ImportDecl extends BaseNode {
  kind: 'ImportDecl'
  module: string
  items: ImportItem[]
}

export interface ImportItem extends BaseNode {
  kind: 'ImportItem'
  name: string
  // (a TypeDecl: a type of another module, its declaration written again)
  item: ImportFunc | ImportTypeFunc | ImportGlobal | ImportDef | TypeDecl | ImportVariant | ImportName
}

// "stone": a name alone, which is what the other module declares by it. In
// the module checked (TypeCheckResult.module) it is the item for that, with
// null for what is not written here.
export interface ImportName extends BaseNode {
  kind: 'ImportName'
  ident: string
}

// "Circle": a variant of an enum another source module exports, for its
// values. Made of a name alone, so it is never written out.
export interface ImportVariant extends BaseNode {
  kind: 'ImportVariant'
  ident: string
}

// The names an exported type gives other modules, each with where it is
// written: its own, and an enum's variants'
export function exportedNames(decl: Declaration): { name: string; at: number; node: TypeDecl | EnumDecl | EnumVariant }[] {
  if (decl.kind === 'TypeDecl' && decl.exported) return [{ name: decl.ident.name, at: decl.ident.span.start, node: decl }]
  if (decl.kind !== 'EnumDecl' || !decl.exported) return []
  return [{ name: decl.ident, at: decl.identSpan.start, node: decl }, ...decl.variants.map((v) => ({ name: v.name, at: v.span.start, node: v }))]
}

// The name an import item has in the module, where it writes one: a
// function's, global's or def's own, a generic type's, a brand's
export function importedLocal(item: ImportItem['item']): string | null {
  return item.kind === 'TypeDecl' ? item.ident.name : item.ident
}

// Whether an item is a name alone, also once the checker has declared it (see
// ImportName): its name here is the one in its quotes, where `item` starts
export function importedAlone({ item, span }: ImportItem): boolean {
  return item.span.start === span.start + 1
}

export interface ImportFunc extends BaseNode {
  kind: 'ImportFunc'
  ident: string | null
  signature: FuncSignature | null // null: the other module's (ImportName)
}

// func Vec(comptime T: type) -> type: a generic type of another source
// module, imported as the function it is. Its body stays where it is declared.
export interface ImportTypeFunc extends BaseNode {
  kind: 'ImportTypeFunc'
  ident: string
  params: Field[] | null // null: the other module's (ImportName)
}

export interface ImportGlobal extends BaseNode {
  kind: 'ImportGlobal'
  ident: string
  type: Type | null // null: the other module's (ImportName)
}

// def stone: a constant of another source module, whose value stays there
export interface ImportDef extends BaseNode {
  kind: 'ImportDef'
  ident: string
  // Imported by its name alone, or a name of which nothing is known
  byName?: true
}

// export "name" ...
export interface ExportDecl extends BaseNode {
  kind: 'ExportDecl'
  name: string
  item: FuncDecl | TypeFuncDecl | GlobalDecl | DefDecl | MemoryDecl
}

// func name(params) -> returns { body }
export interface FuncDecl extends BaseNode {
  kind: 'FuncDecl'
  // `inline func`: each call is the body put in at the call (reference 3.5)
  inline?: true
  ident: string | null
  // Where its name stands, when it has one
  identSpan?: Span
  signature: FuncSignature
  body: FuncBody
}

// func Name(comptime T: type) -> type => Type
// A generic type: a function from types to a type, applied as Name(u32).
export interface TypeFuncDecl extends BaseNode {
  kind: 'TypeFuncDecl'
  ident: string
  params: Field[]
  body: Type
  // `-> type => brand (...)`: each application is a brand (reference 2.13)
  brand?: true
}

// A signature declares its parameters and gives a result type.
export interface FuncSignature extends BaseNode {
  kind: 'FuncSignature'
  input: Type   // The input type (tuple, single type, or void)
  output: Type  // The output type (defaults to void if omitted in source)
}

export interface FieldList extends BaseNode {
  kind: 'FieldList'
  fields: Field[]
}

export interface Field extends BaseNode {
  kind: 'Field'
  ident: string | null
  type: Type
  // A parameter given at compile time (`comptime T: type`): bound when the
  // function is instantiated and absent from the instance's signature. Absent,
  // not false, on every other field.
  comptime?: true
  // Where the name of a comptime parameter stands, a type parameter or a
  // function parameter: the field begins at the keyword before it. Any other
  // field begins with its name.
  identSpan?: Span
}

export type FuncBody = Block | ArrowBody

export interface Block extends BaseNode {
  kind: 'Block'
  stmts: Statement[]
}

export interface ArrowBody extends BaseNode {
  kind: 'ArrowBody'
  expr: Expr
}

// type Name = Type (type alias)
export interface TypeDecl extends BaseNode {
  kind: 'TypeDecl'
  ident: TypeRef
  type: Type
  // `type RopeId = brand u32`: a type of its own, which only itself, an
  // untyped constant and `as` give a value of (reference 2.13)
  brand?: true
  // `export type Point = (x: f32, y: f32)`: other modules import it by its
  // name. The declaration stays one of the module; its span starts at `export`.
  exported?: true
}

// enum Name { Variant1, Variant2(payload), ... }
export interface EnumDecl extends BaseNode {
  kind: 'EnumDecl'
  ident: string
  // Where its name is written, after `enum`
  identSpan: Span
  variants: EnumVariant[]
  // `export enum`: other modules import it, and each variant, by name
  exported?: true
}

export interface EnumVariant extends BaseNode {
  kind: 'EnumVariant'
  name: string
  fields: Field[] | null // null for unit variants
}

// def name = expr
export interface DefDecl extends BaseNode {
  kind: 'DefDecl'
  ident: string
  value: Expr
}

// data name = expr
// data name:Type = expr
export interface DataDecl extends BaseNode {
  kind: 'DataDecl'
  ident: string
  type?: Type  // Optional type annotation on LHS
  // data name @ address: the address it is placed at, a constant
  at?: Expr
  value: Expr
}

// global name: type = expr, or global name: type, which is set before it is read
export interface GlobalDecl extends BaseNode {
  kind: 'GlobalDecl'
  pattern: Pattern
  type: Type | null
  value: Expr | null
}

// memory, or memory min
export interface MemoryDecl extends BaseNode {
  kind: 'MemoryDecl'
  min: number | null
}

// test "name" { ... }
export interface TestDecl extends BaseNode {
  kind: 'TestDecl'
  name: string
  children: TestItem[]
}

export type TestItem =
  | TestDecl
  | ImportDecl
  | DataDecl
  | DefDecl
  | FuncDecl
  | TypeFuncDecl
  | Statement

// ============================================================================
// Statements
// ============================================================================

// A FuncDecl or TypeFuncDecl among a body's statements is a nested function
// (reference 3.4); the checker refuses the generic forms there.
export type Statement =
  | FuncDecl
  | TypeFuncDecl
  | LetStmt
  | PatternAssign
  | WhileStmt
  | ForStmt
  | LoopStmt
  | DoStmt
  | ReturnStmt
  | BreakStmt
  | DeferStmt
  | ContinueStmt
  | AssertStmt
  | AssignmentStmt
  | ExpressionStmt

// assert expr
export interface AssertStmt extends BaseNode {
  kind: 'AssertStmt'
  expr: Expr
}

// let pattern: type [= expr]
export interface LetStmt extends BaseNode {
  kind: 'LetStmt'
  pattern: Pattern
  type: Type | null
  value: Expr | null
}

// (a, b) = expr: assigns variables that exist through a tuple pattern
export interface PatternAssign extends BaseNode {
  kind: 'PatternAssign'
  pattern: TuplePattern
  value: Expr
}

// while expr { ... }
export interface WhileStmt extends BaseNode {
  kind: 'WhileStmt'
  condition: Expr
  body: Block
}

// for binding in expr { ... }
export interface ForStmt extends BaseNode {
  kind: 'ForStmt'
  binding: ForBinding
  iterable: Expr
  body: Block
}

export interface ForBinding extends BaseNode {
  kind: 'ForBinding'
  value: string
  index: string | null
  // for &x in xs: the value is each element's address, a *T
  address?: boolean
}

// The name of a loop or a do, and where a break or continue names it. Labels
// are a namespace of their own: they shadow no variable.
export interface Label {
  name: string
  span: Span
}

// loop [name] { ... }
export interface LoopStmt extends BaseNode {
  kind: 'LoopStmt'
  // Written `while let p = x { ... }`, which is the
  // `loop { if let p = x { ... } else { break } }` its body holds
  whileLet?: true
  label: Label | null
  body: Block
}

// do [name] { ... }: wasm's block, which a break leaves
export interface DoStmt extends BaseNode {
  kind: 'DoStmt'
  label: Label | null
  body: Block
}

// return [expr] [when expr]
export interface ReturnStmt extends BaseNode {
  kind: 'ReturnStmt'
  value: Expr | null
  when: Expr | null
}

// break [name] [when expr]
export interface BreakStmt extends BaseNode {
  kind: 'BreakStmt'
  label: Label | null
  when: Expr | null
  // The one that ends a `while let`, which nobody wrote
  implied?: true
}

// defer f(x): runs the call when the enclosing block exits
export interface DeferStmt extends BaseNode {
  kind: 'DeferStmt'
  expr: Expr
}

// continue [name] [when expr]
export interface ContinueStmt extends BaseNode {
  kind: 'ContinueStmt'
  label: Label | null
  when: Expr | null
}

// lvalue op= expr
export interface AssignmentStmt extends BaseNode {
  kind: 'AssignmentStmt'
  target: LValue
  op: AssignOp
  value: Expr
}

export type AssignOp =
  | '='
  | '+='
  | '-='
  | '*='
  | '/='
  | '%='
  | '&='
  | '|='
  | '^='
  | '<<='
  | '>>='
  | '<<<='
  | '>>>='

// Standalone expression
export interface ExpressionStmt extends BaseNode {
  kind: 'ExpressionStmt'
  expr: Expr
}

// ============================================================================
// Expressions
// ============================================================================

export type Expr =
  | BinaryExpr
  | UnaryExpr
  | CastExpr
  | AnnotationExpr
  | CallExpr
  | MemberExpr
  | IndexExpr
  | SliceExpr
  | CoalesceExpr
  | IdentExpr
  | TypeExpr
  | LiteralExpr
  | ArrayExpr
  | RepeatExpr
  | IfExpr
  | TupleExpr
  | GroupExpr
  | SizeofExpr

// left op right
export interface BinaryExpr extends BaseNode {
  kind: 'BinaryExpr'
  op: BinaryOp
  left: Expr
  right: Expr
}

export type BinaryOp =
  | '||'
  | '&&'
  | '=='
  | '!='
  | '<'
  | '>'
  | '<='
  | '>='
  | '|'
  | '^'
  | '&'
  | '<<'
  | '>>'
  | '<<<'
  | '>>>'
  | '+'
  | '-'
  | '*'
  | '/'
  | '%'

// op expr
export interface UnaryExpr extends BaseNode {
  kind: 'UnaryExpr'
  op: UnaryOp
  operand: Expr
}

export type UnaryOp = '-' | '~' | '!' | '&'

export type Conversion = 'as' | 'to' | 'asbits' | 'within'

export interface CastExpr extends BaseNode {
  kind: 'CastExpr'
  op: Conversion
  opSpan: Span
  expr: Expr
  type: Type
}

// expr : type (type annotation)
export interface AnnotationExpr extends BaseNode {
  kind: 'AnnotationExpr'
  expr: Expr
  type: Type
}

// callee(args)
export interface CallExpr extends BaseNode {
  kind: 'CallExpr'
  callee: Expr
  args: Arg[]
  // Written `mut Point(1, 2)`: a constructor is a tuple literal (#192); the
  // checker refuses `mut` before any other call.
  mut?: boolean
}

// A type written as a call argument: f([]u8, xs), f(Point, a, b). It is only
// meaningful where the parameter is `comptime T: type`.
export interface TypeExpr extends BaseNode {
  kind: 'TypeExpr'
  type: Type
}

export interface Arg extends BaseNode {
  kind: 'Arg'
  name: string | null // null for positional
  value: Expr | null // null for shorthand (name:)
}

// `x:` is shorthand for `x: x`. The identifier it stands for is one node per
// argument, so the type the checker records for it is the one codegen finds.
const shorthandValues = new WeakMap<Arg, IdentExpr>()

export function argValue(arg: Arg): Expr | null {
  if (arg.value || !arg.name) return arg.value
  let ident = shorthandValues.get(arg)
  if (!ident) {
    ident = { kind: 'IdentExpr', name: arg.name, span: arg.span }
    shorthandValues.set(arg, ident)
  }
  return ident
}

// expr.member or expr.0 or expr.* or expr.type
export interface MemberExpr extends BaseNode {
  kind: 'MemberExpr'
  object: Expr
  member: MemberAccess
}

export type MemberAccess =
  | { kind: 'field'; name: string }
  | { kind: 'index'; value: number }
  | { kind: 'deref' }
  | { kind: 'type'; type: Type }

// expr[index]
// items[start..end], with either bound left out
export interface SliceExpr extends BaseNode {
  kind: 'SliceExpr'
  object: Expr
  start: Expr | null
  end: Expr | null
}

export interface IndexExpr extends BaseNode {
  kind: 'IndexExpr'
  object: Expr
  index: Expr
}

// expr ?? default — optional unwrap or bounds-checked index with fallback
export interface CoalesceExpr extends BaseNode {
  kind: 'CoalesceExpr'
  expr: Expr
  fallback: Expr
}

// identifier
export interface IdentExpr extends BaseNode {
  kind: 'IdentExpr'
  name: string
  // mut n, for a def known once the module's imports are (imported-defs.ts):
  // what `mut` is written before
  mut?: string
}

// literal values
export interface LiteralExpr extends BaseNode {
  kind: 'LiteralExpr'
  value: LiteralValue
  // Written in single quotes ('a'): an int that is a codepoint, never a string.
  quoted?: true
  // In an instance of a generic, the number a comptime value parameter of
  // this name was given, put where the name was read.
  param?: string
  // And what it may be, in the check of the generic for no number in
  // particular: a function, as a copy of the literal has the same.
  amount?: () => Amount
  mut?: boolean  // mutable data, skip deduplication in data section
}

export type LiteralValue =
  | { kind: 'int'; value: bigint; radix: 10 | 16 | 2 }
  // f32: the f32 nearest the decimals written, where it is not the f32
  // nearest `value` (a decimal just past halfway between two f32s)
  | { kind: 'float'; value: number; f32?: number }
  | { kind: 'string'; bytes: Uint8Array }
  | { kind: 'bool'; value: boolean }
  // `none`, the none of the optional its context wants
  | { kind: 'none' }

// What `mut` can be written before: a literal laid out in memory.
export function isMutLiteral(expr: Expr): expr is LiteralExpr | ArrayExpr | RepeatExpr | TupleExpr {
  return expr.kind === 'LiteralExpr' || expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr' || expr.kind === 'TupleExpr'
}

// A number literal's value negated: a new value, its f32 too where it has
// one of its own (utils' decimalF32)
export function negatedLiteral(value: LiteralValue): LiteralValue {
  if (value.kind === 'float') return value.f32 === undefined ? { ...value, value: -value.value } : { ...value, value: -value.value, f32: -value.f32 }
  if (value.kind === 'int') return { ...value, value: -value.value }
  return value
}

// [expr, expr, ...]
export interface ArrayExpr extends BaseNode {
  kind: 'ArrayExpr'
  elements: Expr[]
  mut?: boolean  // mutable data, skip deduplication in data section
}

// [expr; count] - repeat value count times
export interface RepeatExpr extends BaseNode {
  kind: 'RepeatExpr'
  value: Expr
  count: Expr
  mut?: boolean  // mutable data, skip deduplication in data section
}

// if expr { ... } elif ... else ...
// if let pattern = expr { ... } elif let ... else ...
export interface IfExpr extends BaseNode {
  kind: 'IfExpr'
  // The test of a `while let`
  whileLet?: true
  pattern: LetPattern | null // non-null for if-let
  condition: Expr
  thenBranch: Block
  elifs: ElifBranch[]
  else_: Block | null
}

export interface ElifBranch extends BaseNode {
  kind: 'ElifBranch'
  pattern: LetPattern | null // non-null for elif-let
  condition: Expr
  thenBranch: Block
}

// The pattern of an if let: a name, or a variant of an enum.
// `span` of a constructor or variant pattern is where its name is written
export type LetPattern =
  | { kind: 'constructor'; type: string; elements: LetPatternElement[]; span: Span }
  | { kind: 'variant'; type: string; span: Span }
  // `span` is where the name stands: an if let defines it there. A name of _
  // binds nothing, as in an IdentPattern
  | { kind: 'binding'; name: string; span: Span }

// What a part of a variant pattern binds: a name, or nothing (_)
export type PartPattern = { kind: 'binding'; name: string; span: Span } | { kind: 'wildcard' }

// `span` of a part by name is where the field's name is written
export type LetPatternElement =
  | { kind: 'named'; field: string; pattern: PartPattern; span: Span }
  | { kind: 'namedShort'; field: string; span: Span }
  | { kind: 'positional'; pattern: PartPattern }

// The name a part of a variant pattern binds and where it is bound, the
// offset its binding's type is recorded at: a shorthand `r:` binds its
// field's name where it is written, `r: x` and `x` bind `x`. Null for a part
// that binds nothing (`_`).
export function partBinding(part: LetPatternElement): { name: string; at: number } | null {
  if (part.kind === 'namedShort') return { name: part.field, at: part.span.start }
  return part.pattern.kind === 'binding' ? { name: part.pattern.name, at: part.pattern.span.start } : null
}

// (expr, expr) or (name: expr, name: expr)
export interface TupleExpr extends BaseNode {
  kind: 'TupleExpr'
  elements: Arg[]
  mut?: boolean  // mutable data, skip deduplication in data section
}

// (expr)
export interface GroupExpr extends BaseNode {
  kind: 'GroupExpr'
  expr: Expr
}

// sizeof(Type)
export interface SizeofExpr extends BaseNode {
  kind: 'SizeofExpr'
  type: Type
}

// ============================================================================
// L-Values (assignable expressions)
// ============================================================================

export type LValue = IdentExpr | MemberExpr | IndexExpr | SliceExpr | Pattern

// ============================================================================
// Patterns
// ============================================================================

export type Pattern = IdentPattern | TuplePattern

// Single identifier
export interface IdentPattern extends BaseNode {
  kind: 'IdentPattern'
  name: string
}

// (a, b) or (x:, y:) or (x: a, y: b)
export interface TuplePattern extends BaseNode {
  kind: 'TuplePattern'
  elements: PatternElement[]
}

export type PatternElement =
  | { kind: 'positional'; pattern: Pattern }
  // null = shorthand (x:). `span` covers the element, the binding last.
  | { kind: 'named'; field: string; binding: string | null; span: Span }

// ============================================================================
// Types
// ============================================================================

export type Type =
  | PrimitiveType
  | PointerType
  | IndexedType
  | CompositeType
  | TypeRef
  | TypeApply
  | TypeType
  | BoundType
  | FuncType
  | OptionalType

export interface PrimitiveType extends BaseNode {
  kind: 'PrimitiveType'
  name:
    | 'i8'
    | 'i16'
    | 'i32'
    | 'i64'
    | 'u8'
    | 'u16'
    | 'u32'
    | 'u64'
    | 'f32'
    | 'f64'
    | 'bool'
  max?: bigint
  // A bound written as a name or an expression (u32#n, u32#(n + 1)), for the
  // checker to compute; a bound written in digits is `max`.
  bound?: Expr
}

// *type or *mut type
export interface PointerType extends BaseNode {
  kind: 'PointerType'
  pointee: Type
  mutable?: boolean
  optional?: boolean
}

// Index specifiers: framing markers for serialization
// ! = ends at a zero element
export type IndexSpecifier = { kind: 'null' } // terminated (!)

// Bracket types: []T, [*]T, [5]T, [n]T, [!]T
export interface IndexedType extends BaseNode {
  kind: 'IndexedType'
  element: Type
  // Size can be:
  // - number: a length in digits, [5]T
  // - 'expr': a length written as a constant expression, [n]T, [k * 2]T, in
  //   `length`, for the checker to compute
  // - null: no length, []T, [*]T, [!]T
  size: number | 'expr' | null
  length?: Expr
  specifiers: IndexSpecifier[] // framing: [!]T, at most one
  manyPointer?: boolean // true for [*]T (thin pointer), false/undefined for []T (fat slice)
  mutable?: boolean // true for []mut T, [*]mut T
  optional?: boolean // true for ?[]T, ?[*]T
}

// () or (type, type) or (name: type, name: type). One type without a name in
// parentheses, (u32), is that type: see ungroupedType.
export interface CompositeType extends BaseNode {
  kind: 'CompositeType'
  fields: Field[]
  // `type T = extern (...)`: laid out in memory as wasm32's C lays out a
  // struct (reference 9.6). Only a type declaration writes one.
  extern?: true
}

// A type in parentheses is the type inside, however many there are: (u32) is
// u32, as (x) is x among expressions. A named field, (v: f64), makes a struct.
// Only the parentheses after `->` and around parameters are a list as well,
// and those are read as one before the types in them are.
export function ungroupedType(type: Type): Type {
  while (type.kind === 'CompositeType' && !type.extern && type.fields.length === 1 && !type.fields[0].ident && !type.fields[0].comptime) {
    type = type.fields[0].type
  }
  return type
}

// Named type reference (uppercase identifier)
export interface TypeRef extends BaseNode {
  kind: 'TypeRef'
  name: string // e.g., "Point", "Color"
}

// A generic type applied to its arguments: Vec(u32), Map(K, Vec(V))
export interface TypeApply extends BaseNode {
  kind: 'TypeApply'
  name: string
  args: (Type | ValueArg)[]
}

// A number given to a value parameter of a generic type: the 8 of Ring(8, u32)
export interface ValueArg extends BaseNode {
  kind: 'ValueArg'
  value: Expr
}

// The keyword `type`, as the type of a comptime parameter, or the class of
// one, `comptime T: int` (reference 8.3). Classes joined by `+` (`int + ord`)
// are a near miss, parsed so that the checker can say which one class to
// write: they are `joined`, and `class` is then unset.
export interface TypeType extends BaseNode {
  kind: 'TypeType'
  class?: TypeClass
  joined?: TypeClass[]
}

export type { TypeClass }

// `?Buf`: the pointer or slice a name stands for, as one that may be none.
// Its own node, so that a type parameter put in for the name (?T) is still
// made optional.
export interface OptionalType extends BaseNode {
  kind: 'OptionalType'
  type: Type
}

// A type the compiler has already evaluated. Never parsed: instantiating a
// generic puts one wherever a type parameter was named, and the value of
// another module's def has one for each type written in it. The type is behind a
// function: it is no part of the tree, and may refer to itself, so that what
// walks the tree ends here.
export interface BoundType extends BaseNode {
  kind: 'BoundType'
  name: string // the type parameter it replaced, or the type as written
  type: () => ResolvedType
}

// Function type: input -> output
// Examples: i32 -> i32, (i32, i32) -> i32, () -> i32
export interface FuncType extends BaseNode {
  kind: 'FuncType'
  input: Type   // The input type
  output: Type  // The output type
}

// ============================================================================
// AST Visitor Pattern
// ============================================================================

/**
 * Visitor interface for traversing the AST.
 * All methods are optional - implement only the ones you need.
 * Return false from any method to skip traversing children of that node.
 */
export interface ASTVisitor {
  // Declarations
  visitModule?(node: Module): void | false
  visitImportDecl?(node: ImportDecl): void | false
  visitExportDecl?(node: ExportDecl): void | false
  visitFuncDecl?(node: FuncDecl): void | false
  visitTypeFuncDecl?(node: TypeFuncDecl): void | false
  visitTypeDecl?(node: TypeDecl): void | false
  visitDataDecl?(node: DataDecl): void | false
  visitDefDecl?(node: DefDecl): void | false
  visitGlobalDecl?(node: GlobalDecl): void | false
  visitMemoryDecl?(node: MemoryDecl): void | false
  visitTestDecl?(node: TestDecl): void | false

  // Statements
  visitLetStmt?(node: LetStmt): void | false
  visitPatternAssign?(node: PatternAssign): void | false
  visitWhileStmt?(node: WhileStmt): void | false
  visitForStmt?(node: ForStmt): void | false
  visitLoopStmt?(node: LoopStmt): void | false
  visitDoStmt?(node: DoStmt): void | false
  visitReturnStmt?(node: ReturnStmt): void | false
  visitBreakStmt?(node: BreakStmt): void | false
  visitContinueStmt?(node: ContinueStmt): void | false
  visitAssertStmt?(node: AssertStmt): void | false
  visitAssignmentStmt?(node: AssignmentStmt): void | false
  visitExpressionStmt?(node: ExpressionStmt): void | false
  visitDeferStmt?(node: DeferStmt): void | false

  // Expressions
  visitBinaryExpr?(node: BinaryExpr): void | false
  visitUnaryExpr?(node: UnaryExpr): void | false
  visitCastExpr?(node: CastExpr): void | false
  visitAnnotationExpr?(node: AnnotationExpr): void | false
  visitCallExpr?(node: CallExpr): void | false
  visitMemberExpr?(node: MemberExpr): void | false
  visitIndexExpr?(node: IndexExpr): void | false
  visitSliceExpr?(node: SliceExpr): void | false
  visitCoalesceExpr?(node: CoalesceExpr): void | false
  visitIdentExpr?(node: IdentExpr): void | false
  visitTypeExpr?(node: TypeExpr): void | false
  visitLiteralExpr?(node: LiteralExpr): void | false
  visitArrayExpr?(node: ArrayExpr): void | false
  visitRepeatExpr?(node: RepeatExpr): void | false
  visitIfExpr?(node: IfExpr): void | false
  visitTupleExpr?(node: TupleExpr): void | false
  visitGroupExpr?(node: GroupExpr): void | false
  visitSizeofExpr?(node: SizeofExpr): void | false

  // Bodies
  visitBlock?(node: Block): void | false
  visitArrowBody?(node: ArrowBody): void | false
}

/**
 * Walk the AST starting from a module, calling visitor methods for each node.
 * Traversal is depth-first, pre-order.
 */
export function walkModule(module: Module, visitor: ASTVisitor): void {
  if (visitor.visitModule?.(module) === false) return

  for (const decl of module.decls) {
    walkDeclaration(decl, visitor)
  }
}

function walkDeclaration(decl: Declaration, visitor: ASTVisitor): void {
  switch (decl.kind) {
    case 'ImportDecl':
      visitor.visitImportDecl?.(decl)
      break
    case 'ExportDecl':
      if (visitor.visitExportDecl?.(decl) !== false) {
        walkDeclaration(decl.item, visitor)
      }
      break
    case 'FuncDecl':
      if (visitor.visitFuncDecl?.(decl) !== false) {
        walkFuncBody(decl.body, visitor)
      }
      break
    case 'TypeFuncDecl':
      visitor.visitTypeFuncDecl?.(decl)
      break
    case 'TypeDecl':
      visitor.visitTypeDecl?.(decl)
      break
    case 'DataDecl':
      if (visitor.visitDataDecl?.(decl) !== false) {
        walkExpr(decl.value, visitor)
      }
      break
    case 'DefDecl':
      if (visitor.visitDefDecl?.(decl) !== false) {
        walkExpr(decl.value, visitor)
      }
      break
    case 'GlobalDecl':
      if (visitor.visitGlobalDecl?.(decl) !== false) {
        if (decl.value) walkExpr(decl.value, visitor)
      }
      break
    case 'MemoryDecl':
      visitor.visitMemoryDecl?.(decl)
      break
    case 'TestDecl':
      visitor.visitTestDecl?.(decl)
      break
  }
}

export function walkFuncBody(body: FuncBody, visitor: ASTVisitor): void {
  if (body.kind === 'Block') {
    if (visitor.visitBlock?.(body) !== false) {
      for (const stmt of body.stmts) {
        walkStatement(stmt, visitor)
      }
    }
  } else {
    if (visitor.visitArrowBody?.(body) !== false) {
      walkExpr(body.expr, visitor)
    }
  }
}

export function walkStatement(stmt: Statement, visitor: ASTVisitor): void {
  switch (stmt.kind) {
    // A nested function: its body is walked as part of the body around it.
    case 'FuncDecl':
      if (visitor.visitFuncDecl?.(stmt) !== false) {
        walkFuncBody(stmt.body, visitor)
      }
      break
    case 'TypeFuncDecl':
      visitor.visitTypeFuncDecl?.(stmt)
      break
    case 'LetStmt':
      if (visitor.visitLetStmt?.(stmt) !== false && stmt.value) {
        walkExpr(stmt.value, visitor)
      }
      break
    case 'PatternAssign':
      if (visitor.visitPatternAssign?.(stmt) !== false) {
        walkExpr(stmt.value, visitor)
      }
      break
    case 'WhileStmt':
      if (visitor.visitWhileStmt?.(stmt) !== false) {
        walkExpr(stmt.condition, visitor)
        walkFuncBody(stmt.body, visitor)
      }
      break
    case 'ForStmt':
      if (visitor.visitForStmt?.(stmt) !== false) {
        walkExpr(stmt.iterable, visitor)
        walkFuncBody(stmt.body, visitor)
      }
      break
    case 'LoopStmt':
      if (visitor.visitLoopStmt?.(stmt) !== false) {
        walkFuncBody(stmt.body, visitor)
      }
      break
    case 'DoStmt':
      if (visitor.visitDoStmt?.(stmt) !== false) {
        walkFuncBody(stmt.body, visitor)
      }
      break
    case 'ReturnStmt':
      if (visitor.visitReturnStmt?.(stmt) !== false) {
        if (stmt.value) walkExpr(stmt.value, visitor)
        if (stmt.when) walkExpr(stmt.when, visitor)
      }
      break
    case 'BreakStmt':
      if (visitor.visitBreakStmt?.(stmt) !== false) {
        if (stmt.when) walkExpr(stmt.when, visitor)
      }
      break
    case 'ContinueStmt':
      if (visitor.visitContinueStmt?.(stmt) !== false) {
        if (stmt.when) walkExpr(stmt.when, visitor)
      }
      break
    case 'AssertStmt':
      if (visitor.visitAssertStmt?.(stmt) !== false) {
        walkExpr(stmt.expr, visitor)
      }
      break
    case 'AssignmentStmt':
      if (visitor.visitAssignmentStmt?.(stmt) !== false) {
        walkExpr(stmt.value, visitor)
      }
      break
    case 'ExpressionStmt':
      if (visitor.visitExpressionStmt?.(stmt) !== false) {
        walkExpr(stmt.expr, visitor)
      }
      break
    case 'DeferStmt':
      if (visitor.visitDeferStmt?.(stmt) !== false) {
        walkExpr(stmt.expr, visitor)
      }
      break
  }
}

export function walkExpr(expr: Expr, visitor: ASTVisitor): void {
  switch (expr.kind) {
    case 'BinaryExpr':
      if (visitor.visitBinaryExpr?.(expr) !== false) {
        walkExpr(expr.left, visitor)
        walkExpr(expr.right, visitor)
      }
      break
    case 'UnaryExpr':
      if (visitor.visitUnaryExpr?.(expr) !== false) {
        walkExpr(expr.operand, visitor)
      }
      break
    case 'CastExpr':
      if (visitor.visitCastExpr?.(expr) !== false) {
        walkExpr(expr.expr, visitor)
      }
      break
    case 'AnnotationExpr':
      if (visitor.visitAnnotationExpr?.(expr) !== false) {
        walkExpr(expr.expr, visitor)
      }
      break
    case 'CallExpr':
      if (visitor.visitCallExpr?.(expr) !== false) {
        walkExpr(expr.callee, visitor)
        for (const arg of expr.args) {
          if (arg.value) walkExpr(arg.value, visitor)
        }
      }
      break
    case 'MemberExpr':
      if (visitor.visitMemberExpr?.(expr) !== false) {
        walkExpr(expr.object, visitor)
      }
      break
    case 'IndexExpr':
      if (visitor.visitIndexExpr?.(expr) !== false) {
        walkExpr(expr.object, visitor)
        walkExpr(expr.index, visitor)
      }
      break
    case 'SliceExpr':
      if (visitor.visitSliceExpr?.(expr) !== false) {
        walkExpr(expr.object, visitor)
        if (expr.start) walkExpr(expr.start, visitor)
        if (expr.end) walkExpr(expr.end, visitor)
      }
      break
    case 'CoalesceExpr':
      if (visitor.visitCoalesceExpr?.(expr) !== false) {
        walkExpr(expr.expr, visitor)
        walkExpr(expr.fallback, visitor)
      }
      break
    case 'IdentExpr':
      visitor.visitIdentExpr?.(expr)
      break
    case 'TypeExpr':
      visitor.visitTypeExpr?.(expr)
      // No children to walk - a type is not an expression
      break
    case 'LiteralExpr':
      visitor.visitLiteralExpr?.(expr)
      break
    case 'ArrayExpr':
      if (visitor.visitArrayExpr?.(expr) !== false) {
        for (const elem of expr.elements) {
          walkExpr(elem, visitor)
        }
      }
      break
    case 'RepeatExpr':
      if (visitor.visitRepeatExpr?.(expr) !== false) {
        walkExpr(expr.value, visitor)
        walkExpr(expr.count, visitor)
      }
      break
    case 'IfExpr':
      if (visitor.visitIfExpr?.(expr) !== false) {
        walkExpr(expr.condition, visitor)
        walkFuncBody(expr.thenBranch, visitor)
        for (const elif of expr.elifs) {
          walkExpr(elif.condition, visitor)
          walkFuncBody(elif.thenBranch, visitor)
        }
        if (expr.else_) walkFuncBody(expr.else_, visitor)
      }
      break
    case 'TupleExpr':
      if (visitor.visitTupleExpr?.(expr) !== false) {
        for (const elem of expr.elements) {
          if (elem.value) walkExpr(elem.value, visitor)
        }
      }
      break
    case 'GroupExpr':
      if (visitor.visitGroupExpr?.(expr) !== false) {
        walkExpr(expr.expr, visitor)
      }
      break
    case 'SizeofExpr':
      visitor.visitSizeofExpr?.(expr)
      // No children to walk - type is not an expression
      break
  }
}
