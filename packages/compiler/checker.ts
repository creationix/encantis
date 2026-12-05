// Type checker for Encantis
// Produces a TypeCheckResult with concrete types attached to all AST nodes

import type * as AST from './ast'
import { argValue, negatedLiteral, ungroupedType, walkFuncBody, walkStatement } from './ast'
import { aliasesOf, isSourceImport, resolveModulePath } from './loader'
import { posix } from 'path'
import { f32Of } from './utils'
import {
  flatSuffixes,
  funcIn,
  type ResolvedType,
  type ForwardRefRT,
  type ResolvedField,
  type FieldPlace,
  type ArrayRT,
  type ComptimeArrayRT,
  type ComptimeIntRT,
  type ArraySize,
  type PointerRT,
  type SliceRT,
  type PrimitiveRT,
  type TupleRT,
  type FuncRT,
  type HostRT,
  primitive,
  pointer,
  slice,
  array,
  comptimeArray,
  comptimeArrayLiteral,
  ptrArray,
  manyPointer,
  tuple,
  func,
  field,
  VOID,
  comptimeInt,
  comptimeFloat,
  comptimeList,
  named,
  forwardRef,
  typeToString,
  typeEquals,
  canonicalKey,
  arrayLength,
  typeParts,
  MAX_TYPE_PARTS,
  typeRegisters,
  hostRegisters,
  enumIn,
  heldIn,
  variantToString,
  type EnumRT,
  type EnumVariantRT,
  shownApart,
  MAX_PARAM_REGISTERS,
  MAX_RESULT_REGISTERS,
  MAX_FUNCTION_REGISTERS,
  MAX_MODULE_GLOBALS,
  MAX_MODULE_IMPORTS,
  MAX_MODULE_EXPORTS,
  watSafe,
  comptimeIntFits,
  constantValue,
  stepOutside,
  typeAssignable,
  unwrap,
  unwrapToCut,
  pointeeArray,
  isFloat,
  isInteger,
  isRowArray,
  isSigned,
  isNumeric,
  isComptime,
  intBitWidth,
  isBool,
  byteSize,
  hostIn,
  plainHostIn,
  hostRef,
  isFixedSizes,
  isValueArray,
  tableRow,
  framedArray,
  totalElements,
  optionalOf,
  isOptional,
  unwrapOptional,
  PRIMITIVE_NAMES,
  writtenAs,
  integerBounds,
  type PrimitiveName,
} from './types'

// === Symbol Table ===

// Compile-time constant value: what a def is bound to, and what a comptime
// parameter is given
export type ComptimeValue =
  | { kind: 'int'; value: bigint }
  // f32: a literal's own f32, where it is not the f32 nearest `value`
  // (AST.LiteralValue)
  | { kind: 'float'; value: number; f32?: number }
  | { kind: 'bool'; value: boolean }
  | { kind: 'data_ptr'; id: number }  // pointer to data section literal (id is AST offset for literalRefs lookup)
  | { kind: 'type'; type: ResolvedType }  // the argument of `comptime T: type`
  // The argument of a comptime function parameter: a function of the module,
  // by the name it is called by
  | { kind: 'func'; name: string; type: ResolvedType & { kind: 'func' }; sets?: CaptureSets; shown?: string }

export type Symbol =
  | { kind: 'type'; type: ResolvedType; unique: boolean }
  // `alias`: a comptime function parameter inside an instance, which stands
  // for the function of that name, and `shown`, how its label shows that
  // function (ComptimeValue). `host`: imported from the host, whose
  // results come in from outside the module.
  // `nested`: a function declared in a body (reference 3.4). `sets`: what a
  // call of it captures and writes, for a nested function and for a
  // comptime function parameter given a function that captures (N13, N30).
  | { kind: 'func'; type: ResolvedType & { kind: 'func' }; alias?: string; host?: true; nested?: NestedFunc; sets?: CaptureSets; shown?: string }
  // `fromHost`: imported from the host, which gives its value once: an
  // immutable wasm global, read-only here
  | { kind: 'global'; type: ResolvedType; fromHost?: true }
  // `valueParam`: a comptime value parameter's name inside an instance (see
  // bindComptimeValues)
  | { kind: 'def'; type: ResolvedType; value: ComptimeValue; valueParam?: true }
  // `binding`: a variable a `for`, an `if let` or a match arm binds, which
  // its body alone sees; a `let` has none
  | { kind: 'local'; type: ResolvedType; binding?: BindingKind }
  | { kind: 'param'; type: ResolvedType }
  | { kind: 'return'; type: ResolvedType }
  // A variant of an enum: `type` is the enum, under its name; `index` its
  // tag, its place in the declaration
  | { kind: 'variant'; type: ResolvedType; index: number }
  // A function with comptime parameters. It has no type of its own: each
  // distinct set of comptime arguments is an instance, which is an ordinary
  // function. `valid` is false when its declaration already has an error, so
  // that calls don't add theirs.
  // `signatureOnly`: imported from a source module while this one is
  // checked on its own, so all there is of it is the signature the import
  // writes. Its calls are checked against that, and its instances have no
  // body here.
  | { kind: 'generic'; decl: AST.FuncDecl; owner: CheckContext; instances: Map<string, Instance>; valid: boolean; signatureOnly?: true }
  // A generic type: a function from types to a type. Applying it resolves its
  // body with the parameters replaced, in the module that declares it, once
  // for each way its arguments were written (`cache`). The result is the body
  // itself under the name it was applied by, as any type alias is.
  | {
      kind: 'typefunc'
      decl: AST.TypeFuncDecl
      owner: CheckContext
      cache: Map<string, ResolvedType>
      valid: boolean
      // The applications being resolved, by the key of the cache: one that
      // comes round again while its body is resolved is that type, referred
      // to by itself.
      applying?: Map<string, ForwardRefRT[]>
      // Its body's names are checked, at its first application (checkNamesOf)
      named?: true
    }

// One generic function with its comptime arguments fixed: a copy of the
// declaration with the parameters substituted, collected, checked and compiled
// as an ordinary function of the module that declares the generic.
export interface Instance {
  name: string          // symbol-table key and wasm name: max<u32>
  label: string         // for messages: max(T = u32)
  of: AST.FuncDecl      // the generic's declaration
  decl: AST.FuncDecl    // the substituted copy, its spans shifted by index * INSTANCE_STRIDE
  index: number         // from 1, in the order the module's instances were asked for
  first: boolean        // the generic's first instance: the one the editor's tables are filled from
  args: ComptimeValue[] // in comptime-parameter order
  requestedAt: number   // the call that first asked for it; inside an instance, at that one's offsets
  requestedIn: CheckContext // the module of that call, which another module's code can be
  depth: number         // instantiation nesting, to stop a generic that never stops instantiating
  chain: InstanceChain
  owner: CheckContext   // the module that declares the generic
  // The module whose ordinary code started the chain of instantiations that
  // made this instance. A call in the body that the generic's own module has
  // no function for is looked up there (see callAtSite); one that was makes
  // the instance depend on the site (`usedSite`), and so does a call of an
  // instance that does (`requests`: the instances the body calls).
  // `lookedUp` holds what each name looked up at the site found there, as
  // the body calls them. Another module asking for the same arguments gets
  // the instance where its own functions of those names are the same ones,
  // and an instance of its own where they are not (see sharedWith).
  site: CheckContext
  usedSite: boolean
  lookedUp: Map<string, string[]>
  requests: Instance[]
  // The variables the functions given for its comptime function parameters
  // capture, which it takes as parameters after its own, and those of them
  // they write, which it gives back after its own results (N30)
  hidden: CaptureSets
  // Who asked for it outside an instance's body: code of a module that is
  // no test's (`module`), or the tests of these modules, by path. A build
  // leaves out an instance that only tests it does not build asked for,
  // with the instances that one asks for (see untestedInstances). `program`:
  // the code of a module the build without tests has, which is not one that
  // only tests import (see modulesWithoutTests), asked for it.
  askedBy: { module: boolean; program: boolean; tests: Set<string> }
  // Those modules, whose code asked for it (askedBy.program)
  askers: Set<CheckContext>
  // The first of them, or of those whose code asked for an instance that
  // asks for this one, in the order the build without tests checks them:
  // where an instance that depends on its site is laid out (placeShared)
  placedAt?: CheckContext
  // A look at a generic nothing instantiates (probeGenerics): in no list,
  // asking for no instance, its errors taken back
  probe?: true
}

// Everything one call in ordinary code brought into being: the instance it
// asked for, the instances that one's body asks for, and so on. A generic that
// never stops instantiating itself is stopped by what its chain has used.
interface InstanceChain {
  size: number      // instances asked for so far
  keySize: number   // size of the type arguments the chain started with
  stopped: boolean  // already reported as never ending
}

// The copy of a declaration that instance i (from 1) of a module is made from
// lives at source offsets i * INSTANCE_STRIDE + original. What is keyed by
// node (the types of expressions, their conversions, lowered calls) is per
// instance because the copy's nodes are its own. What is keyed by offset (the
// types of bindings, literal ids, the marks on builtin calls) is per instance
// because its offsets are; an offset at or above the stride is mapped back
// before it is reported.
export const INSTANCE_STRIDE = 2 ** 28
const MAX_INSTANCES = 2 ** 24
// What one chain of instantiations may use before it is taken to be endless.
// Depth stops a generic that asks for one new instance per instance. One that
// asks for two would reach depth 64 after 2^64 instances, so their number is
// bounded too; and one that doubles its type argument would run out of memory
// writing the type down long before either, so a type argument may only be so
// much larger than what the chain started with. A call in ordinary code is
// held to none of this: its type argument is as large as the program made it.
const MAX_INSTANCE_DEPTH = 64
const MAX_CHAIN_INSTANCES = 1000
const MAX_CHAIN_KEY = 4096
const MAX_CHAIN_KEY_GROWTH = 16
// A longer key is cut and closed with a hash where it names the instance.
const MAX_NAME_KEY = 120
// How far out an error in an instance names the calls it was required from
const MAX_NOTES = 4
// A generic type that applies itself is refused where it is declared, so what
// comes this deep is honest nesting: a chain of generic types each holding
// the next. The limit is far above any written by hand and well short of
// what the stack takes.
const MAX_APPLY_DEPTH = 1000

// The type of an expression whose error is already reported. Compared by
// identity, so that what the expression is used for stays silent about it.
const RECOVERY: ResolvedType = primitive('i32')

// Checks the tests turn on. appendOnly: a look at a generic nothing
// instantiates (onlyNames) adds to the checker's tables and changes nothing
// they held, so taking back what it added takes back all it did. taken:
// the entries such looks have taken back, counted for a test that they
// grow with the look and not with the module.
export const lookChecks = { appendOnly: false, taken: 0 }

// What the looks being made have marked as said, as a way to take each mark
// back (see unsaid): null outside a look.
let lookMarks: (() => void)[] | null = null
function marked(undo: () => void): void {
  lookMarks?.push(undo)
}

// What a look at a generic nothing instantiates (onlyNames) made in any
// module's context that a look at real types would keep: an application of
// a generic type, made of its stand-ins. Null outside such a look.
let probeMarks: (() => void)[] | null = null
function probeMade(undo: () => void): void {
  probeMarks?.push(undo)
}

// Whether the binding of a pattern declared at `offset` (a match arm's, an if
// let's) is a refused value: a name of a refused pattern. The editor shows it
// with no type, where it is bound and where it is used.
export const refusedBindingAt = (check: TypeCheckResult, offset: number): boolean => check.types.get(typeKey(offset, 'Binding')) === RECOVERY

// The variant a variant pattern written at `offset` names where it is no
// variant of the module's (of an enum another module declares, which a
// function of it returns, or of one whose variant's name the module gave to
// an enum declared first): the enum it takes apart and the variant's place
// in it. The module has no declaration of it to go to.
export function foreignVariantAt(check: TypeCheckResult, offset: number): { enumType: ResolvedType; variant: EnumVariantRT; index: number } | null {
  // In a generic's body the pattern is checked in each instance, at its
  // offset there: the first instance's answers (each takes the same enum
  // apart, the one a function of the other module returns).
  let at = offset
  let enumType = check.patternEnums.get(offset)
  if (!enumType && offset < INSTANCE_STRIDE) {
    for (const [k, t] of check.patternEnums) {
      if (k % INSTANCE_STRIDE === offset && (!enumType || k < at)) {
        at = k
        enumType = t
      }
    }
  }
  const e = enumType && unwrap(enumType)
  if (!enumType || e?.kind !== 'enum' || check.symbolRefs.has(offset) || check.symbolRefs.has(at)) return null
  const pattern = [...check.patternVariants].find(([p]) => (p.kind === 'variant' || p.kind === 'constructor') && p.span.start === at)
  if (!pattern) return null
  return { enumType, variant: e.variants[pattern[1]], index: pattern[1] }
}

// Whether a type is a refused value's (a name of a refused pattern, a
// variable given a refused operator's result, a type that did not resolve):
// the editor has no type to show for it.
export const isRefusedType = (type: ResolvedType | undefined): boolean => type === RECOVERY

export interface Scope {
  parent: Scope | null
  symbols: Map<string, Symbol>
  // The variables of a `for`, seen in its body only, or the nested
  // functions of a block. A `let` is declared in the block's scope around
  // it, and seen to the end of that block (see letScope, inBlock).
  bindings?: true
  // The scope of a test nested in a group: the group's variables, which its
  // statements never give a value (12.3), are left out of it (N36). `group`:
  // the group as messages name it (see groupShown)
  cut?: { group: string; names: Set<string> }
  // The variables of the blocks in it that have ended, at their names
  // (see unknownIdentifier): held by the scope of a function or a test
  ended?: Map<string, number>
  // The scope of a block (inBlock)
  block?: true
  // The scope this one's blocks hand their ended variables to, found once
  // (see keeperOf)
  keeper?: Scope
  // The scope of a function's or a test's parameters, where the blocks of
  // its body hand their ended variables
  func?: true
}

// === Nested functions (reference 3.4) ===

// A variable of a function as a nested function captures it, by an id of
// its own in the program: a variable of an instance and one of the function
// that gave it a nested function are two, whatever their names.
export interface CapturedVar {
  id: number
  name: string
  type: ResolvedType
}

// What a call of a function captures and writes (N13), in the order its
// wasm function takes them: its parameters after its own, its results after
// its own
export interface CaptureSets {
  captures: CapturedVar[]
  writes: CapturedVar[]
}

// A function declared in a body
export interface NestedFunc extends CaptureSets {
  decl: AST.FuncDecl
  name: string
  // Its name in the module's output, the path of the functions around it
  // (count_over.note, over<u32>.big, __test1.see for a test, see testIds)
  path: string
  // As messages and the editor name it (by_distance.closer, test "t".see)
  shown: string
  type: FuncRT
  // Captures that reach it through a comptime function parameter of the
  // instance it is in: they have no name in its body (N30)
  hidden: Set<number>
  // The function or test whose body declares it
  parent: AST.FuncDecl | AST.TestDecl
  // The first nested function of its block, where they are all declared
  // and from which they are seen (N5): it uses the variables seen there.
  // Itself at the top of a test (N36).
  first: AST.FuncDecl
  // Where its name is written
  nameAt: number
  sym: Symbol & { kind: 'func' }
  // Refused the name of a variable, a global, a def or a data block seen
  // there (N7): the name stays theirs, so their uses say nothing more
  unbound?: true
}

// What a nested function's body uses by itself, before the functions it
// calls are known in full (see Checker.captureUses): the variables it names
// (with the offsets of the names) and assigns, and the capture sets of the
// functions it calls or gives
interface CaptureUses {
  used: Map<number, CapturedVar>
  named: Map<number, number[]>
  written: Set<number>
  called: CaptureSets[]
}

// A call of a nested function, or of an instance that threads captures:
// the name it calls, and the variables it passes after its arguments and
// assigns back from its results (N23)
export interface NestedCall extends CaptureSets {
  callee: string
  // The callee's own results, which the call's value is
  returns: ResolvedType[]
}

// A function being checked: a function of the module, an instance, a test's
// function, a function of a test, or a nested function
interface FuncFrame {
  kind: 'func' | 'test' | 'nested'
  // As messages name it: 'f' or test "name"
  shown: string
  // Its name in the output (see NestedFunc.path), and its path as shown
  path: string
  shownPath: string
  depth: number
  parent: FuncFrame | null
  owner: AST.FuncDecl | AST.TestDecl
  signature: AST.FuncSignature | null
  body: AST.FuncBody | readonly AST.TestItem[]
  nested: NestedFunc | null
  instance: Instance | null
  // In a test, at any depth: its messages say "inside a test"
  inTest: boolean
  // The names it declares itself, wherever in it (see ownNamesOf)
  ownNames?: Map<string, OwnName[]>
}

// A name a function declares: where, and for a nested function the
// declaration and the block it is seen in
interface OwnName {
  at: number
  func: AST.FuncDecl | null
  block: AST.Span
  // For a nested function, where it is seen from: the first nested
  // function of its block (N5)
  from: number
}

interface VarInfo {
  v: CapturedVar
  frame: FuncFrame
  at: number
}

// A variable's range where a comparison narrows it (Ranged Integers): read
// before `cut`, its first assignment after the comparison, in the function
// and deferred expression the comparison is in
interface Narrowed {
  sym: Symbol
  type: ResolvedType
  cut: number
  frame: FuncFrame | null
  deferDepth: number
}

// Ids of captured variables, unique in a process: modules are checked
// apart, and an instance's hidden captures can be another module's
let nextVarId = 1

// What declared a variable that a body alone sees (see bindName).
export type BindingKind = 'loop' | 'if let' | 'match'

// What makes a declaration the checker can meet more than once: a pattern of
// a let, a named element of one, the variables of a for, an if let or elif
// let, a match arm (see CheckContext.declared), and
// a match on an enum, whose coverage is said once.
type Declaration = AST.Pattern | AST.PatternElement | AST.ForBinding | AST.IfExpr | AST.ElifBranch | AST.MatchArm | AST.MatchExpr

// === Type Key Helper ===

/**
 * The key of a binding or declaration (a pattern, a field, a loop variable)
 * in the types Map: "offset:kind". Each of those has a source offset of its
 * own. Expressions don't (`a < b / c` and its `b / c` end together, `x as T`
 * starts where `x` does, and a def's value is pasted at each use with its
 * offsets unchanged), so their types are keyed by node, in exprTypes.
 */
export function typeKey(offset: number, kind: string): string {
  return `${offset}:${kind}`
}

// === Type Check Result ===

export interface TypeError {
  offset: number
  message: string
  // For an error inside an instance of a generic: the call that first asked
  // for the instance, then the call that asked for the instance that call is
  // in, and so on outwards. A call in another module of the program has that
  // module's path; the others are in the module that has the error.
  notes?: { offset: number; message: string; path?: string }[]
}

// Pending literal for data section serialization (handled by codegen, not checker)
// Serialization type is in the types map at typeKey(id, 'DataTarget')
export interface PendingLiteral {
  id: number          // AST offset (also the key for DataTarget type lookup)
  expr: AST.Expr      // The literal expression (check expr.mut for mutable flag)
}

export interface TypeCheckResult {
  // Whether the module, checked on its own, imports a generic type from
  // another source module: its errors are not known (and not listed) until
  // the program is checked, and it cannot be compiled alone.
  partial: boolean
  // Types of bindings and declarations: "offset:kind" → resolved type
  types: Map<string, ResolvedType>
  // The type of every expression, by AST node
  exprTypes: Map<AST.Expr, ResolvedType>
  // Implicit widenings: an expression whose value is used as this wider type
  // (an i32 operand of an i64 addition, an f32 argument for an f64 parameter).
  // Its entry in exprTypes stays the type it's computed in.
  coercions: Map<AST.Expr, ResolvedType>
  // The value of each constant in a global's initializer: the whole of it, or
  // one for each part of a tuple, struct or array of constants.
  constants: Map<AST.Expr, ComptimeValue>
  // Symbol table (module scope)
  symbols: Map<string, Symbol>
  // Type errors
  errors: TypeError[]
  // Warnings (non-blocking)
  warnings: TypeError[]
  // Reference tracking: definition offset → array of reference offsets
  references: Map<number, number[]>
  // Reverse lookup: usage offset → definition offset
  symbolRefs: Map<number, number>
  // Symbol name → definition offset
  symbolDefOffsets: Map<string, number>
  // Where the module's source names a field of a struct, by offset: the
  // field, by where its name is written in its struct (a type, a function's
  // results, a literal that makes its own struct), `file` null where that is
  // this module. A field declared there names itself. `p.x`, `x:` in a
  // pattern, a constructor and a literal given for a struct are uses; a use in
  // a generic's body names the field of each instance, which may be more than
  // one. A match pattern is not counted: it compares no field yet.
  fieldNames: Map<number, { file: string | null; offset: number }[]>
  // Literals that need data section serialization (for codegen)
  literals: PendingLiteral[]
  // The instances of this module's generic functions, in the order they were
  // first asked for: the generic, its copy (at offsets shifted by
  // index * INSTANCE_STRIDE), the name the instance is known by in `symbols`
  // and in WAT (index_of<u32>), how messages name it (index_of(T = u32)), and
  // its comptime arguments in the order of the comptime parameters
  instances: InstanceInfo[]
  // The applications of each of this module's generic types, in the order
  // they were first resolved: as written once its arguments are resolved
  // (Pair(u32)), those arguments, and the type it is
  applications: Map<AST.TypeFuncDecl, Application[]>
  // What to compile in place of a call as written: for a call of a generic,
  // the plain call of its instance; for a call of a comptime function
  // parameter, the call of the function it stands for; for a type that is
  // called (Vec(u32)(p, 0, cap), T(a, b)), the struct of its arguments; for a
  // method call x.f(a), the call f(x, a); for a call of a function that
  // shares its name, the call of the one that was meant
  calls: Map<AST.CallExpr, AST.CallExpr | AST.TupleExpr>
  // Which element of a tuple gives each field of the struct it becomes, in
  // the order of the fields, where that is not the element at the field's
  // place: for a tuple literal with names among its elements, and for the
  // tuple a constructor is compiled as. Its elements are computed in the
  // order they are written, and each value goes to its field.
  fieldOrder: Map<AST.TupleExpr, number[]>
  // The name a function is known by, in `symbols` and in the output, where
  // that is not the name it was declared with: one that shares its name with
  // a function declared before it has a name of its own (hash:''u8).
  funcNames: Map<AST.FuncDecl | AST.ImportFunc, string>
  // Index expressions whose index isn't known to be in range, on a slice or
  // a pointer to an array of pointers or slices: their value is an optional,
  // and codegen checks the index, giving none (0) when it is out of range.
  unproven: Set<AST.IndexExpr>
  // Places in memory that stand for their address, not their value: a fixed
  // array that lies in memory (a field of a struct a pointer points to, an
  // element of an array there) indexed by a run-time index, ranged, looped
  // over or given to &, and any other value there given to &. Its type in
  // exprTypes is the pointer to it (see CheckContext.placeAddress).
  addressed: Set<AST.Expr>
  // A `mut` literal laid out where a pointer is wanted (`mut 5` for a
  // *mut u32, `mut (1, 2)` for a *mut Point): its value, of the type in
  // exprTypes, is stored in a writable cell of its own, and the literal
  // stands for that cell's address, the pointer here (reference 1.5).
  cells: Map<AST.Expr, PointerRT>
  // Ranges assigned one value that every element of them gets (a fill,
  // `p[a..b] = v`), as opposed to the elements of an array to copy in.
  fills: Set<AST.SliceExpr>
  // The variant each value of an enum written as a variant is, by its tag:
  // a unit variant's name (Red) and a variant's constructor (Rgb(1, 2, 3)).
  // Its type in exprTypes is the enum.
  variants: Map<AST.Expr, number>
  // The payload of each variant constructor: the tuple of its arguments,
  // whose type in exprTypes is the struct of the variant's fields, and whose
  // field order (fieldOrder) is that of a constructor of that struct.
  payloads: Map<AST.CallExpr, AST.TupleExpr>
  // The variant each accepted variant pattern of a match, an if let or an
  // elif let names, by its tag in the enum of the value it takes apart
  patternVariants: Map<AST.MatchPattern, number>
  // The enum each accepted variant pattern takes apart, by where the
  // pattern's name is written: the editor's answer there where the enum is
  // not the module's own (another module's, which a function of it returns)
  patternEnums: Map<number, ResolvedType>
  // The declarations of capitalised names declared second to one of their
  // name (a type, an enum, a variant, a generic type): left out, as 2.9 says,
  // so the editor answers for none of their names
  leftOut: WeakSet<object>
  // Functions of other source modules that this module's code calls by a
  // name of its own (see CheckContext.externs): by that name, the path of
  // the module that has the function and the name it is known by there.
  externs: Map<string, Extern>
  // The functions of this module that instances of other modules' generics
  // call by their name, with each such call (see callAtSite)
  calledFromInstances: Map<string, InstanceCall[]>
  // The module's name where the names of several modules meet: its file's
  // name, numbered from the second file of the program with that name
  // (lib, lib~2). Codegen prefixes the module's functions with it.
  tag: string
  // The functions declared in bodies, by declaration, and each function's
  // or test's own, in the order they are declared (reference 3.4)
  nested: Map<AST.FuncDecl, NestedFunc>
  nestedOf: Map<AST.FuncDecl | AST.TestDecl, AST.FuncDecl[]>
  // The function or test that declares each variable, by where the
  // variable is declared, as messages name it (by_distance, test "t".helper):
  // what hover says a nested function captures it from. Code outside a
  // generic's body only.
  varFrames: Map<number, string>
  // The calls of nested functions, and of instances that take captured
  // variables, by the call that is compiled (see NestedCall)
  nestedCalls: Map<AST.CallExpr, NestedCall>
  // The captured variables an instance takes and gives back, by its name
  instanceHidden: Map<string, CaptureSets>
  // What each function the module or a test declares or imports is, by its
  // declaration: by name, a test's function of a module function's name, or
  // of another test's, would be the last one declared (#74), and the output
  // would give each of them that one's signature
  funcSyms: Map<AST.FuncDecl | AST.ImportFunc, Symbol>
  // A test's function or import refused its name (an import's, a generic's,
  // a global's, a name several functions of the module share): the type it
  // has of its own all the same, which the editor shows at it. It is no
  // name, so it is not in funcSyms.
  refusedOwn: Map<AST.FuncDecl | AST.ImportFunc, Symbol>
  // How the program names each of its modules, by path: by its file's name,
  // or its path where two files share a name (see typecheckProgram)
  fileNames?: ReadonlyMap<string, string>
}

// A call in an instance of another module's generic, at its place in the
// source of the module that declares the generic
export interface InstanceCall {
  path: string
  offset: number
  label: string // the instance's, as messages name it
}

export interface Extern {
  module: string
  name: string
  // For an instance, how messages name it: push(T = u32)
  label?: string
}

export interface InstanceInfo {
  of: AST.FuncDecl
  decl: AST.FuncDecl
  name: string
  label: string
  args: ComptimeValue[]
  // Who asked for it outside an instance's body, and the instances its body
  // asks for, of this module or another (see Instance)
  askedBy: { readonly module: boolean; readonly program: boolean; readonly tests: ReadonlySet<string> }
  readonly requests: readonly InstanceInfo[]
}

// One InstanceInfo for each instance, whichever module's result lists it or
// asks for it
const instanceInfos = new WeakMap<Instance, InstanceInfo>()
function instanceInfo(inst: Instance): InstanceInfo {
  let info = instanceInfos.get(inst)
  if (!info) {
    info = {
      of: inst.of, decl: inst.decl, name: inst.name, label: inst.label, args: inst.args, askedBy: inst.askedBy,
      get requests() { return inst.requests.map(instanceInfo) },
    }
    instanceInfos.set(inst, info)
  }
  return info
}

export interface Application {
  shown: string
  args: ResolvedType[]
  type: ResolvedType
}

// === Concretization Options ===

export interface TypecheckOptions {
  // Default concrete type for untyped integers (default: 'i32')
  defaultInt?: 'i32' | 'i64'
  // Default concrete type for untyped floats (default: 'f64')
  defaultFloat?: 'f32' | 'f64'
  // Absolute path of this module (for resolving source imports)
  filePath?: string
  // Exports from already-typechecked modules (path → symbol table)
  moduleExports?: Map<string, Map<string, Symbol>>
  // The program's paths that name a module read by another path (aliasesOf)
  aliases?: ReadonlyMap<string, string>
  // Source text (enables identifier offset resolution for hover)
  source?: string
  // Whether to typecheck test block contents (default: true)
  includeTests?: boolean
}

const DEFAULT_OPTIONS: Pick<Required<TypecheckOptions>, 'defaultInt' | 'defaultFloat'> = {
  defaultInt: 'i32',
  defaultFloat: 'f64',
}

// === Main Entry Point ===

/**
 * Type check a module and return concrete types for all AST nodes.
 * This is the single type checking phase that:
 * 1. Infers types for all expressions
 * 2. Validates type compatibility
 * 3. Concretizes comptime types to concrete runtime types
 */
export function typecheck(module: AST.Module, options?: TypecheckOptions): TypeCheckResult {
  const ctx = contextFor(options)
  ctx.checkModule(module)
  ctx.probeGenerics()
  checkModuleSize([{ ctx, module, entry: true }])
  return finalize(ctx, module)
}

// A place in a module that adds `n` to one of the counts its wasm module is
// held to (moduleSizeUses), with what to say of it
type ModuleSizeUse = { at: number; n: number; shown: string | null; host?: number }

// The wasm module of a program has at most 1000000 globals, 100000 imports
// and 100000 exports (MAX_MODULE_GLOBALS ..., the limits of the WebAssembly
// JS API). Going over is
// one error for each, where the count goes over, in the order the modules
// were checked.
// The advice where host references take a count over its limit: they have no
// memory to go to.
const HOLD_FEWER = 'a host reference is held only in registers, never in memory: hold fewer at once'
// An enum's value is held whole in registers wherever it is used: a load, a
// store and a match take all of it, so a large payload goes behind a pointer.
const ENUM_HELD_WHOLE = 'an enum is held whole in registers wherever its value is used (a load, a store, a match): keep a large payload behind a pointer (a field *[N]T, not [N]T)'

function checkModuleSize(modules: readonly { ctx: CheckContext; module: AST.Module; entry: boolean }[]): void {
  const counted = modules.map(({ ctx, module, entry }) => ({ ctx, uses: ctx.moduleSizeUses(module, entry) }))
  const fix = 'share a large value through memory, behind a pointer'
  const limits = [
    { of: 'globals', most: MAX_MODULE_GLOBALS, said: `the program has more than ${MAX_MODULE_GLOBALS} wasm globals`, fix: 'keep a large value in memory, as data' },
    { of: 'imports', most: MAX_MODULE_IMPORTS, said: `the program imports more than ${MAX_MODULE_IMPORTS} wasm functions and globals`, fix },
    { of: 'exports', most: MAX_MODULE_EXPORTS, said: `the program exports more than ${MAX_MODULE_EXPORTS} wasm functions, globals and memories`, fix },
  ] as const
  for (const limit of limits) {
    let total = 0
    let host = 0
    for (const { ctx, use } of counted.flatMap(({ ctx, uses }) => [...uses[limit.of]].sort((a, b) => a.at - b.at).map((use) => ({ ctx, use })))) {
      total = Math.min(total + use.n, Number.MAX_SAFE_INTEGER)
      host = Math.min(host + (use.host ?? 0), Number.MAX_SAFE_INTEGER)
      if (total <= limit.most) continue
      // What host references alone take over the limit cannot go to memory.
      const fix = total - host <= limit.most ? HOLD_FEWER : limit.fix
      ctx.error(use.at, `${limit.said}, the most a wasm module has${use.shown ? ` (here ${use.shown})` : ''} — ${fix}`)
      break
    }
  }
}

function contextFor(options?: TypecheckOptions): CheckContext {
  const opts = { ...DEFAULT_OPTIONS, ...options }
  const ctx = new CheckContext()
  ctx.options = opts
  ctx.source = opts.source
  ctx.filePath = opts.filePath
  ctx.moduleExports = opts.moduleExports
  ctx.aliases = opts.aliases
  return ctx
}

// What a checked module is, as codegen and the editor read it. In a program
// of several modules a module can be finalized again after another module's
// code asked it for more instances of its generics: what it does to the
// tables is done again to the same effect, and the warnings are worked out
// afresh each time.
function finalize(ctx: CheckContext, module: AST.Module): TypeCheckResult {
  const opts = { ...DEFAULT_OPTIONS, ...ctx.options }
  // A type a finalize made is concrete, and making it again gives the same:
  // a module finalized after each module that adds instances to it would
  // otherwise make all of its types again each time.
  const concrete = (type: ResolvedType): ResolvedType => {
    if (concretized.has(type)) return type
    const made = concretizeType(type, opts)
    concretized.add(made)
    return made
  }
  // Concretize all comptime types to concrete types (single source of truth)
  for (const [key, type] of ctx.types) {
    ctx.types.set(key, concrete(type))
  }
  for (const [expr, type] of ctx.exprTypes) {
    ctx.exprTypes.set(expr, concrete(type))
  }
  ctx.refuseIdleMut()
  ctx.refuseZeroDivisors()
  // Symbols derive their types from the concretized types map
  for (const [name, sym] of ctx.moduleScope.symbols) {
    if (sym.kind === 'generic' || sym.kind === 'typefunc') continue
    // Function symbols already have correct FuncRT from resolveSignature;
    // the types map at their definition offset may hold a non-func type
    // (e.g. a return type or parameter type), so skip the map lookup.
    if (sym.kind === 'func') {
      sym.type = concrete(sym.type) as typeof sym.type
      continue
    }
    const defOffset = ctx.symbolDefOffsets.get(name)
    if (defOffset !== undefined) {
      const fromMap = ctx.types.get(typeKey(defOffset, 'IdentPattern'))
        ?? ctx.types.get(typeKey(defOffset, 'Field'))
      if (fromMap) { sym.type = fromMap as typeof sym.type; continue }
    }
    sym.type = concretizeType(sym.type, opts) as typeof sym.type
  }
  // Warn on unused symbols (dead code)
  const warnings = [...ctx.warnings]
  const exportedNames = new Set<string>()
  for (const decl of module.decls) {
    if (decl.kind === 'ExportDecl') {
      const item = decl.item
      if (item.kind === 'FuncDecl' && item.ident) exportedNames.add(ctx.funcNames.get(item) ?? item.ident)
      if (item.kind === 'GlobalDecl' && item.pattern.kind === 'IdentPattern') exportedNames.add(item.pattern.name)
      if (item.kind === 'MemoryDecl') exportedNames.add('memory')
    }
  }
  for (const [name, defOffset] of ctx.symbolDefOffsets) {
    if (exportedNames.has(name) || ctx.calledFromInstances.has(name)) continue
    const refs = ctx.references.get(defOffset)?.filter((at) => !ctx.importedAgain.has(at))
    if (refs && refs.length === 0) {
      const sym = ctx.moduleScope.symbols.get(name)
      if (sym && (sym.kind === 'func' || sym.kind === 'generic' || sym.kind === 'def' || sym.kind === 'global')) {
        warnings.push({ offset: defOffset, message: `'${declaredName(name)}' is never used` })
      }
    }
  }

  for (const call of ctx.nestedCalls.values()) call.returns = call.returns.map(concrete)
  // A nested function nothing calls or gives (N20). In a generic's body the
  // first instance stands for the generic, as it does for the editor.
  for (const nested of ctx.nestedFuncs.values()) {
    nested.type = concrete(nested.type) as FuncRT
    for (const v of [...nested.captures, ...nested.writes]) v.type = concrete(v.type)
    if (nested.decl.span.start >= INSTANCE_STRIDE) {
      const inst = ctx.instances[Math.floor(nested.decl.span.start / INSTANCE_STRIDE) - 1]
      if (!inst?.first) continue
    }
    const def = ctx.localDefs.get(nested.sym)
    const refs = def === undefined ? undefined : ctx.references.get(def)
    // One refused its name (N7) cannot be called: that error says enough
    if (def !== undefined && refs && refs.length === 0 && !nested.unbound) warnings.push({ offset: def, message: `'${nested.name}' is never used` })
  }

  // A module that imports a generic type, checked on its own, cannot tell
  // what is wrong with it: its errors would be about types it could not
  // know. It says so once instead.
  const partial = ctx.typesFromElsewhere !== undefined
  if (partial) warnings.unshift({ offset: ctx.typesFromElsewhere as number, message: 'imported generic types are resolved only when the program is checked' })
  return {
    partial,
    types: ctx.types,
    exprTypes: ctx.exprTypes,
    coercions: ctx.coercions,
    constants: ctx.constants,
    symbols: ctx.moduleScope.symbols,
    errors: partial ? [] : ctx.errors,
    warnings,
    references: ctx.references,
    symbolRefs: ctx.symbolRefs,
    symbolDefOffsets: ctx.symbolDefOffsets,
    fieldNames: ctx.fieldNames(),
    literals: ctx.pendingLiterals,
    instances: ctx.instances.map(instanceInfo),
    applications: ctx.applications,
    calls: ctx.calls,
    fieldOrder: ctx.fieldOrder,
    funcNames: ctx.funcNames,
    unproven: ctx.unproven,
    addressed: ctx.addressed,
    cells: ctx.cells,
    fills: ctx.fills,
    variants: ctx.variants,
    payloads: ctx.payloads,
    patternVariants: ctx.patternVariants,
    patternEnums: ctx.patternEnums,
    leftOut: ctx.declaredSecond,
    externs: ctx.externs,
    calledFromInstances: ctx.calledFromInstances,
    tag: ctx.moduleTag(),
    nested: ctx.nestedFuncs,
    nestedOf: ctx.nestedOf,
    varFrames: ctx.varFrames,
    nestedCalls: ctx.nestedCalls,
    instanceHidden: new Map(ctx.instances.filter((i) => i.hidden.captures.length > 0).map((i) => [i.name, i.hidden])),
    funcSyms: ctx.funcSyms,
    refusedOwn: ctx.refusedOwn,
    fileNames: ctx.fileNames,
  }
}

/** @deprecated Use typecheck() instead */
export const check = typecheck

function getExportedSymbols(module: AST.Module, { symbols, funcNames }: TypeCheckResult): Map<string, Symbol> {
  const exports = new Map<string, Symbol>()
  for (const decl of module.decls) {
    if (decl.kind !== 'ExportDecl') continue
    const item = decl.item
    // Where an export name is used twice, which is an error of this module,
    // the first keeps it: an importer is not told of a second mistake.
    if (exports.has(decl.name)) continue
    if (item.kind === 'FuncDecl' && item.ident) {
      const sym = symbols.get(funcNames.get(item) ?? item.ident)
      // A generic is exported as itself, and only where its name is its own.
      if (sym && (!isGenericDecl(item) || (sym.kind === 'generic' && sym.decl === item))) exports.set(decl.name, sym)
    } else if (item.kind === 'TypeFuncDecl') {
      const sym = symbols.get(item.ident)
      if (sym?.kind === 'typefunc' && sym.decl === item) exports.set(decl.name, sym)
    } else if (item.kind === 'GlobalDecl' && item.pattern.kind === 'IdentPattern') {
      const sym = symbols.get(item.pattern.name)
      if (sym) exports.set(decl.name, sym)
    }
  }
  return exports
}

export interface ProgramCheckResult {
  results: Map<string, TypeCheckResult>
  errors: TypeError[]
}

// Modules are checked one at a time, each module's dependencies before it.
// A module that imports a generic asks the module that declares it for an
// instance: the instance is a function of that module, already checked by
// then, and its body is checked there, as the owner's own instances are.
// So after each module the instances it asked for are checked wherever they
// belong, and so are the ones those ask for, until none is left; and a
// module that gained instances is finalized again, so that its result has
// them. The program's errors are taken from the results at the end, since
// an instance can bring an error to a module checked long before.
export function typecheckProgram(
  modules: Map<string, { module: AST.Module; source?: string }>,
  entryPath: string,
  options?: TypecheckOptions,
): ProgramCheckResult {
  const results = new Map<string, TypeCheckResult>()
  const moduleExports = new Map<string, Map<string, Symbol>>()
  const aliases = aliasesOf(modules)
  const visited = new Set<string>()
  const program = new Map<string, CheckContext>()
  const checked: { path: string; ctx: CheckContext; module: AST.Module }[] = []
  // The entry's build, with its tests where they are checked
  const build = modulesOfTestBuild(modules, entryPath, options?.includeTests !== false ? [entryPath] : [])

  // Checks the instances asked for and not yet checked, in every module,
  // and then tells the modules that asked for them of their errors. Gives
  // the modules that had any: nothing else of a module changes.
  function drain(): Set<CheckContext> {
    const grown = new Set<CheckContext>()
    for (let more = true; more; ) {
      more = false
      for (const { ctx } of checked) {
        if (!ctx.drainLate()) continue
        grown.add(ctx)
        more = true
      }
    }
    for (const { ctx } of checked) ctx.reportToRequesters()
    return grown
  }

  // An instance that calls an instance that depends on its site depends on
  // it too: another module asking for it would call the first module's
  // functions through it. Only instances made since the last time can: an
  // older one's body, and so what it calls, was settled then.
  const settled = new Map<CheckContext, number>()
  function settleSites(): void {
    const fresh = checked.flatMap(({ ctx }) => ctx.instances.slice(settled.get(ctx) ?? 0))
    for (let more = true; more; ) {
      more = false
      for (const inst of fresh) {
        if (inst.usedSite || !inst.requests.some((r) => r.usedSite)) continue
        inst.usedSite = true
        more = true
      }
    }
    for (const { ctx } of checked) settled.set(ctx, ctx.instances.length)
  }

  // How messages name each module: by its file's name, or, where another
  // module of the program has a file of that name, by its path from the
  // entry's directory (x/lib.ents).
  const fileNames = new Map<string, string>()
  const entryDir = entryPath.replace(/[\\/][^\\/]*$/, '')
  for (const path of modules.keys()) {
    const twins = [...modules.keys()].filter((other) => fileName(other) === fileName(path)).length
    fileNames.set(path, twins > 1 ? pathFrom(entryDir, path) : fileName(path))
  }

  // The modules of the build without tests, in the order it checks them. A
  // test build numbers the files of one name, and lays out the instances
  // that several modules share, as that build does: a test's import, which
  // checks a module earlier, or a module only tests import, changes neither
  // (9.0). A module only tests import is numbered after them all.
  const programOrder = modulesWithoutTests(modules, entryPath)
  const programRank = new Map(programOrder.map((path, i) => [path, i]))
  const tags = new Map<string, string>()
  const tagsGiven = new Map<string, number>()
  const giveTag = (path: string) => {
    const tag = fileTag(path)
    const n = (tagsGiven.get(tag) ?? 0) + 1
    tagsGiven.set(tag, n)
    tags.set(path, n === 1 ? tag : `${tag}~${n}`)
  }
  for (const path of programOrder) giveTag(path)

  function visit(path: string) {
    if (visited.has(path)) return
    visited.add(path)
    const loaded = modules.get(path)
    if (!loaded) return

    function visitImports(items: readonly { kind: string }[]) {
      for (const decl of items) {
        if (decl.kind === 'ImportDecl' && isSourceImport((decl as AST.ImportDecl).module)) {
          const depPath = resolveModulePath((decl as AST.ImportDecl).module, path, aliases)
          visit(depPath)
        } else if (options?.includeTests !== false && decl.kind === 'TestDecl') {
          visitImports((decl as AST.TestDecl).children)
        }
      }
    }
    visitImports(loaded.module.decls)

    // Each module's own text, which messages quote (see textOf)
    const ctx = contextFor({ ...options, filePath: path, moduleExports, aliases, source: loaded.source })
    ctx.program = program
    ctx.fileNames = fileNames
    if (!tags.has(path)) giveTag(path)
    ctx.tag = tags.get(path) as string
    ctx.inProgram = programRank.has(path)
    program.set(path, ctx)
    ctx.checkModule(loaded.module)
    // A program has one memory, declared in one module at most: the
    // modules are checked in order, each after those it imports.
    // Only the modules of the build count: one that only another module's
    // tests import is checked for those tests, and is no part of it.
    const memory = checked.find((earlier) => earlier.ctx.memoryAt !== null && build.has(earlier.path))
    if (memory && ctx.memoryAt !== null && build.has(path)) {
      const at = memory.ctx.memoryAt as number
      ctx.error(ctx.memoryAt, `${MEMORY_TWICE}${memory.ctx.firstDeclared(at, ctx.shownFile(memory.path))}`)
    }
    checked.push({ path, ctx, module: loaded.module })
    const grown = drain()
    settleSites()
    for (const earlier of checked) {
      if (earlier.ctx !== ctx && grown.has(earlier.ctx)) results.set(earlier.path, finalize(earlier.ctx, earlier.module))
    }
    const result = finalize(ctx, loaded.module)
    results.set(path, result)
    moduleExports.set(path, getExportedSymbols(loaded.module, result))
  }

  visit(entryPath)
  // The generics no module instantiates, looked at for the editor once every
  // module has asked for its instances
  for (const { path, ctx, module } of checked) {
    if (ctx.probeGenerics()) results.set(path, finalize(ctx, module))
  }
  placeShared(checked, programRank)
  for (const { path, ctx } of checked) {
    const result = results.get(path)
    if (result) result.literals = ctx.pendingLiterals
  }
  checkModuleSize(checked.map(({ path, ctx, module }) => ({ ctx, module, entry: path === entryPath })))
  return { results, errors: [...results.values()].flatMap((result) => result.errors) }
}

const MEMORY_TWICE = 'memory is already declared: a program has one memory declaration at most'

// The modules of the build of `entryPath` that runs the tests of the files
// `tested`: the program's, the files tested, and those their tests import, each
// with what it imports outside tests. A module that only another module's tests
// import is not in it (12.4).
export function modulesOfTestBuild(modules: ReadonlyMap<string, { module: AST.Module }>, entryPath: string, tested: Iterable<string>): Set<string> {
  const build = new Set(modulesWithoutTests(modules, entryPath))
  const testImports = (path: string, items: readonly { kind: string }[]): void => {
    for (const item of items) {
      if (item.kind === 'TestDecl') testImports(path, (item as AST.TestDecl).children)
      else if (item.kind === 'ImportDecl' && isSourceImport((item as AST.ImportDecl).module)) {
        for (const dep of modulesWithoutTests(modules, resolveModulePath((item as AST.ImportDecl).module, path, aliasesOf(modules)))) build.add(dep)
      }
    }
  }
  for (const path of tested) {
    // A file whose tests are built is in it, whoever imports it
    for (const dep of modulesWithoutTests(modules, path)) build.add(dep)
    testImports(path, modules.get(path)?.module.decls ?? [])
  }
  return build
}

// The modules of a build without tests, each after those it imports, in the
// order the checker visits them (typecheckProgram): only the imports outside
// test blocks are followed (7.1).
export function modulesWithoutTests(modules: ReadonlyMap<string, { module: AST.Module }>, entryPath: string): string[] {
  const order: string[] = []
  const seen = new Set<string>()
  const visit = (path: string) => {
    if (seen.has(path)) return
    seen.add(path)
    const loaded = modules.get(path)
    if (!loaded) return
    for (const decl of loaded.module.decls) {
      if (decl.kind === 'ImportDecl' && isSourceImport(decl.module)) visit(resolveModulePath(decl.module, path, aliasesOf(modules)))
    }
    order.push(path)
  }
  visit(entryPath)
  return order
}

// Where each instance that depends on its site is laid out (see
// placeInstanceLiterals): by the first module of the build without tests
// whose own code asks for it, directly or through the instances that ask for
// it. Which module asked first in a test build, a test or a module checked
// earlier for a test's import, changes nothing (9.0). The instances' data is
// then placed again in each module that has any.
function placeShared(checked: readonly { ctx: CheckContext }[], rank: ReadonlyMap<string, number>): void {
  const all = checked.flatMap(({ ctx }) => ctx.instances)
  if (!all.some((inst) => inst.usedSite)) return
  const placedAt = new Map<Instance, CheckContext>()
  const rankOf = (ctx: CheckContext) => rank.get(ctx.filePath ?? '') ?? Number.MAX_SAFE_INTEGER
  for (const { ctx } of [...checked].sort((a, b) => rankOf(a.ctx) - rankOf(b.ctx))) {
    if (!ctx.inProgram) continue
    const queue = all.filter((inst) => inst.askers.has(ctx))
    for (let inst = queue.pop(); inst; inst = queue.pop()) {
      if (placedAt.has(inst)) continue
      placedAt.set(inst, ctx)
      queue.push(...inst.requests)
    }
  }
  for (const inst of all) inst.placedAt = placedAt.get(inst)
  for (const { ctx } of checked) if (ctx.instances.some((inst) => inst.usedSite)) ctx.placeAgain()
}

// A message of another module, told in this one: the place it says the
// first declaration of a name is (see firstDeclared) is that module's,
// `file` as this one names it (see shownFile).
function inFile(message: string, file: string | undefined): string {
  return file ? message.replace(/\(first declared at (\d+:\d+)\)/g, `(first declared at ${file}:$1)`) : message
}

// A path's last part, the name of the file
function fileName(path: string): string {
  return path.replace(/^.*[\\/]/, '')
}

// The path of a file from a directory, both absolute: x/lib.ents from the
// directory that holds x, ../lib.ents from one beside it.
function pathFrom(dir: string, path: string): string {
  const from = dir.split(/[\\/]/)
  const to = path.split(/[\\/]/)
  let same = 0
  while (same < from.length && same < to.length - 1 && from[same] === to[same]) same++
  return [...from.slice(same).map(() => '..'), ...to.slice(same)].join('/')
}

// line:column of an offset in a source, both from 1
function lineAndColumn(source: string, offset: number): string {
  const before = source.slice(0, offset)
  const line = before.split('\n').length
  return `${line}:${offset - before.lastIndexOf('\n')}`
}

// A module's file name as a name: what is left of its path without the
// directories and the .ents, with anything but letters, digits and _ as _.
function fileTag(path: string | undefined): string {
  return (path ?? '').replace(/^.*[\\/]/, '').replace(/\.ents$/, '').replace(/[^a-zA-Z0-9_]/g, '_')
}

// === Concretization ===

// The types finalize made (see there)
const concretized = new WeakSet<ResolvedType>()

/**
 * Concretize a single type, replacing comptime types with concrete defaults.
 */
export function concretizeType(
  t: ResolvedType,
  options: TypecheckOptions = DEFAULT_OPTIONS,
): ResolvedType {
  return concretizeParts(t, { ...DEFAULT_OPTIONS, ...options }, new Map(), new Set())
}

// concretizeType, once for each part of a type: a part that the type holds in
// several places is made once, so a type that names a type many times is
// made in a time of its own size (see typeParts). `open` holds the types
// being made, outermost first.
function concretizeParts(t: ResolvedType, opts: typeof DEFAULT_OPTIONS, made: Map<ResolvedType, ResolvedType>, open: Set<ResolvedType>): ResolvedType {
  const known = made.get(t)
  if (known) return known
  const result = concretizeOnce(t, opts, made, open)
  made.set(t, result)
  return result
}

// What a name, or a reference to a type declared further down, stands for:
// the type it names, as unwrap() has it, except where that is a type being
// made. A type that refers to itself comes round to itself through a forward
// reference, and is concrete where it does: that reference is kept.
function throughNames(t: ResolvedType, open: ReadonlySet<ResolvedType>): ResolvedType {
  for (;;) {
    if (t.kind === 'named') t = t.type
    else if (t.kind === 'forward_ref' && t.target && !open.has(unwrap(t.target))) t = t.target
    else return t
  }
}

// A reference to a type declared further down, behind a pointer or a slice,
// is concrete as it is: it names a declared type, and it is where a type can
// refer to itself. Going on into it would walk every type it leads to.
function behindPointer(t: ResolvedType): boolean {
  return unwrapToCut(t).kind === 'forward_ref'
}

function concretizeOnce(t: ResolvedType, opts: typeof DEFAULT_OPTIONS, made: Map<ResolvedType, ResolvedType>, open: Set<ResolvedType>): ResolvedType {
  const u = throughNames(t, open)
  if (u.kind === 'forward_ref') return u
  open.add(u)
  try {
    return concretizeKind(u, opts, made, open)
  } finally {
    open.delete(u)
  }
}

function concretizeKind(u: ResolvedType, opts: typeof DEFAULT_OPTIONS, made: Map<ResolvedType, ResolvedType>, open: Set<ResolvedType>): ResolvedType {
  switch (u.kind) {
    case 'comptime_int': {
      // The default the checker gives a variable (CheckContext.concretize):
      // an i32 if the value fits one, or else an i64, which also holds the
      // bits of a 64-bit pattern past it (18446744073709551615 is its -1).
      const val = u.value
      if (val >= -2147483648n && val <= 2147483647n) return primitive(opts.defaultInt)
      if (val >= -9223372036854775808n && val <= 18446744073709551615n) return primitive('i64')
      // Auto-size to smallest power-of-two type that fits
      for (const bits of [128, 256, 512]) {
        if (val >= -(2n ** BigInt(bits - 1)) && val <= 2n ** BigInt(bits) - 1n) {
          return primitive(val < 0n ? `i${bits}` as any : `u${bits}` as any)
        }
      }
      return primitive(opts.defaultInt)
    }

    case 'comptime_float':
      return primitive(opts.defaultFloat)

    case 'comptime_list': {
      // Comptime lists become *[_]T with concretized element type (pointer to inferred-size array)
      const elemType = u.elements.length > 0
        ? concretizeParts(u.elements[0], opts, made, open)
        : primitive(opts.defaultInt)
      return pointer(array(elemType, ['_']))
    }

    case 'tuple':
      return {
        ...u,
        fields: u.fields.map((f) => ({
          ...f,
          type: concretizeParts(f.type, opts, made, open),
        })),
      }

    case 'slice':
      return behindPointer(u.element) ? u : slice(concretizeParts(u.element, opts, made, open), u.mutable, u.optional)

    case 'array': {
      // Concretize element type
      const elemType = concretizeParts(u.element, opts, made, open)
      // Comptime arrays [_]T stay as [_]T after concretization
      return array(elemType, u.sizes)
    }

    case 'pointer':
      return behindPointer(u.pointee) ? u : {
        ...u,
        pointee: concretizeParts(u.pointee, opts, made, open),
      }

    case 'func':
      return {
        ...u,
        params: u.params.map((p) => ({
          ...p,
          type: concretizeParts(p.type, opts, made, open),
        })),
        returns: u.returns.map((r) => ({
          ...r,
          type: concretizeParts(r.type, opts, made, open),
        })),
      }

    case 'named':
      return {
        ...u,
        type: concretizeParts(u.type, opts, made, open),
      }

    default:
      return u
  }
}

/**
 * Check if a type is fully concrete (no comptime types).
 */
export function isConcreteType(t: ResolvedType): boolean {
  const u = unwrapToCut(t)

  switch (u.kind) {
    case 'comptime_int':
    case 'comptime_float':
    case 'comptime_list':
      return false

    case 'tuple':
      return u.fields.every((f) => isConcreteType(f.type))

    case 'array':
      return isConcreteType(u.element)

    case 'slice':
      return isConcreteType(u.element)

    case 'pointer':
      return isConcreteType(u.pointee)

    case 'func':
      return (
        u.params.every((p) => isConcreteType(p.type)) &&
        u.returns.every((r) => isConcreteType(r.type))
      )

    case 'named':
      return isConcreteType(u.type)

    default:
      return true
  }
}

// === Check Context ===

class CheckContext {
  source?: string
  types = new Map<string, ResolvedType>()
  exprTypes = new Map<AST.Expr, ResolvedType>()
  coercions = new Map<AST.Expr, ResolvedType>()
  constants = new Map<AST.Expr, ComptimeValue>()
  // The symbol each name was read as where it is written. A parameter or a
  // binding can have the name of a def or of data, and then it is not that
  // constant: the values of a literal are worked out at the end of the
  // function, when its names are no longer in scope.
  readAs = new WeakMap<AST.IdentExpr, Symbol>()
  // Names that are called, Point(1, 2): a type's name is a value there only
  private callees = new WeakSet<AST.IdentExpr>()
  // The declarations of capitalised names (types, enums, variants, generic
  // types, declared or imported) that come second to a declaration of their
  // name in the module: refused, and left out (see checkCapitalisedNames)
  declaredSecond = new WeakSet<object>()
  // The variants of the module's enums by name, whatever order they are
  // declared in: a type that names one is told it is a variant
  private variantNames = new Map<string, string>()
  // The variants' names of the enums left out (declared second), which take
  // no name: a use of one that names nothing else is a refused value
  private leftOutVariants = new Set<string>()
  // The variants each enum of the module binds, by the enum's name
  private enumVariants = new Map<string, string[]>()
  // The variant each variant value and constructor is (see
  // TypeCheckResult.variants)
  variants = new Map<AST.Expr, number>()
  // The payload of each variant constructor, as the tuple of its arguments
  // (see TypeCheckResult.payloads)
  payloads = new Map<AST.CallExpr, AST.TupleExpr>()
  // The variant each variant pattern names (see TypeCheckResult.patternVariants)
  patternVariants = new Map<AST.MatchPattern, number>()
  // The enum each one takes apart (see TypeCheckResult.patternEnums)
  patternEnums = new Map<number, ResolvedType>()
  // if and match expressions used as statements: nothing takes their value,
  // so their branches don't have to agree on a type.
  statementExprs = new Set<AST.Expr>()
  // The constant each branch of an if or match of constants is by itself.
  // The branches share one type, and each has to be a value of it.
  branchConstants = new Map<AST.Expr, ResolvedType>()
  // The patterns that have declared their local. An operand of a builtin is
  // checked again once its type is settled, statements and all: a `let` in
  // one of its branches is then the same declaration, not a second one.
  // A look (see peek) declares in a scope of its own, and is no first time:
  // what it adds is taken out when it ends (`lookDeclared`, see declare).
  // The same goes for the variables of a `for`, an `if let` or a match arm,
  // and for a named element of a tuple pattern, `(x:)` or `(x: a)`.
  declared = new Set<Declaration>()
  lookDeclared: Declaration[] = []
  // Indexes read as an optional because they aren't known to be in range
  // (see TypeCheckResult.unproven). One a look marks is taken out when it
  // ends, as a declaration is (`lookUnproven`).
  unproven = new Set<AST.IndexExpr>()
  lookUnproven: AST.IndexExpr[] = []
  // Places in memory reached through their address (see
  // TypeCheckResult.addressed). Whether one is depends only on its own
  // types, so a look that marks one leaves it as the check would.
  addressed = new Set<AST.Expr>()
  // `mut` literals laid out where a pointer is wanted (TypeCheckResult.cells)
  cells = new Map<AST.Expr, PointerRT>()
  // The `mut` literals whose cell's contents are being checked
  private readonly filling = new Set<AST.Expr>()
  // The cells in the order they were marked, for a look to take back its own
  cellLog: AST.Expr[] = []
  // The casts written right after &, `&p[k] as T` (see castPrecedence)
  underAddress = new WeakSet<AST.CastExpr>()
  // Range assignments that fill (see TypeCheckResult.fills)
  fills = new Set<AST.SliceExpr>()
  // The element an assignment writes to, while its target is inferred: an
  // index into it that isn't known to be in range is reported as a write.
  writingTo: AST.IndexExpr | null = null
  errors: TypeError[] = []
  warnings: TypeError[] = []
  moduleScope: Scope = { parent: null, symbols: new Map() }
  currentScope: Scope = this.moduleScope
  insideIfLetCondition = false
  // Inside a value read at run time given for a comptime value parameter,
  // which is that one error: an index in it is not told it needs an if let
  // (evalComptimeArg)
  runTimeArgument = 0
  currentReturnType: ResolvedType | null = null
  // The named results an expression body is being checked against, when
  // there are several: its value fills them in order.
  resultsInOrder: ResolvedType | null = null
  // The trailing value of a block body that fills the named results by name,
  // and those results (see checkFuncBody).
  namedTail: { expr: AST.Expr; results: ResolvedType } | null = null
  // Loops open around the statement being checked, and the depth at the
  // innermost enclosing defer (null outside one). A deferred expression can't
  // return, or break or continue a loop outside it.
  loopDepth = 0
  deferLoopDepth: number | null = null

  // Cache for resolved type aliases
  typeCache = new Map<string, ResolvedType>()

  // Track type names that are being defined (for recursive type detection)
  pendingTypeNames = new Set<string>()
  // The uses of each type name met before the type was declared: recorded
  // as its uses once it is (recordDefinition)
  private typeUsesBefore = new Map<string, number[]>()
  // The forward references made to each of them, which get their target
  // when it is defined
  forwardRefs = new Map<string, ForwardRefRT[]>()
  // Where each `type` of the module is declared, in the order they are
  typeDeclaredAt = new Map<string, number>()
  // The types too large to write out, as they were declared (see limitTypeParts)
  tooLargeTypes = new Map<string, ResolvedType>()
  // Set where a type was declared that others named before: they may have
  // grown, and are counted again (recountGrownTypes)
  typesGrew = false
  // What each `type` of the module is declared as, as written: whether a
  // name stands for a function type is asked before any type is resolved.
  typeBodies = new Map<string, AST.Type>()
  // The names of the module's defs, wherever they are declared: a comptime
  // value parameter cannot have one (the parser puts a def in for its name)
  defNames = new Set<string>()
  // The names of the module's data, globals and functions, wherever they are
  // declared: a length that names one is no unknown name
  private valueNames = new Set<string>()
  // The module's defs by name, and those collected so far (see collectDefsIn)
  private defDecls = new Map<string, AST.DefDecl>()
  private collectedDefs = new Set<AST.DefDecl>()

  // Reference tracking
  references = new Map<number, number[]>() // defOffset → refOffsets
  symbolRefs = new Map<number, number>() // usageOffset → defOffset
  symbolDefOffsets = new Map<string, number>() // name → defOffset
  // Where a field is named, by offset (an instance's own, so that each
  // instance's is kept): uses, and the declarations of fields, each of which
  // names itself. Per offset, as a look's are replaced by the check's that
  // follows it (see untraced).
  private fieldUses = new Map<number, FieldPlace>()
  private fieldDecls = new Map<number, FieldPlace>()

  // The functions of this module that instances of other modules' generics
  // call (see callAtSite), with the calls: used, though nothing in this
  // module calls them, and named in another module's source.
  calledFromInstances = new Map<string, InstanceCall[]>()
  // Where the module first imports a generic type while it is checked on its
  // own: what that type is, and so what anything of it is, is known only
  // when the program is checked (see finalize).
  typesFromElsewhere?: number
  // Multi-module support
  filePath?: string
  moduleExports?: Map<string, Map<string, Symbol>>
  aliases?: ReadonlyMap<string, string>
  // How the messages of a program name each of its modules (see
  // typecheckProgram and shownFile)
  fileNames?: Map<string, string>
  // Where the module's memory is declared (its first memory declaration):
  // a program has one at most, in any of its modules.
  memoryAt: number | null = null
  options: TypecheckOptions = DEFAULT_OPTIONS
  // In a program of several modules, every module's context by its path (see
  // typecheckProgram): an instance of a generic is checked in the module
  // that declares it, whichever module asked for it.
  program?: Map<string, CheckContext>
  // Functions of other modules that this module's code calls by a name of
  // its own: an instance of a generic it imports, which belongs to the
  // generic's module (push<u32> of ./containers, called here by the name the
  // generic is imported as), and, in an instance, a function of another
  // module given for a comptime function parameter. Codegen gives each name
  // the wasm name of the function it stands for.
  externs = new Map<string, Extern>()

  // Literals that need data section serialization (collected during checking)
  pendingLiterals: PendingLiteral[] = []

  // Generics: the instances this module owns, those whose bodies are still to
  // be checked, the one being checked, and what each call of a generic is
  // compiled as.
  instances: Instance[] = []
  instanceQueue: Instance[] = []
  currentInstance: Instance | null = null
  calls = new Map<AST.CallExpr, AST.CallExpr | AST.TupleExpr>()
  // Recorded again, or deleted, each time a tuple meets a struct by name
  // (see recordFieldOrder), so the check after a look says what stays.
  fieldOrder = new Map<AST.TupleExpr, number[]>()
  // How many literals were registered when the second pass came to each
  // generic, which is where a function written in its place would add its own
  literalSlots = new Map<AST.FuncDecl, number>()
  // Counts every report, also one that repeats an error already listed: an
  // expression can be inferred twice, and fails the second time too.
  errorsReported = 0
  // Where each parameter, local, loop variable and if-let binding is defined,
  // by its symbol (see recordDefinition): in the generic's source for those
  // of a generic's first instance. Kept apart from symbolDefOffsets, which
  // holds the one definition of each of the module's names.
  localDefs = new Map<Symbol, number>()
  // Where each variable of a function or a test was declared, in every
  // instance too (localDefs keeps the generic's own only): what a message
  // refusing a second declaration of its name says (see declaredFirst).
  declaredAt = new Map<Symbol, number>()
  // A variable whose declaration was refused, since its name was taken, is
  // declared all the same: the declaration it clashed with, the first of
  // the name, is the one a later clash with the name says (see firstOf).
  clashedWith = new WeakMap<Symbol, Symbol>()
  // A declaration refused because its function declares the name before it
  // where it is no longer seen (ownNameError) is told the place of that one:
  // the place, as a later clash with the name is told it (see pinFirst)
  private firstText = new WeakMap<Symbol, string>()
  // The shown path of the frame that declares each variable (see
  // TypeCheckResult)
  varFrames = new Map<number, string>()
  // Each variable of a function, by where it is declared (registerVar), and
  // for a match arm's name refused, which binds nothing, what had the name
  private varAt = new Map<number, Symbol>()
  // The functions being checked, innermost last (see FuncFrame), the
  // variable each variable symbol is, and the nested functions, their
  // order in each function and the calls of them (see TypeCheckResult)
  private frames: FuncFrame[] = []
  private varInfo = new WeakMap<Symbol, VarInfo>()
  private varById = new Map<number, VarInfo>()
  nestedFuncs = new Map<AST.FuncDecl, NestedFunc>()
  nestedOf = new Map<AST.FuncDecl | AST.TestDecl, AST.FuncDecl[]>()
  nestedCalls = new Map<AST.CallExpr, NestedCall>()
  // The name the output gives each test's function, __test<n> (see
  // testIds): the path of what the test declares (FuncFrame.path)
  private testIdOf = new Map<AST.TestDecl, string>()
  // Divisions of two constants by 0, told where their type is an integer
  readonly constantZeroDivisions = new Set<AST.BinaryExpr>()
  private readonly zeroDivisionsTold = new Set<AST.BinaryExpr>()
  refuseZeroDivisors(): void {
    for (const expr of this.constantZeroDivisions) {
      const type = this.coercions.get(expr) ?? this.exprTypes.get(expr)
      if (!type || !isInteger(type) || this.zeroDivisionsTold.has(expr)) continue
      // Where it is refused already (a comptime argument that divides by zero)
      if (this.errors.some((e) => e.offset >= expr.span.start && e.offset <= expr.span.end)) continue
      this.zeroDivisionsTold.add(expr)
      this.error(expr.right.span.start, `integer '${expr.op}' by zero: it always traps`)
    }
  }
  // The value of each `data`, which is laid out whatever it is (mut 5 too)
  readonly dataValues = new Set<AST.Expr>()
  private readonly mutRefused = new Set<AST.Expr>()
  // `mut` before a literal that nothing lays out: a number anywhere but as
  // a data's value (an integer where a pointer is wanted is an address), or
  // a tuple or array held in registers. Reference 1.5 (#190).
  refuseIdleMut(): void {
    // What & lays out, as a data's value is (&mut (0, cells)), and what a
    // literal laid out holds: all of it is in memory.
    const laidOut = new Set<AST.Expr>()
    const lay = (expr: AST.Expr): void => {
      const e = addressedLiteral(expr)
      if (laidOut.has(e)) return
      laidOut.add(e)
      if (e.kind === 'ArrayExpr') e.elements.forEach(lay)
      else if (e.kind === 'RepeatExpr') lay(e.value)
      else if (e.kind === 'TupleExpr') {
        for (const a of e.elements) if (a.value) lay(a.value)
      } else if (e.kind === 'CallExpr' && this.isConstructor(e)) {
        for (const a of e.args) if (a.value) lay(a.value)
      }
    }
    for (const expr of this.dataValues) lay(expr)
    for (const expr of this.cells.keys()) lay(expr)
    for (const [expr, type] of this.exprTypes) {
      if (expr.kind === 'UnaryExpr' && expr.op === '&') lay(expr.operand)
      const u = unwrap(type)
      // A number for a pointer is an address, nothing laid out (bump(mut 5)),
      // also in parentheses or with a type written (bump((mut 5)))
      const literal = addressedLiteral(expr)
      const number = literal.kind === 'LiteralExpr' && literal.value.kind !== 'string'
      if ((u.kind === 'pointer' || u.kind === 'slice') && !number) lay(expr)
    }
    for (const [expr, type] of this.exprTypes) {
      if (this.mutRefused.has(expr) || !writtenMut(expr)) continue
      // `mut` goes before a literal, a constructor among them (#192), and
      // before no other call
      if (expr.kind === 'CallExpr' && !this.isConstructor(expr)) {
        this.mutRefused.add(expr)
        this.error(expr.span.start, `mut goes before a literal (an array, a string, a tuple or a constructor), not before ${exprText(expr) ?? 'a call'}`)
        continue
      }
      if (laidOut.has(expr)) continue
      const u = unwrap(type)
      const held = u.kind === 'tuple' || u.kind === 'array' || u.kind === 'comptime_list' || u.kind === 'comptime_array'
      if (expr.kind === 'LiteralExpr' && expr.value.kind !== 'string') {
        this.mutRefused.add(expr)
        this.error(expr.span.start, `\`mut\` lays out a number only where a pointer is wanted: drop the \`mut\`, or give it a pointer type such as \`*mut ${typeToString(this.concretize(type))}\``)
      } else if ((expr.kind === 'TupleExpr' || expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr' || expr.kind === 'CallExpr') && held) {
        this.mutRefused.add(expr)
        this.error(expr.span.start, `\`mut\` lays out a tuple only where a pointer is wanted: drop the \`mut\`, or give it a pointer type such as \`*mut ${typeToString(this.concretize(type))}\``)
      }
    }
  }
  // What each function declaration is (TypeCheckResult)
  funcSyms = new Map<AST.FuncDecl | AST.ImportFunc, Symbol>()
  // A refused test function's or import's own type (TypeCheckResult)
  refusedOwn = new Map<AST.FuncDecl | AST.ImportFunc, Symbol>()
  private openTests: AST.TestDecl[] = []
  // The name the output gives each function a test declares at its top, or
  // imports from the host, by its symbol: what an instance given it calls
  // (N37). `shown`: as messages and the editor name it, test "t".helper
  testFuncNames = new Map<Symbol, { name: string; shown: string }>()
  // Where a function a test imports from another module is exported, by its
  // symbol, as origins has a module's imports
  private testOrigins = new WeakMap<Symbol, string>()
  // Names of generics that a later declaration tried to take
  contested = new Set<string>()
  // Where a def's value is put in for its name, by the parser
  // (Module.defUses): the offset of the name, and the def's declaration
  private defUseAt = new Map<number, number>()
  // The defs whose value is refused, by where each is declared, with the
  // length of its name: a use of one is a refused value (refusedDefUse)
  private refusedDefs = new Map<number, number>()
  // The matches on an enum this check found to handle every variant, or to
  // have a _ arm: no value falls through one (exprTerminates)
  private exhaustive = new WeakSet<AST.MatchExpr>()
  // The module's generic types, in the order they are declared, and how deep
  // in applications of them a type is being resolved
  typeFuncs: (Symbol & { kind: 'typefunc' })[] = []
  // Each generic type's applications, as TypeCheckResult.applications has them
  applications = new Map<AST.TypeFuncDecl, Application[]>()
  applyDepth = 0
  // Set where that depth ran out, until the application that began it reports it
  applyTooDeep = false
  // Set where an application inside another's body made a type too large to
  // write out (MAX_TYPE_PARTS), until the application that began it reports it
  applyTooLarge = false
  // The applications made for the one that began them, each once, with the
  // type each made once it is made. A type with more than MAX_TYPE_PARTS of
  // them is too large to write out, and is known to be before they are all
  // made. One made again inside the same one is the same type, also while
  // declarations are collected, when nothing is kept for longer: a body
  // that applies its type to two numbers that come round, T(n * 2 % 64) and
  // T((n * 2 + 1) % 64), would otherwise make each of the 64 types once for
  // every path to it.
  applyMade = new Map<string, ResolvedType | null>()
  // Set where an application inside another's body had an error, until the
  // application that began it is done: nothing more of that type is applied
  applyFailed = false
  // The applications of this module's generic types whose bodies are being
  // resolved, innermost last. An error in a body is one of the application:
  // its message names it, and its notes are the uses it was required from.
  applyStack: { shown: string; from: { offset: number; in: CheckContext }[] }[] = []
  // The first error in the body of the application being made, as it was
  // said there, for another module that applied it
  applyError: { offset: number; message: string } | null = null
  // Set while a type written in place is resolved, and while the body of a
  // `type` is: a written type is measured once, as a whole (resolveType)
  resolvingType = false
  declaringType = false
  // What an inferred call found for its type parameters, or null when it
  // failed. A call nested in another's deciding argument is come to twice, and
  // without this each level of nesting would double the work.
  inferred = new Map<AST.CallExpr, Map<string, ResolvedType> | null>()
  // Functions that share a name. The first one declared is known by the name
  // itself and each later one by a name of its own, made of the name and its
  // parameter types (hash:''u8). `overloads` gives the names a shared name
  // stands for, in the order they were declared.
  overloads = new Map<string, string[]>()
  funcNames = new Map<AST.FuncDecl | AST.ImportFunc, string>()
  // The declarations refused for repeating a function of their name
  repeated = new Set<AST.FuncDecl | AST.ImportFunc>()
  // Where a function imported from another source module comes from, by the
  // name it is known by here (see declareFunc)
  origins = new Map<string, string>()
  // What a call was found to mean, for the same reason `inferred` is kept:
  // which function of a shared name (null when none), and for x.f(a) the
  // call f(x, a) it stands for, or that f is a member of x, or that it failed.
  picked = new Map<AST.CallExpr, string | null>()
  methodCalls = new Map<AST.CallExpr, AST.CallExpr | 'member' | 'failed'>()
  // What a look need not walk again (see inferCall): the type of a call of a
  // function that was checked without an error, the type a call was given
  // when it had one, and the calls that had one while errors were not being
  // reported.
  settled = new Map<AST.CallExpr, ResolvedType>()
  failed = new Map<AST.CallExpr, ResolvedType>()
  // The receiver of each call that was written x.f(a), by the call f(x, a)
  // it stands for: what is said of that call is said of it as it was written.
  receivers = new Map<AST.CallExpr, AST.Expr>()
  refused = new Set<AST.CallExpr>()
  // The calls of the module's functions read off the syntax of a generic's
  // body (see skipGenericBody), and the uses an instance made, each as
  // "definition:use". Where a generic has instances, a call in its body is a
  // use of what its instances call, and of nothing else (see settleGuesses).
  guessedCalls: { generic: AST.FuncDecl; def: number; use: number }[] = []
  madeInInstances = new Set<string>()
  // The uses a generic's first instance recorded, at the generic's offsets
  firstUses = new Set<number>()
  // The scopes that hold what a look at an expression declares (see untraced)
  lookScopes = new WeakSet<Scope>()
  // How many looks are open (see untraced), and of them how many are attempts
  // (see attempt)
  looking = 0
  attempting = 0

  // A host reference has no bytes, so it is never in memory: not behind a
  // pointer or in a slice, not in data or a literal laid out there, and so
  // not in a struct or an array that is. A type written before the types of
  // its module are all declared may name one still to come (*Holder, with
  // Holder below), so it is looked at once they are.
  private hostChecks: { type: ResolvedType; at: number; doing: string; applying: CheckContext['applyStack'][number] | undefined }[] | null = []

  private neverInMemory(type: ResolvedType, at: number, doing: string): void {
    if (this.hostChecks) {
      this.hostChecks.push({ type, at, doing, applying: this.applyStack.at(-1) })
      return
    }
    const host = hostIn(type)
    if (!host) return
    const shown = typeToString(type)
    const holds = shown === typeToString(host) ? '' : `it holds ${typeToString(host)}, and `
    this.error(at, `cannot ${doing} ${shown}: ${holds}a host reference has no bytes, so it is never in memory (hold it in a variable, a parameter or a global)`)
  }

  // The elements of null-terminated arrays written while the module's types
  // are declared, checked once they are (see noEnumIn)
  private framedChecks: { element: ResolvedType; at: number }[] | null = []

  // A null-terminated array of what holds an enum by value, at any depth,
  // is refused: the enum, or the element and the enum it holds.
  private noEnumIn(element: ResolvedType, at: number): void {
    if (this.framedChecks) {
      this.framedChecks.push({ element, at })
      return
    }
    const held = heldIn(element, (t): t is ResolvedType => t.kind === 'enum' || (t.kind === 'named' && unwrap(t).kind === 'enum'))
    if (!held) return
    const shown = typeToString(element)
    const holds = unwrap(element) === unwrap(held) ? '' : ` holds ${typeToString(held)}`
    this.error(at, `a null-terminated array of an enum is not supported yet: ${shown}${holds}`)
  }

  // Whether a struct of `bytes` bytes fits a 32-bit memory; an error if not.
  private fitsMemory(made: ResolvedType, bytes: number, at: number): boolean {
    if (bytes <= MAX_ARRAY_BYTES) return true
    this.error(at, `type ${typeToString(made)} is too large: ${bytes} bytes, more than the 4294967295 a 32-bit memory addresses`)
    return false
  }
  private sizeChecks: { type: ResolvedType; at: number }[] | null = []

  // The types of the module are declared: what waited for them is checked.
  private typesDeclared(): void {
    this.checkPayloads()
    const sized = this.sizeChecks ?? []
    this.sizeChecks = null
    for (const check of sized) {
      const bytes = byteSize(check.type)
      if (bytes !== null) this.fitsMemory(check.type, bytes, check.at)
    }
    const framed = this.framedChecks ?? []
    this.framedChecks = null
    for (const check of framed) this.noEnumIn(check.element, check.at)
    const waiting = this.hostChecks ?? []
    this.hostChecks = null
    for (const check of waiting) {
      const stack = this.applyStack
      const error = this.applyError
      this.applyStack = check.applying ? [check.applying] : []
      try {
        this.neverInMemory(check.type, check.at, check.doing)
      } finally {
        this.applyStack = stack
        this.applyError = error
      }
    }
  }

  addLiteral(id: number, expr: AST.Expr, serializationType: ArrayRT): void {
    this.neverInMemory(serializationType.element, expr.span.start, 'lay out')
    this.types.set(typeKey(id, 'DataTarget'), serializationType)
    // A literal checked again (`&[7, 8]` in a branch, inferred and then met
    // by the others' type) is one literal, of the type the last check says.
    const at = this.literalAt.get(expr)
    if (at !== undefined && this.pendingLiterals[at]?.expr === expr && this.pendingLiterals[at].id === id) return
    this.literalAt.set(expr, this.pendingLiterals.length)
    this.pendingLiterals.push({ id, expr })
  }
  private literalAt = new WeakMap<AST.Expr, number>()

  // Strings whose value was inferred with no type to meet (`let s = "ab"`,
  // the source of `buf[0..2] = "ab"`, a branch of an untyped `if`): a string
  // is always in memory, so each is laid out as its own bytes at the end of
  // the function or declaration it is in, unless something laid it out in
  // the meantime: a type it met, or a literal it is part of.
  unplaced: AST.LiteralExpr[] = []

  // At the end of a function, a test or the module-level declarations: lays
  // out the strings that met no type, and works out the values of the
  // literals registered since that are known at compile time, for the data
  // packer to lay out (and codegen not to store again when the program runs).
  private settleLiterals(): void {
    this.settleShifts()
    this.placeInferredStrings()
    const from = Math.min(this.literalsSettled, this.pendingLiterals.length)
    for (const { expr } of this.pendingLiterals.slice(from)) {
      for (const leaf of this.literalLeaves(expr)) {
        if (this.constants.has(leaf)) continue
        const value = this.evalComptimeExpr(leaf, true)
        // An f32 is rounded to one before an f64 element widens it, as it
        // is in code: (-k) for a `def k: f32 = 0.1` is the f32 nearest -0.1.
        const own = this.exprTypes.get(leaf)
        if (value && value.kind !== 'type' && value.kind !== 'func') this.constants.set(leaf, isF32(own) ? constantIn(value, own as ResolvedType) : value)
      }
    }
    this.literalsSettled = this.pendingLiterals.length
  }

  // How many of the pending literals had their values worked out
  literalsSettled = 0

  private placeInferredStrings(): void {
    if (this.unplaced.length === 0) return
    const parts = new Set<AST.Expr>()
    for (const { expr } of this.pendingLiterals) literalParts(expr, parts)
    for (const lit of this.unplaced) {
      if (lit.dataId !== undefined || parts.has(lit) || lit.value.kind !== 'string') continue
      lit.dataId = lit.span.start
      this.addLiteral(lit.span.start, lit, array(primitive('u8'), [lit.value.bytes.length]))
    }
    this.unplaced = []
  }

  // The values a literal laid out in memory is made of, down to those that
  // are not literals themselves: a computed constant (1 + 1, sizeof(u64), a
  // def), the name of other data, or a value only known at run time. The
  // elements of an array, the value a repeat repeats, the fields of a tuple
  // or of a struct written as a constructor, the two parts of a slice pair.
  private literalLeaves(expr: AST.Expr, leaves: AST.Expr[] = []): AST.Expr[] {
    let e = ungrouped(expr)
    const annotated = e
    let f32 = false
    while (e.kind === 'AnnotationExpr') {
      f32 ||= isF32(this.exprTypes.get(e))
      e = ungrouped(e.expr)
    }
    // A number written as an f32 (0.1:f32, a typed def's value where its
    // name is written) is that f32, which an f64 element widens: it is worked
    // out as a computed value is, not laid out as the number written. So is
    // one an f32 on the way to it: (0.1:f32):f64, and a `def wide: f64 = k`
    // for a `def k: f32 = 0.1`, whose value is k's in f32, then widened.
    if (annotated !== e && e.kind === 'LiteralExpr' && (e.value.kind === 'float' || e.value.kind === 'int') && f32) {
      leaves.push(annotated)
      return leaves
    }
    switch (e.kind) {
      case 'LiteralExpr':
        break
      case 'IdentExpr':
        // A unit variant is its tag
        if (!this.variants.has(e)) leaves.push(e)
        break
      case 'ArrayExpr':
        for (const element of e.elements) this.literalLeaves(element, leaves)
        break
      case 'RepeatExpr':
        this.literalLeaves(e.value, leaves)
        break
      case 'TupleExpr':
        for (const element of e.elements) if (element.value) this.literalLeaves(element.value, leaves)
        break
      case 'CallExpr': {
        // A variant's constructor is its tag and its payload's values
        const payload = this.payloads.get(e)
        if (payload) return this.literalLeaves(payload, leaves)
        const built = this.calls.get(e)
        if (built?.kind === 'TupleExpr') return this.literalLeaves(built, leaves)
        if (e.callee.kind === 'IdentExpr' && this.lookup(e.callee.name)?.kind === 'type') {
          for (const arg of e.args) if (arg.value) this.literalLeaves(arg.value, leaves)
          break
        }
        leaves.push(e)
        break
      }
      default:
        leaves.push(e)
    }
    return leaves
  }

  checkModule(module: AST.Module): void {
    for (const { decl, at } of module.defUses ?? []) this.defUseAt.set(at, decl)
    // Each capitalised name is declared once in its module: said first.
    this.checkCapitalisedNames(module)
    // Pre-pass: register all type names (to allow forward references)
    for (const decl of module.decls) {
      this.preRegisterTypes(decl)
    }
    this.checkTypeFuncs()

    // First pass: collect all type aliases, function signatures, globals, defs.
    // The types come first: nothing in a type is a value, and any other
    // declaration can name a type declared below it, also in an initializer
    // that is checked where it is collected.
    for (const decl of module.decls) {
      if (decl.kind === 'TypeDecl' || decl.kind === 'EnumDecl') this.collectDeclaration(decl)
    }
    this.recountGrownTypes()
    this.reportTooLargeTypes()
    this.typesDeclared()
    for (const decl of module.decls) {
      if (decl.kind !== 'TypeDecl' && decl.kind !== 'EnumDecl') this.collectDeclaration(decl)
    }

    this.settleLiterals()

    // Resolve any forward references in the type cache
    this.resolveForwardRefs()
    this.checkOverloads()
    this.checkExportNames(module)
    if (this.options.includeTests !== false) this.checkTestNames(module)
    this.testIdOf = testIds(module.decls)

    // An if with a comptime condition outside a generic is decided before
    // any body is checked: from here on it is the branch it chose. A
    // generic's are decided in each instance (instantiate).
    for (const decl of module.decls) {
      const item = decl.kind === 'ExportDecl' ? decl.item : decl
      if (item.kind === 'FuncDecl' && isGeneric(item)) continue
      if (item.kind === 'FuncDecl' || item.kind === 'TestDecl') this.decideComptimeIfs(item)
    }

    // Second pass: check function bodies and expressions
    for (const decl of module.decls) {
      this.checkDeclaration(decl)
    }

    // The bodies of the instances the module asked for, and of those they ask for
    this.drainInstances()
    this.settleLiterals()
    this.placeInstanceLiterals()
    this.settleGuesses()
    this.recordDefUses(module)
  }

  // A def's value is put where its name is written when the module is
  // parsed (Module.defUses), and the checker sees only the value there: each
  // of those places is a use of the def, as a name it checks is. Not in a
  // test that is not checked, where nothing is used.
  private recordDefUses(module: AST.Module): void {
    const unchecked: AST.Span[] = []
    if (this.options.includeTests === false) {
      for (const decl of module.decls) if (decl.kind === 'TestDecl') unchecked.push(decl.span)
    }
    for (const { decl, at } of module.defUses ?? []) {
      if (unchecked.some((span) => at >= span.start && at < span.end)) continue
      const refs = this.references.get(decl)
      if (!refs) continue
      if (!refs.includes(at)) refs.push(at)
      this.symbolRefs.set(at, decl)
    }
  }

  // A call in a generic's body was taken, before any instance existed, for a
  // use of every function of its name. Where the generic has instances, each
  // has recorded what it calls: a guess no instance made is taken back, so
  // that the uses of one of several functions that share a name are the calls
  // that call it, and one no call calls is reported as never used. A generic
  // nothing instantiates keeps its guesses: any function of the name could be
  // the one an instance would call. So does one that only other modules
  // instantiate: their instances come after this, and what the module says
  // of itself does not depend on who imports it.
  private settleGuesses(): void {
    const instantiated = new Set(this.instances.map((inst) => inst.of))
    for (const { generic, def, use } of this.guessedCalls) {
      if (!instantiated.has(generic) || this.madeInInstances.has(`${def}:${use}`)) continue
      const refs = this.references.get(def)
      const at = refs?.indexOf(use) ?? -1
      if (refs && at >= 0) refs.splice(at, 1)
      if (this.symbolRefs.get(use) === def) this.symbolRefs.delete(use)
    }
    this.guessedCalls = []
  }

  // Pre-register type names so they can be referenced before their full definition
  preRegisterTypes(decl: AST.Declaration): void {
    if (decl.kind === 'DefDecl') {
      this.defNames.add(decl.ident)
      if (!this.defDecls.has(decl.ident)) this.defDecls.set(decl.ident, decl)
    }
    const declared = decl.kind === 'ExportDecl' ? decl.item : decl
    if ((declared.kind === 'DataDecl' || declared.kind === 'FuncDecl') && declared.ident) this.valueNames.add(declared.ident)
    if (declared.kind === 'GlobalDecl' && declared.pattern.kind === 'IdentPattern') this.valueNames.add(declared.pattern.name)
    if (declared.kind === 'ImportDecl') {
      for (const item of declared.items) if (item.item.kind !== 'ImportTypeFunc') this.valueNames.add(item.item.ident ?? item.name)
    }
    if (decl.kind === 'TypeDecl' && !this.declaredSecond.has(decl)) {
      this.pendingTypeNames.add(decl.ident.name)
      this.typeBodies.set(decl.ident.name, decl.type)
    }
    if (decl.kind === 'EnumDecl' && !this.declaredSecond.has(decl)) this.pendingTypeNames.add(decl.ident)
    // A generic type needs nothing resolved to be declared, so every
    // signature of the module can apply it, wherever it stands.
    const item = decl.kind === 'ExportDecl' ? decl.item : decl
    if (item.kind === 'TypeFuncDecl') this.collectTypeFunc(item)
    // An imported one too. A module that is not there is reported where the
    // import is collected.
    if (decl.kind === 'ImportDecl') {
      const depExports = this.exportsOf(decl)
      const missing = isSourceImport(decl.module) && this.filePath && this.moduleExports && !depExports
      for (const imported of decl.items) {
        if (imported.item.kind !== 'ImportTypeFunc' || this.declaredSecond.has(imported.item)) continue
        // Of a module that is not there, the one error is that it is not.
        if (missing) this.unknownTypeFunc(imported.item, imported.span.start)
        else this.importTypeFunc(decl, imported, imported.item, depExports)
      }
    }
  }

  // === First Pass: Collect Declarations ===

  collectDeclaration(decl: AST.Declaration): void {
    switch (decl.kind) {
      case 'ImportDecl':
        this.collectImport(decl)
        break
      case 'ExportDecl':
        this.collectExport(decl)
        break
      case 'FuncDecl':
        this.collectFunc(decl)
        break
      case 'TypeFuncDecl':
        // Registered with the type names, before anything is resolved
        break
      case 'TypeDecl':
        this.collectTypeDecl(decl)
        break
      case 'EnumDecl':
        this.collectEnumDecl(decl)
        break
      case 'DataDecl':
        this.collectData(decl)
        break
      case 'DefDecl':
        this.collectDef(decl)
        break
      case 'GlobalDecl':
        this.collectGlobal(decl)
        break
      case 'MemoryDecl':
        this.collectMemory(decl.span.start, decl)
        break
      case 'TestDecl':
        break
    }
  }

  // A second memory declaration of the module: the first is its memory.
  private collectMemory(at: number, decl: AST.MemoryDecl): void {
    // Sizes are pages of 64 KiB, at most 65536 of them (4 GiB), and the
    // memory may grow from its minimum to its maximum (7.3).
    const size = [decl.min, decl.max].find((s) => s !== null && (s < 0 || s > 65536))
    if (size !== undefined && size !== null) {
      this.error(at, size < 0 ? `memory size ${size} is negative: a size is a number of pages` : `memory size ${size} is more than 65536 pages, the 4 GiB a 32-bit memory addresses`)
    } else if (decl.min !== null && decl.max !== null && decl.min > decl.max) {
      this.error(at, `memory minimum ${decl.min} is above its maximum ${decl.max}: the memory grows from its minimum to its maximum`)
    }
    if (this.memoryAt === null) {
      this.memoryAt = at
      return
    }
    this.error(at, `${MEMORY_TWICE}${this.firstDeclared(this.memoryAt)}`)
  }

  // Where the declaration a name was found as is, said after a message that
  // refuses another declaration of the name: a variable's where it was bound,
  // a name of the module's where it is declared (an import where it is
  // imported). Nothing where that is not known.
  declaredFirst(name: string, found: Symbol): string {
    const first = this.firstOf(found)
    const pinned = this.firstText.get(first)
    if (pinned !== undefined) return pinned
    const sym = first
    const at = this.declaredAt.get(sym) ?? this.localDefs.get(sym) ??
      (this.moduleScope.symbols.get(name) === sym ? this.symbolDefOffsets.get(name) : undefined)
    if (at !== undefined) return this.firstDeclared(at)
    // A name another module declares, for an instance it asked this one for
    for (const [path, other] of this.program ?? []) {
      if (other === this) continue
      const there = other.declaredAt.get(sym) ?? other.localDefs.get(sym) ??
        (other.moduleScope.symbols.get(name) === sym ? other.symbolDefOffsets.get(name) : undefined)
      if (there !== undefined) return other.firstDeclared(there, this.shownFile(path))
    }
    return ''
  }

  // How a message names a module of the program: its file's name, or its
  // path where another module has a file of that name.
  shownFile(path: string): string {
    return this.fileNames?.get(path) ?? fileName(path)
  }

  // The first declaration of the name a symbol has (see clashedWith)
  firstOf(sym: Symbol): Symbol {
    return this.clashedWith.get(sym) ?? sym
  }

  // A variable a declaration of a name declares, where `existing` is what
  // the name was before it (see clashedWith): where the declaration was
  // refused, the first of the name; checked again, what it was refused for.
  private clashed(sym: Symbol, existing: Symbol | undefined, refused: boolean): void {
    const first = existing && (refused ? this.firstOf(existing) : this.clashedWith.get(existing))
    if (first) this.clashedWith.set(sym, first)
  }

  // Where the first declaration of a name is, said after a message that
  // refuses a second one: ` (first declared at 3:5)`, as line:column of this
  // module, or of `file`, the module that has it, ` (... at lib.ents:3:5)`.
  // An instance's offsets are the generic's own. Without the module's text
  // only the other module's name is said, and nothing for this one.
  // The place is where the name is written: a declaration that starts with
  // its keywords (`def k`, `export func f`) is said at the name after them.
  firstDeclared(offset: number, file?: string): string {
    let at = offset % INSTANCE_STRIDE
    if (!this.source) return file ? ` (first declared in ${file})` : ''
    const keywords = /^(?:(?:export|func|def|data|global|memory)\s+)+/.exec(this.source.slice(at, at + 64))
    if (keywords && /^[A-Za-z_]/.test(this.source.slice(at + keywords[0].length))) at += keywords[0].length
    return ` (first declared at ${file ? `${file}:` : ''}${lineAndColumn(this.source, at)})`
  }

  collectImport(decl: AST.ImportDecl, inTest = false): void {
    const isSource = isSourceImport(decl.module)
    // The file a source import imports, which one file's two spellings
    // (./lib, ./lib.ents) name alike: importing one function or global of
    // it twice is that one again (3.4). A module checked on its own, as the
    // editor checks one where it cannot load the program, has no path: its
    // imports are told apart by their paths written alike.
    const from = !isSource ? decl.module : this.filePath ? resolveModulePath(decl.module, this.filePath, this.aliases) : spelledAlike(decl.module)
    let depExports: Map<string, Symbol> | undefined
    if (isSource && this.filePath && this.moduleExports) {
      const depPath = resolveModulePath(decl.module, this.filePath, this.aliases)
      depExports = this.moduleExports.get(depPath)
      if (!depExports) {
        this.errors.push({ offset: decl.span.start, message: `Module not found: ${decl.module}` })
        return
      }
    }

    for (const item of decl.items) {
      switch (item.item.kind) {
        case 'ImportFunc': {
          // One without a local name that is no identifier cannot be called
          // (7.1), and its name can be another's: a nested function's path
          // (console.log), an instance's (apply<inc>), the name a test's
          // function has in the output (__test1). It is known by its name
          // with a % first, which no other name has (see callableName).
          const name = callableName(item)
          if (name !== item.name && !item.item.ident) this.funcNames.set(item.item, name)
          const imported = `${from}\n${item.name}`
          if (inTest) {
            const errors = this.errors.length
            const exported = depExports?.get(item.name)
            if (this.takenInTest(item, name, isSource ? imported : undefined, exported)) {
              // The module's import again: what this one writes is checked too
              const signature = item.item.signature
              if (this.errors.length === errors && exported?.kind === 'func') this.writtenAsExported(item, decl.module, exported.type, () => this.resolveSignature(signature))
              break
            }
          } else if (this.takenByGeneric(name, item.span.start) || this.takenByAnother(name, item.span.start, 'func')) {
            break
          }
          if (!inTest && !this.importedFuncs.has(name)) this.importedFuncs.set(name, { key: imported, at: item.item.span.start })
          if (!isSource && isGenericSignature(item.item.signature)) {
            this.error(item.span.start, `a host import cannot have comptime parameters`)
            break
          }
          if (isSource) this.typeNamesUsedIn(item.item.signature)
          if (!depExports && isGenericSignature(item.item.signature)) {
            this.importSignature(name, item.item, inTest)
            break
          }
          if (isSource && depExports) {
            const exported = depExports.get(item.name)
            if (!exported) {
              this.errors.push({ offset: item.span.start, message: `'${item.name}' is not exported from '${decl.module}'` })
              // A generic is then known by the signature the import writes,
              // as in a file checked on its own, so that its calls say
              // nothing more of what is one mistake.
              if (isGenericSignature(item.item.signature)) this.importSignature(name, item.item, inTest)
              break
            }
            // What the other module exports under the name is what is
            // imported, as for any function. The signature written here is
            // what a reader, and the editor checking this file alone, sees
            // of it: its types are those of the export (7.1).
            const signature = item.item.signature
            if (exported.kind === 'func') this.writtenAsExported(item, decl.module, exported.type, () => this.resolveSignature(signature))
            if (exported.kind === 'generic') {
              this.importGeneric(name, exported, item.span.start, inTest)
              // The editor finds one a test imports by its import
              if (inTest) this.funcSyms.set(item.item, exported)
              break
            }
            if (exported.kind !== 'func') {
              this.errors.push({ offset: item.span.start, message: `'${item.name}' in '${decl.module}' is not a function` })
              break
            }
            this.declareFunc(item.item, name, { kind: 'func', type: exported.type }, inTest, `${from}:${item.name}`)
          } else {
            const sig = this.resolveSignature(item.item.signature)
            const sym: Symbol = isSource ? { kind: 'func', type: sig } : { kind: 'func', type: sig, host: true }
            this.declareFunc(item.item, name, sym, inTest, isSource ? `${from}:${item.name}` : undefined)
          }
          break
        }
        case 'ImportTypeFunc':
          // A module's own are registered with its type names (see
          // preRegisterTypes); one a test imports, where the test is.
          if (inTest) this.importTypeFunc(decl, item, item.item, depExports, true)
          break
        case 'ImportGlobal': {
          const ident = item.item.ident
          // Importing a global of another module twice is the same global
          // again, as it is for a function (declareFunc).
          const origin = isSource ? `${from}:${item.name}` : undefined
          const writtenType = item.item.type
          if (origin !== undefined && this.globalOrigins.get(ident) === origin) {
            // The same global again: what this import writes is checked too
            const again = depExports?.get(item.name)
            if (again?.kind === 'global') this.writtenAsExported(item, decl.module, again.type, () => this.resolveHeld(writtenType))
            break
          }
          if (inTest) {
            if (this.takenInTest(item, ident)) break
          } else if (this.takenByGeneric(ident, item.span.start) || this.takenByAnother(ident, item.span.start, 'value')) {
            break
          }
          if (origin !== undefined && !inTest) this.globalOrigins.set(ident, origin)
          let sym: Symbol
          if (isSource && depExports) {
            const exported = depExports.get(item.name)
            if (!exported) {
              this.errors.push({ offset: item.span.start, message: `'${item.name}' is not exported from '${decl.module}'` })
              break
            }
            if (exported.kind !== 'global') {
              this.errors.push({ offset: item.span.start, message: `'${item.name}' in '${decl.module}' is not a global` })
              break
            }
            this.writtenAsExported(item, decl.module, exported.type, () => this.resolveHeld(writtenType))
            sym = { kind: 'global', type: exported.type }
          } else {
            const type = this.resolveHeld(item.item.type)
            sym = isSource ? { kind: 'global', type } : { kind: 'global', type, fromHost: true }
          }
          this.importedGlobalSyms.add(sym)
          this.importedGlobalAt.set(item.item, sym)
          // Defined at its local name, as an imported function is. One a
          // test imports is the test's (12.4), which the test build finds by
          // where it is imported, as it finds a test's def (emitTestDecl).
          if (inTest) {
            this.currentScope.symbols.set(ident, sym)
            this.moduleScope.symbols.set(`${ident}$${item.item.span.start}`, sym)
            this.recordDefinition(ident, item.item.span.start, sym)
          } else {
            this.moduleScope.symbols.set(ident, sym)
            this.recordDefinition(ident, item.item.span.start)
          }
          break
        }
      }
    }
  }

  // A source import writes the export's types: a parameter's, a result's or
  // a global's that differs is refused at the import, with both. Names are
  // not compared. A written type that does not resolve has its own error,
  // as when the file is checked alone, and is compared with nothing.
  private writtenAsExported(item: AST.ImportItem, module: string, exported: ResolvedType, resolve: () => ResolvedType): void {
    const before = this.errors.length
    const written = resolve()
    if (this.errors.length !== before) return
    const unnamed = (t: ResolvedType): ResolvedType => {
      const f = unwrap(t)
      return f.kind === 'func' ? func(f.params.map((p) => ({ ...p, name: null })), f.returns.map((r) => ({ ...r, name: null }))) : t
    }
    if (typeEquals(unnamed(written), unnamed(exported))) return
    this.error(item.span.start, `import '${item.name}' of '${module}' writes ${typeToString(written)}, but the module exports ${typeToString(exported)}`)
  }

  // The type names a signature an import of a source file writes uses, each
  // recorded as a use of the type: checked with its program, an import is
  // what the other module exports, and the signature written here is not
  // resolved, nor is a generic's checked on its own (a generic type named
  // there, `-> *mut Vec(T)`, is used there). A generic's own type
  // parameters are its own.
  private typeNamesUsedIn(signature: AST.FuncSignature): void {
    const own = new Set<string>()
    if (signature.input.kind === 'CompositeType') {
      for (const field of signature.input.fields) if (field.comptime && field.ident) own.add(field.ident)
    }
    const visit = (type: AST.Type): void => {
      switch (type.kind) {
        case 'TypeRef':
          if (!own.has(type.name)) this.recordReference(type.name, type.span.start, false)
          break
        case 'TypeApply':
          if (!own.has(type.name)) this.recordReference(type.name, type.span.start, false)
          for (const arg of type.args) if (arg.kind !== 'ValueArg') visit(arg)
          break
        case 'PointerType':
          visit(type.pointee)
          break
        case 'IndexedType':
          visit(type.element)
          break
        case 'OptionalType':
          visit(type.type)
          break
        case 'CompositeType':
          for (const field of type.fields) visit(field.type)
          break
        case 'FuncType':
          visit(type.input)
          visit(type.output)
          break
      }
    }
    visit(signature.input)
    visit(signature.output)
  }

  // A generic of another module, under the name it is imported as here. It
  // is the other module's symbol itself: an instance is made in the module
  // that declares the generic, whichever module asks for it. One a test
  // imports is the test's.
  private importGeneric(name: string, exported: Symbol & { kind: 'generic' }, offset: number, inTest = false): void {
    if (inTest) {
      this.currentScope.symbols.set(name, exported)
      this.recordDefinition(name, offset, exported)
      return
    }
    if (this.moduleScope.symbols.has(name)) {
      this.error(offset, `'${name}' is already declared: a generic function's name is unique in its module`)
      return
    }
    this.moduleScope.symbols.set(name, exported)
    this.recordDefinition(name, offset)
    this.replacesBuiltin(name, offset)
  }

  // A generic of another module, in a module checked on its own: what the
  // import writes is all there is of it. Calls are checked against the
  // signature with their types filled in, as calls of the generic itself
  // would be; what its body requires of them is found out when the program
  // is checked.
  private importSignature(name: string, imported: AST.ImportFunc, inTest = false): void {
    const decl: AST.FuncDecl = {
      kind: 'FuncDecl',
      ident: name,
      signature: imported.signature,
      body: { kind: 'Block', stmts: [], span: { start: imported.span.end, end: imported.span.end } },
      span: imported.span,
    }
    const valid = this.checkGenericDecl(decl)
    const sym: Symbol = { kind: 'generic', decl, owner: this, instances: new Map(), valid, signatureOnly: true }
    // One a test imports is the test's (see importGeneric)
    if (inTest) {
      this.currentScope.symbols.set(name, sym)
      this.recordDefinition(name, imported.span.start, sym)
      this.funcSyms.set(imported, sym)
      return
    }
    if (this.moduleScope.symbols.has(name)) {
      this.error(imported.span.start, `'${name}' is already declared: a generic function's name is unique in its module`)
      return
    }
    this.moduleScope.symbols.set(name, sym)
    this.recordDefinition(name, imported.span.start)
    this.replacesBuiltin(name, imported.span.start)
  }

  // A generic type of another module, under its own name: applied here, its
  // body is resolved in the module that declares it, as a generic type of
  // this module's is. A type can be named anywhere in a module, so the
  // generic types it imports are known before any type is resolved.
  // One a test imports is the test's: in its scope, which the test's types
  // are resolved in (typeFuncNamed).
  private importTypeFunc(decl: AST.ImportDecl, item: AST.ImportItem, imported: AST.ImportTypeFunc, depExports: Map<string, Symbol> | undefined, inTest = false): void {
    const name = imported.ident
    const at = item.span.start
    if (!isSourceImport(decl.module)) {
      this.error(at, `a host import cannot have comptime parameters`)
      return
    }
    if (!depExports) {
      // Checked on its own, the module cannot know what the type is: it is
      // known by name, so that its uses say nothing, and the module is
      // checked as part of its program.
      this.typesFromElsewhere ??= at
      this.unknownTypeFunc(imported, at, inTest)
      return
    }
    // A failed import is the one error: the name is known, and its uses
    // say nothing more.
    const exported = depExports.get(item.name)
    if (!exported) {
      this.error(at, `'${item.name}' is not exported from '${decl.module}'`)
      this.unknownTypeFunc(imported, at, inTest)
      return
    }
    if (exported.kind !== 'typefunc') {
      this.error(at, `'${item.name}' in '${decl.module}' is not a generic type`)
      this.unknownTypeFunc(imported, at, inTest)
      return
    }
    if (inTest) {
      if (this.takenInTest(item, name)) return
      this.currentScope.symbols.set(name, exported)
      this.recordDefinition(name, at, exported)
      return
    }
    if (this.declaredSecond.has(imported) || this.moduleScope.symbols.has(name) || this.pendingTypeNames.has(name)) return
    this.moduleScope.symbols.set(name, exported)
    this.recordDefinition(name, at)
  }

  // A generic type of which only the name is known: its uses say nothing.
  private unknownTypeFunc(imported: AST.ImportTypeFunc, at: number, inTest = false): void {
    const name = imported.ident
    const decl: AST.TypeFuncDecl = { kind: 'TypeFuncDecl', ident: name, params: imported.params, body: { kind: 'TypeRef', name, span: imported.span }, span: imported.span }
    const sym: Symbol = { kind: 'typefunc', decl, owner: this, cache: new Map(), valid: false }
    if (inTest) {
      if (this.lookup(name)) return
      this.currentScope.symbols.set(name, sym)
      this.recordDefinition(name, at, sym)
      return
    }
    if (this.moduleScope.symbols.has(name)) return
    this.moduleScope.symbols.set(name, sym)
    this.recordDefinition(name, at)
  }

  // The generic type a type names: one a test imports where the test is
  // (importTypeFunc), else the module's
  private typeFuncNamed(name: string): Symbol | undefined {
    const seen = this.lookup(name)
    return seen?.kind === 'typefunc' ? seen : this.moduleScope.symbols.get(name)
  }

  // The source module an import names, and what it exports, where the
  // program is checked; undefined for a host import and in a file checked
  // on its own.
  private exportsOf(decl: AST.ImportDecl): Map<string, Symbol> | undefined {
    if (!isSourceImport(decl.module) || !this.filePath || !this.moduleExports) return undefined
    return this.moduleExports.get(resolveModulePath(decl.module, this.filePath, this.aliases))
  }

  collectExport(decl: AST.ExportDecl): void {
    // The exported item will be collected when we process it
    switch (decl.item.kind) {
      case 'FuncDecl':
        this.collectFunc(decl.item)
        break
      case 'GlobalDecl':
        this.collectGlobal(decl.item)
        break
      case 'MemoryDecl':
        this.collectMemory(decl.span.start, decl.item)
        break
      case 'TypeFuncDecl':
        // Nothing to collect: a generic type is registered with the type names
        break
    }
  }

  // A generic function's name is unique in its module: a declaration that
  // would take the name over is an error and is left out. (Functions that are
  // not generic share a name, see declareFunc; any other two declarations of
  // one name are refused by takenByAnother.)
  private takenByGeneric(name: string, offset: number): boolean {
    if (this.moduleScope.symbols.get(name)?.kind !== 'generic') return false
    this.error(offset, `'${name}' is already declared: a generic function's name is unique in its module`)
    this.contested.add(name)
    return true
  }

  // Each name the module declares at its top level is one thing: a global,
  // def, data or import of the name of another declaration of the module is
  // an error and is left out, and so is a function of the name of anything
  // but another function. Functions share a name with each other where
  // their parameters differ (see declareFunc). Without this the later
  // declaration replaced the earlier one in some uses and not in others: two
  // globals of one name were two wasm globals of one name. What a test
  // declares is the test's (takenInTest).
  private readonly topLevel = new Map<string, 'func' | 'value'>()
  // The module and the name a global imported from another module is
  // exported under, by the name it is imported as.
  private readonly globalOrigins = new Map<string, string>()
  // What each function the module imports is, by the name it is imported
  // as: the source file or host module and the name it is imported by
  // there, and where the import's local name is written. An import a test
  // declares cannot take the name (12.4), unless it imports the same
  // function of another source module again.
  private readonly importedFuncs = new Map<string, { key: string; at: number }>()
  // The globals the module or a test imports, by their symbols, and the
  // symbol each import of a global declared
  private readonly importedGlobalSyms = new WeakSet<Symbol>()
  private readonly importedGlobalAt = new WeakMap<AST.ImportGlobal, Symbol>()
  // Where the local names of functions imported again are (declareFunc):
  // places of the first import's name, which are no uses of it
  readonly importedAgain = new Set<number>()

  // Where an import's local name is written: after `func`
  private localNameAt(decl: AST.ImportFunc): number | undefined {
    if (!this.source || !decl.ident) return undefined
    const keyword = /^func\s+/.exec(this.source.slice(decl.span.start, decl.span.start + 64))
    return keyword && this.source.startsWith(decl.ident, decl.span.start + keyword[0].length) ? decl.span.start + keyword[0].length : undefined
  }
  private takenByAnother(name: string, offset: number, kind: 'func' | 'value'): boolean {
    const first = this.topLevel.get(name)
    if (first === undefined) {
      this.topLevel.set(name, kind)
      return false
    }
    if (first === 'func' && kind === 'func') return false
    this.error(offset, `'${name}' is already declared`)
    return true
  }

  // An import a test declares takes a name that is new where it stands, as
  // a function the test declares does (12.4, N7): no name of the module's,
  // nor of what the test or a group around it declares above it. The one
  // exception is a function of another source module imported again under
  // the name the module imports it by (`again`, its file and name there),
  // which is that one again (3.4). Says whether the name was taken.
  private takenInTest(item: AST.ImportItem, name: string, again?: string, exported?: Symbol): boolean {
    const seen = this.lookup(name)
    if (!seen) return false
    const decl = item.item as AST.ImportFunc | AST.ImportGlobal
    if (again !== undefined && seen.kind === 'func' && seen === this.moduleScope.symbols.get(name) && this.importedFuncs.get(name)?.key === again) {
      this.funcSyms.set(decl as AST.ImportFunc, seen)
      const at = this.localNameAt(decl as AST.ImportFunc)
      if (at !== undefined) {
        this.recordReference(name, at, false)
        this.importedAgain.add(at)
      }
      return true
    }
    const kind = this.declarationKind(this.firstOf(seen), name) ?? 'a name in scope'
    // As it is written: one that cannot be called is known with a % first
    const written = name.startsWith('%') ? name.slice(1) : name
    this.error(item.span.start, `'${written}' is already declared: an import in a test cannot reuse the name of ${kind}${this.declaredFirst(name, seen)}`)
    if (decl.kind === 'ImportFunc') this.keepOwn(decl, exported)
    return true
  }

  collectFunc(decl: AST.FuncDecl): void {
    if (isGenericDecl(decl)) {
      this.collectGeneric(decl)
      return
    }
    if (!decl.ident) {
      this.error(decl.span.start, `a function needs a name: func name(x: T) -> R => ...`)
      return
    }
    if (this.takenByGeneric(decl.ident, decl.span.start) || this.takenByAnother(decl.ident, decl.span.start, 'func')) return
    for (const { at, message } of this.signatureNameErrors(decl)) this.error(at, message)
    const sig = this.resolveSignature(decl.signature)
    this.declareFunc(decl, decl.ident, { kind: 'func', type: sig }, false)
  }

  // A test's function or import refused its name has a type of its own all
  // the same, which the editor shows at it (refusedOwn): the one it writes,
  // or the function of another module it imports, resolved without saying
  // again what is wrong with it (its body, checked, says that). It is kept
  // out of funcSyms, which holds what is declared.
  private keepOwn(decl: AST.FuncDecl | AST.ImportFunc, exported?: Symbol): void {
    if (isGenericSignature(decl.signature)) return
    if (exported) {
      if (exported.kind === 'func') this.refusedOwn.set(decl, { kind: 'func', type: exported.type })
      return
    }
    this.refusedOwn.set(decl, { kind: 'func', type: this.unsaid(() => this.resolveSignature(decl.signature)) })
  }

  // Runs `look` and takes back what it said: its errors, and the marks of
  // what is said once, which are marked as said: a generic type's
  // application that fails (cached as nothing), its declaration found wrong
  // (not valid, its names checked), an unknown name in a length. The next
  // use (the function's body, module code, a later test) says them.
  // Each mark is logged where it is made (marked), in whichever module's
  // context it is made: a look at an imported generic type says its errors
  // in the module that declares it.
  private unsaid<T>(look: () => T): T {
    const errors = this.errors.length
    const reported = this.errorsReported
    const outer = lookMarks
    lookMarks = []
    try {
      return look()
    } finally {
      const marks = lookMarks
      lookMarks = outer
      for (const undo of marks.reverse()) undo()
      this.errors.length = errors
      this.errorsReported = reported
    }
  }

  // A parameter and a named result are variables of the body, where a def's
  // name is read as the def (3.1): neither may take one, nor may a comptime
  // function parameter, which the body calls by its name. Said at the name,
  // as a let is (a comptime value parameter has its own message, and a type
  // parameter is a type's name).
  // A name is written once among the parameters, and once among the named
  // results (a result named like a parameter is that parameter, 3.4). The
  // results are named all or none.
  private signatureNameErrors(decl: AST.FuncDecl): { at: number; message: string }[] {
    const found: { at: number; message: string }[] = []
    if (decl.ident && /^[A-Z]/.test(decl.ident)) {
      found.push({ at: decl.identSpan?.start ?? decl.span.start, message: `a function's name starts with a lower-case letter: '${decl.ident}' is a type's name (a generic type is declared as func ${decl.ident}(comptime T: type) -> type => ...)` })
    }
    const sides: [AST.Type, string][] = [[decl.signature.input, 'a parameter'], [decl.signature.output, 'a named result']]
    // A generic's parameters are checked with its other rules (checkGenericDecl)
    const generic = isGenericDecl(decl)
    for (const [type, what] of sides) {
      if (type.kind !== 'CompositeType') continue
      const seen = new Set<string>()
      for (const field of type.fields) {
        const at = field.identSpan?.start ?? field.span.start
        if (field.ident && seen.has(field.ident)) {
          if (!generic || what !== 'a parameter') found.push({ at, message: `${what === 'a parameter' ? 'parameter' : 'result'} '${field.ident}' is declared twice` })
          continue
        }
        if (field.ident) seen.add(field.ident)
        const def = this.defNamedField(field)
        if (def) found.push({ at, message: `'${field.ident}' is already declared: ${what} cannot reuse the name of a def${def.where}` })
      }
      if (what === 'a named result' && seen.size > 0) {
        const unnamed = type.fields.find((f) => !f.ident)
        if (unnamed) found.push({ at: unnamed.span.start, message: `name every result or none: this result has no name, and another has one` })
      }
    }
    return found
  }

  // The def whose name a parameter or a named result has, where it is seen
  // there (`sym`), and where its declaration is (`where`, as a message says it)
  private defNamedField(field: AST.Field): { sym?: Symbol; where: string } | null {
    if (!field.ident || (field.comptime && !this.namesFuncType(field.type))) return null
    const sym = this.lookup(field.ident)
    if (sym !== undefined && takenName(sym) === 'a def') return { sym, where: this.declaredFirst(field.ident, sym) }
    // A def of the module declared after the function is not in scope
    // yet: it is found by its declaration.
    if (!this.defNames.has(field.ident)) return null
    return { where: this.firstDeclared(this.defDecls.get(field.ident)?.span.start ?? 0) }
  }

  // Enters a function of the module, declared or imported, under its name.
  // Where a function of that name is there already and the two differ in
  // their parameter types, they share the name: the new one is known by a
  // name of its own, and a call says which is meant by its arguments. One a
  // test imports is the test's, under its name there (takenInTest).
  // `origin`: for a function imported from another source module, the module
  // and the name it is exported under. Importing one function twice is no
  // second function: the import is the same one again, as it always was.
  private declareFunc(decl: AST.FuncDecl | AST.ImportFunc, name: string, sym: Symbol & { kind: 'func' }, inTest: boolean, origin?: string): void {
    this.funcSyms.set(decl, sym)
    if (inTest) {
      if (origin !== undefined) this.testOrigins.set(sym, origin)
      this.currentScope.symbols.set(name, sym)
      this.recordDefinition(name, decl.span.start, sym)
      return
    }
    let known = name
    if (this.moduleScope.symbols.get(name)?.kind === 'func') {
      const members = this.overloads.get(name) ?? [name]
      const again = origin === undefined ? undefined : members.find((m) => this.origins.get(m) === origin)
      if (again !== undefined) {
        // The first import's function is what the name is: the second's local
        // name is one more place of it, which the editor finds with its uses
        if (again !== name) this.funcNames.set(decl, again)
        const first = this.moduleScope.symbols.get(again)
        if (first?.kind === 'func') this.funcSyms.set(decl, first)
        const at = decl.kind === 'ImportFunc' ? this.localNameAt(decl) : undefined
        if (at !== undefined) {
          this.recordReference(again, at, false)
          this.importedAgain.add(at)
        }
        return
      }
      const key = paramsKey(sym.type)
      const same = members.flatMap((m) => this.funcType(m) ?? []).find((type) => paramsKey(type) === key)
      if (same) {
        this.error(decl.span.start, `'${declaredName(name)}' is already declared with parameters (${paramsText(same)})`)
        this.repeated.add(decl)
        return
      }
      known = keyedName(`${name}:`, key, '', (taken) => this.moduleScope.symbols.has(taken))
      this.overloads.set(name, [...members, known])
      this.funcNames.set(decl, known)
    }
    if (origin !== undefined) this.origins.set(known, origin)
    this.moduleScope.symbols.set(known, sym)
    // Record definition at function name offset (need to find it in span)
    // FuncDecl span starts at 'func' keyword, ident follows
    this.recordDefinition(known, decl.span.start)
    this.replacesBuiltin(name, decl.span.start)
  }

  // A function the module declares or imports with the name of a builtin is
  // what that name calls in the module: said once, where it is declared. A
  // variable of the name is no function, and calls of the name still reach
  // the builtin (reference 10). A primitive type's name is no function's:
  // u32(x) would read as a cast (#92).
  private replacesBuiltin(name: string, offset: number): void {
    if (PRIMITIVE_NAMES.has(name)) this.error(offset, primitiveNamed(name))
    else if (BUILTIN_NAMES.has(name)) this.warn(offset, `'${name}' replaces the builtin ${name} in this module`)
  }

  // The type of the function known by this name. Undefined where a global, a
  // def or a data declaration of the name came after and replaced it.
  private funcType(known: string): FuncRT | undefined {
    const sym = this.moduleScope.symbols.get(known)
    return sym?.kind === 'func' ? sym.type : undefined
  }

  // A parameter type that names a type declared further down is known only
  // now: two functions of one name that were told apart by it may turn out to
  // take the same types.
  private checkOverloads(): void {
    for (const [name, members] of this.overloads) {
      const seen = new Map<string, FuncRT>()
      const distinct = members.filter((member) => {
        const type = this.funcType(member)
        if (!type) return false
        const key = paramsKey(type)
        const same = seen.get(key)
        if (!same) {
          seen.set(key, type)
          return true
        }
        this.error(this.symbolDefOffsets.get(member) ?? 0, `'${name}' is already declared with parameters (${paramsText(same)})`)
        for (const [decl, known] of this.funcNames) if (known === member) this.repeated.add(decl)
        return false
      })
      this.overloads.set(name, distinct)
    }
  }

  // Two exports of one name would be one name for two things, in the module
  // the host sees and for a module that imports by it.
  private checkExportNames(module: AST.Module): void {
    const used = new Set<string>()
    const written = new Set<string>()
    // Of several memory declarations the first is the module's memory.
    const memory = module.decls.find((d) => d.kind === 'MemoryDecl' || (d.kind === 'ExportDecl' && d.item.kind === 'MemoryDecl'))
    for (const decl of module.decls) {
      if (decl.kind !== 'ExportDecl') continue
      // The names the test build exports its tests under are the tests'. Only
      // a name written in quotes can begin so: a name of the module's has no
      // ':', and the parts of a global add to its name.
      if (decl.name.startsWith(TEST_EXPORT_PREFIX)) {
        this.error(decl.span.start, `export name '${decl.name}' begins with '${TEST_EXPORT_PREFIX}', which the test build gives its tests: give it another name`)
      }
      const item = decl.item
      // A generic's export emits nothing, and its name is unique already.
      if (item.kind === 'TypeFuncDecl' || (item.kind === 'FuncDecl' && isGenericDecl(item))) continue
      if (item.kind === 'MemoryDecl' && decl !== memory) continue
      // A declaration that repeats another is that error, and no export.
      if (item.kind === 'FuncDecl' && this.repeated.has(item)) continue
      // A global of several values is exported a wasm global a value, each
      // under the name with its part's suffix: size_w, size_h (7.2).
      const names = item.kind === 'GlobalDecl' ? this.exportedParts(decl.name, item) : [decl.name]
      // Two parts of the one global can meet too: a field a_b and a field
      // a holding b are both g_a_b.
      const own = new Set<string>()
      const twice = names.find((n) => own.has(n) || !own.add(n))
      if (twice !== undefined) {
        this.error(decl.span.start, `export name '${twice}' is given to two parts of global '${decl.name}': rename one of the fields whose names make it`)
        for (const n of names) used.add(n)
        continue
      }
      // The name written is one too, which a source import finds the
      // global by, whatever its parts are called.
      const taken = written.has(decl.name) ? decl.name : names.find((n) => used.has(n))
      written.add(decl.name)
      if (taken === undefined) {
        for (const n of names) used.add(n)
        continue
      }
      let example = `export "${decl.name}_2" memory`
      if (item.kind === 'FuncDecl') {
        const first = item.signature.input.kind === 'CompositeType' ? item.signature.input.fields[0]?.type : undefined
        const hint = first?.kind === 'PrimitiveType' ? first.name : '2'
        example = `export "${decl.name}_${hint}" func ${item.ident ?? ''}(...)`
      } else if (item.kind === 'GlobalDecl') {
        example = `export "${decl.name}_2" global ${item.pattern.kind === 'IdentPattern' ? item.pattern.name : '...'}`
      }
      this.error(decl.span.start, `export name '${taken}' is used twice: give one an explicit name, as in ${example}`)
    }
  }

  // The names an exported global is seen by: its own, or one for each of its
  // values.
  private exportedParts(name: string, decl: AST.GlobalDecl): string[] {
    const type = this.types.get(typeKey(decl.pattern.span.start, decl.pattern.kind))
    return type ? flatSuffixes(type).map((suffix) => name + suffix) : [name]
  }

  // Each test the test build runs is a function exported under a name of its
  // own (testsToRun): two of one name would be one export for two functions.
  // A name that is empty is no name a test is reported or exported by, and
  // a test without a name is not run (reference 12.3): such a test would
  // be left out with nothing said.
  private checkTestNames(module: AST.Module): void {
    const found: { offset: number; message: string }[] = []
    const empty = (items: readonly { kind: string }[]): void => {
      for (const item of items) {
        if (item.kind !== 'TestDecl') continue
        const test = item as AST.TestDecl
        if (test.name === '') found.push({ offset: test.span.start, message: `a test's name is empty: give it one` })
        empty(test.children)
      }
    }
    empty(module.decls)
    const first = new Map<string, string>()
    for (const { decl, exportName, title } of testsToRun(module.decls)) {
      const earlier = first.get(exportName)
      if (earlier === undefined) {
        first.set(exportName, title)
        continue
      }
      found.push({ offset: decl.span.start, message: `tests "${earlier}" and "${title}" are both exported as '${exportName}' in the test build: give each test a name of its own` })
    }
    for (const { offset, message } of found.sort((a, b) => a.offset - b.offset)) this.error(offset, message)
  }

  // Each name of the namespace of capitalised names (the module's types,
  // host types among them, enums, their variants, and generic types, declared
  // or imported) is declared once in its module. The declarations are taken
  // in source order, an enum's name before its variants, and one whose name
  // an earlier one has is refused where its name is written: the first
  // stands everywhere. A `type`, enum or generic type declared second is left
  // out, its body not checked. An enum one of whose variants is declared
  // second is kept whole, as its type's structure, but that variant's name is
  // the first declaration's.
  private checkCapitalisedNames(module: AST.Module): void {
    const first = new Map<string, number>()
    const declare = (name: string, at: number, node: object) => {
      const earlier = first.get(name)
      if (earlier === undefined) {
        first.set(name, at)
        return
      }
      this.declaredSecond.add(node)
      // Its uses are the first declaration's, and say nothing of the generic
      // type a name may be (contested).
      this.contested.add(name)
      this.error(at, `'${name}' is already declared${this.firstDeclared(earlier)}`)
    }
    for (const decl of module.decls) {
      const item = decl.kind === 'ExportDecl' ? decl.item : decl
      if (item.kind === 'TypeDecl') declare(item.ident.name, item.ident.span.start, item)
      else if (item.kind === 'TypeFuncDecl') declare(item.ident, this.nameAt(item.span.start), item)
      else if (item.kind === 'EnumDecl') {
        declare(item.ident, item.identSpan.start, item)
        // An enum left out declares nothing, its variants no more than the
        // rest: their names stay free for the module's other declarations.
        if (this.declaredSecond.has(item)) {
          for (const v of item.variants) this.leftOutVariants.add(v.name)
          continue
        }
        for (const v of item.variants) {
          declare(v.name, v.span.start, v)
          if (!this.variantNames.has(v.name)) this.variantNames.set(v.name, item.ident)
        }
      } else if (item.kind === 'ImportDecl') {
        for (const imported of item.items) {
          if (imported.item.kind === 'ImportTypeFunc') declare(imported.item.ident, this.nameAt(imported.item.span.start), imported.item)
        }
      }
    }
  }

  // Where a declaration's name is written, past the keywords it starts with
  // (see firstDeclared)
  private nameAt(offset: number): number {
    if (!this.source) return offset
    const keywords = /^(?:(?:export|func|def|data|global|memory)\s+)+/.exec(this.source.slice(offset, offset + 64))
    return keywords && /^[A-Za-z_]/.test(this.source.slice(offset + keywords[0].length)) ? offset + keywords[0].length : offset
  }

  // An enum: a type, under its name, whose values are its variants. Its
  // payloads are resolved as a struct's fields are; each variant's name is a
  // name of the module, for its values and constructors.
  collectEnumDecl(decl: AST.EnumDecl): void {
    const name = decl.ident
    if (this.declaredSecond.has(decl)) return
    this.declaringType = true
    let resolved: ResolvedType
    const variants: EnumVariantRT[] = []
    try {
      for (const v of decl.variants) {
        variants.push({
          name: v.name,
          fields: v.fields ? v.fields.map((f) => this.declaredField(f, this.resolveType(f.type))) : null,
          at: { file: this.filePath ?? '', offset: v.span.start },
        })
      }
    } finally {
      this.declaringType = false
    }
    resolved = { kind: 'enum', variants, name } satisfies EnumRT
    // A payload's fields are a struct's: each name once.
    for (const v of decl.variants) {
      const seen = new Set<string>()
      for (const f of v.fields ?? []) {
        if (f.ident === null) continue
        if (seen.has(f.ident)) this.error(f.identSpan?.start ?? f.span.start, `${v.name}: field '${f.ident}' is declared twice`)
        seen.add(f.ident)
      }
    }
    // What a payload cannot hold yet, once every type it names is declared
    this.payloadChecks.push({ decl, type: resolved as EnumRT })
    if (decl.variants.length === 0) {
      // Zero would be no value of it, and a match on it could not cover it.
      this.error(decl.identSpan.start, `enum '${name}' has no variants`)
      resolved = RECOVERY
    }
    const refs = this.forwardRefs.get(name) ?? []
    if (resolved !== RECOVERY && refs.length > 0 && containsByValue(resolved, refs)) {
      this.error(decl.span.start, `type '${name}' contains itself: a type can only refer to itself through a pointer or a slice`)
      resolved = RECOVERY
    }
    this.moduleScope.symbols.set(name, { kind: 'type', type: resolved, unique: false })
    this.typeCache.set(name, resolved)
    this.recordDefinition(name, decl.identSpan.start)
    this.typeDeclaredAt.set(name, decl.span.start)
    this.pendingTypeNames.delete(name)
    for (const ref of refs) ref.target = resolved === RECOVERY ? RECOVERY : named(name, resolved)
    if (refs.length > 0) this.typesGrew = true
    // Its variants, but one whose name an earlier declaration has
    const valueType = resolved === RECOVERY ? RECOVERY : named(name, resolved)
    const bound: string[] = []
    decl.variants.forEach((v, index) => {
      if (this.declaredSecond.has(v)) return
      this.moduleScope.symbols.set(v.name, { kind: 'variant', type: valueType, index })
      this.recordDefinition(v.name, v.span.start)
      bound.push(v.name)
    })
    this.enumVariants.set(name, bound)
    this.limitTypeParts([name])
  }

  // The enums whose payloads are checked once the types are declared (see
  // checkPayloads)
  private payloadChecks: { decl: AST.EnumDecl; type: EnumRT }[] = []

  // A payload holds no host reference (a slot holds numbers, and a plain one
  // has no zero) and no function value (none is compiled yet), by value at
  // any depth. Said at the field.
  private checkPayloads(): void {
    for (const { decl, type } of this.payloadChecks) {
      decl.variants.forEach((v, k) => {
        (v.fields ?? []).forEach((f, j) => {
          const t = type.variants[k].fields?.[j]?.type
          if (!t) return
          const host = hostIn(t) ?? this.hostDeclared(f.type)
          const fn = heldIn(t, (x): x is FuncRT => x.kind === 'func')
          if (host) this.error(f.span.start, `an enum payload cannot hold a host reference yet: ${typeToString(host)}, in ${v.name}`)
          else if (fn) this.error(f.span.start, `an enum payload cannot hold a function yet: ${signatureText(fn)}, in ${v.name}`)
        })
      })
    }
    this.payloadChecks = []
  }

  collectTypeDecl(decl: AST.TypeDecl): void {
    const name = decl.ident.name
    // One declared second is refused (checkCapitalisedNames): the first
    // stands, and nothing of this one is checked.
    if (this.declaredSecond.has(decl)) return
    // Types with @ prefix are unique/nominal, others are structural aliases
    const unique = name.startsWith('@')
    this.declaringType = true
    let resolved: ResolvedType
    try {
      // `type Canvas = host` is a type of its own, named by its declaration,
      // and so is `type Canvas = (host)`: parentheses around a type only
      // group it (2.7).
      resolved = ungroupedType(decl.type).kind === 'HostType' ? hostRef(name) : this.resolveType(decl.type)
    } finally {
      this.declaringType = false
    }
    // A type that holds itself, not through a pointer or a slice, has no size.
    const refs = this.forwardRefs.get(name) ?? []
    if (refs.length > 0 && containsByValue(resolved, refs)) {
      this.error(decl.span.start, `type '${name}' contains itself: a type can only refer to itself through a pointer or a slice`)
      resolved = RECOVERY
    }
    this.moduleScope.symbols.set(name, { kind: 'type', type: resolved, unique })
    this.typeCache.set(name, resolved)
    this.recordDefinition(name, decl.ident.span.start)
    this.typeDeclaredAt.set(name, decl.span.start)
    // Remove from pending since it's now defined
    this.pendingTypeNames.delete(name)
    // What named it before is now that type, also inside its own body
    for (const ref of refs) ref.target = resolved === RECOVERY ? RECOVERY : named(name, resolved)
    // Those it completes may have grown with it: they are counted again
    // before a generic type is applied, which writes its arguments out, and
    // once all are declared. Counting them all at every type would take a
    // time that grows with the square of the number of types.
    if (refs.length > 0) this.typesGrew = true
    this.limitTypeParts([name])
  }

  // Count the types of the module again, where some may have grown since
  private recountGrownTypes(): void {
    if (!this.typesGrew) return
    this.typesGrew = false
    this.limitTypeParts([...this.typeDeclaredAt.keys()])
  }

  // A type too large to write out (MAX_TYPE_PARTS) is the recovery type from
  // the moment it is, also where it was named before it was declared, so that
  // nothing writes it out. Some of a type can still be to come: what it is
  // made of so far is counted, and if that is too much the whole is. A type
  // made of one too large is too large.
  private limitTypeParts(names: string[]): void {
    const counted = new Map<ResolvedType, number>()
    const over = names.filter((name) => {
      const sym = this.moduleScope.symbols.get(name)
      if (sym?.kind !== 'type' || sym.type === RECOVERY) return false
      return typeNamesIn(sym.type).some((part) => this.tooLargeTypes.has(part)) || typeParts(sym.type, counted) > MAX_TYPE_PARTS
    })
    for (const name of over) {
      const sym = this.moduleScope.symbols.get(name) as Symbol & { kind: 'type' }
      this.tooLargeTypes.set(name, sym.type)
      this.moduleScope.symbols.set(name, { ...sym, type: RECOVERY })
      this.typeCache.set(name, RECOVERY)
      for (const ref of this.forwardRefs.get(name) ?? []) ref.target = RECOVERY
      for (const variant of this.enumVariants.get(name) ?? []) {
        const v = this.moduleScope.symbols.get(variant)
        if (v?.kind === 'variant') this.moduleScope.symbols.set(variant, { ...v, type: RECOVERY })
      }
    }
  }

  // Once every type is declared: a type too large is an error where it is
  // declared. Types that hold such a type are too large as well, and are no
  // part of the mistake: each is said where a too large type is made of types
  // that are not.
  private reportTooLargeTypes(): void {
    for (const [name, type] of this.tooLargeTypes) {
      if (!typeNamesIn(type).some((part) => part !== name && this.tooLargeTypes.has(part))) {
        this.error(this.typeDeclaredAt.get(name) ?? 0, tooLarge(name))
      }
    }
  }

  // Resolve forward references in all collected types
  resolveForwardRefs(): void {
    // First pass: resolve type aliases
    for (const [name, sym] of this.moduleScope.symbols) {
      if (sym.kind === 'type') {
        const resolved = this.resolveForwardRefsInType(sym.type)
        this.moduleScope.symbols.set(name, { ...sym, type: resolved })
        this.typeCache.set(name, resolved)
      }
    }
    // Second pass: resolve forward refs in all other symbols (funcs, globals, etc.)
    for (const [, sym] of this.moduleScope.symbols) {
      if (sym.kind !== 'type' && sym.kind !== 'generic' && sym.kind !== 'typefunc') {
        sym.type = this.resolveForwardRefsInType(sym.type) as typeof sym.type
      }
    }
  }

  // Recursively replace forward references with actual types
  // Each part once: a part that the type holds in several places is resolved
  // once, so a type that names a type many times is resolved in a time of its
  // own size (see typeParts).
  resolveForwardRefsInType(t: ResolvedType, made = new Map<ResolvedType, ResolvedType>()): ResolvedType {
    const known = made.get(t)
    if (known) return known
    const result = this.resolveForwardRefsOnce(t, made)
    made.set(t, result)
    return result
  }

  private resolveForwardRefsOnce(t: ResolvedType, made: Map<ResolvedType, ResolvedType>): ResolvedType {
    switch (t.kind) {
      case 'forward_ref': {
        // One that has its target is resolved, also where it refers to the
        // type it is in.
        if (t.target) return t
        const sym = this.moduleScope.symbols.get(t.name)
        if (sym && sym.kind === 'type') {
          // Return a named reference to the type (don't inline to avoid infinite recursion)
          return named(t.name, sym.type)
        }
        this.error(0, `unresolved forward reference to type '${t.name}' — is it defined in this module?`)
        return primitive('i32')
      }

      case 'pointer':
        return pointer(this.resolveForwardRefsInType(t.pointee, made), t.mutable, t.optional)

      case 'array':
        return array(this.resolveForwardRefsInType(t.element, made), t.sizes)

      case 'slice':
        return slice(this.resolveForwardRefsInType(t.element, made), t.mutable, t.optional)

      case 'tuple':
        return tuple(t.fields.map(f => ({ ...f, type: this.resolveForwardRefsInType(f.type, made) })))

      case 'func':
        return func(
          t.params.map(p => ({ ...p, type: this.resolveForwardRefsInType(p.type, made) })),
          t.returns.map(r => ({ ...r, type: this.resolveForwardRefsInType(r.type, made) }))
        )

      case 'named':
        return named(t.name, this.resolveForwardRefsInType(t.type, made))

      default:
        // Primitives, void, comptime types don't contain nested types
        return t
    }
  }

  collectDef(decl: AST.DefDecl): void {
    // Collected already, where a type named it before its turn
    if (this.collectedDefs.has(decl)) return
    this.collectedDefs.add(decl)
    if (this.currentScope === this.moduleScope && this.takenByGeneric(decl.ident, decl.span.start)) return
    if (this.currentScope === this.moduleScope && this.takenByAnother(decl.ident, decl.span.start, 'value')) return
    // Defs are comptime - infer type from literal value or use LHS type annotation
    const inferredType = this.inferExpr(decl.value)

    // If LHS type annotation is provided, use it; otherwise use inferred type
    const declaredType = decl.type ? this.resolveType(decl.type) : null

    // Use span-based key for defs inside test blocks to avoid name collisions
    const defKey = this.currentScope === this.moduleScope
      ? decl.ident
      : `${decl.ident}$${decl.span.start}`

    // def is pure substitution of one scalar: a tuple, or a literal laid out
    // in memory, is no def's value. (x) is x.
    const written = ungrouped(decl.value)
    const inner = written.kind === 'AnnotationExpr' ? ungrouped(written.expr) : written
    const laidOut = this.isDataLiteralExpr(inner)
    if (inner.kind === 'TupleExpr') {
      this.error(decl.span.start, `def cannot hold a tuple: a def is one number or bool — write a def for each part`)
    } else if (laidOut) {
      this.error(decl.span.start, `def cannot contain array/string literals — use 'data ${decl.ident} = ...' instead`)
    }

    // Regular comptime value (int, float, bool). One of a float type is its
    // value in that type, as each use of it is, which the parser puts in as
    // (value):type: (7 / 2):f64 is 3.5, and (1 / 0):f64 infinity (3.1). A
    // cast is computed in the type it has been given (`122 as u32`).
    let value = laidOut ? null : this.evalComptimeExpr(decl.value) ?? this.evalComptimeExpr(decl.value, true)
    // So is a saturating operation, which has a value once it has a type:
    // `def full: u8 = 250 +| 10` is 255 (4.1).
    const computedAt = declaredType && ((isFloat(unwrap(declaredType)) && !isFloat(unwrap(inferredType))) || (value === null && isInteger(unwrap(declaredType))))
    if (!laidOut && decl.type && declaredType && computedAt) {
      const annotated: AST.AnnotationExpr = { kind: 'AnnotationExpr', expr: decl.value, type: decl.type, span: decl.value.span }
      this.attempt(null, () => this.inferExpr(annotated))
      value = this.evalComptimeExpr(annotated) ?? value
    }
    // With a saturating operator in it, it is what it is at its type, steps
    // and all: `def d: u8 = (250 +| 10) - 250` is 5.
    const saturated = declaredType && !laidOut && inferredType.kind === 'comptime_int' && hasSaturating(decl.value)
      ? this.saturatedConstant(decl.value, declaredType) : null
    if (saturated?.kind === 'comptime_int') value = { kind: 'int', value: saturated.value }
    const fitted = saturated ?? inferredType
    // A typed def's value fits its type, said where it is declared: each use
    // of it is then a refused value, with nothing more said.
    const misfit = value && declaredType && inferredType !== RECOVERY && !typeAssignable(declaredType, fitted)
    if (misfit) {
      const to = unwrap(declaredType)
      const step = fitted.kind === 'comptime_int' && to.kind === 'primitive' && comptimeIntFits(fitted.value, to) ? stepOutside(to, fitted) : null
      this.error(decl.value.span.start, `cannot assign ${typeToString(fitted)} to ${typeToString(declaredType)}${step ? `: one of its steps is ${typeToString(step)}` : ''}`)
    }
    // A refused value (a type's name, a refused operator) has its error
    // already, and each use of the def is a refused value too.
    const refused = laidOut || !!misfit || (!value && ((inferredType === RECOVERY && !this.readsRunTime(decl.value)) || this.refusedValue(decl.value)))
    // A variant is no scalar: a def is one number or bool (3.1). That is its
    // one error, and each use of it is a refused value as well.
    const variant = !value && !refused && unwrap(inferredType).kind === 'enum' ? exprText(decl.value.kind === 'AnnotationExpr' ? decl.value.expr : decl.value) : null
    if (refused || variant !== null) this.refusedDefs.set(decl.span.start, decl.ident.length)
    if (!value && !refused) {
      this.error(decl.span.start, variant !== null
        ? `def value must be a number or a bool: ${variant} is a value of the enum ${typeToString(inferredType)}; use a global`
        : `def value must be a compile-time constant`)
    }
    // A refused def has no type of its own to show, whatever is written
    // (`def dv: u32 = Red` hovers as `def dv`), as its uses have none.
    const type = refused || variant !== null ? RECOVERY : declaredType ?? inferredType
    const sym = value
      ? { kind: 'def' as const, type, value }
      : { kind: 'def' as const, type, value: { kind: 'int' as const, value: 0n } }
    this.moduleScope.symbols.set(defKey, sym)
    this.currentScope.symbols.set(decl.ident, sym)
    const defIdentOff = this.findIdentOffset(decl.span.start, 'def')
    if (defIdentOff !== null) this.types.set(typeKey(defIdentOff, 'IdentPattern'), type)
    this.recordDeclared(decl.ident, decl.span.start, sym)
  }

  collectData(decl: AST.DataDecl): void {
    if (this.currentScope === this.moduleScope && this.takenByGeneric(decl.ident, decl.span.start)) return
    if (this.currentScope === this.moduleScope && this.takenByAnother(decl.ident, decl.span.start, 'value')) return
    this.dataValues.add(addressedLiteral(decl.value))
    // With a declared type the value is checked against it below: an array
    // literal's elements are not settled on a type of their own here.
    // A data's value is laid out, with all that is in it.
    const inferredType = this.layOut(() => decl.type ? this.inferExprInner(decl.value, true) : this.inferExpr(decl.value))
    if (decl.type) this.exprTypes.set(decl.value, inferredType)
    const declaredType = decl.type ? this.dataType(decl, this.filledLength(this.resolveType(decl.type), decl.value)) : null

    // Use span-based key for data inside test blocks to avoid name collisions
    const dataKey = this.currentScope === this.moduleScope
      ? decl.ident
      : `${decl.ident}$${decl.span.start}`

    // (x) is x: the literal laid out is the one inside the parentheses.
    const value = ungrouped(decl.value)

    // A (ptr, len) pair is a slice already: there is no literal to lay out,
    // and so nothing for the name to point at. Single quotes are codepoints,
    // which no slice is, whatever their number.
    const literal = value.kind === 'AnnotationExpr' ? ungrouped(value.expr) : value
    const literalType = declaredType ?? (value.kind === 'AnnotationExpr' ? inferredType : null)
    const codepoints = quotedCodepoints(literal)
    if (codepoints && literalType && wantsAddress(literalType)) {
      this.error(literal.span.start, `cannot assign ${spellCodepoints(codepoints, "'")} to ${typeToString(literalType)} — ${notAString(codepoints)}`)
      return
    }
    if (literal.kind === 'TupleExpr' && literal.elements.length === 2 && literalType && unwrap(literalType).kind === 'slice') {
      this.error(decl.span.start, `data value must be a literal to lay out: a (ptr, len) pair is a slice already`)
      return
    }

    // A declared type that did not resolve (an unknown type, a length that
    // is a refused value) has its error: the data is declared all the same,
    // of that type, so its uses say nothing more. What is wrong whatever the
    // type is is still said: a (ptr, len) pair for a slice (above), a count
    // of elements that is not the array's, a literal with no `mut` for a
    // *mut or []mut; and its values are constants or not whatever it is.
    if (declaredType && unresolved(declaredType)) {
      const reported = this.errors.length
      this.layOut(() => this.checkExpr(value, declaredType))
      if (this.errors.length === reported) this.requireConstants(decl.ident, value)
      const sym = { kind: 'def' as const, type: declaredType, value: { kind: 'data_ptr' as const, id: value.span.start } }
      this.moduleScope.symbols.set(dataKey, sym)
      this.currentScope.symbols.set(decl.ident, sym)
      const at = this.findIdentOffset(decl.span.start, 'data')
      if (at !== null) this.types.set(typeKey(at, 'IdentPattern'), declaredType)
      this.recordDeclared(decl.ident, decl.span.start, sym)
      return
    }

    // Check if literal has mut flag
    const isMut = this.exprHasMut(value)
    const dataIdentOff = this.findIdentOffset(decl.span.start, 'data')

    // data ALWAYS produces a pointer. Reuse extractDataLiteral to get the array type.
    const dataLiteral = this.extractDataLiteral(value, inferredType, declaredType)
    if (dataLiteral) {
      // Determine the pointer type with mutability
      let ptrType = dataLiteral.ptrType
      const shape = unwrap(ptrType)
      if (isMut && shape.kind === 'pointer') {
        ptrType = pointer(shape.pointee, true)
      } else if (isMut && shape.kind === 'slice') {
        ptrType = slice(shape.element, true)
      }
      // Use checkExpr to propagate element types and register the data literal
      // checkExpr's data literal path handles pendingLiterals, dataId, and element checking
      const reported = this.errors.length
      this.layOut(() => this.checkExpr(dataLiteral.expr, ptrType))
      // Unless checking it found something wrong already, such as a row of a
      // table that isn't constant.
      if (this.errors.length === reported) this.requireConstants(decl.ident, dataLiteral.expr)
      const dataId = dataLiteral.expr.span.start
      const sym = {
        kind: 'def' as const,
        type: ptrType,
        value: { kind: 'data_ptr' as const, id: dataId },
      }
      this.moduleScope.symbols.set(dataKey, sym)
      this.currentScope.symbols.set(decl.ident, sym)
      if (dataIdentOff !== null) this.types.set(typeKey(dataIdentOff, 'IdentPattern'), ptrType)
      this.recordDeclared(decl.ident, decl.span.start, sym)
      return
    }

    // For non-array data (numbers, tuples, structs), still serialize to data
    // section: the name points to the value, of the type the pointer written
    // points to.
    const declaredShape = declaredType && unwrap(declaredType)
    const type = declaredShape?.kind === 'pointer' ? declaredShape.pointee : declaredType ?? this.concretize(inferredType)
    const expr = value.kind === 'AnnotationExpr' ? ungrouped(value.expr) : value
    // A number negated is one number too: -z for a `def z: f32 = 0` is -0,
    // which the parser leaves to the checker to work out (3.2).
    // So is -k for an untyped `def k = 0`, which the parser leaves negated.
    const negated = expr.kind === 'UnaryExpr' && expr.op === '-' && (expr.operand.kind === 'AnnotationExpr' || expr.operand.kind === 'LiteralExpr') && isNumberLiteral(expr.operand)
    // `sizeof data` is a number once the data is laid out (10.4).
    if (expr.kind === 'LiteralExpr' || expr.kind === 'TupleExpr' || expr.kind === 'SizeofDataExpr' || negated || this.isConstructor(expr)) {
      // A number written with its type (0.1:f32, or a def's value put in
      // where its name is written) is laid out as that value: the f32
      // nearest it, widened in an f64. It is the block of this data: one
      // def's value used for two is two blocks, each of its own type.
      const laidOut = value.kind === 'AnnotationExpr' && (expr.kind === 'LiteralExpr' || negated) ? value : expr
      const dataId = laidOut.span.start
      if (laidOut.kind === 'LiteralExpr') {
        (laidOut as AST.LiteralExpr).dataId = dataId
      }
      // The value is checked against what the pointer written points to,
      // as any value is (2.10): a number laid out by itself as one in an
      // array is. A *mut needs a `mut` literal.
      const reported = this.errors.length
      if (declaredType) this.layOut(() => this.checkExpr(value, type))
      if (declaredShape?.kind === 'pointer' && declaredShape.mutable && this.errors.length === reported && expr.kind !== 'SizeofDataExpr') this.requireMutLiteral(expr, declaredType!, '')
      if (this.errors.length === reported) {
        const arrType: ArrayRT = { kind: 'array', element: type, sizes: [1] }
        this.addLiteral(dataId, laidOut, arrType)
        this.requireConstants(decl.ident, laidOut)
      }
      const named = declaredShape?.kind === 'pointer' ? declaredType! : pointer(type, isMut)
      const sym = {
        kind: 'def' as const,
        type: named,
        value: { kind: 'data_ptr' as const, id: dataId },
      }
      this.moduleScope.symbols.set(dataKey, sym)
      this.currentScope.symbols.set(decl.ident, sym)
      if (dataIdentOff !== null) this.types.set(typeKey(dataIdentOff, 'IdentPattern'), named)
      this.recordDeclared(decl.ident, decl.span.start, sym)
      return
    }

    // A literal whose type has the error says nothing more, and a refused
    // value (`data dk = -true`) neither: the data is declared all the same,
    // refused, so its uses say nothing more either. With a type written, it
    // is of the type that says (`data dk: u32 = -true` is a *u32), whatever
    // the value: a pointer or a slice written is the name's own type. A
    // value that is no literal (`data a = Point(1, 2)`) is declared the same
    // way, as a pointer to what the value is where no type is written.
    const refusedValue = unresolved(inferredType)
    if (!refusedValue) this.error(decl.span.start, `data value must be a literal (array, string, tuple, or scalar)`)
    const addressed = declaredType && (unwrap(declaredType).kind === 'pointer' || unwrap(declaredType).kind === 'slice')
    const refusedType = !declaredType ? (refusedValue ? RECOVERY : pointer(this.concretize(inferredType), isMut))
      : addressed ? declaredType : pointer(declaredType, isMut)
    const sym = { kind: 'def' as const, type: refusedType, value: { kind: 'data_ptr' as const, id: value.span.start } }
    this.moduleScope.symbols.set(dataKey, sym)
    this.currentScope.symbols.set(decl.ident, sym)
    if (dataIdentOff !== null) this.types.set(typeKey(dataIdentOff, 'IdentPattern'), refusedType)
    this.recordDeclared(decl.ident, decl.span.start, sym)
  }

  // The type written on `data` is the name's (#204): a pointer or a slice to
  // what is laid out. Any other type, the value's own (`data s: Tally`), is
  // refused with the pointer to write, and the name is that pointer, so its
  // uses say nothing more.
  private dataType(decl: AST.DataDecl, type: ResolvedType): ResolvedType {
    const shape = unwrap(type)
    if (unresolved(type) || shape.kind === 'pointer' || shape.kind === 'slice') return type
    const named = pointer(type, this.exprHasMut(ungrouped(decl.value)))
    this.error(decl.type!.span.start, `the type written on data is the name's, a pointer to what is laid out: write \`${typeToString(named)}\``)
    return named
  }

  // `data` is laid out when the program is compiled, and no code of the
  // program fills it in: each value in it has to be known by then.
  private requireConstants(name: string, literal: AST.Expr): void {
    for (const leaf of this.literalLeaves(literal)) {
      // A refused value (a type's name, a refused operator) has its error
      if (this.refusedValue(leaf)) continue
      // sizeof data is filled in once the data is laid out (#218)
      if (ungrouped(leaf).kind === 'SizeofDataExpr') continue
      if (!this.evalComptimeExpr(leaf, true)) {
        this.error(leaf.span.start, `data '${name}' is laid out at compile time: its values must be constants`)
      }
    }
  }

  // Extract a data section literal from an expression if applicable
  // Returns the literal expression, its array type, and the pointer type
  private extractDataLiteral(
    expr: AST.Expr,
    inferredType: ResolvedType,
    declaredType: ResolvedType | null = null
  ): {
    expr: AST.Expr
    indexedType: ArrayRT
    ptrType: ResolvedType
  } | null {
    // Handle annotation on RHS: [0;12]:*[_]u32 or [1,2,3]:[]u8. A name for
    // a pointer, a slice or an array is the type it names (2.11).
    if (expr.kind === 'AnnotationExpr') {
      const innerExpr = ungrouped(expr.expr)
      const annotated = unwrap(inferredType)
      if (this.isDataLiteralExpr(innerExpr)) {
        if (annotated.kind === 'pointer' && unwrap(annotated.pointee).kind === 'array') {
          return { expr: innerExpr, indexedType: unwrap(annotated.pointee) as ArrayRT, ptrType: inferredType }
        }
        if (annotated.kind === 'slice') {
          const litSize = this.getLiteralSize(innerExpr)
          if (typeof litSize === 'number') {
            const arrType = array(annotated.element, [litSize])
            return { expr: innerExpr, indexedType: arrType, ptrType: pointer(arrType) }
          }
        }
        if (annotated.kind === 'array') {
          return { expr: innerExpr, indexedType: annotated, ptrType: pointer(annotated) }
        }
      }
    }

    // Handle type annotation on LHS: def x:*[_]u32 = [0;12]
    // The expr is a bare literal and declaredType is the pointer type
    if (declaredType && this.isDataLiteralExpr(expr)) {
      // The type a name stands for (2.11); the data is still of the name.
      const declared = unwrap(declaredType)
      const pointee = declared.kind === 'pointer' ? unwrap(declared.pointee) : null
      // Handle explicit pointer type *[_]u32
      if (pointee?.kind === 'array') {
        let sizes = pointee.sizes
        // If sizes includes '_' (inferred), fill it in from literal
        if (sizes && sizes.includes('_')) {
          const literalSize = this.getLiteralSize(expr)
          if (typeof literalSize === 'number') {
            sizes = sizes.map(s => s === '_' ? literalSize : s)
          }
        }
        const arrayType: ArrayRT = {
          ...pointee,
          sizes,
        }
        return {
          expr,
          indexedType: arrayType,
          ptrType: declaredType,
        }
      }
      // Handle slice type []T - array literal coerces to slice
      if (declared.kind === 'slice') {
        const literalSize = this.getLiteralSize(expr)
        const sizes: ArraySize[] = typeof literalSize === 'number' ? [literalSize] : ['_']
        const arrayType: ArrayRT = {
          kind: 'array',
          element: declared.element,
          sizes,
        }
        return {
          expr,
          indexedType: arrayType,
          ptrType: declaredType,  // slice type
        }
      }
    }

    // Handle bare data literals without type annotation: def x = [0;12] or def x = [0:u32;12]
    // These become pointers to array types: *[N]T
    if (!declaredType && this.isDataLiteralExpr(expr)) {
      // Handle when inferred type is already a pointer (from inferRepeat/array())
      if (inferredType.kind === 'pointer' && inferredType.pointee.kind === 'array') {
        const arrayType = inferredType.pointee
        // Get concrete size from literal if inferred
        let sizes = arrayType.sizes
        if (sizes && sizes.includes('_')) {
          const literalSize = this.getLiteralSize(expr)
          if (typeof literalSize === 'number') {
            sizes = sizes.map(s => s === '_' ? literalSize : s)
          }
        }
        const concreteArray: ArrayRT = {
          ...arrayType,
          sizes,
        }
        return {
          expr,
          indexedType: concreteArray,
          ptrType: pointer(concreteArray),
        }
      }

      // Handle when inferred type is comptime_array (from inferRepeat)
      if (inferredType.kind === 'comptime_array') {
        // A repeated row, [[0:u8; 3]; 2], is a row of an array type, as
        // [[0:u8, 0, 0], [0, 0, 0]]'s rows are (#357).
        const settle = (t: ResolvedType): ResolvedType =>
          t.kind === 'comptime_array' ? array(settle(t.element), [t.count]) : t
        const arrayType: ArrayRT = {
          kind: 'array',
          element: settle(inferredType.element),
          sizes: [inferredType.count],
        }
        return {
          expr,
          indexedType: arrayType,
          ptrType: pointer(arrayType),
        }
      }

      // Handle when inferred type is array (from inferArray/comptimeArray)
      if (inferredType.kind === 'array') {
        // Get concrete size from literal if inferred
        let sizes = inferredType.sizes
        if (sizes && sizes.includes('_')) {
          const literalSize = this.getLiteralSize(expr)
          if (typeof literalSize === 'number') {
            sizes = sizes.map(s => s === '_' ? literalSize : s)
          }
        }
        const arrayType: ArrayRT = {
          kind: 'array',
          element: inferredType.element,
          sizes,
        }
        return {
          expr,
          indexedType: arrayType,
          ptrType: pointer(arrayType),
        }
      }
    }

    return null
  }

  // Check that an assignment target is mutable (for pointer writes)
  // Mutability is fine-grained: writing through a const outer pointer is OK
  // if the inner type at the write point is mutable.
  private checkMutability(target: AST.LValue, offset: number): void {
    // Find the deepest pointer/slice in the lvalue chain and check its mutability
    const writeType = this.findWritePointerType(target)
    if (writeType) {
      const u = unwrap(writeType)
      if (u.kind === 'pointer' && !u.mutable) {
        this.error(offset, `cannot write through const pointer — use *mut for mutable access`)
      }
      if (u.kind === 'slice' && !u.mutable) {
        this.error(offset, `cannot write through const slice — use []mut for mutable access`)
      }
    }
  }

  // Walk an lvalue to find the pointer/slice type that gates the write.
  // For `arr[i] = x`, it's arr's type.
  // For `arr[i].field = x`, it's the element type of arr (the inner pointer/slice).
  // For `p.* = x`, it's p's type.
  private findWritePointerType(target: AST.LValue | AST.Expr): ResolvedType | null {
    // Parentheses: (p.*).x = v
    if (target.kind === 'GroupExpr') return this.findWritePointerType(target.expr)
    if (target.kind === 'TupleExpr' && target.elements.length === 1 && target.elements[0].value) {
      return this.findWritePointerType(target.elements[0].value)
    }
    // Direct index: arr[i] = x — the write goes through arr's pointer
    if (target.kind === 'IndexExpr') {
      const objType = this.inferExpr(target.object)
      // An element of a fixed array is part of whatever holds the array.
      const u = unwrap(objType)
      if (u.kind === 'array' && isValueArray(u)) return this.findWritePointerType(target.object)
      return objType
    }
    // Deref: p.* = x — the write goes through p
    if (target.kind === 'MemberExpr' && target.member.kind === 'deref') {
      return this.inferExpr(target.object)
    }
    // Type pun: p.u32 = x — the write goes through p
    if (target.kind === 'MemberExpr' && target.member.kind === 'type') {
      return this.inferExpr(target.object)
    }
    // Field access: obj.field = x — modifying a field of the element struct
    // requires the container holding that struct to be mutable.
    // arr[i].field = x → check arr's mutability (we're modifying arr's element)
    // BUT: arr[i].field[j] = x → check field's type mutability (writing through a pointer in the field)
    // p.field = x with p a pointer to a struct writes through p. A field of a
    // struct that is itself a field (arr[i].b.c = x) goes through whatever
    // holds the outermost struct; one in a variable needs no pointer at all.
    if (target.kind === 'MemberExpr' && (target.member.kind === 'field' || target.member.kind === 'index')) {
      const objType = this.inferExpr(target.object)
      if (unwrap(objType).kind === 'pointer') return objType
      return this.findWritePointerType(target.object)
    }
    return null
  }


  // Check if an expression (or its inner literal) has the mut flag
  private exprHasMut(expr: AST.Expr): boolean {
    if (expr.kind === 'AnnotationExpr') return this.exprHasMut(expr.expr)
    if (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr' ||
        expr.kind === 'LiteralExpr' || expr.kind === 'TupleExpr' || expr.kind === 'CallExpr') {
      return !!(expr as { mut?: boolean }).mut
    }
    return false
  }

  // A struct's constructor, Point(1, 2) or Vec(u32)(p, 0, cap), once it is
  // checked: the tuple literal of its type, which goes wherever one goes
  // (#192): after `&` or `mut`, and as the value of a `data`.
  private isConstructor(expr: AST.Expr): boolean {
    if (expr.kind !== 'CallExpr' || this.payloads.has(expr)) return false
    if (this.calls.get(expr)?.kind === 'TupleExpr') return true
    const callee = expr.callee
    if (callee.kind === 'CallExpr') return callee.callee.kind === 'IdentExpr' && this.lookup(callee.callee.name)?.kind === 'typefunc'
    const sym = callee.kind === 'IdentExpr' ? this.lookup(callee.name) : undefined
    return sym?.kind === 'type' && unwrap(sym.type).kind === 'tuple'
  }

  // What a literal laid out in memory for `expected` holds: its elements,
  // the literals it lays out apart, its count.
  private checkDataLiteralParts(expr: AST.Expr, expected: ResolvedType, arrType: ArrayRT, prefix: string): void {
    // A name for a pointer or a slice is the type it names (see checkExpr).
    const shape = unwrap(expected)
    const pointee = shape.kind === 'pointer' ? unwrap(shape.pointee) : null
    this.addLiteral(expr.span.start, expr, arrType)
    if (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr' || expr.kind === 'LiteralExpr') {
      (expr as AST.ArrayExpr | AST.RepeatExpr | AST.LiteralExpr).dataId = expr.span.start
    }
    if (expr.kind !== 'ArrayExpr') this.checkStringElements(expr, expected, null, prefix)
    // A string laid out whole for ranged bytes has bytes below the bound, as
    // one among the elements of an array literal has.
    if (expr.kind === 'LiteralExpr') {
      const element = shape.kind === 'slice' ? shape.element : pointee?.kind === 'array' ? pointee : null
      if (element) this.validateDataLiteralRange(expr, unwrap(element))
    }
    // Propagate element type into array elements
    if (expr.kind === 'ArrayExpr') {
      const innerType = shape.kind === 'slice' ? shape.element
        : pointee?.kind === 'array' ? this.peelArraySize(pointee)
        : null
      if (innerType) {
        // A tuple that is a struct element is checked field by field, like
        // any struct value: its literals take their fields' types. One that
        // is a slice element is its (ptr, len), checked as any slice value.
        const inner = unwrap(innerType).kind
        // A string among the numbers of a *[N]T is its bytes only where a
        // number is one byte, as among a slice's.
        const counted = shape.kind === 'slice' ? countedElement(innerType)
          : unwrap(innerType).kind === 'primitive' ? innerType : null
        for (const elem of (expr as AST.ArrayExpr).elements) {
          // A tuple is never laid out apart behind a pointer element: as
          // for a field or a let, (1, 2) is not a *Pt.
          // Nor among numbers, where it is the value it is checked as: (1, 2)
          // is no u32 (#287).
          // (x) is x: a value in parentheses is checked as that value, and
          // only a literal is laid out as one; ((1, 2)) is the tuple.
          const literal = ungrouped(elem)
          const asValue = literal.kind === 'TupleExpr' && (inner === 'tuple' || inner === 'pointer' || inner === 'primitive' || inner === 'slice')
          // A tuple is not an array, so it is no row of a table and no
          // element of a slice of arrays: ['abc', 'xyz'] for a *[2][3]u8 is
          // codepoints, where ["abc", "xyz"] is the bytes.
          if (literal.kind === 'TupleExpr' && unwrap(innerType).kind === 'array') {
            const codepoints = quotedCodepoints(literal)
            if (codepoints) this.literalMistakes++
            this.error(elem.span.start, codepoints
              ? `${prefix}cannot assign ${spellCodepoints(codepoints, "'")} to ${typeToString(innerType)} — ${notAString(codepoints)}`
              : `${prefix}cannot assign ${typeToString(this.inferExpr(elem))} to ${typeToString(innerType)}`)
            this.exprTypes.set(elem, innerType)
            continue
          }
          if (this.isDataLiteralExpr(literal) && !asValue) {
            const element = unwrap(innerType)
            if ((element.kind === 'pointer' || element.kind === 'slice') && element.mutable) {
              this.requireMutLiteral(literal, innerType, prefix)
            }
            // An array is no number: [[1, 2, 3], [4, 5, 6]] for a *[3]i32
            // is arrays, not cells to lay out flat. (A slice's literal is
            // joined, [[1, 2], [3]] as [1, 2, 3]; a string among bytes is
            // its bytes, which checkStringElements sees to.)
            const scalar = shape.kind === 'pointer' && unwrap(innerType).kind === 'primitive'
            if (scalar && (literal.kind === 'ArrayExpr' || literal.kind === 'RepeatExpr')) {
              this.error(elem.span.start, `${prefix}cannot assign ${typeToString(this.inferExpr(elem))} to ${typeToString(innerType)}`)
            }
            this.validateDataLiteralRange(elem, innerType)
            this.checkStringElements(elem, innerType, counted, prefix)
            this.exprTypes.set(elem, innerType)
          } else {
            this.checkExpr(elem, innerType)
          }
        }
      }
    }
    // So is what a repeat repeats, as each of its copies.
    if (expr.kind === 'RepeatExpr' && this.isDataLiteralExpr(ungrouped(expr.value))) {
      const innerType = shape.kind === 'slice' ? shape.element
        : pointee?.kind === 'array' ? this.peelArraySize(pointee)
        : null
      const element = innerType && unwrap(innerType)
      if (innerType && element && (element.kind === 'pointer' || element.kind === 'slice') && element.mutable) {
        this.requireMutLiteral(ungrouped(expr.value), innerType, prefix)
      }
    }
    // The rows of a table are laid out apart from it, at compile time: a
    // row or a cell known only at run time has no place to be stored. A
    // framed or packed row is held as its pointer, which can be.
    const row = tableRow(expected)
    if (row && isValueArray(row.pointee as ArrayRT) && (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr')) {
      for (const row of expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]) {
        if (!this.isConstantInitializer(row)) {
          this.error(row.span.start, `a row of ${typeToString(expected)} is laid out at compile time: its values must be constants`)
        }
      }
    }
    if (shape.kind === 'pointer' || shape.kind === 'slice') this.checkLiteralCount(expr, expected, prefix)
    // So are the literals among the elements of a slice of slices, or of a
    // pointer to framed arrays: codegen fills in an element that is known
    // only at run time, but not what is inside one of them.
    const framings = arrType.sizes?.filter(s => s === '!' || s === '?').length ?? 0
    const of = unwrap(arrType.element)
    const apart = !tableRow(expected) && framings <= 1 &&
      (of.kind === 'slice' || of.kind === 'array' || (of.kind === 'pointer' && unwrap(of.pointee).kind === 'array'))
    if (apart && (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr')) {
      for (const element of expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]) {
        let inner = ungrouped(element)
        while (inner.kind === 'AnnotationExpr') inner = ungrouped(inner.expr)
        if ((inner.kind === 'ArrayExpr' || inner.kind === 'RepeatExpr') && this.literalLeaves(inner).some(leaf => ungrouped(leaf).kind !== 'SizeofDataExpr' && !this.evalComptimeExpr(leaf, true))) {
          this.error(element.span.start, `an element of ${typeToString(expected)} is laid out at compile time: its values must be constants`)
        }
      }
    }
  }

  // How many `mut` literals the one being checked is inside. A `mut` literal
  // is writable all through, with what it lays out apart.
  private mutLiterals = 0

  // How many literals being laid out in memory (a `data` value, `&lit`,
  // `mut lit`) the one being checked is inside: what is in one is laid out
  // with it.
  private layingOut = 0

  // An array literal (a template too) is laid out in memory only where the
  // source says so (#171): one given where a pointer or a slice is wanted,
  // with no `&`, `mut` or `data` to lay it out, is refused with the fix.
  // Check what is inside a literal being laid out: it is laid out with it.
  private layOut<T>(check: () => T): T {
    this.layingOut++
    try {
      return check()
    } finally {
      this.layingOut--
    }
  }

  private requireLayout(expr: AST.Expr, expected: ResolvedType, prefix: string): void {
    if (this.layingOut > 0 || this.attempting > 0 || writtenMut(expr)) return
    if (expr.kind !== 'ArrayExpr' && expr.kind !== 'RepeatExpr') return
    this.literalMistakes++
    // `&` lays out a constant cell, `mut` a writable one (reference 1.5).
    const u = unwrap(expected)
    const writable = (u.kind === 'pointer' || u.kind === 'slice') && !!u.mutable
    const written = `${writable ? 'mut ' : '&'}${writtenLiteral(expr, (e) => this.exprTypes.get(e))}`
    const fix = prefix === 'receiver: ' ? `(${written})` : written
    this.error(expr.span.start, `${prefix}a literal is laid out in memory only where written so: write \`${fix}\` for a ${typeToString(expected)}`)
  }

  // What each `a ?? b` being checked is given for.
  private coalesceTargets = new WeakMap<AST.CoalesceExpr, ResolvedType>()

  // How many errors a literal has had of its own, as written: it lacks `mut`,
  // it is in the wrong quotes. In an instance such an error stays as it is,
  // and is not taken for something the type arguments fail to bring.
  private literalMistakes = 0

  // A literal is constant unless it is written with `mut`: where a mutable
  // pointer or slice is wanted, the error shows it written so. An attempt
  // (which function of a name a call means) takes the literal as it is meant:
  // the check of the call then names the keyword. The receiver of x.f() is
  // shown in parentheses, as `mut "ab".f()` would be mut of the call.
  // The literals told they need `mut`, each told once.
  private readonly mutRequired = new WeakSet<AST.Expr>()

  // `&mut lit` is no spelling of its own: `mut` before a literal lays out
  // its writable cell (reference 1.5). Said once for the `&`.
  private refusedRefMut = new WeakSet<AST.Expr>()
  private refuseRefMut(ref: AST.Expr, literal: AST.Expr, prefix: string, held?: ResolvedType): void {
    if (this.refusedRefMut.has(ref) || this.attempting > 0) return
    this.refusedRefMut.add(ref)
    const operand = ref.kind === 'UnaryExpr' ? ref.operand : literal
    const shown = this.textOf(operand) ?? writtenLiteral(literal, (e) => this.exprTypes.get(e))
    const text = shown.startsWith('mut ') ? shown : `mut ${shown}`
    // Where nothing wants a pointer, a number or a tuple needs one written.
    const laid = held && ['pointer', 'slice'].includes(unwrap(held).kind)
    const typed = held && !laid && literal.kind !== 'ArrayExpr' && literal.kind !== 'RepeatExpr'
      ? ` where a ${typeToString(pointer(this.concretize(held), true))} is wanted: drop the & and give the value that type`
      : ' already: drop the &'
    this.error(ref.span.start, `${prefix}\`${text}\` is a writable cell of its own${typed}`)
  }

  private requireMutLiteral(expr: AST.Expr, expected: ResolvedType, prefix: string): void {
    if (this.mutLiterals > 0 || this.attempting > 0 || writtenMut(expr) || this.mutRequired.has(expr)) return
    this.mutRequired.add(expr)
    this.literalMistakes++
    const written = `mut ${writtenLiteral(expr, (e) => this.exprTypes.get(e))}`
    const fix = prefix === 'receiver: ' ? `(${written})` : written
    this.error(expr.span.start, `${prefix}a literal is constant: write \`${fix}\` for a ${typeToString(expected)}`)
  }

  // Validate data literal byte values against a ranged element type
  // For string/hex literals in data contexts where the element has a max bound
  private validateDataLiteralRange(expr: AST.Expr, innerType: ResolvedType): void {
    // Unwrap array to get the element type (e.g., [16]u8#16 → u8#16)
    let elemType = unwrap(innerType)
    while (elemType.kind === 'array') elemType = unwrap(elemType.element)
    if (elemType.kind !== 'primitive' || elemType.max === undefined) return
    const max = elemType.max
    if (expr.kind === 'LiteralExpr' && expr.value.kind === 'string') {
      for (let i = 0; i < expr.value.bytes.length; i++) {
        if (expr.value.bytes[i] >= max) {
          this.error(expr.span.start, `byte ${i} value 0x${expr.value.bytes[i].toString(16)} exceeds ${typeToString(elemType)} range`)
          return
        }
      }
    }
    if (expr.kind === 'ArrayExpr') {
      for (const elem of expr.elements) {
        this.validateDataLiteralRange(elem, innerType)
      }
    }
  }

  // Check if an expression is a data literal (array, repeat, string, tuple)
  private isDataLiteralExpr(expr: AST.Expr): boolean {
    return expr.kind === 'ArrayExpr' ||
           expr.kind === 'RepeatExpr' ||
           expr.kind === 'TupleExpr' ||
           (expr.kind === 'LiteralExpr' && expr.value.kind === 'string')
  }

  // [_] in a declared type takes its length from the literal given for it:
  // with `data d: *[_]u8 = [1, 2, 3]`, d is a *[3]u8, as `[1, 2, 3]:*[_]u8` is.
  private filledLength(type: ResolvedType, value: AST.Expr | null | undefined): ResolvedType {
    if (!value || !this.hasInferredSize(type)) return type
    let literal = ungrouped(value)
    while (literal.kind === 'UnaryExpr' && literal.op === '&') literal = ungrouped(literal.operand)
    const size = this.getLiteralSize(literal)
    if (size === 'inferred') return type
    const fill = (t: ResolvedType): ResolvedType => {
      if (t.kind === 'pointer') {
        const pointee = fill(t.pointee)
        return pointee === t.pointee ? t : { ...t, pointee }
      }
      if (t.kind !== 'array' || t.sizes?.[0] !== '_') return t
      // Strings among the elements of a byte array are their bytes, one
      // after another, as the literal is checked: ["ab", "cd"] is 4 (2.4)
      let n = size
      if (literal.kind === 'ArrayExpr' && t.sizes.length === 1 && isInteger(unwrap(t.element))) {
        n = 0
        for (const e of literal.elements) {
          const u = ungrouped(e)
          n += u.kind === 'LiteralExpr' && u.value.kind === 'string' ? u.value.bytes.length : 1
        }
      }
      return { ...t, sizes: [n, ...t.sizes.slice(1)] }
    }
    const filled = fill(type)
    // The array it makes has at most 4294967295 bytes, as one written with
    // its length has (resolveType): behind a pointer an array of fixed
    // arrays is a table of row pointers.
    const made = filled.kind === 'pointer' ? filled.pointee : filled
    if (made.kind === 'array' && made !== (type.kind === 'pointer' ? type.pointee : type)) {
      const table = filled.kind === 'pointer' && made.sizes?.length === 1 && isRowArray(unwrap(made.element))
      const bytes = table ? (made.sizes?.[0] as number) * 4 : arrayBytes(made)
      if (bytes !== null && bytes > MAX_ARRAY_BYTES) {
        this.error(value.span.start, arrayTooLarge(made, bytes))
        return RECOVERY
      }
    }
    return filled
  }

  // Get the size of a literal expression (for inferring array/pointer sizes)
  private getLiteralSize(expr: AST.Expr): number | 'inferred' {
    if (expr.kind === 'RepeatExpr') {
      // [value; count] - get count from the literal
      // (a count no array has is the repeat's own error)
      if (expr.count.kind === 'LiteralExpr' && expr.count.value.kind === 'int') {
        return expr.count.value.value <= 0xFFFFFFFFn ? Number(expr.count.value.value) : 'inferred'
      }
      // A computed count, [1; 2 + 1], is its value. A cast in it, 2 as
      // u32, is a constant once its type is seen.
      let count = this.evalComptimeExpr(expr.count)
      if (!count && !this.exprTypes.has(expr.count)) {
        this.alone(expr.count)
        count = this.evalComptimeExpr(expr.count)
      }
      if (count?.kind === 'int' && count.value >= 0n && count.value <= 0xFFFFFFFFn) return Number(count.value)
    }
    if (expr.kind === 'ArrayExpr') {
      // [a, b, c] - count elements
      return expr.elements.length
    }
    if (expr.kind === 'LiteralExpr' && expr.value.kind === 'string') {
      // String literal - length of bytes
      return expr.value.bytes.length
    }
    return 'inferred'
  }

  // Evaluate a compile-time constant expression. `typed` is for a global's
  // initializer, which has to start as the value its expression has at run
  // time: each value is held in the type the checker gave its expression, so
  // arithmetic wraps, divides and shifts as that type does (`7 / 2` is 3.5
  // as an f64), and a cast of a constant is a constant too.
  // Each if in a body with a comptime condition (`if comptime C`, `elif
  // comptime C`), decided in place: the branches whose comptime condition is
  // false are gone, and the first whose comptime condition is true ends the
  // chain, as its else. What is left with no run-time condition before it
  // is `match 0 { _ => branch }` (MatchExpr.comptimeIf), which every later
  // pass treats as that branch, and codegen emits as it; run-time branches
  // before it stay an ordinary if. Nothing in a branch that is gone is
  // checked or compiled; an if in the branch kept is decided in turn.
  decideComptimeIfs(root: unknown): void {
    const visit = (node: unknown): unknown => {
      if (Array.isArray(node)) {
        for (let i = 0; i < node.length; i++) node[i] = visit(node[i])
        return node
      }
      if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return node
      const n = node as Record<string, unknown>
      // A type put in for a type parameter is a resolved one, no source
      if (n.kind === 'BoundType' || n.kind === 'TypeExpr' || n.kind === 'IdentExpr' || n.kind === 'LiteralExpr') return node
      if (n.kind === 'IfExpr' && hasComptimeCondition(n as unknown as AST.IfExpr)) return visit(this.decideComptimeIf(n as unknown as AST.IfExpr))
      for (const [key, value] of Object.entries(n)) if (key !== 'span') n[key] = visit(value)
      return n
    }
    visit(root)
  }

  private decideComptimeIf(expr: AST.IfExpr): AST.Expr {
    type Branch = { pattern: AST.MatchPattern | null; condition: AST.Expr; body: AST.FuncBody; at: number }
    const branches: Branch[] = [
      { pattern: expr.pattern, condition: expr.condition, body: expr.thenBranch, at: expr.span.start },
      ...expr.elifs.map((e) => ({ pattern: e.pattern, condition: e.condition, body: e.thenBranch, at: e.span.start })),
    ]
    const kept: Branch[] = []
    let chosen: AST.FuncBody | null = expr.else_
    let taken = expr.else_ ? branches.length : -1
    for (let i = 0; i < branches.length; i++) {
      const branch = branches[i]
      if (branch.condition.kind !== 'ComptimeExpr') {
        kept.push(branch)
        continue
      }
      const truth = this.comptimeTruth(branch.condition.expr)
      // A condition that was refused has its error, and its branch is
      // checked as if chosen, so that what is wrong in it is said too and
      // nothing else is: the first branch ends a recursion, usually.
      if (truth === false) continue
      chosen = branch.body
      taken = i
      break
    }
    if (kept.length === 0) {
      const at = expr.span
      const body: AST.FuncBody = chosen ?? ({ kind: 'Block', stmts: [], span: { start: at.end, end: at.end } } as AST.FuncBody)
      return {
        kind: 'MatchExpr',
        subject: { kind: 'LiteralExpr', value: { kind: 'int', value: 0n, radix: 10 }, span: { start: at.start, end: at.start } } as AST.LiteralExpr,
        arms: [{ kind: 'MatchArm', patterns: [{ kind: 'wildcard' }], body, span: body.span } as AST.MatchArm],
        comptimeIf: { taken },
        span: at,
      }
    }
    // Run-time conditions before the one chosen: an ordinary if of them,
    // with the branch chosen as its else
    const [first, ...rest] = kept
    return {
      kind: 'IfExpr',
      pattern: first.pattern,
      condition: first.condition,
      thenBranch: first.body,
      elifs: rest.map((b) => ({ kind: 'ElifBranch', pattern: b.pattern, condition: b.condition, thenBranch: b.body, span: { start: b.at, end: b.body.span.end } }) as AST.ElifBranch),
      else_: chosen,
      span: { start: first.at, end: expr.span.end },
    }
  }

  // What a comptime condition is: true or false, computed exactly, as
  // a length is. Null, with the error reported (where `report`), for one
  // that is no compile-time constant, or no bool.
  private comptimeTruth(cond: AST.Expr, report = true): boolean | null {
    const fail = (at: number, message: string): null => {
      if (report) this.error(at, message)
      return null
    }
    const expr = ungrouped(cond)
    if (expr.kind === 'UnaryExpr' && expr.op === '!') {
      const inner = this.comptimeTruth(expr.operand, report)
      return inner === null ? null : !inner
    }
    if (expr.kind === 'BinaryExpr' && (expr.op === '&&' || expr.op === '||')) {
      const left = this.comptimeTruth(expr.left, report)
      if (left === null) return null
      // As at run time, the right side is not looked at when the left decides
      if (expr.op === '&&' ? !left : left) return left
      return this.comptimeTruth(expr.right, report)
    }
    if (expr.kind === 'BinaryExpr' && ['==', '!=', '<', '<=', '>', '>='].includes(expr.op)) {
      const types = [expr.left, expr.right].find((side) => isTypeOperand(ungrouped(side)))
      if (types) return fail(types.span.start, 'a comptime condition compares numbers, not types')
      const left = this.comptimeNumber(expr.left, fail)
      if (left === null) return null
      const right = this.comptimeNumber(expr.right, fail)
      if (right === null) return null
      // Compared as at run time: a float is compared as a float, so NaN is
      // unordered, equal to nothing and neither below nor above anything.
      const [a, b] = typeof left === 'bigint' && typeof right === 'bigint' ? [left, right] : [Number(left), Number(right)]
      switch (expr.op) {
        case '==': return a === b
        case '!=': return a !== b
        case '<': return a < b
        case '<=': return a <= b
        case '>': return a > b
        default: return a >= b
      }
    }
    const value = this.comptimeConstant(expr, fail)
    if (value === null) return null
    if (value.kind === 'bool') return value.value
    return fail(expr.span.start, `a comptime condition is a bool: this is ${value.kind === 'int' ? `int(${value.value})` : `float(${value.value})`}`)
  }

  // A number in a comptime condition: an integer exactly, or a float
  private comptimeNumber(side: AST.Expr, fail: (at: number, message: string) => null): bigint | number | null {
    const value = this.comptimeConstant(side, fail)
    if (value === null) return null
    if (value.kind === 'int' || value.kind === 'float') return value.value
    return fail(side.span.start, 'a comptime condition compares numbers: this is a bool')
  }

  // A constant in a comptime condition. A typed constant is what it is in
  // any expression, as in a length (typeNumber): `(300:u8)` and `(1:Nope)`
  // are errors, and a `def mask: u8 = ~0` is 255.
  private comptimeConstant(side: AST.Expr, fail: (at: number, message: string) => null): Extract<ComptimeValue, { kind: 'int' | 'float' | 'bool' }> | null {
    if (this.refusedDefUse(ungrouped(side))) return null
    this.collectDefsIn(side)
    const before = this.errorsReported
    this.inferFloatAnnotations(side)
    for (const annotated of annotationsIn(side)) if (this.evalComptimeExpr(annotated)) this.inferExpr(annotated)
    this.inferConstantCasts(side)
    if (this.errorsReported > before) return null
    const value = this.evalComptimeExpr(side)
    if (value?.kind === 'int' || value?.kind === 'float' || value?.kind === 'bool') return value
    const what = notConstantIn(side)
    return fail(what.span.start, `a comptime condition must be a compile-time constant: ${what.said}`)
  }

  // The saturating constants being given a type (coerce)
  private saturatedCoercing = new WeakSet<AST.Expr>()
  // The type a saturating operation of constants clamps at, where the type
  // its whole constant is given says it (saturatedConstant)
  private saturatingAt = new WeakMap<AST.Expr, ResolvedType>()

  // The saturating operations whose type is being looked at by themselves
  private sizingSaturated = new WeakSet<AST.Expr>()

  evalComptimeExpr(expr: AST.Expr, typed = false): ComptimeValue | null {
    const value = this.comptimeValue(expr, typed)
    const type = typed ? this.exprTypes.get(expr) : undefined
    if (!value || !type) return value
    const held = constantIn(value, type)
    // A quotient that doesn't fit is the least value by -1, which traps.
    const overflows = held.kind === 'int' && value.kind === 'int' && held.value !== value.value
    return overflows && expr.kind === 'BinaryExpr' && expr.op === '/' ? null : held
  }

  // The value a constant has in the type it has been given: the one the
  // program computes. The bare value of a bit pattern (~0 as a u32) is
  // negative, and would pass for small where a length or a bound is checked.
  private constantInType(expr: AST.Expr): ComptimeValue | null {
    const value = this.evalComptimeExpr(expr)
    const type = this.exprTypes.get(expr)
    return value?.kind === 'int' && type ? constantIn(value, type) : value
  }

  private comptimeValue(expr: AST.Expr, typed: boolean): ComptimeValue | null {
    // Handle annotation expression (e.g., 42:u32). An integer it has been
    // checked as is the value that type holds: ~0:u8 is 255. So is a float
    // given a float type: 1.0e-50:f32 is 0, as at run time.
    if (expr.kind === 'AnnotationExpr') {
      let value = this.evalComptimeExpr(expr.expr, typed)
      // A saturating operation is a constant at the type written for it,
      // (250 +| 10):u8, once that type is seen (4.1)
      if (!value && hasSaturating(expr.expr) && !this.exprTypes.has(expr) && !this.sizingSaturated.has(expr)) {
        this.sizingSaturated.add(expr)
        try {
          this.alone(expr)
        } finally {
          this.sizingSaturated.delete(expr)
        }
        value = this.evalComptimeExpr(expr.expr, typed)
      }
      const type = this.exprTypes.get(expr)
      if (typed || !value || !type) return value
      const held = unwrap(type)
      return (value.kind === 'int' && isInteger(held)) || (value.kind === 'float' && isFloat(held)) ? constantIn(value, type) : value
    }

    // Handle literal expression
    if (expr.kind === 'LiteralExpr') {
      const lit = expr.value
      if (lit.kind === 'int') {
        return { kind: 'int', value: lit.value }
      }
      if (lit.kind === 'float') {
        return lit.f32 === undefined ? { kind: 'float', value: lit.value } : { kind: 'float', value: lit.value, f32: lit.f32 }
      }
      if (lit.kind === 'bool') {
        return { kind: 'bool', value: lit.value }
      }
    }

    // Handle group expression
    const grouped = groupedExpr(expr)
    if (grouped) {
      return this.evalComptimeExpr(grouped, typed)
    }

    // Handle unary negation
    if (expr.kind === 'UnaryExpr' && expr.op === '-') {
      const operand = this.evalComptimeExpr(expr.operand, typed)
      // A float that holds an integer is negated as a float: -(0:f32) is -0
      const negated = this.exprTypes.get(expr)
      if (operand?.kind === 'int' && operand.value === 0n && negated && negated.kind !== 'comptime_int' && isFloat(unwrap(negated))) {
        return { kind: 'float', value: -0 }
      }
      if (operand?.kind === 'int') {
        return { kind: 'int', value: -operand.value }
      }
      if (operand?.kind === 'float') {
        return operand.f32 === undefined ? { kind: 'float', value: -operand.value } : { kind: 'float', value: -operand.value, f32: -operand.f32 }
      }
    }

    // Handle bitwise complement
    if (expr.kind === 'UnaryExpr' && expr.op === '~') {
      const operand = this.evalComptimeExpr(expr.operand, typed)
      if (operand?.kind === 'int') {
        // The bits of a typed constant are its type's: ~0:u8 is 255.
        const inner = ungrouped(expr.operand)
        const type = !typed && inner.kind === 'AnnotationExpr' ? this.exprTypes.get(inner) : undefined
        const value: ComptimeValue = { kind: 'int', value: ~operand.value }
        return type && isInteger(unwrap(type)) ? constantIn(value, type) : value
      }
    }

    // Handle binary operations on comptime values
    if (expr.kind === 'BinaryExpr') {
      const left = this.evalComptimeExpr(expr.left, typed)
      const right = this.evalComptimeExpr(expr.right, typed)
      // Two integers divided as floats, where the quotient is a float
      // (1:f32 / 0, 7 / 2 as an f64): infinity or NaN by zero, as when it
      // runs (3.1).
      const quotient = this.exprTypes.get(expr)
      const floatQuotient = expr.op === '/' && quotient !== undefined && quotient.kind !== 'comptime_float' && isFloat(unwrap(quotient))
      if (left?.kind === 'int' && right?.kind === 'int' && !floatQuotient) {
        const l = left.value
        const r = right.value
        // A sum or a product comes out the same whether its operands have
        // wrapped or not; a quotient, a remainder or a right shift doesn't.
        // They take each operand as its type holds it, once it has one:
        // (0 - 1) / 4 as a u32 divides 4294967295, as the program will.
        const held = (operand: AST.Expr, value: bigint): bigint => {
          const type = this.exprTypes.get(operand)
          const constant = type ? constantIn({ kind: 'int', value }, type) : null
          return constant?.kind === 'int' ? constant.value : value
        }
        const divisor = held(expr.right, r)
        switch (expr.op) {
          case '+': return { kind: 'int', value: l + r }
          case '-': return { kind: 'int', value: l - r }
          case '*': return { kind: 'int', value: l * r }
          // A saturating operator clamps at the bounds of its type (4.1),
          // so it has a value once it has a type.
          case '+|':
          case '-|':
          case '*|': {
            // Where nothing inferred it (an array length, a comptime
            // condition), its operands say its type: 250:u8 +| 10 is a u8.
            let type = this.saturatingAt.get(expr) ?? this.exprTypes.get(expr)
            if (!type && !this.sizingSaturated.has(expr)) {
              this.sizingSaturated.add(expr)
              try {
                type = this.alone(expr) ?? undefined
              } finally {
                this.sizingSaturated.delete(expr)
              }
            }
            const bounds = type ? integerBounds(unwrap(type)) : null
            if (!bounds) return null
            const a = held(expr.left, l)
            const b = held(expr.right, r)
            const exact = expr.op === '+|' ? a + b : expr.op === '-|' ? a - b : a * b
            return { kind: 'int', value: exact < bounds.min ? bounds.min : exact > bounds.max ? bounds.max : exact }
          }
          case '/': return divisor !== 0n ? { kind: 'int', value: held(expr.left, l) / divisor } : null
          case '%': return divisor !== 0n ? { kind: 'int', value: held(expr.left, l) % divisor } : null
          case '&': return { kind: 'int', value: l & r }
          case '|': return { kind: 'int', value: l | r }
          case '^': return { kind: 'int', value: l ^ r }
          // A wider shift than any integer type isn't a value worth computing.
          // Once the shift has a type, the count is the one its instruction
          // takes: only the low bits (4.2), so `x >> 32` as a u32 is `x >> 0`.
          // What is proved from the value (a range, an index in bounds) has
          // to hold for the value the program computes.
          case '<<':
          case '>>': {
            // A count past the type's width is refused (4.2): what is proved
            // from the shift is proved from its exact value, saying no more.
            const type = this.exprTypes.get(expr)
            const size = type && unwrap(type).kind === 'primitive' ? byteSize(type) : null
            const width = size !== null && r >= BigInt(size * 8) ? null : shiftWidth(type)
            const count = width ? r & BigInt(width - 1) : r
            if (count < 0n || count > 512n) return null
            return { kind: 'int', value: expr.op === '<<' ? l << count : held(expr.left, l) >> count }
          }
        }
      }
      const number = (v: ComptimeValue | null) => (v?.kind === 'int' || v?.kind === 'float' ? Number(v.value) : null)
      const l = number(left)
      const r = number(right)
      if (l !== null && r !== null && (left?.kind === 'float' || right?.kind === 'float' || floatQuotient)) {
        switch (expr.op) {
          case '+': return { kind: 'float', value: l + r }
          case '-': return { kind: 'float', value: l - r }
          case '*': return { kind: 'float', value: l * r }
          case '/': return { kind: 'float', value: l / r }
        }
      }
    }

    // Handle identifier references to other defs, unless the name is read
    // as a parameter or a binding that has the def's name
    if (expr.kind === 'IdentExpr') {
      const sym = this.readAs.get(expr) ?? this.lookup(expr.name)
      if (sym?.kind === 'def') {
        return sym.value
      }
      // A variant of an enum left out, taken for a number to see whether
      // what is around it is a constant (constantBesidesLeftOut)
      if (this.leftOutValue !== null && this.isLeftOut(expr.name)) return { kind: 'int', value: this.leftOutValue }
    }

    // Handle member access: .len and .wid on pointer-to-array types
    if (expr.kind === 'MemberExpr' && expr.member.kind === 'field') {
      // An array literal's length, [1, 2].len, is the number of its
      // elements, also before the literal is inferred (a def's value)
      if (expr.member.name === 'len') {
        const recorded = this.constants.get(expr)
        if (recorded) return recorded
        const literal = ungrouped(expr.object)
        if ((literal.kind === 'ArrayExpr' || literal.kind === 'RepeatExpr') && this.callsIn(literal)) return null
        if (literal.kind === 'ArrayExpr' && !literal.template) return { kind: 'int', value: BigInt(literal.elements.length) }
        if (literal.kind === 'RepeatExpr') {
          const count = this.comptimeValue(literal.count, false)
          if (count?.kind === 'int' && count.value >= 0n) return count
        }
      }
      const objType = this.exprTypes.get(expr.object)
        ?? (expr.object.kind === 'IdentExpr' ? typeOfSymbol(this.lookup(expr.object.name)) : undefined)
      if (objType) {
        const own = unwrap(objType)
        // The width of a slice's element, also through a pointer to the slice
        const slice = own.kind === 'slice' ? own : own.kind === 'pointer' && unwrap(own.pointee).kind === 'slice' ? unwrap(own.pointee) as SliceRT : null
        if (slice && expr.member.name === 'wid') {
          const ws = byteSize(tableRow(slice) ?? slice.element)
          return ws !== null ? { kind: 'int', value: BigInt(ws) } : null
        }
        const arrType = pointeeArray(own) ?? (own.kind === 'array' ? own : null)
        if (arrType?.sizes) {
          // N, also of a packed *[NxM]T: the number of its rows
          if (expr.member.name === 'len' && typeof arrType.sizes[0] === 'number') {
            return { kind: 'int', value: BigInt(arrType.sizes[0]) }
          }
          if (expr.member.name === 'wid') {
            const elemSize = byteSize(tableRow(objType) ?? arrType.element)
            if (elemSize !== null) return { kind: 'int', value: BigInt(elemSize) }
          }
        }
      }
    }

    // Handle sizeof expression
    if (expr.kind === 'SizeofExpr') {
      const resolvedType = this.resolveType(expr.type)
      const size = byteSize(resolvedType)
      if (size !== null) {
        return { kind: 'int', value: BigInt(size) }
      }
    }

    // A cast (`x as T`, `T(x)`): the operand's value, converted as the cast
    // converts it at run time. A constant wherever one is wanted, once its
    // type is known (a length, a bound, a comptime argument infer theirs).
    const castee = typed || this.exprTypes.has(expr) ? castOperand(expr) : null
    if (castee) {
      const value = this.evalComptimeExpr(castee, true)
      const to = this.exprTypes.get(expr)
      return value && to ? castConstant(value, to) : null
    }

    return null
  }

  collectGlobal(decl: AST.GlobalDecl): void {
    const name = this.patternIdent(decl.pattern)
    if (!name) {
      this.error(decl.pattern.span.start, 'global destructuring is not supported yet')
      return
    }
    // A global is a name the module keeps: _ binds nothing
    if (name === '_') {
      this.error(decl.pattern.span.start, 'a global needs a name: _ binds nothing')
      return
    }
    if (this.takenByGeneric(name, decl.span.start)) return
    if (this.takenByAnother(name, decl.span.start, 'value')) return

    let type: ResolvedType
    if (decl.type) {
      type = this.filledLength(this.resolveType(decl.type), decl.value)
      if (decl.value) {
        // As in checkLetStmt: check the value against the annotation, and take
        // the checked type only when it fills in an inferred size. Otherwise the
        // annotation stands, so `global p: [*]mut i32 = 0` is a pointer, not
        // the literal's i32.
        const resolved = this.checkExpr(decl.value, type)
        if (this.hasInferredSize(type) && this.hasConcreteSize(resolved)) {
          type = resolved
        }
      }
    } else if (decl.value) {
      // As in checkLetStmt: a constant takes its default type, down to its
      // literals, so `global g = 2147483648` is an i64 that can be assigned;
      // a literal that holds slices holds each as a slice of its length.
      const valueType = this.inferExpr(decl.value)
      type = this.concretize(valueType)
      this.settleLiteral(decl.value, type)
      this.typeDefault(decl.value, type, valueType)
    } else {
      this.error(decl.span.start, 'global needs type annotation or initializer')
      type = primitive('i32')
    }

    // A global's value is a constant, and no constant is a plain host
    // reference: a global that holds one is imported from the host. A value
    // refused already (a constant that overflows) is told once.
    const missing = decl.type && !decl.value ? noDefault(type) : null
    if (missing) this.error(decl.span.start, `global '${name}' needs a value: ${missing}, ${noConstant(type)}`)
    if (decl.value && !this.overflowsIn(decl.value) && !this.isConstantInitializer(decl.value)) {
      this.error(decl.value.span.start, `global initializer must be a compile-time constant${noDefault(type) ? `, ${noConstant(type)}` : ''}`)
    }
    const written = decl.type
    const held = type
    type = this.heldByValue(type, (written ?? decl.pattern).span.start, () => (written ? typeText(written) : typeToString(held)))
    this.moduleScope.symbols.set(name, { kind: 'global', type })
    this.types.set(typeKey(decl.pattern.span.start, decl.pattern.kind), type)
    this.recordDefinition(name, decl.pattern.span.start)
  }

  // Whether an expression is a refused value, which a declaration that
  // wants a constant says nothing more of: one inferred to have its error
  // already (a type's name where a value is wanted, 'Point' is a type or
  // 'u32' is a type; a refused operator, -true; a use of a def of one), or a
  // type's name not inferred yet.
  private refusedValue(expr: AST.Expr): boolean {
    let e = ungrouped(expr)
    while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
    // A value read when the program runs (a global, a parameter, a
    // variable) is no constant whatever its type: that is its own error.
    if ((this.exprTypes.get(e) === RECOVERY && !this.readsRunTime(e)) || this.refusedDefUse(e)) return true
    if (e.kind !== 'IdentExpr' || this.variants.has(e)) return false
    const kind = this.lookup(e.name)?.kind
    return kind === 'type' || kind === 'typefunc' || (!kind && PRIMITIVE_NAMES.has(e.name))
  }

  // Whether an expression is no constant whatever its type: it reads a value
  // known only when the program runs (a global, a parameter or a variable,
  // whether or not its type resolved), or holds an if or a match, which are
  // never constants (3.1). The .len or .wid of one that is no slice reads
  // nothing of it: an array's length is known when it is compiled (`p.len`
  // for p: *[N]T, 1.5), and where the array's type did not resolve, that
  // length is refused with it.
  private readsRunTime(expr: AST.Expr): boolean {
    if (holdsNode(expr, (node) => node.kind === 'IfExpr' || node.kind === 'MatchExpr')) return true
    const lengthOnly = (node: { kind?: string }) => {
      if (node.kind !== 'MemberExpr') return false
      const member = (node as AST.MemberExpr)
      if (member.member.kind !== 'field' || (member.member.name !== 'len' && member.member.name !== 'wid')) return false
      const object = this.exprTypes.get(member.object)
      return !object || unwrap(object).kind !== 'slice'
    }
    return unknownNames(expr, [], lengthOnly).some((name) => {
      const kind = this.lookup(name.name)?.kind
      return kind === 'global' || kind === 'local' || kind === 'param'
    })
  }

  // Whether an expression names a variant of an enum left out (declared
  // second under a name another declaration has) that names nothing else:
  // a refused value, the clash its one error (2.9), also where a constant is
  // wanted (an array length, a comptime argument).
  private namesLeftOut(expr: AST.Expr | AST.Type): boolean {
    const names = expr.kind === 'TypeRef' ? [expr.name] : unknownNames(expr).map((n) => n.name)
    return names.some((name) => this.isLeftOut(name))
  }

  // Whether a name is a variant of an enum left out, and names nothing else
  private isLeftOut(name: string): boolean {
    return this.leftOutVariants.has(name) && !this.lookup(name)
  }

  // Whether an expression that names a variant of an enum left out is a
  // constant whatever number the variant stands for: then the variant is its
  // one error; otherwise what else is wrong with it is said as it would be
  // (`B + nofunc()`, `B + x` for a parameter x).
  private constantBesidesLeftOut(expr: AST.Expr): boolean {
    const outer = this.leftOutValue
    try {
      for (const stand of [1n, 2n]) {
        this.leftOutValue = stand
        if (this.evalComptimeExpr(expr) !== null) return true
      }
      return false
    } finally {
      this.leftOutValue = outer
    }
  }

  // The number a variant of an enum left out stands for while
  // constantBesidesLeftOut evaluates around it
  private leftOutValue: bigint | null = null

  // What else is wrong with a value that names a variant of an enum left
  // out, worked out as it is for a constant in its place: its inference says
  // the errors of the rest (`B + true`, as `1 + true`), and dividesByZero sees
  // `B / 0`. The variant itself keeps the refused type.
  private besidesLeftOut<T>(expr: AST.Expr, work: () => T): T {
    if (!this.namesLeftOut(expr)) return work()
    const outer = this.leftOutValue
    this.leftOutValue = 1n
    try {
      return work()
    } finally {
      this.leftOutValue = outer
      for (const name of unknownNames(expr)) if (this.isLeftOut(name.name) && this.exprTypes.has(name)) this.exprTypes.set(name, RECOVERY)
    }
  }

  // Whether an expression is the value of a refused def, put in by the
  // parser where the def's name is written: a refused value, its error said
  // at the def (`def unit: u32 = Point`), and nothing said where it is used.
  private refusedDefUse(expr: AST.Expr | AST.Type): boolean {
    const at = expr.span.start % INSTANCE_STRIDE
    const decl = this.defUseAt.get(at)
    return decl !== undefined && this.refusedDefs.get(decl) === expr.span.end - expr.span.start
  }

  // A wasm global starts as a constant, so its initializer has to be one: a
  // number or bool the compiler can work out, the address of data or of a
  // function, or a tuple, struct or array of those, which is one wasm global
  // for each. Each value goes to codegen, which emits it where the
  // expression as written would need an instruction (1 + 1, a literal that
  // widens, a cast that narrows).
  private isConstantInitializer(expr: AST.Expr): boolean {
    // Parentheses are their value, which widens either inside them
    // (`(sizeof(u32))` for a u64) or as a whole (`(sizeof(u32) + 1)`): it is
    // recorded on both, and codegen takes the first that is constants.
    const inner = groupedExpr(expr)
    if (inner && !this.isConstantInitializer(inner)) return false
    // A refused value has its error
    if (!inner && this.refusedValue(expr)) return true
    const value = this.evalComptimeExpr(expr, true)
    if (value) {
      this.constants.set(expr, value)
      return true
    }
    if (inner) return true
    // An address cast to another pointer type or to a 32-bit integer is the
    // same i32, so the same constant.
    const castee = castOperand(expr)
    if (castee) {
      return holdsAddress(this.exprTypes.get(expr)) && holdsAddress(this.exprTypes.get(castee))
        && this.isConstantInitializer(castee)
    }
    switch (expr.kind) {
      case 'AnnotationExpr':
      case 'GroupExpr':
        return this.isConstantInitializer(expr.expr)
      case 'TupleExpr':
        return expr.elements.every(e => e.value !== null && this.isConstantInitializer(e.value))
      case 'CallExpr': {
        // A variant's constructor of constants: each of its values, as codegen
        // puts each in its slot (a payload of one value is no value of its own)
        const payload = this.payloads.get(expr)
        if (payload) return payload.elements.every(e => e.value !== null && this.isConstantInitializer(e.value))
        // A struct constructor of constants.
        const built = this.calls.get(expr)
        if (built?.kind === 'TupleExpr') return this.isConstantInitializer(built)
        return expr.callee.kind === 'IdentExpr' && this.lookup(expr.callee.name)?.kind === 'type'
          && expr.args.every(a => a.value !== null && this.isConstantInitializer(a.value))
      }
      case 'IdentExpr':
        // A function's index, or a unit variant
        return this.lookup(expr.name)?.kind === 'func' || this.variants.has(expr)
      case 'SizeofDataExpr':
        // Known once the data is laid out, before any global is (#218)
        return true
      case 'ArrayExpr':
      case 'RepeatExpr':
        // An array behind a pointer or a slice lives in the data section,
        // like a string. One held in registers is its elements.
        if (expr.dataId !== undefined) return true
        return (expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]).every(e => this.isConstantInitializer(e))
      default:
        // A string lives in the data section.
        return this.isDataLiteralExpr(expr)
    }
  }

  // === Second Pass: Check Declarations ===

  checkDeclaration(decl: AST.Declaration): void {
    switch (decl.kind) {
      case 'ExportDecl':
        if (decl.item.kind === 'FuncDecl') {
          if (isGenericDecl(decl.item)) {
            this.skipGenericBody(decl.item)
            break
          }
          this.warnManyPointerParams(decl.item)
          this.checkFuncBody(decl.item)
        }
        break
      case 'FuncDecl':
        if (isGenericDecl(decl)) this.skipGenericBody(decl)
        else this.checkFuncBody(decl)
        break
      case 'TestDecl':
        if (this.options.includeTests !== false) this.checkTestDecl(decl)
        break
      default:
        break
    }
  }

  checkTestDecl(decl: AST.TestDecl, group: { name: string; scope: Scope; vars: Set<string> } | null = null): void {
    // A test nested in a group sees what the group declares, and not its
    // variables: the group's statements are never run (12.3, N36).
    const around: Scope = group
      ? { parent: group.scope.parent, symbols: new Map([...group.scope.symbols].filter(([name]) => !group.vars.has(name))), cut: { group: group.name, names: group.vars } }
      : this.currentScope
    const testScope: Scope = { parent: around, symbols: new Map(), func: true }
    const prevScope = this.currentScope
    this.currentScope = testScope
    const prevVariables = this.variables
    this.variables = new Map()
    // The test's function is named in the output by its place among the
    // module's tests, __test<n>, and what it declares under that name
    // (testIds, emitTestDecl)
    const id = this.testIdOf.get(decl) ?? '__test'
    const isGroup = decl.children.some((item) => item.kind === 'TestDecl')
    // A test without a name is never run (#220)
    if (decl.name === null) this.error(decl.span.start, `a test needs a name: test "what it checks" { ... }`)
    // Messages, hover and an instance's label name what it declares under
    // the test as the test runner names it, its groups' names and its own,
    // written as a string is: test "t".helper, test "g > t".helper, and
    // `test` alone for one without a name (12.5), not by __test<n>. An
    // empty name is a name, written `test ""` (refused, 12.6).
    const names = [...this.openTests, decl].flatMap((t) => (t.name !== null ? [t.name] : []))
    const shown = names.length > 0 ? `test ${spellString(names.join(' > '))}` : 'test'
    const frame = {
      kind: 'test' as const, shown, path: id, shownPath: shown,
      owner: decl, signature: null, body: decl.children, nested: null, instance: null, inTest: true,
    }
    this.openTests.push(decl)
    try {
      this.inFrame(frame, false, () => this.checkTestItems(decl, testScope, id, shown, isGroup))
    } finally {
      this.openTests.pop()
    }
    this.currentScope = prevScope
    this.settleLiterals()
    // A test of statements is a function of its own (nested tests and the
    // functions it declares are theirs).
    const stmts = decl.children.filter((item): item is AST.Statement => STATEMENT_KINDS.has(item.kind))
    this.checkSize(`test "${decl.name ?? ''}"`, decl.span, stmts)
    this.variables = prevVariables
  }

  private checkTestItems(decl: AST.TestDecl, testScope: Scope, id: string, shown: string, isGroup: boolean): void {
    // The variables of a group, which its nested tests cannot use
    const groupVars = () => {
      const vars = new Set<string>()
      for (const [name, sym] of testScope.symbols) if (this.varInfo.has(sym)) vars.add(name)
      return vars
    }
    let stray = false
    // The functions at its top are the nested functions of a block (N5):
    // seen from the first of them to the end of the test, with the tests
    // nested in it, and calling each other in any order. A group's cannot
    // use its variables, since its statements never run (12.3): such a
    // function is taken to capture nothing, so its calls say nothing more.
    const funcs = nestedGroup(decl.children.filter((item): item is AST.FuncDecl => item.kind === 'FuncDecl'))
    for (const item of funcs) this.groups.set(item, funcs)
    for (const item of decl.children) {
      switch (item.kind) {
        case 'TestDecl':
          this.checkTestDecl(item, { name: this.groupShown(decl), scope: testScope, vars: groupVars() })
          break
        case 'ImportDecl':
          this.collectImport(item, true)
          // A function imported from the host is named under the test, as a
          // nested function of the test is: what an instance given it calls
          // (N37), which the test build maps to the import (programToWat).
          // One from another module is that module's (testOrigins).
          for (const imported of item.items) {
            if (imported.item.kind !== 'ImportFunc') continue
            const sym = this.funcSyms.get(imported.item)
            const name = callableName(imported)
            if (sym?.kind === 'func' && sym.host) this.testFuncNames.set(sym, { name: `${id}.${name}`, shown: `${shown}.${name}` })
          }
          break
        case 'FuncDecl':
          if (isGroup && item === funcs[0]) {
            for (const f of funcs) {
              for (const [v, offsets] of this.captureUses(f).named) {
                const name = this.varById.get(v)?.v.name
                if (name !== undefined) for (const at of offsets) this.error(at, `'${name}' is a variable of ${this.groupShown(decl)}, whose statements are never run (12.3): a function declared at its top cannot use it`)
              }
            }
          }
          this.checkNestedDecl(item)
          if (isGroup && item === funcs[0]) {
            for (const f of funcs) {
              const nested = this.nestedFuncs.get(f)
              if (nested) {
                nested.captures = []
                nested.writes = []
              }
            }
          }
          break
        case 'TypeFuncDecl':
          this.checkNestedDecl(item)
          break
        case 'DataDecl':
          this.collectData(item)
          break
        case 'DefDecl':
          this.collectDef(item)
          break
        default:
          // A group runs only its tests (#220): said at its first statement
          if (isGroup && !stray) {
            stray = true
            this.error(item.span.start, `a test that holds tests runs only them: move this statement into a test of its own`)
          }
          this.checkStmt(item)
          break
      }
    }
  }

  // A group as messages name it, being checked (the last of openTests): by
  // its groups' names and its own, as the test runner names a test and
  // written as a string is, `the group "shapes > rectangles"`, or as a group
  // without a name, in the groups around it
  private groupShown(decl: AST.TestDecl): string {
    const names = this.openTests.flatMap((t) => (t.name !== null ? [t.name] : []))
    if (decl.name !== null) return `the group ${spellString(names.join(' > '))}`
    return names.length > 0 ? `a group without a name in ${spellString(names.join(' > '))}` : 'a group without a name'
  }

  // A many-pointer is refused where it's written through; memcpy may read from one.
  private checkMemOpPtr(expr: AST.Expr, context: string, allowManyPointer = false, written = false): ResolvedType {
    const type = this.inferExpr(expr)
    // A refused value has its error, and so has a pointer to a type that
    // did not resolve, which may or may not be an array. A pointer to an
    // array of one, or a slice of one, is still checked as a pointer: its
    // bounds and whether it is mutable do not depend on what it holds.
    if (type === RECOVERY || pointsToRefused(type)) return type
    const u = unwrap(type)
    const arr = pointeeArray(u)
    if (arr) {
      if (arr.sizes === null && !allowManyPointer) {
        this.error(expr.span.start, `${context}: many-pointer has no bounds — use a sized pointer for safe memory operations`)
      }
      // The destination is written, as through an index: it has to be *mut.
      if (written && (u.kind !== 'pointer' || !u.mutable)) {
        this.error(expr.span.start, `${context}: cannot write through const pointer ${typeToString(type)} — use *mut for mutable access`)
      }
      // A string literal gets its bytes in the data section when it's checked
      // against the type it's used at, as the argument of a function is. So
      // does one in an arm of an `if` or a `match`. Parentheses around the
      // operand change nothing.
      const value = ungrouped(expr)
      if (value.kind === 'LiteralExpr' || value.kind === 'IfExpr' || value.kind === 'MatchExpr') this.checkExpr(value, type)
      return type
    }
    this.error(expr.span.start, `${context}: expected *[N]T, got ${typeToString(type)}`)
    return type
  }

  private checkMemOpBounds(ptrExpr: AST.Expr, lenExpr: AST.Expr, op: string): void {
    // Find buffer size from the dest pointer type
    let srcExpr = ptrExpr
    if (srcExpr.kind === 'CastExpr') srcExpr = srcExpr.expr
    if (srcExpr.kind === 'MemberExpr' && srcExpr.member.kind === 'type') srcExpr = srcExpr.object

    const srcType = this.exprTypes.get(srcExpr)
    // Elements of a type that did not resolve have no size.
    if (!srcType || unresolved(srcType)) return

    const arrType = pointeeArray(srcType)
    if (!arrType?.sizes || !arrType.sizes.every(s => typeof s === 'number')) return

    const totalCount = totalElements(arrType.sizes)
    if (totalCount === null) return
    // A table's elements are its row pointers (2.5): those are its bytes.
    const row = tableRow(srcType)
    const elemSize = byteSize(row ?? arrType.element)
    if (elemSize === null) return
    const bufferSize = totalCount * elemSize

    // A length counted in rows (n * sizeof(T) for a T that is a fixed array)
    // is past a table's bytes: the note says why, and what to write instead.
    const advice = ptrExpr.span.start >= INSTANCE_STRIDE ? rowsAdvice(row?.pointee ?? arrType)
      : 'copy the rows one by one, as the arrays they are'
    const notes = row
      ? [{ offset: ptrExpr.span.start, message: `a ${typeToString(srcType)} is a table of ${totalCount} pointers to rows, which lie apart (reference 2.5): ${advice}` }]
      : undefined

    // Length must be a comptime constant to verify bounds
    const len = this.constantInType(lenExpr)
    // A ranged length whose largest value fits is verified as well (#237)
    const lenType = this.exprTypes.get(lenExpr)
    const ranged = lenType ? unwrap(lenType) : null
    if ((!len || len.kind !== 'int') && ranged?.kind === 'primitive' && ranged.max !== undefined && ranged.max - 1 <= bufferSize) return
    if (!len || len.kind !== 'int') {
      this.warn(lenExpr.span.start, `${op} length is not a compile-time constant — cannot verify bounds (buffer is ${bufferSize} bytes)`, notes)
      return
    }

    if (Number(len.value) > bufferSize) {
      this.error(lenExpr.span.start, `${op} length ${len.value} exceeds buffer size ${bufferSize} bytes`, notes)
    }
  }

  private isManyPointer(t: ResolvedType): boolean {
    return t.kind === 'pointer' && t.pointee.kind === 'array' && t.pointee.sizes === null
  }

  private warnManyPointerParams(decl: AST.FuncDecl): void {
    if (decl.signature.input.kind !== 'CompositeType') return
    for (const field of decl.signature.input.fields) {
      if (!field.ident) continue
      // As the signature resolves it: a length there that names a parameter
      // is the error it is there, and nothing more here
      const type = this.inSignature(decl.signature, () => this.resolveType(field.type))
      if (this.isManyPointer(type)) {
        const inner = type as PointerRT
        const mut = inner.mutable ? 'mut ' : ''
        const elem = typeToString(inner.pointee.kind === 'array' ? inner.pointee.element : inner.pointee)
        this.warn(field.span.start, `exported function parameter '${field.ident}' uses [*] many-pointer — consider []${mut}${elem} slice for a safe API`)
      }
    }
  }

  // `nested`: a function declared in a body, checked where it stands with
  // the scope there around it (N1, N10). `path`: the name the output gives a
  // function of a test (see FuncFrame.path).
  checkFuncBody(decl: AST.FuncDecl, nested: NestedFunc | null = null, path?: string): void {
    const inst = !nested && this.currentInstance?.decl === decl ? this.currentInstance : null
    const shownName = inst ? inst.of.ident : decl.ident
    const frame = {
      kind: nested ? ('nested' as const) : ('func' as const),
      shown: `'${shownName ?? 'anonymous'}'`,
      path: nested?.path ?? path ?? inst?.name ?? this.funcNames.get(decl) ?? decl.ident ?? 'anonymous',
      // A function of a test is shown under it, as what it declares is
      // (test "t".helper.inner), and an instance by its label, as messages
      // name it (apply(f = test "t".plus))
      shownPath: nested?.shown ?? inst?.label ?? (path !== undefined && this.frame ? `${this.frame.shownPath}.${shownName ?? 'anonymous'}` : shownName ?? 'anonymous'),
      owner: decl, signature: decl.signature, body: decl.body, nested, instance: inst,
      // A function a test declares is "inside a test" in what it is told
      inTest: this.frame?.inTest ?? false,
    }
    // A nested function is a function of its own: what is open around it
    // is not open in it (N25, N26). The narrowings stay (N18).
    const prevLoop = this.loopDepth
    const prevDefer = this.deferLoopDepth
    const prevResults = this.resultsInOrder
    const prevTail = this.namedTail
    const prevIfLet = this.insideIfLetCondition
    const prevWriting = this.writingTo
    if (nested) {
      this.loopDepth = 0
      this.deferLoopDepth = null
      this.resultsInOrder = null
      this.namedTail = null
      this.insideIfLetCondition = false
      this.writingTo = null
    }
    try {
      this.inFrame(frame, nested !== null, () => this.checkFuncBodyIn(decl, inst, nested !== null))
    } finally {
      this.loopDepth = prevLoop
      this.deferLoopDepth = prevDefer
      this.resultsInOrder = prevResults
      this.namedTail = prevTail
      this.insideIfLetCondition = prevIfLet
      this.writingTo = prevWriting
    }
  }

  private checkFuncBodyIn(decl: AST.FuncDecl, inst: Instance | null, nested: boolean): void {
    const prevVariables = this.variables
    this.variables = new Map()
    // Create function scope with params and named returns
    const funcScope: Scope = { parent: this.currentScope, symbols: new Map(), func: true }

    // Add parameters and named returns to scope
    const values = inst ? genericParams(inst.of).filter(isValueParam).map((p) => p.ident as string) : []
    this.inSignature(decl.signature, () => {
      this.bindFields(decl.signature.input, funcScope, 'param')
      this.bindFields(decl.signature.output, funcScope, 'return')
    }, values)
    if (inst) {
      this.bindComptimeFuncs(inst, funcScope)
      this.bindComptimeValues(inst, funcScope)
    }

    // Check body
    const prevScope = this.currentScope
    const prevReturnType = this.currentReturnType
    this.currentScope = funcScope
    // `-> (u32)` lists one result, as `-> (q: i32, r: i32)` lists two.
    const output = decl.signature.output
    const results = output.kind === 'CompositeType' ? tuple(this.typeToFields(output, true)) : this.resolveHeld(output)
    // What follows `->` is a list of results only where it is written in
    // parentheses. An instance's `-> T` is one result, also when T is bound
    // to a tuple or a struct: it is held as the list of that one, so that
    // its fields are not taken for the function's results below.
    const oneTuple = decl.signature.output.kind === 'BoundType' && results.kind === 'tuple'
    this.currentReturnType = oneTuple ? tuple([field(null, results)]) : results
    if (decl.body.kind === 'Block') {
      const named = output.kind === 'CompositeType' && output.fields.some(f => f.ident)
      // With named results, a trailing expression with a value supplies them.
      const tail = named ? decl.body.stmts.at(-1) : undefined
      // A tuple literal with names among its elements fills the results of
      // those names, as it gives a struct its fields, also where it is the
      // value of a branch of an if or a match. Such a value is checked
      // against the results where it stands, as an expression body is, and
      // a branch whose value is no such literal fills them in order.
      const results = unwrap(this.returnValueType())
      const byName = tail?.kind === 'ExpressionStmt' && givesNamedLiteral(tail.expr) && results.kind === 'tuple'
      const prevTail = this.namedTail
      this.namedTail = byName ? { expr: tail.expr, results: tuple(results.fields) } : null
      this.checkBody(decl.body, named)
      this.namedTail = prevTail
      const tailType = tail?.kind === 'ExpressionStmt' ? this.exprTypes.get(tail.expr) : undefined
      if (!byName && tail?.kind === 'ExpressionStmt' && tailType && tailType.kind !== 'void' && !(tailType.kind === 'tuple' && tailType.fields.length === 0)) {
        this.coerce(tail.expr, tailType, this.resultsFilledBy(tailType))
      }
      if (tail?.kind === 'ExpressionStmt') this.halfValued(tail.expr)
      // A block body with unnamed results has to return on every path: there
      // are no named locals to return when it falls off the end.
      const resultType = this.currentReturnType
      const hasResult = resultType.kind !== 'void' && !(resultType.kind === 'tuple' && resultType.fields.length === 0)
      if (!named && hasResult && !blockTerminates(decl.body.stmts, this.exhaustive)) {
        // The name the user wrote, not max<u32>: the message is followed by
        // the instance anyway.
        const name = inst ? inst.of.ident : decl.ident
        this.error(decl.span.start, `function '${name ?? 'anonymous'}' can reach its end without returning a value`)
      }
    } else {
      // An expression body supplies the results as a trailing value does:
      // several named ones are filled in order, whatever the value's own
      // fields are called. checkExpr knows the value by this copy of them.
      const results = this.returnValueType()
      // Several results, named or not, are filled by position (#205)
      const named = results.kind === 'tuple' && (results.fields.some(f => f.name) || results.fields.length > 1)
      const prevResults = this.resultsInOrder
      this.resultsInOrder = named ? tuple(results.fields) : null
      this.checkExpr(decl.body.expr, this.resultsInOrder ?? results)
      this.resultsInOrder = prevResults
    }
    this.currentScope = prevScope
    this.currentReturnType = prevReturnType
    // The literals of a nested function are the outermost function's to
    // settle, at its end (they are in its body).
    if (!nested) this.settleLiterals()
    const name = inst ? inst.of.ident : decl.ident
    this.checkSize(`function '${name ?? 'anonymous'}'`, decl.span, decl.body.kind === 'Block' ? decl.body.stmts : decl.body.expr)
    this.variables = prevVariables
  }

  // A body with named results that ends in an if or a match of which one
  // branch ends in a value and another neither in a value nor in an exit
  // would drop the value silently: refused at that branch (#211).
  private halfValued(written: AST.Expr): void {
    const expr = ungrouped(written)
    const branches: (AST.FuncBody | AST.Expr)[] = expr.kind === 'IfExpr' && expr.else_
      ? [expr.thenBranch, ...expr.elifs.map((e) => e.thenBranch), expr.else_]
      : expr.kind === 'MatchExpr' && !expr.comptimeIf ? expr.arms.map((a) => a.body) : []
    if (branches.length === 0) return
    const valued = (type: ResolvedType | undefined) => !!type && type.kind !== 'void' && !(type.kind === 'tuple' && type.fields.length === 0)
    const kinds = branches.map((b): 'value' | 'exit' | 'none' => {
      if (b.kind === 'ArrowBody') return valued(this.exprTypes.get(b.expr)) ? 'value' : 'none'
      if (b.kind !== 'Block') return valued(this.exprTypes.get(b)) ? 'value' : 'none'
      if (blockTerminates(b.stmts, this.exhaustive)) return 'exit'
      const last = b.stmts.at(-1)
      return last?.kind === 'ExpressionStmt' && valued(this.exprTypes.get(last.expr)) ? 'value' : 'none'
    })
    if (!kinds.includes('value')) return
    branches.forEach((b, i) => {
      if (kinds[i] === 'none') this.error(b.span.start, `this branch ends in no value, while another gives the results one, which would be dropped: end it in a value too, or make the last statement no value`)
    })
  }

  // The type a returned value is checked against: for a single named result
  // like (ptr: u32), the type inside.
  private returnValueType(): ResolvedType {
    const type = this.currentReturnType ?? VOID
    return type.kind === 'tuple' && type.fields.length === 1 ? type.fields[0].type : type
  }

  // The type a trailing value has to have to supply the named results. It
  // fills them in order, as `let a, b = f()` binds by position, so the names
  // of its own fields don't matter: the expected type takes them over.
  private resultsFilledBy(valueType: ResolvedType): ResolvedType {
    const results = this.returnValueType()
    const value = unwrap(valueType)
    if (results.kind !== 'tuple' || value.kind !== 'tuple' || value.fields.length !== results.fields.length) return results
    return tuple(results.fields.map((f, i) => ({ ...value.fields[i], type: f.type })))
  }

  private bindFields(type: AST.Type, scope: Scope, kind: 'param' | 'return'): void {
    // Only CompositeType can have named fields
    if (type.kind !== 'CompositeType') return
    for (const field of type.fields) {
      if (field.ident) {
        const resolvedType = this.resolveHeld(field.type)
        const sym: Symbol = { kind, type: resolvedType }
        const param = kind === 'return' ? scope.symbols.get(field.ident) : undefined
        // A result named like a parameter is that parameter, so it has the
        // parameter's type: with another one it could hold neither.
        if (param?.kind === 'param' && !typeEquals(unwrap(param.type), unwrap(resolvedType))) {
          this.error(field.span.start, `result '${field.ident}' is the parameter '${field.ident}', so it has its type: ${typeToString(param.type)}, not ${typeToString(resolvedType)}`)
        }
        // A named result starts with a default, which a plain host
        // reference has none of.
        const missing = kind === 'return' && param?.kind !== 'param' ? noDefault(resolvedType) : null
        if (missing) this.error(field.span.start, `result '${field.ident}' cannot start with a default: ${missing}; return the value instead`)
        // Refused a def's name (signatureNameErrors), it is what the def is for a
        // later clash with the name, which is told the def's place (3.3)
        const def = param?.kind === 'param' ? null : this.defNamedField(field)
        if (def?.sym) this.clashed(sym, def.sym, true)
        else if (def) this.firstText.set(sym, def.where)
        // A nested function's own names hide nothing it could use (N9):
        // what is looked up here is what is seen where it is declared. One
        // refused a def's name, there or in a function around it, is told
        // that once.
        if (this.frame?.kind === 'nested' && param?.kind !== 'param' && !def) {
          const outer = this.lookup(field.ident)
          const taken = outer && this.capturableKind(outer)
          if (taken && outer && taken !== 'a def') this.error(field.span.start, `'${field.ident}' is already declared: a ${kind === 'param' ? 'parameter' : 'result'} of a nested function cannot reuse the name of ${taken}${this.declaredFirst(field.ident, outer)}`)
        }
        scope.symbols.set(field.ident, sym)
        this.registerVar(sym, field.ident, field.span.start, param?.kind === 'param' ? param : undefined)
        this.types.set(typeKey(field.span.start, field.kind), resolvedType)
        this.recordDefinition(field.ident, field.span.start, sym)
        if (param?.kind !== 'param') this.noteVariable(field.span.start, field.ident, resolvedType, kind)
        if (param?.kind === 'param') this.recordInOut(param, sym)
      }
    }
  }

  // A result named like a parameter is that parameter, `acc` in
  // `func round(acc: u64, v: u64) -> (acc: u64)`: one local, holding the
  // argument and then the result. For the editor it is one name, defined
  // where the result is (as meta shows it), and the parameter's name is a use
  // of it: a rename from either one renames both and every use.
  private recordInOut(param: Symbol, result: Symbol): void {
    const at = this.localDefs.get(param)
    const def = this.localDefs.get(result)
    if (at === undefined || def === undefined) return
    this.localDefs.delete(param)
    this.references.delete(at)
    this.references.get(def)?.push(at)
    this.symbolRefs.set(at, def)
  }

  checkBody(body: AST.FuncBody, tailValueUsed = false): void {
    if (body.kind === 'Block') {
      this.inBlock(body.stmts, () => this.checkStmts(body.stmts, tailValueUsed))
    } else {
      this.inferExpr(body.expr)
    }
  }

  // valueUsed: the statement is the last of a block whose value something takes.
  checkStmt(stmt: AST.Statement, valueUsed = false): void {
    switch (stmt.kind) {
      case 'FuncDecl':
      case 'TypeFuncDecl':
        this.checkNestedDecl(stmt)
        break
      case 'LetStmt':
        this.checkLetStmt(stmt)
        break
      case 'SetStmt':
        this.checkSetStmt(stmt)
        break
      case 'ExpressionStmt':
        if (valueUsed) this.statementExprs.delete(stmt.expr)
        else this.statementExprs.add(stmt.expr)
        if (valueUsed && this.namedTail?.expr === stmt.expr) {
          // The trailing value of a body that gives the named results by
          // name: checked against them (see checkFuncBody).
          const prevResults = this.resultsInOrder
          this.resultsInOrder = this.namedTail.results
          this.checkExpr(stmt.expr, this.namedTail.results)
          this.resultsInOrder = prevResults
        } else this.inferExpr(stmt.expr)
        break
      case 'DeferStmt': {
        const prev = this.deferLoopDepth
        this.deferLoopDepth = this.loopDepth
        this.deferDepth++
        try {
          this.statementExprs.add(stmt.expr)
          this.inferExpr(stmt.expr)
        } finally {
          this.deferLoopDepth = prev
          this.deferDepth--
        }
        break
      }
      case 'ReturnStmt':
        if (this.deferLoopDepth !== null) {
          this.error(stmt.span.start, `cannot return from inside a deferred expression`)
        }
        if (stmt.value) {
          // A test's statements are a function's with no result (12.1)
          const checkType = this.currentReturnType ? this.returnValueType() : tuple([])
          if (checkType && checkType.kind !== 'void') {
            // `return value` fills several results by position, as a
            // trailing value does (#210)
            const ordered = checkType.kind === 'tuple' && checkType.fields.length > 1 ? tuple(checkType.fields) : null
            const prevResults = this.resultsInOrder
            this.resultsInOrder = ordered
            try {
              this.checkExpr(stmt.value, ordered ?? checkType)
            } finally {
              this.resultsInOrder = prevResults
            }
          } else {
            this.inferExpr(stmt.value)
          }
        } else {
          // A bare return hands back the named results as they are set. With
          // an unnamed result there is nothing for it to return.
          const type = this.currentReturnType
          const named = type?.kind === 'tuple' && type.fields.some(f => f.name)
          const hasResult = type && type.kind !== 'void' && !(type.kind === 'tuple' && type.fields.length === 0)
          if (type && hasResult && !named) {
            this.error(stmt.span.start, `return needs a value: the function returns ${typeToString(type)}`)
          }
        }
        if (stmt.when) this.checkCondition(stmt.when)
        break
      case 'AssignmentStmt': {
        if (stmt.target.kind === 'SliceExpr') {
          this.checkRangeAssignment(stmt.target, stmt.op, stmt.value)
          break
        }
        // Only a variable holds a value that can be replaced: a def or a
        // data block is a constant, and a function is code.
        const named = stmt.target.kind === 'IdentExpr' ? this.lookup(stmt.target.name) : undefined
        if (stmt.target.kind === 'IdentExpr' && named && !isVariable(named)) {
          this.error(stmt.target.span.start, `cannot assign to '${declaredName(stmt.target.name)}': ${notAVariable(named)}`)
          this.inferExpr(stmt.value)
          break
        }
        let targetType: ResolvedType | undefined
        if (stmt.target.kind === 'IdentExpr' || stmt.target.kind === 'MemberExpr' || stmt.target.kind === 'IndexExpr') {
          // The element written to, also where a field of it is (s[i].x = v).
          let written: AST.Expr = stmt.target
          while (written.kind === 'MemberExpr' && written.member.kind === 'field') written = written.object
          this.writingTo = written.kind === 'IndexExpr' ? written : null
          const root = targetRoot(stmt.target)
          const rootSym = root && this.lookup(root.name)
          if (root && rootSym && isVariable(rootSym) && assignsItsRoot(stmt.target, rootSym.type)) {
            this.assignedRoots.add(root)
            if (isLoopVariable(rootSym)) {
              this.error(stmt.target.span.start, `cannot assign to '${root.name}': ${READ_ONLY_LOOP}`)
              this.writingTo = null
              this.inferExpr(stmt.target)
              this.inferExpr(stmt.value)
              break
            }
          }
          targetType = this.inferExpr(stmt.target)
          // A global the host gives is read-only, and so is each part of it
          // held in registers (a field, an element).
          const imported = this.hostGlobalWritten(stmt.target)
          if (imported) {
            this.error(stmt.target.span.start, `cannot assign to '${imported}': ${READ_ONLY_IMPORT}`)
            this.writingTo = null
            this.inferExpr(stmt.value)
            break
          }
        }
        // p.u32 is p itself, seen as a pointer to u32 values: it loads nothing,
        // so there is no place behind it to store to. The place is p.u32[0].
        if (stmt.target.kind === 'MemberExpr' && stmt.target.member.kind === 'type') {
          const pun = typeToString(this.resolveType(stmt.target.member.type))
          // A pointer to a type that did not resolve is a pointer all the
          // same: the pun is it as a many-pointer, as on any other.
          const object = this.exprTypes.get(stmt.target.object)
          const of = object && unwrap(object)
          const shown = targetType && unwrap(targetType).kind === 'pointer' ? typeToString(targetType)
            : of?.kind === 'pointer' && unresolved(of) ? `[*]${of.mutable ? 'mut ' : ''}${pun}`
            : null
          // A view of a value in registers was refused already
          if (shown || targetType !== RECOVERY) {
            this.error(stmt.span.start, shown
              ? `cannot assign to .${pun}: it is the pointer as ${shown}, not the ${pun} it points at — write .${pun}[0] = value to store one`
              : `cannot assign to .${pun}: a type pun is not a place a value can be stored to`)
          }
          this.writingTo = null
          this.inferExpr(stmt.value)
          break
        }
        // An element is written only where its index is known to be in range
        // (4.7): one that isn't is read as an optional, which is no place to
        // store to. Its address is the element written through a check.
        if (stmt.target.kind === 'IndexExpr' && this.unproven.has(stmt.target)) {
          this.unprovenWrite(stmt.target)
          if (targetType) targetType = unwrapOptional(unwrap(targetType))
        }
        // (checkMutability looks at the target again: still the write.)
        this.checkMutability(stmt.target, stmt.span.start)
        this.writingTo = null
        if (targetType && stmt.op === '=') {
          this.checkExpr(stmt.value, targetType)
        } else if (targetType) {
          this.checkCompoundAssignment(stmt, targetType)
        } else {
          this.inferExpr(stmt.value)
        }
        break
      }
      case 'WhileStmt':
        this.checkCondition(stmt.condition)
        this.checkLoopBody(stmt.body)
        break
      case 'LoopStmt':
        this.checkLoopBody(stmt.body)
        break
      case 'ForStmt': {
        // A fixed array in memory is looped over where it is there, as a
        // *[N]T: one in registers is no loop's.
        const iterated = this.reachInPlace(stmt.iterable, this.inferExpr(stmt.iterable))
        const iterableType = unwrap(this.resolvedFirst(stmt.iterable.span.start, iterated, 'iterate over'))
        // Determine element type from iterable
        let elemType: ResolvedType = primitive('u32') // default: unsigned index
        // The index of an element loop: a u32#N over a *[N]T (#230), which
        // it always is, as a loop's variables are read-only (#232)
        let indexType: ResolvedType = primitive('u32')
        const pointee = iterableType.kind === 'pointer' ? unwrap(iterableType.pointee) : null
        const count = iterableType.kind === 'comptime_int' || iterableType.kind === 'primitive'
        if (count && stmt.binding.index) {
          this.error(stmt.binding.span.start, `a count loop has one variable: for ${stmt.binding.value} in n counts, and an index is for an element loop over an array or slice`)
        }
        if (iterableType.kind === 'comptime_int') {
          // A count of several values (if c { 2 } else { 3 }) is below the largest.
          const most = iterableType.values ? iterableType.values.reduce((a, b) => (b > a ? b : a)) : iterableType.value
          const rangeMax = Number(most)
          elemType = primitive('u32', rangeMax > 0 ? rangeMax : undefined)
          // The variable counts up to the count as a u32, so a constant count
          // is one, not a constant of its default type: 3000000000 is no i64
          // here, and 5000000000 is no count.
          if (iterableType.value >= 0n) this.coerce(stmt.iterable, iterableType, primitive('u32'))
        } else if (iterableType.kind === 'slice') {
          elemType = this.rowOf(iterableType) ?? iterableType.element
        } else if (pointee?.kind === 'array' && pointee.sizes?.length === 1 && typeof pointee.sizes[0] === 'number') {
          elemType = this.rowOf(iterableType) ?? pointee.element
          if (pointee.sizes[0] > 0) indexType = primitive('u32', pointee.sizes[0])
        } else if (iterableType.kind === 'pointer' && pointee?.kind === 'array' && pointee.sizes !== null && pointee.sizes.length > 1 && pointee.sizes.every((s) => typeof s === 'number')) {
          // A packed *[NxM]T is walked by its rows, each the *[M]T that p[i]
          // is (#215).
          elemType = pointer(array(pointee.element, pointee.sizes.slice(1)), iterableType.mutable)
          if ((pointee.sizes[0] as number) > 0) indexType = primitive('u32', pointee.sizes[0] as number)
        } else if (iterableType.kind === 'primitive' && isInteger(iterableType) && (byteSize(iterableType) ?? 8) <= 4) {
          // A typed constant count (p.len, sizeof(T), 7:u32) is a constant
          // count; a ranged one is below the count's largest value (#231).
          const known = this.evalComptimeExpr(stmt.iterable, true)
          const most = known?.kind === 'int' ? known.value : iterableType.max !== undefined ? BigInt(iterableType.max - 1) : 0n
          if (most > 0n && most <= 0xFFFFFFFFn) elemType = primitive('u32', Number(most))
        } else if (iterableType.kind !== 'primitive') {
          // An array held in registers, in a variable or written out where it
          // is looped over; its variable is of its element type all the same,
          // so the body says nothing more of it.
          const element = iterableType.kind === 'array' || iterableType.kind === 'comptime_array' ? iterableType.element : null
          this.error(stmt.iterable.span.start, element && hostIn(element)
            ? `cannot iterate over ${typeToString(iterableType)}: an array held in registers is not looped over, and a host reference is never in memory: reach each element by a constant index`
            : `cannot iterate over ${typeToString(iterableType.kind === 'enum' ? iterated : iterableType)}: use a count, a slice, or a pointer to a fixed-size array`)
          elemType = element && hostIn(element) ? element : RECOVERY
        } else if (!isInteger(iterableType) || (byteSize(iterableType) ?? 8) > 4) {
          // The loop variable is a u32 compared with the count.
          this.error(stmt.iterable.span.start, `a loop count must be an integer of at most 32 bits, not ${typeToString(iterableType)}`)
        }
        // The value of each element is held by value in the variable
        const element = elemType
        elemType = this.heldByValue(element, stmt.binding.span.start, () => typeToString(element))
        // The loop's variables are seen in its body only: after the loop
        // their names are free again. Each name is defined where it stands:
        // in `for i, v in xs` the index comes first and the value last.
        this.types.set(typeKey(stmt.binding.span.start, stmt.binding.kind), elemType)
        const scope = this.currentScope
        const loop: Scope = { parent: scope, symbols: new Map(), bindings: true }
        const binding = stmt.binding
        for (const { name, offset, index } of forNames(binding).reverse()) {
          this.bindName(loop, name, index ? indexType : elemType, offset, 'loop', binding)
        }
        this.declare(binding)
        this.currentScope = loop
        try {
          this.checkLoopBody(stmt.body)
        } finally {
          this.currentScope = scope
        }
        break
      }
      case 'AssertStmt':
        this.checkCondition(stmt.expr)
        break
      case 'BreakStmt':
      case 'ContinueStmt': {
        const what = stmt.kind === 'BreakStmt' ? 'break' : 'continue'
        // A nested function's loops are its own (N26).
        if (this.loopDepth === 0 && this.frame?.kind === 'nested') {
          this.error(stmt.span.start, `cannot ${what} out of a nested function`)
        } else if (this.loopDepth === 0) {
          this.error(stmt.span.start, `cannot ${what} outside a loop`)
        } else if (this.deferLoopDepth !== null && this.loopDepth <= this.deferLoopDepth) {
          this.error(stmt.span.start, `cannot ${what} out of a deferred expression`)
        }
        if (stmt.when) this.checkCondition(stmt.when)
        break
      }
    }
  }

  // x op= v is x = x op v with the result stored back in x: the operator has
  // to apply to x's type, and v has to widen to it (x can't widen to v's).
  private checkCompoundAssignment(stmt: AST.AssignmentStmt, targetType: ResolvedType): void {
    const op = stmt.op.slice(0, -1)
    const target = unwrap(this.resolvedFirst(stmt.span.start, targetType, `use '${stmt.op}' on`))
    if (target.kind !== 'primitive') {
      // p += n moves a pointer: n is an integer that fits an address.
      const valueType = this.inferExpr(stmt.value)
      const value = unwrap(valueType)
      const pointerProblem = target.kind === 'pointer' ? this.pointerArithmetic(op, target, value, targetType, valueType) : null
      if (pointerProblem) {
        this.error(stmt.span.start, pointerProblem.replace(`'${op}'`, `'${stmt.op}'`))
      } else if (target.kind === 'pointer' && value.kind === 'comptime_int') {
        this.coerce(stmt.value, valueType, addressType(value))
      } else if (target.kind !== 'pointer' || !isInteger(value) || (byteSize(value) ?? 8) > 4) {
        this.error(stmt.span.start, noOperator(stmt.op, targetType, valueType))
      }
      return
    }
    const problem = operandProblem(op, targetType)
    if (problem) {
      this.error(stmt.span.start, problem)
      this.inferExpr(stmt.value)
      return
    }
    if (SHIFT_OPS.has(op)) {
      // A count is any integer; a constant one takes x's type.
      const valueType = this.inferExpr(stmt.value)
      const value = unwrap(valueType)
      if (value.kind === 'comptime_int') {
        this.coerce(stmt.value, valueType, stripMax(targetType))
        this.checkShiftCount(stmt.span.start, stmt.value, targetType)
      } else if (!isInteger(value)) {
        this.error(stmt.value.span.start, `'${stmt.op}' needs an integer count, not ${typeToString(valueType)}`)
        return
      }
      this.checkResultInRange(stmt, op, targetType)
      return
    }
    const reported = this.errorsReported
    this.checkExpr(stmt.value, targetType)
    // An integer division by the constant 0 always traps (#226)
    if ((op === '/' || op === '%') && !isFloat(target) && this.errorsReported === reported) {
      const divisor = this.evalComptimeExpr(stmt.value)
      if (divisor?.kind === 'int' && divisor.value === 0n) this.error(stmt.value.span.start, `integer '${stmt.op}' by zero: it always traps`)
    }
    if (this.errorsReported === reported) this.checkResultInRange(stmt, op, targetType)
  }

  // x op= v stores x op v back in x, so the result has to fit x's range, as
  // in the plain x = x op v: with i: u32#16, i += 1 can make 16, which an
  // index proven by the range would then pass. Only a constant v keeps a
  // range (i &= 7, i >>= 1, i %= 4); any other value drops it.
  private checkResultInRange(stmt: AST.AssignmentStmt, op: string, targetType: ResolvedType): void {
    const target = unwrap(targetType)
    if (target.kind !== 'primitive' || target.max === undefined) return
    const constant = this.evalComptimeExpr(stmt.value)
    const result = constant?.kind === 'int' ? this.operatorRange(op, target, stmt.value, true) : stripMax(target)
    if (result.kind === 'primitive' && result.max !== undefined && result.max <= target.max) return
    this.error(stmt.span.start, `cannot assign ${typeToString(result)} to ${typeToString(targetType)} (the result of '${stmt.op}')`)
  }

  // Check statements in order. After `return/break/continue when c`, c is
  // false for the rest; after an if, what holds in each of its branches that
  // does not always exit holds for the rest.
  private checkStmts(stmts: AST.Statement[], tailValueUsed = false): void {
    for (let i = 0; i < stmts.length; i++) {
      const stmt = stmts[i]
      this.checkStmt(stmt, tailValueUsed && i === stmts.length - 1)
      let bounds: Map<string, bigint> | null = null
      let from: AST.Expr | null = null
      if ((stmt.kind === 'ReturnStmt' || stmt.kind === 'BreakStmt' || stmt.kind === 'ContinueStmt') && stmt.when) {
        from = stmt.when
        bounds = this.boundsFrom(stmt.when, false)
      } else if (stmt.kind === 'ExpressionStmt' && stmt.expr.kind === 'IfExpr') {
        from = stmt.expr
        bounds = this.boundsAfterIf(stmt.expr)
      }
      if (from && bounds && bounds.size > 0) {
        const rest = stmts.slice(i + 1)
        this.withNarrowing(bounds, [from, rest], from.span.start, () => this.checkStmts(rest, tailValueUsed))
        return
      }
    }
  }

  // The bounds that hold after an if: those that hold in every branch that
  // can reach its end, its condition and the earlier ones' being false known
  // there. Without an else, the if ends where every condition is false.
  private boundsAfterIf(expr: AST.IfExpr): Map<string, bigint> {
    const ends: Map<string, bigint>[] = []
    const seen: AST.Expr[] = []
    for (const arm of [expr, ...expr.elifs]) {
      if (!alwaysExits(arm.thenBranch)) {
        if (arm.pattern) return new Map()
        const holds = this.boundsAfterAllFalse(seen)
        for (const [k, v] of this.boundsFrom(arm.condition, true)) {
          const prev = holds.get(k)
          if (prev === undefined || v < prev) holds.set(k, v)
        }
        ends.push(holds)
      }
      if (!arm.pattern) seen.push(arm.condition)
    }
    if (!expr.else_ || !alwaysExits(expr.else_)) ends.push(this.boundsAfterAllFalse(seen))
    const out = new Map<string, bigint>()
    if (ends.length === 0) return out
    for (const [k, v] of ends[0]) {
      let most = v
      for (const other of ends.slice(1)) {
        const w = other.get(k)
        if (w === undefined) { most = -1n; break }
        if (w > most) most = w
      }
      if (most >= 0n) out.set(k, most)
    }
    return out
  }

  checkLoopBody(body: AST.FuncBody): void {
    this.loopDepth++
    try {
      this.checkBody(body)
    } finally {
      this.loopDepth--
    }
  }

  checkLetStmt(stmt: AST.LetStmt): void {
    let type: ResolvedType
    if (stmt.type) {
      type = this.filledLength(this.resolveType(stmt.type), stmt.value)
      if (stmt.value) {
        // Use bidirectional type checking - propagate expected type down
        // checkExpr validates compatibility and may fill in 'inferred' sizes
        const resolved = this.checkExpr(stmt.value, type)
        // Only update type if annotation had inferred sizes that got filled in
        // with concrete numbers (not null, 'inferred', or 'comptime')
        if (this.hasInferredSize(type) && this.hasConcreteSize(resolved)) {
          type = resolved
        }
        // Otherwise keep the annotation type (even if there's a type error)
      }
    } else if (stmt.value) {
      const valueType = this.inferExpr(stmt.value)
      // Check for empty comptime_list - needs type annotation
      if (valueType.kind === 'comptime_list' && valueType.elements.length === 0) {
        this.error(stmt.value.span.start, 'cannot infer element type of empty array literal')
      }
      // Concretize comptime types for variables
      type = this.concretize(valueType)
      this.settleLiteral(stmt.value, type)
      // A constant initializer takes the variable's type, down to its literals.
      this.typeDefault(stmt.value, type, valueType)
    } else {
      this.error(stmt.span.start, 'let needs type annotation or initializer')
      type = primitive('i32')
    }
    // A variable of a plain host type gets its value where it is declared.
    const missing = stmt.type && !stmt.value ? noDefault(type) : null
    if (missing) {
      const named = stmt.pattern.kind === 'IdentPattern' ? `'${stmt.pattern.name}'` : 'this let'
      this.error(stmt.span.start, `${named} needs a value where it is declared: ${missing}`)
    }
    // The variable is held by value: said where its type is written, or else
    // at the variable
    const written = stmt.type
    const held = type
    type = this.heldByValue(type, (written ?? stmt.pattern).span.start, () => (written ? typeText(written) : typeToString(held)))

    // Add bindings from pattern and record types
    this.bindPattern(stmt.pattern, type)
  }

  // The global imported from the host that an assignment's target is, or a
  // part of held in registers (a field, an element of a fixed array), by
  // name; null for any other target. What a pointer in it points to is
  // memory, which is written as any memory is.
  private hostGlobalWritten(target: AST.Expr): string | null {
    let at = ungrouped(target)
    while ((at.kind === 'MemberExpr' && at.member.kind === 'field') || at.kind === 'IndexExpr') {
      const object = at.object
      const held = this.exprTypes.get(object)
      if (!held) return null
      const u = unwrap(held)
      if (u.kind === 'pointer' || u.kind === 'slice' || (u.kind === 'array' && !isValueArray(u))) return null
      at = ungrouped(object)
    }
    if (at.kind !== 'IdentExpr') return null
    const sym = this.lookup(at.name)
    return sym?.kind === 'global' && sym.fromHost ? at.name : null
  }

  checkSetStmt(stmt: AST.SetStmt): void {
    // set x = v assigns like x = v: the value is checked against x's type.
    // set (a, b) = (1, x) checks a tuple literal, or the branches of an if
    // or match, against the types of a and b, as `let (a, b): (A, B) = ...`
    // does: each constant takes its variable's type, and each value widens
    // to it. Any other value is already on the stack, as it is.
    const target = this.setTarget(stmt.pattern, stmt.value)
    const value = ungrouped(stmt.value)
    const literal = stmt.pattern.kind === 'IdentPattern' || value.kind === 'TupleExpr' || value.kind === 'MatchExpr'
      || (value.kind === 'IfExpr' && value.else_ !== null)
    if (target && literal) {
      // Codegen reads the type of a variable set by name, as it does the
      // place of an assignment.
      if (stmt.pattern.kind === 'IdentPattern') this.types.set(typeKey(stmt.pattern.span.start, stmt.pattern.kind), target)
      // A value refused against the variables' types has said what was
      // wrong: its fields are not checked against them again.
      const before = this.errorsReported
      const checked = this.checkExpr(stmt.value, target)
      this.validatePatternBindingsExist(stmt.pattern, this.errorsReported > before ? RECOVERY : checked)
      return
    }
    // A constant left in the value takes its default type, which is then
    // the type of the field it gives a variable.
    const valueType = this.inferExpr(stmt.value)
    const type = this.concretize(valueType)
    this.typeDefault(stmt.value, type, valueType)
    this.validatePatternBindingsExist(stmt.pattern, type)
  }

  // The type `set` assigns to through a pattern: the variable's, or the
  // tuple of the variables' in a tuple pattern. A part that picks a field by
  // name places it where a tuple literal `value` has a field of that name.
  // Null where a part names no variable, or where only the value's type says
  // which field a name picks.
  // `source`: where the value is no literal written out to the pattern's
  // depth, the value that is, and the path of fields down to the part the
  // pattern stands for.
  private setTarget(pattern: AST.Pattern, value: AST.Expr | null, source?: { root: AST.Expr; path: number[] }): ResolvedType | null {
    // What _ is given is the value's own to say: its type by itself, and the
    // other parts still give theirs (`set (a, _) = (1, 2)` with a: i64).
    if (pattern.kind === 'IdentPattern' && pattern.name === '_') {
      const own = value ? this.alone(value) : source ? this.discardedPart(source.root, source.path) : null
      return own ? this.concretize(own) : null
    }
    if (pattern.kind === 'IdentPattern') {
      // A name that is no variable is reported where the pattern is
      // checked: what it is given says nothing more.
      const sym = this.lookup(pattern.name)
      if (!sym || !isVariable(sym)) return RECOVERY
      return sym.type
    }
    const literal = value ? ungrouped(value) : null
    const given = literal?.kind === 'TupleExpr' && literal.elements.length === pattern.elements.length ? literal.elements : null
    const fields: ResolvedField[] = []
    for (const [i, element] of pattern.elements.entries()) {
      if (element.kind === 'named') {
        if (!given) return null
        break
      }
      const type = given ? this.setTarget(element.pattern, argValue(given[i]))
        : this.setTarget(element.pattern, null, value ? { root: value, path: [i] } : source && { root: source.root, path: [...source.path, i] })
      if (!type) return null
      fields.push(field(null, type))
    }
    if (fields.length === pattern.elements.length) return tuple(fields)
    // (x: a, y: b) = (y: 2, x: 1): in the literal's order, by its names.
    fields.length = 0
    for (const [i, element] of (given ?? []).entries()) {
      const part = element.name ? pattern.elements.find((e) => e.kind === 'named' && e.field === element.name) : pattern.elements[i]
      if (!part || (part.kind === 'named' && !element.name)) return null
      const type = part.kind === 'named'
        ? this.setTarget({ kind: 'IdentPattern', name: part.binding ?? part.field, span: pattern.span }, null)
        : this.setTarget(part.pattern, argValue(element))
      if (!type) return null
      fields.push(field(element.name, type))
    }
    return tuple(fields)
  }

  // The type of the part at `path` of a value that is no literal written
  // out to that depth: what a _ in a set takes. Where the value is an if or
  // a match, its branches each give only that part, in their own scopes
  // (an if let's binding) and agreeing as branches do: their other parts,
  // which each meet a variable's type, may differ (x: i32 in one, y: u32 in
  // the other).
  private discardedPart(root: AST.Expr, path: number[]): ResolvedType | null {
    const projected = projectBranches(root, path, (body) => bodyExits(body, this.exhaustive))
    if (projected && projected !== root) {
      const own = this.alone(projected)
      if (own) return own
    }
    let type = this.alone(root)
    for (const i of path) {
      const u = type ? unwrap(type) : null
      type = u?.kind === 'tuple' ? (u.fields[i]?.type ?? null) : null
    }
    return type
  }

  private validatePatternBindingsExist(pattern: AST.Pattern, type: ResolvedType): void {
    switch (pattern.kind) {
      case 'IdentPattern': {
        // _ sets nothing: the value is dropped
        if (pattern.name === '_') break
        const sym = this.lookup(pattern.name)
        if (!sym) {
          this.error(pattern.span.start, `cannot set '${pattern.name}': not defined (use 'let' to create a new binding)`)
        } else if (!isVariable(sym)) {
          this.error(pattern.span.start, `cannot set '${declaredName(pattern.name)}': ${notAVariable(sym)}`)
        } else if (sym.kind === 'global' && sym.fromHost) {
          this.error(pattern.span.start, `cannot set '${pattern.name}': ${READ_ONLY_IMPORT}`)
        } else if (isLoopVariable(sym)) {
          this.error(pattern.span.start, `cannot set '${pattern.name}': ${READ_ONLY_LOOP}`)
        }
        // The variable set is used here, as an assignment's target is
        this.recordReference(pattern.name, pattern.span.start)
        break
      }
      case 'TuplePattern': {
        const unwrappedType = unwrap(type)
        // A refused value: only the names the pattern sets are looked at.
        if (type === RECOVERY || unwrappedType.kind !== 'tuple') {
          if (type !== RECOVERY) this.error(pattern.span.start, `cannot destructure non-tuple type in set: ${typeToString(type)}`)
          for (const element of pattern.elements) {
            if (element.kind === 'positional') this.validatePatternBindingsExist(element.pattern, RECOVERY)
            else this.validatePatternBindingsExist({ kind: 'IdentPattern', name: element.binding ?? element.field, span: { ...pattern.span, start: namedPartAt(element) } }, RECOVERY)
          }
          break
        }
        // A field goes from the stack straight into its variable, so it has
        // to be held the way the variable is: nothing widens it on the way.
        const fits = (varName: string, fieldType: ResolvedType | undefined) => {
          const sym = this.lookup(varName)
          if (!sym || !fieldType || !isVariable(sym)) return
          if (!typeAssignable(sym.type, fieldType) || !sameRepresentation(fieldType, sym.type)) {
            this.error(pattern.span.start, `cannot set '${varName}' (${typeToString(sym.type)}) from a field of type ${typeToString(fieldType)}`)
          }
        }
        this.checkPatternParts(pattern, unwrappedType, type)
        for (const element of pattern.elements) {
          if (element.kind === 'named') {
            const varName = element.binding ?? element.field
            const sym = this.lookup(varName)
            if (!sym) {
              this.error(pattern.span.start, `cannot set '${varName}': not defined`)
            } else if (!isVariable(sym)) {
              this.error(pattern.span.start, `cannot set '${declaredName(varName)}': ${notAVariable(sym)}`)
            } else if (sym.kind === 'global' && sym.fromHost) {
              this.error(pattern.span.start, `cannot set '${varName}': ${READ_ONLY_IMPORT}`)
            } else if (isLoopVariable(sym)) {
              this.error(pattern.span.start, `cannot set '${varName}': ${READ_ONLY_LOOP}`)
            }
            this.recordReference(varName, namedPartAt(element))
            // As in a let: a part names a field the value has, or nothing
            // would be assigned to its variable
            const field = unwrappedType.fields.find(f => f.name === element.field)
            if (!field) this.error(pattern.span.start, `field '${element.field}' not found in ${typeToString(type)}`)
            else this.usedField(field, element.span.start)
            fits(varName, field?.type)
          } else {
            const fieldType = unwrappedType.fields[pattern.elements.indexOf(element)]?.type
            this.validatePatternBindingsExist(element.pattern, fieldType ?? RECOVERY)
            if (element.pattern.kind === 'IdentPattern') fits(element.pattern.name, fieldType)
          }
        }
        break
      }
    }
  }

  // Marks a declaration as made: checked again, it is the same one (see
  // declared). One that a look makes is taken out when the look ends.
  private declare(node: Declaration): void {
    if (this.declared.has(node)) return
    this.declared.add(node)
    if (this.looking) this.lookDeclared.push(node)
  }

  // Where a `let` declares its variables: the scope it is in, past the
  // variables of a `for` around it, which only the loop's body sees.
  private letScope(): Scope {
    let scope = this.currentScope
    while (scope.bindings && scope.parent) scope = scope.parent
    return scope
  }

  // Where each variable a let declares is declared
  private letAt = new WeakMap<Symbol, number>()

  // Declares a variable that a `for`, an `if let` or a match arm binds, in
  // `scope`, the scope its body is checked in. It never has the name of a
  // variable the body would see without it: a parameter, a named result, a
  // variable declared before it in a block around it (a `let` is seen to
  // the end of its block), the variable of a `for`, `if let` or match arm around it, or
  // a global, whose name a `let` cannot have either. Nor does it have the
  // name of a `def` or a `data` block, which stand for a value wherever
  // they are written (a def's is put in by the parser, and a deferred
  // expression run inside the body would read the binding). A function of
  // the module has no value, and its name is hidden in the body.
  // `node` is the binding's: checked again, it is the same declaration (see
  // declared). An error is reported at `at`, the definition recorded at `defAt`.
  private bindName(
    scope: Scope, name: string, type: ResolvedType | null, at: number, kind: BindingKind,
    node: AST.ForBinding | AST.IfExpr | AST.ElifBranch | AST.MatchArm, defAt = at,
  ): void {
    // A loop's _ binds nothing: no name to clash, none to read
    if (name === '_') {
      if (type) this.types.set(typeKey(defAt, 'Binding'), type)
      return
    }
    const outer = this.currentScope
    this.currentScope = scope
    const existing = this.lookup(name)
    this.currentScope = outer
    // A variable whose declaration was refused is what the first of its
    // name is: a binding may hide a function a refused let took the name of.
    const taken = existing && takenName(this.firstOf(existing))
    const nestedFirst = this.nestedNamedBefore(name, defAt)
    if (nestedFirst && this.frame) {
      if (!this.declared.has(node)) this.error(at, this.ownNameError(name, this.frame, nestedFirst))
    } else if (taken && !this.declared.has(node)) {
      const what = kind === 'loop' ? 'a loop variable' : kind === 'if let' ? 'an if let binding' : 'a match binding'
      this.error(at, `'${name}' is already declared: ${what} cannot reuse the name of ${taken}${this.declaredFirst(name, existing)}`)
    }
    if (!type) {
      // Nothing is bound (a match arm's name): refused, it is still no first
      // of the name for a later clash, which is told what had the name
      if (taken && existing) this.varAt.set(defAt, existing)
      return
    }
    const sym: Symbol = { kind: 'local', type, binding: kind }
    // Its body's scope is new each time it is checked: what it is refused
    // for is the same each time.
    if (taken) this.clashed(sym, existing, true)
    if (nestedFirst) this.pinFirst(sym, name, nestedFirst)
    scope.symbols.set(name, sym)
    this.registerVar(sym, name, defAt)
    this.types.set(typeKey(defAt, 'Binding'), type)
    this.recordDefinition(name, defAt, sym)
    this.noteVariable(defAt, name, type)
  }

  bindPattern(pattern: AST.Pattern, type: ResolvedType): void {
    switch (pattern.kind) {
      case 'IdentPattern': {
        // _ binds nothing: the value is dropped (6.5)
        if (pattern.name === '_') {
          this.types.set(typeKey(pattern.span.start, pattern.kind), type)
          break
        }
        const existing = this.lookup(pattern.name)
        const refused = !!existing && !this.declared.has(pattern)
        const nestedFirst = this.nestedNamedBefore(pattern.name, pattern.span.start)
        if (nestedFirst && this.frame) {
          if (!this.declared.has(pattern)) this.error(pattern.span.start, this.ownNameError(pattern.name, this.frame, nestedFirst))
        } else if (refused) {
          this.error(pattern.span.start, `'${pattern.name}' is already declared in this scope${this.declaredFirst(pattern.name, existing)}`)
        }
        this.declare(pattern)
        const sym: Symbol = { kind: 'local', type }
        this.clashed(sym, existing, refused)
        if (nestedFirst) this.pinFirst(sym, pattern.name, nestedFirst)
        this.letScope().symbols.set(pattern.name, sym)
        this.registerVar(sym, pattern.name, pattern.span.start)
        this.letAt.set(sym, pattern.span.start)
        this.types.set(typeKey(pattern.span.start, pattern.kind), type)
        this.recordDefinition(pattern.name, pattern.span.start, sym)
        this.noteVariable(pattern.span.start, pattern.name, type)
        break
      }
      case 'TuplePattern': {
        // A value whose type has an error of its own (one too large to hold,
        // heldByValue), or that is no tuple, has no parts to tell apart: each
        // name is the recovery type, so that its uses say nothing more.
        const refusedParts = (): void => {
          for (const element of pattern.elements) {
            if (element.kind === 'positional') this.bindPattern(element.pattern, RECOVERY)
            else this.bindNamedPart(pattern, element, RECOVERY)
          }
        }
        if (type === RECOVERY) {
          refusedParts()
          break
        }
        // Unwrap named types to get the underlying tuple
        const unwrappedType = unwrap(type)
        if (unwrappedType.kind !== 'tuple') {
          this.error(pattern.span.start, `cannot destructure non-tuple type: ${typeToString(type)}`)
          refusedParts()
          break
        }
        // Codegen reads the whole tuple's type here, for positional and named
        // elements alike.
        this.types.set(typeKey(pattern.span.start, pattern.kind), unwrappedType)

        this.checkPatternParts(pattern, unwrappedType, type)
        for (const element of pattern.elements) {
          if (element.kind === 'named') {
            // Named pattern: (x: a, y: b) or shorthand (x:, y:)
            const tupleField = unwrappedType.fields.find((f) => f.name === element.field)
            if (!tupleField) {
              this.error(pattern.span.start, `field '${element.field}' not found in ${typeToString(type)}`)
              this.bindNamedPart(pattern, element, RECOVERY)
              continue
            }
            this.usedField(tupleField, element.span.start)
            this.bindNamedPart(pattern, element, tupleField.type)
          } else {
            // Positional pattern: (a, b) - match by index
            const index = pattern.elements.indexOf(element)
            if (index >= unwrappedType.fields.length) {
              // Said once, by checkPatternParts
              this.bindPattern(element.pattern, RECOVERY)
              continue
            }
            const fieldType = unwrappedType.fields[index].type
            this.bindPattern(element.pattern, fieldType)
          }
        }
        break
      }
    }
  }

  // A pattern by position has a part for each field of the value, _ for one
  // it skips, and no field is taken by two parts (6.5): nothing is dropped
  // or left unset without a word. One with a part by name takes the fields
  // it names, and those its parts by position are at. Said once, at the
  // pattern.
  private checkPatternParts(pattern: AST.TuplePattern, tuple: TupleRT, type: ResolvedType): void {
    const fields = tuple.fields
    const parts = pattern.elements.length
    const byPosition = pattern.elements.every((e) => e.kind === 'positional')
    if ((byPosition && parts !== fields.length) || parts > fields.length) {
      const skip = parts < fields.length ? ': a pattern by position has a part for each field, _ for one it skips' : ''
      this.error(pattern.span.start, `tuple has ${fields.length} fields, but pattern has ${parts}${skip}`)
      return
    }
    const taken = new Set<number>()
    for (const [i, element] of pattern.elements.entries()) {
      const index = element.kind === 'named' ? fields.findIndex((f) => f.name === element.field) : i
      if (index < 0) continue
      if (taken.has(index)) {
        const name = fields[index].name
        this.error(pattern.span.start, `${name ? `field '${name}'` : `field ${index}`} of ${typeToString(type)} is taken by two parts of the pattern`)
        return
      }
      taken.add(index)
    }
  }

  // The variable of a named part of a let's pattern, (x: a) or (x:)
  private bindNamedPart(pattern: AST.Pattern, element: AST.PatternElement & { kind: 'named' }, type: ResolvedType): void {
    // binding is null for shorthand (x:) - use field name as variable name
    const varName = element.binding ?? element.field
    // Its name is its own, as a plain let's is: taking a variable's
    // would change that variable (a loop's counter, say).
    const at = namedPartAt(element)
    const existing = this.lookup(varName)
    const refused = !!existing && !this.declared.has(element)
    const nestedFirst = this.nestedNamedBefore(varName, at)
    if (nestedFirst && this.frame) {
      if (!this.declared.has(element)) this.error(pattern.span.start, this.ownNameError(varName, this.frame, nestedFirst))
    } else if (refused) {
      this.error(pattern.span.start, `'${varName}' is already declared in this scope${this.declaredFirst(varName, existing)}`)
    }
    this.declare(element)
    const sym: Symbol = { kind: 'local', type }
    this.clashed(sym, existing, refused)
    if (nestedFirst) this.pinFirst(sym, varName, nestedFirst)
    this.letScope().symbols.set(varName, sym)
    this.registerVar(sym, varName, at)
    this.letAt.set(sym, at)
    this.types.set(typeKey(at, 'Binding'), type)
    this.recordDefinition(varName, at, sym)
    this.noteVariable(at, varName, type)
  }

  private patternIdent(pattern: AST.Pattern): string | null {
    if (pattern.kind === 'IdentPattern') return pattern.name
    return null
  }

  // Convert comptime types to concrete defaults for storage
  concretize(type: ResolvedType): ResolvedType {
    switch (type.kind) {
      case 'comptime_int': {
        // Default: i32 if it fits, with each of its steps, otherwise i64
        const i32Type = primitive('i32')
        if (comptimeIntFits(type.value, i32Type) && !stepOutside(i32Type, type)) {
          return i32Type
        }
        return primitive('i64')
      }
      case 'comptime_float':
        // Default: f64
        return primitive('f64')
      case 'comptime_list': {
        // Default to *[_]T (pointer to inferred length array)
        if (type.elements.length === 0) {
          // Empty list defaults to *[_]i32
          return pointer(array(primitive('i32'), ['_']))
        }
        const elemType = this.concretize(this.unifyTypes(type.elements))
        return pointer(array(elemType, ['_']))
      }
      case 'comptime_array': {
        const elemType = this.concretize(type.element)
        return array(elemType, [type.count])
      }
      case 'array': {
        // Handle comptime array ([_]T) - default to *[_]T (pointer to inferred length array)
        if (type.sizes?.includes('_')) {
          const elemType = this.concretize(type.element)
          return pointer(array(elemType, type.sizes))
        }
        // Always concretize element type (e.g., [100]comptime_int -> [100]i32)
        const elemType = this.concretize(type.element)
        if (elemType !== type.element) {
          return array(elemType, type.sizes)
        }
        return type
      }
      case 'slice': {
        // Concretize element type
        const elemType = this.concretize(type.element)
        if (elemType !== type.element) {
          return slice(elemType)
        }
        return type
      }
      case 'tuple': {
        let changed = false
        const fields = type.fields.map(f => {
          const ct = this.concretize(f.type)
          if (ct !== f.type) changed = true
          return { ...f, type: ct }
        })
        return changed ? tuple(fields) : type
      }
      case 'pointer': {
        const ct = this.concretize(type.pointee)
        return ct !== type.pointee ? { ...type, pointee: ct } : type
      }
      default:
        return type
    }
  }

  // Check if a type contains any 'inferred' sizes that need to be filled in
  hasInferredSize(type: ResolvedType): boolean {
    switch (type.kind) {
      case 'array':
        return (type.sizes?.includes('_') ?? false) || this.hasInferredSize(type.element)
      case 'slice':
        return this.hasInferredSize(type.element)
      case 'pointer':
        return this.hasInferredSize(type.pointee)
      case 'tuple':
        return type.fields.some(f => this.hasInferredSize(f.type))
      default:
        return false
    }
  }

  // Check if a type has concrete (numeric) sizes where annotation had 'inferred'
  // This means the inferred sizes were successfully filled in
  hasConcreteSize(type: ResolvedType): boolean {
    switch (type.kind) {
      case 'array':
        return isFixedSizes(type.sizes) && this.hasConcreteSizeOrNoInferred(type.element)
      case 'slice':
        return this.hasConcreteSizeOrNoInferred(type.element)
      case 'pointer':
        return this.hasConcreteSize(type.pointee)
      case 'tuple':
        return type.fields.every(f => this.hasConcreteSizeOrNoInferred(f.type))
      default:
        return true // Non-array types are "concrete" by default
    }
  }

  // Helper: type has either concrete size or no inferred sizes at all
  hasConcreteSizeOrNoInferred(type: ResolvedType): boolean {
    switch (type.kind) {
      case 'array':
        if (type.sizes?.includes('_')) return false
        return this.hasConcreteSizeOrNoInferred(type.element)
      case 'slice':
        return this.hasConcreteSizeOrNoInferred(type.element)
      case 'pointer':
        return this.hasConcreteSizeOrNoInferred(type.pointee)
      case 'tuple':
        return type.fields.every(f => this.hasConcreteSizeOrNoInferred(f.type))
      default:
        return true
    }
  }

  // Find a common type that all given types can be assigned to
  unifyTypes(types: ResolvedType[]): ResolvedType {
    if (types.length === 0) {
      return primitive('i32')
    }

    // Check if all are comptime_int - default to i32, widen if needed
    if (types.every((t) => t.kind === 'comptime_int')) {
      // Default to i32 for integer literals (standard default), when each
      // holds its value and its steps
      const i32Type = primitive('i32')
      if (types.every((t) => t.kind === 'comptime_int' && comptimeIntFits(t.value, i32Type) && !stepOutside(i32Type, t))) {
        return i32Type
      }
      // Widen to i64 if values don't fit in i32
      return primitive('i64')
    }

    // Check if all are comptime_list - recursively unify
    if (types.every((t) => t.kind === 'comptime_list')) {
      const lists = types as { kind: 'comptime_list'; elements: ResolvedType[] }[]
      // Unify all elements from all lists
      const allElements = lists.flatMap((l) => l.elements)
      if (allElements.length === 0) {
        return slice(primitive('i32'))
      }
      const innerType = this.unifyTypes(allElements)
      // All lists should have same length for fixed array, otherwise slice
      const lengths = lists.map((l) => l.elements.length)
      if (lengths.every((len) => len === lengths[0])) {
        return array(innerType, [lengths[0]])
      }
      return slice(innerType)
    }

    // Check if all are pointers to fixed arrays with the same element type
    // e.g., *[8]u8, *[5]u8, *[3]u8 → unify to []u8 if sizes differ, keep *[N]u8 if same
    // (a name for the array, *A for A = [3]u8, is the array).
    const arrays = types.map((t) => pointeeArray(t))
    if (arrays.every((a) => a?.sizes?.length === 1 && typeof a.sizes[0] === 'number')) {
      const elemType = (arrays[0] as ArrayRT).element
      if (arrays.every((a) => typeEquals((a as ArrayRT).element, elemType))) {
        const sizes = arrays.map((a) => (a as ArrayRT).sizes?.[0] as number)
        if (sizes.every((s) => s === sizes[0])) {
          return this.concretize(types[0])
        }
        return slice(elemType)
      }
    }

    // Array literals of one length are an array of what their elements are
    // together: [[three], [four]] holds two slices, as [three, four] does.
    if (types.every((t) => t.kind === 'comptime_array')) {
      const rows = types as ComptimeArrayRT[]
      if (rows.every((r) => r.count === rows[0].count)) {
        return array(this.concretize(this.unifyTypes(rows.map((r) => r.element))), [rows[0].count])
      }
    }

    // Tuples with the same fields that hold pointers to arrays of different
    // lengths hold them as slices: [(three, 1), (four, 2)] is a [2]([]i32, i32).
    const tuples = types.map((t) => unwrap(t))
    const [first] = tuples
    if (first.kind === 'tuple' && tuples.every((t) => t.kind === 'tuple' && t.fields.length === first.fields.length
      && t.fields.every((f, i) => f.name === first.fields[i].name))) {
      const fields = first.fields.map((f, i) =>
        ({ ...f, type: this.concretize(this.unifyTypes(tuples.map((t) => (t as TupleRT).fields[i].type))) }))
      if (fields.some((f, i) => holdsSlice(f.type) && !holdsSlice(this.concretize(first.fields[i].type)))) return tuple(fields)
    }

    // Mixed or other types - concretize first element as fallback
    return this.concretize(types[0])
  }

  // === Type Resolution ===

  resolveType(type: AST.Type): ResolvedType {
    // A type written in place, in a signature, a cast or after a colon, is
    // held to the size a declared type is (MAX_TYPE_PARTS), as a whole. The
    // body of a `type` is counted where it is declared, and a generic type
    // where it is applied: each with what it is made of resolved.
    if (this.resolvingType || this.declaringType || this.applyDepth > 0) return this.resolveTypeParts(type)
    this.resolvingType = true
    let resolved: ResolvedType
    try {
      resolved = this.resolveTypeParts(type)
    } finally {
      this.resolvingType = false
    }
    if (resolved !== RECOVERY && typeParts(resolved) > MAX_TYPE_PARTS) {
      this.error(type.span.start, tooLarge(typeText(type)))
      return RECOVERY
    }
    // One that holds a type's name that did not resolve is shown as it is
    // written, *[4]Nope
    if (resolved !== RECOVERY && unresolved(resolved) && typeUses(type).length > 0) writtenAs.set(resolved, typeText(type))
    return resolved
  }

  // resolveType, for each part of a type written in place
  private resolveTypeParts(type: AST.Type): ResolvedType {
    switch (type.kind) {
      case 'PrimitiveType': {
        // A bound written as a name or an expression is computed here: u32#n
        // in an instance is u32#8.
        const bound = type.bound ? this.typeNumber(type.bound, 'range bound') : type.max === undefined ? undefined : BigInt(type.max)
        if (bound === null) return RECOVERY
        if (bound === undefined) return primitive(type.name)
        const problem = boundProblem(type.name, bound)
        if (problem) {
          this.error((type.bound ?? type).span.start, problem)
          return RECOVERY
        }
        return primitive(type.name, Number(bound))
      }

      case 'PointerType': {
        const outer = this.pointee
        this.pointee = type.pointee
        try {
          const pointee = this.resolveType(type.pointee)
          // An array held as its pointer ([!]T, [NxM]T) said so of its
          // elements already
          const held = pointee.kind === 'array' && !isValueArray(pointee) && !pointee.sizes?.includes('_')
          if (!held) this.neverInMemory(pointee, type.span.start, 'point to')
          return pointer(pointee, type.mutable, type.optional)
        } finally {
          this.pointee = outer
        }
      }

      case 'IndexedType': {
        // An array held as its pointer, framed ([!]T) or packed ([NxM]T),
        // is written right after its *: no other type is it (#84, #202)
        const framed = type.specifiers.some((s) => s.kind === 'null')
        const packed = (Array.isArray(type.size) ? type.size.length : type.size !== null ? 1 : 0) + type.specifiers.length > 1
        if ((framed || packed) && this.pointee !== type) {
          this.error(type.span.start, `${typeText(type)} is ${packed ? 'a packed' : 'a framed'} array, held as its pointer: write *${typeText(type)}`)
          // What was meant, so that its uses say nothing more
          return this.resolveTypeParts({ kind: 'PointerType', pointee: type, span: type.span })
        }
        const element = this.resolveType(type.element)

        // Many-pointer [*]T or [*]mut T
        if (type.manyPointer) {
          this.neverInMemory(element, type.span.start, 'point to')
          const result = manyPointer(element, type.mutable)
          if (type.optional) result.optional = true
          return result
        }

        // Slice []T or []mut T
        if (type.size === null && type.specifiers.length === 0) {
          this.neverInMemory(element, type.span.start, 'make a slice of')
          return slice(element, type.mutable, type.optional)
        }

        // Build sizes array from size and specifiers
        const sizes: ArraySize[] = []

        // A length written as a constant expression ([n]T, [k * 2]T) is
        // computed here, exactly: in an instance [n * 2]u8 is [8]u8.
        if (type.size === 'expr') {
          const length = this.typeNumber(type.length as AST.Expr, 'array length')
          if (length === null) return RECOVERY
          const problem = lengthProblem(length)
          if (problem) {
            this.error((type.length as AST.Expr).span.start, problem)
            return RECOVERY
          }
          sizes.push(Number(length))
        } else if (type.size !== null && type.size !== 'inferred' && type.size !== 'comptime') {
          const written = Array.isArray(type.size) ? type.size : [type.size]
          const problem = written.map((n) => lengthProblem(BigInt(n))).find((p) => p)
          if (problem) {
            this.error(type.span.start, problem)
            return RECOVERY
          }
          sizes.push(...written)
        } else if (type.size === 'inferred' || type.size === 'comptime') {
          // Both 'inferred' and 'comptime' map to '_' (compile-time known)
          sizes.push('_')
        }

        // Add framing specifiers (! for null-terminated, ? for LEB prefix)
        for (const spec of type.specifiers) {
          sizes.push(spec.kind === 'null' ? '!' : '?')
        }

        // A null-terminated array ends at its first element whose bytes are
        // all zero, and a value that holds an enum can be its zero without
        // its bytes being zero (an enum's padding is never written).
        if (sizes.includes('!')) this.noEnumIn(element, type.span.start)

        // A framing with another dimension, [2x!]T or [!x!]T, is not
        // implemented: neither laid out nor read as the framings say.
        if (sizes.length > 1 && sizes.some((s) => s === '!' || s === '?')) {
          const rows = sizes.slice(1).map((s) => `[${s}]`).join('')
          this.error(type.span.start, `a framing with another dimension (${typeText(type)}) is not supported yet: write an array of pointers to framed rows, *[${sizes[0]}]*${rows}${typeToString(element)}`)
          return RECOVERY
        }
        // If only specifiers and no size, that's valid: [!]T, [?]T
        const result = array(element, sizes.length > 0 ? sizes : null)
        // An array of one length is held in registers; any other is held
        // as a pointer to its elements.
        if (!isValueArray(result) && !sizes.includes('_')) this.neverInMemory(element, type.span.start, 'point to')
        // An array has at most 4294967295 bytes, wherever it is: its size is
        // a u32 (sizeof), and so is the byte offset of every element a proven
        // index reaches. Behind a pointer, an array of fixed arrays is a
        // table, n row pointers (Nesting), each row an array of its own.
        const table = this.pointee === type && sizes.length === 1 && typeof sizes[0] === 'number' && isRowArray(unwrap(element))
        const bytes = table ? (sizes[0] as number) * 4 : arrayBytes(result)
        if (bytes !== null && bytes > MAX_ARRAY_BYTES) {
          this.error(type.span.start, arrayTooLarge(result, bytes))
          return RECOVERY
        }
        return result
      }

      case 'CompositeType': {
        // (u32) is u32: parentheses around one type only group it.
        const inner = ungroupedType(type)
        if (inner !== type) return this.resolveType(inner)
        const fields = type.fields.map((f) => this.declaredField(f, this.resolveType(f.type)))
        const made = tuple(fields)
        // A struct has at most 4294967295 bytes, as an array has: its size
        // and its fields' offsets are u32s. Held in registers it is a struct
        // all the same.
        if (fields.some((f) => f.type === RECOVERY)) return made
        const bytes = byteSize(made)
        // A field of a type declared further down has no size yet: the
        // struct is measured once the types are declared.
        if (bytes === null && this.sizeChecks) this.sizeChecks.push({ type: made, at: type.span.start })
        if (bytes !== null && !this.fitsMemory(made, bytes, type.span.start)) return RECOVERY
        return made
      }

      // How messages name an untyped constant, never a type to write (#191)
      case 'ComptimeIntType':
        this.error(type.span.start, `int(${type.value}) is how messages name an untyped constant, not a type: write a number type, such as i32`)
        return comptimeInt(type.value)

      case 'ComptimeFloatType':
        this.error(type.span.start, `float(${type.value}) is how messages name an untyped constant, not a type: write a number type, such as f64`)
        return comptimeFloat(type.value)

      case 'TypeRef': {
        // Record reference to type: the module's, whatever is in scope, but
        // for a generic type a test imports, where the test is
        const sym = this.typeFuncNamed(type.name)
        this.recordReference(type.name, type.span.start, sym !== this.moduleScope.symbols.get(type.name))
        if (sym && sym.kind === 'type') {
          // Wrap with named to preserve the alias/unique name
          return named(type.name, sym.type)
        }
        if (sym?.kind === 'typefunc') {
          // Where its declaration has an error, or a type wanted the name,
          // that one error is all there is to say.
          const problem = this.typeFuncProblem(type)
          if (problem) this.error(type.span.start, problem)
          return RECOVERY
        }
        // A variant is a value of its enum, which is the type
        const variantOf = sym?.kind === 'variant' ? typeToString(sym.type) : this.variantNames.get(type.name)
        if (variantOf !== undefined) {
          this.error(type.span.start, `'${type.name}' is a variant of ${variantOf}, not a type: write ${variantOf}`)
          return RECOVERY
        }
        // Check if this is a forward reference to a type being defined
        if (this.pendingTypeNames.has(type.name)) {
          const ref = forwardRef(type.name)
          this.forwardRefs.set(type.name, [...(this.forwardRefs.get(type.name) ?? []), ref])
          return ref
        }
        const similar = this.findSimilar(type.name, 'type')
        const hint = similar ? ` — did you mean '${similar}'?` : ''
        // A refused type: what its values are used for says nothing more
        this.error(type.span.start, `unknown type '${type.name}'${hint}`)
        return RECOVERY
      }

      case 'FuncType': {
        // Function type: input -> output
        const params = this.typeToFields(type.input, false, false)
        const returns = this.typeToFields(type.output)
        const made = func(params, returns)
        // One too large to write out has that error (resolveType).
        if (typeParts(made) <= MAX_TYPE_PARTS) this.checkSignatureSize(type.input, params, type.output, returns)
        return made
      }

      case 'TypeApply':
        this.recountGrownTypes()
        return this.applyTypeFunc(type)

      case 'BoundType':
        // Not wrapped in named(): messages then print the argument (f64), not
        // the parameter (T).
        return type.type

      case 'TypeType':
        this.error(type.span.start, `a parameter of type 'type' must be comptime: write 'comptime T: type'`)
        return RECOVERY

      case 'HostType':
        this.error(type.span.start, `'host' declares a host reference type: write 'type Canvas = host' and use Canvas`)
        return RECOVERY

      case 'OptionalType': {
        // ?Canvas is the host type the name stands for, as one that may be
        // null. A name declared further down is known by its declaration.
        // ?P for a name of a pointer or a slice is that pointer or slice made
        // optional, as ?*T and ?[]T are where they are written, and so is ?T
        // for a type parameter given one.
        const inner = this.resolveType(type.type)
        if (inner === RECOVERY) return RECOVERY
        const u = unwrap(inner)
        const host = u.kind === 'host' ? u : this.hostDeclared(type.type)
        if (host) return hostRef(host.name, true)
        if (u.kind === 'pointer' || u.kind === 'slice') return optionalOf(inner)
        const shown = u.kind === 'forward_ref' ? typeText(type.type) : typeToString(inner)
        this.error(type.span.start, `cannot make ${shown} optional: only a pointer, a slice or a host reference has a none`)
        return RECOVERY
      }
    }
  }

  // The host type a type as written names, through the module's type
  // declarations as written, or null: what a name declared further down
  // stands for, before it is resolved.
  private hostDeclared(type: AST.Type, seen = new Set<string>()): HostRT | null {
    const t = ungroupedType(type)
    if (t.kind !== 'TypeRef' || seen.has(t.name)) return null
    seen.add(t.name)
    const body = this.typeBodies.get(t.name)
    if (!body) return null
    return ungroupedType(body).kind === 'HostType' ? hostRef(t.name) : this.hostDeclared(body, seen)
  }

  // The number a length or a bound is written as: any compile-time constant,
  // computed exactly, as no type (a u32's `/` and `>>` would take wrapped
  // operands). Null, with the error reported, for anything else.
  private typeNumber(expr: AST.Expr, what: 'array length' | 'range bound'): bigint | null {
    // The value of a refused def has its error at the def.
    if (this.refusedDefUse(ungrouped(expr))) return null
    this.collectDefsIn(expr)
    // A typed constant is what it is in any expression: 300:u8 is an error,
    // and ~0:u8 is 255 (see comptimeValue).
    const before = this.errorsReported
    this.inferFloatAnnotations(expr)
    for (const annotated of annotationsIn(expr)) if (this.evalComptimeExpr(annotated)) this.inferExpr(annotated)
    this.inferConstantCasts(expr)
    if (this.errorsReported > before) return null
    const value = this.evalComptimeExpr(expr)
    if (value?.kind === 'int') return value.value
    if (value?.kind === 'float' || value?.kind === 'bool') {
      const shown = value.kind === 'float' ? `float(${value.value})` : 'bool'
      this.error(expr.span.start, `${what} must be an integer: it is ${shown}`)
      return null
    }
    // A name nothing declares is the error of any expression, said once: a
    // signature is resolved where it is collected and again where its
    // function is checked.
    // A name the module declares further down is no unknown one. A variant
    // of an enum left out is a refused value: the clash is its one error,
    // and what else is wrong is said.
    if (this.namesLeftOut(expr) && this.constantBesidesLeftOut(expr)) return null
    const unknown = unknownNames(expr).find((name) => !this.lookup(name.name) && !this.isLeftOut(name.name) && !this.signatureNames?.has(name.name) && !this.valueNames.has(name.name))
    if (unknown) {
      if (!this.unknownInTypes.has(unknown.span.start)) this.error(unknown.span.start, this.unknownIdentifier(unknown.name, true))
      if (!this.unknownInTypes.has(unknown.span.start)) marked(() => this.unknownInTypes.delete(unknown.span.start))
      this.unknownInTypes.add(unknown.span.start)
      return null
    }
    if (this.besidesLeftOut(expr, () => this.dividesByZero(expr))) {
      this.error(expr.span.start, `${what} divides by zero`)
      return null
    }
    // A value refused for an error of its own (a builtin given the wrong
    // operands, min(true, 1)) has that one error.
    // An index in it is not told it needs an if let (xs[i]): it is no
    // constant either way, which is the error below.
    if (unknownNames(expr).every((n) => this.lookup(n.name))) {
      const reported = this.errorsReported
      this.runTimeArgument++
      try {
        this.inferExpr(expr)
      } finally {
        this.runTimeArgument--
      }
      if (this.errorsReported > reported) return null
    }
    const name = ungrouped(expr)
    const param = name.kind === 'IdentExpr' && (this.signatureNames?.get(name.name) === 'param' || this.lookup(name.name)?.kind === 'param')
    const hint = param && name.kind === 'IdentExpr' ? `: '${name.name}' is a parameter; to give it at compile time, write comptime ${name.name}: u32` : ''
    this.error(expr.span.start, `${what} must be a compile-time constant${hint}`)
    return null
  }

  private unknownInTypes = new Set<number>()

  // A cast of a constant is a constant (#217): one whose operand is, in a
  // length, a bound or a comptime argument, is typed so that it has its value.
  private inferConstantCasts(expr: AST.Expr): void {
    for (const cast of castsIn(expr)) {
      const operand = castOperand(cast)
      if (!this.exprTypes.has(cast) && operand && this.attempt(null, () => (this.inferExpr(operand), this.evalComptimeExpr(operand, true) !== null))) this.inferExpr(cast)
    }
  }

  // A number written with a float type that is no integer constant (a def's
  // value put in where its name is written, `(1 / 0):f64` for `def m: f64 =
  // 1 / 0`) is its value in that type, as at the def (collectDef): it is
  // inferred, so that it is evaluated as that float (infinity).
  private inferFloatAnnotations(expr: AST.Expr): void {
    for (const annotated of annotationsIn(expr)) {
      if (this.exprTypes.has(annotated) || this.evalComptimeExpr(annotated) !== null) continue
      if (this.attempt(null, () => isFloat(unwrap(this.resolveType(annotated.type))))) this.attempt(null, () => this.inferExpr(annotated))
    }
  }

  // The type a pointer being resolved points to (see the D9 size of a table)
  private pointee: AST.Type | null = null

  // Whether a constant is none because it divides by zero: 64 / n with n = 0
  private dividesByZero(expr: unknown): boolean {
    if (Array.isArray(expr)) return expr.some((e) => this.dividesByZero(e))
    if (expr === null || typeof expr !== 'object' || expr instanceof Uint8Array) return false
    const n = expr as AST.Expr
    if (n.kind === 'SizeofExpr') return false
    if (n.kind === 'BinaryExpr' && (n.op === '/' || n.op === '%')) {
      const divisor = this.evalComptimeExpr(n.right)
      if (divisor?.kind === 'int' && divisor.value === 0n && this.evalComptimeExpr(n.left)) return true
    }
    return Object.entries(n).some(([key, value]) => key !== 'span' && this.dividesByZero(value))
  }

  // A def can size a type wherever it is declared: one a type names before
  // its declaration is collected there, ahead of its turn.
  private collectDefsIn(expr: AST.Expr): void {
    if (this.currentScope !== this.moduleScope && !this.signatureNames) return
    for (const name of unknownNames(expr)) {
      const decl = this.defDecls.get(name.name)
      if (!decl || this.collectedDefs.has(decl) || this.lookup(name.name)) continue
      const scope = this.currentScope
      this.currentScope = this.moduleScope
      try {
        this.collectDef(decl)
      } finally {
        this.currentScope = scope
      }
    }
  }

  // The names of the parameters of the signature being resolved, which a
  // length in it may name by mistake
  signatureNames: Map<string, 'param' | 'value'> | null = null

  // The message for a name nothing declares.
  // `constant`: the name is in a length, a bound or a value argument, where
  // no type is meant.
  unknownIdentifier(name: string, constant = false): string {
    // A variable of a block that has ended (3.3)
    for (let scope: Scope | null = this.currentScope; scope; scope = scope.func ? null : scope.parent) {
      const at = scope.ended?.get(name)
      if (at === undefined) continue
      const which = this.source ? `the let at ${lineAndColumn(this.source, at % INSTANCE_STRIDE)}` : 'a let'
      return `unknown identifier '${name}': ${which} is seen to the end of its block only`
    }
    const similar = this.findSimilar(name, constant ? 'constant' : 'name')
    return `unknown identifier '${name}'${similar ? ` — did you mean '${similar}'?` : ''}`
  }

  resolveSignature(sig: AST.FuncSignature): ResolvedType & { kind: 'func' } {
    return this.inSignature(sig, () => {
      const params = this.typeToFields(sig.input, true, false)
      const returns = this.typeToFields(sig.output, true)
      this.checkSignatureSize(sig.input, params, sig.output, returns)
      return func(params, returns)
    })
  }

  // Runs `resolve` with the names of a signature's parameters known, for the
  // messages of a length that names one (see typeNumber)
  inSignature<T>(sig: AST.FuncSignature, resolve: () => T, values: readonly string[] = []): T {
    const prev = this.signatureNames
    const names = new Map(prev ?? [])
    for (const name of values) names.set(name, 'value')
    if (sig.input.kind === 'CompositeType') {
      for (const f of sig.input.fields) if (f.ident && !f.comptime && !names.has(f.ident)) names.set(f.ident, 'param')
    }
    this.signatureNames = names
    try {
      return resolve()
    } finally {
      this.signatureNames = prev
    }
  }

  // The parameters of a function, and its results, are those of a wasm
  // function: at most 1000 registers each (MAX_PARAM_REGISTERS,
  // MAX_RESULT_REGISTERS), counted as a value held by value is. Said at the
  // parameter or the result that goes over.
  private checkSignatureSize(input: AST.Type, params: ResolvedField[], output: AST.Type, returns: ResolvedField[]): void {
    const memo = new Map<ResolvedType, number>()
    const over = (written: AST.Type, fields: ResolvedField[], limit: number, message: (n: number, fix: string | null) => string) => {
      const counts = fields.map((f) => (f.type === RECOVERY ? 0 : typeRegisters(f.type, memo)))
      const total = counts.reduce((a, b) => Math.min(a + b, Number.MAX_SAFE_INTEGER), 0)
      if (total <= limit) return
      const host = fields.reduce((a, f) => Math.min(a + (f.type === RECOVERY ? 0 : hostRegisters(f.type)), Number.MAX_SAFE_INTEGER), 0)
      const at = written.kind === 'CompositeType' && written.fields.length === fields.length ? written.fields : null
      let index = 0
      for (let sum = counts[0]; sum <= limit; sum += counts[index]) index++
      // What host references alone take over the limit has no pointer to go behind.
      this.error(at ? at[index].span.start : written.span.start, message(total, total - host <= limit ? HOLD_FEWER : null))
    }
    over(input, params, MAX_PARAM_REGISTERS, (n, fix) =>
      `the parameters are ${n} registers, more than the ${MAX_PARAM_REGISTERS} a wasm function takes — ${fix ?? 'pass a large value by pointer'}`)
    over(output, returns, MAX_RESULT_REGISTERS, (n, fix) =>
      `the results are ${n} registers, more than the ${MAX_RESULT_REGISTERS} a wasm function gives back — ${fix ?? 'give a large value back through a pointer'}`)
  }

  // Convert a Type to a list of fields (for function params/returns)
  // CompositeType with fields -> array of fields
  // Empty CompositeType -> empty array (void)
  // Other types -> single unnamed field
  // `held`: these are the parameters or the results of a function, each held
  // by value (heldByValue). Those of a function type written in a type are
  // counted with that type.
  // `declares`: the names are fields of a struct (results), whose places go
  // with them (declaredField); a parameter is no field, but a name of its
  // function's.
  typeToFields(type: AST.Type, held = false, declares = true): ResolvedField[] {
    const resolve = (t: AST.Type) => (held ? this.resolveHeld(t) : this.resolveType(t))
    if (type.kind === 'CompositeType') {
      // Empty composite = void, return no fields
      if (type.fields.length === 0) {
        return []
      }
      // Composite with fields = tuple/struct
      return type.fields.map((f) => (declares ? this.declaredField(f, resolve(f.type)) : field(f.ident, resolve(f.type))))
    }
    // Single type without name
    return [field(null, resolve(type))]
  }

  // A type written for a value held by value: a parameter, a result, a
  // variable or a global (heldByValue)
  resolveHeld(type: AST.Type): ResolvedType {
    return this.heldByValue(this.resolveType(type), type.span.start, () => typeText(type))
  }

  // A value held by value (a parameter, a result, a variable, a global) is
  // laid out in registers, an array as each of its elements, and is held to
  // the size a declared type is (MAX_TYPE_PARTS) counted so: [65536]u8 is
  // fine as what a pointer points to, and too large to pass. One error where
  // the type is written, or where the value is held when it is not written;
  // then it is the recovery type, which nothing lays out.
  private heldByValue(type: ResolvedType, at: number, shown: () => string): ResolvedType {
    if (type === RECOVERY || typeParts(type, new Map(), true) <= MAX_TYPE_PARTS) return type
    this.error(at, tooLarge(shown()))
    return RECOVERY
  }

  // === The size of a function ===

  // The variables of the function or test being checked, by where each is
  // defined: its named parameters and results, and what a let, a for, an
  // if let or a match arm binds (checkSize).
  private variables: Map<number, { name: string; type: ResolvedType; of?: 'param' | 'return' }> | null = null

  // `of`: the variable is a parameter or a named result
  private noteVariable(at: number, name: string, type: ResolvedType, of?: 'param' | 'return'): void {
    this.variables?.set(at, { name, type, of })
  }

  // What a module adds to the one wasm module of its program, by the limits
  // of the WebAssembly JS API: a wasm global for each register of each of its
  // globals (at most 1000000 in a module), an import for each function and
  // each register of each global it imports from the host, and, for the
  // entry module, an export for each function and memory and each register
  // of each global it exports (at most 100000 each). Each where it is
  // declared, with what to say of it.
  moduleSizeUses(module: AST.Module, entry: boolean): Record<'globals' | 'imports' | 'exports', ModuleSizeUse[]> {
    const uses: Record<'globals' | 'imports' | 'exports', ModuleSizeUse[]> = { globals: [], imports: [], exports: [] }
    const memo = new Map<ResolvedType, number>()
    const held = (at: number, name: string, type: ResolvedType | undefined): ModuleSizeUse => {
      const n = type ? typeRegisters(type, memo) : 1
      return { at, n, shown: n > 1 && type ? `${name}: ${typeToString(type)} is ${n}` : null, host: type ? hostRegisters(type) : 0 }
    }
    for (const decl of module.decls) {
      const item = decl.kind === 'ExportDecl' ? decl.item : decl
      if (item.kind === 'GlobalDecl') {
        const name = this.patternIdent(item.pattern) ?? ''
        const use = held(item.pattern.span.start, name, this.types.get(typeKey(item.pattern.span.start, item.pattern.kind)))
        uses.globals.push(use)
        if (decl.kind === 'ExportDecl' && entry) uses.exports.push(use)
      } else if (decl.kind === 'ExportDecl' && entry && !(item.kind === 'FuncDecl' && isGenericDecl(item)) && item.kind !== 'TypeFuncDecl') {
        uses.exports.push({ at: decl.span.start, n: 1, shown: null })
      } else if (item.kind === 'ImportDecl' && !isSourceImport(item.module)) {
        for (const imported of item.items) {
          if (imported.item.kind === 'ImportGlobal') {
            const sym = this.moduleScope.symbols.get(imported.item.ident)
            uses.imports.push(held(imported.item.span.start, imported.item.ident, sym?.kind === 'global' ? sym.type : undefined))
          } else if (imported.item.kind === 'ImportFunc') {
            uses.imports.push({ at: imported.span.start, n: 1, shown: null })
          }
        }
      }
    }
    return uses
  }

  // The call a call is compiled as: a method call's f(x, a), an instance's
  // plain call, a type's struct of its arguments; with the type of the
  // function it calls, where that is known.
  private compiledCall(expr: AST.CallExpr): { call: AST.CallExpr | AST.TupleExpr; callee: ResolvedType | undefined } {
    let call: AST.CallExpr | AST.TupleExpr = expr
    let callee = this.exprTypes.get(expr.callee)
    for (let next = this.calls.get(expr); next && next !== call; next = next.kind === 'CallExpr' ? this.calls.get(next) : undefined) {
      call = next
      if (next.kind === 'CallExpr') callee = this.exprTypes.get(next.callee) ?? callee
    }
    return { call, callee }
  }

  // Whether an assignment's target is a place in memory, not registers
  private inMemory(target: AST.Expr | AST.LValue): boolean {
    if (target.kind === 'IdentPattern' || target.kind === 'TuplePattern') return false
    const t = ungrouped(target as AST.Expr)
    if (t.kind === 'SliceExpr') return true
    if (t.kind === 'MemberExpr') {
      if (t.member.kind === 'deref') return true
      const object = this.exprTypes.get(t.object)
      return (object !== undefined && unwrap(object).kind === 'pointer') || this.inMemory(t.object)
    }
    if (t.kind === 'IndexExpr') {
      const object = this.exprTypes.get(t.object)
      const u = object && unwrap(object)
      return u?.kind === 'pointer' || u?.kind === 'slice' || this.inMemory(t.object)
    }
    return false
  }

  // A function is one wasm function, and an engine takes one of at most
  // 50000 locals and a body of at most 7654321 bytes (MAX_FUNCTION_REGISTERS).
  // What a function holds and computes is counted in registers, the wasm
  // values a value is laid out in: each register of its parameters and
  // variables, and each register of each value its code computes, as often as
  // the code is written out (a fill [x; N] writes x N times, a deferred
  // expression is written at each exit, a return without a value reads the
  // named results again). A value computes as much code as it
  // has registers, so this bounds the body as well; and a value an if, an if
  // let, a match or a ?? gives is a wasm block's results, at most 1000
  // (MAX_RESULT_REGISTERS). One error where the count goes over, at the value
  // or the variable that takes it over, and one for each block that gives
  // too much, where the count is then not said; nothing is said of a function
  // that has errors already, in its signature or its body (`span`), which is
  // not compiled. The errors of an instance are where they are in the
  // generic, which is where its copy is, less its own offset.
  private checkSize(owner: string, span: AST.Span, body: readonly AST.Statement[] | AST.Expr): void {
    const from = span.start % INSTANCE_STRIDE
    const to = from + (span.end - span.start)
    const hasErrors = () => this.errors.some((e) => e.offset >= from && e.offset < to)
    const clean = !hasErrors()
    const memo = new Map<ResolvedType, number>()
    const registers = (type: ResolvedType | undefined) => (type ? typeRegisters(type, memo) : 1)
    // What adds to the count, where, and what to say of it if it goes over there
    // `host`: of those, the registers of host references, which no memory holds;
    // `holdsEnum`: whether the value holds an enum, which is held whole in
    // registers wherever it is used, also where it is copied in memory
    type Use = { at: number; n: number; shown: () => string | null; host?: number; holdsEnum?: boolean }
    const uses: Use[] = []
    // A signature over its own limits has its error (checkSignatureSize).
    const signature = { param: 0, return: 0 }
    for (const [at, { name, type, of }] of this.variables ?? []) {
      const n = registers(type)
      uses.push({ at, n, shown: () => (n > 1 ? `${name}: ${typeToString(type)} is ${n}` : null), host: hostRegisters(type), holdsEnum: enumIn(type) !== null })
      if (of) signature[of] = Math.min(signature[of] + n, Number.MAX_SAFE_INTEGER)
    }
    const times = (a: number, b: number) => Math.min(a * b, Number.MAX_SAFE_INTEGER)
    const exitsKnown = new WeakMap<object, number>()
    // A value of `n` registers, whose code is written out `copies` times
    // A def's value is copied where it is used, with its own places in the
    // source: what is counted of it is said at the use (the last expression
    // of the function's own met before it).
    let site = span.start
    const count = (expr: AST.Expr, n: number, copies: number) => {
      const type = this.exprTypes.get(expr)
      const own = times(n, copies)
      const shown = () => ((n > 1 || copies > 1) && type ? `${typeToString(type)}${copies > 1 ? `, written out ${copies} times,` : ''} is ${own}` : null)
      uses.push({ at: site, n: own, shown, host: type ? times(hostRegisters(type), copies) : 0, holdsEnum: type !== undefined && enumIn(type) !== null })
    }
    // A block's value, which a wasm block gives back
    const blockValue = (expr: AST.Expr, what: string) => {
      const type = this.exprTypes.get(expr)
      const n = registers(type)
      if (type && n > MAX_RESULT_REGISTERS && clean) {
        const fix = n - hostRegisters(type) <= MAX_RESULT_REGISTERS ? HOLD_FEWER : 'let it give a pointer to the value instead'
        this.error(expr.span.start, `${what} that gives ${typeToString(type)} gives ${n} registers, more than the ${MAX_RESULT_REGISTERS} a wasm block gives back — ${fix}`)
      }
    }
    // Where a value is stored or read in part, the place it names is not
    // computed: of p.*[3] only the element is read, of p.* = v nothing.
    const isPlace = (expr: AST.Expr): boolean => {
      const inner = groupedExpr(expr)
      if (inner) return isPlace(inner)
      switch (expr.kind) {
        case 'IdentExpr':
          return true
        case 'AnnotationExpr':
          return isPlace(expr.expr)
        case 'MemberExpr':
        case 'IndexExpr': {
          if (expr.kind === 'MemberExpr' && expr.member.kind === 'deref') return true
          if (expr.kind === 'MemberExpr' && expr.member.kind === 'type') return false
          const object = this.exprTypes.get(expr.object)
          const u = object && unwrap(object)
          return u?.kind === 'pointer' || u?.kind === 'slice' || (u?.kind === 'array' && !isValueArray(u)) || isPlace(expr.object)
        }
        default:
          return false
      }
    }
    const repeats = (expr: AST.RepeatExpr): number => {
      const written = ungrouped(expr.count)
      const literal = written.kind === 'LiteralExpr' && written.value.kind === 'int' ? written.value.value : null
      const constant = this.constants.get(expr.count)
      const value = literal ?? (constant?.kind === 'int' ? constant.value : null)
      if (value !== null) return Number(value > BigInt(Number.MAX_SAFE_INTEGER) ? Number.MAX_SAFE_INTEGER : value < 0n ? 0 : value)
      const type = this.exprTypes.get(expr)
      const u = type && unwrap(type)
      const array = u?.kind === 'pointer' ? unwrap(u.pointee) : u
      if (array?.kind === 'comptime_array') return array.count
      return array?.kind === 'array' && typeof array.sizes?.[0] === 'number' ? array.sizes[0] : 1
    }
    // An element of a literal laid out in memory: a constant one is data,
    // and only one known when the program runs is stored, by code.
    const inMemory = (expr: AST.Expr, n: number): void => {
      const written = ungrouped(expr.kind === 'AnnotationExpr' ? expr.expr : expr)
      const built = written.kind === 'CallExpr' ? this.calls.get(written) : undefined
      const e = built?.kind === 'TupleExpr' ? built : written
      if (e.kind === 'LiteralExpr' || this.constants.has(e) || this.constants.has(expr)) return
      if (e.kind === 'AnnotationExpr') inMemory(e.expr, n)
      else if (e.kind === 'ArrayExpr') for (const element of e.elements) inMemory(element, n)
      else if (e.kind === 'RepeatExpr') inMemory(e.value, times(n, repeats(e)))
      else if (e.kind === 'TupleExpr') {
        for (const field of e.elements) {
          const v = argValue(field)
          if (v) inMemory(v, n)
        }
      }
      else value(e, n, false)
    }
    // An expression, its code written out `n` times; `part` when only part
    // of it is used (an object of a member or an index, what & takes the
    // address of, where an assignment stores)
    const value = (written: AST.Expr, n: number, part: boolean): void => {
      // (x) and x: T are x
      let expr = ungrouped(written)
      while (expr.kind === 'AnnotationExpr') expr = ungrouped(expr.expr)
      if (expr.span.start >= span.start && expr.span.start < span.end) site = expr.span.start
      const type = this.exprTypes.get(expr)
      const own = () => {
        if (!(part && isPlace(expr))) count(expr, Math.max(1, registers(type)), n)
      }
      switch (expr.kind) {
        case 'BinaryExpr':
          own()
          value(expr.left, n, false)
          value(expr.right, n, false)
          return
        case 'UnaryExpr':
          own()
          value(expr.operand, n, expr.op === '&')
          return
        case 'CastExpr':
          own()
          value(expr.expr, n, false)
          return
        case 'CallExpr': {
          const { call, callee } = this.compiledCall(expr)
          if (call.kind === 'TupleExpr') {
            value(call, n, false)
            return
          }
          own()
          if (call.callee.kind !== 'IdentExpr') value(call.callee, n, false)
          // A parameter too large to hold has its error where it is declared,
          // and what is passed for it says nothing more.
          const params = callee?.kind === 'func' && callee.params.length === call.args.length ? callee.params : null
          call.args.forEach((arg, i) => {
            const v = argValue(arg)
            if (v && v.kind !== 'TypeExpr' && params?.[i].type !== RECOVERY) value(v, n, false)
          })
          return
        }
        case 'MemberExpr':
          own()
          // The .len of an array literal is its constant: nothing of the
          // literal is compiled.
          if (!this.constants.has(expr)) value(expr.object, n, true)
          return
        case 'IndexExpr':
          own()
          value(expr.object, n, true)
          value(expr.index, n, false)
          return
        case 'SliceExpr':
          own()
          value(expr.object, n, true)
          if (expr.start) value(expr.start, n, false)
          if (expr.end) value(expr.end, n, false)
          return
        case 'CoalesceExpr':
          own()
          blockValue(expr, 'a ??')
          value(expr.expr, n, false)
          value(expr.fallback, n, false)
          return
        case 'TupleExpr':
          // A literal is its elements.
          for (const e of expr.elements) {
            const v = argValue(e)
            if (v) value(v, n, false)
          }
          return
        case 'ArrayExpr':
        case 'RepeatExpr': {
          const u = type && unwrap(type)
          if (u?.kind === 'pointer' || u?.kind === 'slice') {
            own()
            inMemory(expr, n)
          } else if (expr.kind === 'ArrayExpr') {
            for (const e of expr.elements) value(e, n, false)
          } else {
            value(expr.value, times(n, repeats(expr)), false)
          }
          return
        }
        case 'IfExpr':
          own()
          blockValue(expr, expr.pattern ? 'an if let' : 'an if')
          value(expr.condition, n, false)
          block(expr.thenBranch, n)
          for (const elif of expr.elifs) {
            value(elif.condition, n, false)
            block(elif.thenBranch, n)
          }
          if (expr.else_) block(expr.else_, n)
          return
        case 'MatchExpr':
          own()
          blockValue(expr, 'a match')
          value(expr.subject, n, false)
          for (const arm of expr.arms) {
            if (arm.body.kind === 'Block' || arm.body.kind === 'ArrowBody') block(arm.body, n)
            else value(arm.body, n, false)
          }
          return
        case 'TypeExpr':
          return
        default:
          // A name, a literal, sizeof
          own()
      }
    }
    const block = (body: AST.FuncBody, n: number) => (body.kind === 'Block' ? statements(body.stmts, n) : value(body.expr, n, false))
    // Where a value is stored, the place is not computed: what picks it
    // out of memory or a variable is.
    const target = (place: AST.LValue, n: number) => {
      if (place.kind === 'IdentPattern' || place.kind === 'TuplePattern') return
      value(place, n, true)
    }
    // The exits after each statement of a list, counted once for the list
    const exitsAfter = (stmts: readonly AST.Statement[]): number[] => {
      const after: number[] = new Array(stmts.length).fill(0)
      for (let i = stmts.length - 2; i >= 0; i--) after[i] = Math.min(after[i + 1] + exitsIn(stmts[i + 1], exitsKnown), Number.MAX_SAFE_INTEGER)
      return after
    }
    const statements = (stmts: readonly AST.Statement[], n: number): void => {
      let after: number[] | null = null
      stmts.forEach((stmt, i) => {
        switch (stmt.kind) {
          case 'LetStmt':
            if (stmt.value) value(stmt.value, n, false)
            return
          case 'SetStmt':
            value(stmt.value, n, false)
            return
          case 'AssignmentStmt': {
            target(stmt.target, n)
            // A variant written into memory is stored as the struct of its
            // tag and fields: it is never held whole.
            const written = ungrouped(stmt.value)
            const payload = written.kind === 'CallExpr' && this.inMemory(stmt.target) ? this.payloads.get(written) : undefined
            if (payload) value(payload, n, false)
            else if (!(this.variants.has(written) && this.inMemory(stmt.target))) value(stmt.value, n, false)
            return
          }
          case 'ExpressionStmt':
            value(stmt.expr, n, false)
            return
          case 'AssertStmt':
            value(stmt.expr, n, false)
            return
          case 'ReturnStmt':
            if (stmt.value) value(stmt.value, n, false)
            if (stmt.when) value(stmt.when, n, false)
            // Without a value it gives back the named results, each of
            // their registers read again
            if (!stmt.value && signature.return > 0) {
              if (stmt.span.start >= span.start && stmt.span.start < span.end) site = stmt.span.start
              const given = signature.return
              const own = times(given, n)
              uses.push({ at: site, n: own, shown: () => (given > 1 || n > 1 ? `the named results a return gives back${n > 1 ? `, written out ${n} times,` : ''} are ${own}` : null) })
            }
            return
          case 'BreakStmt':
          case 'ContinueStmt':
            if (stmt.when) value(stmt.when, n, false)
            return
          case 'WhileStmt':
            value(stmt.condition, n, false)
            block(stmt.body, n)
            return
          case 'ForStmt':
            value(stmt.iterable, n, false)
            block(stmt.body, n)
            return
          case 'LoopStmt':
            block(stmt.body, n)
            return
          case 'DeferStmt':
            // Written at the end of the block and at each exit after it
            after ??= exitsAfter(stmts)
            value(stmt.expr, times(n, 1 + after[i]), false)
            return
        }
      })
    }
    if (Array.isArray(body)) statements(body as readonly AST.Statement[], 1)
    else value(body as AST.Expr, 1, false)

    // Over the limit: said once, where it goes over
    if (hasErrors() || signature.param > MAX_PARAM_REGISTERS || signature.return > MAX_RESULT_REGISTERS) return
    uses.sort((a, b) => a.at - b.at)
    let total = 0
    let host = 0
    for (const use of uses) {
      total = Math.min(total + use.n, Number.MAX_SAFE_INTEGER)
      host = Math.min(host + (use.host ?? 0), Number.MAX_SAFE_INTEGER)
      if (total <= MAX_FUNCTION_REGISTERS) continue
      const shown = use.shown()
      const here = shown ? ` (here ${shown})` : ''
      const fix = total - host <= MAX_FUNCTION_REGISTERS ? HOLD_FEWER
        : use.holdsEnum ? ENUM_HELD_WHOLE
        : 'keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)'
      this.error(use.at, `${owner} needs more than ${MAX_FUNCTION_REGISTERS} registers, the most a wasm function has${here} — ${fix}`)
      return
    }
  }

  // === Expression Type Inference ===

  // Infer the type of an expression (bottom-up)
  inferExpr(expr: AST.Expr): ResolvedType {
    let type = this.inferExprInner(expr)
    // A place reached through its address is that address wherever it is
    // looked at again (the write it is the target of, if let, ??).
    if (this.addressed.has(expr)) type = this.placeAddress(expr, type) ?? type
    // Record type for ALL expressions - codegen needs this
    // Note: comptime types are stored as-is; concretization happens in a later pass
    this.exprTypes.set(expr, type)
    return type
  }

  // The pointer or slice that holds a place in memory: a field of the struct
  // a pointer points to (p.x), what a pointer points to (p.*), an element of
  // a pointer or slice (xs[i]), or a part of one of those (p.items[2].x,
  // xs[i].pos). Null for a value held in registers: a variable, a field of
  // one, what a call returns. Reads the types its parts were given.
  private memoryHolder(expr: AST.Expr): ResolvedType | null {
    const e = ungrouped(expr)
    if (e.kind !== 'MemberExpr' && e.kind !== 'IndexExpr') return null
    if (e.kind === 'MemberExpr' && e.member.kind === 'deref') return this.exprTypes.get(e.object) ?? null
    if (e.kind === 'MemberExpr' && e.member.kind !== 'field' && e.member.kind !== 'index') return null
    const object = this.exprTypes.get(e.object)
    if (!object) return null
    const u = unwrap(object)
    if (isOptional(u)) return null
    if (e.kind === 'MemberExpr') {
      if (u.kind === 'pointer') return unwrap(u.pointee).kind === 'tuple' ? object : null
      return u.kind === 'tuple' ? this.memoryHolder(e.object) : null
    }
    // An element of a fixed array is part of whatever holds the array.
    if (u.kind === 'array' && isValueArray(u)) return this.memoryHolder(e.object)
    // A row of a table or a packed array is a pointer, not a place.
    if (this.rowOf(object) || (u.kind === 'pointer' && unwrap(u.pointee).kind === 'array' && (pointeeArray(u)?.sizes?.length ?? 0) > 1)) return null
    return u.kind === 'pointer' || u.kind === 'slice' ? object : null
  }

  // The address of a place in memory (see memoryHolder), as a pointer that is
  // mutable where the place can be written. A fixed array there is a
  // *[N]T, and an array of fixed arrays lies there packed, row after row, so
  // it is a *[NxM]T (reference 9.6). Null for a value held in registers.
  private placeAddress(expr: AST.Expr, type: ResolvedType): PointerRT | null {
    if (unresolved(type)) return null
    const holder = this.memoryHolder(expr)
    if (!holder) return null
    const h = unwrap(holder)
    const mutable = (h.kind === 'pointer' || h.kind === 'slice') && !!h.mutable
    const u = unwrap(type)
    if (u.kind !== 'array') {
      const held = u.kind === 'tuple' || u.kind === 'primitive' || u.kind === 'pointer' || u.kind === 'slice'
      return held ? pointer(type, mutable) : null
    }
    const sizes: number[] = []
    let element: ResolvedType = type
    for (let a = unwrap(element); a.kind === 'array' && isValueArray(a); a = unwrap(element)) {
      sizes.push(a.sizes?.[0] as number)
      element = a.element
    }
    return sizes.length === 0 ? null : pointer(array(element, sizes), mutable)
  }

  // Reaches a fixed array that lies in memory through its address, from
  // here on (see TypeCheckResult.addressed). Gives the type the expression
  // now has: the pointer, or the type it had if it is held in registers.
  private reachInPlace(expr: AST.Expr, type: ResolvedType): ResolvedType {
    const u = unwrap(type)
    if (u.kind !== 'array' || !isValueArray(u)) return type
    const address = this.placeAddress(expr, type)
    if (!address) return type
    this.addressed.add(expr)
    this.exprTypes.set(expr, address)
    return address
  }

  // Check an expression against an expected type (top-down / bidirectional)
  // This allows comptime types to resolve based on context
  // Optional errorContext is prepended to error messages (e.g., "argument 1: ")
  checkExpr(expr: AST.Expr, expected: ResolvedType, errorContext?: string): ResolvedType {
    // (x) is x, and meets the type as x does: it has one element whatever
    // the type of x is, so nothing below may take it for a tuple of x's fields.
    const grouped = groupedExpr(expr)
    if (grouped) {
      this.coercions.delete(expr)
      const type = this.checkExpr(grouped, expected, errorContext)
      this.exprTypes.set(expr, this.exprTypes.get(grouped) ?? type)
      return type
    }

    // A name for a pointer, a slice or an array is the type it names: what
    // the value has to be is read off that. (It is still recorded, and said,
    // by the name.)
    const shape = unwrap(expected)
    // And what a pointer points to, under its name as well: *A for A = [3]u16
    const pointee = shape.kind === 'pointer' ? unwrap(shape.pointee) : null

    // Bidirectional: propagate expected type through & (ref) of a literal,
    // which is a cell of the data section of the type pointed to. Any other
    // operand has an address of its own or has none, whatever is expected:
    // it is checked below as it is inferred (an element of an array, slice
    // or many-pointer), and then against the pointer type. `&x` of a
    // variable held in registers is no address, nor is `&list[k]` the
    // element's value.
    const refOperand = expr.kind === 'UnaryExpr' && expr.op === '&' ? addressedLiteral(expr.operand) : null
    const isLiteral = refOperand !== null && (refOperand.kind === 'LiteralExpr' || refOperand.kind === 'ArrayExpr' ||
      refOperand.kind === 'RepeatExpr' || refOperand.kind === 'TupleExpr' || this.isConstructor(refOperand))
    // An array, a template or a string given for a slice is laid out as it
    // is for a pointer to its elements: `&[1, 2]` for a []u32.
    const sliced = shape.kind === 'slice' && refOperand !== null && (refOperand.kind === 'ArrayExpr' || refOperand.kind === 'RepeatExpr' ||
      (refOperand.kind === 'LiteralExpr' && refOperand.value.kind === 'string'))
    if (expr.kind === 'UnaryExpr' && refOperand && isLiteral && (shape.kind === 'pointer' || sliced)) {
      const operand = refOperand
      // `&` lays out a constant cell: for a *mut T the literal is written
      // `mut` (reference 1.5).
      const written = writtenMut(operand)
      const prefix = errorContext ? `${errorContext}: ` : ''
      if (written) this.refuseRefMut(expr, operand, prefix)
      if (shape.mutable && !written) this.requireMutLiteral(operand, expected, prefix)
      // An array written out where a pointer to an array is wanted is laid
      // out in the data section as it is without the `&`, and `&` of it is
      // that pointer: `&[1, 2]` for a *[2]i32 is `[1, 2]`. The `&` asks for
      // a cell of the literal's own, writable where the pointer is, as `mut`
      // does: `&[1, 2]` for a *mut [2]i32 needs no `mut` of its own.
      // A string is its own address already: `&"abc"` for a *[3]u8 is the
      // string (#145).
      const string = operand.kind === 'LiteralExpr' && operand.value.kind === 'string'
      if (((operand.kind === 'ArrayExpr' || operand.kind === 'RepeatExpr' || string) && pointee?.kind === 'array') || sliced) {
        // (What it holds is as constant as it is: `&["x"]` for a
        // *[1][]mut u8 is `&[mut "x"]`, #353 review.)
        this.layingOut++
        let result: ResolvedType
        try {
          result = this.checkExpr(expr.operand, expected, errorContext)
        } finally {
          this.layingOut--
        }
        this.exprTypes.set(expr, result)
        return result
      }
      // (A slice is laid out above: what is left is a pointer.)
      const cell = (shape as PointerRT).pointee
      this.layOut(() => this.checkExpr(expr.operand, cell, errorContext))
      // Give the literal its own cell in the data section, as inferExpr does.
      if (operand.kind !== 'TupleExpr' && operand.kind !== 'CallExpr') {
        (operand as AST.LiteralExpr | AST.ArrayExpr | AST.RepeatExpr).dataId = operand.span.start
      }
      this.addLiteral(operand.span.start, operand, { kind: 'array', element: cell, sizes: [1] })
      const result = pointer(cell, !!shape.mutable)
      this.exprTypes.set(expr, result)
      return result
    }

    // `mut` before a number, a tuple or a constructor where a pointer is
    // wanted lays it out in a writable cell of its own, as `&` lays out a
    // constant one: `mut 5` for a *mut u32, `mut (1, 2)` for a *mut Point
    // (reference 1.5). (An array or a string is laid out as its elements
    // are, below; data lays out its own value.)
    const cellLiteral = addressedLiteral(expr)
    const cellKind = cellLiteral.kind === 'TupleExpr' || this.isConstructor(cellLiteral) ||
      (cellLiteral.kind === 'LiteralExpr' && cellLiteral.value.kind !== 'string')
    // Inside a literal being laid out it is that literal's pointer-valued
    // part, laid out apart: `data ps: *[1]*mut u32 = [mut 5]` holds the
    // address of a cell of 5.
    // (Its contents are checked against what the pointer points to with no
    // second cell for the same literal: `mut (1, 2)` for a *mut *mut T is
    // a tuple given for a *mut T, refused. A part of it is a literal of its
    // own: `mut (mut 5, 3)` lays out two cells.)
    if (cellKind && shape.kind === 'pointer' && writtenMut(cellLiteral) && !this.filling.has(cellLiteral)) {
      const cell = (shape as PointerRT).pointee
      const said = this.errorsReported
      this.filling.add(cellLiteral)
      try {
        this.layOut(() => this.checkExpr(expr, cell, errorContext))
      } finally {
        this.filling.delete(cellLiteral)
      }
      if (cellLiteral.kind === 'LiteralExpr') (cellLiteral as AST.LiteralExpr).dataId = cellLiteral.span.start
      if (this.errorsReported === said) this.addLiteral(cellLiteral.span.start, cellLiteral, { kind: 'array', element: cell, sizes: [1] })
      const result = pointer(cell, true)
      // A look takes it back with the literal it registered (see untraced).
      if (!this.cells.has(expr)) this.cellLog.push(expr)
      this.cells.set(expr, result)
      return result
    }

    // Bidirectional: propagate expected type into if-expression branches,
    // with the binding of an if let or elif let in scope in its own.
    if (expr.kind === 'IfExpr' && expr.else_) {
      const type = this.checkIfChain(expr, expected)
      this.exprTypes.set(expr, type)
      return type
    }

    // Bidirectional: propagate expected type into match-expression arms
    if (expr.kind === 'MatchExpr') {
      const bindings = this.checkMatchSubject(expr)
      expr.arms.forEach((arm, i) => {
        this.inArm(expr, arm, bindings[i], () => {
          if (arm.body.kind === 'Block' || arm.body.kind === 'ArrowBody') {
            this.checkBodyAgainst(arm.body, expected)
          } else {
            this.checkExpr(arm.body, expected)
          }
        })
      })
      this.exprTypes.set(expr, expected)
      return expected
    }

    // a ?? b: the fallback meets what the whole is given for (see inferCoalesce).
    if (expr.kind === 'CoalesceExpr') this.coalesceTargets.set(expr, expected)
    const inferred = this.inferExprInner(expr, true)
    const prefix = errorContext ? `${errorContext}: ` : ''

    // A single-quoted literal is codepoints, never a string, nor a constant
    // address. A string is bytes in memory, never a character.
    const codepoints = quotedCodepoints(expr)
    if (codepoints && wantsAddress(expected)) {
      this.literalMistakes++
      this.error(expr.span.start, `${prefix}cannot assign ${spellCodepoints(codepoints, "'")} to ${typeToString(expected)} — ${notAString(codepoints)}`)
      this.exprTypes.set(expr, expected)
      return expected
    }
    const bytes = stringBytes(expr)
    if (bytes && isInteger(expected) && (bytes.length === 1 || oneCharacter(bytes) !== null)) {
      this.literalMistakes++
      this.error(expr.span.start, `${prefix}cannot assign ${typeToString(inferred)} to ${typeToString(expected)} — ${notACharacter(bytes)}`)
      this.exprTypes.set(expr, expected)
      return expected
    }

    // Helper to check if sizes include inferred marker
    const hasInferredMarker = (sizes: ArraySize[] | null) => sizes?.includes('_') ?? false
    // Helper to fill in inferred sizes with a concrete number
    const fillInferredSize = (sizes: ArraySize[] | null, len: number): ArraySize[] => {
      if (!sizes) return [len]
      return sizes.map(s => s === '_' ? len : s)
    }

    // Handle comptime_list against array types - propagate element type down
    if (inferred.kind === 'comptime_list' && shape.kind === 'array') {
      // If expected has inferred size, fill it in from the literal length
      let resolvedExpected = shape
      if (hasInferredMarker(shape.sizes) && expr.kind === 'ArrayExpr') {
        resolvedExpected = array(shape.element, fillInferredSize(shape.sizes, expr.elements.length))
      }
      // Check each element against the inner element type
      if (expr.kind === 'ArrayExpr') {
        // Determine what type to check each element against
        // For stacked sizes like [!,!]u8, peel off one level
        const innerType = this.peelArraySize(resolvedExpected)
        for (const elem of expr.elements) {
          this.checkExpr(elem, innerType)
        }
      }
      // Resolve to concrete array type based on expected
      const resolved = this.resolveListToArray(inferred, resolvedExpected)
      // [] for a [0]T held in registers is that array: no value, nothing
      // laid out (#146)
      if (expr.kind === 'ArrayExpr' && expr.elements.length === 0 && isValueArray(resolvedExpected) && resolvedExpected.sizes?.[0] === 0) {
        this.exprTypes.set(expr, resolvedExpected)
        return resolved
      }
      // For LSP, record the comptime_list type (not resolved) so user sees the literal type
      if (expr.kind === 'ArrayExpr') {
        this.exprTypes.set(expr, inferred)
      }
      // Collect literal for deferred serialization (concrete types only)
      if (!hasInferredMarker(resolvedExpected.sizes)) {
        this.addLiteral(expr.span.start, expr, resolvedExpected)
      }
      return resolved
    }

    // Handle comptime array ([_]T) against concrete array types
    // Must check each element individually to catch overflow (e.g., [1,10,100,1000]:[4]u8)
    if (
      inferred.kind === 'array' &&
      hasInferredMarker(inferred.sizes) &&
      shape.kind === 'array' &&
      !hasInferredMarker(shape.sizes)
    ) {
      // If expected has inferred size, fill it in from the literal length
      let resolvedExpected = shape
      if (hasInferredMarker(shape.sizes) && expr.kind === 'ArrayExpr') {
        resolvedExpected = array(shape.element, fillInferredSize(shape.sizes, expr.elements.length))
      }
      if (expr.kind === 'ArrayExpr') {
        // Peel sizes to get the element type for checking
        const innerType = this.peelArraySize(resolvedExpected)
        for (const elem of expr.elements) {
          this.checkExpr(elem, innerType)
        }
      }
      // Record the inferred comptime type
      this.exprTypes.set(expr, inferred)
      // Collect literal for deferred serialization
      this.addLiteral(expr.span.start, expr, resolvedExpected)
      // Return concretized type
      return this.concretizeToTarget(inferred, resolvedExpected)
    }

    // Handle pointer-to-array with inferred size: *[_]T
    if (
      shape.kind === 'pointer' &&
      pointee?.kind === 'array' &&
      hasInferredMarker(pointee.sizes) &&
      (inferred.kind === 'array' && hasInferredMarker(inferred.sizes)) &&
      expr.kind === 'ArrayExpr'
    ) {
      const reported = this.errors.length
      // Fill in the size from the literal
      const resolvedPointee = array(
        pointee.element,
        fillInferredSize(pointee.sizes, expr.elements.length),
      )
      const resolvedExpected = pointer(resolvedPointee)
      // Check elements
      const innerType = this.peelArraySize(resolvedPointee)
      this.layOut(() => {
        for (const elem of expr.elements) this.checkExpr(elem, innerType)
      })
      if (this.errors.length === reported) this.requireLayout(expr, expected, prefix)
      // Record and return
      this.exprTypes.set(expr, inferred)
      this.addLiteral(expr.span.start, expr, resolvedPointee)
      return resolvedExpected
    }

    // (ptr, len) against a slice is that slice, built from its two parts: a
    // value like any other tuple, with nothing to lay out in the data section.
    // With names among them, its parts are the fields of the struct a slice
    // is, (ptr: [*]T, len: u32), and each is given by name.
    if (expr.kind === 'TupleExpr' && expr.elements.length === 2 && shape.kind === 'slice') {
      // Its parts are checked like any value that meets a type: a pointer to
      // the slice's elements, as writable as the slice, and a length that an
      // i32 holds (an i64 or a float would be the wrong wasm value).
      const [ptr, len] = this.sliceParts(expr, expected, prefix)
      const ptrType = ptr && this.exprTypes.get(ptr)
      if (ptr && ptrType) this.coerce(ptr, ptrType, manyPointer(shape.element, shape.mutable), 'slice pointer: ')
      const lenType = len && this.exprTypes.get(len)
      if (len && lenType) {
        const type = unwrap(lenType)
        if (isComptimeNumber(type)) this.coerce(len, lenType, primitive('u32'), 'slice length: ')
        else if (type.kind !== 'primitive' || !isInteger(type) || (byteSize(type) ?? 8) > 4) {
          this.error(len.span.start, `slice length: cannot assign ${typeToString(lenType)} to u32`)
        }
      }
      this.exprTypes.set(expr, expected)
      return expected
    }

    // No other tuple is a slice. One with names is the struct a slice is,
    // given the wrong number of fields.
    if (expr.kind === 'TupleExpr' && shape.kind === 'slice') {
      const given = expr.elements.map((element, i) => element.name ?? ['ptr', 'len'][i])
      const missing = ['ptr', 'len'].filter((part) => !given.includes(part))
      const count = `${typeToString(expected)} expects 2 fields, got ${expr.elements.length}`
      const why = !namedLiteral(expr) ? `cannot assign ${typeToString(inferred)} to ${typeToString(expected)}`
        : expr.elements.length < 2 && missing.length > 0 ? `${count}: no value for ${spoken(missing)}` : count
      this.error(expr.span.start, `${prefix}${why}`)
      this.exprTypes.set(expr, expected)
      return expected
    }

    // Array/string literals against pointer/slice/framed-array target: allocate in data section
    const isFramedArray = shape.kind === 'array' && shape.sizes?.some(s => s === '!' || s === '?')
    // A tuple is not an array (2.7): (1, 2, 3) is no *[3]u8 and no [!]u8.
    // (A slice is its (ptr, len), which a tuple for one gives above.)
    if (expr.kind === 'TupleExpr' && (pointee?.kind === 'array' || isFramedArray)) {
      this.error(expr.span.start, `${prefix}cannot assign ${typeToString(inferred)} to ${typeToString(expected)}`)
      this.exprTypes.set(expr, expected)
      return expected
    }
    if (
      this.isDataLiteralExpr(expr) &&
      (pointee?.kind === 'array' ||
       shape.kind === 'slice' ||
       isFramedArray)
    ) {
      const litSize = this.getLiteralSize(expr)
      const arrType: ArrayRT = shape.kind === 'slice'
        ? array(shape.element, [typeof litSize === 'number' ? litSize : 0])
        : shape.kind === 'array'
        ? shape
        : (pointee as ArrayRT)
      // A literal is constant unless it is written with `mut`, which makes it
      // a copy of its own, shared with no other data.
      const targetMut = (shape.kind === 'pointer' && shape.mutable) ||
        (shape.kind === 'slice' && shape.mutable)
      const written = writtenMut(expr)
      if (targetMut) markMut(expr)
      // Under `mut`, what the literal lays out apart is writable too: the rows
      // of a table, the elements of a slice of slices, a slice field. Where
      // the literal itself lacks it, the one error for it says so for all.
      const covering = targetMut || written
      const reported = this.errors.length
      if (covering) this.mutLiterals++
      this.layingOut++
      try {
        this.checkDataLiteralParts(expr, expected, arrType, prefix)
      } finally {
        if (covering) this.mutLiterals--
        this.layingOut--
      }
      // Once nothing else is wrong with it. An array is laid out in memory
      // only where the source says so: after `&` or `mut`, as a `data`
      // value, or inside a literal that is (#171). A string is in memory
      // always. Where the literal lacks `mut` for a mutable target, the
      // error names that keyword instead.
      if (targetMut && !written && this.errors.length === reported) this.requireMutLiteral(expr, expected, prefix)
      if (!targetMut && this.errors.length === reported) this.requireLayout(expr, expected, prefix)
      this.exprTypes.set(expr, expected)
      return expected
    }

    // Handle array with inferred size against array with known size (e.g., RepeatExpr)
    // [_]T with initializer [value; N] should fill in size from N
    if (
      shape.kind === 'array' &&
      hasInferredMarker(shape.sizes) &&
      inferred.kind === 'array' &&
      isFixedSizes(inferred.sizes)
    ) {
      // Fill in the inferred size from the value's known size
      const inferredTotal = totalElements(inferred.sizes)
      if (inferredTotal !== null) {
        const resolved = array(shape.element, fillInferredSize(shape.sizes, inferredTotal))
        this.exprTypes.set(expr, resolved)
        return resolved
      }
    }

    // Propagate expected type into tuple elements for bidirectional inference.
    // A tuple literal with names among its elements gives each field by
    // name, as a constructor's arguments do: (y: 1, x: 2) as an (x, y) has
    // an x of 2. One without names gives them by position.
    const unwrappedExpected = unwrap(expected)
    if (unwrappedExpected.kind === 'tuple' && inferred.kind === 'tuple' && expr.kind === 'TupleExpr' &&
        expr.elements.some((element) => element.name !== null)) {
      const given = this.checkFieldArgs(expr.elements, expr.span.start, unwrappedExpected, typeToString(expected), prefix, true)
      this.recordFieldOrder(expr, given)
      this.exprTypes.set(expr, expected)
      return expected
    }
    if (unwrappedExpected.kind === 'tuple' && inferred.kind === 'tuple' &&
        unwrappedExpected.fields.length === inferred.fields.length &&
        expr.kind === 'TupleExpr') {
      for (let i = 0; i < unwrappedExpected.fields.length; i++) {
        const value = argValue((expr as AST.TupleExpr).elements[i])
        if (value) {
          this.checkExpr(value, unwrappedExpected.fields[i].type)
        }
      }
      this.exprTypes.set(expr, expected)
      return expected
    }

    // Record the type for LSP hints
    // When checking against an explicit type annotation, prefer the expected type
    // so hovers show what the user wrote (e.g., []u8 not [13]u8 for string literals)
    // Exception: when expected has 'inferred' size, use the resolved type with actual length
    const isComptimeLiteral = inferred.kind === 'comptime_int' || inferred.kind === 'comptime_float' ||
      (inferred.kind === 'array' && (hasInferredMarker(inferred.sizes) || isFixedSizes(inferred.sizes)))
    const expectedHasInferredSize = shape.kind === 'array' && hasInferredMarker(shape.sizes)
    const compatible = typeAssignable(expected, inferred)
    const recordType = expected.kind === 'named' && !(shape.kind === 'slice' && unwrap(inferred).kind === 'pointer') ? expected
      : (isComptimeLiteral && !expectedHasInferredSize && compatible ? expected : inferred)
    this.exprTypes.set(expr, recordType)

    // For other types, check assignability; a constant takes the expected
    // type and a narrower value is marked to be widened. The value of an
    // expression body with several named results fills them in order: its
    // own field names give way to theirs (see checkFuncBody).
    const filled = expected === this.resultsInOrder ? this.resultsFilledBy(inferred) : expected
    this.coerce(expr, inferred, filled, prefix)

    // For return value, concretize based on expected type
    return this.concretizeToTarget(inferred, expected)
  }

  // Peel off one size level from an array type to get the inner element type
  // [N,M]u8 -> [M]u8 (peel first dimension, remaining is M)
  // [N]u8 -> u8 (single dimension, inner type is element)
  // [N][M]u8 -> [M]u8 (element is already an array type)
  // A string literal is bytes, and a slice is counted in elements. So a string
  // can only be a slice, or lie among the elements of one, where an element is
  // one byte: three bytes are not three u32s, nor three quarters of one.
  // `expr` is laid out as a `type`; `counted` is the element type of the slice
  // whose length the bytes of `expr` count towards, if there is one. The array
  // and repeat literals inside a literal are followed from here because they
  // are laid out with it, not checked one by one.
  //
  // What they hold in the end is a value, and it meets the element type as an
  // element of the outermost literal does (`among` says `expr` is one): it
  // widens to it or is an error. So `[true; 3]` is not three u32s, and the
  // i32 of `[n; 3]` is extended before it is stored into i64 slots.
  private checkStringElements(expr: AST.Expr, type: ResolvedType, counted: ResolvedType | null, prefix: string, among = false): void {
    const value = expr
    while (expr.kind === 'AnnotationExpr' || expr.kind === 'GroupExpr') expr = expr.expr
    const t = unwrap(type)
    if (expr.kind === 'LiteralExpr' && expr.value.kind === 'string') {
      const element = t.kind === 'slice' ? t.element : counted
      if (!element || byteSize(element) === 1) return
      const elements = typeToString(element)
      const what = t.kind === 'slice'
        ? `cannot assign a string literal to ${typeToString(type)}`
        : `cannot use a string literal among ${elements} elements`
      const example = isNumeric(element) ? ' ([1, 2, 3])' : ''
      this.error(expr.span.start, `${prefix}${what} — a string is bytes ([]u8); write the ${elements} elements as an array literal${example}`)
      return
    }
    if (expr.kind === 'TupleExpr' || expr.kind === 'CallExpr') {
      // A struct inside a nested literal is checked as any struct value is;
      // (x) around anything else is grouping.
      // (x) is grouping, unless a type is written on it: ((a + b)):f32 is
      // an f32, computed in f32, which then meets the element type (#280).
      const annotated = value !== expr && hasAnnotation(value)
      if (t.kind === 'tuple') this.checkExpr(expr, type)
      else if (!annotated && expr.kind === 'TupleExpr' && expr.elements.length === 1 && expr.elements[0].value) {
        this.checkStringElements(expr.elements[0].value, type, counted, prefix, among)
      } else if (among) this.checkExpr(value, type)
      return
    }
    if (expr.kind !== 'ArrayExpr' && expr.kind !== 'RepeatExpr') {
      if (among) this.checkExpr(value, type)
      return
    }
    const pointee = pointeeArray(t)
    const inner = t.kind === 'slice' ? t.element
      : pointee ? this.peelArraySize(pointee)
      : t.kind === 'array' ? this.peelArraySize(t)
      : type
    const innerCounted = t.kind === 'slice' ? countedElement(inner) : t.kind === 'pointer' ? null : counted
    // Only where the literal is laid out as elements is `inner` their type.
    const elements = inner !== type
    for (const elem of expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]) {
      this.checkStringElements(elem, inner, innerCounted, prefix, elements)
    }
  }

  // An array literal laid out for a fixed number of elements has that many:
  // *[3]i32 takes three, and so does each row of a *[2][3]i32, a [][3]i32 or
  // a *[2x3]i32. Fewer would leave the last ones to whatever data follows;
  // more would be bytes nothing reaches. A string is bytes, so it is that
  // many elements only where an element is one byte.
  private checkLiteralCount(expr: AST.Expr, type: ResolvedType, prefix: string): void {
    const e = ungrouped(expr)
    const string = e.kind === 'LiteralExpr' && e.value.kind === 'string' ? e.value.bytes.length : null
    if (e.kind !== 'ArrayExpr' && e.kind !== 'RepeatExpr' && string === null) return
    // A name, for the type or for what it points to, is the type it names.
    const t = unwrap(type)
    const pointee = t.kind === 'pointer' ? unwrap(t.pointee) : null
    const array = pointee?.kind === 'array' ? pointee : t.kind === 'array' ? t : null
    const fixed = array?.sizes && array.sizes.length > 0 && array.sizes.every((s) => typeof s === 'number') ? array.sizes as number[] : null
    const row = t.kind === 'slice' ? t.element
      : array && fixed && fixed.length > 1 ? { kind: 'array' as const, element: array.element, sizes: fixed.slice(1) }
      : array?.element ?? null
    if (array && fixed && string !== null) {
      // Behind a pointer a string is the bytes of the elements, all of them;
      // but the rows of a table are laid out apart, not as these bytes.
      const table = tableRow(type)
      if (table) {
        const elements = typeToString(table.pointee)
        this.error(e.span.start, `${prefix}cannot assign a string literal to ${typeToString(type)} — a string is bytes ([]u8); write the ${elements} elements as an array literal`)
      } else if (byteSize(array) !== null && byteSize(array) !== string) {
        this.error(e.span.start, `${prefix}cannot assign a string of ${string} byte${string === 1 ? '' : 's'} to ${typeToString(type)}`)
      }
      return
    }
    if (array && fixed) {
      // Among the bytes of a *[N]u8 a string is its bytes, so it counts as
      // that many elements (2.5): ["ab", "c"] is three.
      const element = unwrap(array.element)
      const bytes = fixed.length === 1 && element.kind === 'primitive' && byteSize(element) === 1
      const length = (el: AST.Expr): number => {
        let lit = ungrouped(el)
        while (lit.kind === 'AnnotationExpr') lit = ungrouped(lit.expr)
        return bytes && lit.kind === 'LiteralExpr' && lit.value.kind === 'string' ? lit.value.bytes.length : 1
      }
      const count = e.kind === 'ArrayExpr' ? e.elements.reduce((sum, el) => sum + length(el), 0)
        : e.kind === 'RepeatExpr' ? this.evalComptimeExpr(e.count) : null
      const n = typeof count === 'number' ? count : count?.kind === 'int' ? Number(count.value) : null
      if (n !== null && n !== fixed[0]) {
        this.error(e.span.start, `${prefix}cannot assign ${n} element${n === 1 ? '' : 's'} to ${typeToString(type)}`)
        return
      }
    }
    // The rows: fixed arrays, laid out in place or apart, or the literals an
    // array of pointers points at.
    const r = row && unwrap(row)
    if (e.kind !== 'ArrayExpr' && e.kind !== 'RepeatExpr') return
    const rows = r?.kind === 'array' ? r.sizes?.every((s) => typeof s === 'number')
      : r?.kind === 'pointer' && unwrap(r.pointee).kind === 'array'
    if (!r || !rows) return
    for (const element of e.kind === 'ArrayExpr' ? e.elements : [e.value]) this.checkLiteralCount(element, r, prefix)
  }

  peelArraySize(t: ArrayRT): ResolvedType {
    // If element is already an array type (nested brackets), use it directly
    if (t.element.kind === 'array') {
      return t.element
    }
    // If we have multiple sizes (multi-dimensional), peel one off
    if (t.sizes && t.sizes.length > 1) {
      return array(t.element, t.sizes.slice(1))
    }
    // Single dimension or no sizes: inner type is just the element
    return t.element
  }

  // Resolve a comptime_list to a concrete array type based on expected type
  resolveListToArray(list: { kind: 'comptime_list'; elements: ResolvedType[] }, expected: ArrayRT): ResolvedType {
    // Size is either expected size or list length
    const sizes = expected.sizes ?? [list.elements.length]
    // Element type from expected
    const elemType = expected.element
    return array(elemType, sizes)
  }

  // Concretize a comptime type to match expected type
  concretizeToTarget(type: ResolvedType, expected: ResolvedType): ResolvedType {
    if (type.kind === 'comptime_int' && expected.kind === 'primitive') {
      return expected
    }
    if (type.kind === 'comptime_float' && expected.kind === 'primitive') {
      return expected
    }
    if (type.kind === 'comptime_list' && expected.kind === 'array') {
      return this.resolveListToArray(type, expected)
    }
    // Handle comptime array type ([_]T) against concrete array type
    if (type.kind === 'array' && type.sizes?.includes('_') && expected.kind === 'array') {
      return expected
    }
    // Fall back to default concretization
    return this.concretize(type)
  }

  // typedByContext: the expression is about to meet an expected type.
  inferExprInner(expr: AST.Expr, typedByContext = false): ResolvedType {
    // `mut [1, 2, 3]` with nothing to type it is a writable cell of its own,
    // a *mut [3]i32, as it is where that pointer is wanted (reference 1.5).
    if (!typedByContext && this.layingOut === 0 && (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') && writtenMut(expr)) {
      const said = this.errorsReported
      const held = this.layOut(() => this.inferExprOf(expr, false))
      const cell = this.errorsReported === said && !hostIn(held) ? this.concretize(held) : null
      if (cell && unwrap(cell).kind === 'array') return this.checkExpr(expr, pointer(cell, true))
      return held
    }
    // What a `mut` literal holds is writable with it (see requireMutLiteral).
    if (expr.kind !== 'LiteralExpr' && writtenMut(expr)) {
      this.mutLiterals++
      try {
        return this.inferExprOf(expr, typedByContext)
      } finally {
        this.mutLiterals--
      }
    }
    return this.inferExprOf(expr, typedByContext)
  }

  private inferExprOf(expr: AST.Expr, typedByContext: boolean): ResolvedType {
    // Inferring afresh: whatever context marked it for widening before is gone.
    this.coercions.delete(expr)
    // The value of a refused def, where its name is written, has its error at the def.
    if (this.refusedDefUse(expr)) return RECOVERY
    switch (expr.kind) {
      case 'LiteralExpr':
        return this.inferLiteral(expr, typedByContext)

      case 'IdentExpr':
        return this.inferIdent(expr)

      case 'CallExpr':
        return this.inferCall(expr)

      case 'BinaryExpr':
        {
          for (const side of [expr.left, expr.right]) {
            const named = ungrouped(side)
            if (named.kind === 'IdentExpr') this.worded.add(named)
          }
          const type = this.inferBinary(expr)
          // 1 << (8:u32) is checked at the type it ends up with (settleShift)
          return this.constantShifts.has(expr) ? type : this.constantFits(expr, type)
        }

      case 'UnaryExpr':
        return this.constantFits(expr, this.inferUnary(expr))

      case 'MemberExpr':
        return this.inferMember(expr)

      case 'IndexExpr':
        return this.inferIndex(expr)

      case 'SliceExpr':
        return this.inferSlice(expr)

      case 'CoalesceExpr':
        return this.inferCoalesce(expr)

      // Where it is an if's or an elif's condition, it was decided before
      // the body was checked (decideComptimeIfs): one that is left is
      // anywhere else, which is reserved for evaluation at compile time.
      case 'ComptimeExpr':
        this.error(expr.span.start, COMPTIME_ONLY_CONDITION)
        return this.inferExpr(expr.expr)

      case 'TupleExpr':
        return this.inferTuple(expr)

      case 'TypeExpr': {
        const shown = expr.type.kind === 'TypeRef' ? expr.type.name : typeToString(this.resolveType(expr.type))
        this.error(expr.span.start, `'${shown}' is a type; a type can only be passed for a comptime parameter`)
        return RECOVERY
      }

      case 'ArrayExpr':
        return this.inferArray(expr, typedByContext)

      case 'RepeatExpr':
        return this.inferRepeat(expr)

      case 'GroupExpr':
        return this.inferExpr(expr.expr)

      case 'SizeofExpr':
        return this.inferSizeof(expr)

      case 'SizeofDataExpr':
        return primitive('u32')

      case 'IfExpr':
        return this.inferIf(expr)

      case 'MatchExpr':
        return this.inferMatch(expr)

      case 'CastExpr': {
        // Explicit cast - always returns the target type (may generate conversion code)
        const named = ungrouped(expr.expr)
        if (named.kind === 'IdentExpr') this.worded.add(named)
        const from = this.inferExpr(expr.expr)
        const to = this.resolveType(expr.type)
        const problem = this.castProblemOf(expr.expr, from, to)
        // The cast & is before, `&p[k] as T`, says what was meant.
        if (problem) this.error(expr.span.start, `${problem}${this.underAddress.has(expr) ? this.castPrecedence(expr) : ''}`)
        return to
      }

      case 'AnnotationExpr': {
        // Type annotation - use bidirectional type checking to propagate type down
        // This allows [1,2,3]:[]i8 to know each element should be i8
        let annotationType = this.resolveType(expr.type)
        this.checkExpr(expr.expr, annotationType)
        // Fill in inferred size from literal if annotation has inferred size
        if (annotationType.kind === 'array' && annotationType.sizes?.includes('_')) {
          const literalSize = this.getLiteralSize(expr.expr)
          if (typeof literalSize === 'number') {
            annotationType = array(
              annotationType.element,
              annotationType.sizes.map(s => s === '_' ? literalSize : s),
            )
          }
        }
        if (annotationType.kind === 'pointer' && annotationType.pointee.kind === 'array' &&
            annotationType.pointee.sizes?.includes('_')) {
          const literalSize = this.getLiteralSize(expr.expr)
          if (typeof literalSize === 'number') {
            annotationType = pointer(
              array(annotationType.pointee.element, annotationType.pointee.sizes.map(s => s === '_' ? literalSize : s)),
              annotationType.mutable,
            )
          }
        }
        return annotationType
      }
    }
  }

  inferLiteral(expr: AST.LiteralExpr, typedByContext = false): ResolvedType {
    switch (expr.value.kind) {
      case 'int':
        return comptimeInt(expr.value.value)

      case 'float':
        return comptimeFloat(expr.value.value, expr.value.f32)

      case 'string': {
        // String literals have known length at compile time
        // Default to *[N]u8 - pointer to N-byte array; `mut "ab"` is a
        // writable copy of its own, a *mut [N]u8.
        const len = expr.value.bytes.length
        if (!typedByContext && expr.dataId === undefined) this.unplaced.push(expr)
        return pointer(array(primitive('u8'), [len]), !!expr.mut)
      }

      case 'bool':
        return primitive('bool')
    }
  }

  // The names whose refusal as a function value is worded by what they
  // are used for: the operand of a cast or of an operator
  private worded = new WeakSet<AST.IdentExpr>()

  inferIdent(expr: AST.IdentExpr): ResolvedType {
    const sym = this.lookup(expr.name)
    if (!sym) {
      if (PRIMITIVE_NAMES.has(expr.name)) {
        this.error(expr.span.start, `'${expr.name}' is a type; a type can only be passed for a comptime parameter`)
        return RECOVERY
      }
      const unseen = this.unseenName(expr.name, expr.span.start)
      if (unseen) {
        this.error(expr.span.start, unseen)
        return RECOVERY
      }
      // A variant of an enum left out has the enum's error: its use is a
      // refused value. Where what is around it is seen as if it were a
      // constant (besidesLeftOut), it is the number it stands for.
      if (this.leftOutVariants.has(expr.name)) return this.leftOutValue !== null ? comptimeInt(this.leftOutValue) : RECOVERY
      this.error(expr.span.start, this.unknownIdentifier(expr.name))
      return RECOVERY
    }

    // Record this as a reference to the symbol
    this.recordReference(expr.name, expr.span.start)
    this.readAs.set(expr, sym)

    switch (sym.kind) {
      case 'local':
      case 'param':
      case 'return':
        // A variable assigned is given a value of its own type, not of a
        // range a comparison narrowed it to
        return (this.assignedRoots.has(expr) ? undefined : this.narrowedType(expr.name, sym, expr.span.start)) ?? sym.type
      case 'global':
      case 'def':
        return sym.type

      case 'func':
        // A nested function is called, or given at compile time, and never
        // a value (N39).
        if (sym.nested) {
          this.error(expr.span.start, `'${expr.name}' is a nested function: it can only be called, or given for a comptime function parameter`)
          return RECOVERY
        }
        if (sym.alias) {
          // It stands for a function chosen at compile time; there is no
          // value of it to hold or to pass at run time.
          this.error(expr.span.start, `'${expr.name}' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter`)
          return RECOVERY
        }
        // Of functions that share the name, the arguments of a call say
        // which is meant, and a value has none: it would be the first one
        // declared, whatever was wanted of it.
        if (this.shared(expr.name) && sym === this.moduleScope.symbols.get(expr.name)) {
          for (const member of this.overloads.get(expr.name) ?? []) this.recordReference(member, expr.span.start)
          this.error(expr.span.start, `'${expr.name}' is the name of several functions: it can only be called, where the arguments say which one`)
          return RECOVERY
        }
        // Every run-time value is inferred here, and a function has none yet
        // (3.4): a call's callee and a comptime function argument are names
        // looked up, never inferred. Where a constant is wanted, that it is
        // none is the one error (runTimeArgument).
        if (!this.worded.has(expr) && !this.callees.has(expr) && this.runTimeArgument === 0) {
          this.error(expr.span.start, `'${declaredName(expr.name)}' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter`)
          return RECOVERY
        }
        return sym.type

      case 'variant': {
        // A unit variant is a value of its enum. A payload variant's name
        // alone is not: its payload is to be given.
        const e = unwrap(sym.type)
        if (e.kind !== 'enum') return sym.type
        const variant = e.variants[sym.index]
        if (variant.fields !== null) {
          this.error(expr.span.start, `${variant.name} carries a payload: write ${variantForm(variant)}`)
          return RECOVERY
        }
        this.variants.set(expr, sym.index)
        return sym.type
      }

      case 'type':
        // An enum's own name is no value, called or not.
        if (unwrap(sym.type).kind === 'enum') {
          this.error(expr.span.start, enumAsValue(expr.name, unwrap(sym.type) as EnumRT))
          return RECOVERY
        }
        // A type's name is a value only as the callee of its constructor,
        // Point(1, 2). Anywhere else a value is wanted it is the type.
        if (!this.callees.has(expr)) {
          this.error(expr.span.start, `'${expr.name}' is a type; a type can only be passed for a comptime parameter`)
          return RECOVERY
        }
        return sym.type

      case 'typefunc':
        if (sym.valid && !this.contested.has(expr.name)) {
          this.error(expr.span.start, `'${expr.name}' is a generic type: write ${typeFuncForm(sym.decl)}`)
        }
        return RECOVERY

      case 'generic':
        // Where another declaration wanted the name, its uses are not the
        // generic's: the declaration already has the error.
        if (!this.contested.has(expr.name)) {
          this.error(expr.span.start, `generic function '${expr.name}' must be called`)
        }
        return RECOVERY
    }
  }

  // A call is looked at before it is checked, by the call it is an argument
  // or the receiver of, and that one by the next: without a memory each level
  // of a chain would walk all the levels below it again. So a look at a call
  // that is known to check gives its type. A look at one whose errors are
  // listed fails as it did, and so does an attempt at one that failed in an
  // attempt, which keeps nothing of a failure but that it was one. Only a
  // look is cut short: what the check records, it records.
  inferCall(expr: AST.CallExpr): ResolvedType {
    if (this.looking) {
      const settled = this.settled.get(expr)
      if (settled) return settled
      const failed = this.failed.get(expr) ?? (this.attempting && this.refused.has(expr) ? RECOVERY : undefined)
      if (failed) {
        this.errorsReported++
        return failed
      }
    }
    const reported = this.errorsReported
    const type = this.inferCallInner(expr)
    if (this.errorsReported > reported) {
      if (this.attempting) this.refused.add(expr)
      else this.failed.set(expr, type)
    }
    return type
  }

  // Whether a look would be cut short at this call
  private known(call: AST.CallExpr): boolean {
    return this.settled.has(call) || this.failed.has(call) || (this.attempting > 0 && this.refused.has(call))
  }

  private inferCallInner(expr: AST.CallExpr): ResolvedType {
    // x.f(a) is the call f(x, a) where x has no member f.
    if (expr.callee.kind === 'MemberExpr' && expr.callee.member.kind === 'field') {
      const result = this.inferMethodCall(expr, expr.callee.object, expr.callee.member.name)
      if (result) return result
    }
    // A generic comes before the builtins, so that a generic named max or min
    // is the one that is called.
    // `named`: the function the callee stands for, where its name alone does
    // not say which that is.
    let named: (Symbol & { kind: 'func' }) | null = null
    // `required`: the call is of the one function of its name, from the body
    // of an instance.
    let required: string | null = null
    if (expr.callee.kind === 'IdentExpr') {
      const name = expr.callee.name
      const sym = this.lookup(name)
      if (sym?.kind === 'generic') return this.inferGenericCall(expr, sym, name)
      if (sym?.kind === 'typefunc') return this.typeAsValue(expr, sym)
      if (sym?.kind === 'variant') return this.inferVariantCall(expr, sym)
      if (sym?.kind === 'type' && unwrap(sym.type).kind === 'enum') {
        this.recordReference(name, expr.callee.span.start)
        this.error(expr.span.start, enumAsValue(name, unwrap(sym.type) as EnumRT))
        this.inferArgsOfRefused(expr)
        return RECOVERY
      }
      // In an instance a call that the generic's own module has no function
      // for is looked up in the module that started the instance's chain.
      const atSite = (sym === undefined || (sym.kind === 'func' && !sym.alias && sym === this.moduleScope.symbols.get(name))) ? this.callAtSite(expr, name) : null
      if (atSite) {
        if (atSite.length > 1) {
          const member = this.pickOverload(expr, name, atSite)
          if (member === null) return RECOVERY
          this.calledAtSite(expr, member)
          named = this.moduleScope.symbols.get(member) as Symbol & { kind: 'func' }
          this.calls.set(expr, { ...expr, callee: { ...expr.callee, name: member } })
        } else {
          this.calledAtSite(expr, atSite[0])
          const only = this.moduleScope.symbols.get(atSite[0]) as Symbol & { kind: 'func' }
          named = only
          this.calls.set(expr, { ...expr, callee: { ...expr.callee, name: atSite[0] } })
          if (expr.args.filter((a) => a.value).length === only.type.params.length) required = name
        }
      } else if (sym?.kind === 'func' && sym.alias) {
        // A comptime function parameter, in an instance, is the function it
        // was given: the call compiles as a direct call of that one.
        named = sym
        this.calls.set(expr, { ...expr, callee: { ...expr.callee, name: sym.alias } })
        this.recordReference(name, expr.callee.span.start)
        // One that captures takes the variables the instance has for it (N30).
        if (sym.sets && sym.sets.captures.length > 0) {
          const lowered = this.calls.get(expr) as AST.CallExpr
          this.nestedCalls.set(lowered, { callee: sym.alias, captures: sym.sets.captures, writes: sym.sets.writes, returns: sym.type.returns.map((r) => r.type) })
        }
      } else if (sym?.kind === 'func' && sym.nested) {
        // A nested function: a direct call of its wasm function, which
        // takes the variables it captures after the arguments (N23)
        named = sym
        this.recordReference(name, expr.callee.span.start)
        this.nestedCalls.set(expr, { callee: sym.nested.path, captures: sym.nested.captures, writes: sym.nested.writes, returns: sym.type.returns.map((r) => r.type) })
      } else if (sym?.kind === 'func' && sym === this.moduleScope.symbols.get(name)) {
        // Of functions that share the name, the arguments say which is
        // meant.
        const members = this.overloads.get(name) ?? [name]
        if (members.length > 1) {
          const member = this.pickOverload(expr, name, members)
          if (member === null) return RECOVERY
          named = this.moduleScope.symbols.get(member) as Symbol & { kind: 'func' }
          if (member !== name) this.calls.set(expr, { ...expr, callee: { ...expr.callee, name: member } })
          this.recordReference(member, expr.callee.span.start)
        } else if (this.currentInstance && expr.args.filter((a) => a.value).length === sym.type.params.length) {
          // What the body of an instance calls is what it requires of its
          // type arguments: see below, where the arguments are checked.
          named = sym
          required = name
          this.recordReference(name, expr.callee.span.start)
        }
      }
    }
    // A type that is called constructs a value of it: Vec(u32)(p, 0, cap),
    // T(a, b) in an instance, where T was a type parameter, and (T, T)(a, b).
    const built = expr.callee.kind === 'TypeExpr' ? expr.callee.type
      : expr.callee.kind === 'CallExpr' || expr.callee.kind === 'TupleExpr' ? this.typeApplied(expr.callee)
      : null
    if (built) return this.inferConstructor(expr, built)

    // Check for builtin functions first. A function the program declares takes
    // the place of the builtin of the same name.
    if (expr.callee.kind === 'IdentExpr' && !named) {
      const declared = this.lookup(expr.callee.name)?.kind === 'func'
      const builtinResult = declared ? null : this.inferBuiltin(expr, expr.callee.name)
      if (builtinResult !== null) return builtinResult

      // A primitive type has no constructor: u32(x) is no cast, x as u32 is.
      if (PRIMITIVE_NAMES.has(expr.callee.name)) {
        const name = expr.callee.name
        this.error(expr.span.start, `${name} is a primitive type, which has no constructor: to convert a value write x as ${name}`)
        for (const arg of expr.args) {
          if (arg.value && !this.typeApplied(arg.value)) this.inferExpr(arg.value)
        }
        return RECOVERY
      }

      // In an instance, a name that is nothing at all is a function the type
      // arguments were required to bring and did not.
      if (this.currentInstance && !this.lookup(expr.callee.name)) {
        const types = expr.args.flatMap((a) => (a.value ? [this.shownArg(a.value, (value) => this.inferExpr(value))] : []))
        this.requirement(expr.span.start, `no function '${expr.callee.name}' accepts (${types.join(', ')})`)
        return RECOVERY
      }
    }

    if (expr.callee.kind === 'IdentExpr') this.callees.add(expr.callee)
    const calleeType = named ? named.type : this.inferExpr(expr.callee)
    if (named) this.exprTypes.set(expr.callee, calleeType)

    if (calleeType.kind === 'func') {
      // Only a function that is named can be called: the call compiles to
      // a direct call of it. A function held in a variable, a field or a
      // parameter would need an indirect call, which nothing emits.
      const direct = named !== null || (expr.callee.kind === 'IdentExpr' && this.lookup(expr.callee.name)?.kind === 'func')
      if (!direct) {
        this.error(
          expr.span.start,
          `calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: ${signatureText(calleeType)}), can be called`,
        )
      }

      // A function's arguments go to its parameters in order: a name in the
      // call (`f(b: 1)`, `f(b:)`) would say a parameter it does not choose.
      if (expr.args.some((a) => a.name !== null)) {
        const calleeName = expr.callee.kind === 'IdentExpr' ? expr.callee.name : 'a function'
        this.error(expr.span.start, `'${declaredName(calleeName)}' takes positional arguments`)
        for (const arg of expr.args) {
          const value = argValue(arg)
          if (value && !this.typeApplied(value)) this.inferExpr(value)
        }
        return calleeType.returns.length === 0 ? VOID
          : calleeType.returns.length === 1 ? calleeType.returns[0].type
          : tuple(calleeType.returns)
      }

      // Check argument count
      const argCount = expr.args.filter((a) => a.value).length
      if (argCount !== calleeType.params.length) {
        const calleeName = expr.callee.kind === 'IdentExpr' ? `'${expr.callee.name}' ` : ''
        this.error(expr.span.start, `${calleeName}expected ${this.counted(expr, calleeType.params.length, argCount)}`)
      }

      // Use bidirectional type checking for arguments
      // This allows log("message") to propagate *[!u8] to the string literal
      const listed = this.errors.length
      const reported = this.errorsReported
      const mistakes = this.literalMistakes
      let argIndex = 0
      for (const arg of expr.args) {
        if (arg.value && argIndex < calleeType.params.length) {
          const paramType = calleeType.params[argIndex].type
          this.checkExpr(arg.value, paramType, this.place(expr, argIndex))
          argIndex++
        }
      }
      if (required !== null && this.errorsReported > reported && this.literalMistakes === mistakes && this.notAccepted(expr, required, listed)) return RECOVERY

      // Return type of function
      const result = calleeType.returns.length === 0 ? VOID
        : calleeType.returns.length === 1 ? calleeType.returns[0].type
        // Multiple returns become a tuple
        : tuple(calleeType.returns)
      if (this.picked.get(expr) && this.errorsReported === reported) this.settled.set(expr, result)
      return result
    }

    // Constructor call (type used as function): each argument is checked against
    // its field, by position or by name (Point(x: 1, y: 2)), so literals and
    // expressions inside it get concrete types.
    // A `type` that names another name for a struct (type IntVec = Vec(u32))
    // constructs what that one does.
    // Only a type constructs: a value of a struct type (p(1, 2)) is not one.
    const namesType = expr.callee.kind === 'IdentExpr' && this.lookup(expr.callee.name)?.kind === 'type'
    const struct = unwrap(calleeType)
    if (namesType && struct.kind === 'tuple') {
      const given = this.checkFieldArgs(expr.args, expr.span.start, struct, (expr.callee as AST.IdentExpr).name)
      // With names among the arguments, it compiles as the tuple of its
      // arguments, each going to its field, as a generic type's does.
      if (expr.args.some((a) => a.name !== null)) this.constructAsTuple(expr, given)
      return calleeType
    }
    // A name for a number (type Count = u32) has no constructor: the cast
    // converts to it.
    if (namesType && struct.kind === 'primitive' && calleeType !== RECOVERY) {
      const name = (expr.callee as AST.IdentExpr).name
      this.error(expr.span.start, `${name} is ${typeToString(struct)}, which has no constructor: to convert a number write x as ${name}`)
      for (const arg of expr.args) {
        if (arg.value && !this.typeApplied(arg.value)) this.inferExpr(arg.value)
      }
      return RECOVERY
    }

    if (calleeType === RECOVERY) return RECOVERY
    // x.f(a) where f is a field of x that cannot be called, and a function f
    // is there: the field won, and the function was likely meant.
    const field = expr.callee.kind === 'MemberExpr' && expr.callee.member.kind === 'field' ? expr.callee.member.name : null
    const hidden = field === null ? undefined : this.lookup(field)
    if (field !== null && (hidden?.kind === 'func' || hidden?.kind === 'generic')) {
      this.recordReference(field, expr.callee.span.end - field.length)
      this.error(
        expr.span.start,
        `cannot call non-function type: ${typeToString(calleeType)} ('${field}' is a field here, and a field wins over the function '${field}': write ${field}(...))`,
      )
      for (const arg of expr.args) {
        if (arg.value && !this.typeApplied(arg.value)) this.inferExpr(arg.value)
      }
      return RECOVERY
    }
    this.error(expr.span.start, `cannot call non-function type: ${typeToString(calleeType)}`)
    return RECOVERY
  }

  // A variant's constructor, Rgb(1, 2, 3): its payload's fields given as a
  // struct constructor's are, by position or by name. It compiles as the
  // tag, then the tuple of its arguments (TypeCheckResult.payloads), each
  // value going to its field.
  private inferVariantCall(expr: AST.CallExpr, sym: Symbol & { kind: 'variant' }): ResolvedType {
    const name = (expr.callee as AST.IdentExpr).name
    this.recordReference(name, expr.callee.span.start)
    const e = unwrap(sym.type)
    if (e.kind !== 'enum') {
      this.inferArgsOfRefused(expr)
      return RECOVERY
    }
    const variant = e.variants[sym.index]
    if (variant.fields === null) {
      this.error(expr.span.start, `${name} is a unit variant: write ${name}, without parentheses`)
      this.inferArgsOfRefused(expr)
      return RECOVERY
    }
    const payload = tuple(variant.fields)
    const given = this.checkFieldArgs(expr.args, expr.span.start, payload, name)
    const args: AST.TupleExpr = { kind: 'TupleExpr', elements: expr.args, span: expr.span }
    this.payloads.set(expr, args)
    this.exprTypes.set(args, payload)
    if (given.every((a) => a.length === 1)) this.recordFieldOrder(args, given)
    this.variants.set(expr, sym.index)
    return sym.type
  }

  // The arguments of a call that is refused, inferred for what they name
  // (rename finds them) and for their own errors: a type among them is part
  // of the same mistake.
  private inferArgsOfRefused(expr: AST.CallExpr): void {
    for (const arg of expr.args) {
      const value = argValue(arg)
      if (value && !this.typeApplied(value)) this.inferExpr(value)
    }
  }

  // The values of a (ptr, len) literal that is a slice, pointer first: by
  // place, or by name where it has names (len: n, ptr: p). Null for a part
  // that is not there; a name a slice has no part of is reported, as is a
  // part given twice.
  private sliceParts(expr: AST.TupleExpr, type: ResolvedType, prefix: string): (AST.Expr | null)[] {
    const values = expr.elements.map(argValue)
    this.fieldOrder.delete(expr)
    if (!namedLiteral(expr)) return values
    const names = ['ptr', 'len']
    const order = expr.elements.map((element, i) => (element.name === null ? i : names.indexOf(element.name)))
    const unknown = order.findIndex((part) => part < 0)
    if (unknown >= 0) {
      this.error(expr.elements[unknown].span.start, `${prefix}field '${expr.elements[unknown].name}' not found in ${typeToString(type)}: a slice's fields are ptr and len`)
      return [null, null]
    }
    if (order[0] === order[1]) {
      this.error(expr.elements[1].span.start, `${prefix}${typeToString(type)}: field '${names[order[1]]}' is given twice`)
      return [null, null]
    }
    if (order[0] === 1) {
      this.fieldOrder.set(expr, [1, 0])
      return [values[1], values[0]]
    }
    return values
  }

  // The arguments of a constructor, or the elements of a tuple literal with
  // names among them, each against the field it is for: an argument with a
  // name is for the field of that name, and one without is for the field at
  // its place. Gives the arguments each field was given, in the order of the
  // fields. `at` is where a count that is not the struct's is reported. A
  // constructor's arguments say which field they are checked for; a
  // literal's elements are checked as they are where the literal is.
  private checkFieldArgs(args: AST.Arg[], at: number, struct: TupleRT, shown: string, prefix = '', literal = false): AST.Arg[][] {
    const before = this.errorsReported
    const given = new Map<ResolvedField, AST.Arg[]>()
    if (args.length !== struct.fields.length) {
      // Too few: the fields that no value is for are named.
      const meant = args.map((arg, i) => (arg.name ? struct.fields.find((f) => f.name === arg.name) : struct.fields[i]))
      const missing = struct.fields.filter((f) => !meant.includes(f)).map((f) => f.name)
      const unnamed = missing.some((name) => name === null)
      const hint = args.length < struct.fields.length && missing.length > 0 && !unnamed ? `: no value for ${spoken(missing as string[])}` : ''
      this.error(
        at,
        `${prefix}${shown} expects ${struct.fields.length} field${struct.fields.length === 1 ? '' : 's'}, got ${args.length}${hint}`,
      )
    }
    args.forEach((arg, i) => {
      // `x:` is shorthand for `x: x`: check the variable it names.
      const value = argValue(arg)
      if (!value) return
      const field = arg.name ? struct.fields.find((f) => f.name === arg.name) : struct.fields[i]
      if (field) {
        if (arg.name) this.usedField(field, arg.span.start)
        given.set(field, [...(given.get(field) ?? []), arg])
        this.checkExpr(value, field.type, literal ? undefined : `field ${field.name ?? i}`)
      } else {
        // A tuple whose fields have no names takes its values by position.
        // The fields it has are named, or a tuple whose fields have no names
        // takes its values by position.
        const names = struct.fields.map((f) => f.name)
        const hint = names.every((name) => name === null) ? ', whose fields have no names: give the values by position'
          : names.length === 1 ? `, whose only field is ${names[0]}`
          : names.every((name) => name !== null) ? `, whose fields are ${spoken(names as string[])}` : ''
        if (arg.name) this.error(arg.span.start, `${prefix}field '${arg.name}' not found in ${shown}${hint}`)
        this.inferExpr(value)
      }
    })
    const fields = struct.fields.map((f) => given.get(f) ?? [])
    // As many arguments as fields, each for a field there is: then one
    // field has two of them, Pt(1, q: 2), and another none.
    const twice = fields.findIndex((args) => args.length > 1)
    if (twice >= 0 && this.errorsReported === before) {
      this.error(fields[twice][1].span.start, `${prefix}${shown}: field '${struct.fields[twice].name ?? twice}' is given twice`)
    }
    return fields
  }

  // A constructor compiles as the tuple of its arguments as written, and a
  // tuple literal is that tuple already: where each field is given once,
  // the element that gives it is recorded when it is not the one at its
  // place (fieldOrder). The elements are computed in the order they are
  // written, and each value goes to its field.
  private recordFieldOrder(tuple: AST.TupleExpr, given: AST.Arg[][]): void {
    const order = given.every((args) => args.length === 1) ? given.map(([arg]) => tuple.elements.indexOf(arg)) : null
    // A literal checked again, against another type, is what the last check says.
    if (order && order.some((element, field) => element !== field)) this.fieldOrder.set(tuple, order)
    else this.fieldOrder.delete(tuple)
  }

  private constructAsTuple(expr: AST.CallExpr, given: AST.Arg[][]): void {
    if (!given.every((args) => args.length === 1)) return
    const tuple: AST.TupleExpr = { kind: 'TupleExpr', elements: expr.args, span: expr.span }
    this.calls.set(expr, tuple)
    this.recordFieldOrder(tuple, given)
  }

  // Vec(u32)(p, 0, cap), or T(a, b) in an instance: a value of the type the
  // callee is, built from its fields by position or by name. It compiles as
  // the tuple of its arguments, each going to its field, which is what the
  // same struct written out as a literal compiles as.
  private inferConstructor(expr: AST.CallExpr, built: AST.Type): ResolvedType {
    const fail = (message?: string): ResolvedType => {
      if (message) this.error(expr.span.start, message)
      // A type among the arguments, T(u8), is part of the same mistake.
      for (const arg of expr.args) {
        const value = argValue(arg)
        if (value && !this.typeApplied(value)) this.inferExpr(value)
      }
      return RECOVERY
    }
    const before = this.errorsReported
    const type = this.resolveType(built)
    if (type === RECOVERY || this.errorsReported > before) return fail()
    const struct = unwrap(type)
    if (struct.kind === 'enum') return fail(enumAsValue(typeToString(type), struct))
    if (struct.kind !== 'tuple') {
      return fail(`${typeToString(type)} is not a struct or tuple type: it has no constructor; to convert a number write x as T`)
    }
    this.constructAsTuple(expr, this.checkFieldArgs(expr.args, expr.span.start, struct, typeToString(type)))
    return type
  }

  // A generic type where a value is expected: applied, it is a type like any
  // other; called without its type arguments, it is not yet one.
  private typeAsValue(expr: AST.CallExpr, sym: Symbol & { kind: 'typefunc' }): ResolvedType {
    const name = (expr.callee as AST.IdentExpr).name
    this.recordReference(name, expr.callee.span.start)
    const applied = this.typeApplied(expr)
    if (applied) {
      this.error(expr.span.start, `'${typeText(applied)}' is a type; a type can only be passed for a comptime parameter`)
    } else {
      if (sym.valid && !this.contested.has(name)) {
        this.error(expr.span.start, `'${name}' is a generic type: write ${typeFuncForm(sym.decl)}`)
      }
      for (const arg of expr.args) {
        const value = argValue(arg)
        if (value && !this.typeApplied(value)) this.inferExpr(value)
      }
    }
    return RECOVERY
  }

  // Reports what a call asks for and nothing provides. In an instance that
  // is something its body requires of the type arguments, and it is said
  // once for the instance, however many of its calls ask for it.
  private requirement(offset: number, message: string): void {
    if (this.currentInstance) {
      const said = this.atSource(offset, message).message
      if (this.errors.some((e) => e.message === said)) {
        this.errorsReported++
        return
      }
    }
    this.error(offset, message)
  }

  // An argument as a message about its call lists it: by its type, or, where
  // a type was written for a comptime parameter, by that type.
  private shownArg(arg: AST.Expr, typeOf: (arg: AST.Expr) => ResolvedType): string {
    const written = this.typeApplied(arg)
    return written ? typeText(written) : typeToString(typeOf(arg))
  }

  // What a message calls the argument at `index` of a call: its place as the
  // call was written. Of x.f(a), which is held as f(x, a), x is the receiver
  // and a the first argument.
  private place(call: AST.CallExpr, index: number): string {
    const receiver = this.receivers.get(call)
    if (!receiver) return `argument ${index + 1}`
    const slot = call.args.findIndex((a) => a.value === receiver)
    return index === slot ? 'receiver' : `argument ${index < slot ? index + 1 : index}`
  }

  // "2 arguments, got 3", counted as the call was written: the receiver of
  // x.f(a) is not one of what stands in the parentheses.
  private counted(call: AST.CallExpr, wanted: number, got: number, between = ', '): string {
    const plural = (n: number) => `${n} argument${n === 1 ? '' : 's'}`
    if (!this.receivers.has(call)) return `${plural(wanted)}${between}got ${got}`
    // A function that takes nothing has no place for a receiver either.
    if (wanted === 0) return `${plural(0)}${between}got ${got}: the receiver is one`
    return `${plural(wanted - 1)} after the receiver${between}got ${got - 1}`
  }

  // A call of `name` with its type arguments written, as a message shows it:
  // in the form the call has, f(u32, ...) or x.f(u32, ...).
  private written(call: AST.CallExpr, name: string, typeArgs: string[], values: number): string {
    const receiver = this.receivers.get(call)
    const rest = values - (receiver ? 1 : 0) > 0 ? ', ...' : ''
    const before = !receiver ? '' : receiver.kind === 'IdentExpr' ? `${receiver.name}.` : '.'
    return `${before}${name}(${typeArgs.join(', ')}${rest})`
  }

  // Which of the functions that share a name a call means: the one whose
  // parameter types are the types of the arguments that have one, where the
  // others (untyped literals) fit, or else the only one the arguments can be
  // passed to. Null, with the error reported, when there is none or more
  // than one.
  private pickOverload(expr: AST.CallExpr, name: string, members: readonly string[]): string | null {
    const args = expr.args.flatMap((a) => (a.value ? [a.value] : []))
    const fail = (message?: string): null => {
      if (!this.attempting) this.picked.set(expr, null)
      if (message) this.requirement(expr.span.start, message)
      // A call that failed is still a use of what it tried to call.
      for (const member of members) this.recordReference(member, expr.callee.span.start)
      for (const arg of args) this.inferExpr(arg)
      return null
    }
    const known = this.picked.get(expr)
    if (known) return known
    if (known === null) return fail()

    // What each argument is by itself. One that is nothing by itself takes
    // no part in the first step: an `if` whose branches are literals of two
    // shapes has a type only where a parameter gives it one.
    const alone = args.map((arg) => this.alone(arg))
    const types = alone.flatMap((type) => type ?? [])
    const typed = types.length === args.length

    const offered = members.flatMap((member) => {
      const sym = this.moduleScope.symbols.get(member)
      return sym?.kind === 'func' && sym.type.params.length === args.length ? [{ member, params: sym.type.params }] : []
    })
    // A typed integer is never made a float to pick a function: only an
    // untyped literal adapts (#364). gt(x, 2.5) with x a u32 is no call of
    // gt(f64, f64). An argument that takes its type from the parameter (an
    // if, a match, a ??) makes a float of each typed integer it gives as
    // well: g(if b { x } else { 2.5 }) is no call of g(f64) either.
    // So does a part of a literal for a float part of the parameter, at any
    // depth: g((x, 2.5)) is no call of g((f64, f64)). Each leaf's type is
    // the one the look at its argument found, in its branch, where the names
    // the branch declares are seen.
    const leafType = (leaf: AST.Expr): ResolvedType | undefined => this.exprTypes.get(leaf)
    // A branch whose value cannot be reached gives none: one that exits, or
    // that leaves before its last statement (if b { return 7  x })
    const exits = (body: AST.FuncBody | AST.Expr) => bodyExits(body, this.exhaustive) ||
      (body.kind === 'Block' && body.stmts.some((st) => bodyExits({ ...body, stmts: [st] }, this.exhaustive)))
    // The integer in `arg` that `param` would make a float, if any
    // The integer in `arg` that `param` would make a float, if any, and the
    // float it would be made
    type Floated = { leaf: AST.Expr; float: ResolvedType }
    const floatedIn = (arg: AST.Expr, param: ResolvedType): Floated | undefined => {
      const p = unwrap(param)
      for (const leaf of valueLeaves(arg, exits)) {
        const parts = partsFor(leaf, p, this.isConstructor(leaf))
        if (parts) {
          const found = parts.map(([part, type]) => floatedIn(part, type)).find((e) => e)
          if (found) return found
          continue
        }
        const type = leafType(leaf)
        const float = type !== undefined && hasOwnType(type) ? intWhereFloat(type, p) : null
        if (float) return { leaf, float }
      }
      return undefined
    }
    const floatedAt = new Map<(typeof offered)[number], (Floated | undefined)[]>()
    const floated = (c: (typeof offered)[number]) => {
      const leaves = floatedAt.get(c) ?? c.params.map((p, i) => floatedIn(args[i], p.type))
      floatedAt.set(c, leaves)
      return leaves.findIndex((leaf) => leaf !== undefined)
    }
    // For a message: an if or a match is shown as the integer it gives
    const intLeaf = args.map((arg) => valueLeaves(arg, exits).find((leaf) => {
      const type = leafType(leaf)
      return leaf !== arg && type !== undefined && hasOwnType(type) && isInteger(type)
    }))
    const candidates = offered.filter((c) => floated(c) < 0)
    // The type of a value that is only known to lie in a range (a loop
    // counter that is a u32#12) is its type without the range, unless a
    // parameter asks for that very range.
    const key = (type: ResolvedType) => (hasOwnType(type) ? canonicalKey(type) : null)
    const same = (param: ResolvedType, arg: ResolvedType) => key(arg) !== null && key(arg) === key(param)
    // An argument without a type of its own (a literal, or one that is
    // nothing by itself) is exact wherever it fits: gt(x, 10) with x a u32
    // is gt(u32, u32), not gt(f64, f64), which would convert x. So is a
    // tuple of typed values and literals where its typed values are exact:
    // f((x, 1)) is f((u32, u32)). Functions that are exact alike are as
    // ambiguous as before.
    const own = alone.map((type) => (type && hasOwnType(type) ? type : null))
    // A tuple literal with names gives a struct's fields by name, in any
    // order (2.8): (y: 2, x: n) is a (x: u8, y: u8) as (x: n, y: 2) is.
    const laid = (param: ResolvedType, i: number, type: ResolvedType) => (namedLiteral(args[i]) ? byFieldNames(param, type) : type)
    // `as` sees each argument's type beside its parameter's
    type As = (type: ResolvedType, param: ResolvedType) => ResolvedType
    const exactParts = (param: ResolvedType, arg: ResolvedType | null, as: As) => {
      if (arg === null) return true
      // A literal filled to the parameter is exact there in every step: only
      // what is typed in it is seen through (#134).
      const filled = literalsAs(param, arg)
      // `as` sees the typed parts before the literals are filled, so it
      // takes no range a literal is filled to: (a, 3) with a: u32#8 is
      // exact for a (u32, u32#4).
      return !hasOwnType(filled) || same(param, filled) || same(param, as(filled, param)) || same(param, literalsAs(param, as(arg, param)))
    }
    const exact = (as: As, lay = laid) =>
      candidates.filter(
        (c) =>
          c.params.every((p, i) => own[i] === null || same(p.type, as(lay(p.type, i, own[i] as ResolvedType), p.type))) &&
          c.params.every((p, i) => own[i] !== null ||
            (this.fits(args[i], p.type) && exactParts(p.type, alone[i] && lay(p.type, i, alone[i]), as))),
      )
    let found = exact((type) => type)
    if (found.length !== 1) found = exact(withoutRanges)
    // A *mut argument is exact for a const parameter where no function takes
    // the *mut (#222), as a ranged value is for the plain type: argument by
    // argument, so that one given for a *mut parameter stays exact there.
    // A name for the pointer or slice type is seen through.
    const mutable = (type: ResolvedType) => {
      const u = unwrap(type)
      return (u.kind === 'pointer' || u.kind === 'slice') && !!u.mutable
    }
    const asConst: As = (type, param) => {
      if (!mutable(type) || mutable(param)) return withoutRanges(type)
      return withoutRanges({ ...(unwrap(type) as PointerRT | SliceRT), mutable: false })
    }
    if (found.length !== 1) found = exact(asConst)
    // A tuple literal gives a struct's fields by name or by place wherever it
    // stands, inside another literal and behind & too, and with no names at
    // all: s((n: k, at: (y: 1, x: 2))), k(&(y: 1, x: n)) and g((n, 1)) are
    // exact for the function whose fields their typed parts are. Asked only
    // where the steps before found no one function, so no call they settle
    // changes.
    const deep = (param: ResolvedType, i: number, type: ResolvedType) => laidLiteral(args[i], param, type)
    if (found.length !== 1) found = exact((type) => type, deep)
    if (found.length !== 1) found = exact(withoutRanges, deep)
    // Else the one function the arguments can be passed to (that makes no
    // integer a float)
    const fitting = found.length === 1 ? found : offered.filter((c) => args.every((arg, i) => this.fits(arg, c.params[i].type)))
    if (found.length !== 1) found = fitting.filter((c) => floated(c) < 0)
    if (found.length !== 1) {
      const convert = found.length === 0 && fitting.length > 0 ? floated(fitting[0]) : -1
      // An argument that is nothing by itself, and that no one function gives
      // a type: what is wrong with it is what there is to say.
      if (!typed && convert < 0) return fail()
      // An argument whose integer is what no function takes is shown as that
      // integer: g(if b { x } else { 2.5 }) is a g(u32) as g(x) is.
      const shownAt = (arg: AST.Expr, i: number): string => {
        const leaf = intLeaf[i]
        const type = leaf && !(alone[i] && isInteger(alone[i] as ResolvedType)) ? withoutRanges(leafType(leaf) as ResolvedType) : alone[i]
        return type ? this.shownArg(type === alone[i] ? arg : (leaf as AST.Expr), () => type) : (exprText(arg) ?? '...')
      }
      const shown = args.map(shownAt).join(', ')
      const floatedHere = convert < 0 ? undefined : floatedAt.get(fitting[0])?.[convert]
      const leaf = floatedHere?.leaf
      const why = !floatedHere || !leaf ? ''
        : `: an integer is made a float only with as, as in ${exprText(leaf) ?? this.place(expr, convert)} as ${typeToString(floatedHere.float)}`
      return fail(found.length === 0 ? `no function '${name}' accepts (${shown})${why}` : `'${name}' is ambiguous for (${shown})`)
    }
    this.picked.set(expr, found[0].member)
    return found[0].member
  }

  // The type an expression has by itself, or null where it has an error of
  // its own, which is not reported: whoever asks goes on to check the
  // expression, against a type that may be the one thing it lacked. A call
  // lacks nothing: it is what it is whatever is expected of it, and its
  // errors are reported here.
  private alone(expr: AST.Expr): ResolvedType | null {
    const look = () => {
      const reported = this.errorsReported
      const type = this.inferExpr(expr)
      return this.errorsReported > reported || unresolved(type) ? null : type
    }
    if (expr.kind !== 'CallExpr') return this.attempt(expr, look)
    const settled = this.settled.get(expr)
    if (settled) return settled
    if (this.failed.has(expr) || (this.attempting && this.refused.has(expr))) return null
    return this.untraced(expr, look)
  }

  // In an instance, arguments that the one function of a name does not take
  // are something the body requires of the type arguments and they do not
  // bring: one error, in place of the one each argument was given (those
  // listed from `listed` on). Only where each argument is something by
  // itself: an error of its own stays as it is.
  private notAccepted(expr: AST.CallExpr, name: string, listed: number): boolean {
    const args = expr.args.flatMap((a) => (a.value ? [a.value] : []))
    const types = args.flatMap((arg) => this.alone(arg) ?? [])
    if (types.length !== args.length) return false
    this.errors.length = listed
    const shown = args.map((arg, i) => this.shownArg(arg, () => types[i])).join(', ')
    this.requirement(expr.span.start, `no function '${name}' accepts (${shown})`)
    return true
  }

  // Whether an argument can be passed for a parameter of this type: it is
  // checked as the argument of a call is, and nothing of the check stays.
  private fits(arg: AST.Expr, type: ResolvedType): boolean {
    return this.attempt(arg, () => {
      const reported = this.errorsReported
      this.checkExpr(arg, type)
      return this.errorsReported === reported
    })
  }

  // x.f(a, b) where x has no member f is the call f(x, a, b): the receiver is
  // the first argument that is not a comptime one, passed as it is written.
  // Gives the type of that call, or null where f is a member of x and the
  // call is one of that member's value.
  private inferMethodCall(expr: AST.CallExpr, receiver: AST.Expr, name: string): ResolvedType | null {
    // What is said of the call is said at the method's name: the calls of a
    // chain all start where the chain does.
    const at = expr.callee.span.end - name.length
    const fail = (message?: string): ResolvedType => {
      if (!this.attempting) this.methodCalls.set(expr, 'failed')
      if (message) this.requirement(at, message)
      this.inferExpr(receiver)
      for (const arg of expr.args) {
        if (arg.value && !this.typeApplied(arg.value)) this.inferExpr(arg.value)
      }
      return RECOVERY
    }
    let call = this.methodCalls.get(expr)
    if (call === 'member') return null
    if (call === 'failed') return fail()
    if (!call) {
      // A chain is looked at from where it starts: each of its calls then
      // looks no further down than the call before it.
      const below: AST.CallExpr[] = []
      for (let r = receiver; r.kind === 'CallExpr' && r.callee.kind === 'MemberExpr' && !this.known(r); r = r.callee.object) {
        below.push(r)
      }
      for (let i = below.length - 1; i > 0; i--) this.alone(below[i])
      // Members win, so the receiver's type is needed before anything else.
      // A receiver that is nothing by itself has no members to speak of: it
      // may still be what the function's first parameter takes, as the same
      // expression is when it is written as the first argument.
      const type = this.alone(receiver)
      if (type && hasMember(type, name)) {
        this.methodCalls.set(expr, 'member')
        return null
      }

      // The call is written out with the method's name where it stands, so
      // that what is said about the callee is said there, and so that each
      // call of a chain, which all start where the chain does, has a place
      // of its own.
      const callee: AST.IdentExpr = { kind: 'IdentExpr', name, span: { start: at, end: expr.callee.span.end } }
      const self: AST.Arg = { kind: 'Arg', name: null, value: receiver, span: receiver.span }
      const sym = this.lookup(name)
      const slot = sym?.kind === 'generic' ? receiverSlot(sym.decl, expr.args.length + 1) : 0
      call = {
        kind: 'CallExpr',
        callee,
        args: [...expr.args.slice(0, slot), self, ...expr.args.slice(slot)],
        span: { start: at, end: expr.span.end },
      }
      this.receivers.set(call, receiver)
      // A builtin is a function too, unless something of the program has
      // its name. In an instance, so is a function of the site's (see
      // callAtSite), which the call finds for itself.
      const inst = this.currentInstance
      const atSite = !sym && inst !== null && inst.site !== this && !BUILTIN_NAMES.has(name) && !PRIMITIVE_NAMES.has(name) && this.atSite(inst, name).length > 0
      // A variable with a builtin's name hides nothing (10): max.max(4) is
      // max(max, 4), the builtin.
      const value = sym?.kind === 'local' || sym?.kind === 'param' || sym?.kind === 'return' || sym?.kind === 'global' || sym?.kind === 'def'
      const callable = sym?.kind === 'generic' || sym?.kind === 'func' || ((!sym || value) && BUILTIN_NAMES.has(name)) || atSite
      // With nothing that could take it, what is wrong with the receiver is
      // all there is to say. Functions that share the name and a generic
      // find that out for themselves.
      const single = sym?.kind === 'func' && !this.shared(name) ? sym : null
      const first = single?.type.params[0]?.type
      if (!type && (!callable || (single && !(first && this.fits(receiver, first))))) {
        // The function is named all the same, as it is in f(x) with x wrong:
        // it is used, and the editor finds it there.
        if (single) this.recordReference(name, at)
        return fail()
      }
      if (!callable && type) {
        // A variable of the name hides a function of it, as in name(x)
        if (value && sym) {
          const what = sym.kind === 'param' ? 'parameter' : sym.kind === 'global' ? 'global' : sym.kind === 'def' ? 'def' : 'variable'
          return fail(`no field '${name}' on type ${typeToString(type)}, and '${name}' here is the ${what} ${name}: ${typeToString(sym.type)}, which is no function`)
        }
        const types = [typeToString(type), ...expr.args.flatMap((a) => (a.value ? [this.shownArg(a.value, (value) => this.peek(value))] : []))]
        return fail(`no field '${name}' on type ${typeToString(type)}, and no function '${name}' accepts (${types.join(', ')})`)
      }
      // A value has no address, and none is taken for it.
      const pointer = sym && type ? this.pointerWanted(sym, name, expr.args, receiver, type) : null
      if (pointer && type) {
        this.recordReference(name, at)
        return fail(`${name} takes ${pointer} first; the receiver is a ${typeToString(type)}, which is held in registers and has no address`)
      }
      this.methodCalls.set(expr, call)
    }
    this.calls.set(expr, call)
    const reported = this.errorsReported
    const result = this.inferExpr(call)
    // A builtin's value can be a constant, which is more than its type.
    if (this.errorsReported === reported && this.lookup(name)) this.settled.set(expr, result)
    return result
  }

  // In an instance whose chain was started by another module's code: where
  // the generic's own module has no function of this name that takes the
  // call's arguments, the site's functions of the name, under the names
  // this module calls them by (hash@main); null where the call is the
  // module's own. A library's functions come first and cannot be replaced
  // from outside, and only the callee of a call is looked up at the site:
  // the types, globals and helpers of a generic's body are always its own
  // module's. The instance is then the site's own (see Instance.usedSite).
  private callAtSite(expr: AST.CallExpr, name: string): string[] | null {
    const inst = this.currentInstance
    const site = inst?.site
    if (!inst || !site || site === this) return null
    const own = this.lookup(name)
    // A builtin and a cast are the language's: where the generic's module
    // has no function of the name, they answer, whatever the site declares.
    if (!own && (BUILTIN_NAMES.has(name) || PRIMITIVE_NAMES.has(name))) return null
    if (own?.kind === 'func') {
      const args = expr.args.flatMap((a) => (a.value ? [a.value] : []))
      const takes = (member: string) => {
        const sym = this.moduleScope.symbols.get(member)
        return sym?.kind === 'func' && sym.type.params.length === args.length && args.every((arg, i) => this.fits(arg, sym.type.params[i].type))
      }
      if ((this.overloads.get(name) ?? [name]).some(takes)) return null
    }
    // What the call is depends on the site from here, also where the site
    // has nothing of the name: another site may have the function.
    const members = this.atSite(inst, name)
    if (members.length === 0) return null
    const bound = new Map<string, string>()
    this.siteMembers.set(expr, bound)
    return members.map((member) => {
      const sym = site.moduleScope.symbols.get(member) as Symbol & { kind: 'func' }
      const alias = this.externFunc(site, member)
      if (!this.moduleScope.symbols.has(alias)) this.moduleScope.symbols.set(alias, { kind: 'func', type: sym.type })
      bound.set(alias, member)
      return alias
    })
  }

  // For each call callAtSite looked up, the site's name each alias it gave
  // stands for there. Per call: one function the site imports under two
  // names is one alias, and the name is the one this call used.
  private siteMembers = new WeakMap<AST.CallExpr, Map<string, string>>()

  // The site's function a call of an instance's body is, by the alias it is
  // called by here: used by the instance, though nothing in its own module
  // calls it. Only the one the call picks, of the functions of its name (#139).
  private calledAtSite(expr: AST.CallExpr, alias: string): void {
    const inst = this.currentInstance
    const site = inst?.site
    const member = this.siteMembers.get(expr)?.get(alias)
    if (!inst || !site || member === undefined) return
    const calls = site.calledFromInstances.get(member) ?? []
    const call = { path: this.filePath ?? '', offset: expr.callee.span.start % INSTANCE_STRIDE, label: inst.label }
    if (!calls.some((c) => c.path === call.path && c.offset === call.offset)) calls.push(call)
    site.calledFromInstances.set(member, calls)
  }

  // The functions of the name an instance's site has for a call of its body,
  // by their names there. The instance depends on the site from then on, and
  // holds what was found by the names the body calls them (see sharedWith).
  private atSite(inst: Instance, name: string): string[] {
    const site = inst.site
    const members = site.functionsNamed(name)
    inst.usedSite = true
    inst.lookedUp.set(name, members.map((member) => this.externName(site.originOf(member))))
    return members
  }

  // Whether an instance made for one site's code is what another site's
  // code would get: each name its body, and the body of each instance it
  // calls, looked up at its site stands for the same functions at this one.
  // A generic's module is a site of its own that looks up nothing.
  private sharedWith(inst: Instance, site: CheckContext): boolean {
    const seen = new Set<Instance>()
    const alike = (one: Instance): boolean => {
      if (seen.has(one)) return true
      seen.add(one)
      for (const [name, found] of one.lookedUp) {
        const there = site === one.owner ? [] : site.functionsNamed(name)
        const names = there.map((member) => one.owner.externName(site.originOf(member)))
        if (names.length !== found.length || names.some((n, i) => n !== found[i])) return false
      }
      return one.requests.every(alike)
    }
    return alike(inst)
  }

  // The module's functions of a name that an instance of another module's
  // generic can call, by the names they are known by here: not a comptime
  // function parameter's, and not a test's.
  functionsNamed(name: string): string[] {
    return (this.overloads.get(name) ?? [name]).filter((member) => {
      const sym = this.moduleScope.symbols.get(member)
      return sym?.kind === 'func' && !sym.alias
    })
  }

  // Whether several functions of the module share this name
  private shared(name: string): boolean {
    return (this.overloads.get(name)?.length ?? 1) > 1
  }

  // The pointer type a function takes as its first argument, where the
  // receiver of a method call is a value of what that pointer points to.
  // A literal is no such value: passed for a pointer it is data in memory,
  // as it is when it is written as the first argument. An array written out
  // is one even where it can't be laid out (a row of a table known only at
  // run time): what is wrong with it is said as it is of the argument.
  private pointerWanted(sym: Symbol, name: string, args: AST.Arg[], value: AST.Expr, receiver: ResolvedType): string | null {
    if (unwrap(receiver).kind === 'pointer' || isArrayLiteral(value)) return null
    const pointsTo = (type: ResolvedType): boolean => {
      const u = unwrap(type)
      return u.kind === 'pointer' && typeAssignable(u.pointee, receiver) && !this.fits(value, type)
    }
    if (sym.kind === 'func') {
      // Of functions that share the name, another may take the value.
      const first = this.shared(name) ? undefined : sym.type.params[0]?.type
      return first && pointsTo(first) ? typeToString(first) : null
    }
    if (sym.kind !== 'generic' || !sym.valid) return null
    const params = genericParams(sym.decl)
    const first = params.find((p) => !p.comptime)
    if (!first || first.type.kind !== 'PointerType') return null
    const typeParams = params.filter(isInferable).map((p) => p.ident as string)
    const expand = (applied: AST.TypeApply) => sym.owner.expandTypeApply(applied)
    const bound = new Map<string, ResolvedType>()
    // A type that resolves without a word, or null: this only asks.
    const quietly = (owner: CheckContext, resolve: () => ResolvedType) =>
      owner.attempt(null, () => {
        const reported = owner.errorsReported
        const type = resolve()
        return owner.errorsReported === reported ? type : null
      })
    if (args.length + 1 === params.length) {
      // The type arguments are written, after the receiver.
      params.filter((p) => p !== first).forEach((p, i) => {
        const value = args[i].value
        const written = isTypeParam(p) && value ? this.typeApplied(value) : null
        const type = written && quietly(this, () => this.resolveType(written))
        if (type) bound.set(p.ident as string, type)
        const number = isValueParam(p) && value ? this.evalComptimeExpr(value) : null
        if (number?.kind === 'int') bound.set(p.ident as string, comptimeInt(number.value))
      })
    } else {
      // The receiver decides them as it would behind the pointer.
      matchType(first.type.pointee, receiver, typeParams, bound, false, expand)
    }
    if (mentionsUnbound(first.type, typeParams, bound, expand)) return null
    const wanted = quietly(sym.owner, () => sym.owner.resolveBound(first.type, bound))
    return wanted && pointsTo(wanted) ? typeToString(wanted) : null
  }

  // Handle builtin functions: memcpy, sqrt, min, ...
  // Returns null if not a builtin, otherwise returns the result type.
  // The BuiltinCall entry each one records is what tells codegen that the call
  // is to the builtin: the name alone could be a function of the program's.
  inferBuiltin(expr: AST.CallExpr, name: string): ResolvedType | null {
    if (!BUILTIN_NAMES.has(name)) return null
    // Its operands are taken in order, as a function's arguments are.
    if (expr.args.some((a) => a.name !== null)) {
      this.error(expr.span.start, `'${name}' takes positional arguments`)
      for (const arg of expr.args) {
        const value = argValue(arg)
        if (value && !this.typeApplied(value)) this.inferExpr(value)
      }
      return RECOVERY
    }
    const args = expr.args.filter((a): a is AST.Arg & { value: AST.Expr } => a.value !== null)

    switch (name) {
      case 'memcpy': {
        // memcpy(dest: *[_]u8, src: *[_]u8, len: u32) -> ()
        if (args.length !== 3) {
          this.error(expr.span.start, `memcpy expects 3 arguments (dest, src, len), got ${args.length}`)
          return VOID
        }

        this.checkMemOpPtr(args[0].value, 'memcpy dest', false, true)
        this.checkMemOpPtr(args[1].value, 'memcpy src', true)
        this.checkExpr(args[2].value, primitive('u32'), 'memcpy len')
        this.checkMemOpBounds(args[0].value, args[2].value, 'memcpy')
        this.checkMemOpBounds(args[1].value, args[2].value, 'memcpy')

        this.types.set(typeKey(expr.span.start, 'BuiltinCall'), VOID)
        return VOID
      }

      // Float-only: sqrt, ceil, floor, trunc, nearest, copysign
      case 'sqrt':
      case 'ceil':
      case 'floor':
      case 'trunc':
      case 'nearest':
      case 'copysign': {
        const arity = name === 'copysign' ? 2 : 1
        if (args.length !== arity) {
          this.error(expr.span.start, `${name} expects ${arity} argument${arity === 1 ? '' : 's'}, got ${args.length}`)
          return RECOVERY
        }
        return this.builtinOperandType(expr, name, args, 'float')
      }

      // Numeric binary: min, max (works for all numeric types)
      case 'min':
      case 'max': {
        if (args.length !== 2) {
          this.error(expr.span.start, `${name} expects 2 arguments, got ${args.length}`)
          return RECOVERY
        }
        return this.builtinOperandType(expr, name, args, 'numeric')
      }

      // Numeric unary: abs (works for floats and integers; an unsigned value is its own abs)
      case 'abs': {
        if (args.length !== 1) {
          this.error(expr.span.start, `abs expects 1 argument, got ${args.length}`)
          return RECOVERY
        }
        return this.builtinOperandType(expr, name, args, 'numeric')
      }

      // Integer-only unary: clz, ctz, popcnt. The count fits a u8 whatever the
      // operand's width, so it widens to any integer type.
      case 'clz':
      case 'ctz':
      case 'popcnt': {
        if (args.length !== 1) {
          this.error(expr.span.start, `${name} expects 1 argument, got ${args.length}`)
          return RECOVERY
        }
        const operandType = this.builtinOperandType(expr, name, args, 'integer')
        // The count is of the operand's own bits, and wasm counts in 32 or 64.
        if (intBitWidth(operandType) !== 32 && intBitWidth(operandType) !== 64) {
          this.error(args[0].value.span.start, `${name} requires i32, u32, i64 or u64, got ${typeToString(operandType)}`)
        }
        return primitive('u8')
      }

      // sizeof(T) - returns byte size of a type as comptime u32
      case 'sizeof': {
        if (args.length !== 1) {
          this.error(expr.span.start, `sizeof expects 1 argument (a type), got ${args.length}`)
          return comptimeInt(0n)
        }

        // The argument should be a type name (identifier)
        const arg = args[0].value
        if (arg.kind !== 'IdentExpr') {
          this.error(arg.span.start, `sizeof expects a type name, got ${arg.kind}`)
          return comptimeInt(0n)
        }

        // Look up the type
        const sym = this.moduleScope.symbols.get(arg.name)
        if (!sym || sym.kind !== 'type') {
          this.error(arg.span.start, `sizeof: unknown type '${arg.name}'`)
          return comptimeInt(0n)
        }

        // Compute byte size
        const size = byteSize(sym.type)
        if (size === null) {
          this.error(arg.span.start, `sizeof: cannot compute size of type '${arg.name}' (dynamically sized)`)
          return comptimeInt(0n)
        }

        // Record as builtin call for codegen
        this.types.set(typeKey(expr.span.start, 'BuiltinCall'), comptimeInt(BigInt(size)))
        return comptimeInt(BigInt(size))
      }

      case 'mul_hi': {
        if (args.length !== 2) {
          this.error(expr.span.start, `mul_hi expects 2 arguments, got ${args.length}`)
          return RECOVERY
        }
        // The product is of two u64s, so that is the type the operands meet at.
        this.builtinOperandType(expr, name, args, 'integer', primitive('u64'))
        return primitive('u64')
      }

      default:
        return null // Not a builtin
    }
  }

  // Types the operands of a numeric builtin together, the way a binary operator
  // types its own: typed operands meet at the wider type, and a literal takes
  // that type wherever it stands, so max(1.0, x) is max(x, 1.0). With only
  // literals it's their default type. A builtin that computes in one type
  // only (mul_hi) gives it as `fixed`: every operand has to widen to it.
  // A narrower operand is marked to be widened like any other value (coerce).
  // Records the type the builtin computes in for codegen and returns the type
  // of its result, for a builtin that returns one of its operands.
  private builtinOperandType(
    expr: AST.CallExpr,
    name: string,
    args: { value: AST.Expr }[],
    kind: 'float' | 'integer' | 'numeric',
    fixed: ResolvedType | null = null,
  ): ResolvedType {
    const accepts = kind === 'float' ? isFloat : kind === 'integer' ? isInteger : isNumeric
    const wanted = kind === 'float' ? 'a float type' : kind === 'integer' ? 'an integer type' : 'a numeric type'
    // What checking goes on with after an operand of the wrong kind: a refused
    // value, which what the call is used for says nothing more of
    const fallback = RECOVERY
    const types = args.map((arg) => this.inferExpr(arg.value))
    // Inference types an `if` or a `match` from all of its arms, and leaves it
    // without a type when one of them has no value. Checking it against the
    // type of the other operands is what says which arm that is.
    const branching = args.map((arg) => arg.value.kind === 'IfExpr' || arg.value.kind === 'MatchExpr')
    // An operand that takes its type from the others: a constant, and a
    // branching one that inference left without a type.
    const hasTyped = fixed !== null || types.some((t) => !isComptime(t) && accepts(t))
    const fromOthers = types.map((t, i) => isComptime(t) || (hasTyped && branching[i] && t.kind === 'void'))

    let common = fixed
    for (const [i, type] of types.entries()) {
      if (fromOthers[i]) continue
      if (!accepts(type)) {
        this.error(args[i].value.span.start, `${name} requires ${wanted}, got ${typeToString(type)}`)
        return fallback
      }
      const plain = stripMax(type)
      if (common === null || (!fixed && !typeAssignable(common, plain) && typeAssignable(plain, common))) {
        common = plain
      } else if (!typeAssignable(common, plain)) {
        this.error(args[i].value.span.start, `${name}: cannot assign ${typeToString(type)} to ${typeToString(common)}`)
        return common
      }
    }
    if (common === null) {
      const floatLiteral = types.find((t) => t.kind === 'comptime_float')
      if (floatLiteral && kind === 'integer') {
        this.error(args[0].value.span.start, `${name} requires ${wanted}, got ${typeToString(floatLiteral)}`)
        return fallback
      }
      // The default type is the configured one (TypecheckOptions). Integers
      // too big for an i32 are an i64 whichever that is.
      const sized = this.unifyTypes(types)
      common = floatLiteral || kind === 'float' ? concretizeType(comptimeFloat(0), this.options)
        : typeEquals(sized, primitive('i32')) ? concretizeType(comptimeInt(0n), this.options)
        : sized
    }
    for (const [i, type] of types.entries()) {
      if (fromOthers[i]) this.checkExpr(args[i].value, common, name)
      else this.coerce(args[i].value, type, common, `${name}: `)
    }
    this.types.set(typeKey(expr.span.start, 'BuiltinCall'), common)

    // A result that is one of the operands is in a range when they all are: the
    // widest of their ranges. A literal only has to fit the type to be an
    // operand, but has to be inside that range for the result to be. Only a
    // constant whose value is known counts as one, and a branching operand
    // never does: no one arm's value or range speaks for the others.
    const ranges = types.flatMap((t) => (t.kind === 'primitive' && t.max !== undefined ? [t.max] : []))
    if (common.kind !== 'primitive' || ranges.length === 0) return common
    const widest = Math.max(...ranges)
    const inRange = types.every((t, i) => {
      if (branching[i]) return false
      if (t.kind === 'primitive') return t.max !== undefined
      const constant = isComptime(t) ? this.evalComptimeExpr(args[i].value) : null
      return constant?.kind === 'int' && constant.value >= 0n && constant.value < BigInt(widest)
    })
    return inRange ? primitive(common.name, widest) : common
  }

  // The shifts of a constant by a typed count (1 << n), with the constant's
  // own type: each takes the type it is used as.
  private constantShifts = new WeakMap<AST.Expr, ResolvedType>()

  private unsettledShifts: { shift: AST.BinaryExpr; type: ResolvedType; fits: boolean }[] = []

  // The constant shifts that kept the count's type: their constant has to
  // fit it, and a constant count be below its width.
  private settleShifts(): void {
    const shifts = this.unsettledShifts
    this.unsettledShifts = []
    for (const { shift, type, fits } of shifts) {
      if (this.exprTypes.get(shift) !== type) continue
      if (!fits) this.coerce(shift.left, this.constantShifts.get(shift) as ResolvedType, type)
      this.settleShift(shift, type)
    }
  }

  // A constant shift at the type it ends up with: a constant count below its
  // width (4.2, #163), and then a constant result that is a value of it.
  private shiftsSettled = new WeakMap<AST.BinaryExpr, string>()
  private settleShift(shift: AST.BinaryExpr, type: ResolvedType): void {
    const key = typeToString(type)
    if (this.shiftsSettled.get(shift) === key) return
    this.shiftsSettled.set(shift, key)
    const reported = this.errorsReported
    this.checkShiftCount(shift.span.start, shift.right, type)
    if (this.errorsReported === reported) this.constantFits(shift, type)
  }

  private shiftOf(expr: AST.Expr): AST.BinaryExpr | null {
    const e = ungrouped(expr)
    return e.kind === 'BinaryExpr' && this.constantShifts.has(e) ? e : null
  }

  // Gives a constant shifted by a count the integer type it is used as:
  // whether it did.
  private retypeShift(expr: AST.Expr, type: ResolvedType): boolean {
    const shift = this.shiftOf(expr)
    const to = unwrap(type)
    if (!shift || to.kind !== 'primitive' || !isInteger(to)) return false
    const plain = stripMax(type)
    this.coerce(shift.left, this.constantShifts.get(shift) as ResolvedType, plain)
    for (let e: AST.Expr = expr; ; e = groupedExpr(e) as AST.Expr) {
      this.exprTypes.set(e, plain)
      this.coercions.delete(e)
      if (e === shift) break
    }
    if (this.looking === 0) this.settleShift(shift, plain)
    return true
  }

  // What is wrong with an arithmetic or bitwise operator on a pointer, if
  // anything. An optional pointer is told to be resolved first, elsewhere.
  private pointerArithmetic(op: string, left: ResolvedType, right: ResolvedType, leftType: ResolvedType, rightType: ResolvedType): string | null {
    const plain = (t: ResolvedType) => t.kind === 'pointer' && !t.optional
    if (!plain(left) && !plain(right)) return null
    if ((left.kind === 'pointer' && left.optional) || (right.kind === 'pointer' && right.optional)) return null
    const said = noOperator(op, leftType, rightType)
    if (plain(left) && plain(right)) {
      return op === '-' ? `${said}: the distance between two pointers is the difference of their addresses, (q as u32) - (p as u32)` : `${said}: a pointer moves by a number of bytes`
    }
    if (plain(right)) return op === '+' ? `${said}: write the pointer first, p + n` : `${said}: a pointer moves by + and - alone`
    if (op !== '+' && op !== '-') return `${said}: a pointer moves by + and - alone`
    const target = (left as PointerRT).pointee
    const held = unwrap(target)
    if (held.kind !== 'array' || held.sizes !== null) {
      return `${said}: only a many-pointer moves by bytes (cast it, as [*]${typeToString(held.kind === 'array' ? held.element : target)})`
    }
    return null
  }

  inferBinary(expr: AST.BinaryExpr): ResolvedType {
    const leftType = this.inferExpr(expr.left)
    const rightType = this.inferExpr(expr.right)
    if (leftType === RECOVERY || rightType === RECOVERY) {
      // The other operand of && or || is still a condition of its own.
      if (expr.op === '&&' || expr.op === '||') {
        if (leftType !== RECOVERY) this.requireBool(expr.left, leftType, `operand of '${expr.op}'`)
        if (rightType !== RECOVERY) this.requireBool(expr.right, rightType, `operand of '${expr.op}'`)
      }
      return ['==', '!=', '<', '>', '<=', '>=', '&&', '||'].includes(expr.op) ? primitive('bool') : RECOVERY
    }
    const op = expr.op

    if (op === '&&' || op === '||') {
      this.requireBool(expr.left, leftType, `operand of '${op}'`)
      this.requireBool(expr.right, rightType, `operand of '${op}'`)
      return primitive('bool')
    }

    const left = unwrap(leftType)
    const right = unwrap(rightType)
    // An integer division by the constant 0 always traps (#226)
    // (of an integer type: two constants divide as floats where a float is
    // wanted, so theirs is told once their type is settled, refuseZeroDivisors)
    if ((op === '/' || op === '%') && (isInteger(left) || left.kind === 'comptime_int') && (isInteger(right) || right.kind === 'comptime_int')) {
      const divisor = right.kind === 'comptime_int' ? right.value : this.evalComptimeExpr(expr.right)
      const zero = typeof divisor === 'bigint' ? divisor === 0n : divisor?.kind === 'int' && divisor.value === 0n
      if (zero && isInteger(left)) this.error(expr.right.span.start, `integer '${op}' by zero: it always traps`)
      else if (zero && this.frame) this.constantZeroDivisions.add(expr)
    }
    const comparison = COMPARISON_OPS.has(op)
    // The type the expression keeps when its operands are rejected: the wider
    // operand's, which is the likeliest to let checking go on without a
    // second error.
    const wider = (isFloat(right) && !isFloat(left)) || (byteSize(right) ?? 0) > (byteSize(left) ?? 0)
    const fallback = comparison ? primitive('bool') : stripMax(wider ? rightType : leftType)

    // A string is bytes in memory, never a character: next to a number its
    // value would be its address. A character is written in single quotes.
    const string = (operand: AST.Expr): AST.LiteralExpr | null => {
      let e = ungrouped(operand)
      while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
      return e.kind === 'LiteralExpr' && e.value.kind === 'string' ? e : null
    }
    const isAddress = (t: ResolvedType) => t.kind === 'pointer' || t.kind === 'func' || t.kind === 'slice'
    const lone = string(expr.left) && !string(expr.right) && !isAddress(right) ? string(expr.left)
      : string(expr.right) && !string(expr.left) && !isAddress(left) ? string(expr.right)
      : null
    if (lone?.value.kind === 'string') {
      const shown = (operand: AST.Expr, type: ResolvedType) => (string(operand) === lone ? 'a string' : typeToString(type))
      this.error(expr.span.start, `'${op}' cannot be applied to ${shown(expr.left, leftType)} and ${shown(expr.right, rightType)} — ${notACharacter(lone.value.bytes)}`)
      return comparison ? primitive('bool') : RECOVERY
    }
    // ...and a single-quoted literal is codepoints, never a string: compared
    // with an address it would be taken for one.
    const quoted = comparison && isAddress(right) ? quotedCodepoints(expr.left)
      : comparison && isAddress(left) ? quotedCodepoints(expr.right)
      : null
    if (quoted) {
      const shown = (operand: AST.Expr, type: ResolvedType) => (quotedCodepoints(operand) ? spellCodepoints(quoted, "'") : typeToString(type))
      this.error(expr.span.start, `'${op}' cannot be applied to ${shown(expr.left, leftType)} and ${shown(expr.right, rightType)} — ${notAString(quoted)}`)
      return primitive('bool')
    }

    // Two values of one enum whose every variant is a unit variant are
    // compared by their tags, for equality only.
    if ((op === '==' || op === '!=') && left.kind === 'enum' && right.kind === 'enum' && typeEquals(left, right)) {
      if (left.variants.every((v) => v.fields === null)) return primitive('bool')
      this.error(expr.span.start, `${noOperator(op, leftType, rightType)}: an enum with a payload is compared with match or if let`)
      return primitive('bool')
    }

    // Pointer arithmetic (4.6): a many-pointer moves by bytes, p + n and
    // p - n, and gives a many-pointer. Nothing else computes with a pointer.
    const pointerProblem = comparison ? null : this.pointerArithmetic(op, left, right, leftType, rightType)
    if (pointerProblem) {
      this.error(expr.span.start, pointerProblem)
      return RECOVERY
    }

    if (!isScalar(left) || !isScalar(right)) {
      // An operator refused on a struct, an enum or an address is a refused
      // value: what it is used for says nothing more. A comparison is a bool.
      const before = this.errorsReported
      this.checkAddressOperands(expr, leftType, rightType)
      return this.errorsReported > before && !comparison ? RECOVERY : fallback
    }

    // An arithmetic, bitwise or shift operator refused on a bool or a float
    // is a refused value too; a comparison is a bool whatever it compares.
    const problem = operandProblem(op, leftType) ?? operandProblem(op, rightType)
    if (problem) {
      this.error(expr.span.start, problem)
      return comparison ? fallback : RECOVERY
    }

    // Arithmetic with a comptime constant propagates ranges:
    //   u32#4 + 4 → u32#8    (max value: 3+4=7, so <8)
    //   u32#6 * 20 → u32#120 (max value: 5*20=100, so <120... actually (6-1)*20+1 is wrong)
    // For +: u32#N + K → u32#(N+K)      max val is (N-1)+K, so < N+K
    // For *: u32#N * K → u32#((N-1)*K+1) max val is (N-1)*K, so < (N-1)*K+1
    // For an unsigned value and a constant K >= 0:
    //   x & K  → max value K          x % K → max value K-1 (K > 0)
    //   x >> K → max value (max >> K), where max is the range or the type's width
    // The bound comes from the constant's own value. An if or match of
    // constants has a constant type but no one value: no range from that.
    const computeRange = (base: ResolvedType, constant: AST.Expr, constantOnRight: boolean): ResolvedType =>
      this.operatorRange(expr.op, base, constant, constantOnRight)

    // Two constants: the operands take the result's type, so that 1.0 + 2 is
    // a float addition and 5000000000 + 1 a 64-bit one, whatever type the
    // context then gives the whole expression.
    if (isComptimeNumber(left) && isComptimeNumber(right)) {
      if (comparison) {
        const type = left.kind === 'comptime_float' || right.kind === 'comptime_float'
          ? this.concretize(comptimeFloat(0))
          : this.unifyTypes([left, right])
        this.coerce(expr.left, leftType, type)
        this.coerce(expr.right, rightType, type)
        return primitive('bool')
      }
      const result = this.constantResult(expr, left, right)
      this.typeConstant(expr.left, result, leftType)
      this.typeConstant(expr.right, result, rightType)
      return result
    }

    if (SHIFT_OPS.has(op)) {
      // 1 << n takes the type it is used as, as a constant does: the count's
      // type until something gives it one (retypeShift).
      if (left.kind === 'comptime_int') {
        const type = stripMax(rightType)
        this.constantShifts.set(expr, leftType)
        // A constant the count's type does not hold (256 << n, n a u8) is
        // checked against it only if nothing gives the shift another type
        // by the end of the function (settleShifts).
        const fits = typeAssignable(type, left)
        if (fits) this.coerce(expr.left, leftType, type)
        if (this.looking === 0) this.unsettledShifts.push({ shift: expr, type, fits })
        return type
      }
      if (right.kind === 'comptime_int') {
        this.coerce(expr.right, rightType, stripMax(leftType))
        this.checkShiftCount(expr.span.start, expr.right, leftType)
        return computeRange(leftType, expr.right, true)
      }
      // The count keeps its own type: only its low bits matter. The value is
      // shifted in its own type too, unless the count is wider: then in the
      // count's width, with the value's sign (u8 << u32 is a 32-bit shift).
      // A rotation is always within the value's own width.
      const width = byteSize(right) ?? 0
      const rotation = op === '<<<' || op === '>>>'
      // A constant count with a type is below the width it shifts in, as one
      // without a type is (4.2): wasm would take `x >> 32` as `x >> 0`.
      const known = this.evalComptimeExpr(expr.right, true)?.kind === 'int'
      if (rotation || width <= (byteSize(left) ?? 0)) {
        if (!known) return stripMax(leftType)
        const reported = this.errorsReported
        this.checkShiftCount(expr.span.start, expr.right, leftType)
        // and keeps the bits left (#194)
        if (op === '>>' && this.errorsReported === reported) return this.operatorRange(op, unwrap(leftType), expr.right, true)
        return stripMax(leftType)
      }
      const type = primitive(`${isSigned(left) ? 'i' : 'u'}${width * 8}` as PrimitiveName)
      if (known) this.checkShiftCount(expr.span.start, expr.right, type)
      this.coerce(expr.left, leftType, type)
      return type
    }

    // ...and a constant shifted by a count takes the other operand's type:
    // x | 1 << i with x a u64 is a 64-bit shift.
    if (!isComptimeNumber(left) && !isComptimeNumber(right) && isInteger(left) && isInteger(right)) {
      const leftShift = this.shiftOf(expr.left)
      const rightShift = this.shiftOf(expr.right)
      // A shift that is a constant once retyped bounds the result as any
      // typed constant does: x & (1 << (2:u32)) is a u32#5.
      const shifted = (type: ResolvedType) => (comparison ? primitive('bool') : this.typedConstantRange(expr, leftType, rightType, type) ?? type)
      if (leftShift && !rightShift && this.retypeShift(expr.left, stripMax(rightType))) return shifted(stripMax(rightType))
      if (rightShift && !leftShift && this.retypeShift(expr.right, stripMax(leftType))) return shifted(stripMax(leftType))
    }

    // A constant takes the other operand's plain type: comparing a u32#8 with
    // a literal, or x % 12, shouldn't need the literal to be below the range.
    if (isComptimeNumber(left) || isComptimeNumber(right)) {
      const constantOnRight = isComptimeNumber(right)
      const constant = constantOnRight ? right : left
      const [constantExpr, otherExpr] = constantOnRight ? [expr.right, expr.left] : [expr.left, expr.right]
      const otherType = constantOnRight ? leftType : rightType
      // A float constant next to an integer is a float operation, when the
      // integer widens to the default float: n * 1.5 with an i32 n is an f64.
      const float = this.concretize(comptimeFloat(0))
      if (constant.kind === 'comptime_float' && isInteger(otherType) && typeAssignable(float, stripMax(otherType))) {
        this.coerce(constantExpr, constant, float)
        this.coerce(otherExpr, otherType, float)
        return comparison ? primitive('bool') : float
      }
      this.coerce(constantExpr, constant, stripMax(otherType))
      if (comparison) return primitive('bool')
      return constant.kind === 'comptime_int' ? computeRange(otherType, constantExpr, constantOnRight) : stripMax(otherType)
    }

    // Two values: the narrower one widens to the other's type. Types neither
    // of which holds the other (i32 and u32, i32 and f32) need a cast.
    const plainLeft = stripMax(leftType)
    const plainRight = stripMax(rightType)
    let type: ResolvedType
    if (typeEquals(unwrap(plainLeft), unwrap(plainRight)) || typeAssignable(plainLeft, plainRight)) {
      type = plainLeft
    } else if (typeAssignable(plainRight, plainLeft)) {
      type = plainRight
    } else {
      this.error(expr.span.start, `mismatched operands for '${op}': ${typeToString(leftType)} and ${typeToString(rightType)} (cast one side explicitly)`)
      return fallback
    }
    this.coerce(expr.left, leftType, type)
    this.coerce(expr.right, rightType, type)
    if (comparison) return primitive('bool')
    return this.typedConstantRange(expr, leftType, rightType, type) ?? type
  }

  // The constants refused for overflowing their type (constantFits)
  private readonly overflowed = new WeakSet<AST.Expr>()

  // Whether a constant in expr was refused for overflowing its type
  private overflowsIn(expr: AST.Expr): boolean {
    const walk = (node: unknown): boolean => {
      if (Array.isArray(node)) return node.some(walk)
      if (!node || typeof node !== 'object') return false
      return this.overflowed.has(node as AST.Expr) || codeEntries(node).some(walk)
    }
    return walk(expr)
  }

  // A constant never overflows (2.10): an operator the compiler computes,
  // whose operands are constants and whose result has an integer type
  // (`200:u8 + 100`, `0:u8 - 1:u8`), is exact, and has to be a value of that
  // type, as each step of a constant with no type has to be. Its operands
  // are checked where they are inferred, so each step is.
  private constantFits(expr: AST.BinaryExpr | AST.UnaryExpr, type: ResolvedType): ResolvedType {
    const arithmetic = expr.kind === 'BinaryExpr' ? ['+', '-', '*', '/', '%', '<<'].includes(expr.op) : expr.op === '-'
    const t = unwrap(type)
    if (!arithmetic || t.kind !== 'primitive' || !isInteger(t)) return type
    const value = this.evalComptimeExpr(expr)
    if (value?.kind !== 'int') return type
    const bits = BigInt((byteSize(t) ?? 4) * 8)
    const [lo, hi] = isSigned(t) ? [-(1n << (bits - 1n)), (1n << (bits - 1n)) - 1n] : [0n, (1n << bits) - 1n]
    if (value.value < lo || value.value > hi) {
      this.overflowed.add(expr)
      this.error(expr.span.start, `cannot assign int(${value.value}) to ${typeToString(stripMax(type))}`)
    }
    return type
  }

  // The range of an operator with a constant that has a type of its own, a
  // typed literal, a typed def or sizeof(T), as one with no type gives (#194).
  // Null where neither operand's value is known.
  private typedConstantRange(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType, type: ResolvedType): ResolvedType | null {
    const known = (e: AST.Expr) => this.evalComptimeExpr(e, true)?.kind === 'int'
    // An operand widened to the common type keeps its range: a u8#4 is a
    // u32#4 as a u32 (the widening keeps its value)
    const base = (t: ResolvedType): ResolvedType => {
      const own = unwrap(t)
      const common = unwrap(type)
      if (typeEquals(unwrap(stripMax(t)), common)) return own
      const keeps = own.kind === 'primitive' && own.max !== undefined && common.kind === 'primitive' && isUnsignedName(own.name) && isUnsignedName(common.name)
      return keeps ? primitive(common.name, own.max) : common
    }
    const ranged = (r: ResolvedType) => (r.kind === 'primitive' && r.max !== undefined ? r : null)
    if (known(expr.right)) return ranged(this.operatorRange(expr.op, base(leftType), expr.right, true))
    if (known(expr.left)) return ranged(this.operatorRange(expr.op, base(rightType), expr.left, false))
    return null
  }

  // A constant count of a shift or rotation is below the width of the type
  // shifted (4.2): `x >> 32` on a u32 is refused, not taken as `x >> 0`.
  private checkShiftCount(at: number, countExpr: AST.Expr, type: ResolvedType): void {
    const t = unwrap(type)
    const size = t.kind === 'primitive' && isInteger(t) ? byteSize(t) : null
    const count = size === null ? null : this.evalComptimeExpr(countExpr)
    if (size === null || count?.kind !== 'int' || count.value < BigInt(size * 8)) return
    this.error(at, `shift count ${count.value} is not below the width of ${typeToString(stripMax(type))}, ${size * 8} bits`)
  }

  // The range of `base op constant` (or `constant op base`) for an unsigned
  // base and a constant K >= 0, as described in inferBinary; the plain type
  // when there is none.
  private operatorRange(op: string, written: ResolvedType, constant: AST.Expr, constantOnRight: boolean): ResolvedType {
    const value = this.evalComptimeExpr(constant, true)
    // A name for a ranged integer (type Slot = u32#8) is its range
    const base = unwrap(written)
    if (base.kind !== 'primitive' || value?.kind !== 'int' || value.value < 0n) return stripMax(written)
    const operand = value.value
    const limit = (bound: bigint): ResolvedType => {
      const current = base.max !== undefined ? BigInt(base.max) : unsignedLimit(base)
      const next = current !== null && current < bound ? current : bound
      return next <= BigInt(Number.MAX_SAFE_INTEGER) ? primitive(base.name, Number(next)) : stripMax(base)
    }
    if (isUnsignedName(base.name)) {
      if (op === '&') return limit(operand + 1n)
      if (op === '%' && constantOnRight && operand > 0n) return limit(operand)
      if (op === '>>' && constantOnRight) {
        // The count as the shift takes it: modulo the width it's done in.
        const max = base.max !== undefined ? BigInt(base.max) : unsignedLimit(base)
        const width = shiftWidth(base)
        // One at or past the type's width is refused (4.2), and taken exactly.
        const past = operand >= BigInt((byteSize(base) ?? 0) * 8)
        if (max !== null && width) return limit(((max - 1n) >> (past ? operand : operand & BigInt(width - 1))) + 1n)
      }
    }
    if (base.max === undefined) return stripMax(written)
    // A sum or a product that may pass the type's width wraps, and is then
    // any value of the type: a u8#200 + 100 is a u8, never a u8#300.
    const within = (bound: bigint): ResolvedType => {
      const width = unsignedLimit(base)
      return width !== null && bound > width ? primitive(base.name) : primitive(base.name, Number(bound))
    }
    if (op === '+') return within(BigInt(base.max) + operand)
    if (op === '*' && operand > 0n) return within(BigInt(base.max - 1) * operand + 1n)
    return stripMax(written)
  }

  // The type of a constant operator expression: its exact value when that
  // can be computed, so that the context can check it fits, with each number
  // computed on the way, which has to fit too (2.10): 2 - 3 is no u32, and
  // 5000000000 - 4999999999 is an i64 subtraction.
  private constantResult(expr: AST.BinaryExpr, left: ResolvedType, right: ResolvedType): ResolvedType {
    if (left.kind === 'comptime_int' && right.kind === 'comptime_int') {
      const value = this.evalComptimeExpr(expr)
      // Bitwise operators and shifts keep a bit pattern one: ~0 << 4, ~3 | 1.
      const bits = (left.bits || right.bits) && (BITWISE_OPS.has(expr.op) || SHIFT_OPS.has(expr.op))
      const steps = [...(left.steps ?? []), constantValue(left), ...(right.steps ?? []), constantValue(right)]
      // An operand that is an if or a match of constants has no one value,
      // and neither has the whole: it stands in by its operands, whose steps
      // it keeps, and proves no count or range.
      if (value?.kind !== 'int') {
        const results = left.values || right.values ? eachValue(expr.op, left, right) : null
        if (!results) return standIn([left, right])
        // Each value it can have is computed, and has to fit as a step does.
        const stand = standIn(results.map((v) => comptimeInt(v))) as ComptimeIntRT
        const others = results.filter((v) => v !== stand.value).map((v) => comptimeInt(v))
        return { ...comptimeInt(stand.value, false, [...steps, ...others]), values: results }
      }
      return comptimeInt(value.value, !!bits, steps)
    }
    const number = (t: ResolvedType) => (t.kind === 'comptime_int' || t.kind === 'comptime_float' ? Number(t.value) : 0)
    const l = number(left)
    const r = number(right)
    switch (expr.op) {
      case '+': return comptimeFloat(l + r)
      case '-': return comptimeFloat(l - r)
      case '*': return comptimeFloat(l * r)
      case '/': return comptimeFloat(l / r)
      default: return comptimeFloat(l)
    }
  }

  // An operator with a pointer operand works on addresses, which are 32 bits:
  // the other operand is a pointer too, or an integer no wider than that.
  private checkAddressOperands(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType): void {
    // A function value held in a variable is a number of its own to compare
    // (f == g); a function's name has none.
    const named = this.functionNamed(expr.left) ?? this.functionNamed(expr.right)
    if (named) {
      this.error(expr.span.start, `${noOperator(expr.op, leftType, rightType)}: '${named}' is a function, which has no run-time value yet`)
      return
    }
    // An optional host reference may be none, written 0: it is compared
    // with 0, and only for equality, as an optional pointer is, and with
    // nothing else. A plain one is never null.
    const host = (type: ResolvedType) => unwrap(type).kind === 'host'
    const isZero = (type: ResolvedType) => {
      const t = unwrap(type)
      return t.kind === 'comptime_int' && t.value === 0n
    }
    // A constant met by an optional one asks the null question, and is
    // answered only for the literal 0 (0 + 0 and 1 - 1 are no none).
    const constant = (type: ResolvedType) => unwrap(type).kind === 'comptime_int'
    const optional = (type: ResolvedType) => host(type) && !!(unwrap(type) as HostRT).optional
    const asked = (optional(leftType) && constant(rightType)) || (constant(leftType) && optional(rightType))
      || (host(leftType) && isZero(rightType)) || (isZero(leftType) && host(rightType))
    if (asked && (expr.op === '==' || expr.op === '!=')) {
      const ref = unwrap(host(leftType) ? leftType : rightType) as HostRT
      const zero = host(leftType) ? expr.right : expr.left
      const said = `'${expr.op}' cannot be applied to ${typeToString(leftType)} and ${typeToString(rightType)}`
      if (!ref.optional) this.error(expr.span.start, `${said}: ${neverNull(ref)}`)
      else if (!this.writtenZero(zero)) this.error(expr.span.start, `${said}: ${noneIsWritten(ref)}`)
      return
    }
    // An optional slice is none where its pointer is 0: it is compared with
    // 0, and only for equality, as an optional pointer is.
    const optionalSlice = (type: ResolvedType) => {
      const t = unwrap(type)
      return t.kind === 'slice' && !!t.optional
    }
    const zero = (type: ResolvedType) => {
      const t = unwrap(type)
      return t.kind === 'comptime_int' && t.value === 0n
    }
    // Only where 0 is written: nothing computed is none (1 - 1, 0 + 0).
    const none = optionalSlice(leftType) && zero(rightType) && this.writtenZero(expr.right) ? expr.right
      : zero(leftType) && optionalSlice(rightType) && this.writtenZero(expr.left) ? expr.left
      : null
    if (none && (expr.op === '==' || expr.op === '!=')) {
      this.coerce(none, none === expr.left ? leftType : rightType, primitive('u32'))
      return
    }
    const check = (operand: AST.Expr, type: ResolvedType): boolean => {
      const t = unwrap(type)
      if (t.kind === 'pointer' || t.kind === 'func') return true
      if (t.kind === 'comptime_int') {
        this.coerce(operand, type, addressType(t))
        return true
      }
      return isInteger(t) && (byteSize(t) ?? 8) <= 4
    }
    // Optional pointers compare (with 0 too), but moving one would make a
    // pointer of none.
    const moved = !COMPARISON_OPS.has(expr.op)
    const left = moved ? this.resolvedFirst(expr.span.start, leftType, `use '${expr.op}' on`) : leftType
    const right = moved ? this.resolvedFirst(expr.span.start, rightType, `use '${expr.op}' on`) : rightType
    const leftOk = check(expr.left, left)
    const rightOk = check(expr.right, right)
    if (!leftOk || !rightOk) {
      this.error(expr.span.start, noOperator(expr.op, leftType, rightType), this.rowNote(expr.span.start, leftType, rightType))
    }
  }

  // The name of the function `expr` is, where a function is named in place
  // of a value. A function has no run-time value yet (3.4): what it compiles
  // to is a wasm funcref, which is no number and no address.
  private functionNamed(expr: AST.Expr): string | null {
    const named = ungrouped(expr)
    if (named.kind !== 'IdentExpr') return null
    const sym = this.lookup(named.name)
    // A nested function written as a value was refused already (N39)
    return sym?.kind === 'func' && !sym.alias && !sym.nested ? declaredName(named.name) : null
  }

  // Whether a constant is none as it is written: the literal 0 (-0 is one,
  // written with its sign), also in parentheses, or as each value of an if
  // (an if let and an elif let among its branches too) or a match. Nothing
  // computed is (0 + 0, -(0), "".len), whatever its value. A def's name is
  // its value written there, and a value parameter's is the
  // number its call gave (8.7), before this is asked: `def z = 0` and a
  // parameter given 0 are the literal 0 here, `def z = 0 + 0` is 0 + 0.
  private writtenZero(expr: AST.Expr): boolean {
    const e = ungrouped(expr)
    switch (e.kind) {
      case 'LiteralExpr':
        return e.value.kind === 'int' && e.value.value === 0n
      case 'IfExpr': {
        if (!e.else_) return false
        const bodies = [e.thenBranch, ...e.elifs.map((elif) => elif.thenBranch), e.else_]
        return bodies.every((body) => bodyExits(body, this.exhaustive) || this.branchZero(body))
      }
      case 'MatchExpr':
        return e.arms.every((arm) => bodyExits(arm.body, this.exhaustive) || this.branchZero(arm.body))
      default:
        return false
    }
  }

  private branchZero(body: AST.FuncBody | AST.Expr): boolean {
    const value = bodyValue(body)
    return value !== null && this.writtenZero(value)
  }

  // What is wrong with a cast, if anything. A function's name cast to a
  // number or an address (f as u32) has no value to cast.
  private castProblemOf(operand: AST.Expr, from: ResolvedType, to: ResolvedType): string | null {
    // A refused value, or a type that did not resolve, has its error.
    if (from === RECOVERY || to === RECOVERY) return null
    // A host reference is no number and no address: nothing converts to or
    // from one, and one host type is not another. 0 is an optional one's
    // none, and a plain one widens to its optional.
    const fromHost = unwrap(from)
    const toHost = unwrap(to)
    const host = fromHost.kind === 'host' ? fromHost : toHost.kind === 'host' ? toHost : null
    const fits = toHost.kind === 'host' && typeAssignable(to, from)
    if (host && toHost.kind === 'host' && toHost.optional && unwrap(from).kind === 'comptime_int' && !this.writtenZero(operand)) {
      return `cannot cast ${typeToString(from)} to ${typeToString(to)}: ${noneIsWritten(toHost)}`
    }
    if (host && !typeEquals(from, to) && !fits) {
      const zero = unwrap(from).kind === 'comptime_int' && (unwrap(from) as { value: bigint }).value === 0n
      if (zero && toHost.kind === 'host') return `cannot cast ${typeToString(from)} to ${typeToString(to)}: ${neverNull(toHost)}`
      const none = unresolvedOptional(from, to)
      if (none) return `cannot cast ${typeToString(from)} to ${typeToString(to)}: ${none}`
      const [shownFrom, shownTo] = shownApart(from, to)
      if (fromHost.kind === 'host' && toHost.kind === 'host') return `cannot cast ${shownFrom} to ${shownTo}: they are two host types, and neither is the other`
      return `cannot cast ${shownFrom} to ${shownTo}: ${host.name} is a host reference, which is no number and no address`
    }
    // Not even as its own type: a function is no value to convert
    const named = this.functionNamed(operand)
    if (named) {
      return `cannot cast ${typeToString(from)} to ${typeToString(to)}: '${named}' is a function, which has no run-time value yet`
    }
    // A pointer, a slice or an array of a type that did not resolve is one
    // all the same: what is wrong whatever it holds is said (a pointer is no
    // struct, a slice no number, a slice is not cast to a pointer), and what
    // depends on what it holds is not. Its refused parts are taken to be what
    // the other side has there (fillRefused).
    const filled = fillRefused(from, to)
    const found = castProblem(filled, fillRefused(to, filled))
    // Said of the types as they are
    const problem = found && (castProblem(from, to) ?? found)
    const none = problem && !problem.includes(': ') ? unresolvedOptional(from, to) : null
    return none ? `${problem}: ${none}` : problem
  }

  private checkCondition(expr: AST.Expr): void {
    this.requireBool(expr, this.inferExpr(expr), 'condition')
  }

  // Report a condition or logical operand that isn't a bool: there is no
  // implicit truthiness.
  private requireBool(expr: AST.Expr, type: ResolvedType, what: string): void {
    if (type !== RECOVERY && !isBool(type)) {
      this.error(expr.span.start, `${what} must be bool, not ${typeToString(type)}${nullQuestion(type)}`)
    }
  }

  // Make an expression, already inferred as `actual`, give a value of type
  // `expected`. A constant takes the type itself, down to its literals. A
  // narrower value keeps its type and is marked to be widened where it's
  // used. Anything else is an error.
  // A tuple or a constructor where a pointer to its struct is wanted is laid
  // out only where the source says so (#171): the fix is `&` before it.
  private layoutHint(expr: AST.Expr, actual: ResolvedType, to: ResolvedType): string | null {
    const literal = ungrouped(expr)
    if (to.kind !== 'pointer' || (literal.kind !== 'TupleExpr' && !this.isConstructor(literal))) return null
    const struct = unwrap(to.pointee)
    const fits = literal.kind === 'TupleExpr' ? struct.kind === 'tuple' && struct.fields.length === literal.elements.length
      : typeAssignable(to.pointee, actual)
    if (!fits) return null
    const text = literal.kind === 'TupleExpr' ? writtenLiteral(literal, (e) => this.exprTypes.get(e)) : exprText(literal)
    // Said here, `mut` before it is not said again. A `mut` literal that is
    // laid out already (mut (1, 2) for a *mut *mut T) has no fix to show.
    if (writtenMut(literal)) {
      this.mutRefused.add(literal)
      if (this.filling.has(literal)) return null
    }
    const bare = text?.replace(/^mut /, '')
    return bare ? `: write \`${to.mutable ? 'mut ' : '&'}${bare}\` to lay it out in memory` : null
  }

  // A constant with a saturating operator in it, given an integer type: each
  // saturating operation that has no type of its own clamps at that one,
  // and the constant is the value it then has, with every value worked out
  // on the way as a step, which has to fit as any constant's steps do:
  // (250 +| 10) - 250 is 5 as a u8, (250 +| 10) + 1 has the step 256.
  private saturatedConstant(expr: AST.Expr, expected: ResolvedType): ResolvedType | null {
    const held = unwrap(expected)
    if (!isInteger(held)) return null
    const parts: AST.Expr[] = []
    const walk = (e: AST.Expr): void => {
      const u = ungrouped(e)
      parts.push(u)
      if (u.kind === 'BinaryExpr') {
        if (SATURATING_OPS.has(u.op) && unwrap(this.exprTypes.get(u) ?? RECOVERY).kind !== 'primitive') this.saturatingAt.set(u, held)
        walk(u.left)
        walk(u.right)
      } else if (u.kind === 'UnaryExpr') walk(u.operand)
    }
    walk(expr)
    const value = this.evalComptimeExpr(expr)
    if (value?.kind !== 'int') return null
    // A bit pattern stays one, by the rules inference has (~ makes one, a
    // bitwise operator or a shift keeps one): ~(250 +| 10) is 0 as a u8
    const bits = (part: AST.Expr): boolean => {
      const u = ungrouped(part)
      if (u.kind === 'UnaryExpr') return u.op === '~'
      if (u.kind === 'BinaryExpr') return (BITWISE_OPS.has(u.op) || SHIFT_OPS.has(u.op)) && (bits(u.left) || bits(u.right))
      const type = this.exprTypes.get(u)
      return type?.kind === 'comptime_int' && type.bits === true
    }
    const steps: ComptimeIntRT[] = []
    for (const part of parts.slice(1)) {
      const step = this.evalComptimeExpr(part)
      if (step?.kind === 'int') steps.push(comptimeInt(step.value, bits(part)))
    }
    return comptimeInt(value.value, bits(parts[0]), steps)
  }

  private coerce(expr: AST.Expr, actual: ResolvedType, expected: ResolvedType, prefix = ''): void {
    // A saturating operation of constants is judged by the value it has at
    // the type it is given, once given it: 250 +| 10 is 255 as a u8, which is
    // no u8#252 (4.1).
    if (actual.kind === 'comptime_int' && !this.saturatedCoercing.has(expr) && hasSaturating(expr)) {
      this.saturatedCoercing.add(expr)
      try {
        this.coerce(expr, this.saturatedConstant(expr, expected) ?? actual, expected, prefix)
      } finally {
        this.saturatedCoercing.delete(expr)
      }
      return
    }
    // Its error is already reported: what it is used for says nothing more.
    // Nor does what is assigned to something of a type that did not resolve.
    if (actual === RECOVERY || unresolved(expected)) return
    // 1 << n takes the type it is used as, as a constant does (#227), with
    // no range: a ranged type is still checked against it (u32 is no u32#4).
    if (this.retypeShift(expr, expected)) {
      this.coerceValue(expr, stripMax(expected), expected, prefix)
      return
    }
    this.coerceValue(expr, actual, expected, prefix)
  }

  private coerceValue(expr: AST.Expr, actual: ResolvedType, expected: ResolvedType, prefix: string): void {
    // Nothing is nothing: the call of a function with no result, or an `if`
    // with no `else`, is the body of a function with no result, or returned
    // from one (`return log(x)`).
    if (isUnit(actual) && isUnit(expected)) return
    // A value that holds a refused part fits where the rest of it does.
    const fitting = fillRefused(actual, expected)
    const from = unwrap(actual)
    const to = unwrap(expected)
    // An array literal's own type is a guess from its elements ([0.5, x] an
    // f64 one). With the right number of them, what counts is that each fits
    // its place, which is checked below.
    const literal = expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr'
    const elementwise = literal && from.kind === 'comptime_array' && to.kind === 'array'
      && to.sizes?.length === 1 && to.sizes[0] === from.count
    // None of an optional host reference is written 0, the literal: nothing
    // computed is one, whatever its value.
    if (to.kind === 'host' && to.optional && from.kind === 'comptime_int' && !this.writtenZero(expr)) {
      this.error(expr.span.start, `${prefix}cannot assign ${typeToString(actual)} to ${typeToString(expected)}: ${noneIsWritten(to)}`)
      return
    }
    // Nor of an optional slice.
    if (to.kind === 'slice' && to.optional && from.kind === 'comptime_int' && !this.writtenZero(expr)) {
      this.error(expr.span.start, `${prefix}cannot assign ${typeToString(actual)} to ${typeToString(expected)}`)
      return
    }
    if (!elementwise && !typeAssignable(expected, fitting)) {
      // 0 is none of a plain host reference, which is never null.
      const step = from.kind === 'comptime_int' && to.kind === 'primitive' && comptimeIntFits(from.value, to) ? stepOutside(to, from) : null
      const why = to.kind === 'host' && !to.optional && from.kind === 'comptime_int' && from.value === 0n ? `: ${neverNull(to)}`
        : step ? `: one of its steps is ${typeToString(step)}`
        : unresolvedOptional(actual, expected) ? `: ${unresolvedOptional(actual, expected)}`
        : this.layoutHint(expr, actual, to) ?? reordered(from, to, typeToString(expected))
      const [shownActual, shownExpected] = shownApart(actual, expected)
      this.error(expr.span.start, `${prefix}cannot assign ${shownActual} to ${shownExpected}${why}`,
        this.rowNote(expr.span.start, actual, expected))
      return
    }
    const grouped = groupedExpr(expr)
    if (to.kind === 'primitive' && isComptimeNumber(from)) {
      this.typeConstant(expr, expected, actual)
    } else if (to.kind === 'pointer' && from.kind === 'comptime_int') {
      // A constant address is a 32-bit value, whatever it's computed from.
      this.coerce(expr, actual, addressType(from), prefix)
      this.exprTypes.set(expr, expected)
    } else if (to.kind === 'host' && from.kind === 'comptime_int') {
      // 0 for an optional host reference, none: the type goes down to the
      // literal, through parentheses and the branches of an if or a match.
      this.typeConstant(expr, expected, actual)
    } else if (to.kind === 'slice' && from.kind === 'comptime_int') {
      // 0 for an optional slice: the address 0, and a length of 0.
      this.coerce(expr, actual, addressType(from), prefix)
      this.coercions.set(expr, expected)
    } else if (to.kind === 'primitive' && from.kind === 'primitive') {
      if (from.name !== to.name) {
        this.exprTypes.set(expr, actual)
        this.coercions.set(expr, expected)
      }
    } else if (to.kind === 'slice' && arrayLength(from) !== null) {
      // A pointer to an array is a slice of its length, wherever it meets
      // one: an argument, an initializer, a returned value, a branch, a field.
      this.coercions.set(expr, expected)
    } else if (grouped && from.kind === 'tuple' && to.kind === 'tuple') {
      // (e) is e: a tuple in parentheses is converted as it is without them.
      this.coerce(grouped, actual, expected, prefix)
    } else if (expr.kind === 'TupleExpr' && from.kind === 'tuple' && to.kind === 'tuple') {
      // A tuple literal is converted element by element.
      for (const [i, element] of expr.elements.entries()) {
        const value = argValue(element)
        if (value) this.coerce(value, from.fields[i].type, to.fields[i].type, prefix)
      }
    } else if ((expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') && from.kind === 'comptime_array' && to.kind === 'array') {
      // So is an array literal held in registers. (One that goes to the data
      // section has had its elements checked against the element type.)
      // A tuple literal among them meets a struct element as it meets any
      // struct: field by field, by name where it has names.
      // So is an array literal among them where the element is an array:
      // its own elements meet the inner element type as they would alone.
      const elementType = this.peelArraySize(to)
      const structs = unwrap(elementType).kind === 'tuple'
      const rows = unwrap(elementType).kind === 'array'
      for (const element of expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]) {
        const type = this.exprTypes.get(element)
        const inner = ungrouped(element).kind
        if ((structs && inner === 'TupleExpr') || (rows && (inner === 'ArrayExpr' || inner === 'RepeatExpr'))) {
          this.checkExpr(element, elementType, prefix ? prefix.slice(0, -2) : undefined)
        } else if (type) {
          // An element already converted to this type, a 0 met by an
          // optional slice among the others of an untyped literal
          // (settleMixed), is that already.
          const done = this.coercions.get(element)
          if (!done || !typeEquals(done, elementType)) this.coerce(element, type, elementType, prefix)
        }
      }
    } else if (!sameRepresentation(unwrap(fitting), to)) {
      // Any other struct or tuple value is several wasm values already on
      // the stack: its fields can't be widened in place. An array held in
      // registers has no address for a slice to point at.
      const why = (from.kind === 'array' || from.kind === 'comptime_array') && to.kind === 'slice'
        ? 'an array held in registers has no address for a slice: give the value its type where it is written, as in let v: T = ...'
        : 'convert its fields'
      this.error(expr.span.start, `${prefix}cannot convert ${typeToString(actual)} to ${typeToString(expected)} implicitly: ${why}`)
    }
  }

  // A variable's initializer with nothing to type it but the variable's
  // default type (`type`, from concretize): a constant takes it down to its
  // literals, and so does each element of a tuple literal, so
  // (3000000000, 1) is an (i64, i32) literal by literal as it is as a value.
  private typeDefault(expr: AST.Expr, type: ResolvedType, actual: ResolvedType): void {
    // An integer constant with no type has the default that holds it, and
    // with it each of its steps; one that fits no i64 has none (2.10).
    const constant = unwrap(actual)
    if (constant.kind === 'comptime_int' && isInteger(type) && !typeAssignable(type, constant)) {
      const to = unwrap(type) as PrimitiveRT
      const step = comptimeIntFits(constant.value, to) ? stepOutside(to, constant) : null
      this.error(expr.span.start, `cannot assign ${typeToString(actual)} to ${typeToString(type)}${step ? `: one of its steps is ${typeToString(step)}` : ''}`)
      return
    }
    if (isComptimeNumber(actual)) {
      this.typeConstant(expr, type, actual, false)
      return
    }
    const inner = groupedExpr(expr)
    if (inner) {
      this.typeDefault(inner, type, this.exprTypes.get(inner) ?? actual)
      return
    }
    const to = unwrap(type)
    const from = unwrap(actual)
    // An array of tuples with no type of its own: each element meets the
    // element type as it would any struct, a tuple written out field by
    // field, by name where it has names (see settleTuples).
    if (expr.kind === 'ArrayExpr' && to.kind === 'array' && from.kind === 'comptime_array') {
      const element = this.peelArraySize(to)
      if (unwrap(element).kind !== 'tuple') return
      for (const value of expr.elements) {
        const own = this.exprTypes.get(value)
        if (ungrouped(value).kind === 'TupleExpr') this.checkExpr(value, element)
        else if (own) this.coerce(value, own, element)
      }
      return
    }
    if (expr.kind !== 'TupleExpr' || to.kind !== 'tuple' || from.kind !== 'tuple' || to.fields.length !== expr.elements.length) return
    expr.elements.forEach((element, i) => {
      const value = argValue(element)
      const own = value && this.exprTypes.get(value)
      if (value && own && from.fields[i]) this.typeDefault(value, to.fields[i].type, own)
    })
  }

  // Give a constant expression the type it's used as. Its operands are
  // constants too, so the type goes down to the literals: 1.0 / 3 as an f32
  // is an f32 division of two f32 constants. `type` is a concrete type, or
  // the comptime type of an enclosing constant expression; `actual` is the
  // comptime type the expression was inferred as.
  private typeConstant(expr: AST.Expr, type: ResolvedType, actual: ResolvedType, checkLiterals = true): void {
    const again = (inner: AST.Expr, check = checkLiterals) => {
      const innerType = this.exprTypes.get(inner)
      if (innerType && isComptimeNumber(unwrap(innerType))) this.typeConstant(inner, type, innerType, check)
      else if (innerType && !isComptimeNumber(unwrap(type))) this.coerce(inner, innerType, type)
    }
    // A branch is one of the values the expression can have, so it has to be
    // a value of the type by itself, not only literal by literal: -1 is no
    // branch of a u32. A default type is chosen to hold its integers; as a
    // float it has to hold them exactly.
    // With a negative branch the default is a signed type, and the other
    // branches have to be values of it too, not only bits it has: no 64-bit
    // type holds both -1 and 18446744073709551615.
    const least = checkLiterals ? null : this.leastBranch(expr)
    const tail = (body: AST.FuncBody | AST.Expr) => {
      const value = bodyValue(body)
      if (!value) return
      const own = this.branchConstants.get(value)
      const checked = checkLiterals || isFloat(type) || (least !== null && least < 0n)
      if (own && checked && !isComptimeNumber(unwrap(type)) && !typeAssignable(type, own)) {
        this.error(value.span.start, `cannot assign ${typeToString(own)} to ${typeToString(type)}`)
        again(value, false)
      } else {
        again(value)
      }
    }
    switch (expr.kind) {
      case 'LiteralExpr': {
        // Each literal has to fit by its own value: 1.0 + 16777217 isn't an f32.
        // One that isn't checked that way (the operand of a negation, a
        // constant with no type but its default) still has to be a number
        // the type has the bits for: 18446744073709551616 is no i64.const.
        const own = this.inferLiteral(expr)
        const fits = checkLiterals ? typeAssignable(type, own) : own.kind !== 'comptime_int' || hasBitsFor(type, own.value)
        if (!isComptimeNumber(type) && !fits) {
          this.error(expr.span.start, `cannot assign ${typeToString(own)} to ${typeToString(type)}`)
        }
        break
      }
      case 'GroupExpr':
      case 'TupleExpr': {
        const inner = groupedExpr(expr)
        if (inner) again(inner)
        break
      }
      case 'UnaryExpr':
        if (expr.op === '~' && (isFloat(type) || type.kind === 'comptime_float')) {
          this.error(expr.span.start, `'~' needs an integer, not ${typeToString(type)}`)
        }
        // The operand of a negation is only in range once negated: -(128) is an i8.
        again(expr.operand, false)
        break
      case 'BinaryExpr': {
        // 7 % 2 can't be computed as a float, nor 1 / 3 as an i128 yet.
        const problem = operandProblem(expr.op, type)
        if (problem) this.error(expr.span.start, problem)
        else if (SHIFT_OPS.has(expr.op)) this.checkShiftCount(expr.span.start, expr.right, type)
        again(expr.left)
        again(expr.right)
        break
      }
      case 'IfExpr':
        tail(expr.thenBranch)
        for (const elif of expr.elifs) tail(elif.thenBranch)
        if (expr.else_) tail(expr.else_)
        break
      case 'MatchExpr':
        for (const arm of expr.arms) tail(arm.body)
        break
      default: {
        // A constant with a fixed form (items.len, sizeof(T)) is emitted in its
        // default type and converted like any other value.
        if (isComptimeNumber(unwrap(type))) return
        const own = this.concretize(actual)
        this.exprTypes.set(expr, own)
        const from = unwrap(own)
        const to = unwrap(type)
        if (from.kind === 'primitive' && to.kind === 'primitive' && from.name !== to.name) {
          this.coercions.set(expr, type)
        }
        return
      }
    }
    this.exprTypes.set(expr, type)
  }

  // The least constant an if or match of constants can be, through branches
  // that are ifs or matches themselves. Null for any other expression. A
  // complement doesn't count: ~0 is a bit pattern, not a negative value.
  private leastBranch(expr: AST.Expr): bigint | null {
    const bodies = expr.kind === 'IfExpr' ? [expr.thenBranch, ...expr.elifs.map(elif => elif.thenBranch), expr.else_]
      : expr.kind === 'MatchExpr' ? expr.arms.map(arm => arm.body)
      : null
    if (!bodies) return null
    let least: bigint | null = null
    for (const body of bodies) {
      const value = body && bodyValue(body)
      const own = value && this.branchConstants.get(value)
      if (!value || !own || (own.kind === 'comptime_int' && own.bits)) continue
      const inner = groupedExpr(value) ?? value
      const constant = this.evalComptimeExpr(inner)
      const low = inner.kind === 'IfExpr' || inner.kind === 'MatchExpr' ? this.leastBranch(inner)
        : constant?.kind === 'int' ? constant.value
        : null
      if (low !== null && (least === null || low < least)) least = low
    }
    return least
  }

  inferUnary(expr: AST.UnaryExpr): ResolvedType {
    // &items[i] is checked as an address, without the bounds rules for reading.
    if (expr.op === '&' && expr.operand.kind === 'IndexExpr') {
      const addr = this.addressOfIndex(expr.operand)
      if (addr) return addr
      // An element of a *[!]T would be checked against the length its scan
      // finds: no address is given for one, which a slice of it has.
      const object = this.exprTypes.get(expr.operand.object)
      const framed = object && pointeeArray(object)
      if (object && framed && framed.sizes?.length === 1 && framed.sizes[0] === '!') {
        const text = this.textOf(expr.operand.object) ?? exprText(expr.operand.object) ?? 'z'
        this.error(expr.span.start, `cannot take the address of an element of ${typeToString(object)}: make a slice of it first, (${text}.ptr, ${text}.len), and take the address of the slice's element`)
        this.inferIndexValue(expr.operand.index)
        const u = unwrap(object)
        return pointer(framed.element, u.kind === 'pointer' && !!u.mutable, true)
      }
    }
    const said = this.errorsReported
    if (expr.op === '&' && expr.operand.kind === 'CastExpr') this.underAddress.add(expr.operand)
    // What `&` lays out is laid out with all that is in it, a type written
    // on it too: `&[1, 2]:[]u32`.
    const addressed = addressedLiteral(expr.operand)
    const laid = expr.op === '&' && (['ArrayExpr', 'RepeatExpr', 'TupleExpr', 'LiteralExpr'].includes(addressed.kind) || this.isConstructor(addressed))
    const operandType = laid ? this.layOut(() => this.inferExpr(expr.operand)) : this.inferExpr(expr.operand)
    const operand = unwrap(operandType)

    switch (expr.op) {
      case '!':
        this.requireBool(expr.operand, operandType, `operand of '!'`)
        return primitive('bool')
      case '-':
        // A negated literal is that literal (-128 is an i8); the steps of a
        // computed one stay its steps.
        if (operand.kind === 'comptime_int') return keepInexact(operand, comptimeInt(-operand.value, false, operandSteps(operand)), (v) => -v)
        if (operand.kind === 'comptime_float') return comptimeFloat(-operand.value, operand.f32 === undefined ? undefined : -operand.f32)
        if (!isNumeric(operand)) {
          // A refused value: what it is used for says nothing more
          this.error(expr.span.start, `'-' needs a number, not ${typeToString(operandType)}`)
          return RECOVERY
        }
        // The operand's range doesn't survive: -x of a u32#8 isn't below 8.
        return stripMax(operandType)
      case '~':
        // A bit pattern: ~3 is -4, and in a u32 it's 0xfffffffc.
        if (operand.kind === 'comptime_int') return keepInexact(operand, comptimeInt(~operand.value, true, operandSteps(operand)), (v) => ~v)
        if (!isInteger(operand)) {
          this.error(expr.span.start, `'~' needs an integer, not ${typeToString(operandType)}`)
          return RECOVERY
        }
        return stripMax(operandType)
      case '&': {
        // A nested function written as a value was refused already (N39)
        const operand = ungrouped(expr.operand)
        if (operand.kind === 'IdentExpr') {
          const sym = this.lookup(operand.name)
          if (sym?.kind === 'func' && sym.nested) return RECOVERY
        }
        if (expr.operand.kind === 'IndexExpr') {
          const addr = this.addressOfIndex(expr.operand)
          if (addr) return addr
        }
        // Inferred again (the argument of a call of a shared name, of a
        // generic, a method's receiver), a place & gave the address of has
        // that address as its type already: it is not taken twice.
        if (this.addressed.has(expr.operand)) return operandType
        // A refused value (a type's name) has no address to say anything of
        if (operandType === RECOVERY) return RECOVERY
        // `&x as T` is `&(x as T)`: where the cast was refused and its
        // message said what was meant (see castPrecedence), the & is taken
        // as meant, its value the cast's type, and nothing more is said.
        if (expr.operand.kind === 'CastExpr' && this.errorsReported !== said && this.castPrecedence(expr.operand)) return operandType
        // A value that lies in memory (a field of a struct a pointer points
        // to, and what is in it, a pointer or a slice too): where it is, as
        // a pointer as mutable as the place.
        const place = this.placeAddress(expr.operand, operandType)
        if (place) {
          this.addressed.add(expr.operand)
          this.exprTypes.set(expr.operand, place)
          return place
        }
        // Address-of on a value: anonymous data section allocation
        const innerExpr = expr.operand
        const litExpr = addressedLiteral(innerExpr)
        const literal = litExpr.kind === 'LiteralExpr' || litExpr.kind === 'ArrayExpr' ||
          litExpr.kind === 'RepeatExpr' || litExpr.kind === 'TupleExpr' || this.isConstructor(litExpr)
        // A number written as a pointer, (4096:*u32) or (0:?*u32), is no
        // literal laid out in a cell: it is the address itself.
        const numeral = litExpr.kind === 'LiteralExpr' && litExpr.value.kind !== 'string'
        // `&mut lit` is no spelling of its own, a string's or a typed
        // array's included (`&mut "abc"`, `&mut [1, 2]:[2]u8`).
        if (literal && writtenMut(litExpr)) this.refuseRefMut(expr, litExpr, '', operandType)
        // A string literal is its own address, as it is without the &.
        if (literal && !numeral && (operandType.kind === 'pointer' || operandType.kind === 'slice')) return operandType
        // A row of a packed array, *[NxM]T, is a place, and the *[M]T it is
        // read as is its address: &m.tiles[0], &p[1].
        if (this.packedRow(expr.operand)) return operandType
        // A pointer, a slice or a many-pointer that has no place in memory
        // (a variable, a call's result, a cast, a number) has no address to
        // give, and it is no cell's: & before one is refused, not read as
        // the pointer.
        const pointerLike = unwrap(operandType)
        if ((!literal || numeral) && (pointerLike.kind === 'pointer' || pointerLike.kind === 'slice')) {
          if (!unresolved(operandType) && this.errorsReported === said) this.error(expr.span.start, this.alreadyPointer(expr.operand, operandType))
          return operandType
        }
        if (literal) {
          const dataId = litExpr.span.start
          if (litExpr.kind === 'LiteralExpr' || litExpr.kind === 'ArrayExpr' || litExpr.kind === 'RepeatExpr') {
            (litExpr as AST.LiteralExpr | AST.ArrayExpr | AST.RepeatExpr).dataId = dataId
          }
          // An array literal with no type written is laid out as the type a
          // let of it holds ([a, b] of i32s is a [2]i32, ["ab", "cde"] two
          // slices), as it is where a pointer to that type is wanted: its
          // elements meet that type, and the ones known only when the
          // program runs are stored into its cell.
          // (One that is wrong already, or holds a host reference, is
          // refused as it is.)
          const settled = this.errorsReported === said && !hostIn(operandType)
          if (settled && (litExpr.kind === 'ArrayExpr' || litExpr.kind === 'RepeatExpr') && operandType.kind === 'comptime_array') {
            const cell = this.concretize(operandType)
            if (unwrap(cell).kind === 'array') return this.checkExpr(expr, pointer(cell, writtenMut(litExpr)))
          }
          // So is an array literal that is a part of a tuple literal laid
          // out: &(ps: [x, 1:u32], n: x) is a *(ps: [2]u32, n: u32).
          if (settled && litExpr.kind === 'TupleExpr' && holdsComptimeArray(operandType)) {
            return this.checkExpr(expr, pointer(this.concretize(operandType), writtenMut(litExpr)))
          }
          const arrType: ArrayRT = { kind: 'array', element: operandType, sizes: [1] }
          // &literal is a constant cell, which may share its bytes with an
          // equal one; &mut literal a writable one of its own.
          this.addLiteral(dataId, litExpr, arrType)
          return pointer(operandType, writtenMut(litExpr))
        }
        // A variable is held in registers (9.2), and so is a field of one.
        const held = ungrouped(innerExpr)
        let root = held
        while (root.kind === 'MemberExpr' && (root.member.kind === 'field' || root.member.kind === 'index')) root = ungrouped(root.object)
        const variable = root.kind === 'IdentExpr' ? this.lookup(root.name) : undefined
        const name = root.kind === 'IdentExpr' ? root.name : ''
        if (variable && (variable.kind === 'local' || variable.kind === 'param' || variable.kind === 'return' || variable.kind === 'global')) {
          this.error(expr.span.start, root === held
            ? `'${name}' has no address: a variable is held in registers`
            : `'${exprText(held) ?? name}' has no address: it is part of '${name}', a variable held in registers`)
        } else {
          // `&p[1] as u32` is `&(p[1] as u32)`: where that is said (see
          // castPrecedence), the & is taken as meant, its value the cast's.
          const hint = this.castPrecedence(innerExpr)
          this.error(expr.span.start, `& requires a literal, a value in memory, or an element of an array, slice or many-pointer${hint}`)
          if (hint) return operandType
        }
        return pointer(operandType, true)
      }
    }
  }

  // Whether an expression is a row of a packed array (*[NxM]T, in place or
  // not): it lies in memory, and its value is the *[M]T where it is.
  private packedRow(expr: AST.Expr): boolean {
    const e = ungrouped(expr)
    if (e.kind !== 'IndexExpr') return false
    const object = this.exprTypes.get(e.object)
    const u = object && unwrap(object)
    return u?.kind === 'pointer' && (pointeeArray(u)?.sizes?.length ?? 0) > 1
  }

  // What & before a pointer, slice or many-pointer that has no place in
  // memory is told, with what was meant where it is a cast's (see
  // castPrecedence).
  private alreadyPointer(operand: AST.Expr, type: ResolvedType): string {
    const text = this.textOf(operand) ?? castText(operand)
    const what = text === null ? 'this value' : `'${text}'`
    return `${what} is already a pointer (${typeToString(type)}): drop the &${this.castPrecedence(operand)}`
  }

  // A cast binds tighter than &, so `&p[1] as [*]u8` is `&(p[1] as [*]u8)`,
  // the & of the cast. Where it is written so (not in parentheses) and what
  // is cast has an address, what that means is said after the message that
  // refuses the & or the cast: ` (a cast binds tighter than &: for the
  // address of p[1], write (&p[1]) as [*]u8)`. Nothing for anything else.
  castPrecedence(operand: AST.Expr): string {
    if (operand.kind !== 'CastExpr' || !this.hasAddress(operand.expr)) return ''
    const text = this.textOf(operand) ?? castText(operand)
    const innerText = this.textOf(operand.expr) ?? exprText(operand.expr)
    if (text === null || innerText === null || !text.startsWith(innerText)) return ''
    return ` (a cast binds tighter than &: for the address of ${innerText}, write (&${innerText}) ${text.slice(innerText.length).trim()})`
  }

  // Whether & gives an address for an expression already inferred, said
  // without checking it again: an element of a slice, an array pointer or a
  // many-pointer, a row of a packed array, or a value that lies in memory.
  private hasAddress(expr: AST.Expr): boolean {
    const e = ungrouped(expr)
    if (e.kind !== 'IndexExpr' && e.kind !== 'MemberExpr') return false
    if (this.packedRow(e)) return true
    if (e.kind === 'IndexExpr') {
      const object = this.exprTypes.get(e.object)
      const framed = object && pointeeArray(object)
      if (framed && framed.sizes?.length === 1 && framed.sizes[0] === '!') return false
    }
    const type = this.exprTypes.get(e)
    return !!type && this.placeAddress(e, type) !== null
  }

  // .len of a *[!]T is found by a scan; a *[?]T's length prefix is not read
  // yet.
  private lengthRead(expr: AST.MemberExpr, objType: ResolvedType): void {
    this.scannable(expr.span.start, objType)
    const u = unwrap(objType)
    const array = u.kind === 'pointer' ? unwrap(u.pointee) : u
    if (array.kind === 'array' && array.sizes?.[0] === '?') {
      this.error(expr.span.start, `.len of ${typeToString(objType)} is not supported yet: its length prefix is not read`)
    }
  }

  // An optional pointer or slice may be none: it is resolved with if let or
  // ?? before it is indexed, dereferenced or read through (reference 2.5,
  // Optional Types). Reports what was done with it, and gives the type it
  // has once resolved, so that checking goes on as if it were.
  private resolvedFirst(offset: number, type: ResolvedType, what: string | (() => string)): ResolvedType {
    const u = unwrap(type)
    if (!isOptional(u)) return type
    const done = typeof what === 'string' ? what : what()
    this.error(offset, `cannot ${done} ${typeToString(type)}: it may be none — resolve it with 'if let' or '??' first`)
    return unwrapOptional(u)
  }

  inferMember(expr: AST.MemberExpr): ResolvedType {
    const member = expr.member
    const what = () => member.kind === 'deref' ? 'dereference'
      : member.kind === 'field' ? `use .${member.name} on`
      : member.kind === 'index' ? `use .${member.value} on`
      : `use .${typeToString(this.resolveType(member.type))} on`
    const read = this.inferExpr(expr.object)
    if (unresolved(read)) return RECOVERY
    const objType = this.resolvedFirst(expr.span.start, read, what)

    // Unwrap named types to access underlying structure
    const unwrappedType = unwrap(objType)

    switch (expr.member.kind) {
      case 'field': {
        const fieldName = expr.member.name
        // Look up field in tuple/struct
        const nameAt = expr.span.end - fieldName.length
        if (unwrappedType.kind === 'tuple') {
          const f = unwrappedType.fields.find((f) => f.name === fieldName)
          if (f) return this.usedField(f, nameAt).type
        }
        // Auto-deref: pointer to tuple allows field access (loads from memory)
        if (unwrappedType.kind === 'pointer') {
          const pointeeType = unwrap(unwrappedType.pointee)
          if (pointeeType.kind === 'tuple') {
            const f = pointeeType.fields.find((f) => f.name === fieldName)
            if (f) return this.usedField(f, nameAt).type
          }
        }
        // Slice built-in fields: .ptr, .len, and .wid, the width of an
        // element (a row pointer's in a table), known at compile time. A name
        // for a slice, a pointer or an array is the type it names: seen
        // through here, as anywhere. A length or a width is a u32, a constant
        // where the type has the number, as sizeof is (#203).
        const sliceType = unwrappedType.kind === 'pointer' ? unwrap(unwrappedType.pointee) : unwrappedType
        if (unwrappedType.kind === 'slice') {
          if (expr.member.name === 'ptr') {
            return manyPointer(unwrappedType.element, unwrappedType.mutable)
          }
          if (expr.member.name === 'len') {
            return primitive('u32')
          }
          if (expr.member.name === 'wid') return primitive('u32')
        }
        // Auto-deref: pointer to slice allows .ptr/.len access
        if (unwrappedType.kind === 'pointer' && sliceType.kind === 'slice') {
          if (expr.member.name === 'ptr') {
            return manyPointer(sliceType.element, sliceType.mutable)
          }
          if (expr.member.name === 'len') {
            return primitive('u32')
          }
          if (expr.member.name === 'wid') return primitive('u32')
        }
        // An array literal's length is the number of its elements, as a
        // variable's of it is: [1, 2].len is 2, compiled as that constant.
        // Nothing of the literal is evaluated, so one with a call in it has
        // none: no call is skipped.
        if ((unwrappedType.kind === 'comptime_array' || unwrappedType.kind === 'comptime_list') && expr.member.name === 'len') {
          if (this.callsIn(expr.object)) {
            this.error(expr.span.start, 'the length of a literal with calls is not a constant: write the count')
            return RECOVERY
          }
          const n = BigInt(unwrappedType.kind === 'comptime_array' ? unwrappedType.count : unwrappedType.elements.length)
          this.constants.set(expr, { kind: 'int', value: n })
          return comptimeInt(n)
        }
        // Array type built-in fields: .ptr, .len, .wid
        if (unwrappedType.kind === 'array') {
          if (expr.member.name === 'ptr') {
            // A fixed array held by value is its elements, in registers or
            // read out of memory: there is no address to give. One that lies
            // in memory has the address of the place, given with &.
            if (isValueArray(unwrappedType)) {
              const text = exprText(expr.object)
              const place = text && this.placeAddress(expr.object, objType) ? ` (where it lies in memory, (&${text}).ptr is its address)` : ''
              this.error(expr.span.start, `cannot take .ptr of ${typeToString(objType)}: a fixed array held by value has no address${place}`)
              return RECOVERY
            }
            this.neverInMemory(unwrappedType.element, expr.span.start, 'point to')
            return manyPointer(unwrappedType.element)
          }
          if (expr.member.name === 'len') {
            if (unwrappedType.sizes === null) {
              this.error(expr.span.start, `cannot get .len on unbounded array ${typeToString(objType)} - length is unknown`)
              return primitive('u32')
            }
            this.lengthRead(expr, objType)
            // N, also of a packed [NxM]T: the number of its rows
            return primitive('u32')
          }
          if (expr.member.name === 'wid') {
            // The width of an element is its size in memory, which a host
            // reference has none of (as sizeof).
            if (hostIn(unwrappedType.element)) this.neverInMemory(unwrappedType.element, expr.span.start, 'take the width of')
            return primitive('u32')
          }
        }
        // Pointer-to-array type built-in fields: .ptr, .len, .wid
        if (unwrappedType.kind === 'pointer' && sliceType.kind === 'array') {
          const arrayType = sliceType
          // As writable as the pointer: .ptr of a *mut [N]T is a [*]mut T
          if (expr.member.name === 'ptr') {
            return manyPointer(arrayType.element, unwrappedType.mutable)
          }
          if (expr.member.name === 'len') {
            if (arrayType.sizes === null) {
              this.error(expr.span.start, `cannot get .len on unbounded array ${typeToString(arrayType)} - length is unknown`)
              return primitive('u32')
            }
            this.lengthRead(expr, objType)
            // N, also of a packed *[NxM]T: the number of its rows (2.5)
            return primitive('u32')
          }
          if (expr.member.name === 'wid') return primitive('u32')
        }
        if (unwrappedType.kind === 'enum') {
          this.error(expr.span.start, `no field '${expr.member.name}' on type ${typeToString(objType)}: take a variant apart with match or if let`)
          return RECOVERY
        }
        this.error(expr.span.start, `no field '${expr.member.name}' on type ${typeToString(objType)}`)
        return RECOVERY
      }

      case 'index': {
        // Tuple index access: t.0, t.1
        if (unwrappedType.kind === 'tuple') {
          const idx = expr.member.value
          if (idx >= 0 && idx < unwrappedType.fields.length) {
            return unwrappedType.fields[idx].type
          }
        }
        // Auto-deref: pointer to tuple allows index access
        if (unwrappedType.kind === 'pointer') {
          const pointeeType = unwrap(unwrappedType.pointee)
          if (pointeeType.kind === 'tuple') {
            const idx = expr.member.value
            if (idx >= 0 && idx < pointeeType.fields.length) {
              return pointeeType.fields[idx].type
            }
          }
        }
        this.error(expr.span.start, `invalid tuple index`)
        return RECOVERY
      }

      case 'deref': {
        // Pointer dereference: p.* - only valid for basic pointers *T
        // Many-pointers [*]T and slices []T should use [0] syntax instead
        if (unwrappedType.kind === 'pointer') {
          // A table is row pointers, not the rows: there is no [N][M]T in
          // memory to load or store whole.
          if (tableRow(unwrappedType)) {
            this.error(expr.span.start, `cannot use .* on ${typeToString(objType)}: a table holds pointers to rows that lie apart — load one row with [i].*`)
          }
          // A many-pointer and a framed array have no length to load by:
          // there is no whole value, as for a slice
          const held = unwrap(unwrappedType.pointee)
          if (held.kind === 'array' && (held.sizes === null || held.sizes.some((n) => typeof n !== 'number'))) {
            this.error(expr.span.start, `cannot use .* on ${typeToString(objType)} - use [0] to access the first element`)
            return RECOVERY
          }
          return unwrappedType.pointee
        }
        if (unwrappedType.kind === 'array' || unwrappedType.kind === 'slice') {
          this.error(expr.span.start, `cannot use .* on ${typeToString(objType)} - use [0] to access the first element`)
          return unwrappedType.element
        }
        this.error(expr.span.start, `cannot dereference non-pointer type ${typeToString(objType)}`)
        return RECOVERY
      }

      case 'type': {
        // Type pun: ptr.u32, array.u64, etc.
        // Returns a many-pointer to the punned type, preserving mutability
        const punType = this.resolveType(expr.member.type)

        // For slice types: []u8.u32 → [*]u32 (preserves slice mutability)
        if (unwrappedType.kind === 'slice') {
          return manyPointer(punType, unwrappedType.mutable)
        }

        // For pointer types: preserve mutability through type pun
        if (unwrappedType.kind === 'pointer') {
          return manyPointer(punType, unwrappedType.mutable)
        }

        // A value in registers, a number or an array held by value, has no
        // memory to view (4.6)
        if (objType !== RECOVERY) {
          const view = typeToString(punType)
          const text = exprText(expr.object) ?? 'it'
          const held = unwrappedType.kind === 'array' || unwrappedType.kind === 'comptime_array' ? 'held by value' : 'held in a register'
          const convert = isNumeric(unwrappedType) ? ` (write ${text} as ${view} to convert it)` : ''
          this.error(expr.span.start, `.${view} views memory through a pointer: '${text}' is a ${typeToString(objType)} ${held}${convert}`)
        }
        return RECOVERY
      }
    }
  }

  // The source of an expression as written, where the checker has the source
  // (an instance's offsets are the generic's plus a multiple of the stride);
  // otherwise what the syntax tree says of the usual forms (names, members,
  // indexing, calls, parentheses), or null.
  private textOf(expr: AST.Expr): string | null {
    if (this.source) {
      const start = expr.span.start % INSTANCE_STRIDE
      const end = expr.span.end - (expr.span.start - start)
      return this.source.slice(start, end)
    }
    return exprText(expr)
  }

  // items[start..end] is a []T over the same memory. On a *[N]T, constant
  // bounds, or ranged ones that fit, are checked at compile time and give a
  // []T. On a many-pointer the range is unchecked, like its indexing, and needs
  // an end. Otherwise the result is ?[]T: none unless start <= end <= length,
  // checked at runtime.
  inferSlice(expr: AST.SliceExpr): ResolvedType {
    // A fixed array in memory is ranged where it is there, as a *[N]T.
    const ranged = this.reachInPlace(expr.object, this.inferExpr(expr.object))
    const objType = unwrap(this.resolvedFirst(expr.span.start, ranged, 'take a range of'))
    // A bound is what an index is: an integer of at most 32 bits, signed or
    // not. A negative one is, as an unsigned number, past any length.
    let refusedBound = false
    const bound = (e: AST.Expr | null): { value: bigint | null; max: bigint | null } => {
      if (!e) return { value: null, max: null }
      const type = this.inferIndexValue(e, 'a range bound')
      if (type === RECOVERY) refusedBound = true
      const t = unwrap(type)
      const c = this.constantInType(e) as unknown as { kind: string; value?: bigint } | null
      if (c && c.kind === 'int' && typeof c.value === 'bigint') return { value: c.value, max: c.value + 1n }
      const limit = t.kind === 'primitive' ? (t.max !== undefined ? BigInt(t.max) : unsignedLimit(t)) : null
      return { value: null, max: limit }
    }
    const start = bound(expr.start)
    const end = bound(expr.end)
    // A refused value has its error: it has no range to say anything of.
    // Nor has a pointer to a type that did not resolve, which may or may not
    // be an array; a pointer to an array of one, or a slice of one, has.
    if (ranged === RECOVERY || pointsToRefused(ranged)) return RECOVERY

    let elem: ResolvedType
    let mutable: boolean
    let proven: boolean
    const pointee = objType.kind === 'pointer' ? unwrap(objType.pointee) : null
    if (objType.kind === 'slice') {
      elem = objType.element
      mutable = !!objType.mutable
      // Only the whole slice is known to fit.
      proven = (expr.start === null || start.value === 0n) && expr.end === null
    } else if (pointee?.kind === 'array' && pointee.sizes === null) {
      elem = pointee.element
      mutable = !!(objType as { mutable?: boolean }).mutable
      if (!expr.end) this.error(expr.span.start, `a range on a many-pointer needs an end: it has no length`)
      proven = true
    } else if (pointee?.kind === 'array' && pointee.sizes?.length === 1 && typeof pointee.sizes[0] === 'number') {
      elem = pointee.element
      mutable = !!(objType as { mutable?: boolean }).mutable
      const n = BigInt(pointee.sizes[0])
      const s = expr.start ? start : { value: 0n, max: 1n }
      const e = expr.end ? end : { value: n, max: n + 1n }
      // Proven when the end can't pass n and the start can't pass the end.
      const endFits = e.max !== null && e.max <= n + 1n
      const startFits = s.value === 0n || (e.value !== null && s.max !== null && s.max <= e.value + 1n)
      proven = endFits && startFits
      if (s.value !== null && e.value !== null && (s.value < 0n || s.value > e.value || e.value > n)) {
        this.error(expr.span.start, `range ${s.value}..${e.value} is out of bounds for ${typeToString(objType)}`)
        proven = true // already reported; don't add a second error
      }
    } else {
      // An array of host references has no range: it is held in registers,
      // and none is ever in memory for a slice to reach.
      const element = objType.kind === 'array' || objType.kind === 'comptime_array' ? objType.element : null
      this.error(expr.span.start, element && hostIn(element)
        ? `cannot take a range of ${typeToString(objType)}: an array held in registers has no range, and a host reference is never in memory: reach each element by a constant index`
        : `cannot take a range of ${typeToString(objType)}: use a slice or a pointer to an array of N elements, *[N]T`)
      return RECOVERY
    }
    // A refused bound (a type's name) has its error: whether the range fits
    // is not asked as well.
    if (refusedBound || [expr.start, expr.end].some((e) => e !== null && this.exprTypes.get(e) === RECOVERY)) return RECOVERY
    return slice(elem, mutable, !proven)
  }

  // The number of elements in a range, when it's known at compile time.
  rangeLength(expr: AST.SliceExpr): bigint | null {
    const objType = unwrap(this.exprTypes.get(expr.object) ?? this.inferExpr(expr.object))
    const pointee = objType.kind === 'pointer' ? unwrap(objType.pointee) : null
    const size = pointee?.kind === 'array' && pointee.sizes?.length === 1 && typeof pointee.sizes[0] === 'number'
      ? BigInt(pointee.sizes[0]) : null
    const value = (e: AST.Expr | null, fallback: bigint | null): bigint | null => {
      if (!e) return fallback
      const c = this.constantInType(e) as unknown as { kind: string; value?: bigint } | null
      return c && c.kind === 'int' && typeof c.value === 'bigint' ? c.value : null
    }
    const start = value(expr.start, 0n)
    const end = value(expr.end, size)
    return start !== null && end !== null && end >= start ? end - start : null
  }

  // dst[a..b] = v fills the range with v, a value of its element type (a
  // number, a struct, a slice, a pointer: anything an element can be
  // assigned); dst[a..b] = src copies the elements of src into it, a slice
  // or an array of that element type that is no element itself. The range is written, so it must be
  // in bounds without a runtime check, like an indexed write. A copy also
  // needs both lengths known at compile time and equal; memcpy is the
  // explicit form for a runtime length.
  checkRangeAssignment(target: AST.SliceExpr, op: string, value: AST.Expr): void {
    if (op !== '=') {
      this.error(target.span.start, `a range can only be assigned with =`)
      return
    }
    const dst = this.inferSlice(target)
    this.exprTypes.set(target, dst)
    if (dst.kind !== 'slice') return
    if (dst.optional) {
      this.error(target.span.start, `writing to a range needs bounds known to fit: use constant or ranged bounds (on a slice, only s[..])`)
    }
    if (!dst.mutable) {
      this.error(target.span.start, `cannot write through a const range — use *mut or []mut for mutable access`)
    }
    const elem = dst.element
    // An element as it lies in memory: in a table, the pointer to its row.
    const cell = tableRow(dst) ?? elem
    const fill = (): void => {
      this.checkExpr(value, cell, 'fill value')
      this.fills.add(target)
    }
    const dstLen = this.rangeLength(target)
    const lengths = (srcLen: bigint | null): void => {
      if (dstLen === null || srcLen === null) {
        this.error(target.span.start, `copying into a range needs both lengths known at compile time; use memcpy for a runtime length`)
      } else if (dstLen !== srcLen) {
        this.error(target.span.start, `cannot copy ${srcLen} elements into a range of ${dstLen}`)
      }
    }
    const valueType = unwrap(this.inferExpr(value))
    const isScalar = valueType.kind === 'primitive' || valueType.kind === 'comptime_int' || valueType.kind === 'comptime_float'
    if (isScalar) {
      // A number fills no pointers: `t[..] = 0` would point every row of a
      // table at the address 0. A plain pointer element still takes an
      // address written as one (`0 as *u8`), and an optional one takes 0 as none.
      const ptr = unwrap(cell)
      if (valueType.kind === 'comptime_int' && ptr.kind === 'pointer' && !ptr.optional) {
        const t = exprText(target.object) ?? 't'
        const n = exprText(value) ?? 'n'
        this.error(value.span.start, tableRow(dst)
          ? `a fill of ${t}'s rows takes a row pointer, not a number: to fill each row, write for row in ${t} { row[..] = ${n} }`
          : `a fill of pointers takes a pointer, not a number: for an address, write ${n} as ${typeToString(cell)}`)
        this.inferExpr(value)
        return
      }
      fill()
      return
    }
    // An array literal that is no element is the elements to copy, held in
    // registers as an array value is: `buf[0..2] = [1, 2]`. Rows copied
    // into a table are laid out, as its rows are, and so written `&`; rows
    // copied into a mutable table are rows of its own, `mut` like any rows
    // of a *mut table.
    if (valueType.kind === 'comptime_array' && !this.fits(value, cell)) {
      const held = array(elem, [valueType.count])
      if (cell === elem) {
        this.checkExpr(value, held)
        this.exprTypes.set(value, held)
      } else {
        this.checkExpr(value, pointer(held, !!tableRow(dst) && dst.mutable))
      }
      lengths(BigInt(valueType.count))
      return
    }
    // A value that can be assigned to an element fills, even where it is an
    // array of elements as well (a Node of `type Node = *[2]Node`). Anything
    // else is a copy: the source is a slice or pointer to an array of the
    // same elements.
    const srcElem = valueType.kind === 'slice' ? valueType.element
      : valueType.kind === 'pointer' && unwrap(valueType.pointee).kind === 'array' ? (unwrap(valueType.pointee) as ArrayRT).element
      : valueType.kind === 'array' ? valueType.element
      : null
    // (Its type says it where it is an array of elements: looking at it as
    // an element would leave its type taken for one.) Elements whose type
    // did not resolve are taken for the range's: a copy of them is checked
    // as a copy (its lengths), and says nothing of what they are.
    const elements = !!srcElem && (unresolved(srcElem) || typeEquals(unwrap(srcElem), unwrap(elem)))
    if (!srcElem || (elements ? typeAssignable(cell, valueType) : this.fits(value, cell))) {
      // A value that is no array is said to be no element.
      fill()
      return
    }
    if (!elements) {
      // Neither. A value of the element type as it is written, or a row a
      // table's rows can't be (a const one in a mutable table), was meant
      // to fill: the fill says why it can't, as `m[i] = r` would.
      const row = tableRow(dst)
      if (typeAssignable(elem, valueType) || (row && typeAssignable(pointer(row.pointee), valueType))) {
        fill()
        return
      }
      this.error(value.span.start, `cannot copy ${typeToString(valueType)} into a range of ${typeToString(elem)}`)
      return
    }
    if (valueType.kind === 'slice' && valueType.optional) {
      this.error(value.span.start, `the source range may be out of bounds: resolve it with ?? or if let first`)
      return
    }
    // A table's elements are pointers to its rows: the rows of a const table
    // are not to be written through a mutable one (as m[i] = r is refused).
    const rows = tableRow(valueType)
    if (rows && !typeAssignable(cell, rows)) {
      this.error(value.span.start, `cannot copy ${typeToString(valueType)} into a range of ${typeToString(cell)}: its rows are ${typeToString(rows)}`)
      return
    }
    // An array held in registers is stored element by element; its rows are
    // values, which no row pointer can point to.
    if (valueType.kind === 'array' && cell !== elem) {
      this.error(value.span.start, `cannot copy ${typeToString(valueType)} into a range of ${typeToString(cell)}: its rows are held in registers`)
      return
    }
    let srcLen: bigint | null = null
    if (value.kind === 'SliceExpr') srcLen = this.rangeLength(value)
    else {
      const arr = valueType.kind === 'pointer' ? unwrap(valueType.pointee) : valueType
      if (arr.kind === 'array' && arr.sizes?.length === 1 && typeof arr.sizes[0] === 'number') srcLen = BigInt(arr.sizes[0])
    }
    lengths(srcLen)
  }

  // A value with no type written takes the type of what it is made of
  // (concretize). A literal that holds slices, [three, four] for pointers to
  // arrays of different lengths, holds each as a slice of its length (9.5),
  // and the rows of one written out are each that type: the literals it is
  // made of, written out or as the branches of an if or a match, are
  // converted to it, element by element.
  private settleLiteral(expr: AST.Expr, type: ResolvedType): void {
    const value = ungrouped(expr)
    // A refused if or match has its error: its branches say nothing more.
    if (this.exprTypes.get(value) === RECOVERY) return
    if (value.kind === 'ArrayExpr' || value.kind === 'RepeatExpr' || value.kind === 'TupleExpr') {
      const own = this.exprTypes.get(value)
      if (own && settles(value, type) && this.rowsAlike(value, type)) this.coerce(value, own, type)
      return
    }
    const bodies = value.kind === 'IfExpr' ? [value.thenBranch, ...value.elifs.map((elif) => elif.thenBranch), value.else_]
      : value.kind === 'MatchExpr' ? value.arms.map((arm) => arm.body)
      : []
    for (const body of bodies) {
      const tail = body ? bodyValue(body) : null
      if (tail) this.settleLiteral(tail, type)
    }
  }

  // Rows written out with no type are of the first one's type: one of
  // another length is no row of it, and has no type with it in registers.
  // Data lays them out apart, as slices of their own lengths.
  private rowsAlike(value: AST.Expr, type: ResolvedType): boolean {
    const t = unwrap(type)
    if (value.kind !== 'ArrayExpr' || t.kind !== 'array') return true
    const row = unwrap(this.peelArraySize(t))
    if (row.kind !== 'array' || row.sizes?.length !== 1 || typeof row.sizes[0] !== 'number') return true
    for (const element of value.elements) {
      const own = this.exprTypes.get(element)
      if (own?.kind !== 'comptime_array' || own.count === row.sizes[0]) continue
      const cell = unwrap(row.element)
      const data = cell.kind === 'primitive' ? `, data rows: *[${value.elements.length}][]${typeToString(cell)} = ...` : ' with data'
      this.error(element.span.start, `rows of different lengths: this one has ${own.count} elements and the first ${row.sizes[0]}; give the rows one length, or lay them out as slices${data}`)
      return false
    }
    return true
  }

  // The row pointer an element of a table is (tableRow), remembered with the
  // table it is an element of, for the note an error about it gets.
  private rowsOf = new WeakMap<ResolvedType, ResolvedType>()

  private rowOf(table: ResolvedType): PointerRT | null {
    const row = tableRow(table)
    if (row) this.rowsOf.set(row, table)
    return row
  }

  // In an instance, a type parameter that is a fixed array makes [*]T, []T
  // and *[N]T tables (2.5): an element is a pointer to its row, where the
  // generic's code wants a T. The note says so and how to have rows instead.
  private rowNote(offset: number, actual: ResolvedType, expected: ResolvedType): NonNullable<TypeError['notes']> | undefined {
    if (offset < INSTANCE_STRIDE) return undefined
    const tableOf = (row: ResolvedType, value: ResolvedType) => {
      const table = this.rowsOf.get(row)
      const pointee = pointeeArray(row)
      return table && pointee && typeEquals(pointee, value) ? { table, pointee } : null
    }
    // &s[i] of a table is where the row pointer is, a **[M]T where a *T
    // is wanted (4.7).
    const addressOf = (address: ResolvedType, wanted: ResolvedType) => {
      const a = unwrap(address)
      const w = unwrap(wanted)
      return a.kind === 'pointer' && w.kind === 'pointer' ? tableOf(a.pointee, unwrap(w.pointee)) : null
    }
    const found = tableOf(actual, expected) ?? tableOf(expected, actual) ?? addressOf(actual, expected) ?? addressOf(expected, actual)
    if (!found) return undefined
    const message = `in a ${typeToString(found.table)} each element is a pointer to its row (reference 2.5): ${rowsAdvice(found.pointee)}`
    return [{ offset, message }]
  }

  // The type of &items[i] for a slice or *[N]T: *T when the index is known to
  // be in range, otherwise ?*T (none when out of range, checked at runtime).
  // Returns null for other containers, which keep the usual rules.
  private addressOfIndex(expr: AST.IndexExpr): ResolvedType | null {
    // The element of a fixed array in memory is where it is there.
    const indexed = this.inferExpr(expr.object)
    const objType = unwrap(this.resolvedFirst(expr.span.start, this.reachInPlace(expr.object, indexed), 'index'))
    let elem: ResolvedType
    let mutable: boolean
    let size: number | null
    const arr = pointeeArray(objType)
    if (objType.kind === 'slice') {
      elem = objType.element
      mutable = !!objType.mutable
      size = null
    } else if (objType.kind === 'pointer' && arr?.sizes?.length === 1 && typeof arr.sizes[0] === 'number') {
      elem = arr.element
      mutable = !!objType.mutable
      size = arr.sizes[0]
    } else if (objType.kind === 'pointer' && arr && arr.sizes === null) {
      // A many-pointer has no length: its element's address is never
      // checked, as reading the element is not (4.7). In a table ([*][M]T)
      // the element is the row pointer, so &p[i] is a **[M]T.
      const element = this.rowOf(objType) ?? arr.element
      this.inferIndexValue(expr.index)
      this.exprTypes.set(expr, element)
      return pointer(element, !!objType.mutable)
    } else {
      return null
    }
    // The element of a table is its row pointer: &m[i] is where that is.
    elem = this.rowOf(objType) ?? elem
    this.inferIndexValue(expr.index)
    this.exprTypes.set(expr, elem)
    const idx = this.constantInType(expr.index)
    let proven = false
    if (size !== null) {
      if (idx && idx.kind === 'int') {
        if (idx.value < 0n || idx.value >= BigInt(size)) {
          this.error(expr.index.span.start, `index ${idx.value} out of bounds for ${typeToString(objType)}`)
        }
        proven = true
      } else {
        proven = this.indexInRange(expr, size)
      }
    }
    return pointer(elem, mutable, !proven)
  }

  private indexInRange(expr: AST.IndexExpr, arraySize: number): boolean {
    // A name for a ranged integer proves what its range does
    const idxType = this.exprTypes.has(expr.index) ? unwrap(this.exprTypes.get(expr.index) as ResolvedType) : undefined
    if (idxType?.kind !== 'primitive') return false
    if (idxType.max !== undefined) return idxType.max <= arraySize
    // A u8 or u16 can't exceed its width: a u8 always indexes a *[256]T.
    const limit = unsignedLimit(idxType)
    return limit !== null && limit <= 65536n && limit <= BigInt(arraySize)
  }

  // An index is an offset in 32-bit memory: an integer no wider than that.
  // A range's bounds are the same.
  private inferIndexValue(index: AST.Expr, what = 'an index'): ResolvedType {
    const type = this.inferExpr(index)
    const t = unwrap(type)
    if (t.kind === 'comptime_int' && t.bits) {
      // A bit pattern is the u32 it stands for: ~4294967280 is 15.
      this.checkExpr(index, primitive('u32'))
    } else if (t.kind === 'comptime_int') {
      this.coerce(index, type, addressType(t))
    } else if (!isInteger(t) || (byteSize(t) ?? 8) > 4) {
      this.error(index.span.start, `${what} must be an integer of at most 32 bits, not ${typeToString(type)}`)
      // Refused: whether it is in range is not asked as well
      return RECOVERY
    }
    return type
  }

  // A write to an element whose index isn't known to be in range, whatever
  // the element is (4.7): the element is written through its address.
  private unprovenWrite(target: AST.IndexExpr): void {
    const container = this.exprTypes.get(target.object)
    this.error(target.index.span.start, container && unwrap(container).kind === 'slice'
      ? `writing to an element of a slice needs its index checked: use if let on its address (&s[i])`
      : container && framedArray(container)
      ? `writing to an element of ${typeToString(container)} needs its index checked: its length is only found at run time, by a scan`
      : `writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])`)
  }

  // An index into a null-terminated *[!]T (or [!]T): its length is only
  // found at run time, by a scan for the zero element at its end, so no index
  // is known to be in range, a constant one either, as on a slice.
  private framedIndex(expr: AST.IndexExpr, objType: ResolvedType, unproven: (elem: ResolvedType, problem: string, why?: string) => ResolvedType): ResolvedType {
    const framed = framedArray(objType) as ArrayRT
    this.scannable(expr.span.start, objType)
    const shown = typeToString(pointer(framed))
    const idx = this.evalComptimeExpr(expr.index)
    return idx?.kind === 'int'
      ? unproven(framed.element, `index ${idx.value} on ${shown}`, `: its length is only found at run time, by a scan`)
      : unproven(framed.element, `runtime index on ${shown}`)
  }

  // The length of a *[!]T is the number of elements before the first one
  // whose bytes are all zero: a scan reads each element as one integer, so
  // it has to be 1, 2, 4 or 8 bytes wide.
  private scannable(offset: number, objType: ResolvedType): void {
    const framed = framedArray(objType)
    if (!framed) return
    const element = tableRow(objType) ?? framed.element
    const width = byteSize(element)
    if (width === 1 || width === 2 || width === 4 || width === 8) return
    this.error(offset, `cannot find the length of ${typeToString(pointer(framed))}: the scan for its zero end needs elements of 1, 2, 4 or 8 bytes`)
  }

  inferIndex(expr: AST.IndexExpr): ResolvedType {
    // if let and ?? resolve the index they are given, not one it is taken
    // from: in m[i][j] ?? 0 the row m[i] still has to be in range.
    const resolvable = this.insideIfLetCondition
    this.insideIfLetCondition = false
    let indexed = this.inferExpr(expr.object)
    this.insideIfLetCondition = resolvable
    const index = this.inferIndexValue(expr.index)
    // An index whose type has the error says nothing more, nor does one of
    // a value whose kind did not resolve. An array, or a pointer to one, of
    // elements whose type did not resolve is checked as an array: its length
    // and how it is held are known.
    if (unresolvedKind(indexed) || unresolved(index)) return RECOVERY
    // A fixed array that lies in memory is indexed at run time through its
    // address, as the *[N]T it is there. A constant index picks the element
    // where it is, as in an array held in registers.
    if (this.evalComptimeExpr(expr.index)?.kind !== 'int') indexed = this.reachInPlace(expr.object, indexed)
    // A name for a slice, an array or a pointer is the type it names
    const objType = unwrap(this.resolvedFirst(expr.span.start, indexed, 'index'))

    // An element of a table is its row pointer. A row has no optional type:
    // like a value element, an index not known to be in range is resolved
    // where it is taken, with if let or ??.
    const row = this.rowOf(indexed)
    const noOptional = (elem: ResolvedType) => row ? 'rows are not optional' : `no optional type for ${typeToString(elem)}`
    // An index that isn't known to be in range: the element is an optional
    // when it can be one, checked when it is read; otherwise if let or ??
    // has to resolve the index where it is taken.
    const unproven = (elem: ResolvedType, problem: string, why = ''): ResolvedType => {
      // An element whose own type did not resolve may be one that has an
      // optional (a pointer): read, it is refused, and says nothing more. A
      // pointer or a slice to such a type is one, whatever that type is.
      if (!row && unwrap(elem) === RECOVERY && this.writingTo !== expr) return RECOVERY
      if (!row && (unwrap(elem).kind === 'pointer' || unwrap(elem).kind === 'slice')) {
        if (this.looking && !this.unproven.has(expr)) this.lookUnproven.push(expr)
        this.unproven.add(expr)
        return optionalOf(elem)
      }
      if (this.writingTo === expr) this.unprovenWrite(expr)
      else if (!this.insideIfLetCondition && this.runTimeArgument === 0) {
        this.error(expr.index.span.start, `${problem} requires 'if let' or '??'${why} (${noOptional(elem)})`)
      }
      return row ?? elem
    }

    if (objType.kind === 'slice') {
      // A slice's length is a run-time value, so no index is known to be in
      // range, a constant one either.
      const elem = objType.element
      const idx = this.evalComptimeExpr(expr.index)
      const shown = typeToString(objType)
      return idx?.kind === 'int'
        ? unproven(elem, `index ${idx.value} on ${shown}`, `: a slice's length is only known at run time`)
        : unproven(elem, `runtime index on ${shown}`)
    }

    // An array literal indexed where it is written ([a, b][1]) is its
    // elements, held in registers as a value array's are: one is picked by
    // a constant index, and nothing is read from memory.
    if (objType.kind === 'comptime_array') {
      // Its elements are written out as the type they settle on, as for a
      // let: ["ab", "cde"] holds two slices, not the pointers it is made of.
      this.settleLiteral(expr.object, this.concretize(objType))
      const idx = this.evalComptimeExpr(expr.index)
      if (idx === null || idx.kind !== 'int') {
        this.error(expr.index.span.start, hostIn(objType.element)
          ? `dynamic index on an array literal of ${typeToString(objType.element)} — an element of an array held in registers is reached by a constant index only, and a host reference is never in memory`
          : `dynamic index on an array literal — its elements are held in registers and picked by a constant index: lay it out in memory with & to index it at run time`)
      } else if (idx.value < 0n || idx.value >= BigInt(objType.count)) {
        this.error(expr.index.span.start, `index ${idx.value} out of bounds for [${objType.count}]${typeToString(objType.element)}`)
      } else if (expr.index.kind !== 'LiteralExpr') {
        // Codegen picks the element by the index's value, which only a
        // literal shows: [x, y][0 + 1] and [x, y][(1)] have theirs recorded.
        this.constants.set(expr.index, idx)
      }
      return objType.element
    }

    if (objType.kind === 'array') {
      // A [!]T is held as its pointer, and indexed as a *[!]T is.
      if (framedArray(objType)) return this.framedIndex(expr, objType, unproven)
      if (objType.sizes?.[0] === '?') {
        this.error(expr.span.start, `indexing ${typeToString(objType)} is not supported yet: its length prefix is not read`)
        return objType.element
      }
      // Multi-dimensional: [N,M]T indexed once returns *[M]T
      if (objType.sizes && objType.sizes.length > 1) {
        const remainingDims = objType.sizes.slice(1)
        return pointer(array(objType.element, remainingDims))
      }
      // Value array [N]T: require compile-time constant index
      if (objType.sizes && objType.sizes.length === 1 && typeof objType.sizes[0] === 'number') {
        const n = objType.sizes[0]
        const idx = this.evalComptimeExpr(expr.index)
        if (idx === null || idx.kind !== 'int') {
          // A host reference is never in memory: no pointer or slice reaches
          // one, so the only way to an element is a constant index.
          this.error(expr.index.span.start, hostIn(objType.element)
            ? `dynamic index on value type [${n}]${typeToString(objType.element)} — an element of an array held in registers is reached by a constant index only, and a host reference is never in memory`
            : `dynamic index on value type [${n}]${typeToString(objType.element)} — use a pointer or slice for dynamic access`)
        } else if (idx.value < 0n || idx.value >= BigInt(n)) {
          this.error(expr.index.span.start, `index ${idx.value} out of bounds for [${n}]${typeToString(objType.element)}`)
        } else if (expr.index.kind !== 'LiteralExpr') {
          // Codegen picks the element by the index's value, which only a
          // literal shows: v[1 + 1], v[(2)] and v[k] with a def the checker
          // resolves have theirs recorded.
          this.constants.set(expr.index, idx)
        }
      }
      return objType.element
    }

    if (objType.kind === 'pointer') {
      // If pointing to an array type (e.g., *[12]u32 or *[12,16]u32)
      const pointee = unwrap(objType.pointee)
      if (pointee.kind === 'array') {
        const arrayType = pointee
        const sizes = arrayType.sizes
        // A packed *[NxM]T indexed once is the address of a row, a *[M]T:
        // nothing is loaded, but the row index is checked against N as any
        // other, and like a row of a table it has no optional type.
        const packed = sizes !== null && sizes.length > 1
        const elem = packed ? pointer(array(arrayType.element, sizes.slice(1)), objType.mutable) : arrayType.element
        const shown = typeToString(objType)
        const notOptional = (problem: string): ResolvedType => {
          if (!this.insideIfLetCondition && this.runTimeArgument === 0) this.error(expr.index.span.start, `${problem} requires 'if let' or '??' (rows are not optional)`)
          return elem
        }
        // Fixed-size pointer array *[N]T: check bounds
        if (sizes && typeof sizes[0] === 'number') {
          const n = sizes[0]
          const idx = this.constantInType(expr.index)
          if (idx === null || idx.kind !== 'int') {
            // Ranged index: statically safe if max <= array size
            if (!this.indexInRange(expr, n)) {
              const written = this.exprTypes.get(expr.index)
              const idxType = written && unwrap(written)
              // A range that may pass N proves nothing, so the index is
              // checked as one with no range is: an optional element, or
              // one resolved by if let or ??. Elsewhere the range is what
              // was meant to prove it, and is reported.
              const canBeOptional = !packed && !row && (unwrap(elem).kind === 'pointer' || unwrap(elem).kind === 'slice')
              if (idxType?.kind === 'primitive' && idxType.max !== undefined && !canBeOptional && !this.insideIfLetCondition) {
                this.error(expr.index.span.start, `index type ${typeToString(idxType)} may exceed ${shown} bounds (max index ${idxType.max - 1} >= ${n}) — narrow the index range to fit`)
              } else {
                return packed ? notOptional(`runtime index on ${shown}`) : unproven(elem, `runtime index on ${shown}`)
              }
            }
          } else if (idx.value < 0n || idx.value >= BigInt(n)) {
            this.error(expr.index.span.start, `index ${idx.value} out of bounds for ${shown}`)
          }
        } else if (framedArray(objType)) {
          return this.framedIndex(expr, objType, unproven)
        } else if (sizes?.[0] === '?') {
          this.error(expr.span.start, `indexing ${typeToString(objType)} is not supported yet: its length prefix is not read`)
        }
        return packed ? elem : row ?? elem
      }
      // A *T points to one T: index 0 is that T, as .* is, and any other
      // index is past it, unchecked. A [*]T is the way to index past one.
      const one = this.evalComptimeExpr(expr.index)
      if (!(one?.kind === 'int' && one.value === 0n)) {
        this.error(expr.index.span.start, `cannot index ${typeToString(objType)} past its one element: read it with .*, or index a [*]${typeToString(objType.pointee)}`)
      }
      return objType.pointee
    }

    this.error(expr.span.start, `cannot index type ${typeToString(indexed)} — indexing requires an array, slice, or pointer type`)
    return RECOVERY
  }

  // if let and ?? on an index check it against a length: a many-pointer
  // ([*]T) and a pointer to one T have none, and their index is never
  // checked. The element itself may still be an optional, which is checked.
  private checksSomething(expr: AST.Expr, what: string): void {
    if (expr.kind !== 'IndexExpr') return
    const objType = this.exprTypes.get(expr.object)
    const u = objType && unwrap(objType)
    if (u?.kind !== 'pointer' || u.optional) return
    const pointee = unwrap(u.pointee)
    if (pointee.kind === 'array' && pointee.sizes !== null) return
    const element = pointee.kind === 'array' ? pointee.element : pointee
    if (isOptional(unwrap(element))) return
    this.error(expr.span.start, `${what} has nothing to check here: ${typeToString(u)} has no length, so its index is never checked — index it directly`)
  }

  inferCoalesce(expr: AST.CoalesceExpr): ResolvedType {
    // Infer the left expression — allow runtime indexing for primitive elements
    this.insideIfLetCondition = true
    const leftType = this.inferExpr(expr.expr)
    this.insideIfLetCondition = false

    this.checksSomething(expr.expr, '??')
    // Determine the unwrapped type
    let elemType: ResolvedType
    if (leftType === RECOVERY) {
      // A refused value has its error already
      elemType = RECOVERY
    } else if (isOptional(leftType)) {
      elemType = unwrapOptional(leftType)
    } else if (expr.expr.kind === 'IndexExpr' || provenRange(expr.expr, leftType)) {
      // Primitive element: leftType is already the unwrapped element type.
      // A range proven in bounds is a plain slice, the fallback never used,
      // as a proven index's is (#228).
      elemType = leftType
    } else {
      this.error(expr.span.start, `?? requires an optional expression or bounds-checked index${nullQuestion(leftType)}`)
      elemType = leftType
    }

    // Check fallback type is compatible (checkExpr handles coercion). Given
    // for the const pointer or slice the left side's value is the mutable one
    // of, the fallback is given for that too: in println(rest ?? "") nothing
    // is written through it, so "" needs no mut.
    const target = this.coalesceTargets.get(expr)
    this.coalesceTargets.delete(expr)
    if (target && constOf(elemType, target)) this.checkExpr(expr.fallback, target)
    // A look (the type of an argument that decides a type parameter) knows
    // nothing yet of what the whole is given for: what is wrong with the
    // fallback is for the check of it that follows to say.
    else if (!target && this.looking > 0) this.attempt(expr.fallback, () => this.checkExpr(expr.fallback, elemType))
    else this.checkExpr(expr.fallback, elemType)

    // Record element type for codegen
    this.types.set(typeKey(expr.span.start, 'CoalesceBinding'), elemType)

    return elemType
  }

  inferTuple(expr: AST.TupleExpr): ResolvedType {
    const fields: ResolvedField[] = []
    for (const arg of expr.elements) {
      // Shorthand: (x:) means use variable x
      const value = argValue(arg)
      const argType = value ? this.inferExpr(value) : VOID
      // A literal not given for a struct makes its own: a name it gives is
      // the field's declaration.
      fields.push(arg.name ? this.declaredFieldAt(arg.name, argType, arg.span.start) : field(null, argType))
    }
    // (x) is grouping, not a 1-element tuple
    if (fields.length === 1 && !fields[0].name) return fields[0].type
    // A primitive type's name among the parts, refused, says the whole was
    // likely meant as something else, (x:i64) as the annotation x:i64: the
    // tuple is refused with it, and its uses say nothing more.
    const typeNamed = (arg: AST.Arg) => {
      const value = argValue(arg)
      return value?.kind === 'IdentExpr' && PRIMITIVE_NAMES.has(value.name) && !this.lookup(value.name)
    }
    if (expr.elements.some(typeNamed)) return RECOVERY
    return tuple(fields)
  }

  // typedByContext: the elements are about to be checked against a declared
  // element type, one by one, so they aren't settled on a type here.
  inferArray(expr: AST.ArrayExpr, typedByContext = false): ResolvedType {
    if (expr.elements.length === 0) {
      // Empty array - needs context to determine element type
      // For now, return comptime list with no elements
      return comptimeList([])
    }

    // Infer element types and unify
    const elemTypes = expr.elements.map((e) => this.inferExpr(e))
    const numbers = elemTypes.every(t => isScalar(unwrap(t)))
    const tuples = elemTypes.every(t => unwrap(t).kind === 'tuple')
    const elementType = typedByContext ? this.unifyTypes(elemTypes)
      : numbers ? this.unifyElements(expr.elements, elemTypes)
      : tuples ? this.settleTuples(expr.elements, elemTypes)
      : this.settleMixed(expr.elements, elemTypes)

    // Return comptime array literal - can coerce to []T, *[N]T, [N]T
    return comptimeArrayLiteral(elementType, expr.elements.length)
  }

  // Elements of more than one kind: what unifyTypes settles on when each
  // value among them is of that type (literal rows are checked where the
  // array gets its type), else the one type they all widen to, as for
  // numbers. A constant among them meets the others' type: [0, c] is a
  // [2]?Canvas for c: ?Canvas, and [0, s] no [2]i32 holding a slice.
  private settleMixed(elements: AST.Expr[], types: ResolvedType[]): ResolvedType {
    // A refused value fits whatever the others are.
    const own = types.filter((t) => !holdsRefused(t))
    const type = this.unifyTypes(own.length > 0 ? own : types)
    const literal = (t: ResolvedType) => t.kind === 'comptime_array' || t.kind === 'comptime_list'
    if (!types.some((t) => isComptimeNumber(unwrap(t))) && types.every((t) => literal(unwrap(t)) || typeAssignable(type, t))) return type
    // Elements with no one type are that one error, and nothing more is
    // said of them.
    const settled = this.unifyElements(elements, types)
    return this.commonType(types).odd ? RECOVERY : settled
  }

  // The element type of an array literal of numbers with no declared type:
  // the one type they all widen to, like the branches of an if. Each element
  // is converted to it.
  private unifyElements(elements: AST.Expr[], types: ResolvedType[]): ResolvedType {
    if (types.every(isComptimeNumber)) {
      // All constants: the default type that holds them all.
      const type = types.some(t => t.kind === 'comptime_float') ? this.concretize(comptimeFloat(0)) : this.unifyTypes(types)
      for (const [i, element] of elements.entries()) this.typeConstant(element, type, types[i])
      return type
    }
    const { type, odd } = this.commonType(types)
    if (odd) {
      const at = elements[types.indexOf(odd)]
      this.error(at.span.start, `elements have different types: ${typeToString(odd)} and ${typeToString(type)} (cast one explicitly)`)
      return type
    }
    for (const [i, element] of elements.entries()) if (!unresolved(types[i])) this.coerce(element, types[i], type)
    return type
  }

  // The element type of an array literal of tuples with no declared type.
  // Tuples that agree field by field, as the branches of an if do, are of
  // the type they agree on, each converted where it stands: (1, 2) and
  // (3, 5000000000) are an (i32, i64). Ones that don't agree are of the
  // first one's type, which each tuple written out meets as it would any
  // struct where the array gets its type (see typeDefault). A field that is
  // a string, or a pointer to a fixed array, of other lengths in each tuple
  // is a slice of them, as such values are as the elements of an array by
  // themselves: ["a", "bc"] is a [2][]u8, and [("a", 1), ("bc", 2)] a
  // [2]([]u8, i32).
  private settleTuples(elements: AST.Expr[], types: ResolvedType[]): ResolvedType {
    const settled = arraysOfOtherLengthsAsSlices(types)
    const { type, odd } = this.commonType(settled)
    // The tuples met are the first one's that holds no refused value: one
    // that does fits wherever it is used, and says nothing of the others.
    const own = settled.filter((t) => !holdsRefused(t))
    if (odd) return this.unifyTypes(own.length > 0 ? own : settled)
    for (const [i, element] of elements.entries()) if (!unresolved(types[i])) this.coerce(element, types[i], type)
    return type
  }

  inferRepeat(expr: AST.RepeatExpr): ResolvedType {
    // [value; count] - repeat value count times
    const valueType = this.inferExpr(expr.value)
    const countType = this.inferExpr(expr.count) // Type check the count expression

    // Count should be a compile-time integer; a refused one has its error
    const countValue = this.evalComptimeExpr(expr.count)
    if (!countValue || countValue.kind !== 'int') {
      if (countType !== RECOVERY || !this.refusedValue(expr.count)) this.error(expr.count.span.start, 'repeat count must be a compile-time integer')
      return comptimeArray(valueType)
    }

    const count = Number(countValue.value)
    if (count < 0) {
      this.error(expr.count.span.start, 'repeat count cannot be negative')
      return comptimeArrayLiteral(valueType, 0)
    }
    // As many elements and bytes as any array has, at most
    const tooLong = lengthProblem(countValue.value)
    const bytes = tooLong === null && hasOwnType(valueType) ? byteSize(array(valueType, [count])) : null
    if (tooLong || (bytes !== null && bytes > MAX_ARRAY_BYTES)) {
      this.error(expr.count.span.start, tooLong ?? arrayTooLarge(array(valueType, [count]), bytes as number))
      return RECOVERY
    }
    // A count written as a constant expression ([0; k], [0; 2 * 8]) is laid
    // out and compiled as its value.
    if (expr.count.kind !== 'LiteralExpr') this.constants.set(expr.count, countValue)

    // Return comptime array literal - can coerce to []T, *[N]T, [N]T
    return comptimeArrayLiteral(valueType, count)
  }

  inferIf(expr: AST.IfExpr): ResolvedType {
    return this.checkIfChain(expr)
  }

  // The type of an if or match with no expected type: the one type every
  // branch's value widens to. A branch that always exits has no say, and if
  // any other branch has no value, neither has the expression. Branches that
  // don't agree are an error where the value is used; in a statement they
  // just leave the expression without one.
  private unifyBranches(branches: Branch[], valueUsed: boolean): ResolvedType {
    const valued = branches.filter(b => !bodyExits(b.body, this.exhaustive))
    if (valued.length === 0 || valued.some(b => b.type.kind === 'void')) return VOID
    let type = valued[0].type
    if (valued.every(b => isComptimeNumber(b.type))) {
      // All constants: the expression is one too, typed by where it's used.
      // Every branch takes the type that holds them all, so they agree on a
      // default when nothing else types them: -2147483648 and 2147483648
      // are an i64 together, whichever comes first.
      type = standIn(valued.map(b => b.type))
      for (const b of valued) {
        const value = bodyValue(b.body)
        if (!value) continue
        this.branchConstants.set(value, b.type)
        this.typeConstant(value, type, b.type)
      }
      return type
    }
    // `&` before an array literal lays it out as the others' type, as the
    // literal is where that type is wanted: `if c { xs } else { &[] }`.
    // (One with no element of a type, `&[]`, is a pointer to no type yet.)
    const own = (b: Branch): ResolvedType => {
      const value = bodyValue(b.body)
      const literal = value && addressedArray(value) && b.type.kind === 'pointer' ? b.type.pointee : null
      return literal && (literal.kind === 'comptime_array' || literal.kind === 'comptime_list') ? literal : b.type
    }
    const common = this.commonType(valued.map(own))
    type = common.type
    const odd = valued.find(b => own(b) === common.odd)
    if (odd) {
      if (!valueUsed) return VOID
      const at = bodyValue(odd.body) ?? odd.body
      // A struct, a tuple or an array can't be cast: the fix is to say what
      // the value is.
      const kinds = ['tuple', 'array', 'comptime_array', 'comptime_list', 'slice']
      const uncast = (t: ResolvedType) => kinds.includes(unwrap(t).kind) || (t.kind === 'pointer' && ['comptime_array', 'comptime_list'].includes(unwrap(t.pointee).kind))
      const fix = uncast(odd.type) || uncast(type)
        ? ': give the value its type, as in let v: T = ..., and each branch is checked against T'
        : ' (cast one explicitly)'
      // An `&` array is shown as the array it lays out: `&[]` beside `&[1]`
      // is a *mut [0]i32, not a pointer to a literal not yet typed.
      const elementOf = (t: ResolvedType): ResolvedType | null => {
        const u = unwrap(t.kind === 'pointer' ? t.pointee : t)
        if (u.kind === 'comptime_list') return u.elements.length > 0 ? concretizeType(u.elements[0]) : null
        return u.kind === 'comptime_array' ? concretizeType(u.element) : null
      }
      const known = elementOf(odd.type) ?? elementOf(type) ?? primitive('i32')
      const shown = (t: ResolvedType): string => {
        const u = unwrap(t.kind === 'pointer' ? t.pointee : t)
        if (u.kind !== 'comptime_list' && u.kind !== 'comptime_array') return typeToString(t)
        const count = u.kind === 'comptime_list' ? u.elements.length : u.count
        const held = array(elementOf(u) ?? known, [count])
        return typeToString(t.kind === 'pointer' ? pointer(held, t.mutable) : held)
      }
      this.error(at.span.start, `branches have different types: ${shown(odd.type)} and ${shown(type)}${fix}`)
      // Refused: what it is used for says nothing more.
      return RECOVERY
    }
    const before = this.errorsReported
    for (const b of valued) {
      const value = bodyValue(b.body)
      if (!value) continue
      // A refused value fits wherever it is used (coerce takes its refused
      // parts to be what the type has there).
      if (unresolved(b.type)) continue
      // An array literal next to a pointer or a slice is laid out as one, as
      // it is wherever it meets that type: `if c { xs } else { [] }`.
      if (laidOutLiteral(value, own(b), type) || (addressedArray(value) && (unwrap(type).kind === 'slice' || unwrap(type).kind === 'pointer'))) this.checkExpr(value, type)
      else this.coerce(value, b.type, type)
    }
    // A branch refused for the type of the others refuses the whole.
    return this.errorsReported > before ? RECOVERY : type
  }

  // The one type several values, not all of them constants, widen to: the
  // widest of them. `odd` is one that doesn't widen to it, when they have no
  // such type.
  private commonType(all: ResolvedType[]): { type: ResolvedType; odd?: ResolvedType } {
    // A refused value fits wherever it is used: the others say what the
    // type is, and it is never the odd one. Constants alone say nothing of
    // it (they have no type of their own): with them the whole is refused,
    // or a tuple or array of refused parts where they are one (refusedShape).
    // A tuple or array literal that holds one meets the others where its
    // other parts are: its arity, its names, and the type of each other part.
    const types = all.filter((t) => !unresolved(t))
    if (types.length === 0) return { type: all[0] }
    if (types.length < all.length && types.every(onlyConstants)) {
      const shape = refusedShape(types)
      if (shape) return { type: shape }
    }
    const fits = (to: ResolvedType, t: ResolvedType) => typeAssignable(to, fillRefused(t, to))
    // Tuples with constants in them agree field by field, as their fields
    // would as values by themselves: (1, 0) and (0, n) are an (i32, i32).
    // A field that is a constant in each takes the default that holds them.
    // So do tuples that hold a refused value: (-true, 1) and (a, 2) are
    // whatever a is, and an i32.
    const tuples = types.filter((t): t is TupleRT => t.kind === 'tuple')
    const [first] = tuples
    const alike = tuples.length === types.length && tuples.every(t =>
      t.fields.length === first.fields.length && t.fields.every((f, i) => f.name === first.fields[i].name))
    if (alike && tuples.some((t) => holdsConstant(t) || holdsRefused(t))) {
      const tupleType = tuple(first.fields.map((f, i) => {
        const of = tuples.map(t => t.fields[i].type)
        return { ...f, type: of.every(isComptimeNumber) ? this.concretize(standIn(of)) : this.commonType(of).type }
      }))
      return { type: tupleType, odd: types.find(t => !fits(tupleType, t)) }
    }
    // A tuple that holds a refused value next to one of another shape is
    // the odd one, whichever comes first.
    const whole = types.filter((t) => !holdsRefused(t))
    if (whole.length > 0 && whole.length < types.length) {
      const { type, odd } = this.commonType(whole)
      return { type, odd: odd ?? types.find((t) => !fits(type, t)) }
    }
    let type = types[0]
    for (const t of types) {
      const constant = isComptimeNumber(unwrap(t))
      if (isComptimeNumber(unwrap(type)) || (!constant && typeAssignable(t, type))) type = t
    }
    // One value's range says nothing about the others'.
    type = stripMax(type)
    // A constant too big for that type widens it, if its own default type
    // holds the rest: n and 5000000000 are an i64.
    for (const t of types) {
      const own = this.concretize(t)
      if (isComptimeNumber(t) && !typeAssignable(type, t) && typeAssignable(own, type)) type = own
    }
    return { type, odd: types.find(t => !typeAssignable(type, t)) }
  }

  // An if, its elif branches and its else: the branches are tried in order,
  // each by a condition or, in an `if let` or `elif let`, by a value that
  // may have none (ifLetArm). A condition narrows in its own branch, and in
  // the later branches where it is false (Ranged Integers); the value of an
  // `if let` or `elif let` is no condition, and narrows nothing.
  // expected: the type the value is used as, when the context gives one.
  // Each branch is then checked against it; without one the branches settle
  // on a type between them, all of them together.
  private checkIfChain(expr: AST.IfExpr, expected?: ResolvedType): ResolvedType {
    const valueUsed = !this.statementExprs.has(expr)
    const branches: Branch[] = []
    const branch = (body: AST.FuncBody) => {
      if (expected) this.checkBodyAgainst(body, expected)
      else branches.push({ body, type: this.inferBody(body, valueUsed) })
    }
    let bound = true
    // The conditions before a branch, false where it runs, and what of the
    // branches before it has run by then: their conditions, and the bindings
    // and values of an `if let` or `elif let`. A narrowing holds in a branch
    // where nothing that runs from its condition on assigns the variable: a
    // write in the branch, or a call of a nested function that writes it in
    // the branch, in its condition or binding, or in a condition or value
    // before it (N18).
    const seen: AST.Expr[] = []
    const ran: unknown[] = []
    for (const arm of [expr, ...expr.elifs]) {
      const region = [...ran, arm.pattern, arm.condition, arm.thenBranch]
      this.withNarrowing(this.boundsAfterAllFalse(seen), region, expr.span.start, () => {
        if (arm.pattern) {
          bound = this.ifLetArm(arm, () => branch(arm.thenBranch)) && bound
          return
        }
        this.checkCondition(arm.condition)
        this.withNarrowing(this.boundsFrom(arm.condition, true), region, expr.span.start, () => branch(arm.thenBranch))
      })
      if (!arm.pattern) seen.push(arm.condition)
      ran.push(arm.pattern, arm.condition)
    }
    const else_ = expr.else_
    if (else_) this.withNarrowing(this.boundsAfterAllFalse(seen), [...ran, else_], expr.span.start, () => branch(else_))
    // Without an else branch, the expression can't produce a value
    if (!else_ || !bound) return VOID
    return expected ?? this.unifyBranches(branches, valueUsed)
  }

  // An `if let` or `elif let` branch: its value is checked for having one
  // (an optional that is not none, an index or range in range), and the
  // branch runs with the name bound to it. False, with neither checked,
  // when the pattern is not one name.
  private ifLetArm(arm: AST.IfExpr | AST.ElifBranch, branch: () => void): boolean {
    const pattern = arm.pattern
    if (pattern && (pattern.kind === 'variant' || pattern.kind === 'constructor')) return this.ifLetVariant(arm, pattern, branch)
    if (!pattern || pattern.kind !== 'binding') {
      this.error(arm.span.start, 'if let takes a name, or a variant pattern of an enum')
      return false
    }
    // Infer the value — allow runtime indexing for primitive elements
    this.insideIfLetCondition = true
    const condType = this.inferExpr(arm.condition)
    this.insideIfLetCondition = false

    this.checksSomething(arm.condition, 'if let')
    // Determine the unwrapped type
    let elemType: ResolvedType
    if (condType === RECOVERY) {
      // A refused value has its error already
      elemType = RECOVERY
    } else if (isOptional(condType)) {
      elemType = unwrapOptional(condType)
    } else if (arm.condition.kind === 'IndexExpr' || provenRange(arm.condition, condType)) {
      // Primitive element: condType is already the unwrapped element type.
      // A proven range always binds, as a proven index does.
      elemType = condType
    } else {
      // An enum is taken apart by its variants: a name alone binds no one.
      const hint = unwrap(condType).kind === 'enum'
        ? `: ${typeToString(condType)} is an enum, taken apart with a variant pattern, if let ${(unwrap(condType) as EnumRT).variants[0].name} = ${arm.condition.kind === 'IdentExpr' ? arm.condition.name : '...'}`
        : nullQuestion(condType)
      this.error(arm.span.start, `if let requires an optional expression or bounds-checked index${hint}`)
      elemType = condType
    }
    const unwrapped = elemType
    elemType = this.heldByValue(unwrapped, pattern.span.start, () => typeToString(unwrapped))

    // The binding is seen in the branch only, which is a scope of its own:
    // a `let` there is seen in that branch only too.
    const prevScope = this.currentScope
    const then: Scope = { parent: prevScope, symbols: new Map() }
    // The binding is defined at its name, not at the value it is taken from
    this.bindName(then, pattern.name, elemType, arm.span.start, 'if let', arm, pattern.span.start)
    this.declare(arm)
    this.types.set(typeKey(arm.condition.span.start, 'IfLetBinding'), elemType)
    this.currentScope = then
    try {
      branch()
    } finally {
      this.currentScope = prevScope
    }
    return true
  }

  // `if let Grey(b) = c` or `elif let Red = c`: the branch runs where the
  // value, an enum, is that variant, with the names bound to its fields.
  // The value is a value like any other: an index into it is checked as
  // any index is, and a variant pattern tests one thing, its variant.
  private ifLetVariant(arm: AST.IfExpr | AST.ElifBranch, pattern: AST.MatchPattern & { kind: 'variant' | 'constructor' }, branch: () => void): boolean {
    const valueType = this.inferExpr(arm.condition)
    const said = this.declared.has(arm)
    const error = (message: string) => {
      if (!said) this.error(arm.span.start, message)
      else this.errorsReported++
    }
    // The clash of a name with one in scope is said first, and the name is
    // still declared, as a name an if let binds is: its uses in the branch
    // are its own, and say nothing more.
    const prevScope = this.currentScope
    const then: Scope = { parent: prevScope, symbols: new Map() }
    const clashes = new Set<string>()
    for (const { name, at } of patternBindings(pattern, arm.span.start)) {
      const reported = this.errorsReported
      this.bindName(then, name, null, arm.span.start, 'if let', arm, at)
      if (this.errorsReported > reported) clashes.add(name)
    }
    const found = this.variantPattern(pattern, valueType, arm.condition, 'if let', error)
    const twice = found.bindings ? boundTwice(pattern, 'if let', clashes, error, (at) => this.firstDeclared(at)) : []
    this.declare(arm)
    const bindings = onceEach(found.bindings ?? patternBindings(pattern, arm.span.start).map((b) => ({ ...b, type: RECOVERY })), twice)
    for (const b of bindings) this.bindName(then, b.name, b.type, arm.span.start, 'if let', arm, b.at)
    this.currentScope = then
    try {
      branch()
    } finally {
      this.currentScope = prevScope
    }
    return true
  }

  private checkBodyAgainst(body: AST.FuncBody, expected: ResolvedType): void {
    if (body.kind === 'Block') this.inBlock(body.stmts, () => this.checkBlockAgainst(body, expected))
    else this.checkExpr(body.expr, expected)
  }

  private checkBlockAgainst(body: AST.Block, expected: ResolvedType): void {
    for (let i = 0; i < body.stmts.length - 1; i++) {
      this.checkStmt(body.stmts[i])
    }
    const last = body.stmts[body.stmts.length - 1]
    if (last?.kind === 'ExpressionStmt') {
      this.statementExprs.delete(last.expr)
      this.checkExpr(last.expr, expected)
      return
    }
    if (last) this.checkStmt(last)
    const wanted = expected.kind !== 'void' && !(expected.kind === 'tuple' && expected.fields.length === 0)
    if (wanted && !bodyExits(body, this.exhaustive)) {
      this.error(last?.span.start ?? body.span.start, `this branch has no value: expected ${typeToString(expected)}`)
    }
  }

  // valueUsed: whether something takes the value of the body's last expression.
  private inferBody(body: AST.FuncBody | AST.Expr, valueUsed = true): ResolvedType {
    if (body.kind === 'Block') {
      return this.inBlock(body.stmts, () => {
        for (const [i, stmt] of body.stmts.entries()) {
          this.checkStmt(stmt, valueUsed && i === body.stmts.length - 1)
        }
        // Block's type is the last expression statement, if any
        const last = body.stmts[body.stmts.length - 1]
        if (last?.kind === 'ExpressionStmt') {
          return this.exprTypes.get(last.expr) ?? VOID
        }
        return VOID
      })
    }
    const expr = body.kind === 'ArrowBody' ? body.expr : body
    if (valueUsed) this.statementExprs.delete(expr)
    else this.statementExprs.add(expr)
    return this.inferExpr(expr)
  }

  // A literal pattern is compared with the subject, so it has to be a value
  // of the subject's type; a variant pattern names a variant of the
  // subject's enum, and takes its payload apart. The names a pattern binds
  // are its arm's own, and no more free to take than those of a `for`.
  // Gives each arm's bindings, which its body is checked with (inArm).
  private checkMatchSubject(expr: AST.MatchExpr): Binding[][] {
    let subjectType = this.inferExpr(expr.subject)
    // A constant subject (1, a def, a fixed array's len) has no type for the
    // patterns to be compared in: it takes its default one, as the
    // initializer of a let without a type does.
    if (isComptimeNumber(subjectType)) {
      const type = this.concretize(subjectType)
      this.typeConstant(expr.subject, type, subjectType, false)
      subjectType = type
    }
    const subject = unwrap(stripMax(subjectType))
    const covered = new Set<number>()
    let catchAll = false
    // The literal values the arms match so far (#212, #213), and whether a
    // pattern was refused: what the arms cover is then not known.
    const values = new Set<string>()
    const wholeVariants = new Set<number>()
    let anyRefused = false
    const ranged = unwrap(subjectType)
    const max = ranged.kind === 'primitive' ? ranged.max : undefined
    const inSource = expr.span.start < INSTANCE_STRIDE
    const unreached = (arm: AST.MatchArm, why: string, said: boolean) => {
      if (inSource && !said) this.warn(arm.span.start, `this pattern never matches: ${why}`)
    }
    // An unknown variant or a name as the whole pattern leaves what the
    // arms cover unknown: no coverage error is added to it.
    let unknownCover = false
    const armBindings = expr.arms.map((arm) => {
      const bindings: Binding[] = []
      // A name that clashes is that one error, and is still declared: its
      // uses in the arm are its own, and say nothing more. Each name is
      // defined where it stands, as ownNamesOf has it: a later clash is told
      // what that one could not take (see ownFirst)
      const clashes = new Set<string>()
      const before = this.errorsReported
      for (const { name, at } of arm.patterns.flatMap((p) => patternBindings(p, arm.span.start))) {
        const reported = this.errorsReported
        this.bindName(this.currentScope, name, null, arm.span.start, 'match', arm, at)
        if (this.errorsReported > reported) clashes.add(name)
      }
      // A name an accepted pattern binds twice
      const twice: string[] = []
      const clashed = this.errorsReported > before
      const said = this.declared.has(arm)
      this.declare(arm)
      const error = (message: string) => {
        if (!said) this.error(arm.span.start, message)
        else this.errorsReported++
      }
      let refused = false
      for (const pattern of arm.patterns) {
        if (catchAll) unreached(arm, 'an earlier _ matches every value', said)
        if (pattern.kind === 'wildcard') {
          catchAll = true
          continue
        }
        // Only a number, a bool or _ is compared: a tuple pattern would
        // never match.
        if (pattern.kind === 'tuple') {
          error(`match cannot compare a tuple pattern yet: compare one field at a time`)
          refused = true
          continue
        }
        if (pattern.kind === 'binding') {
          // Said where the name does not clash: a clash is the one error.
          if (!clashed) error('a name as the whole pattern is not implemented: write _ and use the subject')
          refused = true
          unknownCover = true
          continue
        }
        if (pattern.kind === 'variant' || pattern.kind === 'constructor') {
          const found = this.variantPattern(pattern, subjectType, expr.subject, 'match', error)
          if (found.unknown) unknownCover = true
          // A variant's name, or its constructor that only binds names or
          // _, matches the whole variant: once is enough (#213)
          const whole = pattern.kind === 'variant' || pattern.elements.every((e) =>
            e.kind === 'namedShort' || e.pattern.kind === 'binding' || e.pattern.kind === 'wildcard')
          if (found.index !== null && wholeVariants.has(found.index) && !catchAll) unreached(arm, `an earlier pattern matches ${pattern.type} already`, said)
          if (found.index !== null && whole) wholeVariants.add(found.index)
          if (found.index !== null) covered.add(found.index)
          if (found.bindings === null) refused = true
          else {
            twice.push(...boundTwice(pattern, 'match', clashes, error, (at) => this.firstDeclared(at)))
            bindings.push(...found.bindings)
          }
          continue
        }
        const value = pattern.value
        const type = value.kind === 'int' ? comptimeInt(value.value)
          : value.kind === 'float' ? comptimeFloat(value.value)
          : value.kind === 'bool' ? primitive('bool')
          : null
        const comparable = subject.kind === 'primitive' && (byteSize(subject) ?? 16) <= 8
        if (!type || !comparable || !typeAssignable(subject, type)) {
          const shown = type ? typeToString(type) : 'a string'
          const hint = value.kind === 'string' && isInteger(subject) ? ` — ${notACharacter(value.bytes)}` : ''
          error(`cannot match ${typeToString(subjectType)} against ${shown}${hint}${nullQuestion(subjectType)}`)
          anyRefused = true
          continue
        }
        // A value outside a ranged subject's range would never match: an
        // error in the source, a dead arm in an instance (#214)
        if (max !== undefined && value.kind === 'int' && (value.value < 0n || value.value >= BigInt(max)) && inSource) {
          error(`cannot match ${typeToString(subjectType)} against ${typeToString(type)}: a ${typeToString(subjectType)} is below ${max}, so this arm would never run`)
          anyRefused = true
          continue
        }
        const key = value.kind === 'int' ? `i${value.value}` : value.kind === 'bool' ? `b${value.value}` : value.kind === 'float' ? `f${value.value}` : ''
        if (values.has(key) && !catchAll) unreached(arm, `an earlier pattern matches ${key.slice(1)} already`, said)
        values.add(key)
      }
      // An arm of several patterns matches where any of them does, and
      // binds nothing: which pattern matched is not known in its body.
      if (arm.patterns.length > 1 && bindings.length > 0 && !refused) {
        const binding = arm.patterns.find((p) => patternBindings(p, arm.span.start).length > 0)
        error(`an arm of several patterns binds no names: give ${binding ? patternText(binding) : 'it'} an arm of its own`)
        refused = true
      }
      // A refused pattern still declares the names it would bind, as refused
      // values: their uses say nothing more.
      if (refused) {
        anyRefused = true
        return onceEach(arm.patterns.flatMap((p) => patternBindings(p, arm.span.start)).map((b) => ({ ...b, type: RECOVERY })), twice)
      }
      return onceEach(bindings, twice)
    })
    // A match on an enum handles every variant, or has a _ arm.
    if (subject.kind === 'enum') {
      const missing = subject.variants.filter((_, k) => !covered.has(k)).map((v) => v.name)
      if (catchAll || missing.length === 0) this.exhaustive.add(expr)
      else if (!unknownCover && !this.declared.has(expr)) {
        this.error(expr.span.start, `match on ${typeToString(subjectType)} does not handle ${spoken(missing)}: add an arm for each, or a _ arm`)
      }
      this.declare(expr)
    } else if (!catchAll && !unknownCover && !anyRefused && !expr.comptimeIf && subjectType !== RECOVERY && !unresolved(subjectType)) {
      // Any other match covers every value too (#212): a _ arm, both bools,
      // or each value of a small ranged subject. Any other subject (a
      // pointer, a slice, a struct) takes no literal pattern: only _ covers it.
      const all = subject.kind !== 'primitive' ? false
        : isBool(subject) ? values.has('btrue') && values.has('bfalse')
        : max !== undefined && max <= 4096 && Array.from({ length: max }, (_, k) => values.has(`i${k}`)).every(Boolean)
      // Such a match ends where its every arm does (blockTerminates)
      if (all) this.exhaustive.add(expr)
      else if (!this.declared.has(expr)) {
        const bool = subject.kind === 'primitive' && isBool(subject)
        this.error(expr.span.start, `match on ${typeToString(subjectType)} does not handle every value: add a _ arm${bool ? ', or an arm for true and one for false' : ''}`)
      }
      this.declare(expr)
    }
    return armBindings
  }

  // A variant pattern, Red or Rgb(r, g, b), on a value of `valueType`: the
  // variant it names, by its tag, and the names it binds with their fields'
  // types, null where the pattern is refused (said through `error`).
  // `unknown`: it names no variant of the enum.
  private variantPattern(
    pattern: AST.MatchPattern & { kind: 'variant' | 'constructor' }, valueType: ResolvedType, value: AST.Expr,
    context: 'match' | 'if let', error: (message: string) => void,
  ): { index: number | null; bindings: Binding[] | null; unknown?: true } {
    const e = unwrap(stripMax(valueType))
    if (valueType === RECOVERY) return { index: null, bindings: null }
    if (e.kind !== 'enum') {
      // A type whose name is declared twice (a type and an enum) has that
      // error: which one the pattern meant is not known.
      if (valueType.kind === 'named' && this.contested.has(valueType.name)) return { index: null, bindings: null, unknown: true }
      // A struct's constructor pattern compares fields, which nothing does yet.
      const sym = this.lookup(pattern.type)
      if (pattern.kind === 'constructor' && sym?.kind === 'type' && unwrap(sym.type).kind === 'tuple') {
        this.recordReference(pattern.type, pattern.span.start)
        error(context === 'match'
          ? 'match cannot compare a struct pattern yet: compare one field at a time'
          : `if let cannot compare a struct pattern yet: take it apart with let ${structPatternHint(pattern)} = ${exprText(value) ?? '...'}`)
        return { index: null, bindings: null }
      }
      const pointee = e.kind === 'pointer' ? unwrap(e.pointee) : null
      if (pointee?.kind === 'enum') {
        error(`cannot match ${typeToString(valueType)} against the variant pattern ${pattern.type}: match what it points to, ${exprText(value) ?? '...'}.*`)
        return { index: null, bindings: null }
      }
      error(`cannot match ${typeToString(valueType)} against the variant pattern ${pattern.type}: only an enum has variants`)
      return { index: null, bindings: null }
    }
    const index = e.variants.findIndex((v) => v.name === pattern.type)
    // An enum whose name is declared twice is the first declaration: a
    // variant of the one left out has that error.
    if (index < 0 && e.name !== undefined && this.contested.has(e.name) && this.leftOutVariants.has(pattern.type)) return { index: null, bindings: null, unknown: true }
    if (index < 0) {
      error(`${typeToString(valueType)} has no variant '${pattern.type}': its variants are ${spoken(e.variants.map((v) => v.name))}`)
      return { index: null, bindings: null, unknown: true }
    }
    this.patternVariants.set(pattern, index)
    this.patternEnums.set(pattern.span.start, stripMax(valueType))
    this.recordVariantUse(e, index, pattern.span.start)
    const variant = e.variants[index]
    if (pattern.kind === 'variant') return { index, bindings: [] }
    if (variant.fields === null) {
      error(`${variant.name} is a unit variant: its pattern is ${variant.name}, without parentheses`)
      return { index, bindings: null }
    }
    const fields = variant.fields
    const parts = pattern.elements
    // A part is a name or _, nothing else.
    const inner = (part: AST.MatchPatternElement) => (part.kind === 'namedShort' ? null : part.pattern)
    if (parts.some((part) => {
      const p = inner(part)
      return p !== null && p.kind !== 'binding' && p.kind !== 'wildcard'
    })) {
      error('a part of a variant pattern is a name or _: compare the value in the arm')
      return { index, bindings: null }
    }
    const byName = parts.filter((part) => part.kind !== 'positional').length
    if (byName > 0 && byName < parts.length) {
      error('a variant pattern takes its parts all by position or all by name')
      return { index, bindings: null }
    }
    const bindings: Binding[] = []
    if (byName === 0) {
      if (parts.length !== fields.length) {
        error(`${variant.name} has ${fields.length} field${fields.length === 1 ? '' : 's'}, but the pattern has ${parts.length}: give each a name or _`)
        return { index, bindings: null }
      }
      parts.forEach((part, j) => {
        const p = inner(part)
        if (p?.kind === 'binding') bindings.push({ name: p.name, type: fields[j].type, at: p.span.start })
      })
      return { index, bindings }
    }
    const taken = new Set<number>()
    for (const part of parts) {
      if (part.kind === 'positional') continue
      const j = fields.findIndex((f) => f.name === part.field)
      if (j < 0) {
        const names = fields.map((f) => f.name)
        const hint = names.every((n) => n === null) ? ', whose fields have no names: give the parts by position'
          : names.length === 1 ? `, whose only field is ${names[0]}`
          : `, whose fields are ${spoken(names.map((n) => n ?? '_'))}`
        error(`field '${part.field}' not found in ${variant.name}${hint}`)
        return { index, bindings: null }
      }
      if (taken.has(j)) {
        error(`${variant.name}: field '${part.field}' is given twice`)
        return { index, bindings: null }
      }
      taken.add(j)
      this.usedField(fields[j], part.span.start)
      const p = inner(part)
      if (part.kind === 'namedShort') bindings.push({ name: part.field, type: fields[j].type, at: part.span.start })
      else if (p?.kind === 'binding') bindings.push({ name: p.name, type: fields[j].type, at: p.span.start })
    }
    return { index, bindings }
  }

  // A use of a variant in a pattern: of the module's variant where the
  // subject's enum is the module's own (rename and references find it).
  private recordVariantUse(e: EnumRT, index: number, at: number): void {
    const name = e.variants[index].name
    const sym = this.moduleScope.symbols.get(name)
    // The module's enum, or one alike (a module restates an enum it takes
    // from another, which is the same type: identity is structural)
    if (sym?.kind === 'variant' && sym.index === index && typeEquals(unwrap(sym.type), e)) this.recordReference(name, at)
  }

  // Runs `check` with an arm's bindings in a scope of its own, which its
  // body alone sees. A `let` in the body is declared around it, as a let in
  // the body of a `for` is (letScope). An arm whose patterns are numbers
  // narrows a variable it matches to below the largest of them (#196).
  private inArm<T>(expr: AST.MatchExpr, arm: AST.MatchArm, bindings: Binding[], check: () => T): T {
    let subject = expr.subject
    while (subject.kind === 'GroupExpr') subject = subject.expr
    const numbers = arm.patterns.map((p) => (p.kind === 'literal' && p.value.kind === 'int' ? p.value.value : -1n))
    if (subject.kind === 'IdentExpr' && numbers.length > 0 && numbers.every((n) => n >= 0n)) {
      // Numbers bind nothing
      const most = numbers.reduce((a, b) => (b > a ? b : a))
      return this.withNarrowing(new Map([[subject.name, most + 1n]]), [arm], arm.span.start, check)
    }
    if (bindings.length === 0) return check()
    const prevScope = this.currentScope
    const scope: Scope = { parent: prevScope, symbols: new Map(), bindings: true }
    for (const b of bindings) this.bindName(scope, b.name, b.type, arm.span.start, 'match', arm, b.at)
    this.currentScope = scope
    try {
      return check()
    } finally {
      this.currentScope = prevScope
    }
  }

  inferMatch(expr: AST.MatchExpr): ResolvedType {
    const valueUsed = !this.statementExprs.has(expr)
    const bindings = this.checkMatchSubject(expr)
    const branches: Branch[] = expr.arms.map((arm, i) => this.inArm(expr, arm, bindings[i], () => ({ body: arm.body, type: this.inferBody(arm.body, valueUsed) })))
    return this.unifyBranches(branches, valueUsed)
  }

  inferSizeof(expr: AST.SizeofExpr): ResolvedType {
    const resolvedType = this.resolveType(expr.type)
    // Codegen takes the operand from here: resolving the AST again, it would
    // not know what a type parameter was bound to.
    this.types.set(typeKey(expr.span.start, 'SizeofType'), resolvedType)
    const size = byteSize(resolvedType)
    const fn = funcIn(resolvedType)
    if (hostIn(resolvedType)) {
      this.neverInMemory(resolvedType, expr.span.start, 'take the size of')
    } else if (fn) {
      const why = fn === unwrap(resolvedType) ? 'a function' : `it holds a ${typeToString(fn)}, and a function`
      this.error(expr.span.start, `cannot take sizeof of ${typeToString(resolvedType)}: ${why} has no run-time value yet`)
    } else if (size === null) {
      this.error(expr.span.start, `sizeof: cannot compute size of dynamically sized type`)
    }
    // sizeof always returns u32 (natural size type for WebAssembly)
    return primitive('u32')
  }

  // === Generics ===
  //
  // A function with a comptime parameter is a generic. Nothing of it is
  // resolved where it is declared. A call finds its comptime arguments, and
  // each distinct set of them gets an instance: a copy of the declaration with
  // the parameters replaced by their arguments, collected and checked as an
  // ordinary function of the module that declares the generic. The call is
  // recorded as a plain call of that instance.

  private collectGeneric(decl: AST.FuncDecl): void {
    const valid = this.checkGenericDecl(decl)
    if (!decl.ident) return
    if (this.moduleScope.symbols.has(decl.ident)) {
      this.error(decl.span.start, `'${decl.ident}' is already declared: a generic function's name is unique in its module`)
      return
    }
    this.moduleScope.symbols.set(decl.ident, { kind: 'generic', decl, owner: this, instances: new Map(), valid })
    this.recordDefinition(decl.ident, decl.span.start)
    this.replacesBuiltin(decl.ident, decl.span.start)
  }

  // Whether a type as written is a function type: one written out, or a name
  // for one, a `type` or an applied generic type. A name is the type it names
  // here as anywhere, and this is asked while types are still unresolved.
  private namesFuncType(type: AST.Type, seen = new Set<string>()): boolean {
    if (type.kind === 'FuncType') return true
    if (type.kind !== 'TypeRef' && type.kind !== 'TypeApply') return false
    if (seen.has(type.name)) return false
    seen.add(type.name)
    const sym = this.moduleScope.symbols.get(type.name)
    const body = type.kind === 'TypeRef' ? this.typeBodies.get(type.name) : sym?.kind === 'typefunc' ? sym.decl.body : undefined
    return body !== undefined && this.namesFuncType(body, seen)
  }

  // Whether a type as written is an integer type, written out or named by a
  // `type`: what a comptime value parameter is declared with. Asked, as
  // namesFuncType is, while types are still unresolved.
  private namesIntegerType(type: AST.Type, seen = new Set<string>()): boolean {
    if (type.kind === 'PrimitiveType') return INTEGER_NAMES.has(type.name)
    if (type.kind === 'CompositeType' && ungroupedType(type) !== type) return this.namesIntegerType(ungroupedType(type), seen)
    if (type.kind !== 'TypeRef' || seen.has(type.name)) return false
    seen.add(type.name)
    const body = this.typeBodies.get(type.name)
    return body !== undefined && this.namesIntegerType(body, seen)
  }

  // Sorts the comptime parameters that are not types into functions and
  // numbers, and says what is wrong with one that is neither. A value
  // parameter is marked (VALUE_PARAMS) for every rule that counts or infers
  // comptime arguments. Null when the parameter is fine.
  private comptimeParamProblem(p: AST.Field, others: readonly AST.Field[]): string | null {
    const name = p.ident as string
    if (this.namesFuncType(p.type)) {
      if (/^[A-Z]/.test(name)) return `a comptime function parameter's name starts with a lower-case letter: write 'comptime ${lowerFirst(name)}: ${typeText(p.type)}'`
      return null
    }
    if (!this.namesIntegerType(p.type)) {
      return `comptime parameter '${name}' is ${typeText(p.type)}: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)`
    }
    VALUE_PARAMS.add(p)
    if (/^[A-Z]/.test(name)) return `a value parameter's name starts with a lower-case letter: write 'comptime ${lowerFirst(name)}: ${typeText(p.type)}'`
    if (others.some((other) => other !== p && other.ident === name)) return `parameter '${name}' is declared twice`
    // The parser puts a def's value in for its name, so the body would never
    // read the parameter.
    if (this.defNames.has(name)) return `comptime parameter '${name}' has the name of a def declared in this module`
    return null
  }

  // What a generic is checked for where it is declared. The rest of it waits
  // for an instance, where its types are known.
  private checkGenericDecl(decl: AST.FuncDecl): boolean {
    let valid = true
    const reject = (offset: number, message: string) => {
      valid = false
      this.error(offset, message)
    }
    if (!decl.ident) reject(decl.span.start, `a generic function needs a name`)
    for (const { at, message } of this.signatureNameErrors(decl)) reject(at, message)
    const params = genericParams(decl)
    const unnamed = params.find((p) => !p.ident)
    if (unnamed) reject(unnamed.span.start, `a generic function's parameters need names`)
    const typeParams = new Set<string>()
    for (const p of params) {
      if (!p.ident) continue
      const at = p.span.start
      if (p.type.kind !== 'TypeType') {
        // A comptime parameter of a function type is given a function, and
        // one of an integer type a number.
        if (!p.comptime) continue
        const problem = this.comptimeParamProblem(p, params)
        const results = decl.signature.output.kind === 'CompositeType' ? decl.signature.output.fields : []
        if (problem) {
          reject(at, problem)
        } else if (isValueParam(p)) {
          // In the instance the name is the number, which a result of the
          // name would have to be too.
          const result = results.find((r) => r.ident === p.ident)
          if (result) reject(result.span.start, `result '${p.ident}' has the name of the comptime value parameter '${p.ident}'`)
        } else if (params.some((other) => other !== p && other.ident === p.ident)) {
          // In the instance it is a function of that name, which the other
          // parameter of the name would hide, or be hidden by.
          reject(at, `parameter '${p.ident}' is declared twice`)
        } else if (BUILTIN_NAMES.has(p.ident) && decl.ident) {
          // And so it is what a call of the name means in the body, in
          // place of the builtin: said once, here, as for a declared one.
          this.warn(at, `'${p.ident}' replaces the builtin ${p.ident} in the body of '${decl.ident}'`)
        }
      } else if (!p.comptime) {
        reject(at, `a parameter of type 'type' must be comptime: write 'comptime T: type'`)
      } else if (!/^[A-Z]/.test(p.ident)) {
        reject(at, `a type parameter's name starts with an upper-case letter: write 'comptime T: type'`)
      } else if (typeParams.has(p.ident)) {
        reject(at, `type parameter '${p.ident}' is declared twice`)
      } else if (this.isTypeName(p.ident)) {
        reject(at, `type parameter '${p.ident}' has the name of a type declared in this module`)
      } else if (this.variantNames.has(p.ident)) {
        reject(at, `type parameter '${p.ident}' has the name of a variant declared in this module`)
      } else {
        typeParams.add(p.ident)
      }
    }
    // A length or a bound in the signature that names nothing at all is the
    // one error: no call could find or give a number for it.
    const known = (name: string) => params.some((p) => p.ident === name) || this.defNames.has(name) || this.valueNames.has(name) || this.lookup(name) !== undefined
    const prevNames = this.signatureNames
    this.signatureNames = new Map(params.flatMap((p) => (p.ident ? [[p.ident, isValueParam(p) ? 'value' : 'param'] as const] : [])))
    for (const length of signatureLengths(decl.signature)) {
      const unknown = unknownNames(length).find((n) => !known(n.name))
      if (unknown) reject(unknown.span.start, this.unknownIdentifier(unknown.name, true))
    }
    this.signatureNames = prevNames
    // What the declaration says of generic types is checked here, by name
    // alone. An instance would say it once for each set of arguments, and an
    // inferred call that cannot find T through `v: *Vec(T, T)` would say
    // that it cannot, which is not the mistake.
    // A name a type parameter was refused for is still that parameter's here.
    const own = new Set(params.flatMap((p) => (p.type.kind === 'TypeType' && p.ident ? [p.ident] : [])))
    for (const used of typeUses([decl.signature, decl.body])) {
      if (own.has(used.name)) {
        if (used.kind === 'TypeApply') reject(used.span.start, `a type parameter cannot be applied`)
        continue
      }
      const problem = this.typeFuncProblem(used)
      if (problem) reject(used.span.start, problem)
    }
    return valid
  }

  private isTypeName(name: string): boolean {
    const kind = this.typeFuncNamed(name)?.kind
    return kind === 'type' || kind === 'typefunc' || this.pendingTypeNames.has(name)
  }

  // === Generic types ===
  //
  // `func Vec(comptime T: type) -> type => (...)` is a function from types to
  // a type. Applying it, Vec(u32), resolves its body with the parameters
  // replaced by the arguments. Nothing new comes of that: the result is the
  // body's type under the name it was applied by, as a `type` alias is the
  // type it names. That is all "structural" takes.

  private collectTypeFunc(decl: AST.TypeFuncDecl): void {
    // A type parameter is in no applied type: the body is resolved with the
    // argument in the place of every use. Where it is declared and used is
    // read off the declaration, as for a generic function's, for the editor
    // to find.
    const used = typeUses(decl.body)
    // A value parameter is used by name in the lengths, bounds and value
    // arguments of the body.
    const named = signatureLengths(decl.body).flatMap((e) => unknownNames(e))
    for (const param of decl.params) {
      if (!param.comptime || !param.identSpan) continue
      const declared = param.identSpan.start
      const uses = isTypeParam(param)
        ? used.filter((t) => t.name === param.ident).map((t) => t.span.start)
        : named.filter((n) => n.name === param.ident).map((n) => n.span.start)
      this.references.set(declared, uses)
      for (const use of uses) this.symbolRefs.set(use, declared)
    }
    if (this.declaredSecond.has(decl) || this.moduleScope.symbols.has(decl.ident)) return
    const sym: Symbol & { kind: 'typefunc' } = { kind: 'typefunc', decl, owner: this, cache: new Map(), valid: true }
    this.moduleScope.symbols.set(decl.ident, sym)
    this.typeFuncs.push(sym)
    this.recordDefinition(decl.ident, decl.span.start)
  }

  // What a generic type is checked for where it is declared, once every type
  // name of the module is known: its parameters, and that applying it ends.
  private checkTypeFuncs(): void {
    for (const sym of this.typeFuncs) {
      const { decl } = sym
      const reject = (offset: number, message: string) => {
        this.invalid(sym)
        this.error(offset, message)
      }
      // A parameter is a type or a number: comptime T: type, comptime n: u32.
      const kindOf = (p: AST.Field) =>
        isTypeParam(p) ? (/^[A-Z]/.test(p.ident ?? '') ? 'type' : null)
        : p.comptime && p.ident && this.namesIntegerType(p.type) ? 'value'
        : null
      if (decl.params.length === 0 || decl.params.some((p) => kindOf(p) === null)) {
        reject(decl.span.start, `generic type '${decl.ident}' takes comptime type and integer parameters only, as (comptime n: u32, comptime T: type)`)
        continue
      }
      const names = new Set<string>()
      for (const p of decl.params) {
        const name = p.ident as string
        if (kindOf(p) === 'value') {
          const problem = this.comptimeParamProblem(p, decl.params)
          if (problem) reject(p.span.start, problem)
        } else if (names.has(name)) reject(p.span.start, `type parameter '${name}' is declared twice`)
        else if (this.isTypeName(name)) reject(p.span.start, `type parameter '${name}' has the name of a type declared in this module`)
        else if (this.variantNames.has(name)) reject(p.span.start, `type parameter '${name}' has the name of a variant declared in this module`)
        names.add(name)
      }
      const applied = typeApplications(decl.body).find((t) => names.has(t.name))
      if (applied) reject(applied.span.start, `a type parameter cannot be applied`)
    }
    // A generic type may refer to itself, directly or through another, as
    // any type may: List(T) holding a ?*List(T) is List(T) again, which is
    // the type being resolved. A type function has no conditions, though, so
    // one that applies itself to a type its parameters are part of, List(*T),
    // would make a new type at every level and never come to an end.
    for (const sym of this.typeFuncs) {
      if (!sym.valid) continue
      const reaches = (from: Symbol & { kind: 'typefunc' }, seen: Set<Symbol>): (Symbol & { kind: 'typefunc' })[] | null => {
        for (const applied of typeApplications(from.decl.body)) {
          const next = this.moduleScope.symbols.get(applied.name)
          if (next?.kind !== 'typefunc' || seen.has(next)) continue
          if (next === sym) return [from]
          seen.add(next)
          const rest = reaches(next, seen)
          if (rest) return [from, ...rest]
        }
        return null
      }
      const round = reaches(sym, new Set())
      if (!round) continue
      // An argument that is a parameter, or has none in it, is one of finitely
      // many types: the round comes back to an application already made.
      const grows = (member: Symbol & { kind: 'typefunc' }) => {
        const params = member.decl.params.map((p) => p.ident as string)
        return typeApplications(member.decl.body).find((applied) => {
          const next = this.moduleScope.symbols.get(applied.name)
          if (next !== sym && !(next?.kind === 'typefunc' && round.includes(next))) return false
          return applied.args.some((arg) => arg.kind !== 'TypeRef' && typeUses(arg).some((t) => t.kind === 'TypeRef' && params.includes(t.name)))
        })
      }
      const growing = round.map((member) => grows(member)).find((applied) => applied)
      if (!growing) continue
      this.error(growing.span.start, `generic type '${sym.decl.ident}' refers to itself with a type argument that grows, ${typeText(growing)}: applying it would never end`)
      // One error for the whole round: the others on it are part of the same mistake.
      for (const member of round) this.invalid(member)
    }
  }

  // What is wrong with the way a type names a generic type, if anything: a
  // generic type without its arguments, or an application of what is no
  // generic type, or with the wrong number of arguments. Null also for a
  // generic type whose declaration has the error.
  private typeFuncProblem(used: AST.TypeRef | AST.TypeApply): string | null {
    const { name } = used
    // A refused one a body declares is known where it is seen (checkNestedDecl)
    const sym = this.typeFuncNamed(name)
    if (used.kind === 'TypeRef') {
      const bare = sym?.kind === 'typefunc' && sym.valid && !this.contested.has(name)
      return bare ? `'${name}' is a generic type: write ${typeFuncForm(sym.decl)}` : null
    }
    if (sym?.kind !== 'typefunc') {
      // A name declared twice is the first declaration's, which has the error:
      // whether it was meant as a generic type is not known.
      if (this.contested.has(name)) return null
      if (sym?.kind === 'type' || this.pendingTypeNames.has(name)) return `'${name}' is not a generic type`
      const similar = this.findSimilar(name, 'type')
      return `unknown generic type '${name}'${similar ? ` — did you mean '${similar}'?` : ''}`
    }
    const params = sym.decl.params.length
    if (!sym.valid || used.args.length === params) return null
    const kind = sym.decl.params.every(isTypeParam) ? 'type argument' : 'argument'
    return `${name} expects ${params} ${kind}${params === 1 ? '' : 's'}, got ${used.args.length}`
  }

  // The arguments of a generic type as written, each resolved for its
  // parameter: a type, or for a value parameter its number in the
  // parameter's type. Null, with the error reported, where one is neither.
  private typeFuncArgs(type: AST.TypeApply, params: readonly AST.Field[], owner: CheckContext): (ResolvedType | bigint)[] | null {
    const args: (ResolvedType | bigint)[] = []
    let ok = true
    type.args.forEach((arg, i) => {
      const param = params[i]
      const place = `argument ${i + 1} of '${type.name}'`
      if (param && !isTypeParam(param)) {
        const value = this.typeFuncValue(arg, param, owner, place)
        if (value === null) ok = false
        else args.push(value)
        return
      }
      if (arg.kind === 'ValueArg') {
        // A name of a value or a number, where a type is wanted
        this.error(arg.span.start, param ? `${place} must be a type: ${param.ident} is a type parameter` : `${place} must be a type`)
        ok = false
        return
      }
      args.push(this.resolveType(arg))
    })
    return ok ? args : null
  }

  // The number given to a value parameter of a generic type: a compile-time
  // constant that the parameter's type holds, as it is held there (~0 for a
  // u8 is 255).
  private typeFuncValue(arg: AST.Type | AST.ValueArg, param: AST.Field, owner: CheckContext, place: string): bigint | null {
    const fail = (message: string): null => {
      this.error(arg.span.start, message)
      return null
    }
    // The value of a refused def has its one error, at the def, and a
    // variant of an enum left out the clash.
    if (this.refusedDefUse(arg.kind === 'ValueArg' ? ungrouped(arg.value) : arg)) return null
    if (arg.kind === 'ValueArg' ? this.namesLeftOut(arg.value) && this.constantBesidesLeftOut(arg.value) : this.namesLeftOut(arg)) return null
    if (arg.kind !== 'ValueArg') {
      // A capitalised name that names nothing is unknown, as in any code
      if (arg.kind === 'TypeRef' && !this.lookup(arg.name) && !this.pendingTypeNames.has(arg.name) && !PRIMITIVE_NAMES.has(arg.name)) return fail(this.unknownIdentifier(arg.name, true))
      return fail(`${place} must be a compile-time constant: ${param.ident} is a comptime value parameter`)
    }
    // As in a length: a def declared further down is a number here too
    this.collectDefsIn(arg.value)
    this.inferFloatAnnotations(arg.value)
    this.inferConstantCasts(arg.value)
    const value = this.evalComptimeExpr(arg.value) ?? this.saturatedAt(arg.value, () => owner.resolveType(param.type))
    if (value === null) {
      const unknown = unknownNames(arg.value).find((name) => !this.lookup(name.name) && !this.isLeftOut(name.name) && !this.signatureNames?.has(name.name))
      if (unknown) return fail(this.unknownIdentifier(unknown.name, true))
      const given = arg.value
      if (this.besidesLeftOut(given, () => this.dividesByZero(given))) return fail(`${place} divides by zero`)
      // A refused value (a refused operator) has its one error. (A name of
      // the signature's, a parameter, is no value here.)
      if (unknownNames(given).every((name) => this.lookup(name.name) || this.isLeftOut(name.name))) {
        this.besidesLeftOut(given, () => this.inferExpr(given))
        if (this.refusedValue(given)) return null
      }
      return fail(`${place} must be a compile-time constant: ${param.ident} is a comptime value parameter`)
    }
    const wanted = owner.resolveType(param.type)
    if (value.kind !== 'int') return fail(`${place}: cannot assign ${value.kind === 'float' ? `float(${value.value})` : value.kind === 'bool' ? 'bool' : 'a value'} to ${typeToString(wanted)}`)
    // Checked as the argument of a generic function's value parameter is: a
    // typed constant by its type (4:u32 and sizeof(u64) are no u8), an
    // untyped one by its value, and given as its type holds it.
    const before = this.errorsReported
    this.checkExpr(arg.value, wanted, place)
    if (this.errorsReported > before) return null
    const typed = this.evalComptimeExpr(arg.value, true) ?? value
    const held = constantIn(typed, wanted)
    return held.kind === 'int' ? held.value : value.value
  }

  // Vec(u32): the generic type's body with its parameters replaced by these
  // arguments, resolved in the module that declares it.
  private applyTypeFunc(type: AST.TypeApply): ResolvedType {
    const { name } = type
    const at = type.span.start
    this.recordReference(name, at, this.typeFuncNamed(name) !== this.moduleScope.symbols.get(name))
    // Inside the body of an application that is cut short (below)
    if (this.applyDepth > 0 && (this.applyTooDeep || this.applyTooLarge || this.applyFailed)) return RECOVERY
    const before = this.errorsReported
    const problem = this.typeFuncProblem(type)
    const sym = this.typeFuncNamed(name)
    if (sym?.kind === 'typefunc' && sym.valid && !sym.named) sym.owner.checkNamesOf(sym)
    const typefunc = sym?.kind === 'typefunc' && sym.valid ? sym : null
    // With the wrong number of arguments, which parameter each was meant
    // for is not known: each is only resolved as what it is.
    const args = typefunc && !problem
      ? this.typeFuncArgs(type, typefunc.decl.params, typefunc.owner)
      : type.args.map((a) => (a.kind === 'ValueArg' ? 0n : this.resolveType(a)))
    if (problem) this.error(at, problem)
    // Where the generic type's declaration has the error, that is all.
    if (problem || !typefunc || !args) return this.applicationFailed(typefunc?.owner)
    const params = typefunc.decl.params
    if (this.errorsReported > before) return this.applicationFailed(typefunc.owner)
    const vague = args.findIndex((a) => typeof a !== 'bigint' && !hasOwnType(a))
    if (vague >= 0) {
      this.error(type.args[vague].span.start, `type argument ${params[vague].ident} of '${name}' must be a concrete type`)
      return RECOVERY
    }

    const owner = typefunc.owner
    const argText = (a: ResolvedType | bigint) => (typeof a === 'bigint' ? String(a) : typeToString(a))
    const shown = `${name}(${args.map(argText).join(', ')})`
    // While declarations are still being collected a type can hold a
    // reference to one declared further down. What is resolved then is not
    // kept: the same application resolves to the finished type later.
    const settled = owner.pendingTypeNames.size === 0 && this.pendingTypeNames.size === 0
    // By what the arguments are and by how they were written: Vec(Meters) and
    // Vec(u32) are one type, and each reads as it was written.
    const key = `${args.map((a) => (typeof a === 'bigint' ? String(a) : canonicalKey(a))).join('|')} ${shown}`
    const cached = settled ? typefunc.cache.get(key) : undefined
    if (cached) return cached
    // The same application again, inside its own body: the type it makes,
    // which is what it is once the body is resolved.
    const applying = typefunc.applying?.get(key)
    if (applying) {
      const ref = forwardRef(shown)
      applying.push(ref)
      return ref
    }
    if (owner.applyDepth === 0) {
      owner.applyTooDeep = false
      owner.applyTooLarge = false
      owner.applyFailed = false
      owner.applyMade.clear()
    }
    // Once one application has gone too deep, made the type too large or had
    // an error, the whole type is cut short and nothing else of it is
    // applied: a body that applies itself twice, T(n + 1) and T(n + 2), would
    // otherwise go too deep once for every path down the tree it makes, and
    // T(n * 2) and T(n * 2 + 1) would refuse 2^32 arguments.
    if (owner.applyTooDeep || owner.applyTooLarge || owner.applyFailed || this.applyFailed) return RECOVERY
    if (owner.applyDepth >= MAX_APPLY_DEPTH) {
      owner.applyTooDeep = true
      return RECOVERY
    }
    const made = owner.applyMade.get(`${name} ${key}`)
    if (made) return made
    owner.applyMade.set(`${name} ${key}`, null)
    if (owner.applyMade.size > MAX_TYPE_PARTS) {
      owner.applyTooLarge = true
      return RECOVERY
    }
    const bound = new Map(params.map((p, i): [string, ResolvedType] => {
      const a = args[i]
      return [p.ident as string, typeof a === 'bigint' ? comptimeInt(a) : a]
    }))
    const body = cloneAst(typefunc.decl.body, 0, boundSubst(bound)) as AST.Type
    owner.applyDepth++
    owner.applyStack.push({ shown, from: this.usesOf(at) })
    const refs: ForwardRefRT[] = []
    typefunc.applying ??= new Map()
    typefunc.applying.set(key, refs)
    const beforeBody = owner.errorsReported
    const outerError = owner.applyError
    owner.applyError = null
    const resolved = named(shown, owner.resolveType(body))
    // (Set by error() while the body was resolved, which the compiler cannot see)
    const bodyError = owner.applyError as CheckContext['applyError']
    owner.applyError = outerError ?? bodyError
    typefunc.applying.delete(key)
    owner.applyStack.pop()
    owner.applyDepth--
    const failed = owner.errorsReported > beforeBody || owner.applyFailed
    if (owner.applyDepth === 0) owner.applyFailed = false
    // Holding itself, not through a pointer or a slice, it has no size. That
    // is so whatever its arguments are: one error, where it is declared.
    if (refs.length > 0 && containsByValue(resolved.type, refs)) {
      for (const ref of refs) ref.target = RECOVERY
      if (typefunc.valid) owner.declarationError(typefunc.decl.span.start, `generic type '${name}' contains itself: a type can only refer to itself through a pointer or a slice`)
      this.invalid(typefunc)
      return RECOVERY
    }
    for (const ref of refs) ref.target = resolved
    // Nothing of a type that was cut short is a type. The error is one, at
    // the application that was written: the declarations it went through are
    // each as they should be.
    if (owner.applyTooDeep) {
      if (owner.applyDepth === 0) {
        owner.applyTooDeep = false
        this.error(at, `generic types are nested more than ${MAX_APPLY_DEPTH} deep in '${shown}'`)
      }
      return RECOVERY
    }
    // Applied to a type, a generic type can double it (D(T) = (a: T, b: T)),
    // and each application is a key made of its arguments written out.
    if (owner.applyTooLarge || typeParts(resolved) > MAX_TYPE_PARTS) {
      owner.applyTooLarge = owner.applyDepth > 0
      if (owner.applyDepth === 0) this.error(at, tooLarge(shown))
      return RECOVERY
    }
    // A body with an error makes no type: what is made of it says nothing
    // more. The error was reported once, for the first use; another use of
    // the same application gets the same nothing.
    if (failed) {
      if (settled && !typefunc.cache.has(key)) marked(() => typefunc.cache.delete(key))
      if (settled) typefunc.cache.set(key, RECOVERY)
      // Another module that applied it is told too, at its use, as it is
      // of an instance it asked for (reportToRequesters)
      if (owner !== this && bodyError) {
        const file = owner.filePath && this.shownFile(owner.filePath)
        const where = owner.source && file ? ` (${file}:${lineAndColumn(owner.source, bodyError.offset)})` : ''
        this.error(at, `${shown} cannot be applied: ${inFile(bodyError.message, file)}${where}`)
      }
      return this.applicationFailed(owner)
    }
    if (settled && !typefunc.cache.has(key)) probeMade(() => typefunc.cache.delete(key))
    if (settled) typefunc.cache.set(key, resolved)
    owner.applyMade.set(`${name} ${key}`, resolved)
    // For the editor, each way it was applied, once: also an application
    // only a signature makes while declarations are collected, as it was
    // resolved then, until it is resolved again once they are. A number is
    // held as its int(N) type.
    const listed = owner.applications.get(typefunc.decl)
    const applied = listed ?? []
    const known = applied.findIndex((a) => a.shown === shown)
    const held = args.map((a) => (typeof a === 'bigint' ? comptimeInt(a) : a))
    if (known < 0) {
      const length = applied.length
      probeMade(() => {
        applied.length = length
      })
      applied.push({ shown, args: held, type: resolved })
    } else if (settled) {
      const was = applied[known]
      probeMade(() => {
        applied[known] = was
      })
      applied[known] = { shown, args: held, type: resolved }
    }
    if (!listed) probeMade(() => owner.applications.delete(typefunc.decl))
    owner.applications.set(typefunc.decl, applied)
    return resolved
  }

  // A name in the body of a generic type that names nothing is a mistake of
  // the declaration, said once, where it is, when the type is first applied:
  // each application would say it for its own arguments, and one nobody
  // applies is only parsed. Every type name a body can use is known by then.
  checkNamesOf(sym: Symbol & { kind: 'typefunc' }): void {
    if (!sym.named) marked(() => delete sym.named)
    sym.named = true
    const { decl } = sym
    const params = new Map(decl.params.map((p) => [p.ident as string, isTypeParam(p) ? 'param' : 'value'] as const))
    const reject = (offset: number, message: string) => {
      this.invalid(sym)
      this.declarationError(offset, message)
    }
    for (const used of typeUses(decl.body)) {
      if (used.kind !== 'TypeRef' || params.has(used.name) || this.pendingTypeNames.has(used.name)) continue
      const known = this.moduleScope.symbols.get(used.name)
      if (known?.kind === 'type' || known?.kind === 'typefunc') continue
      const similar = this.findSimilar(used.name, 'type')
      reject(used.span.start, `unknown type '${used.name}'${similar ? ` — did you mean '${similar}'?` : ''}`)
    }
    const prevNames = this.signatureNames
    this.signatureNames = params
    try {
      for (const length of signatureLengths(decl.body)) {
        const unknown = unknownNames(length).find((n) => !params.has(n.name) && !this.defNames.has(n.name) && !this.valueNames.has(n.name) && !this.lookup(n.name))
        if (unknown) reject(unknown.span.start, this.unknownIdentifier(unknown.name, true))
      }
    } finally {
      this.signatureNames = prevNames
    }
  }

  // An application that had an error: RECOVERY, and where it is inside the
  // body of another, that one is cut short (see applyFailed).
  private applicationFailed(owner: CheckContext | undefined): ResolvedType {
    if (this.applyDepth > 0) this.applyFailed = true
    if (owner && owner.applyDepth > 0) owner.applyFailed = true
    return RECOVERY
  }

  // The uses an application at `at` of this module's text is required from:
  // that one, and where it is in the body of another application or in an
  // instance, what that one was required from in turn.
  private usesOf(at: number): { offset: number; in: CheckContext }[] {
    const uses = [{ offset: at % INSTANCE_STRIDE, in: this as CheckContext }]
    const outer = this.applyStack.at(-1)
    if (outer) return [...uses, ...outer.from].slice(0, MAX_NOTES)
    let inst = at >= INSTANCE_STRIDE ? this.instances[Math.floor(at / INSTANCE_STRIDE) - 1] : undefined
    while (inst && uses.length < MAX_NOTES) {
      const { requestedAt, requestedIn } = inst
      uses.push({ offset: requestedAt % INSTANCE_STRIDE, in: requestedIn })
      inst = requestedIn.instances[Math.floor(requestedAt / INSTANCE_STRIDE) - 1]
    }
    return uses
  }

  // An error of a declaration, said once whatever application found it
  private declarationError(offset: number, message: string): void {
    const stack = this.applyStack
    this.applyStack = []
    try {
      this.error(offset, message)
    } finally {
      this.applyStack = stack
    }
  }

  // The body of a generic type as one application of it reads: the parameters
  // replaced by the types written for them, unresolved. This is how a
  // parameter `v: *Vec(T)` is laid over an argument to find T.
  private expandTypeApply(applied: AST.TypeApply): AST.Type | null {
    const scope = expandedIn.get(applied) ?? this
    const sym = scope.moduleScope.symbols.get(applied.name)
    if (sym?.kind !== 'typefunc' || !sym.valid || applied.args.length !== sym.decl.params.length) return null
    const args = new Map(sym.decl.params.map((p, i) => {
      const arg = applied.args[i]
      return [p.ident as string, arg.kind === 'ValueArg' ? arg.value : arg]
    }))
    const put = new Set<object>()
    const body = cloneAst(sym.decl.body, 0, (param) => args.get(param), put) as AST.Type
    if (sym.owner !== this) for (const inner of applicationsOutside(body, put)) expandedIn.set(inner, sym.owner)
    return body
  }

  // A call of a generic function: find the comptime arguments, get the
  // instance, check the remaining arguments against its signature and record
  // the plain call it compiles to.
  inferGenericCall(expr: AST.CallExpr, sym: Symbol & { kind: 'generic' }, name: string): ResolvedType {
    // However the call fails, the values among its arguments are still
    // inferred, so that their own errors appear. Until the form of the call is
    // known, those are the arguments that cannot be read as types.
    let values = expr.args.flatMap((a) => (a.value && !this.typeApplied(a.value) ? [a.value] : []))
    const fail = (offset?: number, message?: string): ResolvedType => {
      if (offset !== undefined && message) this.error(offset, message)
      for (const value of values) {
        // A function's name may have been for a comptime function parameter
        if (value.kind === 'IdentExpr' && this.lookup(value.name)?.kind === 'func') this.worded.add(value)
        this.inferExpr(value)
      }
      return RECOVERY
    }
    this.recordReference(name, expr.callee.span.start)
    if (!sym.valid) return fail()

    // Which form the call is depends only on how many arguments it has: all
    // the type and value parameters are written, or all are left out.
    const params = genericParams(sym.decl)
    const typeParams = params.filter(isTypeParam).map((p) => p.ident as string)
    const valueParams = params.filter(isValueParam).map((p) => p.ident as string)
    const inferable = params.filter(isInferable).map((p) => p.ident as string)
    if (expr.args.some((a) => a.name !== null || a.value === null)) {
      return fail(expr.span.start, `'${name}' takes positional arguments`)
    }
    const explicit = expr.args.length === params.length
    // A comptime function parameter is always written, in either form.
    const runtimeCount = params.length - inferable.length
    if (!explicit && expr.args.length !== runtimeCount) {
      // A generic with comptime function parameters only has the one form.
      const receiver = this.receivers.has(expr) && runtimeCount > 0 ? 1 : 0
      const between = inferable.length === 0 ? ', ' : `, or ${params.length - receiver} with ${comptimeArgsText(typeParams.length, valueParams.length, 'its')} written; `
      return fail(expr.span.start, `'${name}' expects ${this.counted(expr, runtimeCount, expr.args.length, between)}`)
    }
    const pairs: { param: AST.Field; arg: AST.Expr; index: number }[] = []
    for (const param of params) {
      if (isInferable(param) && !explicit) continue
      pairs.push({ param, arg: expr.args[pairs.length].value as AST.Expr, index: pairs.length })
    }
    // An argument that stands for a comptime parameter is not a value,
    // whatever was written there: its error says so and nothing more is said
    // of it.
    values = pairs.flatMap((p) => (p.param.comptime ? [] : [p.arg]))

    const funcs = new Map<AST.Field, ComptimeValue & { kind: 'func' }>()
    for (const { param, arg, index } of pairs) {
      if (!param.comptime || isInferable(param)) continue
      const value = this.evalComptimeArg(name, param, arg, this.place(expr, index), sym.owner)
      if (value?.kind !== 'func') return fail()
      funcs.set(param, value)
    }

    // A number is held here as its int(N) type, beside the types.
    const bound = new Map<string, ResolvedType>()
    if (explicit) {
      for (const { param, arg, index } of pairs) {
        if (!isInferable(param)) continue
        const value = this.evalComptimeArg(name, param, arg, this.place(expr, index), sym.owner)
        if (value?.kind === 'type') bound.set(param.ident as string, value.type)
        else if (value?.kind === 'int') bound.set(param.ident as string, comptimeInt(value.value))
        else return fail()
      }
    } else {
      // What the call found the first time it was come to is what it finds now.
      let found = this.inferred.get(expr)
      if (found === undefined) {
        found = this.inferTypeArgs(expr, name, pairs, inferable, new Set(valueParams), funcs, sym.owner)
        if (found || !this.attempting) this.inferred.set(expr, found)
      }
      if (!found) return fail()
      for (const [param, type] of found) bound.set(param, type)
    }

    // A type that is not resolved yet would key the instance by its name,
    // not by the type. The types of a module are collected before anything
    // else is, so a call in a global's initializer or a def's value, which is
    // inferred while declarations are collected, finds them all.
    for (const p of typeParams) {
      const pending = unresolvedName(bound.get(p) as ResolvedType)
      if (pending) {
        return fail(expr.span.start, `type argument ${p} of '${name}' uses type '${pending}' before it is declared`)
      }
    }

    // A function given for a comptime parameter has to be of the type the
    // parameter declares, now that its type parameters are known.
    for (const { param, arg } of pairs) {
      const given = funcs.get(param)
      if (!given) continue
      const wanted = sym.owner.comptimeParamType(param, bound)
      if (!wanted) return fail()
      if (!sameSignature(wanted, given.type)) {
        const written = arg.kind === 'IdentExpr' ? arg.name : given.name
        return fail(
          arg.span.start,
          `'${written}' is ${signatureText(given.type)}, but '${name}' needs ${param.ident}: ${signatureText(wanted)}`,
        )
      }
    }

    const args: ComptimeValue[] = params
      .filter((p) => p.comptime)
      .map((p) => {
        const given = funcs.get(p)
        const held = bound.get(p.ident as string) as ResolvedType
        if (!given && held.kind === 'comptime_int') return { kind: 'int', value: held.value }
        if (!given) return { kind: 'type', type: held }
        // The instance calls it from the generic's module, by a name it has
        // there: the name of its own module's function, also where this
        // module imports it under another, so that every name of one
        // function makes one instance.
        return { ...given, name: sym.owner.externFunc(this, given.name) }
      })
    // A look at a generic's body makes no instance: what it calls is known
    // by the signature, for the arguments and the result to be checked
    const looking = this.currentInstance?.probe ? this.currentInstance : null
    if (looking) {
      const comptimeParams = genericParams(sym.decl).filter((p) => p.comptime)
      const sig = sym.owner.resolveSignature(bindTypes(sym.decl, comptimeParams, args, looking.index * INSTANCE_STRIDE, 'signature').signature)
      let given = 0
      for (const { param, arg, index } of pairs) {
        if (param.comptime) continue
        const wanted = sig.params[given++]
        if (wanted) this.checkExpr(arg, wanted.type, this.place(expr, index))
      }
      this.exprTypes.set(expr.callee, sig)
      if (sig.returns.length === 0) return VOID
      return sig.returns.length === 1 ? sig.returns[0].type : tuple(sig.returns)
    }
    const inst = this.instantiate(sym, args, expr.span.start)
    if (!inst) return fail()

    // Every other argument is an ordinary argument of the instance.
    const sig = sym.owner.signatureAs(inst, args)
    const runtimeArgs: AST.Arg[] = []
    for (const { param, arg, index } of pairs) {
      if (param.comptime) continue
      this.checkExpr(arg, sig.params[runtimeArgs.length].type, this.place(expr, index))
      runtimeArgs.push(expr.args[index])
    }

    // The arguments are the written call's own nodes, so the types and
    // conversions recorded for them are the ones the plain call is compiled with.
    const lowered: AST.CallExpr = {
      kind: 'CallExpr',
      callee: { kind: 'IdentExpr', name: this.calleeOf(inst, sym, name), span: expr.callee.span },
      args: runtimeArgs,
      span: expr.span,
    }
    this.calls.set(expr, lowered)
    // An instance given functions that capture takes their variables, and
    // gives back those they write (N30): the call passes and assigns them.
    if (inst.hidden.captures.length > 0) {
      this.nestedCalls.set(lowered, { callee: lowered.callee.kind === 'IdentExpr' ? lowered.callee.name : inst.name, ...inst.hidden, returns: sig.returns.map((r) => r.type) })
      const memo = new Map<ResolvedType, number>()
      const count = (types: readonly ResolvedType[]) => types.reduce((a, t) => Math.min(a + (t === RECOVERY ? 0 : typeRegisters(t, memo)), Number.MAX_SAFE_INTEGER), 0)
      const params = count(sig.params.map((p) => p.type))
      const results = count(sig.returns.map((r) => r.type))
      const taken = params + count(inst.hidden.captures.map((v) => v.type))
      const given = results + count(inst.hidden.writes.map((v) => v.type))
      if (params <= MAX_PARAM_REGISTERS && taken > MAX_PARAM_REGISTERS) {
        this.error(expr.span.start, `the parameters are ${taken} registers with the variables the functions given capture, more than the ${MAX_PARAM_REGISTERS} a wasm function takes — pass a large value by pointer, in ${inst.label}`)
      }
      if (results <= MAX_RESULT_REGISTERS && given > MAX_RESULT_REGISTERS) {
        this.error(expr.span.start, `the results are ${given} registers with the variables the functions given write, more than the ${MAX_RESULT_REGISTERS} a wasm function gives back — give a large value back through a pointer, in ${inst.label}`)
      }
    }
    // What the editor shows at the call: the signature of the instance, as
    // this call wrote its types
    this.exprTypes.set(expr.callee, sig)
    if (sig.returns.length === 0) return VOID
    return sig.returns.length === 1 ? sig.returns[0].type : tuple(sig.returns)
  }

  // The type parameters of an inferred call, found from its arguments; null,
  // with the error reported, when they cannot be. The first argument that can
  // decide a type parameter decides it, by its typed parts where some of it is
  // untyped. An untyped literal never does: it takes the type the parameter
  // turns out to have.
  private inferTypeArgs(
    expr: AST.CallExpr,
    name: string,
    pairs: { param: AST.Field; arg: AST.Expr; index: number }[],
    typeParams: string[],
    values: ReadonlySet<string>,
    funcs: ReadonlyMap<AST.Field, ComptimeValue & { kind: 'func' }>,
    owner: CheckContext,
  ): Map<string, ResolvedType> | null {
    const bound = new Map<string, ResolvedType>()
    const untyped: { param: AST.Field; arg: AST.Expr; type: ResolvedType }[] = []
    const typed: AST.Field[] = []
    const argTypes = new Map<AST.Field, ResolvedType>()
    // A generic type in a parameter's declared type is seen through: what
    // counts is what its body does with the type parameter.
    const expand = (applied: AST.TypeApply) => owner.expandTypeApply(applied)
    const mentions = (type: AST.Type, of: readonly string[]) => mentionsUnbound(type, of, bound, expand)
    const match = (pattern: AST.Type, actual: ResolvedType, into: Map<string, ResolvedType>, value = true) =>
      matchType(pattern, actual, typeParams, into, value, expand)
    for (const { param, arg, index } of pairs) {
      if (!mentions(param.type, typeParams)) continue
      // The signature of a function given for a comptime parameter decides
      // like any argument's type. Nothing of it is a value the call holds.
      const given = funcs.get(param)
      if (given) {
        match(param.type, given.type, bound, false)
        typed.push(param)
        continue
      }
      // An argument with an error of its own decides nothing: the type it
      // was given is a guess, and the call would add errors about the guess.
      // So does one whose type had the error, also behind a pointer: a
      // *mut Ring(0, u32) whose Ring(0, u32) is no type.
      const reported = this.errorsReported
      const type = this.peek(arg)
      if (unresolved(type) || this.errorsReported > reported) return null
      if (isUnit(type)) {
        this.error(arg.span.start, `${this.place(expr, index)} of '${name}' has no value`)
        return null
      }
      argTypes.set(param, type)
      if (hasOwnType(type)) {
        match(param.type, type, bound)
        typed.push(param)
      } else {
        // The typed parts of an argument decide as a typed argument does:
        // keep((i, 1)) with i a u32 gives T = u32. The literals in it
        // decide nothing (see matchType).
        match(param.type, type, bound)
        untyped.push({ param, arg, type })
      }
    }
    const missing = typeParams.find((p) => !bound.has(p))
    if (!missing) return this.valuesFit(expr, name, bound, values, owner) ? bound : null
    if (values.has(missing)) {
      this.cannotInferValue(expr, name, missing, pairs, typeParams, values, argTypes, expand)
      return null
    }
    // The arguments a message shows to write: a type as u32, a number as 8
    const shownArgs = (shown: (p: string) => string) => typeParams.map((p) => (values.has(p) ? '8' : shown(p)))

    const literals = untyped.filter((u) => mentions(u.param.type, [missing]))
    // An argument with a type of its own that mentions the parameter and did
    // not decide it: its shape did not match. What the literals would be on
    // their own is then no hint at what was meant.
    const passedOver = typed.some((p) => mentions(p.type, [missing]))
    // A generic type that is given the parameter and has no field of it:
    // nothing can be found out through that one.
    const unused = pairs
      .flatMap(({ param }) => typeApplications(param.type))
      .find((applied) => applied.args.some((a) => a.kind !== 'ValueArg' && mentionsUnbound(a, [missing], bound)) && !mentions(applied, [missing]))
    if (unused && literals.length === 0 && !passedOver) {
      this.error(
        expr.span.start,
        `cannot infer ${missing} for '${name}': '${typeText(unused)}' does not use ${missing} in its fields; write the type argument`,
      )
      return null
    }
    if (literals.length === 0 || passedOver) {
      const kinds = comptimeArgsText(typeParams.length - values.size, values.size, 'the')
      this.error(
        expr.span.start,
        `cannot infer ${missing} for '${name}': write ${kinds}, as in ${this.written(expr, name, shownArgs(() => 'u32'), pairs.length)}`,
      )
      return null
    }
    // What the literals would be on their own, to show what to write
    const guess = new Map(bound)
    for (const u of untyped) match(u.param.type, this.concretize(u.type), guess)
    const written = shownArgs((p) => {
      const type = guess.get(p)
      return type ? typeToString(type) : p
    })
    const text = literalText(literals[0].arg)
    const example = text ? ` (${text}:${typeToString(this.concretize(literals[0].type))})` : ''
    this.error(
      expr.span.start,
      `cannot infer ${missing} for '${name}' from untyped literals: write ${this.written(expr, name, written, pairs.length)} or give a literal its type${example}`,
    )
    return null
  }

  // Whether each number an inferred call found for a value parameter is one
  // the parameter's type holds: an array of 300 for a `comptime n: u8` is not.
  private valuesFit(expr: AST.CallExpr, name: string, bound: ReadonlyMap<string, ResolvedType>, values: ReadonlySet<string>, owner: CheckContext): boolean {
    const sym = this.lookup(name)
    const params = sym?.kind === 'generic' ? genericParams(sym.decl) : []
    for (const p of params) {
      const found = p.ident && values.has(p.ident) ? bound.get(p.ident) : undefined
      if (found?.kind !== 'comptime_int') continue
      const wanted = owner.resolveType(p.type)
      if (!typeAssignable(wanted, found)) {
        this.error(expr.span.start, `cannot infer ${p.ident} for '${name}': the argument gives ${found.value}, which is not a ${typeToString(wanted)}`)
        return false
      }
    }
    return true
  }

  // Why a call cannot find a value parameter, as an error: nothing decides it
  // but a length that is its name alone, of an argument whose type has one
  // there (D5).
  private cannotInferValue(
    expr: AST.CallExpr,
    name: string,
    missing: string,
    pairs: { param: AST.Field; arg: AST.Expr; index: number }[],
    typeParams: string[],
    values: ReadonlySet<string>,
    argTypes: ReadonlyMap<AST.Field, ResolvedType>,
    expand: ExpandTypeApply,
  ): void {
    const why = this.whyNotInferred(expr, name, missing, pairs, typeParams, values, argTypes, expand)
    this.error(expr.span.start, `cannot infer ${missing} for '${name}'${why}`)
  }

  private whyNotInferred(
    expr: AST.CallExpr,
    name: string,
    missing: string,
    pairs: { param: AST.Field; arg: AST.Expr; index: number }[],
    typeParams: string[],
    values: ReadonlySet<string>,
    argTypes: ReadonlyMap<AST.Field, ResolvedType>,
    expand: ExpandTypeApply,
  ): string {
    const example = (n: string) => this.written(expr, name, typeParams.map((p) => (p === missing ? n : values.has(p) ? '8' : 'u32')), pairs.length)
    const what = comptimeArgsText(typeParams.length - values.size, values.size, 'the')
    const mentioning = pairs.filter(({ param }) => lengthUses(param.type, missing, expand).length > 0)
    // An array literal, whose count would have said it
    const literal = mentioning.find(({ arg }) => literalCount(ungrouped(arg), (e) => this.evalComptimeExpr(e)) !== null)
    if (literal) {
      const count = literalCount(ungrouped(literal.arg), (e) => this.evalComptimeExpr(e)) as bigint
      return ` from an array literal: write ${example(String(count))}`
    }
    // A slice (or another type with no length) where the length decides
    for (const { param } of mentioning) {
      const type = argTypes.get(param)
      const decides = lengthUses(param.type, missing, expand).some((u) => u.alone)
      if (type && decides && hasNoLength(type)) return `: a ${typeToString(type)} has no length in its type; write ${what}, as in ${example('8')}`
    }
    if (mentioning.length > 0 && !mentioning.some(({ param }) => lengthUses(param.type, missing, expand).some((u) => u.alone))) {
      const uses = mentioning.flatMap(({ param }) => lengthUses(param.type, missing, expand))
      // One written in the parameter's type is shown as written there. One
      // in a generic type's body, with the argument put in, is that generic
      // type's: its text is in no source.
      const arithmetic = uses.find((u) => u.length !== null && u.applied === null)
      if (arithmetic?.length) {
        const owner = this.lookup(name)
        const ctx = owner?.kind === 'generic' ? owner.owner : this
        const text = ctx.textOf(arithmetic.length) ?? lengthText(arithmetic.length)
        return `: [${text}] does not decide ${missing}, only a length that is ${missing} alone does; write ${what}, as in ${example('8')}`
      }
      const applied = uses.find((u) => u.applied)?.applied
      if (applied) return `: '${typeText(applied)}' has no length that is ${missing} alone; write ${what}`
    }
    return `: write ${what}, as in ${example('8')}`
  }

  // The type an expression has by itself, found without leaving a trace. An
  // argument that may decide a type parameter is looked at before the type it
  // is checked against is known, and then checked as any argument is. What
  // the look declared and registered has to go: a `let` inside the argument
  // would be declared twice, a literal it took the address of would stay
  // marked as its own writable cell, and the call would no longer compile to
  // what the same call of a hand-written function does. Errors stay: the
  // check repeats them.
  private peek(expr: AST.Expr): ResolvedType {
    return this.untraced(expr, () => this.inferExpr(expr))
  }

  // Runs a look at `expr` and takes back its scope and what it declared, the
  // literals it registered and the marks it left on literals. Errors stay.
  // What it recorded per node and per offset is not taken back: an
  // expression that was looked at is always checked after the look, which
  // records the same things again, over what the look left.
  private untraced<T>(expr: AST.Expr | null, look: () => T): T {
    // A call the look will not walk (see inferCall) keeps its marks.
    const literals = literalMarks(expr, (call) => this.known(call))
    const declared = this.lookDeclared.length
    const unproven = this.lookUnproven.length
    const registered = this.pendingLiterals.length
    const marked = this.cellLog.length
    const unplaced = this.unplaced.length
    const warned = this.warnings.length
    const scope = this.currentScope
    this.currentScope = { parent: scope, symbols: new Map() }
    this.lookScopes.add(this.currentScope)
    this.looking++
    let found: T
    try {
      found = look()
    } finally {
      this.looking--
    }
    for (const node of this.lookDeclared.splice(declared)) this.declared.delete(node)
    for (const index of this.lookUnproven.splice(unproven)) this.unproven.delete(index)
    this.currentScope = scope
    this.warnings.length = warned
    this.pendingLiterals.length = registered
    for (const cell of this.cellLog.splice(marked)) this.cells.delete(cell)
    this.unplaced.length = unplaced
    for (const { node, marks } of literals) {
      delete node.mut
      delete node.dataId
      Object.assign(node, marks)
    }
    return found
  }

  // A look whose errors go too: it asks whether something would check, where
  // a no is an answer and not yet a mistake. A call that fails in one is not
  // remembered as failed (see `picked`): its error is yet to be reported.
  attempt<T>(expr: AST.Expr | null, look: () => T): T {
    this.attempting++
    try {
      return this.unsaid(() => this.untraced(expr, look))
    } finally {
      this.attempting--
    }
  }

  // A call argument or callee read as a type, by its syntax and by what its
  // names are: Ring(8, u32) is a type where Ring is a generic type in scope,
  // its 8 given to a value parameter. Any other call with value arguments is
  // a value, as Cell(1, 2) is. Null where it is no type.
  // Whether an expression calls something, which has an effect: a call
  // that builds a struct or a variant (Point(1, 2)) does not count.
  private callsIn(expr: AST.Expr): boolean {
    return holdsNode(expr, (node) => {
      if (node.kind !== 'CallExpr') return false
      const callee = (node as AST.CallExpr).callee
      const kind = callee.kind === 'IdentExpr' ? this.lookup(callee.name)?.kind : undefined
      return kind !== 'type' && kind !== 'typefunc' && kind !== 'variant'
    })
  }

  // A name alone that is read as a type and names nothing: `Nope`
  private namesNothing(expr: AST.Expr): boolean {
    const e = ungrouped(expr)
    return e.kind === 'IdentExpr' && !this.lookup(e.name) && !this.pendingTypeNames.has(e.name) && !PRIMITIVE_NAMES.has(e.name)
  }

  typeApplied(expr: AST.Expr): AST.Type | null {
    return typeOfArg(expr, (call) => this.applicationOf(call), (name) => this.lookup(name)?.kind === 'variant')
  }

  private applicationOf(call: AST.CallExpr): AST.Type | null | undefined {
    if (call.callee.kind !== 'IdentExpr') return undefined
    const sym = this.lookup(call.callee.name)
    if (sym?.kind !== 'typefunc') return undefined
    // One of type parameters only reads as it always has.
    const params = sym.decl.params
    if (params.every(isTypeParam)) return undefined
    if (call.args.length === 0 || call.args.some((a) => a.name !== null || a.value === null)) return null
    const args: (AST.Type | AST.ValueArg)[] = []
    for (const [i, arg] of call.args.entries()) {
      const value = arg.value as AST.Expr
      const param = params[i] as AST.Field | undefined
      const type = param && !isTypeParam(param) ? null : this.typeApplied(value)
      if (type) args.push(type)
      else if (param && isTypeParam(param)) return null
      else args.push({ kind: 'ValueArg', value, span: value.span })
    }
    return { kind: 'TypeApply', name: call.callee.name, args, span: call.span }
  }

  // The value of a constant with a saturating operator in it, which has one
  // once it has a type (4.1): at the type of the parameter it is given for.
  private saturatedAt(expr: AST.Expr, type: () => ResolvedType): ComptimeValue | null {
    if (!hasSaturating(expr)) return null
    const wanted = type()
    if (!isInteger(unwrap(wanted))) return null
    this.attempt(null, () => this.checkExpr(expr, wanted))
    return this.evalComptimeExpr(expr)
  }

  // The one place a comptime argument is evaluated. A type argument is read as
  // a type because of where it stands, as after a colon, and resolved in the
  // calling module.
  private evalComptimeArg(callee: string, param: AST.Field, arg: AST.Expr, place: string, owner: CheckContext): ComptimeValue | null {
    if (isValueParam(param)) {
      // A number known at compile time, evaluated here, in the calling
      // module, and checked against the parameter's type as any argument
      // is. The instance gets the value it has in that type: ~0 for a
      // `comptime m: u8` is 255.
      if (!this.typeApplied(arg)) this.inferFloatAnnotations(arg)
      if (!this.typeApplied(arg)) this.inferConstantCasts(arg)
      const constant = this.typeApplied(arg) ? null : this.evalComptimeExpr(arg) ?? this.saturatedAt(arg, () => owner.resolveType(param.type))
      if (constant === null || constant.kind === 'data_ptr' || constant.kind === 'type' || constant.kind === 'func') {
        // A refused value (a refused operator, a use of a refused def, a
        // variant of an enum left out) has its one error: that it is no
        // constant is not said as well.
        if (this.refusedDefUse(ungrouped(arg)) || (this.namesLeftOut(arg) && this.constantBesidesLeftOut(arg))) return null
        // Its value is inferred to tell which it is. Its code's own errors
        // are said (a refused operator, `ct(-b)` for b a bool parameter, a
        // field it has not, a call of the wrong arity), and a value read at
        // run time is the one error below as well; an index in it is not
        // told it needs an if let (`d[i]`), as it is no constant either way.
        if (constant === null && !this.typeApplied(arg) && unknownNames(arg).every((n) => this.lookup(n.name) || this.isLeftOut(n.name))) {
          this.runTimeArgument++
          try {
            this.besidesLeftOut(arg, () => this.inferExpr(arg))
          } finally {
            this.runTimeArgument--
          }
          if (this.refusedValue(arg)) return null
        }
        const unknown = constant === null ? unknownNames(arg).find((n) => !this.lookup(n.name) && !this.isLeftOut(n.name)) : undefined
        // A capitalised name read as a type, which names nothing either
        if (unknown && (!this.typeApplied(arg) || this.namesNothing(arg))) {
          this.error(unknown.span.start, this.unknownIdentifier(unknown.name, true))
          return null
        }
        if (constant === null && this.besidesLeftOut(arg, () => this.dividesByZero(arg))) {
          this.error(arg.span.start, `${place} of '${callee}' divides by zero`)
          return null
        }
        this.error(arg.span.start, `${place} of '${callee}' must be a compile-time constant: ${param.ident} is a comptime value parameter`)
        return null
      }
      const wanted = owner.resolveType(param.type)
      const before = this.errorsReported
      this.checkExpr(arg, wanted, place)
      if (this.errorsReported > before) return null
      const value = this.evalComptimeExpr(arg, true)
      if (value?.kind !== 'int') return null
      const held = constantIn(value, wanted)
      return held.kind === 'int' ? held : value
    }
    if (!isTypeParam(param)) {
      // A function parameter is given a function of the module by its name,
      // or, inside an instance, a comptime function parameter passed on.
      const target = arg.kind === 'IdentExpr' ? this.lookup(arg.name) : undefined
      if (arg.kind !== 'IdentExpr' || target?.kind !== 'func') {
        this.error(arg.span.start, `${place} of '${callee}' must be the name of a function: ${param.ident} is a comptime function parameter`)
        return null
      }
      // Functions that share the name are told apart by the arguments of a
      // call, and here there are none.
      if (this.shared(arg.name) && target === this.moduleScope.symbols.get(arg.name)) {
        for (const member of this.overloads.get(arg.name) ?? []) this.recordReference(member, arg.span.start)
        this.error(arg.span.start, `${place} of '${callee}' must be the name of a function: ${param.ident} is a comptime function parameter ('${arg.name}' has several overloads)`)
        return null
      }
      this.recordReference(arg.name, arg.span.start)
      // A nested function is given by its path, with what it captures and
      // writes, which the instance takes and gives back (N29, N30); a
      // comptime parameter passed on brings those of the function it was
      // given, and how it is shown. A function a test declares, or imports
      // from the host, is called by the name its test gives it, which is
      // also its name in the instance's key (N37). One a test imports from
      // another module is that module's function, as a module's import is:
      // every name of one function makes one instance (8.4).
      if (target.nested) {
        const sets = target.nested.captures.length > 0 ? target.nested : undefined
        return { kind: 'func', name: target.nested.path, type: target.type, sets, shown: target.nested.shown }
      }
      const imported = this.testOrigins.get(target)
      const origin = imported === undefined ? null : this.originAt(imported)
      if (origin) {
        const name = this.externName(origin)
        if (origin.ctx !== this) this.externs.set(name, { module: origin.ctx.filePath as string, name: origin.name })
        return { kind: 'func', name, type: target.type }
      }
      const ofTest = this.testFuncNames.get(target)
      if (ofTest) return { kind: 'func', name: ofTest.name, type: target.type, shown: ofTest.shown }
      return { kind: 'func', name: target.alias ?? arg.name, type: target.type, sets: target.sets, shown: target.shown }
    }
    const ast = this.typeApplied(arg)
    if (!ast) {
      this.error(arg.span.start, `${place} of '${callee}' must be a type: ${param.ident} is a type parameter`)
      return null
    }
    const before = this.errorsReported
    const type = this.resolveType(ast)
    if (this.errorsReported > before) return null
    if (!hasOwnType(type)) {
      this.error(arg.span.start, `type argument ${param.ident} of '${callee}' must be a concrete type`)
      return null
    }
    if (isUnit(type)) {
      this.error(arg.span.start, `type argument ${param.ident} of '${callee}' cannot be (): it has no values`)
      return null
    }
    return { kind: 'type', type }
  }

  // The instance of a generic for these comptime arguments: made once, in the
  // module that declares the generic, whoever asks.
  private instantiate(sym: Symbol & { kind: 'generic' }, args: ComptimeValue[], at: number): Instance | null {
    const of = sym.decl
    const comptimeParams = genericParams(of).filter((p) => p.comptime)
    // The instance holds its type arguments without the aliases that only
    // rename a type: calls that wrote Meters, Feet and u32 share it, and its
    // own messages should not read as if one of them had been singled out.
    const held: ComptimeValue[] = args.map((a) => (a.kind === 'type' ? { kind: 'type', type: plain(a.type) } : a))
    // A function is the function of that name: two instances are one when
    // their functions are.
    const key = held.map((a) => (a.kind === 'type' ? watSafe(canonicalKey(a.type)) : a.kind === 'func' ? a.name : a.kind === 'int' ? String(a.value) : '')).join('|')
    // An instance asked for from an instance's body draws on that one's chain.
    const requester = this.currentInstance
    // A look at a generic's body asks for nothing to be made
    if (requester?.probe) return null
    const site = requester?.site ?? this
    const owner = sym.owner
    let existing = sym.instances.get(key)
    // One that called functions of another module's for want of the
    // generic's own is that module's, unless this site's functions of the
    // names are the same ones: otherwise this site gets a copy of its own,
    // calling its own functions. A module's chains are all checked before
    // the next module is, so what an instance looked up is known by the time
    // another module can ask. A copy is kept under the key and its site's
    // tag, apart by a space, which no key has.
    let copyKey: string | null = null
    if (existing?.usedSite && existing.site !== site) {
      const copies = [...sym.instances].filter(([k]) => k.startsWith(`${key} @`)).map(([, inst]) => inst)
      existing = [existing, ...copies].find((inst) => inst.site === site || owner.sharedWith(inst, site))
      if (!existing) copyKey = `${key} @${site.moduleTag()}`
    }
    if (existing) {
      requester?.requests.push(existing)
      if (!requester && !this.asked.has(existing)) this.asked.set(existing, { at, told: false })
      if (!requester) this.askedFor(existing)
      return existing
    }

    const depth = (requester?.depth ?? 0) + 1
    let chain: InstanceChain = { size: 1, keySize: key.length, stopped: false }
    if (requester) {
      chain = requester.chain
      if (chain.stopped) return null
      const endless =
        depth > MAX_INSTANCE_DEPTH ? `too many nested instantiations (${MAX_INSTANCE_DEPTH})`
        : chain.size >= MAX_CHAIN_INSTANCES ? `too many instantiations (${MAX_CHAIN_INSTANCES}) from one call`
        : key.length > Math.max(MAX_CHAIN_KEY, chain.keySize * MAX_CHAIN_KEY_GROWTH) ? `type arguments grow without end`
        : null
      if (endless) {
        chain.stopped = true
        this.error(at, `${endless} while instantiating '${of.ident}'`)
        return null
      }
      chain.size++
    }

    const index = owner.instances.length + 1
    // Offsets have to stay exact integers, and below the next instance's.
    if (of.span.end >= INSTANCE_STRIDE || index >= MAX_INSTANCES) {
      this.error(at, `cannot instantiate '${of.ident}': the source is too large or has too many instances`)
      return null
    }
    const decl = bindTypes(of, comptimeParams, held, index * INSTANCE_STRIDE)
    decl.ident = instanceName(of.ident as string, key, copyKey === null ? null : site.moduleTag(), (name) => owner.moduleScope.symbols.has(name))

    // A function of another module is named as it is there, with its file:
    // inc (b.ents), not by the name the generic's module calls it.
    const funcText = (name: string) => {
      const extern = owner.externs.get(name)
      return extern ? `${extern.name} (${this.shownFile(extern.module)})` : name
    }
    const shown = comptimeParams.map((p, i) => {
      const value = held[i]
      const text = value.kind === 'type' ? typeToString(value.type) : value.kind === 'func' ? value.shown ?? funcText(value.name) : value.kind === 'int' ? String(value.value) : ''
      return `${p.ident} = ${shortened(text, 60)}`
    })
    const label = `${of.ident}(${shown.join(', ')})`
    const inst: Instance = {
      name: decl.ident,
      label,
      of,
      decl,
      index,
      first: sym.instances.size === 0,
      args: held,
      requestedAt: at,
      requestedIn: this,
      depth,
      chain,
      owner,
      site,
      usedSite: false,
      lookedUp: new Map(),
      requests: [],
      hidden: hiddenCaptures(held),
      askedBy: { module: false, program: false, tests: new Set() },
      askers: new Set(),
    }
    requester?.requests.push(inst)
    if (!requester) {
      this.asked.set(inst, { at, told: false })
      this.askedFor(inst)
    }
    sym.instances.set(copyKey ?? key, inst)
    owner.instances.push(inst)
    // Its comptime ifs are decided on the numbers and types it was given:
    // what a branch not taken asks for is never asked (pow's pow(e - 1, x)
    // at e = 0).
    if (!sym.signatureOnly) owner.decideComptimeIfs(decl.body)
    if (!sym.signatureOnly) owner.instanceQueue.push(inst)
    // The signature exists from here on, which is all a call needs. The body
    // waits for drainInstances. Its value parameters are numbers in it now;
    // their names are known, for the message of a length that names one.
    const before = owner.signatureNames
    owner.signatureNames = new Map(comptimeParams.filter(isValueParam).map((p) => [p.ident as string, 'value']))
    try {
      owner.collectFunc(decl)
    } finally {
      owner.signatureNames = before
    }
    return inst
  }

  // An instance asked for by this module's code, outside an instance's
  // body: by a test of it, or by the module's own code
  private askedFor(inst: Instance): void {
    if (this.openTests.length > 0) inst.askedBy.tests.add(this.filePath ?? '')
    else {
      inst.askedBy.module = true
      if (this.inProgram) {
        inst.askedBy.program = true
        inst.askers.add(this)
      }
    }
  }

  // The name this module's code calls a function of `from` by, where the
  // function was given for a comptime parameter of one of this module's
  // generics. A function of this module, also one that came back through
  // other modules, is called by its own name; any other by its name and its
  // module's (ascending@main), which is what tells instances for two
  // modules' functions of one name apart.
  externFunc(from: CheckContext, known: string): string {
    const origin = from.originOf(known)
    const alias = this.externName(origin)
    if (origin.ctx !== this) this.externs.set(alias, { module: origin.ctx.filePath as string, name: origin.name })
    return alias
  }

  // The name this module calls a function declared in a module by (see
  // externFunc)
  externName(origin: { ctx: CheckContext; name: string }): string {
    return origin.ctx === this ? origin.name : `${origin.name}@${origin.ctx.moduleTag()}`
  }

  // The module a function this module calls by this name is declared in, and
  // the name it is known by there: through imports from other source
  // modules, and through the names of functions other modules gave.
  originOf(known: string): { ctx: CheckContext; name: string } {
    const extern = this.externs.get(known)
    const target = extern && this.program?.get(extern.module)
    if (extern && target) return target.originOf(extern.name)
    const origin = this.origins.get(known)
    return (origin !== undefined && this.originAt(origin)) || { ctx: this, name: known }
  }

  // The module a function exported as `origin` (path:name, see origins)
  // is declared in, and the name it is known by there; null where that is
  // not known
  private originAt(origin: string): { ctx: CheckContext; name: string } | null {
    if (!this.filePath || !this.program) return null
    const cut = origin.lastIndexOf(':')
    const depPath = resolveModulePath(origin.slice(0, cut), this.filePath, this.aliases)
    const dep = this.program.get(depPath)
    const exported = this.moduleExports?.get(depPath)?.get(origin.slice(cut + 1))
    if (!dep || !exported) return null
    for (const [name, sym] of dep.moduleScope.symbols) if (sym === exported) return dep.originOf(name)
    return null
  }

  // A short name for this module where names of several modules meet: the
  // name of its file, numbered from the second file of the program that has
  // the same name (see typecheckProgram).
  tag = ''
  // Whether the build without tests has the module: not one that only tests
  // import (see typecheckProgram)
  inProgram = true
  moduleTag(): string {
    return this.tag || fileTag(this.filePath)
  }

  // The name a call here gives an instance. An instance of this module's
  // generic is known by its own name. One of another module's is known by
  // the name the generic is imported as and the rest of the instance's name
  // (push<u32> of ./containers, imported as append, is append<u32> here):
  // no name of this module's has that shape, and two generics imported
  // under two names cannot meet in it.
  // One a test imports is known by its module's name too (append@lib<u32>):
  // two tests can import two modules' generics under one name.
  private calleeOf(inst: Instance, sym: Symbol & { kind: 'generic' }, name: string): string {
    if (sym.owner === this || !sym.owner.filePath) return inst.name
    const scoped = this.moduleScope.symbols.get(name) !== sym ? `@${sym.owner.moduleTag()}` : ''
    const known = `${name}${scoped}${inst.name.slice((inst.of.ident as string).length)}`
    this.externs.set(known, { module: sym.owner.filePath, name: inst.name, label: inst.label })
    return known
  }

  // The signature of an instance as one call sees it: the generic's, with that
  // call's own type arguments. Calls that write one type in different ways (an
  // alias, the struct it names, a second alias) share the instance, and each
  // is checked, and reads in its messages and in the editor, as it was
  // written. Checking against the first caller's spelling instead would make
  // what a call is told, and for the types the checker cannot see through
  // whether it is accepted at all, depend on which call came first.
  signatureAs(inst: Instance, args: ComptimeValue[]): ResolvedType & { kind: 'func' } {
    const same = (held: ComptimeValue, arg: ComptimeValue) => held.kind !== 'type' || (arg.kind === 'type' && held.type === arg.type)
    if (inst.args.every((held, i) => same(held, args[i]))) {
      return (this.moduleScope.symbols.get(inst.name) as Symbol & { kind: 'func' }).type
    }
    // At the instance's offsets, so that an error in the signature is the one
    // the instance already has.
    const comptimeParams = genericParams(inst.of).filter((p) => p.comptime)
    return this.resolveSignature(bindTypes(inst.of, comptimeParams, args, inst.index * INSTANCE_STRIDE, 'signature').signature)
  }

  // The type a comptime function parameter declares, with the call's type
  // arguments: what the function given for it has to be. Null when it does
  // not resolve; the declaration then has the error.
  comptimeParamType(param: AST.Field, bound: ReadonlyMap<string, ResolvedType>): FuncRT | null {
    const before = this.errorsReported
    const type = this.resolveBound(param.type, bound)
    const declared = unwrap(type)
    return declared.kind === 'func' && this.errorsReported === before ? declared : null
  }

  // A type as a generic's declaration writes it, with these type arguments
  resolveBound(type: AST.Type, bound: ReadonlyMap<string, ResolvedType>): ResolvedType {
    return this.resolveType(cloneAst(type, 0, boundSubst(bound)) as AST.Type)
  }

  // Inside an instance a comptime function parameter is the function it was
  // given, under the parameter's name: the body then needs no rule of its
  // own to call it.
  private bindComptimeFuncs(inst: Instance, scope: Scope): void {
    const comptimeParams = genericParams(inst.of).filter((p) => p.comptime)
    comptimeParams.forEach((param, i) => {
      const value = inst.args[i]
      if (value.kind !== 'func') return
      const name = param.ident as string
      const sym: Symbol = { kind: 'func', type: value.type, alias: value.name, sets: value.sets, shown: value.shown }
      scope.symbols.set(name, sym)
      // For the editor: the parameter is defined at its name, which stands
      // after the `comptime` its span starts with.
      if (param.identSpan) this.recordDefinition(name, inst.index * INSTANCE_STRIDE + param.identSpan.start, sym)
    })
  }

  // Inside an instance a value parameter's name, where it is read, is already
  // its number (bindTypes). The name is still declared, as a def of the
  // number beside the parameters, so that the rules about names see it: a
  // `let`, a loop or a match arm cannot bind it again, and it cannot be
  // assigned to (D14).
  private bindComptimeValues(inst: Instance, scope: Scope): void {
    const comptimeParams = genericParams(inst.of).filter((p) => p.comptime)
    comptimeParams.forEach((param, i) => {
      const value = inst.args[i]
      if (value.kind !== 'int') return
      const name = param.ident as string
      // Its uses, numbers in the copy, are the generic's (see skipGenericBody).
      const sym: Symbol = { kind: 'def', type: comptimeInt(value.value), value, valueParam: true }
      scope.symbols.set(name, sym)
      if (param.identSpan) this.declaredAt.set(sym, inst.index * INSTANCE_STRIDE + param.identSpan.start)
    })
  }

  // A generic of the module that no instance has is checked all the same, as
  // a look whose errors are taken back: its type parameters stand for a
  // type that says nothing more (RECOVERY), its value parameters for 1, its
  // function parameters for a function of their type. What it names is
  // recorded as an instance's names are, at the generic's own offsets, for
  // rename and references: a field of a value whose type only a check knows,
  // f(x).n (#282). The copy is placed past every instance (MAX_INSTANCES
  // down), in no list: nothing emits it, and it asks for no instance.
  // Everything it does is inside the look: nothing it does is said. Asked
  // once the program's modules have all asked for their instances, so that
  // a generic another module instantiates is known by its instances alone.
  // Says whether it looked at any.
  probeGenerics(): boolean {
    let looked = false
    for (const sym of this.moduleScope.symbols.values()) {
      if (sym.kind !== 'generic' || sym.owner !== this || sym.signatureOnly || sym.instances.size > 0) continue
      if (this.probed.has(sym.decl)) continue
      this.probed.add(sym.decl)
      const index = MAX_INSTANCES - this.probed.size
      if (sym.decl.span.end >= INSTANCE_STRIDE || index <= this.instances.length + 1) continue
      looked = true
      // What a field use names may depend on what a comptime if decides of
      // the stand-ins, which stand for no real argument: such a look keeps
      // no field use
      this.onlyNames(() => this.attempt(null, () => this.probe(sym.decl, index)), !hasComptimeIf(sym.decl.body))
    }
    return looked
  }

  private probe(of: AST.FuncDecl, index: number): void {
    const comptimeParams = genericParams(of).filter((p) => p.comptime)
    const typeParams = new Map<string, Symbol>(comptimeParams.filter(isTypeParam).map((p) => [p.ident as string, { kind: 'type', type: RECOVERY, unique: false }]))
    const outer = this.currentScope
    this.currentScope = { parent: this.moduleScope, symbols: typeParams }
    let held: ComptimeValue[]
    try {
      held = comptimeParams.map((p): ComptimeValue => {
        if (isTypeParam(p)) return { kind: 'type', type: RECOVERY }
        const type = this.resolveType(p.type)
        if (type.kind === 'func') return { kind: 'func', name: p.ident as string, type, shown: p.ident ?? undefined }
        return { kind: 'int', value: 1n }
      })
    } finally {
      this.currentScope = outer
    }
    const decl = bindTypes(of, comptimeParams, held, index * INSTANCE_STRIDE)
    decl.ident = `${of.ident}<>`
    const inst: Instance = {
      name: decl.ident,
      label: of.ident as string,
      of,
      decl,
      index,
      first: true,
      args: held,
      requestedAt: of.span.start,
      requestedIn: this,
      depth: 1,
      chain: { size: 1, keySize: 0, stopped: false },
      owner: this,
      site: this,
      usedSite: false,
      lookedUp: new Map(),
      requests: [],
      hidden: hiddenCaptures(held),
      askedBy: { module: false, program: false, tests: new Set() },
      askers: new Set(),
      probe: true,
    }
    this.decideComptimeIfs(decl.body)
    const prev = this.currentInstance
    this.currentInstance = inst
    try {
      this.checkFuncBody(decl)
    } finally {
      this.currentInstance = prev
    }
  }

  // Runs `look`, and keeps of what it recorded only what names are: where
  // each name is declared and used, and the fields each place names. Each
  // other table of the checker that is a Map, a Set or an array is as it
  // was: the look adds to them only (a Map and a Set keep the order things
  // are added in), and what it added is of no code (codegen reads them as
  // the program's: the types of usesMemory, the literals settleLiterals lays out).
  private onlyNames(look: () => void, fields = true): void {
    // What names are, kept; and the scratch of one application of a generic
    // type, cleared at the next (applyMade), which nothing reads after it
    const kept = new Set<unknown>([this.references, this.symbolRefs, this.fieldDecls, this.firstUses, this.varFrames, this.applyMade])
    if (fields) kept.add(this.fieldUses)
    type Table = Map<unknown, unknown> | Set<unknown> | unknown[]
    // Each Map and Set notes the keys the look adds to it, which are taken
    // out after it: as many as it added, not as many as the table holds.
    const tables: { name: string; table: Table; size: number; added: unknown[]; before?: unknown[] }[] = []
    const entries = (table: Table): unknown[] => (Array.isArray(table) ? [...table] : [...table.entries()].flat())
    for (const [name, value] of Object.entries(this)) {
      if (kept.has(value)) continue
      if (!(value instanceof Map || value instanceof Set || Array.isArray(value))) continue
      const added: unknown[] = []
      if (value instanceof Map) {
        value.set = (key: unknown, v: unknown) => {
          if (!value.has(key)) added.push(key)
          return Map.prototype.set.call(value, key, v) as typeof value
        }
      } else if (value instanceof Set) {
        value.add = (key: unknown) => {
          if (!value.has(key)) added.push(key)
          return Set.prototype.add.call(value, key) as typeof value
        }
      }
      const size = Array.isArray(value) ? value.length : value.size
      tables.push({ name, table: value, size, added, ...(lookChecks.appendOnly ? { before: entries(value) } : {}) })
    }
    let changed: string | null = null
    const outer = probeMarks
    probeMarks = []
    try {
      look()
    } finally {
      // What it made in any module's context, the last first
      const marks = probeMarks
      probeMarks = outer
      for (const undo of marks.reverse()) undo()
      lookChecks.taken += marks.length
      for (const { name, table, size, added, before } of tables) {
        if (table instanceof Map) delete (table as { set?: unknown }).set
        else if (table instanceof Set) delete (table as { add?: unknown }).add
        // That the look only added to it, where the tests ask (lookChecks)
        if (before) {
          const now = entries(table)
          if (before.some((entry, i) => entry !== now[i])) changed ??= name
        }
        if (Array.isArray(table)) {
          lookChecks.taken += Math.max(0, table.length - size)
          table.length = Math.min(table.length, size)
        } else for (const key of added) table.delete(key)
        if (!Array.isArray(table)) lookChecks.taken += added.length
      }
    }
    if (changed) throw new Error(`a look at a generic changed what '${changed}' held before it`)
  }

  // The generics probeGenerics has looked at
  private probed = new Set<AST.FuncDecl>()

  // Instance bodies are checked when the checker is at rest, each as a function
  // of the module that declares the generic: a generic's body sees its own
  // module, and nothing of a caller's locals, loops or narrowed ranges.
  // Instances a body asks for join the queue. Recursion needs nothing special:
  // an instance is known before its body is checked.
  private drainInstances(): void {
    for (let inst = this.instanceQueue.shift(); inst; inst = this.instanceQueue.shift()) {
      // Of a chain that never ends, the one error is all there is to say.
      if (inst.chain.stopped) continue
      this.currentInstance = inst
      this.checkFuncBody(inst.decl)
    }
    this.currentInstance = null
  }

  // The instances other modules asked for after this one was checked, and
  // those their bodies ask for here: checked as the module's own were, their
  // literals laid out in their generic's place. Says whether there were any.
  drainLate(): boolean {
    if (this.instanceQueue.length === 0) return false
    this.drainInstances()
    this.settleLiterals()
    this.placeInstanceLiterals()
    return true
  }

  // A generic's body is checked per instance, with its types filled in, and
  // not where it is declared.
  private skipGenericBody(decl: AST.FuncDecl): void {
    this.literalSlots.set(decl, this.pendingLiterals.length)
    // The parameters and named results of the functions nested in it take
    // no def's name (3.4): said here, as its own are, whether or not
    // anything calls it
    for (const nested of nestedDeclsIn(decl.body)) {
      for (const { at, message } of this.signatureNameErrors(nested)) this.error(at, message)
    }
    // What the declaration names in its module is used by it, instantiated
    // or not: a module that only exports its generics has no instance of them,
    // and every helper of theirs would be reported as never used. Without
    // types this is read off the syntax: a name the generic itself declares
    // (a parameter, a let, a loop variable) is taken to be that one.
    const { names, locals } = namesIn(decl)
    // The body's own nested functions are names of its own too, whatever
    // the module or a test declares of the name, above or below
    const nestedNames = new Set(nestedDeclsIn(decl.body).flatMap((nested) => (nested.ident ? [nested.ident] : [])))
    for (const { name, offset, called } of names) {
      if (locals.has(name) || nestedNames.has(name)) continue
      if (!this.moduleScope.symbols.has(name)) continue
      // Which of the functions that share a name a call means is known only
      // in an instance: all of them count as used, until the instances say
      // which they call (see settleGuesses).
      for (const known of this.overloads.get(name) ?? [name]) {
        if (!this.moduleScope.symbols.has(known)) continue
        this.recordReference(known, offset)
        const def = this.symbolDefOffsets.get(known)
        if (called && def !== undefined) this.guessedCalls.push({ generic: decl, def, use: offset })
      }
    }
    // A type parameter is in no instance: the copy is made without it, and
    // with the type in the place of every use. Where it is declared and used
    // is read off the declaration too, for the editor to find; so are the
    // uses of a comptime function parameter, which an instance records again
    // (and a generic nothing instantiates has no instance to record them).
    for (const param of genericParams(decl)) {
      if (!param.comptime || !param.identSpan) continue
      const declared = param.identSpan.start
      const uses = names.filter((n) => n.name === param.ident).map((n) => n.offset)
      this.references.set(declared, uses)
      for (const use of uses) this.symbolRefs.set(use, declared)
    }
  }

  // The literals of an instance body are registered when the body is checked,
  // after everything else in the module. Data is laid out in the order
  // literals are registered, so they are moved to where the same function
  // written by hand in the generic's place would have registered them: the
  // instances of one generic follow each other in the order of their names,
  // as their code does. Without this a generic with a string in its body and
  // its hand-written twin would differ in every address. An instance that
  // depends on its site is placed by its arguments and the tag of the first
  // module of the program whose code asks for it (placedAt), which is the
  // site that asked first in the build without tests: a test build, whose
  // tests and the modules they import can ask before the program does, then
  // lays out the program's instances as that build does (9.0). Until the
  // program is checked, its site's.
  private placeInstanceLiterals(): void {
    const own = this.pendingLiterals.filter((lit) => lit.id < INSTANCE_STRIDE)
    if (own.length === this.pendingLiterals.length) return
    const ofInstance = (inst: Instance) => {
      const base = inst.index * INSTANCE_STRIDE
      return this.pendingLiterals.filter((lit) => lit.id >= base && lit.id < base + INSTANCE_STRIDE)
    }
    const placedBy = (inst: Instance) => {
      if (!inst.usedSite) return inst.name
      // The name without its site's tag (instanceName), then the module's
      const tag = `@${inst.site.moduleTag()}`
      const plain = inst.name.endsWith(`>${tag}`) ? inst.name.slice(0, -tag.length) : inst.name
      return `${plain}@${(inst.placedAt ?? inst.site).moduleTag()}`
    }
    const placed: { at: number; literals: PendingLiteral[] }[] = []
    for (const [generic, at] of this.literalSlots) {
      const instances = this.instances.filter((inst) => inst.of === generic).sort((a, b) => (placedBy(a) < placedBy(b) ? -1 : 1))
      placed.push({ at, literals: instances.flatMap(ofInstance) })
    }
    // Slots were noted in source order: filling the last one first leaves the
    // positions of the earlier ones as they were noted.
    for (const { at, literals } of placed.reverse()) own.splice(at, 0, ...literals)
    this.pendingLiterals = own
  }

  // The literals placed again once the program is checked (placeShared)
  placeAgain(): void {
    this.placeInstanceLiterals()
  }

  // An offset inside an instance, as the place in the generic's source it was
  // copied from, with the instance named in the message.
  private atSource(offset: number, message: string, own: NonNullable<TypeError['notes']> = []): TypeError {
    const said = own.map((note) => ({ ...note, offset: note.offset % INSTANCE_STRIDE }))
    const inst = offset < INSTANCE_STRIDE ? undefined : this.instances[Math.floor(offset / INSTANCE_STRIDE) - 1]
    if (!inst) {
      const at = offset % INSTANCE_STRIDE
      return said.length > 0 ? { offset: at, message, notes: said } : { offset: at, message }
    }
    // The calls the instance exists for: the one that first asked for it,
    // and while that call is inside an instance, the one that asked for that.
    // Each is in the module of the code that made it.
    const notes: NonNullable<TypeError['notes']> = [...said]
    // A function the call wants that the site has as a generic: only the
    // site's plain functions are looked up, which the message alone would
    // not say.
    const wanted = /^no function '([^']+)' accepts/.exec(message)?.[1]
    const siteGeneric = wanted !== undefined && inst.lookedUp.has(wanted) && inst.site.moduleScope.symbols.get(wanted)?.kind === 'generic'
    const genericAt = siteGeneric ? inst.site.symbolDefOffsets.get(wanted) : undefined
    if (wanted !== undefined && genericAt !== undefined) {
      notes.push({ offset: genericAt, message: `the site's '${wanted}' is generic, and only plain functions are looked up at the site:`, path: inst.site.filePath })
    }
    let from = inst.requestedIn
    for (let at = inst.requestedAt; notes.length < said.length + MAX_NOTES; ) {
      const note = { offset: at % INSTANCE_STRIDE, message: 'required from' }
      notes.push(from === this || !from.filePath ? note : { ...note, path: from.filePath })
      const outer = from.instances[Math.floor(at / INSTANCE_STRIDE) - 1]
      if (!outer) break
      at = outer.requestedAt
      from = outer.requestedIn
    }
    return { offset: offset % INSTANCE_STRIDE, message: `${message}, in ${inst.label}`, notes }
  }

  // === Scope Lookup ===

  // === Range narrowing ===
  //
  // A comparison with a constant narrows an unsigned variable's range where it
  // is known to hold: `if i < 12 { ... }` makes i a u32#12 inside the branch,
  // and `return when i >= 12` makes it one for the rest of the block. That is
  // what lets `buf[i]` on a *[12]T skip the bounds check. The narrowing lasts
  // up to the variable's first assignment after the comparison (its cut).

  private narrowings: Map<string, Narrowed>[] = []

  // The deferred expressions being checked, one inside another
  private deferDepth = 0

  // The variables at the root of an assignment's target that it assigns
  private readonly assignedRoots = new WeakSet<AST.Expr>()

  // The narrowed type of a variable read at `at`. Read in a nested function
  // or a deferred expression, which may run after any assignment, a
  // narrowing holds only where nothing in its region assigns the variable.
  private narrowedType(name: string, sym: Symbol, at: number): ResolvedType | undefined {
    for (let i = this.narrowings.length - 1; i >= 0; i--) {
      const n = this.narrowings[i].get(name)
      if (!n || n.sym !== sym) continue
      const elsewhere = n.frame !== this.frame || n.deferDepth !== this.deferDepth
      if (elsewhere ? n.cut === Infinity : at < n.cut) return n.type
    }
    return undefined
  }

  // Run check with the given bounds in effect, from the comparison at `at`
  // up to each variable's first assignment in region. The region is the code
  // narrowed and every condition the bounds come from (N18): code later in a
  // condition runs after the comparison.
  private withNarrowing<T>(bounds: Map<string, bigint>, region: unknown, at: number, check: () => T): T {
    const types = new Map<string, Narrowed>()
    for (const [name, bound] of bounds) {
      const sym = this.lookup(name)
      if (!sym || (sym.kind !== 'local' && sym.kind !== 'param' && sym.kind !== 'return')) continue
      const base = unwrap(this.narrowedType(name, sym, at) ?? sym.type)
      if (base.kind !== 'primitive' || !isUnsignedName(base.name)) continue
      const current = base.max !== undefined ? BigInt(base.max) : unsignedLimit(base)
      if (current !== null && current <= bound) continue
      if (bound > BigInt(Number.MAX_SAFE_INTEGER)) continue
      const cut = this.firstWrite(region, name, sym)
      if (cut <= at) continue
      types.set(name, { sym, type: primitive(base.name, Number(bound)), cut, frame: this.frame, deferDepth: this.deferDepth })
    }
    if (types.size === 0) return check()
    this.narrowings.push(types)
    try {
      return check()
    } finally {
      this.narrowings.pop()
    }
  }

  // Upper bounds (exclusive) that hold for variables when cond is true (or false).
  private boundsFrom(cond: AST.Expr, truth: boolean): Map<string, bigint> {
    const out = new Map<string, bigint>()
    const add = (name: string, bound: bigint) => {
      const prev = out.get(name)
      if (prev === undefined || bound < prev) out.set(name, bound)
    }
    const merge = (m: Map<string, bigint>) => { for (const [k, v] of m) add(k, v) }
    let e = cond
    while (e.kind === 'TupleExpr' && e.elements.length === 1 && e.elements[0].value && !e.elements[0].name) e = e.elements[0].value
    if (e.kind === 'UnaryExpr' && e.op === '!') return this.boundsFrom(e.operand, !truth)
    if (e.kind !== 'BinaryExpr') return out
    if ((e.op === '&&' && truth) || (e.op === '||' && !truth)) {
      merge(this.boundsFrom(e.left, truth))
      merge(this.boundsFrom(e.right, truth))
      return out
    }
    // Normalize to `name OP constant`, the constant on either side (#120),
    // then to an exclusive bound when it holds.
    const flip: Record<string, string> = { '<': '>', '<=': '>=', '>': '<', '>=': '<=', '==': '==', '!=': '!=' }
    if (!flip[e.op]) return out
    const constantOf = (x: AST.Expr) => {
      const v = this.evalComptimeExpr(x, true)
      return v?.kind === 'int' ? v.value : null
    }
    const right = e.left.kind === 'IdentExpr' ? constantOf(e.right) : null
    const left = right === null && e.right.kind === 'IdentExpr' ? constantOf(e.left) : null
    const name = right !== null && e.left.kind === 'IdentExpr' ? e.left.name : left !== null && e.right.kind === 'IdentExpr' ? e.right.name : null
    const value = right ?? left
    const op = right !== null ? e.op : flip[e.op]
    if (!name || value === null || value < 0n) return out
    const k = { value }
    const holds = truth ? op : ({ '<': '>=', '<=': '>', '>': '<=', '>=': '<', '==': '!=', '!=': '==' } as Record<string, string>)[op]
    if (holds === '<' && k.value > 0n) add(name, k.value)
    else if (holds === '<=' || holds === '==') add(name, k.value + 1n)
    return out
  }

  // Bounds that hold after each of these conditions was false.
  private boundsAfterAllFalse(conds: AST.Expr[]): Map<string, bigint> {
    const out = new Map<string, bigint>()
    for (const c of conds) {
      for (const [k, v] of this.boundsFrom(c, false)) {
        const prev = out.get(k)
        if (prev === undefined || v < prev) out.set(k, v)
      }
    }
    return out
  }

  // === Nested functions (reference 3.4) ===

  // The function being checked, if any
  private get frame(): FuncFrame | null {
    return this.frames.at(-1) ?? null
  }

  // Checks `check` as the body of a function (module function, instance,
  // test, function of a test or nested function)
  private inFrame<T>(frame: Omit<FuncFrame, 'depth' | 'parent' | 'inTest'> & { inTest?: boolean }, nestedIn: boolean, check: () => T): T {
    const parent = nestedIn ? this.frame : null
    const made: FuncFrame = { ...frame, parent, depth: parent ? parent.depth + 1 : 0, inTest: frame.inTest ?? parent?.inTest ?? false }
    this.frames.push(made)
    try {
      return check()
    } finally {
      this.frames.pop()
    }
  }

  // A variable of the function being checked: `same` is the variable it is
  // (a result named like a parameter is that parameter)
  private registerVar(sym: Symbol, name: string, at: number, same?: Symbol): void {
    const frame = this.frame
    if (!frame || (sym.kind !== 'local' && sym.kind !== 'param' && sym.kind !== 'return')) return
    const shared = same && this.varInfo.get(same)
    const info: VarInfo = shared ?? { v: { id: nextVarId++, name, type: sym.type }, frame, at }
    this.varInfo.set(sym, info)
    this.varById.set(info.v.id, info)
    this.varAt.set(at, sym)
    if (at < INSTANCE_STRIDE && !this.varFrames.has(at)) this.varFrames.set(at, info.frame.shownPath)
  }

  // Where a function's name is written: after `func`
  private funcNameAt(decl: AST.FuncDecl): number {
    const source = this.source
    const base = decl.span.start % INSTANCE_STRIDE
    const shift = decl.span.start - base
    // Where the parser saw the name, at the instance's offsets in an instance
    if (decl.ident && decl.identSpan) return shift + (decl.identSpan.start % INSTANCE_STRIDE)
    if (source && decl.ident) {
      const found = /^func\s+/.exec(source.slice(base, base + 200))
      if (found && source.startsWith(decl.ident, base + found[0].length)) return shift + base + found[0].length
    }
    return decl.ident ? Math.max(decl.span.start, decl.signature.span.start - decl.ident.length) : decl.span.start
  }

  private ownNames(frame: FuncFrame): Map<string, OwnName[]> {
    frame.ownNames ??= ownNamesOf(frame.signature, frame.body, frame.owner.span, (d) => this.funcNameAt(d))
    return frame.ownNames
  }

  // Where a nested function of the function being checked, of this name, is
  // declared before `at`: then a variable declared at `at` cannot have the
  // name (N8). What is given is the name's first declaration in the function.
  // One refused its name leaves the name with what had it, as if it were not
  // there: a later declaration is told what it would be told without it.
  private nestedNamedBefore(name: string, at: number): OwnName | undefined {
    const frame = this.frame
    if (!frame) return undefined
    const own = this.ownNames(frame).get(name) ?? []
    return own.some((e) => e.func !== null && e.at < at && !this.refusedNested.has(e.func)) ? firstOwnBefore(own, at) : undefined
  }

  // The nested functions refused their names (see declareNested)
  private readonly refusedNested = new WeakSet<AST.FuncDecl>()

  // `first`: the name's first declaration in the function, whose place the
  // message says (see ownFirst)
  private ownNameError(name: string, frame: FuncFrame, first: OwnName): string {
    const whole = frame.kind === 'test' ? 'test' : 'function'
    return `'${name}' is already declared in ${frame.shown}: a nested function's name is its own in the whole ${whole} that declares it${this.ownFirst(name, first)}`
  }

  // Where the first declaration of a name is, said after a refusal by the
  // function's own declaration of it (ownNameError): that declaration's
  // place, or, where it was refused in turn, the place its refusal said, so
  // that an import or a function of the module that had the name is told
  private ownFirst(name: string, first: OwnName): string {
    const sym = first.func ? this.nestedFuncs.get(first.func)?.sym : this.varAt.get(first.at)
    return sym ? this.declaredFirst(name, sym) : this.firstDeclared(first.at)
  }

  // A declaration refused by the function's own declaration of its name,
  // which is not in scope where it stands: a later clash with the name, with
  // it in scope, is told the place of that first declaration (3.3)
  private pinFirst(sym: Symbol, name: string, first: OwnName): void {
    this.firstText.set(sym, this.ownFirst(name, first))
  }

  // What a nested function's name cannot be the name of, as N7's messages
  // say it; null for a name it can take
  private declarationKind(sym: Symbol, name: string): string | null {
    if (sym.kind === 'func' && sym.nested) return 'a nested function in scope'
    // A global another source module gives is an import too, as the host's
    // is, and as takenByAnother says
    if (sym.kind === 'global' && (sym.fromHost || this.importedGlobalSyms.has(sym))) return 'an import'
    const taken = takenName(sym)
    if (taken) return taken
    // A test's import from another module is an import too (testOrigins)
    if (sym.kind === 'func') return sym.host || this.origins.has(name) || this.testOrigins.has(sym) ? 'an import' : 'a function of the module'
    if (sym.kind === 'generic') return 'a generic function'
    return null
  }

  // What a nested function's own variables cannot be named like, where it is
  // declared (N9): a variable of a function around it, a nested function, a
  // comptime parameter of the instance it is in
  private capturableKind(sym: Symbol): string | null {
    // A nested function refused its name leaves the name with what had it:
    // an import or a function of the module, which a parameter may hide, or
    // the nested function declared first
    const first = this.firstOf(sym)
    if (first !== sym && sym.kind === 'func' && sym.nested) return this.capturableKind(first)
    if (sym.kind === 'func' && sym.nested) return 'a nested function in scope'
    // A variable whose declaration was refused is what the first of its
    // name is (see firstOf)
    if (this.varInfo.has(sym) || (sym.kind === 'func' && sym.alias) || (sym.kind === 'def' && sym.valueParam)) return takenName(this.firstOf(sym))
    return null
  }

  // The variables a nested function captures and writes, and the uses of
  // each in its body, computed where it is declared (N13): the variables seen
  // there that its body names, and the captures of the nested functions and
  // comptime function parameters seen there that it calls or gives.
  private captureSets(decl: AST.FuncDecl): CaptureSets & { named: Map<number, number[]>; hidden: Set<number> } {
    const uses = this.captureUses(decl)
    return { ...this.orderCaptures(uses), named: uses.named }
  }

  // What a nested function's body uses by itself (see captureSets): the
  // variables it names and assigns, and the capture sets of the functions
  // it calls or gives, which may still grow where it is one of a block's
  // nested functions (see declareGroup)
  private captureUses(decl: AST.FuncDecl): CaptureUses {
    const names = namesInBody(decl.body)
    // A name the function declares itself, where that declaration is seen,
    // is not one of the scope around it (a function of a test whose
    // parameter is named like a variable of the test, N36)
    const free = freeNamesOf(decl)
    const used = new Map<number, CapturedVar>()
    const named = new Map<number, number[]>()
    const written = new Set<number>()
    const called: CaptureSets[] = []
    for (const name of names.values.keys()) {
      const offsets = free.get(name)
      if (!offsets) continue
      const sym = this.lookup(name)
      if (!sym) continue
      const info = this.varInfo.get(sym)
      if (info) {
        used.set(info.v.id, info.v)
        named.set(info.v.id, offsets)
      } else if (sym.kind === 'func' && sym.sets) {
        called.push(sym.sets)
      }
    }
    for (const name of names.methods) {
      if (!free.has(name)) continue
      const sym = this.lookup(name)
      if (sym?.kind === 'func' && sym.sets) called.push(sym.sets)
    }
    for (const { root, target } of names.targets) {
      if (!free.has(root)) continue
      const sym = this.lookup(root)
      const info = sym && this.varInfo.get(sym)
      if (info && (target === null || assignsItsRoot(target, info.v.type))) written.add(info.v.id)
    }
    return { used, named, written, called }
  }

  // What a function captures and writes: what its body uses, and what the
  // functions it calls or gives capture and write as they stand now. In
  // order: the variables of its own functions, outer first and each in the
  // order its text declares them, then those an instance's comptime function
  // parameters bring, in the instance's order.
  private orderCaptures(uses: CaptureUses): CaptureSets & { hidden: Set<number> } {
    const used = new Map(uses.used)
    const written = new Set(uses.written)
    for (const sets of uses.called) {
      for (const v of sets.captures) if (!used.has(v.id)) used.set(v.id, v)
      for (const v of sets.writes) written.add(v.id)
    }
    const chain = new Set<FuncFrame>()
    for (let f = this.frame; f; f = f.parent) chain.add(f)
    const hiddenOrder = this.frame ? [...chain].at(-1)?.instance?.hidden.captures ?? [] : []
    const hidden = new Set<number>()
    const key = (v: CapturedVar): [number, number] => {
      const info = this.varById.get(v.id)
      if (info && chain.has(info.frame)) return [info.frame.depth, info.at]
      hidden.add(v.id)
      return [Number.MAX_SAFE_INTEGER, hiddenOrder.findIndex((h) => h.id === v.id)]
    }
    const keyed = [...used.values()].map((v) => ({ v, k: key(v) }))
    keyed.sort((a, b) => a.k[0] - b.k[0] || a.k[1] - b.k[1])
    const captures = keyed.map(({ v }) => v)
    return { captures, writes: captures.filter((v) => written.has(v.id)), hidden }
  }

  // Declares the nested functions of a block where the first of them stands
  // (N5): each is seen from there to the end of the block, so they call each
  // other in any order. Each captures and writes what its body uses and what
  // the functions it calls capture and write, through any chain of calls,
  // itself included: the least sets that hold that, reached by growing them
  // until none grows. All their bodies are checked there, with the variables
  // and narrowings seen at the first of them; what the body of a later one is
  // told is said where that one stands (toldLater).
  private declareGroup(group: readonly AST.FuncDecl[]): void {
    const fresh = !this.nestedFuncs.has(group[0])
    // What a later one is told is kept for where it stands
    const told = (i: number, step: () => void) => {
      const errors = this.errors.length
      const warnings = this.warnings.length
      step()
      if (i === 0) return
      const kept = this.toldLater.get(group[i]) ?? { errors: [], warnings: [] }
      kept.errors.push(...this.errors.splice(errors))
      kept.warnings.push(...this.warnings.splice(warnings))
      this.toldLater.set(group[i], kept)
    }
    const members: NestedFunc[] = []
    for (const [i, decl] of group.entries()) told(i, () => members.push(this.declareNested(decl, { captures: [], writes: [], hidden: new Set() }, group[0])))
    if (fresh) {
      const uses = group.map((decl) => this.captureUses(decl))
      for (let grew = true; grew; ) {
        grew = false
        for (const [i, nested] of members.entries()) {
          const next = this.orderCaptures(uses[i])
          if (next.captures.length !== nested.captures.length || next.writes.length !== nested.writes.length) grew = true
          nested.captures = next.captures
          nested.writes = next.writes
          nested.hidden = next.hidden
        }
      }
      for (const [i, nested] of members.entries()) told(i, () => this.checkCaptureRegisters(nested))
    }
    for (const [i, nested] of members.entries()) told(i, () => this.checkFuncBody(nested.decl, nested))
  }

  // What the body of a nested function after the first of its block was
  // told, checked where the first stands (declareGroup), to be said where it
  // stands, in the order of the source
  private readonly toldLater = new Map<AST.FuncDecl, { errors: TypeError[]; warnings: TypeError[] }>()

  // The nested functions declared directly in a block being checked, in
  // order, by each of them (see inBlock)
  private readonly groups = new WeakMap<AST.FuncDecl, readonly AST.FuncDecl[]>()

  // Its wasm function takes its parameters and the registers of what it
  // captures, and gives back its results and those of what it writes (N40)
  private checkCaptureRegisters(nested: NestedFunc): void {
    const { type, name, nameAt } = nested
    const memo = new Map<ResolvedType, number>()
    const count = (types: readonly ResolvedType[]) => types.reduce((a, t) => Math.min(a + (t === RECOVERY ? 0 : typeRegisters(t, memo)), Number.MAX_SAFE_INTEGER), 0)
    const params = count(type.params.map((p) => p.type))
    const results = count(type.returns.map((r) => r.type))
    const taken = params + count(nested.captures.map((v) => v.type))
    const given = results + count(nested.writes.map((v) => v.type))
    if (params <= MAX_PARAM_REGISTERS && taken > MAX_PARAM_REGISTERS) {
      this.error(nameAt, `the parameters are ${taken} registers with the variables '${name}' captures, more than the ${MAX_PARAM_REGISTERS} a wasm function takes — pass a large value by pointer`)
    }
    if (results <= MAX_RESULT_REGISTERS && given > MAX_RESULT_REGISTERS) {
      this.error(nameAt, `the results are ${given} registers with the variables '${name}' writes, more than the ${MAX_RESULT_REGISTERS} a wasm function gives back — give a large value back through a pointer`)
    }
  }

  // Declares a nested function in the scope being checked (N5 to N10, N13,
  // N40), once: met again (a block checked twice), it is the same function.
  private declareNested(decl: AST.FuncDecl, sets: CaptureSets & { hidden: Set<number> } = this.captureSets(decl), first = decl): NestedFunc {
    const known = this.nestedFuncs.get(decl)
    if (known) {
      if (!known.unbound) this.currentScope.symbols.set(known.name, known.sym)
      return known
    }
    const frame = this.frame as FuncFrame
    const name = decl.ident as string
    const nameAt = this.funcNameAt(decl)
    // Its name is new where it is declared (N7), and its own in its function (N8)
    const what = frame.inTest ? 'a function declared in a test' : 'a nested function'
    const existing = this.lookup(name)
    // A variable whose declaration was refused is what the first of its
    // name is (see firstOf)
    const kind = existing ? this.declarationKind(this.firstOf(existing), name) : null
    const own = (this.ownNames(frame).get(name) ?? []).filter((e) => e.func !== decl)
    const ownFirst = kind && existing ? undefined : firstOwnBefore(own, nameAt)
    if ((kind && existing) || ownFirst) this.refusedNested.add(decl)
    if (kind && existing) {
      this.error(nameAt, `'${name}' is already declared: ${what} cannot reuse the name of ${kind}${this.declaredFirst(name, existing)}`)
    } else if (ownFirst) {
      this.error(nameAt, this.ownNameError(name, frame, ownFirst))
    } else if (PRIMITIVE_NAMES.has(name)) {
      this.error(nameAt, primitiveNamed(name))
    } else if (!existing && BUILTIN_NAMES.has(name)) {
      this.warn(nameAt, `'${name}' replaces the builtin ${name} in the body of ${frame.shown}`)
    }
    // Its parameters and named results take no def's name, as a function
    // of the module's do not (3.4): the defs seen where it is declared, a
    // test's own included. In a generic's body that is said once, where the
    // generic is declared (skipGenericBody), and not in each instance.
    if (!this.currentInstance) for (const { at, message } of this.signatureNameErrors(decl)) this.error(at, message)
    const type = this.resolveSignature(decl.signature)
    const sym: Symbol & { kind: 'func' } = { kind: 'func', type }
    const nested: NestedFunc = {
      decl, name, path: `${frame.path}.${name}`, shown: `${frame.shownPath}.${name}`, type,
      captures: sets.captures, writes: sets.writes, hidden: sets.hidden, parent: frame.owner, nameAt, sym, first,
    }
    sym.nested = nested
    sym.sets = nested
    this.nestedFuncs.set(decl, nested)
    const siblings = this.nestedOf.get(frame.owner) ?? []
    siblings.push(decl)
    siblings.sort((a, b) => a.span.start - b.span.start)
    this.nestedOf.set(frame.owner, siblings)
    this.checkCaptureRegisters(nested)
    if (kind && existing?.kind !== 'func') {
      // The name stays what had it, which a later clash with the name, in
      // the function's own names, is told the place of (see ownFirst)
      nested.unbound = true
      this.clashed(sym, existing, true)
    } else {
      // Refused for a function's name, it is the name all the same, so that
      // its calls say nothing more; a later clash with the name is told the
      // place of the first declaration of it (see firstOf)
      if (kind) this.clashed(sym, existing, true)
      this.currentScope.symbols.set(name, sym)
    }
    if (ownFirst) this.pinFirst(sym, name, ownFirst)
    this.recordDefinition(name, nameAt, sym)
    return nested
  }

  // A `func` statement in a body (N1 to N4)
  private checkNestedDecl(decl: AST.FuncDecl | AST.TypeFuncDecl): void {
    const where = this.frame?.inTest ? 'a test' : 'a function'
    if (decl.kind === 'TypeFuncDecl') {
      this.error(decl.span.start, `a generic type is declared at module level, not inside ${where}`)
      // Known by name all the same, so that its uses say nothing more.
      if (!this.lookup(decl.ident)) this.currentScope.symbols.set(decl.ident, { kind: 'typefunc', decl, owner: this, cache: new Map(), valid: false })
      return
    }
    if (isGenericDecl(decl)) {
      this.error(decl.span.start, `a generic function is declared at module level, not inside ${where}`)
      if (decl.ident && !this.lookup(decl.ident)) this.currentScope.symbols.set(decl.ident, { kind: 'generic', decl, owner: this, instances: new Map(), valid: false })
      return
    }
    if (!decl.ident) {
      const body = this.frame?.kind === 'test' ? 'a test' : 'a function body'
      this.error(decl.span.start, `a function declared in ${body} needs a name: func name(x: T) -> R => ...`)
      return
    }
    // The first nested function of its block declares them all (N5); a
    // later one says where it stands what its body was told
    const group = this.groups.get(decl) ?? [decl]
    if (group[0] === decl) {
      this.declareGroup(group)
      return
    }
    const told = this.toldLater.get(decl)
    this.toldLater.delete(decl)
    for (const e of told?.errors ?? []) if (!this.errors.some((k) => k.offset === e.offset && k.message === e.message)) this.errors.push(e)
    for (const w of told?.warnings ?? []) if (!this.warnings.some((k) => k.offset === w.offset && k.message === w.message)) this.warnings.push(w)
  }

  // Checks the statements of a block in a scope of its own where it
  // declares nested functions, which are seen from the first of them to the
  // end of the block (N5). A `let` there goes to the block's own scope.
  private inBlock<T>(stmts: readonly AST.Statement[], check: () => T): T {
    // A block is a scope: a `let` in it is seen to the end of the block (3.3).
    const outer = this.currentScope
    const block: Scope = { parent: outer, symbols: new Map(), block: true }
    this.currentScope = block
    try {
      if (!stmts.some((st) => st.kind === 'FuncDecl' || st.kind === 'TypeFuncDecl')) return check()
      const group = nestedGroup(stmts)
      for (const decl of group) this.groups.set(decl, group)
      this.currentScope = { parent: block, symbols: new Map(), bindings: true }
      return check()
    } finally {
      this.currentScope = outer
      // Its variables, for a later use of one of their names to be told
      // where the one it meant was seen: kept by the function's scope (or
      // the test's), which every later use in the function is inside, and
      // which no nested function's use walks past to
      const keeper = this.keeperOf(outer)
      const ended = keeper.ended ?? new Map<string, number>()
      for (const [name, sym] of block.symbols) {
        const at = this.letAt.get(sym)
        if (at !== undefined) ended.set(name, at)
        blockWork.ended++
      }
      if (ended.size > 0) keeper.ended = ended
    }
  }

  // The scope that keeps the ended variables of the blocks in `scope`: the
  // function's (or the test's) around it, or the outermost one below the
  // module's. Remembered by each scope walked past, so that the blocks of a
  // function walk each scope once, however deep they nest.
  private keeperOf(scope: Scope): Scope {
    const path: Scope[] = []
    let s = scope
    while (!s.func && !s.keeper && s.parent && s.parent !== this.moduleScope) {
      path.push(s)
      s = s.parent
      blockWork.walked++
    }
    const keeper = s.func ? s : (s.keeper ?? s)
    for (const p of path) p.keeper = keeper
    return keeper
  }

  // Whether some code assigns the variable `name` (N18): as the root of an
  // assignment target that assigns its root or as a name in a set pattern,
  // anywhere in it, the bodies of the functions declared in it included; or
  // by naming, as a callee, a method or an argument, a nested function or a
  // comptime function parameter seen here that writes the variable.
  private assignsIn(region: unknown, name: string, sym: Symbol): boolean {
    const here = this.writesHere(name, sym)
    const walk = (node: unknown): boolean => {
      if (Array.isArray(node)) return node.some(walk)
      if (!node || typeof node !== 'object') return false
      if (here(node)) return true
      for (const child of codeEntries(node)) if (walk(child)) return true
      return false
    }
    return walk(region)
  }

  // Whether a node itself, not one inside it, assigns the variable `name`
  // (see assignsIn)
  private writesHere(name: string, sym: Symbol): (node: object) => boolean {
    const id = this.varInfo.get(sym)?.v.id
    const type = sym.kind === 'local' || sym.kind === 'param' || sym.kind === 'return' ? sym.type : null
    const writes = (callee: string): boolean => {
      if (id === undefined) return false
      const g = this.lookup(callee)
      return g?.kind === 'func' && !!g.sets?.writes.some((w) => w.id === id)
    }
    return (node) => {
      const n = node as { kind?: string }
      if (n.kind === 'AssignmentStmt') {
        const target = (node as AST.AssignmentStmt).target
        return targetRoot(target)?.name === name && !!type && assignsItsRoot(target, type)
      }
      if (n.kind === 'SetStmt') return setPatternNames((node as AST.SetStmt).pattern).some((p) => p.name === name)
      if (n.kind !== 'CallExpr') return false
      const call = node as AST.CallExpr
      if (call.callee.kind === 'IdentExpr' && writes(call.callee.name)) return true
      if (call.callee.kind === 'MemberExpr' && call.callee.member.kind === 'field' && writes(call.callee.member.name)) return true
      return call.args.some((arg) => arg.value?.kind === 'IdentExpr' && writes(arg.value.name))
    }
  }

  // Where region first assigns a variable, in the order of the source: the
  // end of an assignment, of a `set` or of a call that writes it (its value
  // and arguments are read before), the start of a loop that assigns it
  // anywhere (a later pass reads what an earlier one wrote), and the first
  // of a block's nested functions where one of them writes it (any of them
  // can be called from there). Infinity where nothing assigns it.
  private firstWrite(region: unknown, name: string, sym: Symbol): number {
    let cut = Infinity
    const at = (offset: number) => { if (offset < cut) cut = offset }
    const here = this.writesHere(name, sym)
    const walk = (node: unknown): void => {
      if (Array.isArray(node)) {
        const decls = node.filter((n) => (n as { kind?: string } | null)?.kind === 'FuncDecl') as AST.FuncDecl[]
        if (decls.some((d) => this.assignsIn(d, name, sym))) at(decls[0].span.start)
        for (const n of node) walk(n)
        return
      }
      if (!node || typeof node !== 'object') return
      const n = node as { kind?: string; span?: AST.Span }
      if (n.kind === 'FuncDecl') return
      if (n.kind === 'LoopStmt' || n.kind === 'WhileStmt' || n.kind === 'ForStmt') {
        if (this.assignsIn(node, name, sym)) at(n.span!.start)
        return
      }
      if (here(node)) at(n.span!.end)
      for (const child of codeEntries(node)) walk(child)
    }
    walk(region)
    return cut
  }

  // What a name nothing is known by is, where it is a nested function's or
  // a variable a nested function cannot see (N5, N11), or a group's (N36)
  private unseenName(name: string, at: number): string | null {
    for (let scope: Scope | null = this.currentScope; scope; scope = scope.parent) {
      if (scope.cut?.names.has(name)) {
        return `'${name}' is a variable of ${scope.cut.group}, whose statements are never run (12.3): a test nested in it cannot use it`
      }
    }
    for (let f = this.frame; f; f = f.parent) {
      const funcs = (this.ownNames(f).get(name) ?? []).filter((e) => e.func !== null)
      if (funcs.length === 0) continue
      const before = funcs.some((e) => e.from > at && at >= e.block.start && at < e.block.end)
      return before
        ? `'${name}' is used before its declaration: the nested functions of a block are seen from the first of them to the end of the block`
        : `'${name}' is seen only in the block it is declared in`
    }
    for (let child = this.frame, f = child?.parent ?? null; child && f; child = f, f = f.parent) {
      const first = child.nested?.first
      if (first === undefined) continue
      if ((this.ownNames(f).get(name) ?? []).some((e) => e.func === null && e.at > first.span.start)) {
        return `'${name}' is declared after '${first.ident}': the nested functions of a block use only the variables declared before the first of them`
      }
    }
    return null
  }

  lookup(name: string): Symbol | undefined {
    let scope: Scope | null = this.currentScope
    while (scope) {
      const sym = scope.symbols.get(name)
      if (sym) return sym
      scope = scope.parent
    }
    return undefined
  }

  // === Error Reporting ===

  // `values`: no type is meant, nor a generic type
  // A name like `name` that could have been meant there: for a type, a
  // type's or a generic type's; for a constant, no type's; and for any other
  // name, one of the same case, since the case tells a type or a variant
  // from a variable or a function (1.3).
  private findSimilar(name: string, wanted: 'name' | 'constant' | 'type' = 'name'): string | null {
    let best: string | null = null
    let bestDist = 3
    const isType = (sym: Symbol) => sym.kind === 'type' || sym.kind === 'typefunc'
    const capital = (n: string) => /^%?[A-Z]/.test(n)
    const meant = (sym: Symbol, candidate: string) => wanted === 'type' ? isType(sym)
      : capital(candidate) === capital(name) && (wanted === 'name' || !isType(sym))
    // What a look at an expression declares goes into a scope of its own,
    // which is no reason to suggest another name than the check will.
    // The scopes around it are a test's too, whose imports are named as
    // the module's are (below).
    let local: Scope | null = this.currentScope
    while (local?.parent && this.lookScopes.has(local)) local = local.parent
    for (; local && local !== this.moduleScope; local = local.parent) {
      for (const [known, sym] of local.symbols) {
        if (known.includes('$') || !meant(sym, known) || this.lookup(known) !== sym) continue
        const candidate = known.startsWith('%') ? known.slice(1) : known
        const dist = editDistance(name, candidate)
        if (dist < bestDist) {
          bestDist = dist
          best = candidate
        }
      }
    }
    for (const [known, sym] of this.moduleScope.symbols) {
      // Not a name that could have been meant: an instance's, the one a
      // function that shares its name is known by, another module's function
      // an instance calls, or one the code being checked cannot see. An
      // import that cannot be called is named as the import writes it, not
      // by the % the checker knows it by (callableName).
      if (known.includes('<') || known.includes(':') || known.includes('@') || !this.lookup(known) || !meant(sym, known)) continue
      const candidate = known.startsWith('%') ? known.slice(1) : known
      const dist = editDistance(name, candidate)
      if (dist < bestDist) {
        bestDist = dist
        best = candidate
      }
    }
    return best
  }

  // A generic type found wrong where it is declared, which a look takes back
  private invalid(sym: Symbol & { kind: 'typefunc' }): void {
    if (sym.valid) {
      marked(() => {
        sym.valid = true
      })
    }
    sym.valid = false
  }

  error(offset: number, message: string, notes?: NonNullable<TypeError['notes']>): void {
    this.errorsReported++
    // In the body of a generic type, an error of the application being made
    const applying = offset < INSTANCE_STRIDE ? this.applyStack.at(-1) : undefined
    if (applying) {
      this.applyError ??= { offset, message }
      message = `${message}, in ${applying.shown}`
      const uses = applying.from.map((use) => ({ offset: use.offset, message: 'required from', ...(use.in === this || !use.in.filePath ? {} : { path: use.in.filePath }) }))
      notes = [...(notes ?? []), ...uses]
    }
    const error = this.atSource(offset, message, notes)
    // One error for one mistake, also where a name nothing declares is met
    // again once a name like it is declared, and a hint comes with it.
    const said = withoutHint(error.message)
    if (!this.errors.some((e) => e.offset === error.offset && withoutHint(e.message) === said)) {
      this.errors.push(error)
      marked(() => {
        const at = this.errors.indexOf(error)
        if (at >= 0) this.errors.splice(at, 1)
      })
    }
    const inst = offset >= INSTANCE_STRIDE ? this.instances[Math.floor(offset / INSTANCE_STRIDE) - 1] : undefined
    if (inst) this.errorsIn.set(error, { inst, message })
  }

  // The errors of instances, with the instance and the message as it was
  // reported (see reportToRequesters)
  private errorsIn = new WeakMap<TypeError, { inst: Instance; message: string }>()

  // The instances this module's ordinary code asked for, at the first call
  // of each (see reportToRequesters)
  private asked = new Map<Instance, { at: number; told: boolean }>()

  // The first error an instance of this module's has, as it was reported
  private errorOf(inst: Instance): { error: TypeError; message: string } | undefined {
    for (const error of this.errors) {
      const found = this.errorsIn.get(error)
      if (found?.inst === inst) return { error, message: found.message }
    }
    return undefined
  }

  // An error in an instance is listed with the module that declares the
  // generic, where it is, with the calls that led there as notes. Where the
  // call of ordinary code that the chain started from is in another module,
  // that module is told too, once, at its call: its own errors are what its
  // author reads first, and the instance is there because of that call. It
  // is told the first error of the instance it asked for or of one that
  // instance's body asks for, however deep, and nothing is said at the calls
  // between. Done once the instances are checked, with what they report then:
  // an error can be taken back for a better one (see notAccepted).
  reportToRequesters(): void {
    for (const [asked, request] of this.asked) {
      if (request.told) continue
      const seen = new Set<Instance>([asked])
      const queue = [asked]
      let found: { inst: Instance; error: TypeError; message: string } | undefined
      for (let inst = queue.shift(); inst && !found; inst = queue.shift()) {
        const error = inst.owner.errorOf(inst)
        if (error) found = { inst, ...error }
        for (const next of inst.requests) {
          if (seen.has(next)) continue
          seen.add(next)
          queue.push(next)
        }
      }
      // The instances are all checked by now, and what they report is final.
      request.told = true
      if (!found) continue
      const owner = found.inst.owner
      if (owner === this) continue
      const file = owner.filePath && this.shownFile(owner.filePath)
      const where = owner.source && file ? ` (${file}:${lineAndColumn(owner.source, found.error.offset)})` : ''
      const inner = found.inst === asked ? '' : `, in ${found.inst.label}`
      this.error(request.at, `${asked.label} cannot be instantiated: ${inFile(found.message, file)}${inner}${where}`)
    }
  }

  warn(offset: number, message: string, notes?: NonNullable<TypeError['notes']>): void {
    const warning = this.atSource(offset, message, notes)
    if (!this.warnings.some((w) => w.offset === warning.offset && w.message === warning.message)) {
      this.warnings.push(warning)
    }
  }

  // === Reference Tracking ===

  findIdentOffset(declStart: number, keyword: string): number | null {
    if (!this.source) return null
    let i = declStart + keyword.length
    while (i < this.source.length && /\s/.test(this.source[i])) i++
    return i
  }

  // A def or data is a name of the module by name, also one a test
  // declares, as it always was. In a test it is the test's, and its uses
  // find it by its symbol (see recordReference).
  private recordDeclared(name: string, offset: number, sym: Symbol): void {
    // A test's is its own: by name it would take the module's place of the
    // name, and the uses of the module's by code after the test with it
    if (this.currentScope !== this.moduleScope) this.recordDefinition(name, offset, sym)
    else this.recordDefinition(name, offset)
  }

  // Where a name is defined. A name of the module has one place, by name
  // (symbolDefOffsets). A name a function or a test declares for itself (a
  // parameter, a local, a loop variable, the binding of an if let) is given
  // with its symbol, and is defined where that symbol was bound: one function
  // can bind a name twice, in blocks side by side, and two functions the same
  // name, and by name each of them would be the last one, and a parameter
  // would take over a global it is spelled like.
  recordDefinition(name: string, offset: number, local?: Symbol): void {
    if (local) this.declaredAt.set(local, offset)
    if (offset >= INSTANCE_STRIDE) {
      // An instance's parameters and locals are copies of the generic's. The
      // first instance stands for the generic where the editor asks what a
      // name in its body is: its definitions are recorded at their place in
      // the generic's source. The copies in other instances would only repeat
      // them, and the instance itself is none of the module's names.
      const inst = this.currentInstance
      if (!local || !inst?.first || Math.floor(offset / INSTANCE_STRIDE) !== inst.index) return
      offset %= INSTANCE_STRIDE
    }
    if (local) this.localDefs.set(local, offset)
    else this.symbolDefOffsets.set(name, offset)
    // The uses of a type met before it was declared
    const before = local ? undefined : this.typeUsesBefore.get(name)
    this.references.set(offset, before ?? [])
    if (before) {
      for (const use of before) this.symbolRefs.set(use, offset)
      this.typeUsesBefore.delete(name)
    }
  }

  // A field of a struct written in the source (a type's, a function's results,
  // a literal's own): where its name is written goes with it.
  private declaredField(f: AST.Field, type: ResolvedType): ResolvedField {
    return f.ident ? this.declaredFieldAt(f.ident, type, f.identSpan?.start ?? f.span.start) : field(null, type)
  }

  private declaredFieldAt(name: string, type: ResolvedType, offset: number): ResolvedField {
    const at = this.fieldDecls.get(offset) ?? { file: this.filePath ?? '', offset: offset % INSTANCE_STRIDE }
    this.fieldDecls.set(offset, at)
    return { name, type, at }
  }

  // A field named where its name is written at `offset`: a use of it, unless
  // the field is one no source declares
  private usedField(f: ResolvedField, offset: number): ResolvedField {
    if (f.at) this.fieldUses.set(offset, f.at)
    return f
  }

  // Where the module names each field, at its places in the module's source:
  // a use where it is one (a literal given for a struct is no declaration of
  // its own), each field an instance's use names once.
  fieldNames(): TypeCheckResult['fieldNames'] {
    const own = this.filePath ?? ''
    const named = new Map<number, Map<string, { file: string | null; offset: number }>>()
    const add = (offset: number, at: FieldPlace) => {
      const place = offset % INSTANCE_STRIDE
      const fields = named.get(place) ?? new Map()
      fields.set(`${at.file}\n${at.offset}`, { file: at.file === own ? null : at.file, offset: at.offset })
      named.set(place, fields)
    }
    for (const [offset, at] of this.fieldUses) add(offset, at)
    const used = new Set([...this.fieldUses.keys()].map((offset) => offset % INSTANCE_STRIDE))
    for (const [offset, at] of this.fieldDecls) if (!used.has(offset % INSTANCE_STRIDE)) add(offset, at)
    return new Map([...named].map(([offset, fields]) => [offset, [...fields.values()]]))
  }

  // Record a use of a name: of what the name means where it is used, a
  // parameter or local in scope or else the module's name. `scoped` is false
  // for a type's name, which is the module's whatever is in scope.
  recordReference(name: string, refOffset: number, scoped = true): void {
    const module = this.moduleScope.symbols.get(name)
    const sym = scoped ? this.lookup(name) : module
    // From an instance, a use is recorded at its place in the generic's
    // source: of a module-level name always (a helper that only generic
    // bodies call is used), of the instance's own names for the first
    // instance only, which is the one whose definitions are held. A name
    // that is not the module's and has no place recorded has no uses either.
    const defOffset = sym === module ? this.symbolDefOffsets.get(name) : sym && this.localDefs.get(sym)
    const instance = refOffset >= INSTANCE_STRIDE ? this.instances[Math.floor(refOffset / INSTANCE_STRIDE) - 1] : undefined
    refOffset %= INSTANCE_STRIDE
    if (defOffset !== undefined) {
      if (instance && sym === module) this.madeInInstances.add(`${defOffset}:${refOffset}`)
      const refs = this.references.get(defOffset)
      if (refs && !refs.includes(refOffset)) {
        refs.push(refOffset)
      }
      // A call in a generic's body may mean one function of a name in one
      // instance and another in the next: the use is the one the first
      // instance means, as everything else in the body is shown.
      if (!instance || instance.first || !this.firstUses.has(refOffset)) this.symbolRefs.set(refOffset, defOffset)
      if (instance?.first) this.firstUses.add(refOffset)
    } else if (!scoped && !instance && this.pendingTypeNames.has(name)) {
      // A type named before it is declared (in its own body, or in a type
      // declared above it) is used there all the same.
      const uses = this.typeUsesBefore.get(name) ?? []
      if (!uses.includes(refOffset)) uses.push(refOffset)
      this.typeUsesBefore.set(name, uses)
    }
  }
}

// The names inferBuiltin answers to. What is asked of a name before a call
// of it is inferred (whether x.sqrt() can be the call sqrt(x)) is asked here.
export const BUILTIN_NAMES: ReadonlySet<string> = new Set([
  'memcpy',
  'sqrt', 'ceil', 'floor', 'trunc', 'nearest', 'copysign',
  'min', 'max', 'abs',
  'clz', 'ctz', 'popcnt',
  'sizeof', 'mul_hi',
])

// === Generics helpers ===

// A generic function or type has no type until it is given its comptime
// arguments.
function typeOfSymbol(sym: Symbol | undefined): ResolvedType | undefined {
  return sym && sym.kind !== 'generic' && sym.kind !== 'typefunc' ? sym.type : undefined
}

// A signature is generic when a parameter is comptime, or is of type `type`
// (which only a comptime parameter can be; the checker says so).
function isGenericSignature(signature: AST.FuncSignature): boolean {
  const input = signature.input
  return input.kind === 'CompositeType' && input.fields.some((f) => f.comptime || f.type.kind === 'TypeType')
}

export function isGenericDecl(decl: AST.FuncDecl): boolean {
  return isGenericSignature(decl.signature)
}

function genericParams(decl: AST.FuncDecl): AST.Field[] {
  return (decl.signature.input as AST.CompositeType).fields
}

function isTypeParam(param: AST.Field): boolean {
  return param.comptime === true && param.type.kind === 'TypeType'
}

// The comptime parameters of an integer type, `comptime n: u32`, as the
// checker found them where their generic is declared (comptimeParamProblem)
const VALUE_PARAMS = new WeakSet<AST.Field>()

function isValueParam(param: AST.Field): boolean {
  return param.comptime === true && VALUE_PARAMS.has(param)
}

// A comptime parameter whose argument a call can leave out, to be found from
// the other arguments: a type or a number. A comptime function parameter is
// always written.
function isInferable(param: AST.Field): boolean {
  return isTypeParam(param) || isValueParam(param)
}

const INTEGER_NAMES: ReadonlySet<string> = new Set(['i8', 'i16', 'i32', 'i64', 'i128', 'i256', 'i512', 'u8', 'u16', 'u32', 'u64', 'u128', 'u256', 'u512'])

// How a message names the comptime arguments of a call: `the type
// argument`, `its value arguments`, `the comptime arguments` (both kinds).
function comptimeArgsText(types: number, values: number, det: string): string {
  if (values === 0) return `${det} type argument${types === 1 ? '' : 's'}`
  if (types === 0) return `${det} value argument${values === 1 ? '' : 's'}`
  return `${det} comptime arguments`
}

// Where a parameter's declared type uses a value parameter: in a length that
// is its name alone (which decides it), in other arithmetic, or in a bound;
// `applied` where that is inside a generic type, seen through.
interface LengthUse { alone: boolean; length: AST.Expr | null; applied: AST.TypeApply | null }
function lengthUses(type: AST.Type, name: string, expand?: ExpandTypeApply, applied: AST.TypeApply | null = null, expanding: readonly string[] = []): LengthUse[] {
  const uses = (e: AST.Expr | undefined) => e !== undefined && unknownNames(e).some((n) => n.name === name)
  const inner = (t: AST.Type) => lengthUses(t, name, expand, applied, expanding)
  switch (type.kind) {
    case 'IndexedType': {
      const own: LengthUse[] = uses(type.length) ? [{ alone: lengthName(type) === name, length: lengthName(type) === name ? null : type.length ?? null, applied }] : []
      return [...own, ...inner(type.element)]
    }
    case 'PrimitiveType':
      return uses(type.bound) ? [{ alone: false, length: null, applied }] : []
    case 'PointerType':
      return inner(type.pointee)
    case 'CompositeType':
      return type.fields.flatMap((f) => inner(f.type))
    case 'FuncType':
      return [...inner(type.input), ...inner(type.output)]
    case 'TypeApply': {
      const text = typeText(type)
      const body = expanding.includes(text) ? null : expand?.(type)
      if (body) return lengthUses(body, name, expand, applied ?? type, [...expanding, text])
      return type.args.some((a) => (a.kind === 'ValueArg' ? uses(a.value) : inner(a).length > 0)) ? [{ alone: false, length: null, applied: applied ?? type }] : []
    }
    default:
      return []
  }
}

// The number of elements an array literal has, or null for anything else
function literalCount(expr: AST.Expr, evaluate: (e: AST.Expr) => ComptimeValue | null): bigint | null {
  if (expr.kind === 'ArrayExpr' && !expr.template) return BigInt(expr.elements.length)
  if (expr.kind !== 'RepeatExpr') return null
  const count = evaluate(expr.count)
  return count?.kind === 'int' ? count.value : null
}

// A type with no length in it where a length decides a value parameter: a
// slice, a many-pointer, a framed array
function hasNoLength(type: ResolvedType): boolean {
  const u = unwrap(type)
  if (u.kind === 'slice') return true
  const arr = u.kind === 'array' ? u : pointeeArray(u)
  return arr !== null && (arr.sizes === null || arr.sizes.some((s) => typeof s !== 'number'))
}

function lowerFirst(name: string): string {
  return name.charAt(0).toLowerCase() + name.slice(1)
}

// Where the receiver of a method call stands among the arguments of the call
// it is written for: it is the first argument that is not a comptime one.
// With every type parameter written, v.push(u32, 7), those come before it as
// they do in push(u32, v, 7); a comptime function parameter is written in
// either form.
function receiverSlot(decl: AST.FuncDecl, argCount: number): number {
  const params = genericParams(decl)
  const written = argCount === params.length ? params : params.filter((p) => !isInferable(p))
  return Math.max(0, written.findIndex((p) => !p.comptime))
}

// Whether `x.name` is a member of a value of this type, as inferMember finds
// one: a field of a struct, also through one pointer, or what a slice, an
// array or a pointer to one has built in.
function hasMember(type: ResolvedType, name: string): boolean {
  const u = unwrap(type)
  const struct = u.kind === 'pointer' ? unwrap(u.pointee) : u
  if (struct.kind === 'tuple' && struct.fields.some((f) => f.name === name)) return true
  const held = type.kind === 'pointer' ? type.pointee : type
  if (held.kind === 'slice') return name === 'ptr' || name === 'len' || name === 'wid'
  // A many-pointer has no length: `len` is no member of it.
  return held.kind === 'array' && (name === 'ptr' || name === 'wid' || (name === 'len' && held.sizes !== null))
}

// A call argument read as a type, by its syntax alone: what could be written
// after a colon. Forms that only a type can have are already a TypeExpr; the
// rest are expressions that are also types (u32, (i32, i32)). Null for
// anything else: a variable, a literal, ().
// An expression written out from the syntax tree, for a message: the usual
// forms only (names, members, indexing, calls, parentheses and decimal
// integers), null for anything else.
// A cast as the syntax tree has it, in the parentheses it is written in:
// what is said of one where the module's text is not known.
function castText(e: AST.Expr): string | null {
  const grouped = groupedExpr(e)
  if (grouped) {
    const inner = castText(grouped)
    return inner === null ? null : `(${inner})`
  }
  if (e.kind !== 'CastExpr') return exprText(e)
  const inner = exprText(e.expr)
  return inner === null ? null : `${inner} as ${typeText(e.type)}`
}

function exprText(expr: AST.Expr): string | null {
  const all = (parts: (string | null)[]) => (parts.every((p) => p !== null) ? parts.join('') : null)
  switch (expr.kind) {
    case 'IdentExpr':
      return expr.name
    case 'LiteralExpr':
      return expr.value.kind === 'int' && expr.value.radix === 10 ? String(expr.value.value) : null
    case 'GroupExpr':
    case 'TupleExpr': {
      const inner = groupedExpr(expr)
      return inner === null ? null : all(['(', exprText(inner), ')'])
    }
    case 'IndexExpr':
      return all([exprText(expr.object), '[', exprText(expr.index), ']'])
    case 'MemberExpr': {
      const m = expr.member
      const member =
        m.kind === 'field' ? m.name : m.kind === 'index' ? String(m.value) : m.kind === 'deref' ? '*' : m.type.kind === 'TypeRef' ? m.type.name : null
      return all([exprText(expr.object), '.', member])
    }
    case 'CallExpr': {
      const args = expr.args.map((a) => (a.value === null ? `${a.name}:` : all([a.name === null ? '' : `${a.name}: `, exprText(a.value)])))
      return all([exprText(expr.callee), '(', ...args.flatMap((a, i) => (i === 0 ? [a] : [', ', a])), ')'])
    }
    default:
      return null
  }
}

// `apply`: how a call whose callee is a generic type in scope is read, by
// that generic type's parameters (see typeApplied); undefined where the
// callee is none, and the call is read by its syntax as below.
type ApplyOf = (call: AST.CallExpr) => AST.Type | null | undefined
// A length, a bound or a value argument as written, for a message: what
// exprText writes, and arithmetic.
function lengthText(expr: AST.Expr): string {
  switch (expr.kind) {
    case 'LiteralExpr':
      return expr.value.kind === 'int' ? String(expr.value.value) : exprText(expr) ?? '...'
    case 'BinaryExpr':
      return `${lengthText(expr.left)} ${expr.op} ${lengthText(expr.right)}`
    case 'UnaryExpr':
      return `${expr.op}${lengthText(expr.operand)}`
    case 'GroupExpr':
    case 'TupleExpr': {
      const inner = groupedExpr(expr)
      return inner ? `(${lengthText(inner)})` : exprText(expr) ?? '...'
    }
    case 'SizeofExpr':
      return `sizeof(${typeText(expr.type)})`
    case 'AnnotationExpr':
      return `${lengthText(expr.expr)}:${typeText(expr.type)}`
    default:
      return exprText(expr) ?? '...'
  }
}

// A capitalised name is read as a type unless it is a variant (`isVariant`,
// looked up where the argument is written): a type's, an enum's, a host
// type's, a type parameter's, or one that names nothing, which is then an
// unknown type where it is resolved.
function typeOfArg(expr: AST.Expr, apply?: ApplyOf, isVariant?: (name: string) => boolean): AST.Type | null {
  switch (expr.kind) {
    case 'TypeExpr':
      return expr.type
    case 'IdentExpr':
      if (/^[A-Z]/.test(expr.name)) {
        return isVariant?.(expr.name) ? null : { kind: 'TypeRef', name: expr.name, span: expr.span }
      }
      return PRIMITIVE_NAMES.has(expr.name)
        ? { kind: 'PrimitiveType', name: expr.name as AST.PrimitiveType['name'], span: expr.span }
        : null
    case 'TupleExpr': {
      if (expr.elements.length === 0) return null
      // (u32) is u32, as a type in parentheses is anywhere.
      const only = expr.elements[0]
      if (expr.elements.length === 1 && !only.name) return only.value ? typeOfArg(only.value, apply, isVariant) : null
      const fields: AST.Field[] = []
      for (const el of expr.elements) {
        const type = el.value ? typeOfArg(el.value, apply, isVariant) : null
        if (!type) return null
        fields.push({ kind: 'Field', ident: el.name, type, span: el.span })
      }
      return { kind: 'CompositeType', fields, span: expr.span }
    }
    case 'CallExpr': {
      const applied = apply?.(expr)
      if (applied !== undefined) return applied
      // Vec(u32): a generic type applied, when every argument is a type.
      // A variant's constructor, Solid(Red), is a value.
      if (expr.callee.kind !== 'IdentExpr' || !/^[A-Z]/.test(expr.callee.name) || expr.args.length === 0) return null
      if (isVariant?.(expr.callee.name)) return null
      const args: AST.Type[] = []
      for (const arg of expr.args) {
        const type = arg.value && !arg.name ? typeOfArg(arg.value, apply, isVariant) : null
        if (!type) return null
        args.push(type)
      }
      return { kind: 'TypeApply', name: expr.callee.name, args, span: expr.span }
    }
    case 'GroupExpr': {
      // (at: Pt) parses as the name `at` given the type Pt, in parentheses:
      // as a type it is the struct of that one field, as (v: f64) is.
      const inner = expr.expr
      if (inner.kind !== 'AnnotationExpr' || inner.expr.kind !== 'IdentExpr') return null
      return { kind: 'CompositeType', fields: [{ kind: 'Field', ident: inner.expr.name, type: inner.type, span: inner.span }], span: expr.span }
    }
    default:
      return null
  }
}

// Every type name written under an AST node, at any depth, applied or not:
// Pt, Vec(T), and the Slot(K) inside Set(Slot(K)).
function typeUses(node: unknown, found: (AST.TypeRef | AST.TypeApply)[] = []): (AST.TypeRef | AST.TypeApply)[] {
  if (Array.isArray(node)) {
    for (const n of node) typeUses(n, found)
  } else if (node !== null && typeof node === 'object' && !(node instanceof Uint8Array)) {
    const n = node as { kind?: string }
    if (n.kind === 'TypeRef' || n.kind === 'TypeApply') found.push(n as AST.TypeRef | AST.TypeApply)
    for (const [key, value] of Object.entries(n)) if (key !== 'span') typeUses(value, found)
  }
  return found
}

// The applications among them: Vec(T), and the Slot(K) inside Set(Slot(K)).
function typeApplications(node: unknown): AST.TypeApply[] {
  return typeUses(node).filter((t): t is AST.TypeApply => t.kind === 'TypeApply')
}

// How a generic type is applied, for a message: Vec(T), Pair(A, B)
function typeFuncForm(decl: AST.TypeFuncDecl): string {
  return `${decl.ident}(${decl.params.map((p) => p.ident).join(', ')})`
}

// A type as it was written, for a message
export function typeText(type: AST.Type): string {
  switch (type.kind) {
    case 'PrimitiveType': {
      if (type.bound) {
        const text = lengthText(type.bound)
        return type.bound.kind === 'IdentExpr' || (type.bound.kind === 'LiteralExpr' && type.bound.value.kind === 'int') ? `${type.name}#${text}` : `${type.name}#(${text})`
      }
      return type.max !== undefined ? `${type.name}#${type.max}` : type.name
    }
    case 'TypeRef':
      return type.name
    case 'TypeApply':
      return `${type.name}(${type.args.map((a) => (a.kind === 'ValueArg' ? lengthText(a.value) : typeText(a))).join(', ')})`
    case 'BoundType':
      return typeToString(type.type)
    case 'PointerType':
      return `${type.optional ? '?' : ''}*${type.mutable ? 'mut ' : ''}${typeText(type.pointee)}`
    case 'IndexedType': {
      const size = type.manyPointer ? '*' : type.size === null ? '' : Array.isArray(type.size) ? type.size.join('x') : type.size === 'inferred' ? '_'
        : type.size === 'expr' ? lengthText(type.length as AST.Expr) : `${type.size}`
      // Its framing too: *[!]u8 is a type of its own (2.5)
      const sizes = [...(size ? [size] : []), ...type.specifiers.map((s) => (s.kind === 'null' ? '!' : '?'))].join('x')
      return `${type.optional ? '?' : ''}[${sizes}]${type.mutable ? 'mut ' : ''}${typeText(type.element)}`
    }
    case 'CompositeType':
      return `(${type.fields.map((f) => (f.ident ? `${f.ident}: ` : '') + typeText(f.type)).join(', ')})`
    case 'FuncType':
      return `${typeText(type.input)} -> ${typeText(type.output)}`
    case 'ComptimeIntType':
      return `int(${type.value})`
    case 'ComptimeFloatType':
      return `float(${type.value})`
    case 'TypeType':
      return 'type'
    case 'HostType':
      return 'host'
    case 'OptionalType':
      return `?${typeText(type.type)}`
  }
}

// A type as it is shown (typeToString), from how it is written: one type in
// parentheses is that type, a function type is func(...) -> ..., and an
// array's framing is written, [!]T, [5x?]T. Where the instances of a
// generic's nested function differ, the generic's signature is shown so.
export function shownTypeText(type: AST.Type): string {
  const list = (t: AST.Type) => t.kind === 'CompositeType'
    ? `(${t.fields.map((f) => (f.ident ? `${f.ident}: ` : '') + shownTypeText(f.type)).join(', ')})`
    : `(${shownTypeText(t)})`
  switch (type.kind) {
    case 'CompositeType': {
      const inner = ungroupedType(type)
      return inner === type ? list(type) : shownTypeText(inner)
    }
    case 'FuncType': {
      const output = ungroupedType(type.output)
      return `func${list(type.input)}${output.kind === 'CompositeType' && output.fields.length === 0 ? '' : ` -> ${shownTypeText(output)}`}`
    }
    case 'TypeApply':
      return `${type.name}(${type.args.map((a) => (a.kind === 'ValueArg' ? lengthText(a.value) : shownTypeText(a))).join(', ')})`
    case 'PointerType':
      return `${type.optional ? '?' : ''}*${type.mutable ? 'mut ' : ''}${shownTypeText(type.pointee)}`
    case 'IndexedType': {
      const size = type.manyPointer ? '*' : type.size === null ? '' : Array.isArray(type.size) ? type.size.join('x') : type.size === 'inferred' ? '_'
        : type.size === 'expr' ? lengthText(type.length as AST.Expr) : `${type.size}`
      const sizes = [...(size ? [size] : []), ...type.specifiers.map((s) => (s.kind === 'null' ? '!' : '?'))].join('x')
      return `${type.optional ? '?' : ''}[${sizes}]${type.mutable ? 'mut ' : ''}${shownTypeText(type.element)}`
    }
    case 'OptionalType':
      return `?${shownTypeText(type.type)}`
    default:
      return typeText(type)
  }
}

// A function's type as a comptime function parameter declares it: the types
// of its parameters and results, without their names. Several results keep
// theirs, which are what makes them the fields of a struct.
function signatureText(type: FuncRT): string {
  const list = (fields: ResolvedField[], names: boolean) =>
    fields.map((f) => (names && f.name ? `${f.name}: ` : '') + typeToString(f.type)).join(', ')
  const results = type.returns.length === 1 ? typeToString(type.returns[0].type) : `(${list(type.returns, true)})`
  return `(${list(type.params, false)}) -> ${results}`
}

// Whether a function of the type `given` is what a comptime function
// parameter of the type `wanted` takes: the same type, the names of
// parameters and results aside, or one that differs only in how a struct
// result is written. `-> (sum: f64, n: u32)` lists as results the fields
// that `-> Acc(f64)` returns as one value; a call of either gives the same
// values, and what the first gives can be assigned where the second is expected.
function sameSignature(wanted: FuncRT, given: FuncRT): boolean {
  if (!hasOwnType(wanted) || !hasOwnType(given)) return false
  if (canonicalKey(wanted) === canonicalKey(given)) return true
  const asStruct = ({ params, returns }: FuncRT) => {
    const only = returns.length === 1 ? unwrap(returns[0].type) : null
    return canonicalKey(func(params, [field(null, only?.kind === 'tuple' ? only : tuple(returns))]))
  }
  return asStruct(wanted) === asStruct(given)
}

// The type of a tuple literal with names, as the struct `param` it meets
// has its fields: each element with a name is the field of that name, and
// each without one the field at its place (2.8), under the field's name.
// (y: int(2), x: u8) for a (x: u8, y: u8) is (x: u8, y: int(2)). A tuple
// that does not give each field once is given back as it is.
function byFieldNames(param: ResolvedType, arg: ResolvedType): ResolvedType {
  const p = unwrap(param)
  const a = unwrap(arg)
  if (p.kind !== 'tuple' || a.kind !== 'tuple' || p.fields.length !== a.fields.length) return arg
  const given = p.fields.map((f, i) => a.fields.find((g) => g.name !== null && g.name === f.name) ?? (a.fields[i].name === null ? a.fields[i] : undefined))
  if (given.some((g) => !g) || new Set(given).size !== given.length) return arg
  return tuple(p.fields.map((f, i) => ({ ...f, type: given[i]!.type })))
}

// The type of an argument as the parameter it meets lays it out: a tuple
// literal gives a struct's fields by name, or by place where an element has
// no name (2.8), at any depth and behind &, so each of its parts is under the
// name of the field it gives. (n: u8, at: (y: int(1), x: int(2))) for a
// (at: Pt, n: u8) is (at: (x: int(2), y: int(1)), n: u8). What is no tuple
// literal, or does not give each field once, stays as it is.
function laidLiteral(expr: AST.Expr, param: ResolvedType, type: ResolvedType): ResolvedType {
  const value = ungrouped(expr)
  const p = unwrap(param)
  const t = unwrap(type)
  if (value.kind === 'UnaryExpr' && value.op === '&' && p.kind === 'pointer' && t.kind === 'pointer') {
    return { ...t, pointee: laidLiteral(value.operand, p.pointee, t.pointee) }
  }
  if (value.kind !== 'TupleExpr' || p.kind !== 'tuple' || t.kind !== 'tuple') return type
  const n = p.fields.length
  if (t.fields.length !== n || value.elements.length !== n) return type
  const given = p.fields.map((f, i) => {
    const named = value.elements.findIndex((e) => e.name !== null && e.name === f.name)
    return named >= 0 ? named : value.elements[i].name === null ? i : -1
  })
  if (given.some((k) => k < 0) || new Set(given).size !== n) return type
  return tuple(p.fields.map((f, i) => {
    const element = value.elements[given[i]]
    const part = t.fields[given[i]].type
    return { ...f, type: element.value ? laidLiteral(element.value, f.type, part) : part }
  }))
}

// An argument's type with each untyped literal in it given the type of the
// part of the parameter it would be passed for: (u32, int(1)) for a
// (u64, u64) is (u32, u64), and the typed parts stay what they are. Only
// tuples and pointers are looked into; anything else untyped (an array
// literal) is the parameter's type, as a literal is. A pointer with an
// untyped literal in it is one to a literal (&(x, 1)), whose cell is laid out
// for the parameter: it is the parameter's kind of pointer.
function literalsAs(param: ResolvedType, arg: ResolvedType): ResolvedType {
  if (hasOwnType(arg)) return arg
  const a = unwrap(arg)
  const p = unwrap(param)
  if (a.kind === 'tuple' && p.kind === 'tuple' && a.fields.length === p.fields.length) {
    return { ...a, fields: a.fields.map((f, i) => ({ ...f, type: literalsAs(p.fields[i].type, f.type) })) }
  }
  if (a.kind === 'pointer' && p.kind === 'pointer') return { ...p, pointee: literalsAs(p.pointee, a.pointee) }
  return param
}

// Whether a type is the recovery type, or what points to it, holds it or
// names it: a parameter `v: *Vex(u32)` whose type did not resolve, or one
// `v: *V` where `type V = Vex(u32)`. Nothing is said about its fields or
// elements either.
function unresolved(type: ResolvedType): boolean {
  if (type === RECOVERY) return true
  if (type.kind === 'named') return unresolved(type.type)
  if (type.kind === 'pointer') return unresolved(type.pointee)
  return (type.kind === 'slice' || type.kind === 'array') && unresolved(type.element)
}

// Whether a type's own kind did not resolve: the recovery type, a name for
// it, or a pointer straight to one. An array, or a pointer to an array,
// whose element did not resolve is still one: its length and how it is held
// are known.
function unresolvedKind(type: ResolvedType): boolean {
  if (type === RECOVERY) return true
  if (type.kind === 'named') return unresolvedKind(type.type)
  if (type.kind === 'pointer') return unwrap(type.pointee).kind !== 'array' && unresolved(type.pointee)
  // A slice of them says nothing more where it is indexed (its length is a
  // run-time value either way).
  return type.kind === 'slice' && unresolved(type)
}

// A type that holds a refused part, with each such part taken to be what
// the type it meets has in that place: a refused value fits wherever it is
// used, and the rest of what holds it still has to fit ((-true, 1) meets
// (u8, bool) as (u8, int(1)), which does not; a []Nope meets a []u8 as one).
function fillRefused(from: ResolvedType, to: ResolvedType): ResolvedType {
  if (from === RECOVERY) return to
  if (!holdsRefused(from)) return from
  const f = unwrap(from)
  const t = unwrap(to)
  if (f.kind === 'tuple') {
    if (t.kind !== 'tuple' || t.fields.length !== f.fields.length) return from
    return tuple(f.fields.map((field, i) => ({ ...field, type: fillRefused(field.type, t.fields[i].type) })))
  }
  if (f.kind === 'pointer') {
    if (t.kind === 'pointer') return { ...f, pointee: fillRefused(f.pointee, t.pointee) }
    // *[N]T meets a []T as the slice it is
    const array = unwrap(f.pointee)
    if (t.kind === 'slice' && array.kind === 'array') return { ...f, pointee: { ...array, element: fillRefused(array.element, t.element) } }
    return from
  }
  if (f.kind === 'slice' || f.kind === 'array') {
    return t.kind === 'slice' || t.kind === 'array' ? { ...f, element: fillRefused(f.element, t.element) } : from
  }
  if (f.kind === 'comptime_array') {
    return t.kind === 'array' || t.kind === 'comptime_array' ? { ...f, element: fillRefused(f.element, t.element) } : from
  }
  if (f.kind === 'comptime_list' && (t.kind === 'array' || t.kind === 'comptime_array')) {
    return { ...f, elements: f.elements.map((e) => fillRefused(e, t.element)) }
  }
  return from
}

// What constants next to a refused value are, as one: a constant number
// says nothing of the type (the refused value could be any number), so it is
// refused too; a tuple or an array literal of them is still a tuple or an
// array of that many, whose parts are refused. Null where they do not all
// have one shape, which is then their own mismatch.
function refusedShape(types: ResolvedType[]): ResolvedType | null {
  const [first] = types
  if (types.every(isComptimeNumber)) return RECOVERY
  if (first.kind === 'tuple') {
    const tuples = types.filter((t): t is TupleRT => t.kind === 'tuple' && t.fields.length === first.fields.length && t.fields.every((f, i) => f.name === first.fields[i].name))
    if (tuples.length !== types.length) return null
    const fields = first.fields.map((f, i) => ({ ...f, type: refusedShape(tuples.map((t) => t.fields[i].type)) }))
    return fields.every((f) => f.type) ? tuple(fields as typeof first.fields) : null
  }
  if (first.kind === 'comptime_array') {
    const arrays = types.filter((t) => t.kind === 'comptime_array' && t.count === first.count) as (typeof first)[]
    if (arrays.length !== types.length) return null
    const element = refusedShape(arrays.map((a) => a.element))
    return element ? { ...first, element } : null
  }
  return null
}

// Whether a type is f32, a name for it too
function isF32(type: ResolvedType | undefined): boolean {
  const t = type && unwrap(type)
  return t?.kind === 'primitive' && t.name === 'f32'
}

// Whether a type is a pointer to a type that did not resolve, itself: what
// it points to may or may not be an array.
function pointsToRefused(type: ResolvedType): boolean {
  const u = unwrap(type)
  return u.kind === 'pointer' && unwrap(u.pointee) === RECOVERY
}

// Whether a value's type is a refused value's, or holds one: a tuple or an
// array literal with one among its fields or elements, as (-true, 1) and
// [-true, 1] are. Next to other values, it fits whatever they are.
function holdsRefused(type: ResolvedType): boolean {
  if (unresolved(type)) return true
  if (type.kind === 'tuple') return type.fields.some((f) => holdsRefused(f.type))
  if (type.kind === 'comptime_array') return holdsRefused(type.element)
  return type.kind === 'comptime_list' && type.elements.some(holdsRefused)
}

// Whether a type is a constant's, or a tuple's or array literal's of
// constants alone: it has no type of its own, nor any part of it.
function onlyConstants(type: ResolvedType): boolean {
  if (isComptimeNumber(type)) return true
  if (type.kind === 'tuple') return type.fields.every((f) => onlyConstants(f.type))
  if (type.kind === 'comptime_array') return onlyConstants(type.element)
  return type.kind === 'comptime_list' && type.elements.every(onlyConstants)
}

// Whether a value of this type can decide a type parameter. An untyped literal
// (7, 0.5, [1, 2, 3]) has no type of its own: it takes the one it is used as.
function hasOwnType(type: ResolvedType): boolean {
  const t = unwrapToCut(type)
  switch (t.kind) {
    case 'comptime_int':
    case 'comptime_float':
    case 'comptime_list':
    case 'comptime_array':
      return false
    case 'tuple':
      return t.fields.every((f) => hasOwnType(f.type))
    case 'array':
    case 'slice':
      return hasOwnType(t.element)
    case 'pointer':
      return hasOwnType(t.pointee)
    case 'func':
      return t.params.every((p) => hasOwnType(p.type)) && t.returns.every((r) => hasOwnType(r.type))
    default:
      return true
  }
}

// Whether a type has no values: (), which is also what a call of a function
// without a result has. Nothing can be passed for a parameter of this type, so
// a type parameter is never bound to it.
function isUnit(type: ResolvedType): boolean {
  const t = unwrap(type)
  return t.kind === 'void' || (t.kind === 'tuple' && t.fields.length === 0)
}

// A type without the aliases that only rename it: an alias of a number, a
// pointer, a slice or another alias is replaced by what it names, at any
// depth. The alias of a struct or tuple stays, since its name is how the type
// is known.
function plain(type: ResolvedType): ResolvedType {
  switch (type.kind) {
    case 'named': {
      if (type.type.kind === 'tuple') return type
      return plain(type.type)
    }
    case 'pointer': {
      const pointee = plain(type.pointee)
      return pointee === type.pointee ? type : { ...type, pointee }
    }
    case 'slice':
    case 'array': {
      const element = plain(type.element)
      return element === type.element ? type : { ...type, element }
    }
    case 'tuple': {
      const fields = type.fields.map((f) => ({ ...f, type: plain(f.type) }))
      return fields.every((f, i) => f.type === type.fields[i].type) ? type : tuple(fields)
    }
    case 'func': {
      const [params, returns] = [type.params, type.returns].map((fs) => fs.map((f) => ({ ...f, type: plain(f.type) })))
      const same = [...params, ...returns].every((f, i) => f.type === [...type.params, ...type.returns][i].type)
      return same ? type : func(params, returns)
    }
    default:
      return type
  }
}

// What a value's type is as a type argument: without a range the value was
// only known to lie in. A loop counter that is a u32#12 here decides u32, also
// as part of a tuple. A range someone wrote stays where a value cannot have
// picked it up: behind a pointer, in a slice, under a struct's name.
function withoutRanges(type: ResolvedType): ResolvedType {
  const u = unwrap(type)
  if (u.kind === 'primitive') return u.max !== undefined ? primitive(u.name) : type
  if (type.kind !== 'tuple') return type
  const fields = type.fields.map((f) => ({ ...f, type: withoutRanges(f.type) }))
  return fields.every((f, i) => f.type === type.fields[i].type) ? type : tuple(fields)
}

// The error for a type too large to write out
function tooLarge(name: string): string {
  return `type '${name}' is too large: written out in full it has more than ${MAX_TYPE_PARTS} parts`
}

// The names a type is made of where it stands, not those they are made of
function typeNamesIn(type: ResolvedType, found: string[] = []): string[] {
  switch (type.kind) {
    case 'named':
    case 'forward_ref':
      found.push(type.name)
      break
    case 'pointer':
      typeNamesIn(type.pointee, found)
      break
    case 'slice':
    case 'array':
      typeNamesIn(type.element, found)
      break
    case 'tuple':
      for (const f of type.fields) typeNamesIn(f.type, found)
      break
    case 'func':
      for (const f of [...type.params, ...type.returns]) typeNamesIn(f.type, found)
      break
  }
  return found
}

// Whether a type holds one of these forward references as a value: as itself,
// a field, an element of an array, at any depth, through the types it names.
// Behind a pointer or a slice it holds an address, not the value.
function containsByValue(type: ResolvedType, refs: readonly ResolvedType[], seen = new Set<ResolvedType>()): boolean {
  if (refs.includes(type)) return true
  if (seen.has(type)) return false
  seen.add(type)
  switch (type.kind) {
    case 'named':
      return containsByValue(type.type, refs, seen)
    case 'forward_ref':
      return type.target !== undefined && containsByValue(type.target, refs, seen)
    case 'tuple':
      return type.fields.some((f) => containsByValue(f.type, refs, seen))
    case 'array':
      return containsByValue(type.element, refs, seen)
    case 'enum':
      return type.variants.some((v) => (v.fields ?? []).some((f) => containsByValue(f.type, refs, seen)))
    default:
      return false
  }
}

// The name of a type that is referred to but not resolved yet, if there is
// one. A type that refers to itself keeps a forward reference inside its own
// alias; that one is resolved.
function unresolvedName(type: ResolvedType, inside: readonly string[] = []): string | null {
  const first = (types: ResolvedType[]) => {
    for (const t of types) {
      const name = unresolvedName(t, inside)
      if (name) return name
    }
    return null
  }
  switch (type.kind) {
    case 'forward_ref':
      return type.target || inside.includes(type.name) ? null : type.name
    case 'named':
      return inside.includes(type.name) ? null : unresolvedName(type.type, [...inside, type.name])
    case 'pointer':
      return unresolvedName(type.pointee, inside)
    case 'array':
    case 'slice':
      return unresolvedName(type.element, inside)
    case 'tuple':
      return first(type.fields.map((f) => f.type))
    case 'func':
      return first([...type.params, ...type.returns].map((f) => f.type))
    default:
      return null
  }
}

// Whether a parameter's declared type names a type parameter that nothing has
// decided yet.
function mentionsUnbound(
  type: AST.Type,
  typeParams: readonly string[],
  bound: ReadonlyMap<string, ResolvedType>,
  expand?: ExpandTypeApply,
  expanding: readonly string[] = [],
): boolean {
  const inner = (t: AST.Type) => mentionsUnbound(t, typeParams, bound, expand, expanding)
  // A value parameter is mentioned by a length or a bound, also in arithmetic
  const inExpr = (e: AST.Expr | undefined) => e !== undefined && unknownNames(e).some((n) => typeParams.includes(n.name) && !bound.has(n.name))
  switch (type.kind) {
    case 'TypeRef':
      return typeParams.includes(type.name) && !bound.has(type.name)
    case 'OptionalType':
      return inner(type.type)
    case 'PointerType':
      return inner(type.pointee)
    case 'IndexedType':
      return inner(type.element) || inExpr(type.length)
    case 'PrimitiveType':
      return inExpr(type.bound)
    case 'CompositeType':
      return type.fields.some((f) => inner(f.type))
    case 'FuncType':
      return inner(type.input) || inner(type.output)
    case 'TypeApply': {
      // Seen through, where the generic type is known: Tagged(T) mentions T
      // only if a field of Tagged is made of it. Inside its own body a
      // generic type that refers to itself, the same application again, is
      // read by its arguments; Vec(T) inside Vec(Vec(T)) is another one.
      const applied = typeText(type)
      const body = expanding.includes(applied) ? null : expand?.(type)
      return body ? mentionsUnbound(body, typeParams, bound, expand, [...expanding, applied]) : type.args.some((a) => (a.kind === 'ValueArg' ? inExpr(a.value) : inner(a)))
    }
    default:
      return false
  }
}

// The lengths, bounds and value arguments written in a signature's types
function signatureLengths(node: unknown, found: AST.Expr[] = []): AST.Expr[] {
  if (Array.isArray(node)) {
    for (const n of node) signatureLengths(n, found)
  } else if (node !== null && typeof node === 'object' && !(node instanceof Uint8Array)) {
    const n = node as { kind?: string; length?: AST.Expr; bound?: AST.Expr; value?: AST.Expr }
    if (n.kind === 'IndexedType' && n.length) found.push(n.length)
    if (n.kind === 'PrimitiveType' && n.bound) found.push(n.bound)
    if (n.kind === 'ValueArg' && n.value) found.push(n.value)
    for (const [key, value] of Object.entries(n)) if (key !== 'span' && key !== 'length' && key !== 'bound') signatureLengths(value, found)
  }
  return found
}

// The value parameter a length decides: one that is the parameter's name
// alone, [n] (D5). Arithmetic, [n * 2], decides nothing.
function lengthName(type: AST.IndexedType): string | null {
  if (type.size !== 'expr' || !type.length) return null
  const length = ungrouped(type.length)
  return length.kind === 'IdentExpr' ? length.name : null
}

// The body of a generic type as one application of it reads, or null where
// the name is not a generic type's
type ExpandTypeApply = (applied: AST.TypeApply) => AST.Type | null

// Lays a parameter's declared type over its argument's type and binds the type
// parameters it finds. It looks through the conversions an argument gets
// anyway (*mut to *, an array pointer to a slice) and only binds: whether the
// argument fits is decided afterwards, by the ordinary argument check.
function matchType(
  pattern: AST.Type,
  actual: ResolvedType,
  typeParams: readonly string[],
  bound: Map<string, ResolvedType>,
  value = true,
  expand?: ExpandTypeApply,
  expanding: readonly string[] = [],
): void {
  const u = unwrap(actual)
  switch (pattern.kind) {
    case 'TypeRef':
      // A later argument never re-decides, and () decides nothing, nor does
      // an untyped literal, also where it is a part of a typed tuple.
      if (!typeParams.includes(pattern.name) || bound.has(pattern.name) || isUnit(actual) || !hasOwnType(actual)) return
      // `value`: nothing but tuples lies between the argument and this part
      // of it, so it is a value the argument holds, not memory it points to.
      bound.set(pattern.name, value ? withoutRanges(actual) : actual)
      return
    case 'OptionalType':
      // ?T laid over a host reference, a pointer or a slice, optional or not,
      // gives T the plain one. Over anything else it gives T that type, which
      // ?T then says has no none.
      if (u.kind === 'host') matchType(pattern.type, hostRef(u.name), typeParams, bound, value, expand, expanding)
      else matchType(pattern.type, isOptional(u) ? unwrapOptional(u) : actual, typeParams, bound, value, expand, expanding)
      return
    case 'PointerType':
      // A many-pointer is not a pointer to something T could be: what it
      // points to is an array of unknown length, which is no type by itself.
      // Only [*]T matches it.
      if (u.kind === 'pointer' && !(u.pointee.kind === 'array' && u.pointee.sizes === null)) {
        matchType(pattern.pointee, u.pointee, typeParams, bound, false, expand, expanding)
      }
      return
    case 'IndexedType': {
      // [n] laid over an array of one length gives n that length: a value
      // array, or the array a pointer points to. A slice, a many-pointer, a
      // framed or packed array has no such length.
      const length = lengthName(pattern)
      if (length !== null && typeParams.includes(length) && !bound.has(length) && u.kind === 'array' && u.sizes?.length === 1 && typeof u.sizes[0] === 'number') {
        bound.set(length, comptimeInt(BigInt(u.sizes[0])))
      }
      const element =
        u.kind === 'slice' || u.kind === 'array' ? u.element
        : pointeeArray(u)?.element ?? null
      if (element) matchType(pattern.element, element, typeParams, bound, false, expand, expanding)
      return
    }
    case 'CompositeType':
      if (ungroupedType(pattern) !== pattern) {
        matchType(ungroupedType(pattern), actual, typeParams, bound, value, expand, expanding)
      } else if (u.kind === 'tuple' && u.fields.length === pattern.fields.length) {
        // A field is laid over the argument's field of its name, which a
        // tuple literal with names gives in any order, or else over the
        // one at its place.
        pattern.fields.forEach((f, i) => {
          const named = f.ident ? u.fields.find((g) => g.name === f.ident) : undefined
          matchType(f.type, (named ?? u.fields[i]).type, typeParams, bound, value, expand, expanding)
        })
      }
      return
    case 'FuncType': {
      // The types of a function's parameters and results are written by
      // someone, like what stands behind a pointer: they bind as they are.
      if (u.kind !== 'func') return
      const side = (written: AST.Type, fields: ResolvedField[]) => {
        const types = written.kind === 'CompositeType' ? written.fields.map((f) => f.type) : [written]
        if (types.length !== fields.length) return
        types.forEach((t, i) => {
          matchType(t, fields[i].type, typeParams, bound, false, expand, expanding)
        })
      }
      side(pattern.input, u.params)
      side(pattern.output, u.returns)
      return
    }
    case 'TypeApply': {
      // A generic type is seen through: its body is laid over the argument,
      // however the argument's type was written.
      // Inside its own body, a generic type that refers to itself, the same
      // application again, has bound all it can already; Vec(T) inside
      // Vec(Vec(T)) is another one, and binds T.
      const applied = typeText(pattern)
      const body = expanding.includes(applied) ? null : expand?.(pattern)
      if (body) matchType(body, actual, typeParams, bound, value, expand, [...expanding, applied])
      return
    }
    default:
      return
  }
}

// A copy of a generic's declaration, or of its signature alone, with the type
// parameters replaced by these types and the comptime parameters gone: an
// ordinary function's. Its offsets are the declaration's plus `delta`.
function bindTypes(of: AST.FuncDecl, params: AST.Field[], values: ComptimeValue[], delta: number, part?: 'signature'): AST.FuncDecl {
  const bound = new Map<string, ResolvedType>()
  params.forEach((p, i) => {
    const value = values[i]
    if (value.kind === 'type') bound.set(p.ident as string, value.type)
    if (value.kind === 'int') bound.set(p.ident as string, comptimeInt(value.value))
  })
  const subst = boundSubst(bound)
  const decl = (part ? { ...of, signature: cloneAst(of.signature, delta, subst) } : cloneAst(of, delta, subst)) as AST.FuncDecl
  const input = decl.signature.input as AST.CompositeType
  input.fields = input.fields.filter((f) => !f.comptime)
  return decl
}

// The expressions that give an expression's value where it takes its type
// from where it is used: the last expression of each branch of an `if` or
// arm of a `match`, the value `??` falls back to and the one it takes
// (an element read in bounds), the value in parentheses. Itself
// where it is none of these.
// A branch that always exits gives nothing (`exits`, as unifyBranches
// leaves it out).
// The names a block's end has handed on to the block around it, and the
// scopes walked to find where to (keeperOf), counted for a test that they
// grow with the blocks and not with the function.
export const blockWork = { ended: 0, walked: 0 }

function valueLeaves(expr: AST.Expr, exits: (body: AST.FuncBody | AST.Expr) => boolean): AST.Expr[] {
  const ofBody = (body: AST.FuncBody | AST.Expr | null): AST.Expr[] => {
    if (!body || exits(body)) return []
    if (body.kind === 'ArrowBody') return valueLeaves(body.expr, exits)
    if (body.kind !== 'Block') return valueLeaves(body as AST.Expr, exits)
    const last = body.stmts.at(-1)
    return last?.kind === 'ExpressionStmt' ? valueLeaves(last.expr, exits) : []
  }
  switch (expr.kind) {
    case 'IfExpr':
      return [expr.thenBranch, ...expr.elifs.map((e) => e.thenBranch), expr.else_].flatMap(ofBody)
    case 'MatchExpr':
      return expr.arms.flatMap((arm) => ofBody(arm.body))
    case 'GroupExpr':
      return valueLeaves(expr.expr, exits)
    case 'CoalesceExpr':
      return [expr.expr, ...valueLeaves(expr.fallback, exits)]
    case 'TupleExpr':
      return expr.elements.length === 1 && !expr.elements[0].name && expr.elements[0].value ? valueLeaves(expr.elements[0].value, exits) : [expr]
    default:
      return [expr]
  }
}

// The parts of a literal, each with the part of `param` it gives: a tuple's
// elements by name or place (a shorthand field (x:) is the variable x), a
// constructor's arguments (`constructs`: the call makes a struct), an
// array's elements and a repeat's value (a row of a packed array, the
// element of a slice, a many-pointer, a table or a framed array), the
// operand of & for a pointer or a slice. Null where it is no such literal.
function partsFor(expr: AST.Expr, param: ResolvedType, constructs: boolean): [AST.Expr, ResolvedType][] | null {
  const byFields = (elements: AST.Arg[], fields: ResolvedField[]): [AST.Expr, ResolvedType][] =>
    elements.flatMap((e, i): [AST.Expr, ResolvedType][] => {
      const f = e.name ? fields.find((field) => field.name === e.name) : fields[i]
      const value = argValue(e)
      return value && f ? [[value, f.type]] : []
    })
  if (expr.kind === 'TupleExpr' && param.kind === 'tuple') return byFields(expr.elements, param.fields)
  if (expr.kind === 'CallExpr' && param.kind === 'tuple' && constructs) return byFields(expr.args, param.fields)
  const element = param.kind === 'array' ? rowOf(param) : param.kind === 'slice' ? unwrap(param.element) : null
  if (expr.kind === 'ArrayExpr' && element) return expr.elements.map((e): [AST.Expr, ResolvedType] => [e, element])
  if (expr.kind === 'RepeatExpr' && element) return [[expr.value, element]]
  if (expr.kind === 'UnaryExpr' && expr.op === '&') {
    // What & lays out: the array a pointer or many-pointer points to, the
    // elements of a slice
    const target = param.kind === 'pointer' ? unwrap(param.pointee)
      : param.kind === 'slice' ? ({ kind: 'array', element: param.element, sizes: null } as ResolvedType)
      : null
    return target ? [[expr.operand, target]] : null
  }
  return null
}

// An element of an array: a row of a packed array ([2x2]T: a [2]T), else
// the element
function rowOf(array: ResolvedType & { kind: 'array' }): ResolvedType {
  const sizes = array.sizes
  return sizes && sizes.length > 1 ? { kind: 'array', element: array.element, sizes: sizes.slice(1) } : unwrap(array.element)
}

// The float a value of `type` would have an integer made to be a `param`:
// the integer itself, or one of its parts, at any depth. Null where none.
function intWhereFloat(type: ResolvedType, param: ResolvedType): ResolvedType | null {
  const t = unwrap(type)
  const p = unwrap(param)
  if (isInteger(t)) return isFloat(p) ? p : null
  if (t.kind === 'tuple' && p.kind === 'tuple') {
    for (const [i, f] of t.fields.entries()) {
      const float = i < p.fields.length ? intWhereFloat(f.type, p.fields[i].type) : null
      if (float) return float
    }
  }
  if (t.kind === 'array' && p.kind === 'array') return intWhereFloat(t.element, p.element)
  return null
}

// The marks the checker leaves on the literals of an expression (that it is
// writable data, and which data entry it is), to put them back as they were.
type LiteralMarks = { mut?: boolean; dataId?: number }
function literalMarks(node: unknown, skip: (call: AST.CallExpr) => boolean, found: { node: LiteralMarks; marks: LiteralMarks }[] = []) {
  if (Array.isArray(node)) {
    for (const n of node) literalMarks(n, skip, found)
  } else if (node !== null && typeof node === 'object' && !(node instanceof Uint8Array)) {
    const n = node as LiteralMarks & { kind?: string }
    if (n.kind === 'CallExpr' && skip(n as AST.CallExpr)) return found
    if (n.kind === 'LiteralExpr' || n.kind === 'ArrayExpr' || n.kind === 'RepeatExpr' || n.kind === 'TupleExpr') {
      const marks: LiteralMarks = {}
      if ('mut' in n) marks.mut = n.mut
      if ('dataId' in n) marks.dataId = n.dataId
      found.push({ node: n, marks })
    }
    for (const [key, value] of Object.entries(n)) if (key !== 'span') literalMarks(value, skip, found)
  }
  return found
}

// In the test build each test is a function exported as test: and its name,
// and no export of a module begins with test: (checkExportNames).
export const TEST_EXPORT_PREFIX = 'test:'

// The tests the test build runs, in the order they are written, each with the
// name it is exported as and its title, which is how it is reported. These
// are the tests with a name that hold no tests. Their export name is test:
// and the names of their groups and their own, joined by __, with each
// character that is not a letter, a digit or _ made _; a test without a
// name adds nothing to the names of the tests it holds. Their title is the
// names joined by ' > '.
export function testsToRun(items: readonly { kind: string }[]): { decl: AST.TestDecl; exportName: string; title: string }[] {
  const found: { decl: AST.TestDecl; exportName: string; title: string }[] = []
  const visit = (decl: AST.TestDecl, path: string, title: string) => {
    const own = decl.name ? (path ? `${path}__${decl.name}` : decl.name).replace(/[^a-zA-Z0-9_]/gu, '_') : path
    const ownTitle = decl.name ? (title ? `${title} > ${decl.name}` : decl.name) : title
    const nested = decl.children.filter((c): c is AST.TestDecl => c.kind === 'TestDecl')
    for (const child of nested) visit(child, own, ownTitle)
    if (nested.length === 0 && decl.name) found.push({ decl, exportName: `${TEST_EXPORT_PREFIX}${own}`, title: ownTitle })
  }
  for (const item of items) if (item.kind === 'TestDecl') visit(item as AST.TestDecl, '', '')
  return found
}

// Text of at most `max` characters, cut with ... after it where it is longer:
// cut between characters, never inside a surrogate pair or an escape of a
// spelled string (\u{1F600}, \n, \"), which a test's name holds
function shortened(text: string, max: number): string {
  if (text.length <= max) return text
  const units = text.match(/\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[\s\S]/gu) ?? []
  let kept = ''
  for (const unit of units) {
    if (kept.length + unit.length > max - 3) break
    kept += unit
  }
  return `${kept}...`
}

// The name the output gives each test's function: __test<n> for the nth
// test of the module, counted in the order they are written, a group before
// the tests it holds, and a group or a test without a name counted too.
// What a test declares is named under it, __test<n>.<name>, and so is a
// nested function of a test, __test<n>.<name>.<inner> (FuncFrame.path). In
// a program of several modules, codegen gives another module's its prefix,
// as it gives the module's other names.
export function testIds(items: readonly { kind: string }[]): Map<AST.TestDecl, string> {
  const ids = new Map<AST.TestDecl, string>()
  const visit = (decl: AST.TestDecl) => {
    ids.set(decl, `__test${ids.size + 1}`)
    for (const child of decl.children) if (child.kind === 'TestDecl') visit(child)
  }
  for (const item of items) if (item.kind === 'TestDecl') visit(item as AST.TestDecl)
  return ids
}

// The name of an instance, as a symbol and in WAT: the generic's name and the
// key of its arguments, and for a site's own copy the site's tag after them
// (max<u32>@main), where no argument's name can be.
function instanceName(generic: string, key: string, site: string | null, taken: (name: string) => boolean): string {
  return keyedName(`${generic}<`, key, site === null ? '>' : `>@${site}`, taken)
}

// A name made of a prefix, a key of types and a suffix: an instance's
// (max<u32>), and that of a function that shares its name (hash:''u8). The
// key of a large struct type runs to kilobytes, so a long one is cut and told
// apart by a hash of the whole.
function keyedName(prefix: string, key: string, suffix: string, taken: (name: string) => boolean): string {
  if (key.length <= MAX_NAME_KEY) return `${prefix}${key}${suffix}`
  // FNV-1a, 32 bits from each end of the key
  const hash = (text: string) => {
    let h = 0x811c9dc5
    for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193)
    return (h >>> 0).toString(16).padStart(8, '0')
  }
  const short = `${prefix}${key.slice(0, MAX_NAME_KEY / 2)}~${hash(key)}${hash([...key].reverse().join(''))}`
  // Two keys with one hash would be one name: number them apart.
  for (let n = 1; ; n++) {
    const name = n === 1 ? `${short}${suffix}` : `${short}~${n}${suffix}`
    if (!taken(name)) return name
  }
}

// The parameter types of a function as one key: two functions may share a
// name when theirs differ. A type that is no type of a value (int(5), written
// out as a parameter's) has no canonical key and is told apart as it reads.
function paramsKey(type: FuncRT): string {
  return type.params.map((p) => watSafe(hasOwnType(p.type) ? canonicalKey(p.type) : typeToString(p.type))).join('|')
}

function paramsText(type: FuncRT): string {
  return type.params.map((p) => typeToString(p.type)).join(', ')
}

// The name a function was declared with, from the name it is known by: a
// function that shares its name is known by the name and its parameter types.
export function declaredName(name: string): string {
  // An import that cannot be called is known with a % first (callableName)
  const written = name.startsWith('%') ? name.slice(1) : name
  const cut = written.indexOf(':')
  return cut < 0 ? written : written.slice(0, cut)
}

// A source import's path as one spelling of it, where there is no file to
// resolve it from: ./lib, ./lib.ents and ./sub/../lib.ents are one file. It
// starts with ./, ../ or / as a source import's path does, so that no host
// module's name ("lib.ents") is one of its spellings (7.1).
function spelledAlike(module: string): string {
  const normal = posix.normalize(module)
  const path = normal === '..' || normal.startsWith('../') || normal.startsWith('/') ? normal : `./${normal}`
  return path.endsWith('.ents') ? path : `${path}.ents`
}

// Whether a function an import brings in without a local name can be called
// by the import's name: whether that is an identifier (7.1)
export function isCallableName(name: string): boolean {
  return /^[a-z][\p{L}0-9_]*$/u.test(name)
}

// The name the checker knows a function import by: its local name, or the
// import's where that can be called, and otherwise the import's with a %
// first, which no declaration, nested function's path, instance or test's
// function has (see isCallableName)
export function callableName(item: AST.ImportItem): string {
  if (item.item.kind === 'ImportFunc' && item.item.ident) return item.item.ident
  return isCallableName(item.name) ? item.name : `%${item.name}`
}

// A number literal as it would be written, for a message
function literalText(grouped: AST.Expr): string | null {
  const expr = ungrouped(grouped)
  if (expr.kind !== 'LiteralExpr') return null
  if (expr.value.kind === 'int') return expr.value.value.toString()
  if (expr.value.kind === 'float') {
    return Number.isInteger(expr.value.value) ? expr.value.value.toFixed(1) : String(expr.value.value)
  }
  return null
}

// The names a function declares for itself: parameters, results and locals.
// The editor asks this of every name it shows in a generic: it is read off
// the declaration once.
const declaredNames = new WeakMap<AST.FuncDecl | AST.TypeFuncDecl, Set<string>>()
export function localNames(decl: AST.FuncDecl): Set<string> {
  let names = declaredNames.get(decl)
  if (!names) {
    names = namesIn(decl).locals
    declaredNames.set(decl, names)
  }
  return names
}

// The generic function around `offset` that declares `name` for itself: a
// parameter, a type parameter, a result or a local. Such a name is in no
// table of names, so looked up by name alone it would be taken for whatever
// else is spelled the same: a global, another function's local, a builtin.
// A generic type declares its type parameters and the fields of its body.
export function genericDeclaring(module: AST.Module, offset: number, name: string): AST.FuncDecl | AST.TypeFuncDecl | null {
  for (const decl of module.decls) {
    const item = decl.kind === 'ExportDecl' ? decl.item : decl
    if (offset < item.span.start || offset >= item.span.end) continue
    if (item.kind === 'FuncDecl' && isGenericDecl(item)) return localNames(item).has(name) ? item : null
    if (item.kind === 'TypeFuncDecl') {
      let names = declaredNames.get(item)
      if (!names) {
        names = fieldNames([item.params, item.body])
        declaredNames.set(item, names)
      }
      return names.has(name) ? item : null
    }
  }
  return null
}

// Whether the name that starts at `offset` was read as a name of the module:
// the checker recorded it as a use of one. In a generic that declares a
// variable of that name it is still the module's outside the variable's
// scope: a loop variable named like a function hides it in the loop's body
// only, and after the loop the name calls the function.
export function readAsModuleName(check: TypeCheckResult, offset: number): boolean {
  const def = check.symbolRefs.get(offset)
  if (def === undefined) return false
  for (const at of check.symbolDefOffsets.values()) if (at === def) return true
  return false
}

// Whether the name that starts at `offset` is a field's: in a type written
// out (`type Pt = (x: i32)`, a parameter of a function type), after a point
// (`p.x`, but not the name of a method called), or naming an argument or a
// part of a pattern (`Pt(x: 1)`, `let (x: a) = p`). A field is in no table of
// names, so looked up by name it would be taken for whatever else is spelled
// the same: a global, another function's parameter. A parameter of a
// function is a Field too, and is found where it is defined before this is
// asked.
export function fieldNamedAt(module: AST.Module, offset: number): boolean {
  const called = new Set<unknown>()
  const visit = (node: unknown): boolean => {
    if (Array.isArray(node)) return node.some(visit)
    if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return false
    const n = node as Record<string, unknown> & { kind?: string; span?: AST.Span }
    if (n.span && (offset < n.span.start || offset >= n.span.end)) return false
    switch (n.kind) {
      case 'Field':
        if (typeof n.ident === 'string' && ((n.identSpan as AST.Span | undefined) ?? n.span)?.start === offset) return true
        break
      case 'CallExpr':
        called.add(n.callee)
        break
      case 'MemberExpr': {
        const member = n.member as AST.MemberAccess
        if (member.kind === 'field' && !called.has(n) && n.span && n.span.end - member.name.length === offset) return true
        break
      }
      case 'Arg':
        if (n.name !== null && n.value !== null && n.span?.start === offset) return true
        break
      case 'named':
        // (x: a): x is the field, a the variable. In (x:) the name is both.
        if (typeof n.binding === 'string' && n.span?.start === offset) return true
        break
    }
    for (const [key, value] of Object.entries(n)) if (key !== 'span' && visit(value)) return true
    return false
  }
  return visit(module.decls)
}

// The names of `for i, v in xs`, each where it stands: the index first and
// the value last; alone, the value is the whole binding. They are listed
// value first, the order they are bound in (`for i, i in xs` leaves the
// index in scope).
// Tuples written out with the same fields (by place, or all by name in any
// order), with a field that is a pointer to a fixed array of other lengths in
// each (strings of other lengths): that field as a slice of the arrays'
// element, in each of them, writable if each pointer is (see settleTuples).
// Other types are given back as they are.
function arraysOfOtherLengthsAsSlices(types: ResolvedType[]): ResolvedType[] {
  if (!types.every((t): t is TupleRT => t.kind === 'tuple')) return types
  const tuples = types as TupleRT[]
  const [first] = tuples
  const names = first.fields.map((f) => f.name)
  const byName = names.every((n) => n !== undefined && n !== null) && new Set(names).size === names.length
  // Where each of the first tuple's fields is in each tuple.
  const places = tuples.map((t) => first.fields.map((f, i) =>
    t.fields.length !== first.fields.length ? -1
      : t.fields[i].name === f.name ? i
      : byName ? t.fields.findIndex((g) => g.name === f.name) : -1))
  if (places.some((p) => p.includes(-1))) return types
  const array = (t: ResolvedType) => {
    const p = unwrap(t)
    const a = p.kind === 'pointer' ? unwrap(p.pointee) : null
    return p.kind === 'pointer' && a?.kind === 'array' && a.sizes?.length === 1 && typeof a.sizes[0] === 'number'
      ? { element: a.element, size: a.sizes[0], mutable: !!p.mutable } : null
  }
  const sliced = first.fields.map((_, i) => {
    const arrays = tuples.map((t, k) => array(t.fields[places[k][i]].type))
    if (arrays.some((a) => !a)) return null
    const [a0] = arrays as NonNullable<(typeof arrays)[number]>[]
    if (arrays.every((a) => a!.size === a0.size) || !arrays.every((a) => typeEquals(a!.element, a0.element))) return null
    return slice(a0.element, arrays.every((a) => a!.mutable))
  })
  if (sliced.every((s) => !s)) return types
  return tuples.map((t, k) => {
    const fields = [...t.fields]
    sliced.forEach((s, i) => { if (s) fields[places[k][i]] = field(fields[places[k][i]].name, s) })
    return tuple(fields)
  })
}

export function forNames(binding: AST.ForBinding): { name: string; offset: number; index: boolean }[] {
  const { span, value, index } = binding
  if (index === null) return [{ name: value, offset: span.start, index: false }]
  return [{ name: value, offset: span.end - value.length, index: false }, { name: index, offset: span.start, index: true }]
}

// Where the variable of a named part of a tuple pattern stands: last in
// `x: a`; in `x:` the field's name is the variable's.
export function namedPartAt(element: AST.PatternElement & { kind: 'named' }): number {
  return element.binding === null ? element.span.start : element.span.end - element.binding.length
}

// The generic function whose declaration `offset` lies in
export function genericAround(module: AST.Module, offset: number): AST.FuncDecl | null {
  for (const decl of module.decls) {
    const fn = decl.kind === 'FuncDecl' ? decl : decl.kind === 'ExportDecl' && decl.item.kind === 'FuncDecl' ? decl.item : null
    if (fn && isGenericDecl(fn) && offset >= fn.span.start && offset < fn.span.end) return fn
  }
  return null
}

// The names of the fields written under an AST node, at any depth: the
// parameters of a generic type, and the fields of the struct it is.
function fieldNames(node: unknown, found = new Set<string>()): Set<string> {
  if (Array.isArray(node)) {
    for (const n of node) fieldNames(n, found)
  } else if (node !== null && typeof node === 'object' && !(node instanceof Uint8Array)) {
    const n = node as { kind?: string; ident?: unknown }
    if (n.kind === 'Field' && typeof n.ident === 'string') found.add(n.ident)
    for (const [key, value] of Object.entries(n)) if (key !== 'span') fieldNames(value, found)
  }
  return found
}

// The names a declaration refers to, with where, and the names it declares.
// `called`: the name is what a call is of, f in f(a) or in x.f(a), which in a
// generic's body can be one function in one instance and another in the next.
function namesIn(decl: AST.FuncDecl): { names: { name: string; offset: number; called: boolean }[]; locals: Set<string> } {
  const names: { name: string; offset: number; called: boolean }[] = []
  const locals = new Set<string>()
  const callees = new Set<unknown>()
  const visit = (node: unknown): void => {
    if (Array.isArray(node)) {
      node.forEach(visit)
      return
    }
    if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return
    const n = node as Record<string, unknown> & { span?: AST.Span }
    const declares = (name: unknown) => {
      if (typeof name === 'string') locals.add(name)
    }
    switch (n.kind) {
      case 'IdentExpr':
      case 'TypeRef':
      case 'TypeApply':
        if (n.span) names.push({ name: n.name as string, offset: n.span.start, called: callees.has(n) })
        break
      case 'Arg':
        // A shorthand `n:` reads the variable n
        if (n.span && typeof n.name === 'string' && n.value === null) names.push({ name: n.name, offset: n.span.start, called: false })
        break
      case 'CallExpr': {
        // x.f(a) may be a call of the function f.
        const callee = n.callee as AST.Expr
        callees.add(callee)
        if (callee.kind === 'MemberExpr' && callee.member.kind === 'field') {
          names.push({ name: callee.member.name, offset: callee.span.end - callee.member.name.length, called: true })
        }
        break
      }
      case 'Field':
        declares(n.ident)
        break
      case 'IdentPattern':
      case 'binding':
        declares(n.name)
        break
      case 'named':
        declares(n.binding ?? n.field)
        break
      case 'ForBinding':
        declares(n.value)
        declares(n.index)
        break
    }
    for (const [key, value] of Object.entries(n)) if (key !== 'span') visit(value)
  }
  visit(decl.signature)
  visit(decl.body)
  return { names, locals }
}

// A deep copy of an AST subtree with every span moved by `delta` and every
// type name that `subst` knows replaced by what it returns. This is the whole
// of instantiation: the copy is ordinary source as far as the rest of the
// compiler can tell. It is always made from the declaration as parsed, never
// from another copy, so no offset is moved twice. Every node of the copy is a
// new object (only the bytes of a string are shared): the types and
// conversions the checker records by node are then the copy's alone.
// `put`: where given, gets each node put in place of a name.
function cloneAst(node: unknown, delta: number, subst: Subst, put?: Set<object>): unknown {
  if (Array.isArray(node)) return node.map((n) => cloneAst(n, delta, subst, put))
  if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return node
  const n = node as Record<string, unknown>
  const shift = (span: unknown): AST.Span => {
    const { start, end } = span as AST.Span
    return { start: start + delta, end: end + delta }
  }
  if (n.kind === 'TypeRef' || n.kind === 'IdentExpr') {
    const to = subst(n.name as string)
    if (to && isTypeNode(to)) {
      const type: AST.Type = { ...to, span: shift(n.span) }
      put?.add(type)
      // An upper-case name is an expression only as the callee of T(a, b)
      return n.kind === 'TypeRef' ? type : { kind: 'TypeExpr', type, span: type.span }
    }
    // A value parameter's name read is its number: wherever an expression
    // stands, in a type's length or bound too.
    if (to && n.kind === 'IdentExpr') {
      const value = { ...(cloneAst(to, 0, NO_SUBST) as AST.Expr), span: shift(n.span) }
      put?.add(value)
      return value
    }
  }
  const out: Record<string, unknown> = {}
  for (const [k, v] of Object.entries(n)) {
    out[k] = k === 'span' ? shift(v) : cloneAst(v, delta, subst, put)
  }
  // The name a value is assigned to stays a name, for the checker to say it
  // is no variable (8 = 3 would be no statement at all).
  if (n.kind === 'AssignmentStmt' && (n.target as AST.Expr).kind === 'IdentExpr') out.target = cloneAst(n.target, delta, NO_SUBST)
  // The shorthand (n:) is (n: n), whose value is the number.
  if (n.kind === 'Arg' && n.value === null && typeof n.name === 'string') {
    const to = subst(n.name)
    if (to && !isTypeNode(to)) out.value = { ...(cloneAst(to, 0, NO_SUBST) as AST.Expr), span: shift(n.span) }
  }
  // -n is the negative number, as the parser makes -8 of it where a def puts
  // 8 for n (UnaryExpr_neg): through an annotation or a cast too, and again
  // for --n.
  if (n.kind === 'UnaryExpr' && n.op === '-') return negatedNumber(out as unknown as AST.UnaryExpr) ?? out
  return out
}

// A negation of a number a value parameter was given, as one literal
function negatedNumber(expr: AST.UnaryExpr): AST.Expr | null {
  const inner = expr.operand
  const lit = inner.kind === 'AnnotationExpr' || inner.kind === 'CastExpr' ? inner.expr : inner
  if (lit.kind !== 'LiteralExpr' || lit.param === undefined || (lit.value.kind !== 'int' && lit.value.kind !== 'float')) return null
  const negated: AST.LiteralExpr = { ...lit, value: negatedLiteral(lit.value), span: { start: expr.span.start, end: lit.span.end } }
  if (inner === lit) return { ...negated, span: expr.span }
  return { ...inner, expr: negated, span: expr.span } as AST.Expr
}

// What cloneAst puts in place of a comptime parameter's name: a type for a
// type parameter, an expression (the number) for a value parameter.
type Subst = (name: string) => AST.Type | AST.Expr | undefined
const NO_SUBST: Subst = () => undefined

const TYPE_KINDS: ReadonlySet<string> = new Set([
  'PrimitiveType', 'PointerType', 'IndexedType', 'CompositeType', 'ComptimeIntType', 'ComptimeFloatType',
  'TypeRef', 'TypeApply', 'TypeType', 'BoundType', 'FuncType', 'HostType', 'OptionalType',
])
function isTypeNode(node: AST.Type | AST.Expr | AST.ValueArg): node is AST.Type {
  return TYPE_KINDS.has(node.kind)
}

// The number a value parameter is given, as it is put in where its name is
// read: a decimal literal, marked with the parameter's name.
function valueLiteral(name: string, value: bigint): AST.LiteralExpr {
  return { kind: 'LiteralExpr', value: { kind: 'int', value, radix: 10 }, param: name, span: { start: 0, end: 0 } }
}

// What a comptime parameter's name is replaced by, for what is bound to it:
// a type is put in as itself, a number (held as an int(N) type while a call's
// arguments are found) as its literal.
export const COMPTIME_ONLY_CONDITION = "comptime is only an if's or an elif's condition, for now"

// Whether an if or one of its elifs has a comptime condition
function hasComptimeCondition(expr: AST.IfExpr): boolean {
  return expr.condition.kind === 'ComptimeExpr' || expr.elifs.some((e) => e.condition.kind === 'ComptimeExpr')
}

// Whether a function is a generic one: it has a comptime parameter
function isGeneric(decl: AST.FuncDecl): boolean {
  return (decl.signature.input.kind === 'CompositeType' ? decl.signature.input.fields : []).some((f) => f.comptime)
}

// Whether an operand of a comparison is a type: a type parameter's, or a
// type written out (`T == u32`)
function isTypeOperand(expr: AST.Expr): boolean {
  return expr.kind === 'TypeExpr' || (expr.kind === 'IdentExpr' && /^[A-Z]/u.test(expr.name))
}

// The first part of an expression that is no compile-time constant, and how
// a message says what it is: a name, a call, or the expression itself.
function notConstantIn(expr: AST.Expr): { span: AST.Span; said: string } {
  let found: { span: AST.Span; said: string } | null = null
  const visit = (node: unknown): void => {
    if (found || node === null || typeof node !== 'object') return
    if (Array.isArray(node)) {
      for (const n of node) visit(n)
      return
    }
    const n = node as AST.Expr
    if (n.kind === 'IdentExpr') {
      found = { span: n.span, said: `'${n.name}' is not one` }
      return
    }
    if (n.kind === 'CallExpr') {
      found = { span: n.span, said: 'a call is not one' }
      return
    }
    for (const [key, value] of Object.entries(n)) if (key !== 'span') visit(value)
  }
  visit(expr)
  return found ?? { span: expr.span, said: 'this is not one' }
}

function boundSubst(bound: ReadonlyMap<string, ResolvedType>): Subst {
  return (name) => {
    const to = bound.get(name)
    if (!to) return undefined
    if (to.kind === 'comptime_int') return valueLiteral(name, to.value)
    return { kind: 'BoundType', name, type: to, span: { start: 0, end: 0 } }
  }
}

// The generic types applied in the body of another one, as expandTypeApply
// writes the body out, by the module whose names they are: the body names
// the types of its own module, while what was put in for its parameters is
// written in the module that applied it.
const expandedIn = new WeakMap<AST.TypeApply, CheckContext>()

// The generic types applied in a type, without going into the nodes in `skip`
// Whether a body has an if with a comptime condition, at any depth
function hasComptimeIf(node: unknown): boolean {
  if (Array.isArray(node)) return node.some(hasComptimeIf)
  if (node === null || typeof node !== 'object') return false
  const n = node as Record<string, unknown>
  if (n.kind === 'IfExpr' && hasComptimeCondition(n as unknown as AST.IfExpr)) return true
  return Object.entries(n).some(([k, v]) => k !== 'span' && hasComptimeIf(v))
}

function applicationsOutside(node: unknown, skip: ReadonlySet<object>, found: AST.TypeApply[] = []): AST.TypeApply[] {
  if (Array.isArray(node)) {
    for (const n of node) applicationsOutside(n, skip, found)
    return found
  }
  if (node === null || typeof node !== 'object' || node instanceof Uint8Array || skip.has(node)) return found
  if ((node as AST.Type).kind === 'TypeApply') found.push(node as AST.TypeApply)
  for (const [k, v] of Object.entries(node)) if (k !== 'span') applicationsOutside(v, skip, found)
  return found
}

// Each node of a generic's declaration with its copy in one instance. What
// the checker recorded by node is the instance's; the editor asks about the
// generic's own nodes, and finds the answer of an instance through this. The
// copy is cloneAst's: the same shape, save that the comptime parameters are
// gone from its parameter list.
export function instanceNodes(of: AST.FuncDecl, decl: AST.FuncDecl): Map<object, object> {
  const copies = new Map<object, object>()
  const pair = (node: unknown, copy: unknown): void => {
    if (Array.isArray(node) && Array.isArray(copy)) {
      const kept = node.length === copy.length ? node : node.filter((n) => !(n as AST.Field).comptime)
      kept.forEach((n, i) => {
        pair(n, copy[i])
      })
      return
    }
    if (node === null || copy === null || typeof node !== 'object' || typeof copy !== 'object' || node instanceof Uint8Array) return
    // An if with comptime conditions is, in the copy, the branch it chose
    // (decideComptimeIfs), or what is left of the chain, which is paired
    // with nothing: its shape is no longer the generic's.
    if ((node as AST.IfExpr).kind === 'IfExpr' && hasComptimeCondition(node as AST.IfExpr)) {
      const decided = (copy as AST.MatchExpr).comptimeIf
      if (!decided) return
      const ifExpr = node as AST.IfExpr
      const branches = [ifExpr.thenBranch, ...ifExpr.elifs.map((e) => e.thenBranch), ifExpr.else_]
      const taken = decided.taken < 0 ? null : branches[decided.taken]
      if (taken) pair(taken, (copy as AST.MatchExpr).arms[0].body)
      return
    }
    copies.set(node, copy)
    for (const [key, value] of Object.entries(node)) {
      if (key !== 'span') pair(value, (copy as Record<string, unknown>)[key])
    }
  }
  pair(of, decl)
  return copies
}

function editDistance(a: string, b: string): number {
  if (a.length === 0) return b.length
  if (b.length === 0) return a.length
  const dp = Array.from({ length: a.length + 1 }, (_, i) =>
    Array.from({ length: b.length + 1 }, (_, j) => (i === 0 ? j : j === 0 ? i : 0))
  )
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      dp[i][j] = a[i - 1] === b[j - 1]
        ? dp[i - 1][j - 1]
        : 1 + Math.min(dp[i - 1][j], dp[i][j - 1], dp[i - 1][j - 1])
    }
  }
  return dp[a.length][b.length]
}

const COMPARISON_OPS: ReadonlySet<string> = new Set(['==', '!=', '<', '>', '<=', '>='])
const SHIFT_OPS: ReadonlySet<string> = new Set(['<<', '>>', '<<<', '>>>'])
const BITWISE_OPS: ReadonlySet<string> = new Set(['&', '|', '^'])
const SATURATING_OPS: ReadonlySet<string> = new Set(['+|', '-|', '*|'])

function isComptimeNumber(t: ResolvedType): t is ResolvedType & { kind: 'comptime_int' | 'comptime_float' } {
  return t.kind === 'comptime_int' || t.kind === 'comptime_float'
}

// A single number or bool: what the arithmetic, bitwise and comparison
// operators work on.
function isScalar(t: ResolvedType): boolean {
  return t.kind === 'primitive' || isComptimeNumber(t)
}

// A ranged integer type (u32#8) as the plain type its values are held in (u32).
// The most bytes an array has (D9): a u32's worth.
const MAX_ARRAY_BYTES = 4294967295

// What is wrong with a length, if anything: a length is a u32's.
function lengthProblem(length: bigint): string | null {
  if (length < 0n) return `array length cannot be negative: it is ${length}`
  if (length > 4294967295n) return `array length ${length} is too large: an array has at most 4294967295 elements`
  return null
}

// What is wrong with a range bound for an unsigned type, if anything: it has
// a value below it, and no more values than its type.
function boundProblem(name: string, bound: bigint): string | null {
  if (bound < 1n) return `range bound must be at least 1: ${name}#${bound} has no values`
  const bits = BigInt(name.slice(1))
  if (bound > 1n << bits) return `range bound ${bound} is too large for ${name}, which has ${1n << bits} values`
  return null
}

// The bytes an array holds, where all its lengths are known
function arrayBytes(t: ResolvedType & { kind: 'array' }): number | null {
  if (!t.sizes || !t.sizes.every((s) => typeof s === 'number')) return null
  return byteSize(t)
}

function arrayTooLarge(t: ResolvedType, bytes: number): string {
  return `array ${typeToString(t)} is too large: ${bytes} bytes, more than the 4294967295 a 32-bit memory addresses`
}

// A message without the name it suggests (' — did you mean 'k'?')
function withoutHint(message: string): string {
  return message.replace(/ — did you mean '[^']*'\?/, '')
}

// The outermost annotations of an expression (42:u8), but for those of a type
// in it (sizeof)
// A range of a slice or a *[N]T whose bounds are proven: a plain slice
function provenRange(expr: AST.Expr, type: ResolvedType): boolean {
  return ungrouped(expr).kind === 'SliceExpr' && unwrap(type).kind === 'slice' && !isOptional(type)
}

// The casts in an expression, outermost first, not inside sizeof
function castsIn(expr: unknown, found: AST.Expr[] = []): AST.Expr[] {
  if (Array.isArray(expr)) {
    for (const e of expr) castsIn(e, found)
  } else if (expr !== null && typeof expr === 'object' && !(expr instanceof Uint8Array)) {
    const n = expr as { kind?: string }
    if (n.kind === 'SizeofExpr') return found
    if (n.kind === 'CastExpr' || (n.kind === 'CallExpr' && castOperand(n as AST.Expr))) {
      found.push(n as AST.Expr)
      return found
    }
    for (const [key, value] of Object.entries(n)) if (key !== 'span') castsIn(value, found)
  }
  return found
}

function annotationsIn(expr: unknown, found: AST.AnnotationExpr[] = []): AST.AnnotationExpr[] {
  if (Array.isArray(expr)) {
    for (const e of expr) annotationsIn(e, found)
  } else if (expr !== null && typeof expr === 'object' && !(expr instanceof Uint8Array)) {
    const n = expr as { kind?: string }
    if (n.kind === 'AnnotationExpr') {
      found.push(n as AST.AnnotationExpr)
      return found
    }
    if (n.kind === 'SizeofExpr') return found
    for (const [key, value] of Object.entries(n)) if (key !== 'span') annotationsIn(value, found)
  }
  return found
}

// The names an expression reads, for the one it cannot be computed without
// Whether an expression, or any part of it, is a node `is` says it is.
function holdsNode(expr: unknown, is: (node: { kind?: string }) => boolean): boolean {
  if (Array.isArray(expr)) return expr.some((e) => holdsNode(e, is))
  if (expr === null || typeof expr !== 'object' || expr instanceof Uint8Array) return false
  if (is(expr as { kind?: string })) return true
  return Object.entries(expr).some(([key, value]) => key !== 'span' && holdsNode(value, is))
}

// The names an expression reads, but none inside a node `skip` says to leave.
function unknownNames(expr: unknown, found: AST.IdentExpr[] = [], skip?: (node: { kind?: string }) => boolean): AST.IdentExpr[] {
  if (Array.isArray(expr)) {
    for (const e of expr) unknownNames(e, found, skip)
  } else if (expr !== null && typeof expr === 'object' && !(expr instanceof Uint8Array)) {
    const n = expr as { kind?: string }
    if (skip?.(n)) return found
    if (n.kind === 'IdentExpr') found.push(n as AST.IdentExpr)
    // A member's name and a type's are no names of values.
    if (n.kind === 'SizeofExpr') return found
    // Nor is a builtin's, called (min(a, b)): only its arguments are looked at.
    const call = n as Partial<AST.CallExpr>
    if (n.kind === 'CallExpr' && call.callee?.kind === 'IdentExpr' && BUILTIN_NAMES.has(call.callee.name)) return unknownNames(call.args, found, skip)
    for (const [key, value] of Object.entries(n)) if (key !== 'span' && key !== 'member') unknownNames(value, found, skip)
  }
  return found
}

// A name for a ranged integer is the range it names: without it, the type.
function stripMax(t: ResolvedType): ResolvedType {
  const u = unwrap(t)
  return u.kind === 'primitive' && u.max !== undefined ? primitive(u.name) : t
}

// What an operator or a compound assignment is told when it has no meaning
// for its operands: a struct, a tuple, a slice or an array on either side, or
// a pointer with something that is no address. The one place for the wording,
// which a generic's users meet whenever a type argument lacks an operator.
function noOperator(op: string, left: ResolvedType, right: ResolvedType): string {
  const said = `'${op}' cannot be applied to ${typeToString(left)} and ${typeToString(right)}`
  // A host reference is opaque: not even two of them are compared.
  const host = hostIn(left) ?? hostIn(right)
  if (!host) return said
  if (op !== '==' && op !== '!=') return `${said}: ${typeToString(host)} is a host reference, which has no value the module can compute with`
  return host.optional
    ? `${said}: ${typeToString(host)} is a host reference that may be none, which is only compared with 0, to ask whether it is`
    : `${said}: ${host.name} is a host reference, which is not compared (one that may be none, a ?${host.name}, is compared with 0)`
}

// Why an optional pointer, slice or host reference is not its plain form:
// it may be none, until it is resolved. Null for any other two types.
function unresolvedOptional(from: ResolvedType, to: ResolvedType): string | null {
  if (!isOptional(from) || isOptional(to) || !typeAssignable(to, unwrapOptional(from))) return null
  return `it may be none — resolve it with 'if let' or '??' first`
}

// "a" or "an", as a type's name is said: an Element, a Canvas
function article(name: string): string {
  return /^[aeiou]/i.test(name) ? 'an' : 'a'
}

// Why a constant that is not the literal 0 is no none of an optional host
// reference
function noneIsWritten(host: HostRT): string {
  return `none of a ${typeToString(host)} is written 0, the literal, and nothing computed is one`
}

// What to say where a host reference is asked a question it has no answer
// to (a condition, ??, if let, match): whether it is null, and how that is
// asked. Empty for any other type.
function nullQuestion(type: ResolvedType): string {
  const host = hostIn(type)
  if (!host) return ''
  const u = unwrap(type)
  if (u.kind !== 'host') return `: ${typeToString(type)} holds ${typeToString(host)}, a host reference`
  return u.optional
    ? `: ${typeToString(u)} is a host reference that may be none: ask with == 0 or != 0, or resolve it with if let or ??`
    : `: ${neverNull(u)}`
}

// Why 0, or a question of null, does not fit a plain host reference
function neverNull(host: HostRT): string {
  return `${article(host.name)} ${host.name} is never null (a host reference that may be null is a ?${host.name})`
}

// Why a variable of a type has no default, where it holds a plain host
// reference, or null
function noDefault(type: ResolvedType): string | null {
  const host = plainHostIn(type)
  if (!host) return null
  const shown = typeToString(type)
  return shown === host.name
    ? `${article(host.name)} ${host.name} has no default (a ?${host.name} starts as none)`
    : `${shown} holds ${host.name}, which has no default`
}

// What a global of a type with no default can be: no constant is a plain
// host reference, so one that holds it is imported, and the module's own
// holds an optional one.
function noConstant(type: ResolvedType): string {
  const host = plainHostIn(type)
  const name = host ? host.name : typeToString(type)
  return `and no constant is ${article(name)} ${name}: import the global from the host, or make it hold a ?${name}, which starts as none`
}

// Why an operator can't take an operand of this type, or null when it can.
function operandProblem(op: string, type: ResolvedType): string | null {
  const t = unwrap(type)
  if (t.kind === 'comptime_float' || isFloat(t)) {
    const integerOnly = op === '%' || BITWISE_OPS.has(op) || SHIFT_OPS.has(op) || SATURATING_OPS.has(op)
    return integerOnly ? `'${op}' needs integer operands, not ${typeToString(type)}` : null
  }
  if (isBool(t)) {
    const boolean = op === '==' || op === '!=' || BITWISE_OPS.has(op)
    return boolean ? null : `'${op}' cannot be applied to bool: cast it to an integer first`
  }
  const wide = t.kind === 'primitive' && (byteSize(t) ?? 0) >= 16
  if (wide && (op === '/' || op === '%' || SATURATING_OPS.has(op))) {
    return `'${op}' on ${typeToString(type)} is not supported yet`
  }
  return null
}

// Why a value of one type can't be cast to another, or null when it can. A
// cast converts between numbers, bools and addresses: single values. Anything
// else (a slice, a struct) can only be cast to a type it's already held as.
function castProblem(from: ResolvedType, to: ResolvedType): string | null {
  const f = unwrap(from)
  const t = unwrap(to)
  const single = (x: ResolvedType) => x.kind === 'primitive' || x.kind === 'pointer' || x.kind === 'func' || isComptimeNumber(x)
  const cannot = `cannot cast ${typeToString(from)} to ${typeToString(to)}`
  // An enum is cast to its own type alone: it is no number, and no number
  // is one of its values.
  if (f.kind === 'enum' || t.kind === 'enum') {
    if (f.kind === 'enum' && t.kind === 'enum' && typeEquals(f, t)) return null
    return f.kind === 'enum' ? `${cannot}: an enum is no number; match on it` : `${cannot}: an enum value is made by naming its variant`
  }
  // 0 is none for an optional slice, as it is for an optional pointer.
  if (f.kind === 'comptime_int' && f.value === 0n && t.kind === 'slice' && t.optional) return null
  // And 0 is none for an optional host reference.
  if (f.kind === 'comptime_int' && f.value === 0n && t.kind === 'host' && t.optional) return null
  if (!single(f) || !single(t)) {
    const same = !single(f) && !single(t) && typeAssignable(to, from) && sameRepresentation(f, t)
    return same ? null : cannot
  }
  const wide = (x: ResolvedType) => x.kind === 'primitive' && (byteSize(x) ?? 0) >= 16
  const float = (x: ResolvedType) => isFloat(x) || x.kind === 'comptime_float'
  if ((wide(f) && float(t)) || (float(f) && wide(t))) return `${cannot}: not supported yet`
  // An address is no float (#200), and an optional pointer may be none (#199)
  if ((f.kind === 'pointer' && float(t)) || (float(f) && t.kind === 'pointer')) return `${cannot}: an address is no float — cast through u32, (x as u32) as ${typeToString(to)}`
  if (f.kind === 'pointer' && f.optional && t.kind === 'pointer' && !t.optional) {
    return `${cannot}: it may be none — resolve it with 'if let' or '??' first, or cast its address, (p as u32) as ${typeToString(to)}`
  }
  // A bool is 0 or 1. Cutting a number down to its low bits doesn't make one
  // (256 isn't false), and which test is meant is for the program to say.
  if (isBool(t) && !isBool(f)) return `${cannot}: compare it instead (x != 0)`
  return null
}

// The operand of a cast: `x as T`, or `T(x)` with a primitive type.
function castOperand(expr: AST.Expr): AST.Expr | null {
  if (expr.kind === 'CastExpr') return expr.expr
  if (expr.kind !== 'CallExpr' || expr.callee.kind !== 'IdentExpr' || !PRIMITIVE_NAMES.has(expr.callee.name)) return null
  const args = expr.args.filter((a) => a.value !== null)
  return args.length === 1 ? args[0].value : null
}

// A constant as a type holds it: an integer wrapped to the type's width and
// sign, a float rounded to it. Any other type holds the value as it is.
function constantIn(value: ComptimeValue, type: ResolvedType): ComptimeValue {
  const t = unwrap(type)
  if (t.kind !== 'primitive' || isBool(t) || (value.kind !== 'int' && value.kind !== 'float')) return value
  if (isFloat(t)) {
    if (t.name === 'f64') return { kind: 'float', value: Number(value.value) }
    return { kind: 'float', value: value.kind === 'int' ? nearestF32(value.value) : f32Of(value) }
  }
  if (value.kind === 'float') return value
  const bits = (byteSize(t) ?? 4) * 8
  return { kind: 'int', value: isSigned(t) ? BigInt.asIntN(bits, value.value) : BigInt.asUintN(bits, value.value) }
}

// The f32 nearest an integer. Past 53 bits a double is already rounded, and
// rounding it again can land on the other side of a tie. So keep 53 bits,
// the lowest of them set if any bit below it is: that rounds as the integer does.
function nearestF32(n: bigint): number {
  const size = n < 0n ? -n : n
  const cut = BigInt(Math.max(0, size.toString(2).length - 53))
  const sticky = (size & ((1n << cut) - 1n)) !== 0n ? 1n : 0n
  const nearest = Math.fround(Number(((size >> cut) | sticky) << cut))
  return n < 0n ? -nearest : nearest
}

// What a cast makes of a constant: the value its conversion gives at run
// time (10.2). Null where there isn't one to give: a float outside the
// integer type traps, and an address is only known once data is laid out.
function castConstant(value: ComptimeValue, to: ResolvedType): ComptimeValue | null {
  const t = unwrap(to)
  if (value.kind === 'data_ptr') return null
  if (isBool(t)) return value.kind === 'bool' ? value : null
  // A float operand of no type of its own (a literal, an untyped def) is an
  // f64 at run time, which the cast rounds: its f32 is that of the f64, not
  // the one nearest its decimals (decimalF32). One typed f32 is already
  // that f32.
  const number: ComptimeValue = value.kind === 'bool' ? { kind: 'int', value: value.value ? 1n : 0n } : value.kind === 'float' ? { kind: 'float', value: value.value } : value
  if (number.kind === 'float' && !isFloat(t)) {
    // Toward zero, into the i32 or i64 the type is held in, then cut to the type.
    const whole = Math.trunc(number.value)
    const bits = (byteSize(t) ?? 4) > 4 ? 64 : 32
    const [low, high] = isSigned(t) ? [-(2 ** (bits - 1)), 2 ** (bits - 1)] : [0, 2 ** bits]
    if (!(whole >= low && whole < high)) return null
    return constantIn({ kind: 'int', value: BigInt(whole) }, to)
  }
  return constantIn(number, to)
}

// The width a shift of this type is done in, which its count is taken
// modulo: that of the wasm integer the value is held in (32 bits for a u8),
// or of the whole of a wide integer, whose helpers do the same. None for a
// constant's own type.
function shiftWidth(type: ResolvedType | undefined): number | null {
  const t = type && unwrap(type)
  const size = t?.kind === 'primitive' && isInteger(t) ? byteSize(t) : null
  return size === null ? null : size <= 4 ? 32 : size * 8
}

// Whether a type holds an address whole: a pointer, or a 32-bit integer.
function holdsAddress(type: ResolvedType | undefined): boolean {
  const t = type && unwrap(type)
  return t?.kind === 'pointer' || (t?.kind === 'primitive' && (t.name === 'i32' || t.name === 'u32'))
}

// The type a slice literal's bytes are counted in, to give its length: its
// element. Null when each element is a literal of its own (a slice, an array
// or a pointer), and the literal is the list of them.
function countedElement(element: ResolvedType): ResolvedType | null {
  const kind = unwrap(element).kind
  return kind === 'slice' || kind === 'array' || kind === 'pointer' ? null : element
}

// The integer type a constant has as an address or an offset from one: 32
// bits, signed only when it's negative.
function addressType(constant: ResolvedType & { kind: 'comptime_int' }): ResolvedType {
  return primitive(constant.value < 0n ? 'i32' : 'u32')
}

// The wasm value(s) a primitive is held in: bool and the integers up to 32
// bits share an i32.
function representation(t: ResolvedType & { kind: 'primitive' }): string {
  if (t.name === 'f32' || t.name === 'f64') return t.name
  const size = byteSize(t) ?? 4
  return size <= 4 ? 'i32' : `i${size * 8}`
}

// Whether a value of one type can be used as another it's assignable to
// without converting any of the wasm values it's held in.
function sameRepresentation(from: ResolvedType, to: ResolvedType): boolean {
  const a = unwrap(from)
  const b = unwrap(to)
  // A slice is two values, a pointer to an array one
  if ((a.kind === 'slice') !== (b.kind === 'slice')) return false
  if (a.kind === 'primitive' && b.kind === 'primitive') return representation(a) === representation(b)
  if (a.kind === 'tuple' && b.kind === 'tuple') {
    return a.fields.every((f, i) => b.fields[i] !== undefined && sameRepresentation(f.type, b.fields[i].type))
  }
  if (a.kind === 'array' && b.kind === 'array') return sameRepresentation(a.element, b.element)
  return true
}

function isUnsignedName(name: string): boolean {
  return name.startsWith('u')
}

// One past the largest value an unsigned primitive can hold (u8 → 256), or
// null for types that aren't unsigned integers.
function unsignedLimit(t: ResolvedType): bigint | null {
  if (t.kind !== 'primitive' || !isUnsignedName(t.name)) return null
  const bits = Number(t.name.slice(1))
  return Number.isFinite(bits) && bits > 0 ? 1n << BigInt(bits) : null
}

// One branch of an if or match, with the type of its value.
type Branch = { body: AST.FuncBody | AST.Expr; type: ResolvedType }

// A name a pattern binds: its type, and where it is written
type Binding = { name: string; type: ResolvedType; at: number }

// The matches on an enum that handle every variant, or have a _ arm: no
// value falls through one (exprTerminates). A check keeps its own
// (CheckContext.exhaustive).
type Exhaustive = { has(match: AST.MatchExpr): boolean }

// Whether a branch's value is an array literal with no type of its own that
// is to be laid out in memory as the pointer or slice the branches are.
function laidOutLiteral(value: AST.Expr, own: ResolvedType, type: ResolvedType): boolean {
  const literal = ungrouped(value)
  const to = unwrap(type)
  const from = unwrap(own)
  return (literal.kind === 'ArrayExpr' || literal.kind === 'RepeatExpr' || addressedArray(value) !== null)
    && (from.kind === 'comptime_array' || from.kind === 'comptime_list')
    && (to.kind === 'slice' || to.kind === 'pointer')
}

// The array literal `&` lays out, `&[1, 2]` (also in parentheses); null for
// anything else.
function addressedArray(value: AST.Expr): AST.ArrayExpr | AST.RepeatExpr | null {
  const e = ungrouped(value)
  if (e.kind !== 'UnaryExpr' || e.op !== '&') return null
  const literal = addressedLiteral(e.operand)
  return literal.kind === 'ArrayExpr' || literal.kind === 'RepeatExpr' ? literal : null
}

// What to write instead where a type parameter that is a fixed array made a
// table (2.5): rows in place are a struct's array field, or say pointers.
function rowsAdvice(row: ResolvedType): string {
  const text = typeToString(row)
  return `for packed rows use a struct with an array field, (cells: ${text}), or *${text} for the pointers`
}

// Whether a literal with no type written has to be converted to the type it
// settled on (settleLiteral): it holds slices, or it writes out rows, each of
// which has to be a row of that type.
function settles(expr: AST.Expr, type: ResolvedType): boolean {
  return holdsSlice(type) || writesRows(expr)
}

// An array literal of array literals, itself or as an element of a tuple.
function writesRows(expr: AST.Expr): boolean {
  const value = ungrouped(expr)
  if (value.kind === 'TupleExpr') return value.elements.some((e) => e.value !== null && writesRows(e.value))
  return value.kind === 'ArrayExpr' && value.elements.some((e) => {
    const element = ungrouped(e)
    return element.kind === 'ArrayExpr' || element.kind === 'RepeatExpr' || writesRows(element)
  })
}

// Whether a value of this type holds a slice in registers: is one, or has one
// as an element of a fixed array or as a field. (A type that holds itself by
// value is an error of its own: `seen` only keeps this from going round.)
function holdsSlice(t: ResolvedType, seen = new Set<ResolvedType>()): boolean {
  const u = unwrap(t)
  if (seen.has(u)) return false
  seen.add(u)
  if (u.kind === 'slice') return true
  if (u.kind === 'array') return isValueArray(u) && holdsSlice(u.element, seen)
  if (u.kind === 'tuple') return u.fields.some((f) => holdsSlice(f.type, seen))
  return false
}

// === Nested functions: what a body names (reference 3.4, N13) ===

// The keys of a node that hold no code of the body: its place, the types it
// writes (in an instance's copy a type can be a resolved type, which can
// refer to itself), a signature, and the patterns and bindings that declare
// names rather than use them.
const NOT_CODE = new Set(['span', 'type', 'signature', 'pattern', 'patterns', 'binding'])

// The functions declared in a body, at any depth, and those nested in them,
// that are checked as nested functions: not one without a name or a generic
// one, which is refused before its signature is read (checkNestedDecl)
function nestedDeclsIn(body: unknown): AST.FuncDecl[] {
  const found: AST.FuncDecl[] = []
  const walk = (node: unknown): void => {
    if (Array.isArray(node)) {
      for (const n of node) walk(n)
      return
    }
    if (!node || typeof node !== 'object') return
    if ((node as { kind?: string }).kind === 'FuncDecl') {
      const decl = node as AST.FuncDecl
      if (!decl.ident || isGenericDecl(decl)) return
      found.push(decl)
    }
    for (const child of codeEntries(node)) walk(child)
  }
  walk(body)
  return found
}

function codeEntries(node: object): unknown[] {
  if (ArrayBuffer.isView(node)) return []
  return Object.entries(node).flatMap(([k, v]) => (NOT_CODE.has(k) || !v || typeof v !== 'object' ? [] : [v]))
}

// The variable an assignment target is a part of, or that a range or an
// element through it is taken of: x in x, p.x, s[i], q.*.x
function targetRoot(target: AST.LValue): AST.IdentExpr | null {
  let t = target as AST.Expr | AST.Pattern
  while (t.kind === 'MemberExpr' || t.kind === 'IndexExpr' || t.kind === 'SliceExpr' || t.kind === 'GroupExpr') {
    t = t.kind === 'GroupExpr' ? t.expr : t.object
  }
  return t.kind === 'IdentExpr' ? t : null
}

// Whether assigning to `target` assigns the variable at its root (N13): each
// step from the root is a field or a tuple element of a struct or tuple, an
// index of a fixed array, or the ptr or len of a slice, all of them held in
// the variable's registers. A step through memory (.*, a type view, a range,
// an index of a slice or of what a pointer points to, a field of what a
// pointer points to) writes memory, and only reads the variable.
function assignsItsRoot(target: AST.LValue, rootType: ResolvedType): boolean {
  const steps: AST.Expr[] = []
  let t = target as AST.Expr | AST.Pattern
  while (t.kind === 'MemberExpr' || t.kind === 'IndexExpr' || t.kind === 'SliceExpr' || t.kind === 'GroupExpr') {
    if (t.kind !== 'GroupExpr') steps.push(t)
    t = t.kind === 'GroupExpr' ? t.expr : t.object
  }
  if (t.kind !== 'IdentExpr') return false
  let type = rootType
  for (let i = steps.length - 1; i >= 0; i--) {
    const step = steps[i]
    const u = unwrap(type)
    if (step.kind === 'MemberExpr' && u.kind === 'tuple' && (step.member.kind === 'field' || step.member.kind === 'index')) {
      const m = step.member
      const f = m.kind === 'field' ? u.fields.find((g) => g.name === m.name) : u.fields[m.value]
      if (!f) return false
      type = f.type
    } else if (step.kind === 'MemberExpr' && u.kind === 'slice' && step.member.kind === 'field' && (step.member.name === 'ptr' || step.member.name === 'len')) {
      type = primitive('u32')
    } else if (step.kind === 'IndexExpr' && u.kind === 'array' && isValueArray(u)) {
      type = u.element
    } else {
      return false
    }
  }
  return true
}

// The names a set pattern assigns, with where each stands
function setPatternNames(pattern: AST.Pattern, found: { name: string; at: number }[] = []): { name: string; at: number }[] {
  if (pattern.kind === 'IdentPattern') found.push({ name: pattern.name, at: pattern.span.start })
  else {
    for (const e of pattern.elements) {
      if (e.kind === 'positional') setPatternNames(e.pattern, found)
      else found.push({ name: e.binding ?? e.field, at: namedPartAt(e) })
    }
  }
  return found
}

// What a nested function's body names, with the bodies of the functions
// nested in it (N13): every name that stands for a value (an operand, an
// argument, a receiver, a callee, the root of an assignment target, a name
// in a set pattern, the name of a shorthand argument), the names called as
// methods, and the assignment targets with the names they assign through.
interface BodyNames {
  values: Map<string, number[]>
  methods: Set<string>
  targets: { root: string; target: AST.LValue | null }[]
}

function namesInBody(body: AST.FuncBody): BodyNames {
  const names: BodyNames = { values: new Map(), methods: new Set(), targets: [] }
  const add = (name: string, at: number) => {
    const list = names.values.get(name)
    if (list) list.push(at)
    else names.values.set(name, [at])
  }
  const walk = (node: unknown): void => {
    if (Array.isArray(node)) {
      for (const n of node) walk(n)
      return
    }
    if (!node || typeof node !== 'object') return
    const n = node as { kind?: string }
    switch (n.kind) {
      case 'IdentExpr': {
        const e = node as AST.IdentExpr
        add(e.name, e.span.start)
        return
      }
      case 'Arg': {
        const a = node as AST.Arg
        if (!a.value && a.name) add(a.name, a.span.start)
        else walk(a.value)
        return
      }
      case 'SetStmt': {
        const st = node as AST.SetStmt
        for (const { name, at } of setPatternNames(st.pattern)) {
          add(name, at)
          names.targets.push({ root: name, target: null })
        }
        walk(st.value)
        return
      }
      case 'AssignmentStmt': {
        const st = node as AST.AssignmentStmt
        const root = targetRoot(st.target)
        if (root) names.targets.push({ root: root.name, target: st.target })
        walk(st.target)
        walk(st.value)
        return
      }
      case 'CallExpr': {
        const call = node as AST.CallExpr
        if (call.callee.kind === 'MemberExpr' && call.callee.member.kind === 'field') names.methods.add(call.callee.member.name)
        break
      }
      case 'FuncDecl':
        walk((node as AST.FuncDecl).body)
        return
      case 'TypeFuncDecl':
        return
    }
    for (const child of codeEntries(node)) walk(child)
  }
  walk(body)
  return names
}

// The names a function's body uses (as namesInBody counts them) that the
// function does not declare itself where the use is, with the offsets of
// those uses: not a parameter, a named result or a `let` of the function or
// of a nested function the use is in (all seen in the whole of their
// function), nor a nested function declared in one of them, nor the
// binding of a `for`, an `if let`, an `elif let` or a match arm around the
// use. Method names and assignment roots count too, with no offset of their
// own.
function freeNamesOf(decl: AST.FuncDecl): Map<string, number[]> {
  const free = new Map<string, number[]>()
  const use = (name: string, bound: ReadonlySet<string>, at?: number) => {
    if (bound.has(name)) return
    const list = free.get(name) ?? []
    if (at !== undefined) list.push(at)
    free.set(name, list)
  }
  const with_ = (bound: ReadonlySet<string>, names: Iterable<string>): ReadonlySet<string> => {
    const more = new Set(bound)
    for (const n of names) more.add(n)
    return more
  }
  const matchedNames = (p: AST.MatchPattern, found: string[] = []): string[] => {
    if (p.kind === 'binding') found.push(p.name)
    else if (p.kind === 'constructor' || p.kind === 'tuple') {
      for (const e of p.elements) {
        if (e.kind === 'namedShort') found.push(e.field)
        else matchedNames(e.pattern, found)
      }
    }
    return found
  }
  // The names a function declares for the whole of itself: its parameters,
  // named results, lets, and the nested functions declared in it
  const functionNames = (d: AST.FuncDecl): string[] => {
    const found: string[] = []
    for (const t of [d.signature.input, d.signature.output]) {
      if (t.kind === 'CompositeType') for (const f of t.fields) if (f.ident) found.push(f.ident)
    }
    const lets = (node: unknown): void => {
      if (Array.isArray(node)) {
        for (const n of node) lets(n)
        return
      }
      if (!node || typeof node !== 'object') return
      const n = node as { kind?: string }
      if (n.kind === 'FuncDecl') {
        const inner = node as AST.FuncDecl
        if (inner.ident) found.push(inner.ident)
        return
      }
      if (n.kind === 'TypeFuncDecl') return
      if (n.kind === 'LetStmt') for (const { name } of setPatternNames((node as AST.LetStmt).pattern)) found.push(name)
      for (const child of codeEntries(node)) lets(child)
    }
    lets(d.body)
    return found
  }
  const walk = (node: unknown, bound: ReadonlySet<string>): void => {
    if (Array.isArray(node)) {
      for (const n of node) walk(n, bound)
      return
    }
    if (!node || typeof node !== 'object') return
    const n = node as { kind?: string }
    switch (n.kind) {
      case 'IdentExpr': {
        const e = node as AST.IdentExpr
        use(e.name, bound, e.span.start)
        return
      }
      case 'Arg': {
        const a = node as AST.Arg
        if (!a.value && a.name) use(a.name, bound, a.span.start)
        else walk(a.value, bound)
        return
      }
      case 'SetStmt': {
        const st = node as AST.SetStmt
        for (const { name, at } of setPatternNames(st.pattern)) use(name, bound, at)
        walk(st.value, bound)
        return
      }
      case 'AssignmentStmt': {
        const st = node as AST.AssignmentStmt
        const root = targetRoot(st.target)
        if (root) use(root.name, bound)
        walk(st.target, bound)
        walk(st.value, bound)
        return
      }
      case 'CallExpr': {
        const call = node as AST.CallExpr
        if (call.callee.kind === 'MemberExpr' && call.callee.member.kind === 'field') use(call.callee.member.name, bound)
        break
      }
      case 'FuncDecl': {
        const d = node as AST.FuncDecl
        walk(d.body, with_(bound, functionNames(d)))
        return
      }
      case 'TypeFuncDecl':
        return
      case 'ForStmt': {
        const st = node as AST.ForStmt
        walk(st.iterable, bound)
        walk(st.body, with_(bound, forNames(st.binding).map((b) => b.name)))
        return
      }
      case 'IfExpr':
      case 'ElifBranch': {
        const e = node as AST.IfExpr | AST.ElifBranch
        if (!e.pattern) break
        walk(e.condition, bound)
        walk(e.thenBranch, with_(bound, matchedNames(e.pattern)))
        if (e.kind === 'IfExpr') {
          walk(e.elifs, bound)
          walk(e.else_, bound)
        }
        return
      }
      case 'MatchArm': {
        const arm = node as AST.MatchArm
        walk(arm.body, with_(bound, arm.patterns.flatMap((p) => matchedNames(p))))
        return
      }
    }
    for (const child of codeEntries(node)) walk(child, bound)
  }
  walk(decl.body, new Set(functionNames(decl)))
  return free
}

// The first of a function's declarations of a name (ownNamesOf), of those
// before `at`: the one a message refusing a later one names.
function firstOwnBefore(own: readonly OwnName[], at: number): OwnName | undefined {
  return own.reduce<OwnName | undefined>((first, e) => (e.at < at && (!first || e.at < first.at) ? e : first), undefined)
}

// The names a function declares itself, wherever in it, with where (N8):
// its parameters and named results, the variables its body declares, and
// its nested functions with the block each is seen in. The names declared
// in its nested functions are theirs. At the top of a test, its functions
// are those of a block, and what else is declared there beside the
// statements (defs, data, imports, tests) is not counted.
function ownNamesOf(
  signature: AST.FuncSignature | null, body: AST.FuncBody | readonly AST.TestItem[], span: AST.Span, nameAt: (decl: AST.FuncDecl) => number,
): Map<string, OwnName[]> {
  const names = new Map<string, OwnName[]>()
  const add = (name: string, at: number, block: AST.Span, func: AST.FuncDecl | null = null, from = at) => {
    const list = names.get(name)
    if (list) list.push({ at, func, block, from })
    else names.set(name, [{ at, func, block, from }])
  }
  for (const t of signature ? [signature.input, signature.output] : []) {
    if (t.kind === 'CompositeType') for (const f of t.fields) if (f.ident && !f.comptime) add(f.ident, f.span.start, span)
  }
  const pattern = (p: AST.Pattern, block: AST.Span) => {
    if (p.kind === 'IdentPattern') add(p.name, p.span.start, block)
    else {
      for (const e of p.elements) {
        if (e.kind === 'positional') pattern(e.pattern, block)
        else add(e.binding ?? e.field, namedPartAt(e), block)
      }
    }
  }
  const matched = (p: AST.MatchPattern, at: number, block: AST.Span) => {
    if (p.kind === 'binding') add(p.name, p.span?.start ?? at, block)
    else if (p.kind === 'constructor' || p.kind === 'tuple') {
      for (const e of p.elements) {
        if (e.kind === 'namedShort') add(e.field, e.span?.start ?? at, block)
        else matched(e.pattern, at, block)
      }
    }
  }
  const walk = (node: unknown, block: AST.Span): void => {
    if (Array.isArray(node)) {
      for (const n of node) walk(n, block)
      return
    }
    if (!node || typeof node !== 'object') return
    const n = node as { kind?: string }
    switch (n.kind) {
      case 'FuncDecl': {
        const d = node as AST.FuncDecl
        if (d.ident) add(d.ident, nameAt(d), block, d)
        return
      }
      case 'TypeFuncDecl':
        return
      case 'Block': {
        const b = node as AST.Block
        const from = nestedGroup(b.stmts)[0]?.span.start
        for (const st of b.stmts) {
          if (st.kind === 'FuncDecl' && st.ident && from !== undefined && !isGenericDecl(st)) add(st.ident, nameAt(st), b.span, st, from)
          else walk(st, b.span)
        }
        return
      }
      case 'LetStmt':
        pattern((node as AST.LetStmt).pattern, block)
        break
      case 'ForStmt':
        for (const { name, offset } of forNames((node as AST.ForStmt).binding)) add(name, offset, block)
        break
      case 'IfExpr':
      case 'ElifBranch': {
        const p = (node as AST.IfExpr | AST.ElifBranch).pattern
        if (p) matched(p, (node as AST.IfExpr).span.start, block)
        break
      }
      case 'MatchArm':
        for (const p of (node as AST.MatchArm).patterns) matched(p, (node as AST.MatchArm).span.start, block)
        break
    }
    for (const child of codeEntries(node)) walk(child, block)
  }
  if (Array.isArray(body)) {
    const items = body as readonly AST.TestItem[]
    const from = nestedGroup(items.filter((item): item is AST.FuncDecl => item.kind === 'FuncDecl'))[0]?.span.start
    for (const item of items) {
      if (item.kind === 'FuncDecl' && item.ident && from !== undefined && !isGenericDecl(item)) add(item.ident, nameAt(item), span, item, from)
      else if (STATEMENT_KINDS.has(item.kind)) walk(item, span)
    }
  } else {
    walk(body, (body as AST.FuncBody).kind === 'Block' ? (body as AST.FuncBody).span : span)
  }
  return names
}

// The nested functions a block declares, in order: those that are seen
// from the first of them to the end of the block, and call each other in
// any order (N5). One without a name, or generic, is refused and none.
function nestedGroup(stmts: readonly AST.Statement[]): AST.FuncDecl[] {
  return stmts.filter((st): st is AST.FuncDecl => st.kind === 'FuncDecl' && !!st.ident && !isGenericDecl(st))
}

// The kinds of statement, which a test's body holds among its declarations
const STATEMENT_KINDS: ReadonlySet<string> = new Set<AST.Statement['kind']>([
  'LetStmt', 'SetStmt', 'WhileStmt', 'ForStmt', 'LoopStmt', 'ReturnStmt', 'BreakStmt',
  'DeferStmt', 'ContinueStmt', 'AssertStmt', 'AssignmentStmt', 'ExpressionStmt',
])

// How many returns, breaks and continues there are in some code, at any
// depth: at most the exits that write a deferred expression out again.
// Types are left out: a type in an instance's copy can be a resolved type,
// which can refer to itself; and so are the bytes of a literal. `known`
// holds the counts of the nodes counted already, so that each node of a
// function is counted once however many defers it follows.
function exitsIn(node: unknown, known: WeakMap<object, number>): number {
  if (!node || typeof node !== 'object' || ArrayBuffer.isView(node)) return 0
  const seen = known.get(node)
  if (seen !== undefined) return seen
  let n = 0
  if (Array.isArray(node)) {
    for (const item of node) n += exitsIn(item, known)
  } else {
    const kind = (node as { kind?: unknown }).kind
    if (kind === 'ReturnStmt' || kind === 'BreakStmt' || kind === 'ContinueStmt') n = 1
    for (const [key, child] of Object.entries(node)) {
      if (key !== 'span' && key !== 'type' && key !== 'signature' && typeof child === 'object') n += exitsIn(child, known)
    }
  }
  n = Math.min(n, Number.MAX_SAFE_INTEGER)
  known.set(node, n)
  return n
}

// The expression inside (x), which parses as a group or a one-element tuple.
function groupedExpr(expr: AST.Expr): AST.Expr | null {
  if (expr.kind === 'GroupExpr') return expr.expr
  if (expr.kind === 'TupleExpr' && expr.elements.length === 1 && !expr.elements[0].name) return expr.elements[0].value
  return null
}

// What a name a `for`, an `if let` or a match arm cannot bind is, as the
// error says: a variable, a `def` or `data` block, or a comptime function
// parameter. Null for a name it can hide: a function's.
function takenName(sym: Symbol): string | null {
  switch (sym.kind) {
    case 'param':
      return 'a parameter'
    case 'return':
      return 'a named result'
    case 'global':
      return 'a global'
    case 'local':
      return sym.binding === 'loop' ? 'a loop variable in scope'
        : sym.binding === 'if let' ? 'an if let binding in scope'
        : sym.binding === 'match' ? 'a match binding in scope'
        : 'a variable in scope'
    case 'def':
      return sym.valueParam ? 'a comptime value parameter' : sym.value.kind === 'data_ptr' ? 'a data block' : 'a def'
    case 'func':
      // A comptime function parameter, in an instance.
      return sym.alias ? 'a parameter' : null
    default:
      return null
  }
}

// The variables an instance takes for the functions given for its comptime
// function parameters (N30): those the first one captures in its order, then
// those of the next not listed yet, and so on; and of them those some given
// function writes, in the same order.
function hiddenCaptures(args: readonly ComptimeValue[]): CaptureSets {
  const captures: CapturedVar[] = []
  const written = new Set<number>()
  for (const arg of args) {
    if (arg.kind !== 'func' || !arg.sets) continue
    for (const v of arg.sets.captures) if (!captures.some((c) => c.id === v.id)) captures.push(v)
    for (const v of arg.sets.writes) written.add(v.id)
  }
  return { captures, writes: captures.filter((v) => written.has(v.id)) }
}

// A name a pattern binds twice, `Rgb(r, r, _)`, is refused as a name that
// clashes is, said through `error`; the names given back are declared once,
// as refused values (onceEach).
function boundTwice(pattern: AST.MatchPattern, kind: BindingKind, clashes: Set<string>, error: (message: string) => void, where: (at: number) => string): string[] {
  const first = new Map<string, number>()
  const twice: string[] = []
  for (const { name, at } of patternBindings(pattern)) {
    const seen = first.get(name)
    if (seen === undefined) {
      first.set(name, at)
      continue
    }
    if (clashes.has(name) || twice.includes(name)) continue
    twice.push(name)
    const what = kind === 'if let' ? 'an if let binding' : 'a match binding'
    error(`'${name}' is already declared: ${what} cannot reuse the name of another in its pattern${where(seen)}`)
  }
  return twice
}

// The bindings of a pattern with each name once: a name bound twice
// (`twice`) is declared once, as a refused value.
function onceEach<B extends { name: string; type: ResolvedType }>(bindings: B[], twice: Set<string> | string[]): B[] {
  const repeated = new Set(twice)
  const seen = new Set<string>()
  return bindings.flatMap((b) => {
    if (!repeated.has(b.name)) return [b]
    if (seen.has(b.name)) return []
    seen.add(b.name)
    return [{ ...b, type: RECOVERY }]
  })
}

// A pattern as it is written, for a message
function patternText(pattern: AST.MatchPattern): string {
  const part = (e: AST.MatchPatternElement) => (e.kind === 'namedShort' ? `${e.field}:` : e.kind === 'named' ? `${e.field}: ${patternText(e.pattern)}` : patternText(e.pattern))
  switch (pattern.kind) {
    case 'binding':
      return pattern.name
    case 'variant':
      return pattern.type
    case 'constructor':
      return `${pattern.type}(${pattern.elements.map(part).join(', ')})`
    case 'tuple':
      return `(${pattern.elements.map(part).join(', ')})`
    case 'wildcard':
      return '_'
    case 'literal':
      return pattern.value.kind === 'int' ? String(pattern.value.value) : pattern.value.kind === 'float' ? String(pattern.value.value) : pattern.value.kind === 'bool' ? String(pattern.value.value) : '...'
  }
}

// The let pattern that takes apart what a struct pattern names: (x, y)
function structPatternHint(pattern: AST.MatchPattern & { kind: 'constructor' }): string {
  return `(${pattern.elements.map((e, i) => (e.kind === 'positional' ? (e.pattern.kind === 'binding' ? e.pattern.name : `_${i}`) : `${e.field}:`)).join(', ')})`
}

// The names a match pattern binds, wherever they are in it, with where each
// is defined: where the name stands, a field written alone's too (`at`, where
// its arm starts, for a pattern made without places)
function patternBindings(pattern: AST.MatchPattern, at = 0): { name: string; at: number }[] {
  switch (pattern.kind) {
    case 'binding':
      return [{ name: pattern.name, at: pattern.span?.start ?? at }]
    case 'constructor':
    case 'tuple':
      return pattern.elements.flatMap((e) => (e.kind === 'namedShort' ? [{ name: e.field, at: e.span?.start ?? at }] : patternBindings(e.pattern, at)))
    default:
      return []
  }
}

// Why a global imported from the host is not assigned to
const READ_ONLY_IMPORT = 'a global imported from the host is read-only (its value is the host\'s, given once)'

// A loop's counter, index and element are read-only (#232)
function isLoopVariable(sym: Symbol | undefined): boolean {
  return sym?.kind === 'local' && sym.binding === 'loop'
}
const READ_ONLY_LOOP = 'a loop variable is read-only: copy it into a let to change it'

// Why a name cannot be assigned to: what it is, where that is not plain
function notAVariable(sym: Symbol): string {
  return sym.kind === 'def' && sym.valueParam ? 'it is a comptime value parameter' : 'it is not a variable'
}

// A name that holds a value in registers, which `=` and `set` can replace.
function isVariable(sym: Symbol): sym is Extract<Symbol, { kind: 'local' | 'param' | 'return' | 'global' }> {
  return sym.kind === 'local' || sym.kind === 'param' || sym.kind === 'return' || sym.kind === 'global'
}

// `expr` without the parentheses around it, however many there are.
function ungrouped(expr: AST.Expr): AST.Expr {
  const inner = groupedExpr(expr)
  return inner ? ungrouped(inner) : expr
}

// Whether an expression is a number as written, with its type written
// (0:f32) or not
function isNumberLiteral(expr: AST.Expr): boolean {
  let e = ungrouped(expr)
  while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
  return e.kind === 'LiteralExpr' && (e.value.kind === 'int' || e.value.kind === 'float')
}

// What to say of a struct value whose fields are those of the struct
// wanted, in another order: only a literal gives fields by name.
function reordered(from: ResolvedType, to: ResolvedType, shown: string): string {
  if (from.kind !== 'tuple' || to.kind !== 'tuple' || from.fields.length !== to.fields.length) return ''
  const names = (t: TupleRT) => t.fields.map((f) => f.name)
  const [a, b] = [names(from), names(to)]
  if (a.some((name) => name === null) || a.every((name, i) => name === b[i])) return ''
  if (!a.every((name) => b.includes(name)) || new Set(a).size !== a.length) return ''
  return `: its fields have the names of ${shown}'s in another order, and only a literal gives fields by name; give the value the type ${shown} where it is made`
}

// Names as a list is said: `x`, `x and y`, `x, y and z`.
function spoken(names: string[], last = 'and'): string {
  return names.length > 1 ? `${names.slice(0, -1).join(', ')} ${last} ${names.at(-1)}` : names.join('')
}

// What an enum's own name, written as a value, is told: it is no value, and
// its values are its variants.
function enumAsValue(name: string, e: EnumRT): string {
  return `'${name}' is an enum: a value of it is one of its variants (${spoken(e.variants.map((v) => v.name), 'or')})`
}

// How a payload variant is written with its payload: its fields by name, or
// by type where they have none (Rgb(r, g, b), Number(f64))
function variantForm(v: EnumVariantRT): string {
  return `${v.name}(${(v.fields ?? []).map((f) => f.name ?? typeToString(f.type)).join(', ')})`
}

// A tuple literal with names among its elements, in parentheses or not: it
// gives the fields of a struct by name.
function namedLiteral(expr: AST.Expr): boolean {
  const value = ungrouped(expr)
  return value.kind === 'TupleExpr' && value.elements.some((element) => element.name !== null)
}

// Whether a named literal is the value of `expr`, or the value of one of the
// branches of an if or a match `expr` is.
function givesNamedLiteral(expr: AST.Expr): boolean {
  const value = ungrouped(expr)
  if (value.kind === 'IfExpr') {
    const bodies = [value.thenBranch, ...value.elifs.map((elif) => elif.thenBranch), value.else_]
    return bodies.some((body) => body !== null && bodyGivesNamedLiteral(body))
  }
  if (value.kind === 'MatchExpr') {
    return value.arms.some((arm) =>
      arm.body.kind === 'Block' || arm.body.kind === 'ArrowBody' ? bodyGivesNamedLiteral(arm.body) : givesNamedLiteral(arm.body))
  }
  return namedLiteral(value)
}

function bodyGivesNamedLiteral(body: AST.FuncBody): boolean {
  if (body.kind === 'ArrowBody') return givesNamedLiteral(body.expr)
  const last = body.stmts.at(-1)
  return last?.kind === 'ExpressionStmt' && givesNamedLiteral(last.expr)
}

// What `&` takes the address of, through parentheses and a type annotation:
// `&(8)` and `&(8:i32)` lay out the literal 8, as `&8` does.
export function addressedLiteral(operand: AST.Expr): AST.Expr {
  const inner = ungrouped(operand)
  return inner.kind === 'AnnotationExpr' ? ungrouped(inner.expr) : inner
}

// A function cannot take a primitive type's name (#92)
function primitiveNamed(name: string): string {
  return `'${name}' is a primitive type's name: a function cannot take it`
}

// The codepoint of a literal written in single quotes ('a'), seen
// through parentheses and a type annotation; null for anything else.
function quotedCodepoints(expr: AST.Expr): number[] | null {
  let e = ungrouped(expr)
  while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
  const value = (lit: AST.Expr | null) =>
    lit?.kind === 'LiteralExpr' && lit.value.kind === 'int' ? Number(lit.value.value) : Number.NaN
  if (e.kind === 'LiteralExpr' && e.quoted) return [value(e)]
  return null
}

// The bytes of a string literal ("abc", x"61"), seen through parentheses and
// a type annotation; null for anything else.
function stringBytes(expr: AST.Expr): Uint8Array | null {
  let e = ungrouped(expr)
  while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
  return e.kind === 'LiteralExpr' && e.value.kind === 'string' ? e.value.bytes : null
}

// The one character a string's bytes are in UTF-8, or null when they are
// not exactly one.
function oneCharacter(bytes: Uint8Array): number | null {
  let text: string
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(bytes)
  } catch {
    return null
  }
  const codepoints = [...text]
  return codepoints.length === 1 ? codepoints[0].codePointAt(0)! : null
}

// Text written as a string literal is, between double quotes and escaped
// where it has to be (1.x): how messages and the editor show a test's name
export function spellString(text: string): string {
  return spellCodepoints([...text].map((c) => c.codePointAt(0) as number), '"')
}

// Codepoints written between quotes, each escaped where it has to be.
function spellCodepoints(codepoints: number[], quote: "'" | '"'): string {
  let out = quote
  for (const cp of codepoints) {
    const c = String.fromCodePoint(cp)
    if (c === quote || c === '\\') out += `\\${c}`
    else if (c === '\n') out += '\\n'
    else if (c === '\t') out += '\\t'
    else if (c === '\r') out += '\\r'
    else if (cp < 0x20 || (cp >= 0x7f && cp < 0xa0)) out += `\\u{${cp.toString(16)}}`
    else out += c
  }
  return out + quote
}

// A literal written out again, for an error that shows how to write it: in
// full when it is short, else as its brackets or quotes around an ellipsis.
function writtenLiteral(expr: AST.Expr, typeOf: (e: AST.Expr) => ResolvedType | undefined): string {
  const text = (e: AST.Expr | null): string => (e && writtenMut(e) && e.kind !== 'AnnotationExpr' ? `mut ${bare(e)}` : bare(e))
  const bare = (e: AST.Expr | null): string => {
    if (!e) return '...'
    switch (e.kind) {
      case 'LiteralExpr': {
        const v = e.value
        if (v.kind === 'string') {
          try {
            const chars = [...new TextDecoder('utf-8', { fatal: true }).decode(v.bytes)]
            return spellCodepoints(chars.map((c) => c.codePointAt(0)!), '"')
          } catch {
            return `x"${[...v.bytes].map((b) => b.toString(16).padStart(2, '0')).join('')}"`
          }
        }
        if (v.kind === 'int' && e.quoted) return spellCodepoints([Number(v.value)], "'")
        if (v.kind === 'int' && v.radix === 16) return `${v.value < 0n ? '-' : ''}0x${(v.value < 0n ? -v.value : v.value).toString(16)}`
        return String(v.value)
      }
      case 'ArrayExpr':
        return e.template ? spellTemplate(e, text) : `[${e.elements.map(text).join(', ')}]`
      case 'RepeatExpr':
        return `[${text(e.value)}; ${text(e.count)}]`
      case 'TupleExpr':
        return `(${e.elements.map((a) => (a.name ? (a.value ? `${a.name}: ${text(a.value)}` : `${a.name}:`) : text(a.value))).join(', ')})`
      case 'AnnotationExpr': {
        const type = e.type.kind === 'PrimitiveType' || e.type.kind === 'TypeRef' ? e.type.name : typeOf(e) && typeToString(typeOf(e)!)
        return type ? `${text(e.expr)}:${type}` : text(e.expr)
      }
      case 'GroupExpr':
        return `(${text(e.expr)})`
      case 'IdentExpr':
        return e.name
      case 'CallExpr':
        return `${text(e.callee)}(${e.args.map((a) => (a.name ? `${a.name}: ${text(a.value)}` : text(a.value))).join(', ')})`
      default:
        return '...'
    }
  }
  const full = text(expr)
  if (full.length <= 40) return full
  const inner = ungrouped(expr)
  return inner.kind === 'LiteralExpr' ? '"..."' : inner.kind === 'TupleExpr' ? '(...)' : '[...]'
}

// A template literal written out again: its fragments as text, each value
// in ${}.
function spellTemplate(e: AST.ArrayExpr, text: (e: AST.Expr) => string): string {
  let out = '`'
  for (const element of e.elements) {
    if (element.kind !== 'LiteralExpr' || element.value.kind !== 'string') {
      out += `\${${text(element)}}`
      continue
    }
    let chars: string[]
    try {
      chars = [...new TextDecoder('utf-8', { fatal: true }).decode(element.value.bytes)]
    } catch {
      out += [...element.value.bytes].map((b) => `\\x${b.toString(16).padStart(2, '0')}`).join('')
      continue
    }
    const spelled = spellCodepoints(chars.map((c) => c.codePointAt(0)!), '"').slice(1, -1).replaceAll('\\"', '"')
    out += spelled.replaceAll('`', '\\`').replaceAll('${', '\\${')
  }
  return `${out}\``
}

// What a single-quoted literal that meets an address type is told: it is no
// string, and how the string it looks like is written.
function notAString(codepoints: number[]): string {
  return `a single-quoted literal is a codepoint, not a string: a string is written with double quotes (${spellCodepoints(codepoints, '"')})`
}

// What a string that meets a number is told: how the character it looks like
// is written, or its byte as a number.
function notACharacter(bytes: Uint8Array): string {
  const one = oneCharacter(bytes)
  if (one !== null) return `a string is bytes in memory, not a character: a character is written in single quotes (${spellCodepoints([one], "'")})`
  if (bytes.length === 1) return `a string is bytes in memory, not a character; write its byte as a number (${bytes[0]})`
  return 'a string is bytes in memory, not a character'
}

// Whether `target` is `type`, a mutable pointer or slice, made const.
function constOf(type: ResolvedType, target: ResolvedType): boolean {
  const t = unwrap(type)
  const to = unwrap(target)
  if ((t.kind !== 'pointer' && t.kind !== 'slice') || !t.mutable || t.kind !== to.kind || to.mutable) return false
  return typeEquals({ ...t, mutable: false }, to)
}

// Where an address is wanted: a pointer, a slice, a framed array.
function wantsAddress(type: ResolvedType): boolean {
  const t = unwrap(type)
  return t.kind === 'pointer' || t.kind === 'slice' ||
    (t.kind === 'array' && !!t.sizes?.some((s) => s === '!' || s === '?'))
}

// An array written out, element by element or as a repeat: passed for a
// pointer, it is laid out in memory.
function isArrayLiteral(expr: AST.Expr): boolean {
  const inner = ungrouped(expr)
  return inner.kind === 'ArrayExpr' || inner.kind === 'RepeatExpr'
}

// How far from zero a constant integer is.
function magnitude(t: ResolvedType): bigint {
  if (t.kind !== 'comptime_int') return 0n
  return t.value < 0n ? -t.value : t.value
}

// Whether constant `a` stands in for `b` too, where one type has to hold
// both: it's further from zero, or as far and positive, which takes a bit
// more as a signed value (-2147483648 is an i32, 2147483648 isn't).
function standsInFor(a: ResolvedType, b: ResolvedType): boolean {
  if (magnitude(a) !== magnitude(b)) return magnitude(a) > magnitude(b)
  return a.kind === 'comptime_int' && b.kind === 'comptime_int' && a.value > b.value
}

// The constant that stands in for all of these: a float if any of them is
// one, or else the integer that stands in for the others, with the steps of
// each of them, so that the type it takes holds every step (2.10).
function standIn(constants: ResolvedType[]): ResolvedType {
  let type = constants[0]
  for (const t of constants) {
    if (type.kind === 'comptime_float') break
    if (t.kind === 'comptime_float' || standsInFor(t, type)) type = t
  }
  if (type.kind !== 'comptime_int' || constants.length < 2) return type
  const ints = constants.filter((t): t is ComptimeIntRT => t.kind === 'comptime_int')
  const steps = ints.flatMap((t) => t.steps ?? [])
  const values = [...new Set(ints.flatMap((t) => t.values ?? [t.value]))]
  const stood: ComptimeIntRT = steps.length ? comptimeInt(type.value, type.bits === true, steps) : constantValue(type)
  return values.length > 1 ? { ...stood, values } : stood
}

// A value with each tuple literal it ends in, through the branches of ifs
// and matches, taken down to its part at `path`: null where an end is no
// literal written out to that depth. The branches are new nodes around the
// statements of the old. A branch that exits (`return 0`) gives no value,
// and is kept as it is.
function projectBranches(expr: AST.Expr, path: number[], exits: (body: AST.FuncBody | AST.Expr) => boolean): AST.Expr | null {
  if (path.length === 0) return expr
  const u = ungrouped(expr)
  if (u.kind === 'TupleExpr') {
    const element = u.elements[path[0]]
    const part = element && !element.name ? argValue(element) : null
    return part ? projectBranches(part, path.slice(1), exits) : null
  }
  const body = (b: AST.FuncBody): AST.FuncBody | null => {
    if (exits(b)) return b
    if (b.kind === 'ArrowBody') {
      const e = projectBranches(b.expr, path, exits)
      return e && { ...b, expr: e }
    }
    const last = b.stmts.at(-1)
    if (b.kind !== 'Block' || last?.kind !== 'ExpressionStmt') return null
    const e = projectBranches(last.expr, path, exits)
    return e && { ...b, stmts: [...b.stmts.slice(0, -1), { ...last, expr: e }] }
  }
  if (u.kind === 'IfExpr' && u.else_) {
    const then = body(u.thenBranch)
    const elifs = u.elifs.map((elif) => {
      const b = body(elif.thenBranch)
      return b && { ...elif, thenBranch: b }
    })
    const otherwise = body(u.else_)
    if (!then || !otherwise || elifs.some((b) => !b)) return null
    return { ...u, thenBranch: then, elifs: elifs as AST.ElifBranch[], else_: otherwise }
  }
  if (u.kind === 'MatchExpr') {
    const arms = u.arms.map((arm) => {
      const b = arm.body.kind === 'Block' || arm.body.kind === 'ArrowBody' ? body(arm.body)
        : exits(arm.body) ? arm.body : projectBranches(arm.body as AST.Expr, path, exits)
      return b && { ...arm, body: b }
    })
    if (arms.some((a) => !a)) return null
    return { ...u, arms: arms as AST.MatchArm[] }
  }
  return null
}

// Each value of `l op r` where one of them is an if or a match of constants,
// computed exactly; null where one can't be (a quotient by 0), or there
// would be too many.
// Whether an array literal with no type of its own is a part of a type
function holdsComptimeArray(type: ResolvedType): boolean {
  if (type.kind === 'comptime_array') return true
  return type.kind === 'tuple' && type.fields.some((f) => holdsComptimeArray(f.type))
}

// Whether a saturating operator is in an expression, through operators,
// parentheses and types written for its parts
function hasSaturating(e: AST.Expr): boolean {
  const u = ungrouped(e)
  if (u.kind === 'BinaryExpr') return ['+|', '-|', '*|'].includes(u.op) || hasSaturating(u.left) || hasSaturating(u.right)
  if (u.kind === 'UnaryExpr') return hasSaturating(u.operand)
  if (u.kind === 'AnnotationExpr') return hasSaturating(u.expr)
  return false
}

function eachValue(op: string, l: ComptimeIntRT, r: ComptimeIntRT): bigint[] | null {
  const ls = l.values ?? [l.value]
  const rs = r.values ?? [r.value]
  if (ls.length * rs.length > 256) return null
  const results = new Set<bigint>()
  for (const a of ls) {
    for (const b of rs) {
      const v = exactly(op, a, b)
      if (v === null) return null
      results.add(v)
    }
  }
  return [...results]
}

function exactly(op: string, a: bigint, b: bigint): bigint | null {
  switch (op) {
    case '+': return a + b
    case '-': return a - b
    case '*': return a * b
    case '/': return b !== 0n ? a / b : null
    case '%': return b !== 0n ? a % b : null
    case '&': return a & b
    case '|': return a | b
    case '^': return a ^ b
    case '<<': return b >= 0n && b <= 512n ? a << b : null
    case '>>': return b >= 0n && b <= 512n ? a >> b : null
    default: return null
  }
}

// The steps of a constant that is the operand of - or ~: a computed one is
// itself a step, as its own steps are. A literal is none: -128 is an i8.
function operandSteps(operand: ComptimeIntRT): ComptimeIntRT[] | undefined {
  return operand.steps ? [...operand.steps, constantValue(operand)] : undefined
}

// A constant made from one with several values has several too.
function keepInexact(from: ComptimeIntRT, to: ComptimeIntRT, f: (v: bigint) => bigint): ComptimeIntRT {
  return from.values ? { ...to, values: from.values.map(f) } : to
}

// Whether a type is a constant's, or a tuple's with one among its fields.
function holdsConstant(t: ResolvedType): boolean {
  return isComptimeNumber(t) || (t.kind === 'tuple' && t.fields.some(f => holdsConstant(f.type)))
}

// Whether an integer type's bits can hold a constant, signed or unsigned:
// what its wasm constant can be written as.
function hasBitsFor(type: ResolvedType, value: bigint): boolean {
  const t = unwrap(type)
  if (t.kind !== 'primitive' || !isInteger(t)) return true
  const bits = BigInt((byteSize(t) ?? 4) * 8)
  return value >= -(1n << (bits - 1n)) && value < 1n << bits
}

// The expression a branch takes its value from, if it ends in one.
function bodyValue(body: AST.FuncBody | AST.Expr): AST.Expr | null {
  if (body.kind === 'ArrowBody') return body.expr
  if (body.kind !== 'Block') return body
  const last = body.stmts.at(-1)
  return last?.kind === 'ExpressionStmt' ? last.expr : null
}

// Whether control never reaches the end of a branch, so it needs no value.
function bodyExits(body: AST.FuncBody | AST.Expr, exhaustive: Exhaustive): boolean {
  return bodyTerminates(body, exhaustive) || (body.kind === 'Block' && alwaysExits(body))
}

// Whether a body ends in an unconditional return, break or continue.
function alwaysExits(body: AST.FuncBody): boolean {
  if (body.kind !== 'Block') return false
  const last = body.stmts.at(-1)
  return !!last && (last.kind === 'ReturnStmt' || last.kind === 'BreakStmt' || last.kind === 'ContinueStmt') && !last.when
}

// The literals laid out as parts of `expr`: its elements, the value it
// repeats, the fields of a struct it holds, down to any depth.
function literalParts(expr: AST.Expr, parts: Set<AST.Expr>): void {
  const inner = expr.kind === 'ArrayExpr' ? expr.elements
    : expr.kind === 'RepeatExpr' ? [expr.value]
    : expr.kind === 'TupleExpr' ? expr.elements.map((e) => e.value)
    : expr.kind === 'CallExpr' ? expr.args.map((a) => a.value)
    : expr.kind === 'AnnotationExpr' || expr.kind === 'GroupExpr' ? [expr.expr]
    : []
  for (const part of inner) {
    if (!part || parts.has(part)) continue
    parts.add(part)
    literalParts(part, parts)
  }
}

// The literals the checker flagged as mutable, which were not written so.
const impliedMut = new WeakSet<AST.Expr>()

// Flag a literal as mutable data, so the data section gives it its own bytes.
function markMut(expr: AST.Expr): void {
  if (expr.kind === 'LiteralExpr' || expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr' || expr.kind === 'TupleExpr' || expr.kind === 'CallExpr') {
    if (!expr.mut) impliedMut.add(expr)
    ;(expr as { mut?: boolean }).mut = true
  }
}

// Take back what markMut did, where the literal was not written `mut`.
function unmarkMut(expr: AST.Expr): void {
  if (!impliedMut.has(expr)) return
  impliedMut.delete(expr)
  ;(expr as { mut?: boolean }).mut = false
}

// Whether a type is written on an expression, through parentheses:
// ((a + b)):f32, ((x:u8)).
function hasAnnotation(expr: AST.Expr): boolean {
  for (;;) {
    if (expr.kind === 'AnnotationExpr') return true
    if (expr.kind !== 'GroupExpr') return false
    expr = expr.expr
  }
}

// Whether a literal is written with `mut` (mut [1, 2], mut "ab":[]mut u8).
function writtenMut(expr: AST.Expr): boolean {
  if (expr.kind === 'AnnotationExpr') return writtenMut(expr.expr)
  if (expr.kind === 'LiteralExpr' || expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr' || expr.kind === 'TupleExpr' || expr.kind === 'CallExpr') {
    return !!expr.mut && !impliedMut.has(expr)
  }
  return false
}

// === Control-flow termination ===

// Whether control can never fall off the end of these statements: they end in
// an unconditional return, a loop with no break out of it, or an if/else whose
// every branch terminates.
export function blockTerminates(stmts: AST.Statement[], exhaustive: Exhaustive): boolean {
  const last = stmts.at(-1)
  if (!last) return false
  switch (last.kind) {
    case 'ReturnStmt':
      return !last.when
    case 'LoopStmt':
      return !breaksOut(last.body)
    case 'ExpressionStmt':
      return exprTerminates(last.expr, exhaustive)
    default:
      return false
  }
}

function bodyTerminates(body: AST.FuncBody | AST.Expr, exhaustive: Exhaustive): boolean {
  if (body.kind === 'Block') return blockTerminates(body.stmts, exhaustive)
  if (body.kind === 'ArrowBody') return exprTerminates(body.expr, exhaustive)
  return exprTerminates(body, exhaustive)
}

function exprTerminates(expr: AST.Expr, exhaustive: Exhaustive): boolean {
  if (expr.kind === 'IfExpr') {
    return !!expr.else_ && bodyTerminates(expr.thenBranch, exhaustive) &&
      expr.elifs.every(e => bodyTerminates(e.thenBranch, exhaustive)) && bodyTerminates(expr.else_, exhaustive)
  }
  if (expr.kind === 'MatchExpr') {
    // Every arm returns, and some arm catches everything (a wildcard or a bare
    // binding), so no value falls through.
    // A match on an enum that handles every variant does too (exhaustive).
    const catchAll = exhaustive.has(expr) || expr.arms.some(arm => arm.patterns.some(p => p.kind === 'wildcard' || p.kind === 'binding'))
    return catchAll && expr.arms.every(arm => bodyTerminates(arm.body, exhaustive))
  }
  return false
}

// Whether a loop body contains a break for that loop (not for a nested loop).
function breaksOut(body: AST.FuncBody): boolean {
  let found = false
  const visitBody = (b: AST.FuncBody | AST.Expr) => {
    if (b.kind === 'Block') b.stmts.forEach(visitStmt)
    else if (b.kind === 'ArrowBody') visitExpr(b.expr)
    else visitExpr(b)
  }
  const visitStmt = (st: AST.Statement) => {
    if (found) return
    switch (st.kind) {
      case 'BreakStmt':
        found = true
        return
      case 'WhileStmt':
      case 'LoopStmt':
      case 'ForStmt':
        return // a break in there leaves the inner loop
      case 'ExpressionStmt':
      case 'DeferStmt':
        visitExpr(st.expr)
        return
      case 'LetStmt':
        if (st.value) visitExpr(st.value)
        return
      case 'AssignmentStmt':
        visitExpr(st.value)
        return
      case 'ReturnStmt':
        if (st.value) visitExpr(st.value)
        return
    }
  }
  const visitExpr = (e: AST.Expr) => {
    if (found) return
    if (e.kind === 'IfExpr') {
      visitBody(e.thenBranch)
      for (const elif of e.elifs) visitBody(elif.thenBranch)
      if (e.else_) visitBody(e.else_)
    } else if (e.kind === 'MatchExpr') {
      for (const arm of e.arms) visitBody(arm.body)
    }
  }
  visitBody(body)
  return found
}
