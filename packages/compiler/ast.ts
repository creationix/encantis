// AST types for Encantis language
// All nodes include span for sourcemap support

import type { ResolvedType } from './types'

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
  // def. Present only where there is one.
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
  item: ImportFunc | ImportTypeFunc | ImportGlobal
}

export interface ImportFunc extends BaseNode {
  kind: 'ImportFunc'
  ident: string | null
  signature: FuncSignature
}

// func Vec(comptime T: type) -> type: a generic type of another source
// module, imported as the function it is. Its body stays where it is declared.
export interface ImportTypeFunc extends BaseNode {
  kind: 'ImportTypeFunc'
  ident: string
  params: Field[]
}

export interface ImportGlobal extends BaseNode {
  kind: 'ImportGlobal'
  ident: string
  type: Type
}

// export "name" ...
export interface ExportDecl extends BaseNode {
  kind: 'ExportDecl'
  name: string
  item: FuncDecl | TypeFuncDecl | GlobalDecl | MemoryDecl
}

// func name(params) -> returns { body }
export interface FuncDecl extends BaseNode {
  kind: 'FuncDecl'
  inline: boolean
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
}

// Function signature with symmetric input/output design
// Input and output can both be any Type (including CompositeType for tuples)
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
}

// enum Name { Variant1, Variant2(payload), ... }
export interface EnumDecl extends BaseNode {
  kind: 'EnumDecl'
  ident: string
  // Where its name is written, after `enum`
  identSpan: Span
  variants: EnumVariant[]
}

export interface EnumVariant extends BaseNode {
  kind: 'EnumVariant'
  name: string
  fields: Field[] | null // null for unit variants
}

// def name = expr
// def name:Type = expr
export interface DefDecl extends BaseNode {
  kind: 'DefDecl'
  ident: string
  type?: Type  // Optional type annotation on LHS
  value: Expr
}

// data name = expr
// data name:Type = expr
export interface DataDecl extends BaseNode {
  kind: 'DataDecl'
  ident: string
  type?: Type  // Optional type annotation on LHS
  value: Expr
}

// global name: type = expr
export interface GlobalDecl extends BaseNode {
  kind: 'GlobalDecl'
  pattern: Pattern
  type: Type | null
  value: Expr | null
}

// memory min [max]
export interface MemoryDecl extends BaseNode {
  kind: 'MemoryDecl'
  min: number | null
  max: number | null
}

// test "name" { ... } or test { ... }
export interface TestDecl extends BaseNode {
  kind: 'TestDecl'
  name: string | null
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
  | SetStmt
  | WhileStmt
  | ForStmt
  | LoopStmt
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

// let pattern: type = expr
export interface LetStmt extends BaseNode {
  kind: 'LetStmt'
  pattern: Pattern
  type: Type | null
  value: Expr | null
}

// set pattern: type = expr
export interface SetStmt extends BaseNode {
  kind: 'SetStmt'
  pattern: Pattern
  type: Type | null
  value: Expr
}

// while expr { ... }
export interface WhileStmt extends BaseNode {
  kind: 'WhileStmt'
  condition: Expr
  body: FuncBody
}

// for binding in expr { ... }
export interface ForStmt extends BaseNode {
  kind: 'ForStmt'
  binding: ForBinding
  iterable: Expr
  body: FuncBody
}

export interface ForBinding extends BaseNode {
  kind: 'ForBinding'
  value: string
  index: string | null
}

// loop { ... }
export interface LoopStmt extends BaseNode {
  kind: 'LoopStmt'
  body: FuncBody
}

// return [expr] [when expr]
export interface ReturnStmt extends BaseNode {
  kind: 'ReturnStmt'
  value: Expr | null
  when: Expr | null
}

// break [when expr]
export interface BreakStmt extends BaseNode {
  kind: 'BreakStmt'
  when: Expr | null
}

// defer expr: runs when the enclosing block exits
export interface DeferStmt extends BaseNode {
  kind: 'DeferStmt'
  expr: Expr
}

// continue [when expr]
export interface ContinueStmt extends BaseNode {
  kind: 'ContinueStmt'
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
  | '+|='
  | '-|='
  | '*|='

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
  | MatchExpr
  | TupleExpr
  | GroupExpr
  | SizeofExpr
  | SizeofDataExpr
  | ComptimeExpr

// comptime expr: evaluated when the program is compiled. For now only the
// condition of an if or an elif, which is then decided when the module or
// the instance is checked (see MatchExpr.comptimeIf); refused anywhere else.
export interface ComptimeExpr extends BaseNode {
  kind: 'ComptimeExpr'
  expr: Expr
}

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
  | '+|'
  | '-|'
  | '*'
  | '/'
  | '%'
  | '*|'

// op expr
export interface UnaryExpr extends BaseNode {
  kind: 'UnaryExpr'
  op: UnaryOp
  operand: Expr
}

export type UnaryOp = '-' | '~' | '!' | '&'

// expr as type (runtime cast)
export interface CastExpr extends BaseNode {
  kind: 'CastExpr'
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
  mut?: boolean  // mutable data, skip deduplication in data section
  dataId?: number  // ID for data section lookup (survives def substitution cloning)
}

export type LiteralValue =
  | { kind: 'int'; value: bigint; radix: 10 | 16 | 2 | 8 | 12 }
  // f32: the f32 nearest the decimals written, where it is not the f32
  // nearest `value` (a decimal just past halfway between two f32s)
  | { kind: 'float'; value: number; f32?: number }
  | { kind: 'string'; bytes: Uint8Array }
  | { kind: 'bool'; value: boolean }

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
  // Written as a template literal (`a${x}b`): its fragments and values.
  template?: true
  mut?: boolean  // mutable data, skip deduplication in data section
  dataId?: number  // ID for data section lookup (survives def substitution cloning)
}

// [expr; count] - repeat value count times
export interface RepeatExpr extends BaseNode {
  kind: 'RepeatExpr'
  value: Expr
  count: Expr
  mut?: boolean  // mutable data, skip deduplication in data section
  dataId?: number  // ID for data section lookup (survives def substitution cloning)
}

// if expr { ... } elif ... else ...
// if let pattern = expr { ... } elif let ... else ...
export interface IfExpr extends BaseNode {
  kind: 'IfExpr'
  pattern: MatchPattern | null // non-null for if-let
  condition: Expr
  thenBranch: FuncBody
  elifs: ElifBranch[]
  else_: FuncBody | null
}

export interface ElifBranch extends BaseNode {
  kind: 'ElifBranch'
  pattern: MatchPattern | null // non-null for elif-let
  condition: Expr
  thenBranch: FuncBody
}

// match expr { patterns => ... }
export interface MatchExpr extends BaseNode {
  kind: 'MatchExpr'
  subject: Expr
  arms: MatchArm[]
  // An if with comptime conditions, decided: `match 0 { _ => branch }`,
  // with the branch it chose as the one arm, which every pass already knows
  // is the one taken. `taken` is that branch: 0 the if's, then each elif's,
  // then the else; -1 none, whose arm is an empty block.
  comptimeIf?: { taken: number }
}

export interface MatchArm extends BaseNode {
  kind: 'MatchArm'
  patterns: MatchPattern[]
  body: FuncBody | Expr
}

// `span` of a constructor or variant pattern is where its name is written
export type MatchPattern =
  | { kind: 'constructor'; type: string; elements: MatchPatternElement[]; span: Span }
  | { kind: 'tuple'; elements: MatchPatternElement[]; quoted?: true }
  | { kind: 'variant'; type: string; span: Span }
  // `span` is where the name stands: an if let defines it there
  | { kind: 'binding'; name: string; span: Span }
  | { kind: 'literal'; value: LiteralValue }
  | { kind: 'wildcard' }

// `span` of a part by name is where the field's name is written
export type MatchPatternElement =
  | { kind: 'named'; field: string; pattern: MatchPattern; span: Span }
  | { kind: 'namedShort'; field: string; span: Span }
  | { kind: 'positional'; pattern: MatchPattern }

// The name a part of a variant pattern binds and where it is bound, the
// offset its binding's type is recorded at: a shorthand `r:` binds its
// field's name where it is written, `r: x` and `x` bind `x`. Null for a part
// that binds nothing (`_`).
export function partBinding(part: MatchPatternElement): { name: string; at: number } | null {
  if (part.kind === 'namedShort') return { name: part.field, at: part.span.start }
  return part.pattern.kind === 'binding' ? { name: part.pattern.name, at: part.pattern.span.start } : null
}

// (expr, expr) or (name: expr, name: expr)
export interface TupleExpr extends BaseNode {
  kind: 'TupleExpr'
  elements: Arg[]
  // Written in single quotes ('ok'): a tuple of codepoints, never a string.
  quoted?: true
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

// sizeof(data) — total data section size in bytes
export interface SizeofDataExpr extends BaseNode {
  kind: 'SizeofDataExpr'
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
  | ComptimeIntType
  | ComptimeFloatType
  | TypeRef
  | TypeApply
  | TypeType
  | BoundType
  | FuncType
  | HostType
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
  max?: number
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
// ! = null-terminated, ? = LEB128 length prefix
export type IndexSpecifier =
  | { kind: 'null' }   // null-terminated (!)
  | { kind: 'prefix' } // LEB128 length prefix (?)

// Bracket types: []T, [*]T, [5]T, [12,16]T, [!]T, [*5!]T, etc.
export interface IndexedType extends BaseNode {
  kind: 'IndexedType'
  element: Type
  // Size can be:
  // - number: single dimension [5]T
  // - number[]: multi-dimensional packed [12,16]T
  // - 'inferred': inferred from literal [_]T
  // - 'comptime': comptime list [T]
  // - 'expr': a length written as a constant expression, [n]T, [k * 2]T, in
  //   `length`, for the checker to compute
  // - null: unknown/slice []T
  size: number | number[] | 'inferred' | 'comptime' | 'expr' | null
  length?: Expr
  specifiers: IndexSpecifier[] // framing: ! and ? markers
  manyPointer?: boolean // true for [*]T (thin pointer), false/undefined for []T (fat slice)
  mutable?: boolean // true for []mut T, [*]mut T
  optional?: boolean // true for ?[]T, ?[*]T
}

// () or (type, type) or (name: type, name: type). One type without a name in
// parentheses, (u32), is that type: see ungroupedType.
export interface CompositeType extends BaseNode {
  kind: 'CompositeType'
  fields: Field[]
}

// A type in parentheses is the type inside, however many there are: (u32) is
// u32, as (x) is x among expressions. A named field, (v: f64), makes a struct.
// Only the parentheses after `->` and around parameters are a list as well,
// and those are read as one before the types in them are.
export function ungroupedType(type: Type): Type {
  while (type.kind === 'CompositeType' && type.fields.length === 1 && !type.fields[0].ident && !type.fields[0].comptime) {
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

// The keyword `type`, as the type of a comptime parameter
export interface TypeType extends BaseNode {
  kind: 'TypeType'
}

// `host`, the right side of `type Canvas = host`: a reference to a value of
// the host's, opaque to the module (a wasm externref). Each declaration is a
// type of its own.
export interface HostType extends BaseNode {
  kind: 'HostType'
}

// `?Canvas`: the host type a name stands for, as one that may be null (none,
// written 0). A plain host type is never null. Its own node, so that a type
// parameter put in for the name (?T) is still made optional.
export interface OptionalType extends BaseNode {
  kind: 'OptionalType'
  type: Type
}

// A type the compiler has already evaluated. Never parsed: instantiating a
// generic puts one wherever a type parameter was named.
export interface BoundType extends BaseNode {
  kind: 'BoundType'
  name: string // the type parameter it replaced
  type: ResolvedType
}

// Comptime integer: int(value)
export interface ComptimeIntType extends BaseNode {
  kind: 'ComptimeIntType'
  value: bigint
}

// Comptime float: float(value)
export interface ComptimeFloatType extends BaseNode {
  kind: 'ComptimeFloatType'
  value: number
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
  visitSetStmt?(node: SetStmt): void | false
  visitWhileStmt?(node: WhileStmt): void | false
  visitForStmt?(node: ForStmt): void | false
  visitLoopStmt?(node: LoopStmt): void | false
  visitReturnStmt?(node: ReturnStmt): void | false
  visitBreakStmt?(node: BreakStmt): void | false
  visitContinueStmt?(node: ContinueStmt): void | false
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
  visitMatchExpr?(node: MatchExpr): void | false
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
      if (visitor.visitLetStmt?.(stmt) !== false) {
        if (stmt.value) walkExpr(stmt.value, visitor)
      }
      break
    case 'SetStmt':
      if (visitor.visitSetStmt?.(stmt) !== false) {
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

function walkExpr(expr: Expr, visitor: ASTVisitor): void {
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
    case 'MatchExpr':
      if (visitor.visitMatchExpr?.(expr) !== false) {
        walkExpr(expr.subject, visitor)
        for (const arm of expr.arms) {
          if (arm.body.kind === 'Block' || arm.body.kind === 'ArrowBody') {
            walkFuncBody(arm.body, visitor)
          } else {
            walkExpr(arm.body, visitor)
          }
        }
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
    case 'ComptimeExpr':
      walkExpr(expr.expr, visitor)
      break
    case 'SizeofExpr':
      visitor.visitSizeofExpr?.(expr)
      // No children to walk - type is not an expression
      break
  }
}
