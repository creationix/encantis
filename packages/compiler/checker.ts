// Type checker for Encantis
// Produces a TypeCheckResult with concrete types attached to all AST nodes

import { type Amount, amountOf, anyAmount, computedAmount, fixedAmount, givenAmount, sameAmount, setAmount } from './amounts'
import type * as AST from './ast'
import { argValue, partBinding, ungroupedType, walkExpr } from './ast'
import { aliasesOf, isSourceImport, resolveModulePath } from './loader'
import { laidOutElements, oversized, placedSizes } from './data-pack'
import { posix } from 'path'
import { BUILTIN_NAMES, f32Of, nanBitsAt } from './utils'
import { numberReach, type Reach } from './reach'
import { holdsBrand, writer } from './written'
import {
  flatSuffixes,
  funcIn,
  type ResolvedType,
  type ForwardRefRT,
  type ResolvedField,
  type FieldPlace,
  type ArrayRT,
  type LiteralType,
  type LiteralValue,
  type ArraySize,
  type PointerRT,
  type PrimitiveRT,
  type TupleRT,
  type FuncRT,
  primitive,
  pointer,
  slice,
  array,
  ptrArray,
  manyPointer,
  tuple,
  func,
  field,
  VOID,
  comptimeInt,
  literalType,
  INTEGER_LITERAL_RANGE,
  literalFits,
  comptimeFloat,
  named,
  named as typeNamed,
  forwardRef,
  floatText,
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
  granted,
  integerBounds,
  maybeSlices,
  sizeOfElement,
  sameLength,
  elementSize,
  MAX_PARAM_REGISTERS,
  MAX_RESULT_REGISTERS,
  MAX_FUNCTION_REGISTERS,
  MAX_MODULE_GLOBALS,
  MAX_MODULE_IMPORTS,
  MAX_MODULE_EXPORTS,
  watSafe,
  typeAssignable,
  unwrap,
  unwrapToCut,
  pointeeArray,
  isFloat,
  isInteger,
  isSigned,
  isNumeric,
  isLiteralType,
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
  fieldByteOffset,
  fieldIndex,
  fieldNamed,
} from './types'
import type { ParamRT, TypeClass } from './types'
import { elementAt, NUMBERS, rangeCount, rangeOf, rangeSlice, strideOf, viewCount } from './ranges'
import { addSums, constantSum, mulSums, sameSum, sumKey, valueSum, type Linear, type Reads } from './linear'

// === Symbol Table ===

type NumericValue =
  | { kind: 'int'; value: bigint }
  // f32: a literal's own f32, where it is not the f32 nearest `value`
  // (AST.LiteralValue)
  | { kind: 'float'; value: number; f32?: number; nanBits?: bigint }

// Compile-time constant value: what a def is bound to, and what a comptime
// parameter is given
export type ComptimeValue =
  | NumericValue
  | { kind: 'bool'; value: boolean }
  | { kind: 'type'; type: ResolvedType }  // the argument of `comptime T: type`
  // The argument of a comptime function parameter: a function of the module,
  // by the name it is called by
  | { kind: 'func'; name: string; type: ResolvedType & { kind: 'func' }; shown?: string }

// What only static storage holds (a global's initial value, a value in data),
// as it depends on where data lies (3.3): nothing else reads one.
export type AddressValue =
  // The address of data, by its id (the key of its place, literalRefs)
  | { kind: 'data_ptr'; id: number; signed?: boolean }
  // What is worked out from where data lies, known once the module is laid
  // out: a number or an address, and for a slice, or a pointer to an array
  // of a known length, how many elements are there
  | { kind: 'laid'; at: (place: (id: number) => number) => NumericValue; len?: bigint }

// The value of an expression of static storage
export type StoredValue = ComptimeValue | AddressValue

type ConstantPart = StoredValue | ConstantPart[]

export type Symbol =
  | { kind: 'type'; type: ResolvedType; unique: boolean }
  // `alias`: a comptime function parameter inside an instance, which stands
  // for the function of that name, and `shown`, how its label shows that
  // function (ComptimeValue). `host`: imported from the host, whose
  // results come in from outside the module.
  // `nested`: a function declared in a body (reference 3.4). `sets`: what a
  // call of it captures and writes (N13). `inline`: declared `inline func`,
  // each call of it compiled as its body put in at the call (3.5), here or
  // in a module that imports it.
  | { kind: 'func'; type: ResolvedType & { kind: 'func' }; alias?: string; host?: true; nested?: NestedFunc; sets?: CaptureSets; shown?: string; inline?: true }
  // `fromHost`: imported from the host, which gives its value once: an
  // immutable wasm global, read-only here
  | { kind: 'global'; type: ResolvedType; fromHost?: true }
  // `valueParam`: a comptime value parameter's name inside an instance (see
  // bindComptimeValues)
  // exact: the number it is in a length, where its value wraps none
  // (exactly), or why it is none there (noNumber)
  | { kind: 'def'; type: ResolvedType; value: StoredValue; exact?: ComptimeValue | NoNumber; valueParam?: true }
  // `binding`: a variable a `for` or an `if let` binds, which
  // its body alone sees; a `let` has none
  | { kind: 'local'; type: ResolvedType; binding?: BindingKind }
  | { kind: 'param'; type: ResolvedType }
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
  from: Instance | null // the instance whose body first asked for it
  reach?: (node: unknown) => Reach // what its numbers reach (saidByDeclaration)
  wrapped: string | null // what was written there for a value parameter whose arithmetic wrapped (wrappedArgument)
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
  // `inline`: the inline functions whose bodies asked for it, which is asked
  // for where one of them is put in (3.5)
  askedBy: { module: boolean; program: boolean; tests: Set<string>; inline: Set<AST.FuncDecl> }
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
// grow with the look and not with the module. ofOne: how often the look at a
// generic's declaration had an error with one number that it had not with another.
export const lookChecks = { appendOnly: false, taken: 0, ofOne: 0 }

// What the looks being made have marked as said, as a way to take each mark
// back (see unsaid): null outside a look.
// A declaration's check makes the marks of a look `again`, where it says what
// the look found.
type Mark = { undo: () => void; again: () => void }
let lookMarks: Mark[] | null = null
function marked(undo: () => void, again: () => void = () => {}): void {
  lookMarks?.push({ undo, again })
}

// What a look at a generic nothing instantiates (onlyNames) made in any
// module's context that a look at real types would keep: an application of
// a generic type, made of its stand-ins. Null outside such a look.
let probeMarks: (() => void)[] | null = null

// Whether the look being made is the declaration check of a generic with a
// value parameter (checkGenericBody)
let sampledLook = false

// The look at a generic's body being made (probe): whether there is one, the
// size it gives a type parameter, and whether that size was used. The generics
// and generic types of other modules the body uses are resolved in those
// modules, so this is the look's and not a module's (#671).
const sampling = { on: false, size: 1n, used: false }

// An error of the look a declaration check makes, and the module it is in:
// that of a generic the body uses, for one in its signature (#671)
type LookError = { in: CheckContext; error: TypeError }
let lookErrors: LookError[] | null = null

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
  // The parts of each variable it writes, by the variable's id: a path from
  // the variable (writtenPath), empty for all of it
  parts: WrittenParts
}

type WrittenParts = Map<number, Map<string, string[]>>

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
  written: WrittenParts
  called: CaptureSets[]
}

// A call of a nested function, or of an instance that threads captures:
// the name it calls, and the variables it passes after its arguments and
// assigns back from its results (N23)
export interface NestedCall extends Omit<CaptureSets, 'parts'> {
  callee: string
  // The callee's own results, which the call's value is
  returns: ResolvedType[]
}

// A function being checked: a function of the module, an instance, a test's
// function, a function of a test, or a nested function
// A loop or do around a statement, which a break or continue can go to
interface BranchTarget {
  kind: 'loop' | 'do'
  label: AST.Label | null
}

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
  // The comparisons in it of each place, by its key (placeKey)
  compared?: Map<string, Set<AST.Expr>>
  body: AST.FuncBody | readonly AST.TestItem[]
  nested: NestedFunc | null
  instance: Instance | null
  // In a test, at any depth: its messages say "inside a test"
  inTest: boolean
  // The names it declares itself, wherever in it (see ownNamesOf)
  ownNames?: Map<string, OwnName[]>
  // A repeat whose count could depend on the probe's sample numbers.
  sampledRepeat?: boolean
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

// Where what a comparison says of a variable holds: before `cut`, its first
// assignment after the comparison, in the function and deferred expression
// the comparison is in
interface Held {
  sym: Symbol | undefined
  cut: number
  frame: FuncFrame | null
  deferDepth: number
}

// A variable's range where a comparison narrows it (Ranged Integers)
interface Narrowed extends Held {
  type: ResolvedType
}

// A comparison of a place that doesn't narrow (a global, a field or an
// element in memory, by its text, or a signed variable), for the message of
// a use that would need it to
interface Compared extends Held {
  bound: bigint
  // The first call after the comparison, which may change what is in memory
  // or a global
  called: number
}

// What a comparison says of two sums (linear.ts): that one is at most the
// other. `said` is how the program wrote them, or the range whose fill or
// copy limited its count.
interface Order {
  low: Linear
  high: Linear
  said: { compared: [string | null, string | null] } | { filled: string | null }
}
interface Ordered extends Order, Held {
  // All that the two sums read
  reads: Linear
  next: (part: readonly string[][], at: number, within?: boolean) => number
  from: number
}
// What a variable was last given, where that is a sum
interface Given extends Held {
  sum: Linear
}

interface InitialRanges {
  declared: ResolvedType
  value: ResolvedType
  ranges: Map<string, bigint>
  writes: PartWrite[]
}
interface PartWrite { key: string; text: string; type: ResolvedType | null }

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
  expr: AST.Expr      // The literal expression (writable where `mut` or in TypeCheckResult.writable)
  // Whether the literal is the one value of a cell (`&5`, `data d: *[]u8 =
  // "ab"`), laid out as the one element of an array is, and not an array's
  // elements: [1, 2] in a *[]u8 is the slice the cell holds
  cell?: boolean
  // `data name @ address`: where it is placed
  at?: number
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
  // Folded expressions and the scalar parts of constant initializers.
  constants: Map<AST.Expr, StoredValue>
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
  // Index expressions whose index is known to be in range of a length: if let
  // and ?? on one, or on its address, have no test to make.
  proven: Set<AST.IndexExpr>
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
  // The literals with no `mut` written that are writable data all the same,
  // given for a *mut T or a []mut T: each has bytes of its own.
  writable: Set<AST.Expr>
  // Ranges assigned one value that every element of them gets (a fill,
  // `p[a..b] = v`), as opposed to the elements of an array to copy in.
  fills: Set<AST.SliceExpr>
  // Range copies whose lengths are not both known when the program is
  // compiled: they are compared when it runs, and a copy of a length other
  // than its range's traps before anything is written.
  lengthChecked: Set<AST.SliceExpr>
  // Range assignments whose count is no more than the length of a slice of
  // elements as wide, or of an array: memory holds its bytes
  countFits: Set<AST.SliceExpr>
  // The if let chains with no else that take every variant of an enum
  // apart: a tag none of them names traps
  exhaustive: { has(chain: AST.IfExpr): boolean }
  // Operations known to trap once their operands have been evaluated.
  traps: { has(node: AST.Statement | AST.Expr): boolean }
  // Index of the first condition that always exits, if any. The bodies
  // before it are the only ones that can supply values or range proofs.
  exitingCondition: { get(chain: AST.IfExpr): number | undefined }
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
  askedBy: { readonly module: boolean; readonly program: boolean; readonly tests: ReadonlySet<string>; readonly inline: ReadonlySet<AST.FuncDecl> }
  readonly requests: readonly InstanceInfo[]
}

// One InstanceInfo for each instance, whichever module's result lists it or
// asks for it
const instanceInfos = new WeakMap<Instance, InstanceInfo>()
function instanceInfo(inst: Instance): InstanceInfo {
  let info = instanceInfos.get(inst)
  if (!info) {
    info = {
      of: inst.of, decl: inst.decl, name: inst.name, label: inst.label, args: inst.args,
      askedBy: inst.askedBy,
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
// and that has a value that is or holds one, in any module of the build, is
// that error, once, at the declaration. The memory is the first declared: a
// second declaration is refused for that alone.
function refuseMemoryOfNoPages(modules: readonly CheckContext[]): void {
  const declared = modules.find((ctx) => ctx.memoryAt !== null)
  if (declared?.memoryPages !== 0) return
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
  const opts = options ?? {}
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
  ctx.finishRangeHints()
  ctx.refuseMutCells(module)
  ctx.refuseIdleMut()
  ctx.refuseInlineCycles(module)
  ctx.foldTypedConstants()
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
  const usedInTests = ctx.options.includeTests === false ? usedByTests(module) : undefined
  for (const [name, defOffset] of ctx.symbolDefOffsets) {
    if (exportedNames.has(name) || usedInTests?.has(name) || usedInTests?.has(defOffset)) continue
    const refs = ctx.references.get(defOffset)?.filter((at) => !ctx.importedAgain.has(at))
    if (refs && refs.length === 0) {
      const sym = ctx.moduleScope.symbols.get(name)
      if (sym && (sym.kind === 'func' || sym.kind === 'generic' || sym.kind === 'def' || sym.kind === 'global')) {
        warnings.push({ offset: defOffset, message: `'${declaredName(name)}' is never used` })
      }
    }
  }

  // A nested function nothing calls or gives (N20). In a generic's body the
  // first instance stands for the generic, as it does for the editor.
  for (const nested of ctx.nestedFuncs.values()) {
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
    proven: ctx.proven,
    addressed: ctx.addressed,
    cells: ctx.cells,
    writable: ctx.writable,
    fills: ctx.fills,
    lengthChecked: ctx.lengthChecked,
    countFits: ctx.countFits,
    exhaustive: ctx.exhaustive,
    traps: ctx.traps,
    exitingCondition: ctx.exitingCondition,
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

/**
 * Check if a type is fully concrete (no comptime types).
 */
export function isConcreteType(t: ResolvedType): boolean {
  const u = unwrapToCut(t)

  switch (u.kind) {
    case 'comptime_int':
    case 'comptime_float':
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

// One application of a generic type, as Ring(8, u32), and the uses it is
// required from
type Applying = { shown: string; from: { offset: number; in: CheckContext }[] }

class CheckContext {
  source?: string
  types = new Map<string, ResolvedType>()
  exprTypes = new Map<AST.Expr, ResolvedType>()
  coercions = new Map<AST.Expr, ResolvedType>()
  constants = new Map<AST.Expr, StoredValue>()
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
  // The element type of an unproven index of pointers or slices, which is
  // read as its optional: an element that is an optional already is that (#624)
  private unprovenElement = new WeakMap<AST.IndexExpr, ResolvedType>()
  lookUnproven: AST.IndexExpr[] = []
  proven = new Set<AST.IndexExpr>()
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
  // The literals that have a place in memory, or are the value of a `data`,
  // which lays them out itself: not among those placeInferredStrings places
  private readonly laid = new Set<AST.Expr>()
  private readonly laidLog: AST.Expr[] = []
  private markLaid(literal: AST.Expr): void {
    if (this.laid.has(literal)) return
    this.laid.add(literal)
    this.laidLog.push(literal)
  }
  // See TypeCheckResult.writable
  readonly writable = new Set<AST.Expr>()
  private readonly writableLog: AST.Expr[] = []
  private markWritable(literal: AST.Expr): void {
    if (this.isMut(literal)) return
    this.writable.add(literal)
    this.writableLog.push(literal)
  }
  // Whether a literal is writable data: written `mut`, or given for a
  // mutable pointer or slice
  private isMut(expr: AST.Expr): boolean {
    return !!(expr as { mut?: boolean }).mut || this.writable.has(expr)
  }
  // The casts written right after &, `&p[k] as T` (see castPrecedence)
  underAddress = new WeakSet<AST.CastExpr>()
  // Range assignments that fill (see TypeCheckResult.fills)
  fills = new Set<AST.SliceExpr>()
  // Range copies of lengths compared at run time (see TypeCheckResult.lengthChecked)
  lengthChecked = new Set<AST.SliceExpr>()
  // Range assignments whose bytes fit (see TypeCheckResult.countFits)
  countFits = new Set<AST.SliceExpr>()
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
  private namedResults: string[] = []
  // Several results are filled in order, except by a literal with names.
  resultsInOrder: ResolvedType | null = null
  // The loops and dos open around the statement being checked, innermost
  // last, and how many were open at the innermost enclosing defer (null
  // outside one). A deferred expression can't return, or break or continue
  // a loop or do outside it. A nested function starts with none open: the
  // labels of the functions around it are only named in a message.
  targets: BranchTarget[] = []
  deferTargets: number | null = null
  outerLabels: string[] = []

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
  options: TypecheckOptions = {}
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
        const held = this.cells.get(expr) ?? this.exprTypes.get(expr)
        const wanted = held && held !== RECOVERY ? (['pointer', 'slice'].includes(unwrap(held).kind) ? held : pointer(held, true)) : undefined
        // (in a generic's body the type its numbers take is the instance's:
        // no one data declares it)
        const verbatim = constantLiteral(expr, (e) => this.textOf(e), (n) => this.moduleScope.symbols.has(n)) && (held || !untypedNumber(expr))
        const declare = verbatim ? `declare \`data name${this.dataTypeFor(expr, wanted)} = ${text}\` and use its name` : 'declare a `data` cell, store the values into it and use its name'
        this.error(expr.span.start, `\`${text}\` would be a writable cell, which only \`data\` declares: ${declare}, allocate the memory (lib/stack.ents), or drop \`mut\` where nothing writes it`)
        return
      }
      for (const [key, value] of Object.entries(n)) if (key !== 'span') walk(value)
    }
    walk(module.decls)
  }

  // The inline functions already said to call themselves (refuseInlineCycles)
  private readonly inlineCycles = new Set<AST.FuncDecl>()

  // An inline function's calls are its body put in (3.5): one that calls
  // itself, directly or through other inline functions, of this module or
  // another, would never end. Decided from the calls the checker recorded,
  // which are what codegen puts in (inlineCallsOf): the instances a body
  // calls, with the functions each was given. A generic is also walked as
  // it is written, by the names it calls, so that one nothing instantiates
  // is refused too. Said once for each such cycle, at the first call of it
  // in the body of the module's first function on it. Asked again when the
  // module is finalized again, it says nothing twice.
  refuseInlineCycles(module: AST.Module): void {
    const bodies = new Map<CheckContext, Map<string, InlineBody>>()
    const bodiesOf = (ctx: CheckContext) => {
      const known = bodies.get(ctx) ?? inlineBodies(ctx)
      bodies.set(ctx, known)
      return known
    }
    const calls = new Map<AST.FuncDecl, InlineCall[]>()
    const callsOf = (body: InlineBody) => {
      const known = calls.get(body.decl) ?? inlineCallsOf(body, bodiesOf)
      calls.set(body.decl, known)
      return known
    }
    for (const d of module.decls) {
      const decl = d.kind === 'FuncDecl' ? d : d.kind === 'ExportDecl' && d.item.kind === 'FuncDecl' ? d.item : null
      if (!decl?.inline || !decl.ident || this.inlineCycles.has(decl)) continue
      // The shortest way from the function back to itself
      const from = new Map<AST.FuncDecl, { prev: AST.FuncDecl; step: InlineCall }>()
      const queue: InlineBody[] = [{ decl, of: decl, owner: this, written: isGenericDecl(decl) }]
      let found = false
      for (let i = 0; i < queue.length && !found; i++) {
        for (const step of callsOf(queue[i])) {
          if (from.has(step.decl)) continue
          from.set(step.decl, { prev: queue[i].decl, step })
          if (step.decl === decl) {
            found = true
            break
          }
          queue.push(step)
        }
      }
      if (!found) continue
      const steps: InlineCall[] = []
      for (let at = from.get(decl); at; at = at.prev === decl ? undefined : from.get(at.prev)) steps.unshift(at.step)
      for (const step of steps) if (step.owner === this && step.decl === step.of) this.inlineCycles.add(step.decl)
      const said = steps.slice(0, -1).map((step) => `'${step.of.ident}'`)
      this.errors.push({ offset: steps[0].at, message: `inline '${decl.ident}' calls itself${said.length > 0 ? ` through ${said.join(', ')}` : ''}: its body would be put in at its own calls without end; declare it without inline` })
    }
  }

  // The value of each `data`, which is laid out whatever it is (mut 5 too)
  readonly dataValues = new Set<AST.Expr>()
  private readonly mutRefused = new Set<AST.Expr>()
  // `mut` before a literal that nothing lays out: a number anywhere but as
  // a data's value (an integer where a pointer is wanted is an address), or
  // a tuple or array held in registers. Reference 1.5 (#190).
  // Integer arithmetic on typed constants, 3:u32 * 2 and -(3:i32), folded
  // as arithmetic on untyped ones is: to the value it has in its type,
  // wrapped as at run time. A value parameter is such a constant in an
  // instance (8.7), so an instance compiles to the function written with
  // the number. What would trap (a division by zero, or an overflowing
  // one), a rotation and a comparison are left to run.
  foldTypedConstants(): void {
    const none = new WeakSet<AST.Expr>()
    for (const [expr, type] of this.exprTypes) {
      // A typed literal is a constant too, so that one widened is the wider
      // constant: 8:u32 where a u64 is wanted is (i64.const 8)
      const literal = expr.kind === 'AnnotationExpr' && ungrouped(expr.expr).kind === 'LiteralExpr'
      const operation = expr.kind === 'BinaryExpr' || expr.kind === 'UnaryExpr' || expr.kind === 'CastExpr' || !!groupedExpr(expr)
      if ((!operation && !literal) || this.constants.has(expr) || none.has(expr)) continue
      const t = unwrap(type)
      if (t.kind === 'primitive' && isNumeric(t) && (byteSize(t) ?? 16) <= 8) this.foldOperation(expr, none)
    }
  }

  // Whether an expression is a constant as written, numbers and operations
  // on them, each operation's value recorded as it is found, and each
  // operation that has none remembered as such. A name is not looked up:
  // the scope it was read in is gone by now.
  private foldOperation(expr: AST.Expr, none: WeakSet<AST.Expr>): boolean {
    if (this.constants.has(expr)) return true
    if (none.has(expr)) return false
    switch (expr.kind) {
      case 'LiteralExpr':
        return expr.value.kind === 'int' || expr.value.kind === 'float'
      case 'CastExpr': {
        // A conversion of a constant is the constant it makes, as wasm's
        // instruction makes it: (3:i32) to f64 is 3.0, an i64 rounded to
        // nearest as f64.convert_i64_s rounds it. One that traps is not one.
        const to = unwrap(this.exprTypes.get(expr) ?? VOID)
        const operand = this.foldOperation(expr.expr, none) ? this.evalComptimeExpr(expr.expr) : null
        const value = operand && to.kind === 'primitive' && isNumeric(to) ? castConstant(operand, to, expr.op) : null
        if (!value || (value.kind !== 'int' && value.kind !== 'float')) {
          none.add(expr)
          return false
        }
        this.constants.set(expr, value)
        return true
      }
      case 'AnnotationExpr': {
        if (!this.foldOperation(expr.expr, none)) return false
        const t = unwrap(this.exprTypes.get(expr) ?? VOID)
        const value = t.kind === 'primitive' && isInteger(t) ? this.evalComptimeExpr(expr) : null
        if (value?.kind === 'int') this.constants.set(expr, value)
        return true
      }
      case 'UnaryExpr':
      case 'BinaryExpr': {
        const parts = expr.kind === 'UnaryExpr' ? [expr.operand] : [expr.left, expr.right]
        const t = unwrap(this.exprTypes.get(expr) ?? VOID)
        // A float negation is exact; other float arithmetic is left to run
        const negation = expr.kind === 'UnaryExpr' && expr.op === '-' && isFloat(t)
        const folds = t.kind === 'primitive' && (isInteger(t) || negation)
        const value = folds && parts.every((p) => this.foldOperation(p, none)) ? this.evalComptimeExpr(expr) : null
        if (value?.kind !== 'int' && value?.kind !== 'float') {
          none.add(expr)
          return false
        }
        this.constants.set(expr, value)
        return true
      }
      default: {
        // A group is its constant, which a conversion around it then takes
        const inner = groupedExpr(expr)
        if (!inner || !this.foldOperation(inner, none)) return false
        const value = this.constants.get(inner)
        if (value) this.constants.set(expr, value)
        return true
      }
    }
  }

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
      const held = u.kind === 'tuple' || u.kind === 'array'
      if (expr.kind === 'LiteralExpr' && expr.value.kind !== 'string') {
        this.mutRefused.add(expr)
        this.error(expr.span.start, `\`mut\` lays out a number only where a pointer is wanted: drop the \`mut\`, or give it a pointer type such as \`*mut ${typeToString(this.defaultType(type))}\``)
      } else if ((expr.kind === 'TupleExpr' || expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr' || expr.kind === 'CallExpr') && held) {
        this.mutRefused.add(expr)
        this.error(expr.span.start, `\`mut\` lays out a tuple only where a pointer is wanted: drop the \`mut\`, or give it a pointer type such as \`*mut ${typeToString(this.defaultType(type))}\``)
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
  readonly traps = new WeakSet<AST.Statement | AST.Expr>()
  readonly exitingCondition = new WeakMap<AST.IfExpr, number>()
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
  applyStack: Applying[] = []

  // Runs a check that waited until the types it asks about were declared, in
  // the application it was made in: its errors are that one's (error).
  private checkedIn(applied: Applying[], check: () => void): void {
    const stack = this.applyStack
    this.applyStack = applied
    try {
      check()
    } finally {
      this.applyStack = stack
    }
  }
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
  // and the names they repeat
  private repeatedNames = new Set<string>()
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
  attempting = 0

  // The elements of terminated arrays written while the module's types are
  // declared, checked once they are (see terminatedElement)
  private framedChecks: { element: ResolvedType; at: number; shown: string; applied: Applying[] }[] | null = []
  // Sequences in memory whose element type was declared further down
  private noSizeChecks: { type: AST.Type; element: ResolvedType; pointee?: boolean; applied: Applying[] }[] | null = []

  // The elements of a terminated array are integers or plain pointers, each
  // read as one word that is zero at its end (5.16).
  private terminatedElement(element: ResolvedType, at: number, shown: string): void {
    if (this.framedChecks) {
      this.framedChecks.push({ element, at, shown, applied: [...this.applyStack] })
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
  private externChecks: { type: ResolvedType; name: string; at: number; applied: Applying[] }[] | null = []
  private externField(type: ResolvedType, name: string, at: number): void {
    if (this.externChecks) {
      this.externChecks.push({ type, name, at, applied: [...this.applyStack] })
      return
    }
    const u = this.resolveForwardRefsInType(type)
    if (unwrap(u) === RECOVERY || unresolved(u) || hasCLayout(u)) return
    this.error(at, `field ${name}: ${typeToString(type)} has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, extern structs and fixed arrays of them`)
  }

  // Whether a struct of `bytes` bytes fits a 32-bit memory; an error if not.
  private fitsMemory(made: ResolvedType, bytes: number, at: number): boolean {
    if (bytes <= MAX_ARRAY_BYTES || granted.level > 0) return true
    this.error(at, `type ${typeToString(made)} is too large: ${bytes} bytes, more than the 4294967295 a 32-bit memory addresses`)
    return false
  }
  private sizeChecks: { type: ResolvedType; at: number; applied: Applying[] }[] | null = []
  private arrayChecks: { type: ResolvedType; at: number; applied: Applying[] }[] | null = []

  // The functions given to generic types while the module's types are being
  // declared, compared once they all are (see typeFuncFuncs)
  private signatureChecks: { at: number; wanted: FuncRT; given: FuncRT; message: string; applied: Applying[] }[] | null = []

  // The classes of type arguments declared further down, checked once the
  // module's types are declared (applyTypeFunc)
  private classChecks: { at: number; callee: string; param: AST.Field; type: ResolvedType; applied: Applying[] }[] | null = []

  // The types of the module are declared: what waited for them is checked.
  private typesDeclared(): void {
    this.checkPayloads()
    const classed = this.classChecks ?? []
    this.classChecks = null
    for (const check of classed) {
      const problem = classProblem(check.callee, check.param, check.type)
      if (problem) this.checkedIn(check.applied, () => this.error(check.at, problem))
    }
    const signatures = this.signatureChecks ?? []
    this.signatureChecks = null
    for (const check of signatures) if (!sameSignature(check.wanted, check.given)) this.checkedIn(check.applied, () => this.error(check.at, check.message))
    const sized = this.sizeChecks ?? []
    this.sizeChecks = null
    for (const check of sized) {
      const bytes = byteSize(check.type)
      if (bytes !== null) this.checkedIn(check.applied, () => this.fitsMemory(check.type, bytes, check.at))
    }
    const arrays = this.arrayChecks ?? []
    this.arrayChecks = null
    for (const check of arrays) {
      const resolved = this.resolveForwardRefsInType(check.type)
      const bytes = resolved.kind === 'array' ? arrayBytes(resolved) : null
      if (bytes !== null && bytes > MAX_ARRAY_BYTES) this.checkedIn(check.applied, () => this.error(check.at, arrayTooLarge(check.type, bytes)))
    }
    const framed = this.framedChecks ?? []
    this.framedChecks = null
    for (const check of framed) this.checkedIn(check.applied, () => this.terminatedElement(check.element, check.at, check.shown))
    const externs = this.externChecks ?? []
    this.externChecks = null
    for (const check of externs) this.checkedIn(check.applied, () => this.externField(check.type, check.name, check.at))
    const unsized = this.noSizeChecks ?? []
    this.noSizeChecks = null
    for (const check of unsized) {
      const named = this.resolveForwardRefsInType(check.element)
      const resolved = unwrap(named)
      const element = !check.pointee ? named : resolved.kind === 'array' && resolved.sizes !== null ? resolved.element : null
      if (element) this.checkedIn(check.applied, () => this.refuseNoSize(check.type, element))
    }
  }

  addLiteral(id: number, expr: AST.Expr, serializationType: ArrayRT, cell = false): void {
    this.types.set(typeKey(id, 'DataTarget'), serializationType)
    const at = this.literalAt.get(expr)
    const known = at === undefined ? undefined : this.pendingLiterals[at]
    if (known?.expr === expr && known.id === id) {
      known.cell = cell
      return
    }
    this.literalAt.set(expr, this.pendingLiterals.length)
    this.pendingLiterals.push({ id, expr, cell })
  }

  // The cell a literal is the value of: an array of one `type`
  private addCell(id: number, expr: AST.Expr, type: ResolvedType): void {
    this.addLiteral(id, expr, array(type, [1]), true)
  }
  private literalAt = new WeakMap<AST.Expr, number>()

  // Strings whose value was inferred with no type to meet (`let s = "ab"`,
  // the source of `buf[0..2] = "ab"`, a branch of an untyped `if`): a string
  // is always in memory, so each is laid out as its own bytes at the end of
  // the function or declaration it is in, unless something laid it out in
  // the meantime: a type it met, or a literal it is part of.
  unplaced: AST.LiteralExpr[] = []
  // An address is inferred with its contents. Give it a cell only once
  // its layout is known, outer cells first if nothing supplied a layout.
  private fresh = new Map<AST.UnaryExpr, ResolvedType>()
  // Agreeing is no destination: a cell that meets the others of its set only
  // takes the type they agree on, for what the whole set meets in turn. It is
  // laid out once, from its values as they are written.
  private agreeing = 0

  // At the end of a function, a test or the module-level declarations: lays
  // out the strings that met no type, and works out the values of the
  // literals registered since that are known at compile time, for the data
  // packer to lay out (and codegen not to store again when the program runs).
  private settleLiterals(): void {
    for (const [expr, type] of [...this.fresh].reverse()) {
      if (this.fresh.has(expr)) this.receive(expr, this.defaultType(type))
    }
    this.fresh.clear()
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
        const value = this.storedValue(leaf)
        if (value && value.kind !== 'type' && value.kind !== 'func') this.constants.set(leaf, value)
      }
    }
    this.refuseOversized(this.pendingLiterals.slice(from))
    this.literalsSettled = this.pendingLiterals.length
  }

  // A repeat is as many bytes as its count says, whatever it takes to write:
  // a literal that alone is more than a program's data can be is refused here
  // (2.12), and all of the data together where it is built.
  private refuseOversized(literals: PendingLiteral[]): void {
    const counts = literals.flatMap(({ expr }) => {
      const parts = new Set([expr])
      literalParts(expr, parts)
      return [...parts].flatMap((part) => (part.kind === 'RepeatExpr' ? [part.count] : []))
    })
    if (counts.length === 0) return
    // (for a number of a generic, as many as it is at least)
    const least = new Map(!sampledLook ? [] : counts.map((count): [AST.Expr, StoredValue] => {
      const least = this.amountIn(count).least()
      return [count, numberValue(least > 0n ? least : 0n)]
    }))
    const { constants, ...tables } = this.layoutTables()
    const refused = oversized({ literals, types: this.types }, {
      ...tables,
      constants: { get: (expr) => least.get(expr) ?? constants.get(expr), has: (expr) => least.has(expr) || constants.has(expr) },
    })
    for (const { id, expr } of literals) {
      const message = refused.get(id)
      if (message) this.error(expr.span.start, message)
    }
  }

  // What the packer reads of what is checked so far
  private layoutTables(): Pick<TypeCheckResult, 'calls' | 'constants' | 'fieldOrder' | 'variants' | 'payloads' | 'cells' | 'writable'> {
    const { calls, constants, fieldOrder, variants, payloads, cells, writable } = this
    return { calls, constants, fieldOrder, variants, payloads, cells, writable }
  }

  // How many of the pending literals had their values worked out
  literalsSettled = 0

  private placeInferredStrings(): void {
    if (this.unplaced.length === 0) return
    const parts = new Set<AST.Expr>()
    for (const { expr } of this.pendingLiterals) literalParts(expr, parts)
    for (const lit of this.unplaced) {
      if (this.laid.has(lit) || parts.has(lit) || lit.value.kind !== 'string') continue
      this.markLaid(lit)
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
    while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
    // Pack numbers as their agreed values, including any rounding before
    // the value widens to the storage type.
    if (e.kind === 'LiteralExpr' && (e.value.kind === 'int' || e.value.kind === 'float')) {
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
    for (const { name, span } of this.usesBelow.splice(0)) this.recordReference(name, span.start)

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
    this.placeEntries()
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
    if (declared.kind === 'DataDecl' && !this.dataDecls.has(declared.ident)) this.dataDecls.set(declared.ident, declared)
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
    const keywords = /^(?:(?:export|inline|func|def|data|global|memory)\s+)+/.exec(this.source.slice(at, at + 64))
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
            const type = this.writtenAsExported(item, decl.module, exported.type, () => this.resolveSignature(signature))
            this.declareFunc(item.item, name, { kind: 'func', type, ...(exported.inline ? { inline: true as const } : {}) }, inTest, `${from}:${item.name}`)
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
          if (origin !== undefined) this.globalNamed.set(sym, origin)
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
  // Where a function's signature disagrees, check calls against the one
  // this file writes, just as when this file is checked alone.
  private writtenAsExported<T extends ResolvedType>(item: AST.ImportItem, module: string, exported: T, resolve: () => T): T {
    const before = this.errors.length
    const written = resolve()
    if (this.errors.length !== before) return exported
    const unnamed = (t: ResolvedType): ResolvedType => {
      const f = unwrap(t)
      return f.kind === 'func' ? func(f.params.map((p) => ({ ...p, name: null })), f.returns.map((r) => ({ ...r, name: null }))) : t
    }
    if (typeEquals(unnamed(written), unnamed(exported))) return exported
    // Each import that writes it is a site of its own (#595)
    this.error(item.span.start, `import '${item.name}' of '${module}' writes ${typeToString(written)}, but the module exports ${typeToString(exported)}`)
    return written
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
  // The global of another module that each name imports: its file and its name
  // there. Two names of one global are one variable (see variableNamed).
  private readonly globalNamed = new WeakMap<Symbol, string>()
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
    this.declareFunc(decl, decl.ident, { kind: 'func', type: sig, ...(decl.inline ? { inline: true as const } : {}) }, false)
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
      for (const { undo } of marks.reverse()) undo()
      this.errors.length = errors
      this.errorsReported = reported
    }
  }

  // Parameters cannot hide a def. Comptime value parameters have their
  // own diagnostic. Named results are locals in a block body.
  private signatureNameErrors(decl: AST.FuncDecl): { at: number; message: string }[] {
    const found: { at: number; message: string }[] = []
    if (decl.ident && /^[A-Z]/.test(decl.ident)) {
      found.push({ at: decl.identSpan?.start ?? decl.span.start, message: `a function's name starts with a lower-case letter: '${decl.ident}' is a type's name (a generic type is declared as func ${decl.ident}(comptime T: type) -> type => ...)` })
    }
    const { input, output } = decl.signature
    // A generic's parameters are checked with its other rules (checkGenericDecl)
    const generic = isGenericDecl(decl)
    for (const type of [input, output]) {
      const parameter = type === input
      if (type.kind !== 'CompositeType') continue
      const seen = new Set<string>()
      for (const field of type.fields) {
        const at = field.identSpan?.start ?? field.span.start
        if (field.ident && seen.has(field.ident)) {
          if (!generic || !parameter) found.push({ at, message: `${parameter ? 'parameter' : 'result'} '${field.ident}' is declared twice` })
          continue
        }
        if (field.ident) seen.add(field.ident)
        if (!parameter && decl.body.kind !== 'Block') continue
        if (!parameter && field.ident && input.kind === 'CompositeType' && input.fields.some(p => p.ident === field.ident)) {
          found.push({ at, message: `result '${field.ident}' is already a parameter` })
        }
        const def = this.defNamedField(field)
        if (def) found.push({ at, message: `'${field.ident}' is already declared: a ${parameter ? 'parameter' : 'named result'} cannot reuse the name of a def${def.where}` })
      }
      if (!parameter && seen.size > 0) {
        const unnamed = type.fields.find((f) => !f.ident)
        if (unnamed) found.push({ at: unnamed.span.start, message: `name every result or none: this result has no name, and another has one` })
      }
    }
    return found
  }

  // The def whose name a parameter has, where it is seen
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
      this.repeatedNames.add(name)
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
    const keywords = /(?:(?:export|inline|func|def|data|global|memory)(?:\s|\/\/[^\n]*|\/\*[\s\S]*?\*\/)+)+/y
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
    // Rebuilding a composite must keep the spelling of unresolved parts.
    const written = writtenAs.get(t)
    if (written !== undefined) writtenAs.set(result, written)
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

  // What each def of the module that has a value was written as, the scope it
  // is declared in, and the types the value was found to take, by its symbol
  private defsAsWritten = new WeakMap<Symbol, { value: AST.Expr; scope: Scope; fits: Set<string> }>()

  // A def's name is the constant its value is where it is declared (3.1)
  private inferDef(expr: AST.IdentExpr, type: ResolvedType): ResolvedType {
    const sym = this.readAs.get(expr)
    if (sym?.kind === 'def' && this.defsAsWritten.has(sym)) this.constants.set(expr, sym.value)
    return type
  }

  // Whether the untyped def a name is takes a type, as its value would where
  // the name is written: what is wrong is said. The value is checked as it is
  // written, with the names in it read where the def is declared, and nothing
  // in it is laid out or kept.
  private defTakes(expr: AST.IdentExpr, type: ResolvedType, prefix: string, exact: boolean): boolean {
    const sym = this.readAs.get(expr)
    const def = sym && this.defsAsWritten.get(sym)
    if (!def) return true
    const to = unwrap(type)
    const key = `${typeToString(to)}:${to.kind === 'param' ? to.class : ''}:${exact}`
    if (def.fits.has(key)) return true
    const value: AST.Expr = { ...structuredClone(def.value), span: expr.span }
    const before = this.errorsReported
    const outer = this.currentScope
    this.currentScope = def.scope
    try {
      this.unlaid(() => {
        this.inferExpr(value)
        this.emitLiteral(value, type, prefix, exact)
      })
    } finally {
      this.currentScope = outer
      visitNodes(value, (node) => {
        this.exprTypes.delete(node as AST.Expr)
        this.constants.delete(node as AST.Expr)
        return true
      })
    }
    if (this.errorsReported > before) return false
    // (a number it was granted is no fact about the type)
    if (granted.level === 0) def.fits.add(key)
    return true
  }

  collectDef(decl: AST.DefDecl): void {
    // Collected already, where a type named it before its turn
    if (this.collectedDefs.has(decl)) return
    this.collectedDefs.add(decl)
    if (this.currentScope === this.moduleScope && this.takenByGeneric(decl.ident, decl.span.start)) return
    if (this.currentScope === this.moduleScope && this.takenByAnother(decl.ident, decl.span.start, 'value')) return
    // Defs are comptime: the type is its value's (`def x = v:T` gives one)
    // What it measures is not laid out: only a number is kept
    const [inferredType, found, exact] = this.unlaid(() => [this.inferExpr(decl.value), this.evalComptimeExpr(decl.value), this.exactly(decl.value) ?? this.noNumber(decl.value)])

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

    const value = laidOut ? null : found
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
      ? { kind: 'def' as const, type, value, ...(exact && { exact }) }
      : { kind: 'def' as const, type, value: { kind: 'int' as const, value: 0n } }
    if (value) this.defsAsWritten.set(sym, { value: decl.value, scope: this.currentScope, fits: new Set() })
    this.moduleScope.symbols.set(defKey, sym)
    this.currentScope.symbols.set(decl.ident, sym)
    const defIdentOff = this.findIdentOffset(decl.span.start, 'def')
    if (defIdentOff !== null) this.types.set(typeKey(defIdentOff, 'IdentPattern'), type)
    this.recordDeclared(decl.ident, decl.span.start, sym)
  }

  collectData(decl: AST.DataDecl): void {
    this.collectDataValue(decl)
    if (!decl.type) this.placedBy(decl.ident, decl.value)
    if (decl.at) this.placeData(decl)
  }

  // Entries placed with `data name @ address` in this module, by address,
  // each with the offset of its address: the program checks them against
  // the other modules' (one memory holds them all)
  placedData: { at: number; end: number; name: string; offset: number }[] = []

  // `data name @ address` (reference 3.2): the address is a constant, the
  // entry lies in a 4 GiB memory, starts at a multiple of its alignment and
  // overlaps no other placed entry, all in exact arithmetic. Its size is the
  // bytes the packer lays it out as, known once the module is checked
  // (placeEntries).
  private toPlace: { name: string; address: bigint; offset: number; literal: PendingLiteral; element: ResolvedType }[] = []
  private placeData(decl: AST.DataDecl): void {
    const at = decl.at as AST.Expr
    const address = this.typeNumber(at, 'data address')
    if (address === null) return
    const sym = this.currentScope.symbols.get(decl.ident)
    const id = sym?.kind === 'def' && sym.value?.kind === 'data_ptr' ? sym.value.id : null
    const literal = id === null ? undefined : this.pendingLiterals.find((lit) => lit.id === id)
    const target = id === null ? undefined : this.types.get(typeKey(id, 'DataTarget'))
    if (!literal || target?.kind !== 'array') return
    literal.at = Number(address)
    this.toPlace.push({ name: decl.ident, address, offset: at.span.start, literal, element: target.element })
  }

  private placeEntries(): void {
    if (this.toPlace.length === 0) return
    const sizes = placedSizes({ literals: this.pendingLiterals, types: this.types }, this.layoutTables())
    for (const { name, address, offset, literal, element } of this.toPlace.splice(0)) {
      const size = sizes.get(literal.id)
      const limit = 1n << 32n
      const align = alignOf(element)
      if (address === 0n) {
        this.error(offset, `cannot place ${name} at 0: address 0 is null, the none of a ?*T, and holds no data`)
      } else if (size === undefined) {
        // What has no layout has an error of its own
        if (this.errors.length === 0) this.error(offset, `cannot place ${name}: its size is not known when the program is compiled`)
      } else if (address < 0n || address >= limit || address + BigInt(size) > limit) {
        this.error(offset, `cannot place ${name} at ${address}: its ${size} bytes do not fit in a 4 GiB memory`)
      } else if (address % BigInt(align) !== 0n) {
        this.error(offset, `cannot place ${name} at ${address}: a ${typeToString(element)} is aligned to ${align} bytes`)
      } else {
        const start = Number(address)
        const end = start + size
        const other = this.placedData.find((p) => start < p.end && p.at < end && size > 0 && p.end > p.at)
        if (other) this.error(offset, `cannot place ${name} at ${address}: it overlaps ${other.name}, at ${other.at} to ${other.end}`)
        else this.placedData.push({ at: start, end, name, offset })
      }
    }
  }

  private collectDataValue(decl: AST.DataDecl): void {
    if (this.currentScope === this.moduleScope && this.takenByGeneric(decl.ident, decl.span.start)) return
    if (this.currentScope === this.moduleScope && this.takenByAnother(decl.ident, decl.span.start, 'value')) return
    this.dataSpans.push([decl.value.span.start, decl.value.span.end])
    this.dataValues.add(addressedLiteral(decl.value))
    let own = decl.value
    while (own.kind === 'AnnotationExpr') own = own.expr
    this.markLaid(own)
    // As for a global, the written layout supplies names and optionals.
    const declaredType = decl.type ? this.dataType(decl, this.resolveType(decl.type)) : null
    const layout = declaredType && unwrap(declaredType)
    const infer = () => this.layOut(() => this.inferExpr(decl.value, layout ?? undefined))
    const inferredType = layout ? infer() : this.placeType(infer(), decl.value)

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
      this.layOut(() => this.receive(value, declaredType))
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
      // Lay out the checked elements at their storage type.
      const reported = this.errors.length
      if (!declaredType && emptyArrayIn(inferredType)) {
        this.error(value.span.start, 'cannot infer element type of empty array literal')
        ptrType = RECOVERY
      }
      this.defaulting(dataLiteral.expr, value.kind === 'AnnotationExpr' || declaredType ? undefined : 'any', inferredType, () => this.layOut(() => this.receive(dataLiteral.expr, ptrType)))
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
    const type = declaredShape?.kind === 'pointer' ? declaredShape.pointee : declaredType ?? this.defaultType(inferredType)
    const expr = value.kind === 'AnnotationExpr' ? ungrouped(value.expr) : value
    // A converted number or a negated typed def is still one cell.
    const number = expr.kind === 'UnaryExpr' && expr.op === '-' ? expr.operand : expr
    const cast = (number.kind === 'CastExpr' || number.kind === 'AnnotationExpr') && isNumberLiteral(number.expr) && isNumeric(inferredType)
    const literalValue = expr.kind === 'LiteralExpr' || expr.kind === 'TupleExpr' || cast || this.isConstructor(expr)
    // With a pointer written, any value of what it points to fills the cell,
    // as it would an element of an array there: an array literal or the
    // address of one for a *[]u8, `k + 1` for a *u32. (Only a literal can be
    // written `mut`, or be the elements of an array.)
    const fills = declaredShape?.kind === 'pointer' && unwrap(declaredShape.pointee).kind !== 'array' && !unresolved(inferredType) && (this.isDataLiteralExpr(expr) || !declaredShape.mutable)
    if (literalValue || fills) {
      // A number written with its type (0.1:f32, or a def's value put in
      // where its name is written) is laid out as that value: the f32
      // nearest it, widened in an f64. It is the block of this data: one
      // def's value used for two is two blocks, each of its own type.
      const laidOut = value.kind === 'AnnotationExpr' && (expr.kind === 'LiteralExpr' || cast || !literalValue) ? value : expr
      // The value is checked against what the pointer written points to,
      // as any value is (2.10): a number laid out by itself as one in an
      // array is. A *mut needs a `mut` literal.
      const reported = this.errors.length
      if (declaredShape?.kind === 'pointer') this.refuseOtherLayout(value, type, declaredType!, '')
      if (declaredType && this.errors.length === reported) this.layOut(() => this.receive(value, type))
      // (A literal inside the value can start where it does, `"ab"[..1]`, or
      // be a cell of its own, `mut 5` for a *mut *u32: this cell is known by
      // its declaration then.)
      const own = (literalValue || this.isDataLiteralExpr(expr)) && !this.cells.has(value)
      const dataId = own ? laidOut.span.start : decl.span.start
      if (own) this.markLaid(laidOut)
      // With no type written, its type is the value's default, which has to
      // hold it, as a let's does
      if (!declaredType && emptyArrayIn(inferredType)) this.error(value.span.start, 'cannot infer element type of empty array literal')
      else if (!declaredType) this.defaultOperand(expr, inferredType, 'any')
      if (declaredShape?.kind === 'pointer' && declaredShape.mutable && this.errors.length === reported) this.requireMutLiteral(expr, declaredType!, '')
      if (this.errors.length === reported) {
        this.addCell(dataId, laidOut, type)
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
    const refusedType = !declaredType ? (refusedValue ? RECOVERY : pointer(this.defaultType(inferredType), isMut))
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

  // The value of an expression of static storage (a global's initializer, a
  // value in data): what the compiler knows once the module is laid out, so
  // an address of data and what is worked out from one too (3.3).
  private storedValue(expr: AST.Expr): StoredValue | null {
    return this.evaluated(expr, true)
  }

  // The bytes of a value of a type that is viewed: of a type parameter's, a
  // sample, as sizeof is in the declaration check (checkGenericBody), where
  // every type of its class has a size
  private readonly bytesOf = (type: ResolvedType): number | null => {
    const bytes = byteSize(type)
    if (bytes !== null || !holdsParam(type)) return bytes
    sampling.used = true
    return byteSize(withParamsAs(type, (param) => (param.class ? sampleType(sampling.size) : param)))
  }

  private evaluated(expr: AST.Expr, stored: boolean): StoredValue | null {
    const outer = this.inStorage
    this.inStorage = stored
    try {
      return this.valueOf(expr)
    } finally {
      this.inStorage = outer
    }
  }

  // Whether what is evaluated is a value of static storage, which alone can
  // depend on where data lies
  private inStorage = false

  // The value of an expression that gives an address, a slice or a length,
  // with nothing loaded from memory: undefined for any other form.
  private addressValue(expr: AST.Expr): StoredValue | null | undefined {
    const value = this.addressForm(expr)
    return value ? this.withLength(value, expr) : value
  }

  private addressForm(expr: AST.Expr): StoredNumber | null | undefined {
    // A place reached through its address is that address
    if (this.addressed.has(expr) || this.packedRow(expr)) return this.placeValue(expr)
    const typeOf = (e: AST.Expr) => unwrap(this.exprTypes.get(e) ?? VOID)
    switch (expr.kind) {
      case 'UnaryExpr':
        return expr.op === '&' ? this.literalAddress(expr) ?? this.placeValue(expr.operand) : undefined
      case 'BinaryExpr': {
        // p + n moves a many-pointer by n elements (4.6)
        const p = typeOf(expr.left)
        if (p.kind !== 'pointer' || (expr.op !== '+' && expr.op !== '-')) return undefined
        const by = this.evalComptimeExpr(expr.right)
        const stride = byteSize(pointeeArray(p)?.element ?? VOID)
        if (by?.kind !== 'int' || stride === null) return null
        const from = this.addressOf(expr.left)
        return from && addressWith(from, (p) => elementAt(NUMBERS, p, NUMBERS.num(expr.op === '+' ? by.value : -by.value), stride))
      }
      case 'CastExpr': {
        const from = typeOf(expr.expr)
        const to = typeOf(expr)
        // none, cast to an optional, is that one's none: 0, and a length of 0
        if (isOptional(to) && isNoneValue(expr)) return to.kind === 'slice' ? { kind: 'laid', at: () => NO_ADDRESS, len: 0n } : NO_ADDRESS
        if (to.kind !== 'pointer' && to.kind !== 'slice' && from.kind !== 'pointer') return undefined
        const value = this.addressOf(expr.expr)
        if (!value || to.kind === 'slice') return value
        return (to.kind === 'pointer' ? constantIn(value, primitive('u32')) : castConstant(value, to, expr.op)) as StoredNumber | null
      }
      case 'SliceExpr':
        return this.rangedValue(expr)
      case 'CallExpr':
        // view(T, p), as p.T
        return expr.callee.kind === 'IdentExpr' && expr.callee.name === 'view' && !this.lookup('view') && expr.args[1]?.value
          ? this.viewedValue(expr, expr.args[1].value) : undefined
      case 'MemberExpr': {
        const { object, member } = expr
        if (member.kind === 'type') return this.viewedValue(expr, object)
        if (member.kind !== 'field' || (member.name !== 'ptr' && member.name !== 'len')) return undefined
        const held = typeOf(object)
        if (held.kind === 'array' && isValueArray(held)) {
          // A fixed array that lies in memory: its length loads nothing
          const size = held.sizes?.[0]
          return member.name === 'len' && typeof size === 'number' && this.placeValue(object) ? { kind: 'int', value: BigInt(size) } : undefined
        }
        if (held.kind !== 'slice' && !(held.kind === 'pointer' && pointeeArray(held))) return undefined
        const value = this.addressOf(object)
        if (member.name === 'ptr') return value && (value.kind === 'laid' ? { kind: 'laid', at: value.at } : value)
        if (value?.kind === 'laid' && value.len !== undefined) return { kind: 'int', value: value.len }
        return held.kind === 'slice' ? null : undefined
      }
      default:
        return undefined
    }
  }

  // The address an expression of a pointer or slice type is, a literal laid
  // out in memory among them, with the number of elements there if known
  private addressOf(expr: AST.Expr): StoredNumber | null {
    const value = this.literalAddress(expr) ?? this.valueOf(expr)
    return value && isStoredNumber(value) ? this.withLength(value, expr) : null
  }

  private withLength(value: StoredNumber, expr: AST.Expr): StoredNumber {
    if (value.kind === 'laid' && value.len !== undefined) return value
    const type = unwrap(this.exprTypes.get(expr) ?? VOID)
    // The name of data of a slice type has the length of what is laid out
    const array = type.kind === 'pointer' ? pointeeArray(type)
      : type.kind === 'slice' && value.kind === 'data_ptr' ? this.types.get(typeKey(value.id, 'DataTarget')) as ArrayRT | undefined : null
    const len = array?.sizes?.[0]
    return typeof len === 'number' ? { kind: 'laid', at: (place) => settled(value, place), len: BigInt(len) } : value
  }

  // Where a literal of constants laid out in memory lies: &[1, 2], "abc"
  private literalAddress(expr: AST.Expr): StoredNumber | null {
    const type = unwrap(this.exprTypes.get(expr) ?? VOID)
    if (type.kind !== 'pointer' && type.kind !== 'slice') return null
    let e = ungrouped(expr)
    while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
    if (e.kind === 'UnaryExpr' && e.op === '&') e = addressedLiteral(e.operand)
    const id = e.span.start
    const laidOut = this.pendingLiterals.some((literal) => literal.id === id) || this.unplaced.includes(e as AST.LiteralExpr)
      || [...this.fresh.keys()].some((address) => addressedLiteral(address.operand) === e)
    if (!laidOut) return null
    return this.literalLeaves(e).every((leaf) => this.storedValue(leaf)) ? { kind: 'data_ptr', id } : null
  }

  // The address of a place in memory (memoryHolder) that lies at a constant
  // offset from a known address; null for any other.
  private placeValue(expr: AST.Expr): StoredNumber | null {
    const e = ungrouped(expr)
    if (e.kind !== 'IndexExpr' && e.kind !== 'MemberExpr') return null
    const held = unwrap(this.exprTypes.get(e.object) ?? VOID)
    const inPlace = held.kind === 'tuple' || (held.kind === 'array' && isValueArray(held))
    if (!inPlace && held.kind !== 'pointer' && held.kind !== 'slice') return null
    const base = inPlace ? this.placeValue(e.object) : this.addressOf(e.object)
    if (!base) return null
    if (e.kind === 'MemberExpr') {
      const { member } = e
      if (member.kind === 'deref') return base
      if (member.kind === 'type') return null
      const offset = fieldByteOffset(held.kind === 'pointer' ? held.pointee : held, member.kind === 'field' ? member.name : member.value)
      return offset === null ? null : addressWith(base, (p) => NUMBERS.add(p, BigInt(offset)))
    }
    const index = this.evalComptimeExpr(e.index)
    const stride = strideOf(held)
    if (index?.kind !== 'int' || stride === null) return null
    // An element past the end of a slice is none, as &s[i] is when it runs
    if (held.kind === 'slice') {
      if (base.kind !== 'laid' || base.len === undefined) return null
      if (index.value < 0n || index.value >= base.len) return { kind: 'int', value: 0n }
    }
    const at = NUMBERS.num(index.value)
    return addressWith(base, (p) => elementAt(NUMBERS, p, at, stride))
  }

  // xs[a..b] with constant bounds, as the range is when it runs (4.8)
  private rangedValue(expr: AST.SliceExpr): StoredNumber | null {
    const held = unwrap(this.exprTypes.get(expr.object) ?? VOID)
    const type = unwrap(this.exprTypes.get(expr) ?? VOID)
    const base = this.addressOf(expr.object)
    const stride = type.kind === 'slice' ? byteSize(type.element) : null
    if (!base || stride === null || type.kind !== 'slice') return null
    const length = base.kind === 'laid' && base.len !== undefined ? base.len : null
    // A slice whose length is not known; a many-pointer has none
    if (length === null && held.kind === 'slice') return null
    const bound = (e: AST.Expr | null, fallback: bigint | null) => {
      const value = e && this.evalComptimeExpr(e)
      return !e ? fallback : value?.kind === 'int' ? NUMBERS.num(value.value) : null
    }
    const start = bound(expr.start, 0n)
    const end = bound(expr.end, length)
    if (start === null || end === null) return null
    const count = rangeCount(NUMBERS, start, end)
    const part = held.kind === 'slice' && (!!expr.end || start !== 0n)
    const at = (ptr: bigint) => {
      const { test, ...slice } = rangeSlice(rangeOf(NUMBERS, { ptr, len: length, start, end, count, stride }), count, !!type.optional, part)
      return test === 0n ? { ptr: 0n, count: 0n } : slice
    }
    return { ...addressWith(base, (ptr) => at(ptr).ptr), len: at(0n).count }
  }

  // p.T and view(T, p): the same address, its length counted in T's
  private viewedValue(expr: AST.Expr, source: AST.Expr): StoredNumber | null {
    const value = this.addressOf(source)
    const held = unwrap(this.exprTypes.get(source) ?? VOID)
    if (!value || held.kind !== 'slice') return value && (value.kind === 'laid' ? { kind: 'laid', at: value.at } : value)
    const [from, to] = [strideOf(held), strideOf(unwrap(this.exprTypes.get(expr) ?? VOID))]
    if (value.kind !== 'laid' || value.len === undefined || !from || !to) return null
    return { ...value, len: viewCount(NUMBERS, value.len, from, to) }
  }

  // A literal that a value of static storage only measures, "abc".len, is
  // not laid out: nothing holds its address. Its length is a number.
  private dropMeasured(stored: AST.Expr): void {
    const measured = new Set<unknown>()
    visitNodes(stored, (node) => {
      const e = node as AST.Expr
      if (e.kind !== 'MemberExpr' || e.member.kind !== 'field' || e.member.name !== 'len') return true
      const length = this.evalComptimeExpr(e)
      if (length?.kind !== 'int') return true
      this.constants.set(e, length)
      visitNodes(e.object, (part) => !!measured.add(part))
      return false
    })
    if (![...this.unplaced, ...this.pendingLiterals.map((p) => p.expr), ...this.fresh.keys()].some((e) => measured.has(e))) return
    this.unplaced = this.unplaced.filter((lit) => !measured.has(lit))
    this.pendingLiterals = this.pendingLiterals.filter((p) => !measured.has(p.expr))
    for (const [i, { expr }] of this.pendingLiterals.entries()) this.literalAt.set(expr, i)
    for (const address of this.fresh.keys()) if (measured.has(address)) this.fresh.delete(address)
  }

  // `data` is laid out when the program is compiled, and no code of the
  // program fills it in: each value in it has to be known by then.
  private requireConstants(name: string, literal: AST.Expr): void {
    this.dropMeasured(literal)
    this.settleLiterals()
    for (const leaf of this.literalLeaves(literal)) {
      // A refused value (a type's name, a refused operator) has its error
      if (this.refusedValue(leaf)) continue
      if (!this.storedValue(leaf)) {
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
    // a pointer, a slice or an array is the type it names (2.11). Where a
    // type is declared as well, the name is of that one.
    if (expr.kind === 'AnnotationExpr') {
      const innerExpr = ungrouped(expr.expr)
      const annotated = unwrap(inferredType)
      if (this.isDataLiteralExpr(innerExpr)) {
        if (annotated.kind === 'pointer' && unwrap(annotated.pointee).kind === 'array') {
          return { expr: innerExpr, indexedType: unwrap(annotated.pointee) as ArrayRT, ptrType: declaredType ?? inferredType }
        }
        if (annotated.kind === 'slice') {
          const litSize = this.sliceLength(innerExpr, annotated.element)
          if (typeof litSize === 'number') {
            const arrType = array(annotated.element, [litSize])
            return { expr: innerExpr, indexedType: arrType, ptrType: declaredType ?? pointer(arrType) }
          }
        }
        if (annotated.kind === 'array') {
          return { expr: innerExpr, indexedType: annotated, ptrType: declaredType ?? pointer(annotated) }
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
        const literalSize = this.sliceLength(expr, declared.element)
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
          element: this.defaultType(inferredType.element),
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
      const objType = this.exprTypes.get(target.object) ?? RECOVERY
      // An element of a fixed array is part of whatever holds the array.
      const u = unwrap(objType)
      if (u.kind === 'array' && isValueArray(u)) return this.findWritePointerType(target.object)
      return objType
    }
    // Deref: p.* = x — the write goes through p
    if (target.kind === 'MemberExpr' && target.member.kind === 'deref') {
      return this.exprTypes.get(target.object) ?? RECOVERY
    }
    // Type pun: p.u32 = x — the write goes through p
    if (target.kind === 'MemberExpr' && target.member.kind === 'type') {
      return this.exprTypes.get(target.object) ?? RECOVERY
    }
    // Field access: obj.field = x — modifying a field of the element struct
    // requires the container holding that struct to be mutable.
    // arr[i].field = x → check arr's mutability (we're modifying arr's element)
    // BUT: arr[i].field[j] = x → check field's type mutability (writing through a pointer in the field)
    // p.field = x with p a pointer to a struct writes through p. A field of a
    // struct that is itself a field (arr[i].b.c = x) goes through whatever
    // holds the outermost struct; one in a variable needs no pointer at all.
    if (target.kind === 'MemberExpr' && (target.member.kind === 'field' || target.member.kind === 'index')) {
      const objType = this.exprTypes.get(target.object) ?? RECOVERY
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
      return this.isMut(expr)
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
      // (nor is it what a pointer to one slice or address points to: &"ab"
      // is, for a *[]u8)
      const holder = t.kind === 'pointer' && ['slice', 'pointer'].includes(unwrap(t.pointee).kind)
      // A string's bytes fill plain integers only: a bool is 0 or 1, an
      // enum's tag names a variant (#417, #426)
      const message = holdsBool(bytes)
        ? `${prefix}cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])`
        : holdsEnum(bytes)
          ? `${prefix}cannot use a string literal as ${typeToString(holdsEnum(bytes)!)} values — an enum's tag names a variant, and a string's bytes are any byte; write the variants as an array literal ([${variantNames(holdsEnum(bytes)!)}])`
          : holder
            ? `${prefix}cannot assign a string literal to ${typeToString(type)}: write & before it, for a cell that holds its ${unwrap((t as PointerRT).pointee).kind === 'slice' ? 'slice' : 'address'}`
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
      : t.kind === 'pointer' ? t.pointee
      : type
    for (const elem of e.kind === 'ArrayExpr' ? e.elements : [e.value]) this.refuseStringBools(elem, inner, prefix)
  }

  private checkDataLiteralParts(expr: AST.Expr, expected: ResolvedType, arrType: ArrayRT, prefix: string): void {
    this.refuseStringBools(expr, expected, prefix)
    // A name for a pointer or a slice is the type it names (see checkExpr).
    const shape = unwrap(expected)
    const pointee = shape.kind === 'pointer' ? unwrap(shape.pointee) : null
    this.addLiteral(expr.span.start, expr, arrType)
    this.markLaid(expr)
    if (expr.kind !== 'ArrayExpr') this.checkStringElements(expr, expected, null, prefix)
    // A string laid out whole for ranged bytes has bytes below the bound, as
    // one among the elements of an array literal has.
    if (expr.kind === 'LiteralExpr') {
      const element = shape.kind === 'slice' ? shape.element : pointee?.kind === 'array' ? pointee : null
      if (element) this.validateDataLiteralRange(expr, unwrap(element))
    }
    const said = this.errorsReported
    // Propagate element type into array elements
    if (expr.kind === 'ArrayExpr') {
      const innerType = shape.kind === 'slice' ? shape.element
        : pointee?.kind === 'array' ? this.peelArraySize(pointee)
        : null
      if (innerType) {
        const row = this.exprTypes.get(expr)
        // Each element fits by itself where its own type, or a typed
        // constant's value, does (constantFits), as in an array literal
        // anywhere else: [3:u32, 2:u32] for a *[2]u8#4.
        const eachFits = () => (expr as AST.ArrayExpr).elements.every((elem) => {
          const own = this.exprTypes.get(elem)
          return !!own && (typeAssignable(innerType, own) || this.constantFits(elem, unwrap(own), innerType))
        })
        if (row?.kind === 'array' && !unresolved(row.element) && !unresolved(innerType) && isNumeric(row.element) && isNumeric(innerType) && !typeAssignable(innerType, row.element) && !eachFits()) {
          this.error(expr.span.start, `${prefix}cannot assign ${typeToString(row.element)} to ${typeToString(innerType)}`)
          return
        }
        // A tuple that is a struct element is checked field by field, like
        // any struct value: its literals take their fields' types. One that
        // is a slice element is its (ptr, len), checked as any slice value.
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
          const asValue = literal.kind === 'TupleExpr'
          // A tuple is not an array, so it is no row of a table and no
          // element of a slice of arrays: ['abc', 'xyz'] for a *[2][3]u8 is
          // codepoints, where ["abc", "xyz"] is the bytes.
          if (literal.kind === 'TupleExpr' && unwrap(innerType).kind === 'array') {
            const codepoints = quotedCodepoints(literal)
            if (codepoints) this.literalMistakes++
            this.error(elem.span.start, codepoints
              ? `${prefix}cannot assign ${spellCodepoints(codepoints, "'")} to ${typeToString(innerType)} — ${notAString(codepoints)}`
              : `${prefix}cannot assign ${typeToString(this.exprTypes.get(elem) ?? RECOVERY)} to ${typeToString(innerType)}`)
            this.exprTypes.set(elem, innerType)
            continue
          }
          if (this.isDataLiteralExpr(literal) && !asValue) {
            const element = unwrap(innerType)
            if ((element.kind === 'pointer' || element.kind === 'slice') && element.mutable) {
              this.requireMutLiteral(literal, innerType, prefix)
            }
            this.validateDataLiteralRange(elem, innerType)
            this.checkStringElements(elem, innerType, counted, prefix)
            this.exprTypes.set(elem, innerType)
          } else {
            this.meet(elem, this.exprTypes.get(elem) ?? RECOVERY, innerType)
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
      const value = bareLiteral(expr.value)
      // Its bytes are below a ranged element's bound, as an element's are
      if (innerType) this.validateDataLiteralRange(value, innerType)
      if (innerType && element && (element.kind === 'pointer' || element.kind === 'slice') && element.mutable) {
        this.requireMutLiteral(ungrouped(expr.value), innerType, prefix)
      }
    }
    // (a framed array written without its *, which is held as its pointer,
    // is laid out as one)
    const framedShape = shape.kind === 'array' && shape.sizes?.length === 1 && shape.sizes[0] === '!'
    if (this.errorsReported === said && (shape.kind === 'pointer' || shape.kind === 'slice' || framedShape)) this.checkLiteralCount(expr, expected, prefix)
    const framings = arrType.sizes?.filter(s => s === '!').length ?? 0
    if (framings <= 1 && (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr')) this.requireLaidOutParts(expr, arrType.element, expected, prefix)
  }

  // The literals among the elements of a slice of slices, or of an array
  // of pointers to arrays, are laid out apart, at compile time: codegen
  // fills in an element that is known only at run time, but not what is
  // inside one of them. Rows of an array of arrays lie in place.
  // So are they among the elements of rows in place, at any depth.
  private requireLaidOutParts(expr: AST.Expr, element: ResolvedType, expected: ResolvedType, prefix: string): void {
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
      const runtime = (x: AST.Expr) => this.literalLeaves(x).some(leaf => !this.evalComptimeExpr(leaf) && !this.storedValue(leaf))
      // The `mut` literals in a value, which are cells
      const cells = (x: AST.Expr, found: AST.Expr[] = []): AST.Expr[] => {
        const b = bare(x)
        if (this.isMut(b)) found.push(b)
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
    walk(expr, element, false)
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
      this.error(expr.span.start, `${prefix}a literal is constant, and a ${typeToString(expected)} is writable: ${this.declaredCell(expr, written, expected)}, or allocate the memory (lib/stack.ents)`)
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
      ? ` where a ${typeToString(pointer(this.defaultType(held), true))} is wanted: drop the & and give the value that type`
      : ' already: drop the &'
    this.error(ref.span.start, `${prefix}\`${text}\` is a writable cell of its own${typed}`)
  }

  // What to declare for a writable cell outside data: the data of the literal
  // written, where it is constants, or a cell its values are stored into.
  private declaredCell(expr: AST.Expr, written: string, wanted: ResolvedType): string {
    return constantLiteral(expr, (e) => this.textOf(e), (n) => this.moduleScope.symbols.has(n))
      ? `declare a cell, \`data name${this.dataTypeFor(expr, wanted)} = ${written}\`, and use its name`
      : 'declare a `data` cell, store the values into it and use its name'
  }

  // The type to write for a data of a literal that is given for `wanted`:
  // none where the type the data has of the literal alone is given for it too
  private dataTypeFor(expr: AST.Expr, wanted: ResolvedType | undefined): string {
    if (!wanted) return ''
    // (a data is never none: its type is the plain pointer or slice)
    const u = unwrap(wanted)
    const plain = (u.kind === 'pointer' || u.kind === 'slice') && u.optional ? { ...u, optional: false } as ResolvedType : wanted
    const type = this.alone(expr)
    const own = type && this.placeType(this.defaultType(type), expr)
    const o = own && unwrap(own)
    const cell = own && (o?.kind === 'pointer' || o?.kind === 'slice' ? { ...o, mutable: true } as ResolvedType : pointer(own, true))
    return cell && typeAssignable(plain, cell) ? '' : `: ${typeToString(plain)}`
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
      this.error(expr.span.start, `${prefix}a literal is constant, and a ${typeToString(expected)} is writable: ${this.declaredCell(expr, written, expected)}, or allocate the memory (lib/stack.ents)`)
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
    if (elemType.kind !== 'primitive' || elemType.max === undefined || granted.level > 0) return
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
      let count = this.exactly(expr.count)
      if (!count && !this.exprTypes.has(expr.count)) {
        this.alone(expr.count)
        count = this.exactly(expr.count)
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

  // Every reader sees the same value. Untyped operators fold before their
  // result takes a type. Typed operators wrap or round at each operation.
  evalComptimeExpr(expr: AST.Expr): ComptimeValue | null {
    const value = this.evaluated(expr, false)
    return value && !isAddress(value) ? value : null
  }

  // The number a length, a bound, a repeat count or an argument of a generic
  // type is: the arithmetic it is written with is computed on whole numbers, which wrap in no type, also
  // where a part has one ((4:u32) - 9 is -5). What depends on a width (~, a
  // rotation) and what a cast or a call gives is a value of its type. A def is
  // what it is written as, as if it stood there (3.1).
  private exactly(expr: AST.Expr): ComptimeValue | null {
    const { def, op, parts } = this.exactParts(expr)
    if (def?.exact) return def.exact.kind === 'none' ? null : def.exact
    if (!op) return parts.length > 0 ? this.exactly(parts[0]) : this.evalComptimeExpr(expr)
    const values = parts.map((part) => this.exactly(part))
    if (values.some((v) => v && v.kind !== 'int')) return this.evalComptimeExpr(expr)
    return values.includes(null) ? null : evaluateNumbers(op, values[0], values[1])
  }

  // Why an expression is no number, where exactly finds none: it divides by
  // zero, or shifts by a count no number is shifted by. Null for anything
  // else, which is no constant.
  private noNumber(expr: AST.Expr): NoNumber | null {
    const { def, op, parts } = this.exactParts(expr)
    if (def?.exact) return def.exact.kind === 'none' ? def.exact : null
    for (const part of parts) {
      const none = this.noNumber(part)
      if (none) return none
    }
    const [left, right] = parts.map((part) => this.exactly(part))
    if (!op || left?.kind !== 'int' || right?.kind !== 'int' || evaluateNumbers(op, left, right)) return null
    return { kind: 'none', why: op === '/' || op === '%' ? 'divides by zero' : `shift count ${right.value} is ${right.value < 0n ? 'negative' : 'too large'}` }
  }

  // The number written in a type, over every number the comptime parameters
  // may be (amounts.ts): computed as exactly computes the one it is.
  private amountIn(expr: AST.Expr): Amount {
    const { def, op, parts } = this.exactParts(expr)
    if (def?.exact) return def.exact.kind === 'int' ? fixedAmount(def.exact.value) : anyAmount
    if (op) return computedAmount(op === '-' && parts.length === 1 ? 'neg' : op, parts.map((part) => this.amountIn(part)))
    if (parts.length > 0) return this.amountIn(parts[0])
    if (expr.kind === 'LiteralExpr' && expr.param !== undefined) return expr.amount?.() ?? anyAmount
    // Anything else is what it is where no number reaches it
    const value = expr.kind === 'LiteralExpr' || this.reach(expr) === 0 ? this.evalComptimeExpr(expr) : null
    return value?.kind === 'int' ? fixedAmount(value.value) : anyAmount
  }

  // What exactly computes an expression from: the operator (or builtin) and
  // its operands, what is in parentheses or has an integer type written, or
  // the def it names. None of them for what is a value of its type.
  private exactParts(expr: AST.Expr): { op?: string; parts: AST.Expr[]; def?: Symbol & { kind: 'def' } } {
    const type = this.exprTypes.get(expr)
    const inner = groupedExpr(expr) ?? (expr.kind === 'AnnotationExpr' && type && isInteger(type) ? expr.expr : null)
    if (inner) return { parts: [inner] }
    const builtin = expr.kind === 'CallExpr' && expr.callee.kind === 'IdentExpr' && !this.calls.has(expr) && !this.lookup(expr.callee.name) ? expr.callee.name : ''
    if (expr.kind === 'UnaryExpr' && expr.op === '-') return { op: expr.op, parts: [expr.operand] }
    if (expr.kind === 'BinaryExpr' && EXACT_OPERATORS.has(expr.op)) return { op: expr.op, parts: [expr.left, expr.right] }
    if (expr.kind === 'CallExpr' && EXACT_BUILTINS.has(builtin)) return { op: builtin, parts: expr.args.flatMap((a) => a.value ?? []) }
    const def = expr.kind === 'IdentExpr' ? this.readAs.get(expr) ?? this.lookup(expr.name) : undefined
    return def?.kind === 'def' ? { parts: [], def } : { parts: [] }
  }

  private valueOf(expr: AST.Expr): StoredValue | null {
    const folded = this.constants.get(expr)
    if (folded && (this.inStorage || !isAddress(folded))) return folded
    const type = this.exprTypes.get(expr)
    const value = this.comptimeValue(expr)
    if (!value || !type) return value
    const held = constantIn(value, type)
    // Only overflow of the division itself traps. Subword integers divide
    // as i32 and truncate the quotient afterwards.
    if (expr.kind === 'BinaryExpr' && expr.op === '/' && held.kind === 'int' && value.kind === 'int'
      && held.value !== value.value && (byteSize(type) ?? 0) >= 4 && granted.level < 2) return null
    return held
  }

  private comptimeValue(expr: AST.Expr, builtin?: string): StoredValue | null {
    if (expr.kind === 'AnnotationExpr') return (this.inStorage ? this.literalAddress(expr.expr) : null) ?? this.valueOf(expr.expr)
    const address = this.inStorage ? this.addressValue(expr) : undefined
    if (address !== undefined) return address
    const compute = this.inStorage ? evaluateLaid : evaluateNumbers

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

    const grouped = groupedExpr(expr)
    if (grouped) return this.valueOf(grouped)
    // Concrete operands widen before evaluation, just as in the emitted code.
    const operand = (e: AST.Expr) => {
      const value = this.valueOf(e)
      const widened = this.coercions.get(e)
      return value && widened ? constantIn(value, widened) : value
    }
    if (expr.kind === 'CallExpr') {
      const call = this.calls.get(expr)
      if (call) return this.valueOf(call)
      // (inferring the call records what it gives of numbers alone)
      if (this.inStorage && expr.callee.kind === 'IdentExpr' && !this.lookup(expr.callee.name)) builtin = expr.callee.name
      if (builtin) {
        const [a, b] = expr.args.map(arg => arg.value && operand(arg.value))
        return compute(builtin, a, b)
      }
    }
    if (expr.kind === 'UnaryExpr') return compute(expr.op, this.valueOf(expr.operand))
    if (expr.kind === 'BinaryExpr') return compute(expr.op, operand(expr.left), operand(expr.right), this.exprTypes.get(expr.left))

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
        // The length of data, and of a range of it, is a number wherever
        // the data lies
        const length = this.inStorage ? null : this.storedValue(expr)
        if (length && !isAddress(length)) return length
        const literal = ungrouped(expr.object)
        // A known size is a constant expression only when evaluating
        // the receiver is itself constant.
        if (literal.kind === 'IdentExpr') {
          if ((this.readAs.get(literal) ?? this.lookup(literal.name))?.kind === 'global') return null
        } else if (!this.isConstantInitializer(literal)) return null
        if (literal.kind === 'ArrayExpr') return { kind: 'int', value: BigInt(literal.elements.length) }
        if (literal.kind === 'RepeatExpr') {
          const count = this.exactly(literal.count)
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
      if (holdsParam(resolvedType)) {
        sampling.used = true
        const sampled = byteSize(withParamsAs(resolvedType, () => sampleType(sampling.size)))
        return { kind: 'int', value: sampled === null ? sampling.size : BigInt(sampled) }
      }
    }

    if (expr.kind === 'CastExpr') {
      const to = this.exprTypes.get(expr)
      const value = this.valueOf(expr.expr)
      return value && to ? castConstant(value, to, expr.op) : null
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
      const source = this.inferExpr(decl.value)
      type = this.placeType(this.defaultOperand(decl.value, source, 'any'), decl.value)
      if (emptyArrayIn(source)) this.error(decl.value.span.start, 'cannot infer element type of empty array literal')
    }

    // A global's value is a constant, and what it holds the address of is
    // laid out where the global is declared.
    this.dropMeasured(decl.value)
    this.settleLiterals()
    if (!this.isConstantInitializer(decl.value)) {
      this.error(decl.value.span.start, `global initializer must be a compile-time constant`)
    }
    const written = decl.type
    const held = type
    type = this.heldByValue(type, (written ?? decl.pattern).span.start, () => (written ? typeText(written) : typeToString(held)))
    this.moduleScope.symbols.set(name, { kind: 'global', type })
    this.types.set(typeKey(decl.pattern.span.start, decl.pattern.kind), type)
    this.recordDefinition(name, decl.pattern.span.start)
    if (!written) this.placedBy(name, decl.value)
  }

  // Parts of a value refused where they are, whatever their type: an element
  // past the end, the length of what has none, a value that is not of the
  // type written on it or that it is cast to
  private refusedParts = new WeakSet<object>()
  private holdsRefused = false
  private refusePart(expr: AST.Expr): void {
    this.refusedParts.add(expr)
    this.holdsRefused = true
  }

  // Whether an expression is a refused value, which a declaration that
  // wants a constant says nothing more of: one inferred to have its error
  // already (an element past the end; a type's name where a value is wanted, 'Point' is a type or
  // 'u32' is a type; a refused operator, -true; a use of a def of one), or a
  // type's name not inferred yet.
  private refusedValue(expr: AST.Expr): boolean {
    let e = ungrouped(expr)
    while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
    // A value read when the program runs (a global, a parameter, a
    // variable) is no constant whatever its type: that is its own error.
    const refused = this.exprTypes.get(e) === RECOVERY || (this.holdsRefused && holdsNode(expr, (node) => this.refusedParts.has(node)))
    if ((refused && !this.readsRunTime(e)) || this.refusedDefUse(e)) return true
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
    // Parentheses enclose the value, including any widening inside them.
    const inner = groupedExpr(expr)
    if (inner && !this.isConstantInitializer(inner)) return false
    // A refused value has its error
    if (!inner && this.refusedValue(expr)) return true
    // none is constants, 0s
    if (isNoneLiteral(expr)) return true
    const value = this.storedValue(expr)
    if (value) {
      this.constants.set(expr, value)
      return true
    }
    if (inner) return true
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
    const stmts = decl.children.filter((item): item is AST.Statement => STATEMENT_KINDS.has(item.kind) || item.kind === 'FuncDecl')
    this.assignmentFlow().block(stmts)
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
    this.walkStatements(decl.children, item => {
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
    })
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
    const prevTargets = this.targets
    const prevOuterLabels = this.outerLabels
    const prevDefer = this.deferTargets
    const prevResults = this.resultsInOrder
    const prevIfLet = this.insideIfLetCondition
    const prevWriting = this.writingTo
    if (nested) {
      this.outerLabels = [...prevOuterLabels, ...prevTargets.flatMap((t) => (t.label ? [t.label.name] : []))]
      this.targets = []
      this.deferTargets = null
      this.resultsInOrder = null
      this.insideIfLetCondition = false
      this.writingTo = null
    }
    try {
      this.inFrame(frame, nested !== null, () => this.checkFuncBodyIn(decl, inst, nested !== null))
    } finally {
      this.targets = prevTargets
      this.outerLabels = prevOuterLabels
      this.deferTargets = prevDefer
      this.resultsInOrder = prevResults
      this.insideIfLetCondition = prevIfLet
      this.writingTo = prevWriting
    }
  }

  private checkFuncBodyIn(decl: AST.FuncDecl, inst: Instance | null, nested: boolean): void {
    const prevVariables = this.variables
    this.variables = new Map()
    const funcScope: Scope = { parent: this.currentScope, symbols: new Map(), func: true }

    const values = inst ? genericParams(inst.of).filter(isValueParam).map((p) => p.ident as string) : []
    this.inSignature(decl.signature, () => {
      this.bindFields(decl.signature.input, funcScope, 'param')
      if (decl.body.kind === 'Block') this.bindFields(decl.signature.output, funcScope, 'local')
    }, values)
    if (inst) {
      this.bindComptimeFuncs(inst, funcScope)
      this.bindComptimeValues(inst, funcScope)
    }

    // Check body
    const prevScope = this.currentScope
    const prevReturnType = this.currentReturnType
    this.currentScope = funcScope
    const results = this.typeToFields(decl.signature.output, true)
    const prevNames = this.namedResults
    this.namedResults = decl.body.kind === 'Block' ? results.flatMap(r => r.name ? [r.name] : []) : []
    this.currentReturnType = results.length === 1 ? results[0].type : tuple(results)
    if (decl.body.kind === 'Block') {
      this.checkBody(decl.body)
      if (!this.frame?.sampledRepeat) {
        // A result refused a parameter's name is the parameter (#605)
        const input = decl.signature.input
        const params = new Set(input.kind === 'CompositeType' ? input.fields.flatMap((f) => (f.ident ? [f.ident] : [])) : [])
        const flow = this.assignmentFlow(this.namedResults.filter((name) => !params.has(name)))
        flow.block(decl.body.stmts, decl.body.span.end - 1)
        if (results.length && !this.namedResults.length && flow.reachable) {
          this.error(decl.span.start, "a block body returns with 'return x'; for a single expression write '=> x'")
        }
      }
    } else {
      this.checkReturnValue(decl.body.expr)
      if (!this.frame?.sampledRepeat) this.assignmentFlow().expr(decl.body.expr)
    }
    this.namedResults = prevNames
    this.currentScope = prevScope
    this.currentReturnType = prevReturnType
    // The literals of a nested function are the outermost function's to
    // settle, at its end (they are in its body).
    if (!nested) this.settleLiterals()
    const name = inst ? inst.of.ident : decl.ident
    this.checkSize(`function '${name ?? 'anonymous'}'`, decl.span, decl.body.kind === 'Block' ? decl.body.stmts : decl.body.expr)
    this.variables = prevVariables
  }

  // Arrow bodies and explicit returns check their value the same way.
  // A test has no result.
  private checkReturnValue(expr: AST.Expr): void {
    const type = this.currentReturnType ?? tuple([])
    const prev = this.resultsInOrder
    this.resultsInOrder = type.kind === 'tuple' && type.fields.length > 1 ? tuple(type.fields) : null
    try {
      this.grantedUpTo(this.reach(expr) > 0 || this.resultReached() ? 2 : 0, () => this.checkExpr(expr, this.resultsInOrder ?? type))
    } finally {
      this.resultsInOrder = prev
    }
  }

  // Fill several results by position, whatever the value's fields are called.
  private resultsFilledBy(valueType: ResolvedType, results: ResolvedType): ResolvedType {
    const value = unwrap(valueType)
    if (results.kind !== 'tuple' || value.kind !== 'tuple' || value.fields.length !== results.fields.length) return results
    return tuple(results.fields.map((f, i) => ({ ...value.fields[i], type: f.type })))
  }

  private assignmentFlow(results = this.namedResults): Flow {
    return new Flow(this, 'assignment', results, (at, message) => this.error(at, message))
  }

  private bindFields(type: AST.Type, scope: Scope, kind: 'param' | 'local'): void {
    // Only CompositeType can have named fields
    if (type.kind !== 'CompositeType') return
    for (const field of type.fields) {
      if (field.ident) {
        const resolvedType = this.resolveHeld(field.type)
        const sym: Symbol = { kind, type: resolvedType }
        // Refused a def's name (signatureNameErrors), it is what the def is for a
        // later clash with the name, which is told the def's place (3.3)
        const def = this.defNamedField(field)
        if (def?.sym) this.clashed(sym, def.sym, true)
        else if (def) this.firstText.set(sym, def.where)
        // A nested function's own names hide nothing it could use (N9):
        // what is looked up here is what is seen where it is declared. One
        // refused a def's name, there or in a function around it, is told
        // that once.
        if (this.frame?.kind === 'nested' && !def) {
          const outer = this.lookup(field.ident)
          const taken = outer && this.capturableKind(outer)
          if (taken && outer && taken !== 'a def') this.error(field.span.start, `'${field.ident}' is already declared: a ${kind === 'param' ? 'parameter' : 'result'} of a nested function cannot reuse the name of ${taken}${this.declaredFirst(field.ident, outer)}`)
        }
        scope.symbols.set(field.ident, sym)
        this.registerVar(sym, field.ident, field.span.start)
        this.types.set(typeKey(field.span.start, field.kind), resolvedType)
        this.recordDefinition(field.ident, field.span.start, sym)
        this.noteVariable(field.span.start, field.ident, resolvedType, kind === 'param')
      }
    }
  }

  checkBody(body: AST.FuncBody): void {
    if (body.kind === 'Block') {
      this.checkBlock(body, false)
    } else {
      this.inferExpr(body.expr)
    }
  }

  // Keep existing declarations of this name working, as for builtins.
  private isUnreachable(stmt: AST.ExpressionStmt): boolean {
    return stmt.expr.kind === 'IdentExpr' && stmt.expr.name === 'unreachable' && !this.lookup('unreachable')
  }

  // valueUsed: the statement is the last of a block whose value something takes.
  checkStmt(stmt: AST.Statement, valueUsed = false): void {
    const loop = stmt.kind === 'WhileStmt' || stmt.kind === 'LoopStmt' || stmt.kind === 'ForStmt'
    const target = loop || stmt.kind === 'DoStmt'
    if (target) {
      const label = stmt.kind === 'LoopStmt' || stmt.kind === 'DoStmt' ? stmt.label : null
      // Labels are a namespace of their own: one names one of the loops and
      // dos around a branch, so two around it are never named alike.
      if (label && this.targets.some((t) => t.label?.name === label.name)) {
        this.error(label.span.start, `'${label.name}' already names a do or loop around this one: give this one another name`)
      }
      this.targets.push({ kind: loop ? 'loop' : 'do', label })
    }
    try {
      // A statement that no number reaches is checked as any is. (What a
      // block's value is for may be of a type one reaches, as a return's is.)
      const { level } = granted
      if (level > 0) granted.level = valueUsed || this.reach(stmt) > 0 || (stmt.kind === 'ReturnStmt' && this.resultReached()) ? 2 : 0
      try {
        this.checkStatement(stmt, valueUsed)
      } finally {
        granted.level = level
      }
    } finally {
      if (target) this.targets.pop()
    }
  }

  // The loop or do a break or continue goes to, with any error it has: a
  // named one goes to the loop or do of that name, an unnamed break leaves
  // the innermost loop or do, and an unnamed continue goes to the head of the
  // innermost loop, past any do, which has no head.
  private checkBranch(stmt: AST.BreakStmt | AST.ContinueStmt): void {
    const what = stmt.kind === 'BreakStmt' ? 'break' : 'continue'
    const label = stmt.label
    let at = this.targets.length - 1
    while (at >= 0 && !(label ? this.targets[at].label?.name === label.name : what === 'break' || this.targets[at].kind === 'loop')) at--
    if (at < 0) {
      if (label && !this.outerLabels.includes(label.name)) {
        this.error(label.span.start, `'${label.name}' names no do block or loop around this ${what}`)
      } else if (this.frame?.kind === 'nested') {
        // A nested function's loops and dos are its own (N26).
        this.error(stmt.span.start, `cannot ${what} out of a nested function`)
      } else if (what === 'break') {
        this.error(stmt.span.start, `cannot break outside a loop or do`)
      } else {
        const hint = this.targets.length ? `: a do has no head to continue to, and break leaves it` : ''
        this.error(stmt.span.start, `cannot continue outside a loop${hint}`)
      }
    } else if (what === 'continue' && this.targets[at].kind === 'do') {
      this.error(label!.span.start, `'${label!.name}' is a do, which has no head to continue to: break ${label!.name} leaves it, and continue goes to the head of a loop`)
    } else if (this.deferTargets !== null && at < this.deferTargets) {
      this.error(stmt.span.start, `cannot ${what} out of a deferred expression`)
    }
  }

  private checkStatement(stmt: AST.Statement, valueUsed: boolean): void {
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
        if (this.isUnreachable(stmt)) {
          this.traps.add(stmt)
          break
        }
        this.markStatement(stmt.expr, !valueUsed)
        if (valueUsed) this.inferExpr(stmt.expr)
        else this.defaultOperand(stmt.expr)
        break
      case 'DeferStmt': {
        const prev = this.deferTargets
        this.deferTargets = this.targets.length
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
            this.defaultOperand(stmt.expr)
          }
          // A constructor is written as a call, and makes a value only
          if (deferred.kind === 'CallExpr' && (this.payloads.has(deferred) || this.calls.get(deferred)?.kind === 'TupleExpr' || (deferred.callee.kind === 'IdentExpr' && this.lookup(deferred.callee.name)?.kind === 'type'))) {
            this.error(stmt.expr.span.start, `defer takes a call of a function: ${exprText(deferred.callee) ?? 'this'}(...) makes a value, which nothing would take`)
          }
        } finally {
          this.deferTargets = prev
          this.deferDepth--
        }
        break
      }
      case 'ReturnStmt':
        if (this.deferTargets !== null) {
          this.error(stmt.span.start, `cannot return from inside a deferred expression`)
        }
        if (stmt.value) {
          this.checkReturnValue(stmt.value)
        } else {
          const type = this.currentReturnType
          if (!this.namedResults.length && type && type.kind !== 'void' && !(type.kind === 'tuple' && type.fields.length === 0)) {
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
        const written = this.partWritten(stmt.target as AST.Expr)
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
          if (targetType) targetType = this.unprovenElement.get(stmt.target) ?? unwrapOptional(unwrap(targetType))
        }
        // (checkMutability looks at the target again: still the write.)
        this.checkMutability(stmt.target, stmt.span.start)
        this.writingTo = null
        if (targetType && stmt.op === '=') {
          const before = this.errors.length
          this.checkExpr(stmt.value, targetType, undefined, written)
          if (this.errors.length > before) this.errors[before].message += this.presentHint(stmt, targetType)
        } else if (targetType) {
          // The right operand alone cannot prove what a compound assignment stores.
          this.checkCompoundAssignment(stmt, targetType)
        } else {
          this.inferExpr(stmt.value)
        }
        break
      }
      case 'WhileStmt':
        this.checkCondition(stmt.condition)
        this.checkBody(stmt.body)
        break
      case 'LoopStmt':
      case 'DoStmt':
        this.checkBody(stmt.body)
        break
      case 'ForStmt': {
        // A fixed array in memory is looped over where it is there, as a
        // *[N]T: one in registers is no loop's.
        const iterated = this.reachInPlace(stmt.iterable, this.receiver(stmt.iterable))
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
        } else if (count && stmt.binding.address) {
          this.error(stmt.binding.span.start, `a count loop has no elements to take the address of: for ${stmt.binding.value} in n counts`)
        }
        if (iterableType.kind === 'comptime_int') {
          // The largest count bounds the loop variable independently of its type.
          const rangeMax = iterableType.values.reduce((max, n) => (n > max ? n : max), 0n)
          elemType = primitive('u32', rangeMax > 0n ? rangeMax : undefined)
          this.defaultOperand(stmt.iterable, iterableType, '32 bits')
        } else if (iterableType.kind === 'slice') {
          elemType = iterableType.element
        } else if (pointee?.kind === 'array' && pointee.sizes?.length === 1 && typeof pointee.sizes[0] === 'number') {
          elemType = pointee.element
          if (pointee.sizes[0] > 0 || granted.level > 0) indexType = primitive('u32', pointee.sizes[0] || 1)
        } else if (pointee?.kind === 'array' && framedArray(iterableType)) {
          // A terminated array is read up to its zero (5.16)
          elemType = pointee.element
        } else if (iterableType.kind === 'pointer' && pointee?.kind === 'array' && pointee.sizes !== null && pointee.sizes.length > 1 && pointee.sizes.every((s) => typeof s === 'number')) {
          // A packed *[NxM]T is walked by its rows, each the *[M]T that p[i]
          // is (#215).
          elemType = pointer(array(pointee.element, pointee.sizes.slice(1)), iterableType.mutable)
          if ((pointee.sizes[0] as number) > 0 || granted.level > 0) indexType = primitive('u32', (pointee.sizes[0] as number) || 1)
        } else if (iterableType.kind === 'primitive' && isInteger(iterableType) && (byteSize(iterableType) ?? 8) <= 4) {
          // A typed constant count (p.len, sizeof(T), 7:u32) is a constant
          // count; a ranged one is below the count's largest value (#231).
          const known = this.rangeValue(stmt.iterable)
          const most = known?.kind === 'int' ? known.value : iterableType.max !== undefined ? iterableType.max - 1n : 0n
          const bound = known || iterableType.max !== undefined ? this.rangeBound(most, 1n << 32n, granted.level > 0 && this.reach(stmt.iterable) > 0) : most
          if (bound > 0n && bound <= 0xFFFFFFFFn) elemType = primitive('u32', bound)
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
          this.error(stmt.iterable.span.start, `a loop count must be an integer of at most 32 bits, not ${typeToString(iterableType)}`)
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
          this.checkBody(stmt.body)
        } finally {
          this.currentScope = scope
        }
        break
      }
      case 'AssertStmt': {
        this.checkCondition(stmt.expr)
        const value = this.evalComptimeExpr(stmt.expr)
        if (value?.kind === 'bool' && !value.value) this.traps.add(stmt)
        break
      }
      case 'BreakStmt':
      case 'ContinueStmt':
        this.checkBranch(stmt)
        if (stmt.when) this.checkCondition(stmt.when)
        break
    }
  }

  // x op= v is x = x op v with the result stored back in x: the operator has
  // to apply to x's type, and v has to widen to it (x can't widen to v's).
  private checkCompoundAssignment(stmt: AST.AssignmentStmt, targetType: ResolvedType): void {
    const op = stmt.op.slice(0, -1)
    const target = unwrap(this.resolvedFirst(stmt.span.start, targetType, `use '${stmt.op}' on`))
    // A variable of a type parameter: as its operator does (paramOperands)
    if (target.kind === 'param') {
      const needed = operatorRequirement(op)
      if (!meetsRequirement(target, needed)) {
        this.error(stmt.span.start, classNeeded(`'${stmt.op}'`, target, needed))
        this.inferExpr(stmt.value)
        return
      }
      if (!SHIFT_OPS.has(op)) {
        const value = this.inferExpr(stmt.value)
        this.coerce(stmt.value, value, targetType)
        this.checkDivisor(op, stmt, value, target)
        return
      }
      const valueType = this.inferExpr(stmt.value)
      const value = unwrap(valueType)
      if (value.kind === 'param' ? inClass(value, 'int') : value.kind === 'comptime_int' || isInteger(value)) {
        this.checkShiftCount(stmt.span.start, stmt.value, value, target)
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
      if (pointerProblem) {
        this.error(stmt.span.start, pointerProblem.replace(`'${op}'`, `'${stmt.op}'`))
      } else if (target.kind === 'pointer' && value.kind === 'comptime_int') {
        this.defaultOperand(stmt.value, valueType)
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
      // A literal count takes its own default.
      const valueType = this.inferExpr(stmt.value)
      const value = unwrap(valueType)
      if (value.kind === 'param') {
        // A count of an int type parameter is an integer count (8.3)
        if (!inClass(value, 'int')) {
          this.error(stmt.value.span.start, classNeeded(`'${stmt.op}'`, value, 'int'))
          return
        }
      } else if (value.kind !== 'comptime_int' && !isInteger(value)) {
        this.error(stmt.value.span.start, `'${stmt.op}' needs an integer count, not ${typeToString(valueType)}`)
        return
      }
      if (!this.checkShiftCount(stmt.span.start, stmt.value, value, targetType)) return
      this.checkResultInRange(stmt, op, targetType)
      return
    }
    const reported = this.errorsReported
    if (op === '/' || op === '%') {
      const type = this.inferExpr(stmt.value)
      this.coerce(stmt.value, type, targetType)
      if (this.errorsReported === reported) this.checkDivisor(stmt.op, stmt, type, targetType)
    } else this.checkExpr(stmt.value, targetType)
    if (this.errorsReported === reported) this.checkResultInRange(stmt, op, targetType)
  }

  // x op= v stores x op v back in x, so the result has to fit x's range, as
  // in the plain x = x op v: with i: u32#16, i += 1 can make 16, which an
  // index proven by the range would then pass. A constant v keeps a range
  // (i &= 7, i >>= 1, i %= 4), and so may a ranged one (i *= j with a
  // j: u32#2); any other value drops it.
  private checkResultInRange(stmt: AST.AssignmentStmt, op: string, targetType: ResolvedType): void {
    const target = unwrap(targetType)
    if (target.kind !== 'primitive' || target.max === undefined) return
    const constant = this.evalComptimeExpr(stmt.value)
    // x on the right of x = x op v is read, with the range it has there
    const place = this.partOf(stmt.target as AST.Expr)
    const read = unwrap((place && this.narrowedType(place.key, place.sym, stmt.target.span.start)) ?? target)
    const result = constant?.kind === 'int' ? this.operatorRange(op, read, stmt.value, true)
      : this.rangedOperands(op, read, this.exprTypes.get(stmt.value) ?? RECOVERY, target) ?? stripMax(target)
    if (granted.level > 0 || (result.kind === 'primitive' && result.max !== undefined && result.max <= target.max)) return
    this.error(stmt.span.start, `cannot assign ${typeToString(result)} to ${typeToString(targetType)} (the result of '${stmt.op}')`)
  }

  // Blocks, including test bodies, carry one set of bounds forward. Index
  // writes once, when the first bound needs one, instead of searching the
  // rest of the block for each variable.
  private walkStatements<T extends AST.TestItem>(stmts: T[], check: (stmt: T, last: boolean) => void): void {
    this.inFlow(stmts, (after, given) => {
      for (const stmt of stmts) {
        const last = stmt === stmts.at(-1)
        for (const [comparison, first] of statedComparisons(stmt)) this.stated.set(comparison, first)
        check(stmt, last)
        if (last) break
        if ((stmt.kind === 'ReturnStmt' || stmt.kind === 'BreakStmt' || stmt.kind === 'ContinueStmt') && stmt.when) {
          after(stmt.when, this.boundsFrom(stmt.when, false))
        } else if (stmt.kind === 'ExpressionStmt' && stmt.expr.kind === 'IfExpr') {
          after(stmt.expr, this.boundsAfterIf(stmt.expr))
        } else if (stmt.kind === 'AssertStmt') {
          // assert c is if !c { trap }: after it c holds (#581)
          after(stmt.expr, this.boundsFrom(stmt.expr, true))
        } else if (stmt.kind === 'LetStmt') {
          const bounds = this.letBounds.get(stmt)
          if (bounds && stmt.value) after(stmt.value, new Bounds(bounds))
        } else if (stmt.kind === 'AssignmentStmt' && stmt.target.kind === 'SliceExpr') {
          // A fill or a copy that ran has tested its bytes (countIsHeld)
          after(stmt.target, this.boundsOfCount(stmt.target))
        }
        given(stmt)
      }
    })
  }

  // The comparisons a let before their statement can go before, and whether
  // each is the first thing its statement runs (statedComparisons)
  private readonly stated = new WeakMap<AST.Expr, boolean>()

  // The bounds that hold after an if: those that hold in every branch that
  // can reach its end, its condition and the earlier ones' being false known
  // there. Without an else, the if ends where every condition is false.
  private boundsAfterIf(expr: AST.IfExpr): Bounds {
    // What the conditions so far say where they are false, and what holds
    // where one of the branches so far ends
    const seen = new Bounds()
    let after: Bounds | null = null
    const ends = (here: Bounds) => {
      after = after ? after.or(seen, here) : here.and(seen)
    }
    const exit = this.exitingCondition.get(expr)
    for (const [i, arm] of [expr, ...expr.elifs].entries()) {
      if (i === exit) break
      if (!bodyTerminates(arm.thenBranch, this)) {
        if (arm.pattern) return new Bounds()
        ends(this.boundsFrom(arm.condition, true))
      }
      if (!arm.pattern) this.boundsFrom(arm.condition, false, seen)
    }
    if (exit === undefined && (!expr.else_ || !bodyTerminates(expr.else_, this))) ends(new Bounds())
    return after ?? new Bounds()
  }

  // Why a variable whose type is that of its value (placedBy), or a part of
  // one, takes no value that may be none, and how to write the let of one
  // that does
  private presentHint({ target, value }: AST.AssignmentStmt, type: ResolvedType): string {
    const given = this.exprTypes.get(value)
    if (!isNoneLiteral(value) && !(given && unresolvedOptional(given, type))) return ''
    const whole = this.withPart(target, optionalOf(type))
    const sym = whole && this.lookup(whole.name)
    if (!whole || sym?.kind !== 'local' || !this.placeValues.has(sym)) return ''
    const shown = typeToString(type)
    return `. '${this.textOf(target as AST.Expr)}' is ${article(shown)} ${shown}, the type of what its let gives it, which is always there: for one that may be none, write let ${whole.name}: ${typeToString(whole.type)} = ...`
  }

  // The variable a part held in registers is of, and its type with another
  // for that part. Null where the part is of a named type, or in memory.
  private withPart(place: AST.LValue, type: ResolvedType): { name: string; type: ResolvedType } | null {
    if (place.kind === 'IdentExpr') return { name: place.name, type }
    const of = place.kind === 'MemberExpr' ? this.exprTypes.get(place.object) : null
    if (place.kind !== 'MemberExpr' || of?.kind !== 'tuple') return null
    const step = stepName(place)
    const fields = of.fields.map((f, i) => (step === `.${i}` || step === `.${f.name}` ? { ...f, type } : f))
    return this.withPart(ungrouped(place.object) as AST.LValue, { ...of, fields })
  }

  checkLetStmt(stmt: AST.LetStmt): void {
    let type: ResolvedType
    if (stmt.type) {
      type = this.resolveType(stmt.type)
      // The annotation stands,
      // even where the value does not fit it.
      if (stmt.value) this.checkExpr(stmt.value, type)
      else if (stmt.pattern.kind !== 'IdentPattern' || stmt.pattern.name === '_') {
        this.error(stmt.pattern.span.start, 'a declaration without a value needs one variable name')
      }
    } else if (!stmt.value) {
      this.error(stmt.pattern.span.start, 'a declaration needs a type or a value')
      type = RECOVERY
    } else {
      // A variable with no type is of its value's type (a constant's is its
      // default), and nothing later changes it
      const before = this.errorsReported
      const valueType = this.inferExpr(stmt.value)
      // An empty array literal has no type to write: also its address, `&[]`,
      // and either in a tuple, `(&[], 1)`
      if (before === this.errorsReported && emptyArrayIn(valueType)) {
        this.error(stmt.value.span.start, 'cannot infer element type of empty array literal')
      }
      type = this.defaultOperand(stmt.value, valueType, 'any')
    }
    // The variable is held by value: said where its type is written, or else
    // at the variable
    const written = stmt.type
    const held = type
    type = this.heldByValue(type, (written ?? stmt.pattern).span.start, () => (written ? typeText(written) : typeToString(held)))

    // Add bindings from pattern and record types
    this.letBounds.delete(stmt)
    this.bindPattern(stmt.pattern, type, (name, field) => {
      // Each part held in registers is a variable: what it starts with is a
      // range it has up to its own first assignment.
      const declared = stmt.type ? field : plainParts(field)
      const bounds = this.letBounds.get(stmt) ?? new Map<string, bigint>()
      // (a part of an array literal has its own range where that is less
      // than the one its elements agreed on)
      const add = (key: string, max: bigint) => {
        const known = bounds.get(key)
        if (known === undefined || max < known) bounds.set(key, max)
      }
      if (stmt.value && stmt.pattern.kind === 'IdentPattern') this.valueRanges(declared, stmt.value, name, add)
      else partRanges(declared, field, name, add)
      if (bounds.size > 0) this.letBounds.set(stmt, bounds)
      return declared
    })
    if (!stmt.type && stmt.value && stmt.pattern.kind === 'IdentPattern') this.placedBy(stmt.pattern.name, stmt.value)
    const ranges = this.letBounds.get(stmt)
    if (!stmt.type && stmt.pattern.kind === 'IdentPattern' && ranges) {
      const sym = this.lookup(stmt.pattern.name)
      if (sym?.kind === 'local') this.initialRanges.set(sym, { declared: sym.type, value: type, ranges, writes: [] })
    }
  }

  // The ranges a variable of type `declared` starts with, given `value`: each
  // part's is that of the value written for it, or of the part of a value's
  // type (partRanges).
  private valueRanges(declared: ResolvedType, value: AST.Expr, key: string, add: (key: string, max: bigint) => void): void {
    const e = ungrouped(value)
    const d = unwrap(declared)
    const given = e.kind === 'TupleExpr' ? e.elements : e.kind === 'CallExpr' && this.isConstructor(e) ? e.args : null
    if (given && d.kind === 'tuple' && given.length === d.fields.length) {
      for (const [i, arg] of given.entries()) {
        const part = argValue(arg)
        const at = arg.name ? fieldIndex(d.fields, arg.name) : -1
        if (part) this.valueRanges(d.fields[at >= 0 ? at : i].type, part, `${key}.${at >= 0 ? at : i}`, add)
      }
    } else if (e.kind === 'ArrayExpr' && d.kind === 'array' && isValueArray(d)) {
      partRanges(declared, this.exprTypes.get(value) ?? declared, key, add)
      for (const [i, part] of e.elements.entries()) this.valueRanges(d.element, part, `${key}[${i}]`, add)
    } else partRanges(declared, this.exprTypes.get(value) ?? declared, key, add)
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
    for (const { name } of setPatternNames(stmt.pattern)) {
      const sym = this.lookup(name)
      if (sym) this.initialRanges.get(sym)?.writes.push({ key: name, text: name, type: null })
    }
    const before = this.errorsReported
    const own = this.inferExpr(stmt.value)
    const shape = unwrap(own)
    // The pattern supplies a destination for the parts of a written
    // value. A stored tuple stays on the stack in its own representation.
    if (shape.kind === 'tuple') {
      const target = this.setTarget(stmt.pattern, shape, [stmt.value])
      this.emitLiteral(stmt.value, target, '')
    }
    const checked = this.exprTypes.get(stmt.value) ?? own
    this.validatePatternBindingsExist(stmt.pattern, this.errorsReported > before ? RECOVERY : checked)
  }

  // Each variable is the destination of what is written for it. A tuple that
  // is a value already, in a branch or a field too, keeps its own type.
  private setTarget(pattern: AST.Pattern, own: ResolvedType, sites: (AST.Expr | undefined)[]): ResolvedType {
    if (pattern.kind === 'IdentPattern') {
      const sym = pattern.name !== '_' && this.lookup(pattern.name)
      return sym && isVariable(sym) ? sym.type : this.defaultType(own)
    }
    const t = unwrap(own)
    if (t.kind !== 'tuple' || !sites.every(site => tupleLiterals(site, this))) return this.defaultType(own)
    return tuple(t.fields.map((f, i) => {
      const named = pattern.elements.find(e => e.kind === 'named' && e.field === f.name)
      const positional = pattern.elements[i]
      const part = named ?? (positional?.kind === 'positional' ? positional : undefined)
      if (!part) return { ...f, type: this.defaultType(f.type) }
      const dest: AST.Pattern = part.kind === 'named'
        ? { kind: 'IdentPattern', name: part.binding ?? part.field, span: pattern.span }
        : part.pattern
      return { ...f, type: this.setTarget(dest, f.type, sites.flatMap(site => fieldSites(site, t, f, this))) }
    }))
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
          // (names drop, #624)
          const widened = aggregate(to) && aggregate(from) && !typeEquals(to, namesDropped(from, to))
          if (widened || !typeAssignable(sym.type, fieldType) || !sameRepresentation(fieldType, sym.type)) {
            this.error(pattern.span.start, `cannot assign to '${varName}' (${typeToString(sym.type)}) from a field of type ${typeToString(fieldType)}`)
          }
        }
        this.checkPatternParts(pattern, unwrappedType, type)
        for (const element of pattern.elements) {
          if (element.kind === 'named') {
            const varName = element.binding ?? element.field
            const sym = this.lookup(varName)
            if (varName === '_') {
              // _ sets nothing
            } else if (!sym) {
              this.error(pattern.span.start, `cannot assign to '${varName}': not defined`)
            } else if (!isVariable(sym)) {
              this.error(pattern.span.start, `cannot assign to '${declaredName(varName)}': ${notAVariable(sym)}`)
            } else if (sym.kind === 'global' && sym.fromHost) {
              this.error(pattern.span.start, `cannot assign to '${varName}': ${READ_ONLY_IMPORT}`)
            } else if (isLoopVariable(sym)) {
              this.error(pattern.span.start, `cannot assign to '${varName}': ${READ_ONLY_LOOP}`)
            }
            if (varName !== '_') this.recordReference(varName, namedPartAt(element))
            // As in a let: a part names a field the value has, or nothing
            // would be assigned to its variable
            const field = fieldNamed(unwrappedType.fields, element.field)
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

  // The initial bounds of the variables a let binds, up to their first writes.
  private letBounds = new WeakMap<AST.LetStmt, Map<string, bigint>>()
  // What a let with no type written started with, for messages after a write:
  // the type it has, its value's, the ranges of its parts, and each write of
  // a part, with the type of what is written (null where the operator's is
  // not known to fit).
  private initialRanges = new WeakMap<Symbol, InitialRanges>()
  // Where each variable a let declares is declared
  private letAt = new WeakMap<Symbol, number>()

  // Declares a variable that a `for` or an `if let` binds, in
  // `scope`, the scope its body is checked in. It never has the name of a
  // variable the body would see without it: a parameter, a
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
    // _ binds nothing: no name to clash, none to read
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

  // A let of a named result's name: the result is assigned, not declared
  private resultClash(name: string, existing: Symbol | undefined): string {
    return existing?.kind === 'local' && this.namedResults.includes(name) ? `: '${name}' is a named result; assign it, ${name} = …` : ''
  }

  private bindPattern(pattern: AST.Pattern, type: ResolvedType, binding: (name: string, field: ResolvedType) => ResolvedType): void {
    switch (pattern.kind) {
      case 'IdentPattern': {
        // _ binds nothing: the value is dropped (6.5)
        if (pattern.name === '_') {
          this.types.set(typeKey(pattern.span.start, pattern.kind), type)
          break
        }
        type = binding(pattern.name, type)
        const existing = this.lookup(pattern.name)
        const refused = !!existing && !!takenName(this.firstOf(existing)) && !this.declared.has(pattern)
        const nestedFirst = this.nestedNamedBefore(pattern.name, pattern.span.start)
        if (nestedFirst && this.frame) {
          if (!this.declared.has(pattern)) this.error(pattern.span.start, this.ownNameError(pattern.name, this.frame, nestedFirst))
        } else if (refused) {
          this.error(pattern.span.start, `'${pattern.name}' is already declared in this scope${this.declaredFirst(pattern.name, existing)}${this.resultClash(pattern.name, existing)}`)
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
            if (element.kind === 'positional') this.bindPattern(element.pattern, RECOVERY, binding)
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
            const tupleField = fieldNamed(unwrappedType.fields, element.field)
            if (!tupleField) {
              this.error(pattern.span.start, `field '${element.field}' not found in ${typeToString(type)}`)
              this.bindNamedPart(pattern, element, RECOVERY)
              continue
            }
            this.usedField(tupleField, element.span.start)
            const field = tupleField.type
            this.bindNamedPart(pattern, element, binding(element.binding ?? element.field, field))
          } else {
            // Positional pattern: (a, b) - match by index
            const index = pattern.elements.indexOf(element)
            if (index >= unwrappedType.fields.length) {
              // Said once, by checkPatternParts
              this.bindPattern(element.pattern, RECOVERY, binding)
              continue
            }
            const fieldType = unwrappedType.fields[index].type
            this.bindPattern(element.pattern, fieldType, binding)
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
      const index = element.kind === 'named' ? fieldIndex(fields, element.field) : i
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
    // _ binds nothing, as by position
    if (varName === '_') {
      this.types.set(typeKey(at, 'Binding'), type)
      return
    }
    const existing = this.lookup(varName)
    const refused = !!existing && !!takenName(this.firstOf(existing)) && !this.declared.has(element)
    const nestedFirst = this.nestedNamedBefore(varName, at)
    if (nestedFirst && this.frame) {
      if (!this.declared.has(element)) this.error(pattern.span.start, this.ownNameError(varName, this.frame, nestedFirst))
    } else if (refused) {
      this.error(pattern.span.start, `'${varName}' is already declared in this scope${this.declaredFirst(varName, existing)}${this.resultClash(varName, existing)}`)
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
  private defaultType(type: ResolvedType): ResolvedType {
    switch (type.kind) {
      case 'comptime_int':
        return primitive('i32')
      case 'comptime_float':
        return primitive('f64')
      case 'array':
      case 'slice': {
        const element = this.defaultType(type.element)
        if (type.kind === 'array' && type.sizes?.includes('_')) return pointer(array(element, type.sizes))
        return element === type.element ? type : { ...type, element }
      }
      case 'tuple': {
        let changed = false
        const fields = type.fields.map(f => {
          const ct = this.defaultType(f.type)
          if (ct !== f.type) changed = true
          return { ...f, type: ct }
        })
        return changed ? { ...type, fields } : type
      }
      case 'pointer': {
        const ct = this.defaultType(type.pointee)
        return ct !== type.pointee ? { ...type, pointee: ct } : type
      }
      default:
        return type
    }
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
      if (granted.level === 0) this.error(type.span.start, tooLarge(typeText(type)))
      return RECOVERY
    }
    // A tuple field can fail on a length or bound without naming a type.
    // Keep the whole tuple for display, including a single result field.
    if (resolved.kind === 'tuple') {
      if (resolved.fields.some(f => unresolved(f.type))) writtenAs.set(resolved, typeText(type))
    } else if (resolved !== RECOVERY && unresolved(resolved) && typeUses(type).length > 0) {
      writtenAs.set(resolved, typeText(type))
    }
    return resolved
  }

  // resolveType, for each part of a type written in place
  private resolveTypeParts(type: AST.Type): ResolvedType {
    switch (type.kind) {
      case 'PrimitiveType': {
        // A bound written as a name or an expression is computed here: u32#n
        // in an instance is u32#8.
        let bound = type.bound ? this.typeNumber(type.bound, 'range bound') : type.max === undefined ? undefined : BigInt(type.max)
        if (bound === null) return RECOVERY
        if (bound === undefined) return primitive(type.name)
        const amount = granted.level === 0 ? null : type.bound ? this.amountIn(type.bound) : fixedAmount(bound)
        amount?.atMost(unsignedLimit(primitive(type.name)) ?? 0n)
        const problem = boundProblem(type.name, bound)
        if (problem) {
          if (granted.level === 0) {
            this.error((type.bound ?? type).span.start, problem)
            return RECOVERY
          }
          bound = 1n // granted to be legal, so it is one that is
        }
        const result = primitive(type.name, bound)
        if (amount) setAmount(result, amount)
        // Keep the computed bound for checking, but show the declaration's
        // expression in diagnostics. A sample must never supply a number
        // in a suggested edit, even when the bound is a calculation.
        if (sampledLook && type.bound) writtenAs.set(result, typeText(type))
        return result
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
          else if (unresolved(pointee) || held.kind === 'forward_ref') this.noSizeChecks?.push({ type, element: pointee, pointee: true, applied: [...this.applyStack] })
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
          let length = this.typeNumber(type.length as AST.Expr, 'array length')
          if (length === null) return RECOVERY
          const problem = lengthProblem(length)
          if (problem) {
            if (granted.level === 0) {
              this.error((type.length as AST.Expr).span.start, problem)
              return RECOVERY
            }
            length = 1n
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
        let result = array(element, sizes.length > 0 ? sizes : null)
        // An array has at most 4294967295 bytes, wherever it is: its size is
        // a u32 (sizeof), and so is the byte offset of every element a proven
        // index reaches. An array of arrays is nested, its rows in place.
        const bytes = arrayBytes(result)
        if (bytes !== null && bytes > MAX_ARRAY_BYTES) {
          if (granted.level === 0) {
            this.error(type.span.start, arrayTooLarge(result, bytes))
            return RECOVERY
          }
          result = array(element, [1])
        }
        if (sampledLook && type.length) writtenAs.set(result, typeText(type))
        if (granted.level > 0 && sizes.length === 1 && typeof sizes[0] === 'number') {
          setAmount(result, type.length ? this.amountIn(type.length) : fixedAmount(BigInt(sizes[0])))
          amountOf(result).atMost(BigInt(MAX_ARRAY_BYTES))
          fitsIn(result, BigInt(MAX_ARRAY_BYTES))
        }
        // One of a type declared further down is measured once it is
        if (bytes === null && this.arrayChecks && result.sizes?.every((n) => typeof n === 'number')) {
          this.arrayChecks.push({ type: result, at: type.span.start, applied: [...this.applyStack] })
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
        if (granted.level > 0) fitsIn(made, BigInt(MAX_ARRAY_BYTES))
        const bytes = byteSize(made)
        // A field of a type declared further down has no size yet: the
        // struct is measured once the types are declared.
        if (bytes === null && this.sizeChecks) this.sizeChecks.push({ type: made, at: type.span.start, applied: [...this.applyStack] })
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
      this.noSizeChecks.push({ type, element, applied: [...this.applyStack] })
      return
    }
    if (unresolved(element) || elementSize(element) !== 0) return
    this.error(type.span.start, `${typeText(type)} is a sequence in memory of ${typeToString(element)}, which has no size: its elements would have no addresses of their own`)
  }

  // The number a length or a bound is written as: any compile-time constant,
  // computed exactly, as no type (exactly). Null, with the error reported,
  // for anything else.
  private typeNumber(expr: AST.Expr, what: 'array length' | 'range bound' | 'data address'): bigint | null {
    // The value of a refused def has its error at the def.
    if (this.refusedDefUse(ungrouped(expr))) return null
    this.collectDefsIn(expr)
    return this.withBelow(expr, () => this.unlaid(() => this.knownNumber(expr, what)))
  }

  private knownNumber(expr: AST.Expr, what: 'array length' | 'range bound' | 'data address'): bigint | null {
    // A typed constant is what it is in any expression: 300:u8 is an error,
    // and ~0:u8 is 255 (see exactly).
    const before = this.errorsReported
    const names = unknownNames(expr)
    if (names.every(n => this.lookup(n.name) || PRIMITIVE_NAMES.has(n.name))) {
      this.runTimeArgument++
      try {
        this.inferExpr(expr)
      } finally {
        this.runTimeArgument--
      }
    }
    if (this.errorsReported > before) return null
    const value = this.exactly(expr)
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
    const unknown = names.find((name) => !this.lookup(name.name) && !this.isLeftOut(name.name) && !this.signatureNames?.has(name.name) && !this.valueNames.has(name.name))
    if (unknown) {
      if (!this.unknownInTypes.has(unknown.span.start)) this.error(unknown.span.start, this.unknownIdentifier(unknown.name, true))
      if (!this.unknownInTypes.has(unknown.span.start)) marked(() => this.unknownInTypes.delete(unknown.span.start), () => this.unknownInTypes.add(unknown.span.start))
      this.unknownInTypes.add(unknown.span.start)
      return null
    }
    const none = this.noNumber(expr)
    if (none || this.besidesLeftOut(expr, () => this.dividesByZero(expr))) {
      this.error(expr.span.start, noNumberText(what, none))
      return null
    }
    const name = ungrouped(expr)
    const param = name.kind === 'IdentExpr' && (this.signatureNames?.get(name.name) === 'param' || this.lookup(name.name)?.kind === 'param')
    const hint = param && name.kind === 'IdentExpr' ? `: '${name.name}' is a parameter; to give it at compile time, write comptime ${name.name}: u32` : ''
    this.error(expr.span.start, `${what} must be a compile-time constant${hint}`)
    return null
  }

  private unknownInTypes = new Set<number>()

  // A comptime argument is checked against its parameter below. Look
  // first for its own value, with all its operators and calls resolved.
  private constantArgument(expr: AST.Expr): ComptimeValue | null {
    if (!this.exprTypes.has(expr)) this.attempt(() => this.inferExpr(expr))
    return this.evalComptimeExpr(expr)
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
      if (!decl || this.collectedDefs.has(decl) || this.lookup(name.name) || this.namesBelow(decl.value)) continue
      const scope = this.currentScope
      this.currentScope = this.moduleScope
      try {
        this.collectDef(decl)
      } finally {
        this.currentScope = scope
      }
    }
  }

  // The module's data by name, and the data and defs being looked at by
  // withBelow: one that comes back to itself has no value
  private dataDecls = new Map<string, AST.DataDecl>()
  private lookingBelow = new Set<string>()
  // The names of data and defs in types resolved before those are
  // collected, for their uses (see checkModule)
  private usesBelow: AST.IdentExpr[] = []

  // Whether an expression names data the module has not collected yet, or a
  // def that does: any such def while one is looked at (the type of data
  // below may be sized by a def below it)
  private namesBelow(expr: AST.Expr, seen = new Set(this.lookingBelow)): boolean {
    return unknownNames(expr).some(({ name }) => {
      if (this.lookup(name) || seen.has(name)) return false
      seen.add(name)
      const def = this.defDecls.get(name)
      return this.dataDecls.has(name) || (!!def && (this.lookingBelow.size > 0 || this.namesBelow(def.value, seen)))
    })
  }

  // Runs `work`, which evaluates a number in a type or a signature, with the
  // data it names known, whatever is declared first: `[table.len]u8` above
  // `data table`. Only its type is found ahead of its turn, and its length;
  // it is collected, and laid out, where it is declared.
  private withBelow<T>(expr: AST.Expr, work: () => T): T {
    if (!this.namesBelow(expr)) return work()
    const known: string[] = []
    for (const ident of unknownNames(expr)) {
      if (this.lookup(ident.name)) continue
      const sym = this.symbolBelow(ident.name)
      if (!sym) continue
      this.moduleScope.symbols.set(ident.name, sym)
      known.push(ident.name)
      if (this.lookingBelow.size === 0) this.usesBelow.push(ident)
    }
    try {
      return work()
    } finally {
      for (const name of known) this.moduleScope.symbols.delete(name)
    }
  }

  private symbolBelow(name: string): Symbol | null {
    const data = this.dataDecls.get(name)
    const value = data?.value ?? this.defDecls.get(name)?.value
    if (!value || this.lookingBelow.has(name)) return null
    this.lookingBelow.add(name)
    const outer = this.currentScope
    this.currentScope = this.moduleScope
    try {
      return this.withBelow(value, () => this.attempt(() => {
        if (data) return this.dataBelow(data)
        const type = this.inferExpr(value)
        const number = this.evalComptimeExpr(value)
        if (!number) return null
        const exact = this.exactly(value)
        const sym = { kind: 'def' as const, type, value: number, ...(exact && { exact }) }
        this.defsAsWritten.set(sym, { value, scope: this.moduleScope, fits: new Set() })
        return sym
      }))
    } finally {
      this.currentScope = outer
      this.lookingBelow.delete(name)
    }
  }

  // The type data will have, and the number of elements of a slice's
  private dataBelow(decl: AST.DataDecl): Symbol | null {
    const value = ungrouped(decl.value)
    const declared = decl.type ? this.resolveType(decl.type) : null
    const inferred = this.inferExpr(decl.value, declared ? unwrap(declared) : undefined)
    const literal = this.extractDataLiteral(value, inferred, declared)
    if (!literal) return null
    const id = literal.expr.span.start
    const type = unwrap(literal.ptrType)
    if (type.kind === 'slice') {
      const length = this.sliceLength(literal.expr, type.element)
      if (!byteSize(type.element) || length === 'inferred') return null
      this.types.set(typeKey(id, 'DataTarget'), array(type.element, [length]))
    }
    return { kind: 'def', type: literal.ptrType, value: { kind: 'data_ptr', id } }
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
    if (granted.level > 0) return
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
    if (granted.level === 0) this.error(at, tooLarge(shown()))
    return RECOVERY
  }

  // === The size of a function ===

  // The variables of the function or test being checked, by where each is
  // defined: its named parameters, and what a let, a for, an
  // if let binds (checkSize).
  private variables: Map<number, { name: string; type: ResolvedType; parameter: boolean }> | null = null

  private noteVariable(at: number, name: string, type: ResolvedType, parameter = false): void {
    this.variables?.set(at, { name, type, parameter })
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
  // expression is written at each exit). A value computes as much code as it
  // has registers, so this bounds the body as well; and a value an if, an if
  // let, an if or a ?? gives is a wasm block's results, at most 1000
  // (MAX_RESULT_REGISTERS). One error where the count goes over, at the value
  // or the variable that takes it over, and one for each block that gives
  // too much, where the count is then not said; nothing is said of a function
  // that has errors already, in its signature or its body (`span`), which is
  // not compiled. The errors of an instance are where they are in the
  // generic, which is where its copy is, less its own offset.
  private checkSize(owner: string, span: AST.Span, body: readonly AST.Statement[] | AST.Expr): void {
    if (granted.level > 0) return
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
    let parameters = 0
    for (const [at, { name, type, parameter }] of this.variables ?? []) {
      const n = registers(type)
      uses.push({ at, n, shown: () => (n > 1 ? `${name}: ${typeToString(type)} is ${n}` : null), holdsEnum: enumIn(type) !== null })
      if (parameter) parameters += n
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
    // address of, where an assignment stores), and `held` when it is computed
    // into the registers of a variable a let makes, which are counted there
    const value = (written: AST.Expr, n: number, part: boolean, held = false): void => {
      // (x) and x: T are x
      let expr = ungrouped(written)
      while (expr.kind === 'AnnotationExpr') expr = ungrouped(expr.expr)
      if (expr.span.start >= span.start && expr.span.start < span.end) site = expr.span.start
      const type = this.exprTypes.get(expr)
      const own = () => {
        if (!held && !(part && isPlace(expr))) count(expr, Math.max(1, registers(type)), n)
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
            value(call, n, false, held)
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
            if (v) value(v, n, false, held)
          }
          return
        case 'ArrayExpr':
        case 'RepeatExpr': {
          const u = type && unwrap(type)
          if (u?.kind === 'pointer' || u?.kind === 'slice') {
            own()
            inMemory(expr, n)
          } else if (expr.kind === 'ArrayExpr') {
            for (const e of expr.elements) value(e, n, false, held)
          } else {
            value(expr.value, times(n, repeats(expr)), false, held)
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
            if (stmt.value) value(stmt.value, n, false, true)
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
          case 'DoStmt':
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
    if (hasErrors() || parameters > MAX_PARAM_REGISTERS) return
    uses.sort((a, b) => a.at - b.at)
    let total = 0
    for (const use of uses) {
      total = Math.min(total + use.n, Number.MAX_SAFE_INTEGER)
      if (total <= MAX_FUNCTION_REGISTERS) continue
      const shown = use.shown()
      const here = shown ? ` (here ${shown})` : ''
      const fix = use.holdsEnum ? ENUM_HELD_WHOLE
        : 'keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)'
      this.error(use.at, `${owner} needs more than ${MAX_FUNCTION_REGISTERS} registers, the most a wasm function has${here} — ${fix}`, undefined, true)
      return
    }
  }

  // === Expression Type Inference ===

  // Infer the type of an expression (bottom-up)
  inferExpr(expr: AST.Expr, layout?: Layout): ResolvedType {
    // `if let` and `??` check the index they are given, or the place it
    // is part of: not an index inside a call, an operator or a literal
    const resolvable = this.insideIfLetCondition
    // ((x) is a tuple of one element)
    const parenthesized = expr.kind === 'TupleExpr' && expr.elements.length === 1 && !expr.elements[0].name
    if (resolvable && !CHECKED_THROUGH.has(expr.kind) && !parenthesized) this.insideIfLetCondition = false
    let type: ResolvedType
    const { level } = granted
    if (level > 0) granted.level = OWN_TYPED.has(expr.kind) ? this.reach(expr) : this.reach(expr) === 2 ? 2 : 1
    try {
      type = this.inferExprInner(expr, layout)
    } finally {
      granted.level = level
      this.insideIfLetCondition = resolvable
    }
    // A place reached through its address is that address wherever it is
    // looked at again (the write it is the target of, if let, ??).
    if (this.addressed.has(expr)) type = this.placeAddress(expr, type) ?? type
    // Record type for ALL expressions - codegen needs this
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

  // Check a destination. Addressed literals need a memory layout. Numbers
  // are inferred bottom up and meet the destination in coerce.
  checkExpr(expr: AST.Expr, expected: ResolvedType, errorContext?: string, written?: PartWrite): ResolvedType {
    const shape = unwrap(expected)
    if (expr.kind === 'CoalesceExpr') this.coalesceTargets.set(expr, expected)
    const inferred = this.inferExpr(expr, shape)
    // Before a literal takes the variable's plain type, check whether it
    // would also fit the annotation we might suggest.
    if (written) written.type = inferred
    return this.receive(expr, expected, errorContext)
  }

  // Apply the destination to the recorded value. This may be after leaving
  // the scope in which it was checked.
  private receive(expr: AST.Expr, expected: ResolvedType, errorContext?: string): ResolvedType {
    // (x) is x, and meets the type as x does: it has one element whatever
    // the type of x is, so nothing below may take it for a tuple of x's fields.
    const grouped = groupedExpr(expr)
    if (grouped && !isNumeric(expected)) {
      this.coercions.delete(expr)
      const type = this.receive(grouped, expected, errorContext)
      this.exprTypes.set(expr, this.coercions.get(grouped) ?? this.exprTypes.get(grouped) ?? type)
      return type
    }

    // A name for a pointer, a slice or an array is the type it names: what
    // the value has to be is read off that. (It is still recorded, and said,
    // by the name.)
    const shape = unwrap(expected)
    // And what a pointer points to, under its name as well: *A for A = [3]u16
    const pointee = shape.kind === 'pointer' ? unwrap(shape.pointee) : null

    // Only a fresh cell needs its contents laid out. An existing address
    // keeps the representation of the memory it points into.
    const refOperand = expr.kind === 'UnaryExpr' && expr.op === '&' ? addressedLiteral(expr.operand) : null
    // An array or a string given for a slice is laid out as it
    // is for a pointer to its elements: `&[1, 2]` for a []u32.
    const sliced = shape.kind === 'slice' && refOperand !== null && (refOperand.kind === 'ArrayExpr' || refOperand.kind === 'RepeatExpr' ||
      (refOperand.kind === 'LiteralExpr' && refOperand.value.kind === 'string'))
    if (expr.kind === 'UnaryExpr' && refOperand && (shape.kind === 'pointer' || sliced)
      && (this.fresh.has(expr) || stringBytes(refOperand))) {
      const own = this.exprTypes.get(expr)
      if (this.agreeing && this.fresh.has(expr) && own && !shape.mutable && laysOutAs(own, shape)) {
        this.fresh.set(expr, expected)
        this.exprTypes.set(expr, expected)
        return expected
      }
      this.fresh.delete(expr)
      const operand = refOperand
      // `&` lays out a constant cell: for a *mut T the literal is written
      // `mut` (reference 1.5).
      const written = writtenMut(operand)
      const prefix = errorContext ? `${errorContext}: ` : ''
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
          result = this.receive(expr.operand, expected, errorContext)
        } finally {
          this.layingOut--
        }
        // (The `&` is its operand, converted as that is: the slice of an
        // `&"ab":*[2]u8` given for one)
        this.exprTypes.set(expr, this.coercions.get(expr.operand) ?? result)
        return result
      }
      // (A slice is laid out above: what is left is a pointer.)
      const cell = (shape as PointerRT).pointee
      this.refuseOtherLayout(expr.operand, cell, expected, prefix)
      this.layOut(() => this.receive(expr.operand, cell, errorContext))
      // Give the literal its own cell in the data section, as inferExpr does.
      this.markLaid(operand)
      this.requireLaidOutParts(oneElement(operand), cell, expected, prefix)
      // (A number's written type says how it is laid out. The elements of a
      // string or an array are known without one, and that literal may be
      // laid out already, as the type written: it is this cell instead.)
      const elements = string || operand.kind === 'ArrayExpr' || operand.kind === 'RepeatExpr'
      this.addCell(operand.span.start, elements ? operand : ungrouped(expr.operand), cell)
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
    // (`mut none` for a ?*T is the none it takes, not a cell of one: the value
    // of the cell that `data a: *mut ?*T` declares.)
    const taken = isOptional(shape) && cellLiteral.kind === 'LiteralExpr' && cellLiteral.value.kind === 'none'
    if (cellKind && !taken && shape.kind === 'pointer' && writtenMut(cellLiteral) && !this.filling.has(cellLiteral)) {
      const cell = (shape as PointerRT).pointee
      this.refuseOtherLayout(expr, cell, expected, errorContext ? `${errorContext}: ` : '')
      const said = this.errorsReported
      this.filling.add(cellLiteral)
      try {
        this.layOut(() => this.receive(expr, cell, errorContext))
      } finally {
        this.filling.delete(cellLiteral)
      }
      this.markLaid(cellLiteral)
      if (this.errorsReported === said) this.addCell(cellLiteral.span.start, cellLiteral, cell)
      const result = pointer(cell, true)
      // A look takes it back with the literal it registered (see untraced).
      if (!this.cells.has(expr)) this.cellLog.push(expr)
      this.cells.set(expr, result)
      return result
    }

    if (expr.kind === 'LiteralExpr' && expr.value.kind === 'none') return this.meetNone(expr, expected, errorContext ? `${errorContext}: ` : '')
    const inferred = this.exprTypes.get(expr) ?? RECOVERY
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
        if (isLiteralType(type)) this.coerce(len, lenType, primitive('u32'), 'slice length: ')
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
      const litSize = shape.kind === 'slice' ? this.sliceLength(expr, shape.element) : null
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
      if (targetMut) this.markWritable(expr)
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
        this.coerce(expr, inferred, resolved, prefix)
        return resolved
      }
    }

    // For other types, check assignability; a constant takes the expected
    // type and a narrower value is marked to be widened. The value of an
    // expression body with several results fills them in order: its
    // own field names give way to theirs (see checkFuncBody).
    const filled = expected === this.resultsInOrder && !givesNamedLiteral(expr) ? this.resultsFilledBy(inferred, expected) : expected
    this.coerce(expr, inferred, filled, prefix)

    return this.exprTypes.get(expr) ?? inferred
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
      const at = expr.span.start
      const refused = () => this.errors.some((x) => x.offset === at && x.message.includes('a string literal '))
      // Nor is a string what a pointer to one value points to
      if (t.kind === 'pointer' && !pointeeArray(t)) {
        if (!unresolved(t) && !refused()) this.error(at, `${prefix}cannot assign ${typeToString(this.exprTypes.get(value) ?? RECOVERY)} to ${typeToString(type)}`)
        return
      }
      const element = t.kind === 'slice' ? t.element : counted
      // (a struct of one byte is no byte: the packer spreads strings only
      // among numbers)
      const e1 = element && unwrap(element)
      if (!e1 || (e1.kind === 'primitive' && byteSize(e1) === 1)) return
      // (one error for a string: what refuseStringBools said of it stands)
      if (refused()) return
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
      if (t.kind === 'tuple') this.receive(expr, type)
      else if (!annotated && expr.kind === 'TupleExpr' && expr.elements.length === 1 && expr.elements[0].value) {
        this.checkStringElements(expr.elements[0].value, type, counted, prefix, among)
      } else if (among) this.receive(value, type)
      return
    }
    if (expr.kind !== 'ArrayExpr' && expr.kind !== 'RepeatExpr') {
      if (among) this.meet(value, this.exprTypes.get(value) ?? RECOVERY, type)
      return
    }
    // An array is one element, where an element is an array, a slice or a
    // pointer to several: no number, struct or variant, nor what a pointer to
    // one of them points to. [[1, 2], [3]] is no three u8s.
    const pointee = pointeeArray(t)
    if (!pointee && t.kind !== 'slice' && t.kind !== 'array') {
      if (!unresolved(t)) this.error(value.span.start, `${prefix}cannot assign ${typeToString(this.exprTypes.get(value) ?? RECOVERY)} to ${typeToString(type)}`)
      return
    }
    const inner = t.kind === 'slice' ? t.element : this.peelArraySize(pointee ?? (t as ArrayRT))
    // A row in place counts its own elements.
    const innerCounted = countedElement(inner) ?? (t.kind === 'array' ? counted : null)
    // (An array laid out apart has elements of the type written on it.)
    if (value !== expr && hasAnnotation(value) && (t.kind === 'slice' || t.kind === 'pointer')) {
      const own = unwrap(this.exprTypes.get(value) ?? RECOVERY)
      const written = own.kind === 'slice' ? own.element : own.kind === 'array' ? this.peelArraySize(own) : pointeeArray(own) ? this.peelArraySize(pointeeArray(own)!) : null
      if (written && !unresolved(written) && typeToString(unwrap(plainParts(written, true))) !== typeToString(unwrap(plainParts(inner, true)))) {
        this.error(value.span.start, `${prefix}cannot assign ${typeToString(own)} to ${typeToString(type)}`)
        return
      }
    }
    for (const elem of expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]) {
      this.checkStringElements(elem, inner, innerCounted, prefix, true)
    }
  }

  // An array literal laid out for a fixed number of elements has that many:
  // *[3]i32 takes three, and so does each row of a *[2][3]i32, a [][3]i32 or
  // a *[2x3]i32. Fewer would leave the last ones to whatever data follows;
  // more would be bytes nothing reaches. A string is bytes, so it is that
  // many elements only where an element is one byte.
  private checkLiteralCount(expr: AST.Expr, type: ResolvedType, prefix: string): void {
    if (granted.level > 0) return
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
    if (array && string !== null && width && string % width !== 0) {
      this.error(e.span.start, `${prefix}cannot assign a string of ${string} byte${string === 1 ? '' : 's'} to ${typeToString(type)}: it is no whole number of ${typeToString(array.element)} elements`)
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
      const n = laidOutElements(e, row as ResolvedType, (repeat) => this.repeatTimes(repeat))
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
    // (A type written on a string or an array changes nothing of what it is:
    // "ab":*[2]u8 is no row of a [][2]u32.)
    for (const element of e.kind === 'ArrayExpr' ? e.elements : [e.value]) this.checkLiteralCount(bareLiteral(element), r, prefix)
  }

  // The length of a slice of a literal: the elements laid out
  private sliceLength(expr: AST.Expr, element: ResolvedType): number | 'inferred' {
    if (bareLiteral(expr).kind === 'LiteralExpr') return this.getLiteralSize(expr)
    return laidOutElements(expr, element, (repeat) => this.repeatTimes(repeat)) ?? 'inferred'
  }

  private repeatTimes(repeat: AST.RepeatExpr): number | null {
    const count = this.getLiteralSize(repeat)
    return count === 'inferred' ? null : count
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

  // A literal about to meet a declared type needn't settle its elements
  // yet. This holds through every row and field, stopping at an operation.
  inferExprInner(expr: AST.Expr, layout?: Layout): ResolvedType {
    // `mut [1, 2, 3]` with nothing to type it is a writable cell of its own,
    // a *mut [3]i32, as it is where that pointer is wanted (reference 1.5).
    if (!layout && this.layingOut === 0 && (expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') && writtenMut(expr)) {
      const said = this.errorsReported
      const held = this.placeType(this.layOut(() => this.inferExprOf(expr)), expr)
      const cell = this.errorsReported === said ? this.defaultType(held) : null
      if (cell && unwrap(cell).kind === 'array') {
        this.exprTypes.set(expr, held)
        return this.receive(expr, pointer(cell, true))
      }
      return held
    }
    // What a `mut` literal holds is writable with it (see requireMutLiteral).
    if (expr.kind !== 'LiteralExpr' && writtenMut(expr)) {
      this.mutLiterals++
      try {
        return this.inferExprOf(expr, layout)
      } finally {
        this.mutLiterals--
      }
    }
    return this.inferExprOf(expr, layout)
  }

  private inferExprOf(expr: AST.Expr, layout?: Layout): ResolvedType {
    // A speculative look for a method or type argument may have left marks.
    this.coercions.delete(expr)
    this.exprTypes.delete(expr)
    this.constants.delete(expr)
    // The value of a refused def, where its name is written, has its error at the def.
    if (this.refusedDefUse(expr)) return RECOVERY
    // Whether a part alone of the value is read, which then has its own range
    const partly = this.partRead === expr
    this.partRead = expr.kind === 'MemberExpr' || expr.kind === 'IndexExpr' ? ungrouped(expr.object) : expr.kind === 'GroupExpr' || expr.kind === 'TupleExpr' ? this.partRead : null
    switch (expr.kind) {
      case 'LiteralExpr':
        if (expr.value.kind === 'none' && layout && layout.kind !== 'projection' && isOptional(layout)) return this.meetNone(expr, layout, '')
        return this.inferLiteral(expr)

      case 'IdentExpr':
        return this.inferDef(expr, this.inferIdent(expr, partly ? null : expr))

      case 'CallExpr':
        return this.inferCall(expr, layout)

      case 'BinaryExpr':
        {
          for (const side of [expr.left, expr.right]) {
            const named = ungrouped(side)
            if (named.kind === 'IdentExpr') this.worded.add(named)
          }
          return this.inferBinary(expr, layout)
        }

      case 'UnaryExpr':
        return this.inferUnary(expr, layout)

      case 'MemberExpr': {
        const type = this.inferMember(expr, layout)
        const values = this.tupleValues.get(ungrouped(expr.object))
        const m = expr.member
        if (values) {
          const object = ungrouped(expr.object)
          const i = m.kind === 'index' ? m.value : m.kind === 'field' && object.kind === 'TupleExpr' ? object.elements.findIndex(e => e.name === m.name) : -1
          const selected = values[i]
          if (Array.isArray(selected)) this.tupleValues.set(expr, selected)
          else if (selected) this.constants.set(expr, selected)
        }
        const object = this.exprTypes.get(expr.object)
        if (object?.kind === 'tuple') {
          // The selected field may still meet a destination. All its
          // siblings are discarded here, even in a compile-time projection.
          const fields = object.fields.map((f, i) =>
            (m.kind === 'index' ? i === m.value : m.kind === 'field' && f.name === m.name)
              ? f : { ...f, type: this.defaultType(f.type) })
          if (fields.some((f, i) => f.type !== object.fields[i].type)) this.meet(expr.object, object, tuple(fields))
        }
        return partly ? type : this.readPart(expr, type)
      }

      case 'IndexExpr': {
        const type = this.inferIndex(expr, layout)
        return partly ? type : this.readPart(expr, type)
      }

      case 'SliceExpr':
        return this.inferSlice(expr)

      case 'CoalesceExpr':
        return this.inferCoalesce(expr)

      case 'TupleExpr':
        return this.inferTuple(expr, layout)

      case 'TypeExpr': {
        const shown = expr.type.kind === 'TypeRef' ? expr.type.name : typeToString(this.resolveType(expr.type))
        this.error(expr.span.start, `'${shown}' is a type; a type can only be passed for a comptime parameter`)
        return RECOVERY
      }

      case 'ArrayExpr':
        return this.inferArray(expr, layout)

      case 'RepeatExpr':
        return this.inferRepeat(expr, layout)

      case 'GroupExpr':
        return this.inferExpr(expr.expr, layout)

      case 'SizeofExpr':
        return this.inferSizeof(expr)

      case 'IfExpr':
        return this.checkIfChain(expr, layout) ?? VOID

      case 'CastExpr': {
        // Explicit cast - always returns the target type (may generate conversion code)
        const named = ungrouped(expr.expr)
        if (named.kind === 'IdentExpr') this.worded.add(named)
        // none as ?*T: the cast gives the none its type
        if (isNoneLiteral(expr.expr)) {
          const to = this.resolveType(expr.type)
          if (expr.op !== 'as') {
            this.error(expr.span.start, `none has no numeric value for '${expr.op}'`)
            return RECOVERY
          }
          return this.meetNone(named, to, '') === RECOVERY ? RECOVERY : to
        }
        const inferred = this.inferExpr(expr.expr)
        const to = this.resolveType(expr.type)
        const reported = this.errorsReported
        const from = this.defaultOperand(expr.expr, inferred, { cast: expr, to })
        // A constant that is no i32 has its error, which says what to write:
        // the cast's, still an error of its own, then writes none
        const refused = isLiteralType(inferred) && this.errorsReported > reported
        const problem = this.grantedTo(expr.expr, () => (refused ? castProblem(from, to, expr.op, '') : this.castProblemOf(expr, from, to)))
        if (problem) {
          this.error(expr.span.start, `${problem}${this.underAddress.has(expr) ? this.castPrecedence(expr) : ''}`)
          this.refusePart(expr)
          return to
        }
        if (expr.op === 'to' && inferred.kind === 'comptime_float') {
          const target = unwrap(to)
          for (const integer of target.kind === 'param' ? classNumbers(target.class) ?? [] : [to]) {
            if (!isInteger(integer)) continue
            const bad = inferred.values.find(n => !Number.isFinite(n) || !typeAssignable(integer, comptimeInt(BigInt(Math.trunc(n)))))
            if (bad !== undefined) {
              this.error(expr.span.start, `${bad} is out of the range of ${typeToString(integer)}`)
              break
            }
          }
        }
        // Folding a literal cast only saves the conversion instruction.
        if (isLiteralType(inferred) && isNumeric(to)) {
          const value = this.evalComptimeExpr(expr.expr)
          const converted = value && castConstant(value, to, expr.op)
          if (converted) this.constants.set(expr, converted)
        } else if (expr.op === 'to' && isFloat(from) && isInteger(to)) {
          const value = this.evalComptimeExpr(expr.expr)
          if (value?.kind === 'float' && (this.decided(expr.expr) || !castConstant(value, to, expr.op))) this.traps.add(expr)
        }
        return to
      }

      case 'AnnotationExpr': {
        const annotationType = this.resolveType(expr.type)
        const reported = this.errorsReported
        this.checkExpr(expr.expr, annotationType)
        if (this.errorsReported > reported) this.refusePart(expr)
        return annotationType
      }
    }
  }

  inferLiteral(expr: AST.LiteralExpr): ResolvedType {
    switch (expr.value.kind) {
      case 'int':
        return this.literalSet([expr.value.value], expr.span.start)

      case 'float':
        return comptimeFloat(expr.value.value, expr.value.f32)

      case 'string': {
        // String literals have known length at compile time
        // Default to *[N]u8 - pointer to N-byte array; `mut "ab"` is a
        // writable copy of its own, a *mut [N]u8.
        const len = expr.value.bytes.length
        if (!this.laid.has(expr)) this.unplaced.push(expr)
        return pointer(array(primitive('u8'), [len]), this.isMut(expr))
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

  // An arithmetic refused for an integer operand meeting a float, and the
  // float: the other operands of the sum it is part of meet that float too.
  private refusedAtFloat = new WeakMap<AST.Expr, ResolvedType>()

  // (`whole`: the expression itself, where all of its value is read)
  inferIdent(expr: AST.IdentExpr, whole: AST.Expr | null = expr): ResolvedType {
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
        // A variable assigned is given a value of its own type, not of a
        // range a comparison narrowed it to
        return this.assignedRoots.has(expr) || whole !== expr ? sym.type : this.narrowedParts(sym.type, expr.name, sym, expr.span.start)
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

  // A primitive or its alias was called as a constructor. Check its
  // arguments and name the conversion for the single argument, if given.
  private constructorConversion(expr: AST.CallExpr, target: ResolvedType): 'as' | 'to' {
    let from: ResolvedType | undefined
    for (const arg of expr.args) {
      if (arg.value && !this.typeApplied(arg.value)) from = this.defaultType(this.inferExpr(arg.value))
    }
    if (expr.args.length !== 1 || !from || !castProblem(from, target, 'as', 'x')) return 'as'
    return castProblem(from, target, 'to', 'x') ? 'as' : 'to'
  }

  // A call is looked at before it is checked, by the call it is an argument
  // or the receiver of, and that one by the next: without a memory each level
  // of a chain would walk all the levels below it again. So a look at a call
  // that is known to check gives its type. A look at one whose errors are
  // listed fails as it did, and so does an attempt at one that failed in an
  // attempt, which keeps nothing of a failure but that it was one. Only a
  // look is cut short: what the check records, it records.
  inferCall(expr: AST.CallExpr, layout?: Layout): ResolvedType {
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
    const type = this.inferCallInner(expr, layout)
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

  private inferCallInner(expr: AST.CallExpr, layout?: Layout): ResolvedType {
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
      const builtinResult = declared ? null : this.inferBuiltin(expr, expr.callee.name, layout)
      if (builtinResult !== null) return builtinResult

      // A primitive type has no constructor.
      if (PRIMITIVE_NAMES.has(expr.callee.name)) {
        const name = expr.callee.name
        const op = this.constructorConversion(expr, primitive(name as PrimitiveName))
        this.error(expr.span.start, `${name} is a primitive type, which has no constructor: to convert a value write x ${op} ${name}`)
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
      // (in a generic, of a function declared twice, it may be the second's)
      const other = this.currentInstance && expr.callee.kind === 'IdentExpr' && this.repeats(expr.callee.name) ? expr.callee.name : null
      if (argCount !== calleeType.params.length && other !== null) this.errorsReported++
      else if (argCount !== calleeType.params.length) {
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
          const [value, at] = [arg.value, argIndex]
          this.grantedUpTo(this.reach(expr.callee) > 0 || this.reach(value) > 0 ? 2 : 0, () => this.checkExpr(value, paramType, this.place(expr, at)))
          argIndex++
        }
      }
      const refusedBy = required ?? other
      if (refusedBy !== null && this.errorsReported > reported && this.literalMistakes === mistakes && this.notAccepted(expr, refusedBy, listed)) return RECOVERY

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
      // Its type is the one named, as a variable declared with it has: a
      // range a field declares is the field's for good (see plainParts).
      return calleeType.kind === 'named' ? calleeType : typeNamed((expr.callee as AST.IdentExpr).name, calleeType)
    }
    // A name for a number (type Count = u32) has no constructor: the cast
    // converts to it.
    if (namesType && struct.kind === 'primitive' && calleeType !== RECOVERY) {
      const name = (expr.callee as AST.IdentExpr).name
      const op = this.constructorConversion(expr, struct)
      this.error(expr.span.start, `${name} is ${typeToString(struct)}, which has no constructor: to convert a number write x ${op} ${name}`)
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
      const meant = new Set(args.map((arg, i) => (arg.name ? fieldNamed(struct.fields, arg.name) : struct.fields[i])))
      const missing = struct.fields.filter((f) => !meant.has(f)).map((f) => f.name)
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
      const field = arg.name ? fieldNamed(struct.fields, arg.name) : struct.fields[i]
      if (field) {
        if (arg.name) this.usedField(field, arg.span.start)
        given.set(field, [...(given.get(field) ?? []), arg])
        if (literal) this.meet(value, this.exprTypes.get(value) ?? RECOVERY, field.type)
        else this.checkExpr(value, field.type, `field ${field.name ?? i}`)
      } else {
        // A tuple whose fields have no names takes its values by position.
        // The fields it has are named, or a tuple whose fields have no names
        // takes its values by position.
        const names = struct.fields.map((f) => f.name)
        const hint = names.every((name) => name === null) ? ', whose fields have no names: give the values by position'
          : names.length === 1 ? `, whose only field is ${names[0]}`
          : names.every((name) => name !== null) ? `, whose fields are ${spoken(names as string[])}` : ''
        if (arg.name) this.error(arg.span.start, `${prefix}field '${arg.name}' not found in ${shown}${hint}`)
        if (!literal) this.inferExpr(value)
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
    const places = new Map(tuple.elements.map((arg, i) => [arg, i]))
    const order = given.every((args) => args.length === 1) ? given.map(([arg]) => places.get(arg) ?? -1) : null
    // Keep the order for the final layout after agreement.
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
    if (expr.kind !== 'CallExpr') return this.attempt(look)
    const settled = this.settled.get(expr)
    if (settled) return settled
    if (this.failed.has(expr) || (this.attempting && this.refused.has(expr))) return null
    return this.untraced(look)
  }

  // In an instance, arguments that the one function of a name does not take
  // are something the body requires of the type arguments and they do not
  // bring: one error, in place of the one each argument was given (those
  // listed from `listed` on). Only where each argument is something by
  // itself: an error of its own stays as it is. Where
  // the name is declared twice, the arguments may be the second function's,
  // whose error is that it is declared: nothing more is said (#574).
  private notAccepted(expr: AST.CallExpr, name: string, listed: number): boolean {
    const args = expr.args.flatMap((a) => (a.value ? [a.value] : []))
    const types = args.flatMap((arg) => this.alone(arg) ?? [])
    if (types.length !== args.length) return false
    this.errors.length = listed
    const shown = args.map((arg, i) => this.shownArg(arg, () => types[i])).join(', ')
    if (!this.repeats(name)) this.requirement(expr.span.start, `no function '${name}' accepts (${shown})`)
    return true
  }

  // Whether a name is that of a function the module declares twice
  private repeats(name: string): boolean {
    return this.repeatedNames.has(name) && this.lookup(name) === this.moduleScope.symbols.get(name)
  }

  // Whether an argument can be passed for a parameter of this type: it is
  // checked as the argument of a call is, and nothing of the check stays.
  private fits(arg: AST.Expr, type: ResolvedType): boolean {
    return this.attempt(() => {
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
      // its name. A variable with a builtin's name hides nothing (10):
      // max.max(4) is max(max, 4), the builtin.
      const value = sym?.kind === 'local' || sym?.kind === 'param' || sym?.kind === 'global' || sym?.kind === 'def'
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
    // A method and the call it stands for share one folded value.
    const value = this.constants.get(call)
    if (value) this.constants.set(expr, value)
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
      owner.attempt(() => {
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
  inferBuiltin(expr: AST.CallExpr, name: string, layout?: Layout): ResolvedType | null {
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
        return this.builtinOperandType(expr, name, args, 'float', null, layout)
      }

      // Numeric binary: min, max (works for all numeric types)
      case 'min':
      case 'max': {
        if (args.length !== 2) {
          this.error(expr.span.start, `${name} expects 2 arguments, got ${args.length}`)
          return RECOVERY
        }
        return this.builtinOperandType(expr, name, args, 'numeric', null, layout)
      }

      // Numeric unary: abs (works for floats and integers; an unsigned value is its own abs)
      case 'abs': {
        if (args.length !== 1) {
          this.error(expr.span.start, `abs expects 1 argument, got ${args.length}`)
          return RECOVERY
        }
        return this.builtinOperandType(expr, name, args, 'numeric', null, layout)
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
        if (operandType === RECOVERY) return primitive('u8')
        // Wasm counts the bits of the register, in 32 or 64: a u8 or i16 is
        // counted after the extension arithmetic gives it, in 32 (10.2). A
        // type parameter of class int is one of the integers up to 64 bits.
        const bits = unwrap(operandType).kind === 'param' ? 32 : intBitWidth(operandType)
        if (bits === null || bits > 64) {
          this.error(args[0].value.span.start, `${name} requires an integer of at most 64 bits, got ${typeToString(operandType)}`)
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
        const source = this.reachInPlace(args[1].value, this.receiver(args[1].value))
        if (as === RECOVERY || source === RECOVERY) return RECOVERY
        const shown = typeToString(as)
        // In a length above the type's declaration, its size is not known
        if (unwrap(as).kind === 'forward_ref') {
          this.error(args[0].value.span.start, `the size of ${shown} is not known here: declare it above the type that measures it`)
          return RECOVERY
        }
        if (!viewable(as) || !sizeOfElement(this.bytesOf(as))) {
          this.error(args[0].value.span.start, `cannot view memory as ${shown}: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern`)
          return RECOVERY
        }
        const viewed = viewOf(source, as, this.bytesOf)
        if (!viewed) {
          const u = unwrap(source)
          const sizeless = sizelessParam(source)
          const fix = sizeless ? `: ${sizeless}` : framedArray(source) ? ': a terminated array has no length to view; make it a slice first, cstr(z)' : isOptional(source) ? ": it may be none — resolve it with 'if let' or '??' first" : u.kind === 'pointer' || u.kind === 'slice' ? '' : ': view reads memory through a pointer or a slice'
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
    layout?: Layout,
  ): ResolvedType {
    // A type parameter is accepted where its classes are what is wanted (8.3)
    const cls = kind === 'float' ? 'float' : kind === 'integer' ? 'int' : 'int or float'
    const plainAccepts = kind === 'float' ? isFloat : kind === 'integer' ? isInteger : isNumeric
    const wanted = kind === 'float' ? 'a float type' : kind === 'integer' ? 'an integer type' : 'a numeric type'
    const hint = floatDestination(layout)
    const types = args.map((arg) => this.inferExpr(arg.value, hint))
    // A refused operand has its error: what the builtin makes of it says nothing more.
    if (types.some(t => t === RECOVERY)) return RECOVERY
    if (kind === 'numeric' && types.every(isLiteralType)) return this.lift(expr, name, types)
    for (const [i, type] of types.entries()) {
      const param = unwrap(type)
      const valid = isLiteralType(type) ? kind !== 'integer' || param.kind === 'comptime_int'
        : param.kind === 'param' ? meetsRequirement(param, cls) : plainAccepts(type)
      if (!valid) {
        this.error(args[i].value.span.start, param.kind === 'param' ? classNeeded(name, param, cls) : `${name} requires ${wanted}, got ${typeToString(type)}${kind === 'float' && isInteger(type) ? ': write a cast' : ''}`)
        return RECOVERY
      }
    }
    const common = fixed ?? (types.every(isLiteralType) ? primitive(kind === 'float' ? 'f64' : 'i32') : this.agree(types, false, args.map(a => a.value), hint))
    if (common === RECOVERY) return RECOVERY
    if (!common) {
      this.error(expr.span.start, `${name}: mismatched operands: ${mismatch(types)}`)
      return RECOVERY
    }
    const before = this.errorsReported
    for (const [i, type] of types.entries()) {
      this.coerce(args[i].value, type, common, `${name}: `)
      if (this.errorsReported > before) return RECOVERY
    }
    if (kind === 'numeric' || name === 'copysign') {
      const value = this.comptimeValue(expr, name)
      if (value) this.constants.set(expr, constantIn(value, common))
    }
    this.types.set(typeKey(expr.span.start, 'BuiltinCall'), common)
    // min is at most each operand: of an unsigned type, it has the smallest
    // range among them, a constant K's being #(K + 1)
    const plain = unwrap(common)
    if (name === 'min' && plain.kind === 'primitive' && isUnsignedName(plain.name)) {
      // An operand's bound: its range, or a constant's own #(K + 1), the
      // tighter where it has both (`2:u32#8` is at most 2)
      const bounds = args.flatMap((arg, i) => {
        const own = unwrap(types[i])
        const value = this.rangeValue(arg.value)
        return [
          own.kind === 'primitive' && own.max !== undefined ? BigInt(own.max) : null,
          value?.kind === 'int' && value.value >= 0n ? value.value + 1n : null,
        ].filter((b): b is bigint => b !== null)
      })
      const least = bounds.length === 0 ? null : bounds.reduce((m, b) => (b < m ? b : m))
      const width = unsignedLimit(plain)
      if (least !== null && (width === null || least <= width)) return primitive(plain.name, this.rangeBound(least, width))
    }

    return common
  }

  private mixedLiterals(types: LiteralType[], sites: (AST.Expr | null | undefined)[]): boolean {
    const i = types.findIndex(t => t.kind === 'comptime_int' && t.values.length)
    if (i < 0 || !types.some(t => t.kind === 'comptime_float')) return false
    const site = sites[i]
    this.error(site?.span.start ?? 0, `integer and float literals do not mix: ${site ? asFloats(site, types[i]) : `write ${types[i].values[0]}.0`}`)
    return true
  }

  private literalSet(values: Iterable<LiteralValue>, at = 0, members?: LiteralType[]): ResolvedType {
    const type = literalType(values, members)
    if (typeof type !== 'string') return type
    this.error(at, type)
    return RECOVERY
  }

  // The same evaluator as for def, once for each possible combination.
  private lift(expr: AST.Expr, op: string, [left, right]: LiteralType[]): ResolvedType {
    const args = expr.kind === 'BinaryExpr' ? [expr.left, expr.right] : expr.kind === 'CallExpr' ? expr.args.map(argValue) : []
    if (right && this.mixedLiterals([left, right], args)) return RECOVERY
    if (op === '<<' && left.values.some(Boolean) && right.values.some(n => n >= INTEGER_LITERAL_RANGE.bits)) {
      this.error(expr.span.start, INTEGER_LITERAL_RANGE.message)
      return RECOVERY
    }
    function* results() {
      for (const a of left.values) {
        for (const b of right?.values ?? [undefined]) {
          const result = evaluate(op, numberValue(a), b === undefined ? undefined : numberValue(b))
          if (result) yield result.value
        }
      }
    }
    const type = this.literalSet(results(), expr.span.start)
    if (!isLiteralType(type)) return RECOVERY
    if (!type.values.length) return left
    if (type.values.length === 1) {
      const value = this.comptimeValue(expr, op)
      if (value) this.constants.set(expr, value)
    }
    return type
  }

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
    if (!holdsParam(held.element) && (elementSize(held.element) ?? 0) === 0) return `${said}: a many-pointer to ${typeToString(held.element)}, which has no size, can't be moved`
    return null
  }

  // Test the values the division actually uses, including rounding to f32.
  private checkDivisor(op: string, site: AST.BinaryExpr | AST.AssignmentStmt, source: ResolvedType, target: ResolvedType): boolean {
    if (op !== '/' && op !== '%' && op !== '/=' && op !== '%=') return true
    if (this.runTimeArgument) return true
    const expr = site.kind === 'AssignmentStmt' ? site.value : site.right
    if (!isLiteralType(source)) {
      if (isInteger(target)) {
        const value = this.evalComptimeExpr(expr)
        if (value?.kind === 'int' && (value.value === 0n || this.decided(expr))) this.traps.add(site)
      }
      return true
    }
    const to = unwrap(target)
    const targets = to.kind === 'param' ? classNumbers(to.class) ?? [] : [to]
    const zero = source.kind === 'comptime_int' ? source.values.includes(0n)
      : source.values.includes(0) || source.f32.includes(0) &&
        targets.some(t => t.kind === 'primitive' && t.name === 'f32')
    if (!zero) return true
    this.error(expr.span.start, source.values.length === 1 && source.values[0] === 0n
      ? `integer '${op}' by zero: it always traps` : `divisor of '${op}' may be zero`)
    return false
  }

  private defaultOperand(expr: AST.Expr, type = this.inferExpr(expr), takes?: TypesTaken): ResolvedType {
    const own = this.defaultType(type)
    if (own !== type) this.defaulting(expr, takes, type, () => this.meet(expr, type, own))
    return own
  }

  // What may be written for a constant that is getting its default type, and
  // the constants that have to take the same one: an array's elements
  private taken: { expr: AST.Expr; types: TypesTaken; agreeing: ResolvedType[] } | null = null

  // The arguments that gave a type parameter its default, each with the
  // constants of them all
  private defaultedArgs = new WeakMap<AST.Expr, ResolvedType>()

  private defaulting(expr: AST.Expr, types: TypesTaken | undefined, type: ResolvedType, meet: () => void): void {
    const outer = this.taken
    const agreeing: ResolvedType[] = []
    const collect = (t: ResolvedType, element: boolean): void => {
      if (t.kind === 'comptime_int' && element) agreeing.push(t)
      else if (t.kind === 'pointer') collect(t.pointee, element)
      else if (t.kind === 'array' || t.kind === 'slice') collect(t.element, true)
      else if (t.kind === 'tuple') for (const f of t.fields) collect(f.type, element)
    }
    if (types) collect(type, false)
    this.taken = types ? { expr, types, agreeing } : null
    meet()
    this.taken = outer
  }

  // What to write for a literal too large for the i32 it gets by default:
  // it with a type that holds every constant it agrees with, and that its
  // place takes. Nothing where no type is sure to do: an i32 that is
  // declared, or an operand of something else (#658). One that is computed
  // with is not written out: its type would be its operands' too.
  private typeForLarge(argument: AST.Expr, literal: AST.LiteralExpr, value: bigint, constant: ResolvedType): string {
    const given = this.defaultedArgs.get(argument)
    const at = given ? { expr: argument, types: 'any' as const, agreeing: [given] } : this.taken
    if (!at) return ''
    const { expr, types: taken, agreeing } = at
    if (!isPartOf(expr, literal)) return ': write a type on the literals it is computed from'
    const fits = (type: ResolvedType) => type.kind === 'primitive' && isInteger(type) && [comptimeInt(value), constant, ...agreeing].every((t) => t.kind === 'comptime_int' && literalFits(t, type))
    const types = [primitive('u32'), primitive('i64'), primitive('u64')].filter(fits)
    const typed = (type: ResolvedType) => `${value}:${typeToString(type)}`
    if (taken === '32 bits') return types[0] && byteSize(types[0]) === 4 ? `: write ${typed(types[0])}` : ''
    if (taken === 'any') return types.length === 0 ? '' : types.length === 1 ? `: write ${typed(types[0])}` : `: write the type it is used as, ${typed(types[0])} or ${typed(types[1])}`
    const { cast, to } = taken
    if (!plainTarget(to)) return ''
    const target = unwrap(to)
    const direct = cast.expr === literal
    if (cast.op !== 'asbits' && target.kind === 'primitive' && fits(target)) return `: write ${typed(target)}${direct ? ', with no cast' : ''}`
    // A float is computed from an integer by `to`
    const op = isFloat(target) && cast.op === 'as' ? 'to' : cast.op
    const from = types.find((type) => castProblem(type, to, op, '') === null)
    if (!from || (op !== cast.op && !direct)) return ''
    return `: write ${direct ? `(${typed(from)}) ${op} ${typeToString(to)}` : typed(from)}`
  }

  private paramOperands(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType): ResolvedType {
    const op = expr.op
    const comparison = COMPARISON_OPS.has(op)
    const onLeft = unwrap(leftType).kind === 'param'
    const [paramSide, otherSide] = onLeft ? [leftType, rightType] : [rightType, leftType]
    const otherExpr = onLeft ? expr.right : expr.left
    const param = unwrap(paramSide) as ParamRT
    const other = unwrap(otherSide)
    const needed = operatorRequirement(op)
    const result = comparison ? primitive('bool') : paramSide
    if (SHIFT_OPS.has(op) && onLeft && (other.kind === 'param' ? inClass(other, 'int') : isLiteralType(other) || isInteger(other))) {
      if (!inClass(param, 'int')) {
        this.error(expr.span.start, classNeeded(`'${op}'`, param, 'int'))
        return RECOVERY
      }
      if (other.kind === 'comptime_float') {
        this.error(otherExpr.span.start, `shift count must be an integer, not ${typeToString(other)}`)
        return RECOVERY
      }
      return this.checkShiftCount(expr.span.start, otherExpr, other, param) ? paramSide : RECOVERY
    }
    // What the class gives first: x + n is no + of a T that may be no number
    if (!meetsRequirement(param, needed) && (other.kind === 'param' || isLiteralType(other))) {
      this.error(expr.span.start, classNeeded(`'${op}'`, param, needed))
      return comparison ? result : RECOVERY
    }
    if (other.kind === 'param') {
      if (!typeEquals(param, other)) {
        this.error(expr.span.start, `mismatched operands for '${op}': ${typeToString(leftType)} and ${typeToString(rightType)}`)
        return comparison ? result : RECOVERY
      }
    } else if (isLiteralType(other)) {
      if (!typeAssignable(paramSide, otherSide)) {
        this.error(otherExpr.span.start, this.constantNotOfParam(otherExpr, other, param))
        return comparison ? result : RECOVERY
      } else {
        this.coerce(otherExpr, otherSide, paramSide)
      }
    } else {
      this.error(expr.span.start, `${noOperator(op, leftType, rightType)}: a value of the type parameter ${param.name} meets one of ${param.name} or a constant`)
      return comparison ? result : RECOVERY
    }
    return this.checkDivisor(op, expr, rightType, param) ? result : RECOVERY
  }

  private paramOperand(expr: AST.UnaryExpr, operandType: ResolvedType): ResolvedType {
    const param = unwrap(operandType) as ParamRT
    const needed = operatorRequirement(expr.op)
    if (meetsRequirement(param, needed)) return operandType
    this.error(expr.span.start, classNeeded(`'${expr.op}'`, param, needed))
    return RECOVERY
  }

  inferBinary(expr: AST.BinaryExpr, destination?: Layout): ResolvedType {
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
      if (otherType !== RECOVERY && !isPointerOrSlice(otherType)) {
        const [l, r] = noneSide === expr.left ? ['none', typeToString(otherType)] : [typeToString(otherType), 'none']
        this.error(expr.span.start, `'${expr.op}' cannot be applied to ${l} and ${r}: ${typeToString(otherType)} is no optional, and is never none`)
      }
      // (none) is none: the literal inside has the type too
      const noneType = isOptional(otherType) ? otherType : isPointerOrSlice(otherType) ? optionalOf(otherType) : RECOVERY
      this.exprTypes.set(noneSide, noneType)
      this.exprTypes.set(ungrouped(noneSide), noneType)
      return primitive('bool')
    }
    const hint = floatDestination(destination)
    const [left, right] = expr.op === '&&' || expr.op === '||' ? this.inferConditions(expr, hint) : [this.inferExpr(expr.left, hint), this.inferExpr(expr.right, hint)]
    // What is laid out for a comparison meets its peer before its contents
    // default. For a pointer to one value or to an array of a known length it
    // is laid out as a let of that type would. Otherwise its elements agree
    // with the peer's, and it stays a pointer or a slice, as it was written.
    const addresses = COMPARISON_OPS.has(expr.op) && wantsAddress(left) && wantsAddress(right)
    const operand = (site: AST.Expr, type: ResolvedType, peerSite: AST.Expr, peer: ResolvedType) => {
      if (!wantsAddress(type)) return type
      const cells = addresses ? freshCells(site, this) : undefined
      const peerCells = freshCells(peerSite, this)
      const [row, to] = [rowOf(type), unwrap(peer)]
      const elements = to.kind === 'slice' ? to : pointeeArray(to)
      let target: ResolvedType | null = null
      if (cells && to.kind === 'pointer' && unwrap(type).kind === 'pointer' && !!row === !!elements && (!row || (!peerCells && rowOf(peer)))) {
        const common = this.agree([type, peer], false, [site, peerSite])
        const layout = common && unwrap(this.defaultType(common))
        if (layout?.kind === 'pointer') target = pointer(layout.pointee)
      } else if (cells && row && elements && !cells.some(stringBytes)) {
        const parts = cells.flatMap(cell => elementSites(cell, this)).map(part => ({ type: row.element, site: part }))
        const others = (peerCells ?? [undefined]).flatMap(cell => elementSites(cell, this)).map(part => ({ type: elements.element, site: part }))
        const set = [...parts, ...others]
        const common = this.agree(set.map(p => p.type), 'part', set.map(p => p.site))
        const element = common && common !== RECOVERY && plainParts(this.defaultType(common))
        if (element) target = row.length === undefined ? slice(element) : pointer(array(element, [row.length]))
      }
      if (!target) return this.defaultOperand(site, type)
      this.meet(site, type, target)
      return target
    }
    const leftType = operand(expr.left, left, expr.right, right)
    const rightType = operand(expr.right, right, expr.left, left)
    // An operand refused for an integer meeting a float is that float to
    // the other operand, so a + b + c names b and c at once (#608).
    for (const [refused, other, otherType] of [[expr.left, expr.right, rightType], [expr.right, expr.left, leftType]] as const) {
      const float = this.refusedAtFloat.get(ungrouped(refused))
      if (!float || otherType === RECOVERY || !MIXING_OPS.has(expr.op)) continue
      if (!(isLiteralType(otherType) || isNumeric(otherType))) continue
      // (and what it makes is the float, for the operands after it)
      this.coerce(other, otherType, float)
      if (!COMPARISON_OPS.has(expr.op)) this.refusedAtFloat.set(expr, float)
      return COMPARISON_OPS.has(expr.op) ? primitive('bool') : RECOVERY
    }
    if (leftType === RECOVERY || rightType === RECOVERY) {
      // The other operand of && or || is still a condition of its own.
      if (expr.op === '&&' || expr.op === '||') {
        if (leftType !== RECOVERY) this.requireBool(expr.left, leftType, `operand of '${expr.op}'`)
        if (rightType !== RECOVERY) this.requireBool(expr.right, rightType, `operand of '${expr.op}'`)
      }
      return ['==', '!=', '<', '>', '<=', '>=', '&&', '||'].includes(expr.op) ? primitive('bool') : RECOVERY
    }
    return this.inferBinaryOf(expr, leftType, rightType, hint)
  }

  // The sides of && and ||: the right one runs only where the left holds (&&)
  // or is false (||), and is checked with what that narrows, so in
  // `n <= 10 && i < n` i is compared with a u32#11 (#641). a && b && c is one
  // run of conditions, each adding its bounds once.
  private inferConditions(expr: AST.BinaryExpr, hint?: Layout): [ResolvedType, ResolvedType] {
    const sides = (after: (from: AST.Expr) => void): [ResolvedType, ResolvedType] => {
      const chained = expr.left.kind === 'BinaryExpr' && expr.left.op === expr.op ? expr.left : null
      this.conditions = chained && { expr: chained, after }
      const left = this.inferExpr(expr.left, hint)
      this.conditions = null
      after(chained ? chained.right : expr.left)
      return [left, this.inferExpr(expr.right, hint)]
    }
    if (this.conditions?.expr === expr) return sides(this.conditions.after)
    return this.inFlow(expr, (after) => sides((from) => after(from, this.boundsFrom(from, expr.op === '&&'))))
  }

  // The left side being checked of an && or || of the same operator
  private conditions: { expr: AST.Expr; after: (from: AST.Expr) => void } | null = null

  // A binary operator on operands of the types given
  private inferBinaryOf(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType, destination?: Layout): ResolvedType {
    const op = expr.op

    if (op === '&&' || op === '||') {
      this.requireBool(expr.left, leftType, `operand of '${op}'`)
      this.requireBool(expr.right, rightType, `operand of '${op}'`)
      return primitive('bool')
    }

    const left = unwrap(leftType)
    const right = unwrap(rightType)
    if (SHIFT_OPS.has(op) && isLiteralType(left) && (!isLiteralType(right) || op === '<<<' || op === '>>>')) {
      return this.inferBinaryOf(expr, this.defaultOperand(expr.left, leftType, 'any'), rightType)
    }
    // A shift of another value by a count of a type parameter has the
    // value's type, as any shift does
    if (SHIFT_OPS.has(op) && left.kind !== 'param' && right.kind === 'param') {
      if (!inClass(right, 'int')) {
        this.error(expr.span.start, classNeeded(`'${op}'`, right, 'int'))
        return RECOVERY
      }
      if (!isInteger(left)) {
        this.error(expr.span.start, `${noOperator(op, leftType, rightType)}: only an integer is shifted`)
        return RECOVERY
      }
      return this.checkShiftCount(expr.span.start, expr.right, right, leftType) ? stripMax(leftType) : RECOVERY
    }
    // A type parameter has the operators of its classes (8.3)
    if (left.kind === 'param' || right.kind === 'param') return this.paramOperands(expr, leftType, rightType)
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

    // Pointer arithmetic (4.6): a many-pointer moves by elements, p + n and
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

    if (SHIFT_OPS.has(op) && !this.checkShiftCount(expr.span.start, expr.right, right, leftType)) return RECOVERY

    if (!comparison && isLiteralType(left) && isLiteralType(right)) {
      if (this.mixedLiterals([left, right], [expr.left, expr.right])) return RECOVERY
      if (!this.checkDivisor(op, expr, right, right)) return RECOVERY
      if (op === '>>' && right.values.some(n => n >= 32n)) this.types.set(typeKey(expr.right.span.start, 'ExactShift'), right)
      return this.lift(expr, op, [left, right])
    }
    if (SHIFT_OPS.has(op)) return this.operatorRange(op, leftType, expr.right, true)

    const operands = [leftType, rightType]
    const literals = operands.every(isLiteralType)
    if (literals && this.mixedLiterals(operands, [expr.left, expr.right])) return RECOVERY
    const agreed = literals ? operands[0] : this.agree(operands.map(stripMax), false, [expr.left, expr.right], destination, false)
    if (agreed === RECOVERY) {
      // Refused for an integer at a float: the float, to what the result meets
      const float = !comparison && operands.some(isInteger) ? operands.map(unwrap).find(isFloat) : undefined
      if (float && MIXING_OPS.has(op)) this.refusedAtFloat.set(expr, float)
      return comparison ? fallback : RECOVERY
    }
    const type = agreed && plainParts(this.defaultType(agreed))
    if (!type) {
      this.error(expr.span.start, `mismatched operands for '${op}': ${mismatch(operands)}`)
      return comparison ? fallback : RECOVERY
    }
    const before = this.errorsReported
    this.coerce(expr.left, leftType, type)
    this.coerce(expr.right, rightType, type)
    if (this.errorsReported === before && !this.checkDivisor(op, expr, rightType, type)) return RECOVERY
    if (comparison) return primitive('bool')
    return this.typedConstantRange(expr, leftType, rightType, type) ?? this.rangedOperands(op, leftType, rightType, type) ?? type
  }

  // The range of a sum or a product of two ranged values, computed in
  // `type`: at most the sum or the product of the most each can be (#641).
  // Null where that may pass the type's width, and so wrap.
  private rangedOperands(op: string, left: ResolvedType, right: ResolvedType, type: ResolvedType): ResolvedType | null {
    const common = unwrap(type)
    const [a, b] = [unwrap(left), unwrap(right)]
    if ((op !== '+' && op !== '*') || common.kind !== 'primitive' || a.kind !== 'primitive' || b.kind !== 'primitive') return null
    const width = unsignedLimit(common)
    if (width === null || a.max === undefined || b.max === undefined) return null
    const most = this.rangeBound((op === '+' ? a.max - 1n + (b.max - 1n) : (a.max - 1n) * (b.max - 1n)) + 1n, width)
    return most <= width ? primitive(common.name, most) : null
  }

  // A fixed length is a range proof even when reading the receiver
  // must run. This fact must never be recorded as a fold.
  private rangeValue(expr: AST.Expr): ComptimeValue | null {
    const e = ungrouped(expr)
    if (e.kind === 'MemberExpr' && e.member.kind === 'field' && e.member.name === 'len') {
      const type = unwrap(this.exprTypes.get(e.object) ?? RECOVERY)
      const length = (type.kind === 'array' ? type : pointeeArray(type))?.sizes?.[0]
      if (typeof length === 'number') return { kind: 'int', value: BigInt(length) }
    }
    return this.evalComptimeExpr(expr)
  }

  // The range of an operator with a constant that has a type of its own, a
  // typed literal, a typed def or sizeof(T), as one with no type gives (#194).
  // Null where neither operand's value is known.
  private typedConstantRange(expr: AST.BinaryExpr, leftType: ResolvedType, rightType: ResolvedType, type: ResolvedType): ResolvedType | null {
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
    // Each side can supply a bound. operatorRange knows which side
    // may be constant for an operation such as remainder.
    const right = ranged(this.operatorRange(expr.op, base(leftType), expr.right, true))
    const left = ranged(this.operatorRange(expr.op, base(rightType), expr.left, false))
    return left && (!right || left.max! < right.max!) ? left : right
  }

  // A literal count must work for every possible width of the shifted value.
  private checkShiftCount(at: number, expr: AST.Expr, countType: ResolvedType, type: ResolvedType): boolean {
    if (countType.kind !== 'comptime_int') return true
    const target = unwrap(type)
    const shifted = stripMax(type)
    const limit = target.kind === 'comptime_int' ? Infinity
      : target.kind === 'param' ? Math.min(...(classNumbers(target.class) ?? []).map(t => (byteSize(t) ?? 4) * 8))
      : (byteSize(shifted) ?? 4) * 8
    for (const value of countType.values) {
      if (value >= 0 && value < limit) continue
      if (target.kind === 'param') this.error(expr.span.start, `shift count ${value} is not below the width of every type ${target.name}: ${target.class} may be, which is ${limit} bits at least`)
      else this.error(at, `shift count ${value} is ${value < 0 ? 'negative' : `not below the width of ${typeToString(shifted)}, ${limit} bits`}`)
      return false
    }
    const before = this.errorsReported
    this.defaultOperand(expr, countType)
    return before === this.errorsReported
  }

  // The range of an unsigned value combined with a known integer, or
  // the plain type when the operation gives no bound.
  private operatorRange(op: string, written: ResolvedType, constant: AST.Expr, constantOnRight: boolean): ResolvedType {
    // A name for a ranged integer (type Slot = u32#8) is its range
    const base = unwrap(written)
    if (base.kind !== 'primitive' || !isUnsignedName(base.name)) return stripMax(written)
    // Only look for a constant if the other operand can supply a bound.
    // In x + 1 + ... the plain 1 gives no reason to re-evaluate the prefix.
    const shift = op === '>>' && constantOnRight
    const remainder = op === '%' && constantOnRight
    const arithmetic = (op === '+' || op === '*') && base.max !== undefined
    // K - x, with x below N: from K - (N - 1) up to K, where that can't wrap
    const reversed = op === '-' && !constantOnRight && base.max !== undefined
    if (op !== '&' && !shift && !remainder && !arithmetic && !reversed) return stripMax(written)
    const value = this.rangeValue(constant)
    if (value?.kind !== 'int') return stripMax(written)
    const operand = shift ? shiftCount(value.value, base) : value.value
    if (operand < 0n) return stripMax(written)
    const limit = (bound: bigint): ResolvedType => {
      const current = base.max !== undefined ? BigInt(base.max) : unsignedLimit(base)
      const next = current !== null && current < bound ? current : bound
      return primitive(base.name, this.rangeBound(next, unsignedLimit(base), decided))
    }
    const decided = this.decided(constant) // a number decides which
    if (op === '&') return limit(operand + 1n)
    if (remainder && (operand > 0n || decided)) return limit(operand)
    if (shift) {
      // The count as the shift takes it: modulo the width it's done in.
      const max = base.max !== undefined ? BigInt(base.max) : unsignedLimit(base)
      if (max !== null) return limit(((max - 1n) >> operand) + 1n)
    }
    if (base.max === undefined) return stripMax(written)
    // A sum or a product that may pass the type's width wraps, and is then
    // any value of the type: a u8#200 + 100 is a u8, never a u8#300.
    const within = (bound: bigint): ResolvedType => {
      const width = unsignedLimit(base)
      bound = this.rangeBound(bound, width)
      return width !== null && bound > width ? primitive(base.name) : primitive(base.name, bound)
    }
    if (reversed) return operand >= BigInt(base.max) - 1n || granted.level === 2 ? within(operand + 1n) : stripMax(written)
    if (op === '+') return within(BigInt(base.max) + operand)
    if (op === '*' && (operand > 0n || decided)) return within((base.max - 1n) * operand + 1n)
    return stripMax(written)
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
        this.defaultOperand(operand, type)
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
      this.error(expr.span.start, noOperator(expr.op, leftType, rightType))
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
        const bodies = completeBranches(e, this)
        return !!bodies && bodies.every((body) => bodyTerminates(body, this) || this.branchZero(body))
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
  private castProblemOf(expr: AST.CastExpr, from: ResolvedType, to: ResolvedType): string | null {
    const operand = expr.expr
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
    const text = this.textOf(operand)
    // An operand too long to show is not named (#608)
    const name = text && text.length <= 40 && !text.includes('\n') ? text : ''
    // A range with a name in it, u32#n, is said as it is written: in an
    // instance it is a number only that instance has
    const range = expr.op === 'within' && this.source ? this.source.slice(expr.type.span.start % INSTANCE_STRIDE).slice(0, expr.type.span.end - expr.type.span.start) : ''
    const written = /^u\d+#[(a-z]/.test(range) ? range : undefined
    const found = castProblem(filled, fillRefused(to, filled), expr.op, name, written)
    // Said of the types as they are
    const problem = found && (castProblem(from, to, expr.op, name, written) ?? found)
    if (problem && unwrap(from).kind === 'array' && this.isManyPointer(unwrap(to))) {
      const address = this.placeAddress(operand, from)
      const text = this.textOf(operand)
      if (address && text && !castProblem(address, to, expr.op, name)) return `${problem}: take the array's address first, (&${text}) as ${typeToString(to)}`
    }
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
    if (to.mutable && !this.inDataValue(expr.span.start)) return `: a writable cell is ${constantLiteral(literal, (e) => this.textOf(e), (n) => this.moduleScope.symbols.has(n)) ? `declared, \`data name${this.dataTypeFor(literal, to)} = mut ${bare}\`, and used by its name` : 'a `data` cell the values are stored into, used by its name'}`
    return `: write \`${to.mutable ? 'mut ' : '&'}${bare}\` to lay it out in memory`
  }

  // A use in a loop can precede the assignment that ends its narrowing.
  // Wait for all writes before suggesting an annotation at that use.
  private rangeHints: { error: TypeError; initial: InitialRanges; key: string; max: bigint; text: string }[] = []

  private rangeError(expr: AST.Expr, message: string, bound?: bigint): void {
    const before = this.errors.length
    this.error(expr.span.start, message + this.rangeHint(expr, bound))
    const error = this.errors[before]
    const place = error && bound !== undefined ? this.partOf(expr) : null
    const initial = place && this.initialRanges.get(place.sym)
    const max = place && initial?.ranges.get(place.key)
    if (place && initial && max != null && max <= (bound as bigint)) {
      this.rangeHints.push({ error, initial, key: place.key, max, text: this.textOf(ungrouped(expr)) ?? place.key })
    }
  }

  // A write of a variable or a part of one, noted for finishRangeHints
  private partWritten(target: AST.Expr): PartWrite | undefined {
    const place = this.partOf(target)
    const initial = place && this.initialRanges.get(place.sym)
    if (!place || !initial) return undefined
    const write: PartWrite = { key: place.key, text: this.textOf(ungrouped(target)) ?? place.key, type: null }
    initial.writes.push(write)
    return write
  }

  // Says which assignment ended the range a part of a variable started with:
  // where every value the variable is given fits its type with that range,
  // that type is what to write
  finishRangeHints(): void {
    for (const { error, initial, key, max, text } of this.rangeHints) {
      const [name, ...steps] = keySteps(key)
      const ranged = withRange(initial.declared, steps, max)
      const fits = ranged && typeAssignable(ranged, initial.value) && initial.writes.every((w) => {
        const part = partAt(name, ranged, keySteps(w.key).slice(1))
        return part && w.type && typeAssignable(part.type, w.type)
      })
      const ended = initial.writes.find((w) => key === w.key || (key.startsWith(w.key) && '.['.includes(key[w.key.length])))?.text ?? text
      // Where a value is not known to fit, only what ended the range
      const part = ranged && partAt(name, ranged, steps)
      if (fits) error.message += `: assigning '${ended}' ends its initial range: write let ${name}: ${typeToString(ranged)} = ... to keep it`
      else if (part) error.message += `: assigning '${ended}' ends its initial range, ${typeToString(part.type)}: a let with that range in its type keeps it, and is assigned only values in it`
    }
    this.rangeHints.length = 0
  }

  // (K1 + x) - K2 that would fit as (K1 - K2) + x: a range bounds a value
  // from above only, so the subtraction drops it, and the constant part
  // written first keeps it (#624).
  private constantFirstHint(expr: AST.Expr, to: ResolvedType): string | null {
    const e = ungrouped(expr)
    if (e.kind !== 'BinaryExpr' || e.op !== '-' || to.kind !== 'primitive' || !isUnsignedName(to.name)) return null
    const sum = ungrouped(e.left)
    const k2 = this.evalComptimeExpr(e.right)
    if (sum.kind !== 'BinaryExpr' || sum.op !== '+' || k2?.kind !== 'int') return null
    for (const [constant, operand] of [[sum.left, sum.right], [sum.right, sum.left]]) {
      const k1 = this.evalComptimeExpr(constant)
      const type = this.exprTypes.get(operand)
      const ranged = type && unwrap(type)
      if (k1?.kind !== 'int' || k1.value < k2.value || ranged?.kind !== 'primitive' || ranged.max === undefined) continue
      // (the sum written has to fit what it is for, its range too)
      const limit = to.max !== undefined ? BigInt(to.max) : unsignedLimit(to)
      const k = k1.value - k2.value
      if (limit !== null && k + BigInt(ranged.max) - 1n >= limit) return null
      const text = this.textOf(operand)
      const hex = /^0x/i.test(this.textOf(constant) ?? '')
      const shown = hex ? `0x${k.toString(16)}` : String(k)
      const rest = text && text.length <= 40 && !text.includes('\n') ? asOperand(text) : null
      return `: a range bounds a value from above only, so '-' drops it; write the constant part first, ${rest ? `${shown} + ${rest}` : `${shown} + the rest`}`
    }
    return null
  }

  // A typed unsigned constant's range is its value, as an unsigned value's
  // range is what it is known to be below: 5:u32 is a u32#6, which fits a u8
  // and a u32#8, and so does a typed def or a value parameter of 5 (2.10).
  // A signed one has its type's rules: (-1):i8 is no u8, as no i8 is.
  private constantFits(expr: AST.Expr, from: ResolvedType, expected: ResolvedType): boolean {
    const to = unwrap(expected)
    if (from.kind !== 'primitive' || !isUnsignedName(from.name) || to.kind !== 'primitive' || !isInteger(to)) return false
    const value = this.rangeValue(expr)
    if (value?.kind !== 'int' || value.value < 0n) return false
    return typeAssignable(expected, primitive(from.name, this.rangeBound(value.value + 1n, unsignedLimit(from))))
  }

  // What an integer constant is told where a float is wanted
  private integerLiteralAt(expr: AST.Expr, from: LiteralType, expected: ResolvedType): string {
    const at = `integer literal at ${expected.kind === 'param' ? 'the type parameter ' : ''}${typeToString(expected)}`
    if (!floatsHold(from, expected)) return `${at}: the type holds no number that large`
    return `${at}: ${asFloats(expr, from)}`
  }

  // What a constant is told where it is no value of some type a type
  // parameter may be: the first such type. A number is shown as it is
  // written, or as it would be.
  private constantNotOfParam(expr: AST.Expr, constant: LiteralType, param: ParamRT): string {
    const numbers = classNumbers(param.class)
    if (param.class === 'float' && constant.kind === 'comptime_int' && floatsHold(constant, param)) return this.integerLiteralAt(expr, constant, param)
    const text = ungrouped(expr).kind === 'LiteralExpr' ? this.textOf(ungrouped(expr)) : null
    const shown = text && /^-?\d[\w.+-]*$/.test(text) ? text : constant.kind === 'comptime_float' ? constant.values.map(floatText).join('|') : constant.values.join('|')
    if (!numbers) {
      const needed = constant.kind === 'comptime_int' ? 'int' : 'float'
      const fits = classNumbers(needed)?.every((n) => typeAssignable(n, constant))
      return `${shown} is not a value of the type parameter ${param.name}${param.class ? `: ${param.class}` : ''}, which may be no number${fits ? `: declare comptime ${param.name}: ${needed}` : ''}`
    }
    const outside = numbers.find((n) => !typeAssignable(n, constant))
    return `${shown} is not a value of every type ${param.name}: ${param.class} may be${outside ? `, such as ${typeToString(outside)}` : ''}`
  }

  private shiftHint(expr: AST.Expr, from: ResolvedType, to: ResolvedType): string | null {
    // A shift of two constants is still a constant. Only a run-time
    // count makes the untyped left operand take its default type.
    if (from.kind !== 'primitive' || to.kind !== 'primitive' || to.max !== undefined || !isInteger(to)) return null
    const e = ungrouped(expr)
    if (e.kind !== 'BinaryExpr' || (e.op !== '<<' && e.op !== '>>')) return null
    const left = ungrouped(e.left)
    if (left.kind !== 'LiteralExpr' || left.value.kind !== 'int' || !literalFits(comptimeInt(left.value.value), to)) return null
    const right = this.textOf(e.right)
    const value = this.textOf(left) ?? String(left.value.value)
    return right && /^-?[0-9]/.test(value) ? `: type the literal, (${value}:${to.name}) ${e.op} ${right}` : null
  }

  private coerce(expr: AST.Expr, actual: ResolvedType, expected: ResolvedType, prefix = '', exact = false): void {
    this.grantedTo(expr, () => this.coerceValue(expr, actual, expected, prefix, exact))
  }

  private coerceValue(expr: AST.Expr, actual: ResolvedType, expected: ResolvedType, prefix: string, exact: boolean): void {
    if (isNoneLiteral(expr)) {
      if (expected !== RECOVERY) this.meetNone(ungrouped(expr), expected, prefix)
      return
    }
    // Its error is already reported: what it is used for says nothing more.
    // Nor does what is assigned to something of a type that did not resolve.
    if (actual === RECOVERY || unresolved(expected)) return
    if (isLiteralType(expected)) return
    // Nothing is nothing: the call of a function with no result, or an `if`
    // with no `else`, is the body of a function with no result, or returned
    // from one (`return log(x)`).
    if (isUnit(actual) && isUnit(expected)) return
    // A complete choice with no fallthrough has no value to convert, but
    // its wasm if still needs the result type of the enclosing expression.
    if (actual.kind === 'void' && exprTerminates(expr, this)) {
      this.emitLiteral(expr, expected, prefix, exact)
      return
    }
    // A value that holds a refused part fits where the rest of it does.
    const fitting = fillRefused(actual, expected)
    const from = unwrap(actual)
    const to = unwrap(expected)
    // Composite conversions follow the value down to its components.
    // A stored value has no parts to emit separately and keeps its layout.
    const rows = from.kind === 'array' && to.kind === 'array' && isValueArray(from) && isValueArray(to) && sameLength(from.sizes?.[0], to.sizes?.[0])
    const fields = from.kind === 'tuple' && to.kind === 'tuple' && (from.fields.length === to.fields.length || namedLiteral(expr))
    const address = wantsAddress(to) && (expr.kind === 'IfExpr' || expr.kind === 'MemberExpr' || expr.kind === 'IndexExpr')
    if ((rows || fields || address) && this.emitLiteral(expr, expected, prefix, exact)) return
    // No number is an optional. An address needs an explicit cast.
    if (isOptional(to) && from.kind === 'comptime_int') {
      const why = this.writtenZero(expr) ? `: none is written none, and 0 is a number`
        : to.kind === 'pointer' ? `: an address needs an explicit cast (${addressCast(expr, from.values[0], this.source)} as ${typeToString(unwrapOptional(to))})`
        : ''
      this.error(expr.span.start, `${prefix}cannot assign ${typeToString(actual)} to ${typeToString(expected)}${why}`)
      return
    }
    // A constant for a type parameter is a value of each type it may be
    if (to.kind === 'param' && (from.kind === 'comptime_int' || from.kind === 'comptime_float') && !typeAssignable(expected, from)) {
      this.error(expr.span.start, `${prefix}${this.constantNotOfParam(expr, from, to)}`)
      return
    }
    if (isInteger(from) && isFloat(to)) {
      this.integerAtFloat(expr, actual, to, prefix)
      return
    }
    if (from.kind === 'comptime_int' && isFloat(to)) {
      this.error(expr.span.start, `${prefix}${this.integerLiteralAt(expr, from, expected)}`)
      return
    }
    if (!typeAssignable(expected, fitting) && !this.constantFits(expr, from, expected)) {
      const constant = to.kind === 'pointer' && isInteger(from) ? this.evalComptimeExpr(expr) : null
      const zero = to.kind === 'pointer' && !isOptional(to) && (from.kind === 'comptime_int'
        ? from.values.every(value => value === 0n)
        : constant?.kind === 'int' && constant.value === 0n)
      const why = zero ? `: a plain pointer is never 0: use ${typeToString(optionalOf(expected))} with none, or a real address such as a data cell`
        : from.kind === 'comptime_int' && to.kind === 'pointer' ? `: an address needs an explicit cast (${addressCast(expr, from.values[0], this.source)} as ${typeToString(expected)})`
        : unresolvedOptional(actual, expected) ? `: ${unresolvedOptional(actual, expected)}${this.endedAt.get(expr.span.start) ?? ''}`
        : this.shiftHint(expr, from, to) ?? this.constantFirstHint(expr, to) ?? this.layoutHint(expr, actual, to) ?? reordered(from, to, typeToString(expected))
      const [shownActual, shownExpected] = shownApart(actual, expected)
      if (from.kind === 'comptime_int' && to.kind === 'primitive' && to.name === 'i32') {
        // Point at the literal to annotate, even if the failing result
        // is a whole set or an intermediate value such as a quotient.
        let large: AST.LiteralExpr | undefined
        walkExpr(expr, { visitLiteralExpr: leaf => {
          const t = this.exprTypes.get(leaf)
          if (!large && t?.kind === 'comptime_int' && !literalFits(t, to) && literalFits(t, primitive('i64'))) large = leaf
        } })
        if (large?.value.kind === 'int' && literalFits(from, primitive('i64'))) {
          const n = large.value.value
          this.error(large.span.start, `${prefix}${n} doesn't fit i32${this.typeForLarge(ungrouped(expr), large, n, from)}`)
        } else this.error(expr.span.start, `${prefix}cannot assign ${shownActual} to ${shownExpected}: write a type`)
        return
      }
      // A typed unsigned constant too large for it says its value
      const known = !why && from.kind === 'primitive' && isUnsignedName(from.name) && to.kind === 'primitive' && isInteger(to) ? this.evalComptimeExpr(expr) : null
      const message = `${prefix}cannot assign ${shownActual} to ${shownExpected}${known?.kind === 'int' ? `: ${known.value} does not fit` : why}`
      if (from.kind === 'primitive' && from.max === undefined && to.kind === 'primitive' && to.max !== undefined) this.rangeError(expr, message, to.max)
      else this.error(expr.span.start, message)
      return
    }
    // It converts from its own type, whatever it met before: an element that
    // was widened to agree with the others is given as it is written (#649).
    this.coercions.delete(expr)
    if (isLiteralType(from)) {
      this.emitLiteral(expr, expected, prefix, exact)
    } else if (to.kind === 'primitive' && from.kind === 'primitive') {
      if (from.name !== to.name) {
        this.exprTypes.set(expr, actual)
        this.coercions.set(expr, expected)
      }
    } else if (to.kind === 'slice' && arrayLength(from) !== null) {
      // A pointer to an array is a slice of its length, wherever it meets
      // one: an argument, an initializer, a returned value, a branch, a field.
      this.coercions.set(expr, expected)
    } else if ((from.kind === 'tuple' || (from.kind === 'array' && isValueArray(from))) && (to.kind === 'tuple' || (to.kind === 'array' && isValueArray(to))) && !typeAssignable(namesDropped(fitting, to), expected)
      && !typeEquals(plainParts(namesDropped(fitting, to), true), plainParts(expected, true))) {
      // A struct, tuple or array value is not widened (type-system.md
      // §5.2): its fields are its type's, exactly, but for a range, which is
      // nothing in a register. A literal is converted element by element
      // (above).
      this.error(expr.span.start, `${prefix}cannot convert ${typeToString(actual)} to ${typeToString(expected)} implicitly: convert its fields`)
    } else if (!sameRepresentation(unwrap(fitting), to)) {
      // Any other struct or tuple value is several wasm values already on
      // the stack: its fields can't be widened in place. An array held in
      // registers has no address for a slice to point at.
      const why = from.kind === 'array' && to.kind === 'slice'
        ? 'an array held in registers has no address for a slice: give the value its type where it is written, as in let v: T = ...'
        : 'convert its fields'
      this.error(expr.span.start, `${prefix}cannot convert ${typeToString(actual)} to ${typeToString(expected)} implicitly: ${why}`)
    }
  }

  // Give a literal its representation once, following only the parts
  // that supply its value. A fold still checks every operand.
  private emitLiteral(expr: AST.Expr, type: ResolvedType, prefix: string, exact = false): boolean {
    const own = this.exprTypes.get(expr)
    const to = unwrap(type)
    const folded = this.constants.get(expr)
    const grouped = groupedExpr(expr)
    const scalar = own && isLiteralType(own)
    const operation = expr.kind === 'BinaryExpr' || expr.kind === 'UnaryExpr' || expr.kind === 'CallExpr'
    if (expr.kind === 'BinaryExpr') {
      const problem = operandProblem(expr.op, to)
      if (problem) {
        this.error(expr.span.start, problem)
        return true
      }
    }
    if (scalar && expr.kind === 'IdentExpr' && !this.defTakes(expr, type, prefix, exact)) return true
    const targets = to.kind === 'param' ? classNumbers(to.class) ?? [] : [to]
    if ((exact || operation) && own?.kind === 'comptime_float' && targets.some(t => t.kind === 'primitive' && !literalFits(own, t, true))) {
      this.error(expr.span.start, `${prefix}cannot assign ${typeToString(own)} to ${typeToString(type)}: not exactly representable`)
      return true
    }
    const base = stripMax(type)
    const part = (value: AST.Expr, target = type, precise = exact) => {
      const actual = this.exprTypes.get(value)
      if (actual) this.meet(value, actual, target, prefix, precise)
    }
    if (grouped) {
      // Grouping cannot turn a stored composite into a written one.
      if (!this.emitLiteral(grouped, type, prefix, exact)) return false
    } else if (expr.kind === 'IfExpr') {
      // A composite choice has one literal set per field or element.
      // Check those sets before descending into the individual tails.
      if (own && !scalar && !isConcreteType(own)) {
        const before = this.errorsReported
        this.checkLiteralSets(expr, own, type, prefix)
        if (this.errorsReported > before) return true
      }
      for (const body of completeBranches(expr, this) ?? []) {
        const value = bodyValue(body)
        if (value && !bodyTerminates(body, this)) {
          const source = this.exprTypes.get(value)
          const ordered = source && this.resultsInOrder && typeEquals(type, this.resultsInOrder) && !namedLiteral(value)
          part(value, ordered ? this.resultsFilledBy(source, type) : type)
        }
      }
    } else if (expr.kind === 'MemberExpr') {
      const object = this.exprTypes.get(expr.object)
      const m = expr.member
      if (object?.kind === 'tuple') {
        const fields = object.fields.map((f, i) => ({ ...f, type: (m.kind === 'index' ? i === m.value : m.kind === 'field' && m.name === f.name) ? type : this.defaultType(f.type) }))
        if (!this.emitLiteral(expr.object, tuple(fields), prefix, exact)) return false
      } else if (!scalar) return false
    } else if (expr.kind === 'IndexExpr') {
      const object = this.exprTypes.get(expr.object)
      if (object?.kind !== 'array' || !isValueArray(object)) return false
      if (!this.emitLiteral(expr.object, array(type, object.sizes), prefix, exact)) return false
    } else if (expr.kind === 'BinaryExpr') {
      part(expr.left, base, true)
      if (!SHIFT_OPS.has(expr.op)) part(expr.right, base, true)
    } else if (expr.kind === 'UnaryExpr') {
      // A substituted number has no separate representation in a folded
      // negation. With n = 128, -n fits i8 even though n alone would not.
      if (!(folded && expr.op === '-' && expr.operand.kind === 'LiteralExpr' && expr.operand.param !== undefined)) part(expr.operand, base, true)
    } else if (scalar && expr.kind === 'CallExpr') {
      const call = this.calls.get(expr)
      if (call) part(call, base)
      else {
        this.types.set(typeKey(expr.span.start, 'BuiltinCall'), base)
        for (const arg of expr.args) if (arg.value) part(arg.value, base, true)
      }
    } else if (expr.kind === 'TupleExpr' && to.kind === 'tuple' && namedLiteral(expr)) {
      const given = this.checkFieldArgs(expr.elements, expr.span.start, to, typeToString(type), prefix, true)
      this.recordFieldOrder(expr, given)
    } else if (expr.kind === 'TupleExpr' && to.kind === 'tuple') {
      for (const [i, arg] of expr.elements.entries()) {
        const value = argValue(arg)
        const actual = value && this.exprTypes.get(value)
        if (value && actual && to.fields[i]) this.meet(value, actual, to.fields[i].type, prefix, exact)
      }
    } else if ((expr.kind === 'ArrayExpr' || expr.kind === 'RepeatExpr') && to.kind === 'array') {
      const element = this.peelArraySize(to)
      const before = this.errorsReported
      for (const value of expr.kind === 'ArrayExpr' ? expr.elements : [expr.value]) {
        const actual = this.exprTypes.get(value)
        if (actual) this.meet(value, actual, element, prefix, exact)
        if (this.errorsReported > before) break
      }
    } else if (!scalar) return false
    this.exprTypes.set(expr, type)
    if (folded) this.constants.set(expr, constantIn(folded, type))
    return true
  }

  private checkLiteralSets(expr: AST.Expr, from: ResolvedType, target: ResolvedType, prefix: string): void {
    const to = unwrap(target)
    if (isLiteralType(from)) {
      if (isNumeric(to) && !typeAssignable(to, from)) this.coerce(expr, from, target, prefix)
    } else if (from.kind === 'tuple' && to.kind === 'tuple' && from.fields.length === to.fields.length) {
      for (const f of from.fields) this.checkLiteralSets(expr, f.type, fieldFor(from, f, to).type, prefix)
    } else if (from.kind === 'array' && to.kind === 'array' && sameLength(from.sizes?.[0], to.sizes?.[0])) {
      this.checkLiteralSets(expr, from.element, to.element, prefix)
    }
  }

  inferUnary(expr: AST.UnaryExpr, layout?: Layout): ResolvedType {
    // none is no value laid out: it has no address
    if (expr.op === '&' && isNoneLiteral(expr.operand)) {
      const none = ungrouped(expr.operand)
      this.noneMet.add(none)
      this.exprTypes.set(none, RECOVERY)
      this.error(expr.span.start, `none has no address: & takes a literal laid out in memory, a value in memory or an element`)
      return RECOVERY
    }
    // &items[i] is checked as an address, without the bounds rules for reading.
    let indexed: ResolvedType | undefined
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
      indexed = this.inferIndex(expr.operand, undefined, object)
      this.exprTypes.set(expr.operand, indexed)
    }
    const said = this.errorsReported
    if (expr.op === '&' && expr.operand.kind === 'CastExpr') this.underAddress.add(expr.operand)
    // What `&` lays out is laid out with all that is in it, a type written
    // on it too: `&[1, 2]:[]u32`.
    const addressed = addressedLiteral(expr.operand)
    const laid = expr.op === '&' && (isCellLiteral(addressed) || this.isConstructor(addressed))
    const cell = layout?.kind === 'pointer' ? unwrap(layout.pointee) : layout
    const operandType = indexed ?? (laid
      ? cell && cell.kind !== 'projection' ? this.layOut(() => this.inferExpr(expr.operand, cell)) : this.placeType(this.layOut(() => this.inferExpr(expr.operand, cell)), addressed)
      : this.inferExpr(expr.operand, expr.op === '-' ? floatDestination(layout) : undefined))
    const operand = unwrap(operandType)

    switch (expr.op) {
      case '!':
        this.requireBool(expr.operand, operandType, `operand of '!'`)
        return primitive('bool')
      case '-':
        if (operand.kind === 'param') return this.paramOperand(expr, operandType)
        // A negated constant is its exact value: -128 is an i8, -(-7) is 7
        if (isLiteralType(operand)) return this.lift(expr, expr.op, [operand])
        if (!isNumeric(operand)) {
          // A refused value: what it is used for says nothing more
          this.error(expr.span.start, `'-' needs a number, not ${typeToString(operandType)}`)
          return RECOVERY
        }
        // Negate a constant after its conversion or annotation, in the
        // resulting type. In particular, -n to f32 with n = 0 gives -0.0.
        if (this.constants.has(expr.operand) || (expr.operand.kind === 'AnnotationExpr' && expr.operand.expr.kind === 'LiteralExpr')) {
          const value = this.comptimeValue(expr)
          if (value) this.constants.set(expr, constantIn(value, operand))
        }
        // The operand's range doesn't survive: -x of a u32#8 isn't below 8.
        return stripMax(operandType)
      case '~':
        if (operand.kind === 'param') return this.paramOperand(expr, operandType)
        // An exact value too: ~3 is -4 (a u32 0xfffffffc is ~(3:u32))
        if (operand.kind === 'comptime_int') return this.lift(expr, expr.op, [operand])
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
        const litExpr = addressed
        const literal = laid
        // A number written as a pointer, (4096:*u32) or (0:?*u32), is no
        // literal laid out in a cell: it is the address itself.
        const numeral = (litExpr.kind === 'LiteralExpr' && litExpr.value.kind !== 'string') || isLiteralNumber(litExpr)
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
          return RECOVERY
        }
        if (literal) {
          if (this.errorsReported !== said) return RECOVERY
          const address = pointer(operandType, writtenMut(litExpr))
          this.fresh.set(expr, address)
          return address
        }
        // A variable is held in registers (9.2), and so is a field of one.
        const held = ungrouped(innerExpr)
        let root = held
        while (root.kind === 'MemberExpr' && (root.member.kind === 'field' || root.member.kind === 'index')) root = ungrouped(root.object)
        const variable = root.kind === 'IdentExpr' ? this.lookup(root.name) : undefined
        const name = root.kind === 'IdentExpr' ? root.name : ''
        if (variable && (variable.kind === 'local' || variable.kind === 'param' || variable.kind === 'global')) {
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
        return RECOVERY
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
    this.refusePart(expr)
  }

  // An optional pointer or slice may be none: it is resolved with if let or
  // ?? before it is indexed, dereferenced or read through (reference 2.5,
  // Optional Types). Reports what was done with it, and gives the type it
  // has once resolved, so that checking goes on as if it were.
  private resolvedFirst(offset: number, type: ResolvedType, what: string | (() => string)): ResolvedType {
    const u = unwrap(type)
    if (!isOptional(u)) return type
    const done = typeof what === 'string' ? what : what()
    this.error(offset, `cannot ${done} ${typeToString(type)}: it may be none — resolve it with 'if let' or '??' first${this.endedAt.get(offset) ?? ''}`)
    return unwrapOptional(u)
  }

  // Accessing memory fixes its layout. A register projection, on the
  // other hand, still passes the selected value to its destination.
  private receiver(expr: AST.Expr, layout?: Layout): ResolvedType {
    const type = this.inferExpr(expr, layout)
    return wantsAddress(type) ? this.defaultOperand(expr, type) : type
  }

  inferMember(expr: AST.MemberExpr, layout?: Layout): ResolvedType {
    const member = expr.member
    const what = () => member.kind === 'deref' ? 'dereference'
      : member.kind === 'field' ? `use .${member.name} on`
      : member.kind === 'index' ? `use .${member.value} on`
      : `use .${typeToString(this.resolveType(member.type))} on`
    const at = member.kind === 'field' ? member.name : member.kind === 'index' ? member.value : null
    const read = this.receiver(expr.object, layout && at !== null ? { kind: 'projection', at, layout } : undefined)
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
          const f = fieldNamed(unwrappedType.fields, fieldName)
          if (f) return this.usedField(f, nameAt).type
        }
        // Auto-deref: pointer to tuple allows field access (loads from memory)
        if (unwrappedType.kind === 'pointer') {
          const pointeeType = unwrap(unwrappedType.pointee)
          if (pointeeType.kind === 'tuple') {
            const f = fieldNamed(pointeeType.fields, fieldName)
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
            this.defaultOperand(expr.object, objType)
            const receiver = ungrouped(expr.object)
            if (receiver.kind === 'RepeatExpr' && this.evalComptimeExpr(receiver.value)) {
              const length = this.evalComptimeExpr(expr)
              if (length) this.constants.set(expr, length)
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
        if (!viewable(punType) || !sizeOfElement(this.bytesOf(punType))) {
          this.error(expr.span.start, `.${typeToString(punType)} is no view: a ${typeToString(punType)} has bit patterns that are no ${typeToString(punType)}; read the bytes, .u8, and compare them (b != 0)`)
          return RECOVERY
        }
        // (a fixed array in memory is viewed where it lies, p.a.u8)
        const viewed = viewOf(this.reachInPlace(expr.object, objType), punType, this.bytesOf)
        if (viewed) return viewed
        if (unwrappedType.kind === 'pointer' && framedArray(unwrappedType)) {
          this.error(expr.span.start, `cannot view ${typeToString(objType)}: a terminated array has no length to view; make it a slice first, cstr(z)`)
          return RECOVERY
        }

        // Memory of what has no size (a function) is no bytes to view
        if (unwrappedType.kind === 'slice' || unwrappedType.kind === 'pointer') {
          this.error(expr.span.start, `cannot view ${typeToString(objType)}: ${sizelessParam(objType) ?? 'its elements have no size in memory'}`)
          return RECOVERY
        }
        // A value in registers, a number or an array held by value, has no
        // memory to view (4.6)
        if (objType !== RECOVERY) {
          const view = typeToString(punType)
          const text = exprText(expr.object) ?? 'it'
          const held = unwrappedType.kind === 'array' ? 'held by value' : 'held in a register'
          const convert = isNumeric(unwrappedType) ? ` (write ${text} ${valueConversion(unwrappedType, punType) ? 'to' : 'as'} ${view} to convert it)` : ''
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
      object = this.receiver(expr.object)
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
      const c = this.evalComptimeExpr(e)
      if (c?.kind === 'int') return { value: c.value, max: c.value + 1n }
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
    // A range fits where its start is known to be at most its end, and its
    // end at most the length, if it isn't that
    let length: Linear[] = []
    const ends = [expr.start, expr.end].map((e) => (e ? this.sumsOf((asGiven) => this.sumOf(e, asGiven)) : null))
    const fits = (length: Linear[]) => {
      // (with no write after the first of it is read, by a call in a bound)
      const at = expr.span.end - 1
      const [low, high] = [ends[0] ?? [constantSum(0n)], ends[1] ?? length]
      const most = (of: typeof start) => (of.value === null && of.max !== null ? of.max - 1n : null)
      return this.atMost(low, high, most(start), at) && (!expr.end || this.atMost(high, length, most(end), at))
    }
    if (objType.kind === 'slice') {
      elem = objType.element
      mutable = !!objType.mutable
      length = this.sumsOf((asGiven) => this.lengthSum(expr.object, asGiven))
      proven = this.numbersReach(expr) || fits(length)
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
      length = [constantSum(n)]
      const s = expr.start ? start.value : 0n
      const e = expr.end ? end.value : n
      // (some number may prove it, unless the end is known and is past any
      // length the array may have)
      const past = granted.level > 0 && expr.end !== null && this.reach(expr.end) === 0 && (end.max === null || end.max > this.lengthMost(pointee) + 1n)
      proven = fits(length) || (this.numbersReach(expr) && !past)
      const out = past ? e !== null : !this.numbersReach(expr) && e !== null && e > n
      if (s !== null && e !== null && (out || (!this.numbersReach(expr) && (s < 0n || s > e)))) {
        this.error(expr.span.start, `range ${s}..${e} is out of bounds for ${typeToString(objType)}`)
        proven = true // already reported; don't add a second error
      }
    } else {
      this.error(expr.span.start, `cannot take a range of ${typeToString(objType)}: use a slice or a pointer to an array of N elements, *[N]T`)
      return RECOVERY
    }
    // A refused bound (a type's name) has its error: whether the range fits
    // is not asked as well.
    if (refusedBound || [expr.start, expr.end].some((e) => e !== null && this.exprTypes.get(e) === RECOVERY)) return RECOVERY
    if (proven) this.endedAt.delete(expr.span.start)
    else this.noteEnded(expr, [ends[0] ?? [constantSum(0n)], ...(ends[1] ? [ends[1]] : []), length])
    return slice(elem, mutable, !proven)
  }

  // The number of elements in a range, when it's known at compile time.
  rangeLength(expr: AST.SliceExpr): bigint | null {
    const objType = unwrap(this.exprTypes.get(expr.object) ?? RECOVERY)
    const pointee = objType.kind === 'pointer' ? unwrap(objType.pointee) : null
    const size = pointee?.kind === 'array' && pointee.sizes?.length === 1 && typeof pointee.sizes[0] === 'number'
      ? BigInt(pointee.sizes[0]) : null
    const value = (e: AST.Expr | null, fallback: bigint | null): bigint | null => {
      if (!e) return fallback
      const c = this.evalComptimeExpr(e)
      return c?.kind === 'int' ? c.value : null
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
    const cell = dst.element
    const fill = (): void => {
      // 0 for a struct whose fields are numbers: the fix is its zero (#618)
      const zero = this.writtenZero(value) ? zeroLiteral(cell) : null
      if (zero && unwrap(cell).kind === 'tuple') {
        const shown = typeToString(cell)
        this.error(value.span.start, `fill value: cannot assign ${typeToString(this.inferExpr(value))} to ${shown}: a fill takes ${article(shown)} ${shown}, such as ${zero}`)
        return
      }
      this.receive(value, cell, 'fill value')
      if (this.countIsHeld(target, null)) this.countFits.add(target)
      this.fills.add(target)
    }
    const dstLen = granted.level > 0 ? null : this.rangeLength(target)
    // A range of a length known here is no more bytes than 32 bits count:
    // its bytes are what memory.copy and memory.fill are given.
    const width = byteSize(cell)
    if (dstLen !== null && width !== null && dstLen * BigInt(width) > 0xffffffffn) {
      this.error(target.span.start, `a range of ${dstLen} ${typeToString(cell)} is ${dstLen * BigInt(width)} bytes, more than memory holds`)
      return
    }
    const lengths = (srcLen: bigint | null): void => {
      if (this.countIsHeld(target, value)) this.countFits.add(target)
      if (dstLen === null || srcLen === null) {
        if (!this.sameLength(target, value)) this.lengthChecked.add(target)
      } else if (dstLen !== srcLen) {
        this.error(target.span.start, `cannot copy ${srcLen} elements into a range of ${dstLen}`)
      }
    }
    const valueType = unwrap(this.inferExpr(value))
    if (unresolved(cell)) return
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
        return
      }
      if (ptr.kind === 'array' && isValueArray(ptr)) {
        this.error(value.span.start, `a fill of ${t}'s rows takes a row, ${typeToString(cell)}, not a number: to fill each row, write for i in ${t}.len { ${t}[i][..] = ${n} }`)
        return
      }
      fill()
      return
    }
    // A register array that isn't itself an element supplies a copy.
    if (valueType.kind === 'array' && typeof valueType.sizes?.[0] === 'number' && !typeAssignable(cell, valueType)) {
      const held = array(cell, [valueType.sizes[0]])
      this.receive(value, held)
      lengths(BigInt(valueType.sizes[0]))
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
    if (!srcElem || typeAssignable(cell, valueType)) {
      // A value that is no array is said to be no element.
      fill()
      return
    }
    const source = pointeeArray(valueType)
    if (source && freshCells(value, this)) {
      this.meet(value, valueType, pointer(array(cell, source.sizes)))
    } else if (!unresolved(srcElem) && !typeEquals(unwrap(srcElem), unwrap(cell)) && !sameBytes(srcElem, cell)) {
      this.error(value.span.start, `cannot copy ${typeToString(valueType)} into a range of ${typeToString(cell)}`)
      return
    }
    // A range is checked where it is copied from, as the range copied into
    // is; any other optional slice or pointer is resolved first.
    if ((valueType.kind === 'slice' || valueType.kind === 'pointer') && isOptional(valueType) && ungrouped(value).kind !== 'SliceExpr') {
      this.error(value.span.start, `the source may be none: resolve it with ?? or if let first`)
      return
    }
    let srcLen: bigint | null = null
    const from = ungrouped(value)
    if (from.kind === 'SliceExpr') {
      srcLen = granted.level > 0 ? null : this.rangeLength(from)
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

  // The type of &items[i] for a slice or *[N]T: *T when the index is known to
  // be in range, otherwise ?*T (none when out of range, checked at runtime).
  // Returns null for other containers, which keep the usual rules.
  private addressOfIndex(expr: AST.IndexExpr): ResolvedType | null {
    // The element of a fixed array in memory is where it is there.
    const indexed = this.receiver(expr.object)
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
    const idx = this.evalComptimeExpr(expr.index)
    let proven = false
    if (size !== null) {
      if (idx && idx.kind === 'int') {
        if (this.outOf(expr, idx.value, arr as ArrayRT)) {
          this.error(expr.index.span.start, `index ${idx.value} out of bounds for ${typeToString(objType)}`)
          this.refusePart(expr)
        }
        proven = true
      } else {
        proven = this.indexInRange(expr, size)
      }
    }
    if (proven) this.proven.add(expr)
    else this.proven.delete(expr)
    return pointer(elem, mutable, !proven)
  }

  // Whether the constant an index is is past the end of an array. Where a
  // number decides the one or the other, it is where no number is right.
  private outOf(expr: AST.IndexExpr, at: bigint, array: ArrayRT): boolean {
    if (!this.numbersReach(expr)) return at < 0n || at >= BigInt(array.sizes?.[0] as number)
    return this.reach(expr.index) === 0 && (at < 0n || at >= this.lengthMost(array))
  }

  // The most elements an array may have, for any number
  private lengthMost(array: ArrayRT): bigint {
    return amountOf(array).most()
  }

  private indexInRange(expr: AST.IndexExpr, arraySize: number): boolean {
    // A name for a ranged integer proves what its range does
    const idxType = this.exprTypes.has(expr.index) ? unwrap(this.exprTypes.get(expr.index) as ResolvedType) : undefined
    if (idxType?.kind !== 'primitive') return false
    const limit = unsignedLimit(idxType)
    // Some number may prove any index with a range, and any that the numbers
    // reach. No length is past a plain u32, which no other number changes.
    if (limit !== null && this.numbersReach(expr)) return idxType.max !== undefined || limit <= 65536n
    if (idxType.max !== undefined) return idxType.max <= arraySize
    // A u8 or u16 can't exceed its width: a u8 always indexes a *[256]T.
    return limit !== null && limit <= 65536n && limit <= BigInt(arraySize)
  }

  // An index is an offset in 32-bit memory: an integer no wider than that.
  // A range's bounds are the same.
  private inferIndexValue(index: AST.Expr, what = 'an index'): ResolvedType {
    const type = this.inferExpr(index)
    const t = unwrap(type)
    if (t.kind === 'comptime_int') {
      this.defaultOperand(index, type, '32 bits')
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
    const length = container && pointeeArray(unwrap(container))?.sizes?.[0]
    this.error(target.index.span.start, container && unwrap(container).kind === 'slice'
      ? `writing to an element of a slice needs its index checked: use if let on its address (&s[i])`
      : `writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])${this.rangeHint(target.index, typeof length === 'number' ? BigInt(length) : undefined)}`)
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



  inferIndex(expr: AST.IndexExpr, layout?: Layout, object?: ResolvedType): ResolvedType {
    // if let and ?? resolve the index they are given, not one it is taken
    // from: in m[i][j] ?? 0 the row m[i] still has to be in range.
    const resolvable = this.insideIfLetCondition
    this.insideIfLetCondition = false
    this.proven.delete(expr)
    let indexed = object ?? this.receiver(expr.object, layout && { kind: 'projection', at: null, layout })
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

    const ways = '(as in xs[i] ?? v, or if let x = xs[i] { ... })'
    // An index that isn't known to be in range: the element is an optional
    // when it can be one, checked when it is read; otherwise if let or ??
    // has to resolve the index where it is taken.
    const unproven = (elem: ResolvedType, problem: string, why = '', bound?: bigint): ResolvedType => {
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
        this.unprovenElement.set(expr, elem)
        return optionalOf(elem)
      }
      if (unwrap(elem).kind === 'pointer' || unwrap(elem).kind === 'slice') {
        if (this.runTimeArgument === 0 && !unresolved(elem)) this.rangeError(expr.index, `${problem} requires 'if let' or '??'${why} ${ways}`, bound)
        return elem
      }
      if (this.writingTo === expr) this.unprovenWrite(expr)
      else if (!this.insideIfLetCondition && this.runTimeArgument === 0) {
        this.rangeError(expr.index, `${problem} requires 'if let' or '??'${why} ${ways}`, bound)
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
          this.error(expr.index.span.start, `dynamic index on value type ${typeToString(objType)} — use a pointer or slice for dynamic access`)
        } else if (this.outOf(expr, idx.value, objType)) {
          this.error(expr.index.span.start, `index ${idx.value} out of bounds for ${typeToString(objType)}`)
          this.refusePart(expr)
        } else if (expr.index.kind !== 'LiteralExpr') {
          // Codegen picks the element by the index's value, which only a
          // literal shows: v[1 + 1], v[(2)] and v[k] with a def the checker
          // resolves have theirs recorded.
          this.constants.set(expr.index, idx)
        }
        this.proven.add(expr)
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
          const idx = this.evalComptimeExpr(expr.index)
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
                this.error(expr.index.span.start, `index type ${typeToString(idxType)} may exceed ${shown} bounds (max index ${idxType.max - 1n} >= ${n}) — narrow the index range to fit, or use ${this.writingTo === expr ? 'if let on its address (&xs[i])' : "'??'"}${this.rangeHint(expr.index, BigInt(n))}`)
              } else {
                const bound = idxType?.kind === 'primitive' && idxType.max === undefined ? BigInt(n) : undefined
                return packed ? notOptional(`runtime index on ${shown}`) : unproven(elem, `runtime index on ${shown}`, '', bound)
              }
            }
          } else if (this.outOf(expr, idx.value, arrayType)) {
            this.error(expr.index.span.start, `index ${idx.value} out of bounds for ${shown}`)
            this.refusePart(expr)
          }
          this.proven.add(expr)
        } else if (framedArray(objType)) {
          return this.framedIndex(expr, objType)
        }
        return elem
      }
      // A *T points to one T: index 0 is that T, as .* is, and any other
      // index is past it, unchecked. A [*]T is the way to index past one.
      const one = this.evalComptimeExpr(expr.index)
      if (!(one?.kind === 'int' && (one.value === 0n || this.decided(expr.index)))) {
        this.error(expr.index.span.start, `cannot index ${typeToString(objType)} past its one element: read it with .*, or index a [*]${typeToString(objType.pointee)}`)
      }
      return objType.pointee
    }

    this.error(expr.span.start, `cannot index type ${typeToString(indexed)} — indexing requires an array, slice, or pointer type`)
    return RECOVERY
  }

  // if let and ?? on an index check it against a length: a many-pointer
  // ([*]T) and a pointer to one T have none, and their index is never
  // checked. The element itself may still be an optional, which is checked;
  // its address is none.
  private checksSomething(value: AST.Expr, what: string): void {
    const e = ungrouped(value)
    const address = e.kind === 'UnaryExpr' && e.op === '&'
    const expr = address ? ungrouped(e.operand) : e
    if (expr.kind !== 'IndexExpr') return
    const objType = this.exprTypes.get(expr.object)
    const u = objType && unwrap(objType)
    if (u?.kind !== 'pointer' || isOptional(u)) return
    const pointee = unwrap(u.pointee)
    if (pointee.kind === 'array' && pointee.sizes !== null) return
    const element = pointee.kind === 'array' ? pointee.element : pointee
    if (!address && isOptional(unwrap(element))) return
    this.error(expr.span.start, `${what} has nothing to check here: ${typeToString(u)} has no length, so its index is never checked — index it directly`)
  }

  inferCoalesce(expr: AST.CoalesceExpr): ResolvedType {
    // Infer the left expression — allow runtime indexing for primitive elements
    this.insideIfLetCondition = true
    const leftType = this.defaultOperand(expr.expr)
    this.insideIfLetCondition = false

    this.checksSomething(expr.expr, '??')
    // Determine the unwrapped type
    let elemType: ResolvedType
    if (leftType === RECOVERY) {
      // A refused value has its error already
      elemType = RECOVERY
    } else if (isOptional(leftType)) {
      elemType = unwrapOptional(leftType)
    } else if (ungrouped(expr.expr).kind === 'IndexExpr' || isPointerOrSlice(leftType)) {
      // An element is of its own type, whether its index is checked or not.
      // A plain pointer or slice always has a value, so how much is known of
      // the index it came from decides no program: the fallback is not used.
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
    // The value and the fallback keep the larger of their bounds, as
    // branches do: the fallback is given for the type without its ranges.
    const given = plainParts(elemType)
    const fallback = expr.fallback
    const join = () => {
      const said = this.errorsReported
      if (fallback.kind === 'CoalesceExpr') this.coalesceTargets.set(fallback, given)
      const type = this.inferExpr(fallback, unwrap(given))
      const joined = this.joinBounds(elemType, type, fallback)
      // A named struct says what its parts' ranges are, and the value is one
      // where the fallback is in them. Where it isn't, they join as the
      // struct it names, as branches do.
      this.receive(fallback, joined !== elemType && !holdsBrand(elemType) ? plainParts(joined, true) : given)
      // (A refused fallback gives no bound: it has its error)
      if (this.errorsReported === said) elemType = joined
    }
    if (target && constOf(elemType, target)) this.checkExpr(fallback, target)
    // A look (the type of an argument that decides a type parameter) knows
    // nothing yet of what the whole is given for: what is wrong with the
    // fallback is for the check of it that follows to say.
    else if (!target && this.looking > 0) this.attempt(join)
    else join()

    // Record element type for codegen
    this.types.set(typeKey(expr.span.start, 'CoalesceBinding'), elemType)

    return elemType
  }

  private tupleValues = new WeakMap<AST.Expr, ConstantPart[]>()

  inferTuple(expr: AST.TupleExpr, layout?: Layout): ResolvedType {
    const grouped = groupedExpr(expr)
    if (grouped) return this.inferExpr(grouped, layout)
    const fields: ResolvedField[] = []
    for (const [i, arg] of expr.elements.entries()) {
      // Shorthand: (x:) means use variable x
      const value = argValue(arg)
      const argType = value ? this.inferExpr(value, fieldLayout(layout, arg.name, i)) : VOID
      // A literal not given for a struct makes its own: a name it gives is
      // the field's declaration.
      fields.push(arg.name ? this.declaredFieldAt(arg.name, argType, arg.span.start) : field(null, argType))
    }
    // A constant tuple can supply a def just like a scalar. Keep its parts
    // in source order. Any unknown part means the whole tuple must run.
    const parts = expr.elements.map(arg => {
      const value = argValue(arg)
      return value && (this.tupleValues.get(ungrouped(value)) ?? this.storedValue(value))
    })
    if (parts.every(v => v !== null)) this.tupleValues.set(expr, parts)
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

  // A declared layout can give none its optional type.
  inferArray(expr: AST.ArrayExpr, layout?: Layout): ResolvedType {
    if (expr.elements.length === 0) return array({ kind: 'comptime_int', values: [] }, [0])

    // Infer element types and unify. A none among them takes the type the
    // others settle on: [none, p] is a [2]?*u8 for p: ?*u8.
    const nones = layout ? [] : expr.elements.filter(isNoneLiteral)
    const elements = nones.length > 0 && nones.length < expr.elements.length ? expr.elements.filter((e) => !isNoneLiteral(e)) : expr.elements
    const element = elementLayout(layout)
    const members = elements.map(e => this.inferExpr(e, element))
    const type = this.arrayOf(elements, members, expr.elements.length, element, layout)
    if (elements !== expr.elements) for (const none of nones) this.meetNone(ungrouped(none), type.element, '')
    return type
  }

  private arrayOf(elements: AST.Expr[], members: ResolvedType[], count: number, layout?: Layout, container?: Layout): ArrayRT {
    // Each literal meets the element type here. A declared layout still
    // supplies the order of struct fields and the type of none.
    const type = this.agree(members, true, elements, layout)
    if (!type) {
      // A memory initializer may spread strings and rows, or supply a
      // slice as (ptr, len). checkDataLiteralParts checks each part against
      // that layout. A register projection supplies no such storage.
      if (container && container.kind !== 'projection' && (this.layingOut || wantsAddress(container)) && layout && layout.kind !== 'projection') {
        return array(layout, [count])
      }
      this.elementMismatch(elements, members)
      return array(RECOVERY, [count])
    }
    if (type !== RECOVERY) {
      const peer = isInteger(type) ? elements[members.findIndex(t => typeEquals(stripMax(t), type))] : undefined
      const hint = peer ? `array elements must agree (widen ${exprText(peer) ?? 'the other element'} or give this element a type): ` : ''
      const covering = container && (container.kind === 'pointer' || container.kind === 'slice') && container.mutable
      if (covering) this.mutLiterals++
      const before = this.errorsReported
      for (const [i, element] of elements.entries()) {
        // The containing data literal lays its rows and strings out
        // together, including any framing. Don't allocate them separately.
        if (this.layingOut && wantsAddress(type) && this.isDataLiteralExpr(ungrouped(element))) continue
        const own = members[i]
        const said = this.errorsReported
        this.joinSet(element, own, type, own.kind === 'comptime_int' ? hint : '')
        if (this.errorsReported > said) this.exprTypes.set(element, RECOVERY)
      }
      if (covering) this.mutLiterals--
      // An element refused for the type of the others refuses the whole
      if (this.errorsReported > before) return array(RECOVERY, [count])
    }
    return array(type, [count])
  }

  // A member of a set meets the type they agree on. That is no destination:
  // what it lays out can still meet what the set does.
  private joinSet(expr: AST.Expr, own: ResolvedType, type: ResolvedType, prefix = ''): void {
    this.agreeing++
    try {
      this.meet(expr, own, type, prefix)
    } finally {
      this.agreeing--
    }
  }

  // Each member meets the agreed type where it stands. A literal supplies its
  // fields by name and its rows by element, as at any declared type.
  private meet(expr: AST.Expr, own: ResolvedType, type: ResolvedType, prefix = '', exact = false): void {
    if (type === RECOVERY || onlyConstants(type) || (own === RECOVERY && !isNoneLiteral(expr))) return
    const to = unwrap(type)
    if ((to.kind === 'pointer' || to.kind === 'slice') && !isConcreteType(to)) return
    if ((wantsAddress(to) && !typeEquals(own, type)) || (to.kind === 'array' && !isValueArray(to))) {
      this.receive(expr, type, prefix ? prefix.slice(0, -2) : undefined)
    } else this.coerce(expr, own, type, prefix, exact)
  }

  private elementMismatch(elements: AST.Expr[], types: ResolvedType[]): void {
    const shapes = types.map(unwrap)
    const rows = shapes.every(t => t.kind === 'array')
    const tuples = shapes.every(t => t.kind === 'tuple')
    if (rows) {
      const lengths = shapes.map(t => t.sizes?.[0])
      const i = lengths.findIndex(n => !sameLength(n, lengths[0]))
      if (i >= 0) {
        const cell = unwrap(this.defaultType(shapes[0].element))
        const data = cell.kind === 'primitive' ? `, data rows: *[${elements.length}][]${typeToString(cell)} = ...` : ' with data'
        this.error(elements[i].span.start, `rows of different lengths: this one has ${lengths[i]} elements and the first ${lengths[0]}; give the rows one length, or lay them out as slices${data}`)
        return
      }
    }
    const fix = rows || tuples ? 'give the array its type' : 'cast one explicitly'
    this.error(elements[0].span.start, `elements have different types: ${mismatch(types, fix)}`)
  }

  inferRepeat(expr: AST.RepeatExpr, layout?: Layout): ResolvedType {
    // A sample cannot decide whether the value runs. It can read, assign
    // or exit, so leave this function's flow to its actual instances.
    if (this.currentInstance?.probe && sampledLook && this.frame) {
      const count = ungrouped(expr.count)
      if (count.kind !== 'LiteralExpr' || count.param) this.frame.sampledRepeat = true
    }
    // [value; count] - repeat value count times
    const element = elementLayout(layout)
    const valueType = this.inferExpr(expr.value, element)
    const before = this.errorsReported
    this.inferExpr(expr.count) // Type check the count expression

    // Count should be a compile-time integer; a refused one has its error
    const countValue = this.exactly(expr.count)
    if (!countValue || countValue.kind !== 'int') {
      const none = this.noNumber(expr.count)
      if (none) this.error(expr.count.span.start, noNumberText('repeat count', none))
      else if (!this.refusedValue(expr.count)) this.error(expr.count.span.start, 'repeat count must be a compile-time integer')
      return RECOVERY
    }
    // (nor is anything said of the number a refused one would be)
    if (this.errorsReported > before) return RECOVERY

    let count = Number(countValue.value)
    if (count < 0 && granted.level === 0) {
      this.error(expr.count.span.start, 'repeat count cannot be negative')
      return array(valueType, [0])
    }
    // As many elements and bytes as any array has, at most
    const tooLong = lengthProblem(countValue.value)
    const bytes = tooLong === null && isConcreteType(valueType) ? byteSize(array(valueType, [count])) : null
    if (tooLong || (bytes !== null && bytes > MAX_ARRAY_BYTES)) {
      if (granted.level === 0) {
        this.error(expr.count.span.start, tooLong ?? arrayTooLarge(array(valueType, [count]), bytes as number))
        return RECOVERY
      }
      count = 1
    }
    // A count written as a constant expression ([0; k], [0; 2 * 8]) is laid
    // out and compiled as its value.
    this.constants.set(expr.count, countValue)

    return this.arrayOf([expr.value], [valueType], count, element, layout)
  }

  // The completing branches of an if agree on its type. A branch that always exits has no say, and if
  // any other branch has no value, neither has the expression. Branches that
  // don't agree are an error where the value is used; in a statement they
  // just leave the expression without one.
  private unifyBranches(branches: Branch[], written?: Layout): ResolvedType {
    const layout = written?.kind === 'tuple' ? written : undefined
    const valued = branches.filter(b => !bodyTerminates(b.body, this))
    if (valued.length === 0 || valued.some(b => b.type.kind === 'void')) return VOID
    const types = valued.map(b => b.type)
    const type = this.agree(types, false, valued.map(b => bodyValue(b.body) ?? undefined), written)
    if (!type) {
      // A struct, a tuple or an array can't be cast: the fix is to say what
      // the value is.
      const uncast = (t: ResolvedType) => ['tuple', 'array', 'slice'].includes(unwrap(t).kind) || !!pointeeArray(t)
      const shown = (t: ResolvedType) => typeToString(t.kind === 'pointer' ? this.defaultType(t) : t)
      const issue = types.some(uncast)
        ? `${typeNames(types.map(shown))}: give the value its type, as in let v: T = ..., and each branch is checked against T`
        : mismatch(types, 'cast one explicitly')
      this.error((bodyValue(valued[0].body) ?? valued[0].body).span.start, `branches have different types: ${issue}`)
      // Refused: what it is used for says nothing more.
      return RECOVERY
    }
    const before = this.errorsReported
    for (const b of valued) {
      const value = bodyValue(b.body)
      if (!value) continue
      const source = unwrap(b.type)
      const ordered = layout && this.resultsInOrder && type.kind === 'tuple' && source.kind === 'tuple' && !namedLiteral(value)
      this.joinSet(value, b.type, ordered ? tuple(type.fields.map((f, i) => ({ ...f, name: source.fields[i].name }))) : type)
    }
    // A branch refused for the type of the others refuses the whole.
    return this.errorsReported > before ? RECOVERY : type
  }

  // Suggest a cast of the integer operand, whichever side it was written on.
  private integerAtFloat(expr: AST.Expr, integer: ResolvedType, float: ResolvedType, prefix = '', destination?: Layout): void {
    const literal = float.kind === 'comptime_float'
    // Only the suggestion looks at the destination. A concrete float
    // already determines the width, even in a wider destination.
    const target = literal ? (floatDestination(destination)?.name ?? 'f64') : typeToString(float)
    const problem = literal
      ? `float literal ${typeToString(float, { compact: true })} meets ${typeToString(integer)}`
      : 'an integer never becomes a float implicitly'
    // A cast binds tighter than a prefix operator. In parentheses a bare
    // name followed by ':' would name a field instead of annotating it.
    let operand = this.textOf(expr)
    if (!operand || operand.length > 40 || operand.includes('\n')) {
      operand = 'a cast, as in x'
    } else if (expr.kind === 'AnnotationExpr') {
      operand = `(${operand.replace(/^([a-z_]\w*)(\s*:)/, '($1)$2')})`
    } else if (['BinaryExpr', 'UnaryExpr', 'CastExpr', 'IfExpr'].includes(expr.kind)) {
      operand = `(${operand})`
    }
    const fix = (byteSize(integer) ?? 0) > 8 ? 'cast through u64 if the value fits' : `write ${operand} to ${target}`
    this.error(expr.span.start, `${prefix}${problem}: ${fix}`)
  }

  // Concrete operands agree on one of their types. What a member may still
  // become is asked of the expressions that produce it (producers), so a
  // literal agrees alike written directly, at the end of a branch or inside
  // another literal. `elements` says the members are an array's elements;
  // what is inside a literal of any other set is a 'part'. An operator's
  // operands take no bounds (`joined`): it computes in the plain type, and
  // asking for them at each step of a chain would walk the chain each time.
  private agree(all: ResolvedType[], elements: boolean | 'part' = false, sites: (AST.Expr | undefined)[] = [], written?: Layout, joined = true): ResolvedType | null {
    // The empty set contributes no constraint, even on the element kind.
    const empty = (t: ResolvedType) => isLiteralType(t) && !t.values.length
    if (all.length && all.every(empty)) return all[0]
    if (all.some(empty)) {
      sites = sites.filter((_, i) => !empty(all[i]))
      all = all.filter(t => !empty(t))
    }
    // Nor does a refused value, also one inside a literal whose other parts
    // gave it their type: `&(n + 0)` in the row `[&(n + 0), &2]`.
    const refused = (i: number) => {
      const site = sites[i]
      return unresolved(all[i]) || (!!site && !isNoneLiteral(site) && this.exprTypes.get(site) === RECOVERY)
    }
    const types = all.filter((_, i) => !refused(i))
    if (types.length !== all.length) sites = sites.filter((_, i) => !refused(i))
    if (!types.length) return RECOVERY
    if (types.length < all.length && types.every(onlyConstants)) {
      const shape = refusedShape(types)
      if (shape) return shape
    }
    if (types.every(isLiteralType)) {
      if (this.mixedLiterals(types, sites)) return RECOVERY
      return this.literalSet(types.flatMap<LiteralValue>(t => t.values), sites[0]?.span.start, types)
    }
    // Unwrapping the members to agree on fields would erase their function arguments.
    let brand: string | undefined
    for (const t of types) {
      const key = brandOf(t)?.key
      if (brand !== undefined && key !== undefined && key !== brand) return null
      brand ??= key
    }
    const shapes = types.map(unwrap)
    // Where a number decides whether the rows of a literal are as long as each
    // other, it decides whether they are slices (below): granted, they may be
    const rows = shapes.map(rowOf)
    const undecided = granted.level > 0 && !!elements && rows.every(row => row?.length !== undefined)
      && types.some(t => t !== types[0]) && sites.some(site => !site || this.reach(site) > 0)
    // (constants of one type have their own bounds, in a literal's parts too)
    if (!undecided && types.every(t => isConcreteType(t) && typeEquals(t, types[0]))) {
      const inPlace = (site?: AST.Expr) => !!site && producers(site, this).some(e => ['TupleExpr', 'ArrayExpr', 'RepeatExpr'].includes(e.kind))
      const bounded = unsignedLimit(types[0]) !== null || (!wantsAddress(types[0]) && sites.some(inPlace))
      if (!joined || types[0].kind === 'named' || !bounded) return types[0]
    }
    if (written && written.kind !== 'projection' && wantsAddress(written) && shapes.every(t => wantsAddress(t) || t.kind === 'array')) return written
    const within = elements || 'part'
    const agreeElements = (rows: { element: ResolvedType }[], sources: (i: number) => (AST.Expr | undefined)[]) => {
      const parts = rows.flatMap((row, i) => sources(i).flatMap(site => elementSites(site, this)).map(site => ({ type: row.element, site })))
      return this.agree(parts.map(p => p.type), within, parts.map(p => p.site), elementLayout(written))
    }
    if (shapes.every(t => t.kind === 'array') && shapes.every(t => isValueArray(t) && sameLength(t.sizes?.[0], shapes[0].sizes?.[0]))) {
      const inner = agreeElements(shapes, i => [sites[i]])
      return inner && array(inner, shapes[0].sizes)
    }
    // Tuple literals meet field by field. A refused field contributes
    // nothing to its own column and leaves the other fields in place.
    if (shapes.every(t => t.kind === 'tuple')) {
      const literals = sites.map(site => tupleLiterals(site, this))
      const byName = literals.map(of => !!of?.every(namedLiteral))
      // Names drop where a struct meets a value of an unnamed tuple type of
      // its parts (#624). A tuple literal is no such value: it takes the
      // struct's fields by position.
      if (!(written?.kind === 'tuple' && written.fields.some(f => f.name))
        && shapes.some((t, i) => isConcreteType(t) && t.fields.length && t.fields.every(f => f.name === null)
          && !literals[i])) {
        for (const [i, t] of shapes.entries()) shapes[i] = { ...t, fields: t.fields.map(f => ({ ...f, name: null })) }
      }
      // A written layout or a concrete struct supplies field order.
      // Without one the names must already agree at every position.
      const concrete = shapes.filter((t, i) => isConcreteType(t) && t.fields.some(f => f.name) && !byName[i])
      const inline = shapes.filter(t => isConcreteType(t) && t.fields.some(f => f.name))
      const providers = concrete.length ? concrete : inline
      const struct = written?.kind === 'tuple' && written.fields.some(f => f.name) ? written : undefined
      const fixed = struct ?? providers[0] ?? (written?.kind === 'tuple' ? written : undefined)
      if (fixed && !struct && providers.some(t => t.fields.some((f, i) => f.name !== fixed.fields[i]?.name))) return null
      const layout = fixed ?? shapes[0]
      if (!shapes.every(t => t.fields.length === layout.fields.length)) return null
      const fields: ResolvedField[] = []
      for (const [i, f] of layout.fields.entries()) {
        const column = shapes.map((t, j) => {
          const field = t.fields[i]
          if (!fixed || !f.name) return field.name === f.name ? field : undefined
          if (!byName[j] && (written?.kind === 'tuple' || literals[j])) return field
          if (byName[j] || !isConcreteType(t)) return fieldNamed(t.fields, f.name)
          return field.name === f.name ? field : undefined
        })
        if (!column.every(f => f !== undefined)) return null
        const parts = column.flatMap((field, j) => fieldSites(sites[j], shapes[j], field, this).map(site => ({ type: field.type, site })))
        const type = this.agree(parts.map(p => p.type), within, parts.map(p => p.site), fieldLayout(written, f.name, i))
        if (!type) return null
        fields.push({ ...f, type })
      }
      return tuple(fields, layout.extern)
    }
    // Fresh cells agree by their contents. Memory that exists already
    // supplies its layout to any fresh cells in the same set.
    const cells = types.map((t, i) => wantsAddress(t) ? freshCells(sites[i], this) : undefined)
    const fresh = cells.every(Boolean)
    // Arrays of different lengths inside a literal are slices, and rows that
    // are slices already stay so, beside arrays that exist too. Rows that
    // exist fix the element type.
    const sliced = shapes.some(t => t.kind === 'slice')
    const exist = shapes.filter((_, i) => !cells[i])
    const beside = exist.length < shapes.length && exist.some(t => t.kind === 'pointer') && !exist.some(isOptional)
    if (rows.every(row => row !== null) && (sliced ? fresh || beside : undecided || (elements && rows.some(row => row.length !== rows[0].length)))) {
      const fixed = rows.filter((_, i) => !cells[i])
      if (fixed.some(row => !typeEquals(row.element, fixed[0].element))) return null
      const agreed = fixed[0]?.element ?? agreeElements(rows, i => cells[i] ?? [])
      if (!agreed || agreed === RECOVERY) return agreed
      const element = fixed[0] ? agreed : plainParts(agreed)
      const mutable = shapes.every(t => (t.kind === 'pointer' || t.kind === 'slice') && !!t.mutable)
      if (undecided) return { ...pointer(array(element, [rows[0].length as number]), mutable), maybeSlice: true }
      return slice(element, mutable)
    }
    if (fresh && shapes.every(t => t.kind === 'pointer')) {
      const parts = cells.flatMap((group, i) => (group ?? []).map(site => ({ type: shapes[i].pointee, site })))
      const common = this.agree(parts.map(p => p.type), elements, parts.map(p => p.site))
      return common && pointer(plainParts(common))
    }
    const addresses = types.filter((t, i) => wantsAddress(t) && !cells[i])
    if (addresses.length && addresses.length < types.length && types.every((t, i) =>
      wantsAddress(t) || (t.kind === 'array' && sites[i] && writtenMut(sites[i])))) {
      return this.agree(addresses, elements)
    }
    const whole = types.filter(t => !holdsRefused(t))
    if (whole.length > 0 && whole.length < types.length) {
      const type = this.agree(whole, elements)
      return type && types.every(t => typeAssignable(type, fillRefused(t, type))) ? type : null
    }
    const concrete = types.filter(t => !isLiteralType(t))
    if (concrete.length !== types.length && !concrete.every(t => isNumeric(t) || t.kind === 'param')) return null
    const integer = types.findIndex(isInteger)
    const site = sites[integer]
    if (site) {
      // Memory literals check each leaf against its storage type separately.
      const float = shapes.find(isFloat) ?? (elements && this.layingOut ? undefined : types.find(t => t.kind === 'comptime_float'))
      if (float) {
        this.integerAtFloat(site, types[integer], float, '', written)
        return RECOVERY
      }
    }
    // They agree on a type by widening, whatever their ranges: a u8 and a
    // u16#200 agree on u16, as their sum does. The values keep the larger of
    // their bounds in it (Ranged Integers), so that is a u16#256.
    const literals = types.filter(isLiteralType)
    const holdsAll = (t: ResolvedType) => concrete.every(other => typeAssignable(t, other) && typeAssignable(stripMax(t), stripMax(other)))
    const fitsLiterals = (t: ResolvedType) => {
      const p = unwrap(t)
      return p.kind !== 'primitive' || literals.every(l => literalFits(l, p))
    }
    const bases = concrete.map((t) => plainParts(t))
    const agreed = [...concrete, ...bases].find(t => holdsAll(t) && fitsLiterals(t))
    const common = (joined ? this.withBounds(agreed, types, sites) : agreed)
      ?? bases.find(holdsAll)
    if (!common && elements === true && types.every(t => isNumeric(t) || isLiteralType(t))) {
      this.error(sites[0]?.span.start ?? 0, `elements have different types: ${mismatch(types)}`)
      return RECOVERY
    }
    return common ?? null
  }

  // The type that numbers agree on, with the largest of their bounds. Where
  // that is all of the type, it is the type.
  private withBounds(type: ResolvedType | undefined, members: ResolvedType[], sites: (AST.Expr | undefined)[]): ResolvedType | undefined {
    const plain = type && unwrap(type)
    const width = plain && unsignedLimit(plain)
    if (!width || plain.kind !== 'primitive') return type
    let most = 0n
    for (const [i, member] of members.entries()) {
      const bound = this.boundOf(member, sites[i])
      if (bound === null) return type
      // (granted, the type agreed on may have a range all the same)
      if (bound >= width) return plain.max === undefined ? type : stripMax(type)
      if (bound > most) most = bound
    }
    // (a bound a number decides is only one it may be, not that of `type`)
    const decided = sites.some((site) => site && this.decided(site))
    return most === 0n || (most === plain.max && !decided) ? type : primitive(plain.name, most)
  }

  // The type of a value of type `type`, with the bounds that hold for `other`
  // too, a value given for the same type without its ranges.
  private joinBounds(type: ResolvedType, other: ResolvedType, site?: AST.Expr): ResolvedType {
    const own = unwrap(type)
    const given = unwrap(other)
    if (own.kind === 'primitive' && own.max !== undefined) {
      const joined = this.withBounds(stripMax(type), [type, other], [undefined, site]) as ResolvedType
      return typeEquals(joined, type) && !(site && this.decided(site)) ? type : joined
    }
    // (a named type whose parts all keep their ranges is still that type)
    if (own.kind === 'tuple' && given.kind === 'tuple') {
      const fields = own.fields.map((f, i) => {
        const part = (f.name === null ? undefined : fieldNamed(given.fields, f.name)) ?? given.fields[i]
        return { ...f, type: part ? fieldSites(site, given, part, this).reduce((t, value) => this.joinBounds(t, part.type, value), f.type) : plainParts(f.type) }
      })
      return fields.every((f, i) => f.type === own.fields[i].type) ? type : tuple(fields, own.extern)
    }
    if (own.kind === 'array' && isValueArray(own)) {
      if (given.kind !== 'array') return plainParts(type)
      const element = elementSites(site, this).reduce((t, part) => this.joinBounds(t, given.element, part), own.element)
      return element === own.element ? type : array(element, own.sizes)
    }
    return type
  }

  // What a value is known to be below: its range, a constant's value and one
  // more, or all that its type holds. Null for what is not unsigned.
  private boundOf(type: ResolvedType, site?: AST.Expr): bigint | null {
    const own = unwrap(type)
    if (own.kind === 'comptime_int') {
      return own.values.reduce<bigint | null>((most, v) => (most === null || v < 0n ? null : v >= most ? v + 1n : most), 0n)
    }
    const width = unsignedLimit(own)
    if (width === null || own.kind !== 'primitive') return null
    const value = site && this.rangeValue(site)
    return value?.kind === 'int' && value.value >= 0n ? this.rangeBound(value.value + 1n, width, !!site && this.decided(site)) : own.max ?? width
  }

  // An if, its elif branches and its else: the branches are tried in order,
  // each by a condition or, in an `if let` or `elif let`, by a value that
  // may have none (ifLetArm). A condition narrows in its own branch, and in
  // the later branches where it is false (Ranged Integers); the value of an
  // `if let` or `elif let` is no condition, and narrows nothing.
  private checkIfChain(expr: AST.IfExpr, layout?: Layout, parent?: Choice): ResolvedType | null {
    const valueUsed = !this.statementExprs.has(expr)
    const choice: Choice = { branches: [], nodes: [] }
    const { branches, nodes } = choice
    const arms = [expr, ...expr.elifs]
    this.exitingCondition.delete(expr)
    const branch = (body: AST.Block, i?: number) => {
      // Check the condition before asking about flow, so repeats and
      // exhaustive matches in it are known. Still check unreachable code.
      if (i !== undefined && !this.exitingCondition.has(expr) && exprTerminates(arms[i].condition, this)) {
        this.exitingCondition.set(expr, i)
      }
      if (this.exitingCondition.has(expr)) {
        this.checkBlock(body, false)
        return
      }
      const type = this.checkBlock(body, valueUsed, layout, choice)
      if (type) branches.push({ body, type })
    }
    let bound = true
    // The conditions before a branch, false where it runs, and what of the
    // branches before it has run by then: their conditions, and the bindings
    // and values of an `if let` or `elif let`. A narrowing holds in a branch
    // where nothing that runs from its condition on assigns the variable: a
    // write in the branch, or a call of a nested function that writes it in
    // the branch, in its condition or binding, or in a condition or value
    // before it (N18).
    const seen = new Bounds()
    const ran: unknown[] = []
    for (const [i, arm] of arms.entries()) {
      const region = [...ran, arm.pattern, arm.condition, arm.thenBranch]
      this.withNarrowing(seen, region, expr.span.start, () => {
        if (arm.pattern) {
          bound = this.ifLetArm(arm, () => branch(arm.thenBranch, i)) && bound
          return
        }
        this.checkCondition(arm.condition)
        this.withNarrowing(this.boundsFrom(arm.condition, true), region, expr.span.start, () => branch(arm.thenBranch, i))
      })
      if (!arm.pattern) this.boundsFrom(arm.condition, false, seen)
      // (one that writes nothing ends nothing)
      if (arm.pattern || mayWrite(arm.condition)) ran.push(arm.pattern, arm.condition)
    }
    const else_ = expr.else_
    if (else_) this.withNarrowing(seen, [...ran, else_], expr.span.start, () => branch(else_))
    // A chain of if lets that takes every variant of an enum apart always
    // runs one of its branches, as an if with an else does
    const chain = bound ? this.variantChain(expr) : null
    for (const p of chain?.again ?? []) this.warn(p.span.start, `'${p.type}' is taken by an earlier branch: this one never runs`)
    if (!else_ && chain && chain.missing.length === 0) this.exhaustive.add(expr)
    // One that misses some, used as a value, says which: it has no value
    // where none of its branches runs.
    const valueless = (t: ResolvedType | undefined) => !t || t.kind === 'void' || (t.kind === 'tuple' && t.fields.length === 0)
    const gives = branches.some(b => !valueless(b.type))
    const missingValue = !else_ && chain && chain.missing.length > 0 && valueUsed && gives && !(layout && layout.kind !== 'projection' && isUnit(layout))
    if (missingValue && chain) {
      const missing = chain.missing.map((name) => `'${name}'`).join(', ')
      this.error(expr.span.start, `this if has a value only where one of its branches runs, and it takes no ${missing}: add an elif let for ${chain.missing.length === 1 ? 'it' : 'each'}, or an else`)
    }
    if (!valueUsed) return VOID
    // A nested tail and an elif contribute to one set. Wait until all its
    // members are known before committing any literal to a representation.
    const complete = bound && (else_ || this.exhaustive.has(expr))
    if (parent && complete && !exprTerminates(expr, this)) {
      parent.branches.push(...branches)
      parent.nodes.push(...nodes)
      return null
    }
    const result = complete || missingValue ? this.unifyBranches(branches, layout) : VOID
    for (const node of nodes) this.exprTypes.set(node, result)
    if (result.kind === 'void') {
      for (const { body, type } of branches) {
        const tail = bodyValue(body)
        if (tail && !bodyTerminates(body, this)) this.defaultOperand(tail, type)
      }
    }
    return result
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
    const condType = this.defaultOperand(arm.condition)
    this.insideIfLetCondition = false

    this.checksSomething(arm.condition, 'if let')
    // Determine the unwrapped type
    let elemType: ResolvedType
    if (condType === RECOVERY) {
      // A refused value has its error already
      elemType = RECOVERY
    } else if (isOptional(condType)) {
      elemType = unwrapOptional(condType)
    } else if (ungrouped(arm.condition).kind === 'IndexExpr' || isPointerOrSlice(condType)) {
      // (as in inferCoalesce: a plain pointer or slice is always bound)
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

  private checkBlock(body: AST.Block, valueUsed: boolean, layout?: Layout, choice?: Choice): ResolvedType | null {
    return this.inBlock(body.stmts, () => {
      let result: ResolvedType | null = VOID
      this.walkStatements(body.stmts, (stmt, last) => {
        const used = last && valueUsed && !blockTerminates(body.stmts.slice(0, -1), this)
        if (!used || stmt.kind !== 'ExpressionStmt' || this.isUnreachable(stmt)) return this.checkStmt(stmt, used)
        const tail = stmt.expr
        const nested = ungrouped(tail)
        if (choice && nested.kind === 'IfExpr') {
          this.markStatement(tail, false)
          result = this.checkIfChain(nested, layout, choice)
          for (let node: AST.Expr | null = tail; node; node = groupedExpr(node)) {
            if (result) this.exprTypes.set(node, result)
            else choice.nodes.push(node)
          }
        } else {
          if (layout) {
            this.markStatement(tail, false)
            this.inferExpr(tail, layout)
          } else this.checkStmt(stmt, true)
          result = this.exprTypes.get(tail) ?? VOID
        }
        if (result && exprTerminates(tail, this)) this.defaultOperand(tail, result)
      })
      return result
    })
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
      const j = fieldIndex(fields, part.field)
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
    if (!inTypeOrder(others).includes(p)) return `the type of comptime parameter '${name}' needs its own number`
    return null
  }

  // The type parameter to write for one declared otherwise: its own name,
  // in upper case, and class. Nothing where that name is another's.
  private typeParamHint(param: AST.Field, params: readonly AST.Field[]): string {
    const written = param.ident as string
    const name = /^[A-Z]/.test(written) ? written : written.replace(/(^|_+)([a-z0-9])/g, (_, __, c: string) => c.toUpperCase())
    if (params.some((p) => p !== param && p.ident === name) || this.isTypeName(name) || this.variantNames.has(name)) return ''
    return `: write 'comptime ${name}: ${declaredClass(param) ?? 'type'}'`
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
        if (problem) {
          reject(at, problem)
        } else if (isValueParam(p)) {
          continue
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
        reject(at, `a parameter of type 'type' must be comptime${this.typeParamHint(p, params)}`)
      } else if (!/^[A-Z]/.test(p.ident)) {
        reject(at, `a type parameter's name starts with an upper-case letter${this.typeParamHint(p, params)}`)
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
      const value = inCopy ?? this.evalComptimeArg(name, p, a.funcArg, a.place.replace(/ of '.*'$/, ''), () => owner.resolveParam(p, params, bound))
      if (value?.kind !== 'func') return null
      // (in a look at a generic's body, its function parameter stands for one)
      if (value.shown && !sampling.on) {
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
      if (this.signatureChecks) this.signatureChecks.push({ at: a.funcArg.span.start, wanted, given: value.type, message, applied: [...this.applyStack] })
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
    // The numbers and types so far, which the type of another may name
    const bound = new Map<string, ResolvedType>()
    for (const param of inTypeOrder(params)) {
      const i = params.indexOf(param)
      const arg = type.args[i]
      const place = `argument ${i + 1} of '${type.name}'`
      // A function, found once the types it is checked against are known
      if (isTypeFuncFunc(param)) {
        if (arg.kind === 'ValueArg') args[i] = { funcArg: arg.value, place }
        else {
          this.error(arg.span.start, `${place} must be the name of a function: ${param.ident} is a comptime function parameter`)
          ok = false
        }
        continue
      }
      if (!isTypeParam(param)) {
        const value = this.typeFuncValue(arg, param, () => owner.resolveParam(param, params, bound), place)
        if (value === null) ok = false
        else {
          args[i] = value
          bound.set(param.ident as string, comptimeInt(value))
        }
        continue
      }
      if (arg.kind === 'ValueArg') {
        // A name of a value or a number, where a type is wanted
        this.error(arg.span.start, `${place} must be a type: ${param.ident} is a type parameter`)
        ok = false
        continue
      }
      const given = this.resolveType(arg)
      args[i] = given
      bound.set(param.ident as string, given)
    }
    return ok ? args : null
  }

  // The number given to a value parameter of a generic type: a compile-time
  // constant that the parameter's type holds.
  private typeFuncValue(arg: AST.Type | AST.ValueArg, param: AST.Field, declared: () => ResolvedType, place: string): bigint | null {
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
    // It is a number in a type, so it is computed as a length is (exactly)
    const typed = this.constantArgument(arg.value)
    const exact = this.exactly(arg.value)
    const none = exact ? null : this.noNumber(arg.value)
    if (none) return fail(noNumberText(place, none))
    const value = exact ?? typed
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
    const wanted = declared()
    if (value.kind !== 'int') return fail(`${place}: cannot assign ${value.kind === 'float' ? `float(${value.value})` : value.kind === 'bool' ? 'bool' : 'a value'} to ${typeToString(wanted)}`)
    // Checked as the argument of a generic function's value parameter is: a
    // typed constant by its type (4:u32 and sizeof(u64) are no u8), an
    // untyped one by its value, and given as its type holds it.
    // The number it is has to fit the parameter's range, not the one its own
    // type makes of it where that wraps.
    const before = this.errorsReported
    const fits = typeAssignable(wanted, comptimeInt(value.value))
    this.checkExpr(arg.value, fits ? stripMax(wanted) : wanted, place)
    if (this.errorsReported > before) return null
    if (fits) return value.value
    if (granted.level === 0) return fail(`${place}: cannot assign int(${value.value}) to ${typeToString(wanted)}`)
    const held = constantIn(typed ?? value, wanted)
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
    const vague = args.findIndex((a) => typeof a !== 'bigint' && !isBrandFunc(a) && !isConcreteType(a))
    if (vague >= 0) {
      this.error(type.args[vague].span.start, `type argument ${params[vague].ident} of '${name}' must be a concrete type`)
      return RECOVERY
    }
    for (const [i, p] of params.entries()) {
      const a = args[i]
      // (a type declared further down is checked once it is: a generic
      // type's body does nothing with its parameter but hold it)
      if (typeof a !== 'bigint' && !isBrandFunc(a) && isTypeParam(p) && unwrap(a).kind === 'forward_ref' && this.classChecks) {
        this.classChecks.push({ at: type.args[i]?.span.start ?? at, callee: name, param: p, type: a, applied: [...this.applyStack] })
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
    // (In the check of a generic's body, also by what its numbers may be: the
    // 8 that stands for n is not the 8 of a Ring(8).)
    const numbers = `${args.map((a) => (typeof a === 'bigint' ? String(a) : isBrandFunc(a) ? brandKeyOf(a) : canonicalKey(a))).join('|')} ${shown}`
    let may = granted.level === 0 ? [] : type.args.map((a) => (a.kind === 'ValueArg' ? this.amountIn(a.value) : null))
    const keyed = () => numbers + may.map((a) => (a ? `~${a.key}` : '')).join('')
    let key = keyed()
    // A body that applies its type to a number computed from its own, L(n % 8)
    // in L(n), comes back to the same number, but to another amount each time.
    // There it may be any, which is one, and the type ends where its numbers do.
    if (may.length > 0 && !typefunc.applying?.has(key) && [...(typefunc.applying?.keys() ?? [])].some((k) => k.startsWith(`${numbers}~`))) {
      may = may.map((a) => a && anyAmount)
      key = keyed()
    }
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
      return isBrandFunc(a) ? [] : [[p.ident as string, typeof a === 'bigint' ? setAmount(comptimeInt(a), may[i] ?? fixedAmount(a)) : a]]
    }))
    const body = cloneAst(typefunc.decl.body, 0, boundParams(params, bound)) as AST.Type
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
      if (settled && !typefunc.cache.has(key)) marked(() => typefunc.cache.delete(key), () => typefunc.cache.set(key, RECOVERY))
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
    const mark = () => {
      sym.named = true
    }
    if (!sym.named) marked(() => delete sym.named, mark)
    mark()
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
      const value = this.evalComptimeArg(name, param, arg, this.place(expr, index), () => sym.owner.resolveType(param.type))
      if (value?.kind !== 'func') return fail()
      funcs.set(param, value)
    }

    // A number is held here as its int(N) type, beside the types.
    const bound = new Map<string, ResolvedType>()
    // Where a function found through an argument's type is checked: that argument
    const foundIn = new Map<AST.Field, AST.Expr>()
    if (explicit) {
      for (const param of inTypeOrder(params)) {
        const pair = pairs.find((p) => p.param === param)
        if (!pair || !isInferable(param)) continue
        const value = this.evalComptimeArg(name, param, pair.arg, this.place(expr, pair.index), () => sym.owner.resolveParam(param, params, bound))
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
        found = this.inferTypeArgs(expr, name, pairs, inferable, new Set(valueParams), funcs, sym.owner, new Map(params.map((p) => [p.ident ?? '', declaredClass(p)])))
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
        if (!given && held.kind === 'comptime_int') return { kind: 'int', value: held.values[0] }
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
    const inst = this.instantiate(sym, args, expr.span.start, pairs)
    if (!inst) return fail()

    // Every other argument is an ordinary argument of the instance.
    const sig = sym.owner.signatureAs(inst, args)
    const runtimeArgs: AST.Arg[] = []
    // (an argument may have decided a type parameter: no typed site)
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
    // What the editor shows at the call: the signature of the instance, as
    // this call wrote its types
    this.exprTypes.set(expr.callee, sig)
    if (sig.returns.length === 0) return VOID
    return sig.returns.length === 1 ? sig.returns[0].type : tuple(sig.returns)
  }

  // Values agree recursively. A type behind an address or in a
  // function signature is already fixed by its layout.
  private inferTypeArgs(
    expr: AST.CallExpr,
    name: string,
    pairs: { param: AST.Field; arg: AST.Expr; index: number }[],
    typeParams: string[],
    values: ReadonlySet<string>,
    funcs: ReadonlyMap<AST.Field, ComptimeValue & { kind: 'func' }>,
    owner: CheckContext,
    classes: ReadonlyMap<string, TypeClass | null>,
  ): Map<string, ResolvedType> | null {
    const bound = new Map<string, ResolvedType>()
    const untyped: { param: AST.Field; arg: AST.Expr; type: ResolvedType }[] = []
    const typed: AST.Field[] = []
    const operands = new Map<string, { type: ResolvedType, site?: AST.Expr }[]>()
    const collect = {
      flow: this,
      add(name: string, type: ResolvedType, site?: AST.Expr) {
        if (values.has(name)) return
        const list = operands.get(name) ?? []
        list.push({ type, site })
        operands.set(name, list)
      },
      // (strings among one-byte numbers are their bytes: ["ab", "c"] is three)
      length: (element: AST.Type, site?: AST.Expr): number | null => {
        const literal = site && bareLiteral(site)
        if ((literal?.kind !== 'ArrayExpr' && literal?.kind !== 'RepeatExpr') || mentions(element, [...typeParams, ...values])) return null
        return laidOutElements(literal, owner.resolveType(element), (repeat) => this.repeatTimes(repeat))
      },
    }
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
      // A none has no type to decide with: it takes the one the other
      // arguments give its parameter, as it does in an array or a branch.
      if (isNoneLiteral(arg)) continue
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
      matchType(param.type, type, typeParams, bound, expand, [], collect, ungrouped(arg))
      if (isConcreteType(type)) typed.push(param)
      else untyped.push({ param, arg, type })
    }
    // Operands decide (2.10): a type parameter that the type of no other
    // argument decided exactly ([]T, *T) is the agreed type of the
    // arguments given for it, each of which then widens to it, as the
    // operands of an operator do. A constant among them takes that type;
    // constants alone have their default.
    for (const [p, members] of operands) {
      if (bound.has(p)) continue
      const types = members.map(m => m.type)
      const type = this.agree(types, false, members.map(m => m.site))
      if (type === RECOVERY) return null
      if (!type) {
        this.error(expr.span.start, `cannot infer ${p} for '${name}': its arguments are ${mismatch(types)}`)
        return null
      }
      if (!emptyArrayIn(type)) bound.set(p, plainParts(this.defaultType(type)))
      if (type.kind === 'comptime_int') for (const { site } of members) if (site) this.defaultedArgs.set(site, type)
    }
    // A range found in what a pointer or a slice points to is dropped where
    // the parameter's class has no ranges, or another argument doesn't fit it
    for (const p of typeParams) {
      const type = bound.get(p)
      const plain = type && stripMax(type)
      if (!type || !plain || plain === type) continue
      const needed = classes.get(p)
      if ((needed && !inClass(type, needed) && inClass(plain, needed)) || operands.get(p)?.some((m) => !typeAssignable(type, m.type))) bound.set(p, plain)
    }
    const missing = typeParams.find((p) => !bound.has(p))
    if (!missing) return this.valuesFit(expr, name, bound, values, owner) ? bound : null
    // Where nothing else decides it, the error is the none's, which has no type
    if (pairs.some(({ param, arg }) => isNoneLiteral(arg) && mentions(param.type, [missing]))) return null
    if (values.has(missing)) {
      this.cannotInferValue(expr, name, missing, pairs, typeParams, values, argTypes, expand)
      return null
    }
    // The arguments a message shows to write: a type as u32, a number as 8
    const shownArgs = (shown: (p: string) => string) => typeParams.map((p) => (values.has(p) ? '8' : shown(p)))

    const literals = untyped.filter((u) => !emptyArrayIn(u.type) && mentions(u.param.type, [missing]))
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
    for (const u of untyped) match(u.param.type, this.defaultType(u.type), guess)
    const written = shownArgs((p) => {
      const type = guess.get(p)
      return type ? typeToString(type) : p
    })
    const text = literalText(literals[0].arg)
    const example = text ? ` (${text}:${typeToString(this.defaultType(literals[0].type))})` : ''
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
      const wanted = owner.resolveParam(p, params, bound)
      if (!typeAssignable(wanted, found)) {
        this.error(expr.span.start, `cannot infer ${p.ident} for '${name}': the argument gives ${found.values[0]}, which is not a ${typeToString(wanted)}`)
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
    const literal = mentioning.find(({ arg }) => literalCount(ungrouped(arg), (e) => this.exactly(e)) !== null)
    if (literal) {
      const count = literalCount(ungrouped(literal.arg), (e) => this.exactly(e)) as bigint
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
    return this.untraced(() => this.inferExpr(expr))
  }

  // Runs a look and takes back its scope and what it declared, and what it
  // laid out (see unlaid). Errors stay.
  // What it recorded per node and per offset is not taken back: an
  // expression that was looked at is always checked after the look, which
  // records the same things again, over what the look left.
  private untraced<T>(look: () => T): T {
    const declared = this.lookDeclared.length
    const unproven = this.lookUnproven.length
    const warned = this.warnings.length
    const scope = this.currentScope
    this.currentScope = { parent: scope, symbols: new Map() }
    this.lookScopes.add(this.currentScope)
    this.looking++
    let found: T
    try {
      found = this.unlaid(look)
    } finally {
      this.looking--
    }
    for (const node of this.lookDeclared.splice(declared)) this.declared.delete(node)
    for (const index of this.lookUnproven.splice(unproven)) this.unproven.delete(index)
    this.currentScope = scope
    this.warnings.length = warned
    return found
  }

  // Runs `work`, of which only a number is kept, and takes back the literals
  // it laid out, with what it found out about each
  private unlaid<T>(work: () => T): T {
    const registered = this.pendingLiterals.length
    const unplaced = this.unplaced.length
    const marked = this.cellLog.length
    const laid = this.laidLog.length
    const writable = this.writableLog.length
    const fresh = this.fresh
    this.fresh = new Map()
    try {
      return work()
    } finally {
      this.pendingLiterals.length = registered
      for (const cell of this.cellLog.splice(marked)) this.cells.delete(cell)
      for (const literal of this.laidLog.splice(laid)) this.laid.delete(literal)
      for (const literal of this.writableLog.splice(writable)) this.writable.delete(literal)
      this.unplaced.length = unplaced
      this.fresh = fresh
    }
  }

  // A look whose errors go too: it asks whether something would check, where
  // a no is an answer and not yet a mistake. A call that fails in one is not
  // remembered as failed (see `methodCalls`): its error is yet to be reported.
  attempt<T>(look: () => T): T {
    this.attempting++
    try {
      return this.unsaid(() => this.untraced(look))
    } finally {
      this.attempting--
    }
  }

  // A call argument or callee read as a type, by its syntax and by what its
  // names are: Ring(8, u32) is a type where Ring is a generic type in scope,
  // its 8 given to a value parameter. Any other call with value arguments is
  // a value, as Cell(1, 2) is. Null where it is no type.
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
  private evalComptimeArg(callee: string, param: AST.Field, arg: AST.Expr, place: string, declared: () => ResolvedType): ComptimeValue | null {
    if (isValueParam(param)) {
      // A number known at compile time, evaluated here, in the calling
      // module, and checked against the parameter's type as any argument
      // is. The instance gets the value it has in that type: ~0 for a
      // `comptime m: u8` is 255.
      const constant = this.typeApplied(arg) ? null : this.constantArgument(arg)
      if (constant === null || constant.kind === 'type' || constant.kind === 'func') {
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
      const wanted = declared()
      const before = this.errorsReported
      this.checkExpr(arg, wanted, place)
      if (this.errorsReported > before) return null
      const value = this.evalComptimeExpr(arg)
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
    if (!isConcreteType(type)) {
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
  private instantiate(sym: Symbol & { kind: 'generic' }, args: ComptimeValue[], at: number, written: { param: AST.Field; arg: AST.Expr }[]): Instance | null {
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
      requester?.requests.push(existing)
      if (!requester && !this.asked.has(existing)) this.asked.set(existing, { at, told: false })
      if (!requester) this.askedFor(existing)
      return existing
    }

    const wrapped = requester ? this.wrappedArgument(written) : null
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
        this.error(at, `${endless} while instantiating '${of.ident}': ${chainText(requester, wrapped)}`, undefined, true)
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
      from: requester,
      wrapped,
      chain,
      owner,
      requests: [],
      askedBy: { module: false, program: false, tests: new Set(), inline: new Set() },
    }
    requester?.requests.push(inst)
    if (!requester) {
      this.asked.set(inst, { at, told: false })
      this.askedFor(inst)
    }
    sym.instances.set(key, inst)
    owner.instances.push(inst)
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

  // The argument written for a value parameter whose typed arithmetic wrapped,
  // with what it gave: a recursion that steps past 0 goes on from there
  // (reference 8.7). Null where none did.
  private wrappedArgument(written: { param: AST.Field; arg: AST.Expr }[]): string | null {
    const exact = (expr: AST.Expr): ComptimeValue | null => {
      const grouped = expr.kind === 'AnnotationExpr' ? expr.expr : groupedExpr(expr)
      if (grouped) return exact(grouped)
      if (expr.kind === 'UnaryExpr' && expr.op === '-') return evaluate('-', exact(expr.operand))
      if (expr.kind === 'BinaryExpr') return evaluate(expr.op, exact(expr.left), exact(expr.right))
      return this.evalComptimeExpr(expr)
    }
    for (const { param, arg } of written) {
      if (!param.comptime || !isValueParam(param)) continue
      const [given, meant] = [this.evalComptimeExpr(arg), exact(arg)]
      if (given?.kind !== 'int' || meant?.kind !== 'int' || given.value === meant.value) continue
      const type = this.exprTypes.get(arg)
      return `${this.textOf(arg) ?? 'an argument'} = ${given.value} (wrapped${type ? ` in ${typeToString(stripMax(unwrap(type)))}` : ''})`
    }
    return null
  }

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

  // An instance asked for by this module's code, outside an instance's
  // body: by a test of it, by the body of an inline function, which is code
  // only where it is put in, or by the module's own code
  private askedFor(inst: Instance): void {
    let outer = this.frame
    while (outer?.parent) outer = outer.parent
    if (this.openTests.length > 0) inst.askedBy.tests.add(this.filePath ?? '')
    else if (outer?.owner.kind === 'FuncDecl' && outer.owner.inline) inst.askedBy.inline.add(outer.owner)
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

  // The type a comptime parameter declares, with what the others it names are
  // given: u32#(n + 1)
  resolveParam(param: AST.Field, params: readonly AST.Field[], bound: ReadonlyMap<string, ResolvedType>): ResolvedType {
    return this.resolveType(cloneAst(param.type, 0, boundParams(params, bound)) as AST.Type)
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
      this.onlyNames(() => this.attempt(() => this.probe(sym.decl, index)))
    }
    return looked
  }

  private probe(of: AST.FuncDecl, index: number, value = 1n): void {
    const outer = sampling.on
    sampling.on = true
    try {
      this.probeBody(of, index, value)
    } finally {
      sampling.on = outer
    }
  }

  private probeBody(of: AST.FuncDecl, index: number, value: bigint): void {
    const comptimeParams = genericParams(of).filter((p) => p.comptime)
    // Each value parameter has a sample of its own (sampleOf), and the types of
    // the others may name it, as a function parameter's may: (*[n]u8) -> u8
    const valueParams = comptimeParams.filter((p) => !isTypeParam(p))
    const bound = new Map<string, ResolvedType>(comptimeParams.filter(isTypeParam).map((p) => [p.ident as string, paramType(p, of)]))
    for (const p of inTypeOrder(comptimeParams)) {
      if (!isValueParam(p)) continue
      const own = unwrap(this.resolveParam(p, comptimeParams, bound))
      const bounds = own.kind === 'primitive' ? integerBounds(own) : null
      let sample = sampleOf(value, valueParams.indexOf(p))
      if (own.kind !== 'primitive' || !bounds) {
        bound.set(p.ident as string, comptimeInt(sample))
        continue
      }
      // (a number of the parameter's own type: 300 is no u8)
      sample %= own.max ?? bounds.max + 1n
      const most = own.max === undefined ? bounds.max : granted.level > 0 ? amountOf(own).most() - 1n : own.max - 1n
      bound.set(p.ident as string, setAmount(comptimeInt(sample), givenAmount(p.ident as string, bounds.min, most)))
    }
    const held = comptimeParams.map((p): ComptimeValue => {
      const is = bound.get(p.ident as string)
      if (is?.kind === 'comptime_int') return sameAmount({ kind: 'int' as const, value: is.values[0] }, is)
      if (is) return { kind: 'type', type: is }
      return { kind: 'func', name: p.ident as string, type: unwrap(this.resolveParam(p, comptimeParams, bound)) as FuncRT, shown: p.ident ?? undefined }
    })
    const decl = bindTypes(of, comptimeParams, held, index * INSTANCE_STRIDE)
    decl.ident = `${of.ident}<>`
    if (granted.level > 0) {
      const values = valueParams.filter(isValueParam).map((p) => p.ident as string)
      this.numbersIn = numberReach(decl, comptimeParams, values, (name) => this.resultSized(name))
    }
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
      from: null,
      wrapped: null,
      chain: { size: 1, keySize: 0, stopped: false },
      owner: this,
      requests: [],
      askedBy: { module: false, program: false, tests: new Set(), inline: new Set() },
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
  private onlyNames(look: () => void, names = true): void {
    // What names are, kept; and the scratch of one application of a generic
    // type, cleared at the next (applyMade), which nothing reads after it
    const kept = new Set<unknown>(names ? [this.references, this.symbolRefs, this.fieldDecls, this.firstUses, this.varFrames, this.applyMade, this.fieldUses] : [this.applyMade])
    type Table = Map<unknown, unknown> | Set<unknown> | unknown[]
    // Each Map and Set notes the keys the look adds to it, which are taken
    // out after it: as many as it added, not as many as the table holds.
    const tables: { name: string; table: Table; size: number; added: unknown[]; before?: unknown[]; own?: PropertyDescriptor }[] = []
    const entries = (table: Table): unknown[] => (Array.isArray(table) ? [...table] : [...table.entries()].flat())
    for (const [name, value] of Object.entries(this)) {
      if (kept.has(value)) continue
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
      tables.push({ name, table: value, size, added, own, ...(lookChecks.appendOnly ? { before: entries(value) } : {}) })
    }
    let changed: string | null = null
    const outer = probeMarks
    const settled = this.literalsSettled
    probeMarks = []
    try {
      look()
    } finally {
      // What it made in any module's context, the last first
      const marks = probeMarks
      probeMarks = outer
      for (const undo of marks.reverse()) undo()
      lookChecks.taken += marks.length
      this.literalsSettled = settled // (the literals it added are taken out)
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
          // (one the look added nothing to may be the module's own, as parsed)
          if (table.length > size) table.length = size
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

  // The generics whose body was refused where it is declared, and where
  private refusedBodies = new Map<AST.FuncDecl, Set<number>>()

  // A generic's body is checked once, where it is declared, for every type
  // it could be given (reference 8.3): each type parameter is a type of its
  // own (ParamRT), which has what its classes give it and nothing more, and
  // each comptime function parameter a function of its type. Its errors are
  // said at the generic's own offsets, without an instance; an instance
  // then says only what depends on its arguments (a range, a length).
  //
  // What depends on numbers, a value parameter or the size of a type, is no
  // error of the declaration's, as some number may make it right. So the body
  // is looked at with every question about a number it reaches answered yes
  // (`granted`, reach.ts): knowing more of a number never makes a program
  // wrong, so what is refused all the same is wrong for every number. The
  // numbers still have to be some (a length is one), and one that isn't the
  // same for another is shown as `_`. What a length or a bound may be, over
  // every number, is worked out from the least to the most (amounts.ts).
  private checkGenericBody(of: AST.FuncDecl): void {
    if (of.span.end >= INSTANCE_STRIDE) return
    const numbered = genericParams(of).some((p) => p.comptime && isValueParam(p)) || sizesSampled(of)
    // What the last look marked as said
    let marks: Mark[] = []
    const errorsOf = (value: bigint, grant: boolean): LookError[] => {
      this.probed.add(of)
      const index = MAX_INSTANCES - this.probed.size - this.bodyChecks++
      if (index <= this.instances.length + 1) return []
      this.bodyCheckFrom = this.errors.length
      sampling.size = value
      let found: LookError[] = []
      const outer = { sampledLook, lookErrors, lookMarks, level: granted.level, numbersIn: this.numbersIn }
      const made: LookError[] = []
      lookErrors = made
      // What it marks as said is taken back with its errors, so that every
      // look says the same: an error said once, of a generic type's body,
      // would else be one that only the first look has
      marks = []
      lookMarks = marks
      sampledLook = grant
      granted.level = grant ? 2 : 0
      try {
        this.withoutNames(() => {
          this.probe(of, index, value)
          // (without what a look inside it took back)
          found = made.filter((e) => e.in.errors.includes(e.error))
        })
      } finally {
        sampledLook = outer.sampledLook
        lookErrors = outer.lookErrors
        lookMarks = outer.lookMarks
        for (const { undo } of [...marks].reverse()) undo()
        granted.level = outer.level
        this.numbersIn = outer.numbersIn
      }
      this.probed.delete(of)
      return found
    }
    sampling.used = false
    let errors = errorsOf(GRANTED[0], numbered)
    // (the body of a generic type it applies may take the size of a type)
    if (!numbered && sampling.used && errors.length > 0) errors = errorsOf(GRANTED[0], true)
    const said = marks
    if ((numbered || sampling.used) && errors.length > 0) {
      const numbers = [
        ...genericParams(of).filter((p) => p.comptime && isValueParam(p)).map((p) => p.ident as string),
        ...(sampling.used ? genericParams(of).filter((p) => p.comptime && isTypeParam(p)).map((p) => `sizeof(${p.ident})`) : []),
      ]
      const others = errorsOf(GRANTED[1], true)
      errors = errors.map(({ in: at, error: e }) => {
        const other = others.find((f) => f.in === at && f.error.offset === e.offset && withoutNumbers(f.error.message) === withoutNumbers(e.message))?.error
        // (a question the numbers given decide is one that is not asked of amounts)
        if (!other) lookChecks.ofOne++
        return { in: at, error: { ...e, message: numbersOfOne(e.message, other?.message ?? e.message, numbers) } }
      })
      if (errors.length !== others.length) lookChecks.ofOne++
    }
    if (errors.length === 0) return
    this.refusedBodies.set(of, new Set(errors.flatMap((e) => (e.in === this ? [e.error.offset] : []))))
    for (const { in: at, error } of errors) at.error(error.offset, error.message, error.notes)
    for (const { undo, again } of said) {
      again()
      marked(undo, again)
    }
  }

  // What the numbers reach in the body being looked at with them granted
  // (reach.ts). Of what is looked at in another module, it is not known.
  private numbersIn: ((node: unknown) => Reach) | null = null
  private reach(node: object): Reach {
    return this.numbersIn ? this.numbersIn(node) : 2
  }
  private numbersReach(expr: AST.Expr): boolean {
    return granted.level > 0 && this.reach(expr) > 0
  }
  // Whether they may decide what is known of an expression's value: that it is
  // a constant, and which, or the range it has
  private decided(expr: AST.Expr): boolean {
    return granted.level > 0 && this.reach(expr) === 2
  }
  // Whether the result of the function being checked is of a type they reach
  private resultReached(): boolean {
    return granted.level > 0 && this.reach(this.frame?.signature?.output ?? this) > 0
  }

  // The range a constant, or an operator with one, gives a value: below
  // `most`. Where a number decides it (`reached`) and for this one it gives
  // none, as it is all of the type or nothing, it is granted one: some other
  // number gives it. So a plain type is plain for every number (x - n).
  private rangeBound(most: bigint, width: bigint | null, reached = granted.level === 2): bigint {
    return granted.level > 0 && reached && (most < 1n || (width !== null && most >= width)) ? sampling.size + 1n : most
  }

  // Asks of an expression's value what is granted to it
  private grantedTo<T>(expr: AST.Expr, ask: () => T): T {
    return this.grantedUpTo(this.reach(expr) === 2 ? 2 : 1, ask)
  }
  private grantedUpTo<T>(most: 0 | 1 | 2, ask: () => T): T {
    const { level } = granted
    if (level === 0) return ask()
    granted.level = most
    try {
      return ask()
    } finally {
      granted.level = level
    }
  }

  // Whether what a generic of this name gives may have the size of a type
  // argument in its type, which the call need not write
  private resultSized(name: string): boolean {
    const sym = this.lookup(name)
    return sym?.kind === 'generic' && holdsNode(sym.decl.signature, (n) => n.kind === 'SizeofExpr' || n.kind === 'TypeApply')
  }

  // Where the errors of the declaration check being made start
  private bodyCheckFrom = 0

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
    // The parameters of the functions nested in it take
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
  // A comparison narrows an unsigned variable's range where it is known to
  // hold: `if i < 12 { ... }` makes i a u32#12 inside the branch, as `i < n`
  // does with n a u32#13, and `return when i >= 12` makes it one for the rest
  // of the block. That is what lets `buf[i]` on a *[12]T skip the bounds
  // check. The narrowing lasts up to the variable's first assignment after
  // the comparison (its cut).

  private narrowings: Map<string, Narrowed>[] = []
  private comparisons: Map<string, Compared>[] = []

  // What comparisons order, by the sums of both sides (orderKey), and the sum
  // each variable holds, by its place's key (placeOf): each lasts as a
  // narrowing does, up to the first write of what it is of (firstWrite)
  private orders: Orders[] = []
  private givens: Map<string, Given>[] = []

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
      if (n && n.sym === sym && this.holdsAt(n, at)) return n.type
    }
    return undefined
  }

  private holdsAt(held: Held, at: number): boolean {
    const elsewhere = held.frame !== this.frame || held.deferDepth !== this.deferDepth
    return elsewhere ? held.cut === Infinity : at < held.cut
  }

  // `type`, that of the part `key` names of the variable `sym`, as read at
  // `at`: a number with the range it has there, and a tuple or an array with
  // each of its parts so. A named type is itself, whatever its parts hold.
  private narrowedParts(type: ResolvedType, key: string, sym: Symbol, at: number): ResolvedType {
    if (unwrap(type).kind === 'primitive') return this.narrowedType(key, sym, at) ?? type
    if (!this.partsNarrowed.has(sym)) return type
    if (type.kind === 'tuple') {
      const fields = type.fields.map((f, i) => {
        const part = this.narrowedParts(f.type, `${key}.${i}`, sym, at)
        return part === f.type ? f : { ...f, type: part }
      })
      return fields.some((f, i) => f !== type.fields[i]) ? tuple(fields, type.extern) : type
    }
    const length = type.kind === 'array' && isValueArray(type) ? type.sizes?.[0] : null
    if (type.kind !== 'array' || typeof length !== 'number' || length === 0) return type
    // An array has one type of element: the widest of the parts'
    let element = this.narrowedParts(type.element, `${key}[0]`, sym, at)
    for (let i = 1; i < length && element !== type.element; i++) {
      const next = this.narrowedParts(type.element, `${key}[${i}]`, sym, at)
      if (!typeAssignable(element, next)) element = typeAssignable(next, element) ? next : type.element
    }
    return element === type.element ? type : { ...type, element }
  }

  // The variables that have had a part of them narrowed, and the expression
  // a part of which is about to be read
  private readonly partsNarrowed = new WeakSet<Symbol>()
  private partRead: AST.Expr | null = null

  // The type of a part of a variable where it is read: its own, or the
  // narrower range it has there. What is assigned is of its own type.
  private readPart(expr: AST.Expr, type: ResolvedType): ResolvedType {
    const part = this.partOf(expr)
    return !part || this.assignedRoots.has(part.root) ? type : this.narrowedParts(type, part.key, part.sym, expr.span.start)
  }

  // The part of a local variable held in registers that an expression names
  // (t, t.0, t.at.x, a[1], the len of a slice), with the key its narrowing
  // is kept by, the same however the part is written. Null for any other
  // expression, a place in memory or a part of a global among them.
  private partOf(expr: AST.Expr): { sym: Symbol; root: AST.IdentExpr; key: string } | null {
    const steps: (AST.MemberExpr | AST.IndexExpr)[] = []
    let e = ungrouped(expr)
    for (; e.kind === 'MemberExpr' || e.kind === 'IndexExpr'; e = ungrouped(e.object)) steps.push(e)
    if (e.kind !== 'IdentExpr') return null
    const sym = this.readAs.get(e) ?? this.lookup(e.name)
    if (!sym || (sym.kind !== 'local' && sym.kind !== 'param')) return null
    let key = e.name
    let type = sym.type
    for (const step of steps.reverse()) {
      const u = unwrap(type)
      if (u.kind !== 'tuple' && u.kind !== 'slice' && !(u.kind === 'array' && isValueArray(u))) return null
      const index = step.kind === 'IndexExpr' ? this.evalComptimeExpr(step.index) : null
      const name = step.kind === 'MemberExpr' ? stepName(step) : index?.kind === 'int' ? `[${index.value}]` : null
      const part = name === null ? null : partNamed(type, name)
      if (!part) return null
      key += part.names[0]
      type = part.type
    }
    return { sym, root: e, key }
  }

  // Run check with the given bounds in effect, from the comparison at `at`
  // up to each variable's first assignment in region. The region is the code
  // narrowed and every condition the bounds come from (N18): code later in a
  // condition runs after the comparison.
  private withNarrowing<T>(bounds: Bounds, region: unknown, at: number, check: () => T): T {
    if (bounds.empty) return check()
    return this.inFlow(region, (after) => {
      after({ span: { start: at } }, bounds)
      return check()
    })
  }

  // Checks the parts of region in the order they run, with the bounds each
  // gives in effect for those after it: `after` adds the bounds that hold
  // from `from` on. The region's writes are indexed once, when the first
  // bound needs them.
  private inFlow<T>(region: unknown, check: (after: (from: { span: { start: number } }, bounds: Bounds) => void, given: (stmt: AST.TestItem) => void) => T): T {
    const ranges = new Map<string, Narrowed>()
    const orders = new Orders()
    const givens = new Map<string, Given>()
    const compared = new Map<string, Compared>()
    let next: ReturnType<CheckContext['writes']> | undefined
    const scope = this.currentScope
    const cutOf: ReturnType<CheckContext['writes']> = (part, at, within) => {
      // (names are what they are where the region is, also when the first to
      // ask is inside it)
      const inner = this.currentScope
      this.currentScope = scope
      next ??= this.writes(region)
      this.currentScope = inner
      return next(part, at, within)
    }
    this.narrowings.push(ranges)
    this.comparisons.push(compared)
    this.orders.push(orders)
    this.givens.push(givens)
    try {
      return check((from, bounds) => this.narrow({ ranges, compared, orders }, bounds, from.span.start, cutOf), (stmt) => this.give(givens, stmt, cutOf))
    } finally {
      this.narrowings.pop()
      this.comparisons.pop()
      this.orders.pop()
      this.givens.pop()
    }
  }

  // What a write to the variable of a name is known by (writes): its name, or
  // for a global of another module, which can have two here, what it is there
  private variableNamed(name: string): string {
    const sym = this.lookup(name)
    return (sym?.kind === 'global' && this.globalNamed.get(sym)) || name
  }

  private narrow({ ranges: types, compared, orders }: { ranges: Map<string, Narrowed>; compared: Map<string, Compared>; orders: Orders }, bounds: Bounds, at: number, next: ReturnType<CheckContext['writes']>): void {
    const inside = { frame: this.frame, deferDepth: this.deferDepth }
    orders.add(bounds, (order) => {
      const reads = addSums(order.low, order.high)
      // (a global can be written under another name: it is one value only
      // within a statement)
      if (!reads || reads.global) return null
      return held({ ...order, reads, next, from: at, sym: undefined, ...inside }, () => this.firstWrite(reads, at, next))
    }, (known) => this.holdsAt(known, at))
    for (const [key, bound] of bounds.below) {
      const [name, ...steps] = keySteps(key)
      const sym = this.lookup(name)
      const part = sym && (sym.kind === 'local' || sym.kind === 'param') ? partAt(name, sym.type, steps) : null
      if (!sym || !part) {
        // A place that doesn't narrow (placeKey): known for the error of a
        // use that would need it to (comparedHint), never for a type. It is
        // another value from the first write that may be of it on: of a
        // part of a global, or of anything in memory, or of a variable its
        // text has (the i of p[i]).
        if (steps.length === 0 && sym?.kind !== 'global') continue
        const global = sym?.kind === 'global' && partAt(name, sym.type, steps)
        const cuts = global ? [next([[this.variableNamed(name)], ...global.names.slice(1)], at, true)]
          : [next([[IN_MEMORY]], at), ...namesInText(key).map((n) => next([[this.variableNamed(n)]], at, true))]
        compared.set(key, { sym, bound, cut: Math.min(...cuts), called: next([[CALLED]], at), ...inside })
        continue
      }
      const base = unwrap(this.narrowedType(key, sym, at) ?? part.type)
      if (isSigned(base)) compared.set(key, { sym, bound, cut: next(part.names, at), called: Infinity, ...inside })
      if (base.kind !== 'primitive' || !isUnsignedName(base.name)) continue
      const current = base.max !== undefined ? BigInt(base.max) : unsignedLimit(base)
      if (current !== null && current <= bound) continue
      const cut = next(part.names, at)
      if (cut <= at) continue
      if (steps.length > 0) this.partsNarrowed.add(sym)
      types.set(key, { sym, type: primitive(base.name, bound), cut, ...inside })
    }
  }

  // Upper bounds (exclusive) that hold for variables when cond is true (or false).
  // They are added to `out`, one map for a whole chain of && or ||.
  private boundsFrom(cond: AST.Expr, truth: boolean, out = new Bounds()): Bounds {
    let e = cond
    while (e.kind === 'TupleExpr' && e.elements.length === 1 && e.elements[0].value && !e.elements[0].name) e = e.elements[0].value
    if (e.kind === 'UnaryExpr' && e.op === '!') return this.boundsFrom(e.operand, !truth, out)
    if (e.kind !== 'BinaryExpr') return out
    if ((e.op === '&&' && truth) || (e.op === '||' && !truth)) {
      // (a long chain nests in its left side: a loop, as deep as one part)
      const parts = [e.right]
      let first = e.left
      while (first.kind === 'BinaryExpr' && first.op === e.op) {
        parts.push(first.right)
        first = first.left
      }
      for (const part of [...parts, first].reverse()) this.boundsFrom(part, truth, out)
      return out
    }
    const holds = truth ? e.op : NEGATED[e.op]
    if (!holds || holds === '!=') return out
    // Each side that is a variable is at most what the other side can be
    // (#120, #641): below it for `<`, where `>` is `<` the other way round.
    // A bound is a number, found where the comparison is made, so it holds
    // whatever the other side is and whatever is assigned to it later.
    const bound = (side: AST.Expr, op: string, other: AST.Expr) => {
      if (op !== '<' && op !== '<=' && op !== '==') return
      const key = this.placeKey(side)
      const type = this.exprTypes.get(side)
      const limit = key === null ? null : this.limitOf(other, type)
      if (key === null || limit === null) return
      if (this.frame) {
        this.frame.compared ??= new Map()
        this.frame.compared.set(key, (this.frame.compared.get(key) ?? new Set()).add(e))
      }
      // Where the other side can only be 0, nothing is below it: the code
      // never runs, and a range has one value at least.
      const most = op === '<' && limit > 1n ? limit - 1n : limit
      const current = this.limitOfType(type)
      if (current === null || most < current) out.limit(key, most)
    }
    bound(e.left, holds, e.right)
    bound(e.right, FLIPPED[holds], e.left)
    // Of two unsigned numbers, it says that one is at most the other
    const order = (low: AST.Expr, op: string, high: AST.Expr) => {
      if (op !== '<' && op !== '<=' && op !== '==') return
      const said = { compared: [this.textOf(low), this.textOf(high)] } satisfies Order['said']
      for (const a of this.unsignedSums(low)) {
        for (const b of this.unsignedSums(high)) {
          if (isNumber(a) && isNumber(b)) continue
          // Below a number is at most the one before it
          const step = (n: Linear, by: bigint, last: bigint) => (op === '<' && isNumber(n) && n.constant !== last ? { ...n, constant: n.constant + by } : n)
          out.order({ low: this.grantedNumber(low, step(a, 1n, MOST_U32), MOST_U32), high: this.grantedNumber(high, step(b, -1n, 0n), 0n), said })
        }
      }
    }
    order(e.left, holds, e.right)
    order(e.right, FLIPPED[holds], e.left)
    return out
  }

  // A number of an order, or where the numbers a generic's body is looked at
  // with decide it, the one that says the most (checkGenericBody)
  private grantedNumber(expr: AST.Expr, sum: Linear, most: bigint): Linear {
    return isNumber(sum) && this.decided(expr) ? { ...sum, constant: most } : sum
  }

  // The sums a side of a comparison of unsigned numbers is (sumsOf): none
  // for a signed one, whose order is another
  private unsignedSums(side: AST.Expr): Linear[] {
    const value = this.evalComptimeExpr(side)
    if (value?.kind === 'int') return value.value >= 0n && value.value <= MOST_U32 ? [constantSum(value.value)] : []
    const type = this.exprTypes.get(side)
    const u = type && unwrap(type)
    return u?.kind === 'primitive' && isUnsignedName(u.name) ? this.sumsOf((asGiven) => this.sumOf(side, asGiven)) : []
  }

  // An expression as a sum, of what its variables were given, and, where that
  // is another, of the variables as they are named: what is known of `n`
  // after `let n = s.len` is known of both, each for as long as it lasts.
  private sumsOf(sum: (asGiven: boolean) => Linear | null): Linear[] {
    const read = this.givensRead
    const given = sum(true)
    const named = this.givensRead === read ? null : sum(false)
    return [given, named].filter((x): x is Linear => x !== null)
  }
  private givensRead = 0

  // Whether the value `low` is, as read at `at`, is known to be at most the
  // value `high` is: they are one sum, or a comparison said so of the two as
  // they are, or the most the one can be (its type's range, `most`, or a
  // number it was compared with) is at most the least the other can.
  private atMost(low: Linear[], high: Linear[], most: bigint | null, at: number): boolean {
    if (low.some((a) => high.some((b) => sameSum(a, b) || (!isNumber(a) && !isNumber(b) && this.ordersOf(a, b).some((known) => this.holdsAt(known, at)))))) return true
    let most_ = most
    for (const a of low) {
      const known = this.mostOf(a, at)
      if (known !== null && (most_ === null || known < most_)) most_ = known
    }
    return most_ !== null && high.map((b) => this.leastOf(b, at)).concat(0n).some((least) => most_! <= least)
  }

  // What was said of two sums, or of one and any number (null), the innermost
  // first. Where each ends is for a lookup to ask, of as few as it can: the
  // first to ask it of a block or a branch walks all of that for its writes.
  private ordersOf(low: Linear | null, high: Linear | null): Ordered[] {
    if ((!low || isNumber(low)) && (!high || isNumber(high))) return []
    const key = orderKey(low, high)
    const known: Ordered[] = []
    for (let i = this.orders.length - 1; i >= 0; i--) {
      const order = this.orders[i].get(key)
      if (order) known.push(order)
    }
    return known
  }
  private mostOf(sum: Linear, at: number): bigint | null {
    if (isNumber(sum)) return sum.constant
    const known = this.ordersOf(sum, null).sort((a, b) => Number(a.high.constant - b.high.constant))
    return known.find((k) => this.holdsAt(k, at))?.high.constant ?? null
  }
  private leastOf(sum: Linear, at: number): bigint {
    if (isNumber(sum)) return sum.constant
    const known = this.ordersOf(null, sum).sort((a, b) => Number(b.low.constant - a.low.constant))
    return known.find((k) => this.holdsAt(k, at))?.low.constant ?? 0n
  }

  // Where a range may be none only because a bound was assigned after the
  // comparison that would prove it, by the offset the range starts at: what
  // an error for it adds
  private readonly endedAt = new Map<number, string>()
  private noteEnded(expr: AST.SliceExpr, sides: Linear[][]): void {
    this.endedAt.delete(expr.span.start)
    const from = expr.span.start
    const ended = (known: Ordered | undefined): known is Ordered => !!known && known.frame === this.frame && known.deferDepth === this.deferDepth && known.cut <= from
    for (const [i, highs] of sides.entries()) {
      for (const low of sides[i - 1] ?? []) {
        for (const high of highs) {
          const known = [...this.orders].reverse().flatMap((orders) => [orders.get(orderKey(low, high)), isNumber(low) ? undefined : orders.get(orderKey(low, null)), isNumber(high) ? undefined : orders.get(orderKey(null, high))])
            .find((k) => ended(k) && (!isNumber(k.low) || (isNumber(low) && low.constant <= k.low.constant)) && (!isNumber(k.high) || (isNumber(high) && high.constant >= k.high.constant)))
          if (!known) continue
          this.endedAt.set(from, this.endedText(known))
          return
        }
      }
    }
  }
  private endedText({ said, cut, reads, next, from }: Ordered): string {
    const at = cut % INSTANCE_STRIDE
    const line = this.source ? ` on line ${lineAndColumn(this.source, at).split(':')[0]}` : ''
    const written = reads.paths.find((path) => next(path, from, reads.shared) === cut)
    // (what a loop writes is written from its start)
    const loop = /^(loop|while|for)\b/.test(this.source?.slice(at) ?? '')
    const name = written?.map((names) => names.at(-1)).join('')
    const how = name === undefined ? `${loop ? 'the loop' : 'what is'}${line} may write what is in memory`
      : loop ? `the loop${line} assigns '${name}'` : `'${name}' is assigned${line}`
    if ('filled' in said) return `. The fill or copy of ${said.filled === null ? 'a range' : `'${said.filled}'`} limited its count, but ${how}: compare the bounds before this range`
    const [low, high] = said.compared
    return `. ${low === null || high === null ? 'Its bounds' : `'${low}' and '${high}'`} were compared, but ${how}: compare them again before this range`
  }

  // === Sums (linear.ts) ===

  // A number for each variable: two of one name are two
  private readonly symIds = new WeakMap<Symbol, number>()
  private lastSymId = 0
  private symId(sym: Symbol): number {
    const id = this.symIds.get(sym) ?? ++this.lastSymId
    this.symIds.set(sym, id)
    return id
  }

  // The place an expression reads, where reading it again gives the same
  // value until something writes it: a variable, a part of one, or a field
  // or an element reached from one. Its key is the same however the place is
  // written, and `paths` and `shared` are what a write of it could write.
  private placeOf(expr: AST.Expr, asGiven = true): (Reads & { key: string; type: ResolvedType }) | null {
    const e = ungrouped(expr)
    if (e.kind === 'IdentExpr') {
      const sym = this.readAs.get(e) ?? this.lookup(e.name)
      if (!sym || (sym.kind !== 'local' && sym.kind !== 'param' && sym.kind !== 'global' && !(sym.kind === 'def' && sym.value.kind === 'data_ptr'))) return null
      // (two names of one global are one place)
      const named = sym.kind === 'global' ? this.globalNamed.get(sym) : undefined
      return { key: named ? `@${named}` : `${this.symId(sym)}`, type: sym.type, paths: sym.kind === 'def' ? [] : [[[this.variableNamed(e.name)]]], shared: false, global: sym.kind === 'global' }
    }
    if (e.kind !== 'MemberExpr' && e.kind !== 'IndexExpr') return null
    let object = this.placeOf(e.object, asGiven)
    if (!object) return null
    const held = unwrap(object.type)
    const index = e.kind === 'IndexExpr' ? this.sumOf(e.index, asGiven) : null
    if (e.kind === 'IndexExpr') {
      if (!index) return null
      const element = held.kind === 'slice' ? held.element : held.kind === 'pointer' ? pointeeArray(held) : null
      const type = element?.kind === 'array' && held.kind === 'pointer' ? ((element.sizes?.length ?? 1) === 1 ? element.element : null) : element
      if (type) return { key: `${object.key}[${sumKey(index)}]`, type, paths: [...object.paths, ...index.paths], shared: true, global: object.global || index.global }
      // An element of an array in registers, at a constant index
      if (held.kind !== 'array' || index.terms.size > 0) return null
    } else if (held.kind === 'pointer') {
      object = { ...object, key: `${object.key}.*`, type: held.pointee, shared: true }
      if (e.member.kind === 'deref') return object
    }
    const step = e.kind === 'MemberExpr' ? stepName(e) : `[${index?.constant}]`
    const part = step === null ? null : partNamed(object.type, step)
    if (!part) return null
    return { ...object, key: object.key + part.names[0], type: part.type, paths: partPaths(object, part.names) }
  }

  // The sum a 32-bit integer expression is, or null. A value narrower than
  // 32 bits is a term as it is held, but arithmetic on two of them wraps at
  // their own width, and is none.
  private sumOf(expr: AST.Expr, asGiven = true): Linear | null {
    const e = ungrouped(expr)
    const width = (x: AST.Expr) => {
      const type = this.exprTypes.get(x)
      return type && isInteger(type) ? byteSize(type) ?? 8 : 8
    }
    const sums = e.kind === 'BinaryExpr' && (e.op === '+' || e.op === '-' || e.op === '*') && width(e) === 4 && (width(e.left) === 4 || width(e.right) === 4)
    if (sums) {
      const left = this.sumOf(e.left, asGiven)
      const right = left && this.sumOf(e.right, asGiven)
      return right && (e.op === '*' ? mulSums(left, right) : addSums(left, right, e.op === '-' ? -1n : 1n))
    }
    const value = this.evalComptimeExpr(e)
    if (value?.kind === 'int') return constantSum(value.value)
    if (width(e) > 4 || e.kind === 'BinaryExpr') return null
    if (e.kind === 'AnnotationExpr') return this.sumOf(e.expr, asGiven)
    if (e.kind === 'CastExpr') {
      const from = this.exprTypes.get(e.expr)
      return (e.op === 'as' || e.op === 'to') && width(e) === 4 && from && (width(e.expr) === 4 || (width(e.expr) < 4 && !isSigned(from))) ? this.sumOf(e.expr, asGiven) : null
    }
    if (e.kind === 'UnaryExpr' && e.op === '-' && width(e) === 4 && width(e.operand) === 4) {
      const of = this.sumOf(e.operand, asGiven)
      return of && addSums(constantSum(0n), of, -1n)
    }
    if (e.kind === 'MemberExpr' && e.member.kind === 'field' && e.member.name === 'len') {
      const object = this.exprTypes.get(e.object)
      if (object && unwrap(object).kind === 'slice') return this.lengthSum(e.object, asGiven)
    }
    const place = this.placeOf(e, asGiven)
    return place && this.held(place.key, place, e.span.start, asGiven)
  }

  // The number of elements of a slice, of a range as it is written, or of a
  // pointer to an array
  private lengthSum(expr: AST.Expr, asGiven = true): Linear | null {
    const e = ungrouped(expr)
    if (e.kind === 'SliceExpr') {
      const end = e.end ? this.sumOf(e.end, asGiven) : this.lengthSum(e.object, asGiven)
      const start = e.start ? this.sumOf(e.start, asGiven) : constantSum(0n)
      return start && end && addSums(end, start, -1n)
    }
    const type = this.exprTypes.get(e)
    const t = type && unwrap(type)
    const array = t?.kind === 'array' ? t : t?.kind === 'pointer' ? pointeeArray(t) : null
    if (array) return array.sizes?.length === 1 && typeof array.sizes[0] === 'number' ? constantSum(BigInt(array.sizes[0])) : null
    const place = t?.kind === 'slice' ? this.placeOf(e, asGiven) : null
    if (!place || t?.kind !== 'slice') return null
    const sum = this.held(`${place.key}.len`, { paths: partPaths(place, ['.len']), shared: place.shared, global: place.global }, e.span.start, asGiven)
    return { ...sum, lengths: new Map(sum.lengths).set(sumKey(sum), byteSize(t.element) ?? 0) }
  }

  // The value of a place as read at `at`: the sum it was given, where it has
  // been given one and nothing has written either since, or else itself
  // (and always itself where it is not asked `asGiven`)
  private held(key: string, reads: Reads, at: number, asGiven: boolean): Linear {
    for (let i = this.givens.length - 1; asGiven && i >= 0; i--) {
      const given = this.givens[i].get(key)
      if (!given || !this.holdsAt(given, at)) continue
      this.givensRead++
      return given.sum
    }
    return valueSum(key, reads)
  }

  // The variables whose sums a range or a comparison in the function being
  // checked can ask for, by where the function is written: its instances name
  // the same ones. One with no range has none.
  private readonly summed = new Map<number, Set<string>>()
  private summedNames(): Set<string> {
    if (!this.frame) return new Set()
    const { body, owner: { span } } = this.frame
    const start = span.start % INSTANCE_STRIDE
    let names = this.summed.get(start)
    if (!names) {
      const text = this.source?.slice(start, start + span.end - span.start)
      names = !text || text.includes('..') ? sumNames(body) : new Set()
      this.summed.set(start, names)
    }
    return names
  }

  // Notes the sum a let or an assignment gives a variable, or the length of
  // the slice it gives it, up to the first write of it or of what the sum
  // reads: a call can write what is in memory.
  private give(givens: Map<string, Given>, stmt: AST.TestItem, next: ReturnType<CheckContext['writes']>): void {
    const target = stmt.kind === 'LetStmt' ? stmt.pattern : stmt.kind === 'AssignmentStmt' && stmt.op === '=' ? stmt.target : null
    if ((stmt.kind !== 'LetStmt' && stmt.kind !== 'AssignmentStmt') || !stmt.value || (target?.kind !== 'IdentPattern' && target?.kind !== 'IdentExpr')) return
    const { name } = target
    const sym = this.summedNames().has(name) ? this.lookup(name) : null
    if (!sym || (sym.kind !== 'local' && sym.kind !== 'param')) return
    const type = unwrap(sym.type)
    const sliced = type.kind === 'slice' && !type.optional
    if (!sliced && !(isInteger(type) && (byteSize(type) ?? 8) <= 4)) return
    const sum = sliced ? this.lengthSum(stmt.value) : this.sumOf(stmt.value)
    const key = sliced ? `${this.symId(sym)}.len` : `${this.symId(sym)}`
    givens.delete(key)
    // What the variable was before is gone: x = x + 1 is no sum of x. And a
    // global can be written under another name, by whoever imports it twice:
    // what it is now is not known after this statement.
    if (!sum || sum.global || (stmt.kind === 'AssignmentStmt' && sum.paths.some((path) => path[0][0] === name))) return
    const at = stmt.span.end + 1
    const place = sliced ? [[name], ['.len']] : [[name]]
    givens.set(key, held({ sum, sym, frame: this.frame, deferDepth: this.deferDepth }, () => Math.min(next(place, at), this.firstWrite(sum, at, next))))
  }

  // Where something that a sum reads is first written
  private firstWrite(sum: Linear, at: number, next: ReturnType<CheckContext['writes']>): number {
    // (a place reached through a variable is changed by a write of any part)
    const cuts = sum.paths.map((path) => next(path, at, sum.shared))
    if (sum.shared) cuts.push(next([[IN_MEMORY]], at), next([[CALLED]], at))
    // (a global has any name: any write, or call, is one of it)
    if (sum.global) cuts.push(next([], at, true))
    return Math.min(Infinity, ...cuts)
  }

  // Whether the source of a copy has as many elements as the range it is
  // copied into, whatever the values both are computed from: the same sum,
  // of values that nothing in the statement writes.
  private sameLength(target: AST.SliceExpr, value: AST.Expr): boolean {
    const to = this.lengthSum(target)
    const from = to && this.lengthSum(value)
    const both = from && sameSum(to, from) && addSums(to, from)
    return !!both && this.firstWrite(both, target.span.start, this.writes([target, value])) === Infinity
  }

  // Whether the elements of a fill or a copy are no more bytes than memory
  // holds, which nothing then tests: they are as many as a slice or an array
  // has, or fewer, and the length of one is what memory was given for
  // (reference 9.4); or their number is known to be at most what it holds. A
  // count that is the length of another slice is one where that slice's
  // elements are as wide. A range of a many-pointer is as long as it says. Of
  // elements of one byte any count is one of bytes, and it is not asked.
  private countIsHeld(target: AST.SliceExpr, value: AST.Expr | null): boolean {
    const width = this.elementWidth(target)
    if (width <= 1) return false
    const many = (range: AST.SliceExpr) => {
      const type = this.exprTypes.get(range.object)
      const t = type && unwrap(type)
      return !t || (t.kind === 'pointer' && pointeeArray(t)?.sizes === null)
    }
    const source = value && ungrouped(value)
    if (!many(target) || (source && !(source.kind === 'SliceExpr' && many(source)))) return true
    const at = (target.end ?? target).span.start
    const counts = this.sumsOf((asGiven) => this.lengthSum(target, asGiven))
    if (counts.some((sum) => (sum.lengths.get(sumKey(sum)) ?? 0) >= width)) return true
    const limit = [constantSum(mostElements(width))]
    if (this.atMost(counts, limit, null, at)) return true
    // No more than the end, which the start is not past
    const { start, end } = target
    if (!end) return false
    const [low, high] = [start, end].map((e) => (e ? this.sumsOf((asGiven) => this.sumOf(e, asGiven)) : [constantSum(0n)]))
    return this.atMost(high, limit, this.mostOfType(end), at) && this.atMost(low, high, start && this.mostOfType(start), at)
  }

  private elementWidth(range: AST.SliceExpr): number {
    const type = this.exprTypes.get(range)
    return (type?.kind === 'slice' && byteSize(type.element)) || 0
  }

  // The largest value of an unsigned expression's type
  private mostOfType(expr: AST.Expr): bigint | null {
    const type = this.exprTypes.get(expr)
    const limit = type && !isSigned(unwrap(type)) ? this.limitOfType(type) : null
    return limit === null ? null : limit - 1n
  }

  // What is known of the count of a fill or a copy once it has run: its bytes
  // are held, as that was known or tested (countIsHeld)
  private boundsOfCount(target: AST.SliceExpr): Bounds {
    const out = new Bounds()
    const width = this.elementWidth(target)
    if (width <= 1) return out
    const high = constantSum(mostElements(width))
    for (const low of this.sumsOf((asGiven) => this.lengthSum(target, asGiven))) {
      if (!isNumber(low)) out.order({ low, high, said: { filled: this.textOf(target) } })
    }
    return out
  }

  // What the bounds of a side of a comparison are kept by: the key of a
  // variable or of a part of one (partOf), or the text of another field or
  // element, which no comparison narrows but whose use may be told so
  // (comparedHint). Null for any other expression.
  private placeKey(side: AST.Expr): string | null {
    const e = ungrouped(side)
    if (e.kind === 'IdentExpr') return e.name
    const part = this.partOf(e)
    if (part) return part.key
    const place = e.kind === 'IndexExpr' || (e.kind === 'MemberExpr' && e.member.kind !== 'type')
    return place ? this.textOf(e) : null
  }

  // The number every value of an unsigned expression already checked is
  // below: a constant's value and one, the range of its type, or the number
  // of values a type narrower than `compared` has (a u8 beside a u32). Null
  // where nothing bounds it.
  private limitOf(expr: AST.Expr, compared: ResolvedType | undefined): bigint | null {
    const value = this.evalComptimeExpr(expr)
    if (value?.kind === 'int') return value.value < 0n ? null : this.rangeBound(value.value + 1n, compared ? unsignedLimit(unwrap(compared)) : null, this.decided(expr))
    const type = this.exprTypes.get(expr)
    const t = type && unwrap(type)
    if (!t || t.kind !== 'primitive') return null
    const width = compared && unsignedLimit(unwrap(compared))
    const limit = unsignedLimit(t)
    return t.max ?? (limit !== null && width != null && limit < width ? limit : null)
  }

  private limitOfType(type: ResolvedType | undefined): bigint | null {
    const t = type && unwrap(type)
    return t?.kind === 'primitive' ? t.max ?? unsignedLimit(t) : null
  }

  // The type of a place that takes its type from its value: the plain one. The
  // one with the value's ranges is kept for an error to name (placeHint).
  private ranged = new WeakMap<AST.Expr, ResolvedType>()
  private placeType(type: ResolvedType, value: AST.Expr): ResolvedType {
    const plain = plainParts(type)
    if (plain !== type) this.ranged.set(addressedLiteral(value), type)
    return plain
  }
  // The value of a let, a global or a data with no type written
  private placeValues = new WeakMap<Symbol, AST.Expr>()
  private placedBy(name: string, value: AST.Expr): void {
    const sym = this.lookup(name)
    if (sym) this.placeValues.set(sym, ungrouped(value))
  }

  // Why an index or a value isn't known to be below `needed`, where the
  // source nearly says it is, and what to write instead
  private rangeHint(expr: AST.Expr, needed: bigint | undefined): string {
    return this.comparedHint(expr, needed) || this.placeHint(expr, needed)
  }

  // A place whose value had the range, and whose type was not written
  private placeHint(expr: AST.Expr, needed: bigint | undefined): string {
    const steps: (AST.IndexExpr | AST.MemberExpr)[] = []
    let e = ungrouped(expr)
    for (; e.kind === 'IndexExpr' || e.kind === 'MemberExpr'; e = ungrouped(e.object)) steps.unshift(e)
    const type = this.exprTypes.get(e)
    if (e.kind !== 'IdentExpr' || !type || needed === undefined) return ''
    const held = unwrap(type)
    const sym = this.lookup(e.name)
    const value = sym && this.placeValues.get(sym)
    const ranged = value && this.ranged.get(addressedLiteral(value.kind === 'UnaryExpr' ? value.operand : value))
    if (!ranged) return ''
    let part: ResolvedType | undefined = ranged
    for (const step of steps) {
      const of: ResolvedType | undefined = part && unwrap(part)
      const member = step.kind === 'MemberExpr' ? step.member : null
      if (member?.kind === 'deref') continue
      part = of?.kind === 'array' ? this.peelArraySize(of)
        : of?.kind === 'tuple' && member ? of.fields.find((f, i) => (member.kind === 'field' ? f.name === member.name : member.kind === 'index' && i === member.value))?.type : undefined
    }
    const bound = part && this.boundOf(part)
    if (!bound || bound > needed) return ''
    const written = this.defaultType(ranged)
    return `: '${e.name}' has the plain type of its value; to keep the range, write its type, ${e.name}: ${typeToString(held.kind === 'pointer' ? { ...held, pointee: written } : written)}`
  }

  // Why the comparison before it did not make `expr`, a place that doesn't
  // narrow, the index or the value below `needed` that it would make a
  // variable: the fix is a local, made before the comparison (#641). Empty
  // where there was none, or where the place may have been written since. The
  // local is written out only where it is sure to fit (copyOf).
  private comparedHint(expr: AST.Expr, needed: bigint | undefined): string {
    const e = ungrouped(expr)
    const key = this.placeKey(e)
    const type = this.exprTypes.get(e)
    const variable = this.partOf(e)
    if (key === null || needed === undefined || (variable && !(type && isSigned(type)))) return ''
    const sym = variable?.sym ?? this.lookup(keySteps(key)[0])
    let found: Compared | undefined
    for (const m of this.comparisons) {
      const c = m.get(key)
      if (c && c.sym === sym && c.bound <= needed && this.holdsAt(c, e.span.start)) found = c
    }
    if (!found) return ''
    const text = this.textOf(e) ?? key
    const shown = e.kind === 'IdentExpr' ? `'${text}'` : text
    const u = type && unwrap(type)
    if (type && !(u?.kind === 'primitive' && isUnsignedName(u.name))) {
      const to = u?.kind === 'primitive' && isSigned(u) ? `u${u.name.slice(1)}` : null
      const fix = to ? `: cast it to a ${to} before the comparison${this.copyOf(e, key, `${text} as ${to}`, found)}, and compare that with a ${to}` : ''
      return `: a comparison doesn't narrow ${shown}, of type ${typeToString(type)}: only an unsigned number has a range${fix}`
    }
    const why = e.kind === 'IdentExpr' ? `${shown}, a global, since a call could change it`
      : this.inMemory(e) ? `${shown}, ${e.kind === 'IndexExpr' ? 'an element' : 'a field'} in memory, since a call or a write through a pointer could change it`
      : `${shown}, ${this.lookup(writtenPath(e as AST.LValue)?.[0] ?? '')?.kind === 'global' ? 'part of a global, since a call could change it' : 'which is no variable'}`
    return `: a comparison doesn't narrow ${why}: copy it to a local before the comparison${this.copyOf(e, key, text, found)}, and compare that`
  }

  // The let to write before the comparison of a place, in parentheses. Empty
  // where it may not fit: where a call since may have changed the place, the
  // function compares it elsewhere too, or a let has no place before the
  // comparison (a while's, an elif's), or would read an element before what
  // the && before it asks of the index. Its name is one the function has
  // nowhere.
  private copyOf(e: AST.Expr, key: string, value: string, { called, frame }: Compared): string {
    const [compared, ...more] = frame?.compared?.get(key) ?? []
    const first = compared && this.stated.get(compared)
    const fits = first || (first === false && !value.includes('['))
    if (!frame || !compared || more.length > 0 || !fits || called <= e.span.start || value.includes('\n')) return ''
    let outer = frame
    while (outer.parent) outer = outer.parent
    const names = everyName(outer.owner)
    const free = (name: string) => !names.has(name) && !this.lookup(name) && !BUILTIN_NAMES.has(name)
    const field = e.kind === 'MemberExpr' && e.member.kind === 'field' ? e.member.name : null
    let local = [field, 'i', 'at', 'copy'].find((name) => name && free(name)) ?? 'copy2'
    for (let n = 3; !free(local); n++) local = `copy${n}`
    return ` (let ${local} = ${value})`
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

  private registerVar(sym: Symbol, name: string, at: number): void {
    const frame = this.frame
    if (!frame || (sym.kind !== 'local' && sym.kind !== 'param')) return
    const info: VarInfo = { v: { id: nextVarId++, name, type: sym.type }, frame, at }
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
      const found = /^(?:inline\s+)?func\s+/.exec(source.slice(base, base + 200))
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
    const written: WrittenParts = new Map()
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
      if (info && (target === null || assignsItsRoot(target, info.v.type))) addPart(written, info.v.id, (target && writtenPath(target)?.slice(1)) ?? [])
    }
    return { used, named, written, called }
  }

  // What a function captures and writes: what its body uses, and what the
  // functions it calls capture and write. In order: the variables of its own
  // functions, outer first and each in the order its text declares them.
  private orderCaptures(uses: CaptureUses): CaptureSets {
    const used = new Map(uses.used)
    const parts: WrittenParts = new Map()
    for (const sets of [uses.written, ...uses.called.map((c) => c.parts)]) {
      for (const [id, paths] of sets) for (const path of paths.values()) addPart(parts, id, path)
    }
    for (const sets of uses.called) for (const v of sets.captures) if (!used.has(v.id)) used.set(v.id, v)
    const key = (v: CapturedVar): [number, number] => {
      const info = this.varById.get(v.id)
      return info ? [info.frame.depth, info.at] : [Number.MAX_SAFE_INTEGER, 0]
    }
    const keyed = [...used.values()].map((v) => ({ v, k: key(v) }))
    keyed.sort((a, b) => a.k[0] - b.k[0] || a.k[1] - b.k[1])
    const captures = keyed.map(({ v }) => v)
    return { captures, writes: captures.filter((v) => parts.has(v.id)), parts }
  }

  // Its wasm function takes its parameters and the registers of what it
  // captures, and gives back its results and those of what it writes (N40)
  private checkCaptureRegisters(nested: NestedFunc): void {
    if (granted.level > 0) return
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
    // Its parameters take no def's name, as a function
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
      captures: sets.captures, writes: sets.writes, parts: sets.parts, parent: frame.owner, nameAt, sym,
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
    // Calls are put in where they stand only of a function of the module:
    // one in a body is compiled as any nested function is (3.5).
    if (decl.inline) this.error(decl.span.start, `an inline function is declared at module level, not inside ${where}`)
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

  // Index writes in the order they run (N18), which is the source's but for
  // return v when c, where c runs first. Reads in an assignment or call
  // precede the write. A loop or a repeat [v; N] can run its code again,
  // and any nested function can run after a later write, so these end
  // ranges at their entry instead.
  // A write is of a variable or of a part of it, as a path of names (t, .0),
  // and a part is written where it or anything it is a part of is.
  // A write to memory is one of IN_MEMORY, and a call one of CALLED. With
  // `within`, a write of a part of the part counts as well.
  private writes(region: unknown): (part: readonly string[][], at: number, within?: boolean) => number {
    // `last`: where the last function of the region that writes it is declared
    interface Written { at: number[]; last: number; parts: Map<string, Written> }
    const written: Written = { at: [], last: -1, parts: new Map() }
    const declarations: number[] = []
    const placeOf = (path: readonly string[]) => {
      let place = written
      for (const name of path) {
        const part: Written = place.parts.get(name) ?? { at: [], last: -1, parts: new Map() }
        place.parts.set(name, part)
        place = part
      }
      return place
    }
    const record = (path: readonly string[], at: number) => {
      const list = placeOf(path).at
      // Inside a sub-block a later declaration can move the cut back to
      // the first declaration. No query from outside starts between them.
      while (list.length && list[list.length - 1] >= at) list.pop()
      list.push(at)
    }
    type Write = (path: string[], at: number) => void
    // Functions in this block may not have been checked yet. Collect their
    // writes as we pass them, including calls of earlier nested functions.
    const locals = new Map<string, Iterable<string[]>>()
    const walk = (node: unknown, write: Write): void => {
      if (!node || typeof node !== 'object') return
      if (Array.isArray(node)) {
        const declared: string[] = []
        let first: number | undefined
        for (const n of node) {
          if (n?.kind !== 'FuncDecl') { walk(n, write); continue }
          first ??= n.span.start
          const found = new Map<string, string[]>()
          walk(n.body, (path) => found.set(path.join(''), path))
          const paths = [...found.values()]
          if (node === region) {
            declarations.push(n.span.start)
            for (const path of paths) placeOf(path).last = n.span.start
          } else for (const path of paths) write(path, first!)
          declared.push(n.ident)
          locals.set(n.ident, paths)
        }
        for (const name of declared) locals.delete(name)
        return
      }
      const n = node as AST.TestItem | AST.Expr
      // What runs more than once is a loop: [v; N] evaluates v N times
      const loop = n.kind === 'LoopStmt' || n.kind === 'WhileStmt' || n.kind === 'ForStmt' || n.kind === 'RepeatExpr'
      const inside: Write = loop ? path => write(path, n.span.start) : write
      // return v when c runs c before v, which is written first: what c
      // writes is written where the statement starts, and again where it
      // is, for what its being false narrows after it
      if (n.kind === 'ReturnStmt' && n.when && n.value) walk(n.when, path => inside(path, n.span.start))
      for (const child of codeEntries(node)) walk(child, inside)
      // A write through a pointer writes no variable but memory. (A variable
      // this region declares is not known yet: its write counts either way.)
      if (n.kind === 'AssignmentStmt') {
        const path = writtenPath(n.target)
        const sym = path && this.lookup(path[0])
        if (path && !(sym && (sym.kind === 'local' || sym.kind === 'param') && !assignsItsRoot(n.target, sym.type))) write([this.variableNamed(path[0]), ...path.slice(1)], n.span.end)
        const known = sym && (sym.kind === 'local' || sym.kind === 'param' || sym.kind === 'global') ? sym.type : null
        if (n.target.kind !== 'IdentPattern' && n.target.kind !== 'TuplePattern' && targetRoot(n.target) !== n.target && !(known && assignsItsRoot(n.target, known))) write([IN_MEMORY], n.span.end)
      }
      if (n.kind === 'PatternAssign') for (const p of setPatternNames(n.pattern)) write([this.variableNamed(p.name)], n.span.end)
      if (n.kind !== 'CallExpr') return
      const callee = n.callee.kind === 'IdentExpr' ? n.callee.name : n.callee.kind === 'MemberExpr' && n.callee.member.kind === 'field' ? n.callee.member.name : ''
      if (!/^[A-Z]/.test(callee) && (!BUILTIN_NAMES.has(callee) || this.lookup(callee))) write([CALLED], n.span.end)
      const call = (name: string) => {
        const local = locals.get(name)
        if (local) for (const path of local) write(path, n.span.end)
        else {
          const g = this.lookup(name)
          if (g?.kind === 'func' && g.sets) {
            for (const v of g.sets.writes) for (const path of g.sets.parts.get(v.id)?.values() ?? [[]]) write([v.name, ...path], n.span.end)
          }
        }
      }
      if (n.callee.kind === 'IdentExpr') call(n.callee.name)
      if (n.callee.kind === 'MemberExpr' && n.callee.member.kind === 'field') call(n.callee.member.name)
      for (const arg of n.args) if (arg.value?.kind === 'IdentExpr') call(arg.value.name)
    }
    walk(region, record)
    // The first of some offsets, in order, that is not before `at`
    const firstFrom = (list: readonly number[], at: number): number | undefined => {
      let [low, high] = [0, list.length]
      while (low < high) {
        const middle = (low + high) >> 1
        if (list[middle] < at) low = middle + 1
        else high = middle
      }
      return list[low]
    }
    return (part, at, within) => {
      let cut = Infinity
      let last = -1
      let places = [written]
      const meet = ({ at: list, last: declared }: Written) => {
        last = Math.max(last, declared)
        cut = Math.min(cut, firstFrom(list, at) ?? Infinity)
      }
      for (const names of part) {
        places = places.flatMap((place) => names.flatMap((name) => place.parts.get(name) ?? []))
        places.forEach(meet)
      }
      while (within && places.length) {
        places = places.flatMap((place) => [...place.parts.values()])
        places.forEach(meet)
      }
      // A guard can occur between declarations. Only the functions still
      // ahead of it count, starting at the first of those.
      const first = last >= at ? firstFrom(declarations, at) ?? Infinity : Infinity
      return Math.min(first, cut)
    }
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
    const mark = (valid: boolean) => () => {
      sym.valid = valid
    }
    if (sym.valid) marked(mark(true), mark(false))
    mark(false)()
  }

  // `limit`: the instance is one too many, or too large, which nothing in the
  // declaration can say.
  error(offset: number, message: string, notes?: NonNullable<TypeError['notes']>, limit = false): void {
    this.errorsReported++
    // In the body of a generic type, an error of the application being made
    const applying = offset < INSTANCE_STRIDE ? this.applyStack.at(-1) : undefined
    if (applying) {
      this.applyError ??= { offset, message }
      message = `${message}, in ${applying.shown}`
      const uses = applying.from.map((use) => ({ offset: use.offset, message: 'required from', ...(use.in === this || !use.in.filePath ? {} : { path: use.in.filePath }) }))
      notes = [...(notes ?? []), ...uses]
    }
    // Of a generic whose body was refused where it is declared, an instance
    // says only what its own arguments make wrong.
    const asked = offset >= INSTANCE_STRIDE ? this.instances[Math.floor(offset / INSTANCE_STRIDE) - 1] : undefined
    if (asked && !limit && this.saidByDeclaration(asked, offset)) return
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
      // (a declaration check says which of them it keeps, in any module)
      if (lookErrors) {
        lookErrors.push({ in: this, error })
        probeMade(undo)
      }
    }
    const inst = offset >= INSTANCE_STRIDE ? this.instances[Math.floor(offset / INSTANCE_STRIDE) - 1] : undefined
    if (inst) this.errorsIn.set(error, { inst, message })
  }

  // Whether an instance leaves an error at this offset to its generic's
  // declaration, which was refused: in a statement refused there, where it is
  // the same mistake or waits for it, and in one that neither its numbers nor
  // the functions it is given decide (reach.ts), as what its types decide is
  // asked at the declaration, of every type of the class.
  private saidByDeclaration(inst: Instance, offset: number): boolean {
    const said = this.refusedBodies.get(inst.of)
    if (!said) return false
    if (said.has(offset % INSTANCE_STRIDE)) return true
    const statement = statementAt(inst.decl, offset)
    if (statement === null) return false
    const start = offset - (offset % INSTANCE_STRIDE)
    if ([...said].some((at) => statementAt(inst.decl, start + at) === statement)) return true
    const params = genericParams(inst.of).filter((p) => p.comptime)
    inst.reach ??= numberReach(inst.decl, params, params.filter((p) => !isTypeParam(p)).map((p) => p.ident as string), (name) => this.resultSized(name))
    return inst.reach(statement) === 0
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

// The names inferBuiltin answers to (utils.ts, where the parser finds them too)
export { BUILTIN_NAMES }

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

// The expressions that are of the type of their parts, whatever type they
// are given: one that no number reaches asks nothing about one
const OWN_TYPED: ReadonlySet<string> = new Set(['CallExpr', 'BinaryExpr', 'IndexExpr', 'MemberExpr', 'CastExpr'])

// The numbers the declaration check of a generic gives a value parameter
// and a type parameter's size, and those it gives in another look, for what
// differs in a message (checkGenericBody)
const GRANTED = [8n, 3n]

// How a chain of instantiations that does not end goes: its first instances,
// and the first call on the way whose argument wrapped, which is most often
// where it was meant to end. `last` asked for one more, with `wrapped`.
function chainText(last: Instance, wrapped: string | null): string {
  const chain: Instance[] = []
  for (let inst: Instance | null = last; inst; inst = inst.from) chain.unshift(inst)
  const steps = chain.map((inst, i) => ({ label: inst.label, wrapped: i + 1 < chain.length ? chain[i + 1].wrapped : wrapped }))
  const at = steps.findIndex((step) => step.wrapped !== null)
  const shown = at < 0 ? steps.slice(0, CHAIN_SHOWN) : at <= CHAIN_SHOWN ? steps.slice(0, at + 1) : [...steps.slice(0, CHAIN_SHOWN - 1), null, steps[at]]
  return `${shown.map((step) => (step ? `${step.label}${step.wrapped && step === steps[at] ? `, where ${step.wrapped}` : ''}` : '…')).join(' → ')} → …`
}
const CHAIN_SHOWN = 3

// A number in a message, or what stands for one
const SHOWN_NUMBER = /(?<![A-Za-z_\d])(?:\d+|_)(?![A-Za-z_\d])/g
function withoutNumbers(message: string): string {
  return message.replace(SHOWN_NUMBER, '_')
}

// An error's message, given what the same error says where `names` are other
// numbers: a number that is not the same in both is none of the source's, and
// is shown as `_`.
function numbersOfOne(message: string, other: string, names: string[]): string {
  if (message === other) return message
  const theirs = other.match(SHOWN_NUMBER) ?? []
  let i = 0
  return `${message.replace(SHOWN_NUMBER, (n) => (theirs[i++] === n ? n : '_'))} (_ depends on ${names.join(' or ')})`
}

// The sample a value parameter is given, the j-th of its generic: apart
// from the others' (a - b is no sample 0), and of either order, so that
// a - b is negative in some samples only: a constant's type is its value's
function sampleOf(sample: bigint, j: number): bigint {
  return (sample % 2n === 0n ? sample * BigInt(j + 1) : (sample * 100n) / BigInt(j + 1)) + BigInt(j * 7)
}

// The innermost statement around an offset of a function's body; of one with a
// block in it, the part the offset is in (the condition of an if). Null
// outside the body.
function statementAt(decl: AST.FuncDecl, offset: number): unknown {
  let found: unknown = null
  const isBlock = (n: unknown) => (n as { kind?: string } | null)?.kind === 'Block'
  const visit = (node: unknown, statement: boolean): void => {
    if (Array.isArray(node)) {
      for (const n of node) visit(n, statement)
      return
    }
    if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return
    const { span } = node as { span?: AST.Span }
    if (span && (offset < span.start || offset > span.end)) return
    if (statement && !isBlock(node)) found = node
    const parts = Object.entries(node).filter(([key]) => key !== 'span')
    const holds = isBlock(node) || parts.some(([, value]) => isBlock(value))
    for (const [, value] of parts) visit(value, holds)
  }
  visit(decl.body, true)
  return found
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
function withParamsAs(type: ResolvedType, by: (param: ParamRT) => ResolvedType, depth = 0): ResolvedType {
  if (depth > 32) return type
  const t = unwrap(type)
  if (t.kind === 'param') return by(t)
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

// Whether `literal` is `expr` or a part of its value as it is written: in
// parentheses, a branch, a field or an element, and computed with nowhere
function isPartOf(expr: AST.Expr, literal: AST.LiteralExpr): boolean {
  switch (expr.kind) {
    case 'LiteralExpr': return expr === literal
    case 'GroupExpr': return isPartOf(expr.expr, literal)
    case 'IfExpr': return [expr.thenBranch, ...expr.elifs.map((arm) => arm.thenBranch), expr.else_].some((body) => {
      const value = body && bodyValue(body)
      return value ? isPartOf(value, literal) : false
    })
    case 'TupleExpr': return expr.elements.some((arg) => arg.value !== null && isPartOf(arg.value, literal))
    case 'ArrayExpr': return expr.elements.some((e) => isPartOf(e, literal))
    case 'RepeatExpr': return isPartOf(expr.value, literal)
    case 'UnaryExpr': return expr.op === '&' && isPartOf(expr.operand, literal)
    default: return false
  }
}

// Whether a float type, or each a type parameter may be, holds an integer
// constant written as a float
function floatsHold(constant: LiteralType, type: ResolvedType): boolean {
  const t = unwrap(type)
  const types = t.kind === 'param' ? classNumbers(t.class) ?? [] : [t]
  return constant.values.every((v) => types.every((to) => to.kind === 'primitive' && literalFits(comptimeFloat(Number(v)), to)))
}

// The operators a constant is computed with, through its branches
function operatorsOf(grouped: AST.Expr): string[] {
  const expr = ungrouped(grouped)
  switch (expr.kind) {
    case 'BinaryExpr': return [expr.op, ...operatorsOf(expr.left), ...operatorsOf(expr.right)]
    case 'UnaryExpr': return [expr.op, ...operatorsOf(expr.operand)]
    case 'IfExpr': return [expr.thenBranch, ...expr.elifs.map((arm) => arm.thenBranch), expr.else_].flatMap((body) => {
      const value = body && bodyValue(body)
      return value ? operatorsOf(value) : []
    })
    default: return []
  }
}

// How an integer constant is written as a float. Only a literal is written
// out: the value of an expression in its place would leave out what else the
// expression does, and 7 / 2 is 3 of integers and 3.5 of floats.
function asFloats(expr: AST.Expr, constant: LiteralType): string {
  if (ungrouped(expr).kind === 'LiteralExpr') return `write ${constant.values[0]}.0`
  const operators = operatorsOf(expr)
  const integers = operators.find((op) => !['+', '-', '*', '/'].includes(op))
  if (integers) return `floats have no '${integers}', so write the value as a float`
  return `write the literals it is made of as floats${operators.includes('/') ? ", whose '/' keeps the fraction" : ''}`
}

// A number, a type parameter or a pointer to one, with no number of its own
// (a range, a length) that a generic's check would take a sample for
function plainTarget(type: ResolvedType): boolean {
  const t = unwrap(type)
  if (type === RECOVERY) return false
  return t.kind === 'param' || (t.kind === 'primitive' && t.max === undefined) || (t.kind === 'pointer' && plainTarget(t.pointee))
}

// The types that the place of a constant with none written takes: any, an
// integer's of 32 bits (an index, a count), or what a cast to `to` converts
type TypesTaken = 'any' | '32 bits' | { cast: AST.CastExpr; to: ResolvedType }

// What to say of a pointer or slice to memory of no known size for a type
// parameter in it, which is of no class: it may be a function
function sizelessParam(type: ResolvedType): string | null {
  const t = unwrap(type)
  const memory = t.kind === 'pointer' ? t.pointee : t.kind === 'slice' ? t.element : t
  const param = heldIn(memory, (t): t is ParamRT => t.kind === 'param' && !t.class)
  return param && `${param.name} may be a function, which has no size in memory: give it a class, as in comptime ${param.name}: eq`
}

// Whether a type holds a type parameter, a generic's checked once (8.3)
function holdsParam(type: ResolvedType): boolean {
  return heldIn(type, (t): t is ParamRT => t.kind === 'param') !== null
}

// An operation may accept either arithmetic class (reference 8.3).
type ClassRequirement = TypeClass | 'int or float'

function operatorRequirement(op: string): ClassRequirement {
  if (op === '==' || op === '!=') return 'eq'
  if (COMPARISON_OPS.has(op)) return 'ord'
  return ['+', '-', '*', '/'].includes(op) ? 'int or float' : 'int'
}

function meetsRequirement(param: ParamRT, needed: ClassRequirement): boolean {
  return needed === 'int or float' ? param.class === 'int' || param.class === 'float' : inClass(param, needed)
}

function arithmeticHint(name: string): string {
  return `declare comptime ${name}: int or comptime ${name}: float`
}

// What a type parameter is told where it lacks the class an operation needs
function classNeeded(what: string, param: ParamRT, needed: ClassRequirement): string {
  const is = param.class ? `, and ${param.name} is ${param.class}` : ''
  if (needed === 'int or float') return `${what} needs ${param.name} to be ${needed}${is}: ${arithmeticHint(param.name)}`
  const both = including([param.class, needed])
  const fix = both ? `declare comptime ${param.name}: ${both}` : `no type is both ${param.class} and ${needed}`
  return `${what} needs ${param.name} to be ${needed}${is}: ${fix}`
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
  return inner === null ? null : `${inner} ${e.op} ${typeText(e.type)}`
}

// A value parameter as a look shows it: in the parameters of the generic whose
// body is looked at, where it is a generic type's and so given one of them
function paramText(literal: AST.LiteralExpr): string {
  return literal.amount?.().shown ?? '_'
}

function exprText(expr: AST.Expr): string | null {
  const all = (parts: (string | null)[]) => (parts.every((p) => p !== null) ? parts.join('') : null)
  switch (expr.kind) {
    case 'IdentExpr':
      return expr.name
    case 'LiteralExpr':
      if (sampledLook && expr.param) return paramText(expr)
      return expr.value.kind === 'int' && expr.value.radix === 10 ? String(expr.value.value) : null
    case 'AnnotationExpr': {
      // A value parameter, by its name in a look
      if (sampledLook && expr.expr.kind === 'LiteralExpr' && expr.expr.param) return paramText(expr.expr)
      const inner = exprText(expr.expr)
      return inner === null ? null : `${inner}:${typeText(expr.type)}`
    }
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
      if (sampledLook && expr.param) return paramText(expr)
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
      // A value parameter, by its name in a look
      if (sampledLook && expr.expr.kind === 'LiteralExpr' && expr.expr.param) return paramText(expr.expr)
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
        return /^\w+$/.test(text) ? `${type.name}#${text}` : `${type.name}#(${text})`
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
  if (!isConcreteType(wanted) || !isConcreteType(given)) return false
  if (canonicalKey(wanted) === canonicalKey(given)) return true
  if (granted.level > 0) {
    const same = (a: ResolvedField[], b: ResolvedField[]) => a.length === b.length && a.every((f, i) => typeEquals(f.type, b[i].type))
    const value = (returns: ResolvedField[]) => (returns.length === 1 ? returns[0].type : tuple(returns))
    return same(wanted.params, given.params) && typeEquals(value(wanted.returns), value(given.returns))
  }
  const asValue = ({ params, returns }: FuncRT) =>
    canonicalKey(func(params, [field(null, returns.length === 1 ? returns[0].type : tuple(returns))]))
  return asValue(wanted) === asValue(given)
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
  return from
}

// What constants next to a refused value are, as one: a constant number
// says nothing of the type (the refused value could be any number), so it is
// refused too; a tuple or an array literal of them is still a tuple or an
// array of that many, whose parts are refused. Null where they do not all
// have one shape, which is then their own mismatch.
function refusedShape(types: ResolvedType[]): ResolvedType | null {
  const [first] = types
  if (types.every(isLiteralType)) return RECOVERY
  if (first.kind === 'tuple') {
    const tuples = types.filter((t): t is TupleRT => t.kind === 'tuple' && t.fields.length === first.fields.length && t.fields.every((f, i) => f.name === first.fields[i].name))
    if (tuples.length !== types.length) return null
    const fields = first.fields.map((f, i) => ({ ...f, type: refusedShape(tuples.map((t) => t.fields[i].type)) }))
    return fields.every((f) => f.type) ? tuple(fields as typeof first.fields, first.extern) : null
  }
  if (first.kind === 'array') {
    const arrays = types.filter((t) => t.kind === 'array' && sameLength(t.sizes?.[0], first.sizes?.[0])) as (typeof first)[]
    if (arrays.length !== types.length) return null
    const element = refusedShape(arrays.map((a) => a.element))
    return element ? { ...first, element } : null
  }
  return null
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
  return type.kind === 'array' && holdsRefused(type.element)
}

// Whether a type is a constant's, or a tuple's or array literal's of
// constants alone: it has no type of its own, nor any part of it.
function onlyConstants(type: ResolvedType): boolean {
  if (isLiteralType(type)) return true
  if (type.kind === 'tuple') return type.fields.every((f) => onlyConstants(f.type))
  return type.kind === 'array' && onlyConstants(type.element)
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
  collect?: {
    flow: FlowInfo
    add(name: string, type: ResolvedType, site?: AST.Expr): void
    // The elements a literal for elements of the type written lays out
    length(element: AST.Type, site?: AST.Expr): number | null
  },
  site?: AST.Expr,
): void {
  const u = unwrap(actual)
  const fresh = (u.kind === 'pointer' || u.kind === 'slice') && collect && freshCells(site, collect.flow)
  switch (pattern.kind) {
    case 'TypeRef':
      if (!typeParams.includes(pattern.name) || bound.has(pattern.name) || isUnit(actual)) return
      if (collect) collect.add(pattern.name, actual, site)
      else if (isConcreteType(actual)) bound.set(pattern.name, actual)
      return
    case 'OptionalType':
      // ?T laid over a pointer or a slice, optional or not, gives T the plain
      // one. Over anything else it gives T that type, which ?T then says has
      // no none.
      matchType(pattern.type, isOptional(u) ? unwrapOptional(u) : actual, typeParams, bound, expand, expanding, collect, site)
      return
    case 'PointerType':
      // A many-pointer is not a pointer to something T could be: what it
      // points to is an array of unknown length, which is no type by itself.
      // Only [*]T matches it.
      if (u.kind === 'pointer' && !(u.pointee.kind === 'array' && u.pointee.sizes === null)) {
        if (fresh) {
          for (const cell of fresh) matchType(pattern.pointee, u.pointee, typeParams, bound, expand, expanding, collect, cell)
        } else matchType(pattern.pointee, u.pointee, typeParams, bound, expand, expanding)
      }
      return
    case 'IndexedType': {
      // [n] laid over an array of one length gives n that length: a value
      // array, or the array a pointer points to. A slice, a many-pointer, a
      // framed or packed array has no such length.
      const length = lengthName(pattern)
      if (length !== null && typeParams.includes(length) && !bound.has(length) && u.kind === 'array' && u.sizes?.length === 1 && typeof u.sizes[0] === 'number') {
        bound.set(length, comptimeInt(BigInt(collect?.length(pattern.element, site) ?? u.sizes[0])))
      }
      const element =
        u.kind === 'slice' || u.kind === 'array' ? u.element
        : pointeeArray(u)?.element ?? null
      if (element && (u.kind !== 'array' || pattern.size !== null)) {
        const rows = fresh || (u.kind === 'array' && isValueArray(u) ? [site] : null)
        if (collect && rows) {
          for (const item of rows.flatMap(row => elementSites(row, collect.flow))) matchType(pattern.element, element, typeParams, bound, expand, expanding, collect, item)
        } else matchType(pattern.element, element, typeParams, bound, expand, expanding)
      }
      return
    }
    case 'CompositeType':
      if (ungroupedType(pattern) !== pattern) {
        matchType(ungroupedType(pattern), actual, typeParams, bound, expand, expanding, collect, site)
      } else if (u.kind === 'tuple' && u.fields.length === pattern.fields.length) {
        // A field is laid over the argument's field of its name, which a
        // tuple literal with names gives in any order, or else over the
        // one at its place.
        pattern.fields.forEach((f, i) => {
          const named = f.ident ? u.fields.find((g) => g.name === f.ident) : undefined
          const member = named ?? u.fields[i]
          const values = collect ? fieldSites(site, u, member, collect.flow) : [undefined]
          for (const value of values) matchType(f.type, member.type, typeParams, bound, expand, expanding, collect, value)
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
      if (body) matchType(body, actual, typeParams, bound, expand, [...expanding, applied], collect, site)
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
    if (value.kind === 'int') bound.set(p.ident as string, sameAmount(comptimeInt(value.value), value))
  })
  const subst = boundParams(params, bound)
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

// The expressions through which `if let` and `??` check an index
const CHECKED_THROUGH = new Set<string>(['IndexExpr', 'SliceExpr', 'GroupExpr', 'AnnotationExpr'])

// [] needs an element type only where agreement left the set empty.
function emptyArrayIn(t: ResolvedType): boolean {
  if (isLiteralType(t)) return !t.values.length
  if (t.kind === 'array') return emptyArrayIn(t.element)
  if (t.kind === 'pointer') return emptyArrayIn(t.pointee)
  return t.kind === 'tuple' && t.fields.some(f => emptyArrayIn(f.type))
}

// The generic type and the arguments of each application of one
const applicationOf = new WeakMap<ResolvedType, { generic: Symbol; args: (ResolvedType | bigint | BrandFunc)[] }>()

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
    return floatText(expr.value.value)
  }
  return null
}

// The names a function declares for itself: parameters and locals.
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
// parameter, a type parameter, a local or a result field. Such a name is in no
// table of names, so looked up by name alone it would be taken for whatever
// else is spelled the same: a global, another function's local, a builtin.
// A generic type declares its type parameters and the fields of its body.
export function genericDeclaring(module: AST.Module, offset: number, name: string): AST.FuncDecl | AST.TypeFuncDecl | null {
  for (const decl of module.decls) {
    const item = decl.kind === 'ExportDecl' ? decl.item : decl
    if (offset < item.span.start || offset >= item.span.end) continue
    if (item.kind === 'FuncDecl' && isGenericDecl(item)) {
      // Match a field by its place in the result type, even inside a
      // nested tuple. Its spelling in the body can name a module symbol.
      const { start, end } = item.signature.output.span
      if (start <= offset && offset < end && fieldNamedAt(module, offset)) return item
      return localNames(item).has(name) ? item : null
    }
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

// Only a block body binds its result names. An arrow supplies the value directly.
function functionBindings({ signature: { input, output }, body }: Pick<AST.FuncDecl, 'signature' | 'body'>): AST.Field[] {
  const params = input.kind === 'CompositeType' ? input.fields : []
  return body.kind === 'Block' && output.kind === 'CompositeType' ? [...params, ...output.fields] : params
}

// What the tests of a module use, where they are not checked: the names they
// write, and where the defs whose values were put in them are declared. It is
// read off the syntax, so a test's own variable counts as a use of a
// declaration of its name.
function usedByTests(module: AST.Module): Set<string | number> {
  const used = new Set<string | number>()
  for (const test of module.decls) {
    if (test.kind !== 'TestDecl') continue
    for (const { name } of namesIn(test).names) used.add(name)
    for (const { decl, at } of module.defUses ?? []) if (at >= test.span.start && at < test.span.end) used.add(decl)
  }
  return used
}

// The names a declaration refers to, with where, and the names it declares.
// `called`: the name is what a call is of, f in f(a) or in x.f(a), which in a
// generic's body can be one function in one instance and another in the next.
function namesIn(decl: AST.FuncDecl | AST.TestDecl): { names: { name: string; offset: number; called: boolean }[]; locals: Set<string> } {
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
      case 'PatternAssign':
        for (const { name, at } of setPatternNames(n.pattern as AST.Pattern)) names.push({ name, offset: at, called: false })
        break
      case 'FuncDecl': {
        const d = node as AST.FuncDecl
        for (const field of functionBindings(d)) declares(field.ident)
        break
      }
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
  visit(decl)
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
      const value = respan(to, shift(n.span)) as AST.Expr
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
    if (to && !isTypeNode(to)) out.value = respan(to, shift(n.span))
  }
  // Keep the parsed operators around a substituted value. In -n asbits f32
  // the minus negates the float, even when n has become an integer literal.
  return out
}

// A copy of a node with every part of it at one place: a value parameter's
// number, `8:u32`, where its name was
function respan(node: unknown, span: AST.Span): unknown {
  if (Array.isArray(node)) return node.map((n) => respan(n, span))
  if (node === null || typeof node !== 'object' || node instanceof Uint8Array) return node
  // A type a type parameter was bound to is the type itself, not a copy
  if ((node as { kind?: string }).kind === 'BoundType') return { ...node, span }
  const out: Record<string, unknown> = {}
  for (const [k, v] of Object.entries(node)) out[k] = k === 'span' ? span : respan(v, span)
  return out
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
// In an instance, a value parameter is the typed literal of its number,
// `8:u32` as written by hand, with the type the parameter is declared with
// (8.7); while a call's arguments are found, and in a type's body, the
// number alone.
function valueLiteral(name: string, value: bigint, type: AST.Type | undefined, amount: Amount): AST.Expr {
  const span = { start: 0, end: 0 }
  const literal: AST.LiteralExpr = { kind: 'LiteralExpr', value: { kind: 'int', value, radix: 10 }, param: name, amount: () => amount, span }
  return type ? { kind: 'AnnotationExpr', expr: literal, type, span } : literal
}

// The least bytes a type has, for any number in it. A type parameter's is 1
// where it is a number, and may be 0 elsewhere: a [0]u8 has none.
function leastBytes(type: ResolvedType): bigint {
  const t = unwrap(type)
  if (t.kind === 'param') return classNumbers(t.class) ? 1n : 0n
  if (t.kind === 'array') {
    const length = amountOf(t).least()
    return length > 0n ? length * leastBytes(t.element) : 0n
  }
  if (t.kind === 'tuple') return t.fields.reduce((sum, f) => sum + leastBytes(f.type), 0n)
  return t.kind === 'primitive' || t.kind === 'pointer' || t.kind === 'slice' ? BigInt(byteSize(t) ?? 0) : 0n
}

// Takes a type to have at most `most` bytes, as every type an instance has
// does: the numbers of its lengths that would give it more are none's
function fitsIn(type: ResolvedType, most: bigint): void {
  const t = unwrap(type)
  if (t.kind === 'array') {
    const each = leastBytes(t.element)
    if (each > 0n) amountOf(t).atMost(most / each)
  } else if (t.kind === 'tuple') {
    const least = leastBytes(t)
    for (const f of t.fields) fitsIn(f.type, most - (least - leastBytes(f.type)))
  }
}

// What a comptime parameter's name is replaced by, for what is bound to it:
// a type is put in as itself, a number (held as an int(N) type while a call's
// arguments are found) as its literal.
function boundSubst(bound: ReadonlyMap<string, ResolvedType>, types?: ReadonlyMap<string, AST.Type>): Subst {
  return (name) => {
    const to = bound.get(name)
    if (!to) return undefined
    if (to.kind === 'comptime_int') return valueLiteral(name, to.values[0], types?.get(name), amountOf(to))
    return { kind: 'BoundType', name, type: to, span: { start: 0, end: 0 } }
  }
}

// The same for the parameters of a generic function or type: a value parameter
// is the typed literal of its number, with its declared type as the parameter
// list writes it, type parameters bound (8.7)
function boundParams(params: readonly AST.Field[], bound: ReadonlyMap<string, ResolvedType>): Subst {
  const types = new Map<string, AST.Type>()
  const subst = boundSubst(bound, types)
  for (const p of inTypeOrder(params)) {
    if (bound.get(p.ident as string)?.kind === 'comptime_int') types.set(p.ident as string, cloneAst(p.type, 0, subst) as AST.Type)
  }
  return subst
}

// Parameters in an order in which the type of each names only ones before it
// (`comptime m: u32#(n + 1)`, 8.7), and else as they are declared. Those whose
// types go round are left out (comptimeParamProblem refuses them).
function inTypeOrder(params: readonly AST.Field[]): AST.Field[] {
  const names = (p: AST.Field, of: readonly AST.Field[]) => !isTypeParam(p) && of.some((other) => other.comptime && holdsNode(p.type, (n) => namesParam(n, other.ident)))
  const ordered: AST.Field[] = []
  for (let left = [...params]; left.length > 0; ) {
    const next = left.filter((p) => !names(p, left))
    if (next.length === 0) break
    ordered.push(...next)
    left = left.filter((p) => !next.includes(p))
  }
  return ordered
}
function namesParam(node: { kind?: string; name?: unknown }, name: string | null): boolean {
  return (node.kind === 'IdentExpr' || node.kind === 'TypeRef') && node.name === name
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

export function editDistance(a: string, b: string): number {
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

// The comparison that holds where another is false, and the one that holds
// with its sides exchanged
const NEGATED: Readonly<Record<string, string>> = { '<': '>=', '<=': '>', '>': '<=', '>=': '<', '==': '!=', '!=': '==' }
const FLIPPED: Readonly<Record<string, string>> = { '<': '>', '<=': '>=', '>': '<', '>=': '<=', '==': '==' }
const COMPARISON_OPS: ReadonlySet<string> = new Set(['==', '!=', '<', '>', '<=', '>='])
// The literal of a value of the type whose every number is zero, where its
// leaves are all numbers: (0, 0) for (x: i32, y: i32), 0.0 for an f64.
function zeroLiteral(type: ResolvedType): string | null {
  const t = unwrap(type)
  if (t.kind === 'primitive') return isFloat(t) ? '0.0' : isInteger(t) ? '0' : null
  if (t.kind !== 'tuple' || !t.fields.length) return null
  const parts = t.fields.map((f) => zeroLiteral(f.type))
  if (parts.some((p) => p === null)) return null
  // (0) is a 0 in parentheses: a struct of one field names it
  if (parts.length === 1) return t.fields[0].name ? `(${t.fields[0].name}: ${parts[0]})` : null
  return `(${parts.join(', ')})`
}

// A struct as the unnamed tuple of its parts, where that is what it meets:
// names drop, and are never added (#624)
function namesDropped(type: ResolvedType, to: ResolvedType): ResolvedType {
  const t = unwrap(type)
  const u = unwrap(to)
  if (t.kind !== 'tuple' || u.kind !== 'tuple' || t.fields.length !== u.fields.length) return type
  const unnamed = u.fields.every((f) => f.name === null)
  return { ...t, fields: t.fields.map((f, i) => ({ ...f, name: unnamed ? null : f.name, type: namesDropped(f.type, u.fields[i].type) })) }
}

// Written text as an operand of a binary operator: in parentheses unless a
// name, a field or one group already
function asOperand(text: string): string {
  if (/^[\w.]+$/.test(text)) return text
  if (text.startsWith('(') && text.endsWith(')')) {
    let depth = 0
    for (let i = 0; i < text.length; i++) {
      if (text[i] === '(') depth++
      else if (text[i] === ')' && --depth === 0 && i < text.length - 1) return `(${text})`
    }
    return text
  }
  return `(${text})`
}

// The article before a type's name, as it is read: an i32, a u32, an F
function article(name: string): string {
  return /^[AEFHILMNORSX]\d*$|^[AEIOaeio]|^[if]\d/.test(name) ? 'an' : 'a'
}

// The operators whose operands meet at one number type, a float's included
const MIXING_OPS: ReadonlySet<string> = new Set(['+', '-', '*', '/', ...COMPARISON_OPS])
const SHIFT_OPS: ReadonlySet<string> = new Set(['<<', '>>', '<<<', '>>>'])
const BITWISE_OPS: ReadonlySet<string> = new Set(['&', '|', '^'])

// A single number or bool: what the arithmetic, bitwise and comparison
// operators work on.
function isScalar(t: ResolvedType): boolean {
  return t.kind === 'primitive' || isLiteralType(t)
}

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

// What `if let`, `??` and `== none` take by its type: a pointer or a slice,
// optional or not
function isPointerOrSlice(type: ResolvedType): boolean {
  const kind = unwrap(type).kind
  return kind === 'pointer' || kind === 'slice'
}

// Whether an expression, or any part of it, is a node `is` says it is.
// Every object of a tree of nodes, the insides of one where `visit` says so
function visitNodes(tree: unknown, visit: (node: object) => boolean): void {
  if (Array.isArray(tree)) for (const e of tree) visitNodes(e, visit)
  else if (tree !== null && typeof tree === 'object' && !(tree instanceof Uint8Array) && visit(tree)) {
    for (const [key, value] of Object.entries(tree)) if (key !== 'span') visitNodes(value, visit)
  }
}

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
    // The first argument of view(T, p) is a type.
    const call = n as Partial<AST.CallExpr>
    if (n.kind === 'CallExpr' && call.callee?.kind === 'IdentExpr' && call.callee.name === 'view') return unknownNames(call.args?.slice(1), found, skip)
    if (n.kind === 'CallExpr' && call.callee?.kind === 'IdentExpr' && BUILTIN_NAMES.has(call.callee.name)) return unknownNames(call.args, found, skip)
    for (const [key, value] of Object.entries(n)) if (key !== 'span' && key !== 'member') unknownNames(value, found, skip)
  }
  return found
}

// A disagreement belongs to the whole set, whatever order it was written in.
function typeNames(names: string[]): string {
  const unique = [...new Set(names)].sort()
  const last = unique.pop()
  return unique.length ? `${unique.join(', ')} and ${last}` : last ?? ''
}

function mismatch(types: ResolvedType[], other = 'cast one side explicitly'): string {
  const numbers = types.every(t => isNumeric(t) || isLiteralType(t))
  const fix = numbers ? 'write a cast, as in x as T' : other
  return `${typeNames(types.map(t => typeToString(t)))} (${fix})`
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
    return `operator '${op}' on ${typeToString(type)} is not supported yet`
  }
  return null
}

// An implicit conversion can always be written with as, even where
// a range proof lets it discard a register. Otherwise only a change
// of kind, a demotion or dropping high words needs a value conversion.
function valueConversion(from: ResolvedType, to: ResolvedType): boolean {
  if (isFloat(from) || isFloat(to)) return isFloat(from) !== isFloat(to) || (byteSize(from) ?? 0) > (byteSize(to) ?? 0)
  const target = unwrap(to)
  if (!isInteger(from) || !(isInteger(target) || target.kind === 'pointer' || target.kind === 'func')) return false
  return (byteSize(from) ?? 0) > Math.max(4, byteSize(to) ?? 0) && !typeAssignable(to, from)
}

// `written` is the operand's text, or '' where it is not shown: a fix is
// then said in words, and an example stands for it with x.
// `forClass`: the types are those of a type parameter's class, and a fix
// is one that holds for each of them.
function castProblem(from: ResolvedType, to: ResolvedType, op: AST.Conversion, written: string, writtenTarget = typeToString(to), forClass = false): string | null {
  const x = written || 'x'
  const f = unwrap(from)
  const t = unwrap(to)
  const single = (x: ResolvedType) => x.kind === 'primitive' || x.kind === 'pointer' || x.kind === 'func'
  const source = typeToString(from)
  const target = typeToString(to)
  const cannot = `cannot cast ${source} to ${target}`
  if (op === 'to' && !isNumeric(t) && t.kind !== 'pointer' && !(t.kind === 'param' && classNumbers(t.class))) {
    return `the target of 'to' must be a number or pointer type, got ${target}`
  }
  // One keyword must work for the entire class (8.3).
  if (f.kind === 'param' || t.kind === 'param') {
    if (typeEquals(f, t) && (op === 'as' || op === 'to')) return null
    const numbered = (x: ResolvedType) => (x.kind === 'param' ? classNumbers(x.class) !== null : x.kind === 'primitive' && !isBool(x))
    // A number of the class is no bool: what test is meant is the program's
    if (f.kind === 'param' && numbered(f) && isBool(t)) return `${cannot}: compare it instead (${asOperand(x)} != ${f.class === 'float' ? '0.0' : '0'})`
    // A function type's value is an i32, as an address is
    const address = (x: ResolvedType) => x.kind === 'pointer' || x.kind === 'func'
    if ((numbered(f) || isBool(f) || address(f)) && (numbered(t) || address(t))) {
      const each = (x: ResolvedType): ResolvedType[] => (x.kind === 'param' ? (classNumbers(x.class) ?? []) : [x])
      for (const a of each(f)) {
        for (const b of each(t)) {
          const problem = castProblem(a, b, op, written, writtenTarget, true)
          if (!problem) continue
          const why = problem.includes(':') ? problem.slice(problem.indexOf(':')) : ''
          return `${cannot} where ${f.kind === 'param' ? f.name : (t as ParamRT).name} is ${typeToString(f.kind === 'param' ? a : b)}${why}`
        }
      }
      return null
    }
    const param = (f.kind === 'param' ? f : t) as ParamRT
    return `${cannot}: a type parameter casts to and from a number where it is int or float${classNumbers(param.class) === null ? `: ${arithmeticHint(param.name)}` : ''}`
  }
  const what = `${written ? `${written} ${op} ${target}` : `'${op} ${target}'`} on ${article(source)} ${source}`
  if (op === 'asbits') {
    if (((isFloat(f) && isInteger(t)) || (isInteger(f) && isFloat(t))) && byteSize(f) === byteSize(t)) return null
    return `${cannot} with asbits: asbits needs a float and an integer of the same width`
  }
  if (op === 'within') {
    if (isFloat(f) && isInteger(t)) {
      const size = byteSize(t)
      const max = t.kind === 'primitive' ? t.max : undefined
      if (max !== undefined && size && size <= 8) {
        // Saturate to the type with no range, then to the range: min's result
        // has it, and only a narrow type is cast to
        const wide = size === 8 ? 'u64' : 'u32'
        const bound = /^u\d+#([(a-z].*)$/s.exec(writtenTarget)?.[1]
        const saturated = `min(${x} within ${wide}, ${bound ? `${bound} - 1` : max - 1n})${size < 4 ? ` as ${writtenTarget}` : ''}`
        return `${what} has no wasm instruction: saturate to ${wide}, then to ${target}'s range, ${saturated}`
      }
      if (size === 4 || size === 8) return null
      if (size && size < 4) {
        // Saturate to 32 bits, then to the narrow type's range: a narrowing of
        // the 32-bit result alone would wrap.
        const bits = size * 8
        const saturated = isSigned(t)
          ? `max(min(${x} within i32, ${2 ** (bits - 1) - 1}), ${-(2 ** (bits - 1))})`
          : `min(${x} within u32, ${2 ** bits - 1})`
        return `${what} has no wasm instruction: saturate to 32 bits, then to ${target}'s range, ${saturated} as ${target}`
      }
    }
    return `${what} is invalid: within takes a float to i32, u32, i64 or u64`
  }
  // A pointer to a fixed array supplies the length of a slice just as
  // it does implicitly. Other aggregates must already have the same shape.
  if (f.kind === 'pointer' && t.kind === 'slice' && typeAssignable(to, from)) return null
  // An enum is cast to its own type alone: it is no number, and no number
  // is one of its values.
  if (f.kind === 'enum' || t.kind === 'enum') {
    if (f.kind === 'enum' && t.kind === 'enum' && typeEquals(f, t)) return null
    return f.kind === 'enum' ? `${cannot}: an enum is no number; take it apart with if let` : `${cannot}: an enum value is made by naming its variant`
  }
  // No number is an optional: none is written none (reference 2.5)
  if (isOptional(t) && f.kind !== 'pointer' && f.kind !== 'slice') {
    // (to makes an address of every integer: of a class's, of each)
    const cast = forClass || valueConversion(f, t) ? 'to' : 'as'
    return `${cannot}: none is written none${t.kind === 'pointer' && isInteger(f) ? `, and an address is made a plain pointer, ${x} ${cast} ${typeToString(unwrapOptional(t))}` : ''}`
  }
  // A ?*T is no number: whether it is none is part of it
  if (f.kind === 'pointer' && isOptional(f) && isBool(t)) return `${cannot}: compare it with none instead (${x} != none)`
  if (f.kind === 'pointer' && isOptional(f) && t.kind !== 'pointer') return `${cannot}: it may be none — resolve it with 'if let' or '??' first`
  if (!single(f) || !single(t)) {
    const same = !single(f) && !single(t) && typeAssignable(to, from) && sameRepresentation(f, t)
    return same ? null : cannot
  }
  const wide = (x: ResolvedType) => x.kind === 'primitive' && (byteSize(x) ?? 0) >= 16
  if ((wide(f) && isFloat(t)) || (isFloat(f) && wide(t))) return `${cannot}: not supported yet`
  // An address is no float (#200), and an optional pointer may be none (#199)
  if (f.kind === 'pointer' && isFloat(t)) return `${cannot}: an address is no float — cast through u32, (${x} as u32) to ${writtenTarget}`
  if (isFloat(f) && t.kind === 'pointer') return `${cannot}: an address is no float — cast through u32, (${x} to u32) as ${writtenTarget}`
  // A function type's value is an i32 as an address is: no float either
  if (f.kind === 'func' && isFloat(t)) return `${cannot}: a function type's value is no float — cast through u32, (${x} as u32) to ${writtenTarget}`
  if (isFloat(f) && t.kind === 'func') return `${cannot}: a function type's value is no float — cast through u32, (${x} to u32) as ${writtenTarget}`
  if (f.kind === 'pointer' && isOptional(f) && t.kind === 'pointer' && !isOptional(t)) {
    return `${cannot}: it may be none — resolve it with 'if let' or '??' first`
  }
  // A bool is 0 or 1. Cutting a number down to its low bits doesn't make one
  // (256 isn't false), and which test is meant is for the program to say.
  // (an address compares with 0 as the number it is)
  const operand = asOperand(x)
  if (isBool(t) && (f.kind === 'pointer' || f.kind === 'func')) return `${cannot}: compare its address instead ((${x} as u32) != 0)`
  if (isBool(t) && !isBool(f)) return `${cannot}: compare it instead (${operand} != ${isFloat(f) ? '0.0' : '0'})`
  if (op === 'as' && valueConversion(f, t)) {
    // A function type occupies an i32, but cannot itself follow to.
    const fix = !written ? `write 'to' instead of 'as'${t.kind === 'func' ? ', to u32, then as the function type' : ''}`
      : t.kind === 'func'
      ? `write (${x} to u32) as ${writtenTarget}`
      : `write ${x} to ${writtenTarget}`
    const why = isInteger(f) && !isFloat(t)
      ? `drops its high ${8 * ((byteSize(f) ?? 0) - Math.max(4, byteSize(t) ?? 0))} bits`
      : isFloat(f) && isFloat(t) ? 'rounds to f32' : 'changes the kind of number'
    return `${what} ${why}: ${fix}`
  }
  return null
}

function numberValue(value: LiteralValue): NumericValue {
  return typeof value === 'bigint' ? { kind: 'int', value } : { kind: 'float', value }
}

type FloatValue = Extract<NumericValue, { kind: 'float' }>

// Wasm neg, abs and copysign touch only the sign bit. In particular they
// never quiet a signalling NaN, even when it supplies the sign.
function negative(value: FloatValue): boolean {
  const bits = value.nanBits
  if (bits !== undefined) return (bits >> (bits <= 0xffffffffn ? 31n : 63n)) !== 0n
  return value.value < 0 || Object.is(value.value, -0)
}

function withSign(value: FloatValue, minus: boolean): FloatValue {
  if (negative(value) === minus) return value
  const bits = value.nanBits
  if (bits !== undefined) return { ...value, nanBits: bits ^ (1n << (bits <= 0xffffffffn ? 31n : 63n)) }
  return { kind: 'float', value: -value.value, f32: -f32Of(value) }
}

// Why what is written for a number is none (noNumber)
interface NoNumber { kind: 'none'; why: string }
const noNumberText = (what: string, none: NoNumber | null): string => (none && none.why !== 'divides by zero' ? none.why : `${what} divides by zero`)

// The operations whose result on whole numbers depends on no width (exactly)
const EXACT_OPERATORS = new Set<string>(['+', '-', '*', '/', '%', '<<', '>>', '&', '|', '^'])
const EXACT_BUILTINS = new Set<string>(['min', 'max', 'abs'])

function evaluatesToNone(op: string, l: bigint, r: bigint): boolean {
  if (op === '/' || op === '%') return r === 0n
  return op === '<<' ? r < 0n || (l !== 0n && r >= INTEGER_LITERAL_RANGE.bits) : op === '>>' && r < 0n
}

function evaluate(op: string, a: ComptimeValue | null, b?: ComptimeValue | null, type?: ResolvedType): NumericValue | null {
  if (!a || (a.kind !== 'int' && a.kind !== 'float')) return null
  if (b === undefined) {
    if (op === '-') return a.kind === 'int' ? numberValue(-a.value) : withSign(a, !negative(a))
    if (op === '~' && a.kind === 'int') return numberValue(~a.value)
    if (op === 'abs') return a.kind === 'int' ? numberValue(a.value < 0n ? -a.value : a.value) : withSign(a, false)
    return null
  }
  if (!b || (b.kind !== 'int' && b.kind !== 'float')) return null
  if (a.kind === 'int' && b.kind === 'int') {
    let l = a.value, r = op === '<<' || op === '>>' ? shiftCount(b.value, type) : b.value
    // Where the numbers are granted, an operation that has no value with the
    // ones it is looked at with has one with others
    if (granted.level === 2 && evaluatesToNone(op, l, r)) [l, r] = [1n, 1n]
    switch (op) {
      case '+': return numberValue(l + r)
      case '-': return numberValue(l - r)
      case '*': return numberValue(l * r)
      case '/': return r ? numberValue(l / r) : null
      case '%': return r ? numberValue(l % r) : null
      case '&': return numberValue(l & r)
      case '|': return numberValue(l | r)
      case '^': return numberValue(l ^ r)
      case '<<':
        if (r < 0n || (l && r >= INTEGER_LITERAL_RANGE.bits && (!type || isLiteralType(type)))) return null
        return numberValue(l << r)
      case '>>': return r >= 0n ? numberValue(l >> r) : null
      case 'min': return numberValue(l < r ? l : r)
      case 'max': return numberValue(l > r ? l : r)
      default: return null
    }
  }
  if (a.kind !== 'float' || b.kind !== 'float') return null
  if (op === 'copysign') return withSign(a, negative(b))
  // Arithmetic may choose a quiet NaN. Propagate the first NaN's payload
  // instead of letting the host's number representation choose one.
  const bits = a.nanBits ?? b.nanBits
  if (bits !== undefined && ['+', '-', '*', '/', 'min', 'max'].includes(op)) {
    const quiet = 1n << (bits <= 0xffffffffn ? 22n : 51n)
    return { kind: 'float', value: NaN, nanBits: bits | quiet }
  }
  const l = a.value, r = b.value
  switch (op) {
    case '+': return numberValue(l + r)
    case '-': return numberValue(l - r)
    case '*': return numberValue(l * r)
    case '/': return numberValue(l / r)
    case 'min': return numberValue(Math.min(l, r))
    case 'max': return numberValue(Math.max(l, r))
    default: return null
  }
}

// The array literal of one value, as a cell of it is laid out
export function oneElement(value: AST.Expr): AST.ArrayExpr {
  return { kind: 'ArrayExpr', elements: [value], span: value.span }
}

// Whether a value is known only once the module is laid out
export function isAddress(value: StoredValue): value is AddressValue {
  return value.kind === 'data_ptr' || value.kind === 'laid'
}

type StoredNumber = NumericValue | AddressValue

// The address of none
const NO_ADDRESS: NumericValue = { kind: 'int', value: 0n }

// Whether an expression is none, whatever it is cast to
function isNoneValue(expr: AST.Expr): boolean {
  let e = ungrouped(expr)
  while (e.kind === 'CastExpr' || e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
  return isNoneLiteral(e)
}

function isStoredNumber(value: StoredValue): value is StoredNumber {
  return value.kind === 'int' || value.kind === 'float' || isAddress(value)
}

// A value where each data (by id) lies at the address `place` gives
export function settled(value: StoredNumber, place: (id: number) => number): NumericValue {
  if (value.kind === 'data_ptr') return { kind: 'int', value: relocated(value, place(value.id)) }
  return value.kind === 'laid' ? value.at(place) : value
}

// What `work` makes of a value, once it is known where it is an address
function deferred(value: StoredNumber, work: (known: NumericValue) => NumericValue): StoredNumber {
  return isAddress(value) ? { kind: 'laid', at: (place) => work(settled(value, place)) } : work(value)
}

// The address `work` makes of an address, in 32-bit words
function addressWith(address: StoredNumber, work: (ptr: bigint) => bigint): AddressValue & { kind: 'laid' } {
  return {
    kind: 'laid',
    at: (place) => {
      const known = settled(address, place)
      return known.kind === 'int' ? { kind: 'int', value: work(NUMBERS.num(known.value)) } : known
    },
  }
}

// evaluate, where no value is an address
function evaluateNumbers(op: string, a: StoredValue | null, b?: StoredValue | null, type?: ResolvedType): ComptimeValue | null {
  return (a && isAddress(a)) || (b && isAddress(b)) ? null : evaluate(op, a, b as ComptimeValue | null | undefined, type)
}

// evaluate, of addresses too: their operation is done once they are known.
// One that could trap then, or has no value, is not known to be constant: an
// integer division takes a divisor that is known and neither 0 nor -1, a shift
// a count that is known.
function evaluateLaid(op: string, a: StoredValue | null, b?: StoredValue | null, type?: ResolvedType): StoredValue | null {
  if (!a || b === null || !isStoredNumber(a) || (b && !isStoredNumber(b)) || (!isAddress(a) && !(b && isAddress(b)))) return evaluateNumbers(op, a, b, type)
  if ((op === '/' || op === '%') && !(b && settled(b, () => 8).kind === 'float') && !(b?.kind === 'int' && b.value !== 0n && b.value !== -1n)) return null
  if ((op === '<<' || op === '>>') && b?.kind !== 'int') return null
  const at = (place: (id: number) => number) => evaluate(op, settled(a, place), b && settled(b, place), type)
  return at(() => 8) && { kind: 'laid', at: (place) => at(place) as NumericValue }
}

// Interpret the address as cast before either initializer widens it.
function relocated(value: StoredValue & { kind: 'data_ptr' }, ptr: number): bigint {
  return BigInt(value.signed ? ptr | 0 : ptr >>> 0)
}

// A constant as a type holds it: an integer wrapped to the type's width and
// sign, a float rounded to it. Any other type holds the value as it is.
function constantIn(value: ComptimeValue, type: ResolvedType): ComptimeValue
function constantIn(value: StoredValue, type: ResolvedType): StoredValue
function constantIn(value: StoredValue, type: ResolvedType): StoredValue {
  const t = unwrap(type)
  if (value.kind === 'data_ptr' && t.kind === 'primitive' && (t.name === 'i32' || t.name === 'u32')) {
    return { ...value, signed: t.name === 'i32' }
  }
  if (isAddress(value) && t.kind === 'primitive' && !isBool(t)) return deferred(value, (known) => constantIn(known, type) as NumericValue)
  if (t.kind !== 'primitive' || isBool(t) || (value.kind !== 'int' && value.kind !== 'float')) return value
  if (isFloat(t)) {
    if (value.kind !== 'float') return value
    if (value.nanBits !== undefined) return { ...value, nanBits: nanBitsAt(value.nanBits, t.name === 'f32') }
    return { kind: 'float', value: t.name === 'f32' ? f32Of(value) : value.value }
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

// JS may quiet a signalling NaN or discard its payload. Keep the original
// bits for a subsequent reinterpretation, a data cell or a wasm constant.
function reinterpret(value: NumericValue, to: ResolvedType): ComptimeValue {
  const view = new DataView(new ArrayBuffer(8))
  const single = byteSize(to) === 4
  if (value.kind === 'int') {
    const bits = BigInt.asUintN(single ? 32 : 64, value.value)
    if (single) view.setUint32(0, Number(bits))
    else view.setBigUint64(0, bits)
    const n = single ? view.getFloat32(0) : view.getFloat64(0)
    return Number.isNaN(n) ? { kind: 'float', value: n, nanBits: bits } : numberValue(n)
  }
  if (single) view.setFloat32(0, value.value)
  else view.setFloat64(0, value.value)
  return constantIn(numberValue(value.nanBits ?? (single ? BigInt(view.getUint32(0)) : view.getBigUint64(0))), to)
}

// Truncate into the wasm register before taking a narrower view. The
// exclusive upper bound is exact even for u64, whose maximum isn't an f64.
function truncated(n: number, to: ResolvedType, saturate: boolean): ComptimeValue | null {
  const whole = Math.trunc(n)
  const bits = (byteSize(to) ?? 4) > 4 ? 64 : 32
  const [low, high] = isSigned(to) ? [-(2 ** (bits - 1)), 2 ** (bits - 1)] : [0, 2 ** bits]
  if (whole >= low && whole < high) return constantIn(numberValue(BigInt(whole)), to)
  if (!saturate) return null
  return numberValue(Number.isNaN(whole) ? 0n : whole < low ? BigInt(low) : BigInt(high) - 1n)
}

// What a cast makes of a constant: the value its conversion gives at run
// time (10.2). Null where there isn't one to give: a float outside the
// integer type traps. A cast to a pointer is storage's (addressForm).
function castConstant(value: ComptimeValue, to: ResolvedType, op: AST.Conversion): ComptimeValue | null
function castConstant(value: StoredValue, to: ResolvedType, op: AST.Conversion): StoredValue | null
function castConstant(value: StoredValue, to: ResolvedType, op: AST.Conversion): StoredValue | null {
  const t = unwrap(to)
  if (t.kind === 'pointer') return null
  if (isAddress(value)) {
    if (value.kind === 'data_ptr' && holdsAddress(t)) return constantIn(value, to)
    const sample = settled(value, () => 8)
    // One worked out as a float may not fit an integer type: it could trap
    if ((sample.kind === 'float' && !isFloat(t) && op !== 'within') || !castConstant(sample, to, op)) return null
    return deferred(value, (known) => castConstant(known, to, op) as NumericValue)
  }
  if (isBool(t)) return value.kind === 'bool' ? value : null
  if (op === 'asbits' && (value.kind === 'int' || value.kind === 'float')) return reinterpret(value, to)
  if (isFloat(t) && value.kind === 'float' && value.nanBits !== undefined) return constantIn(value, to)
  // A float operand of no type of its own (a literal, an untyped def) is an
  // f64 at run time, which the cast rounds: its f32 is that of the f64, not
  // the one nearest its decimals (decimalF32). One typed f32 is already
  // that f32.
  const number: ComptimeValue = value.kind === 'bool' ? { kind: 'int', value: value.value ? 1n : 0n } : value.kind === 'float' ? { kind: 'float', value: value.value } : value
  if (number.kind === 'int' && t.kind === 'primitive' && isFloat(t)) {
    return { kind: 'float', value: t.name === 'f32' ? nearestF32(number.value) : Number(number.value) }
  }
  if (number.kind === 'float' && !isFloat(t)) {
    return truncated(number.value, to, op === 'within' || granted.level === 2)
  }
  return constantIn(number, to)
}

// Literal shifts are exact. A concrete shift uses the low bits of the
// count, in the same 32-bit minimum width as wasm.
function shiftCount(count: bigint, type?: ResolvedType): bigint {
  if (!type || !isInteger(type)) return count
  const width = Math.max(4, byteSize(type) ?? 4) * 8
  return count & BigInt(width - 1)
}

// Whether a type holds an address whole: a pointer, or a 32-bit integer.
function holdsAddress(t: ResolvedType): boolean {
  return t.kind === 'pointer' || (t.kind === 'primitive' && (t.name === 'i32' || t.name === 'u32'))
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

// Whether a value of one type passes for the other with its bytes in memory
// as they are: a []T for a ?[]T, a *mut T for a *T, a u8#4 for a u8. A copy
// of elements is then the bytes (#624).
function sameBytes(from: ResolvedType, to: ResolvedType): boolean {
  return typeAssignable(to, from) && sameLayout(from, to)
}

// Whether two types lie alike in memory, part by part: each part at the same
// offset, of the same size and name, and a number of the same type, so the
// bytes of one read as the other give the same values
function sameLayout(from: ResolvedType, to: ResolvedType): boolean {
  const a = unwrap(from)
  const b = unwrap(to)
  const size = byteSize(a)
  if (size === null || (granted.level === 0 && size !== byteSize(b))) return false
  if (a.kind === 'primitive' || b.kind === 'primitive') return a.kind === 'primitive' && b.kind === 'primitive' && a.name === b.name
  if (a.kind === 'tuple' || b.kind === 'tuple') {
    if (a.kind !== 'tuple' || b.kind !== 'tuple' || !!a.extern !== !!b.extern || a.fields.length !== b.fields.length) return false
    // (names never drop in memory)
    return a.fields.every((f, i) => f.name === b.fields[i].name && sameLayout(f.type, b.fields[i].type))
  }
  if (a.kind === 'array' || b.kind === 'array') return a.kind === 'array' && b.kind === 'array' && sameLayout(a.element, b.element)
  return sameRepresentation(a, b)
}

function sameRepresentation(from: ResolvedType, to: ResolvedType): boolean {
  const a = unwrap(from)
  const b = unwrap(to)
  // A slice is two values, a pointer one
  if ((a.kind === 'slice') !== (b.kind === 'slice')) return maybeSlices(a, b)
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

// The leaves of one choice and the nested expressions awaiting its type.
type Choice = { branches: Branch[]; nodes: AST.Expr[] }
type Branch = { body: AST.FuncBody | AST.Expr; type: ResolvedType }

// A name a pattern binds: its type, and where it is written
type Binding = { name: string; type: ResolvedType; at: number }

// The reachable bodies of a complete chain. A test that exits cuts
// off both its own body and the rest of the chain.
function completeBranches(expr: AST.IfExpr, flow: FlowInfo): AST.Block[] | null {
  if (!expr.else_ && !flow.exhaustive.has(expr)) return null
  const branches = [expr.thenBranch, ...expr.elifs.map(arm => arm.thenBranch)]
  if (expr.else_) branches.push(expr.else_)
  return branches.slice(0, flow.exitingCondition.get(expr))
}

function isCellLiteral(e: AST.Expr): boolean {
  return e.kind === 'ArrayExpr' || e.kind === 'RepeatExpr' || e.kind === 'LiteralExpr' || e.kind === 'TupleExpr' || isLiteralNumber(e)
}

// The operators that make a number of numbers
const NUMBER_OPS: ReadonlySet<string> = new Set(['+', '-', '*', '/', '%', ...SHIFT_OPS, ...BITWISE_OPS])

// A number written out, or one that operators make of numbers written out
// (`5`, `-(2 * 3)`, `1 << 40`): it reads nothing and calls nothing, and its
// value is the one exact value of its literal type. Under & it is a literal,
// laid out as the number it is: `&(1 << 40)` is `&1099511627776`.
function isLiteralNumber(expr: AST.Expr): boolean {
  const e = ungrouped(expr)
  if (e.kind === 'LiteralExpr') return e.value.kind === 'int' || e.value.kind === 'float'
  if (e.kind === 'UnaryExpr') return (e.op === '-' || e.op === '~') && isLiteralNumber(e.operand)
  return e.kind === 'BinaryExpr' && NUMBER_OPS.has(e.op) && isLiteralNumber(e.left) && isLiteralNumber(e.right)
}

// Follow the producers of a value through register projections and choices.
// An existing variable or memory load ends the search.
function producers(site: AST.Expr, flow: FlowInfo): AST.Expr[] {
  const e = ungrouped(site)
  if (e.kind === 'IfExpr') {
    const branches = completeBranches(e, flow)
    if (branches) return branches.flatMap(body => {
      const tail = bodyValue(body)
      return bodyTerminates(body, flow) ? [] : tail ? producers(tail, flow) : [e]
    })
  }
  if (e.kind === 'MemberExpr' || e.kind === 'IndexExpr') {
    return producers(e.object, flow).flatMap(object => {
      if (e.kind === 'MemberExpr' && object.kind === 'TupleExpr') {
        const m = e.member
        const field = m.kind === 'index' ? object.elements[m.value] : m.kind === 'field' && object.elements.find(f => f.name === m.name)
        const value = field && argValue(field)
        if (value) return producers(value, flow)
      }
      if (e.kind === 'IndexExpr') {
        if (object.kind === 'RepeatExpr') return producers(object.value, flow)
        if (object.kind === 'ArrayExpr') return object.elements.flatMap(element => producers(element, flow))
      }
      return [e]
    })
  }
  return [e]
}

// The literals that produce a tuple, where nothing else does
function tupleLiterals(site: AST.Expr | undefined, flow: FlowInfo): AST.TupleExpr[] | undefined {
  const of = site ? producers(site, flow) : []
  return of.length && of.every(e => e.kind === 'TupleExpr') ? of : undefined
}

// The expressions that give the elements of an array, or one of the fields
// of a tuple: those of each literal that produces it. What is produced any
// other way, or is empty, still contributes its type, with no expression.
function elementSites(site: AST.Expr | undefined, flow: FlowInfo): (AST.Expr | undefined)[] {
  return partSites(site, flow, row =>
    row.kind === 'RepeatExpr' ? [row.value] : row.kind === 'ArrayExpr' && row.elements.length ? row.elements : [undefined])
}

function fieldSites(site: AST.Expr | undefined, of: TupleRT, field: ResolvedField, flow: FlowInfo): (AST.Expr | undefined)[] {
  return partSites(site, flow, literal => {
    if (literal.kind !== 'TupleExpr') return [undefined]
    const part = literal.elements.find(e => e.name !== null && e.name === field.name) ?? literal.elements[of.fields.indexOf(field)]
    return [part && argValue(part)]
  })
}

function partSites(site: AST.Expr | undefined, flow: FlowInfo, parts: (literal: AST.Expr) => (AST.Expr | null | undefined)[]): (AST.Expr | undefined)[] {
  const found = site ? producers(site, flow).flatMap(parts).map(e => e ? ungrouped(e) : undefined) : []
  return found.length ? found : [undefined]
}

// What an address of several elements leads to: the type of each, and how
// many, where the type says it
function rowOf(type: ResolvedType): { element: ResolvedType; length?: number } | null {
  const t = unwrap(type)
  if (t.kind === 'slice') return { element: t.element }
  const row = pointeeArray(t)
  return row?.sizes?.length === 1 && typeof row.sizes[0] === 'number' ? { element: row.element, length: row.sizes[0] } : null
}

// The field of `to` that a literal's field is given for: by its name, or by
// its place where it has none
function fieldFor(from: TupleRT, field: ResolvedField, to: TupleRT): ResolvedField {
  return (field.name !== null && fieldNamed(to.fields, field.name)) || to.fields[from.fields.indexOf(field)]
}

// Whether a literal of type `from`, with the cells it leads to, can be laid
// out as `to`. (A refused part has its error.)
function laysOutAs(from: ResolvedType, to: ResolvedType): boolean {
  const [a, b] = [unwrap(from), unwrap(to)]
  if (unresolved(a) || typeAssignable(to, from)) return true
  const [row, rows] = [rowOf(a), rowOf(b)]
  if (row && rows) return (rows.length === undefined || sameLength(rows.length, row.length)) && laysOutAs(row.element, rows.element)
  if (a.kind === 'pointer' && b.kind === 'pointer') return laysOutAs(a.pointee, b.pointee)
  if (a.kind === 'array' && b.kind === 'array') return isValueArray(a) && isValueArray(b) && sameLength(a.sizes?.[0], b.sizes?.[0]) && laysOutAs(a.element, b.element)
  if (a.kind === 'tuple' && b.kind === 'tuple') return a.fields.length === b.fields.length && a.fields.every(f => laysOutAs(f.type, fieldFor(a, f, b).type))
  return false
}

// An index or a dereference under & designates storage that exists already.
function freshCells(site: AST.Expr | undefined, flow: FlowInfo): AST.Expr[] | undefined {
  if (!site) return
  const cells: AST.Expr[] = []
  for (const ref of producers(site, flow)) {
    // A refused value is no storage: it has its error
    if (flow.exprTypes.get(ref) === RECOVERY) continue
    if (ref.kind !== 'UnaryExpr' || ref.op !== '&') return
    const operand = addressedLiteral(ref.operand)
    if (!isCellLiteral(operand) && operand.kind !== 'CallExpr') return
    // (&[1]:[]u32 has the type written)
    const written = ungrouped(ref.operand).kind === 'AnnotationExpr' && flow.exprTypes.get(ref.operand)
    if (written && wantsAddress(written)) return
    cells.push(operand)
  }
  return cells.length ? cells : undefined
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

// What a write to memory, and a call, are written as beside the variables
// (CheckContext.writes): no names
const IN_MEMORY = '*'
const CALLED = '()'

// What holds up to a cut that is worked out where it is first asked for:
// most comparisons and lets are of nothing that a range or a copy asks
function held<T extends Omit<Held, 'cut'>>(fact: T, cutOf: () => number): T & Held {
  let cut: number | undefined
  return {
    ...fact,
    get cut() {
      cut ??= cutOf()
      return cut
    },
  }
}

// Calls `each` for every node in a part of the tree, from its start
function eachNode(node: object, each: (node: object) => void): void {
  each(node)
  for (const key in node) {
    const part = (node as Record<string, unknown>)[key]
    if (part && typeof part === 'object' && key !== 'span' && !ArrayBuffer.isView(part)) eachNode(part, each)
  }
}

// The names in the ranges, copies and comparisons of a body, and in what a let or
// an assignment before one gives a variable named so: no other sum is asked
// for. From the last such statement to the first, one look at each finds them.
function sumNames(body: object): Set<string> {
  const names = new Set<string>()
  const given: { name: string; node: object }[] = []
  const walk = (node: object, asked: boolean): void => {
    const n = node as AST.TestItem | AST.Expr
    if (asked && n.kind === 'IdentExpr') names.add(n.name)
    const set = n.kind === 'LetStmt' ? n.pattern : n.kind === 'AssignmentStmt' ? n.target : null
    if (set?.kind === 'IdentPattern' || set?.kind === 'IdentExpr') given.push({ name: set.name, node })
    const asks = asked || n.kind === 'SliceExpr' || (n.kind === 'BinaryExpr' && n.op in FLIPPED) || (n.kind === 'AssignmentStmt' && n.target.kind === 'SliceExpr')
    for (const key in node) {
      const part = (node as Record<string, unknown>)[key]
      if (part && typeof part === 'object' && key !== 'span' && !ArrayBuffer.isView(part)) walk(part, asks)
    }
  }
  walk(body, false)
  for (const { name, node } of given.reverse()) {
    if (!names.has(name)) continue
    eachNode(node, (part) => {
      if ((part as AST.Expr).kind === 'IdentExpr') names.add((part as AST.IdentExpr).name)
    })
  }
  return names
}

// The most elements of a width that 32 bits count the bytes of
const MOST_U32 = 0xffffffffn
const mostElements = (width: number) => MOST_U32 / BigInt(width)

// What is between the sums of an order in its key
const ORDER = '\0'

// What a write of a part of a place could write: in a variable, only this
// part and what holds it
function partPaths(place: Reads, names: string[]): string[][][] {
  return place.shared ? place.paths : place.paths.map((path) => [...path, names])
}

// The names a place's text has, but for its fields
function namesInText(text: string): string[] {
  return text.match(/(?<![.\w])[A-Za-z_]\w*/g) ?? []
}

// Every name in a function or a test, whatever it names but the x of p.x
const NAMES = new WeakMap<object, Set<string>>()
function everyName(owner: object): Set<string> {
  const known = NAMES.get(owner)
  if (known) return known
  const names = new Set<string>()
  const walk = (node: unknown): void => {
    if (!node || typeof node !== 'object' || ArrayBuffer.isView(node)) return
    for (const [key, value] of Object.entries(node)) {
      if (typeof value === 'string' && (node as AST.MemberExpr['member']).kind !== 'field' && (key === 'name' || key === 'ident' || key === 'label')) names.add(value)
      else walk(value)
    }
  }
  walk(owner)
  NAMES.set(owner, names)
  return names
}

// The comparisons of a statement that a let before it can make the value of:
// those of its assert, when or if, up to the first call or if in it, with
// whether the comparison is the first thing the statement runs.
function statedComparisons(stmt: AST.TestItem): [AST.Expr, boolean][] {
  const value = stmt.kind === 'ExpressionStmt' ? stmt.expr : stmt.kind === 'LetStmt' || (stmt.kind === 'ReturnStmt' && !stmt.when) ? stmt.value : null
  const condition = stmt.kind === 'AssertStmt' ? stmt.expr
    : stmt.kind === 'ReturnStmt' || stmt.kind === 'BreakStmt' || stmt.kind === 'ContinueStmt' ? stmt.when
    : null
  const start = condition ?? (value?.kind === 'IfExpr' && !value.pattern ? value.condition : null)
  const found: [AST.Expr, boolean][] = []
  const runs = (node: unknown): boolean => Array.isArray(node) ? node.some(runs)
    : !!node && typeof node === 'object' && (['CallExpr', 'IfExpr'].includes((node as AST.Expr).kind) || codeEntries(node).some(runs))
  const walk = (expr: AST.Expr): boolean => {
    const e = ungrouped(expr)
    if (e.kind === 'UnaryExpr' && e.op === '!') return walk(e.operand)
    if (e.kind === 'BinaryExpr' && (e.op === '&&' || e.op === '||')) return walk(e.left) && walk(e.right)
    found.push([e, found.length === 0])
    return !runs(e)
  }
  if (start) walk(start)
  return found
}

// Whether a part of the code can write a variable or memory: what
// CheckContext.writes looks for is in it.
function mayWrite(node: unknown): boolean {
  if (!node || typeof node !== 'object') return false
  if (Array.isArray(node)) return node.some(mayWrite)
  const { kind } = node as AST.TestItem | AST.Expr
  if (kind === 'CallExpr' || kind === 'AssignmentStmt' || kind === 'PatternAssign' || kind === 'FuncDecl') return true
  return codeEntries(node).some(mayWrite)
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
    // (an index is of an element, whichever it is)
    const name = step.kind === 'MemberExpr' ? stepName(step) : step.kind === 'IndexExpr' ? '[0]' : null
    const part = name === null ? null : partNamed(type, name)
    if (!part) return false
    type = part.type
  }
  return true
}

// A step from a variable to a part of it, as `.x` or `.0`; null for a step
// that is none (.*, a type view)
function stepName(step: AST.MemberExpr): string | null {
  return step.member.kind === 'field' ? `.${step.member.name}` : step.member.kind === 'index' ? `.${step.member.value}` : null
}

// The part of a value held in registers that a step names, `.x`, `.0`,
// `[1]`, or the ptr or len of a slice, with every way to write the step, the
// same one first. Null where the step leaves the registers.
function partNamed(type: ResolvedType, step: string): { type: ResolvedType; names: string[] } | null {
  const u = unwrap(type)
  if (u.kind === 'tuple' && step[0] === '.') {
    const named = fieldIndex(u.fields, step.slice(1))
    const i = named >= 0 ? named : /^\.\d+$/.test(step) ? Number(step.slice(1)) : -1
    const f = u.fields[i]
    return f ? { type: f.type, names: f.name ? [`.${i}`, `.${f.name}`] : [`.${i}`] } : null
  }
  if (u.kind === 'slice' && (step === '.ptr' || step === '.len')) return { type: primitive('u32'), names: [step] }
  if (u.kind === 'array' && isValueArray(u) && step[0] === '[') return { type: u.element, names: [step] }
  return null
}

// The part of a variable that steps lead to, with every way to write each
function partAt(name: string, type: ResolvedType, steps: string[]): { type: ResolvedType; names: string[][] } | null {
  const names = [[name]]
  for (const step of steps) {
    const part = partNamed(type, step)
    if (!part) return null
    names.push(part.names)
    type = part.type
  }
  return { type, names }
}

// What holds where some conditions do: the number each variable or part of
// one is below, by its key (partOf), and what they order, by the sums
// (orderKey).
class Bounds {
  readonly orders = new Map<string, Order>()
  constructor(readonly below = new Map<string, bigint>()) {}

  get empty(): boolean {
    return this.below.size === 0 && this.orders.size === 0
  }

  limit(key: string, most: bigint): void {
    const known = this.below.get(key)
    if (known === undefined || most < known) this.below.set(key, most)
  }

  order(order: Order): void {
    const key = orderKey(order.low, order.high)
    const known = this.orders.get(key)
    if (!known || !saysAsMuch(known, order)) this.orders.set(key, order)
  }

  and(other: Bounds): this {
    for (const [key, most] of other.below) this.limit(key, most)
    for (const order of other.orders.values()) this.order(order)
    return this
  }

  // What holds where this does and where all of some others do: of what this
  // says, the weakest that each of the two does
  or(...others: Bounds[]): this {
    for (const [key, most] of this.below) {
      const all = others.map((b) => b.below.get(key)).filter((n) => n !== undefined)
      const other = all.reduce<bigint | null>((m, n) => (m === null || n < m ? n : m), null)
      if (other === null) this.below.delete(key)
      else if (other > most) this.below.set(key, other)
    }
    for (const [key, order] of this.orders) {
      const all = others.map((b) => b.orders.get(key)).filter((o) => o !== undefined)
      const other = all.reduce<Order | null>((m, o) => (m && saysAsMuch(m, o) ? m : o), null)
      const both = other && weaker(order, other)
      if (both) this.orders.set(key, both)
      else this.orders.delete(key)
    }
    return this
  }
}

// What an order is kept by: its sums, but for a side that is a number, of
// which it is known by the other that it is at least or at most one.
const isNumber = (sum: Linear) => sum.terms.size === 0
const orderKey = (low: Linear | null, high: Linear | null) =>
  `${!low || isNumber(low) ? '' : sumKey(low)}${ORDER}${!high || isNumber(high) ? '' : sumKey(high)}`

// Whether one order says what another of its key does, or more
const saysAsMuch = (a: Order, b: Order) =>
  (!isNumber(a.low) || a.low.constant >= b.low.constant) && (!isNumber(a.high) || a.high.constant <= b.high.constant)

// The orders that hold in a part of the program, by their keys. Those of the
// conditions before a branch are made as they are asked for: a chain of elifs
// has the conditions of all the branches before it at each.
class Orders {
  private readonly made = new Map<string, Ordered | null>()
  private before: { orders: ReadonlyMap<string, Order>; make: (order: Order) => Ordered | null } | null = null

  // `holds`: whether one that is there still does, where the new one starts
  add(bounds: Bounds, make: (order: Order) => Ordered | null, holds: (known: Ordered) => boolean): void {
    if (!this.before && this.made.size === 0) {
      this.before = { orders: bounds.orders, make }
      return
    }
    for (const [key, order] of bounds.orders) {
      const known = this.get(key)
      if (known && saysAsMuch(known, order) && holds(known)) continue
      const made = make(order)
      if (made) this.made.set(key, made)
    }
  }

  get(key: string): Ordered | undefined {
    let known = this.made.get(key)
    const order = known === undefined ? this.before?.orders.get(key) : undefined
    if (order && this.before) {
      known = this.before.make(order)
      this.made.set(key, known)
    }
    return known ?? undefined
  }
}

// What both of two orders of a key say, written of all that either reads
function weaker(a: Order, b: Order): Order | null {
  const said = saysAsMuch(a, b) ? b : a
  const [low, high] = [addSums(a.low, b.low, 0n), addSums(a.high, b.high, 0n)]
  return low && high && { ...said, low: { ...low, constant: said.low.constant }, high: { ...high, constant: said.high.constant } }
}

// The variable and the steps of a part's key (CheckContext.partOf)
function keySteps(key: string): string[] {
  return key.split(/(?=[.[])/)
}

// `type` with the range given to the part that steps lead to; null where it
// is a part of a named type, which says itself what its parts are
function withRange(type: ResolvedType, steps: string[], max: bigint): ResolvedType | null {
  const [step, ...rest] = steps
  if (step === undefined) {
    const u = unwrap(type)
    return u.kind === 'primitive' ? primitive(u.name, max) : null
  }
  if (type.kind === 'array') {
    const element = withRange(type.element, rest, max)
    return element && { ...type, element }
  }
  if (type.kind !== 'tuple') return null
  const at = Number(step.slice(1))
  const part = withRange(type.fields[at].type, rest, max)
  return part && tuple(type.fields.map((f, i) => (i === at ? { ...f, type: part } : f)), type.extern)
}

// The variable and the part of it that a target may assign, by what is
// written alone: up to the first step that names no one part, so what is
// given is the part or what it is in.
function writtenPath(target: AST.LValue): string[] | null {
  let path: string[] = []
  let t = target as AST.Expr | AST.Pattern
  while (t.kind === 'MemberExpr' || t.kind === 'IndexExpr' || t.kind === 'SliceExpr' || t.kind === 'GroupExpr') {
    if (t.kind !== 'GroupExpr') {
      const index = t.kind === 'IndexExpr' ? ungrouped(t.index) : null
      const step = t.kind === 'MemberExpr' ? stepName(t) : index?.kind === 'LiteralExpr' && index.value.kind === 'int' ? `[${index.value.value}]` : null
      if (step === null) path = []
      else path.push(step)
    }
    t = t.kind === 'GroupExpr' ? t.expr : t.object
  }
  return t.kind === 'IdentExpr' ? [t.name, ...path.reverse()] : null
}

function addPart(parts: WrittenParts, id: number, path: string[]): void {
  const paths = parts.get(id) ?? new Map<string, string[]>()
  parts.set(id, paths.set(path.join(''), path))
}

// `type` with no range in what it holds in registers: a number, and each
// part of a tuple or an array. A named type says what its parts are, and
// keeps them, but for `names`, for two types to be compared. A place that
// takes its type from its value (a let, a global, a data, a literal laid out,
// an inferred type argument) is of that type: a range is a fact about a value.
function plainParts(type: ResolvedType, names = false): ResolvedType {
  const t = names ? unwrap(type) : type
  if (t.kind === 'tuple') {
    const fields = t.fields.map((f) => {
      const part = plainParts(f.type, names)
      return part === f.type ? f : { ...f, type: part }
    })
    return fields.some((f, i) => f !== t.fields[i]) ? tuple(fields, t.extern) : t
  }
  if (t.kind === 'array' && isValueArray(t)) {
    const element = plainParts(t.element, names)
    return element === t.element ? t : { ...t, element }
  }
  return stripMax(t)
}

// The ranges of the parts of `value`, a value a variable of type `declared`
// starts with, each by the key of the part (CheckContext.partOf).
function partRanges(declared: ResolvedType, value: ResolvedType, key: string, add: (key: string, max: bigint) => void): void {
  const d = unwrap(declared)
  const v = unwrap(value)
  if (v.kind === 'primitive') {
    if (v.max !== undefined) add(key, v.max)
  } else if (d.kind === 'tuple' && v.kind === 'tuple' && d.fields.length === v.fields.length) {
    for (const [i, f] of d.fields.entries()) {
      const given = v.fields[i]
      const same = !f.name || !given.name || f.name === given.name ? given : fieldNamed(v.fields, f.name)
      if (same) partRanges(f.type, same.type, `${key}.${i}`, add)
    }
  } else if (d.kind === 'array' && v.kind === 'array' && isValueArray(d) && isValueArray(v) && d.sizes?.[0] === v.sizes?.[0]) {
    const ranged: [string, bigint][] = []
    partRanges(d.element, v.element, '', (part, max) => ranged.push([part, max]))
    for (let i = 0; ranged.length > 0 && i < (d.sizes?.[0] as number); i++) for (const [part, max] of ranged) add(`${key}[${i}]${part}`, max)
  }
}

// The names a set pattern assigns, with where each stands
export function setPatternNames(pattern: AST.Pattern, found: { name: string; at: number }[] = []): { name: string; at: number }[] {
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
// those uses: not a parameter or a `let` of the function or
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
  // lets, and the nested functions declared in it
  const functionNames = (d: AST.FuncDecl): string[] => {
    const found: string[] = []
    for (const f of functionBindings(d)) if (f.ident) found.push(f.ident)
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
// its parameters, the variables its body declares, and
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
  if (signature && !Array.isArray(body)) {
    for (const f of functionBindings({ signature, body: body as AST.FuncBody })) if (f.ident && !f.comptime) add(f.ident, f.span.start, span)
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

// The kinds of statement, which a test's body holds among its declarations
const STATEMENT_KINDS: ReadonlySet<string> = new Set<AST.Statement['kind']>([
  'LetStmt', 'PatternAssign', 'WhileStmt', 'ForStmt', 'LoopStmt', 'DoStmt', 'ReturnStmt', 'BreakStmt',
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

// What a name a `let`, a `for` or an `if let` cannot bind is, as the
// error says: a variable, a `def` or `data` block, a comptime function
// parameter or a nested function. Null for a name it can hide: that of a
// function of the module.
function takenName(sym: Symbol): string | null {
  switch (sym.kind) {
    case 'param':
      return 'a parameter'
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
      return sym.alias ? 'a parameter' : sym.nested ? 'a nested function in scope' : null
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
      return pattern.name === '_' ? [] : [{ name: pattern.name, at: pattern.span?.start ?? at }]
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
function isVariable(sym: Symbol): sym is Extract<Symbol, { kind: 'local' | 'param' | 'global' }> {
  return sym.kind === 'local' || sym.kind === 'param' || sym.kind === 'global'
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

// A destination supplies field order and memory layout, never numeric operands.
// A projection supplies a layout only for the selected field or element.
// There is no need to guess the rest of the receiver's shape.
type Layout = ResolvedType | { kind: 'projection'; at: string | number | null; layout: Layout }

// A float destination can guide a suggested cast through arithmetic
// without choosing the type the operands compute in.
function floatDestination(layout?: Layout): PrimitiveRT | undefined {
  return layout?.kind === 'primitive' && isFloat(layout) ? layout : undefined
}

function fieldLayout(layout: Layout | undefined, name: string | null, index: number): Layout | undefined {
  if (layout?.kind === 'projection') return layout.at === index || (name && layout.at === name) ? layout.layout : undefined
  const part = layout?.kind === 'tuple' ? (name ? fieldNamed(layout.fields, name) : layout.fields[index]) : undefined
  return part ? unwrap(part.type) : layout && RECOVERY
}

function elementLayout(layout?: Layout): Layout | undefined {
  if (layout?.kind === 'projection') return layout.at === null ? layout.layout : undefined
  const t = layout?.kind === 'pointer' ? unwrap(layout.pointee) : layout
  return t?.kind === 'array' || t?.kind === 'slice' ? unwrap(t.element) : layout && RECOVERY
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

// The expression a branch takes its value from, if it ends in one.
function bodyValue(body: AST.FuncBody | AST.Expr): AST.Expr | null {
  if (body.kind === 'ArrowBody') return body.expr
  if (body.kind !== 'Block') return body
  const last = body.stmts.at(-1)
  return last?.kind === 'ExpressionStmt' ? last.expr : null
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

// The names a type written in the source refers to (Point, T)
function writtenTypeNames(type: unknown): string[] {
  if (!type || typeof type !== 'object') return []
  if (Array.isArray(type)) return type.flatMap(writtenTypeNames)
  const t = type as { kind?: unknown; name?: unknown }
  const own = t.kind === 'TypeRef' && typeof t.name === 'string' ? [t.name] : []
  return [...own, ...Object.entries(type).flatMap(([k, v]) => (k === 'span' ? [] : writtenTypeNames(v)))]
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
    return !!expr.mut
  }
  return false
}

// === Control flow and definite assignment ===

type FlowInfo = Pick<TypeCheckResult, 'exprTypes' | 'exhaustive' | 'constants' | 'exitingCondition' | 'traps'>

// null means no path continues. Otherwise keep the variables that still
// need a value on at least one path. Union is intersection of the assigned
// variables. A termination query needs only the distinction from null.
type Pending = Set<string> | null

function joinPaths(a: Pending, b: Pending): Pending {
  if (!a) return b
  if (b) for (const name of b) a.add(name)
  return a
}

// A loop or do the walk is in: the paths its breaks leave it on, the defers
// open where it starts, and what still needed a value there
interface FlowTarget {
  kind: 'loop' | 'do'
  label: string | null
  breaks: Pending
  depth: number
  entry: Set<string>
}

class Flow {
  private pending: Pending
  private targets: FlowTarget[] = []
  private defers: AST.Expr[] = []
  private reported = new Set<number>()
  // The variables said to be unassigned: one error for each (#605). A
  // declaration of the name again starts it afresh.
  private reportedNames = new Set<string>()

  constructor(
    private info: FlowInfo,
    private mode: 'assignment' | 'value',
    private results: string[] = [],
    private error?: (at: number, message: string) => void,
  ) {
    this.pending = new Set(results)
  }

  get reachable(): boolean {
    return this.pending !== null
  }

  private fork(): Pending {
    return this.pending && new Set(this.pending)
  }

  private read(name: string, at: number, how: 'read' | 'part' | 'capture' = 'read'): void {
    if (!this.pending?.has(name) || this.reported.has(at) || this.reportedNames.has(name)) return
    this.reported.add(at)
    this.reportedNames.add(name)
    const fix = how === 'part' ? 'assign the whole variable before writing a part'
      : how === 'capture' ? 'a nested function captures it where the function is declared, so assign it before that'
      : 'assign it on every path before reading it'
    this.error?.(at, `'${name}' may be unassigned here: ${fix}`)
  }

  private returnResults(at: number): void {
    for (const name of this.results) {
      if (!this.pending?.has(name) || this.reportedNames.has(name)) continue
      this.reportedNames.add(name)
      this.error?.(at, `'${name}' may be unassigned here: assign it on every path before returning`)
    }
  }

  // Leave the true path in pending and return the false path. Only the
  // path that needs the right operand enters it.
  private condition(expr: AST.Expr): Pending {
    const e = ungrouped(expr)
    if (e.kind === 'UnaryExpr' && e.op === '!') {
      const no = this.condition(e.operand)
      const yes = this.pending
      this.pending = no
      return yes
    }
    if (e.kind === 'BinaryExpr' && e.op === '&&') {
      const no = this.condition(e.left)
      return joinPaths(no, this.condition(e.right))
    }
    if (e.kind === 'BinaryExpr' && e.op === '||') {
      const no = this.condition(e.left)
      const yes = this.pending
      this.pending = no
      const neither = this.condition(e.right)
      this.pending = joinPaths(yes, this.pending)
      return neither
    }
    this.expr(e)
    return this.fork()
  }

  // A deferred call, including its arguments, runs at each exit, newest
  // first. Remove it while walking it, even in a malformed defer with an exit.
  private unwind(depth: number): void {
    const leaving = this.defers.splice(depth)
    for (let i = leaving.length - 1; this.pending && i >= 0; i--) this.expr(leaving[i])
    this.defers.push(...leaving)
  }

  block(stmts: AST.Statement[], end?: number): void {
    const depth = this.defers.length
    const locals: string[] = []
    for (const stmt of stmts) {
      if (!this.pending) break
      switch (stmt.kind) {
        case 'BreakStmt':
        case 'ContinueStmt':
        case 'ReturnStmt': {
          const skipped = stmt.when ? this.condition(stmt.when) : null
          if (stmt.kind === 'ReturnStmt') {
            if (stmt.value) this.expr(stmt.value)
            else this.returnResults(stmt.span.start)
            if (this.mode === 'assignment') this.unwind(0)
          } else {
            const target = this.targetOf(stmt)
            if (target) {
              this.unwind(target.depth)
              // A break goes on after the loop or do it leaves, a
              // continue to the loop's head, which the first pass covers.
              if (stmt.kind === 'BreakStmt' && this.pending) {
                // Names declared inside the loop or do end here.
                for (const name of this.pending) if (!target.entry.has(name)) this.pending.delete(name)
                target.breaks = joinPaths(target.breaks, this.pending)
              }
            }
          }
          this.pending = skipped
          break
        }
        case 'LoopStmt':
        case 'WhileStmt':
        case 'ForStmt':
        case 'DoStmt': {
          // The loop owns its header too. Only a false condition or a
          // completed iterable can skip the body. A break can leave either.
          // A do is left at its end and by its breaks.
          const label = stmt.kind === 'LoopStmt' || stmt.kind === 'DoStmt' ? stmt.label?.name ?? null : null
          const target: FlowTarget = { kind: stmt.kind === 'DoStmt' ? 'do' : 'loop', label, entry: new Set(this.pending), depth: this.defers.length, breaks: null }
          this.targets.push(target)
          let skipped: Pending = null
          if (stmt.kind === 'WhileStmt') skipped = this.condition(stmt.condition)
          let passes = true
          if (stmt.kind === 'ForStmt') {
            this.expr(stmt.iterable)
            skipped = this.fork()
            // A constant count of 0 or below runs no pass.
            const count = this.info.constants.get(stmt.iterable)
            const literal = ungrouped(stmt.iterable)
            if (count?.kind === 'int' ? count.value <= 0n : literal.kind === 'LiteralExpr' && literal.value.kind === 'int' && literal.value.value === 0n) passes = false
          }
          // Each later iteration has at least the assignments of the
          // first one. A let inside starts afresh on every pass. Where
          // only termination is asked, a while or for is ended by its
          // condition or iterable, so its body is walked for the breaks it
          // has to a loop or do outside it.
          if (this.pending && passes && (this.mode === 'assignment' || stmt.kind === 'LoopStmt' || stmt.kind === 'DoStmt' || branchesOut(stmt.body))) this.block(stmt.body.stmts)
          if (stmt.kind === 'DoStmt') skipped = this.pending
          this.pending = joinPaths(skipped, target.breaks)
          this.targets.pop()
          break
        }
        case 'ExpressionStmt':
          if (this.info.traps.has(stmt)) this.pending = null
          else this.expr(stmt.expr)
          break
        case 'AssertStmt':
          this.condition(stmt.expr)
          if (this.mode === 'assignment' && this.info.traps.has(stmt)) this.pending = null
          break
        case 'DeferStmt':
          // A value is on the stack before its block's defers run.
          if (this.mode === 'assignment') this.defers.push(stmt.expr)
          break
        case 'LetStmt':
          if (stmt.value) {
            this.expr(stmt.value)
            // A let of a result's name is refused (already declared): what
            // it meant was to assign the result, and nothing more is said
            if (this.pending?.size) for (const { name } of setPatternNames(stmt.pattern)) if (this.results.includes(name)) this.pending.delete(name)
          } else if (this.error && stmt.type && stmt.pattern.kind === 'IdentPattern') {
            this.pending.add(stmt.pattern.name)
            this.reportedNames.delete(stmt.pattern.name)
            locals.push(stmt.pattern.name)
          }
          break
        case 'PatternAssign':
          this.expr(stmt.value)
          if (this.pending?.size) for (const { name } of setPatternNames(stmt.pattern)) this.pending.delete(name)
          break
        case 'AssignmentStmt': {
          const target = stmt.target
          if (target.kind === 'IdentExpr' && stmt.op === '=') {
            this.expr(stmt.value)
            this.pending?.delete(target.name)
          } else {
            const root = targetRoot(target)
            if (root && target !== root && stmt.op === '=') this.read(root.name, root.span.start, 'part')
            if (target.kind !== 'IdentPattern' && target.kind !== 'TuplePattern') this.expr(target)
            this.expr(stmt.value)
          }
          if (this.mode === 'assignment' && this.info.traps.has(stmt)) this.pending = null
          break
        }
        case 'FuncDecl':
          // A lifted function takes its captures by value. Even one it
          // writes must be available when the function is declared.
          if (this.pending.size) {
            for (const [name, uses] of freeNamesOf(stmt)) if (uses.length) this.read(name, uses[0], 'capture')
          }
          break
      }
    }
    if (end !== undefined) this.returnResults(end)
    if (this.defers.length > depth) {
      this.unwind(depth)
      this.defers.length = depth
    }
    for (const name of locals) this.pending?.delete(name)
  }

  // The loop or do a break or continue goes to (see checkBranch)
  private targetOf(stmt: AST.BreakStmt | AST.ContinueStmt): FlowTarget | undefined {
    const label = stmt.label?.name
    for (let i = this.targets.length - 1; i >= 0; i--) {
      const t = this.targets[i]
      if (label ? t.label === label : stmt.kind === 'BreakStmt' || t.kind === 'loop') return t
    }
    return undefined
  }

  expr(expr: AST.Expr | null): void {
    if (!expr || !this.pending) return
    const optional = (left: AST.Expr, right: AST.Expr) => {
      this.expr(left)
      const skipped = this.fork()
      this.expr(right)
      this.pending = joinPaths(skipped, this.pending)
      return false as const
    }
    const args = (items: AST.Arg[]) => {
      for (const item of items) this.expr(argValue(item))
      return false as const
    }
    walkExpr(expr, {
      visitIdentExpr: e => this.read(e.name, e.span.start),
      visitCallExpr: e => {
        this.expr(e.callee)
        return args(e.args)
      },
      visitTupleExpr: e => args(e.elements),
      visitRepeatExpr: e => {
        const count = this.info.constants.get(e.count)
        if (count?.kind === 'int' && count.value > 0n) this.expr(e.value)
        return false
      },
      visitBinaryExpr: e => {
        if (e.op === '&&' || e.op === '||') {
          const no = this.condition(e)
          this.pending = joinPaths(this.pending, no)
          return false
        }
        if (this.mode === 'assignment' && this.info.traps.has(e)) {
          this.expr(e.left)
          this.expr(e.right)
          this.pending = null
          return false
        }
      },
      visitCastExpr: e => {
        if (this.mode === 'assignment' && this.info.traps.has(e)) {
          this.expr(e.expr)
          this.pending = null
          return false
        }
      },
      visitCoalesceExpr: e => optional(e.expr, e.fallback),
      visitIfExpr: e => {
        let ends: Pending = null
        for (const arm of [e, ...e.elifs]) {
          const rest = this.condition(arm.condition)
          if (this.pending) this.block(arm.thenBranch.stmts)
          ends = joinPaths(ends, this.pending)
          this.pending = rest
        }
        if (e.else_) this.block(e.else_.stmts)
        else if (this.info.exhaustive.has(e)) this.pending = null
        this.pending = joinPaths(ends, this.pending)
        return false
      },
    })
  }
}

// Whether some code has a named break or continue, which can go to a loop or
// do outside it: in any position, of a statement or an expression (an assert,
// an assignment's target, an index), found through every child node. A nested
// function's are its own. Kept per node, so code is walked once however many
// loops around it ask.
const namedBranches = new WeakMap<object, boolean>()
function branchesOut(node: unknown): boolean {
  if (!node || typeof node !== 'object' || ArrayBuffer.isView(node)) return false
  const known = namedBranches.get(node)
  if (known !== undefined) return known
  const kind = (node as { kind?: string }).kind
  let found = false
  if ((kind === 'BreakStmt' || kind === 'ContinueStmt') && (node as AST.BreakStmt).label) found = true
  else if (kind !== 'FuncDecl' && kind !== 'TypeFuncDecl') found = codeEntries(node).some(branchesOut)
  namedBranches.set(node, found)
  return found
}

// A value block needs a tail on every structural fallthrough. An operation
// known to trap still has its normal Wasm type. Only the assignment
// check and the implicit return can end a path at such an operation.
export function blockTerminates(stmts: AST.Statement[], flowInfo: FlowInfo, mode: 'assignment' | 'value' = 'value'): boolean {
  const flow = new Flow(flowInfo, mode)
  flow.block(stmts)
  return !flow.reachable
}

function bodyTerminates(body: AST.FuncBody | AST.Expr, flowInfo: FlowInfo): boolean {
  // Without a tail, a guaranteed trap can stand in for the missing value.
  if (body.kind === 'Block') return blockTerminates(body.stmts, flowInfo, bodyValue(body) ? 'value' : 'assignment')
  return exprTerminates(body.kind === 'ArrowBody' ? body.expr : body, flowInfo)
}

function exprTerminates(expr: AST.Expr, flowInfo: FlowInfo): boolean {
  const flow = new Flow(flowInfo, 'value')
  flow.expr(expr)
  return !flow.reachable
}

// A literal as the packer lays it out: through parentheses and the types
// written on it
function bareLiteral(expr: AST.Expr): AST.Expr {
  let e = ungrouped(expr)
  while (e.kind === 'AnnotationExpr') e = ungrouped(e.expr)
  return e
}

// A body an inline function's call puts in (refuseInlineCycles): a function
// as declared, an instance of a generic (`decl` its copy, `of` the generic),
// or a generic as it is written, which stands for the calls every instance
// of it makes (`written`). `owner` is the module it is checked in.
interface InlineBody {
  decl: AST.FuncDecl
  of: AST.FuncDecl
  owner: CheckContext
  written: boolean
}

// A call a body makes of an inline function, and where: in an instance, at
// the generic's own offset
interface InlineCall extends InlineBody {
  at: number
}

// A module's inline functions and the instances of its inline generics, by
// the name the module calls each by
function inlineBodies(ctx: CheckContext): Map<string, InlineBody> {
  const bodies = new Map<string, InlineBody>()
  for (const fn of ctx.funcSyms.keys()) {
    if (fn.kind !== 'FuncDecl' || !fn.inline || !fn.ident) continue
    const name = ctx.funcNames.get(fn) ?? fn.ident
    const sym = ctx.moduleScope.symbols.get(name)
    if (sym?.kind === 'func' && sym === ctx.funcSyms.get(fn)) bodies.set(name, { decl: fn, of: fn, owner: ctx, written: false })
  }
  for (const inst of ctx.instances) {
    if (inst.of.inline && !inst.probe) bodies.set(inst.name, { decl: inst.decl, of: inst.of, owner: ctx, written: false })
  }
  return bodies
}

// The inline functions a body calls: what would be put in at its calls. In
// a function or an instance each call is the one the checker recorded
// (CheckContext.calls): the instance a call of a generic is of, the call a
// method call stands for, the function an instance was given for a comptime
// function parameter, each in the module it is declared in (originOf). So
// this is what codegen puts in, and nothing else. A generic as written has
// no such record: there a call is of the inline function or generic of its
// name, and a call of a function parameter of none, which each instance
// says.
function inlineCallsOf(body: InlineBody, bodiesOf: (ctx: CheckContext) => Map<string, InlineBody>): InlineCall[] {
  const { decl, owner, written } = body
  const fields = decl.signature.input.kind === 'CompositeType' ? decl.signature.input.fields : []
  // What a name of the body is that is no function of the module: a
  // parameter, or a function the body declares, a function of its own
  const hidden = new Set(fields.flatMap((f) => (f.ident ? [f.ident] : [])))
  const findNested = (node: unknown): void => {
    if (Array.isArray(node)) {
      for (const n of node) findNested(n)
      return
    }
    if (!node || typeof node !== 'object') return
    if ((node as { kind?: unknown }).kind === 'FuncDecl' && (node as AST.FuncDecl).ident) hidden.add((node as AST.FuncDecl).ident as string)
    for (const [key, value] of Object.entries(node)) if (key !== 'span' && typeof value === 'object') findNested(value)
  }
  findNested(decl.body)
  const named = (name: string): InlineBody | null => {
    const sym = written ? owner.moduleScope.symbols.get(name) : undefined
    if (sym?.kind === 'generic') return sym.decl.inline && !sym.signatureOnly ? { decl: sym.decl, of: sym.decl, owner: sym.owner, written: true } : null
    const origin = owner.originOf(name)
    return bodiesOf(origin.ctx).get(origin.name) ?? null
  }
  const calls: InlineCall[] = []
  const seen = new Set<object>()
  const walk = (node: unknown): void => {
    if (Array.isArray(node)) {
      for (const n of node) walk(n)
      return
    }
    if (!node || typeof node !== 'object' || seen.has(node)) return
    seen.add(node)
    const kind = (node as { kind?: unknown }).kind
    if (kind === 'FuncDecl' || kind === 'TypeFuncDecl') return
    if (kind === 'CallExpr') {
      const call = node as AST.CallExpr
      let made: AST.CallExpr | AST.TupleExpr = call
      if (!written) {
        for (let next = owner.calls.get(call); next && !seen.has(next); next = next.kind === 'CallExpr' ? owner.calls.get(next) : undefined) {
          seen.add(next)
          made = next
        }
      }
      if (made.kind === 'CallExpr') {
        // As written, a method call x.f(a) is f(x, a): a call is no
        // member's, as a field holds no function
        const callee = made.callee
        const name = callee.kind === 'IdentExpr' ? callee.name : written && callee.kind === 'MemberExpr' && callee.member.kind === 'field' ? callee.member.name : null
        const other = written ? false : owner.nestedCalls.has(made) || owner.types.has(typeKey(made.span.start, 'BuiltinCall'))
        const to = name === null || other || hidden.has(name) ? null : named(name)
        if (to) calls.push({ ...to, at: call.span.start % INSTANCE_STRIDE })
      }
      node = made
    }
    for (const [key, value] of Object.entries(node as object)) if (key !== 'span' && typeof value === 'object') walk(value)
  }
  walk(decl.body)
  return calls
}
