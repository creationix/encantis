// Type checker for Encantis
// Produces a TypeCheckResult with concrete types attached to all AST nodes

import type * as AST from './ast'
import { argValue, negatedLiteral, partBinding, ungroupedType, walkFuncBody, walkStatement } from './ast'
import { aliasesOf, isSourceImport, resolveModulePath } from './loader'
import { posix } from 'path'
import { f32Of } from './utils'
import { holdsBrand, writer } from './written'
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
  type PrimitiveRT,
  type TupleRT,
  type FuncRT,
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
  isSigned,
  isNumeric,
  isComptime,
  intBitWidth,
  isBool,
  byteSize,
  alignOf,
  hasCLayout,
  isFixedSizes,
  isValueArray,
  framedArray,
  totalElements,
  optionalOf,
  isOptional,
  unwrapOptional,
  PRIMITIVE_NAMES,
  writtenAs,
  type PrimitiveName,
  type Brand,
  type BrandFunc,
  brandOf,
  inClass,
  including,
  classNumbers,
  viewable,
  viewOf,
} from './types'
import type { ParamRT, TypeClass } from './types'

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
  | { kind: 'func'; name: string; type: ResolvedType & { kind: 'func' }; shown?: string }

export type Symbol =
  | { kind: 'type'; type: ResolvedType; unique: boolean }
  // `alias`: a comptime function parameter inside an instance, which stands
  // for the function of that name, and `shown`, how its label shows that
  // function (ComptimeValue). `host`: imported from the host, whose
  // results come in from outside the module.
  // `nested`: a function declared in a body (reference 3.4). `sets`: what a
  // call of it captures and writes (N13).
  | { kind: 'func'; type: ResolvedType & { kind: 'func' }; alias?: string; host?: true; nested?: NestedFunc; sets?: CaptureSets; shown?: string }
  // `fromHost`: imported from the host, which gives its value once: an
  // immutable wasm global, read-only here
  | { kind: 'global'; type: ResolvedType; fromHost?: true }
  // `valueParam`: a comptime value parameter's name inside an instance (see
  // bindComptimeValues)
  | { kind: 'def'; type: ResolvedType; value: ComptimeValue; valueParam?: true }
  // `binding`: a variable a `for` or an `if let` binds, which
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
  // The instances the body calls
  requests: Instance[]
  // Who asked for it outside an instance's body: code of a module that is
  // no test's (`module`), or the tests of these modules, by path. A build
  // leaves out an instance that only tests it does not build asked for,
  // with the instances that one asks for (see untestedInstances). `program`:
  // the code of a module the build without tests has, which is not one that
  // only tests import (see modulesWithoutTests), asked for it.
  askedBy: { module: boolean; program: boolean; tests: Set<string> }
  // A look at a generic nothing instantiates (probeGenerics): in no list,
  // asking for no instance, its errors taken back
  probe?: true
  // Asked for only by a check of a body its variables' types were not
  // settled in yet (settlingTypes): not checked, not built, unless asked
  // for again. `queued`: it waited in its owner's queue.
  retracted?: { queued: boolean }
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

// Whether the look being made is the declaration check of a generic with a
// value parameter (checkGenericBody)
let sampledLook = false
function probeMade(undo: () => void): void {
  probeMarks?.push(undo)
}

// Whether the binding of a pattern declared at `offset` (an if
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
  // The function or test whose body declares it
  parent: AST.FuncDecl | AST.TestDecl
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
export type BindingKind = 'loop' | 'if let'

// What makes a declaration the checker can meet more than once: a pattern of
// a let, a named element of one, the variables of a for, an if let or elif
// let (see CheckContext.declared).
type Declaration = AST.Pattern | AST.PatternElement | AST.ForBinding | AST.IfExpr | AST.ElifBranch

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
  // `data name @ address`: where it is placed, and its size in bytes
  at?: number
  size?: number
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
  // one. A variant pattern is not counted: it compares no field yet.
  fieldNames: Map<number, { file: string | null; offset: number }[]>
  // The type of the name the module binds at an offset, as the module writes
  // it (written.ts), which the editor shows; null where it is refused. (Each
  // is written when one is first asked for: a compile asks for none.)
  written: (at: number) => string | null | undefined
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
  // method call x.f(a), the call f(x, a)
  calls: Map<AST.CallExpr, AST.CallExpr | AST.TupleExpr>
  // Which element of a tuple gives each field of the struct it becomes, in
  // the order of the fields, where that is not the element at the field's
  // place: for a tuple literal with names among its elements, and for the
  // tuple a constructor is compiled as. Its elements are computed in the
  // order they are written, and each value goes to its field.
  fieldOrder: Map<AST.TupleExpr, number[]>
  // The name a function is known by, in `symbols` and in the output, where
  // that is not the name it was declared with: an import with no local name
  // that is no identifier is known by its name with a % first.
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
  // Range copies whose lengths are not both known when the program is
  // compiled: they are compared when it runs, and a copy of a length other
  // than its range's traps before anything is written.
  lengthChecked: Set<AST.SliceExpr>
  // The if let chains with no else that take every variant of an enum
  // apart: a tag none of them names traps
  exhaustive: { has(chain: AST.IfExpr): boolean }
  // The variant each value of an enum written as a variant is, by its tag:
  // a unit variant's name (Red) and a variant's constructor (Rgb(1, 2, 3)).
  // Its type in exprTypes is the enum.
  variants: Map<AST.Expr, number>
  // The payload of each variant constructor: the tuple of its arguments,
  // whose type in exprTypes is the struct of the variant's fields, and whose
  // field order (fieldOrder) is that of a constructor of that struct.
  payloads: Map<AST.CallExpr, AST.TupleExpr>
  // The variant each accepted variant pattern of an if let or an
  // elif let names, by its tag in the enum of the value it takes apart
  patternVariants: Map<AST.LetPattern, number>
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
  // What each function the module or a test declares or imports is, by its
  // declaration: by name, a test's function of a module function's name, or
  // of another test's, would be the last one declared (#74), and the output
  // would give each of them that one's signature
  funcSyms: Map<AST.FuncDecl | AST.ImportFunc, Symbol>
  // A test's function or import refused its name (an import's, a generic's,
  // a global's, a function's of the module): the type it
  // has of its own all the same, which the editor shows at it. It is no
  // name, so it is not in funcSyms.
  refusedOwn: Map<AST.FuncDecl | AST.ImportFunc, Symbol>
  // How the program names each of its modules, by path: by its file's name,
  // or its path where two files share a name (see typecheckProgram)
  fileNames?: ReadonlyMap<string, string>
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
  // Asked for only while the types of a body's variables were being
  // solved, with types they did not settle on: no instance of the program
  readonly retracted: boolean
}

// One InstanceInfo for each instance, whichever module's result lists it or
// asks for it
const instanceInfos = new WeakMap<Instance, InstanceInfo>()
function instanceInfo(inst: Instance): InstanceInfo {
  let info = instanceInfos.get(inst)
  if (!info) {
    info = {
      of: inst.of, decl: inst.decl, name: inst.name, label: inst.label, args: inst.args,
      get askedBy() { return inst.askedBy },
      get requests() { return inst.requests.map(instanceInfo) },
      get retracted() { return inst.retracted !== undefined },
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
  refuseMemoryOfNoPages([ctx])
  return finalize(ctx, module)
}

// A place in a module that adds `n` to one of the counts its wasm module is
// held to (moduleSizeUses), with what to say of it
type ModuleSizeUse = { at: number; n: number; shown: string | null }

// The wasm module of a program has at most 1000000 globals, 100000 imports
// and 100000 exports (MAX_MODULE_GLOBALS ..., the limits of the WebAssembly
// JS API). Going over is
// one error for each, where the count goes over, in the order the modules
// were checked.
// An enum's value is held whole in registers wherever it is used: a load, a
// store and an if let take all of it, so a large payload goes behind a pointer.
const ENUM_HELD_WHOLE = 'an enum is held whole in registers wherever its value is used (a load, a store, an if let): keep a large payload behind a pointer (a field *[N]T, not [N]T)'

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
    for (const { ctx, use } of counted.flatMap(({ ctx, uses }) => [...uses[limit.of]].sort((a, b) => a.at - b.at).map((use) => ({ ctx, use })))) {
      total = Math.min(total + use.n, Number.MAX_SAFE_INTEGER)
      if (total <= limit.most) continue
      ctx.error(use.at, `${limit.said}, the most a wasm module has${use.shown ? ` (here ${use.shown})` : ''} — ${limit.fix}`)
      break
    }
  }
}

// Address 0 is null, and the null page is in page 0: a memory of no pages
// holds no pointer or slice. A program whose memory is declared with 0 pages
// and that has a pointer or a slice anywhere, in any module of the build, is
// that error, once, at the declaration.
function refuseMemoryOfNoPages(modules: readonly CheckContext[]): void {
  const declared = modules.find((ctx) => ctx.memoryAt !== null && ctx.memoryPages === 0)
  if (!declared) return
  // A pointer or a slice, or a value that holds one: a struct's field, an
  // array's element, an enum's payload
  const holds = (type: ResolvedType): boolean => {
    const u = unwrap(type)
    if (u.kind === 'pointer' || u.kind === 'slice') return true
    if (u.kind === 'tuple') return u.fields.some((f) => holds(f.type))
    if (u.kind === 'array') return holds(u.element)
    if (u.kind === 'enum') return u.variants.some((v) => (v.fields ?? []).some((f) => holds(f.type)))
    return false
  }
  const addressed = modules.some((ctx) =>
    // A sizeof's operand is a type named, not a value the program has
    [...ctx.types].some(([key, type]) => !key.endsWith(':SizeofType') && holds(type)) ||
    [...ctx.exprTypes.values()].some(holds))
  if (addressed) declared.error(declared.memoryAt as number, 'pointers and slices need at least 1 page of memory, where address 0, null, is: write `memory 1`')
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
  ctx.refuseMutCells(module)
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
    if (exportedNames.has(name)) continue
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
    written: (at) => ctx.writtenAt(at),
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
    lengthChecked: ctx.lengthChecked,
    exhaustive: ctx.exhaustive,
    variants: ctx.variants,
    payloads: ctx.payloads,
    patternVariants: ctx.patternVariants,
    patternEnums: ctx.patternEnums,
    leftOut: ctx.declaredSecond,
    externs: ctx.externs,
    tag: ctx.moduleTag(),
    nested: ctx.nestedFuncs,
    nestedOf: ctx.nestedOf,
    varFrames: ctx.varFrames,
    nestedCalls: ctx.nestedCalls,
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
    // So is all the data placed in it: an entry overlaps none of another
    // module's either
    if (build.has(path)) {
      for (const mine of ctx.placedData) {
        if (mine.end <= mine.at) continue
        for (const earlier of checked) {
          if (!build.has(earlier.path)) continue
          const other = earlier.ctx.placedData.find((p) => p.end > p.at && mine.at < p.end && p.at < mine.end)
          if (other) {
            ctx.error(mine.offset, `cannot place ${mine.name} at ${mine.at}: it overlaps ${other.name}, at ${other.at} to ${other.end}, in ${ctx.shownFile(earlier.path)}`)
            break
          }
        }
      }
    }
    checked.push({ path, ctx, module: loaded.module })
    const grown = drain()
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
  checkModuleSize(checked.map(({ path, ctx, module }) => ({ ctx, module, entry: path === entryPath })))
  refuseMemoryOfNoPages(checked.filter(({ path }) => build.has(path)).map(({ ctx }) => ctx))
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
  patternVariants = new Map<AST.LetPattern, number>()
  // The enum each one takes apart (see TypeCheckResult.patternEnums)
  patternEnums = new Map<number, ResolvedType>()
  // if expressions used as statements: nothing takes their value,
  // so their branches don't have to agree on a type.
  statementExprs = new Set<AST.Expr>()
  // The constant each branch of an if of constants is by itself.
  // The branches share one type, and each has to be a value of it.
  branchConstants = new Map<AST.Expr, ResolvedType>()
  // The patterns that have declared their local. An operand of a builtin is
  // checked again once its type is settled, statements and all: a `let` in
  // one of its branches is then the same declaration, not a second one.
  // A look (see peek) declares in a scope of its own, and is no first time:
  // what it adds is taken out when it ends (`lookDeclared`, see declare).
  // The same goes for the variables of a `for` or an `if let`,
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
  // Range copies of lengths compared at run time (see TypeCheckResult.lengthChecked)
  lengthChecked = new Set<AST.SliceExpr>()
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
  // The pages the module's memory declaration gives, null for its default
  memoryPages: number | null = null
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
  // The names of the module's parameters and locals: where one is in scope,
  // a function of its name is no type's argument a hint can write
  // (writtenTypes)
  localNames = new Set<string>()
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
  // for a pattern's name refused, which binds nothing, what had the name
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
      // (the type it is computed in: an integer one where it is then given
      // as a float, since integer constants stay integers)
      const own = this.exprTypes.get(expr)
      const type = own && !isComptimeNumber(unwrap(own)) ? own : this.coercions.get(expr) ?? own
      if (!type || !isInteger(type) || this.zeroDivisionsTold.has(expr)) continue
      // Where it is refused already (a comptime argument that divides by zero)
      if (this.errors.some((e) => e.offset >= expr.span.start && e.offset <= expr.span.end)) continue
      this.zeroDivisionsTold.add(expr)
      this.error(expr.right.span.start, `integer '${expr.op}' by zero: it always traps`)
    }
  }
  // Only `data` declares a writable cell (type-system.md §5.16): `mut`
  // before a literal anywhere but in a data's value is an error that says
  // what to write. Its source offsets, [start, end), are the data values'.
  private readonly dataSpans: [number, number][] = []
  private readonly mutCellsTold = new WeakSet<object>()
  private inDataValue(at: number): boolean {
    return this.dataSpans.some(([start, end]) => at >= start && at < end)
  }
  refuseMutCells(module: AST.Module): void {
    const seen = new WeakSet<object>()
    const walk = (node: unknown): void => {
      if (!node || typeof node !== 'object' || ArrayBuffer.isView(node) || seen.has(node)) return
      seen.add(node)
      if (Array.isArray(node)) {
        for (const n of node) walk(n)
        return
      }
      const n = node as { kind?: unknown; span?: unknown }
      if (n.kind === 'TestDecl' && this.options.includeTests === false) return
      // A data's own value may be mut; its address and its type may not
      if (n.kind === 'DataDecl') {
        const d = node as AST.DataDecl
        walk(d.at)
        walk(d.type)
        return
      }
      if (typeof n.kind === 'string' && writtenMut(n as AST.Expr) && (n.kind !== 'CallExpr' || this.isConstructor(n as AST.Expr) || this.paramConstructor(n as AST.CallExpr))) {
        const expr = n as AST.Expr
        if (this.mutCellsTold.has(expr)) return
        this.mutCellsTold.add(expr)
        // (one error for a literal: what was said of it already stands)
        for (let e: AST.Expr = expr; ; e = (e as AST.AnnotationExpr | AST.GroupExpr).expr) {
          this.mutRefused.add(e)
          if (e.kind !== 'AnnotationExpr' && e.kind !== 'GroupExpr') break
        }
        if (this.errors.some((e) => e.offset >= expr.span.start && e.offset < expr.span.end)) return
        const shown = this.textOf(expr) ?? writtenLiteral(expr, (e) => this.exprTypes.get(e))
        const text = shown.startsWith('mut ') ? shown : `mut ${shown}`
        const held = this.exprTypes.get(expr)
        const cellType = untypedNumber(expr) || laidWithFrame(held) ? held : undefined
        const cell = cellType && cellType !== RECOVERY ? (['pointer', 'slice'].includes(unwrap(cellType).kind) ? cellType : pointer(cellType, true)) : undefined
        const named = cell && (!defaultNumbers(cell) || laidWithFrame(cell)) ? `: ${typeToString(cell)}` : '' 
        // (in a generic's body the type its numbers take is the instance's:
        // no one data declares it)
        const verbatim = constantLiteral(expr, (e) => this.textOf(e), (n) => this.moduleScope.symbols.has(n)) && !(untypedNumber(expr) && !cellType)
        const declare = verbatim ? `declare \`data name${named} = ${text}\` and use its name` : 'declare a `data` cell, store the values into it and use its name'
        this.error(expr.span.start, `\`${text}\` would be a writable cell, which only \`data\` declares: ${declare}, allocate the memory (lib/stack.ents), or drop \`mut\` where nothing writes it`)
        return
      }
      for (const [key, value] of Object.entries(n)) if (key !== 'span') walk(value)
    }
    walk(module.decls)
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
  // The if let chains with no else that this check found to take every
  // variant of an enum apart: no value falls through one (exprTerminates)
  readonly exhaustive = new WeakSet<AST.IfExpr>()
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
  // The name a function is known by where it is not the one it was declared
  // with: an import with no local name that is no identifier (%name, see
  // callableName)
  funcNames = new Map<AST.FuncDecl | AST.ImportFunc, string>()
  // The declarations refused for repeating a function of their name
  repeated = new Set<AST.FuncDecl | AST.ImportFunc>()
  // Where a function imported from another source module comes from, by the
  // name it is known by here (see declareFunc)
  origins = new Map<string, string>()
  // What a call was found to mean, for the same reason `inferred` is kept:
  // for x.f(a) the call f(x, a) it stands for, or that f is a member of x, or
  // that it failed.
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
  // The variables whose types are inferred in the body being checked, what
  // flows into and out of them (checkFuncBody), and the types they are
  // checked with
  private flow: Flow | null = null
  private pins: Map<number, ResolvedType> | null = null
  // Set where an argument decides a type parameter, which is no typed site
  // The arguments of a generic's instance: a variable given as one is no
  // typed site, its argument may have decided a type parameter (what is
  // inside one, a call of its own, is)
  private noBounds = new WeakSet<AST.Expr>()
  // The inferred variables that are a method call's receiver, at the type
  // the bounds before the call give them (§5.2): kept across the checks of a
  // body, which later bounds never widen
  private receiverTypes: Map<number, ResolvedType> | null = null
  attempting = 0

  // The elements of terminated arrays written while the module's types are
  // declared, checked once they are (see terminatedElement)
  private framedChecks: { element: ResolvedType; at: number; shown: string }[] | null = []
  // Sequences in memory whose element type was declared further down
  private noSizeChecks: { type: AST.Type; element: ResolvedType; pointee?: boolean }[] | null = []

  // The elements of a terminated array are integers or plain pointers, each
  // read as one word that is zero at its end (5.16).
  private terminatedElement(element: ResolvedType, at: number, shown: string): void {
    if (this.framedChecks) {
      this.framedChecks.push({ element, at, shown })
      return
    }
    const u = unwrap(this.resolveForwardRefsInType(element))
    if (u === RECOVERY || unresolved(element)) return
    if (u.kind === 'primitive' ? isInteger(u) && (byteSize(u) ?? 16) <= 8 : u.kind === 'pointer' && !isOptional(u)) return
    // (a type parameter whose class holds only such integers is one)
    if (u.kind === 'param' && inClass(u, 'int')) return
    this.error(at, `${shown}: the elements of a terminated array are integers or pointers, which end it where they are zero`)
  }

  // A field of an extern struct is laid out as C lays it out, so it is of a
  // type C has a layout for (hasCLayout). One of a type declared further
  // down is checked once the types are declared.
  private externChecks: { type: ResolvedType; name: string; at: number }[] | null = []
  private externField(type: ResolvedType, name: string, at: number): void {
    if (this.externChecks) {
      this.externChecks.push({ type, name, at })
      return
    }
    const u = this.resolveForwardRefsInType(type)
    if (unwrap(u) === RECOVERY || unresolved(u) || hasCLayout(u)) return
    this.error(at, `field ${name}: ${typeToString(type)} has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them`)
  }

  // Whether a struct of `bytes` bytes fits a 32-bit memory; an error if not.
  private fitsMemory(made: ResolvedType, bytes: number, at: number): boolean {
    if (bytes <= MAX_ARRAY_BYTES) return true
    this.error(at, `type ${typeToString(made)} is too large: ${bytes} bytes, more than the 4294967295 a 32-bit memory addresses`)
    return false
  }
  private sizeChecks: { type: ResolvedType; at: number }[] | null = []
  private arrayChecks: { type: ResolvedType; at: number }[] | null = []

  // The functions given to generic types while the module's types are being
  // declared, compared once they all are (see typeFuncFuncs)
  private signatureChecks: { at: number; wanted: FuncRT; given: FuncRT; message: string }[] | null = []

  // The classes of type arguments declared further down, checked once the
  // module's types are declared (applyTypeFunc)
  private classChecks: { at: number; callee: string; param: AST.Field; type: ResolvedType }[] | null = []

  // The types of the module are declared: what waited for them is checked.
  private typesDeclared(): void {
    this.checkPayloads()
    const classed = this.classChecks ?? []
    this.classChecks = null
    for (const check of classed) {
      const problem = classProblem(check.callee, check.param, check.type)
      if (problem) this.error(check.at, problem)
    }
    const signatures = this.signatureChecks ?? []
    this.signatureChecks = null
    for (const check of signatures) if (!sameSignature(check.wanted, check.given)) this.error(check.at, check.message)
    const sized = this.sizeChecks ?? []
    this.sizeChecks = null
    for (const check of sized) {
      const bytes = byteSize(check.type)
      if (bytes !== null) this.fitsMemory(check.type, bytes, check.at)
    }
    const arrays = this.arrayChecks ?? []
    this.arrayChecks = null
    for (const check of arrays) {
      const resolved = this.resolveForwardRefsInType(check.type)
      const bytes = resolved.kind === 'array' ? arrayBytes(resolved) : null
      if (bytes !== null && bytes > MAX_ARRAY_BYTES) this.error(check.at, arrayTooLarge(check.type, bytes))
    }
    const framed = this.framedChecks ?? []
    this.framedChecks = null
    for (const check of framed) this.terminatedElement(check.element, check.at, check.shown)
    const externs = this.externChecks ?? []
    this.externChecks = null
    for (const check of externs) this.externField(check.type, check.name, check.at)
    const unsized = this.noSizeChecks ?? []
    this.noSizeChecks = null
    for (const check of unsized) {
      const named = this.resolveForwardRefsInType(check.element)
      const resolved = unwrap(named)
      if (!check.pointee) this.refuseNoSize(check.type, named)
      else if (resolved.kind === 'array' && resolved.sizes !== null) this.refuseNoSize(check.type, resolved.element)
    }
  }

  addLiteral(id: number, expr: AST.Expr, serializationType: ArrayRT): void {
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
    this.settleNones()
    this.placeInferredStrings()
    const from = Math.min(this.literalsSettled, this.pendingLiterals.length)
    for (const { id, expr } of this.pendingLiterals.slice(from)) {
      // A sequence in memory of what has no size is refused, inferred as
      // written: its elements would have no addresses of their own
      const target = this.types.get(typeKey(id, 'DataTarget'))
      if (target?.kind === 'array' && !unresolved(target.element) && byteSize(target.element) === 0) {
        this.error(expr.span.start, `${typeToString(target)} is a sequence in memory of ${typeToString(target.element)}, which has no size: its elements would have no addresses of their own`)
      }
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
        for (const element of e.elements) {
          const value = argValue(element)
          if (value) this.literalLeaves(value, leaves)
        }
        break
      case 'CallExpr': {
        // A variant's constructor is its tag and its payload's values
        const payload = this.payloads.get(e)
        if (payload) return this.literalLeaves(payload, leaves)
        const built = this.calls.get(e)
        if (built?.kind === 'TupleExpr') return this.literalLeaves(built, leaves)
        if (e.callee.kind === 'IdentExpr' && this.lookup(e.callee.name)?.kind === 'type') {
          for (const arg of e.args) {
            const value = argValue(arg)
            if (value) this.literalLeaves(value, leaves)
          }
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
    this.moduleDecls = module.decls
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
      if (decl.kind !== 'TypeDecl' && decl.kind !== 'EnumDecl' && !this.collectedEarly.has(decl)) this.collectDeclaration(decl)
    }

    this.settleLiterals()

    // Resolve any forward references in the type cache
    this.resolveForwardRefs()
    this.checkExportNames(module)
    if (this.options.includeTests !== false) this.checkTestNames(module)
    this.testIdOf = testIds(module.decls)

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
  // use of the function of its name. Where the generic has instances, each
  // has recorded what it calls: a guess no instance made is taken back (x.f()
  // where f is a member of x), and a function no call calls is reported as
  // never used. A generic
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
    // A size is pages of 64 KiB, at most 65536 of them (4 GiB) (7.3).
    const size = decl.min
    if (size !== null && (size < 0 || size > 65536)) {
      this.error(at, size < 0 ? `memory size ${size} is negative: a size is a number of pages` : `memory size ${size} is more than 65536 pages, the 4 GiB a 32-bit memory addresses`)
    }
    if (this.memoryAt === null) {
      this.memoryAt = at
      this.memoryPages = size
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
              this.classesAsExported(item, decl.module, exported.decl)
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

  // A source import of a generic writes the classes of its type parameters
  // as the export declares them (8.3): the file checked alone holds its
  // calls to them.
  private classesAsExported(item: AST.ImportItem, module: string, exported: AST.FuncDecl): void {
    if (item.item.kind !== 'ImportFunc') return
    if (item.item.signature.input.kind !== 'CompositeType' || !item.item.signature.input.fields.some((f) => f.comptime)) {
      this.error(item.span.start, `import '${item.name}' of '${module}' writes no comptime parameters, but the module's '${exported.ident}' is generic`)
      return
    }
    const written = genericParams({ ...exported, signature: item.item.signature }).filter(isTypeParam)
    const declared = genericParams(exported).filter(isTypeParam)
    const shown = (p: AST.Field) => declaredClass(p) ?? 'type'
    for (const w of written) {
      const problem = joinedProblem(w)
      if (problem) {
        this.error(w.type.span.start, problem)
        return
      }
    }
    for (const [i, p] of declared.entries()) {
      const w = written[i]
      if (!w) {
        this.error(item.span.start, `import '${item.name}' of '${module}' writes no comptime ${p.ident}: ${shown(p)}, which the module declares`)
        return
      }
      if (declaredClass(p) !== declaredClass(w)) {
        this.error(item.span.start, `import '${item.name}' of '${module}' writes comptime ${w.ident}: ${shown(w)}, but the module declares comptime ${p.ident}: ${shown(p)}`)
        return
      }
    }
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
    // The parameters it writes are not compared with the export's, but are
    // written as a declaration's are: one class each
    for (const p of imported.params) {
      const problem = joinedProblem(p)
      if (problem) this.error(p.type.span.start, problem)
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
  typeFuncNamed(name: string): Symbol | undefined {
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
  // would take the name over is an error and is left out. (A second
  // function of a name is refused by declareFunc; any other two declarations
  // of one name by takenByAnother.)
  private takenByGeneric(name: string, offset: number): boolean {
    if (this.moduleScope.symbols.get(name)?.kind !== 'generic') return false
    this.error(offset, `'${name}' is already declared: a generic function's name is unique in its module`)
    this.contested.add(name)
    return true
  }

  // Each name the module declares at its top level is one thing: a global,
  // def, data or import of the name of another declaration of the module is
  // an error and is left out, and so is a function of the name of anything
  // but another function, which declareFunc refuses. Without this the later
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
  // A name is one function: a second function of a name already declared
  // is refused, its body still checked. One a test imports is the test's,
  // under its name there (takenInTest). `origin`: for a function imported
  // from another source module, the module and the name it is exported
  // under. Importing one function twice is no second function: the import
  // is the same one again, as it always was.
  private declareFunc(decl: AST.FuncDecl | AST.ImportFunc, name: string, sym: Symbol & { kind: 'func' }, inTest: boolean, origin?: string): void {
    this.funcSyms.set(decl, sym)
    if (inTest) {
      if (origin !== undefined) this.testOrigins.set(sym, origin)
      this.currentScope.symbols.set(name, sym)
      this.recordDefinition(name, decl.span.start, sym)
      return
    }
    const first = this.moduleScope.symbols.get(name)
    if (first?.kind === 'func') {
      if (origin !== undefined && this.origins.get(name) === origin) {
        // The first import's function is what the name is: the second's local
        // name is one more place of it, which the editor finds with its uses
        this.funcSyms.set(decl, first)
        const at = decl.kind === 'ImportFunc' ? this.localNameAt(decl) : undefined
        if (at !== undefined) {
          this.recordReference(name, at, false)
          this.importedAgain.add(at)
        }
        return
      }
      this.error(decl.span.start, `'${declaredName(name)}' is already declared${this.declaredFirst(name, first)}`)
      this.repeated.add(decl)
      return
    }
    if (origin !== undefined) this.origins.set(name, origin)
    this.moduleScope.symbols.set(name, sym)
    // Record definition at function name offset (need to find it in span)
    // FuncDecl span starts at 'func' keyword, ident follows
    this.recordDefinition(name, decl.span.start)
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
        example = `export "${decl.name}_2" func ${item.ident ?? ''}(...)`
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
  // A name that is empty is no name a test is reported or exported by.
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
  // enums, their variants, and generic types, declared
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
  // and any comment among them (see firstDeclared)
  private nameAt(offset: number): number {
    if (!this.source) return offset
    const keywords = /(?:(?:export|func|def|data|global|memory)(?:\s|\/\/[^\n]*|\/\*[\s\S]*?\*\/)+)+/y
    keywords.lastIndex = offset
    const found = keywords.exec(this.source)
    return found && /[A-Za-z_]/.test(this.source[offset + found[0].length] ?? '') ? offset + found[0].length : offset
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
      // Zero would be no value of it, and an if let chain on it could not cover it.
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

  // A payload holds no function value (none is compiled yet), by value at
  // any depth. Said at the field.
  private checkPayloads(): void {
    for (const { decl, type } of this.payloadChecks) {
      decl.variants.forEach((v, k) => {
        (v.fields ?? []).forEach((f, j) => {
          const t = type.variants[k].fields?.[j]?.type
          if (!t) return
          const fn = heldIn(t, (x): x is FuncRT => x.kind === 'func')
          if (fn) this.error(f.span.start, `an enum payload cannot hold a function yet: ${signatureText(fn)}, in ${v.name}`)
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
      resolved = this.resolveType(decl.type)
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
    if (holdsBrand(resolved)) this.brandedTypes.set(name, resolved)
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
        return { ...t, fields: t.fields.map(f => ({ ...f, type: this.resolveForwardRefsInType(f.type, made) })) }

      case 'func':
        return func(
          t.params.map(p => ({ ...p, type: this.resolveForwardRefsInType(p.type, made) })),
          t.returns.map(r => ({ ...r, type: this.resolveForwardRefsInType(r.type, made) }))
        )

      case 'named':
        return named(t.name, this.resolveForwardRefsInType(t.type, made), t.brand)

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
    // Defs are comptime: the type is its value's (`def x = v:T` gives one)
    const inferredType = this.inferExpr(decl.value)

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
    // value in that type, as each use of it is: (7 / 2):f64 is 3.5, and
    // (1 / 0):f64 infinity (3.1). A cast is computed in the type it has been
    // given (`122 as u32`).
    const value = laidOut ? null : this.evalComptimeExpr(decl.value) ?? this.evalComptimeExpr(decl.value, true)
    // A refused value (a type's name, a refused operator) has its error
    // already, and each use of the def is a refused value too.
    const refused = laidOut || (!value && ((inferredType === RECOVERY && !this.readsRunTime(decl.value)) || this.refusedValue(decl.value)))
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
    // (`def dv = Red:u32` hovers as `def dv`), as its uses have none.
    const type = refused || variant !== null ? RECOVERY : inferredType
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
    this.collectDataValue(decl)
    if (decl.at) this.placeData(decl)
  }

  // Entries placed with `data name @ address` in this module, by address,
  // each with the offset of its address: the program checks them against
  // the other modules' (one memory holds them all)
  placedData: { at: number; end: number; name: string; offset: number }[] = []

  // `data name @ address` (reference 3.2): the address is a constant, the
  // entry lies in a 4 GiB memory, starts at a multiple of its alignment and
  // overlaps no other placed entry, all in exact arithmetic.
  private placeData(decl: AST.DataDecl): void {
    const at = decl.at as AST.Expr
    const address = this.typeNumber(at, 'data address')
    if (address === null) return
    const sym = this.currentScope.symbols.get(decl.ident)
    const id = sym?.kind === 'def' && sym.value?.kind === 'data_ptr' ? sym.value.id : null
    const pending = id === null ? undefined : this.pendingLiterals.find((lit) => lit.id === id)
    const target = id === null ? undefined : this.types.get(typeKey(id, 'DataTarget'))
    if (!pending || !target || target.kind !== 'array') return
    const size = this.laidOutSize(pending.expr, target)
    if (size === null) {
      this.error(at.span.start, `cannot place ${decl.ident}: its size is not known when the program is compiled`)
      return
    }
    const limit = 1n << 32n
    if (address === 0n) {
      this.error(at.span.start, `cannot place ${decl.ident} at 0: address 0 is null, the none of a ?*T, and holds no data`)
      return
    }
    if (address < 0n || address >= limit || address + BigInt(size) > limit) {
      this.error(at.span.start, `cannot place ${decl.ident} at ${address}: its ${size} bytes do not fit in a 4 GiB memory`)
      return
    }
    const align = alignOf(target.element)
    if (address % BigInt(align) !== 0n) {
      this.error(at.span.start, `cannot place ${decl.ident} at ${address}: a ${typeToString(target.element)} is aligned to ${align} bytes`)
      return
    }
    const start = Number(address)
    const end = start + size
    const other = this.placedData.find((p) => start < p.end && p.at < end && size > 0 && p.end > p.at)
    if (other) {
      this.error(at.span.start, `cannot place ${decl.ident} at ${address}: it overlaps ${other.name}, at ${other.at} to ${other.end}`)
      return
    }
    this.placedData.push({ at: start, end, name: decl.ident, offset: at.span.start })
    pending.at = start
    pending.size = size
  }

  // The bytes a literal laid out as `target` takes: an array of a known
  // length, or a string or an array literal ended by a zero element
  private laidOutSize(expr: AST.Expr, target: ArrayRT): number | null {
    // Rows of an array of arrays lie in place, each an element
    const element = byteSize(target.element)
    if (element === null) return null
    // (elements of no size are refused where the type is: nothing to place)
    if (element === 0) return 0
    const bare =(e: AST.Expr): AST.Expr => {
      let el = ungrouped(e)
      while (el.kind === 'AnnotationExpr') el = ungrouped(el.expr)
      return el
    }
    const lit = bare(expr)
    // The elements the packer writes: among scalars a string or an array
    // is spread into its elements, and a repeat repeats what it holds
    const spreads = unwrap(target.element).kind === 'primitive'
    const flat = (e: AST.Expr, top: boolean): number | null => {
      const el = bare(e)
      // (a string given for a pointer element is laid out apart: the
      // element is its address)
      if (!top && !spreads) return 1
      if (el.kind === 'LiteralExpr' && el.value.kind === 'string') {
        return el.value.bytes.length / element
      }
      if (el.kind === 'ArrayExpr') {
        let sum = 0
        for (const x of el.elements) {
          const n = flat(x, false)
          if (n === null) return null
          sum += n
        }
        return sum
      }
      if (el.kind === 'RepeatExpr') {
        const times = this.evalComptimeExpr(el.count, true)
        const each = flat(el.value, false)
        return times?.kind === 'int' && each !== null ? Number(times.value) * each : null
      }
      return top ? null : 1
    }
    const count = flat(lit, true)
    const framing = target.sizes?.length === 1 ? target.sizes[0] : null
    if (framing !== '!') {
      const known = byteSize(target)
      return count !== null ? count * element : known
    }
    return count === null ? null : (count + 1) * element
  }

  private collectDataValue(decl: AST.DataDecl): void {
    if (this.currentScope === this.moduleScope && this.takenByGeneric(decl.ident, decl.span.start)) return
    if (this.currentScope === this.moduleScope && this.takenByAnother(decl.ident, decl.span.start, 'value')) return
    this.dataSpans.push([decl.value.span.start, decl.value.span.end])
    this.dataValues.add(addressedLiteral(decl.value))
    // With a declared type the value is checked against it below: an array
    // literal's elements are not settled on a type of their own here.
    // A data's value is laid out, with all that is in it.
    const inferredType = this.layOut(() => decl.type ? this.inferExprInner(decl.value, true) : this.inferExpr(decl.value))
    if (decl.type) this.exprTypes.set(decl.value, inferredType)
    const declaredType = decl.type ? this.dataType(decl, this.resolveType(decl.type)) : null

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
    // A pointer written on the value as well is the value's, and is given
    // for the one declared as any value is: "ABCD":*[4]u8 is no *[1]u32
    // (An array written is laid out as itself: [(1, 2)]:[1]E for a *[1]P is
    // the *[1]E it makes, which a *[1]P is not.)
    if (declaredType && value.kind === 'AnnotationExpr') {
      const annotated = this.resolveType(value.type)
      const shape = unwrap(declaredType)
      const arrayed = unwrap(annotated).kind === 'array' && (shape.kind === 'pointer' || shape.kind === 'slice')
      // (as writable as declared: whether the literal is written `mut` is asked apart)
      const mutable = (shape.kind === 'pointer' || shape.kind === 'slice') && !!shape.mutable
      const written = arrayed ? pointer(annotated, mutable) : annotated
      const kind = unwrap(written).kind
      const declared = unwrap(declaredType)
      // (or the value of the cell: none:?[]u8 for a *?[]u8)
      const ofCell = declared.kind === 'pointer' && typeAssignable(declared.pointee, written)
      if ((kind === 'pointer' || kind === 'slice') && unwrap(written) !== RECOVERY && !ofCell && !typeAssignable(declaredType, written)) {
        // (The name is still declared, as declared: its uses say nothing more.)
        this.error(value.span.start, `cannot assign ${typeToString(written)} to ${typeToString(declaredType)}`)
      }
    }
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
      // Data is never none, whichever type says what it is (`[1, 2]:?*[2]u8`)
      const tagged = unwrap(ptrType)
      if (!declaredType && tagged.kind === 'pointer' && isOptional(tagged)) {
        ptrType = unwrapOptional(tagged)
        this.error(value.span.start, `data is never none: write \`${typeToString(ptrType)}\``)
      }
      const shape = unwrap(ptrType)
      if (isMut && shape.kind === 'pointer') {
        ptrType = pointer(shape.pointee, true)
      } else if (isMut && shape.kind === 'slice') {
        ptrType = slice(shape.element, true)
      }
      // Use checkExpr to propagate element types and register the data literal
      // checkExpr's data literal path handles pendingLiterals, dataId, and element checking
      const reported = this.errors.length
      // With no type written, an empty literal in it has none to write, and
      // a repeated constant meets the element type: [9223372036854775808; 2]
      // is no [2]i64
      const pointee = unwrap(ptrType).kind === 'pointer' ? (unwrap(ptrType) as PointerRT).pointee : null
      if (!declaredType && emptyArrayIn(literal)) this.error(value.span.start, 'cannot infer element type of empty array literal')
      else if (!declaredType && pointee && literal.kind === 'RepeatExpr') this.typeDefault(literal, this.concretize(pointee), inferredType)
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
    if (expr.kind === 'LiteralExpr' || expr.kind === 'TupleExpr' || negated || this.isConstructor(expr)) {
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
      if (declaredShape?.kind === 'pointer') this.refuseOtherLayout(value, type, declaredType!, '')
      if (declaredType && this.errors.length === reported) this.layOut(() => this.checkExpr(value, type))
      // With no type written, its type is the value's default, which has to
      // hold it, as a let's does
      else if (!declaredType && emptyArrayIn(expr)) this.error(value.span.start, 'cannot infer element type of empty array literal')
      else if (!declaredType) this.typeDefault(expr, type, inferredType)
      if (declaredShape?.kind === 'pointer' && declaredShape.mutable && this.errors.length === reported) this.requireMutLiteral(expr, declaredType!, '')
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
    // Data is never none: its name is a plain pointer (a ?[]T is a slice)
    if (shape.kind === 'pointer' && isOptional(shape)) {
      const plain = unwrapOptional(shape)
      this.error(decl.type!.span.start, `data is never none: write \`${typeToString(plain)}\``)
      return plain
    }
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
    // Handle annotation on RHS: [0;12]:*[12]u32 or [1,2,3]:[]u8. A name for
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

    // Handle type annotation on LHS: data x: *[12]u32 = [0; 12]
    // The expr is a bare literal and declaredType is the pointer type
    if (declaredType && this.isDataLiteralExpr(expr)) {
      // The type a name stands for (2.11); the data is still of the name.
      const declared = unwrap(declaredType)
      const pointee = declared.kind === 'pointer' ? unwrap(declared.pointee) : null
      if (pointee?.kind === 'array') {
        return {
          expr,
          indexedType: pointee,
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
  // A call of a type parameter, T(1, 2), in a generic's own body: a
  // constructor in each instance, and named by nothing at module level
  private paramConstructor(expr: AST.CallExpr): boolean {
    return expr.callee.kind === 'IdentExpr' && /^[A-Z]/.test(expr.callee.name) && !this.lookup(expr.callee.name)
  }

  private isConstructor(expr: AST.Expr): boolean {
    if (expr.kind !== 'CallExpr' || this.payloads.has(expr)) return false
    if (this.calls.get(expr)?.kind === 'TupleExpr') return true
    const callee = expr.callee
    if (callee.kind === 'CallExpr') return callee.callee.kind === 'IdentExpr' && this.lookup(callee.callee.name)?.kind === 'typefunc'
    const sym = callee.kind === 'IdentExpr' ? this.lookup(callee.name) : undefined
    return sym?.kind === 'type' && unwrap(sym.type).kind === 'tuple'
  }

  // A literal that names its struct, a constructor or one written with its
  // type ((1, 2):E), laid out in a cell is that struct, and its address a
  // pointer to it (1.5): given for a pointer to a struct laid out otherwise
  // (an extern one for a packed one, a field of either), it is the pointer
  // it is, which does not convert. So is the value of a `data`.
  private refuseOtherLayout(written: AST.Expr, cell: ResolvedType, expected: ResolvedType, prefix: string): void {
    const e = ungrouped(written)
    let made: ResolvedType | null = null
    let name = ''
    if (e.kind === 'AnnotationExpr') {
      made = this.resolveType(e.type)
      name = typeText(e.type)
    } else if (e.kind === 'CallExpr' && this.isConstructor(e)) {
      const callee = e.callee
      const sym = callee.kind === 'IdentExpr' ? this.lookup(callee.name) : undefined
      const applied = callee.kind === 'CallExpr' ? this.typeApplied(callee) : null
      made = sym?.kind === 'type' ? sym.type : applied ? this.resolveType(applied) : null
      name = sym?.kind === 'type' ? (callee as AST.IdentExpr).name : applied ? typeText(applied) : ''
    }
    if (!made || unwrap(made) === RECOVERY || unwrap(made).kind !== 'tuple') return
    if (typeAssignable(pointer(cell, false), pointer(made, false))) return
    this.error(e.span.start, `${prefix}cannot convert *${name} to ${typeToString(expected)}: they point to structs laid out apart in memory`)
  }

  // What a literal laid out in memory for `expected` holds: its elements,
  // the literals it lays out apart, its count.
  // A string's bytes are no bools: a bool is 0 or 1, and a byte of a string
  // is any of 256 values. So a string is refused wherever its bytes would be
  // bools, or lie among bool elements: []bool = "ab", *[4]bool = ["ab"; 2],
  // a row of a *[2][2]bool (#417). Told once for each string.
  private refuseStringBools(expr: AST.Expr, type: ResolvedType, prefix: string): void {
    // (a type written on the string changes nothing of its bytes: "ab":*[2]u8)
    let e = ungrouped(expr)
    while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
    const t = unwrap(type)
    if (e.kind === 'LiteralExpr' && e.value.kind === 'string') {
      const bytes = t.kind === 'slice' ? t.element : t.kind === 'pointer' ? t.pointee : type
      // A string's bytes fill plain integers only: a bool is 0 or 1, an
      // enum's tag names a variant (#417, #426)
      const message = holdsBool(bytes)
        ? `${prefix}cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])`
        : holdsEnum(bytes)
          ? `${prefix}cannot use a string literal as ${typeToString(holdsEnum(bytes)!)} values — an enum's tag names a variant, and a string's bytes are any byte; write the variants as an array literal ([${variantNames(holdsEnum(bytes)!)}])`
          : t.kind !== 'slice' && notBytes(bytes)
            ? `${prefix}cannot use a string literal as ${typeToString(notBytes(bytes)!)} — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal`
            : null
      if (!message) return
      // Once for a string, by what stands among the errors: an error a look
      // took back is told again where the string is checked for real
      if (this.errors.some((x) => x.offset === e.span.start && x.message === message)) return
      this.error(e.span.start, message)
      return
    }
    if (e.kind !== 'ArrayExpr' && e.kind !== 'RepeatExpr') return
    const arr = t.kind === 'array' ? t : pointeeArray(t)
    const inner = t.kind === 'slice' ? t.element
      : arr ? (arr.sizes && arr.sizes.length > 1 ? array(arr.element, arr.sizes.slice(1)) : arr.element)
      : type
    for (const elem of e.kind === 'ArrayExpr' ? e.elements : [e.value]) this.refuseStringBools(elem, inner, prefix)
  }

  private checkDataLiteralParts(expr: AST.Expr, expected: ResolvedType, arrType: ArrayRT, prefix: string): void {
    this.refuseStringBools(expr, expected, prefix)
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
        // A string among the elements of a *[N]T or a slice is its bytes
        // only where an element is a one-byte number.
        const counted = countedElement(innerType)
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
    if (expr.kind === 'RepeatExpr' && this.isDataLiteralExpr(bareLiteral(expr.value))) {
      const innerType = shape.kind === 'slice' ? shape.element
        : pointee?.kind === 'array' ? this.peelArraySize(pointee)
        : null
      const element = innerType && unwrap(innerType)
      // As among the elements of an array literal, an array is no number:
      // [[x; 2]; 4] for a *[4]u8 is not four bytes
      const value = bareLiteral(expr.value)
      if (shape.kind === 'pointer' && element?.kind === 'primitive' && (value.kind === 'ArrayExpr' || value.kind === 'RepeatExpr')) {
        this.error(expr.value.span.start, `${prefix}cannot assign ${typeToString(this.inferExpr(expr.value))} to ${typeToString(innerType!)}`)
      }
      // A string repeated among numbers is its bytes where a number is one
      // byte, as among an array literal's elements.
      if (innerType && shape.kind === 'pointer' && element?.kind === 'primitive') this.checkStringElements(expr.value, innerType, innerType, prefix)
      // Its bytes are below a ranged element's bound, as an element's are
      if (innerType) this.validateDataLiteralRange(value, innerType)
      if (innerType && element && (element.kind === 'pointer' || element.kind === 'slice') && element.mutable) {
        this.requireMutLiteral(ungrouped(expr.value), innerType, prefix)
      }
    }
    // (a framed array written without its *, which is held as its pointer,
    // is laid out as one)
    const framedShape = shape.kind === 'array' && shape.sizes?.length === 1 && shape.sizes[0] === '!'
    if (shape.kind === 'pointer' || shape.kind === 'slice' || framedShape) this.checkLiteralCount(expr, expected, prefix)
    // The literals among the elements of a slice of slices, or of an array
    // of pointers to arrays, are laid out apart, at compile time: codegen
    // fills in an element that is known only at run time, but not what is
    // inside one of them. Rows of an array of arrays lie in place.
    // So are they among the elements of rows in place, at any depth.
    const framings = arrType.sizes?.filter(s => s === '!').length ?? 0
    const bare = (e: AST.Expr): AST.Expr => {
      let inner = ungrouped(e)
      while (inner.kind === 'AnnotationExpr') inner = ungrouped(inner.expr)
      return inner
    }
    const elementsOf = (e: AST.Expr): AST.Expr[] => e.kind === 'ArrayExpr' ? e.elements : e.kind === 'RepeatExpr' ? [e.value] : []
    const walk = (e: AST.Expr, element: ResolvedType, repeated: boolean, inRow = false): void => {
      const of = unwrap(element)
      const again = repeated || e.kind === 'RepeatExpr'
      if (of.kind === 'array' && isValueArray(of)) {
        for (const row of elementsOf(e)) walk(bare(row), of.element, again, true)
        return
      }
      // A literal for a mutable pointer or slice in a row is written `mut`,
      // as one among the elements of the array itself is.
      if (inRow && (of.kind === 'pointer' || of.kind === 'slice') && of.mutable) {
        for (const item of elementsOf(e)) {
          const inner = bare(item)
          if (this.isDataLiteralExpr(inner)) this.requireMutLiteral(inner, element, prefix)
        }
      }
      // A cell repeated for mutable pointers, in a repeated row too, is
      // laid out again for each copy, at compile time too.
      const holdsCell = (t: ResolvedType): boolean => {
        const u = unwrap(t)
        if (u.kind === 'pointer' || u.kind === 'slice') return !!u.mutable
        if (u.kind === 'array') return isValueArray(u) && holdsCell(u.element)
        if (u.kind === 'tuple') return u.fields.some((f) => holdsCell(f.type))
        if (u.kind === 'enum') return u.variants.some((v) => v.fields?.some((f) => holdsCell(f.type)) ?? false)
        return false
      }
      const copied = again && holdsCell(of)
      const apart = of.kind === 'slice' || (of.kind === 'pointer' && unwrap(of.pointee).kind === 'array')
      if (!apart && !copied) return
      const runtime = (x: AST.Expr) => this.literalLeaves(x).some(leaf => !this.evalComptimeExpr(leaf, true))
      // The `mut` literals in a value, which are cells
      const cells = (x: AST.Expr, found: AST.Expr[] = []): AST.Expr[] => {
        const b = bare(x)
        if ((b as { mut?: boolean }).mut) found.push(b)
        else if (b.kind === 'TupleExpr') for (const arg of b.elements) { if (arg.value) cells(arg.value, found) }
        else if (b.kind === 'CallExpr') for (const arg of b.args) { if (arg.value) cells(arg.value, found) }
        else if (b.kind === 'ArrayExpr') for (const el of b.elements) cells(el, found)
        else if (b.kind === 'RepeatExpr') cells(b.value, found)
        return found
      }
      for (const item of elementsOf(e)) {
        const inner = bare(item)
        const laid = apart && (inner.kind === 'ArrayExpr' || inner.kind === 'RepeatExpr') && runtime(inner)
        if (laid || (copied && cells(inner).length > 0 && runtime(inner))) {
          this.error(item.span.start, `an element of ${typeToString(expected)} is laid out at compile time: its values must be constants`)
        }
      }
    }
    if (framings <= 1 && (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr')) walk(expr, arrType.element, false)
  }

  // How many `mut` literals the one being checked is inside. A `mut` literal
  // is writable all through, with what it lays out apart.
  private mutLiterals = 0

  // How many literals being laid out in memory (a `data` value, `&lit`,
  // `mut lit`) the one being checked is inside: what is in one is laid out
  // with it.
  private layingOut = 0

  // An array literal is laid out in memory only where the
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
    // [] for a slice is the empty slice: nothing is laid out
    if (expr.kind === 'ArrayExpr' && expr.elements.length === 0 && unwrap(expected).kind === 'slice') return
    this.literalMistakes++
    // `&` lays out a constant cell, `mut` a writable one (reference 1.5).
    const u = unwrap(expected)
    const writable = (u.kind === 'pointer' || u.kind === 'slice') && !!u.mutable
    const written = `${writable ? 'mut ' : '&'}${writtenLiteral(expr, (e) => this.exprTypes.get(e))}`
    // Only data declares a writable cell
    if (writable && !this.inDataValue(expr.span.start)) {
      this.error(expr.span.start, `${prefix}a literal is constant, and a ${typeToString(expected)} is writable: ${declaredCell(expr, written, (e) => this.textOf(e), expected, (n) => this.moduleScope.symbols.has(n))}, or allocate the memory (lib/stack.ents)`)
      return
    }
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
    // Outside data the cell itself is refused (refuseMutCells)
    if (!this.inDataValue(ref.span.start)) return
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
    // [] has no element to write: it is the empty slice, writable or not
    if (ungrouped(expr).kind === 'ArrayExpr' && (ungrouped(expr) as AST.ArrayExpr).elements.length === 0 && unwrap(expected).kind === 'slice') return
    this.mutRequired.add(expr)
    this.literalMistakes++
    const written = `mut ${writtenLiteral(expr, (e) => this.exprTypes.get(e))}`
    // Only data declares a writable cell: outside one, the cell is named.
    // An empty one has nothing to write: it is [].
    const bare = ungrouped(expr)
    if (bare.kind === 'LiteralExpr' && bare.value.kind === 'string' && bare.value.bytes.length === 0 && unwrap(expected).kind === 'slice') {
      this.error(expr.span.start, `${prefix}a literal is constant: write \`[]\` for an empty ${typeToString(expected)}`)
      return
    }
    if (!this.inDataValue(expr.span.start)) {
      this.error(expr.span.start, `${prefix}a literal is constant, and a ${typeToString(expected)} is writable: ${declaredCell(expr, written, (e) => this.textOf(e), expected, (n) => this.moduleScope.symbols.has(n))}, or allocate the memory (lib/stack.ents)`)
      return
    }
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
    // What the packer lays out: through parentheses and types written on it
    while (expr.kind === 'GroupExpr' || expr.kind === 'AnnotationExpr') expr = expr.expr
    if (expr.kind === 'RepeatExpr') this.validateDataLiteralRange(expr.value, innerType)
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
      const value = this.evalComptimeExpr(expr.expr, typed)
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
        // A many-pointer moves by elements (4.6), as its instruction does
        const moved = (op: 1n | -1n): ComptimeValue | null => {
          const t = this.exprTypes.get(expr.left)
          const u = t && unwrap(t)
          if (u?.kind !== 'pointer') return { kind: 'int', value: l + op * r }
          const size = byteSize(pointeeArray(u)?.element ?? u.pointee)
          return size === null ? null : { kind: 'int', value: BigInt.asUintN(32, l + op * r * BigInt(size)) }
        }
        switch (expr.op) {
          case '+': return moved(1n)
          case '-': return moved(-1n)
          case '*': return { kind: 'int', value: l * r }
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

    // Handle member access: .len on pointer-to-array types
    if (expr.kind === 'MemberExpr' && expr.member.kind === 'field') {
      // An array literal's length, [1, 2].len, is the number of its
      // elements, also before the literal is inferred (a def's value)
      if (expr.member.name === 'len') {
        const recorded = this.constants.get(expr)
        if (recorded) return recorded
        const literal = ungrouped(expr.object)
        if ((literal.kind === 'ArrayExpr' || literal.kind === 'RepeatExpr') && this.callsIn(literal)) return null
        if (literal.kind === 'ArrayExpr') return { kind: 'int', value: BigInt(literal.elements.length) }
        if (literal.kind === 'RepeatExpr') {
          const count = this.comptimeValue(literal.count, false)
          if (count?.kind === 'int' && count.value >= 0n) return count
        }
      }
      const objType = this.exprTypes.get(expr.object)
        ?? (expr.object.kind === 'IdentExpr' ? typeOfSymbol(this.lookup(expr.object.name)) : undefined)
      if (objType) {
        const own = unwrap(objType)
        const arrType = pointeeArray(own) ?? (own.kind === 'array' ? own : null)
        if (arrType?.sizes) {
          // N, also of a packed *[NxM]T: the number of its rows
          if (expr.member.name === 'len' && typeof arrType.sizes[0] === 'number') {
            return { kind: 'int', value: BigInt(arrType.sizes[0]) }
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
      // In the declaration check, a type parameter's size is a sample
      // number, as a value parameter is (checkGenericBody)
      if ((this.currentInstance?.probe || this.probingParams) && holdsParam(resolvedType)) {
        this.sampledSize = true
        const sampled = byteSize(withParamsAs(resolvedType, sampleType(this.probeSample)))
        return { kind: 'int', value: sampled === null ? this.probeSample : BigInt(sampled) }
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
      type = this.resolveType(decl.type)
      // As in checkLetStmt: the value is checked against the annotation, which
      // stands, so `global p: ?*i32 = 0` is a pointer, not the literal's i32.
      this.checkExpr(decl.value, type)
    } else {
      // As in checkLetStmt: a constant takes its default type, down to its
      // literals, so `global g = 2147483648` is an i64 that can be assigned;
      // a literal that holds slices holds each as a slice of its length.
      const valueType = this.inferExpr(decl.value)
      type = this.concretize(valueType)
      if (emptyArrayIn(decl.value)) this.error(decl.value.span.start, 'cannot infer element type of empty array literal')
      this.settleLiteral(decl.value, type)
      this.typeDefault(decl.value, type, valueType)
    }

    // A global's value is a constant. A value refused already (a constant
    // that overflows) is told once.
    if (!this.overflowsIn(decl.value) && !this.isConstantInitializer(decl.value)) {
      this.error(decl.value.span.start, `global initializer must be a compile-time constant`)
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
  // whether or not its type resolved), or holds an if, which is
  // never constants (3.1). The .len of one that is no slice reads
  // nothing of it: an array's length is known when it is compiled (`p.len`
  // for p: *[N]T, 1.5), and where the array's type did not resolve, that
  // length is refused with it.
  private readsRunTime(expr: AST.Expr): boolean {
    if (holdsNode(expr, (node) => node.kind === 'IfExpr')) return true
    const lengthOnly = (node: { kind?: string }) => {
      if (node.kind !== 'MemberExpr') return false
      const member = (node as AST.MemberExpr)
      if (member.member.kind !== 'field' || member.member.name !== 'len') return false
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
    // none is constants: 0s
    if (isNoneLiteral(expr)) return true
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
      case 'UnaryExpr':
        // `&[1, 2]` and `&[]`, laid out in the data section: its address
        // of constants only, which are packed there
        {
          const laid = ungrouped(expr.operand)
          if (expr.op !== '&' || (laid.kind !== 'ArrayExpr' && laid.kind !== 'RepeatExpr') || laid.dataId === undefined) return false
          return (laid.kind === 'ArrayExpr' ? laid.elements : [laid.value]).every((e) => this.isConstantInitializer(e))
        }
      case 'ArrayExpr':
      case 'RepeatExpr':
        // An array behind a pointer or a slice lives in the data section,
        // like a string, and one held in registers is its elements: either
        // way, its elements are constants.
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
    // Its variables' types are settled as a function's are
    this.settlingTypes(decl.children.filter((item) => STATEMENT_KINDS.has(item.kind)), () => this.checkTestDeclOnce(decl, group))
  }

  private checkTestDeclOnce(decl: AST.TestDecl, group: { name: string; scope: Scope; vars: Set<string> } | null): void {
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
    // Messages, hover and an instance's label name what it declares under
    // the test as the test runner names it, its groups' names and its own,
    // written as a string is: test "t".helper, test "g > t".helper, not by
    // __test<n>. An empty name is a name, written `test ""` (refused, 12.6).
    const shown = `test ${spellString([...this.openTests, decl].map((t) => t.name).join(' > '))}`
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
    this.checkSize(`test "${decl.name}"`, decl.span, stmts)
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
    // The functions at its top are nested functions of the test (N5): each
    // seen from its declaration to the end of the test, with the tests
    // nested in it. A group's cannot use its variables, since its
    // statements never run (12.3): such a function is taken to capture
    // nothing, so its calls say nothing more.
    for (const item of decl.children) {
      switch (item.kind) {
        case 'TestDecl':
          this.checkTestDecl(item, { name: this.groupShown(), scope: testScope, vars: groupVars() })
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
        case 'FuncDecl': {
          const named = isGroup && !!item.ident && !isGenericDecl(item)
          if (named) {
            for (const [v, offsets] of this.captureUses(item).named) {
              const name = this.varById.get(v)?.v.name
              if (name !== undefined) for (const at of offsets) this.error(at, `'${name}' is a variable of ${this.groupShown()}, whose statements are never run (12.3): a function declared at its top cannot use it`)
            }
          }
          this.checkNestedDecl(item, named ? (nested) => { nested.captures = []; nested.writes = [] } : undefined)
          break
        }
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
  // written as a string is, `the group "shapes > rectangles"`
  private groupShown(): string {
    return `the group ${spellString(this.openTests.map((t) => t.name).join(' > '))}`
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
  // A body is checked with the types of its variables settled (type-system
  // §5.2, §5.14, §5.15): each `let` with no type that holds a number takes
  // the widest type its typed uses accept, where that holds what flows into
  // it, else the least type that holds what flows into it. The body is
  // checked with each variable at the type it had in the check before, and
  // what flowed into and out of each is noted; where a variable comes out
  // of another type, the check is taken back and made again with the new
  // types. Most bodies are checked once.
  checkFuncBody(decl: AST.FuncDecl, nested: NestedFunc | null = null, path?: string): void {
    if (nested && this.pins) this.checkFuncBodyOnce(decl, nested, path)
    else this.settlingTypes(decl.body, () => this.checkFuncBodyOnce(decl, nested, path))
  }

  private settlingTypes(body: unknown, check: () => void): void {
    if (this.pins || !untypedLetIn(body)) {
      check()
      return
    }
    let pins = new Map<number, ResolvedType>()
    const marks = literalMarks(body, () => false)
    const made = new Set<Instance>()
    this.settling = { asks: new Set(), made }
    try {
      this.settleRounds(body, check, pins, marks, made)
    } finally {
      this.settling = null
    }
  }

  // The rounds only propose types: each checks the body with the types the
  // one before solved, noting what flows where, and keeps nothing. The body
  // is then checked once more with each variable of the type solved for it,
  // exactly as if it were written, and that check is the body's: its errors
  // are the body's errors. A variable left of no type, or one the rounds did
  // not settle, is said where that check said nothing.
  private settleRounds(body: unknown, check: () => void, pins: Map<number, ResolvedType>, marks: ReturnType<typeof literalMarks>, made: Set<Instance>): void {
    let flow: Flow = { vars: new Map(), of: new Map(), pending: new Map() }
    let solved: ReturnType<typeof solveFlow> | null = null
    let moving: FlowVar[] = []
    const literalsSettled = this.literalsSettled
    // (rounds that come back to types they proposed before go round: they
    // stop there, as rounds that go on too long do)
    const proposed = new Set<string>()
    let again = false
    for (let round = 0; round === 0 || (moving.length > 0 && !again && round < flow.vars.size + 3); round++) {
      this.onlyNames(() => {
        flow = { vars: new Map(), of: new Map(), pending: new Map() }
        // (each check fixes each receiver anew, with the types the check
        // before solved: never the first check's guesses)
        const receivers = new Map<number, ResolvedType>()
        this.placed = new WeakMap()
        this.withFlow(flow, pins, receivers, check)
        solved = solveFlow(flow, (types) => this.concretize(this.unifyTypes(types)), receivers)
        // (one of no one type is checked again as refused)
        const types = solved.types
        const same = (v: FlowVar) => { const t = types.get(v.at) ?? v.given; return t === RECOVERY ? v.given === RECOVERY : v.given !== RECOVERY && typeEquals(t, v.given) }
        moving = [...flow.vars.values()].filter((v) => !v.exact && !same(v))
        if ([...receivers].some(([at, t]) => !typeEquals(t, pins.get(at) ?? t))) moving.push(...flow.vars.values())
        pins = types
        const key = [...types].map(([at, t]) => `${at}:${t === RECOVERY ? '' : typeToString(t)}`).join()
        again = proposed.has(key)
        proposed.add(key)
      }, false, true)
      for (const { node, marks: m } of marks) {
        delete node.mut
        delete node.dataId
        Object.assign(node, m)
      }
      this.literalsSettled = literalsSettled
    }
    const asks = new Set<Instance>()
    if (this.settling) this.settling.asks = asks
    const reported = this.errorsReported
    // (one of no type for no reason of its own, but a refused value that
    // flows into it, is of its value's type there: the refusal is said)
    const last = solved as ReturnType<typeof solveFlow> | null
    this.withFlow(null, new Map([...pins].filter(([at, t]) => t !== RECOVERY || !last?.refused.has(at) || last.problems.has(at))), null, check)
    // (what only a check with other types asked for is not made)
    for (const inst of made) if (!asks.has(inst) && !inst.retracted) this.retract(inst)
    if (this.errorsReported === reported && solved) this.noOneType(flow, solved, moving)
  }

  private withFlow(flow: Flow | null, pins: Map<number, ResolvedType>, receivers: Map<number, ResolvedType> | null, check: () => void): void {
    const prev = [this.flow, this.pins, this.receiverTypes] as const
    this.flow = flow
    this.pins = pins
    this.receiverTypes = receivers
    try {
      check()
    } finally {
      ;[this.flow, this.pins, this.receiverTypes] = prev
    }
  }

  private checkFuncBodyOnce(decl: AST.FuncDecl, nested: NestedFunc | null = null, path?: string): void {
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
    const looks = this.looks
    this.looks = undefined
    try {
      this.checkFuncBodyLooked(decl, inst, nested)
    } finally {
      this.looks = looks
    }
  }

  private checkFuncBodyLooked(decl: AST.FuncDecl, inst: Instance | null, nested: boolean): void {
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
      // value of a branch of an if. Such a value is checked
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
        const filled = this.resultsFilledBy(tailType)
        // A variable the body ends in goes to the results, as a returned one
        const filledShape = unwrap(filled)
        for (const end of branchTails(tail.expr)) {
          const value = ungrouped(end)
          if (plainNumber(filled)) this.flowVarOf(end)?.ups.push({ type: stripMax(filled), at: end.span.start })
          else if (value.kind === 'TupleExpr' && filledShape.kind === 'tuple') {
            for (const [i, arg] of value.elements.entries()) {
              const element = arg.name ? null : argValue(arg)
              const to = filledShape.fields[i]?.type
              if (!element || !to || !plainNumber(to)) continue
              for (const inner of branchTails(element)) this.flowVarOf(inner)?.ups.push({ type: stripMax(to), at: inner.span.start })
            }
          }
        }
        this.coerce(tail.expr, tailType, filled)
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

  // A body with named results that ends in an if of which one
  // branch ends in a value and another neither in a value nor in an exit
  // would drop the value silently: refused at that branch (#211).
  private halfValued(written: AST.Expr): void {
    const expr = ungrouped(written)
    const branches: AST.FuncBody[] = expr.kind === 'IfExpr' ? completeBranches(expr, this.exhaustive) ?? [] : []
    if (branches.length === 0) return
    const valued = (type: ResolvedType | undefined) => !!type && type.kind !== 'void' && !(type.kind === 'tuple' && type.fields.length === 0)
    const kinds = branches.map((b): 'value' | 'exit' | 'none' => {
      if (b.kind === 'ArrowBody') return valued(this.exprTypes.get(b.expr)) ? 'value' : 'none'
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
        // A named result starts at its type's zero, and a plain pointer has
        // none (type-system.md §9 rule 4): not at any depth
        const held = kind === 'return' && param?.kind !== 'param' ? plainPointerIn(resolvedType) : null
        if (held) {
          this.error(field.span.start, `result '${field.ident}' has no starting value: a named result starts at zero, and ${typeToString(held)} is never zero; return the value instead (-> ${typeText(field.type)}), or make it optional`)
        }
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
      case 'PatternAssign':
        this.checkPatternAssign(stmt)
        break
      case 'ExpressionStmt':
        this.markStatement(stmt.expr, !valueUsed)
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
          // What is deferred is a call: an expression that only computes a
          // value would compute it for nothing.
          // A name by itself (defer flush) is that one error; what else
          // is written is checked still, for its own errors.
          const deferred = ungrouped(stmt.expr)
          if (deferred.kind !== 'CallExpr') this.error(stmt.expr.span.start, `defer takes a call: defer f(x)`)
          if (deferred.kind !== 'IdentExpr') {
            this.markStatement(stmt.expr, true)
            this.inferExpr(stmt.expr)
          }
          // A constructor is written as a call, and makes a value only
          if (deferred.kind === 'CallExpr' && (this.payloads.has(deferred) || this.calls.get(deferred)?.kind === 'TupleExpr' || (deferred.callee.kind === 'IdentExpr' && this.lookup(deferred.callee.name)?.kind === 'type'))) {
            this.error(stmt.expr.span.start, `defer takes a call of a function: ${exprText(deferred.callee) ?? 'this'}(...) makes a value, which nothing would take`)
          }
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
        // A view's pointer and length are worked out from its source, never
        // stored: s.u8.len is no place (its elements are, s.u8[0])
        if (stmt.target.kind === 'MemberExpr' && stmt.target.member.kind === 'field') {
          const inner = ungrouped(stmt.target.object)
          const viewed = (inner.kind === 'MemberExpr' && inner.member.kind === 'type')
            || (inner.kind === 'CallExpr' && inner.callee.kind === 'IdentExpr' && inner.callee.name === 'view' && !this.lookup('view'))
          if (viewed) {
            this.error(stmt.span.start, `cannot assign to a part of a type view: it is worked out from its source, not stored — write to its elements, or to the source`)
            this.writingTo = null
            this.inferExpr(stmt.value)
            break
          }
        }
        // p.u32 is the memory p reaches seen as u32 values: it loads nothing,
        // so there is no place behind it to store to. The place is p.u32[0].
        if (stmt.target.kind === 'MemberExpr' && stmt.target.member.kind === 'type') {
          const pun = typeToString(this.resolveType(stmt.target.member.type))
          // A pointer to a type that did not resolve is a pointer all the
          // same: the pun is it as a many-pointer, as on any other.
          const object = this.exprTypes.get(stmt.target.object)
          const of = object && unwrap(object)
          const shown = targetType && ['pointer', 'slice'].includes(unwrap(targetType).kind) ? typeToString(targetType)
            : of?.kind === 'pointer' && unresolved(of) ? `[*]${of.mutable ? 'mut ' : ''}${pun}`
            : null
          // A view of a value in registers was refused already
          if (shown || targetType !== RECOVERY) {
            this.error(stmt.span.start, shown
              ? `cannot assign to .${pun}: it is the memory seen as ${shown}, not the ${pun} at its start — write .${pun}[0] = value to store one`
              : `cannot assign to .${pun}: a type view is not a place a value can be stored to`)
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
        const into = this.flowVarOf(stmt.target)
        if (targetType && stmt.op === '=' && into) {
          // What is assigned to an inferred variable flows into it
          this.flowAssign(into, stmt.value, targetType)
        } else if (targetType && stmt.op === '=') {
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
        this.boundUse(stmt.iterable, iterableType)
        // Determine element type from iterable
        let elemType: ResolvedType = primitive('u32') // default: unsigned index
        // The index of an element loop: a u32#N over a *[N]T (#230), which
        // it always is, as a loop's variables are read-only (#232)
        let indexType: ResolvedType = primitive('u32')
        const pointee = iterableType.kind === 'pointer' ? unwrap(iterableType.pointee) : null
        const count = iterableType.kind === 'comptime_int' || iterableType.kind === 'primitive'
        if (count && stmt.binding.index) {
          this.error(stmt.binding.span.start, `a count loop has one variable: for ${stmt.binding.value} in n counts, and an index is for an element loop over an array or slice`)
        } else if (count && stmt.binding.address) {
          this.error(stmt.binding.span.start, `a count loop has no elements to take the address of: for ${stmt.binding.value} in n counts`)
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
          elemType = iterableType.element
        } else if (pointee?.kind === 'array' && pointee.sizes?.length === 1 && typeof pointee.sizes[0] === 'number') {
          elemType = pointee.element
          if (pointee.sizes[0] > 0) indexType = primitive('u32', pointee.sizes[0])
        } else if (pointee?.kind === 'array' && framedArray(iterableType)) {
          // A terminated array is read up to its zero (5.16)
          elemType = pointee.element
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
          // is looped over; its body says nothing more of it.
          const shown = typeToString(iterableType.kind === 'enum' ? iterated : iterableType)
          this.error(stmt.iterable.span.start, stmt.binding.address && iterableType.kind === 'array'
            ? `for &${stmt.binding.value} takes the address of each element: ${shown} is held in registers, which have no addresses`
            : `cannot iterate over ${shown}: use a count, a slice, or a pointer to a fixed-size array`)
          elemType = RECOVERY
        } else if (!isInteger(iterableType) || (byteSize(iterableType) ?? 8) > 4) {
          // The loop variable is a u32 compared with the count.
          this.error(stmt.iterable.span.start, this.tooWide(stmt.iterable, iterableType, 'a loop count') ?? `a loop count must be an integer of at most 32 bits, not ${typeToString(iterableType)}`)
        }
        // The value of each element is held by value in the variable; with
        // &, its address is, as &xs[i] is: writable where the sequence is,
        // and never into a terminated array (5.19)
        const element = elemType
        if (stmt.binding.address && !count && elemType !== RECOVERY) {
          const writable = (iterableType.kind === 'slice' || iterableType.kind === 'pointer') && !!iterableType.mutable && !framedArray(iterableType)
          elemType = pointer(element, writable)
        } else {
          elemType = this.heldByValue(element, stmt.binding.span.start, () => typeToString(element))
        }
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
    // A variable of a type parameter: as its operator does (paramOperands)
    if (target.kind === 'param') {
      const needed: TypeClass = ['+', '-', '*', '/'].includes(op) ? 'num' : 'int'
      if (!inClass(target, needed)) {
        this.error(stmt.span.start, classNeeded(`'${stmt.op}'`, target, needed))
        this.inferExpr(stmt.value)
        return
      }
      if (!SHIFT_OPS.has(op) || typeEquals(unwrap(this.inferExpr(stmt.value)), target)) {
        this.checkExpr(stmt.value, targetType)
        const count = this.castCount(stmt.value, target)
        if (count !== null && SHIFT_OPS.has(op) && this.shiftTooWide(stmt.value, target, count)) return
        const divisor = this.constantAs(stmt.value, target)
        if (divisor?.some((c) => c.value === 0n) && this.zeroDivisor(op, target, comptimeInt(0n))) this.error(stmt.value.span.start, byZero(op, target, divisor))
        return
      }
      const valueType = this.inferExpr(stmt.value)
      const value = unwrap(valueType)
      const width = Math.min(...(classNumbers(target.class) ?? []).map((n) => (byteSize(n) ?? 4) * 8), 64)
      if (value.kind === 'comptime_int') {
        if (value.value < 0n || value.value >= BigInt(width)) {
          this.error(stmt.value.span.start, `shift count ${value.value} is not below the width of every type ${target.name}: ${target.class} may be, which is ${width} bits at least`)
        } else this.coerce(stmt.value, valueType, primitive('u32'))
      } else if (value.kind === 'param' ? inClass(value, 'int') : value.kind === 'primitive' && isInteger(value)) {
        // (a count of any integer type, x <<= n, 4.2; a constant one below
        // the width)
        const count = this.evalComptimeExpr(stmt.value, true)
        if (count?.kind === 'int') this.shiftTooWide(stmt.value, target, { count: count.value, width })
      } else {
        this.error(stmt.span.start, `${noOperator(stmt.op, targetType, valueType)}: a value of the type parameter ${target.name} meets one of ${target.name} or a constant`)
      }
      return
    }
    if (target.kind !== 'primitive') {
      // p += n moves a pointer: n is an integer that fits an address.
      const valueType = this.inferExpr(stmt.value)
      const value = unwrap(valueType)
      const pointerProblem = target.kind === 'pointer' ? this.pointerArithmetic(op, target, value, targetType, valueType) : null
      if (target.kind === 'pointer' && !pointerProblem) this.boundUse(stmt.value, value)
      if (pointerProblem) {
        this.error(stmt.span.start, pointerProblem.replace(`'${op}'`, `'${stmt.op}'`))
      } else if (target.kind === 'pointer' && value.kind === 'comptime_int') {
        this.coerce(stmt.value, valueType, addressType(value))
      } else if (target.kind !== 'pointer' || !isInteger(value) || (byteSize(value) ?? 8) > 4) {
        this.error(stmt.span.start, (target.kind === 'pointer' && this.tooWide(stmt.value, valueType, 'an offset')) || noOperator(stmt.op, targetType, valueType))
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
      } else if (value.kind === 'param') {
        // A count of an int type parameter is an integer count (8.3)
        if (!inClass(value, 'int')) {
          this.error(stmt.value.span.start, classNeeded(`'${stmt.op}'`, value, 'int'))
          return
        }
        const bits = BigInt((byteSize(target) ?? 4) * 8)
        const over = this.constantAs(stmt.value, value)?.find((c) => c.value < 0n || c.value >= bits)
        if (over) {
          this.error(stmt.value.span.start, `shift count ${over.value} is not below the width of ${typeToString(targetType)}, ${bits} bits`)
          return
        }
      } else if (!isInteger(value)) {
        this.error(stmt.value.span.start, `'${stmt.op}' needs an integer count, not ${typeToString(valueType)}`)
        return
      }
      this.checkResultInRange(stmt, op, targetType)
      return
    }
    const reported = this.errorsReported
    const into = SHIFT_OPS.has(op) ? null : this.flowVarOf(stmt.target)
    if (into) this.flowAssign(into, stmt.value, targetType, true)
    else {
      // (`x op= e` is `x = x op e`: the operator's register is of x's type,
      // a use of what it is computed from, as at any typed site)
      if (this.flow && this.looking === 0 && plainNumber(targetType)) this.useThrough(stmt.value, { type: stripMax(targetType), at: stmt.value.span.start })
      for (const end of branchTails(stmt.value)) this.noBounds.add(ungrouped(end))
      this.noBounds.add(ungrouped(stmt.value))
      this.checkExpr(stmt.value, targetType)
    }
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
      type = this.resolveType(stmt.type)
      // The expected type goes down into the value; the annotation stands,
      // even where the value does not fit it.
      this.checkExpr(stmt.value, type)
    } else if (this.flowTupleLet(stmt)) {
      // (an empty literal in it has no type to write, as below)
      if (emptyArrayIn(stmt.value)) this.error(stmt.value.span.start, 'cannot infer element type of empty array literal')
      this.exactNames(stmt.pattern, 0)
      return
    } else {
      // A variable of a number takes the type its uses settled on
      // (checkFuncBody), as if it were written: its value is checked
      // against that type, as a written one's is, and what it is by
      // itself is what flows in
      const named = stmt.pattern.kind === 'IdentPattern' && stmt.pattern.name !== '_' ? stmt.pattern : null
      // (in the check that is the body's, a look sees it as written too)
      const pinned = named && (this.looking === 0 || !this.flow) ? this.pins?.get(named.span.start) : undefined
      // (what it is alone only says whether it is a number: whatever is
      // wrong with it is said where it is checked at the type, as written)
      const peeked = pinned ? this.attempt(stmt.value, () => this.inferExpr(stmt.value)) : null
      const asWritten = pinned && peeked && peeked !== RECOVERY && (plainNumber(this.concretize(peeked)) || isComptimeNumber(unwrap(peeked)))
      if (asWritten) this.flowsInto(stmt.value)
      // (one of no one type is checked as before, and refused again)
      const valueType = asWritten && peeked && pinned !== RECOVERY ? (this.checkExpr(stmt.value, pinned) === RECOVERY ? RECOVERY : peeked) : this.inferExpr(stmt.value)
      const own = this.concretize(valueType)
      // An empty array literal has no type to write: also its address, `&[]`,
      // and either in a tuple, `(&[], 1)`
      if (emptyArrayIn(stmt.value)) {
        this.error(stmt.value.span.start, 'cannot infer element type of empty array literal')
      }
      if (asWritten && pinned) type = pinned
      else {
        // Concretize comptime types for variables
        type = own
        this.settleLiteral(stmt.value, type)
        // A constant initializer takes the variable's type, down to its literals.
        this.typeDefault(stmt.value, type, valueType)
      }
      if (named && this.flow && this.looking === 0 && plainNumber(type)) {
        const v: FlowVar = { name: named.name, at: named.span.start, given: type, lits: [], lows: [], ups: [], from: [], operands: [] }
        this.flowInto(v, stmt.value, valueType)
        this.flow.vars.set(v.at, v)
        this.bindPattern(stmt.pattern, type)
        const sym = this.lookup(named.name)
        if (sym) this.flow.of.set(sym, v.at)
        return
      }
    }
    // The variable is held by value: said where its type is written, or else
    // at the variable
    const written = stmt.type
    const held = type
    type = this.heldByValue(type, (written ?? stmt.pattern).span.start, () => (written ? typeText(written) : typeToString(held)))

    // Add bindings from pattern and record types
    this.bindPattern(stmt.pattern, type)
    if (!stmt.type && ungrouped(stmt.value).kind === 'TupleExpr') this.exactNames(stmt.pattern, 0)
  }

  // The names of numbers in a pattern nested in a tuple literal's let are
  // their fields' types, which nothing widens: a use that would is an error
  // rather than a wrap. (A tuple value's names are its
  // fields' types, as written: no use widens them, so none is an error.)
  private exactNames(pattern: AST.Pattern, depth: number): void {
    const flow = this.flow
    if (!flow || this.looking > 0) return
    if (pattern.kind === 'TuplePattern') {
      for (const e of pattern.elements) {
        const part = e.kind === 'positional' ? e.pattern : ({ kind: 'IdentPattern', name: e.binding ?? e.field, span: { ...e.span, start: namedPartAt(e) } } as AST.Pattern)
        this.exactNames(part, depth + 1)
      }
      return
    }
    // (a name the let's pattern made an inferred variable is not exact)
    if (depth < 1 || pattern.kind !== 'IdentPattern' || pattern.name === '_') return
    const sym = this.lookup(pattern.name)
    if (!sym || !isVariable(sym) || sym.type === RECOVERY || !plainNumber(sym.type) || flow.of.has(sym)) return
    const v: FlowVar = { name: pattern.name, at: pattern.span.start, given: sym.type, lits: [], lows: [{ type: stripMax(sym.type), at: pattern.span.start }], ups: [], from: [], operands: [], exact: true }
    flow.vars.set(v.at, v)
    flow.of.set(sym, v.at)
  }

  // `let (a, b) = (x, y)`, `let (t:, y:) = (t: x, y: 1)`: a tuple literal
  // taken apart, by position or by name, gives each name of a number an
  // inferred variable, as `let a = x` does. Its type settled on is the type
  // its element is checked against, as in `let (a, b): (A, B) = ...`. False
  // where the statement is no such let, which is then checked as any let: a
  // tuple value, `let (a, b) = pair()`, is not widened, each name being its
  // field's type.
  private flowTupleLet(stmt: AST.LetStmt): boolean {
    const flow = this.flow
    const pattern = stmt.pattern
    const literal = ungrouped(stmt.value)
    if (!this.pins || this.looking > 0 || pattern.kind !== 'TuplePattern' || literal.kind !== 'TupleExpr') return false
    const peeked = this.peek(stmt.value)
    const looked = unwrap(this.concretize(peeked))
    if (looked.kind !== 'tuple' || literal.elements.length !== looked.fields.length) return false
    if (!pattern.elements.some((e) => e.kind === 'named') && looked.fields.length !== pattern.elements.length) return false
    // (a positional part takes the field of its position, a part by name
    // the field of its name; one field taken twice is checked as any let)
    const names: ({ name: string; span: AST.Span } | null)[] = looked.fields.map(() => null)
    const taken = new Set<number>()
    for (const [i, e] of pattern.elements.entries()) {
      const index = e.kind === 'named' ? looked.fields.findIndex((f) => f.name === e.field) : i
      if (index < 0 || index >= looked.fields.length || taken.has(index)) return false
      taken.add(index)
      if (e.kind === 'named') names[index] = { name: e.binding ?? e.field, span: { ...e.span, start: namedPartAt(e) } }
      else if (e.pattern.kind === 'IdentPattern' && e.pattern.name !== '_') names[index] = e.pattern
    }
    const elementOf = (i: number) => {
      const named = looked.fields[i].name
      const arg = (named ? literal.elements.find((a) => a.name === named) : undefined) ?? literal.elements[i]
      return arg ? argValue(arg) : null
    }
    const types = looked.fields.map((f, i) => {
      const pin = names[i] ? this.pins?.get((names[i] as { span: AST.Span }).span.start) : undefined
      return pin && plainNumber(f.type) ? pin : f.type
    })
    const expected = tuple(looked.fields.map((f, i) => ({ ...f, type: types[i] })))
    // (a variable given in it is copied: what it flows into says where it goes)
    for (const arg of literal.elements) {
      const given = argValue(arg)
      if (given) this.noBounds.add(ungrouped(given))
    }
    const checked = this.checkExpr(stmt.value, expected)
    this.bindPattern(pattern, checked === RECOVERY ? RECOVERY : this.heldByValue(expected, pattern.span.start, () => typeToString(expected)))
    for (const [i, name] of flow ? names.entries() : []) {
      const given = elementOf(i)
      if (!flow || !name || !given || !plainNumber(types[i])) continue
      const v: FlowVar = { name: name.name, at: name.span.start, given: types[i], lits: [], lows: [], ups: [], from: [], operands: [] }
      const ownField = (unwrap(peeked) as { fields?: ResolvedField[] }).fields?.[i]?.type
      const constant = ownField && isComptimeNumber(unwrap(ownField)) ? this.evalComptimeExpr(given) : null
      const elementOwn = constant?.kind === 'int' ? comptimeInt(constant.value) : constant?.kind === 'float' ? comptimeFloat(constant.value) : (this.exprTypes.get(given) ?? types[i])
      this.flowInto(v, given, this.coercions.has(given) && !constant ? looked.fields[i].type : elementOwn)
      flow.vars.set(v.at, v)
      const sym = this.lookup(name.name)
      if (sym) flow.of.set(sym, v.at)
    }
    return true
  }

  // The operands of one register meet (an operator's, a builtin's; `total
  // += i`: a variable and what is added to it): each inferred variable an
  // operand is computed from in its type (`v` in `0 - v < n`) meets the type
  // of each other operand, a use of a variable of constants (`i < n`,
  // solveFlow). That type is as this round checks it, with each inferred
  // variable of the type the round before solved: the rounds end where that
  // is what it settles on. (`of`: the variables the other is computed from,
  // where it is of them and constants alone: its type is then only theirs,
  // which the solver has)
  private operandsMeet(parts: (AST.Expr | FlowVar)[], types: ResolvedType[]): void {
    if (!this.flow || this.looking > 0) return
    for (const [j, other] of parts.entries()) {
      if (types[j] === RECOVERY || !plainNumber(stripMax(types[j])) || isComptimeNumber(unwrap(types[j]))) continue
      const leaves = 'lits' in other ? { vars: [other], typed: [] } : this.leavesOf(other)
      const of = leaves.typed.length === 0 && leaves.vars.length > 0 ? leaves.vars.map((u) => u.at) : undefined
      for (const [i, side] of parts.entries()) {
        if (i !== j && !('lits' in side)) this.useThrough(side, { type: stripMax(types[j]), at: side.span.start, met: true, ...(of && { of }) }, leaves.vars)
      }
    }
  }

  // (a shift's operands are apart)
  private operandBounds(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType): void {
    if (!SHIFT_OPS.has(expr.op) && expr.op !== '&&' && expr.op !== '||') this.operandsMeet([expr.left, expr.right], [leftType, rightType])
  }

  // What a value is computed from in its own type: the inferred variables,
  // the constants, and the types of the other parts (null for one with no
  // number type recorded), through an if's branches, a negation, an
  // operator whose result is its operands' type (a shift's value, not its
  // count, but for a constant's, which is of its count's type), an element
  // of a tuple literal, and a call whose result is of its operands' type (a
  // method's too)
  // A use of a value computed from variables: of each of them, where the
  // value is computed of the use's kind (an integer computed is converted
  // to a float where it is used, so a float use of one computed from an
  // integer type, or from a variable of integers, is none)
  private useThrough(expr: AST.Expr, bound: FlowBound, others: FlowVar[] = []): void {
    const leaves = this.leavesOf(expr)
    const float = isFloat(unwrap(bound.type))
    const kind = (t: ResolvedType | null) => !!t && plainNumber(t) && isFloat(unwrap(t)) !== float
    // (a float use among integer types alone is one of a variable that is
    // a float by what flows in, which makes the register one: `mixed`)
    const beside = leaves.typed.map((t) => t.type ?? this.valueOf(t.expr))
    const mixed = beside.some(kind)
    if (mixed && (!float || beside.some((t) => !!t && plainNumber(t) && isFloat(unwrap(t))))) return
    const along = leaves.vars.length > 1 ? leaves.vars.map((u) => u.at) : undefined
    for (const u of leaves.vars) if (!others.includes(u) && !leaves.fixed.includes(u)) u.operands.push({ ...bound, ...(mixed && { mixed }), ...(along && { along: along.filter((w) => w !== u.at) }) })
    // (a variable a branch of an if declares is not in scope yet: the use
    // reaches it where the branch is checked, `j` in `(if p { let j = x + 1;
    // j } else { y }) + 1`)
    for (const name of leaves.unseen) this.flow?.pending.set(name, [...(this.flow.pending.get(name) ?? []), bound])
  }

  // A name is in scope where it is checked: a use said of it before is its
  // use (useThrough)
  private reached(expr: AST.Expr): void {
    const bounds = this.looking === 0 ? this.flow?.pending.get(expr) : undefined
    const v = bounds && this.flowVarOf(expr, true)
    if (!bounds || !v) return
    v.operands.push(...bounds)
    this.flow?.pending.delete(expr)
  }

  private leavesOf(expr: AST.Expr): { vars: FlowVar[]; lits: FlowBound[]; typed: { type: ResolvedType | null; at: number; expr: AST.Expr }[]; unseen: AST.Expr[]; fixed: FlowVar[] } {
    const vars: FlowVar[] = []
    const lits: FlowBound[] = []
    const typed: { type: ResolvedType | null; at: number; expr: AST.Expr }[] = []
    // (names not in scope here, declared in a branch of an if: typed by
    // what they were, and reached by a use where they are declared)
    const fixed: FlowVar[] = []
    const unseen: AST.Expr[] = []
    const walk = (x: AST.Expr): void => {
      const e = ungrouped(x)
      const v = this.flowVarOf(e)
      const tails = e.kind === 'IfExpr' ? branchTails(e) : []
      // (a builtin that is an operator is a register of its operands, as
      // `+` is; a generic's are those of its type parameter's type, in its
      // method form too, whether the call was looked at before or not)
      const operands = e.kind !== 'CallExpr' ? null : (this.registerParts(e) ?? this.operandsOf(this.methodCall(e, 'generic') ?? e))
      // (a variable that is a method call's receiver is fixed where the
      // call stands: it flows into the call's value, and no use reaches it)
      const receiver = operands && e.kind === 'CallExpr' && e.callee.kind === 'MemberExpr' && this.flowVarOf(ungrouped(e.callee.object))
      if (receiver) fixed.push(receiver)
      if (v) {
        if (!vars.includes(v)) vars.push(v)
      } else if (tails.length > 0 && !tails.includes(e)) tails.forEach(walk)
      else if (e.kind === 'UnaryExpr' && (e.op === '-' || e.op === '~')) walk(e.operand)
      // (a shift is of its value's type, whatever its count's: 1 << n is a
      // constant's)
      else if (e.kind === 'BinaryExpr' && SHIFT_OPS.has(e.op)) walk(e.left)
      else if (e.kind === 'BinaryExpr' && ARITHMETIC_OPS.has(e.op)) {
        walk(e.left)
        walk(e.right)
      } else if (e.kind === 'MemberExpr' && ungrouped(e.object).kind === 'TupleExpr') {
        const { elements } = ungrouped(e.object) as AST.TupleExpr
        const part = e.member.kind === 'index' ? elements[e.member.value] : elements.find((a) => a.name === (e.member as { name: string }).name)
        if (part && argValue(part)) walk(argValue(part) as AST.Expr)
      } else if (operands) operands.forEach(walk)
      else {
        // (a constant: a literal, or a def of one)
        const constant = (e.kind === 'LiteralExpr' && isComptimeNumber(unwrap(this.inferLiteral(e)))) || (e.kind === 'IdentExpr' && this.isNumberDef(e)) ? this.evalComptimeExpr(e) : null
        if (constant?.kind === 'int' || constant?.kind === 'float') lits.push({ type: constant.kind === 'int' ? comptimeInt(constant.value) : comptimeFloat(constant.value), at: e.span.start })
        else {
          if (e.kind === 'IdentExpr' && this.flow && this.looking === 0 && !this.lookup(e.name)) unseen.push(e)
          typed.push({ type: this.exprTypes.get(e) ?? null, at: e.span.start, expr: e })
        }
      }
    }
    walk(expr)
    return { vars, lits, typed, unseen, fixed }
  }

  // The arguments a call's value is of the type of: a builtin's as min or
  // abs, and a generic's whose result is a type parameter, those it is
  // given for parameters of that type, where an inferred variable is among
  // them (its instance is what the variable is solved to)
  private operandsOf(call: AST.CallExpr): AST.Expr[] | null {
    const callee = call.callee.kind === 'IdentExpr' ? call.callee.name : null
    const sym = callee ? this.lookup(callee) : null
    const values = call.args.flatMap((a) => (a.value ? [a.value] : []))
    if (callee && OPERAND_BUILTINS.has(callee) && sym?.kind !== 'func' && sym?.kind !== 'generic') return values
    if (sym?.kind !== 'generic' || !namesParameterOf(sym.decl.signature.output, sym.decl) || call.args.some((a) => a.name)) return null
    const params = genericParams(sym.decl)
    const given = call.args.length === params.length ? params : params.filter((p) => !p.comptime)
    const result = typeText(sym.decl.signature.output)
    const of = values.filter((_, i) => given.length === values.length && typeText(given[i].type) === result)
    return of.some((a) => this.flowVarOf(a)) ? of : null
  }

  private isNumberDef(e: AST.IdentExpr): boolean {
    const sym = this.readAs.get(e) ?? this.lookup(e.name)
    return sym?.kind === 'def' && isComptimeNumber(unwrap(sym.type))
  }

  // The inferred variable an expression names, by itself (in parentheses
  // too): the one it was read as, where it was checked; `unread`: before it
  // is, the one the scope has (what a look read it as is gone)
  private flowVarOf(expr: AST.Expr | AST.LValue, unread = false): FlowVar | null {
    if (!this.flow || this.looking > 0) return null
    const e = expr.kind === 'IdentPattern' ? expr : ungrouped(expr as AST.Expr)
    if (e.kind !== 'IdentExpr' && e.kind !== 'IdentPattern') return null
    const sym = (e.kind === 'IdentExpr' && !unread ? this.readAs.get(e) : undefined) ?? this.lookup(e.name)
    const at = sym && this.flow.of.get(sym)
    return at === undefined || at === null ? null : (this.flow.vars.get(at) ?? null)
  }

  // A value flows into an inferred variable: its value, an assignment, a
  // compound assignment (`op`: the variable is an operand of it too). `own`
  // is the value's type by itself. What flows in is what the value is made
  // of, never the type a variable was guessed to have: a variable by itself
  // is copied, a constant is a constant, each branch of an if flows in by
  // itself, and a value of operators is a term of the variables and typed
  // operands it is computed from (solveFlow).
  // `branch`: the value is a branch's of an if of that type by itself (a
  // constant, where its branches are constants: one constant, as any).
  private flowInto(v: FlowVar, value: AST.Expr, own: ResolvedType, op = false, branch?: ResolvedType): void {
    const e = ungrouped(value)
    const from = this.flowVarOf(e)
    // (an integer of an if that is a float is converted to that float where
    // it stands: what flows in is the float)
    const as = branch && isFloat(unwrap(branch)) ? { as: branch } : undefined
    if (from === v) return
    if (from && !op) {
      v.from.push({ v: from.at, at: value.span.start, ...as })
      return
    }
    const leaves = this.leavesOf(value)
    const tails = e.kind === 'IfExpr' ? branchTails(e) : []
    if (!op && tails.length > 0 && !tails.includes(e)) {
      // Each branch flows in by itself, an if being a register (§3.3): what
      // it is by itself where it stands (ifLook), never what the if's join
      // made of it; a constant as it is, with its steps (one of a type of
      // its own, 1:u64, is a typed value)
      for (const tail of tails) {
        const parts = this.leavesOf(tail)
        const mine = parts.vars.length + parts.typed.length === 0 ? this.peek(tail) : (this.placed.get(ungrouped(tail)) ?? this.exprTypes.get(ungrouped(tail)))
        if (mine) this.flowInto(v, tail, mine, false, own)
      }
      return
    }
    const vars = [...new Set([...(op ? [v] : []), ...leaves.vars])].map((u) => u.at)
    const types = leaves.typed.flatMap((t) => (t.type && t.type !== RECOVERY && isNumeric(unwrap(t.type)) && unwrap(t.type).kind === 'primitive' ? [{ type: stripMax(t.type), at: t.at }] : []))
    if (vars.length === 0) {
      // (a value of no variable is of its own type, a constant one with
      // its steps, also shifted, 1 << n; a refused one has none, and says
      // nothing more)
      if (own === RECOVERY) v.refused = true
      else if (this.constantShift(value)) v.lits.push(...leaves.lits)
      else if (isComptimeNumber(unwrap(own))) v.lits.push({ type: unwrap(own), at: value.span.start, ...(branch && !isComptimeNumber(unwrap(branch)) && { branch: true }) })
      else if (plainNumber(stripMax(own))) v.lows.push({ type: as && isInteger(unwrap(own)) ? as.as : stripMax(own), at: value.span.start })
      return
    }
    // (a constant beside variables alone is held as one that flows in is:
    // `(-2) + v` with a u8 is of a type that holds both)
    const float = leaves.lits.find((l) => unwrap(l.type).kind === 'comptime_float')
    if (types.length === 0 && !op && !float) v.lits.push(...leaves.lits)
    else v.consts = [...(v.consts ?? []), ...leaves.lits]
    v.terms = [...(v.terms ?? []), { vars, types, float, at: value.span.start, ...as }]
  }

  // A value assigned or added to an inferred variable: checked against the
  // variable's type as it stands, and noted as flowing into it
  private flowAssign(v: FlowVar, value: AST.Expr, targetType: ResolvedType, op = false): void {
    // `i = i + 1` is `i += 1`: the other operand flows in through the operator
    const sum = ungrouped(value)
    if (!op && sum.kind === 'BinaryExpr' && ARITHMETIC_OPS.has(sum.op)) {
      const [self, other] = this.flowVarOf(sum.left) === v ? [sum.left, sum.right] : this.flowVarOf(sum.right) === v ? [sum.right, sum.left] : [null, null]
      if (self && other) {
        // (looked at before it is checked, which keeps its conversion)
        const untyped = isComptimeNumber(unwrap(this.peek(other)))
        const own = this.inferExpr(value)
        const constant = untyped ? this.evalComptimeExpr(other) : null
        const otherOwn = constant?.kind === 'int' ? comptimeInt(constant.value) : constant?.kind === 'float' ? comptimeFloat(constant.value) : (this.exprTypes.get(other) ?? own)
        this.flowInto(v, other, otherOwn, true)
        const fixed = this.receiverTypes?.get(v.at)
        if (fixed && plainNumber(own) && !numberWidens(stripMax(own), fixed)) return
        this.coerce(value, own, targetType)
        return
      }
    }
    // (what it is by itself flows in; it is checked against the variable's
    // type, as a value assigned or added to a written one is)
    const own = this.peek(value)
    // (one a receiver's fixed type does not hold is said once, at the end)
    const fixed = this.receiverTypes?.get(v.at)
    const unfit = fixed && plainNumber(own) && !numberWidens(stripMax(own), fixed)
    if (unfit || own === RECOVERY) this.inferExpr(value)
    else {
      this.flowsInto(value)
      this.checkExpr(value, targetType)
    }
    this.flowInto(v, value, own, op)
    if (op) this.operandsMeet([value, v], [RECOVERY, v.given])
  }

  // A value that flows into an inferred variable, checked against its type:
  // a variable it is, or a branch ends in, is no typed site there
  private flowsInto(value: AST.Expr): void {
    for (const end of branchTails(value)) this.noBounds.add(ungrouped(end))
    this.noBounds.add(ungrouped(value))
  }

  // Where a variable is given at a typed site: an upper bound on its type.
  // Gives true where its type does not fit: the check that settles the body
  // says so, if it still does not, in place of the error the site gives.
  private flowOut(expr: AST.Expr, expected: ResolvedType, cap = false): boolean {
    // (given to a generic it is no typed site: it is the type it settles
    // on there too, which may decide a type parameter)
    if (this.noBounds.has(ungrouped(expr)) || this.joining.has(ungrouped(expr)) || !plainNumber(expected) || expected === RECOVERY) return false
    // (a site is said before its value is checked, a bound after)
    const v = this.flowVarOf(expr, !cap)
    const bound: FlowBound = { type: stripMax(expected), at: expr.span.start, ...(cap && { cap }) }
    // (a value computed from variables bounds those of constants, where
    // they fit it: `f(v + 1)`; an if's branches are checked at the site
    // each by itself)
    if (!v && this.looking === 0 && ungrouped(expr).kind !== 'IfExpr') this.useThrough(expr, bound)
    if (!v) return false
    v.ups.push(bound)
    if (v.given === RECOVERY || typeAssignable(expected, v.given)) return false
    this.inferExpr(expr)
    const type = v.given
    this.exprTypes.set(expr, type)
    if (ungrouped(expr) !== expr) this.exprTypes.set(ungrouped(expr), type)
    return true
  }

  // Said where the body's check said nothing: each variable left of no type,
  // by what has no one type (`'v' takes an i32 at 3:5 and a u64 at 4:3`),
  // once for what flows on from it; and, where that says nothing, each one
  // the rounds did not settle, and each of no type, by itself. (Where the
  // module has errors already, one of no type says nothing more: a value
  // refused there is of no type here.)
  private noOneType(flow: Flow, solved: ReturnType<typeof solveFlow>, moving: FlowVar[]): void {
    const where = (at: number) => (this.source ? ` at ${lineAndColumn(this.source, at % INSTANCE_STRIDE)}` : '')
    const article = (t: ResolvedType) => (t.kind === 'comptime_int' || t.kind === 'comptime_float' ? '' : /^[if]\d/.test(typeToString(t)) ? 'an ' : 'a ')
    const said = (b: FlowBound) => `${article(b.type)}${typeToString(b.type)}${where(b.at)}`
    const reported = this.errorsReported
    const none = [...flow.vars.values()].filter((v) => solved.types.get(v.at) === RECOVERY)
    for (const v of none) {
      const problem = solved.problems.get(v.at)
      if (!problem || problem.kind === 'none') continue
      const { one, other } = problem
      const why = isFloaty(heldOf(one.type)) !== isFloaty(heldOf(other.type)) ? "an integer and a float meet at no type, convert one with 'as'" : 'they meet at no type, write its type'
      const how = problem.kind === 'goes' ? `takes ${said(one)}, but goes to` : `${problem.kind === 'join' ? 'takes' : 'goes to'} ${said(one)} and`
      this.error(other.at, `'${v.name}' ${how} ${said(other)}: ${why}`)
    }
    // (a name of a nested pattern is its field's type, which nothing widens)
    for (const v of flow.vars.values()) {
      const wider = solved.types.get(v.at)
      if (v.exact && wider && !typeEquals(wider, v.given)) this.error(v.at, `'${v.name}' is ${article(v.given)}${typeToString(v.given)}, the field it is taken from, but its uses want ${article(wider)}${typeToString(wider)}: a name in a nested pattern is not widened, write its type`)
    }
    if (this.errorsReported !== reported) return
    for (const v of new Set([...moving, ...(this.errors.length > 0 ? [] : none)])) this.error(v.at, `'${v.name}' has no one type: write its type`)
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

  // Whether nothing takes an expression's value, through the parentheses
  // around it: (if c { f() }) as a statement is one too.
  private markStatement(expr: AST.Expr, statement: boolean): void {
    for (let e: AST.Expr | null = expr; e; e = groupedExpr(e)) {
      if (statement) this.statementExprs.add(e)
      else this.statementExprs.delete(e)
    }
  }

  checkPatternAssign(stmt: AST.PatternAssign): void {
    // (a, b) = (1, x) checks a tuple literal, or the branches of an if,
    // against the types of a and b, as `let (a, b): (A, B) = ...` does: each
    // constant takes its variable's type, and each value widens to it. Any
    // other value is already on the stack, as it is.
    const target = this.setTarget(stmt.pattern, stmt.value)
    const value = ungrouped(stmt.value)
    const literal = value.kind === 'TupleExpr' || (value.kind === 'IfExpr' && mayComplete(value))
    if (target && literal) {
      // A value refused against the variables' types has said what was
      // wrong: its fields are not checked against them again.
      const before = this.errorsReported
      // (a variable given in it is copied: what it flows into says where it goes)
      if (this.flow && stmt.pattern.kind === 'TuplePattern') {
        for (const { given } of this.patternParts(stmt.pattern, stmt.value, null)) {
          if (given && this.flowVarOf(given)) this.noBounds.add(ungrouped(given))
        }
      }
      const checked = this.checkExpr(stmt.value, target)
      this.validatePatternBindingsExist(stmt.pattern, this.errorsReported > before ? RECOVERY : checked)
      this.flowThroughPattern(stmt.pattern, stmt.value, null)
      return
    }
    // A constant left in the value takes its default type, which is then
    // the type of the field it gives a variable.
    const valueType = this.inferExpr(stmt.value)
    const type = this.concretize(valueType)
    this.typeDefault(stmt.value, type, valueType)
    this.validatePatternBindingsExist(stmt.pattern, type)
    this.flowThroughPattern(stmt.pattern, stmt.value, type)
  }

  // What a pattern assignment gives the inferred variables among its names
  // flows into them: each element of a tuple literal (a constant as a
  // constant), or each field of the value's type (checkFuncBody)
  private flowThroughPattern(pattern: AST.Pattern, value: AST.Expr, type: ResolvedType | null): void {
    if (!this.flow || this.looking > 0 || pattern.kind !== 'TuplePattern') return
    for (const { v, given, field } of this.patternParts(pattern, value, type)) {
      if (given) {
        const leaves = this.leavesOf(given)
        const constant = leaves.vars.length === 0 && leaves.typed.length === 0 ? this.evalComptimeExpr(given) : null
        const own = constant?.kind === 'int' ? comptimeInt(constant.value) : constant?.kind === 'float' ? comptimeFloat(constant.value) : this.exprTypes.get(given)
        if (own) this.flowInto(v, given, own)
      } else if (field && (plainNumber(field) || isInteger(unwrap(field)))) {
        v.lows.push({ type: stripMax(field), at: value.span.start })
      }
    }
  }

  // The inferred variables an assignment's tuple pattern names, at any
  // depth, each with what it is given: the element of a tuple literal that
  // stands where it does or has its field's name (in each branch of an if
  // that gives the literal), or else the type of the value's field, by
  // position or by name (`type`: the value's, where it is no literal).
  private patternParts(pattern: AST.TuplePattern, value: AST.Expr, type: ResolvedType | null): { v: FlowVar; given: AST.Expr | null; field: ResolvedType | null }[] {
    const parts: { v: FlowVar; given: AST.Expr | null; field: ResolvedType | null }[] = []
    const literal = ungrouped(value)
    if (!type && literal.kind === 'IfExpr') {
      for (const end of branchTails(literal)) parts.push(...this.patternParts(pattern, end, null))
      return parts
    }
    const tuple = !type && literal.kind === 'TupleExpr' ? literal : null
    const whole = tuple ? null : unwrap(type ?? this.exprTypes.get(value) ?? VOID)
    const fields = whole?.kind === 'tuple' ? whole.fields : null
    for (const [i, element] of pattern.elements.entries()) {
      const index = element.kind === 'positional' ? i
        : tuple ? tuple.elements.findIndex((a) => a.name === element.field)
        : (fields?.findIndex((f) => f.name === element.field) ?? -1)
      const arg = tuple?.elements[index]
      const given = arg ? argValue(arg) : null
      const field = fields?.[index]?.type ?? null
      if (!given && !field) continue
      if (element.kind === 'positional' && element.pattern.kind === 'TuplePattern') {
        parts.push(...this.patternParts(element.pattern, given ?? value, given ? null : field))
        continue
      }
      const name = element.kind === 'named' ? element.binding ?? element.field : element.pattern.kind === 'IdentPattern' ? element.pattern.name : null
      const v = name ? this.flowVarOf({ kind: 'IdentPattern', name, span: pattern.span }) : null
      if (v) parts.push({ v, given, field: given ? null : field })
    }
    return parts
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
  // an if, its branches each give only that part, in their own scopes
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
          this.error(pattern.span.start, `cannot assign to '${pattern.name}': not defined (use 'let' to create a new binding)`)
        } else if (!isVariable(sym)) {
          this.error(pattern.span.start, `cannot assign to '${declaredName(pattern.name)}': ${notAVariable(sym)}`)
        } else if (sym.kind === 'global' && sym.fromHost) {
          this.error(pattern.span.start, `cannot assign to '${pattern.name}': ${READ_ONLY_IMPORT}`)
        } else if (isLoopVariable(sym)) {
          this.error(pattern.span.start, `cannot assign to '${pattern.name}': ${READ_ONLY_LOOP}`)
        }
        // The variable set is used here, as an assignment's target is
        this.recordReference(pattern.name, pattern.span.start)
        break
      }
      case 'TuplePattern': {
        const unwrappedType = unwrap(type)
        // A refused value: only the names the pattern sets are looked at.
        if (type === RECOVERY || unwrappedType.kind !== 'tuple') {
          if (type !== RECOVERY) this.error(pattern.span.start, `cannot take apart a value of a type that is no tuple or struct: ${typeToString(type)}`)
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
          const [to, from] = [unwrap(sym.type), unwrap(fieldType)]
          const aggregate = (t: ResolvedType) => t.kind === 'tuple' || (t.kind === 'array' && isValueArray(t))
          // (a struct, tuple or array value is not widened: its fields match)
          const widened = aggregate(to) && aggregate(from) && !typeEquals(to, from)
          if (widened || !typeAssignable(sym.type, fieldType) || !sameRepresentation(fieldType, sym.type)) {
            this.error(pattern.span.start, `cannot assign to '${varName}' (${typeToString(sym.type)}) from a field of type ${typeToString(fieldType)}`)
          }
        }
        this.checkPatternParts(pattern, unwrappedType, type)
        for (const element of pattern.elements) {
          if (element.kind === 'named') {
            const varName = element.binding ?? element.field
            const sym = this.lookup(varName)
            if (!sym) {
              this.error(pattern.span.start, `cannot assign to '${varName}': not defined`)
            } else if (!isVariable(sym)) {
              this.error(pattern.span.start, `cannot assign to '${declaredName(varName)}': ${notAVariable(sym)}`)
            } else if (sym.kind === 'global' && sym.fromHost) {
              this.error(pattern.span.start, `cannot assign to '${varName}': ${READ_ONLY_IMPORT}`)
            } else if (isLoopVariable(sym)) {
              this.error(pattern.span.start, `cannot assign to '${varName}': ${READ_ONLY_LOOP}`)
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

  // Declares a variable that a `for` or an `if let` binds, in
  // `scope`, the scope its body is checked in. It never has the name of a
  // variable the body would see without it: a parameter, a named result, a
  // variable declared before it in a block around it (a `let` is seen to
  // the end of its block), the variable of a `for` or `if let` around it, or
  // a global, whose name a `let` cannot have either. Nor does it have the
  // name of a `def` or a `data` block, which stand for a value wherever
  // they are written (a def's is put in by the parser, and a deferred
  // expression run inside the body would read the binding). A function of
  // the module has no value, and its name is hidden in the body.
  // `node` is the binding's: checked again, it is the same declaration (see
  // declared). An error is reported at `at`, the definition recorded at `defAt`.
  private bindName(
    scope: Scope, name: string, type: ResolvedType | null, at: number, kind: BindingKind,
    node: AST.ForBinding | AST.IfExpr | AST.ElifBranch, defAt = at,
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
      const what = kind === 'loop' ? 'a loop variable' : 'an if let binding'
      this.error(at, `'${name}' is already declared: ${what} cannot reuse the name of ${taken}${this.declaredFirst(name, existing)}`)
    }
    if (!type) {
      // Nothing is bound (a refused pattern's name): refused, it is still no first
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
    this.bound.set(defAt, { type, scope: this.currentScope })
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
        this.bound.set(pattern.span.start, { type, scope: this.currentScope })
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
    this.bound.set(at, { type, scope: this.currentScope })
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
        return changed ? { ...type, fields } : type
      }
      case 'pointer': {
        const ct = this.concretize(type.pointee)
        return ct !== type.pointee ? { ...type, pointee: ct } : type
      }
      default:
        return type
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
      if (fields.some((f, i) => holdsSlice(f.type) && !holdsSlice(this.concretize(first.fields[i].type)))) return tuple(fields, first.extern)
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
          const held = unwrap(pointee)
          if (held.kind === 'array' && held.sizes !== null) this.refuseNoSize(type, held.element)
          // A terminated array is read-only, and ends at an element that is
          // zero: an integer, or a pointer (5.16)
          // (only the array itself: *mut *[!]u8 is a slot that holds one)
          const terminated = held.kind === 'array' && framedArray(held)
          if (terminated && type.mutable) {
            this.error(type.span.start, `${typeText(type)} is no type: a terminated array is read-only, *[!]${typeToString(held.kind === 'array' ? held.element : held)} (write a buffer, then end it with a zero)`)
            return pointer(pointee, false, type.optional)
          }
          if (terminated) this.terminatedElement(held.element, type.span.start, typeText(type))
          // A pointee declared further down is looked at once it is
          else if (unresolved(pointee) || held.kind === 'forward_ref') this.noSizeChecks?.push({ type, element: pointee, pointee: true })
          return pointer(pointee, type.mutable, type.optional)
        } finally {
          this.pointee = outer
        }
      }

      case 'IndexedType': {
        // An array held as its pointer, terminated ([!]T), is written right
        // after its *: no other type is it (#84, #202)
        const framed = type.specifiers.length > 0
        if (framed && this.pointee !== type) {
          this.error(type.span.start, `${typeText(type)} is a terminated array, held as its pointer: write *${typeText(type)}`)
          // What was meant, so that its uses say nothing more
          return this.resolveTypeParts({ kind: 'PointerType', pointee: type, span: type.span })
        }
        const element = this.resolveType(type.element)
        if (type.manyPointer || (type.size === null && type.specifiers.length === 0)) this.refuseNoSize(type, element)

        // Many-pointer [*]T or [*]mut T
        if (type.manyPointer) {
          const result = manyPointer(element, type.mutable)
          if (type.optional) result.optional = true
          return result
        }

        // Slice []T or []mut T
        if (type.size === null && type.specifiers.length === 0) {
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
        } else if (type.size !== null) {
          const problem = lengthProblem(BigInt(type.size))
          if (problem) {
            this.error(type.span.start, problem)
            return RECOVERY
          }
          sizes.push(type.size)
        }

        // Add framing specifiers (! for terminated)
        for (const _ of type.specifiers) sizes.push('!')

        // If only specifiers and no size, that's valid: [!]T
        const result = array(element, sizes.length > 0 ? sizes : null)
        // An array has at most 4294967295 bytes, wherever it is: its size is
        // a u32 (sizeof), and so is the byte offset of every element a proven
        // index reaches. An array of arrays is nested, its rows in place.
        const bytes = arrayBytes(result)
        if (bytes !== null && bytes > MAX_ARRAY_BYTES) {
          this.error(type.span.start, arrayTooLarge(result, bytes))
          return RECOVERY
        }
        // One of a type declared further down is measured once it is
        if (bytes === null && this.arrayChecks && result.sizes?.every((n) => typeof n === 'number')) {
          this.arrayChecks.push({ type: result, at: type.span.start })
        }
        return result
      }

      case 'CompositeType': {
        // (u32) is u32: parentheses around one type only group it.
        const inner = ungroupedType(type)
        if (inner !== type) return this.resolveType(inner)
        const fields = type.fields.map((f) => this.declaredField(f, this.resolveType(f.type)))
        const made = tuple(fields, type.extern)
        if (type.extern) for (const [i, f] of fields.entries()) this.externField(f.type, f.name ?? String(i), type.fields[i].span.start)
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

      case 'TypeRef': {
        // Record reference to type: the module's, whatever is in scope, but
        // for a generic type a test imports, where the test is
        // A type parameter of a generic's body checked once (probe)
        const param = this.lookup(type.name)
        if (param?.kind === 'type' && unwrap(param.type).kind === 'param') return param.type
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

      case 'OptionalType': {
        // ?P for a name of a pointer or a slice is that pointer or slice made
        // optional, as ?*T and ?[]T are where they are written, and so is ?T
        // for a type parameter given one.
        const inner = this.resolveType(type.type)
        if (inner === RECOVERY) return RECOVERY
        const u = unwrap(inner)
        if (u.kind === 'pointer' || u.kind === 'slice') return optionalOf(inner)
        const shown = u.kind === 'forward_ref' ? typeText(type.type) : typeToString(inner)
        this.error(type.span.start, `cannot make ${shown} optional: only a pointer or a slice has a none`)
        return RECOVERY
      }
    }
  }

  // A sequence in memory (a slice, a many-pointer, an array behind a
  // pointer) holds no elements of no size (reference 9.0): every element has
  // an address of its own.
  private refuseNoSize(type: AST.Type, element: ResolvedType): void {
    // A type declared further down is checked once the types all are
    if ((unresolved(element) || byteSize(element) === null) && this.noSizeChecks) {
      this.noSizeChecks.push({ type, element })
      return
    }
    if (unresolved(element) || byteSize(element) !== 0) return
    this.error(type.span.start, `${typeText(type)} is a sequence in memory of ${typeToString(element)}, which has no size: its elements would have no addresses of their own`)
  }

  // The number a length or a bound is written as: any compile-time constant,
  // computed exactly, as no type (a u32's `/` and `>>` would take wrapped
  // operands). Null, with the error reported, for anything else.
  private typeNumber(expr: AST.Expr, what: 'array length' | 'range bound' | 'data address'): bigint | null {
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
    const over = (written: AST.Type, fields: ResolvedField[], limit: number, message: (n: number) => string) => {
      const counts = fields.map((f) => (f.type === RECOVERY ? 0 : typeRegisters(f.type, memo)))
      const total = counts.reduce((a, b) => Math.min(a + b, Number.MAX_SAFE_INTEGER), 0)
      if (total <= limit) return
      const at = written.kind === 'CompositeType' && written.fields.length === fields.length ? written.fields : null
      let index = 0
      for (let sum = counts[0]; sum <= limit; sum += counts[index]) index++
      this.error(at ? at[index].span.start : written.span.start, message(total))
    }
    over(input, params, MAX_PARAM_REGISTERS, (n) =>
      `the parameters are ${n} registers, more than the ${MAX_PARAM_REGISTERS} a wasm function takes — pass a large value by pointer`)
    over(output, returns, MAX_RESULT_REGISTERS, (n) =>
      `the results are ${n} registers, more than the ${MAX_RESULT_REGISTERS} a wasm function gives back — give a large value back through a pointer`)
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
  // if let binds (checkSize).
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
      return { at, n, shown: n > 1 && type ? `${name}: ${typeToString(type)} is ${n}` : null }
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
  // let, an if or a ?? gives is a wasm block's results, at most 1000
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
    // `holdsEnum`: whether the value holds an enum, which is held whole in
    // registers wherever it is used, also where it is copied in memory
    type Use = { at: number; n: number; shown: () => string | null; holdsEnum?: boolean }
    const uses: Use[] = []
    // A signature over its own limits has its error (checkSignatureSize).
    const signature = { param: 0, return: 0 }
    for (const [at, { name, type, of }] of this.variables ?? []) {
      const n = registers(type)
      uses.push({ at, n, shown: () => (n > 1 ? `${name}: ${typeToString(type)} is ${n}` : null), holdsEnum: enumIn(type) !== null })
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
      uses.push({ at: site, n: own, shown, holdsEnum: type !== undefined && enumIn(type) !== null })
    }
    // A block's value, which a wasm block gives back
    const blockValue = (expr: AST.Expr, what: string) => {
      const type = this.exprTypes.get(expr)
      const n = registers(type)
      if (type && n > MAX_RESULT_REGISTERS && clean) {
        this.error(expr.span.start, `${what} that gives ${typeToString(type)} gives ${n} registers, more than the ${MAX_RESULT_REGISTERS} a wasm block gives back — let it give a pointer to the value instead`)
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
          case 'PatternAssign':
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
    for (const use of uses) {
      total = Math.min(total + use.n, Number.MAX_SAFE_INTEGER)
      if (total <= MAX_FUNCTION_REGISTERS) continue
      const shown = use.shown()
      const here = shown ? ` (here ${shown})` : ''
      const fix = use.holdsEnum ? ENUM_HELD_WHOLE
        : 'keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)'
      this.error(use.at, `${owner} needs more than ${MAX_FUNCTION_REGISTERS} registers, the most a wasm function has${here} — ${fix}`)
      return
    }
  }

  // === Expression Type Inference ===

  // Infer the type of an expression (bottom-up)
  inferExpr(expr: AST.Expr): ResolvedType {
    this.reached(expr)
    // `if let` and `??` check the index they are given, or the place it
    // is part of: not an index inside a call, an operator or a literal
    const resolvable = this.insideIfLetCondition
    // ((x) is a tuple of one element)
    const parenthesized = expr.kind === 'TupleExpr' && expr.elements.length === 1 && !expr.elements[0].name
    if (resolvable && !CHECKED_THROUGH.has(expr.kind) && !parenthesized) this.insideIfLetCondition = false
    let type: ResolvedType
    try {
      type = this.withLooks(() => this.inferExprInner(expr))
    } finally {
      this.insideIfLetCondition = resolvable
    }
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
    // A packed array is a pointer, not a place.
    if ((u.kind === 'pointer' && unwrap(u.pointee).kind === 'array' && (pointeeArray(u)?.sizes?.length ?? 0) > 1)) return null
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
      const held = u.kind === 'tuple' || u.kind === 'primitive' || u.kind === 'pointer' || u.kind === 'slice' || u.kind === 'param'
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
    this.reached(expr)
    // An inferred variable given at a typed site (checkFuncBody)
    if (this.flow && this.flowOut(expr, expected)) return expected
    // An element of an array literal given at a typed site goes to its
    // element type: an upper bound, though the literal is converted whole
    const list = ungrouped(expr)
    const shape = unwrap(expected)
    if (this.flow && (list.kind === 'ArrayExpr' || list.kind === 'RepeatExpr') && shape.kind === 'array' && shape.sizes?.length === 1) {
      for (const element of list.kind === 'ArrayExpr' ? list.elements : [list.value]) {
        for (const end of branchTails(element)) {
          const v = this.flowVarOf(end)
          if (v && plainNumber(shape.element)) v.ups.push({ type: stripMax(shape.element), at: end.span.start })
        }
      }
    }
    return this.withLooks(() => this.checkExprInner(expr, expected, errorContext))
  }

  // What a register's walk looked at, for the outermost expression being
  // checked: each value by itself (registersOf), and each if inferred as
  // written (ifLook). A value is looked at before it is checked, and its
  // parts in turn: kept, each is looked at once, not once more per value
  // around it (`((a == b) == c) == d`, `g(a + g(a + ...))`). An
  // expression's parts are where they are, so what they are by themselves
  // is the same throughout.
  private looks?: { values: Map<AST.Expr, ResolvedType>; ifs: Map<AST.Expr, ResolvedType> }

  // What each part of an if's branch values is by itself where it stands,
  // in its scope and under its conditions, as the if's last look found it
  // (ifLook): what flows from it, whatever it is then checked at
  private placed = new WeakMap<object, ResolvedType>()

  private withLooks<T>(f: () => T): T {
    if (this.looks) return f()
    this.looks = { values: new Map(), ifs: new Map() }
    try {
      return f()
    } finally {
      this.looks = undefined
    }
  }

  // A value by itself, looked at once (see looks)
  private valueOf(expr: AST.Expr): ResolvedType {
    const kept = this.looks?.values.get(expr)
    if (kept) return kept
    const type = this.peek(expr)
    this.looks?.values.set(expr, type)
    return type
  }

  // An if inferred as written, where it stands, with its errors taken back:
  // what its branches join at, and, recorded, what each branch value is
  // there, in its scope and under its conditions (see looks)
  private ifLook(expr: AST.IfExpr): ResolvedType {
    const kept = this.looks?.ifs.get(expr)
    if (kept) return kept
    // (what each part of a branch value is there is kept before the look
    // is taken back)
    const type = this.attempt(expr, () => {
      const joined = this.checkIfChain(expr)
      holdsNode(ifValues(expr), (node) => {
        const t = this.exprTypes.get(node as AST.Expr)
        if (t) this.placed.set(node as object, t)
        return false
      })
      return joined
    })
    this.looks?.ifs.set(expr, type)
    return type
  }

  private checkExprInner(expr: AST.Expr, expected: ResolvedType, errorContext?: string): ResolvedType {
    this.annotatedArgs(expr)
    // &none: none has no address (inferUnary says so)
    if (expr.kind === 'UnaryExpr' && expr.op === '&' && isNoneLiteral(expr.operand)) {
      const type = this.inferUnary(expr)
      this.exprTypes.set(expr, type)
      return type
    }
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
    // An array or a string given for a slice is laid out as it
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
      this.refuseOtherLayout(expr.operand, cell, expected, prefix)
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
      this.refuseOtherLayout(expr, cell, expected, errorContext ? `${errorContext}: ` : '')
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
    // with the binding of an if let or elif let in scope in its own. A
    // chain of variant patterns may take every variant, and have a value
    // without an else (checkIfChain).
    if (expr.kind === 'IfExpr' && mayComplete(expr)) {
      const type = this.checkIfChain(expr, expected)
      this.exprTypes.set(expr, type)
      // A chain that runs none of its branches for some value has none
      if (!expr.else_ && type.kind === 'void' && expected.kind !== 'void' && !(expected.kind === 'tuple' && expected.fields.length === 0)) {
        this.error(expr.span.start, `${errorContext ? `${errorContext}: ` : ''}cannot assign () to ${typeToString(expected)}`)
      }
      return type
    }

    // `none` is the none of the optional it is given for (reference 2.5)
    if (expr.kind === 'LiteralExpr' && expr.value.kind === 'none') return this.meetNone(expr, expected, errorContext ? `${errorContext}: ` : '')


    // a ?? b: the fallback meets what the whole is given for (see inferCoalesce).
    if (expr.kind === 'CoalesceExpr') this.coalesceTargets.set(expr, expected)
    // (an operator's register is of the type of its use, where that holds
    // what flows in: its width is decided before anything is checked at it)
    const regs = this.registerParts(expr) && plainNumber(expected) ? this.registersOf(expr) : null
    // (where no operand has a type, an if or a builtin among them is of the
    // type it is used as, as a constant is: `(if p { 7 } else { 1 << n }) +
    // 1`, `abs(1 << n)`; a constant shifted alone is one already)
    const typeless = regs && !regs.typed && isInteger(unwrap(expected)) && [...regs.registers].some((r) => r.kind === 'IfExpr' || r.kind === 'CallExpr')
    if (regs?.registers.has(expr) && (typeless || (regs.typed && numberWidens(regs.typed, expected) && isFloaty(regs.typed) === isFloaty(expected)))) return this.checkRegister(expr, expected, regs)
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
    const isFramedArray = shape.kind === 'array' && shape.sizes?.some(s => s === '!')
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
    // An array written out takes the type it is given for; one read out of
    // memory (e.*, p.items) keeps its own, which is how it is read.
    let written = expr
    while (written.kind === 'GroupExpr' || written.kind === 'AnnotationExpr') written = written.expr
    const arrayLiteral = written.kind === 'ArrayExpr' || written.kind === 'RepeatExpr' || written.kind === 'LiteralExpr'
    const isComptimeLiteral = inferred.kind === 'comptime_int' || inferred.kind === 'comptime_float' ||
      (inferred.kind === 'array' && (hasInferredMarker(inferred.sizes) || (isFixedSizes(inferred.sizes) && arrayLiteral)))
    const expectedHasInferredSize = shape.kind === 'array' && hasInferredMarker(shape.sizes)
    const compatible = typeAssignable(expected, inferred)
    const otherWords = shape.kind === 'slice' && unwrap(inferred).kind === 'pointer'
    // A name is shown only for the type it names: a value of another type,
    // a struct read out of memory with another layout (q.* of a *(x: i8) for
    // a (x: i32), an extern struct for a packed one), keeps its own, which is
    // how it is read, and is converted where it is assigned.
    const named = expected.kind === 'named' && !otherWords &&
      (typeEquals(expected, inferred) || (isComptimeLiteral && compatible) || !['tuple', 'array'].includes(unwrap(inferred).kind))
    const recordType = named ? expected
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
      // (a struct of one byte is no byte: the packer spreads strings only
      // among numbers)
      const e1 = element && unwrap(element)
      if (!e1 || (e1.kind === 'primitive' && byteSize(e1) === 1)) return
      // (one error for a string: what refuseStringBools said of it stands)
      const at = expr.span.start
      if (this.errors.some((x) => x.offset === at && x.message.includes('cannot use a string literal as '))) return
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
    // Behind a pointer a string among numbers is their bytes, as in an
    // array literal: in a repeat too (["ab"; 2] for a *[!]u16 is refused).
    // A row in place counts its own elements.
    const innerCounted = t.kind === 'slice' ? countedElement(inner)
      : t.kind === 'pointer' ? (pointee ? countedElement(inner) : null)
      : t.kind === 'array' ? countedElement(inner) ?? counted
      : counted
    // Only where the literal is laid out as elements is `inner` their type.
    // Among numbers an array is spread into them: what it holds meets the
    // element type as an element does ([[1, x], 3] for a []i64 widens x).
    const elements = inner !== type || t.kind === 'primitive'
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
    // Elements that are addresses (a pointer, a slice, a row laid out apart)
    // are not bytes a string can give
    const apart = array ? unwrap(array.element).kind : null
    if (array && string !== null && (apart === 'pointer' || apart === 'slice' || (apart === 'array' && !fixed))) {
      const elements = typeToString(array.element)
      this.error(e.span.start, `${prefix}cannot assign a string literal to ${typeToString(type)} — a string is bytes ([]u8); write the ${elements} elements as an array literal`)
      return
    }
    // A string for elements of no fixed number (*[!]u16, [*]u16) is that
    // string's bytes as elements, so they make whole elements: "abc" is no
    // u16s.
    const width = array && !fixed ? byteSize(array.element) : null
    if (string !== null && width && width > 1 && string % width !== 0) {
      this.error(e.span.start, `${prefix}cannot assign a string of ${string} byte${string === 1 ? '' : 's'} to ${typeToString(type)}: it is no whole number of ${typeToString(array!.element)} elements`)
      return
    }
    if (array && fixed && string !== null) {
      // Behind a pointer a string is the bytes of the elements, all of them,
      // rows and all.
      if (byteSize(array) !== null && byteSize(array) !== string) {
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
      // A repeat of a string lays out its bytes each time: ["ab"; 2] is four
      const times = typeof count === 'number' ? count : count?.kind === 'int' ? Number(count.value) : null
      const n = times !== null && e.kind === 'RepeatExpr' ? times * length(e.value) : times
      if (n !== null && n !== fixed[0]) {
        this.error(e.span.start, `${prefix}cannot assign ${n} element${n === 1 ? '' : 's'} to ${typeToString(type)}`)
        return
      }
    }
    // The rows: fixed or framed arrays, laid out in place or apart, or the
    // literals an array of pointers or slices points at.
    const r = row && unwrap(row)
    if (e.kind !== 'ArrayExpr' && e.kind !== 'RepeatExpr') return
    const rows = r?.kind === 'array' ? r.sizes?.every((s) => typeof s === 'number') || (r.sizes?.length === 1 && r.sizes[0] === '!')
      : (r?.kind === 'pointer' && unwrap(r.pointee).kind === 'array') || r?.kind === 'slice'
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
    this.annotatedArgs(expr)
    // `mut [1, 2, 3]` with nothing to type it is a writable cell of its own,
    // a *mut [3]i32, as it is where that pointer is wanted (reference 1.5).
    if (!typedByContext && this.layingOut === 0 && (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') && writtenMut(expr)) {
      const said = this.errorsReported
      const held = this.layOut(() => this.inferExprOf(expr, false))
      const cell = this.errorsReported === said ? this.concretize(held) : null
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

      case 'IfExpr':
        return this.inferIf(expr)

      case 'CastExpr': {
        // Explicit cast - always returns the target type (may generate conversion code)
        const named = ungrouped(expr.expr)
        if (named.kind === 'IdentExpr') this.worded.add(named)
        // none as ?*T: the cast gives the none its type
        if (isNoneLiteral(expr.expr)) {
          const to = this.resolveType(expr.type)
          return this.meetNone(named, to, '') === RECOVERY ? RECOVERY : to
        }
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
        const annotationType = this.resolveType(expr.type)
        // (x:u128 widens the value where it stands, not the variable: no
        // typed site for it; a value computed, `(v + 1):u64`, is given its
        // type as a typed let's is, a use of what it is computed from)
        if (ungrouped(expr.expr).kind === 'IdentExpr') this.noBounds.add(ungrouped(expr.expr))
        this.checkExpr(expr.expr, annotationType)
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

      case 'none':
        // Its type comes from where it is used (checkExpr, coerce); one that
        // meets none is refused where the function ends (settleNones).
        if (!this.noneMet.has(expr)) this.unmetNones.push(expr)
        return RECOVERY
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
          this.error(expr.span.start, `'${expr.name}' is a nested function: it can only be called`)
          return RECOVERY
        }
        if (sym.alias) {
          // It stands for a function chosen at compile time; there is no
          // value of it to hold or to pass at run time.
          this.error(expr.span.start, `'${expr.name}' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter`)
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
      if (sym?.kind === 'func' && sym.alias) {
        // A comptime function parameter, in an instance, is the function it
        // was given: the call compiles as a direct call of that one.
        named = sym
        this.calls.set(expr, { ...expr, callee: { ...expr.callee, name: sym.alias } })
        this.recordReference(name, expr.callee.span.start)
      } else if (sym?.kind === 'func' && sym.nested) {
        // A nested function: a direct call of its wasm function, which
        // takes the variables it captures after the arguments (N23)
        named = sym
        this.recordReference(name, expr.callee.span.start)
        this.nestedCalls.set(expr, { callee: sym.nested.path, captures: sym.nested.captures, writes: sym.nested.writes, returns: sym.type.returns.map((r) => r.type) })
      } else if (sym?.kind === 'func' && sym === this.moduleScope.symbols.get(name) && this.currentInstance && expr.args.filter((a) => a.value).length === sym.type.params.length) {
        // What the body of an instance calls is what it requires of its
        // type arguments: see below, where the arguments are checked.
        named = sym
        required = name
        this.recordReference(name, expr.callee.span.start)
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
      return fail(`${typeToString(type)} is not a struct or tuple type: it has no constructor; to convert a number write x as ${typeToString(type)}`)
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
      // (a generic's body checked once says it once in that body)
      const since = this.currentInstance.probe ? this.bodyCheckFrom : 0
      if (this.errors.slice(since).some((e) => e.message === said)) {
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
  // A receiver's type is fixed where the call stands (§5.2): what the
  // bounds before it give. So for every method call, a builtin's too.
  private fixReceiver(receiver: AST.Expr): void {
    const flow = this.flow
    const v = flow && this.receiverTypes && this.looking === 0 ? this.flowVarOf(receiver) : null
    if (!flow || !v || !this.receiverTypes || this.receiverTypes.has(v.at)) return
    const sofar = solveFlow(flow, (types) => this.concretize(this.unifyTypes(types)), this.receiverTypes)
    this.receiverTypes.set(v.at, sofar.types.get(v.at) ?? v.given)
  }

  private inferMethodCall(expr: AST.CallExpr, receiver: AST.Expr, name: string): ResolvedType | null {
    this.fixReceiver(receiver)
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
      // its name. A variable with a builtin's name hides nothing (10):
      // max.max(4) is max(max, 4), the builtin.
      const value = sym?.kind === 'local' || sym?.kind === 'param' || sym?.kind === 'return' || sym?.kind === 'global' || sym?.kind === 'def'
      const callable = sym?.kind === 'generic' || sym?.kind === 'func' || ((!sym || value) && BUILTIN_NAMES.has(name))
      // With nothing that could take it, what is wrong with the receiver is
      // all there is to say. A generic finds that out for itself.
      const single = sym?.kind === 'func' ? sym : null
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
      const first = sym.type.params[0]?.type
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
      matchType(first.type.pointee, receiver, typeParams, bound, expand)
    }
    if (mentionsUnbound(first.type, typeParams, bound, expand)) return null
    const wanted = quietly(sym.owner, () => sym.owner.resolveBound(first.type, bound))
    return wanted && pointsTo(wanted) ? typeToString(wanted) : null
  }

  // Handle builtin functions: sqrt, min, ...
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
    // (one whose value is of its operands' type is an operator, a register
    // of them)
    const register = OPERAND_BUILTINS.has(name) ? this.asRegister(expr) : null
    if (register) return register

    switch (name) {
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

      // nullable(p) was removed with !*T (reference 2.5)
      case 'nullable':
        this.error(expr.span.start, 'nullable(p) was removed: a ?*T is one word, 0 for none, and a *T passes for one as it is')
        return RECOVERY

      // cstr_len(z): the number of elements of a *[!]T before its zero,
      // found by a scan; cstr(z): the slice of them (5.16)
      case 'cstr_len':
      case 'cstr': {
        if (args.length !== 1) {
          this.error(expr.span.start, `${name} expects 1 argument, got ${args.length}`)
          return RECOVERY
        }
        const type = this.inferExpr(args[0].value)
        if (type === RECOVERY) return RECOVERY
        const framed = unwrap(type).kind === 'pointer' && !isOptional(type) ? framedArray(type) : null
        if (!framed) {
          this.error(args[0].value.span.start, `${name} takes a terminated array (*[!]T), got ${typeToString(type)}`)
          return RECOVERY
        }
        this.types.set(typeKey(expr.span.start, 'BuiltinCall'), type)
        return name === 'cstr' ? slice(framed.element) : primitive('u32')
      }

      // view(T, p): what p reaches, read as T's, as p.u32 is for a number
      // (type-system.md §5.12, §5.16): for a struct, a tuple or an array
      // whose every bit pattern is a value.
      case 'view': {
        if (args.length !== 2) {
          this.error(expr.span.start, `view expects 2 arguments, a type and a pointer or slice, got ${args.length}`)
          return RECOVERY
        }
        const written = this.typeApplied(args[0].value)
        if (!written) {
          this.error(args[0].value.span.start, 'view expects a type first, view(T, bytes)')
          this.inferExpr(args[1].value)
          return RECOVERY
        }
        const as = this.resolveType(written)
        const source = this.reachInPlace(args[1].value, this.inferExpr(args[1].value))
        if (as === RECOVERY || source === RECOVERY) return RECOVERY
        const shown = typeToString(as)
        if (!viewable(as) || !byteSize(as)) {
          this.error(args[0].value.span.start, `cannot view memory as ${shown}: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern`)
          return RECOVERY
        }
        const viewed = viewOf(source, as)
        if (!viewed) {
          const u = unwrap(source)
          const fix = framedArray(source) ? ': a terminated array has no length to view; make it a slice first, cstr(z)' : isOptional(source) ? ": it may be none — resolve it with 'if let' or '??' first" : u.kind === 'pointer' || u.kind === 'slice' ? '' : ': view reads memory through a pointer or a slice'
          this.error(args[1].value.span.start, `cannot view ${typeToString(source)} as ${shown}${fix}`)
          return RECOVERY
        }
        this.types.set(typeKey(expr.span.start, 'BuiltinCall'), viewed)
        return viewed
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
    checked?: ResolvedType[],
  ): ResolvedType {
    // A type parameter is accepted where its classes are what is wanted (8.3)
    const cls: TypeClass = kind === 'float' ? 'float' : kind === 'integer' ? 'int' : 'num'
    const plainAccepts = kind === 'float' ? isFloat : kind === 'integer' ? isInteger : isNumeric
    const accepts = (t: ResolvedType) => (unwrap(t).kind === 'param' ? inClass(t, cls) : plainAccepts(t))
    const wanted = kind === 'float' ? 'a float type' : kind === 'integer' ? 'an integer type' : 'a numeric type'
    // What checking goes on with after an operand of the wrong kind: a refused
    // value, which what the call is used for says nothing more of
    const fallback = RECOVERY
    const types = checked ?? args.map((arg) => this.inferExpr(arg.value))
    // (an inferred variable among them meets the others, as an operand of
    // an operator does: `max(best, x)`; checked as a register, they met)
    if (!checked) this.operandsMeet(args.map((arg) => arg.value), types)
    // Inference types an `if` from all of its branches, and leaves it
    // without a type when one of them has no value. Checking it against the
    // type of the other operands is what says which branch that is.
    const branching = args.map((arg) => arg.value.kind === 'IfExpr')
    // An operand that takes its type from the others: a constant, a constant
    // shifted (max(z, 1 << n)), and a branching one that inference left
    // without a type.
    const shifted = args.map((arg) => this.constantShift(arg.value))
    const hasTyped = fixed !== null || types.some((t, i) => !isComptime(t) && !shifted[i] && accepts(t))
    const fromOthers = types.map((t, i) => isComptime(t) || shifted[i] || (hasTyped && branching[i] && t.kind === 'void'))

    // (of constants and constants shifted alone, min and max are one: max(1
    // << a, 1 << b) is typed by its place)
    if ((name === 'min' || name === 'max') && shifted.some(Boolean) && types.every((t, i) => shifted[i] || unwrap(t).kind === 'comptime_int')) return this.shiftedConstant(expr, null, ...types)
    let common = fixed
    for (const [i, type] of types.entries()) {
      if (fromOthers[i]) continue
      if (!accepts(type)) {
        const param = unwrap(type)
        this.error(args[i].value.span.start, param.kind === 'param' ? classNeeded(name, param, cls) : `${name} requires ${wanted}, got ${typeToString(type)}`)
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
      if (fromOthers[i] && !shifted[i]) this.checkExpr(args[i].value, common, name)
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
  // own type, and what is computed of them and constants alone ((1 << n) -
  // 1, (1 << a) << b), with none: each takes the type it is used as.
  private constantShifts = new WeakMap<AST.Expr, ResolvedType | null>()

  // `none` literals inferred with nothing to give them a type, and those a
  // type met (checkExpr, coerce), as an optional or with its error said
  private unmetNones: AST.LiteralExpr[] = []
  private noneMet = new WeakSet<AST.Expr>()

  // The type a `none` meets: an optional's, whose none it is
  private meetNone(expr: AST.Expr, expected: ResolvedType, prefix: string): ResolvedType {
    this.noneMet.add(expr)
    if (expected === RECOVERY || unresolved(expected) || isOptional(expected)) {
      this.exprTypes.set(expr, expected)
      return expected
    }
    this.error(expr.span.start, `${prefix}cannot assign none to ${typeToString(expected)}: only an optional (?*T, ?[]T) has a none`)
    this.exprTypes.set(expr, RECOVERY)
    return RECOVERY
  }

  private settleNones(): void {
    const nones = this.unmetNones
    this.unmetNones = []
    for (const expr of nones) {
      if (this.noneMet.has(expr)) continue
      this.noneMet.add(expr)
      this.error(expr.span.start, `none takes its type from where it is used: give it one, as in let p: ?*u8 = none`)
    }
  }

  // A constant shifted by a count, 1 << n, is a constant of no type of its
  // own (4.2): it takes the type it is used as (retypeShift), or else, at
  // the end, the constant's default (settleShifts). Its constant is given
  // its type once, then.
  // (those no place gave a type yet, outside a look, with their default;
  // what is computed of them is settled first, with what it holds)
  private unsettledShifts = new Map<AST.Expr, ResolvedType>()
  private shiftedConstant(expr: AST.BinaryExpr | AST.IfExpr | AST.CallExpr, constant: ResolvedType | null, ...types: ResolvedType[]): ResolvedType {
    const typed = types.filter((t) => unwrap(t).kind !== 'comptime_int')
    const type = constant ? this.concretize(constant) : typed.reduce((a, b) => ((byteSize(b) ?? 0) > (byteSize(a) ?? 0) ? b : a))
    this.constantShifts.set(expr, constant)
    // (at the end: a root after what it is made of)
    if (this.looking === 0) {
      this.unsettledShifts.delete(expr)
      this.unsettledShifts.set(expr, type)
    }
    return type
  }

  private settleShifts(): void {
    // (what its place converts it to stays: let x: f64 = 1 << n)
    for (const [shift, type] of [...this.unsettledShifts].reverse()) {
      if (!this.unsettledShifts.has(shift)) continue
      const conversion = this.coercions.get(shift)
      this.retypeShift(shift, type)
      if (conversion) this.coercions.set(shift, conversion)
    }
    this.unsettledShifts.clear()
  }

  // Each step of a constant shift at the type it ends up with: a constant
  // count below its width (4.2, #163), and then a constant result that is a
  // value of it.
  private shiftsSettled = new WeakMap<AST.Expr, string>()
  private settleShift(step: AST.BinaryExpr | AST.UnaryExpr, type: ResolvedType): void {
    const key = typeToString(type)
    if (this.shiftsSettled.get(step) === key) return
    this.shiftsSettled.set(step, key)
    const reported = this.errorsReported
    if (step.kind === 'BinaryExpr' && SHIFT_OPS.has(step.op)) this.checkShiftCount(step.span.start, step.right, type)
    if (this.errorsReported === reported) this.constantFits(step, type)
  }

  // A constant shifted by a count, or what is computed of such and of
  // constants alone, also under `~` or `-`, as an if's branches and min's
  // or max's operands: ~(1 << n), (1 << n) - 1, if p { 1 << n } else { 0 }
  private constantShift(expr: AST.Expr): boolean {
    const e = ungrouped(expr)
    return this.constantShifts.has(e) || (e.kind === 'UnaryExpr' && (e.op === '~' || e.op === '-') && this.constantShift(e.operand))
  }

  // Gives such a constant the integer type it is used as: whether it did.
  // Each constant in it is given the type once, here.
  private retypeShift(expr: AST.Expr, type: ResolvedType): boolean {
    const inner = ungrouped(expr)
    const to = unwrap(type)
    // (a value of an int type parameter is one of an integer type)
    const param = to.kind === 'param' && inClass(to, 'int')
    if (!this.constantShift(inner) || (!param && (to.kind !== 'primitive' || !isInteger(to)))) return false
    const plain = stripMax(type)
    const reported = this.errorsReported
    if (this.looking === 0) this.unsettledShifts.delete(inner)
    if (inner.kind === 'UnaryExpr') this.retypeShift(inner.operand, plain)
    else if (inner.kind === 'BinaryExpr') {
      const constant = this.constantShifts.get(inner)
      if (constant) this.coerce(inner.left, constant, plain)
      // (a shift's count keeps its type)
      else for (const side of SHIFT_OPS.has(inner.op) ? [inner.left] : [inner.left, inner.right]) if (!this.retypeShift(side, plain)) this.coerce(side, this.exprTypes.get(ungrouped(side)) as ResolvedType, plain)
    } else if (inner.kind === 'CallExpr') {
      for (const { value } of inner.args) if (value && !this.retypeShift(value, plain)) this.coerce(value, this.exprTypes.get(ungrouped(value)) as ResolvedType, plain)
      this.types.set(typeKey(inner.span.start, 'BuiltinCall'), plain)
    } else if (inner.kind === 'IfExpr') {
      for (const body of [inner.thenBranch, ...inner.elifs.map((b) => b.thenBranch), ...(inner.else_ ? [inner.else_] : [])]) {
        const value = bodyExits(body, this.exhaustive) ? null : bodyValue(body)
        if (value && !this.retypeShift(value, plain)) this.coerce(value, this.exprTypes.get(ungrouped(value)) as ResolvedType, plain)
      }
    }
    for (let e: AST.Expr = expr; ; e = groupedExpr(e) as AST.Expr) {
      this.exprTypes.set(e, plain)
      this.coercions.delete(e)
      if (e === inner) break
    }
    if ((inner.kind === 'BinaryExpr' || inner.kind === 'UnaryExpr') && this.looking === 0 && !param && this.errorsReported === reported) this.settleShift(inner, plain)
    return true
  }

  // What is wrong with an arithmetic or bitwise operator on a pointer, if
  // anything. An optional pointer is told to be resolved first, elsewhere.
  private pointerArithmetic(op: string, left: ResolvedType, right: ResolvedType, leftType: ResolvedType, rightType: ResolvedType): string | null {
    const plain = (t: ResolvedType) => t.kind === 'pointer' && !isOptional(t)
    if (!plain(left) && !plain(right)) return null
    if ((left.kind === 'pointer' && isOptional(left)) || (right.kind === 'pointer' && isOptional(right))) return null
    const said = noOperator(op, leftType, rightType)
    if (plain(left) && plain(right)) {
      return op === '-' ? `${said}: there is no pointer difference: subtract their addresses, (q as u32) - (p as u32)` : `${said}: a pointer moves by a number of elements`
    }
    if (plain(right)) return op === '+' ? `${said}: write the pointer first, p + n` : `${said}: a pointer moves by + and - alone`
    if (op !== '+' && op !== '-') return `${said}: a pointer moves by + and - alone`
    const target = (left as PointerRT).pointee
    const held = unwrap(target)
    if (held.kind !== 'array' || held.sizes !== null) {
      return `${said}: only a many-pointer moves (cast it, as [*]${typeToString(held.kind === 'array' ? held.element : target)})`
    }
    // It moves by elements, so an element has a size
    if (!holdsParam(held.element) && (byteSize(held.element) ?? 0) === 0) return `${said}: a many-pointer to ${typeToString(held.element)}, which has no size, can't be moved`
    return null
  }

  // An operator on a value of a type parameter, in a generic's body checked
  // once (8.3): `+ - * /` need num, `%`, the bitwise operators and the
  // shifts int, `==` and `!=` eq, and the order ord. The other operand is
  // of the same parameter, or a constant that is a value of every type the
  // parameter may be; the result is of the parameter, or a bool.
  // A constant shift count cast to a type parameter, as each type of the
  // class converts it: the smallest such count, and its type's width
  private castCount(expr: AST.Expr, param: ParamRT): { count: bigint; width: number } | null {
    const converted = this.constantAs(expr, param)
    if (!converted) return null
    for (const c of converted) if (c.value < 0n || c.value >= BigInt(c.width)) return { count: c.value, width: c.width }
    return converted[0] ? { count: converted[0].value, width: converted[0].width } : null
  }

  // A constant given a type parameter's type (8 as T, 8:T), as each number
  // type of its class converts it, with that type's width in bits
  private constantAs(expr: AST.Expr, param: ParamRT): { value: bigint; width: number; type: ResolvedType }[] | null {
    const e = ungrouped(expr)
    const operand = e.kind === 'CastExpr' ? e.expr : e.kind === 'AnnotationExpr' ? e.expr : e
    const value = this.evalComptimeExpr(operand)
    if (!value || (value.kind !== 'int' && value.kind !== 'float')) return null
    const all: { value: bigint; width: number; type: ResolvedType }[] = []
    for (const t of classNumbers(param.class) ?? []) {
      const converted = e.kind === 'CastExpr' ? castConstant(value, t) : value
      if (converted?.kind === 'int') all.push({ value: converted.value, width: (byteSize(t) ?? 4) * 8, type: t })
    }
    return all.length > 0 ? all : null
  }

  private shiftTooWide(at: AST.Expr, param: ParamRT, { count, width }: { count: bigint; width: number }): boolean {
    if (count >= 0n && count < BigInt(width)) return false
    this.error(at.span.start, `shift count ${count} is not below the width of every type ${param.name}: ${param.class} may be, which is ${width} bits at least`)
    return true
  }

  // A division of a value of an integer type parameter by the constant 0,
  // which traps whatever the type
  private zeroDivisor(op: string, param: ParamRT, other: ResolvedType): boolean {
    if (op !== '/' && op !== '%') return false
    const numbers = classNumbers(param.class)
    if (!numbers?.some(isInteger)) return false
    return other.kind === 'comptime_int' && other.value === 0n
  }

  private paramOperands(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType): ResolvedType {
    const op = expr.op
    const comparison = COMPARISON_OPS.has(op)
    const onLeft = unwrap(leftType).kind === 'param'
    const [paramSide, otherSide] = onLeft ? [leftType, rightType] : [rightType, leftType]
    const otherExpr = onLeft ? expr.right : expr.left
    const param = unwrap(paramSide) as ParamRT
    const other = unwrap(otherSide)
    const needed: TypeClass = op === '==' || op === '!=' ? 'eq' : comparison ? 'ord' : ['+', '-', '*', '/'].includes(op) ? 'num' : 'int'
    const result = comparison ? primitive('bool') : paramSide
    // A value of an int type parameter shifted by a count of any integer
    // type keeps its type, as any shift does (4.2): x << n
    // (one of T is as below, a constant cast to T checked as T converts it)
    if (SHIFT_OPS.has(op) && onLeft && (other.kind === 'param' ? !typeEquals(param, other) && inClass(other, 'int') : other.kind === 'primitive' && isInteger(other))) {
      if (!inClass(param, 'int')) {
        this.error(expr.span.start, classNeeded(`'${op}'`, param, 'int'))
        return RECOVERY
      }
      // A constant count is below the width of each type it may be
      const width = Math.min(...(classNumbers(param.class) ?? []).map((n) => (byteSize(n) ?? 4) * 8), 64)
      const count = this.evalComptimeExpr(otherExpr, true)
      return count?.kind === 'int' && this.shiftTooWide(otherExpr, param, { count: count.value, width }) ? RECOVERY : paramSide
    }
    // What the class gives first: x + n is no + of a T that may be no number
    if (!inClass(param, needed) && (other.kind === 'param' || isComptimeNumber(other))) {
      this.error(expr.span.start, classNeeded(`'${op}'`, param, needed))
      return comparison ? result : RECOVERY
    }
    if (other.kind === 'param') {
      if (!typeEquals(param, other)) {
        this.error(expr.span.start, `mismatched operands for '${op}': ${typeToString(leftType)} and ${typeToString(rightType)}`)
        return comparison ? result : RECOVERY
      }
      // A constant cast to the type parameter, x / (0 as T), x << (8 as T),
      // is as the constant is, converted (0.5 as T is 0 for an integer T)

    } else if (isComptimeNumber(other)) {
      if (SHIFT_OPS.has(op) && onLeft) {
        // A constant count is below the width of each type it may be
        const numbers = classNumbers(param.class) ?? []
        const width = Math.min(...numbers.map((n) => (byteSize(n) ?? 4) * 8), 64)
        if (other.kind !== 'comptime_int') {
          this.error(otherExpr.span.start, `shift count must be an integer, not ${typeToString(other)}`)
          return RECOVERY
        }
        const count = other.value
        if ((count < 0n || count >= BigInt(width))) {
          this.error(otherExpr.span.start, `shift count ${count} is not below the width of every type ${param.name}: ${param.class} may be, which is ${width} bits at least`)
          return RECOVERY
        }
        this.coerce(otherExpr, otherSide, primitive('u32'))
      } else if (!typeAssignable(paramSide, otherSide)) {
        this.error(otherExpr.span.start, constantNotOfParam(other, param))
        return comparison ? result : RECOVERY
      } else {
        this.coerce(otherExpr, otherSide, paramSide)
      }
    } else {
      this.error(expr.span.start, `${noOperator(op, leftType, rightType)}: a value of the type parameter ${param.name} meets one of ${param.name} or a constant`)
      return comparison ? result : RECOVERY
    }
    if (!inClass(param, needed)) {
      this.error(expr.span.start, classNeeded(`'${op}'`, param, needed))
      return comparison ? result : RECOVERY
    }
    // A constant divisor or shift count, whichever side the type parameter
    // came from: x / 0, 1 / (0 as T), 1 << (8 as T)
    const converted = this.constantAs(expr.right, param)
    if (converted?.some((c) => c.value === 0n) && this.zeroDivisor(op, param, comptimeInt(0n))) {
      this.error(expr.right.span.start, byZero(op, param, converted))
      return RECOVERY
    }
    if (SHIFT_OPS.has(op) && unwrap(rightType).kind === 'param') {
      const count = this.castCount(expr.right, param)
      if (count !== null && this.shiftTooWide(expr.right, param, count)) return RECOVERY
    }
    return result
  }

  // A unary operator on a value of a type parameter: `-` needs num, `~` int
  private paramOperand(expr: AST.UnaryExpr, operandType: ResolvedType, needed: TypeClass): ResolvedType {
    const param = unwrap(operandType) as ParamRT
    if (inClass(param, needed)) return operandType
    this.error(expr.span.start, classNeeded(`'${expr.op}'`, param, needed))
    return RECOVERY
  }

  // Every value an operator computes is a register (reference 3.3). What
  // each register of a tree is by itself, decided once for the tree: the
  // join of its operands, each a register too, down to the values it is
  // computed from, each of its own type. A value is where the walk stops: a
  // name, a call, an if, a cast, an annotation, and a constant or what is
  // computed of constants alone, worked out in the type it has (`~0:u8` is
  // a u8 255); an operator of no typed operand is one too (`1 << n` takes
  // the type it is used as, as a constant does). A comparison's operands
  // are a register of their own; a shift's count is none of its register.
  // Null where a value is no plain number, or where they have no join
  // (`a_u64 + b_i64`, said where they meet).
  private registersOf(...exprs: AST.Expr[]): Registers | null {
    const regs: Registers = { own: new Map(), registers: new Set() }
    const constants: bigint[] = []
    // (inside an if's branches, what each value is there, as its look
    // recorded it)
    let placed = 0
    type Part = { held: Held; constant: boolean; float: boolean }
    const walk = (x: AST.Expr): Part | null => {
      const e = ungrouped(x)
      // (an if's value is a register of its branches, which are its
      // operands, each what it is where it stands, in its scope and under
      // its conditions (ifLook); one of constants is a constant)
      const branches = e.kind === 'IfExpr' && e.else_ ? ifValues(e) : null
      if (branches) this.ifLook(e as AST.IfExpr)
      const operands = branches ?? this.registerParts(e)
      if (branches) placed++
      let parts: (Part | null)[] | undefined
      try {
        parts = operands?.map(walk)
      } finally {
        if (branches) placed--
      }
      if (parts?.some((p) => p === null)) return null
      // (an if of constants is a constant; one given a type, `1:u8`, is a
      // typed branch)
      if (branches && parts?.every((p) => p?.constant && p.held === 'none')) parts = undefined
      const all = parts as Part[] | undefined
      const constant = !branches && !!all?.every((p) => p.constant) && (e.kind !== 'BinaryExpr' || !SHIFT_OPS.has(e.op) || this.evalComptimeExpr(e.right) !== null)
      // (a builtin that takes floats alone gives a float, of constants a
      // float constant: `a + sqrt(4)` is as `a + 2.0`)
      const builtin = all && e.kind === 'CallExpr' ? this.builtinCall(e)?.callee : undefined
      const floatOnly = builtin?.kind === 'IdentExpr' && FLOAT_BUILTINS.has(builtin.name)
      const float = !!all?.some((p) => p.float) || (floatOnly && constant)
      if (all) {
        const held = all.some((p) => p.held !== 'none') ? registerJoin(all.map((p) => p.held), float, e.kind === 'BinaryExpr' && FLOAT_OPS.has(e.op)) : 'none'
        // (a constant branch beside typed ones only has to fit the use;
        // with no use it is as in an if alone, below)
        if (branches && held !== 'none') for (const [i, b] of branches.entries()) if (all[i].held === 'none' && all[i].constant) {
          const c = this.evalComptimeExpr(b)
          if (c?.kind === 'int') constants.push(c.value)
        }
        // (`~` of a float, and a float builtin of an integer operand, are
        // refused where they are checked: such a builtin takes floats alone)
        if (held === 'top' || (e.kind === 'UnaryExpr' && e.op === '~' && isFloaty(held)) || (floatOnly && all.some((p) => p.held !== 'none' && !isFloaty(p.held)))) return null
        // (a builtin of constants with no type, and what is computed of one,
        // is no constant the compiler works out: it is computed where it
        // stands, at the type it is used as, as a constant is of it, #523)
        if (!constant || (typeof held === 'string' && this.evalComptimeExpr(e) === null)) regs.registers.add(e)
        if (typeof held === 'string') return { held: 'none', constant, float }
        regs.own.set(e, held)
        return { held, constant, float }
      }
      // (a value: what it is by itself)
      const t = (placed > 0 && this.evalComptimeExpr(x) === null ? this.placed.get(e) : undefined) ?? this.valueOf(x)
      const u = unwrap(t)
      regs.own.set(e, t)
      if (isComptimeNumber(u)) return { held: 'none', constant: true, float: u.kind === 'comptime_float' }
      if (t === RECOVERY || !plainNumber(stripMax(t))) return null
      return { held: stripMax(t), constant: this.evalComptimeExpr(x) !== null, float: false }
    }
    const parts = exprs.map(walk)
    if (parts.some((p) => p === null)) return null
    const typed = registerJoin(parts.map((p) => (p as Part).held), parts.some((p) => p?.float))
    // (with no use, a branch's constant the typed operands' type does not
    // hold takes its default type, where that holds them, as in an if
    // alone (commonType): `if p { -2 } else { m }` with `m: u8` is an i32)
    const held = !isIntType(typed) ? typed : constants.reduce<Held>((h, c) => {
      const own = this.concretize(comptimeInt(c))
      return h === 'top' || typeAssignable(h as ResolvedType, comptimeInt(c)) ? h : heldBelow(h, own) ? own : 'top'
    }, typed)
    if (held === 'top' || typed === 'top') return null
    if (typeof held !== 'string') [regs.held, regs.typed] = [held, typed as ResolvedType]
    return regs
  }

  // The operands of a value that is a register of them: an operator's
  // (registerOperands), and a builtin's whose value is of their type
  // (OPERAND_BUILTINS), written as a call of it with its operands in order
  private registerParts(e: AST.Expr): AST.Expr[] | null {
    const own = registerOperands(e)
    if (own || e.kind !== 'CallExpr') return own
    const call = this.builtinCall(e)
    if (call?.callee.kind !== 'IdentExpr' || !OPERAND_BUILTINS.has(call.callee.name)) return null
    const kind = this.lookup(call.callee.name)?.kind
    if (kind === 'func' || kind === 'generic' || call.args.some((a) => a.name !== null || !a.value)) return null
    return call.args.length === (BINARY_BUILTINS.has(call.callee.name) ? 2 : 1) ? call.args.map((a) => a.value as AST.Expr) : null
  }

  // A call of a builtin as written, or the call a method form is
  // (`a.max(b)` is `max(a, b)`, as a method call is recorded, 4.9)
  private builtinCall(e: AST.CallExpr): AST.CallExpr | null {
    return e.callee.kind === 'IdentExpr' ? e : this.methodCall(e, 'builtin')
  }

  // The call a method form of a builtin that is an operator, or of a
  // generic, is; null for any other call
  private methodCall(e: AST.CallExpr, of: 'builtin' | 'generic'): AST.CallExpr | null {
    if (e.callee.kind !== 'MemberExpr' || e.callee.member.kind !== 'field') return null
    const name = e.callee.member.name
    if (of === 'builtin' ? !OPERAND_BUILTINS.has(name) : this.lookup(name)?.kind !== 'generic') return null
    // (the call is made by a look at it, which says nothing: what is wrong
    // with it is said where it is checked)
    if (!this.methodCalls.has(e)) this.attempt(e, () => this.inferExpr(e))
    const call = this.methodCalls.get(e)
    return typeof call === 'object' ? call : null
  }

  // A register checked at the type it is: its operands at that type, each
  // register among them by the same walk, and each value it is computed
  // from checked against that type where it stands. What is widened is the
  // value, never what it is worked out of: an if's branches are each
  // checked against the type, and an integer register among float
  // operands is converted where it stands (`(x & 3) + y` with `y: f32`).
  private checkRegister(written: AST.Expr, type: ResolvedType, regs: Registers): ResolvedType {
    const e = ungrouped(written) as AST.UnaryExpr | AST.BinaryExpr | AST.CallExpr
    // (a builtin's method form is the call it is: `a.max(b)` is `max(a, b)`)
    const call = e.kind === 'CallExpr' ? this.builtinCall(e) : null
    if (call && e.kind === 'CallExpr' && call !== e) {
      this.calls.set(e, call)
      this.fixReceiver((e.callee as AST.MemberExpr).object)
    }
    const name = call ? (call.callee as AST.IdentExpr).name : undefined
    const parts = this.registerParts(e) ?? []
    const types = parts.map((part) => this.checkOperand(part, type, regs, name))
    // (two operands meet each other in their own types, whatever the
    // register's: a variable of constants takes the other's, `c + x` and
    // `max(c, x)` alike; a shift's count is no operand)
    const own = parts.map((part, i) => regs.own.get(ungrouped(part)) ?? types[i])
    this.operandsMeet(parts, own)
    let result: ResolvedType = type
    if (types.includes(RECOVERY)) result = RECOVERY
    else if (call && name) {
      // (a constant operand is one still: a range is kept through it)
      const kept = types.map((t, i) => (isComptimeNumber(unwrap(own[i])) ? own[i] : t))
      // (of constants alone it is of the register's type, as they are)
      const fixed = kept.every((t) => isComptimeNumber(unwrap(t))) ? type : null
      result = this.builtinOperandType(call, name, parts.map((value) => ({ value })), FLOAT_BUILTINS.has(name) ? 'float' : 'numeric', fixed, kept)
    } else if (e.kind === 'BinaryExpr') {
      const right = SHIFT_OPS.has(e.op) ? this.inferExpr(e.right) : types[1]
      result = right === RECOVERY ? RECOVERY : this.inferBinaryOf(e, types[0], right)
    }
    for (const node of new Set([written, e, ...(call ? [call] : [])])) {
      this.exprTypes.set(node, result)
      this.coercions.delete(node)
    }
    return result
  }

  private checkOperand(operand: AST.Expr, type: ResolvedType, regs: Registers, context?: string): ResolvedType {
    const own = regs.own.get(ungrouped(operand))
    if (own && this.registerParts(ungrouped(operand)) && regs.registers.has(ungrouped(operand)) && isFloaty(own) === isFloaty(type)) return this.checkRegister(operand, type, regs)
    // (no use of its own: the register's is said where it is used; an if's
    // branches are each checked at the type)
    this.flowsInto(operand)
    this.checkExpr(operand, type, context)
    // (a range it has is kept: a u8#4 widened is below 4 still)
    const mine = unwrap(this.exprTypes.get(operand) ?? type)
    if (mine === RECOVERY) return RECOVERY
    return mine.kind === 'primitive' && mine.max !== undefined && isInteger(mine) && isInteger(type) ? primitive((unwrap(type) as PrimitiveRT).name, mine.max) : type
  }

  // An operator of numbers as a register, of the type of its own operands,
  // or a comparison of two (null where it is none: see registersOf)
  private asRegister(expr: AST.BinaryExpr | AST.UnaryExpr | AST.CallExpr): ResolvedType | null {
    if (expr.kind === 'BinaryExpr' && COMPARISON_OPS.has(expr.op)) {
      const regs = this.registersOf(expr.left, expr.right)
      if (!regs?.held) return null
      const left = this.checkOperand(expr.left, regs.held, regs)
      const right = this.checkOperand(expr.right, regs.held, regs)
      this.operandBounds(expr, regs.own.get(ungrouped(expr.left)) ?? left, regs.own.get(ungrouped(expr.right)) ?? right)
      return left === RECOVERY || right === RECOVERY ? primitive('bool') : this.inferBinaryOf(expr, left, right)
    }
    const regs = this.registerParts(expr) ? this.registersOf(expr) : null
    return regs?.held && regs.registers.has(expr) ? this.checkRegister(expr, regs.held, regs) : null
  }

  // `name: T` among arguments or the elements of a tuple, where T is a type
  // (`(c: Index)`, `f(v: Vec(u32))`), is `name` given that type, as `name:T`
  // is anywhere: a field's value is never a type. (The parser reads it so
  // where T is no value, `u32`, `[]u8`; a capitalised name is read here.)
  private annotatedArgs(expr: AST.Expr): void {
    const args = expr.kind === 'CallExpr' ? expr.args : expr.kind === 'TupleExpr' ? expr.elements : []
    for (const arg of args) {
      if (arg.name === null || !arg.value) continue
      // (the type is the operand next to the name: `a: Index + b` is
      // `(a:Index) + b`, as `a: u32 + b` is)
      let [above, value]: [AST.BinaryExpr | null, AST.Expr] = [null, arg.value]
      while (value.kind === 'BinaryExpr') [above, value] = [value, value.left]
      const head = value.kind === 'IdentExpr' ? value.name : value.kind === 'CallExpr' && value.callee.kind === 'IdentExpr' ? value.callee.name : null
      const kind = head && /^[A-Z]/.test(head) ? this.lookup(head)?.kind : undefined
      // (a type parameter, in a generic's look, is the type it stands for)
      const type = value.kind === 'TypeExpr' ? value.type : kind === 'type' || kind === 'typefunc' ? this.typeApplied(value) : null
      if (!type) continue
      const name: AST.IdentExpr = { kind: 'IdentExpr', name: arg.name, span: { start: arg.span.start, end: arg.span.start + arg.name.length } }
      const annotated: AST.AnnotationExpr = { kind: 'AnnotationExpr', expr: name, type, span: { start: arg.span.start, end: value.span.end } }
      if (above) above.left = annotated
      Object.assign(arg, { name: null, value: above ? arg.value : annotated })
    }
  }

  inferBinary(expr: AST.BinaryExpr): ResolvedType {
    // x == none, x != none: whether an optional is none (reference 2.5)
    const noneSide = (expr.op === '==' || expr.op === '!=') ? [expr.left, expr.right].find(isNoneLiteral) : undefined
    if (noneSide) {
      const other = noneSide === expr.left ? expr.right : expr.left
      if (isNoneLiteral(other)) {
        this.error(expr.span.start, `none ${expr.op} none compares nothing: compare an optional with none`)
        for (const side of [noneSide, other]) {
          this.exprTypes.set(side, RECOVERY)
          this.exprTypes.set(ungrouped(side), RECOVERY)
        }
        return primitive('bool')
      }
      const otherType = this.inferExpr(other)
      if (otherType !== RECOVERY && !isOptional(otherType)) {
        const [l, r] = noneSide === expr.left ? ['none', typeToString(otherType)] : [typeToString(otherType), 'none']
        this.error(expr.span.start, `'${expr.op}' cannot be applied to ${l} and ${r}: ${typeToString(otherType)} is no optional, and is never none`)
      }
      // (none) is none: the literal inside has the type too
      const noneType = isOptional(otherType) ? otherType : RECOVERY
      this.exprTypes.set(noneSide, noneType)
      this.exprTypes.set(ungrouped(noneSide), noneType)
      return primitive('bool')
    }
    const register = this.asRegister(expr)
    if (register) return register
    const leftType = this.inferExpr(expr.left)
    const rightType = this.inferExpr(expr.right)
    this.operandBounds(expr, leftType, rightType)
    if (leftType === RECOVERY || rightType === RECOVERY) {
      // The other operand of && or || is still a condition of its own.
      if (expr.op === '&&' || expr.op === '||') {
        if (leftType !== RECOVERY) this.requireBool(expr.left, leftType, `operand of '${expr.op}'`)
        if (rightType !== RECOVERY) this.requireBool(expr.right, rightType, `operand of '${expr.op}'`)
      }
      return ['==', '!=', '<', '>', '<=', '>=', '&&', '||'].includes(expr.op) ? primitive('bool') : RECOVERY
    }
    return this.inferBinaryOf(expr, leftType, rightType)
  }

  // A binary operator on operands of the types given
  private inferBinaryOf(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType): ResolvedType {
    const op = expr.op

    if (op === '&&' || op === '||') {
      this.requireBool(expr.left, leftType, `operand of '${op}'`)
      this.requireBool(expr.right, rightType, `operand of '${op}'`)
      return primitive('bool')
    }

    const left = unwrap(leftType)
    const right = unwrap(rightType)
    // A shift of another value by a count of a type parameter has the
    // value's type, as any shift does: 1 << n the constant's until its place
    // gives it one, x << n the type of x
    if (SHIFT_OPS.has(op) && left.kind !== 'param' && right.kind === 'param') {
      if (!inClass(right, 'int')) {
        this.error(expr.span.start, classNeeded(`'${op}'`, right, 'int'))
        return RECOVERY
      }
      // (its count is checked at the width its place gives it, in each
      // instance)
      if (left.kind === 'comptime_int') return this.shiftedConstant(expr, leftType)
      if (this.constantShift(expr.left)) return this.shiftedConstant(expr, null, leftType)
      const width = isInteger(left) ? (byteSize(left) ?? 0) : 0
      if (width === 0) {
        this.error(expr.span.start, `${noOperator(op, leftType, rightType)}: only an integer is shifted`)
        return RECOVERY
      }
      const value = this.constantAs(expr.right, right)
      const bits = BigInt(width * 8)
      const over = value?.find((c) => c.value < 0n || c.value >= bits)
      if (over) {
        this.error(expr.right.span.start, `shift count ${over.value} is not below the width of ${typeToString(leftType)}, ${bits} bits`)
        return RECOVERY
      }
      return stripMax(leftType)
    }
    // A constant shifted by a count, beside a value of a type parameter, has
    // its type, as it has an integer's beside one: x | (1 << n)
    // (a count is no operand the other side types: x << (256 << n))
    const retyped = !SHIFT_OPS.has(op) && ((right.kind === 'param' && left.kind !== 'param' && this.retypeShift(expr.left, rightType)) || (left.kind === 'param' && right.kind !== 'param' && this.retypeShift(expr.right, leftType)))
    if (retyped) return this.inferBinaryOf(expr, left.kind === 'param' ? leftType : rightType, left.kind === 'param' ? leftType : rightType)
    // A type parameter has the operators of its classes (8.3)
    if (left.kind === 'param' || right.kind === 'param') return this.paramOperands(expr, leftType, rightType)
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
      this.error(expr.span.start, `${noOperator(op, leftType, rightType)}: an enum with a payload is compared with if let`)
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
    // The bound comes from the constant's own value. An if of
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

    // What is computed of constants shifted and constants alone is a
    // constant too: (1 << n) - 1, (1 << a) << b
    const constant = (side: AST.Expr, type: ResolvedType) => this.constantShift(side) || unwrap(type).kind === 'comptime_int'
    const withShift = this.constantShift(expr.left) || this.constantShift(expr.right)
    if ((SHIFT_OPS.has(op) && this.constantShift(expr.left)) || (ARITHMETIC_OPS.has(op) && withShift && constant(expr.left, leftType) && constant(expr.right, rightType))) return this.shiftedConstant(expr, null, ...(SHIFT_OPS.has(op) ? [leftType] : [leftType, rightType]))
    if (SHIFT_OPS.has(op)) {
      if (left.kind === 'comptime_int') return this.shiftedConstant(expr, leftType)
      if (right.kind === 'comptime_int') {
        this.coerce(expr.right, rightType, stripMax(leftType))
        this.checkShiftCount(expr.span.start, expr.right, leftType)
        return computeRange(leftType, expr.right, true)
      }
      // A shift has its value's type; the count keeps its own, which only
      // has to be an integer: only its low bits matter (4.2, as in C, Rust
      // and Zig). A constant count with a type is below the value's width,
      // as one without a type is: wasm would take `x >> 32` as `x >> 0`.
      if (this.evalComptimeExpr(expr.right, true)?.kind !== 'int') return stripMax(leftType)
      const reported = this.errorsReported
      this.checkShiftCount(expr.span.start, expr.right, leftType)
      // and keeps the bits left (#194)
      if (op === '>>' && this.errorsReported === reported) return this.operatorRange(op, unwrap(leftType), expr.right, true)
      return stripMax(leftType)
    }

    // ...and a constant shifted by a count takes the other operand's type:
    // x | 1 << i with x a u64 is a 64-bit shift.
    if (!isComptimeNumber(left) && !isComptimeNumber(right) && isInteger(left) && isInteger(right)) {
      const leftShift = this.constantShift(expr.left)
      const rightShift = this.constantShift(expr.right)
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
    } else if (isInteger(left) && isInteger(right) && heldJoin(unwrap(plainLeft), unwrap(plainRight)) !== 'top') {
      // (two integer types neither of which holds the other meet at the
      // least that holds both: a u32 and an i32 at an i64)
      type = heldJoin(unwrap(plainLeft), unwrap(plainRight)) as ResolvedType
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
      // An operand that is an if of constants has no one value,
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
    // An optional, or a slice, compares for equality only, with a value of
    // its own type: an optional by whether it is none and where it points,
    // a slice by its address and its length (its identity, not its
    // contents). The one converts to the other's type where it can, as a
    // *T to a ?*T. Its none is written `none`: 0 is a number.
    const apart = (type: ResolvedType) => isOptional(type) || unwrap(type).kind === 'slice'
    if ((apart(leftType) || apart(rightType)) && COMPARISON_OPS.has(expr.op)) {
      const zero = (operand: AST.Expr, type: ResolvedType) => unwrap(type).kind === 'comptime_int' && this.writtenZero(operand)
      if ((isOptional(leftType) && zero(expr.right, rightType)) || (isOptional(rightType) && zero(expr.left, leftType))) {
        this.error(expr.span.start, `${noOperator(expr.op, leftType, rightType)}: none is written none, as in x ${expr.op === '!=' ? '!=' : '=='} none`)
        return
      }
      if (expr.op !== '==' && expr.op !== '!=') {
        this.error(expr.span.start, `${noOperator(expr.op, leftType, rightType)}: ${isOptional(leftType) || isOptional(rightType) ? 'an optional' : 'a slice'} compares with == and != only`)
        return
      }
      // A literal is no address until it is laid out: &[1, 2] is one
      const bare = (operand: AST.Expr) => ['ArrayExpr', 'RepeatExpr', 'TupleExpr'].includes(ungrouped(operand).kind)
      if (bare(expr.left) || bare(expr.right)) {
        this.error(expr.span.start, noOperator(expr.op, leftType, rightType))
        return
      }
      // Two pointers, one optional, are of one shape as plain ones are
      const pointers = unwrap(leftType).kind === 'pointer' && unwrap(rightType).kind === 'pointer'
      const plain = (t: ResolvedType): ResolvedType => ({ ...(unwrap(t) as PointerRT), mutable: false, optional: false })
      // and a pointer is no slice: p[..] == s compares the slices.
      const kinds = [unwrap(leftType).kind, unwrap(rightType).kind]
      if (kinds.includes('pointer') && kinds.includes('slice')) {
        this.error(expr.span.start, `${noOperator(expr.op, leftType, rightType)}: a pointer is no slice: compare p[..] ${expr.op} s`)
        return
      }
      if (pointers && !typeEquals(plain(leftType), plain(rightType))) {
        this.error(expr.span.start, `${noOperator(expr.op, leftType, rightType)}: pointers of two types compare as numbers, (p as u32) ${expr.op} (q as u32)`)
        return
      }
      if (typeAssignable(leftType, rightType)) this.coerce(expr.right, rightType, leftType)
      else if (typeAssignable(rightType, leftType)) this.coerce(expr.left, leftType, rightType)
      else this.error(expr.span.start, noOperator(expr.op, leftType, rightType))
      return
    }
    // A pointer compares with a pointer of its own type alone, by its
    // address: == and != for any, and the order of the addresses for a
    // many-pointer. Anything else compares addresses as numbers, p as u32.
    const pointerSide = (type: ResolvedType) => unwrap(type).kind === 'pointer'
    if (COMPARISON_OPS.has(expr.op) && (pointerSide(leftType) || pointerSide(rightType))) {
      const said = noOperator(expr.op, leftType, rightType)
      if (!pointerSide(leftType) || !pointerSide(rightType)) {
        this.error(expr.span.start, `${said}: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) ${expr.op} n`)
        return
      }
      if (expr.op !== '==' && expr.op !== '!=' && (pointeeArray(leftType)?.sizes !== null || pointeeArray(rightType)?.sizes !== null)) {
        this.error(expr.span.start, `${said}: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) ${expr.op} (q as u32)`)
        return
      }
      // Of one type: what is pointed at, and how its extent is known; a
      // mutable one is the const one, and a plain one the optional one.
      const shape = (t: ResolvedType): ResolvedType => ({ ...(unwrap(t) as PointerRT), mutable: false, optional: false })
      const same = typeEquals(shape(leftType), shape(rightType))
      if (same && typeAssignable(leftType, rightType)) this.coerce(expr.right, rightType, leftType)
      else if (same && typeAssignable(rightType, leftType)) this.coerce(expr.left, leftType, rightType)
      else this.error(expr.span.start, `${said}: pointers of two types compare as numbers, (p as u32) ${expr.op} (q as u32)`)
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
    // (p + n, p - n: n is an offset, a bound as an index is)
    const offset = moved && unwrap(left).kind === 'pointer' ? expr.right : null
    if (offset) this.boundUse(offset, unwrap(right))
    if (!leftOk || !rightOk) {
      this.error(expr.span.start, (offset && !rightOk && this.tooWide(offset, rightType, 'an offset')) || noOperator(expr.op, leftType, rightType))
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
  // (an if let and an elif let among its branches too). Nothing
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
        const bodies = completeBranches(e, this.exhaustive)
        return !!bodies && bodies.every((body) => bodyExits(body, this.exhaustive) || this.branchZero(body))
      }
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
      this.error(expr.span.start, `${what} must be bool, not ${typeToString(type)}`)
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
    if (!bare) return null
    // Only data declares a writable cell
    if (to.mutable && !this.inDataValue(expr.span.start)) return `: a writable cell is ${constantLiteral(literal, (e) => this.textOf(e), (n) => this.moduleScope.symbols.has(n)) ? `declared, \`data name = mut ${bare}\`, and used by its name` : 'a `data` cell the values are stored into, used by its name'}`
    return `: write \`${to.mutable ? 'mut ' : '&'}${bare}\` to lay it out in memory`
  }

  private coerce(expr: AST.Expr, actual: ResolvedType, expected: ResolvedType, prefix = ''): void {
    if (isNoneLiteral(expr)) {
      this.meetNone(ungrouped(expr), expected, prefix)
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
    // An integer constant meets a float type as its result, its steps being
    // integer ones (2.10): 33554432 - 33554432 is an f32 0
    const [ua, ue] = [unwrap(actual), unwrap(expected)]
    const fitting = ua.kind === 'comptime_int' && isFloat(ue) && !isComptimeNumber(ue) ? comptimeInt(ua.value) : fillRefused(actual, expected)
    const from = unwrap(actual)
    const to = unwrap(expected)
    // An array literal's own type is a guess from its elements ([0.5, x] an
    // f64 one). With the right number of them, what counts is that each fits
    // its place, which is checked below.
    const literal = expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr'
    const elementwise = literal && from.kind === 'comptime_array' && to.kind === 'array'
      && to.sizes?.length === 1 && to.sizes[0] === from.count
    // No number is an optional: its none is written `none`, and only `as`
    // makes an address of a number.
    if (isOptional(to) && from.kind === 'comptime_int') {
      const why = this.writtenZero(expr) ? `: none is written none, and 0 is a number`
        : to.kind === 'pointer' ? `: only 'as' makes an address of a number (${addressCast(expr, from.value, this.source)} as ${typeToString(unwrapOptional(to))})`
        : ''
      this.error(expr.span.start, `${prefix}cannot assign ${typeToString(actual)} to ${typeToString(expected)}${why}`)
      return
    }
    // A constant for a type parameter is a value of each type it may be
    if (to.kind === 'param' && (from.kind === 'comptime_int' || from.kind === 'comptime_float') && !typeAssignable(expected, from)) {
      this.error(expr.span.start, `${prefix}${constantNotOfParam(from, to)}`)
      return
    }
    if (!elementwise && !typeAssignable(expected, fitting)) {
      const step = from.kind === 'comptime_int' && to.kind === 'primitive' && comptimeIntFits(from.value, to) ? stepOutside(to, from) : null
      const why = step ? `: one of its steps is ${typeToString(step)}`
        : from.kind === 'comptime_int' && to.kind === 'pointer' ? `: only 'as' makes an address of a number (${addressCast(expr, from.value, this.source)} as ${typeToString(expected)})`
        : unresolvedOptional(actual, expected) ? `: ${unresolvedOptional(actual, expected)}`
        : this.layoutHint(expr, actual, to) ?? reordered(from, to, typeToString(expected))
      const [shownActual, shownExpected] = shownApart(actual, expected)
      this.error(expr.span.start, `${prefix}cannot assign ${shownActual} to ${shownExpected}${why}`)
      return
    }
    const grouped = groupedExpr(expr)
    if (to.kind === 'primitive' && isComptimeNumber(from)) {
      this.typeConstant(expr, expected, actual)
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
    } else if ((from.kind === 'tuple' || (from.kind === 'array' && isValueArray(from))) && (to.kind === 'tuple' || (to.kind === 'array' && isValueArray(to))) && !typeAssignable(fitting, expected)) {
      // A struct, tuple or array value is not widened (type-system.md
      // §5.2): its fields are its type's, exactly. A literal is converted
      // element by element (above).
      this.error(expr.span.start, `${prefix}cannot convert ${typeToString(actual)} to ${typeToString(expected)} implicitly: convert its fields`)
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
      // (a field no row gives a type, (none, 1), has none to meet)
      if (unwrap(element).kind !== 'tuple' || holdsRefused(unwrap(element))) return
      for (const value of expr.elements) {
        const own = this.exprTypes.get(value)
        if (ungrouped(value).kind === 'TupleExpr') this.checkExpr(value, element)
        else if (own) this.coerce(value, own, element)
      }
      return
    }
    // A repeated value takes the element type as a lone value would:
    // [9223372036854775808; 2] is no [2]i64
    if (expr.kind === 'RepeatExpr' && to.kind === 'array' && from.kind === 'comptime_array') {
      const own = this.exprTypes.get(expr.value)
      if (own) this.typeDefault(expr.value, this.peelArraySize(to), own)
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
    // Integer constants stay integers (2.10): an operator on integer
    // constants is integer arithmetic, done in the default type that holds
    // its value and each step, and the result then meets the float type
    // whole: where an f64 is wanted, 7 / 2 is 3, converted to 3.0.
    // (a negated literal is a literal: -1 as an f64 is the constant -1.0)
    const operation = expr.kind === 'BinaryExpr' || (expr.kind === 'UnaryExpr' && (expr.op === '~' || ungrouped(expr.operand).kind !== 'LiteralExpr'))
    if (operation && unwrap(actual).kind === 'comptime_int' && type.kind === 'comptime_float') return
    if (operation && unwrap(actual).kind === 'comptime_int' && isFloat(unwrap(type)) && !isComptimeNumber(unwrap(type))) {
      // Only the result meets the float type: its steps are integer ones
      const value = this.evalComptimeExpr(expr)
      const result = value?.kind === 'int' ? comptimeInt(value.value) : actual
      if (!typeAssignable(type, result)) this.error(expr.span.start, `cannot assign ${typeToString(result)} to ${typeToString(type)}`)
      const own = this.concretize(actual)
      this.typeDefault(expr, own, actual)
      this.exprTypes.set(expr, own)
      this.coercions.set(expr, type)
      return
    }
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
        // 7 % 2 can't be computed as a float, nor 1 / 3 as a u128 yet.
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

  // The least constant an if of constants can be, through branches
  // that are ifs or matches themselves. Null for any other expression. A
  // complement doesn't count: ~0 is a bit pattern, not a negative value.
  private leastBranch(expr: AST.Expr): bigint | null {
    const bodies = expr.kind === 'IfExpr' ? [expr.thenBranch, ...expr.elifs.map(elif => elif.thenBranch), expr.else_] : null
    if (!bodies) return null
    let least: bigint | null = null
    for (const body of bodies) {
      const value = body && bodyValue(body)
      const own = value && this.branchConstants.get(value)
      if (!value || !own || (own.kind === 'comptime_int' && own.bits)) continue
      const inner = groupedExpr(value) ?? value
      const constant = this.evalComptimeExpr(inner)
      const low = inner.kind === 'IfExpr' ? this.leastBranch(inner)
        : constant?.kind === 'int' ? constant.value
        : null
      if (low !== null && (least === null || low < least)) least = low
    }
    return least
  }

  inferUnary(expr: AST.UnaryExpr): ResolvedType {
    // none is no value laid out: it has no address
    if (expr.op === '&' && isNoneLiteral(expr.operand)) {
      const none = ungrouped(expr.operand)
      this.noneMet.add(none)
      this.exprTypes.set(none, RECOVERY)
      this.error(expr.span.start, `none has no address: & takes a literal laid out in memory, a value in memory or an element`)
      return RECOVERY
    }
    // &items[i] is checked as an address, without the bounds rules for reading.
    if (expr.op === '&' && expr.operand.kind === 'IndexExpr') {
      const addr = this.addressOfIndex(expr.operand)
      if (addr) return addr
      // A *[!]T is not indexed: a slice of it is (framedIndex)
      const object = this.exprTypes.get(expr.operand.object)
      if (object && framedArray(object)) {
        const element = this.framedIndex(expr.operand, unwrap(object))
        this.inferIndexValue(expr.operand.index)
        const u = unwrap(object)
        return pointer(element, u.kind === 'pointer' && !!u.mutable, true)
      }
    }
    const register = expr.op === '-' || expr.op === '~' ? this.asRegister(expr) : null
    if (register) return register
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
        if (operand.kind === 'param') return this.paramOperand(expr, operandType, 'num')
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
        if (operand.kind === 'param') return this.paramOperand(expr, operandType, 'int')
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
        // Inferred again (the argument of a call of a generic, a method's
        // receiver), a place & gave the address of has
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
          // (One that is wrong already, or holds a none of no type, is refused as it is.)
          const settled = this.errorsReported === said && !holdsRefused(operandType)
          if (settled && (litExpr.kind === 'ArrayExpr' || litExpr.kind === 'RepeatExpr') && operandType.kind === 'comptime_array') {
            const cell = this.concretize(operandType)
            if (unwrap(cell).kind === 'array') return this.checkExpr(expr, pointer(cell, writtenMut(litExpr)))
          }
          // So is an array literal that is a part of a tuple literal laid
          // out: &(ps: [x, 1:u32], n: x) is a *(ps: [2]u32, n: u32).
          if (settled && litExpr.kind === 'TupleExpr' && holdsComptimeArray(operandType)) {
            return this.checkExpr(expr, pointer(this.concretize(operandType), writtenMut(litExpr)))
          }
          // A constant laid out is of its default type, which has to hold
          // it: &9223372036854775808 is no *i64
          const constant = unwrap(operandType)
          if (settled && (isComptimeNumber(constant) || constant.kind === 'tuple')) this.typeDefault(litExpr, this.concretize(operandType), operandType)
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
      if (object && framedArray(object)) return false
    }
    const type = this.exprTypes.get(e)
    return !!type && this.placeAddress(e, type) !== null
  }

  // A *[!]T has no .len: its length is found by a scan, which is written
  // (cstr_len).
  private lengthRead(expr: AST.MemberExpr, objType: ResolvedType): void {
    if (!framedArray(objType)) return
    const text = this.textOf(expr.object) ?? 'z'
    this.error(expr.span.start, `${typeToString(objType)} has no .len: its length is found by a scan for its zero, cstr_len(${text})`)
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
        // Slice built-in fields: .ptr and .len. A name for a slice, a pointer
        // or an array is the type it names: seen through here, as anywhere.
        // A length is a u32, a constant where the type has the number, as
        // sizeof is (#203).
        const sliceType = unwrappedType.kind === 'pointer' ? unwrap(unwrappedType.pointee) : unwrappedType
        if (unwrappedType.kind === 'slice') {
          if (expr.member.name === 'ptr') {
            return manyPointer(unwrappedType.element, unwrappedType.mutable)
          }
          if (expr.member.name === 'len') {
            return primitive('u32')
          }
        }
        // Auto-deref: pointer to slice allows .ptr/.len access
        if (unwrappedType.kind === 'pointer' && sliceType.kind === 'slice') {
          if (expr.member.name === 'ptr') {
            return manyPointer(sliceType.element, sliceType.mutable)
          }
          if (expr.member.name === 'len') {
            return primitive('u32')
          }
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
        // Array type built-in fields: .ptr, .len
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
        }
        // Pointer-to-array type built-in fields: .ptr, .len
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
        }
        if (unwrappedType.kind === 'enum') {
          this.error(expr.span.start, `no field '${expr.member.name}' on type ${typeToString(objType)}: take a variant apart with if let`)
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
        // A type view, p.u32: the same memory read as T's, counted in T's
        // elements, as mutable as its source (type-system.md §5.16). Only
        // a type every bit pattern of which is a value is viewed: not a
        // bool.
        const punType = this.resolveType(expr.member.type)
        const size = byteSize(punType)
        if (!viewable(punType) || !size) {
          this.error(expr.span.start, `.${typeToString(punType)} is no view: a ${typeToString(punType)} has bit patterns that are no ${typeToString(punType)}; read the bytes, .u8, and compare them (b != 0)`)
          return RECOVERY
        }
        // (a fixed array in memory is viewed where it lies, p.a.u8)
        const viewed = viewOf(this.reachInPlace(expr.object, objType), punType)
        if (viewed) return viewed
        if (unwrappedType.kind === 'pointer' && framedArray(unwrappedType)) {
          this.error(expr.span.start, `cannot view ${typeToString(objType)}: a terminated array has no length to view; make it a slice first, cstr(z)`)
          return RECOVERY
        }

        // Memory of what has no size (a function) is no bytes to view
        if (unwrappedType.kind === 'slice' || unwrappedType.kind === 'pointer') {
          this.error(expr.span.start, `cannot view ${typeToString(objType)}: its elements have no size in memory`)
          return RECOVERY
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
    // (if let and ?? check the range, not an index the row is read at:
    // xs[i][..] ?? "" still needs i in range)
    const resolvable = this.insideIfLetCondition
    this.insideIfLetCondition = false
    let object: ResolvedType
    try {
      object = this.inferExpr(expr.object)
    } finally {
      this.insideIfLetCondition = resolvable
    }
    const ranged = this.reachInPlace(expr.object, object)
    const objType = unwrap(this.resolvedFirst(expr.span.start, ranged, 'take a range of'))
    // A bound is what an index is: an integer of at most 32 bits, signed or
    // not. A negative one is, as an unsigned number, past any length.
    let refusedBound = false
    const bound = (e: AST.Expr | null): { value: bigint | null; max: bigint | null } => {
      if (!e) return { value: null, max: null }
      // if let and ?? check the range they are given, not an index a bound
      // is read from: in xs[ys[i]..] ?? "", ys[i] still has to be in range
      const resolvable = this.insideIfLetCondition
      this.insideIfLetCondition = false
      let type: ResolvedType
      try {
        type = this.inferIndexValue(e, 'a range bound')
      } finally {
        this.insideIfLetCondition = resolvable
      }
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
    } else if (framedArray(objType)) {
      const text = this.textOf(expr.object) ?? 'z'
      this.error(expr.span.start, `cannot take a range of ${typeToString(objType)}: make it a slice with cstr(${text})`)
      return RECOVERY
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
      this.error(expr.span.start, `cannot take a range of ${typeToString(objType)}: use a slice or a pointer to an array of N elements, *[N]T`)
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
  // or an array of that element type that is no element itself. A range
  // whose bounds are not proven to fit (its type is an optional) is checked
  // when the program runs, and one that does not fit traps, as a source
  // range does. A copy's lengths are equal: an error where both are known,
  // compared when the program runs where not (lengthChecked).
  checkRangeAssignment(target: AST.SliceExpr, op: string, value: AST.Expr): void {
    if (op !== '=') {
      this.error(target.span.start, `a range can only be assigned with =`)
      return
    }
    const dst = this.inferSlice(target)
    this.exprTypes.set(target, dst)
    if (dst.kind !== 'slice') return
    if (!dst.mutable) {
      this.error(target.span.start, `cannot write through a const range — use *mut or []mut for mutable access`)
    }
    const elem = dst.element
    const cell = elem
    const fill = (): void => {
      this.checkExpr(value, cell, 'fill value')
      this.fills.add(target)
    }
    const dstLen = this.rangeLength(target)
    // A range of a length known here is no more bytes than 32 bits count:
    // its bytes are what memory.copy and memory.fill are given.
    const width = byteSize(cell)
    if (dstLen !== null && width !== null && dstLen * BigInt(width) > 0xffffffffn) {
      this.error(target.span.start, `a range of ${dstLen} ${typeToString(cell)} is ${dstLen * BigInt(width)} bytes, more than memory holds`)
      return
    }
    const lengths = (srcLen: bigint | null): void => {
      if (dstLen === null || srcLen === null) {
        this.lengthChecked.add(target)
      } else if (dstLen !== srcLen) {
        this.error(target.span.start, `cannot copy ${srcLen} elements into a range of ${dstLen}`)
      }
    }
    const valueType = unwrap(this.inferExpr(value))
    const isScalar = valueType.kind === 'primitive' || valueType.kind === 'comptime_int' || valueType.kind === 'comptime_float'
    if (isScalar) {
      // A number fills no pointers: `t[..] = 0` would point every element
      // at the address 0. A plain pointer element still takes an address
      // written as one (`0 as *u8`), and an optional one takes 0 as none.
      // Nor does it fill rows, which are arrays: each row is filled.
      const ptr = unwrap(cell)
      const t = exprText(target.object) ?? 't'
      const n = exprText(value) ?? 'n'
      if (valueType.kind === 'comptime_int' && ptr.kind === 'pointer' && !isOptional(ptr)) {
        this.error(value.span.start, `a fill of pointers takes a pointer, not a number: for an address, write ${n} as ${typeToString(cell)}`)
        this.inferExpr(value)
        return
      }
      if (ptr.kind === 'array' && isValueArray(ptr)) {
        this.error(value.span.start, `a fill of ${t}'s rows takes a row, ${typeToString(cell)}, not a number: to fill each row, write for i in ${t}.len { ${t}[i][..] = ${n} }`)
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
        this.checkExpr(value, pointer(held))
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
      if (typeAssignable(elem, valueType)) {
        fill()
        return
      }
      this.error(value.span.start, `cannot copy ${typeToString(valueType)} into a range of ${typeToString(elem)}`)
      return
    }
    // A range is checked where it is copied from, as the range copied into
    // is; any other optional slice or pointer is resolved first.
    if ((valueType.kind === 'slice' || valueType.kind === 'pointer') && isOptional(valueType) && ungrouped(value).kind !== 'SliceExpr') {
      this.error(value.span.start, `the source may be none: resolve it with ?? or if let first`)
      return
    }
    // An array held in registers is stored element by element; its rows are
    // values, which no row pointer can point to.
    if (valueType.kind === 'array' && cell !== elem) {
      this.error(value.span.start, `cannot copy ${typeToString(valueType)} into a range of ${typeToString(cell)}: its rows are held in registers`)
      return
    }
    let srcLen: bigint | null = null
    const from = ungrouped(value)
    if (from.kind === 'SliceExpr') {
      srcLen = this.rangeLength(from)
      // A source range copies as many bytes, and is held to the same bound.
      if (srcLen !== null && width !== null && srcLen * BigInt(width) > 0xffffffffn) {
        this.error(from.span.start, `a range of ${srcLen} ${typeToString(cell)} is ${srcLen * BigInt(width)} bytes, more than memory holds`)
        return
      }
    } else {
      const arr = valueType.kind === 'pointer' ? unwrap(valueType.pointee) : valueType
      if (arr.kind === 'array' && arr.sizes?.length === 1 && typeof arr.sizes[0] === 'number') srcLen = BigInt(arr.sizes[0])
      // A many-pointer, or a pointer to an array of no length written,
      // says nothing of how much to copy: a range of it does.
      else if (valueType.kind !== 'slice') {
        this.error(value.span.start, `${typeToString(valueType)} has no length to copy: copy a range of it, ${exprText(value) ?? 'p'}[..n]`)
        return
      }
    }
    lengths(srcLen)
  }

  // A value with no type written takes the type of what it is made of
  // (concretize). A literal that holds slices, [three, four] for pointers to
  // arrays of different lengths, holds each as a slice of its length (9.5),
  // and the rows of one written out are each that type: the literals it is
  // made of, written out or as the branches of an if, are
  // converted to it, element by element.
  private settleLiteral(expr: AST.Expr, type: ResolvedType): void {
    const value = ungrouped(expr)
    // A refused if has its error: its branches say nothing more.
    if (this.exprTypes.get(value) === RECOVERY) return
    if (value.kind === 'ArrayExpr' || value.kind === 'RepeatExpr' || value.kind === 'TupleExpr') {
      const own = this.exprTypes.get(value)
      if (own && settles(value, type) && this.rowsAlike(value, type)) this.coerce(value, own, type)
      return
    }
    const bodies = value.kind === 'IfExpr' ? [value.thenBranch, ...value.elifs.map((elif) => elif.thenBranch), value.else_] : []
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
      // checked, as reading the element is not (4.7).
      const element = arr.element
      this.inferIndexValue(expr.index)
      this.exprTypes.set(expr, element)
      return pointer(element, !!objType.mutable)
    } else {
      return null
    }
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
    this.boundUse(index, t)
    if (t.kind === 'comptime_int' && t.bits) {
      // A bit pattern is the u32 it stands for: ~4294967280 is 15.
      this.checkExpr(index, primitive('u32'))
    } else if (t.kind === 'comptime_int') {
      this.coerce(index, type, addressType(t))
    } else if (!isInteger(t) || (byteSize(t) ?? 8) > 4) {
      this.error(index.span.start, this.tooWide(index, type, what) ?? `${what} must be an integer of at most 32 bits, not ${typeToString(type)}`)
      // Refused: whether it is in range is not asked as well
      return RECOVERY
    }
    return type
  }

  // An operator of operands of at most 32 bits whose value is wider, as an
  // i32 and a u32 meet at an i64, where an index, a bound or a count is
  // at most 32 bits: nothing fits both (`'out + j' needs i64 to hold i32
  // and u32, but an index is at most 32 bits: cast one of them`)
  private tooWide(expr: AST.Expr, type: ResolvedType, what = 'an index'): string | null {
    const e = ungrouped(expr)
    if (e.kind !== 'BinaryExpr' || !registerOperands(e) || !isInteger(unwrap(type))) return null
    const own = [e.left, e.right].map((o) => stripMax(unwrap(this.peek(o))))
    if (!own.every((o) => o.kind === 'primitive' && isInteger(o) && (byteSize(o) ?? 8) <= 4) || typeEquals(own[0], own[1])) return null
    return `'${this.textOf(e)}' needs ${typeToString(type)} to hold ${typeToString(own[0])} and ${typeToString(own[1])}, but ${what} is at most 32 bits: cast one of them`
  }

  // An index, a range's bound, a count and a pointer's offset are typed
  // uses (§3.3): an integer of 32 bits of its own signedness
  private boundUse(expr: AST.Expr, t: ResolvedType): void {
    if (!this.flow || t.kind !== 'primitive' || !isInteger(t)) return
    // (of an if, each branch's value is what is bounded)
    for (const tail of branchTails(expr)) this.flowOut(tail, primitive(isSigned(t) ? 'i32' : 'u32'), true)
  }

  // A write to an element whose index isn't known to be in range, whatever
  // the element is (4.7): the element is written through its address.
  private unprovenWrite(target: AST.IndexExpr): void {
    const container = this.exprTypes.get(target.object)
    this.error(target.index.span.start, container && unwrap(container).kind === 'slice'
      ? `writing to an element of a slice needs its index checked: use if let on its address (&s[i])`
      : `writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])`)
  }

  // An index into a null-terminated *[!]T (or [!]T): its length is only
  // found at run time, by a scan for the zero element at its end, so no index
  // is known to be in range, a constant one either, as on a slice.
  // A *[!]T is read by a loop, or made a slice by a scan (cstr), and not
  // indexed (5.16).
  private framedIndex(expr: AST.IndexExpr, objType: ResolvedType): ResolvedType {
    const array = framedArray(objType) as ArrayRT
    const text = this.textOf(expr.object) ?? 's'
    const shown = typeToString(objType.kind === 'array' ? pointer(array) : objType)
    this.error(expr.span.start, `cannot index ${shown}: loop over it (for x in ${text}), or make it a slice with cstr(${text})`)
    return array.element
  }



  inferIndex(expr: AST.IndexExpr): ResolvedType {
    // if let and ?? resolve the index they are given, not one it is taken
    // from: in m[i][j] ?? 0 the row m[i] still has to be in range.
    const resolvable = this.insideIfLetCondition
    this.insideIfLetCondition = false
    let indexed = this.inferExpr(expr.object)
    // nor one the index is taken from: in ys[xs[i]] ?? 0, xs[i] too
    const index = this.inferIndexValue(expr.index)
    this.insideIfLetCondition = resolvable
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

    const noOptional = (elem: ResolvedType) => `no optional type for ${typeToString(elem)}`
    // An index that isn't known to be in range: the element is an optional
    // when it can be one, checked when it is read; otherwise if let or ??
    // has to resolve the index where it is taken.
    const unproven = (elem: ResolvedType, problem: string, why = ''): ResolvedType => {
      // An element whose own type did not resolve may be one that has an
      // optional (a pointer): read, it is refused, and says nothing more. A
      // pointer or a slice to such a type is one, whatever that type is.
      if (unwrap(elem) === RECOVERY && this.writingTo !== expr) return RECOVERY
      // A proof never changes a type (type-system.md §5.14): the element is
      // of its own type, and an index that isn't proven is checked only by
      // if let and ??, which read it as an optional, none out of range.
      if ((unwrap(elem).kind === 'pointer' || unwrap(elem).kind === 'slice') && (this.insideIfLetCondition || this.writingTo === expr)) {
        if (this.looking && !this.unproven.has(expr)) this.lookUnproven.push(expr)
        this.unproven.add(expr)
        return optionalOf(elem)
      }
      if (unwrap(elem).kind === 'pointer' || unwrap(elem).kind === 'slice') {
        if (this.runTimeArgument === 0 && !unresolved(elem)) this.error(expr.index.span.start, `${problem} requires 'if let' or '??'${why}`)
        return elem
      }
      if (this.writingTo === expr) this.unprovenWrite(expr)
      else if (!this.insideIfLetCondition && this.runTimeArgument === 0) {
        this.error(expr.index.span.start, `${problem} requires 'if let' or '??'${why} (${noOptional(elem)})`)
      }
      return elem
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
        this.error(expr.index.span.start, `dynamic index on an array literal — its elements are held in registers and picked by a constant index: lay it out in memory with & to index it at run time`)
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
      if (framedArray(objType)) return this.framedIndex(expr, objType)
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
          this.error(expr.index.span.start, `dynamic index on value type [${n}]${typeToString(objType.element)} — use a pointer or slice for dynamic access`)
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
              const canBeOptional = !packed && (unwrap(elem).kind === 'pointer' || unwrap(elem).kind === 'slice')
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
          return this.framedIndex(expr, objType)
        }
        return elem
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
    if (u?.kind !== 'pointer' || isOptional(u)) return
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
      this.error(expr.span.start, `?? requires an optional expression or bounds-checked index`)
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

    // Infer element types and unify. A none among them takes the type the
    // others settle on: [none, p] is a [2]?*u8 for p: ?*u8.
    const nones = typedByContext ? [] : expr.elements.filter(isNoneLiteral)
    const elements = nones.length > 0 && nones.length < expr.elements.length ? expr.elements.filter((e) => !isNoneLiteral(e)) : expr.elements
    const elemTypes = elements.map((e) => this.inferExpr(e))
    const numbers = elemTypes.every(t => isScalar(unwrap(t)))
    const tuples = elemTypes.every(t => unwrap(t).kind === 'tuple')
    const elementType = typedByContext ? this.unifyTypes(elemTypes)
      : numbers ? this.unifyElements(elements, elemTypes)
      : tuples ? this.settleTuples(elements, elemTypes)
      : this.settleMixed(elements, elemTypes)
    if (elements !== expr.elements) for (const none of nones) this.meetNone(ungrouped(none), elementType, '')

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
    if (!types.some((t) => isComptimeNumber(unwrap(t))) && types.every((t) => literal(unwrap(t)) || typeAssignable(type, t))) {
      return type
    }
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
    // (a field no tuple gives a type, a none alone, is met by nothing: that
    // none is refused where the function ends)
    if (holdsRefused(type)) return type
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

  // An if whose value is a number is a register (reference 3.3): its
  // branches are computed at the type they join at, each checked once at it
  // where it stands (`(if p { ~a } else { b }) as u32` with a u8 and a u16
  // complements a u16)
  inferIf(expr: AST.IfExpr): ResolvedType {
    if (this.statementExprs.has(expr) || !expr.else_) return this.checkIfChain(expr)
    const joined = this.ifLook(expr)
    if (joined === RECOVERY || !plainNumber(joined)) return this.checkIfChain(expr)
    // (the join is no use of a branch: it bounds no variable there)
    const ends = [expr, ...branchTails(expr)].map(ungrouped).filter((e) => !this.joining.has(e))
    for (const e of ends) this.joining.add(e)
    try {
      return this.checkExpr(expr, joined)
    } finally {
      for (const e of ends) this.joining.delete(e)
    }
  }

  // The if being checked at the type its branches join at, and its
  // branches' values (inferIf)
  private joining = new Set<AST.Expr>()

  // The type of an if with no expected type: the one type every
  // branch's value widens to. A branch that always exits has no say, and if
  // any other branch has no value, neither has the expression. Branches that
  // don't agree are an error where the value is used; in a statement they
  // just leave the expression without one.
  private unifyBranches(branches: Branch[], valueUsed: boolean, expr?: AST.IfExpr): ResolvedType {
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
    // Constants and constants shifted are a constant shift, typed by its
    // place as a whole: if p { 1 << n } else { 0 }
    const values = valued.map((b) => bodyValue(b.body))
    if (expr && values.some((v) => v && this.constantShift(v)) && valued.every((b, i) => unwrap(b.type).kind === 'comptime_int' || !!values[i] && this.constantShift(values[i] as AST.Expr))) {
      return this.shiftedConstant(expr, null, ...valued.map((b) => b.type))
    }
    // `&` before an array literal lays it out as the others' type, as the
    // literal is where that type is wanted: `if c { xs } else { &[] }`.
    // (One with no element of a type, `&[]`, is a pointer to no type yet.)
    const own = (b: Branch): ResolvedType => {
      const value = bodyValue(b.body)
      const literal = value && addressedArray(value) && b.type.kind === 'pointer' ? b.type.pointee : null
      return literal && (literal.kind === 'comptime_array' || literal.kind === 'comptime_list') ? literal : b.type
    }
    // (a constant shifted, 1 << n, has the others' type, as a constant has)
    const typed = valued.filter((b) => { const value = bodyValue(b.body); return !value || !this.constantShift(value) })
    const common = this.commonType((typed.length > 0 ? typed : valued).map(own))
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
      }), first.extern)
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
    // A chain of if lets that takes every variant of an enum apart always
    // runs one of its branches, as an if with an else does
    const chain = bound ? this.variantChain(expr) : null
    for (const p of chain?.again ?? []) this.warn(p.span.start, `'${p.type}' is taken by an earlier branch: this one never runs`)
    if (!else_ && chain && chain.missing.length === 0) this.exhaustive.add(expr)
    // One that misses some, used as a value, says which: it has no value
    // where none of its branches runs.
    const valueless = (t: ResolvedType | undefined) => !t || t.kind === 'void' || (t.kind === 'tuple' && t.fields.length === 0)
    const gives = [expr.thenBranch, ...expr.elifs.map((elif) => elif.thenBranch)].some((b) => {
      const tail = bodyValue(b)
      return !!tail && !valueless(this.exprTypes.get(tail))
    })
    if (!else_ && chain && chain.missing.length > 0 && valueUsed && gives && !(expected && valueless(expected))) {
      const missing = chain.missing.map((name) => `'${name}'`).join(', ')
      this.error(expr.span.start, `this if has a value only where one of its branches runs, and it takes no ${missing}: add an elif let for ${chain.missing.length === 1 ? 'it' : 'each'}, or an else`)
      return expected ?? this.unifyBranches(branches, valueUsed, expr)
    }
    // Without an else branch, the expression can't produce a value
    if (!completeBranches(expr, this.exhaustive) || !bound) return VOID
    return expected ?? this.unifyBranches(branches, valueUsed, expr)
  }

  // Where every branch of an if is an if let or elif let with a variant
  // pattern of the same variable: the variants of its enum they leave out,
  // and the patterns that name a variant an earlier one names. Each pattern
  // takes its whole variant (its parts are names or _), and the branches are
  // tried in turn on that one value.
  private variantChain(expr: AST.IfExpr): { missing: string[]; again: Extract<AST.LetPattern, { type: string }>[] } | null {
    const subject = ungrouped(expr.condition)
    if (subject.kind !== 'IdentExpr') return null
    const covered = new Set<number>()
    const again: Extract<AST.LetPattern, { type: string }>[] = []
    let e: EnumRT | null = null
    for (const arm of [expr, ...expr.elifs]) {
      const p = arm.pattern
      const value = ungrouped(arm.condition)
      if (!p || p.kind === 'binding' || value.kind !== 'IdentExpr' || value.name !== subject.name) return null
      const index = this.patternVariants.get(p)
      const t = this.patternEnums.get(p.span.start)
      if (index === undefined || !t || unwrap(t).kind !== 'enum') return null
      if (covered.has(index)) again.push(p)
      covered.add(index)
      e = unwrap(t) as EnumRT
    }
    if (!e) return null
    return { missing: e.variants.filter((_, k) => !covered.has(k)).map((v) => v.name), again }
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
        : ''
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
  private ifLetVariant(arm: AST.IfExpr | AST.ElifBranch, pattern: AST.LetPattern & { kind: 'variant' | 'constructor' }, branch: () => void): boolean {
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
    const found = this.variantPattern(pattern, valueType, arm.condition, error)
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
    this.markStatement(expr, !valueUsed)
    return this.inferExpr(expr)
  }

  // A variant pattern, Red or Rgb(r, g, b), on a value of `valueType`: the
  // variant it names, by its tag, and the names it binds with their fields'
  // types, null where the pattern is refused (said through `error`).
  // `unknown`: it names no variant of the enum.
  private variantPattern(
    pattern: AST.LetPattern & { kind: 'variant' | 'constructor' }, valueType: ResolvedType, value: AST.Expr,
    error: (message: string) => void,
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
        error(`if let cannot compare a struct pattern yet: take it apart with let ${structPatternHint(pattern)} = ${exprText(value) ?? '...'}`)
        return { index: null, bindings: null }
      }
      const pointee = e.kind === 'pointer' ? unwrap(e.pointee) : null
      if (pointee?.kind === 'enum') {
        error(`cannot take ${typeToString(valueType)} apart with the variant pattern ${pattern.type}: take apart what it points to, ${exprText(value) ?? '...'}.*`)
        return { index: null, bindings: null }
      }
      error(`cannot take ${typeToString(valueType)} apart with the variant pattern ${pattern.type}: only an enum has variants`)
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
    // A part is a name or _
    const inner = (part: AST.LetPatternElement) => (part.kind === 'namedShort' ? null : part.pattern)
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

  inferSizeof(expr: AST.SizeofExpr): ResolvedType {
    const resolvedType = this.resolveType(expr.type)
    // Codegen takes the operand from here: resolving the AST again, it would
    // not know what a type parameter was bound to.
    this.types.set(typeKey(expr.span.start, 'SizeofType'), resolvedType)
    const size = byteSize(resolvedType)
    const fn = funcIn(resolvedType)
    if (fn) {
      const why = fn === unwrap(resolvedType) ? 'a function' : `it holds a ${typeToString(fn)}, and a function`
      this.error(expr.span.start, `cannot take sizeof of ${typeToString(resolvedType)}: ${why} has no run-time value yet`)
    } else if (size === null && !holdsParam(resolvedType)) {
      // (a type parameter's size is its instance's)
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
      } else if (joinedProblem(p)) {
        reject(p.type.span.start, joinedProblem(p) as string)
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
      // A parameter is a type, a number or a function: comptime T: type,
      // comptime n: u32, comptime hash: (T) -> u32.
      const kindOf = (p: AST.Field) =>
        isTypeParam(p) ? (/^[A-Z]/.test(p.ident ?? '') ? 'type' : null)
        : p.comptime && p.ident && this.namesIntegerType(p.type) ? 'value'
        : p.comptime && p.ident && /^[a-z_]/.test(p.ident) && p.type.kind === 'FuncType' ? 'func'
        : null
      if (decl.params.length === 0 || decl.params.some((p) => kindOf(p) === null) || decl.params.every((p) => kindOf(p) === 'func')) {
        reject(decl.span.start, `generic type '${decl.ident}' takes comptime type, integer and function parameters only, as (comptime n: u32, comptime T: type, comptime hash: (T) -> u32)`)
        continue
      }
      const names = new Set<string>()
      for (const p of decl.params) {
        const name = p.ident as string
        if (kindOf(p) === 'value') {
          const problem = this.comptimeParamProblem(p, decl.params)
          if (problem) reject(p.span.start, problem)
        } else if (kindOf(p) === 'func') {
          if (names.has(name)) reject(p.span.start, `parameter '${name}' is declared twice`)
          names.add(name)
        } else if (joinedProblem(p)) reject(p.type.span.start, joinedProblem(p) as string)
        else if (names.has(name)) reject(p.span.start, `type parameter '${name}' is declared twice`)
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
  // The functions an application of a generic type is given, by its
  // parameters' places, each checked against its parameter's type with the
  // type and value arguments in it: a function of a module (not a nested
  // function or a test's), which the type then names.
  // The module's declarations, for collectFuncEarly
  private moduleDecls: readonly AST.Declaration[] = []
  // The declarations collected before their turn (collectFuncEarly)
  private collectedEarly = new Set<AST.Declaration>()

  // A function of the module that a generic type is given, Box(u32, hash),
  // where the type is resolved before the module's functions are collected
  // (a type alias, a signature above the function): its declaration, or the
  // import that has it, is collected now. Its own types are declared by then.
  private collectFuncEarly(name: string): void {
    if (this.lookup(name)) return
    const declares = (decl: AST.Declaration): boolean => {
      if (decl.kind === 'FuncDecl') return decl.ident === name && !isGenericDecl(decl)
      if (decl.kind === 'ExportDecl') return decl.item.kind === 'FuncDecl' && declares(decl.item)
      if (decl.kind === 'ImportDecl') return decl.items.some((i) => i.item.kind === 'ImportFunc' && callableName(i) === name)
      return false
    }
    const decl = this.moduleDecls.find(declares)
    if (!decl || this.collectedEarly.has(decl)) return
    this.collectedEarly.add(decl)
    const scope = this.currentScope
    this.currentScope = this.moduleScope
    try {
      this.collectDeclaration(decl)
    } finally {
      this.currentScope = scope
    }
  }

  private typeFuncFuncs(name: string, params: readonly AST.Field[], args: readonly (ResolvedType | bigint | FuncArgAt)[], owner: CheckContext): (BrandFunc | undefined)[] | null {
    const bound = new Map<string, ResolvedType>()
    params.forEach((p, i) => {
      const a = args[i]
      if (a === undefined || isFuncArgAt(a)) return
      bound.set(p.ident as string, typeof a === 'bigint' ? comptimeInt(a) : a)
    })
    const out: (BrandFunc | undefined)[] = []
    for (const [i, p] of params.entries()) {
      const a = args[i]
      if (!isFuncArgAt(a)) {
        out.push(undefined)
        continue
      }
      const inCopy = BOUND_FUNC_ARGS.get(a.funcArg)
      if (!inCopy && a.funcArg.kind === 'IdentExpr') this.collectFuncEarly(a.funcArg.name)
      const value = inCopy ?? this.evalComptimeArg(name, p, a.funcArg, a.place.replace(/ of '.*'$/, ''), owner)
      if (value?.kind !== 'func') return null
      // (in a look at a generic's body, its function parameter stands for one)
      if (value.shown && !this.currentInstance?.probe) {
        this.error(a.funcArg.span.start, `${a.place} must be a function declared at module level: a generic type is given no nested function or function of a test`)
        return null
      }
      const wanted = owner.comptimeParamType(p, bound)
      if (!wanted) return null
      const written = a.funcArg.kind === 'IdentExpr' ? a.funcArg.name : value.name
      const message = `'${written}' is ${signatureText(value.type)}, but '${name}' needs ${p.ident}: ${signatureText(wanted)}`
      // A type the signatures name may be declared further down (`func
      // hash(x: A)` with `type A = u32` below): while the module's types are
      // being declared, they are compared once all of them are.
      if (this.signatureChecks) this.signatureChecks.push({ at: a.funcArg.span.start, wanted, given: value.type, message })
      else if (!sameSignature(wanted, value.type)) {
        this.error(a.funcArg.span.start, message)
        return null
      }
      const origin = this.originOf(value.name)
      out.push({ param: p.ident as string, shown: origin.name, type: value.type, origin })
    }
    return out
  }

  private typeFuncArgs(type: AST.TypeApply, params: readonly AST.Field[], owner: CheckContext): (ResolvedType | bigint | FuncArgAt)[] | null {
    const args: (ResolvedType | bigint | FuncArgAt)[] = []
    let ok = true
    type.args.forEach((arg, i) => {
      const param = params[i]
      const place = `argument ${i + 1} of '${type.name}'`
      // A function, found once the types it is checked against are known
      if (param && isTypeFuncFunc(param)) {
        if (arg.kind === 'ValueArg') args.push({ funcArg: arg.value, place })
        else {
          this.error(arg.span.start, `${place} must be the name of a function: ${param.ident} is a comptime function parameter`)
          ok = false
        }
        return
      }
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
    const value = this.evalComptimeExpr(arg.value)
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
    const written = typefunc && !problem
      ? this.typeFuncArgs(type, typefunc.decl.params, typefunc.owner)
      : type.args.map((a) => (a.kind === 'ValueArg' ? 0n : this.resolveType(a)))
    if (problem) this.error(at, problem)
    // Where the generic type's declaration has the error, that is all.
    if (problem || !typefunc || !written) return this.applicationFailed(typefunc?.owner)
    const params = typefunc.decl.params
    if (this.errorsReported > before) return this.applicationFailed(typefunc.owner)
    const funcs = this.typeFuncFuncs(name, params, written, typefunc.owner)
    if (!funcs) return this.applicationFailed(typefunc.owner)
    const args = written.map((a, i) => (isFuncArgAt(a) ? funcs[i] : a)) as (ResolvedType | bigint | BrandFunc)[]
    const vague = args.findIndex((a) => typeof a !== 'bigint' && !isBrandFunc(a) && !hasOwnType(a))
    if (vague >= 0) {
      this.error(type.args[vague].span.start, `type argument ${params[vague].ident} of '${name}' must be a concrete type`)
      return RECOVERY
    }
    for (const [i, p] of params.entries()) {
      const a = args[i]
      // (a type declared further down is checked once it is: a generic
      // type's body does nothing with its parameter but hold it)
      if (typeof a !== 'bigint' && !isBrandFunc(a) && isTypeParam(p) && unwrap(a).kind === 'forward_ref' && this.classChecks) {
        this.classChecks.push({ at: type.args[i]?.span.start ?? at, callee: name, param: p, type: a })
        continue
      }
      const problem = typeof a === 'bigint' || isBrandFunc(a) || !isTypeParam(p) || unresolved(a) || unwrap(a).kind === 'forward_ref' ? null : classProblem(name, p, a)
      if (problem) {
        this.error(type.args[i]?.span.start ?? at, problem)
        return RECOVERY
      }
    }

    const owner = typefunc.owner
    const argText = (a: ResolvedType | bigint | BrandFunc) => (typeof a === 'bigint' ? String(a) : isBrandFunc(a) ? a.shown : typeToString(a))
    const shown = `${name}(${args.map(argText).join(', ')})`
    const given = args.filter(isBrandFunc)
    const brand: Brand | undefined = given.length > 0 ? { key: given.map((f) => brandKeyOf(f)).join('|'), funcs: given } : undefined
    // While declarations are still being collected a type can hold a
    // reference to one declared further down. What is resolved then is not
    // kept: the same application resolves to the finished type later.
    const settled = owner.pendingTypeNames.size === 0 && this.pendingTypeNames.size === 0
    // By what the arguments are and by how they were written: Vec(Meters) and
    // Vec(u32) are one type, and each reads as it was written.
    const key = `${args.map((a) => (typeof a === 'bigint' ? String(a) : isBrandFunc(a) ? brandKeyOf(a) : canonicalKey(a))).join('|')} ${shown}`
    const cached = settled ? typefunc.cache.get(key) : undefined
    if (cached) {
      if (cached !== RECOVERY && !this.currentInstance) this.applied.set(shown, cached)
      return cached
    }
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
    const bound = new Map(params.flatMap((p, i): [string, ResolvedType][] => {
      const a = args[i]
      return isBrandFunc(a) ? [] : [[p.ident as string, typeof a === 'bigint' ? comptimeInt(a) : a]]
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
    if (brand) resolved.brand = brand
    applicationOf.set(resolved, { generic: typefunc, args })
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
    const held = args.map((a) => (typeof a === 'bigint' ? comptimeInt(a) : isBrandFunc(a) ? a.type : a))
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
    if (settled && !this.currentInstance) this.applied.set(shown, resolved)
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
    // A comptime function parameter is written in either form, but where a
    // generic type of a parameter is given it, Set(K, hash, eq): it is then
    // found, with the type parameters, from that argument's type.
    const fromTypes = typeGivenFuncs(params)
    const runtimeCount = params.length - inferable.length - fromTypes.length
    if (!explicit && expr.args.length !== runtimeCount) {
      // A generic with comptime function parameters only has the one form.
      const receiver = this.receivers.has(expr) && runtimeCount > 0 ? 1 : 0
      const between = inferable.length === 0 ? ', ' : `, or ${params.length - receiver} with ${comptimeArgsText(typeParams.length, valueParams.length, 'its')} written; `
      return fail(expr.span.start, `'${name}' expects ${this.counted(expr, runtimeCount, expr.args.length, between)}`)
    }
    const pairs: { param: AST.Field; arg: AST.Expr; index: number }[] = []
    for (const param of params) {
      if ((isInferable(param) || fromTypes.includes(param)) && !explicit) continue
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
    // Where a function found through an argument's type is checked: that argument
    const foundIn = new Map<AST.Field, AST.Expr>()
    if (explicit) {
      for (const { param, arg, index } of pairs) {
        if (!isInferable(param)) continue
        const value = this.evalComptimeArg(name, param, arg, this.place(expr, index), sym.owner)
        if (value?.kind === 'type') bound.set(param.ident as string, value.type)
        else if (value?.kind === 'int') bound.set(param.ident as string, comptimeInt(value.value))
        else return fail()
      }
    } else {
      // A function a generic type of an argument was given: it decides type
      // parameters as a function written for the parameter does.
      for (const param of fromTypes) {
        const fn = param.ident as string
        let given: BrandFunc | undefined
        for (const { param: p, arg } of pairs) {
          if (p.comptime || !funcInApply(p.type, fn)) continue
          const reported = this.errorsReported
          const type = this.peek(arg)
          if (unresolved(type) || this.errorsReported > reported) return fail()
          given = givenFuncOf(p.type, type, fn, (typeName) => {
            const found = sym.owner.typeFuncNamed(typeName)
            return found?.kind === 'typefunc' ? found.decl.params : undefined
          })
          if (given) {
            foundIn.set(param, arg)
            break
          }
        }
        if (!given) {
          const applied = pairs.map(({ param: p }) => (p.comptime ? undefined : applyGiven(p.type, fn))).find((a) => a)
          return fail(
            expr.span.start,
            `cannot infer ${fn} for '${name}': no argument is a ${applied ? typeText(applied) : 'type'} made with a function for it; write the comptime arguments`,
          )
        }
        funcs.set(param, { kind: 'func', name: this.nameOfOrigin(given.origin as { ctx: CheckContext; name: string }), type: given.type })
      }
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

    // A type argument is of the classes its parameter declares (8.3)
    for (const p of params) {
      const problem = isTypeParam(p) ? classProblem(name, p, bound.get(p.ident as string) as ResolvedType) : null
      if (problem) return fail(expr.span.start, problem)
    }

    // A function given for a comptime parameter has to be of the type the
    // parameter declares, now that its type parameters are known: one
    // written, and one found through an argument's type, said at that argument.
    for (const { param, arg } of [...pairs, ...[...foundIn].map(([param, arg]) => ({ param, arg }))]) {
      const given = funcs.get(param)
      if (!given) continue
      const wanted = sym.owner.comptimeParamType(param, bound)
      if (!wanted) return fail()
      if (!sameSignature(wanted, given.type)) {
        const written = arg.kind === 'IdentExpr' && !foundIn.has(param) ? arg.name : given.name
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
    // (an argument may have decided a type parameter: no typed site)
    for (const { param, arg, index } of pairs) {
      if (param.comptime) continue
      if (!explicit && (!param.type || namesParameterOf(param.type, sym.decl))) this.noBounds.add(ungrouped(arg))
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
    const match = (pattern: AST.Type, actual: ResolvedType, into: Map<string, ResolvedType>) =>
      matchType(pattern, actual, typeParams, into, expand)
    // The functions found through the types of arguments (typeGivenFuncs)
    for (const [param, given] of funcs) {
      if (pairs.some((p) => p.param === param) || !mentions(param.type, typeParams)) continue
      match(param.type, given.type, bound)
      typed.push(param)
    }
    for (const { param, arg, index } of pairs) {
      if (!mentions(param.type, typeParams)) continue
      // The signature of a function given for a comptime parameter decides
      // like any argument's type. Nothing of it is a value the call holds.
      const given = funcs.get(param)
      if (given) {
        match(param.type, given.type, bound)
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
      const argument = asTypeArgument(arg, type)
      if (hasOwnType(type)) {
        match(param.type, argument, bound)
        typed.push(param)
      } else {
        // The typed parts of an argument decide as a typed argument does:
        // keep((i, 1)) with i a u32 gives T = u32. The literals in it
        // decide nothing (see matchType).
        match(param.type, argument, bound)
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
    for (const u of untyped) match(u.param.type, asTypeArgument(u.arg, this.concretize(u.type)), guess)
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
  // remembered as failed (see `methodCalls`): its error is yet to be reported.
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
      const constant = this.typeApplied(arg) ? null : this.evalComptimeExpr(arg)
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
      this.recordReference(arg.name, arg.span.start)
      // A function declared in a body, or in a test, is no comptime
      // argument: what it uses of the function around it has no place in
      // an instance. A comptime parameter passed on is the function it was
      // given, and how it is shown. A function a test imports from the host
      // is called by the name its test gives it, which is also its name in
      // the instance's key (N37). One a test imports from another module is
      // that module's function, as a module's import is: every name of one
      // function makes one instance (8.4).
      if (target.nested) {
        const where = target.nested.parent.kind === 'TestDecl' ? 'a test' : 'a function'
        this.error(arg.span.start, `${place} of '${callee}' must be a function declared at module level: '${arg.name}' is declared in ${where}`)
        return null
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
      return { kind: 'func', name: target.alias ?? arg.name, type: target.type, shown: target.shown }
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
    const owner = sym.owner
    const existing = sym.instances.get(key)
    if (existing) {
      this.settling?.asks.add(existing)
      if (existing.retracted) {
        // (asked for again: it is the program's after all, unless what asks
        // is again a check with other types, which settles it as it settles
        // what it makes)
        if (existing.retracted.queued) owner.instanceQueue.push(existing)
        existing.retracted = undefined
        this.firstInstance(existing)
        this.settling?.made.add(existing)
      }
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
    decl.ident = instanceName(of.ident as string, key, (name) => owner.moduleScope.symbols.has(name))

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
      requests: [],
      askedBy: { module: false, program: false, tests: new Set() },
    }
    requester?.requests.push(inst)
    if (!requester) {
      this.asked.set(inst, { at, told: false })
      this.askedFor(inst)
    }
    sym.instances.set(key, inst)
    owner.instances.push(inst)
    this.settling?.asks.add(inst)
    this.settling?.made.add(inst)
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

  // The instances asked for in this check of a body whose variables' types
  // are being solved, and those its checks made (settlingTypes); held in an
  // object, which a look does not take back
  private settling: { asks: Set<Instance>; made: Set<Instance> } | null = null
  // The type of each name bound, by its offset, with the functions its
  // types are given (`types` keeps it with none), and the scope it is bound
  // in: what the names a hint writes are there (writtenTypes)
  private readonly bound = new Map<number, { type: ResolvedType; scope: Scope }>()
  // The applications of generic types this module writes, its own or
  // imported, by how they read (Box(Local)): what each name means here. (An
  // instance's, Box(Secret) of the module that asked, names its types.)
  private readonly applied = new Map<string, ResolvedType>()
  // Each type the module declares that is or holds an application of a
  // generic type given functions (type Hashed = Box(u32, hash)), as
  // declared: its symbol's type, resolved to its structure, drops them
  private readonly brandedTypes = new Map<string, ResolvedType>()

  // TypeCheckResult.written
  private writtenAll: Map<number, string | null> | undefined
  writtenAt(at: number): string | null | undefined {
    this.writtenAll ??= this.writtenTypes()
    return this.writtenAll.get(at)
  }

  private writtenTypes(): Map<number, string | null> {
    const symbols = [...this.moduleScope.symbols]
    const types = symbols.flatMap(([name, s]): [string, ResolvedType][] => (s.kind === 'type' ? [[name, this.brandedTypes.get(name) ?? s.type]] : []))
    // An application of a generic type, by the names this module has for
    // the generic type, the functions given and the types given. One given
    // a function the scope hides, or of a generic it has no name for, has no
    // name there: written out, it would be another type, so nothing is.
    const generics = new Map(symbols.flatMap(([name, s]): [Symbol, string][] => (s.kind === 'typefunc' ? [[s, name]] : [])))
    let hides = new Set<string>()
    let unnamed = false
    const application = (type: ResolvedType, write: (type: ResolvedType) => string): string | null => {
      const app = applicationOf.get(type)
      const name = app && generics.get(app.generic)
      const args = app && name ? app.args.map((a) => (typeof a === 'bigint' ? String(a) : isBrandFunc(a) ? (this.moduleScope.symbols.get(a.shown)?.kind === 'func' && !hides.has(a.shown) ? a.shown : null) : write(a))) : []
      if (app && name && args.every((a) => a !== null)) return `${name}(${args.join(', ')})`
      unnamed ||= !!brandOf(type)
      return null
    }
    // (the names of the module a name of the scope at the binding hides,
    // declared before it)
    const candidates = [...this.localNames].filter((n) => this.moduleScope.symbols.has(n))
    const hidden = (at: number, scope: Scope | null) => {
      const found = new Set<string>()
      for (; scope && scope !== this.moduleScope; scope = scope.parent) {
        for (const n of candidates) {
          const sym = scope.symbols.get(n)
          if (sym && (this.declaredAt.get(sym) ?? 0) <= at) found.add(n)
        }
      }
      return found
    }
    const writers = new Map<string, (type: ResolvedType) => string>()
    const writerHiding = (names: Set<string>) => {
      const key = [...names].sort().join()
      const made = writers.get(key) ?? writer({ types, applied: [...this.applied].filter(([shown]) => !shown.split(/\W+/).some((n) => names.has(n))), application })
      writers.set(key, made)
      return made
    }
    // (as `types` has it, finished, but with the functions it is given)
    const written = new Map<number, string | null>()
    for (const [key, type] of this.types) {
      const [at, kind] = key.split(':')
      if ((kind !== 'IdentPattern' && kind !== 'Binding') || Number(at) >= INSTANCE_STRIDE) continue
      const bound = this.bound.get(Number(at))
      hides = hidden(Number(at), bound?.scope ?? null)
      unnamed = false
      const text = isRefusedType(type) ? null : writerHiding(hides)(bound && holdsBrand(bound.type) ? bound.type : type)
      written.set(Number(at), unnamed ? null : text)
    }
    return written
  }

  // An instance a check of a body made, with types its variables did not
  // settle on, which the body's final check did not ask for: no instance of
  // the program, and the editor's tables are filled from another
  private retract(inst: Instance): void {
    const queue = inst.owner.instanceQueue
    const at = queue.indexOf(inst)
    if (at >= 0) queue.splice(at, 1)
    inst.retracted = { queued: at >= 0 }
    inst.askedBy = { module: false, program: false, tests: new Set() }
    this.asked.delete(inst)
    const requester = this.currentInstance
    if (requester) requester.requests = requester.requests.filter((r) => r !== inst)
    if (inst.first) {
      inst.first = false
      this.firstInstance(inst)
    }
  }

  // The first instance of a generic that is not retracted is its first
  private firstInstance(inst: Instance): void {
    const live = inst.owner.instances.filter((i) => i.of === inst.of && !i.retracted)
    if (live.some((i) => i.first)) return
    if (live[0]) live[0].first = true
  }

  // An instance asked for by this module's code, outside an instance's
  // body: by a test of it, or by the module's own code
  private askedFor(inst: Instance): void {
    if (this.openTests.length > 0) inst.askedBy.tests.add(this.filePath ?? '')
    else {
      inst.askedBy.module = true
      if (this.inProgram) inst.askedBy.program = true
    }
  }

  // The name this module's code calls a function of `from` by, where the
  // function was given for a comptime parameter of one of this module's
  // generics. A function of this module, also one that came back through
  // other modules, is called by its own name; any other by its name and its
  // module's (ascending@main), which is what tells instances for two
  // modules' functions of one name apart.
  // The name this module knows a function by, from where it is declared
  nameOfOrigin(origin: { ctx: CheckContext; name: string }): string {
    const alias = this.externName(origin)
    if (origin.ctx !== this) this.externs.set(alias, { module: origin.ctx.filePath as string, name: origin.name })
    return alias
  }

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
      const sym: Symbol = { kind: 'func', type: value.type, alias: value.name, shown: value.shown }
      scope.symbols.set(name, sym)
      // For the editor: the parameter is defined at its name, which stands
      // after the `comptime` its span starts with.
      if (param.identSpan) this.recordDefinition(name, inst.index * INSTANCE_STRIDE + param.identSpan.start, sym)
    })
  }

  // Inside an instance a value parameter's name, where it is read, is already
  // its number (bindTypes). The name is still declared, as a def of the
  // number beside the parameters, so that the rules about names see it: a
  // `let`, a loop or an if let cannot bind it again, and it cannot be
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
      this.onlyNames(() => this.attempt(null, () => this.probe(sym.decl, index)))
    }
    return looked
  }

  private probe(of: AST.FuncDecl, index: number, value = 1n): void {
    const comptimeParams = genericParams(of).filter((p) => p.comptime)
    const params = new Map(comptimeParams.filter(isTypeParam).map((p) => [p.ident as string, paramType(p, of)]))
    const typeParams = new Map<string, Symbol>([...params].map(([name, type]) => [name, { kind: 'type', type, unique: false }]))
    // A function parameter's type may name a value parameter, (*[n]u8) -> u8:
    // the sample number there too
    // Each value parameter has a sample of its own (sampleOf)
    const valueParams = comptimeParams.filter((p) => !isTypeParam(p))
    for (const [j, p] of valueParams.entries()) {
      if (p.ident && /^[a-z]/.test(p.ident)) {
        const n: ComptimeValue = { kind: 'int', value: sampleOf(value, j) }
        typeParams.set(p.ident, { kind: 'def', type: comptimeInt(n.value), value: n, valueParam: true })
      }
    }
    const outer = this.currentScope
    this.currentScope = { parent: this.moduleScope, symbols: typeParams }
    let held: ComptimeValue[]
    this.probingParams = true
    try {
      held = comptimeParams.map((p): ComptimeValue => {
        if (isTypeParam(p)) return { kind: 'type', type: params.get(p.ident as string) as ResolvedType }
        const type = this.resolveType(p.type)
        const fn = unwrap(type)
        if (fn.kind === 'func') return { kind: 'func', name: p.ident as string, type: fn, shown: p.ident ?? undefined }
        return { kind: 'int', value: sampleOf(value, valueParams.indexOf(p)) }
      })
    } finally {
      this.currentScope = outer
      this.probingParams = false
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
      requests: [],
      askedBy: { module: false, program: false, tests: new Set() },
      probe: true,
    }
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
  // With `weak`, the look is a round of a body's check (settleRounds): the
  // marks it leaves in WeakMaps and WeakSets (an error said once) are taken
  // back too, as the body's last check says them again, and what it writes
  // over (a name's symbol, made again) is no change.
  private onlyNames(look: () => void, names = true, weak = false): void {
    type Weak = WeakMap<object, unknown> | WeakSet<object>
    const weakTables: { table: Weak; added: object[]; own?: PropertyDescriptor }[] = []
    // What names are, kept; and the scratch of one application of a generic
    // type, cleared at the next (applyMade), which nothing reads after it
    const kept = new Set<unknown>(names ? [this.references, this.symbolRefs, this.fieldDecls, this.firstUses, this.varFrames, this.applyMade, this.fieldUses] : [this.applyMade])
    // A body checked again keeps the instances it asked for, which their
    // generics hold too (sym.instances): the next check finds them there
    if (weak) for (const table of [this.instances, this.instanceQueue, this.asked]) kept.add(table)
    type Table = Map<unknown, unknown> | Set<unknown> | unknown[]
    // Each Map and Set notes the keys the look adds to it, which are taken
    // out after it: as many as it added, not as many as the table holds.
    const tables: { name: string; table: Table; size: number; added: unknown[]; before?: unknown[]; own?: PropertyDescriptor }[] = []
    const entries = (table: Table): unknown[] => (Array.isArray(table) ? [...table] : [...table.entries()].flat())
    for (const [name, value] of Object.entries(this)) {
      if (kept.has(value)) continue
      if (weak && (value instanceof WeakMap || value instanceof WeakSet)) {
        const added: object[] = []
        const method = value instanceof WeakMap ? 'set' : 'add'
        const own = Object.getOwnPropertyDescriptor(value, method)
        const original = ((value as unknown as Record<string, (...args: unknown[]) => unknown>)[method]).bind(value)
        ;(value as unknown as Record<string, unknown>)[method] = (key: object, v?: unknown) => {
          if (!value.has(key)) added.push(key)
          return original(key, v)
        }
        weakTables.push({ table: value, added, own })
        continue
      }
      if (!(value instanceof Map || value instanceof Set || Array.isArray(value))) continue
      const added: unknown[] = []
      // A look inside a look: the outer one notes what this one adds too
      const own = value instanceof Map ? Object.getOwnPropertyDescriptor(value, 'set') : value instanceof Set ? Object.getOwnPropertyDescriptor(value, 'add') : undefined
      if (value instanceof Map) {
        const set = (value.set as (key: unknown, v: unknown) => typeof value).bind(value)
        value.set = (key: unknown, v: unknown) => {
          if (!value.has(key)) added.push(key)
          return set(key, v)
        }
      } else if (value instanceof Set) {
        const add = (value.add as (key: unknown) => typeof value).bind(value)
        value.add = (key: unknown) => {
          if (!value.has(key)) added.push(key)
          return add(key)
        }
      }
      const size = Array.isArray(value) ? value.length : value.size
      tables.push({ name, table: value, size, added, own, ...(lookChecks.appendOnly && !weak ? { before: entries(value) } : {}) })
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
      for (const { table, added, own } of weakTables) {
        const method = table instanceof WeakMap ? 'set' : 'add'
        if (own) Object.defineProperty(table, method, own)
        else delete (table as unknown as Record<string, unknown>)[method]
        for (const key of added) table.delete(key)
      }
      for (const { name, table, size, added, before, own } of tables) {
        const method = table instanceof Map ? 'set' : 'add'
        if (!Array.isArray(table)) {
          if (own) Object.defineProperty(table, method, own)
          else delete (table as { set?: unknown; add?: unknown })[method]
        }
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

  // A look that keeps nothing of what it did
  private withoutNames(look: () => void): void {
    this.onlyNames(look, false)
  }

  // The generics probeGenerics has looked at
  private probed = new Set<AST.FuncDecl>()

  // The generics whose body was refused where it is declared
  private refusedBodies = new Map<AST.FuncDecl, Set<number>>()

  // A generic's body is checked once, where it is declared, for every type
  // it could be given (reference 8.3): each type parameter is a type of its
  // own (ParamRT), which has what its classes give it and nothing more, and
  // each comptime function parameter a function of its type. Its errors are
  // said at the generic's own offsets, without an instance; an instance
  // then says only what depends on its arguments (a range, a length).
  // A value parameter stands for a number: the body is checked for two, 1
  // and 2, and an error is said only where both have it, so that what a
  // length decides is left to the instances. The check is a look: nothing
  // it does but its errors is kept.
  private checkGenericBody(of: AST.FuncDecl): void {
    if (of.span.end >= INSTANCE_STRIDE) return
    const valued = genericParams(of).some((p) => p.comptime && isValueParam(p))
    const errorsOf = (value: bigint): TypeError[] => {
      this.probed.add(of)
      const index = MAX_INSTANCES - this.probed.size - this.bodyChecks++
      if (index <= this.instances.length + 1) return []
      const from = this.errors.length
      this.bodyCheckFrom = from
      this.probeSample = value
      let found: TypeError[] = []
      const outer = sampledLook
      sampledLook = valued || sizesSampled(of)
      try {
        this.withoutNames(() => {
          this.probe(of, index, value)
          found = this.errors.slice(from)
        })
      } finally {
        sampledLook = outer
      }
      this.probed.delete(of)
      return found
    }
    this.sampledSize = false
    let errors = errorsOf(1n)
    // Where a value parameter or the size of a type parameter is among the
    // numbers, the check gives it sample numbers, and an error is the
    // declaration's only where each sample has it: what one number decides
    // (a length, a range, an index proven by a length, comptime arithmetic)
    // is the instance's.
    const sampled = valued || this.sampledSize
    // ... so the declaration says only what no number decides: a name, a
    // class, what a parameter may be
    // (and in which no length or constant a sample may have made is shown)
    // An error that shows no number at all is no number's either.
    if (sampled) errors = errors.filter((e) => !numbersError(e.message) && !/\[\d|\bint\(|\bfloat\(/.test(e.message) && (NO_NUMBERS_ERRORS.some((r) => r.test(e.message)) || !/(?<![\w.])\d/.test(e.message.replace(/^(argument \d+|receiver): /, ''))))
    for (const value of SAMPLES) {
      if (!sampled || errors.length === 0) break
      const again = errorsOf(value)
      errors = errors.filter((e) => again.some((f) => f.offset === e.offset && f.message === e.message))
    }
    if (errors.length === 0) return
    this.refusedBodies.set(of, new Set(errors.map((e) => e.offset)))
    for (const error of errors) this.error(error.offset, error.message, error.notes)
  }

  // Where the errors of the declaration check being made start
  private bodyCheckFrom = 0

  // The sample number the declaration check gives a comptime value
  // parameter, and the size of a type parameter, and whether that size
  // was used
  private probeSample = 1n
  // Whether the declaration check resolves its function parameters' types
  private probingParams = false
  private sampledSize = false

  // How many declaration checks were made, each at offsets of its own
  private bodyChecks = 0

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
    // Its body is checked once, for every type it could be given
    const sym = decl.ident ? this.moduleScope.symbols.get(decl.ident) : undefined
    if (sym?.kind === 'generic' && sym.decl === decl && sym.valid && sym.owner === this) this.checkGenericBody(decl)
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
      // Whether a call means the function of the name, or a member of its
      // receiver, is known only in an instance: it counts as a use until the
      // instances say what they call (see settleGuesses).
      this.recordReference(name, offset)
      const def = this.symbolDefOffsets.get(name)
      if (called && def !== undefined) this.guessedCalls.push({ generic: decl, def, use: offset })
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
  // its hand-written twin would differ in every address.
  private placeInstanceLiterals(): void {
    const own = this.pendingLiterals.filter((lit) => lit.id < INSTANCE_STRIDE)
    if (own.length === this.pendingLiterals.length) return
    const ofInstance = (inst: Instance) => {
      const base = inst.index * INSTANCE_STRIDE
      return this.pendingLiterals.filter((lit) => lit.id >= base && lit.id < base + INSTANCE_STRIDE)
    }
    const placed: { at: number; literals: PendingLiteral[] }[] = []
    for (const [generic, at] of this.literalSlots) {
      const instances = this.instances.filter((inst) => inst.of === generic).sort((a, b) => (a.name < b.name ? -1 : 1))
      placed.push({ at, literals: instances.flatMap(ofInstance) })
    }
    // Slots were noted in source order: filling the last one first leaves the
    // positions of the earlier ones as they were noted.
    for (const { at, literals } of placed.reverse()) own.splice(at, 0, ...literals)
    this.pendingLiterals = own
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
  private captureSets(decl: AST.FuncDecl): CaptureSets {
    return this.orderCaptures(this.captureUses(decl))
  }

  // What a nested function's body uses by itself (see captureSets): the
  // variables it names and assigns, and the capture sets of the functions
  // declared before it that it calls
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
  // functions it calls capture and write. In order: the variables of its own
  // functions, outer first and each in the order its text declares them.
  private orderCaptures(uses: CaptureUses): CaptureSets {
    const used = new Map(uses.used)
    const written = new Set(uses.written)
    for (const sets of uses.called) {
      for (const v of sets.captures) if (!used.has(v.id)) used.set(v.id, v)
      for (const v of sets.writes) written.add(v.id)
    }
    const key = (v: CapturedVar): [number, number] => {
      const info = this.varById.get(v.id)
      return info ? [info.frame.depth, info.at] : [Number.MAX_SAFE_INTEGER, 0]
    }
    const keyed = [...used.values()].map((v) => ({ v, k: key(v) }))
    keyed.sort((a, b) => a.k[0] - b.k[0] || a.k[1] - b.k[1])
    const captures = keyed.map(({ v }) => v)
    return { captures, writes: captures.filter((v) => written.has(v.id)) }
  }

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
  private declareNested(decl: AST.FuncDecl): NestedFunc {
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
    // What it captures is computed before its name is seen: a call of
    // itself adds nothing to it.
    const sets = this.captureSets(decl)
    const nested: NestedFunc = {
      decl, name, path: `${frame.path}.${name}`, shown: `${frame.shownPath}.${name}`, type,
      captures: sets.captures, writes: sets.writes, parent: frame.owner, nameAt, sym,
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
  private checkNestedDecl(decl: AST.FuncDecl | AST.TypeFuncDecl, capturesNothing?: (nested: NestedFunc) => void): void {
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
    // A nested function declares none of its own: it is declared beside it
    // instead, in the function or test around it.
    const inside = this.frame?.nested
    if (inside) {
      const around = this.frame?.parent?.kind === 'test' ? 'the test' : 'the function'
      this.error(this.funcNameAt(decl), `a nested function cannot declare a function: declare '${decl.ident}' before '${inside.name}', in ${around} around it`)
      // Known by name all the same, so that its calls say nothing more.
      if (!this.lookup(decl.ident)) this.currentScope.symbols.set(decl.ident, { kind: 'func', type: this.resolveSignature(decl.signature) })
      return
    }
    // Each is declared where it stands, and seen from there to the end of
    // its block: it calls itself and those declared before it (N5).
    const nested = this.declareNested(decl)
    capturesNothing?.(nested)
    this.checkFuncBody(nested.decl, nested)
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
      if (n.kind === 'PatternAssign') return setPatternNames((node as AST.PatternAssign).pattern).some((p) => p.name === name)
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
        ? `'${name}' is used before its declaration: a nested function is seen from its declaration to the end of its block, so it calls itself and those declared before it`
        : `'${name}' is seen only in the block it is declared in`
    }
    for (let child = this.frame, f = child?.parent ?? null; child && f; child = f, f = f.parent) {
      const decl = child.nested?.decl
      if (decl === undefined) continue
      if ((this.ownNames(f).get(name) ?? []).some((e) => e.func === null && e.at > decl.span.start)) {
        return `'${name}' is declared after '${decl.ident}': a nested function uses only the variables declared before it`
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
      // Not a name that could have been meant: an instance's, another
      // module's function an instance calls, or one the code being checked
      // cannot see. An
      // import that cannot be called is named as the import writes it, not
      // by the % the checker knows it by (callableName).
      if (known.includes('<') || known.includes('@') || !this.lookup(known) || !meant(sym, known)) continue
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
    // An instance of a generic whose body was refused where it is declared
    // says nothing more: its errors are the body's, said there.
    const of = offset >= INSTANCE_STRIDE ? this.instances[Math.floor(offset / INSTANCE_STRIDE) - 1]?.of : undefined
    const refused = of && this.refusedBodies.get(of)
    if (refused && (!numbersError(message) || refused.has(offset % INSTANCE_STRIDE))) return
    const error = this.atSource(offset, message, notes)
    // One error for one mistake, also where a name nothing declares is met
    // again once a name like it is declared, and a hint comes with it.
    const said = withoutHint(error.message)
    if (!this.errors.some((e) => e.offset === error.offset && withoutHint(e.message) === said)) {
      this.errors.push(error)
      const undo = () => {
        const at = this.errors.indexOf(error)
        if (at >= 0) this.errors.splice(at, 1)
      }
      marked(undo)
      // (a declaration check that gives value parameters samples keeps no
      // error of another module either: its numbers are no program's)
      if (sampledLook) probeMade(undo)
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
    if (local?.kind === 'local' || local?.kind === 'param') this.localNames.add(name)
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
      // A call in a generic's body may mean a function in one instance and
      // a member in the next: the use is the one the first instance means,
      // as everything else in the body is shown.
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
  'sqrt', 'ceil', 'floor', 'trunc', 'nearest', 'copysign',
  'min', 'max', 'abs',
  'clz', 'ctz', 'popcnt',
  'sizeof', 'mul_hi', 'nullable', 'cstr_len', 'cstr', 'view',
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

// The numbers the declaration check of a generic gives a value parameter
// and a type parameter's size, after 1 (checkGenericBody)
const SAMPLES = [2n, 3n, 5n, 8n, 64n, 1000n]

// Whether an error is one of what numbers decide (8.3): a length, a range,
// an index a length proves, comptime arithmetic. Where a value parameter or
// a type parameter's size is among the numbers, such an error is its
// instance's, never the declaration's (checkGenericBody); an instance of a
// body refused where it is declared says it still. Each is told by how its
// message starts.
const NUMBERS_ERRORS = [
  /^index -?\d+ out of bounds/,
  /^range -?\d+\.\.-?\d+ is out of bounds/,
  /^array length /,
  /^array \[/,
  /^repeat count /,
  /^a range of \d+ /,
  /^runtime index /,
  /^index .* requires 'if let' or '\?\?'/,
  /^integer '[/%]=?' by zero/,
  /divides by zero$/,
  /^type .* is too large: \d+ bytes/,
  /^(argument \d+: |receiver: )?cannot assign (int|float)\(/,
]
// What the declaration check of a generic with a value parameter, or that
// takes a type parameter's size, says: what no number decides
const NO_NUMBERS_ERRORS = [
  /^unknown (identifier|type|function)/,
  /^no (function|field) '/,
  / needs \w+ to be (num|int|float|eq|ord)\b/,
  /^'[^']+' needs \w+: /,
  /comptime (value|function) parameter/,
  /is already declared/,
  /expecte(d|s) \d+ arguments?/,
  /is not a struct or tuple type: it has no constructor/,
  /^cannot make \w+ optional/,
  /a value of the type parameter/,
  /^operand of '.' must be bool, not \w+$/,
  /^(argument \d+: |receiver: )?cannot assign /,
  /^shift count must be an integer/,
  /a type parameter casts to and from a number/,
  /^a type parameter names one class/,
  /^no type is both/,
]

// A division of a value of a type parameter by the constant 0
function byZero(op: string, param: ParamRT, divisors: { value: bigint; type?: ResolvedType }[]): string {
  const numbers = classNumbers(param.class) ?? []
  if (numbers.every(isInteger) && divisors.every((d) => d.value === 0n)) return `integer '${op}' by zero: it always traps`
  const zero = divisors.find((d) => d.value === 0n)?.type
  return `integer '${op}' by zero: it traps where ${param.name} is ${zero ? typeToString(zero) : 'an integer type, such as i8'}`
}

function numbersError(message: string): boolean {
  return NUMBERS_ERRORS.some((r) => r.test(message))
}

// The sample a value parameter is given, the j-th of its generic: apart
// from the others' (a - b is no sample 0)
function sampleOf(sample: bigint, j: number): bigint {
  return sample * BigInt(j + 1) + BigInt(j * 7)
}

// Whether a generic takes the size of a type that holds a type parameter
// of its own, which its declaration check gives a sample
function sizesSampled(of: AST.FuncDecl): boolean {
  const types = new Set(genericParams(of).filter((p) => p.comptime && isTypeParam(p)).map((p) => p.ident as string))
  let found = false
  const visit = (n: unknown, inSizeof: boolean): void => {
    if (found || n === null || typeof n !== 'object' || n instanceof Uint8Array) return
    if (Array.isArray(n)) {
      for (const x of n) visit(x, inSizeof)
      return
    }
    const k = n as { kind?: string; name?: string }
    if (inSizeof && k.kind === 'TypeRef' && k.name && types.has(k.name)) found = true
    const into = inSizeof || k.kind === 'SizeofExpr'
    for (const v of Object.values(n)) visit(v, into)
  }
  visit(of, false)
  return found
}

// A number type of the sample size given, for a type parameter's size in
// the declaration check
function sampleType(sample: bigint): ResolvedType {
  return primitive(sample === 1n ? 'u8' : sample === 2n ? 'u16' : sample === 3n ? 'u32' : 'u64')
}

// A type with each type parameter in it replaced, where it holds one by
// value or in an array (null for anything else)
function withParamsAs(type: ResolvedType, by: ResolvedType, depth = 0): ResolvedType {
  if (depth > 32) return type
  const t = unwrap(type)
  if (t.kind === 'param') return by
  if (t.kind === 'array') return { ...t, element: withParamsAs(t.element, by, depth + 1) }
  if (t.kind === 'tuple') return { ...t, fields: t.fields.map((f) => ({ ...f, type: withParamsAs(f.type, by, depth + 1) })) }
  return type
}

function genericParams(decl: AST.FuncDecl): AST.Field[] {
  return (decl.signature.input as AST.CompositeType).fields
}

// The generic type that a type a parameter writes gives this comptime
// function parameter, Set(K, hash, eq) in *mut Set(K, hash, eq)
function applyGiven(type: AST.Type, name: string): AST.TypeApply | undefined {
  if (type.kind === 'TypeApply') return type.args.some((a) => a.kind === 'ValueArg' && a.value.kind === 'IdentExpr' && a.value.name === name) ? type : undefined
  if (type.kind === 'PointerType') return applyGiven(type.pointee, name)
  if (type.kind === 'OptionalType') return applyGiven(type.type, name)
  if (type.kind === 'IndexedType') return applyGiven(type.element, name)
  if (type.kind === 'CompositeType') {
    for (const f of type.fields) {
      const found = applyGiven(f.type, name)
      if (found) return found
    }
  }
  return undefined
}
const funcInApply = (type: AST.Type, name: string): boolean => applyGiven(type, name) !== undefined

// The comptime function parameters of a generic that a generic type of
// another parameter is given (see inferGenericCall)
function typeGivenFuncs(params: readonly AST.Field[]): AST.Field[] {
  return params.filter((p) => p.comptime && !isInferable(p) && params.some((q) => !q.comptime && funcInApply(q.type, p.ident as string)))
}

// The function the type of an argument was given where the parameter's type
// writes this comptime function parameter
function givenFuncOf(pattern: AST.Type, actual: ResolvedType, name: string, paramsOf: (typeName: string) => readonly AST.Field[] | undefined): BrandFunc | undefined {
  const next = (p: AST.Type, a: ResolvedType | undefined) => (a ? givenFuncOf(p, a, name, paramsOf) : undefined)
  const u = unwrap(actual)
  switch (pattern.kind) {
    // ?T makes what it is given optional, a branded name too (optionalOf)
    case 'OptionalType':
      return next(pattern.type, actual)
    case 'PointerType':
      return u.kind === 'pointer' ? next(pattern.pointee, u.pointee) : undefined
    case 'IndexedType': {
      if (u.kind === 'slice' || u.kind === 'array') return next(pattern.element, u.element)
      const many = u.kind === 'pointer' ? unwrap(u.pointee) : u
      return many.kind === 'array' ? next(pattern.element, many.element) : undefined
    }
    case 'CompositeType': {
      const inner = ungroupedType(pattern)
      if (inner !== pattern) return next(inner, actual)
      if (u.kind !== 'tuple') return undefined
      for (const [i, f] of pattern.fields.entries()) {
        if (!applyGiven(f.type, name)) continue
        const found = next(f.type, u.fields[i]?.type)
        if (found) return found
      }
      return undefined
    }
  }
  if (pattern.kind !== 'TypeApply') return undefined
  const brand = brandOf(actual)
  const at = pattern.args.findIndex((a) => a.kind === 'ValueArg' && a.value.kind === 'IdentExpr' && a.value.name === name)
  const param = paramsOf(pattern.name)?.[at]?.ident
  if (!brand || !param) return undefined
  return brand.funcs.find((f) => f.param === param)
}

// A function parameter of a generic type, comptime hash: (K) -> u32
function isTypeFuncFunc(param: AST.Field): boolean {
  return param.comptime === true && param.type.kind === 'FuncType'
}

// A function written for one, to be found once the types are (applyTypeFunc)
type FuncArgAt = { funcArg: AST.Expr; place: string }
function isFuncArgAt(a: unknown): a is FuncArgAt {
  return typeof a === 'object' && a !== null && 'funcArg' in a
}
function isBrandFunc(a: unknown): a is BrandFunc {
  return typeof a === 'object' && a !== null && 'origin' in a && 'param' in a
}

// A function given to a generic type, program-wide: its module and its name
// there
function brandKeyOf(f: BrandFunc): string {
  const origin = f.origin as { ctx: CheckContext; name: string }
  return `${origin.ctx.filePath ?? ''}:${origin.name}`
}

// The type a type parameter is in its generic's body, checked once (8.3)
function paramType(param: AST.Field, of: AST.FuncDecl): ParamRT {
  return { kind: 'param', name: param.ident as string, class: declaredClass(param), of }
}

// Whether a type holds a type parameter, a generic's checked once (8.3)
function holdsParam(type: ResolvedType): boolean {
  return heldIn(type, (t): t is ParamRT => t.kind === 'param') !== null
}

// What a type parameter is told where it lacks the class an operation needs
function classNeeded(what: string, param: ParamRT, needed: TypeClass): string {
  const is = param.class ? `, and ${param.name} is ${param.class}` : ''
  const both = including([param.class, needed])
  const fix = both ? `declare comptime ${param.name}: ${both}` : `no type is both ${param.class} and ${needed}`
  return `${what} needs ${param.name} to be ${needed}${is}: ${fix}`
}

// What a constant is told where it is no value of some type a type
// parameter may be: the first such type
function constantNotOfParam(constant: ResolvedType, param: ParamRT): string {
  const numbers = classNumbers(param.class)
  const shown = constant.kind === 'comptime_int' ? String(constant.value) : constant.kind === 'comptime_float' ? String(constant.value) : typeToString(constant)
  if (!numbers) return `${shown} is not a value of the type parameter ${param.name}${param.class ? `: ${param.class}` : ''}, which may be no number: declare comptime ${param.name}: ${including([param.class, 'num'])}`
  const outside = numbers.find((n) => !typeAssignable(n, constant))
  return `${shown} is not a value of every type ${param.name}: ${param.class} may be${outside ? `, such as ${typeToString(outside)}` : ''}`
}

// The class a type parameter declares, null for `type`
function declaredClass(param: AST.Field): TypeClass | null {
  return (param.type.kind === 'TypeType' && param.type.class) || null
}

// What a type parameter that joins classes with `+` is told: it names one
// class (reference 8.3), the one that includes the others, if some type is
// of them all.
function joinedProblem(param: AST.Field): string | null {
  const joined = param.type.kind === 'TypeType' ? param.type.joined : undefined
  if (!joined) return null
  const one = including(joined)
  if (!one) return `no type is both int and float`
  const others = [...new Set(joined)].filter((c) => c !== one)
  const why = others.length > 0 ? ` (${one} includes ${others.join(' and ')})` : ''
  return `a type parameter names one class: write \`comptime ${param.ident}: ${one}\`${why}`
}

// Why a type is no argument for a type parameter, by the class it
// declares; null where it is one
function classProblem(callee: string, param: AST.Field, type: ResolvedType): string | null {
  const needed = declaredClass(param)
  if (!needed || inClass(type, needed)) return null
  const shown = typeToString(type)
  const t = unwrap(type)
  const both = t.kind === 'param' ? including([t.class, needed]) : null
  const fix = t.kind !== 'param' ? '' : both ? `: declare comptime ${shown}: ${both}` : `: no type is both ${t.class} and ${needed}`
  return `'${callee}' needs ${param.ident}: ${needed}, and ${shown} is not ${needed}${fix}`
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

const INTEGER_NAMES: ReadonlySet<string> = new Set(['i8', 'i16', 'i32', 'i64', 'u8', 'u16', 'u32', 'u64', 'u128', 'u256', 'u512'])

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
  if (expr.kind === 'ArrayExpr') return BigInt(expr.elements.length)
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
// either form, but one a generic type of a parameter is given (typeGivenFuncs).
function receiverSlot(decl: AST.FuncDecl, argCount: number): number {
  const params = genericParams(decl)
  const fromTypes = typeGivenFuncs(params)
  const written = argCount === params.length ? params : params.filter((p) => !isInferable(p) && !fromTypes.includes(p))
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
  if (held.kind === 'slice') return name === 'ptr' || name === 'len'
  // A many-pointer has no length: `len` is no member of it.
  return held.kind === 'array' && (name === 'ptr' || (name === 'len' && held.sizes !== null))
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
    case 'BinaryExpr':
      return all([exprText(expr.left), ` ${expr.op} `, exprText(expr.right)])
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
      // (u32) is u32, as a type in parentheses is anywhere. A name given a
      // type, `(v: f64)`, is a field of it.
      const named = (el: AST.Arg) => (!el.name && el.value?.kind === 'AnnotationExpr' && el.value.expr.kind === 'IdentExpr' ? el.value : null)
      const only = expr.elements[0]
      if (expr.elements.length === 1 && !only.name && !named(only)) return only.value ? typeOfArg(only.value, apply, isVariant) : null
      const fields: AST.Field[] = []
      for (const el of expr.elements) {
        const annotated = named(el)
        const type = annotated ? annotated.type : el.value ? typeOfArg(el.value, apply, isVariant) : null
        if (!type) return null
        fields.push({ kind: 'Field', ident: annotated ? (annotated.expr as AST.IdentExpr).name : el.name, type, span: el.span })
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

// What is between the brackets of a bracket type as written: *, a length, or
// its framing (*[!]u8 is a type of its own, 2.5)
function indexedSize(type: AST.IndexedType): string {
  if (type.manyPointer) return '*'
  if (type.size === 'expr') return lengthText(type.length as AST.Expr)
  if (type.size !== null) return `${type.size}`
  return type.specifiers.map(() => '!').join('')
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
      return `${type.optional ? '?' : ''}[${indexedSize(type)}]${type.mutable ? 'mut ' : ''}${typeText(type.element)}`
    }
    case 'CompositeType':
      return `(${type.fields.map((f) => (f.ident ? `${f.ident}: ` : '') + typeText(f.type)).join(', ')})`
    case 'FuncType':
      return `${typeText(type.input)} -> ${typeText(type.output)}`
    case 'TypeType':
      return 'type'
    case 'OptionalType':
      return `?${typeText(type.type)}`
  }
}

// A type as it is shown (typeToString), from how it is written: one type in
// parentheses is that type, a function type is func(...) -> ..., and an
// array's framing is written, [!]T. Where the instances of a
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
      return `${type.optional ? '?' : ''}[${indexedSize(type)}]${type.mutable ? 'mut ' : ''}${shownTypeText(type.element)}`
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
    return { ...f, fields: f.fields.map((field, i) => ({ ...field, type: fillRefused(field.type, t.fields[i].type) })) }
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
    return fields.every((f) => f.type) ? tuple(fields as typeof first.fields, first.extern) : null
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
      // A name given functions is a type of its own (NamedRT.brand)
      if (type.type.kind === 'tuple' || type.brand) return type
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
      return fields.every((f, i) => f.type === type.fields[i].type) ? type : { ...type, fields }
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

// What an argument's type is as a type argument: without a range the value
// was only known to lie in. A loop counter that is a u32#12 here decides u32,
// also as an element of a tuple literal, whose elements convert one by one.
// A struct or tuple value is never converted, so its type is the type
// argument exactly, the ranges of its fields included: what the call would be
// with that type written. A range stays behind a pointer and in a slice too.
function asTypeArgument(arg: AST.Expr, type: ResolvedType): ResolvedType {
  const u = unwrap(type)
  if (u.kind === 'primitive') return u.max !== undefined ? primitive(u.name) : type
  const literal = ungrouped(arg)
  if (type.kind !== 'tuple' || literal.kind !== 'TupleExpr' || literal.elements.length !== type.fields.length) return type
  const fields = type.fields.map((f, i) => {
    const element = argValue(literal.elements[i])
    return element ? { ...f, type: asTypeArgument(element, f.type) } : f
  })
  return fields.every((f, i) => f.type === type.fields[i].type) ? type : { ...type, fields }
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
  expand?: ExpandTypeApply,
  expanding: readonly string[] = [],
): void {
  const u = unwrap(actual)
  switch (pattern.kind) {
    case 'TypeRef':
      // A later argument never re-decides, and () decides nothing, nor does
      // an untyped literal, also where it is a part of a typed tuple.
      if (!typeParams.includes(pattern.name) || bound.has(pattern.name) || isUnit(actual) || !hasOwnType(actual)) return
      bound.set(pattern.name, actual)
      return
    case 'OptionalType':
      // ?T laid over a pointer or a slice, optional or not, gives T the plain
      // one. Over anything else it gives T that type, which ?T then says has
      // no none.
      matchType(pattern.type, isOptional(u) ? unwrapOptional(u) : actual, typeParams, bound, expand, expanding)
      return
    case 'PointerType':
      // A many-pointer is not a pointer to something T could be: what it
      // points to is an array of unknown length, which is no type by itself.
      // Only [*]T matches it.
      if (u.kind === 'pointer' && !(u.pointee.kind === 'array' && u.pointee.sizes === null)) {
        matchType(pattern.pointee, u.pointee, typeParams, bound, expand, expanding)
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
      if (element) matchType(pattern.element, element, typeParams, bound, expand, expanding)
      return
    }
    case 'CompositeType':
      if (ungroupedType(pattern) !== pattern) {
        matchType(ungroupedType(pattern), actual, typeParams, bound, expand, expanding)
      } else if (u.kind === 'tuple' && u.fields.length === pattern.fields.length) {
        // A field is laid over the argument's field of its name, which a
        // tuple literal with names gives in any order, or else over the
        // one at its place.
        pattern.fields.forEach((f, i) => {
          const named = f.ident ? u.fields.find((g) => g.name === f.ident) : undefined
          matchType(f.type, (named ?? u.fields[i]).type, typeParams, bound, expand, expanding)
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
          matchType(t, fields[i].type, typeParams, bound, expand, expanding)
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
      if (body) matchType(body, actual, typeParams, bound, expand, [...expanding, applied])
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
  // A function parameter given to a generic type in the copy, Set(K, hash,
  // eq), is the function given for it, also where no scope has its name
  // (the signature).
  const funcs = new Map<string, ComptimeValue & { kind: 'func' }>()
  params.forEach((p, i) => {
    const value = values[i]
    if (value.kind === 'func') funcs.set(p.ident as string, value)
  })
  if (funcs.size > 0) {
    const visit = (node: unknown): void => {
      if (Array.isArray(node)) {
        for (const n of node) visit(n)
        return
      }
      if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return
      const n = node as { kind?: string }
      if (n.kind === 'TypeApply') {
        for (const arg of (n as AST.TypeApply).args) {
          const value = arg.kind === 'ValueArg' && arg.value.kind === 'IdentExpr' ? funcs.get(arg.value.name) : undefined
          if (value) BOUND_FUNC_ARGS.set((arg as AST.ValueArg).value, value)
        }
      }
      for (const [key, value] of Object.entries(n)) if (key !== 'span') visit(value)
    }
    visit(decl)
  }
  const input = decl.signature.input as AST.CompositeType
  input.fields = input.fields.filter((f) => !f.comptime)
  return decl
}

// The function argument of a generic type in an instance's copy that names a
// comptime function parameter of the generic: the function given for it
// (bindTypes)
const BOUND_FUNC_ARGS = new WeakMap<AST.Expr, ComptimeValue & { kind: 'func' }>()

// The names a block's end has handed on to the block around it, and the
// scopes walked to find where to (keeperOf), counted for a test that they
// grow with the blocks and not with the function.
export const blockWork = { ended: 0, walked: 0 }

// The marks the checker leaves on the literals of an expression (that it is
// writable data, and which data entry it is), to put them back as they were.
// What flows into and out of the variables of one function body whose
// type is inferred (type-system.md §5.2, §5.14, §5.15): a `let` with no
// type that holds a number. Each is known by the offset of its name.
// (`cap`: an index, a range's bound or a count, which bounds a register but
// widens none: a u8 used as an index stays a u8; `met`: the type of an
// operand it meets, a use of a variable that holds only constants; `of`: the
// variables that operand is computed from alone, whose type its type is;
// `along`: the other variables of the value used, which, being of the other
// kind, make it no use of this one)
type FlowBound = { type: ResolvedType; at: number; cap?: true; met?: true; mixed?: true; along?: number[]; of?: number[] }
type FlowVar = {
  name: string
  at: number
  // The type the variable was checked with
  given: ResolvedType
  // Constants given it, which only have to fit its type
  // (`branch`: one that is a branch of an if)
  lits: (FlowBound & { branch?: true })[]
  // The constants operators it is given are computed with: only its
  // default, where it holds constants alone, is of them
  consts?: FlowBound[]
  // Types that flow into it: its value, what is assigned and added to it
  lows: FlowBound[]
  // The values of operators that flow into it, by what they are computed
  // from: the variables and the types of the typed operands, and whether a
  // float constant is among them (`a + x`, `v += 3.5`)
  terms?: FlowTerm[]
  // Its uses, the types it flows into at a typed site: an argument, a
  // return, a typed let, a store into a typed place. What flows into it has
  // them too.
  ups: FlowBound[]
  // Variables copied into it, `let b = a`, `b = a`: a's lower bound is
  // one of b's
  // (`as`: the float an if it is a branch of is, which an integer is
  // converted to where it stands)
  from: { v: number; at: number; as?: ResolvedType }[]
  // The types of the operands it meets (`i < n`), an inferred one's as it
  // is checked, and of the typed sites of values computed from it
  // (`f(v + 1)`): uses too
  operands: FlowBound[]
  // A refused value flows into it, of no one type: nothing more is said
  // of it
  refused?: true
  // A name of a nested pattern, which is its field's type: one its uses
  // would widen is an error (the body's last check says so)
  exact?: true
}
// (`pending`: the uses of a name a branch declares, said before it is in
// scope)
type Flow = { vars: Map<number, FlowVar>; of: Map<Symbol, number>; pending: Map<AST.Expr, FlowBound[]> }
// The registers of a tree (Checker.registersOf): what each is by itself,
// the operators and ifs among them, and what the whole is (undefined where
// no operand has a type: `(if p { 7 } else { 1 << n }) + 1` is of the type
// it is used as, as a constant is; `typed`: the join of its typed operands
// alone, what a use has to hold, where an if's constant branch makes `held`
// wider)
type Registers = { own: Map<AST.Expr, ResolvedType>; registers: Set<AST.Expr>; held?: ResolvedType; typed?: ResolvedType }
type FlowTerm = { vars: number[]; types: FlowBound[]; float?: FlowBound; at: number; as?: ResolvedType }

// The builtins whose value is of the type their operands meet at: each is
// an operator, its value a register of its operands (reference 3.3), with
// how many it takes; the float ones take floats alone
const OPERAND_BUILTINS = new Set(['min', 'max', 'abs', 'sqrt', 'ceil', 'floor', 'trunc', 'nearest', 'copysign'])
const BINARY_BUILTINS = new Set(['min', 'max', 'copysign'])
const FLOAT_BUILTINS = new Set(['sqrt', 'ceil', 'floor', 'trunc', 'nearest', 'copysign'])

// Whether a parameter's type names a comptime parameter of its generic:
// then an argument may decide it, and is no typed site
function namesParameterOf(type: AST.Type, decl: AST.FuncDecl): boolean {
  const names = new Set(genericParams(decl).filter((p) => p.comptime).map((p) => p.ident))
  const walk = (node: unknown): boolean => {
    if (node === null || typeof node !== 'object') return false
    if (Array.isArray(node)) return node.some(walk)
    const n = node as { kind?: string; name?: string; ident?: string }
    if (typeof n.name === 'string' && names.has(n.name)) return true
    if (typeof n.ident === 'string' && names.has(n.ident)) return true
    return Object.entries(node).some(([k, v]) => k !== 'span' && walk(v))
  }
  return walk(type)
}

// The operators whose result is their operands' type, as a compound
// assignment's is
const ARITHMETIC_OPS: ReadonlySet<string> = new Set(['+', '-', '*', '/', '%', '&', '|', '^'])

// The expressions through which `if let` and `??` check an index
const CHECKED_THROUGH = new Set<string>(['IndexExpr', 'SliceExpr', 'GroupExpr', 'AnnotationExpr'])

// The plain pointer a type holds by value, where its zero would have to be
// one: itself, a field, an element of an array held in registers, or a part
// of an enum's first variant (its zero). Null where it holds none: a ?*T
// and a slice have a zero of their own.
function plainPointerIn(t: ResolvedType, seen = new Set<ResolvedType>()): ResolvedType | null {
  const u = unwrap(t)
  if (seen.has(u)) return null
  seen.add(u)
  if (u.kind === 'pointer') return u.optional ? null : t
  if (u.kind === 'tuple') {
    for (const f of u.fields) {
      const found = plainPointerIn(f.type, seen)
      if (found) return found
    }
    return null
  }
  if (u.kind === 'array' && isValueArray(u)) return u.sizes?.some((n) => n === 0) ? null : plainPointerIn(u.element, seen)
  if (u.kind === 'enum') {
    for (const f of u.variants[0]?.fields ?? []) {
      const found = plainPointerIn(f.type, seen)
      if (found) return found
    }
  }
  return null
}

// Whether a value is or holds an empty array literal, `[]`, or the address
// of one, `&[]`, also as an element of a tuple literal, `(&[], 1)`, of an
// array literal, `[[], [1]]` or `[[]; 2]`, or as what every branch of an if gives:
// a value whose type no one can write
function emptyArrayIn(expr: AST.Expr): boolean {
  const e = ungrouped(expr)
  if (e.kind === 'IfExpr') return branchTails(e).length > 0 && branchTails(e).every(emptyArrayIn)
  if (e.kind === 'UnaryExpr' && e.op === '&') return emptyArrayIn(e.operand)
  if (e.kind === 'ArrayExpr') return e.elements.length === 0 || e.elements.some(emptyArrayIn)
  if (e.kind === 'RepeatExpr') return emptyArrayIn(e.value)
  return e.kind === 'TupleExpr' && e.elements.some((arg) => {
    const value = argValue(arg)
    return value !== null && emptyArrayIn(value)
  })
}

// A plain number type: what an inferred variable can be
function plainNumber(t: ResolvedType): boolean {
  const u = unwrap(t)
  return u.kind === 'primitive' && u.max === undefined && (isInteger(u) || isFloat(u))
}

// a ≤ b: a widens to b in one step of the number chains, integer to float
// included (a typed site converts it)
const numberWidens = (a: ResolvedType, b: ResolvedType): boolean => typeEquals(unwrap(a), unwrap(b)) || typeAssignable(b, a)

// Whether a body declares a variable with no type, so that its type is
// inferred from its uses
function untypedLetIn(body: unknown, seen = new Set<object>()): boolean {
  if (body === null || typeof body !== 'object' || body instanceof Uint8Array || seen.has(body)) return false
  seen.add(body)
  if (Array.isArray(body)) return body.some((e) => untypedLetIn(e, seen))
  const node = body as AST.LetStmt
  if (node.kind === 'LetStmt' && !node.type && (node.pattern.kind === 'IdentPattern' || node.pattern.kind === 'TuplePattern')) return true
  return Object.entries(body).some(([key, value]) => key !== 'span' && untypedLetIn(value, seen))
}

// The generic type and the arguments of each application of one
const applicationOf = new WeakMap<ResolvedType, { generic: Symbol; args: (ResolvedType | bigint | BrandFunc)[] }>()

// What a variable's bounds have no one type for: two inputs that join at
// none (`join`), two uses no one type fits (`meet`), an input and a use
// (`goes`), or none of these (`none`)
type FlowProblem = { kind: 'join' | 'meet' | 'goes' | 'none'; one: FlowBound; other: FlowBound }

// What a variable is known to hold, in the order its type is solved in
// (reference 3.3): nothing yet, integer constants, float constants, a number
// type, or no one type ('top'). Integer constants are below every number
// type, float constants below f32, below f64. An integer type is below one
// that holds each of its values (u8 below i16, u32 below i64), but an
// unsigned one of 64 bits or more is below no signed one, and no integer
// type is below a float.
type Held = ResolvedType | 'none' | 'int' | 'float' | 'top'

// The integer types, each before those it is below
const LEAST_INTS = (['u8', 'i8', 'u16', 'i16', 'u32', 'i32', 'u64', 'i64'] as const).map((n) => primitive(n))

const heldName = (h: Held) => (typeof h === 'string' ? h : (unwrap(h) as PrimitiveRT).name)
const isIntType = (h: Held) => typeof h !== 'string' && /^[ui]\d/.test(heldName(h))
const widthOf = (h: Held) => Number(heldName(h).slice(1))
const heldOf = (t: ResolvedType): Held => (t === RECOVERY ? 'top' : t.kind === 'comptime_int' ? 'int' : t.kind === 'comptime_float' ? 'float' : stripMax(t))

function heldBelow(a: Held, b: Held): boolean {
  if (a === 'none' || b === 'top' || (a === 'int' && b !== 'none')) return true
  if (a === 'top' || b === 'none' || b === 'int') return false
  if (!isIntType(a)) return !isIntType(b) && (a === 'float' || heldName(a) === heldName(b) || heldName(b) === 'f64')
  return isIntType(b) && (heldName(a)[0] === heldName(b)[0] ? widthOf(a) <= widthOf(b) : heldName(a)[0] === 'u' && widthOf(a) < widthOf(b) && widthOf(a) < 64)
}

// The least of what holds both: an unsigned and a signed integer type join
// at the signed one that holds both (u8 and i8 at i16, u32 and i32 at i64);
// else 'top' (a u64 and a signed type, an integer type and a float)
function heldJoin(a: Held, b: Held): Held {
  if (heldBelow(a, b)) return b
  if (heldBelow(b, a)) return a
  const [u, s] = heldName(a)[0] === 'u' ? [a, b] : [b, a]
  const width = Math.max(2 * widthOf(u), widthOf(s))
  return isIntType(a) && isIntType(b) && widthOf(u) < 64 && width <= 64 ? primitive(`i${width}` as PrimitiveRT['name']) : 'top'
}
const isFloaty = (h: Held) => h === 'float' || (typeof h !== 'string' && !isIntType(h))

// What an operator gives: the join of its integer operands; with a float
// among them, the least float above its floats that holds each integer type
// (with a float constant among integers alone, f64)
function operatorValue(parts: Held[], floatConstant: boolean): Held {
  const floats = parts.filter(isFloaty)
  if (floats.length === 0 && !floatConstant) return parts.reduce(heldJoin, 'none')
  const least = parts.includes('top') ? 'top' : floats.reduce(heldJoin, floats.length === 0 ? primitive('f64') : 'float')
  const holds = (f: Held, p: Held) => [primitive('f32'), primitive('f64')].find((c) => heldBelow(f, c) && typeAssignable(c, p as ResolvedType)) ?? 'top'
  return parts.filter(isIntType).reduce(holds, least)
}

const FLOAT_OPS = new Set(['+', '-', '*', '/'])

// What a register of operands of these types is, as an operator's rule
// has it (inferBinaryOf): integers at their join, and with a float among
// them, the join of the floats, where it holds each integer ('top' where
// none does: `i32 + f32` asks for a cast, and so does a float constant
// among integers, which is said where they meet)
function registerJoin(parts: Held[], floatConstant: boolean, converts = false): Held {
  const floats = parts.filter(isFloaty)
  // (`converts`: the integers of `+`, `-`, `*` and `/` with a float
  // constant are an f64, as `a + 0.0` is by itself, where it holds each)
  if (floats.length === 0) return !floatConstant ? parts.reduce(heldJoin, 'none') : converts && parts.every((p) => p === 'none' || (isIntType(p) && typeAssignable(primitive('f64'), p as ResolvedType))) ? primitive('f64') : 'top'
  const float = floats.reduce(heldJoin, 'none')
  return parts.every((p) => isFloaty(p) || p === 'none' || (float !== 'top' && typeAssignable(float as ResolvedType, p as ResolvedType))) ? float : 'top'
}

// The greatest that both hold: a u64 and an i64 meet at u32; an i8 and a
// u8, or an integer type and a float, only at integer constants
function heldMeet(a: Held, b: Held): Held {
  if (heldBelow(a, b)) return a
  if (heldBelow(b, a)) return b
  if (!isIntType(a) || !isIntType(b)) return 'int'
  const [u, s] = heldName(a)[0] === 'u' ? [a, b] : [b, a]
  const width = Math.min(widthOf(u), widthOf(s) / 2)
  return width >= 8 ? primitive(`u${width}` as PrimitiveRT['name']) : 'int'
}

// A site takes what a variable holds, as written: a type below it, or an
// integer type a float holds every value of (float constants are of f64)
const fitsIn = (a: Held, b: Held) => heldBelow(a, b) || (isIntType(a) && b !== 'top' && !isIntType(b) && typeAssignable(b === 'float' ? primitive('f64') : (b as ResolvedType), a as ResolvedType))

// The type of each variable of a flow (reference 3.3, type-system.md §5.19):
// the least fixpoint where each holds the join of its inputs (what flows in,
// the variables copied in, the values of operators; for one of constants
// alone, also what its typed operands give and, going to no typed site, what
// it is copied to), and is the meet of its sites and its copies' sites where
// that holds what it holds. Defaults come once nothing changes, and flow on.
// Then each fault is said once, from the solution alone.
function solveFlow(flow: Flow, defaults: (types: ResolvedType[]) => ResolvedType, receivers?: Map<number, ResolvedType>) {
  const vars = [...flow.vars.values()]
  const byAt = new Map(vars.map((v) => [v.at, v]))
  const sourcesOf = (v: FlowVar) => [...v.from.map((f) => f.v), ...(v.terms ?? []).flatMap((t) => t.vars)]
  const varsOf = (ats: number[]) => ats.flatMap((u) => byAt.get(u) ?? [])
  // The parts of the variables that reach each other through `next`
  // (Tarjan's), each after the parts it reaches: each walk below is made
  // once, a part at a time. (The path is a list, not calls: it may be as
  // long as the body. So are the walks below.)
  const parts = (next: (v: FlowVar) => FlowVar[]) => {
    const [index, part, stack, found] = [new Map<FlowVar, number>(), new Map<FlowVar, Set<FlowVar>>(), [] as FlowVar[], [] as Set<FlowVar>[]]
    const path: { v: FlowVar; next: FlowVar[]; i: number; low: number }[] = []
    const enter = (v: FlowVar) => {
      path.push({ v, next: next(v), i: 0, low: index.size })
      stack.push(v)
      index.set(v, index.size)
    }
    for (const root of vars) {
      if (!index.has(root)) enter(root)
      while (path.length > 0) {
        const at = path[path.length - 1]
        const w = at.next[at.i++]
        if (w && !index.has(w)) enter(w)
        else if (w) at.low = Math.min(at.low, part.has(w) ? at.low : (index.get(w) as number))
        else if (path.pop() && path.length > 0) path[path.length - 1].low = Math.min(path[path.length - 1].low, at.low)
        if (w || at.low < (index.get(at.v) as number)) continue
        found.push(new Set(stack.splice(stack.lastIndexOf(at.v))))
        for (const u of found[found.length - 1]) part.set(u, found[found.length - 1])
      }
    }
    return found
  }
  // The variables that are so, or take from one that is, through any
  // variable
  const reaching = (own: (v: FlowVar) => boolean, next = (v: FlowVar) => varsOf(sourcesOf(v))) => {
    const found = new Set<number>()
    for (const part of parts(next)) if ([...part].some((v) => own(v) || next(v).some((w) => found.has(w.at)))) for (const v of part) found.add(v.at)
    return found
  }
  // Each variable's walk through `next`, as the variables `keep` takes that
  // it meets, in order, each once (a walk that leaves its part meets what
  // the walk of where it goes meets, in its order). A walk is kept as what
  // it meets in its part and the walks it goes on to, each once, and is read
  // when it is asked for: one that only goes on to another is that one.
  type Walk = (FlowVar | Walk)[]
  const metBy = (walk: Walk) => {
    const [met, seen, todo] = [new Set<FlowVar>(), new Set<Walk>(), [walk] as Walk]
    for (let x = todo.pop(); x; x = todo.pop()) {
      if (!Array.isArray(x)) met.add(x)
      else if (!seen.has(x) && seen.add(x)) todo.push(...[...x].reverse())
    }
    return [...met]
  }
  const walks = (next: (v: FlowVar) => FlowVar[], keep: (v: FlowVar) => boolean) => {
    const found = new Map<FlowVar, Walk>()
    for (const part of parts(next)) {
      for (const v of part) {
        const [order, seen, todo] = [[] as Walk, new Set<FlowVar | Walk>(), [v]]
        for (let u = todo.pop(); u; u = todo.pop()) {
          if (seen.has(u) || !seen.add(u)) continue
          const walk = part.has(u) ? undefined : (found.get(u) as Walk)
          if (walk && !seen.has(walk) && seen.add(walk)) order.push(walk)
          if (walk) continue
          if (keep(u)) order.push(u)
          todo.push(...[...next(u)].reverse())
        }
        found.set(v, order.length === 1 && Array.isArray(order[0]) ? order[0] : order)
      }
    }
    return found
  }
  // The variables a typed value flows into: the others hold only constants
  const typed = reaching((u) => u.lows.length > 0 || !!u.refused || (u.terms ?? []).some((t) => t.types.length > 0))
  // The variables each one flows into, copied or through an operator, with
  // where
  type Into = { v: number; at: number }
  const copies = new Map<number, Into[]>()
  const into = (u: number, to: Into) => copies.get(u)?.push(to) ?? copies.set(u, [to])
  // (two variables of constants that meet are the operands of one register:
  // neither has a type to give the other, whatever it was guessed to be, so
  // each goes where the other goes)
  const together = (o: FlowBound) => !!o.met && !!o.of && o.of.every((u) => !typed.has(u))
  for (const w of vars) {
    for (const f of w.from) into(f.v, { v: w.at, at: f.at })
    for (const t of w.terms ?? []) for (const u of t.vars) into(u, { v: w.at, at: t.at })
    for (const o of typed.has(w.at) ? [] : w.operands.filter(together)) {
      for (const u of o.of ?? []) {
        into(u, { v: w.at, at: o.at })
        into(w.at, { v: u, at: o.at })
      }
    }
  }
  // The constants that flow into a variable of constants, through the
  // variables of constants it is made from: its default is of them, a float
  // first
  const constantWalks = walks((v) => varsOf(sourcesOf(v)).filter((u) => !typed.has(u.at)), (v) => v.lits.length + (v.consts ?? []).length > 0)
  const constantsOf = (v: FlowVar) => metBy(constantWalks.get(v) as Walk).flatMap((u) => [...u.lits, ...(u.consts ?? [])].map((l) => l.type))
  // Its uses: its typed sites and the sites of values computed from it, and,
  // of a variable of constants, the typed operands it meets, where its
  // constants fit them (else the other operand is what is widened). A use
  // bounds what flows into the value used too, copied or through an
  // operator: a register, named or not, is of the type it is used as
  // (§3.3), an integer of an integer type and a float of a float type. (A
  // variable is a float by what flows in or by a site, and what it flows
  // into is one too; an integer that goes to a float is converted there, so
  // of the uses that reach a variable it takes those of its own kind.)
  const floatIn = (u: FlowVar) => [...u.lows, ...(u.terms ?? []).flatMap((t) => [...t.types, ...(t.float ? [t.float] : [])])].some((b) => isFloaty(heldOf(b.type)))
  const floatsIn = reaching(floatIn)
  const floats = reaching((u) => floatIn(u) || u.ups.some((b) => isFloaty(heldOf(b.type))))
  const kindOf = (v: FlowVar, h: Held) => !typed.has(v.at) || isFloaty(h) === floats.has(v.at)
  const ofKind = (o: FlowBound) => (o.along ?? []).every((u) => kindOf(byAt.get(u) as FlowVar, heldOf(o.type)))
  const usesOf = new Map(vars.map((v) => [v, [...v.ups, ...v.operands.filter((o) => !(o.met && typed.has(v.at)) && !together(o) && kindOf(v, heldOf(o.type)) && ofKind(o) && (!o.mixed || [v.at, ...(o.along ?? [])].some((u) => floatsIn.has(u))) && constantsOf(v).every((t) => typeAssignable(o.type, t)))]]))
  const upWalks = walks((v) => varsOf((copies.get(v.at) ?? []).map((w) => w.v)), (v) => (usesOf.get(v) as FlowBound[]).length > 0)
  const ups = new Map(vars.map((v) => [v.at, metBy(upWalks.get(v) as Walk).flatMap((u) => (usesOf.get(u) as FlowBound[]).filter((o) => u === v || kindOf(v, heldOf(o.type))))]))
  const fits = (lits: FlowBound[], t: ResolvedType) => lits.every((l) => typeAssignable(t, l.type))
  // The meet of its sites, where its constants fit it ('top': no type fits
  // them all); of caps alone, a bound that is no type of its own
  const capped = new Set(vars.filter((v) => (ups.get(v.at) as FlowBound[]).every((s) => s.cap)).map((v) => v.at))
  // (`signs`: a cap is of the signedness of what the variable holds, not of
  // what it was taken for when the cap was met; with none yet, no cap is
  // met: see where they are set)
  let signs: Map<number, PrimitiveRT> | null = null
  const metOf = (v: FlowVar): Held | undefined => {
    const met = (ups.get(v.at) as FlowBound[]).reduce<Held>((m, s) => (s.cap && !signs ? m : heldMeet(m, (s.cap && signs?.get(v.at)) || stripMax(s.type))), 'top')
    return met === 'top' || (typeof met !== 'string' && !fits(v.lits, met)) ? undefined : typeof met === 'string' ? 'top' : met
  }
  const meets = new Map(vars.map((v) => [v.at, metOf(v)]))
  // The variables each takes from: copied in, in its operators, and, of
  // constants alone going to no typed site, what it flows into
  const inputVars = (v: FlowVar) => [...sourcesOf(v), ...(typed.has(v.at) || !capped.has(v.at) ? [] : (copies.get(v.at) ?? []).map((w) => w.v))]
  // A variable a float flows into, or whose sites meet at one, is a float
  // from the start
  const float = (v: FlowVar) =>
    [...v.lits, ...v.lows, ...(v.terms ?? []).flatMap((t) => [...t.types, ...(t.float ? [t.float] : [])]), ...[receivers?.get(v.at) ?? []].flat().map((type) => ({ type }))].some((b) => isFloaty(heldOf(b.type))) || isFloaty(meets.get(v.at) ?? 'none')
  const inputs = (v: FlowVar) => varsOf(inputVars(v))
  const floating = [...reaching(float, inputs)]
  const held = new Map(floating.map((at) => [at, 'float' as Held]))
  const value = (at: number): Held => held.get(at) ?? 'none'
  const shown = (h: Held, at: number): FlowBound => ({ type: h === 'float' ? primitive('f64') : typeof h === 'string' ? RECOVERY : h, at })
  // Two inputs that have no one type, the first by kind and position (a
  // site, `meet`, last)
  type Input = { held: Held; bound: FlowBound; kind?: 'meet' }
  const conflict = (a: Input, b: Input) => heldJoin(a.held, b.held) === 'top'
  const rank = (...xs: Input[]) => xs.filter((i) => i.kind).length
  // (inputs alike, of one type and kind, are apart from the same others:
  // the first two places of each are enough, so the pairs compared are of
  // the types, not of every assignment)
  const fewest = (xs: Input[]): Input[] => {
    const kept = new Map<string, Input[]>()
    for (const x of [...xs].sort((a, b) => a.bound.at - b.bound.at)) {
      const key = `${x.kind ?? ''} ${typeof x.held === 'string' ? x.held : typeToString(x.held)}`
      const same = kept.get(key) ?? []
      if (same.length < 2 && !same.some((y) => y.bound.at === x.bound.at)) kept.set(key, [...same, x])
    }
    return [...kept.values()].flat()
  }
  const apartOf = (all: Input[], others = all, apart = conflict) => {
    const [xs, ys] = [fewest(all), fewest(others)]
    return xs
      .flatMap((a) => ys.filter((b) => b.bound.at !== a.bound.at && apart(a, b)).map((b) => (a.bound.at < b.bound.at ? [a, b] : [b, a])))
      .sort(([a, b], [c, d]) => rank(a, b) - rank(c, d) || a.bound.at - c.bound.at || b.bound.at - d.bound.at)[0] ?? []
  }
  // (what flows in and a site it goes to: the site second)
  const problem = ([one, other]: Input[]): FlowProblem =>
    one.kind === 'meet' && other.kind !== 'meet'
      ? { kind: 'goes', one: other.bound, other: one.bound }
      : { kind: one.kind === 'meet' && other.kind === 'meet' ? 'meet' : other.kind === 'meet' ? 'goes' : 'join', one: one.bound, other: other.bound }
  // Its inputs, each with where it is; `selfless`: but its operators of
  // itself; `parts`: as said, an operator of no type of itself (as what the
  // rest join at) or of `cycle`, with none of `cycle`
  const inputsOf = (v: FlowVar, mode?: 'parts' | 'selfless', cycle = new Set<number>()): Input[] => {
    const of = (u: number, at: number): Input[] => (cycle.has(u) ? [] : [{ held: value(u), bound: shown(value(u), at) }])
    // (an integer that is a branch of an if of floats is that float)
    const branch = (i: Input, as?: ResolvedType): Input => (as && isIntType(i.held) ? { held: stripMax(as), bound: shown(stripMax(as), i.bound.at) } : i)
    const out: Input[] = [...v.lows, ...v.lits].map((b) => ({ held: heldOf(b.type), bound: b }))
    if (v.refused) out.push({ held: 'top', bound: shown('top', v.at) })
    for (const f of v.from) out.push(...of(f.v, f.at).map((i) => branch(i, f.as)))
    const self = mode === 'parts' ? lowOf(v, 'selfless') : value(v.at)
    for (const term of v.terms ?? []) {
      if (mode === 'selfless' && term.vars.includes(v.at)) continue
      const operands = [...term.types.map((t) => ({ held: heldOf(t.type), bound: t })), ...term.vars.flatMap((u) => (u === v.at && !cycle.has(u) ? [{ held: self, bound: shown(self, v.at) }] : of(u, term.at)))]
      const result = operatorValue(operands.map((o) => o.held), !!term.float)
      if (mode === 'parts' && (term.vars.some((u) => cycle.has(u)) || (result === 'top' && term.vars.includes(v.at)))) out.push(...operands, ...(term.float ? [{ held: 'float' as Held, bound: term.float }] : []))
      else out.push(branch({ held: result, bound: shown(result, term.at) }, term.as))
    }
    // (and, of constants alone going to no typed site, what it flows into is
    // a use too)
    if (!typed.has(v.at) && capped.has(v.at)) for (const w of copies.get(v.at) ?? []) out.push(...of(w.v, w.at))
    // (an integer that goes to a float by its sites alone is converted
    // there, to the least float that holds it: with a float flowing in too,
    // they meet at no type)
    const converted = (h: Held) => (isIntType(h) && floats.has(v.at) && !floatsIn.has(v.at) ? operatorValue([h, 'float'], false) : 'top')
    return out.map((i) => (converted(i.held) === 'top' ? i : { ...i, held: converted(i.held) }))
  }
  const lowOf = (v: FlowVar, mode?: 'selfless'): Held => inputsOf(v, mode).reduce<Held>((h, i) => heldJoin(h, i.held), 'none')
  // What it is: the meet of its sites where that holds what it holds, else
  // both, which a site is then too narrow for (a receiver is what it was
  // where its method call stands)
  const chosen = (v: FlowVar, low = lowOf(v), met = meets.get(v.at), receiver = receivers?.get(v.at)): Held =>
    receiver ? heldOf(receiver) : met === undefined ? low : fitsIn(low, met) ? (capped.has(v.at) ? low : met) : heldJoin(low, met)
  const settle = () => {
    for (let changed = true; changed; ) {
      changed = false
      for (const v of vars) {
        const next = heldJoin(value(v.at), chosen(v))
        changed ||= heldName(next) !== heldName(value(v.at))
        held.set(v.at, next)
      }
      // Then, as a default is, the least integer type above what it holds
      // that holds its constants by their values (300 and a u8 are a u16)
      const defaulted = new Map<number, Held>()
      for (const v of changed ? [] : vars) {
        const h = value(v.at)
        // (where none does, the constant is refused where it is, as written)
        // (but a branch of an if takes its default type, where that holds
        // the rest, as in an if alone: `if p { m } else { 300 }` with a u8 is
        // an i32)
        const odd = isIntType(h) ? v.lits.filter((l) => l.branch && !typeAssignable(h as ResolvedType, l.type)).map((l) => ({ type: l.type, own: defaults([l.type]) })) : []
        const holding = odd.length > 0 ? odd.reduce<Held>((t, l) => (heldBelow(t, l.own) && typeAssignable(l.own, l.type) ? l.own : 'top'), h) : isIntType(h) && !fits(v.lits, h as ResolvedType) ? LEAST_INTS.find((t) => heldBelow(h, t) && fits(v.lits, t)) : undefined
        if (holding) {
          defaulted.set(v.at, holding)
          changed = true
          continue
        }
        if (h === 'top' || typeof h !== 'string') continue
        const constants = constantsOf(v).sort((x, y) => Number(unwrap(y).kind === 'comptime_float') - Number(unwrap(x).kind === 'comptime_float'))
        if (h !== 'float' && constants.length === 0) continue
        defaulted.set(v.at, h === 'float' ? primitive('f64') : defaults(constants))
        changed = true
      }
      for (const [at, d] of defaulted) held.set(at, heldJoin(value(at), d))
    }
  }
  settle()
  // A cap is 32 bits of the signedness of what the variable holds: `let i =
  // 7; i = i - n; xs[i]` with a u32 is a u32 index. What it holds is known
  // once all is solved with no cap, so all is then solved once more, with
  // each cap of that signedness (of a variable of constants, that of the
  // type it has with no cap): nothing depends on the order the variables
  // are in, or on what one was taken for when its cap was met.
  if (vars.some((v) => (ups.get(v.at) as FlowBound[]).some((s) => s.cap))) {
    // (what it holds but for itself: `i += n` holds what `n` is)
    const apart = (v: FlowVar) => inputsOf(v, 'parts').reduce<Held>((h, i) => heldJoin(h, i.held), 'none')
    const own = vars.map((v) => [v.at, [apart(v), lowOf(v), value(v.at)].find(isIntType)] as const)
    signs = new Map(own.flatMap(([at, h]) => (h ? [[at, primitive(heldName(h)[0] === 'i' ? 'i32' : 'u32')] as const] : [])))
    held.clear()
    for (const at of floating) held.set(at, 'float')
    for (const v of vars) meets.set(v.at, metOf(v))
    settle()
  }
  // Said of each: its sites, which no one type fits, or its own inputs,
  // which have no one type. A refused value is said where it is.
  const problems = new Map<number, FlowProblem>()
  const said = new Set<number>()
  for (const v of vars) {
    const inputs = inputsOf(v, 'parts').filter((i) => i.held !== 'top')
    const met = meets.get(v.at)
    const sites = (ups.get(v.at) as FlowBound[]).map((s): Input => ({ held: stripMax(s.type), bound: s, kind: 'meet' }))
    const apart = met === 'top' ? apartOf(sites, sites, (a, b) => typeof heldMeet(a.held, b.held) === 'string') : apartOf(inputs)
    if (apart.length > 0) problems.set(v.at, problem(apart))
    if (apart.length > 0 || v.refused) said.add(v.at)
  }
  // One of no type that flows from one said, or from another cycle, says
  // nothing; a cycle that nothing said flows into says so once, at its first
  // variable by name: two of its inputs or sites, else that it has no type
  const upstream = (v: FlowVar) => {
    const [seen, todo] = [new Set<number>(), [...inputVars(v)].reverse()]
    for (let u = todo.pop(); u !== undefined; u = todo.pop()) if (!seen.has(u) && value(u) === 'top' && byAt.get(u) && seen.add(u)) todo.push(...[...inputVars(byAt.get(u) as FlowVar)].reverse())
    return seen
  }
  // (the first of each part of no type that nothing outside it flows into)
  const top = (v: FlowVar) => value(v.at) === 'top'
  const firsts = new Set<FlowVar>()
  for (const part of parts((v) => (top(v) ? inputs(v).filter(top) : []))) {
    const first = [...part].reduce((m, u) => (u.name < m.name || (u.name === m.name && u.at < m.at) ? u : m))
    if (top(first) && [...part].every((u) => !said.has(u.at) && inputs(u).every((w) => !top(w) || part.has(w)))) firsts.add(first)
  }
  for (const v of vars) {
    if (!firsts.has(v)) continue
    const cycle = new Set([v.at, ...upstream(v)])
    const site = (u: number, met = meets.get(u) ?? 'top'): Input[] =>
      met === 'top' ? [] : (ups.get(u) ?? []).filter((b) => heldBelow(met, stripMax(b.type))).slice(0, 1).map((bound) => ({ held: met, bound, kind: 'meet' }))
    const apart = apartOf([...cycle].flatMap((u) => [...inputsOf(byAt.get(u) as FlowVar, 'parts', cycle), ...site(u)]).filter((i) => i.held !== 'top'))
    problems.set(v.at, apart.length > 0 ? problem(apart) : { kind: 'none', one: shown('top', v.at), other: shown('top', v.at) })
  }
  const types = new Map(vars.map((v) => [v.at, value(v.at) === 'top' ? RECOVERY : typeof value(v.at) !== 'string' ? (value(v.at) as ResolvedType) : v.given]))
  // (those of no type a refused value flows into)
  const refused = new Set([...reaching((u) => !!u.refused, inputs)].filter((at) => value(at) === 'top'))
  return { types, problems, refused }
}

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
    const own = (path ? `${path}__${decl.name}` : decl.name).replace(/[^a-zA-Z0-9_]/gu, '_')
    const ownTitle = title ? `${title} > ${decl.name}` : decl.name
    const nested = decl.children.filter((c): c is AST.TestDecl => c.kind === 'TestDecl')
    for (const child of nested) visit(child, own, ownTitle)
    if (nested.length === 0) found.push({ decl, exportName: `${TEST_EXPORT_PREFIX}${own}`, title: ownTitle })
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
// the tests it holds.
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
// key of its arguments (max<u32>). The key of a large struct type runs to
// kilobytes, so a long one is cut and told apart by a hash of the whole.
function instanceName(generic: string, key: string, taken: (name: string) => boolean): string {
  const prefix = `${generic}<`
  const suffix = '>'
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

// The name a function was declared with, from the name it is known by: an
// import that cannot be called is known with a % first (callableName).
export function declaredName(name: string): string {
  return name.startsWith('%') ? name.slice(1) : name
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
    return { ...t, fields }
  })
}

export function forNames(binding: AST.ForBinding): { name: string; offset: number; index: boolean }[] {
  const { span, value, index } = binding
  // (the value's name stands last, after a & before it)
  if (index === null) return [{ name: value, offset: span.end - value.length, index: false }]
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
  'PrimitiveType', 'PointerType', 'IndexedType', 'CompositeType',
  'TypeRef', 'TypeApply', 'TypeType', 'BoundType', 'FuncType', 'OptionalType',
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
  return `'${op}' cannot be applied to ${typeToString(left)} and ${typeToString(right)}`
}

// Why an optional pointer or slice is not its plain form:
// it may be none, until it is resolved. Null for any other two types.
function unresolvedOptional(from: ResolvedType, to: ResolvedType): string | null {
  if (!isOptional(from) || isOptional(to) || !typeAssignable(to, unwrapOptional(from))) return null
  return `it may be none — resolve it with 'if let' or '??' first`
}

// Why an operator can't take an operand of this type, or null when it can.
function operandProblem(op: string, type: ResolvedType): string | null {
  const t = unwrap(type)
  if (t.kind === 'comptime_float' || isFloat(t)) {
    const integerOnly = op === '%' || BITWISE_OPS.has(op) || SHIFT_OPS.has(op)
    return integerOnly ? `'${op}' needs integer operands, not ${typeToString(type)}` : null
  }
  if (isBool(t)) {
    const boolean = op === '==' || op === '!=' || BITWISE_OPS.has(op)
    return boolean ? null : `'${op}' cannot be applied to bool: cast it to an integer first`
  }
  const wide = t.kind === 'primitive' && (byteSize(t) ?? 0) >= 16
  if (wide && (op === '/' || op === '%')) {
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
  // A type parameter of a number class casts to and from any number type
  // (8.3), which each instance checks as the cast it is
  if (f.kind === 'param' || t.kind === 'param') {
    if (typeEquals(f, t)) return null
    const numbered = (x: ResolvedType) => (x.kind === 'param' ? classNumbers(x.class) !== null : (x.kind === 'primitive' && !isBool(x)) || isComptimeNumber(x))
    if (numbered(f) && numbered(t)) {
      // ... where it is that cast for every type of the class
      const each = (x: ResolvedType): ResolvedType[] => (x.kind === 'param' ? (classNumbers(x.class) ?? []) : [x])
      for (const a of each(f)) {
        for (const b of each(t)) {
          const problem = castProblem(a, b)
          if (!problem) continue
          const why = problem.includes(':') ? problem.slice(problem.indexOf(':')) : ''
          return `${cannot} where ${f.kind === 'param' ? f.name : (t as ParamRT).name} is ${typeToString(f.kind === 'param' ? a : b)}${why}`
        }
      }
      return null
    }
    const param = (f.kind === 'param' ? f : t) as ParamRT
    return `${cannot}: a type parameter casts to and from a number where it is num, int or float${classNumbers(param.class) === null ? `: declare comptime ${param.name}: ${including([param.class, 'num'])}` : ''}`
  }
  // An enum is cast to its own type alone: it is no number, and no number
  // is one of its values.
  if (f.kind === 'enum' || t.kind === 'enum') {
    if (f.kind === 'enum' && t.kind === 'enum' && typeEquals(f, t)) return null
    return f.kind === 'enum' ? `${cannot}: an enum is no number; take it apart with if let` : `${cannot}: an enum value is made by naming its variant`
  }
  // No number is an optional: none is written none (reference 2.5)
  if (isOptional(t) && f.kind !== 'pointer' && f.kind !== 'slice') {
    return `${cannot}: none is written none${t.kind === 'pointer' ? `, and an address is made a plain pointer, x as ${typeToString(unwrapOptional(t))}` : ''}`
  }
  // A ?*T is no number: whether it is none is part of it
  if (f.kind === 'pointer' && isOptional(f) && t.kind !== 'pointer') return `${cannot}: it may be none — resolve it with 'if let' or '??' first`
  if (!single(f) || !single(t)) {
    const same = !single(f) && !single(t) && typeAssignable(to, from) && sameRepresentation(f, t)
    return same ? null : cannot
  }
  const wide = (x: ResolvedType) => x.kind === 'primitive' && (byteSize(x) ?? 0) >= 16
  const float = (x: ResolvedType) => isFloat(x) || x.kind === 'comptime_float'
  if ((wide(f) && float(t)) || (float(f) && wide(t))) return `${cannot}: not supported yet`
  // An address is no float (#200), and an optional pointer may be none (#199)
  if ((f.kind === 'pointer' && float(t)) || (float(f) && t.kind === 'pointer')) return `${cannot}: an address is no float — cast through u32, (x as u32) as ${typeToString(to)}`
  if (f.kind === 'pointer' && isOptional(f) && t.kind === 'pointer' && !isOptional(t)) {
    return `${cannot}: it may be none — resolve it with 'if let' or '??' first`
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

// A constant as it is written, to be cast to an address: in parentheses
// where it is more than a literal or a name (256 + 4)
function addressCast(expr: AST.Expr, value: bigint, source: string | undefined): string {
  const e = ungrouped(expr)
  if (!source) return String(value)
  const text = source.slice(e.span.start, e.span.end)
  return e.kind === 'LiteralExpr' || e.kind === 'IdentExpr' ? text : `(${text})`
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
// `none`, the literal, in parentheses too
export function isNoneLiteral(expr: AST.Expr): boolean {
  const e = ungrouped(expr)
  return e.kind === 'LiteralExpr' && e.value.kind === 'none'
}

function sameRepresentation(from: ResolvedType, to: ResolvedType): boolean {
  const a = unwrap(from)
  const b = unwrap(to)
  // A slice is two values, a pointer one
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

// One branch of an if, with the type of its value.
type Branch = { body: AST.FuncBody | AST.Expr; type: ResolvedType }

// A name a pattern binds: its type, and where it is written
type Binding = { name: string; type: ResolvedType; at: number }

// The if let chains with no else that take every variant of an enum apart:
// no value falls through one (exprTerminates). A check keeps its own
// (CheckContext.exhaustive).
type Exhaustive = { has(chain: AST.IfExpr): boolean }

// The branches of an if that always runs one of them: one with an else, or
// a chain of if lets that takes every variant of an enum apart. Null for
// any other, which may run none.
function completeBranches(expr: AST.IfExpr, exhaustive: Exhaustive): AST.Block[] | null {
  const branches = [expr.thenBranch, ...expr.elifs.map((elif) => elif.thenBranch)]
  if (expr.else_) return [...branches, expr.else_]
  return exhaustive.has(expr) ? branches : null
}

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
      case 'PatternAssign': {
        const st = node as AST.PatternAssign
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
// binding of a `for`, an `if let` or an `elif let` around the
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
  const matchedNames = (p: AST.LetPattern): string[] => patternBindings(p).map((b) => b.name)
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
      case 'PatternAssign': {
        const st = node as AST.PatternAssign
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
  const matched = (p: AST.LetPattern, at: number, block: AST.Span) => {
    for (const b of patternBindings(p, at)) add(b.name, b.at, block)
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
      case 'Block':
        for (const st of (node as AST.Block).stmts) walk(st, (node as AST.Block).span)
        return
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
    }
    for (const child of codeEntries(node)) walk(child, block)
  }
  if (Array.isArray(body)) {
    for (const item of body as readonly AST.TestItem[]) {
      if (item.kind === 'FuncDecl' && item.ident && !isGenericDecl(item)) add(item.ident, nameAt(item), span, item)
      else if (STATEMENT_KINDS.has(item.kind)) walk(item, span)
    }
  } else {
    walk(body, (body as AST.FuncBody).kind === 'Block' ? (body as AST.FuncBody).span : span)
  }
  return names
}

// Whether an if may run one of its branches whatever happens, before it is
// checked: it has an else, or each branch takes a variant apart, and they
// may name every variant between them (checkIfChain).
function mayComplete(expr: AST.IfExpr): boolean {
  return !!expr.else_ || [expr, ...expr.elifs].every((arm) => arm.pattern && arm.pattern.kind !== 'binding')
}

// The kinds of statement, which a test's body holds among its declarations
const STATEMENT_KINDS: ReadonlySet<string> = new Set<AST.Statement['kind']>([
  'LetStmt', 'PatternAssign', 'WhileStmt', 'ForStmt', 'LoopStmt', 'ReturnStmt', 'BreakStmt',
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

// What a name a `for` or an `if let` cannot bind is, as the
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

// A name a pattern binds twice, `Rgb(r, r, _)`, is refused as a name that
// clashes is, said through `error`; the names given back are declared once,
// as refused values (onceEach).
function boundTwice(pattern: AST.LetPattern, kind: BindingKind, clashes: Set<string>, error: (message: string) => void, where: (at: number) => string): string[] {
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
    error(`'${name}' is already declared: an if let binding cannot reuse the name of another in its pattern${where(seen)}`)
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

// The let pattern that takes apart what a struct pattern names: (x, y)
function structPatternHint(pattern: AST.LetPattern & { kind: 'constructor' }): string {
  return `(${pattern.elements.map((e, i) => (e.kind === 'positional' ? (e.pattern.kind === 'binding' ? e.pattern.name : `_${i}`) : `${e.field}:`)).join(', ')})`
}

// The names an if let pattern binds, with where each is defined: where the
// name stands, a field written alone's too (`at`, where its branch starts,
// for a pattern made without places)
function patternBindings(pattern: AST.LetPattern, at = 0): { name: string; at: number }[] {
  switch (pattern.kind) {
    case 'binding':
      return [{ name: pattern.name, at: pattern.span?.start ?? at }]
    case 'constructor':
      return pattern.elements.flatMap((e) => {
        const b = partBinding(e)
        return b ? [{ name: b.name, at: e.kind === 'namedShort' ? (e.span?.start ?? at) : b.at }] : []
      })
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
// The operands of an operator whose value is a register of its operands'
// type (an arithmetic, bitwise or shift operator's value, a negation, a
// complement), each a register of that type too; null for any other value
function registerOperands(expr: AST.Expr): AST.Expr[] | null {
  if (expr.kind === 'UnaryExpr') return expr.op === '-' || expr.op === '~' ? [expr.operand] : null
  if (expr.kind !== 'BinaryExpr') return null
  if (ARITHMETIC_OPS.has(expr.op)) return [expr.left, expr.right]
  return SHIFT_OPS.has(expr.op) ? [expr.left] : null
}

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
// branches of an if `expr` is.
function givesNamedLiteral(expr: AST.Expr): boolean {
  const value = ungrouped(expr)
  if (value.kind === 'IfExpr') {
    const bodies = [value.thenBranch, ...value.elifs.map((elif) => elif.thenBranch), value.else_]
    return bodies.some((body) => body !== null && bodyGivesNamedLiteral(body))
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
    else if (cp < 0x20 || cp === 0x7f) out += `\\x${cp.toString(16).padStart(2, '0')}`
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
        return v.kind === 'none' ? 'none' : String(v.value)
      }
      case 'ArrayExpr':
        return `[${e.elements.map(text).join(', ')}]`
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
    (t.kind === 'array' && !!t.sizes?.some((s) => s === '!'))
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
  const block = (b: AST.Block): AST.Block | null => {
    if (exits(b)) return b
    const last = b.stmts.at(-1)
    if (last?.kind !== 'ExpressionStmt') return null
    const e = projectBranches(last.expr, path, exits)
    return e && { ...b, stmts: [...b.stmts.slice(0, -1), { ...last, expr: e }] }
  }
  const body = (b: AST.FuncBody): AST.FuncBody | null => {
    if (b.kind === 'Block') return block(b)
    if (exits(b)) return b
    const e = projectBranches(b.expr, path, exits)
    return e && { ...b, expr: e }
  }
  // An if with an else, or a chain of variant patterns that may name every
  // variant (mayComplete)
  if (u.kind === 'IfExpr' && mayComplete(u)) {
    const then = block(u.thenBranch)
    const elifs = u.elifs.map((elif) => {
      const b = block(elif.thenBranch)
      return b && { ...elif, thenBranch: b }
    })
    const otherwise = u.else_ ? block(u.else_) : null
    if (!then || (u.else_ && !otherwise) || elifs.some((b) => !b)) return null
    return { ...u, thenBranch: then, elifs: elifs as AST.ElifBranch[], else_: otherwise }
  }
  return null
}

// Each value of `l op r` where one of them is an if of constants,
// computed exactly; null where one can't be (a quotient by 0), or there
// would be too many.
// Whether an array literal with no type of its own is a part of a type
function holdsComptimeArray(type: ResolvedType): boolean {
  if (type.kind === 'comptime_array') return true
  return type.kind === 'tuple' && type.fields.some((f) => holdsComptimeArray(f.type))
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

// The expressions an if gives its value from, through its branches; the
// expression itself where it is no if
function branchTails(expr: AST.Expr): AST.Expr[] {
  const e = ungrouped(expr)
  if (e.kind !== 'IfExpr') return [expr]
  const out: AST.Expr[] = []
  for (const body of [e.thenBranch, ...e.elifs.map((b) => b.thenBranch), ...(e.else_ ? [e.else_] : [])]) {
    const tail = bodyValue(body)
    if (tail) out.push(...branchTails(tail))
  }
  return out
}

// The expression a branch takes its value from, if it ends in one.
// The value each branch of an if ends in, or null where one ends in none
// (a branch that always exits has none to give)
function ifValues(e: AST.IfExpr): AST.Expr[] | null {
  const values = [e.thenBranch, ...e.elifs.map((b) => b.thenBranch), ...(e.else_ ? [e.else_] : [])].filter((b) => !alwaysExits(b)).map(bodyValue)
  return values.length > 0 && values.every((v) => v !== null) ? (values as AST.Expr[]) : null
}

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

// Whether a type is written on an expression, through parentheses:
// ((a + b)):f32, ((x:u8)).
function hasAnnotation(expr: AST.Expr): boolean {
  for (;;) {
    if (expr.kind === 'AnnotationExpr') return true
    if (expr.kind !== 'GroupExpr') return false
    expr = expr.expr
  }
}

// Whether a literal holds constants only, so that a data can hold it:
// numbers, strings, and arrays, repeats and tuples of them.
// A repeat's count is one where it is written as a number: in an instance a
// comptime parameter's number stands where its name is written, which no
// module-level data sees (text gives what the source writes).
function constantLiteral(expr: AST.Expr, text?: (e: AST.Expr) => string | null, atModule?: (name: string) => boolean): boolean {
  const e = ungrouped(expr)
  const each = (x: AST.Expr): boolean => constantLiteral(x, text, atModule)
  switch (e.kind) {
    case 'LiteralExpr':
      return true
    case 'AnnotationExpr':
      // (a type written on it is named where the data is: not a T)
      return each(e.expr) && (!atModule || writtenTypeNames(e.type).every(atModule))
    case 'UnaryExpr':
      return e.op === '-' && each(e.operand)
    case 'ArrayExpr':
      return e.elements.every(each)
    case 'RepeatExpr':
      return each(e.value) && e.count.kind === 'LiteralExpr' && /^(0x[0-9a-f_]+|[0-9_]+)$/i.test((text?.(e.count) ?? '0').trim())
    case 'TupleExpr':
      // (a field written v: reads the variable v, which no data sees)
      return e.elements.every((el) => !!el.value && each(el.value))
    case 'CallExpr':
      // (a constructor a data can name: not a type parameter, T(1, 2))
      return e.callee.kind === 'IdentExpr' && /^[A-Z]/.test(e.callee.name) && (atModule?.(e.callee.name) ?? true) && e.args.every((a) => !!a.value && each(a.value))
    default:
      return false
  }
}

// The enum a type holds, by value: in an array, a field or a payload
function holdsEnum(type: ResolvedType): ResolvedType | null {
  const t = unwrap(type)
  if (t.kind === 'enum') return type
  if (t.kind === 'array') return holdsEnum(t.element)
  if (t.kind === 'tuple') {
    for (const f of t.fields) {
      const found = holdsEnum(f.type)
      if (found) return found
    }
  }
  return null
}

// What a string's bytes cannot fill: a float element, an address in a
// struct (a pointer or a slice field), or an extern struct with padding,
// which is zeros (9.6). (An address a string is given for by itself is
// refused where strings are.)
function notBytes(type: ResolvedType, inStruct = false, inRow = false): ResolvedType | null {
  const t = unwrap(type)
  if (t.kind === 'pointer' || t.kind === 'slice') return inStruct || inRow ? type : null
  // Elements by themselves are integers; a struct's fields fixed-width numbers
  if (t.kind === 'primitive' && !inStruct && (t.name === 'f32' || t.name === 'f64')) return type
  // (Rows of addresses are addresses as much as a struct's fields are)
  if (t.kind === 'array') return notBytes(t.element, inStruct, inRow || unwrap(t.element).kind === 'array')
  if (t.kind === 'tuple') {
    const fields = t.fields.reduce((n, f) => n + (byteSize(f.type) ?? 0), 0)
    if (t.extern && byteSize(t) !== fields) return type
    for (const f of t.fields) {
      const found = notBytes(f.type, true)
      if (found) return found
    }
  }
  return null
}

// The first variants of an enum, as written in a literal of them
function variantNames(type: ResolvedType): string {
  const t = unwrap(type)
  return t.kind === 'enum' ? t.variants.slice(0, 2).map((v) => v.fields?.length ? `${v.name}(...)` : v.name).join(', ') : ''
}

// Whether every number in a type is the one a literal alone is (i32, f64),
// so that a data of the literal alone has the type
// (a type that holds a pointer to itself is walked once: type Node =
// (v: i32, next: ?*Node))
function defaultNumbers(type: ResolvedType, seen = new Set<ResolvedType>()): boolean {
  const t = unwrap(type)
  if (seen.has(t)) return true
  seen.add(t)
  switch (t.kind) {
    case 'primitive':
      return t.max === undefined && ['i32', 'f64', 'bool'].includes(t.name)
    case 'pointer':
      return defaultNumbers(t.pointee, seen)
    case 'slice':
    case 'array':
      return defaultNumbers(t.element, seen)
    case 'tuple':
      return t.fields.every((f) => defaultNumbers(f.type, seen))
    default:
      return false
  }
}

// Whether a literal holds a number with no type written on it, which a data
// declared of the literal alone would give a type of its own
function untypedNumber(expr: AST.Expr): boolean {
  const e = ungrouped(expr)
  switch (e.kind) {
    case 'LiteralExpr':
      return e.value.kind !== 'string'
    case 'AnnotationExpr':
      return false
    case 'UnaryExpr':
      return untypedNumber(e.operand)
    case 'ArrayExpr':
      // (one element with a type gives it to the others: [1:u32, 2])
      return e.elements.length > 0 && e.elements.every(untypedNumber)
    case 'RepeatExpr':
      return untypedNumber(e.value)
    case 'TupleExpr':
      return e.elements.some((el) => !!el.value && untypedNumber(el.value))
    default:
      return false
  }
}

// Whether a type is laid out with a count or a terminator, which a data
// of the literal alone is not: its type is written for it
function laidWithFrame(type: ResolvedType | undefined): boolean {
  const u = type && unwrap(type)
  return !!u && u.kind === 'pointer' && framedArray(u) !== null
}

// The names a type written in the source refers to (Point, T)
function writtenTypeNames(type: unknown): string[] {
  if (!type || typeof type !== 'object') return []
  if (Array.isArray(type)) return type.flatMap(writtenTypeNames)
  const t = type as { kind?: unknown; name?: unknown }
  const own = t.kind === 'TypeRef' && typeof t.name === 'string' ? [t.name] : []
  return [...own, ...Object.entries(type).flatMap(([k, v]) => (k === 'span' ? [] : writtenTypeNames(v)))]
}

// What to declare for a writable cell outside data: the data of the literal
// written, where it is constants, or a cell its values are stored into.
function declaredCell(expr: AST.Expr, written: string, text?: (e: AST.Expr) => string | null, type?: ResolvedType, atModule?: (name: string) => boolean): string {
  // (a data is never none: its type is the plain pointer or slice)
  const u = type && unwrap(type)
  const plain = u && (u.kind === 'pointer' || u.kind === 'slice') && u.optional
    ? { ...u, optional: false } as ResolvedType
    : type
  const typed = plain && (untypedNumber(expr) || laidWithFrame(plain)) ? `: ${typeToString(plain)}` : ''
  return constantLiteral(expr, text, atModule) ? `declare a cell, \`data name${typed} = ${written}\`, and use its name` : 'declare a `data` cell, store the values into it and use its name'
}

// Whether a value of a type held in memory has a bool in it: a bool, or an
// array, tuple or struct with one.
function holdsBool(type: ResolvedType): boolean {
  const t = unwrap(type)
  if (t.kind === 'primitive') return t.name === 'bool'
  if (t.kind === 'array') return holdsBool(t.element)
  if (t.kind === 'tuple') return t.fields.some((f) => holdsBool(f.type))
  if (t.kind === 'enum') return t.variants.some((v) => (v.fields ?? []).some((f) => holdsBool(f.type)))
  return false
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
  if (expr.kind !== 'IfExpr') return false
  const branches = completeBranches(expr, exhaustive)
  return !!branches && branches.every((b) => bodyTerminates(b, exhaustive))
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
    }
  }
  visitBody(body)
  return found
}

// A literal as the packer lays it out: through parentheses and the types
// written on it
function bareLiteral(expr: AST.Expr): AST.Expr {
  let e = ungrouped(expr)
  while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
  return e
}
